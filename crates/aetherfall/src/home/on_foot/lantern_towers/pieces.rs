//! The pieces of a lantern tower, by the names of their nodes, and which of them the eye sees.
//!
//! Places are in real metres about the tower's axis, x to the east and z to the south, heights from its
//! sill. Turns are in degrees from the south, clockwise from above. The sizes are those of the city's
//! files, which `aetherfall.worktrees/reports/lantern-towers/way-up/SIZES.md` lists.

use std::array;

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
/// The outside is made in eight panels on each of two storeys, and the lamp room on them is one. Their joints
/// lie in the corners of the eight-sided shaft, so windows and corner pillars stay whole. The
/// middles of their surfaces lie well on either side of these heights.
const PANELS: u8 = 8;
const PANEL_TURN: f32 = 360. / PANELS as f32;
const STOREYS_MEET_M: f32 = 5.;
const LAMP_ROOM_FROM_M: f32 = 9.8;
/// The highest place of each storey.
const STOREY_TOPS_M: [f32; 2] = [4.43, 9.78];
/// A panel opens when its middle comes within 80 degrees of the way to the eye, and closes at 90: no
/// place on the stair has one before the player's head from there on. This is the cosine.
const FACES_THE_EYE: f32 = 0.174;
/// A storey closes only this far over its top, so it does not flicker there.
const OVER_A_STOREY_M: f32 = 0.1;
const WAY_IN: Vec2 = Vec2::new(0., 1.3);
/// From here to the south its side walls and its lintel are about the player.
const WAY_IN_FROM_M: f32 = 0.8;
/// From here on, a stride before it, the piers beside the door go with it for an eye in the tower.
const BEFORE_THE_WAY_IN_M: f32 = 0.5;
/// From this ring up the round wall goes on over the foot door, on the lintel of its passage. This strip has
/// nothing else under it, and its neighbours reach over the door with their nearer halves.
const OVER_THE_FOOT_DOOR_RING: u8 = 6;
const OVER_THE_FOOT_DOOR_STRIP: u8 = 0;
/// An eye in the tower sees whoever is in the foot door if its way to them leaves the door's wall, which begins
/// here, this near to the middle and this low: under the nearer strips, or between them under the lintel.
const DOOR_WALL_FROM_M: f32 = 0.74;
const DOORWAY_CLEAR_M: [Vec2; 2] = [Vec2::new(0.45, 1.93), Vec2::new(0.22, 2.15)];
/// Once open, the door's wall closes only when the way is clear by this much more, so it does not flicker.
const CLEARER_M: f32 = 0.05;
/// From 63 degrees aside on, the panels beside the door come before the player's head. Once open, the wall
/// closes at 60. These are the cosines.
const LOOKS_OUT: f32 = 0.45;
const LOOKS_OUT_AGAIN: f32 = 0.5;
/// Over which step each lamp hangs, and how high its flame is over that step.
const LAMP_STEPS: [u8; 3] = [1, 20, 41];
const FLAME_OVER_STEP_M: f32 = 2.575;
const FLAME_FROM_AXIS_M: f32 = 0.82;

/// What is higher over the feet than this hides the player from an eye behind and above them.
const HEAD_M: f32 = 2.;
/// A floor hides them sooner.
const FLOOR_OVER_FEET_M: f32 = 1.;
/// A step or the column hides the player if its middle is nearer than this to the eye's way to them:
/// half of its own width and half of theirs.
const STEP_BESIDE_M: f32 = 0.7;
const COLUMN_BESIDE_M: f32 = 0.5;
const COLUMN_M: f32 = 0.25;
/// Nearer than this a surface fills the picture, and behind it one sees into the stone.
const EYE_ROOM_M: f32 = 0.05;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Side {
    West,
    East,
}

/// A part of the outside's wall. Side 0 looks south, and they go on clockwise from above.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Panel {
    storey: usize,
    side: u8,
}

impl Panel {
    const WITH_THE_FOOT_DOOR: Self = Self { storey: 0, side: 0 };

    /// The one with the door, and its neighbours.
    fn is_about_the_foot_door(self) -> bool {
        self.side <= 1 || self.side == PANELS - 1
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Piece {
    Outside,
    Panel(Panel),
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
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub(super) struct Part {
    pub(super) tower: usize,
    pub(super) piece: Piece,
    /// From its lowest to its highest place, by its model.
    pub(super) height_m: f32,
}

impl Part {
    pub(super) fn named(name: &str, height_m: f32) -> Option<Self> {
        if let Some((id, ..)) = city_doors::panel_name(name) {
            let tower = FOOT_DOORS.iter().position(|&door| door == id)?;
            let piece = Piece::FootDoor;
            return Some(Self {
                tower,
                piece,
                height_m,
            });
        }
        let (number, piece) = name.strip_prefix("tower-")?.split_once('-')?;
        let tower = PARTS.iter().position(|&part| part == number)?;
        let piece = Piece::named(piece)?;
        Some(Self {
            tower,
            piece,
            height_m,
        })
    }
}

impl Piece {
    fn named(name: &str) -> Option<Self> {
        let piece = match name {
            "outside" => Self::Outside,
            "terrace" => Self::Terrace,
            "terrace-door-west" => Self::TerraceDoor(Side::West),
            "terrace-door-east" => Self::TerraceDoor(Side::East),
            "way-in" => Self::WayIn,
            "foot" | "sill" => Self::Foot,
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

    /// What a surface of the outside belongs to, by its middle.
    pub(super) fn of_the_outside(middle: Vec3) -> Self {
        if middle.y > LAMP_ROOM_FROM_M {
            return Self::Outside;
        }
        let turn = (-middle.x).atan2(middle.z).to_degrees().rem_euclid(360.);
        Self::Panel(Panel {
            storey: usize::from(middle.y > STOREYS_MEET_M),
            side: (turn / PANEL_TURN).round() as u8 % PANELS,
        })
    }

    /// Whether the city shows it while both doors are shut. The rest is inside.
    pub(super) fn is_outside(self) -> bool {
        matches!(
            self,
            Self::Outside | Self::Panel(_) | Self::Terrace | Self::TerraceDoor(_) | Self::FootDoor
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
    pub(super) fn shows(&self, part: &Part) -> bool {
        match self {
            Self::Shut => part.piece.is_outside(),
            Self::Whole => true,
            Self::CutOpen(sight) => sight.shows(part),
        }
    }

    pub(super) fn opened(&self) -> Opened {
        match self {
            Self::Shut | Self::Whole => Opened::default(),
            Self::CutOpen(sight) => sight.opened,
        }
    }
}

/// The panels of the outside that the eye looks through, by storey and side.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Opened([[bool; PANELS as usize]; 2]);

impl Opened {
    fn has(self, Panel { storey, side }: Panel) -> bool {
        self.0[storey][usize::from(side)]
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Sight {
    pub(super) feet: Vec3,
    /// The player's own eyes, where the eye behind them looks.
    pub(super) head: Vec3,
    pub(super) eye: Vec3,
    opened: Opened,
}

impl Sight {
    /// `before` is what was open in the last picture.
    pub(super) fn new([feet, head, eye]: [Vec3; 3], before: Opened) -> Self {
        let mut sight = Self {
            feet,
            head,
            eye,
            opened: before,
        };
        sight.opened = Opened(array::from_fn(|storey| {
            array::from_fn(|side| {
                sight.looks_through(Panel {
                    storey,
                    side: side as u8,
                })
            })
        }));
        sight
    }

    /// Whether the eye needs this panel open. What is open stays so a little longer. The floor under the
    /// feet stops the eye, so it never looks through a storey below them.
    fn looks_through(&self, panel: Panel) -> bool {
        let Panel { storey, side } = panel;
        let [over_m, faces] = if self.opened.has(panel) {
            [OVER_A_STOREY_M, 0.]
        } else {
            [0., FACES_THE_EYE]
        };
        if self.feet.y >= STOREY_TOPS_M[storey] + over_m {
            return false;
        }
        if !is_inside(self.feet) {
            return true;
        }
        if panel.is_about_the_foot_door() && self.is_in_the_way_in() {
            return !self.sees_the_player_in_the_foot_door();
        }
        let to_the_eye = (self.eye - self.feet).xz().normalize_or_zero();
        place(f32::from(side) * PANEL_TURN, 1.).dot(to_the_eye) > faces
    }

    pub(super) fn shows(&self, part: &Part) -> bool {
        match part.piece {
            Piece::Outside | Piece::TerraceDoor(_) => false,
            Piece::Panel(panel) => !self.opened.has(panel),
            Piece::Foot => true,
            Piece::Terrace | Piece::Landing => {
                self.is_low(FLOOR_M - LANDING_THICK_M, FLOOR_OVER_FEET_M)
                    && (self.stands_on_the_terrace()
                        || self.head.y.min(self.eye.y) > FLOOR_M + EYE_ROOM_M)
            }
            Piece::WayIn | Piece::FootDoor => self.has_the_foot_doors_wall(),
            Piece::Step(step) => {
                let at = place(turn_of(step), STEP_MIDDLE_M);
                let top_m = f32::from(step) * RISE_M;
                self.is_low(top_m - STEP_THICK_M, HEAD_M)
                    && !self.stands_in_the_step(step)
                    && !self.hides_who_is_out(at)
                    && !self.hides_the_player(at, STEP_BESIDE_M, top_m)
            }
            Piece::Column { ring } => {
                let low_edge_m = f32::from(ring) * RING_M;
                self.is_low(low_edge_m, HEAD_M)
                    && !self.stands_in_the_column(low_edge_m, part.height_m)
                    && !self.hides_who_is_out(Vec2::ZERO)
                    && !self.hides_the_player(
                        Vec2::ZERO,
                        COLUMN_BESIDE_M,
                        low_edge_m + part.height_m,
                    )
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
            && if self.goes_with_the_foot_door(strip, ring) {
                self.has_the_foot_doors_wall()
            } else {
                !self.is_before_the_player(place(f32::from(strip) * STRIP_TURN, WALL_M))
            }
    }

    /// The strip over the foot door always goes with the passage that carries it. Its neighbours reach over the
    /// door, so they do while the player is in it. To an eye in the tower their piers do too, or one of them
    /// would stand alone.
    fn goes_with_the_foot_door(&self, strip: u8, ring: u8) -> bool {
        let is_beside_the_door = matches!(strip, 1 | 11);
        let looks_out = self.is_at_the_foot_from(BEFORE_THE_WAY_IN_M) && self.eye.z < self.feet.z;
        strip == OVER_THE_FOOT_DOOR_STRIP
            || is_beside_the_door
                && (looks_out || ring >= OVER_THE_FOOT_DOOR_RING && self.is_in_the_way_in())
    }

    /// Whether the wall round the foot door is drawn.
    fn has_the_foot_doors_wall(&self) -> bool {
        if self.is_in_the_way_in() {
            !self.opened.has(Panel::WITH_THE_FOOT_DOOR)
        } else {
            !self.is_before_the_player(WAY_IN)
        }
    }

    /// Whether an eye in the tower sees the player's head through the opening of the foot door's wall.
    fn sees_the_player_in_the_foot_door(&self) -> bool {
        let [room_m, looks_out] = if self.opened.has(Panel::WITH_THE_FOOT_DOOR) {
            [CLEARER_M, LOOKS_OUT_AGAIN]
        } else {
            [0., LOOKS_OUT]
        };
        let out_m = self.head.z - self.eye.z;
        if out_m <= looks_out * self.head.xz().distance(self.eye.xz()) {
            return false;
        }
        let share = ((self.head.z - DOOR_WALL_FROM_M) / out_m).clamp(0., 1.);
        let leaves = self.head.lerp(self.eye, share);
        DOORWAY_CLEAR_M
            .iter()
            .any(|clear| leaves.x.abs() + room_m < clear.x && leaves.y + room_m < clear.y)
    }

    fn is_low(&self, low_edge_m: f32, over_feet_m: f32) -> bool {
        low_edge_m <= self.feet.y + over_feet_m
    }

    /// Whether it stands on the eye's side of the player.
    fn is_before_the_player(&self, at: Vec2) -> bool {
        (at - self.feet.xz()).dot((self.eye - self.feet).xz()) > 0.
    }

    /// A steep look up puts the eye as low as the steps beside the player.
    fn stands_in_the_step(&self, step: u8) -> bool {
        let from_axis_m = self.eye.xz().length();
        let turn = (-self.eye.x).atan2(self.eye.z).to_degrees();
        let past_its_edge = (turn - turn_of(step) + 180.).rem_euclid(360.) - 180.;
        let room = (EYE_ROOM_M / from_axis_m.max(EYE_ROOM_M)).to_degrees();
        let top_m = f32::from(step) * RISE_M;
        from_axis_m < WALL_M + EYE_ROOM_M
            && (-room..STEP_TURN + room).contains(&past_its_edge)
            && self.is_at_the_height_of(top_m - STEP_THICK_M, top_m)
    }

    fn stands_in_the_column(&self, low_edge_m: f32, height_m: f32) -> bool {
        self.eye.xz().length() < COLUMN_M + EYE_ROOM_M
            && self.is_at_the_height_of(low_edge_m, low_edge_m + height_m)
    }

    fn is_at_the_height_of(&self, low_m: f32, top_m: f32) -> bool {
        (low_m - EYE_ROOM_M..top_m + EYE_ROOM_M).contains(&self.eye.y)
    }

    fn is_in_the_way_in(&self) -> bool {
        self.is_at_the_foot_from(WAY_IN_FROM_M)
    }

    /// Whether the feet are this far to the south, and lower than the wall over the foot door.
    fn is_at_the_foot_from(&self, south_m: f32) -> bool {
        self.feet.y < f32::from(OVER_THE_FOOT_DOOR_RING) * RING_M && self.feet.z > south_m
    }

    fn stands_on_the_terrace(&self) -> bool {
        self.feet.y > FLOOR_M - RISE_M / 2.
    }

    /// Whether it rises from below into the eye's view of the player from the middle up.
    fn hides_the_player(&self, at: Vec2, beside_m: f32, top_m: f32) -> bool {
        let back = (self.eye - self.feet).xz();
        let length = back.length();
        if length == 0. {
            return false;
        }
        let from_the_player = at - self.feet.xz();
        let behind_m = from_the_player.dot(back / length);
        let aside_m = from_the_player.perp_dot(back / length).abs();
        let middle_m = self.feet.y.midpoint(self.head.y);
        let view_m = middle_m.lerp(self.eye.y, (behind_m / length).min(1.));
        behind_m > 0. && aside_m < beside_m && top_m > view_m
    }

    /// From the terrace all of the stair and the column on the eye's side stands in the way.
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
pub(super) fn on_the_step(step: u8, from_axis_m: f32) -> Vec3 {
    let at = place(turn_of(step) + STEP_TURN / 2., from_axis_m);
    Vec3::new(at.x, f32::from(step) * RISE_M, at.y)
}

#[cfg(test)]
impl Sight {
    /// An eye 5 m behind, which looks up by `up` degrees. `back` is the turn of the way to it. The floor
    /// under the feet stops it.
    pub(super) fn from_behind(feet: Vec3, eyes_m: f32, back: f32, up: f32) -> Self {
        Self::from_so_far_behind(5., feet, eyes_m, back, up)
    }

    fn from_so_far_behind(arm_m: f32, feet: Vec3, eyes_m: f32, back: f32, up: f32) -> Self {
        let head = feet + Vec3::Y * eyes_m;
        let (sin, cos) = up.to_radians().sin_cos();
        let level = place(back, arm_m * cos);
        let way = Vec3::new(level.x, 0.15 - arm_m * sin, level.y);
        let free = if way.y < 0. {
            ((eyes_m - 0.12) / -way.y).min(1.)
        } else {
            1.
        };
        let eye = head + way * free;
        Self::new([feet, head, eye], Opened::default())
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// How high somebody's eyes are over their feet.
    pub(in super::super) const STANDING_M: f32 = 1.62;
    pub(in super::super) const CROUCHED_M: f32 = 1.28;
    /// So far up, in degrees, the walk's eye can look from 5 m behind.
    const FARTHEST_UP: f32 = 47.6;
    /// How far a reaching jump lifts the feet (`data/home/walk_trial.ron`).
    const HIGHEST_JUMP_M: f32 = 0.84;

    fn part(piece: Piece) -> Part {
        Part {
            tower: 0,
            piece,
            height_m: height_m(piece),
        }
    }

    /// The column ends with one tall piece, which holds the rail of the landing.
    fn height_m(piece: Piece) -> f32 {
        if piece == (Piece::Column { ring: 30 }) {
            1.
        } else {
            RING_M
        }
    }

    /// On the thirtieth step, seen from 5 m behind and above.
    fn on_the_stair() -> Sight {
        let at = place(turn_of(30), STEP_MIDDLE_M);
        let feet = Vec3::new(at.x, 30. * RISE_M, at.y);
        let back = place(turn_of(30) - 90., 4.8);
        let eye = feet + Vec3::new(back.x, 3., back.y);
        let head = feet + Vec3::Y * STANDING_M;
        Sight::new([feet, head, eye], Opened::default())
    }

    fn walls_at(ring: u8) -> impl Iterator<Item = Piece> {
        (0..12).map(move |strip| Piece::Wall { strip, ring })
    }

    /// Fails if a node of the city's files is no longer known as the piece it is.
    #[test]
    fn every_piece_is_known_by_its_name() {
        let east = |piece| {
            Some(Part {
                tower: 1,
                piece,
                height_m: 0.3,
            })
        };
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
            ("tower-58-way-in", east(Piece::WayIn)),
            ("tower-58-sill", east(Piece::Foot)),
            ("tower-58-lamp-3", east(Piece::Lamp(2))),
            ("door-left-near-078", east(Piece::FootDoor)),
            ("door-left-near-076", None),
            ("tower-58-lamp-0", None),
            ("tower-58-lamp-4", None),
            ("tower-dome-07-near", None),
            ("rc-58-east-stair-lantern", None),
        ] {
            assert_eq!(Part::named(name, 0.3), part, "{name}");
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
            assert!(!Look::Shut.shows(&part(piece)), "{piece:?}");
            assert!(Look::Whole.shows(&part(piece)), "{piece:?}");
        }
        for piece in [Piece::Outside, Piece::Terrace, Piece::FootDoor] {
            assert!(Look::Shut.shows(&part(piece)), "{piece:?}");
        }
    }

    #[test]
    fn the_wall_opens_on_the_eyes_side_and_over_the_head() {
        let sight = on_the_stair();
        let at_the_feet = (sight.feet.y / RING_M) as u8;
        let shown = walls_at(at_the_feet).filter(|&wall| sight.shows(&part(wall)));
        assert!((4..=9).contains(&shown.count()));
        for wall in walls_at(at_the_feet) {
            let Piece::Wall { strip, .. } = wall else {
                unreachable!()
            };
            let at = place(f32::from(strip) * STRIP_TURN, WALL_M);
            if (at - sight.feet.xz()).dot((sight.eye - sight.feet).xz()) > 0. {
                assert!(!sight.shows(&part(wall)), "{wall:?} hides the player");
            }
        }
        assert!(walls_at(at_the_feet + 8).all(|wall| !sight.shows(&part(wall))));
        assert!(!sight.shows(&part(Piece::Outside)) && !sight.shows(&part(Piece::Terrace)));
    }

    pub(in super::super) fn panels() -> impl Iterator<Item = Panel> {
        (0..2).flat_map(|storey| (0..PANELS).map(move |side| Panel { storey, side }))
    }

    /// The storeys' panels that are drawn, the lower storey first.
    fn drawn(sight: &Sight) -> [Vec<u8>; 2] {
        [0, 1].map(|storey| {
            panels()
                .filter(|panel| panel.storey == storey)
                .filter(|&panel| sight.shows(&part(Piece::Panel(panel))))
                .map(|panel| panel.side)
                .collect()
        })
    }

    /// Fails if a surface of the city's files is taken for another part of the outside.
    #[test]
    fn a_surface_of_the_outside_is_known_by_its_place() {
        let panel = |storey, side| Piece::Panel(Panel { storey, side });
        for (turn, from_axis_m, height_m, piece) in [
            (0., 1.74, 1.82, panel(0, 0)),
            (90., 2.08, -0.01, panel(0, 2)),
            (135., 2.1, 1.9, panel(0, 3)),
            (182., 1.8, 4.04, panel(0, 4)),
            (358., 1.28, 6.68, panel(1, 0)),
            (270., 1.4, 7.03, panel(1, 6)),
            (316., 1.5, 7.03, panel(1, 7)),
            (270., 0.2, 9.84, Piece::Outside),
            (0., 0., 13., Piece::Outside),
        ] {
            let at = place(turn, from_axis_m);
            let middle = Vec3::new(at.x, height_m, at.y);
            assert_eq!(Piece::of_the_outside(middle), piece, "{turn} {height_m}");
        }
    }

    #[test]
    fn the_far_side_of_the_outside_stays_and_the_near_side_opens() {
        for back in 0..36_u16 {
            let back = f32::from(back) * 10.;
            let sight = on_step(10, STANDING_M, back, -15.);
            for panel in panels() {
                let aside =
                    (f32::from(panel.side) * PANEL_TURN - back + 180.).rem_euclid(360.) - 180.;
                let is_drawn = sight.shows(&part(Piece::Panel(panel)));
                assert_eq!(is_drawn, aside.abs() >= 80., "{panel:?}, back {back}");
            }
        }
    }

    /// Fails if the walls flicker while the camera stands where a panel opens.
    #[test]
    fn a_camera_that_trembles_changes_the_outside_once_at_most() {
        for back in 0..72_u16 {
            let back = f32::from(back) * 5.;
            let mut opened = Opened::default();
            let mut changes = 0;
            for picture in 0..20_u8 {
                let trembles = if picture.is_multiple_of(2) { 2. } else { -2. };
                let Sight {
                    feet, head, eye, ..
                } = on_step(10, STANDING_M, back + trembles, -15.);
                let now = Sight::new([feet, head, eye], opened).opened;
                changes += u8::from(picture > 0 && now != opened);
                opened = now;
            }
            assert!(changes <= 1, "{changes} changes, back {back}");
        }
    }

    #[test]
    fn a_storey_under_the_player_stands_whole() {
        let all: Vec<_> = (0..PANELS).collect();
        let far = vec![3, 4, 5, 6, 7];
        for (step, up, [lower, upper]) in [
            (10, -15., [&far, &far]),
            (30, -15., [&all, &far]),
            (30, FARTHEST_UP, [&all, &far]),
        ] {
            let sight = on_step(step, STANDING_M, 45., up);
            assert_eq!(drawn(&sight), [lower.clone(), upper.clone()], "{step} {up}");
        }
        let feet = Vec3::new(0., FLOOR_M, -1.9);
        let sight = Sight::from_behind(feet, STANDING_M, 180., -15.);
        assert_eq!(drawn(&sight), [all.clone(), all]);
    }

    /// Fails if a storey blinks while the feet are about its top, or stays open under whoever is on the terrace.
    #[test]
    fn a_storey_closes_a_little_over_its_top() {
        for (storey, top_m) in STOREY_TOPS_M.into_iter().enumerate() {
            let at = place(0., STEP_MIDDLE_M);
            let open_from = |feet_m: f32, opened| {
                let feet = Vec3::new(at.x, feet_m, at.y);
                let Sight { head, eye, .. } = Sight::from_behind(feet, STANDING_M, 0., -15.);
                Sight::new([feet, head, eye], opened).opened
            };
            let front = Panel { storey, side: 0 };
            let below = open_from(top_m - 0.02, Opened::default());
            assert!(below.has(front));
            assert!(open_from(top_m + 0.02, below).has(front));
            assert!(!open_from(top_m + 0.02, Opened::default()).has(front));
            assert!(!open_from(top_m + OVER_A_STOREY_M + 0.01, below).has(front));
        }
        let feet = Vec3::new(0., FLOOR_M, -1.9);
        let Sight { head, eye, .. } = Sight::from_behind(feet, STANDING_M, 180., -15.);
        let all_open = Opened([[true; PANELS as usize]; 2]);
        let closed = Sight::new([feet, head, eye], all_open).opened;
        assert_eq!(closed, Opened::default());
    }

    /// Fails if the door's own wall hides somebody in it from an eye beside or before them.
    #[test]
    fn the_wall_round_the_foot_door_is_open_to_an_eye_beside_whoever_is_in_it() {
        for back in (-120..=120_i16).step_by(15) {
            let feet = Vec3::new(0., 0., 1.6);
            let sight = Sight::from_behind(feet, STANDING_M, f32::from(back), -15.);
            let about_the_door = [PANELS - 1, 0, 1];
            for side in drawn(&sight).concat() {
                assert!(!about_the_door.contains(&side), "side {side}, back {back}");
            }
        }
    }

    /// The wall round the foot door as high as the player's head, with the arch and the leaves.
    fn round_the_foot_door() -> impl Iterator<Item = Piece> {
        let panels = [PANELS - 1, 0, 1].map(|side| Piece::Panel(Panel { storey: 0, side }));
        let piers = [11, 1].into_iter().flat_map(|strip| {
            (0..OVER_THE_FOOT_DOOR_RING).map(move |ring| Piece::Wall { strip, ring })
        });
        let over_it = [11, 0, 1].map(|strip| Piece::Wall {
            strip,
            ring: OVER_THE_FOOT_DOOR_RING,
        });
        [Piece::WayIn, Piece::FootDoor]
            .into_iter()
            .chain(panels)
            .chain(piers)
            .chain(over_it)
    }

    /// Fails if somebody who goes out at the foot has open water round them in the place of the door's wall.
    #[test]
    fn the_wall_round_the_foot_door_stands_while_the_eye_looks_out_through_it() {
        for z in (0..29_u8).map(|z| 0.5 + 0.05 * f32::from(z)) {
            for (aside, up) in [(0., -20.), (0., -15.), (0., 0.), (20., -10.), (-20., -10.)] {
                let feet = Vec3::new(0., 0., z);
                let sight = Sight::from_behind(feet, STANDING_M, 180. + aside, up);
                for piece in round_the_foot_door() {
                    let is_drawn = sight.shows(&part(piece));
                    assert!(is_drawn, "{piece:?}, {z} m out, {aside} aside, {up} up");
                }
            }
        }
    }

    /// Fails if a part of the door's wall stands or goes without the rest while the player is in the door.
    #[test]
    fn the_wall_round_the_foot_door_stands_or_goes_as_one() {
        for feet in (0..22_u8).flat_map(|z| {
            let z = 0.85 + 0.05 * f32::from(z);
            [0., HIGHEST_JUMP_M].map(|up| Vec3::new(0., up, z))
        }) {
            for back in (0..360_u16).step_by(5) {
                let sight = Sight::from_behind(feet, STANDING_M, f32::from(back), -15.);
                let is_drawn = sight.shows(&part(Piece::WayIn));
                let panels = [PANELS - 1, 0, 1].map(|side| Piece::Panel(Panel { storey: 0, side }));
                let over_it = [11, 0, 1].map(|strip| Piece::Wall {
                    strip,
                    ring: OVER_THE_FOOT_DOOR_RING,
                });
                for piece in panels.into_iter().chain(over_it) {
                    let has_piece = sight.shows(&part(piece));
                    assert_eq!(has_piece, is_drawn, "{piece:?}, feet {feet}, back {back}");
                }
            }
        }
    }

    /// Fails if one narrow pillar of the door's wall stands alone in the water.
    #[test]
    fn no_pillar_of_the_foot_doors_wall_stands_without_the_rest() {
        for z in (0..22_u8).map(|z| 0.85 + 0.05 * f32::from(z)) {
            for back in (95..=265_u16).step_by(5) {
                let feet = Vec3::new(0., 0., z);
                let sight = Sight::from_behind(feet, STANDING_M, f32::from(back), -15.);
                let is_drawn = sight.shows(&part(Piece::WayIn));
                for strip in [11, 1] {
                    let pillar = Piece::Wall { strip, ring: 2 };
                    let has_pillar = sight.shows(&part(pillar));
                    assert_eq!(has_pillar, is_drawn, "{pillar:?}, {z} m out, back {back}");
                }
            }
        }
    }

    /// Whether the stone round the foot door's opening is at this place.
    fn is_in_the_stone_round_the_foot_door(at: Vec3) -> bool {
        let is_in_the_passage =
            (0.84..1.8).contains(&at.z) && (at.x.abs() > 0.56 || at.y > 2.2) && at.x.abs() < 0.65;
        let [turn, from_axis_m, height_m] = round_the_axis(at);
        let past_the_middle = turn.min(360. - turn);
        let is_in_the_round_wall = (WALL_M..1.138).contains(&from_axis_m)
            && (past_the_middle < 45. && height_m > 2.2
                || (15. ..45.).contains(&past_the_middle) && height_m > 1.98
                || (32. ..45.).contains(&past_the_middle));
        is_in_the_passage || is_in_the_round_wall
    }

    /// Fails if the wall that stays drawn for the eye comes before the player's head.
    #[test]
    fn the_wall_round_the_foot_door_never_stands_before_the_head_of_whoever_is_in_it() {
        let mut drawn = 0;
        for (x, z) in [-0.25, 0., 0.25]
            .into_iter()
            .flat_map(|x| (0..22_u8).map(move |z| (x, 0.85 + 0.05 * f32::from(z))))
        {
            for (back, up) in
                (0..180_u16).flat_map(|back| [-60., -30., -15., 0.].map(|up| (back * 2, up)))
            {
                let feet = Vec3::new(x, 0., z);
                let sight = Sight::from_behind(feet, STANDING_M, f32::from(back), up);
                if !sight.shows(&part(Piece::WayIn)) {
                    continue;
                }
                drawn += 1;
                for share in 0..=200_u8 {
                    let at = sight.head.lerp(sight.eye, f32::from(share) / 200.);
                    assert!(
                        !is_in_the_stone_round_the_foot_door(at),
                        "stone at {at}, feet {feet}, back {back}, {up} up"
                    );
                }
            }
        }
        assert!(drawn > 0, "the wall was never drawn");
    }

    /// Fails if the door's wall flickers while the camera stands where it opens.
    #[test]
    fn a_camera_that_trembles_changes_the_foot_doors_wall_once_at_most() {
        for (z, back) in [0.9, 1., 1.4, 1.8]
            .into_iter()
            .flat_map(|z| (90..=270_u16).map(move |back| (z, back)))
        {
            let mut opened = Opened::default();
            let mut changes = 0;
            for picture in 0..20_u8 {
                let trembles = if picture.is_multiple_of(2) { 0.5 } else { -0.5 };
                let feet = Vec3::new(0., 0., z);
                let Sight { head, eye, .. } =
                    Sight::from_behind(feet, STANDING_M, f32::from(back) + trembles, -15.);
                let now = Sight::new([feet, head, eye], opened).opened;
                changes += u8::from(picture > 0 && now != opened);
                opened = now;
            }
            assert!(changes <= 1, "{changes} changes, {z} m out, back {back}");
        }
    }

    /// Fails if a strip of the round wall hangs in the air over the door once the passage that carries it is gone.
    #[test]
    fn the_wall_over_the_foot_door_goes_with_the_passage_under_it() {
        for (x, z) in [-0.25, 0., 0.25]
            .into_iter()
            .flat_map(|x| (0..30_u8).map(move |z| (x, 0.5 + 0.05 * f32::from(z))))
        {
            for back in (0..360_u16).step_by(5) {
                let feet = Vec3::new(x, 0., z);
                let sight = Sight::from_behind(feet, STANDING_M, f32::from(back), -15.);
                if sight.shows(&part(Piece::WayIn)) {
                    let wall = Piece::Wall { strip: 0, ring: 6 };
                    assert!(sight.shows(&part(wall)), "gone at {feet}, back {back}");
                    continue;
                }
                let over_the_door: &[u8] = if sight.is_in_the_way_in() {
                    &[11, 0, 1]
                } else {
                    &[0]
                };
                for &strip in over_the_door {
                    let wall = Piece::Wall { strip, ring: 6 };
                    assert!(!sight.shows(&part(wall)), "{wall:?} at {feet}, back {back}");
                }
            }
        }
    }

    /// Fails if the tower is open behind somebody who climbs past over the foot door, as if they stood in it.
    #[test]
    fn the_wall_stands_behind_whoever_climbs_past_over_the_foot_door() {
        for step in [16, 17] {
            let feet = on_the_step(step, 0.85);
            let sight = Sight::from_behind(feet, STANDING_M, 180., -15.);
            for strip in [11, 0, 1] {
                let wall = Piece::Wall { strip, ring: 8 };
                assert!(sight.shows(&part(wall)), "{wall:?}, step {step}");
            }
            for side in [PANELS - 1, 0, 1] {
                let panel = Piece::Panel(Panel { storey: 0, side });
                assert!(sight.shows(&part(panel)), "{panel:?}, step {step}");
            }
        }
    }

    /// The piers beside the door stand on the ground, so they stay as they were.
    #[test]
    fn the_wall_beside_the_foot_door_stands_while_the_player_is_in_it() {
        let sight = Sight::from_behind(Vec3::new(0., 0., 1.6), STANDING_M, 0., -15.);
        for strip in [11, 1] {
            for ring in 0..6 {
                let wall = Piece::Wall { strip, ring };
                assert!(sight.shows(&part(wall)), "{wall:?}");
            }
        }
    }

    /// The eye goes on through the tower for a while after the player has left it.
    #[test]
    fn nothing_of_the_outside_stands_before_somebody_who_has_gone_out_at_the_foot() {
        let feet = Vec3::new(0., 0., 2.5);
        let sight = Sight::from_behind(feet, STANDING_M, 180., -15.);
        assert!(drawn(&sight).iter().all(Vec::is_empty));
    }

    #[test]
    fn the_steps_go_on_to_over_the_head_and_no_farther() {
        let sight = on_the_stair();
        assert!((1..=43).all(|step| sight.shows(&part(Piece::Step(step)))));
        assert!((44..=60).all(|step| !sight.shows(&part(Piece::Step(step)))));
    }

    #[test]
    fn whoever_is_out_on_the_terrace_has_its_floor_and_no_stair_before_them() {
        // Looking out over the pond, the eye behind the lamp room.
        let feet = Vec3::new(0., FLOOR_M, -1.9);
        let eye = feet + Vec3::new(0., 3., 4.8);
        let head = feet + Vec3::Y * STANDING_M;
        let sight = Sight::new([feet, head, eye], Opened::default());
        assert!(!is_inside(feet));
        assert!(sight.shows(&part(Piece::Terrace)) && sight.shows(&part(Piece::Landing)));
        assert!(!sight.shows(&part(Piece::Column { ring: 30 })));
        assert!((1..=60).all(|step| !sight.shows(&part(Piece::Step(step)))));
    }

    fn on_step(step: u8, eyes_m: f32, back: f32, up: f32) -> Sight {
        Sight::from_behind(on_the_step(step, STEP_MIDDLE_M), eyes_m, back, up)
    }

    /// Whether this place, given as its turn, distance from the axis and height, is in the stone.
    fn is_in(piece: Piece, [turn, from_axis_m, height_m]: [f32; 3]) -> bool {
        match piece {
            Piece::Step(step) => {
                let top_m = f32::from(step) * RISE_M;
                (0.25..WALL_M).contains(&from_axis_m)
                    && (turn - turn_of(step)).rem_euclid(360.) < STEP_TURN
                    && (top_m - STEP_THICK_M..top_m).contains(&height_m)
            }
            Piece::Column { ring } => {
                let low_edge_m = f32::from(ring) * RING_M;
                let top_m = low_edge_m + self::height_m(piece);
                from_axis_m < COLUMN_M && (low_edge_m..top_m).contains(&height_m)
            }
            Piece::Landing | Piece::Terrace => {
                let is_over_it = if piece == Piece::Landing {
                    (0.25..1.18).contains(&from_axis_m) && (146. ..214.).contains(&turn)
                } else {
                    (1.18..2.31).contains(&from_axis_m)
                };
                is_over_it && (FLOOR_M - LANDING_THICK_M..FLOOR_M).contains(&height_m)
            }
            _ => unreachable!("only what one walks on, and the column"),
        }
    }

    /// Whether the stone is within a cube about the place that reaches this far to each side.
    fn is_within(reach_m: f32, piece: Piece, at: Vec3) -> bool {
        let steps = [-reach_m, 0., reach_m];
        steps.into_iter().any(|x| {
            steps.into_iter().any(|y| {
                steps
                    .into_iter()
                    .any(|z| is_in(piece, round_the_axis(at + Vec3::new(x, y, z))))
            })
        })
    }

    /// Its turn, distance from the axis and height.
    fn round_the_axis(at: Vec3) -> [f32; 3] {
        let turn = (-at.x).atan2(at.z).to_degrees().rem_euclid(360.);
        [turn, at.xz().length(), at.y]
    }

    /// Fails if a steep look up fills the picture with the inside of a step.
    #[test]
    fn a_step_that_holds_the_eye_is_not_drawn() {
        let steps: Vec<_> = (1..=60).map(Piece::Step).collect();
        assert_none_holds_the_eye(&steps, STEP_MIDDLE_M);
    }

    /// Fails if a steep look up fills the picture with the inside of the column.
    #[test]
    fn a_ring_of_the_column_that_holds_the_eye_is_not_drawn() {
        let rings: Vec<_> = (0..=30).map(|ring| Piece::Column { ring }).collect();
        assert_none_holds_the_eye(&rings, 0.5);
    }

    /// Fails if the eye, just over the terrace, looks along its stones from as near as their joints.
    #[test]
    fn the_terrace_is_drawn_only_once_the_eye_has_room_over_it() {
        let feet = on_the_step(58, STEP_MIDDLE_M);
        let head = feet + Vec3::Y * STANDING_M;
        for (over_it_m, is_drawn) in [(-0.02, false), (0.04, false), (0.1, true)] {
            let eye = Vec3::new(0., FLOOR_M + over_it_m, -1.5);
            let sight = Sight::new([feet, head, eye], Opened::default());
            for piece in [Piece::Terrace, Piece::Landing] {
                assert_eq!(sight.shows(&part(piece)), is_drawn, "{piece:?} {over_it_m}");
            }
        }
    }

    /// Looks up and down from every step, this far from the axis, with the eye near the player.
    fn assert_none_holds_the_eye(pieces: &[Piece], feet_from_axis_m: f32) {
        let mut found = 0;
        for step in 1..=60_u8 {
            let feet = on_the_step(step, feet_from_axis_m);
            for (back, up) in
                (0..36_u8).flat_map(|back| [-60., 0., 30., 50., 70.].map(|up| (back, up)))
            {
                for arm_m in [0.8, 1.6, 3.] {
                    let back = f32::from(back) * 10.;
                    let sight = Sight::from_so_far_behind(arm_m, feet, STANDING_M, back, up);
                    for &piece in pieces {
                        if is_within(0.035, piece, sight.eye) {
                            found += 1;
                            assert!(
                                !sight.shows(&part(piece)),
                                "{piece:?} from {step}, {arm_m} m behind, back {back}, {up} up"
                            );
                        }
                    }
                }
            }
        }
        assert!(found > 0, "no eye stood in anything");
    }

    /// Fails if the eye sees stone in the place of somebody on the stair, wherever it looks from.
    #[test]
    fn nothing_that_is_drawn_stands_between_the_eye_and_the_players_head() {
        let steps = (1..=60).map(Piece::Step);
        let rings = (0..=30).map(|ring| Piece::Column { ring });
        let pieces: Vec<_> = steps
            .chain(rings)
            .chain([Piece::Landing, Piece::Terrace])
            .collect();
        for step in 1..=60_u8 {
            for (back, up) in (0..18_u8).flat_map(|back| (0..=9_u8).map(move |up| (back, up))) {
                for eyes_m in [STANDING_M, CROUCHED_M] {
                    let back = f32::from(back) * 20.;
                    let up = (f32::from(up) * 12. - 60.).min(FARTHEST_UP);
                    let sight = on_step(step, eyes_m, back, up);
                    let shown: Vec<_> = pieces
                        .iter()
                        .filter(|&&piece| sight.shows(&part(piece)))
                        .collect();
                    for share in 0..=50_u8 {
                        let at = round_the_axis(sight.head.lerp(sight.eye, f32::from(share) / 50.));
                        let between = shown.iter().find(|&&&piece| is_in(piece, at));
                        assert_eq!(between, None, "step {step}, back {back}, {up} up, {eyes_m}");
                    }
                }
            }
        }
    }

    /// Fails if so much is cut away that the player stands in the air.
    #[test]
    fn the_steps_at_the_players_feet_are_drawn_from_every_side() {
        for step in 2..=60_u8 {
            for back in 0..36_u8 {
                for up in [-60., -20., 0., 30., 45.] {
                    let sight = on_step(step, STANDING_M, f32::from(back) * 10., up);
                    for near in step - 1..=(step + 1).min(60) {
                        let holds_the_eye =
                            near > step && is_within(0.06, Piece::Step(near), sight.eye);
                        assert!(
                            sight.shows(&part(Piece::Step(near))) || holds_the_eye,
                            "{near} seen from {step}, back {back}0, {up} up"
                        );
                    }
                }
            }
        }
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
                        sight.shows(&part(Piece::Lamp(lamp))),
                        sight.shows(&part(Piece::Wall { strip, ring })),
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
