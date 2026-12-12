//! Cell routes and the movement phase.

use std::collections::VecDeque;

use crate::{
    Cell, Dir8, IslandId, Layer, Len, Pos2, Speed, SquadId, Tick,
    data::GameData,
    grid::{Grid, astar, nearest_free},
    mul_pm,
    sim::MatchState,
    speed_from_mps,
    squad::{Dest, Order, Place, Squad},
    step_vector,
};

pub(crate) const PLANS_PER_TICK: usize = 8; // Engineering bound.
pub(crate) const WAIT_RETRY_TICKS: Tick = 20; // Engineering bound (M1 plan A13).

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) struct Route {
    pub(crate) cells: VecDeque<Cell>,
    pub(crate) revision: u32,
    pub(crate) needs_plan: bool,
    wait_until: WaitUntil,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[repr(isize)] // Hash None and Replan like the original Option<Tick>.
enum WaitUntil {
    None = 0,
    Replan(Tick) = 1,
    Displace(Tick) = 2,
}

impl WaitUntil {
    fn pending_deadline(self, tick: Tick) -> Option<Tick> {
        match self {
            Self::Replan(until) | Self::Displace(until) if tick < until => Some(until),
            _ => None,
        }
    }
}

pub(crate) fn resolve_dest(grid: &Grid, squad: SquadId, wanted: Cell) -> Option<Cell> {
    if grid.walkable(wanted) && free_for(grid, squad, wanted) {
        Some(wanted)
    } else {
        nearest_free(grid, wanted)
    }
}

pub(crate) fn plan(state: &MatchState, squad: SquadId, to: Dest) -> Option<(Cell, Route)> {
    let Place::Ground { island, layer, pos } = state.squads.get(&squad)?.place else {
        return None;
    };
    if (island, layer) != (to.island, to.layer) {
        return None;
    }
    let grid = &state.grids[usize::from(island.0)][layer as usize];
    if to.cell.col >= grid.cols() || to.cell.row >= grid.rows() {
        return None;
    }
    let start = state
        .routes
        .get(&squad)
        .and_then(|route| route.cells.front().copied())
        .or_else(|| grid.cell_at(pos))?;
    plan_from(grid, squad, start, pos, to.cell)
}

fn plan_from(
    grid: &Grid,
    squad: SquadId,
    from: Cell,
    pos: Pos2,
    wanted: Cell,
) -> Option<(Cell, Route)> {
    let cell = resolve_dest(grid, squad, wanted)?;
    let mut cells = VecDeque::from(astar(grid, from, cell)?);
    if pos != grid.centre(from) {
        cells.push_front(from);
    }
    Some((
        cell,
        Route {
            cells,
            revision: grid.revision(),
            needs_plan: false,
            wait_until: WaitUntil::None,
        },
    ))
}

pub(crate) fn order_move(state: &mut MatchState, squad: SquadId, mut to: Dest, attack: bool) {
    let Some((cell, route)) = plan(state, squad, to) else {
        return;
    };
    if route.cells.is_empty() {
        return;
    }
    let unit = state.squads.get_mut(&squad).expect("planned squad");
    let Place::Ground { pos, .. } = unit.place else {
        return;
    };
    let grid = &mut state.grids[usize::from(to.island.0)][to.layer as usize];
    if let Some(here) = grid.cell_at(pos)
        && grid.resting(here) == Some(squad)
    {
        grid.set_resting(here, None);
    }
    to.cell = cell;
    unit.target = None;
    unit.order = if attack {
        Order::AttackMove { to }
    } else {
        Order::Move { to }
    };
    state.routes.insert(squad, route);
}

pub(crate) fn order_stop(state: &mut MatchState, squad: SquadId, order: Order) {
    let unit = state.squads.get_mut(&squad).expect("checked squad");
    unit.order = order;
    unit.target = None;
    if let Some(route) = state.routes.get_mut(&squad) {
        route.cells.truncate(1);
    }
}

pub(crate) fn displace(state: &mut MatchState, squad: SquadId) {
    let unit = state.squads.get_mut(&squad).expect("squad with a route");
    let Place::Ground {
        island,
        layer,
        ref mut pos,
    } = unit.place
    else {
        return;
    };
    let grid = &state.grids[usize::from(island.0)][layer as usize];
    let route = state.routes.get_mut(&squad).expect("route to displace");
    if matches!(route.wait_until, WaitUntil::Displace(until) if state.tick < until) {
        return;
    }
    route.needs_plan = true;
    if let Some(free) = grid.cell_at(*pos).and_then(|here| nearest_free(grid, here)) {
        *pos = grid.centre(free);
        route.wait_until = WaitUntil::None;
    } else {
        let retry_at = route
            .wait_until
            .pending_deadline(state.tick)
            .unwrap_or_else(|| state.tick.saturating_add(WAIT_RETRY_TICKS));
        wait_for_retry(route, WaitUntil::Displace(retry_at));
    }
}

pub(crate) fn move_squads(state: &mut MatchState, data: &GameData) {
    for squad in state.squads.values_mut() {
        squad.still_ticks = squad.still_ticks.saturating_add(1);
    }
    let walking = state.routes.keys().copied().collect::<Vec<_>>();
    let mut replans = 0;
    for squad in walking {
        let before = state.squads[&squad].place;
        move_squad(state, data, squad, &mut replans);
        let unit = state.squads.get_mut(&squad).expect("walking squad");
        if unit.place != before {
            unit.still_ticks = 0;
        }
    }
}

fn move_squad(state: &mut MatchState, data: &GameData, squad: SquadId, replans: &mut usize) {
    let Place::Ground { island, layer, pos } = state.squads[&squad].place else {
        return;
    };
    let grid = &state.grids[usize::from(island.0)][layer as usize];
    let here = grid
        .cell_at(pos)
        .expect("ground position is inside the grid");
    let route = state.routes.get_mut(&squad).expect("walking route");
    if route.revision != grid.revision() {
        route.needs_plan |= route.cells.iter().any(|&cell| !grid.walkable(cell));
        route.revision = grid.revision();
    }

    if !grid.walkable(here) {
        displace(state, squad);
        // Displacement is this tick's position update.
        return;
    }
    if route.needs_plan {
        if *replans >= PLANS_PER_TICK || route.wait_until.pending_deadline(state.tick).is_some() {
            return;
        }
        *replans += 1;
        replan(state, squad, island, layer);
    }

    let route = state.routes.get_mut(&squad).expect("walking route");
    if route.needs_plan {
        return;
    }
    let Some(&next) = route.cells.front() else {
        arrive(state, squad, island, layer, here);
        return;
    };
    let grid = &state.grids[usize::from(island.0)][layer as usize];
    if !can_enter(grid, here, next) {
        route.needs_plan = true;
        return;
    }

    let unit = state.squads.get_mut(&squad).expect("walking squad");
    let speed = speed_from_mps(data.unit(unit.unit).speed_mps);
    let speed = if unit.pinned(&data.balance.suppression) {
        mul_pm(i64::from(speed), data.balance.suppression.pinned_speed_pm) as Speed
    } else {
        speed
    };
    if advance(unit, grid.centre(next), speed) {
        route.cells.pop_front();
        if route.cells.is_empty() {
            arrive(state, squad, island, layer, next);
        }
    }
}

fn replan(state: &mut MatchState, squad: SquadId, island: IslandId, layer: Layer) {
    let unit = state.squads.get_mut(&squad).expect("replanning squad");
    let Place::Ground { pos, .. } = unit.place else {
        return;
    };
    let grid = &state.grids[usize::from(island.0)][layer as usize];
    let here = grid
        .cell_at(pos)
        .expect("ground position is inside the grid");
    let goal = match unit.order {
        Order::Idle | Order::Hold | Order::Attack { .. } => here,
        Order::Move { to } | Order::AttackMove { to } => to.cell,
    };
    let route = state.routes.get_mut(&squad).expect("route to replan");
    if let Some((cell, planned)) = plan_from(grid, squad, here, pos, goal) {
        *route = planned;
        match &mut unit.order {
            Order::Idle | Order::Hold | Order::Attack { .. } => {}
            Order::Move { to } | Order::AttackMove { to } => to.cell = cell,
        }
    } else if free_for(grid, squad, here) {
        unit.order = Order::Idle;
        route.cells.clear();
        if pos != grid.centre(here) {
            route.cells.push_back(here);
        }
        route.needs_plan = false;
        route.wait_until = WaitUntil::None;
    } else {
        let retry_at = state.tick.saturating_add(WAIT_RETRY_TICKS);
        wait_for_retry(route, WaitUntil::Replan(retry_at));
    }
}

fn can_enter(grid: &Grid, from: Cell, to: Cell) -> bool {
    grid.walkable(to)
        && (from.col == to.col
            || from.row == to.row
            || (grid.walkable(Cell {
                col: from.col,
                row: to.row,
            }) && grid.walkable(Cell {
                col: to.col,
                row: from.row,
            })))
}

fn advance(squad: &mut Squad, centre: Pos2, speed: Speed) -> bool {
    let Place::Ground { ref mut pos, .. } = squad.place else {
        return false;
    };
    let delta = Pos2 {
        x: centre.x - pos.x,
        y: centre.y - pos.y,
    };
    let Some(dir) = Dir8::ALL.into_iter().find(|dir| {
        let (x, y) = dir.offset();
        (Len::from(x), Len::from(y)) == (delta.x.signum(), delta.y.signum())
    }) else {
        return true;
    };
    let budget = Len::from(speed) + squad.step_carry;
    let v = step_vector(
        dir,
        Speed::try_from(budget).expect("a step budget fits a Speed"),
    );
    let step = v.x.abs().max(v.y.abs());
    let remaining = delta.x.abs().max(delta.y.abs());
    if remaining <= step {
        *pos = centre;
        squad.step_carry = budget * (step - remaining) / step;
        true
    } else {
        pos.x += v.x;
        pos.y += v.y;
        squad.step_carry = 0;
        false
    }
}

fn arrive(state: &mut MatchState, squad: SquadId, island: IslandId, layer: Layer, cell: Cell) {
    let grid = &mut state.grids[usize::from(island.0)][layer as usize];
    if free_for(grid, squad, cell) {
        grid.set_resting(cell, Some(squad));
        let unit = state.squads.get_mut(&squad).expect("arriving squad");
        if matches!(unit.order, Order::Move { .. } | Order::AttackMove { .. }) {
            unit.order = Order::Idle;
        }
        unit.step_carry = 0;
        state.routes.remove(&squad);
    } else {
        state
            .routes
            .get_mut(&squad)
            .expect("arriving route")
            .needs_plan = true;
    }
}

fn free_for(grid: &Grid, squad: SquadId, cell: Cell) -> bool {
    grid.resting(cell).is_none_or(|owner| owner == squad)
}

fn wait_for_retry(route: &mut Route, wait_until: WaitUntil) {
    route.cells.clear();
    route.needs_plan = true;
    route.wait_until = wait_until;
}

#[cfg(test)]
mod tests {
    #[test]
    fn still_ticks_count_the_ticks_since_the_position_last_changed() {
        use crate::testkit::{self, BELLWETHER};
        let (mut sim, ids) =
            testkit::staged(&[(Seat::West, BULWARK, BELLWETHER, Layer::Deck, 10, 37)]);
        let id = ids[0];
        testkit::run(&mut sim, &[], 9);
        assert_eq!(sim.squad(id).unwrap().still_ticks, 10);
        let goal = dest(BELLWETHER, 13, 37);
        let orders = [command(11, Seat::West, &ids, goal)];
        for _ in 10..=40 {
            let before = pos(&sim, id);
            sim.step(&orders);
            if pos(&sim, id) != before {
                assert_eq!(sim.squad(id).unwrap().still_ticks, 0);
            }
        }
        assert_eq!(pos(&sim, id), centre(&sim, goal));
        testkit::run(&mut sim, &[], 47);
        assert_eq!(sim.squad(id).unwrap().still_ticks, 7);
    }
    use std::collections::BTreeMap;

    use super::*;
    use crate::{
        Action, CellRect, Command, IslandId, Layer, Order, Place, Pos2, Refusal, Seat, Sim,
        SimEvent, metres,
        trace::{MatchSetup, Scenario, SquadSpawn},
    };

    const STILLHOLD: IslandId = IslandId(0);
    const VIGIL: IslandId = IslandId(2);
    const LOWBELL: IslandId = IslandId(5);
    const FIRST: SquadId = SquadId(1);
    const SECOND: SquadId = SquadId(2);
    const BULWARK: &str = "Bulwark Squad";

    fn skeleton() -> Sim {
        let scenario = ron::from_str(include_str!("../../../data/scenarios/skeleton.ron")).unwrap();
        Sim::new(GameData::builtin(), &MatchSetup { seed: 1, scenario }).unwrap()
    }

    fn staged(island: IslandId, seat: Seat, unit: &str, cells: &[(u16, u16)]) -> Sim {
        let squads = cells
            .iter()
            .map(|&(col, row)| SquadSpawn {
                seat,
                unit: unit.to_owned(),
                at: dest(island, col, row),
            })
            .collect();
        Sim::new(
            GameData::builtin(),
            &MatchSetup {
                seed: 1,
                scenario: Scenario {
                    squads,
                    ..Scenario::default()
                },
            },
        )
        .unwrap()
    }

    fn dest(island: IslandId, col: u16, row: u16) -> Dest {
        Dest {
            island,
            layer: Layer::Deck,
            cell: Cell { col, row },
        }
    }

    fn east(tick: Tick) -> Command {
        command(tick, Seat::West, &[FIRST], dest(STILLHOLD, 74, 64))
    }

    fn command(tick: Tick, seat: Seat, squads: &[SquadId], to: Dest) -> Command {
        Command {
            tick,
            seat,
            action: Action::Move {
                squads: squads.to_vec(),
                to,
                attack: false,
            },
        }
    }

    fn stop(tick: Tick) -> Command {
        Command {
            tick,
            seat: Seat::West,
            action: Action::Stop {
                squads: vec![FIRST],
            },
        }
    }

    fn run(sim: &mut Sim, commands: &[Command], until: Tick) {
        while sim.tick() < until {
            sim.step(commands);
            check_resting_cells(sim);
        }
    }

    fn pos(sim: &Sim, id: SquadId) -> Pos2 {
        let Place::Ground { pos, .. } = sim.squad(id).unwrap().place else {
            panic!("expected a ground squad");
        };
        pos
    }

    fn order(sim: &Sim, id: SquadId) -> Order {
        sim.squad(id).unwrap().order
    }

    fn centre(sim: &Sim, to: Dest) -> Pos2 {
        sim.grid(to.island, to.layer).centre(to.cell)
    }

    fn assert_at_rest(sim: &Sim, id: SquadId, to: Dest) {
        assert_eq!(pos(sim, id), centre(sim, to));
        assert_eq!(order(sim, id), Order::Idle);
        assert_eq!(sim.squad(id).unwrap().step_carry, 0);
        assert_eq!(sim.grid(to.island, to.layer).resting(to.cell), Some(id));
        assert!(!sim.state.routes.contains_key(&id));
    }

    fn check_resting_cells(sim: &Sim) {
        let mut occupied = BTreeMap::new();
        for squad in sim
            .squads()
            .filter(|squad| !sim.state.routes.contains_key(&squad.id))
        {
            let Place::Ground { island, layer, pos } = squad.place else {
                continue;
            };
            let grid = sim.grid(island, layer);
            let cell = grid.cell_at(pos).unwrap();
            assert_eq!(occupied.insert((island, layer, cell), squad.id), None);
            assert_eq!(grid.centre(cell), pos);
            assert_eq!(grid.resting(cell), Some(squad.id));
        }
        for island in sim.islands() {
            for layer in [Layer::Deck, Layer::Underside] {
                for (cell, id) in sim.grid(island.id, layer).resting_cells() {
                    assert_eq!(
                        occupied.get(&(island.id, layer, cell)),
                        Some(&id),
                        "{id:?} has a stale resting entry at {:?} {layer:?} {cell:?}",
                        island.id
                    );
                }
            }
        }
    }

    fn block(sim: &mut Sim, at: Dest, cols: u16, rows: u16, blocked: bool) {
        sim.state.grids[usize::from(at.island.0)][at.layer as usize].set_blocked(
            CellRect {
                min: at.cell,
                cols,
                rows,
            },
            blocked,
        );
    }

    #[test]
    fn a_bulwark_squad_walks_ten_cells_east_in_100_ticks() {
        let mut sim = skeleton();
        let to = dest(STILLHOLD, 74, 64);
        run(&mut sim, &[east(1)], 100);
        assert_eq!(pos(&sim, FIRST).x, metres(-1) + 99 * 2_000); // L2835
        assert_eq!(order(&sim, FIRST), Order::Move { to });
        let grid = sim.grid(STILLHOLD, Layer::Deck);
        assert_eq!(grid.resting(Cell { col: 64, row: 64 }), None);
        assert_eq!(grid.resting(to.cell), None);
        run(&mut sim, &[], 101);
        assert_at_rest(&sim, FIRST, to);
    }

    #[test]
    fn a_diagonal_step_is_707_per_mille_and_the_snap_carries_the_rest() {
        let mut sim = skeleton();
        let to = dest(STILLHOLD, 66, 66);
        let start = centre(&sim, dest(STILLHOLD, 64, 64));
        let next = centre(&sim, dest(STILLHOLD, 65, 65));
        run(&mut sim, &[command(1, Seat::West, &[FIRST], to)], 15);
        assert_eq!(
            pos(&sim, FIRST),
            Pos2 {
                x: start.x + 19_796,
                y: start.y + 19_796
            }
        );
        run(&mut sim, &[], 16);
        assert_eq!(pos(&sim, FIRST), next);
        assert_eq!(sim.squad(FIRST).unwrap().step_carry, 1_711);
        run(&mut sim, &[], 17);
        assert_eq!(
            pos(&sim, FIRST),
            Pos2 {
                x: next.x + 2_623,
                y: next.y + 2_623
            }
        );
        run(&mut sim, &[], 29);
        assert_eq!(order(&sim, FIRST), Order::Move { to });
        run(&mut sim, &[], 30);
        assert_at_rest(&sim, FIRST, to);
    }

    #[test]
    fn a_six_metre_per_second_squad_covers_six_metres_every_second() {
        let mut sim = staged(LOWBELL, Seat::East, "Tideline Skirmishers", &[(64, 64)]);
        let next = centre(&sim, dest(LOWBELL, 65, 64));
        let to = dest(LOWBELL, 67, 64);
        run(&mut sim, &[command(1, Seat::East, &[FIRST], to)], 8);
        assert_eq!(pos(&sim, FIRST), next);
        assert_eq!(sim.squad(FIRST).unwrap().step_carry, 1_000);
        run(&mut sim, &[], 9);
        assert_eq!(
            pos(&sim, FIRST),
            Pos2 {
                x: next.x + 4_000,
                ..next
            }
        );
        run(&mut sim, &[], 20);
        assert_eq!(order(&sim, FIRST), Order::Move { to });
        run(&mut sim, &[], 21);
        assert_at_rest(&sim, FIRST, to);
    }

    #[test]
    fn a_pinned_squad_moves_at_half_speed() {
        let mut sim = staged(LOWBELL, Seat::East, "Tideline Skirmishers", &[(64, 64)]);
        let id = FIRST;
        let tick = sim.tick();
        let unit = sim.state.squads.get_mut(&id).unwrap();
        unit.suppression = 60_000;
        unit.last_fired_on = tick;
        let from = dest(LOWBELL, 64, 64);
        let to = dest(LOWBELL, 67, 64);
        let start = centre(&sim, from);
        order_move(&mut sim.state, id, to, false);

        let data = GameData::builtin();
        move_squads(&mut sim.state, &data);
        assert_eq!(pos(&sim, id).x - start.x, 1_500);
    }

    #[test]
    fn stop_rests_the_squad_on_the_cell_it_is_walking_into() {
        let mut sim = skeleton();
        let to = dest(STILLHOLD, 67, 64);
        run(&mut sim, &[east(1), stop(26)], 27);
        assert_eq!(order(&sim, FIRST), Order::Idle);
        assert_eq!(sim.grid(to.island, to.layer).resting(to.cell), None);
        run(&mut sim, &[], 31);
        assert_at_rest(&sim, FIRST, to);
        run(&mut sim, &[], 100);
        assert_at_rest(&sim, FIRST, to);
    }

    #[test]
    fn stop_on_a_resting_squad_changes_nothing() {
        let mut sim = skeleton();
        let mut twin = skeleton();
        run(&mut sim, &[stop(1)], 2);
        run(&mut twin, &[], 2);
        assert_eq!(sim.state_hash(), twin.state_hash());
    }

    #[test]
    fn a_new_order_starts_from_the_cell_being_entered() {
        let mut sim = skeleton();
        let to = dest(STILLHOLD, 64, 74);
        run(
            &mut sim,
            &[east(1), command(6, Seat::West, &[FIRST], to)],
            11,
        );
        let first = centre(&sim, dest(STILLHOLD, 65, 64));
        assert_eq!(pos(&sim, FIRST), first);
        run(&mut sim, &[], 12);
        let next = pos(&sim, FIRST);
        assert!(next.x < first.x && next.y > first.y, "{next:?}");
        run(&mut sim, &[], 130);
        assert_at_rest(&sim, FIRST, to);
    }

    #[test]
    fn an_order_to_the_cell_it_rests_on_does_nothing() {
        let mut sim = skeleton();
        let to = dest(STILLHOLD, 64, 64);
        run(&mut sim, &[command(1, Seat::West, &[FIRST], to)], 2);
        assert_at_rest(&sim, FIRST, to);
        assert!(sim.events().is_empty());
    }

    #[test]
    fn two_squads_ordered_to_one_cell_rest_on_two_cells() {
        let mut sim = staged(STILLHOLD, Seat::West, BULWARK, &[(60, 64), (60, 66)]);
        let to = dest(STILLHOLD, 70, 64);
        run(
            &mut sim,
            &[command(1, Seat::West, &[FIRST, SECOND], to)],
            150,
        );
        assert_at_rest(&sim, FIRST, to);
        assert_at_rest(&sim, SECOND, dest(STILLHOLD, 70, 63));
    }

    #[test]
    fn moving_squads_pass_through_each_other() {
        let mut sim = staged(STILLHOLD, Seat::West, BULWARK, &[(60, 64), (70, 64)]);
        let east_end = dest(STILLHOLD, 70, 64);
        let west_end = dest(STILLHOLD, 60, 64);
        // Release both starting cells before issuing the swap orders.
        run(
            &mut sim,
            &[
                command(1, Seat::West, &[FIRST], dest(STILLHOLD, 69, 64)),
                command(1, Seat::West, &[SECOND], dest(STILLHOLD, 61, 64)),
                command(2, Seat::West, &[FIRST], east_end),
                command(2, Seat::West, &[SECOND], west_end),
            ],
            51,
        );
        assert_eq!(pos(&sim, FIRST), pos(&sim, SECOND)); // L2869
        run(&mut sim, &[], 101);
        assert_at_rest(&sim, FIRST, east_end);
        assert_at_rest(&sim, SECOND, west_end);
    }

    #[test]
    fn an_order_onto_a_resting_squad_goes_to_the_nearest_free_cell() {
        let mut sim = staged(STILLHOLD, Seat::West, BULWARK, &[(64, 64), (70, 64)]);
        let to = dest(STILLHOLD, 70, 63);
        run(
            &mut sim,
            &[command(1, Seat::West, &[FIRST], dest(STILLHOLD, 70, 64))],
            2,
        );
        assert_eq!(order(&sim, FIRST), Order::Move { to });
        run(&mut sim, &[], 100);
        assert_at_rest(&sim, FIRST, to);
    }

    #[test]
    fn an_order_into_a_blocked_cell_rests_on_the_nearest_free_cell() {
        let mut sim = skeleton();
        let blocked = dest(STILLHOLD, 80, 64);
        block(&mut sim, blocked, 2, 2, true);
        run(&mut sim, &[command(1, Seat::West, &[FIRST], blocked)], 200);
        assert_at_rest(&sim, FIRST, dest(STILLHOLD, 80, 63));
    }

    #[test]
    fn an_order_into_a_walled_off_region_is_refused() {
        let mut sim = skeleton();
        for (col, row, cols, rows) in [
            (99, 99, 3, 1),
            (99, 101, 3, 1),
            (99, 100, 1, 1),
            (101, 100, 1, 1),
        ] {
            block(&mut sim, dest(STILLHOLD, col, row), cols, rows, true);
        }
        run(
            &mut sim,
            &[command(1, Seat::West, &[FIRST], dest(STILLHOLD, 100, 100))],
            2,
        );
        assert_eq!(
            sim.events(),
            &[SimEvent::Refused {
                seat: Seat::West,
                reason: Refusal::Unreachable
            }]
        );
        assert_at_rest(&sim, FIRST, dest(STILLHOLD, 64, 64));
    }

    #[test]
    fn a_cell_blocked_two_steps_ahead_is_walked_around() {
        let mut sim = skeleton();
        run(&mut sim, &[east(1)], 12);
        let blocked = dest(STILLHOLD, 68, 64);
        block(&mut sim, blocked, 1, 1, true);
        while sim.tick() < 140 {
            let next_tick = sim.tick() + 1;
            run(&mut sim, &[], next_tick);
            assert_ne!(
                sim.grid(STILLHOLD, Layer::Deck).cell_at(pos(&sim, FIRST)),
                Some(blocked.cell)
            );
        }
        assert_at_rest(&sim, FIRST, dest(STILLHOLD, 74, 64));
    }

    #[test]
    fn closing_a_diagonal_corner_invalidates_the_step() {
        let mut sim = skeleton();
        let to = dest(STILLHOLD, 65, 65);
        run(&mut sim, &[command(1, Seat::West, &[FIRST], to)], 2);
        let before = pos(&sim, FIRST);
        block(&mut sim, dest(STILLHOLD, 65, 64), 1, 1, true);
        run(&mut sim, &[], 3);
        assert_eq!(pos(&sim, FIRST), before);
        run(&mut sim, &[], 50);
        assert_at_rest(&sim, FIRST, to);
    }

    #[test]
    fn a_cell_blocked_under_a_moving_squad_displaces_it_and_it_replans() {
        let mut sim = skeleton();
        run(&mut sim, &[east(1)], 24);
        block(&mut sim, dest(STILLHOLD, 66, 64), 2, 2, true);
        run(&mut sim, &[], 25);
        assert_eq!(pos(&sim, FIRST), centre(&sim, dest(STILLHOLD, 66, 63)));
        run(&mut sim, &[], 150);
        assert_at_rest(&sim, FIRST, dest(STILLHOLD, 74, 64));
    }

    #[test]
    fn a_blocked_destination_ends_on_the_nearest_free_cell() {
        let mut sim = skeleton();
        run(&mut sim, &[east(1)], 21);
        block(&mut sim, dest(STILLHOLD, 74, 64), 2, 2, true);
        run(&mut sim, &[], 150);
        assert_at_rest(&sim, FIRST, dest(STILLHOLD, 74, 63));
    }

    fn mass_replan() -> (Sim, Vec<Command>) {
        let cells = (60..70).map(|row| (60, row)).collect::<Vec<_>>();
        let sim = staged(STILLHOLD, Seat::West, BULWARK, &cells);
        let commands = (60..70)
            .zip(1..=10)
            .map(|(row, id)| command(1, Seat::West, &[SquadId(id)], dest(STILLHOLD, 74, row)))
            .collect();
        (sim, commands)
    }

    #[test]
    fn more_than_eight_replans_wait_for_the_next_tick() {
        let (mut sim, commands) = mass_replan();
        run(&mut sim, &commands, 5);
        let before = (1..=10)
            .map(|id| pos(&sim, SquadId(id)))
            .collect::<Vec<_>>();
        block(&mut sim, dest(STILLHOLD, 70, 55), 1, 20, true);
        run(&mut sim, &[], 6);
        for (id, before) in (1..=10).map(SquadId).zip(before.iter().copied()) {
            assert_eq!(pos(&sim, id) == before, id.0 > 8, "{id:?}");
            assert_eq!(sim.state.routes[&id].needs_plan, id.0 > 8, "{id:?}");
        }
        run(&mut sim, &[], 7);
        for id in [SquadId(9), SquadId(10)] {
            assert_ne!(pos(&sim, id), before[id.0 as usize - 1]);
            assert!(!sim.state.routes[&id].needs_plan);
        }
        run(&mut sim, &[], 350);
        for (row, id) in (60..70).zip(1..=10) {
            assert_at_rest(&sim, SquadId(id), dest(STILLHOLD, 74, row));
        }
    }

    fn stage_waiting_squads() -> Sim {
        let mut sim = staged(VIGIL, Seat::West, BULWARK, &[(10, 10), (12, 10)]);
        for (col, row, cols, rows) in [
            (0, 0, 30, 10),
            (0, 11, 30, 19),
            (0, 10, 10, 1),
            (13, 10, 17, 1),
        ] {
            block(&mut sim, dest(VIGIL, col, row), cols, rows, true);
        }
        run(
            &mut sim,
            &[command(
                1,
                Seat::West,
                &[FIRST, SECOND],
                dest(VIGIL, 11, 10),
            )],
            7,
        );
        block(&mut sim, dest(VIGIL, 10, 10), 1, 1, true);
        block(&mut sim, dest(VIGIL, 12, 10), 1, 1, true);
        sim
    }

    #[test]
    fn displacement_runs_after_the_replan_budget_is_spent() {
        let (mut sim, commands) = mass_replan();
        run(&mut sim, &commands, 5);
        let tenth = SquadId(10);
        block(&mut sim, dest(STILLHOLD, 70, 55), 1, 20, true);
        block(&mut sim, dest(STILLHOLD, 60, 60), 1, 1, true);
        block(&mut sim, dest(STILLHOLD, 60, 69), 1, 1, true);
        run(&mut sim, &[], 6);
        assert_eq!(pos(&sim, tenth), centre(&sim, dest(STILLHOLD, 60, 68)));
        assert!(sim.state.routes[&tenth].needs_plan);
        assert!(sim.state.routes[&FIRST].needs_plan);
        for id in (2..=9).map(SquadId) {
            assert!(!sim.state.routes[&id].needs_plan, "{id:?}");
        }
        run(&mut sim, &[], 7);
        assert!(!sim.state.routes[&tenth].needs_plan);
    }

    #[test]
    fn displacement_ignores_the_replan_wait_timer() {
        let mut sim = stage_waiting_squads();
        run(&mut sim, &[], 13);
        assert!(matches!(
            sim.state.routes[&SECOND].wait_until,
            WaitUntil::Replan(until) if until > sim.tick()
        ));
        // Clear the resting squad before blocking the cell it shared with the waiter.
        let from = dest(VIGIL, 11, 10);
        let freed = dest(VIGIL, 12, 10);
        sim.state.squads.remove(&FIRST).unwrap();
        sim.state.grids[usize::from(VIGIL.0)][Layer::Deck as usize].set_resting(from.cell, None);
        block(&mut sim, from, 1, 1, true);
        block(&mut sim, freed, 1, 1, false);
        run(&mut sim, &[], 14);
        assert_eq!(pos(&sim, SECOND), centre(&sim, freed));
        assert_eq!(sim.state.routes[&SECOND].wait_until, WaitUntil::None);
    }

    #[test]
    fn a_failed_displacement_keeps_the_pending_replan_deadline() {
        let mut sim = stage_waiting_squads();
        run(&mut sim, &[], 13);
        let WaitUntil::Replan(deadline) = sim.state.routes[&SECOND].wait_until else {
            panic!("expected a pending replan");
        };
        assert!(deadline > sim.tick() + 1);

        let from = dest(VIGIL, 11, 10);
        let freed = dest(VIGIL, 12, 10);
        sim.state.squads.remove(&FIRST).unwrap();
        sim.state.grids[usize::from(VIGIL.0)][Layer::Deck as usize].set_resting(from.cell, None);
        block(&mut sim, from, 1, 1, true);
        sim.step(&[]);
        assert_eq!(pos(&sim, SECOND), centre(&sim, from));
        assert_eq!(
            sim.state.routes[&SECOND].wait_until,
            WaitUntil::Displace(deadline)
        );

        block(&mut sim, freed, 1, 1, false);
        run(&mut sim, &[], deadline);
        assert_eq!(pos(&sim, SECOND), centre(&sim, from));
        sim.step(&[]);
        assert_eq!(pos(&sim, SECOND), centre(&sim, freed));
        assert_eq!(sim.state.routes[&SECOND].wait_until, WaitUntil::None);
    }

    fn stage_blocked_squad() -> (Sim, Dest) {
        let here = dest(VIGIL, 10, 10);
        let mut sim = staged(VIGIL, Seat::West, BULWARK, &[(10, 10)]);
        let to = dest(VIGIL, 12, 10);
        run(&mut sim, &[command(1, Seat::West, &[FIRST], to)], 2);
        let grid = sim.grid(VIGIL, Layer::Deck);
        let (cols, rows) = (grid.cols(), grid.rows());
        block(&mut sim, dest(VIGIL, 0, 0), cols, rows, true);
        (sim, here)
    }

    #[test]
    fn a_blocked_squad_replans_at_the_original_deadline_when_its_cell_reopens() {
        let (mut sim, here) = stage_blocked_squad();
        let deadline = sim.tick() + WAIT_RETRY_TICKS;
        sim.step(&[]);
        assert_eq!(
            sim.state.routes[&FIRST].wait_until,
            WaitUntil::Displace(deadline)
        );

        run(&mut sim, &[], deadline);
        block(&mut sim, here, 1, 1, false);
        sim.step(&[]);
        assert_at_rest(&sim, FIRST, here);
    }

    #[test]
    fn a_failed_displacement_retries_only_when_its_deadline_is_reached() {
        let (mut sim, _) = stage_blocked_squad();
        let deadline = sim.tick() + WAIT_RETRY_TICKS;
        let before = pos(&sim, FIRST);
        let freed = dest(VIGIL, 11, 10);

        run(&mut sim, &[], deadline - 1);
        block(&mut sim, freed, 1, 1, false);
        run(&mut sim, &[], deadline);
        assert_eq!(pos(&sim, FIRST), before);
        assert_eq!(
            sim.state.routes[&FIRST].wait_until,
            WaitUntil::Displace(deadline)
        );

        sim.step(&[]);
        assert_eq!(pos(&sim, FIRST), centre(&sim, freed));
        assert_eq!(sim.state.routes[&FIRST].wait_until, WaitUntil::None);
    }

    #[test]
    fn a_second_failed_displacement_waits_until_its_new_deadline() {
        let (mut sim, _) = stage_blocked_squad();
        let first_retry = sim.tick() + WAIT_RETRY_TICKS;
        let next_retry = first_retry + WAIT_RETRY_TICKS;
        let before = pos(&sim, FIRST);
        let freed = dest(VIGIL, 11, 10);

        run(&mut sim, &[], first_retry);
        assert_eq!(
            sim.state.routes[&FIRST].wait_until,
            WaitUntil::Displace(first_retry)
        );
        sim.step(&[]);
        assert_eq!(pos(&sim, FIRST), before);
        assert_eq!(
            sim.state.routes[&FIRST].wait_until,
            WaitUntil::Displace(next_retry)
        );

        block(&mut sim, freed, 1, 1, false);
        run(&mut sim, &[], next_retry);
        assert_eq!(pos(&sim, FIRST), before);
        assert_eq!(
            sim.state.routes[&FIRST].wait_until,
            WaitUntil::Displace(next_retry)
        );

        sim.step(&[]);
        assert_eq!(pos(&sim, FIRST), centre(&sim, freed));
        assert_eq!(sim.state.routes[&FIRST].wait_until, WaitUntil::None);
    }

    #[test]
    fn a_squad_with_no_free_cell_waits_and_takes_the_first_cell_freed() {
        let mut sim = stage_waiting_squads();
        let to = dest(VIGIL, 11, 10);
        run(&mut sim, &[], 13);
        assert_at_rest(&sim, FIRST, to);
        assert_eq!(pos(&sim, SECOND), centre(&sim, to));
        assert_eq!(order(&sim, SECOND), Order::Move { to });
        assert!(sim.events().is_empty());
        let next_retry = sim.state.routes[&SECOND]
            .wait_until
            .pending_deadline(sim.tick())
            .unwrap();
        run(&mut sim, &[], next_retry);
        assert_eq!(
            sim.state.routes[&SECOND].wait_until,
            WaitUntil::Replan(next_retry)
        );
        run(&mut sim, &[], next_retry + 1);
        assert_eq!(
            sim.state.routes[&SECOND].wait_until,
            WaitUntil::Replan(next_retry + 20)
        );
        assert_eq!(pos(&sim, SECOND), centre(&sim, to));
        let freed = dest(VIGIL, 12, 10);
        block(&mut sim, freed, 1, 1, false);
        run(&mut sim, &[], 61);
        assert_at_rest(&sim, SECOND, freed);
    }

    #[test]
    fn a_squad_never_rests_on_a_taken_cell() {
        let mut sim = staged(STILLHOLD, Seat::West, BULWARK, &[(60, 64), (59, 64)]);
        let vacated = dest(STILLHOLD, 60, 64);
        let ahead = dest(STILLHOLD, 64, 64);
        run(
            &mut sim,
            &[
                command(1, Seat::West, &[FIRST], ahead),
                command(2, Seat::West, &[SECOND], vacated),
            ],
            50,
        );
        assert_at_rest(&sim, FIRST, ahead);
        assert_at_rest(&sim, SECOND, vacated);
    }
}
