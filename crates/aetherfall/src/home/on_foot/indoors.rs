//! What counts as indoors in the Weigh House: the lobby behind its front, the great hall at its far
//! end, the broad way between the two, and the small ways and stairs on both sides of it.

use bevy::{
    prelude::*,
    shape::{Aabb3d, IntersectsVolume, RayCast3d},
};

use super::solid::Extent;

/// Where the lobby ends and the ways to the north begin.
pub(super) const LOBBY_NORTH: f32 = -39.2;
/// The lobby's side walls, whose stone ends at -32.32 and 36.32. The rooms north of it reach
/// farther to both sides, and the open square goes on beside the lobby.
const LOBBY_WEST: f32 = -32.4;
const LOBBY_EAST: f32 = 36.4;
/// In the stone between the broad way, whose walls stand at -10.4 and 13.6, and the small ways.
const BROAD_WAY_WEST: f32 = -10.6;
const BROAD_WAY_EAST: f32 = 13.8;
/// Where the broad way opens into the great hall. The hall is round and as wide as all the rooms;
/// the last of the small stairs ends before it, at -70.65.
const GREAT_HALL_SOUTH: f32 = -71.4;
/// How far the eye may stand from the person in the wide rooms, in real metres.
const WIDE_REACH_M: f32 = 5.;
/// The same in the small ways, where the walls are near.
const SMALL_REACH_M: f32 = 1.6;

#[derive(Clone, Copy)]
pub(super) struct Indoors {
    lobby: Option<Extent>,
    /// Everything north of the lobby, the broad way and the great hall among it.
    beyond: Option<Extent>,
    broad_way: Option<Extent>,
    great_hall: Option<Extent>,
}

impl Indoors {
    /// North of the front's glass: between the lobby's side walls, and behind the lobby as wide as
    /// `rooms`.
    pub(super) fn behind(glass_south: f32, rooms: Extent) -> Self {
        let Extent { low, high } = rooms;
        let south = high.z.min(glass_south);
        let beyond_south = south.min(LOBBY_NORTH);
        Self {
            lobby: extent(
                low.max(Vec3::new(LOBBY_WEST, low.y, LOBBY_NORTH)),
                Vec3::new(high.x.min(LOBBY_EAST), high.y, south),
            ),
            beyond: extent(low, high.with_z(beyond_south)),
            broad_way: extent(
                low.max(Vec3::new(BROAD_WAY_WEST, low.y, GREAT_HALL_SOUTH)),
                Vec3::new(high.x.min(BROAD_WAY_EAST), high.y, beyond_south),
            ),
            great_hall: extent(low, high.with_z(south.min(GREAT_HALL_SOUTH))),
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
        [self.lobby, self.beyond]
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
        if [self.lobby, self.broad_way, self.great_hall]
            .into_iter()
            .any(holds)
        {
            Some(WIDE_REACH_M)
        } else {
            holds(self.beyond).then_some(SMALL_REACH_M)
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
    fn the_square_beside_the_lobby_is_outdoors() {
        let house = weigh_house();
        for (x, z, reach) in [
            (-35., -11., None),
            (38., -11., None),
            (30., -11., Some(WIDE_REACH_M)),
            (-32.3, -11., Some(WIDE_REACH_M)),
            (36.3, -11., Some(WIDE_REACH_M)),
            (30., -9.2, None),
            (30., -5., None),
            (0., -39., Some(WIDE_REACH_M)),
            (38., -60., Some(SMALL_REACH_M)),
            (0., -148., None),
        ] {
            assert_eq!(house.reach_m(Vec3::new(x, 57., z)), reach, "{x} {z}");
        }
    }

    #[test]
    fn the_great_hall_is_as_wide_for_the_eye_as_the_lobby() {
        let house = weigh_house();
        for (x, z, reach) in [
            (1.6, -108., Some(WIDE_REACH_M)),
            // Along its round wall, west, east, north and south of its middle.
            (-36.8, -108., Some(WIDE_REACH_M)),
            (40., -108., Some(WIDE_REACH_M)),
            (1.6, -146.4, Some(WIDE_REACH_M)),
            (-10., -71.5, Some(WIDE_REACH_M)),
            (13.2, -71.5, Some(WIDE_REACH_M)),
            // Its floor east and west of where the broad way comes in.
            (-25., -90., Some(WIDE_REACH_M)),
            (28., -90., Some(WIDE_REACH_M)),
            (-11.5, -72., Some(WIDE_REACH_M)),
            // Just outside, in the rock.
            (-37.5, -108., None),
            (40.7, -108., None),
            (1.6, -147.1, None),
        ] {
            assert_eq!(house.reach_m(Vec3::new(x, 57., z)), reach, "{x} {z}");
        }
    }

    #[test]
    fn the_small_ways_beside_the_broad_one_keep_the_eye_near() {
        let house = weigh_house();
        for z in [-39.3, -55., -70.6] {
            for x in [-24.6, -10.8, 14., 29.6] {
                let reach = house.reach_m(Vec3::new(x, 57., z));
                assert_eq!(reach, Some(SMALL_REACH_M), "{x} {z}");
            }
            for x in [-10.4, 1.6, 13.6] {
                let reach = house.reach_m(Vec3::new(x, 57., z));
                assert_eq!(reach, Some(WIDE_REACH_M), "{x} {z}");
            }
        }
    }

    #[test]
    fn the_eye_s_reach_stays_the_same_all_the_way_from_the_lobby_into_the_great_hall() {
        let house = weigh_house();
        for step in 0..=1360 {
            let z = -10. - 0.1 * step as f32;
            for x in [-10.4, 1.6, 13.6] {
                let reach = house.reach_m(Vec3::new(x, 57., z));
                assert_eq!(reach, Some(WIDE_REACH_M), "{x} {z}");
            }
        }
    }

    #[test]
    fn a_way_past_the_lobby_s_corner_does_not_lead_indoors() {
        let house = weigh_house();
        let at = |x, z| Vec3::new(x, 57., z);

        assert!(!house.is_on_the_way(at(38., 0.), at(38., -12.)));
        assert!(house.is_on_the_way(at(38., -12.), at(30., -12.)));
        assert!(house.is_on_the_way(at(38., -30.), at(38., -60.)));
    }

    #[test]
    fn rooms_that_end_with_the_lobby_have_nothing_beyond() {
        let rooms = Extent {
            low: Vec3::new(-10., 0., -30.),
            high: Vec3::new(10., 9., 0.),
        };
        let house = Indoors::behind(-9., rooms);

        assert!(house.beyond.is_none());
        assert!(house.broad_way.is_none() && house.great_hall.is_none());
        assert!(house.is_at(Vec3::new(0., 1., -20.)));
        assert!(!house.is_at(Vec3::new(0., 1., -39.5)));
        assert!(!house.is_on_the_way(Vec3::new(-20., 1., -39.5), Vec3::new(20., 1., -39.5)));
    }
}
