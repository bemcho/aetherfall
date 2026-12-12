use serde::{Deserialize, Serialize};
pub type HomeTick = u32;
pub type Day = u16;
pub type BenchDays = u16;
pub const HOME_TICK_HZ: u32 = 4; // V2 L479, L1454
pub const TICKS_PER_DAY: HomeTick = 240; // V2 L1093, L1454
pub const DUSK_TICK: HomeTick = 180; // V2 L1455
const TICKS_PER_PHASE: HomeTick = TICKS_PER_DAY / 4; // V2 L481
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub enum DayPhase {
    Dawn,
    Work,
    Commons,
    Night,
}
pub fn day_of(tick: HomeTick) -> Day {
    Day::try_from(tick / TICKS_PER_DAY + 1).expect("home day exceeds Day range")
}
pub fn tick_of_day(tick: HomeTick) -> HomeTick {
    tick % TICKS_PER_DAY
}
pub fn phase_of(tick: HomeTick) -> DayPhase {
    match tick_of_day(tick) / TICKS_PER_PHASE {
        0 => DayPhase::Dawn,
        1 => DayPhase::Work,
        2 => DayPhase::Commons,
        _ => DayPhase::Night,
    }
}
pub fn dawn_of(day: Day) -> HomeTick {
    HomeTick::from(day - 1) * TICKS_PER_DAY
}
pub fn dusk_of(day: Day) -> HomeTick {
    dawn_of(day) + DUSK_TICK
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_day_is_240_ticks_and_60_seconds() {
        assert_eq!(TICKS_PER_DAY, 240);
        assert_eq!(TICKS_PER_DAY / HOME_TICK_HZ, 60);
    }
    #[test]
    fn the_phases_change_every_60_ticks() {
        use DayPhase::*;
        assert_eq!(
            [0, 59, 60, 119, 120, 179, 180, 239, 240, 420].map(phase_of),
            [
                Dawn, Dawn, Work, Work, Commons, Commons, Night, Night, Dawn, Night
            ]
        );
    }
    #[test]
    fn days_and_ticks_agree() {
        assert_eq!([0, 239, 240].map(day_of), [1, 1, 2]);
        assert_eq!(tick_of_day(2345), 185);
        assert_eq!([1, 10].map(dawn_of), [0, 2160]);
        assert_eq!([1, 10].map(dusk_of), [DUSK_TICK, 2340]);
    }
}
