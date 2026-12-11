//! The destruction queue and the rules that make a section fall (M2).

use crate::{
    AnchorId, IslandId, PillarId, SectionId, SquadId,
    event::{AnchorPart, LossCause},
    grid::Grid,
    map::{Island, Lip, section_of},
    squad::Place,
};

/// The island a squad stands on. A squad on a span belongs to none: M5 reads its island from
/// the span's flood rule.
pub(crate) fn place_island(place: &Place) -> Option<IslandId> {
    match place {
        Place::Ground { island, .. } | Place::Transfer { island, .. } => Some(*island),
        Place::Span { .. } => None,
    }
}

/// The section a squad stands on. `grid` is the grid of the squad's island and layer. A squad
/// in transfer belongs to the section of its Lip point (Req 96).
pub(crate) fn place_section(
    place: &Place,
    islands: &[Island],
    lips: &[Lip],
    grid: &Grid,
) -> Option<SectionId> {
    match place {
        Place::Ground { island, pos, .. } => {
            let cell = grid.cell_at(*pos)?;
            Some(section_of(&islands[usize::from(island.0)], cell))
        }
        Place::Transfer { lip, .. } => Some(lips[usize::from(lip.0)].section),
        Place::Span { .. } => None,
    }
}

/// A part or squad to remove in phase 1 of the next tick.
///
/// The derived order (section, then the variant order of `Destroyed`) is the tie-break
/// table of architecture 3.1.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub(crate) struct Destruction {
    pub section: SectionId,
    pub what: Destroyed,
}

// M4 inserts Building(BuildingId, RemovalCause) after Squad; M5 inserts
// Bridge(BridgeId, RemovalCause) after it.
#[expect(
    dead_code,
    reason = "the variants are queued by the destruction rules of Tasks 7b to 9b; remove this then"
)]
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub(crate) enum Destroyed {
    Squad(SquadId, LossCause),
    AnchorPart(AnchorId, AnchorPart),
    Pillar(PillarId),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{IslandId, Layer, LipId, Place, testkit::sim, trace::Scenario};

    #[test] // Req 96; Review Focus 3
    fn a_squad_in_transfer_belongs_to_its_lip_points_island_and_section() {
        let s = sim(Scenario::default());
        let place = Place::Transfer {
            island: IslandId(6),
            lip: LipId(34),
            to: Layer::Underside,
            ticks_left: 100,
        };
        assert_eq!(place_island(&place), Some(IslandId(6)));
        assert_eq!(
            place_section(
                &place,
                s.islands(),
                s.lips(),
                s.grid(IslandId(6), Layer::Deck)
            ),
            Some(SectionId(13))
        );
    }
}
