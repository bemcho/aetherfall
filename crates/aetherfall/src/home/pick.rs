//! Ray and footprint queries, selection, and Stop actions for the Table.

use af_home::{command::HomeAction, ids::BenchId};
use bevy::prelude::Resource;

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
    /// Apply a primary gesture. `project_at` gives the Table point under a screen point at an
    /// altitude, and each Place is asked for at the altitude of its own foot.
    /// A missed click clears selection. An incomplete drag projection leaves it intact.
    pub fn apply_gesture(
        &mut self,
        layout: &TableLayout,
        press: (f32, f32),
        release: (f32, f32),
        replaying: bool,
        consumed: bool,
        mut project_at: impl FnMut((f32, f32), f32) -> Option<(f32, f32)>,
    ) {
        if replaying || consumed {
            return;
        }

        if is_click(press, release) {
            self.place = place_under_pointer(layout, |alt_m| project_at(release, alt_m));
            self.benches.clear();
            if let Some(Place::BenchHall(bench)) = self.place {
                self.benches.push(bench);
            }
            return;
        }

        let screen_corners = [press, (release.0, press.1), release, (press.0, release.1)];
        let corners_at = |alt_m| {
            let [a, b, c, d] = screen_corners.map(|corner| project_at(corner, alt_m));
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

/// The Place whose footprint is under the pointer at the altitude of its own foot. `point_at`
/// gives the Table point under the pointer at an altitude. Where the pointer passes over one Place
/// to a lower one, it meets the higher one first.
pub fn place_under_pointer(
    layout: &TableLayout,
    mut point_at: impl FnMut(f32) -> Option<(f32, f32)>,
) -> Option<Place> {
    layout
        .places
        .iter()
        .filter(|box_| {
            point_at(layout.foot_alt_m(box_)).and_then(|point| place_at(layout, point))
                == Some(box_.place)
        })
        .max_by_key(|box_| box_.foot_cm)
        .map(|box_| box_.place)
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

/// Pick a footprint including its edges. Halls take precedence, with ties in layout order.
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

#[cfg(test)]
mod tests {
    use af_home::{command::HomeAction, ids::BenchId};

    use super::{
        HomeSelection, is_click, place_at, place_under_pointer, places_in_box, table_point,
    };
    use crate::home::layout::{Place, TableLayout, builtin_table};

    impl HomeSelection {
        /// A gesture whose screen points lie over the same Table points at every altitude.
        fn select_gesture(
            &mut self,
            layout: &TableLayout,
            press: (f32, f32),
            release: (f32, f32),
            replaying: bool,
            consumed: bool,
            mut project: impl FnMut((f32, f32)) -> Option<(f32, f32)>,
        ) {
            self.apply_gesture(layout, press, release, replaying, consumed, |point, _| {
                project(point)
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

    #[test]
    fn a_click_on_a_place_raised_by_10_m_hits_it_where_the_flat_deck_would_miss_it() {
        let raised = table_with_raised(&[Place::Vault]);
        let flat = builtin_table();
        // Seen from the south at 45 degrees. The Vault reaches from 205 m to 255 m south.
        let place_seen = |layout: &TableLayout, south_at_1600_m: f32| {
            let origin = [-330.0, 1_700.0, south_at_1600_m + 100.0];
            place_under_pointer(layout, |alt_m| {
                table_point(origin, [0.0, -1.0, -1.0], alt_m)
            })
        };
        assert_eq!(place_seen(&raised, 200.0), Some(Place::Vault));
        assert_eq!(place_seen(&flat, 200.0), None);
        assert_eq!(place_seen(&raised, 250.0), None);
        assert_eq!(place_seen(&flat, 250.0), Some(Place::Vault));
    }

    #[test]
    fn the_pointer_meets_a_raised_place_before_the_lower_one_behind_it() {
        let hall = Place::BenchHall(BenchId(0));
        let point_at = |alt_m| table_point([-18.0, 1_611.0, 303.0], [0.0, -1.0, -33.0], alt_m);
        assert_eq!(point_at(1_610.0), Some((-18.0, 270.0)));
        assert_eq!(point_at(1_600.0), Some((-18.0, -60.0)));
        assert_eq!(
            place_under_pointer(&builtin_table(), point_at),
            Some(Place::WeighHouse)
        );
        assert_eq!(
            place_under_pointer(&table_with_raised(&[hall]), point_at),
            Some(hall)
        );
    }

    #[test]
    fn a_drag_box_takes_each_hall_at_its_own_height() {
        let halls = [BenchId(0), BenchId(1)];
        // Screen points are the Table points at 1,600 m. Seen from the south at 45 degrees, they
        // lie 10 m further south at 1,610 m. Both hall centres are 270 m south.
        let boxed = |layout: &TableLayout, [north, south]: [f32; 2]| {
            let mut selection = HomeSelection::default();
            selection.apply_gesture(
                layout,
                (-100.0, north),
                (200.0, south),
                false,
                false,
                |(east, south), alt_m| Some((east, south + alt_m - 1_600.0)),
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
