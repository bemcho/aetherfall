//! Player-facing line for every refused Home order (V2 L1340, L1528; R31 B, R32, R60).
//!
//! Each `HomeRefusal` variant has its own arm and there is no `_` arm, so a variant added later
//! fails to compile until it has a line. A variant that a later milestone raises first shows the
//! plain line until that milestone writes its own in the same arm.

use af_home::command::HomeRefusal;

/// Plain line for a refusal that no milestone has written copy for yet.
const NOT_NOW: &str = "That cannot be done now";

/// The line shown in the notice for `reason`, one arm per variant in `HomeRefusal` order.
pub fn home_refusal_line(reason: HomeRefusal) -> &'static str {
    match reason {
        HomeRefusal::Blocked => "Answer the open card first",
        HomeRefusal::MonthClosed => NOT_NOW,
        HomeRefusal::NotEnoughAether => "Not enough Aether",
        HomeRefusal::NotOffered => "That job is not offered now",
        HomeRefusal::WrongBench => "That hall does not do this job",
        HomeRefusal::BenchAway => "That Bench is away",
        HomeRefusal::BenchBusy => "That Bench is busy: press S to stop it first",
        HomeRefusal::UnknownProject => NOT_NOW,
        HomeRefusal::UnknownPlot => "No Plot there",
        HomeRefusal::PlotTaken => "That Plot already has a shelf",
        HomeRefusal::NoPlotLeft => "Both Plots are taken",
        HomeRefusal::NotProved => NOT_NOW,
        HomeRefusal::TenderClosed => NOT_NOW,
        HomeRefusal::AlreadyFiled => NOT_NOW,
        HomeRefusal::NotCalled => NOT_NOW,
        HomeRefusal::NoGate => NOT_NOW,
        HomeRefusal::UnknownEvent => NOT_NOW,
        HomeRefusal::BadChoice => NOT_NOW,
        HomeRefusal::NeedsBench => NOT_NOW,
        HomeRefusal::NeedsProject => NOT_NOW,
        HomeRefusal::UnknownLead => NOT_NOW,
        HomeRefusal::NotBuildable => NOT_NOW,
        HomeRefusal::AlreadyBuilt => NOT_NOW,
    }
}

#[cfg(test)]
mod tests {
    use super::home_refusal_line;
    use af_home::command::HomeRefusal;

    /// The plan's plain line, spelled out so the tests do not follow a change to `NOT_NOW`.
    const PLAIN: &str = "That cannot be done now";

    /// The nine variants M10 raises, with the exact plan copy. `WrongBench` has the general line of
    /// the owner decision of 2026-12-15 (R-HALL): each hall does only its own jobs.
    const M10_LINES: [(HomeRefusal, &str); 9] = [
        (HomeRefusal::Blocked, "Answer the open card first"),
        (HomeRefusal::NotEnoughAether, "Not enough Aether"),
        (HomeRefusal::NotOffered, "That job is not offered now"),
        (HomeRefusal::WrongBench, "That hall does not do this job"),
        (HomeRefusal::BenchAway, "That Bench is away"),
        (
            HomeRefusal::BenchBusy,
            "That Bench is busy: press S to stop it first",
        ),
        (HomeRefusal::UnknownPlot, "No Plot there"),
        (HomeRefusal::PlotTaken, "That Plot already has a shelf"),
        (HomeRefusal::NoPlotLeft, "Both Plots are taken"),
    ];

    /// The fourteen variants that still use the plan's plain line.
    const PLACEHOLDERS: [HomeRefusal; 14] = [
        HomeRefusal::MonthClosed,
        HomeRefusal::UnknownProject,
        HomeRefusal::NotProved,
        HomeRefusal::TenderClosed,
        HomeRefusal::AlreadyFiled,
        HomeRefusal::NotCalled,
        HomeRefusal::NoGate,
        HomeRefusal::UnknownEvent,
        HomeRefusal::BadChoice,
        HomeRefusal::NeedsBench,
        HomeRefusal::NeedsProject,
        HomeRefusal::UnknownLead,
        HomeRefusal::NotBuildable,
        HomeRefusal::AlreadyBuilt,
    ];

    #[test]
    fn every_m10_refusal_has_its_own_line() {
        for (reason, line) in M10_LINES {
            assert_eq!(home_refusal_line(reason), line, "{reason:?}");
        }
    }

    #[test]
    fn every_later_refusal_shows_the_plain_line_until_its_milestone() {
        for reason in PLACEHOLDERS {
            assert_eq!(home_refusal_line(reason), PLAIN, "{reason:?}");
        }
    }
}
