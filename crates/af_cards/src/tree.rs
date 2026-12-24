use crate::use_row::{Field, Use};
use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum DiscoveryKind {
    Held,
    Open,
    Capstone,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Playable {
    Data,
    Researchable,
    DataOnly,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cost {
    pub aether: i32,
    pub headroom_lp: i32,
    pub bench_days: u16,
}

#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TreeEntry {
    pub id: String,
    pub name: String,
    pub field: Field,
    pub tier: u8,
    pub kind: DiscoveryKind,
    pub known_at_start_by: Vec<String>,
    pub requires: Vec<String>,
    pub cost: Option<Cost>,
    pub what: String,
    pub common_use: Use,
    pub uses: Vec<Use>,
    pub first_playable: Playable,
}
impl TreeEntry {
    pub fn rows(&self) -> impl Iterator<Item = &Use> {
        std::iter::once(&self.common_use).chain(&self.uses)
    }
}
pub fn parse_tree(text: &str) -> Result<Vec<TreeEntry>, String> {
    crate::parse_rows(text)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::use_row::{Area, Duration::Perm, Effect, Measure::*, Object, PatternRef, Prop};
    const TREE: &str = include_str!("../../../data/home/tree_pla.ron");
    #[test]
    fn the_seven_planetary_rows_parse_in_file_order() {
        let tree = parse_tree(include_str!("../../../data/home/tree_pla.ron")).unwrap();
        let ids: Vec<&str> = tree.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "PLA-1a", "PLA-1b", "PLA-1c", "PLA-2a", "PLA-2b", "PLA-2c", "PLA-2d"
            ]
        );
        assert!(tree[..5].iter().all(|e| e.kind == DiscoveryKind::Held
            && e.first_playable == Playable::Data
            && e.uses.is_empty()));
    }
    #[test]
    fn long_count_is_open_researchable_and_costs_200_20_10() {
        // V2 L3378
        let lc = &parse_tree(TREE).unwrap()[5];
        assert_eq!(
            (lc.kind, lc.first_playable, lc.tier),
            (DiscoveryKind::Open, Playable::Researchable, 2)
        );
        assert_eq!(
            lc.cost,
            Some(Cost {
                aether: 200,
                headroom_lp: 20,
                bench_days: 10
            })
        );
        assert_eq!(
            lc.common_use.first_use,
            "The Count House posts 90 days of tides."
        );
        assert_eq!(lc.common_use.area, Area::Common);
    }
    #[test]
    fn long_counts_three_uses_carry_tree_bs_numbers() {
        let tree = parse_tree(TREE).unwrap();
        let [people, planet, science] = tree[5].uses.as_slice() else {
            panic!()
        };
        assert_eq!(people.object, Object::Service("Season Board".into()));
        assert_eq!(
            people.effects,
            [Effect::GleanPerDay {
                aether: 3,
                days: None
            }]
        );
        assert_eq!(people.measures, [(Hearth, 3, Perm), (Guard, -1, Perm)]);
        assert_eq!(
            (people.mark.as_deref(), people.prop),
            (Some("Open Almanac"), Some(Prop::Works))
        );
        assert_eq!(planet.object, Object::Work("Fallow Trim".into()));
        assert_eq!(
            planet.effects,
            [
                Effect::RemainingPerMending(6),
                Effect::GleanPerDay {
                    aether: -2,
                    days: None
                },
                Effect::Text
            ]
        );
        assert_eq!(
            planet.measures,
            [(Ground, 2, Perm), (Guard, 2, Perm), (Hearth, -1, Perm)]
        );
        assert_eq!(
            (planet.mark.as_deref(), planet.prop),
            (Some("Storm Watch"), Some(Prop::Scaffold))
        );
        assert_eq!(science.object, Object::Method("Season Tables".into()));
        assert_eq!(
            science.effects,
            [Effect::BenchDayDiscount {
                fields: vec![Field::PLA],
                tiers: vec![1, 2, 3, 4, 5],
                percent: 20
            }]
        );
        assert_eq!(science.measures, [(Guard, 1, Perm), (Share, -1, Perm)]);
        assert_eq!(
            (science.mark.as_deref(), science.prop),
            (None, Some(Prop::Hall))
        );
    }
    #[test]
    fn storm_salt_is_open_and_researchable_with_the_salt_packed_seals_pattern() {
        let tree = parse_tree(TREE).unwrap();
        let salt = &tree[6];
        assert_eq!(
            (salt.kind, salt.first_playable, salt.cost),
            (DiscoveryKind::Open, Playable::Researchable, tree[5].cost)
        );
        let war = &salt.uses[0];
        let pattern = PatternRef::Named("P-PLA-2d".into());
        assert_eq!(war.object, Object::Pattern(pattern.clone()));
        assert_eq!(war.effects, [Effect::Pattern(pattern)]);
        assert_eq!(war.measures, [(Guard, 2, Perm), (Share, -1, Perm)]);
    }
    #[test]
    fn an_unknown_field_in_a_row_is_refused() {
        assert!(
            parse_tree(&TREE.replacen("id:", "colour: 1, id:", 1))
                .unwrap_err()
                .contains("colour")
        );
    }
}
