//! A real jump can reach a lip above the ordinary hand climb. Only a
//! supported pair of hands can arrest it. Walking off a drop never latches.
use super::super::{
    jump::Jump,
    ragdoll::{Balance, Lips, Skin},
    walker::{Posture, Walker, direction_of},
};
use super::{
    below_chest::WayToTheHold,
    holds::{FIRST_PALM_M, Finish, Pull, finish, nearest_face, palm},
    *,
};
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};

const WRIST_BEHIND_M: f32 = 0.045;
/// How far to each side the face's direction is read.
const FACING_M: f32 = 0.13;
/// Half the supporting width of a gloved palm.
const PALM_HALF_M: f32 = 0.035;
/// A body that touches a wall can read this much nearer to it than its radius.
const TOUCHING_M: f32 = 0.02;
/// A hang that meets the floor is tried this much higher each time.
const HANG_STEP_M: f32 = 0.05;
const RAISE_SHOULDERS_M: f32 = 0.075;
pub(super) const CATCH_S: f32 = 0.22;
pub(super) const REACH_S: f32 = 0.18;
pub(super) const SHORTEST_PULL_S: f32 = 1.05;
const JOIN: f32 = 0.54;
/// The sill targets take over from the moving feet over this part of the pull.
const SILL_BLEND: f32 = 0.12;
const HAND_PHASE: f32 = 0.28;

/// The ways on which a walker looks for an edge in reach, the one they face first. Never behind them.
pub(super) fn ways_around(facing: f32) -> impl Iterator<Item = Vec2> {
    [0., FRAC_PI_4, -FRAC_PI_4, FRAC_PI_2, -FRAC_PI_2]
        .into_iter()
        .map(move |angle| Vec2::from_angle(angle).rotate(direction_of(facing)))
}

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

/// Where the body is when the hands begin to pull.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum PullsFrom {
    /// Hanging, until W or a tap asks for it.
    Hang,
    /// On foot before the lip, and the boots walk there.
    Ground(WayToTheHold),
    /// In the jump that met the lip.
    Jump,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Grip {
    edge: Vec3,
    /// Where the palms rest, +lateral first.
    palms: [Vec3; 2],
    caught: Vec3,
    back_first: bool,
    crouch_m: f32,
    pull: Pull,
    pub(super) pulls_from: PullsFrom,
    age: f32,
    pulling: bool,
    wait_for_w: bool,
    /// A far fall behind an edge that the player did not ask for.
    only_w_pulls: bool,
}

impl Grip {
    /// Follow the two swept segments in proportion to their lengths.
    /// Cutting the corner can put the capsule through the coping.
    pub(super) fn settling_at(&self, end: Vec3, t: f32) -> Vec3 {
        if t >= 1. {
            return end;
        }
        if !self.back_first {
            return self.caught.lerp(end, t);
        }
        let corner = end.with_y(self.caught.y);
        let back = self.caught.distance(corner);
        let down = corner.y - end.y;
        let distance = t * (back + down);
        if distance < back {
            self.caught.lerp(corner, distance / back)
        } else {
            corner.with_y((corner.y - (distance - back)).max(end.y))
        }
    }

    /// Straight over the ground from where the walker stood.
    pub(super) fn start_from(&mut self, feet: Vec3) {
        self.caught = feet;
        self.back_first = false;
    }

    /// The feet when the climb began.
    pub(super) fn begins(&self) -> Vec3 {
        self.caught
    }

    pub(super) fn pull_at_once(&mut self, from: PullsFrom) {
        self.pulls_from = from;
        self.pulling = true;
    }
}

pub(super) fn face_at(
    stone: &Stone,
    from: Vec3,
    along: Vec3,
    range: f32,
    radius: f32,
) -> Option<Vec3> {
    let fraction = stone.ball_way(from, from + along * range, radius);
    (fraction > 0. && fraction < 1.).then_some(from + along * (fraction * range + radius))
}

/// A surface point, its face distance, and the lateral displacement
/// from the corresponding shoulder (positive outward), in real metres.
#[derive(Clone, Copy)]
struct Hold {
    at: Vec3,
    distance: f32,
    offset: f32,
}

/// Keep the closest placement on each distinct shelf. Trying at most
/// four per side bounds the pair checks even on very broken stone.
fn alternatives(
    first: Hold,
    others: impl Iterator<Item = Hold>,
    forward: Vec3,
    rules: &WalkRules,
) -> Vec<Hold> {
    let same = rules.scale.metres(FIT_M);
    let mut holds = vec![first];
    for next in others {
        if let Some(old) = holds.iter_mut().find(|old| {
            let d = next.at - old.at;
            d.y.abs() <= same && d.dot(forward).abs() <= same
        }) {
            if next.offset.abs() < old.offset.abs() {
                *old = next;
            }
        } else {
            holds.push(next);
            if holds.len() == 4 {
                break;
            }
        }
    }
    holds
}

impl ArmReach {
    /// Low and high palm position at this horizontal reach, in metres above
    /// the feet. Leave the elbow slightly bent even at full extension.
    fn palm_range(self, gap: f32, offset: f32) -> Option<(f32, f32)> {
        let elbow = self.length_m - 0.017;
        let across = (gap - WRIST_BEHIND_M).hypot(offset);
        if across.abs() >= elbow {
            return None;
        }
        let vertical = (elbow * elbow - across * across).sqrt();
        let shoulder = self.shoulder_m + RAISE_SHOULDERS_M - self.glove_m;
        Some((shoulder - vertical, shoulder + vertical))
    }

    fn hanging_height(self, gap: f32) -> Option<f32> {
        self.palm_range(gap, 0.).map(|(_, high)| high)
    }

    fn arm_clear(
        self,
        stone: &Stone,
        shoulders: Vec3,
        forward: Vec3,
        sign: f32,
        palm: Vec3,
        rules: &WalkRules,
    ) -> bool {
        let m = |v| rules.scale.metres(v);
        let shoulder = shoulders + Vec3::Y.cross(forward) * m(sign * self.half_m);
        let wrist = palm - forward * m(FIRST_PALM_M + WRIST_BEHIND_M) + Vec3::Y * m(self.glove_m);
        stone.ball_way(shoulder, wrist, m(0.025)) >= 1.
    }

    /// Look first along the shoulder, then inward and outward by half a
    /// palm. A candidate needs a shelf under both sides of the glove and
    /// enough arm left after the sideways reach to reach it vertically.
    fn holds(
        self,
        stone: &Stone,
        feet: Vec3,
        forward: Vec3,
        sign: f32,
        (low, high): (f32, f32),
        rules: &WalkRules,
    ) -> impl Iterator<Item = Hold> {
        let scale = rules.scale;
        let m = move |v| scale.metres(v);
        let side = Vec3::Y.cross(forward);
        let range = m(rules
            .climb
            .grip_distance_m
            .max(self.length_m + WRIST_BEHIND_M));
        let close = scale.real(rules.body().radius_m) + 0.025;
        let support = move |at: Vec3| {
            [-1., 1.].map(|edge| {
                let p = at + side * m(edge * PALM_HALF_M);
                stone
                    .floor(p, m(PALM_HALF_M), m(PALM_HALF_M))
                    .is_some_and(|(_, normal)| normal.y > 0.)
            })
        };
        let try_at = move |offset: f32| {
            let width = self.half_m + offset;
            if width < PALM_HALF_M || self.palm_range(close, offset).is_none() {
                return None;
            }
            let column = feet + side * m(sign * width);
            // A single cast can rule out an empty column before sampling
            // the face at every height. Keep the extra search cheap in air.
            if offset != 0. {
                let near = rules.body().radius_m - m(TOUCHING_M);
                let radius = (range - near) * 0.5 + m(PALM_HALF_M);
                let mid = column + forward * ((range + near) * 0.5);
                if stone.ball_way(mid.with_y(high + radius), mid.with_y(low), radius) >= 1. {
                    return None;
                }
            }
            let face = nearest_face(stone, column, forward, high, range, rules)?;
            let distance = scale.real((face - column).dot(forward));
            let reachable = |at: Vec3, depth: f32| {
                let stretch = distance.max(close) + depth - FIRST_PALM_M;
                self.palm_range(stretch, offset)
                    .is_some_and(|(_, up)| at.y <= feet.y + m(up))
            };
            // A wall behind a narrow cap can support the whole glove but
            // block the forearm. Keep the cap for sideways refinement then.
            let shoulders = feet + Vec3::Y * m(self.shoulder_m);
            let (at, depth) = palm(
                stone,
                face.with_y(feet.y),
                forward,
                (low, high),
                sign,
                rules,
                |at, depth| {
                    reachable(at, depth)
                        && support(at) == [true, true]
                        && (depth <= FIRST_PALM_M
                            || self.arm_clear(stone, shoulders, forward, sign, at, rules))
                },
            )?;
            if !reachable(at, depth) {
                return None;
            }
            Some(Hold {
                at,
                distance,
                offset,
            })
        };
        // A 70 mm palm has only 10 mm of play on an 80 mm post.
        // If a pad straddles the boundary, refine toward the supported
        // side in quarter steps. Recheck the face and both edges there.
        let fit = move |offset| {
            let hold = try_at(offset)?;
            let shift = match support(hold.at) {
                [true, true] => return Some(hold),
                [true, false] => -sign,
                [false, true] => sign,
                [false, false] => return None,
            };
            (1..=3).find_map(|i| {
                let next = try_at(offset + shift * PALM_HALF_M * (i as f32 / 4.))?;
                (support(next.at) == [true, true]).then_some(next)
            })
        };
        let steps = (self.length_m / PALM_HALF_M).ceil() as u16;
        std::iter::once(0.)
            .chain((1..=steps).flat_map(|i| {
                let d = f32::from(i) * PALM_HALF_M;
                [-d, d]
            }))
            .filter_map(fit)
    }

    /// Each arm limits the height of the same pair of shoulders. Moving
    /// back from a projecting course shortens both vertical reaches.
    fn feet_range(
        self,
        palms: [Hold; 2],
        edge: Vec3,
        forward: Vec3,
        gap_m: f32,
        rules: &WalkRules,
    ) -> Option<(f32, f32)> {
        let mut low = f32::NEG_INFINITY;
        let mut high = f32::INFINITY;
        for hold in palms {
            let depth = rules.scale.real((hold.at - edge).dot(forward));
            let stretch = gap_m + depth - FIRST_PALM_M;
            let (down, up) = self
                .palm_range(stretch, hold.offset)
                .or_else(|| refuse(|| Refusal::ArmsShort { gap_m: stretch }))?;
            low = low.max(hold.at.y - rules.scale.metres(up));
            high = high.min(hold.at.y - rules.scale.metres(down));
        }
        Some((low, high))
    }
}

impl Climb {
    pub(in super::super) fn hanging(&self) -> bool {
        self.grip.is_some_and(|g| !g.pulling)
    }

    /// Whether no Space pulls up from this grip.
    pub(in super::super) fn only_w_pulls(&self) -> bool {
        self.grip.is_some_and(|grip| grip.only_w_pulls)
    }

    /// What the hands have reached while the feet are still below a sill.
    pub(in super::super) fn held_lip(&self) -> Option<Vec3> {
        self.grip.filter(|_| !self.landed()).map(|g| g.edge)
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
        let wanted_way = jump.wanted_way(w.balance.heading);
        // Prefer the edge in front. A jump beside a wall may turn to a
        // reachable side grip, but never drag a player back to a wall behind.
        for ahead in ways_around(w.facing) {
            if w.velocity_m_s.dot(ahead) < -0.5 {
                continue;
            }
            let Some(forward) = Self::face_ahead(w, stone, ahead.extend(0.).xzy(), rules) else {
                continue;
            };
            if Self::is_for_the_jump(w, wanted_way, jump.from, stone, forward, rules)
                && let Some(grab) = Self::at_face(w, jump.from, stone, forward, rules)
                && let Some(grab) = grab.held_or_gone_over(wanted_way, rules)
                && grab.can_go_over(w, solid, rules)
            {
                return Some(grab.asks_before_a_far_fall(w, rules));
            }
        }
        None
    }

    /// Limit held-key retries to a nearby obstruction. The usual vault
    /// and grip tests still have to prove a complete path past it.
    pub(in super::super) fn obstacle_ahead(
        feet: Vec3,
        direction: Vec2,
        solid: &impl Footing,
        rules: &WalkRules,
    ) -> bool {
        let Some(stone) = solid.climbing_stone() else {
            return false;
        };
        let body = rules.body();
        let from = feet + Vec3::Y * (body.height_m * 0.5);
        let to = from + direction.extend(0.).xzy() * rules.scale.metres(rules.climb.reach_m);
        stone.ball_way(from, to, body.radius_m) < 1.
    }

    /// A deliberate jump towards a lip can put a little of the takeoff
    /// into forward motion and a stronger push from the toes. Test the
    /// same hands, clearance and exit as a catch, from a possible apex.
    /// No grip is stored. The moving body must reach it again under gravity.
    pub(in super::super) fn reaching_jump(
        w: &Walker,
        aim: Vec2,
        input: Vec2,
        continuing: bool,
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
        let most = reach
            .hanging_height(goal_gap)
            .or_else(|| refuse(|| Refusal::ArmsShort { gap_m: goal_gap }))?;
        let distance = goal_gap + rules.walk_m_s * seconds;
        let face = nearest_face(stone, w.feet, forward, high.y + m(most), m(distance), rules)
            .or_else(|| refuse(|| Refusal::NoFaceAbove))?;
        let advance = (scale.real((face - w.feet).dot(forward)) - goal_gap).max(0.);
        let apex = high + forward * m(advance);
        let projected = Walker { feet: apex, ..*w };
        let hold = Self::at_wall(&projected, w.feet, stone, forward, rules)?;
        let gap = scale.real((hold.grip?.edge - w.feet).dot(hold.forward));
        let height = scale.real(hold.grip?.edge.y - w.feet.y);
        // Keep ordinary takeoffs, including a stationary sideways grab.
        let ordinary = reach
            .hanging_height(gap.max(goal_gap))
            .is_some_and(|h| height <= h + rules.jump.height_m);
        if ordinary && !continuing {
            return refuse(|| Refusal::JumpAlreadyReaches {
                gap_m: gap,
                height_m: height,
            });
        }
        let body = rules.body();
        if hold.forward.dot(forward) <= 0. {
            return refuse(|| Refusal::NotTowardsIt {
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
        if ordinary {
            return Some((
                Jump::new(w.feet, w.velocity_m_s, input, rules),
                w.velocity_m_s,
            ));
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

    /// The grip on the stone in `direction`: a lip for each hand, room for
    /// the body in front of both, and a place to stand beyond.
    pub(super) fn at_wall(
        w: &Walker,
        takeoff: Vec3,
        stone: &Stone,
        direction: Vec3,
        rules: &WalkRules,
    ) -> Option<Self> {
        let forward = Self::face_ahead(w, stone, direction, rules)?;
        Self::at_face(w, takeoff, stone, forward, rules)
    }

    /// The highest that the hands reach from `w`, and how far ahead.
    fn hands_reach(w: &Walker, rules: &WalkRules) -> Option<(f32, f32)> {
        let m = |v| rules.scale.metres(v);
        let reach = w.balance.reach;
        let close = rules.scale.real(rules.body().radius_m) + 0.025;
        let most = reach
            .hanging_height(close)
            .or_else(|| refuse(|| Refusal::ArmsShort { gap_m: close }))?;
        let range = m(rules
            .climb
            .grip_distance_m
            .max(reach.length_m + WRIST_BEHIND_M));
        Some((w.feet.y + m(most), range))
    }

    /// The way straight into the stone in `direction`.
    pub(super) fn face_ahead(
        w: &Walker,
        stone: &Stone,
        direction: Vec3,
        rules: &WalkRules,
    ) -> Option<Vec3> {
        let (high, range) = Self::hands_reach(w, rules)?;
        // Use the two central columns to resolve an oblique face. A gap
        // between the hands can leave either column in air.
        let face = |aside: f32| {
            let from = w.feet + Vec3::Y.cross(direction) * rules.scale.metres(aside);
            nearest_face(stone, from, direction, high, range, rules)
        };
        let forward = match (face(-FACING_M), face(FACING_M)) {
            (Some(one), Some(two)) => (two - one)
                .cross(Vec3::Y)
                .try_normalize()
                .or_else(|| refuse(|| Refusal::NoFaceDirection))?,
            _ => direction,
        };
        let dot = forward.dot(direction);
        require(dot > 0., || Refusal::Askew { dot }).then_some(forward)
    }

    /// Whether either hand finds a hold on that face, `low` or higher.
    pub(super) fn a_hand_holds_above(
        low: f32,
        w: &Walker,
        stone: &Stone,
        forward: Vec3,
        rules: &WalkRules,
    ) -> bool {
        Self::hands_reach(w, rules).is_some_and(|(high, _)| {
            [1., -1.].into_iter().any(|sign| {
                let mut holds =
                    w.balance
                        .reach
                        .holds(stone, w.feet, forward, sign, (low, high), rules);
                holds.next().is_some()
            })
        })
    }

    /// The grip straight ahead across `forward`.
    fn at_face(
        w: &Walker,
        takeoff: Vec3,
        stone: &Stone,
        forward: Vec3,
        rules: &WalkRules,
    ) -> Option<Self> {
        let (high, range) = Self::hands_reach(w, rules)?;
        let low = takeoff.y + rules.limits().up_m;
        let reach = w.balance.reach;
        let hand = |sign| reach.holds(stone, w.feet, forward, sign, (low, high), rules);
        let mut left = hand(1.);
        let mut right = hand(-1.);
        let a = left
            .next()
            .or_else(|| refuse(|| Refusal::NoFace { side: 1. }))?;
        let b = right
            .next()
            .or_else(|| refuse(|| Refusal::NoFace { side: -1. }))?;
        let middle = nearest_face(stone, w.feet, forward, high, range, rules);
        let attempt = |pair| Self::fit_pair(w, takeoff, stone, forward, middle, pair, rules);
        // Keep the ordinary shoulder-width grab free of allocations.
        if a.offset == 0.
            && b.offset == 0.
            && let Some(grip) = attempt([a, b])
        {
            return Some(grip);
        }
        let left = alternatives(a, left, forward, rules);
        let right = alternatives(b, right, forward, rules);
        let mut pairs = Vec::with_capacity(left.len() * right.len());
        for &one in &left {
            for &two in &right {
                let travel = one.offset.abs() + two.offset.abs();
                if travel > 0. {
                    pairs.push((travel, [one, two]));
                }
            }
        }
        pairs.sort_by(|x, y| x.0.total_cmp(&y.0));
        pairs.into_iter().find_map(|(_, pair)| attempt(pair))
    }

    fn fit_pair(
        w: &Walker,
        takeoff: Vec3,
        stone: &Stone,
        forward: Vec3,
        middle: Option<Vec3>,
        palms: [Hold; 2],
        rules: &WalkRules,
    ) -> Option<Self> {
        let scale = rules.scale;
        let m = |v| scale.metres(v);
        let reach = w.balance.reach;
        let close = scale.real(rules.body().radius_m) + 0.025;
        let [left, right] = palms.map(|hold| hold.at);
        let mut distance = palms[0].distance.min(palms[1].distance);
        if let Some(face) = middle {
            distance = distance.min(scale.real((face - w.feet).dot(forward)));
        }
        let gap = distance.max(close);
        if distance < scale.real(rules.body().radius_m) - TOUCHING_M {
            return refuse(|| Refusal::FaceOutOfReach {
                distance_m: distance,
            });
        }
        let top = left.y.max(right.y);
        let edge = (w.feet + forward * m(distance)).with_y(top);
        let lateral = Vec3::Y.cross(forward);
        // A running jump along a wall must keep its momentum. If the
        // shoulder will travel past the hand's whole reach before the
        // grip closes, that hand cannot arrest the sideways motion.
        let sideways = w.velocity_m_s.dot(lateral.xz()).abs();
        if sideways * CATCH_S > reach.length_m {
            return refuse(|| Refusal::MovingAlong { m_s: sideways });
        }
        let clear_arms = |shoulders: Vec3| {
            for (sign, palm) in [(1., left), (-1., right)] {
                if !reach.arm_clear(stone, shoulders, forward, sign, palm, rules) {
                    return refuse(|| Refusal::ArmThroughStone { side: sign });
                }
            }
            Some(())
        };
        clear_arms(w.feet + Vec3::Y * m(reach.shoulder_m))?;
        // A cap or a stair can stand farther out than the handrail.
        // Settle straight down when possible. Otherwise sweep out first,
        // keeping exactly the same palm contacts at each trial distance.
        let body = rules.body();
        let crouch = body.height_m - rules.body_in(Posture::Crouched).height_m;
        let settle = |gap_m: f32| {
            let (feet_min, feet_max) = reach.feet_range(palms, edge, forward, gap_m, rules)?;
            let hanging_m = scale.real(top - feet_min);
            if feet_min > feet_max || feet_min > w.feet.y {
                return refuse(|| Refusal::NoTopWithinArms {
                    hanging_m,
                    top_m: Some(scale.real(top - w.feet.y)),
                });
            }
            // Somebody who still stands there keeps the boots on the ground.
            let lowest = (takeoff.y + m(0.045)).min(w.feet.y);
            let stretched = feet_min.max(lowest);
            let ceiling = w.feet.y.min(feet_max + m(RAISE_SHOULDERS_M) + crouch);
            let above = (edge - forward * m(gap_m)).with_y(w.feet.y);
            let back_first = gap_m > gap;
            let from = if back_first { above } else { w.feet };
            if back_first && !unobstructed(stone, w.feet, above, body, rules) {
                return None;
            }
            let raised = (1_u16..)
                .map(|n| stretched + f32::from(n) * m(HANG_STEP_M))
                .take_while(|&y| y < ceiling);
            let at = std::iter::once(stretched)
                .chain(raised)
                .chain([ceiling])
                .take_while(|&y| y <= ceiling)
                .map(|y| above.with_y(y))
                .find(|&at| unobstructed(stone, from, at, body, rules))
                .or_else(|| {
                    refuse(|| Refusal::WayToGripBlocked {
                        gap_m,
                        palms_m: [left, right].map(|p| scale.real(p.y - takeoff.y)),
                        feet_m: [stretched, ceiling].map(|y| scale.real(y - takeoff.y)),
                    })
                })?;
            let crouch_m = scale.real(at.y - feet_max).max(0.);
            if back_first || palms.iter().any(|hold| hold.offset != 0.) {
                clear_arms(at + Vec3::Y * m(reach.shoulder_m + RAISE_SHOULDERS_M - crouch_m))?;
            }
            Some((at, hanging_m, crouch_m, back_first))
        };
        let (at, hanging_m, crouch_m, back_first) = (0_u16..)
            .map(|n| gap + f32::from(n) * 0.025)
            .take_while(|&d| d <= reach.length_m + WRIST_BEHIND_M)
            .find_map(settle)?;
        let Finish {
            exit,
            landing,
            pull,
        } = finish(stone, edge, forward, rules)?;
        Some(Self {
            lead_foot: None,
            grip: Some(Grip {
                edge,
                palms: [left, right],
                pull,
                caught: w.feet,
                crouch_m,
                back_first,
                pulls_from: PullsFrom::Hang,
                age: 0.,
                pulling: false,
                wait_for_w: w.balance.w_is_down,
                only_w_pulls: false,
            }),
            from: takeoff,
            takeoff: at,
            start: at,
            exit,
            landing,
            forward,
            approach_s: 0.,
            rise_s: (hanging_m / rules.climb.pull_m_s).max(SHORTEST_PULL_S),
            elapsed_s: 0.,
            waiting_s: 0.,
            down_m_s: 0.,
            landed_s: None,
        })
    }

    pub(super) fn can_pull(&self, solid: &impl Footing, rules: &WalkRules) -> bool {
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
        let wide = self.crossing_body(rules);
        let may = |part, ok| require(ok, || Refusal::NoPull { part });
        let launch = ClimbCheck::Launch;
        let to_hang = if grip.back_first {
            let corner = self.start.with_y(grip.caught.y);
            solid.free_for_climb(grip.caught, corner, body, launch)
                && solid.free_for_climb(corner, self.start, body, launch)
        } else {
            solid.free_for_climb(grip.caught, self.start, body, launch)
        };
        may("to the hang", to_hang)
            && may(
                "up, people and gates",
                solid.free_for_climb(self.start, up, body, launch),
            )
            && may(
                "across, people and gates",
                solid.free_for_climb(up, across, wide, launch),
            )
            && may(
                "the way down, people and gates",
                solid.free_for_climb(self.exit, self.landing, wide, launch),
            )
            && may(
                "water at the landing",
                !stone.is_in_deep_water(self.landing, rules.limits()),
            )
            && may(
                "no standing at the landing",
                !stone
                    .step(self.landing, Vec2::ZERO, body, rules.limits())
                    .blocked
                    && stone.is_clear(self.landing, body),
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
        let candidate = grip.settling_at(self.start, settle);
        if solid.is_clear(candidate, rules.body()) {
            candidate
        } else {
            feet
        }
    }

    /// The hands of a pull without a hang are on the lip as its approach ends.
    pub(super) fn close_the_hands(&mut self) {
        let closed = self.elapsed_s - self.approach_s + REACH_S;
        if let Some(grip) = &mut self.grip {
            grip.age = grip.age.max(closed.min(CATCH_S));
        }
    }

    /// The Space or W still held from the jump is no answer to a far fall beside.
    fn asks_before_a_far_fall(mut self, w: &Walker, rules: &WalkRules) -> Self {
        let only_w_pulls = self.falls_far_aside(w, rules);
        if let Some(grip) = &mut self.grip {
            grip.only_w_pulls = only_w_pulls;
        }
        self
    }

    pub(in super::super) fn request_pull(
        &mut self,
        keys: &Balance,
        auto_pull: bool,
        solid: &impl Footing,
        rules: &WalkRules,
    ) {
        let Some(grip) = &mut self.grip else {
            return;
        };
        grip.wait_for_w &= keys.w_is_down;
        let fresh_w = keys.forward_held && !grip.wait_for_w;
        if (fresh_w || (auto_pull && !grip.only_w_pulls))
            && grip.age >= CATCH_S
            && self.can_leave_the_hang(solid, rules)
        {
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
        // Falling the last bit, the body is where the sweep has it.
        let taking_hold = self.hanging() || self.elapsed_s < self.approach_s;
        if taking_hold || (self.phase() >= 1. && self.drops(rules)) {
            return feet;
        }
        let grip = self.grip.unwrap();
        if grip.pull == Pull::Sill {
            // Press up outside the sill before bringing the boots in.
            let t = self.phase();
            let rise = smooth(t / 0.88);
            let across = smooth((t - 0.66) / 0.34);
            return self
                .start
                .lerp(self.exit, across)
                .with_y(self.start.y.lerp(self.exit.y, rise));
        }
        let edge = grip.edge;
        let t = self.stroke();
        // Where the top rises behind the lip, so does the way of the body.
        // The clip walks on. Where the standing place is nearer than the clip
        // would go, the body stops over it.
        let past = rules.scale.real((self.exit - edge).dot(self.forward));
        let mut along = TRAVEL_M * t - FRONT_M;
        if past < TRAVEL_M - FRONT_M - FIT_M {
            along = along.min(past);
        }
        let at = edge
            + (self.forward * along + Vec3::Y * (t - 1.)) * rules.scale.metres(1.)
            + Vec3::Y * (self.exit.y - edge.y);
        self.start.lerp(at, smooth(self.phase() / JOIN))
    }

    pub(in super::super) fn bracing_feet(&self) -> bool {
        // While blending into the sill stance the trailing toe can still
        // swing forward with the clip. Probe it until the targets own both feet.
        self.grip.is_some_and(|grip| {
            let until = if grip.pull == Pull::Sill {
                JOIN + SILL_BLEND
            } else {
                0.52
            };
            self.phase() < until
        })
    }

    /// Once the stride crosses the lip, the rising tread can reach the
    /// swinging toe before the capsule lands and normal foot seating begins.
    pub(in super::super) fn swinging_uphill(&self) -> bool {
        self.grip.is_some_and(|grip| self.landing.y > grip.edge.y)
            && self.stroke() * TRAVEL_M >= FRONT_M
    }

    pub(super) fn short_pull(&self) -> bool {
        self.grip.is_some_and(|grip| grip.pull == Pull::Sill)
    }

    pub(in super::super) fn against_panel(&self) -> bool {
        self.short_pull() && self.phase() >= 0.63
    }

    pub(super) fn pull_pose(&self, rules: &WalkRules) -> ClimbPose {
        if self.hanging() {
            return default();
        }
        let landing_s = self.landed_s.unwrap_or_default();
        let arrive = smooth(landing_s / FADE_S);
        let mut up = smooth((self.phase() - 0.30) / 0.24) * (1. - arrive);
        if self.short_pull() {
            // Only the sill has separate boot targets. Keep the legs of
            // the crossing clip above a rail even when an arm must fold.
            up *= 1. - smooth((self.phase() - JOIN) / 0.21);
        }
        let falling_s = (self.elapsed_s - self.approach_s - self.rise_s).max(0.);
        // Settling from the crest onto a supported sill is a step.
        // JumpLand would swing the head and hands into the back wall.
        // The fall sweep still owns contact, including on an uneven top.
        let step = self.short_pull() && self.exit.y - self.landing.y <= rules.limits().down_m;
        let drop = self.drops(rules) && !step;
        let air = if drop { smooth(falling_s / FADE_S) } else { 0. };
        let land = if drop {
            arrive * (1. - smooth((landing_s - FADE_S) / FADE_S))
        } else {
            0.
        };
        ClimbPose {
            phase: self.stroke(),
            up: up * (1. - air),
            air: air * (1. - arrive),
            land,
            landing_s: if drop { 0.5 + landing_s } else { 0. },
        }
    }

    fn lip_from(&self, edge: Vec3, feet: Vec3, rules: &WalkRules) -> Vec2 {
        let to = edge - feet;
        Vec2::new(
            rules.scale.real(to.dot(self.forward)),
            rules.scale.real(to.y),
        )
    }

    /// Lift each toe over the edge before turning the sole flat. Lead
    /// with the left foot, then transfer weight and bring in the right.
    fn plant_on_sill(
        &self,
        skin: &Skin,
        pose: &mut [Transform],
        shown: Vec3,
        edge: Vec3,
        rules: &WalkRules,
    ) {
        let phase = self.phase();
        let floor = if self.landed() {
            self.landing
        } else {
            self.exit
        };
        let at = self.lip_from(floor, shown, rules);
        let weight = smooth((phase - JOIN) / SILL_BLEND)
            * (1. - smooth(self.landed_s.unwrap_or_default() / LAND_S));
        let lip = self.lip_from(edge, shown, rules);
        let steps = [(0., 0.10), (0.09, -0.10)].map(|(delay, side)| {
            let t = smooth((phase - 0.69 - delay) / 0.19);
            let up = smooth((phase - 0.55 - delay) / 0.18);
            let z = (lip.x - 0.235).lerp(at.x, t);
            let y = at.y - (1. - up) * 0.48 + 0.09 * (std::f32::consts::PI * t).sin();
            Vec3::new(side, y, z)
        });
        skin.on_tread(pose, steps, weight, at.y.max(0.));
    }

    pub(in super::super) fn hands_at_edge(
        &self,
        skin: &Skin,
        pose: &mut [Transform],
        feet: Vec3,
        rules: &WalkRules,
    ) -> Option<(Lips, f32)> {
        let grip = self.grip?;
        let phase = self.phase();
        let weight = smooth(grip.age / REACH_S) * (1. - smooth((phase - 0.50) / 0.13));
        let shown = self.shown(feet, rules);
        match grip.pull {
            Pull::Sill if phase > JOIN => self.plant_on_sill(skin, pose, shown, grip.edge, rules),
            Pull::Tucked(sides) => {
                // The palms below still own contact until the release.
                // The landing clip swings wide too, even over flat ground.
                let releasing = smooth((phase - 0.50) / 0.06);
                let settled = smooth((self.landed_s.unwrap_or_default() - FADE_S) / FADE_S);
                skin.tuck_arms(pose, sides, releasing * (1. - settled));
            }
            _ => {}
        }
        if weight <= 0. {
            return None;
        }
        let lips = Lips {
            edge: self.lip_from(grip.edge, shown, rules),
            crouch_m: grip.crouch_m,
            hands: grip.palms.map(|palm| {
                let lip = palm - self.forward * rules.scale.metres(FIRST_PALM_M);
                let at = self.lip_from(lip, shown, rules);
                let side = rules
                    .scale
                    .real((palm - shown).dot(Vec3::Y.cross(self.forward)));
                Vec3::new(side, at.y, at.x)
            }),
        };
        skin.hold_lip(pose, lips, weight, phase);
        self.hanging().then_some((lips, weight))
    }
}
