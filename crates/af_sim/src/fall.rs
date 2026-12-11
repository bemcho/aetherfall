//! The destruction queue and the rules that make a section fall (M2).

use crate::{
    AnchorId, IslandId, MilliHp, PillarId, Seat, SectionId, SectionRole, SquadId,
    data::GameData,
    event::{AnchorPart, LossCause, SimEvent},
    grid::Grid,
    map::{Anchor, Island, Lip, Section, SectionState, section_of},
    sim::MatchState,
    squad::{Place, Target, remove_squad},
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
            Destroyed::AnchorPart(anchor, part) => {
                events.push(SimEvent::AnchorOffline { anchor, part });
            }
            // The view reads the pillar's body; nothing is raised.
            Destroyed::Pillar(_) => {}
        }
    }
}

/// Whether a hit on `target` would change anything now. `false` for the kinds a later
/// milestone adds.
pub(crate) fn damageable(state: &MatchState, target: &Target) -> bool {
    match *target {
        Target::Pylon(id) => state
            .anchors
            .get(usize::from(id.0))
            .is_some_and(|anchor| anchor.pylon.alive() && anchor_exposed(state, anchor)),
        Target::Core(id) => state
            .anchors
            .get(usize::from(id.0))
            .is_some_and(|anchor| anchor.core.alive() && anchor_exposed(state, anchor)),
        Target::Pillar(id) => state.pillars.get(usize::from(id.0)).is_some_and(|pillar| {
            pillar.targetable
                && pillar.body.alive()
                && open_to_fire(state, pillar.island, pillar.section)
        }),
        _ => false,
    }
}

/// The part's section is attached and its island is not sealed (Req 21).
fn open_to_fire(state: &MatchState, island: IslandId, section: SectionId) -> bool {
    state.sections[usize::from(section.0)].attached()
        && !state.islands[usize::from(island.0)].sealed
}

/// A Keel part is also protected until the Keel is open (Req 45).
fn anchor_exposed(state: &MatchState, anchor: &Anchor) -> bool {
    let island = &state.islands[usize::from(anchor.island.0)];
    let on_keel = state.sections[usize::from(anchor.section.0)].role == SectionRole::Keel;
    open_to_fire(state, anchor.island, anchor.section)
        && (!on_keel || keel_open(island, &state.sections, &state.anchors))
}

/// A flagship's Keel opens when its Outer section has gone or every Gravity Core on it is at
/// 0 HP. A Pylon kill alone does not open it (L3938). Any other island is always open.
pub fn keel_open(island: &Island, sections: &[Section], anchors: &[Anchor]) -> bool {
    let outer = island
        .sections
        .iter()
        .map(|id| &sections[usize::from(id.0)])
        .find(|section| section.role == SectionRole::Outer);
    outer.is_none_or(|outer| {
        !outer.attached()
            || anchors
                .iter()
                .filter(|anchor| anchor.section == outer.id)
                .all(|anchor| !anchor.core.alive())
    })
}

/// The one damage path of every hit, scripted or weapon. `false`: the hit was discarded and
/// nothing changed. M3, M4 and M5 add the arms for squads, buildings and bridge heads.
pub(crate) fn hit_target(
    state: &mut MatchState,
    data: &GameData,
    _events: &mut Vec<SimEvent>,
    target: Target,
    damage: MilliHp,
    by: Seat,
) -> bool {
    if !damageable(state, &target) {
        return false;
    }
    let body = match target {
        Target::Pylon(id) => &mut state.anchors[usize::from(id.0)].pylon,
        Target::Core(id) => &mut state.anchors[usize::from(id.0)].core,
        Target::Pillar(id) => &mut state.pillars[usize::from(id.0)].body,
        _ => return false,
    };
    body.hit(damage, by, &data.balance.caps);
    true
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
