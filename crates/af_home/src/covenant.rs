//! The Covenant: what a built use does in the slice's terms.

use crate::{
    data::{FreeUseRules, HomeData},
    ledger::{BuiltUse, HomeState},
    measures::BuildFrom,
};
use af_cards::use_row::{Effect, Measure, Use};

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
    use Measure::{Guard, Hearth};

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
}
