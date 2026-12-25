//! The nights of the Weigh House's round wall: it stays awake while the other houses sleep.
//!
//! - **Dusk and dawn** are as in the other houses: its windows come on one after the other, here and
//!   there round the wall, and go out so when the light comes back.
//! - **All night** between 12 and 16 of its 20 windows burn. Now and then one goes out softly and,
//!   a little before or after, another comes on ([`CHANGES`]).
//! - **A window rests**: in a night each comes on once at the most and goes out once.
//! - **Which ones** follows from the number of the night, as everything in [`super::evening`].

use super::evening::{Draw, EVENING_PACE, Night, Pace, Span, WAKING_PACE, between};

/// The wall's windows in the city's file: `weigh-house.window-27` to `-46`, in their order round it.
pub(super) const WINDOWS: usize = 20;
const HOUSE: &str = "weigh-house";
const FIRST_NUMBER: usize = 27;

/// The fewest and the most windows that burn while none changes. During a change it is one more or
/// one less.
const BURNING: [usize; 2] = [13, 15];
/// The fewest and the most changes in a night: a window that goes out and one that comes on.
const CHANGES: [usize; 2] = [2, 4];
/// Between which ticks the windows come on at dusk, when the changes are, and when the windows go
/// out at dawn, which begins at 240.
const DUSK: [f32; 2] = [181.0, 198.0];
const CHANGING: [f32; 2] = [206.0, 238.0];
const DAWN: [f32; 2] = [250.0, 266.0];
/// How long after the first window of a change the second begins, in ticks.
const BETWEEN_THE_TWO: [f32; 2] = [1.5, 3.0];
/// From a window that cannot be drawn to the next that is asked. It has no factor in common with
/// [`WINDOWS`], so all are asked.
const NEXT_ASKED: usize = 7;
/// A window changes beside none of so many that changed before it.
const APART_FROM_THE_LAST: usize = 3;

/// The place in the wall of the window `number` of `house`, if it is one of the wall's.
pub(super) fn place_of(house: &str, number: usize) -> Option<usize> {
    let place = number.checked_sub(FIRST_NUMBER)?;
    (house == HOUSE && place < WINDOWS).then_some(place)
}

/// The windows that burn in `night`, by their place in the wall, and when.
pub(super) fn burning(night: Night) -> Vec<(usize, Span)> {
    let changes = changes(night);
    let count = night.drawn_between(BURNING, Draw::WallBurning);
    let order = drawn_order(night);
    let (changing, staying) = order.split_at(2 * changes.len());
    let (pairs, _) = changing.as_chunks::<2>();
    let mut burning = Vec::with_capacity(count + changes.len());
    for place in 0..count {
        let evening = Span {
            on: at_its_turn(DUSK, place, count),
            // The first to come on are the last to go out: so a window that takes another's place in
            // the night burns for a good while.
            out: at_its_turn(DAWN, count - 1 - place, count),
            pace: EVENING_PACE,
        };
        if let (Some(change), Some(&[leaving, coming])) = (changes.get(place), pairs.get(place)) {
            burning.push((leaving, evening.ending_with(change)));
            burning.push((coming, evening.beginning_with(change)));
        } else {
            burning.push((staying[place - pairs.len()], evening));
        }
    }
    burning
}

impl Span {
    fn ending_with(self, change: &Change) -> Self {
        Self {
            out: change.out,
            pace: Pace {
                going_out: WAKING_PACE.going_out,
                ..self.pace
            },
            ..self
        }
    }

    fn beginning_with(self, change: &Change) -> Self {
        Self {
            on: change.on,
            pace: Pace {
                coming_up: WAKING_PACE.coming_up,
                ..self.pace
            },
            ..self
        }
    }
}

/// When one window begins to go out and another to come on in its stead.
#[derive(Clone, Copy, Debug)]
struct Change {
    out: f32,
    on: f32,
}

/// The changes of `night`, each in its own equal part of the time and at no fixed beat.
fn changes(night: Night) -> Vec<Change> {
    let count = night.drawn_between(CHANGES, Draw::WallChanges);
    let [begin, end] = CHANGING;
    #[expect(clippy::cast_precision_loss, reason = "a few")]
    let part = (end - begin) / count as f32;
    let longest = BETWEEN_THE_TWO[1] + WAKING_PACE.coming_up.max(WAKING_PACE.going_out);
    (0..count)
        .map(|at| {
            let turn = u32::try_from(at).expect("a few");
            #[expect(clippy::cast_precision_loss, reason = "a few")]
            let part_begins = begin + at as f32 * part;
            let spare = [0.0, part - longest];
            let first = part_begins + between(spare, night.share(turn, Draw::WallFirst));
            let second = first + between(BETWEEN_THE_TWO, night.share(turn, Draw::WallSecond));
            if night.number(turn, Draw::WallOutFirst).is_multiple_of(2) {
                Change {
                    out: first,
                    on: second,
                }
            } else {
                Change {
                    out: second,
                    on: first,
                }
            }
        })
        .collect()
}

/// All windows of the wall in the order `night` draws them. Those that change come first; none of
/// them is beside one of the few before it.
fn drawn_order(night: Night) -> Vec<usize> {
    let mut order: Vec<usize> = Vec::with_capacity(WINDOWS);
    for turn in 0..WINDOWS {
        let first = night.number(u32::try_from(turn).expect("a few"), Draw::WallWindow) % WINDOWS;
        let mut left = (0..WINDOWS)
            .map(|asked| (first + asked * NEXT_ASKED) % WINDOWS)
            .filter(|window| !order.contains(window));
        let last = &order[turn.saturating_sub(APART_FROM_THE_LAST)..];
        let is_apart = |window: &usize| last.iter().all(|&other| !are_neighbours(*window, other));
        // For the last windows drawn only neighbours may be left. Those come on at dusk or stay
        // dark; they never change in the night.
        let window = left.clone().find(is_apart).or_else(|| left.next());
        order.push(window.expect("a window is left for each turn"));
    }
    order
}

/// The wall is a ring: its last window stands beside its first.
fn are_neighbours(one: usize, other: usize) -> bool {
    [1, WINDOWS - 1].contains(&one.abs_diff(other))
}

/// The tick at which it is the turn of `place`, of `count` that follow each other at even steps.
fn at_its_turn(time: [f32; 2], place: usize, count: usize) -> f32 {
    #[expect(clippy::cast_precision_loss, reason = "at most a wall of windows")]
    let way = (place as f32 + 0.5) / count as f32;
    between(time, way)
}

#[cfg(test)]
mod tests {
    use super::super::evening::Hour;
    use super::*;

    const NIGHTS: u32 = 400;

    fn nights() -> impl Iterator<Item = Night> {
        (0..NIGHTS).map(Night::numbered)
    }

    /// Every eighth of a tick, twice in a frame at the usual speed.
    fn eighths(from: u16, to: u16) -> impl Iterator<Item = f32> {
        (from * 8..to * 8).map(|at| f32::from(at) / 8.0)
    }

    fn shares(burning: &[(usize, Span)], tick: f32) -> [f32; WINDOWS] {
        let mut shares = [0.0; WINDOWS];
        for &(window, span) in burning {
            shares[window] = span.share(Hour(tick % 240.0));
        }
        shares
    }

    fn lit(shares: [f32; WINDOWS]) -> usize {
        shares.iter().filter(|&&share| share >= 0.5).count()
    }

    #[test]
    fn all_night_twelve_to_sixteen_windows_burn() {
        let mut seen = [false; WINDOWS + 1];
        for night in nights() {
            let burning = burning(night);
            for tick in eighths(200, 250) {
                let lit = lit(shares(&burning, tick));
                assert!((12..=16).contains(&lit), "{night:?} at {tick}: {lit}");
                seen[lit] = true;
            }
        }
        assert!(seen[12..=16].iter().all(|&seen| seen), "{seen:?}");
    }

    #[test]
    fn at_dusk_they_come_on_one_by_one_and_at_dawn_they_go_out_so() {
        for night in nights() {
            let burning = burning(night);
            let at = |tick| lit(shares(&burning, tick));
            for (first, last, is_dusk) in [(180, 200, true), (250, 268, false)] {
                for tick in eighths(first, last) {
                    let (before, after) = (at(tick), at(tick + 0.125));
                    let step = if is_dusk {
                        after - before
                    } else {
                        before - after
                    };
                    assert!(step <= 1, "{night:?} at {tick}: {before} to {after}");
                }
            }
            assert_eq!([at(180.0), at(268.0)], [0, 0], "{night:?}");
        }
    }

    #[test]
    fn by_day_none_burns() {
        for burning in nights().map(burning) {
            for tick in eighths(28, 181) {
                assert_eq!(shares(&burning, tick), [0.0; WINDOWS], "{tick}");
            }
        }
    }

    #[test]
    fn two_to_four_times_a_night_one_goes_out_and_another_comes_on() {
        let mut seen = [0; 5];
        for night in nights() {
            let burning = burning(night);
            let is_in_the_night = |tick: f32| (200.0..=240.0).contains(&tick);
            let out = burning.iter().filter(|(_, span)| is_in_the_night(span.out));
            let on = burning.iter().filter(|(_, span)| is_in_the_night(span.on));
            let (out, on) = (out.count(), on.count());
            assert_eq!(out, on, "{night:?}");
            seen[out] += 1;
        }
        assert_eq!(seen[..2], [0, 0]);
        assert!(seen[2..].iter().all(|&nights| nights > 80), "{seen:?}");
    }

    #[test]
    fn no_two_neighbours_change_at_the_same_moment() {
        for night in nights() {
            let burning = burning(night);
            for tick in eighths(200, 240) {
                let [before, after] = [tick, tick + 0.125].map(|tick| shares(&burning, tick));
                let changes = |window: usize| (before[window] - after[window]).abs() > 0.0;
                for window in 0..WINDOWS {
                    let next = (window + 1) % WINDOWS;
                    assert!(!(changes(window) && changes(next)), "{night:?} at {tick}");
                }
            }
        }
    }

    #[test]
    fn a_neighbour_of_a_window_that_changed_waits_a_good_while() {
        for night in nights() {
            let burning = burning(night);
            let changed: Vec<(usize, f32)> = burning
                .iter()
                .flat_map(|&(window, span)| [(window, span.on), (window, span.out)])
                .filter(|(_, tick)| (200.0..=240.0).contains(tick))
                .collect();
            for (at, &(one, first)) in changed.iter().enumerate() {
                for &(other, second) in &changed[at + 1..] {
                    let waited = (first - second).abs();
                    let is_close = are_neighbours(one, other) && waited < 8.0;
                    assert!(!is_close, "{night:?}: {one} and {other}, {waited} ticks");
                }
            }
        }
    }

    #[test]
    fn a_window_never_blinks() {
        for night in nights() {
            let burning = burning(night);
            let mut windows: Vec<usize> = burning.iter().map(|&(window, _)| window).collect();
            windows.sort_unstable();
            windows.dedup();
            assert_eq!(
                windows.len(),
                burning.len(),
                "one comes on twice in {night:?}"
            );
            let shortest = burning.iter().map(|(_, span)| span.out - span.on);
            let shortest = shortest.fold(f32::MAX, f32::min);
            assert!(shortest > 16.0, "{night:?}: {shortest}");
        }
    }

    #[test]
    fn a_window_that_changes_in_the_night_does_so_softly() {
        for burning in nights().map(burning) {
            for tick in eighths(200, 240) {
                let [before, after] = [tick, tick + 0.125].map(|tick| shares(&burning, tick));
                for (before, after) in before.iter().zip(after) {
                    assert!((before - after).abs() < 0.07, "{tick}: {before} to {after}");
                }
            }
        }
    }

    #[test]
    fn nights_differ_and_the_same_night_is_the_same_again() {
        let windows = |night| -> Vec<usize> {
            let burning = burning(Night::numbered(night));
            burning.into_iter().map(|(window, _)| window).collect()
        };
        assert_eq!(windows(7), windows(7));
        for night in 0..NIGHTS {
            assert_ne!(windows(night), windows(night + 1), "{night}");
        }
    }

    #[test]
    fn over_many_nights_each_window_burns_and_each_rests() {
        let mut lit = [0_u32; WINDOWS];
        for (window, _) in nights().flat_map(burning) {
            lit[window] += 1;
        }
        let share = NIGHTS / 10;
        let is_fair = |&nights: &u32| (6 * share..10 * share).contains(&nights);
        assert!(lit.iter().all(is_fair), "{lit:?}");
    }

    #[test]
    fn the_wall_is_known_by_the_numbers_of_its_windows() {
        assert_eq!(place_of("weigh-house", 26), None);
        assert_eq!(place_of("weigh-house", 27), Some(0));
        assert_eq!(place_of("weigh-house", 46), Some(19));
        assert_eq!(place_of("weigh-house", 47), None);
        assert_eq!(place_of("rc-10-compass-vault", 30), None);
    }
}
