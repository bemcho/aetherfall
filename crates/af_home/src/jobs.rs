use crate::{
    command::{HomeEvent, HomeRefusal},
    covenant,
    data::{HomeData, JobKind},
    ids::{BenchId, ProjectId},
    ledger::{Bench, DiscoveryState, HomeState, Job, Ledger, Project},
    purse,
    question::{self, QuestionJob},
    time::BenchDays,
    trial,
};
use af_cards::{
    pack::SlicePack,
    tree::{Cost, TreeEntry},
};
use af_sim::fixed::{Aether60, aether};
use serde::{Deserialize, Serialize};
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum JobChoice {
    Research { discovery: String },
    MendingNets,
    ReadyUse { use_id: String },
    AskQuestion { tag: String },
}
impl JobChoice {
    pub fn kind(&self) -> JobKind {
        match self {
            Self::Research { .. } => JobKind::Research,
            Self::MendingNets => JobKind::MendingNets,
            Self::ReadyUse { .. } => JobKind::ReadyUse,
            Self::AskQuestion { .. } => JobKind::AskQuestion,
        }
    }
}

fn paused(state: &HomeState, job: &Job) -> Option<ProjectId> {
    state
        .ledger
        .projects
        .values()
        .find(|p| p.bench.is_none() && &p.job == job)
        .map(|p| p.id)
}
/// What `bench` may take now, of the jobs its hall does. `pack` is the home's pack: without a card
/// to lead with, the question is not offered (HA 3.11).
pub fn offers(
    state: &HomeState,
    data: &HomeData,
    pack: Option<&SlicePack>,
    bench: BenchId,
) -> Vec<JobChoice> {
    let l = &state.ledger;
    let Some(b) = l.benches.get(usize::from(bench.0)) else {
        return vec![];
    };
    if b.away.is_some() || b.project.is_some() {
        return vec![];
    }
    let mut choices: Vec<_> = research_offers(state, data).collect();
    if l.day > data.jobs.mending_nets.fixed_to_day {
        choices.push(JobChoice::MendingNets);
    }
    choices.extend(ready_use_offers(state, data));
    let tags = question::offered_tags(state, data, pack);
    choices.extend(tags.into_iter().map(|tag| JobChoice::AskQuestion { tag }));
    choices.retain(|choice| data.jobs.hall_does(bench, choice.kind()));
    choices
}
/// Each research topic that is not started yet, or paused, in the data's order.
fn research_offers<'a>(
    state: &'a HomeState,
    data: &'a HomeData,
) -> impl Iterator<Item = JobChoice> + 'a {
    data.jobs
        .research
        .topics
        .iter()
        .map(|topic| &topic.discovery)
        .filter(move |discovery| is_open_to_research(state, discovery))
        .map(|discovery| JobChoice::Research {
            discovery: discovery.clone(),
        })
}
fn is_open_to_research(state: &HomeState, discovery: &str) -> bool {
    let job = Job::Research {
        discovery: discovery.to_owned(),
    };
    match state.ledger.discoveries[discovery] {
        DiscoveryState::Open => true,
        DiscoveryState::Running => paused(state, &job).is_some(),
        _ => false,
    }
}
/// Ready a use for each locked use, from `jobs.ready_use.from_day` while a covenant stands, in
/// the tree row's use order (H7). A paused Ready project is offered again, so it resumes.
fn ready_use_offers(state: &HomeState, data: &HomeData) -> Vec<JobChoice> {
    let ledger = &state.ledger;
    if ledger.day < data.jobs.ready_use.from_day {
        return vec![];
    }
    covenant::locked_uses(state, data)
        .filter(|row| is_open_to_ready(ledger, &row.id))
        .map(|row| JobChoice::ReadyUse {
            use_id: row.id.clone(),
        })
        .collect()
}
/// Not built, not readied and not being readied on a Bench: one Bench per use, readied once.
fn is_open_to_ready(ledger: &Ledger, use_id: &str) -> bool {
    !ledger.built.iter().any(|built| built.use_id == use_id)
        && !ledger.readied.contains(use_id)
        && !is_being_readied(ledger, use_id)
}
fn is_being_readied(ledger: &Ledger, use_id: &str) -> bool {
    ledger.projects.values().any(|project| {
        project.bench.is_some()
            && matches!(&project.job, Job::ReadyUse { use_id: readying } if readying == use_id)
    })
}
fn research_entry<'a>(data: &'a HomeData, id: &str) -> &'a TreeEntry {
    data.entry(id).expect("validated research row")
}
fn research_cost(data: &HomeData, id: &str) -> Cost {
    research_entry(data, id)
        .cost
        .expect("validated research cost")
}
pub fn needed(data: &HomeData, job: &Job, tables: bool) -> BenchDays {
    let nets = &data.jobs.mending_nets;
    let ready = &data.jobs.ready_use;
    let question = &data.jobs.question;
    match job {
        Job::Research { discovery } => {
            if tables {
                data.jobs.research.tables_bench_days
            } else {
                research_cost(data, discovery).bench_days
            }
        }
        Job::MendingNets => {
            if tables {
                nets.tables_bench_days
            } else {
                nets.bench_days
            }
        }
        Job::ReadyUse { .. } => {
            if tables {
                ready.tables_bench_days
            } else {
                ready.bench_days
            }
        }
        Job::AskQuestion => {
            if tables {
                question.tables_bench_days
            } else {
                question.bench_days
            }
        }
    }
}
/// The Aether that research of `discovery` costs today, every discount off, whether or not it can
/// be started.
pub(crate) fn research_price(state: &HomeState, data: &HomeData, discovery: &str) -> Aether60 {
    let entry = research_entry(data, discovery);
    let full = aether(research_cost(data, discovery).aether.into());
    covenant::discounted(state, data, entry.field, entry.tier, full)
}

/// The Aether `choice` costs to start now; a paused job is paid for already. A screen shows it
/// through `HomeSim::price`.
pub(crate) fn price(state: &HomeState, data: &HomeData, choice: &JobChoice) -> Aether60 {
    match choice {
        JobChoice::Research { discovery }
            if state.ledger.discoveries.get(discovery) == Some(&DiscoveryState::Open) =>
        {
            research_price(state, data, discovery)
        }
        JobChoice::AskQuestion { .. } if state.ledger.question.is_none() => {
            let question = &data.jobs.question;
            let full = aether(question.aether.into());
            covenant::discounted(state, data, question.field, question.tier, full)
        }
        _ => 0,
    }
}
pub(crate) fn check_assign(
    state: &HomeState,
    data: &HomeData,
    pack: Option<&SlicePack>,
    bench: BenchId,
    job: &JobChoice,
) -> Result<(), HomeRefusal> {
    // A question nobody may ask is refused as such on any Bench, a busy one included (M16 T4).
    if let JobChoice::AskQuestion { tag } = job
        && !question::offered_tags(state, data, pack).contains(tag)
    {
        return Err(HomeRefusal::NotOffered);
    }
    if !data.jobs.hall_does(bench, job.kind()) {
        return Err(HomeRefusal::WrongBench);
    }
    let b = state
        .ledger
        .benches
        .get(usize::from(bench.0))
        .ok_or(HomeRefusal::WrongBench)?;
    if b.away.is_some() {
        return Err(HomeRefusal::BenchAway);
    }
    if b.project.is_some() {
        return Err(HomeRefusal::BenchBusy);
    }
    if !offers(state, data, pack, bench).contains(job) {
        return Err(HomeRefusal::NotOffered);
    }
    if price(state, data, job) > state.ledger.aether {
        return Err(HomeRefusal::NotEnoughAether);
    }
    Ok(())
}
fn job_of(choice: &JobChoice) -> Job {
    match choice {
        JobChoice::Research { discovery } => Job::Research {
            discovery: discovery.clone(),
        },
        JobChoice::MendingNets => Job::MendingNets,
        JobChoice::ReadyUse { use_id } => Job::ReadyUse {
            use_id: use_id.clone(),
        },
        JobChoice::AskQuestion { .. } => Job::AskQuestion,
    }
}
pub(crate) fn assign(
    state: &mut HomeState,
    data: &HomeData,
    events: &mut Vec<HomeEvent>,
    bench: BenchId,
    choice: JobChoice,
) -> Result<(), HomeRefusal> {
    let cost = price(state, data, &choice);
    let job = job_of(&choice);
    if let Some(id) = paused(state, &job) {
        state.ledger.projects.get_mut(&id).unwrap().bench = Some(bench);
        state.ledger.benches[usize::from(bench.0)].project = Some(id);
    } else {
        purse::pay(state, cost)?;
        let id = start(state, data, events, bench, job);
        state.ledger.projects.get_mut(&id).unwrap().aether_paid = cost;
        if let JobChoice::AskQuestion { tag } = choice {
            state.ledger.question = Some(QuestionJob::funded(id, tag));
        }
    }
    Ok(())
}
/// The bench-days a job has done when its Trial comes: the Trial's bench-day minus one (HA 3.6).
fn trial_after(state: &HomeState, data: &HomeData, job: &Job) -> Option<BenchDays> {
    let trial_bench_day = match job {
        Job::Research { .. } => data.jobs.research.trial_bench_day,
        Job::AskQuestion => question::trial_bench_day(state, data),
        Job::MendingNets | Job::ReadyUse { .. } => return None,
    };
    Some(trial_bench_day - 1)
}
pub(crate) fn start(
    state: &mut HomeState,
    data: &HomeData,
    _events: &mut Vec<HomeEvent>,
    bench: BenchId,
    job: Job,
) -> ProjectId {
    // The length is fixed when the job starts, so a running job keeps its own (H20).
    let length = needed(data, &job, covenant::tables_in_effect(state, data));
    let trial_after = trial_after(state, data, &job);
    let l = &mut state.ledger;
    let id = ProjectId(l.next_project);
    l.next_project += 1;
    if let Job::Research { discovery } = &job {
        l.discoveries
            .insert(discovery.clone(), DiscoveryState::Running);
    }
    l.projects.insert(
        id,
        Project {
            id,
            needed: length,
            job,
            bench: Some(bench),
            done: 0,
            trial_after,
            trial_fired: false,
            aether_paid: 0,
            started_day: l.day,
        },
    );
    l.benches[usize::from(bench.0)].project = Some(id);
    id
}
pub(crate) fn fixed_jobs_at_dawn(
    state: &mut HomeState,
    data: &HomeData,
    events: &mut Vec<HomeEvent>,
) {
    let nets = &data.jobs.mending_nets;
    let bench = state.ledger.benches[usize::from(nets.fixed_bench)];
    if state.ledger.day <= nets.fixed_to_day && bench.project.is_none() {
        start(state, data, events, bench.id, Job::MendingNets);
    }
}
pub(crate) fn credit_at_dusk(
    state: &mut HomeState,
    data: &HomeData,
    events: &mut Vec<HomeEvent>,
    pack: Option<&SlicePack>,
) {
    for b in state.ledger.benches {
        if let Some(project) = b.project
            && b.away.is_none()
            && !question::waits_for_a_lead(state, data, pack, project)
        {
            state.ledger.projects.get_mut(&project).unwrap().done += 1;
            events.push(HomeEvent::BenchDay {
                bench: b.id,
                project,
            });
        }
    }
}
/// The Bench on which `project` finishes at this dusk: one at work, with all the bench-days done.
/// Even when an event gave it its last days, a paused project waits for a Bench, and one on an
/// away Bench for the crew. `docket::projected_end` names this dusk in advance.
fn finishing_bench(benches: &[Bench; 2], project: &Project) -> Option<BenchId> {
    let bench = &benches[usize::from(project.bench?.0)];
    (bench.away.is_none() && project.done >= project.needed).then_some(bench.id)
}
pub(crate) fn complete_at_dusk(
    state: &mut HomeState,
    data: &HomeData,
    events: &mut Vec<HomeEvent>,
) {
    let benches = state.ledger.benches;
    let finished: Vec<_> = state
        .ledger
        .projects
        .extract_if(.., |_, p| finishing_bench(&benches, p).is_some())
        .filter_map(|(id, p)| Some((id, finishing_bench(&benches, &p)?, p)))
        .collect();
    for (project, bench, p) in finished {
        state.ledger.benches[usize::from(bench.0)].project = None;
        if p.job == Job::AskQuestion {
            question::prove(state, events);
        }
        events.push(HomeEvent::ProjectDone {
            project,
            job: p.job.clone(),
        });
        match p.job {
            Job::Research { discovery } => {
                state
                    .ledger
                    .discoveries
                    .insert(discovery.clone(), DiscoveryState::Proved);
                trial::settle_at_proof(state, data, events, &discovery);
                crate::tender::open_at_proof(state, data, events);
            }
            Job::MendingNets => {
                let nets = &data.jobs.mending_nets;
                state.ledger.aether += aether(nets.pays_aether.into());
                state.ledger.nets_rounds += 1;
                if bench.0 == nets.fixed_bench && state.ledger.day <= nets.fixed_to_day {
                    start(state, data, events, bench, Job::MendingNets);
                    continue;
                }
            }
            Job::ReadyUse { use_id } => {
                state.ledger.readied.insert(use_id);
            }
            // Proved above: a default pick is told before the project's end.
            Job::AskQuestion => {}
        }
        events.push(HomeEvent::BenchFree { bench });
    }
}

/// Holds each Trial that is due, once (H22). A question's Trial draws its leads from `pack`;
/// while the pack has none to draw, that Trial waits (HA 3.11). A topic's Trial asks how it is held.
pub(crate) fn trial_check_at_dawn(
    state: &mut HomeState,
    data: &HomeData,
    events: &mut Vec<HomeEvent>,
    pack: Option<&SlicePack>,
) {
    for project in due_trials(&state.ledger) {
        match state.ledger.projects[&project].job.clone() {
            Job::Research { discovery } => {
                hold_trial(state, events, project);
                trial::ask(state, data, events, &discovery);
            }
            Job::AskQuestion => {
                if let Some(pack) = question::pack_with_a_lead(&data.jobs.question, pack) {
                    hold_trial(state, events, project);
                    question::draw_at_trial(state, data, events, pack);
                }
            }
            Job::MendingNets | Job::ReadyUse { .. } => {}
        }
    }
}
fn due_trials(ledger: &Ledger) -> Vec<ProjectId> {
    ledger
        .projects
        .values()
        .filter(|p| !p.trial_fired && p.trial_after.is_some_and(|n| p.done >= n))
        .map(|p| p.id)
        .collect()
}
fn hold_trial(state: &mut HomeState, events: &mut Vec<HomeEvent>, project: ProjectId) {
    state.ledger.projects.get_mut(&project).unwrap().trial_fired = true;
    events.push(HomeEvent::TrialHeld { project });
}
pub(crate) fn check_stop(
    state: &HomeState,
    data: &HomeData,
    bench: BenchId,
) -> Result<(), HomeRefusal> {
    let b = state
        .ledger
        .benches
        .get(usize::from(bench.0))
        .ok_or(HomeRefusal::WrongBench)?;
    let nets = &data.jobs.mending_nets;
    if b.project.is_none() || (bench.0 == nets.fixed_bench && state.ledger.day <= nets.fixed_to_day)
    {
        return Err(HomeRefusal::NotOffered);
    }
    Ok(())
}
pub(crate) fn stop(state: &mut HomeState, events: &mut Vec<HomeEvent>, bench: BenchId) {
    let id = state.ledger.benches[usize::from(bench.0)]
        .project
        .take()
        .expect("checked active Bench");
    state.ledger.projects.get_mut(&id).unwrap().bench = None;
    events.push(HomeEvent::BenchFree { bench });
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        command::{HomeAction, HomeCommand, Prompt},
        sim::HomeSim,
        testkit::*,
        time::{TICKS_PER_DAY, dawn_of, dusk_of},
        trace::run_to_block,
    };
    use crate::{ledger::BuiltUse, measures::BuildFrom};
    use af_cards::{testkit::test_pack, use_row::Area};
    use af_sim::{ids::Faction, outcome::EndReason};
    fn research_choice(discovery: &str) -> JobChoice {
        JobChoice::Research {
            discovery: discovery.into(),
        }
    }
    fn assign_research(discovery: &str) -> HomeAction {
        HomeAction::Assign {
            bench: BenchId(0),
            job: research_choice(discovery),
        }
    }
    fn research(id: u8) -> HomeAction {
        HomeAction::Assign {
            bench: BenchId(id),
            job: JobChoice::Research {
                discovery: "PLA-2c".into(),
            },
        }
    }
    fn idle() -> HomeSim {
        let mut sim = home();
        dismiss_start_card(&mut sim);
        sim
    }
    fn proved() -> HomeSim {
        let mut sim = home();
        start_day1(&mut sim);
        run_to_tick(&mut sim, 2341);
        sim
    }
    #[test]
    fn bench_2_takes_mending_nets_at_the_dawn_of_day_one() {
        // V2 L1539, L1563
        let mut sim = home();
        run_to_tick(&mut sim, 1);
        let p = &sim.ledger().projects[&ProjectId(1)];
        assert_eq!(
            (sim.ledger().benches[1].project, &p.job, p.needed, p.done),
            (Some(ProjectId(1)), &Job::MendingNets, 10, 0)
        );
    }
    #[test]
    fn long_count_started_on_day_one_is_proved_at_the_dusk_of_day_ten() {
        // V2 L1565, L1602; T3, R54
        let mut sim = home();
        start_day1(&mut sim);
        assert_eq!(sim.ledger().aether, aether(200)); // V2 L1538
        assert_eq!(sim.ledger().discoveries["PLA-2c"], DiscoveryState::Running);
        run_to_tick(&mut sim, 2_340);
        assert_eq!(sim.ledger().projects[&ProjectId(2)].done, 9);
        let events = act_nothing(&mut sim); // the step for tick 2,340 (dusk of day 10)
        assert!(events.contains(&HomeEvent::ProjectDone {
            project: ProjectId(2),
            job: Job::Research {
                discovery: "PLA-2c".into()
            }
        }));
        assert!(events.contains(&HomeEvent::ProjectDone {
            project: ProjectId(1),
            job: Job::MendingNets
        }));
        assert_eq!(sim.ledger().discoveries["PLA-2c"], DiscoveryState::Proved);
        assert_eq!(sim.ledger().aether, aether(410)); // 400 - 200 + 10 x 15 + 60
        assert_eq!(sim.ledger().nets_rounds, 1);
        assert_eq!(sim.ledger().benches[1].project, Some(ProjectId(3))); // the second round, day 10 <= 15
        assert_eq!(sim.ledger().benches[0].project, None);
        assert_eq!(sim.tick(), 2_341);
    }
    #[test]
    fn the_lengths_follow_season_tables() {
        // V2 L1546; R59
        let d = HomeData::builtin().unwrap();
        assert_eq!(
            (
                needed(&d, &Job::MendingNets, false),
                needed(&d, &Job::MendingNets, true)
            ),
            (10, 8)
        );
        assert_eq!(
            (
                needed(
                    &d,
                    &Job::ReadyUse {
                        use_id: "PLA-2c.Planet".into()
                    },
                    false
                ),
                needed(
                    &d,
                    &Job::ReadyUse {
                        use_id: "PLA-2c.Planet".into()
                    },
                    true
                )
            ),
            (5, 4)
        );
        assert_eq!(
            needed(
                &d,
                &Job::Research {
                    discovery: "PLA-2c".into()
                },
                true
            ),
            8
        );
    }

    #[test]
    fn every_job_is_a_fifth_shorter_under_season_tables_rounded_up() {
        // V2 L3395, L3426; lead 24/12/2026. The rule stands at the data, in home.ron.
        let d = HomeData::builtin().unwrap();
        let research = d.jobs.research.topics.iter().map(|topic| Job::Research {
            discovery: topic.discovery.clone(),
        });
        let others = [
            Job::MendingNets,
            Job::ReadyUse {
                use_id: "PLA-2c.Planet".into(),
            },
            Job::AskQuestion,
        ];
        for job in research.chain(others) {
            let shortened = (needed(&d, &job, false) * 4).div_ceil(5).max(1);
            assert_eq!(needed(&d, &job, true), shortened, "{job:?}");
        }
    }

    #[test]
    fn storm_salt_begun_on_day_16_under_the_tables_is_proved_at_the_dusk_of_day_23() {
        let mut sim = home();
        // Ironcrown carries the People Tender and names Science: Season Tables is built.
        to_covenant(&mut sim, Area::People, carried(Faction::Ironcrown));
        act(&mut sim, assign_research("PLA-2d"));
        assert_eq!(project_on(sim.ledger(), BenchId(0)).needed, 8);
        run_quietly_to_tick(&mut sim, dusk_of(23));
        assert_eq!(sim.ledger().discoveries["PLA-2d"], DiscoveryState::Running);
        run_quietly_to_tick(&mut sim, dusk_of(23) + 1);
        assert_eq!(sim.ledger().discoveries["PLA-2d"], DiscoveryState::Proved);
    }

    #[test]
    fn storm_salt_begun_on_day_11_keeps_its_10_days_when_the_tables_are_built() {
        // H20: a job's length is fixed when it starts.
        let mut sim = home();
        start_day1(&mut sim);
        run_to_tick(&mut sim, dusk_of(10) + 1);
        act(&mut sim, HomeAction::FileTender { area: Area::People });
        run_to_tick(&mut sim, dawn_of(11) + 1);
        act(&mut sim, assign_research("PLA-2d"));
        run_to_block(&mut sim, TICKS_PER_DAY * 5);
        act(&mut sim, HomeAction::GoToWeighing);
        run_to_block(&mut sim, TICKS_PER_DAY);
        let report = carried(Faction::Ironcrown);
        act(&mut sim, HomeAction::RecordWeighing(report));
        act(&mut sim, HomeAction::Dismiss(Prompt::Say));
        assert!(sim.tables_in_effect());
        assert_eq!(project_on(sim.ledger(), BenchId(0)).needed, 10);
        run_quietly_to_tick(&mut sim, dusk_of(20));
        assert_eq!(sim.ledger().discoveries["PLA-2d"], DiscoveryState::Running);
        run_quietly_to_tick(&mut sim, dusk_of(20) + 1);
        assert_eq!(sim.ledger().discoveries["PLA-2d"], DiscoveryState::Proved);
    }

    #[test]
    fn nothing_finishes_one_tick_early() {
        let mut sim = home();
        start_day1(&mut sim);
        run_to_tick(&mut sim, 2339);
        assert!(act_nothing(&mut sim).is_empty());
        assert_eq!(sim.ledger().projects[&ProjectId(2)].done, 9);
    }
    #[test]
    fn an_away_bench_offers_nothing_and_misses_dusk_credit() {
        use crate::ledger::{Away, AwayReason};
        let mut sim = idle();
        let away = Away {
            back_on: 2,
            reason: AwayReason::Nursing,
            pay_on_return: 0,
        };
        for bench in &mut sim.state_mut().ledger.benches {
            bench.away = Some(away);
        }
        assert!(sim.offers(BenchId(0)).is_empty());
        assert_eq!(sim.check(&research(0)), Err(HomeRefusal::BenchAway));
        assert_eq!(sim.check(&research(1)), Err(HomeRefusal::WrongBench));
        assert_eq!(
            sim.check(&HomeAction::Assign {
                bench: BenchId(1),
                job: JobChoice::MendingNets
            }),
            Err(HomeRefusal::BenchAway)
        );
        run_to_tick(&mut sim, dusk_of(1));
        assert_eq!(
            act_nothing(&mut sim),
            [HomeEvent::Dusk { banked: aether(15) }]
        );
        assert_eq!(sim.ledger().projects[&ProjectId(1)].done, 0);
    }
    #[test]
    fn long_count_goes_only_to_bench_1() {
        let mut sim = idle();
        assert_eq!(
            refusal(&act(&mut sim, research(1))),
            Some(HomeRefusal::WrongBench)
        );
        assert_eq!(sim.ledger().aether, aether(400));
    }
    #[test]
    fn a_topic_is_researched_once() {
        let mut sim = home();
        to_covenant(&mut sim, Area::People, carried(Faction::Tidewardens));
        act(&mut sim, assign_research("PLA-2d"));
        run_quietly_to_tick(&mut sim, dusk_of(25) + 1);
        assert_eq!(sim.ledger().discoveries["PLA-2d"], DiscoveryState::Proved);
        for discovery in ["PLA-2c", "PLA-2d"] {
            let again = research_choice(discovery);
            assert!(!sim.offers(BenchId(0)).contains(&again), "{discovery}");
        }
    }
    #[test]
    fn either_topic_can_be_first() {
        for first in ["PLA-2c", "PLA-2d"] {
            let mut sim = idle();
            assert_eq!(
                sim.offers(BenchId(0)),
                [research_choice("PLA-2c"), research_choice("PLA-2d")]
            );
            assert_eq!(refusal(&act(&mut sim, assign_research(first))), None);
            assert_eq!(sim.ledger().aether, aether(200)); // both cost 200, V2 L3378 and L3381
            run_to_tick(&mut sim, dusk_of(10) + 1);
            assert_eq!(sim.ledger().discoveries[first], DiscoveryState::Proved);
            assert!(sim.ledger().prompts.contains(&Prompt::Tender), "{first}");
        }
    }
    #[test]
    fn the_other_topic_is_offered_the_day_after_the_first_proof() {
        let mut sim = proved();
        assert_eq!(sim.offers(BenchId(0)), [research_choice("PLA-2d")]);
        run_to_tick(&mut sim, dawn_of(11) + 1);
        assert_eq!(refusal(&act(&mut sim, assign_research("PLA-2d"))), None);
        assert_eq!(sim.ledger().discoveries["PLA-2d"], DiscoveryState::Running);
    }
    /// The Keepers file for the player on day 11, so day 16 is reached through the Call and the
    /// Weighing gate (V2 L1542, Decision M12-2).
    #[test]
    fn bench_1_offers_only_the_other_topic_from_the_first_proof_to_day_15() {
        let mut sim = proved();
        let other = [research_choice("PLA-2d")];
        assert_eq!(sim.offers(BenchId(0)), other);
        run_to_block(&mut sim, TICKS_PER_DAY * 5);
        assert!(
            sim.ledger().prompts.contains(&Prompt::Call),
            "not at the Call"
        );
        assert_eq!(sim.offers(BenchId(0)), other);
        act(&mut sim, HomeAction::GoToWeighing);
        run_to_block(&mut sim, TICKS_PER_DAY);
        assert_eq!(sim.tick(), dawn_of(16));
        assert_eq!(sim.offers(BenchId(0)), other);
        let draw = weighing_report(None, EndReason::Timeout, 600, 600);
        act(&mut sim, HomeAction::RecordWeighing(draw));
        assert_eq!(sim.ledger().day, 16);
        // The draw builds the finder's Planet use, so the other two may be readied (H7).
        assert_eq!(
            sim.offers(BenchId(0)),
            [
                research_choice("PLA-2d"),
                ready("PLA-2c.People"),
                ready("PLA-2c.Science")
            ]
        );
    }
    #[test]
    fn long_count_needs_200_aether() {
        let mut sim = idle();
        sim.state_mut().ledger.aether = aether(200) - 1;
        assert_eq!(
            refusal(&act(&mut sim, research(0))),
            Some(HomeRefusal::NotEnoughAether)
        );
        assert_eq!(sim.ledger().discoveries["PLA-2c"], DiscoveryState::Open);
        assert_eq!(sim.ledger().aether, aether(200) - 1);
    }
    #[test]
    fn two_assigns_of_long_count_in_one_tick_pay_once() {
        let mut sim = idle();
        let command = HomeCommand {
            tick: sim.tick(),
            action: research(0),
        };
        sim.step(&[command.clone(), command]);
        assert_eq!(
            sim.events(),
            [HomeEvent::Refused {
                reason: HomeRefusal::BenchBusy
            }]
        );
        assert_eq!(sim.ledger().aether, aether(200));
        assert_eq!(
            sim.ledger().projects[&ProjectId(2)].aether_paid,
            aether(200)
        );
    }
    #[test]
    fn an_assign_while_the_start_card_is_open_is_refused_and_costs_nothing() {
        let mut sim = home();
        run_to_tick(&mut sim, 1);
        assert_eq!(
            refusal(&act(&mut sim, research(0))),
            Some(HomeRefusal::Blocked)
        );
        assert_eq!(sim.ledger().aether, aether(400));
        assert_eq!(sim.ledger().discoveries["PLA-2c"], DiscoveryState::Open);
        assert_eq!(sim.tick(), 1);
    }
    #[test]
    fn a_job_started_on_day_36_finishes_at_the_dusk_of_day_43_with_the_old_script() {
        // 10 bench-days would end it at the dusk of 45; day 42's Old script gives 2 (V2 L1576).
        let mut sim = home();
        sim.state_mut().tick = dawn_of(36);
        act_nothing(&mut sim);
        act(
            &mut sim,
            HomeAction::Assign {
                bench: BenchId(1),
                job: JobChoice::MendingNets,
            },
        );
        let done = HomeEvent::ProjectDone {
            project: ProjectId(1),
            job: Job::MendingNets,
        };
        run_quietly_to_tick(&mut sim, dusk_of(42));
        assert!(!act_nothing(&mut sim).contains(&done));
        run_quietly_to_tick(&mut sim, dusk_of(43));
        assert!(act_nothing(&mut sim).contains(&done));
    }
    #[test]
    fn invalid_job_rules_name_the_offending_field() {
        let text = include_str!("../../../data/home/home.ron");
        for (old, new, field) in [
            (
                "discovery: \"PLA-2c\"",
                "discovery: \"PLA-1a\"",
                "research.topics.PLA-1a.discovery",
            ),
            ("bench: 0", "bench: 2", "research.bench"),
            (
                "fixed_bench: 1",
                "fixed_bench: 0",
                "mending_nets.fixed_bench",
            ),
            (
                "tables_bench_days: 8, pays_aether",
                "tables_bench_days: 11, pays_aether",
                "mending_nets.tables_bench_days",
            ),
            (
                "tables_bench_days: 4",
                "tables_bench_days: 6",
                "ready_use.tables_bench_days",
            ),
            (", [MendingNets, ReadyUse]]", "]", "hall_jobs"),
            ("[Research, AskQuestion, ReadyUse]", "[]", "hall_jobs"),
            (
                "[Research, AskQuestion, ReadyUse]",
                "[AskQuestion, ReadyUse]",
                "hall_jobs",
            ),
            ("[MendingNets, ReadyUse]", "[ReadyUse]", "hall_jobs"),
        ] {
            assert!(text.contains(old), "home.ron must contain {old:?}");
            let err = HomeData::parse(&text.replace(old, new)).unwrap_err();
            assert_eq!(err.field, format!("jobs.{field}"));
        }
    }

    fn stop_action(id: u8) -> HomeAction {
        HomeAction::Stop { bench: BenchId(id) }
    }
    #[test]
    fn the_kite_trial_flies_at_the_dawn_of_day_five() {
        let mut sim = home();
        start_day1(&mut sim);
        let mut trials = vec![];
        for tick in 2..2341 {
            sim.step(&[]);
            for event in sim.events() {
                if let HomeEvent::TrialHeld { project } = event {
                    trials.push((tick, *project));
                }
            }
            if tick == 960 {
                assert!(sim.ledger().projects[&ProjectId(2)].trial_fired);
            }
        }
        assert_eq!(trials, [(960, ProjectId(2))]);
    }
    #[test]
    fn a_stopped_job_keeps_its_days_and_resumes_free() {
        let mut sim = home();
        start_day1(&mut sim);
        run_to_tick(&mut sim, 600);
        assert_eq!(
            act(&mut sim, stop_action(0)),
            [HomeEvent::BenchFree { bench: BenchId(0) }]
        );
        let id = ProjectId(2);
        let p = &sim.ledger().projects[&id];
        assert_eq!((p.bench, p.done), (None, 2));
        run_to_tick(&mut sim, 721);
        assert_eq!(sim.ledger().projects[&id].done, 2);
        let before = sim.ledger().aether;
        assert!(act(&mut sim, research(0)).is_empty());
        assert_eq!(sim.ledger().aether, before);
        let p = &sim.ledger().projects[&id];
        assert_eq!((p.bench, p.done), (Some(BenchId(0)), 2));
        run_to_tick(&mut sim, dusk_of(11));
        assert!(act_nothing(&mut sim).contains(&HomeEvent::ProjectDone {
            project: id,
            job: Job::Research {
                discovery: "PLA-2c".into()
            }
        }));
    }
    #[test]
    fn a_stop_before_dusk_loses_that_days_credit() {
        let mut sim = home();
        start_day1(&mut sim);
        run_to_tick(&mut sim, 179);
        act(&mut sim, stop_action(0));
        act_nothing(&mut sim);
        act(&mut sim, research(0));
        assert_eq!(sim.ledger().projects[&ProjectId(2)].done, 0);
    }
    #[test]
    fn bench_2_cannot_be_stopped_while_its_nets_are_fixed() {
        let mut sim = idle();
        run_to_tick(&mut sim, 600);
        assert_eq!(
            refusal(&act(&mut sim, stop_action(1))),
            Some(HomeRefusal::NotOffered)
        );
        run_to_tick(&mut sim, dawn_of(16) + 1);
        assert_eq!(
            act(&mut sim, stop_action(1)),
            [HomeEvent::BenchFree { bench: BenchId(1) }]
        );
    }
    #[test]
    fn stop_on_an_idle_bench_is_refused() {
        assert_eq!(
            refusal(&act(&mut idle(), stop_action(0))),
            Some(HomeRefusal::NotOffered)
        );
    }
    #[test]
    fn ready_a_use_takes_five_bench_days_and_banks_the_use() {
        let mut sim = idle();
        let data = sim.data().clone();
        let job = Job::ReadyUse {
            use_id: "PLA-2c.Planet".into(),
        };
        let project = start(sim.state_mut(), &data, &mut vec![], BenchId(0), job.clone());
        run_to_tick(&mut sim, dusk_of(5));
        let events = act_nothing(&mut sim);
        assert!(events.contains(&HomeEvent::ProjectDone { project, job }));
        assert!(events.contains(&HomeEvent::BenchFree { bench: BenchId(0) }));
        assert_eq!(
            sim.ledger().readied,
            std::collections::BTreeSet::from(["PLA-2c.Planet".to_string()])
        );
        assert_eq!(sim.ledger().aether, aether(475));
    }

    fn project_on(ledger: &Ledger, bench: BenchId) -> &Project {
        let id = ledger.benches[usize::from(bench.0)]
            .project
            .expect("a Bench with a project");
        &ledger.projects[&id]
    }
    #[test]
    fn a_job_started_under_season_tables_takes_the_shorter_length_and_a_running_one_keeps_its_own()
    {
        // V2 L1546, H20
        let d = HomeData::builtin().unwrap();
        let mut sim = home();
        to_gate(&mut sim, Area::Science);
        let mut s = state_of(&sim);
        s.ledger.day = 16; // Bench 1 is offered jobs again from day 16 (H6)
        s.ledger.built.push(BuiltUse {
            use_id: "PLA-2c.Science".into(),
            from: BuildFrom::Say,
            day: 16,
        });
        // Bench 2 holds the nets round started at the dusk of day 10 with needed 10
        let mut ev = vec![];
        let question = JobChoice::AskQuestion {
            tag: "weather".into(),
        };
        assign(&mut s, &d, &mut ev, BenchId(0), question).unwrap();
        assert_eq!(project_on(&s.ledger, BenchId(0)).needed, 8);
        assert_eq!(project_on(&s.ledger, BenchId(1)).needed, 10);
    }

    fn ready(use_id: &str) -> JobChoice {
        JobChoice::ReadyUse {
            use_id: use_id.into(),
        }
    }
    fn assign_ready(bench: u8, use_id: &str) -> HomeAction {
        HomeAction::Assign {
            bench: BenchId(bench),
            job: ready(use_id),
        }
    }
    #[test]
    fn each_hall_offers_only_its_own_jobs() {
        // Owner decision 2026-12-15 (R-HALL): both halls ready a use.
        let data = HomeData::builtin().unwrap();
        let mut sim = home_with(data, home().setup().clone(), Some(test_pack()));
        to_covenant(&mut sim, Area::People, carried(Faction::Tidewardens));
        act(&mut sim, stop_action(1)); // Bench 2's nets round is kept from day 15 (H6)
        let question = |tag: &str| JobChoice::AskQuestion { tag: tag.into() };
        assert_eq!(
            sim.offers(BenchId(0)),
            [
                research_choice("PLA-2d"),
                ready("PLA-2c.Planet"),
                ready("PLA-2c.Science"),
                question("weather"),
                question("climate"),
                question("giant-planets")
            ]
        );
        assert_eq!(
            sim.offers(BenchId(1)),
            [
                JobChoice::MendingNets,
                ready("PLA-2c.Planet"),
                ready("PLA-2c.Science")
            ]
        );
    }
    /// The ids of the `ReadyUse` offers, in order.
    fn ready_ids(offers: &[JobChoice]) -> Vec<&str> {
        offers
            .iter()
            .filter_map(|choice| match choice {
                JobChoice::ReadyUse { use_id } => Some(use_id.as_str()),
                _ => None,
            })
            .collect()
    }
    #[test]
    fn ready_a_use_is_not_offered_before_day_16() {
        let mut sim = home();
        start_day1(&mut sim);
        run_to_dawn(&mut sim, 12);
        assert!(
            !sim.offers(BenchId(1))
                .iter()
                .any(|c| matches!(c, JobChoice::ReadyUse { .. }))
        );
    }
    #[test]
    fn ready_a_use_waits_for_the_from_day_in_data() {
        // F12: the day is `jobs.ready_use.from_day`, never a literal.
        let mut data = HomeData::builtin().unwrap();
        data.jobs.ready_use.from_day = 17;
        let mut sim = home_with(data, home().setup().clone(), None);
        to_covenant(&mut sim, Area::People, carried(Faction::Tidewardens));
        assert!(ready_ids(&sim.offers(BenchId(0))).is_empty());
        run_to_tick(&mut sim, dawn_of(17) + 1);
        assert_eq!(
            ready_ids(&sim.offers(BenchId(0))),
            ["PLA-2c.Planet", "PLA-2c.Science"]
        );
    }
    #[test]
    fn from_day_16_each_idle_bench_is_offered_the_two_locked_uses() {
        let mut sim = home();
        to_covenant(&mut sim, Area::People, carried(Faction::Tidewardens));
        act(&mut sim, stop_action(1)); // Bench 2's nets round is kept from day 15 (H6)
        for b in [BenchId(0), BenchId(1)] {
            assert_eq!(
                ready_ids(&sim.offers(b)),
                ["PLA-2c.Planet", "PLA-2c.Science"]
            );
        }
    }
    #[test]
    fn an_ironcrown_say_offers_the_two_uses_it_did_not_build() {
        let mut sim = home();
        to_covenant(&mut sim, Area::People, carried(Faction::Ironcrown)); // Ironcrown names Science
        assert_eq!(
            ready_ids(&sim.offers(BenchId(0))),
            ["PLA-2c.People", "PLA-2c.Planet"]
        );
    }
    #[test]
    fn one_bench_per_use() {
        let mut sim = home();
        to_covenant(&mut sim, Area::People, carried(Faction::Tidewardens));
        act(&mut sim, assign_ready(0, "PLA-2c.Planet"));
        act(&mut sim, stop_action(1));
        assert_eq!(ready_ids(&sim.offers(BenchId(1))), ["PLA-2c.Science"]);
        let ev = act(&mut sim, assign_ready(1, "PLA-2c.Planet"));
        assert_eq!(refusal(&ev), Some(HomeRefusal::NotOffered));
    }
    #[test]
    fn ready_a_use_takes_5_bench_days_or_4_under_season_tables() {
        // People Say: Bench 1 assigned Fallow Trim on day 16: needed 5; not readied after the dusk
        //   step of day 19, readied by the dusk step of day 20 (tick 4,740), then no longer offered.
        // Science Say: the same assign has needed 4 (Season Tables) and is readied at the dusk of
        //   day 19 (tick 4,500).
        let mut sim = home();
        to_covenant(&mut sim, Area::People, carried(Faction::Tidewardens));
        act(&mut sim, assign_ready(0, "PLA-2c.Planet"));
        assert_eq!(project_on(sim.ledger(), BenchId(0)).needed, 5);
        run_quietly_to_tick(&mut sim, dusk_of(20));
        assert!(!sim.ledger().readied.contains("PLA-2c.Planet"));
        run_to_tick(&mut sim, dusk_of(20) + 1);
        assert!(sim.ledger().readied.contains("PLA-2c.Planet"));
        assert!(!ready_ids(&sim.offers(BenchId(0))).contains(&"PLA-2c.Planet"));
        let mut sci = home();
        to_covenant(&mut sci, Area::Science, carried(Faction::Tidewardens));
        act(&mut sci, assign_ready(0, "PLA-2c.Planet"));
        assert_eq!(project_on(sci.ledger(), BenchId(0)).needed, 4);
        run_quietly_to_tick(&mut sci, dusk_of(19) + 1);
        assert!(sci.ledger().readied.contains("PLA-2c.Planet"));
    }
    #[test]
    fn a_paused_ready_project_is_resumed_not_restarted() {
        // HA 3.6, last rule; R31
        let mut sim = home();
        to_covenant(&mut sim, Area::People, carried(Faction::Tidewardens));
        act(&mut sim, assign_ready(0, "PLA-2c.Planet"));
        let id = sim.ledger().benches[0].project.unwrap();
        run_to_tick(&mut sim, dusk_of(17) + 1);
        act(&mut sim, stop_action(0));
        assert_eq!(
            ready_ids(&sim.offers(BenchId(0))),
            ["PLA-2c.Planet", "PLA-2c.Science"]
        );
        act(&mut sim, assign_ready(0, "PLA-2c.Planet"));
        let p = project_on(sim.ledger(), BenchId(0));
        assert_eq!((p.id, p.done), (id, 2));
    }
    #[test]
    fn a_use_may_be_readied_after_lamp_out() {
        // H7: until it is built, also after lamp-out.
        let mut sim = home();
        to_covenant(&mut sim, Area::People, carried(Faction::Tidewardens));
        sim.state_mut().ledger.covenant.as_mut().unwrap().out = true;
        assert_eq!(
            ready_ids(&sim.offers(BenchId(0))),
            ["PLA-2c.Planet", "PLA-2c.Science"]
        );
    }
}
