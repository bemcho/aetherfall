//! Steps 6 and 8 of ADD 4.4: the row of the menu each area of a Braid gets, and the Drill.

use super::tables::{BraidTables, MenuRow, Slot};
use super::{Quota, area_name, raises, use_in};
use crate::card::Card;
use crate::hash::{HashValue, h};
use crate::use_row::{Area, DiscountTarget, Duration, Effect, Field, Measure, Use};
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::BTreeSet;

type MeasureChange = (Measure, i32, Duration);

/// ADD L248: what a Drill costs when neither parent's War use says.
const DEFAULT_WAR_COST: Measure = Measure::Hearth;

/// A kind of effect as the filters compare it, without its size (ADD L236). The named kinds are
/// those a Braid can carry (ADD L297); a parent may carry others.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub enum Kind {
    AetherDiscount,
    GleanPerDay,
    HoldDiscount,
    RemainingOnce,
    RemainingPerMending,
    CityLoad,
    Headroom,
    Other(String),
}

/// How an area came by its row (ADD L214).
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UseReceipt {
    pub area: Area,
    /// The id of the menu row.
    pub row: String,
    /// The graft lent its kind of effect.
    pub kind_lent: bool,
    /// The stem lent a measure.
    pub measures_lent: bool,
    /// The row carries a kind that neither parent carries.
    pub new_kind: bool,
    /// The letters of the filters that would have left no row (ADD L250).
    pub skipped: Vec<char>,
}

/// The kinds of some effects. A bench-day discount reads as an Aether discount, and `Text` and
/// `Pattern` do not count (ADD L236).
pub fn kinds(effects: &[Effect]) -> BTreeSet<Kind> {
    effects.iter().filter_map(kind).collect()
}

fn kind(effect: &Effect) -> Option<Kind> {
    match effect {
        Effect::Text | Effect::Pattern(_) => None,
        Effect::AetherDiscount { .. } | Effect::BenchDayDiscount { .. } => {
            Some(Kind::AetherDiscount)
        }
        Effect::GleanPerDay { .. } => Some(Kind::GleanPerDay),
        Effect::HoldDiscount { .. } => Some(Kind::HoldDiscount),
        Effect::RemainingOnce(_) => Some(Kind::RemainingOnce),
        Effect::RemainingPerMending(_) => Some(Kind::RemainingPerMending),
        Effect::CityLoad(_) => Some(Kind::CityLoad),
        Effect::Headroom(_) => Some(Kind::Headroom),
        other => Some(Kind::Other(other.kind_name().into())),
    }
}

/// The kinds a parent carries in any use, War and the common use included (ADD L236).
pub fn carried(card: &Card) -> BTreeSet<Kind> {
    kinds_where(card, |_| true)
}

fn kinds_where(card: &Card, counts: impl Fn(&Use) -> bool) -> BTreeSet<Kind> {
    card.game
        .iter()
        .flat_map(|game| game.uses.iter().chain(&game.common_use))
        .filter(|u| counts(u))
        .flat_map(|u| kinds(&u.effects))
        .collect()
}

/// Step 7 (ADD L249): the row with its slots F, M and the War cost filled.
pub fn fill(
    row: &MenuRow,
    field: Field,
    m: Measure,
    war_cost: Measure,
) -> (Vec<Effect>, Vec<MeasureChange>) {
    let effects = row.effects.iter().map(|e| fill_field(e, field)).collect();
    (effects, fill_measures(row, m, war_cost))
}

fn fill_field(effect: &Effect, field: Field) -> Effect {
    let mut filled = effect.clone();
    if let Effect::AetherDiscount {
        target: DiscountTarget::Research { fields, .. },
        ..
    } = &mut filled
        && fields.is_empty()
    {
        fields.push(field);
    }
    filled
}

fn fill_measures(row: &MenuRow, m: Measure, war_cost: Measure) -> Vec<MeasureChange> {
    row.measures
        .iter()
        .map(|&(slot, by, lasts)| {
            let measure = match slot {
                Slot::Is(measure) => measure,
                Slot::M => m,
                Slot::WarCost => war_cost,
            };
            (measure, by, lasts)
        })
        .collect()
}

/// Whether a filled row, given as its effects, measures and `sounding` flag, does what the use
/// does. The order of the effects and of the measures does not matter (ADD L238).
pub fn rows_equal(a: (&[Effect], &[MeasureChange], bool), b: &Use) -> bool {
    let (effects, measures, sounding) = a;
    sounding == b.sounding
        && same_multiset(effects, &b.effects)
        && same_multiset(measures, &b.measures)
}

fn same_multiset<T: PartialEq>(a: &[T], b: &[T]) -> bool {
    let count = |list: &[T], item: &T| list.iter().filter(|other| *other == item).count();
    a.len() == b.len() && a.iter().all(|item| count(a, item) == count(b, item))
}

/// A legal row with its slots filled.
struct Filled<'t> {
    id: &'t str,
    effects: Vec<Effect>,
    measures: Vec<MeasureChange>,
    sounding: bool,
}

impl Filled<'_> {
    fn kinds(&self) -> BTreeSet<Kind> {
        kinds(&self.effects)
    }

    fn equals(&self, parents_use: &Use) -> bool {
        rows_equal((&self.effects, &self.measures, self.sounding), parents_use)
    }

    /// How many of the row's kinds the graft lends. A graft with no effect to lend scores the rows
    /// that have none (ADD L253).
    fn kind_score(&self, lent: &BTreeSet<Kind>) -> usize {
        let kinds = self.kinds();
        if lent.is_empty() {
            usize::from(kinds.is_empty())
        } else {
            kinds.intersection(lent).count()
        }
    }

    /// How many of the measures the row raises the stem's use raises too (ADD L255).
    fn measure_score(&self, stems_use: Option<&Use>) -> usize {
        let Some(stems_use) = stems_use else { return 0 };
        self.measures
            .iter()
            .filter(|&&(measure, by, _)| by > 0 && raises(stems_use, measure))
            .count()
    }

    fn new_kinds(&self, carried: &BTreeSet<Kind>) -> usize {
        self.kinds().difference(carried).count()
    }
}

/// Step 8 (ADD L250 to L256): the menu row for an area other than War.
///
/// `None` for War, whose use comes from [`drill`], and when the menu holds no row of that area and
/// tier: the tables of cut 1 stop at tier 2.
#[expect(
    clippy::too_many_arguments,
    reason = "the interface of M20 plan Task 7 is binding"
)]
pub fn pick_row(
    area: Area,
    t: u8,
    key: u64,
    stem: &Card,
    graft: &Card,
    q: Quota,
    m: Measure,
    field: Field,
    tables: &BraidTables,
) -> Option<UseReceipt> {
    if area == Area::War {
        return None;
    }
    let legal = legal_rows(area, t, field, m, tables);
    let stems_use = use_in(stem, area);
    let lent = lent_kinds(graft, area);
    let mut carried_by_either = carried(stem);
    carried_by_either.extend(carried(graft));

    let mut sieve = Sieve::over(&legal);
    sieve.apply('a', scarce_kinds(&sieve.rows, &carried_by_either, q));
    sieve.apply('b', no_copy(&sieve.rows, stems_use, use_in(graft, area)));
    sieve.apply('c', graft_lends_kind(&sieve.rows, &lent));
    sieve.apply('d', nothing_from_nowhere(&sieve.rows, &carried_by_either));
    sieve.apply('e', stem_lends_measures(&sieve.rows, stems_use));
    let row = break_tie(&sieve.rows, key, area)?;
    Some(UseReceipt {
        area,
        row: row.id.into(),
        kind_lent: row.kind_score(&lent) > 0,
        measures_lent: row.measure_score(stems_use) > 0,
        new_kind: row.new_kinds(&carried_by_either) > 0,
        skipped: sieve.skipped,
    })
}

/// The menu's rows of the area and tier, filled and sorted by id.
fn legal_rows(
    area: Area,
    t: u8,
    field: Field,
    m: Measure,
    tables: &BraidTables,
) -> Vec<Filled<'_>> {
    let mut rows: Vec<Filled> = tables
        .menu
        .iter()
        .filter(|row| row.area == area && row.tier == t)
        .map(|row| {
            let (effects, measures) = fill(row, field, m, DEFAULT_WAR_COST);
            Filled {
                id: &row.id,
                effects,
                measures,
                sounding: row.sounding,
            }
        })
        .collect();
    rows.sort_by_key(|row| row.id);
    rows
}

/// Kg of ADD L253: the kinds of the graft's use in the area, or of everything it has outside War
/// when it has none there. An empty set is "no effect".
fn lent_kinds(graft: &Card, area: Area) -> BTreeSet<Kind> {
    match use_in(graft, area) {
        Some(grafts_use) => kinds(&grafts_use.effects),
        None => kinds_where(graft, |u| u.area != Area::War),
    }
}

/// The rows still in play, and the letters of the filters that were skipped.
struct Sieve<'r> {
    rows: Vec<&'r Filled<'r>>,
    skipped: Vec<char>,
}

impl<'r> Sieve<'r> {
    fn over(legal: &'r [Filled<'r>]) -> Self {
        Self {
            rows: legal.iter().collect(),
            skipped: vec![],
        }
    }

    /// Takes what a filter kept. A filter that would leave no row is skipped (ADD L250).
    fn apply(&mut self, letter: char, kept: Vec<&'r Filled<'r>>) {
        if kept.is_empty() {
            self.skipped.push(letter);
        } else {
            self.rows = kept;
        }
    }
}

/// Filter (a), ADD L251.
fn scarce_kinds<'r>(
    rows: &[&'r Filled<'r>],
    carried: &BTreeSet<Kind>,
    q: Quota,
) -> Vec<&'r Filled<'r>> {
    let barred: Vec<Kind> = [
        (Kind::Headroom, q.headroom),
        (Kind::RemainingPerMending, q.per_mending),
    ]
    .into_iter()
    .filter(|(kind, within_quota)| !(*within_quota && carried.contains(kind)))
    .map(|(kind, _)| kind)
    .collect();
    keep(rows, |row| {
        let kinds = row.kinds();
        !barred.iter().any(|kind| kinds.contains(kind))
    })
}

/// Filter (b), ADD L252.
fn no_copy<'r>(
    rows: &[&'r Filled<'r>],
    stems_use: Option<&Use>,
    grafts_use: Option<&Use>,
) -> Vec<&'r Filled<'r>> {
    let parents_uses = [stems_use, grafts_use];
    keep(rows, |row| {
        !parents_uses.iter().flatten().any(|u| row.equals(u))
    })
}

/// Filter (c), ADD L253.
fn graft_lends_kind<'r>(rows: &[&'r Filled<'r>], lent: &BTreeSet<Kind>) -> Vec<&'r Filled<'r>> {
    keep_highest(rows, |row| row.kind_score(lent))
}

/// Filter (d), ADD L254.
fn nothing_from_nowhere<'r>(
    rows: &[&'r Filled<'r>],
    carried: &BTreeSet<Kind>,
) -> Vec<&'r Filled<'r>> {
    keep_highest(rows, |row| Reverse(row.new_kinds(carried)))
}

/// Filter (e), ADD L255. Without a use of the stem in the area every row scores the same.
fn stem_lends_measures<'r>(
    rows: &[&'r Filled<'r>],
    stems_use: Option<&Use>,
) -> Vec<&'r Filled<'r>> {
    keep_highest(rows, |row| row.measure_score(stems_use))
}

/// Filter (f), ADD L256. `None` when there is no row at all.
fn break_tie<'r>(rows: &[&'r Filled<'r>], key: u64, area: Area) -> Option<&'r Filled<'r>> {
    let hash = h(&[HashValue::Int(key), HashValue::Str(area_name(area))]);
    let number = hash.checked_rem(rows.len() as u64)?;
    Some(rows[number as usize])
}

fn keep<'r>(rows: &[&'r Filled<'r>], stays: impl Fn(&Filled<'r>) -> bool) -> Vec<&'r Filled<'r>> {
    rows.iter().copied().filter(|row| stays(row)).collect()
}

fn keep_highest<'r, S: Ord>(
    rows: &[&'r Filled<'r>],
    score: impl Fn(&Filled<'r>) -> S,
) -> Vec<&'r Filled<'r>> {
    let best = rows.iter().map(|row| score(row)).max();
    keep(rows, |row| Some(score(row)) == best)
}

/// Step 6 (ADD L248): what a Braid's War use does. It is always a Drill, at the stem's War cost,
/// else the graft's, else Hearth −1.
pub fn drill(
    t: u8,
    stem: &Card,
    graft: &Card,
    tables: &BraidTables,
) -> (Vec<Effect>, Vec<MeasureChange>) {
    let row = tables.drill();
    let cost = war_cost(stem)
        .or_else(|| war_cost(graft))
        .unwrap_or(DEFAULT_WAR_COST);
    let glean = tables.drill_glean.iter().find(|&&(tier, _)| tier == t);
    let mut effects = row.effects.clone();
    effects.extend(glean.map(|&(_, aether)| Effect::GleanPerDay { aether, days: None }));
    (effects, fill_measures(row, Measure::Guard, cost))
}

/// The card's War cost, if it is one a Drill may take: Hearth −1 or Share −1 (ADD L248).
fn war_cost(card: &Card) -> Option<Measure> {
    use_in(card, Area::War)?
        .measures
        .iter()
        .find_map(|&change| match change {
            (measure @ (Measure::Hearth | Measure::Share), -1, Duration::Perm) => Some(measure),
            _ => None,
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::braid::fixtures::{fx, fx_with, linked_readings, tables, tags};
    use crate::braid::{BraidInput, areas, default_bond, key, tier, venture_measure};
    use crate::card::GameHalf;

    const OPEN: Quota = Quota {
        headroom: true,
        per_mending: true,
    };

    /// The area the graft's covenant named: ADD L466 for the Materials pair, else none.
    fn covenant_of(graft: &Card) -> Option<Area> {
        match graft.id.as_str() {
            "test:braid-water" => Some(Area::Horizon),
            "test:braid-mortar" => Some(Area::People),
            _ => None,
        }
    }

    /// The tier-2 pick on ADD's example seed (ADD L434) and the pair's default bond.
    fn pick_with(q: Quota, area: Area, stem: &Card, graft: &Card) -> UseReceipt {
        let key = key(&BraidInput {
            seed: 0x0A37_F0E5_D00D_2026,
            stem,
            graft,
            bond: default_bond(stem, graft, &tags()),
            covenant_area: covenant_of(graft),
            quota: q,
            faction: "Slatehand",
        });
        let m = venture_measure(key, stem, graft);
        let field = stem.game.as_ref().unwrap().field;
        pick_row(area, 2, key, stem, graft, q, m, field, &tables()).unwrap()
    }

    fn pick2(area: Area, stem: &str, graft: &str) -> UseReceipt {
        pick_with(OPEN, area, &fx(stem), &fx(graft))
    }

    fn use_at(game: &mut GameHalf, area: Area) -> &mut Use {
        game.uses.iter_mut().find(|u| u.area == area).unwrap()
    }

    fn menu_row(id: &str) -> MenuRow {
        let menu = tables().menu;
        menu.into_iter().find(|row| row.id == id).unwrap()
    }

    // ADD Example 2, reading 1 (ADD L468 to L474)

    #[test]
    fn mortar_on_water_gives_pln_2b_with_filter_b_skipped() {
        // ADD L473: both legal rows are the parents' own; the graft lends RemainingOnce and the
        // stem's Work raises Ground too
        assert_eq!(
            pick2(Area::Planet, "Self-healing Mortar", "Water From Air"),
            UseReceipt {
                area: Area::Planet,
                row: "PLN-2b".into(),
                kind_lent: true,
                measures_lent: true,
                new_kind: false,
                skipped: vec!['b'],
            }
        );
    }

    #[test]
    fn mortar_on_water_gives_hor_2e_from_the_grafts_glean() {
        // ADD L474: HOR-2a with M = Share is the graft's own row; the stem has no Venture
        assert_eq!(
            pick2(Area::Horizon, "Self-healing Mortar", "Water From Air"),
            UseReceipt {
                area: Area::Horizon,
                row: "HOR-2e".into(),
                kind_lent: true,
                measures_lent: false,
                new_kind: false,
                skipped: vec![],
            }
        );
    }

    #[test]
    fn mortar_on_water_war_is_a_drill_with_the_stems_cost_and_no_glean_at_tier_2() {
        // ADD L472
        let (effects, measures) = drill(
            2,
            &fx("Self-healing Mortar"),
            &fx("Water From Air"),
            &tables(),
        );
        assert_eq!(effects, [Effect::Text]);
        assert_eq!(
            measures,
            [
                (Measure::Guard, 2, Duration::Perm),
                (Measure::Hearth, -1, Duration::Perm)
            ]
        );
    }

    // ADD Example 2, reading 2 (ADD L478)

    #[test]
    fn water_on_mortar_planet_copies_mortars_pln_2a() {
        let planet = pick2(Area::Planet, "Water From Air", "Self-healing Mortar");
        assert_eq!((planet.row.as_str(), planet.skipped), ("PLN-2a", vec!['b']));
    }

    #[test]
    fn water_on_mortar_leaves_two_ties_to_the_hash() {
        // SCI-2d ties with SCI-2e and PEO-2a with PEO-2b. H(k, area) worked out from ADD L230
        // apart from this crate is even for both areas with the fixture's ids, so the first wins.
        let science = pick2(Area::Science, "Water From Air", "Self-healing Mortar");
        assert_eq!(science.row, "SCI-2d");
        let people = pick2(Area::People, "Water From Air", "Self-healing Mortar");
        assert_eq!(people.row, "PEO-2a");
    }

    #[test]
    fn every_number_of_a_tie_can_come_out() {
        // ADD L256, L478: only the key moves
        let (water, mortar) = (fx("Water From Air"), fx("Self-healing Mortar"));
        let rows: BTreeSet<String> = (0..32)
            .map(|key| {
                let (m, field, tables) = (Measure::Share, Field::MAT, tables());
                pick_row(
                    Area::People,
                    2,
                    key,
                    &water,
                    &mortar,
                    OPEN,
                    m,
                    field,
                    &tables,
                )
                .unwrap()
                .row
            })
            .collect();
        assert_eq!(rows, BTreeSet::from(["PEO-2a", "PEO-2b"].map(String::from)));
    }

    // The Storm (V3 L4185) and the Twist (V3 L4168), worked by ADD 4.4

    #[test]
    fn storm_on_twist_planet_is_pln_2b_and_people_is_peo_2a_the_no_effect_row() {
        let (storm, twist) = ("A Shrinking Storm", "Twist Before Breaking");
        // (b) drops PLN-2a, the Storm's own
        let planet = pick2(Area::Planet, storm, twist);
        assert_eq!((planet.row.as_str(), planet.skipped), ("PLN-2b", vec![]));
        // the Twist's Service, PEO-2b, has no effect; (b) drops it and PEO-2a alone has none
        let people = pick2(Area::People, storm, twist);
        assert_eq!((people.row.as_str(), people.kind_lent), ("PEO-2a", true));
    }

    #[test]
    fn twist_on_storm_science_is_sci_2d_and_horizon_is_hor_2e() {
        let (twist, storm) = ("Twist Before Breaking", "A Shrinking Storm");
        // SCI-2e is the Storm's own; SCI-2d carries both kinds it lends and SCI-2c one
        assert_eq!(pick2(Area::Science, twist, storm).row, "SCI-2d");
        assert_eq!(pick2(Area::Horizon, twist, storm).row, "HOR-2e");
    }

    // The filters one by one

    #[test]
    fn a_closed_quota_bars_the_scarce_kinds_a_parent_carries() {
        // ADD L251. A Water that also carries Headroom lends it to the Mortar's Service.
        let mortar = fx("Self-healing Mortar");
        let water = fx_with("Water From Air", |game| {
            game.common_use.as_mut().unwrap().effects = vec![Effect::Headroom(20)];
        });
        let people = |q| pick_with(q, Area::People, &mortar, &water);
        assert_eq!(people(OPEN).row, "PEO-2d");
        let closed = people(Quota {
            headroom: false,
            per_mending: true,
        });
        assert_ne!(closed.row, "PEO-2d");
        assert_eq!(closed.skipped, Vec::<char>::new());

        // With RemainingPerMending barred, the Water's own PLN-2b is the only row left.
        let no_mending = Quota {
            headroom: true,
            per_mending: false,
        };
        let planet = pick_with(
            no_mending,
            Area::Planet,
            &fx("Water From Air"),
            &fx("Self-healing Mortar"),
        );
        assert_eq!(
            (planet.row.as_str(), planet.kind_lent, planet.skipped),
            ("PLN-2b", false, vec!['b'])
        );
    }

    #[test]
    fn without_a_parent_that_carries_headroom_no_headroom_row_is_chosen() {
        // ADD L251: PEO-2d is out before the other filters run
        let (climate, storm) = (fx("A climate card"), fx("A Shrinking Storm"));
        let carries: BTreeSet<Kind> = &carried(&climate) | &carried(&storm);
        assert!(!carries.contains(&Kind::Headroom));
        let tables = tables();
        let legal = legal_rows(Area::People, 2, Field::PLA, Measure::Guard, &tables);
        let rows: Vec<&Filled> = legal.iter().collect();
        let kept: Vec<&str> = scarce_kinds(&rows, &carries, OPEN)
            .iter()
            .map(|row| row.id)
            .collect();
        assert_eq!(kept, ["PEO-2a", "PEO-2b", "PEO-2c", "PEO-2e"]);
    }

    #[test]
    fn the_stem_lends_its_measures_where_the_kinds_decide_nothing() {
        // ADD L253 to L255. The climate card's Service raises Hearth and Share with HoldDiscount.
        // The Storm has none and lends no kind of these rows; (d) drops CityLoad; PEO-2a raises
        // both measures and PEO-2b only Hearth.
        assert_eq!(
            pick2(Area::People, "A climate card", "A Shrinking Storm"),
            UseReceipt {
                area: Area::People,
                row: "PEO-2a".into(),
                kind_lent: false,
                measures_lent: true,
                new_kind: false,
                skipped: vec![],
            }
        );
    }

    #[test]
    fn a_kind_from_neither_parent_comes_out_only_when_the_menu_runs_out() {
        // ADD L254, L516. With the stem on PEO-2a and the graft on PEO-2b both rows without an
        // effect are copies. CityLoad and HoldDiscount are new alike; PEO-2e raises both of the
        // stem's measures and PEO-2c one.
        let stem = fx_with("A climate card", |game| {
            let service = use_at(game, Area::People);
            (service.effects, service.measures) = fill(
                &menu_row("PEO-2a"),
                Field::PLA,
                Measure::Guard,
                Measure::Hearth,
            );
        });
        let people = pick_with(OPEN, Area::People, &stem, &fx("Twist Before Breaking"));
        assert_eq!(
            people,
            UseReceipt {
                area: Area::People,
                row: "PEO-2e".into(),
                kind_lent: false,
                measures_lent: true,
                new_kind: true,
                skipped: vec![],
            }
        );
    }

    #[test]
    fn an_area_and_tier_with_no_menu_row_gives_none() {
        let (storm, twist) = (fx("A Shrinking Storm"), fx("Twist Before Breaking"));
        let at_tier = |t| {
            let (m, field, tables) = (Measure::Guard, Field::PLA, tables());
            pick_row(Area::Planet, t, 1, &storm, &twist, OPEN, m, field, &tables)
        };
        assert!(at_tier(2).is_some());
        assert_eq!(at_tier(3), None);
    }

    #[test]
    fn war_gets_no_picked_row_though_the_menu_holds_the_drill() {
        // ADD L248: a Drill comes from `drill`
        let drill_row = menu_row("DRILL");
        assert_eq!((drill_row.area, drill_row.tier), (Area::War, 2));
        let (mortar, water) = (fx("Self-healing Mortar"), fx("Water From Air"));
        let (m, field, tables) = (Measure::Share, Field::MAT, tables());
        let picked = pick_row(Area::War, 2, 1, &mortar, &water, OPEN, m, field, &tables);
        assert_eq!(picked, None);
    }

    #[test]
    fn every_linked_pair_gets_a_menu_row_for_each_area_but_war() {
        let (tags, tables) = (tags(), tables());
        for (stem, graft, bond) in linked_readings() {
            let (stems_game, grafts_game) =
                (stem.game.as_ref().unwrap(), graft.game.as_ref().unwrap());
            let t = tier(stems_game.tier, grafts_game.tier);
            let (areas, _swap) = areas(&stem, bond.as_deref(), None, &tags);
            let reading = format!("{} on {}, {bond:?}", stem.id, graft.id);
            let key = key(&BraidInput {
                seed: 1,
                stem: &stem,
                graft: &graft,
                bond,
                covenant_area: None,
                quota: OPEN,
                faction: "Tidewarden",
            });
            let m = venture_measure(key, &stem, &graft);
            for area in areas.into_iter().filter(|&area| area != Area::War) {
                let field = stems_game.field;
                let picked = pick_row(area, t, key, &stem, &graft, OPEN, m, field, &tables)
                    .unwrap_or_else(|| panic!("{reading}: no row for {area:?}"));
                let row = menu_row(&picked.row);
                assert_eq!((row.area, row.tier), (area, t), "{reading}");
            }
        }
    }

    // Kinds, filling, equality and the Drill

    #[test]
    fn bench_day_discount_counts_as_aether_discount() {
        // ADD L236
        assert_eq!(
            carried(&fx("Twist Before Breaking")),
            BTreeSet::from([Kind::AetherDiscount, Kind::RemainingOnce])
        );
    }

    #[test]
    fn a_parent_carries_the_kinds_of_its_war_and_common_uses() {
        // ADD L236
        let card = fx_with("A fields card", |game| {
            use_at(game, Area::War).effects = vec![Effect::CityLoad(-300)];
            game.common_use.as_mut().unwrap().effects = vec![Effect::CityLift(5)];
        });
        assert_eq!(
            carried(&card),
            BTreeSet::from([
                Kind::CityLoad,
                Kind::RemainingOnce,
                Kind::Headroom,
                Kind::Other("CityLift".into())
            ])
        );
        // ADD L253: a graft without a use in the area lends everything but its War kinds
        let lent = lent_kinds(&card, Area::Science);
        assert!(!lent.contains(&Kind::CityLoad) && lent.contains(&Kind::Headroom));
    }

    #[test]
    fn filling_puts_the_braids_field_and_measure_in_the_slots() {
        // ADD L249
        let (effects, measures) = fill(
            &menu_row("HOR-2d"),
            Field::ENG,
            Measure::Ground,
            Measure::Hearth,
        );
        let [
            Effect::AetherDiscount {
                target: DiscountTarget::Research { fields, tiers },
                ..
            },
        ] = effects.as_slice()
        else {
            panic!("{effects:?}");
        };
        assert_eq!(
            (fields.as_slice(), tiers.as_slice()),
            (&[Field::ENG][..], &[2, 3][..])
        );
        assert_eq!(
            measures,
            [
                (Measure::Ground, 1, Duration::Perm),
                (Measure::Hearth, -1, Duration::Days(60))
            ]
        );
    }

    #[test]
    fn rows_are_equal_whatever_the_order_and_differ_in_any_part() {
        // ADD L238
        let water = fx("Water From Air");
        let venture = use_in(&water, Area::Horizon).unwrap();
        let glean = |aether| Effect::GleanPerDay { aether, days: None };
        let share = (Measure::Share, 1, Duration::Perm);
        let cost = |days| (Measure::Hearth, -1, Duration::Days(days));
        assert!(rows_equal((&[glean(2)], &[cost(60), share], true), venture));
        assert!(!rows_equal(
            (&[glean(1)], &[cost(60), share], true),
            venture
        ));
        assert!(!rows_equal(
            (&[glean(2)], &[cost(30), share], true),
            venture
        ));
        assert!(!rows_equal(
            (&[glean(2)], &[cost(60), share], false),
            venture
        ));
        let twice = [cost(60), cost(60), share];
        assert!(!rows_equal((&[glean(2)], &twice, true), venture));
        assert!(!rows_equal(
            (&[glean(2)], &[cost(60), cost(60)], true),
            venture
        ));
    }

    #[test]
    fn a_drill_costs_what_the_stem_then_the_graft_says_then_hearth() {
        // ADD L248. The fields card's War costs Share, the Mortar's Hearth, the Storm has none.
        let (fields, mortar) = (fx("A fields card"), fx("Self-healing Mortar"));
        let storm = fx("A Shrinking Storm");
        let mortar_at_grounds_cost = fx_with("Self-healing Mortar", |game| {
            use_at(game, Area::War).measures = vec![
                (Measure::Guard, 2, Duration::Perm),
                (Measure::Ground, -1, Duration::Perm),
            ];
        });
        let cost = |stem: &Card, graft: &Card| drill(2, stem, graft, &tables()).1[1];
        let one_off = |measure| (measure, -1, Duration::Perm);
        assert_eq!(cost(&fields, &mortar), one_off(Measure::Share));
        assert_eq!(cost(&mortar, &fields), one_off(Measure::Hearth));
        assert_eq!(cost(&storm, &fields), one_off(Measure::Share));
        assert_eq!(
            cost(&mortar_at_grounds_cost, &fields),
            one_off(Measure::Share)
        );
        assert_eq!(cost(&storm, &storm), one_off(Measure::Hearth));
    }

    #[test]
    fn a_drill_gleans_1_at_tier_3_and_2_at_tier_4() {
        // ADD L248
        let mortar = fx("Self-healing Mortar");
        for (t, aether) in [(3, 1), (4, 2)] {
            let (effects, _measures) = drill(t, &mortar, &mortar, &tables());
            let glean = Effect::GleanPerDay { aether, days: None };
            assert_eq!(effects, [Effect::Text, glean]);
        }
    }
}
