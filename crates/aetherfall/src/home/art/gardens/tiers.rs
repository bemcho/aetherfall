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
//! fades over a tenth of its distance either way. A switch between two meshes fades over less
//! ([`SWITCH_MARGIN`]), save where a quick change would show ([`SLOW_CHANGE_M`]). A plant's size is
//! rounded up to a step of the square root of two, so the ranges are few (Bevy uploads each distinct
//! range once) and a plant is never culled before its own cull size.
//!
//! Low and High count these pixels in a picture of 720 lines, whatever the screen. Ultra counts them
//! in the picture really drawn ([`ViewLines`]), draws the close mesh over [`CLOSE_PX`], and places
//! no quick switch near a distance the close views look from ([`CLOSE_VIEWS_M`]). A slow one is wider
//! than the way between two of those views: at 40 m a small cypress is about to end its change.

use std::{f32::consts::FRAC_PI_4, ops::Range};

use bevy::{camera::visibility::VisibilityRange, prelude::Resource};

use super::{GardenChoice, layout::Tier};

/// Home's vertical field of view: Bevy's default perspective, which `camera.rs` keeps.
const VERTICAL_FOV: f32 = FRAC_PI_4;
/// The picture the study's thresholds belong to (1280x720), which Low and High keep.
const STUDY_LINES: ViewLines = ViewLines::L720;
/// A plant projecting less is not drawn (`budget.json`).
const CULL_PX: f32 = 4.0;
/// A plant projecting more draws its detail mesh. The study's estimate was 84 px, which switches
/// the plants about 4 m wide at 41 m, in the middle of the 40 m close views. At 72 px the size
/// classes on either side of those views, 2.8 m and 4 m, switch at 34 m and 48 m.
const DETAIL_PX: f32 = 72.0;
/// Low's nearer cull: twice the study's, for half the distance.
const LOW_CULL_PX: f32 = 8.0;
/// Ultra draws the close mesh of a plant projecting more. Below it the detail mesh, of a tree
/// about 20,000 triangles, still has one or two on every pixel, where its close mesh has a dozen and
/// more.
const CLOSE_PX: f32 = 175.0;
/// The same for a plant whose detail mesh looks different from its close mesh
/// ([`Finest::CloseForLonger`]): it switches only when it is smaller on the screen.
const CLOSE_FOR_LONGER_PX: f32 = 80.0;
/// The same for a close mesh made for near views ([`Finest::CloseOnlyNear`]), and the least distance
/// of the middle of its change, however small its plant or the picture is. In a picture of 2160 lines a
/// plant of 16 m gives way there, one of 23 m at 49 m and one of 32 m at 70 m. The owner chose these
/// distances from pictures.
const CLOSE_ONLY_NEAR_PX: f32 = 1200.0;
const CLOSE_ONLY_NEAR_AT_LEAST_M: f32 = 34.8;
/// The metres over which a close mesh made for near views gives way. Its leaves look so different
/// from the detail mesh's that a quick change shows. The plant's shadow has to change along with the
/// picture (`wind::blending_in_shadow_maps`), or both meshes throw their whole shadow all the way.
const SLOW_CHANGE_M: f32 = 10.0;
/// Ultra does not draw a plant projecting less in the picture really drawn, though never one that
/// High still draws. The owner chooses this size from pictures.
const ULTRA_CULL_PX: f32 = 8.0;
/// Home's nearest zoom and the views the owner judges plants from, in metres, nearest first.
const CLOSE_VIEWS_M: [f32; 4] = [5.0, 15.0, 25.0, 40.0];
/// The share of a close view's distance that Ultra's switch bands keep clear on either side.
const CLEAR_OF_A_VIEW: f32 = 0.1;
/// The share of the switch distance its crossfade spans on either side. The two meshes put their
/// leaves in different places, so a plant resting in the dithered band looks full of holes: the
/// band is narrow.
const SWITCH_MARGIN: f32 = 0.03;
/// How many switch margins the detail switch stays beyond the end of the close switch's band, so that
/// their two bands cannot overlap.
const MARGINS_BEYOND_A_BAND: f32 = 2.0;
/// The share of a cull distance its crossfade spans on either side: wide, as a plant of a few
/// pixels shows no holes and should not pop.
const CULL_MARGIN: f32 = 0.1;
/// Farther than any camera gets: a far shape is never culled by its distance.
const FAR_SHAPES_END_M: Range<f32> = 1.0e6..2.0e6;
/// The radii of the far shapes are rounded up to whole steps, so that their plants have few
/// different ranges.
const RADIUS_STEP_M: f32 = 4.0;
/// Size classes per doubling of size: steps of the square root of two.
const CLASSES_PER_DOUBLING: f32 = 2.0;

/// The lines of the picture Home really draws, rounded up to a common screen's, so that a window
/// dragged by a few pixels rewrites no plant's range.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum ViewLines {
    #[default]
    L720,
    L1080,
    L1440,
    L2160,
}

impl ViewLines {
    const ALL: [Self; 4] = [Self::L720, Self::L1080, Self::L1440, Self::L2160];

    /// The step for a picture `height_px` high: the next one up, and 2160 for anything higher.
    pub(super) fn of(height_px: u32) -> Self {
        Self::ALL
            .into_iter()
            .find(|step| height_px <= step.count())
            .unwrap_or(Self::L2160)
    }

    pub(super) fn count(self) -> u32 {
        match self {
            Self::L720 => 720,
            Self::L1080 => 1080,
            Self::L1440 => 1440,
            Self::L2160 => 2160,
        }
    }
}

/// The finest mesh a plant has at Ultra.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Finest {
    Close,
    /// A close mesh that shows farther out, down to [`CLOSE_FOR_LONGER_PX`].
    CloseForLonger,
    /// A close mesh that gives way sooner, at [`CLOSE_ONLY_NEAR_PX`], and slowly.
    CloseOnlyNear,
    Detail,
}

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

    /// Where a plant of this class projects `pixels` in Home's view, `lines` high.
    fn distance_at(self, lines: ViewLines, pixels: f32) -> f32 {
        distance_for_pixels(
            self.size_m(),
            pixels,
            focal_px(lines.count() as f32, VERTICAL_FOV),
        )
    }
}

/// The meshes `choice` draws for a plant of `class`, each with the range it shows in, nearest
/// first: Low the distance mesh alone, culled nearer; High the detail mesh up close and the distance
/// mesh beyond, crossfading at the [`DETAIL_PX`] switch; Ultra as [`ultra_ranges`] says. `lines`
/// and `finest` are Ultra's alone.
pub(super) fn tier_ranges(
    choice: GardenChoice,
    lines: ViewLines,
    finest: Finest,
    class: SizeClass,
) -> Vec<(Tier, VisibilityRange)> {
    match choice {
        GardenChoice::Off => Vec::new(),
        GardenChoice::Low => vec![(
            Tier::Distance,
            from_the_camera_to(cull_band(class.distance_at(STUDY_LINES, LOW_CULL_PX))),
        )],
        GardenChoice::High => two_levels(
            class.distance_at(STUDY_LINES, DETAIL_PX),
            class.distance_at(STUDY_LINES, CULL_PX),
        ),
        GardenChoice::Ultra => ultra_ranges(lines, finest, class),
    }
}

/// The detail mesh from the camera to the `switch` distance and the distance mesh from there to the
/// `cull` distance.
fn two_levels(switch: f32, cull: f32) -> Vec<(Tier, VisibilityRange)> {
    let switch = band(switch, SWITCH_MARGIN);
    vec![
        (Tier::Detail, from_the_camera_to(switch.clone())),
        (Tier::Distance, between(switch, cull_band(cull))),
    ]
}

/// Ultra's levels in a picture `lines` high: the close mesh of a plant that has one, then the detail
/// and the distance mesh. A quick switch is moved outward off the close views, so that a view keeps
/// the richer mesh, and the close mesh shows at the nearest zoom however small its plant is.
fn ultra_ranges(
    lines: ViewLines,
    finest: Finest,
    class: SizeClass,
) -> Vec<(Tier, VisibilityRange)> {
    let at = |pixels| class.distance_at(lines, pixels);
    let cull = at(ULTRA_CULL_PX).max(class.distance_at(STUDY_LINES, CULL_PX));
    let quickly = |close: f32| {
        let close = clear_of_the_close_views(close.max(CLOSE_VIEWS_M[0]));
        band(close, SWITCH_MARGIN)
    };
    let close_gives_way = match finest {
        Finest::Detail => return two_levels(clear_of_the_close_views(at(DETAIL_PX)), cull),
        Finest::Close => quickly(at(CLOSE_PX)),
        Finest::CloseForLonger => quickly(at(CLOSE_FOR_LONGER_PX)),
        Finest::CloseOnlyNear => {
            let middle = at(CLOSE_ONLY_NEAR_PX).max(CLOSE_ONLY_NEAR_AT_LEAST_M);
            middle - SLOW_CHANGE_M / 2.0..middle + SLOW_CHANGE_M / 2.0
        }
    };
    three_levels(close_gives_way, at(DETAIL_PX), cull)
}

/// The close mesh until it gives way over the band `nearer`, then the detail mesh to the `detail`
/// distance, then the distance mesh to the `cull` distance.
fn three_levels(nearer: Range<f32>, detail: f32, cull: f32) -> Vec<(Tier, VisibilityRange)> {
    let middle = (nearer.start + nearer.end) / 2.0;
    let beyond_close = nearer.end + MARGINS_BEYOND_A_BAND * SWITCH_MARGIN * middle;
    let detail = clear_of_the_close_views(detail.max(beyond_close));
    let farther = band(detail, SWITCH_MARGIN);
    vec![
        (Tier::Close, from_the_camera_to(nearer.clone())),
        (Tier::Detail, between(nearer, farther.clone())),
        (Tier::Distance, between(farther, cull_band(cull))),
    ]
}

/// Where a far shape shows that takes over `from_m` metres from its middle: whole from the end of
/// the switch band on, and never culled.
pub(super) fn far_shape_range(from_m: f32) -> VisibilityRange {
    between(band(from_m, SWITCH_MARGIN), FAR_SHAPES_END_M)
}

/// Where a plant goes whose far shape takes over `from_m` metres from its middle, with the plant
/// up to `radius_m` from there: the plant begins to fade only when the shape is whole, wherever
/// the camera stands.
pub(super) fn gone_to_its_far_shape(from_m: f32, radius_m: f32) -> Range<f32> {
    let radius_m = (radius_m / RADIUS_STEP_M).ceil() * RADIUS_STEP_M;
    let begins = band(from_m, SWITCH_MARGIN).end + radius_m;
    begins..begins * (1.0 + CULL_MARGIN)
}

/// `ranges`, nearest first, ended by `gone`. The mesh that shows there fades out over `gone`; a
/// farther one never shows, but stays in the list, as another picture can need it. A plant that
/// would be culled before stays until `gone` too: its shape is not there earlier.
pub(super) fn ended_by(
    gone: &Range<f32>,
    mut ranges: Vec<(Tier, VisibilityRange)>,
) -> Vec<(Tier, VisibilityRange)> {
    let last = ranges.len().saturating_sub(1);
    let mut ended = false;
    for (index, (_, range)) in ranges.iter_mut().enumerate() {
        if ended {
            *range = between(gone.end..gone.end, gone.end..gone.end);
        } else if range.end_margin.end > gone.start || index == last {
            range.end_margin = gone.clone();
            ended = true;
        }
    }
    ranges
}

/// `distance`, or, if a switch band around it would reach within [`CLEAR_OF_A_VIEW`] of a close
/// view, the first distance beyond that view where it does not.
fn clear_of_the_close_views(distance: f32) -> f32 {
    CLOSE_VIEWS_M.into_iter().fold(distance, |distance, view| {
        let nearest = view * (1.0 - CLEAR_OF_A_VIEW) / (1.0 + SWITCH_MARGIN);
        let farthest = view * (1.0 + CLEAR_OF_A_VIEW) / (1.0 - SWITCH_MARGIN);
        if distance > nearest && distance < farthest {
            farthest
        } else {
            distance
        }
    })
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
    /// The nearest zoom at which High's switch was judged.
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
        focal_px(720.0, VERTICAL_FOV)
    }

    /// Plant sizes from below the smallest seedling (0.16 m) to the tallest cypress.
    fn sizes() -> impl Iterator<Item = f32> {
        (0..=312).map(|step| 0.1 + 0.1 * step as f32)
    }

    /// A close mesh for near views is a tree's: a seedling would be culled before its mesh changes.
    const SMALLEST_TREE_M: f32 = 1.0;

    const EVERY_FINEST: [Finest; 4] = [
        Finest::Close,
        Finest::CloseForLonger,
        Finest::CloseOnlyNear,
        Finest::Detail,
    ];

    /// How Ultra ranges one plant, and which plant that is, for a failed assertion.
    struct UltraRanging {
        of: String,
        finest: Finest,
        class: SizeClass,
        ranges: Vec<(Tier, VisibilityRange)>,
    }

    /// Every way Ultra ranges a plant of every size it can have.
    fn every_ultra_ranging() -> impl Iterator<Item = UltraRanging> {
        ViewLines::ALL.into_iter().flat_map(|lines| {
            EVERY_FINEST.into_iter().flat_map(move |finest| {
                let smallest = if finest == Finest::CloseOnlyNear {
                    SMALLEST_TREE_M
                } else {
                    0.0
                };
                sizes()
                    .filter(move |size| *size >= smallest)
                    .map(move |size| {
                        let class = SizeClass::of(size);
                        UltraRanging {
                            of: format!("{size} m, {lines:?}, {finest:?}"),
                            finest,
                            class,
                            ranges: tier_ranges(GardenChoice::Ultra, lines, finest, class),
                        }
                    })
            })
        })
    }

    /// The far shapes' distances and radii: the release's three switches and a cell's sizes.
    fn far_shapes() -> impl Iterator<Item = (f32, f32)> {
        [60.0, 150.0, 300.0]
            .into_iter()
            .flat_map(|from_m| [0.5, 11.9, 24.0, 40.1].map(|radius_m| (from_m, radius_m)))
    }

    #[test]
    fn a_plant_goes_only_where_its_far_shape_is_whole_wherever_the_camera_stands() {
        for (from_m, radius_m) in far_shapes() {
            let shape = far_shape_range(from_m);
            let gone = gone_to_its_far_shape(from_m, radius_m);
            // The camera stands nearer to the shape's middle than to the plant by the radius at most.
            assert!(
                gone.start - radius_m >= shape.start_margin.end,
                "from {from_m} m, radius {radius_m} m: {gone:?}"
            );
        }
    }

    #[test]
    fn a_plant_with_a_far_shape_is_drawn_without_a_gap_until_it_goes() {
        for UltraRanging { of, ranges, .. } in every_ultra_ranging() {
            for (from_m, radius_m) in far_shapes() {
                let gone = gone_to_its_far_shape(from_m, radius_m);
                let ended = ended_by(&gone, ranges.clone());
                assert_eq!(ended.len(), ranges.len(), "{of}: a mesh is left out");
                let drawn: Vec<_> = ended
                    .iter()
                    .filter(|(_, range)| range.start_margin.start < range.end_margin.end)
                    .collect();
                assert_eq!(drawn[0].1.start_margin, 0.0..0.0, "{of}");
                for pair in drawn.windows(2) {
                    assert_eq!(pair[0].1.end_margin, pair[1].1.start_margin, "{of}");
                }
                for (tier, range) in &drawn {
                    assert!(
                        range.start_margin.end <= range.end_margin.start,
                        "{of}: the {tier:?} mesh goes before it is whole"
                    );
                }
                let end = &drawn.last().expect("a drawn plant").1.end_margin;
                assert_eq!(end, &gone, "{of}, from {from_m} m");
            }
        }
    }

    #[test]
    fn a_far_shape_is_never_culled() {
        assert!(far_shape_range(60.0).end_margin.start > 1e5);
    }

    fn high_or_low(choice: GardenChoice, class: SizeClass) -> Vec<(Tier, VisibilityRange)> {
        tier_ranges(choice, ViewLines::L720, Finest::Detail, class)
    }

    fn vanishes_at(ranges: &[(Tier, VisibilityRange)]) -> Range<f32> {
        ranges.last().expect("a drawn plant").1.end_margin.clone()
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
        let ranges = high_or_low(GardenChoice::High, SizeClass::of(4.0));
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
            let ranges = high_or_low(GardenChoice::High, SizeClass::of(size));
            let band = &ranges[0].1.end_margin;
            assert!(
                band.end < 0.9 * CLOSE_VIEW_M || band.start > 1.1 * CLOSE_VIEW_M,
                "{size} m plants show both meshes, dithered, over {band:?} m"
            );
        }
    }

    #[test]
    fn low_draws_the_distance_mesh_alone_and_culls_at_8_px() {
        let ranges = high_or_low(GardenChoice::Low, SizeClass::of(4.0));
        let [(Tier::Distance, distance)] = ranges.as_slice() else {
            panic!("Low draws the distance mesh alone");
        };
        let cull = distance_for_pixels(4.0, LOW_CULL_PX, home_focal());
        assert_eq!(distance.start_margin, 0.0..0.0);
        assert!(close(distance.end_margin.start, cull * 0.9));
        assert!(close(distance.end_margin.end, cull * 1.1));
        assert!(high_or_low(GardenChoice::Off, SizeClass::of(4.0)).is_empty());
    }

    #[test]
    fn high_and_low_keep_720_lines_on_any_screen() {
        let class = SizeClass::of(4.0);
        for choice in [GardenChoice::Low, GardenChoice::High] {
            for lines in ViewLines::ALL {
                for finest in EVERY_FINEST {
                    assert!(
                        tier_ranges(choice, lines, finest, class) == high_or_low(choice, class),
                        "{choice:?} {lines:?} {finest:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_picture_counts_as_the_next_common_screen_up() {
        let steps = [0, 700, 720, 721, 1080, 1440, 1441, 4320].map(|height| {
            let step = ViewLines::of(height);
            (height, step.count())
        });
        assert_eq!(
            steps,
            [
                (0, 720),
                (700, 720),
                (720, 720),
                (721, 1080),
                (1080, 1080),
                (1440, 1440),
                (1441, 2160),
                (4320, 2160)
            ]
        );
    }

    #[test]
    fn ultra_ranges_the_close_detail_and_distance_meshes() {
        let class = SizeClass::of(4.0);
        let tiers = |finest| {
            tier_ranges(GardenChoice::Ultra, ViewLines::L720, finest, class)
                .into_iter()
                .map(|(tier, _)| tier)
                .collect::<Vec<_>>()
        };
        assert_eq!(tiers(Finest::Close), Tier::ALL);
        assert_eq!(tiers(Finest::CloseForLonger), Tier::ALL);
        assert_eq!(tiers(Finest::CloseOnlyNear), Tier::ALL);
        assert_eq!(tiers(Finest::Detail), Tier::EVERY_PLANT);
    }

    #[test]
    fn ultras_ranges_meet_without_a_gap_from_the_camera_to_the_cull() {
        for UltraRanging { of, ranges, .. } in every_ultra_ranging() {
            assert_eq!(ranges[0].1.start_margin, 0.0..0.0, "{of}");
            for pair in ranges.windows(2) {
                assert_eq!(pair[0].1.end_margin, pair[1].1.start_margin, "{of}");
            }
            for (tier, range) in &ranges {
                assert!(
                    range.start_margin.end <= range.end_margin.start,
                    "{of}: the {tier:?} mesh fades out, over {:?} m, before it is in",
                    range.end_margin
                );
            }
        }
    }

    #[test]
    fn ultra_switches_no_mesh_quickly_within_a_tenth_of_a_close_view() {
        for UltraRanging {
            of, finest, ranges, ..
        } in every_ultra_ranging()
        {
            let slow_changes = usize::from(finest == Finest::CloseOnlyNear);
            for (_, range) in &ranges[slow_changes..ranges.len() - 1] {
                let band = &range.end_margin;
                for view in CLOSE_VIEWS_M {
                    assert!(
                        band.end <= 0.9 * view * 1.0001 || band.start >= 1.1 * view * 0.9999,
                        "{of}: a switch over {band:?} m shows at {view} m"
                    );
                }
            }
        }
    }

    #[test]
    fn the_close_mesh_of_the_smallest_plant_shows_whole_at_the_nearest_zoom() {
        for UltraRanging { of, ranges, .. } in every_ultra_ranging() {
            let (tier, range) = &ranges[0];
            if *tier == Tier::Close {
                assert!(
                    range.end_margin.start >= 1.1 * CLOSE_VIEWS_M[0] * 0.9999,
                    "{of}: the close mesh fades over {:?} m",
                    range.end_margin
                );
            }
        }
    }

    #[test]
    fn ultra_switches_by_the_pixels_of_the_picture_really_drawn() {
        // 32 m plants switch far beyond the close views.
        let class = SizeClass::of(32.0);
        for lines in ViewLines::ALL {
            let focal = focal_px(lines.count() as f32, VERTICAL_FOV);
            for (finest, close_px) in [(Finest::Close, 175.0), (Finest::CloseForLonger, 80.0)] {
                let ranges = tier_ranges(GardenChoice::Ultra, lines, finest, class);
                for (pixels, (_, range)) in [close_px, DETAIL_PX].into_iter().zip(&ranges) {
                    let switch = distance_for_pixels(32.0, pixels, focal);
                    assert!(
                        close(range.end_margin.start, switch * 0.97),
                        "{lines:?}, {finest:?}: {pixels} px at {switch} m, not {:?}",
                        range.end_margin
                    );
                }
            }
        }
    }

    /// The installed cypresses stand 6.8 to 30.6 m high.
    fn cypress_classes() -> impl Iterator<Item = SizeClass> {
        (68..=306).map(|tenths| SizeClass::of(tenths as f32 / 10.0))
    }

    #[test]
    fn a_close_mesh_for_near_views_gives_way_over_ten_metres_farther_out_on_a_tall_plant() {
        for (size, middle) in [(7.0, 34.8), (16.0, 34.8), (22.0, 49.2), (30.6, 69.5)] {
            let class = SizeClass::of(size);
            let ranges = tier_ranges(
                GardenChoice::Ultra,
                ViewLines::L2160,
                Finest::CloseOnlyNear,
                class,
            );
            let (tier, range) = &ranges[0];
            assert_eq!(*tier, Tier::Close);
            for (end, expected) in [
                (range.end_margin.start, middle - 5.0),
                (range.end_margin.end, middle + 5.0),
            ] {
                assert!(
                    (end - expected).abs() < 0.1,
                    "{size} m: {:?}",
                    range.end_margin
                );
            }
        }
    }

    /// The owner judges the close mesh from 25 m, and its recorded shadows end there.
    #[test]
    fn a_close_mesh_for_near_views_is_whole_a_tenth_beyond_twenty_five_metres() {
        for lines in ViewLines::ALL {
            for class in cypress_classes() {
                let ranges = tier_ranges(GardenChoice::Ultra, lines, Finest::CloseOnlyNear, class);
                let fades = &ranges[0].1.end_margin;
                assert!(
                    fades.start >= 27.5,
                    "{lines:?}, {} m: {fades:?}",
                    class.size_m()
                );
            }
        }
    }

    /// The change beyond the near one stays where the pixels of the picture put it.
    #[test]
    fn a_close_mesh_for_near_views_leaves_the_distance_mesh_and_the_cull_where_they_were() {
        for lines in ViewLines::ALL {
            let focal = focal_px(lines.count() as f32, VERTICAL_FOV);
            for class in cypress_classes() {
                let ranges = tier_ranges(GardenChoice::Ultra, lines, Finest::CloseOnlyNear, class);
                let others = tier_ranges(GardenChoice::Ultra, lines, Finest::Close, class);
                let switch = distance_for_pixels(class.size_m(), DETAIL_PX, focal);
                assert!(
                    close(ranges[1].1.end_margin.start, switch * 0.97),
                    "{lines:?}, {} m: {:?}",
                    class.size_m(),
                    ranges[1].1.end_margin
                );
                assert!(
                    ranges[2] == others[2],
                    "{lines:?}, {} m: culled over {:?}, not {:?}",
                    class.size_m(),
                    ranges[2].1.end_margin,
                    others[2].1.end_margin
                );
            }
        }
    }

    #[test]
    fn ultra_never_lets_a_plant_vanish_nearer_than_high() {
        for UltraRanging {
            of, class, ranges, ..
        } in every_ultra_ranging()
        {
            let cull = vanishes_at(&ranges);
            let high = vanishes_at(&high_or_low(GardenChoice::High, class));
            assert!(cull.start >= high.start * 0.9999, "{of}: {cull:?} m");
        }
    }

    #[test]
    fn ultras_vanishing_size_is_counted_in_the_real_lines() {
        let class = SizeClass::of(4.0);
        let ranges = tier_ranges(GardenChoice::Ultra, ViewLines::L2160, Finest::Detail, class);
        let cull = distance_for_pixels(4.0, ULTRA_CULL_PX, focal_px(2160.0, VERTICAL_FOV));
        let fades = vanishes_at(&ranges);
        assert!(close(fades.start, cull * 0.9), "{fades:?}");
    }

    #[test]
    fn the_studys_sizes_need_few_distinct_ranges() {
        // The study's plants project from 0.9 m (a dandelion) to 30.6 m (the tallest cypress).
        let mut distinct: Vec<VisibilityRange> = Vec::new();
        for step in 0..=300 {
            let size = 0.9 + 0.1 * step as f32;
            for choice in [GardenChoice::Low, GardenChoice::High] {
                for (_, range) in high_or_low(choice, SizeClass::of(size)) {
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
