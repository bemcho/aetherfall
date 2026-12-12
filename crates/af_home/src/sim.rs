use crate::{
    command::{HomeAction, HomeCommand, HomeEvent, HomeRefusal, Prompt, answers},
    data::HomeData,
    ids::BenchId,
    jobs::{self, JobChoice},
    ledger::{Bench, DiscoveryState, HomeState, Ledger},
    time::{Day, DayPhase, HomeTick, day_of, phase_of, tick_of_day},
};
use af_sim::hash::Fnv64;
use serde::{Deserialize, Serialize};
use std::hash::{Hash, Hasher};

#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HomeSetup {
    pub age_seed: u64,
    pub fast_from_start: bool,
}
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct HomeSetupError {
    pub message: String,
}
impl std::fmt::Display for HomeSetupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for HomeSetupError {}
pub struct HomeSim {
    data: HomeData,
    setup: HomeSetup,
    state: HomeState,
    events: Vec<HomeEvent>,
}
impl HomeSim {
    pub fn new(data: HomeData, setup: &HomeSetup) -> Result<Self, HomeSetupError> {
        let ledger = Ledger {
            day: 1,
            fast_unlocked: setup.fast_from_start,
            prompts: vec![],
            aether: af_sim::fixed::aether(data.start.aether.into()),
            discoveries: data
                .tree
                .iter()
                .map(|entry| {
                    let state = if entry.kind == af_cards::tree::DiscoveryKind::Held {
                        DiscoveryState::Free
                    } else {
                        DiscoveryState::Open
                    };
                    (entry.id.clone(), state)
                })
                .collect(),
            benches: [0, 1].map(|id| Bench {
                id: BenchId(id),
                project: None,
                away: None,
            }),
            projects: Default::default(),
            next_project: 1,
            shelves: vec![],
            readied: Default::default(),
            nets_rounds: 0,
        };
        Ok(Self {
            data,
            setup: setup.clone(),
            state: HomeState { tick: 0, ledger },
            events: vec![],
        })
    }

    pub fn step(&mut self, commands: &[HomeCommand]) {
        self.events.clear();
        for command in commands {
            if command.tick == self.tick()
                && let Err(reason) = self.apply(&command.action)
            {
                self.events.push(HomeEvent::Refused { reason });
            }
        }
        if self.blocked() {
            return;
        }
        if tick_of_day(self.tick()) == 0 {
            self.begin_day();
        }
        if tick_of_day(self.tick()) == crate::time::DUSK_TICK {
            crate::purse::bank_at_dusk(&mut self.state, &self.data, &mut self.events);
            jobs::credit_at_dusk(&mut self.state, &self.data, &mut self.events);
            jobs::complete_at_dusk(&mut self.state, &self.data, &mut self.events);
        }
        self.state.tick += 1;
    }

    fn apply(&mut self, action: &HomeAction) -> Result<(), HomeRefusal> {
        self.check(action)?;
        match action {
            HomeAction::PlaceShelf { plot } => {
                crate::shelf::place(&mut self.state, &self.data, &mut self.events, *plot)?
            }
            HomeAction::Stop { bench } => jobs::stop(&mut self.state, &mut self.events, *bench),
            HomeAction::Dismiss(prompt) => self.state.ledger.prompts.retain(|p| p != prompt),
            HomeAction::Assign { bench, job } => jobs::assign(
                &mut self.state,
                &self.data,
                &mut self.events,
                *bench,
                job.clone(),
            )?,
        }
        Ok(())
    }
    fn begin_day(&mut self) {
        let day = self.day();
        self.state.ledger.day = day;
        self.events.push(HomeEvent::DayBegan { day });
        if day == 1 {
            self.state.ledger.prompts.push(Prompt::StartCard);
            self.events.push(HomeEvent::PromptOpened(Prompt::StartCard));
        }
        jobs::fixed_jobs_at_dawn(&mut self.state, &self.data, &mut self.events);
        jobs::trial_check_at_dawn(&mut self.state, &self.data, &mut self.events);
        crate::shelf::appear_at_dawn(&mut self.state, &self.data, &mut self.events);
    }
    pub fn offers(&self, bench: BenchId) -> Vec<JobChoice> {
        jobs::offers(&self.state, &self.data, bench)
    }
    pub fn check(&self, action: &HomeAction) -> Result<(), HomeRefusal> {
        if self.ledger().prompts.iter().any(|p| answers(action, p)) {
            Ok(())
        } else if self.blocked() {
            Err(HomeRefusal::Blocked)
        } else {
            match action {
                HomeAction::PlaceShelf { plot } => {
                    crate::shelf::check_place(&self.state, &self.data, *plot)
                }
                HomeAction::Stop { bench } => jobs::check_stop(&self.state, &self.data, *bench),
                HomeAction::Dismiss(_) => Err(HomeRefusal::NotOffered),
                HomeAction::Assign { bench, job } => {
                    jobs::check_assign(&self.state, &self.data, *bench, job)
                }
            }
        }
    }

    pub fn income_per_day(&self) -> af_sim::fixed::Aether60 {
        crate::purse::income_per_day(&self.state, &self.data)
    }
    #[cfg(test)]
    pub(crate) fn state_mut(&mut self) -> &mut HomeState {
        &mut self.state
    }
    pub fn tick(&self) -> HomeTick {
        self.state.tick
    }
    pub fn day(&self) -> Day {
        day_of(self.tick())
    }
    pub fn phase(&self) -> DayPhase {
        phase_of(self.tick())
    }
    pub fn ledger(&self) -> &Ledger {
        &self.state.ledger
    }
    pub fn data(&self) -> &HomeData {
        &self.data
    }
    pub fn setup(&self) -> &HomeSetup {
        &self.setup
    }
    pub fn events(&self) -> &[HomeEvent] {
        &self.events
    }
    pub fn blocked(&self) -> bool {
        self.ledger().prompts.iter().any(Prompt::blocks)
    }
    pub fn fast_allowed(&self) -> bool {
        self.ledger().fast_unlocked
    }
    pub fn state_hash(&self) -> u64 {
        let mut hash = Fnv64::default();
        self.state.hash(&mut hash);
        hash.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::ProjectId;
    use HomeEvent::*;
    use Prompt::*;
    fn home(fast_from_start: bool) -> HomeSim {
        HomeSim::new(
            HomeData::builtin().unwrap(),
            &HomeSetup {
                age_seed: 1,
                fast_from_start,
            },
        )
        .unwrap()
    }
    fn dismiss(tick: HomeTick, prompt: Prompt) -> HomeCommand {
        HomeCommand {
            tick,
            action: HomeAction::Dismiss(prompt),
        }
    }
    fn run(sim: &mut HomeSim, steps: u32) -> Vec<(HomeTick, HomeEvent)> {
        let mut events = vec![];
        for _ in 0..steps {
            let tick = sim.tick();
            if tick == 1 {
                sim.step(&[dismiss(1, StartCard)]);
            } else {
                sim.step(&[]);
            }
            events.extend(sim.events().iter().cloned().map(|e| (tick, e)));
        }
        events
    }
    #[test]
    fn a_new_home_starts_at_tick_0_on_day_1_at_dawn() {
        let sim = home(false);
        assert_eq!(
            (sim.tick(), sim.day(), sim.phase(), sim.ledger().day),
            (0, 1, DayPhase::Dawn, 1)
        );
        assert!(sim.ledger().prompts.is_empty());
        assert!(!sim.blocked());
    }
    #[test]
    fn the_start_card_opens_on_day_1_and_holds_the_clock_until_dismissed() {
        let mut sim = home(false);
        sim.step(&[]);
        assert_eq!(sim.events(), [DayBegan { day: 1 }, PromptOpened(StartCard)]);
        assert_eq!(sim.ledger().prompts, [StartCard]);
        assert!(sim.blocked());
        for _ in 0..10 {
            sim.step(&[]);
            assert_eq!(sim.tick(), 1);
            assert!(sim.events().is_empty());
        }
        sim.step(&[dismiss(1, Say)]);
        assert_eq!(
            sim.events(),
            [Refused {
                reason: HomeRefusal::Blocked
            }]
        );
        assert_eq!(sim.tick(), 1);
        sim.step(&[dismiss(1, StartCard)]);
        assert!(sim.events().is_empty());
        assert!(sim.ledger().prompts.is_empty());
        assert_eq!(sim.tick(), 2);
    }
    #[test]
    fn dismissing_the_start_card_at_tick_0_is_refused() {
        let mut sim = home(false);
        sim.step(&[dismiss(0, StartCard)]);
        assert_eq!(
            sim.events(),
            [
                Refused {
                    reason: HomeRefusal::NotOffered
                },
                DayBegan { day: 1 },
                PromptOpened(StartCard)
            ]
        );
        assert!(sim.blocked());
        assert_eq!(sim.tick(), 1);
    }
    #[test]
    fn commands_apply_only_at_their_tick_and_in_order() {
        let mut sim = home(false);
        sim.step(&[]);
        sim.step(&[
            dismiss(2, StartCard),
            dismiss(1, Say),
            dismiss(1, StartCard),
            dismiss(1, Say),
        ]);
        assert_eq!(
            sim.events(),
            [
                Refused {
                    reason: HomeRefusal::Blocked
                },
                Refused {
                    reason: HomeRefusal::NotOffered
                }
            ]
        );
        assert_eq!(sim.tick(), 2);
    }
    #[test]
    fn the_clock_raises_day_began_at_each_dawn() {
        assert_eq!(
            run(&mut home(false), 720),
            [
                (0, DayBegan { day: 1 }),
                (0, PromptOpened(StartCard)),
                (
                    180,
                    HomeEvent::Dusk {
                        banked: af_sim::fixed::aether(15)
                    }
                ),
                (
                    180,
                    HomeEvent::BenchDay {
                        bench: BenchId(1),
                        project: ProjectId(1)
                    }
                ),
                (240, DayBegan { day: 2 }),
                (
                    420,
                    HomeEvent::Dusk {
                        banked: af_sim::fixed::aether(15)
                    }
                ),
                (
                    420,
                    HomeEvent::BenchDay {
                        bench: BenchId(1),
                        project: ProjectId(1)
                    }
                ),
                (480, DayBegan { day: 3 }),
                (
                    660,
                    HomeEvent::Dusk {
                        banked: af_sim::fixed::aether(15)
                    }
                ),
                (
                    660,
                    HomeEvent::BenchDay {
                        bench: BenchId(1),
                        project: ProjectId(1)
                    }
                )
            ]
        );
    }
    #[test]
    fn the_date_turns_at_tick_240() {
        let mut sim = home(false);
        run(&mut sim, 240);
        assert_eq!(
            (sim.tick(), sim.day(), sim.phase(), sim.ledger().day),
            (240, 2, DayPhase::Dawn, 1)
        );
        sim.step(&[]);
        assert_eq!(sim.ledger().day, 2);
    }
    #[test]
    fn dismissing_a_prompt_that_is_not_open_is_refused_and_changes_nothing() {
        let mut a = home(false);
        let mut b = home(false);
        run(&mut a, 100);
        run(&mut b, 37);
        b.step(&[dismiss(37, Say)]);
        assert_eq!(
            b.events(),
            [Refused {
                reason: HomeRefusal::NotOffered
            }]
        );
        run(&mut b, 62);
        assert_eq!(a.state_hash(), b.state_hash());
    }
    #[test]
    fn home_debug_unlocks_3x_from_day_1() {
        assert!(home(true).fast_allowed());
        assert!(!home(false).fast_allowed());
    }
    #[test]
    fn two_homes_stepped_alike_hash_alike_and_the_setup_changes_the_hash() {
        let [a, b, c] = [false, false, true].map(|fast| {
            let mut sim = home(fast);
            run(&mut sim, 500);
            sim.state_hash()
        });
        assert_eq!(a, b);
        assert_ne!(a, c);
    }
    fn prompts() -> [Prompt; 10] {
        [
            StartCard,
            Tender,
            Call,
            AwaitResult,
            Say,
            Event { id: "test".into() },
            Leads {
                project: ProjectId(1),
            },
            Echo,
            FreeUse,
            Close,
        ]
    }
    #[test]
    fn exactly_six_prompts_block() {
        assert_eq!(
            prompts()
                .into_iter()
                .filter(Prompt::blocks)
                .collect::<Vec<_>>(),
            [
                StartCard,
                Call,
                AwaitResult,
                Say,
                Event { id: "test".into() },
                Close
            ]
        );
    }
    #[test]
    fn dismiss_answers_only_the_four_dismissable_prompts() {
        assert_eq!(
            prompts()
                .into_iter()
                .filter(|p| answers(&HomeAction::Dismiss(p.clone()), p))
                .collect::<Vec<_>>(),
            [
                StartCard,
                Say,
                Leads {
                    project: ProjectId(1)
                },
                Echo
            ]
        );
        assert!(!answers(&HomeAction::Dismiss(Say), &StartCard));
    }
    #[test]
    fn a_whole_month_steps_without_a_panic() {
        let mut sim = home(false);
        let events = run(&mut sim, 10800);
        assert_eq!(sim.day(), 46);
        assert_eq!(
            events
                .iter()
                .filter(|(_, e)| matches!(e, DayBegan { .. }))
                .count(),
            45
        );
    }
}
