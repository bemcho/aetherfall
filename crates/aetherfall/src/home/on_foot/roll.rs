//! A roll along the ground: how far it has got, where it goes and how the figure shows it.

use bevy::prelude::*;
use gt_collision::{KeyState, RollClock, RollDirection, RollRules};
use serde::Deserialize;

use super::walker::{direction_of, turn_between, yaw_of};

/// How long the figure's clips take to melt into each other around a roll.
pub(super) const MELT_S: f32 = 0.12;

/// The template's rules as `walk_trial.ron` holds them, in real metres.
#[derive(Deserialize)]
#[serde(remote = "RollRules")]
pub(super) struct RollNumbers {
    speed: f32,
    clip_seconds: f32,
    tap_window: f32,
    full_hold_seconds: f32,
    steer_rate: f32,
}

/// Each way's key: held it lengthens its roll.
pub(super) type RollKeys = [KeyState; 4];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Roll {
    direction: RollDirection,
    yaw: f32,
    clock: RollClock,
    stopped: bool,
}

impl Roll {
    /// From a body that faces `facing`.
    pub(super) fn new(direction: RollDirection, facing: f32) -> Self {
        use std::f32::consts::{FRAC_PI_2, PI};
        let aside = match direction {
            RollDirection::Forward => 0.,
            RollDirection::Back => PI,
            RollDirection::Left => FRAC_PI_2,
            RollDirection::Right => -FRAC_PI_2,
        };
        Self {
            direction,
            yaw: facing + aside,
            clock: RollClock::default(),
            stopped: false,
        }
    }

    /// Goes on for `seconds`, bending towards `wanted`. Returns the level way in real metres.
    pub(super) fn advance(
        &mut self,
        keys: &RollKeys,
        wanted: Vec2,
        rules: &RollRules,
        seconds: f32,
    ) -> Vec2 {
        self.clock.read_key(keys[self.direction as usize]);
        let step = self.clock.advance(rules, seconds);
        if step.steers && wanted != Vec2::ZERO {
            let most = rules.steer_rate * step.seconds;
            self.yaw += turn_between(self.yaw, yaw_of(wanted)).clamp(-most, most);
        }
        direction_of(self.yaw) * step.metres
    }

    /// The floor under it has turned, and the way of the roll with it.
    pub(super) fn goes_round(&mut self, turned_rad: f32) {
        self.yaw += turned_rad;
    }

    /// Something stands in the way.
    pub(super) fn stop(&mut self) {
        self.stopped = true;
    }

    pub(super) fn is_over(&self, rules: &RollRules) -> bool {
        self.stopped || self.clock.finished(rules)
    }

    pub(super) fn was_stopped(&self) -> bool {
        self.stopped
    }

    /// How much of the one tumble is done, 0 to 1.
    pub(super) fn share(&self, rules: &RollRules) -> f32 {
        self.clock.clip_share(rules)
    }
}

/// One thing for each of the two clips that show a roll. Both are played once and then hold their
/// last pose: taken round, the tumble would spring back to its start while it melts away.
#[derive(Clone, Copy)]
pub(super) struct Rolled<T> {
    pub(super) tumble: T,
    pub(super) rise: T,
}

impl<T> Rolled<T> {
    pub(super) fn map<U>(self, mut change: impl FnMut(T) -> U) -> Rolled<U> {
        Rolled {
            tumble: change(self.tumble),
            rise: change(self.rise),
        }
    }
}

/// How a roll lies over the figure's other clips.
#[derive(Default)]
pub(super) struct RollShow {
    /// Of the tumble's clip, 0 to 1.
    tumbled: f32,
    risen_s: f32,
    /// 0 the other clips, 1 the roll's two.
    weight: f32,
    /// 0 the tumble, 1 getting up.
    rising: f32,
}

impl RollShow {
    pub(super) fn tumble(&mut self, share: f32, seconds: f32) {
        let melt = seconds / MELT_S;
        let is_a_new_roll = share < self.tumbled;
        if is_a_new_roll {
            // The tumble goes back to its start only where it does not show. Getting up begins with
            // the pose that a whole tumble ends in, so taking its place at once is not seen.
            self.rising = 1.;
        }
        if self.weight == 0. {
            self.rising = 0.;
        }
        self.tumbled = share;
        self.rising = (self.rising - melt).max(0.);
        if self.rising == 0. {
            self.risen_s = 0.;
        }
        self.weight = (self.weight + melt).min(1.);
    }

    /// The tumble as far as `share`, or as far as it already shows: it never springs back in view.
    pub(super) fn tumble_on(&mut self, share: f32, seconds: f32) {
        let shows = self.weights().tumble > 0.;
        self.tumble(
            if shows {
                share.max(self.tumbled)
            } else {
                share
            },
            seconds,
        );
    }

    /// For somebody who stands there: they get up in full before the roll melts away.
    pub(super) fn get_up(&mut self, rise_length_s: f32, seconds: f32) {
        self.rise(rise_length_s, seconds);
        if self.risen_s >= rise_length_s - MELT_S {
            self.melt_away(seconds);
        }
    }

    /// For somebody who walks on or stays low: the roll melts away at once.
    pub(super) fn go_on(&mut self, rise_length_s: f32, seconds: f32) {
        self.rise(rise_length_s, seconds);
        self.melt_away(seconds);
    }

    fn rise(&mut self, rise_length_s: f32, seconds: f32) {
        self.rising = (self.rising + seconds / MELT_S).min(1.);
        self.risen_s = (self.risen_s + seconds).min(rise_length_s);
    }

    pub(super) fn melt_away(&mut self, seconds: f32) {
        self.weight = (self.weight - seconds / MELT_S).max(0.);
    }

    /// How much of the figure the roll leaves to the other clips.
    pub(super) fn leaves(&self) -> f32 {
        1. - self.weight
    }

    pub(super) fn weights(&self) -> Rolled<f32> {
        Rolled {
            tumble: self.weight * (1. - self.rising),
            rise: self.weight * self.rising,
        }
    }

    /// Where each clip is held, in seconds.
    pub(super) fn moments(&self, lengths_s: Rolled<f32>) -> Rolled<f32> {
        Rolled {
            tumble: self.tumbled.min(1.) * lengths_s.tumble,
            rise: self.risen_s.min(lengths_s.rise),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::{FRAC_PI_2, PI};

    use super::*;
    use crate::home::on_foot::walker::WalkRules;

    const LENGTHS: Rolled<f32> = Rolled {
        tumble: 0.76,
        rise: 0.44,
    };

    fn rules() -> RollRules {
        WalkRules::trial().roll
    }

    fn keys(held: bool) -> RollKeys {
        [KeyState {
            held,
            released: false,
        }; 4]
    }

    /// The way and the seconds of a roll ahead whose key is held for `hold_s`.
    fn rolled(hold_s: f32, rate: u16) -> (f32, f32) {
        let (rules, picture) = (rules(), 1. / f32::from(rate));
        let mut roll = Roll::new(RollDirection::Forward, 0.);
        let (mut way, mut seconds) = (Vec2::ZERO, 0.);
        while !roll.is_over(&rules) {
            way += roll.advance(&keys(seconds < hold_s), Vec2::ZERO, &rules, picture);
            seconds += picture;
        }
        assert_eq!(way.x, 0.);
        (-way.y, seconds)
    }

    #[test]
    fn a_tap_rolls_two_metres_in_half_a_second_and_a_held_key_six_in_0_8() {
        for rate in [20, 60, 144] {
            let picture = 1. / f32::from(rate);
            for (hold_s, way_m, long_s) in [(0.01, 2., 0.5), (1., 6., 0.8)] {
                let (way, seconds) = rolled(hold_s, rate);
                assert!((way - way_m).abs() < 1e-3, "{rate}: {way} m");
                assert!(
                    seconds > long_s - 1e-3 && seconds < long_s + picture + 1e-3,
                    "{rate}: {seconds} s"
                );
            }
        }
    }

    #[test]
    fn a_tumble_that_goes_on_soon_after_one_never_shows_the_getting_up() {
        for pictures in 1..8 {
            let mut show = RollShow::default();
            for share in 0..=30 {
                show.tumble_on(f32::from(share as u8) * 0.01, 0.0167);
            }
            for _ in 0..pictures {
                show.melt_away(0.0167);
            }
            assert!(show.weights().tumble > 0., "{pictures}: it is gone");
            show.tumble_on(0.007, 0.0167);
            assert_eq!(show.weights().rise, 0., "{pictures}");
        }
    }

    #[test]
    fn each_way_goes_there_from_where_the_body_faces() {
        for facing in [0., 1.] {
            for (direction, aside) in [
                (RollDirection::Forward, 0.),
                (RollDirection::Back, PI),
                (RollDirection::Left, FRAC_PI_2),
                (RollDirection::Right, -FRAC_PI_2),
            ] {
                let mut roll = Roll::new(direction, facing);
                let way = roll.advance(&keys(true), Vec2::ZERO, &rules(), 0.1);
                let wanted = direction_of(facing + aside) * way.length();
                assert!(way.distance(wanted) < 1e-5, "{direction:?}: {way}");
            }
        }
        let left =
            Roll::new(RollDirection::Left, 0.).advance(&keys(true), Vec2::ZERO, &rules(), 0.1);
        assert!(left.x < 0., "left of north is west: {left}");
    }

    #[test]
    fn only_its_own_key_lengthens_a_roll() {
        let rules = rules();
        let mut others = keys(true);
        others[RollDirection::Left as usize].held = false;
        let mut roll = Roll::new(RollDirection::Left, 0.);
        let mut way = 0.;
        while !roll.is_over(&rules) {
            way += roll.advance(&others, Vec2::ZERO, &rules, 0.05).length();
        }
        assert!((way - 2.).abs() < 1e-3, "{way}");
    }

    #[test]
    fn the_keys_bend_a_roll_only_a_little() {
        let rules = rules();
        let mut roll = Roll::new(RollDirection::Forward, 0.);
        while !roll.is_over(&rules) {
            roll.advance(&keys(true), Vec2::X, &rules, 0.05);
        }
        let turned = roll.yaw.abs();
        assert!(turned > 0.5 && turned <= 0.8 * 0.8 + 1e-3, "{turned}");
    }

    type AfterRoll = fn(&mut RollShow, f32, f32);
    const STAYS: AfterRoll = RollShow::get_up;
    const GOES_ON: AfterRoll = RollShow::go_on;

    /// Every moment and weight of a figure that rolls up to this share and what comes `after`.
    fn shown(show: &mut RollShow, until: f32, after: AfterRoll) -> Vec<(Rolled<f32>, Rolled<f32>)> {
        const PICTURE: f32 = 1. / 60.;
        let mut all = Vec::new();
        let mut share = 0.;
        while share < until {
            share = (share + PICTURE / 0.5).min(until);
            show.tumble(share, PICTURE);
            all.push((show.moments(LENGTHS), show.weights()));
        }
        while show.leaves() < 1. {
            after(show, LENGTHS.rise, PICTURE);
            all.push((show.moments(LENGTHS), show.weights()));
        }
        all
    }

    #[test]
    fn a_roll_melts_away_from_its_last_pose_and_never_from_its_first() {
        for after in [STAYS, GOES_ON] {
            for until in [1., 0.4] {
                let all = shown(&mut RollShow::default(), until, after);
                for pair in all.windows(2) {
                    let ((before, _), (now, _)) = (pair[0], pair[1]);
                    assert!(now.tumble >= before.tumble, "the tumble never goes back");
                    assert!(now.rise >= before.rise, "nor does getting up");
                }
                let melting = all.iter().rev().take_while(|(_, weight)| weight.rise > 0.);
                for (moment, _) in melting {
                    assert_eq!(moment.tumble, until * LENGTHS.tumble);
                }
                let (last, _) = all.last().unwrap();
                assert!(last.rise > 0. && last.rise <= LENGTHS.rise);
            }
        }
    }

    #[test]
    fn somebody_who_stands_there_gets_up_in_full_and_a_walker_goes_on_at_once() {
        let seconds_after = |after| {
            let mut show = RollShow::default();
            let all = shown(&mut show, 1., after);
            all.iter().filter(|(_, weight)| weight.rise > 0.).count() as f32 / 60.
        };
        let (stood, walked) = (seconds_after(STAYS), seconds_after(GOES_ON));
        assert!((stood - 0.44).abs() < 0.04, "{stood}");
        assert!((walked - MELT_S).abs() < 0.04, "{walked}");
    }

    #[test]
    fn a_second_roll_starts_its_clip_where_it_does_not_show() {
        let mut show = RollShow::default();
        for _ in 0..30 {
            show.tumble(1., 1. / 60.);
        }
        assert_eq!(show.weights().tumble, 1.);
        show.tumble(0.03, 1. / 60.);
        let weights = show.weights();
        assert!(weights.tumble < 0.15, "{}", weights.tumble);
        assert!((weights.tumble + weights.rise + show.leaves() - 1.).abs() < 1e-5);
    }
}
