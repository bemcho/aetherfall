//! The children's groups on the city's play pieces. `life/playground.rs` decides when a child goes
//! and what it does, `PlayPieces` holds the seats and moves the pieces. This asks the one for the
//! other and sets each rider on its seat.
//!
//! - **The order.** The pieces move, the timetable goes on, everybody is placed on the ground, then
//!   the riders are lifted onto their seats as this picture draws them.
//! - **Without a city** there are no play pieces, and the groups stay together.

use bevy::prelude::*;

use super::{
    ShownParties, StreetWalker, WalkClock,
    life::{
        Role, StreetLife, Walker, WalkerId,
        playground::{Equipment, OnPiece, Piece, Seat, SeatSpot},
    },
};
use crate::home::art::people_places::{
    pieces::{PieceId, PlayPieces, SeatId},
    seats::Actor,
};

/// Where a seat is from the feet of the child on it, as its clip `BenchSit` has it: over the soles
/// and behind them, for a child of the model's own size.
const SEAT_OVER_THE_SOLES_M: f32 = 0.45;
const SEAT_BEHIND_THE_SOLES_M: f32 = 0.34;

/// The city's pieces under the numbers that the timetable gives them.
struct CityPieces<'a> {
    pieces: &'a mut PlayPieces,
    /// None for a piece that the city does not have.
    named: &'a [Option<PieceId>],
}

impl CityPieces<'_> {
    fn id(&self, piece: Piece) -> PieceId {
        self.named[piece.0].expect("only who holds a seat asks about its piece")
    }
}

fn seat_id(piece: PieceId, seat: Seat) -> SeatId {
    SeatId {
        piece,
        seat: seat.number,
    }
}

fn resident(who: WalkerId) -> Actor {
    Actor::Resident(who.0.into())
}

impl Equipment for CityPieces<'_> {
    fn claim(&mut self, seat: Seat, who: WalkerId) -> bool {
        self.named[seat.piece.0].is_some_and(|piece| {
            // Whoever holds it now only means that this child has to wait.
            self.pieces
                .claim(seat_id(piece, seat), resident(who))
                .is_ok()
        })
    }

    fn release(&mut self, seat: Seat, who: WalkerId) {
        let id = seat_id(self.id(seat.piece), seat);
        if !self.pieces.release(id, resident(who)) {
            warn!("Home life: {who:?} gave back {seat:?}, which was not theirs");
        }
    }

    fn spot(&self, seat: Seat) -> SeatSpot {
        let id = seat_id(self.id(seat.piece), seat);
        let place = self.pieces.seat_place(id);
        let looks = place.forward().xz().normalize_or(Vec2::NEG_Y);
        SeatSpot {
            at: place.translation.xz().to_array(),
            step_on_from: self.pieces.step_on_from(id).xz().to_array(),
            looks: looks.to_array(),
        }
    }

    fn is_calm(&self, piece: Piece) -> bool {
        self.pieces.is_calm(self.id(piece))
    }

    fn speed_rad_s(&self, piece: Piece) -> f32 {
        self.pieces.speed_rad_s(self.id(piece))
    }

    fn shove(&mut self, piece: Piece, more_rad_s: f32) {
        self.pieces.shove(self.id(piece), more_rad_s);
    }
}

/// The city's pieces by the numbers of the timetable.
fn names_of(streets: &StreetLife, pieces: &PlayPieces) -> Vec<Option<PieceId>> {
    let names = streets.play_pieces().iter();
    names.map(|name| pieces.named(name)).collect()
}

/// Brings the children's groups on. Runs after the pieces have moved.
pub(super) fn bring_the_children_on(
    clock: Res<WalkClock>,
    parties: Res<ShownParties>,
    pieces: Option<ResMut<PlayPieces>>,
    mut streets: ResMut<StreetLife>,
    mut named: Local<Vec<Option<PieceId>>>,
) {
    let Some(mut pieces) = pieces else {
        return;
    };
    // Another visit to Home has its own timetable.
    if streets.is_added() {
        *named = names_of(&streets, &pieces);
    }
    let mut equipment = CityPieces {
        pieces: &mut pieces,
        named: &named,
    };
    streets.advance_play(clock.0, &parties.shown, &mut equipment);
}

/// Sets whoever is on a piece on their seat, from where they stand on the ground.
pub(super) fn place_the_riders(
    clock: Res<WalkClock>,
    pieces: Option<Res<PlayPieces>>,
    streets: Res<StreetLife>,
    mut walkers: Query<(&Walker, &mut Transform), With<StreetWalker>>,
) {
    let Some(pieces) = pieces else {
        return;
    };
    let children = walkers.iter_mut();
    for (walker, mut stands) in children.filter(|(walker, _)| walker.role == Role::Child) {
        let Some((seat, on_piece)) = streets.ride_of(walker.id, clock.0) else {
            continue;
        };
        let name = &streets.play_pieces()[seat.piece.0];
        let Some(piece) = pieces.named(name) else {
            continue;
        };
        let sits = sitting_on(pieces.seat_place(seat_id(piece, seat)), walker.size);
        let share = share_on_the_seat(on_piece);
        *stands = Transform {
            translation: stands.translation.lerp(sits.translation, share),
            rotation: stands.rotation.slerp(sits.rotation, share),
            scale: stands.scale,
        };
    }
}

/// How far on their way from the ground to the seat they are.
fn share_on_the_seat(on_piece: OnPiece) -> f32 {
    let eased = |done: f32| done * done * (3.0 - 2.0 * done);
    match on_piece {
        OnPiece::GetsOn { done } => eased(done),
        OnPiece::Rides { .. } => 1.0,
        OnPiece::GetsOff { done } => eased(1.0 - done),
    }
}

/// The feet of somebody who sits on `seat`, `size` times as large as their model.
fn sitting_on(seat: Transform, size: f32) -> Transform {
    let feet = Vec3::new(0.0, -SEAT_OVER_THE_SOLES_M, -SEAT_BEHIND_THE_SOLES_M) * size;
    seat * Transform::from_translation(feet)
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_2;

    use super::{
        super::{
            figures::ResidentRules,
            life::{StreetLife, playground::PlayPlan},
            street_altitude_m,
        },
        *,
    };
    use crate::home::{ground::StreetGrid, layout::builtin_table};

    const CHILD: WalkerId = WalkerId(7);
    const OTHER: WalkerId = WalkerId(8);

    fn streets() -> StreetLife {
        let residents = ResidentRules::as_written();
        StreetLife::of(&builtin_table(), &residents)
            .with_playgrounds(PlayPlan::shipped(), &residents)
    }

    #[test]
    fn the_city_has_every_piece_of_the_plan_and_a_seat_there_has_one_holder() {
        let mut pieces = PlayPieces::default();
        let named = names_of(&streets(), &pieces);
        assert!(!named.is_empty() && named.iter().all(Option::is_some));
        let mut equipment = CityPieces {
            pieces: &mut pieces,
            named: &named,
        };
        for piece in (0..named.len()).map(Piece) {
            let seat = Seat { piece, number: 0 };
            assert!(equipment.claim(seat, CHILD));
            assert!(!equipment.claim(seat, OTHER));
            assert!(equipment.is_calm(piece));
            let spot = equipment.spot(seat);
            let off = Vec2::from(spot.at).distance(spot.step_on_from.into());
            assert!((1.5..2.2).contains(&off), "{piece:?}: {off}");
            assert!((Vec2::from(spot.looks).length() - 1.0).abs() < 1e-5);
            equipment.shove(piece, 0.5);
            assert!(equipment.speed_rad_s(piece) > 0.4 && !equipment.is_calm(piece));
            equipment.release(seat, CHILD);
            assert!(equipment.claim(seat, OTHER));
        }
    }

    /// The walk map of this table has no ground at all where people are asked about.
    #[test]
    fn only_the_group_with_its_own_floor_stands_where_the_walk_map_has_no_ground() {
        const NOWHERE: [[f32; 2]; 2] = [[-85.5, 173.5], [-86.5, 170.2]];
        const ON_THE_MAP: [f32; 2] = [0.5, 0.5];
        let mut table = builtin_table();
        table.street_grid = Some(StreetGrid::new([0, 0], 1, &[Some(2.0)]).unwrap());
        let root = table.root_height_m();
        let streets = streets();
        let mut on_their_own_floor = 0;
        for walker in streets.walkers() {
            let altitude = |places| street_altitude_m(&table, &streets, walker.id, places);
            if streets.own_floor_m(walker.id).is_some() {
                on_their_own_floor += 1;
                assert_eq!(altitude(NOWHERE), Some(root + 9.65));
                assert_eq!(altitude([ON_THE_MAP; 2]), Some(root + 9.65));
            } else {
                assert_eq!(altitude(NOWHERE), None, "{:?}", walker.id);
                assert_eq!(altitude([NOWHERE[0], ON_THE_MAP]), Some(root + 2.0));
            }
        }
        assert_eq!(on_their_own_floor, 4);
    }

    #[test]
    fn a_piece_that_the_city_does_not_have_is_never_claimed() {
        let mut equipment = CityPieces {
            pieces: &mut PlayPieces::default(),
            named: &[None],
        };
        let seat = Seat {
            piece: Piece(0),
            number: 0,
        };
        assert!(!equipment.claim(seat, CHILD));
    }

    #[test]
    fn whoever_sits_has_the_seat_behind_and_over_their_soles_however_it_leans() {
        let seat = Transform::from_xyz(4.0, 2.0, -3.0)
            .with_rotation(Quat::from_rotation_y(FRAC_PI_2) * Quat::from_rotation_x(0.5));
        let sits = sitting_on(seat, 3.0);
        let from_the_soles = sits
            .compute_affine()
            .inverse()
            .transform_point3(seat.translation);
        assert!((from_the_soles - Vec3::new(0.0, 1.35, 1.02)).length() < 1e-4);
        assert!(sits.rotation.angle_between(seat.rotation) < 1e-3);
    }

    #[test]
    fn a_child_leaves_the_ground_and_comes_back_to_it_without_a_jump() {
        for (on_piece, share) in [
            (OnPiece::GetsOn { done: 0.0 }, 0.0),
            (OnPiece::GetsOn { done: 1.0 }, 1.0),
            (OnPiece::Rides { for_s: 9.0 }, 1.0),
            (OnPiece::GetsOff { done: 0.0 }, 1.0),
            (OnPiece::GetsOff { done: 1.0 }, 0.0),
        ] {
            assert_eq!(share_on_the_seat(on_piece), share, "{on_piece:?}");
        }
    }
}
