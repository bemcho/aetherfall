//! Where a child of a playground stands or walks: the same steps and turns as everybody's in the
//! streets, over a way that is known only once the piece is calm.

use super::super::{
    Activity, LifeState, Moment, Side, Talk, Walker,
    row::RowWalk,
    steps::{Gait, Itinerary, Stepper},
    track::Track,
};
use crate::home::crowd::{Point, Route, path_length_m};

/// How long a loop of standing takes to come to rest before something else begins, as the figures
/// show it.
pub(super) const SETTLES_S: f32 = 0.5;
/// A shorter way is none.
const SHORTEST_WAY: f32 = 0.05;

/// Somebody's way through a visit, one stretch after the other.
#[derive(Debug)]
pub(super) enum Whereabouts {
    Stands(Standing),
    Walks(Walking),
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Standing {
    pub at: Point,
    pub facing: Point,
    pub since_s: f32,
}

/// Where somebody goes next.
#[derive(Debug)]
pub(super) struct Errand {
    /// It begins where they stand.
    pub way: Vec<Point>,
    /// How they look once they are there.
    pub facing: Point,
    /// How long they stay before they turn to go.
    pub waits_s: f32,
}

#[derive(Debug)]
pub(super) struct Walking {
    itinerary: Itinerary,
    began_s: f32,
    /// How long they had stood when it began.
    stood_s: f32,
    to: Point,
    facing: Point,
}

impl Standing {
    pub fn moment(&self, activity: Activity, clock_s: f32, until_s: f32) -> Moment {
        Moment {
            at: self.at,
            facing: self.facing,
            state: LifeState {
                activity,
                phase: 0.0,
                speed_mps: 0.0,
                talk: Talk::Silent,
                side: Side::Right,
                is_beside: false,
                started_s: self.since_s,
                ends_s: until_s,
                gait: Gait::Stands {
                    for_s: clock_s - self.since_s,
                    left_s: until_s - clock_s,
                },
            },
        }
    }
}

impl Whereabouts {
    /// From where `self` ends on `errand`, decided at `clock_s`.
    pub fn going(&self, errand: Errand, walker: &Walker, swing_m: f32, clock_s: f32) -> Self {
        let Errand {
            way,
            facing,
            waits_s,
        } = errand;
        let stood = self.standing();
        if path_length_m(&way) < SHORTEST_WAY {
            return Self::Stands(Standing { facing, ..stood });
        }
        let ends = [way[0], way[way.len() - 1]];
        let track = Track::past_the_ends(&Route::through(way), 0.0, ends);
        let along_m = [track.leaves_seat_m(), track.seated_m()];
        let stepper = Stepper::of(walker.cycle_m, walker.gait_offset);
        let mut itinerary = Itinerary::new(track, Some(stepper), swing_m, [stood.facing, facing]);
        let row = RowWalk::over(along_m, walker.pace_m_s, itinerary.strides_m(along_m));
        let leaves_s = waits_s + SETTLES_S + itinerary.turns_first_s();
        itinerary.walk_in(row.delayed(leaves_s - row.leaves_s));
        Self::Walks(Walking {
            itinerary,
            began_s: clock_s,
            stood_s: (clock_s - stood.since_s).max(0.0),
            to: ends[1],
            facing,
        })
    }

    /// Where, how and since when they stand once they have come there.
    pub fn standing(&self) -> Standing {
        match self {
            Self::Stands(standing) => *standing,
            Self::Walks(walking) => Standing {
                at: walking.to,
                facing: walking.facing,
                since_s: walking.ends_s(),
            },
        }
    }

    pub fn has_arrived(&self, clock_s: f32) -> bool {
        self.standing().since_s <= clock_s
    }

    /// Where they are at `clock_s`. Once there they stand until `until_s`.
    pub fn moment(&self, clock_s: f32, until_s: f32) -> Moment {
        match self {
            Self::Walks(walking) if !self.has_arrived(clock_s) => walking.moment(clock_s),
            _ => self.standing().moment(Activity::Wait, clock_s, until_s),
        }
    }
}

impl Walking {
    fn ends_s(&self) -> f32 {
        self.began_s + self.itinerary.seated_s() + self.itinerary.arriving.lasts_s()
    }

    fn moment(&self, clock_s: f32) -> Moment {
        let at_s = clock_s - self.began_s;
        let pose = self.itinerary.under_way(at_s, f32::INFINITY);
        // They have stood there since before they were sent.
        let (gait, starts_s) = match pose.gait {
            Gait::Stands { for_s, left_s } => {
                let gait = Gait::Stands {
                    for_s: for_s + self.stood_s,
                    left_s,
                };
                (gait, pose.starts_s - self.stood_s)
            }
            other => (other, pose.starts_s),
        };
        Moment {
            at: pose.at,
            facing: pose.facing,
            state: LifeState {
                activity: pose.activity,
                phase: ((at_s - starts_s) / (pose.ends_s - starts_s)).clamp(0.0, 1.0),
                speed_mps: pose.speed_m_s,
                talk: Talk::Silent,
                side: Side::Right,
                is_beside: false,
                started_s: self.began_s + starts_s,
                ends_s: self.began_s + pose.ends_s,
                gait,
            },
        }
    }
}
