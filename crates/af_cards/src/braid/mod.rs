//! The Braid rule (ADD 4.4): two findings, the stem and the graft, make one invented card.
//!
//! "ADD" is the volume 3 addendum on combining findings and "V3" is volume 3, both by line.

pub mod link;
pub mod rows;
pub mod tables;

use crate::card::Card;
use crate::hash::{HashValue, h};
use crate::tags::{TagRow, tag};
use crate::use_row::{Area, Measure, Use};
use serde::{Deserialize, Serialize};

/// The rule version V (ADD L223).
pub const BRAID_RULE: u32 = 1;

/// Why two cards may be combined: L1 to L4 of ADD L189 to L194.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub enum LinkClass {
    SharedTag,
    CrossRef,
    SameField,
    Neighbours,
}

/// Whether the faction may still prove a Braid with each scarce kind this Age (ADD L228).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Quota {
    pub headroom: bool,
    pub per_mending: bool,
}

/// Why the bench makes no Braid of a pair.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum BraidRefusal {
    NoLink,
    BadBond,
    /// A use fell outside its band (ADD L270). Holds what the check found.
    OutOfBand(String),
}

/// What the rule reads for one reading: `stem` and `graft` with the choices recorded at funding
/// (ADD L222 to L228).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct BraidInput<'a> {
    pub seed: u64,
    pub stem: &'a Card,
    pub graft: &'a Card,
    pub bond: Option<String>,
    /// The area the graft's covenant named.
    pub covenant_area: Option<Area>,
    pub quota: Quota,
    /// The attributive form, "Tidewarden" and not "Tidewardens" (ADD L267).
    pub faction: &'a str,
}

/// The one area a bond tag changes (ADD L247).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Swap {
    pub area_in: Area,
    pub area_out: Area,
    pub why: SwapWhy,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum SwapWhy {
    /// The graft's covenant named the area.
    Covenant,
    /// It is the first area of the bond tag the stem did not offer.
    FirstOfBond,
}

/// Input 4 (ADD L225): the graft's tags that may bond, its primary first.
pub fn bond_options(stem: &Card, graft: &Card, tags: &[TagRow]) -> Vec<String> {
    let stem_tags = real_tags(stem, tags);
    real_tags(graft, tags)
        .into_iter()
        .filter(|row| !stem_tags.contains(row))
        .map(|row| row.id.clone())
        .collect()
}

/// The bond the player gets without choosing (ADD L225).
pub fn default_bond(stem: &Card, graft: &Card, tags: &[TagRow]) -> Option<String> {
    bond_options(stem, graft, tags).into_iter().next()
}

/// Refuses a bond that is not one of the options, and a missing one while there are options
/// (ADD L225).
pub fn check_bond(
    stem: &Card,
    graft: &Card,
    bond: Option<&str>,
    tags: &[TagRow],
) -> Result<(), BraidRefusal> {
    let options = bond_options(stem, graft, tags);
    let allowed = match bond {
        Some(id) => options.iter().any(|option| option == id),
        None => options.is_empty(),
    };
    allowed.then_some(()).ok_or(BraidRefusal::BadBond)
}

/// The reading's key k, the root of everything the seed decides (ADD L232).
pub fn key(i: &BraidInput) -> u64 {
    use HashValue::{Int, Str};
    h(&[
        Int(i.seed),
        Str("BRAID"),
        Int(u64::from(BRAID_RULE)),
        Str(&i.stem.id),
        Int(u64::from(i.stem.rev)),
        Str(&i.graft.id),
        Int(u64::from(i.graft.rev)),
        Str(i.bond.as_deref().unwrap_or_default()),
        Str(i.covenant_area.map_or("", area_name)),
    ])
}

/// An area as the hash takes it (ADD L230).
fn area_name(area: Area) -> &'static str {
    match area {
        Area::War => "War",
        Area::Science => "Science",
        Area::Planet => "Planet",
        Area::People => "People",
        Area::Horizon => "Horizon",
        Area::Common => "Common",
    }
}

/// Step 3 (ADD L245): the higher parent's tier, at most one above the stem's.
pub fn tier(stem: u8, graft: u8) -> u8 {
    stem.max(graft).min(stem.saturating_add(1))
}

/// Step 4 (ADD L246): the stem's primary tag and the bond tag.
pub fn braid_tags(stem: &Card, bond: Option<&str>, tags: &[TagRow]) -> Vec<String> {
    let primary = real_tags(stem, tags).into_iter().next();
    let bond = bond.and_then(|id| real_tag(tags, id));
    primary
        .into_iter()
        .chain(bond)
        .map(|row| row.id.clone())
        .collect()
}

/// Step 5 (ADD L247): the three areas of the stem's primary tag, one of them swapped for an area
/// of the bond tag where both sets allow it. A stem with no real tag, which ADD L182 bars, has no
/// areas.
pub fn areas(
    stem: &Card,
    bond: Option<&str>,
    covenant: Option<Area>,
    tags: &[TagRow],
) -> (Vec<Area>, Option<Swap>) {
    let Some(primary) = real_tags(stem, tags).into_iter().next() else {
        return (vec![], None);
    };
    let swap = bond
        .and_then(|id| real_tag(tags, id))
        .and_then(|bond| swap_areas(&primary.areas, &bond.areas, covenant));
    let listed = primary.areas.map(|area| match swap {
        Some(swap) if swap.area_out == area => swap.area_in,
        _ => area,
    });
    (listed.to_vec(), swap)
}

fn swap_areas(listed: &[Area], bond: &[Area], covenant: Option<Area>) -> Option<Swap> {
    let is_candidate_in = |area: &Area| bond.contains(area) && !listed.contains(area);
    let is_candidate_out = |area: &Area| *area != Area::War && !bond.contains(area);
    let first_in = bond.iter().copied().find(is_candidate_in)?;
    let area_out = listed.iter().copied().rfind(is_candidate_out)?;
    let (area_in, why) = match covenant.filter(is_candidate_in) {
        Some(named) => (named, SwapWhy::Covenant),
        None => (first_in, SwapWhy::FirstOfBond),
    };
    Some(Swap {
        area_in,
        area_out,
        why,
    })
}

/// Step 7 (ADD L249): the measure M that a Venture of this Braid raises.
pub fn venture_measure(key: u64, stem: &Card, graft: &Card) -> Measure {
    const RISES: [Measure; 3] = [Measure::Guard, Measure::Share, Measure::Ground];
    let raised_by = |card: &Card| {
        let venture = use_in(card, Area::Horizon)?;
        RISES.into_iter().find(|&measure| raises(venture, measure))
    };
    raised_by(stem)
        .or_else(|| raised_by(graft))
        .unwrap_or_else(|| {
            let hash = h(&[HashValue::Int(key), HashValue::Str("M")]);
            RISES[(hash % RISES.len() as u64) as usize]
        })
}

/// The id a Braid is kept under (HARCH 3.24).
pub fn braid_id(key: u64) -> String {
    format!("braid:{key:016x}")
}

fn use_in(card: &Card, area: Area) -> Option<&Use> {
    card.game.as_ref()?.uses.iter().find(|u| u.area == area)
}

/// Whether the use changes the measure by a positive amount (ADD L239).
fn raises(u: &Use, measure: Measure) -> bool {
    u.measures
        .iter()
        .any(|&(changed, by, _)| changed == measure && by > 0)
}

/// The row of a tag that takes part in combining. A relic tag never does (ADD L182), nor does a
/// tag the table does not hold.
fn real_tag<'t>(tags: &'t [TagRow], id: &str) -> Option<&'t TagRow> {
    tag(tags, id).filter(|row| !row.relic)
}

/// The tags a card brings to a Braid, primary first (ADD L224). A relic primary leaves its place
/// to the second tag (ADD L182).
fn real_tags<'t>(card: &Card, tags: &'t [TagRow]) -> Vec<&'t TagRow> {
    card.game
        .iter()
        .flat_map(|game| &game.tags)
        .filter_map(|id| real_tag(tags, id))
        .collect()
}

#[cfg(test)]
mod fixtures {
    use super::bond_options;
    use super::link::{eligible, link};
    use super::tables::BraidTables;
    use crate::card::{Card, GameHalf};
    use crate::tags::{TagRow, builtin_tags, parse_tags};

    /// The rows of V3 frame 3 the fixture cards need beside the built-in Planetary ones. Rows that
    /// `tags.ron` gains later come first in the table and say the same.
    const OTHER_FIELDS: &str = r#"[
        TagRow(id: "damping", field: ENG, covers: "Vibration, stability, control of sway", areas: (Science, Planet, Horizon), relic: false), // V3 L442
        TagRow(id: "testing", field: ENG, covers: "Failure, inspection, reliability", areas: (Science, People, Planet), relic: false), // V3 L445
        TagRow(id: "stone-ceramics", field: MAT, covers: "Ceramics, cement, glass", areas: (War, Planet, People), relic: false), // V3 L447
        TagRow(id: "self-repair", field: MAT, covers: "Self-healing materials, coatings, corrosion", areas: (Science, Planet, People), relic: false), // V3 L449
        TagRow(id: "chemistry", field: MAT, covers: "Synthesis, catalysis, reactions", areas: (Science, Planet, Horizon), relic: false), // V3 L450
        TagRow(id: "fields", field: PHY, covers: "Electromagnetism, plasma, lightning", areas: (War, Planet, People), relic: false), // V3 L454
    ]"#;

    pub fn tags() -> Vec<TagRow> {
        let mut rows = builtin_tags();
        rows.extend(parse_tags(OTHER_FIELDS).unwrap());
        rows
    }

    pub fn tables() -> BraidTables {
        BraidTables::parse(include_str!("../../tests/fixtures/braid_tables.ron")).unwrap()
    }

    pub fn cards() -> Vec<Card> {
        ron::from_str(include_str!("../../tests/fixtures/braid_cards.ron")).unwrap()
    }

    /// The fixture card of that play name.
    pub fn fx(name: &str) -> Card {
        cards()
            .into_iter()
            .find(|card| card.game.as_ref().unwrap().name == name)
            .unwrap_or_else(|| panic!("no fixture card {name}"))
    }

    /// The fixture card of that play name with its game half changed.
    pub fn fx_with(name: &str, change: impl FnOnce(&mut GameHalf)) -> Card {
        let mut card = fx(name);
        change(card.game.as_mut().unwrap());
        card
    }

    /// Every stem, graft and bond the fixture cards that may be parents and link can make, in both
    /// orders.
    pub fn linked_readings() -> Vec<(Card, Card, Option<String>)> {
        let (tags, tables) = (tags(), tables());
        let parents: Vec<Card> = cards().into_iter().filter(eligible).collect();
        let mut readings = Vec::new();
        for stem in &parents {
            for graft in parents.iter().filter(|graft| graft.id != stem.id) {
                if link(stem, graft, &tags, &tables).is_none() {
                    continue;
                }
                for bond in bonds_of(stem, graft, &tags) {
                    readings.push((stem.clone(), graft.clone(), bond));
                }
            }
        }
        assert!(!readings.is_empty());
        readings
    }

    fn bonds_of(stem: &Card, graft: &Card, tags: &[TagRow]) -> Vec<Option<String>> {
        let options = bond_options(stem, graft, tags);
        if options.is_empty() {
            return vec![None];
        }
        options.into_iter().map(Some).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::{fx, fx_with, linked_readings, tags};
    use super::*;
    use std::collections::BTreeSet;

    const ANY_COVENANT: [Option<Area>; 6] = [
        None,
        Some(Area::War),
        Some(Area::Science),
        Some(Area::Planet),
        Some(Area::People),
        Some(Area::Horizon),
    ];

    /// Water on Mortar, as ADD Example 2's reading 2 funds it (ADD L434, L466, L478).
    fn water_on_mortar<'a>(water: &'a Card, mortar: &'a Card) -> BraidInput<'a> {
        BraidInput {
            seed: 0x0A37_F0E5_D00D_2026,
            stem: water,
            graft: mortar,
            bond: Some("stone-ceramics".into()),
            covenant_area: Some(Area::People),
            quota: Quota {
                headroom: true,
                per_mending: true,
            },
            faction: "Slatehand",
        }
    }

    #[test]
    fn the_rule_version_is_1() {
        assert_eq!(BRAID_RULE, 1);
    }

    #[test]
    fn mortar_on_water_swaps_people_out_for_the_covenants_horizon() {
        // ADD L468
        assert_eq!(
            areas(
                &fx("Self-healing Mortar"),
                Some("chemistry"),
                Some(Area::Horizon),
                &tags()
            ),
            (
                vec![Area::War, Area::Planet, Area::Horizon],
                Some(Swap {
                    area_in: Area::Horizon,
                    area_out: Area::People,
                    why: SwapWhy::Covenant,
                })
            )
        );
    }

    #[test]
    fn a_covenant_that_is_no_candidate_gives_way_to_the_bonds_first_area() {
        // ADD L247: Planet is on the list already, so Science, first in chemistry's order, comes in
        let (areas, swap) = areas(
            &fx("Self-healing Mortar"),
            Some("chemistry"),
            Some(Area::Planet),
            &tags(),
        );
        assert_eq!(areas, [Area::War, Area::Planet, Area::Science]);
        assert_eq!(swap.unwrap().why, SwapWhy::FirstOfBond);
    }

    #[test]
    fn water_on_mortar_brings_people_in_for_horizon() {
        // ADD L478
        let (areas, _swap) = areas(
            &fx("Water From Air"),
            Some("stone-ceramics"),
            Some(Area::People),
            &tags(),
        );
        assert_eq!(areas, [Area::Science, Area::Planet, Area::People]);
    }

    #[test]
    fn storm_on_twist_brings_people_in_for_horizon() {
        // V3 L473, L445 by ADD L247
        let (areas, swap) = areas(&fx("A Shrinking Storm"), Some("testing"), None, &tags());
        assert_eq!(areas, [Area::Science, Area::Planet, Area::People]);
        assert_eq!(swap.unwrap().why, SwapWhy::FirstOfBond);
    }

    #[test]
    fn twist_on_storm_bonds_either_storm_tag_and_weather_swaps_nothing() {
        // ADD L225, L247
        let (twist, storm) = (fx("Twist Before Breaking"), fx("A Shrinking Storm"));
        assert_eq!(
            bond_options(&twist, &storm, &tags()),
            ["giant-planets", "weather"]
        );
        assert_eq!(
            areas(&twist, Some("giant-planets"), None, &tags()).0,
            [Area::Science, Area::Horizon, Area::Planet]
        );
        assert_eq!(
            areas(&twist, Some("weather"), None, &tags()),
            (vec![Area::Science, Area::People, Area::Planet], None)
        );
    }

    #[test]
    fn without_a_bond_the_stem_keeps_its_areas_and_its_one_tag() {
        // ADD L246, L247
        let mortar = fx("Self-healing Mortar");
        assert_eq!(
            areas(&mortar, None, Some(Area::Horizon), &tags()),
            (vec![Area::War, Area::Planet, Area::People], None)
        );
        assert_eq!(braid_tags(&mortar, None, &tags()), ["stone-ceramics"]);
    }

    #[test]
    fn a_braid_carries_the_stems_primary_and_the_bond() {
        // ADD L468
        assert_eq!(
            braid_tags(&fx("Self-healing Mortar"), Some("chemistry"), &tags()),
            ["stone-ceramics", "chemistry"]
        );
    }

    #[test]
    fn a_bond_equal_to_a_stem_tag_is_refused() {
        // ADD L225: weather is the Storm's own second tag
        let (storm, damper) = (fx("A Shrinking Storm"), fx("Weather damper"));
        assert_eq!(bond_options(&storm, &damper, &tags()), ["damping"]);
        let check = |bond| check_bond(&storm, &damper, bond, &tags());
        assert_eq!(check(Some("damping")), Ok(()));
        assert_eq!(check(Some("weather")), Err(BraidRefusal::BadBond));
        assert_eq!(check(None), Err(BraidRefusal::BadBond));
    }

    #[test]
    fn a_pair_with_nothing_to_bond_takes_no_bond() {
        // ADD L225: the graft's only tag is the stem's own
        let (climate, other) = (fx("A climate card"), fx("A climate card"));
        assert_eq!(default_bond(&climate, &other, &tags()), None);
        assert_eq!(check_bond(&climate, &other, None, &tags()), Ok(()));
    }

    #[test]
    fn the_default_bond_is_the_grafts_primary_where_it_may_bond() {
        // ADD L225
        let (storm, twist) = (fx("A Shrinking Storm"), fx("Twist Before Breaking"));
        assert_eq!(
            default_bond(&twist, &storm, &tags()).as_deref(),
            Some("giant-planets")
        );
        let damper_weather_first = fx_with("Weather damper", |game| game.tags.reverse());
        assert_eq!(
            default_bond(&storm, &damper_weather_first, &tags()).as_deref(),
            Some("damping")
        );
    }

    #[test]
    fn a_relic_tag_makes_no_bond_no_tag_and_no_area() {
        // ADD L182
        let relic = fx_with("A Shrinking Storm", |game| {
            game.tags = vec!["the-tide".into(), "weather".into()];
        });
        let mortar = fx("Self-healing Mortar");
        assert_eq!(bond_options(&mortar, &relic, &tags()), ["weather"]);
        assert_eq!(
            check_bond(&mortar, &relic, Some("the-tide"), &tags()),
            Err(BraidRefusal::BadBond)
        );
        assert_eq!(
            braid_tags(&relic, Some("the-tide"), &tags()),
            ["weather"],
            "the second tag stands in for a relic primary"
        );
        assert_eq!(
            areas(&relic, Some("the-tide"), Some(Area::War), &tags()),
            (vec![Area::Science, Area::People, Area::Planet], None)
        );
    }

    #[test]
    fn a_stem_with_no_real_tag_has_no_areas() {
        // ADD L182: it cannot be a stem
        let relic_only = fx_with("A Shrinking Storm", |game| {
            game.tags = vec!["the-tide".into()];
        });
        assert_eq!(
            areas(&relic_only, Some("testing"), None, &tags()),
            (vec![], None)
        );
    }

    #[test]
    fn every_linked_pair_gets_three_areas_and_keeps_war() {
        // ADD L247
        let tags = tags();
        for (stem, graft, bond) in linked_readings() {
            let had_war = real_tags(&stem, &tags)[0].areas.contains(&Area::War);
            for covenant in ANY_COVENANT {
                let (areas, _swap) = areas(&stem, bond.as_deref(), covenant, &tags);
                let different: BTreeSet<Area> = areas.iter().copied().collect();
                let reading = format!("{} on {}, {bond:?}, {covenant:?}", stem.id, graft.id);
                assert_eq!((areas.len(), different.len()), (3, 3), "{reading}");
                assert!(!had_war || areas.contains(&Area::War), "{reading}");
            }
        }
    }

    #[test]
    fn the_tier_is_the_higher_parent_at_most_one_above_the_stem() {
        // ADD L245
        assert_eq!((tier(2, 2), tier(2, 4), tier(3, 2)), (2, 3, 3));
        assert_eq!(tier(u8::MAX, 2), u8::MAX);
    }

    #[test]
    fn the_venture_measure_is_the_stems_then_the_grafts() {
        // ADD L249, L468: the Mortar has no Venture, the Water's raises Share, the Storm's Guard
        let (mortar, water) = (fx("Self-healing Mortar"), fx("Water From Air"));
        let storm = fx("A Shrinking Storm");
        assert_eq!(venture_measure(0, &mortar, &water), Measure::Share);
        assert_eq!(venture_measure(0, &water, &storm), Measure::Share);
        assert_eq!(venture_measure(0, &storm, &water), Measure::Guard);
    }

    #[test]
    fn without_a_venture_the_key_decides_the_measure() {
        // ADD L249. H(k, "M") worked out from ADD L230 apart from this crate:
        // 0x9945FE1F19FAF26B, 0xF529F634636E8FD3 and 0x9444A2F017120C66, mod 3 = 0, 1 and 2.
        let (mortar, twist) = (fx("Self-healing Mortar"), fx("Twist Before Breaking"));
        let measures = [2, 0, 3].map(|key| venture_measure(key, &mortar, &twist));
        assert_eq!(measures, [Measure::Guard, Measure::Share, Measure::Ground]);
    }

    #[test]
    fn the_key_is_the_hash_of_add_l232() {
        // Worked out from ADD L230 and L232 apart from this crate.
        let (water, mortar) = (fx("Water From Air"), fx("Self-healing Mortar"));
        let key = key(&water_on_mortar(&water, &mortar));
        assert_eq!(key, 0x1090_EDD0_EEF6_7803);
        assert_eq!(braid_id(key), "braid:1090edd0eef67803");
        assert_eq!(braid_id(1), "braid:0000000000000001");
    }

    #[test]
    fn the_key_changes_with_every_input() {
        // ADD L232
        let (water, mortar) = (fx("Water From Air"), fx("Self-healing Mortar"));
        let newer = |card: &Card| Card {
            rev: 2,
            ..card.clone()
        };
        let (newer_water, newer_mortar) = (newer(&water), newer(&mortar));
        let base = water_on_mortar(&water, &mortar);
        let keys = BTreeSet::from([
            key(&base),
            key(&BraidInput {
                seed: 2,
                ..base.clone()
            }),
            key(&BraidInput {
                stem: &mortar,
                graft: &water,
                ..base.clone()
            }),
            key(&BraidInput {
                stem: &newer_water,
                ..base.clone()
            }),
            key(&BraidInput {
                graft: &newer_mortar,
                ..base.clone()
            }),
            key(&BraidInput {
                bond: None,
                ..base.clone()
            }),
            key(&BraidInput {
                covenant_area: None,
                ..base.clone()
            }),
        ]);
        assert_eq!(keys.len(), 7);
    }
}
