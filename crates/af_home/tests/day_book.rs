//! The day book: which command and event writes which line, and a whole Month in it.

use af_cards::{
    pack::SlicePack,
    testkit::test_pack,
    use_row::{Area, Measure},
};
use af_home::{
    calendar::{DayKind, ListEntry, calendar, day_list, next_marked_day},
    command::{HomeAction, HomeCommand, HomeEvent, HomeRefusal, Prompt},
    day_book::{
        AetherSource, Before, ChoiceTarget, DayBook, DayBookMisfit, Entry, EventIncome, Fact, Line,
        Moment, Page,
    },
    ids::{BenchId, PlotId, ProjectId},
    jobs::JobChoice,
    ledger::{Job, Ledger, TrialManner},
    measures::{BuildFrom, Cause, CauseLine},
    save::{SaveFile, save_text},
    sim::HomeSim,
    testkit::{
        Staged, carried, home, home_with, month_after, open_event, refusal, run_quietly_to_tick,
        run_to_dawn, staged, to_covenant, to_gate, weighing_report,
    },
    time::{Day, HomeTick, dawn_of, dusk_of},
    trace::{HomeLog, hash_line_after, replay_steps},
    weighing::ResultName,
};
use af_sim::{
    fixed::{Aether60, aether},
    ids::Faction,
    outcome::EndReason,
    trace::{assert_lines_match, read_fixture},
};
use std::mem::{Discriminant, discriminant};

const BENCH_1: BenchId = BenchId(0);
const BENCH_2: BenchId = BenchId(1);
const MONTH_DAYS: Day = 45;

/// A home whose every moment is checked: the lines its day book has more of add up to what the
/// moment did to the purse.
struct Player {
    sim: HomeSim,
}

impl Player {
    fn new(sim: HomeSim) -> Self {
        Self { sim }
    }

    /// `sim` with a day book that begins now.
    fn with_a_new_book(sim: &HomeSim) -> Self {
        Self::new(reloaded(sim, DayBook::default()))
    }

    fn book(&self) -> &DayBook {
        self.sim.day_book()
    }

    fn choose(&mut self, action: HomeAction) {
        let told = format!("{action:?}");
        let command = HomeCommand {
            tick: self.sim.tick(),
            action,
        };
        self.live(&told, |sim| sim.apply_held(&[command]));
    }

    fn choose_accepted(&mut self, action: HomeAction) {
        self.choose(action);
        assert_eq!(refusal(self.sim.events()), None);
    }

    fn run_clock(&mut self) {
        self.live("the clock", |sim| sim.step(&[]));
    }

    fn run_clock_to(&mut self, tick: HomeTick) {
        while self.sim.tick() < tick {
            assert!(!self.sim.blocked());
            self.run_clock();
        }
    }

    fn live(&mut self, what: &str, happen: impl FnOnce(&mut HomeSim)) {
        let (purse, told) = (self.sim.ledger().aether, self.aether_told());
        happen(&mut self.sim);
        let day = self.sim.day();
        assert_eq!(
            self.aether_told() - told,
            self.sim.ledger().aether - purse,
            "day {day}: {what}"
        );
    }

    fn aether_told(&self) -> Aether60 {
        self.book().pages().iter().map(Page::aether).sum()
    }

    /// Plays `log` to its end, each command by itself, and returns the hash lines of the Month.
    fn play(&mut self, log: &HomeLog) -> Vec<String> {
        let mut hashes = vec![];
        while !self.sim.ledger().closed {
            let tick = self.sim.tick();
            for command in log.for_tick(tick) {
                self.choose_accepted(command.action.clone());
            }
            self.run_clock();
            if self.sim.tick() == tick {
                break;
            }
            hashes.extend(hash_line_after(tick, &self.sim));
        }
        hashes
    }

    fn page(&self, day: Day) -> &Page {
        self.book().page(day).unwrap()
    }
}

/// The same home loaded from its save, with `day_book` in the place of its own.
fn reloaded(sim: &HomeSim, day_book: DayBook) -> HomeSim {
    let save = SaveFile {
        day_book,
        ..sim.save()
    };
    HomeSim::from_save(sim.data().clone(), save, sim.pack().cloned()).unwrap()
}

fn played(log: &str, pack: Option<SlicePack>) -> (Player, Vec<String>) {
    played_log(&HomeLog::from_text(log).unwrap(), pack)
}

fn begun_as(log: &HomeLog, pack: Option<SlicePack>) -> HomeSim {
    home_with(home().data().clone(), log.setup.clone(), pack)
}

fn played_log(log: &HomeLog, pack: Option<SlicePack>) -> (Player, Vec<String>) {
    let mut player = Player::new(begun_as(log, pack));
    let hashes = player.play(log);
    (player, hashes)
}

const TWO_TOPICS: &str = include_str!("fixtures/two_topics_four_aims.log");
const STORM_SALT_FIRST: &str = include_str!("fixtures/storm_salt_first.log");
const FREE_USE: &str = include_str!("fixtures/free_use_close.log");

fn two_topics_month() -> Player {
    played(TWO_TOPICS, Some(test_pack())).0
}

fn free(fact: Fact) -> Line {
    Line { fact, aether: 0 }
}

fn with(fact: Fact, whole_aether: i64) -> Line {
    Line {
        fact,
        aether: aether(whole_aether),
    }
}

/// A day's income that no event touched.
fn income() -> Fact {
    Fact::Income { by_events: vec![] }
}

fn long_count() -> Job {
    Job::Research {
        discovery: "PLA-2c".into(),
    }
}

fn storm_salt() -> Job {
    Job::Research {
        discovery: "PLA-2d".into(),
    }
}

fn begun(bench: BenchId, job: Job) -> Line {
    free(Fact::WorkBegun { bench, job })
}

fn resumed(bench: BenchId, job: Job) -> Line {
    free(Fact::WorkResumed { bench, job })
}

fn stopped(bench: BenchId, job: Job) -> Line {
    free(Fact::WorkStopped { bench, job })
}

fn stop(bench: BenchId) -> HomeAction {
    HomeAction::Stop { bench }
}

fn assign(discovery: &str) -> HomeAction {
    HomeAction::Assign {
        bench: BENCH_1,
        job: JobChoice::Research {
            discovery: discovery.into(),
        },
    }
}

/// The lines of one moment on day 1, both Benches at work, that took `cost` from the purse.
fn lines_of(command: Option<&HomeAction>, events: &[HomeEvent], cost: Aether60) -> Vec<Line> {
    let sim = staged(Staged::DayOneWork);
    let after = Ledger {
        aether: sim.ledger().aether - cost,
        ..sim.ledger().clone()
    };
    let mut book = DayBook::default();
    book.record(&Moment {
        before: Before::of(sim.ledger()),
        command,
        events,
        after: &after,
        data: sim.data(),
    });
    assert_eq!(book.pages().len(), 1);
    book.pages()[0].lines.clone()
}

#[test]
fn a_command_that_no_event_tells_writes_its_line_with_its_price() {
    let id = || "fever-on-a-terrace".to_owned();
    let cases = [
        (
            HomeAction::PlaceShelf { plot: PlotId(1) },
            vec![with(Fact::ShelfPlaced { plot: PlotId(1) }, -40)],
        ),
        (
            HomeAction::BuildUse {
                use_id: "PLA-2c.People".into(),
            },
            vec![with(
                Fact::UseBuilt {
                    use_id: "PLA-2c.People".into(),
                    from: BuildFrom::Button,
                },
                -40,
            )],
        ),
        (
            HomeAction::AnswerEvent {
                id: id(),
                choice: "courier".into(),
                bench: None,
                project: None,
            },
            vec![with(
                Fact::EventAnswered {
                    id: id(),
                    choice: "courier".into(),
                    target: None,
                },
                -40,
            )],
        ),
    ];
    for (action, expected) in cases {
        assert_eq!(lines_of(Some(&action), &[], aether(40)), expected);
    }
}

#[test]
fn a_paid_job_writes_its_price_and_that_it_began() {
    let mut player = day_one();
    let already = player.page(1).lines.len();
    player.choose_accepted(assign("PLA-2c"));
    let paid = with(Fact::JobPaid { job: long_count() }, -200);
    let lines = &player.page(1).lines[already..];
    assert_eq!(lines, [paid, begun(BENCH_1, long_count())]);
}

#[test]
fn a_job_for_nothing_writes_only_that_it_began_and_then_that_it_was_stopped() {
    let mut sim = home();
    to_covenant(&mut sim, Area::Planet, carried(Faction::Tidewardens));
    let mut player = Player::with_a_new_book(&sim);
    let use_id = || "PLA-2c.People".to_owned();
    player.choose_accepted(HomeAction::Assign {
        bench: BENCH_1,
        job: JobChoice::ReadyUse { use_id: use_id() },
    });
    let readying = || Job::ReadyUse { use_id: use_id() };
    assert_eq!(player.page(16).lines, [begun(BENCH_1, readying())]);
    player.choose_accepted(stop(BENCH_1));
    assert_eq!(player.page(16).lines, [stopped(BENCH_1, readying())]);
}

#[test]
fn a_command_that_its_event_tells_or_that_changes_nothing_writes_no_line_itself() {
    let report = weighing_report(None, EndReason::Timeout, 0, 0);
    for action in [
        HomeAction::FileTender { area: Area::People },
        HomeAction::GoToWeighing,
        HomeAction::RecordWeighing(report),
        HomeAction::CloseMonth,
        HomeAction::PickLead {
            card: "test:c2".into(),
        },
        HomeAction::NameQuietArea { area: Area::War },
        HomeAction::ChooseTrial {
            discovery: "PLA-2c".into(),
            manner: TrialManner::Open,
        },
        HomeAction::Dismiss(Prompt::StartCard),
        HomeAction::StartWeighing,
    ] {
        assert_eq!(lines_of(Some(&action), &[], 0), [], "{action:?}");
    }
}

/// Every event that writes a line, with that line.
fn told_events() -> Vec<(HomeEvent, Line)> {
    let benches = staged(Staged::DayOneWork).ledger().benches;
    let [project, nets] = benches.map(|bench| bench.project.unwrap());
    let hearth = CauseLine {
        measure: Measure::Hearth,
        delta: 1,
        day: 1,
        cause: Cause::Echo,
    };
    vec![
        (HomeEvent::Dusk { banked: aether(15) }, with(income(), 15)),
        (
            HomeEvent::ProjectDone {
                project,
                job: long_count(),
            },
            free(Fact::WorkDone {
                bench: BENCH_1,
                job: long_count(),
            }),
        ),
        (
            HomeEvent::ProjectDone {
                project: nets,
                job: Job::MendingNets,
            },
            with(
                Fact::WorkDone {
                    bench: BENCH_2,
                    job: Job::MendingNets,
                },
                60,
            ),
        ),
        (
            HomeEvent::TrialHeld { project },
            free(Fact::TrialHeld { job: long_count() }),
        ),
        (
            HomeEvent::ShelfBuilt { plot: PlotId(0) },
            free(Fact::ShelfBuilt { plot: PlotId(0) }),
        ),
        (
            HomeEvent::MeasureMoved(hearth),
            free(Fact::MeasureMoved {
                measure: Measure::Hearth,
                delta: 1,
                cause: Cause::Echo,
            }),
        ),
        (
            HomeEvent::TrustMoved {
                faction: Faction::Ironcrown,
                delta: -1,
            },
            free(Fact::TrustMoved {
                faction: Faction::Ironcrown,
                delta: -1,
            }),
        ),
        (
            HomeEvent::TenderFiled {
                faction: Faction::Ironcrown,
                area: Area::War,
                by_keepers: false,
            },
            free(Fact::TenderFiled {
                faction: Faction::Ironcrown,
                area: Area::War,
                by_keepers: false,
            }),
        ),
        (HomeEvent::Called, free(Fact::WentToWeighing)),
        (
            HomeEvent::WeighingRecorded {
                result: ResultName::Carried,
            },
            free(Fact::Weighed {
                result: ResultName::Carried,
            }),
        ),
        (
            HomeEvent::SayRead {
                holder: None,
                area: Area::Planet,
            },
            free(Fact::SayRead {
                holder: None,
                area: Area::Planet,
            }),
        ),
        (
            HomeEvent::UseBuilt {
                use_id: "PLA-2c.Planet".into(),
                from: BuildFrom::Say,
            },
            free(Fact::UseBuilt {
                use_id: "PLA-2c.Planet".into(),
                from: BuildFrom::Say,
            }),
        ),
        (
            HomeEvent::MarkSet {
                mark: "Open Almanac".into(),
            },
            free(Fact::MarkSet {
                mark: "Open Almanac".into(),
            }),
        ),
        (
            HomeEvent::AetherBanked {
                aether: aether(150),
            },
            with(
                Fact::AetherBanked {
                    from: AetherSource::Weighing,
                },
                150,
            ),
        ),
        (HomeEvent::LampOut, free(Fact::LampOut)),
        (HomeEvent::EchoFired, free(Fact::EchoFired)),
        (HomeEvent::MonthClosed, free(Fact::MonthClosed)),
        (
            HomeEvent::LeadsDrawn {
                project,
                leads: vec!["test:c2".into()],
            },
            free(Fact::LeadsDrawn {
                leads: vec!["test:c2".into()],
            }),
        ),
        (
            HomeEvent::LeadPicked {
                project,
                card: "test:c2".into(),
                by_default: true,
            },
            free(Fact::LeadPicked {
                card: "test:c2".into(),
                by_default: true,
            }),
        ),
        (
            HomeEvent::EventOpened { id: "fever".into() },
            free(Fact::EventOpened { id: "fever".into() }),
        ),
        (
            HomeEvent::BenchAway {
                bench: BENCH_2,
                back_on: 4,
            },
            free(Fact::BenchAway {
                bench: BENCH_2,
                back_on: 4,
            }),
        ),
        (
            HomeEvent::BenchBack {
                bench: BENCH_2,
                paid: aether(45),
            },
            with(Fact::BenchBack { bench: BENCH_2 }, 45),
        ),
        (
            HomeEvent::QuietSayNamed {
                discovery: "PLA-2d".into(),
                area: Area::War,
            },
            free(Fact::QuietSayNamed {
                discovery: "PLA-2d".into(),
                area: Area::War,
            }),
        ),
        (
            HomeEvent::TrialChosen {
                discovery: "PLA-2c".into(),
                manner: TrialManner::Closed,
                by_default: true,
            },
            free(Fact::TrialChosen {
                discovery: "PLA-2c".into(),
                manner: TrialManner::Closed,
                by_default: true,
            }),
        ),
    ]
}

#[test]
fn every_event_that_tells_the_player_something_writes_its_line() {
    for (event, line) in told_events() {
        assert_eq!(lines_of(None, std::slice::from_ref(&event), 0), [line]);
    }
}

#[test]
fn the_other_events_write_no_line() {
    for event in [
        HomeEvent::Refused {
            reason: HomeRefusal::NotOffered,
        },
        HomeEvent::DayBegan { day: 1 },
        HomeEvent::PromptOpened(Prompt::Tender),
        HomeEvent::BenchDay {
            bench: BENCH_1,
            project: ProjectId(1),
        },
        HomeEvent::BenchFree { bench: BENCH_1 },
        HomeEvent::RingBurned { left: 3 },
        // These three are told by the player's choice.
        HomeEvent::ShelfPlaced { plot: PlotId(0) },
        HomeEvent::UseBuilt {
            use_id: "PLA-2c.People".into(),
            from: BuildFrom::Button,
        },
        HomeEvent::EventAnswered {
            id: "fever".into(),
            choice: "courier".into(),
        },
    ] {
        assert_eq!(lines_of(None, std::slice::from_ref(&event), 0), []);
    }
}

#[test]
fn aether_banked_by_the_players_choice_comes_from_the_quiet_say() {
    let named = HomeAction::NameQuietArea { area: Area::War };
    let banked = HomeEvent::AetherBanked {
        aether: aether(100),
    };
    let from = AetherSource::QuietSay;
    assert_eq!(
        lines_of(Some(&named), &[banked], 0),
        [with(Fact::AetherBanked { from }, 100)]
    );
}

#[test]
fn a_refused_command_writes_no_line() {
    let mut player = Player::with_a_new_book(&staged(Staged::DayOneWork));
    let unknown = || "unknown".to_owned();
    for refused in [
        assign("PLA-2d"),
        // The fixed nets.
        stop(BENCH_2),
        HomeAction::PlaceShelf { plot: PlotId(9) },
        HomeAction::BuildUse { use_id: unknown() },
        HomeAction::AnswerEvent {
            id: unknown(),
            choice: unknown(),
            bench: None,
            project: None,
        },
    ] {
        player.choose(refused.clone());
        assert_ne!(refusal(player.sim.events()), None, "{refused:?}");
        assert_eq!(player.page(1).lines, [], "{refused:?}");
    }
}

/// Checks a whole Month: a page a day, whose sum is the change of the purse.
fn assert_books_the_whole_month(player: &Player) {
    let days: Vec<_> = player.book().pages().iter().map(|page| page.day).collect();
    assert_eq!(days, (1..=MONTH_DAYS).collect::<Vec<_>>());
    let mut purse = home().ledger().aether;
    for page in player.book().pages() {
        purse += page.aether();
        assert_eq!(purse, page.purse, "day {}: {page:?}", page.day);
    }
    assert_eq!(purse, player.sim.ledger().aether);
}

#[test]
fn a_whole_month_has_a_page_a_day_and_every_aether_has_its_source() {
    for (log, pack) in [
        (TWO_TOPICS, Some(test_pack())),
        (STORM_SALT_FIRST, Some(test_pack())),
        (FREE_USE, None),
    ] {
        let (player, _) = played(log, pack);
        assert!(player.sim.ledger().closed);
        assert_books_the_whole_month(&player);
        let ledger = player.sim.ledger();
        assert_eq!(player.book().check(ledger, player.sim.data()), Ok(()));
    }
}

/// `TWO_TOPICS` with the commands no recorded Month has: both Trials chosen, a lead picked, the
/// battle started again, the nets stopped and assigned again, and a use built.
fn month_of_every_command() -> HomeLog {
    let mut log = HomeLog::from_text(TWO_TOPICS).unwrap();
    let first_lead = two_topics_month()
        .sim
        .ledger()
        .question
        .as_ref()
        .unwrap()
        .leads[0]
        .clone();
    let trial = |discovery: &str, manner| HomeAction::ChooseTrial {
        discovery: discovery.into(),
        manner,
    };
    let nets = HomeAction::Assign {
        bench: BENCH_2,
        job: JobChoice::MendingNets,
    };
    let build = HomeAction::BuildUse {
        use_id: "PLA-2c.Planet".into(),
    };
    let more = [
        (dawn_of(5) + 1, trial("PLA-2c", TrialManner::Closed)),
        (dawn_of(15) + 1, trial("PLA-2d", TrialManner::Open)),
        (dawn_of(16), HomeAction::StartWeighing),
        (dawn_of(21) + 2, stop(BENCH_2)),
        (dawn_of(21) + 3, nets),
        (dawn_of(25) + 1, HomeAction::PickLead { card: first_lead }),
        (dawn_of(46) + 1, build),
    ];
    let more = more.map(|(tick, action)| HomeCommand { tick, action });
    // Of commands on one tick the new ones go first: the sort is stable.
    let mut commands = more.to_vec();
    commands.append(&mut log.commands);
    commands.sort_by_key(|command| command.tick);
    log.commands = commands;
    log
}

#[test]
fn every_kind_of_command_tells_what_it_did_to_the_purse() {
    let log = month_of_every_command();
    let mut kinds: Vec<Discriminant<HomeAction>> = vec![];
    for command in &log.commands {
        let kind = discriminant(&command.action);
        if !kinds.contains(&kind) {
            kinds.push(kind);
        }
    }
    assert_eq!(kinds.len(), 14, "all of them");
    // `Player` checks each of them and each step of the clock.
    let (player, _) = played_log(&log, Some(test_pack()));
    assert!(player.sim.ledger().closed);
    assert_books_the_whole_month(&player);
}

/// Recorded before a home held a day book.
#[test]
fn commands_applied_one_at_a_time_give_the_recorded_state_hashes() {
    for (log, hashes, pack) in [
        (
            TWO_TOPICS,
            include_str!("fixtures/two_topics_four_aims.hashes"),
            Some(test_pack()),
        ),
        (
            FREE_USE,
            include_str!("fixtures/free_use_close.hashes"),
            None,
        ),
    ] {
        let (_, recorded) = read_fixture(hashes).unwrap();
        assert_lines_match(&recorded, &played(log, pack).1);
    }
}

#[test]
fn the_day_of_the_fever_reads_as_the_player_lived_it() {
    let (player, _) = played(FREE_USE, None);
    let id = || "fever-on-a-terrace".to_owned();
    let page = player.page(24);
    let answered = Fact::EventAnswered {
        id: id(),
        choice: "courier".into(),
        target: None,
    };
    let paid = with(answered, -40);
    let banked = with(income(), 15);
    let opened = free(Fact::EventOpened { id: id() });
    assert_eq!(page.lines, [opened, paid.clone(), banked.clone()]);
    assert_eq!(page.parts().collect::<Vec<_>>(), [&paid, &banked]);
    assert_eq!(page.aether(), aether(-25));
}

#[test]
fn the_dawn_that_closes_the_month_stands_on_its_last_day() {
    let player = two_topics_month();
    let last = player.page(MONTH_DAYS);
    for fact in [Fact::LampOut, Fact::MonthClosed] {
        assert!(last.lines.contains(&free(fact)), "{last:?}");
    }
}

#[test]
fn the_calendar_of_a_played_month_has_a_sign_on_each_day_that_had_something() {
    let player = two_topics_month();
    let days = calendar(player.book(), &player.sim.docket());
    assert_eq!(days.len(), usize::from(MONTH_DAYS));
    assert!(days.iter().all(|day| day.purse.is_some()));
    for (day, sign) in [
        (1, Some(DayKind::Bench)),
        (2, None),
        (15, Some(DayKind::Battle)),
        (19, Some(DayKind::Event)),
        (45, Some(DayKind::Close)),
    ] {
        assert_eq!(days[day - 1].sign(), sign, "day {day}");
    }
}

#[test]
fn a_book_is_the_same_after_it_is_written_as_text_and_read() {
    let book = two_topics_month().book().clone();
    let text = ron::to_string(&book).unwrap();
    assert_eq!(ron::from_str::<DayBook>(&text), Ok(book));
}

/// A page with every kind of fact and all its fields, as players' files hold it. Never change a row:
/// a book written in this form must always load.
const EVERY_FACT: &str = r#"
(fact:Income(by_events:[(id:"mist-net-tear",aether:-300)]),aether:600)
(fact:EventIncomeEnded(id:"mist-net-tear"))
(fact:JobPaid(job:Research(discovery:"PLA-2c")),aether:-12000)
(fact:WorkBegun(bench:0,job:Research(discovery:"PLA-2c")))
(fact:WorkResumed(bench:1,job:ReadyUse(use_id:"PLA-2c.People")))
(fact:WorkStopped(bench:0,job:AskQuestion))
(fact:WorkDone(bench:1,job:MendingNets),aether:3600)
(fact:BenchAway(bench:1,back_on:27))
(fact:BenchBack(bench:1),aether:2700)
(fact:TrialHeld(job:AskQuestion))
(fact:TrialChosen(discovery:"PLA-2d",manner:Open,by_default:false))
(fact:LeadsDrawn(leads:["arxiv:fixture.01","arxiv:fixture.02"]))
(fact:LeadPicked(card:"arxiv:fixture.01",by_default:true))
(fact:ShelfPlaced(plot:0),aether:-5400)
(fact:ShelfBuilt(plot:1))
(fact:TenderFiled(faction:Ironcrown,area:People,by_keepers:false))
(fact:WentToWeighing)
(fact:Weighed(result:Carried))
(fact:SayRead(holder:Some(Tidewardens),area:Science))
(fact:QuietSayNamed(discovery:"PLA-2d",area:War))
(fact:UseBuilt(use_id:"PLA-2c.Planet",from:Button),aether:-6000)
(fact:MarkSet(mark:"Open Almanac"))
(fact:AetherBanked(from:Weighing),aether:18000)
(fact:LampOut)
(fact:EchoFired)
(fact:EventOpened(id:"fever-on-a-terrace"))
(fact:EventAnswered(id:"fever-on-a-terrace",choice:"nurse",target:Some(Bench(1))))
(fact:MeasureMoved(measure:Hearth,delta:1,cause:Shelf(plot:1)))
(fact:TrustMoved(faction:Ironcrown,delta:-2))
(fact:MonthClosed)
(fact:Income())
(fact:SayRead(holder:None,area:Planet))
(fact:TrialChosen(discovery:"PLA-2c",manner:Closed,by_default:true))
(fact:UseBuilt(use_id:"PLA-2c.Science",from:Say))
(fact:AetherBanked(from:QuietSay),aether:6000)
(fact:EventAnswered(id:"mist-net-tear",choice:"leave"))
(fact:EventAnswered(id:"old-script-found",choice:"give",target:Some(Job(MendingNets))))
(fact:MeasureMoved(measure:Guard,delta:-1,cause:Use(use_id:"PLA-2c.People",from:Button)))
(fact:MeasureMoved(measure:Hearth,delta:-1,cause:Event(id:"mist-net-tear",choice:"leave")))
(fact:MeasureMoved(measure:Hearth,delta:1,cause:EventEnded(id:"mist-net-tear")))
(fact:MeasureMoved(measure:Hearth,delta:1,cause:Echo))
(fact:MeasureMoved(measure:Accord,delta:1,cause:Trust(faction:Ironcrown,delta:2,reason:OpenTrial)))
"#;

/// The row of `EVERY_FACT` that shows each kind first. A new kind of fact needs a row and an arm.
fn row_of(fact: &Fact) -> usize {
    match fact {
        Fact::Income { .. } => 0,
        Fact::EventIncomeEnded { .. } => 1,
        Fact::JobPaid { .. } => 2,
        Fact::WorkBegun { .. } => 3,
        Fact::WorkResumed { .. } => 4,
        Fact::WorkStopped { .. } => 5,
        Fact::WorkDone { .. } => 6,
        Fact::BenchAway { .. } => 7,
        Fact::BenchBack { .. } => 8,
        Fact::TrialHeld { .. } => 9,
        Fact::TrialChosen { .. } => 10,
        Fact::LeadsDrawn { .. } => 11,
        Fact::LeadPicked { .. } => 12,
        Fact::ShelfPlaced { .. } => 13,
        Fact::ShelfBuilt { .. } => 14,
        Fact::TenderFiled { .. } => 15,
        Fact::WentToWeighing => 16,
        Fact::Weighed { .. } => 17,
        Fact::SayRead { .. } => 18,
        Fact::QuietSayNamed { .. } => 19,
        Fact::UseBuilt { .. } => 20,
        Fact::MarkSet { .. } => 21,
        Fact::AetherBanked { .. } => 22,
        Fact::LampOut => 23,
        Fact::EchoFired => 24,
        Fact::EventOpened { .. } => 25,
        Fact::EventAnswered { .. } => 26,
        Fact::MeasureMoved { .. } => 27,
        Fact::TrustMoved { .. } => 28,
        Fact::MonthClosed => 29,
    }
}
const KINDS_OF_FACT: usize = 30;

#[test]
fn every_kind_of_fact_loads_from_the_text_of_players_files_and_is_written_the_same() {
    let rows: Vec<&str> = EVERY_FACT.trim().lines().collect();
    let text = format!("(pages:[(day:12,purse:25500,lines:[{}])])", rows.join(","));
    let book: DayBook = ron::from_str(&text).unwrap();
    assert_eq!(ron::to_string(&book).unwrap(), text);
    let lines = &book.page(12).unwrap().lines;
    let shown: Vec<_> = lines[..KINDS_OF_FACT]
        .iter()
        .map(|line| row_of(&line.fact))
        .collect();
    assert_eq!(shown, (0..KINDS_OF_FACT).collect::<Vec<_>>());
    // All that it names exists.
    let sim = staged(Staged::ProvedDayTwelve);
    assert_eq!(book.check(sim.ledger(), sim.data()), Ok(()));
}

#[test]
fn a_book_that_names_what_the_game_does_not_have_is_refused() {
    let sim = staged(Staged::ProvedDayTwelve);
    let work = r#"(bench:0,job:Research(discovery:"gone"))"#;
    for (fact, unknown) in [
        (r#"Income(by_events:[(id:"gone",aether:1)])"#.into(), "event gone"),
        (r#"EventIncomeEnded(id:"gone")"#.into(), "event gone"),
        (r#"EventOpened(id:"gone")"#.into(), "event gone"),
        (
            r#"EventAnswered(id:"gone",choice:"courier")"#.into(),
            "event gone",
        ),
        (
            r#"EventAnswered(id:"fever-on-a-terrace",choice:"gone")"#.into(),
            "choice gone of event fever-on-a-terrace",
        ),
        (
            r#"EventAnswered(id:"fever-on-a-terrace",choice:"nurse",target:Some(Bench(7)))"#.into(),
            "Bench 8",
        ),
        (
            r#"EventAnswered(id:"old-script-found",choice:"give",target:Some(Job(ReadyUse(use_id:"gone"))))"#.into(),
            "use gone",
        ),
        (
            r#"JobPaid(job:Research(discovery:"gone"))"#.into(),
            "discovery gone",
        ),
        (
            r#"TrialHeld(job:Research(discovery:"gone"))"#.into(),
            "discovery gone",
        ),
        (format!("WorkBegun{work}"), "discovery gone"),
        (format!("WorkResumed{work}"), "discovery gone"),
        (format!("WorkStopped{work}"), "discovery gone"),
        (format!("WorkDone{work}"), "discovery gone"),
        ("WorkBegun(bench:7,job:MendingNets)".into(), "Bench 8"),
        ("WorkResumed(bench:7,job:MendingNets)".into(), "Bench 8"),
        ("WorkStopped(bench:7,job:MendingNets)".into(), "Bench 8"),
        ("WorkDone(bench:7,job:MendingNets)".into(), "Bench 8"),
        ("BenchAway(bench:7,back_on:9)".into(), "Bench 8"),
        ("BenchBack(bench:7)".into(), "Bench 8"),
        (
            r#"TrialChosen(discovery:"gone",manner:Open,by_default:false)"#.into(),
            "discovery gone",
        ),
        ("ShelfPlaced(plot:7)".into(), "Plot 8"),
        ("ShelfBuilt(plot:7)".into(), "Plot 8"),
        (
            r#"QuietSayNamed(discovery:"gone",area:War)"#.into(),
            "discovery gone",
        ),
        (
            r#"QuietSayNamed(discovery:"PLA-2d",area:People)"#.into(),
            "use PLA-2d.People",
        ),
        (r#"UseBuilt(use_id:"gone",from:Say)"#.into(), "use gone"),
        (r#"MarkSet(mark:"gone")"#.into(), "Mark gone"),
        (
            "MeasureMoved(measure:Hearth,delta:1,cause:Shelf(plot:7))".into(),
            "Plot 8",
        ),
        (
            r#"MeasureMoved(measure:Hearth,delta:1,cause:Use(use_id:"gone",from:Say))"#.into(),
            "use gone",
        ),
        (
            r#"MeasureMoved(measure:Hearth,delta:1,cause:EventEnded(id:"gone"))"#.into(),
            "event gone",
        ),
        (
            r#"MeasureMoved(measure:Hearth,delta:1,cause:Event(id:"mist-net-tear",choice:"gone"))"#.into(),
            "choice gone of event mist-net-tear",
        ),
    ] {
        let fact: String = fact;
        let book = book_with(&[12], sim.ledger().aether, &format!("(fact:{fact})"));
        let refused = book.check(sim.ledger(), sim.data()).map_err(|misfit| misfit.to_string());
        let message =
            format!("the day book names, at line 1 of day 12, {unknown}, which this game does not have");
        assert_eq!(refused, Err(message), "{fact}");
    }
}

#[test]
fn a_book_with_a_trial_of_what_the_month_does_not_research_is_refused() {
    let sim = staged(Staged::ProvedDayTwelve);
    let chosen = r#"(fact:TrialChosen(discovery:"PLA-2b",manner:Open,by_default:false))"#;
    let book = book_with(&[12], sim.ledger().aether, chosen);
    let misfit = book.check(sim.ledger(), sim.data()).unwrap_err();
    assert_eq!(
        misfit.to_string(),
        "the day book names, at line 1 of day 12, a Trial of discovery PLA-2b, which this game's Month does not research"
    );
}

#[test]
fn a_book_begun_within_the_month_leaves_the_days_before_empty() {
    let mut sim = home();
    af_home::testkit::to_covenant(&mut sim, Area::Planet, carried(Faction::Tidewardens));
    run_quietly_to_tick(&mut sim, dawn_of(23) + 1);
    let mut player = Player::with_a_new_book(&sim);
    player.run_clock_to(dawn_of(24));
    assert_eq!(player.book().from_day(), Some(23));
    let days = calendar(player.book(), &player.sim.docket());
    let is_empty =
        |day: &af_home::calendar::CalendarDay| day.purse.is_none() && day.kinds.is_empty();
    assert!(days[..22].iter().all(is_empty));
    assert!(days[22].purse.is_some());
}

fn book_with(days: &[Day], purse: Aether60, lines: &str) -> DayBook {
    let pages: Vec<_> = days
        .iter()
        .map(|day| format!("(day:{day},purse:{purse},lines:[{lines}])"))
        .collect();
    ron::from_str(&format!("(pages:[{}])", pages.join(","))).unwrap()
}

#[test]
fn a_book_that_does_not_fit_its_month_is_refused_with_a_message() {
    let sim = staged(Staged::ProvedDayTwelve);
    let today = sim.ledger().day;
    let purse = sim.ledger().aether;
    assert_eq!((today, purse), (12, aether(425)));
    let month_days = MONTH_DAYS;
    let too_much = format!("(fact:LampOut,aether:{})", i64::MAX);
    let too_much = format!("{too_much},{too_much}");
    let too_little = format!("(fact:LampOut,aether:{})", i64::MIN);
    for (book, misfit, message) in [
        (
            book_with(&[12, 13], purse, ""),
            DayBookMisfit::AfterToday { day: 13, today },
            "the day book has a page for day 13, and the save is on day 12",
        ),
        (
            book_with(&[4, 3], purse, ""),
            DayBookMisfit::OutOfOrder { day: 3, after: 4 },
            "the day book has day 3 after day 4",
        ),
        (
            book_with(&[4, 4], purse, ""),
            DayBookMisfit::OutOfOrder { day: 4, after: 4 },
            "the day book has day 4 after day 4",
        ),
        (
            book_with(&[0], purse, ""),
            DayBookMisfit::NotOfTheMonth { day: 0, month_days },
            "the day book has a page for day 0, and the Month has days 1 to 45",
        ),
        (
            book_with(&[46], purse, ""),
            DayBookMisfit::NotOfTheMonth {
                day: 46,
                month_days,
            },
            "the day book has a page for day 46, and the Month has days 1 to 45",
        ),
        (
            book_with(&[12], purse - 1, ""),
            DayBookMisfit::PurseNotTheLedgers {
                day: 12,
                book: purse - 1,
                ledger: purse,
            },
            "the day book ends day 12 with 25499 sixtieths of Aether in the purse, and the save has 25500",
        ),
        (
            book_with(&[12], purse, &too_much),
            DayBookMisfit::AetherBeyondCount(Entry { day: 12, line: 2 }),
            "the day book's Aether is more than can be counted at line 2 of day 12",
        ),
        (
            book_with(&[11, 12], purse, &too_little),
            DayBookMisfit::AetherBeyondCount(Entry { day: 11, line: 1 }),
            "the day book's Aether is more than can be counted at line 1 of day 11",
        ),
    ] {
        assert_eq!(misfit.to_string(), message);
        assert_eq!(book.check(sim.ledger(), sim.data()), Err(misfit));
    }
}

#[test]
fn a_book_that_begins_late_or_is_empty_fits() {
    let sim = staged(Staged::ProvedDayTwelve);
    for days in [&[][..], &[9, 10, 11, 12]] {
        let book = book_with(days, sim.ledger().aether, "");
        assert_eq!(book.check(sim.ledger(), sim.data()), Ok(()));
    }
}

#[test]
fn a_name_the_book_does_not_know_is_refused() {
    let misspelt = "(pages:[(day:1,purse:0,lines:[(fact:Income(by_event:[]),aether:900)])])";
    assert!(ron::from_str::<DayBook>(misspelt).is_err());
}

fn day_one() -> Player {
    let mut player = Player::new(home());
    player.run_clock();
    player.choose_accepted(HomeAction::Dismiss(Prompt::StartCard));
    player
}

#[test]
fn work_begun_and_stopped_a_thousand_times_keeps_the_page_as_long_as_once() {
    let mut player = day_one();
    player.choose_accepted(assign("PLA-2c"));
    let once = player.page(1).clone();
    // The nets began, Long Count was paid for and began.
    assert_eq!(once.lines.len(), 3);
    for _ in 0..1_000 {
        player.choose_accepted(stop(BENCH_1));
        player.choose_accepted(assign("PLA-2c"));
    }
    assert_eq!(player.page(1), &once);
}

#[test]
fn a_job_replaced_on_its_day_keeps_its_price_on_the_page() {
    let mut player = day_one();
    player.choose_accepted(assign("PLA-2c"));
    player.choose_accepted(stop(BENCH_1));
    player.choose_accepted(assign("PLA-2d"));
    let page = player.page(1);
    assert_eq!(
        page.lines,
        [
            begun(BENCH_2, Job::MendingNets),
            with(Fact::JobPaid { job: long_count() }, -200),
            stopped(BENCH_1, long_count()),
            with(Fact::JobPaid { job: storm_salt() }, -200),
            begun(BENCH_1, storm_salt()),
        ]
    );
    assert_eq!((page.aether(), page.purse), (aether(-400), 0));
}

#[test]
fn a_battle_started_a_thousand_times_does_not_lengthen_the_page() {
    let mut sim = home();
    to_gate(&mut sim, Area::People);
    let mut player = Player::with_a_new_book(&sim);
    for _ in 0..1_000 {
        player.choose_accepted(HomeAction::StartWeighing);
    }
    assert_eq!(player.page(15).lines, []);
}

#[test]
fn the_fixed_nets_tell_that_they_began_by_themselves() {
    let player = two_topics_month();
    let began = begun(BENCH_2, Job::MendingNets);
    assert_eq!(player.page(1).lines.first(), Some(&began));
    let done = with(
        Fact::WorkDone {
            bench: BENCH_2,
            job: Job::MendingNets,
        },
        60,
    );
    let of_the_nets = |line: &&Line| **line == began || **line == done;
    let day_10: Vec<_> = player.page(10).lines.iter().filter(of_the_nets).collect();
    assert_eq!(day_10, [&done, &began]);
    // The last fixed round ends after the nets are the player's to assign.
    assert!(player.page(20).lines.contains(&done));
    assert!(!player.page(20).lines.contains(&began));
}

/// Just after the dawn of day 3, Long Count at work on Bench 1 since day 1.
fn long_count_on_day_three() -> Player {
    let mut player = day_one();
    player.choose_accepted(assign("PLA-2c"));
    player.run_clock_to(dawn_of(3) + 1);
    player
}

#[test]
fn a_job_stopped_and_resumed_on_one_day_leaves_the_day_quiet() {
    let mut player = long_count_on_day_three();
    player.choose_accepted(stop(BENCH_1));
    assert_eq!(player.page(3).lines, [stopped(BENCH_1, long_count())]);
    player.choose_accepted(assign("PLA-2c"));
    assert_eq!(player.page(3).lines, []);
    player.run_clock_to(dusk_of(3) + 1);
    assert!(player.page(3).is_quiet());
}

#[test]
fn a_job_resumed_on_a_later_day_is_not_told_as_begun() {
    let mut player = long_count_on_day_three();
    player.choose_accepted(stop(BENCH_1));
    player.run_clock_to(dawn_of(5) + 1);
    player.choose_accepted(assign("PLA-2c"));
    assert_eq!(player.page(5).lines, [resumed(BENCH_1, long_count())]);
    player.choose_accepted(stop(BENCH_1));
    assert_eq!(player.page(5).lines, []);
}

#[test]
fn a_job_resumed_after_another_was_tried_leaves_only_the_other_on_the_page() {
    let mut player = long_count_on_day_three();
    player.choose_accepted(stop(BENCH_1));
    player.choose_accepted(assign("PLA-2d"));
    player.choose_accepted(stop(BENCH_1));
    player.choose_accepted(assign("PLA-2c"));
    let paid = with(Fact::JobPaid { job: storm_salt() }, -200);
    let tried = [paid, stopped(BENCH_1, storm_salt())];
    assert_eq!(player.page(3).lines, tried);
}

/// What the answer `choice` to event `id` was used on, with both Benches at work since day 1.
fn target_of(id: &str, choice: &str, picks: (Option<BenchId>, Option<ProjectId>)) -> Fact {
    let mut player = Player::with_a_new_book(&staged(Staged::ShelfDayEight));
    open_event(&mut player.sim, id);
    let (bench, project) = picks;
    player.choose_accepted(HomeAction::AnswerEvent {
        id: id.into(),
        choice: choice.into(),
        bench,
        project,
    });
    let mut lines = player.page(8).lines.iter();
    let answered = lines.find(|line| matches!(line.fact, Fact::EventAnswered { .. }));
    answered.unwrap().fact.clone()
}

#[test]
fn an_answer_names_the_bench_or_the_job_it_was_used_on() {
    let nets = staged(Staged::ShelfDayEight).ledger().benches[1].project;
    for (id, choice, picks, target) in [
        (
            "fever-on-a-terrace",
            "nurse",
            (Some(BENCH_2), None),
            Some(ChoiceTarget::Bench(BENCH_2)),
        ),
        (
            "old-script-found",
            "give",
            (None, nets),
            Some(ChoiceTarget::Job(Job::MendingNets)),
        ),
        // The rules take the days from the job that has done most, and of two alike from Bench 1's.
        (
            "proof-hall-failure",
            "lose-days",
            (None, None),
            Some(ChoiceTarget::Job(long_count())),
        ),
        // This choice needs no Bench, so the rules ignore the one picked.
        ("fever-on-a-terrace", "courier", (Some(BENCH_2), None), None),
    ] {
        let expected = Fact::EventAnswered {
            id: id.into(),
            choice: choice.into(),
            target,
        };
        assert_eq!(target_of(id, choice, picks), expected);
    }
}

#[test]
fn a_day_whose_income_an_event_lowers_is_not_quiet_and_says_why() {
    // The torn net is left on day 30: 5 Aether a day less, to the dusk of day 39.
    let (player, _) = played(FREE_USE, None);
    let id = || "mist-net-tear".to_owned();
    let list = day_list(player.book(), player.sim.ledger(), player.sim.data());
    let taken = EventIncome {
        id: id(),
        aether: aether(-5),
    };
    for day in 30..40 {
        let page = player.page(day);
        assert!(list.contains(&ListEntry::Day(page)), "day {day}");
        let by_events = vec![taken.clone()];
        let lowered = Fact::Income { by_events };
        assert!(page.lines.iter().any(|line| line.fact == lowered));
    }
    let over = free(Fact::EventIncomeEnded { id: id() });
    let days_over = player.book().pages().iter();
    let days_over = days_over.filter(|page| page.lines.contains(&over));
    assert_eq!(days_over.map(|page| page.day).collect::<Vec<_>>(), [40]);
    assert!(player.page(41).is_quiet());
    let days = calendar(player.book(), &player.sim.docket());
    assert_eq!(
        (days[34].sign(), days[39].sign()),
        (None, Some(DayKind::Event))
    );
}

#[test]
fn a_shelf_due_today_is_ahead_until_its_dawn_has_been_stepped() {
    let mut player = day_one();
    player.choose_accepted(HomeAction::PlaceShelf { plot: PlotId(0) });
    let mut sim = player.sim;
    run_to_dawn(&mut sim, 5);
    assert_eq!(next_marked_day(&sim.docket(), sim.tick()), Some(5));
    sim.step(&[]);
    // The nets pay on day 10.
    assert_eq!(next_marked_day(&sim.docket(), sim.tick()), Some(10));
}

/// The whole Months played by hand: each log with its pack.
fn whole_months() -> [(HomeLog, Option<SlicePack>); 3] {
    let free_use = HomeLog::from_text(FREE_USE).unwrap();
    let salt_first = HomeLog::from_text(STORM_SALT_FIRST).unwrap();
    [
        (month_of_every_command(), Some(test_pack())),
        (salt_first, Some(test_pack())),
        (free_use, None),
    ]
}

#[test]
fn the_replay_of_a_log_writes_the_same_book_as_the_play() {
    for (log, pack) in whole_months() {
        let mut replayed = begun_as(&log, pack.clone());
        replay_steps(&mut replayed, &log, HomeTick::MAX, |_, _| {});
        let (played, _) = played_log(&log, pack);
        assert_eq!(replayed.state_hash(), played.sim.state_hash());
        assert_eq!(replayed.day_book(), played.book());
        assert_books_the_whole_month(&played);
    }
}

#[test]
fn a_home_with_a_book_and_one_without_have_the_same_hash_at_each_step() {
    for (log, pack) in whole_months() {
        let mut with_book = begun_as(&log, pack);
        replay_steps(&mut with_book, &log, dawn_of(9), |_, _| {});
        let mut without = reloaded(&with_book, DayBook::default());
        assert_eq!(without.day_book().from_day(), Some(with_book.ledger().day));

        let hashes = hash_of_each_step(&mut with_book, &log);
        assert_eq!(hashes, hash_of_each_step(&mut without, &log));
        assert!(with_book.ledger().closed && hashes.len() > 5_000);
        assert_ne!(with_book.day_book(), without.day_book());
    }
}

fn hash_of_each_step(sim: &mut HomeSim, log: &HomeLog) -> Vec<u64> {
    let mut hashes = vec![];
    replay_steps(sim, log, HomeTick::MAX, |_, sim| {
        hashes.push(sim.state_hash());
    });
    hashes
}

#[test]
fn a_new_month_begins_a_book_of_its_own_and_the_finished_one_keeps_its_book() {
    let finished = two_topics_month().sim;
    let mut next = Player::new(month_after(&finished));
    assert!(next.book().is_empty());
    next.run_clock();
    assert_eq!(next.book().pages().len(), 1);
    assert_eq!(next.book().from_day(), Some(1));

    let loaded = reloaded(&finished, finished.day_book().clone());
    assert_eq!(loaded.day_book(), finished.day_book());
    assert_eq!(loaded.day_book().pages().len(), usize::from(MONTH_DAYS));
}

#[test]
fn a_command_given_while_a_card_holds_the_clock_is_written_on_that_day() {
    let mut player = Player::with_a_new_book(&staged(Staged::ShelfDayEight));
    open_event(&mut player.sim, "fever-on-a-terrace");
    let held_at = player.sim.tick();
    for _ in 0..5 {
        player.run_clock();
    }
    assert_eq!(
        (player.sim.tick(), player.page(8).lines.len()),
        (held_at, 0)
    );
    player.choose_accepted(HomeAction::AnswerEvent {
        id: "fever-on-a-terrace".into(),
        choice: "courier".into(),
        bench: None,
        project: None,
    });
    assert_eq!(player.book().pages().len(), 1);
    assert_eq!(player.page(8).aether(), aether(-40));
}

/// Two commands of one step, each with its own price: one moment for the step would tell the
/// whole price twice.
#[test]
fn each_command_of_one_step_is_a_moment_of_its_own() {
    let mut sim = day_one().sim;
    let tick = sim.tick();
    let shelf = HomeAction::PlaceShelf { plot: PlotId(0) };
    let commands = [shelf, assign("PLA-2c")].map(|action| HomeCommand { tick, action });
    sim.step(&commands);
    assert_eq!(refusal(sim.events()), None);
    let page = sim.day_book().page(1).unwrap();
    let costs: Vec<_> = page.parts().map(|line| &line.fact).collect();
    let (placed, paid) = (
        Fact::ShelfPlaced { plot: PlotId(0) },
        Fact::JobPaid { job: long_count() },
    );
    assert_eq!(costs, [&placed, &paid]);
    assert_eq!(page.aether(), sim.ledger().aether - home().ledger().aether);
}

/// The size is for the report: run with `--show-output`.
#[test]
fn the_book_of_a_whole_month_stays_small_in_the_save() {
    for (log, pack) in whole_months() {
        let sim = played_log(&log, pack).0.sim;
        let without = SaveFile {
            day_book: DayBook::default(),
            ..sim.save()
        };
        let (with_book, without) = (save_text(&sim.save()).len(), save_text(&without).len());
        println!("a finished Month's save: {with_book} bytes, {without} without its book");
        assert!(with_book - without < 64 * 1024);
    }
}
