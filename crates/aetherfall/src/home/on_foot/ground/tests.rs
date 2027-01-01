use std::{
    error::Error as _,
    f32::consts::{FRAC_1_SQRT_2, FRAC_PI_4},
    fs,
    sync::mpsc,
    time::{Duration, Instant},
};

use bevy::tasks::{TaskPool, block_on};
use gt_collision::Support;
use serde_json::{Value, json};

use super::super::stone::Stone;
use super::super::walker::{Posture, Steering, WalkRules, Walker};
use super::*;
use crate::tests::Scratch;

pub(in super::super) mod greenhouse;
mod riverside;
pub(in super::super) mod rooms;
pub(in super::super) mod water;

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

impl Ground {
    /// The standing walker used by the tile fixtures.
    pub(in super::super) fn hold_around(&mut self, feet: Vec3, heading: Vec2) {
        self.hold_for_walker(feet, heading, BODY.radius_m);
    }

    pub(in super::super) const fn is_reading(&self) -> bool {
        self.coming.is_some()
    }

    pub(in super::super) const fn cell_units(&self) -> f32 {
        self.cell_units
    }

    pub(in super::super) fn finish_reading(&mut self) {
        let start = Instant::now();
        while self.is_reading() {
            assert!(start.elapsed() < WAIT, "the read never ends");
            self.take_the_finished_read();
            std::thread::yield_now();
        }
    }
}

const HOME: Cell = Cell { east: 0, south: 0 };
const EAST: Cell = Cell { east: 1, south: 0 };
const HOME_TILE: Tile = Tile::Cell(HOME);
const EAST_TILE: Tile = Tile::Cell(EAST);

// The format, written out: a test that took it from the reader could not see it change.
const MAGIC: &[u8; 8] = b"AFCELL01";
/// The cell numbers in the header of a file that belongs to no cell.
const NO_PLACE: Cell = Cell {
    east: i32::MIN,
    south: i32::MIN,
};
const INDEX_NAME: &str = "cells.json";
const MOST_CORNERS_NAMED_SHORT: usize = 65_536;

/// The step of the grid that the corners of every cell stand on.
const GRID: f32 = 0.007_812_5;
const HIGH_ROOT: f32 = 1600.;
/// A root that is not on the grid: f32 rounds a sum with it by what it is added to.
const ROOT_OFF_THE_GRID: f32 = 0.3;
/// Over a slope of about 1 in 4, off the grid.
const RISE_IN_TWO: f32 = 0.49;
/// A step edge that the body may climb, off the grid.
const KERB: f32 = 0.6;
const THIRD: f32 = 1. / 3.;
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

pub(in super::super) fn register() -> String {
    "1a".repeat(32)
}

fn flow() -> String {
    "2b".repeat(32)
}

pub(in super::super) fn pins() -> CityPins {
    CityPins {
        register: register(),
        flow: flow(),
        greenhouse: Some(greenhouse::list()),
    }
}

fn at(x: f32, z: f32) -> Vec3 {
    Vec3::new(x, 0., z)
}

fn quad(a: Vec3, b: Vec3, c: Vec3, d: Vec3) -> [Face; 2] {
    [[a, b, c], [a, c, d]]
}

/// Level ground at height 0 from `low` to `high`, east and south, in tiles of side `tile`.
pub(in super::super) fn ground_tiles(low: f32, high: f32, tile: f32) -> Vec<Face> {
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
pub(in super::super) fn wall(start: Vec3, piece: Vec3, height: f32) -> Vec<Face> {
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

/// Where a corner stands once it is written: at the nearest place of the grid.
fn on_the_grid(corner: Vec3) -> Vec3 {
    (corner / GRID).round() * GRID
}

/// A cell's file as `tools/bake_walk_tiles.py` writes it, its `low` the grid's place below the
/// corners.
fn packed_mesh(corners: &[Vec3], triangles: &[[u32; 3]], cell: Cell) -> Vec<u8> {
    let lowest = corners.iter().copied().fold(Vec3::INFINITY, Vec3::min);
    let low = (lowest / GRID).floor() * GRID;
    let mut bytes = MAGIC.to_vec();
    bytes.extend([0x1a; 32]);
    bytes.extend(cell.east.to_le_bytes());
    bytes.extend(cell.south.to_le_bytes());
    bytes.extend((corners.len() as u32).to_le_bytes());
    bytes.extend((triangles.len() as u32).to_le_bytes());
    for vector in [low, Vec3::splat(GRID)] {
        bytes.extend(vector.to_array().into_iter().flat_map(f32::to_le_bytes));
    }
    for &corner in corners {
        let number = (on_the_grid(corner) - low) / GRID;
        assert!(
            number.min_element() >= 0. && number.max_element() <= f32::from(u16::MAX),
            "{corner} lies past the numbers of its cell"
        );
        let number = number.to_array().map(|steps| steps as u16);
        bytes.extend(number.into_iter().flat_map(u16::to_le_bytes));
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

/// As `packed_mesh`, for a file that belongs to no cell, each face with corners of its own.
fn packed_apart(faces: &[Face]) -> Vec<u8> {
    let triangles: Vec<[u32; 3]> = (0..faces.len() as u32)
        .map(|face| [3 * face, 3 * face + 1, 3 * face + 2])
        .collect();
    packed_mesh(faces.as_flattened(), &triangles, NO_PLACE)
}

fn change_index(scratch: &Scratch, change: impl FnOnce(&mut Value)) {
    let path = scratch.0.join(INDEX_NAME);
    let mut index: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    change(&mut index);
    fs::write(&path, index.to_string()).unwrap();
}

fn sum(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Writes the cells of a city of `faces` and their index into a scratch folder.
pub(in super::super) fn baked(test: &str, faces: &[Face]) -> Scratch {
    baked_with(test, faces, USUAL)
}

fn baked_with(test: &str, faces: &[Face], sizes: Sizes) -> Scratch {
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
            let bytes = packed_mesh(corners, &triangles, cell);
            let file = format!("{}_{}.solid", cell.east, cell.south);
            fs::write(scratch.0.join(&file), &bytes).unwrap();
            json!({
                "file": file, "east": cell.east, "south": cell.south,
                "triangles": faces.len(), "bytes": bytes.len(), "sha256": sum(&bytes),
            })
        })
        .collect();
    let index = json!({
        "format": "AFCELL01", "register_sha256": register(), "flow_sha256": flow(),
        "cell_units": sizes.cell, "border_units": sizes.border, "steps_per_unit": 128,
        "rim_triangles": 0, "cells": entries,
    });
    fs::write(scratch.0.join(INDEX_NAME), index.to_string()).unwrap();
    scratch
}

fn open_at(folder: &Path, root: f32) -> Result<Ground, GroundError> {
    AsyncComputeTaskPool::get_or_init(TaskPool::default);
    block_on(Ground::open(folder.into(), pins(), root))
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
) -> Vec<Tile> {
    let began = Instant::now();
    let mut reads = Vec::new();
    loop {
        ground.hold_around(feet, heading);
        if let Some(coming) = &ground.coming
            && reads.last() != Some(&coming.tile)
        {
            reads.push(coming.tile);
        }
        if done(ground) {
            return reads;
        }
        assert!(began.elapsed() < WAIT, "still waiting after {reads:?}");
        std::thread::yield_now();
    }
}

/// Holds at `feet` until nothing is left to read there.
fn settle(ground: &mut Ground, feet: Vec3) -> Vec<Tile> {
    hold_until(ground, feet, Vec2::ZERO, |ground| ground.coming.is_none())
}

/// A rail on the join, at city scale and away from the origin. Its rear landing
/// lies beyond the two-unit overlap of the cell where the jump begins.
#[test]
fn climbing_a_rail_across_cells_needs_both_tiles_a_clear_exit_and_dry_ground() {
    use super::super::{
        tests::climb::obstacle,
        walker::{ANY_VELOCITY, Posture, Steering, Walker},
    };
    let start = Vec3::new(CELL - 0.79 * 3., HIGH_ROOT, 16.);
    let offset = start.with_y(0.);
    let rules = WalkRules::trial();
    // The clip takes the rail, and the hands alone the thicker wall. Its top
    // is still too narrow to stand on.
    let (rail, thick) = ((0.07, false), (0.22, true));
    for (name, (depth, by_the_hands), blocked, wet, missing) in [
        ("clear", rail, false, false, false),
        ("wall", rail, true, false, false),
        ("pond", rail, false, true, false),
        ("lost", rail, false, false, true),
        ("thick-clear", thick, false, false, false),
        ("thick-wall", thick, true, false, false),
        ("thick-pond", thick, false, true, false),
        ("thick-lost", thick, false, false, true),
    ] {
        let mut faces: Vec<_> = obstacle(1., depth, 0.)
            .into_iter()
            .map(|face| face.map(|p| offset + Vec3::new(-p.z, p.y, p.x) * 3.))
            .collect();
        if blocked {
            // Only the next tile sees this wall.
            faces.extend(wall(at(CELL + 2.5, 0.), Vec3::Z, 9.));
        }
        let scratch = baked(&format!("climb-seam-{name}"), &faces);
        let ponds = if wet {
            vec![water::Pond {
                low: Vec2::new(33., 14.),
                high: Vec2::new(37., 18.),
                surface: 0.45,
                bed: 0.,
            }]
        } else {
            vec![]
        };
        fs::write(scratch.0.join(water::FILE_NAME), water::water_file(&ponds)).unwrap();
        let mut ground = open_at(&scratch.0, HIGH_ROOT).unwrap();
        settle(&mut ground, start);
        if missing {
            assert!(ground.held.remove(&EAST_TILE).is_some());
        }
        let on = Stone::City(ground);
        let mut walker = Walker {
            feet: start,
            has_climb: true,
            facing: -std::f32::consts::FRAC_PI_2,
            ..default()
        };
        walker.balance.ready = by_the_hands;
        walker.follow_keys(
            Steering {
                jumps: true,
                ..default()
            },
            0.,
            &on,
            &rules,
        );
        if blocked || wet || missing {
            assert!(
                matches!(walker.posture, Posture::InTheAir(_)),
                "{name}: {walker:?}"
            );
            for _ in 0..120 {
                walker.follow_keys(default(), 0., &on, &rules);
                let way = walker.pace(default(), 0., ANY_VELOCITY, &rules, 1. / 60.);
                walker.step(&on, way, &rules, 1. / 60.);
                assert!(
                    !matches!(walker.posture, Posture::Climbing(_)),
                    "{name}: {walker:?}"
                );
            }
            continue;
        }
        assert!(
            matches!(walker.posture, Posture::Climbing(_)),
            "{name}: {walker:?}"
        );
        for _ in 0..150 {
            walker.follow_keys(default(), 0., &on, &rules);
            let way = walker.pace(default(), 0., ANY_VELOCITY, &rules, 1. / 60.);
            walker.step(&on, way, &rules, 1. / 60.);
        }
        assert_eq!(walker.posture, Posture::Standing);
        assert!(walker.feet.x > CELL + BORDER, "{walker:?}");
        assert!((walker.feet.y - start.y).abs() < MM);
    }
}

fn never_arriving(tile: Tile) -> Coming {
    never_arriving_with(tile, ())
}

/// A read that never ends and keeps `kept` for as long as it is not let go.
fn never_arriving_with(tile: Tile, kept: impl Send + 'static) -> Coming {
    Coming {
        tile,
        houses: Vec::new(),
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

/// A small city whose root stands at `root`, and the same stone as one single mesh.
fn city_and_mesh(test: &str, faces: &[Face], root: f32) -> (Scratch, Ground, SolidMesh) {
    let scratch = baked(test, faces);
    let ground = open_at(&scratch.0, root).unwrap();
    let stone: Vec<Face> = faces
        .iter()
        .map(|face| face.map(|corner| on_the_grid(corner) + Vec3::Y * root))
        .collect();
    (scratch, ground, SolidMesh::new(&stone).unwrap())
}

/// Walks the cells and the one mesh side by side, picture by picture: the cells never catch the
/// body, keep it where the mesh does and leave it clear.
fn walk_alike(ground: &Ground, whole: &SolidMesh, start: Vec3, legs: &[(Vec2, u8)]) -> Vec3 {
    let (mut here, mut there) = (start, start);
    for &(way, pictures) in legs {
        for picture in 0..pictures {
            let cells = ground.step(here, way, BODY, LIMITS);
            let mesh = whole.step(there, way, BODY, LIMITS);
            (here, there) = (cells.feet, mesh.feet);
            assert!(
                (mesh.blocked || !cells.blocked) && here.distance(there) < MM,
                "{way} picture {picture}: {cells:?} on the cells, {mesh:?} on one mesh"
            );
            assert!(
                ground.is_clear(here, BODY),
                "{way} picture {picture}: in the wall or floor at {here}"
            );
        }
    }
    here
}

/// The gravity of the walk's jump, in city units.
const GRAVITY: f32 = 42.;

/// Flies over the cells and over the one mesh side by side until the one mesh has the body down.
fn fly_alike(ground: &Ground, whole: &SolidMesh, start: Vec3, velocity: Vec3, rate: u8) -> Flown {
    let picture_s = 1. / f32::from(rate);
    let (mut here, mut there) = ((start, velocity), (start, velocity));
    for picture in 0..rate * 2 {
        let fly = |(feet, velocity)| (feet, velocity, GRAVITY, picture_s, BODY, LIMITS);
        let (feet, velocity, gravity, seconds, body, limits) = fly(here);
        let cells = ground
            .step_in_air(feet, velocity, gravity, seconds, body, limits)
            .unwrap();
        let (feet, velocity, gravity, seconds, body, limits) = fly(there);
        let mesh = whole
            .step_in_air(feet, velocity, gravity, seconds, body, limits)
            .unwrap();
        assert!(
            cells.feet.distance(mesh.feet) < 2. * MM
                && cells.velocity.distance(mesh.velocity) < 0.05
                && (cells.seconds_left - mesh.seconds_left).abs() < 0.001
                && cells.met_wall == mesh.met_wall
                && matches!(cells.support, Support::Floor { .. })
                    == matches!(mesh.support, Support::Floor { .. }),
            "{rate} a second, picture {picture}: {cells:?} on the cells, {mesh:?} on one mesh"
        );
        if matches!(cells.support, Support::Floor { .. }) {
            return cells;
        }
        (here, there) = ((cells.feet, cells.velocity), (mesh.feet, mesh.velocity));
    }
    panic!("{rate} a second: still in the air at {}", here.0);
}

/// The speed of a running jump, in city units.
const LEAP: Vec3 = Vec3::new(13.5, 13., 0.);

#[test]
fn a_running_jump_over_a_border_is_a_jump_on_one_mesh_at_every_picture_rate() {
    for (name, faces) in [
        ("leap", open_country()),
        ("leap-up", kerb_on_the_border()),
        ("leap-wall", with_wall_at(34.5)),
    ] {
        let (_scratch, mut ground, whole) = city_and_mesh(name, &faces, 0.);
        settle(&mut ground, at(29., 16.));
        for rate in [4, 20, 60, 100] {
            let landed = fly_alike(&ground, &whole, at(29., 16.), LEAP, rate);
            assert!(landed.feet.x > CELL, "{name} {rate}: {landed:?}");
        }
    }
}

/// The south railing on the west landing of the Weigh House stair.
/// The compass plaza is 5.21 m below the rail at the owner's recorded jump.
#[test]
#[ignore = "reads the installed city walking cells and water"]
fn falls_from_the_weigh_house_rail_reach_the_compass_plaza() {
    use super::super::walker::{ANY_VELOCITY, yaw_of};
    let folder = std::env::var_os("AETHERFALL_WALK_CELLS")
        .map(PathBuf::from)
        .or_else(|| city::walk_folder().map(|dir| dir.join("cells")))
        .expect("installed walking cells");
    AsyncComputeTaskPool::get_or_init(TaskPool::default);
    let mut ground = block_on(Ground::open(folder, CityPins::installed(), HIGH_ROOT)).unwrap();
    assert!(ground.water.is_some());
    let start = Vec3::new(-6.5, HIGH_ROOT + 51.640_625, 38.);
    settle(&mut ground, start);
    let stone = Stone::City(ground);
    let rules = WalkRules::trial();
    let south = yaw_of(Vec2::Y);
    for rate in [20_u16, 60, 144] {
        let dt = 1. / f32::from(rate);
        for runs in [false, true] {
            let speed = if runs { rules.run_m_s } else { rules.walk_m_s };
            for jumps in [true, false] {
                let mut walker = Walker {
                    feet: start,
                    velocity_m_s: Vec2::Y * speed,
                    facing: south,
                    ..default()
                };
                let mut airborne = false;
                for frame in 0..3 * rate {
                    let keys = Steering {
                        forward: 1.,
                        jumps: jumps && frame == 0,
                        runs,
                        ..default()
                    };
                    let before = walker.feet;
                    walker.follow_keys(keys, south, &stone, &rules);
                    let way = walker.pace(keys, south, ANY_VELOCITY, &rules, dt);
                    walker.step(&stone, way, &rules, dt);
                    assert!(walker.feet.z >= before.z - MM, "returned to the railing");
                    if matches!(walker.posture, Posture::InTheAir(_)) {
                        airborne = true;
                    } else if airborne {
                        break;
                    }
                }
                println!(
                    "Plaza {rate} Hz, jump={jumps}, run={runs}, feet {:?}",
                    walker.feet - Vec3::Y * HIGH_ROOT
                );
                assert!(matches!(walker.posture, Posture::Rolling(_)), "{walker:?}");
                assert!((walker.feet.y - HIGH_ROOT - 36.).abs() < 0.02);
                if jumps {
                    let expected = if runs { 57.7 } else { 44.1 };
                    assert!((walker.feet.z - expected).abs() < 0.8);
                }
            }
        }
    }
}

#[test]
fn falls_continue_past_the_last_mapped_tile_into_empty_space() {
    let (_scratch, mut ground) = city_of("end-of-city", &ground_tiles(3., 29., 2.));
    let start = at(27., 16.);
    settle(&mut ground, start);
    assert_eq!(ground.state_at(start), GroundState::Held);
    assert_eq!(ground.state_at(at(33., 16.)), GroundState::NotInCity);
    let mut feet = start;
    let mut speed = LEAP;
    for _ in 0..60 {
        let flight = ground
            .step_in_air(feet, speed, GRAVITY, 0.05, BODY, LIMITS)
            .unwrap();
        assert_eq!(flight.support, Support::Air);
        assert!(!flight.met_wall && !flight.met_roof);
        assert!(flight.feet.x > feet.x && flight.feet.is_finite());
        feet = flight.feet;
        speed = flight.velocity;
    }
    assert!(feet.x > CELL && feet.y < -50.);
}

#[test]
fn a_jump_stops_before_a_cell_that_is_not_there_and_comes_down() {
    let (_scratch, mut ground) = city_of("late-leap", &open_country());
    settle(&mut ground, at(28., 16.));
    ground.held.remove(&EAST_TILE);
    let (mut feet, mut velocity, mut met_wall) = (at(28., 16.), LEAP, false);
    for _ in 0..40 {
        // As the keys have it, the level speed is there again in each picture.
        velocity = Vec3::new(LEAP.x, velocity.y, 0.);
        let flown = ground
            .step_in_air(feet, velocity, GRAVITY, 0.05, BODY, LIMITS)
            .unwrap();
        (feet, velocity) = (flown.feet, flown.velocity);
        met_wall |= flown.met_wall;
        assert!(feet.x < CELL, "{feet}");
        if matches!(flown.support, Support::Floor { .. }) {
            assert!(
                met_wall && feet.x > CELL - 1. && feet.y.abs() < MM,
                "{feet}"
            );
            return;
        }
    }
    panic!("still in the air at {feet}");
}

#[test]
fn nobody_flies_over_ground_that_is_not_held_or_wider_than_the_border() {
    let (_scratch, mut ground) = city_of("no-leap", &open_country());
    settle(&mut ground, at(28., 16.));
    let fly =
        |ground: &Ground, body| ground.step_in_air(at(28., 16.), LEAP, GRAVITY, 0.05, body, LIMITS);
    let wide = BodySize {
        radius_m: BORDER,
        ..BODY
    };
    assert!(fly(&ground, BODY).is_some());
    assert_eq!(fly(&ground, wide), None);
    ground.held.remove(&HOME_TILE);
    assert_eq!(fly(&ground, BODY), None);
}

/// Stone far under the walk, in one cell only: that cell's numbers start much lower.
fn deep_under(x: f32, z: f32) -> Face {
    let corner = Vec3::new(x, -300.3, z);
    [corner, corner + Vec3::Z, corner + Vec3::X]
}

#[test]
fn a_shared_corner_decodes_to_the_same_bits_in_cells_with_different_low() {
    let shared = Vec3::new(CELL + THIRD, THIRD, 16. + THIRD);
    let decoded_beside = |cell: Cell, own: Vec3| {
        let corners = [shared, own, shared + Vec3::X];
        let bytes = packed_mesh(&corners, &[[0, 1, 2]], cell);
        let faces = decode(&bytes, &register(), cell, ROOT_OFF_THE_GRID).unwrap();
        faces[0][0].to_array().map(f32::to_bits)
    };

    let from_far_below = decoded_beside(HOME, Vec3::new(-100.7, -400.7, -50.7));
    let from_close_by = decoded_beside(EAST, shared);

    assert_eq!(from_far_below, from_close_by);
}

#[test]
fn a_run_on_a_slope_round_a_border_high_up_is_a_run_on_one_mesh() {
    let mut faces = slope();
    faces.push(deep_under(16., 16.));
    let (_scratch, mut ground, whole) = city_and_mesh("slope", &faces, HIGH_ROOT);
    let start = on_the_grid(Vec3::new(28., -2. * RISE_IN_TWO, 24.)) + Vec3::Y * HIGH_ROOT;
    settle(&mut ground, start);

    let end = walk_alike(&ground, &whole, start, &AROUND_THE_BORDER);

    assert!(end.z > 36. && (end.x - 31.4).abs() < 0.1, "{end}");
}

#[test]
fn a_run_on_a_kerb_round_a_border_high_up_is_a_run_on_one_mesh() {
    let mut faces = kerb_on_the_border();
    faces.push(deep_under(16., 16.));
    let (_scratch, mut ground, whole) = city_and_mesh("kerb", &faces, HIGH_ROOT);
    let start = Vec3::new(28., HIGH_ROOT, 24.);
    settle(&mut ground, start);

    let over = walk_alike(&ground, &whole, start, &AROUND_THE_BORDER[..1]);
    let end = walk_alike(&ground, &whole, over, &AROUND_THE_BORDER[1..]);

    assert!(over.y > HIGH_ROOT + KERB - MM, "{over}");
    assert!(end.z > 36. && (end.x - 31.4).abs() < 0.1, "{end}");
}

#[test]
fn a_body_sliding_along_a_wall_stays_clear_past_the_border() {
    let wall_south = 20. + THIRD;
    let mut faces = open_country();
    faces.extend(wall(at(-10., wall_south), Vec3::X * 2., 6.));
    faces.push(deep_under(16., 16.));
    let (_scratch, mut ground, whole) = city_and_mesh("oblique", &faces, HIGH_ROOT);
    let start = Vec3::new(28., HIGH_ROOT, 17.5);
    settle(&mut ground, start);

    let end = walk_alike(&ground, &whole, start, &[(Vec2::new(0.5, 0.45), 16)]);

    let beside_the_wall = wall_south - BODY.radius_m;
    assert!(
        end.x > 35.5 && (end.z - beside_the_wall).abs() < 0.01,
        "{end}"
    );
}

#[test]
fn a_body_is_clear_where_a_step_onto_the_next_cell_leaves_it() {
    let mut faces: Vec<Face> = open_country()
        .into_iter()
        .map(|face| face.map(|corner| corner + Vec3::Y * THIRD))
        .collect();
    faces.push(deep_under(48., 16.));
    let (_scratch, mut ground, whole) = city_and_mesh("next-floor", &faces, HIGH_ROOT);
    let start = on_the_grid(Vec3::new(31., THIRD, 16.)) + Vec3::Y * HIGH_ROOT;
    settle(&mut ground, start);

    let feet = walk_alike(&ground, &whole, start, &[(Vec2::X * RUN, 2)]);

    assert!(feet.x > CELL, "{feet}");
}

#[test]
fn a_run_over_a_border_and_back_is_a_run_on_one_mesh() {
    let (_scratch, mut ground, whole) = city_and_mesh("over", &open_country(), 0.);
    settle(&mut ground, at(28., 16.));

    let over = walk_alike(&ground, &whole, at(28., 16.), &[(Vec2::X * RUN, 12)]);
    let back = walk_alike(&ground, &whole, over, &[(Vec2::NEG_X * RUN, 12)]);

    assert!(over.x > 36. && back.x < 28.1, "{over} {back}");
}

#[test]
fn a_run_along_a_border_is_a_run_on_one_mesh() {
    let (_scratch, mut ground, whole) = city_and_mesh("along", &open_country(), 0.);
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
    let (_scratch, mut ground, whole) = city_and_mesh("behind", &with_wall_at(32.5), 0.);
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
    ground.held.remove(&EAST_TILE);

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
    ground.held.remove(&EAST_TILE);
    ground.coming = Some(never_arriving(EAST_TILE));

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
    assert_eq!(ground.state_at(feet + Vec3::X * RUN), GroundState::Coming);

    ground.coming = None;
    settle(&mut ground, feet);
    let on = walk(&ground, feet, Vec2::X * RUN, 6);
    assert!(on.x > 34. && on.y.abs() < MM, "{on}");
}

#[test]
fn a_roll_at_eight_metres_a_second_stops_before_a_cell_that_is_not_there() {
    // 8 real metres a second at 20 pictures a second.
    let roll = Vec2::X * 1.2;
    let (_scratch, mut ground) = city_of("late-roll", &open_country());
    settle(&mut ground, at(28., 16.));
    ground.held.remove(&EAST_TILE);

    let mut feet = at(28., 16.);
    for _ in 0..6 {
        let stepped = ground.step(feet, roll, BODY, LIMITS);
        assert_eq!(stepped.blocked, feet.x + roll.x >= CELL, "{feet}");
        feet = stepped.feet;
        assert!(feet.x < CELL && feet.y.abs() < MM, "{feet}");
    }
    assert!(feet.x > CELL - roll.x, "{feet}");
}

/// The wall is entirely in the west cell. The capsule touches it
/// before its centre leaves the east cell, which has no faces of its own.
#[test]
fn a_cell_with_only_border_triangles_is_still_solid() {
    let wall_x = CELL - 0.125;
    let faces = wall(at(wall_x, 0.), Vec3::Z, 8.);
    let (_scratch, mut ground) = city_of("border-only", &faces);
    let start = Vec3::new(CELL + 1.25, 1., 16.);
    assert_eq!(ground.state_at(start), GroundState::Coming);
    settle(&mut ground, start);
    assert_eq!(ground.state_at(start), GroundState::Held);
    let hit = ground
        .step_in_air(start, Vec3::NEG_X * 9., 0., 0.1, BODY, LIMITS)
        .unwrap();
    assert!(
        hit.met_wall && (hit.feet.x - wall_x - BODY.radius_m).abs() < MM,
        "{hit:?}"
    );
}

/// Both ends are held. The way crosses the east cell for two thirds of its length.
#[test]
fn a_diagonal_step_cannot_skip_a_cell_still_loading_at_a_corner() {
    let (_scratch, mut ground) = city_of("late-corner", &open_country());
    let start = at(CELL - 0.1, CELL - 0.5);
    let along = Vec2::splat(0.6);
    settle(&mut ground, start);
    let east = ground.held.remove(&EAST_TILE).unwrap();
    assert_eq!(
        ground.state_at(start + Vec3::new(along.x, 0., along.y)),
        GroundState::Held
    );
    let step = ground.step(start, along, BODY, LIMITS);
    assert!(step.blocked && step.feet.x < CELL, "{step:?}");

    ground.held.insert(EAST_TILE, east);
    let free = ground.step(start, along, BODY, LIMITS);
    assert!(
        !free.blocked && free.feet.x > CELL && free.feet.z > CELL,
        "{free:?}"
    );
}

#[test]
fn a_diagonal_jump_keeps_falling_before_a_failed_corner_cell() {
    let (_scratch, mut ground) = city_of("failed-corner", &open_country());
    let start = Vec3::new(CELL - 0.1, 2., CELL - 0.5);
    settle(&mut ground, start);
    ground.held.remove(&EAST_TILE).unwrap();
    ground.failed.insert(EAST_TILE);
    let flown = ground
        .step_in_air(start, Vec3::new(12., -1., 12.), 0., 0.05, BODY, LIMITS)
        .unwrap();
    assert!(
        flown.met_wall && flown.feet.x < CELL && flown.feet.y < start.y,
        "{flown:?}"
    );
    assert_eq!(flown.support, Support::Air);
}

#[test]
fn a_roll_over_the_corner_of_four_cells_is_a_roll_on_one_mesh() {
    let (_scratch, mut ground, whole) = city_and_mesh("corner", &open_country(), 0.);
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
        ground.step(feet, Vec2::X, wide(BORDER - 0.15), LIMITS),
        // In `f32` a hair is left of the border here: millions of pieces.
        ground.step(feet, Vec2::X, wide(BORDER - 0.1), LIMITS),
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
    let free = feet + Vec3::Y * 20.;
    assert!(ground.is_clear(free, wide(BORDER)) && !ground.is_clear(free, wide(BORDER + 1.)));
}

#[test]
fn only_held_ground_is_floor_and_room() {
    let scratch = baked("questions", &open_country());
    let mut ground = open_at(&scratch.0, 100.).unwrap();
    let feet = Vec3::new(16., 100., 16.);
    assert_eq!(ground.state_at(feet), GroundState::Coming);
    assert!(!ground.is_clear(feet, BODY));
    assert_eq!(ground.floor(feet, 1., 1.), None);
    assert_eq!(ground.ball_way(Vec3::NAN, feet, 0.3), 0.0);

    settle(&mut ground, feet);

    let (height, _) = ground.floor(feet, 1., 1.).unwrap();
    assert!((height - 100.).abs() < MM, "{height}");
    assert!(ground.is_clear(feet, BODY));
    assert_eq!(ground.state_at(feet), GroundState::Held);
    assert_eq!(ground.state_at(at(400., 16.)), GroundState::NotInCity);
    assert_eq!(ground.state_at(at(f32::NAN, 16.)), GroundState::NotInCity);
}

#[test]
fn one_read_at_a_time_the_cell_under_the_feet_first_then_the_one_ahead() {
    let (_scratch, mut ground) = city_of("order", &open_country());
    // The western neighbour is the nearer one, the walker goes east.
    let feet = at(33., 16.);

    let coming = |ground: &Ground| ground.coming.as_ref().map(|coming| coming.tile);

    ground.hold_around(feet, Vec2::X);
    assert!(ground.held.is_empty(), "the picture waited for a read");
    assert_eq!(coming(&ground), Some(EAST_TILE));
    hold_until(&mut ground, feet, Vec2::X, |ground| !ground.held.is_empty());
    assert_eq!(
        coming(&ground),
        Some(Tile::Cell(Cell { east: 2, south: 0 }))
    );

    // Outside the cells wanted here, so that only a second read could take its place.
    let outside = Tile::Cell(Cell {
        east: -1,
        south: -1,
    });
    ground.coming = Some(never_arriving(outside));
    ground.hold_around(feet, Vec2::X);
    assert_eq!(coming(&ground), Some(outside));
}

#[test]
fn a_line_of_sight_is_read_from_its_end_then_what_is_round_it() {
    let (_scratch, mut ground) = city_of("sight", &open_country());
    let sight = [70., 68., 40., 10., -10.].map(|x| at(x, 16.));
    let mut reads = Vec::new();
    assert!(!ground.is_held_at(&sight));
    let began = Instant::now();
    loop {
        ground.hold_in_sight(&sight);
        let Some(tile) = ground.coming.as_ref().map(|coming| coming.tile) else {
            break;
        };
        if reads.last() != Some(&tile) {
            reads.push(tile);
        }
        assert!(began.elapsed() < WAIT, "still reading");
        std::thread::yield_now();
    }

    let row = |east| Tile::Cell(Cell { east, south: 0 });
    assert_eq!(reads[..4], [row(2), row(1), row(0), row(-1)], "{reads:?}");
    let beside: BTreeSet<Tile> = reads[4..].iter().copied().collect();
    let round_the_end =
        [(1, -1), (1, 1), (2, -1), (2, 1)].map(|(east, south)| Tile::Cell(Cell { east, south }));
    assert_eq!(beside, BTreeSet::from(round_the_end), "{reads:?}");
    assert_eq!(reads.len(), 8, "{reads:?}");
    assert!(ground.is_held_at(&sight));
    // Past the city stands nothing that could be in the way.
    assert!(ground.is_held_at(&[at(10., 16.), at(900., 16.)]));
    ground.held.remove(&EAST_TILE);
    assert!(!ground.is_held_at(&sight));
}

#[test]
fn a_walk_to_and_fro_over_a_border_reads_no_cell_twice() {
    let (_scratch, mut ground) = city_of("to-and-fro", &open_country());
    let mut reads = Vec::new();

    for x in [30., 34., 30., 34., 30.] {
        reads.extend(settle(&mut ground, at(x, 16.)));
    }

    let different: BTreeSet<Tile> = reads.iter().copied().collect();
    assert_eq!((reads.len(), different.len()), (12, 12), "{reads:?}");

    settle(&mut ground, at(80., 16.));
    let columns: BTreeSet<i32> = ground
        .held
        .keys()
        .filter_map(|tile| match tile {
            Tile::Cell(cell) => Some(cell.east),
            Tile::Rooms => None,
        })
        .collect();
    assert_eq!(columns, BTreeSet::from([0, 1, 2]));

    let (held, before) = (ground.held.len(), FREED_OFF_THE_PICTURE.get());
    settle(&mut ground, at(400., 16.));
    assert!(ground.held.is_empty());
    assert_eq!(FREED_OFF_THE_PICTURE.get() - before, held);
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
    assert_eq!(ground.held[&HOME_TILE].mesh.ball_way(from, to, 0.3), 1.0);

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
        let bytes = packed_mesh(&corners, &[[0, 1, count as u32 - 1]], HOME);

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
    let scratch = baked_with("other-sizes", &open_country(), sizes);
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

    assert_eq!(reads.iter().filter(|&&tile| tile == EAST_TILE).count(), 1);
    assert_eq!(ground.held.len(), 8);
    assert_eq!(ground.state_at(at(34., 16.)), GroundState::Failed);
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

    assert!(
        reads.contains(&HOME_TILE) && !reads.contains(&EAST_TILE),
        "{reads:?}"
    );
    assert_eq!(ground.state_at(at(34., 16.)), GroundState::Failed);
    let mut anew = open(&scratch.0).unwrap();
    settle(&mut anew, at(28., 16.));
    assert_eq!(anew.state_at(at(34., 16.)), GroundState::Held);
}

#[test]
fn leaving_the_walk_frees_its_cells_off_the_picture() {
    let (_scratch, mut ground) = city_of("leaving", &open_country());
    settle(&mut ground, at(28., 16.));
    assert_eq!(ground.held.len(), 9);
    ground.coming = Some(never_arriving(EAST_TILE));
    let before = FREED_OFF_THE_PICTURE.get();

    drop(ground);

    assert_eq!(FREED_OFF_THE_PICTURE.get() - before, 10);
}

#[test]
fn leaving_the_walk_lets_go_of_a_read_under_way() {
    let (_scratch, mut ground) = city_of("leaving-under-way", &open_country());
    let (kept, let_go) = mpsc::channel::<()>();
    ground.coming = Some(never_arriving_with(EAST_TILE, kept));

    drop(ground);

    assert_eq!(
        let_go.recv_timeout(WAIT),
        Err(mpsc::RecvTimeoutError::Disconnected)
    );
}

#[test]
fn a_working_lift_requires_an_explicit_flag_in_the_citys_own_walk_index() {
    let scratch = baked("moving-lift", &ground_tiles(2., 28., 2.));
    assert!(!open(&scratch.0).unwrap().moving_lift);
    change_index(&scratch, |index| index["moving_lift"] = json!(true));
    assert!(open(&scratch.0).unwrap().moving_lift);
    change_index(&scratch, |index| index["moving_lift"] = json!("true"));
    assert!(matches!(open(&scratch.0), Err(GroundError::DamagedIndex)));
    change_index(&scratch, |index| {
        index["moving_lift"] = json!(true);
        index["register_sha256"] = json!("2b".repeat(32));
    });
    assert!(matches!(open(&scratch.0), Err(GroundError::WrongCity)));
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
fn a_city_whose_index_names_no_common_grid_is_refused() {
    let other = refused_index("other-grid", |index| index["steps_per_unit"] = json!(64));
    let none = refused_index("no-grid", |index| {
        index.as_object_mut().unwrap().remove("steps_per_unit");
    });

    for refused in [other, none] {
        assert!(
            matches!(refused, Some(GroundError::OffTheGrid)),
            "{refused:?}"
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

    let grid_in_words = refused_index("grid-in-words", |index| {
        index["steps_per_unit"] = json!("fine");
    });

    for refused in [twice, no_border, no_size, endless, grid_in_words] {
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
    let source = &ground.sources[&HOME_TILE];
    let mut bytes = fs::read(&source.path).unwrap();
    change(&mut bytes);
    fs::write(&source.path, bytes).unwrap();
    read_tile(source, &register(), 0., None).unwrap_err()
}

/// The same for a file whose size and sum the index was told.
fn refused_content(test: &str, change: impl FnOnce(&mut Vec<u8>)) -> GroundError {
    let (_scratch, ground) = city_of(test, &ground_tiles(2., 28., 2.));
    let mut source = ground.sources[&HOME_TILE].clone();
    let mut bytes = fs::read(&source.path).unwrap();
    change(&mut bytes);
    (source.bytes, source.sha256) = (bytes.len() as u64, sum(&bytes));
    fs::write(&source.path, bytes).unwrap();
    read_tile(&source, &register(), 0., None).unwrap_err()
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
        assert!(matches!(refused, GroundError::DamagedTile), "{refused:?}");
    }
}

#[test]
fn a_cell_with_another_step_on_any_axis_is_refused() {
    let next_above = f32::from_bits(GRID.to_bits() + 1);
    for (axis, step) in [(0, 2. * GRID), (1, next_above), (2, GRID / 2.)] {
        let refused = refused_content(&format!("step-{axis}"), |bytes| {
            put(bytes, 68 + 4 * axis, step.to_le_bytes());
        });
        assert!(
            matches!(refused, GroundError::OffTheGrid),
            "{axis}: {refused:?}"
        );
    }
}

#[test]
fn a_cell_whose_low_is_off_the_grid_on_any_axis_is_refused() {
    for axis in 0..3 {
        let refused = refused_content(&format!("low-{axis}"), |bytes| {
            put(bytes, 56 + 4 * axis, THIRD.to_le_bytes());
        });
        assert!(
            matches!(refused, GroundError::OffTheGrid),
            "{axis}: {refused:?}"
        );
    }
}

#[test]
fn a_cell_too_far_out_for_exact_corners_is_refused() {
    for (test, low) in [("far-east", 1_048_576_f32), ("far-west", -1_048_576.)] {
        let refused = refused_content(test, |bytes| put(bytes, 56, low.to_le_bytes()));
        assert!(matches!(refused, GroundError::OffTheGrid), "{refused:?}");
    }
}

#[test]
fn an_index_may_not_ask_for_an_endless_file() {
    let (_scratch, ground) = city_of("endless-file", &ground_tiles(2., 28., 2.));
    let mut source = ground.sources[&HOME_TILE].clone();
    source.bytes = u64::MAX;

    let refused = read_tile(&source, &register(), 0., None).unwrap_err();

    assert!(matches!(refused, GroundError::DamagedIndex), "{refused:?}");
}

/// Two actual rounded handrails south of the great stair, plus the much
/// deeper drop from the west side stair. Coordinates are relative to the city.
#[test]
#[ignore = "requires the installed walking cells and deep.water"]
fn the_installed_stair_rails_have_two_safe_exits_and_a_deep_refusal() {
    use super::super::{
        stone::Footing,
        walker::{ANY_VELOCITY, yaw_of},
    };
    let folder = std::env::var_os("AETHERFALL_WALK_CELLS")
        .map(PathBuf::from)
        .or_else(|| city::walk_folder().map(|dir| dir.join("cells")))
        .expect("installed walk/cells or AETHERFALL_WALK_CELLS");
    AsyncComputeTaskPool::get_or_init(TaskPool::default);
    let mut ground = block_on(Ground::open(folder, CityPins::installed(), HIGH_ROOT)).unwrap();
    assert!(ground.water.is_some(), "the landing rule must be active");
    let rules = WalkRules::trial();
    let cases = [
        (
            "west",
            Vec3::new(-6.90, 2.398_437_5, 294.60),
            Vec2::NEG_X,
            true,
        ),
        ("east", Vec3::new(10.90, 2.398_437_5, 294.60), Vec2::X, true),
        ("deep", Vec3::new(-84., 22.476_563, 78.9), Vec2::Y, false),
    ];
    for (name, local, direction, crosses) in cases {
        let at = local + Vec3::Y * HIGH_ROOT;
        settle(&mut ground, at);
        let on = Stone::City(ground);
        let stood = on.step(at, Vec2::ZERO, rules.body(), rules.limits());
        assert!(
            !stood.blocked && stood.feet.distance(at) < 0.05,
            "{name} {stood:?}"
        );
        for rate in [20, 60, 144] {
            let mut walker = Walker {
                feet: stood.feet,
                facing: yaw_of(direction),
                has_climb: true,
                ..default()
            };
            walker.follow_keys(
                Steering {
                    jumps: true,
                    ..default()
                },
                0.,
                &on,
                &rules,
            );
            if !crosses {
                assert!(
                    matches!(walker.posture, Posture::InTheAir(_)),
                    "{name}: {walker:?}"
                );
                println!("Installed stair {name} at {rate} Hz kept the normal jump");
                continue;
            }
            assert!(
                matches!(walker.posture, Posture::Climbing(_)),
                "{name}: {walker:?}"
            );
            let dt = 1. / rate as f32;
            for _ in 0..rate * 3 {
                walker.follow_keys(default(), 0., &on, &rules);
                let way = walker.pace(default(), 0., ANY_VELOCITY, &rules, dt);
                walker.step(&on, way, &rules, dt);
                assert!(
                    on.is_clear(walker.feet, rules.body()),
                    "{name} {rate} {walker:?}"
                );
                if walker.posture == Posture::Standing {
                    break;
                }
            }
            let distance = rules.scale.real((walker.feet - at).xz().dot(direction));
            let end_y = walker.feet.y - HIGH_ROOT;
            assert_eq!(walker.posture, Posture::Standing, "{name} at {rate} Hz");
            assert!((1.60..1.76).contains(&distance), "{name} {rate} {walker:?}");
            assert!((end_y - 1.6875).abs() < 0.05, "{name} {rate} {walker:?}");
            assert!(!on.is_in_deep_water(walker.feet, rules.limits()));
            println!(
                "Installed stair {name} at {rate} Hz crossed {distance:.3} m to floor {end_y:.4}"
            );
        }
        let Stone::City(loaded) = on else {
            unreachable!()
        };
        ground = loaded;
    }
}

#[test]
#[ignore = "needs the installed city's cells, baked on the common grid"]
fn every_baked_cell_is_read_and_the_square_has_floor() {
    let folder = PathBuf::from(
        std::env::var_os("AETHERFALL_WALK_CELLS").expect("AETHERFALL_WALK_CELLS names the cells"),
    );
    AsyncComputeTaskPool::get_or_init(TaskPool::default);
    let register = city::installed_register_digest();
    let mut ground = block_on(Ground::open(folder, CityPins::installed(), 0.)).unwrap();
    assert!(!ground.sources.is_empty());
    for source in ground.sources.values() {
        if let Err(error) = read_tile(source, register, 0., None) {
            panic!("{}: {error}", source.path.display());
        }
    }
    // The start of `tools/check_walk_tiles.py`.
    let square = Vec3::new(3., 36., 100.);

    settle(&mut ground, square);

    assert!(ground.floor(square, 2., 2.).is_some());
}

#[test]
#[ignore = "requires the installed walking cells and deep.water"]
fn rails_repair_installed_contact_starts_at_both_south_curbs() {
    use super::super::figure::tests::climb_from_a_stop;
    let folder = std::env::var_os("AETHERFALL_WALK_CELLS")
        .map(PathBuf::from)
        .or_else(|| city::walk_folder().map(|dir| dir.join("cells")))
        .expect("installed walk/cells or AETHERFALL_WALK_CELLS");
    AsyncComputeTaskPool::get_or_init(TaskPool::default);
    let rules = WalkRules::trial();
    for (name, x, direction) in [("west", -6.90, Vec2::NEG_X), ("east", 10.90, Vec2::X)] {
        let mut ground = block_on(Ground::open(
            folder.clone(),
            CityPins::installed(),
            HIGH_ROOT,
        ))
        .unwrap();
        assert!(ground.water.is_some());
        let at = Vec3::new(x, HIGH_ROOT + 2.398_437_5, 294.60);
        settle(&mut ground, at);
        let on = Stone::City(ground);
        for rate in [20, 60, 144] {
            let end = climb_from_a_stop(&on, at, direction, &rules, rate);
            let progress = rules.scale.real((end.feet - at).xz().dot(direction));
            let height = end.feet.y - HIGH_ROOT;
            assert!(
                (1.60..1.76).contains(&progress) && (height - 1.6875).abs() < 0.05,
                "{name} {rate} {end:?}"
            );
            println!("Installed contact {name} at {rate} Hz on floor {height:.4}");
        }
    }
}

/// Use the same two held cells for the launch and the landing. A change to
/// the requested house list must prevent a new launch while the actual stone
/// continues carrying someone already on the way.
fn finish_on_held_stone(test: &str, change: fn(&mut Ground, Vec3)) {
    use super::super::{
        tests::climb::obstacle,
        walker::{ANY_VELOCITY, yaw_of},
    };
    let start = at(CELL - 0.79 * 3., 16.);
    let faces: Vec<_> = obstacle(1., 0.07, 0.)
        .into_iter()
        .map(|face| face.map(|p| start + Vec3::new(-p.z, p.y, p.x) * 3.))
        .collect();
    let scratch = baked(test, &faces);
    greenhouse::add_greenhouse(&scratch);
    fs::write(scratch.0.join(water::FILE_NAME), water::water_file(&[])).unwrap();
    let rules = WalkRules::trial();
    let launch = |on: &Stone| {
        let mut walker = Walker {
            feet: start,
            has_climb: true,
            facing: yaw_of(Vec2::X),
            ..default()
        };
        walker.follow_keys(
            Steering {
                jumps: true,
                ..default()
            },
            0.,
            on,
            &rules,
        );
        walker
    };
    for rate in [20_u16, 60, 144] {
        let dt = 1. / f32::from(rate);
        let step = |walker: &mut Walker, on: &Stone| {
            walker.follow_keys(default(), 0., on, &rules);
            let way = walker.pace(default(), 0., ANY_VELOCITY, &rules, dt);
            walker.step(on, way, &rules, dt);
        };
        for elapsed in [0.20_f32, 0.96] {
            let mut ground = open(&scratch.0).unwrap();
            settle(&mut ground, start);
            let mut on = Stone::City(ground);
            let mut walker = launch(&on);
            for _ in 0..(elapsed / dt).ceil() as usize {
                step(&mut walker, &on);
            }
            assert!(matches!(walker.posture, Posture::Climbing(_)), "{walker:?}");
            let Stone::City(ground) = &mut on else {
                unreachable!()
            };
            change(ground, walker.feet);
            assert!(ground.held.contains_key(&EAST_TILE));
            assert!(matches!(launch(&on).posture, Posture::InTheAir(_)));
            for _ in 0..2 * rate {
                step(&mut walker, &on);
            }
            assert_eq!(walker.posture, Posture::Standing, "{elapsed}s at {rate} Hz");
            assert!(
                walker.feet.x > CELL + BORDER && walker.feet.y.abs() < MM,
                "{walker:?}"
            );
        }
    }
}

#[test]
fn rails_final_a_greenhouse_finishing_beside_the_climb_cannot_freeze_it() {
    finish_on_held_stone("rail-house", |ground, feet| {
        ground.show_houses_on(vec![at(CELL, 16.)]);
        settle(ground, feet);
        assert_eq!(ground.state_at(feet), GroundState::Held);
        assert!(!ground.is_held_at(&[feet]));
    });
}

#[test]
fn rails_final_a_failed_reread_keeps_the_held_crossing() {
    finish_on_held_stone("rail-failed-reread", |ground, _| {
        ground.failed.insert(EAST_TILE);
    });
}

#[test]
fn rails_repair_lost_ground_cannot_authorise_a_return_or_recall_a_fall() {
    use super::super::{
        tests::climb::obstacle,
        walker::{ANY_VELOCITY, yaw_of},
    };
    let start = at(CELL - 0.79 * 3., 16.);
    let faces: Vec<_> = obstacle(1., 0.07, 0.)
        .into_iter()
        .map(|face| face.map(|p| start + Vec3::new(-p.z, p.y, p.x) * 3.))
        .collect();
    let scratch = baked("climb-lost-both", &faces);
    fs::write(scratch.0.join(water::FILE_NAME), water::water_file(&[])).unwrap();
    let mut ground = open(&scratch.0).unwrap();
    settle(&mut ground, start);
    let mut on = Stone::City(ground);
    let rules = WalkRules::trial();
    let go = |walker: &mut Walker, on: &Stone, seconds| {
        walker.follow_keys(default(), 0., on, &rules);
        let way = walker.pace(default(), 0., ANY_VELOCITY, &rules, seconds);
        walker.step(on, way, &rules, seconds);
    };
    let mut walker = Walker {
        feet: start,
        has_climb: true,
        facing: yaw_of(Vec2::X),
        ..default()
    };
    walker.follow_keys(
        Steering {
            jumps: true,
            ..default()
        },
        0.,
        &on,
        &rules,
    );
    go(&mut walker, &on, 0.2);
    assert!(matches!(walker.posture, Posture::Climbing(_)));
    let held = walker.feet;
    let Stone::City(ground) = &mut on else {
        unreachable!()
    };
    let near = ground.held.remove(&HOME_TILE).unwrap();
    let far = ground.held.remove(&EAST_TILE).unwrap();
    go(&mut walker, &on, 0.1);
    assert_eq!(walker.feet, held, "the return floor is unavailable too");
    let Stone::City(ground) = &mut on else {
        unreachable!()
    };
    ground.held.insert(HOME_TILE, near);
    go(&mut walker, &on, 0.1);
    assert_eq!(walker.feet, start);
    assert_eq!(walker.posture, Posture::Standing);
    let Stone::City(ground) = &mut on else {
        unreachable!()
    };
    ground.held.insert(EAST_TILE, far);
    walker.follow_keys(
        Steering {
            jumps: true,
            ..default()
        },
        0.,
        &on,
        &rules,
    );
    for _ in 0..55 {
        go(&mut walker, &on, 1. / 60.);
    }
    assert!(
        walker.feet.x > CELL + BORDER && walker.feet.y > 1.,
        "{walker:?}"
    );
    let Stone::City(ground) = &mut on else {
        unreachable!()
    };
    ground.held.remove(&HOME_TILE);
    for _ in 0..60 {
        go(&mut walker, &on, 1. / 60.);
    }
    assert_eq!(walker.posture, Posture::Standing);
    assert!(
        walker.feet.x > CELL + BORDER && walker.feet.y.abs() < MM,
        "{walker:?}"
    );
}

#[test]
fn only_a_failed_cell_ahead_is_lost_a_late_one_is_not() {
    let scratch = baked("lost-ahead", &open_country());
    let east = scratch.0.join("1_0.solid");
    let mut bytes = fs::read(&east).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    fs::write(&east, bytes).unwrap();
    let mut failed = open(&scratch.0).unwrap();
    settle(&mut failed, at(28., 16.));
    let (_late_scratch, mut late) = city_of("late-ahead", &open_country());
    settle(&mut late, at(28., 16.));
    late.held.remove(&EAST_TILE);
    let feet = at(31.8, 16.);

    let failed = Stone::City(failed);

    // However short the way of a picture is.
    let east = Vec2::X * 0.001;
    let reach = BODY.radius_m;
    assert!(failed.is_lost_ahead(feet, east, reach));
    assert!(!failed.is_lost_ahead(feet, -east, reach));
    assert!(!failed.is_lost_ahead(feet, Vec2::ZERO, reach));
    assert!(!Stone::City(late).is_lost_ahead(feet, east, reach));
}

#[test]
fn under_a_low_roof_on_a_border_or_off_the_held_ground_one_stays_down() {
    let roof = |x, z| Vec3::new(x, 4.5, z);
    let mut faces = open_country();
    faces.extend(quad(
        roof(28., 10.),
        roof(36., 10.),
        roof(36., 22.),
        roof(28., 22.),
    ));
    let (_scratch, mut ground) = city_of("low-roof", &faces);
    settle(&mut ground, at(28., 16.));
    let stone = Stone::City(ground);
    let posture_at = |feet| {
        let mut walker = Walker {
            feet,
            posture: Posture::Crouched,
            ..default()
        };
        walker.follow_keys(Steering::default(), 0., &stone, &WalkRules::trial());
        walker.posture
    };

    assert_eq!(posture_at(at(CELL, 16.)), Posture::Crouched, "under it");
    assert_eq!(posture_at(at(CELL, 30.)), Posture::Standing);
    assert_eq!(posture_at(at(400., 16.)), Posture::Crouched, "not held");
}
