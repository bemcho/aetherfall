use crate::{
    ids::{PerFaction, PlotId},
    time::Day,
};
use af_cards::use_row::Measure;
use af_sim::ids::Faction;
use serde::{Deserialize, Serialize};
use std::iter;

/// The three board measures, whole points.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Measures {
    pub hearth: i32,
    pub guard: i32,
    pub accord: i32,
}

/// The change a measure last made, and what made it.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CauseLine {
    pub day: Day,
    pub measure: Measure,
    pub delta: i32,
    pub cause: Cause,
}

#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Cause {
    Shelf {
        plot: PlotId,
    },
    Use {
        use_id: String,
        from: BuildFrom,
    },
    Event {
        id: String,
        choice: String,
    },
    EventEnded {
        id: String,
    },
    Echo,
    Trust {
        faction: Faction,
        delta: i32,
        reason: TrustReason,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum TrustReason {
    AreaFavoured,
    AreaWary,
    ResultWin,
    ResultLoss,
    SetDown,
    KeptCovenant,
}

/// How a Use came to be built; `Cause::Use` names it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum BuildFrom {
    Say,
    Button,
}

/// The Trust values Accord averages: the two tracked factions, then `others_count` copies of
/// `others`.
pub(crate) fn trust_values(trust: &PerFaction<i32>, others: i32, others_count: u8) -> Vec<i32> {
    let mut values = vec![trust.tidewardens, trust.ironcrown];
    values.extend(iter::repeat_n(others, usize::from(others_count)));
    values
}

/// The rounded average of the `lowest` smallest Trust values (V2 L504; owner call F11).
/// `lowest` must be at least 1 and at most the number of values; `HomeData` load refuses
/// anything else.
pub fn accord(trust: &PerFaction<i32>, others: i32, others_count: u8, lowest: u8) -> i32 {
    let mut values = trust_values(trust, others, others_count);
    values.sort_unstable();
    let sum: i32 = values.iter().take(usize::from(lowest)).sum();
    let lowest = i32::from(lowest);
    (sum + lowest / 2) / lowest
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accord_is_the_rounded_average_of_the_five_lowest_of_six() {
        // V2 L504, R42
        let t = |a, b| PerFaction {
            tidewardens: a,
            ironcrown: b,
        };
        assert_eq!(accord(&t(50, 50), 50, 4, 5), 50);
        assert_eq!(accord(&t(52, 50), 50, 4, 5), 50); // the highest is left out
        assert_eq!(accord(&t(52, 49), 50, 4, 5), 50); // 249 / 5 = 49.8
        assert_eq!(accord(&t(52, 48), 50, 4, 5), 50); // 248 / 5 = 49.6
        assert_eq!(accord(&t(52, 47), 50, 4, 5), 49); // 247 / 5 = 49.4
        assert_eq!(accord(&t(46, 47), 50, 4, 5), 49); // 243 / 5 = 48.6
        assert_eq!(accord(&t(0, 0), 50, 4, 5), 30);
    }
}
