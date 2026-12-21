//! Shared timing for the distant sky flash. Each backdrop owns its elapsed time.

use std::time::Duration;

use crate::AetherfallPlugin;

const FLASH_DURATION: Duration = Duration::from_millis(400);
const FLASH_FIRST_S: u64 = 18;
// Event starts within the repeating schedule. The last-to-first gap is 18 s.
const FLASH_STARTS_S: [u64; 5] = [0, 27, 48, 80, 104];
const FLASH_CYCLE_S: u64 = 122;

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
                let opacity = AetherfallPlugin::flash_opacity(Duration::from_millis(millis as u64));
                assert_eq!(opacity > 0.0, visible, "{millis} ms");
            }
        }
    }
}
