use std::time::Duration;

pub(super) const HZ: u128 = 120;
pub(super) const MAX_STEPS: u32 = 8;
const SECOND: u128 = 1_000_000_000;

#[derive(Default)]
pub(super) struct Clock {
    fraction: u128,
}

impl Clock {
    pub(super) fn take(&mut self, elapsed: Duration, active: bool) -> (u32, u128) {
        if !active {
            self.fraction = 0;
            return (0, 0);
        }
        let scaled = self.fraction + elapsed.as_nanos() * HZ;
        self.fraction = scaled % SECOND;
        let due = scaled / SECOND;
        let steps = due.min(u128::from(MAX_STEPS)) as u32;
        (steps, due - u128::from(steps))
    }

    pub(super) fn alpha(&self) -> f32 {
        self.fraction as f32 / SECOND as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soldiers_probe_partitions_one_second_exactly() {
        for split_ms in [[16, 24, 10], [4, 45, 1], [1, 1, 48]] {
            let mut clock = Clock::default();
            let mut physics_steps = 0;
            for ms in split_ms.into_iter().cycle().take(60) {
                let (steps, dropped) = clock.take(Duration::from_millis(ms), true);
                assert_eq!(dropped, 0);
                physics_steps += steps;
            }
            assert_eq!((physics_steps, clock.fraction), (120, 0));
        }
    }

    #[test]
    fn soldiers_probe_alpha_stays_below_one_at_the_step_boundary() {
        let mut clock = Clock::default();
        assert_eq!(clock.take(Duration::from_nanos(8_333_333), true), (0, 0));
        assert_eq!(clock.fraction, 999_999_960);
        assert!((0.99..1.0).contains(&clock.alpha()));

        assert_eq!(clock.take(Duration::from_nanos(1), true), (1, 0));
        assert_eq!(clock.fraction, 80);
        assert!((0.0..0.000_001).contains(&clock.alpha()));
    }

    #[test]
    fn soldiers_probe_drops_steps_only_above_the_cap() {
        let mut clock = Clock::default();
        assert_eq!(clock.take(Duration::from_nanos(66_666_667), true), (8, 0));
        assert_eq!(clock.take(Duration::from_millis(75), true), (8, 1));
        assert_eq!(clock.take(Duration::ZERO, true), (0, 0));
    }

    #[test]
    fn soldiers_probe_discards_idle_pause_and_overload_debt() {
        let mut clock = Clock::default();
        assert_eq!(clock.take(Duration::from_millis(8), true), (0, 0));
        assert_eq!(clock.take(Duration::from_secs(2), false), (0, 0));
        assert_eq!(clock.take(Duration::from_millis(2), true), (0, 0));
        assert_eq!(clock.take(Duration::from_secs(1), true), (8, 112));
        assert_eq!(clock.take(Duration::ZERO, true), (0, 0));
        assert_eq!(clock.take(Duration::from_millis(7), true), (1, 0));
    }
}
