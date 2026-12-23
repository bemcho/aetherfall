// What the real waterfall draws at the picture's own size (home/art/waterfall.rs):
// - `soak`: the stone beside the fall turns dark and wet, with a few runs of water on it. Before the weather.
// - `upsample`: the marched water over the picture, clouds and all, and its motion vectors for TAA.
// - `hold_depth`: the depth of that water into the copy of the depth that TAA reads.
// - `drop_corner` and `drop_light`: loose drops near the camera, each a short streak.
// Every pass blends colour = light + picture * transmittance. MOTION adds the motion vectors' target.

import super::home_weather::{depth_texture, billows, periodic, pixel_ndc, NO_SURFACE};
import super::home_waterfall::{
    fall, path, JETS, TOP_Y_M, ROW_M, ROWS, TEAL, place_at, to_stone, water_to_sun, sun_seen, lamp_light,
    web_metres, motion_vector, for_the_picture, hash1, row_at,
};

@group(0) @binding(23) var marched_light: texture_2d<f32>;
@group(0) @binding(24) var marched_motion: texture_2d<f32>;
@group(0) @binding(25) var marched_surface: texture_2d<f32>;

struct Painted {
    // Light, and what of the picture stays.
    @location(0) light: vec4<f32>,
    // A motion vector, and 1 where it takes the picture's own place.
    @if(MOTION)
    @location(1) motion: vec4<f32>,
}

@if(MOTION)
fn painted(light: vec4<f32>, motion: vec2<f32>, takes_over: bool) -> Painted {
    return Painted(light, vec4<f32>(motion, 0.0, select(0.0, 1.0, takes_over)));
}
@else
fn painted(light: vec4<f32>, motion: vec2<f32>, takes_over: bool) -> Painted {
    return Painted(light);
}

// ---- Wet stone ---------------------------------------------------------------------------------------------------

// Where the stone can be wet, from the city root.
const WET_LOW: vec3<f32> = vec3<f32>(184.0, -92.0, 262.0);
const WET_HIGH: vec3<f32> = vec3<f32>(256.0, 2.5, 304.0);
// The sun's share of the light on stone by day, for the fall's shadow on it.
const SUN_ON_STONE: f32 = 0.65;

fn stone_at(pixel: vec2<i32>, size: vec2<u32>) -> vec4<f32> {
    let held = clamp(pixel, vec2<i32>(0), vec2<i32>(size) - 1);
    let depth = textureLoad(depth_texture, held, 0);
    return vec4<f32>(place_at(pixel_ndc(vec2<u32>(held), size), depth), depth);
}

// The shorter of the ways to the two pixels beside this one: the one on the same surface.
fn shorter(a: vec3<f32>, b: vec3<f32>) -> vec3<f32> {
    return select(b, a, dot(a, a) < dot(b, b));
}

struct Wetness {
    // How wet, how much of the pixel runs of water cover, and how steep the stone is.
    wet: f32,
    runs: f32,
    steep: f32,
    // The film's own small waves turn the shine.
    normal: vec3<f32>,
}

fn band(distance: f32, half_width: f32, soft: f32) -> f32 {
    return saturate(0.5 - (abs(distance) - half_width) / (2.0 * soft));
}

// So far apart are the ways that runs of water may take, on average. Many of them stay dry.
const RUNS_APART_M: f32 = 1.9;

// A few thin runs of water: how much of a place they cover. `across` stays the same on the way down.
fn runs_at(across: f32, y: f32, much: f32, cell: f32) -> f32 {
    let bend = 0.10 * sin(0.7 * y + 1.1 * across) + 0.04 * sin(2.3 * y - 1.7 * across) + 0.02 * sin(6.1 * y + across);
    let place = (across + bend) / RUNS_APART_M;
    let run = floor(place);
    let seed = i32(run) * 7;
    let off = (place - run - 0.3 - 0.4 * hash1(seed + 3)) * RUNS_APART_M;
    // Each comes and goes on its way down, and breaks into threads that fall with the water.
    let is_there = smoothstep(0.50, 1.05, hash1(seed + 6) + 0.35 * sin(0.61 * y + 2.0 * run));
    let falls = y + (3.4 + 1.5 * hash1(seed + 5)) * fall.eye_time.w;
    let threads = web_metres(vec3<f32>(0.37 * run, off / 0.9, falls / 9.0));
    let half_width = (0.022 + 0.035 * hash1(seed + 8)) * (1.0 + 2.0 * threads.y);
    let soft = half_width + 1.2 * cell;
    let broken = 0.15 + 0.85 * smoothstep(-0.12, 0.14, threads.x);
    return 0.42 * much * is_there * broken * (half_width / soft) * exp(-pow(off / soft, 2.0));
}

// The film on the flat piers and the wall: what its strings cover (w), and its surface (xyz). The facets of the
// rock are not for it: it takes its direction from the normal.
fn strings_on_wall(from_lip: vec3<f32>, normal: vec3<f32>, steep: f32, spray: f32, at_strike: f32, cell: f32)
    -> vec4<f32> {
    let y = from_lip.y;
    let across = from_lip.x * abs(normal.z) + from_lip.z * abs(normal.x) + 0.35 * y * normal.x;
    let s = -y - (3.4 + 2.0 * steep) * fall.eye_time.w;
    let h = web_metres(vec3<f32>(across / 2.3 + 0.02 * sin(0.5 * y), 0.31 + 0.031 * across, s / 34.0 + 0.23 * across));
    let k = web_metres(vec3<f32>(0.12 + 0.047 * across, across / 0.8 + 0.3 * sin(0.7 * across), s / 17.0 + 0.37 * across));
    let some = dot(textureSampleLevel(billows, periodic, vec3<f32>(across / 9.0, 0.7, y / 60.0), 0.0).rg, vec2<f32>(0.5));
    let much = max(at_strike, 0.42 * smoothstep(0.50, 0.62, some) * spray);
    let soft = 1.2 * cell + 0.006;
    let ropes = band(h.x + 0.2 * h.y, 0.040 * much * much, soft) * smoothstep(0.30, 0.8, much);
    let threads = 0.70 * band(0.35 * k.x, 0.008 * much, soft) * smoothstep(0.10, 0.5, much) * smoothstep(-0.12, 0.16, k.y);
    // A ribbon is a loose band of many strings: broad and half clear from afar.
    let ribbon = 0.62 * at_strike * smoothstep(0.10, 0.02, abs(h.x)) * (0.55 + 0.45 * smoothstep(-0.1, 0.15, k.y));
    // The film runs in some places only: ripples all over would hatch the stone.
    let shown = min(1.0, 0.03 / cell) * max(at_strike, 0.12 + 0.88 * smoothstep(0.47, 0.60, some));
    let e0 = 0.20 * (h.y - 0.5 * k.x) * shown;
    let e1 = 0.17 * (k.y + 0.4 * h.x) * shown;
    let film = normalize(normal + vec3<f32>(e0 * abs(normal.z), 0.5 * e1, -e0 * abs(normal.x)));
    return vec4<f32>(film, max(max(ropes, threads), ribbon));
}

// The basalt the west fall strikes, and the piers and the wall the wind carries the spray over.
fn wetness_at(p: vec3<f32>, normal: vec3<f32>, cell: f32) -> Wetness {
    let m = dot(textureSampleLevel(billows, periodic, p / vec3<f32>(21.0, 47.0, 21.0), 0.0).rg, vec2<f32>(0.5)) - 0.48;
    let ragged = dot(textureSampleLevel(billows, periodic, p / vec3<f32>(5.3, 9.1, 5.3), 0.0).rg, vec2<f32>(0.5)) - 0.48;
    let from_strike = abs(p.x - 201.0) + 14.0 * m + 5.0 * ragged;
    let rock = (1.0 - smoothstep(5.5, 8.5, from_strike)) * smoothstep(277.0, 280.0, p.z);
    let on_wall = smoothstep(202.0, 207.0, p.x);
    let wall = on_wall * (1.0 - smoothstep(246.0, 251.0, p.x + 8.0 * m));
    let wet = saturate(1.25 * max(rock, wall * (0.75 + 1.2 * m)) * (1.0 - smoothstep(-1.6, 0.0, p.y - 1.5 * m))
        * smoothstep(268.0, 276.0, p.z) * smoothstep(-90.0, -60.0, p.y + 40.0 * m));
    // Measured from the lip: from the city root the smallest error of the normal would move the strings on the
    // wall by a hand's breadth.
    let from_lip = p - vec3<f32>(222.0, 0.0, 281.0);
    let steep = 1.0 - abs(normal.y);
    // Where the fall strikes, more water goes on down the rock; it ends at uneven heights.
    let reach = smoothstep(279.0, 283.0, p.z) * (1.0 - smoothstep(22.0, 76.0, -p.y + 60.0 * m));
    let at_strike = exp(-pow((p.x - 201.5) / (3.2 + 0.05 * max(-p.y, 0.0)), 2.0)) * reach;
    // Spray runs down beside the falls; the dry front of a pier has none.
    let beside = max(max(198.7 - p.x, min(p.x - 218.3, 225.7 - p.x)), p.x - 245.3);
    let reached = exp(-pow(max(beside, 0.0) / 0.8, 2.0));
    let high = 1.0 - smoothstep(5.0, 40.0, -p.y);
    // Down the rock water keeps to upright planes that cut its face, so a run is one line over all facets.
    // Never from the normal: it jumps from facet to facet.
    var runs = 0.0;
    var film = normal;
    if on_wall < 1.0 {
        runs = runs_at(from_lip.x - from_lip.z, p.y, max(at_strike, 0.6 * rock * high) * wet, cell);
    }
    if on_wall > 0.0 {
        let strings = strings_on_wall(from_lip, normal, steep, max(wall * reached, rock) * high, at_strike, cell);
        runs = mix(runs, strings.w, on_wall);
        film = normalize(mix(normal, strings.xyz, on_wall));
    }
    return Wetness(max(wet, at_strike), runs, steep, film);
}

// How much of the sun's light passes the fall on its way to the stone.
fn sun_past_the_fall(p: vec3<f32>) -> f32 {
    let to_sun = fall.to_sun.xyz;
    let thick = water_to_sun(p + to_sun) + water_to_sun(p + 24.0 * to_sun) + water_to_sun(p + 47.0 * to_sun);
    return 0.12 + 0.88 * exp(-0.8 * thick);
}

fn sky_toward(up: f32) -> vec3<f32> {
    return fall.horizon.rgb + (fall.zenith.rgb - fall.horizon.rgb) * pow(saturate(up), 0.6)
        + (fall.nadir.rgb - fall.horizon.rgb) * sqrt(saturate(-up));
}

@fragment
fn soak(@builtin(position) position: vec4<f32>) -> Painted {
    let pixel = vec2<i32>(position.xy);
    let size = textureDimensions(depth_texture);
    let here = stone_at(pixel, size);
    let p = here.xyz;
    if here.w <= 0.0 || any(p < vec3<f32>(120.0, -200.0, 220.0)) || any(p > vec3<f32>(330.0, 2.5, 350.0)) {
        discard;
    }
    let right = shorter(stone_at(pixel + vec2<i32>(1, 0), size).xyz - p, p - stone_at(pixel - vec2<i32>(1, 0), size).xyz);
    let down = shorter(stone_at(pixel + vec2<i32>(0, 1), size).xyz - p, p - stone_at(pixel - vec2<i32>(0, 1), size).xyz);
    let way = p - fall.eye_time.xyz;
    let away = length(way);
    let cell = away * fall.picture.w;
    var normal = cross(right, down);
    normal /= max(length(normal), 1.0e-9);
    normal = select(normal, -normal, dot(normal, way) > 0.0);

    let facing = saturate(dot(normal, fall.to_sun.xyz));
    let past = sun_past_the_fall(p);
    let is_lit = smoothstep(0.0, 0.2, facing) * smoothstep(0.0, 0.3, fall.sun.g / max(fall.zenith.g + fall.sun.g, 1.0e-4));
    let shade = 1.0 - SUN_ON_STONE * is_lit * (1.0 - past);
    // The water itself is no stone: near by, stone is where the distance map says so.
    let is_stone = to_stone(p) < 0.6 && all(p > WET_LOW) && all(p < WET_HIGH);
    let on_an_edge = max(length(right), length(down)) > 20.0 * cell;
    if !is_stone || on_an_edge {
        return painted(vec4<f32>(0.0, 0.0, 0.0, shade), vec2<f32>(0.0), false);
    }
    let found = wetness_at(p, normal, cell);
    let to_eye = -way / away;
    let mu = max(dot(found.normal, to_eye), 0.05);
    let up = 2.0 * mu * found.normal.y - to_eye.y;
    let mirror = 0.8 * (0.025 + 0.38 * pow(1.0 - mu, 5.0));
    let half_angle = max(dot(found.normal, normalize(to_eye + fall.to_sun.xyz)), 0.0);
    let glint = pow(half_angle, 40.0) * 0.10 + pow(half_angle, 260.0) * 0.8;
    let sun = fall.sun.rgb * sun_seen(p) * past;
    let lamp = fall.lamps.rgb * lamp_light(p);
    let film = found.wet * (sky_toward(up) * mirror + 0.22 * sun * glint + 0.10 * lamp * glint);
    let white = 0.27 * sun * facing + 0.34 * fall.zenith.rgb + 0.22 * fall.horizon.rgb + 0.25 * lamp;
    let covered = 0.85 * found.runs;
    let light = for_the_picture(film * (1.0 - covered) + covered * white);
    let running = vec3<f32>(0.0, -(3.4 + 2.0 * found.steep), 0.0);
    return painted(vec4<f32>(light, shade * (1.0 - 0.58 * found.wet) * (1.0 - covered)), motion_vector(p, running),
        found.runs > 0.5);
}

// ---- The marched water -------------------------------------------------------------------------------------------

// A pixel's place among the texels.
fn texel_of(position: vec2<f32>) -> vec2<f32> {
    return (position - 0.5 - fall.pick.xy) / fall.picture.z;
}

fn held(texel: vec2<i32>) -> vec2<i32> {
    return clamp(texel, vec2<i32>(0), vec2<i32>(textureDimensions(marched_light)) - 1);
}

// What a pixel reads of the texels round it: only those that marched to about its own surface are blended. The motion
// is that of one texel, never a blend.
struct Read {
    light: vec4<f32>,
    motion: vec4<f32>,
}

fn read_texels(position: vec2<f32>, surface: f32) -> Read {
    let at = texel_of(position);
    let middle = vec2<i32>(round(at));
    var sum = vec4<f32>(0.0);
    var weight = 0.0;
    var nearest = middle;
    var least = NO_SURFACE;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let texel = held(middle + vec2<i32>(x, y));
            let gap = abs(log(max(textureLoad(marched_surface, texel, 0).r, 0.3) / surface));
            let off = abs(vec2<f32>(middle + vec2<i32>(x, y)) - at);
            let tent = max(1.5 - off, vec2<f32>(0.0));
            if gap < 0.1 {
                sum += textureLoad(marched_light, texel, 0) * tent.x * tent.y;
                weight += tent.x * tent.y;
            }
            // The nearest in depth, and among the equal ones the nearest in place.
            let rank = max(gap, 0.1) + 0.01 * dot(off, off);
            if rank < least {
                least = rank;
                nearest = texel;
            }
        }
    }
    let motion = textureLoad(marched_motion, nearest, 0);
    if weight < 1.0e-3 {
        return Read(textureLoad(marched_light, nearest, 0), motion);
    }
    return Read(sum / weight, motion);
}

fn surface_at(pixel: vec2<i32>) -> f32 {
    let depth = textureLoad(depth_texture, pixel, 0);
    if depth <= 0.0 {
        return NO_SURFACE;
    }
    let ndc = pixel_ndc(vec2<u32>(pixel), textureDimensions(depth_texture));
    return max(length(place_at(ndc, depth) - fall.eye_time.xyz), 0.3);
}

@fragment
fn upsample(@builtin(position) position: vec4<f32>) -> Painted {
    let read = read_texels(position.xy, surface_at(vec2<i32>(position.xy)));
    if read.light.a > 0.999 && read.motion.w <= 0.5 {
        discard;
    }
    return painted(read.light, read.motion.xy, read.motion.w > 0.5);
}

// The pass that writes this depth keeps the nearer of it and what stands there, so it needs no depth of its own.
@fragment
fn hold_depth(@builtin(position) position: vec4<f32>) -> @builtin(frag_depth) f32 {
    let motion = textureLoad(marched_motion, held(vec2<i32>(round(texel_of(position.xy)))), 0);
    if motion.w <= 0.5 {
        discard;
    }
    return motion.z;
}

// ---- Drops -------------------------------------------------------------------------------------------------------

const DROPS_FARTHEST_M: f32 = 80.0;
const DROPS_NEAREST_M: f32 = 1.2;
// How long the eye holds a drop: its streak.
const SHUTTER_S: f32 = 0.005;

struct Drop {
    place: vec3<f32>,
    velocity: vec3<f32>,
    size: f32,
    share: f32,
}

// Drop `i` at `time`: thrown off the lip, shed by the plumes, or struck off stone. They fly in clans, as a rope breaks
// into them.
fn drop_at(i: i32, time: f32) -> Drop {
    let a = hash1(i * 13 + 1);
    let b = hash1(i * 13 + 2);
    let c = hash1(i * 13 + 3);
    let d = hash1(i * 13 + 4);
    let g = hash1(i * 13 + 5);
    let h = hash1(i * 13 + 6);
    let clan = i / 7;
    let clan_age = hash1(clan * 5 + 1);
    let kind = clan % 8;
    let life = select(1.5, 2.0, kind < 6);
    let turns = time / life + clan_age + 0.035 * a;
    let age = fract(turns) * life;
    let place = fract(hash1(clan * 5 + 2) + 0.618 * floor(turns));
    let side = fract(hash1(clan * 5 + 3) + 0.381 * floor(turns));
    let which = select(1u, 0u, place < 0.62);
    let size = 0.0010 + 0.0034 * d * d * d + select(0.0, 0.004 * h, g > 0.95);
    let relax = 0.55 + 65.0 * size;
    let edge = side * 2.0 - 1.0;
    var start: vec3<f32>;
    var velocity: vec3<f32>;
    if kind < 3 {
        // Off the lip, more at its ends.
        start = vec3<f32>(select(235.5, 208.5, which == 0u) + 10.0 * sign(edge) * sqrt(abs(edge)) + 0.25 * b,
            -1.4 + 0.2 * c, 281.0);
        velocity = vec3<f32>((fract(place * 7.0) - 0.5) * 2.0 + 0.8 * (b - 0.5), 1.3 * g * g, 6.4 + 1.8 * (c - 0.4));
    } else if kind < 6 {
        // Shed by the plumes on the way down.
        let fallen = 2.0 + 34.0 * pow(place, 1.4);
        let row = path[row_at(which, TOP_Y_M - fallen)];
        let next = path[row_at(which, TOP_Y_M - fallen) + 1u];
        start = vec3<f32>(row.ages.z + row.body.x * 1.02 * sign(edge) * pow(abs(edge), 0.6) + 0.4 * (b - 0.5),
            TOP_Y_M - fallen, row.ages.w + row.body.y * (1.7 * clan_age - 0.5) + 0.3 * (c - 0.5));
        velocity = vec3<f32>(1.6 * (b - 0.5) + 1.2 * edge, -0.8 * ROW_M / max(next.ages.x - row.ages.x, 1.0e-4),
            6.0 * exp(-place) + 1.5 * (c - 0.5));
    } else {
        // Struck off stone with the jets of the spray.
        var k = i32(side * 10.0);
        if k > 7 {
            k -= 8;
        }
        let jet = JETS[k];
        let along = normalize(vec2<f32>(jet.east, 1.0));
        let aside = (b - 0.5) * 2.6;
        start = jet.start + 0.12 * vec3<f32>(b - 0.5, c - 0.5, 0.0);
        velocity = vec3<f32>(jet.out_mps * along.x + aside * along.y, jet.up_mps * (0.15 + 0.95 * g),
            jet.out_mps * (0.7 + 0.5 * c));
    }
    // Air takes the start's speed and gives the drop its own fall and the wind's.
    let left = exp(-age / relax);
    let way = relax * (1.0 - left);
    let drift = vec3<f32>(1.9, -9.81 * relax, -0.7);
    return Drop(start + velocity * way + drift * (age - way), velocity * left + drift * (1.0 - left), size,
        saturate(8.0 * age) * (1.0 - smoothstep(0.75 * life, life, age)));
}

struct DropCorner {
    @builtin(position) position: vec4<f32>,
    // The pixel's place from the drop's middle, in pixels.
    @location(0) from_middle: vec2<f32>,
    @location(1) @interpolate(flat) streak: vec2<f32>,
    // The drop's radius in pixels, and how much it covers.
    @location(2) @interpolate(flat) body: vec2<f32>,
    @location(3) @interpolate(flat) glow: vec3<f32>,
}

const CORNERS: array<vec2<f32>, 6> = array<vec2<f32>, 6>(
    vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
    vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0));

fn nowhere() -> DropCorner {
    return DropCorner(vec4<f32>(2.0, 2.0, 0.0, 1.0), vec2<f32>(0.0), vec2<f32>(0.0), vec2<f32>(0.0), vec3<f32>(0.0));
}

fn to_pixels(ndc: vec2<f32>) -> vec2<f32> {
    return (ndc * vec2<f32>(0.5, -0.5) + 0.5) * fall.picture.xy;
}

@vertex
fn drop_corner(@builtin(vertex_index) corner: u32, @builtin(instance_index) which: u32) -> DropCorner {
    let drop = drop_at(i32(which), fall.eye_time.w);
    let away = dot(drop.place - fall.eye_time.xyz, fall.forward.xyz);
    if drop.share <= 0.0 || away < DROPS_NEAREST_M || away > DROPS_FARTHEST_M {
        return nowhere();
    }
    let root = fall.origin_dt.xyz;
    let clip = fall.clip_from_world * vec4<f32>(drop.place + root, 1.0);
    let later = fall.clip_from_world * vec4<f32>(drop.place + root + drop.velocity * SHUTTER_S, 1.0);
    if clip.w <= 0.0 || later.w <= 0.0 {
        return nowhere();
    }
    let middle = to_pixels(clip.xy / clip.w);
    let streak = to_pixels(later.xy / later.w) - middle;
    let seen = drop.size / (away * fall.picture.w);
    // A drop finer than a pixel covers less of it instead of growing.
    let radius = max(seen, 0.5);
    let covers = min(1.0, pow(seen / radius, 1.5)) * 0.95 * drop.share;
    if covers < 0.02 {
        return nowhere();
    }
    let reach = CORNERS[corner] * (abs(streak) * 0.5 + radius + 1.0);
    let ndc = clip.xy / clip.w + reach * vec2<f32>(2.0, -2.0) / fall.picture.xy;
    let glow = fall.lamps.rgb * 0.5 * lamp_light(drop.place);
    return DropCorner(vec4<f32>(ndc, clip.z / clip.w, 1.0), reach, streak, vec2<f32>(radius, covers), glow);
}

// Light on the sun's side and dark at the rim.
@fragment
fn drop_light(drop: DropCorner) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(drop.position.xy);
    let water = textureLoad(marched_motion, held(vec2<i32>(round(texel_of(drop.position.xy)))), 0);
    let is_behind_water = water.w > 0.7 && water.z > drop.position.z * 1.02;
    if textureLoad(depth_texture, pixel, 0) > drop.position.z || is_behind_water {
        discard;
    }
    let along = clamp(dot(drop.from_middle, drop.streak) / max(dot(drop.streak, drop.streak), 1.0e-6), -0.5, 0.5);
    let off = drop.from_middle - along * drop.streak;
    let covered = drop.body.y * saturate(drop.body.x - length(off) + 0.5);
    if covered <= 0.0 {
        discard;
    }
    let core = select(saturate(1.25 - length(off) / drop.body.x - 0.5 * (off.x + off.y) / drop.body.x), 1.0,
        drop.body.x < 1.2);
    let white = fall.sun.rgb * 0.26 + fall.zenith.rgb * 0.48 + fall.horizon.rgb * 0.48;
    let dark = fall.sun.rgb * 0.02 + fall.zenith.rgb * 0.25 + fall.nadir.rgb * 0.3;
    let light = for_the_picture(mix(dark, white, core) + drop.glow);
    return vec4<f32>(light * covered, 1.0 - covered);
}
