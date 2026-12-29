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
            if let Some(grab) = Self::at_wall(w, jump, stone, ahead.extend(0.).xzy(), rules)
                && grab.can_pull(solid, rules)
            {
                return Some(grab);
            }
        }
        None
    }

    #[cfg(test)]
    pub(in super::super) fn trace_city_lip(
        w: &Walker,
        jump: Jump,
        stone: &Stone,
        edge: Vec3,
        rules: &WalkRules,
    ) {
        let scale = rules.scale;
        let m = |v| scale.metres(v);
        let reach = w.balance.reach;
        let d = direction_of(w.facing).extend(0.).xzy();
        let side = Vec3::Y.cross(d);
        let base = w.feet + Vec3::Y * m(0.76);
        let sweep = |p: Vec3| stone.ball_way(p, p + d * m(rules.climb.grip_distance_m), m(0.012));
        let near = edge + d * m(0.05);
        let top = stone.floor(near.with_y(w.feet.y + m(2.1)), 0., m(1.3));
        let casts = [-0.13, 0., 0.13].map(|s| sweep(base + side * m(s)));
        println!(
            "city probes feet {:?} direction {d:?} velocity {:?} lift {:.3} hands {reach:?} casts {casts:?} top {top:?}",
            w.feet, w.velocity_m_s, jump.rises_m_s
        );
        let Some(c) = Self::at_wall(w, jump, stone, d, rules) else {
            for sign in [-1., 1.] {
                let pad = edge + side * m(sign * reach.half_m);
                let top = stone.floor(pad + d * m(0.048), m(0.025), m(0.025));
                let from = pad - d * m(0.35) - Vec3::Y * m(0.055);
                let shoulder = from.with_y(w.feet.y + m(reach.shoulder_m));
                let wrist = pad - d * m(WRIST_BEHIND_M) + Vec3::Y * m(reach.glove_m);
                println!(
                    "city palm {sign} {top:?} front {:.4} clearance {:.4}",
                    sweep(from),
                    stone.ball_way(shoulder, wrist, m(0.025))
                );
            }
            return;
        };
        let high = c.exit.y + m(CLEAR_M);
        let up = c.start.with_y(high);
        let across = c.exit.with_y(high);
        let (body, wide) = (rules.body(), Self::envelope(rules));
        let free = [
            (w.feet, c.start, body),
            (c.start, up, body),
            (up, across, wide),
            (c.exit, c.exit, wide),
        ]
        .map(|(a, b, size)| stone.free_for_climb(a, b, size, ClimbCheck::Launch));
        let fit = holds_the_pose(stone, c.grip.unwrap().edge, c.forward, true, rules);
        let deep = stone.is_in_deep_water(c.exit, rules.limits());
        let blocked = stone.step(c.exit, Vec2::ZERO, body, rules.limits()).blocked;
        let clear = stone.is_clear(c.exit, body);
        let ways = [(w.feet, c.start), (c.start, up), (up, across)]
            .map(|(a, b)| unobstructed(stone, a, b, body, rules));
        println!(
            "city route {:?} -> {:?} free {free:?} fit {fit} deep {deep} blocked {blocked} clear {clear} ways {ways:?}",
            c.start, c.exit
        );
    }

    fn at_wall(
        w: &Walker,
        jump: Jump,
        stone: &Stone,
        direction: Vec3,
        rules: &WalkRules,
    ) -> Option<Self> {
        let scale = rules.scale;
        let m = |v| scale.metres(v);
        let reach = w.balance.reach;
        let side = Vec3::Y.cross(direction);
        let range = m(rules.climb.grip_distance_m);
        let cast = |start: Vec3, along: Vec3| {
            let r = m(0.012);
            let f = stone.ball_way(start, start + along * range, r);
            (f > 0. && f < 1.).then_some(start + along * (f * range + r))
        };
        let base = w.feet + Vec3::Y * m(0.76);
        cast(base, direction)?;
        // Two separate probes give the face normal even if the player
        // approaches obliquely. A post narrower than the wrists cannot hold.
        let one = cast(base - side * m(0.13), direction)?;
        let two = cast(base + side * m(0.13), direction)?;
        let forward = (two - one).cross(Vec3::Y).try_normalize()?;
        if forward.dot(direction) < 0.70 {
            return None;
        }
        let front = cast(base, forward)?;
        let distance = scale.real((front - w.feet).dot(forward));
        let gap = distance.max(scale.real(rules.body().radius_m) + 0.025);
        if distance < scale.real(rules.body().radius_m) - 0.005 || gap > rules.climb.grip_distance_m
        {
            return None;
        }
        let elbow = reach.length_m - 0.017;
        let across = gap - WRIST_BEHIND_M;
        if across >= elbow {
            return None;
        }
        let hanging_m =
            reach.shoulder_m + RAISE_SHOULDERS_M + (elbow * elbow - across * across).sqrt()
                - reach.glove_m;
        let near = front + forward * m(0.05);
        let high = w.feet.y + m(hanging_m);
        let (y, normal) = stone.floor(near.with_y(high), 0., m(hanging_m - 0.82))?;
        let edge = front.with_y(y);
        if normal.y < 0.92 || y - jump.from.y <= rules.body().height_m * rules.climb.height_share {
            return None;
        }
        let lateral = Vec3::Y.cross(forward);
        // A running jump along a wall must keep its momentum. If the
        // shoulder will travel past the hand's whole reach before the
        // grip closes, that hand cannot arrest the sideways motion.
        let sideways = w.velocity_m_s.dot(lateral.xz()).abs();
        if sideways * CATCH_S > reach.length_m {
            return None;
        }
        for sign in [-1., 1.] {
            let pad = edge + lateral * m(sign * reach.half_m);
            let (top, n) = stone.floor(pad + forward * m(0.048), m(0.025), m(0.025))?;
            if (top - y).abs() > m(0.022) || n.y < 0.92 {
                return None;
            }
            let feeler = pad - forward * m(distance) - Vec3::Y * m(0.055);
            let hit = cast(feeler, forward)?;
            if (hit - pad).xz().length() > m(0.05) {
                return None;
            }
            let shoulder = feeler.with_y(w.feet.y + m(reach.shoulder_m));
            let wrist = pad - forward * m(WRIST_BEHIND_M) + Vec3::Y * m(reach.glove_m);
            if stone.ball_way(shoulder, wrist, m(0.025)) < 1. {
                return None;
            }
        }
        let stand_y = (y - m(hanging_m)).max(jump.from.y + m(0.045));
        let at = (edge - forward * m(gap)).with_y(stand_y);
        let exit = edge + forward * m(TRAVEL_M - FRONT_M);
        if !unobstructed(stone, w.feet, at, rules.body(), rules) {
            return None;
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
            from: jump.from,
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
        solid.free_for_climb(grip.caught, self.start, body, ClimbCheck::Launch)
            && solid.free_for_climb(self.start, up, body, ClimbCheck::Launch)
            && solid.free_for_climb(up, across, Self::envelope(rules), ClimbCheck::Launch)
            && solid.free_for_climb(
                self.exit,
                self.exit,
                Self::envelope(rules),
                ClimbCheck::Launch,
            )
            && holds_the_pose(stone, grip.edge, self.forward, true, rules)
            && !stone.is_in_deep_water(self.exit, rules.limits())
            && !stone
                .step(self.exit, Vec2::ZERO, body, rules.limits())
                .blocked
            && stone.is_clear(self.exit, body)
            && unobstructed(stone, self.start, up, body, rules)
            && unobstructed(stone, up, across, body, rules)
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
