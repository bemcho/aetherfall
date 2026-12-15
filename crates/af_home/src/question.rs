//! Ask a question (HA 3.11): the one research question a save may put to the pack's cards.

use crate::{
    covenant,
    data::{HomeData, QuestionRules},
    ids::ProjectId,
    jobs,
    ledger::{HomeState, Job, Ledger},
    time::{BenchDays, Day},
};
use af_cards::{card::Card, pack::SlicePack};
use serde::{Deserialize, Serialize};

/// The question a Bench works on, with the leads its Trial drew (HA 3.11).
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuestionJob {
    pub project: ProjectId,
    pub tag: String,
    /// Card ids in draw order; empty until the Trial.
    pub leads: Vec<String>,
    pub pick: Option<String>,
    pub proved: bool,
}

impl QuestionJob {
    /// A question just funded: no leads, no pick, nothing proved.
    pub(crate) fn funded(project: ProjectId, tag: String) -> Self {
        Self {
            project,
            tag,
            leads: vec![],
            pick: None,
            proved: false,
        }
    }
}

/// The last day on which a question can still be answered inside the Month (V3 L6060): asked
/// then, its last bench-day is the Month's last day.
pub fn last_day_to_ask(data: &HomeData, tables: bool) -> Day {
    let close = data.clock.month_days + 1;
    close.saturating_sub(jobs::needed(data, &Job::AskQuestion, tables))
}

/// The tags a free Bench may take the question on now, in the data's order. A paused question
/// keeps its own tag, so taking it again resumes it (HA 3.6); otherwise it is asked once a save.
pub(crate) fn offered_tags(
    state: &HomeState,
    data: &HomeData,
    pack: Option<&SlicePack>,
) -> Vec<String> {
    let rules = &data.jobs.question;
    match &state.ledger.question {
        Some(question) if is_paused(&state.ledger, question) => vec![question.tag.clone()],
        None if is_open(&state.ledger, rules, pack) => rules.tags.clone(),
        _ => vec![],
    }
}

fn is_paused(ledger: &Ledger, question: &QuestionJob) -> bool {
    let project = ledger.projects.get(&question.project);
    project.is_some_and(|project| project.bench.is_none())
}

fn is_open(ledger: &Ledger, rules: &QuestionRules, pack: Option<&SlicePack>) -> bool {
    ledger.day >= rules.from_day
        && rules.offers >= 1
        && pack.is_some_and(|pack| has_a_lead(pack, rules))
}

/// Whether the pack holds a card the question's Trial could draw.
fn has_a_lead(pack: &SlicePack, rules: &QuestionRules) -> bool {
    pack.pool().into_iter().any(|card| is_a_lead(card, rules))
}

fn is_a_lead(card: &Card, rules: &QuestionRules) -> bool {
    let game = card.game.as_ref();
    game.is_some_and(|game| game.field == rules.field && game.tier == rules.tier)
}

/// The bench-day of the Trial for a question that starts now (R105, H20).
pub(crate) fn trial_bench_day(state: &HomeState, data: &HomeData) -> BenchDays {
    let rules = &data.jobs.question;
    if covenant::tables_in_effect(state, data) {
        rules.tables_trial_bench_day
    } else {
        rules.trial_bench_day
    }
}
