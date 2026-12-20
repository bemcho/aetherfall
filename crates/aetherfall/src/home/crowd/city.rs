//! Candidate Rock City routes. Neither lane construction nor spawning uses these yet.

use super::{Block, Point, Route, SAME_POINT_M, between, distance, map_point, mitre};
use crate::home::ground::StreetGrid;
use std::collections::{BTreeMap, BTreeSet};

type Cell = [i32; 2];
type Run = [Cell; 2];
const MAX_STEP_CM: u32 = 36;

/// Check the union, including steps across box seams and diagonal neighbours at corners.
/// Use the same north-west corner as StreetGrid::new. Subtract it in f32 before
/// flooring either limit, since the subtraction can round onto the next cell.
fn supported(grid: &StreetGrid, north_west_m: Cell, boxes: &[Block]) -> bool {
    let origin = map_point(north_west_m);
    let cell = |p: Point| [0, 1].map(|i| (p[i] - origin[i]).floor() as i32);
    let mut heights = BTreeMap::new();
    for block in boxes {
        let [west, north] = cell(block.min);
        let [east, south] = cell(block.max);
        for z in north..=south {
            for x in west..=east {
                let at = [origin[0] + x as f32, origin[1] + z as f32];
                let Some(m) = grid.street_height_m(at) else {
                    return false;
                };
                // The export is signed centimetres. Recover them before subtracting.
                heights.insert([x, z], (m * 100.0).round() as i32);
            }
        }
    }
    heights.iter().all(|(&[x, z], &cm)| {
        [[1, 0], [-1, 1], [0, 1], [1, 1]]
            .into_iter()
            .all(|[dx, dz]| {
                heights
                    .get(&[x + dx, z + dz])
                    .is_none_or(|&other| cm.abs_diff(other) <= MAX_STEP_CM)
            })
    })
}

/// Enclose both outside files at each end of a leg. Every intermediate file lies
/// inside this box, including the full square around a right-angle mitre.
fn envelope(a: Point, b: Point, right_a: Point, right_b: Point, half_width_m: f32) -> Block {
    let first = right_a.map(|r| r.abs() * half_width_m);
    let last = right_b.map(|r| r.abs() * half_width_m);
    Block {
        min: [0, 1].map(|i| (a[i] - first[i]).min(b[i] - last[i])),
        max: [0, 1].map(|i| (a[i] + first[i]).max(b[i] + last[i])),
    }
}

/// Check a complete path, including the closing turn of a hall loop. A width of
/// zero checks the track of a single walker. Straight ends have no extra cap.
/// Pass the north-west corner used to construct the grid.
pub(super) fn safe_corridor(
    grid: &StreetGrid,
    north_west_m: Cell,
    path: &[Point],
    half_width_m: f32,
) -> bool {
    if path.len() < 2
        || !half_width_m.is_finite()
        || half_width_m < 0.0
        || path.iter().any(|&p| grid.street_height_m(p).is_none())
        || path.windows(2).any(|p| distance(p[0], p[1]) < SAME_POINT_M)
    {
        return false;
    }
    let mut route = Route::through(path.to_vec());
    let last = path.len() - 1;
    if path[0] == path[last] {
        let corner = mitre(route.rights[last], route.rights[0]);
        route.rights[0] = corner;
        route.rights[last] = corner;
    }
    // At a reversal the sides cancel. Depending on rounding, mitre can produce
    // either a zero vector or a non-finite one.
    if route
        .rights
        .iter()
        .any(|&[x, z]| !x.is_finite() || !z.is_finite() || [x, z] == [0.0, 0.0])
    {
        return false;
    }
    let mut boxes = Vec::new();
    for (i, &heading) in route.headings.iter().enumerate() {
        let (a, b) = (path[i], path[i + 1]);
        let (start, end) = (route.rights[i], route.rights[i + 1]);
        // Two nearby turns can fold a file back.
        let inset = (end[0] - start[0]) * heading[0] + (end[1] - start[1]) * heading[1];
        let length = distance(a, b);
        if inset.abs() * half_width_m >= length {
            return false;
        }
        if a[0] == b[0] || a[1] == b[1] {
            boxes.push(envelope(a, b, start, end, half_width_m));
        } else {
            // Bound slanted spurs in short sections instead of filling the entire
            // rectangle between destinations. Consecutive boxes share a cross section.
            let count = length.ceil() as usize;
            let (mut from, mut right) = (a, start);
            for step in 1..=count {
                let t = step as f32 / count as f32;
                let (to, next) = if step == count {
                    (b, end)
                } else {
                    (between(a, b, t), between(start, end, t))
                };
                boxes.push(envelope(from, to, right, next, half_width_m));
                (from, right) = (to, next);
            }
        }
    }
    supported(grid, north_west_m, &boxes)
}

/// Return canonical east/south edges with common endpoints at crosses and tees.
/// Reject the whole candidate on an unsafe join, so equal endpoints can never
/// silently connect two streets whose turn is unsupported.
/// Pass the north-west corner used to construct the grid.
pub(super) fn split_crossings(
    grid: &StreetGrid,
    north_west_m: Cell,
    runs: &[Run],
    half_width_m: f32,
) -> Option<Vec<Run>> {
    if !half_width_m.is_finite() || half_width_m <= 0.0 {
        return None;
    }
    let mut runs = runs.to_vec();
    for run in &mut runs {
        run.sort();
        let [a, b] = *run;
        if a == b || (a[0] != b[0] && a[1] != b[1]) {
            return None;
        }
    }
    runs.sort();
    runs.dedup();
    let mut cuts: Vec<_> = runs.iter().copied().map(BTreeSet::from).collect();
    let mut turns = BTreeSet::new();
    for (i, &[a, b]) in runs.iter().enumerate() {
        for (j, &[c, d]) in runs.iter().enumerate().skip(i + 1) {
            let lo = [a[0].max(c[0]), a[1].max(c[1])];
            let hi = [b[0].min(d[0]), b[1].min(d[1])];
            if lo[0] > hi[0] || lo[1] > hi[1] {
                continue;
            }
            if lo != hi {
                return None; // Overlapping collinear runs have no unique crossing.
            }
            if (a[0] == b[0]) != (c[0] == d[0]) {
                cuts[i].insert(lo);
                cuts[j].insert(lo);
                turns.insert(lo);
            }
        }
    }
    let mut boxes: Vec<_> = runs
        .iter()
        .map(|run| Block::strip(&run.map(map_point), half_width_m))
        .collect();
    for &corner in &turns {
        boxes.push(Block::strip(&[map_point(corner); 2], half_width_m));
    }
    if !supported(grid, north_west_m, &boxes) {
        return None;
    }
    let mut edges = Vec::new();
    for points in cuts {
        for (&a, &b) in points.iter().zip(points.iter().skip(1)) {
            let corners = [a, b].into_iter().filter(|p| turns.contains(p)).count();
            if distance(map_point(a), map_point(b)) <= corners as f32 * half_width_m {
                return None;
            }
            edges.push([a, b]);
        }
    }
    Some(edges)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::home::{
        crowd::{StopKind, Streets},
        layout::{Place, builtin_table, parse_city_table},
    };
    use sha2::{Digest, Sha256};
    use std::{env, fs, path::PathBuf};

    const ORIGIN: Cell = [-5, -5];

    fn grid(mut height: impl FnMut(Cell) -> Option<f32>) -> StreetGrid {
        let mut cells = Vec::new();
        for z in ORIGIN[1]..=5 {
            for x in ORIGIN[0]..=5 {
                cells.push(height([x, z]));
            }
        }
        StreetGrid::new(ORIGIN, 11, &cells).unwrap()
    }

    const EAST: Run = [[-4, 0], [4, 0]];
    const SOUTH: Run = [[0, -4], [0, 4]];

    #[test]
    fn gaps_anywhere_in_the_swept_width_reject_the_run() {
        let path = EAST.map(map_point);
        for gap in [[-4, -2], [-2, 1], [1, 0], [3, -1], [4, 2]] {
            let streets = grid(|p| (p != gap).then_some(0.0));
            assert!(!safe_corridor(&streets, ORIGIN, &path, 2.0), "{gap:?}");
            assert_eq!(split_crossings(&streets, ORIGIN, &[EAST], 2.0), None);
        }
        let streets = grid(|p| (p != [-1, -2]).then_some(0.0));
        assert!(safe_corridor(&streets, ORIGIN, &path, 1.0));
        assert!(!safe_corridor(&streets, ORIGIN, &path, 1.1));
        assert!(!safe_corridor(
            &streets,
            ORIGIN,
            &[[0.0, 0.0], [6.0, 0.0]],
            1.0
        ));
    }

    #[test]
    fn fractional_edges_follow_street_grid_rounding_on_both_axes() {
        let centre = 0.999_999_76_f32;
        let half = 3.0;
        for (run, gap, before) in [(EAST, [0, 4], [0, -1]), (SOUTH, [4, 0], [-1, 0])] {
            let point = |along, across| {
                if run == EAST {
                    [along, across]
                } else {
                    [across, along]
                }
            };
            let path = |at| [point(-4.0, at), point(4.0, at)];
            let streets = grid(|p| (p != gap).then_some(0.0));
            // The outer file is just short of 4 m, but 9 m from the grid origin in f32.
            let edge = centre + half;
            assert!(edge < 4.0);
            assert_eq!(streets.street_height_m(point(0.0, edge)), None);
            assert!(!safe_corridor(&streets, ORIGIN, &path(centre), half));
            assert_eq!(split_crossings(&streets, ORIGIN, &[run], edge), None);

            // Moving inwards keeps the outer file in the preceding cell.
            let inside = 0.999_999;
            assert_eq!(
                streets.street_height_m(point(0.0, inside + half)),
                Some(0.0)
            );
            assert!(safe_corridor(&streets, ORIGIN, &path(inside), half));
            assert!(split_crossings(&streets, ORIGIN, &[run], inside + half).is_some());
            for (height, safe) in [(0.36, true), (0.37, false)] {
                let raised = grid(|p| Some(if p == gap { height } else { 0.0 }));
                assert_eq!(safe_corridor(&raised, ORIGIN, &path(centre), half), safe);
            }

            // The lower limit can also round up, leaving the preceding cell untouched.
            let streets = grid(|p| (p != before).then_some(0.0));
            assert_eq!(streets.street_height_m(point(0.0, centre - 1.0)), Some(0.0));
            assert!(safe_corridor(&streets, ORIGIN, &path(centre), 1.0));
            assert!(!safe_corridor(&streets, ORIGIN, &path(inside), 1.0));
        }
    }

    #[test]
    fn steps_allow_36_cm_but_reject_37_cm_along_and_across_the_lane() {
        for axis in 0..2 {
            for (height, safe) in [(8.36, true), (8.37, false)] {
                let streets = grid(|p| Some(if p[axis] < 1 { 8.0 } else { height }));
                for run in [EAST, [EAST[1], EAST[0]]] {
                    assert_eq!(
                        safe_corridor(&streets, ORIGIN, &run.map(map_point), 1.0),
                        safe
                    );
                }
                assert_eq!(
                    split_crossings(&streets, ORIGIN, &[EAST], 1.0).is_some(),
                    safe
                );
            }
        }
    }

    #[test]
    fn a_spur_must_clear_the_wall_between_street_and_hall() {
        let streets = grid(|[x, z]| (x != 0 || z.abs() > 1).then_some(0.0));
        let [street, hall] = EAST.map(map_point);
        assert!(!safe_corridor(&streets, ORIGIN, &[street, hall], 1.0));
        let around = [[-3.0, 0.0], [-3.0, 3.0], [3.0, 3.0], [3.0, 0.0]];
        assert!(safe_corridor(&streets, ORIGIN, &around, 1.0));
        assert!(!safe_corridor(&streets, ORIGIN, &around, 2.0));
        let diagonal = [[-4.0, -4.0], [4.0, 4.0]];
        assert!(!safe_corridor(&streets, ORIGIN, &diagonal, 1.0));
        assert!(safe_corridor(&grid(|_| Some(0.0)), ORIGIN, &diagonal, 1.0));
    }

    #[test]
    fn turns_require_the_outer_corner_and_room_for_the_inner_file() {
        let west = [EAST[0], [0, 0]];
        let south = [[0, 0], SOUTH[1]];
        let turn = [west[0], [0, 0], south[1]].map(map_point);
        for corner in [None, Some(0.37)] {
            let streets = grid(|p| if p == [1, -1] { corner } else { Some(0.0) });
            for run in [west, south] {
                assert!(safe_corridor(&streets, ORIGIN, &run.map(map_point), 1.0));
            }
            assert!(!safe_corridor(&streets, ORIGIN, &turn, 1.0));
            assert_eq!(split_crossings(&streets, ORIGIN, &[west, south], 1.0), None);
        }
        let streets = grid(|_| Some(0.0));
        assert!(safe_corridor(&streets, ORIGIN, &turn, 1.0));
        assert!(!safe_corridor(
            &streets,
            ORIGIN,
            &[turn[0], turn[1], turn[0]],
            1.0
        ));
        let backtrack = [[0.0, 0.0], [3.0, 3.0], [0.0, 0.0]];
        assert!(!safe_corridor(&streets, ORIGIN, &backtrack, 1.0));
        let short = [[-1, 0], [0, 0]];
        assert_eq!(
            split_crossings(&streets, ORIGIN, &[short, south], 1.0),
            None
        );
    }

    #[test]
    fn a_closed_loop_checks_the_mitre_at_its_first_point() {
        let path = [
            [-2.0, -2.0],
            [2.0, -2.0],
            [2.0, 2.0],
            [-2.0, 2.0],
            [-2.0, -2.0],
        ];
        let streets = grid(|p| (p != [-3, -3]).then_some(0.0));
        assert!(safe_corridor(&streets, ORIGIN, &path, 0.0));
        assert!(!safe_corridor(&streets, ORIGIN, &path, 1.0));
        assert!(safe_corridor(&grid(|_| Some(0.0)), ORIGIN, &path, 1.0));
    }

    #[test]
    fn crossings_and_tees_split_once_in_canonical_order() {
        let streets = grid(|_| Some(0.0));
        let tee = [[-3, -4], [-3, 0]];
        let main = [[-5, 0], [4, 0]];
        let expected = vec![
            [[-5, 0], [-3, 0]],
            [[-3, 0], [0, 0]],
            [[0, 0], [4, 0]],
            tee,
            [[0, -4], [0, 0]],
            [[0, 0], [0, 4]],
        ];
        let reversed = [main[1], main[0]];
        for runs in [[main, tee, SOUTH], [SOUTH, reversed, tee]] {
            assert_eq!(
                split_crossings(&streets, ORIGIN, &runs, 1.0).unwrap(),
                expected
            );
        }
        let cliff = grid(|[x, z]| Some(if x == 0 && z == 0 { 0.37 } else { 0.0 }));
        assert_eq!(split_crossings(&cliff, ORIGIN, &[EAST, SOUTH], 1.0), None);
    }

    #[test]
    fn legacy_lanes_keep_their_order_endpoints_and_detours() {
        let streets = Streets::of(&builtin_table());
        let expected: &[&[Point]] = &[
            &[[-480.0, -280.0], [0.0, -280.0]],
            &[[0.0, -280.0], [476.5, -280.0]],
            &[
                [476.5, -280.0],
                [476.5, -216.5],
                [480.0, -216.5],
                [480.0, 20.0],
            ],
            &[[480.0, 20.0], [480.0, 320.0]],
            &[[480.0, 320.0], [150.0, 320.0]],
            &[
                [150.0, 320.0],
                [73.5, 320.0],
                [73.5, 316.5],
                [6.5, 316.5],
                [6.5, 320.0],
                [0.0, 320.0],
            ],
            &[
                [0.0, 320.0],
                [-166.5, 320.0],
                [-166.5, 306.5],
                [-233.5, 306.5],
                [-233.5, 320.0],
                [-480.0, 320.0],
            ],
            &[[-480.0, 320.0], [-480.0, 20.0]],
            &[[-480.0, 20.0], [-480.0, -280.0]],
            &[[0.0, -280.0], [0.0, -103.5]],
            &[[0.0, 320.0], [0.0, 270.0]],
            &[[0.0, 270.0], [0.0, 100.0]],
            &[[0.0, 100.0], [0.0, -16.5]],
            &[[-480.0, 20.0], [-240.0, 20.0]],
            &[[480.0, 20.0], [420.0, 20.0]],
            &[[0.0, 270.0], [-6.5, 270.0]],
            &[[150.0, 320.0], [150.0, 308.5]],
            &[[0.0, 100.0], [8.0, 100.0]],
        ];
        assert_eq!(streets.half_width_m, 3.0);
        assert_eq!(streets.lanes.len(), expected.len());
        for (lane, &path) in streets.lanes.iter().zip(expected) {
            assert_eq!(lane.path, path);
            assert_eq!(
                lane.ends.map(|n| streets.nodes[n]),
                [path[0], path[path.len() - 1]]
            );
        }
    }

    #[test]
    #[ignore = "requires --skip city-dir=<private step 6b folder>"]
    fn private_city_stair_passes_but_three_spurs_and_two_hall_loops_fail() {
        let dir = env::args()
            .find_map(|arg| arg.strip_prefix("city-dir=").map(PathBuf::from))
            .expect("pass --skip city-dir=<private step 6b folder>");
        let text = fs::read_to_string(dir.join("table_city.ron")).unwrap();
        let bytes = fs::read(dir.join("heights.bin")).unwrap();
        assert_eq!(
            format!("{:x}", Sha256::digest(text.as_bytes())),
            "f79384e7030f21ad33c2bd173670884a6243131e67075db5c406d3a9c7fe1af9"
        );
        assert_eq!(
            format!("{:x}", Sha256::digest(&bytes)),
            "7a070d3cde643b952b019ebf6a5fe81ab58dab6a22568ef517577db8ad4aedcc"
        );
        let city = parse_city_table(&text, &bytes).unwrap();
        let grid = city.street_grid.as_ref().unwrap();
        let origin = [-492, -380]; // NORTH_WEST of the pinned step 6b export.
        let streets = Streets::of(&city);
        let half = streets.half_width_m;
        let stair = [[3, 146], [3, 340]];
        assert_eq!(city.stair_segments, [stair]);
        assert_eq!(half, 3.0);
        assert!(safe_corridor(grid, origin, &stair.map(map_point), half));
        assert_eq!(
            split_crossings(grid, origin, &[stair], half),
            Some(vec![stair])
        );

        let mut spurs = Vec::new();
        for stop in &streets.stops {
            if stop.kind == StopKind::StreetEnd {
                continue;
            }
            let lane = streets
                .lanes
                .iter()
                .find(|lane| lane.ends[1] == stop.node)
                .unwrap();
            assert!(!safe_corridor(grid, origin, &lane.path, half), "{lane:?}");
            spurs.push(stop.kind);
        }
        assert_eq!(spurs, [StopKind::Hall, StopKind::Hall, StopKind::Plaza]);

        let mut loops = 0;
        for hall in &city.places {
            if matches!(hall.place, Place::BenchHall(_)) {
                let bounds = Block::hall_loop(hall, city.walkers.hall_loop_offset_m as f32);
                let [w, n] = bounds.min;
                let [e, s] = bounds.max;
                let path = [[w, n], [e, n], [e, s], [w, s], [w, n]];
                assert!(!safe_corridor(grid, origin, &path, 0.0), "{path:?}");
                loops += 1;
            }
        }
        assert_eq!(loops, 2);
    }
}
