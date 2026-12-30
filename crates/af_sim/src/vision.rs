//! Seat visibility is sampled before targeting and movement.
use crate::{
    Layer, Len, Place, Pos3, Seat, Squad, SquadId,
    data::GameData,
    metres,
    sim::{MatchState, world_pos},
};

pub(crate) fn in_sight(a: Pos3, b: Pos3, sight: Len) -> bool {
    a.dist2(b) <= sight * sight
}

// Decks share a world space. Each underside has its own space.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Space {
    Deck,
    Underside(crate::IslandId),
}

fn space(place: &Place) -> Option<Space> {
    match place {
        Place::Ground {
            layer: Layer::Deck, ..
        } => Some(Space::Deck),
        Place::Ground {
            layer: Layer::Underside,
            island,
            ..
        } => Some(Space::Underside(*island)),
        Place::Span { .. } | Place::Transfer { .. } => None,
    }
}

pub(crate) fn same_space(a: &Place, b: &Place) -> bool {
    space(a).is_some_and(|left| Some(left) == space(b))
}

/// A position sampled within one phase. Never carry it across movement.
pub(crate) struct Contact {
    pub(crate) id: SquadId,
    space: Space,
    position: Pos3,
}

impl Contact {
    pub(crate) fn sample(state: &MatchState, data: &GameData, squad: &Squad) -> Option<Self> {
        Some(Self {
            id: squad.id,
            space: space(&squad.place)?,
            position: world_pos(state, data, squad),
        })
    }

    pub(crate) fn distance_squared(&self, other: &Self) -> Option<i64> {
        (self.space == other.space).then(|| self.position.dist2(other.position))
    }
}

#[cfg(test)]
pub(crate) fn squad_sees(
    state: &MatchState,
    data: &GameData,
    viewer: &Squad,
    target: &Squad,
) -> bool {
    same_space(&viewer.place, &target.place)
        && in_sight(
            world_pos(state, data, viewer),
            world_pos(state, data, target),
            metres(i64::from(data.unit(viewer.unit).sight_m)),
        )
}

pub(crate) fn sees(state: &MatchState, seat: Seat, id: SquadId) -> bool {
    state
        .squads
        .get(&id)
        .is_some_and(|s| s.seat == seat || state.visible[seat.index()].contains(&id))
}

pub(crate) fn update_visible(state: &mut MatchState, data: &GameData) {
    if !state.tick.is_multiple_of(data.balance.vision.every_ticks) {
        return;
    }
    let mut groups = Seat::BOTH.map(|_| Vec::with_capacity(state.squads.len().div_ceil(2)));
    for squad in state.squads.values() {
        if let Some(contact) = Contact::sample(state, data, squad) {
            let sight = metres(i64::from(data.unit(squad.unit).sight_m));
            groups[squad.seat.index()].push((contact, sight));
        }
    }

    for seat in Seat::BOTH {
        let seen = &mut state.visible[seat.index()];
        seen.clear();
        let viewers = &groups[seat.index()];
        for (target, _) in &groups[seat.other().index()] {
            if viewers.iter().any(|(viewer, sight)| {
                viewer.space == target.space && in_sight(viewer.position, target.position, *sight)
            }) {
                seen.insert(target.id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Action, Cell, Command, Dest,
        testkit::{BELLWETHER, THE_SINK, VIGIL, run, staged, staged_with},
    };
    #[test]
    fn sight_is_three_dimensional() {
        let a = Pos3 {
            x: 0,
            y: 0,
            alt: metres(380),
        };
        let b = Pos3 {
            x: metres(30),
            y: 0,
            alt: metres(340),
        }; // 50 m away
        assert!(!in_sight(a, b, metres(45)));
        assert!(in_sight(a, b, metres(50)));
    }
    #[test]
    fn a_squad_sees_to_its_own_sight_and_no_further() {
        // Bulwark Squad sight 40, Tideline Skirmishers sight 45; cells are 2 m
        let (mut sim, ids) = staged(&[
            (Seat::West, "Bulwark Squad", BELLWETHER, Layer::Deck, 10, 37),
            (
                Seat::East,
                "Tideline Skirmishers",
                BELLWETHER,
                Layer::Deck,
                30,
                37,
            ), // 40 m
            (
                Seat::East,
                "Tideline Skirmishers",
                BELLWETHER,
                Layer::Deck,
                31,
                43,
            ), // 42 m east, 12 m south: 43.7 m
        ]);
        run(&mut sim, &[], 0);
        assert!(sim.sees(Seat::West, ids[1]));
        assert!(!sim.sees(Seat::West, ids[2]));
        assert!(sim.sees(Seat::East, ids[0])); // the second Tideline sees 45 m
        assert!(sim.sees(Seat::West, ids[0])); // own squad
        assert!(!sim.sees(Seat::West, SquadId(999)));
    }
    #[test]
    fn deck_and_underside_never_see_each_other() {
        let pair = [
            (
                Seat::West,
                "Siege Mortar Team",
                BELLWETHER,
                Layer::Deck,
                20,
                37,
            ),
            (
                Seat::East,
                "Salvage Crew",
                BELLWETHER,
                Layer::Underside,
                20,
                37,
            ),
            (
                Seat::West,
                "Bulwark Squad",
                BELLWETHER,
                Layer::Underside,
                30,
                37,
            ),
        ];
        let (mut sim, ids) = staged(&pair[..2]);
        sim.step(&[]);
        assert!(!sim.sees(Seat::West, ids[1]));
        assert!(!sim.sees(Seat::East, ids[0]));
        assert_eq!(sim.world_pos(sim.squad(ids[1]).unwrap()).alt, metres(380));
        let (mut sim, ids) = staged(&pair);
        sim.step(&[]);
        assert!(sim.sees(Seat::West, ids[1]));
        assert!(sim.sees(Seat::East, ids[2]));
        assert!(!sim.sees(Seat::East, ids[0]));
    }
    #[test]
    fn another_deck_is_seen_by_distance_with_its_altitude() {
        for (sight, seen) in [(104, false), (110, true)] {
            let mut data = GameData::builtin();
            data.units[0].sight_m = sight;
            let (mut sim, ids) = staged_with(
                data,
                &[
                    (Seat::West, "Bulwark Squad", VIGIL, Layer::Deck, 19, 29),
                    (
                        Seat::East,
                        "Tideline Skirmishers",
                        THE_SINK,
                        Layer::Deck,
                        0,
                        0,
                    ),
                ],
            );
            sim.step(&[]);
            assert_eq!(sim.sees(Seat::West, ids[1]), seen);
        }
    }
    #[test]
    fn the_visible_set_changes_only_on_a_vision_tick() {
        let (mut sim, ids) = staged(&[
            (Seat::West, "Bulwark Squad", BELLWETHER, Layer::Deck, 10, 37),
            (
                Seat::East,
                "Tideline Skirmishers",
                BELLWETHER,
                Layer::Deck,
                32,
                37,
            ),
        ]);
        let walk = |tick, col| Command {
            tick,
            seat: Seat::East,
            action: Action::Move {
                squads: vec![ids[1]],
                to: Dest {
                    island: BELLWETHER,
                    layer: Layer::Deck,
                    cell: Cell { col, row: 37 },
                },
                attack: false,
            },
        };
        let commands = [walk(1, 30), walk(16, 32)];
        for tick in 0..=20 {
            run(&mut sim, &commands, tick);
            assert_eq!(
                sim.sees(Seat::West, ids[1]),
                (15..20).contains(&tick),
                "tick {tick}"
            );
        }
    }
}
