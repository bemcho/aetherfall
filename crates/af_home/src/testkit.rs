use crate::{
    command::{HomeAction, HomeCommand, HomeEvent, HomeRefusal, Prompt},
    data::HomeData,
    events,
    ids::{BenchId, PerFaction, PlotId},
    jobs::JobChoice,
    ledger::{Away, AwayReason, HomeState, Ledger},
    measures::{BuildFrom, Cause, CauseLine, Measures, TrustReason},
    schedule::Schedule,
    sim::{HomeSetup, HomeSim},
    time::{Day, HomeTick, TICKS_PER_DAY, dawn_of, dusk_of},
    trace::{HomeLog, replay_steps, run_to_block},
    weighing::WeighingReport,
};
use af_cards::{
    pack::SlicePack,
    use_row::{Area, Measure},
};
use af_sim::{fixed::Aether60, ids::Faction, outcome::EndReason};

/// A finished match with the given outcome and Standing, and zero report counters.
pub fn weighing_report(
    winner: Option<Faction>,
    reason: EndReason,
    tidewardens_standing: i32,
    ironcrown_standing: i32,
) -> WeighingReport {
    let standing = (tidewardens_standing, ironcrown_standing);
    report(winner, reason, standing, (0, 0), (0, 0), (0, 0))
}

/// A finished match's report; each pair is (Tidewardens, Ironcrown) (HA 3.19).
pub fn report(
    winner: Option<Faction>,
    reason: EndReason,
    standing: (i32, i32),
    anchors: (u16, u16),
    hands: (u16, u16),
    bell: (i32, i32),
) -> WeighingReport {
    WeighingReport {
        winner,
        reason,
        end_tick: 10,
        standing: per_faction(standing),
        anchors_destroyed: per_faction(anchors),
        hands_lost: per_faction(hands),
        aether_at_bell: per_faction(bell),
    }
}

// The four reports of M13's Say matrix (plan Task 8, HA 3.19), defined once so every M13
// test reads the same values. They are explicit test reports: never use them on a live path
// in place of a real match's report (todo-new.md, "M12 deferred battle scope").

/// Report A: a Tidewarden win at the Command Core.
pub fn report_a() -> WeighingReport {
    report(
        Some(Faction::Tidewardens),
        EndReason::CommandCore,
        (1050, 450),
        (3, 2),
        (2, 3),
        (410, 380),
    )
}

/// Report B: an Ironcrown win at the Command Core; the Tidewardens destroyed 5 anchors.
pub fn report_b() -> WeighingReport {
    report(
        Some(Faction::Ironcrown),
        EndReason::CommandCore,
        (450, 1050),
        (5, 3),
        (4, 1),
        (250, 500),
    )
}

/// Report C: an Ironcrown win on Timeout with the Tidewardens above half, a Weighed close.
pub fn report_c() -> WeighingReport {
    report(
        Some(Faction::Ironcrown),
        EndReason::Timeout,
        (600, 1050),
        (2, 4),
        (1, 1),
        (300, 300),
    )
}

/// Report D: a draw on Timeout.
pub fn report_d() -> WeighingReport {
    report(
        None,
        EndReason::Timeout,
        (900, 900),
        (4, 4),
        (0, 0),
        (120, 90),
    )
}

/// A win at the Command Core for `winner`: Carried (HA 3.19).
pub fn carried(winner: Faction) -> WeighingReport {
    report(
        Some(winner),
        EndReason::CommandCore,
        (1050, 450),
        (3, 2),
        (2, 3),
        (250, 300),
    )
}

/// A win on Timeout for `winner` with the loser at half the winner's Standing: Weighed close
/// (450 x 2 >= 900; HA 3.19).
pub fn close(winner: Faction) -> WeighingReport {
    report(
        Some(winner),
        EndReason::Timeout,
        (900, 450),
        (3, 2),
        (2, 3),
        (410, 200),
    )
}

fn per_faction<T>((tidewardens, ironcrown): (T, T)) -> PerFaction<T> {
    PerFaction {
        tidewardens,
        ironcrown,
    }
}

/// The last tick the `say_*` fixtures hash: the Say at the dawn of day 16 and the two burns of
/// days 17 and 18 (`dawn_of(18) + 60`).
pub const SAY_FIXTURE_UNTIL: HomeTick = 4_140;

/// A home held at the Weighing gate: Long Count proved and `area` filed at the dusk of day 10,
/// the Call answered on day 15 and the clock stopped at the dawn of day 16 (HA 3.19).
pub fn to_gate(sim: &mut HomeSim, area: Area) {
    let mut throwaway = HomeLog::new(sim.data().hash(), None, sim.setup().clone());
    to_gate_logged(sim, area, &mut throwaway);
}

/// `to_gate`, pushing every command it applies on `log`, so the log replays to the gate.
pub fn to_gate_logged(sim: &mut HomeSim, area: Area, log: &mut HomeLog) {
    sim.step(&[]);
    step_logged(sim, log, &day_one_commands());
    assert_eq!(sim.tick(), 2);
    run_to_tick(sim, dusk_of(10) + 1);
    act_logged(sim, log, HomeAction::FileTender { area });
    run_to_block(sim, TICKS_PER_DAY * 5);
    act_logged(sim, log, HomeAction::GoToWeighing);
    run_to_block(sim, TICKS_PER_DAY);
    assert_eq!(
        sim.ledger().prompts,
        [Prompt::AwaitResult],
        "not at the gate"
    );
}

/// A home on day 16 with a covenant: `to_gate` for `area`, the match recorded as `report` and
/// the Say dismissed, so the clock runs again (HA 3.19).
pub fn to_covenant(sim: &mut HomeSim, area: Area, report: WeighingReport) {
    to_gate(sim, area);
    act_accepted(sim, HomeAction::RecordWeighing(report));
    act_accepted(sim, HomeAction::Dismiss(Prompt::Say));
}

/// Runs to the close, answering each event card with `quiet_answer`, and panics unless "Close the
/// Month" is open there.
pub fn run_to_close(sim: &mut HomeSim) {
    run_on_to_close(sim, |_| {});
}

/// `run_to_close`, pushing every answer on `log`, so the log replays to the close.
pub fn run_to_close_logged(sim: &mut HomeSim, log: &mut HomeLog) {
    run_on_to_close(sim, |answer| log.push(answer));
}

fn run_on_to_close(sim: &mut HomeSim, answered: impl FnMut(HomeCommand)) {
    let close_dawn = dawn_of(sim.data().clock.month_days + 1);
    run_answering(sim, close_dawn + 1, answered);
    assert!(
        sim.ledger().prompts.contains(&Prompt::Close),
        "home blocked at tick {} before the close: {:?}",
        sim.tick(),
        sim.ledger().prompts
    );
}

/// Plays the Month of `sim`, not begun yet, to its close: `discovery` is researched and Carried for
/// `area` by the Tidewardens, each event card gets its `quiet_answer`, and nothing else is done.
pub fn play_a_month(sim: &mut HomeSim, discovery: &str, area: Area) {
    research_on_day_one(sim, discovery);
    weigh_the_finding(sim, area);
    run_to_close(sim);
    act_accepted(sim, HomeAction::CloseMonth);
}

/// Puts `discovery` on Bench 1 on day 1 of a Month not begun yet.
pub fn research_on_day_one(sim: &mut HomeSim, discovery: &str) {
    dismiss_start_card(sim);
    let job = JobChoice::Research {
        discovery: discovery.into(),
    };
    let bench = BenchId(0);
    act_accepted(sim, HomeAction::Assign { bench, job });
}

/// Files the finding under research for `area` once it is proved, wins its Weighing and puts the
/// Say away: day 16, the clock running.
pub fn weigh_the_finding(sim: &mut HomeSim, area: Area) {
    run_quietly_to_prompt(sim, &Prompt::Tender);
    act_accepted(sim, HomeAction::FileTender { area });
    run_quietly_to_prompt(sim, &Prompt::Call);
    act_accepted(sim, HomeAction::GoToWeighing);
    run_quietly_to_prompt(sim, &Prompt::AwaitResult);
    let won = carried(Faction::Tidewardens);
    act_accepted(sim, HomeAction::RecordWeighing(won));
    act_accepted(sim, HomeAction::Dismiss(Prompt::Say));
}

/// Runs until `prompt` is open, giving each event card its `quiet_answer`.
fn run_quietly_to_prompt(sim: &mut HomeSim, prompt: &Prompt) {
    while !sim.ledger().prompts.contains(prompt) {
        if answer_quietly(sim).is_none() {
            assert_the_clock_runs(sim);
            sim.step(&[]);
        }
    }
}

/// The Month after `closed`, not begun yet, on its data, seed and pack.
pub fn month_after(closed: &HomeSim) -> HomeSim {
    let setup = HomeSetup {
        carried: closed.carried_over().expect("a closed Month"),
        ..HomeSetup::first_month(closed.setup().age_seed)
    };
    home_with(closed.data().clone(), setup, closed.pack().cloned())
}

/// The same home with `aether` in the purse, reloaded through its save on its own pack (HA 3.19).
pub fn with_purse(sim: &HomeSim, aether: Aether60) -> HomeSim {
    reloaded_with(sim, |ledger| ledger.aether = aether)
}

/// Writes the measures with no cause line and no event, for tests and staging only (HA 3.19).
pub fn set_measures(sim: &mut HomeSim, measures: Measures) {
    *sim = reloaded_with(sim, |ledger| ledger.measures = measures);
}

/// The same home reloaded through its save on its own pack, its ledger changed by `edit`.
fn reloaded_with(sim: &HomeSim, edit: impl FnOnce(&mut Ledger)) -> HomeSim {
    let mut save = sim.save();
    edit(&mut save.state.ledger);
    HomeSim::from_save(sim.data().clone(), save, sim.pack().cloned())
        .unwrap_or_else(|e| panic!("{e}"))
}

/// Replays `log` on the builtin data as `run_log` does, keeping each event with the tick of the
/// step that raised it (HA 3.19).
pub fn replay_events(log: &HomeLog, until: HomeTick) -> (HomeSim, Vec<(HomeTick, HomeEvent)>) {
    let mut sim = home_with(HomeData::builtin().unwrap(), log.setup.clone(), None);
    let mut events = vec![];
    replay_steps(&mut sim, log, until, |before, sim| {
        events.extend(sim.events().iter().map(|event| (before, event.clone())));
    });
    (sim, events)
}

/// The free-use button of `use_id` (HA 3.19).
pub fn build(use_id: &str) -> HomeAction {
    HomeAction::BuildUse {
        use_id: use_id.into(),
    }
}

/// Whether the step at `tick` raised `event`.
pub fn at(events: &[(HomeTick, HomeEvent)], tick: HomeTick, event: &HomeEvent) -> bool {
    events.contains(&(tick, event.clone()))
}

/// The "quiet" answer to the open event card, for tests that are not about events; `None` with no
/// card open. The five of a first Month cost 120 Aether in all, and give Old script's 2 bench-days to
/// the oldest running project; Hearth and Guard are what they were by day 40 (V2 L1570 to L1576; HA
/// 3.19). No event's quiet answer sends a Bench away.
pub fn quiet_answer(sim: &HomeSim) -> Option<HomeAction> {
    let ledger = sim.ledger();
    let id = ledger.prompts.iter().find_map(|prompt| match prompt {
        Prompt::Event { id } => Some(id),
        _ => None,
    })?;
    let (choice, project) = match id.as_str() {
        "proof-hall-failure" => ("pay", None),
        "fever-on-a-terrace" => ("courier", None),
        "mist-net-tear" => ("leave", None),
        "lantern-bloom" => ("pass", None),
        "old-script-found" => ("give", events::running_projects(ledger).into_iter().min()),
        "cutter-race" => ("watch", None),
        "high-storm" => ("wait", None),
        "crowded-lift" => ("queue", None),
        "chime-adrift" => ("leave", None),
        "cracked-arcade" => ("leave", None),
        "bumper-harvest" => ("share", None),
        "the-long-night" => ("oil", None),
        unknown => panic!("no quiet answer to event {unknown:?}"),
    };
    Some(HomeAction::AnswerEvent {
        id: id.clone(),
        choice: choice.to_owned(),
        bench: None,
        project,
    })
}

/// Gives the open event card its `quiet_answer` at the held tick, so the clock runs on from there,
/// and returns the command; `None` with no card open.
pub fn answer_quietly(sim: &mut HomeSim) -> Option<HomeCommand> {
    let command = HomeCommand {
        tick: sim.tick(),
        action: quiet_answer(sim)?,
    };
    sim.apply_held(std::slice::from_ref(&command));
    let refused = refusal(sim.events());
    assert_eq!(refused, None, "the quiet {command:?} was refused");
    Some(command)
}

/// As `run_to_tick`, giving each event card its `quiet_answer`: no card is open at the end.
pub fn run_quietly_to_tick(sim: &mut HomeSim, tick: HomeTick) {
    run_on_to_tick(sim, tick, |_| {});
}

/// `run_quietly_to_tick`, pushing every answer on `log`.
pub fn run_quietly_to_tick_logged(sim: &mut HomeSim, log: &mut HomeLog, tick: HomeTick) {
    run_on_to_tick(sim, tick, |answer| log.push(answer));
}

pub fn run_quietly_to_dawn(sim: &mut HomeSim, day: Day) {
    run_quietly_to_tick(sim, dawn_of(day));
}

fn run_on_to_tick(sim: &mut HomeSim, tick: HomeTick, answered: impl FnMut(HomeCommand)) {
    run_answering(sim, tick, answered);
    if sim.tick() < tick {
        assert_the_clock_runs(sim);
    }
}

/// Steps to `tick`, handing each event card's quiet answer to `answered`. Any other prompt that
/// holds the clock ends it early, as a closed Month does.
fn run_answering(sim: &mut HomeSim, tick: HomeTick, mut answered: impl FnMut(HomeCommand)) {
    loop {
        while let Some(answer) = answer_quietly(sim) {
            answered(answer);
        }
        if sim.tick() >= tick || sim.blocked() || sim.ledger().closed {
            return;
        }
        sim.step(&[]);
    }
}

/// Opens the card of event `id` now, for tests that need a card off its day (HA 3.19).
pub fn open_event(sim: &mut HomeSim, id: &str) {
    sim.open_event(id);
}

/// Steps `action` at the current tick and asserts it was accepted.
pub fn act_accepted(sim: &mut HomeSim, action: HomeAction) {
    let tick = sim.tick();
    let refused = refusal(&act(sim, action.clone()));
    assert_eq!(refused, None, "{action:?} was refused at tick {tick}");
}

/// Steps `action` at the current tick, asserts it was accepted and pushes it on `log`.
pub fn act_logged(sim: &mut HomeSim, log: &mut HomeLog, action: HomeAction) {
    let command = HomeCommand {
        tick: sim.tick(),
        action,
    };
    step_logged(sim, log, &[command]);
}

/// Steps `commands`, asserts none was refused and pushes them on `log`.
fn step_logged(sim: &mut HomeSim, log: &mut HomeLog, commands: &[HomeCommand]) {
    let tick = sim.tick();
    sim.step(commands);
    let refused = refusal(sim.events());
    assert_eq!(refused, None, "{commands:?} was refused at tick {tick}");
    for command in commands {
        log.push(command.clone());
    }
}

/// A Tidewarden timeout win with different storm losses for the two factions.
pub fn weighing_report_with_storm_losses() -> WeighingReport {
    WeighingReport {
        hands_lost: PerFaction {
            tidewardens: 2,
            ironcrown: 3,
        },
        ..weighing_report(Some(Faction::Tidewardens), EndReason::Timeout, 1050, 450)
    }
}

pub fn home() -> HomeSim {
    home_with(
        HomeData::builtin().unwrap(),
        HomeSetup::first_month(1),
        None,
    )
}
pub fn home_with(data: HomeData, setup: HomeSetup, pack: Option<SlicePack>) -> HomeSim {
    HomeSim::new(data, &setup, pack).unwrap()
}
/// A home standing at `state`, with no pack: a bare state has no sim to take one from.
pub fn from_state(data: HomeData, setup: HomeSetup, state: HomeState) -> HomeSim {
    let schedule = Schedule::of_month(&setup, &data).unwrap();
    HomeSim::from_state(data, setup, state, None, schedule)
}
pub fn state_of(sim: &HomeSim) -> HomeState {
    HomeState {
        tick: sim.tick(),
        ledger: sim.ledger().clone(),
    }
}
pub fn act(sim: &mut HomeSim, action: HomeAction) -> Vec<HomeEvent> {
    sim.step(&[HomeCommand {
        tick: sim.tick(),
        action,
    }]);
    sim.events().to_vec()
}
pub fn act_nothing(sim: &mut HomeSim) -> Vec<HomeEvent> {
    sim.step(&[]);
    sim.events().to_vec()
}
pub fn dismiss_start_card(sim: &mut HomeSim) {
    sim.step(&[]);
    act(sim, HomeAction::Dismiss(Prompt::StartCard));
    assert_eq!(sim.tick(), 2);
}
/// Steps with no commands to `tick`; panics at a blocking prompt or a closed Month, whose tick
/// never moves again.
pub fn run_to_tick(sim: &mut HomeSim, tick: HomeTick) {
    while sim.tick() < tick {
        assert_the_clock_runs(sim);
        sim.step(&[]);
    }
}
fn assert_the_clock_runs(sim: &HomeSim) {
    assert!(!sim.ledger().closed, "month closed at tick {}", sim.tick());
    assert!(
        !sim.blocked(),
        "home blocked at tick {}: {:?}",
        sim.tick(),
        sim.ledger().prompts
    );
}
pub fn run_to_dawn(sim: &mut HomeSim, day: Day) {
    run_to_tick(sim, dawn_of(day));
}
pub fn refusal(events: &[HomeEvent]) -> Option<HomeRefusal> {
    events.iter().find_map(|e| match e {
        HomeEvent::Refused { reason } => Some(*reason),
        _ => None,
    })
}
pub fn start_day1(sim: &mut HomeSim) {
    sim.step(&[]);
    sim.step(&day_one_commands());
    assert_eq!(sim.tick(), 2);
    assert_eq!(refusal(sim.events()), None);
}

/// The Start card dismissed and Long Count put on Bench 1, on the tick the card is open.
fn day_one_commands() -> [HomeCommand; 2] {
    let tick = 1;
    [
        HomeCommand {
            tick,
            action: HomeAction::Dismiss(Prompt::StartCard),
        },
        HomeCommand {
            tick,
            action: HomeAction::Assign {
                bench: BenchId(0),
                job: JobChoice::Research {
                    discovery: "PLA-2c".into(),
                },
            },
        },
    ]
}

/// The home states the HUD tests and the board walk start from. The save format is M13's, so
/// these are testkit states (Addition A11); later milestones add states.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Staged {
    DayOneWork,
    ShelfDayEight,
    ProvedDayTwelve,
    EditedBoard,
    /// M13: the Say on day 16 for People, won by the Tidewardens (report A), two rings burned.
    SayPeople,
}

impl Staged {
    pub const ALL: [Staged; 5] = [
        Staged::DayOneWork,
        Staged::ShelfDayEight,
        Staged::ProvedDayTwelve,
        Staged::EditedBoard,
        Staged::SayPeople,
    ];
}

/// A home standing in the staged state `which`.
pub fn staged(which: Staged) -> HomeSim {
    match play(which) {
        Some(played) => played.sim,
        None => edited_board(),
    }
}

/// The commands that play a home into the staged state `which`: `Some` for the played states,
/// `None` for an edited one.
pub fn staged_log(which: Staged) -> Option<HomeLog> {
    play(which).map(|played| played.log)
}

/// A home that has been played, with the commands that played it. Every command goes through
/// `step`, so the log cannot differ from the state.
struct Played {
    sim: HomeSim,
    log: HomeLog,
}

impl Played {
    fn new_home() -> Self {
        let sim = home();
        let log = HomeLog::new(sim.data().hash(), None, sim.setup().clone());
        Self { sim, log }
    }

    fn started_on_day_one() -> Self {
        let mut played = Self::new_home();
        played.sim.step(&[]);
        step_logged(&mut played.sim, &mut played.log, &day_one_commands());
        played
    }

    fn at_gate(area: Area) -> Self {
        let mut played = Self::new_home();
        to_gate_logged(&mut played.sim, area, &mut played.log);
        played
    }

    fn then_act(mut self, action: HomeAction) -> Self {
        act_logged(&mut self.sim, &mut self.log, action);
        self
    }

    fn then_run_to(mut self, tick: HomeTick) -> Self {
        run_to_tick(&mut self.sim, tick);
        self
    }
}

fn play(which: Staged) -> Option<Played> {
    match which {
        Staged::DayOneWork => Some(day_one_work()),
        Staged::ShelfDayEight => Some(shelf_day_eight()),
        Staged::ProvedDayTwelve => Some(proved_day_twelve()),
        Staged::EditedBoard => None,
        Staged::SayPeople => Some(say_people()),
    }
}

fn day_one_work() -> Played {
    Played::started_on_day_one().then_run_to(work_of(1))
}

fn shelf_day_eight() -> Played {
    Played::started_on_day_one()
        .then_act(HomeAction::PlaceShelf { plot: PlotId(0) })
        .then_run_to(commons_of(8))
}

fn proved_day_twelve() -> Played {
    Played::started_on_day_one().then_run_to(work_of(12))
}

/// The `say_people_tidewardens` fixture's sequence, run to its last hashed tick.
fn say_people() -> Played {
    Played::at_gate(Area::People)
        .then_act(HomeAction::RecordWeighing(report_a()))
        .then_act(HomeAction::Dismiss(Prompt::Say))
        .then_run_to(SAY_FIXTURE_UNTIL)
}

fn work_of(day: Day) -> HomeTick {
    dawn_of(day) + 60
}

fn commons_of(day: Day) -> HomeTick {
    dawn_of(day) + 120
}

/// Day twelve's proved state with the board pushed to its edges: the clamps, an empty purse, an
/// Accord line from Trust and an away Bench (Review Focus 1, 2, 3).
fn edited_board() -> HomeSim {
    let proved = staged(Staged::ProvedDayTwelve);
    let mut state = state_of(&proved);
    edit_for_the_board(&mut state.ledger);
    from_state(proved.data().clone(), proved.setup().clone(), state)
}

fn edit_for_the_board(ledger: &mut Ledger) {
    ledger.aether = 0;
    ledger.measures = Measures {
        hearth: 100,
        guard: 0,
        accord: 49,
    };
    ledger.trust = PerFaction {
        tidewardens: 52,
        ironcrown: 46,
    };
    ledger.causes = board_causes(ledger.day);
    let [_, bench_2] = &mut ledger.benches;
    bench_2.away = Some(Away {
        back_on: 14,
        reason: AwayReason::Nursing,
        pay_on_return: 0,
    });
}

/// The newest change of each measure, in the order the ledger keeps them.
fn board_causes(day: Day) -> Vec<CauseLine> {
    let ironcrown_lost = Cause::Trust {
        faction: Faction::Ironcrown,
        delta: -1,
        reason: TrustReason::ResultLoss,
    };
    vec![
        cause_line(day, Measure::Hearth, 3, people_use_by_say()),
        cause_line(day, Measure::Guard, -1, people_use_by_say()),
        cause_line(day, Measure::Accord, -1, ironcrown_lost),
    ]
}

fn cause_line(day: Day, measure: Measure, delta: i32, cause: Cause) -> CauseLine {
    CauseLine {
        day,
        measure,
        delta,
        cause,
    }
}

fn people_use_by_say() -> Cause {
    Cause::Use {
        use_id: "PLA-2c.People".into(),
        from: BuildFrom::Say,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ledger::{Bench, DiscoveryState, Job},
        measures::cause_of,
        time::{BenchDays, DayPhase},
        trace::run_log,
    };
    use af_sim::fixed::aether;
    use af_sim::trace::{hash_line, print_recording};
    use std::collections::BTreeSet;

    const PLAYED: [Staged; 4] = [
        Staged::DayOneWork,
        Staged::ShelfDayEight,
        Staged::ProvedDayTwelve,
        Staged::SayPeople,
    ];

    fn long_count() -> Job {
        Job::Research {
            discovery: "PLA-2c".into(),
        }
    }

    fn measures(hearth: i32, guard: i32, accord: i32) -> Measures {
        Measures {
            hearth,
            guard,
            accord,
        }
    }

    /// What a Bench is at: its job, and the bench-days done and needed.
    fn work_on(ledger: &Ledger, bench: &Bench) -> (Job, BenchDays, BenchDays) {
        let id = bench.project.expect("a Bench at work");
        let project = &ledger.projects[&id];
        (project.job.clone(), project.done, project.needed)
    }

    fn played_log(which: Staged) -> HomeLog {
        staged_log(which).expect("a played state has a log")
    }

    fn assert_day_one_work() {
        let sim = staged(Staged::DayOneWork);
        let l = sim.ledger();
        let [bench_1, bench_2] = l.benches;
        assert_eq!((sim.day(), sim.phase()), (1, DayPhase::Work));
        assert_eq!(l.aether, aether(200)); // 400 - 200: V2 L1536, L1538
        assert_eq!(l.discoveries["PLA-2c"], DiscoveryState::Running);
        assert_eq!(work_on(l, &bench_1), (long_count(), 0, 10));
        assert_eq!(work_on(l, &bench_2), (Job::MendingNets, 0, 10));
        assert_eq!(l.measures, measures(55, 60, 50));
    }

    fn assert_shelf_day_eight() {
        let sim = staged(Staged::ShelfDayEight);
        let l = sim.ledger();
        let [bench_1, bench_2] = l.benches;
        assert_eq!((sim.day(), sim.phase()), (8, DayPhase::Commons));
        assert_eq!(l.aether, aether(215)); // 400 - 200 - 90 + 7 x 15
        assert_eq!(l.measures.hearth, 56);
        let shelf = Cause::Shelf { plot: PlotId(0) };
        let line = cause_line(5, Measure::Hearth, 1, shelf);
        assert_eq!(cause_of(l, Measure::Hearth), Some(&line));
        assert_eq!(work_on(l, &bench_1), (long_count(), 7, 10));
        assert_eq!(work_on(l, &bench_2), (Job::MendingNets, 7, 10));
    }

    fn assert_proved_day_twelve() {
        let sim = staged(Staged::ProvedDayTwelve);
        let l = sim.ledger();
        let [bench_1, bench_2] = l.benches;
        assert_eq!((sim.day(), sim.phase()), (12, DayPhase::Work));
        assert_eq!(l.aether, aether(425)); // 200 + 11 x 15 + 60
        assert_ne!(l.discoveries["PLA-2c"], DiscoveryState::Running);
        assert_eq!(bench_1.project, None);
        assert_eq!(l.nets_rounds, 1);
        assert_eq!(work_on(l, &bench_2), (Job::MendingNets, 1, 10));
    }

    fn assert_edited_board() {
        let sim = staged(Staged::EditedBoard);
        let l = sim.ledger();
        let [_, bench_2] = l.benches;
        assert_eq!(l.aether, 0);
        assert_eq!(l.measures, measures(100, 0, 49));
        assert_eq!((l.trust.tidewardens, l.trust.ironcrown), (52, 46));
        assert_eq!(sim.data().start.accord_of(&l.trust), l.measures.accord);
        let ironcrown_lost = Cause::Trust {
            faction: Faction::Ironcrown,
            delta: -1,
            reason: TrustReason::ResultLoss,
        };
        let lines = [
            cause_line(12, Measure::Hearth, 3, people_use_by_say()),
            cause_line(12, Measure::Guard, -1, people_use_by_say()),
            cause_line(12, Measure::Accord, -1, ironcrown_lost),
        ];
        assert_eq!(l.causes, lines);
        let nursing = Away {
            back_on: 14,
            reason: AwayReason::Nursing,
            pay_on_return: 0,
        };
        assert_eq!(bench_2.away, Some(nursing));
    }

    fn assert_say_people() {
        let sim = staged(Staged::SayPeople);
        let l = sim.ledger();
        assert_eq!((sim.tick(), sim.day()), (SAY_FIXTURE_UNTIL, 18));
        assert_eq!((l.measures.hearth, l.measures.guard), (58, 59));
        assert_eq!((l.trust.tidewardens, l.trust.ironcrown), (51, 49));
        let covenant = l.covenant.as_ref().expect("the Say made a covenant");
        assert_eq!(covenant.rings_left, 28);
        assert_eq!(l.marks, BTreeSet::from(["Open Almanac".to_owned()]));
        assert!(l.tally_line.is_some());
    }

    #[test]
    fn the_staged_states_hold_their_numbers() {
        assert_day_one_work();
        assert_shelf_day_eight();
        assert_proved_day_twelve();
        assert_edited_board();
        assert_say_people();
    }

    #[test]
    fn a_staged_log_replays_to_the_staged_state() {
        for which in PLAYED {
            let sim = staged(which);
            let log = played_log(which);
            let hashes = run_log(sim.data().clone(), None, &log, sim.tick());
            let staged_hash = hash_line(sim.tick(), sim.state_hash());
            assert_eq!(hashes.last(), Some(&staged_hash), "{which:?}");
        }
        assert_eq!(staged_log(Staged::EditedBoard), None);
    }

    #[test]
    fn to_covenant_returns_on_day_16_with_a_covenant_and_the_clock_running() {
        let mut sim = home();
        to_covenant(&mut sim, Area::Science, carried(Faction::Tidewardens));
        assert_eq!(sim.day(), 16);
        assert!(!sim.blocked());
        let covenant = sim
            .ledger()
            .covenant
            .as_ref()
            .expect("the Say made a covenant");
        assert_eq!(covenant.use_id, "PLA-2c.Science");
    }

    #[test]
    fn with_purse_sets_only_the_purse() {
        let sim = home();
        let other = with_purse(&sim, aether(100));
        assert_eq!(other.ledger().aether, aether(100));
        assert_eq!(other.tick(), sim.tick());
    }

    #[test]
    fn set_measures_writes_only_the_measures() {
        let mut sim = home();
        let mut expected = state_of(&sim);
        expected.ledger.measures = measures(0, 100, 50);
        set_measures(&mut sim, measures(0, 100, 50));
        assert_eq!(state_of(&sim), expected);
    }

    #[test]
    fn replay_events_of_a_logged_run_reaches_the_same_state() {
        let mut sim = home();
        let mut log = HomeLog::new(sim.data().hash(), None, sim.setup().clone());
        to_gate_logged(&mut sim, Area::Science, &mut log); // ends blocked at the gate
        // The gate opens inside the held step at its own tick, so the replay may run one tick
        // past it; replay_steps stops there because a held step does not move the tick.
        let (again, events) = replay_events(&log, sim.tick() + 1);
        assert_eq!(
            (again.tick(), again.state_hash()),
            (sim.tick(), sim.state_hash())
        );
        assert!(at(&events, 0, &HomeEvent::DayBegan { day: 1 }));
    }

    #[test]
    #[should_panic(expected = "month closed at tick 10801")]
    fn run_to_tick_panics_at_a_closed_month() {
        let mut sim = home();
        dismiss_start_card(&mut sim);
        run_to_close(&mut sim);
        assert_eq!(refusal(&act(&mut sim, HomeAction::CloseMonth)), None);
        let next = sim.tick() + 1;
        run_to_tick(&mut sim, next);
    }

    #[test]
    #[ignore = "prints the board_day8.log recording"]
    fn print_staged_logs() {
        let text = played_log(Staged::ShelfDayEight).to_text();
        let lines: Vec<String> = text.lines().map(String::from).collect();
        print_recording("board_day8.log", &lines);
    }
}
