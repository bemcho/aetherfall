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

fn hash21(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2<f32>(123.34, 456.21));
    q += vec2<f32>(dot(q, q + vec2<f32>(45.32)));
    return fract(q.x * q.y);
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
        q = q * 2.03 + vec2<f32>(17.1, 9.2);
        amplitude *= 0.5;
    }
    return sum;
}

fn storm_plate(uv: vec2<f32>) -> vec4<f32> {
    let bank = fbm(uv * vec2<f32>(6.2, 9.8) + vec2<f32>(6.0, 12.0));
    let turbulence = fbm(uv * vec2<f32>(11.0, 18.0) + vec2<f32>(16.0, 3.0));
    let horizon = smoothstep(0.26, 0.9, uv.y);
    let slate = mix(STORM_BLUE * 0.48, HAZE_BLUE * 0.92, horizon * 0.42 + bank * 0.52);
    let gap = length((uv - vec2<f32>(0.33, 0.17)) * vec2<f32>(2.7, 3.8));
    let warm = (1.0 - smoothstep(0.07, 0.81, gap + (bank - 0.45) * 0.45))
        * smoothstep(0.30, 0.66, 1.0 - turbulence);
    return vec4<f32>(slate + warm * vec3<f32>(0.28, 0.16, 0.076), 1.0);
}

fn island_card(uv: vec2<f32>) -> vec4<f32> {
    let seed = layer.seed;
    let x = uv.x * 2.0 - 1.0;
    let shoulder = abs(x);
    let ridge = value_noise(vec2<f32>(uv.x * 9.0, seed * 5.2));
    let strata = value_noise(vec2<f32>(uv.x * 26.0, seed));
    let top = 0.16 + 0.13 * shoulder + 0.12 * ridge + 0.025 * strata;
    let keel = mix(-0.26, 0.26, hash21(vec2<f32>(seed, 2.0)));
    let bottom = 0.92 - 0.63 * abs(x - keel) + (strata - 0.5) * 0.09;
    if shoulder > 0.95 || uv.y < top || uv.y > bottom {
        discard;
    }
    let rock = mix(
        vec3<f32>(0.045, 0.048, 0.057),
        vec3<f32>(0.089, 0.084, 0.076),
        smoothstep(0.22, 0.68, fbm(uv * vec2<f32>(26.0, 5.0) + vec2<f32>(seed))),
    );
    let rim = 1.0 - smoothstep(top + 0.025, top + 0.073, uv.y);
    let grass = vec3<f32>(0.105, 0.121, 0.104) * (0.65 + 0.47 * ridge);
    return vec4<f32>(mix(mix(rock, grass, rim), HAZE_BLUE, layer.haze), 1.0);
}

fn waterfall_strip(uv: vec2<f32>) -> vec4<f32> {
    let width = 1.0 - smoothstep(0.18, 0.50, abs(uv.x - 0.5));
    let length_fade = smoothstep(0.0, 0.075, uv.y) * (1.0 - smoothstep(0.46, 1.0, uv.y));
    let streak = value_noise(vec2<f32>(uv.x * 7.0 + layer.seed, (uv.y - layer.phase) * 10.0));
    let water = mix(vec3<f32>(0.21, 0.30, 0.35), vec3<f32>(0.59, 0.68, 0.69), streak);
    return vec4<f32>(water, layer.opacity * width * length_fade * (0.52 + streak * 0.48));
}

fn cloud_plane(uv: vec2<f32>) -> vec4<f32> {
    let centred = uv - vec2<f32>(0.5);
    let local_metres = centred * layer.size_m;
    let drift_m = vec2<f32>(layer.phase, layer.phase * 0.22);
    let cell_m = mix(650.0, 390.0, layer.seed);
    let p = (local_metres + drift_m) / cell_m + vec2<f32>(41.0, 13.0) * layer.seed;
    let density = fbm(p);
    let body = smoothstep(0.35, 0.63, density);
    let toward_light = fbm(p + LIGHT_DIR * 0.28);
    let lit = clamp(0.46 - (toward_light - density) * 3.1, 0.0, 1.0);
    let shade = STORM_BLUE * 0.78;
    let tint = mix(HAZE_BLUE, vec3<f32>(0.18, 0.22, 0.27), layer.seed * 0.5);
    let opacity_at_edge = 1.0 - smoothstep(0.62, 1.0, length(centred) * 2.0);
    return vec4<f32>(mix(shade, tint, lit), body * opacity_at_edge * layer.opacity);
}

fn shade_surface(uv: vec2<f32>) -> vec4<f32> {
    switch layer.kind {
        case STORM: { return storm_plate(uv); }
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
    return shade_surface(surface.uv);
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
