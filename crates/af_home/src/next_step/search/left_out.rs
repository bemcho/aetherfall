//! The hint held against doing without it. Where it names work or a use, the Month is played on
//! twice: once it obeys every hint, and once it never gives this one order and obeys the hint in all
//! else. A step that leaves an Aim missed, which the Month without it meets, is a case.
//!
//! A finding moves no measure until the player names its use, and the hint does not say which to
//! name. So each of the two Months is played with every naming, and its best ends are compared. The
//! battle, the events and the other cards are the same for both.

mod known_loss;

use super::{Aims, Answers, Month, take};
use crate::{
    command::Prompt,
    data::JobKind,
    jobs::JobChoice,
    next_step::{
        NextStep, PurseAim, Work, next_step, open_work,
        player::{after, answers_to, copy_of},
        uses_worth_building, work_worth_doing,
    },
    sim::HomeSim,
    summary::Aim,
    time::{Day, HomeTick},
};
use af_sim::fixed::{AETHER60_PER_AETHER, Aether60};
use known_loss::loses_the_purse_aim_for_certain;
use std::{cmp::Ordering, collections::BTreeMap, fmt};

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
    fn is_work(&self, work: &Work) -> bool {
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
    work.retain(|work| !left_out.is_work(work));
    work_worth_doing(sim, &work)
        .or_else(other_use)
        .unwrap_or(NextStep::LetTimeRun {
            until: None,
            open: None,
        })
}

/// The ends with the most met Aims of a Month that from `sim` on takes the steps that `step_in`
/// names, over all namings of its findings.
fn best_ends(
    sim: &HomeSim,
    answers: &Answers,
    step_in: impl Fn(&HomeSim) -> NextStep,
) -> Vec<Aims> {
    let mut best: Vec<Aims> = vec![];
    let mut in_play = vec![copy_of(sim)];
    while let Some(mut home) = in_play.pop() {
        if home.ledger().closed {
            keep_among_the_best(&mut best, Aims::at_the_close(&home));
            continue;
        }
        let step = step_in(&home);
        if let Some(card) = card_that_names_a_use(&step) {
            let namings = answers_to(&home, card, &answers.battle);
            in_play.extend(namings.into_iter().map(|naming| after(&home, naming)));
        } else {
            take(&mut home, &step, answers);
            in_play.push(home);
        }
    }
    best
}

fn keep_among_the_best(best: &mut Vec<Aims>, end: Aims) {
    let most = best.first().map_or(0, Aims::met);
    if end.met() > most {
        best.clear();
    }
    if end.met() >= most {
        best.push(end);
    }
}

fn card_that_names_a_use(step: &NextStep) -> Option<&Prompt> {
    match step {
        NextStep::Answer(card) | NextStep::LookAt { card, .. } => {
            matches!(card, Prompt::Tender | Prompt::QuietSay { .. }).then_some(card)
        }
        _ => None,
    }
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

    /// `None` where the best end with the step is as good as the best one without it.
    fn of(hint: &NextStep, with_it: &[Aims], without_it: &[Aims]) -> Option<Self> {
        match (with_it[0].met().cmp(&without_it[0].met()), warns(hint)) {
            (Ordering::Less, false) => Some(Self::Unwarned),
            (Ordering::Less, true) => Some(Self::Warned),
            (Ordering::Equal, _) if share_an_end(with_it, without_it) => None,
            (Ordering::Equal, false) => Some(Self::TradeUnwarned),
            (Ordering::Equal, true) => Some(Self::TradeWarned),
            (Ordering::Greater, _) => None,
        }
    }
}

/// Whether the same Aims are met at one end of each.
fn share_an_end(ends: &[Aims], others: &[Aims]) -> bool {
    let mut pairs = ends
        .iter()
        .flat_map(|end| others.iter().map(move |other| (end, other)));
    pairs.any(|(end, other)| end.gained_over(other).is_empty() && other.gained_over(end).is_empty())
}

/// `Month::of(seed)` plays to it again.
struct Case {
    cost: Cost,
    /// Whether the player could know on that day that the purse Aim is lost.
    is_certain: bool,
    seed: u64,
    day: Day,
    tick: HomeTick,
    purse: Aether60,
    hint: NextStep,
    with_it: Aims,
    without_it: Aims,
}

impl Case {
    /// The kind of its hint, and what it does to the Aims.
    fn sort(&self) -> String {
        let hint = match &self.hint {
            NextStep::PutToWork { work, .. } => format!("{:?}", work.job.kind()),
            NextStep::BuildUse { .. } => "BuildUse".to_owned(),
            other => unreachable!("{other:?} is no order"),
        };
        format!("{hint}: {}", self.change())
    }

    fn is_certain_and_in_vain(&self) -> bool {
        self.is_certain && self.won().is_empty()
    }

    fn won(&self) -> Vec<Aim> {
        self.with_it.gained_over(&self.without_it)
    }

    fn change(&self) -> String {
        let lost = self.without_it.gained_over(&self.with_it);
        let won = self.won();
        let certain = if self.is_certain { ", certain" } else { "" };
        format!("lost {lost:?}, won {won:?}{certain}")
    }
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
        let change = self.change();
        writeln!(
            f,
            "{cost:?}: seed {seed}, day {day}, tick {tick}, purse {purse}: {change}"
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
    /// `obeyed` are the Aims of one Month that obeys every hint from `sim` on.
    pub(super) fn look_at(&mut self, sim: &HomeSim, month: &Month, obeyed: &Aims) {
        let hint = next_step(sim);
        let Some(left_out) = LeftOut::named_by(&hint) else {
            return;
        };
        self.steps += 1;
        if obeyed.are_all_met() {
            return;
        }
        let with_it = best_ends(sim, &month.answers, next_step);
        let without_it = best_ends(sim, &month.answers, |sim| next_step_without(sim, &left_out));
        if let Some(cost) = Cost::of(&hint, &with_it, &without_it) {
            let lost = without_it[0].gained_over(&with_it[0]);
            self.cases.push(Case {
                cost,
                is_certain: lost.contains(&Aim::Purse)
                    && loses_the_purse_aim_for_certain(sim, &hint),
                seed: month.random.seed,
                day: sim.ledger().day,
                tick: sim.tick(),
                purse: sim.ledger().aether,
                hint,
                with_it: with_it[0].clone(),
                without_it: without_it[0].clone(),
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
            self.tell_sorts_of(cost);
            tell_the_first(self.of_cost(cost));
        }
        let in_vain = || {
            self.cases
                .iter()
                .filter(|case| case.is_certain_and_in_vain())
        };
        println!(
            "{:5} certain on their day, with no Aim won",
            in_vain().count()
        );
        tell_the_first(in_vain());
    }

    fn tell_sorts_of(&self, cost: Cost) {
        let mut sorts = BTreeMap::<String, usize>::new();
        for case in self.of_cost(cost) {
            *sorts.entry(case.sort()).or_default() += 1;
        }
        for (sort, count) in sorts {
            println!("{count:11} {sort}");
        }
    }
}

fn tell_the_first<'a>(cases: impl Iterator<Item = &'a Case>) {
    for case in cases.take(CASES_TOLD) {
        println!("{case}");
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
