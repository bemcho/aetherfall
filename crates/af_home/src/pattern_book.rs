use af_cards::pattern::UnitStat;
use af_sim::{data::UnitDef, fixed::PerMille};
pub type Vp100 = i64;
const HP_DIVISOR: i64 = 10; // V1 L3344
const DPS_DIVISOR: i64 = 10_000; // V1 L3345, two per-mille factors in hundredths
const RANGE_KNEE_M: i64 = 45; // V1 L3346
const RANGE_DIV_NEAR: i64 = 20; // V1 L3346
const RANGE_DIV_FAR: i64 = 4; // V1 L3346
const SPEED_WEIGHT: i64 = 2; // V1 L3347
const ARMOUR_WEIGHT: i64 = 3; // V1 L3348

pub fn base_vp_100(unit: &UnitDef, infantry_pm: PerMille) -> Vp100 {
    let soldiers = i64::from(unit.soldiers);
    let hp = soldiers * i64::from(unit.soldier_hp) * 100 / HP_DIVISOR;
    let w = &unit.weapon;
    let dps = soldiers * i64::from(w.damage) * i64::from(w.fire_rate_pm) * i64::from(infantry_pm)
        / DPS_DIVISOR;
    let range = i64::from(w.range_m);
    let reach = range.min(RANGE_KNEE_M) * 100 / RANGE_DIV_NEAR
        + (range - RANGE_KNEE_M).max(0) * 100 / RANGE_DIV_FAR;
    hp + dps
        + reach
        + 100 * (SPEED_WEIGHT * i64::from(unit.speed_mps) + ARMOUR_WEIGHT * i64::from(unit.armour))
}

pub fn kitted(unit: &UnitDef, changes: &[(UnitStat, i32)]) -> UnitDef {
    let mut kit = unit.clone();
    for &(stat, change) in changes {
        let value = match stat {
            UnitStat::SoldierHp => &mut kit.soldier_hp,
            UnitStat::Damage => &mut kit.weapon.damage,
            UnitStat::FireRatePm => &mut kit.weapon.fire_rate_pm,
            UnitStat::RangeM => &mut kit.weapon.range_m,
            UnitStat::SpeedMps => &mut kit.speed_mps,
            UnitStat::Armour => &mut kit.armour,
            UnitStat::SightM => &mut kit.sight_m,
            UnitStat::Suppression => &mut kit.weapon.suppression,
        };
        *value += change;
    }
    kit
}

pub fn kit_within(before: Vp100, after: Vp100, limit_pm: PerMille) -> bool {
    (i128::from(after) - i128::from(before)).abs() * 1000
        <= i128::from(limit_pm) * i128::from(before)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::HomeData;
    use af_cards::pattern::PatternKind;
    use af_sim::data::{DamageType, GameData};
    fn unit(name: &str) -> UnitDef {
        GameData::builtin()
            .units
            .into_iter()
            .find(|u| u.name == name)
            .unwrap()
    }
    // V1 L620–622. M3 supplies these through balance.combat.type_pm.
    fn vp(u: &UnitDef) -> Vp100 {
        let infantry_pm = match u.weapon.kind {
            DamageType::Kinetic | DamageType::Energy => 1000,
            DamageType::Explosive => 1250,
        };
        base_vp_100(u, infantry_pm)
    }
    #[test]
    fn base_vp_matches_v1s_worked_checks() {
        // V1 L3383, L3384, L3388 (first-build rows)
        assert_eq!(vp(&unit("Shieldline Engineers")), 10_000);
        assert_eq!(vp(&unit("Tideline Skirmishers")), 10_925);
        assert_eq!(vp(&unit("Stormlance Team")), 9_400);
    }
    #[test]
    fn salt_packed_seals_keep_the_shieldline_engineers_within_five_percent() {
        // V2 L5472, L5255; T12
        let data = HomeData::builtin().unwrap();
        let row = data.patterns.iter().find(|p| p.id == "P-PLA-2d").unwrap();
        let before = vp(&unit("Shieldline Engineers"));
        let after = vp(&kitted(&unit("Shieldline Engineers"), &row.changes));
        assert_eq!((before, after), (10_000, 10_000));
        assert!(kit_within(
            before,
            after,
            data.pattern_check.kit_vp_limit_pm
        ));
    }
    #[test]
    fn kit_within_is_inclusive_at_five_percent() {
        assert!(kit_within(10_000, 10_500, 50));
        assert!(!kit_within(10_000, 10_501, 50));
        assert!(kit_within(10_000, 9_500, 50));
    }

    #[test]
    fn every_unit_of_the_rows_target_is_inside_its_vp_range_and_the_limit() {
        let data = HomeData::builtin().unwrap();
        let row = &data.patterns[0];
        let target = data
            .pattern_check
            .targets
            .iter()
            .find(|t| t.target == row.target)
            .unwrap();
        assert_eq!(target.units, ["Shieldline Engineers", "Salvage Crew"]);
        for name in &target.units {
            let u = unit(name);
            let before = vp(&u);
            let after = vp(&kitted(&u, &row.changes));
            assert!((row.vp_before_100.0..=row.vp_before_100.1).contains(&before));
            assert!(kit_within(
                before,
                after,
                data.pattern_check.kit_vp_limit_pm
            ));
            if name == "Salvage Crew" {
                assert_eq!((before, after), (9175, 9175));
            }
        }
    }
    #[test]
    fn the_pattern_row_is_loaded_with_avatars_10s_values() {
        let data = HomeData::builtin().unwrap();
        assert_eq!(data.pattern_check.kit_vp_limit_pm, 50);
        let r = &data.patterns[0];
        assert_eq!(r.id, "P-PLA-2d");
        assert_eq!(r.name, "Salt-packed Seals");
        assert_eq!(r.discovery, "PLA-2d");
        assert_eq!(r.kind, PatternKind::Kit);
        assert_eq!(r.target, "Engineer");
        assert_eq!(
            r.changes,
            [(UnitStat::SoldierHp, 10), (UnitStat::Damage, -1)]
        );
        assert_eq!(
            (r.vp_before_100, r.vp_after_change_pm),
            ((9175, 10000), (0, 0))
        );
        assert_eq!(
            (
                r.cost_aether,
                r.weight_lp,
                r.tier_gate,
                r.exclusive_days,
                r.stage
            ),
            (40, None, 2, (15, 30), 1)
        );
    }
}
