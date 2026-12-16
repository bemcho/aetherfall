// Home-only unlit artwork. The built-in Bevy 0.20 mesh vertex stage supplies
// world position and UV; SkyUniform in home/art/sky.rs supplies the palette inputs.

struct Surface {
    @builtin(position) position: vec4<f32>,
    @location(0) world_position: vec4<f32>,
    @location(2) uv: vec2<f32>,
}

struct SkyUniform {
    kind: u32,
    seed: f32,
    phase: f32,
    opacity: f32,
    size_m: f32,
    cliff_base_m: f32,
    cliff_fade_m: f32,
    haze: f32,
    waterfall_uv: vec4<f32>,
    daylight: f32,
}

// Prefix of Bevy's view uniform through world_position.
struct View {
    clip_from_world: mat4x4<f32>,
    unjittered_clip_from_world: mat4x4<f32>,
    world_from_clip: mat4x4<f32>,
    world_from_view: mat4x4<f32>,
    view_from_world: mat4x4<f32>,
    clip_from_view: mat4x4<f32>,
    view_from_clip: mat4x4<f32>,
    world_position: vec3<f32>,
    exposure: f32,
}

@group(3) @binding(0) var<uniform> layer: SkyUniform;
@group(3) @binding(1) var cloud_art: texture_2d<f32>;
@group(3) @binding(2) var cloud_sampler: sampler;
@group(0) @binding(0) var<uniform> view: View;
// The Rust pipeline chooses the entry point matching the view's depth binding.
@group(0) @binding(20) var depth_single: texture_depth_2d;
@group(0) @binding(20) var depth_msaa: texture_depth_multisampled_2d;

const STORM: u32 = 0u;
const ISLAND: u32 = 1u;
const WATERFALL: u32 = 2u;
const CLOUD: u32 = 3u;
const LIGHT_DIR: vec2<f32> = vec2<f32>(-0.6, -0.8);
const HAZE_BLUE: vec3<f32> = vec3<f32>(0.100, 0.134, 0.173);

// Hash integer lattice points. With a floating-point hash, fused operations
// can give the same corner different values on opposite sides of a cell.
fn hash21(p: vec2<f32>) -> f32 {
    let cell = bitcast<vec2<u32>>(vec2<i32>(p));
    let state = cell.x * 1597334677u + cell.y * 3812015801u + 2891336453u;
    let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return f32((word >> 22u) ^ word) * (1.0 / 4294967296.0);
}

fn value_noise(p: vec2<f32>) -> f32 {
    let cell = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let top = mix(hash21(cell), hash21(cell + vec2<f32>(1.0, 0.0)), u.x);
    let bottom = mix(
        hash21(cell + vec2<f32>(0.0, 1.0)),
        hash21(cell + vec2<f32>(1.0, 1.0)),
        u.x,
    );
    return mix(top, bottom, u.y);
}

fn fbm(p: vec2<f32>) -> f32 {
    var sum = 0.0;
    var amplitude = 0.5;
    var q = p;
    for (var i = 0; i < 5; i++) {
        sum += amplitude * value_noise(q);
        // Turn each octave to avoid a dominant horizontal or vertical grain.
        q = vec2<f32>(0.8 * q.x - 0.6 * q.y, 0.6 * q.x + 0.8 * q.y) * 2.03 + vec2<f32>(17.1, 9.2);
        amplitude *= 0.5;
    }
    return sum;
}

// The painting is sRGB. Sampling gives linear colour, so dim its warm
// highlights more than the blue shadows as the Table sun goes down.
fn sky_light(color: vec3<f32>) -> vec3<f32> {
    let night = color * vec3<f32>(0.064, 0.12, 0.26) + vec3<f32>(0.006, 0.009, 0.022);
    return mix(night, color, layer.daylight);
}

fn painted_clouds(uv: vec2<f32>) -> vec3<f32> {
    return textureSampleLevel(cloud_art, cloud_sampler, uv, 0.0).rgb;
}

fn storm_color(ray: vec3<f32>) -> vec3<f32> {
    if textureDimensions(cloud_art, 0).x == 1u {
        // Bevy binds a single white texel until the painting is available.
        let dome = ray.xz / max(0.1, 1.0 - ray.y);
        let bank = fbm(dome * 6.5 + vec2<f32>(6.0, 12.0));
        let dusk = exp(-abs(ray.y + 0.045) * 5.2);
        let haze = mix(HAZE_BLUE, vec3<f32>(0.35, 0.34, 0.41), bank);
        return haze + vec3<f32>(0.82, 0.37, 0.12) * dusk * (1.0 - bank);
    }

    // A continuous direction projection keeps the horizon fixed through
    // north and a full orbit. The reverse view favours the cooler bank.
    let east = ray.x * 0.49 / (0.72 + 0.28 * abs(ray.x));
    let horizon = vec2<f32>(
        0.5 + east + 0.15 * max(ray.z, 0.0) * (1.0 - abs(ray.x)),
        0.51 - 0.49 * tanh(2.0 * ray.y),
    );
    // Looking straight down, map both axes of the lower cloud deck instead
    // of stretching the final row of the horizon across the entire view.
    let below = vec2<f32>(0.47, 0.78) + ray.xz * vec2<f32>(0.54, 0.24);
    return mix(painted_clouds(horizon), painted_clouds(below), smoothstep(0.28, 0.78, -ray.y));
}

fn storm_plate(ray: vec3<f32>) -> vec4<f32> {
    // The painting's ring is above the highest legal sightline. Project the
    // Scar at 3.4–7.5 degrees in world space, below the 10.5 degree limit.
    let distance_to_ring = abs(ray.y - 0.095 + 0.035 * ray.x);
    let width = max(fwidth(distance_to_ring), 0.0007);
    let core = 1.0 - smoothstep(0.0007, 0.0007 + width, distance_to_ring);
    let dust = exp(-distance_to_ring * 145.0);
    let scar = vec3<f32>(0.71, 0.79, 0.93) * (0.32 * core + 0.09 * dust);
    return vec4<f32>(sky_light(storm_color(ray)) + scar * (1.0 - layer.daylight), 1.0);
}

struct IslandLip {
    top: f32,
    ridge: f32,
    strata: f32,
}

fn island_lip(u: f32, seed: f32) -> IslandLip {
    let shoulder = abs(u * 2.0 - 1.0);
    let ridge = value_noise(vec2<f32>(u * 9.0, seed * 5.2));
    let strata = value_noise(vec2<f32>(u * 26.0, seed));
    let top = 0.16 + 0.13 * shoulder + 0.12 * ridge + 0.025 * strata;
    return IslandLip(top, ridge, strata);
}

fn island_card(uv: vec2<f32>) -> vec4<f32> {
    let seed = layer.seed;
    let x = uv.x * 2.0 - 1.0;
    let lip = island_lip(uv.x, seed);
    let keel = mix(-0.26, 0.26, hash21(vec2<f32>(seed, 2.0)));
    let bottom = 0.92 - 0.63 * abs(x - keel) + (lip.strata - 0.5) * 0.09;
    if abs(x) > 0.95 || uv.y < lip.top || uv.y > bottom {
        discard;
    }
    let rock = mix(
        vec3<f32>(0.045, 0.048, 0.057),
        vec3<f32>(0.089, 0.084, 0.076),
        smoothstep(0.22, 0.68, fbm(uv * vec2<f32>(26.0, 5.0) + vec2<f32>(seed))),
    );
    let rim = 1.0 - smoothstep(lip.top + 0.025, lip.top + 0.073, uv.y);
    let grass = vec3<f32>(0.105, 0.121, 0.104) * (0.65 + 0.47 * lip.ridge);
    return vec4<f32>(mix(mix(rock, grass, rim), HAZE_BLUE, layer.haze), 1.0);
}

fn waterfall_strip(uv: vec2<f32>) -> vec4<f32> {
    let island_uv = layer.waterfall_uv.xy + uv * layer.waterfall_uv.zw;
    let lip = island_lip(island_uv.x, layer.seed);
    // UV y increases downwards; subtracting phase carries the breaks below the lip.
    let down = (island_uv.y - lip.top) / layer.waterfall_uv.w;
    let falling = down - layer.phase;
    let across = uv.x - 0.5;
    let strand_x = across * 5.0 + layer.seed * 0.31;
    let footprint = fwidth(strand_x);
    let ridge = 1.0 - smoothstep(0.11, 0.30, abs(fract(strand_x) - 0.5));
    // Blend toward average coverage when a strand is too narrow to resolve.
    let strands = mix(ridge, 0.41, smoothstep(0.25, 0.80, footprint));
    let streak = value_noise(vec2<f32>(strand_x, falling * 14.0));
    let breaks = mix(0.83, smoothstep(0.20, 0.68, streak), smoothstep(0.02, 0.16, down));
    let span = mix(0.45, 0.20, smoothstep(0.08, 0.56, down));
    let core = 1.0 - smoothstep(0.55 * span, span, abs(across));
    let water = smoothstep(0.0, 0.013, down) * (1.0 - smoothstep(0.32, 0.65, down))
        * core * (0.08 + 0.92 * strands * breaks);

    // Dissolve the narrow tail into soft spray within the same strip (~220 m of fall).
    let spread = mix(0.20, 0.46, smoothstep(0.35, 0.70, down));
    let mist_edge = 1.0 - smoothstep(0.13 * spread, spread, abs(across - 0.02));
    let wisps = value_noise(vec2<f32>(across * 5.0 + layer.seed, (down - layer.phase * 0.4) * 10.0));
    let mist = 0.23 * smoothstep(0.35, 0.59, down) * (1.0 - smoothstep(0.59, 0.78, down))
        * mist_edge * mix(0.30, 0.90, wisps);
    let tint = mix(vec3<f32>(0.21, 0.30, 0.35), vec3<f32>(0.59, 0.68, 0.69), streak);
    let color = mix(tint, HAZE_BLUE * 1.8, mist / max(water + mist, 0.001));
    return vec4<f32>(color, layer.opacity * (water + mist));
}

fn cloud_plane(uv: vec2<f32>) -> vec4<f32> {
    let centred = uv - vec2<f32>(0.5);
    let local_metres = centred * layer.size_m;
    let drift_m = vec2<f32>(layer.phase, layer.phase * 0.22);
    let cell_m = mix(650.0, 390.0, layer.seed);
    let p = (local_metres + drift_m) / cell_m + vec2<f32>(41.0, 13.0) * layer.seed;
    // Drift detail through the two parallax layers. Keep the eddy itself
    // anchored to the deck so it cannot slide out of frame over time.
    let centre = mix(vec2<f32>(-840.0, -620.0), vec2<f32>(960.0, 360.0), layer.seed);
    let delta = (local_metres - centre) / vec2<f32>(1500.0, 1050.0);
    let spin = 2.8 * exp(-dot(delta, delta));
    let rotated = vec2<f32>(delta.x * cos(spin) - delta.y * sin(spin),
                            delta.x * sin(spin) + delta.y * cos(spin));
    let billow = p + (rotated - delta) * 2.0;
    let density = fbm(billow);
    let body = smoothstep(0.39, 0.74, density);
    let slope = density - fbm(billow + LIGHT_DIR * 0.20);
    let lit = smoothstep(-0.15, 0.22, slope);
    let shadow = vec3<f32>(0.126, 0.105, 0.15);
    let crest = mix(vec3<f32>(0.89, 0.47, 0.22), vec3<f32>(1.0, 0.78, 0.59), layer.seed);
    let tint = mix(shadow, crest, lit);
    let opacity_at_edge = 1.0 - smoothstep(0.62, 1.0, length(centred) * 2.0);
    return vec4<f32>(sky_light(tint), body * opacity_at_edge * layer.opacity * 0.65);
}

fn shade_surface(surface: Surface) -> vec4<f32> {
    let uv = surface.uv;
    switch layer.kind {
        case STORM: { return storm_plate(normalize(surface.world_position.xyz - view.world_position)); }
        case ISLAND: { return island_card(uv); }
        case WATERFALL: { return waterfall_strip(uv); }
        default: { return cloud_plane(uv); }
    }
}

// `opaque_depth` is reverse-Z: 0 where nothing opaque was drawn, larger when closer.
fn cliff_contact(surface: Surface, opaque_depth: f32) -> f32 {
    if opaque_depth <= 0.0 {
        return 1.0;
    }
    // Perspective reverse-Z stores near / view depth. Reconstruct the opaque
    // point along the cloud ray so the height fade stays continuous at contact.
    let height = view.world_position.y + (surface.world_position.y - view.world_position.y)
        * surface.position.z / opaque_depth;
    return 1.0 - smoothstep(layer.cliff_base_m, layer.cliff_base_m + layer.cliff_fade_m, height);
}

@fragment
fn fragment(surface: Surface) -> @location(0) vec4<f32> {
    return shade_surface(surface);
}

@fragment
fn fragment_depth(surface: Surface) -> @location(0) vec4<f32> {
    var color = cloud_plane(surface.uv);
    let depth = textureLoad(depth_single, vec2<i32>(surface.position.xy), 0);
    color.a *= cliff_contact(surface, depth);
    return color;
}

@fragment
fn fragment_depth_msaa(surface: Surface) -> @location(0) vec4<f32> {
    var color = cloud_plane(surface.uv);
    let pixel = vec2<i32>(surface.position.xy);
    let samples = textureNumSamples(depth_msaa);
    var contact = 0.0;
    for (var index = 0u; index < samples; index++) {
        contact += cliff_contact(surface, textureLoad(depth_msaa, pixel, i32(index)));
    }
    color.a *= contact / f32(samples);
    return color;
}
