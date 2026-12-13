//! Whole-day dates for feed items, read by hand in the two formats feeds use. A day is the number
//! of days since 1970-01-01.

use std::ops::RangeInclusive;

const SECONDS_PER_DAY: u64 = 86_400;
/// Days from 0000-03-01, where the civil-date arithmetic starts a year in March, to 1970-01-01.
const DAYS_FROM_YEAR_ZERO_TO_EPOCH: u32 = 719_468;
const DAYS_PER_400_YEARS: u32 = 146_097;
const FIRST_YEAR: u32 = 1970;
const LAST_YEAR: u32 = 9999;
const MONTH_NAMES: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// An RSS `pubDate` such as `Fri, 11 Dec 2026 09:30:00 -0500`: the date as written, the time and
/// the zone ignored.
pub fn day_from_rfc2822(text: &str) -> Option<u32> {
    let after_weekday = text.split_once(',').map_or(text, |(_, rest)| rest);
    let mut words = after_weekday.split_whitespace();
    let day = number(words.next()?, 1..=2)?;
    let month = month_number(words.next()?)?;
    let year = number(words.next()?, 4..=4)?;
    day_number(year, month, day)
}

/// An Atom `published` or `updated` such as `2026-12-10T23:00:00Z`: its `YYYY-MM-DD` part.
pub fn day_from_rfc3339(text: &str) -> Option<u32> {
    let (date, time) = text.split_at_checked(10)?;
    if !time.starts_with(['T', 't']) {
        return None;
    }
    let mut parts = date.split('-');
    let year = number(parts.next()?, 4..=4)?;
    let month = number(parts.next()?, 2..=2)?;
    let day = number(parts.next()?, 2..=2)?;
    if parts.next().is_some() {
        return None;
    }
    day_number(year, month, day)
}

/// The day as `YYYY-MM-DD`.
pub fn iso_date(day: u32) -> String {
    let (year, month, day_of_month) = civil_from_days(day);
    format!("{year:04}-{month:02}-{day_of_month:02}")
}

/// The day of a Unix time in seconds. A time beyond the last day `u32` can count gives that day.
pub fn day_of(unix_s: u64) -> u32 {
    u32::try_from(unix_s / SECONDS_PER_DAY).unwrap_or(u32::MAX)
}

fn number(token: &str, lengths: RangeInclusive<usize>) -> Option<u32> {
    let all_digits = token.bytes().all(|byte| byte.is_ascii_digit());
    if !all_digits || !lengths.contains(&token.len()) {
        return None;
    }
    token.parse().ok()
}

fn month_number(name: &str) -> Option<u32> {
    let index = MONTH_NAMES
        .iter()
        .position(|month| month.eq_ignore_ascii_case(name))?;
    u32::try_from(index + 1).ok()
}

fn is_leap_year(year: u32) -> bool {
    year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
}

fn days_in_month(year: u32, month: u32) -> Option<u32> {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => Some(31),
        4 | 6 | 9 | 11 => Some(30),
        2 if is_leap_year(year) => Some(29),
        2 => Some(28),
        _ => None,
    }
}

fn day_number(year: u32, month: u32, day: u32) -> Option<u32> {
    if !(FIRST_YEAR..=LAST_YEAR).contains(&year) {
        return None;
    }
    let last_day = days_in_month(year, month)?;
    (1..=last_day)
        .contains(&day)
        .then(|| days_from_civil(year, month, day))
}

/// Days since 1970-01-01 of a valid date from 1970 on, counting years from March so that the
/// leap day ends the year.
fn days_from_civil(year: u32, month: u32, day: u32) -> u32 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year / 400;
    let year_of_era = year % 400;
    let month_from_march = (month + 9) % 12;
    let day_of_year = (153 * month_from_march + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * DAYS_PER_400_YEARS + day_of_era - DAYS_FROM_YEAR_ZERO_TO_EPOCH
}

/// The inverse of `days_from_civil`: the year, month and day of month.
fn civil_from_days(day: u32) -> (u32, u32, u32) {
    let from_year_zero = day + DAYS_FROM_YEAR_ZERO_TO_EPOCH;
    let era = from_year_zero / DAYS_PER_400_YEARS;
    let day_of_era = from_year_zero % DAYS_PER_400_YEARS;
    let leap_corrections = day_of_era / 1_460 - day_of_era / 36_524 + day_of_era / 146_096;
    let year_of_era = (day_of_era - leap_corrections) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_from_march = (5 * day_of_year + 2) / 153;
    let day_of_month = day_of_year - (153 * month_from_march + 2) / 5 + 1;
    let month = if month_from_march < 10 {
        month_from_march + 3
    } else {
        month_from_march - 9
    };
    let year = year_of_era + era * 400 + u32::from(month <= 2);
    (year, month, day_of_month)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_read_as_whole_days() {
        assert_eq!(
            day_from_rfc2822("Fri, 11 Dec 2026 09:30:00 -0500"),
            Some(20798)
        );
        assert_eq!(
            day_from_rfc2822("Thu, 29 Feb 2024 23:59:59 GMT"),
            Some(19782)
        );
        assert_eq!(day_from_rfc3339("2026-12-10T23:00:00Z"), Some(20797));
        assert_eq!(day_from_rfc2822("not a date"), None);
        assert_eq!(day_from_rfc3339("2026-13-01T00:00:00Z"), None);
        assert_eq!(iso_date(20798), "2026-12-11");
        assert_eq!(day_of(20798 * 86_400 + 86_399), 20798);
    }

    #[test]
    fn rfc2822_dates_may_omit_the_weekday_and_pad_the_day_or_not() {
        let padded = day_from_rfc2822("Tue, 01 Dec 2026 00:00:00 +0000");
        let plain = day_from_rfc2822("1 dec 2026");
        assert_eq!(padded, Some(20788));
        assert_eq!(plain, padded);
    }

    #[test]
    fn impossible_or_odd_dates_are_refused() {
        for text in [
            "Sun, 29 Feb 2026 00:00:00 GMT",
            "Mon, 32 Jan 2026 00:00:00 GMT",
            "Mon, 00 Jan 2026 00:00:00 GMT",
            "Mon, 05 Foo 2026 00:00:00 GMT",
            "Mon, 05 Jan 26 00:00:00 GMT",
            "Mon, +5 Jan 2026 00:00:00 GMT",
            "Wed, 31 Dec 1969 00:00:00 GMT",
            "",
        ] {
            assert_eq!(day_from_rfc2822(text), None, "{text}");
        }
        for text in [
            "2026-12-10",
            "2026-12-10 23:00:00",
            "2026-02-29T00:00:00Z",
            "2026-1-10T00:00:00Z",
            "26-12-10T00:00:00Z",
            "2026/12/10T00:00:00Z",
            "",
        ] {
            assert_eq!(day_from_rfc3339(text), None, "{text}");
        }
    }

    #[test]
    fn a_leap_day_is_read_only_in_a_leap_year() {
        assert!(day_from_rfc3339("2028-02-29T00:00:00Z").is_some());
        assert!(day_from_rfc3339("2100-02-29T00:00:00Z").is_none());
        assert!(day_from_rfc3339("2000-02-29T00:00:00Z").is_some());
    }

    #[test]
    fn every_day_reads_back_as_itself() {
        assert_eq!(iso_date(0), "1970-01-01");
        for day in 0..120_000 {
            let text = format!("{}T00:00:00Z", iso_date(day));
            assert_eq!(day_from_rfc3339(&text), Some(day), "{text}");
        }
    }

    #[test]
    fn a_time_past_the_last_day_gives_the_last_day() {
        assert_eq!(day_of(u64::MAX), u32::MAX);
        assert_eq!(day_of(0), 0);
    }
}
