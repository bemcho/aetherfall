//! The benches people walk to, from `data/home/benches.ron`: where each stands and the room before
//! it. Whether there is a way to one is for `berths.rs` to say.

use std::fmt;

use serde::Deserialize;

use super::super::{BenchSeat, Point, distance};
use crate::home::city_scale::CityScale;

const BENCHES_RON: &str = include_str!("../../../../../../data/home/benches.ron");
/// How far from 1 the length of `looks` may be.
const ROUNDING: f32 = 1e-3;

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Bench {
    /// Its middle on the map.
    pub at: Point,
    /// The way a seated person looks, one long.
    pub looks: Point,
    /// Nobody sets out for it: it is for those who wait long for a free way.
    #[serde(default)]
    pub to_wait_on: bool,
}

impl Bench {
    /// The point `ahead_m` before its middle.
    fn before(self, ahead_m: f32) -> Point {
        [0, 1].map(|axis| self.at[axis] + self.looks[axis] * ahead_m)
    }
}

/// The benches and the room before one, in the units of the map once they are `in_city`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Benches {
    front_edge_m: f32,
    stands_m: f32,
    /// How far to a side people reach who stand before the outer seats.
    pub side_m: f32,
    /// How far round where they stand nobody else waits.
    pub reach_m: f32,
    #[serde(rename = "benches")]
    pub all: Vec<Bench>,
}

#[derive(Debug)]
pub(super) enum BenchesError {
    Syntax(ron::error::SpannedError),
    NotALength(f32),
    LooksNowhere(Bench),
}

impl fmt::Display for BenchesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(error) => write!(f, "{error}"),
            Self::NotALength(length_m) => write!(f, "{length_m} is no length more than 0"),
            Self::LooksNowhere(bench) => write!(
                f,
                "the bench at {:?} looks {:?}, which is not one long",
                bench.at, bench.looks
            ),
        }
    }
}

impl std::error::Error for BenchesError {}

impl Benches {
    pub fn none() -> Self {
        Self::default()
    }

    pub fn parse(text: &str) -> Result<Self, BenchesError> {
        let benches: Self = ron::from_str(text).map_err(BenchesError::Syntax)?;
        let lengths_m = [
            benches.front_edge_m,
            benches.stands_m,
            benches.side_m,
            benches.reach_m,
        ];
        let is_a_length = |length_m: &f32| length_m.is_finite() && *length_m > 0.0;
        if let Some(&length_m) = lengths_m.iter().find(|length_m| !is_a_length(length_m)) {
            return Err(BenchesError::NotALength(length_m));
        }
        let looks_somewhere = |bench: &&Bench| {
            let [east, south] = bench.looks;
            (east.hypot(south) - 1.0).abs() <= ROUNDING
        };
        match benches.all.iter().find(|bench| !looks_somewhere(bench)) {
            Some(&bench) => Err(BenchesError::LooksNowhere(bench)),
            None => Ok(benches),
        }
    }

    /// The benches the game is built with, in the city's units. Their test reads them, so a fault
    /// never ships.
    pub fn shipped() -> Self {
        Self::parse(BENCHES_RON)
            .unwrap_or_else(|error| panic!("benches.ron: {error}"))
            .in_city(CityScale::shipped())
    }

    /// The shipped benches that people set out for.
    #[cfg(test)]
    pub fn to_visit() -> Self {
        let mut benches = Self::shipped();
        benches.all.retain(|bench| !bench.to_wait_on);
        benches
    }

    fn in_city(self, scale: CityScale) -> Self {
        Self {
            front_edge_m: scale.metres(self.front_edge_m),
            stands_m: scale.metres(self.stands_m),
            side_m: scale.metres(self.side_m),
            reach_m: scale.metres(self.reach_m),
            all: self.all,
        }
    }

    /// The middle between the two who stand before `bench`.
    pub fn stand_at(&self, bench: Bench) -> Point {
        bench.before(self.front_edge_m + self.stands_m)
    }

    /// Whether what reaches `reach_m` round `at` is the bench itself or close beside or behind it, and
    /// ends before the middle of the place where people stand. The last step back to the seat is not asked.
    pub fn is_at_or_behind(&self, bench: Bench, at: Point, reach_m: f32) -> bool {
        let ahead_m: f32 = [0, 1]
            .map(|axis| (at[axis] - bench.at[axis]) * bench.looks[axis])
            .iter()
            .sum();
        ahead_m <= self.front_edge_m
            && ahead_m + reach_m <= self.front_edge_m + self.stands_m
            && distance(bench.at, at) <= self.reach_m
    }

    pub fn seat_of(&self, bench: Bench) -> BenchSeat {
        BenchSeat {
            edge: bench.before(self.front_edge_m),
            looks: bench.looks,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LENGTHS: [&str; 4] = ["front_edge_m", "stands_m", "side_m", "reach_m"];

    /// A file with one bench, whose `odd` length is `length` and every other 1 m.
    fn text(odd: &str, length: &str, looks: &str) -> String {
        let lengths = LENGTHS.map(|name| {
            let value = if name == odd { length } else { "1.0" };
            format!("{name}: {value}, ")
        });
        let lengths = lengths.concat();
        format!("({lengths}benches: [(at: (10.0, 20.0), looks: {looks})])")
    }

    #[test]
    fn people_stand_before_the_shipped_benches_in_real_metres() {
        let written = Benches::parse(BENCHES_RON).unwrap();
        let before_m = CityScale::shipped().metres(written.front_edge_m + written.stands_m);

        let benches = Benches::shipped();

        let scale = CityScale::shipped();
        assert_eq!(benches.side_m, scale.metres(written.side_m));
        assert_eq!(benches.reach_m, scale.metres(written.reach_m));
        assert!(!benches.all.is_empty());
        for &bench in &benches.all {
            let [east_m, south_m] =
                [0, 1].map(|axis| benches.stand_at(bench)[axis] - bench.at[axis]);
            let ahead_m = east_m * bench.looks[0] + south_m * bench.looks[1];
            assert!((ahead_m - before_m).abs() < 1e-3, "{bench:?}: {ahead_m}");
        }
    }

    #[test]
    fn a_length_that_is_none_is_refused() {
        for name in LENGTHS {
            for length in ["0.0", "-0.2", "inf", "NaN"] {
                let refused = Benches::parse(&text(name, length, "(1.0, 0.0)"));
                assert!(
                    matches!(refused, Err(BenchesError::NotALength(_))),
                    "{name} {length}: {refused:?}"
                );
            }
        }
    }

    #[test]
    fn a_bench_that_looks_nowhere_is_refused() {
        for looks in ["(0.0, 0.0)", "(1.0, 1.0)", "(NaN, 0.0)"] {
            let refused = Benches::parse(&text("reach_m", "1.4", looks));
            assert!(
                matches!(refused, Err(BenchesError::LooksNowhere(_))),
                "{looks}: {refused:?}"
            );
        }
    }
}
