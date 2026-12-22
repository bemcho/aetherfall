// The Home weather's full-resolution composite (home/art/weather.rs). Each pixel blends the
// four nearest marched texels of home_weather.wesl, weighted bilinearly and by how close their
// view depth is to its own, so clouds keep the edges of rails and silhouettes (`pick`).
// The pipeline blends the result into the view's target: colour = radiance + scene *
// transmittance. Where the clouds or the Rock City look bring an HDR target, that is linear light
// before tonemapping; the steam alone goes into the sRGB target, in display colour.
// weather.rs mirrors `pick` and keeps every `const NAME: f32` here equal to its own.

// The uniform, the depth prepass and the depth helpers live with the march.
import super::home_weather::{
    weather, depth_texture, pixel_ndc, view_depth, steam_share, weighed, NO_SURFACE,
};

@group(0) @binding(2) var marched: texture_2d<f32>;
@group(0) @binding(3) var marched_depth: texture_2d<f32>;

// How fast a texel's weight falls with its relative depth gap: a 10% gap keeps about a tenth.
const DEPTH_SHARPNESS: f32 = 24.0;
// Below this total weight no texel shares the pixel's surface.
const LEAST_WEIGHT: f32 = 1.0e-4;
// A pixel nearer than every texel by more than this share of its depth stands in front of all
// they marched through: their clouds lie behind its surface, so it gets none, however much
// bilateral weight the texels keep. A thin rail against the far bank, or a deck-edge rail against
// the cliff a little farther below, is the case. Steam can stand in front of such a pixel: it
// gets the nearest texel's, as much of it as `steam_share` says lies before its surface. Within
// the bound, or behind a texel, the blend or the nearest texel stands in.
const FRONT_GAP_BOUND: f32 = 0.1;

const CLEAR: vec4<f32> = vec4<f32>(0.0, 0.0, 0.0, 1.0);

fn bilinear_share(offset: vec2<i32>, along: vec2<f32>) -> f32 {
    let share = select(1.0 - along, along, offset == vec2<i32>(1));
    return share.x * share.y;
}

// In front of every texel only the steam before the pixel's own surface; otherwise the blend when
// some texel shares the pixel's surface, or the texel nearest in depth.
fn pick(blended: vec4<f32>, weight: f32, nearest: vec4<f32>, front_gap: f32, ndc: vec2<f32>,
    surface: f32) -> vec4<f32> {
    if front_gap > FRONT_GAP_BOUND {
        return weighed(nearest, steam_share(ndc, surface));
    }
    if weight >= LEAST_WEIGHT {
        return blended / weight;
    }
    return nearest;
}

@fragment
fn upsample(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let full = vec2<u32>(position.xy);
    let full_size = textureDimensions(depth_texture);
    let ndc = pixel_ndc(full, full_size);
    let surface = textureLoad(depth_texture, vec2<i32>(full), 0);
    let depth = view_depth(ndc, surface);

    // The march sampled full pixel `low * scale + scale / 2`, whose centre is half a pixel on.
    let scale = weather.low_res.z;
    let low_size = vec2<i32>(textureDimensions(marched));
    let texel = (position.xy - vec2<f32>(0.5 * scale + 0.5)) / scale;
    let base = vec2<i32>(floor(texel));
    let along = fract(texel);

    var blended = vec4<f32>(0.0);
    var weight = 0.0;
    var nearest = CLEAR;
    var nearest_gap = NO_SURFACE;
    // The smallest signed gap: how much farther than the pixel the nearest texel marched.
    var front_gap = NO_SURFACE;
    for (var i = 0; i < 4; i++) {
        let offset = vec2<i32>(i & 1, i >> 1u);
        let tap = clamp(base + offset, vec2<i32>(0), low_size - vec2<i32>(1));
        let value = textureLoad(marched, tap, 0);
        let signed_gap = (textureLoad(marched_depth, tap, 0).r - depth) / max(depth, 1.0);
        let gap = abs(signed_gap);
        let share = bilinear_share(offset, along) * exp(-DEPTH_SHARPNESS * gap);
        blended += value * share;
        weight += share;
        front_gap = min(front_gap, signed_gap);
        if gap < nearest_gap {
            nearest_gap = gap;
            nearest = value;
        }
    }
    return pick(blended, weight, nearest, front_gap, ndc, surface);
}
