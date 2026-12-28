use std::{
    f32::consts::{FRAC_1_SQRT_2, FRAC_PI_4},
    fs,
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

/// The open country with an upright wall across the way east, at `x`.
fn with_wall_at(x: f32) -> Vec<Face> {
    let mut faces = open_country();
    let up = Vec3::Y * 6.;
    for piece in 0..30_u8 {
        let north = -10. + 2. * f32::from(piece);
        let (a, b) = (at(x, north), at(x, north + 2.));
        faces.extend(quad(a, b, b + up, a + up));
    }
    faces
}

fn cells_near(face: &Face) -> Vec<Cell> {
    let number = |units: f32| (units / CELL).floor() as i32;
    let low = face[0].min(face[1]).min(face[2]);
    let high = face[0].max(face[1]).max(face[2]);
    (number(low.x - BORDER)..=number(high.x + BORDER))
        .flat_map(|east| {
            (number(low.z - BORDER)..=number(high.z + BORDER))
                .map(move |south| Cell { east, south })
        })
        .collect()
}

/// A cell's file as `tools/bake_walk_tiles.py` writes it, but with no corner shared.
fn packed(faces: &[Face], cell: Cell) -> Vec<u8> {
    let corners: Vec<Vec3> = faces.iter().flatten().copied().collect();
    let low = corners.iter().copied().fold(Vec3::INFINITY, Vec3::min);
    let high = corners.iter().copied().fold(Vec3::NEG_INFINITY, Vec3::max);
    let step = (high - low).max(Vec3::splat(1e-3)) / f32::from(u16::MAX);
    let mut bytes = FORMAT.as_bytes().to_vec();
    bytes.extend([0x1a; 32]);
    bytes.extend(cell.east.to_le_bytes());
    bytes.extend(cell.south.to_le_bytes());
    bytes.extend((corners.len() as u32).to_le_bytes());
    bytes.extend((faces.len() as u32).to_le_bytes());
    for vector in [low, step] {
        bytes.extend(vector.to_array().into_iter().flat_map(f32::to_le_bytes));
    }
    for corner in &corners {
        let grid = ((*corner - low) / step).round();
        bytes.extend(
            grid.to_array()
                .into_iter()
                .flat_map(|steps| (steps as u16).to_le_bytes()),
        );
    }
    for number in 0..corners.len() as u32 {
        if corners.len() <= SHORT_CORNERS {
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
    let scratch = Scratch::new(&format!("ground-{test}"));
    let mut cells = BTreeMap::<Cell, Vec<Face>>::new();
    for face in faces {
        for cell in cells_near(face) {
            cells.entry(cell).or_default().push(*face);
        }
    }
    let entries: Vec<Value> = cells
        .iter()
        .map(|(&cell, faces)| {
            let bytes = packed(faces, cell);
            let file = format!("{}_{}.solid", cell.east, cell.south);
            fs::write(scratch.0.join(&file), &bytes).unwrap();
            json!({
                "file": file, "east": cell.east, "south": cell.south,
                "triangles": faces.len(), "bytes": bytes.len(), "sha256": sum(&bytes),
            })
        })
        .collect();
    let index = json!({
        "format": FORMAT, "register_sha256": register(), "flow_sha256": "",
        "cell_units": CELL, "border_units": BORDER, "rim_triangles": 0, "cells": entries,
    });
    fs::write(scratch.0.join(INDEX), index.to_string()).unwrap();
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
    Coming {
        cell,
        read: AsyncComputeTaskPool::get().spawn(std::future::pending()),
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
fn a_body_wider_than_the_border_and_numbers_that_are_none_stay() {
    let (_scratch, mut ground) = city_of("refused-step", &open_country());
    let feet = at(16., 16.);
    settle(&mut ground, feet);
    let wide = BodySize {
        radius_m: BORDER,
        ..BODY
    };

    for stepped in [
        ground.step(feet, Vec2::X, wide, LIMITS),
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
    assert_eq!(ground.ball_way(Vec3::NAN, to, 0.3), 0.0);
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
fn a_cell_with_more_than_65536_corners_is_read_with_long_numbers() {
    let faces = ground_tiles(2., 28., 0.2);
    assert!(faces.len() * 3 > SHORT_CORNERS);
    let (_scratch, mut ground) = city_of("long-numbers", &faces);

    settle(&mut ground, at(16., 16.));

    let end = walk(&ground, at(16., 16.), Vec2::X * RUN, 8);
    assert!((end.x - 21.4).abs() < 0.01 && end.y.abs() < MM, "{end}");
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

/// Why an index, changed by `change`, is refused.
fn refused_index(test: &str, change: impl FnOnce(&mut Value)) -> Option<GroundError> {
    let scratch = baked(test, &ground_tiles(2., 28., 2.));
    let path = scratch.0.join(INDEX);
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
fn a_folder_without_an_index_names_it() {
    let scratch = Scratch::new("ground-no-index");

    let refused = open(&scratch.0).err();

    let index = scratch.0.join(INDEX);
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
    let refused = refused_content("corner", |bytes| {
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
