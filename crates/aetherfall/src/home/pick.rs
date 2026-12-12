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
    /// Apply a primary gesture using the caller's screen-to-Table projection.
    /// A missed click clears selection. An incomplete drag projection leaves it intact.
    pub fn select_gesture(
        &mut self,
        layout: &TableLayout,
        press: (f32, f32),
        release: (f32, f32),
        replaying: bool,
        consumed: bool,
        mut project: impl FnMut((f32, f32)) -> Option<(f32, f32)>,
    ) {
        if replaying || consumed {
            return;
        }

        if is_click(press, release) {
            self.place = project(release).and_then(|point| place_at(layout, point));
            self.benches.clear();
            if let Some(Place::BenchHall(bench)) = self.place {
                self.benches.push(bench);
            }
            return;
        }

        let screen_corners = [press, (release.0, press.1), release, (press.0, release.1)];
        let [Some(a), Some(b), Some(c), Some(d)] = screen_corners.map(project) else {
            return;
        };
        self.place = None;
        self.benches = places_in_box(layout, [a, b, c, d])
            .into_iter()
            .filter_map(|place| match place {
                Place::BenchHall(bench) => Some(bench),
                _ => None,
            })
            .collect();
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

/// Intersect the ray with deck altitude. World X and Z map to Table east and south.
pub fn table_point(origin: [f32; 3], dir: [f32; 3], deck_alt_m: f32) -> Option<(f32, f32)> {
    let [x, y, z] = origin;
    let [dx, dy, dz] = dir;
    if dy == 0.0 || !dy.is_finite() {
        return None;
    }

    let t = (deck_alt_m - y) / dy;
    if !t.is_finite() || t < 0.0 {
        return None;
    }

    let hit = (x + dx * t, z + dz * t);
    (hit.0.is_finite() && hit.1.is_finite()).then_some(hit)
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

    use super::{HomeSelection, is_click, place_at, places_in_box, table_point};
    use crate::home::layout::{Place, builtin_table};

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
