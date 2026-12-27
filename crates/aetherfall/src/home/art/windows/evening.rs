//! When the lamp behind each of the city's windows burns.
//!
//! - **An evening** is the hours at which one lamp comes on and goes out, the same every day. There
//!   are [`EVENINGS`] of them, of five kinds ([`KINDS`]): most windows light up at dusk and go dark
//!   in the course of the night, some burn through it, some wake before sunrise, some stay dark.
//! - **A night** has a few lamps of its own ([`wakings`]): while the city goes to sleep, a window
//!   that was dark lights up for a while, now here and now there, and is dark before the dawn.
//!   Which, when and how many follow from the number of the night, so nights differ and the same
//!   night of the same save is the same again.
//! - **A house** delays all of its windows by the same few ticks, so houses wake as houses. Both
//!   come from the house's name, so that neighbours have nothing in common and the light never
//!   crosses the city as a wave.
//! - **One wall** has nights of its own: [`round_wall`].
//! - **The hour** is the caller's: nothing here knows which clock it was read from.

use af_home::time::{HomeTick, TICKS_PER_DAY};

use super::round_wall;

/// How many different evenings there are.
const EVENINGS: usize = 64;
/// How many different delays a house can have: none, or up to one less than this in ticks.
const DELAYS: usize = 6;
/// How many lamps the houses share, which differ from one another in when they burn.
const HOUSE_LAMPS: usize = EVENINGS * DELAYS;
/// All lamps: those of the houses, then one for each window of the round wall.
pub(super) const LAMPS: usize = HOUSE_LAMPS + round_wall::WINDOWS;

/// How long a lamp takes to come up and to go out, in ticks.
#[derive(Clone, Copy, Debug)]
pub(super) struct Pace {
    pub(super) coming_up: f32,
    pub(super) going_out: f32,
}

pub(super) const EVENING_PACE: Pace = Pace {
    coming_up: 2.0,
    going_out: 1.0,
};

/// The fewest and the most lamps that wake in a night. With this many, about 18 of the city's
/// windows light up, and at most about five in a hundred of the dark lamps burn at a time.
const WAKINGS: [usize; 2] = [11, 14];
/// Between which ticks they wake, each in its own equal part of the time. The night ends at 240,
/// and in the light of the dawn nobody would see them.
const WAKING_ON: [f32; 2] = [210.0, 225.0];
/// The least that one lasts, in ticks: coming up, and then 2 seconds of full light at 1x.
const SHORTEST_WAKING: f32 = 11.0;
/// The tick by which the last of them begins to go out.
const WAKINGS_OUT_BY: f32 = 236.0;
/// How long its window is dark before and after, in ticks: 4 seconds at 1x. A window that went out
/// and at once came on again would blink.
const DARK_AROUND_A_WAKING: f32 = 16.0;
pub(super) const WAKING_PACE: Pace = Pace {
    coming_up: 3.0,
    going_out: 3.0,
};
/// From a lamp that cannot wake to the next that is asked. It has no factor in common with
/// [`HOUSE_LAMPS`], so all are asked.
const NEXT_LAMP: usize = 113;
/// The tick by which the fan of a barrel roof begins to go out, its house's delay not counted. A
/// fan is as large as a whole room, and one that burned all night would be all there is to see.
const FANS_OUT_BY: f32 = 234.0;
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
pub(super) struct Night(u32);

impl Night {
    pub(super) fn at(tick: HomeTick) -> Self {
        Self((tick + TICKS_PER_DAY / 2) / TICKS_PER_DAY)
    }

    /// How many lamps wake in it.
    fn wakings(self) -> u32 {
        u32::try_from(self.drawn_between(WAKINGS, Draw::HowMany)).expect("a few")
    }

    /// How many this night draws, from `fewest` to `most`.
    pub(super) fn drawn_between(self, [fewest, most]: [usize; 2], draw: Draw) -> usize {
        fewest + self.number(0, draw) % (most - fewest + 1)
    }

    /// The number that this night draws for its waking `waking`, or whatever else it counts.
    pub(super) fn number(self, waking: u32, draw: Draw) -> usize {
        let night = self.0.to_le_bytes().into_iter();
        scattered_bytes(night.chain(waking.to_le_bytes()).chain([draw as u8]))
    }

    /// The same as a share, from 0 to 1.
    pub(super) fn share(self, waking: u32, draw: Draw) -> f32 {
        const STEPS: u16 = 1024;
        let step = self.number(waking, draw) % usize::from(STEPS);
        f32::from(u16::try_from(step).expect("less than 1024")) / f32::from(STEPS)
    }

    #[cfg(test)]
    pub(super) fn numbered(number: u32) -> Self {
        Self(number)
    }
}

/// What a night draws a number for.
#[derive(Clone, Copy, Debug)]
pub(super) enum Draw {
    On,
    Out,
    Lamp,
    HowMany,
    WallBurning,
    WallChanges,
    WallFirst,
    WallSecond,
    WallOutFirst,
    WallWindow,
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

/// Which of the [`LAMPS`] a window or the fans of a roof have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::home::art) struct Lamp(usize);

impl Lamp {
    /// The lamp of the window `number` of `house`.
    pub(super) fn of_window(house: &str, number: usize) -> Self {
        if let Some(place) = round_wall::place_of(house, number) {
            return Self(HOUSE_LAMPS + place);
        }
        let evening = (scattered(house) + number * NEXT_WINDOW) % EVENINGS;
        Self::of_house(house, evening)
    }

    /// The lamp behind the fans of the roof `number` of `house`. Its evening ends before the dawn, or
    /// it has none; as any lamp it may wake for a while late in a night ([`wakings`]).
    pub(in crate::home::art) fn of_fan(house: &str, number: usize) -> Self {
        let early: Vec<usize> = evenings()
            .enumerate()
            .filter_map(|(evening, mut spans)| {
                spans.all(|span| span.out <= FANS_OUT_BY).then_some(evening)
            })
            .collect();
        let evening = early[(scattered(house) + number * NEXT_WINDOW) % early.len()];
        Self::of_house(house, evening)
    }

    fn of_house(house: &str, evening: usize) -> Self {
        let delay = (scattered(house) / 256) % DELAYS;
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
    NightPlan::new(night).shares(hour)
}

/// The draws for this night are independent of the hour the panes currently show.
pub(super) struct NightPlan {
    pub(super) night: Night,
    wakings: Vec<(Lamp, Span)>,
    wall: Vec<(usize, Span)>,
}

impl NightPlan {
    pub(super) fn new(night: Night) -> Self {
        Self {
            night,
            wakings: wakings(night),
            wall: round_wall::burning(night),
        }
    }

    pub(super) fn shares(&self, hour: Hour) -> [f32; LAMPS] {
        let mut shares = evening_shares(hour);
        for &(lamp, span) in &self.wakings {
            let share = &mut shares[lamp.index()];
            *share = share.max(span.share(hour));
        }
        for &(window, span) in &self.wall {
            shares[HOUSE_LAMPS + window] = span.share(hour);
        }
        shares
    }
}

/// The lamps that wake late in `night`, and when they burn then. They come at no fixed beat,
/// each a lamp that is dark for a good while before and after, and beside no other of them.
fn wakings(night: Night) -> Vec<(Lamp, Span)> {
    let mut awake: Vec<(Lamp, Span)> = Vec::new();
    let count = night.wakings();
    for waking in 0..count {
        #[expect(clippy::cast_precision_loss, reason = "a few")]
        let on_way = (waking as f32 + night.share(waking, Draw::On)) / count as f32;
        let on = between(WAKING_ON, on_way);
        let out = [on + SHORTEST_WAKING, WAKINGS_OUT_BY];
        let span = Span {
            on,
            out: between(out, night.share(waking, Draw::Out)),
            pace: WAKING_PACE,
        };
        let first = night.number(waking, Draw::Lamp) % HOUSE_LAMPS;
        let sleeper = (0..HOUSE_LAMPS)
            .map(|asked| Lamp((first + asked * NEXT_LAMP) % HOUSE_LAMPS))
            .find(|&lamp| {
                lamp.evening()
                    .all(|burning| burning.is_apart_from(span, DARK_AROUND_A_WAKING))
                    && awake
                        .iter()
                        .all(|&(other, _)| lamp != other && !lamp.is_next_to(other))
            });
        awake.extend(sleeper.map(|lamp| (lamp, span)));
    }
    awake
}

/// The houses' lamps by their evenings alone. The round wall's have none and stay dark.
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
pub(super) struct Span {
    pub(super) on: f32,
    pub(super) out: f32,
    pub(super) pace: Pace,
}

impl Span {
    pub(super) fn share(self, hour: Hour) -> f32 {
        let burning = hour.since(self.on);
        let lasting = self.out - self.on;
        if burning < lasting {
            let way = (burning / self.pace.coming_up).min(1.0);
            way * way * (3.0 - 2.0 * way)
        } else {
            (1.0 - (burning - lasting) / self.pace.going_out).max(0.0)
        }
    }

    /// Whether at least `dark` ticks lie between the two, going out included. Both count their ticks
    /// from one noon.
    fn is_apart_from(self, other: Self, dark: f32) -> bool {
        self.on >= other.out + other.pace.going_out + dark
            || other.on >= self.out + self.pace.going_out + dark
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

pub(super) fn between([first, last]: [f32; 2], way: f32) -> f32 {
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

    /// The houses with a barrel roof, and how many each has.
    const ROOFS: [(&str, usize); 25] = [
        ("pin-51-stair-pavilion", 1),
        ("rc-13-east-outer-house", 1),
        ("rc-14-east-arched-hall", 1),
        ("rc-16-northwest-courtyard", 1),
        ("rc-19-west-terrace-row", 1),
        ("rc-28-north-row", 3),
        ("rc-33-west-long-hall", 1),
        ("rc-34-west-arched-terrace", 1),
        ("rc-35-west-garden-row", 2),
        ("rc-36-canal-side-house", 2),
        ("rc-40-east-row", 1),
        ("rc-43-west-barrel-roof", 1),
        ("rc-45-northeast-row", 1),
        ("rc-46-east-plaza-lodge", 1),
        ("rc-47-north-arcade-lodge", 2),
        ("rc-48-northeast-terrace", 1),
        ("rc-53-southeast-row", 1),
        ("rc-54-north-arcade-span", 1),
        ("rc-57-northwest-lodge", 1),
        ("rc-60-west-end-arcade", 1),
        ("rc-65-west-lodge", 1),
        ("rc-66-west-outer-hall", 1),
        ("rc-68-east-outer-lodge", 1),
        ("rc-72-west-edge-house", 1),
        ("rc-77-east-rim-house", 1),
    ];

    fn fans() -> Vec<Lamp> {
        let roofs = ROOFS.iter();
        roofs
            .flat_map(|&(house, count)| (0..count).map(move |roof| Lamp::of_fan(house, roof)))
            .collect()
    }

    #[test]
    fn most_fans_burn_in_the_evening_at_hours_of_their_own_and_none_before_the_dawn() {
        let fans = fans();
        assert_eq!(fans.len(), 30);
        let burning = |tick: f32| {
            let shares = evening_shares(Hour(tick));
            fans.iter().filter(|fan| shares[fan.index()] > 0.5).count()
        };

        assert_eq!(burning(100.0), 0, "at noon");
        let at_their_most = (180_u16..230).map(|tick| burning(f32::from(tick))).max();
        let at_their_most = at_their_most.expect("fifty ticks");
        assert!((12..=27).contains(&at_their_most), "{at_their_most} burn");
        // The latest begins to go out at 234, up to five ticks later in a late house.
        assert!(hours(0, 150).all(|Hour(tick)| burning(tick) == 0));
    }

    #[test]
    fn every_fan_has_one_burning_at_the_most_and_it_ends_that_night() {
        for fan in fans() {
            let evening: Vec<Span> = fan.evening().collect();
            assert!(evening.len() <= 1, "{evening:?}");
            let last = FANS_OUT_BY + 5.0;
            assert!(evening.iter().all(|span| span.out <= last), "{evening:?}");
        }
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

    /// How many of the [`city`]'s windows burn at an hour, more than half bright.
    const LIT_IN_THE_EVENING: [(f32, usize); 12] = [
        (180.0, 11),
        (184.0, 56),
        (188.0, 112),
        (193.25, 212),
        (198.75, 309),
        (203.25, 400),
        (208.25, 454),
        (213.25, 435),
        (218.25, 369),
        (222.75, 281),
        (226.75, 214),
        (229.75, 173),
    ];

    fn lamps_of(&(house, windows): &(&str, usize)) -> Vec<Lamp> {
        (0..windows)
            .map(|number| Lamp::of_window(house, number))
            .collect()
    }

    fn city() -> Vec<Lamp> {
        QUARTERS.into_iter().flatten().flat_map(lamps_of).collect()
    }

    /// The share of these lamps that burn at `hour` by their evenings alone.
    fn evening_lit<'a>(lamps: impl IntoIterator<Item = &'a Lamp>, hour: Hour) -> f32 {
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

    fn house_shares(hour: Hour, night: Night) -> Vec<f32> {
        shares(hour, night)[..HOUSE_LAMPS].to_vec()
    }

    #[test]
    fn the_windows_of_the_round_wall_burn_through_the_night_as_the_wall_says() {
        let wall: Vec<Lamp> = (27..47)
            .map(|number| Lamp::of_window("weigh-house", number))
            .collect();
        for night in nights() {
            let shares = shares(Hour(220.0), night);
            let burning = wall.iter().filter(|lamp| shares[lamp.index()] >= 0.5);
            assert!((12..=16).contains(&burning.count()), "{night:?}");
        }
        let others = city().into_iter().chain(fans());
        assert!(others.into_iter().all(|lamp| !wall.contains(&lamp)));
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

    /// The evening that the owner liked, counted from [`KINDS`] and the houses' names outside this
    /// code.
    #[test]
    fn the_evening_is_the_one_the_owner_liked() {
        let city = city();
        for (tick, lit) in LIT_IN_THE_EVENING {
            let shares = evening_shares(Hour(tick));
            let burning = city.iter().filter(|lamp| shares[lamp.index()] > 0.5);
            assert_eq!(burning.count(), lit, "{tick}");
        }
    }

    #[test]
    fn a_night_changes_nothing_but_its_own_few_lamps() {
        for night in nights() {
            let mut woken = [false; LAMPS];
            for (lamp, _) in wakings(night) {
                woken[lamp.index()] = true;
            }
            for hour in hours(0, 240) {
                let evening = evening_shares(hour);
                for (lamp, share) in house_shares(hour, night).into_iter().enumerate() {
                    assert!(woken[lamp] || share == evening[lamp], "{night:?} {hour:?}");
                }
            }
        }
    }

    #[test]
    fn lamps_wake_in_the_dead_of_night_and_are_dark_before_the_dawn() {
        for (_, span) in nights().flat_map(wakings) {
            assert!((210.0..=225.0).contains(&span.on), "{span:?}");
            assert!(span.out + span.pace.going_out < 240.0, "{span:?}");
        }
    }

    #[test]
    fn a_woken_window_was_dark_for_a_while_and_is_dark_for_a_while_after() {
        for night in nights() {
            for (lamp, span) in wakings(night) {
                let gone = span.out + span.pace.going_out;
                for eighth in 0..16 * STEPS_IN_A_TICK {
                    let apart = f32::from(eighth) / f32::from(STEPS_IN_A_TICK);
                    for at in [span.on - apart, gone + apart] {
                        let share = shares(Hour(at.rem_euclid(day())), night)[lamp.index()];
                        assert!(
                            share < 0.001,
                            "{night:?} {lamp:?} {span:?} at {at}: {share}"
                        );
                    }
                }
                let burning = Hour((span.on + 5.0) % day());
                assert_eq!(shares(burning, night)[lamp.index()], 1.0, "{night:?}");
            }
        }
    }

    #[test]
    fn a_night_wakes_eleven_to_fourteen_lamps_and_no_two_side_by_side() {
        for night in nights() {
            let awake = wakings(night);
            assert!((11..=14).contains(&awake.len()), "{night:?}");
            for (at, &(lamp, _)) in awake.iter().enumerate() {
                for &(other, _) in &awake[at + 1..] {
                    assert!(lamp != other && !lamp.is_next_to(other), "{night:?}");
                }
            }
        }
    }

    #[test]
    fn about_eighteen_windows_wake_in_a_night_and_on_all_sides_of_the_city() {
        let quarters = QUARTERS.map(|houses| houses.iter().flat_map(lamps_of).collect::<Vec<_>>());
        let woken_by_quarter = nights().map(|night| {
            let awake = wakings(night);
            let wakes = |lamp: &&Lamp| awake.iter().any(|(woken, _)| woken == *lamp);
            quarters
                .each_ref()
                .map(|lamps| lamps.iter().filter(wakes).count())
        });
        let woken: Vec<[usize; 4]> = woken_by_quarter.collect();

        let a_night = woken.iter().flatten().sum::<usize>() / woken.len();
        assert!((17..=20).contains(&a_night), "{a_night}");
        let on_all_sides = woken.iter().filter(|quarters| !quarters.contains(&0));
        assert!(on_all_sides.count() >= 32, "{woken:?}");
    }

    #[test]
    fn a_waking_lamp_comes_and_goes_softly_and_is_fully_lit_for_eight_ticks() {
        for (_, span) in nights().flat_map(wakings) {
            assert_eq!([span.pace.coming_up, span.pace.going_out], [3.0, 3.0]);
            let fully_lit = span.out - span.on - span.pace.coming_up;
            assert!(fully_lit > 7.99, "{span:?}");
        }
    }

    #[test]
    fn a_few_in_a_hundred_of_the_dark_lamps_burn_in_the_dead_of_night() {
        for hour in hours(222, 234) {
            let asleep: Vec<bool> = evening_shares(hour)[..HOUSE_LAMPS]
                .iter()
                .map(|&share| share == 0.0)
                .collect();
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
            assert!((20..=60).contains(&per_mille), "{hour:?}: {per_mille}");
        }
    }

    #[test]
    fn lamps_wake_one_after_the_other_at_no_fixed_beat() {
        for night in nights() {
            let mut starts: Vec<f32> = wakings(night).iter().map(|(_, span)| span.on).collect();
            starts.sort_by(f32::total_cmp);
            let pauses = starts.windows(2).map(|pair| pair[1] - pair[0]);
            let longest = pauses.clone().fold(0.0, f32::max);
            let shortest = pauses.fold(f32::MAX, f32::min);

            assert!(longest < 3.0, "{night:?}: {starts:?}");
            assert!(longest - shortest > 0.8, "{night:?}: {starts:?}");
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
        assert!(!Lamp(0).is_next_to(Lamp(1)));
        assert!(!Lamp(0).is_next_to(Lamp(EVENINGS + NEXT_WINDOW)));
    }

    #[test]
    fn the_city_lights_up_through_the_dusk_and_is_fullest_soon_after_it() {
        let city = city();
        let lit_at = |tick| evening_lit(&city, Hour(tick));

        assert!(lit_at(184.0) < 0.2, "{}", lit_at(184.0));
        assert!(lit_at(184.0) < lit_at(192.0) && lit_at(192.0) < lit_at(200.0));
        assert!((0.7..0.9).contains(&lit_at(208.0)), "{}", lit_at(208.0));
        assert!(lit_at(230.0) < lit_at(208.0) / 2.0);
    }

    #[test]
    fn some_burn_through_midnight_and_some_come_on_before_sunrise() {
        let city = city();
        let lit_at = |tick| evening_lit(&city, Hour(tick));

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
        let all = evening_lit(&city(), Hour(192.0));
        assert!((0.2..0.5).contains(&all), "{all}");

        for quarter in QUARTERS {
            let lamps: Vec<Lamp> = quarter.iter().flat_map(lamps_of).collect();
            let here = evening_lit(&lamps, Hour(192.0));
            assert!((all * 0.6..all * 1.4).contains(&here), "{here} of {all}");
        }
    }

    #[test]
    fn no_house_is_wholly_dark_in_the_evening() {
        for house in QUARTERS.into_iter().flatten() {
            assert!(
                evening_lit(&lamps_of(house), Hour(208.0)) > 0.0,
                "{house:?}"
            );
        }
    }

    #[test]
    fn a_window_keeps_its_evening_and_houses_differ_in_theirs() {
        let of_a_house = |name: &str| [0, 1, 2].map(|number| Lamp::of_window(name, number));

        assert_eq!(of_a_house("rc-24"), of_a_house("rc-24"));
        assert_ne!(of_a_house("rc-24"), of_a_house("rc-25"));
    }
}
