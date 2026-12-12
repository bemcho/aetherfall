//! Cover and squad combat rules.

use crate::{
    Layer, Len, MilliHp, Place, Squad, Target,
    data::{ArmourType, CombatRules, GameData, UnitDef, WeaponDef},
    fall,
    grid::{dist2_to_rect, footprint_dist2},
    hp, metres, mul_pm,
    sim::{MatchState, world_pos},
    vision,
};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Cover {
    None,
    Low,
    High,
}

pub(crate) fn cover_of(state: &MatchState, data: &GameData, squad: &Squad) -> Cover {
    let Place::Ground {
        island,
        layer: Layer::Deck,
        pos,
    } = squad.place
    else {
        return Cover::None;
    };
    let grid = &state.grids[usize::from(island.0)][Layer::Deck as usize];
    let reach = metres(i64::from(data.balance.combat.cover_reach_m));
    for rock in state.outcrops.iter().filter(|rock| rock.island == island) {
        let (min, max) = grid.rect_bounds(rock.cells);
        if dist2_to_rect(pos, min, max) <= reach * reach {
            return Cover::High;
        }
    }
    Cover::None
}

mod targeting;
pub(crate) use targeting::retarget;

pub(crate) fn effective_range(unit: &UnitDef) -> Len {
    metres(i64::from(unit.weapon.range_m.min(unit.sight_m)))
}

pub(crate) fn can_engage(
    state: &MatchState,
    data: &GameData,
    shooter: &Squad,
    target: Target,
) -> bool {
    let distance = match target {
        Target::Squad(id) => {
            let Some(enemy) = state.squads.get(&id) else {
                return false;
            };
            if enemy.hp <= 0
                || enemy.seat == shooter.seat
                || !vision::squad_sees(state, data, shooter, enemy)
            {
                return false;
            }
            world_pos(state, data, shooter).dist2(world_pos(state, data, enemy))
        }
        Target::Pylon(id) => {
            if !matches!(
                shooter.place,
                Place::Ground {
                    layer: Layer::Deck,
                    ..
                }
            ) || !fall::damageable(state, data, &target)
            {
                return false;
            }
            let anchor = &state.anchors[usize::from(id.0)];
            if anchor.holder == Some(shooter.seat) {
                return false;
            }
            let index = usize::from(anchor.island.0);
            let island = &state.islands[index];
            let grid = &state.grids[index][Layer::Deck as usize];
            footprint_dist2(
                world_pos(state, data, shooter),
                island,
                grid,
                anchor.pylon_cells,
                island.deck_alt,
            )
        }
        _ => return false,
    };
    let unit = data.unit(shooter.unit);
    let minimum = metres(i64::from(unit.weapon.min_range_m));
    distance >= minimum.pow(2) && distance <= effective_range(unit).pow(2)
}

pub fn hit_damage(
    rules: &CombatRules,
    weapon: &WeaponDef,
    armour: ArmourType,
    armour_value: i32,
    cover: Cover,
) -> MilliHp {
    let typed = mul_pm(
        hp(i64::from(weapon.damage)),
        rules.type_pm.get(weapon.kind).get(armour),
    );
    let cover_pm = match cover {
        Cover::None => 1_000,
        Cover::Low => *rules.low_cover_pm.get(weapon.kind),
        Cover::High => *rules.high_cover_pm.get(weapon.kind),
    };
    let damage = mul_pm(typed, cover_pm);
    if damage == 0 {
        return 0;
    }
    (damage - hp(i64::from(armour_value))).max(hp(i64::from(rules.min_damage_hp)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Action, Cell, Command, Dest, IslandId, Seat, SectionRole, Sim, SquadId, Target,
        data::DamageType,
        map::Anchor,
        testkit::{BELLWETHER, LOWBELL, run, staged},
    };

    fn weapon(damage: i32, kind: DamageType) -> WeaponDef {
        let mut rifle = GameData::builtin().units.remove(0).weapon;
        rifle.damage = damage;
        rifle.kind = kind;
        rifle
    }
    #[test]
    fn damage_is_base_times_type_times_cover_minus_armour() {
        let r = &GameData::builtin().balance.combat;
        use {ArmourType::*, Cover::*, DamageType::*};
        for (damage, kind, armour, value, cover, expected) in [
            (10, Kinetic, Infantry, 0, None, 10_000), // Heavy rifle on open deck
            (8, Kinetic, Infantry, 1, None, 7_000),   // Carbine on a Bulwark Squad
            (8, Kinetic, Infantry, 1, High, 1_800),   // 8 x 0.35 = 2.8, minus 1
            (10, Kinetic, Infantry, 0, Low, 6_000),
            (16, Explosive, Infantry, 0, None, 20_000), // 16 x 1.25
            (16, Explosive, Infantry, 0, High, 7_000),
            (30, Explosive, Infantry, 0, None, 37_500), // Siege mortar
            (20, Energy, Infantry, 0, High, 12_000),    // the Energy column
            (20, Energy, Infantry, 0, Low, 16_000),
            (10, Kinetic, Structure, 0, None, 2_500),
            (14, Explosive, Structure, 0, None, 14_000), // Breaker hammer on a Pylon
            (20, Energy, Structure, 0, None, 10_000),
            (13, Kinetic, Structure, 0, High, 1_137), // 3,250 x 0.35 = 1,137.5, truncated after each multiplier
            (6, Kinetic, Infantry, 2, High, 1_000),   // 2.1 - 2 = 0.1: the floor of 1 HP
            (6, Kinetic, Infantry, 3, High, 1_000),   // below zero: the floor of 1 HP
        ] {
            assert_eq!(
                hit_damage(r, &weapon(damage, kind), armour, value, cover),
                expected
            );
        }
    }
    #[test]
    fn a_hit_whose_multiplier_is_zero_stays_zero() {
        let mut r = GameData::builtin().balance.combat;
        r.type_pm.kinetic.structure = 0;
        assert_eq!(
            hit_damage(
                &r,
                &weapon(10, DamageType::Kinetic),
                ArmourType::Structure,
                0,
                Cover::None
            ),
            0
        );
    }

    fn encounter(west: &str, enemies: &[(u16, u16)]) -> (Sim, Vec<SquadId>) {
        let mut squads = vec![(Seat::West, west, BELLWETHER, Layer::Deck, 10, 37)];
        squads.extend(enemies.iter().map(|&(col, row)| {
            (
                Seat::East,
                "Tideline Skirmishers",
                BELLWETHER,
                Layer::Deck,
                col,
                row,
            )
        }));
        let (mut sim, ids) = staged(&squads);
        sim.step(&[]);
        (sim, ids)
    }

    fn target(sim: &Sim, id: SquadId) -> Option<Target> {
        sim.squad(id).unwrap().target
    }

    #[test]
    fn the_nearest_enemy_in_sight_and_range_is_the_target() {
        let (sim, ids) = encounter("Bulwark Squad", &[(28, 37), (25, 37)]);
        assert_eq!(target(&sim, ids[0]), Some(Target::Squad(ids[2])));
    }
    #[test]
    fn equal_distances_go_to_the_lowest_squad_id() {
        let (sim, ids) = encounter("Bulwark Squad", &[(25, 42), (25, 32)]);
        assert_eq!(target(&sim, ids[0]), Some(Target::Squad(ids[1])));
    }
    #[test]
    fn a_weapon_reaches_no_further_than_its_squad_sees() {
        let (sim, ids) = encounter("Bulwark Squad", &[(31, 37)]);
        assert_eq!(target(&sim, ids[0]), None);
        assert_eq!(target(&sim, ids[1]), Some(Target::Squad(ids[0])));
    }
    #[test]
    fn a_target_inside_minimum_range_is_not_engaged() {
        for col in [25, 30] {
            let (mut sim, ids) = staged(&[
                (
                    Seat::West,
                    "Siege Mortar Team",
                    BELLWETHER,
                    Layer::Deck,
                    10,
                    37,
                ),
                (Seat::East, "Salvage Crew", BELLWETHER, Layer::Deck, col, 37),
            ]);
            sim.step(&[]);
            assert_eq!(
                target(&sim, ids[0]),
                (col == 30).then_some(Target::Squad(ids[1]))
            );
        }
    }
    #[test]
    fn an_ordered_target_comes_before_a_nearer_enemy() {
        let (mut sim, ids) = encounter("Bulwark Squad", &[(25, 37), (28, 37)]);
        let far = Target::Squad(ids[2]);
        let order = Command {
            tick: 1,
            seat: Seat::West,
            action: Action::Attack {
                squads: vec![ids[0]],
                target: far,
            },
        };
        run(&mut sim, &[order], 5);
        assert_eq!(target(&sim, ids[0]), Some(far));
    }

    #[test]
    fn losing_sight_drops_the_attack_order_on_the_next_sample() {
        let (mut sim, ids) = encounter("Bulwark Squad", &[(25, 37), (30, 37)]);
        let far = Target::Squad(ids[2]);
        let attack = Command {
            tick: 1,
            seat: Seat::West,
            action: Action::Attack {
                squads: vec![ids[0]],
                target: far,
            },
        };
        let retreat = Command {
            tick: 6,
            seat: Seat::East,
            ..walk(ids[2], BELLWETHER, 34, 37, false)
        };
        run(&mut sim, &[attack, retreat], 9);
        assert_eq!(target(&sim, ids[0]), Some(far));
        sim.step(&[]);
        assert_eq!(sim.squad(ids[0]).unwrap().order, crate::Order::Idle);
        assert_eq!(target(&sim, ids[0]), Some(Target::Squad(ids[1])));
    }

    fn walk(id: SquadId, island: IslandId, col: u16, row: u16, attack: bool) -> Command {
        Command {
            tick: 1,
            seat: Seat::West,
            action: Action::Move {
                squads: vec![id],
                to: Dest {
                    island,
                    layer: Layer::Deck,
                    cell: Cell { col, row },
                },
                attack,
            },
        }
    }
    #[test]
    fn a_moving_squad_has_no_target() {
        let (mut sim, ids) = encounter("Bulwark Squad", &[(14, 38)]);
        sim.step(&[walk(ids[0], BELLWETHER, 18, 37, false)]);
        for _ in 1..80 {
            assert_eq!(target(&sim, ids[0]), None);
            sim.step(&[]);
        }
    }

    fn pylon_encounter(
        island: IslandId,
        role: SectionRole,
    ) -> (Sim, Vec<SquadId>, Anchor, Command) {
        let probe = staged(&[]).0;
        let anchor = *probe
            .anchors()
            .iter()
            .find(|a| a.island == island && probe.sections()[usize::from(a.section.0)].role == role)
            .unwrap();
        let Cell { col, row } = anchor.pylon_cells.min;
        let (sim, ids) = staged(&[
            (
                Seat::West,
                "Bulwark Squad",
                island,
                Layer::Deck,
                col - 10,
                row,
            ),
            (
                Seat::West,
                "Bulwark Squad",
                island,
                Layer::Deck,
                col - 10,
                row + 1,
            ),
        ]);
        let order = walk(ids[1], island, col + 20, row + 1, true);
        (sim, ids, anchor, order)
    }
    #[test]
    fn only_an_attack_moving_squad_turns_on_an_enemy_pylon() {
        let (mut sim, ids, anchor, order) = pylon_encounter(LOWBELL, SectionRole::Outer);
        run(&mut sim, &[order], 5);
        assert_eq!(target(&sim, ids[0]), None);
        assert_eq!(target(&sim, ids[1]), Some(Target::Pylon(anchor.id)));
        let (mut sim, ids, anchor, order) = pylon_encounter(BELLWETHER, SectionRole::Plain);
        run(&mut sim, &[order], 5);
        assert_eq!(target(&sim, ids[1]), None);
        assert!(can_engage(
            &sim.state,
            sim.data(),
            sim.squad(ids[1]).unwrap(),
            Target::Pylon(anchor.id)
        ));
    }
    #[test]
    fn a_pylon_that_takes_no_damage_now_is_never_picked() {
        let (mut sim, ids, anchor, order) = pylon_encounter(LOWBELL, SectionRole::Keel);
        run(&mut sim, &[order], 1);
        for _ in 0..200 {
            assert_eq!(target(&sim, ids[1]), None);
            assert!(!can_engage(
                &sim.state,
                sim.data(),
                sim.squad(ids[1]).unwrap(),
                Target::Pylon(anchor.id)
            ));
            sim.step(&[]);
        }
    }

    #[test]
    fn a_squad_within_three_metres_of_an_outcrop_has_high_cover() {
        let probe = staged(&[]).0;
        let outcrop = probe
            .outcrops()
            .iter()
            .filter(|o| o.island == BELLWETHER)
            .min_by_key(|o| (o.cells.min.col, o.cells.min.row))
            .unwrap()
            .cells;
        let (east, row) = (outcrop.min.col + outcrop.cols, outcrop.min.row + 2); // first column east of it, middle row
        let (sim, ids) = staged(&[
            (
                Seat::West,
                "Bulwark Squad",
                BELLWETHER,
                Layer::Deck,
                east,
                row,
            ), // centre 1 m from the rock
            (
                Seat::West,
                "Bulwark Squad",
                BELLWETHER,
                Layer::Deck,
                east + 1,
                row,
            ), // 3 m: still in cover
            (
                Seat::West,
                "Bulwark Squad",
                BELLWETHER,
                Layer::Deck,
                east + 2,
                row,
            ), // 5 m
            (
                Seat::West,
                "Bulwark Squad",
                BELLWETHER,
                Layer::Underside,
                east,
                row,
            ), // below it
        ]);
        assert_eq!(
            ids.iter().map(|&id| sim.cover(id)).collect::<Vec<_>>(),
            [Cover::High, Cover::High, Cover::None, Cover::None]
        );
        assert_eq!(sim.cover(SquadId(999)), Cover::None);
    }
}
