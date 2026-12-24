//! Player-facing pause, order, tide, altitude and fall text.

use af_sim::{LEN_PER_M, Len, TICK_HZ, Tick, tide::TidePhase};

pub const SPLASH_TITLE: &str = "AETHERFALL";
pub const SPLASH_LOADING: &str = "Loading…";

pub const PAUSE_CONTROL: &str = "Pause menu";
pub const PAUSE_TITLE: &str = "Paused";
pub const PAUSE_RESUME: &str = "Resume";
pub const PAUSE_SAVE: &str = "Save game";
pub const PAUSE_LOAD: &str = "Load game";
pub const PAUSE_SETTINGS: &str = "Settings";
pub const PAUSE_QUIT: &str = "Quit";
pub const PAUSE_CONFIRM: &str = "Quit to the desktop?";
pub const PAUSE_CANCEL: &str = "Cancel";
pub const PINNED: &str = "PINNED";
pub const COVER_HIGH: &str = "H";
pub const COVER_LOW: &str = "L";
pub const ATTACK_MOVE_HINT: &str =
    "Attack-move: left-click a place or a target. Right-click cancels.";
/// An order the battle refuses because no way leads there.
pub const CANT_GET_THERE: &str = "They can't get there.";

/// While a battle waits for its player. `play` is the key that starts time.
pub fn paused_start(play: &str) -> String {
    format!("Paused. Press {play} or give an order to begin.")
}

pub fn clock(tick: Tick) -> String {
    let seconds = tick / TICK_HZ;
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

pub fn tide_line(surface: Len, phase: TidePhase) -> String {
    let phase = match phase {
        TidePhase::Trough => "low",
        TidePhase::Rise => "rising",
        TidePhase::Peak => "peak",
        TidePhase::Fall => "falling",
    };
    format!("Tide {} m, {phase}", surface / LEN_PER_M)
}

pub fn next_peak_line(tick: Tick, next_peak: Option<Tick>) -> String {
    let Some(peak) = next_peak else {
        return "No more peaks".to_owned();
    };
    let seconds = peak.saturating_sub(tick) / TICK_HZ;
    format!("Next peak in {}:{:02}", seconds / 60, seconds % 60)
}

pub fn peak_is_near(tick: Tick, next_peak: Option<Tick>, notice: Tick) -> bool {
    next_peak.is_some_and(|peak| tick < peak && peak - tick <= notice)
}

pub fn altitude_label(name: &str, deck_alt: Len) -> String {
    format!("{name} {} m", deck_alt / LEN_PER_M)
}

pub fn flood_badge(flooded: bool, flooded_ticks: u32, sealed: bool) -> Option<String> {
    match (flooded, sealed) {
        (false, false) => None,
        (false, true) => Some("Sealed".to_owned()),
        (true, _) => {
            let seconds = flooded_ticks / TICK_HZ;
            let seal = if sealed { ", sealed" } else { "" };
            Some(format!("Flooded {seconds} s{seal}"))
        }
    }
}

pub fn countdown_badge(ticks_left: u16) -> String {
    let seconds = Tick::from(ticks_left).div_ceil(TICK_HZ);
    format!("Falls in {seconds} s")
}

#[cfg(test)]
mod tests {
    use af_sim::metres;

    use super::*;

    #[test]
    fn the_clock_reads_minutes_and_seconds() {
        assert_eq!(clock(0), "00:00");
        assert_eq!(clock(3_351), "02:47");
        assert_eq!(clock(41_999), "34:59");
    }

    #[test]
    fn the_tide_line_gives_whole_metres_and_the_phase() {
        assert_eq!(tide_line(3_400_800, TidePhase::Rise), "Tide 340 m, rising");
        assert_eq!(tide_line(metres(120), TidePhase::Trough), "Tide 120 m, low");
        assert_eq!(tide_line(metres(360), TidePhase::Peak), "Tide 360 m, peak");
        assert_eq!(tide_line(3_599_200, TidePhase::Fall), "Tide 359 m, falling");
    }

    #[test] // Req 104
    fn the_next_peak_line_counts_down_and_ends_after_the_last_peak() {
        assert_eq!(next_peak_line(3_351, Some(3_600)), "Next peak in 0:12");
        assert_eq!(next_peak_line(0, Some(3_600)), "Next peak in 3:00");
        assert_eq!(next_peak_line(3_600, Some(3_600)), "Next peak in 0:00");
        assert_eq!(next_peak_line(39_601, None), "No more peaks");
        assert!(!peak_is_near(2_399, Some(3_600), 1_200));
        assert!(peak_is_near(2_400, Some(3_600), 1_200));
        assert!(!peak_is_near(3_600, Some(3_600), 1_200));
        assert!(!peak_is_near(39_601, None, 1_200));
    }

    #[test] // Req 104
    fn an_altitude_label_is_the_name_and_metres_above_the_datum() {
        assert_eq!(altitude_label("The Sink", metres(340)), "The Sink 340 m");
    }

    #[test] // Req 21
    fn the_flood_badge_shows_the_seal_then_the_seconds_under() {
        assert_eq!(flood_badge(false, 0, false), None);
        assert_eq!(flood_badge(false, 0, true).as_deref(), Some("Sealed"));
        assert_eq!(
            flood_badge(true, 1, true).as_deref(),
            Some("Flooded 0 s, sealed")
        );
        assert_eq!(
            flood_badge(true, 1_099, true).as_deref(),
            Some("Flooded 54 s, sealed")
        );
        assert_eq!(flood_badge(true, 20, false).as_deref(), Some("Flooded 1 s"));
    }

    #[test] // Req 47
    fn the_countdown_badge_rounds_seconds_up() {
        assert_eq!(countdown_badge(300), "Falls in 15 s");
        assert_eq!(countdown_badge(281), "Falls in 15 s");
        assert_eq!(countdown_badge(280), "Falls in 14 s");
        assert_eq!(countdown_badge(1), "Falls in 1 s");
    }
}
