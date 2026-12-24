use crate::time::HOME_TICK_HZ;
pub const FIXED_STEPS_PER_HOME_TICK: u32 = af_sim::fixed::TICK_HZ / HOME_TICK_HZ;
/// How many times the normal pace `HomeSpeed::Two` is.
pub const DOUBLE_MULTIPLIER: u32 = 2;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HomeSpeed {
    Paused,
    One,
    Two,
    Three,
}
pub struct HomeRate {
    acc: u32,
    fast: u32,
}
impl HomeRate {
    pub fn new(fast_multiplier: u32) -> Self {
        Self {
            acc: 0,
            fast: fast_multiplier,
        }
    }
    pub fn advance(&mut self, speed: HomeSpeed) -> u32 {
        let increment = match speed {
            HomeSpeed::Paused => return 0,
            HomeSpeed::One => 1,
            HomeSpeed::Two => DOUBLE_MULTIPLIER,
            HomeSpeed::Three => self.fast,
        };
        let total = u64::from(self.acc) + u64::from(increment);
        let steps = u64::from(FIXED_STEPS_PER_HOME_TICK);
        self.acc = (total % steps) as u32;
        (total / steps) as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use HomeSpeed::*;
    #[test]
    fn one_home_tick_per_five_fixed_steps_at_1x() {
        let mut rate = HomeRate::new(3);
        assert_eq!(
            [One; 10].map(|s| rate.advance(s)),
            [0, 0, 0, 0, 1, 0, 0, 0, 0, 1]
        );
    }
    #[test]
    fn two_home_ticks_per_five_fixed_steps_at_2x() {
        let mut rate = HomeRate::new(3);
        assert_eq!([Two; 5].map(|s| rate.advance(s)), [0, 0, 1, 0, 1]);
    }
    #[test]
    fn a_change_of_speed_keeps_the_remainder() {
        let mut rate = HomeRate::new(3);
        assert_eq!([Two, Two, One].map(|s| rate.advance(s)), [0, 0, 1]);
        assert_eq!([Two, Three].map(|s| rate.advance(s)), [0, 1]);
    }
    #[test]
    fn three_home_ticks_per_five_fixed_steps_at_3x() {
        let mut rate = HomeRate::new(3);
        assert_eq!([Three; 5].map(|s| rate.advance(s)), [0, 1, 0, 1, 1]);
    }
    #[test]
    fn pausing_keeps_the_remainder() {
        let mut rate = HomeRate::new(3);
        for speed in [One; 3].into_iter().chain([Paused; 10]) {
            assert_eq!(rate.advance(speed), 0);
        }
        assert_eq!(rate.advance(One), 0);
        assert_eq!(rate.advance(One), 1);
    }
}
