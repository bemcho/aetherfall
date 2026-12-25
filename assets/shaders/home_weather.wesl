// The Home weather, marched at a reduced resolution (home/art/weather.rs). A port of the
// 3d_assets cliff-weather study (`weather.wgsl`): the low bank and its walkway veil, the
// far-cliff mist, the rim cumulus ring and the upper shell, with the study's winds.
// Live camera rays replace its fixed camera, Bevy's depth prepass replaces its distance pass,
// and the result stays linear: radiance in rgb and transmittance in alpha, composited by
// home_weather_upsample.wesl into the view's picture. Where the clouds or the Rock City look put
// `Hdr` on the camera, that is before tonemapping. Else nothing tonemaps the picture, the sRGB one
// or TAA's of 16 bits a colour: the steam alone is drawn, and the march hands the blend what such
// a picture needs to show it as the tonemapped one does (`steam_for_display`).
// Positions are the study's: metres, Y up, from the city root (`origin_time.xyz` in world).
//
// Distances. The study measured its fades, march caps and colour ramps from a camera at walkway
// height. Here each layer measures all of them from where the ray comes down to the layer's
// ceiling (`scene_entry`): the highest point the layer reaches, and never lower than the study's
// highest camera (WALKWAY_TOP_M). A study camera stands under every ceiling and sees the
// study's own distances and colours; Home's orbit camera, a kilometre up, sees each layer as a
// camera at walkway height on its own ray would.
//
// This module also holds what the upsample imports: the uniform, the depth prepass,
// `pixel_ndc`, `view_depth`, `steam_share`, `weighed`, `over` and `NO_SURFACE`. weather.rs
// mirrors the reach and distance colour functions and keeps every `const NAME: f32` here equal to its own
// (`the_shaders_keep_the_rust_constants`).

// Keep in step with `VentUniform` and `SteamUniform` in steam.rs.
struct Vent {
    // East, up and south of the mouth from the city root, and the mouth's radius.
    mouth: vec4<f32>,
    // The plume's height above the mouth; the rest unused.
    plume: vec4<f32>,
}

struct Steam {
    // Vents in use, march steps through each, and 1 where the composite's result is what the
    // screen shows (no HDR, no tonemapping after); the last is unused.
    counts: vec4<u32>,
    vents: array<Vent, 8>,
    // How a camera that looks down sees the steam (steam.rs). x: how far it has gone over to
    // the view from above (0 to 1); y: unused; z: the share of the density that absorbs; w: how
    // much brighter the steam's light is.
    thinning: vec4<f32>,
}

// Keep in step with `WeatherUniform` in weather.rs.
struct Weather {
    view_from_clip: mat4x4<f32>,
    world_from_view: mat4x4<f32>,
    origin_time: vec4<f32>,
    light: vec4<f32>,
    // `light` without the clouds' brighter days: the workshop steam keeps the look it has.
    steam_light: vec4<f32>,
    // The colour the sky gives white mist, of luminance 1, and in w how much the hour is dusk. The
    // waterfall's spray takes its colour from the same function (`evening_light`, waterfall/light.rs).
    evening: vec4<f32>,
    low_res: vec4<f32>,
    steps: vec4<u32>,
    sun_steps: vec4<u32>,
    layer_weights: vec4<f32>,
    steam: Steam,
}

@group(0) @binding(0) var<uniform> weather: Weather;
@if(MULTISAMPLED)
@group(0) @binding(1) var depth_texture: texture_depth_multisampled_2d;
@else
@group(0) @binding(1) var depth_texture: texture_depth_2d;
@group(0) @binding(2) var billows: texture_3d<f32>;
@group(0) @binding(3) var periodic: sampler;

// The distance of a pixel with nothing in the depth prepass: the sky. Also "never".
const NO_SURFACE: f32 = 1.0e7;
// normalize(-0.92, 0.18, -0.33): the study's low western sun.
const SUN: vec3<f32> = vec3<f32>(-0.92570, 0.18112, -0.33205);
// The colour of the sky behind the shell, for its faint sky light (the study's twilight).
const DUSK_SKY: vec3<f32> = vec3<f32>(0.30, 0.20, 0.21);
// What the night does to every layer's colour: dimmer and bluer.
const NIGHT_TINT: vec3<f32> = vec3<f32>(0.45, 0.55, 0.85);
// How bright each linear channel looks.
const LUMINANCE: vec3<f32> = vec3<f32>(0.2126, 0.7152, 0.0722);
// The low bank's wind, in metres a second. The workshop steam leans and drifts on it too.
const BANK_WIND: vec3<f32> = vec3<f32>(1.17, 0.0, -0.43);

// The study's highest camera: the bank's distances count from here (its own top is lower).
const WALKWAY_TOP_M: f32 = 45.0;
// The low bank lies between its top and its floor; it fades out between the two distances.
const BANK_TOP_M: f32 = -78.0;
const BANK_FLOOR_M: f32 = -198.0;
const BANK_FADE_START_M: f32 = 800.0;
const BANK_REACH_M: f32 = 1500.0;
// The study's colour ramps of the bank. Its warm light rises from the least share by the span
// between the warm distances; the flat aerial colour takes over between the aerial ones.
const BANK_WARM_LEAST: f32 = 0.055;
const BANK_WARM_SPAN: f32 = 0.84;
const BANK_WARM_START_M: f32 = 205.0;
const BANK_WARM_END_M: f32 = 790.0;
const BANK_AERIAL_START_M: f32 = 575.0;
const BANK_AERIAL_END_M: f32 = 1750.0;
// The mist cannot reach its density threshold above MIST_TOP_M (its body at most 1.09 less
// 0.002 a metre above -20 m). It fades in between the first two distances and stops at the third.
const MIST_TOP_M: f32 = 285.0;
const MIST_FADE_START_M: f32 = 312.0;
const MIST_FADE_END_M: f32 = 560.0;
const MIST_REACH_M: f32 = 770.0;
// The cumulus ring rises beyond the rim between its floor and its top, and fades out far away.
const RIM_RADIUS_M: f32 = 790.0;
const RING_FLOOR_M: f32 = -195.0;
const RING_TOP_M: f32 = 395.0;
const RING_FADE_START_M: f32 = 2130.0;
const RING_REACH_M: f32 = 2600.0;
// The ring takes on at most this share of its aerial colour, between the two distances.
const RING_AERIAL_MOST: f32 = 0.38;
const RING_AERIAL_START_M: f32 = 520.0;
const RING_AERIAL_END_M: f32 = 2480.0;
// The upper shell: a spherical layer about a centre under the city, seen above the horizon.
const SHELL_CENTRE_Y_M: f32 = -1950.0;
const SHELL_CENTRE: vec3<f32> = vec3<f32>(0.0, SHELL_CENTRE_Y_M, 0.0);
const SHELL_INNER_RADIUS_M: f32 = 2400.0;
const SHELL_OUTER_RADIUS_M: f32 = 2820.0;
const SHELL_HORIZON_LOW: f32 = -0.15;
const SHELL_HORIZON_HIGH: f32 = 0.025;
const TAU: f32 = 6.2831853;
// The smallest fall and slope a ray's divisions use, so level rays stay finite.
const MIN_FALL: f32 = 0.00001;
const MIN_SLOPE: f32 = 0.001;

// The study's shadow marches reach this far: 6 steps from 3 m (bank), 8 from 5 m (ring) and 7
// from 8 m (shell), each step 1.65 (1.68 for the shell) times the last. The game's shorter
// march keeps the reach and the growth.
const BANK_SHADOW_REACH_M: f32 = 88.5;
const RING_SHADOW_REACH_M: f32 = 414.9;
const SHELL_SHADOW_REACH_M: f32 = 432.6;
const SHADOW_GROWTH: f32 = 1.65;
const SHELL_SHADOW_GROWTH: f32 = 1.68;

struct Ray {
    origin_view: vec3<f32>,
    eye: vec3<f32>,
    direction: vec3<f32>,
}

// What a texel holds. `radiance` is the clouds or the steam, whichever is drawn alone. Beside the
// clouds the steam has a target of its own (STEAM_APART), which the composite filters as it does
// without them.
struct Marched {
    @location(0) radiance: vec4<f32>,
    @location(1) depth: f32,
    @if(STEAM_APART)
    @location(2) steam: vec4<f32>,
}

const CLEAR: vec4<f32> = vec4<f32>(0.0, 0.0, 0.0, 1.0);

fn noise(p: vec3<f32>) -> vec4<f32> {
    return textureSampleLevel(billows, periodic, p, 0.0);
}

// The first stride of a shadow march of `steps` strides that grow by `growth` to `reach`.
fn first_stride(reach: f32, growth: f32, steps: u32) -> f32 {
    return reach * (growth - 1.0) / (pow(growth, f32(steps)) - 1.0);
}

fn pixel_ndc(pixel: vec2<u32>, size: vec2<u32>) -> vec2<f32> {
    let uv = (vec2<f32>(pixel) + 0.5) / vec2<f32>(size);
    return vec2<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
}

// A perspective ray starts at the eye; an orthographic one at its own pixel on the near plane.
fn camera_ray(ndc: vec2<f32>) -> Ray {
    let near = weather.view_from_clip * vec4<f32>(ndc, 1.0, 1.0);
    let near_view = near.xyz / near.w;
    var origin_view = vec3<f32>(0.0);
    var direction_view = normalize(near_view);
    if weather.low_res.w > 0.5 {
        origin_view = near_view;
        direction_view = vec3<f32>(0.0, 0.0, -1.0);
    }
    let eye = (weather.world_from_view * vec4<f32>(origin_view, 1.0)).xyz;
    let direction = normalize((weather.world_from_view * vec4<f32>(direction_view, 0.0)).xyz);
    return Ray(origin_view, eye - weather.origin_time.xyz, direction);
}

fn view_point(ndc: vec2<f32>, depth: f32) -> vec3<f32> {
    let point = weather.view_from_clip * vec4<f32>(ndc, depth, 1.0);
    return point.xyz / point.w;
}

// How far the ray runs before the first opaque surface (reverse Z: 0 is the far end).
fn surface_distance(ray: Ray, ndc: vec2<f32>, depth: f32) -> f32 {
    if depth <= 0.0 {
        return NO_SURFACE;
    }
    return length(view_point(ndc, depth) - ray.origin_view);
}

// The view depth of a prepass sample: what the march stores and the upsample compares.
fn view_depth(ndc: vec2<f32>, depth: f32) -> f32 {
    if depth <= 0.0 {
        return NO_SURFACE;
    }
    return -view_point(ndc, depth).z;
}

// Light from the layers in front `front` over what lies behind it, `back`.
fn over(front: vec4<f32>, back: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(front.rgb + front.a * back.rgb, front.a * back.a);
}

// A layer's light and transmittance, faded toward clear air by the region guard's weight.
fn weighed(layer: vec4<f32>, weight: f32) -> vec4<f32> {
    return vec4<f32>(layer.rgb * weight, 1.0 - weight + weight * layer.a);
}

fn lit(colour: vec3<f32>) -> vec3<f32> {
    return colour * mix(vec3<f32>(1.0), NIGHT_TINT, weather.light.z);
}

// How far the ray runs above `ceiling` before it comes down to it: where a layer's distances
// start. NO_SURFACE when the ray stays above it.
fn scene_entry(ray: Ray, ceiling: f32) -> f32 {
    if ray.eye.y <= ceiling {
        return 0.0;
    }
    if ray.direction.y >= 0.0 {
        return NO_SURFACE;
    }
    return (ray.eye.y - ceiling) / -ray.direction.y;
}

// Whether a reach (first, last) holds anything to march.
fn spans(reach: vec2<f32>) -> bool {
    return reach.x < reach.y;
}

// ---- The low bank and the walkway veil ------------------------------------------------------

fn bank_field(p: vec3<f32>) -> f32 {
    let n = noise(p / 320.0);
    let base = 0.49 * n.r + 0.51 * n.g;
    return (-p.y - 111.0) * 0.012 + base - 0.48;
}

fn bank_density(p: vec3<f32>, time: f32) -> f32 {
    let body = bank_field(p);
    if body < -0.41 {
        return 0.0;
    }
    let curl = noise(p / 81.0 + vec3<f32>(-0.004, 0.001, 0.003) * time);
    let mist = noise((p + curl.rgb * 3.0) / 29.0 - vec3<f32>(0.009, 0.004, 0.006) * time);
    let d = body + 0.22 * (curl.b - 0.5) + 0.30 * (curl.a - 0.48) + 0.08 * (mist.b - 0.5)
        + 0.1 * (mist.a - 0.45);
    return smoothstep(-0.042, 0.175, d) * 0.174 * smoothstep(78.0, 92.0, -p.y);
}

// A short secondary march: how much sunlight survives the neighbouring lobes.
fn bank_sunlight(p: vec3<f32>) -> f32 {
    let steps = weather.sun_steps.x;
    var stride = first_stride(BANK_SHADOW_REACH_M, SHADOW_GROWTH, steps);
    var shadow = 0.0;
    var q = p;
    for (var i = 0u; i < steps; i++) {
        q += SUN * stride;
        shadow += smoothstep(-0.08, 0.21, bank_field(q)) * stride;
        stride *= SHADOW_GROWTH;
    }
    return exp(-0.21 * shadow);
}

// Where the ray runs through the bank, from its top to its floor, up to BANK_REACH_M past the
// ray's scene entry. Empty when the ray rises or meets a surface first.
fn bank_reach(ray: Ray, end: f32) -> vec2<f32> {
    if ray.direction.y >= 0.0 {
        return vec2<f32>(0.0);
    }
    let fall = max(-ray.direction.y, MIN_FALL);
    let entry = scene_entry(ray, WALKWAY_TOP_M);
    let first = max(0.0, (ray.eye.y - BANK_TOP_M) / fall);
    let last = min(end, min((ray.eye.y - BANK_FLOOR_M) / fall, entry + BANK_REACH_M));
    return vec2<f32>(first, last);
}

// The bank's warm factor (x) and aerial mix (y) at `t` on a ray with scene entry `entry`.
fn bank_colour_by_distance(t: f32, entry: f32) -> vec2<f32> {
    let past = t - entry;
    return vec2<f32>(
        BANK_WARM_LEAST + BANK_WARM_SPAN * smoothstep(BANK_WARM_START_M, BANK_WARM_END_M, past),
        smoothstep(BANK_AERIAL_START_M, BANK_AERIAL_END_M, past));
}

fn cloud_bank(ray: Ray, reach: vec2<f32>, time: f32, jitter: f32) -> vec4<f32> {
    let entry = scene_entry(ray, WALKWAY_TOP_M);
    let steps = weather.steps.x;
    let ds = (reach.y - reach.x) / f32(steps);
    let wind = BANK_WIND * time;
    var trans = 1.0;
    var light = vec3<f32>(0.0);
    for (var i = 0u; i < steps && trans > 0.003; i++) {
        let t = reach.x + (f32(i) + jitter) * ds;
        let p = ray.eye + ray.direction * t - wind;
        let veil = smoothstep(78.0, 108.0, -p.y) * (1.0 - smoothstep(102.0, 140.0, -p.y));
        let rho = bank_density(p, time) + 0.0021 * veil;
        if rho > 0.0001 {
            let altitude = smoothstep(-139.0, -80.0, p.y);
            let sun = bank_sunlight(p) * weather.light.x;
            let ambient = (0.64 + 0.58 * sun) * weather.light.y
                * mix(vec3<f32>(0.005, 0.010, 0.023), vec3<f32>(0.060, 0.085, 0.134), altitude);
            let by_distance = bank_colour_by_distance(t, entry);
            let warm = vec3<f32>(0.68, 0.313, 0.126) * sun * (0.12 + 0.88 * altitude)
                * by_distance.x;
            let colour = mix(ambient + warm, vec3<f32>(0.40, 0.223, 0.159) * weather.light.y,
                by_distance.y);
            let fade = 1.0 - smoothstep(BANK_FADE_START_M, BANK_REACH_M, t - entry);
            let absorb = 1.0 - exp(-ds * rho * fade);
            light += trans * absorb * lit(colour);
            trans *= 1.0 - absorb;
        }
    }
    return vec4<f32>(light, trans);
}

// ---- The far-cliff mist ---------------------------------------------------------------------

// The mist's window: from its fade-in to its reach past the ray's scene entry. Empty when the
// ray meets a surface first or stays above the mist.
fn mist_reach(ray: Ray, end: f32) -> vec2<f32> {
    let entry = scene_entry(ray, MIST_TOP_M);
    return vec2<f32>(entry + MIST_FADE_START_M, min(end, entry + MIST_REACH_M));
}

// Intermittent ribbons that fade in between 312 and 560 m past the scene entry.
fn cliff_mist(ray: Ray, reach: vec2<f32>, time: f32, jitter: f32) -> vec4<f32> {
    let entry = scene_entry(ray, MIST_TOP_M);
    let wind = vec3<f32>(1.05, 0.065, -0.39) * time;
    let toward = pow(max(0.0, dot(ray.direction, SUN)), 6.0);
    let steps = weather.steps.y;
    let ds = (reach.y - reach.x) / f32(steps);
    var trans = 1.0;
    var light = vec3<f32>(0.0);
    for (var i = 0u; i < steps; i++) {
        let t = reach.x + (f32(i) + jitter) * ds;
        let p = ray.eye + ray.direction * t;
        let q = p - wind;
        let n = noise(q / vec3<f32>(510.0, 210.0, 510.0));
        let body = n.r * 0.6 + n.g * 0.4 + 0.18 * (noise(q / 84.0).b - 0.5) - (p.y + 20.0) * 0.002;
        let rho = 0.0045 * smoothstep(0.48, 0.79, body)
            * smoothstep(MIST_FADE_START_M, MIST_FADE_END_M, t - entry);
        let absorb = 1.0 - exp(-ds * rho);
        let colour = mix(vec3<f32>(0.15, 0.16, 0.20) * weather.light.y,
            vec3<f32>(0.46, 0.29, 0.21) * weather.light.x, toward);
        light += trans * absorb * lit(colour);
        trans *= 1.0 - absorb;
    }
    return vec4<f32>(light, trans);
}

// ---- The rim cumulus ring -------------------------------------------------------------------

fn shell_exit(offset: vec3<f32>, ray: vec3<f32>, radius: f32) -> f32 {
    let b = dot(offset, ray);
    return sqrt(max(0.0, b * b + radius * radius - dot(offset, offset))) - b;
}

// A belt of cumulus rising out of the lower deck beyond the rim; the clear centre keeps close
// views of the windows and stairs legible.
fn tower(p: vec3<f32>, wind: vec3<f32>) -> f32 {
    let q = p - wind;
    let n = noise(q / 880.0);
    let height = (p.y - 36.0) / 300.0;
    let rim = 1.0 - smoothstep(RIM_RADIUS_M, 1080.0, length(p.xz));
    return 0.44 * n.r + 0.56 * n.g + 0.29 * (noise(q / 1980.0).b - 0.5) - 0.484
        - 0.42 * height * height - 0.48 * rim;
}

fn tower_shadow(p: vec3<f32>, wind: vec3<f32>) -> f32 {
    let steps = weather.sun_steps.x;
    var stride = first_stride(RING_SHADOW_REACH_M, SHADOW_GROWTH, steps);
    var shadow = 0.0;
    var probe = p;
    for (var j = 0u; j < steps; j++) {
        probe += SUN * stride;
        shadow += smoothstep(-0.045, 0.14, tower(probe, wind)) * stride;
        stride *= SHADOW_GROWTH;
    }
    return shadow;
}

// Where the ray runs through the ring: past the rim, under the ring's top and over its floor,
// up to RING_REACH_M past the ray's scene entry.
fn ring_reach(ray: Ray, end: f32) -> vec2<f32> {
    let entry = scene_entry(ray, RING_TOP_M);
    let horizontal = max(length(ray.direction.xz), MIN_SLOPE);
    let rim = shell_exit(vec3<f32>(ray.eye.x, 0.0, ray.eye.z),
        vec3<f32>(ray.direction.x, 0.0, ray.direction.z) / horizontal, RIM_RADIUS_M) / horizontal;
    let band_exit = select((ray.eye.y - RING_FLOOR_M) / max(MIN_SLOPE, -ray.direction.y),
        (RING_TOP_M - ray.eye.y) / max(MIN_SLOPE, ray.direction.y), ray.direction.y >= 0.0);
    return vec2<f32>(max(rim, entry), min(min(end, entry + RING_REACH_M), band_exit));
}

// The ring's aerial mix at `t` on a ray with scene entry `entry`.
fn ring_aerial_mix(t: f32, entry: f32) -> f32 {
    return RING_AERIAL_MOST * smoothstep(RING_AERIAL_START_M, RING_AERIAL_END_M, t - entry);
}

fn rim_ring(ray: Ray, reach: vec2<f32>, time: f32, jitter: f32) -> vec4<f32> {
    let entry = scene_entry(ray, RING_TOP_M);
    let wind = vec3<f32>(1.05, 0.065, -0.39) * time;
    let toward = pow(max(0.0, dot(ray.direction, SUN)), 6.0);
    let steps = weather.steps.z;
    let ds = (reach.y - reach.x) / f32(steps);
    var trans = 1.0;
    var light = vec3<f32>(0.0);
    for (var i = 0u; i < steps && trans > 0.003; i++) {
        let t = reach.x + (f32(i) + jitter) * ds;
        let p = ray.eye + ray.direction * t;
        let mass = tower(p, wind);
        if mass < -0.16 {
            continue;
        }
        let q = p - wind;
        let curl = noise(q / 184.0 + vec3<f32>(0.0, 0.001, 0.0007) * time);
        let fine = noise((q + curl.rgb * 6.0) / 56.0);
        let d = mass + (curl.r - 0.5) * 0.16 + (curl.a - 0.48) * 0.17 + (fine.b - 0.5) * 0.065
            + (fine.a - 0.48) * 0.043;
        let rho = smoothstep(-0.032, 0.128, d) * 0.071
            * (1.0 - smoothstep(RING_FADE_START_M, RING_REACH_M, t - entry));
        if rho < 0.00001 {
            continue;
        }
        let shadow = tower_shadow(p, wind);
        let edge = exp(-0.022 * shadow - 3.0 * max(d, 0.0));
        // Skylight falls off where other billows shade the volume from above.
        let cap = smoothstep(-0.075, 0.145, tower(p + vec3<f32>(0.0, 38.0, 0.0), wind))
            + smoothstep(-0.075, 0.145, tower(p + vec3<f32>(0.0, 111.0, 0.0), wind));
        let indirect = exp(-0.82 * cap - 2.0 * max(d, 0.0));
        let sky_light = smoothstep(-120.0, 240.0, p.y);
        let shade = weather.light.y * mix(vec3<f32>(0.007, 0.012, 0.026),
            vec3<f32>(0.16, 0.196, 0.275), 0.18 * sky_light + 0.71 * indirect);
        let sun = vec3<f32>(0.91, 0.42, 0.201) * weather.light.x * (0.15 + 1.1 * toward)
            * (edge + 0.24 * indirect * exp(-0.009 * shadow));
        let colour = mix(shade + sun, vec3<f32>(0.22, 0.156, 0.159) * weather.light.y,
            ring_aerial_mix(t, entry));
        let absorb = 1.0 - exp(-ds * rho);
        light += trans * absorb * lit(colour);
        trans *= 1.0 - absorb;
    }
    return vec4<f32>(light, trans);
}

// ---- The upper shell ------------------------------------------------------------------------

// A spherical layer around the city. Density and sun use world positions, so camera turns leave
// them fixed.
fn cloud_mass(p: vec3<f32>, wind: vec3<f32>) -> f32 {
    let h = (length(p - SHELL_CENTRE) - 2610.0) / 210.0;
    let q = p - wind;
    let n = noise(q / 1050.0);
    let weather_field = noise(q / 3280.0).r;
    return 0.57 * n.r + 0.43 * n.g - 0.59 + 0.54 * (weather_field - 0.5) - 0.54 * h * h;
}

fn shell_shadow(p: vec3<f32>, wind: vec3<f32>) -> f32 {
    let steps = weather.sun_steps.x;
    var stride = first_stride(SHELL_SHADOW_REACH_M, SHELL_SHADOW_GROWTH, steps);
    var shadow = 0.0;
    var probe = p;
    for (var j = 0u; j < steps; j++) {
        probe += SUN * stride;
        shadow += smoothstep(-0.075, 0.145, cloud_mass(probe, wind)) * stride;
        stride *= SHELL_SHADOW_GROWTH;
    }
    return shadow;
}

// Where the ray runs through the shell, from its inner sphere to its outer one.
fn shell_reach(ray: Ray) -> vec2<f32> {
    let offset = ray.eye - SHELL_CENTRE;
    return vec2<f32>(shell_exit(offset, ray.direction, SHELL_INNER_RADIUS_M),
        shell_exit(offset, ray.direction, SHELL_OUTER_RADIUS_M));
}

// Drawn only where the sky shows through: behind every surface, above the horizon.
fn upper_shell(ray: Ray, time: f32, jitter: f32) -> vec4<f32> {
    let fade = smoothstep(SHELL_HORIZON_LOW, SHELL_HORIZON_HIGH, ray.direction.y);
    if fade <= 0.0 {
        return CLEAR;
    }
    let toward = max(0.0, dot(ray.direction, SUN));
    let reach = shell_reach(ray);
    let wind = vec3<f32>(1.7, 0.0, 0.57) * time;
    let steps = weather.steps.w;
    let ds = (reach.y - reach.x) / f32(steps);
    var trans = 1.0;
    var light = vec3<f32>(0.0);
    for (var i = 0u; i < steps && trans > 0.004; i++) {
        let p = ray.eye + ray.direction * (reach.x + (f32(i) + jitter) * ds);
        let mass = cloud_mass(p, wind);
        if mass < -0.20 {
            continue;
        }
        let q = p - wind;
        let curl = noise(q / 286.0 + vec3<f32>(0.0, 0.001, 0.0007) * time);
        let fine = noise((q + curl.rgb * 11.0) / 94.0);
        let d = mass + (curl.r - 0.5) * 0.16 + (curl.a - 0.48) * 0.18 + (fine.b - 0.5) * 0.076
            + (fine.a - 0.48) * 0.05;
        let rho = smoothstep(-0.048, 0.16, d) * 0.057;
        if rho < 0.00001 {
            continue;
        }
        let shadow = shell_shadow(p, wind);
        let edge = exp(-0.026 * shadow - 4.1 * max(d, 0.0));
        let ambient = weather.light.y * mix(vec3<f32>(0.037, 0.053, 0.092),
            vec3<f32>(0.124, 0.15, 0.218), exp(-0.009 * shadow));
        let sun = vec3<f32>(0.84, 0.392, 0.18) * weather.light.x * (0.10 + 0.68 * pow(toward, 4.0))
            * edge;
        let colour = ambient + sun + DUSK_SKY * weather.light.y * 0.043;
        let absorb = 1.0 - exp(-ds * rho);
        light += trans * absorb * lit(colour);
        trans *= 1.0 - absorb;
    }
    return vec4<f32>(light * fade, 1.0 - fade + fade * trans);
}

// ---- The workshop steam ---------------------------------------------------------------------

// The chimneys' steam: one bounded plume above each vent of `weather.steam` (steam.rs). It climbs at
// STEAM_RISE_MS while the bank's wind carries it, so its axis bends downwind, more the higher it
// gets: about 27 m on average at the top of a 90 m plume. Gusts and two slow swings ride up it
// with the puffs, so the outline itself waves. Everything moves on the weather clock alone. It
// takes no distance fog: from far off it stands clearer than the city around it (todo-issues.md).
const STEAM_RISE_MS: f32 = 4.2;
// The radius grows from the mouth's by this much of it over the plume's height.
const STEAM_SPREAD: f32 = 7.0;
// The wind takes hold of the steam as it climbs: at the mouth it carries this share of its drift.
const STEAM_LEAN_AT_MOUTH: f32 = 0.55;
// A gust bends the plume this much further, or less, every STEAM_GUST_S seconds.
const STEAM_GUST_SHARE: f32 = 0.14;
const STEAM_GUST_S: f32 = 13.0;
// The swings, in metres at the top, along x and across it, and their periods in seconds.
const STEAM_SWAY_M: f32 = 5.0;
const STEAM_SWAY_S: f32 = 7.0;
const STEAM_SWAY_CROSS_S: f32 = 11.0;
const STEAM_SWAY_CROSS_SHARE: f32 = 0.6;
// The density is whole inside STEAM_CORE of the radius and gone at the radius, which the puffs
// push out and in. Nothing reaches beyond STEAM_BOUND_SHARE of it.
const STEAM_CORE: f32 = 0.55;
const STEAM_BOUND_SHARE: f32 = 1.6;
// The billows' noise: its rounded puffs (g, with r for a slow wander) repeat every STEAM_TILE
// mouth radii, the finer wisps (a) every STEAM_FINE_TILE of that and climb STEAM_FINE_RISE_MS
// faster. STEAM_ROUND_CELLS and STEAM_WISP_CELLS are their cells across one repeat, and the
// means are the channels' own. Each vent reads them from a place of its own.
const STEAM_TILE: f32 = 10.5;
const STEAM_FINE_TILE: f32 = 0.4;
const STEAM_FINE_RISE_MS: f32 = 1.3;
const STEAM_ROUND_CELLS: f32 = 8.0;
const STEAM_WISP_CELLS: f32 = 11.0;
const STEAM_ROUND_MEAN: f32 = 0.481;
const STEAM_WISP_MEAN: f32 = 0.478;
const STEAM_WANDER_MEAN: f32 = 0.5;
const STEAM_OWN_SHIFT: f32 = 0.013;
// How far each pushes the outline, in radii. At the mouth they push STEAM_MOUTH_PUFF as far.
const STEAM_PUFF_BIG: f32 = 1.7;
const STEAM_PUFF_FINE: f32 = 1.1;
const STEAM_WANDER: f32 = 0.5;
const STEAM_MOUTH_PUFF: f32 = 0.7;
// From STEAM_BROKEN_FROM to STEAM_BROKEN_TO of the height the plume breaks into its puffs: the
// noise level that stays steam rises with the height, from STEAM_BROKEN_LOW by
// STEAM_BROKEN_RISE, and is whole steam at STEAM_BROKEN_HIGH.
const STEAM_BROKEN_FROM: f32 = 0.15;
const STEAM_BROKEN_TO: f32 = 0.85;
const STEAM_BROKEN_LOW: f32 = 0.3;
const STEAM_BROKEN_RISE: f32 = 0.14;
const STEAM_BROKEN_HIGH: f32 = 0.66;
const STEAM_LEVEL_MEAN: f32 = 0.5;
const STEAM_BREAKS_BIG: f32 = 0.9;
const STEAM_BREAKS_FINE: f32 = 0.5;
const STEAM_BREAKS_WANDER: f32 = 0.4;
// Extinction per metre at the mouth, where it is STEAM_MOUTH_THICK times as dense, down to the
// plain density at STEAM_MOUTH_THICK_TO of the height. It thins as this power of the mouth's
// share of the radius: below 1, so slower than the plume widens. At the top, eight times the
// mouth's radius, it is 29 % of the plain density.
const STEAM_EXTINCTION: f32 = 0.34;
const STEAM_MOUTH_THICK: f32 = 1.6;
const STEAM_MOUTH_THICK_TO: f32 = 0.3;
const STEAM_THINNING: f32 = 0.6;
// It fades in over the mouth and out from this share of its height, so no bound shows an edge.
const STEAM_MOUTH_FADE_M: f32 = 1.5;
const STEAM_TOP_FADE: f32 = 0.6;
// Light: a puff's crown is STEAM_CROWN as bright and a crevice STEAM_CREVICE (the noise says
// which), the side toward the sun gains STEAM_SIDE of its light and the far side loses it, one
// probe STEAM_PROBE_RADII mouth radii toward the sun shades the steam behind other steam, and
// the mouth is STEAM_WHITE as white, down to plain at STEAM_WHITE_TO of the height.
const STEAM_CROWN: f32 = 1.2;
const STEAM_CREVICE: f32 = 0.6;
const STEAM_CROWN_BIG: f32 = 2.2;
const STEAM_CROWN_FINE: f32 = 1.4;
const STEAM_SIDE: f32 = 0.45;
const STEAM_PROBE_RADII: f32 = 0.5;
const STEAM_WHITE: f32 = 1.2;
const STEAM_WHITE_TO: f32 = 0.35;
// Below this transmittance nothing behind shows: the march stops.
const STEAM_OPAQUE: f32 = 0.02;
// The steam takes its pixel's jitter whole: each step starts where `pixel_jitter` says.
const STEAM_JITTER_WIDTH: f32 = 1.0;
const STEAM_AMBIENT: vec3<f32> = vec3<f32>(0.24, 0.255, 0.29);
const STEAM_SUNLIGHT: vec3<f32> = vec3<f32>(0.62, 0.54, 0.45);
// By night the steam is lit towards these shares of its own day light: from the moon and the sky
// the cool one, and by the mouths, from the lit halls below, the warm one, which is gone at
// STEAM_HEARTH_TO of the height. The night's light has the day's own shading and each share is
// below 1, so no point is ever brighter than by day. The shares are the owner's softer night,
// picked from the game's pictures (22/12/2026). The hour's own light stays wherever it is the
// brighter: at every point for the first two thirds of the way into the night, and to its end in
// the blue of the shaded steam by the mouths.
const STEAM_MOON_SHARE: vec3<f32> = vec3<f32>(0.2, 0.24, 0.3);
const STEAM_HEARTH_SHARE: vec3<f32> = vec3<f32>(0.25, 0.215, 0.19);
const STEAM_HEARTH_TO: f32 = 0.2;
// The camera's tonemapper (TonyMcMapface) on the steam's near-grey colours, as a cubic, and flat
// past STEAM_SHOWN_MAX. It stands in where no tonemapping pass follows. On the steam's own colours
// it is within 4 display levels of the tonemapper's table at every hour and within 3 at full
// night. The brighter steam from above (`thinning`) goes past STEAM_SHOWN_MAX: up to 17 levels off,
// on steam that covers less than half.
const STEAM_SHOWN_LINEAR: f32 = 1.047;
const STEAM_SHOWN_SQUARE: f32 = 0.671;
const STEAM_SHOWN_CUBE: f32 = 0.177;
const STEAM_SHOWN_MAX: f32 = 1.65;
// The linear brightness behind the steam at which `steam_for_display` is exact for grey steam,
// besides black: pale stone, between the city's dark roofs and its paving in the sun, so that
// neither is far off.
const STEAM_BRIGHT_BEHIND: f32 = 0.7;
// From above, what the steam covers goes by the optical depth of the whole density along the ray,
// not by its opacity, which is flat from about 3 on: nothing up to STEAM_VEIL_FROM, then
// STEAM_VEIL_BODY of what lies behind by STEAM_VEIL_KNEE (the drifting puffs) and
// STEAM_VEIL_CORE more by STEAM_VEIL_TO (the thick heart over the mouths).
const STEAM_VEIL_FROM: f32 = 0.8;
const STEAM_VEIL_KNEE: f32 = 3.0;
const STEAM_VEIL_TO: f32 = 9.0;
const STEAM_VEIL_BODY: f32 = 0.4;
const STEAM_VEIL_CORE: f32 = 0.08;

// A point of a plume: the extinction per metre, how much of a puff's crown it is (0 crevice, 1
// crown) and how far it stands toward the sun's side of the axis (-1 to 1).
struct SteamPoint {
    rho: f32,
    crown: f32,
    sunward: f32,
}

const NO_STEAM: SteamPoint = SteamPoint(0.0, 0.0, 0.0);

// Where the axis stands `above` metres over the mouth, in metres east and south of it (x, z):
// the wind's lean and its gust, and the two swings, which climb with the puffs.
// `shader_mirror::steam_axis` mirrors it.
fn steam_axis(vent: Vent, above: f32, time: f32) -> vec2<f32> {
    let s = saturate(above / vent.plume.x);
    let phase = vent.mouth.x * 0.37 + vent.mouth.z * 0.19;
    let gust = 1.0 + STEAM_GUST_SHARE * sin(TAU * time / STEAM_GUST_S + phase);
    let lean = above / STEAM_RISE_MS * mix(STEAM_LEAN_AT_MOUTH, 1.0, s) * gust;
    let carried = above / STEAM_RISE_MS - time;
    let sway = STEAM_SWAY_M * s * sin(TAU * carried / STEAM_SWAY_S + phase);
    let cross_sway = STEAM_SWAY_M * STEAM_SWAY_CROSS_SHARE * s
        * sin(TAU * carried / STEAM_SWAY_CROSS_S + 2.0 * phase);
    return BANK_WIND.xz * lean + vec2<f32>(sway, cross_sway);
}

// The straight line the bound stands about: metres of drift a metre of height.
fn steam_chord() -> vec2<f32> {
    return BANK_WIND.xz * (0.5 * (1.0 + STEAM_LEAN_AT_MOUTH) / STEAM_RISE_MS);
}

// The bound's radius at the mouth and its growth a metre of height: the widest puff, and as far
// as the bend, the gusts and the swings take the axis from the chord.
fn steam_cone(vent: Vent) -> vec2<f32> {
    let off_chord = length(BANK_WIND.xz) / STEAM_RISE_MS
        * (0.5 * (1.0 - STEAM_LEAN_AT_MOUTH) + STEAM_GUST_SHARE);
    let swing = STEAM_SWAY_M * length(vec2<f32>(1.0, STEAM_SWAY_CROSS_SHARE)) / vent.plume.x;
    let base = vent.mouth.w * STEAM_BOUND_SHARE;
    return vec2<f32>(base, base * STEAM_SPREAD / vent.plume.x + off_chord + swing);
}

// The ray's stretch inside a vent's bound: a cone about the chord, from the mouth to the
// plume's height, clipped to the first surface. It is found on the ray sheared by the chord,
// so the cone stands upright. Empty when the ray misses. `shader_mirror::steam_span` mirrors it.
fn steam_span(vent: Vent, eye: vec3<f32>, direction: vec3<f32>, end: f32) -> vec2<f32> {
    let from_mouth = eye - vent.mouth.xyz;
    var span = vec2<f32>(0.0, end);
    if abs(direction.y) > MIN_FALL {
        let mouth = -from_mouth.y / direction.y;
        let top = (vent.plume.x - from_mouth.y) / direction.y;
        span = vec2<f32>(max(span.x, min(mouth, top)), min(span.y, max(mouth, top)));
    } else if from_mouth.y < 0.0 || from_mouth.y > vent.plume.x {
        return vec2<f32>(0.0);
    }
    let chord = steam_chord();
    let cone = steam_cone(vent);
    let origin = from_mouth.xz - chord * from_mouth.y;
    let slope = direction.xz - chord * direction.y;
    let radius = cone.x + cone.y * from_mouth.y;
    let widening = cone.y * direction.y;
    // Inside the cone where a t^2 + 2 b t + c < 0.
    let a = dot(slope, slope) - widening * widening;
    let b = dot(origin, slope) - radius * widening;
    let c = dot(origin, origin) - radius * radius;
    if abs(a) > MIN_SLOPE * MIN_SLOPE {
        let disc = b * b - a * c;
        if a > 0.0 && disc <= 0.0 {
            return vec2<f32>(0.0);
        }
        let half_chord = sqrt(max(disc, 0.0));
        let near = (-b - half_chord) / a;
        let far = (-b + half_chord) / a;
        if a > 0.0 {
            span = vec2<f32>(max(span.x, near), min(span.y, far));
        } else if widening > 0.0 {
            // A ray steeper than the cone's side is inside beyond one root only.
            span.x = max(span.x, near);
        } else {
            span.y = min(span.y, far);
        }
    } else if b > 0.0 {
        span.y = min(span.y, -0.5 * c / b);
    } else if b < 0.0 {
        span.x = max(span.x, -0.5 * c / b);
    } else if c > 0.0 {
        return vec2<f32>(0.0);
    }
    return span;
}

// How much of a noise feature `cell` metres across a sample spaced `footprint` metres keeps:
// all of it from two samples a feature, none at one, so finer detail fades to its mean.
fn steam_keep(cell: f32, footprint: f32) -> f32 {
    return saturate(cell / footprint - 1.0);
}

// The plume at `p`: a cone about the bent axis that thins as it widens, its outline pushed out
// and in by puffs that climb and drift with it.
fn steam_point(vent: Vent, p: vec3<f32>, time: f32, footprint: f32) -> SteamPoint {
    let above = p.y - vent.mouth.y;
    let s = above / vent.plume.x;
    if s <= 0.0 || s >= 1.0 {
        return NO_STEAM;
    }
    let off_axis = p.xz - vent.mouth.xz - steam_axis(vent, above, time);
    let radius = vent.mouth.w * (1.0 + STEAM_SPREAD * s);
    let across = length(off_axis) / radius;
    if across >= STEAM_BOUND_SHARE {
        return NO_STEAM;
    }
    let rel = vec3<f32>(off_axis.x, above, off_axis.y);
    let own = vec3<f32>(vent.mouth.x, 0.0, vent.mouth.z) * STEAM_OWN_SHIFT;
    let tile = STEAM_TILE * vent.mouth.w;
    let fine_tile = tile * STEAM_FINE_TILE;
    let big = noise((rel - vec3<f32>(0.0, STEAM_RISE_MS * time, 0.0)) / tile + own);
    let fine = noise((rel - vec3<f32>(0.0, (STEAM_RISE_MS + STEAM_FINE_RISE_MS) * time, 0.0))
        / fine_tile + own.zyx);
    let keep = steam_keep(tile / STEAM_ROUND_CELLS, footprint);
    let lobe = (big.g - STEAM_ROUND_MEAN) * keep;
    let wander = (big.r - STEAM_WANDER_MEAN) * keep;
    let curl = (fine.a - STEAM_WISP_MEAN) * steam_keep(fine_tile / STEAM_WISP_CELLS, footprint);

    let grown = mix(STEAM_MOUTH_PUFF, 1.0, smoothstep(0.0, 2.0 * vent.mouth.w, above));
    let reach = STEAM_BOUND_SHARE - 1.0;
    let push = clamp(grown * (STEAM_PUFF_BIG * lobe + STEAM_PUFF_FINE * curl
        + STEAM_WANDER * wander), -reach, reach);
    let body = 1.0 - smoothstep(STEAM_CORE, 1.0, across - push);
    let level = STEAM_LEVEL_MEAN + STEAM_BREAKS_BIG * lobe + STEAM_BREAKS_FINE * curl
        + STEAM_BREAKS_WANDER * wander;
    let puffs = smoothstep(STEAM_BROKEN_LOW + STEAM_BROKEN_RISE * s, STEAM_BROKEN_HIGH, level);
    let broken = mix(1.0, puffs, smoothstep(STEAM_BROKEN_FROM, STEAM_BROKEN_TO, s));
    let ends = smoothstep(0.0, STEAM_MOUTH_FADE_M, above)
        * (1.0 - smoothstep(STEAM_TOP_FADE, 1.0, s));
    let thick = mix(STEAM_MOUTH_THICK, 1.0, smoothstep(0.0, STEAM_MOUTH_THICK_TO, s));
    let rho = STEAM_EXTINCTION * thick * pow(vent.mouth.w / radius, STEAM_THINNING) * body
        * broken * ends;
    let crown = saturate(0.5 + STEAM_CROWN_BIG * lobe + STEAM_CROWN_FINE * curl);
    let sunward = clamp(dot(off_axis, SUN.xz) / (radius * length(SUN.xz)), -1.0, 1.0);
    return SteamPoint(rho, crown, sunward);
}

// The sky's ambient and the low sun where the steam toward it is thin, on a puff's crown or
// crevice, whiter at the mouth; by night, the moon's side of the column and the halls' glow.
// `shader_mirror::steam_colour` mirrors it.
fn steam_colour(s: f32, crown: f32, sun_seen: f32) -> vec3<f32> {
    let white = mix(STEAM_WHITE, 1.0, smoothstep(0.0, STEAM_WHITE_TO, s));
    let shade = mix(STEAM_CREVICE, STEAM_CROWN, crown);
    let ambient = STEAM_AMBIENT * weather.steam_light.y;
    let sun = STEAM_SUNLIGHT * weather.steam_light.x * sun_seen;
    let by_hour = lit((ambient + sun) * shade * white);
    let share = mix(STEAM_HEARTH_SHARE, STEAM_MOON_SHARE, smoothstep(0.0, STEAM_HEARTH_TO, s));
    let moonlit = (STEAM_AMBIENT + STEAM_SUNLIGHT * sun_seen) * share * shade * white;
    return by_hour + weather.steam_light.z * max(moonlit - by_hour, vec3<f32>(0.0));
}

// `colour`, as bright as it is, in the evening sky's own colour, as far as the hour is dusk: by day
// and at night it stays as it is. `shader_mirror::steam_in_the_evening` mirrors it.
fn steam_in_the_evening(colour: vec3<f32>) -> vec3<f32> {
    let brightness = dot(colour, LUMINANCE);
    return mix(colour, brightness * weather.evening.rgb, weather.evening.w);
}

// The view from above brightens the steam so that it does not vanish into paving about as bright
// as itself. By night the paving is dark, so that fades out with the day.
// `shader_mirror::steam_above_light` mirrors it.
fn steam_above_light() -> f32 {
    return mix(weather.steam.thinning.w, 1.0, weather.steam_light.z);
}

// The display colour of the steam's linear `colour`.
fn steam_shown(colour: vec3<f32>) -> vec3<f32> {
    let x = min(colour, vec3<f32>(STEAM_SHOWN_MAX));
    return x * (STEAM_SHOWN_LINEAR - x * (STEAM_SHOWN_SQUARE - x * STEAM_SHOWN_CUBE));
}

// The march through one plume's span. `pixel_angle` is what a texel spans a metre away.
fn steam_plume(vent: Vent, ray: Ray, span: vec2<f32>, time: f32, jitter: f32,
    pixel_angle: f32) -> vec4<f32> {
    let steps = weather.steam.counts.y;
    let ds = (span.y - span.x) / f32(steps);
    var trans = 1.0;
    var light = vec3<f32>(0.0);
    for (var i = 0u; i < steps && trans > STEAM_OPAQUE; i++) {
        let t = span.x + (f32(i) + jitter) * ds;
        let p = ray.eye + ray.direction * t;
        let footprint = max(ds, t * pixel_angle);
        let here = steam_point(vent, p, time, footprint);
        if here.rho < 0.00001 {
            continue;
        }
        let probe = STEAM_PROBE_RADII * vent.mouth.w;
        let toward_sun = steam_point(vent, p + SUN * probe, time, footprint).rho;
        let sun_seen = exp(-toward_sun * probe) * (1.0 + STEAM_SIDE * here.sunward);
        let by_hour = steam_colour((p.y - vent.mouth.y) / vent.plume.x, here.crown, sun_seen);
        let colour = steam_in_the_evening(by_hour) * steam_above_light();
        let absorb = 1.0 - exp(-ds * here.rho * weather.steam.thinning.z);
        light += trans * absorb * colour;
        trans *= 1.0 - absorb;
    }
    return vec4<f32>(light, trans);
}

// The composited steam `front` as the camera's tilt shows it: itself up to the opening view's
// angle, and from above its own colour over only as much as its optical depth says, so the
// thinner parts clear. High's puffs then stand out; Low's longer steps draw them softer
// (`steam_keep`). `shader_mirror::steam_veil` mirrors it.
fn steam_veil(front: vec4<f32>) -> vec4<f32> {
    let thinning = weather.steam.thinning;
    let alpha = 1.0 - front.a;
    if alpha <= 0.0 {
        return front;
    }
    // A march that stopped early knows no depth past STEAM_OPAQUE's; all the way over to the
    // view from above, that is past STEAM_VEIL_TO.
    let depth = -log(max(front.a, STEAM_OPAQUE)) / thinning.z;
    let cover = STEAM_VEIL_BODY * smoothstep(STEAM_VEIL_FROM, STEAM_VEIL_KNEE, depth)
        + STEAM_VEIL_CORE * smoothstep(STEAM_VEIL_KNEE, STEAM_VEIL_TO, depth);
    return mix(front, vec4<f32>(front.rgb * (cover / alpha), 1.0 - cover), thinning.x);
}

// The finished steam as a picture that nothing tonemaps has to blend it. With HDR the camera
// shows T(light + trans * behind), T its tonemapper. Here the city behind is tonemapped already, so
// the light becomes T(light), and the transmittance the one that gives the same over
// STEAM_BRIGHT_BEHIND too: one for the three channels, from their mean.
// With the curve for T, the colours of a column's middle, mouth and crown are within 5 display
// levels of the HDR path by day and within 7 by night, over greys from black to stone as bright as
// 1.0. Over glowing windows and highlights they are further off.
// `shader_mirror::steam_for_display` mirrors it.
fn steam_for_display(front: vec4<f32>) -> vec4<f32> {
    if front.a >= 1.0 {
        return front;
    }
    let mean = dot(front.rgb, vec3<f32>(1.0 / 3.0));
    let greys = steam_shown(vec3<f32>(mean, mean + front.a * STEAM_BRIGHT_BEHIND,
        STEAM_BRIGHT_BEHIND));
    return vec4<f32>(steam_shown(front.rgb), (greys.y - greys.x) / greys.z);
}

// Every plume the ray runs through, composited in linear light from the nearest entry back, shown
// as the camera's tilt has it, and as the picture it goes into needs it.
fn steam_along(ray: Ray, end: f32, time: f32, jitter: f32) -> vec4<f32> {
    let count = weather.steam.counts.x;
    let widened = 0.5 + (jitter - 0.5) * STEAM_JITTER_WIDTH;
    let pixel_angle = 2.0 * weather.view_from_clip[1][1] / weather.low_res.y;
    var spans_of_vents: array<vec2<f32>, 8>;
    for (var i = 0u; i < count; i++) {
        spans_of_vents[i] = steam_span(weather.steam.vents[i], ray.eye, ray.direction, end);
    }
    var front = CLEAR;
    for (var done = 0u; done < count && front.a > STEAM_OPAQUE; done++) {
        var nearest = count;
        var entry = NO_SURFACE;
        for (var i = 0u; i < count; i++) {
            if spans(spans_of_vents[i]) && spans_of_vents[i].x <= entry {
                nearest = i;
                entry = spans_of_vents[i].x;
            }
        }
        if nearest == count {
            break;
        }
        let plume = steam_plume(weather.steam.vents[nearest], ray, spans_of_vents[nearest], time,
            widened, pixel_angle);
        front = over(front, plume);
        spans_of_vents[nearest] = vec2<f32>(0.0);
    }
    let seen = steam_veil(front);
    if weather.steam.counts.z != 0u {
        return steam_for_display(seen);
    }
    return seen;
}

// What a pixel nearer than every marched texel gets of their steam: the share of its ray's way
// through the vents' bounds that lies before its own surface, so a rail in front of a plume stays
// clear and one behind it is covered. None without steam. `shader_mirror::steam_share` mirrors it.
fn steam_share(ndc: vec2<f32>, surface: f32) -> f32 {
    let ray = camera_ray(ndc);
    let distance = surface_distance(ray, ndc, surface);
    var covered = 0.0;
    var total = 0.0;
    for (var i = 0u; i < weather.steam.counts.x; i++) {
        let span = steam_span(weather.steam.vents[i], ray.eye, ray.direction, NO_SURFACE);
        if spans(span) {
            covered += clamp(distance - span.x, 0.0, span.y - span.x);
            total += span.y - span.x;
        }
    }
    if total > 0.0 {
        return covered / total;
    }
    return 0.0;
}

// What a pixel nearer than every marched texel gets of their clouds: how much of its view the bank and the mist
// cover before its own surface, so a vine that hangs into the bank fades into it and a rail above it stays clear.
// Both are counted at the mean density of their height, since the composite has no texture of the clouds' shapes.
// The far towers and the upper cloud lie behind every such surface.
fn cloud_before(ndc: vec2<f32>, surface: f32) -> f32 {
    let ray = camera_ray(ndc);
    let end = surface_distance(ray, ndc, surface);
    let through_mist = 1.0 - weather.layer_weights.y * mean_mist_cover(ray, mist_reach(ray, end));
    let through_bank = 1.0 - weather.layer_weights.x * mean_bank_cover(ray, bank_reach(ray, end));
    return 1.0 - through_mist * through_bank;
}

// The bank's cover on `reach`, at the mean of `bank_density` over each height (within 0.015 a metre).
fn mean_bank_cover(ray: Ray, reach: vec2<f32>) -> f32 {
    if !spans(reach) {
        return 0.0;
    }
    let entry = scene_entry(ray, WALKWAY_TOP_M);
    let ds = (reach.y - reach.x) / 8.0;
    var optical = 0.0;
    for (var i = 0; i < 8; i++) {
        let t = reach.x + (f32(i) + 0.5) * ds;
        let y = ray.eye.y + ray.direction.y * t;
        optical += 0.174 * smoothstep(-0.25, 0.37, (-y - 111.0) * 0.012) * smoothstep(78.0, 92.0, -y)
            * (1.0 - smoothstep(BANK_FADE_START_M, BANK_REACH_M, t - entry)) * ds;
    }
    return 1.0 - exp(-optical);
}

// The mist's cover on `reach`, at the mean of `cliff_mist`'s density over each height.
fn mean_mist_cover(ray: Ray, reach: vec2<f32>) -> f32 {
    if !spans(reach) {
        return 0.0;
    }
    let entry = reach.x - MIST_FADE_START_M;
    let ds = (reach.y - reach.x) / 8.0;
    var optical = 0.0;
    for (var i = 0; i < 8; i++) {
        let t = reach.x + (f32(i) + 0.5) * ds;
        let y = ray.eye.y + ray.direction.y * t;
        optical += 0.0045 * smoothstep(0.32, 0.92, 0.48 - (y + 20.0) * 0.002)
            * smoothstep(MIST_FADE_START_M, MIST_FADE_END_M, t - entry) * ds;
    }
    return 1.0 - exp(-optical);
}

// ---- The march ------------------------------------------------------------------------------

// Where each texel starts its steps, as a share of a step. Both patterns are fixed: no temporal
// noise, so Reduce Motion stills stay still.
//
// The steam's: the study's per-pixel jitter, in a narrow band about the middle of a step.
fn pixel_jitter(pixel: vec2<u32>) -> f32 {
    let wave = fract(52.982 * fract(dot(vec2<f32>(pixel), vec2<f32>(0.06711056, 0.00583715))));
    return 0.5 + 0.32 * (wave - 0.5);
}

// The clouds': the middle of each quarter of a step, one to each texel of a 2x2 tile, so a tile
// covers the whole step and the composite's filter of exactly one tile averages the pattern out
// (home_weather_upsample.wesl). `shader_mirror::tile_jitter` mirrors it.
fn tile_jitter(pixel: vec2<u32>) -> f32 {
    let cell = pixel % 2u;
    return 0.25 * (f32((2u * cell.x + 3u * cell.y) % 4u) + 0.5);
}

// The cloud layers back to front. A layer the guard dropped (weight 0), or one the ray never
// enters, is not marched at all, so a view where nothing can draw costs little more than the rays.
fn clouds_along(ray: Ray, end: f32, jitter: f32) -> vec4<f32> {
    let time = weather.origin_time.w;
    let weights = weather.layer_weights;
    var behind = CLEAR;
    if weights.w > 0.0 && end >= NO_SURFACE {
        behind = weighed(upper_shell(ray, time, jitter), weights.w);
    }
    if weights.z > 0.0 {
        let reach = ring_reach(ray, end);
        if spans(reach) {
            behind = over(weighed(rim_ring(ray, reach, time, jitter), weights.z), behind);
        }
    }
    if weights.y > 0.0 {
        let reach = mist_reach(ray, end);
        if spans(reach) {
            behind = over(weighed(cliff_mist(ray, reach, time, jitter), weights.y), behind);
        }
    }
    if weights.x > 0.0 {
        let reach = bank_reach(ray, end);
        if spans(reach) {
            behind = over(weighed(cloud_bank(ray, reach, time, jitter), weights.x), behind);
        }
    }
    return behind;
}

// The workshop steam stands in the city, nearer than the layers beyond and below it, so it goes
// over them all, and the guard, which is theirs, does not fade it. From far and low, mist that
// lies in front of the chimneys composites behind the steam.
@if(STEAM_APART)
fn march_output(clouds: vec4<f32>, depth: f32, steam: vec4<f32>) -> Marched {
    return Marched(clouds, depth, steam);
}
@else
fn march_output(clouds: vec4<f32>, depth: f32, steam: vec4<f32>) -> Marched {
    return Marched(over(steam, clouds), depth);
}

// The low-resolution texel that belongs at `position` of the targets. By place the targets are four blocks, one for each
// place in a tile of 2 x 2, so that a picture can renew one place of every tile (home/art/weather/by_turns.rs).
@if(BY_PLACE)
fn marched_texel(position: vec2<f32>) -> vec2<u32> {
    let at = vec2<u32>(position);
    let block = (vec2<u32>(weather.low_res.xy) + 1u) / 2u;
    return (at % block) * 2u + at / block;
}
@else
fn marched_texel(position: vec2<f32>) -> vec2<u32> {
    return vec2<u32>(position);
}

@if(STEAM_APART)
struct SteamAlone {
    @location(0) steam: vec4<f32>,
    @location(1) depth: f32,
}

// The steam by itself, as `march` has it beside the clouds: for a picture that keeps some of the clouds.
@if(STEAM_APART)
@fragment
fn march_steam_alone(@builtin(position) position: vec4<f32>) -> SteamAlone {
    let low = marched_texel(position.xy);
    let full_size = textureDimensions(depth_texture);
    let scale = u32(weather.low_res.z);
    let full = min(low * scale + vec2<u32>(scale / 2u), full_size - vec2<u32>(1u));
    let ndc = pixel_ndc(full, full_size);
    let ray = camera_ray(ndc);
    let depth = textureLoad(depth_texture, vec2<i32>(full), 0);
    let end = surface_distance(ray, ndc, depth);
    return SteamAlone(steam_along(ray, end, weather.origin_time.w, pixel_jitter(low)), view_depth(ndc, depth));
}

// One low-resolution texel: the pixel of the depth prepass at its centre, marched.
@fragment
fn march(@builtin(position) position: vec4<f32>) -> Marched {
    let low = vec2<u32>(position.xy);
    let full_size = textureDimensions(depth_texture);
    let scale = u32(weather.low_res.z);
    let full = min(low * scale + vec2<u32>(scale / 2u), full_size - vec2<u32>(1u));
    let ndc = pixel_ndc(full, full_size);
    let depth = textureLoad(depth_texture, vec2<i32>(full), 0);
    let ray = camera_ray(ndc);
    let end = surface_distance(ray, ndc, depth);
    let clouds = clouds_along(ray, end, tile_jitter(low));
    let steam = steam_along(ray, end, weather.origin_time.w, pixel_jitter(low));
    return march_output(clouds, view_depth(ndc, depth), steam);
}
