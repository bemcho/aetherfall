//! The Weigh House's rooms in the ground: the box where their file answers in the place of the
//! cells, and what the walk asks of the house.

use bevy::prelude::*;
use gt_collision::BodySize;
use serde::Deserialize;

use super::{
    super::{indoors::Indoors, solid::Extent},
    FileEntry, GroundError,
};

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
    /// The rooms themselves, from the front's glass on. Round them both files hold the same stone.
    behind_the_glass: Extent,
    pub(super) indoors: Indoors,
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
        let to_the_glass = high.with_z(high.z.min(entry.glass_south));
        Ok(Self {
            asked: raised(asked_low, asked_high),
            behind_the_glass: raised(low, to_the_glass),
            indoors: Indoors::behind(entry.glass_south, raised(low, high)),
        })
    }

    pub(super) fn answers_at(&self, at: Vec3) -> bool {
        at.cmpge(self.asked.low).all() && at.cmple(self.asked.high).all()
    }

    /// Between which shares of the straight way it leads through the box where the rooms answer.
    pub(super) fn part_of_way(&self, from: Vec3, to: Vec3) -> Option<(f32, f32)> {
        part_of_way_in(self.asked, from, to)
    }

    /// Whether `body`, on the straight way of its feet, comes into the box where the rooms answer.
    pub(super) fn are_asked_on(&self, from: Vec3, to: Vec3, body: BodySize) -> bool {
        is_met_by(self.asked, from, to, body)
    }

    /// Whether `body`, on the straight way of its feet, comes behind the glass of the front.
    pub(super) fn are_entered_on(&self, from: Vec3, to: Vec3, body: BodySize) -> bool {
        is_met_by(self.behind_the_glass, from, to, body)
    }

    /// From `at` to the box where the rooms answer, 0 inside it.
    pub(super) fn distance(&self, at: Vec3) -> f32 {
        at.distance(at.clamp(self.asked.low, self.asked.high))
    }
}

fn is_met_by(extent: Extent, from: Vec3, to: Vec3, body: BodySize) -> bool {
    let aside = Vec3::new(body.radius_m, 0., body.radius_m);
    let for_the_feet = Extent {
        low: extent.low - aside - Vec3::Y * body.height_m,
        high: extent.high + aside,
    };
    part_of_way_in(for_the_feet, from, to).is_some()
}

/// Between which shares of the straight way it leads through `extent`.
fn part_of_way_in(extent: Extent, from: Vec3, to: Vec3) -> Option<(f32, f32)> {
    let (mut enter, mut leave) = (0_f32, 1_f32);
    for axis in 0..3 {
        let (start, way) = (from[axis], to[axis] - from[axis]);
        let (low, high) = (extent.low[axis], extent.high[axis]);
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
