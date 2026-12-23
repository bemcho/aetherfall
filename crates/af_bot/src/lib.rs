//! The scripted opponent. It reads the battle as a player of its seat could and gives only
//! the actions a player has. The same battle gives the same orders.

#![forbid(unsafe_code)]
#![deny(clippy::float_arithmetic)]

mod orders;
mod rules;
mod search;

use std::collections::BTreeMap;

use af_sim::{Action, Place, Seat, Sim, Squad, Target};

use orders::{Field, Member, Orders, Wish};
pub use rules::{BotRules, BotRulesError};
use search::Search;

pub struct Bot {
    seat: Seat,
    rules: BotRules,
    searches: BTreeMap<Field, Search>,
    withheld: u32,
}

impl Bot {
    pub fn new(seat: Seat, rules: BotRules) -> Bot {
        Bot {
            seat,
            rules,
            searches: BTreeMap::new(),
            withheld: 0,
        }
    }

    pub fn seat(&self) -> Seat {
        self.seat
    }

    /// How often a squad was left out of an order because the simulation would have refused it.
    pub fn withheld(&self) -> u32 {
        self.withheld
    }

    /// The orders for this tick: none on the ticks it does not think on, and none once the battle
    /// is over.
    pub fn think(&mut self, sim: &Sim) -> Vec<Action> {
        let over = sim.outcome().is_some();
        if over || !sim.tick().is_multiple_of(self.rules.decide_every_ticks) {
            return Vec::new();
        }
        let orders = self.decide(sim);
        self.only_accepted(sim, orders)
    }

    fn decide(&mut self, sim: &Sim) -> Orders {
        let own = on_the_ground(sim, |squad| squad.seat == self.seat);
        let seen = on_the_ground(sim, |squad| {
            squad.seat != self.seat && sim.sees(self.seat, squad.id)
        });
        let mut orders = Orders::new(&self.rules);
        for (field, members) in own {
            let seat = self.seat;
            let search = self
                .searches
                .entry(field)
                .or_insert_with(|| Search::new(sim, field, seat, &members, &self.rules));
            let free = members
                .iter()
                .copied()
                .filter(|member| takes_orders(sim, member.squad));
            match seen.get(&field) {
                Some(enemies) => {
                    for member in free {
                        orders.engage(sim, field, member, &members, enemies);
                    }
                }
                None => {
                    // Every squad has a say in where and how fast the search goes, also one
                    // that cannot be ordered now.
                    let reaches =
                        |squad, to| sim.check(seat, &Wish::Walk(to).action(vec![squad])).is_ok();
                    let wishes = search.wishes(sim, field, &members, &self.rules, reaches);
                    for (&member, wish) in members.iter().zip(wishes) {
                        if takes_orders(sim, member.squad) {
                            orders.add(sim, member, wish);
                        }
                    }
                }
            }
        }
        orders
    }

    fn only_accepted(&mut self, sim: &Sim, orders: Orders) -> Vec<Action> {
        let (accepted, left_out) =
            orders.into_accepted(|action| sim.check(self.seat, action).is_ok());
        self.withheld = self.withheld.saturating_add(left_out);
        accepted
    }
}

/// A new order would make a firing squad drop its target, and a pinned one is ordered in vain.
fn takes_orders(sim: &Sim, squad: &Squad) -> bool {
    !squad.pinned(&sim.data().balance.suppression)
        && !matches!(squad.target, Some(Target::Squad(_)))
}

/// The living squads on the ground that `wanted` picks, by field, each field in ID order.
fn on_the_ground(sim: &Sim, wanted: impl Fn(&Squad) -> bool) -> BTreeMap<Field, Vec<Member<'_>>> {
    let mut fields = BTreeMap::<Field, Vec<Member<'_>>>::new();
    for squad in sim.squads().filter(|squad| squad.hp > 0 && wanted(squad)) {
        if let Place::Ground { island, layer, pos } = squad.place {
            fields
                .entry(Field { island, layer })
                .or_default()
                .push(Member { squad, pos });
        }
    }
    fields
}
