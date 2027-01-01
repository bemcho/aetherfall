//! The one useful thing to do next, with its reason. It names a thing the rules allow now and never
//! does it. The first rule that fits wins; where none fits, it names what is still open.

mod forecast;
mod known_loss;
mod open_order;

pub use forecast::{HarmedAim, PurseAim, ShortAim};
pub use open_order::OpenOrder;

use crate::{
    calendar::next_marked_day,
    command::{HomeAction, HomeRefusal, Prompt},
    covenant::{self, UseButton},
    data::{HomeData, JobKind},
    docket::{projected_end, trial_day},
    ids::{BenchId, ProjectId},
    jobs::{self, JobChoice},
    ledger::HomeState,
    sim::HomeSim,
    tender,
    time::{Day, dusk_of},
};
use af_sim::fixed::{Aether60, aether};
use forecast::{
    harmed_aims, loses_an_aim, most_points_for_short_aims, purse_aim, short_aim_helped,
};
use known_loss::loses_an_aim_for_nothing;
use open_order::open_order;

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
    PutToWork {
        work: Work,
        reason: WorkReason,
    },
    BuildUse {
        use_id: String,
        price: Aether60,
        reason: ShortAim,
        /// The Aims, missed with the use and without it, that it puts further off.
        harms: Vec<HarmedAim>,
    },
    /// No rule names a thing to do, though an order may be `open`. An event can come before
    /// `until`.
    LetTimeRun {
        /// The next day known to end some work or pay for the nets, to hold a Trial, to bring a Bench
        /// back, a shelf, the Weighing or a quiet Say, or to put the lamp out; or else the Month's
        /// last. `None` once that day has nothing ahead.
        until: Option<Day>,
        /// `None` only where the rules refuse every order that needs no card, but to stop a job:
        /// that is left out on purpose, for it opens nothing by itself.
        open: Option<OpenOrder>,
    },
}

/// A job for a free Bench.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Work {
    pub bench: BenchId,
    pub job: JobChoice,
    pub start: WorkStart,
    pub price: Aether60,
    pub end: WorkEnd,
    /// Where the purse Aim stands once the Bench is at work.
    pub purse_aim: PurseAim,
}

/// The price does not tell the two apart: new nets are free as well.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WorkStart {
    Begin,
    /// The job was stopped, and keeps the bench-days it has done.
    GoOn,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WorkEnd {
    OnDay(Day),
    AfterTheMonth,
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

pub fn next_step(sim: &HomeSim) -> NextStep {
    if sim.ledger().closed {
        return NextStep::BeginNextMonth;
    }
    card_that_holds_the_clock(sim)
        .or_else(|| card_that_waits(sim))
        .unwrap_or_else(|| step_without_a_card(sim))
}

fn step_without_a_card(sim: &HomeSim) -> NextStep {
    let work = open_work(sim);
    work_worth_doing(sim, &work)
        .or_else(|| use_worth_building(sim))
        .unwrap_or_else(|| NextStep::LetTimeRun {
            until: next_known_day(sim),
            open: open_order(sim, work),
        })
}

/// The first in the order they opened: a quiet Say opens before the close, which waits for it. An
/// unanswered Trial goes before the Call, which settles it, and a use that brings a short Aim before
/// the close, which ends the Month.
fn card_that_holds_the_clock(sim: &HomeSim) -> Option<NextStep> {
    let mut cards = sim.ledger().prompts.iter();
    let card = cards.find(|card| card.blocks())?;
    let before_it = match card {
        Prompt::Call => trial_that_the_call_settles(sim),
        Prompt::Close => use_worth_building(sim),
        _ => None,
    };
    Some(before_it.unwrap_or_else(|| NextStep::Answer(card.clone())))
}

fn trial_that_the_call_settles(sim: &HomeSim) -> Option<NextStep> {
    Some(NextStep::LookAt {
        card: unanswered_trial(sim)?.clone(),
        settled_on: sim.ledger().day,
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

fn work_worth_doing(sim: &HomeSim, open: &[Work]) -> Option<NextStep> {
    let worth_it = |work: &&Work| !loses_an_aim_for_nothing(sim, work);
    let open: Vec<_> = open.iter().filter(worth_it).cloned().collect();
    let first = work_for_a_free_bench(&open)?;
    let work = question_shut_out_by(first, sim, &open)
        .unwrap_or(first)
        .clone();
    Some(NextStep::PutToWork {
        reason: reason_for(sim.data(), &work.job)?,
        work,
    })
}

/// The question, where it still ends in the Month if it begins now, and no longer once `other` has
/// held its Bench.
fn question_shut_out_by<'a>(other: &Work, sim: &HomeSim, open: &'a [Work]) -> Option<&'a Work> {
    let question = work_of_kind(open, JobKind::AskQuestion)?;
    let waits_in_vain = question.bench == other.bench
        && end_behind(other, sim, question)? == WorkEnd::AfterTheMonth;
    waits_in_vain.then_some(question)
}

/// When `work` ends if it takes the Bench on the evening that `other` leaves it.
fn end_behind(other: &Work, sim: &HomeSim, work: &Work) -> Option<WorkEnd> {
    let WorkEnd::OnDay(free_on) = other.end else {
        return Some(WorkEnd::AfterTheMonth);
    };
    let mut that_evening = home_after_assigning(sim, work.bench, &work.job)?;
    that_evening.ledger.day = free_on;
    that_evening.tick = dusk_of(free_on) + 1;
    let project = project_on(&that_evening, work.bench)?;
    Some(end_of_work(&that_evening, sim.data(), project))
}

/// Research first, then the question, then the nets. A question that this order shuts out of the
/// Month goes before it (`question_shut_out_by`). A research that the purse Aim cannot bear
/// waits for the nets.
fn work_for_a_free_bench(open: &[Work]) -> Option<&Work> {
    let research = work_of_kind(open, JobKind::Research);
    let costs_the_aim = research.is_some_and(|work| work.purse_aim != PurseAim::Kept);
    let nets = || work_of_kind(open, JobKind::MendingNets);
    let nets_first = costs_the_aim.then(nets).flatten();
    nets_first
        .or(research)
        .or_else(|| work_of_kind(open, JobKind::AskQuestion))
        .or_else(nets)
}

/// The first job of `kind` in `open` that ends within the Month.
fn work_of_kind(open: &[Work], kind: JobKind) -> Option<&Work> {
    let mut open = open.iter();
    open.find(|work| work.job.kind() == kind && work.end != WorkEnd::AfterTheMonth)
}

/// Every job that the rules allow on a free Bench now. One that keeps the purse Aim goes first, then
/// one that was stopped, which is paid for. A finding better kept from the Weighing goes behind the
/// other, and then they go Bench by Bench as the halls offer them.
fn open_work(sim: &HomeSim) -> Vec<Work> {
    let benches = sim.ledger().benches.iter();
    let mut open: Vec<_> = benches
        .flat_map(|bench| sim.offers(bench.id).into_iter().map(|job| (bench.id, job)))
        .filter_map(|(bench, job)| work_on(sim, bench, job))
        .collect();
    open.sort_by_key(|work| {
        let costs_the_aim = work.purse_aim != PurseAim::Kept;
        (
            costs_the_aim,
            work.start == WorkStart::Begin,
            points_left_to_the_weighing(sim, work),
        )
    });
    open
}

/// The points for short Aims that `work` would leave to the Weighing, where the winner names the
/// use of the finding. The Quiet Say of a later finding lets the player name it.
fn points_left_to_the_weighing(sim: &HomeSim, work: &Work) -> i32 {
    let (JobChoice::Research { discovery }, WorkEnd::OnDay(proof_day)) = (&work.job, work.end)
    else {
        return 0;
    };
    let state = state_of(sim);
    if tender::weighing_takes(&state, sim.data(), proof_day) {
        most_points_for_short_aims(&state, sim.data(), discovery)
    } else {
        0
    }
}

/// `job` on `bench`; `None` where the rules refuse it.
fn work_on(sim: &HomeSim, bench: BenchId, job: JobChoice) -> Option<Work> {
    let at_work = home_after_assigning(sim, bench, &job)?;
    let project = project_on(&at_work, bench)?;
    let was_stopped = sim.ledger().projects.contains_key(&project);
    Some(Work {
        bench,
        start: if was_stopped {
            WorkStart::GoOn
        } else {
            WorkStart::Begin
        },
        price: sim.price(&job),
        end: end_of_work(&at_work, sim.data(), project),
        purse_aim: purse_aim(&at_work, sim.data()),
        job,
    })
}

fn project_on(state: &HomeState, bench: BenchId) -> Option<ProjectId> {
    state.ledger.benches[usize::from(bench.0)].project
}

/// A stopped job is judged by the bench-days it still needs, as on the Docket.
fn end_of_work(state: &HomeState, data: &HomeData, project: ProjectId) -> WorkEnd {
    projected_end(state, data, project)
        .filter(|end| *end <= data.clock.month_days)
        .map_or(WorkEnd::AfterTheMonth, WorkEnd::OnDay)
}

/// A copy of the home in which `order` is carried out by `apply`; `None` where the rules refuse it.
fn home_after(
    sim: &HomeSim,
    order: &HomeAction,
    apply: impl FnOnce(&mut HomeState) -> Result<(), HomeRefusal>,
) -> Option<HomeState> {
    sim.check(order).ok()?;
    let mut state = state_of(sim);
    apply(&mut state).ok()?;
    Some(state)
}

fn home_after_assigning(sim: &HomeSim, bench: BenchId, job: &JobChoice) -> Option<HomeState> {
    let assign = HomeAction::Assign {
        bench,
        job: job.clone(),
    };
    home_after(sim, &assign, |state| {
        jobs::assign(state, sim.data(), &mut vec![], bench, job.clone())
    })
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

fn use_worth_building(sim: &HomeSim) -> Option<NextStep> {
    uses_worth_building(sim).next()
}

/// The buttons stand only once the lamp is out. A use that loses an Aim is not offered.
fn uses_worth_building(sim: &HomeSim) -> impl Iterator<Item = NextStep> {
    let now = state_of(sim);
    sim.buttons().into_iter().filter_map(move |button| {
        let built = home_after_building(sim, &button)?;
        if loses_an_aim(&now, &built, sim.data()) {
            return None;
        }
        Some(NextStep::BuildUse {
            reason: short_aim_helped(&now, &built, sim.data())?,
            harms: harmed_aims(&now, &built, sim.data()),
            use_id: button.use_id,
            price: button.price,
        })
    })
}

fn home_after_building(sim: &HomeSim, button: &UseButton) -> Option<HomeState> {
    let build = HomeAction::BuildUse {
        use_id: button.use_id.clone(),
    };
    home_after(sim, &build, |state| {
        covenant::build_use(state, sim.data(), &mut vec![], &button.use_id)
    })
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
        .chain(trial)
        .chain(answer)
        .chain(away.map(|away| away.back_on))
        .filter(|day| *day <= data.clock.month_days)
        .min()
}

#[cfg(test)]
mod fixtures;
#[cfg(test)]
mod player;
#[cfg(test)]
mod search;

#[cfg(test)]
mod tests {
    use super::{fixtures::*, player::*, *};
    use crate::{
        command::HomeEvent,
        covenant::quiet_options,
        ledger::{DiscoveryState, TrialManner},
        measures::Measures,
        next_step::forecast::measure_at_the_close,
        summary::Aim,
        testkit::{
            act_accepted, carried, close, dismiss_start_card, home, home_with, open_event,
            quiet_answer, run_quietly_to_tick, run_to_close, start_day1, to_covenant,
            weighing_report, with_purse,
        },
        time::{BenchDays, dawn_of},
        trace::{HomeLog, replay_steps},
        weighing::WeighingReport,
    };
    use af_cards::{
        testkit::test_pack,
        use_row::{Area, Measure},
    };
    use af_sim::{ids::Faction, outcome::EndReason};

    fn ask_about_weather() -> JobChoice {
        JobChoice::AskQuestion {
            tag: "weather".into(),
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
        let expected = put_to_research("PLA-2d", 10, PurseAim::Kept);
        assert_eq!(next_step(&sim), expected);
    }

    /// The finding that the hint would begin at the dawn of `day`, with both open and nothing done.
    fn finding_begun_first(day: Day, hearth: i32, guard: i32) -> String {
        let mut sim = home();
        dismiss_start_card(&mut sim);
        run_quietly_to_tick(&mut sim, dawn_of(day) + 1);
        let measures = &mut sim.state_mut().ledger.measures;
        (measures.hearth, measures.guard) = (hearth, guard);
        match next_step(&sim) {
            NextStep::PutToWork {
                work:
                    Work {
                        job: JobChoice::Research { discovery },
                        ..
                    },
                ..
            } => discovery,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_finding_that_can_do_most_for_a_short_aim_is_kept_from_the_weighing() {
        // Of Long Count the Season Board gives 3 Hearth. No use of Storm Salt gives any.
        assert_eq!(finding_begun_first(5, 55, 60), "PLA-2d");
        assert_eq!(finding_begun_first(5, 57, 60), "PLA-2d");
        // With no Aim short, or Guard alone, for which each has a use that gives 2, the hall's order
        // holds.
        assert_eq!(finding_begun_first(5, 58, 60), "PLA-2c");
        assert_eq!(finding_begun_first(5, 58, 58), "PLA-2c");
    }

    #[test]
    fn a_finding_proved_too_late_for_the_weighing_is_begun_as_the_hall_offers_it() {
        // Begun on day 6 it is proved on day 15, the day of the Weighing.
        assert_eq!(finding_begun_first(6, 55, 60), "PLA-2c");
    }

    fn put_to_research(discovery: &str, end: Day, purse_aim: PurseAim) -> NextStep {
        NextStep::PutToWork {
            work: Work {
                bench: BENCH_1,
                job: research(discovery),
                start: WorkStart::Begin,
                price: aether(200),
                end: WorkEnd::OnDay(end),
                purse_aim,
            },
            reason: WorkReason::NewFinding,
        }
    }

    fn put_to_the_question(end: Day, purse_aim: PurseAim) -> NextStep {
        NextStep::PutToWork {
            work: Work {
                bench: BENCH_1,
                job: ask_about_weather(),
                start: WorkStart::Begin,
                price: aether(200),
                end: WorkEnd::OnDay(end),
                purse_aim,
            },
            reason: WorkReason::QuestionAim,
        }
    }

    fn mend_the_nets(end: Day, purse_aim: PurseAim) -> NextStep {
        NextStep::PutToWork {
            work: Work {
                bench: BENCH_2,
                job: JobChoice::MendingNets,
                start: WorkStart::Begin,
                price: 0,
                end: WorkEnd::OnDay(end),
                purse_aim,
            },
            reason: WorkReason::NetsPay { aether: aether(60) },
        }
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
        assert_eq!(next_step(&sim), put_to_the_question(24, PurseAim::Kept));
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
            assert_eq!(next_step(&sim), put_to_the_question(42, purse_aim));
        }
    }

    /// Day `day` with Storm Salt open and the question not asked. Under Season Tables each takes 8
    /// bench-days.
    fn question_beside_storm_salt_at(day: Day) -> HomeSim {
        with_purse(&covenant_month_at(home_with_the_pack(), day), aether(1_000))
    }

    #[test]
    fn a_question_that_still_fits_after_the_research_waits_for_it() {
        // Storm Salt ends on day 37, and the question then on day 45.
        let expected = put_to_research("PLA-2d", 37, PurseAim::Kept);
        assert_eq!(next_step(&question_beside_storm_salt_at(30)), expected);
    }

    #[test]
    fn a_question_that_the_research_would_shut_out_goes_first() {
        for day in [31, 38] {
            let expected = put_to_the_question(day + 7, PurseAim::Kept);
            assert_eq!(next_step(&question_beside_storm_salt_at(day)), expected);
        }
        // From day 39 it ends after the Month either way.
        let hint = next_step(&question_beside_storm_salt_at(39));
        assert!(!matches!(hint, NextStep::PutToWork { .. }), "{hint:?}");
    }

    #[test]
    fn work_on_the_other_bench_shuts_no_question_out() {
        // The nets on Bench 2 end on day 38 too late for a question behind them, but Bench 1 is
        // free for it. 9 dusks of 10, 6 of 15 and the nets bring 240, so research costs the Aim.
        let sim = with_purse(&question_beside_storm_salt_at(31), aether(560));
        let question = work_on(&sim, BENCH_1, ask_about_weather()).unwrap();
        assert_eq!(question.end, WorkEnd::OnDay(38));
        assert_eq!(next_step(&sim), mend_the_nets(38, PurseAim::Kept));
    }

    fn is_sent_to_ask(sim: &HomeSim) -> bool {
        match next_step(sim) {
            NextStep::PutToWork { work, .. } => work.job.kind() == JobKind::AskQuestion,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_question_with_no_day_left_to_do_still_needs_a_dusk_on_its_bench() {
        let mut sim = question_beside_storm_salt_at(21);
        for (job, until) in [(research("PLA-2d"), 28), (ask_about_weather(), 33)] {
            act_accepted(&mut sim, assign(BENCH_1, job));
            run_quietly_to_tick(&mut sim, dawn_of(until) + 1);
            act_accepted(&mut sim, HomeAction::Stop { bench: BENCH_1 });
        }
        // Storm Salt has 1 day left. An event gave the question its last ones.
        let question = sim.ledger().question.as_ref().unwrap().project;
        let projects = &mut sim.state_mut().ledger.projects;
        let question = projects.get_mut(&question).unwrap();
        question.done = question.needed;
        run_quietly_to_tick(&mut sim, dawn_of(44) + 1);
        assert!(!is_sent_to_ask(&sim));
        run_quietly_to_tick(&mut sim, dawn_of(45) + 1);
        assert!(is_sent_to_ask(&sim));
    }

    #[test]
    fn a_stopped_research_shuts_the_question_out_by_the_days_it_still_needs() {
        for (days_done, asks) in [(5, false), (4, true)] {
            let mut sim = question_beside_storm_salt_at(21);
            act_accepted(&mut sim, assign(BENCH_1, research("PLA-2d")));
            run_quietly_to_tick(&mut sim, dawn_of(21 + days_done) + 1);
            act_accepted(&mut sim, HomeAction::Stop { bench: BENCH_1 });
            run_quietly_to_tick(&mut sim, dawn_of(35) + 1);
            // With 3 days left Storm Salt ends on day 37, with 4 on day 38.
            assert_eq!(is_sent_to_ask(&sim), asks, "{days_done} days done");
        }
    }

    #[test]
    fn the_nets_come_before_a_research_that_costs_the_purse_aim() {
        // 25 dusks of 15 bring 375, the nets 60.
        let mut sim = with_purse(&covenant_month_at(home(), 21), aether(500));
        assert_eq!(next_step(&sim), mend_the_nets(28, PurseAim::Kept));
        act_accepted(&mut sim, assign(BENCH_2, JobChoice::MendingNets));
        let then = put_to_research("PLA-2d", 28, out_of_reach_by(aether(65)));
        assert_eq!(next_step(&sim), then);
    }

    #[test]
    fn a_research_that_keeps_the_purse_aim_comes_before_the_nets() {
        let sim = with_purse(&covenant_month_at(home(), 21), aether(625));
        assert_eq!(
            next_step(&sim),
            put_to_research("PLA-2d", 28, PurseAim::Kept)
        );
    }

    /// Day 21 with Storm Salt open and the nets at work until day 28. 25 dusks of 15, these nets and
    /// two rounds behind them bring 555, and the research costs 200.
    fn research_open_beside_the_nets(guard: i32, purse: Aether60) -> HomeSim {
        let mut sim = with_purse(&covenant_month_at(home(), 21), purse);
        act_accepted(&mut sim, assign(BENCH_2, JobChoice::MendingNets));
        let measures = &mut sim.state_mut().ledger.measures;
        (measures.hearth, measures.guard) = (60, guard);
        sim
    }

    fn is_sent_to_research(sim: &HomeSim) -> bool {
        matches!(next_step(sim), NextStep::PutToWork { work, .. } if work.job.kind() == JobKind::Research)
    }

    #[test]
    fn a_research_that_loses_the_purse_aim_for_certain_and_wins_none_is_not_hinted() {
        // Its quiet dividend is 100, so that 345 still come to 800.
        for (purse, is_hinted) in [(345, true), (344, false), (245, false)] {
            let sim = research_open_beside_the_nets(62, aether(purse));
            assert_eq!(is_sent_to_research(&sim), is_hinted, "{purse}");
        }
        // The Aim of 244 is lost without the research as well.
        let lost_anyway = research_open_beside_the_nets(62, aether(244));
        assert!(is_sent_to_research(&lost_anyway));
    }

    #[test]
    fn a_research_may_cost_the_purse_aim_where_its_finding_can_win_another() {
        // Engineers' packed seals, a use of Storm Salt, give 2 Guard.
        for (guard, is_hinted) in [(59, true), (58, true), (57, false)] {
            let sim = research_open_beside_the_nets(guard, aether(344));
            assert_eq!(is_sent_to_research(&sim), is_hinted, "Guard {guard}");
        }
    }

    #[test]
    fn a_purse_too_small_for_research_leaves_the_nets_for_their_pay() {
        let sim = with_purse(&covenant_month_at(home(), 21), aether(200) - 1);
        let short = out_of_reach_by(aether(165) + 1);
        assert_eq!(next_step(&sim), mend_the_nets(28, short));
    }

    #[test]
    fn a_job_that_ends_after_the_month_is_not_offered() {
        // Season Tables stands, so the nets take 8 bench-days: from day 38 they end on day 45.
        // 2 dusks of 10, 6 of 15 and the nets bring 170.
        let last_chance = with_purse(&covenant_month_at(home(), 38), 0);
        let short = out_of_reach_by(aether(630));
        assert_eq!(next_step(&last_chance), mend_the_nets(45, short));
        let too_late = with_purse(&covenant_month_at(home(), 39), 0);
        assert!(too_late.offers(BENCH_2).contains(&JobChoice::MendingNets));
        assert!(!matches!(next_step(&too_late), NextStep::PutToWork { .. }));
    }

    /// Day 43 of a Month in which Long Count, begun on day 1, was stopped with `days_left` of its
    /// 10 bench-days to do.
    fn long_count_stopped_with(days_left: BenchDays) -> HomeSim {
        let mut sim = home();
        start_day1(&mut sim);
        run_quietly_to_tick(&mut sim, dusk_of(10 - days_left) + 1);
        act_accepted(&mut sim, HomeAction::Stop { bench: BENCH_1 });
        run_quietly_to_tick(&mut sim, dawn_of(43) + 1);
        sim
    }

    fn go_on_with_long_count(end: WorkEnd) -> Work {
        Work {
            bench: BENCH_1,
            job: research("PLA-2c"),
            start: WorkStart::GoOn,
            price: 0,
            end,
            purse_aim: PurseAim::Kept,
        }
    }

    #[test]
    fn a_stopped_job_is_judged_by_the_days_that_remain() {
        for (days_left, end) in [(2, 44), (3, 45)] {
            let go_on = NextStep::PutToWork {
                work: go_on_with_long_count(WorkEnd::OnDay(end)),
                reason: WorkReason::NewFinding,
            };
            assert_eq!(next_step(&long_count_stopped_with(days_left)), go_on);
        }
        let too_late = go_on_with_long_count(WorkEnd::AfterTheMonth);
        let open = open_while_time_runs(&long_count_stopped_with(4));
        assert_eq!(open, Some(OpenOrder::PutToWork(too_late)));
    }

    #[test]
    fn a_research_that_is_paid_for_goes_on_before_a_new_one_begins() {
        let mut sim = home();
        dismiss_start_card(&mut sim);
        act_accepted(&mut sim, assign(BENCH_1, research("PLA-2c")));
        act_accepted(&mut sim, HomeAction::Stop { bench: BENCH_1 });
        // Of two new ones Storm Salt would go first, and for 200 the purse would end 5 short.
        let storm_salt = work_on(&sim, BENCH_1, research("PLA-2d")).unwrap();
        assert_eq!(storm_salt.purse_aim, out_of_reach_by(aether(5)));
        let go_on = NextStep::PutToWork {
            work: go_on_with_long_count(WorkEnd::OnDay(10)),
            reason: WorkReason::NewFinding,
        };
        assert_eq!(next_step(&sim), go_on);
        // It goes on first too where the purse can bear both.
        let rich = with_purse(&sim, aether(1_000));
        assert_eq!(next_step(&rich), go_on);
    }

    #[test]
    fn with_one_bench_away_the_hint_is_for_the_other() {
        let at_home = with_purse(&covenant_month_at(home(), 21), aether(625));
        for (away, at_work) in [
            (BENCH_1, mend_the_nets(28, PurseAim::Kept)),
            (BENCH_2, put_to_research("PLA-2d", 28, PurseAim::Kept)),
        ] {
            let mut sim = copy_of(&at_home);
            send_nursing(&mut sim, away);
            assert_eq!(next_step(&sim), at_work);
        }
    }

    /// The Bench is back at the third dawn from now.
    fn send_nursing(sim: &mut HomeSim, bench: BenchId) {
        open_event(sim, "fever-on-a-terrace");
        let nurse = HomeAction::AnswerEvent {
            id: "fever-on-a-terrace".into(),
            choice: "nurse".into(),
            bench: Some(bench),
            project: None,
        };
        act_accepted(sim, nurse);
    }

    #[test]
    fn stopped_nets_go_on_though_new_ones_are_as_free() {
        let mut sim = with_purse(&covenant_month_at(home(), 21), 0);
        let nets = |sim: &HomeSim| match next_step(sim) {
            NextStep::PutToWork { work, .. } => (work.job, work.price, work.start),
            other => panic!("{other:?}"),
        };
        assert_eq!(nets(&sim), (JobChoice::MendingNets, 0, WorkStart::Begin));
        act_accepted(&mut sim, assign(BENCH_2, JobChoice::MendingNets));
        run_quietly_to_tick(&mut sim, dawn_of(22) + 1);
        act_accepted(&mut sim, HomeAction::Stop { bench: BENCH_2 });
        assert_eq!(nets(&sim), (JobChoice::MendingNets, 0, WorkStart::GoOn));
    }

    /// Day 35 with the nets open. `job` was begun on `bench` on day 21 and stopped two days later.
    /// 11 dusks bring 140 to the 620 in the purse, so that its Aim hangs on the 60 of the nets.
    fn stopped_with_the_purse_near_its_aim(
        month: &HomeSim,
        bench: BenchId,
        job: JobChoice,
    ) -> HomeSim {
        let mut sim = with_purse(month, aether(1_000));
        act_accepted(&mut sim, assign(bench, job));
        run_quietly_to_tick(&mut sim, dawn_of(23) + 1);
        act_accepted(&mut sim, HomeAction::Stop { bench });
        run_quietly_to_tick(&mut sim, dawn_of(35) + 1);
        with_purse(&sim, aether(620))
    }

    fn assert_goes_on_short_of_the_purse_aim(work: &Work) {
        let short = out_of_reach_by(aether(40));
        assert_eq!(
            (work.start, work.price, work.purse_aim),
            (WorkStart::GoOn, 0, short)
        );
    }

    #[test]
    fn the_nets_that_keep_the_purse_aim_come_before_a_stopped_research_or_readying() {
        let ready_the_board = JobChoice::ReadyUse {
            use_id: "PLA-2c.People".into(),
        };
        let month = covenant_month_at(home_with_the_pack(), 21);
        for (bench, job) in [(BENCH_1, research("PLA-2d")), (BENCH_2, ready_the_board)] {
            let sim = stopped_with_the_purse_near_its_aim(&month, bench, job.clone());
            assert_goes_on_short_of_the_purse_aim(&work_on(&sim, bench, job).unwrap());
            assert_eq!(next_step(&sim), mend_the_nets(42, PurseAim::Kept));
        }
    }

    #[test]
    fn a_stopped_question_goes_on_before_the_nets_which_then_keep_the_purse_aim() {
        let month = only_the_question_left_at(21);
        let mut sim = stopped_with_the_purse_near_its_aim(&month, BENCH_1, ask_about_weather());
        let NextStep::PutToWork { work, .. } = next_step(&sim) else {
            panic!("{:?}", next_step(&sim));
        };
        assert_eq!(
            (&work.job, work.end),
            (&ask_about_weather(), WorkEnd::OnDay(40))
        );
        assert_goes_on_short_of_the_purse_aim(&work);
        // Only the other Bench mends nets, so the question takes none from it.
        act_accepted(&mut sim, assign(BENCH_1, work.job));
        assert_eq!(next_step(&sim), mend_the_nets(42, PurseAim::Kept));
    }

    // Rule 5.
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
        let open = the_season_board(out_of_reach_by(1));
        assert_eq!(next_step(&too_little), run_until_the_trial(open));
    }

    #[test]
    fn a_purse_aim_that_is_lost_anyway_refuses_no_use() {
        // 15 dusks of 15 and the nets bring 285: without the use the purse ends 1 short.
        let lost_anyway = lamp_out_with(57, 61, aether(515) - 1);
        let expected = build("PLA-2c.People", Aim::Hearth, 1);
        assert_eq!(next_step(&lost_anyway), expected);
        let in_reach = lamp_out_with(57, 61, aether(515));
        let open = the_season_board(out_of_reach_by(aether(55)));
        assert_eq!(next_step(&in_reach), run_until_the_trial(open));
    }

    #[test]
    fn a_measure_that_is_short_anyway_refuses_no_use_and_its_fall_is_named() {
        // The Season Board takes 1 Guard, Fallow Trim 1 Hearth.
        let guard_short = lamp_out_with(57, 59, aether(800));
        let guard_falls = HarmedAim {
            aim: Aim::Guard,
            from: 59,
            to: 58,
        };
        let expected = build_that_harms("PLA-2c.People", Aim::Hearth, 1, guard_falls);
        assert_eq!(next_step(&guard_short), expected);
        // With the Season Board built, only Fallow Trim is left.
        let board = build_use("PLA-2c.People");
        let hearth_short = after(&lamp_out_with(55, 60, aether(900)), board);
        let hearth_falls = HarmedAim {
            aim: Aim::Hearth,
            from: 56,
            to: 55,
        };
        let expected = build_that_harms("PLA-2c.Planet", Aim::Guard, 1, hearth_falls);
        assert_eq!(next_step(&hearth_short), expected);
    }

    #[test]
    fn a_use_that_loses_another_aim_is_not_built() {
        // The Season Board gives 1 Hearth and takes 1 Guard. A shelf gives 1 Hearth and harms none.
        assert_eq!(
            next_step(&lamp_out_with(57, 60, aether(800))),
            run_until_the_trial(shelf_on_the_first_plot(PurseAim::Kept))
        );
    }

    #[test]
    fn with_hearth_and_guard_at_their_aims_no_use_is_built() {
        assert_eq!(
            next_step(&lamp_out_with(58, 60, aether(1_000))),
            run_until_the_trial(shelf_on_the_first_plot(PurseAim::Kept))
        );
    }

    #[test]
    fn a_use_that_brings_a_short_aim_only_nearer_names_both_numbers() {
        let sim = lamp_out_with(55, 61, aether(800));
        let expected = build("PLA-2c.People", Aim::Hearth, 3);
        assert_eq!(next_step(&sim), expected);
    }

    /// The last dawn of a Month whose lamp, lit for 30 days, goes out at that dawn.
    fn close_with_the_lamp_just_out(hearth: i32, guard: i32, purse: Aether60) -> HomeSim {
        let mut sim = home();
        to_covenant(&mut sim, Area::Science, carried(Faction::Tidewardens));
        run_to_close(&mut sim);
        assert_eq!(sim.ledger().prompts, [Prompt::FreeUse, Prompt::Close]);
        let ledger = &mut sim.state_mut().ledger;
        ledger.aether = purse;
        ledger.measures = Measures {
            hearth,
            guard,
            ..ledger.measures
        };
        sim
    }

    #[test]
    fn a_use_that_brings_a_short_aim_goes_before_the_close() {
        let mut sim = close_with_the_lamp_just_out(57, 61, aether(900));
        let board = build("PLA-2c.People", Aim::Hearth, 1);
        assert_eq!(next_step(&sim), board);
        act_accepted(&mut sim, build_use("PLA-2c.People"));
        assert_eq!(next_step(&sim), NextStep::Answer(Prompt::Close));
        act_accepted(&mut sim, HomeAction::CloseMonth);
        let aims = sim.summary().unwrap().aims;
        assert!(aims[..3].iter().all(|aim| aim.met), "{aims:?}");
    }

    #[test]
    fn the_close_waits_for_a_use_though_the_purse_aim_is_lost() {
        let sim = close_with_the_lamp_just_out(57, 61, aether(800) - 1);
        let expected = build("PLA-2c.People", Aim::Hearth, 1);
        assert_eq!(next_step(&sim), expected);
    }

    #[test]
    fn a_close_without_a_use_that_helps_is_answered() {
        for (hearth, purse) in [(58, aether(900)), (57, aether(900) - 1)] {
            let sim = close_with_the_lamp_just_out(hearth, 61, purse);
            assert_eq!(next_step(&sim), NextStep::Answer(Prompt::Close));
        }
    }

    #[test]
    fn only_the_close_waits_for_a_use() {
        let mut sim = close_with_the_lamp_just_out(57, 61, aether(900));
        let quiet_say = Prompt::QuietSay {
            discovery: "PLA-2d".into(),
        };
        let prompts = &mut sim.state_mut().ledger.prompts;
        prompts.insert(0, quiet_say.clone());
        assert_eq!(next_step(&sim), NextStep::Answer(quiet_say));
    }

    // Rule 6.
    fn day_time_runs_to(sim: &HomeSim) -> Option<Day> {
        match next_step(sim) {
            NextStep::LetTimeRun { until, .. } => until,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn on_the_last_day_time_runs_to_no_marked_day() {
        let sim = with_purse(&covenant_month_at(home(), 45), 0);
        assert_eq!(day_time_runs_to(&sim), None);
    }

    #[test]
    fn time_runs_to_the_dawn_that_draws_the_leads() {
        let mut sim = covenant_month_at(home_with_the_pack(), 21);
        act_accepted(&mut sim, assign(BENCH_1, ask_about_weather()));
        act_accepted(&mut sim, assign(BENCH_2, JobChoice::MendingNets));
        // Its Trial is on its bench-day 4; the nets pay on day 28.
        assert_eq!(day_time_runs_to(&sim), Some(24));
    }

    #[test]
    fn time_runs_to_the_day_the_question_is_answered() {
        let (mut sim, _) = month_with_leads();
        let lead = sim.ledger().question.as_ref().unwrap().leads[0].clone();
        act_accepted(&mut sim, HomeAction::PickLead { card: lead });
        run_quietly_to_tick(&mut sim, dawn_of(21) + 1);
        act_accepted(&mut sim, assign(BENCH_2, JobChoice::MendingNets));
        // Asked on day 17, it takes 8 bench-days; the nets pay on day 28.
        assert_eq!(day_time_runs_to(&sim), Some(24));
    }

    #[test]
    fn time_runs_to_the_dawn_that_brings_an_idle_bench_back() {
        let mut sim = covenant_month_at(home(), 21);
        act_accepted(&mut sim, assign(BENCH_1, research("PLA-2d")));
        send_nursing(&mut sim, BENCH_2);
        // The Trial of Storm Salt is on day 25.
        assert_eq!(day_time_runs_to(&sim), Some(24));
    }

    // Every rule, in every state of a played Month.

    fn end_of_work_on(sim: &HomeSim, bench: BenchId) -> Day {
        let state = state_of(sim);
        let project = project_on(&state, bench).unwrap();
        projected_end(&state, sim.data(), project).unwrap()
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
        let mut copy = copy_of(sim);
        while copy.tick() < dawn_of(until.unwrap_or(after_the_month)) && !copy.blocked() {
            copy.step(&[]);
            let mut events = copy.events().iter();
            let sooner = events.find(|event| is_known_in_advance(event));
            assert_eq!(sooner, None, "day {} of {until:?}", copy.day());
        }
    }

    /// Does `action` in a copy of `sim`, and checks what it takes from the purse and leaves of its
    /// Aim.
    fn assert_costs(sim: &HomeSim, action: HomeAction, price: Aether60, aim: PurseAim) -> HomeSim {
        let done = after(sim, action);
        assert_eq!(sim.ledger().aether - done.ledger().aether, price);
        assert_eq!(purse_aim(&state_of(&done), sim.data()), aim);
        done
    }

    fn assert_work_holds(sim: &HomeSim, work: &Work) {
        assert_eq!(work.price, sim.price(&work.job));
        let order = assign(work.bench, work.job.clone());
        let begun = assert_costs(sim, order, work.price, work.purse_aim);
        let end = end_of_work_on(&begun, work.bench);
        match work.end {
            WorkEnd::OnDay(day) => assert_eq!(day, end),
            WorkEnd::AfterTheMonth => assert!(end > sim.data().clock.month_days),
        }
    }

    /// `harms` are the falls below an Aim, by the measures at the close with `built` and without.
    fn assert_harms(sim: &HomeSim, built: &HomeSim, harms: &[HarmedAim]) {
        let data = sim.data();
        let mut falls = vec![];
        for (aim, measure, target) in [
            (Aim::Hearth, Measure::Hearth, data.aims.hearth),
            (Aim::Guard, Measure::Guard, data.aims.guard),
        ] {
            let from = measure_at_the_close(&state_of(sim), data, measure);
            let to = measure_at_the_close(&state_of(built), data, measure);
            if to < from && to < target {
                falls.push(HarmedAim { aim, from, to });
            }
        }
        assert_eq!(harms, falls);
    }

    /// Each Aim that `sim` meets by what is certain to come is met with the use `built` as well.
    fn assert_keeps_what_is_in_reach(sim: &HomeSim, built: &HomeSim) {
        let data = sim.data();
        let [purse, purse_built] = [sim, built].map(|home| purse_aim(&state_of(home), data));
        assert!(purse != PurseAim::Kept || purse_built == PurseAim::Kept);
        for (measure, target) in [
            (Measure::Hearth, data.aims.hearth),
            (Measure::Guard, data.aims.guard),
        ] {
            let [from, to] =
                [sim, built].map(|home| measure_at_the_close(&state_of(home), data, measure));
            assert!(from < target || to >= target, "{measure:?} {from} {to}");
        }
    }

    fn assert_open_order_holds(sim: &HomeSim, order: &OpenOrder) {
        let (action, price, aim) = match order {
            OpenOrder::PutToWork(work) => return assert_work_holds(sim, work),
            OpenOrder::BuildUse {
                use_id,
                price,
                purse_aim,
                harms,
            } => {
                assert_harms(sim, &after(sim, build_use(use_id)), harms);
                (build_use(use_id), price, purse_aim)
            }
            OpenOrder::PlaceShelf {
                plot,
                price,
                purse_aim,
            } => (HomeAction::PlaceShelf { plot: *plot }, price, purse_aim),
        };
        assert_costs(sim, action, *price, *aim);
    }

    /// Does what `step` offers in a copy of `sim`, and checks what the hint promises.
    fn assert_offer_holds(sim: &HomeSim, step: &NextStep) {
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
            NextStep::PutToWork { work, .. } => {
                assert_ne!(work.end, WorkEnd::AfterTheMonth);
                assert_work_holds(sim, work);
            }
            NextStep::BuildUse {
                use_id,
                price,
                harms,
                ..
            } => {
                let built = after(sim, build_use(use_id));
                assert_harms(sim, &built, harms);
                assert_eq!(sim.ledger().aether - built.ledger().aether, *price);
                assert_keeps_what_is_in_reach(sim, &built);
            }
            NextStep::LetTimeRun { until, open } => {
                assert!(!sim.blocked());
                assert!(until.is_none_or(|day| day >= sim.day()));
                assert_nothing_known_comes_before(sim, *until);
                if let Some(order) = open {
                    assert_open_order_holds(sim, order);
                }
            }
        }
    }

    fn recorded_months() -> [(HomeLog, HomeSim); 3] {
        let two_topics = include_str!("../tests/fixtures/two_topics_four_aims.log");
        let storm_salt = include_str!("../tests/fixtures/storm_salt_first.log");
        let free_use = include_str!("../tests/fixtures/free_use_close.log");
        [
            (two_topics, Some(test_pack())),
            (storm_salt, Some(test_pack())),
            (free_use, None),
        ]
        .map(|(log, pack)| {
            let log = HomeLog::from_text(log).unwrap();
            let sim = home_with(home().data().clone(), log.setup.clone(), pack);
            (log, sim)
        })
    }

    /// At the dawn after the Weighing the gate opens before the next command is taken, though
    /// `sim.check` still allows that command. The hint then turns to the gate.
    fn gate_opens_before_a_command(sim: &HomeSim) -> bool {
        let mut copy = copy_of(sim);
        copy.apply_held(&[]);
        let opens = copy.ledger().prompts != sim.ledger().prompts;
        if opens {
            assert_eq!(next_step(&copy), NextStep::Answer(Prompt::AwaitResult));
        }
        opens
    }

    #[test]
    fn what_is_offered_holds_in_every_state_of_the_recorded_months() {
        for (log, mut sim) in recorded_months() {
            let mut last = None;
            replay_steps(&mut sim, &log, dawn_of(47), |_, sim| {
                let step = next_step(sim);
                // Where nothing happened, only the tick differs from the state before.
                if !sim.events().is_empty() || last.as_ref() != Some(&step) {
                    if !gate_opens_before_a_command(sim) {
                        assert_offer_holds(sim, &step);
                    }
                    last = Some(step);
                }
            });
            assert_eq!(last, Some(NextStep::BeginNextMonth));
        }
    }

    /// Whether a player gives this order without a card. No catch-all arm, so that a new action
    /// must be decided.
    fn needs_no_card(action: &HomeAction) -> bool {
        match action {
            HomeAction::Assign { .. }
            | HomeAction::BuildUse { .. }
            | HomeAction::PlaceShelf { .. } => true,
            // It only takes work away.
            HomeAction::Stop { .. } => false,
            HomeAction::Dismiss(_)
            | HomeAction::FileTender { .. }
            | HomeAction::GoToWeighing
            | HomeAction::RecordWeighing(_)
            | HomeAction::StartWeighing
            | HomeAction::CloseMonth
            | HomeAction::PickLead { .. }
            | HomeAction::AnswerEvent { .. }
            | HomeAction::NameQuietArea { .. }
            | HomeAction::ChooseTrial { .. } => false,
        }
    }

    #[test]
    fn nothing_is_open_only_where_the_rules_refuse_every_order() {
        let mut states_with_nothing_open = 0;
        for (log, mut sim) in recorded_months() {
            let orders = every_order(sim.data());
            let mut given = log.commands.iter().map(|command| &command.action);
            assert!(given.all(|action| orders.contains(action) == needs_no_card(action)));
            replay_steps(&mut sim, &log, dawn_of(47), |_, sim| {
                if let NextStep::LetTimeRun { open: None, .. } = next_step(sim) {
                    let allowed = orders.iter().find(|order| sim.check(order).is_ok());
                    assert_eq!(allowed, None, "tick {}", sim.tick());
                    states_with_nothing_open += 1;
                }
            });
        }
        assert!(states_with_nothing_open > 0);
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
            match obey(&sim, &step, |sim, card| answer(sim, card, battle)) {
                Some(action) => {
                    assert_offer_holds(&sim, &step);
                    act_accepted(&mut sim, action);
                    assert_ne!(next_step(&sim), step, "the hint stays once it is done");
                }
                None => sim.step(&[]),
            }
            assert!(!sim.events().iter().any(is_chosen_by_default), "{step:?}");
            if let NextStep::PutToWork { work: begun, .. } = step {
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
        // Two battles won alike: one brings the whole hold of 300 home, the other nothing. Both
        // light a lamp of 15 days, and once more, won at the Command Core, one of 30.
        let won = |reason| weighing_report(Some(Faction::Tidewardens), reason, 900, 450);
        let rich = close(Faction::Tidewardens);
        let poor = won(EndReason::Timeout);
        let rich_long = WeighingReport {
            reason: EndReason::CommandCore,
            ..rich.clone()
        };
        let poor_long = won(EndReason::CommandCore);
        let reached = |sim: HomeSim, battle: &WeighingReport| -> Vec<i64> {
            let (sim, _) = obeyed_to_the_close(sim, battle);
            let aims = sim.summary().unwrap().aims;
            aims.iter().map(|aim| aim.value).collect()
        };
        let by_battle = [&rich, &poor, &rich_long, &poor_long]
            .map(|battle| [home_with_the_pack(), home()].map(|sim| reached(sim, battle)));
        // Hearth, Guard, purse and question: with a card pack, and without one.
        let expected = [
            [[59, 60, 990, 1], [59, 60, 1_170, 0]],
            [[59, 60, 690, 1], [59, 60, 870, 0]],
            [[59, 60, 990, 1], [59, 60, 1_170, 0]],
            [[59, 60, 690, 1], [59, 60, 870, 0]],
        ];
        assert_eq!(by_battle, expected);
    }
}
