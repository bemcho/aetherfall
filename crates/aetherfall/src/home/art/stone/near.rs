//! Which stone is near the camera, and what it wears for that: a mesh with a material for each
//! [`Reach`] ([`ReachMaterials`]) wears the one for how near its nearest cell is to a camera ([`Band`]).
//!
//! Bevy leaves a mesh out while its pipeline is built. So that a change of material never waits for
//! one, samples keep the pipelines of all three materials ready for every look of the camera
//! (`samples`). A mesh that nothing is known of has no sample and wears the near one everywhere.

use bevy::{
    asset::AssetEventSystems,
    camera::primitives::Aabb,
    ecs::{entity::EntityHashSet, query::QueryItem},
    log::warn_once,
    prelude::*,
    transform::TransformSystems,
};

use super::{
    Look, StoneMaterial, StoneUnavailable,
    cells::{self, Cells, KnownMeshes, distance_to_box},
    grain, joints, samples, swap_in_stone,
};
use crate::{
    AppState,
    home::art::{active_eyes::ActiveEyes, city::CityRoot},
};

/// How near a mesh is to a camera, by what can be seen of its stone from there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reach {
    /// The joints are deep and the grain shows.
    Near,
    /// The joints are flat and the grain still shows.
    Middle,
    /// Neither shows.
    Far,
}

impl Reach {
    /// The reach at `distance_m` of a mesh that had `before`.
    fn at(distance_m: f32, before: Self) -> Self {
        if joints::DEEP_WITHIN.holds(distance_m, before == Self::Near) {
            Self::Near
        } else if grain::SEEN_WITHIN.holds(distance_m, before != Self::Far) {
            Self::Middle
        } else {
            Self::Far
        }
    }
}

/// Inside at `near_m` or less, outside from `far_m` on, and in between as before, so that a camera
/// that hovers at one distance changes nothing back and forth.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Band {
    pub(super) near_m: f32,
    pub(super) far_m: f32,
}

impl Band {
    fn holds(self, distance_m: f32, was_inside: bool) -> bool {
        distance_m <= self.near_m || (was_inside && distance_m < self.far_m)
    }
}

/// Where a mesh stands and which parts of its space it fills.
struct Shape<'a> {
    placed: &'a GlobalTransform,
    bounds: Option<&'a Aabb>,
    cells: &'a Cells,
}

impl Shape<'_> {
    /// How far `eye` is from the mesh, and never more than from its nearest triangle, as its box
    /// and its cells each hold all of it. From `enough_m` on the box alone says so. `None` where
    /// the mesh has no usable scale. A mesh is taken to be sheared nowhere.
    fn distance_m(&self, eye: Vec3, enough_m: f32) -> Option<f32> {
        let scale = self.placed.scale().abs().min_element();
        if !scale.is_normal() {
            warn_once!(
                "City stone: a mesh has no usable scale ({scale}), it keeps its joints and its grain"
            );
            return None;
        }
        let point = self.placed.affine().inverse().transform_point3(eye);
        let to_box = self.bounds.map_or(0.0, |bounds| {
            distance_to_box(point, bounds.min().into(), bounds.max().into()) * scale
        });
        if to_box >= enough_m {
            return Some(to_box);
        }
        Some(to_box.max(self.cells.distance_to(point) * scale))
    }
}

/// The materials of a mesh whose source has one for each reach.
#[derive(Component, Clone, Debug)]
pub(super) struct ReachMaterials {
    pub(super) near: Handle<StoneMaterial>,
    pub(super) middle: Handle<StoneMaterial>,
    pub(super) far: Handle<StoneMaterial>,
}

impl ReachMaterials {
    fn of(&self, reach: Reach) -> &Handle<StoneMaterial> {
        match reach {
            Reach::Near => &self.near,
            Reach::Middle => &self.middle,
            Reach::Far => &self.far,
        }
    }

    fn reach_of(&self, worn: &Handle<StoneMaterial>) -> Reach {
        if *worn == self.near {
            Reach::Near
        } else if *worn == self.middle {
            Reach::Middle
        } else {
            Reach::Far
        }
    }
}

// A mesh outside both switch bands cannot switch again until the nearest
// eye has moved at least a whole band. Leave a metre for rounding.
const RESAMPLE_M: f32 = 4.0;
const _: () = {
    assert!(joints::DEEP_WITHIN.far_m - joints::DEEP_WITHIN.near_m > RESAMPLE_M);
    assert!(grain::SEEN_WITHIN.far_m - grain::SEEN_WITHIN.near_m > RESAMPLE_M);
};

/// Keep checking the pieces inside the bands, including after a reversal.
/// Distances are measured from the last full sample, not the previous frame.
#[derive(Default)]
struct Neighborhood {
    eyes: Vec<Vec3>,
    pieces: EntityHashSet,
}

impl Neighborhood {
    fn covers(&self, eyes: &[Vec3]) -> bool {
        self.eyes.len() == eyes.len()
            && self
                .eyes
                .iter()
                .zip(eyes)
                .all(|(&from, &now)| from.distance_squared(now) < RESAMPLE_M * RESAMPLE_M)
    }
}

/// A plain material that other code put on a mesh wins.
type Wearer = (
    Entity,
    &'static ReachMaterials,
    &'static mut MeshMaterial3d<StoneMaterial>,
    &'static Mesh3d,
    &'static GlobalTransform,
    Option<&'static Aabb>,
);

/// Writes only changed materials. Returns whether this piece must be
/// measured again before the next full sample.
fn update_reach(
    eyes: &[Vec3],
    known: &KnownMeshes,
    (_, both, mut worn, mesh, placed, bounds): QueryItem<'_, '_, Wearer>,
) -> bool {
    let before = both.reach_of(&worn.0);
    let distance = if let Some(mesh) = known.of(mesh.0.id()) {
        let shape = Shape {
            placed,
            bounds,
            cells: &mesh.cells,
        };
        // With the minimum scale applied, neither the box distance nor
        // the nearest-cell distance can change faster than the eye moves.
        eyes.iter()
            .filter_map(|&eye| shape.distance_m(eye, grain::SEEN_WITHIN.far_m))
            .reduce(f32::min)
    } else {
        warn_once!("City stone: nothing is known of a mesh, it keeps its joints and its grain");
        None
    };
    let wanted = distance.map_or(Reach::Near, |d| Reach::at(d, before));
    if wanted != before {
        worn.0 = both.of(wanted).clone();
    }
    distance.is_some_and(|d| {
        [joints::DEEP_WITHIN, grain::SEEN_WITHIN]
            .iter()
            .any(|band| d > band.near_m && d < band.far_m)
    })
}

/// A mesh that took stone, or whose place or shape changed.
type Restless = (
    With<ReachMaterials>,
    Or<(
        Changed<ReachMaterials>,
        Added<MeshMaterial3d<StoneMaterial>>,
        Changed<GlobalTransform>,
        Changed<Aabb>,
        Changed<Mesh3d>,
    )>,
);

type Wearers<'w, 's> = Query<'w, 's, Wearer, Without<MeshMaterial3d<StandardMaterial>>>;

/// Gives each mesh with a material for each reach the one of its own, and writes only to those that
/// change. While neither the joints nor the grain are drawn all three show the same, and the meshes
/// keep what they wear.
fn wear_by_nearness(
    look: Look,
    known: Res<KnownMeshes>,
    mut cameras: ActiveEyes,
    // Added reads the material's change tick. Finish that query before writing it.
    mut pieces: ParamSet<(Query<Entity, Restless>, Wearers)>,
    mut lost_bounds: RemovedComponents<Aabb>,
    mut nearby: Local<Neighborhood>,
) {
    let started = bevy::log::tracing::enabled!(target: "stone_range", bevy::log::Level::DEBUG)
        .then(bevy::platform::time::Instant::now);
    let (eyes, previous) = cameras.sample();
    if !look.close_detail_is_drawn() || eyes.is_empty() {
        nearby.eyes.clear();
        nearby.pieces.clear();
        return;
    }
    let mut measured = 0;
    if look.close_detail_switched() || known.is_changed() || !nearby.covers(eyes) {
        lost_bounds.clear();
        nearby.eyes.clear();
        nearby.eyes.extend_from_slice(eyes);
        nearby.pieces.clear();
        for piece in &mut pieces.p1() {
            measured += 1;
            let entity = piece.0;
            if update_reach(eyes, &known, piece) {
                nearby.pieces.insert(entity);
            }
        }
    } else {
        // A moved piece was not measured at the anchor in its new position.
        // Keep checking it until the next full sample, even outside a band.
        let mut changed = false;
        for entity in pieces.p0().iter().chain(lost_bounds.read()) {
            nearby.pieces.insert(entity);
            changed = true;
        }
        if eyes == previous && !changed {
            return;
        }
        let mut wearers = pieces.p1();
        nearby.pieces.retain(|&entity| {
            let Ok(piece) = wearers.get_mut(entity) else {
                return false;
            };
            measured += 1;
            update_reach(eyes, &known, piece);
            true
        });
    }
    if let Some(started) = started {
        let ns = started.elapsed().as_nanos();
        debug!(target: "stone_range", "Stone detail: {measured} meshes in {ns} ns");
    }
}

/// Adds the samples and what gives each mesh with a material for each reach the one it is to wear,
/// once its place is known and before the change is told of. A battle's camera sees no city.
pub(super) fn add(app: &mut App) {
    app.add_systems(
        PostUpdate,
        (
            cells::note_worn_meshes.run_if(resource_exists::<Assets<Mesh>>),
            samples::keep_drawn,
            wear_by_nearness,
        )
            .chain()
            .after(swap_in_stone)
            .after(TransformSystems::Propagate)
            .before(AssetEventSystems)
            .run_if(not(resource_exists::<StoneUnavailable>))
            .run_if(not(in_state(AppState::Match)))
            .run_if(any_with_component::<CityRoot>),
    );
}

#[cfg(test)]
pub(super) mod tests {
    use bevy::{asset::RenderAssetUsages, camera::primitives::MeshAabb};
    use gt_surface::SurfaceDetail;

    use super::super::cells::tests::{mesh_of, patch};
    use super::super::joints::tests::{city_app, wall};
    use super::super::tests::{plain_of, source, stone_of, switch, weathered};
    use super::super::{StoneKey, StoneUniform, city::NewCity};
    use super::*;

    #[test]
    fn a_placed_mesh_is_measured_where_it_stands() {
        let usage = RenderAssetUsages::default();
        let cells = Cells::of(&mesh_of(&[patch(0.0)], usage)).expect("cells");
        let placed = GlobalTransform::from(
            Transform::from_xyz(100.0, 0.0, 0.0).with_scale(Vec3::splat(2.0)),
        );
        let shape = Shape {
            placed: &placed,
            bounds: None,
            cells: &cells,
        };

        // The cells of the patch begin 8 m before its corner, 16 m once it is doubled.
        let metres = shape.distance_m(Vec3::new(60.0, 1.0, 1.0), 25.0);

        let metres = metres.expect("a scale");
        assert!((metres - 24.0).abs() < 0.001, "{metres}");
    }

    #[test]
    fn a_mesh_changes_its_reach_at_20_25_50_and_55_metres_and_in_between_keeps_it() {
        use Reach::{Far, Middle, Near};

        let table = [
            (19.9, Far, Near),
            (20.0, Far, Near),
            (20.1, Far, Middle),
            (22.0, Near, Near),
            (22.0, Middle, Middle),
            (24.9, Near, Near),
            (25.0, Near, Middle),
            (50.0, Far, Middle),
            (50.1, Far, Far),
            (52.0, Middle, Middle),
            (52.0, Far, Far),
            (54.9, Near, Middle),
            (55.0, Middle, Far),
            (55.0, Near, Far),
        ];

        for (metres, before, after) in table {
            let reach = Reach::at(metres, before);
            assert_eq!(reach, after, "{metres} m after {before:?}");
        }
    }

    /// The stone pieces and their meshes under the city's root, the stone off.
    pub(in super::super) fn near_app() -> App {
        let mut app = city_app();
        app.init_asset::<Mesh>();
        app.world_mut()
            .spawn((CityRoot, Transform::default(), Visibility::default()));
        app
    }

    /// A piece of `family` whose mesh is `data`.
    pub(in super::super) fn piece_of(app: &mut App, family: &str, data: Mesh) -> Entity {
        let bounds = data.get_aabb().expect("positions");
        let mesh = app.world_mut().resource_mut::<Assets<Mesh>>().add(data);
        let piece = wall(app, family);
        app.world_mut()
            .entity_mut(piece)
            .insert((Mesh3d(mesh), bounds));
        piece
    }

    /// A piece of the flags whose mesh is `triangles`.
    pub(in super::super) fn piece(app: &mut App, triangles: &[[Vec3; 3]]) -> Entity {
        piece_of(
            app,
            "flags",
            mesh_of(triangles, RenderAssetUsages::default()),
        )
    }

    pub(in super::super) fn camera_at(app: &mut App, eye: Vec3) -> Entity {
        app.world_mut()
            .spawn((Camera3d::default(), GlobalTransform::from_translation(eye)))
            .id()
    }

    fn move_camera(app: &mut App, camera: Entity, eye: Vec3) {
        app.world_mut()
            .entity_mut(camera)
            .insert(GlobalTransform::from_translation(eye));
        app.update();
    }

    fn set_active(app: &mut App, camera: Entity, is_active: bool) {
        let mut camera = app.world_mut().get_mut::<Camera>(camera);
        camera.as_mut().expect("a camera").is_active = is_active;
        app.update();
    }

    /// The stone on, a piece of `triangles` and a camera at `eye`.
    fn scene(triangles: &[[Vec3; 3]], eye: Vec3) -> (App, Entity, Entity) {
        let mut app = near_app();
        let piece = piece(&mut app, triangles);
        let camera = camera_at(&mut app, eye);
        switch(&mut app, SurfaceDetail::Procedural);
        (app, piece, camera)
    }

    fn is_deep(app: &App, mesh: Entity) -> bool {
        let key = StoneKey::from(&weathered(app, mesh).extension);
        key.joint_sheet.is_some()
    }

    fn is_grained(app: &App, mesh: Entity) -> bool {
        StoneKey::from(&weathered(app, mesh).extension).grained
    }

    /// A city that lists the relief of the flags and the maps of a grain.
    pub(in super::super) fn list_the_grain(app: &mut App) {
        let server = app.world().resource::<AssetServer>().clone();
        let maps = ["flags-relief", "near-stone-relief", "near-stone-surface"]
            .map(|map| server.load(format!("city://modules/maps/{map}.ktx2")));
        app.insert_resource(NewCity::holding(maps.to_vec()));
    }

    /// Its triangle begins at x = 10, so from [`before_it`] it is 10 - x metres away.
    const ENDING_AT_TEN: [Vec3; 3] = [
        Vec3::new(10.0, 2.0, 2.0),
        Vec3::new(12.0, 2.0, 2.0),
        Vec3::new(10.0, 2.0, 4.0),
    ];

    fn before_it(x: f32) -> Vec3 {
        Vec3::new(x, 2.0, 3.0)
    }

    pub(in super::super) fn set_joints(app: &mut App, joints: joints::DeepJoints) {
        app.insert_resource(joints);
        app.update();
    }

    #[test]
    fn small_steps_and_reversals_match_measuring_every_frame() {
        let mut app = near_app();
        list_the_grain(&mut app);
        let piece = piece(&mut app, &[ENDING_AT_TEN]);
        let camera = camera_at(&mut app, before_it(-60.0));
        switch(&mut app, SurfaceDetail::Procedural);
        let mut expected = Reach::Far;
        // Approach both thresholds from either side. Each individual step
        // is smaller than the resample radius, but their sum crosses it.
        let mut quarters = 280_i32;
        for target in [212, 228, 199, 215, 83, 91, 80, 99, 100, 220, 280] {
            while quarters != target {
                quarters += (target - quarters).signum();
                let distance = quarters as f32 * 0.25;
                move_camera(&mut app, camera, before_it(10.0 - distance));
                expected = Reach::at(distance, expected);
                let materials = app.world().get::<ReachMaterials>(piece).unwrap();
                assert_eq!(
                    stone_of(&app, piece),
                    Some(materials.of(expected).id()),
                    "{distance} m"
                );
            }
        }
    }

    #[test]
    fn a_moved_piece_stays_in_the_sample_when_the_eye_reverses() {
        let (mut app, piece, camera) = scene(&[ENDING_AT_TEN], before_it(-80.));
        move_camera(&mut app, camera, before_it(-77.));
        // At the near limit now, but 23 m from the original sample.
        app.world_mut()
            .entity_mut(piece)
            .insert(GlobalTransform::from_xyz(-67., 0., 0.));
        app.update();
        assert!(is_deep(&app, piece));
        // Still within 4 m of the anchor, now 26 m from the piece.
        move_camera(&mut app, camera, before_it(-83.));
        assert!(!is_deep(&app, piece));
    }

    #[test]
    fn reattaching_a_material_rechecks_the_piece_even_with_a_stationary_camera() {
        let (mut app, piece, _) = scene(&[ENDING_AT_TEN], before_it(-80.0));
        let materials = app.world().get::<ReachMaterials>(piece).unwrap().clone();
        assert_eq!(stone_of(&app, piece), Some(materials.far.id()));
        app.world_mut()
            .entity_mut(piece)
            .remove::<MeshMaterial3d<StoneMaterial>>();
        app.update();
        app.world_mut()
            .entity_mut(piece)
            .insert(MeshMaterial3d(materials.near));
        app.update();
        assert_eq!(stone_of(&app, piece), Some(materials.far.id()));
    }

    #[test]
    fn removing_bounds_rechecks_a_distant_piece_with_a_stationary_eye() {
        let (mut app, piece, _) = scene(&[ENDING_AT_TEN], before_it(0.0));
        let away = Aabb::from_min_max(Vec3::splat(100.), Vec3::splat(110.));
        app.world_mut().entity_mut(piece).insert(away);
        app.update();
        assert!(!is_deep(&app, piece));
        app.world_mut().entity_mut(piece).remove::<Aabb>();
        app.update();
        assert!(is_deep(&app, piece));
    }

    #[test]
    fn moving_either_eye_beyond_the_sample_refreshes_the_neighborhood() {
        let first = Vec3::new(1., 2., 3.);
        let second = Vec3::new(50., 2., 3.);
        let nearby = Neighborhood {
            eyes: vec![first, second],
            ..default()
        };
        assert!(nearby.covers(&[first + Vec3::X, second - Vec3::Y]));
        assert!(!nearby.covers(&[first, second + Vec3::Z * RESAMPLE_M]));
        assert!(!nearby.covers(&[first - Vec3::X * RESAMPLE_M, second]));
        assert!(!nearby.covers(&[first]));
    }

    #[test]
    fn a_long_floor_is_deep_by_its_near_corner_though_its_middle_is_far() {
        let [start, end] = [Vec3::ZERO, Vec3::new(400.0, 0.0, 10.0)];
        let floor = [
            [start, Vec3::new(400.0, 0.0, 0.0), end],
            [start, end, Vec3::new(0.0, 0.0, 10.0)],
        ];

        let (app, floor, _) = scene(&floor, Vec3::new(-10.0, 0.0, 0.0));

        assert!(is_deep(&app, floor));
    }

    #[test]
    fn a_floor_whose_box_is_near_but_whose_triangles_are_far_is_flat() {
        let ends = [patch(-54.0), patch(50.0)];

        let (app, floor, _) = scene(&ends, Vec3::new(0.0, 2.0, 2.0));

        assert!(!is_deep(&app, floor));
    }

    #[test]
    fn a_mesh_goes_deep_at_20_metres_and_flat_again_only_from_25() {
        let (mut app, piece, camera) = scene(&[ENDING_AT_TEN], before_it(-20.0));
        assert!(!is_deep(&app, piece), "30 m");

        for (x, deep, why) in [
            (-12.0, false, "22 m on the way in"),
            (-9.0, true, "19 m"),
            (-12.0, true, "22 m on the way out"),
            (-16.0, false, "26 m"),
        ] {
            move_camera(&mut app, camera, before_it(x));

            assert_eq!(is_deep(&app, piece), deep, "{why}");
        }
    }

    #[test]
    fn a_mesh_takes_the_grain_at_50_metres_and_drops_it_with_its_maps_only_from_55() {
        for joints in [joints::DeepJoints::On, joints::DeepJoints::Off] {
            let mut app = near_app();
            list_the_grain(&mut app);
            app.insert_resource(joints);
            let piece = piece(&mut app, &[ENDING_AT_TEN]);
            let camera = camera_at(&mut app, before_it(-60.0));
            switch(&mut app, SurfaceDetail::Procedural);
            assert!(!is_grained(&app, piece), "70 m, {joints:?}");

            for (x, grained, why) in [
                (-43.0, false, "53 m on the way in"),
                (-39.0, true, "49 m"),
                (-43.0, true, "53 m on the way out"),
                (-46.0, false, "56 m"),
                (0.0, true, "10 m at once"),
                (-60.0, false, "70 m at once"),
            ] {
                move_camera(&mut app, camera, before_it(x));

                assert_eq!(is_grained(&app, piece), grained, "{why}, {joints:?}");
                let base = &weathered(&app, piece).base;
                assert_eq!(base.occlusion_texture.is_some(), grained, "{why}");
                assert_eq!(base.depth_map.is_some(), grained, "{why}");
            }
        }
    }

    #[test]
    fn stone_without_a_relief_drops_the_grain_far_off_too() {
        let mut app = near_app();
        list_the_grain(&mut app);
        let rock = mesh_of(&[ENDING_AT_TEN], RenderAssetUsages::default());
        let rock = piece_of(&mut app, "bank-rock", rock);
        let camera = camera_at(&mut app, before_it(0.0));
        switch(&mut app, SurfaceDetail::Procedural);
        assert!(is_grained(&app, rock), "10 m");
        assert!(!is_deep(&app, rock), "it has no relief");

        move_camera(&mut app, camera, before_it(-46.0));

        assert!(!is_grained(&app, rock), "56 m");
        assert_eq!(weathered(&app, rock).base.occlusion_texture, None);
    }

    #[test]
    fn with_its_row_off_and_on_again_the_grain_comes_back_within_reach_and_not_far_off() {
        for (x, comes_back, why) in [
            (0.0, true, "10 m"),
            (-30.0, true, "40 m"),
            (-60.0, false, "70 m"),
        ] {
            let mut app = near_app();
            list_the_grain(&mut app);
            let piece = piece(&mut app, &[ENDING_AT_TEN]);
            camera_at(&mut app, before_it(x));
            switch(&mut app, SurfaceDetail::Procedural);
            assert_eq!(is_grained(&app, piece), comes_back, "{why} at first");

            app.insert_resource(grain::StoneGrain::Off);
            app.update();
            assert!(!is_grained(&app, piece), "{why} with the row off");

            app.insert_resource(grain::StoneGrain::On);
            app.update();
            assert_eq!(is_grained(&app, piece), comes_back, "{why} on again");
        }
    }

    #[test]
    fn far_off_no_mesh_has_deep_joints_and_near_only_those_in_reach() {
        let mut app = near_app();
        let pieces = [0.0, 100.0, 200.0].map(|x| piece(&mut app, &[patch(x)]));
        let camera = camera_at(&mut app, Vec3::new(-1000.0, 0.0, 0.0));
        switch(&mut app, SurfaceDetail::Procedural);
        assert_eq!(pieces.map(|piece| is_deep(&app, piece)), [false; 3]);

        move_camera(&mut app, camera, Vec3::new(101.0, 2.0, 1.0));

        assert_eq!(
            pieces.map(|piece| is_deep(&app, piece)),
            [false, true, false]
        );
    }

    /// The near and the middle material of `piece`.
    fn materials_of(app: &App, piece: Entity) -> [&StoneMaterial; 2] {
        let both = app.world().get::<ReachMaterials>(piece).expect("materials");
        let made = app.world().resource::<Assets<StoneMaterial>>();
        [&both.near, &both.middle].map(|handle| made.get(handle).expect("the material"))
    }

    #[test]
    fn the_middle_material_is_the_one_made_with_the_joints_row_off() {
        let mut app = near_app();
        let piece = piece(&mut app, &[patch(0.0)]);
        app.insert_resource(joints::DeepJoints::Off);
        switch(&mut app, SurfaceDetail::Procedural);

        let [made_off, middle] = materials_of(&app, piece);
        assert_eq!(
            StoneKey::from(&middle.extension),
            StoneKey::from(&made_off.extension)
        );
        assert_eq!(
            StoneUniform::from(&middle.extension),
            StoneUniform::from(&made_off.extension)
        );
        assert_eq!(middle.base.emissive_texture, None);
        assert_eq!(made_off.base.emissive_texture, None);
        assert_eq!(
            middle.base.base_color_texture,
            made_off.base.base_color_texture
        );

        set_joints(&mut app, joints::DeepJoints::On);

        let [near, middle] = materials_of(&app, piece);
        assert!(near.base.emissive_texture.is_some(), "the relief");
        assert_eq!(middle.base.emissive_texture, None);
        assert_eq!(StoneKey::from(&middle.extension).joint_sheet, None);
    }

    #[test]
    fn with_the_row_off_every_mesh_is_flat_and_on_again_only_the_near_ones_are_deep() {
        let beside = Vec3::new(1.0, 1.0, 1.0);
        let (mut app, piece, camera) = scene(&[patch(0.0)], beside);
        assert!(is_deep(&app, piece));

        set_joints(&mut app, joints::DeepJoints::Off);
        assert!(!is_deep(&app, piece));

        set_joints(&mut app, joints::DeepJoints::On);
        assert!(is_deep(&app, piece));

        set_joints(&mut app, joints::DeepJoints::Off);
        move_camera(&mut app, camera, Vec3::new(500.0, 0.0, 0.0));
        set_joints(&mut app, joints::DeepJoints::On);
        assert!(!is_deep(&app, piece), "the camera left meanwhile");
    }

    #[test]
    fn with_the_stone_off_a_mesh_has_one_plain_material() {
        let (mut app, piece, _) = scene(&[patch(0.0)], Vec3::new(1.0, 1.0, 1.0));

        switch(&mut app, SurfaceDetail::Classic);

        assert!(plain_of(&app, piece).is_some());
        assert_eq!(stone_of(&app, piece), None);
        assert!(app.world().get::<ReachMaterials>(piece).is_none());

        switch(&mut app, SurfaceDetail::Procedural);
        assert!(is_deep(&app, piece));
    }

    #[test]
    fn a_mesh_that_moves_while_the_camera_stands_is_measured_again() {
        let (mut app, piece, _) = scene(&[patch(0.0)], Vec3::new(1.0, 1.0, 1.0));
        assert!(is_deep(&app, piece));

        let away = GlobalTransform::from_xyz(500.0, 0.0, 0.0);
        app.world_mut().entity_mut(piece).insert(away);
        app.update();

        assert!(!is_deep(&app, piece));
    }

    /// How many materials of meshes were written.
    #[derive(Resource, Default)]
    struct Writes(usize);

    fn count_writes(
        written: Query<(), (With<ReachMaterials>, Changed<MeshMaterial3d<StoneMaterial>>)>,
        mut writes: ResMut<Writes>,
    ) {
        writes.0 += written.iter().count();
    }

    #[test]
    fn only_a_mesh_that_changes_is_written_to() {
        let mut app = near_app();
        app.init_resource::<Writes>()
            .add_systems(Last, count_writes);
        for x in [0.0, 100.0, 200.0] {
            piece(&mut app, &[patch(x)]);
        }
        let camera = camera_at(&mut app, Vec3::new(-1000.0, 0.0, 0.0));
        switch(&mut app, SurfaceDetail::Procedural);
        let written_by = |app: &mut App, eye: Vec3| {
            app.world_mut().resource_mut::<Writes>().0 = 0;
            move_camera(app, camera, eye);
            app.world().resource::<Writes>().0
        };

        assert_eq!(written_by(&mut app, Vec3::new(-900.0, 0.0, 0.0)), 0);
        assert_eq!(written_by(&mut app, Vec3::new(101.0, 2.0, 1.0)), 1);
        assert_eq!(written_by(&mut app, Vec3::new(101.0, 3.0, 1.0)), 0);
        assert_eq!(written_by(&mut app, Vec3::new(-900.0, 0.0, 0.0)), 1);
    }

    #[test]
    fn a_plain_material_that_other_code_puts_on_stays_wherever_the_camera_goes() {
        let (mut app, piece, camera) = scene(&[patch(0.0)], Vec3::new(1.0, 1.0, 1.0));
        let garden = source(&mut app, "modules/maps/garden-colour.ktx2");

        app.world_mut()
            .entity_mut(piece)
            .insert(MeshMaterial3d(garden.clone()));
        app.update();
        move_camera(&mut app, camera, Vec3::new(500.0, 0.0, 0.0));
        move_camera(&mut app, camera, Vec3::new(1.0, 1.0, 1.0));

        assert_eq!(plain_of(&app, piece), Some(garden.id()));
        assert_eq!(stone_of(&app, piece), None);
        assert!(app.world().get::<ReachMaterials>(piece).is_none());
    }

    #[test]
    fn only_an_active_camera_counts() {
        let beside = Vec3::new(1.0, 1.0, 1.0);
        let away = Vec3::new(500.0, 0.0, 0.0);
        let (mut app, piece, far_camera) = scene(&[patch(0.0)], away);
        let near_camera = camera_at(&mut app, beside);
        set_active(&mut app, near_camera, false);
        assert!(!is_deep(&app, piece));

        set_active(&mut app, near_camera, true);
        assert!(is_deep(&app, piece), "the nearest of the two");

        set_active(&mut app, near_camera, false);
        assert!(!is_deep(&app, piece));

        set_active(&mut app, near_camera, true);
        set_active(&mut app, near_camera, false);
        set_active(&mut app, far_camera, false);
        move_camera(&mut app, far_camera, beside);
        assert!(!is_deep(&app, piece), "with no eye nothing changes");
    }

    #[test]
    fn a_mesh_that_nothing_is_known_of_stays_deep() {
        let mut app = near_app();
        let unknown = wall(&mut app, "flags");
        camera_at(&mut app, Vec3::splat(500.0));

        switch(&mut app, SurfaceDetail::Procedural);

        assert!(is_deep(&app, unknown));
    }

    /// Leaves for `state` with the next frame.
    fn go_to(app: &mut App, state: AppState) {
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(state);
    }

    #[test]
    fn a_battle_measures_nothing_and_home_catches_up() {
        let (mut app, piece, camera) = scene(&[patch(0.0)], Vec3::new(1.0, 1.0, 1.0));
        go_to(&mut app, AppState::Match);

        move_camera(&mut app, camera, Vec3::new(500.0, 0.0, 0.0));
        assert!(is_deep(&app, piece));

        go_to(&mut app, AppState::Home);
        app.update();
        assert!(!is_deep(&app, piece));
    }
}
