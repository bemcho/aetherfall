//! Weight transfer while the walk still owns the player's feet. The vertical
//! spring measures travel in metres. The lean follows the velocity lost in
//! each direction. Neither can move the walker's collision body.
use super::{Balance, RULES, Skin, Stone, WalkRules};
use bevy::prelude::*;

/// A boot reaches this far down for lower stone; past it, it is over a drop.
const LOWER_BOOT_M: f32 = 0.20;
/// How fast the hips go down to such a boot, and come back.
pub(super) const SINK_M_S: f32 = 0.3;

impl Balance {
    pub(super) fn unload(&mut self) {
        self.brake = None;
        self.lower_m = 0.;
        self.lowering_m_s = 0.;
        self.lean = Vec2::ZERO;
        self.lean_rate = Vec2::ZERO;
    }

    /// Exact critically damped response over a display frame. An impulse changes
    /// the velocity first. Its displacement peaks later, then settles without a bounce.
    pub(super) fn absorb(&mut self, lost: Vec2, impact: f32, mass: f32, dt: f32) {
        let frequency = (RULES.leg_spring_n_m / mass).sqrt();
        let decay = (-frequency * dt).exp();
        self.lowering_m_s += impact + lost.length() * RULES.brake_share;
        let rate = self.lowering_m_s + frequency * self.lower_m;
        self.lower_m = ((self.lower_m + rate * dt) * decay).clamp(0., RULES.max_squat_m);
        self.lowering_m_s = (self.lowering_m_s - frequency * rate * dt) * decay;
        if self.lower_m >= RULES.max_squat_m {
            self.lowering_m_s = self.lowering_m_s.min(0.);
        }
        self.lean_rate += lost * 1.65;
        let rate = self.lean_rate + frequency * self.lean;
        self.lean = ((self.lean + rate * dt) * decay).clamp_length_max(0.30);
        self.lean_rate = (self.lean_rate - frequency * rate * dt) * decay;
    }
}

/// Sweep forward in the figure's frame. Return only the part of the
/// reach beyond contact, in real metres, even on a rotated city tile.
#[cfg(test)]
pub(super) static TRACE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
#[cfg(test)]
fn traced() -> bool {
    TRACE.load(std::sync::atomic::Ordering::Relaxed)
}

fn wall_overlap(stone: &Stone, actor: Transform, point: Vec3, radius: f32) -> f32 {
    if point.z <= 0. {
        return 0.;
    }
    let from = actor.transform_point(point.with_z(0.));
    let to = actor.transform_point(point);
    let way = stone.ball_way(from, to, radius * actor.scale.x);
    point.z * (1. - way)
}

impl Skin {
    /// A joint in the actor's frame. All motion targets and IK are expressed
    /// here, before city scale, facing or the camera have been applied.
    pub(super) fn joint(&self, local: &[Transform], i: usize) -> Transform {
        let mut frame = local[i];
        let mut parent = self.parents[i];
        while let Some(p) = parent {
            frame = local[p] * frame;
            parent = self.parents[p];
        }
        frame.translation *= self.scale;
        frame
    }

    /// Preserve the angle of the sole or palm while its two supporting links
    /// adjust to the target. Use the template's joint turns in the limb's own
    /// bind frames so no translation or bone length needs to be edited.
    pub(super) fn plant(
        &self,
        local: &mut [Transform],
        chain: [usize; 3],
        target: Vec3,
        pole: Vec3,
        aim: Quat,
    ) {
        let [a, b, c] = chain;
        let [upper, lower, end] = chain.map(|i| self.joint(local, i));
        // Solve in a straight reference chain, so the anatomical bend
        // direction wins even when the bind knee is a centimetre off-axis.
        // Preserving that lateral offset as the bend plane folds the two
        // knees across each other on a straight-legged landing.
        let thigh = lower.translation - upper.translation;
        let shin = end.translation - lower.translation;
        let (a_len, b_len) = (thigh.length(), shin.length());
        let Some((swing, bend)) = gt_anim::solve_two_link(
            Vec3::ZERO,
            Vec3::NEG_Y * a_len,
            Vec3::NEG_Y * (a_len + b_len),
            target - upper.translation,
            pole,
        ) else {
            return;
        };
        let high = swing * Vec3::NEG_Y;
        let first = Quat::from_rotation_arc(thigh / a_len, high);
        let second = Quat::from_rotation_arc(first * (shin / b_len), bend * high);
        let turns = (first, second);
        let [first, second] = gt_anim::turn_joints(
            [upper.rotation, lower.rotation],
            [local[a].rotation, local[b].rotation],
            turns,
        );
        local[c].rotation = gt_anim::aim_end(turns, end.rotation, local[c].rotation, aim);
        local[a].rotation = first;
        local[b].rotation = second;
    }

    /// A rail or rock can project well beyond the face where the hands
    /// closed. Probe each toe at its actual height and pitch, keeping the
    /// existing knee bend and sole orientation as the ankle moves back.
    pub(super) fn brace_toes(&self, pose: &mut [Transform], actor: Transform, stone: &Stone) {
        for leg in self.layout().legs {
            let ankle = self.joint(pose, leg[2]);
            let bind = self.joint(&self.bind, leg[2]);
            let turn = ankle.rotation * bind.rotation.inverse();
            let toe = if self.roadside { 0.201 } else { 0.189 };
            let mut back = 0_f32;
            for x in [-0.035, 0.045] {
                let centre = Vec3::new(
                    x * bind.translation.x.signum(),
                    // A pitched boot must not feel the floor it stands on.
                    0.066 - bind.translation.y,
                    toe - 0.04,
                );
                let at = ankle.translation + turn * centre;
                back = back.max(wall_overlap(stone, actor, at, 0.052));
                #[cfg(test)]
                if traced() {
                    println!(
                        "  brace leg {} ankle {:.3} ball {at:.3} overlap {:.3}",
                        leg[2],
                        ankle.translation,
                        wall_overlap(stone, actor, at, 0.052)
                    );
                }
            }
            if back > 0. {
                let pole = self.knee_pole(pose, leg);
                let goal = ankle.translation - Vec3::Z * back;
                self.plant(pose, leg, goal, pole, ankle.rotation);
            }
        }
    }

    /// Once the palms release, leave room for the head and gloves while
    /// straightening up. The spine can rock back without shifting the feet.
    pub(super) fn clear_panel(&self, pose: &mut [Transform], actor: Transform, stone: &Stone) {
        let rig = self.layout();
        let head = self.joint(pose, rig.head).translation;
        let back = wall_overlap(stone, actor, head + Vec3::Y * 0.10, 0.22);
        if back > 0. {
            let spine = self.joint(pose, 1);
            let above = head.y - spine.translation.y;
            let turn = Quat::from_rotation_x(-back.atan2(above.max(0.1)));
            self.face(pose, 1, turn * spine.rotation);
        }
        for arm in rig.arms {
            let wrist = self.joint(pose, arm[2]);
            let back = wall_overlap(stone, actor, wrist.translation, 0.17);
            if back > 0. {
                let goal = wrist.translation - Vec3::Z * back;
                let elbow = self.joint(pose, arm[1]).translation;
                let shoulder = self.joint(pose, arm[0]).translation;
                self.plant(pose, arm, goal, elbow - shoulder, wrist.rotation);
            }
        }
    }

    /// A jump from touching distance can swing a bent knee through
    /// the wall before the fingers reach it. A projecting cap can catch
    /// the wider part of the thigh while the knee passes underneath.
    /// The hand targets, pelvis and collision body stay where they are.
    pub(super) fn tuck_at_wall(&self, pose: &mut [Transform], actor: Transform, stone: &Stone) {
        for [thigh, shin, _] in self.layout().legs {
            let hip = self.joint(pose, thigh);
            let knee = self.joint(pose, shin).translation;
            let leg = knee - hip.translation;
            if knee.z <= 0. || leg.z <= 0. || leg.y >= 0. {
                continue;
            }
            let current = leg.z.atan2(-leg.y);
            let tuck = |point: Vec3, radius_m: f32| {
                if point.z <= 0. {
                    return 0.;
                }
                let from = actor.transform_point(point.with_z(0.));
                let to = actor.transform_point(point);
                let way = stone.ball_way(from, to, radius_m * actor.scale.x);
                if way >= 1. {
                    return 0.;
                }
                let link = point - hip.translation;
                let forward = (point.z * way - hip.translation.z).clamp(0., link.z);
                current - (forward / link.yz().length()).asin()
            };
            // Both probes are on the same rigid link. Use the larger
            // required angle once, so the two corrections cannot add up.
            let lower_thigh = hip.translation.lerp(knee, 0.8);
            let angle = tuck(knee, 0.085).max(tuck(lower_thigh, 0.125));
            if angle > 0. {
                self.face(pose, thigh, Quat::from_rotation_x(angle) * hip.rotation);
            }
        }
    }

    /// Keep a planted knee in its current bend plane while its foot
    /// is moved clear of a surface. A straight leg has no reliable pole.
    pub(super) fn knee_pole(&self, local: &[Transform], leg: [usize; 3]) -> Vec3 {
        let [hip, knee, ankle] = leg.map(|i| self.joint(local, i).translation);
        let axis = (ankle - hip).normalize_or_zero();
        let bend = knee - hip;
        bend - axis * bend.dot(axis)
    }

    /// A climb can end with one boot over lower stone. How far the hips must
    /// go down, in real metres, for that boot to reach it.
    pub(super) fn drop_to_the_lower_boot(
        &self,
        local: &[Transform],
        stone: &Stone,
        rules: &WalkRules,
        actor: Transform,
    ) -> f32 {
        let drop_under = |leg: [usize; 3]| -> Option<f32> {
            let ankle = actor.transform_point(self.joint(local, leg[2]).translation);
            let under = ankle.with_y(actor.translation.y);
            let limits = rules.limits();
            let (floor, _) = stone.floor(under, limits.up_m, limits.down_m)?;
            let drop = rules.scale.real(actor.translation.y - floor);
            (drop > 0.02 && drop <= LOWER_BOOT_M).then_some(drop)
        };
        let legs = self.layout().legs;
        legs.into_iter()
            .filter_map(drop_under)
            .reduce(f32::max)
            .unwrap_or_default()
    }

    /// Lowers the hips by real metres; seating the boots then bends the legs.
    pub(super) fn lower_the_hips(&self, local: &mut [Transform], by_m: f32) {
        local[0].translation.y -= by_m / self.scale;
    }

    /// Correct the *blended* feet before physics reads them. Two clips
    /// that individually plant can still rotate a toe through the pavement
    /// between them. Measure in actor metres, then probe the actual tread.
    pub(super) fn seat_boots(
        &self,
        local: &mut [Transform],
        stone: &Stone,
        rules: &WalkRules,
        actor: Transform,
    ) {
        self.seat_probing(&[0.], local, stone, rules, actor, None);
    }

    /// A jump or climb can cross a stair sideways. A tread under just
    /// one edge of a boot still carries it. At takeoff, only a tread
    /// above the launch floor can change the airborne pose.
    pub(super) fn seat_whole_soles(
        &self,
        local: &mut [Transform],
        stone: &Stone,
        rules: &WalkRules,
        actor: Transform,
        takeoff_y: Option<f32>,
    ) {
        // How far each rig's sole reaches from the ankle, inward and outward,
        // in actor metres, measured in its bind pose.
        let (inward, outward) = if self.roadside {
            (0.065, 0.112)
        } else {
            (0.061, 0.079)
        };
        self.seat_probing(
            &[-inward, 0., outward],
            local,
            stone,
            rules,
            actor,
            takeoff_y,
        );
    }

    /// Raises each boot clear of the floor under its probes. `across` are how
    /// far from the ankle they look, outward being positive.
    fn seat_probing(
        &self,
        across: &[f32],
        local: &mut [Transform],
        stone: &Stone,
        rules: &WalkRules,
        actor: Transform,
        takeoff_y: Option<f32>,
    ) {
        let limits = rules.limits();
        let base_y = takeoff_y.unwrap_or(actor.translation.y);
        // Heel, ball and toe in the bind pose, measured from the ankle.
        // Each height is the clearance above the sole in that skin.
        let samples = if self.roadside {
            [(-0.09, 0.005), (0.115, 0.), (0.201, 0.016)]
        } else {
            [(-0.065, 0.005), (0.112, 0.004), (0.189, 0.012)]
        };
        for leg in self.layout().legs {
            let foot = leg[2];
            let rest = self.joint(&self.bind, foot);
            let ankle = self.joint(local, foot);
            let delta = ankle.rotation * rest.rotation.inverse();
            let outward = rest.translation.x.signum();
            let mut raise = 0_f32;
            let points = samples
                .iter()
                .flat_map(|&sample| across.iter().map(move |&aside| (sample, aside)));
            for ((along, above), aside) in points {
                let offset = Vec3::new(outward * aside, above - rest.translation.y, along);
                let at = actor.transform_point(ankle.translation + delta * offset);
                let probe = at.with_y(base_y);
                if let Some((floor, normal)) = stone.floor(probe, limits.up_m, limits.down_m)
                    && normal.y >= limits.steepest_rad.cos()
                    && takeoff_y.is_none_or(|y| floor > y + rules.scale.metres(0.002))
                {
                    raise = raise.max(rules.scale.real(floor - at.y));
                }
            }
            #[cfg(test)]
            if traced() {
                println!(
                    "  seat leg {foot} ankle {:.3} raise {raise:.3}",
                    ankle.translation
                );
            }
            if raise <= 0.002 {
                continue;
            }
            let held = ankle.translation + Vec3::Y * raise.min(rules.scale.real(limits.up_m));
            let pole = self.knee_pole(local, leg);
            let forward = if pole.z > 0.015 { pole } else { Vec3::Z };
            self.plant(local, leg, held, forward, ankle.rotation);
            #[cfg(test)]
            if traced() {
                println!("  seated ankle {:.3}", self.joint(local, foot).translation);
            }
        }
    }

    /// Keep a planted foot in the tread's frame, with its own heel height.
    /// The trailing knee bends after the leading heel has accepted the load.
    pub(in super::super) fn on_tread(
        &self,
        pose: &mut [Transform],
        steps: [Vec3; 2],
        weight: f32,
        height: f32,
    ) {
        let bend = (0.10 * height).min(0.08) * weight;
        self.loading(
            pose,
            Balance {
                lower_m: bend,
                lean: Vec2::ZERO,
                ..default()
            },
            0.,
        );
        for (leg, target) in self.layout().legs.into_iter().zip(steps) {
            let foot = leg[2];
            let rest = self.joint(&self.bind, foot);
            let current = self.joint(pose, foot);
            let goal = target + Vec3::Y * rest.translation.y;
            self.plant(
                pose,
                leg,
                current.translation.lerp(goal, weight),
                Vec3::Z,
                current.rotation.slerp(rest.rotation, weight),
            );
        }
    }

    pub(super) fn loading(&self, pose: &mut [Transform], balance: Balance, yaw: f32) {
        let lean = Vec2::from_angle(yaw + std::f32::consts::PI).rotate(balance.lean);
        let lower = balance.lower_m;
        if lower < 0.0001 && lean.length_squared() < 1e-8 {
            return;
        }
        let rig = self.layout();
        let shift = Vec3::new(0.10 * lean.x, -lower, 0.12 * lean.y - 0.42 * lower);
        let soles = rig.legs.map(|leg| self.joint(pose, leg[2]));
        let parent = self.parents[0].map_or(Quat::IDENTITY, |p| self.orientation(pose, p));
        pose[0].translation += parent.inverse() * shift / self.scale;
        for (leg, ankle) in rig.legs.into_iter().zip(soles) {
            self.plant(pose, leg, ankle.translation, Vec3::Z, ankle.rotation);
        }
        // Split the forward load through the back. Let the head counter the
        // motion and the shoulders and elbows swing a little past the stop.
        let turn = Quat::from_rotation_x(lean.y + lower * 1.65) * Quat::from_rotation_z(-lean.x);
        let mut share = |index: usize, weight: f32| {
            let part = Quat::IDENTITY.slerp(turn, weight);
            pose[index].rotation = (part * pose[index].rotation).normalize();
        };
        if let Some(chest) = rig.chest {
            share(1, 0.62);
            share(chest, 0.38);
        } else {
            share(1, 1.);
        }
        if let Some(neck) = rig.neck {
            share(neck, -0.25);
        }
        share(rig.head, if rig.neck.is_some() { -0.48 } else { -0.73 });
        for [arm, forearm, hand] in rig.arms {
            let swing = lower * 1.4 + lean.y * 0.52;
            let turn = Quat::from_rotation_x(-swing) * Quat::from_rotation_z(lean.x * 0.36);
            let above = self.parents[arm].expect("attached shoulder");
            let parent = self.orientation(pose, above);
            pose[arm].rotation =
                (parent.inverse() * turn * parent * pose[arm].rotation).normalize();
            pose[forearm].rotation *= Quat::from_rotation_x(-swing * 0.55);
            pose[hand].rotation *= Quat::from_rotation_x(swing * 0.28);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn more_weight_travels_farther_on_the_same_legs_and_time_does_not_depend_on_frame_rate() {
        let peak = |kg, hz| {
            let mut b = Balance::default();
            let mut travel = 0_f32;
            for step in 0..hz {
                b.absorb(
                    Vec2::ZERO,
                    if step == 0 { 4. } else { 0. },
                    kg,
                    1. / hz as f32,
                );
                travel = travel.max(b.lower_m);
            }
            assert!(b.lower_m < 0.001);
            travel
        };
        let light = peak(60., 120);
        let heavy = peak(90., 120);
        assert!(heavy > light * 1.18 && heavy < light * 1.25);
        for hz in [20, 60, 144] {
            assert!((peak(75., hz) - peak(75., 120)).abs() < 0.005);
        }
    }
}
