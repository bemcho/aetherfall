//! What the generator is asked to cast: the card, its kind, tags, areas and Braid parents.
//!
//! Integer only. The sheet fixture writes these in RON, so every type reads from it.

use af_cards::use_row::{Area, Field};
use serde::Deserialize;

/// The kind a card's Tally shows on its rim, word and glyph (ADD 5.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
pub enum TallyKind {
    Real,
    Relic,
    Story,
    Braid,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TallySpec {
    pub card_id: String,
    pub kind: TallyKind,
    pub field: Field,
    /// 1 to 5.
    pub tier: u8,
    /// The tag's position in V3 frame 3's field row: 1 to 5 real, 6 the relic tag (ADD L668).
    pub primary_k: u8,
    pub second_k: Option<u8>,
    /// `None` for Primers and Founding cards, whose seats stay flat (ADD L692).
    pub areas: Option<[Area; 3]>,
    pub braid: Option<BraidSpec>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BraidSpec {
    pub stem: Box<Parent>,
    pub graft: Box<Parent>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Parent {
    pub spec: TallySpec,
    /// `false` gives the parent's species with a neutral individual layer (ADD L685).
    pub held: bool,
    pub day_known: u16,
}

impl TallySpec {
    /// 0 for a card; for a Braid, 1 more than the larger of its parents' generations.
    pub fn generation(&self) -> u8 {
        match &self.braid {
            None => 0,
            Some(braid) => {
                1 + braid
                    .stem
                    .spec
                    .generation()
                    .max(braid.graft.spec.generation())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(card_id: &str) -> TallySpec {
        TallySpec {
            card_id: card_id.to_string(),
            kind: TallyKind::Real,
            field: Field::ENG,
            tier: 2,
            primary_k: 3,
            second_k: None,
            areas: Some([Area::War, Area::Science, Area::Planet]),
            braid: None,
        }
    }

    fn parent(spec: TallySpec) -> Box<Parent> {
        Box::new(Parent {
            spec,
            held: true,
            day_known: 0,
        })
    }

    fn braid_of(stem: TallySpec, graft: TallySpec) -> TallySpec {
        TallySpec {
            kind: TallyKind::Braid,
            braid: Some(BraidSpec {
                stem: parent(stem),
                graft: parent(graft),
            }),
            ..card("braid")
        }
    }

    #[test]
    fn a_card_is_generation_0_and_a_braid_is_one_more_than_its_larger_parent() {
        let first = braid_of(card("a"), card("b"));
        assert_eq!(card("a").generation(), 0);
        assert_eq!(first.generation(), 1);
        assert_eq!(braid_of(card("c"), first.clone()).generation(), 2);
        assert_eq!(braid_of(first, card("c")).generation(), 2);
    }

    #[test]
    fn a_spec_reads_from_ron() {
        let text = "(card_id: \"ENG-07\", kind: Real, field: ENG, tier: 2, primary_k: 3, \
                    second_k: Some(4), areas: Some((War, Science, Planet)), braid: None)";
        let spec: TallySpec = ron::from_str(text).unwrap();
        assert_eq!(spec.second_k, Some(4));
        assert_eq!(spec.areas, Some([Area::War, Area::Science, Area::Planet]));
        assert_eq!(spec.generation(), 0);
    }
}
