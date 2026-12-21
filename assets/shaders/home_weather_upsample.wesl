// The Home weather's full-resolution composite (home/art/weather.rs). Each pixel blends the
// four nearest marched texels of home_weather.wesl, weighted bilinearly and by how close their
// view depth is to its own, so clouds keep the edges of rails and silhouettes. When none of
// the four is near its depth it takes the nearest in depth. The pipeline blends the result into
// the linear HDR target before tonemapping: colour = radiance + scene * transmittance.

// Keep in step with home_weather.wesl and `WeatherUniform` in weather.rs.
struct Weather {
    view_from_clip: mat4x4<f32>,
    world_from_view: mat4x4<f32>,
    origin_time: vec4<f32>,
    light: vec4<f32>,
    low_res: vec4<f32>,
    steps: vec4<u32>,
    sun_layers: vec4<u32>,
}

@group(0) @binding(0) var<uniform> weather: Weather;
@if(MULTISAMPLED)
@group(0) @binding(1) var depth_texture: texture_depth_multisampled_2d;
@else
@group(0) @binding(1) var depth_texture: texture_depth_2d;
@group(0) @binding(2) var marched: texture_2d<f32>;
@group(0) @binding(3) var marched_depth: texture_2d<f32>;

// As in home_weather.wesl: the depth of a pixel with nothing in the depth prepass.
const NO_SURFACE: f32 = 1.0e7;
// How fast a texel's weight falls with its relative depth gap: a 10% gap keeps about a tenth.
const DEPTH_SHARPNESS: f32 = 24.0;
// Below this total weight no texel shares the pixel's surface.
const LEAST_WEIGHT: f32 = 1.0e-4;

fn pixel_ndc(pixel: vec2<u32>, size: vec2<u32>) -> vec2<f32> {
    let uv = (vec2<f32>(pixel) + 0.5) / vec2<f32>(size);
    return vec2<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
}

// The view depth of a prepass sample (reverse Z: 0 is the far end), as the march stores it.
fn view_depth(ndc: vec2<f32>, depth: f32) -> f32 {
    if depth <= 0.0 {
        return NO_SURFACE;
    }
    let point = weather.view_from_clip * vec4<f32>(ndc, depth, 1.0);
    return -point.z / point.w;
}

fn bilinear_share(offset: vec2<i32>, along: vec2<f32>) -> f32 {
    let share = select(1.0 - along, along, offset == vec2<i32>(1));
    return share.x * share.y;
}

@fragment
fn upsample(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let full = vec2<u32>(position.xy);
    let full_size = textureDimensions(depth_texture);
    let ndc = pixel_ndc(full, full_size);
    let depth = view_depth(ndc, textureLoad(depth_texture, vec2<i32>(full), 0));

    // The march sampled full pixel `low * scale + scale / 2`, whose centre is half a pixel on.
    let scale = weather.low_res.z;
    let low_size = vec2<i32>(textureDimensions(marched));
    let texel = (position.xy - vec2<f32>(0.5 * scale + 0.5)) / scale;
    let base = vec2<i32>(floor(texel));
    let along = fract(texel);

    var blended = vec4<f32>(0.0);
    var weight = 0.0;
    var nearest = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    var nearest_gap = NO_SURFACE;
    for (var i = 0; i < 4; i++) {
        let offset = vec2<i32>(i & 1, i >> 1u);
        let tap = clamp(base + offset, vec2<i32>(0), low_size - vec2<i32>(1));
        let value = textureLoad(marched, tap, 0);
        let gap = abs(textureLoad(marched_depth, tap, 0).r - depth) / max(depth, 1.0);
        let share = bilinear_share(offset, along) * exp(-DEPTH_SHARPNESS * gap);
        blended += value * share;
        weight += share;
        if gap < nearest_gap {
            nearest_gap = gap;
            nearest = value;
        }
    }
    if weight < LEAST_WEIGHT {
        return nearest;
    }
    return blended / weight;
}
