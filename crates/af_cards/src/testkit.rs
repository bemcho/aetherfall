//! Synthetic Library content for pack and workshop tests.
use crate::{card::*, pack::*, use_row::*};
use Duration::*;
use Measure::*;

pub fn fixture_files() -> (String, String) {
    let cards = fixture_cards();
    let text = write_cards(&cards);
    let pack = Pack {
        id: "slice".into(),
        title: "Fixture slice".into(),
        version: (0, 1, 0),
        format: PACK_FORMAT,
        card_count: cards.len() as u32,
        content_hash: content_hash(text.as_bytes()),
        build_date: "2026-12-11".into(),
        sources: vec![],
    };
    (
        ron::ser::to_string_pretty(&pack, ron::ser::PrettyConfig::new()).unwrap(),
        text,
    )
}
pub fn fixture_slice() -> SlicePack {
    let (p, c) = fixture_files();
    load_pack(&p, c.as_bytes(), &[], false).unwrap()
}

pub fn fixture_cards() -> Vec<Card> {
    let mut cards = Vec::new();
    for (i, tags) in [
        "weather",
        "weather climate",
        "climate",
        "climate giant-planets",
        "giant-planets",
        "giant-planets weather",
    ]
    .iter()
    .enumerate()
    {
        let n = i + 1;
        let id = format!("arxiv:fixture.{n:02}");
        let mut game = game(n, tags);
        game.tier = 2;
        game.bridge = Some("The surveyors use the wind estimates to choose a safer route.".into());
        game.uses = uses(&id, n);
        game.common_use = Some(row(&id, Area::Common, vec![Effect::Text], vec![]));
        cards.push(card(id, n, game));
    }
    for (i, (founding, tag)) in [
        ("PLA-1a", "deep-survey"),
        ("PLA-1b", "recovery"),
        ("PLA-1c", "climate"),
        ("PLA-2a", "climate"),
        ("PLA-2b", "weather"),
    ]
    .into_iter()
    .enumerate()
    {
        let n = i + 1;
        let mut game = game(n, tag);
        game.primer_of = Some(founding.into());
        cards.push(card(format!("primer:Qfixture{n}"), n, game));
    }
    cards
}

fn game(n: usize, tags: &str) -> GameHalf {
    GameHalf {
        name: format!("Wind Survey {n}"),
        field: Field::PLA,
        tier: 1,
        tags: tags.split_whitespace().map(String::from).collect(),
        needs: vec![],
        join: None,
        bridge: None,
        uses: vec![],
        common_use: None,
        pattern: None,
        primer_of: None,
    }
}

fn card(id: String, n: usize, game: GameHalf) -> Card {
    let primer = game.primer_of.is_some();
    let source_id = id.split_once(':').unwrap().1;
    let title = format!("Wind observations {n}");
    let author = "Ada Sample";
    let paper = "https://creativecommons.org/licenses/by/4.0/";
    let date = "2026-12-11";
    let source = if primer { "Wikidata" } else { "arXiv" };
    let year = if primer { 1687 } else { 2021 };
    let real = RealHalf {
        title: title.clone(),
        authors: vec![author.into()],
        author_count: 1,
        byline: None,
        year,
        venue: "Fixture Journal".into(),
        status: if primer {
            Status::Established
        } else {
            Status::Preprint
        },
        source_url: if primer {
            format!("https://www.wikidata.org/wiki/{source_id}")
        } else {
            arxiv_url(source_id)
        },
        doi: None,
        known: "Wind speeds vary with altitude.".into(),
        found:
            "The observers measured stronger winds higher up. The change persisted through winter."
                .into(),
        matters: "These measurements help forecast storms.".into(),
        terms: vec![("altitude".into(), "height above sea level".into())],
        abstract_text: (!primer).then(|| format!("Fixture abstract {n}.")),
    };
    let prov = Provenance {
        source: source.into(),
        source_id: source_id.into(),
        facts_from: source.into(),
        licence: if primer {
            "PD-old"
        } else {
            "CC0-1.0 (metadata)"
        }
        .into(),
        licence_url: if primer {
            "https://creativecommons.org/publicdomain/mark/1.0/"
        } else {
            "https://creativecommons.org/publicdomain/zero/1.0/"
        }
        .into(),
        paper_licence_url: (!primer).then(|| paper.into()),
        licence_seen_on: date.into(),
        licence_seen_by: if primer { SeenBy::Person } else { SeenBy::Tool },
        abstract_ok: true,
        attribution: if primer {
            format!("{author}, \"{title}\" ({year}). Facts from Wikidata (CC0 1.0).")
        } else {
            format!(
                "{author}, \"{title}\", Fixture Journal ({year}). arXiv:{source_id}. Abstract from arXiv.org metadata (CC0 1.0). Paper licence: CC BY 4.0 {paper}."
            )
        },
        drafted_by: "Fixture draft 1".into(),
        reviewed_by: "Fixture check 1".into(),
        reviewed_on: date.into(),
        retraction_checked_on: date.into(),
    };
    Card {
        id,
        rev: 1,
        kind: CardKind::Real,
        fixed: false,
        retired: false,
        real: Some(real),
        game: Some(game),
        prov,
    }
}

fn arxiv_url(source_id: &str) -> String {
    format!("https://arxiv.org/abs/{source_id}")
}

fn row(id: &str, area: Area, effects: Vec<Effect>, measures: Vec<(Measure, i32, Duration)>) -> Use {
    let object = match area {
        Area::Science => Object::Method("Wind Tables".into()),
        Area::People => Object::Service("Wind Reports".into()),
        Area::Planet => Object::Work("Wind Screens".into()),
        Area::Horizon => Object::Venture("Wind Watch".into()),
        Area::Common => Object::Common,
        Area::War => unreachable!(),
    };
    Use {
        id: format!("{id}.{area:?}"),
        discovery: id.into(),
        area,
        object,
        first_use: "Observers chart the winds.".into(),
        effects,
        measures,
        gains: "Crews can plan safer routes.".into(),
        prop: None,
        mark: None,
        sounding: area == Area::Horizon,
        keel_part: None,
    }
}

fn uses(id: &str, n: usize) -> Vec<Use> {
    let science = method(id, n);
    let effect = if n.is_multiple_of(2) {
        Effect::RemainingOnce(4)
    } else {
        Effect::RemainingPerMending(2)
    };
    let planet = row(
        id,
        Area::Planet,
        vec![effect],
        vec![(Ground, 2, Perm), (Hearth, -1, Perm)],
    );
    let people = |effects, measures| row(id, Area::People, effects, measures);
    match n {
        1 => vec![
            science,
            people(
                vec![],
                vec![(Hearth, 2, Perm), (Share, 1, Perm), (Guard, -1, Perm)],
            ),
            planet,
        ],
        2 => vec![
            science,
            people(
                vec![Effect::CityLoad(-300)],
                vec![(Hearth, 2, Perm), (Guard, -1, Perm)],
            ),
            planet,
        ],
        3 => vec![
            science,
            planet,
            people(
                vec![],
                vec![(Hearth, 2, Perm), (Guard, 1, Perm), (Share, -1, Perm)],
            ),
        ],
        _ => {
            let rise = match n {
                4 => Guard,
                5 => Share,
                _ => Ground,
            };
            let effect = if n == 5 {
                discount(DiscountTarget::Studies)
            } else {
                Effect::GleanPerDay {
                    aether: 2,
                    days: None,
                }
            };
            vec![
                science,
                planet,
                row(
                    id,
                    Area::Horizon,
                    vec![effect],
                    vec![(rise, 1, Perm), (Hearth, -1, Days(60))],
                ),
            ]
        }
    }
}
fn discount(target: DiscountTarget) -> Effect {
    Effect::AetherDiscount {
        target,
        amount: Discount::Percent(10),
        days: None,
    }
}
fn method(id: &str, n: usize) -> Use {
    let research = discount(DiscountTarget::Research {
        fields: vec![Field::PLA],
        tiers: vec![2, 3],
    });
    let studies = discount(DiscountTarget::Studies);
    let small = Effect::GleanPerDay {
        aether: 1,
        days: None,
    };
    let effects = match n {
        1 | 5 => vec![Effect::BenchDayDiscount {
            fields: vec![Field::PLA],
            tiers: vec![2, 3],
            percent: 15,
        }],
        3 => vec![research, small],
        4 => vec![studies, small],
        _ => vec![research, studies],
    };
    let cost = if matches!(n, 2 | 6) {
        (Share, -1, Perm)
    } else {
        (Hearth, -1, Days(30))
    };
    row(id, Area::Science, effects, vec![cost])
}

/// The draw fixture of M16: six PLA tier-2 cards whose tags give every draw weight, two Primers
/// and `test:x3`, a tier-3 card that a tier-2 draw must leave out. It stays apart from
/// [`fixture_slice`], which mirrors the shipped pack.
pub fn test_pack() -> SlicePack {
    let cards = test_pack_cards();
    let pack = Pack {
        id: "test".into(),
        title: "Test pack".into(),
        version: (0, 1, 0),
        format: PACK_FORMAT,
        card_count: cards.len() as u32,
        content_hash: content_hash(write_cards(&cards).as_bytes()),
        build_date: TEST_DATE.into(),
        sources: vec![],
    };
    SlicePack { pack, cards }
}

const TEST_DATE: &str = "2026-12-11";
const TEST_AUTHOR: &str = "Ada Sample";
const PAPER_LICENCE_URL: &str = "https://creativecommons.org/licenses/by/4.0/";

// A lead is `known` plus the first sentence of `found`: 10 + 15 words, within the 20 to 40 that
// the test pack's leads keep to.
const KNOWN: &str = "Surveyors have long logged the winds of the test world.";
const FOUND_FIRST: &str =
    "A new survey found that winds grow steadily stronger at greater heights above the ground.";
const FOUND_NEXT: &str = "The same pattern held in every season.";

// (id, tags, tier). The weather cards come first, so `test:w1` is card number 1 and its arXiv ID
// is the 2401.00001 that the Library's page test reads.
const TEST_POOL_CARDS: [(&str, &str, u8); 7] = [
    ("test:w1", "weather", 2),
    ("test:w2", "weather climate", 2),
    ("test:c1", "climate", 2),
    ("test:c2", "climate weather", 2),
    ("test:g1", "giant-planets", 2),
    ("test:g2", "giant-planets weather", 2),
    ("test:x3", "weather", 3),
];

// (id, founding, tag)
const TEST_PRIMERS: [(&str, &str, &str); 2] = [
    ("test:p1", "PLA-1a", "climate"),
    ("test:p2", "PLA-2b", "weather"),
];

/// The cards in id order, as `load_pack` returns them from `write_cards`.
fn test_pack_cards() -> Vec<Card> {
    let mut cards = Vec::new();
    for (id, tags, tier) in TEST_POOL_CARDS {
        let number = cards.len() + 1;
        let game = test_game(id, number, tags, tier);
        cards.push(test_card(id, number, game));
    }
    for (id, founding, tag) in TEST_PRIMERS {
        let number = cards.len() + 1;
        let game = test_primer_game(number, tag, founding);
        cards.push(test_card(id, number, game));
    }
    cards.sort_by_key(|card| card.id.clone());
    cards
}

fn test_game(id: &str, number: usize, tags: &str, tier: u8) -> GameHalf {
    let mut game = game(number, tags);
    game.tier = tier;
    game.bridge = Some("The surveyors use the wind estimates to choose a safer route.".into());
    game.uses = uses(id, number);
    game.common_use = Some(row(id, Area::Common, vec![Effect::Text], vec![]));
    game
}

fn test_primer_game(number: usize, tag: &str, founding: &str) -> GameHalf {
    let mut game = game(number, tag);
    game.primer_of = Some(founding.into());
    game
}

/// A Real card from arXiv whose `source_id` is `2401.<number>`, the number padded to five digits,
/// and whose `source_url` links to that ID.
fn test_card(id: &str, number: usize, game: GameHalf) -> Card {
    let primer = game.primer_of.is_some();
    let source_id = format!("2401.{number:05}");
    let title = format!("Wind observations {number}");
    let real = RealHalf {
        title: title.clone(),
        authors: vec![TEST_AUTHOR.into()],
        author_count: 1,
        byline: None,
        year: 2021,
        venue: "Test Journal".into(),
        status: if primer {
            Status::Established
        } else {
            Status::Preprint
        },
        source_url: arxiv_url(&source_id),
        doi: None,
        known: KNOWN.into(),
        found: format!("{FOUND_FIRST} {FOUND_NEXT}"),
        matters: "Better wind estimates help planners choose safer routes.".into(),
        terms: vec![("altitude".into(), "height above sea level".into())],
        abstract_text: (!primer).then(|| "Fixture abstract $alpha$.".into()),
    };
    let prov = Provenance {
        source: "arXiv".into(),
        source_id: source_id.clone(),
        facts_from: "arXiv".into(),
        licence: "CC0-1.0 (metadata)".into(),
        licence_url: "https://creativecommons.org/publicdomain/zero/1.0/".into(),
        paper_licence_url: (!primer).then(|| PAPER_LICENCE_URL.into()),
        licence_seen_on: TEST_DATE.into(),
        licence_seen_by: SeenBy::Tool,
        abstract_ok: true,
        attribution: format!("{TEST_AUTHOR}, \"{title}\" (2021). arXiv:{source_id}."),
        drafted_by: "Test draft 1".into(),
        reviewed_by: "Test check 1".into(),
        reviewed_on: TEST_DATE.into(),
        retraction_checked_on: TEST_DATE.into(),
    };
    Card {
        id: id.into(),
        rev: 1,
        kind: CardKind::Real,
        fixed: false,
        retired: false,
        real: Some(real),
        game: Some(game),
        prov,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::price::builtin_band;
    use crate::text::{first_sentence, words};

    #[test]
    fn test_pack_is_a_pack_the_loader_accepts() {
        let pack = test_pack();
        let layout = ron::ser::PrettyConfig::new();
        let pack_ron = ron::ser::to_string_pretty(&pack.pack, layout).unwrap();
        let cards_ron = write_cards(&pack.cards);
        let loaded = load_pack(&pack_ron, cards_ron.as_bytes(), &[], false);
        assert_eq!(loaded, Ok(pack));
    }

    #[test]
    fn every_test_pack_lead_is_20_to_40_words() {
        let abbreviations = builtin_band().text.abbreviations;
        for card in test_pack().pool() {
            let real = card.real.as_ref().unwrap();
            let known = words(&real.known);
            let found = words(first_sentence(&real.found, &abbreviations));
            let lead_words = known + found;
            assert!(
                (20..=40).contains(&lead_words),
                "{}: {lead_words} words",
                card.id
            );
        }
    }

    #[test]
    fn test_w1_has_the_term_uses_and_arxiv_id_the_library_page_test_reads() {
        let pack = test_pack();
        let w1 = pack.card("test:w1").unwrap();
        assert_eq!(w1.real.as_ref().unwrap().terms.len(), 1);
        assert_eq!(w1.game.as_ref().unwrap().uses.len(), 3);
        assert_eq!(w1.prov.source_id, "2401.00001");
    }

    #[test]
    fn every_test_pack_link_ends_with_its_cards_arxiv_id() {
        for card in test_pack().cards {
            assert_eq!(card.prov.source, "arXiv", "{}", card.id);
            let url = card.real.unwrap().source_url;
            let source_id = card.prov.source_id;
            assert!(
                url.ends_with(&format!("/{source_id}")),
                "{}: {url} is not the link of {source_id}",
                card.id
            );
        }
    }
}
