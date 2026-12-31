//! The day book: which command and event writes which line, and a whole Month in it.

use af_cards::{
    pack::SlicePack,
    testkit::test_pack,
    use_row::{Area, Measure},
};
use af_home::{
    calendar::{DayKind, calendar},
    command::{HomeAction, HomeCommand, HomeEvent, HomeRefusal, Prompt},
    day_book::{AetherSource, Before, DayBook, DayBookMisfit, Fact, Line, Moment, Page},
    ids::{BenchId, PlotId, ProjectId},
    jobs::JobChoice,
    ledger::{Job, Ledger, TrialManner},
    measures::{BuildFrom, Cause, CauseLine},
    sim::HomeSim,
    testkit::{
        Staged, carried, home, home_with, refusal, run_quietly_to_tick, staged, to_gate,
        weighing_report,
    },
    time::{Day, dawn_of},
    trace::{HomeLog, hash_line_after},
    weighing::ResultName,
};
use af_sim::{
    fixed::{Aether60, aether},
    ids::Faction,
    outcome::EndReason,
    trace::{assert_lines_match, read_fixture},
};

const BENCH_1: BenchId = BenchId(0);
const BENCH_2: BenchId = BenchId(1);
const MONTH_DAYS: Day = 45;

/// A home and its day book, written as `HomeSim` is to write it: a moment for each command and
/// one for the clock.
struct Player {
    sim: HomeSim,
    book: DayBook,
}

impl Player {
    fn new(sim: HomeSim) -> Self {
        Self {
            sim,
            book: DayBook::default(),
        }
    }

    fn choose(&mut self, action: HomeAction) {
        let before = Before::of(self.sim.ledger());
        self.sim.apply_held(&[HomeCommand {
            tick: self.sim.tick(),
            action: action.clone(),
        }]);
        let is_accepted = refusal(self.sim.events()).is_none();
        self.record(before, is_accepted.then_some(&action));
    }

    fn choose_accepted(&mut self, action: HomeAction) {
        self.choose(action);
        assert_eq!(refusal(self.sim.events()), None);
    }

    fn run_clock(&mut self) {
        let before = Before::of(self.sim.ledger());
        self.sim.step(&[]);
        self.record(before, None);
    }

    fn record(&mut self, before: Before, accepted: Option<&HomeAction>) {
        self.book.record(&Moment {
            before,
            accepted,
            events: self.sim.events(),
            after: self.sim.ledger(),
            data: self.sim.data(),
        });
    }

    /// Plays `log` to its end and returns the hash lines of the Month.
    fn replay(&mut self, log: &HomeLog) -> Vec<String> {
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
        self.book.page(day).unwrap()
    }
}

fn played(log: &str, pack: Option<SlicePack>) -> (Player, Vec<String>) {
    let log = HomeLog::from_text(log).unwrap();
    let mut player = Player::new(home_with(home().data().clone(), log.setup.clone(), pack));
    let hashes = player.replay(&log);
    (player, hashes)
}

const TWO_TOPICS: &str = include_str!("fixtures/two_topics_four_aims.log");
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

fn long_count() -> Job {
    Job::Research {
        discovery: "PLA-2c".into(),
    }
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
fn lines_of(accepted: Option<&HomeAction>, events: &[HomeEvent], cost: Aether60) -> Vec<Line> {
    let sim = staged(Staged::DayOneWork);
    let after = Ledger {
        aether: sim.ledger().aether - cost,
        ..sim.ledger().clone()
    };
    let mut book = DayBook::default();
    book.record(&Moment {
        before: Before::of(sim.ledger()),
        accepted,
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
            assign("PLA-2c"),
            vec![
                with(Fact::JobPaid { job: long_count() }, -40),
                free(Fact::WorkBegun {
                    bench: BENCH_1,
                    job: long_count(),
                }),
            ],
        ),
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
fn work_begun_for_nothing_and_work_stopped_write_one_line_without_aether() {
    let begun = free(Fact::WorkBegun {
        bench: BENCH_1,
        job: long_count(),
    });
    assert_eq!(lines_of(Some(&assign("PLA-2c")), &[], 0), [begun]);
    let stopped = free(Fact::WorkStopped {
        bench: BENCH_1,
        job: long_count(),
    });
    let stop = HomeAction::Stop { bench: BENCH_1 };
    assert_eq!(lines_of(Some(&stop), &[], 0), [stopped]);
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
    let bench_1_work = staged(Staged::DayOneWork).ledger().benches[0].project;
    let project = bench_1_work.unwrap();
    let hearth = CauseLine {
        measure: Measure::Hearth,
        delta: 1,
        day: 1,
        cause: Cause::Echo,
    };
    vec![
        (
            HomeEvent::Dusk { banked: aether(15) },
            with(Fact::Income, 15),
        ),
        (
            HomeEvent::ProjectDone {
                project,
                job: long_count(),
            },
            free(Fact::WorkDone { job: long_count() }),
        ),
        (
            HomeEvent::ProjectDone {
                project,
                job: Job::MendingNets,
            },
            with(
                Fact::WorkDone {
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
    let mut player = Player::new(staged(Staged::DayOneWork));
    player.choose(assign("PLA-2d"));
    assert_eq!(refusal(player.sim.events()), Some(HomeRefusal::BenchBusy));
    assert_eq!(player.page(1).lines, []);
}

/// Checks a whole Month: a page a day, whose parts are the change of the purse.
fn assert_books_the_whole_month(player: &Player) {
    let days: Vec<_> = player.book.pages().iter().map(|page| page.day).collect();
    assert_eq!(days, (1..=MONTH_DAYS).collect::<Vec<_>>());
    let mut purse = home().ledger().aether;
    for page in player.book.pages() {
        let parts: Aether60 = page.parts().map(|part| part.aether).sum();
        assert_eq!(parts, page.aether(), "day {}", page.day);
        assert_eq!(purse + parts, page.purse, "day {}: {page:?}", page.day);
        purse = page.purse;
    }
    assert_eq!(purse, player.sim.ledger().aether);
}

#[test]
fn a_whole_month_has_a_page_a_day_and_every_aether_has_its_source() {
    for (log, pack) in [
        (TWO_TOPICS, Some(test_pack())),
        (
            include_str!("fixtures/storm_salt_first.log"),
            Some(test_pack()),
        ),
        (FREE_USE, None),
    ] {
        let (player, _) = played(log, pack);
        assert!(player.sim.ledger().closed);
        assert_books_the_whole_month(&player);
        let ledger = player.sim.ledger();
        assert_eq!(player.book.check(ledger, player.sim.data()), Ok(()));
    }
}

#[test]
fn a_month_with_a_book_has_the_state_hashes_it_was_recorded_with_without_one() {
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
    };
    assert_eq!(
        page.lines,
        [
            free(Fact::EventOpened { id: id() }),
            with(answered, -40),
            with(Fact::Income, 15)
        ]
    );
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
    let days = calendar(&player.book, &player.sim.docket());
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
    let book = two_topics_month().book;
    let text = ron::to_string(&book).unwrap();
    assert_eq!(ron::from_str::<DayBook>(&text), Ok(book));
}

#[test]
fn a_book_begun_within_the_month_leaves_the_days_before_empty() {
    let mut sim = home();
    af_home::testkit::to_covenant(&mut sim, Area::Planet, carried(Faction::Tidewardens));
    run_quietly_to_tick(&mut sim, dawn_of(23) + 1);
    let mut player = Player::new(sim);
    assert_eq!(player.book.from_day(), None);
    while player.sim.tick() < dawn_of(24) {
        player.run_clock();
    }
    assert_eq!(player.book.from_day(), Some(23));
    let days = calendar(&player.book, &player.sim.docket());
    let is_empty =
        |day: &af_home::calendar::CalendarDay| day.purse.is_none() && day.kinds.is_empty();
    assert!(days[..22].iter().all(is_empty));
    assert!(days[22].purse.is_some());
}

fn book_with_pages_for(days: &[Day]) -> DayBook {
    let pages: Vec<_> = days
        .iter()
        .map(|day| format!("(day:{day},purse:0,lines:[])"))
        .collect();
    ron::from_str(&format!("(pages:[{}])", pages.join(","))).unwrap()
}

#[test]
fn a_book_that_does_not_fit_its_month_is_refused_with_a_message() {
    let sim = staged(Staged::ProvedDayTwelve);
    let today = sim.ledger().day;
    assert_eq!(today, 12);
    for (days, misfit, message) in [
        (
            vec![12, 13],
            DayBookMisfit::AfterToday { day: 13, today },
            "the day book has a page for day 13, and the save is on day 12",
        ),
        (
            vec![4, 3],
            DayBookMisfit::OutOfOrder { day: 3, after: 4 },
            "the day book has day 3 after day 4",
        ),
        (
            vec![4, 4],
            DayBookMisfit::OutOfOrder { day: 4, after: 4 },
            "the day book has day 4 after day 4",
        ),
        (
            vec![0],
            DayBookMisfit::NotOfTheMonth {
                day: 0,
                month_days: MONTH_DAYS,
            },
            "the day book has a page for day 0, and the Month has days 1 to 45",
        ),
        (
            vec![46],
            DayBookMisfit::NotOfTheMonth {
                day: 46,
                month_days: MONTH_DAYS,
            },
            "the day book has a page for day 46, and the Month has days 1 to 45",
        ),
    ] {
        let refused = book_with_pages_for(&days).check(sim.ledger(), sim.data());
        assert_eq!(refused, Err(misfit));
        assert_eq!(misfit.to_string(), message);
    }
}

#[test]
fn a_book_that_begins_late_or_is_empty_fits() {
    let sim = staged(Staged::ProvedDayTwelve);
    for days in [&[][..], &[9, 10, 11, 12]] {
        let book = book_with_pages_for(days);
        assert_eq!(book.check(sim.ledger(), sim.data()), Ok(()));
    }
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
    assert_eq!(once.lines.len(), 2);
    for _ in 0..1_000 {
        player.choose_accepted(HomeAction::Stop { bench: BENCH_1 });
        player.choose_accepted(assign("PLA-2c"));
    }
    assert_eq!(player.page(1), &once);
}

#[test]
fn a_job_replaced_on_its_day_keeps_its_price_on_the_page() {
    let mut player = day_one();
    player.choose_accepted(assign("PLA-2c"));
    player.choose_accepted(HomeAction::Stop { bench: BENCH_1 });
    player.choose_accepted(assign("PLA-2d"));
    let storm_salt = || Job::Research {
        discovery: "PLA-2d".into(),
    };
    let page = player.page(1);
    assert_eq!(
        page.lines,
        [
            with(Fact::JobPaid { job: long_count() }, -200),
            with(Fact::JobPaid { job: storm_salt() }, -200),
            free(Fact::WorkBegun {
                bench: BENCH_1,
                job: storm_salt(),
            })
        ]
    );
    assert_eq!((page.aether(), page.purse), (aether(-400), 0));
}

#[test]
fn a_battle_started_a_thousand_times_does_not_lengthen_the_page() {
    let mut sim = home();
    to_gate(&mut sim, Area::People);
    let mut player = Player::new(sim);
    for _ in 0..1_000 {
        player.choose_accepted(HomeAction::StartWeighing);
    }
    assert_eq!(player.page(15).lines, []);
}
