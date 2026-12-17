//! Screen-space squad figures and shared standing-height thresholds.

use af_sim::{Faction, Squad, Tick};
use bevy::{asset::RenderAssetUsages, mesh::PrimitiveTopology, prelude::*};
use gt_settings::ReduceMotion;

use crate::{
    driver::Match,
    scene::{IRONCROWN_PYLON, TIDEWARDEN_PYLON},
};

pub(super) const MEDIUM_ENTER_PX: f32 = 18.0;
pub(super) const MEDIUM_KEEP_PX: f32 = 13.0;

/// Project the nominal standing sole and crown on the rendered support pose.
/// Use the shared standing height and apply Hand visibility and viewport culling separately.
pub(super) fn projected_height_px(
    camera: &Camera,
    eye: &GlobalTransform,
    foot: Vec3,
    head: Vec3,
) -> Option<f32> {
    let viewport = camera.physical_viewport_size()?;
    if viewport.x == 0 || viewport.y == 0 {
        return None;
    }
    let foot = camera.world_to_ndc(eye, foot)?;
    let head = camera.world_to_ndc(eye, head)?;
    if !(0.0..=1.0).contains(&foot.z) || !(0.0..=1.0).contains(&head.z) {
        return None;
    }

    let span_px = (head - foot).truncate() * viewport.as_vec2() * 0.5;
    let height = span_px.length();
    height.is_finite().then_some(height)
}

pub(super) const HEIGHT_M: f32 = 1.65;
const HEIGHT_PX: f32 = 11.0;
const HALF_WIDTH: f32 = 12.0;
const COLUMN_WIDTH: f32 = HALF_WIDTH * 2.0 / 25.0;
const HALF_HEIGHT: f32 = 9.0;

#[derive(Resource, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum SquadLook {
    #[default]
    Capsule,
    Figures,
}

impl SquadLook {
    pub(super) fn from_environment() -> Self {
        match std::env::var("AF_SQUAD_LOOK") {
            Ok(value) if value == "figures" => Self::Figures,
            Ok(value) if value == "capsule" => Self::Capsule,
            Err(std::env::VarError::NotPresent) => Self::Capsule,
            other => {
                warn!("Unknown AF_SQUAD_LOOK {other:?}, keeping capsules");
                Self::Capsule
            }
        }
    }
}

#[derive(Component)]
pub(super) struct Figures;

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
        if motion.on() || (tick / 7).is_multiple_of(2) {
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

#[derive(Resource)]
pub(super) struct FigureAssets {
    meshes: [[Handle<Mesh>; 5]; 4],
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
            meshes: [Shape::Standing, Shape::Left, Shape::Right, Shape::Crouched]
                .map(|shape| std::array::from_fn(|i| meshes.add(group_mesh(shape, i + 1)))),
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

    pub(super) fn mesh(&self, shape: Shape, living: u8) -> &Handle<Mesh> {
        &self.meshes[shape as usize][usize::from(living) - 1]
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

/// Pull the billboard along its centre ray. Its projected size depends on the
/// remaining eye depth, so solve for clearance at both possible size floors.
pub(super) fn placement(
    camera: &Camera,
    eye: &GlobalTransform,
    squad: &Transform,
    lift: f32,
) -> Option<Transform> {
    let normal = *squad.up();
    let extent =
        HALF_WIDTH * normal.dot(*eye.right()).abs() + HALF_HEIGHT * normal.dot(*eye.up()).abs();
    let toward_eye = eye.translation() - squad.translation;
    let rise = toward_eye.dot(normal);
    let depth = toward_eye.dot(*eye.back());
    let pixels = camera.logical_viewport_size()?.y;
    let pixel_m = 2.0 * depth / (pixels * camera.clip_from_view().y_axis.y);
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
    if fraction > upper || fraction >= 1.0 || !pixel_m.is_finite() || depth <= 0.0 {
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
        let height = projected_height_px(&camera, &eye, Vec3::ZERO, Vec3::Y * HEIGHT_M).unwrap();
        assert!(height < MEDIUM_KEEP_PX);
        let group = squad.mul_transform(placement(&camera, &eye, &squad, 3.).unwrap());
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
        assert!(placement(&camera, &eye_at(0.5, 1000.), &squad, 3.).is_none());
    }

    #[test]
    fn steep_view_keeps_a_standing_figure_at_real_height_above_eleven_pixels() {
        let camera = camera_720p(1.);
        let rotation = Quat::from_rotation_x(-80_f32.to_radians());
        let eye = GlobalTransform::from(
            Transform::from_rotation(rotation).with_translation(rotation * Vec3::Z * 50.),
        );
        let foot = -Vec3::Y * 3.;
        let height = projected_height_px(&camera, &eye, foot, foot + Vec3::Y * HEIGHT_M).unwrap();
        assert!(height < MEDIUM_KEEP_PX);
        let group = placement(&camera, &eye, &Transform::IDENTITY, 3.).unwrap();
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
                        let local = placement(&camera, &eye, &squad, 3.).unwrap();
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
