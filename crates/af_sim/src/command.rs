//! Tick-stamped player actions and their refusal reasons.

use serde::{Deserialize, Serialize};

use crate::{
    Layer, Order, Place, Seat, SimEvent, SquadId, Target, Tick, combat::can_engage, data::GameData,
    movement, sim::MatchState, squad::Dest, vision,
};

#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct Command {
    pub tick: Tick,
    pub seat: Seat,
    pub action: Action,
}

#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Action {
    Move {
        squads: Vec<SquadId>,
        to: Dest,
        attack: bool,
    },
    Attack {
        squads: Vec<SquadId>,
        target: Target,
    },
    Hold {
        squads: Vec<SquadId>,
    },
    Stop {
        squads: Vec<SquadId>,
    },
    /// The seat gives the match up.
    Surrender,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Refusal {
    MatchOver,
    UnknownId,
    NotYours,
    InTransfer,
    Pinned,
    Unreachable,
    NotOwner,
    NotEnoughAether,
    OverBuildCap,
    OverSupply,
    QueueFull,
    TierLocked,
    WrongFaction,
    CellsBlocked,
    SquadInTheWay,
    StraddlesBreakLine,
    NotOnVein,
    VeinTaken,
    TooNearSocketOrLip,
    CutsRoute,
    SocketTaken,
    OutOfBridgeLimits,
    NoSquadNear,
    SectionNotStanding,
    EnemyNear,
    Sealed,
    AlreadyResearched,
    FriendlyTarget,
}

pub(crate) fn check_action(
    state: &MatchState,
    data: &GameData,
    seat: Seat,
    action: &Action,
) -> Result<(), Refusal> {
    if state.outcome.is_some() {
        return Err(Refusal::MatchOver);
    }
    match action {
        Action::Move { squads, to, .. } => {
            check_squads(state, seat, squads)?;
            check_route(state, squads, *to)
        }
        Action::Attack { squads, target } => {
            check_squads(state, seat, squads)?;
            check_attack(state, data, seat, squads, *target)
        }
        Action::Hold { squads } | Action::Stop { squads } => check_squads(state, seat, squads),
        Action::Surrender => check_surrender(state),
    }
}

fn check_squads(state: &MatchState, seat: Seat, squads: &[SquadId]) -> Result<(), Refusal> {
    if squads.is_empty() {
        return Err(Refusal::UnknownId);
    }
    for id in squads {
        let squad = state.squads.get(id).ok_or(Refusal::UnknownId)?;
        if squad.seat != seat {
            return Err(Refusal::NotYours);
        }
        if !matches!(squad.place, Place::Ground { .. }) {
            return Err(Refusal::InTransfer);
        }
    }
    Ok(())
}

fn check_route(state: &MatchState, squads: &[SquadId], to: Dest) -> Result<(), Refusal> {
    let unreachable = squads
        .iter()
        .any(|&id| movement::plan(state, id, to).is_none());
    if unreachable {
        return Err(Refusal::Unreachable);
    }
    Ok(())
}

/// Only one seat can give up: a second surrender finds the match already decided.
fn check_surrender(state: &MatchState) -> Result<(), Refusal> {
    if state.players.iter().any(|player| player.surrendered) {
        return Err(Refusal::MatchOver);
    }
    Ok(())
}

fn check_attack(
    state: &MatchState,
    data: &GameData,
    seat: Seat,
    squads: &[SquadId],
    target: Target,
) -> Result<(), Refusal> {
    let (target_island, target_layer) = match target {
        Target::Squad(id) => {
            let enemy = state.squads.get(&id).ok_or(Refusal::UnknownId)?;
            if enemy.hp <= 0 || !vision::sees(state, seat, id) {
                return Err(Refusal::UnknownId);
            }
            if enemy.seat == seat {
                return Err(Refusal::FriendlyTarget);
            }
            let Place::Ground { island, layer, .. } = enemy.place else {
                return Err(Refusal::Unreachable);
            };
            (island, layer)
        }
        Target::Pylon(id) => {
            let anchor = state
                .anchors
                .get(usize::from(id.0))
                .ok_or(Refusal::UnknownId)?;
            if !anchor.pylon.alive() || !state.sections[usize::from(anchor.section.0)].attached() {
                return Err(Refusal::UnknownId);
            }
            if anchor.holder == Some(seat) {
                return Err(Refusal::FriendlyTarget);
            }
            (anchor.island, Layer::Deck)
        }
        Target::Building(_) => return Err(Refusal::UnknownId),
        Target::Core(_) | Target::Pillar(_) | Target::BridgeHead(..) => {
            return Err(Refusal::Unreachable);
        }
    };
    for id in squads {
        let squad = &state.squads[id];
        let Place::Ground { island, layer, .. } = squad.place else {
            unreachable!("checked ground squad");
        };
        if (island, layer) != (target_island, target_layer)
            && !can_engage(state, data, squad, target)
        {
            return Err(Refusal::Unreachable);
        }
    }
    Ok(())
}

pub(crate) fn apply_commands(
    state: &mut MatchState,
    data: &GameData,
    events: &mut Vec<SimEvent>,
    commands: &[Command],
) {
    let tick = state.tick;
    for command in commands.iter().filter(|command| command.tick == tick) {
        if let Err(reason) = check_action(state, data, command.seat, &command.action) {
            events.push(SimEvent::Refused {
                seat: command.seat,
                reason,
            });
            continue;
        }
        match &command.action {
            Action::Move { squads, to, attack } => {
                for &id in squads {
                    movement::order_move(state, id, *to, *attack);
                }
            }
            Action::Attack { squads, target } => {
                for &id in squads {
                    movement::order_attack(state, id, *target);
                }
            }
            Action::Hold { squads } => {
                for &id in squads {
                    movement::order_stop(state, id, Order::Hold);
                }
            }
            Action::Stop { squads } => {
                for &id in squads {
                    movement::order_stop(state, id, Order::Idle);
                }
            }
            Action::Surrender => state.players[command.seat.index()].surrendered = true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        BuildingId, PillarId, SectionRole,
        testkit::{BELLWETHER, LOWBELL, STILLHOLD, run_to, staged},
    };

    fn attack(squad: SquadId, target: Target) -> Action {
        Action::Attack {
            squads: vec![squad],
            target,
        }
    }

    #[test]
    fn orders_on_things_a_seat_may_not_target_are_refused() {
        let squads = [
            (Seat::West, "Bulwark Squad", BELLWETHER, Layer::Deck, 10, 37),
            (
                Seat::West,
                "Breacher Squad",
                BELLWETHER,
                Layer::Deck,
                10,
                40,
            ),
            (Seat::East, "Salvage Crew", BELLWETHER, Layer::Deck, 24, 37),
            (
                Seat::East,
                "Tideline Skirmishers",
                BELLWETHER,
                Layer::Deck,
                70,
                37,
            ),
        ];
        let (mut baseline, ids) = staged(&squads);
        let [bulwark, breacher, crew, tideline] = ids[..] else {
            panic!("expected four squads");
        };
        let friendly_pylon = baseline
            .anchors()
            .iter()
            .find(|a| a.island == STILLHOLD)
            .unwrap()
            .id;
        run_to(&mut baseline, 7);
        let baseline_hash = baseline.state_hash();
        let cases = [
            (
                attack(bulwark, Target::Squad(SquadId(999))),
                Refusal::UnknownId,
            ),
            (attack(bulwark, Target::Squad(tideline)), Refusal::UnknownId),
            (
                attack(bulwark, Target::Squad(breacher)),
                Refusal::FriendlyTarget,
            ),
            (attack(crew, Target::Squad(bulwark)), Refusal::NotYours),
            (Action::Hold { squads: vec![crew] }, Refusal::NotYours),
            (
                attack(bulwark, Target::Pillar(PillarId(4))),
                Refusal::Unreachable,
            ),
            (
                attack(bulwark, Target::Pylon(friendly_pylon)),
                Refusal::FriendlyTarget,
            ),
            (
                attack(bulwark, Target::Building(BuildingId(1))),
                Refusal::UnknownId,
            ),
        ];

        for (action, reason) in cases {
            let (mut sim, _) = staged(&squads);
            run_to(&mut sim, 6);
            assert_eq!(sim.check(Seat::West, &action), Err(reason));
            sim.step(&[Command {
                tick: 6,
                seat: Seat::West,
                action,
            }]);
            assert_eq!(
                sim.events(),
                &[SimEvent::Refused {
                    seat: Seat::West,
                    reason
                }]
            );
            assert_eq!(sim.state_hash(), baseline_hash);
        }

        let (mut sim, _) = staged(&squads);
        run_to(&mut sim, 6);
        let target = Target::Squad(crew);
        let action = attack(bulwark, target);
        assert_eq!(sim.check(Seat::West, &action), Ok(()));
        sim.step(&[Command {
            tick: 6,
            seat: Seat::West,
            action,
        }]);
        assert_eq!(sim.squad(bulwark).unwrap().order, Order::Attack { target });
    }

    #[test]
    fn an_attack_on_another_island_is_refused_as_unreachable() {
        let (mut sim, ids) =
            staged(&[(Seat::West, "Bulwark Squad", BELLWETHER, Layer::Deck, 10, 37)]);
        let anchor = sim
            .anchors()
            .iter()
            .find(|anchor| {
                anchor.island == LOWBELL
                    && sim.state.sections[usize::from(anchor.section.0)].role == SectionRole::Outer
            })
            .unwrap();
        let action = attack(ids[0], Target::Pylon(anchor.id));
        let place = sim.squad(ids[0]).unwrap().place;
        run_to(&mut sim, 6);
        assert_eq!(sim.check(Seat::West, &action), Err(Refusal::Unreachable));
        sim.step(&[Command {
            tick: 6,
            seat: Seat::West,
            action,
        }]);
        assert_eq!(
            sim.events(),
            &[SimEvent::Refused {
                seat: Seat::West,
                reason: Refusal::Unreachable,
            }]
        );
        run_to(&mut sim, 200);
        assert_eq!(sim.squad(ids[0]).unwrap().order, Order::Idle);
        assert_eq!(sim.squad(ids[0]).unwrap().place, place);
    }
}
