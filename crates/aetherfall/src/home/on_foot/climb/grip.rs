//! A real jump can reach a lip above the ordinary hand climb. Only a
//! supported pair of hands can arrest it. Walking off a drop never latches.
use super::super::{
    jump::Jump,
    ragdoll::Skin,
    walker::{Walker, direction_of},
};
use super::*;
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};

const WRIST_BEHIND_M: f32 = 0.045;
const RAISE_SHOULDERS_M: f32 = 0.075;
const CATCH_S: f32 = 0.22;
const REACH_S: f32 = 0.18;
const JOIN: f32 = 0.54;
const HAND_PHASE: f32 = 0.28;

#[derive(Clone, Copy, Debug)]
pub(in super::super) struct ArmReach {
    pub shoulder_m: f32,
    pub half_m: f32,
    pub length_m: f32,
    pub glove_m: f32,
}

impl Default for ArmReach {
    fn default() -> Self {
        Self {
            shoulder_m: 1.39,
            half_m: 0.19,
            length_m: 0.55,
            glove_m: 0.04,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Grip {
    edge: Vec3,
    caught: Vec3,
    age: f32,
    pulling: bool,
    wait_for_w: bool,
}

const PROBE_HEIGHT_M: f32 = 0.76;

fn face_at(stone: &Stone, from: Vec3, along: Vec3, range: f32, radius: f32) -> Option<Vec3> {
    let fraction = stone.ball_way(from, from + along * range, radius);
    (fraction > 0. && fraction < 1.).then_some(from + along * (fraction * range + radius))
}

impl ArmReach {
    fn hanging_height(self, gap: f32) -> Option<f32> {
        let elbow = self.length_m - 0.017;
        let across = gap - WRIST_BEHIND_M;
        if across >= elbow {
            return None;
        }
        Some(
            self.shoulder_m + RAISE_SHOULDERS_M + (elbow * elbow - across * across).sqrt()
                - self.glove_m,
        )
    }
}

impl Climb {
    pub(in super::super) fn hanging(&self) -> bool {
        self.grip.is_some_and(|g| !g.pulling)
    }

    pub(in super::super) fn catch_lip(
        w: &Walker,
        jump: Jump,
        solid: &impl Footing,
        rules: &WalkRules,
    ) -> Option<Self> {
        if !jump.may_grab || jump.then_rolls.is_some() || !(-1.6..=0.5).contains(&jump.rises_m_s) {
            return None;
        }
        let stone = solid.climbing_stone()?;
        let facing = direction_of(w.facing);
        // Prefer the edge in front. A jump beside a wall may turn to a
        // reachable side grip, but never drag a player back to a wall behind.
        for angle in [0., FRAC_PI_4, -FRAC_PI_4, FRAC_PI_2, -FRAC_PI_2] {
            let ahead = Vec2::from_angle(angle).rotate(facing);
            if w.velocity_m_s.dot(ahead) < -0.5 {
                continue;
            }
            if let Some(grab) = Self::at_wall(w, jump.from, stone, ahead.extend(0.).xzy(), rules)
                && grab.can_pull(solid, rules)
            {
                return Some(grab);
            }
        }
        None
    }

    /// A deliberate jump towards a lip can put a little of the takeoff
    /// into forward motion and a stronger push from the toes. Test the
    /// same hands, clearance and exit as a catch, from a possible apex.
    /// No grip is stored. The moving body must reach it again under gravity.
    pub(in super::super) fn reaching_jump(
        w: &Walker,
        aim: Vec2,
        input: Vec2,
        solid: &impl Footing,
        rules: &WalkRules,
    ) -> Option<(Jump, Vec2)> {
        let stone = solid.climbing_stone()?;
        let scale = rules.scale;
        let m = |v| scale.metres(v);
        let gravity = rules.jump.gravity_m_s2();
        let max_rise = rules.climb.reach_jump_m;
        let seconds = (2. * max_rise / gravity).sqrt();
        let reach = w.balance.reach;
        let goal_gap = scale.real(rules.body().radius_m) + 0.025;
        let forward = aim.extend(0.).xzy();
        let high = w.feet + Vec3::Y * m(max_rise);
        let from = high + Vec3::Y * m(PROBE_HEIGHT_M);
        let distance = goal_gap + rules.walk_m_s * seconds;
        let face = face_at(stone, from, forward, m(distance), m(0.012))
            .or_else(|| refuse(|| Refusal::NoFaceAbove))?;
        let advance = (scale.real(from.distance(face)) - goal_gap).max(0.);
        let apex = high + forward * m(advance);
        let projected = Walker { feet: apex, ..*w };
        let hold = Self::at_wall(&projected, w.feet, stone, forward, rules)?;
        let gap = scale.real((hold.grip?.edge - w.feet).dot(hold.forward));
        let height = scale.real(hold.exit.y - w.feet.y);
        // Keep ordinary takeoffs, including a stationary sideways grab.
        if gap <= rules.climb.grip_distance_m
            && reach
                .hanging_height(gap.max(goal_gap))
                .is_some_and(|h| height <= h + rules.jump.height_m)
        {
            return refuse(|| Refusal::JumpAlreadyReaches {
                gap_m: gap,
                height_m: height,
            });
        }
        let body = rules.body();
        if hold.forward.dot(forward) < 0.85 {
            return refuse(|| Refusal::NotFacingIt {
                dot: hold.forward.dot(forward),
            });
        }
        if !require(
            solid.free_for_climb(w.feet, apex, body, ClimbCheck::Launch)
                && unobstructed(stone, w.feet, apex, body, rules),
            || Refusal::NoRoomToRise,
        ) || !hold.can_pull(solid, rules)
        {
            return None;
        }
        // Clear the rim with the palm. Aiming never adds a second impulse
        // in flight or takes away an existing running start.
        let rise =
            (scale.real(hold.start.y - w.feet.y) + 0.05).clamp(rules.jump.height_m, max_rise);
        let up = (2. * gravity * rise).sqrt();
        let speed = (advance * gravity / up).min(rules.walk_m_s);
        let velocity = if input == Vec2::ZERO && w.velocity_m_s.length() < speed {
            aim * speed
        } else {
            w.velocity_m_s
        };
        let mut jump = Jump::new(w.feet, velocity, input, rules);
        jump.rises_m_s = up;
        Some((jump, velocity))
    }

    fn at_wall(
        w: &Walker,
        takeoff: Vec3,
        stone: &Stone,
        direction: Vec3,
        rules: &WalkRules,
    ) -> Option<Self> {
        let scale = rules.scale;
        let m = |v| scale.metres(v);
        let reach = w.balance.reach;
        let side = Vec3::Y.cross(direction);
        let range = m(rules.climb.grip_distance_m);
        let cast = |start, along| face_at(stone, start, along, range, m(0.012));
        let base = w.feet + Vec3::Y * m(PROBE_HEIGHT_M);
        cast(base, direction).or_else(|| refuse(|| Refusal::NoFaceAtChest))?;
        // Two separate probes give the face normal even if the player
        // approaches obliquely. A post narrower than the wrists cannot hold.
        let one = cast(base - side * m(0.13), direction)
            .or_else(|| refuse(|| Refusal::NoWristFace { side: -1. }))?;
        let two = cast(base + side * m(0.13), direction)
            .or_else(|| refuse(|| Refusal::NoWristFace { side: 1. }))?;
        let forward = (two - one)
            .cross(Vec3::Y)
            .try_normalize()
            .or_else(|| refuse(|| Refusal::NoFaceDirection))?;
        if forward.dot(direction) < 0.70 {
            return refuse(|| Refusal::Askew {
                dot: forward.dot(direction),
            });
        }
        let front = cast(base, forward).or_else(|| refuse(|| Refusal::NoFaceAtChest))?;
        let distance = scale.real((front - w.feet).dot(forward));
        let gap = distance.max(scale.real(rules.body().radius_m) + 0.025);
        if distance < scale.real(rules.body().radius_m) - 0.005 || gap > rules.climb.grip_distance_m
        {
            return refuse(|| Refusal::FaceOutOfReach {
                distance_m: distance,
            });
        }
        let hanging_m = reach
            .hanging_height(gap)
            .or_else(|| refuse(|| Refusal::ArmsShort { gap_m: gap }))?;
        let near = front + forward * m(0.05);
        let high = w.feet.y + m(hanging_m);
        let (y, normal) = stone
            .floor(near.with_y(high), 0., m(hanging_m - 0.82))
            .or_else(|| {
                refuse(|| Refusal::NoTopWithinArms {
                    hanging_m,
                    top_m: stone
                        .floor(near.with_y(w.feet.y + m(3.)), 0., m(3.))
                        .map(|(top, _)| scale.real(top - w.feet.y)),
                })
            })?;
        let edge = front.with_y(y);
        if normal.y < 0.92 {
            return refuse(|| Refusal::SlopedTop { normal_y: normal.y });
        }
        let ordinary = rules.body().height_m * rules.climb.height_share;
        if y - takeoff.y <= ordinary {
            return refuse(|| Refusal::LowLip {
                rise_m: scale.real(y - takeoff.y),
                needs_m: scale.real(ordinary),
            });
        }
        let lateral = Vec3::Y.cross(forward);
        // A running jump along a wall must keep its momentum. If the
        // shoulder will travel past the hand's whole reach before the
        // grip closes, that hand cannot arrest the sideways motion.
        let sideways = w.velocity_m_s.dot(lateral.xz()).abs();
        if sideways * CATCH_S > reach.length_m {
            return refuse(|| Refusal::MovingAlong { m_s: sideways });
        }
        for sign in [-1., 1.] {
            let pad = edge + lateral * m(sign * reach.half_m);
            let (top, n) = stone
                .floor(pad + forward * m(0.048), m(0.025), m(0.025))
                .or_else(|| refuse(|| Refusal::NoPalmTop { side: sign }))?;
            if (top - y).abs() > m(0.022) || n.y < 0.92 {
                return refuse(|| Refusal::UnevenPalm {
                    side: sign,
                    off_m: scale.real(top - y),
                    normal_y: n.y,
                });
            }
            let feeler = pad - forward * m(distance) - Vec3::Y * m(0.055);
            let hit =
                cast(feeler, forward).or_else(|| refuse(|| Refusal::NoPalmFace { side: sign }))?;
            if (hit - pad).xz().length() > m(0.05) {
                return refuse(|| Refusal::PalmFaceOff {
                    side: sign,
                    off_m: scale.real((hit - pad).xz().length()),
                });
            }
            let shoulder = feeler.with_y(w.feet.y + m(reach.shoulder_m));
            let wrist = pad - forward * m(WRIST_BEHIND_M) + Vec3::Y * m(reach.glove_m);
            if stone.ball_way(shoulder, wrist, m(0.025)) < 1. {
                return refuse(|| Refusal::ArmThroughStone { side: sign });
            }
        }
        let stand_y = (y - m(hanging_m)).max(takeoff.y + m(0.045));
        let at = (edge - forward * m(gap)).with_y(stand_y);
        let exit = edge + forward * m(TRAVEL_M - FRONT_M);
        if !unobstructed(stone, w.feet, at, rules.body(), rules) {
            return refuse(|| Refusal::WayToGripBlocked);
        }
        Some(Self {
            lead_foot: None,
            grip: Some(Grip {
                edge,
                caught: w.feet,
                age: 0.,
                pulling: false,
                wait_for_w: w.balance.forward_held,
            }),
            from: takeoff,
            takeoff: at,
            start: at,
            exit,
            landing: exit,
            forward,
            approach_s: 0.,
            rise_s: (hanging_m / rules.climb.pull_m_s).max(1.05),
            elapsed_s: 0.,
            waiting_s: 0.,
            down_m_s: 0.,
            landed_s: None,
        })
    }

    fn can_pull(&self, solid: &impl Footing, rules: &WalkRules) -> bool {
        let Some(stone) = solid.climbing_stone() else {
            return false;
        };
        let Some(grip) = self.grip else {
            return false;
        };
        let high = self.exit.y + rules.scale.metres(CLEAR_M);
        let up = self.start.with_y(high);
        let across = self.exit.with_y(high);
        let body = rules.body();
        // Sweep up outside the face first. The handhold alone gives no
        // permission to pass a roof, gate, unheld tile or occupied landing.
        let wide = Self::envelope(rules);
        let may = |part, ok| require(ok, || Refusal::NoPull { part });
        let launch = ClimbCheck::Launch;
        may(
            "to the hang",
            solid.free_for_climb(grip.caught, self.start, body, launch),
        ) && may(
            "up, people and gates",
            solid.free_for_climb(self.start, up, body, launch),
        ) && may(
            "across, people and gates",
            solid.free_for_climb(up, across, wide, launch),
        ) && may(
            "the exit, people and gates",
            solid.free_for_climb(self.exit, self.exit, wide, launch),
        ) && holds_the_pose(stone, grip.edge, self.forward, true, rules)
            && may(
                "water at the exit",
                !stone.is_in_deep_water(self.exit, rules.limits()),
            )
            && may(
                "no standing at the exit",
                !stone
                    .step(self.exit, Vec2::ZERO, body, rules.limits())
                    .blocked
                    && stone.is_clear(self.exit, body),
            )
            && may(
                "stone up the face",
                unobstructed(stone, self.start, up, body, rules),
            )
            && may(
                "stone across the top",
                unobstructed(stone, up, across, body, rules),
            )
    }

    pub(super) fn hold(
        &mut self,
        feet: Vec3,
        solid: &impl Footing,
        rules: &WalkRules,
        seconds: f32,
    ) -> Vec3 {
        let grip = self.grip.as_mut().expect("holding the lip");
        grip.age = (grip.age + seconds).min(CATCH_S);
        // The hands close first, then the elbows take the descending body.
        let settle = smooth((grip.age - 0.055) / (CATCH_S - 0.055));
        let candidate = grip.caught.lerp(self.start, settle);
        if solid.is_clear(candidate, rules.body()) {
            candidate
        } else {
            feet
        }
    }

    pub(in super::super) fn request_pull(
        &mut self,
        forward: bool,
        solid: &impl Footing,
        rules: &WalkRules,
    ) {
        let Some(grip) = &mut self.grip else {
            return;
        };
        if !forward {
            grip.wait_for_w = false;
            return;
        }
        if !grip.wait_for_w && grip.age >= CATCH_S && self.can_pull(solid, rules) {
            self.grip.as_mut().unwrap().pulling = true;
        }
    }

    pub(in super::super) fn let_go(
        &self,
        feet: Vec3,
        kick: bool,
        rules: &WalkRules,
    ) -> (Jump, Vec2) {
        let velocity = if kick {
            -self.forward.xz() * rules.climb.kick_away_m_s
        } else {
            Vec2::ZERO
        };
        let mut fall = Jump::fall(feet, velocity, rules);
        fall.from_grip = true;
        fall.from = self.from;
        if kick {
            fall.rises_m_s = rules.climb.kick_up_m_s;
        }
        (fall, velocity)
    }

    fn stroke(&self) -> f32 {
        HAND_PHASE + (1. - HAND_PHASE) * ((self.phase() - JOIN) / (1. - JOIN)).clamp(0., 1.)
    }

    pub(super) fn pulled_position(&self, feet: Vec3, rules: &WalkRules) -> Vec3 {
        if self.hanging() {
            return feet;
        }
        let edge = self.grip.unwrap().edge;
        let t = self.stroke();
        let at = edge
            + (self.forward * (TRAVEL_M * t - FRONT_M) + Vec3::Y * (t - 1.))
                * rules.scale.metres(1.);
        self.start.lerp(at, smooth(self.phase() / JOIN))
    }

    pub(super) fn pull_pose(&self) -> ClimbPose {
        if self.hanging() {
            return default();
        }
        let landing_s = self.landed_s.unwrap_or_default();
        ClimbPose {
            phase: self.stroke(),
            up: smooth((self.phase() - 0.30) / 0.24) * (1. - smooth(landing_s / FADE_S)),
            ..default()
        }
    }

    fn lip_from(&self, edge: Vec3, feet: Vec3, rules: &WalkRules) -> Vec2 {
        let to = edge - feet;
        Vec2::new(
            rules.scale.real(to.dot(self.forward)),
            rules.scale.real(to.y),
        )
    }

    pub(in super::super) fn hands_at_edge(
        &self,
        skin: &Skin,
        pose: &mut [Transform],
        feet: Vec3,
        rules: &WalkRules,
    ) -> Option<(Vec2, f32)> {
        let grip = self.grip?;
        let phase = self.phase();
        let weight = smooth(grip.age / REACH_S) * (1. - smooth((phase - 0.50) / 0.13));
        if weight <= 0. {
            return None;
        }
        let at = self.lip_from(grip.edge, self.shown(feet, rules), rules);
        skin.hold_lip(pose, at, weight, phase);
        self.hanging().then_some((at, weight))
    }
}
