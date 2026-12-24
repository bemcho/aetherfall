//! The two far shadow maps of today's sun stay standing and are drawn again only when needed.
//!
//! Bevy lays each map round the view and draws it anew in every picture. The third and the fourth
//! map show what is far from the eye, where almost nothing moves.
//!
//! - **How.** A kept map covers a fixed square of the scene, as wide and as fine as Bevy's own, so it
//!   serves every view that reads only from inside the square. The render world takes a map that
//!   stands off the view's list of maps to draw, and then nothing clears it.
//! - **Drawn at once**, in the same picture, when anything it was drawn from changes: [`Redraw`] has
//!   the reasons. What throws shadows into a map is compared by [`Throwers`].
//! - **Drawn in turn.** For what moves slowly in its place (wind, wheels, steam) each map is drawn
//!   every eighth picture, the two never in the same one. Whatever [`Throwers`] cannot see is put
//!   right then too.
//! - **The whole square.** A kept map outlives the view it was drawn in, so what the picture sees must
//!   not choose its casters: `caster_planes.rs` and `gardens/shadow_maps.rs` ask [`FarMaps::keeps`]
//!   and leave such a map alone.
//! - **When in doubt** Bevy's own way: with a second 3D camera or none, another sun than today's, or
//!   a square that cannot hold all that the picture reads.
//! - **Hidden things.** Bevy's hiding test never reads a kept map's old depth: it runs in a shadow map
//!   only when the light carries `OcclusionCulling`, and here only cameras do.
//! - **Faster movers**, such as walkers and birds one day, would show their steps in a kept map: such
//!   a thing would say "not in a kept map" by a marker of its own, and [`decide_which_maps_stand`]
//!   would take it off the lists of the kept maps.
//! - **`gt_*`.** None fits: `gt_gpu` sizes the shadow maps, and no template crate draws them.

use std::{
    array,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use bevy::{
    asset::AssetEventSystems,
    camera::visibility::{CascadesVisibleEntities, VisibilityRange},
    light::{CascadeShadowConfig, Cascades, SimulationLightSystems, cascade::Cascade},
    math::{BVec3, Mat3A, Vec3A},
    pbr::{LightEntity, ViewLightEntities, ViewShadowBindings, prepare_lights},
    prelude::*,
    render::{
        Extract, ExtractSchedule, Render, RenderApp, RenderSystems, render_resource::TextureId,
    },
    shape::{Aabb3d, BoundingVolume},
};

use super::{
    PreviewSun, TODAYS_CASCADES,
    caster_planes::{Slice, slices},
    sun_penumbra::{is_todays_sun, stretch_the_cascades_along_the_rays},
};
use crate::{
    AppState,
    home::art::{
        city::{NewCity, ready},
        gardens::GardenDecoration,
    },
};

/// The maps before this one show what is near the eye.
const FIRST_KEPT: usize = 2;
const KEPT: usize = TODAYS_CASCADES - FIRST_KEPT;

/// Each kept map has its turn once in so many pictures.
const PICTURES_A_ROUND: u32 = 8;
/// The picture of the round in which each kept map has its turn.
const TURNS: [u32; KEPT] = [0, PICTURES_A_ROUND / 2];
/// So many pictures after the city is ready both maps are still drawn in each: two rounds, for
/// what arrives with the first ones.
const FIRST_PICTURES: u32 = 2 * PICTURES_A_ROUND;

/// All that throws or takes a shadow in Home, as boxes in the world (east, up, south).
const SCENE_M: [[Vec3; 2]; 8] = [
    // The city with its island.
    [
        Vec3::new(-490.0, 1_446.0, -380.0),
        Vec3::new(493.0, 1_781.0, 396.0),
    ],
    // The waterfall, down to where it fades.
    [
        Vec3::new(186.0, 1_270.0, 274.0),
        Vec3::new(353.0, 1_602.0, 350.0),
    ],
    // The districts F2 shows: masts, bower, ledges, skirts, stillworks and roots.
    [
        Vec3::new(-600.0, 1_650.0, -680.0),
        Vec3::new(-100.0, 1_750.0, -560.0),
    ],
    [
        Vec3::new(50.0, 1_500.0, -740.0),
        Vec3::new(550.0, 1_600.0, -540.0),
    ],
    [
        Vec3::new(700.0, 1_450.0, -350.0),
        Vec3::new(1_300.0, 1_600.0, 350.0),
    ],
    [
        Vec3::new(-1_150.0, 1_450.0, -350.0),
        Vec3::new(-750.0, 1_550.0, 350.0),
    ],
    [
        Vec3::new(-450.0, 1_480.0, 450.0),
        Vec3::new(450.0, 1_590.0, 510.0),
    ],
    [
        Vec3::new(-700.0, 1_400.0, 450.0),
        Vec3::new(-500.0, 1_440.0, 510.0),
    ],
];
/// Room round the scene for what sways, turns or rises.
const SPARE_M: f32 = 10.0;

pub(super) fn add(app: &mut App) {
    let redraws = Redraws::default();
    app.init_resource::<FarMaps>()
        .insert_resource(redraws.clone())
        .add_systems(OnExit(AppState::Home), forget_the_far_maps)
        .add_systems(
            PostUpdate,
            (
                lay_the_far_maps
                    .after(SimulationLightSystems::UpdateDirectionalLightCascades)
                    .after(stretch_the_cascades_along_the_rays)
                    .before(SimulationLightSystems::UpdateLightFrusta),
                decide_which_maps_stand
                    .in_set(FarMapsDecided)
                    .after(SimulationLightSystems::CheckLightVisibility)
                    // A mesh that has just loaded is drawn in this very picture.
                    .after(AssetEventSystems),
            )
                .run_if(in_state(AppState::Home)),
        );
    if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
        render_app
            .init_resource::<Standing>()
            .insert_resource(redraws)
            .add_systems(ExtractSchedule, take_over_which_maps_stand)
            .add_systems(
                Render,
                leave_standing_maps_alone
                    .in_set(RenderSystems::PrepareViews)
                    .after(prepare_lights),
            );
    }
}

/// Reads Bevy's lists of casters. Whoever changes the lists comes after it.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub(in crate::home) struct FarMapsDecided;

/// Why a far map is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Redraw {
    /// There was no map to keep: the first picture, or shadows or today's light came back.
    NothingStood,
    /// No square of its size holds all that the picture reads, so Bevy's own map serves this one.
    DoesNotFit,
    /// The picture reads from outside the square.
    View,
    /// The sun has turned.
    Sun,
    /// Its width or its texels are others: the lens, the cascades or the shadow maps' size.
    Size,
    /// A mesh has finished loading.
    Mesh,
    /// Something that throws a shadow into it has come, gone or been hidden.
    Throwers,
    /// The city has only just arrived, or not yet.
    Arriving,
    /// Its turn, for what moves in its place.
    Turn,
    /// The shadow texture is another one, which holds nothing yet.
    Texture,
}

const REASONS: usize = Redraw::Texture as usize + 1;

/// How often each far map was drawn since the game started, by the reason. The render world counts
/// into the same numbers.
#[derive(Resource, Clone, Default)]
pub(crate) struct Redraws(Arc<[[AtomicU64; REASONS]; KEPT]>);

impl Redraws {
    /// The map is counted from 0, so the far ones are 2 and 3. Every other map has no count.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "for the slow-spot recorder, which does not ask yet"
        )
    )]
    pub(crate) fn of(&self, map: usize, why: Redraw) -> Option<u64> {
        let counts = self.0.get(map.checked_sub(FIRST_KEPT)?)?;
        Some(counts[why as usize].load(Ordering::Relaxed))
    }

    fn count(&self, kept: usize, why: Redraw) {
        self.0[kept][why as usize].fetch_add(1, Ordering::Relaxed);
    }
}

#[derive(Resource, Default)]
pub(in crate::home) struct FarMaps {
    maps: [FarMap; KEPT],
    drawn_for: Option<SunAndView>,
    /// Counted from the city's arrival.
    pictures: u32,
}

#[derive(Clone, Copy, PartialEq)]
struct SunAndView {
    sun: Entity,
    view: Entity,
}

#[derive(Default)]
struct FarMap {
    kept: Option<Kept>,
    /// Why it was laid anew in this picture, if it was.
    laid_anew: Option<Redraw>,
    thrown_by: Throwers,
    stands: bool,
}

impl FarMaps {
    /// Whether today's sun has this map kept, so that it needs the casters of its whole square.
    pub(in crate::home) fn keeps(&self, map: usize) -> bool {
        map.checked_sub(FIRST_KEPT)
            .and_then(|kept| self.maps.get(kept))
            .is_some_and(|map| map.kept.is_some())
    }

    fn let_go(&mut self) {
        self.maps = default();
        self.drawn_for = None;
    }

    fn count_the_picture(&mut self, city_is_ready: bool) {
        self.pictures = if city_is_ready {
            self.pictures.wrapping_add(1)
        } else {
            0
        };
    }

    /// Why each map would be drawn in this picture though nothing has changed.
    fn routine(&self) -> [Option<Redraw>; KEPT] {
        TURNS.map(|turn| {
            if self.pictures <= FIRST_PICTURES {
                Some(Redraw::Arriving)
            } else {
                (self.pictures % PICTURES_A_ROUND == turn).then_some(Redraw::Turn)
            }
        })
    }

    fn standing(&self) -> Standing {
        Standing(array::from_fn(|kept| self.maps[kept].stands))
    }
}

impl FarMap {
    /// Keeps the map where it is if it still serves, and else lays it anew for this view.
    fn lay(&mut self, wanted: &Wanted) {
        self.stands = false;
        self.laid_anew = match &self.kept {
            Some(kept) => kept.outdated_by(wanted),
            None => Some(Redraw::NothingStood),
        };
        if self.laid_anew.is_some() {
            self.kept = Kept::for_view(wanted);
            if self.kept.is_none() {
                self.laid_anew = Some(Redraw::DoesNotFit);
            }
        }
    }
}

/// What a picture asks of a map.
struct Wanted<'a> {
    /// The part of the scene the picture reads from the map, along the light's right and up.
    read: Rect,
    /// The map as Bevy lays it.
    fresh: &'a Cascade,
    sun: Quat,
    /// The scene along the light's own axes: right, up and toward the sun.
    scene: &'a Aabb3d,
}

/// A map that stays in its place.
struct Kept {
    sun: Quat,
    square: Rect,
    cascade: Cascade,
}

impl Kept {
    /// A map as wide and as fine as Bevy's round what is read. It hangs over the scene's edge as
    /// little as it can, for nothing is read out there. None if it cannot hold all that is read.
    fn for_view(wanted: &Wanted) -> Option<Self> {
        let &Wanted {
            read,
            fresh,
            sun,
            scene,
        } = wanted;
        let diameter_m = 2.0 / fresh.clip_from_cascade.x_axis.x;
        let texel_m = fresh.texel_size;
        let half = Vec2::splat(0.5 * diameter_m);
        let lowest = scene.min.truncate() + half;
        // The snap below takes up to a texel off, which must not bare the scene's far edge. The
        // second texel is for rounding.
        let highest = scene.max.truncate() - half + 2.0 * texel_m;
        let middle = Vec2::select(
            lowest.cmpgt(highest),
            0.5 * (lowest + highest),
            read.center().max(lowest).min(highest),
        );
        // On Bevy's grid of texels, where edges stay still from one map to the next.
        let middle = (middle / texel_m).floor() * texel_m;
        let square = Rect {
            min: middle - half,
            max: middle + half,
        };
        holds(square, read).then(|| Self {
            sun,
            square,
            cascade: cascade_over(middle, fresh, sun, scene),
        })
    }

    fn outdated_by(&self, wanted: &Wanted) -> Option<Redraw> {
        if self.sun != wanted.sun {
            Some(Redraw::Sun)
        } else if fineness(&self.cascade) != fineness(wanted.fresh) {
            Some(Redraw::Size)
        } else if !holds(self.square, wanted.read) {
            Some(Redraw::View)
        } else {
            None
        }
    }
}

/// Bevy's map moved over `middle` along the light's right and up, and as deep as the whole scene.
fn cascade_over(middle: Vec2, fresh: &Cascade, sun: Quat, scene: &Aabb3d) -> Cascade {
    // As Bevy does it: the inverse of a turn is its transpose, and never drifts.
    let world_from_light = Mat4::from_quat(sun);
    let light_from_world = world_from_light.transpose();
    let nearest_to_the_sun = middle.extend(scene.max.z);
    let clip_from_cascade = Mat4::from_cols(
        fresh.clip_from_cascade.x_axis,
        fresh.clip_from_cascade.y_axis,
        // Depth is 1 at the end nearer to the sun and 0 at the other.
        Vec4::Z / (scene.max.z - scene.min.z),
        Vec4::new(0.0, 0.0, 1.0, 1.0),
    );
    let cascade_from_world = Mat4::from_cols(
        light_from_world.x_axis,
        light_from_world.y_axis,
        light_from_world.z_axis,
        (-nearest_to_the_sun).extend(1.0),
    );
    Cascade {
        world_from_cascade: Mat4::from_cols(
            world_from_light.x_axis,
            world_from_light.y_axis,
            world_from_light.z_axis,
            world_from_light * nearest_to_the_sun.extend(1.0),
        ),
        clip_from_cascade,
        clip_from_world: clip_from_cascade * cascade_from_world,
        texel_size: fresh.texel_size,
    }
}

/// A map's scale and the size of its texels, to the bit.
fn fineness(cascade: &Cascade) -> [u32; 2] {
    [cascade.clip_from_cascade.x_axis.x, cascade.texel_size].map(f32::to_bits)
}

fn holds(outer: Rect, inner: Rect) -> bool {
    outer.min.cmple(inner.min).all() && outer.max.cmpge(inner.max).all()
}

fn box_round(points: impl IntoIterator<Item = Vec3A>) -> Aabb3d {
    let none = Aabb3d {
        min: Vec3A::INFINITY,
        max: Vec3A::NEG_INFINITY,
    };
    points.into_iter().fold(none, |round, point| Aabb3d {
        min: round.min.min(point),
        max: round.max.max(point),
    })
}

/// The scene with its spare room, along the axes of a light.
fn scene_along(light_from_world: Mat3A) -> Aabb3d {
    let corners = SCENE_M.into_iter().flat_map(|[from, to]| {
        (0..8_u8).map(move |corner| {
            let far_side = BVec3::new(corner & 1 != 0, corner & 2 != 0, corner & 4 != 0);
            light_from_world * Vec3A::from(Vec3::select(far_side, to, from))
        })
    });
    box_round(corners).grow(Vec3A::splat(SPARE_M))
}

/// The part of the scene for which the picture reads a map, along the light's right and up. For a
/// view past the scene it is the scene's edge beside the view.
fn read_part(
    slice: Slice,
    camera: &GlobalTransform,
    lens: &Projection,
    light_from_world: Mat3A,
    scene: &Aabb3d,
) -> Rect {
    let corners = lens
        .get_frustum_corners(-slice.near_m, -slice.far_m)
        .map(|corner| light_from_world * camera.affine().transform_point3a(corner));
    let seen = box_round(corners);
    let margin = Vec2::splat(slice.margin_m);
    let [from, to] = [scene.min, scene.max].map(Vec3A::truncate);
    Rect {
        min: (seen.min.truncate() - margin).clamp(from, to),
        max: (seen.max.truncate() + margin).clamp(from, to),
    }
}

type SunOfTheMaps = (
    Entity,
    &'static DirectionalLight,
    &'static GlobalTransform,
    &'static CascadeShadowConfig,
    &'static mut Cascades,
);

/// Puts the kept maps in the place of the ones Bevy has just laid.
fn lay_the_far_maps(
    mut far: ResMut<FarMaps>,
    cameras: Query<(Entity, &GlobalTransform, &Projection), With<Camera3d>>,
    mut suns: Query<SunOfTheMaps, With<PreviewSun>>,
) {
    let (Ok((view, camera, lens)), Ok((sun, light, placed, config, mut cascades))) =
        (cameras.single(), suns.single_mut())
    else {
        far.let_go();
        return;
    };
    let is_kept = light.shadow_maps_enabled && is_todays_sun(config);
    let Some(maps) = cascades
        .cascades
        .get_mut(&view)
        .filter(|maps| is_kept && maps.len() == TODAYS_CASCADES)
    else {
        far.let_go();
        return;
    };
    let drawn_for = Some(SunAndView { sun, view });
    if far.drawn_for != drawn_for {
        far.let_go();
        far.drawn_for = drawn_for;
    }

    let turn = placed.rotation();
    let light_from_world = Mat3A::from_quat(turn).transpose();
    let scene = scene_along(light_from_world);
    let texels_m: Vec<f32> = maps.iter().map(|map| map.texel_size).collect();
    let far_ones = maps
        .iter_mut()
        .zip(slices(config, &texels_m))
        .skip(FIRST_KEPT);
    for (far_map, (map, slice)) in far.maps.iter_mut().zip(far_ones) {
        far_map.lay(&Wanted {
            read: read_part(slice, camera, lens, light_from_world, &scene),
            fresh: map,
            sun: turn,
            scene: &scene,
        });
        if let Some(kept) = &far_map.kept {
            *map = kept.cascade.clone();
        }
    }
}

type Kinds<'w, 's> = Query<
    'w,
    's,
    (
        &'static GlobalTransform,
        Has<VisibilityRange>,
        Has<GardenDecoration>,
    ),
>;

/// What throws shadows into a kept map, from Bevy's own list for its whole square.
///
/// The camera changes that list all the time: plants come and go at the end of their shadows'
/// reach and change their models, and so do lanterns. So there are three kinds.
///
/// It cannot see what changes in its place: a thing that moves, another material, or another mesh on
/// the same entity. Nor does it tell a few plants that come or go from a flight. All of that waits
/// for the map's turn, at most eight pictures.
#[derive(Default)]
struct Throwers {
    /// Each of them counts.
    steady: Vec<Entity>,
    /// Where things with levels by distance stand. One level hands over to the next in its place,
    /// so the places stay the same while the camera moves.
    levelled_at: Vec<[u32; 3]>,
    /// Bevy lists them in order.
    plants: Vec<Entity>,
}

impl Throwers {
    fn of(casters: &[Entity], kinds: &Kinds) -> Self {
        let mut throwers = Self::default();
        for &caster in casters {
            match kinds.get(caster) {
                Ok((.., true)) => throwers.plants.push(caster),
                Ok((stands, true, false)) => {
                    let place = stands.translation().to_array().map(f32::to_bits);
                    throwers.levelled_at.push(place);
                }
                _ => throwers.steady.push(caster),
            }
        }
        throwers.levelled_at.sort_unstable();
        throwers.levelled_at.dedup();
        throwers
    }

    fn differ_from(&self, drawn: &Self) -> bool {
        self.steady != drawn.steady
            || self.levelled_at != drawn.levelled_at
            || self.plants_are_others_than(drawn)
    }

    /// Whether most plants are others. A setting plants all of them anew in one step, while a flight
    /// changes a few in each picture and never as many before the map's next turn.
    fn plants_are_others_than(&self, drawn: &Self) -> bool {
        let shared = self
            .plants
            .iter()
            .filter(|plant| drawn.plants.binary_search(plant).is_ok())
            .count();
        2 * shared < self.plants.len().max(drawn.plants.len())
    }
}

/// Comes before anyone changes Bevy's lists for the picture.
fn decide_which_maps_stand(
    city: Option<Res<NewCity>>,
    redraws: Res<Redraws>,
    mut far: ResMut<FarMaps>,
    suns: Query<&CascadesVisibleEntities>,
    kinds: Kinds,
    mut meshes: MessageReader<AssetEvent<Mesh>>,
) {
    far.count_the_picture(ready(city));
    let new_mesh = meshes
        .read()
        .any(|event| {
            matches!(
                event,
                AssetEvent::Added { .. } | AssetEvent::Modified { .. }
            )
        })
        .then_some(Redraw::Mesh);
    meshes.clear();

    // Bevy has no list for a sun that is hidden, and draws no map for it.
    let lists = far.drawn_for.and_then(|SunAndView { sun, view }| {
        let lists = suns.get(sun).ok()?;
        lists.entities.get(&view)
    });
    let Some(lists) = lists else {
        far.let_go();
        return;
    };
    let routine = far.routine();
    let far_lists = lists.iter().skip(FIRST_KEPT);
    for (kept, (map, list)) in far.maps.iter_mut().zip(far_lists).enumerate() {
        let throwers = Throwers::of(&list.entities, &kinds);
        let others_throw = throwers
            .differ_from(&map.thrown_by)
            .then_some(Redraw::Throwers);
        let why = map
            .laid_anew
            .or(new_mesh)
            .or(others_throw)
            .or(routine[kept]);
        map.stands = why.is_none();
        if let Some(why) = why {
            redraws.count(kept, why);
            map.thrown_by = throwers;
        }
    }
}

/// Another state's sun may draw into the same texture.
fn forget_the_far_maps(mut far: ResMut<FarMaps>) {
    *far = default();
}

/// Which of the kept maps are left as they were drawn, for the render world.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Standing([bool; KEPT]);

impl Standing {
    fn has(self, map: usize) -> bool {
        map.checked_sub(FIRST_KEPT)
            .and_then(|kept| self.0.get(kept))
            .is_some_and(|&stands| stands)
    }
}

/// The texture the last picture's maps were drawn into.
#[derive(Default)]
struct LastTexture(Option<TextureId>);

impl LastTexture {
    /// The maps that stand in this picture's texture: none in another one than the last.
    fn standing_in(
        &mut self,
        texture: TextureId,
        standing: Standing,
        redraws: &Redraws,
    ) -> Standing {
        if self.0.replace(texture) == Some(texture) {
            return standing;
        }
        for (kept, _) in standing
            .0
            .into_iter()
            .enumerate()
            .filter(|&(_, stands)| stands)
        {
            redraws.count(kept, Redraw::Texture);
        }
        Standing::default()
    }
}

fn take_over_which_maps_stand(far: Extract<Res<FarMaps>>, mut standing: ResMut<Standing>) {
    *standing = far.standing();
}

/// Bevy clears and draws the maps on this list. The queues of a map that is not on it go on being
/// kept, so its next drawing has every caster.
fn leave_standing_maps_alone(
    standing: Res<Standing>,
    redraws: Res<Redraws>,
    mut last: Local<LastTexture>,
    mut views: Query<(&mut ViewLightEntities, &ViewShadowBindings)>,
    lights: Query<&LightEntity>,
) {
    // The maps are kept for one 3D view only.
    let Ok((mut view, bindings)) = views.single_mut() else {
        return;
    };
    let texture = bindings.directional_light_depth_texture.id();
    let standing = last.standing_in(texture, *standing, &redraws);
    view.lights.retain(|&light| {
        !matches!(
            lights.get(light),
            Ok(&LightEntity::Directional { cascade_index, .. }) if standing.has(cascade_index)
        )
    });
}

#[cfg(test)]
mod tests {
    use std::f32::consts::{FRAC_PI_4, TAU};

    use bevy::{
        camera::primitives::Aabb,
        light::{DirectionalLightShadowMap, LightPlugin},
    };

    use super::{
        super::{
            NEAREST_FIRST_BOUND_M,
            caster_planes::tests::{Chance, todays_sun},
            city_cascades, first_bound_m, todays_cascades,
        },
        *,
    };
    use crate::home::layout::builtin_table;

    const BOTH: [usize; KEPT] = [2, 3];
    const EVERY_REASON: [Redraw; REASONS] = [
        Redraw::NothingStood,
        Redraw::DoesNotFit,
        Redraw::View,
        Redraw::Sun,
        Redraw::Size,
        Redraw::Mesh,
        Redraw::Throwers,
        Redraw::Arriving,
        Redraw::Turn,
        Redraw::Texture,
    ];
    const NOTHING: [(usize, Redraw); 0] = [];
    /// Over the city's middle, which is in both squares.
    const MIDDLE: Vec3 = Vec3::new(0.0, 1_600.0, 0.0);

    /// Home's sun and camera under Bevy's own light systems, with ours as the game orders them.
    struct Scene {
        app: App,
        sun: Entity,
        view: Entity,
    }

    impl Scene {
        fn in_state(state: AppState) -> Self {
            let mut app = App::new();
            app.add_plugins((TaskPoolPlugin::default(), AssetPlugin::default()))
                .init_asset::<Image>()
                .init_asset::<GizmoAsset>()
                .init_asset::<Mesh>()
                .add_plugins(LightPlugin)
                .insert_resource(State::new(state))
                .insert_resource(DirectionalLightShadowMap { size: 4_096 });
            add(&mut app);
            let world = app.world_mut();
            let view = world
                .spawn((
                    Camera3d::default(),
                    lens(16.0 / 9.0),
                    GlobalTransform::from(eye_on_the_middle()),
                ))
                .id();
            let sun = world
                .spawn((
                    DirectionalLight {
                        shadow_maps_enabled: true,
                        ..default()
                    },
                    GlobalTransform::from(todays_sun()),
                    todays_cascades(NEAREST_FIRST_BOUND_M),
                    ViewVisibility::VISIBLE,
                    PreviewSun,
                ))
                .id();
            Self { app, sun, view }
        }

        /// Long after the city has arrived, and before the next turn of either map.
        fn at_rest() -> Self {
            let mut scene = Self::in_state(AppState::Home);
            scene.come_to_rest();
            scene
        }

        fn come_to_rest(&mut self) {
            for _ in 0..FIRST_PICTURES {
                self.app.update();
            }
            assert_eq!(self.picture(), NOTHING, "nothing has changed");
        }

        /// Shows one picture and tells which far maps were drawn in it and why.
        fn picture(&mut self) -> Vec<(usize, Redraw)> {
            let before = self.counts();
            self.app.update();
            let drawn: Vec<(usize, Redraw)> = before
                .into_iter()
                .zip(self.counts())
                .filter(|((_, before), (_, after))| before != after)
                .map(|((drawn, _), _)| drawn)
                .collect();
            for map in BOTH {
                let was_drawn = drawn.iter().any(|&(drawn, _)| drawn == map);
                assert_eq!(self.stands(map), self.keeps(map) && !was_drawn, "map {map}");
            }
            drawn
        }

        fn counts(&self) -> Vec<((usize, Redraw), u64)> {
            let redraws = self.app.world().resource::<Redraws>();
            BOTH.into_iter()
                .flat_map(|map| EVERY_REASON.map(|why| (map, why)))
                .map(|(map, why)| ((map, why), redraws.of(map, why).expect("a far map")))
                .collect()
        }

        fn far_maps(&self) -> &FarMaps {
            self.app.world().resource::<FarMaps>()
        }

        fn stands(&self, map: usize) -> bool {
            self.far_maps().standing().has(map)
        }

        fn keeps(&self, map: usize) -> bool {
            self.far_maps().keeps(map)
        }

        fn maps(&self) -> &[Cascade] {
            let cascades = self.app.world().get::<Cascades>(self.sun);
            &cascades.expect("a sun has them").cascades[&self.view]
        }

        fn give<B: Bundle>(&mut self, entity: Entity, parts: B) {
            self.app.world_mut().entity_mut(entity).insert(parts);
        }

        fn look_from(&mut self, eye: Transform) {
            self.give(self.view, GlobalTransform::from(eye));
        }

        fn cast_shadows(&mut self, enabled: bool) {
            let light = DirectionalLight {
                shadow_maps_enabled: enabled,
                ..default()
            };
            self.give(self.sun, light);
        }

        /// Something that throws a shadow on the city's middle.
        fn stand<B: Bundle>(&mut self, kind: B) -> Entity {
            let half_m = Vec3::splat(2.0);
            let world = self.app.world_mut();
            world
                .spawn((
                    Mesh3d(Handle::default()),
                    Aabb::from_min_max(-half_m, half_m),
                    GlobalTransform::from_translation(MIDDLE),
                    InheritedVisibility::VISIBLE,
                    kind,
                ))
                .id()
        }

        fn plant(&mut self) -> Entity {
            self.stand(GardenDecoration("p close".to_owned()))
        }

        fn remove(&mut self, entity: Entity) {
            self.app.world_mut().despawn(entity);
        }
    }

    fn lens(aspect_ratio: f32) -> Projection {
        Projection::from(PerspectiveProjection {
            aspect_ratio,
            ..default()
        })
    }

    fn eye_on_the_middle() -> Transform {
        Transform::from_xyz(0.0, 1_650.0, 100.0).looking_at(MIDDLE, Vec3::Y)
    }

    fn both(why: Redraw) -> [(usize, Redraw); KEPT] {
        BOTH.map(|map| (map, why))
    }

    #[test]
    fn a_jump_of_the_camera_draws_the_map_it_leaves_in_that_picture() {
        let mut scene = Scene::at_rest();
        let far_east = Transform::from_xyz(1_250.0, 1_650.0, 0.0);
        scene.look_from(far_east.looking_to(Vec3::new(1.0, -0.5, 0.0), Vec3::Y));
        // The last map's square holds the whole scene, so no jump leaves it.
        assert_eq!(scene.picture(), [(2, Redraw::View)]);
        assert_eq!(scene.picture(), NOTHING);
    }

    #[test]
    fn another_lens_draws_both() {
        let mut scene = Scene::at_rest();
        scene.give(scene.view, lens(4.0 / 3.0));
        assert_eq!(scene.picture(), both(Redraw::Size));
    }

    #[test]
    fn another_size_of_the_shadow_maps_draws_both() {
        let mut scene = Scene::at_rest();
        scene
            .app
            .insert_resource(DirectionalLightShadowMap { size: 2_048 });
        assert_eq!(scene.picture(), both(Redraw::Size));
    }

    /// The last map is as wide with either, so it still is what it would be drawn as.
    #[test]
    fn other_cascades_draw_the_map_they_change() {
        let mut scene = Scene::at_rest();
        scene.give(scene.sun, todays_cascades(first_bound_m(33.0)));
        assert_eq!(scene.picture(), [(2, Redraw::Size)]);
    }

    #[test]
    fn a_sun_that_turns_draws_both() {
        let mut scene = Scene::at_rest();
        let turned = Transform::from_rotation(Quat::from_rotation_y(0.001)) * todays_sun();
        scene.give(scene.sun, GlobalTransform::from(turned));
        assert_eq!(scene.picture(), both(Redraw::Sun));
    }

    #[test]
    fn shadows_that_come_back_on_draw_both() {
        let mut scene = Scene::at_rest();
        scene.cast_shadows(false);
        assert_eq!(scene.picture(), NOTHING);
        assert!(BOTH.iter().all(|&map| !scene.keeps(map)));
        scene.cast_shadows(true);
        assert_eq!(scene.picture(), both(Redraw::NothingStood));
    }

    #[test]
    fn a_hidden_sun_keeps_no_map() {
        let mut scene = Scene::at_rest();
        scene.give(scene.sun, ViewVisibility::HIDDEN);
        assert_eq!(scene.picture(), NOTHING);
        scene.give(scene.sun, ViewVisibility::VISIBLE);
        assert_eq!(scene.picture(), both(Redraw::NothingStood));
    }

    #[test]
    fn golden_lights_two_maps_are_bevys_and_todays_are_drawn_when_it_ends() {
        let mut scene = Scene::at_rest();
        scene.give(scene.sun, city_cascades());
        assert_eq!(scene.picture(), NOTHING);
        assert!(BOTH.iter().all(|&map| !scene.keeps(map)));
        scene.give(scene.sun, todays_cascades(NEAREST_FIRST_BOUND_M));
        assert_eq!(scene.picture(), both(Redraw::NothingStood));
    }

    #[test]
    fn a_building_that_comes_goes_or_is_hidden_draws_both() {
        let mut scene = Scene::at_rest();
        let first = scene.stand(());
        let second = scene.stand(());
        assert_eq!(scene.picture(), both(Redraw::Throwers));
        scene.give(first, InheritedVisibility::HIDDEN);
        assert_eq!(scene.picture(), both(Redraw::Throwers));
        scene.remove(second);
        assert_eq!(scene.picture(), both(Redraw::Throwers));
    }

    #[test]
    fn a_mesh_that_finishes_loading_draws_both() {
        let mut scene = Scene::at_rest();
        let mut meshes = scene.app.world_mut().resource_mut::<Assets<Mesh>>();
        let _loaded = meshes.add(Cuboid::default());
        assert_eq!(scene.picture(), both(Redraw::Mesh));
        assert_eq!(scene.picture(), NOTHING);
    }

    #[test]
    fn plants_that_a_setting_plants_anew_or_takes_away_draw_both() {
        let mut scene = Scene::at_rest();
        let mut plants: Vec<Entity> = (0..40).map(|_| scene.plant()).collect();
        assert_eq!(scene.picture(), both(Redraw::Throwers));
        for plant in &mut plants {
            scene.remove(*plant);
            *plant = scene.plant();
        }
        assert_eq!(scene.picture(), both(Redraw::Throwers));
        for plant in plants {
            scene.remove(plant);
        }
        assert_eq!(scene.picture(), both(Redraw::Throwers));
    }

    #[test]
    fn plants_that_change_their_model_in_a_flight_wait_for_the_maps_turn() {
        let mut scene = Scene::at_rest();
        let plants: Vec<Entity> = (0..40).map(|_| scene.plant()).collect();
        scene.picture();
        for plant in plants {
            scene.remove(plant);
            scene.plant();
            assert!(scene.picture().iter().all(|&(_, why)| why == Redraw::Turn));
        }
    }

    #[test]
    fn a_lantern_that_changes_its_level_draws_nothing_and_one_that_goes_draws_both() {
        let mut scene = Scene::at_rest();
        let near = scene.stand(VisibilityRange::abrupt(0.0, 45.0));
        assert_eq!(scene.picture(), both(Redraw::Throwers));
        scene.remove(near);
        // This level is made of two meshes.
        let far = [(); 2].map(|()| scene.stand(VisibilityRange::abrupt(45.0, f32::MAX)));
        assert_eq!(scene.picture(), NOTHING);
        far.into_iter().for_each(|mesh| scene.remove(mesh));
        assert_eq!(scene.picture(), both(Redraw::Throwers));
    }

    #[test]
    fn another_shadow_texture_leaves_no_map_standing_for_that_picture() {
        let redraws = Redraws::default();
        let standing = Standing([true; KEPT]);
        let [first, second] = [TextureId::new(), TextureId::new()];
        let mut last = LastTexture(Some(first));
        assert_eq!(last.standing_in(first, standing, &redraws), standing);
        assert_eq!(
            last.standing_in(second, standing, &redraws),
            Standing::default()
        );
        assert_eq!(last.standing_in(second, standing, &redraws), standing);
        for map in BOTH {
            assert_eq!(redraws.of(map, Redraw::Texture), Some(1));
        }
    }

    #[test]
    fn over_eighty_still_pictures_each_map_is_drawn_ten_times_and_never_both() {
        let mut scene = Scene::at_rest();
        let mut drawn = Vec::new();
        for _ in 0..80 {
            let picture = scene.picture();
            assert!(picture.len() <= 1, "{picture:?}");
            drawn.extend(picture);
        }
        for map in BOTH {
            let turns = drawn.iter().filter(|&&turn| turn == (map, Redraw::Turn));
            assert_eq!(turns.count(), 10, "map {map}");
        }
        assert_eq!(drawn.len(), 20);
    }

    #[test]
    fn while_the_city_arrives_and_a_little_after_both_are_drawn_in_every_picture() {
        let mut scene = Scene::in_state(AppState::Home);
        scene.app.insert_resource(NewCity::awaiting());
        assert_eq!(scene.picture(), both(Redraw::NothingStood));
        for _ in 0..3 * PICTURES_A_ROUND {
            assert_eq!(scene.picture(), both(Redraw::Arriving));
        }
        scene.app.insert_resource(NewCity::showing());
        for _ in 0..FIRST_PICTURES {
            assert_eq!(scene.picture(), both(Redraw::Arriving));
        }
        assert_eq!(scene.picture(), NOTHING);
    }

    #[test]
    fn with_a_second_3d_camera_or_none_the_maps_are_bevys() {
        let mut scene = Scene::at_rest();
        let second = scene
            .app
            .world_mut()
            .spawn((Camera3d::default(), lens(1.0)))
            .id();
        assert_eq!(scene.picture(), NOTHING);
        assert!(BOTH.iter().all(|&map| !scene.keeps(map)));
        scene.remove(second);
        assert_eq!(scene.picture(), both(Redraw::NothingStood));
        scene.remove(scene.view);
        assert_eq!(scene.picture(), NOTHING);
        assert!(BOTH.iter().all(|&map| !scene.keeps(map)));
    }

    #[test]
    fn outside_home_the_maps_are_left_alone() {
        let mut scene = Scene::in_state(AppState::Match);
        for _ in 0..2 * FIRST_PICTURES {
            assert_eq!(scene.picture(), NOTHING);
        }
        assert!(BOTH.iter().all(|&map| !scene.keeps(map)));
        // Bevy's own start at the part of the view they cover, and the kept ones at the scene's edge.
        let depths = |scene: &Scene| BOTH.map(|map| scene.maps()[map].clip_from_cascade.z_axis.z);
        assert_ne!(depths(&scene), depths(&Scene::at_rest()));
    }

    #[test]
    fn leaving_home_forgets_the_maps() {
        let mut scene = Scene::at_rest();
        scene.app.world_mut().run_schedule(OnExit(AppState::Home));
        assert_eq!(scene.far_maps().standing(), Standing::default());
        assert!(BOTH.iter().all(|&map| !scene.keeps(map)));
    }

    /// Without an order the lists may still be read at the right time by chance, so the schedule
    /// itself is asked.
    #[test]
    fn the_lists_are_read_after_bevy_has_made_them() {
        let scene = Scene::at_rest();
        let world = scene.app.world();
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

    fn is_in_the_scene(place: Vec3) -> bool {
        SCENE_M
            .iter()
            .any(|[from, to]| place.cmpge(*from).all() && place.cmple(*to).all())
    }

    /// An eye as the camera orbits, over any part of the scene, and its distance from its focus.
    fn random_eye(chance: &mut Chance) -> (Transform, f32) {
        let focus = Vec3::new(
            chance.between(-1_150.0, 1_300.0),
            chance.between(1_600.0, 1_700.0),
            chance.between(-740.0, 510.0),
        );
        let turn = Quat::from_rotation_y(chance.between(0.0, TAU))
            * Quat::from_rotation_x(-chance.between(12.0, 86.0).to_radians());
        let distance_m = chance.between(5_f32.log2(), 2_400_f32.log2()).exp2();
        let eye = Transform::from_translation(focus + turn * Vec3::Z * distance_m);
        (eye.with_rotation(turn), distance_m)
    }

    /// Asserts that the maps hold, with the room the shader needs beside it, each place the picture
    /// reads from them. Returns how many places it found.
    fn assert_the_maps_hold_what_is_read(
        scene: &Scene,
        chance: &mut Chance,
        eye: &Transform,
        config: &CascadeShadowConfig,
    ) -> u32 {
        let maps = scene.maps();
        let texels_m: Vec<f32> = maps.iter().map(|map| map.texel_size).collect();
        let half_height = (FRAC_PI_4 / 2.0).tan();
        let mut places = 0;
        for (map, slice) in slices(config, &texels_m).into_iter().enumerate() {
            if !scene.keeps(map) {
                continue;
            }
            // In the last map this room may lie past the scene, where nothing is read.
            let room_m = slice.margin_m.min(SPARE_M);
            let edge = 1.0 - room_m * maps[map].clip_from_cascade.x_axis.x;
            for _ in 0..200 {
                let depth_m = chance.between(slice.near_m, slice.far_m);
                let [across, up] = [(); 2].map(|()| chance.between(-1.0, 1.0) * half_height);
                let look = Vec3::new(across * 16.0 / 9.0, up, -1.0) * depth_m;
                let place = eye.transform_point(look);
                if !is_in_the_scene(place) {
                    continue;
                }
                places += 1;
                let clip = maps[map].clip_from_world.project_point3(place);
                assert!(
                    clip.truncate().abs().max_element() <= edge + 1e-3
                        && (0.0..=1.0).contains(&clip.z),
                    "map {map}, eye {eye:?}: {place} is at {clip}"
                );
            }
        }
        places
    }

    /// Each eye stays for some pictures and drifts, so that maps kept from an earlier picture are
    /// asked too.
    #[test]
    fn a_kept_map_holds_every_place_the_picture_can_read_from_it() {
        let mut scene = Scene::at_rest();
        let mut chance = Chance(24_122_026);
        let (mut places, mut stood) = (0, 0);
        for _ in 0..300 {
            let (mut eye, distance_m) = random_eye(&mut chance);
            let config = todays_cascades(first_bound_m(distance_m));
            scene.give(scene.sun, config.clone());
            for _ in 0..4 {
                scene.look_from(eye);
                scene.app.update();
                stood += BOTH.iter().filter(|&&map| scene.stands(map)).count();
                places += assert_the_maps_hold_what_is_read(&scene, &mut chance, &eye, &config);
                eye.translation += eye.right() * chance.between(0.0, 0.1) * distance_m;
            }
        }
        assert!(places > 10_000, "only {places} places were asked");
        assert!(stood > 1_000, "only {stood} of 2,400 maps stood");
    }

    /// F2's districts throw shadows too.
    #[test]
    fn the_scene_holds_every_district() {
        for district in builtin_table().silhouettes {
            let [x, z] = district.centre_m.map(|middle| middle as f32);
            let [width, depth] = district.size_m.map(|size| size as f32 * 0.5);
            let [bottom, top] = district.alt_m.map(|height| height as f32);
            for corner in [
                Vec3::new(x - width, bottom, z - depth),
                Vec3::new(x + width, top, z + depth),
            ] {
                assert!(is_in_the_scene(corner), "{}: {corner}", district.district);
            }
        }
    }
}
