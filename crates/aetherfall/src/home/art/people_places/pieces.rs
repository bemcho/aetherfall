//! The play pieces of the city: where each stands, who sits on it, how it moves and what of it
//! stops a body. The picture and the walk both ask here, so they never disagree.
//!
//! - **One pose.** All three levels of a part and its boxes stand as `Piece::pose` says.
//! - **The resting stone.** The walking cells hold each piece as it rests. `is_of_a_moving_part` says
//!   which of their triangles the boxes stand in for. What stays the same while it moves is left to
//!   the cells: the frames, a seesaw's hub, a roundabout's deck, post and wheel.
//! - **Measured** on the installed city: `reports/movable-city-parts` has the scripts.

use bevy::prelude::*;
use gt_collision::BodySize;

use super::{
    motion::{Bearing, Motion, ROUNDABOUT, SEESAW, SWING},
    seats::{Actor, SeatRefused, Seats},
};
use crate::home::on_foot::fixtures::MovingBox;

/// Slower than this a piece is calm enough to get on or off, in radians a second.
const CALM_RAD_S: f32 = 0.15;
/// And no farther from its rest than this.
const CALM_RAD: f32 = 0.06;
/// How near a part a body has to be to lean on it, in city units.
const TOUCH: f32 = 0.12;
/// Feet as near to a top as this stand on it, in city units.
const STANDS_ON: f32 = 0.25;
/// How far from the pushed part arms reach, in city units.
const ARMS: f32 = 1.2;
/// From here on the words about a piece are shown, in city units from its foot.
const NEAR: f32 = 9.;
/// Whoever stands on a seesaw draws it down by this much for each unit from its middle, in rad/s².
const WEIGHT: f32 = 0.6;
/// How fast a body that leans on the end of a seesaw takes it down, in radians a second.
const PRESSES_RAD_S: f32 = 0.6;

const SEAT_BELOW_THE_BAR: f32 = 5.1;
const DECK_RADIUS: f32 = 3.75;
const DECK_TOP: f32 = 0.69;
/// The stools stand from here outward. The post and the wheel are within.
const STOOLS_FROM: f32 = 2.05;
const STOOL_AT: f32 = 2.9;
/// Within this of its middle a seesaw is its hub, which stays with the foot.
const HUB: f32 = 0.27;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::home) enum PieceKind {
    Swing,
    Seesaw,
    Roundabout,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::home) struct PieceId(u8);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::home) struct SeatId {
    pub(in crate::home) piece: PieceId,
    pub(in crate::home) seat: u8,
}

/// A piece as the city's model has it.
struct Site {
    name: &'static str,
    /// What the names of its moving node's levels begin with.
    node: &'static str,
    kind: PieceKind,
    /// Of the moving node, over the city's root.
    pivot: Vec3,
    is_turned: bool,
}

const fn site(
    name: &'static str,
    node: &'static str,
    kind: PieceKind,
    pivot: Vec3,
    is_turned: bool,
) -> Site {
    Site {
        name,
        node,
        kind,
        pivot,
        is_turned,
    }
}

const SITES: [Site; 12] = {
    use PieceKind::{Roundabout, Seesaw, Swing};
    const fn at(east: f32, up: f32, south: f32) -> Vec3 {
        Vec3::new(east, up, south)
    }
    [
        site(
            "04-P1-1 west",
            "04-P1-1 | Swing | west",
            Swing,
            at(-110.5, 15.952, 131.94),
            true,
        ),
        site(
            "04-P1-1 east",
            "04-P1-1 | Swing | east",
            Swing,
            at(-110.5, 15.952, 129.06),
            true,
        ),
        site(
            "11-P1-1 west",
            "11-P1-1 | Swing | west",
            Swing,
            at(294.06, 10.207, 12.5),
            false,
        ),
        site(
            "11-P1-1 east",
            "11-P1-1 | Swing | east",
            Swing,
            at(296.94, 10.207, 12.5),
            false,
        ),
        site(
            "13-P1-1 west",
            "13-P1-1 | Swing | west",
            Swing,
            at(-315.5, 7.916, -268.06),
            true,
        ),
        site(
            "13-P1-1 east",
            "13-P1-1 | Swing | east",
            Swing,
            at(-315.5, 7.916, -270.94),
            true,
        ),
        site(
            "02-P4-1",
            "02-P4-1 | Seesaw | rocker",
            Seesaw,
            at(50.5, 36.9, 129.5),
            false,
        ),
        site(
            "11-P4-1",
            "11-P4-1 | Seesaw | rocker",
            Seesaw,
            at(296.5, 5.914, 25.5),
            false,
        ),
        site(
            "yard-court-P4",
            "yard-court-P4 | Seesaw | rocker",
            Seesaw,
            at(-309., 2.548, -101.),
            true,
        ),
        site(
            "04-P2-1",
            "04-P2-1 | Orbit",
            Roundabout,
            at(-93.5, 9., 110.5),
            false,
        ),
        site(
            "05-P2-1",
            "05-P2-1 | Orbit",
            Roundabout,
            at(-86.5, 9.65, 165.),
            false,
        ),
        site(
            "10-P2-1",
            "10-P2-1 | Orbit",
            Roundabout,
            at(215.5, 3.86, -87.5),
            false,
        ),
    ]
};

impl Site {
    fn rest(&self) -> Transform {
        let turn = if self.is_turned {
            std::f32::consts::FRAC_PI_2
        } else {
            0.
        };
        Transform::from_translation(self.pivot).with_rotation(Quat::from_rotation_y(turn))
    }
}

impl PieceKind {
    fn bearing(self) -> Bearing {
        match self {
            Self::Swing => SWING,
            Self::Seesaw => SEESAW,
            Self::Roundabout => ROUNDABOUT,
        }
    }

    fn axis(self) -> Vec3 {
        match self {
            Self::Swing => Vec3::X,
            Self::Seesaw => Vec3::Z,
            Self::Roundabout => Vec3::Y,
        }
    }

    /// How far the pivot is over the ground.
    fn pivot_height(self) -> f32 {
        match self {
            Self::Swing => 6.3,
            Self::Seesaw => 0.9,
            Self::Roundabout => 0.,
        }
    }

    /// Each seat, and where whoever sits there looks. In the moving part's own frame.
    fn seats(self) -> Vec<Transform> {
        let to_the_middle = |at: Vec3| {
            Transform::from_translation(at).looking_at(at.with_x(0.).with_z(0.), Vec3::Y)
        };
        match self {
            Self::Swing => vec![Transform::from_xyz(0., -SEAT_BELOW_THE_BAR, 0.05)],
            Self::Seesaw => [-3., 3.]
                .map(|x| to_the_middle(Vec3::new(x, 0.35, 0.)))
                .to_vec(),
            Self::Roundabout => stools().map(|at| to_the_middle(at.with_y(1.6))).to_vec(),
        }
    }

    /// Where to stand before and after, from the piece's foot and in its resting frame.
    fn step_on_from(self, seat: &Transform) -> Vec3 {
        let at = seat.translation;
        match self {
            // Before the seat, whence the sitter's back comes to it.
            Self::Swing => Vec3::new(at.x, 0., -1.6),
            Self::Seesaw => Vec3::new(at.x, 0., 1.9),
            Self::Roundabout => (at.with_y(0.)).normalize() * (DECK_RADIUS + 1.2),
        }
    }

    /// What of the moving part stops or carries a body: middle, half size and whether it carries.
    fn boxes(self) -> Vec<(Transform, Vec3, bool)> {
        let from_to = |low: [f32; 3], high: [f32; 3], carries| {
            let (low, high) = (Vec3::from(low), Vec3::from(high));
            let middle = Transform::from_translation((low + high) * 0.5);
            (middle, (high - low) * 0.5, carries)
        };
        match self {
            Self::Swing => vec![
                from_to([-0.93, -5.56, -0.5], [0.95, -4.85, 0.61], false),
                from_to([-0.86, -4.85, -0.08], [-0.7, -0.2, 0.1], false),
                from_to([0.7, -4.85, -0.08], [0.86, -0.2, 0.1], false),
            ],
            Self::Seesaw => vec![
                from_to([-4.1, 0., -0.72], [4.32, 0.35, 0.72], true),
                from_to([-4.1, 0.35, -0.6], [-3.6, 1.36, 0.6], false),
                from_to([3.6, 0.35, -0.6], [4.32, 1.36, 0.6], false),
                from_to([-2.2, 0.35, -0.4], [-1.75, 1.06, 0.4], false),
                from_to([1.9, 0.35, -0.4], [2.35, 1.04, 0.4], false),
            ],
            Self::Roundabout => {
                let deck = (0..4_u8).map(|quarter| {
                    let turn = f32::from(quarter) * std::f32::consts::FRAC_PI_4;
                    let middle = Transform::from_xyz(0., DECK_TOP - 0.25, 0.)
                        .with_rotation(Quat::from_rotation_y(turn));
                    (middle, Vec3::new(3.3, 0.25, 1.6), true)
                });
                let stools = stools().into_iter().map(|at| {
                    let middle = Transform::from_translation(at.with_y(1.15))
                        .with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_4));
                    (middle, Vec3::new(0.68, 0.45, 0.68), false)
                });
                deck.chain(stools).collect()
            }
        }
    }

    /// Whether a corner of the resting piece, in the moving part's frame, belongs to what moves.
    fn holds(self, corner: Vec3) -> bool {
        let within = |low: [f32; 3], high: [f32; 3]| {
            corner.cmpge(Vec3::from(low)).all() && corner.cmple(Vec3::from(high)).all()
        };
        match self {
            Self::Swing => within([-1., -5.6, -0.56], [1., 0.03, 0.67]),
            Self::Seesaw => within([-4.2, -0.17, -0.86], [4.45, 1.45, 0.86]),
            Self::Roundabout => {
                let out = corner.xz().length();
                (STOOLS_FROM..DECK_RADIUS).contains(&out)
                    && (DECK_TOP + 0.02..1.7).contains(&corner.y)
            }
        }
    }

    fn holds_face(self, face: [Vec3; 3]) -> bool {
        let is_the_hub = self == Self::Seesaw && face.iter().all(|corner| corner.x.abs() < HUB);
        !is_the_hub && face.into_iter().all(|corner| self.holds(corner))
    }
}

fn stools() -> [Vec3; 4] {
    let side = STOOL_AT * std::f32::consts::FRAC_1_SQRT_2;
    [(1., 1.), (-1., 1.), (-1., -1.), (1., -1.)].map(|(x, z)| Vec3::new(x * side, 0., z * side))
}

/// Whether a triangle of the walking cells is one of a part that moves, as it rests. The boxes stand
/// in for it. `root` is the height of the city's root.
pub(in crate::home) fn is_of_a_moving_part(face: [Vec3; 3], root: f32) -> bool {
    /// No part reaches farther from its pivot.
    const REACH: f32 = 6.;
    SITES.iter().any(|site| {
        let pivot = site.pivot + Vec3::Y * root;
        if face[0].distance_squared(pivot) > REACH * REACH {
            return false;
        }
        let into_it = site.rest().rotation.inverse();
        site.kind
            .holds_face(face.map(|corner| into_it * (corner - pivot)))
    })
}

/// Somebody on foot, as the pieces meet them.
#[derive(Clone, Copy, Debug)]
pub(in crate::home) struct Passer {
    pub(in crate::home) feet: Vec3,
    pub(in crate::home) size: BodySize,
    /// Where their keys lead them, in city units a second.
    pub(in crate::home) goes: Vec2,
}

struct Piece {
    site: &'static Site,
    motion: Motion,
    seats: Seats,
    /// Whether the city has it where the table says. What is not there stops nobody.
    is_here: bool,
}

impl Piece {
    fn new(site: &'static Site) -> Self {
        Self {
            site,
            motion: Motion::at_rest(site.kind.bearing()),
            seats: Seats::free(site.kind.seats().len()),
            is_here: false,
        }
    }

    /// Over the city's root.
    fn pose(&self) -> Transform {
        let rest = self.site.rest();
        let turned = Quat::from_axis_angle(self.site.kind.axis(), self.motion.shown_rad());
        rest.with_rotation(rest.rotation * turned)
    }

    fn foot(&self, root: f32) -> Vec3 {
        let down = Vec3::Y * (root - self.site.kind.pivot_height());
        self.site.pivot + down
    }

    fn boxes(&self, root: f32) -> Vec<MovingBox> {
        let mut pose = self.pose();
        pose.translation.y += root;
        let spin = pose.rotation * self.site.kind.axis() * self.motion.speed_rad_s();
        let boxes = self.site.kind.boxes().into_iter();
        boxes
            .map(|(placed, half, carries)| {
                let placed = pose * placed;
                MovingBox {
                    placed,
                    half,
                    velocity: spin.cross(placed.translation - pose.translation),
                    spin_rad_s: spin.y,
                    carries,
                }
            })
            .collect()
    }

    /// The box that `passer` touches, if they lean against it.
    fn leaned_on(&self, passer: &Passer, root: f32) -> Option<(MovingBox, Vec2)> {
        self.boxes(root).into_iter().find_map(|one| {
            let gap = one.gap(passer.feet.xz());
            let leans = one.is_beside(passer.feet, passer.size, 0.)
                && gap.units < passer.size.radius_m + TOUCH
                && passer.goes.dot(gap.out) < 0.;
            leans.then_some((one, gap.out))
        })
    }

    /// Lets somebody on foot move the piece: a swing by walking into it, a seesaw by leaning on an
    /// end or standing on it, a roundabout by going round beside it.
    fn meet(&mut self, passer: &Passer, root: f32) {
        let own = self.site.rest().rotation.inverse();
        let goes = own * Vec3::new(passer.goes.x, 0., passer.goes.y);
        let from_the_pivot = own * (passer.feet - self.site.pivot - Vec3::Y * root);
        match self.site.kind {
            PieceKind::Swing => {
                if self.leaned_on(passer, root).is_some() {
                    self.motion.lean(-goes.z / SEAT_BELOW_THE_BAR);
                }
            }
            PieceKind::Seesaw => {
                let stands_on = self.stands_on(passer, root);
                self.motion.bear(if stands_on {
                    -WEIGHT * from_the_pivot.x
                } else {
                    0.
                });
                let is_at_an_end = from_the_pivot.x.abs() > 1.5;
                if !stands_on && is_at_an_end && self.leaned_on(passer, root).is_some() {
                    self.motion.lean(-PRESSES_RAD_S * from_the_pivot.x.signum());
                }
            }
            PieceKind::Roundabout => {
                let out = from_the_pivot.with_y(0.);
                let is_beside = (DECK_RADIUS - 0.2..DECK_RADIUS + passer.size.radius_m + ARMS)
                    .contains(&out.length())
                    && from_the_pivot.y.abs() < 0.5 * DECK_TOP;
                let round = out.cross(goes).y / out.length_squared().max(1.);
                let goes_round = round.abs() * out.length() > 0.5 * goes.length();
                if is_beside && goes_round {
                    self.motion.lean(round);
                }
            }
        }
    }

    fn stands_on(&self, passer: &Passer, root: f32) -> bool {
        let mut tops = self.boxes(root).into_iter().filter(|one| one.carries);
        tops.any(|one| {
            let top = one.top_at(passer.feet.xz());
            top.is_some_and(|top| (passer.feet.y - top).abs() < STANDS_ON)
        })
    }

    /// Goes on, but not into somebody who stands in its way.
    fn go_on(&mut self, seconds: f32, passer: Option<&Passer>, root: f32) {
        let Some(passer) = passer.filter(|passer| self.is_near(passer.feet, root)) else {
            self.motion.go_on(seconds);
            return;
        };
        let depth = |piece: &Self| {
            let boxes = piece.boxes(root);
            boxes
                .iter()
                .filter(|one| !one.carries && one.is_beside(passer.feet, passer.size, 0.))
                .map(|one| passer.size.radius_m - one.gap(passer.feet.xz()).units)
                .fold(0., f32::max)
        };
        let (before, was) = (self.motion, depth(self));
        self.motion.go_on(seconds);
        if depth(self) > was + 0.01 {
            self.motion = before;
            self.motion.stop_short();
        }
    }

    fn is_near(&self, feet: Vec3, root: f32) -> bool {
        self.is_here && self.foot(root).distance(feet) < NEAR
    }

    fn is_calm(&self) -> bool {
        let is_level = match self.site.kind {
            PieceKind::Roundabout => true,
            // A seesaw with a rider on one end lies there quietly.
            PieceKind::Seesaw => true,
            PieceKind::Swing => self.motion.shown_rad().abs() < CALM_RAD,
        };
        is_level && self.motion.speed_rad_s().abs() < CALM_RAD_S
    }
}

/// All play pieces of the city.
#[derive(Resource)]
pub(in crate::home) struct PlayPieces {
    root: f32,
    pieces: Vec<Piece>,
    passer: Option<Passer>,
}

impl Default for PlayPieces {
    fn default() -> Self {
        Self::over(0.)
    }
}

impl PlayPieces {
    /// At rest and free, in a city whose root is at this height.
    pub(super) fn over(root: f32) -> Self {
        Self {
            root,
            pieces: SITES.iter().map(Piece::new).collect(),
            passer: None,
        }
    }

    /// Who is on foot among the pieces, or nobody any more.
    pub(in crate::home) fn pass(&mut self, passer: Option<Passer>) {
        self.passer = passer;
    }

    /// What the piece beside `feet` can do, in words for the player.
    pub(in crate::home) fn words_at(&self, feet: Vec3) -> Option<&'static str> {
        let near = self
            .pieces
            .iter()
            .find(|piece| piece.is_near(feet, self.root))?;
        Some(match near.site.kind {
            PieceKind::Swing => "Walk into the swing to push it.",
            PieceKind::Seesaw => "Lean on an end of the seesaw, or step on it.",
            PieceKind::Roundabout => "Go round beside the disc to turn it, then step on.",
        })
    }

    /// Whether a piece moved or somebody is near one, so that its boxes have to be said anew.
    pub(super) fn go_on(&mut self, seconds: f32) -> bool {
        let (root, passer) = (self.root, self.passer);
        let mut has_moved = false;
        for piece in &mut self.pieces {
            if let Some(passer) = &passer
                && piece.is_near(passer.feet, root)
            {
                piece.meet(passer, root);
            } else if !piece.motion.rests() {
                piece.motion.bear(0.);
            }
            if !piece.motion.rests() {
                piece.go_on(seconds, passer.as_ref(), root);
                has_moved = true;
            }
        }
        has_moved
    }

    pub(super) fn boxes(&self) -> Vec<MovingBox> {
        let pieces = self.pieces.iter().filter(|piece| piece.is_here);
        pieces.flat_map(|piece| piece.boxes(self.root)).collect()
    }

    /// The piece whose moving node, in any level, has this name.
    pub(super) fn of_node(&self, name: &str) -> Option<PieceId> {
        let (node, level) = name.rsplit_once(" | ")?;
        if !matches!(level, "near" | "middle" | "far") {
            return None;
        }
        let index = self
            .pieces
            .iter()
            .position(|piece| piece.site.node == node)?;
        u8::try_from(index).ok().map(PieceId)
    }

    /// At rest and free again, in a city whose root is at this height.
    pub(super) fn start_anew(&mut self, root: f32) {
        self.root = root;
        self.passer = None;
        for piece in &mut self.pieces {
            *piece = Piece {
                is_here: piece.is_here,
                ..Piece::new(piece.site)
            };
        }
    }

    /// The city shows the piece. Whether that is news.
    pub(super) fn arrive(&mut self, piece: PieceId) -> bool {
        !std::mem::replace(&mut self.piece_mut(piece).is_here, true)
    }

    /// How the piece's node stands in the city's model while nobody has moved it.
    pub(super) fn rest_pose(&self, piece: PieceId) -> Transform {
        self.piece(piece).site.rest()
    }

    /// How the piece's node stands in the city's model.
    pub(super) fn node_pose(&self, piece: PieceId) -> Transform {
        self.piece(piece).pose()
    }

    fn piece(&self, id: PieceId) -> &Piece {
        &self.pieces[usize::from(id.0)]
    }

    fn piece_mut(&mut self, id: PieceId) -> &mut Piece {
        &mut self.pieces[usize::from(id.0)]
    }
}

/// For whoever sits on the pieces.
impl PlayPieces {
    #[cfg_attr(not(test), expect(dead_code, reason = "only the tests list them"))]
    pub(in crate::home) fn all(&self) -> impl Iterator<Item = (PieceId, PieceKind)> {
        let kinds = self.pieces.iter().map(|piece| piece.site.kind);
        (0..).map(PieceId).zip(kinds)
    }

    pub(in crate::home) fn named(&self, name: &str) -> Option<PieceId> {
        let index = self
            .pieces
            .iter()
            .position(|piece| piece.site.name == name)?;
        u8::try_from(index).ok().map(PieceId)
    }

    #[cfg_attr(not(test), expect(dead_code, reason = "only the tests list them"))]
    pub(in crate::home) fn seats(&self, piece: PieceId) -> impl Iterator<Item = SeatId> {
        let count = self.piece(piece).site.kind.seats().len();
        (0..count as u8).map(move |seat| SeatId { piece, seat })
    }

    pub(in crate::home) fn claim(&mut self, seat: SeatId, who: Actor) -> Result<(), SeatRefused> {
        self.piece_mut(seat.piece)
            .seats
            .claim(seat.seat.into(), who)
    }

    /// Whether the seat was theirs.
    pub(in crate::home) fn release(&mut self, seat: SeatId, who: Actor) -> bool {
        self.holder(seat) == Some(who) && self.piece_mut(seat.piece).seats.leave(who)
    }

    pub(in crate::home) fn holder(&self, seat: SeatId) -> Option<Actor> {
        self.piece(seat.piece).seats.holder(seat.seat.into())
    }

    /// Where the seat is in this picture, and where whoever sits there looks. For a seat that the
    /// piece does not have, the piece's middle.
    pub(in crate::home) fn seat_place(&self, seat: SeatId) -> Transform {
        let piece = self.piece(seat.piece);
        let own = piece.site.kind.seats();
        let mut place = piece.pose() * own.get(usize::from(seat.seat)).copied().unwrap_or_default();
        place.translation.y += self.root;
        place
    }

    /// Where to stand before getting on and after getting off, level with the piece's foot.
    pub(in crate::home) fn step_on_from(&self, seat: SeatId) -> Vec3 {
        let piece = self.piece(seat.piece);
        let kind = piece.site.kind;
        let own = kind.seats();
        let seat = own.get(usize::from(seat.seat)).copied().unwrap_or_default();
        // The stools have turned on with their deck.
        let turned = match kind {
            PieceKind::Roundabout => piece.pose().rotation,
            PieceKind::Swing | PieceKind::Seesaw => piece.site.rest().rotation,
        };
        piece.foot(self.root) + turned * kind.step_on_from(&seat)
    }

    pub(in crate::home) fn is_calm(&self, piece: PieceId) -> bool {
        self.piece(piece).is_calm()
    }

    pub(in crate::home) fn speed_rad_s(&self, piece: PieceId) -> f32 {
        self.piece(piece).motion.speed_rad_s()
    }

    pub(in crate::home) fn shove(&mut self, piece: PieceId, more_rad_s: f32) {
        self.piece_mut(piece).motion.shove(more_rad_s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOT: f32 = 100.;
    const BODY: BodySize = BodySize {
        radius_m: 0.9,
        height_m: 5.2,
    };
    const PICTURE_S: f32 = 1. / 60.;

    fn pieces() -> PlayPieces {
        let mut pieces = PlayPieces::over(ROOT);
        for index in 0..SITES.len() as u8 {
            assert!(pieces.arrive(PieceId(index)));
        }
        pieces
    }

    fn id(name: &str) -> PieceId {
        pieces().named(name).unwrap()
    }

    fn foot(pieces: &PlayPieces, piece: PieceId) -> Vec3 {
        pieces.piece(piece).foot(ROOT)
    }

    fn angle(pieces: &PlayPieces, piece: PieceId) -> f32 {
        pieces.piece(piece).motion.shown_rad()
    }

    fn run(pieces: &mut PlayPieces, seconds: f32) {
        for _ in 0..(seconds / PICTURE_S) as u32 {
            pieces.go_on(PICTURE_S);
        }
    }

    /// Somebody walks over open ground, held by the boxes as the walk is.
    fn walk(pieces: &mut PlayPieces, mut feet: Vec3, goes: Vec2, seconds: f32) -> Vec3 {
        for _ in 0..(seconds / PICTURE_S) as u32 {
            let to = feet + Vec3::new(goes.x, 0., goes.y) * PICTURE_S;
            let is_held = pieces.boxes().iter().any(|one| {
                one.is_beside(feet, BODY, 1.05)
                    && one.gap(to.xz()).units < BODY.radius_m
                    && one.gap(to.xz()).units < one.gap(feet.xz()).units
            });
            if !is_held {
                feet = to;
            }
            pieces.pass(Some(Passer {
                feet,
                size: BODY,
                goes,
            }));
            pieces.go_on(PICTURE_S);
        }
        feet
    }

    #[test]
    fn at_rest_every_node_stands_as_the_model_has_it_and_nothing_moves() {
        let mut pieces = pieces();
        assert!(!pieces.go_on(PICTURE_S));
        for (index, site) in SITES.iter().enumerate() {
            let pose = pieces.node_pose(PieceId(index as u8));
            assert_eq!(pose.translation, site.pivot, "{}", site.name);
            assert_eq!(pose.rotation, site.rest().rotation, "{}", site.name);
        }
    }

    #[test]
    fn all_levels_of_a_part_are_one_piece_and_its_frame_is_none() {
        let pieces = pieces();
        for level in ["near", "middle", "far"] {
            let node = format!("11-P1-1 | Swing | east | {level}");
            assert_eq!(pieces.of_node(&node), Some(id("11-P1-1 east")));
        }
        for other in [
            "11-P1-1 | Swing | frame | near",
            "11-P4-1 | Seesaw | fixed foot | far",
            "04-P2-1 | Fixed bearing | near",
            "11-P1-1 | Swing | east",
            "11-P1-1 | Swing | east | other",
        ] {
            assert_eq!(pieces.of_node(other), None, "{other}");
        }
    }

    #[test]
    fn walking_into_a_swing_from_either_side_pushes_it_away() {
        for name in ["11-P1-1 west", "04-P1-1 west"] {
            for side in [1., -1.] {
                let mut pieces = pieces();
                let swing = id(name);
                let seat = SeatId {
                    piece: swing,
                    seat: 0,
                };
                let rest = pieces.seat_place(seat).translation;
                let ahead = (pieces.node_pose(swing).rotation * Vec3::Z).xz() * side;
                let start = foot(&pieces, swing) - Vec3::new(ahead.x, 0., ahead.y) * 4.;
                walk(&mut pieces, start, ahead * 4.2, 1.);
                let went = (pieces.seat_place(seat).translation - rest).xz();
                assert!(went.dot(ahead) > 0.2, "{name} {side}: {went}");
            }
        }
    }

    #[test]
    fn a_swing_that_comes_back_stops_at_whoever_stands_there() {
        let mut pieces = pieces();
        let swing = id("11-P1-1 west");
        let feet = foot(&pieces, swing) + Vec3::Z * 2.2;
        pieces.shove(swing, 1.8);
        for _ in 0..600 {
            pieces.pass(Some(Passer {
                feet,
                size: BODY,
                goes: Vec2::ZERO,
            }));
            pieces.go_on(PICTURE_S);
            for one in pieces.piece(swing).boxes(ROOT) {
                let is_beside = one.is_beside(feet, BODY, 0.);
                let gap = one.gap(feet.xz()).units;
                assert!(!is_beside || gap > BODY.radius_m - 0.03, "{gap}");
            }
        }
    }

    #[test]
    fn a_swing_is_calm_only_once_it_has_swung_out() {
        let mut pieces = pieces();
        let swing = id("11-P1-1 west");
        assert!(pieces.is_calm(swing));
        pieces.shove(swing, 1.8);
        assert!(!pieces.is_calm(swing), "at its rest and fast");

        let mut has_turned_back = false;
        for _ in 0..240 {
            let before = pieces.speed_rad_s(swing);
            pieces.go_on(PICTURE_S);
            if before * pieces.speed_rad_s(swing) <= 0. {
                has_turned_back = true;
                assert!(!pieces.is_calm(swing), "slow and far from its rest");
            }
        }
        assert!(has_turned_back);

        run(&mut pieces, 120.);
        assert!(pieces.is_calm(swing));
    }

    #[test]
    fn a_roundabout_is_calm_once_it_is_slow_wherever_it_has_turned_to() {
        let mut pieces = pieces();
        let round = id("10-P2-1");
        pieces.shove(round, 0.9);
        assert!(!pieces.is_calm(round));
        run(&mut pieces, 120.);
        assert!(pieces.is_calm(round));
        assert!(angle(&pieces, round).abs() > CALM_RAD);
    }

    #[test]
    fn going_round_a_roundabout_turns_it_the_same_way() {
        for way in [1., -1.] {
            let mut pieces = pieces();
            let round = id("10-P2-1");
            let middle = foot(&pieces, round);
            let mut turn = 0_f32;
            for _ in 0..60 {
                turn += way * 0.9 * PICTURE_S;
                let arm = Quat::from_rotation_y(turn) * Vec3::X * 5.;
                let goes = Vec3::Y.cross(arm) * way * 0.9;
                pieces.pass(Some(Passer {
                    feet: middle + arm,
                    size: BODY,
                    goes: goes.xz(),
                }));
                pieces.go_on(PICTURE_S);
            }
            let speed = pieces.speed_rad_s(round) * way;
            assert!((speed - 0.9).abs() < 0.05, "{speed}");
        }
    }

    #[test]
    fn walking_straight_at_a_roundabout_or_past_it_does_not_turn_it() {
        let mut pieces = pieces();
        let round = id("10-P2-1");
        let start = foot(&pieces, round) + Vec3::X * 7.;
        walk(&mut pieces, start, Vec2::new(-4.2, 0.), 0.5);
        assert_eq!(pieces.speed_rad_s(round), 0.);
    }

    #[test]
    fn the_end_that_somebody_leans_on_goes_down() {
        for side in [1., -1.] {
            let mut pieces = pieces();
            let seesaw = id("11-P4-1");
            let start = foot(&pieces, seesaw) + Vec3::new(3. * side, 0., 3.);
            walk(&mut pieces, start, Vec2::new(0., -4.2), 0.6);
            assert!(angle(&pieces, seesaw) * side < -0.05, "{side}");
        }
    }

    #[test]
    fn whoever_stands_on_a_seesaw_brings_their_side_down() {
        for side in [1., -1.] {
            let mut pieces = pieces();
            let seesaw = id("11-P4-1");
            let on_it = foot(&pieces, seesaw) + Vec3::new(3. * side, 1.25, 0.);
            for _ in 0..240 {
                let at = pieces
                    .boxes()
                    .iter()
                    .filter(|one| one.carries && one.gap(on_it.xz()).units < 0.)
                    .map(|one| one.placed.translation.y + 0.175)
                    .fold(0., f32::max);
                let sinks = 3. * side * angle(&pieces, seesaw).tan();
                pieces.pass(Some(Passer {
                    feet: on_it.with_y(at + sinks),
                    size: BODY,
                    goes: Vec2::ZERO,
                }));
                pieces.go_on(PICTURE_S);
            }
            assert!(angle(&pieces, seesaw) * side < -0.16, "{side}");
            pieces.pass(None);
            run(&mut pieces, 30.);
            assert_eq!(angle(&pieces, seesaw), 0.);
        }
    }

    #[test]
    fn a_seat_goes_with_its_piece_and_a_sitter_looks_as_agreed() {
        let mut pieces = pieces();
        let seat = |name, seat| SeatId {
            piece: id(name),
            seat,
        };
        let swing = seat("11-P1-1 west", 0);
        assert!(pieces.seat_place(swing).forward().distance(Vec3::NEG_Z) < 1e-4);
        let over_the_ground = pieces.seat_place(swing).translation.y - (ROOT + 3.907);
        assert!((over_the_ground - 1.2).abs() < 1e-3, "{over_the_ground}");

        let [west, east] = [0, 1].map(|one| pieces.seat_place(seat("11-P4-1", one)));
        assert!(west.forward().distance(Vec3::X) < 1e-4);
        assert!(east.forward().distance(Vec3::NEG_X) < 1e-4);

        pieces.shove(id("11-P1-1 west"), 0.5);
        run(&mut pieces, 0.2);
        assert!(
            pieces.seat_place(swing).translation.z < 12.5,
            "a positive angle leads to -Z"
        );
        pieces.shove(id("11-P4-1"), 0.5);
        run(&mut pieces, 0.1);
        let lifted = pieces.seat_place(seat("11-P4-1", 1)).translation.y;
        assert!(
            lifted > east.translation.y,
            "a positive angle lifts the east seat"
        );
    }

    #[test]
    fn nobody_waits_where_a_box_could_meet_them() {
        let pieces = pieces();
        for (piece, _) in pieces.all() {
            for seat in pieces.seats(piece) {
                let feet = pieces.step_on_from(seat);
                assert!((feet.y - foot(&pieces, piece).y).abs() < 1e-3);
                for one in pieces.piece(piece).boxes(ROOT) {
                    let gap = one.gap(feet.xz()).units;
                    assert!(gap > 0.9 || one.carries && gap > 0.8, "{seat:?}: {gap}");
                }
            }
        }
    }

    #[test]
    fn only_its_holder_releases_a_seat() {
        let mut pieces = pieces();
        let seat = SeatId {
            piece: id("04-P2-1"),
            seat: 3,
        };
        let child = Actor::Resident(4);
        assert_eq!(pieces.claim(seat, child), Ok(()));
        assert!(!pieces.release(seat, Actor::Player));
        assert_eq!(pieces.holder(seat), Some(child));
        assert!(pieces.release(seat, child));
        assert_eq!(pieces.holder(seat), None);
    }

    #[test]
    fn the_words_come_only_beside_a_piece() {
        let pieces = pieces();
        let beside = foot(&pieces, id("02-P4-1")) + Vec3::X * 6.;
        assert!(
            pieces
                .words_at(beside)
                .is_some_and(|words| words.contains("seesaw"))
        );
        assert_eq!(pieces.words_at(beside + Vec3::Y * 40.), None);
        assert_eq!(pieces.words_at(Vec3::new(0., ROOT, 0.)), None);
    }

    #[test]
    fn the_resting_seat_is_taken_from_the_stone_and_its_frame_is_not() {
        let small = |middle: Vec3| {
            [Vec3::ZERO, Vec3::X * 0.05, Vec3::Z * 0.05]
                .map(|corner| middle + corner + Vec3::Y * ROOT)
        };
        let is_taken = |middle| is_of_a_moving_part(small(middle), ROOT);
        // The swing at 11: seat, rope, post and the ground under the seat.
        assert!(is_taken(Vec3::new(294.06, 5.1, 12.5)));
        assert!(is_taken(Vec3::new(293.3, 8., 12.5)));
        assert!(!is_taken(Vec3::new(292.1, 5.1, 12.5)));
        assert!(!is_taken(Vec3::new(294.06, 3.9, 12.5)));
        // The seesaw there: plank, hub and the edge of its foot.
        assert!(is_taken(Vec3::new(299., 6.1, 25.5)));
        assert!(!is_taken(Vec3::new(296.5, 6.1, 25.5)));
        assert!(!is_taken(Vec3::new(297.8, 5.1, 25.5)));
        // The roundabout at 10: stool, deck, post.
        assert!(is_taken(Vec3::new(217.5, 5., -85.4)));
        assert!(!is_taken(Vec3::new(217.5, 4.54, -85.4)));
        assert!(!is_taken(Vec3::new(215.5, 6., -87.5)));
    }
}
