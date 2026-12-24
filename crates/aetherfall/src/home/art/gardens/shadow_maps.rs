//! Which plants are drawn into which of the sun's shadow maps.
//!
//! Bevy lists for each map every plant that throws a shadow in the box round the map, and each is
//! drawn there with all the triangles of its close mesh: up to 250,000 for a tree, four times a
//! picture. Two things change those lists after Bevy has made them.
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
//!   A map that stays standing (`preview_light/far_maps.rs`) takes every plant Bevy lists for it: it
//!   is still read when the view has moved.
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
    light::{CascadeShadowConfig, Cascades, SimulationLightSystems, cascade::Cascade},
    math::{Affine3A, Vec3A},
    prelude::*,
};

use super::{planting::GardenDecoration, wind::GardenMaterial};
use crate::{
    AppState,
    home::{
        art::city::HeldForFirstPicture,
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
    With<GardenDecoration>,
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
    plants: Plants,
    mut stand_ins: Query<&mut ViewVisibility, With<StandIn>>,
) {
    for (sun, config, cascades, mut lists) in &mut suns {
        let to_sun = Vec3A::from(*sun.back());
        for (view, lists) in &mut lists.entities {
            let (Ok((camera, Projection::Perspective(lens))), Some(maps)) =
                (cameras.get(*view), cascades.cascades.get(view))
            else {
                continue;
            };
            for (map, (list, cascade)) in lists.iter_mut().zip(maps).enumerate() {
                if !far_maps.as_ref().is_some_and(|far| far.keeps(map)) {
                    let read = ReadPart::of_map(map, cascade, config, camera, lens);
                    leave_out_what_shades_nothing(&mut list.entities, &read, to_sun, &plants);
                }
                if map >= FIRST_COARSE_MAP {
                    put_in_the_stand_ins(&mut list.entities, &plants, &mut stand_ins);
                }
            }
        }
    }
}

fn leave_out_what_shades_nothing(
    casters: &mut Vec<Entity>,
    read: &ReadPart,
    to_sun: Vec3A,
    plants: &Plants,
) {
    casters.retain(|&caster| {
        let shades_nothing = plants.get(caster).is_ok_and(|(stands, bounds, _, traced)| {
            !read.can_be_shaded(stands, bounds, traced, to_sun)
        });
        !shades_nothing
    });
}

fn put_in_the_stand_ins(
    casters: &mut [Entity],
    plants: &Plants,
    stand_ins: &mut Query<&mut ViewVisibility, With<StandIn>>,
) {
    for caster in &mut *casters {
        if let Ok((_, _, Some(&ShadowedBy(stand_in)), _)) = plants.get(*caster)
            && let Ok(mut drawn) = stand_ins.get_mut(stand_in)
        {
            // Without this Bevy does not hand it to the renderer.
            drawn.set_visible();
            *caster = stand_in;
        }
    }
    // As Bevy leaves them: the renderer compares each list with the last one in order.
    casters.sort_unstable();
}

/// The part of the view that is read from one map, in the camera's own space.
struct ReadPart {
    camera_from_world: Affine3A,
    near_m: f32,
    far_m: f32,
    half_width: f32,
    half_height: f32,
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
        Self {
            camera_from_world: camera.affine().inverse(),
            near_m,
            far_m: config.bounds[map],
            half_width: half_height * lens.aspect_ratio,
            half_height,
            look_aside_m: LOOK_ASIDE_M + LOOK_ASIDE_TEXELS * cascade.texel_size,
        }
    }

    /// Whether the shadow of a plant with these bounds can fall into the part.
    fn can_be_shaded(
        &self,
        stands: &GlobalTransform,
        bounds: &Aabb,
        traced: Option<&TracedShadow>,
        to_sun: Vec3A,
    ) -> bool {
        if to_sun.y <= LOWEST_SUN {
            return true;
        }
        let from = stands.affine().transform_point3a(bounds.center);
        let radius_m = stands.radius_vec3a(bounds.half_extents);
        let to_the_keel_m = (from.y + radius_m - LOWEST_M).max(0.0) / to_sun.y;
        let down_m = traced
            .and_then(|traced| traced.length_under(to_sun))
            .map_or(to_the_keel_m, |length_m| length_m.min(to_the_keel_m));
        self.is_touched(from, from - to_sun * down_m, radius_m + self.look_aside_m)
    }

    /// Whether a ball that moves from one place to the other can touch the part. In doubt yes: it
    /// is no only where the ball stays on the far side of one of the part's planes.
    fn is_touched(&self, from: Vec3A, to: Vec3A, radius_m: f32) -> bool {
        let ends = [from, to].map(|end| self.camera_from_world.transform_point3a(end));
        // Each way out of the part, and how far out the plane lies.
        let side = |x: f32, y: f32, half: f32| (Vec3A::new(x, y, half).normalize(), 0.0);
        [
            (Vec3A::Z, -self.near_m),
            (Vec3A::NEG_Z, self.far_m),
            side(1.0, 0.0, self.half_width),
            side(-1.0, 0.0, self.half_width),
            side(0.0, 1.0, self.half_height),
            side(0.0, -1.0, self.half_height),
        ]
        .into_iter()
        .all(|(outward, plane_m)| {
            ends.iter()
                .any(|end| end.dot(outward) - plane_m <= radius_m)
        })
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};

    use bevy::{
        camera::visibility::{RenderLayers, VisibleMeshEntities},
        ecs::system::RunSystemOnce,
        light::{LightPlugin, NotShadowCaster},
    };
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
        home::art::city::{NewCity, installed_register_digest, stand_in},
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
        read.can_be_shaded(&stands, &plant_bounds(), None, to_sun)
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
        assert!(shades(0, Vec3::new(500.0, 0.0, 500.0), Vec3A::X));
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
        let view = world
            .spawn((camera(), Projection::Perspective(lens())))
            .id();
        let lists = (0..4)
            .map(|_| VisibleMeshEntities {
                entities: plants.to_vec(),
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
        world
            .spawn((
                GardenDecoration("p close".to_owned()),
                GlobalTransform::from_translation(EYE + from_the_eye),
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

    /// Here and not beside the function: only `art` can make a city with parts.
    #[test]
    fn the_box_the_far_maps_take_for_the_city_is_round_its_parts_from_its_root() {
        let scratch = Scratch::new("gardens-shadow-maps-city-box");
        let mut app = App::new();
        app.add_plugins((TaskPoolPlugin::default(), AssetPlugin::default()))
            .init_asset::<WorldAsset>();
        stand_in::stream_into(&mut app, &scratch.0.join("city"));
        let root = Vec3::new(0.0, 1_600.0, 0.0);
        let round = app.world().resource::<NewCity>().box_round_its_parts(root);
        let round = round.expect("the parts are known");
        let [min, max] = [
            Vec3A::new(0.0, 1_600.0, -40.0),
            Vec3A::new(130.0, 1_628.9, 180.0),
        ];
        assert!(round.min.abs_diff_eq(min, 1e-3), "{}", round.min);
        assert!(round.max.abs_diff_eq(max, 1e-3), "{}", round.max);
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
}
