//! The Covenant: what a built use does in the slice's terms.

use crate::{
    data::{FreeUseRules, HomeData, TrustRules},
    ledger::{BuiltUse, HomeState, Rider},
    measures::{BuildFrom, TrustReason},
    weighing::ResultName,
};
use af_cards::use_row::{Area, Effect, Measure, Use};
use af_sim::ids::Faction;

/// What a use row moves in the slice (V2 L3420 to L3426, C8): Hearth and Guard changes, the
/// Aether gleaned per day and whether the Bench jobs take their `tables` lengths.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SliceEffect {
    pub measures: Vec<(Measure, i32)>,
    pub glean_per_day: i32,
    pub bench_cut: bool,
}

/// Reads `row` in the slice's terms; a use built from the button gains less (F6).
pub fn slice_effect(row: &Use, from: BuildFrom, rules: &FreeUseRules) -> SliceEffect {
    SliceEffect {
        measures: slice_measures(row, from, rules),
        glean_per_day: glean_per_day(row),
        bench_cut: row
            .effects
            .iter()
            .any(|effect| matches!(effect, Effect::BenchDayDiscount { .. })),
    }
}

/// Whether Season Tables is in effect: some built use cuts the Bench jobs' lengths, whatever it
/// was built from (V2 L1546, L3420 to L3426). The one definition of it (HA 3.9).
pub fn tables_in_effect(state: &HomeState, data: &HomeData) -> bool {
    built_effects(state, data).any(|effect| effect.bench_cut)
}

/// The slice effect of every use in `ledger.built`, in build order.
pub(crate) fn built_effects(
    state: &HomeState,
    data: &HomeData,
) -> impl Iterator<Item = SliceEffect> {
    state
        .ledger
        .built
        .iter()
        .map(move |built| built_effect(built, data))
}

/// Loading validates every use id against the tree (HA 4.1), so a missing row is a broken ledger.
fn built_effect(built: &BuiltUse, data: &HomeData) -> SliceEffect {
    let row = data
        .use_row(&built.use_id)
        .unwrap_or_else(|| panic!("built use {} is not in the tree", built.use_id));
    slice_effect(row, built.from, &data.free_use)
}

fn slice_measures(row: &Use, from: BuildFrom, rules: &FreeUseRules) -> Vec<(Measure, i32)> {
    row.measures
        .iter()
        .filter(|(measure, _, _)| moves_in_the_slice(*measure))
        .map(|&(measure, change, _)| (measure, built_change(change, from, rules)))
        .filter(|&(_, change)| change != 0)
        .collect()
}

fn moves_in_the_slice(measure: Measure) -> bool {
    matches!(measure, Measure::Hearth | Measure::Guard)
}

/// A button build divides each gain, rounding down, and keeps each loss whole.
fn built_change(change: i32, from: BuildFrom, rules: &FreeUseRules) -> i32 {
    match from {
        BuildFrom::Button if change > 0 => change / rules.later_gain_divisor,
        _ => change,
    }
}

fn glean_per_day(row: &Use) -> i32 {
    row.effects
        .iter()
        .map(|effect| match effect {
            Effect::GleanPerDay { aether, .. } => *aether,
            _ => 0,
        })
        .sum()
}

/// One Trust change the Say makes; `say_at_dawn` applies it through `measures::move_trust`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TrustMove {
    pub faction: Faction,
    pub delta: i32,
    pub reason: TrustReason,
}

/// Within each group of Say moves, Tidewardens comes before Ironcrown.
const SAY_FACTION_ORDER: [Faction; 2] = [Faction::Tidewardens, Faction::Ironcrown];

/// The Trust moves of the Say, in the order they apply (the order is binding, as the hash depends
/// on it): the result moves (V2 L2093, owner call V2 16.1 #7), then the set-down moves (V2 L583),
/// then the moves for the covenant's area (V2 L2090, owner call F8), favoured before wary. Moves
/// of 0 are left out.
pub fn say_trust_moves(
    result: ResultName,
    winner: Option<Faction>,
    area: Area,
    rider: Option<Rider>,
    rules: &TrustRules,
) -> Vec<TrustMove> {
    result_moves(result, winner, rider, rules)
        .into_iter()
        .chain(set_down_moves(result, rules))
        .chain(area_moves(area, rules))
        .filter(|trust_move| trust_move.delta != 0)
        .collect()
}

/// The winner gains, the loser loses (or loses the rider's amount); a draw moves none (H25).
fn result_moves(
    result: ResultName,
    winner: Option<Faction>,
    rider: Option<Rider>,
    rules: &TrustRules,
) -> Vec<TrustMove> {
    let Some(winner) = winner.filter(|_| result != ResultName::Unweighed) else {
        return Vec::new();
    };
    let loser_delta = match rider {
        Some(Rider::Shorten) => rules.loser_with_rider,
        None => rules.loser,
    };
    SAY_FACTION_ORDER
        .into_iter()
        .map(|faction| {
            if faction == winner {
                trust_move(faction, rules.winner, TrustReason::ResultWin)
            } else {
                trust_move(faction, loser_delta, TrustReason::ResultLoss)
            }
        })
        .collect()
}

/// A set-down match moves both factions' Trust by the same amount (V2 L583).
fn set_down_moves(result: ResultName, rules: &TrustRules) -> Vec<TrustMove> {
    if result != ResultName::SetDown {
        return Vec::new();
    }
    SAY_FACTION_ORDER
        .into_iter()
        .map(|faction| trust_move(faction, rules.set_down_both, TrustReason::SetDown))
        .collect()
}

/// The factions that favour `area`, then those wary of it, each read from the data table.
fn area_moves(area: Area, rules: &TrustRules) -> Vec<TrustMove> {
    let favoured = factions_paired_with(area, &rules.favours)
        .map(|faction| trust_move(faction, rules.area_favoured, TrustReason::AreaFavoured));
    let wary = factions_paired_with(area, &rules.wary)
        .map(|faction| trust_move(faction, rules.area_wary, TrustReason::AreaWary));
    favoured.chain(wary).collect()
}

/// The factions, in Say order, that `table` pairs with `area`.
fn factions_paired_with(area: Area, table: &[(Faction, Area)]) -> impl Iterator<Item = Faction> {
    SAY_FACTION_ORDER
        .into_iter()
        .filter(move |&faction| table.contains(&(faction, area)))
}

fn trust_move(faction: Faction, delta: i32, reason: TrustReason) -> TrustMove {
    TrustMove {
        faction,
        delta,
        reason,
    }
}

/// A fresh home whose ledger lists `built` as built on day 16.
#[cfg(test)]
pub(crate) fn state_with_built(built: &[(&str, BuildFrom)]) -> HomeState {
    let mut state = crate::testkit::state_of(&crate::testkit::home());
    for &(use_id, from) in built {
        state.ledger.built.push(BuiltUse {
            use_id: use_id.to_string(),
            from,
            day: 16,
        });
    }
    state
}

#[cfg(test)]
mod tests {
    use super::*;
    use Faction::{Ironcrown as Ir, Tidewardens as Tw};
    use Measure::{Guard, Hearth};
    use TrustReason::*;

    fn row(id: &str) -> Use {
        HomeData::builtin().unwrap().use_row(id).unwrap().clone()
    }

    #[test]
    fn the_three_uses_named_by_the_say_move_the_slice_as_v2_writes() {
        let fu = &HomeData::builtin().unwrap().free_use;
        assert_eq!(
            slice_effect(&row("PLA-2c.People"), BuildFrom::Say, fu),
            SliceEffect {
                measures: vec![(Hearth, 3), (Guard, -1)],
                glean_per_day: 3,
                bench_cut: false
            }
        );
        assert_eq!(
            slice_effect(&row("PLA-2c.Planet"), BuildFrom::Say, fu),
            SliceEffect {
                measures: vec![(Guard, 2), (Hearth, -1)],
                glean_per_day: -2,
                bench_cut: false
            }
        );
        assert_eq!(
            slice_effect(&row("PLA-2c.Science"), BuildFrom::Say, fu),
            SliceEffect {
                measures: vec![(Guard, 1)],
                glean_per_day: 0,
                bench_cut: true
            }
        );
    }

    #[test]
    fn a_button_build_halves_gains_and_keeps_losses() {
        let fu = &HomeData::builtin().unwrap().free_use;
        assert_eq!(
            slice_effect(&row("PLA-2c.People"), BuildFrom::Button, fu).measures,
            vec![(Hearth, 1), (Guard, -1)]
        );
        assert_eq!(
            slice_effect(&row("PLA-2c.Planet"), BuildFrom::Button, fu).measures,
            vec![(Guard, 1), (Hearth, -1)]
        );
        assert_eq!(
            slice_effect(&row("PLA-2c.Science"), BuildFrom::Button, fu),
            SliceEffect {
                measures: vec![],
                glean_per_day: 0,
                bench_cut: true
            }
        );
    }

    #[test]
    fn season_tables_is_in_effect_only_once_built() {
        let d = HomeData::builtin().unwrap();
        assert!(!tables_in_effect(&state_with_built(&[]), &d));
        assert!(!tables_in_effect(
            &state_with_built(&[("PLA-2c.People", BuildFrom::Say)]),
            &d
        ));
        assert!(tables_in_effect(
            &state_with_built(&[("PLA-2c.Science", BuildFrom::Say)]),
            &d
        ));
        assert!(tables_in_effect(
            &state_with_built(&[("PLA-2c.Science", BuildFrom::Button)]),
            &d
        ));
    }

    fn rules() -> TrustRules {
        HomeData::builtin().unwrap().trust
    }

    fn moved(faction: Faction, delta: i32, reason: TrustReason) -> TrustMove {
        TrustMove {
            faction,
            delta,
            reason,
        }
    }

    #[test]
    fn a_carried_people_say_moves_only_the_result() {
        // Nobody favours or is wary of People (V2 L4190).
        assert_eq!(
            say_trust_moves(ResultName::Carried, Some(Tw), Area::People, None, &rules()),
            vec![moved(Tw, 1, ResultWin), moved(Ir, -1, ResultLoss)]
        );
    }

    #[test]
    fn a_planet_say_gives_the_tidewardens_2_more() {
        assert_eq!(
            say_trust_moves(ResultName::Carried, Some(Tw), Area::Planet, None, &rules()),
            vec![
                moved(Tw, 1, ResultWin),
                moved(Ir, -1, ResultLoss),
                moved(Tw, 2, AreaFavoured)
            ]
        );
    }

    #[test]
    fn set_down_adds_1_to_both_on_top_of_the_result() {
        assert_eq!(
            say_trust_moves(ResultName::SetDown, Some(Tw), Area::Planet, None, &rules()),
            vec![
                moved(Tw, 1, ResultWin),
                moved(Ir, -1, ResultLoss),
                moved(Tw, 1, SetDown),
                moved(Ir, 1, SetDown),
                moved(Tw, 2, AreaFavoured)
            ]
        );
    }

    #[test]
    fn a_loser_with_the_shorten_rider_loses_no_trust() {
        assert_eq!(
            say_trust_moves(
                ResultName::WeighedClose,
                Some(Ir),
                Area::People,
                Some(Rider::Shorten),
                &rules()
            ),
            vec![moved(Ir, 1, ResultWin)]
        );
    }

    #[test]
    fn a_draw_moves_only_the_area() {
        assert_eq!(
            say_trust_moves(
                ResultName::Unweighed,
                None,
                Area::Planet,
                Some(Rider::Shorten),
                &rules()
            ),
            vec![moved(Tw, 2, AreaFavoured)]
        );
        assert_eq!(
            say_trust_moves(
                ResultName::Unweighed,
                None,
                Area::Science,
                Some(Rider::Shorten),
                &rules()
            ),
            vec![]
        );
    }

    #[test]
    fn the_wary_and_war_rows_come_from_data() {
        // Not reachable in the slice; proves the table is read, not hard-coded.
        assert_eq!(
            say_trust_moves(ResultName::Unweighed, None, Area::Horizon, None, &rules()),
            vec![moved(Tw, -2, AreaWary), moved(Ir, -2, AreaWary)]
        );
        assert_eq!(
            say_trust_moves(ResultName::Unweighed, None, Area::War, None, &rules()),
            vec![moved(Ir, 2, AreaFavoured)]
        );
    }
}
