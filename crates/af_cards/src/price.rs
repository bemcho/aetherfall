use crate::{card::Card, use_row::*};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

pub type HalfPoints = i32;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Band {
    pub tiers: Vec<TierBand>,
    pub prices: Prices,
    pub forbidden_kinds: Vec<String>,
    pub shapes: Shapes,
    pub author_cap: u32,
    pub text: TextLimits,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TierBand {
    pub tier: u8,
    pub min_half: HalfPoints,
    pub max_half: HalfPoints,
    pub largest_rise: i32,
    pub limits: Limits,
    pub planet_caps: PlanetCaps,
    pub common_effect_max_half: Option<HalfPoints>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    pub remaining_once: i32,
    pub remaining_per_mending: i32,
    pub city_load_lp: i32,
    pub headroom_lp: i32,
    pub glean_per_day: i32,
    pub bench_day_percent: u8,
    pub aether_discount_percent: u8,
    pub hold_discount_lp: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanetCaps {
    pub once: i32,
    pub per_mending: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Prices {
    pub perm_half: i32,
    pub days_half: i32,
    pub half_price_days: Vec<u16>,
    pub remaining_once_cores: i32,
    pub remaining_per_mending_cores: i32,
    pub city_load_lp: i32,
    pub headroom_lp: i32,
    pub glean_aether: i32,
    pub bench_day: Vec<BenchDayPrice>,
    pub aether_discount: PercentPrice,
    pub hold_discount: LpPrice,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub enum MethodShape {
    Wide,
    Narrow,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shapes {
    pub movable: Vec<Measure>,
    pub war_guard: i32,
    pub method: MethodShape,
    pub method_cost_days: u16,
    pub method_small: MethodSmall,
    pub planet_rise: Measure,
    pub people_rises: Vec<Measure>,
    pub people_optional: Vec<String>,
    pub venture_cost: (Measure, i32, u16),
    pub venture_max_effects: u8,
    pub venture_sounding_tiers: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextLimits {
    pub max_words: u32,
    pub known_sentences: (u8, u8),
    pub found_sentences: (u8, u8),
    pub matters_sentences: (u8, u8),
    pub max_terms: u8,
    pub found_first_max_words: u32,
    pub known_max_words: u32,
    pub lead_max_words: u32,
    pub abbreviations: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BenchDayPrice {
    pub percent: u8,
    pub fields: u8,
    pub points: i32,
}
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PercentPrice {
    pub percent: u8,
    pub points: i32,
}
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LpPrice {
    pub lp: i32,
    pub points: i32,
}
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MethodSmall {
    pub glean_per_day: i32,
    pub hold_buildings_lp: i32,
}

impl Band {
    pub fn tier(&self, tier: u8) -> Option<&TierBand> {
        self.tiers.iter().find(|t| t.tier == tier)
    }
    fn forbidden(&self, e: &Effect) -> bool {
        self.forbidden_kinds.iter().any(|k| k == e.kind_name())
            || matches!(
                e,
                Effect::AetherDiscount {
                    target: DiscountTarget::KeelParts,
                    ..
                } | Effect::HoldDiscount {
                    target: HoldTarget::KeelParts,
                    ..
                }
            )
    }
    fn allowed<'a>(&self, u: &'a Use) -> Vec<&'a Effect> {
        u.effects.iter().filter(|e| !self.forbidden(e)).collect()
    }
}

pub fn parse_band(text: &str) -> Result<Band, String> {
    ron::from_str(text).map_err(|e| e.to_string())
}
pub fn builtin_band() -> Band {
    parse_band(include_str!("../../../data/cards/bands.ron")).expect("data/cards/bands.ron")
}

pub fn forbidden_findings(u: &Use, band: &Band) -> Vec<String> {
    let mut findings = Vec::new();
    if u.keel_part.is_some() {
        findings.push(format!("{}: forbidden keel_part", u.id))
    }
    for e in &u.effects {
        if band.forbidden(e) {
            findings.push(format!("{}: forbidden {e:?}", u.id))
        }
    }
    findings
}

pub fn price_use(u: &Use, band: &Band) -> Result<HalfPoints, String> {
    if let Some(reason) = forbidden_findings(u, band).into_iter().next() {
        return Err(reason);
    }
    price_allowed(u, &band.allowed(u), &band.prices)
}

fn price_allowed(u: &Use, effects: &[&Effect], prices: &Prices) -> Result<HalfPoints, String> {
    let mut total = 0_i128;
    for &(_, value, duration) in &u.measures {
        let unit = match duration {
            Duration::Perm => prices.perm_half,
            Duration::Days(n) if prices.half_price_days.contains(&n) => prices.days_half,
            _ => return Err(format!("unpriced duration {duration:?}")),
        };
        total += i128::from(unit) * i128::from(value);
    }
    for e in effects {
        total += i128::from(effect_price(e, prices)?);
    }
    total.try_into().map_err(|_| "price overflow".into())
}

fn scaled(value: i64, step: i32, points: i32) -> Option<HalfPoints> {
    let unit = i64::from(step);
    let half = value.checked_mul(i64::from(points))?.checked_mul(2)?;
    if unit <= 0 || half % unit != 0 {
        return None;
    }
    (half / unit).try_into().ok()
}

fn effect_price(e: &Effect, p: &Prices) -> Result<HalfPoints, String> {
    use Effect::*;
    let steps = |value: i64, step: i32| {
        let unit = i64::from(step);
        if unit <= 0 || value % unit != 0 {
            return None;
        }
        scaled(value, step, 1)
    };
    match e {
        RemainingOnce(n) if *n > 0 => steps(i64::from(*n), p.remaining_once_cores),
        RemainingPerMending(n) if *n > 0 => steps(i64::from(*n), p.remaining_per_mending_cores),
        CityLoad(n) if *n < 0 => steps(-i64::from(*n), p.city_load_lp),
        Headroom(n) if *n > 0 => steps(i64::from(*n), p.headroom_lp),
        GleanPerDay { aether, days: None } => steps(i64::from(*aether), p.glean_aether),
        BenchDayDiscount {
            fields, percent, ..
        } => {
            let field_count = fields.iter().collect::<BTreeSet<_>>().len();
            p.bench_day
                .iter()
                .find(|b| b.percent == *percent && usize::from(b.fields) == field_count)
                .and_then(|b| b.points.checked_mul(2))
        }
        AetherDiscount {
            amount: Discount::Percent(n),
            days: None,
            ..
        } if *n > 0 => scaled(
            i64::from(*n),
            i32::from(p.aether_discount.percent),
            p.aether_discount.points,
        ),
        HoldDiscount { lp, .. } if *lp > 0 => {
            scaled(i64::from(*lp), p.hold_discount.lp, p.hold_discount.points)
        }
        Pattern(_) | Text => Some(0),
        _ => None,
    }
    .ok_or_else(|| format!("unpriced {e:?}"))
}

impl Limits {
    fn exceeded(&self, e: &Effect) -> bool {
        use Effect::*;
        match e {
            RemainingOnce(n) => *n > self.remaining_once,
            RemainingPerMending(n) => *n > self.remaining_per_mending,
            CityLoad(n) => *n < self.city_load_lp,
            Headroom(n) => *n > self.headroom_lp,
            GleanPerDay { aether, .. } => *aether > self.glean_per_day,
            BenchDayDiscount { percent, .. } => *percent > self.bench_day_percent,
            AetherDiscount {
                amount: Discount::Percent(n),
                ..
            } => *n > self.aether_discount_percent,
            HoldDiscount { lp, .. } => *lp > self.hold_discount_lp,
            _ => false,
        }
    }
}

fn single_cost(u: &Use) -> Option<Measure> {
    let mut costs = u.measures.iter().filter(|m| m.1 < 0);
    match (costs.next(), costs.next()) {
        (Some((measure, -1, _)), None) => Some(*measure),
        _ => None,
    }
}

pub fn band_findings(u: &Use, tier: u8, band: &Band) -> Vec<String> {
    let Some(t) = band.tier(tier) else {
        return vec![];
    };
    let effects = band.allowed(u);
    let mut findings = Vec::new();
    match price_allowed(u, &effects, &band.prices) {
        Err(reason) => findings.push(format!("{}: {reason}", u.id)),
        Ok(n) if u.area != Area::War && !(t.min_half..=t.max_half).contains(&n) => {
            findings.push(format!("{}: {n} half-points outside tier {tier}", u.id))
        }
        _ => {}
    }
    for e in effects {
        if t.limits.exceeded(e) {
            findings.push(format!("{}: {e:?} exceeds tier {tier} limit", u.id))
        }
    }
    let mut rises = BTreeMap::<Measure, i128>::new();
    for &(measure, value, _) in &u.measures {
        if value > 0 {
            *rises.entry(measure).or_default() += i128::from(value);
        }
    }
    if rises
        .values()
        .any(|&rise| rise > i128::from(t.largest_rise))
    {
        findings.push(format!("{}: rise exceeds {}", u.id, t.largest_rise))
    }
    let max_rise = band
        .tiers
        .iter()
        .map(|tier| tier.largest_rise)
        .max()
        .unwrap_or(t.largest_rise);
    match single_cost(u) {
        None => findings.push(format!("{}: expected one cost of -1", u.id)),
        Some(cost) if rises.get(&cost) == Some(&i128::from(max_rise)) => {
            findings.push(format!(
                "{}: a rise of {max_rise} must lower another measure",
                u.id
            ));
        }
        Some(_) => {}
    }
    findings
}

pub fn shape_findings(card: &Card, band: &Band) -> Vec<String> {
    let Some(game) = &card.game else {
        return vec![];
    };
    let Some(tier) = band.tier(game.tier) else {
        return vec![];
    };
    if game.primer_of.is_some() {
        return vec![];
    }
    let mut findings = Vec::new();
    if let Some(common) = &game.common_use
        && common.area != Area::Common
    {
        findings.push(format!("{}: common use must have area Common", common.id));
    }
    for u in game.uses.iter().chain(&game.common_use) {
        let shapes = &band.shapes;
        if u.measures.iter().any(|m| !shapes.movable.contains(&m.0)) {
            findings.push(format!("{}: {:?} moves a restricted measure", u.id, u.area));
        }
        if u.sounding && u.area != Area::Horizon {
            findings.push(format!("{}: {:?} cannot be a sounding", u.id, u.area));
        }
        let effects = band.allowed(u);
        let valid = match u.area {
            Area::War => war(u, &effects, shapes),
            Area::Science => method(u, &effects, shapes),
            Area::Planet => planet(u, &effects, shapes, tier),
            Area::People => people(u, &effects, shapes),
            Area::Horizon => venture(u, &effects, shapes, tier.tier),
            Area::Common => common(u, &effects, tier, &band.prices),
        };
        if !valid {
            findings.push(format!(
                "{}: invalid {:?} effects or measures",
                u.id, u.area
            ))
        }
    }
    findings
}

fn war(u: &Use, effects: &[&Effect], s: &Shapes) -> bool {
    single_cost(u).is_some()
        && u.measures.len() == 2
        && u.measures
            .iter()
            .any(|m| m.0 == Measure::Guard && m.1 == s.war_guard)
        && matches!(
            effects,
            [Effect::Pattern(PatternRef::Field)] | [Effect::Text]
        )
}

fn same_members<T: Eq>(a: &[T], b: &[T]) -> bool {
    a.iter().all(|v| b.contains(v)) && b.iter().all(|v| a.contains(v))
}

fn same_target(a: &DiscountTarget, b: &DiscountTarget) -> bool {
    match (a, b) {
        (
            DiscountTarget::Research { fields, tiers },
            DiscountTarget::Research {
                fields: other_fields,
                tiers: other_tiers,
            },
        ) => same_members(fields, other_fields) && same_members(tiers, other_tiers),
        _ => a == b,
    }
}

fn method(u: &Use, effects: &[&Effect], s: &Shapes) -> bool {
    let cost = match u.measures.as_slice() {
        [(_, -1, Duration::Days(n))] => *n == s.method_cost_days,
        [(Measure::Share, -1, Duration::Perm)] => true,
        _ => false,
    };
    if !cost || !(1..=2).contains(&effects.len()) {
        return false;
    }
    let mut bench = false;
    let mut discount = None;
    let mut small = false;
    for &effect in effects {
        match effect {
            Effect::BenchDayDiscount { .. } if !bench => bench = true,
            Effect::AetherDiscount { target, .. }
                if discount.is_none_or(|prior| {
                    s.method == MethodShape::Wide && !same_target(prior, target)
                }) =>
            {
                discount = Some(target)
            }
            Effect::GleanPerDay { aether, days: None }
                if *aether == s.method_small.glean_per_day =>
            {
                small = true
            }
            Effect::HoldDiscount {
                target: HoldTarget::Buildings,
                lp,
            } if *lp == s.method_small.hold_buildings_lp => small = true,
            _ => return false,
        }
    }
    !small || (s.method == MethodShape::Wide && discount.is_some())
}

fn planet(u: &Use, effects: &[&Effect], s: &Shapes, t: &TierBand) -> bool {
    if single_cost(u).is_none()
        || u.measures.len() != 2
        || !u
            .measures
            .contains(&(s.planet_rise, t.largest_rise, Duration::Perm))
    {
        return false;
    }
    match effects {
        [Effect::RemainingOnce(n)] => *n <= t.planet_caps.once,
        [Effect::RemainingPerMending(n)] => *n <= t.planet_caps.per_mending,
        _ => false,
    }
}

fn people(u: &Use, effects: &[&Effect], s: &Shapes) -> bool {
    single_cost(u).is_some()
        && u.measures.len() >= 2
        && u.measures
            .iter()
            .all(|m| m.1 < 0 || (m.1 > 0 && s.people_rises.contains(&m.0)))
        && effects.len() <= 1
        && effects
            .iter()
            .all(|e| s.people_optional.iter().any(|k| k == e.kind_name()))
}

fn venture(u: &Use, effects: &[&Effect], s: &Shapes, tier: u8) -> bool {
    let (measure, amount, days) = s.venture_cost;
    let cost = (measure, amount, Duration::Days(days));
    (1..=usize::from(s.venture_max_effects)).contains(&effects.len())
        && (u.sounding || !s.venture_sounding_tiers.contains(&tier))
        && u.measures.contains(&cost)
        && u.measures.len() <= 2
        && u.measures.iter().filter(|m| m.1 != 1).count() == 1
}

fn common(u: &Use, effects: &[&Effect], t: &TierBand, p: &Prices) -> bool {
    if !u.measures.is_empty() {
        return false;
    }
    match effects {
        [Effect::Text] => true,
        [effect] => t
            .common_effect_max_half
            .is_some_and(|max| effect_price(effect, p).is_ok_and(|price| price <= max)),
        _ => false,
    }
}
