//! What moves on the way under the city, and where: the lift's car, its doors and the leaves of the
//! laboratory's lock. The picture and the solid boxes both follow [`Pose`], so they cannot part.
//!
//! All was measured in the installed city of 30/12/2026, in city units. It stands in the frame of
//! the way: x across, z along from the street to the terrace, 0 in the middle of the car, y from the
//! city's root.

use bevy::prelude::*;

use super::lift::{Landing, Whereabouts};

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
const LANDING_LEAF_HEIGHT: f32 = 3.6;
const GRILLE_HEIGHT: f32 = 3.76;
const CAR_HALF_LENGTH: f32 = 3.719;
const CAR_INSIDE: f32 = 2.668;
const CAR_OUTSIDE: f32 = 2.854;
const CAR_FLOOR_DEPTH: f32 = 0.36;
const CAR_CEILING: f32 = 4.11;
const CAR_TOP: f32 = 4.39;
const LOCK_FROM: f32 = 55.126;
const LOCK_TO: f32 = 55.702;
const LOCK_LEAF_WIDTH: f32 = 2.789;
const LOCK_LEAF_HEIGHT: f32 = 5.92;
const LOCK_LEAF_SLIDES: f32 = 3.022;

/// How near a walker comes before a door opens: 5 real metres, as at the great gate.
const NEAR: f32 = 15.;
/// A body that leans on shut leaves is not between them.
const TOUCHES: f32 = 0.05;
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
}

/// The city's nodes that move, the finely made leaves aside.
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

fn onto_the_way(from_root: Vec3) -> Vec3 {
    turn().inverse() * (from_root - MIDDLE)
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
        let at = MIDDLE + turn() * (self.middle + pose.moved(self.part));
        Transform::from_translation(root + at).with_rotation(turn())
    }
}

/// Every solid box that moves.
pub(super) fn shapes() -> impl Iterator<Item = Shape> {
    car().into_iter().chain(doors()).chain(lock())
}

fn car() -> [Shape; 4] {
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

/// The room that a body takes, in the frame of the way.
#[derive(Clone, Copy, Debug)]
pub(super) struct Room {
    low: Vec3,
    high: Vec3,
}

impl Room {
    /// Of a body of this `radius` that rests on these places, counted from the city's root. A lying
    /// one rests on several.
    pub(super) fn of_a_body(rests_on: impl IntoIterator<Item = Vec3>, radius: f32) -> Option<Self> {
        let around = Vec3::new(radius, 0., radius);
        rests_on
            .into_iter()
            .map(onto_the_way)
            .map(|at| Self {
                low: at - around,
                high: at + around,
            })
            .reduce(|one, other| Self {
                low: one.low.min(other.low),
                high: one.high.max(other.high),
            })
    }

    fn is_on(&self, floor: f32) -> bool {
        self.low.y > floor - UNDER_FLOOR && self.high.y < floor + OVER_FLOOR
    }

    fn is_near_the_line(&self) -> bool {
        self.high.x > -NEAR && self.low.x < NEAR
    }

    /// How far the body begins and ends beyond the car's middle, on a landing's side of it.
    fn beyond_the_middle(&self, landing: Landing) -> (f32, f32) {
        match landing {
            Landing::Street => (-self.high.z, -self.low.z),
            Landing::Laboratory => (self.low.z, self.high.z),
        }
    }

    pub(super) fn whereabouts(&self, pose: &Pose) -> Whereabouts {
        for landing in Landing::BOTH {
            let (from, to) = self.beyond_the_middle(landing);
            if !self.is_on(floor_of(landing)) || to <= LEAVES_FROM + TOUCHES {
                continue;
            }
            let is_at_the_doors = self.high.x > -CAR_OUTSIDE && self.low.x < CAR_OUTSIDE;
            if from < LEAVES_TO - TOUCHES && is_at_the_doors {
                return Whereabouts::InDoorway(landing);
            }
            if from < LEAVES_TO + NEAR && self.is_near_the_line() {
                return Whereabouts::Before(landing);
            }
        }
        if self.is_in_the_car(pose) {
            Whereabouts::InCar
        } else {
            Whereabouts::Away
        }
    }

    fn is_in_the_car(&self, pose: &Pose) -> bool {
        let end = LEAVES_FROM + TOUCHES;
        self.is_on(pose.car_floor())
            && self.low.z >= -end
            && self.high.z <= end
            && self.low.x > -CAR_OUTSIDE
            && self.high.x < CAR_OUTSIDE
    }

    pub(super) fn is_near_the_lock(&self) -> bool {
        self.is_on(floor_of(Landing::Laboratory))
            && self.is_near_the_line()
            && self.high.z > LOCK_FROM - NEAR
            && self.low.z < LOCK_TO + NEAR
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body_at(across: f32, floor: f32, along: f32) -> Room {
        let from_root = MIDDLE + turn() * Vec3::new(across, floor, along);
        Room::of_a_body([from_root], 0.9).expect("a body rests on something")
    }

    #[test]
    fn the_boxes_lie_on_the_models_of_the_installed_city() {
        // The bounds of each part in `parts.json` of the city 2c4e6706, from the root.
        let measured = [
            (
                Part::CarGrille(Landing::Street, Side::West),
                Vec3::new(-60.210, -0.25, 300.563),
                Vec3::new(-58.277, 3.51, 301.303),
            ),
            (
                Part::CarGrille(Landing::Laboratory, Side::East),
                Vec3::new(-60.643, -0.25, 308.057),
                Vec3::new(-58.710, 3.51, 308.797),
            ),
            (
                Part::LockLeaf(Side::West),
                Vec3::new(-79.976, -69.8, 355.963),
                Vec3::new(-77.254, -63.88, 357.267),
            ),
            (
                Part::LockLeaf(Side::East),
                Vec3::new(-77.336, -69.8, 356.863),
                Vec3::new(-74.614, -63.88, 358.106),
            ),
        ];
        for (part, low, high) in measured {
            let shape = shapes().find(|shape| shape.part == part).unwrap();
            let middle = shape.placed(&Pose::AT_REST, Vec3::ZERO).translation;
            let apart = middle.distance(low.midpoint(high));
            // The handles of the lock's leaves reach out of their boxes on one side.
            assert!(apart < 0.12, "{part:?}: {middle} is {apart} off");
        }
    }

    #[test]
    fn every_moving_part_has_a_node_and_a_box() {
        for (name, part) in NODES {
            assert_eq!(part_of(name), Some(part));
            assert!(shapes().any(|shape| shape.part == part), "{name}");
        }
        for shape in shapes() {
            assert!(NODES.iter().any(|(_, part)| *part == shape.part));
        }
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
    fn a_walker_is_told_from_the_hall_to_the_terrace() {
        use {Landing::*, Whereabouts::*};
        let below = Pose {
            car_down: 1.,
            ..Pose::AT_REST
        };
        let (top, bottom) = (floor_of(Street), floor_of(Laboratory));
        for (floor, along, pose, wanted) in [
            (top, -30., Pose::AT_REST, Away),
            (top, -12., Pose::AT_REST, Before(Street)),
            (top, -4., Pose::AT_REST, InDoorway(Street)),
            (top, 0., Pose::AT_REST, InCar),
            (bottom, 0., below, InCar),
            (bottom, 0., Pose::AT_REST, Away),
            (bottom, 4., below, InDoorway(Laboratory)),
            (bottom, 12., below, Before(Laboratory)),
            (bottom, 40., below, Away),
        ] {
            let told = body_at(0., floor, along).whereabouts(&pose);
            assert_eq!(told, wanted, "{along} along at {floor}");
        }
    }

    #[test]
    fn the_street_over_the_passage_does_not_open_the_lock() {
        let (top, bottom) = (floor_of(Landing::Street), floor_of(Landing::Laboratory));
        assert!(body_at(0., bottom, 45.).is_near_the_lock());
        assert!(body_at(0., bottom, 65.).is_near_the_lock());
        assert!(!body_at(0., bottom, 20.).is_near_the_lock());
        assert!(!body_at(0., top, 55.).is_near_the_lock());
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
}
