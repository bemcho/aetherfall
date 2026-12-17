//! The Braid rule (ADD 4.4): two findings, the stem and the graft, make one invented card.
//!
//! "ADD" is the volume 3 addendum on combining findings and "V3" is volume 3, both by line.

pub mod link;
pub mod tables;

use crate::card::Card;
use crate::tags::{TagRow, tag};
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rule_version_is_1() {
        assert_eq!(BRAID_RULE, 1);
    }
}
