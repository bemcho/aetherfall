//! When the lamp behind each of the city's windows burns.
//!
//! - **An evening** is the hours at which one lamp comes on and goes out, the same every day. There
//!   are [`EVENINGS`] of them, of five kinds ([`KINDS`]): most windows light up at dusk and go dark
//!   in the course of the night, some burn through it, some wake before sunrise, some stay dark.
//! - **A night** has a few lamps of its own ([`wakings`]): long after bedtime a dark window lights
//!   up for a while, now here and now there. Which ones follows from the number of the night, so
//!   nights differ and the same night of the same save is the same again.
//! - **A house** delays all of its windows by the same few ticks, so houses wake as houses. Both
//!   come from the house's name, so that neighbours have nothing in common and the light never
//!   crosses the city as a wave.
//! - **The hour** is the caller's: nothing here knows which clock it was read from.

use af_home::time::{HomeTick, TICKS_PER_DAY};

/// How many different evenings there are.
const EVENINGS: usize = 64;
/// How many different delays a house can have: none, or up to one less than this in ticks.
const DELAYS: usize = 6;
/// How many lamps differ from one another in when they burn.
pub(super) const LAMPS: usize = EVENINGS * DELAYS;

/// How long a lamp takes to come up and to go out, in ticks.
#[derive(Clone, Copy, Debug)]
struct Pace {
    coming_up: f32,
    going_out: f32,
}

const EVENING_PACE: Pace = Pace {
    coming_up: 2.0,
    going_out: 1.0,
};

/// How many lamps wake in a night. With this many, one or two in a hundred of the dark ones burn
/// at a time.
const WAKINGS: usize = 6;
/// The first and the last tick at which one wakes.
const WAKING_ON: [f32; 2] = [220.0, 252.0];
/// How long it burns, in ticks: 6 to 9 seconds at 1x.
const WAKING_LASTS: [f32; 2] = [24.0, 36.0];
const WAKING_PACE: Pace = Pace {
    coming_up: 3.0,
    going_out: 3.0,
};
/// From a lamp that cannot wake to the next that is asked. It has no factor in common with
/// [`LAMPS`], so all are asked.
const NEXT_LAMP: usize = 113;
/// From one window of a house to the next, so that each house has some of every kind.
const NEXT_WINDOW: usize = 25;
/// Spreads the hours of going out evenly, whatever the order of coming on.
const GOLDEN_RATIO: f32 = 0.618_034;

/// An hour of the day in ticks, from 0 at the first of the dawn to [`TICKS_PER_DAY`], with the part
/// of the tick that has gone by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Hour(pub(super) f32);

impl Hour {
    /// How long ago `earlier` was, at most a day.
    pub(super) fn since(self, earlier: f32) -> f32 {
        (self.0 - earlier).rem_euclid(day())
    }
}

pub(super) fn day() -> f32 {
    f32::from(u16::try_from(TICKS_PER_DAY).expect("a day of 240 ticks"))
}

/// The number of a night, which lasts from one noon to the next: no lamp burns when it changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Night(HomeTick);

impl Night {
    pub(super) fn at(tick: HomeTick) -> Self {
        Self((tick + TICKS_PER_DAY / 2) / TICKS_PER_DAY)
    }

    /// A number of this night for the use `of` of its waking `waking`.
    fn number(self, waking: usize, of: u8) -> usize {
        let waking = waking.to_le_bytes();
        scattered_bytes(self.0.to_le_bytes().into_iter().chain(waking).chain([of]))
    }

    /// The same as a share, from 0 to 1.
    fn share(self, waking: usize, of: u8) -> f32 {
        const STEPS: u16 = 1024;
        let step = self.number(waking, of) % usize::from(STEPS);
        f32::from(u16::try_from(step).expect("less than 1024")) / f32::from(STEPS)
    }
}

/// The first and the last tick at which windows of a kind come on, and those at which they go out.
/// Past the end of the day the ticks count on.
#[derive(Clone, Copy, Debug)]
struct Burning {
    on: [f32; 2],
    out: [f32; 2],
}

/// How many of the [`EVENINGS`] are alike in when they burn.
struct Kind {
    count: usize,
    burning: &'static [Burning],
}

const KINDS: [Kind; 5] = [
    // Early to bed.
    Kind {
        count: 16,
        burning: &[Burning {
            on: [176.0, 188.0],
            out: [205.0, 222.0],
        }],
    },
    Kind {
        count: 22,
        burning: &[Burning {
            on: [184.0, 204.0],
            out: [214.0, 236.0],
        }],
    },
    // Through midnight.
    Kind {
        count: 10,
        burning: &[Burning {
            on: [190.0, 210.0],
            out: [236.0, 258.0],
        }],
    },
    // Early to bed and up before the sun.
    Kind {
        count: 6,
        burning: &[
            Burning {
                on: [186.0, 200.0],
                out: [210.0, 226.0],
            },
            Burning {
                on: [248.0, 268.0],
                out: [282.0, 293.0],
            },
        ],
    },
    // Nobody at home.
    Kind {
        count: 10,
        burning: &[],
    },
];

/// Which of the [`LAMPS`] a window has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Lamp(usize);

impl Lamp {
    /// The lamp of the window `number` of `house`.
    pub(super) fn of_window(house: &str, number: usize) -> Self {
        let house = scattered(house);
        let evening = (house + number * NEXT_WINDOW) % EVENINGS;
        let delay = (house / 256) % DELAYS;
        Self(delay * EVENINGS + evening)
    }

    /// Its place among the [`shares`].
    pub(super) fn index(self) -> usize {
        self.0
    }

    /// Whether the two can stand side by side in one house.
    fn is_next_to(self, other: Self) -> bool {
        let same_delay = self.0 / EVENINGS == other.0 / EVENINGS;
        let apart = (self.0 + EVENINGS - other.0 % EVENINGS) % EVENINGS;
        same_delay && [NEXT_WINDOW, EVENINGS - NEXT_WINDOW].contains(&apart)
    }

    /// The hours of its evening, its house's delay in them.
    fn evening(self) -> impl Iterator<Item = Span> {
        #[expect(clippy::cast_precision_loss, reason = "a delay is a few ticks")]
        let delay = (self.0 / EVENINGS) as f32;
        evenings()
            .nth(self.0 % EVENINGS)
            .expect("one of the evenings")
            .map(move |span| Span {
                on: span.on + delay,
                out: span.out + delay,
                ..span
            })
    }
}

/// A number for `name` that has nothing in common with the one for a similar name (FNV-1a, stirred
/// once more).
pub(super) fn scattered(name: &str) -> usize {
    scattered_bytes(name.bytes())
}

fn scattered_bytes(bytes: impl Iterator<Item = u8>) -> usize {
    let hash = bytes.fold(0x811c_9dc5_u32, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    });
    let stirred = (hash ^ (hash >> 15)).wrapping_mul(0x2c1b_3c6d);
    (stirred ^ (stirred >> 12)) as usize
}

/// How far each lamp burns at `hour` of `night`, from 0 to 1, by [`Lamp::index`].
pub(super) fn shares(hour: Hour, night: Night) -> [f32; LAMPS] {
    let mut shares = evening_shares(hour);
    for (lamp, span) in wakings(night) {
        let share = &mut shares[lamp.index()];
        *share = share.max(span.share(hour));
    }
    shares
}

/// The lamps that wake in the dead of `night`, and when they burn then. One wakes after the other,
/// each a lamp that is dark at that time and beside no other of them.
fn wakings(night: Night) -> Vec<(Lamp, Span)> {
    let mut awake: Vec<(Lamp, Span)> = Vec::with_capacity(WAKINGS);
    for waking in 0..WAKINGS {
        #[expect(clippy::cast_precision_loss, reason = "a handful")]
        let on_way = (waking as f32 + night.share(waking, 0)) / WAKINGS as f32;
        let on = between(WAKING_ON, on_way);
        let span = Span {
            on,
            out: on + between(WAKING_LASTS, night.share(waking, 1)),
            pace: WAKING_PACE,
        };
        let first = night.number(waking, 2) % LAMPS;
        let sleeper = (0..LAMPS)
            .map(|asked| Lamp((first + asked * NEXT_LAMP) % LAMPS))
            .find(|&lamp| {
                lamp.evening().all(|burning| !burning.meets(span))
                    && awake
                        .iter()
                        .all(|&(other, _)| lamp != other && !lamp.is_next_to(other))
            });
        awake.extend(sleeper.map(|lamp| (lamp, span)));
    }
    awake
}

fn evening_shares(hour: Hour) -> [f32; LAMPS] {
    let mut shares = [0.0; LAMPS];
    for (delay, house) in shares.as_chunks_mut::<EVENINGS>().0.iter_mut().enumerate() {
        #[expect(clippy::cast_precision_loss, reason = "a delay is a few ticks")]
        let hour = Hour(hour.0 - delay as f32);
        for (share, burning) in house.iter_mut().zip(evenings()) {
            *share = burning.map(|span| span.share(hour)).fold(0.0, f32::max);
        }
    }
    shares
}

/// From when to when one lamp burns, in ticks.
#[derive(Clone, Copy, Debug)]
struct Span {
    on: f32,
    out: f32,
    pace: Pace,
}

impl Span {
    fn share(self, hour: Hour) -> f32 {
        let burning = hour.since(self.on);
        let lasting = self.out - self.on;
        if burning < lasting {
            let way = (burning / self.pace.coming_up).min(1.0);
            way * way * (3.0 - 2.0 * way)
        } else {
            (1.0 - (burning - lasting) / self.pace.going_out).max(0.0)
        }
    }

    /// Whether both burn at some time, going out included. Both count their ticks from one noon.
    fn meets(self, other: Self) -> bool {
        self.on < other.out + other.pace.going_out && other.on < self.out + self.pace.going_out
    }
}

/// The spans of every evening, kind after kind. Within a kind the lamps come on one after the other
/// at even steps, and go out in another order.
fn evenings() -> impl Iterator<Item = impl Iterator<Item = Span>> {
    KINDS.iter().flat_map(|kind| {
        (0..kind.count).map(move |place| {
            #[expect(clippy::cast_precision_loss, reason = "at most 64 of a kind")]
            let (place, count) = (place as f32, kind.count as f32);
            let on_way = (place + 0.5) / count;
            let out_way = (place * GOLDEN_RATIO + 0.5).fract();
            kind.burning.iter().map(move |burning| Span {
                on: between(burning.on, on_way),
                out: between(burning.out, out_way),
                pace: EVENING_PACE,
            })
        })
    })
}

fn between([first, last]: [f32; 2], way: f32) -> f32 {
    first + (last - first) * way
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tests look at every eighth of a tick, twice in a frame at the usual speed.
    const STEPS_IN_A_TICK: u16 = 8;

    fn hours(from: u16, to: u16) -> impl Iterator<Item = Hour> {
        let step = f32::from(STEPS_IN_A_TICK);
        (from * STEPS_IN_A_TICK..to * STEPS_IN_A_TICK).map(move |at| Hour(f32::from(at) / step))
    }

    /// The city's houses with tall windows and how many each has, by quarter: north-west,
    /// north-east, south-west, south-east.
    const QUARTERS: [&[(&str, usize)]; 4] = [
        &[
            ("rc-09-northeast-arcade", 11),
            ("rc-13-east-outer-house", 9),
            ("rc-25-west-dome", 17),
            ("rc-28-north-row", 11),
            ("rc-29-rotunda-base", 5),
            ("rc-31-inner-terrace-house", 21),
            ("rc-33-west-long-hall", 13),
            ("rc-36-canal-side-house", 11),
            ("rc-47-north-arcade-lodge", 6),
            ("rc-60-west-end-arcade", 5),
            ("rc-66-west-outer-hall", 6),
            ("rc-72-west-edge-house", 6),
        ],
        &[
            ("rc-23-northwest-arcade", 6),
            ("rc-38-east-end-arcade", 5),
            ("rc-39-southwest-house", 17),
            ("rc-42-vault-neighbour", 11),
            ("rc-51-north-tower", 7),
            ("rc-54-north-arcade-span", 5),
            ("rc-57-northwest-lodge", 7),
            ("rc-77-east-rim-house", 3),
            ("rc-79-east-edge-house", 9),
            ("weigh-house", 22),
        ],
        &[
            ("north-works", 2),
            ("pin-51-stair-pavilion", 7),
            ("rc-19-west-terrace-row", 6),
            ("rc-26-west-terrace-corner", 13),
            ("rc-34-west-arched-terrace", 7),
            ("rc-40-east-row", 13),
            ("rc-43-west-barrel-roof", 11),
            ("rc-45-northeast-row", 6),
            ("rc-52-northeast-dome", 16),
            ("rc-56-west-outer-dome", 19),
            ("rc-65-west-lodge", 8),
            ("rc-69-west-outer-lodge", 9),
            ("rc-75-workshop-edge", 7),
        ],
        &[
            ("rc-10-compass-vault", 64),
            ("rc-12-east-dome", 21),
            ("rc-14-east-arched-hall", 11),
            ("rc-16-northwest-courtyard", 7),
            ("rc-17-northwest-rotunda", 16),
            ("rc-24-southwest-dome", 18),
            ("rc-35-west-garden-row", 11),
            ("rc-44-east-rim-dome", 17),
            ("rc-46-east-plaza-lodge", 8),
            ("rc-48-northeast-terrace", 7),
            ("rc-49-west-rim-dome", 18),
            ("rc-53-southeast-row", 7),
            ("rc-68-east-outer-lodge", 9),
            ("rc-76-west-rim-house", 8),
            ("rc-80-west-edge-lodge", 13),
            ("south-works", 2),
        ],
    ];

    fn lamps_of(&(house, windows): &(&str, usize)) -> Vec<Lamp> {
        (0..windows)
            .map(|number| Lamp::of_window(house, number))
            .collect()
    }

    fn city() -> Vec<Lamp> {
        QUARTERS.into_iter().flatten().flat_map(lamps_of).collect()
    }

    /// The share of these lamps that burn at `hour`.
    fn lit<'a>(lamps: impl IntoIterator<Item = &'a Lamp>, hour: Hour) -> f32 {
        let shares = evening_shares(hour);
        let burning: Vec<f32> = lamps
            .into_iter()
            .map(|lamp| f32::from(u8::from(shares[lamp.index()] > 0.5)))
            .collect();
        let count = u16::try_from(burning.len()).expect("a city of windows");
        burning.iter().sum::<f32>() / f32::from(count)
    }

    #[test]
    fn the_kinds_make_up_all_evenings() {
        assert_eq!(KINDS.iter().map(|kind| kind.count).sum::<usize>(), EVENINGS);
        assert_eq!(evenings().count(), EVENINGS);
    }

    #[test]
    fn by_day_no_lamp_burns() {
        for night in nights() {
            for hour in hours(60, 176) {
                assert_eq!(shares(hour, night), [0.0; LAMPS], "{night:?} {hour:?}");
            }
        }
    }

    fn nights() -> impl Iterator<Item = Night> {
        (0..40).map(Night)
    }

    #[test]
    fn a_night_lasts_from_noon_to_noon() {
        assert_eq!(Night::at(TICKS_PER_DAY / 2 - 1), Night(0));
        assert_eq!(Night::at(TICKS_PER_DAY / 2), Night(1));
        assert_eq!(Night::at(TICKS_PER_DAY * 3 / 2 - 1), Night(1));
    }

    #[test]
    fn the_evening_is_the_same_with_and_without_the_nights_wakings() {
        let last = u16::try_from(TICKS_PER_DAY).expect("240") - 24;
        for night in nights() {
            for hour in hours(176, last) {
                assert_eq!(shares(hour, night), evening_shares(hour), "{hour:?}");
            }
        }
    }

    #[test]
    fn every_night_a_few_dark_lamps_wake_one_after_the_other_and_never_side_by_side() {
        for night in nights() {
            let awake = wakings(night);
            assert_eq!(awake.len(), WAKINGS, "{night:?}");
            assert!(
                awake.is_sorted_by(|(_, a), (_, b)| a.on < b.on),
                "{night:?}"
            );
            for (at, &(lamp, span)) in awake.iter().enumerate() {
                let hour = Hour((span.on + 5.0) % day());
                assert_eq!(evening_shares(hour)[lamp.index()], 0.0, "{night:?}");
                assert_eq!(shares(hour, night)[lamp.index()], 1.0, "{night:?}");
                for &(other, _) in &awake[at + 1..] {
                    assert!(lamp != other && !lamp.is_next_to(other), "{night:?}");
                }
            }
        }
    }

    #[test]
    fn a_waking_lamp_burns_long_enough_to_be_calm() {
        for (_, span) in nights().flat_map(wakings) {
            assert!((24.0..=36.0).contains(&(span.out - span.on)), "{span:?}");
        }
    }

    #[test]
    fn few_of_the_dark_lamps_burn_at_a_time_in_the_dead_of_night() {
        for hour in hours(0, 8) {
            let asleep = evening_shares(hour).map(|share| share == 0.0);
            let dark = asleep.iter().filter(|&&asleep| asleep).count();
            let woken: usize = nights()
                .map(|night| {
                    let shares = shares(hour, night);
                    let woken = shares.iter().zip(&asleep);
                    woken
                        .filter(|&(&share, &asleep)| asleep && share > 0.5)
                        .count()
                })
                .sum();
            // Of all dark lamps of the forty nights, in thousandths.
            let per_mille = woken * 1000 / (dark * nights().count());
            assert!((8..=20).contains(&per_mille), "{hour:?}: {per_mille}");
        }
    }

    #[test]
    fn nights_differ_and_the_same_night_is_the_same_again() {
        let lamps = |night| {
            wakings(night)
                .into_iter()
                .map(|(lamp, _)| lamp)
                .collect::<Vec<_>>()
        };

        assert_eq!(lamps(Night(7)), lamps(Night(7)));
        for night in 0..39 {
            assert_ne!(lamps(Night(night)), lamps(Night(night + 1)), "{night}");
        }
    }

    #[test]
    fn neighbours_in_a_house_are_known_as_such() {
        for house in QUARTERS.into_iter().flatten() {
            for pair in lamps_of(house).windows(2) {
                assert!(pair[0].is_next_to(pair[1]) && pair[1].is_next_to(pair[0]));
            }
        }
        assert!(!Lamp(0).is_next_to(Lamp(0)));
        assert!(!Lamp(0).is_next_to(Lamp(EVENINGS + NEXT_WINDOW)));
    }

    #[test]
    fn the_city_lights_up_through_the_dusk_and_is_fullest_soon_after_it() {
        let city = city();
        let lit_at = |tick| lit(&city, Hour(tick));

        assert!(lit_at(184.0) < 0.2, "{}", lit_at(184.0));
        assert!(lit_at(184.0) < lit_at(192.0) && lit_at(192.0) < lit_at(200.0));
        assert!((0.7..0.9).contains(&lit_at(208.0)), "{}", lit_at(208.0));
        assert!(lit_at(230.0) < lit_at(208.0) / 2.0);
    }

    #[test]
    fn some_burn_through_midnight_and_some_come_on_before_sunrise() {
        let city = city();
        let lit_at = |tick| lit(&city, Hour(tick));

        assert!((0.1..0.25).contains(&lit_at(0.0)), "{}", lit_at(0.0));
        assert!(lit_at(38.0) > lit_at(20.0));
    }

    #[test]
    fn no_lamp_jumps_at_any_hour_nor_at_the_turn_of_the_day() {
        let ticks = u16::try_from(TICKS_PER_DAY).expect("240");
        for night in nights() {
            let mut before = shares(Hour(0.0), night);
            for hour in hours(0, ticks).skip(1).chain([Hour(0.0)]) {
                let now = shares(hour, night);
                for (before, now) in before.iter().zip(&now) {
                    assert!((0.0..=1.0).contains(now), "{hour:?}: {now}");
                    assert!((before - now).abs() < 0.15, "{hour:?}: {before} to {now}");
                }
                before = now;
            }
        }
    }

    #[test]
    fn at_dusk_the_lit_windows_are_spread_over_all_quarters() {
        let all = lit(&city(), Hour(192.0));
        assert!((0.2..0.5).contains(&all), "{all}");

        for quarter in QUARTERS {
            let lamps: Vec<Lamp> = quarter.iter().flat_map(lamps_of).collect();
            let here = lit(&lamps, Hour(192.0));
            assert!((all * 0.6..all * 1.4).contains(&here), "{here} of {all}");
        }
    }

    #[test]
    fn no_house_is_wholly_dark_in_the_evening() {
        for house in QUARTERS.into_iter().flatten() {
            assert!(lit(&lamps_of(house), Hour(208.0)) > 0.0, "{house:?}");
        }
    }

    #[test]
    fn a_window_keeps_its_evening_and_houses_differ_in_theirs() {
        let of_a_house = |name: &str| [0, 1, 2].map(|number| Lamp::of_window(name, number));

        assert_eq!(of_a_house("rc-24"), of_a_house("rc-24"));
        assert_ne!(of_a_house("rc-24"), of_a_house("rc-25"));
    }
}
