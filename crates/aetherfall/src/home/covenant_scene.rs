//! The covenant on the Table. This file holds the Tally Wall line's text (M13 Task 10), which the
//! Say card's last row and the Tally Wall (M13 Task 13) both show.

use af_home::{
    data::HomeData,
    ledger::{TallyLine, Tender},
};

use super::text::{
    HomeText, area_name, date_line, discovery_name, faction_name, grouped, result_name_text,
    use_object_name,
};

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
pub fn tally_text(line: &TallyLine, data: &HomeData, text: &HomeText) -> TallyText {
    let (held, lost) = held_and_lost(line);
    let head = text
        .line("tally.head")
        .replace("{date}", &date_line(&data.calendar, line.day))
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
        HomeSim::from_save(HomeData::builtin().unwrap(), save).unwrap_or_else(|e| panic!("{e}"))
    }

    /// The `say_*` fixture `name` replayed to the Say, its Dismiss left out so the Say stays open.
    pub(crate) fn at_the_say(name: &str) -> HomeSim {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../af_home/tests/fixtures")
            .join(format!("{name}.log"));
        let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let mut log = HomeLog::from_text(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
        log.commands
            .retain(|command| command.action != HomeAction::Dismiss(Prompt::Say));
        let mut sim = HomeSim::new(HomeData::builtin().unwrap(), &log.setup)
            .unwrap_or_else(|e| panic!("{e}"));
        replay_steps(&mut sim, &log, SAY_FIXTURE_UNTIL, |_, _| {});
        assert!(
            sim.ledger().prompts.contains(&Prompt::Say),
            "{name} did not reach the Say"
        );
        sim
    }
}

#[cfg(test)]
mod tests {
    use super::{say_homes::at_the_say, *};

    fn tally_of(fixture: &str) -> TallyText {
        let sim = at_the_say(fixture);
        let line = sim.ledger().tally_line.as_ref().unwrap();
        tally_text(line, sim.data(), &HomeText::builtin().unwrap())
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
