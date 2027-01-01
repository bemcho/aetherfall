//! A Space climb. The mesh checks the capsule's way. The clip has a separate
//! path so that the hand and heel can stay on the front edge of the rail.

use bevy::prelude::*;
use gt_collision::{BodySize, Over, OverLimits, Support};
use serde::Deserialize;

#[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
mod below_chest;
#[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
mod grip;
#[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
mod high_steps;
#[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
mod holds;
mod refusal;
#[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
pub(super) use grip::ArmReach;
use refusal::{Refusal, note, refuse, require};
#[cfg(all(test, feature = "walk-ragdoll", not(target_arch = "wasm32")))]
pub(super) use refusal::{Refusal as ClimbRefusal, take as take_refusals};

use super::{
    jump::Jump,
    roll::MELT_S,
    stone::{ClimbCheck, Footing, Stone},
    walker::{Posture, WalkRules},
};

#[derive(Clone, Copy, Deserialize)]
pub(super) struct ClimbRules {
    reach_m: f32,
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    auto_step_m: f32,
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    grip_distance_m: f32,
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    reach_jump_m: f32,
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    pull_m_s: f32,
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    kick_away_m_s: f32,
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    kick_up_m_s: f32,
    run_ahead_s: f32,
    lowest_m: f32,
    height_share: f32,
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    pub(super) chest_share: f32,
    thickest_m: f32,
    aside_m: f32,
    rise_m_s: f32,
    crowd_wait_s: f32,
}

#[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
impl ClimbRules {
    pub(super) fn reach_jump_m(&self) -> f32 {
        self.reach_jump_m
    }
}

// The fitted m04 ClimbUp. The clip has no net root travel. Measurements of the
// skin at 240 Hz are in the private over-rails-1 handoff, in real metres.
const FRONT_M: f32 = 0.790;
const TRAVEL_M: f32 = 1.676_378;
const HALF_WIDTH_M: f32 = 0.65;
const BACK_M: f32 = 0.73;
const TOE_M: f32 = 1.325;
const ABOVE_M: f32 = 1.65;
const FIRST_HAND: f32 = 0.24;
/// Deeper than any floor under the island.
const ANY_DROP_M: f32 = 1_000.;
// The figure cannot lower its root more than 22 cm by the first planted pose.
const LOWEST_FIT_M: f32 = 0.78;
const LIFTED_AT: f32 = 0.5;
const LAND_S: f32 = 0.20;
const FADE_S: f32 = 0.10;
const FIT_M: f32 = 0.012;
const CLEAR_M: f32 = 0.01;
const PROBE_M: f32 = 0.05;

/// Positions are in world units. The figure lifts off at takeoff while the
/// capsule finishes walking to start, rises there, then goes level to exit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Climb {
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    lead_foot: Option<usize>,
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    grip: Option<grip::Grip>,
    pub(super) from: Vec3,
    takeoff: Vec3,
    start: Vec3,
    exit: Vec3,
    landing: Vec3,
    pub(super) forward: Vec3,
    approach_s: f32,
    rise_s: f32,
    elapsed_s: f32,
    waiting_s: f32,
    down_m_s: f32,
    landed_s: Option<f32>,
}

/// What a picture of a climb comes to.
pub(super) struct Progress {
    /// Where the feet are now, or wait.
    pub(super) feet: Vec3,
    /// What the climb is given up for.
    pub(super) gives_up_for: Option<Posture>,
}

impl Progress {
    fn on(feet: Vec3) -> Self {
        Self {
            feet,
            gives_up_for: None,
        }
    }

    fn given_up(feet: Vec3, posture: Posture) -> Self {
        Self {
            feet,
            gives_up_for: Some(posture),
        }
    }
}

impl Climb {
    /// Ask only on a fresh jump press. At a post try the rail on either side,
    /// but never steer sideways to find a climb on an open road.
    pub(super) fn find(
        from: Vec3,
        direction: Vec2,
        speed_m_s: f32,
        solid: &impl Footing,
        rules: &WalkRules,
    ) -> Option<Self> {
        let stone = solid.climbing_stone()?;
        let scale = rules.scale;
        let climb = rules.climb;
        let ahead = direction * reach_ahead(speed_m_s, rules);
        let body = rules.body();
        let stand = rules.limits();
        if !stone.step(from, ahead, body, stand).blocked {
            return refuse(|| Refusal::NothingStopsAhead);
        }
        let limits = OverLimits {
            lowest_m: scale.metres(climb.lowest_m),
            highest_m: body.height_m * climb.height_share,
            bent_m: scale.metres(ABOVE_M),
            thickest_m: scale.metres(climb.thickest_m),
            deepest_m: scale.metres(deepest_drop_m(rules)),
            stand,
        };
        let side = Vec3::new(-direction.y, 0., direction.x);
        for aside_m in [0., climb.aside_m, -climb.aside_m] {
            let at = from + side * scale.metres(aside_m);
            let Some(over) = stone.over(at, ahead, body, limits) else {
                note(|| Refusal::NoWayOver { aside_m });
                continue;
            };
            if let Some(path) = Self::fit(from, over, stone, rules)
                && require(path.free(solid, rules), || Refusal::NoRoom)
                && path.proven(stone, rules)
            {
                return Some(path);
            }
        }
        None
    }

    /// The template gives a height and a direction, not a handhold. Locate the
    /// actual front at that height. A high post or a narrow perch is no rail.
    fn fit(from: Vec3, over: Over, stone: &Stone, rules: &WalkRules) -> Option<Self> {
        let scale = rules.scale;
        let m = |length| scale.metres(length);
        let forward = (over.landing - over.start).with_y(0.).try_normalize()?;
        let probe = over.start.with_y(over.top.y - m(0.02));
        // The lantern rail stands on a curb that stops the capsule about
        // 24 cm before the handrail. Search from the actual stop.
        let seek = forward * (rules.body().radius_m + m(rules.climb.thickest_m));
        let radius = m(0.01);
        let hit = stone.ball_way(probe, probe + seek, radius);
        if hit >= 1. {
            return refuse(|| Refusal::NoFront);
        }
        let front = probe + seek * hit + forward * radius;
        // The real handrail has a rounded cap. Use its crest for clearance
        // and check the height under each planted limb separately.
        let height = [0.010, 0.020, 0.030, 0.040]
            .into_iter()
            .filter_map(|along| stone.floor(front + forward * m(along), m(0.05), m(0.05)))
            .filter(|(_, normal)| normal.y >= rules.limits().steepest_rad.cos())
            .map(|(height, _)| height)
            .max_by(f32::total_cmp)
            .or_else(|| refuse(|| Refusal::NoCrest))?;
        let rise_m = scale.real(height - from.y);
        // Fitting the hand on a lower rail before it bears sinks the takeoff
        // boot into the ground. Keep the ordinary jump there.
        if rise_m < LOWEST_FIT_M {
            return refuse(|| Refusal::TooLow { rise_m });
        }
        let climbed = height - from.y.min(over.start.y);
        if climbed > rules.body().height_m * rules.climb.height_share {
            return refuse(|| Refusal::TooHigh {
                rise_m: scale.real(climbed),
            });
        }
        let uneven = (over.start.y - from.y).abs();
        if uneven > m(FIT_M) {
            return refuse(|| Refusal::StartNotLevel {
                by_m: scale.real(uneven),
            });
        }
        if stone.is_in_deep_water(over.landing, rules.limits()) {
            return refuse(|| Refusal::WaterBeyond);
        }
        let top = front.with_y(height);
        let takeoff = (front - forward * m(FRONT_M)).with_y(from.y);
        let start = over.start - forward * m(0.02);
        let exit = top + forward * m(TRAVEL_M - FRONT_M);
        let deep = (over.landing.y - height).abs() <= m(FIT_M);
        let (floor, normal) = stone
            .floor(exit, m(FIT_M), height - from.y + m(deepest_drop_m(rules)))
            .or_else(|| refuse(|| Refusal::NoFloorAtExit))?;
        let landing = exit.with_y(floor);
        if normal.y < rules.limits().steepest_rad.cos() {
            return refuse(|| Refusal::SteepExit { normal_y: normal.y });
        }
        if from.y - floor > m(deepest_drop_m(rules)) {
            return refuse(|| Refusal::DeepDrop {
                drop_m: scale.real(from.y - floor),
            });
        }
        if floor > height + m(FIT_M) {
            return refuse(|| Refusal::ExitAboveTop {
                by_m: scale.real(floor - height),
            });
        }
        if deep != ((height - floor).abs() <= m(FIT_M)) {
            return refuse(|| Refusal::HalfShelf {
                below_top_m: scale.real(height - floor),
            });
        }
        if !holds_the_pose(stone, top, forward, deep, rules) {
            return None;
        }
        let approach_s = scale.real(from.distance(takeoff)) / rules.walk_m_s;
        Some(Self {
            #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
            lead_foot: None,
            #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
            grip: None,
            from,
            takeoff,
            start,
            exit,
            landing,
            forward,
            approach_s,
            rise_s: rise_m / rules.climb.rise_m_s,
            elapsed_s: 0.,
            waiting_s: 0.,
            down_m_s: 0.,
            landed_s: None,
        })
    }

    /// The coat needs room across the top. Only the vertical leg goes down
    /// into the street below. A bystander beyond the landing can stand there.
    fn free(&self, solid: &impl Footing, rules: &WalkRules) -> bool {
        let back = self.takeoff - self.forward * rules.scale.metres(BACK_M);
        solid.free_for_climb(
            self.from,
            self.takeoff,
            Self::envelope(rules),
            ClimbCheck::Launch,
        ) && self.clear_ahead(back, solid, rules, ClimbCheck::Launch)
    }

    fn envelope(rules: &WalkRules) -> BodySize {
        BodySize {
            radius_m: rules.scale.metres(HALF_WIDTH_M),
            ..rules.body()
        }
    }

    /// The compact pull tucks the limbs in and plants both boots on the
    /// lip. A moving panel behind it must still clear the standing body.
    fn crossing_body(&self, rules: &WalkRules) -> BodySize {
        #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
        if self.short_pull() {
            return rules.body();
        }
        Self::envelope(rules)
    }

    fn clear_ahead(
        &self,
        from: Vec3,
        solid: &impl Footing,
        rules: &WalkRules,
        check: ClimbCheck,
    ) -> bool {
        let wide = self.crossing_body(rules);
        let far = self.exit + self.forward * self.reach_past(rules);
        solid.free_for_climb(from, far, wide, check)
            && solid.free_for_climb(self.exit, self.landing, wide, check)
    }

    fn remaining_clear(&self, feet: Vec3, solid: &impl Footing, rules: &WalkRules) -> bool {
        let check = if self.waiting_s >= rules.climb.crowd_wait_s {
            ClimbCheck::AfterCrowdWait
        } else {
            ClimbCheck::Crossing
        };
        self.way_on_is_clear(feet, solid, rules, check)
    }

    fn way_on_is_clear(
        &self,
        feet: Vec3,
        solid: &impl Footing,
        rules: &WalkRules,
        check: ClimbCheck,
    ) -> bool {
        if self.phase() >= 1. {
            // The fall is vertical. The air sweep uses the held floor
            // directly, including while a replacement is pending.
            return true;
        }
        let body = rules.body();
        let mut from = feet;
        if self.elapsed_s < self.approach_s {
            if !solid.free_for_climb(feet, self.takeoff, body, check) {
                return false;
            }
            from = self.takeoff;
        }
        self.swing_is_clear(from, solid, rules, check)
    }

    /// From there over the top, past the landing and down to it.
    fn swing_is_clear(
        &self,
        from: Vec3,
        solid: &impl Footing,
        rules: &WalkRules,
        check: ClimbCheck,
    ) -> bool {
        // The back of the wider check starts at the back of the capsule.
        // Rechecking the original takeoff would let a passer-by pull us back.
        let inset = self.crossing_body(rules).radius_m - rules.body().radius_m;
        // A short foot-led step ends at the far check. Near its end the
        // shoulder inset can otherwise point *past* the checked exit and
        // ask for an unloaded tile the actual path will never enter.
        let left = (self.exit - from).dot(self.forward) + self.reach_past(rules);
        self.clear_ahead(
            from + self.forward * inset.min(left.max(0.)),
            solid,
            rules,
            check,
        )
    }

    /// Before lifting off the near side, a clear path back can end the
    /// attempt. Check the actual return as well as the old standing place.
    fn can_return(&self, feet: Vec3, solid: &impl Footing, rules: &WalkRules) -> bool {
        #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
        if self.grip.is_some() {
            return false;
        }
        if self.phase() >= LIFTED_AT {
            return false;
        }
        let Some(stone) = solid.climbing_stone() else {
            return false;
        };
        let body = rules.body();
        let ground = feet.with_y(self.from.y);
        solid.free_for_climb(feet, self.from, body, ClimbCheck::Crossing)
            && solid.free_for_climb(self.from, self.from, body, ClimbCheck::Crossing)
            && stone.is_clear(self.from, body)
            && !stone
                .step(self.from, Vec2::ZERO, body, rules.limits())
                .blocked
            && !stone.is_in_deep_water(self.from, rules.limits())
            && walkable(stone, ground, self.from, rules)
    }

    /// Check the entire route on the stone that will actually carry the walker.
    /// The template may have seen only one of two adjoining cells.
    fn proven(&self, stone: &Stone, rules: &WalkRules) -> bool {
        let m = |length| rules.scale.metres(length);
        let body = rules.body();
        if !require(walkable(stone, self.from, self.takeoff, rules), || {
            Refusal::ApproachNotWalkable
        }) || !require(walkable(stone, self.takeoff, self.start, rules), || {
            Refusal::StartNotWalkable
        }) || !require(self.dry_below(stone, rules), || Refusal::NoDryFloorBelow)
            || !require(
                stone.is_clear(self.landing, body)
                    && !stone
                        .step(self.landing, Vec2::ZERO, body, rules.limits())
                        .blocked,
                || Refusal::LandingTaken,
            )
            || !require(
                !stone.is_in_deep_water(self.landing, rules.limits()),
                || Refusal::WaterBeyond,
            )
        {
            return false;
        }
        let up = self.start.with_y(self.exit.y + m(CLEAR_M));
        let across = self.exit + Vec3::Y * m(CLEAR_M);
        let lift = Vec3::Y * m(CLEAR_M);
        let clear = |leg, from, to| {
            require(unobstructed(stone, from, to, body, rules), || {
                Refusal::PathObstructed { leg }
            })
        };
        if !clear("to the takeoff", self.from + lift, self.takeoff + lift)
            || !clear("to the start", self.takeoff + lift, self.start + lift)
            || !clear("up the face", self.start, up)
            || !clear("across the top", up, across)
        {
            return false;
        }
        // The narrow walking capsule misses an arm, a coat or a foot beside it.
        // Sweep overlapping upright volumes over the full headroom as well.
        let side = Vec3::Y.cross(self.forward);
        let begin = self.takeoff.with_y(up.y) - self.forward * m(BACK_M);
        let end = across + self.forward * self.reach_past(rules);
        let guard = BodySize {
            radius_m: m(0.24),
            ..body
        };
        for offset in [-0.43, 0., 0.43] {
            let by = side * m(offset);
            if !require(
                unobstructed(stone, begin + by, end + by, guard, rules),
                || Refusal::BodyTooWide { offset_m: offset },
            ) {
                return false;
            }
        }
        // A drop is always vertical and must lead to the actual standing floor.
        let down = self.landing - across - Vec3::Y * m(CLEAR_M);
        let Some(fall) = stone.step_in_air(across, down * 60., 0., 1. / 60., body, rules.limits())
        else {
            note(|| Refusal::NoFallToTheFloor);
            return false;
        };
        require(
            matches!(fall.support, Support::Floor { .. })
                && !fall.met_wall
                && !fall.met_roof
                && fall.feet.distance(self.landing) <= m(FIT_M),
            || Refusal::NoFallToTheFloor,
        )
    }

    /// A rail's upper bar can stand on a low curb. At liftoff the leading
    /// toe reaches 52.84 cm. It must clear the curb as well as the handrail.
    /// Do not cross a hole or a pond just because the far end is dry.
    fn dry_below(&self, stone: &Stone, rules: &WalkRules) -> bool {
        let m = |length| rules.scale.metres(length);
        let toe = self.takeoff + Vec3::Y * m(0.07);
        if !self.is_high_step() && stone.ball_way(toe, toe + self.forward * m(0.535), m(0.005)) < 1.
        {
            return false;
        }
        let low = self.from.y
            - m(if self.is_high_step() {
                FIT_M
            } else {
                deepest_drop_m(rules)
            });
        let samples = (TRAVEL_M / PROBE_M).ceil() as u16;
        (0..=samples).all(|n| {
            let at = self
                .takeoff
                .lerp(self.exit, f32::from(n) / f32::from(samples))
                .with_y(self.exit.y + m(CLEAR_M));
            stone.floor(at, 0., at.y - low).is_some_and(|(height, _)| {
                height >= low && !stone.is_in_deep_water(at.with_y(height), rules.limits())
            })
        })
    }

    pub(super) fn phase(&self) -> f32 {
        ((self.elapsed_s - self.approach_s) / self.rise_s).clamp(0., 1.)
    }

    /// The walk to the obstacle, before anything lifts the body.
    fn boots_are_on_the_ground(&self) -> bool {
        #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
        if self.grip.is_some() {
            return self.walks_to_the_hold();
        }
        self.phase() < FIRST_HAND
    }

    pub(super) fn is_high_step(&self) -> bool {
        #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
        {
            self.lead_foot.is_some()
        }
        #[cfg(not(all(feature = "walk-ragdoll", not(target_arch = "wasm32"))))]
        {
            false
        }
    }

    /// A step plants both boots on the tread. Only a vault swings beyond it.
    fn reach_past(&self, rules: &WalkRules) -> f32 {
        #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
        if self.short_pull() {
            return 0.;
        }
        if self.is_high_step() {
            0.
        } else {
            rules.scale.metres(0.70)
        }
    }

    fn drops(&self, rules: &WalkRules) -> bool {
        self.exit.y - self.landing.y > rules.scale.metres(FIT_M)
    }

    /// The three straight legs were each swept, including the corners a long
    /// picture can pass. Never take the capsule diagonally through stone.
    fn on_the_way(&self, rules: &WalkRules) -> Vec3 {
        if self.elapsed_s < self.approach_s {
            let t = self.elapsed_s / self.approach_s;
            #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
            if let Some(grip) = &self.grip {
                return grip.settling_at(self.start, t);
            }
            return self.from.lerp(self.takeoff, t);
        }
        let u = self.phase();
        let high = self.exit.y + rules.scale.metres(CLEAR_M);
        let above = self.start.with_y(high);
        if u < FIRST_HAND {
            self.takeoff.lerp(self.start, u / FIRST_HAND)
        } else if u < LIFTED_AT {
            self.start
                .lerp(above, (u - FIRST_HAND) / (LIFTED_AT - FIRST_HAND))
        } else {
            above.lerp(self.exit.with_y(high), (u - LIFTED_AT) / (1. - LIFTED_AT))
        }
    }

    /// Advance the clock only with actual movement. If both ways are closed the
    /// climb ends standing or falling: at once by stone, after `crowd_wait_s` by
    /// people and gates. Until then it holds this exact pose. A checked retreat
    /// before that is never taken from the far side.
    pub(super) fn advance(
        &mut self,
        feet: Vec3,
        solid: &impl Footing,
        rules: &WalkRules,
        seconds: f32,
    ) -> Progress {
        #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
        if self.hanging() {
            return Progress::on(self.hold(feet, solid, rules, seconds));
        }
        if let Some(s) = &mut self.landed_s {
            *s += seconds;
            return Progress::on(feet);
        }
        let mut next = *self;
        let clear = self.remaining_clear(feet, solid, rules);
        if clear && let Some(here) = next.move_on(feet, solid, rules, seconds) {
            // Once committed after the wait, finish the stride without
            // making the same bystander stop each subsequent picture.
            if self.waiting_s < rules.climb.crowd_wait_s {
                next.waiting_s = 0.;
            }
            *self = next;
            return Progress::on(here);
        }
        if self.can_return(feet, solid, rules) {
            return Progress::given_up(self.from, Posture::Standing);
        }
        // People and gates get a while to clear the way. Stone never does.
        if (clear || self.waiting_s >= rules.climb.crowd_wait_s)
            && let Some(end) = self.end_here(feet, solid, rules)
        {
            return end;
        }
        self.waiting_s = (self.waiting_s + seconds).min(rules.climb.crowd_wait_s);
        Progress::on(feet)
    }

    /// Who stands stays there and who can fall falls. Anybody else is back where
    /// the climb began, as after a fall that cannot end, even if somebody stands
    /// there now: waiting for them could last for good. Nothing while stone or
    /// something that moves fills that place too.
    fn end_here(&self, feet: Vec3, solid: &impl Footing, rules: &WalkRules) -> Option<Progress> {
        if self.boots_are_on_the_ground() {
            return Some(Progress::given_up(feet, Posture::Standing));
        }
        if self.may_fall(feet, solid, rules) {
            let fall = self.fall_out_of_it(feet, rules);
            return Some(Progress::given_up(feet, Posture::InTheAir(fall)));
        }
        solid
            .is_clear(self.from, rules.body())
            .then(|| Progress::given_up(self.from, Posture::Standing))
    }

    /// Whether the body is free where it is, over dry ground.
    fn may_fall(&self, feet: Vec3, solid: &impl Footing, rules: &WalkRules) -> bool {
        let [touching, deepest] =
            [FIT_M, deepest_drop_m(rules)].map(|length| rules.scale.metres(length));
        solid.is_clear(feet, rules.body())
            && solid
                .climbing_stone()
                .and_then(|stone| stone.floor(feet, touching, deepest))
                .is_some_and(|(ground, _)| {
                    !solid.is_in_deep_water(feet.with_y(ground), rules.limits())
                })
    }

    /// The fall out of a climb whose way is refused for good.
    fn fall_out_of_it(&self, feet: Vec3, rules: &WalkRules) -> Jump {
        #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
        if self.grip.is_some() {
            return self.let_go(feet, false, rules).0;
        }
        self.free_fall(feet, rules)
    }

    /// One that cannot end goes back to where the climb began.
    fn free_fall(&self, feet: Vec3, rules: &WalkRules) -> Jump {
        let mut fall = Jump::fall(feet, Vec2::ZERO, rules);
        fall.from = self.from;
        fall
    }

    /// Carry the time left at the crest into a real fall. Only the contact
    /// reported by the sweep ends that fall.
    fn move_on(
        &mut self,
        feet: Vec3,
        solid: &impl Footing,
        rules: &WalkRules,
        seconds: f32,
    ) -> Option<Vec3> {
        let end_s = self.approach_s + self.rise_s;
        let before = self.elapsed_s;
        self.elapsed_s += seconds;
        #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
        self.close_the_hands();
        #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
        if self.walks_to_the_hold() {
            return self.walk_on(solid, rules);
        }
        if self.elapsed_s < end_s {
            let here = self.on_the_way(rules);
            // The press swept the legs on the ground this much higher, so that the
            // edge of a higher slab does not refuse them.
            let lift_m = if self.boots_are_on_the_ground() {
                CLEAR_M
            } else {
                0.
            };
            let asked = here + Vec3::Y * rules.scale.metres(lift_m);
            return solid.is_clear(asked, rules.body()).then_some(here);
        }
        let left = self.elapsed_s - before.max(end_s);
        if !self.drops(rules) {
            self.landed_s = Some(left);
            return Some(self.landing);
        }
        let at = if before < end_s {
            self.on_the_way(rules)
        } else {
            feet
        };
        if left <= 0. || self.falls_far(rules) {
            return Some(at);
        }
        let gravity = 8. * rules.jump.height_m / rules.jump.seconds.powi(2);
        let fall = solid.step_in_air(
            at,
            Vec3::NEG_Y * rules.scale.metres(self.down_m_s),
            rules.scale.metres(gravity),
            left,
            rules.body(),
            rules.limits(),
        )?;
        if fall.met_wall || fall.met_roof {
            return None;
        }
        let mut landed = fall.feet;
        match fall.support {
            Support::Air if self.elapsed_s - end_s < 2. => {
                self.down_m_s = -rules.scale.real(fall.velocity.y);
            }
            Support::Floor { normal }
                if !solid.is_in_deep_water(fall.feet, rules.limits())
                    && fall.feet.distance(self.landing) <= rules.scale.metres(FIT_M) =>
            {
                self.landed_s = Some(fall.seconds_left);
                if normal == Vec3::Y
                    && let Some(stone) = solid.climbing_stone()
                {
                    landed = self.settle_on_flat_stone(stone, fall.feet, rules);
                }
            }
            _ => return None,
        }
        // Launch held this landing to the strict depth limit. A contact can be
        // a fraction of a millimetre inside the stone, so measuring the depth
        // again could refuse the only way down and leave the walker in the air.
        (self.landing.y - landed.y <= rules.scale.metres(FIT_M)).then_some(landed)
    }

    /// The air cast can stop a fraction of a millimetre inside level paving.
    /// Ask the stone for the same footing a walk would use, without moving
    /// sideways or letting a bystander decide the height of the ground.
    fn settle_on_flat_stone(&self, stone: &Stone, feet: Vec3, rules: &WalkRules) -> Vec3 {
        let body = rules.body();
        let limits = rules.limits();
        let step = stone.step(feet, Vec2::ZERO, body, limits);
        let mm = rules.scale.metres(0.001);
        if !step.blocked
            && step.ground_normal == Vec3::Y
            && step.feet.xz() == feet.xz()
            && (step.feet.y - feet.y).abs() <= mm
            && step.feet.distance(self.landing) <= mm
            && stone.is_clear(step.feet, body)
            && !stone.is_in_deep_water(step.feet, limits)
        {
            feet.with_y(step.feet.y)
        } else {
            feet
        }
    }

    /// Down farther than a hand-assisted crossing carries a body, or so far
    /// under the top that the body must roll.
    fn falls_far(&self, rules: &WalkRules) -> bool {
        let m = |v| rules.scale.metres(v);
        self.from.y - self.landing.y > m(rules.jump.deepest_fall_m)
            || self.exit.y - self.landing.y >= m(rules.jump.roll_from_m)
    }

    /// Over the standing place of a long way down, the rest is a fall like any other.
    pub(super) fn long_fall(&self, feet: Vec3, rules: &WalkRules) -> Option<Jump> {
        let over = self.elapsed_s >= self.approach_s + self.rise_s && self.landed_s.is_none();
        (over && self.falls_far(rules)).then(|| self.free_fall(feet, rules))
    }

    pub(super) fn landed(&self) -> bool {
        self.landed_s.is_some()
    }

    pub(super) fn finished(&self) -> bool {
        self.landed_s.is_some_and(|s| s >= LAND_S)
    }

    /// The GLB has zero net root travel. Supply the fitted translation once.
    /// Match the top before the hand and the heel bear instead of stretching
    /// their whole contact interval with the height of the obstacle.
    pub(super) fn shown(&self, feet: Vec3, rules: &WalkRules) -> Vec3 {
        #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
        if self.grip.is_some() && self.landed_s.is_none() {
            return self.pulled_position(feet, rules);
        }
        #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
        if self.is_high_step() && self.elapsed_s >= self.approach_s {
            return self.step_position();
        }
        if let Some(s) = self.landed_s {
            let lift = if self.drops(rules) {
                0.
            } else {
                landing_lift(s)
            };
            return feet + Vec3::Y * rules.scale.metres(lift);
        }
        if self.elapsed_s < self.approach_s || self.phase() >= 1. {
            return feet;
        }
        let u = self.phase();
        let extra = rules.scale.real(self.exit.y - self.takeoff.y) - 1.;
        let before = if extra > 0. { 0.12 } else { 0.22 };
        let rise = u + extra * (u / before).min(1.);
        self.takeoff + (self.forward * (u * TRAVEL_M) + Vec3::Y * rise) * rules.scale.metres(1.)
    }

    pub(super) fn pose(&self, rules: &WalkRules) -> ClimbPose {
        #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
        if self.grip.is_some() {
            return self.pull_pose(rules);
        }
        if self.is_high_step() {
            return ClimbPose::default();
        }
        let phase = self.phase();
        let drop = self.drops(rules);
        let falling_s = (self.elapsed_s - self.approach_s - self.rise_s).max(0.);
        let landing_s = self.landed_s.unwrap_or_default();
        let arrive = smooth(landing_s / FADE_S);
        let leave = smooth((landing_s - FADE_S) / FADE_S);
        let enter = smooth(phase / 0.12);
        // Start falling only after the entire stride. The trailing boot
        // still overlaps the rail at 92.5 percent of the clip.
        let air = if drop { smooth(falling_s / FADE_S) } else { 0. };
        ClimbPose {
            phase,
            up: enter * (1. - air) * (1. - arrive),
            air: air * (1. - arrive),
            land: arrive * (1. - leave),
            landing_s: 0.5 + landing_s,
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct ClimbPose {
    pub(super) phase: f32,
    pub(super) up: f32,
    pub(super) air: f32,
    pub(super) land: f32,
    pub(super) landing_s: f32,
}

impl ClimbPose {
    /// Movement resumes at contact. Fade the last mixture of clips together
    /// so the first walking step can play without cutting off the landing.
    pub(super) fn melt_away(&mut self, seconds: f32) {
        let weight = self.up + self.air + self.land;
        let loss = seconds / MELT_S;
        if weight <= loss {
            *self = Self::default();
            return;
        }
        let keep = 1. - loss / weight;
        self.up *= keep;
        self.air *= keep;
        self.land *= keep;
        self.landing_s += seconds;
    }

    pub(super) fn leaves(self) -> f32 {
        (1. - self.up - self.air - self.land).max(0.)
    }
}

/// A runner looks farther ahead for something to climb.
fn reach_ahead(speed_m_s: f32, rules: &WalkRules) -> f32 {
    let climb = rules.climb;
    rules
        .scale
        .metres(climb.reach_m.max(speed_m_s * climb.run_ahead_s))
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

/// Display only. The m04 boot sinks by up to 11.7 mm while the last pose
/// blends into JumpLand at 0.50 s. Knots from the measured deep-top handoff.
fn landing_lift(seconds: f32) -> f32 {
    let u = seconds / FADE_S;
    let knots = [
        (0., 0.),
        (0.15, 0.001),
        (0.40, 0.005),
        (0.55, 0.006),
        (0.69, 0.012),
        (0.79, 0.011),
        (0.90, 0.006),
        (1., 0.),
    ];
    for &[(start, low), (end, high)] in knots.array_windows() {
        if u <= end {
            return low + (high - low) * (u - start) / (end - start);
        }
    }
    0.
}

/// How far under its takeoff a climb may come down. The trial takes any
/// depth, and the body falls by its own rules; without it the old limit holds.
fn deepest_drop_m(rules: &WalkRules) -> f32 {
    if cfg!(all(feature = "walk-ragdoll", not(target_arch = "wasm32"))) {
        ANY_DROP_M
    } else {
        rules.jump.deepest_fall_m
    }
}

/// Probe the actual palm and heel positions. A deep step must also be long
/// enough for the toe of the other boot. A short shelf is neither exit.
fn holds_the_pose(
    stone: &Stone,
    front: Vec3,
    forward: Vec3,
    deep: bool,
    rules: &WalkRules,
) -> bool {
    let m = |length| rules.scale.metres(length);
    let left = Vec3::Y.cross(forward);
    let supports = |side: f32, along: f32| {
        let at = front + forward * m(along) + left * m(side);
        let held = stone
            .floor(at, m(FIT_M), m(FIT_M))
            .is_some_and(|(y, normal)| {
                (y - front.y).abs() <= m(FIT_M) && normal.y >= rules.limits().steepest_rad.cos()
            });
        require(held, || Refusal::NoHoldUnderTheClip {
            side_m: side,
            along_m: along,
            found: stone
                .floor(at, m(0.3), m(0.3))
                .map(|(y, normal)| (rules.scale.real(y - front.y), normal.y)),
        })
    };
    if !supports(0.247, 0.010) || !supports(-0.126, 0.013) {
        return false;
    }
    if deep {
        let probes = (TOE_M / PROBE_M).ceil() as u16;
        return (1..=probes).all(|n| supports(0.052, (f32::from(n) * PROBE_M).min(TOE_M)));
    }
    // At the end of the clip the rear boot is only 15.6 cm beyond the front.
    // Leave room for it through the change to flight.
    let rear = front + forward * m(0.13);
    require(stone.floor(rear, m(FIT_M), m(0.10)).is_none(), || {
        Refusal::NoRoomForRearBoot
    })
}

/// Real walking steps rule out a gap, a change in levels or a sideways slide
/// before takeoff. Check the floor as well as the edge of the round foot.
fn walkable(stone: &Stone, from: Vec3, to: Vec3, rules: &WalkRules) -> bool {
    let tolerance = rules.scale.metres(FIT_M);
    let count = (rules.scale.real(from.distance(to)) / PROBE_M)
        .ceil()
        .max(1.) as u16;
    let mut at = from;
    for i in 1..=count {
        let next = from.lerp(to, f32::from(i) / f32::from(count));
        let step = stone.step(at, (next - at).xz(), rules.body(), rules.limits());
        if step.blocked
            || step.feet.distance(next) > tolerance
            || stone.floor(next, tolerance, tolerance).is_none()
            || stone.is_in_deep_water(step.feet, rules.limits())
        {
            return false;
        }
        at = step.feet;
    }
    true
}

/// Zero gravity over one sweep piece checks a straight segment. A wall slide,
/// roof hit or early landing cannot count as having cleared the leg.
fn unobstructed(stone: &Stone, from: Vec3, to: Vec3, body: BodySize, rules: &WalkRules) -> bool {
    if !stone.is_clear(from, body) || !stone.is_clear(to, body) {
        return false;
    }
    if from == to {
        return true;
    }
    let Some(swept) =
        stone.step_in_air(from, (to - from) * 60., 0., 1. / 60., body, rules.limits())
    else {
        return false;
    };
    swept.support == Support::Air
        && !swept.met_wall
        && !swept.met_roof
        && swept.feet.distance(to) < rules.scale.metres(0.002)
}
