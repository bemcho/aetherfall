//! The children's groups beside the city's playgrounds: a grown person who watches and children who
//! go to the swings, seesaws and roundabouts, move them, get off again and come back.
//!
//! - **Beside the timetable.** The parties of the areas plan their trips ahead. These groups cannot:
//!   how a piece moves and who holds its seats is known only as it happens. So a visit goes on from
//!   picture to picture and asks `Equipment` each time. Nothing of a piece is kept here.
//! - **One seat, one holder.** All children of a play claim their seats before they set off, or none
//!   does. Each seat is given back once its child is clear of it, or at once when the group is no
//!   longer shown.
//! - **They stay by themselves.** No way of the other parties comes near, so nobody has to be avoided.
//! - **Saves** hold nothing of this. A visit to Home begins with every child in its group.

#[path = "playground/plan.rs"]
mod plan;
#[path = "playground/shoves.rs"]
mod shoves;
#[cfg(test)]
#[path = "playground/tests.rs"]
mod tests;
#[path = "playground/visit.rs"]
mod visit;
#[path = "playground/walk.rs"]
mod walk;

use std::f32::consts::TAU;

pub use self::plan::{PlayPlan, PlayPlanError};
use self::{
    plan::{GroupPlan, NamedSeat, PlayPlace},
    visit::{Rules, Visit},
    walk::Standing,
};
use super::{
    Activity, Draw, FreeNumbers, GroupId, HouseholdId, Moment, Ring, Role, SWING_M, Topic, Walker,
    WalkerId, figure_of, grown_height_m, heading,
};
use crate::home::{crowd::Point, walkers::figures::ResidentRules};

pub use super::steps::OnPiece;

/// How long a group waits before it asks again for a piece whose seats were taken.
const ASKS_AGAIN_S: f32 = 5.0;

/// A piece of the playgrounds, by its place in `Playgrounds::pieces`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Piece(pub usize);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seat {
    pub piece: Piece,
    pub number: u8,
}

/// Where a seat is now, over the map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeatSpot {
    pub at: Point,
    /// Where one stands before and after.
    pub step_on_from: Point,
    /// The way in which the sitter looks, of length 1.
    pub looks: Point,
}

impl SeatSpot {
    /// The place to stand on the other side of the line in which the sitter looks.
    fn across(&self) -> Point {
        let [east, south] = [0, 1].map(|axis| self.step_on_from[axis] - self.at[axis]);
        let ahead = east * self.looks[0] + south * self.looks[1];
        [
            self.at[0] + 2.0 * ahead * self.looks[0] - east,
            self.at[1] + 2.0 * ahead * self.looks[1] - south,
        ]
    }
}

/// The pieces as the children use them. Whoever holds a seat may ask about it and shove its piece.
pub trait Equipment {
    /// Whether `who` holds `seat` now.
    fn claim(&mut self, seat: Seat, who: WalkerId) -> bool;
    fn release(&mut self, seat: Seat, who: WalkerId);
    fn spot(&self, seat: Seat) -> SeatSpot;
    /// Whether it is slow and level enough to get on or off.
    fn is_calm(&self, piece: Piece) -> bool;
    fn speed_rad_s(&self, piece: Piece) -> f32;
    fn shove(&mut self, piece: Piece, more_rad_s: f32);
}

/// A child of a group.
#[derive(Debug)]
struct Child {
    walker: Walker,
    /// Its place in the group.
    home: Standing,
    /// How many visits the group had made when it last went.
    last_went: u64,
}

/// One thing the children of a group do together.
#[derive(Debug)]
struct Play {
    place: PlayPlace,
    /// The sets of seats for its crew, in the order of its ways.
    choices: Vec<Vec<Seat>>,
}

#[derive(Clone, Copy, Debug)]
struct Times {
    rests_s: [u16; 2],
    rides_s: [u16; 2],
    patience_s: f32,
}

#[derive(Debug)]
struct Group {
    minder: Walker,
    minds_at: Standing,
    children: Vec<Child>,
    /// The height of their floor over the city's root, where the walk map has none for them.
    floor_m: Option<f32>,
    plays: Vec<Play>,
    draw: Draw,
    /// How many visits it has begun.
    visits: u64,
    visit: Option<Visit>,
    /// When it next goes to a piece.
    rests_until_s: f32,
}

/// All groups beside the playgrounds.
#[derive(Debug)]
pub(super) struct Playgrounds {
    groups: Vec<Group>,
    /// The names of the pieces, as their owner has them.
    pieces: Vec<String>,
    times: Times,
    swing_m: f32,
}

impl Playgrounds {
    /// The groups of `plan`, with numbers from `free` on, at 0 on the walk clock.
    pub fn of(plan: PlayPlan, mut free: FreeNumbers, residents: &ResidentRules) -> Self {
        let times = Times {
            rests_s: plan.rests_s,
            rides_s: plan.rides_s,
            patience_s: plan.patience_s.into(),
        };
        let mut pieces = Vec::new();
        let mut groups = Vec::with_capacity(plan.groups.len());
        for group in plan.groups {
            let people = people_of(&group, free, residents);
            free = free.after(&people);
            groups.push(Group::of(group, people, &mut pieces, times, residents));
        }
        Self {
            groups,
            pieces,
            times,
            swing_m: residents.metres(SWING_M),
        }
    }

    pub fn pieces(&self) -> &[String] {
        &self.pieces
    }

    pub fn walkers(&self) -> impl Iterator<Item = &Walker> {
        self.groups.iter().flat_map(Group::walkers)
    }

    pub fn groups(&self) -> usize {
        self.groups.len()
    }

    /// The group of `walker` and their place in it, the first being who watches. None when they are
    /// of no group here.
    pub fn place_of(&self, walker: WalkerId) -> Option<(usize, usize)> {
        let mut groups = self.groups.iter().enumerate();
        groups.find_map(|(index, group)| {
            let place = usize::from(walker.0.checked_sub(group.minder.id.0)?);
            (place <= group.children.len()).then_some((index, place))
        })
    }

    /// The height over the city's root of the floor that this group alone stands on. None where the
    /// walk map has their ground.
    pub fn floor_m(&self, group: usize) -> Option<f32> {
        self.groups[group].floor_m
    }

    pub fn moment(&self, (group, place): (usize, usize), clock_s: f32) -> Moment {
        self.groups[group].moment(place, clock_s)
    }

    /// The seat `walker` is on or on its way onto or off, and how.
    pub fn ride_of(&self, walker: WalkerId, clock_s: f32) -> Option<(Seat, OnPiece)> {
        let (group, place) = self.place_of(walker)?;
        let visit = self.groups[group].visit.as_ref()?;
        visit.ride(place.checked_sub(1)?, clock_s)
    }

    /// Brings every group to `clock_s`, which never runs back. `shown` says for each whether it
    /// shows.
    pub fn advance(
        &mut self,
        clock_s: f32,
        shown: impl IntoIterator<Item = bool>,
        equipment: &mut impl Equipment,
    ) {
        for (group, is_shown) in self.groups.iter_mut().zip(shown) {
            if is_shown {
                group.go_on(self.times, self.swing_m, equipment, clock_s);
            } else {
                group.go_home_unseen(self.times, equipment, clock_s);
            }
        }
    }
}

/// Who watches and then the children of `plan`, in unlike figures.
fn people_of(plan: &GroupPlan, free: FreeNumbers, residents: &ResidentRules) -> Vec<Walker> {
    let children = std::iter::repeat_n(Role::Child, plan.children.into());
    let mut worn = Vec::new();
    std::iter::once(Role::Adult)
        .chain(children)
        .enumerate()
        .map(|(place, role)| {
            let id = free.walker(place);
            let figure = figure_of(id, role, &worn, residents);
            worn.push(figure);
            let height_m = match role {
                Role::Adult => grown_height_m(id, &[], &residents.heights),
                Role::Child | Role::Dog => residents.figures[figure].height_m,
            };
            Walker {
                household: Some(HouseholdId(free.household)),
                group: Some(GroupId(free.group)),
                gait_offset: Draw::of(Topic::Gait).nth(id.0.into()).unit(),
                ..Walker::dressed(id, role, figure, height_m, residents)
            }
        })
        .collect()
}

impl Play {
    /// `pieces` gets the names that are not in it yet.
    fn of(place: PlayPlace, pieces: &mut Vec<String>) -> Self {
        let mut seat_of = |named: &NamedSeat| Seat {
            piece: piece_named(named.piece, pieces),
            number: named.seat,
        };
        let choices = place.choices();
        let choices = choices
            .iter()
            .map(|seats| seats.iter().map(&mut seat_of).collect())
            .collect();
        Self { place, choices }
    }
}

fn piece_named(name: &str, pieces: &mut Vec<String>) -> Piece {
    let known = pieces.iter().position(|piece| piece == name);
    Piece(known.unwrap_or_else(|| {
        pieces.push(name.to_owned());
        pieces.len() - 1
    }))
}

impl Group {
    fn of(
        plan: GroupPlan,
        people: Vec<Walker>,
        pieces: &mut Vec<String>,
        times: Times,
        residents: &ResidentRules,
    ) -> Self {
        let mut people = people.into_iter();
        let minder = people.next().expect("somebody watches every group");
        let children: Vec<Walker> = people.collect();
        let draw = Draw::of(Topic::Playground).nth(minder.id.0.into());
        let reaches_m: Vec<f32> = std::iter::once(&minder)
            .chain(&children)
            .map(|one| one.reach_m)
            .collect();
        let ring = Ring::round(
            &reaches_m,
            draw.on(Topic::RingTurn).unit() * TAU,
            f32::INFINITY,
            residents.body_room.shoulders_m,
        );
        let standing = |seat| {
            let at = ring.seat_at(plan.at, seat);
            Standing {
                at,
                facing: heading(at, plan.at).expect("a ring of two or more has a width"),
                since_s: 0.0,
            }
        };
        let children = children.into_iter().zip(1..).map(|(walker, seat)| Child {
            walker,
            home: standing(seat),
            last_went: 0,
        });
        Self {
            minds_at: standing(0),
            minder,
            children: children.collect(),
            floor_m: plan.floor.map(|floor| floor.height_m),
            plays: plan
                .plays
                .into_iter()
                .map(|place| Play::of(place, pieces))
                .collect(),
            draw,
            visits: 0,
            visit: None,
            rests_until_s: draw.on(Topic::Pause).nth(0).within(times.rests_s),
        }
    }

    fn walkers(&self) -> impl Iterator<Item = &Walker> {
        let children = self.children.iter().map(|child| &child.walker);
        std::iter::once(&self.minder).chain(children)
    }

    fn moment(&self, place: usize, clock_s: f32) -> Moment {
        let Some(number) = place.checked_sub(1) else {
            return self.minds_at.moment(Activity::Wait, clock_s, f32::INFINITY);
        };
        let home = &self.children[number].home;
        let visit = self.visit.as_ref();
        visit
            .and_then(|visit| visit.moment(number, home, clock_s))
            .unwrap_or_else(|| home.moment(Activity::Play, clock_s, f32::INFINITY))
    }

    fn go_on(&mut self, times: Times, swing_m: f32, equipment: &mut impl Equipment, clock_s: f32) {
        let Some(visit) = &mut self.visit else {
            if clock_s >= self.rests_until_s {
                self.set_off(equipment, clock_s);
            }
            return;
        };
        let rules = Rules {
            play: &self.plays[visit.play()],
            children: &self.children,
            swing_m,
            ride_s: self
                .draw
                .on(Topic::Play)
                .nth(self.visits)
                .within(times.rides_s),
            patience_s: times.patience_s,
        };
        visit.go_on(&rules, equipment, clock_s);
        if visit.is_over(clock_s) {
            self.settle_down(times, clock_s);
        }
    }

    /// Begins a visit to the first of its pieces that is free, in an order of its own each time.
    fn set_off(&mut self, equipment: &mut impl Equipment, clock_s: f32) {
        let first = self.draw.nth(self.visits).below(self.plays.len());
        let plays = (0..self.plays.len()).map(|next| (first + next) % self.plays.len());
        for number in plays {
            let play = &self.plays[number];
            let crew = self.next_to_go(play.place.crew());
            let visit = Visit::claimed(number, play, &self.children, &crew, equipment, clock_s);
            if let Some(visit) = visit {
                self.visits += 1;
                for child in crew {
                    self.children[child].last_went = self.visits;
                }
                self.visit = Some(visit);
                return;
            }
        }
        self.rests_until_s = clock_s + ASKS_AGAIN_S;
    }

    /// The `count` children who have not been on a piece for longest.
    fn next_to_go(&self, count: usize) -> Vec<usize> {
        let mut children: Vec<usize> = (0..self.children.len()).collect();
        children.sort_by_key(|&child| self.children[child].last_went);
        children.truncate(count);
        children
    }

    /// The children of the last visit stand in the group again from `clock_s` on.
    fn settle_down(&mut self, times: Times, clock_s: f32) {
        for child in self.visit.take().iter().flat_map(Visit::children) {
            self.children[child].home.since_s = clock_s;
        }
        let rests_s = self.draw.on(Topic::Pause).nth(self.visits);
        self.rests_until_s = clock_s + rests_s.within(times.rests_s);
    }

    /// Whoever is away stands in the group again. Only for a group that nobody sees.
    fn go_home_unseen(&mut self, times: Times, equipment: &mut impl Equipment, clock_s: f32) {
        if let Some(visit) = &mut self.visit {
            visit.give_the_seats_back(equipment);
            self.settle_down(times, clock_s);
        }
    }
}
