//! Ray and footprint queries, selection, and Stop actions for the Table.

use af_home::{command::HomeAction, ids::BenchId};
#[cfg(test)]
use bevy::math::{Dir3, Vec3};
use bevy::{
    math::Vec3A,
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
    /// A click selects the Place whose box that ray enters first among `solids`; a drag lays its
    /// corners on the Table at the altitude of each hall's foot. A missed click clears selection.
    /// An incomplete drag projection leaves it intact.
    pub fn apply_gesture(
        &mut self,
        solids: TableSolids,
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
            self.select(ray_at(release).and_then(|ray| solids.place_under(ray)));
            return;
        }

        let corner_rays =
            [press, (release.0, press.1), release, (press.0, release.1)].map(&mut ray_at);
        let corners_at = |alt_m| {
            let [a, b, c, d] = corner_rays.map(|ray| table_point_on_ray(ray?, alt_m));
            Some([a?, b?, c?, d?])
        };
        if let Some(benches) = benches_in_box(solids.layout, corners_at) {
            self.place = None;
            self.benches = benches;
        }
    }

    /// Selects one place, and its Bench when the place is a hall. `None` clears the selection.
    pub fn select(&mut self, place: Option<Place>) {
        self.place = place;
        self.benches.clear();
        if let Some(Place::BenchHall(bench)) = place {
            self.benches.push(bench);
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

/// What a click on the Table can meet: the Places and the houses of `layout`, from each foot to
/// each roof, and the sealed case where it is drawn. Selection and the Tender card both ask here.
#[derive(Clone, Copy)]
pub struct TableSolids<'a> {
    pub layout: &'a TableLayout,
    /// The drawn case's box, at Bench 1's hall or at the Vault door; `None` before Long Count's
    /// proof.
    pub case: Option<Aabb3d>,
}

impl<'a> TableSolids<'a> {
    fn boxes(self) -> impl Iterator<Item = (Solid, Aabb3d)> + 'a {
        let buildings = self.layout.roofs().map(|roof| {
            let solid = roof.place.map_or(Solid::House, Solid::Place);
            (solid, roof.bounds())
        });
        let case = self.case.map(|bounds| (Solid::SealedCase, bounds));
        buildings.chain(case)
    }

    /// The solid whose box `ray` enters first; ties go by `Solid::tie_rank`, then by list order.
    pub fn first_under(self, ray: Ray3d) -> Option<Solid> {
        let ranked = self
            .boxes()
            .enumerate()
            .map(|(order, (solid, bounds))| ((solid.tie_rank(), order, solid), bounds));
        solid_under(ray, ranked).map(|(.., solid)| solid)
    }

    /// The Place whose box the ray from the eye through the pointer enters first. A house or the
    /// case in front of a Place takes the click, and nothing is selected.
    pub fn place_under(self, ray: Ray3d) -> Option<Place> {
        match self.first_under(ray)? {
            Solid::Place(place) => Some(place),
            Solid::SealedCase | Solid::House => None,
        }
    }
}

// R-FIRST-HIT: replace with gt_select::first_hit at the next template PIN bump.
/// The key of the box `ray` enters first, the lowest key on a tie. A ray that starts inside a box
/// enters it at once.
pub fn solid_under<K: Copy + Ord>(
    ray: Ray3d,
    boxes: impl IntoIterator<Item = (K, Aabb3d)>,
) -> Option<K> {
    let cast = RayCast3d::from_ray(ray, f32::INFINITY);
    let entries = boxes.into_iter().filter_map(|(key, bounds)| {
        let distance = cast.aabb_intersection_at(&slabs_without_nan(ray, bounds)?)?;
        Some((key, distance))
    });
    gt_select::pick(entries)
}

/// Bevy's ray-box test multiplies by 1/direction: on an axis the ray does not move along, a start
/// exactly on a face gives 0 x inf = NaN, and the NaN can win its min/max and turn a miss into a
/// hit. Such an axis is decided here instead: the ray runs inside the box's slab (faces included)
/// or misses the box, and an inside slab is made endless so the test sees no NaN.
fn slabs_without_nan(ray: Ray3d, bounds: Aabb3d) -> Option<Aabb3d> {
    let parallel = Vec3A::from(ray.direction.as_vec3()).cmpeq(Vec3A::ZERO);
    let origin = Vec3A::from(ray.origin);
    let inside = origin.cmpge(bounds.min) & origin.cmple(bounds.max);
    if (parallel & !inside).any() {
        return None;
    }
    Some(Aabb3d {
        min: Vec3A::select(parallel, Vec3A::NEG_INFINITY, bounds.min),
        max: Vec3A::select(parallel, Vec3A::INFINITY, bounds.max),
    })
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
        HomeSelection, TableSolids, is_click, place_at, places_in_box, ray_toward, solid_under,
        straight_down, table_point, table_point_on_ray,
    };
    use crate::home::{
        layout::{Place, TableLayout, builtin_table},
        scene::{CaseSpot, case_bounds, case_point},
    };

    /// The Table with no case drawn, as before Long Count's proof.
    fn without_the_case(layout: &TableLayout) -> TableSolids<'_> {
        TableSolids { layout, case: None }
    }

    fn place_under_ray(layout: &TableLayout, ray: bevy::shape::Ray3d) -> Option<Place> {
        without_the_case(layout).place_under(ray)
    }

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
            let solids = without_the_case(layout);
            self.apply_gesture(solids, press, release, replaying, consumed, |point| {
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
    fn a_click_just_above_a_walls_foot_selects_the_building_and_half_a_metre_before_it_nothing() {
        let layout = builtin_table();
        let eye = Vec3::new(40.0, 1_700.0, 80.0);
        let above_the_foot = ray_toward(eye, Vec3::new(40.0, 1_600.5, -20.0));
        let before_the_foot = ray_toward(eye, Vec3::new(40.0, 1_600.0, -19.5));
        assert_eq!(
            place_under_ray(&layout, above_the_foot),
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
    fn an_eye_40_m_beside_a_wall_hits_its_box_though_part_of_the_box_lies_behind_the_rays_start() {
        let layout = builtin_table();
        // A hand-placed eye 40 m east of the Weigh House's east wall, level with the middle of the
        // house; the click ray runs north along the wall, so the house's south-east foot lies
        // behind the ray's start. This is no camera orbit: it proves only that a box reaching
        // behind the ray's start is still entered where the ray meets it.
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
    fn a_ray_along_a_face_plane_misses_a_box_it_does_not_cross() {
        let hall = Place::BenchHall(BenchId(0));
        // The hall reaches from 105 m to 15 m west and from 240 m to 300 m south. Both rays run
        // straight down in the plane of its south face; only the second one runs over the hall.
        let bounds = builtin_table()
            .roofs()
            .find(|roof| roof.place == Some(hall))
            .unwrap()
            .bounds();
        let beside = straight_down((0.0, 300.0));
        let over = straight_down((-60.0, 300.0));
        assert_eq!(solid_under(beside, [(hall, bounds)]), None);
        assert_eq!(solid_under(over, [(hall, bounds)]), Some(hall));
    }

    #[test]
    fn a_click_through_the_cases_front_selects_nothing_behind_it_at_the_hall_or_the_vault_door() {
        let layout = builtin_table();
        // At the hall the case stands before the hall's south face (before the Tender prompt
        // opens as while it is open); once a Tender is filed it stands before the Vault's.
        for (spot, behind) in [
            (CaseSpot::BenchHall, Place::BenchHall(BenchId(0))),
            (CaseSpot::VaultDoor, Place::Vault),
        ] {
            let case = case_bounds(case_point(&layout, spot));
            let middle = Vec3::from((case.min + case.max) * 0.5);
            // A level ray from 1 m south of the case's front, through its middle to the north.
            let eye = Vec3::new(middle.x, middle.y, case.max.z + 1.0);
            let click = |case| {
                let mut selection = HomeSelection::default();
                let solids = TableSolids {
                    layout: &layout,
                    case,
                };
                let ray = ray_toward(eye, middle);
                selection
                    .apply_gesture(solids, (0.0, 0.0), (0.0, 0.0), false, false, |_| Some(ray));
                selection.place
            };
            assert_eq!(click(None), Some(behind), "{spot:?}");
            assert_eq!(click(Some(case)), None, "{spot:?}");
        }
    }

    #[test]
    fn a_drag_box_takes_each_hall_at_its_own_height() {
        let halls = [BenchId(0), BenchId(1)];
        // Seen from the south at 45 degrees, a screen point (east, south) lies over that Table
        // point at 1,600 m and 10 m further south at 1,610 m. Both hall centres are 270 m south.
        let boxed = |layout: &TableLayout, [north, south]: [f32; 2]| {
            let mut selection = HomeSelection::default();
            selection.apply_gesture(
                without_the_case(layout),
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
