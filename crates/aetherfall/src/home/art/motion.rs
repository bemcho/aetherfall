//! Presentation samples for the Table's workshop steam, banners and distant flash.
//!
//! Start a fresh clock on Home entry. Feed it presentation deltas and the pause
//! and accessibility state. Keep one card per steam slot for the visit and apply
//! flash opacity only to the distant sky mask.

use std::{array, f64::consts::TAU, time::Duration};

use crate::AetherfallPlugin;

pub(in crate::home) const WORKSHOPS: usize = 2;
pub(in crate::home) const STEAM_PER_WORKSHOP: usize = 12;
pub(in crate::home) const STEAM_MAX_OPACITY: f32 = 0.22;
const BANNER_HZ: f64 = 0.3;
const BANNER_HEM_LIMIT_M: f32 = 0.6;
const FLASH_DURATION: Duration = Duration::from_millis(400);
const FLASH_FIRST_S: u64 = 18;
// Event starts within the repeating schedule. The last-to-first gap is 18 s.
const FLASH_STARTS_S: [u64; 5] = [0, 27, 48, 80, 104];
const FLASH_CYCLE_S: u64 = 122;

#[derive(Default)]
pub(crate) struct MotionClock {
    elapsed: Duration,
}

#[derive(Clone, Copy)]
pub(crate) struct MotionPreferences {
    pub(crate) reduced_motion: bool,
    pub(crate) flashes_enabled: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct SteamSample {
    /// Camera-facing card offset from its workshop flue, in local metres.
    pub(crate) offset_m: [f32; 3],
    pub(crate) size_m: f32,
    pub(crate) opacity: f32,
}

#[derive(Debug, Default, PartialEq)]
pub(crate) struct MotionFrame {
    pub(crate) steam: [[SteamSample; STEAM_PER_WORKSHOP]; WORKSHOPS],
    /// Signed world-metre hem offsets for banner MeshTags 0 and 1.
    pub(crate) banner_hem_m: [f32; 2],
    /// Opacity of a local sky mask.
    pub(crate) flash_opacity: f32,
}

impl MotionClock {
    /// A pause holds the sample. Accessibility settings apply immediately even
    /// during a pause. Reduced motion holds the clock and displays the rest pose.
    pub(crate) fn advance(
        &mut self,
        delta: Duration,
        paused: bool,
        preferences: MotionPreferences,
    ) -> MotionFrame {
        if preferences.reduced_motion {
            return MotionFrame::default();
        }
        if !paused {
            self.elapsed = self.elapsed.saturating_add(delta);
        }

        let seconds = self.elapsed.as_secs_f64();
        let phase = (seconds * BANNER_HZ).fract() * TAU;
        MotionFrame {
            steam: array::from_fn(|workshop| {
                array::from_fn(|slot| steam_sample(seconds, workshop, slot))
            }),
            banner_hem_m: [phase.sin() as f32, phase.cos() as f32]
                .map(|wave| wave * BANNER_HEM_LIMIT_M),
            flash_opacity: if preferences.flashes_enabled {
                AetherfallPlugin::flash_opacity(self.elapsed)
            } else {
                0.0
            },
        }
    }
}

fn steam_sample(seconds: f64, workshop: usize, slot: usize) -> SteamSample {
    let lifetime_s = 2.0 + 2.0 * slot as f64 / (STEAM_PER_WORKSHOP - 1) as f64;
    let stagger = (slot * WORKSHOPS + workshop) as f64 / (STEAM_PER_WORKSHOP * WORKSHOPS) as f64;
    let age = (seconds / lifetime_s + stagger).fract() as f32;
    SteamSample {
        offset_m: steam_offset(age, workshop, slot),
        size_m: steam_size(age, workshop, slot),
        opacity: steam_opacity(age, workshop, slot),
    }
}

fn steam_opacity(age: f32, workshop: usize, slot: usize) -> f32 {
    // Five permutes the 12 peak ages within each workshop. The flues start at different ranks.
    let rank = (slot * 5 + workshop * 3) % STEAM_PER_WORKSHOP;
    let peak_age = 0.44 + 0.12 * rank as f64 / (STEAM_PER_WORKSHOP - 1) as f64;
    let age = f64::from(age);
    let distance = if age <= peak_age {
        (peak_age - age) / peak_age
    } else {
        (age - peak_age) / (1.0 - peak_age)
    };
    let distance_squared = distance * distance;
    // Each side has zero slope at the peak and at the invisible end. Its mean
    // is 2/3 of the ceiling, so stretching the two sides keeps the old cycle mean.
    let fade = (1.0 - distance_squared).powi(2) * (1.0 + 1.75 * distance_squared);
    (f64::from(STEAM_MAX_OPACITY) * fade) as f32
}

fn steam_size(age: f32, workshop: usize, slot: usize) -> f32 {
    let card_count = WORKSHOPS * STEAM_PER_WORKSHOP;
    // Seven permutes the 24 ranks, so the width biases average to zero at each height.
    let rank = (slot * WORKSHOPS + workshop) * 7 % card_count;
    let bias = 2.0 * rank as f64 / (card_count - 1) as f64 - 1.0;
    let age = f64::from(age);
    // The variation vanishes at both ends and changes the base slope by at most 3.2 m per unit age.
    (2.0 + 4.0 * age + 3.2 * bias * age * (1.0 - age)) as f32
}

fn steam_offset(age: f32, workshop: usize, slot: usize) -> [f32; 3] {
    let phase = TAU as f32 * (0.5 * age + 0.37 * slot as f32 + 0.125 * workshop as f32);
    let (curl_x, curl_z) = phase.sin_cos();
    let wind = 0.76 * age;
    // Both flues share the wind at the roof. The slot curl and flue lean grow with height.
    let spread = age * age;
    let flue_lean = 0.04 * (2.0 * workshop as f32 - 1.0);
    [
        2.4 * (wind + spread * (0.18 * curl_x + flue_lean)),
        11.0 * age,
        0.8 * (wind + spread * 0.18 * curl_z),
    ]
}

impl AetherfallPlugin {
    /// Samples the Home flash schedule from both sky module registrations.
    pub(crate) fn flash_opacity(elapsed: Duration) -> f32 {
        let Some(seconds_since_first) = elapsed.as_secs().checked_sub(FLASH_FIRST_S) else {
            return 0.0;
        };

        let age = elapsed.subsec_nanos();
        if FLASH_STARTS_S.contains(&(seconds_since_first % FLASH_CYCLE_S))
            && age < FLASH_DURATION.subsec_nanos()
        {
            let progress = age as f32 / FLASH_DURATION.subsec_nanos() as f32;
            return progress * (1.0 - progress);
        }
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL_MOTION: MotionPreferences = MotionPreferences {
        reduced_motion: false,
        flashes_enabled: true,
    };

    #[test]
    fn table_art_motion_pause_holds_samples_and_resumes_without_catch_up() {
        let mut clock = MotionClock::default();
        let before = clock.advance(Duration::from_millis(18_200), false, FULL_MOTION);
        assert!(before.flash_opacity > 0.0);
        assert_eq!(
            clock.advance(Duration::from_secs(90), true, FULL_MOTION),
            before
        );

        let resumed = clock.advance(Duration::from_millis(100), false, FULL_MOTION);
        let expected =
            MotionClock::default().advance(Duration::from_millis(18_300), false, FULL_MOTION);
        assert_eq!(resumed, expected);
        assert_ne!(resumed, before);
    }

    #[test]
    fn table_art_reduced_motion_rests_both_banners_and_hides_steam_and_flash() {
        let mut clock = MotionClock::default();
        let before = clock.advance(Duration::from_millis(18_200), false, FULL_MOTION);
        assert!(before.flash_opacity > 0.0);
        assert!(before.steam.iter().flatten().any(|card| card.opacity > 0.0));
        assert!(before.banner_hem_m.iter().any(|offset| offset.abs() > 0.0));

        let reduced = MotionPreferences {
            reduced_motion: true,
            ..FULL_MOTION
        };
        for paused in [true, false] {
            assert_eq!(
                clock.advance(Duration::from_secs(5), paused, reduced),
                MotionFrame::default(),
            );
        }
        assert_eq!(clock.advance(Duration::ZERO, false, FULL_MOTION), before);
    }

    #[test]
    fn table_art_disabled_flashes_leave_steam_and_banner_timing_intact() {
        let mut clock = MotionClock::default();
        let before = clock.advance(Duration::from_millis(18_200), false, FULL_MOTION);
        assert!(before.flash_opacity > 0.0);

        let mut expected = before;
        expected.flash_opacity = 0.0;
        let disabled = MotionPreferences {
            flashes_enabled: false,
            ..FULL_MOTION
        };
        assert_eq!(
            clock.advance(Duration::from_secs(90), true, disabled),
            expected
        );

        let later = clock.advance(Duration::from_millis(27_000), false, disabled);
        let mut enabled =
            MotionClock::default().advance(Duration::from_millis(45_200), false, FULL_MOTION);
        assert!(enabled.flash_opacity > 0.0);
        assert_eq!(clock.advance(Duration::ZERO, false, FULL_MOTION), enabled);
        enabled.flash_opacity = 0.0;
        assert_eq!(later, enabled);
        assert_ne!(later, expected);
    }

    #[test]
    fn table_art_motion_bounds_samples_and_restarts_each_home_visit() {
        let mut clock = MotionClock::default();
        let entry = clock.advance(Duration::ZERO, false, FULL_MOTION);
        let quarter_period = clock.advance(Duration::from_millis(833), false, FULL_MOTION);
        assert!((quarter_period.banner_hem_m[0] - 0.6).abs() < 0.001);
        assert!(quarter_period.banner_hem_m[1].abs() < 0.001);

        for _ in 0..720 {
            let sample = clock.advance(Duration::from_millis(137), false, FULL_MOTION);
            assert_eq!(sample.steam.iter().flatten().count(), 24);
            for workshop in sample.steam {
                assert!(workshop.iter().any(|card| card.opacity > 0.0));
                for card in workshop {
                    assert!((0.0..=0.22).contains(&card.opacity));
                    assert!((2.0..=6.0).contains(&card.size_m));
                    assert!((0.0..=11.0).contains(&card.offset_m[1]));
                }
            }
            assert!(sample.banner_hem_m.iter().all(|offset| offset.abs() <= 0.6));
            assert!((0.0..=0.25).contains(&sample.flash_opacity));
        }
        assert_eq!(
            MotionClock::default().advance(Duration::ZERO, false, FULL_MOTION),
            entry
        );
    }

    #[test]
    fn table_art_steam_paths_curve_as_the_cards_rise() {
        for workshop in 0..WORKSHOPS {
            for slot in 0..STEAM_PER_WORKSHOP {
                let [low, middle, high] =
                    [0.25, 0.5, 0.75].map(|age| steam_offset(age, workshop, slot));
                let x = middle[0] - (low[0] + high[0]) * 0.5;
                let z = middle[2] - (low[2] + high[2]) * 0.5;
                assert!(x.hypot(z) > 0.01, "workshop {workshop}, slot {slot}");
            }
        }
    }

    #[test]
    fn table_art_steam_spreads_within_the_original_downwind_envelope() {
        for workshop in 0..WORKSHOPS {
            let width = |age| {
                let mut min = steam_offset(age, workshop, 0)[0];
                let mut max = min;
                for slot in 1..STEAM_PER_WORKSHOP {
                    let x = steam_offset(age, workshop, slot)[0];
                    min = min.min(x);
                    max = max.max(x);
                }
                max - min
            };
            assert!(width(0.05) < 0.003);
            assert!(width(0.75) > 0.4);

            for slot in 0..STEAM_PER_WORKSHOP {
                let mut previous = [0.0; 3];
                for step in 0..=100 {
                    let age = step as f32 / 100.0;
                    let offset = steam_offset(age, workshop, slot);
                    assert!((previous[0]..=2.4 * age).contains(&offset[0]));
                    assert!((previous[2]..=0.8 * age).contains(&offset[2]));
                    previous = offset;
                }
            }
        }
        assert_ne!(steam_offset(0.75, 0, 0), steam_offset(0.75, 1, 0));
    }

    #[test]
    fn table_art_steam_widths_are_distinct_at_midlife() {
        let card_count = WORKSHOPS * STEAM_PER_WORKSHOP;
        let mut widths: [f32; WORKSHOPS * STEAM_PER_WORKSHOP] = array::from_fn(|index| {
            let workshop = index % WORKSHOPS;
            let slot = index / WORKSHOPS;
            let lifetime = 2.0 + 2.0 * slot as f64 / (STEAM_PER_WORKSHOP - 1) as f64;
            let stagger = index as f64 / card_count as f64;
            let card = steam_sample(lifetime * (1.5 - stagger), workshop, slot);
            assert_eq!(card.offset_m[1], 5.5);
            card.size_m
        });
        widths.sort_unstable_by(f32::total_cmp);
        assert!(widths.windows(2).all(|pair| pair[1] - pair[0] > 0.05));
    }

    #[test]
    fn table_art_steam_widths_grow_with_height_around_the_original_mean() {
        for workshop in 0..WORKSHOPS {
            let mut previous: [f32; STEAM_PER_WORKSHOP] =
                array::from_fn(|slot| steam_size(0.0, workshop, slot));
            assert_eq!(previous, [2.0; STEAM_PER_WORKSHOP]);
            for step in 1..=100 {
                let age = step as f32 / 100.0;
                let mut sum = 0.0;
                for (slot, previous_width) in previous.iter_mut().enumerate() {
                    let width = steam_size(age, workshop, slot);
                    assert!(
                        (2.0..=6.0).contains(&width),
                        "workshop {workshop}, slot {slot}, age {age}"
                    );
                    assert!(
                        width > *previous_width,
                        "workshop {workshop}, slot {slot}, age {age}"
                    );
                    *previous_width = width;
                    sum += width;
                }
                let mean = sum / STEAM_PER_WORKSHOP as f32;
                assert!(
                    (mean - (2.0 + 4.0 * age)).abs() < 0.05,
                    "workshop {workshop}, age {age}, mean {mean}"
                );
            }
            assert_eq!(previous, [6.0; STEAM_PER_WORKSHOP]);
        }
    }

    #[test]
    fn table_art_steam_opacity_keeps_its_bounds_and_cycle_mean() {
        const STEPS: u32 = 1_000;
        let expected_mean = f64::from(STEAM_MAX_OPACITY) * 2.0 / 3.0;
        for workshop in 0..WORKSHOPS {
            for slot in 0..STEAM_PER_WORKSHOP {
                assert_eq!(steam_opacity(0.0, workshop, slot), 0.0);
                assert_eq!(steam_opacity(1.0, workshop, slot), 0.0);

                let mut sum = 0.0;
                for step in 0..STEPS {
                    let age = (step as f32 + 0.5) / STEPS as f32;
                    let opacity = steam_opacity(age, workshop, slot);
                    assert!((0.0..=0.22).contains(&opacity));
                    sum += f64::from(opacity);
                }
                let mean = sum / f64::from(STEPS);
                assert!((mean - expected_mean).abs() < 0.000_001);
            }
        }
    }

    #[test]
    fn table_art_steam_opacity_peaks_smoothly_at_balanced_ages() {
        let card_count = WORKSHOPS * STEAM_PER_WORKSHOP;
        for workshop in 0..WORKSHOPS {
            let peak_ages: [f64; STEAM_PER_WORKSHOP] = array::from_fn(|slot| {
                let lifetime = 2.0 + 2.0 * slot as f64 / (STEAM_PER_WORKSHOP - 1) as f64;
                let stagger = (slot * WORKSHOPS + workshop) as f64 / card_count as f64;
                let sample = |age| steam_sample(lifetime * (1.0 + age - stagger), workshop, slot);
                let (peak_age, peak_opacity) = (400..=600)
                    .map(|step| {
                        let age = f64::from(step) / 1_000.0;
                        (age, sample(age).opacity)
                    })
                    .max_by(|a, b| a.1.total_cmp(&b.1))
                    .unwrap();
                assert!((0.43..=0.57).contains(&peak_age));
                assert!((peak_opacity - 0.22).abs() < 0.000_001);
                for age in [peak_age - 0.002, peak_age + 0.002] {
                    assert!((peak_opacity - sample(age).opacity).abs() < 0.000_003);
                }
                peak_age
            });
            assert_eq!(peak_ages.iter().filter(|&&age| age < 0.5).count(), 6);
            assert_eq!(peak_ages.iter().filter(|&&age| age > 0.5).count(), 6);
            let mean_peak_age = peak_ages.iter().sum::<f64>() / STEAM_PER_WORKSHOP as f64;
            assert!((mean_peak_age - 0.5).abs() < 0.001);
            assert!(
                peak_ages
                    .windows(2)
                    .all(|pair| (pair[0] - pair[1]).abs() > 0.02)
            );
        }
    }

    #[test]
    fn table_art_steam_samples_repeat_at_the_same_elapsed_time() {
        let mut clock = MotionClock::default();
        let earlier = clock.advance(Duration::from_millis(193), false, FULL_MOTION);
        let later = clock.advance(Duration::from_millis(2_710), false, FULL_MOTION);
        let direct =
            MotionClock::default().advance(Duration::from_millis(2_903), false, FULL_MOTION);
        assert_ne!(earlier.steam[0][0].size_m, later.steam[0][0].size_m);
        assert_eq!(later.steam, direct.steam);
    }

    #[test]
    fn table_art_steam_slots_recycle_at_their_lifetime_bounds() {
        let end = steam_sample(2.0, 0, 0);
        assert_eq!(end, steam_sample(0.0, 0, 0));
        assert_eq!(end.opacity, 0.0);
        assert_eq!(end.offset_m, [0.0; 3]);

        let last = STEAM_PER_WORKSHOP - 1;
        let start = steam_sample(0.0, 1, last);
        assert_ne!(steam_sample(2.0, 1, last), start);
        assert_eq!(steam_sample(4.0, 1, last), start);

        for workshop in 0..WORKSHOPS {
            for slot in 0..STEAM_PER_WORKSHOP {
                let lifetime = 2.0 + 2.0 * slot as f64 / last as f64;
                let stagger =
                    (slot * WORKSHOPS + workshop) as f64 / (STEAM_PER_WORKSHOP * WORKSHOPS) as f64;
                let wrap = lifetime * (1.0 - stagger);
                let before = steam_sample(wrap - 0.001, workshop, slot);
                let at_wrap = steam_sample(wrap, workshop, slot);
                let after = steam_sample(wrap + 0.001, workshop, slot);
                assert!(before.offset_m[1] > 10.99);
                assert!(after.offset_m.iter().all(|offset| offset.abs() < 0.01));
                assert!(at_wrap.opacity < f32::EPSILON);
                assert!(before.opacity < 0.000_004 && after.opacity < 0.000_004);
            }
        }
    }

    #[test]
    fn table_art_flash_stays_inside_400_ms_windows_spaced_18_to_32_seconds() {
        let starts = [18, 45, 66, 98, 122, 140, 167];
        for pair in starts.windows(2) {
            assert!((18..=32).contains(&(pair[1] - pair[0])));
        }
        for second in starts {
            let start = Duration::from_secs(second);
            for (offset_ms, visible) in [
                (-1, false),
                (0, false),
                (1, true),
                (200, true),
                (399, true),
                (400, false),
            ] {
                let millis = start.as_millis() as i64 + offset_ms;
                let frame = MotionClock::default().advance(
                    Duration::from_millis(millis as u64),
                    false,
                    FULL_MOTION,
                );
                assert_eq!(frame.flash_opacity > 0.0, visible, "{millis} ms");
            }
        }
    }
}
