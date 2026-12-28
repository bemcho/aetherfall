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
        let (goal, distances) = self.leg(sim, field, party, arrived_within, reaches);
        let slowest = distances
            .iter()
            .flatten()
            .copied()
            .max()
            .unwrap_or_default();
        party
            .iter()
            .zip(distances)
            .map(|(member, distance_left)| {
                // Two limits, so that a squad does not stop and start at every thought.
                let patience = match member.squad.order {
                    Order::Idle | Order::Hold => rules.walk_again_within_m,
                    _ => rules.wait_beyond_m,
                };
                if distance_left.is_some_and(|left| slowest - left > length(patience)) {
                    Wish::Stand
                } else {
                    Wish::Walk(goal)
                }
            })
            .collect()
    }

    /// Keep one distance per squad in party order, with None for an unreachable goal.
    fn leg(
        &mut self,
        sim: &Sim,
        field: Field,
        party: &[Member<'_>],
        arrived_within: Len,
        reaches: impl Fn(SquadId, Dest) -> bool,
    ) -> (Dest, Vec<Option<Len>>) {
        let mut distances = Vec::with_capacity(party.len());
        let measure =
            |goal: Dest, distances: &mut Vec<Option<Len>>| {
                let point = field.grid(sim).centre(goal.cell);
                distances.clear();
                distances.extend(party.iter().map(|member| {
                    reaches(member.squad.id, goal).then(|| distance(member.pos, point))
                }));
            };
        let mut goal = field.dest(sim, self.point());
        let point = field.grid(sim).centre(goal.cell);
        measure(goal, &mut distances);
        // Use the unrounded squared distance for arrival, as for the original search.
        if distances.iter().any(Option::is_some)
            && party.iter().zip(&distances).all(|(member, left)| {
                left.is_none() || member.pos.dist2(point) <= arrived_within.pow(2)
            })
        {
            self.reached += 1;
            goal = field.dest(sim, self.point());
            measure(goal, &mut distances);
        }
        // After the special far-side goal, a full turn ends back at the first
        // rejected point. Advance the cursor as usual but do not validate it twice.
        let first = goal;
        let on_round = self.reached > 0;
        for step in 1..=self.round.len() {
            if distances.iter().any(Option::is_some) {
                break;
            }
            self.reached += 1;
            if on_round && step == self.round.len() {
                return (first, distances);
            }
            goal = field.dest(sim, self.point());
            measure(goal, &mut distances);
        }
        (goal, distances)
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
    fn an_unreachable_round_keeps_its_cursor_but_checks_each_stop_once() {
        let (sim, _) = staged(&[(Seat::West, "Bulwark Squad", BELLWETHER, Layer::Deck, 3, 37)]);
        let squad = sim.squads().next().unwrap();
        let Place::Ground { pos, .. } = squad.place else {
            panic!("on deck")
        };
        let party = [Member { squad, pos }];
        let rules = BotRules::builtin().unwrap();
        let mut search = Search::new(&sim, DECK, Seat::West, &party, &rules);
        search.reached = 1;
        let start = DECK.dest(&sim, search.point());
        let calls = std::cell::Cell::new(0);
        let wishes = search.wishes(&sim, DECK, &party, &rules, |_, _| {
            calls.set(calls.get() + 1);
            false
        });
        assert_eq!(calls.get(), search.round.len());
        assert_eq!(search.reached, 1 + search.round.len());
        assert_eq!(wishes, [Wish::Walk(start)]);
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
