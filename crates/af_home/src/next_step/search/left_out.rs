//! The hint held against doing without it. Where it names work or a use, the Month is played on
//! twice: once it obeys every hint, and once it never gives this one order and obeys the hint in all
//! else. A step that leaves an Aim missed, which the Month without it meets, is a case.

use super::{Aims, Month, aims_of_obeying, aims_of_taking};
use crate::{
    command::Prompt,
    data::JobKind,
    jobs::JobChoice,
    next_step::{
        NextStep, PurseAim, Work, next_step, open_work, player::copy_of, uses_worth_building,
        work_worth_doing,
    },
    sim::HomeSim,
    summary::Aim,
    time::{Day, HomeTick},
};
use af_sim::fixed::{AETHER60_PER_AETHER, Aether60};
use std::{cmp::Ordering, fmt};

const CASES_TOLD: usize = 5;

/// The order that is never given, on no Bench and on no day.
enum LeftOut {
    Work(JobChoice),
    Use(String),
}

impl LeftOut {
    /// `None` where the hint names no order but a card, or lets time run.
    fn named_by(hint: &NextStep) -> Option<Self> {
        match hint {
            NextStep::PutToWork { work, .. } => Some(Self::Work(work.job.clone())),
            NextStep::BuildUse { use_id, .. } => Some(Self::Use(use_id.clone())),
            NextStep::BeginNextMonth
            | NextStep::Answer(_)
            | NextStep::LookAt { .. }
            | NextStep::LetTimeRun { .. } => None,
        }
    }

    /// The question is the same work whatever it asks about.
    fn is(&self, work: &Work) -> bool {
        match self {
            Self::Work(JobChoice::AskQuestion { .. }) => work.job.kind() == JobKind::AskQuestion,
            Self::Work(job) => work.job == *job,
            Self::Use(_) => false,
        }
    }

    fn is_built_by(&self, step: &NextStep) -> bool {
        matches!((self, step), (Self::Use(left), NextStep::BuildUse { use_id, .. }) if left == use_id)
    }
}

/// The hint of a home in which the order that is `left_out` is not open.
fn next_step_without(sim: &HomeSim, left_out: &LeftOut) -> NextStep {
    let hint = next_step(sim);
    if LeftOut::named_by(&hint).is_none() {
        return hint;
    }
    let other_use = || uses_worth_building(sim).find(|step| !left_out.is_built_by(step));
    if sim.blocked() {
        // Of the cards that hold the clock only the close lets a use go before it.
        return other_use().unwrap_or(NextStep::Answer(Prompt::Close));
    }
    let mut work = open_work(sim);
    work.retain(|work| !left_out.is(work));
    work_worth_doing(sim, &work)
        .or_else(other_use)
        .unwrap_or(NextStep::LetTimeRun {
            until: None,
            open: None,
        })
}

fn warns(hint: &NextStep) -> bool {
    match hint {
        NextStep::PutToWork { work, .. } => work.purse_aim != PurseAim::Kept,
        NextStep::BuildUse { harms, .. } => !harms.is_empty(),
        other => unreachable!("{other:?} is no order"),
    }
}

/// What a step does to the Aims, where it loses one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Cost {
    /// Fewer Aims are met with the step than without it, and the hint did not warn.
    Unwarned,
    Warned,
    /// The step loses an Aim and wins another, and the hint did not warn.
    TradeUnwarned,
    TradeWarned,
}

impl Cost {
    pub(super) const ALL: [Self; 4] = [
        Self::Unwarned,
        Self::Warned,
        Self::TradeUnwarned,
        Self::TradeWarned,
    ];

    fn of(hint: &NextStep, lost: &[Aim], won: &[Aim]) -> Option<Self> {
        if lost.is_empty() {
            return None;
        }
        match (lost.len().cmp(&won.len()), warns(hint)) {
            (Ordering::Greater, false) => Some(Self::Unwarned),
            (Ordering::Greater, true) => Some(Self::Warned),
            (Ordering::Equal, false) => Some(Self::TradeUnwarned),
            (Ordering::Equal, true) => Some(Self::TradeWarned),
            (Ordering::Less, _) => None,
        }
    }
}

/// `Month::of(seed)` plays to it again.
struct Case {
    cost: Cost,
    seed: u64,
    day: Day,
    tick: HomeTick,
    purse: Aether60,
    hint: NextStep,
    with_it: Aims,
    without_it: Aims,
}

impl fmt::Display for Case {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            cost,
            seed,
            day,
            tick,
            ..
        } = self;
        let purse = self.purse / AETHER60_PER_AETHER;
        let lost = self.without_it.gained_over(&self.with_it);
        let won = self.with_it.gained_over(&self.without_it);
        writeln!(
            f,
            "{cost:?}: seed {seed}, day {day}, tick {tick}, purse {purse}: lost {lost:?}, won {won:?}"
        )?;
        writeln!(f, "  hint:    {:?}", self.hint)?;
        writeln!(f, "  with:    {}", self.with_it)?;
        write!(f, "  without: {}", self.without_it)
    }
}

/// What has been seen of the steps that were left out.
#[derive(Default)]
pub(super) struct StepsLeftOut {
    steps: usize,
    cases: Vec<Case>,
}

impl StepsLeftOut {
    /// `obeyed` are the Aims of the Month that obeys every hint from `sim` on.
    pub(super) fn look_at(&mut self, sim: &HomeSim, month: &Month, obeyed: &Aims) {
        let hint = next_step(sim);
        let Some(left_out) = LeftOut::named_by(&hint) else {
            return;
        };
        self.steps += 1;
        let without_it = aims_of_taking(copy_of(sim), &month.answers, |sim| {
            next_step_without(sim, &left_out)
        });
        let lost = without_it.gained_over(obeyed);
        let won = obeyed.gained_over(&without_it);
        if let Some(cost) = Cost::of(&hint, &lost, &won) {
            self.cases.push(Case {
                cost,
                seed: month.random.seed,
                day: sim.ledger().day,
                tick: sim.tick(),
                purse: sim.ledger().aether,
                hint,
                with_it: obeyed.clone(),
                without_it,
            });
        }
    }

    fn of_cost(&self, cost: Cost) -> impl Iterator<Item = &Case> {
        self.cases.iter().filter(move |case| case.cost == cost)
    }

    pub(super) fn count(&self, cost: Cost) -> usize {
        self.of_cost(cost).count()
    }

    pub(super) fn tell(&self) {
        println!("{} steps left out", self.steps);
        for cost in Cost::ALL {
            println!("{:5} {cost:?}", self.count(cost));
            for case in self.of_cost(cost).take(CASES_TOLD) {
                println!("{case}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        next_step::{
            fixtures::{covenant_month_at, lamp_out_with},
            player::{home_with_the_pack, research},
        },
        testkit::with_purse,
    };
    use af_sim::fixed::aether;

    fn work_named(step: &NextStep) -> Option<JobKind> {
        match step {
            NextStep::PutToWork { work, .. } => Some(work.job.kind()),
            _ => None,
        }
    }

    /// Storm Salt and the question are open, and the purse bears both.
    fn rich_month_at(day: Day) -> HomeSim {
        with_purse(&covenant_month_at(home_with_the_pack(), day), aether(1_000))
    }

    #[test]
    fn without_the_research_the_question_is_next() {
        let sim = rich_month_at(21);
        assert_eq!(work_named(&next_step(&sim)), Some(JobKind::Research));
        let without_it = next_step_without(&sim, &LeftOut::Work(research("PLA-2d")));
        assert_eq!(work_named(&without_it), Some(JobKind::AskQuestion));
    }

    #[test]
    fn a_question_that_is_left_out_is_asked_about_nothing_else() {
        // On day 31 the research would shut the question out.
        let sim = rich_month_at(31);
        assert_eq!(work_named(&next_step(&sim)), Some(JobKind::AskQuestion));
        let question = LeftOut::Work(JobChoice::AskQuestion {
            tag: "another".into(),
        });
        let without_it = next_step_without(&sim, &question);
        assert_eq!(work_named(&without_it), Some(JobKind::Research));
    }

    #[test]
    fn a_use_that_is_left_out_is_not_built_and_time_runs() {
        let sim = lamp_out_with(57, 61, aether(800));
        let board = LeftOut::Use("PLA-2c.People".into());
        assert!(board.is_built_by(&next_step(&sim)));
        let without_it = next_step_without(&sim, &board);
        assert!(matches!(without_it, NextStep::LetTimeRun { .. }));
    }
}
