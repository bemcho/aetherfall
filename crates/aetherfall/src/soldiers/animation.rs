//! Distance-driven locomotion and upper-body timing for living Shells.
//!
//! Locomotion adapted from Roadside Picnic Overwatch, copyright (c) 2026
//! Emil Tomov, under the MIT license. See the repository LICENSE.

use std::time::Duration;

use af_sim::SectionId;
use bevy::{
    animation::{AnimationTargetId, animated_field},
    prelude::*,
};
use gt_anim::{
    BoneRole, FootCycle, RolePose, Stance, StrideRules, advance_phase, aim_end, contact_weight,
    solve_leg, swing_lift, turn_joints,
};

use crate::soldier_formation::SlotPose;

const GAIT_BLEND: Duration = Duration::from_millis(180);
const WALK_CYCLE_M: f32 = 1.5;
const RUN_CYCLE_M: f32 = 2.7;
const RUN_ENTER_MPS: f32 = 2.3;
const RUN_EXIT_MPS: f32 = 2.1;
// Deck samples reconstructed from f32 world coordinates can differ at rest.
const DECK_TRAVEL_TOLERANCE_M: f32 = 0.0005;
// Roadside's per-sample correction bound, in metres.
const MAX_FOOT_CORRECTION_M: f32 = 0.18;
const WALK_STANCE: Stance = Stance {
    start: 0.25,
    end: 0.75,
};
const RUN_STANCE: Stance = Stance {
    start: 0.35,
    end: 0.65,
};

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

/// Freshly sampled thigh, shin and foot poses before any correction. The
/// composed transforms and the bind-pose ankle height are in slot metres.
#[derive(Clone, Copy)]
struct LegPose {
    in_slot: [Transform; 3],
    local_rotations: [Quat; 3],
    sole_height_m: f32,
}

impl LegPose {
    fn sole_offset(self) -> Vec3 {
        self.in_slot[2].rotation * (Vec3::NEG_Y * self.sole_height_m)
    }

    fn sole(self) -> Vec3 {
        self.in_slot[2].translation + self.sole_offset()
    }

    /// Return the three new joint-local rotations. Keep the animated foot
    /// orientation in slot space so the sole offset survives the leg turns.
    fn solve_sole(self, target: Vec3) -> Option<[Quat; 3]> {
        let [thigh, shin, foot] = self.in_slot;
        let [thigh_local, shin_local, foot_local] = self.local_rotations;
        let turns = solve_leg(
            thigh.translation,
            shin.translation,
            foot.translation,
            target - self.sole_offset(),
            Vec3::Z,
            MAX_FOOT_CORRECTION_M,
        )?;
        let [thigh, shin] = turn_joints(
            [thigh.rotation, shin.rotation],
            [thigh_local, shin_local],
            turns,
        );
        let foot = aim_end(turns, foot.rotation, foot_local, foot.rotation);
        Some([thigh, shin, foot])
    }
}

/// One pair of contacts per logical slot, stored in the section's X/Z plane.
#[derive(Default)]
pub(crate) struct FootAnchors {
    support: Option<SectionId>,
    planted: [Option<Vec2>; 2],
}

impl FootAnchors {
    /// Call before sampling a teleported slot, even on the same section.
    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }

    /// Pose the left and right legs in the slot frame. A failed solve leaves
    /// that leg's fresh animation available to the caller.
    fn solve(
        &mut self,
        support: SectionId,
        deck_rotation: Quat,
        slot: &SlotPose,
        stride: ShellStride,
        legs: [LegPose; 2],
        lift_effort: f32,
    ) -> [Option<[Quat; 3]>; 2] {
        let targets = self.targets(
            support,
            deck_rotation,
            slot,
            stride,
            legs.map(LegPose::sole),
            lift_effort,
        );
        std::array::from_fn(|side| legs[side].solve_sole(targets[side]))
    }

    /// Take fresh animated soles in slot-local metres, left then right. Use the
    /// deck rotation from the frame that placed the slot. The returned targets
    /// are also slot-local, ready to be posed under the existing slot root.
    pub(crate) fn targets(
        &mut self,
        support: SectionId,
        deck_rotation: Quat,
        slot: &SlotPose,
        stride: ShellStride,
        animated: [Vec3; 2],
        lift_effort: f32,
    ) -> [Vec3; 2] {
        if self.support != Some(support) {
            self.reset();
            self.support = Some(support);
        }

        let cycle = match stride.gait() {
            ShellGait::Idle => FootCycle::Planted,
            ShellGait::Walk => FootCycle::Stride(WALK_STANCE),
            ShellGait::Run => FootCycle::Stride(RUN_STANCE),
        };
        let rules = StrideRules::default();
        // The slot already carries the section's translation and tilt. Only
        // its yaw relative to the deck and its local origin enter the contact.
        let slot_to_deck = deck_rotation.inverse() * slot.world.rotation;
        let deck_to_slot = slot_to_deck.inverse();
        std::array::from_fn(|side| {
            let sole = animated[side];
            let weight = contact_weight(cycle, stride.phase(), side, &rules);
            let lift = swing_lift(cycle, stride.phase(), side, lift_effort, &rules);
            let free = sole + Vec3::Y * lift;
            let contact = &mut self.planted[side];
            if weight <= 0.0 {
                *contact = None;
                return free;
            }

            let anchor = *contact.get_or_insert_with(|| slot.local + (slot_to_deck * sole).xz());
            let offset = anchor - slot.local;
            let planted = deck_to_slot * Vec3::new(offset.x, 0.0, offset.y);
            free.lerp(planted, weight)
        })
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
        let gait = stride.gait();
        let clip = match gait {
            ShellGait::Idle => self.idle,
            ShellGait::Walk => self.walk,
            ShellGait::Run => self.run,
        };
        if transitions.get_main_animation() != Some(clip.node) {
            let active = transitions.play(player, clip.node, GAIT_BLEND).repeat();
            if gait == ShellGait::Idle {
                active.set_seek_time(stride.phase() * clip.duration_s);
            }
        }

        // Walk and Run follow the stride phase even while fading out.
        // After its entry seek, Idle advances using Bevy's animation clock.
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
    use bevy::{
        animation::{
            advance_animations,
            transition::{advance_transitions, expire_completed_transitions},
        },
        app::TaskPoolPlugin,
    };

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

    fn stance_slot(deck: &Transform, centre: Vec2, facing: Vec2) -> (SupportPose, SlotPose) {
        let support = SupportPose::new(deck, Vec2::splat(4.0)).unwrap();
        let slot = support
            .place_slots(centre, centre, 0.5, facing)
            .unwrap()
            .slots[4];
        (support, slot)
    }

    const SOLES: [Vec3; 2] = [Vec3::new(-0.12, 0.0, 0.07), Vec3::new(0.12, 0.0, -0.07)];
    const FIXTURE_SOLE_HEIGHT_M: f32 = 0.08;

    #[derive(Clone, Copy)]
    struct LegFixture {
        pelvis: Transform,
        joints: [Transform; 3],
    }

    impl LegFixture {
        fn joint_poses(self) -> [Transform; 3] {
            let [thigh, shin, foot] = self.joints;
            let thigh = self.pelvis.mul_transform(thigh);
            let shin = thigh.mul_transform(shin);
            let foot = shin.mul_transform(foot);
            [thigh, shin, foot]
        }

        fn sample(self) -> LegPose {
            LegPose {
                in_slot: self.joint_poses(),
                local_rotations: self.joints.map(|joint| joint.rotation),
                sole_height_m: FIXTURE_SOLE_HEIGHT_M,
            }
        }

        fn posed(mut self, rotations: [Quat; 3]) -> Self {
            for (joint, rotation) in self.joints.iter_mut().zip(rotations) {
                assert!(rotation.is_finite() && rotation.is_normalized());
                joint.rotation = rotation;
            }
            self
        }

        fn sole_world(self, root: &Transform) -> Vec3 {
            let [_, _, foot] = self.joint_poses();
            root.mul_transform(foot)
                .transform_point(Vec3::NEG_Y * FIXTURE_SOLE_HEIGHT_M)
        }
    }

    /// Bent, human-size legs with staggered feet. Animate the pelvis, thigh,
    /// shin and boot so the fixture exercises local rotations and a sole offset.
    fn leg_fixtures(t: f32) -> [LegFixture; 2] {
        let pelvis = Transform::from_xyz(0.07 * t, 0.79 + 0.02 * t, 0.0)
            .with_rotation(Quat::from_rotation_y(0.1 * t));
        SOLES.map(|sole| LegFixture {
            pelvis,
            joints: [
                Transform::from_xyz(sole.x, 0.0, sole.z)
                    .with_rotation(Quat::from_rotation_x(0.14 * t)),
                Transform::from_xyz(0.0, -0.36, 0.18)
                    .with_rotation(Quat::from_rotation_x(-0.2 * t)),
                Transform::from_xyz(0.0, -0.35, -0.18)
                    .with_rotation(Quat::from_rotation_z(sole.x.signum() * 0.15 * t)),
            ],
        })
    }

    #[test]
    fn soldiers_motion_solved_soles_hold_walk_stance_on_the_moving_deck() {
        const DRIFT_LIMIT_M: f32 = 0.02;
        let start = Vec2::new(-0.4, 1.0);
        let (_, start_slot) = stance_slot(&moving_deck(0.0), start, Vec2::Y);
        let planted = SOLES.map(|sole| start_slot.local + sole.xz());
        let mut worst_drift: [f32; 2] = [0.0; 2];
        let mut worst_animated_drift: [f32; 2] = [0.0; 2];

        // Run each foot through the full-weight part of its walk stance.
        for (side, phase_offset) in [0.0, 0.5].into_iter().enumerate() {
            let mut anchors = FootAnchors::default();
            for frame in 0..=60 {
                let t = frame as f32 / 60.0;
                let deck = moving_deck(t);
                let centre = start + Vec2::Y * (0.06 * t);
                let (support, slot) = stance_slot(&deck, centre, Vec2::new(0.4 * t, 1.0));
                let stride = ShellStride {
                    gait: ShellGait::Walk,
                    phase: (0.30 + 0.40 * t + phase_offset).rem_euclid(1.0),
                };
                let legs = leg_fixtures(t);
                let rotations = anchors.solve(
                    SectionId(3),
                    deck.rotation,
                    &slot,
                    stride,
                    legs.map(LegFixture::sample),
                    1.0,
                );
                let solved = legs[side].posed(rotations[side].expect("reachable stance"));
                let actual = solved.sole_world(&slot.world);
                assert!(actual.is_finite(), "side {side}, frame {frame}");
                // This point comes straight from the original support anchor.
                // A second application of the deck transform would miss it.
                let expected = support.world_point(planted[side]);
                worst_drift[side] = worst_drift[side].max(actual.distance(expected));
                let animated = legs[side].sole_world(&slot.world);
                worst_animated_drift[side] =
                    worst_animated_drift[side].max(animated.distance(expected));
            }
        }

        eprintln!("worst stance drift in metres [left, right]: {worst_drift:?}");
        for (side, drift) in worst_drift.into_iter().enumerate() {
            assert!(worst_animated_drift[side] > DRIFT_LIMIT_M, "side {side}");
            assert!(drift <= DRIFT_LIMIT_M, "side {side} drifted {drift} m");
        }
    }

    #[test]
    fn soldiers_motion_unreachable_soles_respect_correction_and_chain_limits() {
        for leg in leg_fixtures(0.0) {
            let [thigh, shin, foot] = leg.joint_poses();
            let upper_length = thigh.translation.distance(shin.translation);
            let lower_length = shin.translation.distance(foot.translation);
            let chain_length = upper_length + lower_length;
            let extension_left = chain_length - thigh.translation.distance(foot.translation);
            let sole = leg.sole_world(&Transform::IDENTITY);

            // Sideways motion can use the whole correction budget. Downwards
            // motion reaches the leg's extension limit first.
            for (direction, advance) in [
                (Vec3::X, MAX_FOOT_CORRECTION_M),
                (Vec3::NEG_Y, extension_left),
            ] {
                let target = sole + direction * 4.0;
                let rotations = leg.sample().solve_sole(target).expect("bounded solve");
                let solved = leg.posed(rotations);
                let actual = solved.sole_world(&Transform::IDENTITY);
                assert!(actual.is_finite());
                near_mm((actual - sole).dot(direction), advance);
                assert!(actual.distance(sole) <= MAX_FOOT_CORRECTION_M + 0.001);
                assert!(actual.distance(target) < sole.distance(target));

                let [thigh, shin, foot] = solved.joint_poses();
                near_mm(thigh.translation.distance(shin.translation), upper_length);
                near_mm(shin.translation.distance(foot.translation), lower_length);
                assert!(thigh.translation.distance(foot.translation) < chain_length);
            }
        }
    }

    #[test]
    fn soldiers_motion_planted_soles_follow_the_moving_deck_once() {
        let centre = Vec2::new(-0.4, 1.0);
        let stride = ShellStride::new(4);
        let mut anchors = FootAnchors::default();
        let start = moving_deck(0.0);
        let (_, slot) = stance_slot(&start, centre, Vec2::Y);
        let planted = SOLES.map(|sole| slot.local + sole.xz());
        let first = anchors.targets(SectionId(3), start.rotation, &slot, stride, SOLES, 1.0);
        let first_world = first.map(|sole| slot.world.transform_point(sole));

        let mut worst_drift: f32 = 0.0;
        for frame in 0..=60 {
            let t = frame as f32 / 60.0;
            let deck = moving_deck(t);
            let (support, slot) = stance_slot(&deck, centre, Vec2::new(t, 1.0));
            // The slot stays put on the section while its turn and the clip
            // both move the uncorrected soles.
            let animated = SOLES.map(|sole| sole + Vec3::new(0.08, 0.03, -0.06));
            let targets =
                anchors.targets(SectionId(3), deck.rotation, &slot, stride, animated, 1.0);
            for (target, local) in targets.into_iter().zip(planted) {
                let world = slot.world.transform_point(target);
                worst_drift = worst_drift.max(world.distance(support.world_point(local)));
            }
            if frame == 60 {
                let last_world = slot.world.transform_point(targets[0]);
                assert!(last_world.y < first_world[0].y - 7.0);
                assert!(last_world.xz().distance(first_world[0].xz()) > 1.0);
            }
        }
        assert!(worst_drift <= 0.02, "worst planted drift: {worst_drift} m");
    }

    #[test]
    fn soldiers_motion_contact_fades_into_bounded_swing_lift_and_replants() {
        let deck = moving_deck(1.0);
        let (_, slot) = stance_slot(&deck, Vec2::ZERO, Vec2::Y);
        let animated = SOLES.map(|sole| sole + Vec3::X * 0.16);
        let rules = StrideRules::default();
        for (gait, stance) in [(ShellGait::Walk, WALK_STANCE), (ShellGait::Run, RUN_STANCE)] {
            let mut anchors = FootAnchors::default();
            let mut sample = |phase, soles| {
                anchors.targets(
                    SectionId(3),
                    deck.rotation,
                    &slot,
                    ShellStride { gait, phase },
                    soles,
                    1.0,
                )
            };
            let mut previous = sample(0.5, SOLES)[0];
            assert!(previous.abs_diff_eq(SOLES[0], 1e-3));
            for frame in 0..=24 {
                let phase = stance.end - rules.fade + 2.0 * rules.fade * frame as f32 / 24.0;
                let target = sample(phase, animated)[0];
                assert!(target.x >= previous.x - 1e-5 && target.x <= animated[0].x + 1e-5);
                assert!(
                    target.distance(previous) <= 0.012,
                    "swing release jumped at {phase}"
                );
                assert!((-1e-5..=rules.lift).contains(&target.y));
                previous = target;
            }
            near_mm(previous.x, animated[0].x);
            let swing = sample(0.0, animated)[0];
            near(swing.x, animated[0].x);
            assert!(swing.y > 0.0 && swing.y <= rules.lift);
            near(
                swing.y,
                swing_lift(FootCycle::Stride(stance), 0.0, 0, 1.0, &rules),
            );

            let landing_start = stance.start - rules.fade * 0.5;
            let mut previous = sample(landing_start, animated)[0];
            near_mm(previous.x, animated[0].x);
            for frame in 1..=18 {
                let fraction = frame as f32 / 18.0;
                let phase = landing_start + rules.fade * 1.5 * fraction;
                let moving = animated.map(|sole| sole + Vec3::X * (0.04 * fraction));
                let target = sample(phase, moving)[0];
                assert!(target.x >= animated[0].x - 1e-5 && target.x <= moving[0].x + 1e-5);
                assert!(
                    target.distance(previous) <= 0.012,
                    "landing jumped at {phase}"
                );
                previous = target;
            }
            near_mm(previous.x, animated[0].x);
            let planted = sample(0.5, SOLES)[0];
            near_mm(planted.x, animated[0].x);
            near_mm(planted.y, 0.0);
        }
    }

    #[test]
    fn soldiers_motion_feet_keep_independent_contacts() {
        let deck = moving_deck(0.5);
        let (_, slot) = stance_slot(&deck, Vec2::ZERO, Vec2::X);
        let mut anchors = FootAnchors::default();
        let mut sample = |phase, soles| {
            let stride = ShellStride {
                gait: ShellGait::Walk,
                phase,
            };
            anchors.targets(SectionId(3), deck.rotation, &slot, stride, soles, 1.0)
        };
        let changed = [SOLES[0] + Vec3::X * 0.09, SOLES[1] + Vec3::X * 0.15];
        sample(0.5, SOLES);
        let [left, right] = sample(0.5, changed);
        assert!(left.abs_diff_eq(SOLES[0], 1e-3));
        near_mm(right.x, changed[1].x);
        assert!(right.y > 0.0);

        sample(0.0, changed);
        let [left, right] = sample(0.0, SOLES);
        near_mm(left.x, SOLES[0].x);
        assert!(left.y > 0.0);
        assert!(right.abs_diff_eq(changed[1], 1e-3));
    }

    #[test]
    fn soldiers_motion_replants_after_support_change_and_same_support_teleport() {
        let deck = moving_deck(1.0);
        let stride = ShellStride::new(4);
        let mut anchors = FootAnchors::default();
        let first = SectionId(3);
        let second = SectionId(4);
        let (_, start) = stance_slot(&deck, Vec2::ZERO, Vec2::Y);
        anchors.targets(first, deck.rotation, &start, stride, SOLES, 0.0);

        let (_, switched) = stance_slot(&deck, Vec2::X, Vec2::Y);
        let after_switch = anchors.targets(second, deck.rotation, &switched, stride, SOLES, 0.0);
        let (_, teleported) = stance_slot(&deck, Vec2::NEG_X, Vec2::Y);
        anchors.reset();
        let after_teleport =
            anchors.targets(second, deck.rotation, &teleported, stride, SOLES, 0.0);
        let changed = SOLES.map(|sole| sole + Vec3::Z * 0.1);
        let after_replant =
            anchors.targets(second, deck.rotation, &teleported, stride, changed, 0.0);

        for targets in [after_switch, after_teleport, after_replant] {
            for (actual, expected) in targets.into_iter().zip(SOLES) {
                assert!(actual.abs_diff_eq(expected, 1e-3), "{actual} != {expected}");
            }
        }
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

    fn gait_graph(idle_duration_s: f32) -> (ShellClips, AnimationGraph, Assets<AnimationClip>) {
        let mut clips = Assets::<AnimationClip>::default();
        let (graph, nodes) =
            AnimationGraph::from_clips([idle_duration_s, 1.0, 0.67].map(|duration| {
                let mut clip = AnimationClip::default();
                clip.set_duration(duration);
                clips.add(clip)
            }));
        let [idle, walk, run]: [AnimationNodeIndex; 3] = nodes.try_into().unwrap();
        let shell_clips = ShellClips::new(&graph, &clips, idle, walk, run).unwrap();
        (shell_clips, graph, clips)
    }

    #[test]
    fn soldiers_motion_fresh_players_start_at_five_distinct_idle_offsets() {
        let (clips, _, _) = gait_graph(2.0);
        let idle = clips.idle.node;
        for (slot, expected_time) in [0.0, 0.4, 0.8, 1.2, 1.6].into_iter().enumerate() {
            let mut player = AnimationPlayer::default();
            let mut transitions = AnimationTransitions::new();
            clips.apply(ShellStride::new(slot), &mut player, &mut transitions);

            assert_eq!(transitions.get_main_animation(), Some(idle));
            assert_eq!(player.playing_animations().count(), 1);
            near(player.animation(idle).unwrap().seek_time(), expected_time);
        }
    }

    #[test]
    fn soldiers_motion_idle_keeps_playing_and_loops_across_updates() {
        let (clips, graph, assets) = gait_graph(2.0);
        let idle = clips.idle.node;
        let stride = ShellStride::new(4);
        let mut graphs = Assets::<AnimationGraph>::default();
        let graph = graphs.add(graph);
        let mut app = App::new();
        app.add_plugins(TaskPoolPlugin::default())
            .insert_resource(Time::<()>::default())
            .insert_resource(assets)
            .insert_resource(graphs)
            .add_systems(
                Update,
                (
                    move |mut players: Query<(&mut AnimationPlayer, &mut AnimationTransitions)>| {
                        let (mut player, mut transitions) = players.single_mut().unwrap();
                        clips.apply(stride, &mut player, &mut transitions);
                    },
                    advance_animations,
                )
                    .chain(),
            );
        let entity = app
            .world_mut()
            .spawn((
                AnimationPlayer::default(),
                AnimationTransitions::new(),
                AnimationGraphHandle(graph),
            ))
            .id();

        for (paused, expected_time) in [(false, 1.85), (true, 1.85), (false, 0.1), (false, 0.35)] {
            let world = app.world_mut();
            {
                let mut player = world.get_mut::<AnimationPlayer>(entity).unwrap();
                if paused {
                    player.pause_all();
                } else {
                    player.resume_all();
                }
            }
            world
                .resource_mut::<Time>()
                .advance_by(Duration::from_millis(250));
            world.run_schedule(Update);
            let player = world.get::<AnimationPlayer>(entity).unwrap();
            near(player.animation(idle).unwrap().seek_time(), expected_time);
        }
    }

    #[test]
    fn soldiers_motion_returning_to_idle_seeds_from_the_held_stride_phase() {
        let (clips, _, _) = gait_graph(2.0);
        let idle = clips.idle.node;
        let tick = Duration::from_millis(50);
        for (gait, travel, outgoing) in [
            (ShellGait::Walk, 0.075, clips.walk),
            (ShellGait::Run, 0.2, clips.run),
        ] {
            let mut stride = ShellStride::new(2);
            let mut player = AnimationPlayer::default();
            let mut transitions = AnimationTransitions::new();
            clips.apply(stride, &mut player, &mut transitions);

            stride.advance(Vec2::Y * travel, Vec2::Y, tick, 1.0);
            assert_eq!(stride.gait(), gait);
            clips.apply(stride, &mut player, &mut transitions);
            assert_eq!(transitions.get_main_animation(), Some(outgoing.node));
            // Return to rest while the previous Idle is still fading out.
            assert!(player.animation(idle).is_some());

            stride.advance(Vec2::ZERO, Vec2::Y, tick, 1.0);
            clips.apply(stride, &mut player, &mut transitions);
            assert_eq!(transitions.get_main_animation(), Some(idle));
            near(
                player.animation(idle).unwrap().seek_time(),
                stride.phase() * 2.0,
            );
            near(player.animation(idle).unwrap().speed(), 1.0);
            let active = player.animation(outgoing.node).unwrap();
            near(active.speed(), 0.0);
            near(active.seek_time(), stride.phase() * outgoing.duration_s);
        }
    }

    #[test]
    fn soldiers_motion_replacement_idle_uses_the_retained_slot_phase() {
        let (original, _, _) = gait_graph(2.0);
        let (replacement, _, _) = gait_graph(3.0);
        let mut stride = ShellStride::new(3);
        let tick = Duration::from_millis(50);
        stride.advance(Vec2::Y * 0.075, Vec2::Y, tick, 1.0);
        stride.advance(Vec2::ZERO, Vec2::Y, tick, 1.0);

        let mut old_player = AnimationPlayer::default();
        let mut old_transitions = AnimationTransitions::new();
        original.apply(stride, &mut old_player, &mut old_transitions);
        let old_idle = old_player.animation_mut(original.idle.node).unwrap();
        near(old_idle.seek_time(), 1.3);
        old_idle.set_seek_time(1.7);

        let mut new_player = AnimationPlayer::default();
        let mut new_transitions = AnimationTransitions::new();
        replacement.apply(stride, &mut new_player, &mut new_transitions);
        let idle = replacement.idle.node;
        assert_eq!(new_transitions.get_main_animation(), Some(idle));
        assert_eq!(new_player.playing_animations().count(), 1);
        near(new_player.animation(idle).unwrap().seek_time(), 1.95);
        near(old_idle.seek_time(), 1.7);
    }

    #[test]
    fn soldiers_motion_samples_both_clips_during_blend_and_resumes_on_a_new_player() {
        let (clips, _, _) = gait_graph(2.0);
        let (idle, walk, run) = (clips.idle.node, clips.walk.node, clips.run.node);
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
