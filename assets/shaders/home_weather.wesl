// The Home weather, marched at a reduced resolution (home/art/weather.rs). A port of the
// 3d_assets cliff-weather study (`weather.wgsl`): the low bank and its walkway veil, the
// far-cliff mist, the rim cumulus ring and the upper shell, with the study's winds.
// Live camera rays replace its fixed camera, Bevy's depth prepass replaces its distance pass,
// and the result stays linear: radiance in rgb and transmittance in alpha, composited by
// home_weather_upsample.wesl into the HDR target before tonemapping.
// Positions are the study's: metres, Y up, from the city root (`origin_time.xyz` in world).

// Keep in step with home_weather_upsample.wesl and `WeatherUniform` in weather.rs.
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
@group(0) @binding(2) var billows: texture_3d<f32>;
@group(0) @binding(3) var periodic: sampler;

// The layer bits of `Layers` in weather.rs.
const BANK: u32 = 1u;
const VEIL: u32 = 2u;
const MIST: u32 = 4u;
const RING: u32 = 8u;
const SHELL: u32 = 16u;

// The distance of a pixel with nothing in the depth prepass: the sky.
const NO_SURFACE: f32 = 1.0e7;
// normalize(-0.92, 0.18, -0.33): the study's low western sun.
const SUN: vec3<f32> = vec3<f32>(-0.92570, 0.18112, -0.33205);
const SHELL_CENTRE: vec3<f32> = vec3<f32>(0.0, -1950.0, 0.0);
// The colour of the sky behind the shell, for its faint sky light (the study's twilight).
const DUSK_SKY: vec3<f32> = vec3<f32>(0.30, 0.20, 0.21);
// What the night does to every layer's colour: dimmer and bluer.
const NIGHT_TINT: vec3<f32> = vec3<f32>(0.45, 0.55, 0.85);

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

fn shows(layer: u32) -> bool {
    return (weather.sun_layers.y & layer) != 0u;
}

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

// The view depth the upsample compares against its own pixel's.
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

fn lit(colour: vec3<f32>) -> vec3<f32> {
    return colour * mix(vec3<f32>(1.0), NIGHT_TINT, weather.light.z);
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
    let steps = weather.sun_layers.x;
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

fn cloud_bank(ray: Ray, end: f32, time: f32, jitter: f32) -> vec4<f32> {
    let fall = max(-ray.direction.y, 0.00001);
    let first = max(0.0, (ray.eye.y + 78.0) / fall);
    let last = min(end, min((ray.eye.y + 198.0) / fall, 1500.0));
    if ray.direction.y >= 0.0 || first >= last {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let veil_share = select(0.0, 1.0, shows(VEIL));
    let steps = weather.steps.x;
    let ds = (last - first) / f32(steps);
    let wind = vec3<f32>(1.17, 0.0, -0.43) * time;
    var trans = 1.0;
    var light = vec3<f32>(0.0);
    for (var i = 0u; i < steps && trans > 0.003; i++) {
        let t = first + (f32(i) + jitter) * ds;
        let p = ray.eye + ray.direction * t - wind;
        let veil = smoothstep(78.0, 108.0, -p.y) * (1.0 - smoothstep(102.0, 140.0, -p.y));
        let rho = bank_density(p, time) + 0.0021 * veil * veil_share;
        if rho > 0.0001 {
            let altitude = smoothstep(-139.0, -80.0, p.y);
            let sun = bank_sunlight(p) * weather.light.x;
            let ambient = (0.64 + 0.58 * sun) * weather.light.y
                * mix(vec3<f32>(0.005, 0.010, 0.023), vec3<f32>(0.060, 0.085, 0.134), altitude);
            let warm = vec3<f32>(0.68, 0.313, 0.126) * sun * (0.12 + 0.88 * altitude)
                * (0.055 + 0.84 * smoothstep(205.0, 790.0, t));
            let colour = mix(ambient + warm, vec3<f32>(0.40, 0.223, 0.159) * weather.light.y,
                smoothstep(575.0, 1750.0, t));
            let absorb = 1.0 - exp(-ds * rho * (1.0 - smoothstep(800.0, 1500.0, t)));
            light += trans * absorb * lit(colour);
            trans *= 1.0 - absorb;
        }
    }
    return vec4<f32>(light, trans);
}

// ---- The far-cliff mist ---------------------------------------------------------------------

// Intermittent ribbons that fade in between 312 and 560 m from the viewer.
fn cliff_mist(ray: Ray, end: f32, time: f32, jitter: f32) -> vec4<f32> {
    let wind = vec3<f32>(1.05, 0.065, -0.39) * time;
    let toward = pow(max(0.0, dot(ray.direction, SUN)), 6.0);
    let steps = weather.steps.y;
    let stop = min(770.0, end);
    let ds = stop / f32(steps);
    var trans = 1.0;
    var light = vec3<f32>(0.0);
    for (var i = 0u; i < steps; i++) {
        let t = ds * (f32(i) + jitter);
        let p = ray.eye + ray.direction * t;
        let q = p - wind;
        let n = noise(q / vec3<f32>(510.0, 210.0, 510.0));
        let body = n.r * 0.6 + n.g * 0.4 + 0.18 * (noise(q / 84.0).b - 0.5) - (p.y + 20.0) * 0.002;
        let rho = 0.0045 * smoothstep(0.48, 0.79, body) * smoothstep(312.0, 560.0, t);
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
    let rim = 1.0 - smoothstep(790.0, 1080.0, length(p.xz));
    return 0.44 * n.r + 0.56 * n.g + 0.29 * (noise(q / 1980.0).b - 0.5) - 0.484
        - 0.42 * height * height - 0.48 * rim;
}

fn tower_shadow(p: vec3<f32>, wind: vec3<f32>) -> f32 {
    let steps = weather.sun_layers.x;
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

fn rim_ring(ray: Ray, end: f32, time: f32, jitter: f32) -> vec4<f32> {
    let wind = vec3<f32>(1.05, 0.065, -0.39) * time;
    let toward = pow(max(0.0, dot(ray.direction, SUN)), 6.0);
    let limit = min(2600.0, end);
    let horizontal = max(length(ray.direction.xz), 0.001);
    let start = shell_exit(vec3<f32>(ray.eye.x, 0.0, ray.eye.z),
        vec3<f32>(ray.direction.x, 0.0, ray.direction.z) / horizontal, 790.0) / horizontal;
    let last = min(limit, select((ray.eye.y + 195.0) / max(0.001, -ray.direction.y),
        (395.0 - ray.eye.y) / max(0.001, ray.direction.y), ray.direction.y >= 0.0));
    if start >= last {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let steps = weather.steps.z;
    let ds = (last - start) / f32(steps);
    var trans = 1.0;
    var light = vec3<f32>(0.0);
    for (var i = 0u; i < steps && trans > 0.003; i++) {
        let t = start + (f32(i) + jitter) * ds;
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
        let rho = smoothstep(-0.032, 0.128, d) * 0.071 * (1.0 - smoothstep(2130.0, 2600.0, t));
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
    let steps = weather.sun_layers.x;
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

// Drawn only where the sky shows through: behind every surface.
fn upper_shell(ray: Ray, time: f32, jitter: f32) -> vec4<f32> {
    let fade = smoothstep(-0.15, 0.025, ray.direction.y);
    if fade <= 0.0 {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let toward = max(0.0, dot(ray.direction, SUN));
    let first = shell_exit(ray.eye - SHELL_CENTRE, ray.direction, 2400.0);
    let last = shell_exit(ray.eye - SHELL_CENTRE, ray.direction, 2820.0);
    let wind = vec3<f32>(1.7, 0.0, 0.57) * time;
    let steps = weather.steps.w;
    let ds = (last - first) / f32(steps);
    var trans = 1.0;
    var light = vec3<f32>(0.0);
    for (var i = 0u; i < steps && trans > 0.004; i++) {
        let p = ray.eye + ray.direction * (first + (f32(i) + jitter) * ds);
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

// ---- The march ------------------------------------------------------------------------------

// The study's fixed per-pixel jitter: no temporal noise, so Reduce Motion stills stay still.
fn pixel_jitter(pixel: vec2<u32>) -> f32 {
    let wave = fract(52.982 * fract(dot(vec2<f32>(pixel), vec2<f32>(0.06711056, 0.00583715))));
    return 0.5 + 0.32 * (wave - 0.5);
}

fn weather_along(ray: Ray, end: f32, jitter: f32) -> vec4<f32> {
    let time = weather.origin_time.w;
    let clear = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    var behind = clear;
    if shows(SHELL) && end >= NO_SURFACE {
        behind = upper_shell(ray, time, jitter);
    }
    if shows(RING) {
        behind = over(rim_ring(ray, end, time, jitter), behind);
    }
    if shows(MIST) {
        behind = over(cliff_mist(ray, end, time, jitter), behind);
    }
    if shows(BANK) {
        behind = over(cloud_bank(ray, end, time, jitter), behind);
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
