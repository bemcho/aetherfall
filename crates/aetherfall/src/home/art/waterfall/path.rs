//! The path of the falling water: what the water of each fall does at each height, computed once for a
//! wind and read by the shaders as a table. After the waterfall study's `fall.py`. And the boxes that
//! hold all that the passes paint of it, so that a view that can show none of them costs nothing.
//!
//! Lengths are metres and places are from the city root: x east, y up, z south.

use bevy::{
    math::{DVec2, DVec3, DVec4},
    prelude::*,
    render::render_resource::ShaderType,
};

const GRAVITY: f64 = 9.81;
/// The table's rows: heights from the top down.
const TOP_Y_M: f64 = 0.5;
const FLOOR_Y_M: f64 = -345.0;
const ROW_M: f64 = 0.25;
const ROWS: usize = ((TOP_Y_M - FLOOR_Y_M) / ROW_M) as usize + 2;
/// The middle of the lip.
pub(super) const LIP: Vec3 = Vec3::new(222.0, -2.0, 281.0);
/// The water's surface at the lip, and where and how fast it leaves the lip southward.
const LIP_Y_M: f64 = -1.55;
const LIP_Z_M: f64 = 281.0;
const LIP_MPS: f64 = 6.5;
/// The bank's wind in `home_weather.wesl`, and how much stronger it blows at the open edge.
const EDGE_WIND: DVec3 = DVec3::new(1.17, 0.0, -0.43);
const FAIR_WIND_GAIN: f32 = 1.7;
/// What the full storm adds to the wind. Far less than to the clouds': falling water is heavy, and
/// the march's box holds the mist up to here.
const STORM_WIND: f32 = 0.6;
/// The length of the whole fall. The shapes below are given by shares of it.
const FALL_M: f64 = 207.0;
/// How fast fine spray sinks.
const SPRAY_MPS: f64 = 8.5;

/// One of the two falls beside the middle pier.
struct Fall {
    centre_x: f64,
    half_width: f64,
    /// Its share of the canal's water: 1 is the full stream.
    strength: f64,
    /// The speeds at which the air carries its large plumes, and its slow ones.
    plume_mps: f64,
    slow_mps: f64,
    /// How far it widens on its way down.
    spread: f64,
    /// How torn it is at the lip, and how fast it tears on.
    torn: f64,
    tears: f64,
    /// How much of it is torn away from the start.
    cut: f64,
}

/// The west fall takes most of the canal and stays closed long; the east one is a few streams.
const FALLS: [Fall; 2] = [
    Fall {
        centre_x: 208.5,
        half_width: 9.8,
        strength: 1.0,
        plume_mps: 36.0,
        slow_mps: 26.0,
        spread: 1.15,
        torn: 0.15,
        tears: 3.0,
        cut: 0.0,
    },
    Fall {
        centre_x: 235.5,
        half_width: 9.8,
        strength: 0.42,
        plume_mps: 31.0,
        slow_mps: 23.0,
        spread: 0.8,
        torn: 0.5,
        tears: 3.6,
        cut: 0.25,
    },
];

/// What the water of one fall does at one height: `struct PathRow` in `home_waterfall.wesl`.
#[derive(ShaderType, Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct PathRow {
    /// Seconds since the lip of the large plumes and of the slow ones; the body's centre, east and
    /// south.
    ages: Vec4,
    /// The body's half width and half depth, its extinction a metre, and how torn it is.
    body: Vec4,
    /// How much is torn away; the mist's centre, east and south, and its half width.
    torn: Vec4,
    /// The mist's half depth and extinction a metre, the sideways whip, and metres fallen.
    mist: Vec4,
}

/// Seconds of fall over `fallen` metres for water the air carries at `terminal_mps`.
fn age_at(fallen: f64, terminal_mps: f64) -> f64 {
    let squared = terminal_mps * terminal_mps;
    terminal_mps / GRAVITY * (GRAVITY * fallen / squared).exp().acosh()
}

/// 0 at `low`, 1 at `high`, a smooth cubic between.
fn smooth(low: f64, high: f64, x: f64) -> f64 {
    let t = ((x - low) / (high - low)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A height of a fall: metres under the lip, and their share of the whole fall.
#[derive(Clone, Copy)]
struct Depth {
    fallen: f64,
    share: f64,
}

impl Depth {
    fn at(y: f64) -> Self {
        let fallen = (LIP_Y_M - y).max(0.0);
        Self {
            fallen,
            share: fallen / FALL_M,
        }
    }
}

/// The shapes are fitted to the study's pictures: each number is where along the fall a change
/// begins and ends, and by how many metres.
impl Fall {
    fn row(&self, y: f64, wind: DVec3) -> PathRow {
        let depth = Depth::at(y);
        let age = age_at(depth.fallen, self.plume_mps);
        PathRow {
            ages: self.ages(depth, age, wind).as_vec4(),
            body: self.body(depth).as_vec4(),
            torn: self.torn_away(depth, age, wind).as_vec4(),
            mist: self.mist(depth).as_vec4(),
        }
    }

    fn ages(&self, depth: Depth, age: f64, wind: DVec3) -> DVec4 {
        let centre = self.body_centre(age, wind);
        DVec4::new(age, age_at(depth.fallen, self.slow_mps), centre.x, centre.y)
    }

    /// The seconds the water still flies on at the lip's speed: the air takes that speed and gives
    /// the wind's.
    fn slip(&self, age: f64) -> f64 {
        let relax = self.plume_mps / GRAVITY;
        relax * (1.0 - (-age / relax).exp())
    }

    /// Where the lip's speed alone has carried the water southward.
    fn thrown_south(&self, age: f64) -> f64 {
        LIP_Z_M + LIP_MPS * self.slip(age)
    }

    /// East and south.
    fn body_centre(&self, age: f64, wind: DVec3) -> DVec2 {
        let blown = age - self.slip(age);
        DVec2::new(
            self.centre_x + wind.x * blown,
            self.thrown_south(age) + wind.z * blown,
        )
    }

    fn body(&self, Depth { fallen, share }: Depth) -> DVec4 {
        let drawn_in = 0.10 * smooth(0.0, 0.12, share);
        let widened = 0.42 * smooth(0.1, 1.2, share) * self.spread;
        let half_depth = 0.35
            + 2.6 * smooth(0.0, 0.10, share)
            + 3.6 * smooth(0.05, 0.6, share)
            + 3.0 * smooth(0.5, 1.3, share);
        // The clear sheet of the first metres is the city's own; the body begins under it.
        let begins = smooth(0.5, 2.6, fallen);
        DVec4::new(
            self.half_width * (1.0 - drawn_in + widened),
            half_depth,
            self.optical_depth(share) / (2.0 * half_depth) * begins,
            (self.torn + self.tears * share.powf(0.8)).clamp(0.0, 2.0),
        )
    }

    /// How much water a look straight through the body meets.
    fn optical_depth(&self, share: f64) -> f64 {
        let young = 6.5 * (1.0 - smooth(0.02, 0.50, share));
        let halfway = 2.6 * (1.0 - smooth(0.30, 0.85, share));
        let old = 1.7 * (1.0 - smooth(0.45, 1.25, share)).powi(2);
        (young + halfway + old) * (0.2 + 0.8 * self.strength)
    }

    fn torn_away(&self, Depth { fallen, share }: Depth, age: f64, wind: DVec3) -> DVec4 {
        let sinking_s = fallen / SPRAY_MPS;
        // The wind owns the mist only once it has left the water it comes from.
        let east = wind.x * sinking_s * 0.74 * smooth(0.0, 1.0, share);
        let south = wind.z * sinking_s * 0.6 * smooth(0.0, 0.9, share) + 2.0;
        DVec4::new(
            0.42 + 0.66 * smooth(0.02, 0.7, share) + self.cut,
            self.centre_x + east,
            self.thrown_south(age) + south,
            self.half_width * (1.05 + 1.75 * smooth(0.05, 1.3, share)),
        )
    }

    fn mist(&self, Depth { fallen, share }: Depth) -> DVec4 {
        let half_depth = 3.0 + 6.0 * smooth(0.0, 0.5, share) + 9.0 * smooth(0.4, 1.4, share);
        let grows = 0.20 * smooth(0.0, 0.14, share) + 0.72 * smooth(0.15, 0.8, share);
        let dissolves = (1.0 - smooth(0.55, 1.65, share)).powf(1.3);
        let optical_depth = grows * dissolves * (0.45 + 0.55 * self.strength);
        let whip = 5.0 * smooth(0.05, 1.2, share);
        DVec4::new(half_depth, optical_depth / (2.0 * half_depth), whip, fallen)
    }
}

/// Every row of both falls, one fall after the other, in a wind of `gain` times the bank's.
pub(super) fn path_table(gain: f32) -> Vec<PathRow> {
    let wind = EDGE_WIND * f64::from(gain);
    FALLS
        .iter()
        .flat_map(|fall| (0..ROWS).map(move |row| fall.row(TOP_Y_M - ROW_M * row as f64, wind)))
        .collect()
}

/// How much stronger than at the bank the wind blows at the lip, in fair weather (0) up to the full
/// storm (1).
pub(super) fn wind_gain(storm: f32) -> f32 {
    FAIR_WIND_GAIN * (1.0 + STORM_WIND * storm)
}

// ---- Where the fall can be seen ----------------------------------------------------------------

/// A box from the city root that the paint of a pass stays in.
#[derive(Clone, Copy, Debug)]
struct PaintBox {
    low: Vec3,
    high: Vec3,
}

/// What the march, the upsampling and the water's depth stay in (`BOX_LOW` and `BOX_HIGH` in
/// `home_waterfall.wesl`). The loose drops fly inside it too.
const MARCH_BOX: PaintBox = PaintBox {
    low: Vec3::new(186.0, -330.0, 274.0),
    high: Vec3::new(353.0, 1.5, 350.0),
};
/// Where `soak` in `home_waterfall_upsample.wesl` lays the fall's shadow on stone. It reaches past
/// the march's box; the wet stone (`WET_LOW` to `WET_HIGH`) lies inside it.
const SHADE_BOX: PaintBox = PaintBox {
    low: Vec3::new(120.0, -200.0, 220.0),
    high: Vec3::new(330.0, 2.5, 350.0),
};
/// How far each box grows on each side before it is looked for. Paint ends on the boxes' faces; a
/// few metres keep a drop's streak or a rounding there from popping while the camera turns.
const MARGIN_M: f32 = 4.0;
/// How far each side of the view is widened: TAA moves the picture by part of a pixel.
const SIDE_SLACK_PX: f32 = 4.0;
/// How far the rectangle of the paint reaches past the boxes' corners: the upsampling spreads a
/// marched texel over the pixels round its block, and TAA's jitter moves it by part of one more.
const RECTANGLE_SLACK_PX: f32 = 8.0;

/// Whether a view can show any part of what the fall paints.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Sight {
    OutOfView,
    /// Nothing of the paint lies outside these pixels, counted from the picture's top left.
    InView(URect),
}

/// What a view sees of the fall. `clip_from_root` takes a place from the city root into the clip
/// space of a perspective view with reversed, endless depth; `picture` is its size in pixels.
pub(super) fn sight_of(clip_from_root: Mat4, picture: UVec2) -> Sight {
    let widened = Vec2::ONE + 2.0 * SIDE_SLACK_PX / picture.as_vec2();
    [MARCH_BOX, SHADE_BOX]
        .into_iter()
        .map(|paint| paint.grown(MARGIN_M))
        .filter(|paint| !paint.is_outside_one_side(clip_from_root, widened))
        .map(|paint| paint.rectangle(clip_from_root, picture))
        .filter(|pixels| !pixels.is_empty())
        .reduce(|held, pixels| held.union(pixels))
        .map_or(Sight::OutOfView, Sight::InView)
}

impl PaintBox {
    fn grown(self, by: f32) -> Self {
        Self {
            low: self.low - by,
            high: self.high + by,
        }
    }

    fn corners(self) -> [Vec3; 8] {
        std::array::from_fn(|corner| {
            let is_high = BVec3::new(corner & 1 != 0, corner & 2 != 0, corner & 4 != 0);
            Vec3::select(is_high, self.high, self.low)
        })
    }

    /// The pixels that hold the box, or the whole picture when a corner lies behind the eye, as
    /// one does whenever the eye is in the box.
    fn rectangle(self, clip_from_root: Mat4, picture: UVec2) -> URect {
        let corners = self
            .corners()
            .map(|corner| clip_from_root * corner.extend(1.0));
        if corners.iter().any(|clip| clip.w <= 0.0) {
            return URect::from_corners(UVec2::ZERO, picture);
        }
        let places = corners
            .map(|clip| (clip.xy() / clip.w * Vec2::new(0.5, -0.5) + 0.5) * picture.as_vec2());
        let low = places.into_iter().fold(Vec2::MAX, Vec2::min) - RECTANGLE_SLACK_PX;
        let high = places.into_iter().fold(Vec2::MIN, Vec2::max) + RECTANGLE_SLACK_PX;
        // The casts stop at zero.
        URect {
            min: low.floor().as_uvec2().min(picture),
            max: high.ceil().as_uvec2().min(picture),
        }
    }

    /// Whether all corners lie beyond one and the same side of the view. It may say no for a box
    /// that is out of view, and never yes for one that is in it.
    fn is_outside_one_side(self, clip_from_root: Mat4, widened: Vec2) -> bool {
        let shared = self
            .corners()
            .into_iter()
            .map(|corner| sides_beyond(clip_from_root * corner.extend(1.0), widened))
            .fold(u8::MAX, |shared, sides| shared & sides);
        shared != 0
    }
}

/// One bit for each side of the view that a place in clip space lies beyond: left, right, bottom,
/// top and behind the near plane, which reversed depth puts where `z` is `w`. Never divided by `w`,
/// which is negative behind the eye.
fn sides_beyond(clip: Vec4, widened: Vec2) -> u8 {
    let reach = widened * clip.w;
    [
        clip.x < -reach.x,
        clip.x > reach.x,
        clip.y < -reach.y,
        clip.y > reach.y,
        clip.z > clip.w,
    ]
    .into_iter()
    .fold(0, |sides, is_beyond| sides << 1 | u8::from(is_beyond))
}

#[cfg(test)]
mod tests {
    use bevy::camera::CameraProjection;

    use super::*;

    const MARCH_SOURCE: &str = include_str!("../../../../../../assets/shaders/home_waterfall.wesl");
    const WEATHER_SOURCE: &str = include_str!("../../../../../../assets/shaders/home_weather.wesl");
    const SHEET_SOURCE: &str =
        include_str!("../../../../../../assets/shaders/city_flow_prepass.wesl");
    const SCREEN_SOURCE: &str =
        include_str!("../../../../../../assets/shaders/home_waterfall_upsample.wesl");

    /// Metres fallen after `age` seconds: `age_at` turned round.
    fn fallen_after(age: f64, terminal_mps: f64) -> f64 {
        terminal_mps * terminal_mps / GRAVITY * (GRAVITY * age / terminal_mps).cosh().ln()
    }

    #[test]
    fn an_age_leads_back_to_its_height() {
        for fall in &FALLS {
            for terminal in [fall.plume_mps, fall.slow_mps] {
                for fallen in [0.0, 0.25, 2.0, 10.0, 40.0, 207.0, 343.0] {
                    let back = fallen_after(age_at(fallen, terminal), terminal);
                    assert!(
                        (back - fallen).abs() < 1.0e-4,
                        "{fallen} came back as {back}"
                    );
                }
            }
        }
    }

    fn fallen_of(row: &PathRow) -> f32 {
        row.mist.w
    }

    /// The speeds the table's rows give a drop `fallen` metres down: down, down for the slow
    /// plumes, east and south.
    fn speeds(rows: &[PathRow], fallen: f32) -> [f32; 4] {
        let below = rows
            .iter()
            .position(|row| fallen_of(row) > fallen)
            .expect("the table reaches this deep");
        let (a, b) = (rows[below - 1], rows[below]);
        let step = b.ages - a.ages;
        let down = fallen_of(&b) - fallen_of(&a);
        [
            down / step.x,
            down / step.y,
            step.z / step.x,
            step.w / step.x,
        ]
    }

    #[test]
    fn the_table_has_the_speeds_of_the_study() {
        // Metres fallen, then the speeds, from the table in layers/README.md of the study.
        const WEST: [(f32, [f32; 4]); 6] = [
            (2.0, [6.2, 6.2, 0.3, 5.3]),
            (10.0, [13.5, 13.1, 0.7, 4.2]),
            (20.0, [18.4, 17.3, 0.9, 3.4]),
            (40.0, [24.3, 21.6, 1.1, 2.5]),
            (80.0, [30.2, 24.7, 1.4, 1.4]),
            (207.0, [35.2, 26.0, 1.8, 0.0]),
        ];
        const EAST: [(f32, [f32; 4]); 6] = [
            (2.0, [6.2, 6.2, 0.4, 5.2]),
            (10.0, [13.3, 12.8, 0.7, 3.8]),
            (20.0, [18.0, 16.6, 1.0, 3.0]),
            (40.0, [23.2, 20.2, 1.2, 2.0]),
            (80.0, [27.8, 22.4, 1.5, 1.0]),
            (207.0, [30.8, 23.0, 1.9, -0.3]),
        ];
        // The study rounds to a tenth, and a row spans 0.25 m, over which young water speeds up.
        const TOLERANCE_MPS: f32 = 0.2;
        let table = path_table(FAIR_WIND_GAIN);
        let (west, east) = table.split_at(ROWS);
        for (rows, wanted) in [(west, WEST), (east, EAST)] {
            for (fallen, speeds_there) in wanted {
                for (found, wanted) in speeds(rows, fallen).into_iter().zip(speeds_there) {
                    assert!(
                        (found - wanted).abs() < TOLERANCE_MPS,
                        "{fallen} m down: {found} m/s, the study has {wanted}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_water_only_falls_and_only_ages() {
        let table = path_table(FAIR_WIND_GAIN);
        assert_eq!(table.len(), FALLS.len() * ROWS);
        for rows in table.chunks(ROWS) {
            for pair in rows.windows(2) {
                let (above, below) = (pair[0], pair[1]);
                assert!(below.ages.x >= above.ages.x);
                assert!(below.ages.y >= below.ages.x, "slow plumes fall slower");
                for numbers in [below.ages, below.body, below.torn, below.mist] {
                    assert!(numbers.is_finite(), "{below:?}");
                }
            }
        }
    }

    #[test]
    fn a_storm_blows_the_water_harder_but_never_like_the_clouds() {
        assert_eq!(wind_gain(0.0), FAIR_WIND_GAIN);
        assert!(wind_gain(1.0) > wind_gain(0.5));
        assert!(wind_gain(1.0) < 2.0 * FAIR_WIND_GAIN);
    }

    #[test]
    fn the_shaders_keep_the_table_and_the_wind() {
        let DVec3 { x, y, z } = EDGE_WIND;
        for line in [
            format!("const TOP_Y_M: f32 = {TOP_Y_M:?};"),
            format!("const ROW_M: f32 = {ROW_M:?};"),
            format!("const ROWS: u32 = {ROWS}u;"),
            format!("const FALLS: u32 = {}u;", FALLS.len()),
            format!("const GRAVITY: f32 = {GRAVITY:?};"),
            format!("const EDGE_WIND: vec3<f32> = vec3<f32>({x:?}, {y:?}, {z:?});"),
        ] {
            assert!(MARCH_SOURCE.contains(&line), "the shader lost: {line}");
        }
        let bank = format!("const BANK_WIND: vec3<f32> = vec3<f32>({x:?}, {y:?}, {z:?});");
        assert!(WEATHER_SOURCE.contains(&bank), "the bank lost: {bank}");
    }

    #[test]
    fn the_shaders_keep_the_lips_speed_and_the_falls_width() {
        let speed = format!("const LIP_MPS: f32 = {LIP_MPS:?};");
        assert!(SHEET_SOURCE.contains(&speed), "the sheet lost: {speed}");
        for fall in &FALLS {
            let width = format!("const HALF_WIDTH_M: f32 = {:?};", fall.half_width);
            for source in [SHEET_SOURCE, MARCH_SOURCE] {
                assert!(source.contains(&width), "a shader lost: {width}");
            }
        }
    }

    fn shader_vector(Vec3 { x, y, z }: Vec3) -> String {
        format!("vec3<f32>({x:?}, {y:?}, {z:?})")
    }

    #[test]
    fn the_shaders_keep_the_boxes_the_paint_stays_in() {
        for (name, corner) in [("BOX_LOW", MARCH_BOX.low), ("BOX_HIGH", MARCH_BOX.high)] {
            let line = format!("const {name}: vec3<f32> = {};", shader_vector(corner));
            assert!(MARCH_SOURCE.contains(&line), "the march lost: {line}");
        }
        let shade = format!(
            "any(p < {}) || any(p > {})",
            shader_vector(SHADE_BOX.low),
            shader_vector(SHADE_BOX.high)
        );
        assert!(SCREEN_SOURCE.contains(&shade), "the shade lost: {shade}");
    }

    #[test]
    fn the_wet_stone_lies_in_the_shades_box() {
        let wet = PaintBox {
            low: Vec3::new(184.0, -92.0, 262.0),
            high: Vec3::new(256.0, 2.5, 304.0),
        };
        for (name, corner) in [("WET_LOW", wet.low), ("WET_HIGH", wet.high)] {
            let line = format!("const {name}: vec3<f32> = {};", shader_vector(corner));
            assert!(SCREEN_SOURCE.contains(&line), "the wet stone lost: {line}");
        }
        assert!(wet.low.cmpge(SHADE_BOX.low).all(), "{wet:?}");
        assert!(wet.high.cmple(SHADE_BOX.high).all(), "{wet:?}");
    }

    const PICTURE: UVec2 = UVec2::new(2560, 1440);
    /// Well beyond what the margin and the slack at the sides add to a box.
    const BEYOND_M: f32 = 3.0 * MARGIN_M;
    /// Far enough north of the falls that a view to the south has all of both boxes ahead.
    const NORTH_Z_M: f32 = -100.0;

    fn lens() -> PerspectiveProjection {
        PerspectiveProjection {
            aspect_ratio: PICTURE.x as f32 / PICTURE.y as f32,
            ..default()
        }
    }

    fn clip_from(eye: Vec3, direction: Vec3) -> Mat4 {
        let camera = Transform::from_translation(eye).looking_to(direction, Vec3::Y);
        lens().get_clip_from_view() * camera.to_matrix().inverse()
    }

    fn sight_from(eye: Vec3, direction: Vec3) -> Sight {
        sight_of(clip_from(eye, direction), PICTURE)
    }

    #[test]
    fn the_rectangle_holds_every_corner_and_not_the_whole_picture() {
        let eye = Vec3::new(222.0, 300.0, -600.0);
        let clip_from_root = clip_from(eye, LIP - eye);
        let Sight::InView(pixels) = sight_of(clip_from_root, PICTURE) else {
            panic!("the falls are out of view");
        };
        assert_ne!(pixels.size(), PICTURE);
        for corner in [MARCH_BOX, SHADE_BOX]
            .into_iter()
            .flat_map(PaintBox::corners)
        {
            let ndc = clip_from_root.project_point3(corner);
            let place = Vec2::new(1.0 + ndc.x, 1.0 - ndc.y) / 2.0 * PICTURE.as_vec2();
            let pixel = place.as_uvec2().min(PICTURE);
            assert!(pixels.contains(pixel), "{corner} at {place} of {pixels:?}");
        }
    }

    #[test]
    fn a_view_of_the_falls_sees_them_and_a_view_away_does_not() {
        let eye = Vec3::new(222.0, 60.0, 150.0);
        assert_ne!(sight_from(eye, LIP - eye), Sight::OutOfView);
        assert_eq!(sight_from(eye, Vec3::NEG_Z), Sight::OutOfView);
        let west_of_both = Vec3::new(100.0, 60.0, 150.0);
        assert_eq!(sight_from(west_of_both, Vec3::NEG_X), Sight::OutOfView);
    }

    /// A view to the south has east on its left. Each side is met by the box edge that reaches
    /// farthest into it, at the far end of the boxes, where the view is widest.
    #[test]
    fn a_fall_just_inside_a_side_is_seen_and_one_just_beyond_it_is_not() {
        let half_height = (lens().fov / 2.0).tan();
        let half_width = half_height * lens().aspect_ratio;
        let deepest = 350.0 - NORTH_Z_M;
        let middle_x = 237.0;
        // The side, the eye with the fall exactly on it, and the way out of view from there.
        let sides = [
            (
                "left",
                Vec3::new(120.0 - half_width * deepest, 0.0, 0.0),
                Vec3::NEG_X,
            ),
            (
                "right",
                Vec3::new(353.0 + half_width * deepest, 0.0, 0.0),
                Vec3::X,
            ),
            (
                "top",
                Vec3::new(middle_x, -330.0 - half_height * deepest, 0.0),
                Vec3::NEG_Y,
            ),
            (
                "bottom",
                Vec3::new(middle_x, 2.5 + half_height * deepest, 0.0),
                Vec3::Y,
            ),
        ];
        for (side, on_it, outward) in sides {
            let eye = on_it + NORTH_Z_M * Vec3::Z;
            let inside = sight_from(eye - outward, Vec3::Z);
            let beyond = sight_from(eye + outward * BEYOND_M, Vec3::Z);
            assert_ne!(inside, Sight::OutOfView, "{side}");
            assert_eq!(beyond, Sight::OutOfView, "{side}");
        }
    }

    #[test]
    fn a_fall_behind_the_camera_is_not_seen() {
        let eye = Vec3::new(237.0, 0.0, 350.0 + BEYOND_M);
        assert_eq!(sight_from(eye, Vec3::Z), Sight::OutOfView);
    }

    #[test]
    fn a_camera_in_a_box_sees_the_fall_whichever_way_it_looks() {
        let eyes = [
            Vec3::new(250.0, -100.0, 300.0),
            // Against a face of the march's box, deep below the shade's.
            Vec3::new(352.9, -329.9, 349.9),
        ];
        for eye in eyes {
            for way in [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z, Vec3::ONE] {
                let whole = URect::from_corners(UVec2::ZERO, PICTURE);
                let sight = sight_from(eye, way);
                assert_eq!(sight, Sight::InView(whole), "{eye} toward {way}");
            }
        }
    }
}
