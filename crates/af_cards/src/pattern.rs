use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum PatternKind {
    Kit,
    Machine,
    ArenaRule,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum UnitStat {
    SoldierHp,
    Damage,
    FireRatePm,
    RangeM,
    SpeedMps,
    Armour,
    SightM,
    Suppression,
}
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PatternRow {
    pub id: String,
    pub name: String,
    pub discovery: String,
    pub kind: PatternKind,
    pub target: String,
    pub changes: Vec<(UnitStat, i32)>,
    pub vp_before_100: (i64, i64),
    pub vp_after_change_pm: (i32, i32),
    pub cost_aether: i32,
    pub weight_lp: Option<i32>,
    pub tier_gate: u8,
    pub exclusive_days: (u16, u16),
    pub stage: u8,
    pub notes: String,
}
pub fn parse_patterns(text: &str) -> Result<Vec<PatternRow>, String> {
    crate::parse_rows(text)
}
