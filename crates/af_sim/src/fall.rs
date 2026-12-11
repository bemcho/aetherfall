//! The destruction queue and the rules that make a section fall (M2).

use crate::{
    AnchorId, IslandId, PillarId, SectionId, SquadId,
    data::GameData,
    event::SimEvent,
    event::{AnchorPart, LossCause},
    grid::Grid,
    map::{Island, Lip, SectionState, section_of},
    sim::MatchState,
    squad::{Place, remove_squad},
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

/// Sets a section `Gone`: its cells leave both grids for good. Raises `SectionGone`.
pub(crate) fn remove_section(
    state: &mut MatchState,
    events: &mut Vec<SimEvent>,
    section: SectionId,
) {
    let section = &mut state.sections[usize::from(section.0)];
    section.state = SectionState::Gone;
    for grid in &mut state.grids[usize::from(section.island.0)] {
        grid.set_removed(section.cells);
    }
    events.push(SimEvent::SectionGone {
        section: section.id,
    });
}

/// Phase 1: applies what the last tick queued, in the tie-break order of architecture 3.1.
pub(crate) fn phase_destruction(
    state: &mut MatchState,
    _data: &GameData,
    events: &mut Vec<SimEvent>,
) {
    let mut queue = std::mem::take(&mut state.destruction);
    queue.sort();
    queue.dedup();
    for Destruction { what, .. } in queue {
        match what {
            Destroyed::Squad(id, cause) => remove_squad(state, events, id, cause),
            // Nothing queues these yet.
            Destroyed::AnchorPart(..) | Destroyed::Pillar(_) => {}
        }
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
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the variants are queued by the destruction rules of Tasks 8 and 9b; remove this then"
    )
)]
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub(crate) enum Destroyed {
    Squad(SquadId, LossCause),
    AnchorPart(AnchorId, AnchorPart),
    Pillar(PillarId),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{IslandId, Layer, LipId, Place, testkit::sim, trace::Scenario};

    #[test] // Req 15, architecture 3.1
    fn the_destruction_queue_sorts_by_section_then_kind_then_id() {
        let mut q = [
            Destruction {
                section: SectionId(3),
                what: Destroyed::Pillar(PillarId(6)),
            },
            Destruction {
                section: SectionId(3),
                what: Destroyed::AnchorPart(AnchorId(5), AnchorPart::Core),
            },
            Destruction {
                section: SectionId(2),
                what: Destroyed::Pillar(PillarId(4)),
            },
            Destruction {
                section: SectionId(3),
                what: Destroyed::Squad(SquadId(9), LossCause::Fall),
            },
            Destruction {
                section: SectionId(3),
                what: Destroyed::Squad(SquadId(2), LossCause::Fall),
            },
        ];
        q.sort();
        let kinds: Vec<_> = q.iter().map(|d| (d.section.0, d.what)).collect();
        assert_eq!(
            kinds,
            [
                (2, Destroyed::Pillar(PillarId(4))),
                (3, Destroyed::Squad(SquadId(2), LossCause::Fall)),
                (3, Destroyed::Squad(SquadId(9), LossCause::Fall)),
                (3, Destroyed::AnchorPart(AnchorId(5), AnchorPart::Core)),
                (3, Destroyed::Pillar(PillarId(6)))
            ]
        );
    }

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
