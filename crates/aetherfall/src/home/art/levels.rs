//! The levels of what stands in the city many times over or is finely made, such as lanterns, windows,
//! roofs, kerbs, the bays of the north arcade, the wheels of the engine halls, the planets, the top and
//! the front of the Weigh House, the compass on the vault's roof, the greenhouse's pieces, the garden
//! stairs and what people sit and play on: which mesh draws at which camera distance.
//!
//! - **What.** A [`Family`] is one thing in several meshes (near, middle, far, and what always
//!   draws), all at the same spot. A mesh is known by the name its model gives it; a number at the
//!   end, as in `kerb-near-7`, only tells it from its like.
//! - **How.** Bevy's abrupt `VisibilityRange`: each switch happens at one distance, so exactly one
//!   level draws. A thing smaller than full size switches nearer by as much. The far level has no
//!   end, so it stays in the city view.
//! - **No fade.** A crossfade dithers, and Home's depth prepass does not dither opaque materials:
//!   where the main pass leaves out a pixel of the nearer level, that level's depth still hides the
//!   one behind, which tears holes. `gardens/wind.rs` cures this for the plants only.
//! - **Shadows.** One level throws each shadow. For the sun, the CPU picks meshes by the camera
//!   that looks, but on the GPU Bevy 0.20.1 does not find that camera and measures from its shadow
//!   LOD origin. The two must be one place: at 1x Bevy takes Home's camera by itself, and above 1x
//!   `present.rs` keeps `ShadowLodOrigin` on it.
//! - **When.** In the frame a mesh arrives, before anything is checked for visibility.
//! - **`gt_*`.** None fits: the template has no levels by distance.

use std::collections::BTreeSet;

use bevy::{
    camera::visibility::{VisibilityRange, VisibilitySystems},
    gltf::GltfMeshName,
    prelude::*,
    transform::TransformSystems,
};

use super::{
    arcade_bays, barrel_roofs, flywheels, garden_stairs, greenhouse, house_domes, kerbs, lanterns,
    orbit_rails, people_places, planets, sun, vault_compass, weigh_house_front, weigh_house_top,
    windows,
};

/// Everything in the city that has levels.
const FAMILIES: [&Family; 20] = [
    &lanterns::FAMILY,
    &windows::FAMILY,
    &barrel_roofs::FAMILY,
    &house_domes::FAMILY,
    &kerbs::FAMILY,
    &flywheels::FAMILY,
    &sun::FAMILY,
    &planets::FAMILY,
    &orbit_rails::FAMILY,
    &weigh_house_top::POSTS,
    &weigh_house_top::BELT,
    &weigh_house_top::WALL,
    &weigh_house_front::FAMILY,
    &arcade_bays::FAMILY,
    &vault_compass::FAMILY,
    &greenhouse::FAMILY,
    &garden_stairs::FAMILY,
    &people_places::FURNITURE,
    &people_places::CLIMBING,
    &people_places::GAZEBO,
];
/// Sizes are told apart by hundredths: a turned node's size reads a little differently from node
/// to node, and Bevy keeps every distinct range for good.
const SIZE_STEPS: f32 = 100.0;
/// Drawn points on a metre that is one metre away, at 1440 lines, a render scale of 2 and the Table's
/// field of view of 45 degrees. What a family's distances are measured against.
#[cfg(test)]
pub(super) const POINTS_A_METRE_AT_1_M: f32 = 3477.0;

/// One thing of the city that comes in several meshes.
pub(super) struct Family {
    /// What the names of all its meshes begin with.
    pub(super) prefix: &'static str,
    /// What each of its meshes draws, by the rest of the name without its number.
    pub(super) meshes: &'static [(&'static str, Level)],
    /// Where the near level of a full-size one hands over to the middle one.
    pub(super) middle_from_m: f32,
    /// Where the middle level of a full-size one hands over to the far one.
    pub(super) far_from_m: f32,
}

/// What a mesh with levels draws. Several meshes of a family can be of one level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Level {
    Near,
    Middle,
    Far,
    /// It has one level only, large enough to be seen from far off, so it always draws.
    Every,
}

/// A mesh named as one of a family, of a level the game does not know.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct UnknownLevel;

impl Family {
    /// What a mesh of this name draws; none for a mesh of another family or of none.
    fn level_of(&self, mesh_name: &str) -> Option<Result<Level, UnknownLevel>> {
        mesh_name.strip_prefix(self.prefix)?;
        Some(
            self.known(mesh_name)
                .map(|(_, level)| level)
                .ok_or(UnknownLevel),
        )
    }

    /// Which of the family's meshes a mesh of this name is, by the name the family knows it by.
    pub(super) fn mesh_called(&self, mesh_name: &str) -> Option<&'static str> {
        self.known(mesh_name).map(|(name, _)| name)
    }

    fn known(&self, mesh_name: &str) -> Option<(&'static str, Level)> {
        let rest = without_number(mesh_name.strip_prefix(self.prefix)?);
        self.meshes.iter().find(|(name, _)| *name == rest).copied()
    }

    /// The range in which `level` shows for one `size` times the full one.
    fn range(&self, level: Level, size: f32) -> VisibilityRange {
        let to_middle = self.middle_from_m * size;
        let to_far = self.far_from_m * size;
        let without_end = f32::MAX;
        let (from_m, to_m) = match level {
            Level::Near => (0.0, to_middle),
            Level::Middle => (to_middle, to_far),
            Level::Far => (to_far, without_end),
            Level::Every => (0.0, without_end),
        };
        VisibilityRange::abrupt(from_m, to_m)
    }
}

/// The name without the `-NUMBER` at its end, if it has one.
fn without_number(name: &str) -> &str {
    match name.rsplit_once('-') {
        Some((start, number))
            if !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            start
        }
        _ => name,
    }
}

/// The family a mesh of this name belongs to, and what it draws there.
fn named(mesh_name: &str) -> Option<(&'static Family, Result<Level, UnknownLevel>)> {
    FAMILIES
        .into_iter()
        .find_map(|family| Some((family, family.level_of(mesh_name)?)))
}

/// How large it stands, as a share of the full one.
fn size_of(placed: &GlobalTransform) -> f32 {
    (placed.scale().max_element() * SIZE_STEPS).round() / SIZE_STEPS
}

/// Whether the camera's height map reads a mesh of this name. All levels stand in one place, so the
/// far one, the coarsest, is enough there.
pub(in crate::home) fn is_in_the_height_map(mesh_name: &str) -> bool {
    !matches!(named(mesh_name), Some((_, Ok(Level::Near | Level::Middle))))
}

/// The names of unknown levels that have been warned of.
#[derive(Resource, Default)]
struct UnknownLevels(BTreeSet<String>);

impl UnknownLevels {
    fn report(&mut self, mesh_name: &str) {
        if self.0.insert(mesh_name.to_owned()) {
            warn!(
                "City levels: {mesh_name} is no known level, so it draws at every distance beside \
                 the others"
            );
        }
    }
}

pub(in crate::home) fn add(app: &mut App) {
    app.init_resource::<UnknownLevels>().add_systems(
        PostUpdate,
        range_the_levels
            .after(TransformSystems::Propagate)
            .before(VisibilitySystems::CheckVisibility),
    );
}

fn range_the_levels(
    mut commands: Commands,
    arrived: Query<(Entity, &GltfMeshName, &GlobalTransform), Added<GltfMeshName>>,
    mut unknown: ResMut<UnknownLevels>,
) {
    for (entity, name, placed) in &arrived {
        match named(&name.0) {
            Some((family, Ok(level))) => {
                let range = family.range(level, size_of(placed));
                commands.entity(entity).insert(range);
            }
            Some((_, Err(UnknownLevel))) => unknown.report(&name.0),
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::ops::Range;

    use bevy::{
        camera::visibility::{VisibilityRangePlugin, VisibleEntityRanges},
        transform::TransformPlugin,
    };

    use super::*;
    use crate::home::tests::add_headless_visibility;

    const WINDOW: &Family = &windows::FAMILY;
    const ROOF: &Family = &barrel_roofs::FAMILY;
    const DOME: &Family = &house_domes::FAMILY;
    const KERB: &Family = &kerbs::FAMILY;
    const FLYWHEEL: &Family = &flywheels::FAMILY;
    const SUN: &Family = &sun::FAMILY;
    const PLANET: &Family = &planets::FAMILY;
    const RAILS: &Family = &orbit_rails::FAMILY;
    const POSTS: &Family = &weigh_house_top::POSTS;
    const BELT: &Family = &weigh_house_top::BELT;
    const WALL: &Family = &weigh_house_top::WALL;
    const FRONT: &Family = &weigh_house_front::FAMILY;
    const BAY: &Family = &arcade_bays::FAMILY;
    const COMPASS: &Family = &vault_compass::FAMILY;
    const HOUSE: &Family = &greenhouse::FAMILY;
    const STAIR: &Family = &garden_stairs::FAMILY;
    const FURNITURE: &Family = &people_places::FURNITURE;
    const CLIMBING: &Family = &people_places::CLIMBING;
    const GAZEBO: &Family = &people_places::GAZEBO;
    /// Every mesh with levels as the city's models name it, told here once more on its own.
    const CITY_MESHES: [(&str, &Family, Level); 67] = [
        ("stair-lantern-near", LANTERN, Level::Near),
        ("stair-lantern-middle", LANTERN, Level::Middle),
        ("stair-lantern-far", LANTERN, Level::Far),
        ("stair-lantern-head-near", LANTERN, Level::Near),
        ("stair-lantern-head-middle", LANTERN, Level::Middle),
        ("stair-lantern-head-far", LANTERN, Level::Far),
        ("stair-lantern-bracket", LANTERN, Level::Every),
        ("tall-window-near-a", WINDOW, Level::Near),
        ("tall-window-near-b", WINDOW, Level::Near),
        ("tall-window-near-c", WINDOW, Level::Near),
        ("tall-window-middle", WINDOW, Level::Middle),
        ("tall-window-far", WINDOW, Level::Far),
        ("barrel-roof-near", ROOF, Level::Near),
        ("barrel-roof-middle", ROOF, Level::Middle),
        ("barrel-roof-far", ROOF, Level::Far),
        ("house-dome-near", DOME, Level::Near),
        ("house-dome-middle", DOME, Level::Middle),
        ("house-dome-far", DOME, Level::Far),
        ("house-dome-pane", DOME, Level::Every),
        ("kerb-near-508", KERB, Level::Near),
        ("kerb-far-508", KERB, Level::Far),
        ("flywheel-near", FLYWHEEL, Level::Near),
        ("flywheel-middle", FLYWHEEL, Level::Middle),
        ("flywheel-far", FLYWHEEL, Level::Far),
        ("sun-near", SUN, Level::Near),
        ("sun-middle", SUN, Level::Middle),
        ("sun-far", SUN, Level::Far),
        ("planet-near", PLANET, Level::Near),
        ("planet-middle", PLANET, Level::Middle),
        ("planet-far", PLANET, Level::Far),
        ("orbit-rails-near", RAILS, Level::Near),
        ("orbit-rails-far", RAILS, Level::Far),
        ("top-post-near", POSTS, Level::Near),
        ("top-post-far", POSTS, Level::Far),
        ("starred-belt-near", BELT, Level::Near),
        ("starred-belt-far", BELT, Level::Far),
        ("drum-wall-near", WALL, Level::Near),
        ("drum-wall-far", WALL, Level::Far),
        ("house-front-near", FRONT, Level::Near),
        ("house-front-middle", FRONT, Level::Middle),
        ("house-front-far", FRONT, Level::Far),
        ("arcade-bay-near", BAY, Level::Near),
        ("arcade-bay-middle", BAY, Level::Middle),
        ("arcade-bay-far", BAY, Level::Far),
        ("vault-compass-near", COMPASS, Level::Near),
        ("vault-compass-middle", COMPASS, Level::Middle),
        ("vault-compass-far", COMPASS, Level::Far),
        ("greenhouse-column-near-7", HOUSE, Level::Near),
        ("greenhouse-rib-middle", HOUSE, Level::Middle),
        ("greenhouse-lamp-far", HOUSE, Level::Far),
        ("greenhouse-stair-post-near", HOUSE, Level::Near),
        ("greenhouse-finial-far", HOUSE, Level::Far),
        ("greenhouse-door-middle", HOUSE, Level::Middle),
        ("greenhouse-glass-all", HOUSE, Level::Every),
        ("garden-stair-near-4", STAIR, Level::Near),
        ("garden-stair-middle-31", STAIR, Level::Middle),
        ("garden-stair-far-58", STAIR, Level::Far),
        ("garden-stair-body-80", STAIR, Level::Every),
        ("place-furniture-near-1", FURNITURE, Level::Near),
        ("place-furniture-middle-2", FURNITURE, Level::Middle),
        ("place-furniture-far-3", FURNITURE, Level::Far),
        ("place-climbing-near-1", CLIMBING, Level::Near),
        ("place-climbing-middle-2", CLIMBING, Level::Middle),
        ("place-climbing-far-3", CLIMBING, Level::Far),
        ("place-gazebo-near-1", GAZEBO, Level::Near),
        ("place-gazebo-middle-2", GAZEBO, Level::Middle),
        ("place-gazebo-far-3", GAZEBO, Level::Far),
    ];

    const LEVELS: [Level; 3] = [Level::Near, Level::Middle, Level::Far];
    const LANTERN: &Family = &lanterns::FAMILY;
    const CANAL_SIZE: f32 = 0.58;
    const NEAR_ENOUGH: f32 = 1e-3;

    fn levels_app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        add(&mut app);
        app
    }

    fn spawn_mesh(app: &mut App, name: &str, placed: Transform) -> Entity {
        let mesh = (GltfMeshName(name.to_owned()), GlobalTransform::from(placed));
        app.world_mut().spawn(mesh).id()
    }

    /// The system among the Bevy plugins it is ordered against in the game.
    fn app_with_bevys_visibility() -> App {
        let mut app = levels_app();
        app.add_plugins((
            AssetPlugin::default(),
            TransformPlugin,
            VisibilityRangePlugin,
        ))
        .init_asset::<Mesh>();
        add_headless_visibility(&mut app);
        app
    }

    /// Bevy's range has no `Debug`, so ranges are compared by their two margins.
    fn margins(range: &VisibilityRange) -> [Range<f32>; 2] {
        [range.start_margin.clone(), range.end_margin.clone()]
    }

    fn margins_on(app: &App, mesh: Entity) -> Option<[Range<f32>; 2]> {
        app.world().get::<VisibilityRange>(mesh).map(margins)
    }

    #[test]
    fn each_switch_happens_at_one_distance_and_the_far_level_has_no_end() {
        for family in FAMILIES {
            let ranges = LEVELS.map(|level| family.range(level, 1.0));
            let near_to = family.middle_from_m..family.middle_from_m;
            let far_from = family.far_from_m..family.far_from_m;
            let no_end = f32::MAX..f32::MAX;

            assert!(ranges.iter().all(VisibilityRange::is_abrupt));
            assert_eq!(
                ranges.map(|range| margins(&range)),
                [
                    [0.0..0.0, near_to.clone()],
                    [near_to, far_from.clone()],
                    [far_from, no_end],
                ],
                "{}",
                family.prefix
            );
        }
    }

    #[test]
    fn exactly_one_level_draws_at_every_distance_the_switches_included() {
        for (family, size) in FAMILIES
            .into_iter()
            .flat_map(|family| [1.0, CANAL_SIZE, 1.04].map(|size| (family, size)))
        {
            let around_the_switches = [family.middle_from_m * size, family.far_from_m * size]
                .into_iter()
                .flat_map(|switch_m| [switch_m.next_down(), switch_m, switch_m.next_up()]);

            for distance_m in around_the_switches.chain([0.0, 100_000.0]) {
                let drawn = LEVELS
                    .into_iter()
                    .filter(|&level| !family.range(level, size).is_culled(distance_m))
                    .count();
                let prefix = family.prefix;
                assert_eq!(drawn, 1, "{prefix} of size {size} at {distance_m} m");
            }
        }
    }

    #[test]
    fn a_mesh_without_levels_draws_at_every_distance() {
        let bracket = LANTERN.range(Level::Every, 1.0);

        assert!(bracket.is_abrupt());
        assert_eq!(margins(&bracket), [0.0..0.0, f32::MAX..f32::MAX]);
    }

    #[test]
    fn a_smaller_lantern_switches_nearer_by_as_much() {
        let full = LANTERN.range(Level::Middle, 1.0);
        let small = LANTERN.range(Level::Middle, CANAL_SIZE);

        for (small, full) in [
            (small.start_margin, full.start_margin),
            (small.end_margin, full.end_margin),
        ] {
            assert!((small.start - full.start * CANAL_SIZE).abs() < NEAR_ENOUGH);
            assert!((small.end - full.end * CANAL_SIZE).abs() < NEAR_ENOUGH);
        }
    }

    #[test]
    fn every_mesh_of_a_family_gets_its_levels_range_in_the_frame_it_arrives() {
        let mut app = levels_app();
        let meshes = CITY_MESHES.map(|(name, family, level)| {
            let spawned = spawn_mesh(&mut app, name, Transform::IDENTITY);
            (name, spawned, family, level)
        });

        app.update();

        for (name, spawned, family, level) in meshes {
            let expected = margins(&family.range(level, 1.0));
            assert_eq!(margins_on(&app, spawned), Some(expected), "{name}");
        }
    }

    #[test]
    fn a_turned_lantern_takes_its_nodes_size() {
        let mut app = levels_app();
        let turned = Transform::from_xyz(139.73, 3.84, 83.0)
            .with_rotation(Quat::from_rotation_y(1.0))
            .with_scale(Vec3::splat(CANAL_SIZE));
        let canal = spawn_mesh(&mut app, "stair-lantern-head-near", turned);

        app.update();

        let expected = margins(&LANTERN.range(Level::Near, CANAL_SIZE));
        assert_eq!(margins_on(&app, canal), Some(expected));
    }

    /// Guards the system's place in the frame: before the transforms are propagated the lantern
    /// reads as full size, and after Bevy's range check its range comes too late.
    #[test]
    fn bevys_range_check_judges_a_small_lantern_by_its_own_size_in_its_first_frame() {
        // Past the canal lantern's switch to its far level, short of a full-size lantern's.
        const CAMERA_AT_M: f32 = 120.0;
        let mut app = app_with_bevys_visibility();
        let camera = (
            Camera::default(),
            Transform::from_xyz(0.0, 0.0, CAMERA_AT_M),
        );
        let camera = app.world_mut().spawn(camera).id();
        let small = Transform::from_scale(Vec3::splat(CANAL_SIZE));
        let lantern = app.world_mut().spawn((small, Visibility::default())).id();
        let [near, far] = ["stair-lantern-near", "stair-lantern-far"].map(|name| {
            let name = GltfMeshName(name.to_owned());
            let mesh = (name, Transform::IDENTITY, ChildOf(lantern));
            app.world_mut().spawn(mesh).id()
        });

        app.update();

        let in_range = app.world().resource::<VisibleEntityRanges>();
        assert!(!in_range.entity_is_in_range_of_view(near, camera));
        assert!(in_range.entity_is_in_range_of_view(far, camera));
    }

    #[test]
    fn any_other_mesh_gets_no_range() {
        let mut app = levels_app();
        let others = [
            "stair-lantern",
            "tall-window",
            "barrel-roofs",
            "house-domes",
            "north-flywheel",
            "Kerb stone",
            "great-stair",
            "Lantern | Glass",
        ]
        .map(|name| spawn_mesh(&mut app, name, Transform::IDENTITY));

        app.update();

        for other in others {
            assert_eq!(margins_on(&app, other), None);
        }
        assert!(app.world().resource::<UnknownLevels>().0.is_empty());
    }

    #[test]
    fn only_a_number_behind_a_dash_is_left_out_of_a_name() {
        fn known(name: &str) -> Result<Level, UnknownLevel> {
            KERB.level_of(name).expect("a kerb")
        }

        for number in ["0", "7", "0508", "99999"] {
            assert_eq!(known(&format!("kerb-near-{number}")), Ok(Level::Near));
            assert_eq!(known(&format!("kerb-far-{number}")), Ok(Level::Far));
        }
        for name in [
            "kerb-near.001",
            "kerb-near-7.001",
            "kerb-near7",
            "kerb-near-",
            "kerb-near-7a",
            "kerb-near-7-7",
            "kerb-7",
        ] {
            assert_eq!(known(name), Err(UnknownLevel), "{name}");
        }
    }

    #[test]
    fn two_meshes_of_one_name_both_get_its_range() {
        let mut app = levels_app();
        let low = spawn_mesh(&mut app, "house-dome-near", Transform::IDENTITY);
        let steep = spawn_mesh(&mut app, "house-dome-near", Transform::IDENTITY);

        app.update();

        let expected = Some(margins(&DOME.range(Level::Near, 1.0)));
        assert_eq!(
            [low, steep].map(|dome| margins_on(&app, dome)),
            [expected.clone(), expected]
        );
    }

    #[test]
    fn an_unknown_level_is_reported_once_and_gets_no_range() {
        let mut app = levels_app();
        let unknown = [
            "stair-lantern-closest",
            "stair-lantern-closest",
            "tall-window-near-d",
        ]
        .map(|name| spawn_mesh(&mut app, name, Transform::IDENTITY));

        app.update();

        for mesh in unknown {
            assert_eq!(margins_on(&app, mesh), None);
        }
        let reported = &app.world().resource::<UnknownLevels>().0;
        assert_eq!(
            reported.iter().collect::<Vec<_>>(),
            ["stair-lantern-closest", "tall-window-near-d"]
        );
    }

    #[test]
    fn the_height_map_reads_the_far_level_and_every_mesh_without_levels() {
        for (name, _, level) in CITY_MESHES {
            let is_read = matches!(level, Level::Far | Level::Every);
            assert_eq!(is_in_the_height_map(name), is_read, "{name}");
        }
        assert!(is_in_the_height_map("great-stair"));
        assert!(is_in_the_height_map("stair-lantern-closest"));
    }
}
