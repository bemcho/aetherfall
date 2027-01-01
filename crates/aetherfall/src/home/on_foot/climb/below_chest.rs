//! What ends below the chest is gone over in one movement. Where the fitted
//! clip of the ordinary climb has no hold, the hands take the lip from where
//! the walker stands, or from the jump, and the same pull carries the body on
//! without a hang in between.
use super::super::walker::{TURN_RATE, Walker, direction_of, turn_between, yaw_of};
use super::{
    grip::{CATCH_S, PullsFrom, REACH_S, SHORTEST_PULL_S, ways_around},
    holds::nearest_face,
    *,
};
use gt_collision::Stepped;

/// A lip farther aside than this from the wanted way, about 60 degrees, is not what the player
/// wants to cross.
const TOWARDS_IT: f32 = 0.5;

/// Whether the player wants to cross the face across `forward`. Who pushed against a rail has
/// turned along it, so the facing says nothing: somebody who stands wants any face in reach.
fn is_wanted(wanted_way: Option<Vec2>, forward: Vec3) -> bool {
    wanted_way.is_none_or(|way| {
        let dot = forward.xz().dot(way);
        require(dot >= TOWARDS_IT, || Refusal::NotTowardsIt { dot })
    })
}

/// Whether the walker faces what lies across `forward`, or a held key leads to it.
fn is_named(w: &Walker, forward: Vec3) -> bool {
    [direction_of(w.facing), w.balance.heading]
        .into_iter()
        .any(|way| forward.xz().dot(way) >= TOWARDS_IT)
}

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

/// The walk to the hold, in strides of one length from one place. The stone can
/// refuse a stride of 2 cm up a bank and take one of 15 cm. So the press and every
/// later picture ask for the same strides, however long the pictures last. It goes at
/// the walk's pace: who stands close against the stone is out of it before they turn far.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct WayToTheHold {
    from: Vec3,
    to: Vec3,
    seconds: f32,
    strides: u16,
    made: u16,
    /// Where the strides made so far have led.
    feet: Vec3,
}

impl WayToTheHold {
    fn new(from: Vec3, to: Vec3, rules: &WalkRules) -> Self {
        let stride = rules.body().radius_m * 0.5;
        let level = from.xz().distance(to.xz());
        Self {
            from,
            to,
            seconds: rules.scale.real(level) / rules.walk_m_s,
            strides: (level / stride).ceil().max(1.) as u16,
            made: 0,
            feet: from,
        }
    }

    /// The feet at the end, right over or under it.
    fn end(mut self, stone: &Stone, rules: &WalkRules) -> Option<Vec3> {
        let to = self.to.xz();
        let fits = |feet: &Vec3| feet.xz().distance(to) <= rules.scale.metres(FIT_M);
        self.walked(1., stone, rules).filter(fits).or_else(|| {
            refuse(|| Refusal::PathObstructed {
                leg: "to the obstacle",
            })
        })
    }

    /// The feet after this share of the way. Nothing where the stone refuses a stride.
    fn walked(&mut self, share: f32, stone: &Stone, rules: &WalkRules) -> Option<Vec3> {
        let strides = share * f32::from(self.strides);
        while f32::from(self.made + 1) <= strides {
            let next = f32::from(self.made + 1) / f32::from(self.strides);
            let stride = walk(stone, self.feet, self.from.lerp(self.to, next), rules);
            if stride.blocked {
                return None;
            }
            self.feet = stride.feet;
            self.made += 1;
        }
        // Within a stride the foot may lean on a bank. Only the whole one counts.
        Some(walk(stone, self.feet, self.from.lerp(self.to, share), rules).feet)
    }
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
        let way = WayToTheHold::new(w.feet, over.start, rules);
        let turn = turn_between(w.facing, yaw_of(over.forward.xz()));
        let turns_s = turn.abs() / TURN_RATE;
        let over = over.walked_from(way, way.end(stone, rules)?, turns_s, rules);
        over.can_go_over(w, solid, rules).then_some(over)
    }

    /// Over the low obstacle in arm's reach that is nearest to the facing, for somebody who stands
    /// and holds no direction key. A nearer one from the chest up is left to the jump.
    pub(in super::super) fn straight_over_beside(
        w: &Walker,
        solid: &impl Footing,
        rules: &WalkRules,
    ) -> Option<Self> {
        let stone = solid.climbing_stone()?;
        let at_the_peak = Walker {
            feet: w.feet + Vec3::Y * rules.scale.metres(rules.jump.height_m),
            ..*w
        };
        for ahead in ways_around(w.facing) {
            let Some(forward) = Self::face_ahead(w, stone, ahead.extend(0.).xzy(), rules) else {
                continue;
            };
            let over = Self::straight_over(w, forward.xz(), solid, rules);
            let chest = chest_y(w.feet, rules);
            if over.is_some()
                || Self::a_hand_holds_above(chest, &at_the_peak, stone, forward, rules)
            {
                return over;
            }
        }
        None
    }

    /// What a jump may do with the lip it met. A high one is held. A low one is
    /// gone over at once where the player wants to cross it, and else let be.
    pub(super) fn held_or_gone_over(
        self,
        wanted_way: Option<Vec2>,
        rules: &WalkRules,
    ) -> Option<Self> {
        if self.held_lip()?.y >= chest_y(self.from, rules) {
            return Some(self);
        }
        is_wanted(wanted_way, self.forward).then(|| self.without_a_hang(PullsFrom::Jump, CATCH_S))
    }

    /// Whether the hands of a jump from `ground` look for a lip on the face across
    /// `forward`. Beside the wanted way only where one of them can hold from the chest up.
    pub(super) fn is_for_the_jump(
        w: &Walker,
        wanted_way: Option<Vec2>,
        ground: Vec3,
        stone: &Stone,
        forward: Vec3,
        rules: &WalkRules,
    ) -> bool {
        is_wanted(wanted_way, forward)
            || Self::a_hand_holds_above(chest_y(ground, rules), w, stone, forward, rules)
    }

    /// Without a hang nobody can let go again, so the press asks for the whole
    /// way. The pictures ask for the swing from ever higher up: slanted from the
    /// ground at first and level at last. What shuts it after that ends the
    /// climb, see `falls_without_a_hang`.
    pub(super) fn can_go_over(&self, w: &Walker, solid: &impl Footing, rules: &WalkRules) -> bool {
        let Some(grip) = self.grip else {
            return false;
        };
        if self.hanging() {
            return self.can_pull(solid, rules);
        }
        self.may_fall_behind_it(w, rules)
            && self.can_pull(solid, rules)
            && self.swings_past_the_landing(grip.begins(), solid, rules, ClimbCheck::Launch)
    }

    /// A far fall is for the edge that the player faces or names. Nobody is thrown down one beside.
    fn may_fall_behind_it(&self, w: &Walker, rules: &WalkRules) -> bool {
        require(!self.falls_far(rules) || is_named(w, self.forward), || {
            Refusal::FarFallAside {
                drop_m: rules.scale.real(self.from.y - self.landing.y),
            }
        })
    }

    /// Hands that hold can wait, a pull that has begun cannot. So it only begins
    /// where no more than people are in the way of its swing.
    pub(super) fn can_leave_the_hang(&self, solid: &impl Footing, rules: &WalkRules) -> bool {
        self.can_pull(solid, rules)
            && self.swings_past_the_landing(self.start, solid, rules, ClimbCheck::AfterCrowdWait)
    }

    /// The swing as the first picture asks for it and as the last ones do.
    fn swings_past_the_landing(
        &self,
        from: Vec3,
        solid: &impl Footing,
        rules: &WalkRules,
        check: ClimbCheck,
    ) -> bool {
        let raised = self.start.with_y(self.exit.y + rules.scale.metres(CLEAR_M));
        require(
            self.way_on_is_clear(from, solid, rules, check)
                && self.swing_is_clear(raised, solid, rules, check),
            || Refusal::NoPull {
                part: "the swing past the landing",
            },
        )
    }

    /// The hands reach out once the walker has turned to the obstacle, or they would reach past it.
    fn walked_from(
        mut self,
        way: WayToTheHold,
        start: Vec3,
        turns_s: f32,
        rules: &WalkRules,
    ) -> Self {
        self.from = way.from;
        self.start = start;
        self.takeoff = start;
        if let Some(grip) = &mut self.grip {
            grip.start_from(way.from);
        }
        self.without_a_hang(PullsFrom::Ground(way), way.seconds.max(turns_s + REACH_S))
    }

    /// The boots walk to where the hands take hold.
    pub(in super::super) fn walks_to_the_hold(&self) -> bool {
        self.elapsed_s < self.approach_s
            && self
                .grip
                .is_some_and(|grip| matches!(grip.pulls_from, PullsFrom::Ground(_)))
    }

    /// The feet of this picture on that walk.
    pub(super) fn walk_on(&mut self, solid: &impl Footing, rules: &WalkRules) -> Option<Vec3> {
        let elapsed_s = self.elapsed_s;
        match &mut self.grip.as_mut()?.pulls_from {
            PullsFrom::Ground(way) => {
                let share = (elapsed_s / way.seconds).min(1.);
                way.walked(share, solid.climbing_stone()?, rules)
            }
            PullsFrom::Hang | PullsFrom::Jump => None,
        }
    }

    /// The fall out of a pull that began without a hang. Its way is refused for
    /// good, and nobody could let go of it.
    pub(super) fn falls_without_a_hang(&self, feet: Vec3, rules: &WalkRules) -> Option<Jump> {
        self.grip
            .filter(|grip| grip.pulls_from != PullsFrom::Hang)
            .map(|_| self.let_go(feet, false, rules).0)
    }

    /// The boots can meet the ground: until the fitted clip lifts the body,
    /// while the hands of a pull without a hang take hold, and as the body
    /// comes down beside a higher tread.
    pub(in super::super) fn is_near_the_ground(&self) -> bool {
        let lifts_off = match self.grip {
            Some(_) => self.approach_s > 0. && self.bracing_feet(),
            None => self.boots_are_on_the_ground(),
        };
        lifts_off || self.phase() >= 1.
    }

    /// The hands close during the last of the approach, and the pull begins
    /// with its end.
    fn without_a_hang(mut self, from: PullsFrom, approach_s: f32) -> Self {
        if let Some(grip) = &mut self.grip {
            grip.pull_at_once(from);
        }
        self.approach_s = approach_s;
        self.rise_s = SHORTEST_PULL_S;
        self
    }
}
