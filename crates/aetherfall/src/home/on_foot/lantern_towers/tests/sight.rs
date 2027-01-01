//! What the eye has before it in the city's own pieces, where simple shapes are not near enough.

use std::path::{Path, PathBuf};

use bevy::gltf::gltf::{Gltf, Node};
use gt_collision::SolidMesh;

use super::{
    super::pieces::{
        self, FLOOR_M, Part, Piece, Sight,
        tests::{CROUCHED_M, STANDING_M},
    },
    *,
};

const FILES: [&str; 2] = ["rc-50-west-stair-lantern", "rc-58-east-stair-lantern"];
/// One sees through between the bars of a railing. This is over the floor and under the lowest bar.
const OVER_THE_TERRACE_M: f32 = FLOOR_M + 0.05;

struct RealPiece {
    part: Part,
    mesh: SolidMesh,
}

fn city() -> PathBuf {
    std::env::var_os("AETHERFALL_CITY_DIR")
        .expect("a city with the towers' stairs")
        .into()
}

fn the_file_of(tower: &str) -> PathBuf {
    city()
        .join("modules/detail")
        .join(tower)
        .with_extension("glb")
}

fn faces(node: &Node, blob: &[u8]) -> Vec<[Vec3; 3]> {
    surfaces(node, blob).concat()
}

fn surfaces(node: &Node, blob: &[u8]) -> Vec<Vec<[Vec3; 3]>> {
    let mut surfaces = Vec::new();
    for primitive in node.mesh().into_iter().flat_map(|mesh| mesh.primitives()) {
        let reader = primitive.reader(|_| Some(blob));
        let points: Vec<_> = reader.read_positions().expect("positions").collect();
        let corners: Vec<_> = reader
            .read_indices()
            .expect("indices")
            .into_u32()
            .map(|index| Vec3::from_array(points[index as usize]))
            .collect();
        surfaces.push(corners.as_chunks().0.to_vec());
    }
    for child in node.children() {
        surfaces.extend(self::surfaces(&child, blob));
    }
    surfaces
}

fn ends_m(faces: &[[Vec3; 3]]) -> [Vec3; 2] {
    let corners = || faces.iter().flatten().copied();
    [
        corners().reduce(Vec3::min).expect("a face"),
        corners().reduce(Vec3::max).expect("a face"),
    ]
}

/// The pieces that can stand before the player, in real metres about the axis.
fn real_pieces(file: &Path) -> Vec<RealPiece> {
    let model = Gltf::open(file).expect("the tower's file");
    let blob = model.blob.as_deref().expect("one file");
    let named = |name: &str| model.nodes().find(|node| node.name() == Some(name));
    let foot_of_the_column = ["tower-50-column-00", "tower-58-column-00"]
        .into_iter()
        .find_map(named)
        .expect("the column");
    let [low, high] = ends_m(&faces(&foot_of_the_column, blob));
    let sill = low.midpoint(high).with_y(low.y);
    let mut pieces = Vec::new();
    for node in model.nodes() {
        let Some((name, part)) = node
            .name()
            .and_then(|name| Some((name, Part::named(name, 0.)?)))
        else {
            continue;
        };
        if name.contains("-rail-") || matches!(part.piece, Piece::Lamp(_)) {
            continue;
        }
        let bodies = if part.piece == Piece::Outside {
            surfaces(&node, blob)
        } else {
            vec![faces(&node, blob)]
        };
        for mut faces in bodies {
            for corner in faces.iter_mut().flatten() {
                *corner = (*corner - sill) / UNITS_PER_M;
            }
            if part.piece == Piece::Terrace {
                faces.retain(|face| face.iter().all(|corner| corner.y < OVER_THE_TERRACE_M));
            }
            let [low, high] = ends_m(&faces);
            let piece = if part.piece == Piece::Outside {
                Piece::of_the_outside(low.midpoint(high))
            } else {
                part.piece
            };
            pieces.push(RealPiece {
                part: Part {
                    piece,
                    height_m: high.y - low.y,
                    ..part
                },
                mesh: SolidMesh::new(&faces).expect("a piece"),
            });
        }
    }
    pieces
}

/// Looks at somebody at each of these places from all round and by each of these degrees up.
fn assert_that_the_head_is_seen(places: &[Vec3], ups: &[f32]) {
    for file in FILES {
        let pieces = real_pieces(&the_file_of(file));
        assert!(pieces.len() > 400, "{file}: {} pieces", pieces.len());
        for &feet in places {
            for (turn, &up) in (0..24_u8).flat_map(|turn| ups.iter().map(move |up| (turn, up))) {
                let back = f32::from(turn) * 15.;
                for eyes_m in [STANDING_M, CROUCHED_M] {
                    let sight = Sight::from_behind(feet, eyes_m, back, up);
                    let before = pieces.iter().find(|piece| {
                        sight.shows(&piece.part)
                            && piece.mesh.ball_way(sight.head, sight.eye, 0.002) < 1.
                    });
                    assert_eq!(
                        before.map(|piece| piece.part),
                        None,
                        "{file}, at {feet}, back {back}, {up} up, eyes at {eyes_m} m"
                    );
                }
            }
        }
    }
}

#[test]
#[ignore = "needs a city with the towers' stairs in AETHERFALL_CITY_DIR"]
fn the_head_is_seen_on_the_landing_of_the_real_towers() {
    let ups = [-75., -60., -45., -30., -15., 0., 15., 30., 45.];
    let mut places = vec![Vec3::new(0., FLOOR_M, -1.3), Vec3::new(0., FLOOR_M, -1.55)];
    for turn in [150., 180., 210.] {
        for from_axis_m in [0.5, 0.65, 0.85] {
            let at = pieces::place(turn, from_axis_m);
            places.push(Vec3::new(at.x, FLOOR_M, at.y));
        }
    }
    assert_that_the_head_is_seen(&places, &ups);
}

#[test]
#[ignore = "needs a city with the towers' stairs in AETHERFALL_CITY_DIR"]
fn the_head_is_seen_in_the_foot_door_of_the_real_towers() {
    // From farther below, the edge of the second step comes before the eye.
    let ups = [-75., -60., -45., -30., -15., 0., 15., 30.];
    let places: Vec<_> = [-0.25, 0., 0.25]
        .into_iter()
        .flat_map(|x| [0.85, 1., 1.2, 1.4, 1.6, 1.8, 1.9].map(|z| Vec3::new(x, 0., z)))
        .collect();
    assert_that_the_head_is_seen(&places, &ups);
}

/// The steps and the column have their own tests. This is the outer wall with its thick inner side.
#[test]
#[ignore = "needs a city with the towers' stairs in AETHERFALL_CITY_DIR"]
fn the_outer_wall_that_stays_leaves_whoever_climbs_in_sight() {
    const SHOULDER_M: f32 = 0.24;
    const SHOULDERS_UNDER_THE_EYES_M: f32 = 0.25;
    for file in FILES {
        let mut walls = real_pieces(&the_file_of(file));
        walls.retain(|piece| matches!(piece.part.piece, Piece::Panel(_)));
        let has_a_wall = |panel| {
            walls
                .iter()
                .any(|wall| wall.part.piece == Piece::Panel(panel))
        };
        assert!(
            pieces::tests::panels().all(has_a_wall),
            "{file}: a panel has no wall"
        );
        let (mut looks, mut covered) = (0, 0);
        for step in (1..=58_u8).step_by(3) {
            for from_axis_m in [0.5, 0.65, 0.8] {
                let feet = pieces::on_the_step(step, from_axis_m);
                for (back, up) in (0..36_u16).flat_map(|turn| [(turn * 10, -15.), (turn * 10, 15.)])
                {
                    let sight = Sight::from_behind(feet, STANDING_M, f32::from(back), up);
                    let is_covered = |at: Vec3| {
                        walls.iter().any(|wall| {
                            sight.shows(&wall.part) && wall.mesh.ball_way(at, sight.eye, 0.002) < 1.
                        })
                    };
                    assert!(
                        !is_covered(sight.head),
                        "{file}: the head, step {step}, {from_axis_m} m out, back {back}, {up} up"
                    );
                    let across = pieces::place(f32::from(back) + 90., SHOULDER_M);
                    for side in [-1., 1.] {
                        let shoulder = sight.head
                            + Vec3::new(
                                across.x * side,
                                -SHOULDERS_UNDER_THE_EYES_M,
                                across.y * side,
                            );
                        looks += 1;
                        covered += u32::from(is_covered(shoulder));
                    }
                }
            }
        }
        println!("{file}: {covered} of {looks} shoulders covered");
        assert!(
            covered * 200 <= looks,
            "{file}: {covered} of {looks} shoulders covered"
        );
    }
}
