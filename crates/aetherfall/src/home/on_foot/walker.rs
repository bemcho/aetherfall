use std::f32::consts::{PI, TAU};

use bevy::prelude::*;
#[cfg(test)]
use gt_collision::SolidMesh;
use gt_collision::{BodySize, RollDirection, RollRules, StepLimits, Support};
use serde::Deserialize;

use super::{
    climb::{Climb, ClimbRules},
    crawl::{Lying, Slope, Surface, room_to_lie},
    jump::{Jump, JumpRules},
    roll::{MELT_S, Roll, RollKeys, RollNumbers},
    stone::Footing,
};

pub(super) use crate::home::city_scale::CityScale as PeopleScale;

/// A picture counts as at most this long, so that a stall does not throw the walker far.
const LONGEST_PICTURE_S: f32 = 0.25;
/// A speed this little over the walk's pace still is the walk's pace.
const SAME_PACE_M_S: f32 = 0.001;
/// How fast the body turns to where it goes, in radians a second.
pub(super) const TURN_RATE: f32 = 2. * TAU;
/// Lying, the whole length has to come round.
const LYING_TURN_RATE: f32 = PI;
/// Less than this share of a way is what rounding leaves of it.
const NOISE: f32 = 0.01;
/// Whoever goes no faster than this, in real metres a second, stands.
const STANDS_M_S: f32 = 0.5;
/// In a roll it is turned round before the tumble shows.
const ROLL_TURN_RATE: f32 = PI / MELT_S;
/// Crouches beside the key that the player chose for it.
pub(super) const CROUCH_TOO: KeyCode = KeyCode::AltLeft;
pub(super) const CROUCH_TOO_NAME: &str = "Left Alt";
pub(super) const AHEAD: KeyCode = KeyCode::KeyW;
const LEFT: KeyCode = KeyCode::KeyA;
pub(super) const BACK: KeyCode = KeyCode::KeyS;
const RIGHT: KeyCode = KeyCode::KeyD;
const RUN_KEYS: [KeyCode; 2] = [KeyCode::ShiftLeft, KeyCode::ShiftRight];
/// Every key that is the same for all players.
pub(super) const FIXED_KEYS: [KeyCode; 7] = [
    AHEAD,
    LEFT,
    BACK,
    RIGHT,
    RUN_KEYS[0],
    RUN_KEYS[1],
    CROUCH_TOO,
];
/// No limit on the velocity.
pub(super) const ANY_VELOCITY: Rect = Rect {
    min: Vec2::MIN,
    max: Vec2::MAX,
};

/// How the walker holds the body. Each has a height, an eye and a pace of its own.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Posture {
    #[default]
    Standing,
    Crouched,
    Rolling(Roll),
    Lying(Lying),
    InTheAir(Jump),
    Climbing(Climb),
}

#[derive(Clone, Copy, Deserialize)]
pub(super) struct WalkRules {
    /// The city's one scale, `data/home/city_scale.ron`.
    #[serde(skip)]
    pub(super) scale: PeopleScale,
    pub(super) start_yaw_deg: f32,
    pub(super) walk_m_s: f32,
    pub(super) run_m_s: f32,
    pub(super) crouch_m_s: f32,
    crawl_m_s: f32,
    pub(super) speed_up_m_s2: f32,
    pub(super) slow_down_m_s2: f32,
    radius_m: f32,
    height_m: f32,
    step_up_m: f32,
    step_down_m: f32,
    steepest_deg: f32,
    eye_height_m: f32,
    crouched_height_m: f32,
    crouched_eye_height_m: f32,
    rolling_eye_height_m: f32,
    lying_height_m: f32,
    lying_eye_height_m: f32,
    pub(super) lying_ahead_m: f32,
    pub(super) lying_back_m: f32,
    #[serde(with = "RollNumbers")]
    pub(super) roll: RollRules,
    pub(super) jump: JumpRules,
    pub(super) climb: ClimbRules,
    pub(super) foot_plants: super::footsteps::FootPlants,
}

impl Default for WalkRules {
    fn default() -> Self {
        Self::trial()
    }
}

/// Why a text holds no rules to walk by.
#[derive(Debug)]
pub(super) enum RulesError {
    Syntax(ron::error::SpannedError),
    /// A reaching jump pushes harder than an ordinary one, never less.
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    ReachUnderTheJump {
        reach_m: f32,
        jump_m: f32,
    },
}

impl std::fmt::Display for RulesError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Syntax(error) => write!(f, "{error}"),
            #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
            Self::ReachUnderTheJump { reach_m, jump_m } => write!(
                f,
                "reach_jump_m is {reach_m} m, under the jump's height of {jump_m} m"
            ),
        }
    }
}

impl WalkRules {
    pub(super) fn trial() -> Self {
        Self::read(include_str!("../../../../../data/home/walk_trial.ron"))
            .unwrap_or_else(|error| panic!("built-in walk trial rules: {error}"))
    }

    fn read(text: &str) -> Result<Self, RulesError> {
        let rules: Self = ron::from_str(text).map_err(RulesError::Syntax)?;
        #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
        if rules.climb.reach_jump_m() < rules.jump.height_m {
            return Err(RulesError::ReachUnderTheJump {
                reach_m: rules.climb.reach_jump_m(),
                jump_m: rules.jump.height_m,
            });
        }
        Ok(rules)
    }

    /// The trial's rules where a city unit is a metre.
    #[cfg(test)]
    pub(super) fn in_metres() -> Self {
        Self {
            scale: PeopleScale::of(1.0),
            ..Self::trial()
        }
    }

    /// Of somebody who stands.
    #[cfg(test)]
    pub(super) fn eye_height(self) -> f32 {
        self.scale.metres(self.eye_height_m)
    }

    /// Over the feet, in real metres.
    pub(super) fn eye_height_m(&self, posture: Posture) -> f32 {
        match posture {
            Posture::Standing | Posture::InTheAir(_) | Posture::Climbing(_) => self.eye_height_m,
            Posture::Crouched => self.crouched_eye_height_m,
            Posture::Rolling(_) => self.rolling_eye_height_m,
            Posture::Lying(_) => self.lying_eye_height_m,
        }
    }

    /// Of somebody who stands.
    pub(super) fn body(self) -> BodySize {
        self.body_in(Posture::Standing)
    }

    pub(super) fn body_in(self, posture: Posture) -> BodySize {
        let height_m = match posture {
            Posture::Standing | Posture::InTheAir(_) | Posture::Climbing(_) => self.height_m,
            // As high as the crouch, so that whoever gets up from a roll fits there.
            Posture::Crouched | Posture::Rolling(_) => self.crouched_height_m,
            Posture::Lying(_) => return self.lying_post(),
        };
        self.upright(height_m)
    }

    /// One of those that carry a lying body.
    pub(super) fn lying_post(self) -> BodySize {
        self.upright(self.lying_height_m)
    }

    fn upright(self, height_m: f32) -> BodySize {
        BodySize {
            radius_m: self.scale.metres(self.radius_m),
            height_m: self.scale.metres(height_m),
        }
    }

    pub(super) fn limits(self) -> StepLimits {
        StepLimits {
            up_m: self.scale.metres(self.step_up_m),
            down_m: self.scale.metres(self.step_down_m),
            steepest_rad: self.steepest_deg.to_radians(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Steering {
    pub(super) forward: f32,
    /// W is down even where S or a window in view takes its effect.
    pub(super) holds_w: bool,
    pub(super) right: f32,
    pub(super) runs: bool,
    pub(super) crouches: bool,
    pub(super) crawls: bool,
    /// A jump asked for in this very picture.
    pub(super) jumps: bool,
    /// A roll asked for in this very picture.
    pub(super) rolls: Option<RollDirection>,
    pub(super) roll_keys: RollKeys,
}

/// The keys that are the same for every player. The player's own keys come on top.
pub(super) fn steering(keys: &ButtonInput<KeyCode>) -> Steering {
    let held = |key| f32::from(keys.pressed(key) as u8);
    Steering {
        forward: held(AHEAD) - held(BACK),
        holds_w: keys.pressed(AHEAD),
        right: held(RIGHT) - held(LEFT),
        runs: keys.any_pressed(RUN_KEYS),
        crouches: keys.pressed(CROUCH_TOO),
        ..default()
    }
}

/// The level direction, on (x, z), of somebody who faces `yaw`.
pub(super) fn direction_of(yaw: f32) -> Vec2 {
    Vec2::new(-yaw.sin(), -yaw.cos())
}

pub(super) fn yaw_of(direction: Vec2) -> f32 {
    (-direction.x).atan2(-direction.y)
}

/// The shorter way round, in radians.
pub(super) fn turn_between(from: f32, to: f32) -> f32 {
    (to - from + PI).rem_euclid(TAU) - PI
}

/// From one yaw towards another, by no more than `most` radians.
fn turned(from: f32, to: f32, most: f32) -> f32 {
    from + turn_between(from, to).clamp(-most, most)
}

/// Where the player wants to go: as the keys lead, or without one as the walker goes. Nothing for
/// somebody who stands.
pub(super) fn wanted_way(heading: Vec2, velocity_m_s: Vec2) -> Option<Vec2> {
    if heading != Vec2::ZERO {
        return Some(heading);
    }
    (velocity_m_s.length() > STANDS_M_S).then(|| velocity_m_s.normalize())
}

/// The level direction that the keys mean, of length 1, or nothing.
pub(super) fn heading(steering: Steering, view_yaw: f32) -> Vec2 {
    let local = Vec2::new(steering.right, -steering.forward).normalize_or_zero();
    Vec2::from_angle(-view_yaw).rotate(local)
}

fn counted(seconds: f32) -> f32 {
    seconds.min(LONGEST_PICTURE_S)
}

/// Up to the walk's pace a new velocity is had at once. Above it the velocity moves in a straight
/// line towards the wanted one, losing speed by `slow_down_m_s2` and gaining it by
/// `speed_up_m_s2`, so that a new direction bends the way. Returns the velocity after `seconds`
/// and the way of that time, in real metres. Both are exact, so the picture rate does not matter.
fn changed_pace(from: Vec2, wanted: Vec2, rules: &WalkRules, seconds: f32) -> (Vec2, Vec2) {
    let change = wanted - from;
    let (toward, length) = (change.normalize_or_zero(), change.length());
    // On the line `from + toward * along` the speed is least at `nearest`, and within the walk's
    // pace for `free` on either side of it.
    let nearest = -from.dot(toward);
    let walk = rules.walk_m_s + SAME_PACE_M_S;
    let free = (walk * walk - from.length_squared() + nearest * nearest)
        .max(0.)
        .sqrt();
    let slows = (0., (nearest - free).clamp(0., length), rules.slow_down_m_s2);
    let gains = (
        (nearest + free).clamp(0., length),
        length,
        rules.speed_up_m_s2,
    );
    let (mut left, mut way) = (seconds, Vec2::ZERO);
    for (start, end, rate) in [slows, gains] {
        let reach = (end - start).min(left * rate);
        let took = reach / rate;
        way += (from + toward * (start + reach * 0.5)) * took;
        left -= took;
        if reach < end - start {
            return (from + toward * (start + reach), way);
        }
    }
    (wanted, way + wanted * left)
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Walker {
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    pub(super) balance: super::ragdoll::Balance,
    pub(super) feet: Vec3,
    pub(super) facing: f32,
    pub(super) walked_m: f32,
    /// Level, in real metres a second, on (x, z).
    pub(super) velocity_m_s: Vec2,
    pub(super) posture: Posture,
    /// Set only after the actual skin and its optional ClimbUp clip are bound.
    pub(super) has_climb: bool,
    /// After a roll that something stopped, no other one starts until its pose has melted into the
    /// getting up. From there a tumble can start without a jump.
    pub(super) rest_s: f32,
    /// How the figure lies now. It comes near the ground's own slope little by little.
    pub(super) slope: Slope,
    /// How far the last picture's way through the air led up, in real metres.
    pub(super) flown_up_m: f32,
}

impl Walker {
    /// Brings the body to where the keys want it, before the way of this picture. A roll goes on
    /// until it is over, and then the walk does at the pace that the keys ask for. In the air
    /// everything but the steering waits for the ground.
    pub(super) fn follow_keys(
        &mut self,
        steering: Steering,
        view_yaw: f32,
        solid: &impl Footing,
        rules: &WalkRules,
    ) {
        #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
        {
            self.balance.forward_held = steering.forward > 0.;
            self.balance.w_is_down = steering.holds_w || self.balance.forward_held;
            self.balance.heading = heading(steering, view_yaw);
            let catching = matches!(self.posture, Posture::InTheAir(jump) if jump.may_grab)
                || matches!(self.posture, Posture::Climbing(climb) if climb.hanging());
            let auto_pull =
                self.balance
                    .climbing
                    .pull(catching, steering.jumps, self.balance.forward_held);
            if let Posture::Climbing(climb) = &mut self.posture
                && climb.hanging()
            {
                let kick = steering.jumps && !self.balance.climbing.automatic();
                if kick || steering.forward < 0. {
                    let (flight, velocity) = climb.let_go(self.feet, kick, rules);
                    self.posture = Posture::InTheAir(flight);
                    self.velocity_m_s = velocity;
                } else {
                    climb.request_pull(&self.balance, auto_pull, solid, rules);
                }
                return;
            }
        }
        // As with an ordinary landing, a held direction can lead away from
        // a person who came underneath the fall on the first grounded step.
        if let Posture::Climbing(climb) = self.posture
            && climb.landed()
            && heading(steering, view_yaw) != Vec2::ZERO
        {
            self.posture = Posture::Standing;
            // A tap during the last frame of the pull belongs to this ledge.
            #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
            if self.balance.climbing.automatic() && steering.jumps {
                return;
            }
        }
        let ended = match &mut self.posture {
            Posture::Climbing(_) => return,
            Posture::InTheAir(jump) => {
                jump.then_rolls = steering.rolls.or(jump.then_rolls);
                return;
            }
            Posture::Rolling(roll) if !roll.is_over(&rules.roll) => return,
            Posture::Rolling(roll) => Some(*roll),
            Posture::Standing | Posture::Crouched | Posture::Lying(_) => None,
        };
        self.take_posture(steering, solid, rules);
        if let Some(roll) = ended {
            self.velocity_m_s = self.wanted_velocity(steering, view_yaw, rules);
            self.rest_s = if roll.was_stopped() { MELT_S } else { 0. };
        }
        #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
        let continuing = if self.has_climb
            && self.balance.ready
            && self.posture == Posture::Standing
            && !steering.jumps
            && steering.rolls.is_none()
            && !steering.crawls
            && !steering.crouches
        {
            let direction = heading(steering, view_yaw);
            if let Some(step) = Climb::walk_up(self, direction, solid, rules) {
                self.facing = yaw_of(step.forward.xz());
                self.posture = Posture::Climbing(step);
                return;
            }
            self.balance.climbing.held()
                && steering.forward > 0.
                && Climb::obstacle_ahead(self.feet, direction, solid, rules)
        } else {
            false
        };
        #[cfg(not(all(feature = "walk-ragdoll", not(target_arch = "wasm32"))))]
        let continuing = false;
        if (steering.jumps || continuing) && self.posture == Posture::Standing {
            if self.has_climb && steering.rolls.is_none() {
                let direction = heading(steering, view_yaw);
                let wanted_way = wanted_way(direction, self.velocity_m_s);
                let forward = wanted_way.unwrap_or_else(|| direction_of(self.facing));
                let over =
                    Climb::find(self.feet, forward, self.velocity_m_s.length(), solid, rules);
                #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
                let over = over.filter(|climb| climb.may_fall_behind_it(self, rules));
                // Only a fresh press may look any further than that.
                #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
                let over = over.or_else(|| {
                    (steering.jumps && self.balance.ready)
                        .then(|| Climb::straight_over(self, forward, solid, rules))?
                });
                if let Some(climb) = over {
                    self.start_climb(climb);
                    return;
                }
                #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
                if self.balance.ready
                    && let Some((jump, velocity)) =
                        Climb::reaching_jump(self, forward, direction, continuing, solid, rules)
                {
                    self.velocity_m_s = velocity;
                    self.posture = Posture::InTheAir(jump);
                    return;
                }
                #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
                if steering.jumps
                    && self.balance.ready
                    && wanted_way.is_none()
                    && let Some(climb) = Climb::straight_over_beside(self, solid, rules)
                {
                    self.start_climb(climb);
                    return;
                }
            }
            // A held action can cross a real obstacle, never jump again on a miss.
            if continuing {
                return;
            }
            let mut jump = Jump::new(
                self.feet,
                self.velocity_m_s,
                heading(steering, view_yaw),
                rules,
            );
            jump.then_rolls = steering.rolls;
            self.posture = Posture::InTheAir(jump);
        } else if let Some(direction) = steering.rolls
            && self.rest_s <= 0.
            && !self.is_lying()
        {
            self.posture = Posture::Rolling(Roll::new(direction, self.facing));
        }
    }

    /// A walk to the hold turns the walker on its way. Every other climb begins at the stone.
    fn start_climb(&mut self, climb: Climb) {
        #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
        let turns_on_the_way = climb.walks_to_the_hold();
        #[cfg(not(all(feature = "walk-ragdoll", not(target_arch = "wasm32"))))]
        let turns_on_the_way = false;
        if !turns_on_the_way {
            self.facing = yaw_of(climb.forward.xz());
        }
        self.posture = Posture::Climbing(climb);
    }

    /// Down at once, to lie only where the whole length fits. Up again as far as there is room.
    fn take_posture(&mut self, steering: Steering, solid: &impl Footing, rules: &WalkRules) {
        if steering.crawls {
            let lying = match self.posture {
                Posture::Lying(lying) => Some(lying),
                _ => room_to_lie(self.feet, self.facing, solid, rules),
            };
            if let Some(lying) = lying {
                self.posture = Posture::Lying(lying);
                return;
            }
        }
        let fits = |posture| solid.is_clear(self.feet, rules.body_in(posture));
        let wants_up = !steering.crouches && !steering.crawls;
        let stands = self.posture == Posture::Standing;
        if wants_up && (stands || fits(Posture::Standing)) {
            self.posture = Posture::Standing;
            return;
        }
        let must_stay_down = self.is_lying() && !fits(Posture::Crouched);
        if !must_stay_down {
            self.posture = Posture::Crouched;
        }
    }

    /// Something that the solid does not know stands in the way of a roll.
    pub(super) fn stop_roll(&mut self) {
        if let Posture::Rolling(roll) = &mut self.posture {
            roll.stop();
        }
    }

    fn wanted_velocity(&self, steering: Steering, view_yaw: f32, rules: &WalkRules) -> Vec2 {
        let speed = match self.posture {
            Posture::Crouched => rules.crouch_m_s,
            Posture::Lying(_) => rules.crawl_m_s,
            _ if steering.runs => rules.run_m_s,
            _ => rules.walk_m_s,
        };
        heading(steering, view_yaw) * speed
    }

    /// Brings the velocity one picture nearer to what the keys ask for, within `allowed`, and
    /// returns the level way of this picture, in city units. A roll and the rest after it go on by the
    /// same time.
    pub(super) fn pace(
        &mut self,
        steering: Steering,
        view_yaw: f32,
        allowed: Rect,
        rules: &WalkRules,
        seconds: f32,
    ) -> Vec2 {
        let seconds = counted(seconds);
        self.rest_s = (self.rest_s - seconds).max(0.);
        let heading = heading(steering, view_yaw);
        let (velocity, way_m) = match &mut self.posture {
            Posture::Climbing(_) => return Vec2::ZERO,
            Posture::Rolling(roll) => {
                let way_m = roll.advance(&steering.roll_keys, heading, &rules.roll, seconds);
                (way_m / seconds.max(f32::EPSILON), way_m)
            }
            Posture::InTheAir(jump) => jump.steer(self.velocity_m_s, heading, rules, seconds),
            Posture::Standing | Posture::Crouched | Posture::Lying(_) => {
                let wanted = self.wanted_velocity(steering, view_yaw, rules);
                #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
                let braking = if self.posture == Posture::Standing {
                    self.balance
                        .braking_stride(self.velocity_m_s, wanted, rules, seconds)
                } else {
                    None
                };
                #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
                {
                    braking
                        .unwrap_or_else(|| changed_pace(self.velocity_m_s, wanted, rules, seconds))
                }
                #[cfg(not(all(feature = "walk-ragdoll", not(target_arch = "wasm32"))))]
                {
                    changed_pace(self.velocity_m_s, wanted, rules, seconds)
                }
            }
        };
        self.velocity_m_s = velocity.clamp(allowed.min, allowed.max);
        way_m.clamp(allowed.min * seconds, allowed.max * seconds) * rules.scale.metres(1.)
    }

    /// Whatever held the play also took the speed, but a jump goes on after it as it was.
    pub(super) fn halt(&mut self) {
        self.flown_up_m = 0.;
        if !matches!(self.posture, Posture::InTheAir(_) | Posture::Climbing(_)) {
            self.velocity_m_s = Vec2::ZERO;
        }
    }

    /// Goes on by `way` and turns the way that was covered.
    pub(super) fn step(
        &mut self,
        solid: &impl Footing,
        way: Vec2,
        rules: &WalkRules,
        seconds: f32,
    ) {
        #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
        let backwards = self.leaving_wall() || self.balance.braking_backwards(self.facing);
        let covered = self.go(solid, way, rules, seconds);
        #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
        if backwards {
            return;
        }
        // What is left of a way straight into a wall points anywhere.
        let is_noise = covered.length() < way.length() * NOISE;
        if covered != Vec2::ZERO && !(self.is_lying() && is_noise) {
            self.turn(yaw_of(covered), solid, rules, seconds);
        }
    }

    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    fn leaving_wall(&self) -> bool {
        matches!(self.posture, Posture::InTheAir(jump) if jump.from_grip)
    }

    /// Goes on by `way` without a turn. Returns the level way that was covered.
    pub(super) fn go(
        &mut self,
        solid: &impl Footing,
        way: Vec2,
        rules: &WalkRules,
        seconds: f32,
    ) -> Vec2 {
        self.flown_up_m = 0.;
        match self.posture {
            Posture::InTheAir(jump) => self.fly(jump, solid, way, rules, counted(seconds)),
            Posture::Climbing(climb) => self.climb(climb, solid, rules, counted(seconds)),
            _ => self.go_on_the_ground(solid, way, rules, seconds),
        }
    }

    fn climb(
        &mut self,
        mut climb: Climb,
        solid: &impl Footing,
        rules: &WalkRules,
        seconds: f32,
    ) -> Vec2 {
        if seconds == 0. {
            return Vec2::ZERO;
        }
        #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
        if climb.walks_to_the_hold() {
            let yaw = yaw_of(climb.forward.xz());
            self.facing = turned(self.facing, yaw, TURN_RATE * seconds);
        }
        let progress = climb.advance(self.feet, solid, rules, seconds);
        let feet = progress.feet;
        if let Some(posture) = progress.gives_up_for {
            // The place was checked against the stone of this very picture. Somebody may stand where
            // the climb began, as after a fall that cannot end, and the walker walks out of them.
            self.feet = feet;
            self.posture = posture;
            self.velocity_m_s = Vec2::ZERO;
            return Vec2::ZERO;
        }
        let delta = feet - self.feet;
        self.feet = feet;
        self.walked_m += rules.scale.real(delta.xz().length());
        self.flown_up_m = rules.scale.real(delta.y);
        self.velocity_m_s = delta.xz() * (rules.scale.real(1.) / seconds);
        self.posture = if climb.finished() {
            self.velocity_m_s = Vec2::ZERO;
            Posture::Standing
        } else if let Some(fall) = climb.long_fall(feet, rules) {
            self.velocity_m_s = Vec2::ZERO;
            Posture::InTheAir(fall)
        } else {
            Posture::Climbing(climb)
        };
        delta.xz()
    }

    pub(super) fn shown_feet(&self, rules: &WalkRules) -> Vec3 {
        match self.posture {
            Posture::Climbing(climb) => climb.shown(self.feet, rules),
            _ => self.feet,
        }
    }

    /// Goes through the air, and what is left of the picture over the ground it comes down on.
    fn fly(
        &mut self,
        mut jump: Jump,
        solid: &impl Footing,
        way: Vec2,
        rules: &WalkRules,
        seconds: f32,
    ) -> Vec2 {
        if seconds == 0. {
            return Vec2::ZERO;
        }
        let Some(flown) = jump.fly(solid, self.feet, way, rules, seconds) else {
            self.feet = jump.from;
            self.velocity_m_s = Vec2::ZERO;
            self.posture = Posture::Standing;
            return Vec2::ZERO;
        };
        let delta = flown.feet - self.feet;
        self.feet = flown.feet;
        self.flown_up_m = rules.scale.real(delta.y);
        self.walked_m += rules.scale.real(delta.xz().length());
        self.velocity_m_s = flown.velocity.xz() * rules.scale.real(1.);
        #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
        if self.balance.ready
            && self.has_climb
            && flown.support == Support::Air
            && let Some(grab) = Climb::catch_lip(self, jump, solid, rules)
        {
            self.facing = yaw_of(grab.forward.xz());
            self.posture = Posture::Climbing(grab);
            self.velocity_m_s = Vec2::ZERO;
            return delta.xz();
        }
        self.posture = match (flown.support, jump.then_rolls) {
            (Support::Air, _) => Posture::InTheAir(jump),
            (_, None) => Posture::Standing,
            (_, Some(direction)) => Posture::Rolling(Roll::new(direction, self.facing)),
        };
        if self.posture != Posture::Standing {
            return delta.xz();
        }
        let left_s = flown.seconds_left;
        let left = flown.velocity.xz() * left_s;
        delta.xz() + self.go_on_the_ground(solid, left, rules, left_s)
    }

    fn go_on_the_ground(
        &mut self,
        solid: &impl Footing,
        way: Vec2,
        rules: &WalkRules,
        seconds: f32,
    ) -> Vec2 {
        if way == Vec2::ZERO {
            return Vec2::ZERO;
        }
        let mut landing = if let Posture::Lying(lying) = &mut self.posture {
            lying.crawl(&Surface(solid), way)
        } else {
            let body = rules.body_in(self.posture);
            solid.step(self.feet, way, body, rules.limits())
        };
        if self.posture == Posture::Standing {
            // A walking step refuses both a wall and a missing tread.
            // Sweep the remaining stride before letting the feet leave a lip.
            let end = (self.feet.xz() + way).extend(landing.feet.y).xzy();
            let last = landing.feet;
            let over = landing.blocked && self.can_cross_rim(last, end, solid, rules);
            if over {
                landing.feet = end;
                landing.blocked = false;
            }
            // A rounded toe can touch a bank as it steps down yet be too
            // far past the lip to stand there on the following picture.
            let sliding = !over
                && last.y < self.feet.y
                && solid
                    .step(last, Vec2::ZERO, rules.body(), rules.limits())
                    .blocked;
            if (over || sliding) && Self::room_to_fall(landing.feet, solid, rules) {
                self.posture = Posture::InTheAir(Jump::fall(last, self.velocity_m_s, rules));
            }
        }
        let from = self.feet;
        let delta = landing.feet - from;
        self.feet = landing.feet;
        self.walked_m += rules.scale.real(delta.length());
        // Against a wall only the speed of what was covered is left, so that the
        // legs do not run on the spot.
        // A push out of a wall adds no speed.
        if landing.blocked {
            let mut covered = delta.xz() * rules.scale.real(1.) / counted(seconds);
            if self.posture == Posture::Standing && solid.meets_person(from, way, rules.body()) {
                // Keep the part of the pace along the requested stride.
                // The sidestep round a bystander belongs to this picture
                // only. Carrying it onward can send a runner over a lip.
                let ahead = way.normalize_or_zero();
                covered = ahead * covered.dot(ahead).max(0.);
            }
            self.velocity_m_s = covered.clamp_length_max(self.velocity_m_s.length());
            self.stop_roll();
        }
        delta.xz()
    }

    /// A blocked but unsupported destination can be a step down into air.
    fn can_cross_rim(&self, from: Vec3, to: Vec3, solid: &impl Footing, rules: &WalkRules) -> bool {
        let (body, limits) = (rules.body(), rules.limits());
        let way = to - from;
        if way.xz().dot((to - self.feet).xz()) <= 0.
            || !solid.is_clear(to, body)
            || !solid.step(to, Vec2::ZERO, body, limits).blocked
            || solid.is_in_deep_water(to, limits)
        {
            return false;
        }
        Self::clear_stride(from, to, solid, rules)
    }

    /// The widest part of the capsule must fit through the gap. A sole still
    /// touching the departing lip can slide off it in any direction, even
    /// when the last stride was almost parallel to the edge. Never move the
    /// walker to a probe point. The air sweep controls the entire descent.
    fn room_to_fall(at: Vec3, solid: &impl Footing, rules: &WalkRules) -> bool {
        let body = rules.body();
        let below = at - Vec3::Y * body.radius_m;
        if solid.is_clear(below, body) {
            return true;
        }
        let open = |offset: Vec3| {
            solid.is_clear(below + offset, body)
                && Self::clear_stride(at, at + offset, solid, rules)
        };
        [Vec3::X, Vec3::Z, Vec3::X + Vec3::Z, Vec3::X - Vec3::Z]
            .into_iter()
            .any(|axis| {
                let offset = axis * body.radius_m;
                open(offset) || open(-offset)
            })
    }

    /// The small lift keeps the horizontal sweep off the departing floor.
    fn clear_stride(from: Vec3, to: Vec3, solid: &impl Footing, rules: &WalkRules) -> bool {
        let (body, limits) = (rules.body(), rules.limits());
        let way = to - from;
        let lift = Vec3::Y * rules.scale.metres(0.002);
        solid
            .step_in_air(from + lift, way * 60., 0., 1. / 60., body, limits)
            .is_some_and(|sweep| {
                !sweep.met_wall
                    && !sweep.met_roof
                    && sweep.support == Support::Air
                    && sweep.feet.distance(to + lift) < rules.scale.metres(0.001)
            })
    }

    fn is_lying(&self) -> bool {
        matches!(self.posture, Posture::Lying(_))
    }

    /// Whether a climb is under way whose whole route was checked at takeoff. Hands that only hold
    /// check it once more before they pull.
    pub(super) fn is_on_a_checked_way(&self) -> bool {
        match self.posture {
            #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
            Posture::Climbing(climb) => !climb.hanging(),
            #[cfg(not(all(feature = "walk-ragdoll", not(target_arch = "wasm32"))))]
            Posture::Climbing(_) => true,
            _ => false,
        }
    }

    /// How far before its middle the body meets something, in city units.
    pub(super) fn reach(&self, rules: &WalkRules) -> f32 {
        let radius = rules.body().radius_m;
        if self.is_lying() {
            radius + rules.scale.metres(rules.lying_ahead_m)
        } else {
            radius
        }
    }

    /// The body of somebody who looks out of its eyes goes with them: at once, but lying it takes its
    /// time and waits for room.
    pub(super) fn follow_the_eyes(
        &mut self,
        yaw: f32,
        solid: &impl Footing,
        rules: &WalkRules,
        seconds: f32,
    ) {
        if matches!(self.posture, Posture::Climbing(_)) {
            return;
        }
        #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
        if self.leaving_wall() {
            return;
        }
        if self.is_lying() {
            self.turn(yaw, solid, rules, seconds);
        } else {
            self.facing = yaw;
        }
    }

    /// Turns the body on the spot towards `yaw`. Lying it stays as it is where it has no room for that.
    fn turn(&mut self, yaw: f32, solid: &impl Footing, rules: &WalkRules, seconds: f32) {
        let rate = match self.posture {
            Posture::Climbing(_) => return,
            Posture::Rolling(_) => ROLL_TURN_RATE,
            Posture::Standing | Posture::Crouched | Posture::InTheAir(_) => TURN_RATE,
            Posture::Lying(_) => LYING_TURN_RATE,
        };
        let limit = rate * counted(seconds);
        let facing = turned(self.facing, yaw, limit);
        if let Posture::Lying(lying) = &mut self.posture {
            if facing == self.facing {
                return;
            }
            let Some(turned) = room_to_lie(self.feet, facing, solid, rules) else {
                return;
            };
            *lying = turned;
        }
        self.facing = facing;
    }

    /// Brings the figure one picture nearer to how it lies on the ground here.
    pub(super) fn settle(&mut self, seconds: f32) {
        self.slope = self.slope.nearer_to(self.wanted_slope(), seconds);
    }

    pub(super) fn wanted_slope(&self) -> Slope {
        match &self.posture {
            Posture::Lying(lying) => Slope::of(lying),
            _ => default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gt_collision::KeyState;
    use std::f32::consts::FRAC_PI_2;

    /// The walk's way of one picture: at once, at one speed. The walk must stay this.
    fn level_way(steering: Steering, view_yaw: f32, speed: f32, seconds: f32) -> Vec2 {
        heading(steering, view_yaw) * speed * counted(seconds)
    }

    fn held(codes: &[KeyCode]) -> Steering {
        let mut keys = ButtonInput::default();
        for &code in codes {
            keys.press(code);
        }
        steering(&keys)
    }

    const RUN: [KeyCode; 2] = [KeyCode::KeyW, KeyCode::ShiftLeft];

    /// Pictures in open country. Returns the way they cover.
    fn paced(walker: &mut Walker, codes: &[KeyCode], rate: u16, seconds: f32) -> Vec2 {
        let picture = 1. / f32::from(rate);
        (0..(seconds * f32::from(rate)).round() as u32)
            .map(|_| {
                walker.pace(
                    held(codes),
                    0.,
                    ANY_VELOCITY,
                    &WalkRules::in_metres(),
                    picture,
                )
            })
            .sum()
    }

    /// Pictures over `solid`.
    fn go(walker: &mut Walker, solid: &SolidMesh, codes: &[KeyCode], rate: u16, seconds: f32) {
        let (rules, picture) = (WalkRules::in_metres(), 1. / f32::from(rate));
        for _ in 0..(seconds * f32::from(rate)).round() as u32 {
            walker.follow_keys(held(codes), 0., solid, &rules);
            let way = walker.pace(held(codes), 0., ANY_VELOCITY, &rules, picture);
            walker.step(solid, way, &rules, picture);
        }
    }

    const CROUCH: [KeyCode; 2] = [KeyCode::KeyW, CROUCH_TOO];

    /// Level ground with a roof at `height` from z = -2 to z = -4.
    fn low_passage(height: f32) -> SolidMesh {
        let mut faces = ground(0., 5., -9.).to_vec();
        faces.extend(ground(height, -2., -4.));
        faces.extend(face(-2., height, 3.));
        faces.extend(face(-4., height, 3.));
        SolidMesh::new(&faces).unwrap()
    }

    #[test]
    fn a_crouch_goes_at_a_metre_a_second_also_with_shift() {
        let solid = low_passage(1.5);
        for codes in [
            &CROUCH[..],
            &[KeyCode::KeyW, CROUCH_TOO, KeyCode::ShiftLeft],
        ] {
            let mut walker = Walker::default();
            go(&mut walker, &solid, codes, 20, 1.);
            assert!((walker.feet.z + 1.).abs() < 0.01, "{}", walker.feet);
        }
    }

    #[test]
    fn a_run_slows_down_into_the_crouch() {
        let mut walker = Walker::default();
        paced(&mut walker, &RUN, 20, 1.);
        walker.posture = Posture::Crouched;
        paced(&mut walker, &CROUCH, 20, 0.05);
        assert!((walker.velocity_m_s.length() - 3.5).abs() < 0.01);
        paced(&mut walker, &CROUCH, 20, 0.5);
        assert_eq!(walker.velocity_m_s, Vec2::new(0., -1.));
    }

    #[test]
    fn under_a_low_roof_only_a_crouch_goes_and_it_stands_up_behind_it() {
        let solid = low_passage(1.5);
        let mut upright = Walker::default();
        go(&mut upright, &solid, &[KeyCode::KeyW], 20, 5.);
        assert!(upright.feet.z > -2., "{}", upright.feet);

        let mut walker = Walker::default();
        go(&mut walker, &solid, &CROUCH, 20, 3.);
        assert!((walker.feet.z + 3.).abs() < 0.05, "{}", walker.feet);
        go(&mut walker, &solid, &[], 20, 1.);
        assert_eq!(walker.posture, Posture::Crouched, "the roof is too low");
        go(&mut walker, &solid, &[KeyCode::KeyW], 20, 0.5);
        assert_eq!(walker.posture, Posture::Crouched);
        go(&mut walker, &solid, &[KeyCode::KeyW], 20, 1.5);
        assert_eq!(walker.posture, Posture::Standing);
        assert!(walker.feet.z < -4., "{}", walker.feet);
    }

    #[test]
    fn it_stands_up_on_stairs_and_close_to_a_wall() {
        let against = |z| {
            let mut faces = ground(0., 5., -9.).to_vec();
            faces.extend(face(z, 0., 3.));
            SolidMesh::new(&faces).unwrap()
        };
        for (name, solid) in [("stairs", stairs(0.18)), ("wall", against(-1.5))] {
            let mut walker = Walker::default();
            go(&mut walker, &solid, &CROUCH, 20, 2.);
            assert!(walker.feet.z < -1., "{name}: {}", walker.feet);
            assert_eq!(walker.posture, Posture::Crouched);
            go(&mut walker, &solid, &[], 20, 0.05);
            assert_eq!(walker.posture, Posture::Standing, "{name}");
        }
    }

    #[test]
    fn a_roof_lower_than_the_crouch_stops_it() {
        let mut walker = Walker::default();
        go(&mut walker, &low_passage(1.3), &CROUCH, 20, 5.);
        assert!(walker.feet.z > -2., "{}", walker.feet);
    }

    /// Pictures from the press of a roll's key until the roll is over. Returns the seconds.
    fn roll(walker: &mut Walker, solid: &SolidMesh, steering: Steering, rate: u16) -> f32 {
        let (rules, picture) = (WalkRules::in_metres(), 1. / f32::from(rate));
        let mut seconds = 0.;
        let mut asked = Steering {
            rolls: Some(RollDirection::Forward),
            ..steering
        };
        loop {
            walker.follow_keys(asked, 0., solid, &rules);
            asked = steering;
            if !matches!(walker.posture, Posture::Rolling(_)) {
                return seconds;
            }
            let way = walker.pace(steering, 0., ANY_VELOCITY, &rules, picture);
            walker.step(solid, way, &rules, picture);
            seconds += picture;
        }
    }

    fn long() -> Steering {
        Steering {
            roll_keys: [KeyState {
                held: true,
                released: false,
            }; 4],
            ..default()
        }
    }

    #[test]
    fn a_roll_covers_its_way_and_leaves_nobody_sliding() {
        let solid = SolidMesh::new(&ground(0., 5., -20.)).unwrap();
        for rate in [20, 60, 144] {
            for (steering, way_m) in [(Steering::default(), 2.), (long(), 6.)] {
                let mut walker = Walker::default();
                paced(&mut walker, &RUN, rate, 0.5);
                roll(&mut walker, &solid, steering, rate);
                assert!((walker.feet.z + way_m).abs() < 0.01, "{}", walker.feet);
                assert_eq!(walker.posture, Posture::Standing);
                go(&mut walker, &solid, &[], rate, 0.5);
                assert!((walker.feet.z + way_m).abs() < 0.01, "{}", walker.feet);
            }
        }
    }

    #[test]
    fn a_run_goes_on_at_its_speed_after_a_roll() {
        let solid = SolidMesh::new(&ground(0., 5., -20.)).unwrap();
        let mut walker = Walker::default();
        roll(&mut walker, &solid, held(&RUN), 60);
        assert!((walker.velocity_m_s - Vec2::new(0., -4.5)).length() < 1e-4);
    }

    #[test]
    fn a_wall_ends_a_roll_before_it() {
        let mut faces = ground(0., 5., -9.).to_vec();
        faces.extend(face(-1.5, 0., 3.));
        let solid = SolidMesh::new(&faces).unwrap();
        let mut walker = Walker::default();
        let seconds = roll(&mut walker, &solid, long(), 60);
        assert!(seconds < 0.5, "{seconds}");
        assert!((walker.feet.z + 1.2).abs() < 0.02, "{}", walker.feet);
        assert_eq!(walker.posture, Posture::Standing);
    }

    #[test]
    fn a_roll_goes_up_and_down_stairs_and_stops_before_a_drop() {
        for rise in [0.18, 0.30] {
            let (solid, top) = (stairs(rise), f32::from(STEPS) * rise);
            let mut walker = Walker::default();
            roll(&mut walker, &solid, long(), 60);
            assert!((walker.feet.y - top).abs() < 0.01, "up {}", walker.feet);

            walker.feet.z = -4.;
            walker.facing = PI;
            roll(&mut walker, &solid, long(), 60);
            assert!(walker.feet.y.abs() < 0.01, "down {}", walker.feet);
        }

        let mut faces = ground(0., 5., -2.).to_vec();
        faces.extend(ground(-1., -2., -9.));
        let ledge = SolidMesh::new(&faces).unwrap();
        let mut walker = Walker::default();
        roll(&mut walker, &ledge, long(), 60);
        assert!(walker.feet.y > -0.01, "{}", walker.feet);
        assert!(walker.feet.z > -2.4, "{}", walker.feet);
    }

    #[test]
    fn under_a_roof_too_low_to_stand_a_roll_ends_in_a_crouch() {
        // The short roll ends at -2.6, below the roof.
        let solid = low_passage(1.5);
        let mut walker = Walker {
            feet: Vec3::new(0., 0., -0.6),
            ..default()
        };
        roll(&mut walker, &solid, Steering::default(), 60);
        assert_eq!(walker.posture, Posture::Crouched, "{}", walker.feet);
        go(&mut walker, &solid, &[KeyCode::KeyW], 60, 2.5);
        assert_eq!(walker.posture, Posture::Standing, "{}", walker.feet);
    }

    #[test]
    fn a_roof_lower_than_the_crouch_stops_a_roll_before_it() {
        let mut walker = Walker {
            feet: Vec3::new(0., 0., -0.6),
            ..default()
        };
        let solid = low_passage(1.2);
        roll(&mut walker, &solid, Steering::default(), 60);
        assert!(walker.feet.z > -2., "{}", walker.feet);
        // The low body's round top lets it closer to the edge than a standing one fits.
        assert_eq!(walker.posture, Posture::Crouched, "{}", walker.feet);
        go(&mut walker, &solid, &[KeyCode::KeyS], 60, 0.5);
        assert_eq!(walker.posture, Posture::Standing, "{}", walker.feet);
    }

    #[test]
    fn after_a_stopped_roll_the_next_one_waits_until_the_figure_is_out_of_it() {
        let mut faces = ground(0., 5., -9.).to_vec();
        faces.extend(face(-0.5, 0., 3.));
        let (solid, rules) = (SolidMesh::new(&faces).unwrap(), WalkRules::in_metres());
        let mut walker = Walker::default();
        roll(&mut walker, &solid, long(), 60);
        let pressed = Steering {
            rolls: Some(RollDirection::Back),
            ..default()
        };
        walker.follow_keys(pressed, 0., &solid, &rules);
        assert_eq!(walker.posture, Posture::Standing);
        walker.pace(default(), 0., ANY_VELOCITY, &rules, MELT_S);
        walker.follow_keys(pressed, 0., &solid, &rules);
        assert!(matches!(walker.posture, Posture::Rolling(_)));
    }

    #[test]
    fn a_body_is_turned_round_early_in_a_roll_back() {
        let (rules, solid) = (
            WalkRules::in_metres(),
            SolidMesh::new(&ground(0., 9., -9.)).unwrap(),
        );
        let mut walker = Walker::default();
        let back = Steering {
            rolls: Some(RollDirection::Back),
            ..default()
        };
        walker.follow_keys(back, 0., &solid, &rules);
        for _ in 0..8 {
            let way = walker.pace(default(), 0., ANY_VELOCITY, &rules, 1. / 60.);
            walker.step(&solid, way, &rules, 1. / 60.);
        }
        assert!(walker.feet.z > 0.4, "{}", walker.feet);
        assert!(turn_between(walker.facing, PI).abs() < 0.01);
    }

    /// Jumps once and goes on until the feet stand. Returns for how long they were in the air, up to
    /// one picture more, and how high they came.
    fn jump(walker: &mut Walker, solid: &SolidMesh, steering: Steering, rate: u16) -> (f32, f32) {
        jump_by(&WalkRules::in_metres(), walker, solid, steering, rate)
    }

    /// A jump that lasts longer hangs in the air for good.
    const NEVER_LANDS_S: f32 = 5.;

    fn jump_by(
        rules: &WalkRules,
        walker: &mut Walker,
        solid: &SolidMesh,
        steering: Steering,
        rate: u16,
    ) -> (f32, f32) {
        let picture = 1. / f32::from(rate);
        let (from_m, mut seconds, mut height_m) = (walker.feet.y, 0., 0_f32);
        let mut asked = Steering {
            jumps: true,
            ..steering
        };
        loop {
            walker.follow_keys(asked, 0., solid, rules);
            asked = steering;
            if !matches!(walker.posture, Posture::InTheAir(_)) || seconds > NEVER_LANDS_S {
                return (seconds, height_m);
            }
            let way = walker.pace(steering, 0., ANY_VELOCITY, rules, picture);
            walker.step(solid, way, rules, picture);
            seconds += picture;
            height_m = height_m.max(walker.feet.y - from_m);
        }
    }

    fn yard_with(more: &[[[Vec3; 3]; 2]]) -> SolidMesh {
        let faces = [&[ground(0., 5., -9.)], more].concat().concat();
        SolidMesh::new(&faces).unwrap()
    }

    fn running() -> Walker {
        Walker {
            velocity_m_s: Vec2::NEG_Y * 4.5,
            ..default()
        }
    }

    #[test]
    fn a_jump_is_as_high_as_long_and_as_far_at_every_picture_rate() {
        let paces: [(f32, &[KeyCode]); 3] = [(0., &[]), (1.4, &[KeyCode::KeyW]), (4.5, &RUN)];
        for rate in [20, 60, 144] {
            for (pace_m_s, codes) in paces {
                let mut walker = Walker {
                    velocity_m_s: Vec2::NEG_Y * pace_m_s,
                    ..default()
                };
                let (seconds, height_m) = jump(&mut walker, &yard_with(&[]), held(codes), rate);
                let at = format!("{pace_m_s} m/s at {rate}: {}", walker.feet);
                // One picture may miss the highest point by half its time.
                assert!((0.675..0.681).contains(&height_m), "{at}, {height_m} high");
                let picture = 1. / f32::from(rate);
                let late_s = seconds - 0.74;
                assert!(
                    late_s > -0.001 && late_s < picture + 0.001,
                    "{at}, {seconds} s"
                );
                // The rest of the last picture is walked.
                assert!((walker.feet.z + pace_m_s * seconds).abs() < 0.01, "{at}");
                assert!(walker.feet.y.abs() < 0.01, "{at}");
                assert_eq!(walker.posture, Posture::Standing, "{at}");
            }
        }
    }

    #[test]
    fn the_keys_bend_a_running_jump_but_do_not_turn_it_round() {
        for rate in [20, 60, 144] {
            let mut back = running();
            jump(&mut back, &yard_with(&[]), held(&[KeyCode::KeyS]), rate);
            // 3.33 m less half of 3 m/s2 for 0.74 s.
            assert!((back.feet.z + 2.51).abs() < 0.12, "{rate}: {}", back.feet);
            let mut aside = running();
            jump(&mut aside, &yard_with(&[]), held(&[KeyCode::KeyD]), rate);
            assert!((aside.feet.x - 0.58).abs() < 0.12, "{rate}: {}", aside.feet);
            assert!(aside.feet.z < -2.6, "{rate}: {}", aside.feet);
        }
    }

    #[test]
    fn whoever_jumps_into_a_cleft_where_nobody_can_stand_is_put_back() {
        // Two faces of 60 degrees that meet 1.7 m below the take-off's edge.
        let (near, far, low) = (-1., -3., -1.732);
        let leaf = |a: [f32; 2], b: [f32; 2]| {
            let at = |x: f32, [y, z]: [f32; 2]| Vec3::new(x, y, z);
            [
                [at(-5., a), at(5., a), at(5., b)],
                [at(-5., a), at(5., b), at(-5., b)],
            ]
        };
        let faces = [
            ground(0., 5., near),
            leaf([0., near], [low, -2.]),
            leaf([low, -2.], [0., far]),
        ];
        let solid = SolidMesh::new(&faces.concat()).unwrap();
        for rate in [20, 60, 144] {
            let mut walker = Walker {
                velocity_m_s: Vec2::NEG_Y * 2.7,
                ..default()
            };
            let (seconds, _) = jump(&mut walker, &solid, default(), rate);
            assert!(seconds < 2., "{rate}: {}", walker.feet);
            assert_eq!(walker.feet, Vec3::ZERO, "{rate}");
        }
    }

    #[test]
    fn from_standing_before_it_a_jump_leads_onto_a_bench() {
        let bench = [face(-0.5, 0., 0.45), ground(0.45, -0.5, -3.)];
        let mut walker = Walker::default();
        let solid = yard_with(&bench);
        go(&mut walker, &solid, &[KeyCode::KeyW], 60, 1.);
        assert!(walker.feet.y < 0.01, "it is too high to walk onto");
        jump(&mut walker, &solid, held(&[KeyCode::KeyW]), 60);
        assert!((walker.feet.y - 0.45).abs() < 0.01, "{}", walker.feet);
    }

    #[test]
    fn a_roof_ends_the_rise_and_the_fall_begins_there() {
        let mut walker = Walker::default();
        let low = yard_with(&[ground(2., 5., -9.)]);
        let (seconds, height_m) = jump(&mut walker, &low, default(), 60);
        assert!((0.2..0.27).contains(&height_m), "{height_m}");
        assert!(seconds < 0.4, "{seconds}");
        assert!(walker.feet.y.abs() < 0.01, "{}", walker.feet);
    }

    #[test]
    fn a_wall_stops_a_jump_and_takes_its_speed() {
        let mut walker = running();
        let wall = yard_with(&[face(-1.5, 0., 4.)]);
        jump(&mut walker, &wall, default(), 60);
        assert!((walker.feet.z + 1.2).abs() < 0.02, "{}", walker.feet);
        assert!(
            walker.velocity_m_s.length() < 0.01,
            "{}",
            walker.velocity_m_s
        );
    }

    #[test]
    fn whoever_stands_in_touch_with_a_wall_jumps_away_from_it() {
        let wall = yard_with(&[face(-1.5, 0., 4.)]);
        let away = [KeyCode::KeyS];
        for rate in [20, 60, 144] {
            // Just free of the wall and up to 0.3 mm in it.
            for hundredths_mm in 0_u8..=30 {
                let start = Vec3::NEG_Z * (1.2 + f32::from(hundredths_mm) * 1e-5);
                let mut walker = Walker {
                    feet: start,
                    ..default()
                };
                jump(&mut walker, &wall, held(&away), rate);
                go(&mut walker, &wall, &away, rate, 0.5);
                assert!(walker.feet.z > -0.7, "{rate}, {start}: {}", walker.feet);
            }
        }
    }

    /// A floor in the city that rises by `slope` towards `uphill`, and a wall to the east, `off` the
    /// middle of the floor and leaning away by `lean`. All in small triangles.
    fn slope_beside_a_wall(at: Vec3, slope: f32, uphill: Vec2, off: f32, lean: f32) -> SolidMesh {
        let floor = |east: i8, south: i8| {
            let level = Vec2::new(f32::from(east), f32::from(south)) * 3.;
            at + Vec3::new(level.x, level.dot(uphill) * slope.tan(), level.y)
        };
        let wall = |up: i8, south: i8| {
            let up = f32::from(up) * 3.;
            at + Vec3::new(off + up * lean.tan(), up, f32::from(south) * 3.)
        };
        let cells = (-5..5).flat_map(|i| (-5..5).map(move |k| (i, k)));
        let faces: Vec<_> = cells
            .flat_map(|(i, k)| {
                let of = |p: &dyn Fn(i8, i8) -> Vec3| {
                    quad(p(i, k), p(i + 1, k), p(i + 1, k + 1), p(i, k + 1))
                };
                [of(&floor), of(&wall)].concat()
            })
            .collect();
        SolidMesh::new(&faces).unwrap()
    }

    fn rules_in_the_city() -> WalkRules {
        WalkRules {
            scale: PeopleScale::of(3.),
            ..WalkRules::trial()
        }
    }

    /// A known limit of `gt_collision`: beside a wall, over a slope, a body may hang before it lands.
    /// Of these 7,200 starts before the rim repair, three were late without a key and eleven with S.
    /// One hung until the return to take-off. No other key or level floor had a late landing.
    #[test]
    fn beside_a_wall_a_jump_lands_in_time_but_for_a_few_on_slopes() {
        const MOST_LATE: usize = 14;
        let rules = rules_in_the_city();
        let (height, time) = (rules.jump.height_m, rules.jump.seconds);
        let (rise, fall) = (4. * height / time, 8. * height / time.powi(2));
        // Such a landing is rare and hangs on the last digits, so each is tried at many places.
        let places = (0_u8..8).map(|place| {
            let on = f32::from(place);
            (
                Vec3::new(on * 119. - 420., 1600., 900. - on * 83.),
                on * 0.043,
            )
        });
        let keys: [&[KeyCode]; 5] = [
            &[],
            &[KeyCode::KeyS],
            &[KeyCode::KeyD],
            &[KeyCode::KeyD, KeyCode::KeyW],
            &[KeyCode::KeyA],
        ];
        let (mut late, mut put_back) = (Vec::new(), 0);
        for degrees in [0_f32, 10., 30.] {
            for codes in keys {
                let floors = [Vec2::NEG_Y, Vec2::Y, Vec2::X, Vec2::NEG_X].into_iter();
                for (uphill, (at, farther)) in
                    floors.flat_map(|uphill| places.clone().map(move |place| (uphill, place)))
                {
                    for (lean, gap) in [(0_f32, 0.02), (0., 0.3), (5., 0.1), (20., 0.1), (35., 0.1)]
                    {
                        // The round foot of 0.9 beside the leaning face, over the slope.
                        let off = 1.2 / lean.to_radians().cos() + gap + farther;
                        let slope = degrees.to_radians();
                        let solid = slope_beside_a_wall(at, slope, uphill, off, lean.to_radians());
                        for rate in [20, 60, 144] {
                            let mut walker = Walker {
                                feet: solid
                                    .step(at, Vec2::ZERO, rules.body(), rules.limits())
                                    .feet,
                                velocity_m_s: Vec2::X * 1.4,
                                ..default()
                            };
                            let start = walker.feet;
                            let (seconds, _) =
                                jump_by(&rules, &mut walker, &solid, held(codes), rate);
                            // So long takes the fall to where the feet came down, and a picture more.
                            let higher = rules.scale.real(walker.feet.y - start.y);
                            let due = (rise + (rise * rise - 2. * fall * higher).max(0.).sqrt())
                                / fall
                                + 1. / f32::from(rate);
                            let late_s = seconds - due;
                            put_back += u8::from(walker.feet == start);
                            if late_s > 0.03 {
                                let case = format!(
                                    "{degrees} degrees, {codes:?}, uphill {uphill}, {at}, lean {lean}, \
                                     {rate} a second: {late_s} s"
                                );
                                let is_known = codes.is_empty() || codes == [KeyCode::KeyS];
                                assert!(degrees > 0. && is_known, "{case}");
                                println!("{case}");
                                late.push(late_s);
                            }
                        }
                    }
                }
            }
        }
        println!(
            "Wall landings over 30 ms late: {}, put back: {put_back}",
            late.len()
        );
        assert!(late.len() <= MOST_LATE && put_back <= 1, "{late:#?}");
    }

    #[test]
    fn whoever_hangs_over_a_slope_stands_again_after_little_more_than_two_seconds() {
        use KeyCode::{KeyA, KeyD, KeyS, KeyW};
        let rules = rules_in_the_city();
        let at = Vec3::new(175., 1600., 485.);
        let solid = slope_beside_a_wall(at, 10_f32.to_radians(), Vec2::NEG_Y, 1.435, 0.);
        let start = Walker {
            feet: solid
                .step(at, Vec2::ZERO, rules.body(), rules.limits())
                .feet,
            velocity_m_s: Vec2::X * 1.4,
            ..default()
        };
        let mut without_a_key = start;
        let (seconds, _) = jump_by(&rules, &mut without_a_key, &solid, default(), 20);
        assert!((2.05..2.2).contains(&seconds), "without a key: {seconds} s");
        assert_eq!(without_a_key.feet, start.feet);
        let ways: [&[KeyCode]; 8] = [
            &[KeyW],
            &[KeyW, KeyD],
            &[KeyD],
            &[KeyD, KeyS],
            &[KeyS],
            &[KeyS, KeyA],
            &[KeyA],
            &[KeyA, KeyW],
        ];
        for codes in ways {
            let mut walker = start;
            let up = Steering {
                jumps: true,
                ..default()
            };
            walker.follow_keys(up, 0., &solid, &rules);
            // The landing was due after 0.74 s. Some keys lead to the ground at once, others do not.
            for picture in 0..43 {
                let keys = if picture < 20 { default() } else { held(codes) };
                if picture == 20 {
                    let hangs = matches!(walker.posture, Posture::InTheAir(_));
                    assert!(hangs, "it landed by itself, so this proves nothing");
                }
                walker.follow_keys(keys, 0., &solid, &rules);
                let way = walker.pace(keys, 0., ANY_VELOCITY, &rules, 0.05);
                walker.step(&solid, way, &rules, 0.05);
            }
            let stands = matches!(walker.posture, Posture::Standing);
            assert!(stands, "{codes:?}: {:?}", walker.posture);
        }
    }

    #[test]
    fn whoever_is_crouched_or_in_a_roll_does_not_jump() {
        let (solid, rules) = (yard_with(&[]), WalkRules::in_metres());
        let jumps = Steering {
            jumps: true,
            ..default()
        };
        let mut walker = Walker::default();
        let crouched = Steering {
            crouches: true,
            ..jumps
        };
        walker.follow_keys(crouched, 0., &solid, &rules);
        assert_eq!(walker.posture, Posture::Crouched);

        let rolls = Steering {
            rolls: Some(RollDirection::Forward),
            ..default()
        };
        let mut walker = Walker::default();
        walker.follow_keys(rolls, 0., &solid, &rules);
        walker.follow_keys(jumps, 0., &solid, &rules);
        assert!(matches!(walker.posture, Posture::Rolling(_)));
    }

    #[test]
    fn a_crouch_and_a_roll_wait_for_the_ground() {
        let (solid, rules) = (yard_with(&[]), WalkRules::in_metres());
        let mut walker = Walker::default();
        let crouches = Steering {
            crouches: true,
            ..default()
        };
        let mut asked = Steering {
            jumps: true,
            ..default()
        };
        for _ in 0..40 {
            walker.follow_keys(asked, 0., &solid, &rules);
            asked = crouches;
            walker.pace(asked, 0., ANY_VELOCITY, &rules, 1. / 60.);
            walker.step(&solid, Vec2::ZERO, &rules, 1. / 60.);
            assert!(matches!(walker.posture, Posture::InTheAir(_)));
        }
        go(&mut walker, &solid, &[KeyCode::AltLeft], 60, 0.2);
        assert_eq!(walker.posture, Posture::Crouched);

        let mut walker = Walker::default();
        let mut asked = Steering {
            jumps: true,
            ..default()
        };
        let mut pressed = Some(RollDirection::Back);
        while !matches!(walker.posture, Posture::Rolling(_)) {
            walker.follow_keys(asked, 0., &solid, &rules);
            asked = Steering {
                rolls: pressed.take(),
                ..default()
            };
            walker.pace(asked, 0., ANY_VELOCITY, &rules, 1. / 60.);
            walker.step(&solid, Vec2::ZERO, &rules, 1. / 60.);
            assert_ne!(walker.posture, Posture::Standing, "the roll was forgotten");
        }
        assert!(walker.feet.y.abs() < 0.01, "{}", walker.feet);
    }

    /// A terrace that ends at -1, over a yard this much lower.
    fn terrace(drop_m: f32) -> SolidMesh {
        let faces = [ground(0., 5., -1.), ground(-drop_m, 5., -9.)].concat();
        SolidMesh::new(&faces).unwrap()
    }

    #[test]
    fn falls_after_a_jump_reach_the_lower_street_even_beyond_three_metres() {
        for drop in [2., 3.2, 12., 40.] {
            let faces = [ground(0., 5., -1.), ground(-drop, 5., -40.)].concat();
            let solid = SolidMesh::new(&faces).unwrap();
            for rate in [20, 60, 144] {
                let mut walker = running();
                let (seconds, height) = jump(&mut walker, &solid, held(&RUN), rate);
                assert_eq!(
                    matches!(walker.posture, Posture::Rolling(_)),
                    drop + 0.68 >= 5.
                );
                assert!(
                    !matches!(walker.posture, Posture::InTheAir(_)),
                    "{rate} Hz, {drop} m"
                );
                assert!((walker.feet.y + drop).abs() < 0.01, "{walker:?}");
                assert!(walker.feet.z < -3. && walker.velocity_m_s.y < -4.);
                assert!((height - 0.68).abs() < 0.01);
                let gravity = 8. * 0.68 / 0.74_f32.powi(2);
                let flight = 0.37 + (2. * (drop + 0.68) / gravity).sqrt();
                assert!((seconds - flight).abs() <= 1. / f32::from(rate) + 0.001);
            }
        }
    }

    #[test]
    fn falls_trigger_a_forward_roll_from_five_metres_including_the_apex() {
        for rate in [20, 60, 144] {
            for drop in [4.99, 5., 5.01, 8.] {
                let solid = terrace(drop);
                let mut walker = Walker::default();
                let mut left = false;
                for _ in 0..rate * 4 {
                    go(
                        &mut walker,
                        &solid,
                        &[KeyCode::KeyW],
                        rate,
                        1. / f32::from(rate),
                    );
                    if matches!(walker.posture, Posture::InTheAir(_)) {
                        left = true;
                    } else if left {
                        break;
                    }
                }
                assert!(
                    left && (walker.feet.y + drop).abs() < 0.001,
                    "{drop} m at {rate} Hz: {walker:?}"
                );
                assert_eq!(
                    matches!(walker.posture, Posture::Rolling(_)),
                    drop >= 5.,
                    "{drop} m at {rate} Hz"
                );
                let landed = walker.feet;
                go(&mut walker, &solid, &[], rate, 0.75);
                assert_eq!(walker.posture, Posture::Standing);
                if drop >= 5. {
                    assert!((landed.z - walker.feet.z - 2.).abs() < 0.1);
                    assert!((landed.x - walker.feet.x).abs() < 0.001);
                }
            }
        }
    }

    #[test]
    fn falls_count_the_jump_apex_and_the_roll_stops_at_stone() {
        for rate in [20, 60, 144] {
            for (drop, rolls) in [(4.31, false), (4.32, true), (4.33, true)] {
                let mut walker = running();
                jump(&mut walker, &terrace(drop), held(&RUN), rate);
                assert_eq!(
                    matches!(walker.posture, Posture::Rolling(_)),
                    rolls,
                    "{walker:?}"
                );
            }
            let solid = SolidMesh::new(
                &[
                    ground(0., 5., -1.),
                    ground(-6., 5., -16.),
                    face(-3.75, -6., -3.),
                ]
                .concat(),
            )
            .unwrap();
            let mut walker = Walker::default();
            go(&mut walker, &solid, &[KeyCode::KeyW], rate, 3.);
            assert!((walker.feet.y + 6.).abs() < 0.001);
            assert!((-3.46..-3.4).contains(&walker.feet.z), "{walker:?}");
            assert_eq!(walker.posture, Posture::Standing);
        }
    }

    #[test]
    fn a_normal_fall_is_not_taken_for_hanging() {
        for rate in [20, 60, 144] {
            for pace_m_s in [1.4, 4.5] {
                let mut walker = Walker {
                    velocity_m_s: Vec2::NEG_Y * pace_m_s,
                    feet: Vec3::NEG_Z * 0.6,
                    ..default()
                };
                let (seconds, _) = jump(&mut walker, &terrace(2.99), default(), rate);
                assert!(
                    (walker.feet.y + 2.99).abs() < 0.01,
                    "{rate}: {}",
                    walker.feet
                );
                assert!((1.2..1.3).contains(&seconds), "{rate}: {seconds} s");
            }
        }
    }

    /// A round foot can rest on the lip with its middle already past it. Check the actual contact
    /// against the edge at y = 0, z = -1, then walk out under the same controls as on level ground.
    fn walk_off_the_lip(
        walker: &mut Walker,
        solid: &SolidMesh,
        drop_m: f32,
        rate: u16,
        case: &str,
    ) {
        let feet = walker.feet;
        let radius = WalkRules::in_metres().body().radius_m;
        let to_edge = (feet.y + radius).hypot(feet.z + 1.);
        assert!(
            feet.z < -1. && feet.y >= -radius && (to_edge - radius).abs() < 0.005,
            "unsupported: {case}"
        );

        go(walker, solid, &[KeyCode::KeyW], rate, 0.6);
        assert!(
            walker.feet.z < feet.z - 0.4,
            "no progress from {case}: {}",
            walker.feet
        );
        assert!(
            (walker.feet.y + drop_m).abs() < 0.01,
            "still on the lip after {case}: {}",
            walker.feet
        );
    }

    /// At each height, start 1–28 cm past the rim at three picture rates. Only a low lip can
    /// support the foot with a walkable step down to the lower floor.
    #[test]
    fn whoever_comes_down_on_a_rim_can_walk_off_or_lands_below() {
        use KeyCode::{KeyD, KeyS, KeyW, ShiftLeft};
        let rules = WalkRules::in_metres();
        let ways: [(&[KeyCode], f32); 5] = [
            (&[], rules.walk_m_s),
            (&[KeyD], rules.walk_m_s),
            (&[KeyD, ShiftLeft], rules.run_m_s),
            (&[KeyD, KeyS], rules.walk_m_s),
            (&[KeyD, KeyW], rules.walk_m_s),
        ];
        for drop_m in [0.30, 0.45, 1., 2., 2.9] {
            let solid = long_terrace(drop_m);
            for (codes, pace_m_s) in ways {
                let (mut advanced, mut on_lip) = (0, 0);
                for cm in 1_u8..=28 {
                    for rate in [20, 60, 144] {
                        let start = Vec3::new(-4.9, 0., -1. - f32::from(cm) * 0.01);
                        let mut walker = Walker {
                            feet: start,
                            velocity_m_s: Vec2::X * pace_m_s,
                            ..default()
                        };
                        let (seconds, _) = jump_by(&rules, &mut walker, &solid, held(codes), rate);
                        let feet = walker.feet;
                        let case = format!(
                            "{drop_m} m, {cm} cm past, {codes:?}, {rate}: {feet} after {seconds} s"
                        );
                        assert_eq!(walker.posture, Posture::Standing, "{case}");
                        // Even a diagonal jump must advance along the edge and cover a walking jump.
                        assert!(
                            feet.x > start.x + 0.7 && feet.xz().distance(start.xz()) > 0.9,
                            "{case}"
                        );
                        if codes.contains(&KeyS) {
                            assert!(feet.z > -1. && feet.y.abs() < 0.01, "{case}");
                        } else if (feet.y + drop_m).abs() < 0.01 {
                            assert!(feet.z < -1., "{case}");
                        } else {
                            assert!(drop_m <= 0.45 && !codes.contains(&KeyW), "{case}");
                            walk_off_the_lip(&mut walker, &solid, drop_m, rate, &case);
                            on_lip += 1;
                        }
                        advanced += 1;
                    }
                }
                println!(
                    "Rim {drop_m} m, {codes:?}: {advanced} advanced, {on_lip} walked off the lip"
                );
            }
        }
    }

    /// As `terrace`, long enough for a run along its rim.
    fn long_terrace(drop_m: f32) -> SolidMesh {
        let long = |[[a, b, c], [d, e, f]]: [[Vec3; 3]; 2]| {
            let stretched = |at: Vec3| at.with_x(at.x * 4.);
            [[a, b, c].map(stretched), [d, e, f].map(stretched)]
        };
        let faces = [ground(0., 5., -1.), ground(-drop_m, 5., -9.)]
            .map(long)
            .concat();
        SolidMesh::new(&faces).unwrap()
    }

    #[test]
    fn falls_without_a_floor_continue_after_the_original_jump_timeout() {
        let island = SolidMesh::new(&ground(0., 5., -1.)).unwrap();
        for rate in [20, 60, 144] {
            for jumped in [false, true] {
                let mut walker = running();
                if jumped {
                    walker.follow_keys(
                        Steering {
                            jumps: true,
                            ..default()
                        },
                        0.,
                        &island,
                        &WalkRules::in_metres(),
                    );
                }
                go(&mut walker, &island, &RUN, rate, 4.);
                assert!(matches!(walker.posture, Posture::InTheAir(_)), "{walker:?}");
                assert!(walker.feet.y < -55. && walker.feet.z < -16.);
                let before = walker.feet;
                go(&mut walker, &island, &RUN, rate, 1.);
                assert!(walker.feet.is_finite() && walker.feet.y < before.y - 20.);
            }
        }
    }

    #[test]
    fn what_holds_the_play_holds_a_jump_with_its_speed() {
        let (solid, rules) = (yard_with(&[]), WalkRules::in_metres());
        let mut walker = running();
        let asked = Steering {
            jumps: true,
            ..default()
        };
        walker.follow_keys(asked, 0., &solid, &rules);
        let way = walker.pace(default(), 0., ANY_VELOCITY, &rules, 0.1);
        walker.step(&solid, way, &rules, 0.1);
        let before = (walker.posture, walker.velocity_m_s);
        walker.halt();
        assert_eq!((walker.posture, walker.velocity_m_s), before);
        assert_eq!(walker.flown_up_m, 0.);
    }

    fn quad(a: Vec3, b: Vec3, c: Vec3, d: Vec3) -> [[Vec3; 3]; 2] {
        [[a, b, c], [a, c, d]]
    }

    /// Level ground 10 m wide from `south` to `north`, at height `y`.
    fn ground(y: f32, south: f32, north: f32) -> [[Vec3; 3]; 2] {
        let p = Vec3::new;
        quad(
            p(-5., y, south),
            p(5., y, south),
            p(5., y, north),
            p(-5., y, north),
        )
    }

    /// An upright face 10 m wide at `z`, from `low` to `high`.
    fn face(z: f32, low: f32, high: f32) -> [[Vec3; 3]; 2] {
        let p = Vec3::new;
        quad(
            p(-5., low, z),
            p(5., low, z),
            p(5., high, z),
            p(-5., high, z),
        )
    }

    const STEPS: u8 = 6;
    const TREAD_M: f32 = 0.4;

    /// Six steps of `rise` up to the north, from z = -1.
    fn stairs(rise: f32) -> SolidMesh {
        let mut faces = ground(0., 12., -1.).to_vec();
        for step in 0..STEPS {
            let (z, low) = (-1. - f32::from(step) * TREAD_M, f32::from(step) * rise);
            faces.extend(face(z, low, low + rise));
            faces.extend(ground(low + rise, z, z - TREAD_M));
        }
        let top = -1. - f32::from(STEPS) * TREAD_M;
        faces.extend(ground(f32::from(STEPS) * rise, top, -20.));
        SolidMesh::new(&faces).unwrap()
    }

    #[test]
    fn without_shift_the_pace_is_the_walks_in_every_picture() {
        for rate in [20_u16, 30, 200] {
            let picture = 1. / f32::from(rate);
            let mut walker = Walker::default();
            for codes in [
                &[KeyCode::KeyW][..],
                &[KeyCode::KeyW, KeyCode::KeyD],
                &[KeyCode::KeyS],
                &[],
                &[KeyCode::KeyA],
            ] {
                let way = walker.pace(
                    held(codes),
                    0.3,
                    ANY_VELOCITY,
                    &WalkRules::in_metres(),
                    picture,
                );
                let expected = level_way(held(codes), 0.3, 1.4, picture);
                assert!(way.distance(expected) < 1e-6, "{codes:?}: {way} {expected}");
                if codes.is_empty() {
                    assert_eq!((way, walker.velocity_m_s), (Vec2::ZERO, Vec2::ZERO));
                }
            }
        }
    }

    #[test]
    fn a_run_starts_at_the_walks_pace_and_gains_softly() {
        let mut walker = Walker::default();
        paced(&mut walker, &RUN, 20, 0.05);
        assert!((walker.velocity_m_s.length() - 2.15).abs() < 0.01);
        paced(&mut walker, &RUN, 20, 0.2);
        assert_eq!(walker.velocity_m_s, Vec2::new(0., -4.5));
    }

    #[test]
    fn the_run_leads_to_one_place_at_every_picture_rate() {
        let after_two_seconds = |rate: u16| {
            let mut walker = Walker::default();
            paced(&mut walker, &RUN, rate, 1.)
                + paced(
                    &mut walker,
                    &[KeyCode::KeyD, KeyCode::ShiftRight],
                    rate,
                    0.5,
                )
                + paced(&mut walker, &[], rate, 0.5)
        };
        let slow = after_two_seconds(20);
        assert!(slow.x > 1.5 && slow.y < -4., "{slow}");
        for rate in [30, 200] {
            let way = after_two_seconds(rate);
            assert!(way.distance(slow) < 0.03, "{rate} pictures: {way} {slow}");
        }
    }

    #[test]
    fn letting_go_of_a_run_brakes_on_half_a_metre() {
        for rate in [20, 30, 200] {
            let mut walker = Walker::default();
            paced(&mut walker, &RUN, rate, 1.);
            let way = paced(&mut walker, &[], rate, 0.5);
            assert!((way.y + 0.457).abs() < 0.005, "{rate} pictures: {way}");
            assert_eq!(walker.velocity_m_s, Vec2::ZERO);
        }
    }

    #[test]
    fn letting_go_of_shift_slows_down_to_the_walk() {
        let mut walker = Walker::default();
        paced(&mut walker, &RUN, 20, 1.);
        paced(&mut walker, &[KeyCode::KeyW], 20, 0.05);
        assert!((walker.velocity_m_s.length() - 3.5).abs() < 0.01);
        paced(&mut walker, &[KeyCode::KeyW], 20, 0.5);
        assert_eq!(walker.velocity_m_s, Vec2::new(0., -1.4));
    }

    #[test]
    fn a_new_direction_bends_the_way_of_a_run() {
        let mut walker = Walker::default();
        paced(&mut walker, &RUN, 20, 1.);
        paced(&mut walker, &[KeyCode::KeyD, KeyCode::ShiftLeft], 20, 0.1);
        let bent = walker.velocity_m_s;
        assert!(bent.x > 0.5 && bent.y < -2., "{bent}");
    }

    #[test]
    fn turning_back_brakes_first_and_then_runs() {
        let mut walker = Walker::default();
        paced(&mut walker, &RUN, 200, 1.);
        let back = [KeyCode::KeyS, KeyCode::ShiftLeft];
        let (mut at, mut farthest) = (0_f32, 0_f32);
        for _ in 0..200 {
            at += paced(&mut walker, &back, 200, 0.005).y;
            farthest = farthest.min(at);
        }
        assert!((farthest + 0.457).abs() < 0.02, "{farthest}");
        assert_eq!(walker.velocity_m_s, Vec2::new(0., 4.5));
    }

    #[test]
    fn a_run_does_not_pass_a_wall_of_a_centimetre() {
        let mut faces = ground(0., 5., -5.).to_vec();
        faces.extend(face(-1., 0., 5.));
        faces.extend(face(-1.01, 0., 5.));
        let wall = SolidMesh::new(&faces).unwrap();
        let mut walker = Walker::default();
        go(&mut walker, &wall, &RUN, 4, 3.);
        assert!((walker.feet.z + 0.70).abs() < 0.02, "{}", walker.feet);
        assert!(walker.velocity_m_s.length() < 0.05);
    }

    #[test]
    fn a_run_follows_steps_up_and_down() {
        for rise in [0.18, 0.30] {
            let solid = stairs(rise);
            let mut walker = Walker::default();
            go(&mut walker, &solid, &RUN, 30, 1.5);
            let top = f32::from(STEPS) * rise;
            assert!(
                (walker.feet.y - top).abs() < 0.01,
                "{rise}: {}",
                walker.feet
            );
            assert!(walker.feet.z < -4., "{rise}: {}", walker.feet);
            go(
                &mut walker,
                &solid,
                &[KeyCode::KeyS, KeyCode::ShiftLeft],
                30,
                2.,
            );
            assert!(walker.feet.y.abs() < 0.01, "{rise}: {}", walker.feet);
            assert!(walker.feet.z > -1., "{rise}: {}", walker.feet);
        }
    }

    #[test]
    fn falls_start_without_space_at_a_clear_edge_but_never_on_an_ordinary_step() {
        for drop in [0.35, 0.45, 0.5, 4.62, 12.] {
            let ledge =
                SolidMesh::new(&[ground(0., 5., -2.), ground(-drop, -2., -30.)].concat()).unwrap();
            for codes in [&RUN[..], &[KeyCode::KeyW]] {
                for rate in [20, 60, 144] {
                    let mut walker = Walker::default();
                    let mut airborne = false;
                    for _ in 0..4 * rate {
                        let before = walker.feet;
                        go(&mut walker, &ledge, codes, rate, 1. / f32::from(rate));
                        airborne |= matches!(walker.posture, Posture::InTheAir(_));
                        assert!(
                            walker.feet.y <= before.y + 0.001,
                            "a walk-off cannot launch upwards"
                        );
                        assert!(walker.feet.z <= before.z + 0.001, "sent back to the ledge");
                    }
                    assert_eq!(airborne, drop > 0.40, "{drop} m, {rate} Hz, {codes:?}");
                    assert_eq!(walker.posture, Posture::Standing);
                    assert!(
                        (walker.feet.y + drop).abs() < 0.01 && walker.feet.z < -5.,
                        "{walker:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn falls_keep_going_when_w_is_released_just_past_a_lip() {
        let steep = 12. / 3_f32.sqrt();
        for slope in [0., steep] {
            let mut faces = ground(0., 5., -1.).to_vec();
            faces.extend(quad(
                Vec3::new(-5., 0., -1.),
                Vec3::new(5., 0., -1.),
                Vec3::new(5., -12., -1. - slope),
                Vec3::new(-5., -12., -1. - slope),
            ));
            faces.extend(ground(-12., -1. - slope, -30.));
            let solid = SolidMesh::new(&faces).unwrap();
            for rate in [20, 60, 144] {
                for past in [0.10, 0.20, 0.29] {
                    let mut walker = Walker::default();
                    let case = format!("{rate} Hz, {past} m past, slope length {slope}");
                    for _ in 0..rate * 2 {
                        go(
                            &mut walker,
                            &solid,
                            &[KeyCode::KeyW],
                            rate,
                            1. / f32::from(rate),
                        );
                        if walker.feet.z < -1. - past {
                            break;
                        }
                    }
                    assert!(walker.feet.z < -1. - past, "{case}: {walker:?}");
                    go(&mut walker, &solid, &[], rate, 3.);
                    if walker.feet.y > -1. {
                        // On a steep bank a round sole can still touch the lip.
                        // Prove actual contact, then walk off without jumping.
                        assert!(slope > 0., "{case}: {walker:?}");
                        let rules = WalkRules::in_metres();
                        let sole = walker.feet + Vec3::Y * rules.body().radius_m;
                        let distance = sole.distance(Vec3::NEG_Z);
                        assert!((distance - rules.body().radius_m).abs() < 0.002, "{case}");
                        let step =
                            solid.step(walker.feet, Vec2::ZERO, rules.body(), rules.limits());
                        assert!(!step.blocked, "{case}: {walker:?}");
                        go(&mut walker, &solid, &[KeyCode::KeyW], rate, 0.5);
                        go(&mut walker, &solid, &[], rate, 3.);
                    }
                    assert!((walker.feet.y + 12.).abs() < 0.01, "{case}: {walker:?}");
                    assert_eq!(walker.posture, Posture::Standing);
                }
            }
        }
    }

    #[test]
    fn falls_off_an_oblique_edge_continue_when_the_keys_are_released() {
        let wide = |point: Vec3| point.with_x(point.x * 4.);
        let faces = [ground(0., 5., -1.), ground(-12., -1., -30.)]
            .concat()
            .into_iter()
            .map(|face| face.map(wide))
            .collect::<Vec<_>>();
        let solid = SolidMesh::new(&faces).unwrap();
        let rules = WalkRules::in_metres();
        for rate in [20, 60, 144] {
            let dt = 1. / f32::from(rate);
            for angle in [60_f32, 70., 80.] {
                for past in [0.1, 0.2] {
                    let mut walker = Walker {
                        feet: Vec3::NEG_Z * 0.95,
                        ..default()
                    };
                    for _ in 0..rate * 2 {
                        let yaw = angle.to_radians();
                        walker.follow_keys(forward(), yaw, &solid, &rules);
                        let way = walker.pace(forward(), yaw, ANY_VELOCITY, &rules, dt);
                        walker.step(&solid, way, &rules, dt);
                        if walker.feet.z < -1. - past {
                            break;
                        }
                    }
                    go(&mut walker, &solid, &[], rate, 3.);
                    assert!(
                        (walker.feet.y + 12.).abs() < 0.01,
                        "{rate} Hz, {angle} degrees, {past} m: {walker:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn falls_require_an_open_path_to_the_gap() {
        let wall = SolidMesh::new(&[ground(0., 5., -1.), face(-1.38, -12., 3.)].concat()).unwrap();
        for rate in [20, 60, 144] {
            let mut walker = Walker::default();
            for _ in 0..rate * 2 {
                go(
                    &mut walker,
                    &wall,
                    &[KeyCode::KeyW],
                    rate,
                    1. / f32::from(rate),
                );
                assert!(
                    walker.feet.z >= -1.081 && walker.feet.y.abs() < 0.01,
                    "{walker:?}"
                );
                assert_eq!(walker.posture, Posture::Standing);
            }
        }
    }

    #[test]
    fn falls_through_a_short_opening_can_start_before_the_opposite_lip() {
        for width in [0.70, 0.80] {
            let solid = SolidMesh::new(
                &[
                    ground(0., 5., -1.),
                    ground(0., -1. - width, -12.),
                    ground(-4., 5., -12.),
                ]
                .concat(),
            )
            .unwrap();
            for rate in [20, 60, 144] {
                for past in [0.1, 0.2] {
                    let mut walker = Walker::default();
                    for _ in 0..rate * 2 {
                        go(
                            &mut walker,
                            &solid,
                            &[KeyCode::KeyW],
                            rate,
                            1. / f32::from(rate),
                        );
                        if walker.feet.z < -1. - past {
                            break;
                        }
                    }
                    go(&mut walker, &solid, &[], rate, 2.);
                    assert!(
                        (walker.feet.y + 4.).abs() < 0.01,
                        "{rate} Hz, {width} m opening, {past} m: {walker:?}"
                    );
                }
            }
        }
    }

    fn opening(half_width: f32) -> SolidMesh {
        let rim = |outer: f32, inner: f32| {
            quad(
                Vec3::new(outer, 0., -1.),
                Vec3::new(inner, 0., -1.),
                Vec3::new(inner, 0., -6.),
                Vec3::new(outer, 0., -6.),
            )
        };
        SolidMesh::new(
            &[
                ground(0., 5., -1.),
                rim(-5., -half_width),
                rim(half_width, 5.),
                ground(0., -6., -12.),
                ground(-4., 5., -12.),
            ]
            .concat(),
        )
        .unwrap()
    }

    #[test]
    fn falls_through_a_hole_need_room_for_the_entire_capsule() {
        let rules = WalkRules::in_metres();
        let radius = rules.body().radius_m;
        for rate in [20, 60, 144] {
            for (half, x, fits) in [(0.29, 0., false), (0.32, 0., true), (0.36, 0.14, false)] {
                let solid = opening(half);
                let mut walker = Walker {
                    feet: Vec3::X * x,
                    ..default()
                };
                for _ in 0..rate * 3 {
                    go(
                        &mut walker,
                        &solid,
                        &[KeyCode::KeyW],
                        rate,
                        1. / f32::from(rate),
                    );
                    if walker.feet.y < -radius {
                        assert!(
                            walker.feet.x.abs() + radius <= half + 0.002,
                            "passed through the side"
                        );
                    }
                    assert!(solid.is_clear(walker.feet, rules.body()), "{walker:?}");
                }
                let floor = if fits { -4. } else { 0. };
                assert!(
                    (walker.feet.y - floor).abs() < 0.01,
                    "{half} at {x}, {rate} Hz: {walker:?}"
                );
                assert_eq!(walker.posture, Posture::Standing);
                assert!(
                    walker.feet.z < -3.5,
                    "a narrow slot is still walkable: {walker:?}"
                );
            }
        }
    }

    #[test]
    fn falls_do_not_start_when_the_body_spans_a_slot_and_stops() {
        let narrow = opening(0.29);
        for rate in [20, 60, 144] {
            let mut walker = Walker::default();
            go(&mut walker, &narrow, &[KeyCode::KeyW], rate, 1.);
            go(&mut walker, &narrow, &[], rate, 3.);
            assert!(
                walker.feet.z < -1.2 && walker.feet.y.abs() < 0.01,
                "{walker:?}"
            );
            assert_eq!(walker.posture, Posture::Standing);
        }
    }

    #[test]
    fn falls_after_a_jump_also_need_the_full_width_of_a_hole() {
        let rules = WalkRules::in_metres();
        let body = rules.body();
        for rate in [20, 60, 144] {
            for half in [0.29, 0.32] {
                let solid = opening(half);
                let mut walker = Walker {
                    velocity_m_s: Vec2::NEG_Y * 2.4,
                    ..default()
                };
                let frame = 1. / f32::from(rate);
                walker.follow_keys(
                    Steering {
                        jumps: true,
                        ..forward()
                    },
                    0.,
                    &solid,
                    &rules,
                );
                assert!(matches!(walker.posture, Posture::InTheAir(_)));
                for _ in 0..rate * 2 {
                    go(&mut walker, &solid, &[KeyCode::KeyW], rate, frame);
                    if half < body.radius_m {
                        assert!(walker.feet.y > -body.radius_m, "{rate} Hz: {walker:?}");
                    }
                }
                assert!(walker.feet.z < -2., "{half} at {rate} Hz: {walker:?}");
                if half > body.radius_m {
                    assert!((walker.feet.y + 4.).abs() < 0.01, "{rate} Hz: {walker:?}");
                }
            }
        }
    }

    #[test]
    fn shift_alone_asks_for_no_way() {
        let mut walker = Walker::default();
        let way = paced(&mut walker, &[KeyCode::ShiftLeft], 20, 1.);
        assert_eq!((way, walker.velocity_m_s), (Vec2::ZERO, Vec2::ZERO));
    }

    fn forward() -> Steering {
        steering(&{
            let mut keys = ButtonInput::default();
            keys.press(KeyCode::KeyW);
            keys
        })
    }

    fn yard() -> SolidMesh {
        let p = Vec3::new;
        SolidMesh::new(&[
            [p(-5., 0., -5.), p(5., 0., 5.), p(5., 0., -5.)],
            [p(-5., 0., -5.), p(-5., 0., 5.), p(5., 0., 5.)],
            [p(-5., 0., -1.), p(5., 0., -1.), p(5., 5., -1.)],
            [p(-5., 0., -1.), p(5., 5., -1.), p(-5., 5., -1.)],
        ])
        .unwrap()
    }

    #[test]
    fn the_first_picture_moves() {
        for (rate, expected) in [(20., 0.070), (30., 0.047), (60., 0.023)] {
            let mut walker = Walker::default();
            walker.step(
                &yard(),
                level_way(forward(), 0., 1.4, 1. / rate),
                &WalkRules::in_metres(),
                1. / rate,
            );
            assert!((walker.feet.z + expected).abs() < 0.001);
        }
    }

    #[test]
    fn many_small_pictures_lead_where_few_long_ones_do() {
        let slanting = Steering {
            right: 1.,
            ..forward()
        };
        let after_two_seconds = |rate: u16| {
            let seconds = 1. / f32::from(rate);
            let mut walker = Walker::default();
            for _ in 0..2 * rate {
                let way = level_way(slanting, 0., 1.4, seconds);
                walker.step(&yard(), way, &WalkRules::in_metres(), seconds);
            }
            walker.feet
        };
        let slow = after_two_seconds(10);
        assert!(slow.x > 1.9 && slow.z < -0.69, "{slow}");
        for rate in [30, 200] {
            let feet = after_two_seconds(rate);
            assert!(feet.distance(slow) < 0.03, "{rate} pictures: {feet} {slow}");
        }
    }

    #[test]
    fn letting_go_stops_in_the_same_picture() {
        let mut keys = ButtonInput::default();
        keys.press(KeyCode::KeyW);
        let mut walker = Walker::default();
        let floor = yard();
        walker.step(
            &floor,
            level_way(steering(&keys), 0., 1.4, 0.05),
            &WalkRules::in_metres(),
            0.05,
        );
        let feet = walker.feet;
        keys.release(KeyCode::KeyW);
        walker.step(
            &floor,
            level_way(steering(&keys), 0., 1.4, 0.05),
            &WalkRules::in_metres(),
            0.05,
        );
        assert_eq!(walker.feet, feet);
    }

    #[test]
    fn turning_back_has_the_new_sign_at_once() {
        let mut keys = ButtonInput::default();
        keys.press(KeyCode::KeyS);
        assert_eq!(
            level_way(steering(&keys), 0., 1.4, 0.05),
            -level_way(forward(), 0., 1.4, 0.05)
        );
        keys.press(KeyCode::KeyW);
        let nowhere = Steering {
            holds_w: true,
            ..default()
        };
        assert_eq!(steering(&keys), nowhere);
    }

    #[test]
    fn a_diagonal_is_as_fast_as_straight() {
        let diagonal = Steering {
            right: 1.,
            ..forward()
        };
        assert!((level_way(diagonal, 0., 1.4, 0.1).length() - 0.14).abs() < 1e-6);
    }

    #[test]
    fn forward_follows_the_view() {
        for (i, axis) in [Vec2::NEG_Y, Vec2::NEG_X, Vec2::Y, Vec2::X]
            .into_iter()
            .enumerate()
        {
            assert!(level_way(forward(), i as f32 * FRAC_PI_2, 4., 0.25).distance(axis) < 1e-6);
        }
    }

    #[test]
    fn against_a_wall_no_ground_is_walked() {
        let mut walker = Walker::default();
        let floor = yard();
        let rules = WalkRules::in_metres();
        walker.step(&floor, Vec2::NEG_Y, &rules, 0.25);
        let stopped = walker.walked_m;
        for _ in 0..60 {
            walker.step(&floor, Vec2::NEG_Y * 0.03, &rules, 0.02);
        }
        assert!((walker.walked_m - stopped).abs() < 0.001);
    }

    #[test]
    fn being_moved_along_a_wall_gives_no_speed_of_its_own() {
        let mut walker = Walker::default();
        let into_the_wall = Vec2::new(0.4, -1.);
        walker.step(&yard(), into_the_wall, &WalkRules::in_metres(), 0.25);
        assert!(walker.feet.x > 0.2, "{}", walker.feet);
        assert_eq!(walker.velocity_m_s, Vec2::ZERO);
    }

    #[test]
    fn one_picture_of_half_a_second_stays_before_the_wall() {
        let mut walker = Walker::default();
        let way = level_way(forward(), 0., 5., 0.5);
        assert_eq!(way.length(), 1.25);
        walker.step(&yard(), way, &WalkRules::in_metres(), 0.5);
        assert!((walker.feet.z + 0.70).abs() < 0.01);
    }

    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    #[test]
    fn rules_with_a_reach_under_the_jump_are_refused() {
        let text = include_str!("../../../../../data/home/walk_trial.ron");
        let short = text.replace("reach_jump_m: 0.84", "reach_jump_m: 0.60");
        assert_ne!(short, text, "the shipped reach has changed");
        assert!(matches!(
            WalkRules::read(&short),
            Err(RulesError::ReachUnderTheJump { .. })
        ));
    }

    #[test]
    fn real_distance_and_turn_rate_do_not_depend_on_city_scale() {
        let rules = WalkRules {
            scale: PeopleScale::of(3.0),
            ..WalkRules::trial()
        };
        assert!((rules.body().height_m - 5.22).abs() < 1e-5);
        assert!((rules.limits().up_m - 1.05).abs() < 1e-5);
        let mut walker = Walker::default();
        walker.step(&yard(), Vec2::X * rules.scale.metres(0.07), &rules, 0.05);
        assert!((walker.walked_m - 0.07).abs() < 1e-5);
        assert!((walker.facing.to_degrees() + 36.).abs() < 0.01);
    }
}
