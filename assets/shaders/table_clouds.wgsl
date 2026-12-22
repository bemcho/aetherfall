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
    flash_opacity: f32,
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
const STORM_BLUE: vec3<f32> = vec3<f32>(0.034, 0.052, 0.081);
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

fn segment_distance(p: vec2<f32>, start: vec2<f32>, end: vec2<f32>) -> f32 {
    let edge = end - start;
    let along = clamp(dot(p - start, edge) / dot(edge, edge), 0.0, 1.0);
    return length(p - (start + along * edge));
}

fn lightning_mask(uv: vec2<f32>) -> f32 {
    // A trunk and two thinner forks in the distant storm bank.
    let p = (uv - vec2<f32>(0.77, 0.12)) * vec2<f32>(1.6, 1.0);
    if abs(p.x) > 0.08 || p.y < -0.02 || p.y > 0.15 {
        return 0.0;
    }

    let crown = vec2<f32>(0.008, 0.0);
    let upper_bend = vec2<f32>(-0.017, 0.038);
    let split = vec2<f32>(-0.006, 0.063);
    let lower_bend = vec2<f32>(-0.032, 0.087);
    let tip = vec2<f32>(-0.034, 0.128);
    let trunk = min(
        min(segment_distance(p, crown, upper_bend), segment_distance(p, upper_bend, split)),
        min(segment_distance(p, split, lower_bend), segment_distance(p, lower_bend, tip)),
    );

    let left_bend = vec2<f32>(-0.043, 0.051);
    let right_bend = vec2<f32>(0.026, 0.078);
    let left = min(
        segment_distance(p, upper_bend, left_bend),
        segment_distance(p, left_bend, vec2<f32>(-0.064, 0.077)),
    );
    let right = min(
        segment_distance(p, split, right_bend),
        segment_distance(p, right_bend, vec2<f32>(0.049, 0.107)),
    );

    let forks = min(left, right);
    let core = max(1.0 - smoothstep(0.0007, 0.0026, trunk), 0.65 * (1.0 - smoothstep(0.00035, 0.0018, forks)));
    let glow = 1.0 - smoothstep(0.0015, 0.009, min(trunk, forks));
    return mix(glow, core, 0.82);
}

// Project the viewing ray onto the lower sky dome. The same notch in the
// mountains stays on the same compass bearing through a full orbit.
fn procedural_sky(ray: vec3<f32>) -> vec3<f32> {
    let dome = ray.xz / max(0.1, 1.0 - ray.y);
    let bank = fbm(dome * 6.5 + vec2<f32>(6.0, 12.0));
    let turbulence = fbm(dome * 16.0 + vec2<f32>(16.0, 3.0));
    let horizon = exp(-abs(ray.y + 0.045) * 5.2);
    let sun = normalize(vec3<f32>(-0.42, 0.12, -1.0));
    let glow = max(dot(ray, sun), 0.0);
    let break_light = smoothstep(0.24, 0.65, 1.0 - bank * 0.72 - turbulence * 0.28);
    let amber = vec3<f32>(1.0, 0.55, 0.24);
    let mist = vec3<f32>(0.28, 0.39, 0.46) + amber * pow(glow, 6.0) * 0.37;
    var sky = mix(STORM_BLUE, HAZE_BLUE * 1.6, bank);
    sky = mix(sky, mist, horizon * (0.50 + break_light * 0.45));
    sky += amber * break_light * (pow(glow, 12.0) * 0.73 + pow(glow, 320.0) * 1.5);
    // Two bands of jagged peaks dissolve into the cloud sea below the skyline.
    if abs(ray.y) < 0.4 {
        let bearing = normalize(ray.xz);
        let far = fbm(bearing * 13.0) * 0.21 - 0.115;
        let near = fbm(bearing * 22.0 + vec2<f32>(5.7)) * 0.175 - 0.17;
        let fog = smoothstep(-0.4, -0.07, ray.y);
        let far_mask = 1.0 - smoothstep(far - 0.002, far + 0.002, ray.y);
        let near_mask = 1.0 - smoothstep(near - 0.002, near + 0.002, ray.y);
        sky = mix(sky, mix(HAZE_BLUE, mist, 0.41), fog * far_mask * 0.85);
        sky = mix(sky, mix(STORM_BLUE, HAZE_BLUE, bank), fog * near_mask * 0.83);
    }
    return sky;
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
        return procedural_sky(ray);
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
    var sky = sky_light(storm_color(ray)) + scar * (1.0 - layer.daylight);
    if layer.flash_opacity > 0.0 && ray.z < -0.5 {
        // Keep the lightning on a fixed bearing as the camera orbits.
        let crosswind = dot(ray.xz, vec2<f32>(0.94, 0.34));
        let flash_uv = vec2<f32>(0.77 + crosswind * 0.7, 0.12 + (0.13 - ray.y) * 0.7);
        let mask = lightning_mask(flash_uv) * layer.flash_opacity;
        sky = mix(sky, vec3<f32>(0.31, 0.40, 0.54), mask);
    }
    return vec4<f32>(sky, 1.0);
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
    let rim_end = lip.top + 0.073;
    let shoulder = 0.92 - 0.63 * abs(x - keel) + (lip.strata - 0.5) * 0.09;

    // Broad ledges hold their depth across a column, then break at its right edge.
    let offset = seed * 0.61;
    let columns = uv.x * 8.0 + offset + (lip.ridge - 0.5) * 0.55;
    let column = floor(columns);
    let bevel = smoothstep(0.64, 0.92, fract(columns));
    let ledge_x = (column + 0.5 + bevel - offset) * 0.25 - 1.0;
    let fracture = mix(
        hash21(vec2<f32>(column, seed)),
        hash21(vec2<f32>(column + 1.0, seed)),
        bevel,
    );
    let ledge = 0.84 - 0.60 * smoothstep(0.08, 1.08, abs(ledge_x - keel))
        + (fracture - 0.5) * 0.20 + (lip.strata - 0.5) * 0.055;
    // Keep the original thin shoulders where the lip meets the cutout.
    let bottom = mix(
        shoulder,
        clamp(ledge, rim_end, 0.965),
        smoothstep(rim_end, rim_end + 0.12, shoulder),
    );
    if abs(x) > 0.95 || uv.y < lip.top || uv.y > bottom {
        discard;
    }

    let weathering = value_noise(uv * vec2<f32>(17.0, 6.0) + vec2<f32>(seed));
    let face = fract(columns + (uv.y - bottom) * 0.46);
    let cleft = 1.0 - smoothstep(0.05, 0.36, min(face, 1.0 - face));
    let hanging = smoothstep(0.05, 0.32, uv.y - lip.top);
    let stone = mix(
        vec3<f32>(0.051, 0.055, 0.068),
        vec3<f32>(0.082, 0.080, 0.075),
        weathering,
    );
    let shade = hanging * (0.26 + 0.67 * cleft);
    let right_facet = smoothstep(0.54, 0.72, face) * (1.0 - smoothstep(0.83, 0.98, face));
    let warm = right_facet * mix(0.25, 0.85, fracture) * (1.0 - 0.55 * hanging);
    let rock = mix(stone, vec3<f32>(0.026, 0.031, 0.043), shade)
        + warm * vec3<f32>(0.046, 0.025, 0.009);
    let rim = 1.0 - smoothstep(lip.top + 0.025, rim_end, uv.y);
    let grass = vec3<f32>(0.105, 0.121, 0.104) * (0.65 + 0.47 * lip.ridge);

    // UV y increases downwards. Weathering softens the mist above the lower ledges.
    let mist_y = uv.y + (weathering - 0.5) * 0.06;
    let mist = smoothstep(rim_end, rim_end + 0.40, mist_y);
    let rock_haze = mix(0.65, 1.18, mist);
    let haze = layer.haze * mix(rock_haze, 1.0, rim);
    return vec4<f32>(mix(mix(rock, grass, rim), HAZE_BLUE, haze), 1.0);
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
    let thinning = density - fbm(billow + LIGHT_DIR * 0.20);
    let lit = smoothstep(-0.15, 0.22, thinning);
    let shadow = vec3<f32>(0.126, 0.105, 0.15);
    let crest = mix(vec3<f32>(0.89, 0.47, 0.22), vec3<f32>(1.0, 0.78, 0.59), layer.seed);
    let tint = mix(shadow, crest, lit);
    // Catch silver where density drops toward the light at the translucent fringe.
    let fringe = smoothstep(0.39, 0.46, density) * (1.0 - smoothstep(0.47, 0.59, density));
    // sky.rs assigns seed 0 to the farther plane and 1 to the nearer plane.
    let rim_peak = mix(0.20, 0.12, layer.seed);
    let rim = fringe * smoothstep(0.01, rim_peak, thinning);
    let lit_cloud = tint + rim * vec3<f32>(0.11, 0.12, 0.13);
    let color = mix(lit_cloud, HAZE_BLUE, mix(0.55, 0.0, layer.seed));
    let opacity_at_edge = 1.0 - smoothstep(0.62, 1.0, length(centred) * 2.0);
    return vec4<f32>(sky_light(color), body * opacity_at_edge * layer.opacity * 0.65);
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

fn apply_daylight(color: vec4<f32>) -> vec4<f32> {
    if layer.kind == STORM || layer.kind == CLOUD {
        return color;
    }
    let night_tint = vec3<f32>(0.22, 0.34, 0.55);
    let tint = mix(night_tint, vec3<f32>(1.0), layer.daylight);
    return vec4<f32>(color.rgb * tint, color.a);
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
    return apply_daylight(shade_surface(surface));
}

@fragment
fn fragment_depth(surface: Surface) -> @location(0) vec4<f32> {
    var color = cloud_plane(surface.uv);
    let depth = textureLoad(depth_single, vec2<i32>(surface.position.xy), 0);
    color.a *= cliff_contact(surface, depth);
    return apply_daylight(color);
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
    return apply_daylight(color);
}

// ---- Clouds Ultra: the painted islands in the light and air of the hour -----------------------------------
//
// Down to `in_weather` this is home_clear_sky.wesl's text, which has no way to be imported here. A test in
// home/art/weather/outlying.rs holds the two together.

// The colours of an hour: a clear sky's and a storm's, on the side away from the sun and on the sun's.
struct PlainSky {
    horizon_away: vec4<f32>,
    horizon_sunward: vec4<f32>,
    middle_away: vec4<f32>,
    middle_sunward: vec4<f32>,
    zenith_away: vec4<f32>,
    zenith_sunward: vec4<f32>,
    storm_away: vec4<f32>,
    storm_sunward: vec4<f32>,
    storm_above: vec4<f32>,
}

// Keep in step with `ClearSkyUniform` in clear_sky.rs.
struct ClearSky {
    // Toward the sun or the moon, and how much of the storm's overcast stands in the clear sky's place.
    sun: vec4<f32>,
    plain: PlainSky,
    // The light round the sun or the moon, and its disc: none while it stands under the horizon.
    halo_rgb: vec4<f32>,
    disc_rgb: vec4<f32>,
    // The light in the highest cloud, and the dark below the horizon.
    veil_rgb: vec4<f32>,
    deep_rgb: vec4<f32>,
    // How bright the stars and the Scar are; the rest unused.
    night: vec4<f32>,
    // The light on the islands far out, as a share of a fair noon's.
    land_rgb: vec4<f32>,
    // Metres in which the air takes 63 percent of a colour; how closed the upper cloud is; the rest unused.
    air: vec4<f32>,
}

@group(3) @binding(3) var<uniform> clear: ClearSky;

// 1 at `near` and below, 0 at `far` and above.
fn falling(near: f32, far: f32, x: f32) -> f32 {
    return 1.0 - smoothstep(near, far, x);
}

// ---- The plain sky ---------------------------------------------------------------------------------------

// The sine of the lowest height the sky's colours are taken at: under it stands the same colour.
const LOWEST_SKY: f32 = 0.012;

// 1 where `ray` bears toward the sun, -1 where it bears away from it.
fn toward_sun(ray: vec3<f32>, sun: vec4<f32>) -> f32 {
    return dot(ray.xz, sun.xz) / max(length(ray.xz) * length(sun.xz), 1.0e-4);
}

fn plain_fair(ray: vec3<f32>, sun: vec4<f32>, sky: PlainSky) -> vec3<f32> {
    let y = max(ray.y, LOWEST_SKY);
    let sunward = smoothstep(-0.6, 1.0, toward_sun(ray, sun)) * falling(0.75, 1.0, y);
    let horizon = mix(sky.horizon_away.rgb, sky.horizon_sunward.rgb, sunward);
    let middle = mix(sky.middle_away.rgb, sky.middle_sunward.rgb, sunward);
    let zenith = mix(sky.zenith_away.rgb, sky.zenith_sunward.rgb, sunward);
    return mix(mix(horizon, middle, 1.0 - exp(-17.0 * y)), zenith, 1.0 - exp(-2.6 * y));
}

// A pale strip low down and dark slate above it.
fn plain_storm(ray: vec3<f32>, sun: vec4<f32>, sky: PlainSky) -> vec3<f32> {
    let low = mix(sky.storm_away.rgb, sky.storm_sunward.rgb, smoothstep(0.1, 1.0, toward_sun(ray, sun)));
    return mix(low, sky.storm_above.rgb, smoothstep(0.02, 0.17, max(ray.y, LOWEST_SKY)));
}

// The sky without anything in it: what distance turns a cloud into. `sun` as in `ClearSky`.
fn plain_sky(ray: vec3<f32>, sun: vec4<f32>, sky: PlainSky) -> vec3<f32> {
    return mix(plain_fair(ray, sun, sky), plain_storm(ray, sun, sky), sun.w);
}

// ---- The air --------------------------------------------------------------------------------------------

// The share of a colour that the air takes on `t` metres, where it takes 63 percent in `reach_m`. It is thinner
// higher up, `y` metres over the city: the upper cloud and the towers' tops stay clear longer.
fn air_share(t: f32, y: f32, reach_m: f32, closed: f32) -> f32 {
    let reach = reach_m * (1.0 + mix(0.00055, 0.0015, closed) * max(y, 0.0));
    return 1.0 - exp(-max(0.0, t - 1100.0) / reach);
}

// An island below the city, `from_eye` away and painted in a fair noon's light, as the hour and the weather show it.
fn in_weather(painted: vec3<f32>, from_eye: vec3<f32>) -> vec3<f32> {
    let t = length(from_eye);
    let air = air_share(t, 0.0, clear.air.x, clear.air.y);
    return mix(painted * clear.land_rgb.rgb, plain_sky(from_eye / t, clear.sun, clear.plain), air);
}

@fragment
fn fragment_in_weather(surface: Surface) -> @location(0) vec4<f32> {
    let painted = shade_surface(surface);
    return vec4<f32>(in_weather(painted.rgb, surface.world_position.xyz - view.world_position), painted.a);
}
