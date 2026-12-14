//! Read-only projections for the Home Table.

use super::text::{HomeText, area_name};
use af_cards::use_row::Area;
use af_home::{
    data::HomeData,
    ids::{BenchId, PlotId},
    ledger::{DiscoveryState, Job},
    sim::HomeSim,
    time::BenchDays,
};

pub fn ring_lit(done: BenchDays, needed: BenchDays, segments: u16) -> u16 {
    if needed == 0 {
        return 0;
    }
    (u32::from(done.min(needed)) * u32::from(segments) / u32::from(needed)) as u16
}

#[derive(Debug, PartialEq, Eq)]
pub struct HallLine {
    pub bench: BenchId,
    pub line: String,
    pub ring_lit: u16,
    pub case: bool,
}

pub fn hall_lines(sim: &HomeSim, text: &HomeText, segments: u16) -> [HallLine; 2] {
    let ledger = sim.ledger();
    let data = sim.data();
    let research_bench = BenchId(data.jobs.long_count.bench);

    ledger.benches.map(|bench| {
        let project = bench.project.map(|id| &ledger.projects[&id]).or_else(|| {
            if bench.id == research_bench {
                ledger.projects.values().find(|project| {
                    project.bench.is_none() && matches!(project.job, Job::Research { .. })
                })
            } else {
                None
            }
        });
        let number = (u16::from(bench.id.0) + 1).to_string();
        let (line, ring_lit) = match project {
            Some(project) => {
                let key = if project.bench.is_some() {
                    "hall.working"
                } else {
                    "hall.paused"
                };
                let line = text
                    .line(key)
                    .replace("{bench}", &number)
                    .replace("{done}", &project.done.to_string())
                    .replace("{needed}", &project.needed.to_string())
                    .replace("{job}", job_label(&project.job, data, text));
                (line, ring_lit(project.done, project.needed, segments))
            }
            None => (text.line("hall.idle").replace("{bench}", &number), 0),
        };
        HallLine {
            bench: bench.id,
            line,
            ring_lit,
            case: bench.id == BenchId(0)
                && ledger.discoveries.get("PLA-2c") == Some(&DiscoveryState::Proved),
        }
    })
}

fn job_label<'a>(job: &Job, data: &'a HomeData, text: &'a HomeText) -> &'a str {
    match job {
        Job::Research { discovery } => &data.entry(discovery).expect("validated research row").name,
        Job::MendingNets => text.line("jobs.mending_nets"),
        Job::ReadyUse { .. } => text.line("jobs.ready_use"),
        Job::AskQuestion => unreachable!("Ask a question is introduced in M16"),
    }
}

/// Whether the sealed case rests at the Vault door: from the filing of a Tender on (M12-10).
/// While Long Count is only `Proved` it stands at Bench 1's hall.
pub fn case_at_vault(state: &DiscoveryState) -> bool {
    use DiscoveryState::*;
    match state {
        Sealed | Docketed | Weighed | Covenanted | Free => true,
        Open | Running | Proved => false,
    }
}

/// The Tender card's Confirm for a picked seal: "Confirm: break the People seal".
pub fn confirm_label(area: Area, text: &HomeText) -> String {
    text.line("tender_card.confirm")
        .replace("{area}", area_name(area, text))
}

#[derive(Debug, PartialEq, Eq)]
pub struct ShelfView {
    pub plot: PlotId,
    pub built: bool,
    pub line: String,
}

pub fn shelf_views(sim: &HomeSim, _text: &HomeText) -> Vec<ShelfView> {
    let delay = sim.data().shelf.appears_after_days;
    let mut views: Vec<_> = sim
        .ledger()
        .shelves
        .iter()
        .map(|shelf| {
            // The shelf text keys arrive with the rest of the Table wiring.
            let line = if shelf.built {
                "Garden shelf".into()
            } else {
                let ready_day = shelf.placed_day + delay;
                format!("Garden shelf: ready on day {ready_day}")
            };
            ShelfView {
                plot: shelf.plot,
                built: shelf.built,
                line,
            }
        })
        .collect();
    views.sort_unstable_by_key(|view| view.plot);
    views
}

#[cfg(test)]
mod tests {
    use super::*;
    use af_home::{
        command::HomeAction,
        sim::HomeSetup,
        testkit::{act, act_nothing, dismiss_start_card, home, home_with, run_to_tick, start_day1},
        time::{dawn_of, dusk_of},
    };

    fn hall_text() -> HomeText {
        HomeText::parse(
            r#"{
                "jobs.mending_nets": (text: "Mending nets"),
                "jobs.ready_use": (text: "Ready a use"),
                "hall.working": (text: "Bench {bench}: {job} {done} / {needed}"),
                "hall.paused": (text: "Bench {bench}: paused, {job} {done} / {needed}"),
                "hall.idle": (text: "Bench {bench}: idle"),
            }"#,
        )
        .unwrap()
    }

    #[test]
    fn ring_lit_truncates_and_stays_within_the_ring() {
        assert_eq!(ring_lit(0, 10, 20), 0);
        assert_eq!(ring_lit(3, 10, 20), 6);
        assert_eq!(ring_lit(1, 8, 20), 2);
        assert_eq!(ring_lit(10, 10, 20), 20);
        assert_eq!(ring_lit(11, 10, 20), 20);
        assert_eq!(ring_lit(1, 0, 20), 0);
        assert_eq!(ring_lit(10, 10, 0), 0);
        assert_eq!(ring_lit(u16::MAX, u16::MAX, u16::MAX), u16::MAX);
    }

    #[test]
    fn hall_lines_read_both_benches_from_the_ledger() {
        let mut sim = home();
        start_day1(&mut sim);
        run_to_tick(&mut sim, dawn_of(4) + 1);

        assert_eq!(
            hall_lines(&sim, &hall_text(), 20),
            [
                HallLine {
                    bench: BenchId(0),
                    line: "Bench 1: Long Count 3 / 10".into(),
                    ring_lit: 6,
                    case: false,
                },
                HallLine {
                    bench: BenchId(1),
                    line: "Bench 2: Mending nets 3 / 10".into(),
                    ring_lit: 6,
                    case: false,
                },
            ],
        );
    }

    #[test]
    fn paused_research_keeps_its_progress_on_its_hall() {
        let mut sim = home();
        start_day1(&mut sim);
        run_to_tick(&mut sim, dawn_of(4) + 1);
        act(&mut sim, HomeAction::Stop { bench: BenchId(0) });
        run_to_tick(&mut sim, dawn_of(5) + 1);

        let [research, nets] = hall_lines(&sim, &hall_text(), 20);
        assert_eq!(research.line, "Bench 1: paused, Long Count 3 / 10");
        assert_eq!(research.ring_lit, 6);
        assert!(!research.case);
        assert_eq!(nets.line, "Bench 2: Mending nets 4 / 10");
    }

    #[test]
    fn waiting_for_the_trial_keeps_the_credited_progress() {
        let mut sim = home();
        let text = hall_text();
        start_day1(&mut sim);
        run_to_tick(&mut sim, dawn_of(5));

        let project = sim.ledger().benches[0].project.unwrap();
        let waiting = &sim.ledger().projects[&project];
        assert_eq!(waiting.trial_after, Some(waiting.done));
        assert!(!waiting.trial_fired);

        let lines = hall_lines(&sim, &text, 20);
        assert_eq!(lines[0].line, "Bench 1: Long Count 4 / 10");
        assert_eq!(lines[0].ring_lit, 8);
        assert!(!lines[0].case);

        act_nothing(&mut sim);
        assert!(sim.ledger().projects[&project].trial_fired);
        assert_eq!(hall_lines(&sim, &text, 20), lines);
    }

    #[test]
    fn only_bench_one_shows_the_case_after_completion_at_dusk() {
        let mut sim = home();
        let text = hall_text();
        start_day1(&mut sim);
        run_to_tick(&mut sim, dusk_of(10));

        let before = hall_lines(&sim, &text, 20);
        assert_eq!(before[0].line, "Bench 1: Long Count 9 / 10");
        assert_eq!(before[0].ring_lit, 18);
        assert_eq!(before.map(|hall| hall.case), [false, false]);

        act_nothing(&mut sim);
        let [research, nets] = hall_lines(&sim, &text, 20);
        assert_eq!(research.line, "Bench 1: idle");
        assert_eq!(research.ring_lit, 0);
        assert!(research.case);
        assert_eq!(nets.line, "Bench 2: Mending nets 0 / 10");
        assert_eq!(nets.ring_lit, 0);
        assert!(!nets.case);
    }

    #[test]
    fn the_case_rests_at_the_vault_from_the_filing_on() {
        use DiscoveryState::*;
        assert_eq!(
            [Proved, Sealed, Docketed, Weighed].map(|s| case_at_vault(&s)),
            [false, true, true, true]
        );
    }

    #[test]
    fn shelf_views_are_empty_before_placement() {
        let sim = home();
        let text = HomeText::builtin().unwrap();

        assert!(shelf_views(&sim, &text).is_empty());
    }

    #[test]
    fn shelf_views_show_the_ready_day_then_the_built_shelf() {
        let mut sim = home();
        let text = HomeText::builtin().unwrap();
        dismiss_start_card(&mut sim);
        let plot = PlotId(0);
        act(&mut sim, HomeAction::PlaceShelf { plot });

        let pending = [ShelfView {
            plot,
            built: false,
            line: "Garden shelf: ready on day 5".into(),
        }];
        assert_eq!(shelf_views(&sim, &text), pending);

        run_to_tick(&mut sim, dawn_of(5));
        assert_eq!(shelf_views(&sim, &text), pending);

        act_nothing(&mut sim);
        assert_eq!(
            shelf_views(&sim, &text),
            [ShelfView {
                plot,
                built: true,
                line: "Garden shelf".into(),
            }],
        );
    }

    #[test]
    fn shelf_views_use_plot_order_and_the_configured_delay() {
        let mut data = HomeData::builtin().unwrap();
        data.shelf.appears_after_days = 2;
        let mut sim = home_with(
            data,
            HomeSetup {
                age_seed: 1,
                fast_from_start: false,
            },
        );
        let text = HomeText::builtin().unwrap();
        dismiss_start_card(&mut sim);
        for plot in [PlotId(1), PlotId(0)] {
            act(&mut sim, HomeAction::PlaceShelf { plot });
        }

        assert_eq!(
            shelf_views(&sim, &text),
            [PlotId(0), PlotId(1)].map(|plot| ShelfView {
                plot,
                built: false,
                line: "Garden shelf: ready on day 3".into(),
            }),
        );
    }
}
