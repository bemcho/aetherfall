//! Which garden mesh draws at which camera distance: Bevy's `VisibilityRange` from the plant's
//! projected size.
//!
//! The planting study's estimate (`budget.json`) culls a plant under 4 px and draws its detail
//! mesh over 84 px at 1280x720. A plant `size` metres across projects `size * focal / distance`
//! pixels, where `focal` is the view's focal length in pixels: half the view height over the
//! tangent of half the vertical field of view. Home's 45 degrees at 720 px give 869 px, the
//! study's 24.4 mm lens on its 36 mm wide, 1280 px frame.
//!
//! Each switch fades over a band of a tenth of its distance either way, Bevy's dithered
//! crossfade, so a camera resting on a threshold sees a steady blend instead of a mesh popping
//! in and out: the band is the hysteresis. A plant's size is rounded up to a step of the square
//! root of two, so the ranges are few (Bevy uploads each distinct range once) and a plant is
//! never culled before its own 4 px.

#[cfg(test)]
mod tests {
    use super::*;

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
    fn a_metre_tall_plant_culls_at_217_m_and_switches_at_10_m_in_home() {
        assert!(close(
            distance_for_pixels(1.0, CULL_PX, home_focal()),
            217.279
        ));
        assert!(close(
            distance_for_pixels(1.0, DETAIL_PX, home_focal()),
            10.347
        ));
    }

    #[test]
    fn the_mapping_inverts_the_studys_budget_for_its_city_camera() {
        let focal = study_focal_px(CITY_LENS_MM);
        for size in [0.9, 2.69, 13.2, 30.57] {
            for pixels in [CULL_PX, DETAIL_PX] {
                let distance = distance_for_pixels(size, pixels, focal);
                assert!(
                    close(study_pixels(size, CITY_LENS_MM, distance), pixels),
                    "{size} m at {distance} m"
                );
            }
        }
        // A metre at the study's 84 px switch through the 39 mm lens.
        assert!(close(distance_for_pixels(1.0, DETAIL_PX, focal), 16.508));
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
    fn high_draws_the_detail_mesh_to_84_px_and_the_distance_mesh_to_4_px() {
        let class = SizeClass::of(4.0);
        let ranges = tier_ranges(GardenQuality::High, class);
        let [(Tier::Detail, detail), (Tier::Distance, distance)] = ranges.as_slice() else {
            panic!("High draws detail then distance: {:?}", ranges.len());
        };
        let switch = distance_for_pixels(4.0, DETAIL_PX, home_focal());
        let cull = distance_for_pixels(4.0, CULL_PX, home_focal());
        assert_eq!(detail.start_margin, 0.0..0.0);
        assert!(close(detail.end_margin.start, switch * 0.9));
        assert!(close(detail.end_margin.end, switch * 1.1));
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
    fn low_draws_the_distance_mesh_alone_and_culls_at_8_px() {
        let ranges = tier_ranges(GardenQuality::Low, SizeClass::of(4.0));
        let [(Tier::Distance, distance)] = ranges.as_slice() else {
            panic!("Low draws the distance mesh alone");
        };
        let cull = distance_for_pixels(4.0, LOW_CULL_PX, home_focal());
        assert_eq!(distance.start_margin, 0.0..0.0);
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
