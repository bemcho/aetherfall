//! Ray and footprint queries, selection, and Stop actions for the Table.

use af_home::{command::HomeAction, ids::BenchId};
#[cfg(test)]
use bevy::math::{Dir3, Vec3};
use bevy::{
    prelude::Resource,
    shape::{Aabb3d, Ray3d, RayCast3d},
};

use super::layout::{Place, TableLayout};

const CLICK_RADIUS_PX: f32 = 6.0;

/// A press and release at most six logical pixels apart count as a click.
pub fn is_click(press: (f32, f32), release: (f32, f32)) -> bool {
    let dx = release.0 - press.0;
    let dy = release.1 - press.1;
    dx * dx + dy * dy <= CLICK_RADIUS_PX * CLICK_RADIUS_PX
}

#[derive(Debug, Default, PartialEq, Eq, Resource)]
pub struct HomeSelection {
    pub benches: Vec<BenchId>,
    pub place: Option<Place>,
}

impl HomeSelection {
    /// Apply a primary gesture. `ray_at` gives the ray from the eye through a screen point.
    /// A click selects the Place whose box that ray enters first; a drag lays its corners on the
    /// Table at the altitude of each hall's foot. A missed click clears selection. An incomplete
    /// drag projection leaves it intact.
    pub fn apply_gesture(
        &mut self,
        layout: &TableLayout,
        press: (f32, f32),
        release: (f32, f32),
        replaying: bool,
        consumed: bool,
        mut ray_at: impl FnMut((f32, f32)) -> Option<Ray3d>,
    ) {
        if replaying || consumed {
            return;
        }

        if is_click(press, release) {
            self.place = ray_at(release).and_then(|ray| place_under_ray(layout, ray));
            self.benches.clear();
            if let Some(Place::BenchHall(bench)) = self.place {
                self.benches.push(bench);
            }
            return;
        }

        let corner_rays =
            [press, (release.0, press.1), release, (press.0, release.1)].map(&mut ray_at);
        let corners_at = |alt_m| {
            let [a, b, c, d] = corner_rays.map(|ray| table_point_on_ray(ray?, alt_m));
            Some([a?, b?, c?, d?])
        };
        if let Some(benches) = benches_in_box(layout, corners_at) {
            self.place = None;
            self.benches = benches;
        }
    }

    /// Produce one action per selected Bench, lowest Bench ID first.
    pub fn stop_actions(&self, replaying: bool, consumed: bool) -> Vec<HomeAction> {
        if replaying || consumed {
            return Vec::new();
        }

        let mut benches = self.benches.clone();
        benches.sort_unstable();
        benches.dedup();
        benches
            .into_iter()
            .map(|bench| HomeAction::Stop { bench })
            .collect()
    }
}

/// Intersect the ray with an altitude. World X and Z map to Table east and south.
pub fn table_point(origin: [f32; 3], dir: [f32; 3], alt_m: f32) -> Option<(f32, f32)> {
    let [x, y, z] = origin;
    let [dx, dy, dz] = dir;
    if dy == 0.0 || !dy.is_finite() {
        return None;
    }

    let t = (alt_m - y) / dy;
    if !t.is_finite() || t < 0.0 {
        return None;
    }

    let hit = (x + dx * t, z + dz * t);
    (hit.0.is_finite() && hit.1.is_finite()).then_some(hit)
}

fn table_point_on_ray(ray: Ray3d, alt_m: f32) -> Option<(f32, f32)> {
    table_point(ray.origin.to_array(), ray.direction.to_array(), alt_m)
}

/// What a box along the pointer's ray stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Solid {
    /// The sealed case Long Count's proof leaves at Bench 1's hall.
    SealedCase,
    Place(Place),
    /// An ordinary house: it hides what stands behind it and is no Place.
    House,
}

impl Solid {
    /// Where the ray enters two boxes at once, as on a shared wall, the lower rank wins: the case
    /// before the hall it stands at, a hall before any other Place, a Place before a house.
    fn tie_rank(self) -> u8 {
        match self {
            Self::SealedCase => 0,
            Self::Place(Place::BenchHall(_)) => 1,
            Self::Place(_) => 2,
            Self::House => 3,
        }
    }
}

/// The boxes of the Places and the houses, from each foot to each roof.
pub fn table_solids(layout: &TableLayout) -> impl Iterator<Item = (Solid, Aabb3d)> {
    layout.roofs().map(|roof| {
        let solid = roof.place.map_or(Solid::House, Solid::Place);
        (solid, roof.bounds())
    })
}

/// The solid whose box `ray` enters first. A ray that starts inside a box enters it at once.
pub fn solid_under(ray: Ray3d, solids: impl IntoIterator<Item = (Solid, Aabb3d)>) -> Option<Solid> {
    let cast = RayCast3d::from_ray(ray, f32::INFINITY);
    let entries = solids
        .into_iter()
        .enumerate()
        .filter_map(|(order, (solid, bounds))| {
            let distance = cast.aabb_intersection_at(&bounds)?;
            Some(((solid.tie_rank(), order, solid), distance))
        });
    gt_select::pick(entries).map(|(.., solid)| solid)
}

/// The Place whose box the ray from the eye through the pointer enters first. A house in front of
/// a Place takes the click, and nothing is selected.
pub fn place_under_ray(layout: &TableLayout, ray: Ray3d) -> Option<Place> {
    match solid_under(ray, table_solids(layout))? {
        Solid::Place(place) => Some(place),
        Solid::SealedCase | Solid::House => None,
    }
}

/// The Benches whose hall centres lie in a drag box, in layout order. `corners_at` lays the box's
/// corners on the Table at an altitude; `None` where one of them misses it.
fn benches_in_box(
    layout: &TableLayout,
    mut corners_at: impl FnMut(f32) -> Option<[(f32, f32); 4]>,
) -> Option<Vec<BenchId>> {
    let mut benches = Vec::new();
    for box_ in &layout.places {
        let Place::BenchHall(bench) = box_.place else {
            continue;
        };
        let corners = corners_at(layout.foot_alt_m(box_))?;
        if places_in_box(layout, corners).contains(&box_.place) {
            benches.push(bench);
        }
    }
    Some(benches)
}

/// Pick a footprint including its edges. Halls take precedence, with ties in layout order. Only
/// the Watch Stair's staged click rule (`watch.rs`) still picks by footprint.
#[cfg(test)]
pub fn place_at(layout: &TableLayout, (x, y): (f32, f32)) -> Option<Place> {
    layout
        .places
        .iter()
        .filter(|footprint| {
            let [cx, cy] = footprint.centre_m.map(|metres| metres as f32);
            let [width, depth, _] = footprint.size_m;
            let half_width = width as f32 * 0.5;
            let half_depth = depth as f32 * 0.5;
            (cx - half_width..=cx + half_width).contains(&x)
                && (cy - half_depth..=cy + half_depth).contains(&y)
        })
        .map(|footprint| footprint.place)
        .min_by_key(|place| match place {
            Place::BenchHall(_) => 0,
            _ => 1,
        })
}

/// Return places in layout order whose centres lie in the corners' bounding rectangle.
pub fn places_in_box(layout: &TableLayout, corners: [(f32, f32); 4]) -> Vec<Place> {
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for (x, y) in corners {
        if !x.is_finite() || !y.is_finite() {
            return Vec::new();
        }
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    }

    layout
        .places
        .iter()
        .filter_map(|footprint| {
            let [x, y] = footprint.centre_m.map(|metres| metres as f32);
            ((min_x..=max_x).contains(&x) && (min_y..=max_y).contains(&y))
                .then_some(footprint.place)
        })
        .collect()
}

/// A ray from straight above a Table point (east, south).
#[cfg(test)]
pub(super) fn straight_down((east, south): (f32, f32)) -> Ray3d {
    Ray3d::new(Vec3::new(east, 2_000.0, south), Dir3::NEG_Y)
}

/// The ray from `eye` through `target`.
#[cfg(test)]
pub(super) fn ray_toward(eye: Vec3, target: Vec3) -> Ray3d {
    let direction = Dir3::new(target - eye).expect("the target is not the eye");
    Ray3d::new(eye, direction)
}

#[cfg(test)]
mod tests {
    use af_home::{command::HomeAction, ids::BenchId};
    use bevy::math::Vec3;

    use super::{
        HomeSelection, is_click, place_at, place_under_ray, places_in_box, ray_toward,
        straight_down, table_point, table_point_on_ray,
    };
    use crate::home::layout::{Place, TableLayout, builtin_table};

    impl HomeSelection {
        /// A gesture whose screen points are seen from straight above the Table points `project`
        /// gives.
        fn select_gesture(
            &mut self,
            layout: &TableLayout,
            press: (f32, f32),
            release: (f32, f32),
            replaying: bool,
            consumed: bool,
            mut project: impl FnMut((f32, f32)) -> Option<(f32, f32)>,
        ) {
            self.apply_gesture(layout, press, release, replaying, consumed, |point| {
                project(point).map(straight_down)
            });
        }
    }

    fn table_with_raised(places: &[Place]) -> TableLayout {
        let mut layout = builtin_table();
        for box_ in &mut layout.places {
            if places.contains(&box_.place) {
                box_.foot_cm = 1_000;
            }
        }
        layout
    }

    // The Weigh House's box reaches from 20 m west to 100 m east, from 100 m to 20 m north and from
    // 1,600 m to 1,640 m up.

    #[test]
    fn a_click_on_a_roof_selects_its_building() {
        let layout = builtin_table();
        let ray = straight_down((40.0, -60.0));
        assert_eq!(place_under_ray(&layout, ray), Some(Place::WeighHouse));
    }

    #[test]
    fn a_click_high_on_a_wall_selects_its_building_not_the_ground_far_behind_it() {
        let layout = builtin_table();
        // A shallow ray meets the south wall 4 m below the roof and the deck 360 m further north.
        let ray = ray_toward(
            Vec3::new(40.0, 1_646.0, 80.0),
            Vec3::new(40.0, 1_636.0, -20.0),
        );
        let ground = table_point_on_ray(ray, 1_600.0).unwrap();
        assert!(ground.1 < -370.0, "{ground:?}");
        assert_eq!(place_at(&layout, ground), None);
        assert_eq!(place_under_ray(&layout, ray), Some(Place::WeighHouse));
    }

    #[test]
    fn a_click_on_the_foot_of_a_wall_selects_its_building_and_half_a_metre_before_it_nothing() {
        let layout = builtin_table();
        let eye = Vec3::new(40.0, 1_700.0, 80.0);
        let at_the_foot = ray_toward(eye, Vec3::new(40.0, 1_600.0, -20.0));
        let before_the_foot = ray_toward(eye, Vec3::new(40.0, 1_600.0, -19.5));
        assert_eq!(
            place_under_ray(&layout, at_the_foot),
            Some(Place::WeighHouse)
        );
        assert_eq!(place_under_ray(&layout, before_the_foot), None);
    }

    #[test]
    fn of_two_buildings_on_the_ray_the_nearer_one_takes_the_click() {
        let layout = builtin_table();
        // A level ray at 1,610 m through both halls, 270 m south.
        let from_east = ray_toward(
            Vec3::new(400.0, 1_610.0, 270.0),
            Vec3::new(0.0, 1_610.0, 270.0),
        );
        let from_west = ray_toward(
            Vec3::new(-400.0, 1_610.0, 270.0),
            Vec3::new(0.0, 1_610.0, 270.0),
        );
        assert_eq!(
            place_under_ray(&layout, from_east),
            Some(Place::BenchHall(BenchId(1)))
        );
        assert_eq!(
            place_under_ray(&layout, from_west),
            Some(Place::BenchHall(BenchId(0)))
        );
    }

    #[test]
    fn a_house_in_front_of_a_place_takes_the_click_and_selects_nothing() {
        let layout = builtin_table();
        // The 10 m house at (-180, 160) stands south of the 30 m Tally Wall at (-180, 40).
        let level = |altitude| {
            ray_toward(
                Vec3::new(-180.0, altitude, 300.0),
                Vec3::new(-180.0, altitude, 0.0),
            )
        };
        assert_eq!(place_under_ray(&layout, level(1_605.0)), None);
        assert_eq!(
            place_under_ray(&layout, level(1_615.0)),
            Some(Place::TallyWall)
        );
    }

    #[test]
    fn from_40_m_beside_the_weigh_house_a_click_on_its_wall_selects_it() {
        let layout = builtin_table();
        // 40 m east of the east wall, level with the middle of the house, looking north along the
        // wall: the house's south-east foot lies behind the eye.
        let eye = Vec3::new(140.0, 1_620.0, -60.0);
        let on_the_wall = Vec3::new(100.0, 1_630.0, -99.0);
        let look = on_the_wall - eye;
        assert!(look.dot(Vec3::new(100.0, 1_600.0, -20.0) - eye) < 0.0);
        assert_eq!(
            place_under_ray(&layout, ray_toward(eye, on_the_wall)),
            Some(Place::WeighHouse)
        );
        let past_the_corner = Vec3::new(100.0, 1_630.0, -101.0);
        assert_eq!(
            place_under_ray(&layout, ray_toward(eye, past_the_corner)),
            None
        );
    }

    #[test]
    fn a_place_raised_by_10_m_is_hit_at_its_real_height() {
        let hall = Place::BenchHall(BenchId(0));
        // A level ray from the south at 1,630 m, over the flat hall's roof at 1,624 m.
        let ray = ray_toward(
            Vec3::new(-60.0, 1_630.0, 400.0),
            Vec3::new(-60.0, 1_630.0, 0.0),
        );
        assert_eq!(place_under_ray(&builtin_table(), ray), None);
        assert_eq!(
            place_under_ray(&table_with_raised(&[hall]), ray),
            Some(hall)
        );
    }

    #[test]
    fn a_drag_box_takes_each_hall_at_its_own_height() {
        let halls = [BenchId(0), BenchId(1)];
        // Seen from the south at 45 degrees, a screen point (east, south) lies over that Table
        // point at 1,600 m and 10 m further south at 1,610 m. Both hall centres are 270 m south.
        let boxed = |layout: &TableLayout, [north, south]: [f32; 2]| {
            let mut selection = HomeSelection::default();
            selection.apply_gesture(
                layout,
                (-100.0, north),
                (200.0, south),
                false,
                false,
                |(east, south)| {
                    let eye = Vec3::new(east, 1_700.0, south + 100.0);
                    Some(ray_toward(eye, Vec3::new(east, 1_600.0, south)))
                },
            );
            selection.benches
        };
        let both = table_with_raised(&halls.map(Place::BenchHall));
        assert_eq!(boxed(&both, [255.0, 265.0]), halls);
        assert!(boxed(&both, [265.0, 275.0]).is_empty());
        let first = table_with_raised(&[Place::BenchHall(BenchId(0))]);
        assert_eq!(boxed(&first, [255.0, 265.0]), [BenchId(0)]);
        assert_eq!(boxed(&first, [265.0, 275.0]), [BenchId(1)]);
    }

    #[test]
    fn ray_hits_deck_altitude_in_table_coordinates() {
        assert_eq!(
            table_point([10.0, 1700.0, 50.0], [1.0, -4.0, -1.0], 1600.0),
            Some((35.0, 25.0))
        );
        assert_eq!(
            table_point([10.0, 1600.0, 50.0], [1.0, -4.0, -1.0], 1600.0),
            Some((10.0, 50.0))
        );
    }

    #[test]
    fn parallel_rays_and_hits_behind_the_origin_miss() {
        let origin = [10.0, 1700.0, 50.0];
        assert_eq!(table_point(origin, [1.0, 0.0, 0.0], 1600.0), None);
        assert_eq!(table_point(origin, [1.0, 4.0, 0.0], 1600.0), None);
    }

    #[test]
    fn place_at_finds_hall_centre_and_includes_footprint_boundaries() {
        let mut layout = builtin_table();
        let hall = Place::BenchHall(BenchId(0));
        let footprint = layout
            .places
            .iter_mut()
            .find(|footprint| footprint.place == hall)
            .unwrap();
        footprint.size_m[0] = 91;
        let [x, y] = footprint.centre_m.map(|metres| metres as f32);

        assert_eq!(place_at(&layout, (x, y)), Some(hall));
        assert_eq!(place_at(&layout, (x + 45.5, y + 30.0)), Some(hall));
        assert_eq!(place_at(&layout, (x + 45.75, y + 30.0)), None);
    }

    #[test]
    fn place_at_prefers_a_hall_at_a_shared_edge() {
        let mut layout = builtin_table();
        let hall = Place::BenchHall(BenchId(0));
        let weigh_house = layout
            .places
            .iter_mut()
            .find(|footprint| footprint.place == Place::WeighHouse)
            .unwrap();
        // The Weigh House is first in the layout. Its south edge now touches the hall.
        weigh_house.centre_m = [-60, 200];
        assert_eq!(place_at(&layout, (-60.0, 239.0)), Some(Place::WeighHouse));
        assert_eq!(place_at(&layout, (-60.0, 240.0)), Some(hall));
    }

    #[test]
    fn reversed_rectangle_selects_both_hall_centres_on_its_boundary() {
        let layout = builtin_table();
        // The rectangle reaches the Tree Wall footprint, but its centre lies beyond x = 300.
        let corners = [
            (300.0, 270.0),
            (-60.0, 270.0),
            (-60.0, 250.0),
            (300.0, 250.0),
        ];
        assert_eq!(
            places_in_box(&layout, corners),
            vec![Place::BenchHall(BenchId(0)), Place::BenchHall(BenchId(1))]
        );
    }

    #[test]
    fn six_logical_pixels_is_an_inclusive_click_radius() {
        assert!(is_click((10.0, 20.0), (10.0, 20.0)));
        assert!(is_click((10.0, 20.0), (16.0, 20.0)));
        assert!(!is_click((10.0, 20.0), (16.01, 20.0)));
        assert!(!is_click((10.0, 20.0), (15.0, 24.0)));
    }

    #[test]
    fn clicks_select_the_release_place_and_clear_benches_outside_halls() {
        let layout = builtin_table();
        let mut selection = HomeSelection::default();

        selection.select_gesture(
            &layout,
            (-111.0, 270.0),
            (-105.0, 270.0),
            false,
            false,
            Some,
        );
        assert_eq!(selection.place, Some(Place::BenchHall(BenchId(0))));
        assert_eq!(selection.benches, [BenchId(0)]);

        selection.select_gesture(&layout, (330.0, 250.0), (330.0, 250.0), false, false, Some);
        assert_eq!(selection.place, Some(Place::TreeWall));
        assert!(selection.benches.is_empty());

        selection.select_gesture(&layout, (0.0, 0.0), (0.0, 0.0), false, false, Some);
        assert_eq!(selection, HomeSelection::default());
    }

    #[test]
    fn reversed_drag_uses_all_four_projected_corners_and_selects_only_halls() {
        let layout = builtin_table();
        let mut selection = HomeSelection {
            benches: vec![BenchId(1)],
            place: Some(Place::BenchHall(BenchId(1))),
        };

        // The other two corners project to (-60, 270) and (330, 250),
        // setting the x bounds that include Bench 1 and the Tree Wall.
        selection.select_gesture(
            &layout,
            (20.0, 10.0),
            (10.0, 0.0),
            false,
            false,
            |(x, y)| Some((150.0 + 18.0 * (x - 10.0) - 21.0 * y, 250.0 + 2.0 * y)),
        );
        assert_eq!(selection.place, None);
        assert_eq!(selection.benches, [BenchId(0), BenchId(1)]);
    }

    #[test]
    fn incomplete_drag_projection_preserves_the_selection() {
        let layout = builtin_table();
        let mut selection = HomeSelection {
            benches: vec![BenchId(0)],
            place: Some(Place::BenchHall(BenchId(0))),
        };

        selection.select_gesture(
            &layout,
            (-60.0, 270.0),
            (150.0, 250.0),
            false,
            false,
            |point| (point != (-60.0, 250.0)).then_some(point),
        );
        assert_eq!(selection.place, Some(Place::BenchHall(BenchId(0))));
        assert_eq!(selection.benches, [BenchId(0)]);
    }

    #[test]
    fn replay_and_consumed_input_leave_selection_and_actions_untouched() {
        let layout = builtin_table();
        let mut selection = HomeSelection {
            benches: vec![BenchId(1)],
            place: Some(Place::BenchHall(BenchId(1))),
        };

        for (replaying, consumed) in [(true, false), (false, true)] {
            selection.select_gesture(&layout, (0.0, 0.0), (0.0, 0.0), replaying, consumed, |_| {
                panic!("ignored gestures must skip projection")
            });
            assert_eq!(selection.place, Some(Place::BenchHall(BenchId(1))));
            assert_eq!(selection.benches, [BenchId(1)]);
            assert!(selection.stop_actions(replaying, consumed).is_empty());
        }
    }

    #[test]
    fn stop_actions_are_unique_and_in_bench_order() {
        let selection = HomeSelection {
            benches: vec![BenchId(1), BenchId(0), BenchId(1), BenchId(0)],
            place: None,
        };

        assert_eq!(
            selection.stop_actions(false, false),
            [
                HomeAction::Stop { bench: BenchId(0) },
                HomeAction::Stop { bench: BenchId(1) },
            ]
        );
        assert!(
            HomeSelection::default()
                .stop_actions(false, false)
                .is_empty()
        );
    }
}
