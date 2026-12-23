//! How a match ends. Home reads the reason from here.

use serde::{Deserialize, Serialize};

use crate::{
    Seat, Tick,
    data::GameData,
    event::SimEvent,
    fall::{queued_as_lost, settle_losses},
    sim::MatchState,
    squad::Squad,
};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum EndReason {
    CommandCore,
    Surrender,
    Timeout,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Outcome {
    /// `None` is a draw.
    pub winner: Option<Seat>,
    pub reason: EndReason,
    /// The number `Sim::tick` returns from the end on.
    pub tick: Tick,
    /// West, then East.
    pub standing: [i32; 2],
}

#[derive(Clone, Copy)]
struct Verdict {
    winner: Option<Seat>,
    reason: EndReason,
}

impl Verdict {
    fn surrender(winner: Option<Seat>) -> Verdict {
        Verdict {
            winner,
            reason: EndReason::Surrender,
        }
    }
}

/// What a seat still has: the Aether cost of its living squads.
pub(crate) fn standing(state: &MatchState, data: &GameData, seat: Seat) -> i32 {
    living_squads(state, seat)
        .map(|squad| data.unit(squad.unit).cost)
        .sum()
}

/// A squad already queued as lost, with its falling section say, keeps its HP until it is removed.
fn living_squads(state: &MatchState, seat: Seat) -> impl Iterator<Item = &Squad> {
    state.squads.values().filter(move |squad| {
        squad.seat == seat && squad.hp > 0 && !queued_as_lost(&state.destruction, squad.id)
    })
}

/// Last in the step: ends the match if a rule says so. What this step queued for removal is
/// applied at once, because no later step will.
pub(crate) fn phase_outcome(state: &mut MatchState, data: &GameData, events: &mut Vec<SimEvent>) {
    let tick = state.tick.saturating_add(1);
    let standing = Seat::BOTH.map(|seat| self::standing(state, data, seat));
    let Some(Verdict { winner, reason }) = verdict(state, tick, standing) else {
        return;
    };
    settle_losses(state, events);
    let outcome = Outcome {
        winner,
        reason,
        tick,
        standing,
    };
    state.outcome = Some(outcome);
    events.push(SimEvent::MatchEnded { outcome });
}

/// The first rule that applies. Only a match with a deadline ends by anything but surrender.
fn verdict(state: &MatchState, tick: Tick, standing: [i32; 2]) -> Option<Verdict> {
    surrender_verdict(state).or_else(|| {
        let deadline = state.deadline?;
        wipe_out_verdict(state).or_else(|| time_verdict(deadline, tick, standing))
    })
}

fn surrender_verdict(state: &MatchState) -> Option<Verdict> {
    state
        .players
        .iter()
        .find(|player| player.surrendered)
        .map(|player| Verdict::surrender(Some(player.seat.other())))
}

/// A side with no living squad has set down its arms.
fn wipe_out_verdict(state: &MatchState) -> Option<Verdict> {
    let [west_gone, east_gone] = Seat::BOTH.map(|seat| living_squads(state, seat).next().is_none());
    match (west_gone, east_gone) {
        (false, false) => None,
        (true, false) => Some(Verdict::surrender(Some(Seat::East))),
        (false, true) => Some(Verdict::surrender(Some(Seat::West))),
        (true, true) => Some(Verdict::surrender(None)),
    }
}

fn time_verdict(deadline: Tick, tick: Tick, standing: [i32; 2]) -> Option<Verdict> {
    (tick >= deadline).then(|| Verdict {
        winner: leader(standing),
        reason: EndReason::Timeout,
    })
}

fn leader([west, east]: [i32; 2]) -> Option<Seat> {
    match west.cmp(&east) {
        std::cmp::Ordering::Greater => Some(Seat::West),
        std::cmp::Ordering::Less => Some(Seat::East),
        std::cmp::Ordering::Equal => None,
    }
}

#[cfg(test)]
mod tests {
    use super::EndReason::{self, Surrender, Timeout};
    use super::Outcome;
    use crate::{
        Action, Cell, Command, Dest, Layer, LossCause, Refusal, Seat, Sim, SimEvent, SquadId, Tick,
        testkit::{BELLWETHER, run, run_to, sim, spawn, step_on},
        trace::{Ending, Scenario},
    };

    const WEST_WINS: Option<Seat> = Some(Seat::West);
    const EAST_WINS: Option<Seat> = Some(Seat::East);
    const BULWARK: &str = "Bulwark Squad";
    const SHIELDLINE: &str = "Shieldline Engineers";
    const SKIRMISHERS: &str = "Tideline Skirmishers";
    const SALVAGE: &str = "Salvage Crew";
    /// Ten seconds.
    const LIMIT: Tick = 200;

    /// Squads of the two seats 120 m apart on Bellwether, out of each other's sight. West's
    /// squads get the IDs from 1, East's follow.
    fn apart(west: &[&str], east: &[&str], ending: Option<Ending>) -> Sim {
        let column = |seat, col: u16, units: &[&str]| {
            units
                .iter()
                .zip([37, 40, 43])
                .map(|(unit, row)| spawn(seat, unit, BELLWETHER.0, col, row))
                .collect::<Vec<_>>()
        };
        let mut squads = column(Seat::West, 7, west);
        squads.extend(column(Seat::East, 67, east));
        sim(Scenario {
            squads,
            ending,
            ..Scenario::default()
        })
    }

    fn ends_after_ten_seconds() -> Option<Ending> {
        Some(Ending { time_limit_s: 10 })
    }

    fn timed(west: &[&str], east: &[&str]) -> Sim {
        apart(west, east, ends_after_ten_seconds())
    }

    fn surrender(sim: &Sim, seat: Seat) -> Command {
        Command {
            tick: sim.tick(),
            seat,
            action: Action::Surrender,
        }
    }

    fn lose(sim: &mut Sim, squad: u32) {
        sim.state.squads.get_mut(&SquadId(squad)).unwrap().hp = 0;
    }

    fn end_of(sim: &Sim) -> Option<(Option<Seat>, EndReason, Tick)> {
        sim.outcome()
            .map(|outcome| (outcome.winner, outcome.reason, outcome.tick))
    }

    fn lost(squad: u32, seat: Seat) -> SimEvent {
        SimEvent::SquadLost {
            squad: SquadId(squad),
            seat,
            cause: LossCause::Combat,
        }
    }

    #[test]
    fn end_reasons_round_trip_with_exact_ron_names() {
        for (reason, name) in [
            (EndReason::CommandCore, "CommandCore"),
            (Surrender, "Surrender"),
            (Timeout, "Timeout"),
        ] {
            let encoded = ron::to_string(&reason).unwrap();
            assert_eq!(encoded, name);
            assert_eq!(ron::from_str::<EndReason>(&encoded).unwrap(), reason);
        }
    }

    #[test]
    fn a_surrender_gives_the_other_seat_the_win_with_or_without_an_ending() {
        for ending in [None, ends_after_ten_seconds()] {
            for (seat, winner) in [(Seat::West, EAST_WINS), (Seat::East, WEST_WINS)] {
                let mut s = apart(&[BULWARK], &[SKIRMISHERS], ending);
                run_to(&mut s, 5);
                s.step(&[surrender(&s, seat)]);
                let outcome = Outcome {
                    winner,
                    reason: Surrender,
                    tick: 6,
                    standing: [130, 110],
                };
                assert!(s.player(seat).surrendered);
                assert_eq!(s.outcome(), Some(&outcome));
                assert_eq!(s.tick(), 6);
                assert_eq!(s.events(), [SimEvent::MatchEnded { outcome }]);
            }
        }
    }

    #[test]
    fn a_second_surrender_in_the_same_tick_is_refused() {
        let mut s = timed(&[BULWARK], &[SKIRMISHERS]);
        s.step(&[surrender(&s, Seat::West), surrender(&s, Seat::East)]);
        assert!(!s.player(Seat::East).surrendered);
        assert_eq!(end_of(&s), Some((EAST_WINS, Surrender, 1)));
        assert_eq!(
            s.events()[0],
            SimEvent::Refused {
                seat: Seat::East,
                reason: Refusal::MatchOver
            }
        );
    }

    #[test]
    fn a_seat_without_a_living_squad_has_set_down_its_arms() {
        for (squad, seat, winner) in [(1, Seat::West, EAST_WINS), (2, Seat::East, WEST_WINS)] {
            let mut s = timed(&[BULWARK], &[SKIRMISHERS]);
            run_to(&mut s, 3);
            lose(&mut s, squad);
            s.step(&[]);
            assert_eq!(end_of(&s), Some((winner, Surrender, 4)));
            // The loss of the last step is raised with the end: no later step would.
            assert_eq!(
                s.events(),
                [
                    lost(squad, seat),
                    SimEvent::MatchEnded {
                        outcome: *s.outcome().unwrap()
                    }
                ]
            );
            assert!(s.squad(SquadId(squad)).is_none());
        }
    }

    #[test]
    fn both_seats_wiped_out_in_the_same_tick_is_a_draw() {
        let mut s = timed(&[BULWARK], &[SKIRMISHERS]);
        lose(&mut s, 1);
        lose(&mut s, 2);
        s.step(&[]);
        assert_eq!(end_of(&s), Some((None, Surrender, 1)));
        assert_eq!(s.outcome().unwrap().standing, [0, 0]);
    }

    #[test]
    fn a_surrender_comes_before_the_wipe_out() {
        let mut s = timed(&[BULWARK], &[SKIRMISHERS]);
        lose(&mut s, 2);
        s.step(&[surrender(&s, Seat::West)]);
        assert_eq!(end_of(&s), Some((EAST_WINS, Surrender, 1)));
    }

    #[test]
    fn a_side_wiped_out_on_the_tick_of_the_limit_loses_by_surrender() {
        let mut s = timed(&[BULWARK], &[SKIRMISHERS]);
        run_to(&mut s, LIMIT - 1);
        lose(&mut s, 2);
        s.step(&[]);
        assert_eq!(end_of(&s), Some((WEST_WINS, Surrender, LIMIT)));
    }

    #[test]
    fn a_surrender_on_the_tick_of_the_limit_comes_before_time() {
        let mut s = timed(&[BULWARK], &[SKIRMISHERS]);
        run_to(&mut s, LIMIT - 1);
        s.step(&[surrender(&s, Seat::West)]);
        assert_eq!(end_of(&s), Some((EAST_WINS, Surrender, LIMIT)));
    }

    #[test]
    fn without_an_ending_a_side_with_no_squad_plays_on() {
        let mut s = apart(&[BULWARK], &[SKIRMISHERS], None);
        lose(&mut s, 2);
        run_to(&mut s, LIMIT + 1);
        assert_eq!(s.outcome(), None);
        assert_eq!(s.tick(), LIMIT + 1);
    }

    #[test]
    fn time_is_up_on_the_tick_of_the_limit_and_not_one_before() {
        let mut s = timed(&[BULWARK], &[SKIRMISHERS]);
        run_to(&mut s, LIMIT - 1);
        assert_eq!(s.outcome(), None);
        s.step(&[]);
        assert_eq!(end_of(&s), Some((WEST_WINS, Timeout, LIMIT)));
        assert_eq!(s.tick(), LIMIT);
    }

    #[test]
    fn the_limit_counts_from_the_start_tick() {
        let mut s = sim(Scenario {
            start_tick: 600,
            squads: vec![
                spawn(Seat::West, BULWARK, BELLWETHER.0, 7, 37),
                spawn(Seat::East, SKIRMISHERS, BELLWETHER.0, 67, 37),
            ],
            ending: ends_after_ten_seconds(),
            ..Scenario::default()
        });
        run_to(&mut s, 600 + LIMIT + 50);
        assert_eq!(s.outcome().unwrap().tick, 600 + LIMIT);
    }

    #[test]
    fn when_time_is_up_the_higher_standing_wins_and_equal_standing_is_a_draw() {
        for (west, east, winner, standing) in [
            (BULWARK, SKIRMISHERS, WEST_WINS, [130, 110]),
            (SHIELDLINE, "Stormlance Team", WEST_WINS, [110, 105]),
            (SHIELDLINE, "Undertow Divers", EAST_WINS, [110, 115]),
            (SHIELDLINE, SKIRMISHERS, None, [110, 110]),
        ] {
            let mut s = timed(&[west], &[east]);
            run_to(&mut s, LIMIT);
            assert_eq!(end_of(&s), Some((winner, Timeout, LIMIT)));
            assert_eq!(s.outcome().unwrap().standing, standing);
        }
    }

    #[test]
    fn a_lost_squad_no_longer_stands() {
        let mut s = timed(&[BULWARK], &[SKIRMISHERS, SALVAGE]);
        assert_eq!((s.standing(Seat::West), s.standing(Seat::East)), (130, 210));
        run_to(&mut s, 5);
        lose(&mut s, 3);
        assert_eq!(s.standing(Seat::East), 110);
        run_to(&mut s, LIMIT);
        assert_eq!(end_of(&s), Some((WEST_WINS, Timeout, LIMIT)));
        assert_eq!(s.outcome().unwrap().standing, [130, 110]);
    }

    #[test]
    fn nothing_changes_after_the_end() {
        let mut s = timed(&[BULWARK], &[SKIRMISHERS]);
        s.step(&[surrender(&s, Seat::West)]);
        let end = (s.tick(), s.state_hash(), s.outcome().copied());
        let orders = [
            Action::Move {
                squads: vec![SquadId(1)],
                to: Dest {
                    island: BELLWETHER,
                    layer: Layer::Deck,
                    cell: Cell { col: 30, row: 37 },
                },
                attack: true,
            },
            Action::Hold {
                squads: vec![SquadId(1)],
            },
            Action::Stop {
                squads: vec![SquadId(1)],
            },
            Action::Surrender,
        ];
        let commands: Vec<Command> = orders
            .iter()
            .map(|action| Command {
                tick: s.tick(),
                seat: Seat::West,
                action: action.clone(),
            })
            .collect();
        for _ in 0..10 {
            s.step(&commands);
            assert!(s.events().is_empty());
        }
        assert_eq!((s.tick(), s.state_hash(), s.outcome().copied()), end);
        for action in &orders {
            assert_eq!(s.check(Seat::West, action), Err(Refusal::MatchOver));
        }
        assert_eq!(
            s.check(Seat::East, &Action::Surrender),
            Err(Refusal::MatchOver)
        );
    }

    #[test]
    fn the_bellwether_clash_is_the_plateau_firefight_with_an_ending() {
        let load = |text| ron::from_str::<Scenario>(text).unwrap();
        let clash = load(include_str!("../../../data/scenarios/bellwether_clash.ron"));
        let firefight = load(include_str!(
            "../../../data/scenarios/plateau_firefight.ron"
        ));
        assert_eq!(clash.squads, firefight.squads);
        assert_eq!(clash.ending, Some(Ending { time_limit_s: 900 }));
        assert_eq!(clash.aether, Some([0, 0]));
        for seat in Seat::BOTH {
            assert!(
                clash
                    .squads
                    .iter()
                    .any(|squad| squad.seat == seat && squad.at.island == BELLWETHER)
            );
        }
        assert!(
            clash
                .squads
                .iter()
                .all(|squad| squad.at.island == BELLWETHER)
        );
        let mut s = sim(clash);
        s.step(&[]);
        assert_eq!(s.outcome(), None);
        assert_eq!(s.player(Seat::West).aether, 0);
    }

    #[test]
    fn the_kit_stops_at_the_end_instead_of_looping() {
        let mut s = timed(&[BULWARK], &[SKIRMISHERS]);
        run_to(&mut s, LIMIT * 3);
        assert_eq!(s.tick(), LIMIT);
        assert_eq!(step_on(&mut s, LIMIT * 3), []);
        assert_eq!(run(&mut s, &[], LIMIT * 3), []);
        assert_eq!(s.tick(), LIMIT);
    }
}
