//! The pieces of a lantern tower, by the names of their nodes, and which of them the eye sees.
//!
//! Places are in real metres about the tower's axis, x to the east and z to the south, heights from its
//! sill. Turns are in degrees from the south, clockwise from above. The sizes are those of the city's
//! files, which `aetherfall.worktrees/reports/lantern-towers/way-up/SIZES.md` lists.

use bevy::prelude::*;

use super::super::city_doors;

/// The numbers of the parts of the city that hold a tower, west and east, and of their foot doors.
const PARTS: [&str; 2] = ["50", "58"];
pub(super) const FOOT_DOORS: [u16; 2] = [77, 78];

pub(super) const FLOOR_M: f32 = 9.9;
const RISE_M: f32 = 0.165;
const STEP_THICK_M: f32 = 0.22;
const LANDING_THICK_M: f32 = 0.1;
const FIRST_TURN: f32 = 56.;
const STEP_TURN: f32 = 19.5;
const STRIP_TURN: f32 = 30.;
const RING_M: f32 = 0.33;
const WALL_M: f32 = 1.05;
const STEP_MIDDLE_M: f32 = 0.65;
const WAY_IN: Vec2 = Vec2::new(0., 1.3);
/// Over which step each lamp hangs, and how high its flame is over that step.
const LAMP_STEPS: [u8; 3] = [1, 20, 41];
const FLAME_OVER_STEP_M: f32 = 2.575;
const FLAME_FROM_AXIS_M: f32 = 0.82;

/// What is higher over the feet than this hides the player from an eye behind and above them.
const HEAD_M: f32 = 2.;
/// A floor hides them sooner.
const FLOOR_OVER_FEET_M: f32 = 1.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Side {
    West,
    East,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Piece {
    Outside,
    Terrace,
    TerraceDoor(Side),
    FootDoor,
    WayIn,
    Foot,
    Step(u8),
    Wall { strip: u8, ring: u8 },
    Column { ring: u8 },
    Landing,
    Lamp(usize),
}

/// A piece of the tower with this place in [`PARTS`].
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Part {
    pub(super) tower: usize,
    pub(super) piece: Piece,
}

impl Part {
    pub(super) fn named(name: &str) -> Option<Self> {
        if let Some((id, ..)) = city_doors::panel_name(name) {
            let tower = FOOT_DOORS.iter().position(|&door| door == id)?;
            let piece = Piece::FootDoor;
            return Some(Self { tower, piece });
        }
        let (number, piece) = name.strip_prefix("tower-")?.split_once('-')?;
        let tower = PARTS.iter().position(|&part| part == number)?;
        let piece = Piece::named(piece)?;
        Some(Self { tower, piece })
    }
}

impl Piece {
    fn named(name: &str) -> Option<Self> {
        let piece = match name {
            "outside" => Self::Outside,
            "terrace" => Self::Terrace,
            "terrace-door-west" => Self::TerraceDoor(Side::West),
            "terrace-door-east" => Self::TerraceDoor(Side::East),
            "way-in" | "sill" => Self::WayIn,
            "foot" => Self::Foot,
            "landing" => Self::Landing,
            _ => return Self::numbered(name),
        };
        Some(piece)
    }

    fn numbered(name: &str) -> Option<Self> {
        let (kind, number) = name.split_once('-')?;
        let piece = match kind {
            "step" => Self::Step(number.parse().ok()?),
            "column" => Self::Column {
                ring: number.parse().ok()?,
            },
            "wall" => {
                let (strip, ring) = number.split_once('-')?;
                Self::Wall {
                    strip: strip.parse().ok()?,
                    ring: ring.parse().ok()?,
                }
            }
            "lamp" => {
                let lamp: usize = number.parse().ok()?;
                Self::Lamp(
                    lamp.checked_sub(1)
                        .filter(|&lamp| lamp < LAMP_STEPS.len())?,
                )
            }
            // The bars, the top and the posts of the landing's railing.
            "rail" => Self::Landing,
            _ => return None,
        };
        Some(piece)
    }

    /// Whether the city shows it while both doors are shut. The rest is inside.
    pub(super) fn is_outside(self) -> bool {
        matches!(
            self,
            Self::Outside | Self::Terrace | Self::TerraceDoor(_) | Self::FootDoor
        )
    }

    /// Whether its shadow falls on the city also while the eye looks through it.
    pub(super) fn shades_the_city(self) -> bool {
        self.is_outside() && self != Self::FootDoor
    }
}

/// How the eye sees a tower.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Look {
    /// From outside, both doors shut.
    #[default]
    Shut,
    /// With all its pieces: through an open door, or with the player's own eyes in it.
    Whole,
    /// From behind the player, through its wall.
    CutOpen(Sight),
}

impl Look {
    pub(super) fn shows(&self, piece: Piece) -> bool {
        match self {
            Self::Shut => piece.is_outside(),
            Self::Whole => true,
            Self::CutOpen(sight) => sight.shows(piece),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Sight {
    pub(super) feet: Vec3,
    pub(super) eye: Vec3,
}

impl Sight {
    fn shows(&self, piece: Piece) -> bool {
        match piece {
            Piece::Outside | Piece::TerraceDoor(_) => false,
            Piece::Foot => true,
            Piece::Terrace | Piece::Landing => {
                self.is_low(FLOOR_M - LANDING_THICK_M, FLOOR_OVER_FEET_M)
            }
            Piece::WayIn | Piece::FootDoor => !self.is_before_the_player(WAY_IN),
            Piece::Step(step) => {
                self.is_low(f32::from(step) * RISE_M - STEP_THICK_M, HEAD_M)
                    && !self.hides_who_is_out(place(turn_of(step), STEP_MIDDLE_M))
            }
            Piece::Column { ring } => {
                self.is_low(f32::from(ring) * RING_M, HEAD_M) && !self.hides_who_is_out(Vec2::ZERO)
            }
            Piece::Wall { strip, ring } => self.shows_the_wall(strip, ring),
            Piece::Lamp(lamp) => {
                let step = LAMP_STEPS[lamp];
                let strip = (turn_of(step) / STRIP_TURN).round() as u8 % 12;
                self.shows_the_wall(strip, (flame_height_m(step) / RING_M) as u8)
            }
        }
    }

    fn shows_the_wall(&self, strip: u8, ring: u8) -> bool {
        self.is_low(f32::from(ring) * RING_M, HEAD_M)
            && !self.is_before_the_player(place(f32::from(strip) * STRIP_TURN, WALL_M))
    }

    fn is_low(&self, low_edge_m: f32, over_feet_m: f32) -> bool {
        low_edge_m <= self.feet.y + over_feet_m
    }

    /// Whether it stands on the eye's side of the player.
    fn is_before_the_player(&self, at: Vec2) -> bool {
        (at - self.feet.xz()).dot((self.eye - self.feet).xz()) > 0.
    }

    /// Inside, the stair and the column on the eye's side are below the player's middle or beside
    /// them. From the terrace they stand in the way.
    fn hides_who_is_out(&self, at: Vec2) -> bool {
        !is_inside(self.feet) && self.is_before_the_player(at)
    }
}

/// The tower opens so long before the feet are in its wall. Later, its shut door would press the eye
/// onto the head of whoever goes through.
const OPENS_BEFORE_M: f32 = 0.15;
const SHAFT_M: f32 = 1.2;
const DOORWAY_HALF_M: f32 = 0.6;
const FOOT_SILL_M: f32 = 1.8;
const TERRACE_SILL_M: f32 = 1.49;
const ROOF_M: f32 = 12.;

pub(super) fn is_inside(feet: Vec3) -> bool {
    let is_in_a_doorway = feet.x.abs() < DOORWAY_HALF_M
        && if feet.y < FLOOR_M / 2. {
            (0. ..FOOT_SILL_M + OPENS_BEFORE_M).contains(&feet.z)
        } else {
            (0. ..TERRACE_SILL_M + OPENS_BEFORE_M).contains(&-feet.z)
        };
    (-0.5..ROOF_M).contains(&feet.y) && (feet.xz().length() < SHAFT_M || is_in_a_doorway)
}

pub(super) fn place(turn: f32, from_axis_m: f32) -> Vec2 {
    let (sin, cos) = turn.to_radians().sin_cos();
    from_axis_m * Vec2::new(-sin, cos)
}

pub(super) fn turn_of(step: u8) -> f32 {
    (FIRST_TURN + f32::from(step - 1) * STEP_TURN) % 360.
}

fn flame_height_m(step: u8) -> f32 {
    f32::from(step) * RISE_M + FLAME_OVER_STEP_M
}

pub(super) fn flames() -> [Vec3; 3] {
    LAMP_STEPS.map(|step| {
        let at = place(turn_of(step), FLAME_FROM_AXIS_M);
        Vec3::new(at.x, flame_height_m(step), at.y)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// On the thirtieth step, seen from 5 m behind and above.
    fn on_the_stair() -> Sight {
        let at = place(turn_of(30), STEP_MIDDLE_M);
        let feet = Vec3::new(at.x, 30. * RISE_M, at.y);
        let back = place(turn_of(30) - 90., 4.8);
        let eye = feet + Vec3::new(back.x, 3., back.y);
        Sight { feet, eye }
    }

    fn walls_at(ring: u8) -> impl Iterator<Item = Piece> {
        (0..12).map(move |strip| Piece::Wall { strip, ring })
    }

    /// Fails if a node of the city's files is no longer known as the piece it is.
    #[test]
    fn every_piece_is_known_by_its_name() {
        let east = |piece| Some(Part { tower: 1, piece });
        for (name, part) in [
            ("tower-58-outside", east(Piece::Outside)),
            ("tower-58-terrace", east(Piece::Terrace)),
            (
                "tower-58-terrace-door-west",
                east(Piece::TerraceDoor(Side::West)),
            ),
            ("tower-58-step-07", east(Piece::Step(7))),
            (
                "tower-58-wall-11-02",
                east(Piece::Wall { strip: 11, ring: 2 }),
            ),
            ("tower-58-column-30", east(Piece::Column { ring: 30 })),
            ("tower-58-rail-post-2", east(Piece::Landing)),
            ("tower-58-sill", east(Piece::WayIn)),
            ("tower-58-lamp-3", east(Piece::Lamp(2))),
            ("door-left-near-078", east(Piece::FootDoor)),
            ("door-left-near-076", None),
            ("tower-58-lamp-0", None),
            ("tower-58-lamp-4", None),
            ("tower-dome-07-near", None),
            ("rc-58-east-stair-lantern", None),
        ] {
            assert_eq!(Part::named(name), part, "{name}");
        }
    }

    #[test]
    fn a_shut_tower_shows_nothing_of_its_inside() {
        for piece in [
            Piece::Step(1),
            Piece::Foot,
            Piece::WayIn,
            Piece::Landing,
            Piece::Lamp(0),
        ] {
            assert!(!Look::Shut.shows(piece), "{piece:?}");
            assert!(Look::Whole.shows(piece), "{piece:?}");
        }
        for piece in [Piece::Outside, Piece::Terrace, Piece::FootDoor] {
            assert!(Look::Shut.shows(piece), "{piece:?}");
        }
    }

    #[test]
    fn the_wall_opens_on_the_eyes_side_and_over_the_head() {
        let sight = on_the_stair();
        let at_the_feet = (sight.feet.y / RING_M) as u8;
        let shown = walls_at(at_the_feet).filter(|&wall| sight.shows(wall));
        assert!((4..=9).contains(&shown.count()));
        for wall in walls_at(at_the_feet) {
            let Piece::Wall { strip, .. } = wall else {
                unreachable!()
            };
            let at = place(f32::from(strip) * STRIP_TURN, WALL_M);
            if (at - sight.feet.xz()).dot((sight.eye - sight.feet).xz()) > 0. {
                assert!(!sight.shows(wall), "{wall:?} hides the player");
            }
        }
        assert!(walls_at(at_the_feet + 8).all(|wall| !sight.shows(wall)));
        assert!(!sight.shows(Piece::Outside) && !sight.shows(Piece::Terrace));
    }

    #[test]
    fn the_steps_go_on_to_over_the_head_and_no_farther() {
        let sight = on_the_stair();
        assert!((1..=43).all(|step| sight.shows(Piece::Step(step))));
        assert!((44..=60).all(|step| !sight.shows(Piece::Step(step))));
    }

    #[test]
    fn whoever_is_out_on_the_terrace_has_its_floor_and_no_stair_before_them() {
        // Looking out over the pond, the eye behind the lamp room.
        let feet = Vec3::new(0., FLOOR_M, -1.9);
        let eye = feet + Vec3::new(0., 3., 4.8);
        let sight = Sight { feet, eye };
        assert!(!is_inside(feet));
        assert!(sight.shows(Piece::Terrace) && sight.shows(Piece::Landing));
        assert!(!sight.shows(Piece::Column { ring: 30 }));
        assert!((1..=60).all(|step| !sight.shows(Piece::Step(step))));
    }

    /// Fails if a lamp stays in the air after its wall has gone, or goes before it.
    #[test]
    fn a_lamp_is_shown_exactly_with_the_wall_it_hangs_on() {
        let fields = [(2, 8), (2, 17), (4, 28)];
        for turn in 0..36_u8 {
            for step in [1_u8, 15, 20, 38, 41, 60] {
                let mut sight = on_the_stair();
                sight.feet.y = f32::from(step) * RISE_M;
                let back = place(f32::from(turn) * 10., 4.8);
                sight.eye = sight.feet + Vec3::new(back.x, 3., back.y);
                for (lamp, (strip, ring)) in fields.into_iter().enumerate() {
                    assert_eq!(
                        sight.shows(Piece::Lamp(lamp)),
                        sight.shows(Piece::Wall { strip, ring }),
                        "lamp {lamp}, turn {turn}, step {step}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_tower_is_entered_only_by_its_doors_and_never_from_beside_it() {
        for (x, y, z, inside) in [
            (0., 0., 1.9, true),
            (0., 0., 2., false),
            // Beside the door, where the wall is as near.
            (0.9, 0., 1.8, false),
            (1.8, 0., 0., false),
            (0., 0., -1.8, false),
            (0.6, 5., 0.3, true),
            (0., FLOOR_M, -1.6, true),
            (0., FLOOR_M, -1.7, false),
            (1.6, FLOOR_M, 0., false),
            (0., FLOOR_M, 1.6, false),
            (0., 14., 0., false),
        ] {
            assert_eq!(is_inside(Vec3::new(x, y, z)), inside, "{x} {y} {z}");
        }
    }

    #[test]
    fn every_flame_burns_over_its_step_between_wall_and_column() {
        for flame in flames() {
            assert!((0.5..WALL_M).contains(&flame.xz().length()), "{flame}");
            assert!((2.7..FLOOR_M).contains(&flame.y), "{flame}");
        }
    }
}
