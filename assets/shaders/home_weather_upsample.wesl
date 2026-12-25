// The Home weather's full-resolution composite (home/art/weather.rs). Each pixel blends marched
// texels of home_weather.wesl near it, weighted by their place and by how close their view depth
// is to its own, so clouds keep the edges of rails and silhouettes (`cloud_pick`, `steam_pick`).
// With clouds it blends exactly one tile of their jitter, a window of two or three texels a side,
// so no tile pattern stays on the screen (`one_tile`). Beside the cloud sea a pixel whose surface no
// texel there shares asks a few more a little farther off (`gather_farther`). The steam blends the four texels around the
// pixel. Where both are drawn, each is read from a target of its own (STEAM_APART) and the steam
// is laid over the clouds, so it looks as it does without them, but for its size: beside the cloud
// sea it is marched as coarsely as the sea.
// The pipeline blends the result into the view's picture: colour = radiance + scene *
// transmittance. Where the clouds or the Rock City look put `Hdr` on the camera, that is linear
// light before tonemapping; else the steam alone goes into the picture, sRGB or TAA's 16 bits, in
// display colour.
// weather.rs mirrors the windows, the farther texels and both picks, and keeps every `const NAME: f32` here equal to
// its own.

// The uniform, the depth prepass and the depth helpers live with the march.
import super::home_weather::{
    weather, depth_texture, pixel_ndc, view_depth, steam_share, cloud_before, weighed, over, NO_SURFACE,
    camera_ray, surface_distance,
};
@if(CLOUD_SEA)
import super::home_cloud_sea::{cloud_sea, sea_reach, texel_angle};

@group(0) @binding(2) var marched: texture_2d<f32>;
@group(0) @binding(3) var marched_depth: texture_2d<f32>;
@if(STEAM_APART)
@group(0) @binding(4) var marched_steam: texture_2d<f32>;
// How far the steam's texels were marched: `marched_depth`, but beside clouds kept from earlier pictures its own.
@if(STEAM_APART)
@group(0) @binding(5) var marched_steam_depth: texture_2d<f32>;

// How fast a texel's weight falls with its relative depth gap: a 10% gap keeps about a tenth.
const DEPTH_SHARPNESS: f32 = 24.0;
// Below this total weight no texel shares the pixel's surface.
const LEAST_WEIGHT: f32 = 1.0e-4;
// A pixel nearer than every texel by more than this share of its depth stands in front of all
// they marched through: most of their clouds lie behind its surface, so it gets only what lies
// before it, however much bilateral weight the texels keep. A thin rail against the far bank gets
// none, a vine that hangs into the bank gets what hides it (`front_clouds`). Steam can stand in
// front of such a pixel: it gets the nearest texel's, as much of it as `steam_share` says lies
// before its surface, beside the clouds too. Within the bound, or behind a texel, the blend or
// the nearest texel stands in.
const FRONT_GAP_BOUND: f32 = 0.1;

const CLEAR: vec4<f32> = vec4<f32>(0.0, 0.0, 0.0, 1.0);

// How many texels the march has a side.
fn low_size() -> vec2<i32> {
    return vec2<i32>(weather.low_res.xy);
}

// Where the march's targets hold the texel `tap`. By place they are four blocks, one for each place in a tile
// (`marched_texel` in home_weather.wesl).
@if(BY_PLACE)
fn kept_at(tap: vec2<i32>) -> vec2<i32> {
    return (tap % 2) * ((low_size() + 1) / 2) + tap / 2;
}
@else
fn kept_at(tap: vec2<i32>) -> vec2<i32> {
    return tap;
}

// The texels a pixel blends, `size.x` by `size.y` from `first`. Along each axis `low` weighs the
// first of them, `high` the last and `between` any other.
struct Window {
    first: vec2<i32>,
    size: vec2<i32>,
    low: vec2<f32>,
    between: f32,
    high: vec2<f32>,
}

// What a window gave: the depth-weighted sum and its weight, the texel nearest in depth, and the
// smallest signed depth gap, which says how much farther than the pixel the nearest one marched.
struct Gathered {
    blended: vec4<f32>,
    weight: f32,
    nearest: vec4<f32>,
    front_gap: f32,
}

// The four texels around the pixel, weighted bilinearly. `texel` is the pixel's place among the
// texels. `shader_mirror::four_texels` mirrors it.
fn four_texels(texel: vec2<f32>) -> Window {
    let along = fract(texel);
    return Window(vec2<i32>(floor(texel)), vec2<i32>(2), 1.0 - along, 0.0, along);
}

// Three texels a side about the nearest one, the outer two sharing one texel's weight: every
// pixel takes a quarter of its weight from each of the four starts of `tile_jitter`. Halfway
// between two texels the third column or row would have no weight, so it is no part of the window:
// a tap three pixels off must not vouch for a rail's surface and hand it the cloud behind it, and
// it costs no load. A window that reaches past the screen's edge is mirrored back, texel -1 onto
// 1 and n onto n - 2, which keeps each start its share: its texels then fold into the two at that
// edge, half each. `shader_mirror::one_tile` mirrors it.
fn one_tile(texel: vec2<f32>) -> Window {
    let past = fract(texel + 0.5);
    let first = vec2<i32>(floor(texel + 0.5)) - 1;
    let third = past > vec2<f32>(0.0);
    let size = select(vec2<i32>(2), vec2<i32>(3), third);
    let texels = low_size();
    let edge = clamp(first, vec2<i32>(0), texels - vec2<i32>(2));
    let folded = first != clamp(first, vec2<i32>(0), texels - size);
    return Window(
        select(first, edge, folded),
        select(size, vec2<i32>(2), folded),
        select(0.5 * (1.0 - past), vec2<f32>(0.5), folded),
        0.5,
        select(select(vec2<f32>(0.5), 0.5 * past, third), vec2<f32>(0.5), folded),
    );
}

fn window_share(window: Window, offset: vec2<i32>) -> f32 {
    let inner = select(vec2<f32>(window.between), window.low, offset == vec2<i32>(0));
    let share = select(inner, window.high, offset == window.size - vec2<i32>(1));
    return share.x * share.y;
}

// The window's texels of `source`, weighted by their place and by how close their depth in `source_depth` is to
// `depth`.
fn gather(source: texture_2d<f32>, source_depth: texture_2d<f32>, window: Window, depth: f32) -> Gathered {
    let low_size = low_size();
    var found = Gathered(vec4<f32>(0.0), 0.0, CLEAR, NO_SURFACE);
    var nearest_gap = NO_SURFACE;
    for (var y = 0; y < window.size.y; y++) {
        for (var x = 0; x < window.size.x; x++) {
            let offset = vec2<i32>(x, y);
            let tap = clamp(window.first + offset, vec2<i32>(0), low_size - vec2<i32>(1));
            let value = textureLoad(source, kept_at(tap), 0);
            let signed_gap = (textureLoad(source_depth, kept_at(tap), 0).r - depth) / max(depth, 1.0);
            let gap = abs(signed_gap);
            let share = window_share(window, offset) * exp(-DEPTH_SHARPNESS * gap);
            found.blended += value * share;
            found.weight += share;
            found.front_gap = min(found.front_gap, signed_gap);
            if gap < nearest_gap {
                nearest_gap = gap;
                found.nearest = value;
            }
        }
    }
    return found;
}

// The blend when some texel shares the pixel's surface, or else the texel nearest in depth.
fn shared_surface(found: Gathered) -> vec4<f32> {
    if found.weight >= LEAST_WEIGHT {
        return found.blended / found.weight;
    }
    return found.nearest;
}

// The clouds before the surface of a pixel in front of every texel: the nearest texel's, thinned to what
// `cloud_before` counts.
@if(!CLOUD_SEA)
fn front_clouds(found: Gathered, ndc: vec2<f32>, surface: f32) -> vec4<f32> {
    let marched_cover = max(1.0 - found.nearest.a, 0.001);
    return weighed(found.nearest, saturate(cloud_before(ndc, surface) / marched_cover));
}

// The clouds before the pixel's surface by its own ray through the cloud sea.
@if(CLOUD_SEA)
fn own_clouds(ndc: vec2<f32>, surface: f32) -> vec4<f32> {
    let ray = camera_ray(ndc);
    let rows = f32(textureDimensions(depth_texture).y);
    return cloud_sea(ray, surface_distance(ray, ndc, surface), 0.5, texel_angle(rows));
}

// The least weight the texels a little farther off must have together to stand for a pixel: two of the sixteen wholly of
// its depth, or more of them nearly so. So no single texel five away vouches for a rail's surface.
const FARTHER_LEAST_WEIGHT: f32 = 2.0;

// What the texels a little farther off than the window hold.
struct Farther {
    blended: vec4<f32>,
    weight: f32,
}

// Sixteen texels a little farther off than the window, a block of 2 x 2 on each side of it, weighed by depth alone. Every
// block holds each of the four starts of `tile_jitter` once. A texel that marched past the pixel's surface by more than
// FRONT_GAP_BOUND does not count: its clouds lie behind a thin vine. `shader_mirror::farther_texels` and `farther_pick`
// mirror it.
@if(CLOUD_SEA)
fn gather_farther(texel: vec2<f32>, depth: f32) -> Farther {
    let last = low_size() - vec2<i32>(1);
    var blocks = array<vec2<i32>, 4>(vec2<i32>(-4, 0), vec2<i32>(3, 0), vec2<i32>(0, -4), vec2<i32>(0, 3));
    let near = vec2<i32>(floor(texel));
    var found = Farther(vec4<f32>(0.0), 0.0);
    for (var i = 0; i < 16; i++) {
        let tap = clamp(near + blocks[i / 4] + vec2<i32>(i % 2, (i / 2) % 2), vec2<i32>(0), last);
        let signed_gap = (textureLoad(marched_depth, kept_at(tap), 0).r - depth) / max(depth, 1.0);
        if signed_gap > FRONT_GAP_BOUND {
            continue;
        }
        let share = exp(-DEPTH_SHARPNESS * abs(signed_gap));
        found.blended += textureLoad(marched, kept_at(tap), 0) * share;
        found.weight += share;
    }
    return found;
}

// Whether no cloud can stand before the pixel's surface, whatever the texels about it hold.
@if(CLOUD_SEA)
fn sees_no_cloud(ndc: vec2<f32>, surface: f32) -> bool {
    let ray = camera_ray(ndc);
    let reach = sea_reach(ray, surface_distance(ray, ndc, surface));
    return reach.x >= reach.y;
}
@else
fn sees_no_cloud(ndc: vec2<f32>, surface: f32) -> bool {
    return false;
}

// The clouds of the texels about the pixel.
fn clouds_at(texel: vec2<f32>, ndc: vec2<f32>, surface: f32, depth: f32) -> vec4<f32> {
    if sees_no_cloud(ndc, surface) {
        return CLEAR;
    }
    return cloud_pick(gather(marched, marched_depth, one_tile(texel), depth), texel, ndc, surface, depth);
}

// In front of every texel only the clouds before the pixel's own surface.
// `shader_mirror::cloud_pick` mirrors it.
@if(!CLOUD_SEA)
fn cloud_pick(found: Gathered, texel: vec2<f32>, ndc: vec2<f32>, surface: f32, depth: f32) -> vec4<f32> {
    if found.front_gap > FRONT_GAP_BOUND {
        return front_clouds(found, ndc, surface);
    }
    return shared_surface(found);
}

// A pixel whose surface no texel of the window shares, a rail before the far bank or a gap in the leaves through which the
// bank is seen, takes the texels a little farther off that do share it, and marches for itself where they do not
// either. `shader_mirror::sea_pick` mirrors it.
@if(CLOUD_SEA)
fn cloud_pick(found: Gathered, texel: vec2<f32>, ndc: vec2<f32>, surface: f32, depth: f32) -> vec4<f32> {
    if found.front_gap > FRONT_GAP_BOUND || found.weight < LEAST_WEIGHT {
        let farther = gather_farther(texel, depth);
        if farther.weight >= FARTHER_LEAST_WEIGHT {
            return farther.blended / farther.weight;
        }
        return own_clouds(ndc, surface);
    }
    return found.blended / found.weight;
}

// In front of every texel only the steam before the pixel's own surface.
// `shader_mirror::steam_pick` mirrors it.
fn steam_pick(found: Gathered, ndc: vec2<f32>, surface: f32) -> vec4<f32> {
    if found.front_gap > FRONT_GAP_BOUND {
        return weighed(found.nearest, steam_share(ndc, surface));
    }
    return shared_surface(found);
}

// The pixel's weather, `texel` its place among the texels.
@if(STEAM_APART)
fn composite(texel: vec2<f32>, ndc: vec2<f32>, surface: f32, depth: f32) -> vec4<f32> {
    let clouds = clouds_at(texel, ndc, surface, depth);
    let steam = steam_pick(gather(marched_steam, marched_steam_depth, four_texels(texel), depth), ndc, surface);
    return over(steam, clouds);
}
@else
fn composite(texel: vec2<f32>, ndc: vec2<f32>, surface: f32, depth: f32) -> vec4<f32> {
    if any(weather.layer_weights > vec4<f32>(0.0)) {
        return clouds_at(texel, ndc, surface, depth);
    }
    return steam_pick(gather(marched, marched_depth, four_texels(texel), depth), ndc, surface);
}

@fragment
fn upsample(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let full = vec2<u32>(position.xy);
    let full_size = textureDimensions(depth_texture);
    let ndc = pixel_ndc(full, full_size);
    let surface = textureLoad(depth_texture, vec2<i32>(full), 0);
    let depth = view_depth(ndc, surface);

    // The march sampled full pixel `low * scale + scale / 2` in whole numbers, whose centre is half
    // a pixel on.
    let scale = weather.low_res.z;
    let texel = (position.xy - vec2<f32>(floor(0.5 * scale) + 0.5)) / scale;
    return composite(texel, ndc, surface, depth);
}
