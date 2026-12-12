//! App data for the Table's grey-box scene.

use af_home::ids::BenchId;
use af_sim::ids::{Faction, IslandId};
use gt_camera::Orbit;
use serde::Deserialize;
use std::collections::BTreeSet;

use crate::{camera, pick::DeckRect};

const TABLE_RON: &str = include_str!("../../../../data/home/table.ron");
// Home zoom range (V2 L1324, M9 Task 7).
const MIN_TABLE_ZOOM_M: i32 = 200;
const MAX_TABLE_ZOOM_M: i32 = 1_500;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TableLayout {
    pub deck: Deck,
    pub places: Vec<PlaceBox>,
    pub window_boxes: Vec<[i32; 2]>,
    pub window_box_size_m: [i32; 3],
    pub stair_segments: Vec<[[i32; 2]; 2]>,
    pub stair_width_m: i32,
    pub silhouettes: Vec<Silhouette>,
    pub camera: TableCamera,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Deck {
    pub size_m: [i32; 2],
    pub top_alt_m: i32,
    pub thickness_m: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
pub enum Place {
    WeighHouse,
    Cradle,
    TallyWall,
    Vault,
    BenchHall(BenchId),
    TreeWall,
    CovenantLamp,
    WatchStair,
}

const REQUIRED_PLACES: [Place; 9] = [
    Place::WeighHouse,
    Place::Cradle,
    Place::TallyWall,
    Place::Vault,
    Place::BenchHall(BenchId(0)),
    Place::BenchHall(BenchId(1)),
    Place::TreeWall,
    Place::CovenantLamp,
    Place::WatchStair,
];

impl Place {
    pub fn key(&self) -> String {
        match self {
            Self::WeighHouse => "weigh_house",
            Self::Cradle => "cradle",
            Self::TallyWall => "tally_wall",
            Self::Vault => "vault",
            Self::BenchHall(BenchId(id)) => return format!("bench_hall_{}", u16::from(*id) + 1),
            Self::TreeWall => "tree_wall",
            Self::CovenantLamp => "covenant_lamp",
            Self::WatchStair => "watch_stair",
        }
        .to_owned()
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlaceBox {
    pub place: Place,
    pub centre_m: [i32; 2],
    pub size_m: [i32; 3],
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Silhouette {
    pub district: String,
    pub faction: Option<Faction>,
    pub centre_m: [i32; 2],
    pub size_m: [i32; 2],
    pub alt_m: [i32; 2],
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TableCamera {
    pub start_focus_m: [i32; 2],
    pub start_distance_m: i32,
    pub bounds_m: [[i32; 2]; 2],
}

// Doubled metres keep half-metre edges exact for odd box sizes.
struct Footprint {
    min: [i64; 2],
    max: [i64; 2],
}

impl Footprint {
    fn centred(centre_m: [i32; 2], size_m: [i32; 2]) -> Self {
        let centre = centre_m.map(|metres| i64::from(metres) * 2);
        let size = size_m.map(i64::from);
        Self {
            min: [0, 1].map(|axis| centre[axis] - size[axis]),
            max: [0, 1].map(|axis| centre[axis] + size[axis]),
        }
    }

    fn contains(&self, other: &Self) -> bool {
        (0..2).all(|axis| self.min[axis] <= other.min[axis] && other.max[axis] <= self.max[axis])
    }

    fn contains_point(&self, point_m: [i32; 2]) -> bool {
        self.contains(&Self::centred(point_m, [0, 0]))
    }

    fn overlaps(&self, other: &Self) -> bool {
        (0..2).all(|axis| self.min[axis] < other.max[axis] && other.min[axis] < self.max[axis])
    }
}

impl TableLayout {
    pub fn place_box(&self, place: Place) -> &PlaceBox {
        self.places
            .iter()
            .find(|box_| box_.place == place)
            .unwrap_or_else(|| panic!("table.ron: places: missing {}", place.key()))
    }

    fn validate(&self) -> Result<(), String> {
        if self.deck.size_m.iter().any(|&size| size <= 0) {
            return Err(table_error("deck.size_m", "dimensions must be positive"));
        }
        if self.deck.thickness_m <= 0 {
            return Err(table_error("deck.thickness_m", "must be positive"));
        }
        let deck = Footprint::centred([0, 0], self.deck.size_m);
        self.validate_places()?;
        self.validate_boxes(&deck)?;

        if self.stair_width_m <= 0 {
            return Err(table_error("stair_width_m", "must be positive"));
        }
        for (index, segment) in self.stair_segments.iter().enumerate() {
            for (end, point) in segment.iter().enumerate() {
                if !deck.contains_point(*point) {
                    return Err(table_error(
                        &format!("stair_segments[{index}][{end}]"),
                        "endpoint is outside the deck",
                    ));
                }
            }
            if segment[0] == segment[1] {
                return Err(table_error(
                    &format!("stair_segments[{index}]"),
                    "endpoints must be distinct",
                ));
            }
        }
        self.camera.validate(&deck)
    }

    fn validate_places(&self) -> Result<(), String> {
        let mut seen = BTreeSet::new();
        for (index, box_) in self.places.iter().enumerate() {
            let place = box_.place;
            if !REQUIRED_PLACES.contains(&place) {
                return Err(table_error(
                    &format!("places[{index}].place"),
                    format!("unexpected {}", place.key()),
                ));
            }
            if !seen.insert(place) {
                return Err(table_error(
                    &format!("places[{index}].place"),
                    format!("duplicate {}", place.key()),
                ));
            }
        }
        for place in REQUIRED_PLACES {
            if !seen.contains(&place) {
                return Err(table_error("places", format!("missing {}", place.key())));
            }
        }
        Ok(())
    }

    fn validate_boxes(&self, deck: &Footprint) -> Result<(), String> {
        if self.window_box_size_m.iter().any(|&size| size <= 0) {
            return Err(table_error(
                "window_box_size_m",
                "dimensions must be positive",
            ));
        }
        let places = self
            .places
            .iter()
            .enumerate()
            .map(|(index, box_)| (format!("places[{index}]"), box_.centre_m, box_.size_m));
        let windows = self
            .window_boxes
            .iter()
            .enumerate()
            .map(|(index, &centre)| {
                (
                    format!("window_boxes[{index}]"),
                    centre,
                    self.window_box_size_m,
                )
            });
        let mut checked: Vec<(String, Footprint)> = Vec::new();
        for (field, centre, [width, depth, height]) in places.chain(windows) {
            if width <= 0 || depth <= 0 || height <= 0 {
                return Err(table_error(
                    &format!("{field}.size_m"),
                    "dimensions must be positive",
                ));
            }
            let footprint = Footprint::centred(centre, [width, depth]);
            if !deck.contains(&footprint) {
                return Err(table_error(&field, "footprint extends outside the deck"));
            }
            if let Some((other, _)) = checked.iter().find(|(_, other)| footprint.overlaps(other)) {
                return Err(table_error(&field, format!("overlaps {other}")));
            }
            checked.push((field, footprint));
        }
        Ok(())
    }
}

impl TableCamera {
    /// Low and high focus corners in world metres, ordered by `validate`.
    pub fn focus_corners(&self) -> [[f32; 2]; 2] {
        self.bounds_m
            .map(|corner| corner.map(|metres| metres as f32))
    }

    fn validate(&self, deck: &Footprint) -> Result<(), String> {
        let [min_m, max_m] = self.bounds_m;
        if (0..2).any(|axis| min_m[axis] > max_m[axis])
            || !deck.contains_point(min_m)
            || !deck.contains_point(max_m)
        {
            return Err(table_error(
                "camera.bounds_m",
                "bounds must be ordered and lie on the deck",
            ));
        }
        if !(0..2).all(|axis| (min_m[axis]..=max_m[axis]).contains(&self.start_focus_m[axis])) {
            return Err(table_error(
                "camera.start_focus_m",
                "must lie within camera.bounds_m",
            ));
        }
        if !(MIN_TABLE_ZOOM_M..=MAX_TABLE_ZOOM_M).contains(&self.start_distance_m) {
            return Err(table_error(
                "camera.start_distance_m",
                format!("must be between {MIN_TABLE_ZOOM_M} and {MAX_TABLE_ZOOM_M} metres"),
            ));
        }
        Ok(())
    }
}

fn table_error(field: &str, message: impl std::fmt::Display) -> String {
    format!("table.ron: {field}: {message}")
}

pub fn parse_table(text: &str) -> Result<TableLayout, String> {
    let table: TableLayout = ron::from_str(text).map_err(|error| table_error("(parse)", error))?;
    table.validate()?;
    Ok(table)
}

pub fn builtin_table() -> TableLayout {
    parse_table(TABLE_RON).unwrap_or_else(|error| panic!("{error}"))
}

pub fn table_orbit(layout: &TableLayout) -> Orbit {
    let deck = &layout.deck;
    let camera_layout = &layout.camera;
    let mut orbit = camera::start_orbit(&DeckRect {
        island: IslandId(0), // start_orbit only reads the centre and altitude.
        centre: camera_layout.start_focus_m.map(|metres| metres as f32),
        half: deck.size_m.map(|metres| metres as f32 / 2.0),
        alt: deck.top_alt_m as f32,
    });
    orbit.distance = camera_layout.start_distance_m as f32;
    orbit.min_distance = MIN_TABLE_ZOOM_M as f32;
    orbit.max_distance = MAX_TABLE_ZOOM_M as f32;
    orbit.focus_bounds = Some(camera_layout.focus_corners());
    orbit
}

/// Centre, length and yaw for a strip whose long axis is +X in its local frame.
pub fn segment_pose(a: [i32; 2], b: [i32; 2]) -> ([f32; 2], f32, f32) {
    let centre = [0, 1].map(|axis| (i64::from(a[axis]) + i64::from(b[axis])) as f32 * 0.5);
    let [dx, dy] = [0, 1].map(|axis| (i64::from(b[axis]) - i64::from(a[axis])) as f32);
    // Map south is world +Z. Positive yaw about +Y turns +X toward -Z.
    (centre, dx.hypot(dy), -dy.atan2(dx))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_builtin_table_has_the_planned_deck_and_scene_counts() {
        let table = builtin_table();
        assert_eq!(table.deck.size_m, [1_200, 800]); // V2 L1519
        assert_eq!(table.deck.top_alt_m, 1_600); // V2 L442
        assert_eq!(table.deck.thickness_m, 40);
        assert_eq!(table.window_boxes.len(), 40); // V2 L1519
        assert_eq!(table.stair_segments.len(), 12); // V2 L1519
        assert_eq!(table.silhouettes.len(), 6); // V2 L462
    }

    #[test]
    fn the_builtin_table_has_one_box_per_place() {
        let table = builtin_table();
        assert_eq!(table.places.len(), 9);
        assert_eq!(
            table.place_box(Place::BenchHall(BenchId(0))).centre_m,
            [-60, 270]
        );
        assert_eq!(
            table.place_box(Place::BenchHall(BenchId(1))).centre_m,
            [150, 270]
        );
        assert_eq!(Place::WeighHouse.key(), "weigh_house");
        assert_eq!(Place::BenchHall(BenchId(0)).key(), "bench_hall_1");
        assert_eq!(Place::WatchStair.key(), "watch_stair");
    }

    #[test]
    fn misplaced_anchors_name_their_index() {
        for (original, replacement, field) in [
            ("(-180, -370)", "(700, -370)", "window_boxes[3]"),
            // The centre is on the deck but the footprint crosses the east rim.
            ("(520, -250)", "(561, -250)", "places[8]"),
            ("(420, 20)", "(601, 20)", "stair_segments[11][1]"),
        ] {
            let error = parse_table(&TABLE_RON.replace(original, replacement)).unwrap_err();
            assert!(
                error.starts_with(&format!("table.ron: {field}:")),
                "{error}"
            );
        }
    }

    #[test]
    fn overlapping_boxes_are_refused_across_box_types() {
        for (original, replacement, earlier, later) in [
            ("(520, -250)", "(40, -60)", "places[0]", "places[8]"),
            ("(-180, -370)", "(40, -60)", "places[0]", "window_boxes[3]"),
            (
                "(-180, -370)",
                "(-300, -370)",
                "window_boxes[2]",
                "window_boxes[3]",
            ),
        ] {
            let error = parse_table(&TABLE_RON.replace(original, replacement)).unwrap_err();
            assert_eq!(error, format!("table.ron: {later}: overlaps {earlier}"));
        }
    }

    #[test]
    fn odd_footprints_keep_their_half_metre_edges() {
        let deck = Footprint::centred([0, 0], [1_200, 800]);
        let at_edge = Footprint::centred([600, 0], [1, 1]);
        let just_inside = Footprint::centred([599, 0], [1, 1]);
        let touching = Footprint::centred([598, 0], [1, 1]);
        assert!(!deck.contains(&at_edge));
        assert!(deck.contains(&just_inside));
        assert!(!just_inside.overlaps(&touching));
    }

    #[test]
    fn duplicate_missing_and_unknown_places_are_refused() {
        let duplicate = TABLE_RON.replace("BenchHall(1)", "BenchHall(0)");
        assert_eq!(
            parse_table(&duplicate).unwrap_err(),
            "table.ron: places[6].place: duplicate bench_hall_1"
        );
        let missing: String = TABLE_RON
            .lines()
            .filter(|line| !line.contains("BenchHall(1)"))
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(
            parse_table(&missing).unwrap_err(),
            "table.ron: places: missing bench_hall_2"
        );
        let unknown = TABLE_RON.replace("BenchHall(1)", "BenchHall(2)");
        assert_eq!(
            parse_table(&unknown).unwrap_err(),
            "table.ron: places[6].place: unexpected bench_hall_3"
        );
    }

    #[test]
    fn an_unknown_table_field_is_refused() {
        let error =
            parse_table(&TABLE_RON.replace("thickness_m: 40", "thickness: 40")).unwrap_err();
        assert!(error.starts_with("table.ron: (parse):"), "{error}");
        assert!(error.contains("thickness"), "{error}");
    }

    #[test]
    fn the_camera_starts_on_the_table_at_home_zoom() {
        let camera = builtin_table().camera;
        assert_eq!(camera.bounds_m, [[-600, -400], [600, 400]]);
        assert_eq!(camera.start_focus_m, [0, 0]);
        assert_eq!(camera.start_distance_m, 900);
        for (original, replacement, field) in [
            ("(600, 400)", "(601, 400)", "camera.bounds_m"),
            (
                "((-600, -400), (600, 400))",
                "((600, 400), (-600, -400))",
                "camera.bounds_m",
            ),
            (
                "start_focus_m: (0, 0)",
                "start_focus_m: (0, 401)",
                "camera.start_focus_m",
            ),
            (
                "start_distance_m: 900",
                "start_distance_m: 199",
                "camera.start_distance_m",
            ),
            (
                "start_distance_m: 900",
                "start_distance_m: 1501",
                "camera.start_distance_m",
            ),
        ] {
            let error = parse_table(&TABLE_RON.replace(original, replacement)).unwrap_err();
            assert!(
                error.starts_with(&format!("table.ron: {field}:")),
                "{error}"
            );
        }
    }

    #[test]
    fn the_table_orbit_uses_layout_start_and_camera_bounds() {
        let orbit = table_orbit(&builtin_table());
        assert_eq!(orbit.focus, [0.0, 1_600.0, 0.0]);
        assert_eq!(orbit.yaw, 0.0);
        assert_eq!(orbit.pitch, 60.0_f32.to_radians());
        assert_eq!(orbit.distance, 900.0);
        assert_eq!(orbit.min_distance, 200.0);
        assert_eq!(orbit.max_distance, 1_500.0);
        assert_eq!(orbit.focus_bounds, Some([[-600.0, -400.0], [600.0, 400.0]]));
    }

    #[test]
    fn a_segment_pose_is_centred_and_turned_along_it() {
        let (centre, length, yaw) = segment_pose([0, 0], [10, 0]);
        assert_eq!(centre, [5.0, 0.0]);
        assert_eq!(length, 10.0);
        assert_eq!(yaw, 0.0);
        let (centre, length, yaw) = segment_pose([0, 0], [0, 10]);
        assert_eq!(centre, [0.0, 5.0]);
        assert_eq!(length, 10.0);
        assert!((yaw + std::f32::consts::FRAC_PI_2).abs() < 1e-6);
    }

    #[test]
    fn every_place_and_district_has_a_label() {
        let table = builtin_table();
        let text = super::super::text::HomeText::builtin().unwrap();
        for box_ in table.places {
            assert!(
                !text
                    .line(&format!("places.{}", box_.place.key()))
                    .is_empty()
            );
        }
        for silhouette in table.silhouettes {
            assert!(
                !text
                    .line(&format!("districts.{}", silhouette.district))
                    .is_empty()
            );
        }
    }
}
