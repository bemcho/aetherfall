//! Which garden plants throw a shadow: those near the camera.
//!
//! From far away a plant's shadow is a few pixels of ground, and thousands of them cost more than
//! all else the sun's shadow maps draw. So a plant is planted with Bevy's `NotShadowCaster` and
//! loses it only while the camera is within its limit. Distance decides and not the picture: a tree
//! just outside the picture still throws its shadow into it.
//!
//! A plant that throws no shadow has none on itself either, and a tree would lose its dark side. So
//! it carries a tag instead by which `garden_motion.wesl` shades it with its own crown.
//!
//! A shadow comes in and goes out one shade after the other, by the plant's tag, which counts from
//! [`OWN_SHADE`] down to none. Coming in, the sun's shadow maps fill first, over [`MAP_FADE`],
//! under the whole painted shade of the crown; then the painted shade goes, over [`PAINT_FADE`],
//! under the whole shadow. Going out is the same way back. With both half way at once the dark side
//! of a tree would light up, for the sun on a leaf is the one multiplied by the other.
//!
//! For that time the plant and its stand-in wear the twins of their materials (`warming.rs`), so
//! that no plant at rest pays for it. A twin is made anew from its plain material where a new
//! planting or the hour has changed that one, in the picture in which a plant on its way asks for
//! it. A shadow still switches at once where no twin is ready, at a planting and for a camera that
//! has only just opened.
//!
//! While a close mesh throws a shadow it has a stand-in for the coarser shadow maps
//! (`shadow_maps.rs`).
//!
//! The limits of the plants are spread over the last part of the reach, so that their shadows come
//! and go one by one and not in a ring round the camera.

use std::time::Duration;

use bevy::{
    ecs::{query::QueryData, system::SystemParam},
    light::NotShadowCaster,
    math::Vec3A,
    mesh::MeshTag,
    platform::collections::HashMap,
    prelude::*,
    shape::Aabb3d,
};

use super::{
    ActiveEyes,
    planting::GardenChunk,
    shadow_maps::{ShadowedBy, StandIn, StandInForm},
    warming::{TwinSample, Warmth},
    wind::{GardenMaterial, has_fallen_behind, thinned_twin},
};

/// No plant farther from the camera throws a shadow.
pub(super) const REACH_M: f32 = 60.0;
/// The share of the reach over which the plants' limits are spread.
const SPREAD: f32 = 1.0 / 6.0;
const NEAREST_LIMIT_M: f32 = REACH_M * (1.0 - SPREAD);
/// Leave room for rounding when placing a chunk's box and its individual roots in the world.
const ROOT_MARGIN_M: f32 = 0.02;
/// Check the whole chunk again after this much motion from its last full scan.
const RESAMPLE_M: f32 = 2.0;
const WATCH_M: f32 = RESAMPLE_M + ROOT_MARGIN_M;
/// How long the sun's shadow maps take to fill, and to empty: the shadow on the ground. It is time
/// and not way: in a fast zoom ten metres are three pictures.
const MAP_FADE: Duration = Duration::from_millis(450);
/// How long the crown's painted shade takes to go, and to come, under the whole shadow.
const PAINT_FADE: Duration = Duration::from_millis(250);
/// A shadow's whole way in, and its whole way out.
const FADE: Duration = MAP_FADE.saturating_add(PAINT_FADE);

/// The tag's steps in which the crown's painted shade goes, under the whole shadow:
/// `PAINT_STEPS` of `garden_motion.wesl`.
pub(super) const PAINT_STEPS: u32 = 16;
/// The tag's steps in which the sun's shadow maps fill, under the whole painted shade, one for
/// each texel of Bevy's dither: `MAP_STEPS` of `garden_motion.wesl`.
pub(super) const MAP_STEPS: u32 = 16;
/// The tag of a plant that has the whole of its crown's own shade and no shadow.
pub(super) const OWN_SHADE: u32 = PAINT_STEPS + MAP_STEPS;

/// On a plant that throws no shadow. At rest the two go on and off together: a plant has either the
/// shadow map's shade or its own.
#[derive(Bundle)]
pub(super) struct ThrowsNoShadow {
    not_a_caster: NotShadowCaster,
    own_shade: MeshTag,
}

impl Default for ThrowsNoShadow {
    fn default() -> Self {
        Self {
            not_a_caster: NotShadowCaster,
            own_shade: MeshTag::new(OWN_SHADE),
        }
    }
}

/// A fixed plant's distance to the nearest camera can change by at most the
/// largest camera displacement. Keep both sides of the cutoff for reversals.
#[derive(Component)]
pub(super) struct NearTheCamera {
    eyes: Vec<Vec3>,
    boundary: Vec<Entity>,
}

impl NearTheCamera {
    fn covers(&self, eyes: &[Vec3]) -> bool {
        self.eyes.len() == eyes.len()
            && self
                .eyes
                .iter()
                .zip(eyes)
                .all(|(from, &now)| from.distance_squared(now) < RESAMPLE_M * RESAMPLE_M)
    }
}

/// On a plant whose shadow is on its way in or out.
#[derive(Component)]
pub(super) struct ShadowFade {
    /// How much of the way in is done, as the time it took.
    done: Duration,
    /// The plant's own material, which it gets back.
    plain: Handle<GardenMaterial>,
}

#[derive(QueryData)]
pub(super) struct Plant {
    entity: Entity,
    stands: &'static GlobalTransform,
    chunk: &'static ChildOf,
    casts_none: Has<NotShadowCaster>,
    tag: Option<&'static MeshTag>,
    wears: Option<&'static MeshMaterial3d<GardenMaterial>>,
    form: Option<&'static StandInForm>,
    shadowed_by: Option<&'static ShadowedBy>,
    fade: Option<&'static ShadowFade>,
}

impl PlantItem<'_, '_> {
    /// How much of its shadow's way in is done.
    fn done(&self) -> Duration {
        match self.fade {
            Some(fade) => fade.done,
            None if self.casts_none => Duration::ZERO,
            None => FADE,
        }
    }

    /// The plant's own material.
    fn plain(&self) -> Option<&Handle<GardenMaterial>> {
        let worn = self.wears.map(|worn| &worn.0);
        self.fade.map(|fade| &fade.plain).or(worn)
    }
}

/// The materials of a plant and of its stand-in.
struct Materials {
    plant: Option<Handle<GardenMaterial>>,
    stand_in: Option<Handle<GardenMaterial>>,
}

/// The twins, by the plain material each is the twin of. They are gathered from the samples for a
/// picture in which a plant on its way asks for one, and for no other.
#[derive(Resource, Default)]
pub(super) struct TwinsAtHand {
    by_plain: HashMap<AssetId<GardenMaterial>, TwinAtHand>,
    #[cfg(test)]
    work: TwinWork,
}

struct TwinAtHand {
    material: Handle<GardenMaterial>,
    /// It has been compared with its plain material in this picture.
    is_compared: bool,
}

/// How often the samples have been looked through, and a twin compared with its plain material.
#[cfg(test)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct TwinWork {
    gathered: usize,
    compared: usize,
}

/// The twins that can be worn: drawn by their samples until their pipelines were made.
#[derive(SystemParam)]
pub(super) struct Twins<'w, 's> {
    warmth: Res<'w, Warmth>,
    samples: Query<'w, 's, (&'static TwinSample, &'static MeshMaterial3d<GardenMaterial>)>,
    materials: ResMut<'w, Assets<GardenMaterial>>,
    at_hand: ResMut<'w, TwinsAtHand>,
}

impl Twins<'_, '_> {
    /// Lets go of what was gathered: in the next picture there can be other samples, the plain
    /// materials can have changed, and outside Home nothing may hold the gardens' pictures.
    fn forget(&mut self) {
        self.at_hand.by_plain.clear();
    }

    /// `None` where there is no twin to wear, as while the gardens' pipelines are being made.
    fn for_a_plant(
        &mut self,
        plain: &Handle<GardenMaterial>,
        form: Option<&StandInForm>,
    ) -> Option<Materials> {
        let plant = self.of(plain)?;
        let stand_in = match form {
            Some(form) => Some(self.of(&form.material)?),
            None => None,
        };
        Some(Materials {
            plant: Some(plant),
            stand_in,
        })
    }

    /// The twin of `plain`, as `plain` is in this picture.
    fn of(&mut self, plain: &Handle<GardenMaterial>) -> Option<Handle<GardenMaterial>> {
        if !self.warmth.is_warm() {
            return None;
        }
        self.gather();
        let at_hand = &mut *self.at_hand;
        let twin = at_hand.by_plain.get_mut(&plain.id())?;
        if !twin.is_compared {
            keep_up(&mut self.materials, plain.id(), twin.material.id());
            twin.is_compared = true;
            #[cfg(test)]
            {
                at_hand.work.compared += 1;
            }
        }
        Some(twin.material.clone())
    }

    fn gather(&mut self) {
        if !self.at_hand.by_plain.is_empty() {
            return;
        }
        let drawn = self.samples.iter().map(|(sample, worn)| {
            let twin = TwinAtHand {
                material: worn.0.clone(),
                is_compared: false,
            };
            (sample.plain, twin)
        });
        self.at_hand.by_plain.extend(drawn);
        #[cfg(test)]
        {
            self.at_hand.work.gathered += 1;
        }
    }
}

/// Makes the twin anew where it has fallen behind its plain material, and only there: a written
/// material goes to the card again.
fn keep_up(
    materials: &mut Assets<GardenMaterial>,
    plain: AssetId<GardenMaterial>,
    twin: AssetId<GardenMaterial>,
) {
    let (Some(plain), Some(worn)) = (materials.get(plain), materials.get(twin)) else {
        return;
    };
    if !has_fallen_behind(worn, plain) {
        return;
    }
    let anew = thinned_twin(plain);
    if let Some(mut worn) = materials.get_mut(twin) {
        *worn = anew;
    }
}

/// What an entity wears of a shadow: its material and its tag.
struct Look {
    material: Option<Handle<GardenMaterial>>,
    tag: Option<u32>,
}

impl Look {
    fn found(worn: Option<&MeshMaterial3d<GardenMaterial>>, tag: Option<&MeshTag>) -> Self {
        Self {
            material: worn.map(|worn| worn.0.clone()),
            tag: tag.map(|tag| tag.value),
        }
    }
}

type StandInWears = (
    &'static MeshMaterial3d<GardenMaterial>,
    Option<&'static MeshTag>,
);

/// What puts a plant's shadow on the plant and on its stand-in.
#[derive(SystemParam)]
pub(super) struct Dresser<'w, 's> {
    commands: Commands<'w, 's>,
    middles: Query<'w, 's, &'static GlobalTransform, With<GardenChunk>>,
    stand_ins: Query<'w, 's, StandInWears, With<StandIn>>,
}

impl Dresser<'_, '_> {
    /// Leaves the plant at rest in its own material, with the whole shadow or none of it.
    fn settle(&mut self, plant: &PlantItem<'_, '_>, done: Duration) {
        let own = Materials {
            plant: plant.plain().cloned(),
            stand_in: plant.form.map(|form| form.material.clone()),
        };
        self.show(plant, done, own);
        if plant.fade.is_some() {
            self.commands.entity(plant.entity).remove::<ShadowFade>();
        }
    }

    /// Gives the plant and its stand-in the look of a shadow that is `done` of its way in.
    fn show(&mut self, plant: &PlantItem<'_, '_>, done: Duration, materials: Materials) {
        let tag = tag_at(done);
        let has = Look::found(plant.wears, plant.tag);
        let material = materials.plant;
        self.dress(plant.entity, &has, Look { material, tag });
        if done.is_zero() {
            self.take_the_shadow(plant);
        } else {
            let material = materials.stand_in;
            self.give_the_shadow(plant, Look { material, tag });
        }
    }

    /// Writes only what the entity does not have yet.
    fn dress(&mut self, entity: Entity, has: &Look, wanted: Look) {
        let mut entity = self.commands.entity(entity);
        if let Some(material) = wanted.material
            && has.material.as_ref() != Some(&material)
        {
            entity.insert(MeshMaterial3d(material));
        }
        if has.tag != wanted.tag {
            match wanted.tag {
                Some(tag) => entity.insert(MeshTag::new(tag)),
                None => entity.remove::<MeshTag>(),
            };
        }
    }

    /// Lets the plant throw its shadow, and its stand-in with it, which wears `look`.
    fn give_the_shadow(&mut self, plant: &PlantItem<'_, '_>, look: Look) {
        if plant.casts_none {
            self.commands
                .entity(plant.entity)
                .remove::<NotShadowCaster>();
        }
        let Some(form) = plant.form else {
            return;
        };
        if let Some(&ShadowedBy(stand_in)) = plant.shadowed_by {
            let Ok((worn, tag)) = self.stand_ins.get(stand_in) else {
                return;
            };
            let has = Look::found(Some(worn), tag);
            self.dress(stand_in, &has, look);
        } else {
            let chunk = plant.chunk.parent();
            let Ok(middle) = self.middles.get(chunk) else {
                return;
            };
            let shadowed_by = form.spawn(&mut self.commands, chunk, middle);
            let spawned = Look {
                material: Some(form.material.clone()),
                tag: None,
            };
            self.dress(shadowed_by.0, &spawned, look);
            self.commands.entity(plant.entity).insert(shadowed_by);
        }
    }

    fn take_the_shadow(&mut self, plant: &PlantItem<'_, '_>) {
        if !plant.casts_none {
            self.commands.entity(plant.entity).insert(NotShadowCaster);
        }
        if let Some(&ShadowedBy(stand_in)) = plant.shadowed_by {
            self.commands.entity(stand_in).despawn();
            self.commands.entity(plant.entity).remove::<ShadowedBy>();
        }
    }
}

/// Where the active cameras stand, and whether one of them has only just opened.
#[derive(SystemParam)]
pub(super) struct Sight<'w, 's> {
    cameras: ActiveEyes<'w, 's>,
    opened: Query<'w, 's, (), (With<Camera3d>, Added<Camera>)>,
}

type ChunkSeen = (
    Entity,
    Ref<'static, GlobalTransform>,
    Ref<'static, Children>,
    Option<&'static NearTheCamera>,
    Ref<'static, GardenChunk>,
);

/// Lets the plants near an active camera throw shadows, and no others. Chunks out of reach now and
/// before are not looked into; a shadow on its way is followed to its end wherever its plant is.
pub(super) fn cast_only_near_the_camera(
    mut sight: Sight,
    chunks: Query<ChunkSeen>,
    plants: Query<Plant, (With<Mesh3d>, Without<StandIn>)>,
    fading: Query<Entity, With<ShadowFade>>,
    mut twins: Twins,
    mut dresser: Dresser,
    time: Res<Time<Real>>,
) {
    let (eyes, previous) = sight.cameras.sample();
    // A camera that has only just opened has shown nothing that a shadow could pop against.
    let first_look = !sight.opened.is_empty();
    for (chunk, middle, chunk_plants, nearby, planted) in &chunks {
        // Plants are fixed in their chunk. Fades still advance in the second loop.
        let unchanged = !first_look
            && !middle.is_changed()
            && !chunk_plants.is_changed()
            && !planted.is_added();
        if unchanged && previous == eyes {
            continue;
        }
        let is_near = chunk_is_near(&planted, &middle, eyes);
        if !is_near && nearby.is_none() {
            continue;
        }
        let cached = nearby.filter(|sample| is_near && unchanged && sample.covers(eyes));
        let candidates: &[Entity] = cached.map_or(&chunk_plants, |sample| &sample.boundary);
        let mut boundary = Vec::new();
        for &plant in candidates {
            let Ok(plant) = plants.get(plant) else {
                continue;
            };
            // A fade can finish before the next full scan. Remember that plant
            // too, so another crossing can start a new fade immediately.
            let gap = shadow_gap_m(plant.stands.translation(), eyes);
            if cached.is_none() && is_near && gap.abs() <= WATCH_M {
                boundary.push(plant.entity);
            }
            if plant.fade.is_some() {
                continue;
            }
            let wanted = shadow_wanted(gap);
            if wanted == plant.done() {
                continue;
            }
            if first_look || planted.is_added() {
                dresser.settle(&plant, wanted);
            } else {
                take_a_step(&plant, wanted, time.delta(), &mut twins, &mut dresser);
            }
        }
        if !is_near {
            dresser.commands.entity(chunk).remove::<NearTheCamera>();
        } else if cached.is_none() {
            dresser.commands.entity(chunk).insert(NearTheCamera {
                eyes: eyes.to_vec(),
                boundary,
            });
        }
    }
    for plant in fading.iter().filter_map(|plant| plants.get(plant).ok()) {
        let wanted = shadow_wanted(shadow_gap_m(plant.stands.translation(), eyes));
        if first_look {
            dresser.settle(&plant, wanted);
        } else {
            take_a_step(&plant, wanted, time.delta(), &mut twins, &mut dresser);
        }
    }
    twins.forget();
}

/// Takes the plant's shadow one frame further toward `wanted`, or all the way where there is no
/// twin to wear.
fn take_a_step(
    plant: &PlantItem<'_, '_>,
    wanted: Duration,
    passed: Duration,
    twins: &mut Twins,
    dresser: &mut Dresser,
) {
    let Some(plain) = plant.plain() else {
        dresser.settle(plant, wanted);
        return;
    };
    let Some(twin_materials) = twins.for_a_plant(plain, plant.form) else {
        dresser.settle(plant, wanted);
        return;
    };
    let done = stepped(plant.done(), wanted, passed);
    if done == wanted {
        dresser.settle(plant, done);
        return;
    }
    dresser.show(plant, done, twin_materials);
    let plain = plain.clone();
    dresser
        .commands
        .entity(plant.entity)
        .insert(ShadowFade { done, plain });
}

/// One frame's step from `done` toward `wanted`.
fn stepped(done: Duration, wanted: Duration, passed: Duration) -> Duration {
    if done < wanted {
        (done + passed).min(wanted)
    } else {
        done.saturating_sub(passed).max(wanted)
    }
}

/// The tag of a plant whose shadow is `done` of its way in: none once it is all in. The maps'
/// steps are taken first and the paint's after them.
fn tag_at(done: Duration) -> Option<u32> {
    let steps_in = steps_taken(MAP_STEPS, done, MAP_FADE)
        + steps_taken(PAINT_STEPS, done.saturating_sub(MAP_FADE), PAINT_FADE);
    Some(OWN_SHADE.saturating_sub(steps_in)).filter(|&left| left > 0)
}

/// How many of `steps` are taken after `spent` of the time that they take together.
fn steps_taken(steps: u32, spent: Duration, together: Duration) -> u32 {
    let taken = u128::from(steps) * spent.min(together).as_micros() / together.as_micros();
    u32::try_from(taken).unwrap_or(steps)
}

/// The closest point of the world box is at least as near as any plant on any terrace.
fn chunk_is_near(chunk: &GardenChunk, middle: &GlobalTransform, eyes: &[Vec3]) -> bool {
    let world = middle.affine();
    let bounds = Aabb3d::new(
        world.transform_point3a(chunk.roots.center),
        world.matrix3.abs() * chunk.roots.half_extents,
    );
    let reach = REACH_M + ROOT_MARGIN_M;
    eyes.iter().any(|&eye| {
        let eye = Vec3A::from(eye);
        eye.distance_squared(bounds.closest_point(eye)) <= reach * reach
    })
}

fn shadow_wanted(gap_m: f32) -> Duration {
    if gap_m <= 0.0 { FADE } else { Duration::ZERO }
}

/// Signed distance beyond the shadow cutoff. Outside the watched band a
/// conservative bound suffices and avoids the position-dependent sine.
fn shadow_gap_m(at: Vec3, eyes: &[Vec3]) -> f32 {
    let nearest = eyes
        .iter()
        .map(|eye| eye.distance(at))
        .fold(f32::INFINITY, f32::min);
    if nearest < NEAREST_LIMIT_M - WATCH_M {
        nearest - NEAREST_LIMIT_M
    } else if nearest > REACH_M + WATCH_M {
        nearest - REACH_M
    } else {
        nearest - limit_m(at)
    }
}

/// How near the camera must be to a plant that stands at `at`. It hangs on the place alone, so all
/// tiers of a plant have one limit and planting anew changes nothing.
fn limit_m(at: Vec3) -> f32 {
    let scattered = (at.xz().dot(Vec2::new(12.989_8, 78.233)).sin() * 43_758.547).rem_euclid(1.0);
    REACH_M * (1.0 - SPREAD * scattered)
}

#[cfg(test)]
mod tests {
    use bevy::{
        asset::AssetEventSystems,
        camera::{
            primitives::Aabb,
            visibility::{RenderLayers, VisibilityRange},
        },
        ecs::{
            schedule::{InternedSystemSet, ScheduleBuildError, graph::DiGraphToposortError},
            system::RunSystemOnce,
        },
    };

    use super::{
        super::{
            changing::change_the_forms,
            light_the_plants,
            planting::{CELL_M, GardenDecoration},
            wind::{BREEZE, InShadowMaps, WindUniform, garden_material},
        },
        *,
    };
    use crate::{
        home::{art::city::HeldForFirstPicture, live_home_app},
        tests::Scratch,
    };

    const FAR_AWAY: Vec3 = Vec3::new(5000.0, 0.0, 0.0);
    /// Half the time the shadow maps take to fill: eight steps of the tag.
    const HALF_THE_MAP: Duration = Duration::from_millis(225);
    /// Half the time the painted shade takes to go: eight steps of the tag.
    const HALF_THE_PAINT: Duration = Duration::from_millis(125);
    /// The frames of a whole way in, and of a whole way out.
    const WAY_IN: [Duration; 4] = [HALF_THE_MAP, HALF_THE_MAP, HALF_THE_PAINT, HALF_THE_PAINT];
    const WAY_OUT: [Duration; 4] = [HALF_THE_PAINT, HALF_THE_PAINT, HALF_THE_MAP, HALF_THE_MAP];

    fn camera_at(world: &mut World, at: Vec3) -> Entity {
        world
            .spawn((Camera3d::default(), GlobalTransform::from_translation(at)))
            .id()
    }

    /// A chunk round `middle` with one plant at each of the places, planted as the gardens do.
    fn chunk_of(world: &mut World, middle: Vec3, places: &[Vec3]) -> Vec<Entity> {
        let chunk = world
            .spawn((
                GardenChunk {
                    reach_m: 1000.0,
                    roots: Aabb::enclosing(places.iter().map(|&at| at - middle)).unwrap(),
                },
                GlobalTransform::from_translation(middle),
            ))
            .id();
        places
            .iter()
            .map(|&at| {
                world
                    .spawn((
                        ChildOf(chunk),
                        Mesh3d::default(),
                        ThrowsNoShadow::default(),
                        GlobalTransform::from_translation(at),
                    ))
                    .id()
            })
            .collect()
    }

    /// Whether each plant casts after a frame. One that does not has its own shade, and one that
    /// does has none.
    fn casting(world: &mut World, plants: &[Entity]) -> Vec<bool> {
        world.init_resource::<Time<Real>>();
        world.init_resource::<Assets<GardenMaterial>>();
        world.init_resource::<Warmth>();
        world.init_resource::<TwinsAtHand>();
        world.run_system_once(cast_only_near_the_camera).unwrap();
        plants
            .iter()
            .map(|&plant| {
                let plant = world.entity(plant);
                let casts = !plant.contains::<NotShadowCaster>();
                let tag = plant.get::<MeshTag>().map(|tag| tag.value);
                assert_eq!(tag, (!casts).then_some(OWN_SHADE), "both shades or none");
                casts
            })
            .collect()
    }

    fn move_to(world: &mut World, camera: Entity, at: Vec3) {
        *world.get_mut::<GlobalTransform>(camera).unwrap() = GlobalTransform::from_translation(at);
    }

    #[test]
    fn a_plant_casts_only_within_its_limit() {
        let mut world = World::new();
        camera_at(&mut world, Vec3::ZERO);
        let near = Vec3::X * (NEAREST_LIMIT_M - 1.0);
        let far = Vec3::X * (REACH_M + 1.0);
        let plants = chunk_of(&mut world, Vec3::X * 32.0, &[near, far]);
        assert_eq!(casting(&mut world, &plants), [true, false]);
    }

    #[test]
    fn height_counts_as_distance() {
        let mut world = World::new();
        camera_at(&mut world, Vec3::Y * (REACH_M + 1.0));
        let plants = chunk_of(&mut world, Vec3::ZERO, &[Vec3::ZERO]);
        assert_eq!(casting(&mut world, &plants), [false]);
        assert!(
            world
                .query::<&NearTheCamera>()
                .iter(&world)
                .next()
                .is_none()
        );
    }

    #[test]
    fn with_no_twin_to_wear_a_jump_away_takes_every_shadow_of_the_chunk_at_once() {
        let mut world = World::new();
        let camera = camera_at(&mut world, Vec3::ZERO);
        let plants = chunk_of(&mut world, Vec3::ZERO, &[Vec3::X, Vec3::Z * 30.0]);
        assert_eq!(casting(&mut world, &plants), [true, true]);
        move_to(&mut world, camera, Vec3::X * 5000.0);
        assert_eq!(casting(&mut world, &plants), [false, false]);
        move_to(&mut world, camera, Vec3::ZERO);
        assert_eq!(casting(&mut world, &plants), [true, true]);
    }

    #[test]
    fn a_chunk_out_of_reach_is_looked_into_once_more_and_then_left_alone() {
        let mut world = World::new();
        let camera = camera_at(&mut world, Vec3::ZERO);
        let plants = chunk_of(&mut world, Vec3::ZERO, &[Vec3::X]);
        let marked = |world: &mut World| {
            let mut chunks = world.query_filtered::<(), With<NearTheCamera>>();
            chunks.iter(world).count()
        };
        assert_eq!(casting(&mut world, &plants), [true]);
        assert_eq!(marked(&mut world), 1);
        assert_eq!(casting(&mut world, &plants), [true], "a camera at rest");
        move_to(&mut world, camera, Vec3::X * 5000.0);
        assert_eq!(casting(&mut world, &plants), [false]);
        assert_eq!(marked(&mut world), 0);
    }

    /// The stand-in goes with the shadow: in the plant's chunk, in its place from the first frame,
    /// hidden from every camera, on the sun's own layer and without a range, by which Bevy would
    /// leave it out.
    #[test]
    fn a_plant_with_a_form_for_it_has_a_stand_in_just_while_it_casts() {
        let mut world = World::new();
        let middle = Vec3::Z * 10.0;
        let plant_stands = Transform::from_translation(Vec3::X)
            .with_rotation(Quat::from_rotation_y(0.7))
            .with_scale(Vec3::new(22.4, 15.9, 22.4));
        let camera = camera_at(&mut world, Vec3::ZERO);
        let plants = chunk_of(&mut world, middle, &[middle + Vec3::X, middle + Vec3::Z]);
        world.entity_mut(plants[0]).insert(StandInForm {
            mesh: Handle::default(),
            material: Handle::default(),
            transform: plant_stands,
            aabb: Aabb::default(),
        });
        for _ in 0..2 {
            assert_eq!(casting(&mut world, &plants), [true, true]);
            let mut stand_ins = world.query_filtered::<Entity, With<StandIn>>();
            let stand_in = stand_ins.single(&world).expect("one stand-in");
            assert_eq!(world.get::<ShadowedBy>(plants[0]).unwrap().0, stand_in);
            assert!(world.get::<ShadowedBy>(plants[1]).is_none());
            let stands_in = world.entity(stand_in);
            assert_eq!(
                stands_in.get::<ChildOf>(),
                world.entity(plants[0]).get::<ChildOf>()
            );
            assert!(!stands_in.contains::<VisibilityRange>());
            assert!(!stands_in.contains::<RenderLayers>());
            assert!(
                !stands_in.contains::<GardenDecoration>(),
                "the camera's height map would read the city again"
            );
            assert!(
                stands_in.contains::<HeldForFirstPicture>(),
                "the loading cover waits for a kind of material it does not know"
            );
            assert_eq!(stands_in.get::<Visibility>(), Some(&Visibility::Hidden));
            assert_eq!(
                stands_in.get::<GlobalTransform>(),
                Some(&(GlobalTransform::from_translation(middle) * plant_stands)),
                "Bevy works its place out again only in the next frame"
            );
        }
        move_to(&mut world, camera, Vec3::X * 5000.0);
        assert_eq!(casting(&mut world, &plants), [false, false]);
        assert_eq!(world.query::<&StandIn>().iter(&world).count(), 0);
        assert!(world.get::<ShadowedBy>(plants[0]).is_none());
    }

    #[test]
    fn any_of_two_active_cameras_brings_the_shadows_near_it() {
        let mut world = World::new();
        camera_at(&mut world, Vec3::ZERO);
        camera_at(&mut world, Vec3::X * 1000.0);
        let mut plants = chunk_of(&mut world, Vec3::ZERO, &[Vec3::X]);
        for middle in [Vec3::X * 500.0, Vec3::X * 1000.0] {
            plants.extend(chunk_of(&mut world, middle, &[middle]));
        }
        assert_eq!(casting(&mut world, &plants), [true, false, true]);
    }

    #[test]
    fn a_camera_that_is_off_brings_no_shadow() {
        let mut world = World::new();
        let camera = camera_at(&mut world, Vec3::ZERO);
        world.get_mut::<Camera>(camera).unwrap().is_active = false;
        let plants = chunk_of(&mut world, Vec3::ZERO, &[Vec3::X]);
        assert_eq!(casting(&mut world, &plants), [false]);
    }

    #[test]
    fn a_plant_in_the_corner_of_its_cell_is_looked_at_as_soon_as_it_can_cast() {
        let corner = Vec3::new(CELL_M / 2.0, 0.0, CELL_M / 2.0);
        let outward = Vec3::new(1.0, 0.0, 1.0).normalize();
        let chunk = GardenChunk {
            reach_m: 1000.0,
            roots: Aabb::from_min_max(-corner, corner),
        };
        assert!(chunk_is_near(
            &chunk,
            &GlobalTransform::IDENTITY,
            &[corner + outward * REACH_M]
        ));
    }

    #[test]
    fn switching_a_stationary_camera_off_and_on_changes_which_plants_cast() {
        let mut scene = Scene::seen_from(Vec3::ZERO);
        assert_eq!(scene.shows(scene.tree), FULL_SHADOW);
        scene
            .world
            .get_mut::<Camera>(scene.camera)
            .unwrap()
            .is_active = false;
        assert_eq!(scene.shown_after(&WAY_OUT).last(), Some(&NO_SHADOW));
        scene
            .world
            .get_mut::<Camera>(scene.camera)
            .unwrap()
            .is_active = true;
        assert_eq!(scene.shown_after(&WAY_IN).last(), Some(&FULL_SHADOW));
    }

    #[test]
    fn a_terrace_moving_under_a_still_camera_brings_its_shadows_with_it() {
        let mut scene = Scene::seen_from(Vec3::Y * 1700.0);
        let chunk = scene.world.get::<ChildOf>(scene.tree).unwrap().parent();
        for entity in [chunk, scene.tree] {
            move_to(&mut scene.world, entity, Vec3::Y * 1660.0);
        }
        assert_eq!(scene.shown_after(&WAY_IN).last(), Some(&FULL_SHADOW));
        scene.look_from(Vec3::Y * 1721.0);
        assert_eq!(scene.shown_after(&WAY_OUT).last(), Some(&NO_SHADOW));
    }

    #[test]
    fn small_steps_and_reversals_match_every_plants_exact_limit() {
        let mut scene = Scene::seen_from(FAR_AWAY);
        let places: Vec<_> = (0..1024)
            .map(|i| {
                Vec3::new(
                    (i % 32) as f32 * 2.0 - 31.0,
                    (i % 7) as f32,
                    (i / 32) as f32 * 2.0 - 31.0,
                )
            })
            .collect();
        let plants = chunk_of(&mut scene.world, Vec3::ZERO, &places);
        let chunk = scene.world.get::<ChildOf>(plants[0]).unwrap().parent();
        let mut checked = 0;
        let mut all = 0;
        for step in (0..160).chain((0..160).rev()) {
            let eye = Vec3::new(37.0 + step as f32 * 0.125, 3.0, 7.0);
            scene.look_from(eye);
            scene.frame(Duration::from_millis(32));
            let sample = scene.world.get::<NearTheCamera>(chunk).unwrap();
            checked += if sample.eyes == [eye] {
                plants.len()
            } else {
                sample.boundary.len()
            };
            all += plants.len();
            for (&plant, &at) in plants.iter().zip(&places) {
                let casts = scene.world.get::<NotShadowCaster>(plant).is_none();
                assert_eq!(casts, eye.distance(at) <= limit_m(at), "{at} from {eye}");
            }
        }
        assert!(checked < all / 4, "checked {checked} out of {all}");
    }

    #[test]
    fn a_new_child_and_another_camera_invalidate_a_nearby_sample() {
        let mut scene = Scene::seen_from(Vec3::ZERO);
        let root = Vec3::X * 62.0;
        let plants = chunk_of(&mut scene.world, Vec3::ZERO, &[Vec3::ZERO, root]);
        let chunk = scene.world.get::<ChildOf>(plants[0]).unwrap().parent();
        scene.frame(FADE);
        let new = scene
            .world
            .spawn((
                ChildOf(chunk),
                Mesh3d::default(),
                ThrowsNoShadow::default(),
                GlobalTransform::IDENTITY,
            ))
            .id();
        scene.frame(FADE);
        assert!(scene.world.get::<NotShadowCaster>(new).is_none());
        let second = camera_at(&mut scene.world, root);
        scene.frame(FADE);
        assert!(scene.world.get::<NotShadowCaster>(plants[1]).is_none());
        move_to(&mut scene.world, second, FAR_AWAY);
        scene.frame(FADE);
        assert!(scene.world.get::<NotShadowCaster>(plants[1]).is_some());
        scene.world.despawn(second);
        scene.frame(FADE);
        assert_eq!(
            scene.world.get::<NearTheCamera>(chunk).unwrap().eyes,
            [Vec3::ZERO]
        );
    }

    #[test]
    fn a_fade_that_finishes_after_a_full_scan_can_immediately_reverse() {
        let mut scene = Scene::seen_from(Vec3::X * (REACH_M - 0.25));
        let chunk = scene.world.get::<ChildOf>(scene.tree).unwrap().parent();
        // Keep the chunk near on both sides of this tree's cutoff.
        scene.world.get_mut::<GardenChunk>(chunk).unwrap().roots =
            Aabb::from_min_max(Vec3::ZERO, Vec3::X * 5.0);
        scene.look_from(Vec3::X * (REACH_M + 0.25));
        scene.frame(HALF_THE_PAINT);
        assert!(scene.world.get::<ShadowFade>(scene.tree).is_some());
        scene
            .world
            .get_mut::<GlobalTransform>(chunk)
            .unwrap()
            .set_changed();
        scene.frame(FADE);
        assert_eq!(scene.shows(scene.tree), NO_SHADOW);
        scene.look_from(Vec3::X * REACH_M);
        scene.frame(HALF_THE_MAP);
        assert_eq!(scene.shows(scene.tree), on_its_way(24));
    }

    #[test]
    fn shadow_shortcuts_agree_with_the_exact_cutoff_at_each_boundary() {
        let casts_a_shadow = |at, eyes: &[Vec3]| shadow_wanted(shadow_gap_m(at, eyes)) == FADE;
        for i in -512..512 {
            let at = Vec3::new(i as f32 * 0.37, 0.0, i as f32 * 0.91);
            let limit = limit_m(at);
            let far = at + Vec3::Y * (REACH_M + 1.0);
            assert!(!casts_a_shadow(at, &[]));
            for boundary in [NEAREST_LIMIT_M, limit, REACH_M] {
                for distance in [boundary.next_down(), boundary, boundary.next_up()] {
                    let eye = at + Vec3::Y * distance;
                    let expected = eye.distance(at) <= limit;
                    assert_eq!(casts_a_shadow(at, &[eye]), expected);
                    assert_eq!(casts_a_shadow(at, &[far, eye]), expected);
                    assert_eq!(casts_a_shadow(at, &[eye, far]), expected);
                }
            }
        }
    }

    #[test]
    fn the_limits_are_spread_over_the_last_part_of_the_reach() {
        let limits: Vec<f32> = (0..1000)
            .map(|step| limit_m(Vec3::new(step as f32 * 0.37, 0.0, step as f32 * 0.91)))
            .collect();
        assert!(
            limits
                .iter()
                .all(|limit| (NEAREST_LIMIT_M..=REACH_M).contains(limit))
        );
        for tenth in 0..10 {
            let from = NEAREST_LIMIT_M + tenth as f32 * (REACH_M - NEAREST_LIMIT_M) / 10.0;
            let to = from + (REACH_M - NEAREST_LIMIT_M) / 10.0;
            let count = limits.iter().filter(|&&limit| from <= limit && limit < to);
            assert!(count.count() > 50, "few limits from {from} to {to} m");
        }
    }

    /// What a plant or a stand-in shows.
    #[derive(Debug, PartialEq)]
    struct Shows {
        casts: bool,
        tag: Option<u32>,
        wears_twin: bool,
    }

    const NO_SHADOW: Shows = Shows {
        casts: false,
        tag: Some(OWN_SHADE),
        wears_twin: false,
    };

    const FULL_SHADOW: Shows = Shows {
        casts: true,
        tag: None,
        wears_twin: false,
    };

    /// A shadow on its way, with its tag at `tag`: above [`PAINT_STEPS`] the map is still filling,
    /// below it the painted shade is going.
    const fn on_its_way(tag: u32) -> Shows {
        Shows {
            casts: true,
            tag: Some(tag),
            wears_twin: true,
        }
    }

    /// A tree with a twin drawn for its material, and a camera that has already looked at it.
    struct Scene {
        world: World,
        schedule: Schedule,
        camera: Entity,
        tree: Entity,
        plain: Handle<GardenMaterial>,
        twin: Handle<GardenMaterial>,
    }

    impl Scene {
        fn seen_from(eye: Vec3) -> Self {
            let mut world = World::new();
            world.init_resource::<Time<Real>>();
            world.init_resource::<Assets<GardenMaterial>>();
            world.insert_resource(Warmth::already_warm());
            world.init_resource::<TwinsAtHand>();
            let mut materials = world.resource_mut::<Assets<GardenMaterial>>();
            let wind = WindUniform::new(1.0, BREEZE);
            let surface = garden_material(StandardMaterial::default(), wind, Handle::default());
            let twin = materials.add(thinned_twin(&surface));
            let plain = materials.add(surface);
            world.spawn((
                TwinSample { plain: plain.id() },
                MeshMaterial3d(twin.clone()),
            ));
            let tree = chunk_of(&mut world, Vec3::ZERO, &[Vec3::ZERO])[0];
            world.entity_mut(tree).insert(MeshMaterial3d(plain.clone()));
            let camera = camera_at(&mut world, eye);
            let mut schedule = Schedule::default();
            schedule.add_systems(cast_only_near_the_camera);
            let mut scene = Self {
                world,
                schedule,
                camera,
                tree,
                plain,
                twin,
            };
            scene.frame(Duration::ZERO);
            scene
        }

        fn frame(&mut self, passed: Duration) {
            self.world.resource_mut::<Time<Real>>().advance_by(passed);
            self.schedule.run(&mut self.world);
        }

        fn look_from(&mut self, eye: Vec3) {
            move_to(&mut self.world, self.camera, eye);
        }

        fn shows(&self, entity: Entity) -> Shows {
            let entity = self.world.entity(entity);
            let worn = entity.get::<MeshMaterial3d<GardenMaterial>>();
            let worn = worn.expect("a garden material").id();
            assert!(
                worn == self.plain.id() || worn == self.twin.id(),
                "one of its own two"
            );
            Shows {
                casts: !entity.contains::<NotShadowCaster>(),
                tag: entity.get::<MeshTag>().map(|tag| tag.value),
                wears_twin: worn == self.twin.id(),
            }
        }

        /// What the tree shows after each of these frames.
        fn shown_after(&mut self, frames: &[Duration]) -> Vec<Shows> {
            frames
                .iter()
                .map(|&passed| {
                    self.frame(passed);
                    self.shows(self.tree)
                })
                .collect()
        }

        fn with_a_stand_in(mut self) -> Self {
            self.world.entity_mut(self.tree).insert(StandInForm {
                mesh: Handle::default(),
                material: self.plain.clone(),
                transform: Transform::default(),
                aabb: Aabb::default(),
            });
            self
        }

        fn stand_ins(&mut self) -> Vec<Entity> {
            let mut stand_ins = self.world.query_filtered::<Entity, With<StandIn>>();
            stand_ins.iter(&self.world).collect()
        }

        /// How many plants and stand-ins wear the twin.
        fn twins_worn(&mut self) -> usize {
            let mut worn = self
                .world
                .query_filtered::<&MeshMaterial3d<GardenMaterial>, With<Mesh3d>>();
            let twin = self.twin.id();
            worn.iter(&self.world)
                .filter(|material| material.id() == twin)
                .count()
        }
    }

    #[test]
    fn a_shadow_comes_in_on_the_ground_and_then_the_crowns_shade_goes() {
        let mut scene = Scene::seen_from(FAR_AWAY);
        assert_eq!(scene.shows(scene.tree), NO_SHADOW);
        scene.look_from(Vec3::ZERO);
        assert_eq!(
            scene.shown_after(&WAY_IN),
            [on_its_way(24), on_its_way(16), on_its_way(8), FULL_SHADOW]
        );
    }

    #[test]
    fn a_shadow_goes_out_after_the_crowns_shade_has_come() {
        let mut scene = Scene::seen_from(Vec3::ZERO);
        assert_eq!(scene.shows(scene.tree), FULL_SHADOW);
        scene.look_from(FAR_AWAY);
        assert_eq!(
            scene.shown_after(&WAY_OUT),
            [on_its_way(8), on_its_way(16), on_its_way(24), NO_SHADOW]
        );
    }

    #[test]
    fn the_shadow_maps_fill_in_450_ms_and_then_the_paint_goes_in_250() {
        let mut scene = Scene::seen_from(FAR_AWAY);
        scene.look_from(Vec3::ZERO);
        let frames = [449, 1, 249, 1].map(Duration::from_millis);
        assert_eq!(
            scene.shown_after(&frames),
            [on_its_way(17), on_its_way(16), on_its_way(1), FULL_SHADOW]
        );
    }

    #[test]
    fn the_paint_comes_in_250_ms_and_then_the_shadow_maps_empty_in_450() {
        let mut scene = Scene::seen_from(Vec3::ZERO);
        scene.look_from(FAR_AWAY);
        let frames = [234, 16, 449, 1].map(Duration::from_millis);
        assert_eq!(
            scene.shown_after(&frames),
            [on_its_way(15), on_its_way(16), on_its_way(32), NO_SHADOW]
        );
    }

    #[test]
    fn a_plant_that_turns_back_between_the_halves_goes_on_from_where_it_is() {
        let mut scene = Scene::seen_from(FAR_AWAY);
        scene.look_from(Vec3::ZERO);
        assert_eq!(
            scene.shown_after(&WAY_IN[..2]),
            [on_its_way(24), on_its_way(16)]
        );
        scene.look_from(FAR_AWAY);
        assert_eq!(scene.shown_after(&[HALF_THE_MAP]), [on_its_way(24)]);
        scene.look_from(Vec3::ZERO);
        assert_eq!(
            scene.shown_after(&WAY_IN[1..]),
            [on_its_way(16), on_its_way(8), FULL_SHADOW]
        );
    }

    #[test]
    fn a_plant_that_turns_back_under_the_paint_goes_back_through_both_halves() {
        let mut scene = Scene::seen_from(FAR_AWAY);
        scene.look_from(Vec3::ZERO);
        assert_eq!(
            scene.shown_after(&WAY_IN[..3]),
            [on_its_way(24), on_its_way(16), on_its_way(8)]
        );
        scene.look_from(FAR_AWAY);
        assert_eq!(
            scene.shown_after(&WAY_OUT[1..]),
            [on_its_way(16), on_its_way(24), NO_SHADOW]
        );
    }

    #[test]
    fn a_stand_in_fades_with_its_plant_and_lives_until_the_shadow_is_gone() {
        let mut scene = Scene::seen_from(FAR_AWAY).with_a_stand_in();
        scene.look_from(Vec3::ZERO);
        let coming_in = [on_its_way(24), on_its_way(16), on_its_way(8), FULL_SHADOW];
        for (passed, expected) in WAY_IN.into_iter().zip(coming_in) {
            scene.frame(passed);
            let [stand_in] = scene.stand_ins()[..] else {
                panic!("one stand-in coming in, to show {expected:?}");
            };
            assert_eq!(scene.shows(stand_in), expected);
        }
        scene.look_from(FAR_AWAY);
        let going_out = [on_its_way(8), on_its_way(16), on_its_way(24)];
        for (passed, expected) in WAY_OUT.into_iter().zip(going_out) {
            scene.frame(passed);
            let [stand_in] = scene.stand_ins()[..] else {
                panic!("one stand-in going out, to show {expected:?}");
            };
            assert_eq!(scene.shows(stand_in), expected);
        }
        scene.frame(HALF_THE_MAP);
        assert_eq!(scene.stand_ins(), []);
        assert!(scene.world.get::<ShadowedBy>(scene.tree).is_none());
    }

    #[test]
    fn no_plant_and_no_stand_in_wears_a_twin_once_its_shadow_has_come_or_gone() {
        let mut scene = Scene::seen_from(FAR_AWAY).with_a_stand_in();
        for (eye, way) in [(Vec3::ZERO, WAY_IN), (FAR_AWAY, WAY_OUT)] {
            scene.look_from(eye);
            scene.shown_after(&way[..2]);
            assert_eq!(scene.twins_worn(), 2, "on the way to {eye}");
            scene.shown_after(&way[2..]);
            assert_eq!(scene.twins_worn(), 0, "at rest, seen from {eye}");
        }
    }

    #[test]
    fn a_plant_at_rest_is_not_written() {
        let mut scene = Scene::seen_from(FAR_AWAY);
        scene.look_from(Vec3::ZERO);
        scene.shown_after(&WAY_IN);
        scene.world.clear_trackers();
        scene.frame(HALF_THE_MAP);
        let tree = scene.world.entity(scene.tree);
        let material = tree.get_ref::<MeshMaterial3d<GardenMaterial>>().unwrap();
        assert!(!material.is_changed());
        assert!(!tree.contains::<ShadowFade>());
    }

    /// See `warming.rs`: warm says the twins' pipelines are made and their materials are on the
    /// card.
    #[test]
    fn before_the_twins_pipelines_are_made_a_shadow_switches_at_once() {
        let mut scene = Scene::seen_from(FAR_AWAY);
        scene.world.insert_resource(Warmth::default());
        scene.look_from(Vec3::ZERO);
        assert_eq!(scene.shown_after(&[HALF_THE_MAP]), [FULL_SHADOW]);
    }

    #[test]
    fn a_fade_under_way_ends_at_once_when_the_twins_are_no_longer_ready() {
        let mut scene = Scene::seen_from(FAR_AWAY);
        scene.look_from(Vec3::ZERO);
        scene.shown_after(&[HALF_THE_MAP]);
        scene.world.insert_resource(Warmth::default());
        assert_eq!(scene.shown_after(&[HALF_THE_MAP]), [FULL_SHADOW]);
    }

    #[test]
    fn a_twin_takes_what_has_changed_in_its_plain_material_in_the_picture_it_is_worn() {
        let mut scene = Scene::seen_from(FAR_AWAY);
        let wind = WindUniform::new(2.0, 0.0);
        let glow = LinearRgba::rgb(0.5, 0.25, 0.125);
        let mut materials = scene.world.resource_mut::<Assets<GardenMaterial>>();
        let mut plain = materials.get_mut(&scene.plain).unwrap();
        plain.extension.wind = wind;
        plain.base.diffuse_transmission = 0.25;
        plain.base.emissive = glow;
        drop(plain);

        scene.look_from(Vec3::ZERO);

        assert_eq!(scene.shown_after(&[HALF_THE_MAP]), [on_its_way(24)]);
        let materials = scene.world.resource::<Assets<GardenMaterial>>();
        let twin = materials.get(&scene.twin).unwrap();
        assert_eq!(twin.extension.wind, wind);
        assert_eq!(twin.base.diffuse_transmission, 0.25);
        assert_eq!(twin.base.emissive, glow);
        assert_eq!(twin.extension.in_shadow_maps, InShadowMaps::Thinned);
    }

    #[test]
    fn many_plants_on_their_way_look_the_twins_through_once_in_a_picture() {
        const MORE: usize = 100;
        let mut scene = Scene::seen_from(FAR_AWAY);
        let places: Vec<Vec3> = (0..MORE).map(|step| Vec3::X * step as f32 * 0.01).collect();
        for tree in chunk_of(&mut scene.world, Vec3::ZERO, &places) {
            let plain = MeshMaterial3d(scene.plain.clone());
            scene.world.entity_mut(tree).insert(plain);
        }
        scene.frame(Duration::ZERO);
        scene.look_from(Vec3::ZERO);

        let [on_the_way @ .., last] = WAY_IN;
        for (picture, passed) in on_the_way.into_iter().enumerate() {
            scene.world.resource_mut::<TwinsAtHand>().work = TwinWork::default();
            scene.frame(passed);
            assert_eq!(scene.twins_worn(), MORE + 1, "picture {picture}");
            let work = scene.world.resource::<TwinsAtHand>().work;
            let once = TwinWork {
                gathered: 1,
                compared: 1,
            };
            assert_eq!(work, once, "picture {picture}");
            let held = &scene.world.resource::<TwinsAtHand>().by_plain;
            assert!(held.is_empty(), "nothing is held after picture {picture}");
        }
        scene.frame(last);
        scene.world.resource_mut::<TwinsAtHand>().work = TwinWork::default();
        scene.frame(last);
        let work = scene.world.resource::<TwinsAtHand>().work;
        assert_eq!(work, TwinWork::default(), "nothing fades");
    }

    #[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
    struct Between;

    /// Whether `wanted`, added to the game's `PostUpdate`, asks for the opposite of an order that
    /// is set there already. It must name a system of the game, for then Bevy's error says so: a
    /// crossed dependency where the game orders a system by the name of another, and a cycle among
    /// the systems themselves where it chains the two.
    fn contradicts_the_games_order<M>(
        test: &str,
        wanted: impl IntoScheduleConfigs<InternedSystemSet, M>,
    ) -> bool {
        let scratch = Scratch::new(test);
        std::fs::write(scratch.0.join("settings.txt"), "game.gardens = off\n")
            .expect("a settings file");
        let mut app = live_home_app(&scratch, |_| {});
        app.configure_sets(PostUpdate, wanted);
        let built = app
            .world_mut()
            .try_schedule_scope(PostUpdate, |world, schedule| {
                schedule.initialize(world).map(|_| ())
            })
            .expect("the game has a PostUpdate schedule");
        match built {
            Ok(()) => false,
            Err(
                ScheduleBuildError::CrossDependency(_)
                | ScheduleBuildError::FlatDependencySort(DiGraphToposortError::Cycle(_)),
            ) => true,
            Err(other) => panic!("another fault: {other:?}"),
        }
    }

    /// Bevy lists the entities with a changed material after the asset events (`material.rs`).
    #[test]
    fn the_materials_are_swapped_before_bevy_looks_for_the_changed_ones() {
        assert!(contradicts_the_games_order(
            "gardens-casting-order-assets",
            AssetEventSystems.before(cast_only_near_the_camera)
        ));
    }

    #[test]
    fn the_twins_are_compared_after_the_hour_has_lit_the_plain_materials() {
        assert!(contradicts_the_games_order(
            "gardens-casting-order-hour",
            Between
                .after(cast_only_near_the_camera)
                .before(light_the_plants)
        ));
    }

    /// A shadow is written as a whole tag, and the change of the plant's form is added to it.
    #[test]
    fn the_shadows_write_their_tags_before_the_forms_add_their_share() {
        assert!(contradicts_the_games_order(
            "gardens-casting-order-forms",
            Between
                .after(change_the_forms)
                .before(cast_only_near_the_camera)
        ));
        assert!(!contradicts_the_games_order(
            "gardens-casting-order-forms-as-it-is",
            Between
                .after(cast_only_near_the_camera)
                .before(change_the_forms)
        ));
    }

    #[test]
    fn what_stands_within_reach_when_it_is_planted_has_its_full_shadow_at_once() {
        let mut scene = Scene::seen_from(Vec3::ZERO);
        let planted = chunk_of(&mut scene.world, Vec3::ZERO, &[Vec3::X])[0];
        scene
            .world
            .entity_mut(planted)
            .insert(MeshMaterial3d(scene.plain.clone()));
        scene.frame(HALF_THE_MAP);
        assert_eq!(scene.shows(planted), FULL_SHADOW);
    }

    #[test]
    fn a_camera_that_has_just_opened_sees_whole_shadows() {
        let mut scene = Scene::seen_from(FAR_AWAY);
        camera_at(&mut scene.world, Vec3::ZERO);
        assert_eq!(scene.shown_after(&[HALF_THE_MAP]), [FULL_SHADOW]);
    }

    /// The chunk is out of reach after the jump and not looked into again.
    #[test]
    fn a_jump_away_takes_every_shadow_of_the_chunk_within_one_way_out() {
        let mut scene = Scene::seen_from(Vec3::ZERO);
        scene.look_from(FAR_AWAY);
        scene.shown_after(&WAY_OUT);
        assert_eq!(scene.shows(scene.tree), NO_SHADOW);
        let mut marked = scene.world.query_filtered::<(), With<NearTheCamera>>();
        assert_eq!(marked.iter(&scene.world).count(), 0);
    }
}
