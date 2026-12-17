//! Screen-space squad figures.

use af_sim::{Faction, Squad, Tick};
use bevy::{
    asset::RenderAssetUsages, camera::primitives::MeshAabb, mesh::PrimitiveTopology, prelude::*,
};
use gt_settings::ReduceMotion;

use crate::{
    driver::Match,
    scene::{IRONCROWN_PYLON, TIDEWARDEN_PYLON},
};

const HEIGHT_M: f32 = 1.65;
const HEIGHT_PX: f32 = 11.0;
const HALF_WIDTH: f32 = 12.0;
const COLUMN_WIDTH: f32 = HALF_WIDTH * 2.0 / 25.0;
const HALF_HEIGHT: f32 = 9.0;

const SWITCH_GAP_PX: f32 = 2.0;
const WALK_INTERVAL_TICKS: Tick = 7;

#[derive(Component, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Figures {
    // Remember the size decision even when this frame cannot be projected.
    preferred: bool,
}

impl Figures {
    pub(super) fn prefer_figures(&mut self, capsule_px: f32) -> bool {
        // Nominal height keeps the zoom decision independent of losses and pose.
        let group_px = 2.0 * HALF_HEIGHT;
        let threshold = if self.preferred {
            group_px
        } else {
            group_px - SWITCH_GAP_PX
        };
        self.preferred = capsule_px < threshold;
        self.preferred
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shape {
    Standing,
    Left,
    Right,
    Crouched,
}

impl Shape {
    pub(super) fn for_squad(game: &Match, squad: &Squad, motion: &ReduceMotion) -> Self {
        let sim = &game.sim;
        if squad.pinned(&sim.data().balance.suppression) {
            Self::Crouched
        } else if squad.still_ticks == 0 && sim.tick() != game.log.setup.scenario.start_tick {
            Self::walking(sim.tick(), motion)
        } else {
            Self::Standing
        }
    }

    fn walking(tick: Tick, motion: &ReduceMotion) -> Self {
        if motion.on() || (tick / WALK_INTERVAL_TICKS).is_multiple_of(2) {
            Self::Left
        } else {
            Self::Right
        }
    }

    fn rows(self) -> [&'static str; 11] {
        let legs = match self {
            Self::Standing => [" #o# ", "#o#o#", "#o#o#", "## ##"],
            Self::Left => [" #o# ", "#o#o#", "#o###", "##   "],
            Self::Right => [" #o# ", "#o#o#", "###o#", "   ##"],
            Self::Crouched => {
                return [
                    "     ", "     ", " ### ", " #o# ", " ### ", "##oo#", "#ooo#", "#oo##",
                    "##oo#", "#o#o#", "#####",
                ];
            }
        };
        let [a, b, c, d] = legs;
        [
            " ### ", " #o# ", " ### ", "##o##", "#ooo#", "#ooo#", "##o##", a, b, c, d,
        ]
    }
}

struct GroupMesh {
    handle: Handle<Mesh>,
    bounds: Rect,
}

#[derive(Resource)]
pub(super) struct FigureAssets {
    meshes: [[GroupMesh; 5]; 4],
    ironcrown: Handle<StandardMaterial>,
    tidewardens: Handle<StandardMaterial>,
}

impl FigureAssets {
    pub(super) fn prepare(
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
    ) -> Self {
        let mut tint = |base_color| {
            materials.add(StandardMaterial {
                base_color,
                unlit: true,
                fog_enabled: false,
                ..default()
            })
        };
        Self {
            meshes: [Shape::Standing, Shape::Left, Shape::Right, Shape::Crouched].map(|shape| {
                std::array::from_fn(|i| {
                    let mesh = group_mesh(shape, i + 1);
                    let aabb = mesh.get_aabb().expect("a living group has vertices");
                    let bounds = Rect::from_corners(aabb.min().xy(), aabb.max().xy());
                    GroupMesh {
                        handle: meshes.add(mesh),
                        bounds,
                    }
                })
            }),
            ironcrown: tint(IRONCROWN_PYLON),
            tidewardens: tint(TIDEWARDEN_PYLON),
        }
    }

    pub(super) fn material(&self, faction: Faction) -> MeshMaterial3d<StandardMaterial> {
        MeshMaterial3d(match faction {
            Faction::Ironcrown => self.ironcrown.clone(),
            Faction::Tidewardens => self.tidewardens.clone(),
        })
    }

    fn group(&self, shape: Shape, living: u8) -> &GroupMesh {
        &self.meshes[shape as usize][usize::from(living) - 1]
    }

    pub(super) fn mesh(&self, shape: Shape, living: u8) -> &Handle<Mesh> {
        &self.group(shape, living).handle
    }

    pub(super) fn glyph(
        &self,
        shape: Shape,
        living: u8,
        camera: &Camera,
        eye: &GlobalTransform,
        group: Transform,
    ) -> Option<Rect> {
        // The billboard faces the camera, so opposite corners span its projection.
        let bounds = self.group(shape, living).bounds;
        let project = |corner: Vec2| {
            camera
                .world_to_viewport(eye, group.transform_point(corner.extend(0.)))
                .ok()
        };
        Some(Rect::from_corners(
            project(bounds.min)?,
            project(bounds.max)?,
        ))
    }
}

fn group_mesh(shape: Shape, living: usize) -> Mesh {
    let mut positions = Vec::new();
    let mut colors: Vec<[f32; 4]> = Vec::new();
    let slots = [(0., -3.5), (-5., 3.5), (5., 3.5), (-10., -3.5), (10., -3.5)];
    for (x, y) in slots.into_iter().take(living) {
        for (row, pixels) in shape.rows().iter().enumerate() {
            let top = y + HEIGHT_PX * 0.5 - row as f32;
            let mut left = x - 2.5;
            for run in pixels.as_bytes().chunk_by(|a, b| a == b) {
                let right = left + run.len() as f32;
                if run[0] != b' ' {
                    let color = if run[0] == b'#' {
                        [0.025, 0.025, 0.025, 1.0]
                    } else {
                        [1.0; 4]
                    };
                    let a = [left * COLUMN_WIDTH, top - 1., 0.];
                    let b = [right * COLUMN_WIDTH, top - 1., 0.];
                    let c = [right * COLUMN_WIDTH, top, 0.];
                    let d = [left * COLUMN_WIDTH, top, 0.];
                    positions.extend([a, b, c, a, c, d]);
                    colors.extend([color; 6]);
                }
                left = right;
            }
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0., 0., 1.]; positions.len()])
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
}

pub(super) fn metres_per_pixel(camera: &Camera, eye: &GlobalTransform, at: Vec3) -> Option<f32> {
    let size = camera.logical_viewport_size()?;
    if size.min_element() <= 0.0 {
        return None;
    }
    let depth = (at - eye.translation()).dot(*eye.forward());
    let pixel_m = 2.0 * depth / (size.y * camera.clip_from_view().y_axis.y);
    (depth > 0.0 && pixel_m.is_finite() && pixel_m > 0.0).then_some(pixel_m)
}

/// Pull the billboard along its centre ray. Its projected size depends on the
/// remaining eye depth, so solve for clearance at both possible size floors.
pub(super) fn placement(
    pixel_m: f32,
    eye: &GlobalTransform,
    squad: &Transform,
    lift: f32,
) -> Option<Transform> {
    let normal = *squad.up();
    let extent =
        HALF_WIDTH * normal.dot(*eye.right()).abs() + HALF_HEIGHT * normal.dot(*eye.up()).abs();
    let toward_eye = eye.translation() - squad.translation;
    let rise = toward_eye.dot(normal);
    let minimum = HEIGHT_M / HEIGHT_PX;
    let clearance = lift - 0.05;
    // Each floor requires gain * fraction >= deficit. A low eye can
    // shrink the screen floor fast enough, but caps travel at the real floor.
    let screen = extent * pixel_m;
    let mut fraction = 0.0_f32;
    let mut upper = 1.0_f32;
    for (gain, deficit) in [
        (rise + screen, screen - clearance),
        (rise, extent * minimum - clearance),
    ] {
        if gain > 0.0 {
            fraction = fraction.max(deficit / gain);
        } else if gain < 0.0 {
            upper = upper.min(deficit / gain);
        } else if deficit > 0.0 {
            return None;
        }
    }
    if fraction > upper || fraction >= 1.0 {
        return None;
    }
    let scale = minimum.max(pixel_m * (1.0 - fraction));
    let inverse = squad.rotation.inverse();
    Some(Transform {
        translation: inverse * (toward_eye * fraction),
        rotation: inverse * eye.rotation(),
        scale: Vec3::splat(scale),
    })
}

#[cfg(test)]
mod tests {
    use bevy::camera::{CameraProjection, RenderTargetInfo};

    use super::*;

    fn vertices(mesh: &Mesh) -> &[[f32; 3]] {
        mesh.attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap()
    }

    #[test]
    fn each_loss_removes_only_the_last_silhouette() {
        assert_eq!(HEIGHT_M, crate::soldier_assets::SHELL_HEIGHT_M);
        for shape in [Shape::Standing, Shape::Left, Shape::Right, Shape::Crouched] {
            let full = group_mesh(shape, 5);
            let one = group_mesh(shape, 1);
            let per_slot = vertices(&one).len();
            assert!(per_slot > 0);
            for count in 0..=5 {
                let mesh = group_mesh(shape, count);
                assert_eq!(vertices(&mesh), &vertices(&full)[..count * per_slot]);
                let mut centres = Vec::new();
                for slot in vertices(&mesh).chunks_exact(per_slot) {
                    let x = slot.iter().map(|p| p[0]).reduce(f32::min).unwrap();
                    assert!(!centres.contains(&x));
                    centres.push(x);
                }
            }
        }
    }

    #[test]
    fn glyph_follows_every_living_mesh_including_crouched_heads() {
        let assets = FigureAssets::prepare(&mut Assets::default(), &mut Assets::default());
        let camera = camera_720p(2.);
        let eye = GlobalTransform::IDENTITY;
        let group = Transform::from_xyz(24., 12., -300.).with_scale(Vec3::splat(0.8));
        for shape in [Shape::Standing, Shape::Left, Shape::Right, Shape::Crouched] {
            for living in 1..=5 {
                let mesh = group_mesh(shape, usize::from(living));
                let mut expected = Rect::EMPTY;
                for &v in vertices(&mesh) {
                    let point = group.transform_point(Vec3::from(v));
                    expected = expected.union_point(camera.world_to_viewport(&eye, point).unwrap());
                }
                let rect = assets.glyph(shape, living, &camera, &eye, group).unwrap();
                assert!(rect.min.abs_diff_eq(expected.min, 0.001));
                assert!(rect.max.abs_diff_eq(expected.max, 0.001));
            }
        }
    }

    #[test]
    fn moving_poses_follow_ticks_and_respect_reduce_motion() {
        let mut motion = ReduceMotion::default();
        assert_eq!(Shape::walking(6, &motion), Shape::Left);
        assert_eq!(Shape::walking(7, &motion), Shape::Right);
        assert_ne!(
            vertices(&group_mesh(Shape::Left, 1)),
            vertices(&group_mesh(Shape::Right, 1))
        );
        motion.setting = true;
        assert_eq!(Shape::walking(6, &motion), Shape::walking(7, &motion));
    }

    #[test]
    fn only_a_strictly_shorter_capsule_can_yield_to_figures() {
        let mut figures = Figures::default();
        assert!(!figures.prefer_figures(16.0));
        assert!(figures.prefer_figures(15.99));
        assert!(figures.prefer_figures(17.99));
        assert!(!figures.prefer_figures(18.0));
    }

    fn project_group(
        camera: &Camera,
        eye: &GlobalTransform,
        squad: &Transform,
        lift: f32,
    ) -> Option<Transform> {
        let pixel_m = metres_per_pixel(camera, eye, squad.translation)?;
        placement(pixel_m, eye, squad, lift)
    }

    fn camera_720p(scale_factor: f32) -> Camera {
        let mut camera = Camera::default();
        camera.computed.clip_from_view = PerspectiveProjection {
            aspect_ratio: 16.0 / 9.0,
            ..default()
        }
        .get_clip_from_view();
        camera.computed.target_info = Some(RenderTargetInfo {
            physical_size: UVec2::new(1280, 720),
            scale_factor,
        });
        camera
    }

    #[test]
    fn a_low_eye_can_clear_the_deck_until_the_real_height_limits_travel() {
        let camera = camera_720p(1.);
        let squad = Transform::from_xyz(0., 3., 0.);
        let eye_at = |height, distance| {
            GlobalTransform::from(
                Transform::from_xyz(0., height, distance).looking_at(squad.translation, Vec3::Y),
            )
        };
        let eye = eye_at(2.5, 400.);
        let group = squad.mul_transform(project_group(&camera, &eye, &squad, 3.).unwrap());
        let mut bottom = f32::INFINITY;
        let mut bounds = Rect::EMPTY;
        for &v in vertices(&group_mesh(Shape::Standing, 5)) {
            let point = group.transform_point(Vec3::from(v));
            bottom = bottom.min(point.y);
            bounds = bounds.union_point(camera.world_to_viewport(&eye, point).unwrap());
        }
        assert!((bottom - 0.05).abs() < 1e-4);
        assert!(bounds.size().abs_diff_eq(Vec2::new(24., 18.), 0.01));

        // The screen floor needs over 90% travel, the real floor permits only 64%.
        assert!(project_group(&camera, &eye_at(0.5, 1000.), &squad, 3.).is_none());
    }

    #[test]
    fn steep_view_keeps_a_standing_figure_at_real_height_above_eleven_pixels() {
        let camera = camera_720p(1.);
        let rotation = Quat::from_rotation_x(-80_f32.to_radians());
        let eye = GlobalTransform::from(
            Transform::from_rotation(rotation).with_translation(rotation * Vec3::Z * 50.),
        );
        let group = project_group(&camera, &eye, &Transform::IDENTITY, 3.).unwrap();
        let mut low = f32::INFINITY;
        let mut high = f32::NEG_INFINITY;
        let mut bounds = Rect::EMPTY;
        for &v in vertices(&group_mesh(Shape::Standing, 1)) {
            let point = group.transform_point(Vec3::from(v));
            let up = point.dot(*eye.up());
            low = low.min(up);
            high = high.max(up);
            bounds = bounds.union_point(camera.world_to_viewport(&eye, point).unwrap());
        }
        assert!((high - low - 1.65).abs() < 1e-5);
        let expected_px = 1.65 * 360. * camera.clip_from_view().y_axis.y / 50.;
        assert!(expected_px > 11.);
        assert!((bounds.height() - expected_px).abs() < 0.01);
    }

    #[test]
    fn projected_bounds_and_clearance_hold_at_both_pitches_on_leaning_decks() {
        let mesh = group_mesh(Shape::Standing, 5);
        for scale_factor in [1.0, 2.0] {
            let camera = camera_720p(scale_factor);
            for distance in [200., 1500.] {
                for pitch in [35_f32, 80.] {
                    let rotation =
                        Quat::from_rotation_y(0.7) * Quat::from_rotation_x(-pitch.to_radians());
                    let eye = GlobalTransform::from(
                        Transform::from_rotation(rotation)
                            .with_translation(rotation * Vec3::Z * distance),
                    );
                    for lean in [-3_f32, 0., 3.] {
                        let squad =
                            Transform::from_rotation(Quat::from_rotation_x(lean.to_radians()));
                        let local = project_group(&camera, &eye, &squad, 3.).unwrap();
                        let group = squad.mul_transform(local);
                        assert!(group.scale.y * 11. >= HEIGHT_M - 1e-5);
                        let project = |p| camera.world_to_viewport(&eye, p).unwrap();
                        let mut bounds = Rect::EMPTY;
                        for &v in vertices(&mesh) {
                            let point = group.transform_point(Vec3::from(v));
                            assert!(point.dot(*squad.up()) + 3. > 0.);
                            bounds = bounds.union_point(project(point));
                        }
                        assert!(bounds.center().abs_diff_eq(project(Vec3::ZERO), 0.01));
                        assert!(bounds.size().abs_diff_eq(Vec2::new(24., 18.), 0.01));
                    }
                }
            }
        }
    }
}
