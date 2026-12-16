//! Where the Table's walkers stand and how many show (V2 L1524, L1529): fixed paths with no path
//! finding, flows or needs (V2 L1106). Points are map metres, east and south.

use af_home::{
    ledger::Bench,
    time::{DayPhase, HomeTick, TICKS_PER_DAY},
};
use serde::Deserialize;

/// A day has four equal phases (V2 L481).
pub(super) const TICKS_PER_PHASE: HomeTick = TICKS_PER_DAY / 4;

const WHOLE_CROWD_PM: u32 = 1_000;

/// The thousandths of the street walkers that show in each phase.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhaseCounts {
    pub dawn_pm: u16,
    pub work_pm: u16,
    pub commons_pm: u16,
    pub night_pm: u16,
}

impl PhaseCounts {
    fn during(&self, phase: DayPhase) -> u16 {
        match phase {
            DayPhase::Dawn => self.dawn_pm,
            DayPhase::Work => self.work_pm,
            DayPhase::Commons => self.commons_pm,
            DayPhase::Night => self.night_pm,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WalkerRules {
    pub count: u16,
    pub per_hall: u8,
    pub speed_cm_s: u32,
    pub visible: PhaseCounts,
    /// How long a phase takes to move from the previous phase's count to its own.
    pub ramp_ticks: u32,
    /// How far outside a hall's walls its crew walks.
    pub hall_loop_offset_m: u32,
    pub height_cm: u32,
}

impl WalkerRules {
    pub fn speed_m_s(&self) -> f32 {
        self.speed_cm_s as f32 / 100.0
    }

    pub fn height_m(&self) -> f32 {
        self.height_cm as f32 / 100.0
    }

    fn shown_during(&self, phase: DayPhase) -> i64 {
        let shown = u32::from(self.count) * u32::from(self.visible.during(phase)) / WHOLE_CROWD_PM;
        i64::from(shown)
    }
}

/// The stair segment `walker` keeps to.
pub fn segment_of(walker: u16, segments: usize) -> usize {
    usize::from(walker) % segments
}

/// Where `walker` is after `walk_s` seconds of walking there and back along `a` to `b`. Walkers
/// start spread along the round trip, the odd ones from `b`.
pub fn street_point(
    a: [f32; 2],
    b: [f32; 2],
    walker: u16,
    walk_s: f32,
    speed_m_s: f32,
) -> [f32; 2] {
    let (start, end) = if walker.is_multiple_of(2) {
        (a, b)
    } else {
        (b, a)
    };
    let length = (end[0] - start[0]).hypot(end[1] - start[1]);
    let round_trip = length * 2.0;
    let head_start = (u32::from(walker) * 37 % 100) as f32 / 100.0 * round_trip;
    let walked = (head_start + walk_s * speed_m_s).rem_euclid(round_trip);
    let from_start = walked.min(round_trip - walked);
    between(start, end, from_start / length)
}

/// How many street walkers show at `tick_of_day`, which lies in `phase`.
pub fn visible_walkers(rules: &WalkerRules, phase: DayPhase, tick_of_day: HomeTick) -> u16 {
    let before = rules.shown_during(phase_before(phase));
    let after = rules.shown_during(phase);
    let elapsed = (tick_of_day % TICKS_PER_PHASE).min(rules.ramp_ticks);
    let shown = before + (after - before) * i64::from(elapsed) / i64::from(rules.ramp_ticks);
    u16::try_from(shown).expect("a share of the walkers fits their count")
}

fn phase_before(phase: DayPhase) -> DayPhase {
    match phase {
        DayPhase::Dawn => DayPhase::Night,
        DayPhase::Work => DayPhase::Dawn,
        DayPhase::Commons => DayPhase::Work,
        DayPhase::Night => DayPhase::Commons,
    }
}

/// What the walkers at a Bench hall do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HallCrew {
    Working,
    Idle,
    /// The Bench has gone to the nurse, the net or the rim.
    Away,
}

pub fn hall_crew(bench: &Bench) -> HallCrew {
    if bench.away.is_some() {
        HallCrew::Away
    } else if bench.project.is_some() {
        HallCrew::Working
    } else {
        HallCrew::Idle
    }
}

/// Where the walker in `slot` of a hall's `per_hall` is on the loop `offset_m` outside the hall's
/// walls. Slots are evenly spaced; a crew that is not `moving` stands at them.
#[expect(
    clippy::too_many_arguments,
    reason = "the signature M17 Task 9 fixes for this function"
)]
pub fn hall_point(
    centre: [f32; 2],
    size: [f32; 2],
    offset_m: f32,
    slot: u8,
    per_hall: u8,
    walk_s: f32,
    speed_m_s: f32,
    moving: bool,
) -> [f32; 2] {
    let [width, depth] = size.map(|side| side + offset_m * 2.0);
    let perimeter = (width + depth) * 2.0;
    let slot_m = f32::from(slot) / f32::from(per_hall) * perimeter;
    let walked_m = if moving { walk_s * speed_m_s } else { 0.0 };
    let [east, south] = loop_point(width, depth, (slot_m + walked_m).rem_euclid(perimeter));
    [
        centre[0] - width * 0.5 + east,
        centre[1] - depth * 0.5 + south,
    ]
}

/// The point `along` metres round a `width` by `depth` rectangle from its north-west corner,
/// first east, then south, west and north.
fn loop_point(width: f32, depth: f32, along: f32) -> [f32; 2] {
    if along < width {
        [along, 0.0]
    } else if along < width + depth {
        [width, along - width]
    } else if along < width * 2.0 + depth {
        [width * 2.0 + depth - along, depth]
    } else {
        [0.0, (width + depth) * 2.0 - along]
    }
}

fn between(from: [f32; 2], to: [f32; 2], fraction: f32) -> [f32; 2] {
    [0, 1].map(|axis| from[axis] + (to[axis] - from[axis]) * fraction)
}

#[cfg(test)]
mod tests {
    use af_home::{
        ids::{BenchId, ProjectId},
        ledger::{Away, AwayReason},
        time::{phase_of, tick_of_day},
    };

    use super::*;
    use crate::home::layout::builtin_table;

    const SPEED_M_S: f32 = 1.4;

    fn assert_near(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 0.01,
            "{actual} is not {expected}"
        );
    }

    fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
        (b[0] - a[0]).hypot(b[1] - a[1])
    }

    fn shown_at(tick: HomeTick) -> u16 {
        visible_walkers(&builtin_table().walkers, phase_of(tick), tick_of_day(tick))
    }

    #[test]
    fn a_walker_stays_on_its_segment() {
        let (a, b) = ([-480.0, 320.0], [-400.0, 20.0]);
        for walker in 0..200 {
            for second in 0..600_u16 {
                let at = street_point(a, b, walker, f32::from(second), SPEED_M_S);
                // On the segment, the two parts add up to the whole.
                assert_near(distance(a, at) + distance(at, b), distance(a, b));
            }
        }
    }

    #[test]
    fn even_walkers_start_from_a_and_odd_ones_from_b_and_both_turn_back() {
        let (a, b) = ([0.0, 0.0], [100.0, 0.0]);
        let east = |walker, walk_s| street_point(a, b, walker, walk_s, 1.0)[0];
        assert_near(east(0, 0.0), 0.0);
        assert_near(east(0, 60.0), 60.0);
        assert_near(east(0, 130.0), 70.0);
        assert_near(east(0, 200.0), 0.0);
        // Walker 1 has a head start of 37 hundredths of the 200 m round trip.
        assert_near(east(1, 0.0), 26.0);
        assert_near(east(1, 10.0), 16.0);
    }

    #[test]
    fn the_walkers_are_dealt_over_every_segment() {
        assert_eq!(
            [0, 1, 11, 12, 199].map(|id| segment_of(id, 12)),
            [0, 1, 11, 0, 7]
        );
    }

    #[test]
    fn dawn_and_commons_show_200_walkers_and_work_80_and_night_40() {
        assert_eq!([30, 90, 150, 210].map(shown_at), [200, 80, 200, 40]); // V2 L1529
    }

    #[test]
    fn the_count_ramps_over_the_first_20_ticks_of_a_phase() {
        assert_eq!([59, 60, 70, 80, 119].map(shown_at), [200, 200, 140, 80, 80]);
        // Dawn ramps up from the night before.
        assert_eq!([0, 10, 20].map(shown_at), [40, 120, 200]);
    }

    #[test]
    fn an_away_bench_has_an_away_crew_and_an_idle_one_an_idle_crew() {
        let idle = Bench {
            id: BenchId(1),
            project: None,
            away: None,
        };
        let working = Bench {
            project: Some(ProjectId(3)),
            ..idle
        };
        let away = Bench {
            away: Some(Away {
                back_on: 27,
                reason: AwayReason::Nursing,
                pay_on_return: 0,
            }),
            ..working
        };
        assert_eq!(hall_crew(&idle), HallCrew::Idle);
        assert_eq!(hall_crew(&working), HallCrew::Working);
        assert_eq!(hall_crew(&away), HallCrew::Away);
    }

    const CENTRE: [f32; 2] = [-60.0, 270.0];
    const SIZE: [f32; 2] = [90.0, 60.0];
    const OFFSET_M: f32 = 4.0;
    const PER_HALL: u8 = 12;

    fn crew_point(slot: u8, walk_s: f32, moving: bool) -> [f32; 2] {
        hall_point(
            CENTRE, SIZE, OFFSET_M, slot, PER_HALL, walk_s, SPEED_M_S, moving,
        )
    }

    #[test]
    fn a_working_crew_walks_the_loop_4_m_outside_the_walls() {
        for slot in 0..PER_HALL {
            for second in 0..600_u16 {
                let [east, south] = crew_point(slot, f32::from(second), true);
                // How far outside the nearer pair of walls: 4 m on one axis, no more on the other.
                let outside = [
                    (east - CENTRE[0]).abs() - SIZE[0] * 0.5,
                    (south - CENTRE[1]).abs() - SIZE[1] * 0.5,
                ];
                assert_near(outside[0].max(outside[1]), OFFSET_M);
            }
        }
        let step = distance(crew_point(0, 0.0, true), crew_point(0, 1.0, true));
        assert_near(step, SPEED_M_S);
    }

    #[test]
    fn an_idle_crew_stands_at_its_slots() {
        for slot in 0..PER_HALL {
            let standing = crew_point(slot, 0.0, false);
            assert_eq!(crew_point(slot, 500.0, false), standing);
            assert_eq!(crew_point(slot, 0.0, true), standing);
            for other in 0..slot {
                assert!(distance(crew_point(other, 0.0, false), standing) > 1.0);
            }
        }
    }
}
