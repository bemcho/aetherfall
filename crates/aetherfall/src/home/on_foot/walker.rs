use std::f32::consts::{PI, TAU};

use bevy::prelude::*;
#[cfg(test)]
use gt_collision::SolidMesh;
use gt_collision::{BodySize, RollDirection, RollRules, StepLimits};
use serde::Deserialize;

use super::{
    crawl::{Lying, Slope, room_to_lie},
    roll::{MELT_S, Roll, RollKeys, RollNumbers},
    stone::Footing,
};
pub(super) use crate::home::city_scale::CityScale as PeopleScale;

/// A picture counts as at most this long, so that a stall does not throw the walker far.
const LONGEST_PICTURE_S: f32 = 0.25;
/// A speed this little over the walk's pace still is the walk's pace.
const SAME_PACE_M_S: f32 = 0.001;
/// How fast the body turns to where it goes, in radians a second.
const TURN_RATE: f32 = 2. * TAU;
/// Lying, the whole length has to come round.
const LYING_TURN_RATE: f32 = PI;
/// Less than this share of a way is what rounding leaves of it.
const NOISE: f32 = 0.01;
/// In a roll it is turned round before the tumble shows.
const ROLL_TURN_RATE: f32 = PI / MELT_S;
/// Crouches beside the key that the player chose for it.
pub(super) const CROUCH_TOO: KeyCode = KeyCode::AltLeft;
pub(super) const CROUCH_TOO_NAME: &str = "Left Alt";
const AHEAD: KeyCode = KeyCode::KeyW;
const LEFT: KeyCode = KeyCode::KeyA;
const BACK: KeyCode = KeyCode::KeyS;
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
    speed_up_m_s2: f32,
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
}

impl Default for WalkRules {
    fn default() -> Self {
        Self::trial()
    }
}

impl WalkRules {
    pub(super) fn trial() -> Self {
        ron::from_str(include_str!("../../../../../data/home/walk_trial.ron"))
            .expect("built-in walk trial rules")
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
            Posture::Standing => self.eye_height_m,
            Posture::Crouched => self.crouched_eye_height_m,
            Posture::Rolling(_) => self.rolling_eye_height_m,
            Posture::Lying(_) => self.lying_eye_height_m,
        }
    }

    /// Of somebody who stands.
    pub(super) fn body(self) -> BodySize {
        self.body_in(Posture::Standing)
    }

    fn body_in(self, posture: Posture) -> BodySize {
        let height_m = match posture {
            Posture::Standing => self.height_m,
            // As high as the crouch, so that whoever gets up from a roll fits there.
            Posture::Crouched | Posture::Rolling(_) => self.crouched_height_m,
            Posture::Lying(_) => return self.lying_post(),
        };
        self.upright(height_m)
    }

    /// One of the three that carry a lying body.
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
    pub(super) right: f32,
    pub(super) runs: bool,
    pub(super) crouches: bool,
    pub(super) crawls: bool,
    /// A roll asked for in this very picture.
    pub(super) rolls: Option<RollDirection>,
    pub(super) roll_keys: RollKeys,
}

/// The keys that are the same for every player. The player's own keys come on top.
pub(super) fn steering(keys: &ButtonInput<KeyCode>) -> Steering {
    let held = |key| f32::from(keys.pressed(key) as u8);
    Steering {
        forward: held(AHEAD) - held(BACK),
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

/// The level direction that the keys mean, of length 1, or nothing.
fn heading(steering: Steering, view_yaw: f32) -> Vec2 {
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
    pub(super) feet: Vec3,
    pub(super) facing: f32,
    pub(super) walked_m: f32,
    /// Level, in real metres a second, on (x, z).
    pub(super) velocity_m_s: Vec2,
    pub(super) posture: Posture,
    /// After a roll that something stopped, no other one starts until its pose has melted into the
    /// getting up. From there a tumble can start without a jump.
    pub(super) rest_s: f32,
    /// How the figure lies now. It comes near the ground's own slope little by little.
    pub(super) slope: Slope,
}

impl Walker {
    /// Brings the body to where the keys want it, before the way of this picture. A roll goes on
    /// until it is over, and then the walk does at the pace that the keys ask for.
    pub(super) fn follow_keys(
        &mut self,
        steering: Steering,
        view_yaw: f32,
        solid: &impl Footing,
        rules: &WalkRules,
    ) {
        let ended = match self.posture {
            Posture::Rolling(roll) if !roll.is_over(&rules.roll) => return,
            Posture::Rolling(roll) => Some(roll),
            Posture::Standing | Posture::Crouched | Posture::Lying(_) => None,
        };
        self.take_posture(steering, solid, rules);
        if let Some(roll) = ended {
            self.velocity_m_s = self.wanted_velocity(steering, view_yaw, rules);
            self.rest_s = if roll.was_stopped() { MELT_S } else { 0. };
        }
        if let Some(direction) = steering.rolls
            && self.rest_s <= 0.
            && !self.is_lying()
        {
            self.posture = Posture::Rolling(Roll::new(direction, self.facing));
        }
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
        let (velocity, way_m) = if let Posture::Rolling(roll) = &mut self.posture {
            let wanted = heading(steering, view_yaw);
            let way_m = roll.advance(&steering.roll_keys, wanted, &rules.roll, seconds);
            (way_m / seconds.max(f32::EPSILON), way_m)
        } else {
            let wanted = self.wanted_velocity(steering, view_yaw, rules);
            changed_pace(self.velocity_m_s, wanted, rules, seconds)
        };
        self.velocity_m_s = velocity.clamp(allowed.min, allowed.max);
        way_m.clamp(allowed.min * seconds, allowed.max * seconds) * rules.scale.metres(1.)
    }

    /// Whatever held the play also took the speed.
    pub(super) fn halt(&mut self) {
        self.velocity_m_s = Vec2::ZERO;
    }

    /// Goes on by `way` and turns the way that was covered.
    pub(super) fn step(
        &mut self,
        solid: &impl Footing,
        way: Vec2,
        rules: &WalkRules,
        seconds: f32,
    ) {
        let covered = self.go(solid, way, rules, seconds);
        // What is left of a way straight into a wall points anywhere.
        let is_noise = covered.length() < way.length() * NOISE;
        if covered != Vec2::ZERO && !(self.is_lying() && is_noise) {
            self.turn(yaw_of(covered), solid, rules, seconds);
        }
    }

    /// Goes on by `way` without a turn. Returns the level way that was covered.
    pub(super) fn go(
        &mut self,
        solid: &impl Footing,
        way: Vec2,
        rules: &WalkRules,
        seconds: f32,
    ) -> Vec2 {
        if way == Vec2::ZERO {
            return Vec2::ZERO;
        }
        let landing = if let Posture::Lying(lying) = &mut self.posture {
            let (landing, moved) = lying.crawl(self.feet, self.facing, way, solid, rules);
            *lying = moved;
            landing
        } else {
            let body = rules.body_in(self.posture);
            solid.step(self.feet, way, body, rules.limits())
        };
        let delta = landing.feet - self.feet;
        self.feet = landing.feet;
        self.walked_m += rules.scale.real(delta.length());
        // Against a wall or before an edge only the speed of what was covered is left, so that the
        // legs do not run on the spot.
        // A push out of a wall adds no speed.
        if landing.blocked {
            let covered = delta.xz() * rules.scale.real(1.) / counted(seconds);
            self.velocity_m_s = covered.clamp_length_max(self.velocity_m_s.length());
            self.stop_roll();
        }
        delta.xz()
    }

    fn is_lying(&self) -> bool {
        matches!(self.posture, Posture::Lying(_))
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
        if self.is_lying() {
            self.turn(yaw, solid, rules, seconds);
        } else {
            self.facing = yaw;
        }
    }

    /// Turns the body on the spot towards `yaw`. Lying it stays as it is where it has no room for that.
    fn turn(&mut self, yaw: f32, solid: &impl Footing, rules: &WalkRules, seconds: f32) {
        let rate = match self.posture {
            Posture::Rolling(_) => ROLL_TURN_RATE,
            Posture::Standing | Posture::Crouched => TURN_RATE,
            Posture::Lying(_) => LYING_TURN_RATE,
        };
        let limit = rate * counted(seconds);
        let turn = turn_between(self.facing, yaw).clamp(-limit, limit);
        let facing = self.facing + turn;
        if let Posture::Lying(lying) = &mut self.posture {
            if turn == 0. {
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
    pub(super) fn settle(&mut self, rules: &WalkRules, seconds: f32) {
        self.slope = self.slope.nearer_to(self.wanted_slope(rules), seconds);
    }

    pub(super) fn wanted_slope(&self, rules: &WalkRules) -> Slope {
        match self.posture {
            Posture::Lying(lying) => lying.slope(self.feet, rules),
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
    fn a_deep_edge_stops_the_run_as_it_stops_the_walk() {
        let mut faces = ground(0., 5., -2.).to_vec();
        faces.extend(ground(-0.5, -2., -9.));
        let ledge = SolidMesh::new(&faces).unwrap();
        for codes in [&RUN[..], &[KeyCode::KeyW]] {
            let mut walker = Walker::default();
            go(&mut walker, &ledge, codes, 30, 4.);
            assert!(walker.feet.y.abs() < 0.01, "{codes:?}: {}", walker.feet);
            assert!(
                (-2.01..-1.8).contains(&walker.feet.z),
                "{codes:?}: {}",
                walker.feet
            );
            assert!(walker.velocity_m_s.length() < 0.05, "{codes:?}");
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
        assert_eq!(steering(&keys), Steering::default());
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
