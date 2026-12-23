//! The destruction queue and the rules that make a section fall (M2).

use std::collections::BTreeMap;

use crate::{
    AnchorId, IslandId, Layer, Len, MilliHp, PillarId, Seat, SectionId, SectionRole, SocketId,
    Speed, SquadId, aether,
    body::Body,
    data::{FallRules, GameData, PILLARS_PER_SECTION},
    event::{AnchorPart, LossCause, SimEvent},
    grid::Grid,
    map::{Anchor, Island, Lip, Pillar, Section, SectionState, Socket, SocketPair, section_of},
    mul_pm, seconds,
    sim::MatchState,
    squad::{Place, Target, remove_squad},
    tide,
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
    state.sections[usize::from(section.0)].state = SectionState::Gone;
    remove_cells(state, section);
    events.push(SimEvent::SectionGone { section });
}

/// The section's cells leave both grids of its island. Removing them again changes nothing.
fn remove_cells(state: &mut MatchState, section: SectionId) {
    let section = &state.sections[usize::from(section.0)];
    for grid in &mut state.grids[usize::from(section.island.0)] {
        grid.set_removed(section.cells);
    }
}

/// Phase 1: applies what the last tick queued, in the tie-break order of architecture 3.1.
pub(crate) fn phase_destruction(
    state: &mut MatchState,
    data: &GameData,
    events: &mut Vec<SimEvent>,
) {
    let queue = settle_losses(state, events);
    start_countdowns(state, data, events, &queue);
}

/// Whether the squad waits in the queue to be removed as lost.
pub(crate) fn queued_as_lost(queue: &[Destruction], squad: SquadId) -> bool {
    queue
        .iter()
        .any(|entry| matches!(entry.what, Destroyed::Squad(id, _) if id == squad))
}

/// Removes what is queued and raises its losses, and returns it in the order applied. Starts
/// no countdown: a match that has just ended needs only this.
pub(crate) fn settle_losses(
    state: &mut MatchState,
    events: &mut Vec<SimEvent>,
) -> Vec<Destruction> {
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
    queue
}

/// Both pillars of the section are at 0 HP, or it has a Gravity Core and every one on it is at
/// 0 HP (Req 44, Req 45). Pylons are not looked at.
pub fn triggered(section: &Section, anchors: &[Anchor], pillars: &[Pillar]) -> bool {
    let pillars = pillars.iter().filter(|p| p.section == section.id);
    let cores = anchors.iter().filter(|a| a.section == section.id);
    all_down(pillars.map(|p| &p.body), PILLARS_PER_SECTION) || all_down(cores.map(|a| &a.core), 1)
}

/// At least `needed` bodies, and every one at 0 HP.
fn all_down<'a>(bodies: impl Iterator<Item = &'a Body>, needed: usize) -> bool {
    let (count, any_alive) = bodies.fold((0, false), |(count, any_alive), body| {
        (count + 1, any_alive || body.alive())
    });
    count >= needed && !any_alive
}

/// The trigger pass, at the end of phase 1: each section that lost a Core or a pillar this
/// tick, lowest `SectionId` first, starts its countdown if it is `Stable`, not refused, not a
/// Keel and `triggered` (Req 47). `by` is the last hit on the section's body entry (Pylon,
/// Core or pillar) that sorts last this tick, whichever kind it is.
fn start_countdowns(
    state: &mut MatchState,
    data: &GameData,
    events: &mut Vec<SimEvent>,
    queue: &[Destruction],
) {
    // Per section: did a Core or pillar die, and who hit the last body entry.
    let mut seen: BTreeMap<SectionId, (bool, Option<Seat>)> = BTreeMap::new();
    for entry in queue {
        let (is_trigger, by) = match entry.what {
            Destroyed::AnchorPart(id, AnchorPart::Core) => {
                (true, state.anchors[usize::from(id.0)].core.last_hit_by)
            }
            Destroyed::AnchorPart(id, AnchorPart::Pylon) => {
                (false, state.anchors[usize::from(id.0)].pylon.last_hit_by)
            }
            Destroyed::Pillar(id) => (true, state.pillars[usize::from(id.0)].body.last_hit_by),
            Destroyed::Squad(..) => continue,
        };
        let section = seen.entry(entry.section).or_default();
        *section = (section.0 || is_trigger, by);
    }
    let candidates = seen
        .into_iter()
        .filter(|(_, (is_trigger, _))| *is_trigger)
        .map(|(id, (_, by))| (id, by));
    let ticks_left = u16::try_from(seconds(data.balance.fall.countdown_s))
        .expect("the countdown fits a section state");
    for (id, by) in candidates {
        let section = &state.sections[usize::from(id.0)];
        let to_judge = section.state == SectionState::Stable
            && !section.fall_refused
            && section.role != SectionRole::Keel
            && triggered(section, &state.anchors, &state.pillars);
        if !to_judge {
            continue;
        }
        // A countdown started above counts as fallen for the sections judged after it.
        let allowed = guard_allows(id, &state.sections, &state.sockets, &state.pairs);
        let section = &mut state.sections[usize::from(id.0)];
        if allowed {
            section.state = SectionState::Countdown { ticks_left };
            section.countdown_by = payee(&state.anchors, section.island, by);
            events.push(SimEvent::CountdownStarted { section: id, by });
        } else {
            section.fall_refused = true;
            events.push(SimEvent::FallRefused { section: id });
        }
    }
}

/// The starter is paid for the fall only if the other seat held an anchor on that island, online
/// or not, when the countdown started (Req 49).
fn payee(anchors: &[Anchor], island: IslandId, starter: Option<Seat>) -> Option<Seat> {
    starter.filter(|seat| {
        anchors
            .iter()
            .any(|a| a.island == island && a.holder == Some(seat.other()))
    })
}

/// The route guard (Req 46, Req 117; L3938, L4004). The fallen set is `section` and every
/// section that is not `Stable`. It refuses a fall that would take both halves of an island,
/// or that would leave two islands a bridge could join with no placement whose two sockets
/// are both on standing sections.
pub fn guard_allows(
    section: SectionId,
    sections: &[Section],
    sockets: &[Socket],
    pairs: &[SocketPair],
) -> bool {
    let this = &sections[usize::from(section.0)];
    let fallen = |s: &Section| s.id == section || s.state != SectionState::Stable;
    let other_half_fallen = sections
        .iter()
        .any(|other| other.island == this.island && other.id != this.id && fallen(other));
    if other_half_fallen {
        return false;
    }
    let standing =
        |id: SocketId| !fallen(&sections[usize::from(sockets[usize::from(id.0)].section.0)]);
    let mut joined: BTreeMap<(IslandId, IslandId), bool> = BTreeMap::new();
    for pair in pairs {
        let islands = (
            sockets[usize::from(pair.a.0)].island,
            sockets[usize::from(pair.b.0)].island,
        );
        *joined.entry(islands).or_default() |= standing(pair.a) && standing(pair.b);
    }
    joined.values().all(|&still_joined| still_joined)
}

/// One tick of a falling section: gravity adds to the speed up to the terminal speed, then the
/// section drops by the speed (L2483).
pub fn fall_step(alt: Len, speed: Speed, fall: &FallRules) -> (Len, Speed) {
    let faster = i64::from(speed) + i64::from(fall.gravity_per_tick);
    let speed = Speed::try_from(faster.min(i64::from(fall.terminal_per_tick)))
        .expect("the terminal speed is a Speed");
    (alt - Len::from(speed), speed)
}

/// Phase 13, sections in ID order. A countdown loses one tick per tick, from the tick it
/// started, and at 0 the section detaches. A falling section steps, and once it is at or below
/// the tide it is gone.
pub(crate) fn phase_falls(state: &mut MatchState, data: &GameData, events: &mut Vec<SimEvent>) {
    let surface = tide::surface(&data.balance.tide, state.tick);
    for index in 0..state.sections.len() {
        let id = state.sections[index].id;
        match state.sections[index].state {
            SectionState::Countdown { ticks_left } if ticks_left > 1 => {
                state.sections[index].state = SectionState::Countdown {
                    ticks_left: ticks_left - 1,
                };
            }
            SectionState::Countdown { .. } => {
                detach_section(state, events, id);
                queue_squads_on(state, id);
                pay_destroyer(state, events, id, &data.balance.fall);
            }
            SectionState::Falling { alt, speed } => {
                let (alt, speed) = fall_step(alt, speed, &data.balance.fall);
                state.sections[index].state = SectionState::Falling { alt, speed };
                if alt <= surface {
                    remove_section(state, events, id);
                }
            }
            SectionState::Stable | SectionState::Gone => {}
        }
    }
}

/// What the destroyer of a section on `island` is paid, in whole Aether (Req 49, E4, E5): a
/// share of the lift of one section, which is half the island's anchors, capped.
pub fn fall_payment(island: &Island, anchors: &[Anchor], fall: &FallRules) -> i32 {
    let on_island = anchors.iter().filter(|anchor| anchor.island == island.id);
    let share = i64::from(fall.share_lp_per_anchor) * on_island.count() as i64 / 2;
    let payment = mul_pm(share, fall.pay_share_pm).min(i64::from(fall.pay_cap));
    i32::try_from(payment).expect("a payment is capped")
}

/// The section leaves the map: it starts to fall from its deck's altitude and its cells are
/// removed from both grids. Raises `SectionDetached`.
fn detach_section(state: &mut MatchState, events: &mut Vec<SimEvent>, id: SectionId) {
    let section = &mut state.sections[usize::from(id.0)];
    let deck_alt = state.islands[usize::from(section.island.0)].deck_alt;
    section.state = SectionState::Falling {
        alt: deck_alt,
        speed: 0,
    };
    remove_cells(state, id);
    events.push(SimEvent::SectionDetached { section: id });
}

/// The section a squad stands on, read from the grids of the match.
pub(crate) fn squad_section(
    grids: &[[Grid; 2]],
    islands: &[Island],
    lips: &[Lip],
    place: &Place,
) -> Option<SectionId> {
    let layer = match place {
        Place::Ground { layer, .. } => *layer,
        _ => Layer::Deck,
    };
    let grid = &grids[usize::from(place_island(place)?.0)][layer as usize];
    place_section(place, islands, lips, grid)
}

/// Every squad on the section is lost with it (Req 48): queued now, removed in phase 1 of the
/// next tick.
fn queue_squads_on(state: &mut MatchState, section: SectionId) {
    let MatchState {
        squads,
        grids,
        islands,
        lips,
        destruction,
        ..
    } = state;
    for squad in squads.values() {
        if squad_section(grids, islands, lips, &squad.place) == Some(section) {
            destruction.push(Destruction {
                section,
                what: Destroyed::Squad(squad.id, LossCause::Fall),
            });
        }
    }
}

/// The seat that started the countdown is paid on the detach tick (Req 49).
fn pay_destroyer(
    state: &mut MatchState,
    events: &mut Vec<SimEvent>,
    section: SectionId,
    fall: &FallRules,
) {
    let section = &state.sections[usize::from(section.0)];
    let Some(seat) = section.countdown_by else {
        return;
    };
    let island = &state.islands[usize::from(section.island.0)];
    let payment = fall_payment(island, &state.anchors, fall);
    state.players[seat.index()].aether += aether(payment.into());
    events.push(SimEvent::FallPaid {
        seat,
        aether: payment,
    });
}

/// Whether a hit on `target` would change anything on the current tick. `false` for the kinds
/// a later milestone adds.
pub(crate) fn damageable(state: &MatchState, data: &GameData, target: &Target) -> bool {
    match *target {
        Target::Squad(id) => state.squads.get(&id).is_some_and(|squad| squad.hp > 0),
        Target::Pylon(id) => state
            .anchors
            .get(usize::from(id.0))
            .is_some_and(|anchor| anchor.pylon.alive() && anchor_exposed(state, data, anchor)),
        Target::Core(id) => state
            .anchors
            .get(usize::from(id.0))
            .is_some_and(|anchor| anchor.core.alive() && anchor_exposed(state, data, anchor)),
        Target::Pillar(id) => state.pillars.get(usize::from(id.0)).is_some_and(|pillar| {
            pillar.targetable
                && pillar.body.alive()
                && open_to_fire(state, data, pillar.island, pillar.section)
        }),
        _ => false,
    }
}

/// The part's section is attached and its island is not sealed (Req 21). Phase 3 runs before the
/// tide phase updates `Island::sealed`, so the seal is read from the tide at this tick.
fn open_to_fire(state: &MatchState, data: &GameData, island: IslandId, section: SectionId) -> bool {
    let deck_alt = state.islands[usize::from(island.0)].deck_alt;
    state.sections[usize::from(section.0)].attached()
        && !tide::sealed(&data.balance.tide, deck_alt, state.tick)
}

/// A Keel part is also protected until the Keel is open (Req 45).
fn anchor_exposed(state: &MatchState, data: &GameData, anchor: &Anchor) -> bool {
    let island = &state.islands[usize::from(anchor.island.0)];
    let on_keel = state.sections[usize::from(anchor.section.0)].role == SectionRole::Keel;
    open_to_fire(state, data, anchor.island, anchor.section)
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
/// nothing changed. M4 and M5 add the arms for buildings and bridge heads.
pub(crate) fn hit_target(
    state: &mut MatchState,
    data: &GameData,
    _events: &mut Vec<SimEvent>,
    target: Target,
    damage: MilliHp,
    by: Seat,
) -> bool {
    if !damageable(state, data, &target) {
        return false;
    }
    let body = match target {
        Target::Squad(id) => {
            let squad = state.squads.get_mut(&id).expect("damageable squad");
            squad.hp = (squad.hp - damage.max(0)).max(0);
            return true;
        }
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
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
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
        Action, Cell, Command, Dest, IslandId, Layer, LipId, Order, Place, Sim, aether,
        body::Body,
        metres,
        testkit::{hits, kill, run_to, sim, spawn, step_on},
        trace::{MatchSetup, Scenario},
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

    #[test] // Req 44: one surviving pillar entry is not "both pillars"
    fn a_section_with_a_single_pillar_is_not_triggered_by_that_pillar_alone() {
        let s = sim(Scenario::default());
        let mut pillars = vec![s.pillars()[4]]; // the other pillar of section 2 is missing
        pillars[0].body.hp = 0;
        assert!(!triggered(&s.sections()[2], s.anchors(), &pillars));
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
        // The Sink's south Core dies on 2,099, so its countdown starts on 2,100 and the seal
        // starts on 2,150. Both south pillars die on 2,119, in between: a second trigger that
        // must neither restart the countdown nor refuse the fall.
        let mut s = sim(hits(&[
            kill(Target::Core(AnchorId(15)), 1600, 1_300, Seat::West),
            kill(Target::Pillar(PillarId(26)), 1600, 1_320, Seat::West),
            kill(Target::Pillar(PillarId(27)), 1600, 1_320, Seat::West),
        ]));
        assert!(
            step_on(&mut s, 2_100).contains(&SimEvent::CountdownStarted {
                section: SectionId(13),
                by: Some(Seat::West)
            })
        );
        run_to(&mut s, 2_119);
        assert_eq!(
            (s.pillars()[26].body.hp, s.pillars()[27].body.hp),
            (2_000, 2_000)
        );
        let events = step_on(&mut s, 2_120); // phase 1 sees both pillars at 0
        assert_eq!((s.pillars()[26].body.hp, s.pillars()[27].body.hp), (0, 0));
        assert!(!events.iter().any(|e| matches!(
            e,
            SimEvent::CountdownStarted { .. } | SimEvent::FallRefused { .. }
        )));
        run_to(&mut s, 2_300);
        assert!(s.islands()[6].sealed);
        assert_eq!(
            s.sections()[13].state,
            SectionState::Countdown { ticks_left: 100 }
        );
    }

    fn with_fallen(sim: &Sim, ids: &[u8]) -> Vec<Section> {
        let mut sections = sim.sections().to_vec();
        for id in ids {
            sections[usize::from(*id)].state = SectionState::Gone;
        }
        sections
    }

    fn guard(sim: &Sim, sections: &[Section], id: SectionId) -> bool {
        guard_allows(id, sections, sim.sockets(), sim.bridge_pairs())
    }

    #[test] // Req 46, Req 117, L4004
    fn from_the_start_the_guard_refuses_exactly_the_three_door_sections() {
        let s = sim(Scenario::default());
        let refused: Vec<u8> = (0..14)
            .filter(|id| !guard(&s, s.sections(), SectionId(*id)))
            .collect();
        assert_eq!(refused, [5, 7, 12]); // Vigil south, Torch south, The Sink north
    }

    #[test] // Req 46: the last standing section of an island
    fn the_guard_refuses_an_islands_last_standing_section() {
        let s = sim(Scenario::default());
        assert!(!guard(&s, &with_fallen(&s, &[2]), SectionId(3)));
        assert!(!guard(&s, &with_fallen(&s, &[13]), SectionId(12)));
        let mut counting = s.sections().to_vec();
        counting[2].state = SectionState::Countdown { ticks_left: 200 }; // in a countdown counts as fallen
        assert!(!guard(&s, &counting, SectionId(3)));
    }

    #[test] // L4004: the route survives the loss of one half of every lane island, in any combination
    fn one_half_of_every_lane_island_may_fall_and_then_nothing_but_the_sinks_south() {
        let s = sim(Scenario::default());
        let mut fallen = vec![];
        for id in [1, 2, 4, 6, 9, 11] {
            // Stillhold Outer, Bellwether N, Vigil N, Torch N, Gallow S, Lowbell Outer
            assert!(
                guard(&s, &with_fallen(&s, &fallen), SectionId(id)),
                "section {id}"
            );
            fallen.push(id);
        }
        let left: Vec<u8> = (0..14)
            .filter(|id| {
                !fallen.contains(id) && guard(&s, &with_fallen(&s, &fallen), SectionId(*id))
            })
            .collect();
        assert_eq!(left, [13]);
    }

    #[test] // Req 117: both Cores of one Plateau in the same tick
    fn both_cores_of_a_plateau_killed_in_one_tick_drop_only_the_north_half() {
        let mut s = sim(hits(&[
            kill(Target::Core(AnchorId(4)), 1600, 100, Seat::West),
            kill(Target::Core(AnchorId(5)), 1600, 100, Seat::West),
        ]));
        assert_eq!(
            step_on(&mut s, 900),
            [
                SimEvent::AnchorOffline {
                    anchor: AnchorId(4),
                    part: AnchorPart::Core
                },
                SimEvent::AnchorOffline {
                    anchor: AnchorId(5),
                    part: AnchorPart::Core
                },
                SimEvent::CountdownStarted {
                    section: SectionId(2),
                    by: Some(Seat::West)
                },
                SimEvent::FallRefused {
                    section: SectionId(3)
                },
            ]
        );
        assert_eq!(
            s.sections()[2].state,
            SectionState::Countdown { ticks_left: 299 }
        );
        assert!(s.sections()[3].fall_refused && s.sections()[3].state == SectionState::Stable);
    }

    #[test] // Req 117: and again 10 s apart
    fn the_second_core_10_seconds_later_is_refused_while_the_first_half_counts_down() {
        let mut s = sim(hits(&[
            kill(Target::Core(AnchorId(4)), 1600, 100, Seat::West),
            kill(Target::Core(AnchorId(5)), 1600, 300, Seat::West),
        ]));
        assert!(step_on(&mut s, 900).contains(&SimEvent::CountdownStarted {
            section: SectionId(2),
            by: Some(Seat::West)
        }));
        assert!(step_on(&mut s, 1_100).contains(&SimEvent::FallRefused {
            section: SectionId(3)
        }));
        assert_eq!(
            s.sections()[2].state,
            SectionState::Countdown { ticks_left: 99 }
        );
    }

    #[test] // Req 117, Req 46
    fn vigils_south_and_the_sinks_north_never_start_a_countdown_and_the_sinks_south_does() {
        let mut s = sim(hits(&[
            kill(Target::Pillar(PillarId(10)), 1600, 100, Seat::West),
            kill(Target::Pillar(PillarId(11)), 1600, 100, Seat::West),
            kill(Target::Core(AnchorId(14)), 1600, 100, Seat::West),
            kill(Target::Core(AnchorId(15)), 1600, 100, Seat::West),
        ]));
        let events = step_on(&mut s, 900);
        assert!(events.contains(&SimEvent::FallRefused {
            section: SectionId(5)
        }));
        assert!(events.contains(&SimEvent::FallRefused {
            section: SectionId(12)
        }));
        assert!(events.contains(&SimEvent::CountdownStarted {
            section: SectionId(13),
            by: Some(Seat::West)
        }));
        for _ in 0..1_500 {
            s.step(&[]);
            assert_eq!(
                (s.sections()[5].state, s.sections()[12].state),
                (SectionState::Stable, SectionState::Stable)
            );
        }
    }

    #[test]
    fn the_fall_step_caps_the_speed_before_it_can_overflow() {
        let fall = FallRules {
            gravity_per_tick: i32::MAX,
            ..GameData::builtin().balance.fall
        };
        let (alt, speed) = fall_step(metres(650), i32::MAX - 1, &fall);
        assert_eq!((alt, speed), (metres(650) - 10_000, 10_000));
    }

    #[test] // part 04 2.4 L2483, worked example: 650 m, 629.91 m after 40 ticks at 19.6 m/s
    fn the_fall_step_matches_the_specs_worked_example() {
        let fall = GameData::builtin().balance.fall;
        let (mut alt, mut speed) = (metres(650), 0);
        for _ in 0..40 {
            (alt, speed) = fall_step(alt, speed, &fall);
        }
        assert_eq!((alt, speed), (6_299_100, 9_800));
        (alt, speed) = fall_step(alt, speed, &fall);
        assert_eq!((alt, speed), (6_289_100, 10_000)); // terminal: 20 m/s
    }

    #[test] // Req 48, Req 117: the tick the step rule predicts
    fn the_sinks_south_section_reaches_the_tide_178_steps_after_it_detaches() {
        let mut s = sim(hits(&[kill(
            Target::Core(AnchorId(15)),
            1600,
            100,
            Seat::West,
        )]));
        assert!(step_on(&mut s, 900).contains(&SimEvent::CountdownStarted {
            section: SectionId(13),
            by: Some(Seat::West)
        }));
        assert_eq!(
            step_on(&mut s, 1_199),
            [SimEvent::SectionDetached {
                section: SectionId(13)
            }]
        );
        assert_eq!(
            s.sections()[13].state,
            SectionState::Falling {
                alt: metres(340),
                speed: 0
            }
        );
        let (deck, under) = (
            s.grid(IslandId(6), Layer::Deck),
            s.grid(IslandId(6), Layer::Underside),
        );
        assert!(
            !deck.walkable(Cell { col: 20, row: 38 }) && !under.walkable(Cell { col: 20, row: 74 })
        );
        assert!(deck.walkable(Cell { col: 20, row: 37 })); // the middle row is north and stays
        s.step(&[]);
        assert_eq!(
            s.sections()[13].state,
            SectionState::Falling {
                alt: metres(340) - 245,
                speed: 245
            }
        );
        run_to(&mut s, 1_377);
        // 177 steps: 40 to terminal (20.09 m) and 137 at 1 m: 1,829,100 above a surface of 1,820,800
        assert_eq!(
            s.sections()[13].state,
            SectionState::Falling {
                alt: 1_829_100,
                speed: 10_000
            }
        );
        assert_eq!(
            step_on(&mut s, 1_377),
            [SimEvent::SectionGone {
                section: SectionId(13)
            }]
        ); // 1,819,100 <= 1,821,600
        assert_eq!(s.sections()[13].state, SectionState::Gone);
    }

    #[test] // Task 10a: both removals of a section's cells advance both grids' revisions
    fn a_section_that_detaches_and_then_goes_advances_both_grid_revisions_at_each_step() {
        let mut s = sim(hits(&[kill(
            Target::Core(AnchorId(15)),
            1600,
            100,
            Seat::West,
        )]));
        let revisions = |s: &Sim| {
            [Layer::Deck, Layer::Underside].map(|layer| s.grid(IslandId(6), layer).revision())
        };
        run_to(&mut s, 1_199);
        let before = revisions(&s);
        s.step(&[]); // detach on tick 1,199
        let detached = revisions(&s);
        assert_eq!(detached, before.map(|r| r + 1));
        run_to(&mut s, 1_377);
        assert_eq!(revisions(&s), detached);
        s.step(&[]); // gone on tick 1,377: the second set_removed
        assert_eq!(revisions(&s), detached.map(|r| r + 1));
    }

    #[test] // Task 8: a live part of a section that has gone cannot be hit
    fn a_live_pylon_on_a_section_that_has_gone_takes_no_hit_and_keeps_its_attribution() {
        let mut s = sim(hits(&[
            kill(Target::Core(AnchorId(15)), 1600, 100, Seat::West),
            kill(Target::Pylon(AnchorId(15)), 1200, 1_500, Seat::East),
        ]));
        run_to(&mut s, 1_378);
        assert_eq!(s.sections()[13].state, SectionState::Gone);
        let pylon = s.anchors()[15].pylon;
        assert!(pylon.alive() && !s.damageable(&Target::Pylon(AnchorId(15))));
        run_to(&mut s, 2_200); // the hits at 1,500, 1,580, ... land on the gone section
        assert_eq!(s.anchors()[15].pylon, pylon);
        assert_eq!(pylon.last_hit_by, None);
    }

    #[test] // Req 45, Req 48: a 400 m deck falls for 234 steps
    fn a_flagship_outer_section_falls_to_the_tide_and_the_keel_stays() {
        let mut s = sim(hits(&[
            kill(Target::Core(AnchorId(12)), 1600, 100, Seat::West),
            kill(Target::Core(AnchorId(13)), 1600, 100, Seat::West),
        ]));
        assert!(step_on(&mut s, 1_199).contains(&SimEvent::SectionDetached {
            section: SectionId(11)
        }));
        assert_eq!(
            step_on(&mut s, 1_433),
            [SimEvent::SectionGone {
                section: SectionId(11)
            }]
        );
        assert_eq!(s.sections()[10].state, SectionState::Stable);
    }

    #[test] // Req 46, Req 50; Review Focus 5
    fn a_refused_section_is_refused_for_good_and_its_parts_can_still_be_destroyed() {
        let mut s = sim(hits(&[
            kill(Target::Core(AnchorId(14)), 1600, 100, Seat::West), // refused on 900
            kill(Target::Pillar(PillarId(24)), 1600, 1_000, Seat::West),
            kill(Target::Pillar(PillarId(25)), 1600, 1_000, Seat::West), // both pillars: a second trigger on 1,800
            kill(Target::Pylon(AnchorId(14)), 1200, 1_000, Seat::West),
        ]));
        let refusals = |events: &[SimEvent]| {
            events
                .iter()
                .filter(|e| matches!(e, SimEvent::FallRefused { .. }))
                .count()
        };
        assert_eq!(refusals(&step_on(&mut s, 900)), 1);
        assert_eq!(
            step_on(&mut s, 1_600),
            [SimEvent::AnchorOffline {
                anchor: AnchorId(14),
                part: AnchorPart::Pylon
            }]
        );
        assert_eq!(step_on(&mut s, 1_800), []); // no second FallRefused
        assert_eq!((s.pillars()[24].body.hp, s.pillars()[25].body.hp), (0, 0));
        assert_eq!(s.sections()[12].state, SectionState::Stable);
        assert!(s.islands()[6].owner.is_none() && s.sections()[13].attached()); // unowned ground that stays (Req 50)
    }

    #[test] // Req 48
    fn what_stands_on_a_section_goes_with_it() {
        let mut scenario = hits(&[kill(Target::Core(AnchorId(15)), 1600, 100, Seat::West)]);
        scenario.squads = vec![
            spawn(Seat::West, "Bulwark Squad", 6, 20, 60),
            spawn(Seat::East, "Tideline Skirmishers", 6, 20, 10),
        ];
        let mut s = sim(scenario);
        let (south, north) = (SquadId(1), SquadId(2));
        run_to(&mut s, 1_200);
        assert!(!s.anchors()[15].online(s.sections()) && s.anchors()[14].online(s.sections()));
        assert_eq!(
            step_on(&mut s, 1_200),
            [SimEvent::SquadLost {
                squad: south,
                seat: Seat::West,
                cause: LossCause::Fall
            }]
        );
        assert!(s.squad(north).is_some());
        assert!(!s.sections()[s.veins()[18].section.0 as usize].attached());
    }

    #[test] // Req 49, E4: 37, 18 and 40
    fn the_fall_pays_a_quarter_of_the_lift_share_capped_at_40() {
        let s = sim(Scenario::default());
        let fall = &s.data().balance.fall;
        let pay = |island: usize| fall_payment(&s.islands()[island], s.anchors(), fall);
        assert_eq!(
            (pay(6), pay(1), pay(2), pay(0), pay(5)),
            (37, 37, 18, 40, 40)
        );
    }

    #[test] // Req 49
    fn the_starter_is_paid_on_the_detach_tick_when_the_other_seat_holds_an_anchor_there() {
        let mut scenario = hits(&[kill(Target::Core(AnchorId(15)), 1600, 100, Seat::West)]);
        scenario.holders = vec![(AnchorId(14), Seat::East)];
        let mut s = sim(scenario);
        run_to(&mut s, 1_199);
        assert_eq!(s.sections()[13].countdown_by, Some(Seat::West));
        assert_eq!(s.player(Seat::West).aether, aether(300));
        assert_eq!(
            step_on(&mut s, 1_199),
            [
                SimEvent::SectionDetached {
                    section: SectionId(13)
                },
                SimEvent::FallPaid {
                    seat: Seat::West,
                    aether: 37
                }
            ]
        );
        assert_eq!(
            (s.player(Seat::West).aether, s.player(Seat::East).aether),
            (aether(337), aether(300))
        );
    }

    #[test] // Req 49: demolition of unheld or own ground does not pay
    fn nobody_is_paid_when_no_other_player_held_an_anchor_on_the_island() {
        for holders in [
            vec![],
            vec![(AnchorId(14), Seat::West), (AnchorId(15), Seat::West)],
        ] {
            let mut scenario = hits(&[kill(Target::Core(AnchorId(15)), 1600, 100, Seat::West)]);
            scenario.holders = holders;
            let mut s = sim(scenario);
            run_to(&mut s, 1_500);
            assert_eq!(s.sections()[13].countdown_by, None);
            assert_eq!(s.player(Seat::West).aether, aether(300));
        }
    }

    #[test] // Req 49: an offline anchor still counts as held; a flagship section pays 40
    fn a_flagship_outer_section_pays_its_destroyer_40() {
        let mut s = sim(hits(&[
            kill(Target::Core(AnchorId(12)), 1600, 100, Seat::West),
            kill(Target::Core(AnchorId(13)), 1600, 100, Seat::West),
        ]));
        assert!(step_on(&mut s, 1_199).contains(&SimEvent::FallPaid {
            seat: Seat::West,
            aether: 40
        }));
    }

    #[test] // Req 47, Req 49: the entry that sorts last decides, a Pylon among them
    fn the_countdown_is_credited_to_the_last_hit_of_the_entry_that_sorts_last_pylons_included() {
        // Lowbell is East's flagship. West kills the second Outer Core on 1,199, the tick East's
        // own hits kill Pylon 13: (13, Pylon) sorts after (12, Core), so East starts it.
        let mut s = sim(hits(&[
            kill(Target::Core(AnchorId(13)), 1600, 100, Seat::West),
            kill(Target::Core(AnchorId(12)), 1600, 400, Seat::West),
            kill(Target::Pylon(AnchorId(13)), 1200, 600, Seat::East),
        ]));
        let events = step_on(&mut s, 1_200);
        assert_eq!(
            events,
            [
                SimEvent::AnchorOffline {
                    anchor: AnchorId(12),
                    part: AnchorPart::Core
                },
                SimEvent::AnchorOffline {
                    anchor: AnchorId(13),
                    part: AnchorPart::Pylon
                },
                SimEvent::CountdownStarted {
                    section: SectionId(11),
                    by: Some(Seat::East)
                }
            ]
        );
        // Nobody on the other side holds an anchor there, so nobody is paid.
        assert_eq!(s.sections()[11].countdown_by, None);
        let events = step_on(&mut s, 1_499);
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, SimEvent::FallPaid { .. }))
        );
        assert_eq!(
            (s.player(Seat::West).aether, s.player(Seat::East).aether),
            (aether(300), aether(300))
        );
    }

    #[test] // Review Focus 3
    fn a_squad_walking_toward_a_section_that_detaches_ends_at_rest_on_ground_that_exists() {
        let mut scenario = hits(&[kill(Target::Core(AnchorId(15)), 1600, 100, Seat::West)]);
        scenario.squads = vec![spawn(Seat::East, "Tideline Skirmishers", 6, 20, 2)];
        let mut s = sim(scenario);
        let id = SquadId(1);
        let to = Dest {
            island: IslandId(6),
            layer: Layer::Deck,
            cell: Cell { col: 20, row: 70 },
        };
        run_to(&mut s, 1_180); // 19 ticks at 6 m/s: still on the north half at 1,199
        s.step(&[Command {
            tick: 1_180,
            seat: Seat::East,
            action: Action::Move {
                squads: vec![id],
                to,
                attack: false,
            },
        }]);
        run_to(&mut s, 2_000);
        let squad = s
            .squad(id)
            .expect("it was on the north half when the south half went");
        let Place::Ground { pos, .. } = squad.place else {
            panic!("not on the ground")
        };
        let cell = s.grid(IslandId(6), Layer::Deck).cell_at(pos).unwrap();
        assert!(cell.row <= 37 && s.grid(IslandId(6), Layer::Deck).walkable(cell));
        assert_eq!(squad.order, Order::Idle);
        assert_eq!(s.grid(IslandId(6), Layer::Deck).resting(cell), Some(id));
    }

    #[test] // Review Focus 3
    fn an_order_to_a_removed_cell_is_served_at_the_nearest_cell_that_exists() {
        let mut scenario = hits(&[kill(Target::Core(AnchorId(15)), 1600, 100, Seat::West)]);
        scenario.squads = vec![spawn(Seat::East, "Tideline Skirmishers", 6, 20, 30)];
        let mut s = sim(scenario);
        let id = SquadId(1);
        run_to(&mut s, 1_500);
        let to = Dest {
            island: IslandId(6),
            layer: Layer::Deck,
            cell: Cell { col: 20, row: 45 },
        };
        s.step(&[Command {
            tick: 1_500,
            seat: Seat::East,
            action: Action::Move {
                squads: vec![id],
                to,
                attack: false,
            },
        }]);
        assert!(
            !s.events()
                .iter()
                .any(|e| matches!(e, SimEvent::Refused { .. }))
        );
        run_to(&mut s, 1_800);
        let Place::Ground { pos, .. } = s.squad(id).unwrap().place else {
            panic!()
        };
        assert_eq!(
            s.grid(IslandId(6), Layer::Deck).cell_at(pos),
            Some(Cell { col: 20, row: 37 })
        );
        assert_eq!(s.squad(id).unwrap().order, Order::Idle);
    }

    #[test]
    fn a_holder_entry_for_a_flagship_anchor_is_refused_at_setup() {
        let scenario = Scenario {
            holders: vec![(AnchorId(0), Seat::East)],
            ..Default::default()
        };
        let error = Sim::new(GameData::builtin(), &MatchSetup { seed: 1, scenario })
            .err()
            .unwrap();
        assert!(error.message.starts_with("holders[0]"), "{error}");
    }
}
