//! Which plants are drawn into which of the sun's shadow maps.
//!
//! Bevy lists for each map every plant that throws a shadow in the box round the map, and each is
//! drawn there with all the triangles of its close mesh: up to 250,000 for a tree, four times a
//! picture. Three things change those lists after Bevy has made them.
//!
//! - **The stand-in.** From the second map on a plant with a close mesh is drawn with its detail
//!   mesh, by an entity of its own. That one is hidden, so that no camera and no light lists it: the
//!   renderer draws what a list names and never asks whether it is hidden. Another render layer
//!   would not do, for the renderer compares the sun's layers with it again. It has no
//!   `VisibilityRange`, because Bevy would leave it out on the card at the close mesh's distances.
//! - **The reach.** A map takes only the plants whose shadow can fall into the part of the view that
//!   is read from it. `caster_planes.rs` leaves out whatever stands beside that part as the sun sees
//!   it. This leaves out as well what stands behind it, and works where that rule has no ground to
//!   go by. A shadow is followed down to the island's keel, or only as far as it is known to go.
//!   A map that stays standing (`preview_light/far_maps.rs`) is not cut to the view this way: it is
//!   still read when the view has moved.
//! - **The record.** While the light reads the recorded sun shadows (`art/sun_record.rs`), a plant
//!   goes out of every map, a kept one too, where the record alone lights all that it can shade for
//!   as long as it throws a shadow at all: no place there asks a map. A kept map is read in later
//!   pictures than its own, so this asks nothing of where the plant is seen from in this one. Only
//!   the lists change, so every plant is back in them in the picture in which the record goes.
//!
//! No `gt_*` crate has casters.

use bevy::{
    camera::{
        primitives::Aabb,
        visibility::{
            CascadesVisibleEntities, NoAutoAabb, SetViewVisibility, ViewVisibility,
            VisibilitySystems,
        },
    },
    light::{
        CascadeShadowConfig, Cascades, NotShadowCaster, SimulationLightSystems, cascade::Cascade,
    },
    math::{Affine3A, Vec3A},
    prelude::*,
};

use super::{casting::REACH_M, planting::GardenDecoration, wind::GardenMaterial};
use crate::{
    AppState,
    home::{
        art::{
            city::HeldForFirstPicture,
            sun_record::{
                RecordCarried, RecordInUse,
                index::SunRecordIndex,
                recorded_light::{ALONE_WITHIN_M, is_wholly_recorded, to_the_recorded_sun},
            },
        },
        driver::HomeLook,
        preview_light::far_maps::{FarMaps, FarMapsDecided},
    },
};

/// The first map drawn with the stand-ins. The one before it shows a leaf's own edge.
const FIRST_COARSE_MAP: usize = 1;
/// Lower than the island's keel, at 1,446 m, on which the last shadows fall.
const LOWEST_M: f32 = 1_400.0;
/// A traced length holds only while the sun stands this near to where it was traced, 0.1 degrees.
/// Between two directions of length one, this near, the distance is the angle in radians.
const SAME_SUN: f32 = 0.1 * std::f32::consts::PI / 180.0;
/// Under a sun as low as this a shadow falls across the whole city, and no plant is left out.
const LOWEST_SUN: f32 = 0.05;
/// How far aside of a place `sun_penumbra.wesl` may read a map: this much, and so many of the map's
/// texels. Bevy's offset and filter take five texels, and four fifths of the widest soft edge the rest.
const LOOK_ASIDE_M: f32 = 3.0;
const LOOK_ASIDE_TEXELS: f32 = 9.0;

pub(super) fn add(app: &mut App) {
    app.add_systems(
        PostUpdate,
        choose_the_casters
            .after(SimulationLightSystems::CheckLightVisibility)
            .after(FarMapsDecided)
            .after(RecordCarried)
            .before(VisibilitySystems::MarkNewlyHiddenEntitiesInvisible)
            .run_if(in_state(AppState::Home)),
    );
}

/// On a close mesh whose plant has a detail mesh too: what its stand-in is made of.
#[derive(Component, Clone)]
pub(super) struct StandInForm {
    pub(super) mesh: Handle<Mesh>,
    pub(super) material: Handle<GardenMaterial>,
    pub(super) transform: Transform,
    pub(super) aabb: Aabb,
}

/// On a close mesh that throws a shadow: the entity that throws it in the coarser maps.
#[derive(Component)]
pub(super) struct ShadowedBy(pub(super) Entity);

/// On that entity.
#[derive(Component)]
pub(super) struct StandIn;

/// On a planted mesh whose plant's shadow was traced through the city.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub(super) struct TracedShadow {
    /// How far along the sun's ray, from the middle of the plant's box, the shadow was traced to
    /// go, on lines 2.5 cm apart.
    pub(super) length_m: f32,
    /// The direction to the sun for which that holds, of length one.
    pub(super) to_sun: Vec3A,
}

impl TracedShadow {
    /// The length under a sun in the direction `to_sun`: `None` under another sun than the traced.
    fn length_under(&self, to_sun: Vec3A) -> Option<f32> {
        (self.to_sun.distance(to_sun) < SAME_SUN).then_some(self.length_m)
    }
}

impl StandInForm {
    /// Puts the stand-in into the plant's chunk, which stands at `chunk_stands`: this frame's
    /// places have been worked out already.
    pub(super) fn spawn(
        &self,
        commands: &mut Commands,
        chunk: Entity,
        chunk_stands: &GlobalTransform,
    ) -> ShadowedBy {
        let stand_in = commands.spawn((
            StandIn,
            ChildOf(chunk),
            Mesh3d(self.mesh.clone()),
            MeshMaterial3d(self.material.clone()),
            self.transform,
            *chunk_stands * self.transform,
            self.aabb,
            NoAutoAabb,
            Visibility::Hidden,
            HeldForFirstPicture,
            Pickable::IGNORE,
        ));
        ShadowedBy(stand_in.id())
    }
}

type Plants<'w, 's> = Query<
    'w,
    's,
    (
        &'static GlobalTransform,
        &'static Aabb,
        Option<&'static ShadowedBy>,
        Option<&'static TracedShadow>,
    ),
    (With<GardenDecoration>, Without<NotShadowCaster>),
>;

fn choose_the_casters(
    mut suns: Query<(
        &GlobalTransform,
        &CascadeShadowConfig,
        &Cascades,
        &mut CascadesVisibleEntities,
    )>,
    cameras: Query<(&GlobalTransform, &Projection)>,
    far_maps: Option<Res<FarMaps>>,
    record: RecordInUse,
    look: Option<Res<HomeLook>>,
    plants: Plants,
    mut stand_ins: Query<&mut ViewVisibility, With<StandIn>>,
) {
    // Bevy already excludes NotShadowCaster. From above the gardens there are usually
    // no plant casters at all, so leave the city's lists alone.
    if plants.is_empty() {
        return;
    }
    let has_stand_ins = !stand_ins.is_empty();
    let record = record
        .index()
        .zip(look.map(|look| look.table.root_height_m()))
        .map(|(index, city_level_m)| RecordOverTheCity {
            index,
            city_level_m,
        });
    for (sun, config, cascades, mut lists) in &mut suns {
        let to_sun = Vec3A::from(*sun.back());
        let record = record
            .as_ref()
            .filter(|_| to_sun.distance(to_the_recorded_sun()) < SAME_SUN);
        for (view, lists) in &mut lists.entities {
            let (Ok((camera, Projection::Perspective(lens))), Some(maps)) =
                (cameras.get(*view), cascades.cascades.get(view))
            else {
                continue;
            };
            for (map, (list, cascade)) in lists.iter_mut().zip(maps).enumerate() {
                if list.entities.is_empty() {
                    continue;
                }
                let kept = far_maps.as_ref().is_some_and(|far| far.keeps(map));
                let read = (!kept && to_sun.y > LOWEST_SUN)
                    .then(|| ReadPart::of_map(map, cascade, config, camera, lens));
                let substitute = has_stand_ins && map >= FIRST_COARSE_MAP;
                select_casters(
                    &mut list.entities,
                    &plants,
                    substitute.then_some(&mut stand_ins),
                    record,
                    read.as_ref(),
                    to_sun,
                );
            }
        }
    }
}

/// Look up each caster once. Only a plant that survives both tests can show its stand-in.
fn select_casters(
    casters: &mut Vec<Entity>,
    plants: &Plants,
    mut stand_ins: Option<&mut Query<&mut ViewVisibility, With<StandIn>>>,
    record: Option<&RecordOverTheCity>,
    read: Option<&ReadPart>,
    to_sun: Vec3A,
) {
    if record.is_none() && read.is_none() && stand_ins.is_none() {
        return;
    }
    let mut replaced = false;
    casters.retain_mut(|caster| {
        let Ok((stands, bounds, shadow, traced)) = plants.get(*caster) else {
            return true;
        };
        if record.is_some() || read.is_some() {
            let way = ShadowWay::of(stands, bounds, traced, to_sun);
            if record.is_some_and(|record| record.tells_all_of(stands, bounds, &way))
                || read.is_some_and(|read| !read.can_be_shaded(&way))
            {
                return false;
            }
        }
        if let Some(&ShadowedBy(stand_in)) = shadow
            && let Some(stand_ins) = &mut stand_ins
            && let Ok(mut drawn) = stand_ins.get_mut(stand_in)
        {
            // Without this Bevy does not hand it to the renderer.
            drawn.set_visible();
            *caster = stand_in;
            replaced = true;
        }
        true
    });
    // Bevy sorted the list. Retaining a subset preserves its order, replacing IDs may not.
    if replaced {
        casters.sort_unstable();
    }
}

/// The part of the view that is read from one map, in the camera's own space.
struct ReadPart {
    camera_from_world: Affine3A,
    planes: [(Vec3A, f32); 6],
    look_aside_m: f32,
}

impl ReadPart {
    fn of_map(
        map: usize,
        cascade: &Cascade,
        config: &CascadeShadowConfig,
        camera: &GlobalTransform,
        lens: &PerspectiveProjection,
    ) -> Self {
        // The shader filters a wide edge of the map before in this one (`sun_penumbra.wesl`), so
        // this one is read from where the map before it begins.
        let near_m = map.checked_sub(2).map_or(0.0, |ends| {
            (1.0 - config.overlap_proportion) * config.bounds[ends]
        });
        let half_height = (0.5 * lens.fov).tan();
        let half_width = half_height * lens.aspect_ratio;
        let side = |x: f32, y: f32, half: f32| (Vec3A::new(x, y, half).normalize(), 0.0);
        Self {
            camera_from_world: camera.affine().inverse(),
            planes: [
                (Vec3A::Z, -near_m),
                (Vec3A::NEG_Z, config.bounds[map]),
                side(1.0, 0.0, half_width),
                side(-1.0, 0.0, half_width),
                side(0.0, 1.0, half_height),
                side(0.0, -1.0, half_height),
            ],
            look_aside_m: LOOK_ASIDE_M + LOOK_ASIDE_TEXELS * cascade.texel_size,
        }
    }

    /// Whether a ball that moves from one place to the other can touch the part. In doubt yes: it
    /// is no only where the ball stays on the far side of one of the part's planes.
    fn can_be_shaded(&self, way: &ShadowWay) -> bool {
        let ends = [way.from, way.to].map(|end| self.camera_from_world.transform_point3a(end));
        let radius_m = way.radius_m + self.look_aside_m;
        self.planes.iter().all(|&(outward, plane_m)| {
            ends.iter()
                .any(|end| end.dot(outward) - plane_m <= radius_m)
        })
    }
}

/// The way of a plant's shadow: a ball round the plant that goes from the middle of its box down
/// the sun's ray.
struct ShadowWay {
    from: Vec3A,
    to: Vec3A,
    radius_m: f32,
}

impl ShadowWay {
    /// Under a sun higher than [`LOWEST_SUN`].
    fn of(
        stands: &GlobalTransform,
        bounds: &Aabb,
        traced: Option<&TracedShadow>,
        to_sun: Vec3A,
    ) -> Self {
        let from = stands.affine().transform_point3a(bounds.center);
        let radius_m = stands.radius_vec3a(bounds.half_extents);
        let to_the_keel_m = (from.y + radius_m - LOWEST_M).max(0.0) / to_sun.y;
        let down_m = traced
            .and_then(|traced| traced.length_under(to_sun))
            .map_or(to_the_keel_m, |length_m| length_m.min(to_the_keel_m));
        Self {
            from,
            to: from - to_sun * down_m,
            radius_m,
        }
    }

    fn length_m(&self) -> f32 {
        self.from.distance(self.to)
    }
}

/// Whether the record alone counts wherever such a plant can shade while it throws a shadow at all.
/// It throws only within [`REACH_M`] of the eye (`casting.rs`). From where it stands no part of its
/// box is farther than the box's diameter, and its shadow goes on from there for its length.
fn fits_the_records_reach(shadow_m: f32, box_diameter_m: f32) -> bool {
    REACH_M + shadow_m + box_diameter_m <= ALONE_WITHIN_M
}

/// The record in use, with the city's level, over which the places on the record's plane are
/// counted.
struct RecordOverTheCity<'a> {
    index: &'a SunRecordIndex,
    city_level_m: f32,
}

impl RecordOverTheCity<'_> {
    /// Whether the record alone lights all that a plant with these bounds can shade, itself too.
    fn tells_all_of(&self, stands: &GlobalTransform, bounds: &Aabb, way: &ShadowWay) -> bool {
        fits_the_records_reach(way.length_m(), 2.0 * way.radius_m)
            && is_wholly_recorded(self.index, self.city_level_m, stands, bounds)
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, TAU};

    use bevy::{
        camera::visibility::{RenderLayers, VisibleMeshEntities},
        ecs::system::RunSystemOnce,
        light::LightPlugin,
    };
    use gt_synth::XorShift64;
    use serde_json::json;

    use super::{
        super::{
            GardenChoice,
            far::FarGreen,
            layout::{fixtures, read_release},
            planting::{self, GardenSpecies, MeshRequests},
            tiers::ViewLines,
        },
        *,
    };
    use crate::{
        home::{
            art::{
                city::installed_register_digest,
                sun_record::{
                    fixtures::{Pictures, add_with_a_hung_record, put},
                    recorded_light::{fixtures::full_size_index, tests::share_of_the_record},
                },
            },
            layout::builtin_table,
            sun_shadows::SunShadows,
            text::HomeText,
        },
        tests::Scratch,
    };

    const EYE: Vec3 = Vec3::new(0.0, 1_610.0, 0.0);
    const PLANT_RADIUS_M: f32 = 1.0;

    /// Four maps as Home's sun has them, of a texel each that is small beside the plants.
    fn config() -> CascadeShadowConfig {
        CascadeShadowConfig {
            bounds: vec![12.0, 90.0, 600.0, 3_900.0],
            overlap_proportion: 0.2,
            minimum_distance: 0.1,
        }
    }

    fn cascade() -> Cascade {
        Cascade {
            world_from_cascade: Mat4::IDENTITY,
            clip_from_cascade: Mat4::IDENTITY,
            clip_from_world: Mat4::IDENTITY,
            texel_size: 0.01,
        }
    }

    /// An eye that looks along -Z, level with the horizon.
    fn camera() -> GlobalTransform {
        GlobalTransform::from_translation(EYE)
    }

    fn lens() -> PerspectiveProjection {
        PerspectiveProjection {
            fov: FRAC_PI_4,
            aspect_ratio: 16.0 / 9.0,
            ..default()
        }
    }

    fn plant_bounds() -> Aabb {
        Aabb {
            center: Vec3A::ZERO,
            half_extents: Vec3A::splat(PLANT_RADIUS_M / 3.0_f32.sqrt()),
        }
    }

    fn overhead() -> Vec3A {
        Vec3A::Y
    }

    /// Whether a plant this far from the eye can shade what is read from the map.
    fn shades(map: usize, from_the_eye: Vec3, to_sun: Vec3A) -> bool {
        let read = ReadPart::of_map(map, &cascade(), &config(), &camera(), &lens());
        let stands = GlobalTransform::from_translation(EYE + from_the_eye);
        read.can_be_shaded(&ShadowWay::of(&stands, &plant_bounds(), None, to_sun))
    }

    #[test]
    fn a_plant_over_the_picture_shades_it_and_one_under_it_does_not() {
        assert!(shades(0, Vec3::new(0.0, 30.0, -8.0), overhead()));
        assert!(!shades(0, Vec3::new(0.0, -30.0, -8.0), overhead()));
    }

    #[test]
    fn a_plant_out_of_the_picture_shades_it_only_when_its_shadow_falls_there() {
        let beside = Vec3::new(40.0, 20.0, -20.0);
        assert!(!shades(1, beside, overhead()));
        let sun_beyond_it = Vec3A::new(2.0, 1.0, 0.0).normalize();
        assert!(shades(1, beside, sun_beyond_it));
        let sun_on_the_other_side = Vec3A::new(-2.0, 1.0, 0.0).normalize();
        assert!(!shades(1, beside, sun_on_the_other_side));
    }

    #[test]
    fn a_plant_behind_the_eye_shades_nothing_of_a_far_map() {
        let behind = Vec3::new(0.0, 5.0, 50.0);
        for map in 0..4 {
            assert!(!shades(map, behind, overhead()), "map {map}");
        }
    }

    /// The shader looks up a wide edge of one map in the next.
    #[test]
    fn a_map_takes_the_plants_of_the_map_before_it_too() {
        let near = Vec3::new(0.0, 5.0, -6.0);
        assert!(shades(0, near, overhead()));
        assert!(shades(1, near, overhead()));
        assert!(!shades(3, near, overhead()));
        let far = Vec3::new(0.0, 5.0, -50.0);
        assert!(!shades(0, far, overhead()));
        assert!(shades(1, far, overhead()));
        assert!(shades(2, far, overhead()));
    }

    #[test]
    fn a_plant_just_past_the_pictures_edge_is_kept_as_far_as_the_shader_looks_aside() {
        let edge_m = 50.0 * (FRAC_PI_4 / 2.0).tan() * 16.0 / 9.0;
        let past_the_edge = |metres: f32| Vec3::new(edge_m + metres, 0.0, -50.0);
        assert!(shades(1, past_the_edge(LOOK_ASIDE_M), overhead()));
        assert!(!shades(1, past_the_edge(LOOK_ASIDE_M + 10.0), overhead()));
    }

    /// The two lengths the look aside is counted from.
    #[test]
    fn the_shader_looks_no_farther_aside_than_it_did() {
        let shader = include_str!("../../preview_light/sun_penumbra.wesl");
        for constant in [
            "const LOOK_ASIDE: f32 = 1.6;",
            "const WIDEST_EDGE_M: f32 = 1.2;",
        ] {
            assert!(shader.contains(constant), "{constant}");
        }
    }

    #[test]
    fn under_a_sun_on_the_horizon_every_plant_is_kept() {
        let mut world = World::new();
        let plant = plant_at(&mut world, Vec3::new(500.0, 0.0, 500.0));
        let view = sun_over(&mut world, &[plant]);
        turn_the_sun(&mut world, Vec3A::X);
        world.run_system_once(choose_the_casters).unwrap();
        assert_eq!(lists_of(&mut world, view), vec![vec![plant]; 4]);
    }

    /// The places a ray meets on its way through the plant and on are never missed: whatever is
    /// seen in a map's part and has a plant between it and the sun, has that plant in its map.
    #[test]
    fn no_place_in_the_picture_loses_a_plant_that_shades_it() {
        let config = config();
        let half_height = (FRAC_PI_4 / 2.0).tan();
        for to_sun in [
            Vec3A::new(-3.0, 5.0, 2.0),
            Vec3A::new(5.0, 1.0, 0.0),
            Vec3A::new(0.1, 1.0, -4.0),
        ]
        .map(Vec3A::normalize)
        {
            for (map, &far_m) in config.bounds.iter().enumerate() {
                let near_m = map
                    .checked_sub(1)
                    .map_or(0.1, |before| 0.8 * config.bounds[before]);
                for step in 0..200_u16 {
                    let share = |stride: u16| f32::from(step * stride % 200) / 199.0;
                    let depth_m = near_m + (far_m - near_m) * share(37);
                    let seen = Vec3::new(
                        (2.0 * share(71) - 1.0) * half_height * 16.0 / 9.0 * depth_m,
                        (2.0 * share(113) - 1.0) * half_height * depth_m,
                        -depth_m,
                    );
                    if seen.y + EYE.y < LOWEST_M {
                        continue;
                    }
                    let plant = seen + Vec3::from(to_sun) * 60.0 * share(151);
                    assert!(shades(map, plant, to_sun), "map {map}: {plant} over {seen}");
                }
            }
        }
    }

    /// A sun overhead and a camera, with every plant in all four of the sun's lists.
    fn sun_over(world: &mut World, plants: &[Entity]) -> Entity {
        sun_over_an_eye(world, plants, camera())
    }

    /// The same sun over another camera. Bevy sorts each list after merging its thread queues.
    fn sun_over_an_eye(world: &mut World, plants: &[Entity], eye: GlobalTransform) -> Entity {
        let view = world.spawn((eye, Projection::Perspective(lens()))).id();
        let mut entities = plants.to_vec();
        entities.sort_unstable();
        let lists = (0..4)
            .map(|_| VisibleMeshEntities {
                entities: entities.clone(),
            })
            .collect();
        let sun = Transform::from_rotation(Quat::from_rotation_x(-FRAC_PI_2));
        world.spawn((
            GlobalTransform::from(sun),
            config(),
            Cascades {
                cascades: std::iter::once((view, vec![cascade(); 4])).collect(),
            },
            CascadesVisibleEntities {
                entities: std::iter::once((view, lists)).collect(),
            },
        ));
        view
    }

    fn plant_at(world: &mut World, from_the_eye: Vec3) -> Entity {
        plant_standing(world, EYE + from_the_eye)
    }

    fn plant_standing(world: &mut World, at: Vec3) -> Entity {
        world
            .spawn((
                GardenDecoration("p close".to_owned()),
                GlobalTransform::from_translation(at),
                plant_bounds(),
            ))
            .id()
    }

    fn lists_of(world: &mut World, view: Entity) -> Vec<Vec<Entity>> {
        let mut suns = world.query::<&CascadesVisibleEntities>();
        suns.single(world).unwrap().entities[&view]
            .iter()
            .map(|list| list.entities.clone())
            .collect()
    }

    #[test]
    fn distant_gardens_leave_bevys_city_lists_untouched() {
        let mut world = World::new();
        let plant = plant_at(&mut world, Vec3::NEG_Z * 100.0);
        world.entity_mut(plant).insert(NotShadowCaster);
        let wall = world.spawn_empty().id();
        let view = sun_over(&mut world, &[wall]);
        world.clear_trackers();

        world.run_system_once(choose_the_casters).unwrap();

        let mut suns = world.query::<Ref<CascadesVisibleEntities>>();
        assert!(!suns.single(&world).unwrap().is_changed());
        assert_eq!(lists_of(&mut world, view), vec![vec![wall]; 4]);
    }

    #[test]
    fn replacing_a_plant_restores_order_and_leaves_a_missing_stand_in_alone() {
        let mut world = World::new();
        let plant = plant_at(&mut world, Vec3::NEG_Z * 6.0);
        let wall = world.spawn_empty().id();
        let other = plant_at(&mut world, Vec3::NEG_Z * 7.0);
        let stand_in = world.spawn((StandIn, ViewVisibility::default())).id();
        world.entity_mut(plant).insert(ShadowedBy(stand_in));
        world
            .entity_mut(other)
            .insert(ShadowedBy(Entity::PLACEHOLDER));
        let view = sun_over(&mut world, &[plant, wall, other]);
        let before = lists_of(&mut world, view);
        world.run_system_once(choose_the_casters).unwrap();

        let after = lists_of(&mut world, view);
        assert_eq!(after[0], before[0]);
        let mut expected = vec![wall, other, stand_in];
        expected.sort_unstable();
        assert_eq!(after[1], expected);
        assert!(world.get::<ViewVisibility>(stand_in).unwrap().get());
    }

    #[test]
    fn a_close_mesh_shades_the_first_map_itself_and_the_others_by_its_stand_in() {
        let mut world = World::new();
        let plant = plant_at(&mut world, Vec3::new(0.0, 2.0, -6.0));
        let stand_in = world.spawn((StandIn, ViewVisibility::default())).id();
        world.entity_mut(plant).insert(ShadowedBy(stand_in));
        let view = sun_over(&mut world, &[plant]);
        world.run_system_once(choose_the_casters).unwrap();
        let lists = lists_of(&mut world, view);
        assert_eq!(lists[..3], [vec![plant], vec![stand_in], vec![stand_in]]);
        assert!(world.get::<ViewVisibility>(stand_in).unwrap().get());
    }

    /// What Bevy's `extract_meshes_for_gpu_building` and `queue_shadows` ask of an entity that a
    /// list names, before they draw it into a map of the sun.
    fn the_renderer_draws(world: &World, sun: Entity, caster: Entity) -> bool {
        let layers = |entity| {
            world
                .get::<RenderLayers>(entity)
                .cloned()
                .unwrap_or_default()
        };
        world.get::<ViewVisibility>(caster).unwrap().get()
            && world.get::<Mesh3d>(caster).is_some()
            && world.get::<NotShadowCaster>(caster).is_none()
            && layers(sun).intersects(&layers(caster))
    }

    /// A stand-in that a list names and the renderer passes over takes the plant's shadow away.
    #[test]
    fn the_renderer_draws_every_stand_in_that_a_list_names() {
        let mut world = World::new();
        let chunk_stands = GlobalTransform::from_translation(EYE);
        let form = StandInForm {
            mesh: Handle::default(),
            material: Handle::default(),
            transform: Transform::from_xyz(0.0, 2.0, -6.0),
            aabb: plant_bounds(),
        };
        let chunk = world.spawn_empty().id();
        let shadowed_by = form.spawn(&mut world.commands(), chunk, &chunk_stands);
        world.flush();
        let stand_in = shadowed_by.0;
        let plant = plant_at(&mut world, form.transform.translation);
        world.entity_mut(plant).insert(shadowed_by);
        let view = sun_over(&mut world, &[plant]);
        world.run_system_once(choose_the_casters).unwrap();
        let sun = world
            .query_filtered::<Entity, With<CascadesVisibleEntities>>()
            .single(&world)
            .unwrap();
        for map in [1, 2] {
            assert_eq!(lists_of(&mut world, view)[map], [stand_in], "map {map}");
        }
        assert!(the_renderer_draws(&world, sun, stand_in));
    }

    /// Bevy makes its lists anew in every frame, so what we change before it does is lost. Without
    /// an order it may still come first by chance, so the schedule itself is asked too.
    #[test]
    fn as_the_game_orders_it_bevys_lists_come_first() {
        let mut app = App::new();
        app.add_plugins((TaskPoolPlugin::default(), AssetPlugin::default()))
            .init_asset::<Image>()
            .init_asset::<GizmoAsset>()
            .add_plugins(LightPlugin)
            .insert_resource(State::new(AppState::Home));
        add(&mut app);
        let world = app.world_mut();
        let view = world
            .spawn((
                Camera3d::default(),
                camera(),
                Projection::Perspective(lens()),
            ))
            .id();
        world.spawn((
            DirectionalLight {
                shadow_maps_enabled: true,
                ..default()
            },
            GlobalTransform::from(Transform::from_rotation(Quat::from_rotation_x(-FRAC_PI_2))),
            config(),
            ViewVisibility::VISIBLE,
        ));
        // Where the first two maps overlap.
        let plant = plant_at(world, Vec3::NEG_Z * 11.0);
        let stand_in = world.spawn((StandIn, ViewVisibility::default())).id();
        world.entity_mut(plant).insert((
            Mesh3d(Handle::default()),
            InheritedVisibility::VISIBLE,
            ShadowedBy(stand_in),
        ));

        for _ in 0..2 {
            app.update();
            let lists = lists_of(app.world_mut(), view);
            assert_eq!(lists[..2], [vec![plant], vec![stand_in]]);
        }
        let world = app.world();
        let lists = world
            .component_id::<CascadesVisibleEntities>()
            .expect("the lists are registered");
        let unordered = world
            .resource::<Schedules>()
            .get(PostUpdate)
            .expect("the schedule")
            .graph()
            .conflicting_systems()
            .iter()
            .any(|(.., over)| over.contains(&lists));
        assert!(!unordered, "nothing orders two systems that use the lists");
    }

    /// A sun from behind the eye, halfway up: a shadow goes down and away from the eye.
    fn from_behind_the_eye() -> Vec3A {
        Vec3A::new(0.0, 1.0, 1.0).normalize()
    }

    /// Turns the sun of `sun_over` so that it stands in the direction `to_sun`.
    fn turn_the_sun(world: &mut World, to_sun: Vec3A) {
        let turned = Transform::from_rotation(Quat::from_rotation_arc(Vec3::Z, to_sun.into()));
        let mut suns =
            world.query_filtered::<&mut GlobalTransform, With<CascadesVisibleEntities>>();
        *suns.single_mut(world).unwrap() = turned.into();
    }

    /// Which of the four maps take a tall plant this far from the eye, under `sun`. Its shadow is
    /// `traced`, if at all.
    fn maps_of_a_tall_plant_at(
        from_the_eye: Vec3,
        sun: Vec3A,
        traced: Option<TracedShadow>,
    ) -> [bool; 4] {
        let mut world = World::new();
        let tall = plant_at(&mut world, from_the_eye);
        world.entity_mut(tall).insert(Aabb {
            center: Vec3A::ZERO,
            half_extents: Vec3A::new(1.0, 8.0, 1.0),
        });
        if let Some(traced) = traced {
            world.entity_mut(tall).insert(traced);
        }
        let view = sun_over(&mut world, &[tall]);
        turn_the_sun(&mut world, sun);
        world.run_system_once(choose_the_casters).unwrap();
        let lists = lists_of(&mut world, view);
        std::array::from_fn(|map| lists[map].contains(&tall))
    }

    /// The same for a tall plant 20 m before the eye.
    fn maps_of_a_tall_plant(sun: Vec3A, traced: Option<TracedShadow>) -> [bool; 4] {
        maps_of_a_tall_plant_at(Vec3::new(0.0, 8.0, -20.0), sun, traced)
    }

    fn ending_after(length_m: f32) -> Option<TracedShadow> {
        Some(TracedShadow {
            length_m,
            to_sun: from_behind_the_eye(),
        })
    }

    /// The last map is read from 72 m on.
    #[test]
    fn a_tall_plant_whose_shadow_ends_short_leaves_the_far_map_and_stays_in_the_near_ones() {
        let followed_to_the_keel = maps_of_a_tall_plant(from_behind_the_eye(), None);
        assert_eq!(followed_to_the_keel, [true, true, true, true]);
        let short = maps_of_a_tall_plant(from_behind_the_eye(), ending_after(20.0));
        assert_eq!(short, [true, true, true, false]);
    }

    /// High above the picture and behind the eye: the plant's shadow meets the keel short of
    /// where the last map is read from, and would come there if it went on below the keel.
    #[test]
    fn a_length_beyond_the_keel_leaves_the_keel_to_end_the_shadow() {
        let high_behind = Vec3::new(0.0, 200.0, 370.0);
        let endless =
            maps_of_a_tall_plant_at(high_behind, from_behind_the_eye(), ending_after(100_000.0));
        assert_eq!(endless, [true, true, true, false]);
    }

    #[test]
    fn a_length_counts_only_under_the_sun_it_was_traced_for() {
        let turned_by = |degrees: f32| {
            Quat::from_rotation_x(degrees.to_radians()) * Vec3::from(from_behind_the_eye())
        };
        let takes_the_far_map =
            |degrees| maps_of_a_tall_plant(turned_by(degrees).into(), ending_after(20.0))[3];
        assert!(!takes_the_far_map(0.05));
        assert!(takes_the_far_map(1.0));
        assert!(takes_the_far_map(-1.0));
    }

    /// The traced lengths of the meshes planted from the fixture release with a length for its
    /// first plant, by the meshes' names.
    fn planted_lengths(name: &str) -> Vec<(String, Option<f32>)> {
        let scratch = Scratch::new(name);
        fixtures::write_release(&scratch.0);
        let mut layout = fixtures::layout();
        layout["shadows"] = json!({"city": installed_register_digest(), "to_sun": [-3, 5, 2]});
        layout["plants"][0]["shadow_m"] = json!(7.5);
        fixtures::write(
            &scratch.0,
            "garden-layout.json",
            layout.to_string().as_bytes(),
        );
        fixtures::seal(&scratch.0);
        let release = read_release(&scratch.0).expect("the fixture release");

        let mut app = App::new();
        app.add_plugins((TaskPoolPlugin::default(), AssetPlugin::default()))
            .init_asset::<Image>()
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .init_asset::<GardenMaterial>();
        let server = app.world().resource::<AssetServer>().clone();
        let mut species = GardenSpecies::default();
        MeshRequests {
            release: &release,
            choice: GardenChoice::High,
            clock: &Handle::default(),
            server: &server,
            materials: &mut app.world_mut().resource_mut::<Assets<GardenMaterial>>(),
            species: &mut species,
        }
        .every_species_meshes();
        let world = app.world_mut();
        let city = world.spawn_empty().id();
        planting::plant(
            &mut world.commands(),
            city,
            &release,
            GardenChoice::High,
            ViewLines::default(),
            &species,
            &FarGreen::default(),
        );
        world.flush();
        world
            .query::<(&GardenDecoration, Option<&TracedShadow>)>()
            .iter(world)
            .map(|(plant, traced)| (plant.0.clone(), traced.map(|traced| traced.length_m)))
            .collect()
    }

    #[test]
    fn every_planted_mesh_of_a_plant_with_a_length_carries_it_and_no_other() {
        let planted = planted_lengths("gardens-shadow-maps-planted");
        assert_eq!(planted.len(), 2 * fixtures::PLANTS.len());
        for (mesh, length_m) in planted {
            let traced = mesh.starts_with("sky-0 ").then_some(7.5);
            assert_eq!(length_m, traced, "{mesh}");
        }
    }

    /// A kept map outlives the view it was drawn in, so what the eye sees now does not choose its
    /// casters.
    #[test]
    fn a_kept_map_keeps_the_plant_that_the_present_view_has_no_use_for() {
        let mut world = World::new();
        world.insert_resource(FarMaps::keeping_the_far_ones());
        let behind = plant_at(&mut world, Vec3::new(0.0, 2.0, 500.0));
        let view = sun_over(&mut world, &[behind]);
        world.run_system_once(choose_the_casters).unwrap();
        let lists = lists_of(&mut world, view);
        assert_eq!(lists, [vec![], vec![], vec![behind], vec![behind]]);
    }

    #[test]
    fn what_is_no_plant_stays_in_every_list_and_a_plant_without_a_stand_in_is_itself() {
        let mut world = World::new();
        let out_of_reach = plant_at(&mut world, Vec3::new(0.0, 2.0, 500.0));
        let wall = world.spawn((camera(), plant_bounds())).id();
        let plant = plant_at(&mut world, Vec3::new(0.0, 2.0, -6.0));
        let view = sun_over(&mut world, &[plant, wall, out_of_reach]);
        world.run_system_once(choose_the_casters).unwrap();
        let both = vec![wall.min(plant), wall.max(plant)];
        let lists = lists_of(&mut world, view);
        assert_eq!(lists, [both.clone(), both.clone(), both, vec![wall]]);
    }

    /// A plant's height over the city's level in the tests of the record.
    const OVER_THE_CITY_M: f32 = 5.0;
    /// The middle of the made-up record's first square, on the plane square to Home's sun.
    const IN_THE_RECORD: Vec2 = Vec2::new(188.0, -206.0);
    /// From a plant to an eye near it.
    const TO_A_NEAR_EYE: Vec3 = Vec3::new(0.0, 0.0, 20.0);
    const TRACED_M: f32 = 20.0;

    fn homes_to_sun() -> Vec3A {
        Vec3A::new(-3.0, 5.0, 2.0).normalize()
    }

    /// The right and the up of the plane square to Home's sun.
    fn homes_plane() -> [Vec3; 2] {
        let to_sun = Vec3::from(homes_to_sun());
        let right = Vec3::Y.cross(to_sun).normalize();
        [right, to_sun.cross(right)]
    }

    fn city_level_m() -> f32 {
        builtin_table().root_height_m()
    }

    /// The place in the world that lies at `across_m` of that plane, `height_m` over the city's
    /// level.
    fn at_the_plane(across_m: Vec2, height_m: f32) -> Vec3 {
        let [right, up] = homes_plane();
        let to_sun = Vec3::from(homes_to_sun());
        let on_the_plane = right * across_m.x + up * across_m.y;
        let along_m = (height_m - on_the_plane.y) / to_sun.y;
        on_the_plane + to_sun * along_m + Vec3::Y * city_level_m()
    }

    fn home_look() -> HomeLook {
        HomeLook {
            table: builtin_table(),
            text: HomeText::builtin().expect("Home's words"),
        }
    }

    fn traced_plant(world: &mut World, at: Vec3, length_m: f32) -> Entity {
        let plant = plant_standing(world, at);
        world.entity_mut(plant).insert(TracedShadow {
            length_m,
            to_sun: homes_to_sun(),
        });
        plant
    }

    /// The record on its decal, the far maps kept, and Home's sun, which lists every caster in all
    /// four maps.
    struct UnderTheRecord {
        world: World,
        view: Entity,
        casters: Vec<Entity>,
    }

    impl UnderTheRecord {
        fn seen_from(eye: Vec3, spawn: impl FnOnce(&mut World) -> Vec<Entity>) -> Self {
            let mut world = World::new();
            world.insert_resource(full_size_index());
            world.insert_resource(home_look());
            world.insert_resource(FarMaps::keeping_the_far_ones());
            put(&mut world, Pictures::OnTheDecal);
            let casters = spawn(&mut world);
            let eye = GlobalTransform::from_translation(eye);
            let view = sun_over_an_eye(&mut world, &casters, eye);
            turn_the_sun(&mut world, homes_to_sun());
            Self {
                world,
                view,
                casters,
            }
        }

        /// The four lists of a picture, which Bevy makes anew in each.
        fn picture(&mut self) -> Vec<Vec<Entity>> {
            let mut suns = self.world.query::<&mut CascadesVisibleEntities>();
            let mut sun = suns.single_mut(&mut self.world).unwrap();
            for list in sun.entities.get_mut(&self.view).unwrap() {
                list.entities.clone_from(&self.casters);
                list.entities.sort_unstable();
            }
            self.world.run_system_once(choose_the_casters).unwrap();
            lists_of(&mut self.world, self.view)
        }
    }

    fn no_caster_in_any_map() -> Vec<Vec<Entity>> {
        vec![Vec::new(); 4]
    }

    /// Whether the kept last map takes a traced plant at this place of the record's plane.
    fn stays_in_the_maps(across_m: Vec2) -> bool {
        let at = at_the_plane(across_m, OVER_THE_CITY_M);
        let mut scene = UnderTheRecord::seen_from(at + TO_A_NEAR_EYE, |world| {
            vec![traced_plant(world, at, TRACED_M)]
        });
        !scene.picture()[3].is_empty()
    }

    fn traced_plant_in_the_record(eye_from_it: Vec3) -> UnderTheRecord {
        let at = at_the_plane(IN_THE_RECORD, OVER_THE_CITY_M);
        UnderTheRecord::seen_from(at + eye_from_it, |world| {
            vec![traced_plant(world, at, TRACED_M)]
        })
    }

    #[test]
    fn a_plant_that_the_record_holds_is_in_no_maps_list_only_while_its_decal_hangs() {
        let mut scene = traced_plant_in_the_record(TO_A_NEAR_EYE);
        let plant = scene.casters[0];
        assert_eq!(scene.picture(), no_caster_in_any_map());
        for pictures in [Pictures::OnTheWay, Pictures::Lost, Pictures::Nowhere] {
            put(&mut scene.world, pictures);
            let lists = scene.picture();
            assert_eq!(lists[2..], [vec![plant], vec![plant]], "{pictures:?}");
        }
        put(&mut scene.world, Pictures::OnTheDecal);
        assert_eq!(scene.picture(), no_caster_in_any_map());
    }

    /// The record's own systems decide here, in the order the game has them beside this one.
    #[test]
    fn the_row_gives_the_plant_back_to_the_maps_and_takes_it_in_the_same_picture() {
        let mut app = App::new();
        app.add_plugins((TaskPoolPlugin::default(), AssetPlugin::default()))
            .init_asset::<Image>()
            .init_asset::<GizmoAsset>()
            .add_plugins(LightPlugin)
            .insert_resource(State::new(AppState::Home))
            .insert_resource(home_look());
        add(&mut app);
        add_with_a_hung_record(&mut app, full_size_index());
        app.world_mut()
            .spawn(super::super::FittedGarden { full_ultra: true });
        let at = at_the_plane(IN_THE_RECORD, OVER_THE_CITY_M);
        let world = app.world_mut();
        // Where the first two maps overlap.
        let eye = GlobalTransform::from_translation(at + Vec3::Z * 11.0);
        let view = world
            .spawn((Camera3d::default(), eye, Projection::Perspective(lens())))
            .id();
        let turned = Quat::from_rotation_arc(Vec3::Z, homes_to_sun().into());
        world.spawn((
            DirectionalLight {
                shadow_maps_enabled: true,
                ..default()
            },
            GlobalTransform::from(Transform::from_rotation(turned)),
            config(),
            ViewVisibility::VISIBLE,
        ));
        let plant = traced_plant(world, at, TRACED_M);
        let stand_in = world.spawn((StandIn, ViewVisibility::default())).id();
        world.entity_mut(plant).insert((
            Mesh3d(Handle::default()),
            InheritedVisibility::VISIBLE,
            ShadowedBy(stand_in),
        ));
        let near_maps = |app: &mut App| {
            app.update();
            lists_of(app.world_mut(), view)[..2].to_vec()
        };
        let without_the_plant = vec![Vec::new(), Vec::new()];
        let with_the_plant = vec![vec![plant], vec![stand_in]];

        assert_eq!(near_maps(&mut app), without_the_plant);
        assert_eq!(near_maps(&mut app), without_the_plant);
        app.insert_resource(SunShadows::On);
        assert_eq!(near_maps(&mut app), with_the_plant, "Live");
        app.insert_resource(SunShadows::Recorded);
        assert_eq!(near_maps(&mut app), with_the_plant, "read anew");
        put(app.world_mut(), Pictures::OnTheDecal);
        assert_eq!(near_maps(&mut app), without_the_plant, "Recorded");
    }

    /// The first square has no neighbour to its left, one to its right and one above, and none
    /// between those two. The spare is 5.65 m, and the plant's box reaches 0.8 m across to each
    /// side.
    #[test]
    fn a_plant_at_the_records_border_stays_and_one_between_two_squares_goes() {
        for (across_m, stays, case) in [
            (vec2(162.3, -206.0), true, "over the left border"),
            (vec2(162.6, -206.0), false, "inside the left border"),
            (vec2(220.0, -206.0), false, "between two squares"),
            (vec2(214.0, -180.0), true, "at the inner corner"),
            (vec2(214.0, -184.0), false, "under that corner"),
            (vec2(212.0, -180.0), false, "left of that corner"),
            (
                vec2(-4.0, 242.0),
                false,
                "in a square left of the grid's corner",
            ),
        ] {
            assert_eq!(stays_in_the_maps(across_m), stays, "{case}");
        }
    }

    /// The longest shadow with which a plant of the tests still fits the record's reach.
    const LONGEST_M: f32 = ALONE_WITHIN_M - REACH_M - 2.0 * PLANT_RADIUS_M;
    /// The longest shadow traced in the recorded squares of city r11.
    const LONGEST_RECORDED_SHADOW_M: f32 = 56.0;

    #[test]
    fn a_plant_goes_only_when_its_sum_fits_the_records_reach() {
        let at = at_the_plane(IN_THE_RECORD, OVER_THE_CITY_M);
        let stays = |traced_m: Option<f32>| {
            let mut scene = UnderTheRecord::seen_from(at + TO_A_NEAR_EYE, |world| {
                vec![match traced_m {
                    Some(length_m) => traced_plant(world, at, length_m),
                    None => plant_standing(world, at),
                }]
            });
            !scene.picture()[3].is_empty()
        };
        assert!(!stays(Some(LONGEST_M - 0.5)), "just inside");
        assert!(stays(Some(LONGEST_M + 0.5)), "just outside");
        assert!(stays(None), "down to the keel");
    }

    /// Whoever lengthens the casting's reach sees here when it takes the leave-out from the plants
    /// of the recorded squares.
    #[test]
    fn the_longest_shadow_in_the_squares_still_fits_with_a_box_of_20_m() {
        assert!(fits_the_records_reach(LONGEST_RECORDED_SHADOW_M, 20.0));
    }

    #[test]
    fn the_same_plant_goes_for_an_eye_near_it_and_for_one_far_off() {
        let at = at_the_plane(IN_THE_RECORD, OVER_THE_CITY_M);
        // The far eye stands on the sun's side of the plant: the shadow goes away from it.
        for eye_from_it in [TO_A_NEAR_EYE, Vec3::from(homes_to_sun()) * 150.0] {
            let mut scene = UnderTheRecord::seen_from(at + eye_from_it, |world| {
                vec![traced_plant(world, at, LONGEST_RECORDED_SHADOW_M)]
            });
            let plant = scene.casters[0];
            assert_eq!(scene.picture(), no_caster_in_any_map(), "{eye_from_it}");
            put(&mut scene.world, Pictures::Nowhere);
            let lists = scene.picture();
            assert_eq!(lists[2..], [vec![plant], vec![plant]], "{eye_from_it}");
        }
    }

    /// An eye `metres` to the sun's side of a place and 10 m over it, which looks at that place.
    fn eye_looking_at(place: Vec3, metres: f32) -> GlobalTransform {
        let level = Vec3::from(homes_to_sun()).with_y(0.0).normalize_or_zero();
        let [right, _] = homes_plane();
        let at = place + level * metres + Vec3::Y * 10.0;
        Transform::from_translation(at)
            .looking_at(place, right)
            .into()
    }

    /// Every step of a glide, for the kept maps and the others alike: a map drawn in one picture and
    /// read in a later one lacks only what no picture between them needs.
    #[test]
    fn under_a_gliding_eye_every_map_lacks_the_same_plants_in_every_picture() {
        let middle = at_the_plane(IN_THE_RECORD, OVER_THE_CITY_M);
        // In a row across the glide: how far along the row, and the traced length.
        let row = [
            (0.0, LONGEST_M - 0.5),
            (-4.0, TRACED_M),
            (4.0, LONGEST_M + 0.5),
            // Its shadow's end passes the record's reach from the eye on the way.
            (8.0, 190.0),
        ];
        let places = row
            .map(|(along_m, _)| at_the_plane(IN_THE_RECORD + vec2(along_m, 0.0), OVER_THE_CITY_M));
        let mut scene = UnderTheRecord::seen_from(middle + TO_A_NEAR_EYE, |world| {
            row.iter()
                .zip(places)
                .map(|(&(_, length_m), at)| traced_plant(world, at, length_m))
                .collect()
        });
        let gone = scene.casters[..2].to_vec();
        // As a map from the second on lists them.
        let mut all = scene.casters.clone();
        all.sort_unstable();

        for step in -10..=30_i16 {
            let eye = eye_looking_at(middle, f32::from(step));
            *scene.world.get_mut::<GlobalTransform>(scene.view).unwrap() = eye;
            put(&mut scene.world, Pictures::Nowhere);
            let mut expected = scene.picture();
            assert_eq!(expected[2..], [all.clone(), all.clone()], "step {step}");
            assert!(expected[1].contains(&gone[0]), "step {step}: in view");
            for list in &mut expected {
                list.retain(|plant| !gone.contains(plant));
            }
            put(&mut scene.world, Pictures::OnTheDecal);
            assert_eq!(scene.picture(), expected, "step {step}");

            for (&(_, length_m), at) in row.iter().zip(places).take(gone.len()) {
                assert!(eye.translation().distance(at) <= REACH_M, "it throws");
                let stands = GlobalTransform::from_translation(at);
                for place in places_shaded(&stands, &plant_bounds(), length_m, homes_to_sun()) {
                    let from_eye_m = place.distance(eye.translation());
                    assert!(from_eye_m <= ALONE_WITHIN_M, "step {step}: {place}");
                }
            }
        }
    }

    #[test]
    fn a_plant_that_goes_takes_its_stand_in_with_it() {
        let mut scene = traced_plant_in_the_record(TO_A_NEAR_EYE);
        let plant = scene.casters[0];
        let stand_in = scene.world.spawn((StandIn, ViewVisibility::default())).id();
        scene.world.entity_mut(plant).insert(ShadowedBy(stand_in));

        assert_eq!(scene.picture(), no_caster_in_any_map());
        let drawn = scene.world.get::<ViewVisibility>(stand_in).unwrap();
        assert!(!drawn.get(), "it is not handed to the renderer");
        put(&mut scene.world, Pictures::Nowhere);
        assert_eq!(scene.picture()[3], [stand_in]);
    }

    #[test]
    fn a_kept_far_map_loses_the_plant_as_bevys_own_maps_do() {
        let mut scene = traced_plant_in_the_record(Vec3::Z * 11.0);
        let plant = scene.casters[0];
        assert_eq!(scene.picture(), no_caster_in_any_map(), "kept");
        scene.world.remove_resource::<FarMaps>();
        assert_eq!(scene.picture(), no_caster_in_any_map(), "Bevy's own");
        put(&mut scene.world, Pictures::Nowhere);
        assert_eq!(scene.picture()[..2], [vec![plant], vec![plant]]);
    }

    #[test]
    fn a_house_in_the_recorded_squares_stays() {
        let at = at_the_plane(IN_THE_RECORD, OVER_THE_CITY_M);
        let mut scene = UnderTheRecord::seen_from(at + TO_A_NEAR_EYE, |world| {
            let house = (GlobalTransform::from_translation(at), plant_bounds());
            vec![world.spawn(house).id()]
        });
        let house = scene.casters[0];
        assert_eq!(scene.picture(), vec![vec![house]; 4]);
    }

    /// The corners of the box, the middles of its edges and faces, and its own middle.
    fn points_all_over(bounds: &Aabb) -> impl Iterator<Item = Vec3> {
        let (middle, half) = (Vec3::from(bounds.center), Vec3::from(bounds.half_extents));
        (0..27_u8).map(move |point| {
            let steps = [point % 3, point / 3 % 3, point / 9].map(|step| f32::from(step) - 1.0);
            middle + half * Vec3::from_array(steps)
        })
    }

    /// The places all over a plant's box, and those moved `down_m` down the sun's ray.
    fn places_shaded(
        stands: &GlobalTransform,
        bounds: &Aabb,
        down_m: f32,
        to_sun: Vec3A,
    ) -> impl Iterator<Item = Vec3> {
        let down = Vec3::from(to_sun) * down_m;
        points_all_over(bounds)
            .map(move |point| stands.transform_point(point))
            .flat_map(move |point| [point, point - down])
    }

    /// Plants of all sizes, turned any way, in and round the squares, for eyes anywhere within the
    /// casting's reach of them. What the record takes out of the maps it lights alone, itself and
    /// down the ray to its shadow's end.
    #[test]
    fn whatever_the_record_takes_out_of_the_maps_it_lights_with_its_whole_share() {
        let index = full_size_index();
        let to_sun = homes_to_sun();
        let [right, up] = homes_plane();
        let mut random = XorShift64::new(0x5EED);
        let mut taken_out = 0;
        for plant in 0..4000 {
            let square = &index.squares[plant % index.squares.len()];
            let off_m = vec2(random.range(-10.0, 74.0), random.range(-10.0, 74.0));
            let at = at_the_plane(square.low_m + off_m, random.range(0.0, 40.0));
            let wide = random.range(0.2, 6.0);
            let stands = GlobalTransform::from(
                Transform::from_translation(at)
                    .with_rotation(Quat::from_rotation_y(random.range(0.0, TAU)))
                    .with_scale(Vec3::new(wide, random.range(0.2, 20.0), wide)),
            );
            let bounds = Aabb {
                center: Vec3A::new(0.0, 0.5, 0.0),
                half_extents: Vec3A::new(random.range(0.1, 1.0), 0.5, random.range(0.1, 1.0)),
            };
            let traced = (random.next_f32() < 0.8).then(|| TracedShadow {
                length_m: random.range(0.0, 200.0),
                to_sun,
            });
            let aside = Vec3::from_array([(); 3].map(|()| random.range(-1.0, 1.0)));
            let eye = at + aside.normalize_or_zero() * random.range(0.0, REACH_M);
            let record = RecordOverTheCity {
                index: &index,
                city_level_m: city_level_m(),
            };
            let way = ShadowWay::of(&stands, &bounds, traced.as_ref(), to_sun);
            if !record.tells_all_of(&stands, &bounds, &way) {
                continue;
            }
            taken_out += 1;
            let middle = stands.transform_point(bounds.center.into());
            let radius_m = stands.radius_vec3a(bounds.half_extents);
            let to_the_keel_m = (middle.y + radius_m - LOWEST_M) / to_sun.y;
            let down_m = traced.map_or(to_the_keel_m, |traced| traced.length_m.min(to_the_keel_m));
            for point in places_shaded(&stands, &bounds, down_m, to_sun) {
                let city = point - Vec3::Y * city_level_m();
                let across_m = vec2(city.dot(right), city.dot(up));
                let share = share_of_the_record(&index, across_m, point.distance(eye));
                assert_eq!(share, 1.0, "plant {plant} at {point}, seen from {eye}");
            }
        }
        assert!(
            taken_out > 200,
            "only {taken_out} of the plants were taken out"
        );
    }
}
