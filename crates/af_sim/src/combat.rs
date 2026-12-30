//! Cover and squad combat rules.

use crate::{
    Layer, Len, MilliHp, Place, SimEvent, Squad, TICK_HZ, Target,
    data::{ArmourType, CombatRules, GameData, SuppressionRules, UnitDef, WeaponDef},
    fall,
    grid::{dist2_to_rect, footprint_dist2},
    hp, hp_per_tick, metres, mul_pm, seconds,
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

fn in_weapon_range(unit: &UnitDef, distance_squared: i64) -> bool {
    let minimum = metres(i64::from(unit.weapon.min_range_m));
    distance_squared >= minimum.pow(2) && distance_squared <= effective_range(unit).pow(2)
}

/// Check a single shot using current positions, including any movement since targeting.
fn squad_shot_distance_squared(
    state: &MatchState,
    data: &GameData,
    shooter: &Squad,
    enemy: &Squad,
) -> Option<i64> {
    if enemy.hp <= 0
        || enemy.seat == shooter.seat
        || !vision::same_space(&shooter.place, &enemy.place)
    {
        return None;
    }
    let distance = world_pos(state, data, shooter).dist2(world_pos(state, data, enemy));
    in_weapon_range(data.unit(shooter.unit), distance).then_some(distance)
}

pub(crate) fn can_engage(
    state: &MatchState,
    data: &GameData,
    shooter: &Squad,
    target: Target,
) -> bool {
    let distance = match target {
        Target::Squad(id) => {
            return state.squads.get(&id).is_some_and(|enemy| {
                squad_shot_distance_squared(state, data, shooter, enemy).is_some()
            });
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
    in_weapon_range(data.unit(shooter.unit), distance)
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

pub(crate) fn fire_rate_now(unit: &UnitDef, pinned: bool, rules: &SuppressionRules) -> i32 {
    let rate = unit.weapon.fire_rate_pm;
    if pinned {
        mul_pm(i64::from(rate), rules.pinned_fire_pm) as i32
    } else {
        rate
    }
}

pub(crate) fn suppression_gain(rules: &CombatRules, weapon: &WeaponDef, cover: Cover) -> MilliHp {
    let cover_pm = match cover {
        Cover::None => 1_000,
        Cover::Low => *rules.low_cover_pm.get(weapon.kind),
        Cover::High => *rules.high_cover_pm.get(weapon.kind),
    };
    mul_pm(hp_per_tick(i64::from(weapon.suppression)), cover_pm)
}

pub(crate) fn decay(squad: &mut Squad, tick: crate::Tick, rules: &SuppressionRules) {
    if tick.saturating_sub(squad.last_fired_on) >= seconds(rules.decay_after_s) {
        squad.suppression = (squad.suppression - hp_per_tick(i64::from(rules.decay_per_s))).max(0);
    }
}

fn volley_damage(
    state: &MatchState,
    data: &GameData,
    squad: &Squad,
    unit: &UnitDef,
    target: Target,
    cover: Cover,
) -> MilliHp {
    let (armour, value) = match target {
        Target::Squad(id) => {
            let defender = &state.squads[&id];
            (ArmourType::Infantry, data.unit(defender.unit).armour)
        }
        Target::Pylon(_) => (ArmourType::Structure, 0),
        _ => unreachable!("can_engage only accepts squads and pylons"),
    };
    let hit = hit_damage(&data.balance.combat, &unit.weapon, armour, value, cover);
    i64::from(squad.living(unit)) * hit
}

/// Phase 11: decide every volley in squad ID order before applying any hits.
pub(crate) fn fire(state: &mut MatchState, data: &GameData, events: &mut Vec<SimEvent>) {
    let full = i64::from(data.balance.combat.accumulator_full);
    let suppression = &data.balance.suppression;
    let mut accumulators = Vec::with_capacity(state.squads.len());
    let mut volleys = Vec::new();
    let mut suppression_gains = std::collections::BTreeMap::new();
    for (&id, squad) in &state.squads {
        let unit = data.unit(squad.unit);
        let rate = fire_rate_now(unit, squad.pinned(suppression), suppression);
        let filled = i64::from(squad.accumulator) + i64::from(rate);
        let still_seconds = u32::from(squad.still_ticks) / TICK_HZ;
        let firing = (squad.hp > 0)
            .then_some(squad.target)
            .flatten()
            .filter(|_| still_seconds >= unit.weapon.set_s)
            .filter(|&target| can_engage(state, data, squad, target));
        // Positions do not change during the volley. Every shooter sees the
        // same cover at a defender, for both suppression and damage.
        let cover = if let Some(Target::Squad(defender)) = firing {
            let (cover, gain) = suppression_gains
                .entry(defender)
                .or_insert_with(|| (cover_of(state, data, &state.squads[&defender]), 0));
            *gain += suppression_gain(&data.balance.combat, &unit.weapon, *cover);
            *cover
        } else {
            Cover::None
        };
        let accumulator = if let Some(target) = firing.filter(|_| filled >= full) {
            let damage = volley_damage(state, data, squad, unit, target, cover);
            volleys.push((id, squad.seat, target, damage));
            filled - full
        } else {
            filled.min(full)
        };
        accumulators.push(i32::try_from(accumulator).expect("combat accumulator fits in i32"));
    }

    // Both passes use squad ID order. No hit or removal has taken place yet.
    for (squad, charge) in state.squads.values_mut().zip(accumulators) {
        squad.accumulator = charge;
    }
    for (defender, (_, gain)) in suppression_gains {
        let squad = state.squads.get_mut(&defender).expect("engaged squad");
        squad.suppression = (squad.suppression + gain).min(hp(i64::from(suppression.max)));
        squad.last_fired_on = state.tick;
    }

    for (squad, seat, target, damage) in volleys {
        fall::hit_target(state, data, events, target, damage, seat);
        events.push(SimEvent::VolleyFired { squad, target });
        let defender = match target {
            Target::Squad(id) => Some(state.squads[&id].seat),
            Target::Pylon(id) => state.anchors[usize::from(id.0)].holder,
            _ => unreachable!("can_engage only accepts squads and pylons"),
        };
        if let Some(seat) = defender {
            events.push(SimEvent::UnderAttack { seat, what: target });
        }
    }

    for squad in state.squads.values_mut() {
        decay(squad, state.tick, suppression);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Action, Cell, Command, Dest, IslandId, LossCause, Seat, SectionRole, Sim, SquadId, Tick,
        data::DamageType,
        map::Anchor,
        testkit::{BELLWETHER, LOWBELL, Staged, run, staged, staged_with, volleys},
    };

    const OPEN_DECK_DUEL: [Staged<'static>; 2] = [
        (Seat::West, "Bulwark Squad", BELLWETHER, Layer::Deck, 10, 37),
        (
            Seat::East,
            "Tideline Skirmishers",
            BELLWETHER,
            Layer::Deck,
            25,
            37,
        ),
    ];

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
    fn suppression_gain_uses_weapon_power_and_cover_type() {
        use DamageType::*;
        let rules = &GameData::builtin().balance.combat;
        for (power, kind, cover, expected) in [
            (8, Kinetic, Cover::None, 400),
            (8, Kinetic, Cover::High, 140),
            (5, Kinetic, Cover::High, 87),
            (9, Explosive, Cover::High, 157),
            (3, Energy, Cover::High, 90),
            (3, Energy, Cover::Low, 120),
            (5, Kinetic, Cover::Low, 150),
        ] {
            let mut gun = weapon(1, kind);
            gun.suppression = power;
            assert_eq!(suppression_gain(rules, &gun, cover), expected);
        }
    }

    fn assert_high_cover_suppression(attacker: &str, through: Tick, expected: MilliHp) {
        // (7, 30) is immediately east of Bellwether's north-west outcrop.
        let (mut sim, ids) = staged(&[
            (Seat::West, "Bulwark Squad", BELLWETHER, Layer::Deck, 7, 30),
            (Seat::East, attacker, BELLWETHER, Layer::Deck, 22, 30),
        ]);
        let bulwark = ids[0];
        assert_eq!(sim.cover(bulwark), Cover::High);

        run(&mut sim, &[], through);
        assert_eq!(
            sim.squad(bulwark).unwrap().suppression,
            expected,
            "after tick {through} against {attacker}"
        );
    }

    #[test]
    fn high_cover_cuts_tideline_suppression() {
        assert_high_cover_suppression("Tideline Skirmishers", 118, 8_700);
    }

    #[test]
    fn high_cover_cuts_stormlance_suppression() {
        assert_high_cover_suppression("Stormlance Team", 138, 9_000);
    }

    #[test]
    fn tideline_is_first_pinned_at_tick_143_in_the_open_deck_duel() {
        let (mut sim, ids) = staged(&OPEN_DECK_DUEL);
        assert_eq!([sim.cover(ids[0]), sim.cover(ids[1])], [Cover::None; 2]);

        for tick in sim.tick()..=143 {
            sim.step(&[]);
            let rules = &sim.data().balance.suppression;
            let bulwark = sim.squad(ids[0]).unwrap();
            let tideline = sim.squad(ids[1]).unwrap();
            assert_eq!(
                [bulwark.pinned(rules), tideline.pinned(rules)],
                [false, tick == 143],
                "after tick {tick}, Bulwark suppression {}, Tideline suppression {}",
                bulwark.suppression,
                tideline.suppression
            );
        }
    }

    #[test]
    fn two_squads_pin_a_squad_in_the_open() {
        let (mut sim, ids) = encounter("Bulwark Squad", &[(25, 32), (25, 42)]);
        run(&mut sim, &[], 117);
        assert_eq!(sim.squad(ids[0]).unwrap().suppression, 49_500);
        assert!(
            !sim.squad(ids[0])
                .unwrap()
                .pinned(&sim.data().balance.suppression)
        );
        run(&mut sim, &[], 118);
        assert!(
            sim.squad(ids[0])
                .unwrap()
                .pinned(&sim.data().balance.suppression)
        );
    }

    #[test]
    fn suppression_is_capped_at_one_hundred() {
        let (mut sim, ids) = encounter("Bulwark Squad", &[(25, 37)]);
        run(&mut sim, &[], 19);
        let tick = sim.tick();
        let defender = sim.state.squads.get_mut(&ids[0]).unwrap();
        defender.suppression = 99_900;
        defender.last_fired_on = tick;
        run(&mut sim, &[], 20);
        assert_eq!(sim.squad(ids[0]).unwrap().suppression, 100_000);
    }

    #[test]
    fn suppression_caps_and_recovers_after_three_quiet_seconds() {
        let (sim, ids) = staged(&[(Seat::West, "Bulwark Squad", BELLWETHER, Layer::Deck, 10, 37)]);
        let mut squad = sim.squad(ids[0]).unwrap().clone();
        let rules = &sim.data().balance.suppression;
        squad.suppression = 100_000;
        squad.last_fired_on = 1_000;

        for tick in 1_001..=1_059 {
            decay(&mut squad, tick, rules);
        }
        assert_eq!(squad.suppression, 100_000);
        decay(&mut squad, 1_060, rules);
        assert_eq!(squad.suppression, 99_750);
        for tick in 1_061..=1_259 {
            decay(&mut squad, tick, rules);
        }
        assert!(squad.pinned(rules));
        decay(&mut squad, 1_260, rules);
        assert!(!squad.pinned(rules));
    }

    #[test]
    fn pinned_fire_rate_is_halved() {
        let data = GameData::builtin();
        let rules = &data.balance.suppression;
        for (name, expected) in [
            ("Bulwark Squad", 450),
            ("Breacher Squad", 250),
            ("Siege Mortar Team", 100),
            ("Stormlance Team", 150),
        ] {
            assert_eq!(
                fire_rate_now(data.unit(data.unit_named(name).unwrap()), true, rules),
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
    fn ranking_and_firing_agree_with_sight_at_both_weapon_limits() {
        for name in ["Bulwark Squad", "Siege Mortar Team"] {
            let (sim, ids) = encounter(name, &[(30, 37)]);
            let shooter = sim.squad(ids[0]).unwrap();
            let mut enemy = sim.squad(ids[1]).unwrap().clone();
            let unit = sim.data().unit(shooter.unit);
            let minimum = metres(i64::from(unit.weapon.min_range_m));
            let maximum = metres(i64::from(unit.weapon.range_m));
            let sight = metres(i64::from(unit.sight_m));
            let Place::Ground { island, layer, pos } = shooter.place else {
                unreachable!()
            };
            for limit in [minimum, maximum, sight] {
                for offset in [limit - 1, limit, limit + 1] {
                    enemy.place = Place::Ground {
                        island,
                        layer,
                        pos: crate::Pos2 {
                            x: pos.x + offset,
                            ..pos
                        },
                    };
                    let visible = vision::squad_sees(&sim.state, sim.data(), shooter, &enemy);
                    let in_range = (minimum.pow(2)..=maximum.pow(2)).contains(&offset.pow(2));
                    assert_eq!(
                        squad_shot_distance_squared(&sim.state, sim.data(), shooter, &enemy),
                        (visible && in_range).then_some(offset.pow(2)),
                        "{name} at {offset}"
                    );
                }
            }
        }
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
    fn retargeting_between_vision_ticks_can_find_a_new_enemy() {
        let mut data = GameData::builtin();
        data.balance.vision.every_ticks = 100;
        let (mut sim, ids) = staged_with(
            data,
            &[
                (Seat::West, "Bulwark Squad", BELLWETHER, Layer::Deck, 10, 37),
                (
                    Seat::East,
                    "Tideline Skirmishers",
                    BELLWETHER,
                    Layer::Deck,
                    31,
                    37,
                ),
            ],
        );
        let approach = Command {
            seat: Seat::East,
            ..walk(ids[1], BELLWETHER, 25, 37, false)
        };
        run(&mut sim, &[approach], 30);
        assert!(!sim.sees(Seat::West, ids[1]));
        assert_eq!(target(&sim, ids[0]), Some(Target::Squad(ids[1])));
    }

    #[test]
    fn grouped_contacts_match_individual_sight_and_shot_checks() {
        let (mut sim, _) = staged(&[
            (Seat::East, "Salvage Crew", BELLWETHER, Layer::Deck, 31, 37),
            (Seat::West, "Bulwark Squad", BELLWETHER, Layer::Deck, 10, 37),
            (
                Seat::East,
                "Tideline Skirmishers",
                BELLWETHER,
                Layer::Underside,
                11,
                37,
            ),
            (
                Seat::West,
                "Siege Mortar Team",
                BELLWETHER,
                Layer::Deck,
                12,
                37,
            ),
            (
                Seat::East,
                "Tideline Skirmishers",
                BELLWETHER,
                Layer::Deck,
                34,
                37,
            ),
            (
                Seat::West,
                "Bulwark Squad",
                BELLWETHER,
                Layer::Underside,
                20,
                37,
            ),
        ]);
        sim.step(&[]);
        for squad in sim.squads() {
            let opponents = || sim.squads().filter(|other| other.seat != squad.seat);
            let visible =
                opponents().any(|viewer| vision::squad_sees(&sim.state, sim.data(), viewer, squad));
            assert_eq!(sim.sees(squad.seat.other(), squad.id), visible);
            let nearest = opponents()
                .filter_map(|enemy| {
                    let d = squad_shot_distance_squared(&sim.state, sim.data(), squad, enemy)?;
                    Some((d, enemy.id))
                })
                .min();
            assert_eq!(squad.target, nearest.map(|(_, id)| Target::Squad(id)));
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

    fn duel(reverse_ids: bool) -> (Sim, [SquadId; 2]) {
        let mut squads = OPEN_DECK_DUEL;
        let mut data = GameData::builtin();
        for unit in &mut data.units {
            unit.weapon.suppression = 0; // Isolate volley timing and damage from suppression.
        }
        if reverse_ids {
            squads.swap(0, 1);
        }
        let (sim, ids) = staged_with(data, &squads);
        let mut ids = [ids[0], ids[1]];
        if reverse_ids {
            ids.swap(0, 1);
        }
        (sim, ids)
    }

    #[test]
    fn the_first_volleys_follow_the_set_time_and_the_accumulator() {
        let (mut sim, [west, east]) = duel(false);
        let events = run(&mut sim, &[], 111);
        assert_eq!(volleys(&events, east), [19, 39, 59, 79, 99]);
        assert_eq!(volleys(&events, west), [22, 44, 66, 88, 111]);
        assert_eq!(sim.squad(west).unwrap().accumulator, 800);
    }

    #[test]
    fn a_large_fire_rate_keeps_charge_across_consecutive_volleys() {
        let squads = [
            (Seat::West, "Bulwark Squad", BELLWETHER, Layer::Deck, 10, 37),
            (
                Seat::East,
                "Tideline Skirmishers",
                BELLWETHER,
                Layer::Deck,
                25,
                37,
            ),
        ];
        let mut data = GameData::builtin();
        data.balance.combat.accumulator_full = 2_000_000_000;
        for unit in &mut data.units {
            unit.weapon.suppression = 0;
        }
        let bulwark = usize::from(data.unit_named("Bulwark Squad").unwrap().0);
        data.units[bulwark].weapon.fire_rate_pm = 1_500_000_000;
        let (mut sim, ids) = staged_with(data, &squads);
        let events = run(&mut sim, &[], 21);

        assert_eq!(volleys(&events, ids[0]), [19, 20, 21]);
    }

    #[test]
    fn a_volley_is_one_hit_per_living_soldier() {
        let (mut sim, [west, east]) = duel(false);
        run(&mut sim, &[], 19);
        assert_eq!(sim.squad(west).unwrap().hp, 665_000); // 700 - 5 × (8 - 1)
        run(&mut sim, &[], 22);
        assert_eq!(sim.squad(east).unwrap().hp, 500_000); // 550 - 5 × 10
        run(&mut sim, &[], 78);
        assert_eq!(sim.squad(east).unwrap().hp, 400_000); // four living
        let before = sim.squad(west).unwrap().hp;
        let events = run(&mut sim, &[], 79);
        assert_eq!(volleys(&events, east), [79]);
        assert_eq!(before - sim.squad(west).unwrap().hp, 28_000);
    }

    #[test]
    fn the_accumulator_holds_at_full_with_no_target() {
        let (mut sim, ids) =
            staged(&[(Seat::West, "Bulwark Squad", BELLWETHER, Layer::Deck, 10, 37)]);
        let events = run(&mut sim, &[], 100);
        assert!(volleys(&events, ids[0]).is_empty());
        assert_eq!(sim.squad(ids[0]).unwrap().accumulator, 20_000);
    }

    #[test]
    fn a_rested_weapon_fires_when_its_set_time_is_up_after_a_move() {
        let (mut sim, ids) = staged(&[
            (
                Seat::West,
                "Siege Mortar Team",
                BELLWETHER,
                Layer::Deck,
                10,
                37,
            ),
            (Seat::East, "Salvage Crew", BELLWETHER, Layer::Deck, 62, 37),
        ]);
        let mortar = ids[0];
        let events = run(&mut sim, &[], 199);
        assert!(volleys(&events, mortar).is_empty());
        assert_eq!(sim.squad(mortar).unwrap().accumulator, 20_000);
        let order = Command {
            tick: 200,
            ..walk(mortar, BELLWETHER, 17, 37, false)
        };
        let events = run(&mut sim, &[order], 200);
        assert!(volleys(&events, mortar).is_empty());
        let volley = SimEvent::VolleyFired {
            squad: mortar,
            target: Target::Squad(ids[1]),
        };
        for _ in 201..400 {
            sim.step(&[]);
            if sim.events().contains(&volley) {
                assert_eq!(sim.squad(mortar).unwrap().still_ticks, 40);
                assert_eq!(sim.squad(ids[1]).unwrap().hp, 312_500); // 500 - 5 × 37.5
                return;
            }
        }
        panic!("the mortar never fired after arriving");
    }

    #[test]
    fn a_walking_squad_does_not_fire() {
        let (mut sim, ids) = staged(&[
            (Seat::West, "Bulwark Squad", BELLWETHER, Layer::Deck, 20, 37),
            (Seat::East, "Salvage Crew", BELLWETHER, Layer::Deck, 31, 53),
        ]);
        let shooter = ids[0];
        let order = walk(shooter, BELLWETHER, 42, 37, false);
        let events = run(&mut sim, &[order], 100);
        assert!(volleys(&events, shooter).is_empty());
        let squad = sim.squad(shooter).unwrap();
        assert_eq!(squad.still_ticks, 0);
        assert_eq!(squad.accumulator, 20_000);
        assert!(can_engage(
            &sim.state,
            sim.data(),
            squad,
            Target::Squad(ids[1])
        ));
        let volley = SimEvent::VolleyFired {
            squad: shooter,
            target: Target::Squad(ids[1]),
        };
        for _ in 101..350 {
            sim.step(&[]);
            if sim.events().contains(&volley) {
                assert_eq!(sim.squad(shooter).unwrap().still_ticks, 20);
                return;
            }
        }
        panic!("the Bulwark never fired after arriving");
    }

    #[test]
    fn fire_in_one_tick_is_simultaneous() {
        for reverse_ids in [false, true] {
            let (mut sim, ids) = duel(reverse_ids);
            run(&mut sim, &[], 400);
            assert_eq!(
                ids.map(|id| sim.squad(id).map(|s| s.hp)),
                [Some(406_000), None]
            );
        }

        let (mut sim, ids) = staged(&[
            (
                Seat::West,
                "Shieldline Engineers",
                BELLWETHER,
                Layer::Deck,
                10,
                37,
            ),
            (
                Seat::West,
                "Shieldline Engineers",
                BELLWETHER,
                Layer::Deck,
                10,
                38,
            ),
            (
                Seat::East,
                "Tideline Skirmishers",
                BELLWETHER,
                Layer::Deck,
                25,
                37,
            ),
        ]);
        let (west, support, east) = (ids[0], ids[1], ids[2]);
        for id in [west, east] {
            sim.state.squads.get_mut(&id).unwrap().hp = 8_000;
        }
        let earlier = run(&mut sim, &[], 18);
        for id in [west, support, east] {
            assert!(volleys(&earlier, id).is_empty());
        }
        sim.step(&[]);
        let expected = [
            (west, east, Seat::East),
            (support, east, Seat::East),
            (east, west, Seat::West),
        ]
        .into_iter()
        .flat_map(|(squad, defender, seat)| {
            let target = Target::Squad(defender);
            [
                SimEvent::VolleyFired { squad, target },
                SimEvent::UnderAttack { seat, what: target },
            ]
        })
        .collect::<Vec<_>>();
        assert_eq!(sim.events(), expected.as_slice());
        assert_eq!(sim.squad(west).unwrap().hp, 0);
        assert_eq!(sim.squad(east).unwrap().hp, 0);
        sim.step(&[]);
        for (squad, seat) in [(west, Seat::West), (east, Seat::East)] {
            assert!(sim.events().contains(&SimEvent::SquadLost {
                squad,
                seat,
                cause: LossCause::Combat,
            }));
            assert!(sim.squad(squad).is_none());
        }
    }

    #[test]
    fn a_squad_at_zero_is_lost_on_the_next_tick_and_frees_its_cell() {
        let (mut sim, [west, east]) = duel(false);
        let cell = Cell { col: 25, row: 37 };
        let loss = SimEvent::SquadLost {
            squad: east,
            seat: Seat::East,
            cause: LossCause::Combat,
        };
        let events = run(&mut sim, &[], 311);
        assert!(!events.iter().any(|&(_, event)| event == loss));
        assert_eq!(sim.squad(east).unwrap().hp, 0);
        assert!(!sim.damageable(&Target::Squad(east)));
        assert_eq!(sim.grid(BELLWETHER, Layer::Deck).resting(cell), Some(east));
        sim.step(&[]);
        assert!(sim.events().contains(&loss));
        assert!(sim.squad(east).is_none());
        assert_eq!(sim.grid(BELLWETHER, Layer::Deck).resting(cell), None);
        run(&mut sim, &[], 315);
        assert_eq!(target(&sim, west), None);
    }

    #[test]
    fn an_ordered_squad_fires_on_a_pylon_through_its_cap() {
        let (_, _, anchor, _) = pylon_encounter(LOWBELL, SectionRole::Outer);
        let Cell { col, row } = anchor.pylon_cells.min;
        let target = Target::Pylon(anchor.id);
        for (name, first_tick, damage) in [
            ("Bulwark Squad", 22, 12_500),
            ("Breacher Squad", 39, 80_000),
        ] {
            let (mut sim, ids) = staged(&[(Seat::West, name, LOWBELL, Layer::Deck, col - 10, row)]);
            let order = Command {
                tick: 1,
                seat: Seat::West,
                action: Action::Attack {
                    squads: ids.clone(),
                    target,
                },
            };
            let events = run(&mut sim, &[order], first_tick);
            assert_eq!(volleys(&events, ids[0]), [first_tick]);
            assert!(sim.events().contains(&SimEvent::UnderAttack {
                seat: Seat::East,
                what: target,
            }));
            let pylon = |sim: &Sim| sim.anchors()[usize::from(anchor.id.0)].pylon;
            assert_eq!(pylon(&sim).hp, 1_198_000);
            assert_eq!(pylon(&sim).pending, damage - 2_000);
            assert_eq!(pylon(&sim).last_hit_by, Some(Seat::West));
            for _ in 0..7 {
                let before = pylon(&sim).hp;
                sim.step(&[]);
                assert!(before - pylon(&sim).hp <= 2_000);
            }
            assert_eq!(pylon(&sim).hp, 1_200_000 - damage.min(16_000));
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
