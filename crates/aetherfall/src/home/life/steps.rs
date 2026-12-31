//! How a companion gets from standing at one stop to standing at the next: the first and the last
//! step of each of its walks, its turns on the spot at both ends, and what its figure is told all
//! the while. Everything here follows from the walk clock alone. Times are from the trip's start.

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};

use super::{
    Activity, Pose,
    bench::{BenchPlace, GET_UP_S, TURN_ROUND_S, TurnRound},
    row::{HALT_COVERS, RowWalk, SET_OFF_COVERS, halt_way, set_off_way, share_at},
    track::{Track, left_angle, share_between, turned},
};
use crate::home::crowd::Point;

const QUARTER_TURN_S: f32 = 0.9;
const HALF_TURN_S: f32 = 1.5;
/// A smaller angle is no turn.
const SMALLEST_TURN_RAD: f32 = PI / 180.0;
/// A quarter turn that rounding leaves a hair over one is still one.
const ANGLE_SLACK_RAD: f32 = 1e-4;
/// The time over which a dog's walk comes and goes over standing.
const PAWS_EASE_S: f32 = 0.2;
/// The strides a dog takes on the spot in a quarter turn.
const STRIDES_A_QUARTER_TURN: f32 = 1.0;
/// From this angle on a dog shows its whole walk as it steps round. In a smaller turn it takes less
/// than half a stride and lifts its paws the less, or it would stand still in mid-step.
const WHOLE_STEPS_FROM_RAD: f32 = FRAC_PI_4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Foot {
    Left,
    Right,
}

impl Foot {
    /// The phase of the walk at which setting off with this foot first ends.
    fn set_off_ends_at(self) -> f32 {
        match self {
            Self::Left => 0.25,
            Self::Right => 0.75,
        }
    }

    /// The foot that halts a walk from `phase`, which is a whole or a half cycle.
    fn halting_from(phase: f32) -> Self {
        if phase.fract() < 0.25 {
            Self::Left
        } else {
            Self::Right
        }
    }
}

/// How long children take to get onto a play piece and off it.
pub const GETS_ON_PIECE_S: f32 = 2.0;
pub const GETS_OFF_PIECE_S: f32 = 1.8;

/// How somebody is on a play piece.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OnPiece {
    /// From standing before the seat.
    GetsOn { done: f32 },
    /// Seated: how long already.
    Rides { for_s: f32 },
    /// To standing there again.
    GetsOff { done: f32 },
}

/// How a walker's figure moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gait {
    /// On its feet: how long already, and how long still.
    Stands {
        for_s: f32,
        left_s: f32,
    },
    /// Turning on the spot by `angle` radians, to its left when more than 0.
    Turns {
        angle: f32,
        done: f32,
    },
    SetsOff {
        first: Foot,
        done: f32,
    },
    /// `cycles` counts whole strides from the walk's phase 0.
    Walks {
        cycles: f32,
        for_s: f32,
        left_s: f32,
    },
    Halts {
        first: Foot,
        done: f32,
    },
    /// Turning its back to a bench by `angle` radians, as in `Turns`, and stepping back to the seat.
    TurnsToSit {
        angle: f32,
        done: f32,
    },
    SitsDown {
        done: f32,
    },
    /// Seated: how much of a piece of the visit has passed.
    Sits {
        done: f32,
    },
    /// From a bench.
    GetsUp {
        done: f32,
    },
    /// A dog's walk, `strides` past what the way it covers tells, over standing by `share`.
    OnPaws {
        strides: f32,
        share: f32,
    },
    /// On a swing, a seesaw or a roundabout.
    OnPiece(OnPiece),
    /// Its stride follows the way it covers: players, a hall's crew.
    Follows,
}

impl Gait {
    /// The same for somebody who stays on their feet where others sit.
    pub fn without_a_seat(self) -> Self {
        match self {
            Self::TurnsToSit { angle, done } => Self::Turns { angle, done },
            Self::SitsDown { .. } | Self::Sits { .. } | Self::GetsUp { .. } => Self::Stands {
                for_s: 0.0,
                left_s: 0.0,
            },
            other => other,
        }
    }
}

/// How far round a turn clip turns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnClip {
    Quarter,
    Half,
}

impl TurnClip {
    /// The clip that shows a turn by `angle` radians.
    pub fn for_angle(angle: f32) -> Self {
        if angle.abs() <= FRAC_PI_2 + ANGLE_SLACK_RAD {
            Self::Quarter
        } else {
            Self::Half
        }
    }

    pub fn angle(self) -> f32 {
        match self {
            Self::Quarter => FRAC_PI_2,
            Self::Half => PI,
        }
    }

    pub fn lasts_s(self) -> f32 {
        match self {
            Self::Quarter => QUARTER_TURN_S,
            Self::Half => HALF_TURN_S,
        }
    }
}

/// A turn on the spot from one way of facing to another, the shorter way round.
#[derive(Clone, Copy, Debug)]
pub(super) struct Turn {
    from: Point,
    to: Point,
    /// To the left, counterclockwise seen from above, when more than 0.
    angle: f32,
}

impl Turn {
    pub fn between(from: Point, to: Point) -> Self {
        let angle = left_angle(from, to);
        Self {
            from,
            to,
            angle: if angle.abs() < SMALLEST_TURN_RAD {
                0.0
            } else {
                angle
            },
        }
    }

    pub fn lasts_s(&self) -> f32 {
        if self.angle == 0.0 {
            0.0
        } else {
            TurnClip::for_angle(self.angle).lasts_s()
        }
    }

    /// The way it faces at `at_s` when it turns from `starts_s` on, and its gait while it does.
    fn at(&self, starts_s: f32, at_s: f32) -> (Point, Option<Gait>) {
        let lasts_s = self.lasts_s();
        if at_s >= starts_s + lasts_s {
            return (self.to, None);
        }
        if at_s < starts_s {
            return (self.from, None);
        }
        let done = (at_s - starts_s) / lasts_s;
        let turning = Gait::Turns {
            angle: self.angle,
            done,
        };
        (turned(self.from, self.angle * smooth(done)), Some(turning))
    }
}

/// The share of a dog's walk over standing, `from_rest_s` after it stood or before it will.
fn paws_share(from_rest_s: f32) -> f32 {
    (from_rest_s / PAWS_EASE_S).clamp(0.0, 1.0)
}

/// The most of its walk that a dog shows in a turn by `angle`: none without a turn.
fn stepping_share(angle: f32) -> f32 {
    (angle.abs() / WHOLE_STEPS_FROM_RAD).min(1.0)
}

fn strides_on_the_spot(angle: f32) -> f32 {
    angle.abs() / FRAC_PI_2 * STRIDES_A_QUARTER_TURN
}

pub(super) fn smooth(share: f32) -> f32 {
    share * share * (3.0 - 2.0 * share)
}

/// The cycles walked between the two steps: the nearest to `between` that bring the walk to where
/// a halt can begin.
fn cycles_between_steps(between: f32) -> f32 {
    0.25 + 0.5 * ((between - 0.25) * 2.0).round().max(0.0)
}

/// What a person's first and last step are made of.
#[derive(Clone, Copy, Debug)]
pub(super) struct Stepper {
    /// How far one cycle of its walk carries it.
    pub cycle_m: f32,
    pub first: Foot,
}

impl Stepper {
    pub fn of(cycle_m: f32, gait_offset: f32) -> Self {
        let first = if gait_offset < 0.5 {
            Foot::Left
        } else {
            Foot::Right
        };
        Self { cycle_m, first }
    }

    /// How far along the route one cycle of its walk goes at either end of `along_m`.
    fn strides_m(self, track: &Track, along_m: [f32; 2]) -> [f32; 2] {
        along_m.map(|along_m| self.cycle_m / track.walked_per_along(along_m))
    }
}

/// A person's own steps in the walk of its row.
#[derive(Clone, Copy, Debug)]
struct Steps {
    first: Foot,
    /// Its stride as a share of the row's longest, where it sets off and where it halts.
    shares: [f32; 2],
    /// When its first step has ended and when its last one begins, and how far it has walked then.
    walks_s: [f32; 2],
    walks_m: [f32; 2],
    /// The cycles of the walk between the steps.
    cycles: f32,
}

impl Steps {
    fn of(stepper: Stepper, track: &Track, row: &RowWalk) -> Self {
        let own_m = stepper.strides_m(track, row.along_m);
        let shares = [0, 1].map(|end| (own_m[end] / row.strides_m[end]).min(1.0));
        let walks_s = [
            row.leaves_s + row.set_off_s() * share_at(set_off_way, SET_OFF_COVERS * shares[0]),
            row.stands_s - row.halt_s() * share_at(halt_way, HALT_COVERS * shares[1]),
        ];
        let walks_m = walks_s.map(|at_s| track.walked_at(row.along_at(at_s)));
        Self {
            first: stepper.first,
            shares,
            walks_s,
            walks_m,
            cycles: cycles_between_steps((walks_m[1] - walks_m[0]) / stepper.cycle_m),
        }
    }

    /// Its gait at `at_s`, when it has walked `walked_m`. Its feet go by the way it covers, so its
    /// steps are over the sooner, and begin the later, the shorter its stride is in its row.
    fn gait(&self, row: &RowWalk, at_s: f32, walked_m: f32) -> Gait {
        let [sets_off_until_s, halts_from_s] = self.walks_s;
        let halts_from_phase = self.first.set_off_ends_at() + self.cycles;
        if at_s < sets_off_until_s {
            let row_done = (at_s - row.leaves_s) / row.set_off_s();
            Gait::SetsOff {
                first: self.first,
                done: share_at(set_off_way, set_off_way(row_done) / self.shares[0]),
            }
        } else if at_s >= halts_from_s {
            let row_left = (row.stands_s - at_s) / row.halt_s();
            Gait::Halts {
                first: Foot::halting_from(halts_from_phase),
                done: 1.0 - share_at(halt_way, halt_way(row_left) / self.shares[1]),
            }
        } else {
            let walked = share_between(self.walks_m, walked_m);
            Gait::Walks {
                cycles: self.first.set_off_ends_at() + self.cycles * walked,
                for_s: at_s - sets_off_until_s,
                left_s: halts_from_s - at_s,
            }
        }
    }
}

/// A companion's walk through one stage of a trip, from standing to standing: on its own way, as far
/// along the route as its row is.
#[derive(Debug)]
pub(super) struct Walk {
    pub row: RowWalk,
    /// None for a dog, and in a row that takes no steps.
    steps: Option<Steps>,
}

impl Walk {
    pub fn of(track: &Track, row: RowWalk, stepper: Option<Stepper>) -> Self {
        let steps = stepper
            .filter(|_| row.has_steps())
            .map(|stepper| Steps::of(stepper, track, &row));
        Self { row, steps }
    }

    /// How far it has walked at `at_s`, from when it leaves until it stands, and its gait there.
    pub(super) fn at(&self, track: &Track, at_s: f32) -> (f32, Gait) {
        let walked_m = track.walked_at(self.row.along_at(at_s));
        let gait = self
            .steps
            .map_or(Gait::Follows, |steps| steps.gait(&self.row, at_s, walked_m));
        (walked_m, gait)
    }
}

/// How somebody turns once at its place.
#[derive(Clone, Copy, Debug)]
pub(super) enum Arriving {
    /// To its companions.
    Turns(Turn),
    /// Its back to the bench it will sit on.
    TurnsToSit(TurnRound),
}

impl Arriving {
    pub fn lasts_s(&self) -> f32 {
        match self {
            Self::Turns(turn) => turn.lasts_s(),
            Self::TurnsToSit(_) => TURN_ROUND_S,
        }
    }

    fn stepping_share(&self) -> f32 {
        match self {
            Self::Turns(turn) => stepping_share(turn.angle),
            // Its back to the bench is half a turn.
            Self::TurnsToSit(_) => 1.0,
        }
    }
}

/// One companion's trip: its own way, its walks on it between the party's waits, and the turns at
/// both ends.
#[derive(Debug)]
pub(super) struct Itinerary {
    pub track: Track,
    /// None for a dog, which takes no first or last step of its own.
    stepper: Option<Stepper>,
    /// How far ahead and behind it looks as it walks, so that it swings round a corner.
    swing_m: f32,
    pub walks: Vec<Walk>,
    /// How long it takes to get up from a bench before it leaves, else 0.
    gets_up_s: f32,
    pub leaving: Turn,
    pub arriving: Arriving,
}

impl Itinerary {
    /// A way not yet walked, from standing as `stood` to standing as `stands`.
    pub fn new(
        track: Track,
        stepper: Option<Stepper>,
        swing_m: f32,
        [stood, stands]: [Point; 2],
    ) -> Self {
        let [first_way, last_way] =
            [0.0, track.length_m()].map(|walked_m| track.swung_heading_at(walked_m, swing_m));
        Self {
            gets_up_s: 0.0,
            leaving: Turn::between(stood, first_way),
            arriving: Arriving::Turns(Turn::between(last_way, stands)),
            track,
            stepper,
            swing_m,
            walks: Vec::new(),
        }
    }

    /// The same trip for somebody who gets up from a bench first.
    pub fn leaving_a_bench(self) -> Self {
        Self {
            gets_up_s: GET_UP_S,
            ..self
        }
    }

    /// The same trip for somebody who will sit on a bench, at `place`.
    pub fn reaching_a_bench(self, place: BenchPlace) -> Self {
        let came = self
            .track
            .swung_heading_at(self.track.length_m(), self.swing_m);
        Self {
            arriving: Arriving::TurnsToSit(TurnRound::after(came, place)),
            ..self
        }
    }

    /// The stretch of the route it walks `back_m` behind a front that goes from `from_m` to `to_m`.
    /// None when all of that lies before or past its own way.
    pub fn along_behind(&self, back_m: f32, [from_m, to_m]: [f32; 2]) -> Option<[f32; 2]> {
        let along_m = [
            (from_m - back_m).max(self.track.leaves_seat_m()),
            (to_m - back_m).min(self.track.seated_m()),
        ];
        (along_m[0] < along_m[1]).then_some(along_m)
    }

    /// How far along the route one cycle of its walk goes at either end of `along_m`. None for a
    /// dog.
    pub fn strides_m(&self, along_m: [f32; 2]) -> Option<[f32; 2]> {
        Some(self.stepper?.strides_m(&self.track, along_m))
    }

    /// Its next walk, in `row`.
    pub fn walk_in(&mut self, row: RowWalk) {
        self.walks.push(Walk::of(&self.track, row, self.stepper));
    }

    /// How long it gets up and turns before the walk that it takes next: only its first begins so.
    pub fn turns_first_s(&self) -> f32 {
        if self.walks.is_empty() {
            self.gets_up_s + self.leaving.lasts_s()
        } else {
            0.0
        }
    }

    /// When it leaves its place.
    pub fn leaves_s(&self) -> f32 {
        self.walks.first().map_or(0.0, |walk| walk.row.leaves_s)
    }

    /// When it stands at its place at the next stop.
    pub fn seated_s(&self) -> f32 {
        self.walks.last().map_or(0.0, |walk| walk.row.stands_s)
    }

    /// When it is `along_m` along the route.
    #[cfg(test)]
    pub fn reaches_s(&self, along_m: f32) -> f32 {
        let index = self
            .walks
            .partition_point(|walk| walk.row.along_m[1] < along_m);
        // The last walk, should rounding leave `along_m` a hair past its end.
        let walk = &self.walks[index.min(self.walks.len() - 1)];
        walk.row.reaches_s(along_m)
    }

    /// How far along the route it is at `at_s`.
    pub fn along_at(&self, at_s: f32) -> f32 {
        let begun = self.walks.partition_point(|walk| walk.row.leaves_s <= at_s);
        let walk = begun.checked_sub(1).map(|index| &self.walks[index]);
        walk.map_or(self.track.leaves_seat_m(), |walk| walk.row.along_at(at_s))
    }

    fn is_on_paws(&self) -> bool {
        self.stepper.is_none()
    }

    /// A dog's gait in the turn before it leaves: it steps round into the stride it walks off with.
    fn leaving_turn(&self, turning: Gait) -> Gait {
        match turning {
            Gait::Turns { angle, done } if self.is_on_paws() => Gait::OnPaws {
                strides: -strides_on_the_spot(angle) * (1.0 - smooth(done)),
                share: paws_share(done * self.leaving.lasts_s()).min(stepping_share(angle)),
            },
            other => other,
        }
    }

    /// A dog's gait in the turn at its next stop: it steps on from the stride it came with.
    fn arriving_turn(&self, turning: Gait) -> Gait {
        match turning {
            Gait::Turns { angle, done } if self.is_on_paws() => Gait::OnPaws {
                strides: strides_on_the_spot(angle) * smooth(done),
                share: paws_share((1.0 - done) * self.arriving.lasts_s())
                    .min(stepping_share(angle)),
            },
            other => other,
        }
    }

    /// A dog's gait on `walk`. It comes from standing and goes back to it, but for a turn before the
    /// first walk or after the last: those it steps through.
    fn walk_on_paws(&self, walk: &Walk, at_s: f32) -> Gait {
        let RowWalk {
            leaves_s, stands_s, ..
        } = walk.row;
        let turned_with = if leaves_s == self.leaves_s() {
            stepping_share(self.leaving.angle)
        } else {
            0.0
        };
        let turns_with = if stands_s == self.seated_s() {
            self.arriving.stepping_share()
        } else {
            0.0
        };
        let begins = paws_share(at_s - leaves_s).max(turned_with);
        let ends = paws_share(stands_s - at_s).max(turns_with);
        Gait::OnPaws {
            strides: 0.0,
            share: begins.min(ends),
        }
    }

    /// Where it is and what it does at `at_s`, before its party has gathered at `closed_s`.
    pub(super) fn under_way(&self, at_s: f32, closed_s: f32) -> Pose {
        let begun = self.walks.partition_point(|walk| walk.row.leaves_s <= at_s);
        match begun.checked_sub(1).map(|index| &self.walks[index]) {
            None => self.before_leaving(at_s),
            Some(walk) if at_s < walk.row.stands_s => self.walking(walk, at_s),
            Some(walk) => match self.walks.get(begun) {
                Some(resumes) => self.waiting_on_the_way(walk, resumes, at_s),
                None => self.arrived(at_s, closed_s),
            },
        }
    }

    fn before_leaving(&self, at_s: f32) -> Pose {
        let leaves_s = self.leaves_s();
        let turns_from_s = leaves_s - self.leaving.lasts_s();
        let (facing, turning) = self.leaving.at(turns_from_s, at_s);
        let on_its_feet = if at_s < self.gets_up_s {
            Gait::GetsUp {
                done: (at_s / self.gets_up_s).max(0.0),
            }
        } else {
            Gait::Stands {
                for_s: at_s - self.gets_up_s,
                left_s: turns_from_s - at_s,
            }
        };
        Pose {
            at: self.track.place_at(0.0),
            facing,
            activity: Activity::Wait,
            speed_m_s: 0.0,
            starts_s: 0.0,
            ends_s: leaves_s,
            gait: turning.map_or(on_its_feet, |turning| self.leaving_turn(turning)),
        }
    }

    fn walking(&self, walk: &Walk, at_s: f32) -> Pose {
        let (walked_m, gait) = walk.at(&self.track, at_s);
        let gait = if self.is_on_paws() {
            self.walk_on_paws(walk, at_s)
        } else {
            gait
        };
        Pose {
            at: self.track.place_at(walked_m),
            facing: self.track.swung_heading_at(walked_m, self.swing_m),
            activity: Activity::Walk,
            speed_m_s: walk.row.pace_m_s,
            starts_s: walk.row.leaves_s,
            ends_s: walk.row.stands_s,
            gait,
        }
    }

    /// Before a junction, until the party goes on.
    fn waiting_on_the_way(&self, walked: &Walk, resumes: &Walk, at_s: f32) -> Pose {
        let walked_m = self.track.walked_at(walked.row.along_m[1]);
        Pose {
            at: self.track.place_at(walked_m),
            facing: self.track.swung_heading_at(walked_m, self.swing_m),
            activity: Activity::Wait,
            speed_m_s: 0.0,
            starts_s: walked.row.stands_s,
            ends_s: resumes.row.leaves_s,
            gait: Gait::Stands {
                for_s: at_s - walked.row.stands_s,
                left_s: resumes.row.leaves_s - at_s,
            },
        }
    }

    /// On its seat, until the last of its party has turned to the others.
    fn arrived(&self, at_s: f32, closed_s: f32) -> Pose {
        let seated_s = self.seated_s();
        let (at, facing, turning) = match &self.arriving {
            Arriving::Turns(turn) => {
                let (facing, turning) = turn.at(seated_s, at_s);
                (self.track.next_seat(), facing, turning)
            }
            Arriving::TurnsToSit(turn) => turn.at(at_s - seated_s),
        };
        let stands = Gait::Stands {
            for_s: at_s - seated_s - self.arriving.lasts_s(),
            left_s: closed_s - at_s,
        };
        Pose {
            at,
            facing,
            activity: Activity::Wait,
            speed_m_s: 0.0,
            starts_s: seated_s,
            ends_s: closed_s,
            gait: turning.map_or(stands, |turning| self.arriving_turn(turning)),
        }
    }
}
