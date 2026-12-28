//! What counts as indoors in the Weigh House: the hall behind its front and the passages north of it.

use bevy::{
    prelude::*,
    shape::{Aabb3d, IntersectsVolume, RayCast3d},
};

use super::solid::Extent;

/// Where the hall ends and the passages begin.
const HALL_NORTH: f32 = -39.2;
/// The hall's side walls, whose stone ends at -32.32 and 36.32. The passages reach farther to both
/// sides, and the open square goes on beside the hall.
const HALL_WEST: f32 = -32.4;
const HALL_EAST: f32 = 36.4;
/// How far the eye may stand from the person, in real metres: the walls are near in there.
const HALL_REACH_M: f32 = 5.;
const PASSAGE_REACH_M: f32 = 1.6;

#[derive(Clone, Copy)]
pub(super) struct Indoors {
    hall: Option<Extent>,
    passages: Option<Extent>,
}

impl Indoors {
    /// North of the front's glass: between the hall's side walls, and behind the hall as wide as
    /// `rooms`.
    pub(super) fn behind(glass_south: f32, rooms: Extent) -> Self {
        let Extent { low, high } = rooms;
        let south = high.z.min(glass_south);
        Self {
            hall: extent(
                low.max(Vec3::new(HALL_WEST, low.y, HALL_NORTH)),
                Vec3::new(high.x.min(HALL_EAST), high.y, south),
            ),
            passages: extent(low, high.with_z(south.min(HALL_NORTH))),
        }
    }

    pub(super) fn is_at(&self, at: Vec3) -> bool {
        self.reach_m(at).is_some()
    }

    /// Whether the straight way from one place to the other leads through it.
    pub(super) fn is_on_the_way(&self, from: Vec3, to: Vec3) -> bool {
        let Ok((way, length)) = Dir3::new_and_length(to - from) else {
            return false;
        };
        let ray = RayCast3d::new(from, way, length);
        [self.hall, self.passages]
            .into_iter()
            .flatten()
            .any(|Extent { low, high }| {
                ray.intersects(&Aabb3d {
                    min: low.into(),
                    max: high.into(),
                })
            })
    }

    /// The eye's farthest distance from a person at `at`, in real metres, where a room limits it.
    pub(super) fn reach_m(&self, at: Vec3) -> Option<f32> {
        // What stands in the glass is still outside.
        let holds = |room: Option<Extent>| {
            room.is_some_and(|Extent { low, high }| {
                at.cmpge(low).all() && at.cmple(high).all() && at.z < high.z
            })
        };
        if holds(self.hall) {
            Some(HALL_REACH_M)
        } else {
            holds(self.passages).then_some(PASSAGE_REACH_M)
        }
    }
}

fn extent(low: Vec3, high: Vec3) -> Option<Extent> {
    low.cmple(high).all().then_some(Extent { low, high })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As the real rooms and their glass stand, heights with the city's root at 0.
    fn weigh_house() -> Indoors {
        let rooms = Extent {
            low: Vec3::new(-37.4, 56.41, -147.),
            high: Vec3::new(40.63, 124.92, -4.8),
        };
        Indoors::behind(-9.2, rooms)
    }

    #[test]
    fn the_square_beside_the_hall_is_outdoors() {
        let house = weigh_house();
        for (x, z, reach) in [
            (-35., -11., None),
            (38., -11., None),
            (30., -11., Some(HALL_REACH_M)),
            (-32.3, -11., Some(HALL_REACH_M)),
            (36.3, -11., Some(HALL_REACH_M)),
            (30., -9.2, None),
            (30., -5., None),
            (0., -39., Some(HALL_REACH_M)),
            (0., -60., Some(PASSAGE_REACH_M)),
            (38., -60., Some(PASSAGE_REACH_M)),
            (0., -148., None),
        ] {
            assert_eq!(house.reach_m(Vec3::new(x, 57., z)), reach, "{x} {z}");
        }
    }

    #[test]
    fn a_way_past_the_hall_s_corner_does_not_lead_indoors() {
        let house = weigh_house();
        let at = |x, z| Vec3::new(x, 57., z);

        assert!(!house.is_on_the_way(at(38., 0.), at(38., -12.)));
        assert!(house.is_on_the_way(at(38., -12.), at(30., -12.)));
        assert!(house.is_on_the_way(at(38., -30.), at(38., -60.)));
    }

    #[test]
    fn rooms_that_end_before_the_passages_have_none() {
        let rooms = Extent {
            low: Vec3::new(-10., 0., -30.),
            high: Vec3::new(10., 9., 0.),
        };
        let house = Indoors::behind(-9., rooms);

        assert!(house.passages.is_none());
        assert!(house.is_at(Vec3::new(0., 1., -20.)));
        assert!(!house.is_at(Vec3::new(0., 1., -39.5)));
        assert!(!house.is_on_the_way(Vec3::new(-20., 1., -39.5), Vec3::new(20., 1., -39.5)));
    }
}
