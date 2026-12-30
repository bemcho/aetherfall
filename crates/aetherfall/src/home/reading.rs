//! The reading decisions of the leads card and the Library (HARCH 1.6, V3 11.2).

use af_cards::{
    card::{Card, RealHalf, Status},
    price::builtin_band,
    text::{first_sentence, words},
    use_row::{Duration, Measure, Object, PatternRef, Use},
};
use af_home::data::HomeData;
use bevy::log::warn;
use std::sync::OnceLock;

use super::text::{HomeText, area_name, measure_word};

static ABBREVIATIONS: OnceLock<Vec<String>> = OnceLock::new();

/// `bands.ron`'s one sentence-abbreviation list, read once, so a lead cuts sentences exactly as
/// packsmith's checks 12 and 13 do (HARCH 4.8 and section 10 item 15).
pub fn abbreviations() -> &'static [String] {
    ABBREVIATIONS.get_or_init(|| builtin_band().text.abbreviations)
}

/// A Trial lead: the card's kind in words, its play name and tags, and its text.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LeadView {
    pub label: String,
    pub name: String,
    pub tags: Vec<String>,
    pub text: String,
    pub words: usize,
}

/// The lead a card makes at a Trial: `known`, one space, then the first sentence of `found`
/// (V3 L6055, V3 13.2 #4). None for a card without a real half, or without the game half its
/// play name and tags come from.
pub fn lead_view(card: &Card, text: &HomeText) -> Option<LeadView> {
    let real = card.real.as_ref()?;
    let game = card.game.as_ref()?;
    let lead_text = format!(
        "{} {}",
        real.known,
        first_sentence(&real.found, abbreviations())
    );
    let count = words(&lead_text) as usize;
    Some(LeadView {
        label: text.line("real_science").to_owned(),
        name: game.name.clone(),
        tags: game.tags.clone(),
        text: lead_text,
        words: count,
    })
}

/// Whether a label pill says real science or Aetherfall fiction (V3 L417, L422).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LabelPillKind {
    Real,
    Fiction,
}

/// One line of a card's Library page, in the order V3 L6058 and L2860 print it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PageLine {
    Label {
        kind: LabelPillKind,
        text: String,
    },
    Title(String),
    Byline(String),
    Status(String),
    Section {
        heading: String,
        body: String,
    },
    FoldedAbstract {
        label: String,
        body: String,
    },
    Term {
        word: String,
        meaning: String,
    },
    Note(String),
    Credit(String),
    Link(String),
    Rule,
    Bridge(String),
    Use {
        heading: String,
        first_use: String,
        measures: String,
        weighed: String,
    },
}

/// A Real card's Library page, top to bottom: its kind, title, byline, status, digest, terms,
/// note, credit, the folded abstract of an arXiv card, the link; then, below the rule, the
/// invented half with the bridge and the uses in their order (V3 L6058, L2860). `data` names the
/// Patterns.
pub fn card_page(card: &Card, text: &HomeText, data: &HomeData) -> Vec<PageLine> {
    let real = card
        .real
        .as_ref()
        .expect("a Library page belongs to a Real card");
    let mut page = vec![
        PageLine::Label {
            kind: LabelPillKind::Real,
            text: real_label(card, text),
        },
        PageLine::Title(real.title.clone()),
        PageLine::Byline(byline_line(real, text)),
        PageLine::Status(status_line(&real.status, text)),
    ];
    for (heading, body) in [
        ("heading_known", &real.known),
        ("heading_found", &real.found),
        ("heading_matters", &real.matters),
    ] {
        page.push(section(text, heading, body));
    }
    page.extend(real.terms.iter().map(|(word, meaning)| PageLine::Term {
        word: word.clone(),
        meaning: meaning.clone(),
    }));
    page.push(PageLine::Note(text.line("explained_by").to_owned()));
    page.push(PageLine::Credit(card.prov.attribution.clone()));
    page.extend(abstract_lines(card, real, text));
    page.push(PageLine::Link(real.source_url.clone()));
    let Some(game) = card.game.as_ref() else {
        return page;
    };
    if game.primer_of.is_some() {
        return page;
    }
    page.push(PageLine::Rule);
    page.push(PageLine::Label {
        kind: LabelPillKind::Fiction,
        text: text.line("in_aetherfall").to_owned(),
    });
    if let Some(bridge) = &game.bridge {
        page.push(PageLine::Bridge(bridge.clone()));
    }
    page.extend(
        game.uses
            .iter()
            .map(|use_row| use_line(use_row, text, data)),
    );
    page
}

/// The authors by the card's own rule: a set byline, or the names it lists and "and others"
/// when the paper has more authors (V3 L229).
pub fn byline(real: &RealHalf, text: &HomeText) -> String {
    if let Some(byline) = &real.byline {
        return byline.clone();
    }
    let mut names = real.authors.join(", ");
    let listed = u32::try_from(real.authors.len()).unwrap_or(u32::MAX);
    if real.author_count > listed {
        names.push(' ');
        names.push_str(text.line("and_others"));
    }
    names
}

/// A use's measure changes in words: "Hearth -1 for 30 days, Ground +2" (owner decision
/// 2026-12-11, the ASCII sign).
pub fn measures_text(measures: &[(Measure, i32, Duration)], text: &HomeText) -> String {
    measures
        .iter()
        .map(|&(measure, value, duration)| measure_change(measure, value, duration, text))
        .collect::<Vec<_>>()
        .join(", ")
}

fn real_label(card: &Card, text: &HomeText) -> String {
    let primer = card
        .game
        .as_ref()
        .is_some_and(|game| game.primer_of.is_some());
    text.line(if primer {
        "primer_label"
    } else {
        "real_science"
    })
    .to_owned()
}

fn byline_line(real: &RealHalf, text: &HomeText) -> String {
    format!("{}, {}, {}", byline(real, text), real.year, real.venue)
}

fn status_line(status: &Status, text: &HomeText) -> String {
    text.line(match status {
        Status::Preprint => "status_preprint",
        Status::Reviewed => "status_reviewed",
        Status::Established => "status_established",
    })
    .to_owned()
}

fn section(text: &HomeText, heading: &str, body: &str) -> PageLine {
    PageLine::Section {
        heading: text.line(heading).to_owned(),
        body: body.to_owned(),
    }
}

/// H49's folded abstract: shown only where its licence lets us, as the harvested text, with the
/// arXiv ID and paper licence beside it for an arXiv card.
fn abstract_lines(card: &Card, real: &RealHalf, text: &HomeText) -> Vec<PageLine> {
    if !card.prov.abstract_ok {
        return Vec::new();
    }
    let Some(body) = &real.abstract_text else {
        return Vec::new();
    };
    let mut lines = vec![PageLine::FoldedAbstract {
        label: text.line("show_original_abstract").to_owned(),
        body: body.clone(),
    }];
    if card.prov.source == "arXiv" {
        lines.push(section(text, "heading_arxiv_id", &card.prov.source_id));
        let licence = card
            .prov
            .paper_licence_url
            .as_deref()
            .unwrap_or_else(|| text.line("unknown_licence"));
        lines.push(section(text, "heading_paper_licence", licence));
    }
    lines
}

fn use_line(use_row: &Use, text: &HomeText, data: &HomeData) -> PageLine {
    PageLine::Use {
        heading: format!(
            "{}: {}",
            area_name(use_row.area, text),
            object_words(&use_row.object, data)
        ),
        first_use: use_row.first_use.clone(),
        measures: measures_text(&use_row.measures, text),
        weighed: text.line("not_yet_weighed").to_owned(),
    }
}

/// A use's object in words: "Method Wind Tables", "Pattern Salt-packed Seals", "Common".
fn object_words(object: &Object, data: &HomeData) -> String {
    let (kind, name) = match object {
        Object::Pattern(PatternRef::Named(id)) => ("Pattern", Some(pattern_name(id, data))),
        Object::Pattern(PatternRef::Field) => ("Pattern", None),
        Object::Method(name) => ("Method", Some(name.as_str())),
        Object::Work(name) => ("Work", Some(name.as_str())),
        Object::Service(name) => ("Service", Some(name.as_str())),
        Object::Venture(name) => ("Venture", Some(name.as_str())),
        Object::Common => ("Common", None),
    };
    match name {
        Some(name) => format!("{kind} {name}"),
        None => kind.to_owned(),
    }
}

/// A Pattern's name in the Pattern book. A pack made for another book can name one this book lacks:
/// its page keeps the id.
fn pattern_name<'a>(id: &'a str, data: &'a HomeData) -> &'a str {
    let Some(row) = data.patterns.iter().find(|row| row.id == id) else {
        warn!("Home library: the Pattern book has no {id}");
        return id;
    };
    &row.name
}

fn measure_change(measure: Measure, value: i32, duration: Duration, text: &HomeText) -> String {
    let name = measure_word(measure, text);
    let sign = if value.is_negative() { '-' } else { '+' };
    let change = format!("{name} {sign}{}", value.unsigned_abs());
    match duration {
        Duration::Perm => change,
        Duration::Days(days) => format!("{change} for {days} days"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::home::browser::{Os, browser_command};
    use af_cards::{pack::builtin_slice, testkit::test_pack, use_row::Measure};

    fn home_data() -> HomeData {
        HomeData::builtin().unwrap()
    }

    fn kind_name(line: &PageLine) -> &'static str {
        match line {
            PageLine::Label { .. } => "Label",
            PageLine::Title(_) => "Title",
            PageLine::Byline(_) => "Byline",
            PageLine::Status(_) => "Status",
            PageLine::Section { .. } => "Section",
            PageLine::FoldedAbstract { .. } => "FoldedAbstract",
            PageLine::Term { .. } => "Term",
            PageLine::Note(_) => "Note",
            PageLine::Credit(_) => "Credit",
            PageLine::Link(_) => "Link",
            PageLine::Rule => "Rule",
            PageLine::Bridge(_) => "Bridge",
            PageLine::Use { .. } => "Use",
        }
    }

    #[test]
    fn the_lead_text_is_known_and_the_first_sentence_by_the_band_list() {
        assert_eq!(
            abbreviations(),
            af_cards::price::builtin_band()
                .text
                .abbreviations
                .as_slice()
        );
        for card in test_pack().pool() {
            let real = card.real.as_ref().unwrap();
            let expected = format!(
                "{} {}",
                real.known,
                af_cards::text::first_sentence(&real.found, abbreviations())
            );
            assert_eq!(
                lead_view(card, &HomeText::builtin().unwrap()).unwrap().text,
                expected,
                "{}",
                card.id
            );
        }
    }

    #[test]
    fn every_lead_of_the_test_pack_is_real_science_with_its_tags_and_at_most_60_words() {
        let text = HomeText::builtin().unwrap();
        for card in test_pack().pool() {
            let lead = lead_view(card, &text).unwrap();
            assert_eq!(lead.label, "Real science");
            assert_eq!(lead.tags, card.game.as_ref().unwrap().tags);
            assert!(lead.words <= 60, "{}: {} words", card.id, lead.words);
            assert!(lead.text.starts_with(&card.real.as_ref().unwrap().known));
        }
    }

    #[test]
    #[ignore = "needs the shipped slice pack: M15 Task 16"]
    fn every_shipped_lead_is_at_most_60_words_and_every_link_is_arxiv() {
        let text = HomeText::builtin().unwrap();
        let lead_max_words = builtin_band().text.lead_max_words as usize; // 60, V3 L2839
        let pack = builtin_slice().unwrap();
        assert!(!pack.pool().is_empty());
        for card in pack.pool() {
            let lead = lead_view(card, &text).unwrap();
            assert!(
                lead.words <= lead_max_words,
                "{}: {} words",
                card.id,
                lead.words
            );
            let url = &card.real.as_ref().unwrap().source_url;
            assert!(url.starts_with("https://arxiv.org/abs/"), "{}", card.id); // V3 L6070
            assert!(browser_command(url, Os::Linux).is_ok(), "{}", card.id);
        }
    }

    #[test]
    fn a_real_cards_page_runs_in_v3s_order() {
        let page = card_page(
            test_pack().card("test:w1").unwrap(),
            &HomeText::builtin().unwrap(),
            &home_data(),
        );
        let kinds: Vec<&str> = page.iter().map(kind_name).collect();
        assert_eq!(
            kinds,
            [
                "Label",
                "Title",
                "Byline",
                "Status",
                "Section",
                "Section",
                "Section",
                "Term",
                "Note",
                "Credit",
                "FoldedAbstract",
                "Section",
                "Section",
                "Link",
                "Rule",
                "Label",
                "Bridge",
                "Use",
                "Use",
                "Use",
            ]
        );
        assert_eq!(
            page[0],
            PageLine::Label {
                kind: LabelPillKind::Real,
                text: "Real science".into()
            }
        );
        assert_eq!(
            page[10],
            PageLine::FoldedAbstract {
                label: "Show the original abstract".into(),
                body: "Fixture abstract $alpha$.".into()
            }
        );
        assert_eq!(
            page[11],
            PageLine::Section {
                heading: "arXiv ID".into(),
                body: "2401.00001".into()
            }
        );
        assert_eq!(
            page[12],
            PageLine::Section {
                heading: "Paper licence".into(),
                body: "https://creativecommons.org/licenses/by/4.0/".into()
            }
        );
        assert!(
            matches!(&page[15], PageLine::Label { kind: LabelPillKind::Fiction, text } if text == "In Aetherfall (invented)")
        );
        assert!(page.iter().all(
            |line| !matches!(line, PageLine::Use { weighed, .. } if weighed != "not yet weighed")
        ));
    }

    #[test]
    fn a_primers_page_has_its_label_and_nothing_below_the_link() {
        let pack = test_pack();
        let primer = pack.primers()[0];
        let page = card_page(primer, &HomeText::builtin().unwrap(), &home_data());
        assert_eq!(
            page[0],
            PageLine::Label {
                kind: LabelPillKind::Real,
                text: "Real science: a classic on a related question".into()
            }
        );
        assert!(matches!(page.last(), Some(PageLine::Link(_))));
        assert!(
            !page
                .iter()
                .any(|line| matches!(line, PageLine::FoldedAbstract { .. })),
            "{}: a link-only card has no fold",
            primer.id
        );
    }

    #[test]
    fn a_pattern_goes_by_its_name_in_the_months_own_book() {
        let mut data = home_data();
        let war = data.use_row("PLA-2d.War").unwrap().clone();
        let mut card = test_pack().card("test:w1").unwrap().clone();
        card.game.as_mut().unwrap().uses = vec![war];
        let text = HomeText::builtin().unwrap();
        let heading = |data: &HomeData| match card_page(&card, &text, data).pop() {
            Some(PageLine::Use { heading, .. }) => heading,
            other => panic!("the page ends with its use, not {other:?}"),
        };
        assert_eq!(heading(&data), "War: Pattern Salt-packed Seals");

        let id = "P-PLA-2d";
        let row = data.patterns.iter_mut().find(|row| row.id == id);
        row.unwrap().name = "Brine Seals".into();
        assert_eq!(heading(&data), "War: Pattern Brine Seals");

        data.patterns.retain(|row| row.id != id);
        assert_eq!(heading(&data), "War: Pattern P-PLA-2d");
    }

    #[test]
    fn the_byline_shows_three_names_and_others() {
        let text = HomeText::builtin().unwrap();
        let pack = test_pack();
        let card = pack.card("test:w1").unwrap();
        let mut real = card.real.as_ref().unwrap().clone();
        real.authors = vec!["A".into(), "B".into(), "C".into()];
        real.author_count = 6;
        real.byline = None;
        assert_eq!(byline(&real, &text), "A, B, C and others");
        real.byline = Some("X Collaboration".into());
        assert_eq!(byline(&real, &text), "X Collaboration");
    }

    #[test]
    fn measures_read_with_their_signs_and_days() {
        let text = HomeText::builtin().unwrap();
        assert_eq!(
            measures_text(
                &[
                    (Measure::Hearth, -1, Duration::Days(30)),
                    (Measure::Ground, 2, Duration::Perm),
                ],
                &text
            ),
            "Hearth -1 for 30 days, Ground +2"
        );
    }

    #[test]
    fn a_measure_the_board_never_shows_still_reads_by_its_name() {
        let text = HomeText::builtin().unwrap();
        assert_eq!(
            measures_text(&[(Measure::Share, 1, Duration::Perm)], &text),
            "Share +1"
        );
        assert_eq!(
            measures_text(&[(Measure::Learning, -2, Duration::Perm)], &text),
            "Learning -2"
        );
    }

    #[test]
    fn an_arxiv_card_without_a_paper_licence_reads_unknown() {
        let mut card = test_pack().card("test:w1").unwrap().clone();
        card.prov.paper_licence_url = None;
        let page = card_page(&card, &HomeText::builtin().unwrap(), &home_data());
        assert!(page.contains(&PageLine::Section {
            heading: "Paper licence".into(),
            body: "unknown".into()
        }));
    }

    #[test]
    fn the_digests_three_sections_precede_the_fold_and_hold_at_most_120_words() {
        let text = HomeText::builtin().unwrap();
        let data = home_data();
        for card in test_pack().pool() {
            let page = card_page(card, &text, &data);
            let digest = ["What was known", "What was found", "Why it matters"].map(|heading| {
                page.iter()
                    .find_map(|line| match line {
                        PageLine::Section {
                            heading: found,
                            body,
                        } if found == heading => Some(body.as_str()),
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("{}: no {heading} section", card.id))
            });
            let count: u32 = digest.into_iter().map(words).sum();
            assert!(count <= 120, "{}: {count} words", card.id);
            if let Some(fold) = page
                .iter()
                .position(|line| matches!(line, PageLine::FoldedAbstract { .. }))
            {
                for heading in ["What was known", "What was found", "Why it matters"] {
                    let at = page.iter().position(
                        |line| matches!(line, PageLine::Section { heading: found, .. } if found == heading),
                    );
                    assert!(
                        at.unwrap() < fold,
                        "{}: {heading} stays above the fold",
                        card.id
                    );
                }
            }
        }
    }
}
