//! Distance-driven locomotion and upper-body timing for living Shells.
//!
//! Locomotion adapted from Roadside Picnic Overwatch, copyright (c) 2026
//! Emil Tomov, under the MIT license. See the repository LICENSE.

use std::time::Duration;

use bevy::{
    animation::{AnimationTargetId, animated_field},
    prelude::*,
};
use gt_anim::{BoneRole, RolePose, advance_phase};

const GAIT_BLEND: Duration = Duration::from_millis(180);
const WALK_CYCLE_M: f32 = 1.5;
const RUN_CYCLE_M: f32 = 2.7;
const RUN_ENTER_MPS: f32 = 2.3;
const RUN_EXIT_MPS: f32 = 2.1;
// Deck samples reconstructed from f32 world coordinates can differ at rest.
const DECK_TRAVEL_TOLERANCE_M: f32 = 0.0005;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ShellGait {
    Idle,
    Walk,
    Run,
}

/// Keep this on the logical slot across rig changes and while showing a marker.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ShellStride {
    gait: ShellGait,
    phase: f32,
}

impl ShellStride {
    pub(crate) fn new(slot: usize) -> Self {
        Self {
            gait: ShellGait::Idle,
            phase: (slot % 5) as f32 / 5.0,
        }
    }

    pub(crate) fn gait(self) -> ShellGait {
        self.gait
    }

    pub(crate) fn phase(self) -> f32 {
        self.phase
    }

    /// Consume each accepted travel interval once, using X/Z metres and facing
    /// in the same support frame. Take deck travel from `deck_travel`, never
    /// from world positions. Use zero travel on a support change or snap.
    /// `height_ratio` is the Shell height divided by Roadside's in-game height.
    pub(crate) fn advance(
        &mut self,
        travel: Vec2,
        forward: Vec2,
        elapsed: Duration,
        height_ratio: f32,
    ) {
        let distance = travel.length();
        if elapsed.is_zero() || !distance.is_finite() {
            return;
        }
        if distance == 0.0 {
            self.gait = ShellGait::Idle;
            return;
        }

        let speed = distance / elapsed.as_secs_f32();
        let threshold = match self.gait {
            ShellGait::Run => RUN_EXIT_MPS,
            _ => RUN_ENTER_MPS,
        };
        let cycle = if speed >= threshold {
            self.gait = ShellGait::Run;
            RUN_CYCLE_M
        } else {
            self.gait = ShellGait::Walk;
            WALK_CYCLE_M
        } * height_ratio;
        if cycle.is_finite() && cycle > 0.0 && (distance / cycle).is_finite() {
            self.phase = advance_phase(self.phase, cycle, travel.to_array(), forward.to_array());
        }
    }
}

/// X/Z travel across a deck between two accepted samples, in deck metres. Each
/// world position is read in the frame of the deck sampled with it, so the
/// deck's own descent, lean and drift cancel and never count as walking. The
/// facing handed to `ShellStride::advance` must be in the same deck frame.
/// Treat differences below half a millimetre as world-coordinate roundoff.
pub(crate) fn deck_travel(
    from: Vec3,
    from_deck: &GlobalTransform,
    to: Vec3,
    to_deck: &GlobalTransform,
) -> Vec2 {
    let from = from_deck.affine().inverse().transform_point3(from);
    let to = to_deck.affine().inverse().transform_point3(to);
    let travel = (to - from).xz();
    if travel.length_squared() < DECK_TRAVEL_TOLERANCE_M.powi(2) {
        Vec2::ZERO
    } else {
        travel
    }
}

#[derive(Clone, Copy)]
struct GaitClip {
    node: AnimationNodeIndex,
    duration_s: f32,
}

/// Resolve the named Idle, Walk and Run nodes once per ready asset.
pub(crate) struct ShellClips {
    idle: GaitClip,
    walk: GaitClip,
    run: GaitClip,
}

impl ShellClips {
    pub(crate) fn new(
        graph: &AnimationGraph,
        clips: &Assets<AnimationClip>,
        idle: AnimationNodeIndex,
        walk: AnimationNodeIndex,
        run: AnimationNodeIndex,
    ) -> Option<Self> {
        let track = |node| {
            let AnimationNodeType::Clip(handle) = &graph.get(node)?.node_type else {
                return None;
            };
            let duration_s = clips.get(handle)?.duration();
            (duration_s.is_finite() && duration_s > 0.0).then_some(GaitClip { node, duration_s })
        };
        Some(Self {
            idle: track(idle)?,
            walk: track(walk)?,
            run: track(run)?,
        })
    }

    /// Call before Bevy evaluates the animation, with transitions owned by this
    /// living player. A fresh player starts directly in the slot's current gait.
    pub(crate) fn apply(
        &self,
        stride: ShellStride,
        player: &mut AnimationPlayer,
        transitions: &mut AnimationTransitions,
    ) {
        let clip = match stride.gait() {
            ShellGait::Idle => self.idle,
            ShellGait::Walk => self.walk,
            ShellGait::Run => self.run,
        };
        if transitions.get_main_animation() != Some(clip.node) {
            transitions.play(player, clip.node, GAIT_BLEND).repeat();
        }

        // The faded-out gait and its replacement use the same normalized phase.
        // Idle alone advances using Bevy's animation clock.
        for clip in [self.walk, self.run] {
            if let Some(active) = player.animation_mut(clip.node) {
                active
                    .set_speed(0.0)
                    .set_seek_time(stride.phase() * clip.duration_s);
            }
        }
    }
}

/// Prepare the shared clip before building its graph. Keep root rotation and
/// joint translations such as hip bob. Formation owns the model's translation.
pub(crate) fn strip_root_translation(clip: &mut AnimationClip, root: AnimationTargetId) {
    if let Some(curves) = clip.curves_for_target_mut(root) {
        let translation = animated_field!(Transform::translation);
        curves.retain(|curve| curve.0.evaluator_id() != translation.evaluator_id());
    }
}

/// Call after capturing the rendered pose and before handing it to physics.
/// Removing transitions also takes the player out of the live gait writer.
pub(crate) fn stop_for_physical_pose(world: &mut World, player: Entity) {
    if let Ok(mut entity) = world.get_entity_mut(player) {
        if let Some(mut player) = entity.get_mut::<AnimationPlayer>() {
            player.stop_all();
        }
        entity.remove::<AnimationTransitions>();
    }
}

/// Additive model-axis turns to apply to the freshly evaluated locomotion pose.
/// Use the visible target direction in model space (+Z forward). The optional
/// progress is the age of the latest visible volley divided by the M3 tracer
/// lifetime, so recoil starts on the volley and is gone when the tracer expires.
pub(crate) fn aim_pose(direction: Vec3, tracer_progress: Option<f32>) -> RolePose {
    let mut pose = RolePose::STILL;
    let Some(direction) = direction.try_normalize() else {
        return pose;
    };
    let yaw = direction.x.atan2(direction.z).clamp(-0.75, 0.75);
    let pitch = (-direction.y)
        .atan2(direction.xz().length())
        .clamp(-0.4, 0.4);
    let recoil = tracer_progress
        .filter(|progress| progress.is_finite())
        .map_or(0.0, |progress| 1.0 - progress.clamp(0.0, 1.0));

    pose.roles[BoneRole::Chest as usize] =
        Quat::from_rotation_y(yaw * 0.4) * Quat::from_rotation_x(pitch * 0.4 - 0.06 * recoil);
    pose.roles[BoneRole::Head as usize] =
        Quat::from_rotation_y(yaw * 0.6) * Quat::from_rotation_x(pitch * 0.6);
    let arms =
        Quat::from_rotation_y(yaw * 0.6) * Quat::from_rotation_x(pitch * 0.6 - 0.12 * recoil);
    pose.roles[BoneRole::UpperArmL as usize] = arms;
    pose.roles[BoneRole::UpperArmR as usize] = arms;
    pose
}

#[cfg(test)]
mod tests {
    use bevy::animation::transition::{advance_transitions, expire_completed_transitions};

    use super::*;
    use crate::soldier_formation::SupportPose;

    fn near(actual: f32, expected: f32) {
        assert!((actual - expected).abs() < 1e-5, "{actual} != {expected}");
    }

    /// World positions put through f32 at deck height leave a few 1e-5 m of
    /// noise, so deck-derived values are compared to a millimetre.
    fn near_mm(actual: f32, expected: f32) {
        assert!((actual - expected).abs() < 1e-3, "{actual} != {expected}");
    }

    /// A deck that, as `t` goes 0 to 1, descends 8 m, leans 3 degrees and drifts
    /// 1.2 m in X and 0.8 m in -Z.
    fn moving_deck(t: f32) -> Transform {
        Transform::from_xyz(100.0 + 1.2 * t, 340.0 - 8.0 * t, 205.0 - 0.8 * t)
            .with_rotation(Quat::from_rotation_x((3.0 * t).to_radians()))
    }

    /// Deck travel for a Shell at deck-local `from` at deck time `t0` and `to`
    /// at `t1`, derived only from the world positions and deck frames.
    fn deck_step((t0, from): (f32, Vec3), (t1, to): (f32, Vec3)) -> Vec2 {
        let (from_deck, to_deck) = (moving_deck(t0), moving_deck(t1));
        deck_travel(
            from_deck.transform_point(from),
            &GlobalTransform::from(from_deck),
            to_deck.transform_point(to),
            &GlobalTransform::from(to_deck),
        )
    }

    #[test]
    fn soldiers_motion_excludes_deck_descent_lean_and_drift_from_stride_input() {
        let start = Vec3::new(0.5, 0.0, 1.0);
        let end = start + Vec3::Z * 0.345;
        let (from_deck, to_deck) = (moving_deck(0.0), moving_deck(1.0));
        let world = to_deck.transform_point(end) - from_deck.transform_point(start);
        assert!(world.length() > 7.0, "descent must be in the world delta");
        assert!(
            world.xz().length() > 1.0,
            "drift must be in the world delta"
        );

        // The only input the stride sees is the one the deck frame produced.
        let accepted = deck_step((0.0, start), (1.0, end));
        assert!(
            accepted.abs_diff_eq(Vec2::new(0.0, 0.345), 1e-3),
            "{accepted} is not the 0.345 m the Shell walked on the deck"
        );

        // Feeding the world delta instead is what a regression would do. It
        // reads as a sprint, so this test fails if support movement leaks in.
        let interval = Duration::from_millis(200);
        let mut leaked = ShellStride::new(0);
        leaked.advance(world.xz(), Vec2::Y, interval, 0.92);
        assert_eq!(leaked.gait(), ShellGait::Run);

        let mut stride = ShellStride::new(0);
        stride.advance(accepted, Vec2::Y, interval, 0.92);
        assert_eq!(stride.gait(), ShellGait::Walk);
        near_mm(stride.phase(), 0.25);

        // The same walk split in four, each part sampled on its own deck frame.
        let mut partitioned = ShellStride::new(0);
        for part in 0..4 {
            let (a, b) = (part as f32 / 4.0, (part + 1) as f32 / 4.0);
            let travel = deck_step((a, start.lerp(end, a)), (b, start.lerp(end, b)));
            partitioned.advance(travel, Vec2::Y, interval / 4, 0.92);
        }
        assert_eq!(partitioned.gait(), ShellGait::Walk);
        near_mm(partitioned.phase(), stride.phase());

        // A faster interval on a later deck frame switches to Run.
        let run = deck_step((1.0, end), (1.5, end + Vec3::Z * 0.621));
        stride.advance(run, Vec2::Y, Duration::from_millis(100), 0.92);
        assert_eq!(stride.gait(), ShellGait::Run);
        near_mm(stride.phase(), 0.5);

        let phase = stride.phase();
        let planted = end + Vec3::Z * 0.621;
        for (t0, t1, facing) in [(1.5, 1.75, Vec2::X), (1.75, 2.0, Vec2::NEG_Y)] {
            let stopped = deck_step((t0, planted), (t1, planted));
            assert_eq!(stopped, Vec2::ZERO);
            stride.advance(stopped, facing, interval, 0.92);
            assert_eq!(stride.gait(), ShellGait::Idle);
            assert_eq!(stride.phase(), phase);
        }
    }

    #[test]
    fn soldiers_motion_formation_slots_stride_only_for_local_walk() {
        let start = Vec2::new(-0.4, 1.0);
        let walk = Vec2::Y * 0.15;
        let end = start + walk;
        let facing = Vec2::Y;
        let interval = Duration::from_millis(100);
        let sample = |time, previous, current| {
            let deck = moving_deck(time);
            let formation = SupportPose::new(&deck, Vec2::splat(4.0))
                .unwrap()
                .place_slots(previous, current, 1.0, facing)
                .unwrap();
            (GlobalTransform::from(deck), formation)
        };

        let (mut from_deck, mut from) = sample(0.0, start, start);
        let mut strides: [_; 5] = std::array::from_fn(ShellStride::new);
        for (index, slot) in from.slots.iter().enumerate() {
            assert!(
                from.slots[..index]
                    .iter()
                    .all(|other| other.local != slot.local)
            );
        }

        for (time, previous, current, expected_travel, expected_gait) in [
            (0.25, start, start, Vec2::ZERO, ShellGait::Idle),
            (0.5, start, end, walk, ShellGait::Walk),
            (0.75, end, end, Vec2::ZERO, ShellGait::Idle),
            (1.0, end, end, Vec2::ZERO, ShellGait::Idle),
        ] {
            let (to_deck, to) = sample(time, previous, current);
            assert!(to.travel.abs_diff_eq(expected_travel, 1e-3));

            for (index, stride) in strides.iter_mut().enumerate() {
                let before = from.slots[index].world.translation;
                let after = to.slots[index].world.translation;
                let world_delta = after - before;
                assert!(world_delta.y < -1.0 && world_delta.xz().length() > 0.2);

                let travel = deck_travel(before, &from_deck, after, &to_deck);
                assert!(
                    travel.abs_diff_eq(expected_travel, 1e-3),
                    "slot {index} at deck sample {time}: {travel} != {expected_travel}"
                );

                let phase = stride.phase();
                stride.advance(travel, facing, interval, 1.0);
                assert_eq!(stride.gait(), expected_gait, "slot {index} at {time}");
                if expected_gait == ShellGait::Walk {
                    // This 0.15 m step covers one tenth of the 1.5 m walk cycle.
                    near_mm(stride.phase(), phase + 0.1);
                } else {
                    assert_eq!(travel, Vec2::ZERO, "slot {index} at {time}");
                    assert_eq!(stride.phase(), phase, "slot {index} at {time}");
                }
            }
            (from_deck, from) = (to_deck, to);
        }
    }

    #[test]
    fn soldiers_motion_stationary_and_turning_in_place_hold_phase() {
        let mut stride = ShellStride::new(2);
        let tick = Duration::from_millis(50);
        stride.advance(Vec2::Y * 0.2, Vec2::Y, tick, 1.0);
        assert_eq!(stride.gait(), ShellGait::Run);
        let phase = stride.phase();
        for facing in [Vec2::Y, Vec2::X, Vec2::NEG_Y] {
            stride.advance(Vec2::ZERO, facing, tick, 1.0);
            assert_eq!(stride.gait(), ShellGait::Idle);
            near(stride.phase(), phase);
        }
        stride.advance(Vec2::NEG_Y * 0.075, Vec2::NEG_Y, tick, 1.0);
        assert_eq!(stride.gait(), ShellGait::Walk);
        near(stride.phase(), phase + 0.05);
    }

    #[test]
    fn soldiers_motion_keeps_phase_on_a_moving_turn_and_reverses_for_backsteps() {
        let mut stride = ShellStride::new(4);
        let interval = Duration::from_millis(100);
        stride.advance(Vec2::Y * 0.15, Vec2::Y, interval, 1.0);
        near(stride.phase(), 0.9);
        stride.advance(Vec2::X * 0.18, Vec2::X, interval, 1.0);
        near(stride.phase(), 0.02);
        stride.advance(Vec2::NEG_X * 0.15, Vec2::X, interval, 1.0);
        near(stride.phase(), 0.92);
    }

    #[test]
    fn soldiers_motion_walk_run_dead_band_preserves_phase_and_slot_offsets() {
        let mut slots: [_; 5] = std::array::from_fn(ShellStride::new);
        let interval = Duration::from_millis(100);
        let mut phase = 0.0;
        for (speed, gait, cycle) in [
            (2.2, ShellGait::Walk, 1.5),
            (2.4, ShellGait::Run, 2.7),
            (2.2, ShellGait::Run, 2.7),
            (2.0, ShellGait::Walk, 1.5),
        ] {
            let distance = speed * interval.as_secs_f32();
            phase += distance / cycle;
            for (slot, stride) in slots.iter_mut().enumerate() {
                stride.advance(Vec2::Y * distance, Vec2::Y, interval, 1.0);
                assert_eq!(stride.gait(), gait);
                near(stride.phase(), (slot as f32 / 5.0 + phase).rem_euclid(1.0));
            }
        }
    }

    #[test]
    fn soldiers_motion_samples_both_clips_during_blend_and_resumes_on_a_new_player() {
        let mut clips = Assets::<AnimationClip>::default();
        let (graph, nodes) = AnimationGraph::from_clips([2.0, 1.0, 0.67].map(|duration| {
            let mut clip = AnimationClip::default();
            clip.set_duration(duration);
            clips.add(clip)
        }));
        let [idle, walk, run]: [AnimationNodeIndex; 3] = nodes.try_into().unwrap();
        let clips = ShellClips::new(&graph, &clips, idle, walk, run).unwrap();
        let mut stride = ShellStride::new(1);
        let mut player = AnimationPlayer::default();
        let mut transitions = AnimationTransitions::new();
        let tick = Duration::from_millis(50);
        stride.advance(Vec2::Y * 0.075, Vec2::Y, tick, 1.0);
        clips.apply(stride, &mut player, &mut transitions);
        stride.advance(Vec2::Y * 0.2, Vec2::Y, tick, 1.0);
        clips.apply(stride, &mut player, &mut transitions);
        for (node, duration) in [(walk, 1.0), (run, 0.67)] {
            let clip = player.animation(node).unwrap();
            near(clip.seek_time(), stride.phase() * duration);
            near(clip.speed(), 0.0);
        }

        let mut app = App::new();
        app.insert_resource(Time::<()>::default()).add_systems(
            Update,
            (advance_transitions, expire_completed_transitions).chain(),
        );
        let first = app.world_mut().spawn((player, transitions)).id();
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(90));
        app.world_mut().run_schedule(Update);
        let player = app.world().get::<AnimationPlayer>(first).unwrap();
        near(player.animation(walk).unwrap().weight(), 0.5);
        near(player.animation(run).unwrap().weight(), 0.5);

        stop_for_physical_pose(app.world_mut(), first);
        assert!(app.world().get::<AnimationTransitions>(first).is_none());
        assert_eq!(
            app.world()
                .get::<AnimationPlayer>(first)
                .unwrap()
                .playing_animations()
                .count(),
            0
        );

        let mut replacement = AnimationPlayer::default();
        let mut transitions = AnimationTransitions::new();
        clips.apply(stride, &mut replacement, &mut transitions);
        assert_eq!(transitions.get_main_animation(), Some(run));
        assert!(replacement.animation(walk).is_none());
        near(
            replacement.animation(run).unwrap().seek_time(),
            stride.phase() * 0.67,
        );
        stride.advance(Vec2::ZERO, Vec2::Y, tick, 1.0);
        clips.apply(stride, &mut replacement, &mut transitions);
        assert_eq!(transitions.get_main_animation(), Some(idle));
        near(replacement.animation(idle).unwrap().speed(), 1.0);
    }

    #[test]
    fn soldiers_motion_strips_only_root_translation() {
        let root = AnimationTargetId::from_name(&Name::new("Stalker"));
        let hips =
            AnimationTargetId::from_names([&Name::new("Stalker"), &Name::new("hips")].into_iter());
        let mut clip = AnimationClip::default();
        for node in [root, hips] {
            clip.add_curve_to_target(
                node,
                AnimatableCurve::new(
                    animated_field!(Transform::translation),
                    AnimatableKeyframeCurve::new([(0.0, Vec3::ZERO), (1.0, Vec3::Y)]).unwrap(),
                ),
            );
        }
        clip.add_curve_to_target(
            root,
            AnimatableCurve::new(
                animated_field!(Transform::rotation),
                AnimatableKeyframeCurve::new([(0.0, Quat::IDENTITY), (1.0, Quat::IDENTITY)])
                    .unwrap(),
            ),
        );

        strip_root_translation(&mut clip, root);
        assert_eq!(
            clip.sample_clamped(animated_field!(Transform::translation), root, 1.0),
            None
        );
        assert_eq!(
            clip.sample_clamped(animated_field!(Transform::translation), hips, 1.0),
            Some(Vec3::Y)
        );
        assert_eq!(
            clip.sample_clamped(animated_field!(Transform::rotation), root, 1.0),
            Some(Quat::IDENTITY)
        );
    }

    #[test]
    fn soldiers_motion_aim_and_tracer_recoil_leave_legs_to_the_gait() {
        let direction = Vec3::new(1.0, 0.0, 1.0);
        let aim = aim_pose(direction, None);
        let shot = aim_pose(direction, Some(0.0));
        let half = aim_pose(direction, Some(0.5));
        assert!((aim.role(BoneRole::Head) * Vec3::Z).x > 0.0);
        assert!(
            (shot.role(BoneRole::UpperArmL) * Vec3::Z).y
                > (half.role(BoneRole::UpperArmL) * Vec3::Z).y
        );
        assert!((half.role(BoneRole::UpperArmL) * Vec3::Z).y > 0.0);
        assert_eq!(aim_pose(direction, Some(1.0)), aim);
        for role in [
            BoneRole::Hips,
            BoneRole::ThighL,
            BoneRole::ShinL,
            BoneRole::FootL,
        ] {
            assert_eq!(shot.role(role), Quat::IDENTITY);
            assert_eq!(shot.role(role.mirror()), Quat::IDENTITY);
        }
    }
}
