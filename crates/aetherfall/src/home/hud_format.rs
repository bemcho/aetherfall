//! Pure HUD number formatting for the Home slice (M11 Task 6).
//!
//! The HUD displays [`Aether60`] as whole Aether and uses printable ASCII for
//! signs and separators.

use af_sim::fixed::{AETHER60_PER_AETHER, Aether60};

/// Convert sixtieths to whole Aether, truncating toward zero.
pub fn whole_aether(a: Aether60) -> i64 {
    a / AETHER60_PER_AETHER
}

/// `n` with an explicit `+` when positive: `"+3"`, `"-1"`, `"0"`.
pub fn signed(n: i64) -> String {
    if n > 0 {
        format!("+{n}")
    } else {
        n.to_string()
    }
}

/// `n` grouped by thousands with commas: `"144,000"`, `"-1,000"`.
pub fn thousands(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    if n < 0 {
        grouped.push('-');
    }
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}

/// The purse as whole Aether, ungrouped: `"215"`.
pub fn purse_aether(a: Aether60) -> String {
    whole_aether(a).to_string()
}

/// The income per day: `"+15 a day"`, `"-2 a day"`, `"0 a day"`.
pub fn income_line(per_day: Aether60) -> String {
    format!("{} a day", signed(whole_aether(per_day)))
}

/// The Headroom line, with the held LP only when something is held:
/// `"Headroom 200"`, `"Headroom 200, holding 20 LP"`.
pub fn headroom_line(headroom_lp: i32, holding_lp: Option<i32>) -> String {
    match holding_lp {
        Some(holding) => format!("Headroom {headroom_lp}, holding {holding} LP"),
        None => format!("Headroom {headroom_lp}"),
    }
}

/// The busy Benches against the total: `"1 of 2"`.
pub fn benches_line(busy: usize, total: usize) -> String {
    format!("{busy} of {total}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use af_sim::fixed::aether;

    #[test]
    fn whole_aether_truncates_toward_zero() {
        assert_eq!(whole_aether(0), 0);
        assert_eq!(whole_aether(59), 0);
        assert_eq!(whole_aether(60), 1);
        assert_eq!(whole_aether(-1), 0);
        assert_eq!(whole_aether(-59), 0);
        assert_eq!(whole_aether(-60), -1);
        assert_eq!(whole_aether(-61), -1);
        assert_eq!(whole_aether(i64::MAX), 153_722_867_280_912_930);
        assert_eq!(whole_aether(i64::MIN), -153_722_867_280_912_930);
    }

    #[test]
    fn signed_marks_positive_numbers_and_leaves_zero_bare() {
        assert_eq!(signed(3), "+3");
        assert_eq!(signed(-1), "-1");
        assert_eq!(signed(0), "0");
        assert_eq!(signed(i64::MAX), "+9223372036854775807");
        assert_eq!(signed(i64::MIN), "-9223372036854775808");
    }

    #[test]
    fn thousands_groups_by_three_with_commas() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1_000), "1,000");
        assert_eq!(thousands(12_345), "12,345");
        assert_eq!(thousands(144_000), "144,000");
        assert_eq!(thousands(1_000_000), "1,000,000");
        assert_eq!(thousands(-999), "-999");
        assert_eq!(thousands(-1_000), "-1,000");
        assert_eq!(thousands(i64::MAX), "9,223,372,036,854,775,807");
        assert_eq!(thousands(i64::MIN), "-9,223,372,036,854,775,808");
    }

    #[test]
    fn the_purse_displays_ungrouped_whole_aether() {
        assert_eq!(purse_aether(0), "0");
        assert_eq!(purse_aether(aether(215) + 59), "215");
        assert_eq!(purse_aether(-59), "0");
        assert_eq!(purse_aether(-61), "-1");
        assert_eq!(purse_aether(aether(1_050)), "1050");
    }

    #[test]
    fn income_displays_signed_whole_aether_per_day() {
        assert_eq!(income_line(0), "0 a day");
        assert_eq!(income_line(59), "0 a day");
        assert_eq!(income_line(-59), "0 a day");
        assert_eq!(income_line(aether(15) + 59), "+15 a day");
        assert_eq!(income_line(aether(-2) - 1), "-2 a day");
    }

    #[test]
    fn headroom_includes_optional_holding() {
        assert_eq!(headroom_line(200, None), "Headroom 200");
        assert_eq!(headroom_line(200, Some(20)), "Headroom 200, holding 20 LP");
        assert_eq!(headroom_line(0, Some(0)), "Headroom 0, holding 0 LP");
    }

    #[test]
    fn benches_read_busy_of_total() {
        assert_eq!(benches_line(1, 2), "1 of 2");
        assert_eq!(benches_line(0, 2), "0 of 2");
        assert_eq!(benches_line(2, 2), "2 of 2");
        assert_eq!(benches_line(0, 0), "0 of 0");
    }

    #[test]
    fn hud_strings_are_printable_ascii() {
        let samples = [
            signed(3),
            thousands(-144_000),
            purse_aether(aether(215)),
            income_line(aether(-2)),
            headroom_line(200, Some(20)),
            benches_line(1, 2),
        ];
        for text in samples {
            assert!(
                text.bytes().all(|byte| (b' '..=b'~').contains(&byte)),
                "{text:?}"
            );
        }
    }
}
