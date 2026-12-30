//! Who holds which place on a play piece. A place has one holder, and only they can give it up, so
//! the player and the city's children never sit in one another.

use std::fmt;

/// Whoever can hold a place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::home) enum Actor {
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "the player does not sit on them yet")
    )]
    Player,
    /// By their number among the city's people.
    Resident(u32),
}

/// Why a place was not given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::home) enum SeatRefused {
    TakenBy(Actor),
    /// They hold another place of this piece.
    SitsAlready,
    NoSuchSeat,
}

impl fmt::Display for SeatRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TakenBy(holder) => write!(f, "{holder:?} holds this place"),
            Self::SitsAlready => f.write_str("they hold another place of this piece"),
            Self::NoSuchSeat => f.write_str("the piece has no such place"),
        }
    }
}

impl std::error::Error for SeatRefused {}

#[derive(Clone, Debug)]
pub(super) struct Seats(Vec<Option<Actor>>);

impl Seats {
    pub(super) fn free(count: usize) -> Self {
        Self(vec![None; count])
    }

    /// Asked again by its holder, a place stays theirs.
    pub(super) fn claim(&mut self, seat: usize, who: Actor) -> Result<(), SeatRefused> {
        let holds_another = self
            .0
            .iter()
            .enumerate()
            .any(|(other, holder)| other != seat && *holder == Some(who));
        let place = self.0.get_mut(seat).ok_or(SeatRefused::NoSuchSeat)?;
        match *place {
            Some(holder) if holder != who => Err(SeatRefused::TakenBy(holder)),
            _ if holds_another => Err(SeatRefused::SitsAlready),
            _ => {
                *place = Some(who);
                Ok(())
            }
        }
    }

    /// Whether `who` held a place. Everybody else's stays.
    pub(super) fn leave(&mut self, who: Actor) -> bool {
        let held = self.0.iter_mut().find(|holder| **holder == Some(who));
        held.is_some_and(|holder| holder.take().is_some())
    }

    pub(super) fn holder(&self, seat: usize) -> Option<Actor> {
        self.0.get(seat).copied().flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHILD: Actor = Actor::Resident(7);
    const OTHER: Actor = Actor::Resident(8);

    #[test]
    fn a_place_has_one_holder() {
        let mut seats = Seats::free(2);
        assert_eq!(seats.claim(0, CHILD), Ok(()));
        assert_eq!(
            seats.claim(0, Actor::Player),
            Err(SeatRefused::TakenBy(CHILD))
        );
        assert_eq!(seats.holder(0), Some(CHILD));
        assert_eq!(seats.holder(1), None);
        assert_eq!(seats.claim(1, Actor::Player), Ok(()));
        assert_eq!(seats.holder(1), Some(Actor::Player));
    }

    #[test]
    fn nobody_sits_on_two_places_and_asking_twice_changes_nothing() {
        let mut seats = Seats::free(2);
        assert_eq!(seats.claim(0, CHILD), Ok(()));
        assert_eq!(seats.claim(0, CHILD), Ok(()));
        assert_eq!(seats.claim(1, CHILD), Err(SeatRefused::SitsAlready));
        assert_eq!(seats.holder(1), None);
    }

    #[test]
    fn only_the_holder_gives_a_place_up() {
        let mut seats = Seats::free(1);
        assert_eq!(seats.claim(0, CHILD), Ok(()));
        assert!(!seats.leave(OTHER));
        assert_eq!(seats.holder(0), Some(CHILD));
        assert!(seats.leave(CHILD));
        assert_eq!(seats.claim(0, OTHER), Ok(()));
    }

    #[test]
    fn a_place_that_is_not_there_is_refused() {
        assert_eq!(Seats::free(2).claim(2, CHILD), Err(SeatRefused::NoSuchSeat));
        assert_eq!(Seats::free(2).holder(2), None);
    }
}
