//! The tables the Braid rule reads: the ring of fields, the link lines and the menu of uses.

use crate::use_row::{Area, Duration, Effect, Field, Measure};
use serde::Deserialize;
use std::collections::BTreeMap;

/// The measure a menu row changes: a fixed one, or one the parents decide.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize)]
pub enum Slot {
    Is(Measure),
    /// The measure a Venture raises (ADD L249).
    M,
    /// The measure a Drill lowers (ADD L248).
    WarCost,
}

/// One legal use of a Braid (ADD 4.5). A `Research` discount with no fields is the slot F, which
/// takes the Braid's field.
#[derive(Clone, PartialEq, Eq, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MenuRow {
    pub id: String,
    pub area: Area,
    pub tier: u8,
    pub effects: Vec<Effect>,
    pub measures: Vec<(Slot, i32, Duration)>,
    pub sounding: bool,
    pub plain: String,
}

/// What the bench says of each link, with its slots in braces (ADD L191 to L194).
#[derive(Clone, PartialEq, Eq, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinkLines {
    pub shared: String,
    pub crossref: String,
    pub same: String,
    pub neighbours: String,
}

#[derive(Clone, PartialEq, Eq, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BraidTables {
    pub ring: [Field; 6],
    pub field_names: BTreeMap<Field, String>,
    pub link_lines: LinkLines,
    pub menu: Vec<MenuRow>,
    /// The Aether a Drill gleans each day, by tier.
    pub drill_glean: Vec<(u8, i32)>,
}

impl BraidTables {
    /// Reads the tables. Refuses a field it does not know, a field of science without a name and
    /// a menu without the Drill, so the rules can rely on all of them.
    pub fn parse(text: &str) -> Result<Self, String> {
        let tables: Self = ron::from_str(text).map_err(|error| error.to_string())?;
        tables.check_complete()?;
        Ok(tables)
    }

    fn check_complete(&self) -> Result<(), String> {
        use Field::*;
        for field in [ENG, MAT, PHY, COM, BIO, PLA] {
            if !self.ring.contains(&field) {
                return Err(format!("ring: {field:?} is missing"));
            }
            if !self.field_names.contains_key(&field) {
                return Err(format!("field_names: {field:?} is missing"));
            }
        }
        if self.drill_row().is_none() {
            return Err("menu: the Drill is missing".into());
        }
        Ok(())
    }

    pub(super) fn field_name(&self, field: Field) -> &str {
        &self.field_names[&field]
    }

    /// The one War row of the menu (ADD L248).
    pub(super) fn drill(&self) -> &MenuRow {
        self.drill_row()
            .expect("parse refuses a menu without the Drill")
    }

    fn drill_row(&self) -> Option<&MenuRow> {
        self.menu.iter().find(|row| row.area == Area::War)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::braid::fixtures::tables;

    const TABLES: &str = include_str!("../../tests/fixtures/braid_tables.ron");

    fn refusal_of(from: &str, to: &str) -> String {
        assert!(TABLES.contains(from), "the fixture lacks {from}");
        BraidTables::parse(&TABLES.replacen(from, to, 1)).unwrap_err()
    }

    #[test]
    fn the_menu_is_the_cut_1_subset_of_the_44_and_the_drill() {
        // ADD L285 to L288, tier 2
        let menu = tables().menu;
        let ids: Vec<&str> = menu.iter().map(|row| row.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "SCI-2c", "SCI-2d", "SCI-2e", "PLN-2a", "PLN-2b", "PEO-2a", "PEO-2b", "PEO-2c",
                "PEO-2d", "PEO-2e", "HOR-2a", "HOR-2b", "HOR-2c", "HOR-2d", "HOR-2e", "DRILL"
            ]
        );
    }

    #[test]
    fn hor_2e_is_two_effects_sounding_and_hearth_minus_1_for_60_days() {
        // V3 L4137
        let menu = tables().menu;
        let row = menu.iter().find(|row| row.id == "HOR-2e").unwrap();
        assert_eq!(row.effects.len(), 2);
        assert_eq!(
            row.measures,
            [(Slot::Is(Measure::Hearth), -1, Duration::Days(60))]
        );
        assert!(row.sounding);
    }

    #[test]
    fn the_ring_puts_engineering_and_planetary_science_side_by_side() {
        // ADD L187: the ring closes, so its first and last fields are neighbours
        use Field::*;
        assert_eq!(tables().ring, [ENG, MAT, PHY, COM, BIO, PLA]);
    }

    #[test]
    fn an_unknown_field_is_refused_at_every_level() {
        for (from, to) in [
            ("ring:", "colour: 3, ring:"),
            ("shared:", "colour: 3, shared:"),
            ("id: \"SCI-2c\",", "id: \"SCI-2c\", colour: 3,"),
        ] {
            assert!(refusal_of(from, to).contains("colour"), "{to}");
        }
    }

    #[test]
    fn tables_the_rules_could_not_use_are_refused() {
        let no_drill = refusal_of("area: War", "area: Common");
        assert_eq!(no_drill, "menu: the Drill is missing");
        let no_name = refusal_of("BIO: \"Biology\",", "");
        assert_eq!(no_name, "field_names: BIO is missing");
        let twice_on_the_ring = refusal_of("BIO, PLA)", "BIO, BIO)");
        assert_eq!(twice_on_the_ring, "ring: PLA is missing");
    }
}
