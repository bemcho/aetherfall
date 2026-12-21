// Flowing water for a city release's water/flow.glb sheets (home/art/water.rs).
//
// The export bakes the flow into the sheets: TEXCOORD_0 U is across-stream metres and
// 1 - V is the arrival time in seconds, so moving every pattern along
// phase_s = (1 - V) - elapsed_s * speed_factor makes it follow the canal and the falls.
// COLOR_0 says where foam belongs: R shore and pier foam, G falling streaks, B edge and
// bottom breakup.
//
// Bevy 0.20 resolves no imports in a .wgsl shader, so this fragment shades the surface
// itself (one sun, a sky reflection and a body colour) instead of calling the PBR library.

struct Surface {
    @builtin(position) position: vec4<f32>,
    @location(0) world_position: vec4<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(5) color: vec4<f32>,
}

struct FlowUniform {
    elapsed_s: f32,
    daylight: f32,
    roughness_clear: f32,
    roughness_foam: f32,
    metallic: f32,
    coat: f32,
    transmission: f32,
    normal_strength: f32,
    noise: array<vec4<f32>, 6>,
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

@group(0) @binding(0) var<uniform> view: View;
@group(3) @binding(100) var<uniform> flow: FlowUniform;

// Rows of flow.noise: x scale, y along-stream stretch, z speed factor, w distortion.
const STREAM: u32 = 0u;
const CHOP: u32 = 1u;
const LACE: u32 = 2u;
const SILK: u32 = 3u;
const CURL: u32 = 4u;
const BUBBLES: u32 = 5u;

// The Rock City sun under the Original look: 30 degrees up on the sky's sunset bearing.
const SUN_DIRECTION: vec3<f32> = vec3<f32>(-0.335, 0.5, -0.798);
const SUN_COLOR: vec3<f32> = vec3<f32>(1.0, 0.82, 0.60);
const SKY_HIGH: vec3<f32> = vec3<f32>(0.20, 0.30, 0.42);
const SKY_HORIZON: vec3<f32> = vec3<f32>(0.62, 0.50, 0.40);
const DEEP_WATER: vec3<f32> = vec3<f32>(0.010, 0.040, 0.048);
const SHALLOW_WATER: vec3<f32> = vec3<f32>(0.045, 0.120, 0.115);
const FOAM: vec3<f32> = vec3<f32>(0.80, 0.82, 0.80);
const WATER_F0: f32 = 0.02;
const NIGHT_TINT: vec3<f32> = vec3<f32>(0.10, 0.14, 0.26);

// Hash integer lattice points (the same hash as table_clouds.wgsl).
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

fn fbm2(p: vec2<f32>) -> f32 {
    let turned = vec2<f32>(0.8 * p.x - 0.6 * p.y, 0.6 * p.x + 0.8 * p.y) * 2.03;
    return (2.0 * value_noise(p) + value_noise(turned + vec2<f32>(17.1, 9.2))) / 3.0;
}

// One contract noise layer at (across-stream metres, arrival seconds), carried downstream at
// its own speed factor. The distortion warps the domain by a second sample of the layer.
fn flow_layer(layer: u32, across_m: f32, arrival_s: f32) -> f32 {
    let row = flow.noise[layer];
    let phase_s = arrival_s - flow.elapsed_s * row.z;
    let p = vec2<f32>(across_m, phase_s * row.y) * row.x;
    let warp = vec2<f32>(fbm2(p + vec2<f32>(5.2, 1.3)), fbm2(p + vec2<f32>(1.7, 9.2))) - 0.5;
    return fbm2(p + warp * row.w * 4.0);
}

// The ripple height whose slope tilts the normal: broad stream and curl, fine chop and silk.
fn ripple_height(across_m: f32, arrival_s: f32) -> f32 {
    return 0.45 * flow_layer(STREAM, across_m, arrival_s)
        + 0.30 * flow_layer(CURL, across_m, arrival_s)
        + 0.15 * flow_layer(CHOP, across_m, arrival_s)
        + 0.10 * flow_layer(SILK, across_m, arrival_s);
}

// Foam where COLOR_0 asks for it, broken up by the lace and bubble layers.
fn foam_amount(painted: vec3<f32>, across_m: f32, arrival_s: f32) -> f32 {
    let lace = flow_layer(LACE, across_m, arrival_s);
    let bubbles = flow_layer(BUBBLES, across_m, arrival_s);
    let silk = flow_layer(SILK, across_m, arrival_s);
    let shore = painted.r * smoothstep(0.35, 0.75, lace + 0.25 * painted.r);
    let streaks = painted.g * smoothstep(0.30, 0.70, silk * 0.6 + bubbles * 0.4);
    let breakup = painted.b * smoothstep(0.55, 0.85, bubbles);
    return clamp(shore + streaks + breakup, 0.0, 1.0);
}

// The sheets carry no tangents, so build the frame from the screen derivatives of the
// position and of the (across, arrival) coordinates.
fn rippled_normal(in: Surface, across_m: f32, arrival_s: f32) -> vec3<f32> {
    let normal = normalize(in.world_normal);
    let dp_dx = dpdx(in.world_position.xyz);
    let dp_dy = dpdy(in.world_position.xyz);
    let duv_dx = dpdx(vec2<f32>(across_m, arrival_s));
    let duv_dy = dpdy(vec2<f32>(across_m, arrival_s));
    let side_x = cross(dp_dy, normal);
    let side_y = cross(normal, dp_dx);
    let tangent = side_x * duv_dx.x + side_y * duv_dy.x;
    let bitangent = side_x * duv_dx.y + side_y * duv_dy.y;
    let scale = inverseSqrt(max(max(dot(tangent, tangent), dot(bitangent, bitangent)), 1e-12));

    let offset = vec2<f32>(0.05, 0.02);
    let height = ripple_height(across_m, arrival_s);
    let slope = vec2<f32>(
        ripple_height(across_m + offset.x, arrival_s) - height,
        ripple_height(across_m, arrival_s + offset.y) - height,
    ) / offset;
    let tilt = flow.normal_strength * 0.15 * (slope.x * tangent + slope.y * bitangent) * scale;
    return normalize(normal - tilt);
}

fn ggx_specular(normal: vec3<f32>, to_eye: vec3<f32>, roughness: f32) -> f32 {
    let half_way = normalize(SUN_DIRECTION + to_eye);
    let alpha = max(roughness * roughness, 0.002);
    let n_h = max(dot(normal, half_way), 0.0);
    let d = n_h * n_h * (alpha * alpha - 1.0) + 1.0;
    let distribution = alpha * alpha / (3.14159265 * d * d);
    return distribution * max(dot(normal, SUN_DIRECTION), 0.0) * 0.25;
}

fn sky_reflection(direction: vec3<f32>) -> vec3<f32> {
    return mix(SKY_HORIZON, SKY_HIGH, smoothstep(-0.05, 0.6, direction.y));
}

@fragment
fn fragment(in: Surface) -> @location(0) vec4<f32> {
    let across_m = in.uv.x;
    let arrival_s = 1.0 - in.uv.y;
    let normal = rippled_normal(in, across_m, arrival_s);
    let to_eye = normalize(view.world_position - in.world_position.xyz);
    let foam = foam_amount(in.color.rgb, across_m, arrival_s);
    let roughness = mix(flow.roughness_clear, flow.roughness_foam, foam);

    let facing = max(dot(normal, to_eye), 0.0);
    let f0 = mix(WATER_F0, 0.5, flow.metallic * 0.3);
    let fresnel = f0 + (1.0 - f0) * pow(1.0 - facing, 5.0);
    let sun = max(dot(normal, SUN_DIRECTION), 0.0);

    let depth_light = flow.transmission * (0.5 + 0.5 * flow_layer(CURL, across_m, arrival_s));
    let body = mix(DEEP_WATER, SHALLOW_WATER, depth_light) * (0.35 + 0.65 * sun);
    let reflected = sky_reflection(reflect(-to_eye, normal));
    let specular = SUN_COLOR
        * (ggx_specular(normal, to_eye, roughness) + flow.coat * ggx_specular(normal, to_eye, 0.09));
    let water = mix(body, reflected, fresnel) + specular * fresnel;
    let foamed = mix(water, FOAM * SUN_COLOR * (0.25 + 0.75 * sun), foam);

    let tint = mix(NIGHT_TINT, vec3<f32>(1.0), flow.daylight);
    return vec4<f32>(foamed * tint, 1.0);
}
