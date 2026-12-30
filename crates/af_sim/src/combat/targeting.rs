use super::{can_engage, in_weapon_range};
use crate::{
    Order, Seat, Squad, Target,
    data::GameData,
    movement,
    sim::MatchState,
    vision::{self, Contact},
};

fn keep_order(state: &MatchState, shooter: &Squad, target: Target) -> bool {
    match target {
        Target::Squad(id) => vision::sees(state, shooter.seat, id) && state.squads[&id].hp > 0,
        Target::Pylon(id) => state.anchors.get(usize::from(id.0)).is_some_and(|a| {
            a.pylon.alive() && state.sections[usize::from(a.section.0)].attached()
        }),
        _ => false,
    }
}

fn automatic_target(
    state: &MatchState,
    data: &GameData,
    shooter: &Squad,
    enemies: &[Contact],
) -> Option<Target> {
    if !enemies.is_empty()
        && let Some(origin) = Contact::sample(state, data, shooter)
    {
        let unit = data.unit(shooter.unit);
        let nearest = enemies
            .iter()
            .filter_map(|enemy| {
                let distance = origin.distance_squared(enemy)?;
                in_weapon_range(unit, distance).then_some((distance, enemy.id))
            })
            .min();
        if let Some((_, id)) = nearest {
            return Some(Target::Squad(id));
        }
    }
    if !matches!(shooter.order, Order::AttackMove { .. }) {
        return None;
    }
    state
        .anchors
        .iter()
        .filter(|anchor| {
            anchor.holder == Some(shooter.seat.other())
                && can_engage(state, data, shooter, Target::Pylon(anchor.id))
        })
        .map(|anchor| anchor.id)
        .min()
        .map(Target::Pylon)
}

pub(crate) fn retarget(state: &mut MatchState, data: &GameData) {
    if !state
        .tick
        .is_multiple_of(data.balance.combat.retarget_every_ticks)
    {
        return;
    }
    // A shooter cannot outrange its own sight. Seat visibility is a safe
    // filter only if it was refreshed this tick, before anyone moved.
    let fresh = state.tick.is_multiple_of(data.balance.vision.every_ticks);
    let mut candidates = Seat::BOTH.map(|_| Vec::new());
    let mut ids = Vec::with_capacity(state.squads.len());
    for squad in state.squads.values() {
        ids.push(squad.id);
        let opponent = squad.seat.other().index();
        if squad.hp > 0
            && (!fresh || state.visible[opponent].contains(&squad.id))
            && let Some(contact) = Contact::sample(state, data, squad)
        {
            candidates[opponent].push(contact);
        }
    }
    for id in ids {
        let shooter = &state.squads[&id];
        let enemies = &candidates[shooter.seat.index()];
        let target = match shooter.order {
            Order::Attack { target } if keep_order(state, shooter, target) => {
                movement::mark_chase_for_replan(state, data, id, target);
                Some(target)
            }
            Order::Attack { .. } => {
                movement::order_stop(state, id, Order::Idle);
                automatic_target(state, data, &state.squads[&id], enemies)
            }
            Order::Move { .. } => None,
            Order::Idle | Order::Hold | Order::AttackMove { .. } => {
                automatic_target(state, data, shooter, enemies)
            }
        };
        state.squads.get_mut(&id).expect("existing shooter").target = target;
    }
}
