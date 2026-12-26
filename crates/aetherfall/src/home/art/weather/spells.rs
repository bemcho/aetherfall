//! Which weather each day of the Month has over the city: a pure function of the Home's seed and the
//! tick, so a loaded save shows the same sky. It changes no rule of the game.
//!
//! - **The share is exact, not luck** (owner, 23/12/2026: clouds over the city 80+% of the time): of
//!   the Month's 45 days 9 are sunny, 20 have clouds over half of the city and 16 wide ones.
//! - **Spells** of one weather last one to three days. A sunny one lasts one day, and clouds always
//!   stand between two of them. The seed shuffles within these rules.

use af_home::time::{HomeTick, TICKS_PER_DAY, tick_of_day};
use bevy::prelude::Resource;

use super::smoothstep;

/// The days for which the shares below are exact; the next as many get an order of their own.
const DAYS: usize = 45;
/// A Month is this many stretches of a sunny day, a spell of half clouds and one of wide clouds.
const STRETCHES: usize = 9;
/// How many days the spells of half and of wide clouds last, before they are shuffled.
const HALF_SPELLS: [usize; STRETCHES] = [3, 3, 3, 3, 2, 2, 2, 1, 1];
const WIDE_SPELLS: [usize; STRETCHES] = [3, 3, 2, 2, 2, 1, 1, 1, 1];
/// How long one weather takes to become the next, from the start of the day: 20 s at 1x.
const CHANGE_TICKS: HomeTick = 80;

/// The weather of one day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Spell {
    Sunny,
    /// About half of the city lies in the shade of clouds.
    Half,
    /// Most of it does.
    Wide,
}

/// The clouds over the city at one moment.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub(super) struct CityClouds {
    /// How far the clouds have come, from the sunny day (0) to their full shade (1).
    pub(super) strength: f32,
    /// How far they have grown, from half (0) to wide (1).
    pub(super) width: f32,
}

impl Default for CityClouds {
    fn default() -> Self {
        Self::NONE
    }
}

impl CityClouds {
    pub(super) const NONE: Self = Self {
        strength: 0.0,
        width: 0.0,
    };

    /// The clouds of the Home that `seed` began, at `tick`.
    pub(super) fn at(seed: u64, tick: HomeTick) -> Self {
        let day = usize::try_from(tick / TICKS_PER_DAY).expect("a Home day fits in memory");
        let today = spell_of(seed, day);
        let yesterday = day.checked_sub(1).map_or(today, |day| spell_of(seed, day));
        let way = smoothstep(0.0, CHANGE_TICKS as f32, tick_of_day(tick) as f32);
        Self::between(yesterday, today, way)
    }

    /// Clouds come and go at the width they have on their clouded side.
    fn between(from: Spell, to: Spell, way: f32) -> Self {
        let [from_strength, to_strength] =
            [from, to].map(|spell| if spell == Spell::Sunny { 0.0 } else { 1.0 });
        let width = |spell| match spell {
            Spell::Sunny => None,
            Spell::Half => Some(0.0),
            Spell::Wide => Some(1.0),
        };
        let to_width = width(to).or(width(from)).unwrap_or_default();
        let from_width = width(from).unwrap_or(to_width);
        Self {
            strength: from_strength + (to_strength - from_strength) * way,
            width: from_width + (to_width - from_width) * way,
        }
    }
}

impl crate::home::HomeGame {
    /// City cloud cover before graphics quality and storm shading are applied.
    pub(in crate::home) fn cloud_cover(&self) -> f32 {
        let clouds = CityClouds::at(self.sim.ledger().age_seed, self.sim.tick());
        clouds.strength * (0.5 + 0.5 * clouds.width)
    }
}

fn spell_of(seed: u64, day: usize) -> Spell {
    month(seed, day / DAYS)[day % DAYS]
}

/// The weather of the 45 days numbered `index` since the Home began. Each stretch begins or ends with
/// its sunny day, all stretches of a Home alike, so that two sunny days never meet.
fn month(seed: u64, index: usize) -> [Spell; DAYS] {
    let sun_first = Dice(seed).coin();
    let mut dice = Dice(seed.rotate_left(32) ^ index as u64);
    let mut halves = HALF_SPELLS;
    let mut wides = WIDE_SPELLS;
    dice.shuffle(&mut halves);
    dice.shuffle(&mut wides);
    let mut days = Vec::with_capacity(DAYS);
    for (half, wide) in halves.into_iter().zip(wides) {
        if sun_first {
            days.push(Spell::Sunny);
        }
        let mut clouded = [(Spell::Half, half), (Spell::Wide, wide)];
        if dice.coin() {
            clouded.reverse();
        }
        for (spell, length) in clouded {
            days.extend(std::iter::repeat_n(spell, length));
        }
        if !sun_first {
            days.push(Spell::Sunny);
        }
    }
    days.try_into().expect("the spells fill the Month")
}

/// The same row of chances for the same seed (SplitMix64).
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mixed = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^ (mixed >> 31)
    }

    fn coin(&mut self) -> bool {
        self.next() >> 63 == 1
    }

    fn shuffle(&mut self, items: &mut [usize]) {
        for last in (1..items.len()).rev() {
            let other = self.next() % (last as u64 + 1);
            items.swap(last, other as usize);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEEDS: std::ops::Range<u64> = 0..500;

    fn start_of(day: usize) -> HomeTick {
        day as HomeTick * TICKS_PER_DAY
    }

    /// Each weather of the Month with the days it lasts.
    fn spells(days: &[Spell]) -> Vec<(Spell, usize)> {
        days.chunk_by(|one, next| one == next)
            .map(|spell| (spell[0], spell.len()))
            .collect()
    }

    #[test]
    fn four_of_five_days_have_clouds_in_every_month() {
        for seed in SEEDS {
            let days = month(seed, 0);
            let count = |spell| days.iter().filter(|day| **day == spell).count();
            assert_eq!(
                [Spell::Sunny, Spell::Half, Spell::Wide].map(count),
                [9, 20, 16],
                "seed {seed}"
            );
        }
    }

    #[test]
    fn a_sunny_spell_lasts_one_day_and_a_clouded_one_up_to_three() {
        for seed in SEEDS {
            // Over the turn of the Month too.
            let days = [0, 1].map(|index| month(seed, index)).concat();
            for (spell, length) in spells(&days) {
                let longest = if spell == Spell::Sunny { 1 } else { 3 };
                assert!(length <= longest, "seed {seed}: {length} days of {spell:?}");
            }
        }
    }

    #[test]
    fn the_seed_alone_decides_the_order() {
        assert_eq!(month(7, 0), month(7, 0));
        let first = month(0, 0);
        assert!(SEEDS.skip(1).any(|seed| month(seed, 0) != first));
    }

    #[test]
    fn a_day_after_the_month_has_weather_too() {
        assert_eq!(spell_of(3, DAYS), month(3, 1)[0]);
    }

    #[test]
    fn a_settled_day_has_exactly_its_own_weather() {
        for (day, spell) in month(11, 0).into_iter().enumerate() {
            let clouds = CityClouds::at(11, start_of(day) + CHANGE_TICKS);
            let strength = if spell == Spell::Sunny { 0.0 } else { 1.0 };
            assert_eq!(clouds.strength, strength, "day {day}");
            match spell {
                Spell::Sunny => {}
                Spell::Half => assert_eq!(clouds.width, 0.0, "day {day}"),
                Spell::Wide => assert_eq!(clouds.width, 1.0, "day {day}"),
            }
        }
    }

    #[test]
    fn the_first_day_begins_with_its_own_weather() {
        for seed in SEEDS {
            assert_eq!(
                CityClouds::at(seed, 0),
                CityClouds::at(seed, CHANGE_TICKS),
                "seed {seed}"
            );
        }
    }

    #[test]
    fn the_shade_never_jumps() {
        const LARGEST_STEP: f32 = 0.02;
        for seed in 0..20 {
            for tick in 1..start_of(DAYS) {
                let [before, now] = [tick - 1, tick].map(|tick| CityClouds::at(seed, tick));
                let step = (now.strength - before.strength).abs();
                assert!(step <= LARGEST_STEP, "seed {seed}, tick {tick}: {step}");
                // The width of clouds that are not there cannot be seen.
                if now.strength > 0.0 && before.strength > 0.0 {
                    let step = (now.width - before.width).abs();
                    assert!(step <= LARGEST_STEP, "seed {seed}, tick {tick}: {step}");
                }
            }
        }
    }
}
