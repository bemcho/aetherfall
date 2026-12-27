// The Weigh House's hall behind the glass of its three gates: the owner's drawings folded into one
// box, which all three gates look into. Ten lamps hang in it in two rows, each over one of the pools
// of light that the floor's drawing has. `city_window.wesl` draws it in a pane's stead where the
// pipeline has the def HALL (home/art/windows/hall.rs).

import bevy_pbr::render::mesh_view_bindings::view;
import super::room_box::{
    Sides, Sight, Spot, day_rooms, lamps, lit_rooms, rooms_sampler, sheet_uv, side_met,
    size_of_texels, ways,
};

// The hall: how wide, high and deep.
const HALL: vec3<f32> = vec3(68.0, 31.0, 30.0);
// The gates' threshold, which is the hall's floor, in the axes of the part that holds the glass. By
// the pane's tag: the great gate's part, and the Weigh House's own with the two side gates.
const FLOOR_AT: array<f32, 2> = array(-14.8, 29.2);

const SHEET_TEXELS: f32 = 4096.0;
const SIDES: Sides = Sides(
    vec4(0.0, 0.0, 4096.0, 1867.0),
    vec4(2112.0, 1920.0, 1024.0, 1058.0),
    vec4(2112.0, 3024.0, 1024.0, 1058.0),
    vec4(0.0, 1920.0, 2048.0, 904.0),
    vec4(0.0, 2880.0, 2048.0, 904.0),
    60.2,
    34.1,
    4.0,
);

// The lamp's drawing, its chain above it: how wide and high in metres, and how finely drawn.
const LAMP: vec4<f32> = vec4(3200.0, 1920.0, 512.0, 2048.0);
const LAMP_SIZE: vec2<f32> = vec2(2.6, 10.4);
const LAMP_TEXELS_PER_M: f32 = 197.0;
// It is drawn finer than the walls, and has room on the sheet for one size less.
const SMALLEST_LAMP_SIZE: f32 = 5.0;
const LAMP_FOOT_M: f32 = 11.0;
// Twelve links of the drawn chain, 73 texels each: the chain goes on with them up to the vault.
const LINKS: f32 = 0.427734375;
// How far the two rows hang behind the glass, the farther first, and where the five lamps of a row
// hang from the left, with the middles between them.
const ROWS_M: array<f32, 2> = array(20.1, 7.2);
const LAMPS_M: array<f32, 5> = array(8.6, 20.0, 34.4, 48.8, 60.2);
const BETWEEN_LAMPS_M: vec4<f32> = vec4(14.3, 27.2, 41.6, 54.5);

// What the gates' clear glass lets through.
const GLASS: vec3<f32> = vec3(1.0, 0.8, 0.52);

const LEAST_DEPTH: f32 = 0.001;

// Where the sight passes a lamp of one row, and whether it meets it.
struct LampMet {
    uv: vec2<f32>,
    size: f32,
    is_met: bool,
}

// The lamps are flat and face the square. Each point is nearest to one lamp of the row.
fn lamp_met(sight: Sight, row_m: f32, wall_m: f32, camera_m: f32, pixel: f32) -> LampMet {
    let lamp_m = row_m / sight.direction.z;
    let passed = sight.origin.xy + sight.direction.xy * lamp_m;
    let column = u32(dot(step(BETWEEN_LAMPS_M, vec4(passed.x)), vec4(1.0)));
    var uv = vec2(
        (passed.x - LAMPS_M[column]) / LAMP_SIZE.x + 0.5,
        (LAMP_FOOT_M + LAMP_SIZE.y - passed.y) / LAMP_SIZE.y,
    );
    if uv.y < 0.0 {
        uv.y -= floor(uv.y / LINKS) * LINKS;
    }
    let is_met = lamp_m < wall_m && uv.x > 0.0 && uv.x < 1.0 && uv.y < 1.0;
    let size = size_of_texels(LAMP_TEXELS_PER_M, pixel * (camera_m + lamp_m), SMALLEST_LAMP_SIZE);
    return LampMet(sheet_uv(Spot(LAMP, uv, size), vec2(0.0), SHEET_TEXELS), size, is_met);
}

// What of `sheet` is seen: the wall, and the lamps before it.
fn drawn(
    sheet: texture_2d<f32>,
    wall_uv: vec2<f32>,
    wall_size: f32,
    far: LampMet,
    near: LampMet,
) -> vec3<f32> {
    var seen = textureSampleLevel(sheet, rooms_sampler, wall_uv, wall_size).rgb;
    if far.is_met {
        let own = textureSampleLevel(sheet, rooms_sampler, far.uv, far.size);
        seen = mix(seen, own.rgb, own.a);
    }
    if near.is_met {
        let own = textureSampleLevel(sheet, rooms_sampler, near.uv, near.size);
        seen = mix(seen, own.rgb, own.a);
    }
    return seen;
}

// The hall's light in cd/m² that comes through the glass at `at`, looked at along `direction`, both
// in the axes of the part.
fn hall_behind(tag: u32, at: vec2<f32>, direction: vec3<f32>, camera_m: f32) -> vec3<f32> {
    let origin = vec3(at.x + 0.5 * HALL.x, at.y - FLOOR_AT[tag & 1u], 0.0);
    let sight = Sight(origin, vec3(direction.xy, max(-direction.z, LEAST_DEPTH)));
    let way = ways(sight, HALL);
    let wall_m = min(way.x, min(way.y, way.z));
    // One pixel's width one metre away.
    let pixel = 2.0 / (view.clip_from_view[1][1] * view.viewport.w);
    let wall = side_met(sight, way, HALL, SIDES, pixel * (camera_m + wall_m));
    let wall_uv = sheet_uv(wall, vec2(0.0), SHEET_TEXELS);
    let far = lamp_met(sight, ROWS_M[0], wall_m, camera_m, pixel);
    let near = lamp_met(sight, ROWS_M[1], wall_m, camera_m, pixel);

    // The hall's lamps burn as one.
    let lit = lamps.shares[0].x * lamps.lit_cd_m2;
    var light = vec3(0.0);
    if lit > 0.0 {
        light += drawn(lit_rooms, wall_uv, wall.size, far, near) * lit;
    }
    if lamps.day_cd_m2 > 0.0 {
        light += drawn(day_rooms, wall_uv, wall.size, far, near) * lamps.day_cd_m2;
    }
    return light * GLASS;
}
