// Flowing water for a city release's water/flow.glb sheets (home/art/water.rs), lit by Bevy's
// PBR path: the scene sun and its shadows, the environment light, the fog and the looks reach it.
//
// The export bakes the flow into the sheets: TEXCOORD_0 U is across-stream metres and 1 - V is
// the arrival time in seconds. Each noise layer runs along the arrival axis at its own speed. The
// game sends each layer's offset already wrapped to NOISE_PERIOD cells, and every layer's noise
// repeats after NOISE_PERIOD cells along that axis, so the wrap is seamless and the float the
// shader gets never grows.
// COLOR_0 says where foam belongs: R shore and pier foam, G falling streaks, B edge and bottom
// breakup.
//
// The surface the ripples tilt comes from city_flow_prepass.wesl, which writes it into the normal
// prepass as well.

import bevy_pbr::{
    render::{
        forward_io::{VertexOutput, FragmentOutput},
        pbr_fragment::pbr_input_from_standard_material,
        pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
    },
};
import aetherfall::city_flow_prepass::{arrival_seconds, sheet_normal};
@if(MAY_DISCARD)
import aetherfall::city_flow_prepass::{
    TornWater, fall_sheet, fine_foam_share, is_a_back_nobody_sees, is_torn_away, real_water_share, shore_foam,
    torn_water, toward_the_eye,
};
@if(MAY_DISCARD)
import bevy_pbr::render::{
    mesh_view_bindings::{lights, view},
    mesh_view_types::DIRECTIONAL_LIGHT_FLAGS_SHADOWS_ENABLED_BIT,
    shadows::fetch_directional_shadow,
};
// Not Bevy's own: `sun_penumbra.rs` puts it there and then defines PEOPLE_SUN.
@if(MAY_DISCARD && PEOPLE_SUN)
import bevy_pbr::render::shadows::is_the_sun;

// `FlowUniform` of water.rs.
struct FlowUniform {
    roughness_clear: f32,
    roughness_foam: f32,
    transmission: f32,
    normal_strength: f32,
    // Per layer: x scale, y along-stream stretch, z speed factor (the game's), w distortion.
    noise: array<vec4<f32>, 6>,
    // Per layer, in noise cells and wrapped to NOISE_PERIOD: stream, chop, lace and silk in the
    // first, curl and bubbles in the second.
    offsets: array<vec4<f32>, 2>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> flow: FlowUniform;

// The rows of flow.noise and flow.offsets.
const STREAM: u32 = 0u;
const CHOP: u32 = 1u;
const LACE: u32 = 2u;
const SILK: u32 = 3u;
const CURL: u32 = 4u;
const BUBBLES: u32 = 5u;

// Noise cells along the stream after which every layer repeats (NOISE_PERIOD_CELLS in water.rs).
const NOISE_PERIOD: i32 = 256;

// The body under the surface, deep to shallow, and the foam on it.
const DEEP_WATER: vec3<f32> = vec3<f32>(0.010, 0.040, 0.048);
const SHALLOW_WATER: vec3<f32> = vec3<f32>(0.045, 0.120, 0.115);
const FOAM: vec3<f32> = vec3<f32>(0.80, 0.82, 0.80);
// How far the ripple slope tilts the normal, before the contract's normal strength.
const RIPPLE_TILT: f32 = 0.15;
// The roughness of a pixel whose fine ripples have all faded out: the microfacets it can no
// longer show. Tuned by eye, unmeasured until the step-3 walk.
const ROUGHNESS_UNRESOLVED: f32 = 0.30;
const COAT_ROUGHNESS_UNRESOLVED: f32 = 0.25;

// A value in [0, 1) that is always the same for a lattice point.
fn hash21(cell: vec2<i32>) -> f32 {
    let lattice = bitcast<vec2<u32>>(cell);
    let state = lattice.x * 1597334677u + lattice.y * 3812015801u + 2891336453u;
    let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return f32((word >> 22u) ^ word) * (1.0 / 4294967296.0);
}

// The hash of a lattice point, the same every `period` cells along y.
fn corner(cell: vec2<f32>, period: i32) -> f32 {
    let whole = vec2<i32>(cell);
    return hash21(vec2<i32>(whole.x, ((whole.y % period) + period) % period));
}

// Smooth value noise in [0, 1] and its gradient, repeating every `period` cells along y.
fn value_noise(p: vec2<f32>, period: i32) -> vec3<f32> {
    let cell = floor(p);
    let f = p - cell;
    let u = f * f * (3.0 - 2.0 * f);
    let du = 6.0 * f * (1.0 - f);
    let a = corner(cell, period);
    let b = corner(cell + vec2<f32>(1.0, 0.0), period);
    let c = corner(cell + vec2<f32>(0.0, 1.0), period);
    let d = corner(cell + vec2<f32>(1.0, 1.0), period);
    let twist = a - b - c + d;
    let value = a + (b - a) * u.x + (c - a) * u.y + twist * u.x * u.y;
    let gradient = du * vec2<f32>(b - a + twist * u.y, c - a + twist * u.x);
    return vec3<f32>(value, gradient);
}

// How much of a feature one cell wide a pixel still shows when it spans `cells` cells: all of it
// up close, none once the pixel spans a cell, so sub-pixel features fade instead of shimmering.
fn resolved(cells: f32) -> f32 {
    return 1.0 - smoothstep(0.5, 1.0, cells);
}

// Two octaves and their gradient. The second has twice the frequency and twice the period, so
// both repeat after NOISE_PERIOD cells. Each fades to its mean as the pixel outgrows it.
fn fbm(p: vec2<f32>, cells_per_pixel: f32) -> vec3<f32> {
    let low = value_noise(p, NOISE_PERIOD);
    let high = value_noise(2.0 * p + vec2<f32>(17.1, 9.2), 2 * NOISE_PERIOD);
    let low_kept = resolved(cells_per_pixel);
    let high_kept = resolved(2.0 * cells_per_pixel);
    let value = (2.0 * mix(0.5, low.x, low_kept) + mix(0.5, high.x, high_kept)) / 3.0;
    let gradient = (2.0 * low_kept * low.yz + 2.0 * high_kept * high.yz) / 3.0;
    return vec3<f32>(value, gradient);
}

// One noise layer at a pixel.
struct FlowSample {
    value: f32,
    // The value's change per across-stream metre and per arrival second. The domain warp's own
    // change is left out: the height is never drawn, only this slope.
    slope: vec2<f32>,
    // How much of the layer's broad octave the pixel shows: 1 up close, 0 once it is sub-pixel.
    kept: f32,
}

fn layer_offset(layer: u32) -> f32 {
    return flow.offsets[layer / 4u][layer % 4u];
}

// The contract layer `layer` at (across metres, arrival seconds), with the screen derivatives of
// those coordinates. A layer the pixel cannot show at all costs nothing.
fn flow_layer(layer: u32, at: vec2<f32>, d_dx: vec2<f32>, d_dy: vec2<f32>) -> FlowSample {
    let row = flow.noise[layer];
    let cells = vec2<f32>(row.x, row.x * row.y);
    let cells_per_pixel = max(length(d_dx * cells), length(d_dy * cells));
    var result = FlowSample(0.5, vec2<f32>(0.0), resolved(cells_per_pixel));
    if (result.kept > 0.0) {
        let q = at * cells - vec2<f32>(0.0, layer_offset(layer));
        let warp = vec2<f32>(
            value_noise(q + vec2<f32>(5.2, 1.3), NOISE_PERIOD).x,
            value_noise(q + vec2<f32>(1.7, 9.2), NOISE_PERIOD).x,
        ) - 0.5;
        let noise = fbm(q + warp * row.w * 4.0, cells_per_pixel);
        result.value = noise.x;
        result.slope = noise.yz * cells;
    }
    return result;
}

// The directions on the surface in which across and arrival grow, scaled so the longer is one.
// The sheets carry no tangents, so they come from the screen derivatives (a cotangent frame).
struct SurfaceAxes {
    across: vec3<f32>,
    arrival: vec3<f32>,
}

fn surface_axes(
    normal: vec3<f32>,
    dp_dx: vec3<f32>,
    dp_dy: vec3<f32>,
    d_dx: vec2<f32>,
    d_dy: vec2<f32>,
) -> SurfaceAxes {
    let side_x = cross(dp_dy, normal);
    let side_y = cross(normal, dp_dx);
    let across = side_x * d_dx.x + side_y * d_dy.x;
    let arrival = side_x * d_dx.y + side_y * d_dy.y;
    let scale = inverseSqrt(max(max(dot(across, across), dot(arrival, arrival)), 1e-12));
    return SurfaceAxes(across * scale, arrival * scale);
}

// Foam where COLOR_0 asks for it, broken up by the lace, silk and bubble layers.
fn foam_amount(painted: vec3<f32>, lace: f32, silk: f32, bubbles: f32) -> f32 {
    let shore = painted.r * smoothstep(0.35, 0.75, lace + 0.25 * painted.r);
    let streaks = painted.g * smoothstep(0.30, 0.70, silk * 0.6 + bubbles * 0.4);
    let breakup = painted.b * smoothstep(0.55, 0.85, bubbles);
    return clamp(shore + streaks + breakup, 0.0, 1.0);
}

// The real waterfall's body before the lip and in its thin falling sheet.
const POOLED_WATER: vec3<f32> = vec3<f32>(0.020, 0.052, 0.054);
const FALLING_WATER: vec3<f32> = vec3<f32>(0.062, 0.142, 0.136);
// The share of the sky that pooled water mirrors: the banks and its own waves hide the rest.
const POOLED_SKY: f32 = 0.62;
const PI: f32 = 3.14159265;
// The share of the sky's light on foam that the scene's even fill light does not already give.
const FOAM_SKY_SHARE: f32 = 0.5;

@if(MAY_DISCARD)
fn body_past(arrival_s: f32) -> vec3<f32> {
    return mix(POOLED_WATER, FALLING_WATER, smoothstep(0.0, 0.5, arrival_s));
}

// The share of the light foam gives back, in its own folds.
@if(MAY_DISCARD)
fn foam_albedo(bright: f32) -> f32 {
    return 0.80 * saturate(0.16 + 0.32 * bright);
}

// The sky a clear surface mirrors.
@if(MAY_DISCARD)
fn mirrored_sky(direction: vec3<f32>) -> vec3<f32> {
    let level = fall_sheet.horizon.rgb;
    if (direction.y > 0.0) {
        return mix(level, fall_sheet.zenith.rgb, pow(direction.y, 0.6));
    }
    return mix(level, fall_sheet.nadir.rgb, pow(-direction.y, 0.5));
}

// The light Bevy's surface leaves out, times the exposure: the sun through a thin sheet, which
// glows when it stands behind, the soft light round the foam's folds, and the mirrored sky.
@if(MAY_DISCARD)
fn light_through(water: TornWater, arrival_s: f32, normal: vec3<f32>, in: VertexOutput) -> vec3<f32> {
    let to_eye = normalize(view.world_position - in.world_position.xyz);
    let body = body_past(arrival_s);
    let falling = smoothstep(0.0, 0.5, arrival_s);
    let view_z = (view.view_from_world * vec4<f32>(in.world_position.xyz, 1.0)).z;

    var sum = vec3<f32>(0.0);
    for (var i = 0u; i < lights.n_directional_lights; i++) {
        @if(PEOPLE_SUN)
        if !is_the_sun(lights.directional_lights[i].color.rgb) {
            continue;
        }
        let to_sun = lights.directional_lights[i].direction_to_light;
        var seen = 1.0;
        if ((lights.directional_lights[i].flags & DIRECTIONAL_LIGHT_FLAGS_SHADOWS_ENABLED_BIT) != 0u) {
            seen = fetch_directional_shadow(i, in.world_position, normal, view_z, in.position.xy);
        }
        let facing = saturate(dot(normal, to_sun));
        let behind = saturate(-dot(to_eye, to_sun));
        let clear = body * (0.18 + 1.6 * behind * behind * behind * falling);
        let foam = vec3<f32>(foam_albedo(water.bright) * 0.25 * (1.0 - facing) / PI);
        sum += seen * lights.directional_lights[i].color.rgb * mix(clear, foam, water.foam);
    }

    let sky = 0.5 * fall_sheet.zenith.rgb + 0.4 * fall_sheet.horizon.rgb;
    let mirrors = 0.02 + 0.98 * pow(1.0 - saturate(dot(normal, to_eye)), 5.0);
    let clear = body * sky * 1.4 * (1.0 - mirrors) + mirrored_sky(reflect(-to_eye, normal)) * mirrors * mix(POOLED_SKY, 1.0, falling);
    let foam = vec3<f32>(0.64 * saturate(0.5 + 0.22 * water.bright)) * sky * FOAM_SKY_SHARE;
    return view.exposure * (sum + mix(clear, foam, water.foam));
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    // Every screen derivative is taken here, in uniform control flow, before any branch.
    let at = vec2<f32>(in.uv.x, arrival_seconds(in.uv));
    let d_dx = dpdx(at);
    let d_dy = dpdy(at);
    let dp_dx = dpdx(in.world_position.xyz);
    let dp_dy = dpdy(in.world_position.xyz);

@if(MAY_DISCARD)
    if (is_a_back_nobody_sees(is_front)) {
        discard;
    }

    var pbr_input = pbr_input_from_standard_material(in, is_front);

    let stream = flow_layer(STREAM, at, d_dx, d_dy);
    let chop = flow_layer(CHOP, at, d_dx, d_dy);
    let lace = flow_layer(LACE, at, d_dx, d_dy);
    let silk = flow_layer(SILK, at, d_dx, d_dy);
    let curl = flow_layer(CURL, at, d_dx, d_dy);
    let bubbles = flow_layer(BUBBLES, at, d_dx, d_dy);

    // The ripple: broad stream and curl, fine chop and silk.
    let surface_normal = sheet_normal(normalize(pbr_input.world_normal), at.y);
    let axes = surface_axes(surface_normal, dp_dx, dp_dy, d_dx, d_dy);
    let slope = 0.45 * stream.slope + 0.30 * curl.slope + 0.15 * chop.slope + 0.10 * silk.slope;
    let tilt = flow.normal_strength * RIPPLE_TILT * (slope.x * axes.across + slope.y * axes.arrival);
    var normal = normalize(surface_normal - tilt);

    var painted = in.color.rgb;
@if(MAY_DISCARD)
    if (fall_sheet.clock.w > 0.0) {
        // The paint's falling streaks and torn edge belong to the fall the city has without the real one.
        painted = vec3<f32>(shore_foam(painted.r, in.uv), 0.0, 0.0);
    }
    var foam = foam_amount(painted, lace.value, silk.value, bubbles.value);
    // The share of the fine ripple the pixel can no longer show goes into the roughness.
    let unresolved = 1.0 - (0.15 * chop.kept + 0.10 * silk.kept) / 0.25;
    let depth_light = flow.transmission * (0.5 + 0.5 * curl.value);
    let body = mix(DEEP_WATER, SHALLOW_WATER, depth_light);
    var colour = mix(body, FOAM, foam);

@if(MAY_DISCARD)
    let real_share = real_water_share(in.uv);
@if(MAY_DISCARD)
    let fine_share = max(real_share, fine_foam_share(at.y, in.world_position.xyz));
@if(MAY_DISCARD)
    var torn = TornWater(1.0, 0.0, 1.0, vec2<f32>(0.0), 0.5);
@if(MAY_DISCARD)
    if (fine_share > 0.0) {
        torn = torn_water(in.uv, in.world_position.xyz, painted.r);
        if (at.y > 0.0 && is_torn_away(torn, in.position.xy)) {
            discard;
        }
        let folded = normalize(surface_normal - vec3<f32>(torn.slope.x, 0.0, torn.slope.y));
        normal = toward_the_eye(normalize(mix(normal, folded, real_share)), in.world_position.xyz);
        foam = mix(foam, torn.foam, fine_share);
        colour = mix(mix(body, body_past(at.y), real_share),
            mix(FOAM, vec3<f32>(foam_albedo(torn.bright)), fine_share), foam);
        pbr_input.material.metallic *= 1.0 - real_share;
    }

    pbr_input.N = normal;
    pbr_input.clearcoat_N = normal;
    pbr_input.material.base_color = vec4<f32>(colour, 1.0);
    pbr_input.material.perceptual_roughness = max(
        mix(flow.roughness_clear, flow.roughness_foam, foam),
        ROUGHNESS_UNRESOLVED * unresolved,
    );
    pbr_input.material.clearcoat *= 1.0 - foam;
    pbr_input.material.clearcoat_perceptual_roughness = max(
        pbr_input.material.clearcoat_perceptual_roughness,
        COAT_ROUGHNESS_UNRESOLVED * unresolved,
    );

    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
@if(MAY_DISCARD)
    if (real_share > 0.0) {
        out.color += vec4<f32>(real_share * light_through(torn, at.y, normal, in), 0.0);
    }
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
