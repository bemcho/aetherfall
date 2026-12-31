//! How a play piece moves once somebody has pushed it: a swing as a pendulum, a seesaw between its
//! two stops, a roundabout until its bearing has slowed it down.
//!
//! - **One number.** Each piece turns about one axis through its node's origin, so an angle and its
//!   speed say all.
//! - **Alike at every picture rate.** The motion goes in ticks of its own. What a picture shows lies
//!   between the last two.
//! - **Rest is exact.** A piece that hardly moves any more is put down at its resting angle, and
//!   costs nothing until the next push.
//! - **`gt_*`.** None fits: the template turns nothing about a fixed axis.

const TICK_S: f32 = 1.0 / 120.0;
/// A longer picture than this, as after a stall, does not make the piece catch up.
const LONGEST_PICTURE_S: f32 = 0.25;
/// Slower than this, and as near to its rest, a piece is put down.
const STILL_RAD_S: f32 = 0.01;
const STILL_RAD: f32 = 0.004;
/// The share of its speed that a piece keeps, the other way, after it has met somebody.
const SOFT: f32 = 0.15;

/// What holds a piece, brings it back and slows it down.
#[derive(Clone, Copy, Debug)]
pub(super) struct Bearing {
    /// How hard it is drawn back to its rest, in rad/s² for a small angle over that angle. 0 for a
    /// piece that rests at any angle.
    drawn_back: f32,
    /// The share of its speed that the air and the bearing take in a second.
    slowed: f32,
    /// What the bearing takes besides, however slow the piece is, in rad/s². Less than what draws the
    /// piece back at `STILL_RAD`, or it would stick before it is level.
    rubbed: f32,
    /// How far it goes to either side.
    stop_rad: Option<f32>,
    /// The share of its speed that is left after a stop.
    springs_back: f32,
    fastest_rad_s: f32,
}

/// A seat 1.85 real metres under its bar: 9.81 / 1.85.
pub(super) const SWING: Bearing = Bearing {
    drawn_back: 5.3,
    slowed: 0.16,
    rubbed: 0.01,
    stop_rad: Some(1.0),
    springs_back: 0.1,
    fastest_rad_s: 2.2,
};
/// Its ends meet the ground at a little over 10 degrees.
pub(super) const SEESAW: Bearing = Bearing {
    drawn_back: 3.0,
    slowed: 0.9,
    rubbed: 0.01,
    stop_rad: Some(0.17),
    springs_back: 0.25,
    fastest_rad_s: 1.2,
};
pub(super) const ROUNDABOUT: Bearing = Bearing {
    drawn_back: 0.0,
    slowed: 0.14,
    rubbed: 0.04,
    stop_rad: None,
    springs_back: 0.0,
    fastest_rad_s: 2.5,
};

#[derive(Clone, Copy, Debug)]
pub(super) struct Motion {
    bearing: Bearing,
    angle: f32,
    angle_before: f32,
    speed_rad_s: f32,
    /// What riders pull it round with, in rad/s². Held until it is told anew.
    load: f32,
    left_over_s: f32,
}

impl Motion {
    pub(super) fn at_rest(bearing: Bearing) -> Self {
        Self {
            bearing,
            angle: 0.0,
            angle_before: 0.0,
            speed_rad_s: 0.0,
            load: 0.0,
            left_over_s: 0.0,
        }
    }

    /// Standing still is not enough: at the end of its way a swing does so too.
    pub(super) fn rests(&self) -> bool {
        let is_where_it_rests = self.bearing.drawn_back == 0.0 || self.angle == 0.0;
        self.speed_rad_s == 0.0
            && self.load == 0.0
            && self.angle == self.angle_before
            && is_where_it_rests
    }

    pub(super) fn speed_rad_s(&self) -> f32 {
        self.speed_rad_s
    }

    /// The angle to draw.
    pub(super) fn shown_rad(&self) -> f32 {
        let share = self.left_over_s / TICK_S;
        self.angle_before + (self.angle - self.angle_before) * share
    }

    /// Somebody leans on it who moves the touched place round at `rate_rad_s`. They bring it up to
    /// their own speed and never slow it down: a piece that is faster has left their hands.
    pub(super) fn lean(&mut self, rate_rad_s: f32) {
        let is_faster_already = self.speed_rad_s * rate_rad_s.signum() >= rate_rad_s.abs();
        if rate_rad_s != 0.0 && !is_faster_already {
            self.speed_rad_s = self.within_the_fastest(rate_rad_s);
        }
    }

    /// A shove, as of a child who gives itself a swing.
    pub(super) fn shove(&mut self, more_rad_s: f32) {
        self.speed_rad_s = self.within_the_fastest(self.speed_rad_s + more_rad_s);
    }

    /// Something soft is in its way.
    pub(super) fn stop_short(&mut self) {
        self.speed_rad_s *= -SOFT;
        self.angle = self.shown_rad();
        self.angle_before = self.angle;
        self.left_over_s = 0.0;
    }

    pub(super) fn bear(&mut self, load: f32) {
        self.load = load;
    }

    pub(super) fn go_on(&mut self, seconds: f32) {
        if self.rests() {
            self.left_over_s = 0.0;
            return;
        }
        self.left_over_s += seconds.clamp(0.0, LONGEST_PICTURE_S);
        while self.left_over_s >= TICK_S {
            self.left_over_s -= TICK_S;
            self.tick();
        }
    }

    fn within_the_fastest(&self, speed_rad_s: f32) -> f32 {
        speed_rad_s.clamp(-self.bearing.fastest_rad_s, self.bearing.fastest_rad_s)
    }

    fn tick(&mut self) {
        self.angle_before = self.angle;
        let drawn = self.load - self.bearing.drawn_back * self.angle.sin();
        let pulled = self.speed_rad_s + drawn * TICK_S;
        let slowed = pulled * (1.0 - self.bearing.slowed * TICK_S);
        let rubbed = (slowed.abs() - self.bearing.rubbed * TICK_S).max(0.0);
        self.speed_rad_s = self.within_the_fastest(rubbed.copysign(slowed));
        self.angle += self.speed_rad_s * TICK_S;
        self.meet_the_stop();
        self.settle();
    }

    fn meet_the_stop(&mut self) {
        let Some(stop_rad) = self.bearing.stop_rad else {
            return;
        };
        if self.angle.abs() > stop_rad {
            self.angle = stop_rad.copysign(self.angle);
            if self.speed_rad_s * self.angle > 0.0 {
                self.speed_rad_s *= -self.bearing.springs_back;
            }
        }
    }

    fn settle(&mut self) {
        let hangs_still = self.bearing.drawn_back == 0.0 || self.angle.abs() < STILL_RAD;
        if self.load != 0.0 || self.speed_rad_s.abs() >= STILL_RAD_S || !hangs_still {
            return;
        }
        self.speed_rad_s = 0.0;
        if self.bearing.drawn_back > 0.0 {
            self.angle = 0.0;
        }
        self.angle_before = self.angle;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Bearing; 3] = [SWING, SEESAW, ROUNDABOUT];

    fn pushed(bearing: Bearing, rate_rad_s: f32) -> Motion {
        let mut piece = Motion::at_rest(bearing);
        piece.lean(rate_rad_s);
        piece
    }

    fn run(piece: &mut Motion, seconds: f32, pictures_a_second: f32) {
        for _ in 0..(seconds * pictures_a_second).round() as u32 {
            piece.go_on(1.0 / pictures_a_second);
        }
    }

    #[test]
    fn nothing_moves_that_nobody_has_pushed() {
        for bearing in ALL {
            let mut piece = Motion::at_rest(bearing);
            run(&mut piece, 10.0, 60.0);
            assert!(piece.rests());
            assert_eq!(piece.shown_rad(), 0.0);
        }
    }

    #[test]
    fn a_push_moves_every_piece_the_way_it_is_pushed() {
        for bearing in ALL {
            for rate in [0.6, -0.6] {
                let mut piece = pushed(bearing, rate);
                run(&mut piece, 0.1, 60.0);
                assert!(piece.shown_rad() * rate > 0.01, "{bearing:?} at {rate}");
            }
        }
    }

    #[test]
    fn a_swing_comes_back_through_its_rest_in_half_a_pendulums_time() {
        let mut swing = pushed(SWING, 0.3);
        let mut seconds = 0.0;
        while swing.shown_rad() >= 0.0 {
            swing.go_on(TICK_S);
            seconds += TICK_S;
        }
        let half = std::f32::consts::PI / SWING.drawn_back.sqrt();
        assert!((seconds - half).abs() < 0.05, "{seconds} s and {half} s");
    }

    #[test]
    fn every_piece_comes_to_an_exact_rest_and_wakes_again() {
        for bearing in ALL {
            let mut piece = pushed(bearing, bearing.fastest_rad_s);
            run(&mut piece, 60.0, 60.0);
            assert!(piece.rests(), "{piece:?}");
            let rested_at = piece.shown_rad();
            run(&mut piece, 5.0, 60.0);
            assert_eq!(piece.shown_rad(), rested_at);
            if bearing.drawn_back > 0.0 {
                assert_eq!(rested_at, 0.0);
            }
            piece.lean(0.5);
            assert!(!piece.rests());
        }
    }

    /// Fails if a piece counts as resting when it only turns back at the end of its way.
    #[test]
    fn no_piece_sticks_beside_its_rest_wherever_it_is_let_go() {
        for bearing in [SWING, SEESAW] {
            for hundredths in 1..=100 {
                let mut piece = pushed(bearing, 0.01 * hundredths as f32);
                run(&mut piece, 60.0, 60.0);
                assert!(piece.rests(), "{piece:?}");
                assert_eq!(piece.shown_rad(), 0.0, "{piece:?}");
            }
        }
    }

    #[test]
    fn no_piece_goes_past_its_stop_however_often_it_is_shoved() {
        for bearing in [SWING, SEESAW] {
            let stop_rad = bearing.stop_rad.unwrap();
            let mut piece = Motion::at_rest(bearing);
            for picture in 0..3_000 {
                if picture % 7 == 0 {
                    piece.shove(3.0);
                }
                piece.go_on(1.0 / 60.0);
                assert!(piece.shown_rad().abs() <= stop_rad);
                assert!(piece.speed_rad_s().abs() <= bearing.fastest_rad_s);
            }
        }
    }

    #[test]
    fn it_moves_alike_at_every_picture_rate() {
        for bearing in ALL {
            let angles = [24.0, 60.0, 90.0, 240.0].map(|rate| {
                let mut piece = pushed(bearing, 1.0);
                run(&mut piece, 2.0, rate);
                piece.shown_rad()
            });
            for angle in angles {
                assert!((angle - angles[0]).abs() < 0.01, "{angles:?}");
            }
        }
    }

    /// Fails if the picture shows whole ticks: 90 pictures a second fall unevenly among 120.
    #[test]
    fn a_steady_roundabout_turns_as_far_in_each_picture() {
        let mut round = pushed(ROUNDABOUT, 2.0);
        run(&mut round, 0.5, 90.0);
        let mut before = round.shown_rad();
        for _ in 0..90 {
            round.go_on(1.0 / 90.0);
            let turned = round.shown_rad() - before;
            let even = round.speed_rad_s() / 90.0;
            assert!((turned - even).abs() < 0.02 * even, "{turned} for {even}");
            before = round.shown_rad();
        }
    }

    #[test]
    fn whoever_leans_on_a_faster_piece_does_not_slow_it() {
        let mut round = pushed(ROUNDABOUT, 2.0);
        round.lean(0.5);
        assert_eq!(round.speed_rad_s(), 2.0);
        round.lean(-0.5);
        assert_eq!(round.speed_rad_s(), -0.5);
        round.lean(0.0);
        assert_eq!(round.speed_rad_s(), -0.5);
    }

    #[test]
    fn a_rider_brings_the_seesaw_down_and_it_levels_when_they_leave() {
        let mut seesaw = Motion::at_rest(SEESAW);
        seesaw.bear(2.0);
        run(&mut seesaw, 5.0, 60.0);
        assert!((seesaw.shown_rad() - SEESAW.stop_rad.unwrap()).abs() < 0.01);
        assert!(!seesaw.rests());
        seesaw.bear(0.0);
        run(&mut seesaw, 30.0, 60.0);
        assert!(seesaw.rests());
        assert_eq!(seesaw.shown_rad(), 0.0);
    }

    #[test]
    fn a_stall_of_the_picture_does_not_throw_it_on() {
        let mut round = pushed(ROUNDABOUT, 2.0);
        round.go_on(30.0);
        assert!(round.shown_rad() <= 2.0 * LONGEST_PICTURE_S);
    }
}
