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
    Some(
        stone
            .step(w.feet, way.xz(), rules.body(), rules.limits())
            .feet,
    )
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
        let over = over.walked_from(w.feet, near.y, rules);
        let (from, start) = (w.feet + lift, over.start + lift);
        let walks_there = require(
            unobstructed(stone, from, start, rules.body(), rules),
            || Refusal::PathObstructed {
                leg: "to the obstacle",
            },
        );
        (walks_there && over.can_pull(solid, rules)).then_some(over)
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

    /// The way there leads over ground that ends at the height `ground_y`.
    fn walked_from(mut self, from: Vec3, ground_y: f32, rules: &WalkRules) -> Self {
        self.from = from;
        self.start.y = ground_y;
        self.takeoff = self.start;
        if let Some(grip) = &mut self.grip {
            grip.start_from(from);
        }
        let walk_s = rules.scale.real(from.distance(self.start)) / rules.walk_m_s;
        self.without_a_hang(walk_s.max(REACH_S))
    }

    /// The boots may still stand on something while the hands take hold.
    pub(in super::super) fn lifts_off_the_ground(&self) -> bool {
        self.approach_s > 0. && self.bracing_feet()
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
