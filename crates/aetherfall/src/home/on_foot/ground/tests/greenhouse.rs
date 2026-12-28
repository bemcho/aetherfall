//! A made-up greenhouse: glass at its east and west ends and behind, open to the south.

use super::*;

const FILE: &str = "greenhouse.solid";
const HALF_WIDE: f32 = 6.;
pub(in super::super::super) const HALF_DEEP: f32 = 5.;
const HIGH: f32 = 6.;
/// It stands over the border of two cells.
const PLOT: Vec3 = Vec3::new(30., 0., 14.);
/// South of its open side.
const BEFORE_IT: Vec3 = Vec3::new(30., 0., 26.);

fn walls() -> Vec<Face> {
    let corner = Vec3::new(-HALF_WIDE, 0., -HALF_DEEP);
    let mut faces = wall(corner, Vec3::X * (2. * HALF_WIDE / 30.), HIGH);
    faces.extend(wall(corner, Vec3::Z * (2. * HALF_DEEP / 30.), HIGH));
    faces.extend(wall(
        corner.with_x(HALF_WIDE),
        Vec3::Z * (2. * HALF_DEEP / 30.),
        HIGH,
    ));
    faces
}

/// Writes the greenhouse's file into a baked city and names it in the index, as the baker does.
pub(in super::super::super) fn add_greenhouse(scratch: &Scratch) {
    let faces = walls();
    let bytes = packed_apart(&faces);
    fs::write(scratch.0.join(FILE), &bytes).unwrap();
    change_index(scratch, |index| {
        index["greenhouse"] = json!({
            "file": FILE, "triangles": faces.len(), "bytes": bytes.len(), "sha256": sum(&bytes),
            "low": [-HALF_WIDE, 0., -HALF_DEEP], "high": [HALF_WIDE, HIGH, HALF_DEEP],
        });
    });
}

fn country_with_a_greenhouse(test: &str) -> (Scratch, Ground) {
    let scratch = baked(test, &open_country());
    add_greenhouse(&scratch);
    let ground = open(&scratch.0).unwrap();
    (scratch, ground)
}

fn stops_a_body(ground: &Ground) -> bool {
    let beside = PLOT - Vec3::X * (HALF_WIDE + 2.);
    ground.step(beside, Vec2::X * 3., BODY, LIMITS).blocked
}

#[test]
fn a_greenhouse_is_no_stone_before_it_is_built() {
    let (_scratch, mut ground) = country_with_a_greenhouse("greenhouse-unbuilt");
    settle(&mut ground, BEFORE_IT);

    assert!(!stops_a_body(&ground));
}

#[test]
fn a_built_greenhouse_is_walked_into_as_one_mesh_with_the_ground() {
    let (_scratch, mut ground) = country_with_a_greenhouse("greenhouse-walked");
    ground.build_on(vec![PLOT]);
    settle(&mut ground, BEFORE_IT);
    let mut stone = open_country();
    stone.extend(
        walls()
            .iter()
            .map(|face| face.map(|at| on_the_grid(at) + PLOT)),
    );
    let whole = SolidMesh::new(&stone).unwrap();

    let end = walk_alike(
        &ground,
        &whole,
        BEFORE_IT,
        &[
            // In by the open side, along the glass behind over the cells' border, against its end.
            (Vec2::NEG_Y * RUN, 30),
            (Vec2::new(RUN, -0.2), 20),
            (Vec2::new(-RUN, 0.), 30),
        ],
    );

    assert!(stops_a_body(&ground));
    let inner_west = PLOT.x - HALF_WIDE + BODY.radius_m;
    assert!((end.x - inner_west).abs() < 0.02, "{end}");
}

#[test]
fn the_ground_carries_the_walker_while_a_greenhouse_rises_beside_them() {
    let (_scratch, mut ground) = country_with_a_greenhouse("greenhouse-rises");
    settle(&mut ground, BEFORE_IT);

    ground.build_on(vec![PLOT]);
    ground.hold_around(BEFORE_IT, Vec2::ZERO);

    assert_eq!(ground.state_at(BEFORE_IT), GroundState::Held);
    assert!(
        !ground.is_held_at(&[BEFORE_IT]),
        "nobody starts in old stone"
    );
    settle(&mut ground, BEFORE_IT);
    assert!(stops_a_body(&ground) && ground.is_held_at(&[BEFORE_IT]));
}

#[test]
fn a_greenhouse_does_not_rise_round_the_walker() {
    let (_scratch, mut ground) = country_with_a_greenhouse("greenhouse-round");
    let in_its_wall = PLOT - Vec3::X * HALF_WIDE;
    settle(&mut ground, in_its_wall);

    ground.build_on(vec![PLOT]);
    settle(&mut ground, in_its_wall);
    assert!(ground.is_clear(in_its_wall, BODY));

    settle(&mut ground, BEFORE_IT);
    assert!(stops_a_body(&ground));
    settle(&mut ground, PLOT);
    assert!(stops_a_body(&ground), "it stays once the walker is in it");
}

#[test]
fn a_greenhouse_that_is_gone_stops_nobody() {
    let (_scratch, mut ground) = country_with_a_greenhouse("greenhouse-gone");
    ground.build_on(vec![PLOT]);
    settle(&mut ground, BEFORE_IT);

    ground.build_on(Vec::new());
    settle(&mut ground, BEFORE_IT);

    assert!(!stops_a_body(&ground));
}

#[test]
fn only_the_cells_that_a_greenhouse_reaches_are_read_again() {
    let (_scratch, mut ground) = country_with_a_greenhouse("greenhouse-reads");
    settle(&mut ground, BEFORE_IT);

    ground.build_on(vec![PLOT]);
    let mut reads = settle(&mut ground, BEFORE_IT);
    reads.sort_unstable();

    assert_eq!(reads, [HOME_TILE, EAST_TILE]);
}

#[test]
fn an_index_with_an_impossible_greenhouse_is_refused() {
    let (scratch, _) = country_with_a_greenhouse("greenhouse-box");
    change_index(&scratch, |index| {
        index["greenhouse"]["high"] = json!([-7., 6., 5.]);
    });

    assert!(matches!(open(&scratch.0), Err(GroundError::DamagedIndex)));
}

#[test]
fn ground_whose_greenhouse_cannot_be_read_is_not_walked() {
    let (scratch, mut ground) = country_with_a_greenhouse("greenhouse-damaged");
    fs::write(scratch.0.join(FILE), b"other").unwrap();
    ground.build_on(vec![PLOT]);

    settle(&mut ground, BEFORE_IT);

    assert_eq!(ground.state_at(BEFORE_IT), GroundState::Failed);
}
