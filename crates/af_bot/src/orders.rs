//! What the opponent wants of each squad, and the actions that say so.

use af_sim::{
    Action, CELL_LEN, Cell, Dest, IslandId, Layer, Len, Order, Pos2, Seat, Sim, Squad, SquadId,
    data::UnitDef, grid::Grid, isqrt, metres,
};

use crate::rules::BotRules;

/// One island's deck or underside: squads fight and search only where they stand.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(crate) struct Field {
    pub(crate) island: IslandId,
    pub(crate) layer: Layer,
}

impl Field {
    fn grid(self, sim: &Sim) -> &Grid {
        sim.grid(self.island, self.layer)
    }

    /// The order to walk to the walkable cell nearest `pos`.
    fn walk_to(self, sim: &Sim, pos: Pos2) -> Wish {
        Wish::Walk(Dest {
            island: self.island,
            layer: self.layer,
            cell: walkable_near(self.grid(sim), pos),
        })
    }
}

/// A living squad and where it stands on its field.
#[derive(Clone, Copy)]
pub(crate) struct Member<'a> {
    pub(crate) squad: &'a Squad,
    pub(crate) pos: Pos2,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Wish {
    /// Attack-move there.
    Walk(Dest),
    Stand,
}

/// The wishes that differ from what their squads already do, one group for each.
pub(crate) struct Orders {
    reorder_beyond: Len,
    groups: Vec<(Wish, Vec<SquadId>)>,
}

impl Orders {
    pub(crate) fn new(rules: &BotRules) -> Orders {
        Orders {
            reorder_beyond: length(rules.reorder_beyond_m),
            groups: Vec::new(),
        }
    }

    pub(crate) fn add(&mut self, sim: &Sim, member: Member<'_>, wish: Wish) {
        let wanted = match wish {
            Wish::Walk(to) => sim.grid(to.island, to.layer).centre(to.cell),
            Wish::Stand => member.pos,
        };
        if bound_for(sim, member).dist2(wanted) <= self.reorder_beyond.pow(2) {
            return;
        }
        let id = member.squad.id;
        match self.groups.iter_mut().find(|(other, _)| *other == wish) {
            Some((_, squads)) => squads.push(id),
            None => self.groups.push((wish, vec![id])),
        }
    }

    pub(crate) fn into_actions(self) -> impl Iterator<Item = Action> {
        self.groups.into_iter().map(|(wish, squads)| match wish {
            Wish::Walk(to) => Action::Move {
                squads,
                to,
                attack: true,
            },
            Wish::Stand => Action::Stop { squads },
        })
    }
}

/// Where the squad's present order takes it.
fn bound_for(sim: &Sim, member: Member<'_>) -> Pos2 {
    match member.squad.order {
        Order::Move { to } | Order::AttackMove { to } => {
            sim.grid(to.island, to.layer).centre(to.cell)
        }
        Order::Idle | Order::Hold | Order::Attack { .. } => member.pos,
    }
}

/// What a squad should do about the nearest of the enemies its side sees on its field, or
/// `None` to leave it to what it does.
pub(crate) fn against(
    sim: &Sim,
    field: Field,
    member: Member<'_>,
    enemies: &[Member<'_>],
    rules: &BotRules,
) -> Option<Wish> {
    let nearest = enemies
        .iter()
        .min_by_key(|enemy| (member.pos.dist2(enemy.pos), enemy.squad.id))?;
    let unit = sim.data().unit(member.squad.unit);
    let goal = if unit.weapon.min_range_m == 0 {
        nearest.pos
    } else {
        firing_spot(field.grid(sim), unit, member.pos, nearest.pos, rules)?
    };
    Some(field.walk_to(sim, goal))
}

/// Where a weapon with a minimum range should go to hit `enemy`: nowhere when it can hit it
/// from where it is, and never into its own dead zone.
fn firing_spot(
    grid: &Grid,
    unit: &UnitDef,
    from: Pos2,
    enemy: Pos2,
    rules: &BotRules,
) -> Option<Pos2> {
    let minimum = metres(i64::from(unit.weapon.min_range_m));
    let reach = metres(i64::from(unit.weapon.range_m.min(unit.sight_m)));
    if (minimum.pow(2)..=reach.pow(2)).contains(&from.dist2(enemy)) {
        return None;
    }
    let standoff = (minimum + length(rules.standoff_beyond_minimum_m)).min(reach);
    let straight = snapped(grid, towards(enemy, from, standoff));
    if straight.dist2(enemy) >= minimum.pow(2) {
        return Some(straight);
    }
    // The deck's edge is in the way: make for the nearest search point that is far enough.
    search_points(grid, length(rules.search_spacing_m))
        .into_iter()
        .map(|point| snapped(grid, point))
        .filter(|point| point.dist2(enemy) >= standoff.pow(2))
        .min_by_key(|point| point.dist2(from))
}

/// The search of one field while no enemy is seen on it: the far side of the island first,
/// mirrored from where the squads started, then a fixed round of points over the deck.
pub(crate) struct Search {
    far_side: Pos2,
    round: Vec<Pos2>,
    reached: usize,
}

impl Search {
    pub(crate) fn new(
        sim: &Sim,
        field: Field,
        seat: Seat,
        starters: &[Member<'_>],
        rules: &BotRules,
    ) -> Search {
        let count = i64::try_from(starters.len()).unwrap_or(i64::MAX).max(1);
        let far_side = Pos2 {
            x: -starters.iter().map(|member| member.pos.x).sum::<Len>() / count,
            y: -starters.iter().map(|member| member.pos.y).sum::<Len>() / count,
        };
        let mut round = search_points(field.grid(sim), length(rules.search_spacing_m));
        // The seats walk the round opposite ways, so two searching sides cannot circle for ever.
        if seat == Seat::East {
            round.reverse();
        }
        Search {
            far_side,
            round,
            reached: 0,
        }
    }

    /// One wish for each squad of `party`, in its order: all make for the same point, and those
    /// too far ahead of the slowest stand until it has caught up.
    pub(crate) fn wishes(
        &mut self,
        sim: &Sim,
        field: Field,
        party: &[Member<'_>],
        rules: &BotRules,
    ) -> Vec<Wish> {
        let grid = field.grid(sim);
        self.move_on_when_all_arrived(grid, party, length(rules.arrived_within_m));
        let goal = snapped(grid, self.point());
        let walk = field.walk_to(sim, goal);
        let remaining: Vec<Len> = party
            .iter()
            .map(|member| distance(member.pos, goal))
            .collect();
        let slowest = remaining.iter().copied().max().unwrap_or_default();
        party
            .iter()
            .zip(remaining)
            .map(|(member, to_go)| {
                // Two limits, so that a squad does not stop and start at every thought.
                let patience = match member.squad.order {
                    Order::Idle | Order::Hold => rules.walk_again_within_m,
                    _ => rules.wait_beyond_m,
                };
                if slowest - to_go > length(patience) {
                    Wish::Stand
                } else {
                    walk
                }
            })
            .collect()
    }

    fn move_on_when_all_arrived(&mut self, grid: &Grid, party: &[Member<'_>], arrived_within: Len) {
        let goal = snapped(grid, self.point());
        let arrived = |member: &Member<'_>| member.pos.dist2(goal) <= arrived_within.pow(2);
        if !party.is_empty() && party.iter().all(arrived) {
            self.reached += 1;
        }
    }

    fn point(&self) -> Pos2 {
        match self.reached.checked_sub(1) {
            None => self.far_side,
            Some(step) => self.round[step % self.round.len()],
        }
    }
}

/// Where a walk to `point` ends.
fn snapped(grid: &Grid, point: Pos2) -> Pos2 {
    grid.centre(walkable_near(grid, point))
}

fn length(metres_of_rule: u32) -> Len {
    metres(i64::from(metres_of_rule))
}

fn distance(a: Pos2, b: Pos2) -> Len {
    Len::try_from(isqrt(a.dist2(b).unsigned_abs())).unwrap_or(Len::MAX)
}

/// The point `far` from `origin` on the line through `through`.
fn towards(origin: Pos2, through: Pos2, far: Len) -> Pos2 {
    let apart = distance(origin, through).max(1);
    Pos2 {
        x: origin.x + (through.x - origin.x) * far / apart,
        y: origin.y + (through.y - origin.y) * far / apart,
    }
}

/// The distance from an island's centre to its edges.
fn half_size(grid: &Grid) -> Pos2 {
    Pos2 {
        x: Len::from(grid.cols()) * CELL_LEN / 2,
        y: Len::from(grid.rows()) * CELL_LEN / 2,
    }
}

fn on_the_deck(grid: &Grid, pos: Pos2) -> Pos2 {
    let half = half_size(grid);
    Pos2 {
        x: pos.x.clamp(-half.x, half.x),
        y: pos.y.clamp(-half.y, half.y),
    }
}

/// The walkable cell nearest `pos`. Squads resting on cells are not looked at: that would tell
/// the opponent where unseen ones stand.
fn walkable_near(grid: &Grid, pos: Pos2) -> Cell {
    let pos = on_the_deck(grid, pos);
    let under = grid
        .cell_at(pos)
        .expect("a position on the deck has a cell");
    if grid.walkable(under) {
        return under;
    }
    (0..grid.rows())
        .flat_map(|row| (0..grid.cols()).map(move |col| Cell { col, row }))
        .filter(|&cell| grid.walkable(cell))
        .min_by_key(|&cell| (grid.centre(cell).dist2(pos), cell.row, cell.col))
        .unwrap_or(under)
}

/// Points no further apart than `spacing`, row by row and to and fro, so that each is next to
/// the one before it.
fn search_points(grid: &Grid, spacing: Len) -> Vec<Pos2> {
    let half = half_size(grid);
    let strips = |half: Len| ((2 * half + spacing - 1) / spacing).max(1);
    let middle = |half: Len, strip: Len, count: Len| half * (2 * strip + 1) / count - half;
    let (cols, rows) = (strips(half.x), strips(half.y));
    (0..rows)
        .flat_map(|row| {
            (0..cols).map(move |step| {
                let col = if row % 2 == 0 { step } else { cols - 1 - step };
                Pos2 {
                    x: middle(half.x, col, cols),
                    y: middle(half.y, row, rows),
                }
            })
        })
        .collect()
}
