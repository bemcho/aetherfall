//! The drawn steps of the city's great stair, measured from its near meshes. The walk map holds
//! one height a metre, so feet set by it float up to a step above or below the stones.

use super::{
    super::{Point, distance, map_point},
    Run,
};
use crate::home::ground::StreetGrid;

/// Where the table speaks: the stair, its landings and the berths beside them.
const WEST_M: f32 = -12.0;
const EAST_M: f32 = 16.0;
const NORTH_M: f32 = 142.0;
const SOUTH_M: f32 = 344.0;

/// Three like flights go down to the south. Each has a low lip, equal steps and a low lip.
const TOP_M: f32 = 36.0;
const FLIGHT_STARTS_M: [f32; 3] = [142.2, 186.7, 231.7];
const LIP_RISE_M: f32 = 0.15;
const TO_FIRST_STEP_M: f32 = 1.05;
const STEPS: u16 = 39;
const GOING_M: f32 = 1.0;
const RISE_M: f32 = 0.3;
const TO_LAST_LIP_M: f32 = 1.25;
/// Feet go over an edge on a slope this long, half on each side of it.
const EDGE_M: f32 = 0.3;
/// South of the flights: the ramp up, the level and the ramp down, as south and height.
const RAMPS: [[f32; 2]; 4] = [[275.0, 0.0], [288.0, 2.4], [312.0, 2.4], [340.0, 0.79]];

/// How far the walk map may lie from the steps and still be that of this city.
const AGREEMENT_M: f32 = 0.31;
/// How closely the runs are compared.
const SAMPLE_M: f32 = 0.5;

/// The height over the root of the drawn stair at `at`; `None` off it.
pub(in crate::home::crowd) fn height_m([east_m, south_m]: Point) -> Option<f32> {
    let is_on_it = (WEST_M..=EAST_M).contains(&east_m) && (NORTH_M..=SOUTH_M).contains(&south_m);
    is_on_it.then(|| {
        if south_m < RAMPS[0][0] {
            flights_m(south_m)
        } else {
            ramps_m(south_m)
        }
    })
}

fn flights_m(south_m: f32) -> f32 {
    let dropped = FLIGHT_STARTS_M.map(|start_m| dropped_m(start_m, south_m));
    TOP_M - dropped.into_iter().sum::<f32>()
}

/// How far the flight that starts at `start_m` has gone down by `south_m`.
fn dropped_m(start_m: f32, south_m: f32) -> f32 {
    let over = |edge_m: f32| ((south_m - edge_m) / EDGE_M + 0.5).clamp(0.0, 1.0);
    let step_m = |step: u16| start_m + TO_FIRST_STEP_M + f32::from(step) * GOING_M;
    let steps: f32 = (0..STEPS).map(|step| over(step_m(step))).sum();
    let lips = over(start_m) + over(step_m(STEPS - 1) + TO_LAST_LIP_M);
    LIP_RISE_M * lips + RISE_M * steps
}

fn ramps_m(south_m: f32) -> f32 {
    let next = RAMPS
        .partition_point(|&[at_m, _]| at_m <= south_m)
        .min(RAMPS.len() - 1);
    let [[from_m, from_height_m], [to_m, to_height_m]] = [RAMPS[next - 1], RAMPS[next]];
    let share = ((south_m - from_m) / (to_m - from_m)).min(1.0);
    from_height_m + (to_height_m - from_height_m) * share
}

/// The first point of the lanes of `runs` where the walk map does not have the drawn stair, so
/// that another city never gets the steps of this one.
pub(super) fn first_disagreement(
    grid: &StreetGrid,
    runs: &[Run],
    half_width_m: f32,
) -> Option<Point> {
    runs.iter()
        .flat_map(|&run| samples(run, half_width_m))
        .find(|&at| {
            height_m(at).is_some_and(|drawn_m| {
                grid.street_height_m(at)
                    .is_none_or(|walked_m| (walked_m - drawn_m).abs() > AGREEMENT_M)
            })
        })
}

/// Points all along a run and across its lane.
fn samples(run: Run, half_width_m: f32) -> impl Iterator<Item = Point> {
    let [from, to] = run.map(map_point);
    let length_m = distance(from, to);
    let ahead = [0, 1].map(|axis| (to[axis] - from[axis]) / length_m);
    let right = [-ahead[1], ahead[0]];
    every_sample_m(length_m).flat_map(move |along_m| {
        every_sample_m(half_width_m * 2.0).map(move |from_left_m| {
            let across_m = from_left_m - half_width_m;
            [0, 1].map(|axis| from[axis] + ahead[axis] * along_m + right[axis] * across_m)
        })
    })
}

fn every_sample_m(span_m: f32) -> impl Iterator<Item = f32> {
    (0..=(span_m / SAMPLE_M) as u16).map(|sample| f32::from(sample) * SAMPLE_M)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn middle_m(south_m: f32) -> f32 {
        height_m([3.0, south_m]).unwrap()
    }

    #[test]
    fn the_heights_are_those_of_the_drawn_stones() {
        for (south_m, height_m) in [
            // The head of the first flight, its lip and its first steps.
            (142.0, 36.0),
            (143.0, 35.85),
            (150.3, 33.55),
            // Before and after the last edges above a landing, and on it.
            (182.0, 24.15),
            (184.0, 24.0),
            (188.0, 23.55),
            (227.0, 12.075),
            (229.0, 12.0),
            (274.0, 0.0),
            // Both ramps, the level between them and past the foot.
            (281.5, 1.2),
            (300.0, 2.4),
            (326.0, 1.595),
            (340.0, 0.79),
            (343.0, 0.79),
        ] {
            let found_m = middle_m(south_m);
            assert!(
                (found_m - height_m).abs() < 1e-3,
                "at {south_m}: {found_m}, not {height_m}"
            );
        }
    }

    #[test]
    fn no_centimetre_of_the_stair_rises_or_falls_by_more_than_one() {
        for centimetre in 14_200..34_400_u16 {
            let south_m = f32::from(centimetre) * 0.01;
            let change_m = (middle_m(south_m + 0.01) - middle_m(south_m)).abs();
            assert!(change_m <= 0.0101, "at {south_m}: {change_m} m");
        }
    }

    #[test]
    fn the_square_and_the_ground_beside_the_stair_are_left_to_the_walk_map() {
        for at in [[3.0, 141.9], [-12.1, 200.0], [16.1, 200.0], [3.0, 344.1]] {
            assert_eq!(height_m(at), None, "{at:?}");
        }
    }
}
