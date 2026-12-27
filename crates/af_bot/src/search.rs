//! The search of a field on which no enemy is seen.

use af_sim::{Dest, Len, Order, Pos2, Seat, Sim, SquadId, grid::Grid};

use crate::{
    orders::{Field, Member, Wish, distance, half_size, length},
    rules::BotRules,
};

/// The far side of the island first, mirrored from where the squads started, then a fixed
/// round of points over the deck.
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
    /// too far ahead of the slowest stand until it has caught up. A squad that `reaches` says
    /// cannot get there is not waited for.
    pub(crate) fn wishes(
        &mut self,
        sim: &Sim,
        field: Field,
        party: &[Member<'_>],
        rules: &BotRules,
        reaches: impl Fn(SquadId, Dest) -> bool,
    ) -> Vec<Wish> {
        let arrived_within = length(rules.arrived_within_m);
        let (goal, going) = self.leg(sim, field, party, arrived_within, reaches);
        let point = field.grid(sim).centre(goal.cell);
        let slowest = going
            .iter()
            .map(|member| distance(member.pos, point))
            .max()
            .unwrap_or_default();
        party
            .iter()
            .map(|member| {
                // Two limits, so that a squad does not stop and start at every thought.
                let patience = match member.squad.order {
                    Order::Idle | Order::Hold => rules.walk_again_within_m,
                    _ => rules.wait_beyond_m,
                };
                let is_going = going.iter().any(|other| other.squad.id == member.squad.id);
                if is_going && slowest - distance(member.pos, point) > length(patience) {
                    Wish::Stand
                } else {
                    Wish::Walk(goal)
                }
            })
            .collect()
    }

    /// Where the search makes for now and the squads that can get there. A point all of those
    /// have reached is done with, and one that none can reach is passed over.
    fn leg<'a>(
        &mut self,
        sim: &Sim,
        field: Field,
        party: &[Member<'a>],
        arrived_within: Len,
        reaches: impl Fn(SquadId, Dest) -> bool,
    ) -> (Dest, Vec<Member<'a>>) {
        let able = |goal: Dest| -> Vec<Member<'a>> {
            party
                .iter()
                .copied()
                .filter(|member| reaches(member.squad.id, goal))
                .collect()
        };
        let mut goal = field.dest(sim, self.point());
        let point = field.grid(sim).centre(goal.cell);
        let mut going = able(goal);
        let arrived = |member: &Member<'_>| member.pos.dist2(point) <= arrived_within.pow(2);
        if !going.is_empty() && going.iter().all(arrived) {
            self.reached += 1;
            goal = field.dest(sim, self.point());
            going = able(goal);
        }
        // One whole round is enough to know there is no point any of them can reach.
        for _ in 0..self.round.len() {
            if !going.is_empty() {
                break;
            }
            self.reached += 1;
            goal = field.dest(sim, self.point());
            going = able(goal);
        }
        (goal, going)
    }

    fn point(&self) -> Pos2 {
        match self.reached.checked_sub(1) {
            None => self.far_side,
            Some(step) => self.round[step % self.round.len()],
        }
    }
}

/// Points no further apart than `spacing`, row by row and to and fro, so that each is next to
/// the one before it.
pub(crate) fn search_points(grid: &Grid, spacing: Len) -> Vec<Pos2> {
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

#[cfg(test)]
mod tests {
    use af_sim::{
        Cell, Layer, Place,
        testkit::{BELLWETHER, staged},
    };

    use super::*;

    const DECK: Field = Field {
        island: BELLWETHER,
        layer: Layer::Deck,
    };

    /// The wishes of the first thought of two West squads, the second far behind the first.
    fn first_wishes(reaches: impl Fn(SquadId, Dest) -> bool) -> Vec<Wish> {
        let bulwark = |col| {
            (
                Seat::West,
                "Bulwark Squad",
                BELLWETHER,
                Layer::Deck,
                col,
                37,
            )
        };
        let (sim, _) = staged(&[bulwark(30), bulwark(3)]);
        let party: Vec<_> = sim
            .squads()
            .map(|squad| match squad.place {
                Place::Ground { pos, .. } => Member { squad, pos },
                other => panic!("not on the ground: {other:?}"),
            })
            .collect();
        let rules = BotRules::builtin().expect("data/bot.ron");
        Search::new(&sim, DECK, Seat::West, &party, &rules)
            .wishes(&sim, DECK, &party, &rules, reaches)
    }

    fn walk(col: u16, row: u16) -> Wish {
        Wish::Walk(Dest {
            island: BELLWETHER,
            layer: Layer::Deck,
            cell: Cell { col, row },
        })
    }

    #[test]
    fn each_candidate_is_checked_once_per_squad() {
        for (skip_first, expected) in [(false, 2), (true, 4)] {
            let calls = std::cell::Cell::new(0);
            first_wishes(|_, to| {
                calls.set(calls.get() + 1);
                !skip_first || to.cell != (Cell { col: 57, row: 37 })
            });
            assert_eq!(calls.get(), expected);
        }
    }

    #[test]
    fn a_goal_nobody_can_reach_is_passed_over() {
        let far_side = Cell { col: 57, row: 37 };

        let wishes = first_wishes(|_, to| to.cell != far_side);

        // From the first point of the round the second squad is the nearer, by 13 m.
        assert_eq!(wishes, [walk(9, 9), Wish::Stand]);
    }

    #[test]
    fn a_squad_that_cannot_get_there_is_not_waited_for() {
        assert_eq!(first_wishes(|_, _| true), [Wish::Stand, walk(57, 37)]);
        assert_eq!(
            first_wishes(|squad, _| squad != SquadId(2)),
            [walk(57, 37), walk(57, 37)]
        );
    }
}
