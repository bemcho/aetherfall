//! The destruction queue and the rules that make a section fall (M2).

use std::collections::BTreeMap;

use crate::{
    AnchorId, IslandId, MilliHp, PillarId, Seat, SectionId, SectionRole, SquadId,
    body::Body,
    data::GameData,
    event::{AnchorPart, LossCause, SimEvent},
    grid::Grid,
    map::{Anchor, Island, Lip, Pillar, Section, SectionState, section_of},
    seconds,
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
    data: &GameData,
    events: &mut Vec<SimEvent>,
) {
    let mut queue = std::mem::take(&mut state.destruction);
    queue.sort();
    queue.dedup();
    for Destruction { what, .. } in &queue {
        match *what {
            Destroyed::Squad(id, cause) => remove_squad(state, events, id, cause),
            Destroyed::AnchorPart(anchor, part) => {
                events.push(SimEvent::AnchorOffline { anchor, part });
            }
            // The view reads the pillar's body; nothing is raised.
            Destroyed::Pillar(_) => {}
        }
    }
    start_countdowns(state, data, events, &queue);
}

/// Both pillars of the section are at 0 HP, or it has a Gravity Core and every one on it is at
/// 0 HP (Req 44, Req 45). Pylons are not looked at.
pub fn triggered(section: &Section, anchors: &[Anchor], pillars: &[Pillar]) -> bool {
    let pillars = pillars.iter().filter(|p| p.section == section.id);
    let cores = anchors.iter().filter(|a| a.section == section.id);
    all_down(pillars.map(|p| &p.body)) || all_down(cores.map(|a| &a.core))
}

/// At least one body, and every one at 0 HP.
fn all_down<'a>(mut bodies: impl Iterator<Item = &'a Body>) -> bool {
    bodies.next().is_some_and(|first| !first.alive()) && bodies.all(|body| !body.alive())
}

/// The trigger pass, at the end of phase 1: each section that lost a Core or a pillar this
/// tick, lowest `SectionId` first, starts its countdown if it is `Stable`, not refused, not a
/// Keel and `triggered` (Req 47). `by` is the last hit on the entry that sorts last.
fn start_countdowns(
    state: &mut MatchState,
    data: &GameData,
    events: &mut Vec<SimEvent>,
    queue: &[Destruction],
) {
    let mut candidates: BTreeMap<SectionId, Option<Seat>> = BTreeMap::new();
    for entry in queue {
        let by = match entry.what {
            Destroyed::AnchorPart(id, AnchorPart::Core) => {
                state.anchors[usize::from(id.0)].core.last_hit_by
            }
            Destroyed::Pillar(id) => state.pillars[usize::from(id.0)].body.last_hit_by,
            _ => continue,
        };
        candidates.insert(entry.section, by);
    }
    let ticks_left = u16::try_from(seconds(data.balance.fall.countdown_s))
        .expect("the countdown fits a section state");
    for (id, by) in candidates {
        let section = &state.sections[usize::from(id.0)];
        let judged = section.state == SectionState::Stable
            && !section.fall_refused
            && section.role != SectionRole::Keel
            && triggered(section, &state.anchors, &state.pillars);
        if judged {
            state.sections[usize::from(id.0)].state = SectionState::Countdown { ticks_left };
            events.push(SimEvent::CountdownStarted { section: id, by });
        }
    }
}

/// Phase 13: each countdown loses one tick per tick, from the tick it started.
pub(crate) fn phase_falls(state: &mut MatchState, _data: &GameData, _events: &mut Vec<SimEvent>) {
    for section in &mut state.sections {
        if let SectionState::Countdown { ticks_left } = &mut section.state {
            *ticks_left = ticks_left.saturating_sub(1);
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
    use crate::{
        IslandId, Layer, LipId, Place,
        body::Body,
        testkit::{hits, kill, run_to, sim, step_on},
        trace::Scenario,
    };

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

    #[test] // Req 44
    fn a_section_is_triggered_by_both_pillars_or_by_every_core_on_it() {
        let s = sim(Scenario::default());
        let (mut anchors, mut pillars) = (s.anchors().to_vec(), s.pillars().to_vec());
        let dead = |b: &mut Body| b.hp = 0;
        assert!(!triggered(&s.sections()[2], &anchors, &pillars));
        dead(&mut pillars[4].body);
        assert!(!triggered(&s.sections()[2], &anchors, &pillars)); // one pillar never starts a fall
        dead(&mut pillars[5].body);
        assert!(triggered(&s.sections()[2], &anchors, &pillars));
        dead(&mut anchors[2].core);
        assert!(!triggered(&s.sections()[1], &anchors, &pillars)); // a flagship Outer section needs both Cores
        dead(&mut anchors[3].core);
        assert!(triggered(&s.sections()[1], &anchors, &pillars));
        dead(&mut anchors[5].pylon);
        assert!(!triggered(&s.sections()[3], &anchors, &pillars)); // a Pylon kill never starts a fall
        assert!(!triggered(&s.sections()[5], &anchors, &pillars)); // Vigil south has no Core: pillars only
    }

    #[test] // Req 47, L3938: 15 s
    fn the_last_core_of_a_section_starts_a_15_second_countdown_on_the_next_tick() {
        let mut s = sim(hits(&[kill(
            Target::Core(AnchorId(15)),
            1600,
            100,
            Seat::West,
        )]));
        assert_eq!(
            step_on(&mut s, 900),
            [
                SimEvent::AnchorOffline {
                    anchor: AnchorId(15),
                    part: AnchorPart::Core
                },
                SimEvent::CountdownStarted {
                    section: SectionId(13),
                    by: Some(Seat::West)
                }
            ]
        );
        assert_eq!(
            s.sections()[13].state,
            SectionState::Countdown { ticks_left: 299 }
        );
        run_to(&mut s, 1_199);
        assert_eq!(
            s.sections()[13].state,
            SectionState::Countdown { ticks_left: 1 }
        ); // 0 is reached on tick 1,199 = 900 + 299
    }

    #[test] // Req 45
    fn a_flagship_outer_section_counts_down_when_its_two_cores_are_destroyed_and_the_keel_never_does()
     {
        let mut s = sim(hits(&[
            kill(Target::Core(AnchorId(12)), 1600, 100, Seat::West),
            kill(Target::Core(AnchorId(13)), 1600, 300, Seat::West),
            kill(Target::Core(AnchorId(10)), 2400, 1_200, Seat::West),
            kill(Target::Core(AnchorId(11)), 2400, 1_200, Seat::West),
        ]));
        let started = |events: &[SimEvent]| {
            events
                .iter()
                .any(|e| matches!(e, SimEvent::CountdownStarted { .. }))
        };
        assert!(!started(&step_on(&mut s, 900))); // one Core is not enough
        assert!(
            step_on(&mut s, 1_100).contains(&SimEvent::CountdownStarted {
                section: SectionId(11),
                by: Some(Seat::West)
            })
        );
        let events = step_on(&mut s, 2_400); // both Keel Cores at 0
        assert!(!events.iter().any(|e| matches!(
            e,
            SimEvent::CountdownStarted { .. } | SimEvent::FallRefused { .. }
        )));
        assert_eq!(s.sections()[10].state, SectionState::Stable);
    }

    #[test] // Req 47; Review Focus 5
    fn a_started_countdown_runs_on_through_a_seal_and_further_kills() {
        // The Sink's south Core dies on 2,099, so its countdown starts on 2,100 and the seal starts on 2,150
        let mut s = sim(hits(&[
            kill(Target::Core(AnchorId(15)), 1600, 1_300, Seat::West),
            kill(Target::Pillar(PillarId(26)), 1600, 1_000, Seat::West),
        ]));
        assert!(
            step_on(&mut s, 2_100).contains(&SimEvent::CountdownStarted {
                section: SectionId(13),
                by: Some(Seat::West)
            })
        );
        run_to(&mut s, 2_300);
        assert!(s.islands()[6].sealed);
        assert_eq!(
            s.sections()[13].state,
            SectionState::Countdown { ticks_left: 100 }
        );
    }
}
