//! The capture clock: frame n stands at n / fps seconds, rounded down to a
//! nanosecond, whatever the machine takes to draw it.

use std::{num::NonZeroU32, time::Duration};

const NANOS_PER_SECOND: u64 = 1_000_000_000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct FrameClock {
    fps: NonZeroU32,
}

impl FrameClock {
    pub(super) fn new(fps: NonZeroU32) -> Self {
        Self { fps }
    }

    /// The time of `frame`, counted from the first frame.
    pub(super) fn at(self, frame: u32) -> Duration {
        // A u32 of frames times a billion stays inside a u64.
        let nanos = u64::from(frame) * NANOS_PER_SECOND / u64::from(self.fps.get());
        Duration::from_nanos(nanos)
    }

    /// The time from the frame before to `frame`; the first frame takes none.
    /// Steps are differences of frame times, so rounding never adds up.
    pub(super) fn step_to(self, frame: u32) -> Duration {
        match frame.checked_sub(1) {
            Some(before) => self.at(frame) - self.at(before),
            None => Duration::ZERO,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR_S: u32 = 3600;

    fn clock(fps: u32) -> FrameClock {
        FrameClock::new(NonZeroU32::new(fps).unwrap())
    }

    #[test]
    fn the_steps_of_an_hour_add_up_to_every_frame_time() {
        for fps in [24, 30, 60] {
            let clock = clock(fps);
            let mut elapsed = Duration::ZERO;
            for frame in 0..=HOUR_S * fps {
                elapsed += clock.step_to(frame);
                let exact = u64::from(frame) * 1_000_000_000 / u64::from(fps);
                assert_eq!(elapsed, Duration::from_nanos(exact), "{fps} fps, {frame}");
            }
            assert_eq!(elapsed, Duration::from_secs(u64::from(HOUR_S)), "{fps} fps");
        }
    }

    #[test]
    fn at_60_fps_a_20_hz_tick_falls_on_every_third_frame() {
        let clock = clock(60);
        let tick = Duration::from_millis(50);
        for ticks in 1..=1200_u32 {
            assert_eq!(clock.at(3 * ticks), tick * ticks);
            assert!(clock.at(3 * ticks - 1) < tick * ticks);
        }
    }
}
