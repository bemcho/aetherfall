//! How a companion gets from standing at one stop to standing at the next: the first and the last
//! step of each of its walks, its turns on the spot at both ends, and what its figure is told all
//! the while. Everything here follows from the walk clock alone. Times are from the trip's start.

use std::f32::consts::{FRAC_PI_2, PI};

use super::{Activity, Pose, track::Track};
use crate::home::crowd::Point;

// The steps as the people's `GoL/R` and `StopL/R` clips are drawn, in cycles of the walk: how long
// each takes, as that many cycles' time at the pace of its seam, and the way it covers.
pub const SET_OFF_LASTS: f32 = 0.85;
const SET_OFF_COVERS: f32 = 0.436;
pub const HALT_LASTS: f32 = 0.80;
const HALT_COVERS: f32 = 0.30;
/// A shorter walk has no room for both steps and is walked without them.
const SHORTEST_STEPPED: f32 = 0.74;

const QUARTER_TURN_S: f32 = 0.9;
const HALF_TURN_S: f32 = 1.5;
/// A smaller angle is no turn.
const SMALLEST_TURN_RAD: f32 = PI / 180.0;
/// A quarter turn that rounding leaves a hair over one is still one.
const ANGLE_SLACK_RAD: f32 = 1e-4;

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
    /// Its stride follows the way it covers: dogs, players, a hall's crew.
    Follows,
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
        let [east, south] = from;
        let [to_east, to_south] = to;
        let left = south * to_east - east * to_south;
        let ahead = east * to_east + south * to_south;
        let angle = left.atan2(ahead);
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

    /// No turn: it faces `facing` throughout.
    fn none(facing: Point) -> Self {
        Self {
            from: facing,
            to: facing,
            angle: 0.0,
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

/// `facing` turned by `angle` radians to its left.
fn turned([east, south]: Point, angle: f32) -> Point {
    let (sin, cos) = angle.sin_cos();
    [east * cos + south * sin, south * cos - east * sin]
}

fn smooth(share: f32) -> f32 {
    share * share * (3.0 - 2.0 * share)
}

/// The cycles covered once `done` of setting off has passed.
fn set_off_way(done: f32) -> f32 {
    SET_OFF_COVERS * smooth(done) + SET_OFF_LASTS * done * done * (done - 1.0)
}

/// The cycles covered once `done` of halting has passed.
fn halt_way(done: f32) -> f32 {
    HALT_LASTS * done * (1.0 - done) * (1.0 - done) + HALT_COVERS * smooth(done)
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
}

#[derive(Clone, Copy, Debug)]
struct Steps {
    stepper: Stepper,
    set_off_s: f32,
    halt_s: f32,
    /// The cycles of the walk between the steps.
    cycles: f32,
}

/// A companion's walk through one stage of a trip, from standing to standing. Between its steps it
/// goes along the route at its stage's pace, so those who walk together are abreast whatever their
/// steps.
#[derive(Debug)]
pub(super) struct Walk {
    /// How far it has walked on its own way as it begins and as it ends.
    way_m: [f32; 2],
    /// The same as places along the route.
    along_m: [f32; 2],
    /// Along the route.
    pub pace_m_s: f32,
    /// When it would leave its first place if it were at its full pace at once.
    paced_from_s: f32,
    pub leaves_s: f32,
    pub stands_s: f32,
    /// None for a dog, and for a walk too short for them.
    steps: Option<Steps>,
}

impl Walk {
    /// The walk over `along_m` of the route on `track`, timed as if it were at full pace at 0.
    pub fn over(track: &Track, along_m: [f32; 2], pace_m_s: f32, stepper: Option<Stepper>) -> Self {
        let way_m = along_m.map(|along_m| track.walked_at(along_m));
        let unstepped = Self {
            way_m,
            along_m,
            pace_m_s,
            paced_from_s: 0.0,
            leaves_s: 0.0,
            stands_s: (along_m[1] - along_m[0]) / pace_m_s,
            steps: None,
        };
        let Some(stepper) = stepper else {
            return unstepped;
        };
        if way_m[1] - way_m[0] < SHORTEST_STEPPED * stepper.cycle_m {
            return unstepped;
        }
        let seams_m = unstepped.seams_m(stepper);
        let ground_m_s = |walked_m: f32| pace_m_s * track.walked_per_along(walked_m);
        let set_off_s = SET_OFF_LASTS * stepper.cycle_m / ground_m_s(seams_m[0]);
        let halt_s = HALT_LASTS * stepper.cycle_m / ground_m_s(seams_m[1]);
        let paced_s = seams_m.map(|seam_m| (track.along_at(seam_m) - along_m[0]) / pace_m_s);
        let between = (seams_m[1] - seams_m[0]) / stepper.cycle_m;
        Self {
            leaves_s: paced_s[0] - set_off_s,
            stands_s: paced_s[1] + halt_s,
            steps: Some(Steps {
                stepper,
                set_off_s,
                halt_s,
                cycles: cycles_between_steps(between),
            }),
            ..unstepped
        }
    }

    /// Where on its way its first step ends and its last one begins.
    fn seams_m(&self, stepper: Stepper) -> [f32; 2] {
        [
            self.way_m[0] + SET_OFF_COVERS * stepper.cycle_m,
            self.way_m[1] - HALT_COVERS * stepper.cycle_m,
        ]
    }

    pub fn delayed(self, by_s: f32) -> Self {
        Self {
            paced_from_s: self.paced_from_s + by_s,
            leaves_s: self.leaves_s + by_s,
            stands_s: self.stands_s + by_s,
            ..self
        }
    }

    /// How much sooner it leaves than a walk without a first step would.
    #[cfg(test)]
    pub fn head_start_s(&self) -> f32 {
        self.paced_from_s - self.leaves_s
    }

    /// How far it has walked at `at_s`, from when it leaves until it stands, and its gait there.
    pub(super) fn at(&self, track: &Track, at_s: f32) -> (f32, Gait) {
        let paced_m = || {
            let along_m = self.along_m[0] + self.pace_m_s * (at_s - self.paced_from_s);
            track.walked_at(along_m.clamp(self.along_m[0], self.along_m[1]))
        };
        let Some(steps) = self.steps else {
            return (paced_m(), Gait::Follows);
        };
        let Stepper { cycle_m, first } = steps.stepper;
        let sets_off_until_s = self.leaves_s + steps.set_off_s;
        let halts_from_s = self.stands_s - steps.halt_s;
        let halts_from_phase = first.set_off_ends_at() + steps.cycles;
        if at_s < sets_off_until_s {
            let done = (at_s - self.leaves_s) / steps.set_off_s;
            let walked_m = self.way_m[0] + cycle_m * set_off_way(done);
            (walked_m, Gait::SetsOff { first, done })
        } else if at_s >= halts_from_s {
            let done = (at_s - halts_from_s) / steps.halt_s;
            let walked_m = self.way_m[1] - cycle_m * (HALT_COVERS - halt_way(done));
            let first = Foot::halting_from(halts_from_phase);
            (walked_m, Gait::Halts { first, done })
        } else {
            let walked_m = paced_m();
            let [from_m, to_m] = self.seams_m(steps.stepper);
            let walks = Gait::Walks {
                cycles: first.set_off_ends_at()
                    + steps.cycles * (walked_m - from_m) / (to_m - from_m),
                for_s: at_s - sets_off_until_s,
                left_s: halts_from_s - at_s,
            };
            (walked_m, walks)
        }
    }

    /// When it is `along_m` along the route.
    #[cfg(test)]
    fn reaches_s(&self, track: &Track, along_m: f32) -> f32 {
        let paced_s = self.paced_from_s + (along_m - self.along_m[0]) / self.pace_m_s;
        let Some(steps) = self.steps else {
            return paced_s;
        };
        let cycle_m = steps.stepper.cycle_m;
        let walked_m = track.walked_at(along_m);
        let [from_m, to_m] = self.seams_m(steps.stepper);
        if walked_m < from_m {
            let covered = (walked_m - self.way_m[0]) / cycle_m;
            self.leaves_s + steps.set_off_s * done_at(set_off_way, covered)
        } else if walked_m > to_m {
            let covered = HALT_COVERS - (self.way_m[1] - walked_m) / cycle_m;
            self.stands_s - steps.halt_s * (1.0 - done_at(halt_way, covered))
        } else {
            paced_s
        }
    }
}

/// How much of a step has passed once it has covered `cycles`, found by halving, as its way only
/// grows.
#[cfg(test)]
fn done_at(way: fn(f32) -> f32, cycles: f32) -> f32 {
    const HALVINGS: u8 = 24;
    let (mut low, mut high) = (0.0_f32, 1.0_f32);
    for _ in 0..HALVINGS {
        let middle = low.midpoint(high);
        if way(middle) < cycles {
            low = middle;
        } else {
            high = middle;
        }
    }
    high
}

/// One companion's trip: its own way, its walks on it between the party's waits, and the turns at
/// both ends.
#[derive(Debug)]
pub(super) struct Itinerary {
    pub track: Track,
    /// None for a dog, which walks, stands and turns in one picture as dogs do.
    stepper: Option<Stepper>,
    /// How far ahead and behind it looks as it walks, so that it swings round a corner.
    swing_m: f32,
    pub walks: Vec<Walk>,
    pub leaving: Turn,
    pub arriving: Turn,
}

impl Itinerary {
    /// A way not yet walked, from standing as `stood` to standing as `stands`.
    pub fn new(
        track: Track,
        stepper: Option<Stepper>,
        swing_m: f32,
        [stood, stands]: [Point; 2],
    ) -> Self {
        let swing_m = if stepper.is_some() { swing_m } else { 0.0 };
        let [first_way, last_way] =
            [0.0, track.length_m()].map(|walked_m| track.swung_heading_at(walked_m, swing_m));
        let (leaving, arriving) = if stepper.is_some() {
            (
                Turn::between(stood, first_way),
                Turn::between(last_way, stands),
            )
        } else {
            (Turn::none(first_way), Turn::none(last_way))
        };
        Self {
            leaving,
            arriving,
            track,
            stepper,
            swing_m,
            walks: Vec::new(),
        }
    }

    pub fn walk_over(&self, along_m: [f32; 2], pace_m_s: f32) -> Walk {
        Walk::over(&self.track, along_m, pace_m_s, self.stepper)
    }

    /// Its walk `back_m` behind a front that goes from `from_m` to `to_m` along the route and is at
    /// `from_m` at 0. None when all of that lies before or past its own way.
    pub fn walk_behind(
        &self,
        back_m: f32,
        [from_m, to_m]: [f32; 2],
        pace_m_s: f32,
    ) -> Option<Walk> {
        let along_m = [
            (from_m - back_m).max(self.track.leaves_seat_m()),
            (to_m - back_m).min(self.track.seated_m()),
        ];
        let waits_s = (along_m[0] + back_m - from_m) / pace_m_s;
        (along_m[0] < along_m[1]).then(|| self.walk_over(along_m, pace_m_s).delayed(waits_s))
    }

    /// How long it turns before the walk that it takes next: only its first begins with a turn.
    pub fn turns_first_s(&self) -> f32 {
        if self.walks.is_empty() {
            self.leaving.lasts_s()
        } else {
            0.0
        }
    }

    /// When it leaves its place.
    pub fn leaves_s(&self) -> f32 {
        self.walks.first().map_or(0.0, |walk| walk.leaves_s)
    }

    /// When it stands at its place at the next stop.
    pub fn seated_s(&self) -> f32 {
        self.walks.last().map_or(0.0, |walk| walk.stands_s)
    }

    /// When it is `along_m` along the route.
    #[cfg(test)]
    pub fn reaches_s(&self, along_m: f32) -> f32 {
        let index = self.walks.partition_point(|walk| walk.along_m[1] < along_m);
        // The last walk, should rounding leave `along_m` a hair past its end.
        let walk = &self.walks[index.min(self.walks.len() - 1)];
        walk.reaches_s(&self.track, along_m)
    }

    /// The gait its figure is told when a person's would be `gait`.
    pub fn shown(&self, gait: Gait) -> Gait {
        if self.stepper.is_some() {
            gait
        } else {
            Gait::Follows
        }
    }

    /// Where it is and what it does at `at_s`, before its party has gathered at `closed_s`.
    pub(super) fn under_way(&self, at_s: f32, closed_s: f32) -> Pose {
        let begun = self.walks.partition_point(|walk| walk.leaves_s <= at_s);
        let pose = match begun.checked_sub(1).map(|index| &self.walks[index]) {
            None => self.before_leaving(at_s),
            Some(walk) if at_s < walk.stands_s => self.walking(walk, at_s),
            Some(walk) => match self.walks.get(begun) {
                Some(resumes) => self.waiting_on_the_way(walk, resumes, at_s),
                None => self.arrived(at_s, closed_s),
            },
        };
        Pose {
            gait: self.shown(pose.gait),
            ..pose
        }
    }

    fn before_leaving(&self, at_s: f32) -> Pose {
        let leaves_s = self.leaves_s();
        let turns_from_s = leaves_s - self.leaving.lasts_s();
        let (facing, turning) = self.leaving.at(turns_from_s, at_s);
        let stands = Gait::Stands {
            for_s: at_s,
            left_s: turns_from_s - at_s,
        };
        Pose {
            at: self.track.place_at(0.0),
            facing,
            activity: Activity::Wait,
            speed_m_s: 0.0,
            starts_s: 0.0,
            ends_s: leaves_s,
            gait: turning.unwrap_or(stands),
        }
    }

    fn walking(&self, walk: &Walk, at_s: f32) -> Pose {
        let (walked_m, gait) = walk.at(&self.track, at_s);
        Pose {
            at: self.track.place_at(walked_m),
            facing: self.track.swung_heading_at(walked_m, self.swing_m),
            activity: Activity::Walk,
            speed_m_s: walk.pace_m_s,
            starts_s: walk.leaves_s,
            ends_s: walk.stands_s,
            gait,
        }
    }

    /// Before a junction, until the party goes on.
    fn waiting_on_the_way(&self, walked: &Walk, resumes: &Walk, at_s: f32) -> Pose {
        let walked_m = walked.way_m[1];
        Pose {
            at: self.track.place_at(walked_m),
            facing: self.track.swung_heading_at(walked_m, self.swing_m),
            activity: Activity::Wait,
            speed_m_s: 0.0,
            starts_s: walked.stands_s,
            ends_s: resumes.leaves_s,
            gait: Gait::Stands {
                for_s: at_s - walked.stands_s,
                left_s: resumes.leaves_s - at_s,
            },
        }
    }

    /// On its seat, until the last of its party has turned to the others.
    fn arrived(&self, at_s: f32, closed_s: f32) -> Pose {
        let seated_s = self.seated_s();
        let (facing, turning) = self.arriving.at(seated_s, at_s);
        let stands = Gait::Stands {
            for_s: at_s - seated_s - self.arriving.lasts_s(),
            left_s: closed_s - at_s,
        };
        Pose {
            at: self.track.next_seat(),
            facing,
            activity: Activity::Wait,
            speed_m_s: 0.0,
            starts_s: seated_s,
            ends_s: closed_s,
            gait: turning.unwrap_or(stands),
        }
    }
}
