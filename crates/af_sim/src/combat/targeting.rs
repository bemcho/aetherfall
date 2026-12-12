use super::can_engage;
use crate::{
    Order, Squad, Target,
    data::GameData,
    sim::{MatchState, world_pos},
    vision,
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

fn automatic_target(state: &MatchState, data: &GameData, shooter: &Squad) -> Option<Target> {
    let nearest = state
        .squads
        .values()
        .filter(|enemy| can_engage(state, data, shooter, Target::Squad(enemy.id)))
        .min_by_key(|enemy| {
            (
                world_pos(state, data, shooter).dist2(world_pos(state, data, enemy)),
                enemy.id,
            )
        });
    if let Some(enemy) = nearest {
        return Some(Target::Squad(enemy.id));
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
    let ids: Vec<_> = state.squads.keys().copied().collect();
    for id in ids {
        let shooter = &state.squads[&id];
        let (order, target) = match shooter.order {
            Order::Attack { target } if keep_order(state, shooter, target) => {
                (shooter.order, Some(target))
            }
            Order::Attack { .. } => (Order::Idle, automatic_target(state, data, shooter)),
            Order::Move { .. } => (shooter.order, None),
            Order::Idle | Order::Hold | Order::AttackMove { .. } => {
                (shooter.order, automatic_target(state, data, shooter))
            }
        };
        let squad = state.squads.get_mut(&id).expect("existing shooter");
        squad.order = order;
        squad.target = target;
    }
}
