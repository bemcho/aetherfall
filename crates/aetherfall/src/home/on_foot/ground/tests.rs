use std::{
    error::Error as _,
    f32::consts::{FRAC_1_SQRT_2, FRAC_PI_4},
    fs,
    sync::mpsc,
    time::{Duration, Instant},
};

use bevy::tasks::{TaskPool, block_on};
use serde_json::{Value, json};

use super::super::super::art::city;
use super::*;
use crate::tests::Scratch;

type Face = [Vec3; 3];

const CELL: f32 = 32.;
const BORDER: f32 = 2.;
/// One real millimetre, at 3 city units to a real metre.
const MM: f32 = 0.003;
/// The walk's body and limits, in city units.
const BODY: BodySize = BodySize {
    radius_m: 0.9,
    height_m: 5.22,
};
const LIMITS: StepLimits = StepLimits {
    up_m: 1.05,
    down_m: 1.2,
    steepest_rad: FRAC_PI_4,
};
/// The ways of one picture at 20 pictures a second.
const RUN: f32 = 0.675;
const ROLL: f32 = 1.125;
const WAIT: Duration = Duration::from_secs(30);

const HOME: Cell = Cell { east: 0, south: 0 };
const EAST: Cell = Cell { east: 1, south: 0 };

// The format, written out: a test that took it from the reader could not see it change.
const MAGIC: &[u8; 8] = b"AFCELL01";
const INDEX_NAME: &str = "cells.json";
const MOST_CORNERS_NAMED_SHORT: usize = 65_536;

/// The coarsest steps measured on the 690 cells of r14: 1.63 real mm in plan, 1.42 in height.
const PLAN_STEP: f32 = 1.63 * MM;
const HEIGHT_STEP: f32 = 1.42 * MM;
/// A shared corner lies at most 1.42 real mm higher in one cell than in its neighbour; the rest is
/// f32 at a height of 1600 units (0.04 real mm).
const ROUNDING: f32 = 1.5 * MM;
const HIGH_ROOT: f32 = 1600.;
/// Nearly half a step: as far as rounding moves a place, and clear of the tie.
const NEARLY_HALF: f32 = 0.48;
/// Over a slope of 1 in 4, each corner a whole number of height steps high.
const RISE_IN_TWO: f32 = 117. * HEIGHT_STEP;
/// A step edge that the body may climb, a whole number of height steps high.
const KERB: f32 = 140. * HEIGHT_STEP;
/// To and fro over the border at x = 32, then weaving over it along it, past the one at z = 32.
const AROUND_THE_BORDER: [(Vec2, u8); 7] = [
    (Vec2::new(RUN, 0.), 12),
    (Vec2::new(-RUN, 0.), 12),
    (Vec2::new(RUN, 0.), 5),
    (Vec2::new(0.3, 0.55), 4),
    (Vec2::new(-0.3, 0.55), 8),
    (Vec2::new(0.3, 0.55), 8),
    (Vec2::new(-0.3, 0.55), 4),
];

/// The cell size and border of a small city.
#[derive(Clone, Copy)]
struct Sizes {
    cell: f32,
    border: f32,
}

const USUAL: Sizes = Sizes {
    cell: CELL,
    border: BORDER,
};

fn register() -> String {
    "1a".repeat(32)
}

fn at(x: f32, z: f32) -> Vec3 {
    Vec3::new(x, 0., z)
}

fn quad(a: Vec3, b: Vec3, c: Vec3, d: Vec3) -> [Face; 2] {
    [[a, b, c], [a, c, d]]
}

/// Level ground at height 0 from `low` to `high`, east and south, in tiles of side `tile`.
fn ground_tiles(low: f32, high: f32, tile: f32) -> Vec<Face> {
    let count = ((high - low) / tile).round() as u16;
    let line = |number: u16| low + f32::from(number) * tile;
    (0..count)
        .flat_map(|east| (0..count).map(move |south| (east, south)))
        .flat_map(|(east, south)| {
            let (west, north) = (line(east), line(south));
            let (far, near) = (line(east + 1), line(south + 1));
            quad(
                at(west, north),
                at(far, north),
                at(far, near),
                at(west, near),
            )
        })
        .collect()
}

/// The ground of the small city: cells -1 to 2 each way.
fn open_country() -> Vec<Face> {
    ground_tiles(-30., 92., 2.)
}

/// An upright wall from the ground, in 30 pieces from `start`.
fn wall(start: Vec3, piece: Vec3, height: f32) -> Vec<Face> {
    let up = Vec3::Y * height;
    (0..30_u8)
        .flat_map(|number| {
            let a = start + piece * f32::from(number);
            quad(a, a + piece, a + piece + up, a + up)
        })
        .collect()
}

/// The open country with a wall across the way east, at `x`.
fn with_wall_at(x: f32) -> Vec<Face> {
    let mut faces = open_country();
    faces.extend(wall(at(x, -10.), Vec3::Z * 2., 6.));
    faces
}

/// The open country, rising east at 1 in 4, level with the ground at x = 32.
fn slope() -> Vec<Face> {
    let risen = |corner: Vec3| corner.with_y((corner.x - CELL) / 2. * RISE_IN_TWO);
    open_country()
        .into_iter()
        .map(|face| face.map(risen))
        .collect()
}

/// The open country, a kerb higher east of x = 32.
fn kerb_on_the_border() -> Vec<Face> {
    let mut faces: Vec<Face> = open_country()
        .into_iter()
        .map(|face| {
            let east = face.iter().all(|corner| corner.x >= CELL);
            face.map(|corner| corner + Vec3::Y * if east { KERB } else { 0. })
        })
        .collect();
    faces.extend(wall(at(CELL, -10.), Vec3::Z * 2., KERB));
    faces
}

fn cells_near(face: &Face, sizes: Sizes) -> Vec<Cell> {
    let number = |units: f32| (units / sizes.cell).floor() as i32;
    let low = face[0].min(face[1]).min(face[2]);
    let high = face[0].max(face[1]).max(face[2]);
    (number(low.x - sizes.border)..=number(high.x + sizes.border))
        .flat_map(|east| {
            (number(low.z - sizes.border)..=number(high.z + sizes.border))
                .map(move |south| Cell { east, south })
        })
        .collect()
}

/// Where the 16-bit numbers of a cell's corners stand.
struct Grid {
    low: Vec3,
    step: Vec3,
}

impl Grid {
    /// The finest grid that holds the corners, as the baker chooses it.
    fn around(corners: &[Vec3]) -> Self {
        let low = corners.iter().copied().fold(Vec3::INFINITY, Vec3::min);
        let high = corners.iter().copied().fold(Vec3::NEG_INFINITY, Vec3::max);
        let step = (high - low).max(Vec3::splat(1e-3)) / f32::from(u16::MAX);
        Self { low, step }
    }

    fn number(&self, corner: Vec3) -> [u16; 3] {
        let number = ((corner - self.low) / self.step).round();
        assert!(
            number.min_element() >= 0. && number.max_element() <= f32::from(u16::MAX),
            "{corner} lies off the grid"
        );
        number.to_array().map(|steps| steps as u16)
    }
}

/// The coarsest grids of r14, moved against each other: an even cell puts the place `anchor` this
/// share of a step farther along each axis, an odd cell the same short of it.
#[derive(Clone, Copy)]
struct Coarse {
    anchor: Vec3,
    even_cells: Vec3,
}

impl Coarse {
    fn grid(self, cell: Cell) -> Grid {
        let numbers_below_the_anchor = Vec3::splat(32_768.);
        let step = Vec3::new(PLAN_STEP, HEIGHT_STEP, PLAN_STEP);
        let odd = (cell.east + cell.south).rem_euclid(2) == 1;
        let moved = if odd {
            -self.even_cells
        } else {
            self.even_cells
        };
        Grid {
            low: self.anchor - (numbers_below_the_anchor - moved) * step,
            step,
        }
    }
}

/// A cell's file as `tools/bake_walk_tiles.py` writes it.
fn packed_mesh(corners: &[Vec3], triangles: &[[u32; 3]], cell: Cell, grid: &Grid) -> Vec<u8> {
    let mut bytes = MAGIC.to_vec();
    bytes.extend([0x1a; 32]);
    bytes.extend(cell.east.to_le_bytes());
    bytes.extend(cell.south.to_le_bytes());
    bytes.extend((corners.len() as u32).to_le_bytes());
    bytes.extend((triangles.len() as u32).to_le_bytes());
    for vector in [grid.low, grid.step] {
        bytes.extend(vector.to_array().into_iter().flat_map(f32::to_le_bytes));
    }
    for &corner in corners {
        bytes.extend(grid.number(corner).into_iter().flat_map(u16::to_le_bytes));
    }
    for &number in triangles.iter().flatten() {
        if corners.len() <= MOST_CORNERS_NAMED_SHORT {
            bytes.extend((number as u16).to_le_bytes());
        } else {
            bytes.extend(number.to_le_bytes());
        }
    }
    bytes
}

fn sum(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Writes the cells of a city of `faces` and their index into a scratch folder.
fn baked(test: &str, faces: &[Face]) -> Scratch {
    baked_with(test, faces, USUAL, |_, corners| Grid::around(corners))
}

fn baked_with(
    test: &str,
    faces: &[Face],
    sizes: Sizes,
    grid_of: impl Fn(Cell, &[Vec3]) -> Grid,
) -> Scratch {
    let scratch = Scratch::new(&format!("ground-{test}"));
    let mut cells = BTreeMap::<Cell, Vec<Face>>::new();
    for face in faces {
        for cell in cells_near(face, sizes) {
            cells.entry(cell).or_default().push(*face);
        }
    }
    let entries: Vec<Value> = cells
        .iter()
        .map(|(&cell, faces)| {
            let corners = faces.as_flattened();
            let triangles: Vec<[u32; 3]> = (0..faces.len() as u32)
                .map(|face| [3 * face, 3 * face + 1, 3 * face + 2])
                .collect();
            let bytes = packed_mesh(corners, &triangles, cell, &grid_of(cell, corners));
            let file = format!("{}_{}.solid", cell.east, cell.south);
            fs::write(scratch.0.join(&file), &bytes).unwrap();
            json!({
                "file": file, "east": cell.east, "south": cell.south,
                "triangles": faces.len(), "bytes": bytes.len(), "sha256": sum(&bytes),
            })
        })
        .collect();
    let index = json!({
        "format": "AFCELL01", "register_sha256": register(), "flow_sha256": "",
        "cell_units": sizes.cell, "border_units": sizes.border, "rim_triangles": 0,
        "cells": entries,
    });
    fs::write(scratch.0.join(INDEX_NAME), index.to_string()).unwrap();
    scratch
}

fn open_at(folder: &Path, root: f32) -> Result<Ground, GroundError> {
    AsyncComputeTaskPool::get_or_init(TaskPool::default);
    block_on(Ground::open(folder.into(), register(), root))
}

fn open(folder: &Path) -> Result<Ground, GroundError> {
    open_at(folder, 0.)
}

fn city_of(test: &str, faces: &[Face]) -> (Scratch, Ground) {
    let scratch = baked(test, faces);
    let ground = open(&scratch.0).unwrap();
    (scratch, ground)
}

/// Pictures at one place until `done`. Returns the reads that were started, in their order.
fn hold_until(
    ground: &mut Ground,
    feet: Vec3,
    heading: Vec2,
    done: impl Fn(&Ground) -> bool,
) -> Vec<Cell> {
    let began = Instant::now();
    let mut reads = Vec::new();
    loop {
        ground.hold_around(feet, heading);
        if let Some(coming) = &ground.coming
            && reads.last() != Some(&coming.cell)
        {
            reads.push(coming.cell);
        }
        if done(ground) {
            return reads;
        }
        assert!(began.elapsed() < WAIT, "still waiting after {reads:?}");
        std::thread::yield_now();
    }
}

/// Holds at `feet` until nothing is left to read there.
fn settle(ground: &mut Ground, feet: Vec3) -> Vec<Cell> {
    hold_until(ground, feet, Vec2::ZERO, |ground| ground.coming.is_none())
}

fn never_arriving(cell: Cell) -> Coming {
    never_arriving_with(cell, ())
}

/// A read that never ends and keeps `kept` for as long as it is not let go.
fn never_arriving_with(cell: Cell, kept: impl Send + 'static) -> Coming {
    Coming {
        cell,
        read: AsyncComputeTaskPool::get().spawn(async move {
            let _kept = kept;
            std::future::pending().await
        }),
    }
}

fn walk(ground: &Ground, mut feet: Vec3, way: Vec2, pictures: u8) -> Vec3 {
    for _ in 0..pictures {
        feet = ground.step(feet, way, BODY, LIMITS).feet;
    }
    feet
}

/// Walks the cells and one single mesh side by side, picture by picture.
fn walk_alike(ground: &Ground, whole: &SolidMesh, start: Vec3, legs: &[(Vec2, u8)]) -> Vec3 {
    let (mut here, mut there) = (start, start);
    for &(way, pictures) in legs {
        for picture in 0..pictures {
            here = ground.step(here, way, BODY, LIMITS).feet;
            there = whole.step(there, way, BODY, LIMITS).feet;
            assert!(
                here.distance(there) < MM,
                "{way} picture {picture}: {here} on the cells, {there} on one mesh"
            );
        }
    }
    here
}

/// A small city of coarse cells that stands high, and the same as one exact mesh.
fn coarse_city(test: &str, faces: &[Face], coarse: Coarse) -> (Scratch, Ground, SolidMesh) {
    let scratch = baked_with(test, faces, USUAL, |cell, _| coarse.grid(cell));
    let ground = open_at(&scratch.0, HIGH_ROOT).unwrap();
    let raised: Vec<Face> = faces
        .iter()
        .map(|face| face.map(|corner| corner + Vec3::Y * HIGH_ROOT))
        .collect();
    (scratch, ground, SolidMesh::new(&raised).unwrap())
}

/// Walks coarse cells and one exact mesh side by side: the cells may round, not catch. Gives the
/// place on the cells after each picture.
fn walk_beside(ground: &Ground, whole: &SolidMesh, start: Vec3, legs: &[(Vec2, u8)]) -> Vec<Vec3> {
    let (mut here, mut there) = (start, start);
    let mut path = Vec::new();
    for &(way, pictures) in legs {
        for picture in 0..pictures {
            let cells = ground.step(here, way, BODY, LIMITS);
            let mesh = whole.step(there, way, BODY, LIMITS);
            (here, there) = (cells.feet, mesh.feet);
            assert!(
                mesh.blocked || !cells.blocked,
                "{way} picture {picture}: caught at {here}, one mesh goes on to {there}"
            );
            assert!(
                (here.y - there.y).abs() <= ROUNDING,
                "{way} picture {picture}: {here} on the cells, {there} on one mesh"
            );
            path.push(here);
        }
    }
    path
}

#[test]
fn a_run_on_a_slope_round_a_border_of_coarse_cells_is_as_on_one_mesh() {
    let coarse = Coarse {
        anchor: Vec3::ZERO,
        even_cells: Vec3::new(NEARLY_HALF, -NEARLY_HALF, NEARLY_HALF),
    };
    let (_scratch, mut ground, whole) = coarse_city("coarse-slope", &slope(), coarse);
    let start = Vec3::new(28., HIGH_ROOT - 2. * RISE_IN_TWO, 24.);
    settle(&mut ground, start);

    let path = walk_beside(&ground, &whole, start, &AROUND_THE_BORDER);

    let end = path[path.len() - 1];
    assert!(end.z > 36. && (end.x - 31.4).abs() < 0.1, "{end}");
}

/// The edge stands on the plan grid of every cell: a round foot turns a moved edge into more
/// height than the move, by the grid's own error and not the border's.
#[test]
fn a_run_on_a_kerb_round_a_border_of_coarse_cells_is_as_on_one_mesh() {
    let coarse = Coarse {
        anchor: Vec3::new(CELL, 0., 0.),
        even_cells: Vec3::new(0., -NEARLY_HALF, 0.),
    };
    let (_scratch, mut ground, whole) = coarse_city("coarse-kerb", &kerb_on_the_border(), coarse);
    let start = Vec3::new(28., HIGH_ROOT, 24.);
    settle(&mut ground, start);

    let path = walk_beside(&ground, &whole, start, &AROUND_THE_BORDER);

    let highest = path.iter().map(|feet| feet.y).fold(f32::MIN, f32::max);
    let end = path[path.len() - 1];
    assert!(highest > HIGH_ROOT + KERB - ROUNDING, "{highest}");
    assert!(end.z > 36. && (end.x - 31.4).abs() < 0.1, "{end}");
}

#[test]
fn a_body_sliding_along_a_wall_of_coarse_cells_stays_clear_past_the_border() {
    let mut faces = open_country();
    faces.extend(wall(at(-10., 20.), Vec3::X * 2., 6.));
    // The eastern cell has the floor lower and the wall nearer to the body.
    let coarse = Coarse {
        anchor: Vec3::new(0., 0., 20.),
        even_cells: Vec3::new(0., NEARLY_HALF, NEARLY_HALF),
    };
    let (_scratch, mut ground, whole) = coarse_city("coarse-wall", &faces, coarse);
    let start = Vec3::new(28., HIGH_ROOT, 17.5);
    settle(&mut ground, start);
    let (from, to) = (
        Vec3::new(31., HIGH_ROOT + 1.5, 18.),
        Vec3::new(31., HIGH_ROOT + 1.5, 22.),
    );
    let way_in = |cell: Cell| ground.held[&cell].ball_way(from, to, 0.3);
    let nearer_in_the_east = (way_in(HOME) - way_in(EAST)) * (to.z - from.z);
    assert!(nearer_in_the_east > 1.2 * MM, "{nearer_in_the_east}");

    let path = walk_beside(&ground, &whole, start, &[(Vec2::new(0.5, 0.45), 16)]);

    let end = path[path.len() - 1];
    assert!(end.x > 35.5 && (end.z - 19.1).abs() < 0.01, "{end}");
    for feet in path.into_iter().filter(|feet| feet.x >= CELL) {
        assert!(
            ground.is_clear(feet, BODY),
            "in the wall or floor at {feet}"
        );
    }
}

/// The step that crosses a border is taken in the cell it starts in, and leaves the feet on that
/// cell's floor.
#[test]
fn a_body_is_clear_where_a_step_onto_a_higher_cell_leaves_it() {
    let coarse = Coarse {
        anchor: Vec3::ZERO,
        even_cells: Vec3::new(0., -NEARLY_HALF, 0.),
    };
    let (_scratch, mut ground, _) = coarse_city("coarse-floor", &open_country(), coarse);
    let start = Vec3::new(31., HIGH_ROOT, 16.);
    settle(&mut ground, start);
    let border = Vec3::new(CELL, HIGH_ROOT, 16.);
    let floor_of = |cell: Cell| ground.held[&cell].floor(border, 1., 1.).unwrap().0;
    let higher_in_the_east = floor_of(EAST) - floor_of(HOME);
    assert!(higher_in_the_east > 1.2 * MM, "{higher_in_the_east}");

    let feet = walk(&ground, start, Vec2::X * RUN, 2);

    assert!(feet.x > CELL, "{feet}");
    assert!(ground.is_clear(feet, BODY), "in the floor at {feet}");
}

#[test]
fn a_run_over_a_border_and_back_is_a_run_on_one_mesh() {
    let faces = open_country();
    let (_scratch, mut ground) = city_of("over", &faces);
    let whole = SolidMesh::new(&faces).unwrap();
    settle(&mut ground, at(28., 16.));

    let over = walk_alike(&ground, &whole, at(28., 16.), &[(Vec2::X * RUN, 12)]);
    let back = walk_alike(&ground, &whole, over, &[(Vec2::NEG_X * RUN, 12)]);

    assert!(over.x > 36. && back.x < 28.1, "{over} {back}");
}

#[test]
fn a_run_along_a_border_is_a_run_on_one_mesh() {
    let faces = open_country();
    let (_scratch, mut ground) = city_of("along", &faces);
    let whole = SolidMesh::new(&faces).unwrap();
    settle(&mut ground, at(31.8, 20.));
    // Weaving over the eastern border, past the southern one.
    let weave = Vec2::new(0.1, 0.66);

    let there = walk_alike(&ground, &whole, at(31.8, 20.), &[(weave, 30)]);
    let back = walk_alike(&ground, &whole, there, &[(-weave, 30)]);

    assert!(
        there.x > 34. && there.z > 39. && back.z < 21.,
        "{there} {back}"
    );
}

#[test]
fn a_wall_just_behind_a_border_is_met_from_both_sides() {
    let faces = with_wall_at(32.5);
    let (_scratch, mut ground) = city_of("behind", &faces);
    let whole = SolidMesh::new(&faces).unwrap();
    settle(&mut ground, at(28., 20.));

    for (start, way, stops_at) in [
        (at(28., 20.), Vec2::new(0.5, 0.45), 31.6),
        (at(36., 20.), Vec2::new(-0.5, 0.45), 33.4),
    ] {
        let against = walk_alike(&ground, &whole, start, &[(way, 30)]);
        assert!(
            (against.x - stops_at).abs() < 0.01 && against.z > 32.,
            "{against}"
        );
        walk_alike(&ground, &whole, against, &[(-way, 6)]);
    }
}

/// The wall stands past all that the first cell's file holds.
#[test]
fn a_long_step_is_cut_before_it_passes_what_its_cell_knows() {
    let (_scratch, mut ground) = city_of("cut-way", &with_wall_at(34.5));
    settle(&mut ground, at(31.9, 16.));

    let stepped = ground.step(at(31.9, 16.), Vec2::X * 4., BODY, LIMITS);

    assert!((stepped.feet.x - 33.6).abs() < 0.01, "{stepped:?}");
    assert!(stepped.blocked);
}

/// A piece is the border less the body less the margin: 1 here, not 1.1.
#[test]
fn a_piece_leaves_room_in_the_border_for_what_a_step_looks_at_past_the_body() {
    let (_scratch, mut ground) = city_of("margin", &open_country());
    settle(&mut ground, at(28., 16.));
    ground.held.remove(&EAST);

    let stepped = ground.step(at(31., 16.), Vec2::X * 2.1, BODY, LIMITS);

    // Three pieces of 0.7, the second past the border. Two of 1.05 would leave the body at 31.
    assert!(
        stepped.blocked && (stepped.feet.x - 31.7).abs() < 0.01,
        "{stepped:?}"
    );
}

#[test]
fn a_late_cell_stops_the_body_until_it_is_there() {
    let (_scratch, mut ground) = city_of("late", &open_country());
    settle(&mut ground, at(28., 16.));
    ground.held.remove(&EAST);
    ground.coming = Some(never_arriving(EAST));

    let mut feet = at(28., 16.);
    let mut blocked = false;
    for _ in 0..12 {
        let stepped = ground.step(feet, Vec2::X * RUN, BODY, LIMITS);
        (feet, blocked) = (stepped.feet, stepped.blocked);
        ground.hold_around(feet, Vec2::X);
        assert!(feet.y > -MM, "under the floor: {feet}");
    }

    assert!(blocked && feet.x < CELL && feet.x > CELL - RUN, "{feet}");
    assert!(feet.y.abs() < MM, "{feet}");
    assert_eq!(ground.state_at(feet + Vec3::X * RUN), CellState::Coming);

    ground.coming = None;
    settle(&mut ground, feet);
    let on = walk(&ground, feet, Vec2::X * RUN, 6);
    assert!(on.x > 34. && on.y.abs() < MM, "{on}");
}

#[test]
fn a_roll_over_the_corner_of_four_cells_is_a_roll_on_one_mesh() {
    let faces = open_country();
    let (_scratch, mut ground) = city_of("corner", &faces);
    let whole = SolidMesh::new(&faces).unwrap();
    settle(&mut ground, at(28., 28.));
    let way = Vec2::splat(ROLL * FRAC_1_SQRT_2);

    let end = walk_alike(&ground, &whole, at(28., 28.), &[(way, 10)]);
    assert!(end.x > 35. && end.z > 35., "{end}");

    // One picture after a stall, longer than a cell reaches past its border.
    let leap = walk_alike(&ground, &whole, at(28., 28.), &[(Vec2::splat(12.), 1)]);
    assert!((leap.x - 40.).abs() < 0.01, "{leap}");
}

#[test]
fn a_body_too_wide_for_the_border_and_ways_that_cannot_be_walked_stay() {
    let (_scratch, mut ground) = city_of("refused-step", &open_country());
    let feet = at(16., 16.);
    settle(&mut ground, feet);
    let wide = |radius_m| BodySize {
        radius_m,
        height_m: 8.,
    };

    for stepped in [
        ground.step(feet, Vec2::X, wide(BORDER), LIMITS),
        ground.step(feet, Vec2::X, wide(BORDER + 1.), LIMITS),
        // More pieces than a `u32` counts.
        ground.step(feet, Vec2::X * 1e10, BODY, LIMITS),
        ground.step(feet, Vec2::new(f32::NAN, 0.), BODY, LIMITS),
        ground.step(feet, Vec2::new(f32::INFINITY, 0.), BODY, LIMITS),
    ] {
        assert!(stepped.blocked && stepped.feet == feet, "{stepped:?}");
    }
    let nowhere = ground.step(Vec3::NAN, Vec2::X, BODY, LIMITS);
    assert!(nowhere.blocked, "{nowhere:?}");
}

#[test]
fn only_held_ground_is_floor_and_room() {
    let scratch = baked("questions", &open_country());
    let mut ground = open_at(&scratch.0, 100.).unwrap();
    let feet = Vec3::new(16., 100., 16.);
    assert_eq!(ground.state_at(feet), CellState::Coming);
    assert!(!ground.is_clear(feet, BODY));
    assert_eq!(ground.floor(feet, 1., 1.), None);
    assert_eq!(ground.ball_way(Vec3::NAN, feet, 0.3), 0.0);

    settle(&mut ground, feet);

    let (height, _) = ground.floor(feet, 1., 1.).unwrap();
    assert!((height - 100.).abs() < MM, "{height}");
    assert!(ground.is_clear(feet, BODY));
    assert_eq!(ground.state_at(feet), CellState::Held);
    assert_eq!(ground.state_at(at(400., 16.)), CellState::NotInCity);
}

#[test]
fn one_read_at_a_time_the_cell_under_the_feet_first_then_the_one_ahead() {
    let (_scratch, mut ground) = city_of("order", &open_country());
    // The western neighbour is the nearer one, the walker goes east.
    let feet = at(33., 16.);

    let coming = |ground: &Ground| ground.coming.as_ref().map(|coming| coming.cell);

    ground.hold_around(feet, Vec2::X);
    assert!(ground.held.is_empty(), "the picture waited for a read");
    assert_eq!(coming(&ground), Some(EAST));
    hold_until(&mut ground, feet, Vec2::X, |ground| !ground.held.is_empty());
    assert_eq!(coming(&ground), Some(Cell { east: 2, south: 0 }));

    // Outside the cells wanted here, so that only a second read could take its place.
    let outside = Cell {
        east: -1,
        south: -1,
    };
    ground.coming = Some(never_arriving(outside));
    ground.hold_around(feet, Vec2::X);
    assert_eq!(coming(&ground), Some(outside));
}

#[test]
fn a_walk_to_and_fro_over_a_border_reads_no_cell_twice() {
    let (_scratch, mut ground) = city_of("to-and-fro", &open_country());
    let mut reads = Vec::new();

    for x in [30., 34., 30., 34., 30.] {
        reads.extend(settle(&mut ground, at(x, 16.)));
    }

    let different: BTreeSet<Cell> = reads.iter().copied().collect();
    assert_eq!((reads.len(), different.len()), (12, 12), "{reads:?}");

    settle(&mut ground, at(80., 16.));
    let columns: BTreeSet<i32> = ground.held.keys().map(|cell| cell.east).collect();
    assert_eq!(columns, BTreeSet::from([0, 1, 2]));

    settle(&mut ground, at(400., 16.));
    assert!(ground.held.is_empty());
}

#[test]
fn a_cell_that_arrives_after_the_walker_has_gone_is_not_kept() {
    let (_scratch, mut ground) = city_of("stale", &open_country());
    ground.hold_around(at(16., 16.), Vec2::ZERO);
    assert!(ground.coming.is_some());

    settle(&mut ground, at(400., 16.));

    assert!(ground.held.is_empty());
}

#[test]
fn a_ball_meets_a_wall_of_the_next_cell() {
    let faces = with_wall_at(40.);
    let (_scratch, mut ground) = city_of("ball-next", &faces);
    let whole = SolidMesh::new(&faces).unwrap();
    settle(&mut ground, at(28., 16.));
    let (from, to) = (Vec3::new(28., 1.5, 16.), Vec3::new(44., 1.5, 16.));
    assert_eq!(ground.held[&HOME].ball_way(from, to, 0.3), 1.0);

    let way = ground.ball_way(from, to, 0.3);

    assert!(
        way < 0.75 && (way - whole.ball_way(from, to, 0.3)).abs() < 1e-4,
        "{way}"
    );
}

#[test]
fn a_wall_held_by_two_cells_stops_a_ball_where_one_mesh_does() {
    let faces = with_wall_at(33.);
    let (_scratch, mut ground) = city_of("ball-both", &faces);
    let whole = SolidMesh::new(&faces).unwrap();
    settle(&mut ground, at(28., 16.));
    let (from, to) = (Vec3::new(28., 1.5, 16.), Vec3::new(44., 1.5, 20.));

    let way = ground.ball_way(from, to, 0.3);

    assert!(
        way < 1. && (way - whole.ball_way(from, to, 0.3)).abs() < 1e-4,
        "{way}"
    );
}

#[test]
fn a_cell_of_65536_corners_has_short_numbers_and_one_more_has_long_ones() {
    let triangle = [Vec3::ZERO, Vec3::Z * 10., Vec3::X * 10.];
    for count in [65_536, 65_537] {
        let mut corners = vec![Vec3::ZERO; count];
        corners[1] = triangle[1];
        corners[count - 1] = triangle[2];
        let grid = Grid::around(&corners);
        let bytes = packed_mesh(&corners, &[[0, 1, count as u32 - 1]], HOME, &grid);

        let faces = decode(&bytes, &register(), HOME, 0.).unwrap();

        assert!(
            faces.len() == 1
                && faces[0]
                    .iter()
                    .zip(triangle)
                    .all(|(read, written)| read.distance(written) < MM),
            "{count}: {faces:?}"
        );
    }
}

#[test]
fn the_cells_have_the_size_and_border_that_the_index_names() {
    let sizes = Sizes {
        cell: 16.,
        border: 3.,
    };
    let scratch = baked_with("other-sizes", &open_country(), sizes, |_, corners| {
        Grid::around(corners)
    });
    let mut ground = open(&scratch.0).unwrap();
    // Too wide for a border of 2.
    let wide = BodySize {
        radius_m: 2.5,
        height_m: 6.,
    };

    let mut feet = at(10., 8.);
    for _ in 0..40 {
        settle(&mut ground, feet);
        let stepped = ground.step(feet, Vec2::X * RUN, wide, LIMITS);
        assert!(!stepped.blocked, "{stepped:?}");
        feet = stepped.feet;
    }

    assert!((feet.x - 37.).abs() < 0.01 && feet.y.abs() < MM, "{feet}");
}

#[test]
fn a_failed_cell_is_asked_for_once_and_stops_the_body() {
    let scratch = baked("failed", &open_country());
    let path = scratch.0.join("1_0.solid");
    let mut bytes = fs::read(&path).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    fs::write(&path, bytes).unwrap();
    let mut ground = open(&scratch.0).unwrap();

    let mut reads = settle(&mut ground, at(28., 16.));
    reads.extend(settle(&mut ground, at(16., 16.)));
    reads.extend(settle(&mut ground, at(28., 16.)));

    assert_eq!(reads.iter().filter(|&&cell| cell == EAST).count(), 1);
    assert_eq!(ground.held.len(), 8);
    assert_eq!(ground.state_at(at(34., 16.)), CellState::Failed);
    let feet = walk(&ground, at(28., 16.), Vec2::X * RUN, 12);
    assert!(feet.x < CELL && feet.x > CELL - RUN, "{feet}");
    // Not held fast there.
    assert!(walk(&ground, feet, Vec2::NEG_X * RUN, 4).x < feet.x - 2.);
}

#[test]
fn a_failed_cell_is_read_again_only_by_a_ground_opened_anew() {
    let scratch = baked("put-right", &open_country());
    let path = scratch.0.join("1_0.solid");
    let sound = fs::read(&path).unwrap();
    fs::write(&path, &sound[1..]).unwrap();
    let mut ground = open(&scratch.0).unwrap();
    settle(&mut ground, at(28., 16.));
    fs::write(&path, &sound).unwrap();

    // Away and back, so that every other cell is read a second time.
    settle(&mut ground, at(400., 16.));
    let reads = settle(&mut ground, at(28., 16.));

    assert!(reads.contains(&HOME) && !reads.contains(&EAST), "{reads:?}");
    assert_eq!(ground.state_at(at(34., 16.)), CellState::Failed);
    let mut anew = open(&scratch.0).unwrap();
    settle(&mut anew, at(28., 16.));
    assert_eq!(anew.state_at(at(34., 16.)), CellState::Held);
}

#[test]
fn leaving_the_walk_gives_every_held_mesh_to_the_task_pool() {
    let (_scratch, mut ground) = city_of("leaving", &open_country());
    settle(&mut ground, at(28., 16.));
    assert_eq!(ground.held.len(), 9);
    let before = HANDED_TO_THE_POOL.get();

    drop(ground);

    assert_eq!(HANDED_TO_THE_POOL.get() - before, 9);
}

#[test]
fn leaving_the_walk_also_gives_away_the_mesh_of_a_read_that_has_finished() {
    let (_scratch, mut ground) = city_of("leaving-finished", &open_country());
    ground.hold_around(at(16., 16.), Vec2::ZERO);
    let began = Instant::now();
    while !ground
        .coming
        .as_ref()
        .is_some_and(|coming| coming.read.is_finished())
    {
        assert!(began.elapsed() < WAIT, "the read does not finish");
        std::thread::yield_now();
    }
    let before = HANDED_TO_THE_POOL.get();

    drop(ground);

    assert_eq!(HANDED_TO_THE_POOL.get() - before, 1);
}

#[test]
fn leaving_the_walk_lets_go_of_a_read_under_way() {
    let (_scratch, mut ground) = city_of("leaving-under-way", &open_country());
    let (kept, let_go) = mpsc::channel::<()>();
    ground.coming = Some(never_arriving_with(EAST, kept));

    drop(ground);

    assert_eq!(
        let_go.recv_timeout(WAIT),
        Err(mpsc::RecvTimeoutError::Disconnected)
    );
}

/// Why an index, changed by `change`, is refused.
fn refused_index(test: &str, change: impl FnOnce(&mut Value)) -> Option<GroundError> {
    let scratch = baked(test, &ground_tiles(2., 28., 2.));
    let path = scratch.0.join(INDEX_NAME);
    let mut index: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    change(&mut index);
    fs::write(&path, index.to_string()).unwrap();
    open(&scratch.0).err()
}

#[test]
fn an_index_of_another_city_or_kind_is_refused() {
    let other_city = refused_index("index-city", |index| {
        index["register_sha256"] = json!("2b".repeat(32));
    });
    let other_kind = refused_index("index-kind", |index| index["format"] = json!("AFCELL02"));

    assert!(matches!(other_city, Some(GroundError::WrongCity)));
    assert!(matches!(other_kind, Some(GroundError::UnknownFormat)));
}

#[test]
fn an_index_that_leads_out_of_its_folder_is_refused() {
    for (number, file) in ["../0_0.solid", "/etc/hostname", "a/0_0.solid", "..", ""]
        .into_iter()
        .enumerate()
    {
        let refused = refused_index(&format!("outside-{number}"), |index| {
            index["cells"][0]["file"] = json!(file);
        });
        assert!(
            matches!(refused, Some(GroundError::OutsideFolder)),
            "{file}: {refused:?}"
        );
    }
}

#[test]
fn an_index_with_impossible_numbers_is_refused() {
    let twice = refused_index("twice", |index| {
        let entry = index["cells"][0].clone();
        index["cells"].as_array_mut().unwrap().push(entry);
    });
    let no_border = refused_index("no-border", |index| index["border_units"] = json!(0));
    let no_size = refused_index("no-size", |index| index["cell_units"] = json!(-32));
    let endless = refused_index("endless", |index| index["cell_units"] = json!(1e39));

    for refused in [twice, no_border, no_size, endless] {
        assert!(
            matches!(refused, Some(GroundError::DamagedIndex)),
            "{refused:?}"
        );
    }
}

#[test]
fn a_sum_that_is_none_is_a_damaged_index() {
    for (test, digits) in [
        ("capital-sum", "AB".repeat(32)),
        ("short-sum", "ab".repeat(31)),
        ("wordy-sum", "gh".repeat(32)),
    ] {
        let refused = refused_index(test, |index| index["cells"][0]["sha256"] = json!(digits));
        assert!(
            matches!(refused, Some(GroundError::DamagedIndex)),
            "{digits}: {refused:?}"
        );
    }
}

#[test]
fn an_unusable_mesh_names_its_cause() {
    let error = GroundError::Mesh(SolidMeshError::Empty);

    let cause = error.source().map(ToString::to_string);

    assert_eq!(cause, Some(SolidMeshError::Empty.to_string()));
}

#[test]
fn a_folder_without_an_index_names_it() {
    let scratch = Scratch::new("ground-no-index");

    let refused = open(&scratch.0).err();

    let index = scratch.0.join(INDEX_NAME);
    assert!(
        matches!(&refused, Some(GroundError::Unreadable(path, io::ErrorKind::NotFound)) if *path == index),
        "{refused:?}"
    );
}

/// Why the file of the first cell, changed by `change`, is refused.
fn refused_file(test: &str, change: impl FnOnce(&mut Vec<u8>)) -> GroundError {
    let (_scratch, ground) = city_of(test, &ground_tiles(2., 28., 2.));
    let source = &ground.cells[&HOME];
    let mut bytes = fs::read(&source.path).unwrap();
    change(&mut bytes);
    fs::write(&source.path, bytes).unwrap();
    read_cell(source, &register(), 0.).unwrap_err()
}

/// The same for a file whose size and sum the index was told.
fn refused_content(test: &str, change: impl FnOnce(&mut Vec<u8>)) -> GroundError {
    let (_scratch, ground) = city_of(test, &ground_tiles(2., 28., 2.));
    let mut source = ground.cells[&HOME].clone();
    let mut bytes = fs::read(&source.path).unwrap();
    change(&mut bytes);
    (source.bytes, source.sha256) = (bytes.len() as u64, sum(&bytes));
    fs::write(&source.path, bytes).unwrap();
    read_cell(&source, &register(), 0.).unwrap_err()
}

fn put(bytes: &mut [u8], at: usize, word: [u8; 4]) {
    bytes[at..at + 4].copy_from_slice(&word);
}

#[test]
fn a_file_that_is_not_the_indexed_one_is_refused() {
    let cut = refused_file("cut", |bytes| {
        bytes.pop();
    });
    let grown = refused_file("grown", |bytes| bytes.push(0));
    let changed = refused_file("changed", |bytes| bytes[100] ^= 1);

    assert!(matches!(cut, GroundError::WrongLength), "{cut:?}");
    assert!(matches!(grown, GroundError::WrongLength), "{grown:?}");
    assert!(matches!(changed, GroundError::WrongSum), "{changed:?}");
}

#[test]
fn a_header_of_another_cell_city_or_kind_is_refused() {
    let place = refused_content("other-cell", |bytes| put(bytes, 40, 7_i32.to_le_bytes()));
    let city = refused_content("other-city", |bytes| bytes[8] ^= 1);
    let kind = refused_content("other-kind", |bytes| bytes[7] = b'9');

    assert!(matches!(place, GroundError::WrongPlace), "{place:?}");
    assert!(matches!(city, GroundError::WrongCity), "{city:?}");
    assert!(matches!(kind, GroundError::UnknownFormat), "{kind:?}");
}

#[test]
fn a_corner_number_past_the_last_corner_is_refused() {
    let refused = refused_content("corner-number", |bytes| {
        let last = bytes.len() - 2;
        bytes[last..].copy_from_slice(&u16::MAX.to_le_bytes());
    });

    assert!(
        matches!(refused, GroundError::CornerOutOfRange),
        "{refused:?}"
    );
}

#[test]
fn counts_and_numbers_that_cannot_be_are_damage() {
    let corners = refused_content("corners", |bytes| put(bytes, 48, u32::MAX.to_le_bytes()));
    let triangles = refused_content("triangles", |bytes| put(bytes, 52, u32::MAX.to_le_bytes()));
    let step = refused_content("step", |bytes| put(bytes, 68, f32::INFINITY.to_le_bytes()));
    let low = refused_content("low", |bytes| put(bytes, 56, f32::NAN.to_le_bytes()));
    let header = refused_content("header", |bytes| bytes.truncate(20));

    for refused in [corners, triangles, step, low, header] {
        assert!(matches!(refused, GroundError::DamagedCell), "{refused:?}");
    }
}

#[test]
fn an_index_may_not_ask_for_an_endless_file() {
    let (_scratch, ground) = city_of("endless-file", &ground_tiles(2., 28., 2.));
    let mut source = ground.cells[&HOME].clone();
    source.bytes = u64::MAX;

    let refused = read_cell(&source, &register(), 0.).unwrap_err();

    assert!(matches!(refused, GroundError::DamagedIndex), "{refused:?}");
}

#[test]
#[ignore = "needs the baked cells of r14"]
fn every_baked_cell_is_read_and_the_square_has_floor() {
    let folder = PathBuf::from(
        std::env::var_os("AETHERFALL_WALK_CELLS").expect("AETHERFALL_WALK_CELLS names the cells"),
    );
    AsyncComputeTaskPool::get_or_init(TaskPool::default);
    let register = city::installed_register_digest();
    let mut ground = block_on(Ground::open(folder, register.to_owned(), 0.)).unwrap();
    assert!(!ground.cells.is_empty());
    for source in ground.cells.values() {
        if let Err(error) = read_cell(source, register, 0.) {
            panic!("{}: {error}", source.path.display());
        }
    }
    // The start of `tools/check_walk_tiles.py`.
    let square = Vec3::new(3., 36., 100.);

    settle(&mut ground, square);

    assert!(ground.floor(square, 2., 2.).is_some());
}
