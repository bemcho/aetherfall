//! The path of the falling water: what the water of each fall does at each height, computed once for a
//! wind and read by the shaders as a table. After the waterfall study's `fall.py`.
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

#[cfg(test)]
mod tests {
    use super::*;

    const MARCH_SOURCE: &str = include_str!("../../../../../../assets/shaders/home_waterfall.wesl");
    const WEATHER_SOURCE: &str = include_str!("../../../../../../assets/shaders/home_weather.wesl");
    const SHEET_SOURCE: &str =
        include_str!("../../../../../../assets/shaders/city_flow_prepass.wesl");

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
}
