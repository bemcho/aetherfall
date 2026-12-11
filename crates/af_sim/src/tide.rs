//! The storm tide as pure functions of the tick (architecture 3.6).
//!
//! A cycle is trough hold, rise, peak hold, fall. Nothing here holds state or loops over ticks.

use serde::{Deserialize, Serialize};

use crate::{Len, Tick, data::TideRules, metres, seconds, speed_from_dm_per_s};

/// The four parts of the cycle, for the tide clock.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub enum TidePhase {
    Trough,
    Rise,
    Peak,
    Fall,
}

/// The altitude band of canon 2 (12.1 L3925).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub enum Band {
    Undertow,
    Deck,
}

/// The in-cycle ticks at which the trough hold, rise and peak hold end.
struct Bounds {
    rise_from: i64,
    peak_from: i64,
    fall_from: i64,
}

fn bounds(tide: &TideRules) -> Bounds {
    let rise_from = i64::from(seconds(tide.trough_hold_s));
    let peak_from = rise_from + i64::from(seconds(tide.rise_s));
    Bounds {
        rise_from,
        peak_from,
        fall_from: peak_from + i64::from(seconds(tide.peak_hold_s)),
    }
}

/// How far the surface moves per tick while it rises or falls.
fn rate(tide: &TideRules) -> Len {
    Len::from(speed_from_dm_per_s(tide.rate_dm_per_s))
}

fn in_cycle(tide: &TideRules, tick: Tick) -> i64 {
    i64::from(tick % tide.cycle_ticks())
}

pub fn surface(tide: &TideRules, tick: Tick) -> Len {
    let at = in_cycle(tide, tick);
    let b = bounds(tide);
    let (trough, peak) = (metres(tide.trough_m.into()), metres(tide.peak_m.into()));
    if at < b.rise_from {
        trough
    } else if at < b.peak_from {
        trough + rate(tide) * (at - b.rise_from)
    } else if at < b.fall_from {
        peak
    } else {
        peak - rate(tide) * (at - b.fall_from)
    }
}

/// The surface must be strictly above the deck: a level surface leaves it dry.
pub fn flooded(tide: &TideRules, deck_alt: Len, tick: Tick) -> bool {
    surface(tide, tick) > deck_alt
}

/// The first and last in-cycle ticks on which a deck is flooded, or `None` when the surface
/// never passes it.
fn flood_window(tide: &TideRules, deck_alt: Len) -> Option<(i64, i64)> {
    let (trough, peak) = (metres(tide.trough_m.into()), metres(tide.peak_m.into()));
    if deck_alt >= peak {
        return None;
    }
    if deck_alt < trough {
        return Some((0, i64::from(tide.cycle_ticks()) - 1));
    }
    let b = bounds(tide);
    // The rise crosses the deck once, going up, and the fall once, going down.
    let first = b.rise_from + (deck_alt - trough) / rate(tide) + 1;
    let last = b.fall_from + (peak - deck_alt + rate(tide) - 1) / rate(tide) - 1;
    Some((first, last))
}

/// A deck is sealed from `seal_before_s` before the tick that precedes its first flooded tick
/// to `seal_after_s` after its last, modulo the cycle.
pub fn sealed(tide: &TideRules, deck_alt: Len, tick: Tick) -> bool {
    let Some((first, last)) = flood_window(tide, deck_alt) else {
        return false;
    };
    let cycle = i64::from(tide.cycle_ticks());
    let start = first - 1 - i64::from(seconds(tide.seal_before_s));
    let end = last + i64::from(seconds(tide.seal_after_s));
    let length = end - start + 1;
    length >= cycle || (in_cycle(tide, tick) - start).rem_euclid(cycle) < length
}

/// The first tick of the next peak hold; a tick inside or at the start of one gives its own.
pub fn next_peak(tide: &TideRules, tick: Tick) -> Tick {
    let at = tick % tide.cycle_ticks();
    let cycle_start = tick - at;
    let peak = seconds(tide.trough_hold_s + tide.rise_s);
    if at <= peak {
        cycle_start + peak
    } else {
        cycle_start + tide.cycle_ticks() + peak
    }
}

pub fn phase(tide: &TideRules, tick: Tick) -> TidePhase {
    let at = in_cycle(tide, tick);
    let b = bounds(tide);
    if at < b.rise_from {
        TidePhase::Trough
    } else if at < b.peak_from {
        TidePhase::Rise
    } else if at < b.fall_from {
        TidePhase::Peak
    } else {
        TidePhase::Fall
    }
}

pub fn band_of(tide: &TideRules, alt: Len) -> Band {
    if alt < metres(tide.deck_band_from_m.into()) {
        Band::Undertow
    } else {
        Band::Deck
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::GameData;

    fn rules() -> TideRules {
        GameData::builtin().balance.tide
    }

    /// The first tick, last tick and count of flooded ticks in ticks 0 to 7,199.
    fn flooded_run(deck_m: i64) -> (Tick, Tick, usize) {
        let t = rules();
        let ticks: Vec<Tick> = (0..7_200)
            .filter(|tick| flooded(&t, metres(deck_m), *tick))
            .collect();
        (ticks[0], ticks[ticks.len() - 1], ticks.len())
    }

    #[test] // Req 17, canon 4 L408-415
    fn the_cycle_is_trough_rise_peak_fall() {
        let t = rules();
        assert_eq!(surface(&t, 0), metres(120));
        assert_eq!(surface(&t, 599), metres(120));
        assert_eq!(surface(&t, 601), metres(120) + 800);
        assert_eq!(surface(&t, 3_600), metres(360));
        assert_eq!(surface(&t, 4_200), metres(360));
        assert_eq!(surface(&t, 4_201), metres(360) - 800);
        assert_eq!(surface(&t, 7_199), metres(120) + 800);
        assert_eq!(surface(&t, 7_200), metres(120));
    }

    #[test] // Req 20, Req 115: 55 s is 1,099 ticks because the two level ticks are dry
    fn the_sink_floods_for_1099_ticks_from_tick_3351() {
        assert_eq!(flooded_run(340), (3_351, 4_449, 1_099));
    }

    #[test] // Req 18, L3939
    fn a_surface_level_with_a_deck_does_not_flood_it() {
        let t = rules();
        assert_eq!(surface(&t, 3_350), metres(340));
        assert!(!flooded(&t, metres(340), 3_350));
        assert!(flooded(&t, metres(340), 3_351));
        assert_eq!(surface(&t, 4_450), metres(340));
        assert!(!flooded(&t, metres(340), 4_450));
    }

    #[test] // Req 115, E68
    fn a_335_m_deck_gets_1225_flooded_ticks_and_a_336_m_deck_1199() {
        assert_eq!(flooded_run(335), (3_288, 4_512, 1_225));
        assert_eq!(flooded_run(336), (3_301, 4_499, 1_199));
    }

    #[test] // Req 17, Req 115, E7
    fn the_cycle_repeats_unchanged_after_30_minutes() {
        let t = rules();
        for c in 0..6_000 {
            assert_eq!(surface(&t, 36_000 + c), surface(&t, c));
        }
    }

    #[test] // Req 22, L4015
    fn the_last_flood_runs_32_47_to_33_42_and_its_seal_lifts_at_34_27() {
        let t = rules();
        assert!(!flooded(&t, metres(340), 39_350));
        assert!(flooded(&t, metres(340), 39_351)); // 1,967.55 s = 32:47
        assert!(flooded(&t, metres(340), 40_449)); // 2,022.45 s = 33:42
        assert!(sealed(&t, metres(340), 41_349));
        assert!(!sealed(&t, metres(340), 41_350)); // 2,067.5 s = 34:27
    }

    #[test] // Req 21, E67: 160 s
    fn the_sinks_seal_is_ticks_2150_to_5349_of_each_cycle() {
        let t = rules();
        assert!(!sealed(&t, metres(340), 2_149));
        assert!(sealed(&t, metres(340), 2_150));
        assert!(sealed(&t, metres(340), 5_349));
        assert!(!sealed(&t, metres(340), 5_350));
        assert_eq!(
            (0..7_200).filter(|c| sealed(&t, metres(340), *c)).count(),
            3_200
        );
    }

    #[test] // Review Focus 1
    fn a_deck_the_surface_never_passes_is_never_sealed_and_a_160_m_deck_always_is() {
        let t = rules();
        assert!((0..7_200).all(|c| !sealed(&t, metres(360), c) && !flooded(&t, metres(360), c)));
        assert!((0..7_200).all(|c| sealed(&t, metres(160), c)));
    }

    #[test] // Req 104
    fn the_next_peak_is_the_first_tick_of_the_next_peak_hold() {
        let t = rules();
        assert_eq!(next_peak(&t, 0), 3_600);
        assert_eq!(next_peak(&t, 3_600), 3_600);
        assert_eq!(next_peak(&t, 3_601), 10_800);
        assert_eq!(next_peak(&t, 39_601), 46_800); // past the 42,000 stop; the HUD shows none
    }

    #[test]
    fn the_phase_names_the_four_parts() {
        let t = rules();
        let at = |c| phase(&t, c);
        assert!(matches!(
            (at(0), at(600), at(3_600), at(4_200)),
            (
                TidePhase::Trough,
                TidePhase::Rise,
                TidePhase::Peak,
                TidePhase::Fall
            )
        ));
    }

    #[test] // Req 23
    fn below_300_m_is_the_undertow_band() {
        let t = rules();
        assert_eq!(band_of(&t, metres(299)), Band::Undertow);
        assert_eq!(band_of(&t, metres(300)), Band::Deck);
    }
}
