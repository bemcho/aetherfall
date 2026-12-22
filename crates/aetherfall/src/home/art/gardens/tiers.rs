//! Which garden mesh draws at which camera distance: Bevy's `VisibilityRange` from the plant's
//! projected size.
//!
//! The planting study's estimate (`budget.json`) culls a plant under 4 px and draws its detail
//! mesh over 84 px at 1280x720. A plant `size` metres across projects `size * focal / distance`
//! pixels, where `focal` is the view's focal length in pixels: half the view height over the
//! tangent of half the vertical field of view. Home's 45 degrees at 720 px give 869 px, the
//! study's 24.4 mm lens on its 36 mm wide, 1280 px frame. Home switches to the detail mesh over
//! 72 px, farther out than the study ([`DETAIL_PX`]).
//!
//! Each switch and cull fades over a band around its distance, Bevy's dithered crossfade, so a
//! camera resting on a threshold sees a steady blend instead of a mesh popping in and out. A cull
//! fades over a tenth of its distance either way. The switch between the two meshes fades over
//! less ([`SWITCH_MARGIN`]). A plant's size is rounded up to a step of the square root of two, so
//! the ranges are few (Bevy uploads each distinct range once) and a plant is never culled before
//! its own 4 px.

use std::{f32::consts::FRAC_PI_4, ops::Range};

use bevy::camera::visibility::VisibilityRange;

use super::{GardenQuality, layout::Tier};

/// The view height the study's thresholds belong to (1280x720).
const VIEW_HEIGHT_PX: f32 = 720.0;
/// Home's vertical field of view: Bevy's default perspective, which `camera.rs` keeps.
const VERTICAL_FOV: f32 = FRAC_PI_4;
/// A plant projecting less is not drawn (`budget.json`).
const CULL_PX: f32 = 4.0;
/// A plant projecting more draws its detail mesh. The study's estimate was 84 px, which switches
/// the plants about 4 m wide at 41 m, in the middle of the 40 m close views. At 72 px the size
/// classes on either side of those views, 2.8 m and 4 m, switch at 34 m and 48 m.
const DETAIL_PX: f32 = 72.0;
/// Low's nearer cull: twice the study's, for half the distance.
const LOW_CULL_PX: f32 = 8.0;
/// The share of the switch distance its crossfade spans on either side. The two meshes put their
/// leaves in different places, so a plant resting in the dithered band looks full of holes: the
/// band is narrow.
const SWITCH_MARGIN: f32 = 0.03;
/// The share of a cull distance its crossfade spans on either side: wide, as a plant of a few
/// pixels shows no holes and should not pop.
const CULL_MARGIN: f32 = 0.1;
/// Size classes per doubling of size: steps of the square root of two.
const CLASSES_PER_DOUBLING: f32 = 2.0;

/// The focal length in pixels of a view `view_height_px` high with the vertical field of view
/// `vertical_fov` (radians).
pub(super) fn focal_px(view_height_px: f32, vertical_fov: f32) -> f32 {
    0.5 * view_height_px / (0.5 * vertical_fov).tan()
}

/// The distance at which something `size_m` across projects `pixels` through `focal_px`.
pub(super) fn distance_for_pixels(size_m: f32, pixels: f32, focal_px: f32) -> f32 {
    size_m * focal_px / pixels
}

/// The size a plant projects: the larger of its width and its height, as `budget.py` takes it.
pub(super) fn projected_size(radius_m: f32, height_m: f32) -> f32 {
    (2.0 * radius_m).max(height_m)
}

/// A plant size rounded up to the next step of the square root of two.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct SizeClass(i32);

impl SizeClass {
    pub(super) fn of(size_m: f32) -> Self {
        Self((CLASSES_PER_DOUBLING * size_m.log2()).ceil() as i32)
    }

    pub(super) fn size_m(self) -> f32 {
        (self.0 as f32 / CLASSES_PER_DOUBLING).exp2()
    }

    /// Where a plant of this class projects `pixels` in Home's view at 1280x720.
    fn distance_at(self, pixels: f32) -> f32 {
        distance_for_pixels(
            self.size_m(),
            pixels,
            focal_px(VIEW_HEIGHT_PX, VERTICAL_FOV),
        )
    }
}

/// The meshes `quality` draws for a plant of `class`, each with the range it shows in: Low the
/// distance mesh alone, culled nearer; High the detail mesh up close and the distance mesh beyond,
/// crossfading at the [`DETAIL_PX`] switch.
pub(super) fn tier_ranges(
    quality: GardenQuality,
    class: SizeClass,
) -> Vec<(Tier, VisibilityRange)> {
    match quality {
        GardenQuality::Off => Vec::new(),
        GardenQuality::Low => vec![(
            Tier::Distance,
            from_the_camera_to(cull_band(class.distance_at(LOW_CULL_PX))),
        )],
        GardenQuality::High => {
            let switch = band(class.distance_at(DETAIL_PX), SWITCH_MARGIN);
            let cull = cull_band(class.distance_at(CULL_PX));
            vec![
                (Tier::Detail, from_the_camera_to(switch.clone())),
                (Tier::Distance, between(switch, cull)),
            ]
        }
    }
}

/// The crossfade band around `distance`, `margin` of it either way.
fn band(distance: f32, margin: f32) -> Range<f32> {
    distance * (1.0 - margin)..distance * (1.0 + margin)
}

fn cull_band(distance: f32) -> Range<f32> {
    band(distance, CULL_MARGIN)
}

fn from_the_camera_to(end_margin: Range<f32>) -> VisibilityRange {
    between(0.0..0.0, end_margin)
}

fn between(start_margin: Range<f32>, end_margin: Range<f32>) -> VisibilityRange {
    VisibilityRange {
        start_margin,
        end_margin,
        use_aabb: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The study's detail switch (`budget.json`), which Home's own switch leaves.
    const STUDY_DETAIL_PX: f32 = 84.0;
    /// How far from their focus the close views look (`camera.rs`, the nearest zoom).
    const CLOSE_VIEW_M: f32 = 40.0;
    /// The width of the study's frame (`budget.py`): a 36 mm sensor 1280 px wide.
    const STUDY_SENSOR_MM: f32 = 36.0;
    const STUDY_WIDTH_PX: f32 = 1280.0;
    /// The lens of the study's `city` camera (`stage.py`).
    const CITY_LENS_MM: f32 = 39.0;

    fn close(actual: f32, expected: f32) -> bool {
        (actual - expected).abs() <= expected.abs() * 1e-4
    }

    /// `budget.py`: `pixels = max(2w, h) * lens * 1280 / (36 * d)`.
    fn study_pixels(size_m: f32, lens_mm: f32, distance_m: f32) -> f32 {
        size_m * lens_mm * STUDY_WIDTH_PX / (STUDY_SENSOR_MM * distance_m)
    }

    fn study_focal_px(lens_mm: f32) -> f32 {
        lens_mm * STUDY_WIDTH_PX / STUDY_SENSOR_MM
    }

    fn home_focal() -> f32 {
        focal_px(VIEW_HEIGHT_PX, VERTICAL_FOV)
    }

    #[test]
    fn homes_45_degree_view_at_720_px_is_the_studys_24_mm_lens() {
        assert!(close(home_focal(), 869.117), "{}", home_focal());
        let lens_mm = home_focal() * STUDY_SENSOR_MM / STUDY_WIDTH_PX;
        assert!(close(lens_mm, 24.444), "{lens_mm}");
    }

    #[test]
    fn a_metre_tall_plant_culls_at_217_m_and_switches_at_12_m_in_home() {
        assert!(close(
            distance_for_pixels(1.0, CULL_PX, home_focal()),
            217.279
        ));
        assert!(close(
            distance_for_pixels(1.0, DETAIL_PX, home_focal()),
            12.071
        ));
    }

    #[test]
    fn the_mapping_inverts_the_studys_budget_for_its_city_camera() {
        let focal = study_focal_px(CITY_LENS_MM);
        for size in [0.9, 2.69, 13.2, 30.57] {
            for pixels in [CULL_PX, STUDY_DETAIL_PX] {
                let distance = distance_for_pixels(size, pixels, focal);
                assert!(
                    close(study_pixels(size, CITY_LENS_MM, distance), pixels),
                    "{size} m at {distance} m"
                );
            }
        }
        // A metre at the study's 84 px switch through the 39 mm lens.
        assert!(close(
            distance_for_pixels(1.0, STUDY_DETAIL_PX, focal),
            16.508
        ));
    }

    #[test]
    fn the_projected_size_is_the_larger_of_width_and_height() {
        assert_eq!(projected_size(2.308, 15.694), 15.694);
        assert_eq!(projected_size(0.8, 1.2), 1.6);
    }

    #[test]
    fn a_size_class_rounds_up_by_less_than_a_square_root_of_two() {
        for size in [0.38, 0.9, 1.0, 1.37, 2.69, 6.84, 13.2, 30.57] {
            let class = SizeClass::of(size).size_m();
            assert!(
                class >= size * (1.0 - 1e-6),
                "{size} rounds down to {class}"
            );
            assert!(
                class < size * std::f32::consts::SQRT_2,
                "{size} rounds to {class}"
            );
        }
        assert_eq!(SizeClass::of(1.0).size_m(), 1.0);
        assert_eq!(SizeClass::of(1.5), SizeClass::of(2.0));
    }

    #[test]
    fn high_draws_the_detail_mesh_to_72_px_and_the_distance_mesh_to_4_px() {
        let class = SizeClass::of(4.0);
        let ranges = tier_ranges(GardenQuality::High, class);
        let [(Tier::Detail, detail), (Tier::Distance, distance)] = ranges.as_slice() else {
            panic!("High draws detail then distance: {:?}", ranges.len());
        };
        let switch = distance_for_pixels(4.0, 72.0, home_focal());
        let cull = distance_for_pixels(4.0, CULL_PX, home_focal());
        assert_eq!(detail.start_margin, 0.0..0.0);
        assert!(close(detail.end_margin.start, switch * 0.97));
        assert!(close(detail.end_margin.end, switch * 1.03));
        assert_eq!(
            distance.start_margin, detail.end_margin,
            "the crossfade needs the same band on both sides"
        );
        assert!(close(distance.end_margin.start, cull * 0.9));
        assert!(close(distance.end_margin.end, cull * 1.1));
        assert!(
            !detail.use_aabb && !distance.use_aabb,
            "both tiers fade at the same root"
        );
    }

    #[test]
    fn no_size_class_crossfades_its_meshes_within_a_tenth_of_40_m() {
        for size in [0.38, 0.9, 1.4, 2.0, 2.8, 4.0, 5.6, 8.0, 11.3, 16.0, 30.6] {
            let ranges = tier_ranges(GardenQuality::High, SizeClass::of(size));
            let band = &ranges[0].1.end_margin;
            assert!(
                band.end < 0.9 * CLOSE_VIEW_M || band.start > 1.1 * CLOSE_VIEW_M,
                "{size} m plants show both meshes, dithered, over {band:?} m"
            );
        }
    }

    #[test]
    fn low_draws_the_distance_mesh_alone_and_culls_at_8_px() {
        let ranges = tier_ranges(GardenQuality::Low, SizeClass::of(4.0));
        let [(Tier::Distance, distance)] = ranges.as_slice() else {
            panic!("Low draws the distance mesh alone");
        };
        let cull = distance_for_pixels(4.0, LOW_CULL_PX, home_focal());
        assert_eq!(distance.start_margin, 0.0..0.0);
        assert!(close(distance.end_margin.start, cull * 0.9));
        assert!(close(distance.end_margin.end, cull * 1.1));
        assert!(tier_ranges(GardenQuality::Off, SizeClass::of(4.0)).is_empty());
    }

    #[test]
    fn the_studys_sizes_need_few_distinct_ranges() {
        // The study's plants project from 0.9 m (a dandelion) to 30.6 m (the tallest cypress).
        let mut distinct: Vec<VisibilityRange> = Vec::new();
        for step in 0..=300 {
            let size = 0.9 + 0.1 * step as f32;
            for quality in [GardenQuality::Low, GardenQuality::High] {
                for (_, range) in tier_ranges(quality, SizeClass::of(size)) {
                    if !distinct.contains(&range) {
                        distinct.push(range);
                    }
                }
            }
        }
        // Bevy's uniform-buffer fallback holds 64 ranges; a desktop GPU holds more.
        assert!(distinct.len() <= 64, "{}", distinct.len());
    }
}
