//! What moves on the way under the city, and where: the lift's car, its doors and the leaves of the
//! laboratory's lock. The picture and the solid boxes both follow [`Pose`], so they cannot part.
//!
//! In city units and in the frame of the way: x across, z along from the street to the terrace, 0 in
//! the middle of the car, y from the city's root. Widths, slides and floors were measured in the
//! installed city of 30/12/2026. The heights are those of the refit that lets people stand, measured
//! the same day (`reports/underside-demo/trial.log` and `clearance.log`, times 3).

use bevy::prelude::*;

use super::lift::Landing;
use crate::home::on_foot::fixtures::MovingBox;

/// A node of this name stands beside `cabin` in a city whose lift is high enough for people and whose
/// walking cells hold none of the parts that move. Without it nothing here moves. It goes with the car.
pub(super) const MARKER: &str = "Underside lift in service";

const MIDDLE: Vec3 = Vec3::new(-59.46, 0., 304.68);
/// The way's direction on (x, z).
const ALONG: Vec2 = Vec2::new(-0.322_68, 0.946_51);

const STREET_FLOOR: f32 = -0.25;
const TRAVEL: f32 = 69.55;
/// From the first leaf to the last one of a doorway, along from the car's middle.
const LEAVES_FROM: f32 = 3.567;
const LEAVES_TO: f32 = 4.143;
/// Between the landing's leaves and the car's grille.
const GRILLE_TO: f32 = 3.63;
const LEAF_WIDTH: f32 = 2.008;
const LEAF_SLIDES: f32 = 2.064;
const LANDING_LEAF_HEIGHT: f32 = 6.3;
const GRILLE_HEIGHT: f32 = 5.866;
const CAR_HALF_LENGTH: f32 = 3.719;
const CAR_INSIDE: f32 = 2.668;
const CAR_OUTSIDE: f32 = 2.854;
const CAR_FLOOR_DEPTH: f32 = 0.36;
/// The lowest of the lamp.
const CAR_CEILING: f32 = 6.337;
const CAR_TOP: f32 = 6.849;
/// The posts beside the grilles, as wide as from an open leaf to the wall.
const JAMB_FROM: Vec2 = Vec2::new(1.971, 3.407);
const JAMB_TO: f32 = 3.64;
/// How far a sill reaches out under the landing's own floor.
const SILL_TO: f32 = 4.3;
const LOCK_FROM: f32 = 55.126;
const LOCK_TO: f32 = 55.702;
const LOCK_LEAF_WIDTH: f32 = 2.789;
const LOCK_LEAF_HEIGHT: f32 = 6.474;
const LOCK_LEAF_SLIDES: f32 = 3.022;

/// How near a walker comes before a door opens: 5 real metres, as at the great gate.
const NEAR: f32 = 15.;
/// A body that leans on shut leaves is not between them. More than the walk's rounding, and less than
/// the hands of somebody who lies in the middle of the car reach out of it.
const TOUCHES: f32 = 0.01;
/// How far under and over a floor somebody still belongs to it.
const UNDER_FLOOR: f32 = 1.;
const OVER_FLOOR: f32 = 5.;

fn floor_of(landing: Landing) -> f32 {
    match landing {
        Landing::Street => STREET_FLOOR,
        Landing::Laboratory => STREET_FLOOR - TRAVEL,
    }
}

/// Which way along the line a landing lies from the car.
fn way_out_to(landing: Landing) -> f32 {
    match landing {
        Landing::Street => -1.,
        Landing::Laboratory => 1.,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Side {
    West,
    East,
}

impl Side {
    const BOTH: [Self; 2] = [Self::West, Self::East];

    fn sign(self) -> f32 {
        match self {
            Self::West => -1.,
            Self::East => 1.,
        }
    }
}

/// What moves as one piece.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    Car,
    CarGrille(Landing, Side),
    LandingLeaf(Landing, Side),
    LockLeaf(Side),
    /// It never moves. The city's floor ends where the car's begins, and a step from the one to the
    /// other needs a floor that lies under both.
    Sill(Landing),
}

/// The nodes that a lift in service must have, the finely made leaves aside.
pub(super) const NODES: [(&str, Part); 11] = {
    use {Landing::*, Side::*};
    [
        ("cabin", Part::Car),
        ("carupperwest", Part::CarGrille(Street, West)),
        ("caruppereast", Part::CarGrille(Street, East)),
        ("carlowerwest", Part::CarGrille(Laboratory, West)),
        ("carlowereast", Part::CarGrille(Laboratory, East)),
        ("upperwest", Part::LandingLeaf(Street, West)),
        ("uppereast", Part::LandingLeaf(Street, East)),
        ("lowerwest", Part::LandingLeaf(Laboratory, West)),
        ("lowereast", Part::LandingLeaf(Laboratory, East)),
        ("laboratory-lock-west-leaf", Part::LockLeaf(West)),
        ("laboratory-lock-east-leaf", Part::LockLeaf(East)),
    ]
};

/// The part that a node of the city belongs to.
pub(super) fn part_of(node: &str) -> Option<Part> {
    if let Some((_, part)) = NODES.iter().find(|(name, _)| *name == node) {
        return Some(*part);
    }
    if node == MARKER {
        return Some(Part::Car);
    }
    // Two of them clothe each landing leaf, before and behind, in three levels.
    let (level, number) = node.strip_prefix("lift-leaf-")?.split_once('-')?;
    if !["near", "middle", "far"].contains(&level) {
        return None;
    }
    let (landing, side) = match number {
        "001" | "002" => (Landing::Street, Side::West),
        "003" | "004" => (Landing::Street, Side::East),
        "005" | "006" => (Landing::Laboratory, Side::West),
        "007" | "008" => (Landing::Laboratory, Side::East),
        _ => return None,
    };
    Some(Part::LandingLeaf(landing, side))
}

/// Where everything stands in one picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Pose {
    /// 0 at the street, 1 at the laboratory.
    pub(super) car_down: f32,
    pub(super) street_open: f32,
    pub(super) laboratory_open: f32,
    pub(super) lock_open: f32,
}

impl Pose {
    /// As the city's model has it.
    #[cfg(test)]
    pub(super) const AT_REST: Self = Self {
        car_down: 0.,
        street_open: 0.,
        laboratory_open: 0.,
        lock_open: 0.,
    };

    fn car_floor(&self) -> f32 {
        STREET_FLOOR - TRAVEL * self.car_down
    }

    fn open_at(&self, landing: Landing) -> f32 {
        match landing {
            Landing::Street => self.street_open,
            Landing::Laboratory => self.laboratory_open,
        }
    }

    /// How far a part has gone from its place in the model, in the frame of the way.
    fn moved(&self, part: Part) -> Vec3 {
        let down = Vec3::NEG_Y * TRAVEL * self.car_down;
        let aside = |side: Side, slides: f32| Vec3::X * side.sign() * slides;
        match part {
            Part::Car => down,
            Part::CarGrille(landing, side) => {
                down + aside(side, LEAF_SLIDES * self.open_at(landing))
            }
            Part::LandingLeaf(landing, side) => aside(side, LEAF_SLIDES * self.open_at(landing)),
            Part::LockLeaf(side) => aside(side, LOCK_LEAF_SLIDES * self.lock_open),
            Part::Sill(_) => Vec3::ZERO,
        }
    }

    /// The same as `moved`, along the city's axes.
    pub(super) fn moved_in_the_city(&self, part: Part) -> Vec3 {
        turn() * self.moved(part)
    }
}

fn turn() -> Quat {
    Quat::from_rotation_y(ALONG.x.atan2(ALONG.y))
}

/// A place on the way, in the world.
fn stands(at: Vec3, root: Vec3) -> Transform {
    Transform::from_translation(root + MIDDLE + turn() * at).with_rotation(turn())
}

/// A solid box of a part, where the model has it, in the frame of the way.
#[derive(Clone, Copy, Debug)]
pub(super) struct Shape {
    pub(super) part: Part,
    middle: Vec3,
    pub(super) half: Vec3,
    /// A body stands on it and goes along.
    pub(super) carries: bool,
}

impl Shape {
    fn between(part: Part, one: Vec3, other: Vec3) -> Self {
        Self {
            part,
            middle: one.midpoint(other),
            half: 0.5 * (one - other).abs(),
            carries: false,
        }
    }

    /// Its middle and turn in the world, over a city that stands at `root`.
    pub(super) fn placed(&self, pose: &Pose, root: Vec3) -> Transform {
        stands(self.middle + pose.moved(self.part), root)
    }
}

/// Every solid box, always in the same order.
pub(super) fn shapes() -> impl Iterator<Item = Shape> {
    car()
        .into_iter()
        .chain(doors())
        .chain(lock())
        .chain(Landing::BOTH.map(sill))
}

fn sill(landing: Landing) -> Shape {
    let (out, floor) = (way_out_to(landing), floor_of(landing));
    Shape {
        carries: true,
        ..Shape::between(
            Part::Sill(landing),
            Vec3::new(-CAR_INSIDE, floor - CAR_FLOOR_DEPTH, out * LEAVES_FROM),
            Vec3::new(CAR_INSIDE, floor, out * SILL_TO),
        )
    }
}

fn car() -> [Shape; 8] {
    let part = |low: Vec3, high: Vec3| {
        let floor = Vec3::Y * STREET_FLOOR;
        Shape::between(Part::Car, low + floor, high + floor)
    };
    let end = CAR_HALF_LENGTH;
    let wall = |side: f32| {
        part(
            Vec3::new(side * CAR_INSIDE, 0., -end),
            Vec3::new(side * CAR_OUTSIDE, CAR_CEILING, end),
        )
    };
    let jamb = |side: f32, end: f32| {
        part(
            Vec3::new(side * JAMB_FROM.x, 0., end * JAMB_FROM.y),
            Vec3::new(side * CAR_INSIDE, CAR_CEILING, end * JAMB_TO),
        )
    };
    [
        Shape {
            carries: true,
            ..part(
                Vec3::new(-CAR_OUTSIDE, -CAR_FLOOR_DEPTH, -end),
                Vec3::new(CAR_OUTSIDE, 0., end),
            )
        },
        part(
            Vec3::new(-CAR_OUTSIDE, CAR_CEILING, -end),
            Vec3::new(CAR_OUTSIDE, CAR_TOP, end),
        ),
        wall(-1.),
        wall(1.),
        jamb(-1., -1.),
        jamb(1., -1.),
        jamb(-1., 1.),
        jamb(1., 1.),
    ]
}

fn doors() -> impl Iterator<Item = Shape> {
    let each = |landing: Landing, side: Side| {
        let leaf = |part, from: f32, to: f32, floor: f32, height: f32| {
            let out = way_out_to(landing);
            Shape::between(
                part,
                Vec3::new(0., floor, out * from),
                Vec3::new(side.sign() * LEAF_WIDTH, floor + height, out * to),
            )
        };
        [
            // The model has the whole car at the street, both its grilles too.
            leaf(
                Part::CarGrille(landing, side),
                LEAVES_FROM,
                GRILLE_TO,
                STREET_FLOOR,
                GRILLE_HEIGHT,
            ),
            leaf(
                Part::LandingLeaf(landing, side),
                GRILLE_TO,
                LEAVES_TO,
                floor_of(landing),
                LANDING_LEAF_HEIGHT,
            ),
        ]
    };
    Landing::BOTH.into_iter().flat_map(move |landing| {
        Side::BOTH
            .into_iter()
            .flat_map(move |side| each(landing, side))
    })
}

fn lock() -> [Shape; 2] {
    let floor = floor_of(Landing::Laboratory);
    Side::BOTH.map(|side| {
        Shape::between(
            Part::LockLeaf(side),
            Vec3::new(0., floor, LOCK_FROM),
            Vec3::new(
                side.sign() * LOCK_LEAF_WIDTH,
                floor + LOCK_LEAF_HEIGHT,
                LOCK_TO,
            ),
        )
    })
}

/// The room over a floor between two places on the way, to ask who is in it.
fn room(floor: f32, half_width: f32, from: f32, to: f32, root: Vec3) -> MovingBox {
    let (low, high) = (floor - UNDER_FLOOR, floor + OVER_FLOOR);
    MovingBox {
        placed: stands(Vec3::new(0., low.midpoint(high), from.midpoint(to)), root),
        half: 0.5 * Vec3::new(2. * half_width, high - low, (to - from).abs()),
        velocity: Vec3::ZERO,
        spin_rad_s: 0.,
        carries: false,
    }
}

/// Where the leaves of a landing and of the car shut.
pub(super) fn doorway(landing: Landing, root: Vec3) -> MovingBox {
    let out = way_out_to(landing);
    let (from, to) = (LEAVES_FROM + TOUCHES, LEAVES_TO - TOUCHES);
    room(floor_of(landing), CAR_OUTSIDE, out * from, out * to, root)
}

pub(super) fn before_the_doors(landing: Landing, root: Vec3) -> MovingBox {
    let out = way_out_to(landing);
    let (from, to) = (LEAVES_TO - TOUCHES, LEAVES_TO + NEAR);
    room(floor_of(landing), NEAR, out * from, out * to, root)
}

pub(super) fn inside_the_car(pose: &Pose, root: Vec3) -> MovingBox {
    let end = LEAVES_FROM + TOUCHES;
    room(pose.car_floor(), CAR_INSIDE, -end, end, root)
}

pub(super) fn about_the_lock(root: Vec3) -> MovingBox {
    let floor = floor_of(Landing::Laboratory);
    room(floor, NEAR, LOCK_FROM - NEAR, LOCK_TO + NEAR, root)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_boxes_lie_on_the_models() {
        // From the car's middle at the street's floor, in real metres and with z to the street, as
        // `reports/underside-demo/trial.log` prints the refit in both its levels.
        let (street, laboratory) = (Landing::Street, Landing::Laboratory);
        let measured = [
            (
                Part::CarGrille(street, Side::West),
                Vec3::new(-0.669, 0., 1.189),
                Vec3::new(0., 1.955, 1.222),
            ),
            (
                Part::CarGrille(laboratory, Side::East),
                Vec3::new(0., 0., -1.222),
                Vec3::new(0.669, 1.955, -1.189),
            ),
            (
                Part::LandingLeaf(street, Side::East),
                Vec3::new(0., 0., 1.214),
                Vec3::new(0.669, 2.1, 1.377),
            ),
            (
                Part::LandingLeaf(laboratory, Side::West),
                Vec3::new(-0.669, -23.183, -1.377),
                Vec3::new(0., -21.083, -1.214),
            ),
            (
                Part::LockLeaf(Side::East),
                Vec3::new(0., -23.183, -18.567),
                Vec3::new(0.93, -21.025, -18.375),
            ),
        ];
        for (part, low, high) in measured {
            let on_the_way = |at: Vec3| Vec3::new(at.x, at.y, -at.z) * 3. + Vec3::Y * STREET_FLOOR;
            let shape = shapes().find(|shape| shape.part == part).unwrap();
            let apart = shape.middle.distance(on_the_way(low.midpoint(high)));
            let larger = shape.half.distance(1.5 * (high - low));
            assert!(apart < 0.03 && larger < 0.03, "{part:?}: {apart} {larger}");
        }
    }

    #[test]
    fn every_moving_part_has_a_node_and_a_box() {
        for (name, part) in NODES {
            assert_eq!(part_of(name), Some(part));
            assert!(shapes().any(|shape| shape.part == part), "{name}");
        }
        for shape in shapes().filter(|shape| !matches!(shape.part, Part::Sill(_))) {
            assert!(NODES.iter().any(|(_, part)| *part == shape.part));
        }
        assert_eq!(part_of(MARKER), Some(Part::Car));
    }

    #[test]
    fn the_fine_leaves_go_with_the_leaf_they_clothe() {
        let leaf = |landing, side| Some(Part::LandingLeaf(landing, side));
        for level in ["near", "middle", "far"] {
            let part = |number: &str| part_of(&format!("lift-leaf-{level}-{number}"));
            assert_eq!(part("002"), leaf(Landing::Street, Side::West));
            assert_eq!(part("003"), leaf(Landing::Street, Side::East));
            assert_eq!(part("006"), leaf(Landing::Laboratory, Side::West));
            assert_eq!(part("007"), leaf(Landing::Laboratory, Side::East));
            assert_eq!(part("009"), None);
        }
        assert_eq!(part_of("lift-leaf-huge-001"), None);
        assert_eq!(part_of("great-doors"), None);
    }

    #[test]
    fn open_leaves_clear_the_lane() {
        let open = Pose {
            car_down: 0.,
            street_open: 1.,
            laboratory_open: 0.,
            lock_open: 1.,
        };
        for shape in shapes() {
            let is_open = matches!(
                shape.part,
                Part::CarGrille(Landing::Street, _)
                    | Part::LandingLeaf(Landing::Street, _)
                    | Part::LockLeaf(_)
            );
            if is_open {
                let middle = shape.middle + open.moved(shape.part);
                assert!(middle.x.abs() - shape.half.x > 2., "{shape:?}");
            }
        }
    }

    #[test]
    fn the_car_leaves_two_real_metres_over_its_lane() {
        let open = Pose {
            street_open: 1.,
            ..Pose::AT_REST
        };
        let half_lane = 1.35;
        for shape in shapes() {
            let middle = shape.middle + open.moved(shape.part);
            let is_over_the_lane =
                middle.x.abs() - shape.half.x < half_lane && middle.z.abs() < 3.5;
            let bottom = middle.y - shape.half.y - STREET_FLOOR;
            assert!(
                !is_over_the_lane || bottom < 0. || bottom >= 6.,
                "{shape:?}"
            );
        }
    }
}
