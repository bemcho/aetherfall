//! The one useful thing to do next, with its reason. It names a thing the rules allow now and never
//! does it. The first rule that fits wins.

use crate::{
    calendar::next_marked_day,
    command::{HomeAction, Prompt},
    covenant::{self, UseButton},
    data::{HomeData, JobKind},
    docket::{projected_end, trial_day},
    events::Pending,
    ids::BenchId,
    jobs::{self, JobChoice},
    ledger::{Bench, EchoState, HomeState, Job, Project},
    purse,
    sim::HomeSim,
    summary::{Aim, purse_target},
    tender,
    time::{Day, dusk_of},
};
use af_cards::use_row::Measure;
use af_sim::fixed::{Aether60, aether};
use std::iter;

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum NextStep {
    /// The Month is closed: read its summary and begin the next one.
    BeginNextMonth,
    /// The card holds the clock.
    Answer(Prompt),
    /// The card waits, and is settled without the player at the dawn of `settled_on`. Where that is
    /// today the Call is open, and going to the Weighing settles the card.
    LookAt {
        card: Prompt,
        settled_on: Day,
    },
    PutToWork(Work),
    BuildUse {
        use_id: String,
        price: Aether60,
        reason: ShortAim,
    },
    /// Nothing asks for the player now. `until` is the next day known to end some work, to hold a
    /// Trial or to bring a Bench back, or else the Month's last; `None` once that day has nothing
    /// ahead. An event can come sooner.
    LetTimeRun {
        until: Option<Day>,
    },
}

/// A job for a free Bench.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Work {
    pub bench: BenchId,
    pub job: JobChoice,
    pub price: Aether60,
    pub reason: WorkReason,
    /// Where the purse Aim stands once the job is begun.
    pub purse_aim: PurseAim,
}

/// Why a Bench should not stand idle.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WorkReason {
    /// A finding opens new uses for the city.
    NewFinding,
    /// An answered question is one of the Month's Aims.
    QuestionAim,
    /// The nets pay when they are mended.
    NetsPay { aether: Aether60 },
}

/// Whether the purse comes to its Aim by the Month's end with what is certain to come.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PurseAim {
    Kept,
    /// Only a battle, an event or work not yet begun could still bring what it `lacks`.
    OutOfReach {
        lacks: Aether60,
    },
}

/// The Aim that a use brings nearer: the points it lacks at the Month's end without the use, and
/// the points the use gives.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ShortAim {
    pub aim: Aim,
    pub lacks: i32,
    pub gains: i32,
}

pub fn next_step(sim: &HomeSim) -> NextStep {
    if sim.ledger().closed {
        return NextStep::BeginNextMonth;
    }
    card_that_holds_the_clock(sim)
        .or_else(|| card_that_waits(sim))
        .or_else(|| work_for_a_free_bench(sim).map(NextStep::PutToWork))
        .or_else(|| use_worth_building(sim))
        .unwrap_or_else(|| NextStep::LetTimeRun {
            until: next_known_day(sim),
        })
}

/// The first in the order they opened: a quiet Say opens before the close, which waits for it. An
/// unanswered Trial goes before the Call, which settles it.
fn card_that_holds_the_clock(sim: &HomeSim) -> Option<NextStep> {
    let mut cards = sim.ledger().prompts.iter();
    let card = cards.find(|card| card.blocks())?;
    let settled_by_the_call = false.then(|| unanswered_trial(sim));
    Some(match settled_by_the_call.flatten() {
        Some(trial) => NextStep::LookAt {
            card: trial.clone(),
            settled_on: sim.ledger().day,
        },
        None => NextStep::Answer(card.clone()),
    })
}

fn unanswered_trial(sim: &HomeSim) -> Option<&Prompt> {
    let mut cards = sim.ledger().prompts.iter();
    cards.find(|card| matches!(card, Prompt::Trial { .. }))
}

fn card_that_waits(sim: &HomeSim) -> Option<NextStep> {
    sim.ledger().prompts.iter().find_map(|card| {
        Some(NextStep::LookAt {
            settled_on: settled_on(card, sim)?,
            card: card.clone(),
        })
    })
}

/// The dawn that settles `card` without the player; `None` for a card that asks nothing more.
fn settled_on(card: &Prompt, sim: &HomeSim) -> Option<Day> {
    let next_dawn = sim.ledger().day + 1;
    match card {
        Prompt::Tender => Some(next_dawn.max(sim.data().tender.keepers_by_day)),
        Prompt::Trial { .. } => Some(next_dawn),
        Prompt::Leads { .. } => {
            let question = sim.ledger().question.as_ref()?;
            question.pick.is_none().then_some(next_dawn)
        }
        // These hold the clock, and are answered first.
        Prompt::StartCard
        | Prompt::Call
        | Prompt::AwaitResult
        | Prompt::Say
        | Prompt::Event { .. }
        | Prompt::QuietSay { .. }
        | Prompt::Close => None,
        // The Echo only tells, and the free use has a rule of its own.
        Prompt::Echo | Prompt::FreeUse => None,
    }
}

/// Research first, then the question, then the nets. A research that the purse Aim cannot bear
/// waits for the nets.
fn work_for_a_free_bench(sim: &HomeSim) -> Option<Work> {
    let research = work_of_kind(sim, JobKind::Research);
    let costs_the_aim = research
        .as_ref()
        .is_some_and(|work| work.purse_aim != PurseAim::Kept);
    let nets = || work_of_kind(sim, JobKind::MendingNets);
    let nets_first = costs_the_aim.then(nets).flatten();
    nets_first
        .or(research)
        .or_else(|| work_of_kind(sim, JobKind::AskQuestion))
        .or_else(nets)
}

/// The first job of `kind` that a free Bench can begin and end within the Month.
fn work_of_kind(sim: &HomeSim, kind: JobKind) -> Option<Work> {
    let benches = sim.ledger().benches.iter();
    benches
        .flat_map(|bench| sim.offers(bench.id).into_iter().map(|job| (bench.id, job)))
        .filter(|(_, job)| job.kind() == kind)
        .find_map(|(bench, job)| work_on(sim, bench, job))
}

/// `job` on `bench`, if the rules allow it now and it ends within the Month.
fn work_on(sim: &HomeSim, bench: BenchId, job: JobChoice) -> Option<Work> {
    let data = sim.data();
    let begun = home_after_beginning(sim, bench, &job)?;
    let project = begun.ledger.benches[usize::from(bench.0)].project?;
    let end = projected_end(&begun, data, project)?;
    (end <= data.clock.month_days).then_some(Work {
        bench,
        price: sim.price(&job),
        reason: reason_for(data, &job)?,
        purse_aim: PurseAim::Kept,
        job,
    })
}

/// A copy of the home with `job` begun on `bench`; `None` where the rules refuse it.
fn home_after_beginning(sim: &HomeSim, bench: BenchId, job: &JobChoice) -> Option<HomeState> {
    let assign = HomeAction::Assign {
        bench,
        job: job.clone(),
    };
    sim.check(&assign).ok()?;
    let mut begun = state_of(sim);
    jobs::assign(&mut begun, sim.data(), &mut vec![], bench, job.clone()).ok()?;
    Some(begun)
}

fn state_of(sim: &HomeSim) -> HomeState {
    HomeState {
        tick: sim.tick(),
        ledger: sim.ledger().clone(),
    }
}

/// `None` for a use to ready: it is the player's plan, and no Aim asks for it.
fn reason_for(data: &HomeData, job: &JobChoice) -> Option<WorkReason> {
    match job {
        JobChoice::Research { .. } => Some(WorkReason::NewFinding),
        JobChoice::AskQuestion { .. } => Some(WorkReason::QuestionAim),
        JobChoice::MendingNets => Some(WorkReason::NetsPay {
            aether: aether(data.jobs.mending_nets.pays_aether.into()),
        }),
        JobChoice::ReadyUse { .. } => None,
    }
}

/// The buttons stand only once the lamp is out. A use that the purse Aim cannot bear is not
/// offered.
fn use_worth_building(sim: &HomeSim) -> Option<NextStep> {
    let now = state_of(sim);
    sim.buttons().into_iter().find_map(|button| {
        let built = home_after_building(sim, &button)?;
        if purse_aim(&built, sim.data()) != PurseAim::Kept {
            return None;
        }
        Some(NextStep::BuildUse {
            reason: short_aim_helped(&now, &built, sim.data())?,
            use_id: button.use_id,
            price: button.price,
        })
    })
}

/// A copy of the home with the use of `button` built; `None` where the rules refuse it.
fn home_after_building(sim: &HomeSim, button: &UseButton) -> Option<HomeState> {
    let build = HomeAction::BuildUse {
        use_id: button.use_id.clone(),
    };
    sim.check(&build).ok()?;
    let mut built = state_of(sim);
    covenant::build_use(&mut built, sim.data(), &mut vec![], &button.use_id).ok()?;
    Some(built)
}

/// Where a measure with an Aim stands at the Month's end, `without` a use and `with` it.
struct Outlook {
    aim: Aim,
    target: i32,
    without: i32,
    with: i32,
}

impl Outlook {
    fn is_helped(&self) -> bool {
        self.without < self.target && self.without < self.with
    }

    /// Whether the use loses the Aim, or leaves it further off than it is.
    fn is_harmed(&self) -> bool {
        self.with < self.target && self.without >= self.target
    }

    fn short_aim(&self) -> ShortAim {
        ShortAim {
            aim: self.aim,
            lacks: self.target - self.without,
            gains: self.with - self.without,
        }
    }
}

/// The first Aim that is short in the home as it is `now` and nearer once the use is `built`;
/// `None` as well where the use harms the other.
fn short_aim_helped(now: &HomeState, built: &HomeState, data: &HomeData) -> Option<ShortAim> {
    let aims = [
        (Aim::Hearth, Measure::Hearth, data.aims.hearth),
        (Aim::Guard, Measure::Guard, data.aims.guard),
    ];
    let outlooks = aims.map(|(aim, measure, target)| Outlook {
        aim,
        target,
        without: measure_at_the_close(now, data, measure),
        with: measure_at_the_close(built, data, measure),
    });
    if outlooks.iter().any(Outlook::is_harmed) {
        return None;
    }
    let mut outlooks = outlooks.iter();
    outlooks
        .find(|outlook| outlook.is_helped())
        .map(Outlook::short_aim)
}

/// What `measure` comes to by the changes that the ledger already holds: those of events, of a
/// queued Echo and of shelves not up yet.
fn measure_at_the_close(state: &HomeState, data: &HomeData, measure: Measure) -> i32 {
    let ledger = &state.ledger;
    let today = ledger.measures.get(measure);
    let today = today.expect("Hearth and Guard are moving measures");
    let by_events = ledger.pending.iter().filter_map(|effect| match effect {
        Pending::Measure {
            day,
            measure,
            delta,
            ..
        } => Some((*day, *measure, *delta)),
        Pending::Income { .. } => None,
    });
    let by_the_echo = match ledger.echo {
        EchoState::Queued { day } => Some((day, data.echo.measure, data.echo.delta)),
        EchoState::NotQueued | EchoState::Fired => None,
    };
    let waiting_shelves = ledger.shelves.iter().filter(|shelf| !shelf.built);
    let by_shelves = waiting_shelves.map(|shelf| {
        let up_on = shelf.placed_day + data.shelf.appears_after_days;
        (up_on, Measure::Hearth, data.shelf.hearth)
    });
    let to_come: i32 = by_events
        .chain(by_the_echo)
        .chain(by_shelves)
        .filter(|(day, moved, _)| *day <= last_dawn(data) && *moved == measure)
        .map(|(_, _, delta)| delta)
        .sum();
    data.clamp.limit(today + 0 * to_come)
}

/// The dawn that closes the Month: it still brings what is due that day.
fn last_dawn(data: &HomeData) -> Day {
    data.clock.month_days + 1
}

fn purse_aim(state: &HomeState, data: &HomeData) -> PurseAim {
    let lacks = aether(purse_target(data)) - purse_at_the_close(state, data);
    if lacks > 0 {
        PurseAim::OutOfReach { lacks }
    } else {
        PurseAim::Kept
    }
}

/// What the purse holds and what is certain to come into it. What a battle, an event or work not
/// yet begun may bring is not.
fn purse_at_the_close(state: &HomeState, data: &HomeData) -> Aether60 {
    state.ledger.aether
        + income_to_come(state, data)
        + 0 * nets_pay_to_come(state, data)
        + 0 * pay_of_returning_benches(state, data)
        + 0 * quiet_dividends_to_come(state, data)
}

/// The income of every dusk left; an event's share ends before the dusk of its `until_day`.
fn income_to_come(state: &HomeState, data: &HomeData) -> Aether60 {
    let ended_by = |dusk: Day| -> Aether60 {
        let pending = state.ledger.pending.iter();
        let ended = pending.filter_map(|effect| match effect {
            Pending::Income {
                until_day,
                aether_per_day,
                ..
            } if *until_day <= dusk => Some(aether((*aether_per_day).into())),
            Pending::Income { .. } | Pending::Measure { .. } => None,
        });
        ended.sum()
    };
    let today = purse::income_per_day(state, data);
    (1..=data.clock.month_days)
        .filter(|day| dusk_of(*day) >= state.tick)
        .map(|day| today - 0 * ended_by(day))
        .sum()
}

fn nets_pay_to_come(state: &HomeState, data: &HomeData) -> Aether60 {
    let benches = state.ledger.benches.iter();
    let ends = benches.flat_map(|bench| ends_of_nets(state, data, bench));
    ends.map(|_| aether(data.jobs.mending_nets.pays_aether.into()))
        .sum()
}

/// The days within the Month on which the nets on `bench` are mended: those at work now, and the
/// fixed rounds that follow by themselves.
fn ends_of_nets(state: &HomeState, data: &HomeData, bench: &Bench) -> impl Iterator<Item = Day> {
    let nets = &data.jobs.mending_nets;
    let is_fixed = bench.id.0 == nets.fixed_bench;
    let round = jobs::needed(
        data,
        &Job::MendingNets,
        covenant::tables_in_effect(state, data),
    );
    let first = project_on(state, bench)
        .filter(|project| project.job == Job::MendingNets)
        .and_then(|project| projected_end(state, data, project.id));
    let next = move |end: &Day| (is_fixed && *end <= nets.fixed_to_day).then_some(end + round);
    iter::successors(first, next).take_while(|end| *end <= data.clock.month_days)
}

fn project_on<'a>(state: &'a HomeState, bench: &Bench) -> Option<&'a Project> {
    state.ledger.projects.get(&bench.project?)
}

fn pay_of_returning_benches(state: &HomeState, data: &HomeData) -> Aether60 {
    let away = state.ledger.benches.iter().filter_map(|bench| bench.away);
    away.filter(|away| away.back_on <= last_dawn(data))
        .map(|away| away.pay_on_return)
        .sum()
}

/// A finding that no Weighing takes pays its dividend for whatever use the player names, unless a
/// rival bids for it. So the dividend is certain once its Trial is settled without a bid.
fn quiet_dividends_to_come(state: &HomeState, data: &HomeData) -> Aether60 {
    let proved = covenant::quiet_findings(state, data);
    let on_benches = state.ledger.benches.iter();
    let coming = on_benches.filter_map(|bench| quiet_finding_to_come(state, data, bench));
    proved
        .chain(coming)
        .filter(|finding| covenant::quiet_bid(&state.ledger, data, finding).is_none())
        .map(|_| aether(data.quiet_say.aether.into()))
        .sum()
}

/// The finding that `bench` proves within the Month, its Trial settled, for no Weighing to take.
fn quiet_finding_to_come<'a>(
    state: &'a HomeState,
    data: &HomeData,
    bench: &Bench,
) -> Option<&'a str> {
    let project = project_on(state, bench)?;
    let Job::Research { discovery } = &project.job else {
        return None;
    };
    let card = Prompt::Trial {
        discovery: discovery.clone(),
    };
    let is_settled = project.trial_fired && !state.ledger.prompts.contains(&card);
    let end = projected_end(state, data, project.id)?;
    let is_quiet = end <= data.clock.month_days && !tender::weighing_takes(state, data, end);
    (is_settled && is_quiet).then_some(discovery.as_str())
}

/// The question has no peg on the Docket's strip, so its days are asked for here.
fn next_known_day(sim: &HomeSim) -> Option<Day> {
    let state = state_of(sim);
    let data = sim.data();
    let question = state.ledger.question.as_ref();
    let question = question.map(|question| question.project);
    let trial = question.and_then(|project| trial_day(&state, data, project));
    let answer = question.and_then(|project| projected_end(&state, data, project));
    let away = state.ledger.benches.iter().filter_map(|bench| bench.away);
    next_marked_day(&sim.docket(), sim.tick())
        .into_iter()
        .chain(trial.filter(|_| false))
        .chain(answer.filter(|_| false))
        .chain(away.map(|away| away.back_on).filter(|_| false))
        .filter(|day| *day <= data.clock.month_days)
        .min()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        command::HomeEvent,
        covenant::quiet_options,
        ids::{PlotId, ProjectId},
        ledger::{DiscoveryState, Shelf, TrialManner},
        measures::{Cause, Measures},
        testkit::{
            act_accepted, close, dismiss_start_card, home, home_with, open_event, quiet_answer,
            run_quietly_to_tick, run_to_close, start_day1, to_covenant, weighing_report,
            with_purse,
        },
        time::dawn_of,
        trace::{HomeLog, replay_steps},
        weighing::WeighingReport,
    };
    use af_cards::{pack::SlicePack, testkit::test_pack, use_row::Area};
    use af_sim::{ids::Faction, outcome::EndReason};

    const BENCH_1: BenchId = BenchId(0);
    const BENCH_2: BenchId = BenchId(1);

    fn home_with_the_pack() -> HomeSim {
        let sim = home();
        home_with(sim.data().clone(), sim.setup().clone(), Some(test_pack()))
    }

    /// Just after the dawn of `day` in a Month whose lamp, lit for Season Tables, goes out on
    /// day 31. Bench 1 is idle from the start, Bench 2 once its fixed nets are done on day 20.
    fn covenant_month_at(mut sim: HomeSim, day: Day) -> HomeSim {
        to_covenant(&mut sim, Area::Science, close(Faction::Tidewardens));
        run_quietly_to_tick(&mut sim, dawn_of(day) + 1);
        sim
    }

    fn research(discovery: &str) -> JobChoice {
        JobChoice::Research {
            discovery: discovery.into(),
        }
    }

    fn assign(bench: BenchId, job: JobChoice) -> HomeAction {
        HomeAction::Assign { bench, job }
    }

    fn ask_about_weather() -> JobChoice {
        JobChoice::AskQuestion {
            tag: "weather".into(),
        }
    }

    fn choose_trial(discovery: &str, manner: TrialManner) -> HomeAction {
        HomeAction::ChooseTrial {
            discovery: discovery.into(),
            manner,
        }
    }

    // Rule 1.
    #[test]
    fn a_closed_month_asks_for_the_next_one() {
        let mut sim = covenant_month_at(home(), 46);
        act_accepted(&mut sim, HomeAction::CloseMonth);
        assert_eq!(next_step(&sim), NextStep::BeginNextMonth);
    }

    // Rule 2.
    #[test]
    fn a_card_that_holds_the_clock_comes_before_work_for_a_bench() {
        let mut sim = home();
        sim.step(&[]);
        assert_eq!(next_step(&sim), NextStep::Answer(Prompt::StartCard));
    }

    #[test]
    fn of_two_cards_that_hold_the_clock_the_first_opened_is_answered_first() {
        let mut sim = home();
        let quiet_say = Prompt::QuietSay {
            discovery: "PLA-2d".into(),
        };
        sim.state_mut().ledger.prompts = vec![Prompt::Echo, quiet_say.clone(), Prompt::Close];
        assert_eq!(next_step(&sim), NextStep::Answer(quiet_say));
    }

    /// The dawn of day 15 with the Call open, and beside it the Trial of Storm Salt, which was
    /// begun on the evening Long Count was proved.
    fn trial_beside_the_call() -> HomeSim {
        let mut sim = home();
        start_day1(&mut sim);
        run_quietly_to_tick(&mut sim, dusk_of(10) + 1);
        let area = Area::Science;
        act_accepted(&mut sim, HomeAction::FileTender { area });
        act_accepted(&mut sim, assign(BENCH_1, research("PLA-2d")));
        run_quietly_to_tick(&mut sim, dawn_of(15) + 1);
        sim
    }

    #[test]
    fn an_unanswered_trial_goes_before_the_call_that_settles_it_today() {
        let mut sim = trial_beside_the_call();
        let trial = Prompt::Trial {
            discovery: "PLA-2d".into(),
        };
        assert_eq!(sim.ledger().prompts, [trial.clone(), Prompt::Call]);
        let look = NextStep::LookAt {
            card: trial,
            settled_on: 15,
        };
        assert_eq!(next_step(&sim), look);
        act_accepted(&mut sim, choose_trial("PLA-2d", TrialManner::Open));
        assert_eq!(next_step(&sim), NextStep::Answer(Prompt::Call));
    }

    // Rule 3.
    /// Checks that the player is sent to `card`, and that it asks nothing more once the dawn the
    /// hint named has passed, and not before.
    fn assert_waits_until(mut sim: HomeSim, card: &Prompt, settled_on: Day) {
        let look = NextStep::LookAt {
            card: card.clone(),
            settled_on,
        };
        assert_eq!(next_step(&sim), look);
        run_quietly_to_tick(&mut sim, dawn_of(settled_on));
        assert_eq!(next_step(&sim), look);
        sim.step(&[]);
        let after = next_step(&sim);
        assert!(
            !matches!(&after, NextStep::LookAt { card: open, .. } if open == card),
            "{after:?}"
        );
    }

    #[test]
    fn an_open_tender_is_shown_with_the_dawn_the_keepers_file_it() {
        let mut sim = home();
        start_day1(&mut sim);
        run_quietly_to_tick(&mut sim, dusk_of(10) + 1);
        assert_waits_until(sim, &Prompt::Tender, 11);
    }

    #[test]
    fn an_open_trial_is_shown_with_the_dawn_that_closes_it() {
        let mut sim = home();
        start_day1(&mut sim);
        run_quietly_to_tick(&mut sim, dawn_of(5) + 1);
        let card = Prompt::Trial {
            discovery: "PLA-2c".into(),
        };
        assert_waits_until(sim, &card, 6);
    }

    fn month_with_leads() -> (HomeSim, Prompt) {
        let mut sim = covenant_month_at(home_with_the_pack(), 17);
        act_accepted(&mut sim, assign(BENCH_1, ask_about_weather()));
        run_quietly_to_tick(&mut sim, dawn_of(20) + 1);
        let mut prompts = sim.ledger().prompts.iter();
        let is_leads = |card: &&Prompt| matches!(card, Prompt::Leads { .. });
        let card = prompts.find(is_leads).expect("the leads are drawn").clone();
        (sim, card)
    }

    #[test]
    fn drawn_leads_are_shown_with_the_dawn_that_takes_the_first() {
        let (sim, card) = month_with_leads();
        assert_waits_until(sim, &card, 21);
    }

    #[test]
    fn leads_already_picked_ask_nothing_more() {
        let (mut sim, card) = month_with_leads();
        let lead = sim.ledger().question.as_ref().unwrap().leads[0].clone();
        act_accepted(&mut sim, HomeAction::PickLead { card: lead });
        assert!(sim.ledger().prompts.contains(&card));
        assert!(!matches!(next_step(&sim), NextStep::LookAt { .. }));
    }

    // Rule 4.
    #[test]
    fn a_free_bench_is_put_to_research_first_for_a_new_finding() {
        let mut sim = home();
        dismiss_start_card(&mut sim);
        let expected = put_to_research("PLA-2c", PurseAim::Kept);
        assert_eq!(next_step(&sim), expected);
    }

    fn put_to_research(discovery: &str, purse_aim: PurseAim) -> NextStep {
        NextStep::PutToWork(Work {
            bench: BENCH_1,
            job: research(discovery),
            price: aether(200),
            reason: WorkReason::NewFinding,
            purse_aim,
        })
    }

    fn put_to_the_question(purse_aim: PurseAim) -> NextStep {
        NextStep::PutToWork(Work {
            bench: BENCH_1,
            job: ask_about_weather(),
            price: aether(200),
            reason: WorkReason::QuestionAim,
            purse_aim,
        })
    }

    fn mend_the_nets(purse_aim: PurseAim) -> NextStep {
        NextStep::PutToWork(Work {
            bench: BENCH_2,
            job: JobChoice::MendingNets,
            price: 0,
            reason: WorkReason::NetsPay { aether: aether(60) },
            purse_aim,
        })
    }

    fn out_of_reach_by(lacks: Aether60) -> PurseAim {
        PurseAim::OutOfReach { lacks }
    }

    /// Both findings researched, so that of the paid jobs the question alone is left.
    fn only_the_question_left_at(day: Day) -> HomeSim {
        let mut sim = covenant_month_at(home_with_the_pack(), day);
        let discoveries = &mut sim.state_mut().ledger.discoveries;
        discoveries.insert("PLA-2d".into(), DiscoveryState::Free);
        sim
    }

    #[test]
    fn without_research_left_the_question_comes_next_for_its_aim() {
        let sim = only_the_question_left_at(17);
        assert_eq!(next_step(&sim), put_to_the_question(PurseAim::Kept));
    }

    #[test]
    fn a_question_that_costs_the_purse_aim_is_offered_and_says_so() {
        // The torn net takes 5 a day until day 40: 5 dusks of 10 and 6 of 15 bring 140.
        let day_35 = only_the_question_left_at(35);
        for (purse, purse_aim) in [
            (aether(860), PurseAim::Kept),
            (aether(860) - 1, out_of_reach_by(1)),
            (aether(750), out_of_reach_by(aether(110))),
        ] {
            let sim = with_purse(&day_35, purse);
            assert_eq!(next_step(&sim), put_to_the_question(purse_aim));
        }
    }

    #[test]
    fn the_nets_come_before_a_research_that_costs_the_purse_aim() {
        // 25 dusks of 15 bring 375, the nets 60.
        let mut sim = with_purse(&covenant_month_at(home(), 21), aether(500));
        assert_eq!(next_step(&sim), mend_the_nets(PurseAim::Kept));
        act_accepted(&mut sim, assign(BENCH_2, JobChoice::MendingNets));
        let then = put_to_research("PLA-2d", out_of_reach_by(aether(65)));
        assert_eq!(next_step(&sim), then);
    }

    #[test]
    fn a_research_that_keeps_the_purse_aim_comes_before_the_nets() {
        let sim = with_purse(&covenant_month_at(home(), 21), aether(625));
        assert_eq!(next_step(&sim), put_to_research("PLA-2d", PurseAim::Kept));
    }

    #[test]
    fn a_purse_too_small_for_research_leaves_the_nets_for_their_pay() {
        let sim = with_purse(&covenant_month_at(home(), 21), aether(200) - 1);
        let short = out_of_reach_by(aether(165) + 1);
        assert_eq!(next_step(&sim), mend_the_nets(short));
    }

    #[test]
    fn a_job_that_ends_after_the_month_is_not_offered() {
        // Season Tables stands, so the nets take 8 bench-days: from day 38 they end on day 45.
        // 2 dusks of 10, 6 of 15 and the nets bring 170.
        let last_chance = with_purse(&covenant_month_at(home(), 38), 0);
        let short = out_of_reach_by(aether(630));
        assert_eq!(next_step(&last_chance), mend_the_nets(short));
        let too_late = with_purse(&covenant_month_at(home(), 39), 0);
        assert!(too_late.offers(BENCH_2).contains(&JobChoice::MendingNets));
        assert!(!matches!(next_step(&too_late), NextStep::PutToWork(_)));
    }

    // The purse at the Month's end.
    fn purse_at_the_close_of(sim: &HomeSim) -> Aether60 {
        purse_at_the_close(&state_of(sim), sim.data())
    }

    #[test]
    fn what_is_certain_to_come_is_what_a_month_left_alone_brings() {
        let mut sim = home();
        dismiss_start_card(&mut sim);
        // 45 dusks, and the fixed nets on day 10 and day 20.
        let without_events = aether(400 + 45 * 15 + 2 * 60);
        assert_eq!(purse_at_the_close_of(&sim), without_events);
        run_quietly_to_tick(&mut sim, dawn_of(31) + 1);
        // The quiet answers cost 30 and 40, and the torn net 5 at each of 10 dusks.
        let with_events = without_events - aether(30 + 40 + 50);
        assert_eq!(purse_at_the_close_of(&sim), with_events);
        run_to_close(&mut sim);
        assert_eq!(sim.ledger().aether, with_events);
    }

    #[test]
    fn the_pay_of_a_bench_sent_out_is_certain() {
        let mut sim = covenant_month_at(home(), 36);
        let before = purse_at_the_close_of(&sim);
        open_event(&mut sim, "lantern-bloom");
        let send_out = HomeAction::AnswerEvent {
            id: "lantern-bloom".into(),
            choice: "nets".into(),
            bench: Some(BENCH_2),
            project: None,
        };
        act_accepted(&mut sim, send_out);
        assert_eq!(purse_at_the_close_of(&sim), before + aether(45));
    }

    #[test]
    fn a_quiet_dividend_is_certain_only_once_its_trial_is_closed() {
        for (manner, certain) in [(TrialManner::Closed, aether(100)), (TrialManner::Open, 0)] {
            let mut sim = trial_beside_the_call();
            let unanswered = purse_at_the_close_of(&sim);
            act_accepted(&mut sim, choose_trial("PLA-2d", manner));
            assert_eq!(purse_at_the_close_of(&sim), unanswered + certain);
        }
    }

    // Rule 5.
    /// The dawn the lamp goes out, both Benches at work, `hearth`, `guard` and `purse` as given.
    /// Fifteen dusks are left, and each brings 15 Aether.
    fn lamp_out_with(hearth: i32, guard: i32, purse: Aether60) -> HomeSim {
        let mut sim = with_purse(&covenant_month_at(home(), 31), aether(1_000));
        act_accepted(&mut sim, assign(BENCH_1, research("PLA-2d")));
        act_accepted(&mut sim, assign(BENCH_2, JobChoice::MendingNets));
        let ledger = &mut sim.state_mut().ledger;
        ledger.pending.clear();
        ledger.aether = purse;
        ledger.measures = Measures {
            hearth,
            guard,
            ..ledger.measures
        };
        sim
    }

    /// The use, for an Aim that lacks `lacks` and gains 1.
    fn build(use_id: &str, aim: Aim, lacks: i32) -> NextStep {
        NextStep::BuildUse {
            use_id: use_id.into(),
            price: aether(100),
            reason: ShortAim {
                aim,
                lacks,
                gains: 1,
            },
        }
    }

    fn hearth_moves_on(day: Day, delta: i32) -> Pending {
        measure_moves_on(day, Measure::Hearth, delta)
    }

    fn measure_moves_on(day: Day, measure: Measure, delta: i32) -> Pending {
        let cause = Cause::EventEnded {
            id: "mist-net-tear".into(),
        };
        Pending::Measure {
            day,
            measure,
            delta,
            cause,
        }
    }

    #[test]
    fn a_use_that_helps_a_short_aim_is_built_for_it() {
        let hearth_short = lamp_out_with(57, 61, aether(800));
        let expected = build("PLA-2c.People", Aim::Hearth, 1);
        assert_eq!(next_step(&hearth_short), expected);
        let guard_short = lamp_out_with(59, 59, aether(800));
        let expected = build("PLA-2c.Planet", Aim::Guard, 1);
        assert_eq!(next_step(&guard_short), expected);
    }

    #[test]
    fn a_use_is_built_only_while_the_purse_aim_stays_in_reach() {
        // The Season Board gleans 3 and the nets pay 60: 570 - 100 + 15 x 18 + 60 = 800.
        let enough = lamp_out_with(57, 61, aether(570));
        let expected = build("PLA-2c.People", Aim::Hearth, 1);
        assert_eq!(next_step(&enough), expected);
        let too_little = lamp_out_with(57, 61, aether(570) - 1);
        assert_eq!(next_step(&too_little), run_until_the_trial());
    }

    #[test]
    fn a_use_that_loses_another_aim_is_not_built() {
        // The Season Board gives 1 Hearth and takes 1 Guard.
        assert_eq!(
            next_step(&lamp_out_with(57, 60, aether(800))),
            run_until_the_trial()
        );
    }

    #[test]
    fn with_hearth_and_guard_at_their_aims_no_use_is_built() {
        assert_eq!(
            next_step(&lamp_out_with(58, 60, aether(1_000))),
            run_until_the_trial()
        );
    }

    #[test]
    fn a_use_that_brings_a_short_aim_only_nearer_names_both_numbers() {
        let sim = lamp_out_with(55, 61, aether(800));
        let expected = build("PLA-2c.People", Aim::Hearth, 3);
        assert_eq!(next_step(&sim), expected);
    }

    #[test]
    fn a_fall_that_is_still_to_come_counts_against_an_aim() {
        for guard in [60, 61] {
            let mut sim = lamp_out_with(57, guard, aether(800));
            let falls = measure_moves_on(41, Measure::Guard, -1);
            sim.state_mut().ledger.pending.push(falls);
            assert_eq!(next_step(&sim), run_until_the_trial(), "Guard {guard}");
        }
    }

    #[test]
    fn a_rise_that_is_still_to_come_leaves_nothing_to_help() {
        let mut by_an_event = lamp_out_with(57, 61, aether(800));
        let rises = hearth_moves_on(40, 1);
        by_an_event.state_mut().ledger.pending.push(rises);
        assert_eq!(next_step(&by_an_event), run_until_the_trial());

        let mut by_a_shelf = lamp_out_with(57, 61, aether(800));
        by_a_shelf.state_mut().ledger.shelves.push(Shelf {
            plot: PlotId(0),
            placed_day: 31,
            built: false,
        });
        assert_eq!(next_step(&by_a_shelf), run_until_the_trial());
    }

    #[test]
    fn a_change_after_the_month_does_not_count() {
        let mut sim = lamp_out_with(57, 61, aether(800));
        let too_late = hearth_moves_on(47, 1);
        sim.state_mut().ledger.pending.push(too_late);
        let expected = build("PLA-2c.People", Aim::Hearth, 1);
        assert_eq!(next_step(&sim), expected);
    }

    #[test]
    fn a_queued_echo_pays_for_what_a_use_takes_from_hearth() {
        // Fallow Trim gives 1 Guard and takes 1 Hearth.
        let mut sim = lamp_out_with(58, 59, aether(800));
        assert_eq!(next_step(&sim), run_until_the_trial());
        sim.state_mut().ledger.echo = EchoState::Queued { day: 35 };
        let expected = build("PLA-2c.Planet", Aim::Guard, 1);
        assert_eq!(next_step(&sim), expected);
    }

    // Rule 6.
    /// Storm Salt was begun on day 31, so its Trial, on its bench-day 5, is the next peg.
    fn run_until_the_trial() -> NextStep {
        NextStep::LetTimeRun { until: Some(35) }
    }

    #[test]
    fn on_the_last_day_time_runs_to_no_marked_day() {
        let sim = with_purse(&covenant_month_at(home(), 45), 0);
        assert_eq!(next_step(&sim), NextStep::LetTimeRun { until: None });
    }

    #[test]
    fn time_runs_to_the_dawn_that_draws_the_leads() {
        let mut sim = covenant_month_at(home_with_the_pack(), 21);
        act_accepted(&mut sim, assign(BENCH_1, ask_about_weather()));
        act_accepted(&mut sim, assign(BENCH_2, JobChoice::MendingNets));
        // Its Trial is on its bench-day 4; the nets pay on day 28.
        let until_the_leads = NextStep::LetTimeRun { until: Some(24) };
        assert_eq!(next_step(&sim), until_the_leads);
    }

    #[test]
    fn time_runs_to_the_day_the_question_is_answered() {
        let (mut sim, _) = month_with_leads();
        let lead = sim.ledger().question.as_ref().unwrap().leads[0].clone();
        act_accepted(&mut sim, HomeAction::PickLead { card: lead });
        run_quietly_to_tick(&mut sim, dawn_of(21) + 1);
        act_accepted(&mut sim, assign(BENCH_2, JobChoice::MendingNets));
        // Asked on day 17, it takes 8 bench-days; the nets pay on day 28.
        let until_the_answer = NextStep::LetTimeRun { until: Some(24) };
        assert_eq!(next_step(&sim), until_the_answer);
    }

    #[test]
    fn time_runs_to_the_dawn_that_brings_an_idle_bench_back() {
        let mut sim = covenant_month_at(home(), 21);
        act_accepted(&mut sim, assign(BENCH_1, research("PLA-2d")));
        open_event(&mut sim, "fever-on-a-terrace");
        let nurse = HomeAction::AnswerEvent {
            id: "fever-on-a-terrace".into(),
            choice: "nurse".into(),
            bench: Some(BENCH_2),
            project: None,
        };
        act_accepted(&mut sim, nurse);
        // The Trial of Storm Salt is on day 25.
        let until_it_is_back = NextStep::LetTimeRun { until: Some(24) };
        assert_eq!(next_step(&sim), until_it_is_back);
    }

    // Every rule, in every state of a played Month.

    /// `sim` after `action`, with `sim` left as it is.
    fn after(sim: &HomeSim, action: HomeAction) -> HomeSim {
        let mut copy = with_purse(sim, sim.ledger().aether);
        copy.apply_held(&[crate::command::HomeCommand {
            tick: copy.tick(),
            action,
        }]);
        assert_eq!(crate::testkit::refusal(copy.events()), None);
        copy
    }

    fn end_of_work_on(sim: &HomeSim, bench: BenchId) -> Day {
        let project: ProjectId = sim.ledger().benches[usize::from(bench.0)].project.unwrap();
        projected_end(&state_of(sim), sim.data(), project).unwrap()
    }

    /// Whether `event` is one whose day the rules know in advance.
    fn is_known_in_advance(event: &HomeEvent) -> bool {
        matches!(
            event,
            HomeEvent::ProjectDone { .. }
                | HomeEvent::TrialHeld { .. }
                | HomeEvent::BenchBack { .. }
                | HomeEvent::ShelfBuilt { .. }
                | HomeEvent::LampOut
                | HomeEvent::PromptOpened(Prompt::QuietSay { .. })
        )
    }

    /// Runs a copy of `sim` to the dawn of `until`, or to the first card that holds the clock.
    fn assert_nothing_known_comes_before(sim: &HomeSim, until: Option<Day>) {
        let after_the_month = sim.data().clock.month_days + 1;
        let mut copy = with_purse(sim, sim.ledger().aether);
        while copy.tick() < dawn_of(until.unwrap_or(after_the_month)) && !copy.blocked() {
            copy.step(&[]);
            let mut events = copy.events().iter();
            let sooner = events.find(|event| is_known_in_advance(event));
            assert_eq!(sooner, None, "day {} of {until:?}", copy.day());
        }
    }

    /// Does what `step` offers in a copy of `sim`, and checks what the hint promises.
    fn assert_offer_holds(sim: &HomeSim, step: &NextStep) {
        let purse = sim.ledger().aether;
        match step {
            NextStep::BeginNextMonth => assert!(sim.ledger().closed),
            NextStep::Answer(card) => {
                assert!(card.blocks() && sim.ledger().prompts.contains(card));
            }
            NextStep::LookAt { card, settled_on } => {
                let prompts = &sim.ledger().prompts;
                assert!(prompts.contains(card));
                let is_settled_today = *settled_on == sim.ledger().day;
                assert_eq!(is_settled_today, prompts.contains(&Prompt::Call));
                assert_eq!(is_settled_today, sim.blocked());
            }
            NextStep::PutToWork(work) => {
                assert_eq!(work.price, sim.price(&work.job));
                assert!(work.price <= purse);
                let begun = after(sim, assign(work.bench, work.job.clone()));
                assert_eq!(purse - begun.ledger().aether, work.price);
                assert!(end_of_work_on(&begun, work.bench) <= sim.data().clock.month_days);
                assert_eq!(purse_aim(&state_of(&begun), sim.data()), work.purse_aim);
            }
            NextStep::BuildUse { use_id, price, .. } => {
                let build = HomeAction::BuildUse {
                    use_id: use_id.clone(),
                };
                let built = after(sim, build);
                assert_eq!(purse - built.ledger().aether, *price);
                let kept = purse_aim(&state_of(&built), sim.data());
                assert_eq!(kept, PurseAim::Kept);
            }
            NextStep::LetTimeRun { until } => {
                assert!(!sim.blocked());
                assert!(until.is_none_or(|day| day >= sim.day()));
                assert_nothing_known_comes_before(sim, *until);
            }
        }
    }

    fn assert_every_offer_holds(log: &str, pack: Option<SlicePack>) {
        let log = HomeLog::from_text(log).unwrap();
        let mut sim = home_with(home().data().clone(), log.setup.clone(), pack);
        let mut last = None;
        replay_steps(&mut sim, &log, dawn_of(47), |_, sim| {
            let step = next_step(sim);
            if last.as_ref() != Some(&step) {
                assert_offer_holds(sim, &step);
                last = Some(step);
            }
        });
        assert_eq!(last, Some(NextStep::BeginNextMonth));
    }

    #[test]
    fn what_is_offered_holds_in_every_state_of_the_recorded_months() {
        let two_topics = include_str!("../tests/fixtures/two_topics_four_aims.log");
        assert_every_offer_holds(two_topics, Some(test_pack()));
        let storm_salt = include_str!("../tests/fixtures/storm_salt_first.log");
        assert_every_offer_holds(storm_salt, Some(test_pack()));
        let free_use = include_str!("../tests/fixtures/free_use_close.log");
        assert_every_offer_holds(free_use, None);
    }

    /// What a player who trusts the hint does; `None` where it lets time run.
    fn obey(sim: &HomeSim, step: &NextStep, battle: &WeighingReport) -> Option<HomeAction> {
        match step {
            NextStep::BeginNextMonth | NextStep::LetTimeRun { .. } => None,
            NextStep::PutToWork(work) => Some(assign(work.bench, work.job.clone())),
            NextStep::BuildUse { use_id, .. } => Some(HomeAction::BuildUse {
                use_id: use_id.clone(),
            }),
            NextStep::Answer(card) | NextStep::LookAt { card, .. } => {
                Some(answer(sim, card, battle))
            }
        }
    }

    fn answer(sim: &HomeSim, card: &Prompt, battle: &WeighingReport) -> HomeAction {
        match card {
            Prompt::Tender => HomeAction::FileTender {
                area: Area::Science,
            },
            Prompt::Call => HomeAction::GoToWeighing,
            Prompt::AwaitResult => HomeAction::RecordWeighing(battle.clone()),
            Prompt::Event { .. } => quiet_answer(sim).unwrap(),
            Prompt::Leads { .. } => HomeAction::PickLead {
                card: sim.ledger().question.as_ref().unwrap().leads[0].clone(),
            },
            Prompt::Close => HomeAction::CloseMonth,
            Prompt::QuietSay { .. } => HomeAction::NameQuietArea {
                area: quiet_options(&state_of(sim), sim.data())[0].area,
            },
            Prompt::Trial { discovery } => HomeAction::ChooseTrial {
                discovery: discovery.clone(),
                manner: TrialManner::Open,
            },
            Prompt::StartCard | Prompt::Say | Prompt::Echo | Prompt::FreeUse => {
                HomeAction::Dismiss(card.clone())
            }
        }
    }

    /// Whether the rules chose for a player who had not.
    fn is_chosen_by_default(event: &HomeEvent) -> bool {
        matches!(
            event,
            HomeEvent::TrialChosen {
                by_default: true,
                ..
            } | HomeEvent::LeadPicked {
                by_default: true,
                ..
            } | HomeEvent::TenderFiled {
                by_keepers: true,
                ..
            }
        )
    }

    /// `sim` at the close of a Month that did all its hints named, and the work it was put to. No
    /// hint is refused, stays once it is done or lets the rules choose for the player.
    fn obeyed_to_the_close(mut sim: HomeSim, battle: &WeighingReport) -> (HomeSim, Vec<JobKind>) {
        let mut work = vec![];
        while !sim.ledger().closed {
            let step = next_step(&sim);
            match obey(&sim, &step, battle) {
                Some(action) => {
                    assert_offer_holds(&sim, &step);
                    act_accepted(&mut sim, action);
                    assert_ne!(next_step(&sim), step, "the hint stays once it is done");
                }
                None => sim.step(&[]),
            }
            assert!(!sim.events().iter().any(is_chosen_by_default), "{step:?}");
            if let NextStep::PutToWork(begun) = step {
                work.push(begun.job.kind());
            }
        }
        (sim, work)
    }

    #[test]
    fn a_month_that_follows_every_hint_does_each_kind_of_work_and_closes() {
        let battle = close(Faction::Tidewardens);
        let (sim, work) = obeyed_to_the_close(home_with_the_pack(), &battle);
        assert_eq!(next_step(&sim), NextStep::BeginNextMonth);
        for kind in [
            JobKind::Research,
            JobKind::AskQuestion,
            JobKind::MendingNets,
        ] {
            assert!(work.contains(&kind), "{kind:?}");
        }
    }

    #[test]
    fn the_aims_of_a_month_that_follows_every_hint() {
        // Two battles won alike: one brings the whole hold of 300 home, the other nothing.
        let rich = close(Faction::Tidewardens);
        let poor = weighing_report(Some(Faction::Tidewardens), EndReason::Timeout, 900, 450);
        for (sim, battle, reached) in [
            (home_with_the_pack(), &rich, [56, 62, 1_000, 1]),
            (home_with_the_pack(), &poor, [55, 63, 755, 1]),
            (home(), &rich, [56, 62, 1_200, 0]),
            (home(), &poor, [56, 62, 900, 0]),
        ] {
            let (sim, _) = obeyed_to_the_close(sim, battle);
            let aims = sim.summary().unwrap().aims;
            let values: Vec<i64> = aims.iter().map(|aim| aim.value).collect();
            assert_eq!(values, reached, "Hearth, Guard, purse and question");
        }
    }
}
