//! The covenant on the Table: the use props with their ribbons, the notice board and the board's
//! line (M13 Task 12), and the Tally Wall line's text (M13 Task 10), which the Say card's last row
//! and the Tally Wall (M13 Task 13) both show.

use af_cards::use_row::Area;
use af_home::{
    data::HomeData,
    ledger::{BuiltUse, Covenant, Ledger, TallyLine, Tender},
    sim::HomeSim,
    time::Day,
};

use super::{
    layout::{CovenantPropLayout, Place, TableLayout},
    text::{
        HomeText, area_name, date_line, discovery_name, faction_name, grouped, result_name_text,
        use_line, use_object_name,
    },
};

/// What a built use's prop shows (V2 L1546, tree B L3424 to L3426).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PropKind {
    /// A tall board of day-tiles; one more is flipped each covenant day.
    SeasonBoard { tiles: u8, flipped: u8 },
    /// The first `raised` Fallow island impostors drawn `step_m` higher, and their number.
    FallowTrim { raised: u8, step_m: u32 },
    /// A text line over a Place.
    Line { line: String },
}

/// One built use's prop: what it shows, where it stands and its ribbon's area, if it wears one.
#[derive(Clone, Debug, PartialEq)]
pub struct PropView {
    pub use_id: String,
    pub kind: PropKind,
    pub at_m: [i32; 2],
    /// The altitude of the prop's foot.
    pub foot_alt_m: f32,
    pub ribbon: Option<Area>,
}

/// One prop per built use, in build order.
pub fn props(
    ledger: &Ledger,
    data: &HomeData,
    layout: &TableLayout,
    text: &HomeText,
) -> Vec<PropView> {
    ledger
        .built
        .iter()
        .map(|built| {
            let (at_m, foot_alt_m) = prop_spot(&built.use_id, layout);
            PropView {
                use_id: built.use_id.clone(),
                kind: prop_kind(built, ledger.day, data, layout, text),
                at_m,
                foot_alt_m,
                ribbon: ribbon(ledger.covenant.as_ref(), &built.use_id),
            }
        })
        .collect()
}

fn prop_kind(
    built: &BuiltUse,
    today: Day,
    data: &HomeData,
    layout: &TableLayout,
    text: &HomeText,
) -> PropKind {
    match *layout.covenant_prop(&built.use_id) {
        CovenantPropLayout::SeasonBoard { tiles, .. } => PropKind::SeasonBoard {
            tiles,
            flipped: tiles_flipped(today, built.day, tiles),
        },
        CovenantPropLayout::FallowTrim { raised, step_m, .. } => {
            PropKind::FallowTrim { raised, step_m }
        }
        CovenantPropLayout::SeasonTables { .. } | CovenantPropLayout::Label { .. } => {
            let row = data
                .use_row(&built.use_id)
                .unwrap_or_else(|| panic!("built use {} is not in the tree", built.use_id));
            PropKind::Line {
                line: use_line("use_lines", row, data, text),
            }
        }
    }
}

/// The map point and the altitude of a prop's foot: the board's on the ground, the Fallow Trim
/// number's and the lines' at the foot of their Place.
fn prop_spot(use_id: &str, layout: &TableLayout) -> ([i32; 2], f32) {
    let place = match *layout.covenant_prop(use_id) {
        CovenantPropLayout::SeasonBoard { at, .. } => {
            return (at, layout.ground_height_m(at.map(|metres| metres as f32)));
        }
        CovenantPropLayout::FallowTrim { number_at, .. } => number_at,
        CovenantPropLayout::SeasonTables { over } => Place::BenchHall(over),
        CovenantPropLayout::Label { over } => over,
    };
    let box_ = layout.place_box(place);
    (box_.centre_m, layout.foot_alt_m(box_))
}

/// The covenant day, the build day being day 1, capped at the board's tiles.
fn tiles_flipped(today: Day, built: Day, tiles: u8) -> u8 {
    let covenant_day = today.saturating_sub(built).saturating_add(1);
    u8::try_from(covenant_day).map_or(tiles, |day| day.min(tiles))
}

/// The covenant use wears a ribbon in its area while the lamp burns (V2 L1928, R28); a use built
/// from a button never does.
fn ribbon(covenant: Option<&Covenant>, use_id: &str) -> Option<Area> {
    covenant
        .filter(|covenant| covenant.use_id == use_id && !covenant.out)
        .map(|covenant| covenant.area)
}

/// The notice board stands on the Table while a slice Mark is set (V2 L1547).
pub fn notice_board(ledger: &Ledger, data: &HomeData) -> bool {
    data.mark
        .slice_marks
        .iter()
        .any(|mark| ledger.marks.contains(mark))
}

/// The lines the set Marks add under the board's measures: "Tide tables: posted" for Open
/// Almanac (V2 L1547).
pub fn board_lines(ledger: &Ledger, text: &HomeText) -> Vec<String> {
    ledger
        .marks
        .iter()
        .map(|mark| text.line(&format!("board_lines.{mark}")).to_owned())
        .collect()
}

/// The Tally Wall's line for the Weighing (V2 L2073; MOCK SayCard): the head, then the Say
/// holder's Tender and the other side's, which is cut in shallower letters (drawn at half alpha)
/// unless the Weighing was a draw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TallyText {
    pub head: String,
    pub held: String,
    pub lost: String,
    pub lost_shallow: bool,
}

/// "Year 340, Month 1, day 15: Long Count, Carried, 1,050 to 450", the held Tender's Standing
/// first, and the two Tenders.
pub fn tally_text(line: &TallyLine, sim: &HomeSim, text: &HomeText) -> TallyText {
    let data = sim.data();
    let (held, lost) = held_and_lost(line);
    let head = text
        .line("tally.head")
        .replace("{date}", &date_line(sim, line.day))
        .replace("{discovery}", discovery_name(&line.discovery, data))
        .replace("{result}", result_name_text(line.result))
        .replace("{first}", &grouped(line.standing.get(held.faction).into()))
        .replace("{second}", &grouped(line.standing.get(lost.faction).into()));
    TallyText {
        head,
        held: tender_words(held, data, text),
        lost: tender_words(lost, data, text),
        lost_shallow: line.say_holder.is_some(),
    }
}

/// The Say holder's Tender, then the other. On a draw the finder's Tender (index 0) stands
/// (R75, C19).
fn held_and_lost(line: &TallyLine) -> (&Tender, &Tender) {
    let [finder, rival] = &line.tenders;
    if line.say_holder == Some(rival.faction) {
        (rival, finder)
    } else {
        (finder, rival)
    }
}

/// "Tidewardens: People, Season Board".
fn tender_words(tender: &Tender, data: &HomeData, text: &HomeText) -> String {
    text.line("tally.tender")
        .replace("{faction}", faction_name(tender.faction, text))
        .replace("{area}", area_name(tender.area, text))
        .replace("{use}", use_object_name(tender_use_id(tender, data), data))
}

/// The use a Tender names: its discovery's row for the area. Loading validates the tree and a
/// Tender names one of its uses, so a missing row is a broken ledger.
fn tender_use_id<'a>(tender: &Tender, data: &'a HomeData) -> &'a str {
    data.entry(&tender.discovery)
        .and_then(|entry| entry.uses.iter().find(|row| row.area == tender.area))
        .map(|row| row.id.as_str())
        .unwrap_or_else(|| {
            panic!(
                "tree: {} has no use for {:?}",
                tender.discovery, tender.area
            )
        })
}

/// Homes standing at the Say, for the Say card's and the Tally line's tests.
#[cfg(test)]
pub(crate) mod say_homes {
    use std::{fs, path::Path};

    use af_cards::pack::builtin_slice;
    use af_home::{
        command::{HomeAction, Prompt},
        data::HomeData,
        save::read_save,
        sim::HomeSim,
        testkit::SAY_FIXTURE_UNTIL,
        trace::{HomeLog, replay_steps},
    };

    /// The eight fixtures of M13's Say matrix (af_home `tests/say_matrix.rs`).
    pub(crate) const SAY_FIXTURES: [&str; 8] = [
        "say_people_tidewardens",
        "say_people_ironcrown",
        "say_planet_tidewardens",
        "say_planet_ironcrown",
        "say_science_tidewardens",
        "say_science_ironcrown",
        "say_close_shorten",
        "say_draw",
    ];

    /// The staged save `data/home/saves/<name>.ron`, loaded as `--continue` loads it.
    pub(crate) fn staged_save(name: &str) -> HomeSim {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../data/home/saves")
            .join(format!("{name}.ron"));
        let save = read_save(&path).unwrap_or_else(|e| panic!("{e}"));
        HomeSim::from_save(HomeData::builtin().unwrap(), save, builtin_slice().ok())
            .unwrap_or_else(|e| panic!("{e}"))
    }

    /// The `say_*` fixture `name` replayed to the Say, its Dismiss left out so the Say stays open.
    pub(crate) fn at_the_say(name: &str) -> HomeSim {
        let mut log = fixture_log(name);
        log.commands
            .retain(|command| command.action != HomeAction::Dismiss(Prompt::Say));
        let sim = replayed(&log);
        assert!(
            sim.ledger().prompts.contains(&Prompt::Say),
            "{name} did not reach the Say"
        );
        sim
    }

    /// The `say_*` fixture `name` replayed whole: the Say dismissed and the clock on day 18.
    pub(crate) fn after_the_say(name: &str) -> HomeSim {
        replayed(&fixture_log(name))
    }

    fn fixture_log(name: &str) -> HomeLog {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../af_home/tests/fixtures")
            .join(format!("{name}.log"));
        let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        HomeLog::from_text(&text).unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    fn replayed(log: &HomeLog) -> HomeSim {
        let mut sim = HomeSim::new(HomeData::builtin().unwrap(), &log.setup, None)
            .unwrap_or_else(|e| panic!("{e}"));
        replay_steps(&mut sim, log, SAY_FIXTURE_UNTIL, |_, _| {});
        sim
    }
}

#[cfg(test)]
mod tests {
    use af_home::{
        command::Prompt,
        covenant::quiet_options,
        ids::BenchId,
        ledger::DiscoveryState,
        measures::BuildFrom,
        sim::HomeSim,
        tender::{self, TenderOption},
        testkit::{home, month_after, play_a_month, state_of},
    };
    use af_sim::fixed::aether;

    use super::{
        super::{
            layout::builtin_table,
            text::{quiet_say_card_text, tender_card_text},
        },
        say_homes::{after_the_say, at_the_say},
        *,
    };

    fn text() -> HomeText {
        HomeText::builtin().unwrap()
    }

    fn props_of(sim: &HomeSim) -> Vec<PropView> {
        props(sim.ledger(), sim.data(), &builtin_table(), &text())
    }

    #[test]
    fn the_people_say_puts_up_the_season_board_with_a_ribbon_and_the_notice_board() {
        let sim = after_the_say("say_people_tidewardens");
        assert_eq!(sim.day(), 18);
        let p = props_of(&sim);
        assert_eq!(p.len(), 1);
        assert_eq!(
            p[0].kind,
            PropKind::SeasonBoard {
                tiles: 30,
                flipped: 3
            }
        );
        assert_eq!(p[0].at_m, [125, -60]);
        assert_eq!(p[0].ribbon, Some(Area::People));
        assert!(notice_board(sim.ledger(), sim.data()));
        assert_eq!(
            board_lines(sim.ledger(), &text()),
            vec!["Tide tables: posted".to_owned()]
        );
    }

    #[test]
    fn a_use_and_the_notice_board_of_the_last_month_stand_from_the_first_day() {
        let mut last = home();
        play_a_month(&mut last, "PLA-2c", Area::People);
        let sim = month_after(&last);
        assert_eq!(sim.day(), 1);
        let p = props_of(&sim);
        assert_eq!(p.len(), 1);
        assert_eq!(
            p[0].kind,
            PropKind::SeasonBoard {
                tiles: 30,
                flipped: 1
            }
        );
        assert_eq!(p[0].ribbon, None, "no covenant holds it now");
        assert!(notice_board(sim.ledger(), sim.data()));
    }

    #[test]
    fn the_planet_say_raises_three_impostors_and_sets_no_notice_board() {
        let sim = after_the_say("say_planet_tidewardens");
        let p = props_of(&sim);
        assert_eq!(p.len(), 1);
        assert_eq!(
            p[0].kind,
            PropKind::FallowTrim {
                raised: 3,
                step_m: 20
            }
        );
        assert_eq!(
            p[0].at_m,
            builtin_table().place_box(Place::WatchStair).centre_m
        );
        assert_eq!(p[0].ribbon, Some(Area::Planet));
        assert!(!notice_board(sim.ledger(), sim.data()));
        assert!(board_lines(sim.ledger(), &text()).is_empty());
    }

    #[test]
    fn the_science_say_writes_the_tables_line_over_bench_1() {
        let p = props_of(&after_the_say("say_science_tidewardens"));
        assert_eq!(p.len(), 1);
        assert!(
            matches!(&p[0].kind, PropKind::Line { line } if line == "Count House tables: Planetary research 20% faster"),
            "{:?}",
            p[0].kind
        );
        assert_eq!(
            p[0].at_m,
            builtin_table()
                .place_box(Place::BenchHall(BenchId(0)))
                .centre_m
        );
        assert_eq!(p[0].ribbon, Some(Area::Science));
    }

    #[test]
    fn the_ribbon_comes_off_when_the_lamp_goes_out() {
        let sim = after_the_say("say_people_tidewardens");
        let mut ledger = sim.ledger().clone();
        ledger.covenant.as_mut().unwrap().out = true;
        let p = props(&ledger, sim.data(), &builtin_table(), &text());
        assert_eq!(p.len(), 1, "the prop stays");
        assert!(matches!(p[0].kind, PropKind::SeasonBoard { .. }));
        assert_eq!(p[0].ribbon, None);
    }

    #[test]
    fn an_ironcrown_say_puts_up_its_own_use() {
        let p = props_of(&after_the_say("say_people_ironcrown"));
        assert_eq!(p.len(), 1);
        assert!(matches!(p[0].kind, PropKind::Line { .. }));
        assert_eq!(p[0].ribbon, Some(Area::Science));
    }

    #[test]
    fn the_season_board_flips_one_tile_a_day_and_stops_at_its_last() {
        assert_eq!(tiles_flipped(16, 16, 30), 1);
        assert_eq!(tiles_flipped(45, 16, 30), 30);
        assert_eq!(tiles_flipped(300, 16, 30), 30);
    }

    fn tally_of(fixture: &str) -> TallyText {
        let sim = at_the_say(fixture);
        let line = sim.ledger().tally_line.as_ref().unwrap();
        tally_text(line, &sim, &HomeText::builtin().unwrap())
    }

    #[test]
    fn the_tally_line_has_both_tenders_the_result_the_standing_and_the_date() {
        let t = tally_of("say_people_tidewardens");
        assert_eq!(
            t.head,
            "Year 340, Month 1, day 15: Long Count, Carried, 1,050 to 450"
        );
        assert_eq!(
            (t.held.as_str(), t.lost.as_str(), t.lost_shallow),
            (
                "Tidewardens: People, Season Board",
                "Ironcrown: Science, Season Tables",
                true
            )
        );
    }

    #[test]
    fn the_rivals_win_puts_its_tender_and_standing_first() {
        let t = tally_of("say_people_ironcrown");
        assert_eq!(
            t.head,
            "Year 340, Month 1, day 15: Long Count, Carried, 1,050 to 450"
        );
        assert_eq!(
            (t.held.as_str(), t.lost.as_str(), t.lost_shallow),
            (
                "Ironcrown: Science, Season Tables",
                "Tidewardens: People, Season Board",
                true
            )
        );
    }

    /// The Tender card's columns for `discovery`, proved and waiting for its use.
    fn tender_columns_of(discovery: &str) -> Vec<TenderOption> {
        let sim = home();
        let mut state = state_of(&sim);
        let proved = (discovery.to_owned(), DiscoveryState::Proved);
        state.ledger.discoveries.extend([proved]);
        state.ledger.prompts = vec![Prompt::Tender];
        tender::options(&state, sim.data())
    }

    /// The quiet Say card's columns for `discovery`, proved when no Weighing takes it.
    fn quiet_columns_of(discovery: &str) -> Vec<TenderOption> {
        let sim = home();
        let mut state = state_of(&sim);
        state.ledger.prompts = vec![Prompt::QuietSay {
            discovery: discovery.to_owned(),
        }];
        quiet_options(&state, sim.data())
    }

    /// What a Month with `use_id` built puts on the Table.
    fn props_with_built(use_id: &str) -> Vec<PropView> {
        let mut ledger = home().ledger().clone();
        ledger.built = vec![BuiltUse {
            use_id: use_id.to_owned(),
            from: BuildFrom::Say,
            day: 16,
        }];
        let data = HomeData::builtin().unwrap();
        props(&ledger, &data, &builtin_table(), &text())
    }

    /// No use of any topic may crash the Tender card, the quiet Say's, its place or its label.
    #[test]
    fn every_use_of_every_topic_has_its_columns_its_place_and_its_label() {
        let data = HomeData::builtin().unwrap();
        let table = builtin_table();
        for topic in &data.jobs.research.topics {
            let options = tender_columns_of(&topic.discovery);
            let card = tender_card_text(&options, 10, aether(15), &data, &text());
            assert_eq!(card.columns.len(), 3, "{}", topic.discovery);
            let quiet_columns = quiet_columns_of(&topic.discovery);
            let quiet = quiet_say_card_text(&quiet_columns, aether(15), &data, &text());
            assert_eq!(quiet.columns, card.columns, "{}", topic.discovery);
            for option in &options {
                assert_eq!(props_with_built(&option.use_id).len(), 1);
                table.place_box(table.use_place(&option.use_id));
                assert!(!use_object_name(&option.use_id, &data).is_empty());
            }
        }
    }

    #[test]
    fn weighed_salts_prices_on_its_cards_and_label_come_from_the_data() {
        let shipped = HomeData::builtin().unwrap();
        let mut dearer = shipped.clone();
        dearer.jobs.question.aether = 300;
        for (data, prices) in [(shipped, ["180", "200"]), (dearer, ["270", "300"])] {
            let row = data.use_row("PLA-2d.Science").unwrap();
            for prefix in ["card_lines", "tree_brings", "use_lines"] {
                let line = use_line(prefix, row, &data, &text());
                let both = prices.iter().all(|price| line.contains(price));
                assert!(both, "{prefix}: {line}");
            }
            let columns = quiet_columns_of("PLA-2d");
            let card = quiet_say_card_text(&columns, aether(15), &data, &text());
            let shown = use_line("card_lines", row, &data, &text());
            assert!(card.columns.iter().any(|column| column.text == shown));
        }
    }

    #[test]
    fn a_use_named_quietly_is_counted_from_the_income_of_that_day() {
        let data = HomeData::builtin().unwrap();
        // Long Count's Season Board brings 3 Aether a day on top of the 15.
        let card = quiet_say_card_text(&quiet_columns_of("PLA-2d"), aether(18), &data, &text());
        let shown: Vec<&str> = card.columns.iter().map(|c| c.aether.as_str()).collect();
        assert_eq!(
            shown,
            [
                "18 a day, unchanged",
                "18 a day, unchanged",
                "18 -> 17 a day"
            ]
        );
    }

    #[test]
    fn a_drawn_tally_line_cuts_both_tenders_full_depth() {
        let t = tally_of("say_draw");
        assert_eq!(
            t.head,
            "Year 340, Month 1, day 15: Long Count, Unweighed, 900 to 900"
        );
        assert!(t.held.starts_with("Tidewardens: Planet"), "{}", t.held);
        assert!(t.lost.starts_with("Ironcrown: "), "{}", t.lost);
        assert!(!t.lost_shallow);
    }
}
