// The Home weather, marched at a reduced resolution (home/art/weather.rs). A port of the
// 3d_assets cliff-weather study (`weather.wgsl`): the low bank and its walkway veil, the
// far-cliff mist, the rim cumulus ring and the upper shell, with the study's winds.
// Live camera rays replace its fixed camera, Bevy's depth prepass replaces its distance pass,
// and the result stays linear: radiance in rgb and transmittance in alpha, composited by
// home_weather_upsample.wesl into the HDR target before tonemapping.
// Positions are the study's: metres, Y up, from the city root (`origin_time.xyz` in world).
//
// Distances. The study measured its fades and march caps from a camera at walkway height.
// Here each layer measures them from where the ray comes down to the layer's ceiling
// (`scene_entry`): the highest point the layer reaches, and never lower than the study's
// highest camera (WALKWAY_TOP_M). A study camera stands under every ceiling and sees the
// study's own distances; Home's orbit camera, a kilometre up, sees each layer as a camera at
// walkway height on its own ray would. Aerial colour still grows with the distance from the eye.
//
// This module also holds what the upsample imports: the uniform, the depth prepass,
// `pixel_ndc`, `view_depth` and `NO_SURFACE`. weather.rs mirrors the reach functions and keeps
// every `const NAME: f32` here equal to its own (`the_shaders_keep_the_rust_constants`).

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
}

// Keep in step with `WeatherUniform` in weather.rs.
struct Weather {
    view_from_clip: mat4x4<f32>,
    world_from_view: mat4x4<f32>,
    origin_time: vec4<f32>,
    light: vec4<f32>,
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
// The low bank's wind, in metres a second. The workshop steam leans and drifts on it too.
const BANK_WIND: vec3<f32> = vec3<f32>(1.17, 0.0, -0.43);

// The study's highest camera: the bank's distances count from here (its own top is lower).
const WALKWAY_TOP_M: f32 = 45.0;
// The low bank lies between its top and its floor; it fades out between the two distances.
const BANK_TOP_M: f32 = -78.0;
const BANK_FLOOR_M: f32 = -198.0;
const BANK_FADE_START_M: f32 = 800.0;
const BANK_REACH_M: f32 = 1500.0;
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
// The upper shell: a spherical layer about a centre under the city, seen above the horizon.
const SHELL_CENTRE_Y_M: f32 = -1950.0;
const SHELL_CENTRE: vec3<f32> = vec3<f32>(0.0, SHELL_CENTRE_Y_M, 0.0);
const SHELL_INNER_RADIUS_M: f32 = 2400.0;
const SHELL_OUTER_RADIUS_M: f32 = 2820.0;
const SHELL_HORIZON_LOW: f32 = -0.15;
const SHELL_HORIZON_HIGH: f32 = 0.025;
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

struct Marched {
    @location(0) radiance: vec4<f32>,
    @location(1) depth: f32,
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
            let warm = vec3<f32>(0.68, 0.313, 0.126) * sun * (0.12 + 0.88 * altitude)
                * (0.055 + 0.84 * smoothstep(205.0, 790.0, t));
            let colour = mix(ambient + warm, vec3<f32>(0.40, 0.223, 0.159) * weather.light.y,
                smoothstep(575.0, 1750.0, t));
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
            0.38 * smoothstep(520.0, 2480.0, t));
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

// The vats' steam: one bounded plume above each vent of `weather.steam` (steam.rs). It climbs at
// STEAM_RISE_MS while the bank's wind carries it, so its axis leans by the wind times the time it
// has been rising: about 30 m at the top of a 100 m plume. It takes no distance fog: from far off
// it stands clearer than the city around it (todo-issues.md).
const STEAM_RISE_MS: f32 = 4.2;
// How much wider than the mouth the plume is at its top, in mouth radii.
const STEAM_SPREAD: f32 = 2.2;
// The share of the radius that is full, and how far the coarse and the fine noise pull the edge.
const STEAM_CORE: f32 = 0.35;
const STEAM_TURBULENCE: f32 = 1.0;
const STEAM_FINE: f32 = 0.4;
// The bound's radius in plume radii: the widest the noise above can pull the edge.
const STEAM_BOUND_SHARE: f32 = 1.7;
// The billows' tile sizes of the two noises.
const STEAM_COARSE_M: f32 = 80.0;
const STEAM_FINE_M: f32 = 30.0;
// The noise level that becomes steam, rising with height, so the plume breaks into puffs; near
// the mouth, up to STEAM_BREAK_UP of the height, it is still whole.
const STEAM_PUFF_LOW: f32 = 0.3;
const STEAM_PUFF_RISE: f32 = 0.04;
const STEAM_PUFF_HIGH: f32 = 0.62;
const STEAM_BREAK_UP: f32 = 0.2;
// Extinction per metre at the mouth. It thins as this power of the mouth's share of the radius:
// below 1, so the wide top stays thick.
const STEAM_EXTINCTION: f32 = 0.36;
const STEAM_THINNING: f32 = 0.6;
// It fades in over the mouth and out from this share of its height, so no bound shows an edge.
const STEAM_MOUTH_FADE_M: f32 = 1.5;
const STEAM_TOP_FADE: f32 = 0.88;
// The ambient light's share at the mouth, growing to all of it at the top.
const STEAM_BASE_SHADE: f32 = 0.75;
// One probe toward the sun shades the steam behind other steam.
const STEAM_SHADOW_STEP_M: f32 = 6.0;
// Below this transmittance nothing behind shows: the march stops.
const STEAM_OPAQUE: f32 = 0.02;
// The bank's jitter, widened: fewer steps cross each plume, and banding would show.
const STEAM_JITTER_WIDTH: f32 = 2.0;
const STEAM_AMBIENT: vec3<f32> = vec3<f32>(0.18, 0.19, 0.22);
const STEAM_SUNLIGHT: vec3<f32> = vec3<f32>(0.38, 0.32, 0.26);
// The camera's tonemapper (TonyMcMapface) on the steam's near-grey colours, as a cubic, up to
// the brightest of them. It stands in where no tonemapping pass follows, so the steam looks the
// same with and without HDR: within 3 display levels of the tonemapper's table.
const STEAM_SHOWN_LINEAR: f32 = 1.084;
const STEAM_SHOWN_SQUARE: f32 = 0.861;
const STEAM_SHOWN_CUBE: f32 = 0.345;
const STEAM_SHOWN_MAX: f32 = 1.2;

// The ray's stretch inside a vent's bound: a cylinder about the leaning axis, from the mouth to
// the plume's height, clipped to the first surface. It is found on the ray sheared by the lean,
// so the axis stands upright. Empty when the ray misses. `shader_mirror::steam_span` mirrors it.
fn steam_span(vent: Vent, eye: vec3<f32>, direction: vec3<f32>, end: f32) -> vec2<f32> {
    let lean = BANK_WIND.xz / STEAM_RISE_MS;
    let from_mouth = eye - vent.mouth.xyz;
    let origin = from_mouth.xz - lean * from_mouth.y;
    let slope = direction.xz - lean * direction.y;
    let radius = vent.mouth.w * (1.0 + STEAM_SPREAD) * STEAM_BOUND_SHARE;
    let a = dot(slope, slope);
    let b = dot(origin, slope);
    let c = dot(origin, origin) - radius * radius;
    var span = vec2<f32>(0.0, end);
    if a > MIN_SLOPE * MIN_SLOPE {
        let disc = b * b - a * c;
        if disc <= 0.0 {
            return vec2<f32>(0.0);
        }
        let half_chord = sqrt(disc);
        span = vec2<f32>(max(span.x, (-b - half_chord) / a), min(span.y, (-b + half_chord) / a));
    } else if c > 0.0 {
        return vec2<f32>(0.0);
    }
    if abs(direction.y) > MIN_FALL {
        let mouth = -from_mouth.y / direction.y;
        let top = (vent.plume.x - from_mouth.y) / direction.y;
        span = vec2<f32>(max(span.x, min(mouth, top)), min(span.y, max(mouth, top)));
    } else if from_mouth.y < 0.0 || from_mouth.y > vent.plume.x {
        return vec2<f32>(0.0);
    }
    return span;
}

// The extinction per metre at `p`: a cone about the leaning axis that thins as it widens, its
// noise carried up and downwind.
fn steam_density(vent: Vent, p: vec3<f32>, time: f32) -> f32 {
    let above = p.y - vent.mouth.y;
    let s = above / vent.plume.x;
    if s <= 0.0 || s >= 1.0 {
        return 0.0;
    }
    let axis = vent.mouth.xz + BANK_WIND.xz * (above / STEAM_RISE_MS);
    let radius = vent.mouth.w * (1.0 + STEAM_SPREAD * s);
    let across = length(p.xz - axis) / radius;
    if across >= STEAM_BOUND_SHARE {
        return 0.0;
    }
    let q = p - (BANK_WIND + vec3<f32>(0.0, STEAM_RISE_MS, 0.0)) * time;
    let coarse = noise(q / STEAM_COARSE_M).r;
    let fine = noise(q / STEAM_FINE_M).b;
    let edge = across + STEAM_TURBULENCE * (coarse - 0.5) + STEAM_FINE * (fine - 0.5);
    let body = 1.0 - smoothstep(STEAM_CORE, 1.0, edge);
    let puffs = smoothstep(STEAM_PUFF_LOW + STEAM_PUFF_RISE * s, STEAM_PUFF_HIGH,
        0.6 * coarse + 0.4 * fine);
    let broken = mix(1.0, puffs, smoothstep(0.0, STEAM_BREAK_UP, s));
    let ends = smoothstep(0.0, STEAM_MOUTH_FADE_M, above)
        * (1.0 - smoothstep(STEAM_TOP_FADE, 1.0, s));
    return STEAM_EXTINCTION * pow(vent.mouth.w / radius, STEAM_THINNING) * body * broken * ends;
}

// The sky's ambient, brighter up the plume, and the low sun where the steam toward it is thin.
fn steam_colour(s: f32, sun_seen: f32) -> vec3<f32> {
    let ambient = STEAM_AMBIENT * weather.light.y * mix(STEAM_BASE_SHADE, 1.0, s);
    let sun = STEAM_SUNLIGHT * weather.light.x * sun_seen;
    return lit(ambient + sun);
}

// The display colour of the steam's linear `colour`.
fn steam_shown(colour: vec3<f32>) -> vec3<f32> {
    let x = min(colour, vec3<f32>(STEAM_SHOWN_MAX));
    return x * (STEAM_SHOWN_LINEAR - x * (STEAM_SHOWN_SQUARE - x * STEAM_SHOWN_CUBE));
}

fn steam_plume(vent: Vent, ray: Ray, span: vec2<f32>, time: f32, jitter: f32) -> vec4<f32> {
    let steps = weather.steam.counts.y;
    let ds = (span.y - span.x) / f32(steps);
    var trans = 1.0;
    var light = vec3<f32>(0.0);
    for (var i = 0u; i < steps && trans > STEAM_OPAQUE; i++) {
        let p = ray.eye + ray.direction * (span.x + (f32(i) + jitter) * ds);
        let rho = steam_density(vent, p, time);
        if rho < 0.00001 {
            continue;
        }
        let toward_sun = steam_density(vent, p + SUN * STEAM_SHADOW_STEP_M, time);
        var colour = steam_colour((p.y - vent.mouth.y) / vent.plume.x,
            exp(-toward_sun * STEAM_SHADOW_STEP_M));
        if weather.steam.counts.z != 0u {
            colour = steam_shown(colour);
        }
        let absorb = 1.0 - exp(-ds * rho);
        light += trans * absorb * colour;
        trans *= 1.0 - absorb;
    }
    return vec4<f32>(light, trans);
}

// Every plume the ray runs through, composited from the nearest entry back.
fn steam_along(ray: Ray, end: f32, time: f32, jitter: f32) -> vec4<f32> {
    let count = weather.steam.counts.x;
    let widened = 0.5 + (jitter - 0.5) * STEAM_JITTER_WIDTH;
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
            widened);
        front = over(front, plume);
        spans_of_vents[nearest] = vec2<f32>(0.0);
    }
    return front;
}

// ---- The march ------------------------------------------------------------------------------

// The study's fixed per-pixel jitter: no temporal noise, so Reduce Motion stills stay still.
fn pixel_jitter(pixel: vec2<u32>) -> f32 {
    let wave = fract(52.982 * fract(dot(vec2<f32>(pixel), vec2<f32>(0.06711056, 0.00583715))));
    return 0.5 + 0.32 * (wave - 0.5);
}

// The layers back to front. A layer the guard dropped (weight 0), or one the ray never enters,
// is not marched at all, so a view where nothing can draw costs little more than the rays. The
// workshop steam stands in the city, nearer than the layers beyond and below it, so it goes over
// them all, and the guard, which is theirs, does not fade it. From far and low, mist that lies in
// front of the vats composites behind the steam.
fn weather_along(ray: Ray, end: f32, jitter: f32) -> vec4<f32> {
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
    if weather.steam.counts.x > 0u {
        behind = over(steam_along(ray, end, time, jitter), behind);
    }
    return behind;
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
    return Marched(weather_along(ray, end, pixel_jitter(low)), view_depth(ndc, depth));
}
