//! The text by which the sun's light reads the record: `recorded_light.wesl`, and before it what of
//! the index it needs, written as constants. The record never changes while the game runs, so a
//! number that the shader's compiler knows costs less than one read from a buffer at each pixel.
//!
//! `preview_light/sun_penumbra.rs` appends it to the engine's shadow shader.
//!
//! Also on the game's side, by the same numbers: whether the record alone tells all the shade of a
//! thing ([`is_wholly_recorded`], [`ALONE_WITHIN_M`]).

use std::fmt::Write;

use bevy::{
    camera::primitives::Aabb,
    math::{Dir3, IVec2, UVec2, Vec2, Vec3, Vec3A, vec2},
    transform::components::GlobalTransform,
};

use super::{
    RECORD_TAG,
    index::{Code, Grid, Square, SunRecordIndex, homes_sun},
};

const RECORDED_LIGHT: &str = include_str!("recorded_light.wesl");

/// The shader's `RANGE_M`: nearer to the eye than this the record counts.
const RANGE_M: f32 = 250.0;
/// The shader's `RANGE_MIX_FROM`.
const RANGE_MIX_FROM: f32 = 0.8;
/// Nearer to the eye than this the record counts in full.
pub(in crate::home) const ALONE_WITHIN_M: f32 = RANGE_MIX_FROM * RANGE_M;
/// The shader's `BORDER_MIX_M`: the width of the way from the live light to the record's.
const BORDER_MIX_M: f32 = 4.0;
/// Half of the widest soft edge of `sun_penumbra.wesl`: so far beside its thrower a shadow reaches.
const HALF_WIDEST_EDGE_M: f32 = 0.6;

/// The neighbours of a square in the order of the shader's `open_sides` and `open_corners`.
const SIDES: [IVec2; 4] = [
    IVec2::new(-1, 0),
    IVec2::new(1, 0),
    IVec2::new(0, -1),
    IVec2::new(0, 1),
];
const CORNERS: [IVec2; 4] = [
    IVec2::new(-1, -1),
    IVec2::new(1, -1),
    IVec2::new(-1, 1),
    IVec2::new(1, 1),
];

/// The text for the record of `index`, in a world that holds the city's root at `city_level_m`.
pub(in crate::home) fn recorded_light(index: &SunRecordIndex, city_level_m: f32) -> String {
    let constants = constants(index, city_level_m);
    let squares = squares(&index.squares);
    format!("{constants}{squares}{RECORDED_LIGHT}")
}

/// The direction to the sun under which the record was made. No other sun's light reads it.
pub(in crate::home) fn to_the_recorded_sun() -> Vec3A {
    Vec3A::from(*homes_sun().back())
}

/// Whether all that a box of the world can shade is lit by the record's full share, as far as the
/// record's border goes. A thing and its shadow lie in one column along the sun's rays, so they
/// share one patch of the plane square to them: the box's own, widened by all that keeps the
/// record's light off its border and by a shadow's soft edge.
pub(in crate::home) fn is_wholly_recorded(
    index: &SunRecordIndex,
    city_level_m: f32,
    stands: &GlobalTransform,
    bounds: &Aabb,
) -> bool {
    let sun = homes_sun();
    let to_world = stands.affine();
    let city = Vec3::from(to_world.transform_point3a(bounds.center)) - Vec3::Y * city_level_m;
    let middle_m = vec2(city.dot(*sun.right()), city.dot(*sun.up()));
    // Each axis of the box adds its own reach along a direction.
    let half_along = |direction: Dir3| {
        let along_the_axes = to_world.matrix3.transpose() * Vec3A::from(*direction);
        along_the_axes.abs().dot(bounds.half_extents)
    };
    let spare_m = widest_border_m(&index.squares, &index.grid) + BORDER_MIX_M + HALF_WIDEST_EDGE_M;
    let half_m = vec2(half_along(sun.right()), half_along(sun.up())) + spare_m;
    touches_recorded_squares_only(index, middle_m - half_m, middle_m + half_m)
}

/// Whether every cell of the grid that a patch of the plane touches is a square of the record.
fn touches_recorded_squares_only(index: &SunRecordIndex, low_m: Vec2, high_m: Vec2) -> bool {
    let cell_of = |at_m: Vec2| {
        let cells = (at_m - index.grid.corner_m) / index.grid.cell_m;
        cells.floor().as_ivec2()
    };
    let (low, high) = (cell_of(low_m), cell_of(high_m));
    let is_recorded = |cell| index.squares.iter().any(|square| square.cell == cell);
    (low.y..=high.y).all(|y| (low.x..=high.x).all(|x| is_recorded(IVec2::new(x, y))))
}

fn constants(index: &SunRecordIndex, city_level_m: f32) -> String {
    let SunRecordIndex { grid, squares, .. } = index;
    let sun = homes_sun();
    let border_m = widest_border_m(squares, grid);
    format!(
        "const RECORD_TAG: u32 = {RECORD_TAG}u;\n\
         const SUN_RIGHT: vec3<f32> = {};\n\
         const SUN_UP: vec3<f32> = {};\n\
         const TO_SUN: vec3<f32> = {};\n\
         const CITY_LEVEL_M: f32 = {city_level_m:?};\n\
         const SQUARE_M: f32 = {:?};\n\
         const BORDER_M: f32 = {border_m:?};\n\
         const FINE_SIDE: i32 = {};\n\
         const FINE_POINT_M: f32 = {:?};\n\
         const COARSE_SIDE: i32 = {};\n\
         const COARSE_POINT_M: f32 = {:?};\n",
        vec3_text(*sun.right()),
        vec3_text(*sun.up()),
        vec3_text(*sun.back()),
        grid.cell_m,
        grid.fine.side,
        grid.fine.point_m,
        grid.coarse.side,
        grid.coarse.point_m,
    )
}

/// The widest border of any copy of any square. One for all, so that where two recorded squares
/// meet the light goes over at the same distance from what is not recorded.
fn widest_border_m(squares: &[Square], grid: &Grid) -> f32 {
    squares
        .iter()
        .flat_map(|square| {
            [
                square.borders.fine as f32 * grid.fine.point_m,
                square.borders.coarse as f32 * grid.coarse.point_m,
            ]
        })
        .fold(0.0, f32::max)
}

/// A constant for each square, and `recorded_square_at`, which finds the one that holds a place.
fn squares(squares: &[Square]) -> String {
    let mut constants = String::new();
    let mut finder = "fn recorded_square_at(at_m: vec2<f32>) -> RecordedSquare {\n".to_owned();
    for (number, square) in squares.iter().enumerate() {
        let value = square_text(square, squares);
        writeln!(
            constants,
            "const SQUARE_{number}: RecordedSquare = {value};"
        )
        .expect("a string takes every text");
        let low = vec2_text(square.low_m);
        writeln!(
            finder,
            "    if (all(at_m >= {low}) && all(at_m < {low} + SQUARE_M)) {{\n        \
             return SQUARE_{number};\n    }}"
        )
        .expect("a string takes every text");
    }
    format!("{constants}{finder}    return NO_SQUARE;\n}}\n")
}

fn square_text(square: &Square, squares: &[Square]) -> String {
    let is_open = |step: IVec2| !squares.iter().any(|other| other.cell == square.cell + step);
    let [open_sides, open_corners] = [SIDES, CORNERS].map(|steps| {
        let [first, second, third, fourth] = steps.map(is_open);
        format!("vec4<bool>({first}, {second}, {third}, {fourth})")
    });
    format!(
        "RecordedSquare(true, {}, {}, {}, {}, {}, {}, {}, {open_sides}, {open_corners})",
        vec2_text(square.low_m),
        points_text(square.corner),
        points_text(square.coarse_corner),
        square.is_in_the_second_pictures(),
        code_text(square.heights.first),
        code_text(square.heights.second),
        code_text(square.heights.leaf),
    )
}

fn code_text(code: Code) -> String {
    format!("HeightCode({:?}, {:?})", code.low, code.step)
}

fn points_text(points: UVec2) -> String {
    format!("vec2<i32>({}, {})", points.x, points.y)
}

fn vec2_text(value: Vec2) -> String {
    format!("vec2<f32>({:?}, {:?})", value.x, value.y)
}

fn vec3_text(value: Vec3) -> String {
    format!("vec3<f32>({:?}, {:?}, {:?})", value.x, value.y, value.z)
}

/// A made-up record for the tests of all that read one.
#[cfg(test)]
pub(in crate::home) mod fixtures {
    use std::path::PathBuf;

    use bevy::math::{IVec2, UVec2, Vec2};

    use super::super::index::{Borders, Code, Grain, Grid, Heights, Slot, Square, SunRecordIndex};

    const CORNER_M: Vec2 = Vec2::new(28.0, 18.0);
    const CELL_M: f32 = 64.0;
    const FINE: Grain = Grain {
        side: 6400,
        point_m: 0.01,
    };
    const COARSE: Grain = Grain {
        side: 1280,
        point_m: 0.05,
    };
    /// Three round a corner whose fourth is missing, two that touch by a corner, and one alone.
    const CELLS: [IVec2; 6] = [
        IVec2::new(2, -4),
        IVec2::new(3, -4),
        IVec2::new(2, -3),
        IVec2::new(6, 0),
        IVec2::new(7, 1),
        IVec2::new(-1, 3),
    ];

    /// `place_corner` of `tools/sun_record/pack.py`.
    fn place_corner(place: u32) -> UVec2 {
        UVec2::new(place % 2 * FINE.side, place % 4 / 2 * FINE.side)
    }

    /// `coarse_corner` of `tools/sun_record/pack.py`.
    fn coarse_corner(number: u32) -> UVec2 {
        place_corner(7) + UVec2::new(number % 5, number / 5) * COARSE.side
    }

    fn square(number: u32, cell: IVec2) -> Square {
        let code = |low| Code { low, step: 0.0025 };
        Square {
            cell,
            low_m: CORNER_M + cell.as_vec2() * CELL_M,
            place: number,
            corner: place_corner(number),
            coarse_corner: coarse_corner(number),
            borders: Borders {
                fine: 100 + number,
                coarse: 20,
            },
            heights: Heights {
                first: code(12.5),
                second: code(-6.75),
                leaf: code(14.25),
            },
        }
    }

    /// A record of [`CELLS`] in the full size, as `tools/sun_record/pack.py` places it.
    pub(in crate::home) fn full_size_index() -> SunRecordIndex {
        SunRecordIndex {
            folder: PathBuf::new(),
            grid: Grid {
                corner_m: CORNER_M,
                cell_m: CELL_M,
                fine: FINE,
                coarse: COARSE,
            },
            squares: (0..)
                .zip(CELLS)
                .map(|(number, cell)| square(number, cell))
                .collect(),
            sums: Slot::ALL.map(|slot| slot.file_name().to_owned()),
        }
    }
}

#[cfg(test)]
pub(in crate::home) mod tests {
    use bevy::prelude::*;

    use super::{fixtures::full_size_index, *};

    const PACKER: &str = include_str!("../../../../../../tools/sun_record/pack.py");
    const PLANTS: &str = include_str!("../../../../../../assets/shaders/garden_motion.wesl");
    const NEAR_M: f32 = 10.0;

    /// The number that `recorded_light.wesl` gives this constant.
    fn in_the_shader(name: &str) -> f32 {
        let start = format!("const {name}: f32 = ");
        let (_, value) = RECORDED_LIGHT
            .split_once(&start)
            .unwrap_or_else(|| panic!("no {name} in the shader"));
        let (value, _) = value.split_once(';').expect("an end");
        value.parse().expect("a number")
    }

    fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
        let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }

    /// Whether a neighbour of `square` one `step` off is recorded.
    fn has_neighbour(index: &SunRecordIndex, square: &Square, step: IVec2) -> bool {
        index
            .squares
            .iter()
            .any(|other| other.cell == square.cell + step)
    }

    /// The twin of the shader's `metres_to_the_unrecorded`.
    fn metres_to_the_unrecorded(index: &SunRecordIndex, square: &Square, inside_m: Vec2) -> f32 {
        let side_m = index.grid.cell_m;
        let left_m = side_m - inside_m;
        let sides_m = [inside_m.x, left_m.x, inside_m.y, left_m.y];
        let corners_m = [
            inside_m,
            vec2(left_m.x, inside_m.y),
            vec2(inside_m.x, left_m.y),
            left_m,
        ]
        .map(Vec2::length);
        SIDES
            .into_iter()
            .zip(sides_m)
            .chain(CORNERS.into_iter().zip(corners_m))
            .filter(|(step, _)| !has_neighbour(index, square, *step))
            .map(|(_, metres)| metres)
            .fold(side_m, f32::min)
    }

    /// The twin of `recorded_square_at` and the shader's `share_of_the_record`.
    pub(in crate::home) fn share_of_the_record(
        index: &SunRecordIndex,
        at_m: Vec2,
        from_eye_m: f32,
    ) -> f32 {
        let holds = |square: &&Square| {
            let inside_m = at_m - square.low_m;
            inside_m.cmpge(Vec2::ZERO).all() && inside_m.cmplt(Vec2::splat(index.grid.cell_m)).all()
        };
        let Some(square) = index.squares.iter().find(holds) else {
            return 0.0;
        };
        let past_border_m = metres_to_the_unrecorded(index, square, at_m - square.low_m)
            - widest_border_m(&index.squares, &index.grid);
        let range_m = in_the_shader("RANGE_M");
        smoothstep(0.0, in_the_shader("BORDER_MIX_M"), past_border_m)
            * (1.0
                - smoothstep(
                    in_the_shader("RANGE_MIX_FROM") * range_m,
                    range_m,
                    from_eye_m,
                ))
    }

    #[test]
    fn the_shader_mixes_as_the_twins_do() {
        for step in [
            "let sides_m = vec4<f32>(inside_m.x, left_m.x, inside_m.y, left_m.y);",
            "select(vec4<f32>(SQUARE_M), sides_m, square.open_sides)",
            "select(vec4<f32>(SQUARE_M), corners_m, square.open_corners)",
            "let corners_m = vec4<f32>(
        length(inside_m),
        length(vec2<f32>(left_m.x, inside_m.y)),
        length(vec2<f32>(inside_m.x, left_m.y)),
        length(left_m),
    );",
            "return min(min(nearest_m.x, nearest_m.y), min(nearest_m.z, nearest_m.w));",
            "let past_border_m = metres_to_the_unrecorded(square, inside_m) - BORDER_M;",
            "return smoothstep(0.0, BORDER_MIX_M, past_border_m)
        * (1.0 - smoothstep(RANGE_MIX_FROM * RANGE_M, RANGE_M, from_eye_m));",
            "return mix(live, recorded.light, recorded.counts);",
        ] {
            assert!(RECORDED_LIGHT.contains(step), "the shader changed: {step}");
        }
        for (name, value) in [
            ("RANGE_M", RANGE_M),
            ("RANGE_MIX_FROM", RANGE_MIX_FROM),
            ("BORDER_MIX_M", BORDER_MIX_M),
        ] {
            assert_eq!(in_the_shader(name), value, "{name}");
        }
        let penumbra = include_str!("../../preview_light/sun_penumbra.wesl");
        assert!(penumbra.contains("const WIDEST_EDGE_M: f32 = 1.2;"));
        assert_eq!(HALF_WIDEST_EDGE_M, 0.5 * 1.2);
    }

    /// The edges the owner liked hang on these numbers and rules, which the plan has frozen.
    #[test]
    fn the_frozen_edges_keep_their_numbers_and_rules() {
        for (name, value) in [
            ("SURFACE_REACH_M", 0.5),
            ("LIFT_M", 0.03),
            ("WIDE_COS", 0.15),
            ("NARROW_COS", 0.25),
            ("COARSE_FROM_M", 60.0),
            ("PUSH_WHOLE_TO_M", 28.0),
            ("LEAF_ON_LEAF_WHOLE_TO_M", 12.0),
            ("LEAF_ON_LEAF_ENDS_M", 25.0),
            ("CROWN_LIT_TO_M", 0.12),
            ("CROWN_DARK_FROM_M", 0.45),
            ("LEAF_LIFT_M", 0.008),
            ("LEAST_LEAF_COS", 0.05),
            ("MOST_LEAF_STEEPNESS", 6.0),
            ("SAME_PLACE_M", 0.05),
        ] {
            assert_eq!(in_the_shader(name), value, "{name}");
        }
        for rule in [
            "if (toward_sun_m >= ray.first_m) {
        return ray.first_share;
    }
    let over_second_m = toward_sun_m - ray.second_m;
    return select(0.0, ray.second_share, over_second_m >= 0.0 && over_second_m <= SURFACE_REACH_M);",
            "let slope = clamp(1.0 - dot(normal, TO_SUN), 0.0, 1.0);
    return city + normal * (point_m * (0.7 + slope)) + TO_SUN * LIFT_M;",
            "left * left * left,
        (3.0 * part - 6.0) * part * part + 4.0,
        ((3.0 - 3.0 * part) * part + 3.0) * part + 1.0,
        part * part * part,
    ) / 6.0;",
            "return standing_by_one(page, point) * light_in_the_crown(carrier, city, from_eye_m);",
            "return standing_on_a_face(page, point, read_wide)
        * plants_share_on_what_stands(carrier, page, city, from_eye_m);",
        ] {
            assert!(RECORDED_LIGHT.contains(rule), "the shader changed: {rule}");
        }
    }

    /// One point for each place would show the points themselves as teeth on every far edge.
    #[test]
    fn far_off_an_edge_is_read_by_several_points_and_a_leaf_by_one() {
        let (_, far_off) = RECORDED_LIGHT
            .split_once("fn light_far_off(")
            .expect("the shader reads the coarse copy far off");
        let (far_off, _) = far_off.split_once("\n}\n").expect("the function ends");
        for reading in [
            "return standing_share(ray, toward_sun_m)
            * light_under_the_first_leaf(ray.leaf_m, toward_sun_m);",
            "standing_on_a_face(coarse, point, read_wide)",
            "standing * plants_share_by_four(coarse, place)",
        ] {
            assert!(far_off.contains(reading), "the shader changed: {reading}");
        }
    }

    /// The twin of the shader's `standing_share` for a ray that meets two surfaces.
    fn standing_share(surfaces_m: [f32; 2], shares: [f32; 2], toward_sun_m: f32) -> f32 {
        let [first_m, second_m] = surfaces_m;
        if toward_sun_m >= first_m {
            return shares[0];
        }
        let over_second_m = toward_sun_m - second_m;
        let reach_m = in_the_shader("SURFACE_REACH_M");
        if (0.0..=reach_m).contains(&over_second_m) {
            shares[1]
        } else {
            0.0
        }
    }

    #[test]
    fn under_the_first_surface_only_half_a_metre_over_the_second_has_its_share() {
        let shares = [10.0, 9.99, 4.51, 4.5, 4.0, 3.99]
            .map(|toward_sun_m| standing_share([10.0, 4.0], [0.25, 0.75], toward_sun_m));

        assert_eq!(shares, [0.25, 0.0, 0.0, 0.75, 0.75, 0.0]);
    }

    #[test]
    fn at_a_border_beside_no_record_the_light_is_live_and_inside_it_the_records() {
        let index = full_size_index();
        let border_m = widest_border_m(&index.squares, &index.grid);
        let half_m = 0.5 * index.grid.cell_m;
        for square in &index.squares {
            let middle = square.low_m + half_m;
            assert_eq!(share_of_the_record(&index, middle, NEAR_M), 1.0);
            for step in SIDES {
                let outward = step.as_vec2();
                let inside_the_edge = |metres: f32| {
                    let at_m = middle + outward * (half_m - metres);
                    share_of_the_record(&index, at_m, NEAR_M)
                };
                let shares = [0.01, 0.99 * border_m, border_m + 4.01].map(inside_the_edge);
                if has_neighbour(&index, square, step) {
                    assert_eq!(shares, [1.0; 3], "{} to {step}", square.cell);
                } else {
                    assert_eq!(shares, [0.0, 0.0, 1.0], "{} to {step}", square.cell);
                }
            }
        }
    }

    #[test]
    fn round_a_corner_that_is_not_recorded_the_light_is_live() {
        let index = full_size_index();
        // The first square's neighbours right and above are recorded, the one between them not.
        let corner = index.squares[0].low_m + index.grid.cell_m;

        for step in [vec2(-0.5, -0.5), vec2(0.5, -0.5), vec2(-0.5, 0.5)] {
            assert_eq!(share_of_the_record(&index, corner + step, NEAR_M), 0.0);
            assert_eq!(
                share_of_the_record(&index, corner + 12.0 * step, NEAR_M),
                1.0
            );
        }
    }

    #[test]
    fn the_record_ends_at_its_reach_from_the_eye() {
        let index = full_size_index();
        let middle = index.squares[0].low_m + 32.0;

        let shares = [0.0, 199.9, 250.0, 400.0]
            .map(|from_eye_m| share_of_the_record(&index, middle, from_eye_m));

        assert_eq!(shares, [1.0, 1.0, 0.0, 0.0]);
    }

    /// Steps of 0.1 m over all squares: a share that jumped would show as a line on the ground.
    #[test]
    fn the_share_is_never_negative_and_nowhere_jumps() {
        let index = full_size_index();
        let steepest = 1.5 * 0.1 / in_the_shader("BORDER_MIX_M") + 1e-3;
        for square in &index.squares {
            for row in 0..=16_u16 {
                let mut last = None;
                for column in -20..=660_i16 {
                    let at_m = square.low_m + vec2(f32::from(column) * 0.1, f32::from(row) * 4.0);
                    let share = share_of_the_record(&index, at_m, NEAR_M);
                    assert!((0.0..=1.0).contains(&share), "{at_m}: {share}");
                    if let Some(last) = last.replace(share) {
                        assert!(
                            (share - last).abs() <= steepest,
                            "{at_m}: {last} to {share}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn the_constants_are_the_indexs() {
        let text = recorded_light(&full_size_index(), 1600.0);

        for line in [
            "const RECORD_TAG: u32 = 5179u;",
            "const CITY_LEVEL_M: f32 = 1600.0;",
            "const SQUARE_M: f32 = 64.0;",
            // The last square's border of 105 points of 1 cm is wider than 20 of 5 cm.
            "const BORDER_M: f32 = 1.05;",
            "const FINE_SIDE: i32 = 6400;",
            "const FINE_POINT_M: f32 = 0.01;",
            "const COARSE_SIDE: i32 = 1280;",
            "const COARSE_POINT_M: f32 = 0.05;",
            "const SQUARE_0: RecordedSquare = RecordedSquare(true, vec2<f32>(156.0, -238.0), \
             vec2<i32>(0, 0), vec2<i32>(6400, 6400), false, HeightCode(12.5, 0.0025), \
             HeightCode(-6.75, 0.0025), HeightCode(14.25, 0.0025), \
             vec4<bool>(true, false, true, false), vec4<bool>(true, true, true, true));",
            "const SQUARE_5: RecordedSquare = RecordedSquare(true, vec2<f32>(-36.0, 210.0), \
             vec2<i32>(6400, 0), vec2<i32>(6400, 7680), true, HeightCode(12.5, 0.0025), \
             HeightCode(-6.75, 0.0025), HeightCode(14.25, 0.0025), \
             vec4<bool>(true, true, true, true), vec4<bool>(true, true, true, true));",
            "    if (all(at_m >= vec2<f32>(156.0, -238.0)) \
             && all(at_m < vec2<f32>(156.0, -238.0) + SQUARE_M)) {\n        return SQUARE_0;",
        ] {
            assert!(text.contains(line), "{line}\nis not in\n{text}");
        }
        let count = full_size_index().squares.len();
        assert_eq!(text.matches("return SQUARE_").count(), count);
        assert!(text.ends_with(RECORDED_LIGHT));
    }

    #[test]
    fn the_shader_finds_the_sun_where_home_has_it() {
        let text = recorded_light(&full_size_index(), 1600.0);
        let to_sun = Vec3::new(-3.0, 5.0, 2.0).normalize();
        for (name, direction) in [
            ("TO_SUN", to_sun),
            ("SUN_RIGHT", Vec3::Y.cross(to_sun).normalize()),
            ("SUN_UP", to_sun.cross(Vec3::Y.cross(to_sun).normalize())),
        ] {
            let (_, rest) = text
                .split_once(&format!("const {name}: vec3<f32> = vec3<f32>("))
                .expect("a direction");
            let (numbers, _) = rest.split_once(')').expect("an end");
            let written: Vec<f32> = numbers
                .split(", ")
                .map(|number| number.parse().expect("a number"))
                .collect();
            let written = Vec3::from_slice(&written);
            assert!(written.abs_diff_eq(direction, 1e-6), "{name}: {written}");
        }
    }

    /// The shader reads a picture by the packer's rules: what the four values of a point are, which
    /// code says nothing, and where a square and its coarse copy lie.
    #[test]
    fn the_shader_reads_the_pictures_as_the_packer_writes_them() {
        for rule in [
            "NOTHING = 65535\n",
            "HEIGHTS = (\"first\", \"second\", \"leaf\")",
            "values[\"share1\"].astype(\"<u2\") << 8 | values[\"share2\"]",
            "return [place % 2 * side, place % PLACES_IN_A_PICTURE // 2 * side]",
            "column, row = place_corner(COARSE_PLACE, form.fine.side)",
            "number % COARSE_IN_A_ROW * form.coarse.side",
            "number // COARSE_IN_A_ROW * form.coarse.side",
        ] {
            assert!(PACKER.contains(rule), "the packer changed: {rule}");
        }
        assert_eq!(in_the_shader("NOTHING_CODE"), 65535.0);
        for step in [
            "height_m(codes.x, page.square.first)",
            "height_m(codes.y, page.square.second)",
            "height_m(codes.z, page.square.leaf)",
            "let first_byte = floor(codes.w / 256.0);",
            "return page.corner + clamp(point, vec2<i32>(0), vec2<i32>(page.side - 1));",
        ] {
            assert!(RECORDED_LIGHT.contains(step), "the shader changed: {step}");
        }
    }

    /// The plants' shade goes with the gusts that sway the plants, and no farther than 5 cm.
    #[test]
    fn the_shade_is_pushed_by_the_plants_own_gusts() {
        for (gust, push) in [
            (
                "let u = seconds - dot(root.xz, vec2<f32>(0.21, 0.11));",
                "let u = wind_seconds - dot(city.xz, vec2<f32>(0.21, 0.11));",
            ),
            (
                "let pulse = max(0.0, sin(0.64 * u));",
                "let pulse = max(0.0, sin(0.64 * u));",
            ),
            (
                "0.29 * sin(2.07 * u) + 0.14 * sin(3.42 * u",
                "0.29 * sin(2.07 * u) + 0.14 * sin(3.42 * u) + 0.9 * pulse * pulse;",
            ),
            ("+ 0.9 * pulse * pulse", "PUSH_M * moves * min(gust, 1.0)"),
            ("vec2<f32>(0.91, 0.34 +", "vec3<f32>(0.91, 0.0, 0.34)"),
        ] {
            assert!(PLANTS.contains(gust), "the plants' gust changed: {gust}");
            assert!(RECORDED_LIGHT.contains(push), "{push}");
        }
        assert_eq!(in_the_shader("PUSH_M"), 0.05);
        assert_eq!(in_the_shader("PUSH_ENDS_M"), 40.0);
    }
}
