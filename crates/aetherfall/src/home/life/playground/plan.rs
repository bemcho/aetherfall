//! `data/home/playgrounds.ron`: where the children's groups stay and the way from there to each seat
//! of the pieces beside them.

use std::{error::Error, f32::consts::TAU, fmt};

use serde::Deserialize;

use super::{SeatSpot, shoves::Kind};
use crate::home::{
    crowd::{Point, distance},
    walkers::life::MAX_GROUP,
};

const PLAYGROUNDS_RON: &str = include_str!("../../../../../../data/home/playgrounds.ron");
/// The seats of a roundabout, evenly round it.
const STOOLS: u8 = 4;
/// Somebody who goes round a roundabout is told a new way at least this often.
const RING_LEG_RAD: f32 = TAU / 24.0;

/// The groups of the city's playgrounds.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlayPlan {
    pub(super) rests_s: [u16; 2],
    pub(super) rides_s: [u16; 2],
    pub(super) patience_s: u16,
    pub(super) groups: Vec<GroupPlan>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct GroupPlan {
    pub name: String,
    pub at: Point,
    pub children: u8,
    /// Where the walk map has no ground for them.
    #[serde(default)]
    pub floor: Option<OwnFloor>,
    pub plays: Vec<PlayPlace>,
}

/// The level floor of one group, measured in the city itself.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct OwnFloor {
    /// Over the city's root, in its units.
    pub height_m: f32,
    /// The folder of the city it was measured in. In another one it has to be measured again.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "a test compares it with the installed city")
    )]
    pub measured_on: String,
}

/// One thing that children do together, each on a seat.
#[derive(Clone, Debug, Deserialize)]
pub(super) enum PlayPlace {
    Swings(Vec<SeatWay>),
    Seesaw(Vec<SeatWay>),
    Roundabout(RoundaboutWay),
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SeatWay {
    pub piece: String,
    pub seat: u8,
    #[serde(default)]
    pub side: Side,
    /// From the group to the gate, where it ends.
    pub way: Vec<Point>,
    /// On from the gate once the piece is calm.
    #[serde(default)]
    pub lane: Vec<Point>,
}

/// From which side of a piece one gets on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub(super) enum Side {
    /// Where the piece says.
    #[default]
    AsNamed,
    /// Across the line in which the sitter looks.
    Opposite,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RoundaboutWay {
    pub piece: String,
    pub middle: Point,
    pub walk: f32,
    pub open: [i16; 2],
    pub ways: Vec<Vec<Point>>,
}

/// A seat by the name of its piece.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct NamedSeat<'a> {
    pub piece: &'a str,
    pub seat: u8,
}

impl PlayPlace {
    pub fn kind(&self) -> Kind {
        match self {
            Self::Swings(_) => Kind::Swing,
            Self::Seesaw(_) => Kind::Seesaw,
            Self::Roundabout(_) => Kind::Roundabout,
        }
    }

    /// How many children it takes.
    pub fn crew(&self) -> usize {
        self.ways().len()
    }

    /// The way of each of the crew from the group to its gate.
    pub fn ways(&self) -> Vec<&[Point]> {
        match self {
            Self::Swings(seats) | Self::Seesaw(seats) => {
                seats.iter().map(|seat| seat.way.as_slice()).collect()
            }
            Self::Roundabout(round) => round.ways.iter().map(Vec::as_slice).collect(),
        }
    }

    /// The sets of seats that the crew may take, in the order of its ways. On a roundabout they sit
    /// side by side, wherever it has stopped.
    pub fn choices(&self) -> Vec<Vec<NamedSeat<'_>>> {
        match self {
            Self::Swings(seats) | Self::Seesaw(seats) => {
                let named = seats.iter().map(|seat| NamedSeat {
                    piece: &seat.piece,
                    seat: seat.seat,
                });
                vec![named.collect()]
            }
            Self::Roundabout(round) => (0..STOOLS)
                .map(|first| {
                    let stools = (first..).take(round.ways.len());
                    stools
                        .map(|stool| NamedSeat {
                            piece: &round.piece,
                            seat: stool % STOOLS,
                        })
                        .collect()
                })
                .collect(),
        }
    }

    /// Where the crew's number `index` stands before and after, on a seat that is at `spot`.
    pub fn stands_at(&self, index: usize, spot: &SeatSpot) -> Point {
        match self {
            Self::Swings(seats) | Self::Seesaw(seats) => match seats[index].side {
                Side::AsNamed => spot.step_on_from,
                Side::Opposite => spot.across(),
            },
            Self::Roundabout(_) => spot.step_on_from,
        }
    }

    /// Whether somebody can stand at `place` to get on or off.
    pub fn is_open(&self, place: Point) -> bool {
        match self {
            Self::Swings(_) | Self::Seesaw(_) => true,
            Self::Roundabout(round) => round.open_angle(place).is_some(),
        }
    }

    /// The way of the crew's number `index` from its gate to `place`, where it gets on.
    pub fn way_from_gate(&self, index: usize, place: Point) -> Vec<Point> {
        let gate = self.gate(index);
        match self {
            Self::Swings(seats) | Self::Seesaw(seats) => {
                let lane = seats[index].lane.iter().copied();
                std::iter::once(gate).chain(lane).chain([place]).collect()
            }
            Self::Roundabout(round) => round.round_to(gate, place),
        }
    }

    /// The way from `here`, beside the piece, to `place`, where one gets on now.
    pub fn beside(&self, here: Point, place: Point) -> Vec<Point> {
        match self {
            Self::Swings(_) | Self::Seesaw(_) => vec![here, place],
            Self::Roundabout(round) => round.round_to(here, place),
        }
    }

    /// The way home from `here`, where the crew's number `index` got off or waits to get on.
    pub fn way_home_from_seat(&self, index: usize, here: Point, home: Point) -> Vec<Point> {
        let mut way = self.way_from_gate(index, here);
        way.reverse();
        way.extend(self.way_home_from_gate(index, home).into_iter().skip(1));
        way
    }

    /// The way home from the gate of the crew's number `index`.
    pub fn way_home_from_gate(&self, index: usize, home: Point) -> Vec<Point> {
        let back = self.ways()[index].iter().rev().copied();
        back.chain([home]).collect()
    }

    /// The last point of the way of the crew's number `index`.
    fn gate(&self, index: usize) -> Point {
        *self.ways()[index]
            .last()
            .expect("the plan is refused when a way has no point")
    }
}

impl RoundaboutWay {
    /// The angle of `place` round the middle, from east towards south, inside `open`. None where
    /// there is no room.
    fn open_angle(&self, [east, south]: Point) -> Option<f32> {
        let [from, to] = self.open.map(|degrees| f32::from(degrees).to_radians());
        let angle = (south - self.middle[1]).atan2(east - self.middle[0]);
        let inside = from + (angle - from).rem_euclid(TAU);
        (inside <= to).then_some(inside)
    }

    /// From `here` to `place` round the deck, never through the part without room. Where one of them
    /// has none itself, the way is straight.
    fn round_to(&self, here: Point, place: Point) -> Vec<Point> {
        let ends = [here, place].map(|end| self.open_angle(end));
        let [Some(from), Some(to)] = ends else {
            return vec![here, place];
        };
        let legs = ((to - from).abs() / RING_LEG_RAD).ceil().max(1.0) as u16;
        let on_the_ring = (0..=legs).map(|leg| {
            let angle = from + (to - from) * f32::from(leg) / f32::from(legs);
            let (sin, cos) = angle.sin_cos();
            [
                self.middle[0] + self.walk * cos,
                self.middle[1] + self.walk * sin,
            ]
        });
        std::iter::once(here)
            .chain(on_the_ring)
            .chain([place])
            .collect()
    }
}

/// What is wrong with a `playgrounds.ron`.
#[derive(Debug)]
pub enum PlayPlanError {
    Syntax(ron::error::SpannedError),
    /// A span of seconds that runs back, or a wait that is none.
    Time(&'static str),
    /// A group with nobody to play, or more than walk together.
    GroupSize {
        group: String,
        children: u8,
    },
    /// A play that nobody has a way to, or that takes more children than the group has.
    CrewSize {
        group: String,
        crew: usize,
    },
    /// A way without a point.
    NoWay {
        group: String,
    },
    /// A floor at no height.
    Floor {
        group: String,
    },
    /// A roundabout whose circle or whose open part is none, or with a gate where there is no room.
    Ring {
        group: String,
        piece: String,
    },
}

impl fmt::Display for PlayPlanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(error) => write!(f, "{error}"),
            Self::Time(name) => write!(f, "{name} is no span of time"),
            Self::GroupSize { group, children } => {
                write!(f, "the group {group} has {children} children")
            }
            Self::CrewSize { group, crew } => {
                write!(
                    f,
                    "a play of the group {group} is for {crew} of its children"
                )
            }
            Self::NoWay { group } => write!(f, "a way of the group {group} has no point"),
            Self::Floor { group } => write!(f, "the floor of the group {group} has no height"),
            Self::Ring { group, piece } => write!(
                f,
                "the group {group} cannot go round the roundabout {piece} as its circle says"
            ),
        }
    }
}

impl Error for PlayPlanError {}

impl PlayPlan {
    pub fn parse(text: &str) -> Result<Self, PlayPlanError> {
        let plan: Self = ron::from_str(text).map_err(PlayPlanError::Syntax)?;
        plan.check_times()?;
        plan.groups.iter().try_for_each(GroupPlan::check)?;
        Ok(plan)
    }

    /// The plan the game is built with. Its test reads it, so a fault never ships.
    pub fn shipped() -> Self {
        Self::parse(PLAYGROUNDS_RON).unwrap_or_else(|error| panic!("playgrounds.ron: {error}"))
    }

    fn check_times(&self) -> Result<(), PlayPlanError> {
        for (name, [low, high]) in [("rests_s", self.rests_s), ("rides_s", self.rides_s)] {
            if low == 0 || high < low {
                return Err(PlayPlanError::Time(name));
            }
        }
        if self.patience_s == 0 {
            return Err(PlayPlanError::Time("patience_s"));
        }
        Ok(())
    }
}

impl GroupPlan {
    fn check(&self) -> Result<(), PlayPlanError> {
        let group = || self.name.clone();
        // One more watches.
        let people = usize::from(self.children) + 1;
        if self.children == 0 || people > MAX_GROUP {
            return Err(PlayPlanError::GroupSize {
                group: group(),
                children: self.children,
            });
        }
        if let Some(floor) = &self.floor
            && !floor.height_m.is_finite()
        {
            return Err(PlayPlanError::Floor { group: group() });
        }
        for play in &self.plays {
            let crew = play.crew();
            if crew == 0 || crew > usize::from(self.children) {
                return Err(PlayPlanError::CrewSize {
                    group: group(),
                    crew,
                });
            }
            if play.ways().iter().any(|way| way.is_empty()) {
                return Err(PlayPlanError::NoWay { group: group() });
            }
            if let PlayPlace::Roundabout(round) = play
                && !round.is_sound()
            {
                return Err(PlayPlanError::Ring {
                    group: group(),
                    piece: round.piece.clone(),
                });
            }
        }
        Ok(())
    }
}

impl RoundaboutWay {
    fn is_sound(&self) -> bool {
        let [from, to] = self.open.map(i32::from);
        let is_a_part = from < to && to - from < 360;
        let has_room = |way: &Vec<Point>| {
            way.last().is_some_and(|&gate| {
                self.open_angle(gate).is_some() && distance(gate, self.middle) > 0.0
            })
        };
        self.walk.is_finite() && self.walk > 0.0 && is_a_part && self.ways.iter().all(has_room)
    }
}
