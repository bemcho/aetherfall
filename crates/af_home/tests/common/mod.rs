//! A Month played by commands, each kept in a log that replays to the same home.

use af_cards::use_row::Area;
use af_home::{
    command::{HomeAction, HomeCommand, Prompt},
    events,
    ids::{BenchId, ProjectId},
    jobs::JobChoice,
    sim::HomeSim,
    testkit::{home, refusal, report, to_gate_logged},
    time::{HomeTick, dawn_of, tick_of_day},
    trace::HomeLog,
};
use af_sim::{ids::Faction, outcome::EndReason};

/// What the player picks together with an event's choice.
#[derive(Clone, Copy)]
pub enum Pick {
    Nothing,
    Bench(BenchId),
    /// The running project, Bench 1's if both Benches run one.
    FirstRunning,
}

/// A home at play, with no pack. At each dawn a free Bench takes a new job, until `stop_work`.
pub struct Script {
    pub sim: HomeSim,
    pub log: HomeLog,
    takes_new_jobs: bool,
}

impl Script {
    pub fn new() -> Self {
        let sim = home();
        let log = HomeLog::new(sim.data().hash(), None, sim.setup().clone());
        Self {
            sim,
            log,
            takes_new_jobs: true,
        }
    }

    /// Plays to day 16: `area` is Carried by the Tidewardens, so the covenant keeps its 30 rings,
    /// and Bench 1 readies the use `ready`.
    pub fn play_to_day16(&mut self, area: Area, ready: &str) {
        to_gate_logged(&mut self.sim, area, &mut self.log);
        let carried = report(
            Some(Faction::Tidewardens),
            EndReason::CommandCore,
            (600, 300),
            (0, 2),
            (1, 3),
            (180, 120),
        );
        self.act(HomeAction::RecordWeighing(carried));
        self.act(HomeAction::Dismiss(Prompt::Say));
        self.act(HomeAction::Assign {
            bench: BenchId(0),
            job: JobChoice::ReadyUse {
                use_id: ready.into(),
            },
        });
    }

    pub fn run_to(&mut self, tick: HomeTick) {
        while self.sim.tick() < tick {
            assert!(
                !self.sim.blocked(),
                "blocked at tick {}: {:?}",
                self.sim.tick(),
                self.sim.ledger().prompts
            );
            self.act_together(self.new_jobs());
        }
    }

    /// Runs to the card of event `id` and takes `choice` on it.
    pub fn answer(&mut self, id: &str, choice: &str, pick: Pick) {
        let event = events::event(self.sim.data(), id);
        let day = event.unwrap_or_else(|| panic!("no event {id:?}")).day;
        self.run_to(dawn_of(day) + 1);
        let (bench, project) = match pick {
            Pick::Nothing => (None, None),
            Pick::Bench(bench) => (Some(bench), None),
            Pick::FirstRunning => (None, Some(self.first_running())),
        };
        self.act(HomeAction::AnswerEvent {
            id: id.into(),
            choice: choice.into(),
            bench,
            project,
        });
    }

    /// Stops every running job; from here no Bench takes a new one.
    pub fn stop_work(&mut self) {
        self.takes_new_jobs = false;
        let benches = self.sim.ledger().benches;
        let at_work = benches.iter().filter(|bench| bench.project.is_some());
        self.act_together(
            at_work
                .map(|bench| HomeAction::Stop { bench: bench.id })
                .collect(),
        );
    }

    fn first_running(&self) -> ProjectId {
        let running = events::running_projects(self.sim.ledger());
        *running.first().expect("a project runs")
    }

    /// At a dawn, the first job its hall offers for each free Bench: Bench 2 always has the nets,
    /// and Bench 1 the uses still to ready, then nothing (owner decision R-HALL). The script
    /// leaves the second topic alone.
    fn new_jobs(&self) -> Vec<HomeAction> {
        if !self.takes_new_jobs || tick_of_day(self.sim.tick()) != 0 {
            return vec![];
        }
        let benches = self.sim.ledger().benches.iter().map(|bench| bench.id);
        benches
            .filter_map(|bench| {
                let mut offers = self.sim.offers(bench).into_iter();
                let job = offers.find(|job| !matches!(job, JobChoice::Research { .. }))?;
                Some(HomeAction::Assign { bench, job })
            })
            .collect()
    }

    fn act(&mut self, action: HomeAction) {
        self.act_together(vec![action]);
    }

    /// Steps once with `actions`, all at the current tick; none may be refused.
    fn act_together(&mut self, actions: Vec<HomeAction>) {
        let tick = self.sim.tick();
        let commands: Vec<HomeCommand> = actions
            .into_iter()
            .map(|action| HomeCommand { tick, action })
            .collect();
        self.sim.step(&commands);
        let refused = refusal(self.sim.events());
        assert_eq!(refused, None, "{commands:?} was refused");
        for command in commands {
            self.log.push(command);
        }
    }
}
