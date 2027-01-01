//! The hands of a player, for the tests of the hint: the orders that can be given without a card,
//! the answers to a card, and doing what the hint says.

use super::{NextStep, state_of};
use crate::{
    command::{HomeAction, HomeCommand, Prompt},
    covenant::quiet_options,
    data::HomeData,
    events::{self, ChoiceNeeds, EventChoice},
    ids::{BenchId, PlotId, ProjectId},
    jobs::JobChoice,
    ledger::TrialManner,
    sim::HomeSim,
    tender,
    testkit::{home, home_with, refusal},
    weighing::WeighingReport,
};
use af_cards::testkit::test_pack;

pub(super) const BENCH_1: BenchId = BenchId(0);
pub(super) const BENCH_2: BenchId = BenchId(1);

pub(super) fn home_with_the_pack() -> HomeSim {
    let sim = home();
    home_with(sim.data().clone(), sim.setup().clone(), Some(test_pack()))
}

pub(super) fn copy_of(sim: &HomeSim) -> HomeSim {
    HomeSim::from_state(
        sim.data().clone(),
        sim.setup().clone(),
        state_of(sim),
        sim.pack().cloned(),
    )
}

/// Does `action` at the held tick, and checks that the rules took it.
pub(super) fn give(sim: &mut HomeSim, action: HomeAction) {
    let command = HomeCommand {
        tick: sim.tick(),
        action,
    };
    sim.apply_held(std::slice::from_ref(&command));
    assert_eq!(refusal(sim.events()), None, "{command:?}");
}

/// `sim` after `action`, with `sim` left as it is.
pub(super) fn after(sim: &HomeSim, action: HomeAction) -> HomeSim {
    let mut copy = copy_of(sim);
    give(&mut copy, action);
    copy
}

pub(super) fn research(discovery: &str) -> JobChoice {
    JobChoice::Research {
        discovery: discovery.into(),
    }
}

pub(super) fn assign(bench: BenchId, job: JobChoice) -> HomeAction {
    HomeAction::Assign { bench, job }
}

pub(super) fn build_use(use_id: &str) -> HomeAction {
    crate::testkit::build(use_id)
}

/// Every order that needs no card, whether the rules allow it or not.
pub(super) fn every_order(data: &HomeData) -> Vec<HomeAction> {
    let uses = || data.tree.iter().flat_map(|entry| &entry.uses);
    let topics = data.jobs.research.topics.iter();
    let tags = data.jobs.question.tags.iter();
    let jobs: Vec<JobChoice> = topics
        .map(|topic| research(&topic.discovery))
        .chain([JobChoice::MendingNets])
        .chain(uses().map(|row| JobChoice::ReadyUse {
            use_id: row.id.clone(),
        }))
        .chain(tags.map(|tag| JobChoice::AskQuestion { tag: tag.clone() }))
        .collect();
    let work = [BENCH_1, BENCH_2]
        .into_iter()
        .flat_map(|bench| jobs.iter().map(move |job| assign(bench, job.clone())));
    let shelves = (0..data.shelf.plots).map(|plot| HomeAction::PlaceShelf { plot: PlotId(plot) });
    work.chain(uses().map(|row| build_use(&row.id)))
        .chain(shelves)
        .collect()
}

/// Every answer to `card` that the rules allow, as the card offers them; none where it asks nothing
/// more.
pub(super) fn answers_to(sim: &HomeSim, card: &Prompt, battle: &WeighingReport) -> Vec<HomeAction> {
    let state = state_of(sim);
    let mut answers = match card {
        Prompt::StartCard | Prompt::Say | Prompt::Echo => vec![HomeAction::Dismiss(card.clone())],
        Prompt::Tender => tender::options(&state, sim.data())
            .into_iter()
            .map(|option| HomeAction::FileTender { area: option.area })
            .collect(),
        Prompt::Call => vec![HomeAction::GoToWeighing],
        Prompt::AwaitResult => vec![HomeAction::RecordWeighing(battle.clone())],
        Prompt::Event { id } => answers_to_event(sim, id),
        Prompt::Leads { .. } => {
            let question = sim.ledger().question.as_ref().expect("its leads are drawn");
            let leads = question.leads.iter().cloned();
            leads.map(|card| HomeAction::PickLead { card }).collect()
        }
        Prompt::QuietSay { .. } => quiet_options(&state, sim.data())
            .into_iter()
            .map(|option| HomeAction::NameQuietArea { area: option.area })
            .collect(),
        Prompt::Trial { discovery } => [TrialManner::Open, TrialManner::Closed]
            .map(|manner| HomeAction::ChooseTrial {
                discovery: discovery.clone(),
                manner,
            })
            .to_vec(),
        Prompt::Close => vec![HomeAction::CloseMonth],
        // Its buttons are orders.
        Prompt::FreeUse => vec![],
    };
    answers.retain(|answer| sim.check(answer).is_ok());
    answers
}

fn answers_to_event(sim: &HomeSim, id: &str) -> Vec<HomeAction> {
    let event = events::event(sim.data(), id).expect("an open card is of an event");
    let choices = event.choices.iter();
    choices
        .flat_map(|choice| {
            let picks = picks_for(sim, choice).into_iter();
            picks.map(|(bench, project)| HomeAction::AnswerEvent {
                id: id.to_owned(),
                choice: choice.id.clone(),
                bench,
                project,
            })
        })
        .collect()
}

fn picks_for(sim: &HomeSim, choice: &EventChoice) -> Vec<(Option<BenchId>, Option<ProjectId>)> {
    let running = events::running_projects(sim.ledger());
    match choice.needs {
        ChoiceNeeds::Bench => vec![(Some(BENCH_1), None), (Some(BENCH_2), None)],
        ChoiceNeeds::RunningProject if !running.is_empty() => running
            .into_iter()
            .map(|project| (None, Some(project)))
            .collect(),
        ChoiceNeeds::Nothing | ChoiceNeeds::RunningProject => vec![(None, None)],
    }
}

/// What a player who trusts the hint does; `None` where it lets time run. `answer` settles a card,
/// as the hint names no answer.
pub(super) fn obey(
    sim: &HomeSim,
    step: &NextStep,
    answer: impl Fn(&HomeSim, &Prompt) -> HomeAction,
) -> Option<HomeAction> {
    match step {
        NextStep::BeginNextMonth | NextStep::LetTimeRun { .. } => None,
        NextStep::PutToWork { work, .. } => Some(assign(work.bench, work.job.clone())),
        NextStep::BuildUse { use_id, .. } => Some(build_use(use_id)),
        NextStep::Answer(card) | NextStep::LookAt { card, .. } => Some(answer(sim, card)),
    }
}
