//! The opponent's numbers, from `data/bot.ron`.

use std::{error::Error, fmt};

use serde::Deserialize;

const BOT_RULES: &str = include_str!("../../../data/bot.ron");
/// Far beyond any island, and small enough that a squared distance cannot overflow.
const MAX_DISTANCE_M: u32 = 1_000;
/// A goal can be moved to a neighbouring 2 m cell by the simulation: a new order below this
/// would be given again and again.
const MIN_REORDER_M: u32 = 3;
/// One cell.
const MIN_SPACING_M: u32 = 2;

/// Each value is explained in `data/bot.ron`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BotRules {
    pub decide_every_ticks: u32,
    pub reorder_beyond_m: u32,
    pub wait_beyond_m: u32,
    pub walk_again_within_m: u32,
    pub arrived_within_m: u32,
    pub search_spacing_m: u32,
    pub standoff_beyond_minimum_m: u32,
}

#[derive(Debug)]
pub enum BotRulesError {
    Unreadable(ron::error::SpannedError),
    Invalid {
        value: &'static str,
        requirement: String,
    },
}

impl fmt::Display for BotRulesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable(error) => write!(f, "bot.ron: {error}"),
            Self::Invalid { value, requirement } => {
                write!(f, "bot.ron: {value} {requirement}")
            }
        }
    }
}

impl Error for BotRulesError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Unreadable(error) => Some(error),
            Self::Invalid { .. } => None,
        }
    }
}

impl BotRules {
    pub fn builtin() -> Result<BotRules, BotRulesError> {
        BotRules::parse(BOT_RULES)
    }

    pub fn parse(text: &str) -> Result<BotRules, BotRulesError> {
        let rules: BotRules = ron::from_str(text).map_err(BotRulesError::Unreadable)?;
        rules.check()?;
        Ok(rules)
    }

    fn check(&self) -> Result<(), BotRulesError> {
        if self.decide_every_ticks == 0 {
            return Err(invalid("decide_every_ticks", "must be at least 1".into()));
        }
        for (value, metres, least) in [
            ("reorder_beyond_m", self.reorder_beyond_m, MIN_REORDER_M),
            ("wait_beyond_m", self.wait_beyond_m, 1),
            ("walk_again_within_m", self.walk_again_within_m, 0),
            ("arrived_within_m", self.arrived_within_m, 1),
            ("search_spacing_m", self.search_spacing_m, MIN_SPACING_M),
            (
                "standoff_beyond_minimum_m",
                self.standoff_beyond_minimum_m,
                0,
            ),
        ] {
            if !(least..=MAX_DISTANCE_M).contains(&metres) {
                let range = format!("must be {least} to {MAX_DISTANCE_M}, not {metres}");
                return Err(invalid(value, range));
            }
        }
        if self.walk_again_within_m >= self.wait_beyond_m {
            let requirement = "must be below wait_beyond_m".into();
            return Err(invalid("walk_again_within_m", requirement));
        }
        // A squad too near its goal to be ordered again must count as arrived.
        if self.arrived_within_m < self.reorder_beyond_m {
            let requirement = "must be at least reorder_beyond_m".into();
            return Err(invalid("arrived_within_m", requirement));
        }
        // A firing spot nearer to the dead zone than that would be left for every small move.
        if self.standoff_beyond_minimum_m < self.reorder_beyond_m {
            let requirement = "must be at least reorder_beyond_m".into();
            return Err(invalid("standoff_beyond_minimum_m", requirement));
        }
        Ok(())
    }
}

fn invalid(value: &'static str, requirement: String) -> BotRulesError {
    BotRulesError::Invalid { value, requirement }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn changed(from: &str, to: &str) -> Result<BotRules, BotRulesError> {
        assert!(BOT_RULES.contains(from), "{from}");
        BotRules::parse(&BOT_RULES.replace(from, to))
    }

    #[test]
    fn the_shipped_rules_are_read_and_it_thinks_every_fifth_tick() {
        assert_eq!(BotRules::builtin().unwrap().decide_every_ticks, 5);
    }

    #[test]
    fn a_misspelt_value_is_refused_by_name() {
        let error = changed("wait_beyond_m:", "wait_beyon_m:").unwrap_err();
        assert!(matches!(error, BotRulesError::Unreadable(_)));
        assert!(error.to_string().contains("wait_beyon_m"), "{error}");
    }

    #[test]
    fn a_value_that_would_stall_or_flood_is_refused_by_name() {
        for (from, to, value) in [
            (
                "decide_every_ticks: 5",
                "decide_every_ticks: 0",
                "decide_every_ticks",
            ),
            (
                "reorder_beyond_m: 8",
                "reorder_beyond_m: 2",
                "reorder_beyond_m",
            ),
            (
                "walk_again_within_m: 10",
                "walk_again_within_m: 20",
                "walk_again_within_m",
            ),
            (
                "arrived_within_m: 12",
                "arrived_within_m: 7",
                "arrived_within_m",
            ),
            (
                "search_spacing_m: 40",
                "search_spacing_m: 1001",
                "search_spacing_m",
            ),
            (
                "standoff_beyond_minimum_m: 15",
                "standoff_beyond_minimum_m: 7",
                "standoff_beyond_minimum_m",
            ),
        ] {
            let error = changed(from, to).unwrap_err().to_string();
            assert!(error.starts_with(&format!("bot.ron: {value} ")), "{error}");
        }
    }
}
