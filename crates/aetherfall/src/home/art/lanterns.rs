//! The levels of the city's lanterns: which mesh draws at which camera distance.
//!
//! - **What.** The city's part `stair-lanterns` holds three meshes for a lantern (near, middle, far)
//!   and a bracket, all at the same spot. A mesh is known by the name its model gives it.
//! - **How.** Bevy's abrupt `VisibilityRange`: each switch happens at one distance, so exactly one
//!   level draws. A lantern smaller than full size switches nearer by as much. The far level and the
//!   bracket have no end, so a lantern stays in the city view.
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

/// Where a full-size lantern's near level hands over to the middle one, and the middle one to the
/// far one. A first choice: pictures decide both.
const MIDDLE_FROM_M: f32 = 45.0;
const FAR_FROM_M: f32 = 160.0;
const NAME_PREFIX: &str = "stair-lantern-";
/// Sizes are told apart by hundredths: a turned node's size reads a little differently from node
/// to node, and Bevy keeps every distinct range for good.
const SIZE_STEPS: f32 = 100.0;

/// What a lantern's mesh draws. A whole lantern and the upper part on an old post share a level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LanternMesh {
    Near,
    Middle,
    Far,
    /// It has one level only, large enough to be seen from far off, so it always draws.
    Bracket,
}

/// A mesh named as a lantern's, of a level the game does not know.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct UnknownLevel;

impl LanternMesh {
    /// What a mesh of this name draws; none for a mesh that is no lantern's.
    fn named(mesh_name: &str) -> Option<Result<Self, UnknownLevel>> {
        let level = mesh_name.strip_prefix(NAME_PREFIX)?;
        Some(match level {
            "near" | "head-near" => Ok(Self::Near),
            "middle" | "head-middle" => Ok(Self::Middle),
            "far" | "head-far" => Ok(Self::Far),
            "bracket" => Ok(Self::Bracket),
            _ => Err(UnknownLevel),
        })
    }

    /// The range this mesh shows in for a lantern `size` times the full one.
    fn range(self, size: f32) -> VisibilityRange {
        let to_middle = MIDDLE_FROM_M * size;
        let to_far = FAR_FROM_M * size;
        let without_end = f32::MAX;
        let (from_m, to_m) = match self {
            Self::Near => (0.0, to_middle),
            Self::Middle => (to_middle, to_far),
            Self::Far => (to_far, without_end),
            Self::Bracket => (0.0, without_end),
        };
        VisibilityRange::abrupt(from_m, to_m)
    }
}

/// How large a lantern stands, as a share of the full one.
fn size_of(placed: &GlobalTransform) -> f32 {
    (placed.scale().max_element() * SIZE_STEPS).round() / SIZE_STEPS
}

/// Whether the camera's height map reads a mesh of this name. A lantern's levels stand in one
/// place, so the far one, the coarsest, is enough there.
pub(in crate::home) fn is_in_the_height_map(mesh_name: &str) -> bool {
    !matches!(
        LanternMesh::named(mesh_name),
        Some(Ok(LanternMesh::Near | LanternMesh::Middle))
    )
}

/// The names of unknown levels that have been warned of.
#[derive(Resource, Default)]
struct UnknownLevels(BTreeSet<String>);

impl UnknownLevels {
    fn report(&mut self, mesh_name: &str) {
        if self.0.insert(mesh_name.to_owned()) {
            warn!(
                "City lanterns: {mesh_name} is no known level, so it draws at every distance \
                 beside the others"
            );
        }
    }
}

pub(in crate::home) fn add(app: &mut App) {
    app.init_resource::<UnknownLevels>().add_systems(
        PostUpdate,
        range_the_lanterns
            .after(TransformSystems::Propagate)
            .before(VisibilitySystems::CheckVisibility),
    );
}

fn range_the_lanterns(
    mut commands: Commands,
    arrived: Query<(Entity, &GltfMeshName, &GlobalTransform), Added<GltfMeshName>>,
    mut unknown: ResMut<UnknownLevels>,
) {
    for (entity, name, placed) in &arrived {
        match LanternMesh::named(&name.0) {
            Some(Ok(mesh)) => {
                commands.entity(entity).insert(mesh.range(size_of(placed)));
            }
            Some(Err(UnknownLevel)) => unknown.report(&name.0),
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

    const CITY_MESHES: [(&str, LanternMesh); 7] = [
        ("stair-lantern-near", LanternMesh::Near),
        ("stair-lantern-middle", LanternMesh::Middle),
        ("stair-lantern-far", LanternMesh::Far),
        ("stair-lantern-head-near", LanternMesh::Near),
        ("stair-lantern-head-middle", LanternMesh::Middle),
        ("stair-lantern-head-far", LanternMesh::Far),
        ("stair-lantern-bracket", LanternMesh::Bracket),
    ];
    const LEVELS: [LanternMesh; 3] = [LanternMesh::Near, LanternMesh::Middle, LanternMesh::Far];
    const CANAL_SIZE: f32 = 0.58;
    const NEAR_ENOUGH: f32 = 1e-3;

    fn lantern_app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        add(&mut app);
        app
    }

    fn spawn_mesh(app: &mut App, name: &str, placed: Transform) -> Entity {
        let mesh = (GltfMeshName(name.to_owned()), GlobalTransform::from(placed));
        app.world_mut().spawn(mesh).id()
    }

    /// The lantern system among the Bevy plugins it is ordered against in the game.
    fn app_with_bevys_visibility() -> App {
        let mut app = lantern_app();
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
        let ranges = LEVELS.map(|level| level.range(1.0));
        let near_to = MIDDLE_FROM_M..MIDDLE_FROM_M;
        let far_from = FAR_FROM_M..FAR_FROM_M;
        let no_end = f32::MAX..f32::MAX;

        assert!(ranges.iter().all(VisibilityRange::is_abrupt));
        assert_eq!(
            ranges.map(|range| margins(&range)),
            [
                [0.0..0.0, near_to.clone()],
                [near_to, far_from.clone()],
                [far_from, no_end],
            ]
        );
    }

    #[test]
    fn exactly_one_level_draws_at_every_distance_the_switches_included() {
        for size in [1.0, CANAL_SIZE] {
            let around_the_switches = [MIDDLE_FROM_M * size, FAR_FROM_M * size]
                .into_iter()
                .flat_map(|switch_m| [switch_m.next_down(), switch_m, switch_m.next_up()]);

            for distance_m in around_the_switches.chain([0.0, 100_000.0]) {
                let drawn = LEVELS
                    .into_iter()
                    .filter(|level| !level.range(size).is_culled(distance_m))
                    .count();
                assert_eq!(drawn, 1, "size {size} at {distance_m} m");
            }
        }
    }

    #[test]
    fn the_bracket_draws_at_every_distance() {
        let bracket = LanternMesh::Bracket.range(1.0);

        assert!(bracket.is_abrupt());
        assert_eq!(margins(&bracket), [0.0..0.0, f32::MAX..f32::MAX]);
    }

    #[test]
    fn a_smaller_lantern_switches_nearer_by_as_much() {
        let full = LanternMesh::Middle.range(1.0);
        let small = LanternMesh::Middle.range(CANAL_SIZE);

        for (small, full) in [
            (small.start_margin, full.start_margin),
            (small.end_margin, full.end_margin),
        ] {
            assert!((small.start - full.start * CANAL_SIZE).abs() < NEAR_ENOUGH);
            assert!((small.end - full.end * CANAL_SIZE).abs() < NEAR_ENOUGH);
        }
    }

    #[test]
    fn every_lantern_mesh_of_the_city_gets_its_levels_range_in_the_frame_it_arrives() {
        let mut app = lantern_app();
        let meshes = CITY_MESHES.map(|(name, mesh)| {
            let spawned = spawn_mesh(&mut app, name, Transform::IDENTITY);
            (name, spawned, mesh)
        });

        app.update();

        for (name, spawned, mesh) in meshes {
            let expected = margins(&mesh.range(1.0));
            assert_eq!(margins_on(&app, spawned), Some(expected), "{name}");
        }
    }

    #[test]
    fn a_turned_lantern_takes_its_nodes_size() {
        let mut app = lantern_app();
        let turned = Transform::from_xyz(139.73, 3.84, 83.0)
            .with_rotation(Quat::from_rotation_y(1.0))
            .with_scale(Vec3::splat(CANAL_SIZE));
        let canal = spawn_mesh(&mut app, "stair-lantern-head-near", turned);

        app.update();

        let expected = margins(&LanternMesh::Near.range(CANAL_SIZE));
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
        let mut app = lantern_app();
        let others = ["stair-lantern", "great-stair", "Lantern | Glass"]
            .map(|name| spawn_mesh(&mut app, name, Transform::IDENTITY));

        app.update();

        for other in others {
            assert_eq!(margins_on(&app, other), None);
        }
        assert!(app.world().resource::<UnknownLevels>().0.is_empty());
    }

    #[test]
    fn an_unknown_level_is_reported_once_and_gets_no_range() {
        let mut app = lantern_app();
        let unknown = ["stair-lantern-closest", "stair-lantern-closest"]
            .map(|name| spawn_mesh(&mut app, name, Transform::IDENTITY));

        app.update();

        for mesh in unknown {
            assert_eq!(margins_on(&app, mesh), None);
        }
        let reported = &app.world().resource::<UnknownLevels>().0;
        assert_eq!(
            reported.iter().collect::<Vec<_>>(),
            ["stair-lantern-closest"]
        );
    }

    #[test]
    fn the_height_map_reads_the_far_level_the_bracket_and_every_other_mesh() {
        for (name, mesh) in CITY_MESHES {
            let is_read = matches!(mesh, LanternMesh::Far | LanternMesh::Bracket);
            assert_eq!(is_in_the_height_map(name), is_read, "{name}");
        }
        assert!(is_in_the_height_map("great-stair"));
        assert!(is_in_the_height_map("stair-lantern-closest"));
    }
}
