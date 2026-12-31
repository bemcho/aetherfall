//! The Month's summary card as a model: the Say, the measures at the start and the end, the
//! four Aims, the Month's counts, the sealed card and the Age seed (HA 3.12, V2 L1552 and L1553,
//! V3 L6060 and L6061).

use crate::{
    data::HomeData,
    ids::PerFaction,
    ledger::{HomeState, Ledger, QuietSay, TallyLine},
    measures::Measures,
    sim::HomeSetup,
    weighing::ResultName,
};
use af_cards::use_row::{Area, Field};
use af_sim::{
    fixed::{AETHER60_PER_AETHER, Aether60},
    ids::Faction,
};

/// The Question Aim's target, "a question asked and answered" (V3 L6060).
const ONE_PROVED_QUESTION: i64 = 1;

/// The targets the start card sets for the end of the Month (V2 L1552, V3 L6060).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Aim {
    Hearth,
    Guard,
    Purse,
    Question,
}

impl Aim {
    /// The word a summary line names the Aim by.
    pub fn word(self) -> &'static str {
        match self {
            Self::Hearth => "hearth",
            Self::Guard => "guard",
            Self::Purse => "purse",
            Self::Question => "question",
        }
    }
}

/// One Aim at the close: what the Month reached against the target.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct AimResult {
    pub aim: Aim,
    pub value: i64,
    pub target: i64,
    pub met: bool,
}

/// What the summary card shows at the dawn of day 46 (V2 L1553).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Summary {
    /// The Say's holder, area and use id.
    pub say: Option<(Faction, Area, String)>,
    pub result: Option<ResultName>,
    /// The findings settled without a Weighing.
    pub quiet_says: Vec<QuietSay>,
    pub start: Measures,
    pub end: Measures,
    pub aims: Vec<AimResult>,
    pub aether: Aether60,
    pub dissents: PerFaction<u16>,
    pub hands_lost: PerFaction<u16>,
    pub notes_pla: u16,
    /// The Mark this Month set.
    pub mark: Option<String>,
    pub tally: Option<TallyLine>,
    /// Always 0 in the slice; shown as "Soundings built: 0 of 3" (H37).
    pub soundings_built: u8,
    /// The proved card's id, "Sealed for next Month" (V3 L6061).
    pub sealed: Option<String>,
    pub age_seed: u64,
}

/// The summary of a closed Month; `None` until "Close the Month" is pressed.
pub fn summary(state: &HomeState, setup: &HomeSetup, data: &HomeData) -> Option<Summary> {
    let ledger = &state.ledger;
    if !ledger.closed {
        return None;
    }
    Some(Summary {
        say: say_of(ledger),
        result: ledger.weighing.as_ref().and_then(|w| w.result),
        quiet_says: ledger.quiet_says.clone(),
        start: ledger.start_measures,
        end: ledger.measures,
        aims: aim_results(state, data),
        aether: ledger.aether,
        dissents: ledger.dissents,
        hands_lost: hands_lost_of(ledger),
        notes_pla: notes_pla_of(ledger),
        mark: mark_set_in(ledger, setup),
        tally: ledger.tally_line.clone(),
        soundings_built: 0,
        sealed: sealed_card(ledger),
        age_seed: ledger.age_seed,
    })
}

/// The Mark this Month set; one of an earlier Month stands, and was told of then.
fn mark_set_in(ledger: &Ledger, setup: &HomeSetup) -> Option<String> {
    ledger
        .marks
        .difference(&setup.carried.marks)
        .next()
        .cloned()
}

/// The whole Aether the purse Aim asks for.
pub fn purse_target(data: &HomeData) -> i64 {
    data.aims.purse_aether.into()
}

/// What each Aim asks for, in the order the cards show them (V2 L1552, V3 L6060). The start card
/// and the summary both read this list.
pub fn aim_targets(data: &HomeData) -> Vec<(Aim, i64)> {
    let rules = &data.aims;
    vec![
        (Aim::Hearth, rules.hearth.into()),
        (Aim::Guard, rules.guard.into()),
        (Aim::Purse, purse_target(data)),
        (Aim::Question, ONE_PROVED_QUESTION),
    ]
}

/// Every Aim of `aim_targets` against what the Ledger holds.
fn aim_results(state: &HomeState, data: &HomeData) -> Vec<AimResult> {
    aim_targets(data)
        .into_iter()
        .map(|(aim, target)| aim_result(aim, aim_value(aim, &state.ledger), target))
        .collect()
}

/// What the Month reached for `aim`: measure points, whole Aether or proved questions.
fn aim_value(aim: Aim, ledger: &Ledger) -> i64 {
    match aim {
        Aim::Hearth => ledger.measures.hearth.into(),
        Aim::Guard => ledger.measures.guard.into(),
        Aim::Purse => ledger.aether / AETHER60_PER_AETHER,
        Aim::Question => sealed_card(ledger).is_some().into(),
    }
}

fn aim_result(aim: Aim, value: i64, target: i64) -> AimResult {
    AimResult {
        aim,
        value,
        target,
        met: value >= target,
    }
}

/// The picked card of a proved question.
pub(crate) fn sealed_card(ledger: &Ledger) -> Option<String> {
    let question = ledger.question.as_ref()?;
    question.pick.clone().filter(|_| question.proved)
}

fn say_of(ledger: &Ledger) -> Option<(Faction, Area, String)> {
    let covenant = ledger.covenant.as_ref()?;
    Some((covenant.say_holder, covenant.area, covenant.use_id.clone()))
}

fn hands_lost_of(ledger: &Ledger) -> PerFaction<u16> {
    let report = ledger.weighing.as_ref().and_then(|w| w.report.as_ref());
    report.map(|r| r.hands_lost).unwrap_or_default()
}

fn notes_pla_of(ledger: &Ledger) -> u16 {
    let key = (Faction::Tidewardens, Field::PLA);
    ledger.notes.get(&key).copied().unwrap_or(0)
}

/// The Age seed as it is shown everywhere: "0x" and 16 upper-case hex digits (HA 3.12).
pub fn format_seed(seed: u64) -> String {
    format!("0x{seed:016X}")
}

/// The summary as plain lines for `af-headless` and the app log (HA 3.12): M14's lines, then
/// M16's question, sealed card and Age seed.
pub fn summary_lines(s: &Summary) -> Vec<String> {
    let mut lines = vec![say_line(s), result_line(s)];
    lines.extend(s.quiet_says.iter().map(quiet_say_line));
    lines.extend(measure_lines(s));
    let is_question = |a: &&AimResult| a.aim == Aim::Question;
    lines.extend(s.aims.iter().filter(|a| !is_question(a)).map(aim_line));
    lines.push(format!("aether {}", s.aether / AETHER60_PER_AETHER));
    lines.push(per_faction_line("dissents", s.dissents));
    lines.push(per_faction_line("hands", s.hands_lost));
    lines.push(format!("notes PLA {}", s.notes_pla));
    lines.push(format!("mark {}", s.mark.as_deref().unwrap_or("none")));
    lines.push(tally_text(s.tally.as_ref()));
    lines.extend(s.aims.iter().filter(is_question).map(aim_line));
    lines.push(format!("sealed {}", s.sealed.as_deref().unwrap_or("none")));
    lines.push(format!("age_seed {}", format_seed(s.age_seed)));
    lines
}

fn say_line(s: &Summary) -> String {
    match &s.say {
        Some((holder, area, use_id)) => format!("say {holder:?} {area:?} {use_id}"),
        None => "say none".into(),
    }
}

fn quiet_say_line(quiet: &QuietSay) -> String {
    format!(
        "quiet say day {} {:?} {}",
        quiet.day, quiet.area, quiet.use_id
    )
}

fn result_line(s: &Summary) -> String {
    match s.result {
        Some(result) => format!("result {result:?}"),
        None => "result none".into(),
    }
}

fn measure_lines(s: &Summary) -> [String; 3] {
    let (start, end) = (s.start, s.end);
    [
        format!("hearth {} {}", start.hearth, end.hearth),
        format!("guard {} {}", start.guard, end.guard),
        format!("accord {} {}", start.accord, end.accord),
    ]
}

fn aim_line(a: &AimResult) -> String {
    let verdict = if a.met { "met" } else { "missed" };
    format!("aim {} {} of {} {verdict}", a.aim.word(), a.value, a.target)
}

fn per_faction_line(name: &str, counts: PerFaction<u16>) -> String {
    format!(
        "{name} tidewardens {} ironcrown {}",
        counts.tidewardens, counts.ironcrown
    )
}

fn tally_text(tally: Option<&TallyLine>) -> String {
    let Some(t) = tally else {
        return "tally none".into();
    };
    format!(
        "tally day {} {} {:?} {} {}",
        t.day, t.discovery, t.result, t.standing.tidewardens, t.standing.ironcrown
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        command::HomeAction,
        ids::{BenchId, PlotId},
        jobs::JobChoice,
        sim::{HomeSetup, HomeSim},
        testkit::{
            act, act_nothing, build, carried, close, dismiss_start_card, home, home_with, refusal,
            report, run_quietly_to_dawn, run_to_close, to_covenant,
        },
    };
    use af_cards::testkit::test_pack;
    use af_sim::{fixed::aether, outcome::EndReason};

    fn assert_accepted(sim: &mut HomeSim, action: HomeAction) {
        let refused = refusal(&act(sim, action.clone()));
        assert_eq!(refused, None, "{action:?} at tick {}", sim.tick());
    }

    fn place_both_shelves(sim: &mut HomeSim) {
        assert_accepted(sim, HomeAction::PlaceShelf { plot: PlotId(0) });
        assert_accepted(sim, HomeAction::PlaceShelf { plot: PlotId(1) });
    }

    /// A Month closed with no covenant and no question.
    fn closed_month() -> HomeSim {
        let mut sim = home();
        dismiss_start_card(&mut sim);
        run_to_close(&mut sim);
        assert_accepted(&mut sim, HomeAction::CloseMonth);
        sim
    }

    /// `closed_month` with these end values in its Ledger.
    fn summary_at(hearth: i32, guard: i32, purse: Aether60) -> Summary {
        let mut sim = closed_month();
        let ledger = &mut sim.state_mut().ledger;
        ledger.measures.hearth = hearth;
        ledger.measures.guard = guard;
        ledger.aether = purse;
        sim.summary().unwrap()
    }

    /// Day 16 of a Month on the test pack, with a weather question just funded.
    fn month_with_a_funded_question() -> HomeSim {
        let setup = HomeSetup::first_month(7);
        let mut sim = home_with(HomeData::builtin().unwrap(), setup, Some(test_pack()));
        let won = report(
            Some(Faction::Tidewardens),
            EndReason::CommandCore,
            (900, 450),
            (2, 2),
            (1, 1),
            (200, 200),
        );
        to_covenant(&mut sim, Area::People, won);
        let ask_about_weather = HomeAction::Assign {
            bench: BenchId(0),
            job: JobChoice::AskQuestion {
                tag: "weather".into(),
            },
        };
        assert_accepted(&mut sim, ask_about_weather);
        sim
    }

    #[test]
    fn the_aims_on_day_one_are_hearth_58_guard_60_purse_800_and_a_question() {
        assert_eq!(
            home().aim_targets(),
            [
                (Aim::Hearth, 58),
                (Aim::Guard, 60),
                (Aim::Purse, 800),
                (Aim::Question, 1)
            ]
        ); // V2 L1552, V3 L6013; the purse aim is the owner's of 24/12/2026
    }

    #[test]
    fn the_purse_aim_is_800_with_and_without_a_question() {
        let asked = month_with_a_funded_question();
        for sim in [home(), asked] {
            assert_eq!(sim.aim_targets()[2], (Aim::Purse, 800)); // owner 24/12/2026
        }
    }

    #[test]
    fn an_aim_exactly_at_its_target_is_met_and_one_below_is_not() {
        let aims = summary_at(58, 59, aether(800)).aims;
        assert_eq!(
            aims.iter()
                .map(|a| (a.value, a.target, a.met))
                .collect::<Vec<_>>(),
            [
                (58, 58, true),
                (59, 60, false),
                (800, 800, true),
                (0, 1, false)
            ]
        );
    }

    #[test]
    fn the_summary_aims_are_the_targets_in_the_same_order() {
        let mut sim = month_with_a_funded_question();
        run_to_close(&mut sim);
        assert_accepted(&mut sim, HomeAction::CloseMonth);
        let aims = sim.summary().unwrap().aims;
        assert_eq!(
            aims.iter().map(|a| (a.aim, a.target)).collect::<Vec<_>>(),
            sim.aim_targets()
        );
    }

    #[test]
    fn aims_are_met_at_exactly_58_60_and_800() {
        let met = summary_at(58, 60, aether(800)).aims;
        assert!(met[..3].iter().all(|a| a.met));
        let missed = summary_at(57, 59, aether(800) - 1).aims; // 799 and 59/60 is 799 whole
        assert_eq!(
            missed[..3]
                .iter()
                .map(|a| (a.value, a.met))
                .collect::<Vec<_>>(),
            [(57, false), (59, false), (799, false)]
        );
    }

    /// One row of the V2 14.2 Aims table: the area named, the buttons built, Hearth and Guard at
    /// the close, Hearth Aim met, Guard Aim met.
    type AimsTableRow = (Area, &'static [&'static str], i32, i32, bool, bool);

    /// V2 Home 14.2 L1584-L1590: both Garden shelves, no Hearth-costing event, the Say won by the Tidewardens.
    #[test]
    fn the_aims_table_of_v2_14_2_holds() {
        // T13, R101
        let rows: [AimsTableRow; 10] = [
            (Area::People, &[], 61, 59, true, false),
            (Area::People, &["PLA-2c.Planet"], 60, 60, true, true), // met, and only with the Trim
            (Area::People, &["PLA-2c.Science"], 61, 59, true, false),
            (
                Area::People,
                &["PLA-2c.Planet", "PLA-2c.Science"],
                60,
                60,
                true,
                true,
            ),
            (Area::Science, &[], 57, 61, false, true),
            (Area::Science, &["PLA-2c.People"], 58, 60, true, true), // met
            (
                Area::Science,
                &["PLA-2c.People", "PLA-2c.Planet"],
                57,
                61,
                false,
                true,
            ), // with the Trim as well: missed
            (Area::Planet, &[], 56, 62, false, true),
            (Area::Planet, &["PLA-2c.People"], 57, 61, false, true), // missed by 1
            (
                Area::Planet,
                &["PLA-2c.People", "PLA-2c.Science"],
                57,
                61,
                false,
                true,
            ), // missed on every line
        ];
        for (area, builds, hearth, guard, h_met, g_met) in rows {
            let mut sim = home();
            to_covenant(&mut sim, area, carried(Faction::Tidewardens));
            act(&mut sim, HomeAction::PlaceShelf { plot: PlotId(0) });
            act(&mut sim, HomeAction::PlaceShelf { plot: PlotId(1) });
            run_to_close(&mut sim);
            for id in builds {
                assert_eq!(refusal(&act(&mut sim, build(id))), None, "{area:?} {id}");
            }
            act(&mut sim, HomeAction::CloseMonth);
            let s = sim.summary().unwrap();
            assert_eq!(
                (s.end.hearth, s.end.guard),
                (hearth, guard),
                "{area:?} {builds:?}"
            );
            assert_eq!(
                (s.aims[0].met, s.aims[1].met),
                (h_met, g_met),
                "{area:?} {builds:?}"
            );
        }
    }

    /// `free_use_close`'s play: a Science Say the Tidewardens win close, both shelves and Bench 1
    /// readying Season Board on day 16, Season Board then Fallow Trim built after the dawn step
    /// of day 31, and the Month closed at the dawn of 46.
    fn free_use_close_play() -> HomeSim {
        let mut sim = home();
        to_covenant(&mut sim, Area::Science, close(Faction::Tidewardens));
        place_both_shelves(&mut sim);
        let ready_season_board = HomeAction::Assign {
            bench: BenchId(0),
            job: JobChoice::ReadyUse {
                use_id: "PLA-2c.People".into(),
            },
        };
        assert_accepted(&mut sim, ready_season_board);
        run_quietly_to_dawn(&mut sim, 31);
        act_nothing(&mut sim); // the dawn step of day 31
        assert_accepted(&mut sim, build("PLA-2c.People"));
        assert_accepted(&mut sim, build("PLA-2c.Planet"));
        run_to_close(&mut sim);
        assert_accepted(&mut sim, HomeAction::CloseMonth);
        sim
    }

    #[test]
    fn the_summary_holds_v2s_lines() {
        // V2 L1553
        let sim = free_use_close_play();
        let s = sim.summary().unwrap();
        assert_eq!(
            s.say,
            Some((Faction::Tidewardens, Area::Science, "PLA-2c.Science".into()))
        );
        assert_eq!(s.result, Some(ResultName::WeighedClose));
        assert_eq!(
            (s.start.hearth, s.start.guard, s.start.accord),
            (55, 60, 50)
        );
        assert_eq!(s.aims.len(), 4);
        assert_eq!(
            (
                s.dissents.ironcrown,
                s.notes_pla,
                s.mark.clone(),
                s.soundings_built
            ),
            (1, 3, None, 0)
        );
        assert_eq!(s.tally, sim.ledger().tally_line);
    }

    #[test]
    fn summary_lines_say_none_without_a_covenant() {
        // M14 Task 6's Month without a covenant: Long Count never assigned.
        let mut sim = home();
        dismiss_start_card(&mut sim);
        run_to_close(&mut sim);
        assert_accepted(&mut sim, HomeAction::CloseMonth);
        let lines = summary_lines(&sim.summary().unwrap());
        assert_eq!(lines[..2], ["say none", "result none"]);
        assert!(lines.iter().any(|l| l == "mark none"));
        assert!(lines.iter().any(|l| l == "tally none"));
    }

    #[test]
    fn summary_lines_follow_ha_3_12s_order_and_words() {
        let at = |hearth, guard| Measures {
            hearth,
            guard,
            accord: 50,
        };
        let s = Summary {
            say: Some((Faction::Tidewardens, Area::Science, "PLA-2c.Science".into())),
            result: Some(ResultName::WeighedClose),
            quiet_says: vec![],
            start: at(55, 60),
            end: at(58, 60),
            aims: vec![
                aim_result(Aim::Hearth, 58, 58),
                aim_result(Aim::Guard, 60, 60),
                aim_result(Aim::Purse, 299, 300),
                aim_result(Aim::Question, 1, 1),
            ],
            aether: aether(299) + 59,
            dissents: PerFaction {
                tidewardens: 0,
                ironcrown: 1,
            },
            hands_lost: PerFaction {
                tidewardens: 2,
                ironcrown: 3,
            },
            notes_pla: 3,
            mark: Some("Open Almanac".into()),
            tally: None,
            soundings_built: 0,
            sealed: Some("test:w2".into()),
            age_seed: 0x0A37_F0E5_D00D_2026,
        };
        assert_eq!(
            summary_lines(&s),
            [
                "say Tidewardens Science PLA-2c.Science",
                "result WeighedClose",
                "hearth 55 58",
                "guard 60 60",
                "accord 50 50",
                "aim hearth 58 of 58 met",
                "aim guard 60 of 60 met",
                "aim purse 299 of 300 missed",
                "aether 299",
                "dissents tidewardens 0 ironcrown 1",
                "hands tidewardens 2 ironcrown 3",
                "notes PLA 3",
                "mark Open Almanac",
                "tally none",
                "aim question 1 of 1 met",
                "sealed test:w2",
                "age_seed 0x0A37F0E5D00D2026",
            ]
        );
    }

    #[test]
    fn each_quiet_say_has_its_line_after_the_result() {
        let mut s = closed_month().summary().unwrap();
        s.quiet_says = vec![QuietSay {
            discovery: "PLA-2d".into(),
            area: Area::War,
            use_id: "PLA-2d.War".into(),
            day: 21,
            bid: None,
        }];
        assert_eq!(summary_lines(&s)[2], "quiet say day 21 War PLA-2d.War");
    }

    #[test]
    fn the_age_seed_is_shown_as_16_upper_case_hex_digits() {
        assert_eq!(format_seed(0x0A37_F0E5_D00D_2026), "0x0A37F0E5D00D2026"); // MOCK SummaryCard
        assert_eq!(format_seed(1), "0x0000000000000001");
    }

    #[test]
    fn there_is_no_summary_before_the_close() {
        let mut sim = home();
        to_covenant(&mut sim, Area::Science, carried(Faction::Tidewardens));
        assert_eq!(sim.summary(), None);
        run_to_close(&mut sim);
        assert_eq!(sim.summary(), None);
        assert_accepted(&mut sim, HomeAction::CloseMonth);
        assert!(sim.summary().is_some());
    }
}
