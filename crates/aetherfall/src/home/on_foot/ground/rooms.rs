//! The Weigh House's rooms in the ground: the box where their file answers in the place of the
//! cells, and what the walk asks of the house.

use bevy::{
    prelude::*,
    shape::{Aabb3d, IntersectsVolume, RayCast3d},
};
use serde::Deserialize;

use super::{super::solid::Extent, FileEntry, GroundError};

/// Where the hall ends and the passages begin.
const HALL_NORTH: f32 = -39.2;
/// How far the eye may stand from the person, in real metres: the walls are near in there.
const HALL_REACH_M: f32 = 5.;
const PASSAGE_REACH_M: f32 = 1.6;

/// What the index says of the rooms. Heights count from the city's root.
#[derive(Deserialize)]
pub(super) struct RoomsEntry {
    #[serde(flatten)]
    pub(super) file: FileEntry,
    low: [f32; 3],
    high: [f32; 3],
    glass_south: f32,
    asked_low: [f32; 3],
    asked_high: [f32; 3],
}

pub(super) struct Rooms {
    /// Where the rooms' file answers: the rooms and the cells' border round them, as the baker writes
    /// it, so that a body at the box's face meets the same stone from both files.
    asked: Extent,
    /// What the rooms themselves reach over.
    reach: Extent,
    /// Indoors begins north of it.
    glass_south: f32,
}

impl Rooms {
    /// Refuses boxes that cannot be.
    pub(super) fn checked(entry: &RoomsEntry, root: f32) -> Result<Self, GroundError> {
        let [low, high, asked_low, asked_high] =
            [entry.low, entry.high, entry.asked_low, entry.asked_high].map(Vec3::from);
        let is_finite = [low, high, asked_low, asked_high]
            .iter()
            .all(|corner| corner.is_finite())
            && entry.glass_south.is_finite();
        let is_nested =
            asked_low.cmple(low).all() && low.cmple(high).all() && high.cmple(asked_high).all();
        if !(is_finite && is_nested) {
            return Err(GroundError::DamagedIndex);
        }
        let raised = |low: Vec3, high: Vec3| Extent {
            low: low + Vec3::Y * root,
            high: high + Vec3::Y * root,
        };
        Ok(Self {
            asked: raised(asked_low, asked_high),
            reach: raised(low, high),
            glass_south: entry.glass_south,
        })
    }

    pub(super) fn answers_at(&self, at: Vec3) -> bool {
        at.cmpge(self.asked.low).all() && at.cmple(self.asked.high).all()
    }

    /// Between which shares of the straight way it leads through the box where the rooms answer.
    pub(super) fn part_of_way(&self, from: Vec3, to: Vec3) -> Option<(f32, f32)> {
        let (mut enter, mut leave) = (0_f32, 1_f32);
        for axis in 0..3 {
            let (start, way) = (from[axis], to[axis] - from[axis]);
            let (low, high) = (self.asked.low[axis], self.asked.high[axis]);
            if way == 0.0 {
                if start < low || start > high {
                    return None;
                }
                continue;
            }
            let (one, other) = ((low - start) / way, (high - start) / way);
            enter = enter.max(one.min(other));
            leave = leave.min(one.max(other));
        }
        (enter < leave).then_some((enter, leave))
    }

    /// From `at` to the box where the rooms answer, 0 inside it.
    pub(super) fn distance(&self, at: Vec3) -> f32 {
        at.distance(at.clamp(self.asked.low, self.asked.high))
    }

    pub(super) fn is_indoors(&self, at: Vec3) -> bool {
        let Extent { low, high } = self.reach;
        at.z < self.glass_south && at.cmpge(low).all() && at.cmple(high).all()
    }

    pub(super) fn leads_indoors(&self, from: Vec3, to: Vec3) -> bool {
        let Ok((way, length)) = Dir3::new_and_length(to - from) else {
            return false;
        };
        let Extent { low, high } = self.reach;
        let indoors = Aabb3d {
            min: low.into(),
            max: high.with_z(high.z.min(self.glass_south)).into(),
        };
        RayCast3d::new(from, way, length).intersects(&indoors)
    }

    pub(super) fn reach_m(&self, at: Vec3) -> Option<f32> {
        self.is_indoors(at).then_some(if at.z > HALL_NORTH {
            HALL_REACH_M
        } else {
            PASSAGE_REACH_M
        })
    }
}
