use crate::{
    data::HomeData,
    ids::{BenchId, PlotId, ProjectId},
    ledger::{Covenant, HomeState, Job, Project, Rider},
    time::{DUSK_TICK, Day, day_of, tick_of_day},
};
use af_cards::use_row::Area;
use af_sim::ids::Faction;
use std::cmp::Ordering;

/// One day of the Docket and the pegs standing on it (HOME 3.13).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct DocketDay {
    pub day: Day,
    pub marks: Vec<PegMark>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum PegMark {
    Today,
    Past,
    Weighing,
    Covenant,
    LampOut,
    JobDone { bench: BenchId },
    Trial { bench: BenchId },
    NetsPay { bench: BenchId },
    ShelfReady { plot: PlotId },
}

/// What the covenant stack and lamp draw (HOME 3.13, Addition A3).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct CovenantView {
    pub discovery: String,
    pub use_id: String,
    pub area: Area,
    pub first_holders: Vec<Faction>,
    pub player_holds: bool,
    pub rings_left: u16,
    pub segments: u16,
    pub shorten: bool,
    /// The faction the Say named; the lamp plate's second line (M13, V2 L1925).
    pub say_holder: Faction,
}

/// The day the clock reads. The Ledger day is stamped by the dawn step, so at a
/// dawn tick it still holds yesterday while the clock already reads the new day.
fn today_of(state: &HomeState) -> Day {
    state.ledger.day.max(day_of(state.tick))
}

/// The day whose dusk next banks a Bench day. `state.tick` is the next tick to
/// step, so the dusk step at `DUSK_TICK` has banked only once the tick is past it.
fn next_dusk(state: &HomeState) -> u32 {
    let banked = tick_of_day(state.tick) > DUSK_TICK;
    u32::from(today_of(state)) + u32::from(banked)
}

fn at_work(state: &HomeState, id: ProjectId) -> Option<&Project> {
    let project = state.ledger.projects.get(&id)?;
    let bench_id = project.bench?;
    let bench = state
        .ledger
        .benches
        .iter()
        .find(|bench| bench.id == bench_id)?;
    (bench.project == Some(id) && bench.away.is_none()).then_some(project)
}

/// The day at whose dusk `project` completes, banking one Bench day a dusk and
/// assuming no event (H10). `None` if it is unknown, paused, on an away Bench or
/// has nothing left to do. A day past the month is returned as it is; the Docket
/// gives it no peg.
pub fn projected_end(state: &HomeState, _data: &HomeData, project: ProjectId) -> Option<Day> {
    let project = at_work(state, project)?;
    let remaining = project
        .needed
        .checked_sub(project.done)
        .filter(|left| *left > 0)?;
    let end = next_dusk(state) + u32::from(remaining) - 1;
    Day::try_from(end).ok()
}

/// The dawn its Trial fires: the day after the dusk that brings `done` to
/// `trial_after`. `None` if it is unknown, fired, has none, is paused or away.
pub fn trial_day(state: &HomeState, _data: &HomeData, project: ProjectId) -> Option<Day> {
    let project = at_work(state, project)?;
    let after = project.trial_after?;
    // A project that completes at the dusk it reaches `trial_after` is gone by
    // the next dawn, and the dawn check never holds its Trial.
    if project.trial_fired || after >= project.needed {
        return None;
    }
    // At the dawn tick itself, an already-earned Trial can fire in that step.
    let left = after.saturating_sub(project.done);
    let dawn = next_dusk(state) + u32::from(left);
    Day::try_from(dawn).ok()
}

/// The covenant the stack row and the lamp draw, copied from the Ledger; `Some` from the Say on,
/// an out lamp included (HA 3.13; removing the row at lamp-out is M14's).
pub fn covenant_view(state: &HomeState, data: &HomeData) -> Option<CovenantView> {
    let covenant = state.ledger.covenant.as_ref()?;
    Some(CovenantView {
        discovery: covenant.discovery.clone(),
        use_id: covenant.use_id.clone(),
        area: covenant.area,
        first_holders: covenant.first_holders.clone(),
        player_holds: covenant.first_holders.contains(&data.tender.finder),
        rings_left: covenant.rings_left,
        segments: data.covenant.segments,
        shorten: covenant.rider == Some(Rider::Shorten),
        say_holder: covenant.say_holder,
    })
}

/// The Weighing peg on `weighing_day` from the moment the finder's Tender is filed (R64), then
/// the covenant days and the lamp-out peg (R34).
pub(crate) fn later_marks(state: &HomeState, data: &HomeData) -> Vec<(Day, PegMark)> {
    let weighing = crate::tender::finders_tender(state, data)
        .map(|_| (data.tender.weighing_day, PegMark::Weighing));
    let covenant = state
        .ledger
        .covenant
        .as_ref()
        .map(covenant_marks)
        .unwrap_or_default();
    weighing
        .into_iter()
        .chain(covenant)
        .filter(|(day, _)| (1..=data.clock.month_days).contains(day))
        .collect()
}

/// `Covenant` on each day the lamp burns, from the Say's day to the day before it goes out, and
/// `LampOut` on the day its last ring burns: `day_begun + length_days`.
fn covenant_marks(covenant: &Covenant) -> Vec<(Day, PegMark)> {
    let lamp_out = covenant.day_begun.saturating_add(covenant.length_days);
    (covenant.day_begun..lamp_out)
        .map(|day| (day, PegMark::Covenant))
        .chain([(lamp_out, PegMark::LampOut)])
        .collect()
}

/// Ask a question never marks the strip (R109, HA 3.11).
fn has_pegs(job: &Job) -> bool {
    match job {
        Job::Research { .. } | Job::MendingNets | Job::ReadyUse { .. } => true,
        Job::AskQuestion => false,
    }
}

/// Days 1 through `month_days`. Within a day the marks run Past or
/// Today, `JobDone`, `NetsPay`, `Trial`, `ShelfReady`, then the later marks, and
/// Bench 1 comes before Bench 2 inside a kind.
pub fn docket(state: &HomeState, data: &HomeData) -> Vec<DocketDay> {
    let today = today_of(state);
    let mut days: Vec<_> = (1..=data.clock.month_days)
        .map(|day| {
            let marks = match day.cmp(&today) {
                Ordering::Less => vec![PegMark::Past],
                Ordering::Equal => vec![PegMark::Today],
                Ordering::Greater => vec![],
            };
            DocketDay { day, marks }
        })
        .collect();

    let mut benches: Vec<_> = state.ledger.benches.iter().collect();
    benches.sort_by_key(|bench| bench.id);
    let mut nets_pay = Vec::new();
    let mut trials = Vec::new();
    for bench in benches {
        let Some(id) = bench.project else {
            continue;
        };
        let Some(project) = state.ledger.projects.get(&id) else {
            continue;
        };
        if !has_pegs(&project.job) {
            continue;
        }
        let bench = bench.id;
        if let Some(end) = projected_end(state, data, id) {
            if project.job == Job::MendingNets {
                nets_pay.push((end, PegMark::NetsPay { bench }));
            } else {
                put(&mut days, end, PegMark::JobDone { bench });
            }
        }
        if let Some(day) = trial_day(state, data, id) {
            trials.push((day, PegMark::Trial { bench }));
        }
    }
    for (day, mark) in nets_pay.into_iter().chain(trials) {
        put(&mut days, day, mark);
    }
    for shelf in &state.ledger.shelves {
        if !shelf.built
            && let Some(ready) = shelf.placed_day.checked_add(data.shelf.appears_after_days)
        {
            put(&mut days, ready, PegMark::ShelfReady { plot: shelf.plot });
        }
    }
    for (day, mark) in later_marks(state, data) {
        put(&mut days, day, mark);
    }
    days
}

/// Stands a peg on its day; a day outside the month gets no peg.
fn put(days: &mut [DocketDay], day: Day, mark: PegMark) {
    if let Some(index) = day.checked_sub(1)
        && let Some(entry) = days.get_mut(usize::from(index))
    {
        entry.marks.push(mark);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        command::{HomeAction, HomeEvent, Prompt},
        jobs::{self, JobChoice},
        ledger::{Away, AwayReason, Shelf},
        sim::HomeSim,
        testkit::*,
        time::{BenchDays, dawn_of, dusk_of},
        weighing::WeighingReport,
    };
    use Faction::{Ironcrown as Ir, Tidewardens as Tw};
    fn started() -> HomeSim {
        let mut sim = home();
        start_day1(&mut sim);
        sim
    }
    fn long_count(sim: &HomeSim) -> ProjectId {
        sim.ledger().benches[0].project.unwrap()
    }
    fn research(bench: u8) -> HomeAction {
        HomeAction::Assign {
            bench: BenchId(bench),
            job: JobChoice::Research {
                discovery: "PLA-2c".into(),
            },
        }
    }
    fn job_done(b: u8) -> PegMark {
        PegMark::JobDone { bench: BenchId(b) }
    }
    fn nets_pay(b: u8) -> PegMark {
        PegMark::NetsPay { bench: BenchId(b) }
    }
    fn trial(b: u8) -> PegMark {
        PegMark::Trial { bench: BenchId(b) }
    }
    fn shelf_ready(p: u8) -> PegMark {
        PegMark::ShelfReady { plot: PlotId(p) }
    }
    /// Every peg but Today and Past, in Docket order.
    fn pegs(d: &[DocketDay]) -> Vec<(Day, PegMark)> {
        let mut found = vec![];
        for day in d {
            for mark in &day.marks {
                if !matches!(mark, PegMark::Today | PegMark::Past) {
                    found.push((day.day, *mark));
                }
            }
        }
        found
    }
    fn project(
        id: u32,
        bench: u8,
        job: Job,
        done: BenchDays,
        needed: BenchDays,
        trial_after: Option<BenchDays>,
    ) -> Project {
        Project {
            id: ProjectId(id),
            job,
            bench: Some(BenchId(bench)),
            done,
            needed,
            trial_after,
            trial_fired: false,
            aether_paid: 0,
            started_day: 1,
        }
    }
    fn working(state: &mut HomeState, project: Project) {
        let bench = project.bench.expect("a project at work has a Bench");
        state.ledger.benches[usize::from(bench.0)].project = Some(project.id);
        state.ledger.projects.insert(project.id, project);
    }
    /// A Ready a use job on Bench 1, begun on `day` before its dusk.
    fn ready_on(data: &HomeData, day: Day) -> (HomeState, ProjectId) {
        let mut state = state_of(&home());
        state.tick = dawn_of(day) + 1;
        state.ledger.day = day;
        let job = Job::ReadyUse {
            use_id: "PLA-2c.Planet".into(),
        };
        let id = jobs::start(&mut state, data, &mut vec![], BenchId(0), job);
        (state, id)
    }

    #[test]
    fn the_docket_has_45_days_with_today_and_the_past() {
        let mut sim = started();
        run_to_dawn(&mut sim, 8);
        assert_eq!(sim.ledger().day, 7);
        let d = sim.docket();
        assert_eq!(d.len(), 45);
        assert!(d.iter().map(|x| x.day).eq(1..=45));
        assert_eq!(d[7].marks.first(), Some(&PegMark::Today));
        assert!(d[..7].iter().all(|x| x.marks == [PegMark::Past]));
        for x in &d[8..] {
            assert!(!x.marks.contains(&PegMark::Past));
            assert!(!x.marks.contains(&PegMark::Today));
        }
        assert_eq!(d[9].marks, [job_done(0), nets_pay(1)]);
        act_nothing(&mut sim);
        assert_eq!(sim.ledger().day, 8);
        assert_eq!(sim.docket(), d);
    }
    #[test]
    fn the_public_docket_is_an_owned_read_only_projection() {
        let mut sim = started();
        run_to_tick(&mut sim, dusk_of(4));
        let events = act_nothing(&mut sim);
        assert!(
            events
                .iter()
                .any(|event| matches!(event, HomeEvent::BenchDay { .. }))
        );

        let sim = &sim;
        let state = state_of(sim);
        let hash = sim.state_hash();
        let expected = sim.docket();
        assert_eq!(expected.len(), 45);
        assert_eq!(expected[4].marks, [trial(0)]);

        let mut edited = sim.docket();
        assert_eq!(edited, expected);
        edited[4].marks.clear();

        assert_eq!(sim.docket(), expected);
        assert_eq!(state_of(sim), state);
        assert_eq!(sim.state_hash(), hash);
        assert_eq!(sim.events(), events.as_slice());
    }
    #[test]
    fn long_count_and_the_nets_project_a_trial_on_day_5_and_end_on_day_10() {
        // R54, R55, R56
        let mut sim = started();
        run_to_tick(&mut sim, dawn_of(1) + 60);
        let d = sim.docket();
        assert_eq!(d[0].marks, [PegMark::Today]);
        assert_eq!(d[4].marks, [trial(0)]);
        assert_eq!(d[9].marks, [job_done(0), nets_pay(1)]);
        assert_eq!(
            pegs(&d),
            [(5, trial(0)), (10, job_done(0)), (10, nets_pay(1))]
        );
    }
    #[test]
    fn the_projection_agrees_before_and_after_the_dusk_step() {
        let mut sim = started();
        let lc = long_count(&sim);
        for (tick, done) in [
            (dusk_of(3) - 1, 2),
            (dusk_of(3), 2),
            (dusk_of(3) + 1, 3),
            (dawn_of(4), 3),
        ] {
            run_to_tick(&mut sim, tick);
            assert_eq!(sim.ledger().projects[&lc].done, done, "tick {tick}");
            let state = state_of(&sim);
            assert_eq!(projected_end(&state, sim.data(), lc), Some(10));
        }
    }
    #[test]
    fn the_trial_flies_at_the_dawn_after_the_dusk_that_reaches_it() {
        let mut sim = started();
        let lc = long_count(&sim);
        let nets = sim.ledger().benches[1].project.unwrap();
        assert_eq!(trial_day(&state_of(&sim), sim.data(), nets), None);
        for tick in [dusk_of(4), dusk_of(4) + 1, dawn_of(5)] {
            run_to_tick(&mut sim, tick);
            assert!(!sim.ledger().projects[&lc].trial_fired, "tick {tick}");
            assert_eq!(
                trial_day(&state_of(&sim), sim.data(), lc),
                Some(5),
                "tick {tick}"
            );
        }
        assert!(act_nothing(&mut sim).contains(&HomeEvent::TrialHeld { project: lc }));
        assert_eq!(trial_day(&state_of(&sim), sim.data(), lc), None);
        assert_eq!(sim.docket()[4].marks, [PegMark::Today]);
    }
    #[test]
    fn a_paused_project_has_no_projected_day() {
        // Review Focus 3
        let mut sim = started();
        let lc = long_count(&sim);
        run_to_dawn(&mut sim, 2);
        let events = act(&mut sim, HomeAction::Stop { bench: BenchId(0) });
        assert_eq!(refusal(&events), None);
        let state = state_of(&sim);
        let data = sim.data();
        assert_eq!(projected_end(&state, data, lc), None);
        assert_eq!(trial_day(&state, data, lc), None);
        assert_eq!(projected_end(&state, data, ProjectId(99)), None);
        assert_eq!(trial_day(&state, data, ProjectId(99)), None);
        assert_eq!(pegs(&sim.docket()), [(10, nets_pay(1))]);
    }
    #[test]
    fn a_resumed_project_is_projected_again() {
        let mut sim = started();
        run_to_dawn(&mut sim, 2);
        act(&mut sim, HomeAction::Stop { bench: BenchId(0) });
        let events = act(&mut sim, research(0));
        assert_eq!(refusal(&events), None);
        assert_eq!(
            pegs(&sim.docket()),
            [(5, trial(0)), (10, job_done(0)), (10, nets_pay(1))]
        );
    }
    #[test]
    fn a_project_on_an_away_bench_has_no_projected_day() {
        let sim = started();
        let lc = long_count(&sim);
        let mut state = state_of(&sim);
        state.ledger.benches[0].away = Some(Away {
            back_on: 4,
            reason: AwayReason::Nursing,
            pay_on_return: 0,
        });
        let data = sim.data();
        assert_eq!(projected_end(&state, data, lc), None);
        assert_eq!(trial_day(&state, data, lc), None);
        assert_eq!(pegs(&docket(&state, data)), [(10, nets_pay(1))]);
    }
    #[test]
    fn a_placed_shelf_shows_its_ready_day_until_it_is_built() {
        let mut sim = home();
        dismiss_start_card(&mut sim);
        let events = act(&mut sim, HomeAction::PlaceShelf { plot: PlotId(0) });
        assert!(events.contains(&HomeEvent::ShelfPlaced { plot: PlotId(0) }));
        assert_eq!(
            pegs(&sim.docket()),
            [(5, shelf_ready(0)), (10, nets_pay(1))]
        );
        run_to_dawn(&mut sim, 5);
        assert_eq!(sim.docket()[4].marks, [PegMark::Today, shelf_ready(0)]);
        run_to_tick(&mut sim, dawn_of(5) + 1);
        assert!(sim.ledger().shelves[0].built);
        assert_eq!(pegs(&sim.docket()), [(10, nets_pay(1))]);
    }
    #[test]
    fn a_day_lists_its_marks_by_kind_then_bench() {
        // The dawn tick of day 5, before its step: everything lands on day 5.
        let sim = home();
        let mut state = state_of(&sim);
        state.tick = dawn_of(5);
        state.ledger.day = 4;
        let long_count_job = Job::Research {
            discovery: "PLA-2c".into(),
        };
        working(&mut state, project(1, 0, Job::MendingNets, 1, 2, None));
        working(&mut state, project(2, 1, long_count_job, 1, 2, Some(1)));
        for plot in [0, 1] {
            state.ledger.shelves.push(Shelf {
                plot: PlotId(plot),
                placed_day: 1,
                built: false,
            });
        }
        let expected = [
            PegMark::Today,
            job_done(1),
            nets_pay(0),
            trial(1),
            shelf_ready(0),
            shelf_ready(1),
        ];
        assert_eq!(docket(&state, sim.data())[4].marks, expected);
    }
    #[test]
    fn bench_1_comes_before_bench_2() {
        let sim = home();
        let mut state = state_of(&sim);
        let long_count_job = Job::Research {
            discovery: "PLA-2c".into(),
        };
        let ready_job = Job::ReadyUse {
            use_id: "PLA-2c.Planet".into(),
        };
        working(&mut state, project(1, 1, ready_job, 0, 3, None));
        working(&mut state, project(2, 0, long_count_job, 0, 3, None));
        state.ledger.benches.swap(0, 1);
        let d = docket(&state, sim.data());
        assert_eq!(d[0].marks, [PegMark::Today]);
        assert_eq!(d[2].marks, [job_done(0), job_done(1)]);
    }
    #[test]
    fn ask_a_question_has_no_job_done_and_no_trial_peg() {
        // R109, HA 3.11
        let sim = home();
        let mut state = state_of(&sim);
        let question = project(1, 0, Job::AskQuestion, 0, 10, Some(4));
        working(&mut state, question);
        assert_eq!(trial_day(&state, sim.data(), ProjectId(1)), Some(5));
        assert!(pegs(&docket(&state, sim.data())).is_empty());
    }
    #[test]
    fn the_docket_ends_at_day_45() {
        let mut data = HomeData::builtin().unwrap();
        let (state, ready) = ready_on(&data, 41);
        assert_eq!(projected_end(&state, &data, ready), Some(45));
        assert_eq!(pegs(&docket(&state, &data)), [(45, job_done(0))]);
        let (mut late_state, ready) = ready_on(&data, 42);
        late_state.ledger.shelves.push(Shelf {
            plot: PlotId(0),
            placed_day: 42,
            built: false,
        });
        assert_eq!(projected_end(&late_state, &data, ready), Some(46));
        let d = docket(&late_state, &data);
        assert_eq!(d.len(), 45);
        assert!(pegs(&d).is_empty());

        data.clock.month_days = 44;
        let d = docket(&state, &data);
        assert_eq!(d.last().unwrap().day, 44);
        assert!(pegs(&d).is_empty());
    }
    #[test]
    fn the_close_has_no_today_peg() {
        let mut sim = home();
        dismiss_start_card(&mut sim);
        run_to_dawn(&mut sim, 46);
        assert_eq!(sim.ledger().day, 45);
        let at_dawn = sim.docket();
        assert_eq!(at_dawn.len(), 45);
        assert!(at_dawn.iter().all(|x| x.marks == [PegMark::Past]));
        act_nothing(&mut sim);
        assert_eq!(sim.ledger().day, 46);
        assert_eq!(sim.docket(), at_dawn);
    }
    #[test]
    fn the_seams_are_empty_in_m11() {
        let sim = home();
        assert_eq!(sim.covenant_view(), None);
        assert!(later_marks(&state_of(&sim), sim.data()).is_empty());
    }
    #[test]
    fn the_weighing_peg_hangs_on_day_fifteen_only_once_the_finder_has_filed() {
        let mut sim = started();
        run_to_tick(&mut sim, dusk_of(10) + 1); // Long Count proved, nothing filed
        let weighing_days = |sim: &HomeSim| -> Vec<Day> {
            pegs(&sim.docket())
                .into_iter()
                .filter(|(_, mark)| *mark == PegMark::Weighing)
                .map(|(day, _)| day)
                .collect()
        };
        assert!(weighing_days(&sim).is_empty());
        act(&mut sim, HomeAction::FileTender { area: Area::People });
        assert_eq!(weighing_days(&sim), [15]); // R64
    }
    /// A home at the Say: `area` filed, held at the gate and the match recorded as `report`, so
    /// the Say has run at the dawn of day 16 and its card is open (M13 Task 5's `say`).
    fn say_sim(area: Area, report: WeighingReport) -> HomeSim {
        let mut sim = home();
        to_gate(&mut sim, area);
        let events = act(&mut sim, HomeAction::RecordWeighing(report));
        assert_eq!(refusal(&events), None);
        sim
    }
    /// The days of the Docket that carry `mark`.
    fn days_marked(d: &[DocketDay], mark: PegMark) -> Vec<Day> {
        d.iter()
            .filter(|day| day.marks.contains(&mark))
            .map(|day| day.day)
            .collect()
    }
    #[test]
    fn the_covenant_view_follows_the_ledger_from_the_say() {
        let v = say_sim(Area::People, report_a()).covenant_view().unwrap();
        assert_eq!(
            (
                v.use_id.as_str(),
                v.area,
                v.rings_left,
                v.segments,
                v.shorten,
                v.player_holds,
                v.say_holder
            ),
            ("PLA-2c.People", Area::People, 30, 30, false, true, Tw)
        );
        assert_eq!(v.discovery, "PLA-2c");
    }
    #[test]
    fn an_ironcrown_say_still_reads_as_the_players() {
        // R67
        let v = say_sim(Area::People, report_b()).covenant_view().unwrap();
        assert_eq!(
            (v.say_holder, v.first_holders.clone(), v.player_holds),
            (Ir, vec![Ir, Tw], true)
        );
    }
    #[test]
    fn a_weighed_close_view_is_shortened_with_15_rings() {
        let v = say_sim(Area::Planet, report_c()).covenant_view().unwrap();
        assert_eq!((v.shorten, v.rings_left, v.segments), (true, 15, 30));
    }
    #[test]
    fn the_view_counts_down_one_ring_a_dawn() {
        let mut sim = say_sim(Area::People, report_a());
        let events = act(&mut sim, HomeAction::Dismiss(Prompt::Say));
        assert_eq!(refusal(&events), None);
        run_to_tick(&mut sim, dawn_of(18) + 1);
        assert_eq!(sim.covenant_view().unwrap().rings_left, 28);
    }
    #[test]
    fn the_docket_marks_the_covenant_days_and_a_shortened_lamp_out() {
        // R34: the say_close_shorten state at the Say lights 15 rings, out at the dawn of day 31.
        let d = say_sim(Area::Planet, report_c()).docket();
        assert!(days_marked(&d, PegMark::Covenant).into_iter().eq(16..=30));
        assert_eq!(days_marked(&d, PegMark::LampOut), [31]);
        assert!(!d[31].marks.contains(&PegMark::Covenant));
        // say_people_tidewardens: a full lamp; its lamp-out day 46 is the close, past the Docket.
        let d = say_sim(Area::People, report_a()).docket();
        assert!(days_marked(&d, PegMark::Covenant).into_iter().eq(16..=45));
        assert!(days_marked(&d, PegMark::LampOut).is_empty());
    }
    #[test]
    fn the_seams_stay_empty_before_the_say() {
        let mut sim = home();
        to_gate(&mut sim, Area::People);
        assert_eq!(sim.covenant_view(), None);
        assert_eq!(
            later_marks(&state_of(&sim), sim.data()),
            [(15, PegMark::Weighing)]
        );
    }
    #[test]
    fn a_state_survives_the_testkit_round_trip() {
        let mut sim = started();
        run_to_dawn(&mut sim, 3);
        let given = state_of(&sim);
        assert_ne!(given, state_of(&home()));
        let rebuilt = from_state(sim.data().clone(), sim.setup().clone(), given.clone());
        assert_eq!(state_of(&rebuilt), given);
        assert_eq!(rebuilt.state_hash(), sim.state_hash());
    }
}
