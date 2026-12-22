//! The levels of the city's lanterns: which mesh draws at which camera distance.
//!
//! - **What.** The city's part `stair-lanterns` holds three meshes for a lantern (near, middle, far)
//!   and a bracket, all at the same spot. A mesh is known by the name its model gives it.
//! - **How.** Bevy's `VisibilityRange` with a narrow crossfade. A lantern smaller than full size
//!   switches nearer by as much. The far level has no end, so a lantern stays in the city view.
//! - **Shadows.** The ranges of the camera that looks count for the sun's shadows too. The shadow
//!   pass does not dither, so inside a crossfade band both levels throw their whole shadow.
//! - **When.** In the frame a mesh arrives, before anything is checked for visibility.
//! - **`gt_*`.** None fits: the template has no levels by distance.

use std::{collections::BTreeSet, ops::Range};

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
/// The share of a switch distance its crossfade spans on either side.
const SWITCH_MARGIN: f32 = 0.03;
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
    /// It has one level only and is too small to be seen from far off.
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
        let from_the_camera = 0.0..0.0;
        let without_end = f32::MAX..f32::MAX;
        let to_middle = crossfade_at(MIDDLE_FROM_M * size);
        let to_far = crossfade_at(FAR_FROM_M * size);
        let (start_margin, end_margin) = match self {
            Self::Near => (from_the_camera, to_middle),
            Self::Middle => (to_middle, to_far),
            Self::Far => (to_far, without_end),
            Self::Bracket => (from_the_camera, to_far),
        };
        VisibilityRange {
            start_margin,
            end_margin,
            use_aabb: false,
        }
    }
}

fn crossfade_at(distance_m: f32) -> Range<f32> {
    distance_m * (1.0 - SWITCH_MARGIN)..distance_m * (1.0 + SWITCH_MARGIN)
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
    use super::*;

    const CITY_MESHES: [(&str, LanternMesh); 7] = [
        ("stair-lantern-near", LanternMesh::Near),
        ("stair-lantern-middle", LanternMesh::Middle),
        ("stair-lantern-far", LanternMesh::Far),
        ("stair-lantern-head-near", LanternMesh::Near),
        ("stair-lantern-head-middle", LanternMesh::Middle),
        ("stair-lantern-head-far", LanternMesh::Far),
        ("stair-lantern-bracket", LanternMesh::Bracket),
    ];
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

    /// Bevy's range has no `Debug`, so ranges are compared by their two margins.
    fn margins(range: &VisibilityRange) -> [Range<f32>; 2] {
        [range.start_margin.clone(), range.end_margin.clone()]
    }

    fn margins_on(app: &App, mesh: Entity) -> Option<[Range<f32>; 2]> {
        app.world().get::<VisibilityRange>(mesh).map(margins)
    }

    #[test]
    fn the_levels_meet_in_one_crossfade_each_and_the_far_one_has_no_end() {
        let [near, middle, far] =
            [LanternMesh::Near, LanternMesh::Middle, LanternMesh::Far].map(|mesh| mesh.range(1.0));

        assert_eq!(near.start_margin, 0.0..0.0);
        assert_eq!(near.end_margin, middle.start_margin);
        assert_eq!(middle.end_margin, far.start_margin);
        assert!(near.end_margin.end < middle.end_margin.start);
        assert_eq!(far.end_margin, f32::MAX..f32::MAX);
        assert!(!far.is_culled(100_000.0));
    }

    #[test]
    fn each_switch_fades_around_its_distance() {
        let middle = LanternMesh::Middle.range(1.0);

        for (band, at_m) in [
            (middle.start_margin, MIDDLE_FROM_M),
            (middle.end_margin, FAR_FROM_M),
        ] {
            assert!(band.start < at_m && at_m < band.end, "{band:?}");
            assert!((band.end - band.start) < at_m * 0.1, "{band:?}");
        }
    }

    #[test]
    fn the_bracket_ends_where_the_far_level_begins() {
        let bracket = LanternMesh::Bracket.range(1.0);

        assert_eq!(bracket.start_margin, 0.0..0.0);
        assert_eq!(bracket.end_margin, LanternMesh::Far.range(1.0).start_margin);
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
