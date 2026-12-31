//! The one useful thing to do next, with its reason. It names a thing the rules allow now and never
//! does it. The first rule that fits wins.

use crate::{
    calendar::next_marked_day,
    command::{HomeAction, Prompt},
    covenant::UseButton,
    data::JobKind,
    docket::projected_end,
    ids::BenchId,
    jobs::{self, JobChoice},
    ledger::HomeState,
    sim::HomeSim,
    summary::Aim,
    time::{Day, dusk_of},
};
use af_cards::use_row::Measure;
use af_sim::fixed::{Aether60, aether};

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum NextStep {
    /// The Month is closed: read its summary and begin the next one.
    BeginNextMonth,
    /// The card holds the clock.
    Answer(Prompt),
    /// The card waits, and is settled without the player at the dawn of `settled_on`.
    LookAt { card: Prompt, settled_on: Day },
    PutToWork {
        bench: BenchId,
        job: JobChoice,
        price: Aether60,
        reason: WorkReason,
    },
    BuildUse {
        use_id: String,
        price: Aether60,
        reason: ShortAim,
    },
    /// Nothing waits before `until`; `None` on the Month's last day.
    LetTimeRun { until: Option<Day> },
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

/// The Aim that a use brings nearer, the points it lacks and the points the use gives.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ShortAim {
    pub aim: Aim,
    pub lacks: i32,
    pub gains: i32,
}

/// The jobs worth naming, the best first.
const WORK_IN_ORDER: [JobKind; 3] = [
    JobKind::Research,
    JobKind::AskQuestion,
    JobKind::MendingNets,
];

pub fn next_step(sim: &HomeSim) -> NextStep {
    if sim.ledger().closed {
        return NextStep::BeginNextMonth;
    }
    card_that_holds_the_clock(sim)
        .or_else(|| card_that_waits(sim))
        .or_else(|| work_for_a_free_bench(sim))
        .or_else(|| use_worth_building(sim))
        .unwrap_or_else(|| NextStep::LetTimeRun {
            until: next_marked_day(&sim.docket()),
        })
}

/// The first in the order they opened: a quiet Say opens before the close, which waits for it.
fn card_that_holds_the_clock(sim: &HomeSim) -> Option<NextStep> {
    let mut cards = sim.ledger().prompts.iter();
    cards
        .find(|card| card.blocks())
        .cloned()
        .map(NextStep::Answer)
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

fn work_for_a_free_bench(sim: &HomeSim) -> Option<NextStep> {
    WORK_IN_ORDER.into_iter().find_map(|kind| {
        let benches = sim.ledger().benches.iter();
        benches
            .flat_map(|bench| sim.offers(bench.id).into_iter().map(|job| (bench.id, job)))
            .filter(|(_, job)| job.kind() == kind)
            .find(|(bench, job)| can_begin(sim, *bench, job) && ends_in_the_month(sim, *bench, job))
            .and_then(|(bench, job)| put_to_work(sim, bench, job))
    })
}

fn can_begin(sim: &HomeSim, bench: BenchId, job: &JobChoice) -> bool {
    let assign = HomeAction::Assign {
        bench,
        job: job.clone(),
    };
    sim.check(&assign).is_ok()
}

/// Begins the job in a copy of the home and reads its end as the Docket would.
fn ends_in_the_month(sim: &HomeSim, bench: BenchId, job: &JobChoice) -> bool {
    let data = sim.data();
    let mut begun = HomeState {
        tick: sim.tick(),
        ledger: sim.ledger().clone(),
    };
    let assigned = jobs::assign(&mut begun, data, &mut vec![], bench, job.clone());
    let project = begun.ledger.benches[usize::from(bench.0)].project;
    assigned.is_ok()
        && project
            .and_then(|project| projected_end(&begun, data, project))
            .is_some_and(|end| end <= data.clock.month_days)
}

fn put_to_work(sim: &HomeSim, bench: BenchId, job: JobChoice) -> Option<NextStep> {
    Some(NextStep::PutToWork {
        bench,
        price: sim.price(&job),
        reason: reason_for(sim, &job)?,
        job,
    })
}

/// `None` for a use to ready: it is the player's plan, and no Aim asks for it.
fn reason_for(sim: &HomeSim, job: &JobChoice) -> Option<WorkReason> {
    match job {
        JobChoice::Research { .. } => Some(WorkReason::NewFinding),
        JobChoice::AskQuestion { .. } => Some(WorkReason::QuestionAim),
        JobChoice::MendingNets => Some(WorkReason::NetsPay {
            aether: aether(sim.data().jobs.mending_nets.pays_aether.into()),
        }),
        JobChoice::ReadyUse { .. } => None,
    }
}

/// The buttons stand only once the lamp is out.
fn use_worth_building(sim: &HomeSim) -> Option<NextStep> {
    let buttons = sim.buttons().into_iter();
    buttons
        .filter(|button| can_build(sim, button) && leaves_the_purse_aim_in_reach(sim, button))
        .find_map(|button| {
            Some(NextStep::BuildUse {
                reason: short_aim_helped_by(sim, &button)?,
                use_id: button.use_id,
                price: button.price,
            })
        })
}

fn can_build(sim: &HomeSim, button: &UseButton) -> bool {
    let build = HomeAction::BuildUse {
        use_id: button.use_id.clone(),
    };
    sim.check(&build).is_ok()
}

/// Whether the purse still comes to its Aim: less the price, plus today's income with what the use
/// changes of it, at every dusk left.
fn leaves_the_purse_aim_in_reach(sim: &HomeSim, button: &UseButton) -> bool {
    let daily = sim.income_per_day() + aether(button.effect.glean_per_day.into());
    let to_come: Aether60 = (1..=sim.data().clock.month_days)
        .filter(|day| dusk_of(*day) >= sim.tick())
        .map(|_| daily)
        .sum();
    sim.ledger().aether - button.price + to_come >= aether(sim.purse_target())
}

/// The first Aim below its mark that the use helps; `None` as well for a use that takes from the
/// player an Aim that is met.
fn short_aim_helped_by(sim: &HomeSim, button: &UseButton) -> Option<ShortAim> {
    let moved = || {
        let measures = button.effect.measures.iter();
        measures.filter_map(|(measure, delta)| Some((aim_on(sim, *measure)?, *delta)))
    };
    let loses_an_aim =
        moved().any(|((_, lacks), delta)| lacks <= 0 && lacks.saturating_sub(delta) > 0);
    if loses_an_aim {
        return None;
    }
    moved().find_map(|((aim, lacks), gains)| {
        (lacks > 0 && gains > 0).then_some(ShortAim { aim, lacks, gains })
    })
}

/// The Aim set on `measure` and the points it lacks today, 0 or less once it is met.
fn aim_on(sim: &HomeSim, measure: Measure) -> Option<(Aim, i32)> {
    let aims = &sim.data().aims;
    let measures = &sim.ledger().measures;
    match measure {
        Measure::Hearth => Some((Aim::Hearth, aims.hearth - measures.hearth)),
        Measure::Guard => Some((Aim::Guard, aims.guard - measures.guard)),
        Measure::Accord | Measure::Learning | Measure::Share | Measure::Ground => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        covenant::quiet_options,
        ids::ProjectId,
        ledger::{DiscoveryState, TrialManner},
        measures::Measures,
        testkit::{
            act_accepted, close, dismiss_start_card, home, home_with, quiet_answer,
            run_quietly_to_tick, start_day1, state_of, to_covenant, with_purse,
        },
        time::dawn_of,
        trace::{HomeLog, replay_steps},
    };
    use af_cards::{pack::SlicePack, testkit::test_pack, use_row::Area};
    use af_sim::ids::Faction;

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
        let ask = JobChoice::AskQuestion {
            tag: "weather".into(),
        };
        act_accepted(&mut sim, assign(BENCH_1, ask));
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
        let expected = NextStep::PutToWork {
            bench: BENCH_1,
            job: research("PLA-2c"),
            price: aether(200),
            reason: WorkReason::NewFinding,
        };
        assert_eq!(next_step(&sim), expected);
    }

    #[test]
    fn without_research_left_the_question_comes_next_for_its_aim() {
        let mut sim = covenant_month_at(home_with_the_pack(), 17);
        let discoveries = &mut sim.state_mut().ledger.discoveries;
        discoveries.insert("PLA-2d".into(), DiscoveryState::Free);
        let expected = NextStep::PutToWork {
            bench: BENCH_1,
            job: JobChoice::AskQuestion {
                tag: "weather".into(),
            },
            price: aether(200),
            reason: WorkReason::QuestionAim,
        };
        assert_eq!(next_step(&sim), expected);
    }

    fn mend_the_nets() -> NextStep {
        NextStep::PutToWork {
            bench: BENCH_2,
            job: JobChoice::MendingNets,
            price: 0,
            reason: WorkReason::NetsPay { aether: aether(60) },
        }
    }

    #[test]
    fn a_purse_too_small_for_research_leaves_the_nets_for_their_pay() {
        let sim = with_purse(&covenant_month_at(home(), 21), aether(200) - 1);
        assert_eq!(next_step(&sim), mend_the_nets());
    }

    #[test]
    fn a_job_that_ends_after_the_month_is_not_offered() {
        // Season Tables stands, so the nets take 8 bench-days: from day 38 they end on day 45.
        let last_chance = with_purse(&covenant_month_at(home(), 38), 0);
        assert_eq!(next_step(&last_chance), mend_the_nets());
        let too_late = with_purse(&covenant_month_at(home(), 39), 0);
        assert!(too_late.offers(BENCH_2).contains(&JobChoice::MendingNets));
        assert!(!matches!(next_step(&too_late), NextStep::PutToWork { .. }));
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

    fn build(use_id: &str, aim: Aim) -> NextStep {
        NextStep::BuildUse {
            use_id: use_id.into(),
            price: aether(100),
            reason: ShortAim {
                aim,
                lacks: 1,
                gains: 1,
            },
        }
    }

    #[test]
    fn a_use_that_helps_a_short_aim_is_built_for_it() {
        let hearth_short = lamp_out_with(57, 61, aether(800));
        let expected = build("PLA-2c.People", Aim::Hearth);
        assert_eq!(next_step(&hearth_short), expected);
        let guard_short = lamp_out_with(59, 59, aether(800));
        let expected = build("PLA-2c.Planet", Aim::Guard);
        assert_eq!(next_step(&guard_short), expected);
    }

    #[test]
    fn a_use_is_built_only_while_the_purse_aim_stays_in_reach() {
        // The Season Board gleans 3: 630 - 100 + 15 x 18 = 800.
        let enough = lamp_out_with(57, 61, aether(630));
        let expected = build("PLA-2c.People", Aim::Hearth);
        assert_eq!(next_step(&enough), expected);
        let too_little = lamp_out_with(57, 61, aether(630) - 1);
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

    fn dusks_left(sim: &HomeSim) -> i64 {
        let days = 1..=sim.data().clock.month_days;
        i64::try_from(days.filter(|day| dusk_of(*day) >= sim.tick()).count()).unwrap()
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
                assert!(!sim.blocked() && sim.ledger().prompts.contains(card));
                assert!(*settled_on > sim.ledger().day);
            }
            NextStep::PutToWork {
                bench, job, price, ..
            } => {
                assert_eq!(*price, sim.price(job));
                assert!(*price <= purse);
                let begun = after(sim, assign(*bench, job.clone()));
                assert_eq!(purse - begun.ledger().aether, *price);
                assert!(end_of_work_on(&begun, *bench) <= sim.data().clock.month_days);
            }
            NextStep::BuildUse { use_id, price, .. } => {
                let built = after(
                    sim,
                    HomeAction::BuildUse {
                        use_id: use_id.clone(),
                    },
                );
                assert_eq!(purse - built.ledger().aether, *price);
                let at_the_close =
                    built.ledger().aether + built.income_per_day() * dusks_left(&built);
                assert!(at_the_close >= aether(sim.purse_target()));
            }
            NextStep::LetTimeRun { until } => {
                assert!(!sim.blocked());
                assert!(until.is_none_or(|day| day >= sim.day()));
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
    fn obey(sim: &HomeSim, step: &NextStep) -> Option<HomeAction> {
        match step {
            NextStep::BeginNextMonth | NextStep::LetTimeRun { .. } => None,
            NextStep::PutToWork { bench, job, .. } => Some(assign(*bench, job.clone())),
            NextStep::BuildUse { use_id, .. } => Some(HomeAction::BuildUse {
                use_id: use_id.clone(),
            }),
            NextStep::Answer(card) | NextStep::LookAt { card, .. } => Some(answer(sim, card)),
        }
    }

    fn answer(sim: &HomeSim, card: &Prompt) -> HomeAction {
        match card {
            Prompt::Tender => HomeAction::FileTender {
                area: Area::Science,
            },
            Prompt::Call => HomeAction::GoToWeighing,
            Prompt::AwaitResult => HomeAction::RecordWeighing(close(Faction::Tidewardens)),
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

    #[test]
    fn a_month_that_follows_every_hint_never_meets_a_refusal_and_closes() {
        let mut sim = home_with_the_pack();
        let mut work = vec![];
        while !sim.ledger().closed {
            let step = next_step(&sim);
            match obey(&sim, &step) {
                Some(action) => {
                    assert_offer_holds(&sim, &step);
                    act_accepted(&mut sim, action);
                    assert_ne!(next_step(&sim), step, "the hint stays once it is done");
                }
                None => sim.step(&[]),
            }
            if let NextStep::PutToWork { job, .. } = step {
                work.push(job.kind());
            }
        }
        assert_eq!(next_step(&sim), NextStep::BeginNextMonth);
        assert!(WORK_IN_ORDER.iter().all(|kind| work.contains(kind)));
    }
}
