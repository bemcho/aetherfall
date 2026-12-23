//! The scripted opponent. It reads the battle as a player of its seat could and gives only
//! the actions a player has. The same battle gives the same orders.

#![forbid(unsafe_code)]
#![deny(clippy::float_arithmetic)]

mod orders;
mod rules;

use std::collections::BTreeMap;

use af_sim::{Action, Place, Seat, Sim, Squad, Target};

use orders::{Field, Member, Orders, Search, against};
pub use rules::{BotRules, BotRulesError};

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

    /// The actions the simulation would have refused, and which were therefore not given.
    pub fn withheld(&self) -> u32 {
        self.withheld
    }

    /// The orders for this tick: none on the ticks it does not think on.
    pub fn think(&mut self, sim: &Sim) -> Vec<Action> {
        if !sim.tick().is_multiple_of(self.rules.decide_every_ticks) {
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
            let search = self
                .searches
                .entry(field)
                .or_insert_with(|| Search::new(sim, field, self.seat, &members, &self.rules));
            let free: Vec<Member<'_>> = members
                .into_iter()
                .filter(|member| takes_orders(sim, member.squad))
                .collect();
            match seen.get(&field) {
                Some(enemies) => {
                    for member in free {
                        if let Some(wish) = against(sim, field, member, enemies, &self.rules) {
                            orders.add(sim, member, wish);
                        }
                    }
                }
                None => {
                    let wishes = search.wishes(sim, field, &free, &self.rules);
                    for (member, wish) in free.into_iter().zip(wishes) {
                        orders.add(sim, member, wish);
                    }
                }
            }
        }
        orders
    }

    fn only_accepted(&mut self, sim: &Sim, orders: Orders) -> Vec<Action> {
        let (accepted, refused): (Vec<_>, Vec<_>) = orders
            .into_actions()
            .partition(|action| sim.check(self.seat, action).is_ok());
        let refused = u32::try_from(refused.len()).unwrap_or(u32::MAX);
        self.withheld = self.withheld.saturating_add(refused);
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
