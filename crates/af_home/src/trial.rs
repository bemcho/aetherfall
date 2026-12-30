//! The choice at a research topic's Trial (plan 24/12/2026, H3; V2 L1725-1735): open to all, or
//! closed. The question's Trial has none, it draws leads (V3 L161). The choice is made once. A
//! Trial still unanswered at the next dawn stays closed, or sooner: when the player goes to the
//! Weighing, or at the proof.

use crate::{
    command::{HomeEvent, HomeRefusal, Prompt},
    data::HomeData,
    ledger::{HomeState, Ledger, TrialManner},
    measures::{TrustReason, move_trust},
};

/// How `discovery`'s Trial was held. One that asked nobody, as in a save from before the choice,
/// was closed.
pub fn manner_of(ledger: &Ledger, discovery: &str) -> TrialManner {
    ledger
        .trial_manners
        .get(discovery)
        .copied()
        .unwrap_or(TrialManner::Closed)
}

fn card_of(discovery: &str) -> Prompt {
    Prompt::Trial {
        discovery: discovery.to_owned(),
    }
}

/// Asks how the Trial of `discovery` is held. The dawn that closes the Month asks nothing: no
/// proof can follow it.
pub(crate) fn ask(
    state: &mut HomeState,
    data: &HomeData,
    events: &mut Vec<HomeEvent>,
    discovery: &str,
) {
    if state.ledger.day > data.clock.month_days {
        return;
    }
    let card = card_of(discovery);
    state.ledger.prompts.push(card.clone());
    events.push(HomeEvent::PromptOpened(card));
}

/// The choice is taken once, while the Trial's card is open.
pub(crate) fn check_choice(state: &HomeState, discovery: &str) -> Result<(), HomeRefusal> {
    if state.ledger.prompts.contains(&card_of(discovery)) {
        Ok(())
    } else {
        Err(HomeRefusal::NotOffered)
    }
}

pub(crate) fn choose(
    state: &mut HomeState,
    events: &mut Vec<HomeEvent>,
    discovery: &str,
    manner: TrialManner,
) -> Result<(), HomeRefusal> {
    check_choice(state, discovery)?;
    keep_choice(state, discovery, manner);
    events.push(HomeEvent::TrialChosen {
        discovery: discovery.to_owned(),
        manner,
        by_default: false,
    });
    Ok(())
}

/// The time to answer is over: a Trial that nobody answered stays closed.
pub(crate) fn close_all_unanswered(state: &mut HomeState, events: &mut Vec<HomeEvent>) {
    let unanswered: Vec<String> = state
        .ledger
        .prompts
        .iter()
        .filter_map(|prompt| match prompt {
            Prompt::Trial { discovery } => Some(discovery.clone()),
            _ => None,
        })
        .collect();
    for discovery in unanswered {
        close_unanswered(state, events, &discovery);
    }
}

/// The proof of `discovery` pays an open Trial its Trust (owner 30/12/2026).
pub(crate) fn settle_at_proof(
    state: &mut HomeState,
    data: &HomeData,
    events: &mut Vec<HomeEvent>,
    discovery: &str,
) {
    if check_choice(state, discovery).is_ok() {
        close_unanswered(state, events, discovery);
    }
    if manner_of(&state.ledger, discovery) == TrialManner::Open {
        let reward = data.trust.open_trial;
        move_trust(
            state,
            data,
            events,
            reward.faction,
            reward.trust,
            TrustReason::OpenTrial,
        );
    }
}

fn close_unanswered(state: &mut HomeState, events: &mut Vec<HomeEvent>, discovery: &str) {
    keep_choice(state, discovery, TrialManner::Closed);
    events.push(HomeEvent::TrialChosen {
        discovery: discovery.to_owned(),
        manner: TrialManner::Closed,
        by_default: true,
    });
}

/// Keeps `manner` on record and takes the card away.
fn keep_choice(state: &mut HomeState, discovery: &str, manner: TrialManner) {
    let card = card_of(discovery);
    state.ledger.prompts.retain(|prompt| *prompt != card);
    state
        .ledger
        .trial_manners
        .insert(discovery.to_owned(), manner);
}
