//! Ray and footprint queries for the Table.

use super::layout::{Place, TableLayout};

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
    use af_home::ids::BenchId;

    use super::{place_at, places_in_box, table_point};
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
}
