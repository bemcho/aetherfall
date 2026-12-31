//! Ask a question (HA 3.11): the one research question a Month may put to the pack's cards.

use crate::{
    command::{HomeEvent, HomeRefusal, Prompt},
    covenant,
    data::{HomeData, QuestionRules},
    ids::ProjectId,
    jobs,
    ledger::{HomeState, Job, Ledger},
    time::{BenchDays, Day},
};
use af_cards::{card::Card, draw::draw_leads, pack::SlicePack};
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
/// keeps its own tag, so taking it again resumes it (HA 3.6); otherwise it is asked once a Month.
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
    ledger.day >= rules.from_day && rules.offers >= 1 && pack_with_a_lead(rules, pack).is_some()
}

/// The home's pack when it holds a card the question's Trial could draw.
pub(crate) fn pack_with_a_lead<'a>(
    rules: &QuestionRules,
    pack: Option<&'a SlicePack>,
) -> Option<&'a SlicePack> {
    pack.filter(|pack| pack.pool().into_iter().any(|card| is_a_lead(card, rules)))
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

/// Whether `project` is a question that cannot draw its leads: it waits with no Trial and earns
/// no bench-day, so it never ends with nothing proved (V3 L1525).
pub(crate) fn waits_for_a_lead(
    state: &HomeState,
    data: &HomeData,
    pack: Option<&SlicePack>,
    project: ProjectId,
) -> bool {
    let question = state.ledger.question.as_ref();
    question.is_some_and(|question| question.project == project && question.leads.is_empty())
        && pack_with_a_lead(&data.jobs.question, pack).is_none()
}

/// The question's Trial: its leads are drawn once and kept, so a reload never changes them
/// (R107), and the card that shows them opens.
pub(crate) fn draw_at_trial(
    state: &mut HomeState,
    data: &HomeData,
    events: &mut Vec<HomeEvent>,
    pack: &SlicePack,
) {
    let rules = &data.jobs.question;
    let ledger = &mut state.ledger;
    let question = ledger
        .question
        .as_mut()
        .expect("a question's Trial has its question");
    let drawn = ledger.draws.entry((rules.field, rules.tier)).or_default();
    question.leads = draw_leads(
        &pack.pool(),
        ledger.age_seed,
        rules.field,
        rules.tier,
        *drawn,
        &question.tag,
        &rules.draw_weights,
    );
    *drawn += 1;
    ledger.cards_met.extend(question.leads.iter().cloned());
    events.push(HomeEvent::LeadsDrawn {
        project: question.project,
        leads: question.leads.clone(),
    });
    let card = leads_card(question);
    ledger.prompts.push(card.clone());
    events.push(HomeEvent::PromptOpened(card));
}

fn leads_card(question: &QuestionJob) -> Prompt {
    Prompt::Leads {
        project: question.project,
    }
}

/// The question whose leads card is open.
fn question_on_the_card(ledger: &Ledger) -> Option<&QuestionJob> {
    let question = ledger.question.as_ref()?;
    ledger
        .prompts
        .contains(&leads_card(question))
        .then_some(question)
}

/// One of the drawn leads may be picked, once, while their card is open (HA 3.11).
pub(crate) fn check_pick(state: &HomeState, lead: &str) -> Result<(), HomeRefusal> {
    let question = question_on_the_card(&state.ledger)
        .filter(|question| question.pick.is_none())
        .ok_or(HomeRefusal::NotOffered)?;
    if !question.leads.iter().any(|drawn| drawn == lead) {
        return Err(HomeRefusal::UnknownLead);
    }
    Ok(())
}

/// The player's pick; the card stays open and shows it.
pub(crate) fn pick(
    state: &mut HomeState,
    events: &mut Vec<HomeEvent>,
    lead: &str,
) -> Result<(), HomeRefusal> {
    check_pick(state, lead)?;
    let question = state
        .ledger
        .question
        .as_mut()
        .expect("a checked pick has its question");
    question.pick = Some(lead.to_owned());
    events.push(HomeEvent::LeadPicked {
        project: question.project,
        card: lead.to_owned(),
        by_default: false,
    });
    Ok(())
}

/// The leads card of `project` is put away only after a pick (HA 3.11).
pub(crate) fn check_dismiss_leads(
    state: &HomeState,
    project: ProjectId,
) -> Result<(), HomeRefusal> {
    question_on_the_card(&state.ledger)
        .filter(|question| question.project == project && question.pick.is_some())
        .map(|_| ())
        .ok_or(HomeRefusal::NotOffered)
}

/// The dawn after the Trial: the first lead is taken when none was picked, and the card closes
/// either way (R105).
pub(crate) fn default_pick_at_dawn(state: &mut HomeState, events: &mut Vec<HomeEvent>) {
    pick_first_lead_if_unpicked(state, events);
    let prompts = &mut state.ledger.prompts;
    prompts.retain(|prompt| !matches!(prompt, Prompt::Leads { .. }));
}

fn pick_first_lead_if_unpicked(state: &mut HomeState, events: &mut Vec<HomeEvent>) {
    let Some(question) = &mut state.ledger.question else {
        return;
    };
    if question.pick.is_some() {
        return;
    }
    let Some(first) = question.leads.first().cloned() else {
        return;
    };
    question.pick = Some(first.clone());
    events.push(HomeEvent::LeadPicked {
        project: question.project,
        card: first,
        by_default: true,
    });
}

/// The job's end proves the pick, the first lead when there is none yet, and moves nothing else
/// of the home (R108, R109). The pick is already among the cards met, as every drawn lead is.
pub(crate) fn prove(state: &mut HomeState, events: &mut Vec<HomeEvent>) {
    pick_first_lead_if_unpicked(state, events);
    if let Some(question) = &mut state.ledger.question {
        question.proved = question.pick.is_some();
    }
}
