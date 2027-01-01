//! What ends below the chest is gone over in one movement. Where the fitted
//! clip of the ordinary climb has no hold, the hands take the lip from where
//! the walker stands, or from the jump, and the same pull carries the body on
//! without a hang in between.
use super::super::walker::Walker;
use super::{
    grip::{CATCH_S, REACH_S, SHORTEST_PULL_S},
    holds::nearest_face,
    *,
};
use gt_collision::Stepped;

/// A lip beside the walker is not what they jump at: about 60 degrees.
const TOWARDS_IT: f32 = 0.5;

/// How high the chest is of somebody who stands on `ground`.
fn chest_y(ground: Vec3, rules: &WalkRules) -> f32 {
    ground.y + rules.body().height_m * rules.climb.chest_share
}

/// The feet of the walker close before the nearest stone under chest height, or
/// as near as a kerb lets them.
fn walked_to_the_face(w: &Walker, forward: Vec3, stone: &Stone, rules: &WalkRules) -> Option<Vec3> {
    let reach = reach_ahead(w.velocity_m_s.length(), rules);
    let face = nearest_face(stone, w.feet, forward, chest_y(w.feet, rules), reach, rules)
        .or_else(|| refuse(|| Refusal::NoFaceBelowTheChest))?;
    let near = rules.body().radius_m + rules.scale.metres(0.025);
    let way = forward * ((face - w.feet).dot(forward) - near).max(0.);
    Some(walk(stone, w.feet, w.feet + way, rules).feet)
}

/// One level stride, over whatever a walk steps on.
fn walk(stone: &Stone, feet: Vec3, to: Vec3, rules: &WalkRules) -> Stepped {
    stone.step(feet, (to - feet).xz(), rules.body(), rules.limits())
}

/// The feet of somebody who walked from `feet` to right over or under `to`.
fn walked_to(stone: &Stone, feet: Vec3, to: Vec3, rules: &WalkRules) -> Option<Vec3> {
    let there = walk(stone, feet, to, rules);
    let off = there.feet.xz().distance(to.xz());
    require(!there.blocked && off <= rules.scale.metres(FIT_M), || {
        Refusal::PathObstructed {
            leg: "to the obstacle",
        }
    })
    .then_some(there.feet)
}

/// Below the chest, and not so low that a jump clears it.
fn is_for_the_hands(lip: Vec3, ground: Vec3, rules: &WalkRules) -> bool {
    let rise_m = rules.scale.real(lip.y - ground.y);
    require(lip.y < chest_y(ground, rules), || {
        Refusal::ReachesTheChest { top_m: rise_m }
    }) && require(rise_m > rules.jump.height_m, || Refusal::TooLow { rise_m })
}

impl Climb {
    /// Over a low obstacle from the ground, asked on a fresh press where the
    /// fitted clip was turned down.
    pub(in super::super) fn straight_over(
        w: &Walker,
        ahead: Vec2,
        solid: &impl Footing,
        rules: &WalkRules,
    ) -> Option<Self> {
        let stone = solid.climbing_stone()?;
        let forward = ahead.extend(0.).xzy();
        // The sweeps would take the ground for a landing, so they pass over it.
        let lift = Vec3::Y * rules.scale.metres(CLEAR_M);
        let near = walked_to_the_face(w, forward, stone, rules)?;
        let raised = Walker {
            feet: near + lift,
            ..*w
        };
        let over = Self::at_wall(&raised, near, stone, forward, rules)?;
        if !is_for_the_hands(over.held_lip()?, w.feet, rules) {
            return None;
        }
        let start = walked_to(stone, w.feet, over.start, rules)?;
        let over = over.walked_from(w.feet, start, rules);
        over.can_go_over(solid, rules).then_some(over)
    }

    /// What a jump may do with the lip it met. A high one is held. A low one
    /// ahead is gone over at once, and one beside the walker is let be.
    pub(super) fn held_or_gone_over(self, facing: Vec2, rules: &WalkRules) -> Option<Self> {
        let lip = self.held_lip()?;
        if lip.y >= chest_y(self.from, rules) {
            return Some(self);
        }
        let dot = self.forward.xz().dot(facing);
        require(dot >= TOWARDS_IT, || Refusal::NotFacingIt { dot })
            .then(|| self.without_a_hang(CATCH_S))
    }

    /// Without a hang nobody can let go again, so the whole way is asked now as
    /// every later picture will ask it.
    pub(super) fn can_go_over(&self, solid: &impl Footing, rules: &WalkRules) -> bool {
        let begins = self.grip.map_or(self.from, |grip| grip.begins());
        self.can_pull(solid, rules)
            && (self.hanging()
                || require(
                    self.way_on_is_clear(begins, solid, rules, ClimbCheck::Launch),
                    || Refusal::NoPull {
                        part: "the swing past the landing",
                    },
                ))
    }

    fn walked_from(mut self, from: Vec3, start: Vec3, rules: &WalkRules) -> Self {
        self.from = from;
        self.start = start;
        self.takeoff = start;
        if let Some(grip) = &mut self.grip {
            grip.start_from(from);
        }
        let walk_s = rules.scale.real(from.distance(self.start)) / rules.walk_m_s;
        self.without_a_hang(walk_s.max(REACH_S))
    }

    /// The boots walk to where the hands take hold. A jump that caught the lip
    /// is carried there instead.
    pub(super) fn walks_to_the_hold(&self) -> bool {
        self.elapsed_s < self.approach_s && self.grip.is_some_and(|grip| grip.begins() == self.from)
    }

    pub(super) fn next_stride(
        &self,
        feet: Vec3,
        solid: &impl Footing,
        rules: &WalkRules,
    ) -> Option<Vec3> {
        let to = self.on_the_way(rules);
        let step = walk(solid.climbing_stone()?, feet, to, rules);
        #[cfg(test)]
        if step.blocked {
            let stone = solid.climbing_stone()?;
            println!(
                "TRACE at {feet} to {to} start {} came {} whole {:?}",
                self.start,
                step.feet - feet,
                walk(stone, feet, self.start, rules)
            );
            for cm in [1_u8, 2, 3, 4, 6, 8, 10, 15] {
                let on = (self.start - feet).with_y(0.).normalize_or_zero()
                    * rules.scale.metres(f32::from(cm) * 0.01);
                let s = walk(stone, feet, feet + on, rules);
                println!("TRACE {cm} cm: {} {}", s.blocked, (s.feet - feet) / 3.);
            }
        }
        (!step.blocked).then_some(step.feet)
    }

    /// The boots can meet the ground: until the fitted clip lifts the body,
    /// while the hands of a pull without a hang take hold, and as the body
    /// comes down beside a higher tread.
    pub(in super::super) fn is_near_the_ground(&self) -> bool {
        let lifts_off = match self.grip {
            Some(_) => self.approach_s > 0. && self.bracing_feet(),
            None => self.phase() < FIRST_HAND,
        };
        lifts_off || self.phase() >= 1.
    }

    /// The hands close during the last of the approach, and the pull begins
    /// with its end.
    fn without_a_hang(mut self, approach_s: f32) -> Self {
        if let Some(grip) = &mut self.grip {
            grip.pull_at_once();
        }
        self.approach_s = approach_s;
        self.rise_s = SHORTEST_PULL_S;
        self
    }
}
