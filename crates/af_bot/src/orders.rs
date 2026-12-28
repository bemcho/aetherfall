//! What the opponent wants of each squad, and the actions that say so.

use af_sim::{
    Action, CELL_LEN, Cell, Dest, IslandId, Layer, Len, Order, Pos2, Sim, Squad, SquadId,
    data::UnitDef,
    grid::{Grid, nearest_walkable},
    isqrt, metres,
};

use crate::{rules::BotRules, search::search_points};

/// One island's deck or underside: squads fight and search only where they stand.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(crate) struct Field {
    pub(crate) island: IslandId,
    pub(crate) layer: Layer,
}

impl Field {
    pub(crate) fn grid(self, sim: &Sim) -> &Grid {
        sim.grid(self.island, self.layer)
    }

    /// The walkable cell nearest `pos`, as somewhere to walk to.
    pub(crate) fn dest(self, sim: &Sim, pos: Pos2) -> Dest {
        Dest {
            island: self.island,
            layer: self.layer,
            cell: walkable_near(self.grid(sim), pos),
        }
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

impl Wish {
    /// The action that asks this of `squads`.
    pub(crate) fn action(self, squads: Vec<SquadId>) -> Action {
        match self {
            Wish::Walk(to) => Action::Move {
                squads,
                to,
                attack: true,
            },
            Wish::Stand => Action::Stop { squads },
        }
    }
}

/// The wishes to be given as orders, one group for each.
pub(crate) struct Orders {
    rules: BotRules,
    groups: Vec<(Wish, Vec<SquadId>)>,
}

impl Orders {
    pub(crate) fn new(rules: &BotRules) -> Orders {
        Orders {
            rules: *rules,
            groups: Vec::new(),
        }
    }

    /// Asks `wish` of `member`, unless what it already does comes to nearly the same.
    pub(crate) fn add(&mut self, sim: &Sim, member: Member<'_>, wish: Wish) {
        let wanted = match wish {
            Wish::Walk(to) => sim.grid(to.island, to.layer).centre(to.cell),
            Wish::Stand => member.pos,
        };
        if bound_for(sim, member).dist2(wanted) > length(self.rules.reorder_beyond_m).pow(2) {
            self.give(member.squad.id, wish);
        }
    }

    /// Sends `member`, one of the side's squads `own` on `field`, against the nearest of the
    /// `enemies` seen there.
    pub(crate) fn engage(
        &mut self,
        sim: &Sim,
        field: Field,
        member: Member<'_>,
        own: &[Member<'_>],
        enemies: &[Member<'_>],
    ) {
        let Some(nearest) = enemies
            .iter()
            .min_by_key(|enemy| (member.pos.dist2(enemy.pos), enemy.squad.id))
        else {
            return;
        };
        if sim.data().unit(member.squad.unit).weapon.min_range_m == 0 {
            self.add(sim, member, Wish::Walk(field.dest(sim, nearest.pos)));
        } else if let Some(spot) =
            new_firing_spot(sim, field, member, own, nearest.pos, &self.rules)
        {
            // However near: a few metres can be what lets it fire.
            self.give(member.squad.id, Wish::Walk(spot));
        }
    }

    fn give(&mut self, squad: SquadId, wish: Wish) {
        match self.groups.iter_mut().find(|(other, _)| *other == wish) {
            Some((_, squads)) => squads.push(squad),
            None => self.groups.push((wish, vec![squad])),
        }
    }

    /// One action for each wish, without the squads `accepts` refuses it for, and how many
    /// those were.
    pub(crate) fn into_accepted(self, accepts: impl Fn(&Action) -> bool) -> (Vec<Action>, u32) {
        let mut actions = Vec::with_capacity(self.groups.len());
        let mut left_out = 0;
        for (wish, squads) in self.groups {
            let mut action = wish.action(squads);
            if accepts(&action) {
                actions.push(action);
                continue;
            }
            let squads = match &mut action {
                Action::Move { squads, .. } | Action::Stop { squads } => squads,
                _ => unreachable!("a wish only moves or stops squads"),
            };
            if squads.len() == 1 {
                left_out += 1;
                continue;
            }
            let asked = squads.len();
            squads.retain(|&squad| accepts(&wish.action(vec![squad])));
            left_out += asked - squads.len();
            if !squads.is_empty() {
                actions.push(action);
            }
        }
        (actions, u32::try_from(left_out).unwrap_or(u32::MAX))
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

/// The cell to send a weapon with a minimum range to so that it can hit `enemy`, or `None` to
/// leave its order: it can hit it from where it is bound for, or has the best there is.
fn new_firing_spot(
    sim: &Sim,
    field: Field,
    member: Member<'_>,
    own: &[Member<'_>],
    enemy: Pos2,
    rules: &BotRules,
) -> Option<Dest> {
    let unit = sim.data().unit(member.squad.unit);
    let bound = bound_for(sim, member);
    if hits_from(unit, bound, enemy) {
        return None;
    }
    let spot = firing_spot(field.grid(sim), unit, member.pos, enemy, rules)?;
    // The simulation sends a squad to a cell beside one that another holds: ordering it onto
    // the held one again would only move it from cell to cell.
    let beside_it = bound.dist2(spot) <= length(rules.reorder_beyond_m).pow(2);
    let held = own.iter().any(|&other| {
        other.squad.id != member.squad.id && (other.pos == spot || bound_for(sim, other) == spot)
    });
    (!(beside_it && held)).then(|| field.dest(sim, spot))
}

/// Whether a squad of `unit` at `from` could hit one at `target`: not too near for its weapon,
/// and within its range and sight.
fn hits_from(unit: &UnitDef, from: Pos2, target: Pos2) -> bool {
    let minimum = metres(i64::from(unit.weapon.min_range_m));
    let reach = metres(i64::from(unit.weapon.range_m.min(unit.sight_m)));
    (minimum.pow(2)..=reach.pow(2)).contains(&from.dist2(target))
}

/// Where a weapon with a minimum range standing at `from` should stand to hit `enemy`.
fn firing_spot(
    grid: &Grid,
    unit: &UnitDef,
    from: Pos2,
    enemy: Pos2,
    rules: &BotRules,
) -> Option<Pos2> {
    let minimum = metres(i64::from(unit.weapon.min_range_m));
    let reach = metres(i64::from(unit.weapon.range_m.min(unit.sight_m)));
    let standoff = (minimum + length(rules.standoff_beyond_minimum_m)).min(reach);
    let straight = snapped(grid, towards(enemy, from, standoff));
    if hits_from(unit, straight, enemy) {
        return Some(straight);
    }
    // The deck's edge is in the way: make for a search point it can fire from, one that keeps
    // the standoff before a nearer one that does not.
    search_points(grid, length(rules.search_spacing_m))
        .into_iter()
        .map(|point| snapped(grid, point))
        .filter(|&point| hits_from(unit, point, enemy))
        .min_by_key(|point| (point.dist2(enemy) < standoff.pow(2), point.dist2(from)))
}

/// Where a walk to `point` ends.
fn snapped(grid: &Grid, point: Pos2) -> Pos2 {
    grid.centre(walkable_near(grid, point))
}

pub(crate) fn length(metres_of_rule: u32) -> Len {
    metres(i64::from(metres_of_rule))
}

pub(crate) fn distance(a: Pos2, b: Pos2) -> Len {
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
pub(crate) fn half_size(grid: &Grid) -> Pos2 {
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
    nearest_walkable(grid, pos).unwrap_or_else(|| {
        grid.cell_at(pos)
            .expect("a position on the deck has a cell")
    })
}

#[cfg(test)]
mod tests {
    use af_sim::{
        Place, Seat,
        testkit::{BELLWETHER, staged},
    };

    use super::*;

    const DECK: Field = Field {
        island: BELLWETHER,
        layer: Layer::Deck,
    };

    fn rules() -> BotRules {
        BotRules::builtin().expect("data/bot.ron")
    }

    fn members(sim: &Sim) -> Vec<Member<'_>> {
        sim.squads()
            .map(|squad| match squad.place {
                Place::Ground { pos, .. } => Member { squad, pos },
                other => panic!("not on the ground: {other:?}"),
            })
            .collect()
    }

    #[test]
    fn a_rejected_single_order_is_only_checked_once() {
        let mut orders = Orders::new(&rules());
        orders.give(SquadId(1), Wish::Stand);
        let calls = std::cell::Cell::new(0);
        let (actions, withheld) = orders.into_accepted(|_| {
            calls.set(calls.get() + 1);
            false
        });
        assert_eq!(calls.get(), 1);
        assert_eq!(withheld, 1);
        assert!(actions.is_empty());
    }

    #[test]
    fn a_squad_that_cannot_get_there_is_left_out_and_the_others_still_go() {
        let mut orders = Orders::new(&rules());
        for id in [1, 2, 3] {
            orders.give(SquadId(id), Wish::Stand);
        }

        let (actions, left_out) = orders.into_accepted(
            |action| matches!(action, Action::Stop { squads } if !squads.contains(&SquadId(2))),
        );

        assert_eq!(actions, [Wish::Stand.action(vec![SquadId(1), SquadId(3)])]);
        assert_eq!(left_out, 1);
    }

    /// The mortar at (1, 37) is 38 m from the crew, with its firing spot (0, 37) beside it.
    #[test]
    fn a_mortar_beside_a_spot_another_squad_holds_is_not_ordered_again() {
        let mortar = (
            Seat::West,
            "Siege Mortar Team",
            BELLWETHER,
            Layer::Deck,
            1,
            37,
        );
        let holder = (Seat::West, "Bulwark Squad", BELLWETHER, Layer::Deck, 0, 37);
        for (own, expected) in [
            (&[mortar][..], Some(Cell { col: 0, row: 37 })),
            (&[mortar, holder][..], None),
        ] {
            let (sim, _) = staged(own);
            let own = members(&sim);
            let enemy = DECK.grid(&sim).centre(Cell { col: 20, row: 37 });

            let spot = new_firing_spot(&sim, DECK, own[0], &own, enemy, &rules());

            assert_eq!(spot.map(|to| to.cell), expected);
        }
    }
}
