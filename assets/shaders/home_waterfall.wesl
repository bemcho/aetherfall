// The real waterfall's body, torn water, splashes and mist (home/art/waterfall.rs): a lit volume about the path the
// water falls along, marched at a reduced size after the weather. A port of the waterfall study's fall.py.
//
// Everything is a function of the water's own clock, so a pause or Reduce Motion holds it.
// Positions are metres from the city root: x east, y up, z south.
//
// This module holds what the two passes of the light grid, the march and home_waterfall_upsample.wesl share.
// Tests hold the numbers it shares with the game: the path table and the wind (waterfall/path.rs), the lamps
// (waterfall/light.rs), and the light grid and the uniform (waterfall/render.rs). What it shares with the canal's
// sheets (city_flow_prepass.wesl) is held by tests as well (waterfall.rs).

import super::home_weather::{
    Ray, clouds_along, steam_along, steam_shown, over, pixel_ndc, billows, periodic, depth_texture, weather,
    NO_SURFACE, CLEAR,
};
import bevy_pbr::render::mesh_view_types::Lights;
import super::suns::is_the_sun;
@if(CLOUD_SEA)
import super::home_cloud_sea::{cloud_sea, texel_angle, sea_jitter};
@else
import super::home_weather::tile_jitter;

// Keep in step with `FallUniform` in waterfall/render.rs.
struct Fall {
    // The jittered camera this frame is drawn with, and back.
    clip_from_world: mat4x4<f32>,
    world_from_clip: mat4x4<f32>,
    // The same camera without the jitter, now and a frame ago, for motion vectors.
    clip_now: mat4x4<f32>,
    clip_before: mat4x4<f32>,
    // The eye from the city root, and the water's clock in seconds.
    eye_time: vec4<f32>,
    // The city root in the world, and how much the clock moved since the last frame.
    origin_dt: vec4<f32>,
    // Toward the sun, and what this frame adds to the march's jitter.
    to_sun: vec4<f32>,
    // Light times exposure: the sun's, then the sky's above, level and below.
    sun: vec4<f32>,
    zenith: vec4<f32>,
    horizon: vec4<f32>,
    nadir: vec4<f32>,
    // What of the sky's light white mist in the open gives back, times exposure. The workshop steam takes its
    // evening colour from the same function (`SkyLight::on_mist`, waterfall/light.rs).
    mist: vec4<f32>,
    // Each quay lamp's light a metre away, times exposure. Black by day.
    lamps: vec4<f32>,
    // How much mist and how much white water, 1 as built; 1 where nothing tonemaps the picture; the wind's gain.
    amounts: vec4<f32>,
    // The picture's width and height, the low-resolution divisor, and what a full pixel spans a metre away.
    picture: vec4<f32>,
    // Which full pixel of its block each texel marches this frame; the rest unused.
    pick: vec4<f32>,
    // The camera's forward direction.
    forward: vec4<f32>,
}

// A row of the path table: what the water does at one height of one fall (`PathRow` in waterfall/path.rs).
struct PathRow {
    // Seconds since the lip of the large plumes and of the slow ones; the body's centre, east and south.
    ages: vec4<f32>,
    // The body's half width and half depth, its extinction a metre, and how torn it is, 0 to 2.
    body: vec4<f32>,
    // How much of the tile is torn away; the mist's centre, east and south, and its half width.
    torn: vec4<f32>,
    // The mist's half depth and extinction a metre, the sideways whip, and metres fallen.
    mist: vec4<f32>,
}

@group(0) @binding(10) var<uniform> fall: Fall;
@group(0) @binding(11) var<storage, read> path: array<PathRow>;
@group(0) @binding(12) var plumes: texture_3d<f32>;
@group(0) @binding(13) var shreds: texture_3d<f32>;
@group(0) @binding(14) var web: texture_3d<f32>;
@group(0) @binding(15) var stone_distance: texture_3d<f32>;
@group(0) @binding(16) var lamp_reach: texture_3d<f32>;
@group(0) @binding(17) var tiles: sampler;
@group(0) @binding(18) var clamped: sampler;
@group(0) @binding(19) var<uniform> lights: Lights;
@group(0) @binding(20) var sun_shadows: texture_depth_2d_array;
@group(0) @binding(21) var shadow_compare: sampler_comparison;
@group(0) @binding(22) var light_grid: texture_3d<f32>;
@group(0) @binding(26) var matter_grid: texture_3d<f32>;
@group(0) @binding(27) var matter_out: texture_storage_3d<rgba16float, write>;
@group(0) @binding(28) var light_out: texture_storage_3d<rgba16float, write>;

const PI: f32 = 3.14159265;
// The path table: heights from the top down, this far apart.
const TOP_Y_M: f32 = 0.5;
const ROW_M: f32 = 0.25;
const ROWS: u32 = 1384u;
const FALLS: u32 = 2u;
// Each fall's half width at the lip.
const HALF_WIDTH_M: f32 = 9.8;
// The box the march stays in.
const BOX_LOW: vec3<f32> = vec3<f32>(186.0, -330.0, 274.0);
const BOX_HIGH: vec3<f32> = vec3<f32>(353.0, 1.5, 350.0);
// The light grid's corner, cell and size (`GRID_CELLS` in waterfall/render.rs).
const GRID_LOW: vec3<f32> = vec3<f32>(180.0, -344.0, 272.0);
const GRID_CELL: vec3<f32> = vec3<f32>(1.5, 2.0, 1.5);
const GRID_CELLS: vec3<i32> = vec3<i32>(116, 172, 54);
// The metres of the plume tile (across, through, down), and how much of it a second of fall takes near and far.
const TILE: vec3<f32> = vec3<f32>(24.0, 12.0, 64.0);
const NEAR_V: f32 = 9.0;
const FAR_V: f32 = 24.0;
// The torn water's tile a second of fall, the metres its byte spans, and the veil between its pieces.
const WEB_V: f32 = 5.2;
const WEB_SPAN_M: f32 = 0.32;
const VEIL: f32 = 0.24;
// Stone distance: the map's corner, its size in metres, and the metres of a full byte.
const STONE_LOW: vec3<f32> = vec3<f32>(190.0, -80.0, 276.0);
const STONE_SIZE: vec3<f32> = vec3<f32>(64.0, 86.0, 28.0);
const STONE_SPAN_M: f32 = 7.96875;
const FAR_FROM_STONE_M: f32 = 9.0;
// The quay's lamps, their reach, and the map of what of them the stone lets through.
const LAMPS: array<vec3<f32>, 3> = array<vec3<f32>, 3>(
    vec3<f32>(219.25, 4.41, 270.0), vec3<f32>(244.84, 5.10, 268.0), vec3<f32>(192.85, 5.10, 268.0));
const LAMP_RANGE_M: f32 = 32.0;
const REACH_LOW: vec3<f32> = vec3<f32>(194.0, -14.0, 274.0);
const REACH_SIZE: vec3<f32> = vec3<f32>(56.0, 20.0, 18.0);
// Clear water's own colour.
const TEAL: vec3<f32> = vec3<f32>(0.058, 0.142, 0.136);
// The march's most steps, and the light that is left when it stops.
const MOST_STEPS: i32 = 420;
const OPAQUE: f32 = 0.012;
// The wind at the open edge before its gain, and how fast the great billows of the mist sink.
const EDGE_WIND: vec3<f32> = vec3<f32>(1.17, 0.0, -0.43);
const MIST_SINK_MPS: f32 = 8.5;
// The mist is gone so many half widths from its middle.
const MIST_REACH: f32 = 1.9;

// ---- Small helpers ------------------------------------------------------------------------------------------

fn hash1(n: i32) -> f32 {
    let state = bitcast<u32>(n) * 747796405u + 2891336453u;
    let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return f32((word >> 22u) ^ word) / 4294967296.0;
}

fn billow(at: vec3<f32>) -> vec4<f32> {
    return textureSampleLevel(billows, periodic, at, 0.0);
}

// The shreds tile's density over 8, squared, from weights of its channels.
fn shred(at: vec3<f32>, weights: vec4<f32>) -> f32 {
    return dot(textureSampleLevel(shreds, tiles, at, 0.0), weights);
}

fn dense(root: f32) -> f32 {
    return 8.0 * root * root;
}

fn wind() -> vec3<f32> {
    return EDGE_WIND * fall.amounts.w;
}

fn to_stone(p: vec3<f32>) -> f32 {
    let at = (p - STONE_LOW) / STONE_SIZE;
    if any(at < vec3<f32>(0.0)) || any(at > vec3<f32>(1.0)) {
        return FAR_FROM_STONE_M;
    }
    return textureSampleLevel(stone_distance, clamped, at, 0.0).r * STONE_SPAN_M;
}

// Water between a point and the sun, from the light grid; clear outside.
fn water_to_sun(p: vec3<f32>) -> f32 {
    let at = (p - GRID_LOW) / (GRID_CELL * vec3<f32>(GRID_CELLS));
    if any(at < vec3<f32>(0.0)) || any(at > vec3<f32>(1.0)) {
        return 0.0;
    }
    return textureSampleLevel(light_grid, clamped, at, 0.0).r;
}

// Which of the directional lights is the sun; their number where none is.
fn sun_light() -> u32 {
    for (var i = 0u; i < lights.n_directional_lights; i += 1u) {
        if is_the_sun(lights.directional_lights[i].color.rgb) {
            return i;
        }
    }
    return lights.n_directional_lights;
}

// The sun the city leaves at a point: one compared tap of Bevy's cascades.
fn sun_seen(p: vec3<f32>) -> f32 {
    let found = sun_light();
    if found == lights.n_directional_lights || (lights.directional_lights[found].flags & 1u) == 0u {
        return 1.0;
    }
    let sun = &lights.directional_lights[found];
    let world = p + fall.origin_dt.xyz + (*sun).shadow_depth_bias * (*sun).direction_to_light;
    let away = dot(p - fall.eye_time.xyz, fall.forward.xyz);
    var cascade = 0u;
    while cascade < (*sun).num_cascades && away >= (*sun).cascades[cascade].far_bound {
        cascade++;
    }
    if cascade >= (*sun).num_cascades {
        return 1.0;
    }
    let clip = (*sun).cascades[cascade].clip_from_world * vec4<f32>(world, 1.0);
    let ndc = clip.xyz / clip.w;
    if any(abs(ndc.xy) > vec2<f32>(1.0)) || ndc.z < 0.0 || ndc.z > 1.0 {
        return 1.0;
    }
    return textureSampleCompareLevel(sun_shadows, shadow_compare, ndc.xy * vec2<f32>(0.5, -0.5) + 0.5,
        (*sun).depth_texture_base_index + cascade, ndc.z);
}

// The quay's lamps at a point: a share of `fall.lamps`.
fn lamp_light(p: vec3<f32>) -> f32 {
    if fall.lamps.x <= 0.0 || p.y < REACH_LOW.y {
        return 0.0;
    }
    let at = (p - REACH_LOW) / REACH_SIZE;
    var free = vec4<f32>(1.0);
    if all(at >= vec3<f32>(0.0)) && all(at <= vec3<f32>(1.0)) {
        free = textureSampleLevel(lamp_reach, clamped, at, 0.0);
    }
    var sum = 0.0;
    for (var lamp = 0; lamp < 3; lamp++) {
        let way = p - LAMPS[lamp];
        let near2 = dot(way, way);
        let left = saturate(1.0 - pow(near2 / (LAMP_RANGE_M * LAMP_RANGE_M), 2.0));
        sum += free[lamp] * left * left / (near2 + 1.0);
    }
    return sum;
}

// Where a point stood a frame ago under `velocity`, as Bevy's prepass writes it.
fn motion_vector(p: vec3<f32>, velocity: vec3<f32>) -> vec2<f32> {
    let world = p + fall.origin_dt.xyz;
    let now = fall.clip_now * vec4<f32>(world, 1.0);
    let before = fall.clip_before * vec4<f32>(world - velocity * fall.origin_dt.w, 1.0);
    return (now.xy / now.w - before.xy / before.w) * vec2<f32>(0.5, -0.5);
}

fn ndc_depth(p: vec3<f32>) -> f32 {
    let clip = fall.clip_from_world * vec4<f32>(p + fall.origin_dt.xyz, 1.0);
    return clip.z / clip.w;
}

// The place of a depth sample from the city root.
fn place_at(ndc: vec2<f32>, depth: f32) -> vec3<f32> {
    let world = fall.world_from_clip * vec4<f32>(ndc, max(depth, 1.0e-7), 1.0);
    return world.xyz / world.w - fall.origin_dt.xyz;
}

// The light a picture without a tonemapper needs in the place of linear light.
fn for_the_picture(light: vec3<f32>) -> vec3<f32> {
    if fall.amounts.z > 0.5 {
        return steam_shown(light);
    }
    return light;
}

// ---- The water at a point ------------------------------------------------------------------------------------

// The stream of one fall about a point: the path table's row, and how the water whips there.
struct Stream {
    // Across and through the body and across and through the mist, from their centres.
    u: f32,
    w: f32,
    um: f32,
    wm: f32,
    row: PathRow,
    // Seconds under way on the clock: a feature of the water keeps it.
    tau: f32,
    slow_tau: f32,
    // When this water left the lip.
    born: f32,
    fallen: f32,
    velocity: vec3<f32>,
}

fn row_at(which: u32, y: f32) -> u32 {
    return which * ROWS + u32(clamp((TOP_Y_M - y) / ROW_M, 0.0, f32(ROWS - 2u)));
}

fn stream_at(which: u32, p: vec3<f32>) -> Stream {
    let time = fall.eye_time.w;
    let index = row_at(which, p.y);
    let above = path[index];
    let below = path[index + 1u];
    let share = fract((TOP_Y_M - p.y) / ROW_M);
    var here: Stream;
    here.row = PathRow(mix(above.ages, below.ages, share), above.body, mix(above.torn, below.torn, share),
        mix(above.mist, below.mist, share));
    let ages = here.row.ages;
    let sway = here.row.mist.z;
    let k = f32(which);
    here.fallen = here.row.mist.w;
    here.tau = ages.x - time;
    here.slow_tau = ages.y - time;
    here.born = time - ages.x;
    let e = here.born;
    let gust = sin(0.83 * e + 2.1 * k) * 0.55 + sin(0.37 * e + 1.3 + k) * 0.75 + 0.35 * sin(1.9 * e + k);
    here.u = p.x - ages.z - sway * 0.55 * gust;
    here.w = p.z - ages.w - 0.25 * sway * sin(0.61 * e + 4.0);
    let slow = 0.55 * sway * sin(0.23 * time - 0.021 * here.fallen + k)
        + 0.8 * sway * sin(0.11 * time - 0.012 * here.fallen + 2.0);
    here.um = p.x - here.row.torn.y - slow;
    here.wm = p.z - here.row.torn.z;
    let step_s = max(below.ages.x - above.ages.x, 1.0e-4);
    here.velocity = vec3<f32>(below.ages.z - above.ages.z, -ROW_M, below.ages.w - above.ages.w) / step_s;
    return here;
}

// The tile's density at a point that rides with the water. Each 64 m of fall take another cut of the tile, crossfaded
// over the last eighth, so nothing comes back at the same place.
fn plume(lod: f32, at: vec3<f32>, stage: f32, seed: i32, scale: f32) -> f32 {
    let q = at / (TILE * scale);
    let young = saturate(1.0 - stage);
    let old = saturate(stage - 1.0);
    let weights = vec4<f32>(young, 1.0 - young - old, old, 0.0);
    let cut = floor(q.z);
    let along = q.z - cut;
    let n = i32(cut) * 7 + seed;
    var root = dot(textureSampleLevel(plumes, tiles, vec3<f32>(q.x + hash1(n), q.y + hash1(n + 3), along), lod), weights);
    if along > 0.875 {
        let next = vec3<f32>(q.x + hash1(n + 7), q.y + hash1(n + 10), along);
        root = mix(root, dot(textureSampleLevel(plumes, tiles, next, lod), weights), (along - 0.875) * 8.0);
    }
    return dense(root);
}

// The plume tile on water that is `tau` seconds under way; the far reading takes over as the water speeds up.
fn riding(lod: f32, u: f32, w: f32, tau: f32, stage: f32, seed: i32, scale: f32, far: f32) -> f32 {
    if far >= 1.0 {
        return plume(lod, vec3<f32>(u, w, FAR_V * tau), stage, seed, scale);
    }
    let near = plume(lod, vec3<f32>(u, w, NEAR_V * tau), stage, seed + 5, scale);
    if far <= 0.0 {
        return near;
    }
    return mix(near, plume(lod, vec3<f32>(u, w, FAR_V * tau), stage, seed, scale), far);
}

fn hump(x: f32, middle: f32, width: f32) -> f32 {
    let q = (x - middle) / width;
    return exp(-q * q);
}

// How the flow is shared out across a fall's lip: the west one full, the east one in a few streams.
fn strands(which: u32, u: f32, spread: f32) -> f32 {
    if which == 0u {
        return 0.80 + 0.20 * sin(u * 0.9 + 1.0) * sin(u * 0.37);
    }
    return 1.30 * hump(u, -3.6, 2.2 * spread) + 0.60 * hump(u, 2.3, 1.2 * spread) + 0.28 * hump(u, 6.6, 0.8 * spread);
}

// Seconds after the lip at which this place of the lip turns white. Tongues of clear water hang between.
fn onset(which: u32, u: f32, tau: f32) -> f32 {
    let k = f32(which);
    let a = sin(1.05 * u + 1.9 * k + 1.1 * sin(0.23 * tau)) + 0.7 * sin(2.35 * u + 0.9 + 0.31 * tau + 2.0 * k)
        + 0.45 * sin(5.1 * u + 1.7 * sin(0.53 * tau) + k);
    return max(select(0.42 + 0.30 * a, 0.50 + 0.34 * a, which == 0u), 0.0);
}

// Where the water strikes stone and is thrown off: from here, southward along `east` metres east for each metre south,
// so fast, up to so fast upward, and how much. The basalt west of the lip stands up to 9 m before it, so the west
// fall's edge runs down it and sprays all along; at the piers the water only parts.
struct Jet {
    start: vec3<f32>,
    east: f32,
    out_mps: f32,
    up_mps: f32,
    strength: f32,
}

const JETS: array<Jet, 8> = array<Jet, 8>(
    Jet(vec3<f32>(199.1, -1.7, 282.1), 0.20, 3.2, 4.6, 1.2),
    Jet(vec3<f32>(199.7, -2.8, 283.9), 0.05, 3.2, 4.4, 1.2),
    Jet(vec3<f32>(200.5, -5.0, 285.9), 0.15, 3.6, 4.6, 1.3),
    Jet(vec3<f32>(201.0, -8.6, 288.0), 0.05, 3.2, 3.8, 1.1),
    Jet(vec3<f32>(200.9, -11.5, 289.3), 0.20, 2.8, 2.6, 0.6),
    Jet(vec3<f32>(218.1, -1.9, 282.0), -0.15, 2.6, 1.8, 0.45),
    Jet(vec3<f32>(225.9, -1.9, 282.0), 0.15, 2.6, 1.7, 0.40),
    Jet(vec3<f32>(245.1, -1.9, 282.0), -0.10, 2.6, 1.6, 0.35));
// A jet's spray is all drops after so long, starts this wide, and spreads sideways so fast.
const SPRAY_LIFE_S: f32 = 0.95;
const SPRAY_START_S: f32 = 0.07;
const SPRAY_ASIDE_MPS: f32 = 1.25;
const GRAVITY: f32 = 9.81;

// What the jets have thrown to a point: extinction a metre, and its velocity.
struct Spray {
    thrown: f32,
    velocity: vec3<f32>,
}

// White water thrown off the stone. A point of a jet is told by the way that leads to it: how long it flew and with
// what speed upward and aside it left. That speed is the same all along a drop's way, so a pattern in it lies in
// streaks along the flight, begins in the water, and thins into drops as the ways part.
fn spray_of(jet: Jet, k: f32, p: vec3<f32>, lod: f32) -> Spray {
    let along = normalize(vec2<f32>(jet.east, 1.0));
    let off = p - jet.start;
    let flown = dot(off.xz, along) / jet.out_mps;
    if flown < -SPRAY_START_S || flown > SPRAY_LIFE_S {
        return Spray(0.0, vec3<f32>(0.0));
    }
    let spread = max(flown, 0.0) + SPRAY_START_S;
    let up = (off.y + 0.5 * GRAVITY * flown * flown) / spread;
    let aside = (off.x * along.y - off.z * along.x) / spread;
    let left = flown - fall.eye_time.w;
    // It comes in surges, each on its way outward.
    let surge = 0.62 + 0.24 * sin(5.3 * left + 2.4 * k) + 0.20 * sin(2.1 * left + 1.7 * k + 0.8 * aside);
    let height = up / (jet.up_mps * surge);
    let across = aside / SPRAY_ASIDE_MPS;
    let inside = exp(-across * across) * smoothstep(-0.9, 0.1, height) * (1.0 - smoothstep(0.35, 1.15, height))
        * smoothstep(-SPRAY_START_S, 0.02, flown);
    if inside < 0.02 {
        return Spray(0.0, vec3<f32>(0.0));
    }
    let way = vec3<f32>(aside / 4.6 + 0.37 * k, up / 5.2 + 0.21 * k, left / 0.95);
    var streaks = dense(textureSampleLevel(shreds, tiles, way, lod).g);
    let fine = dense(textureSampleLevel(shreds, tiles, way * vec3<f32>(2.7, 2.7, 2.0) + 0.4, lod + 0.8).r);
    streaks = 0.5 * streaks + 0.5 * fine;
    let gone = flown / SPRAY_LIFE_S;
    let thrown = jet.strength * 5.0 * max(1.7 * streaks * inside - 0.12 - 1.3 * gone, 0.0) * (1.0 - smoothstep(0.55, 1.0, gone));
    let velocity = vec3<f32>(jet.out_mps * along.x + aside * along.y, up - GRAVITY * flown,
        jet.out_mps * along.y - aside * along.x);
    return Spray(thrown, velocity);
}

fn spray_at(p: vec3<f32>, lod: f32) -> Spray {
    var sum = Spray(0.0, vec3<f32>(0.0));
    if p.y < -20.0 || p.x > 249.0 {
        return sum;
    }
    for (var k = 0; k < 8; k++) {
        let one = spray_of(JETS[k], f32(k), p, lod);
        sum.thrown += one.thrown;
        sum.velocity += one.thrown * one.velocity;
    }
    sum.velocity /= max(sum.thrown, 1.0e-6);
    return sum;
}

// The thin water that clings to the rock below the strike and runs down it in long rags.
fn clinging(p: vec3<f32>) -> f32 {
    let down = smoothstep(4.0, 12.0, -p.y) * (1.0 - smoothstep(48.0, 78.0, -p.y));
    if down <= 0.0 || abs(p.x - 201.5) > 9.0 {
        return 0.0;
    }
    let near = to_stone(p);
    if near > 2.4 {
        return 0.0;
    }
    let time = fall.eye_time.w;
    let rag = dense(shred(vec3<f32>(p.x / 3.1, p.z / 3.1, (-p.y - 5.0 * time) / 13.0), vec4<f32>(0.3, 0.7, 0.0, 0.0)));
    return 0.34 * down * hump(p.x, 201.5, 5.0) * exp(-near / 0.7) * max(rag - 0.45, 0.0);
}

// How the fall ends: torn pieces, each at a depth of its own, that drift with the wind.
fn body_left(p: vec3<f32>, fallen: f32) -> f32 {
    if fallen < 130.0 {
        return 1.0;
    }
    let time = fall.eye_time.w;
    let drift = p - vec3<f32>(wind().x * time, -MIST_SINK_MPS * time, wind().z * time);
    let torn = billow(drift / vec3<f32>(41.0, 58.0, 41.0)).g - 0.48;
    return 1.0 - smoothstep(168.0, 226.0, fallen + 105.0 * torn);
}

// The great billows of one fall's mist: the wind owns them. `fine` is what its smaller billows add. It thins outward
// and is torn into rags on the way, so that it has no outline: it is gone before `MIST_REACH` half widths.
fn mist_of(here: Stream, p: vec3<f32>, broad: f32, fine: f32) -> f32 {
    let size = vec2<f32>(here.row.torn.w, here.row.mist.x);
    let out = length(vec2<f32>(here.um, here.wm) / size);
    if out >= MIST_REACH {
        return 0.0;
    }
    let n = 1.3 * (broad - 0.48) + fine;
    let r2 = out * out;
    let outer = smoothstep(0.35, MIST_REACH, out);
    let whole = (1.0 - smoothstep(0.05, 1.45, out - 1.3 * clamp(n, -0.6, 0.28))) * (1.0 - outer);
    let rags = smoothstep(-0.25 + 0.40 * outer, 0.35 + 0.40 * outer, n + 0.30 * (1.0 - outer));
    // Low down it dissolves in holes, and ends at many depths.
    let holes = saturate(0.55 + 2.2 * n + 0.45 * (1.0 - r2) - 0.75 * smoothstep(110.0, 270.0, here.fallen));
    let end = 1.0 - smoothstep(172.0, 244.0, here.fallen + 150.0 * n);
    // The wall behind and the march's box never cut it.
    let clear_of_the_box = smoothstep(BOX_LOW.z, BOX_LOW.z + 5.0, p.z) * smoothstep(BOX_LOW.x, BOX_LOW.x + 8.0, p.x);
    return here.row.mist.y * whole * mix(1.0, rags, 0.25 + 0.75 * outer) * holes * end * clear_of_the_box * 1.9
        * fall.amounts.x;
}

fn broad_billow(p: vec3<f32>) -> f32 {
    let time = fall.eye_time.w;
    let at = p - vec3<f32>(wind().x * time, -MIST_SINK_MPS * time, wind().z * time);
    return dot(billow(at / vec3<f32>(95.0, 150.0, 95.0)).rg, vec2<f32>(0.5));
}

fn has_mist(here: Stream) -> bool {
    return here.row.mist.y > 1.0e-5;
}

fn has_body(here: Stream) -> bool {
    return here.row.body.z > 1.0e-4 && abs(here.u) < here.row.body.x * 1.45 + 1.0
        && abs(here.w) < here.row.body.y * 1.7 + 0.8;
}

fn is_near(here: Stream) -> bool {
    return abs(here.u) <= here.row.body.x * 1.45 + 12.0 || abs(here.um) <= MIST_REACH * here.row.torn.w + 2.0;
}

// The outline of the body: dense plumes reach out, thin places draw in. 1 inside.
fn outline(here: Stream, d1: f32, great: f32) -> f32 {
    // Seen from the side the column swells and thins with its great plumes.
    let deep = here.row.body.y * (0.66 + 0.44 * min(great, 1.9));
    let across = here.u / here.row.body.x;
    let through = here.w / deep;
    let r = sqrt(across * across * across * across + through * through);
    return 1.0 - smoothstep(0.45, 1.15,
        r - (0.24 + 0.04 * here.row.mist.z) * (min(d1, 1.9) - 0.9) - 0.17 * (min(great, 1.9) - 1.0));
}

fn surge(which: u32, born: f32) -> f32 {
    return 1.0 + 0.35 * sin(1.7 * born + 5.0 * f32(which)) * sin(0.61 * born + 1.0) + 0.2 * sin(4.1 * born);
}

// Below the lip the torn water stands close, where the sheet wears out before it: gaps open further down.
fn closed_early(fallen: f32) -> f32 {
    return 0.55 * (1.0 - smoothstep(3.0, 13.0, fallen));
}

fn whiteness(which: u32, here: Stream) -> f32 {
    let turns = onset(which, here.u * HALF_WIDTH_M / here.row.body.x, here.tau);
    return smoothstep(-0.10, 0.50, here.row.ages.x - turns);
}

fn supply_of(which: u32, here: Stream) -> f32 {
    return strands(which, here.u * (HALF_WIDTH_M * 0.9 / here.row.body.x),
        1.0 + 0.9 * smoothstep(20.0, 150.0, here.fallen));
}

fn great_plumes(which: u32, here: Stream, lod: f32, far: f32) -> f32 {
    return riding(max(lod, 1.0), here.u + 3.1, here.w, here.tau, 0.25, 71 + 50 * i32(which), 2.1, far);
}

// Extinction a metre of body and mist together, without what only an eye near by sees: for the light.
fn coarse_matter(p: vec3<f32>, lod: f32) -> f32 {
    if p.y > -0.6 || p.y < BOX_LOW.y {
        return 0.0;
    }
    var sum = clinging(p);
    for (var which = 0u; which < FALLS; which++) {
        let here = stream_at(which, p);
        if !is_near(here) {
            continue;
        }
        if has_body(here) {
            let far = smoothstep(10.0, 34.0, here.fallen);
            let d1 = riding(lod, here.u, here.w, here.tau, here.row.body.w, 11 + 50 * i32(which), 1.0, far);
            let great = great_plumes(which, here, lod, far);
            let folds = 1.0 - 0.65 * smoothstep(60.0, 190.0, here.fallen);
            let cut = here.row.torn.x;
            let left = max((0.68 * d1 + 0.32) * surge(which, here.born) - 0.80 * cut
                - 0.55 * folds * (1.0 - min(great, 1.7)) + 0.6 * closed_early(here.fallen), 0.0);
            sum += here.row.body.z * supply_of(which, here) * outline(here, d1, great) * whiteness(which, here) * 1.25
                * left / (1.15 - 0.55 * cut) * body_left(p, here.fallen) * fall.amounts.y;
        }
        if has_mist(here) {
            sum += mist_of(here, p, broad_billow(p), 0.0);
        }
    }
    return sum;
}

// What the torn water near the camera needs to know of the stream it is cut from.
struct Torn {
    at: vec2<f32>,
    tau: f32,
    age: f32,
    supply: f32,
    fallen: f32,
    share: f32,
    heavy: f32,
}

// The water at a point: extinction a metre by kind, how crowded the body is, how open its crowns are, and its speed.
struct Matter {
    body: f32,
    mist: f32,
    thrown: f32,
    crowd: f32,
    crown: f32,
    fallen: f32,
    velocity: vec3<f32>,
    thrown_velocity: vec3<f32>,
    torn: Torn,
}

// Fine shreds and drops eat the rims of the plumes; the thick heart keeps whole. Long down the fall.
// x: how rough the water is here, y: how much of the roughness a pixel still shows.
fn roughness(here: Stream, d1: f32, foot: f32) -> vec2<f32> {
    if foot >= 0.35 {
        return vec2<f32>(1.0, 0.0);
    }
    let stage = 0.5 + 0.5 * here.row.body.w;
    let weights = vec4<f32>(saturate(1.0 - stage), 1.0 - abs(stage - 1.0), saturate(stage - 1.0), 0.0);
    let s = FAR_V * here.tau;
    let f1 = shred(vec3<f32>(here.u / 3.7 + 0.31 * d1, here.w / 3.7, s / 9.4), weights);
    var fine = dense(f1);
    let keep = 1.0 - smoothstep(0.12, 0.35, foot);
    if foot < 0.14 {
        let lost = smoothstep(0.07, 0.14, foot);
        let at = vec3<f32>(here.w / 1.3 + 0.2, here.u / 1.3 + 0.1 * d1, s / 4.1 + 0.2 * d1);
        let f2 = shred(at, vec4<f32>(0.4, 0.6, 0.0, 0.0));
        fine = 0.55 * fine + 0.45 * mix(dense(f2), 1.0, lost);
        if foot < 0.07 {
            let grain = vec3<f32>(here.u / 0.47 + 0.3 * f1, here.w / 0.47, s / 1.3 + 0.3 * f2);
            fine += 0.34 * (dense(shred(grain, vec4<f32>(0.6, 0.4, 0.0, 0.0))) - 1.0) * (1.0 - smoothstep(0.035, 0.07, foot));
        }
    }
    return vec2<f32>(1.0 + keep * (clamp(fine, 0.0, 3.0) - 1.0), keep);
}

// The mips of the plume tile a footprint asks for.
fn plume_lod(foot: f32) -> f32 {
    return clamp(log2(max(foot, 0.01) / 0.14), 0.0, 3.0);
}

fn matter_at(p: vec3<f32>, seen: f32, sharp: f32) -> Matter {
    var found: Matter;
    let spray = spray_at(p, clamp(log2(max(seen, 0.01) / 0.05), 0.0, 4.0));
    found.velocity = spray.velocity;
    found.thrown_velocity = spray.velocity;
    found.thrown = spray.thrown * fall.amounts.y;
    if p.y <= -0.6 && p.y >= BOX_LOW.y {
        found.thrown += clinging(p) * fall.amounts.y;
        for (var which = 0u; which < FALLS; which++) {
            let here = stream_at(which, p);
            if is_near(here) {
                add_stream(&found, which, here, p, seen, sharp);
            }
        }
    }
    found.crown /= found.body + 1.0e-6;
    found.mist += found.thrown;
    return found;
}

fn add_stream(found: ptr<function, Matter>, which: u32, here: Stream, p: vec3<f32>, seen: f32, sharp: f32) {
    if has_body(here) {
        add_body(found, which, here, p, seen, sharp);
    }
    if !has_mist(here) {
        return;
    }
    let time = fall.eye_time.w;
    let broad = broad_billow(p);
    let at = p - vec3<f32>(wind().x * time, -1.35 * MIST_SINK_MPS * time, wind().z * time);
    let small = dot(billow(vec3<f32>(at.x / 37.0 + 0.3 * broad, at.y / 66.0, at.z / 37.0)).ga, vec2<f32>(0.5));
    let wisps = plume(select(3.0, 1.0, seen < 0.5),
        vec3<f32>(here.um * 0.7, here.wm * 0.7, FAR_V * (here.row.ages.y * 1.35 - time)), 1.7, 77 + i32(which), 1.7);
    (*found).mist += mist_of(here, p, broad, 1.1 * (small - 0.48) + 0.30 * (wisps - 1.0));
}

fn add_body(found: ptr<function, Matter>, which: u32, here: Stream, p: vec3<f32>, seen: f32, sharp: f32) {
    let seed = 50 * i32(which);
    let far = smoothstep(10.0, 34.0, here.fallen);
    let down = -here.velocity.y;
    // Slow water near the lip squeezes the tile along the fall: read it as coarsely as the squeezed cells ask.
    let squeeze = max(mix(NEAR_V, FAR_V, far) / down, 1.0);
    let lod = plume_lod(seen * pow(squeeze, 0.85));
    let stage = here.row.body.w;
    let share = supply_of(which, here);
    let white = whiteness(which, here);
    let d1 = riding(lod, here.u, here.w, here.tau, stage, 11 + seed, 1.0, far);
    let d2 = riding(lod, -here.u, here.w, here.slow_tau, min(stage + 0.35, 2.0), 31 + seed, 0.62, far);
    let great = great_plumes(which, here, lod, far);
    let folds = 1.0 - 0.65 * smoothstep(60.0, 190.0, here.fallen);
    let edge = outline(here, d1, great) * body_left(p, here.fallen);
    let cut = here.row.torn.x;
    let level = (0.68 * d1 + 0.32 * d2) * surge(which, here.born)
        - cut * (1.0 - 0.16 * lod) - 0.55 * folds * (1.0 - min(great, 1.7)) + 0.6 * closed_early(here.fallen);
    var left = white * max(level, 0.0) / (1.15 - 0.55 * cut);
    if edge > (*found).torn.share {
        let supply = saturate((level + 0.55) / 1.3) * 1.55 * min(share, 1.15) * edge * (0.50 + 0.50 * white);
        (*found).torn = Torn(vec2<f32>(here.u, here.w), here.tau, here.row.ages.x, supply * fall.amounts.y, here.fallen,
            edge, left * share);
        (*found).velocity = here.velocity;
        (*found).fallen = here.fallen;
    }
    // The shreds are finer across than along: they bear more.
    let rough = roughness(here, d1, max(sharp, 0.5 * seen) * pow(squeeze, 0.25));
    left = max(left * (1.0 + saturate(1.75 - 0.20 * left) * (rough.x - 1.0)) - 0.10 * rough.y, 0.0);
    let crowd = here.row.body.z * share * edge * fall.amounts.y;
    let body = crowd * left * 1.25;
    (*found).crown += body * saturate(-0.20 + 0.15 * d1 + 0.10 * d2 + 0.50 * min(rough.x, 1.6)
        + 0.30 * folds * (min(great, 1.6) - 0.75));
    (*found).body += body;
    (*found).crowd += crowd;
}

// ---- Torn water near the camera -------------------------------------------------------------------------------

// Metres to the nearest sheet, and to the rim of its hole.
fn web_metres(at: vec3<f32>) -> vec2<f32> {
    return (textureSampleLevel(web, tiles, at, 0.0).rg * 2.0 - 1.0) * WEB_SPAN_M;
}

// Metres to the torn water (x, negative inside), and 1 on a thin sheet, 0 on a rope or drop (y).
// A supply of 0 is empty air, 1 the usual, 2 heavy: more water, smaller holes, thicker ropes.
fn web_shape(torn: Torn, v: f32) -> vec2<f32> {
    let u = torn.at.x;
    let w = torn.at.y;
    let more = torn.supply - 1.0;
    let s = v * torn.tau;
    let bend = 0.9 * sin(s / 13.7 + 0.21 * u) + 0.5 * sin(s / 5.3 + 1.0);
    let large = web_metres(vec3<f32>((u + bend) / 3.0, (w + 0.6 * bend) / 3.0, s / 6.0));
    let hole = large.y + 0.20 - 0.30 * smoothstep(0.0, 0.9, torn.age) + 0.09 * more;
    // Beads out of step: no rows across the fall.
    let odd = 4.0 * sin(2.1 * u + 1.3 * w) + 3.0 * sin(3.7 * u - 0.9 * s) + 2.5 * sin(5.3 * w + 0.6 * s);
    let bead = 0.70 + 0.62 * sin(6.0 * s + 17.0 * large.x + 13.0 * large.y + odd) * sin(3.7 * s + 9.0 * u - 0.7 * odd)
        * smoothstep(0.3, 1.8, torn.age);
    let rope = length(vec2<f32>(large.x, hole)) - (0.018 + 0.025 * torn.supply) * bead;
    let sheet = max(abs(large.x) - 0.006 - 0.010 * torn.supply, -hole);
    var found = vec2<f32>(min(rope, sheet), select(0.0, 1.0, sheet < rope));
    // The same again a third the size, elsewhere and turned: strings between the ropes.
    let k = 1.07 / 3.0;
    let small = web_metres(vec3<f32>((w + 0.5 * bend) / 1.07 + 0.3, (u - 0.3 * bend) / 1.07, s / 2.45 + 0.37)) * k;
    let gap = small.y + 0.012 - 0.05 * smoothstep(0.0, 0.7, torn.age) + 0.035 * more;
    let string = length(vec2<f32>(small.x, gap)) - (0.007 + 0.011 * torn.supply)
        * (0.7 + 0.8 * sin(17.0 * s + 40.0 * small.x + 60.0 * gap + 1.7 * odd) * smoothstep(0.3, 1.4, torn.age));
    let skin = max(abs(small.x) - 0.003 - 0.004 * torn.supply, -gap);
    if min(string, skin) < found.x {
        found = vec2<f32>(min(string, skin), select(0.0, 1.0, skin < string));
    }
    found.x += 0.16 * saturate(0.45 - torn.supply);
    return found;
}

// The web with its two stretches: beyond some 30 m the water is so fast that a longer tile must carry it.
fn web_at(torn: Torn) -> vec2<f32> {
    let k = smoothstep(16.0, 34.0, torn.fallen);
    if k <= 0.0 {
        return web_shape(torn, WEB_V);
    }
    if k >= 1.0 {
        return web_shape(torn, 2.0 * WEB_V);
    }
    let near = web_shape(torn, WEB_V) + vec2<f32>(0.12 * k * k, 0.0);
    let far = web_shape(torn, 2.0 * WEB_V) + vec2<f32>(0.12 * (1.0 - k) * (1.0 - k), 0.0);
    return select(far, near, near.x < far.x);
}

// The torn water a step of (across, through, seconds of fall) away.
fn web_beside(torn: Torn, step: vec3<f32>) -> f32 {
    var beside = torn;
    beside.at += step.xy;
    beside.tau += step.z;
    return web_at(beside).x;
}

// The grain of the drops too fine to have an edge.
fn veil_grain(at: vec3<f32>, cell: f32) -> f32 {
    let g1 = shred(at / vec3<f32>(1.9, 1.9, 3.6), vec4<f32>(0.3, 0.7, 0.0, 0.0));
    var g2 = 0.354;
    if cell < 0.03 {
        g2 = shred(vec3<f32>(at.y / 0.53 + 0.4 * g1, at.x / 0.53, at.z / 1.15 + 0.3 * g1), vec4<f32>(0.5, 0.5, 0.0, 0.0));
    }
    return min(dense(1.0) * (0.5 * g1 * g1 + 0.5 * g2 * g2), 3.0);
}

// ---- The light grid --------------------------------------------------------------------------------------------

fn cell_middle(cell: vec3<u32>) -> vec3<f32> {
    return GRID_LOW + (vec3<f32>(cell) + 0.5) * GRID_CELL;
}

// First pass: how much water stands in each cell.
@compute @workgroup_size(4, 4, 4)
fn fill_matter(@builtin(global_invocation_id) cell: vec3<u32>) {
    if any(vec3<i32>(cell) >= GRID_CELLS) {
        return;
    }
    textureStore(matter_out, cell, vec4<f32>(coarse_matter(cell_middle(cell), 1.8), 0.0, 0.0, 0.0));
}

fn matter_in_grid(p: vec3<f32>) -> f32 {
    let at = (p - GRID_LOW) / (GRID_CELL * vec3<f32>(GRID_CELLS));
    if any(at < vec3<f32>(0.0)) || any(at > vec3<f32>(1.0)) {
        return 0.0;
    }
    return textureSampleLevel(matter_grid, clamped, at, 0.0).r;
}

// The water in a cell or in one beside it: the march strides over everything else.
fn is_occupied(cell: vec3<i32>) -> f32 {
    for (var z = -1; z <= 1; z++) {
        for (var y = -1; y <= 1; y++) {
            for (var x = -1; x <= 1; x++) {
                let beside = clamp(cell + vec3<i32>(x, y, z), vec3<i32>(0), GRID_CELLS - 1);
                if textureLoad(matter_grid, beside, 0).r > 1.0e-4 {
                    return 1.0;
                }
            }
        }
    }
    return 0.0;
}

// Second pass: how much water lies between a cell and the sun, and whether the march must look into it.
@compute @workgroup_size(4, 4, 4)
fn fill_light(@builtin(global_invocation_id) cell: vec3<u32>) {
    if any(vec3<i32>(cell) >= GRID_CELLS) {
        return;
    }
    let p = cell_middle(cell);
    var thick = 0.0;
    for (var i = 0; i < 16; i++) {
        thick += 1.6 * matter_in_grid(p + fall.to_sun.xyz * (0.9 + 1.6 * f32(i)));
    }
    // The splashes above the lip stand in no cell of the body.
    let splashes = p.y > -20.0 && p.y < 4.0 && p.x < 250.0 && p.z > 279.0 && p.z < 293.0;
    textureStore(light_out, cell, vec4<f32>(thick, max(is_occupied(vec3<i32>(cell)), f32(splashes)), 0.0, 0.0));
}

// ---- The march ------------------------------------------------------------------------------------------------

// What one texel gathers on its way.
struct Gathered {
    light: vec3<f32>,
    trans: f32,
    // Weighed by what each step adds: distance and velocity.
    away: f32,
    velocity: vec3<f32>,
}

struct View {
    eye: vec3<f32>,
    direction: vec3<f32>,
    // How the light goes on from the sun toward the eye: sharp, soft, and halfway between the two.
    sharp: f32,
    soft: f32,
    halfway: vec3<f32>,
    jitter: f32,
    pixel: f32,
}

fn phase(cosine: f32, g: f32) -> f32 {
    return (1.0 - g * g) / (4.0 * PI * pow(1.0 + g * g - 2.0 * g * cosine, 1.5));
}

fn view_along(direction: vec3<f32>, jitter: f32, pixel: f32) -> View {
    let cosine = dot(direction, fall.to_sun.xyz);
    return View(fall.eye_time.xyz, direction, 0.55 * phase(cosine, 0.80) + 0.45 * phase(cosine, 0.1),
        0.5 * phase(cosine, 0.45) + 0.5 * phase(cosine, 0.0), normalize(fall.to_sun.xyz - direction), jitter, pixel);
}

// Where the ray runs through the box, up to `end`.
fn box_span(view: View, end: f32) -> vec2<f32> {
    let safe = select(view.direction, vec3<f32>(1.0e-7), abs(view.direction) < vec3<f32>(1.0e-7));
    let a = (BOX_LOW - view.eye) / safe;
    let b = (BOX_HIGH - view.eye) / safe;
    let low = min(a, b);
    let high = max(a, b);
    return vec2<f32>(max(max(low.x, low.y), max(low.z, 0.3)), min(min(high.x, high.y), min(high.z, end)));
}

fn cell_is_occupied(p: vec3<f32>) -> bool {
    let cell = vec3<i32>(floor((p - GRID_LOW) / GRID_CELL));
    if any(cell < vec3<i32>(0)) || any(cell >= GRID_CELLS) {
        return false;
    }
    return textureLoad(light_grid, cell, 0).g > 0.5;
}

// The surface of torn water: its own normal, its own small shadows, a glint, and the clear green of a young sheet.
fn surface_light(view: View, p: vec3<f32>, matter: Matter, shape: vec2<f32>, close: f32, cell: f32, shaded: vec2<f32>,
    lamp: f32) -> vec3<f32> {
    let torn = matter.torn;
    let to_sun = fall.to_sun.xyz;
    let is_thin = shape.y > 0.5;
    let e = max(0.8 * cell, 0.01);
    let pull = 1.0 / max(-matter.velocity.y, 3.0);
    var normal = vec3<f32>(web_beside(torn, vec3<f32>(e, 0.0, 0.0)) - shape.x,
        shape.x - web_beside(torn, vec3<f32>(0.0, 0.0, e * pull)),
        web_beside(torn, vec3<f32>(0.0, e, 0.0)) - shape.x);
    normal /= max(length(normal), 1.0e-6);
    if is_thin && dot(normal, view.direction) > 0.0 {
        normal = -normal;
    }
    var block = 1.0;
    for (var r = 0.07; r < 0.6; r *= 2.7) {
        let gap = web_beside(torn, vec3<f32>(to_sun.x * r, to_sun.z * r, -to_sun.y * r * pull)) + 0.10 * (1.0 - close);
        block *= 1.0 - 0.62 * saturate(0.5 - gap / (0.12 * r + 0.012));
    }
    var open = 1.0;
    for (var r = 0.10; r < 0.4; r *= 3.2) {
        let gap = web_beside(torn, vec3<f32>(normal.x * r, normal.z * r, -normal.y * r * pull));
        open *= 1.0 - 0.55 * saturate(0.75 - gap / (0.6 * r));
    }
    let deep = shaded.x;
    let sun = fall.sun.rgb * shaded.y;
    let mu = dot(normal, to_sun);
    let young = 1.0 - smoothstep(0.25, 1.1, torn.age);
    let milk = 1.0 - select(0.26, 0.58, is_thin) * young;
    let inner = 0.35 + 0.65 * exp(-0.45 * matter.crowd * min(torn.supply, 1.5));
    let shine = pow(max(dot(normal, view.halfway), 0.0), 90.0);
    let rim = 0.03 + 0.97 * pow(1.0 - saturate(abs(dot(normal, view.direction))), 5.0);
    let from_sun = milk * 0.37 * (saturate(0.25 + 0.75 * mu) * block * (0.25 + 0.75 * deep)
        + select(0.16, 0.32, is_thin) * saturate(0.3 - mu) * deep + 0.05) + block * deep * shine * 1.1;
    let from_above = milk * 0.80 * (0.55 + 0.45 * normal.y) * open * inner + 0.35 * rim * saturate(0.5 + normal.y);
    let from_level = milk * 0.37 * open * inner + 0.35 * rim;
    let from_below = milk * 0.12 * (0.55 - 0.45 * normal.y) * open;
    let clear = TEAL * (1.0 - milk) * (sun * 0.45 * (0.25 + 0.75 * deep) * (0.35 + 0.65 * saturate(-mu))
        + (fall.zenith.rgb + fall.horizon.rgb) * 0.9 * (0.4 + 0.6 * open));
    return sun * from_sun + fall.zenith.rgb * from_above + fall.horizon.rgb * from_level + fall.nadir.rgb * from_below
        + clear + fall.lamps.rgb * lamp * 0.27 * (0.45 + 0.55 * open);
}

// Droplets scatter without loss: the first bounce is sharp, the later ones fill the inside. The folds turn blue as
// the fall goes on, so that white water stays readable before white cloud.
fn droplet_light(view: View, matter: Matter, thick: f32, sun_share: f32, lamp: f32) -> vec3<f32> {
    let lit = 0.62 * (view.sharp * exp(-thick) + view.soft * 0.95 * exp(-0.45 * thick)
        + 0.0756 * exp(-0.22 * thick) + 0.0334 * exp(-0.08 * thick));
    let relief = (matter.body * (0.26 + 1.15 * matter.crown) + 0.85 * matter.mist) / max(matter.body + matter.mist, 1.0e-6);
    let hollow = exp(-0.8 * matter.crowd - 0.9 * matter.body);
    let fold = 0.45 + 0.55 * relief;
    let depth = smoothstep(25.0, 150.0, matter.fallen);
    let shade = saturate(0.55 * (1.0 - relief) + 0.45 * (1.0 - exp(-0.35 * thick)));
    let blue = mix(vec3<f32>(1.0), vec3<f32>(0.60, 0.78, 1.0), depth * shade);
    let sky = fall.mist.rgb * (0.48 + 0.52 * hollow);
    return fall.sun.rgb * sun_share * relief * lit * mix(vec3<f32>(1.0), blue, 0.6) + sky * fold * blue
        + fall.lamps.rgb * lamp * 0.24 * (0.35 + 0.65 * exp(-0.5 * matter.body));
}

fn velocity_of(matter: Matter, solid: f32) -> vec3<f32> {
    let billows_mist = max(matter.mist - matter.thrown, 0.0);
    let falling = matter.body + solid;
    let drift = vec3<f32>(wind().x, -MIST_SINK_MPS, wind().z);
    return (matter.velocity * falling + matter.thrown_velocity * min(matter.thrown, matter.mist) + drift * billows_mist)
        / max(falling + matter.mist, 1.0e-6);
}

fn march_water(view: View, span: vec2<f32>, end: f32) -> Gathered {
    var found = Gathered(vec3<f32>(0.0), 1.0, 0.0, vec3<f32>(0.0));
    let to_sun = fall.to_sun.xyz;
    let j = view.jitter;
    var s = span.x + select(0.35, 1.4, span.x * view.pixel > 0.05) * j;
    for (var i = 0; i < MOST_STEPS && s < span.y && found.trans > OPAQUE; i++) {
        let down = view.eye.y + view.direction.y * s;
        let cell = s * view.pixel;
        let close = 1.0 - smoothstep(0.050, 0.088, cell);
        // Short steps where the slab is thin.
        var ds = min(clamp(0.006 * s, 0.14, 1.1), 0.16 + 0.05 * max(-down, 0.0));
        var q = s + ds * j;
        if close > 0.0 {
            ds = min(ds, 0.30);
            q = s;
        }
        let p = view.eye + view.direction * q;
        if !cell_is_occupied(p) {
            s += max(select(0.5, 1.4, close <= 0.0), ds);
            continue;
        }
        let seen = select(cell, max(q * view.pixel, 0.45 * ds) * (0.75 + 0.5 * j), close <= 0.0);
        var matter = matter_at(p, seen, q * view.pixel);
        var solid = 0.0;
        var shape = vec2<f32>(9.0, 0.0);
        if close > 0.0 {
            let torn = matter.torn;
            if torn.share > 0.02 && torn.supply > 0.03 {
                shape = web_at(torn);
                let gap = shape.x + 0.10 * (1.0 - close);
                let soft = max(0.75 * cell, 0.0035);
                matter.body *= 1.0 - close * (0.80 - 0.55 * smoothstep(0.9, 2.6, torn.heavy));
                // Between the torn pieces hangs what is too fine to have an edge: a veil of drops with a grain.
                matter.body += close * VEIL * matter.crowd * smoothstep(0.15, 0.95, torn.age)
                    * veil_grain(vec3<f32>(torn.at, WEB_V * torn.tau), cell);
                if gap < soft {
                    solid = saturate(0.5 - 0.5 * gap / soft) * select(60.0, 26.0, shape.y > 0.5)
                        * (0.55 + 0.45 * saturate(torn.age));
                }
                ds = min(ds, max(max(0.55 * gap, 0.6 * cell), 0.006));
            }
        }
        // Mist thins out against stone instead of ending on it.
        matter.mist *= smoothstep(0.0, 0.9, end - q);
        let extinction = matter.body + matter.mist + solid;
        if solid == 0.0 && matter.body == 0.0 && matter.crowd == 0.0 && close <= 0.0 {
            // Mist alone is smooth: longer steps.
            ds *= 2.0;
        }
        if extinction < 1.0e-5 {
            s += ds * select(2.2, 1.0, matter.crowd > 0.0 || close > 0.0);
            continue;
        }
        // What stands between this point and the sun: two near looks at the plumes themselves, then the light grid.
        var near_by = 0.0;
        var thick = water_to_sun(p) + 0.6 * matter.body;
        if found.trans > 0.12 && matter.body > 0.0 {
            near_by = 1.8 * coarse_matter(p + to_sun * (1.1 + 0.3 * j), 1.0)
                + 2.4 * coarse_matter(p + to_sun * (3.0 + 0.8 * j), 1.8);
            thick = near_by + water_to_sun(p + 4.0 * to_sun) + 0.5 * matter.body;
        }
        let sun_share = sun_seen(p);
        let lamp = lamp_light(p);
        let absorbed = 1.0 - exp(-extinction * ds);
        let gain = found.trans * absorbed;
        let part = solid / extinction;
        if part > 0.0 {
            let deep = exp(-0.55 * water_to_sun(p + 1.2 * to_sun) - 0.5 * near_by);
            found.light += gain * part
                * surface_light(view, p, matter, shape, close, cell, vec2<f32>(deep, sun_share), lamp);
        }
        if part < 1.0 {
            found.light += gain * (1.0 - part) * droplet_light(view, matter, thick, sun_share, lamp);
        }
        found.away += gain * q;
        found.velocity += gain * velocity_of(matter, solid);
        found.trans *= 1.0 - absorbed;
        s += ds;
    }
    return found;
}

// A texel of the low-resolution targets.
struct Marched {
    // The fall's light, with the clouds before it over it, and what passes through the fall.
    @location(0) light: vec4<f32>,
    // Its motion vector, the depth of the water it shows, and how much of the texel it covers.
    @location(1) motion: vec4<f32>,
    // How far the ray ran to the surface behind.
    @location(2) surface: f32,
}

// Clouds and steam between the camera and the fall.
@if(CLOUD_SEA)
fn weather_before(ray: Ray, away: f32, texel: vec2<u32>) -> vec4<f32> {
    let clouds = cloud_sea(ray, away, sea_jitter(texel), texel_angle(fall.picture.y / fall.picture.z));
    return over(steam_along(ray, away, weather.origin_time.w, 0.5), clouds);
}
@else
fn weather_before(ray: Ray, away: f32, texel: vec2<u32>) -> vec4<f32> {
    let clouds = clouds_along(ray, away, tile_jitter(texel));
    return over(steam_along(ray, away, weather.origin_time.w, 0.5), clouds);
}

// Interleaved gradient noise; every further frame starts a golden share of a step later.
fn march_jitter(texel: vec2<u32>) -> f32 {
    let wave = fract(52.9829189 * fract(dot(vec2<f32>(texel), vec2<f32>(0.06711056, 0.00583715))));
    return fract(wave + fall.to_sun.w);
}

@fragment
fn march_fall(@builtin(position) position: vec4<f32>) -> Marched {
    let texel = vec2<u32>(position.xy);
    let full_size = textureDimensions(depth_texture);
    let scale = u32(fall.picture.z);
    let full = min(texel * scale + vec2<u32>(fall.pick.xy), full_size - vec2<u32>(1u));
    let ndc = pixel_ndc(full, full_size);
    let depth = textureLoad(depth_texture, vec2<i32>(full), 0);
    let eye = fall.eye_time.xyz;
    // Any depth lies on the pixel's ray.
    let direction = normalize(place_at(ndc, 0.01) - eye);
    var end = NO_SURFACE;
    if depth > 0.0 {
        end = length(place_at(ndc, depth) - eye);
    }
    var out = Marched(CLEAR, vec4<f32>(0.0), end);
    let view = view_along(direction, march_jitter(texel), fall.picture.w * fall.picture.z);
    let span = box_span(view, end);
    if span.x >= span.y {
        return out;
    }
    let found = march_water(view, span, end);
    let covered = 1.0 - found.trans;
    if covered < 0.002 {
        return out;
    }
    let away = found.away / covered;
    let place = eye + direction * away;
    let before = weather_before(Ray(vec3<f32>(0.0), eye, direction), away, texel);
    let light = for_the_picture(found.light / covered) * covered;
    // With C the picture so far, clouds and all: L1 + T1 * (F + T * (C - L1) / T1) = L1 * (1 - T) + T1 * F + T * C.
    out.light = vec4<f32>(before.rgb * covered + before.a * light, found.trans);
    out.motion = vec4<f32>(motion_vector(place, found.velocity / covered), ndc_depth(place), covered * before.a);
    return out;
}
