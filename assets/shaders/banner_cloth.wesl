// The cloth of the Weigh House's two banners (`BannerMaterial`, home/art/banners.rs). It hangs from
// its upper edge: long slow waves run down it and grow towards the free end, now and then that end
// turns, and a new cloth comes down over the old one behind one thick curl. The forward pass and the
// prepass (depth, normals and the shadow maps) share the vertex stage, so the cloth, its depth and
// its shadow agree.
//
// In the model's own metres: x across the cloth, y up, z out from the wall. UV_0 runs once over the
// cloth, from 0 at its upper edge to 1 at its lowest point.

import bevy_pbr::render::{
    mesh_functions,
    view_transformations::position_world_to_clip,
};
@if(PREPASS_PIPELINE) import bevy_pbr::prepass::io::{Vertex, VertexOutput, decompress_vertex};
@else import bevy_pbr::render::forward_io::{Vertex, VertexOutput, decompress_vertex};
@if(!PREPASS_PIPELINE)
import bevy_pbr::{
    decal::clustered::apply_decals,
    render::{
        forward_io::FragmentOutput,
        mesh_view_bindings::view,
        pbr_fragment::pbr_input_from_standard_material,
        pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
    },
};
@if(!PREPASS_PIPELINE && VISIBILITY_RANGE_DITHER)
import bevy_pbr::render::pbr_functions::visibility_range_dither;

// `BannerUniform` of banners.rs.
struct BannerUniform {
    // The middle of the upper edge.
    top: vec3<f32>,
    length_m: f32,
    // This picture's motion: how far the long (x) and the short waves (y) have run, in waves, the
    // turn of the free end in radians (z) and how far down the curl of a change is, in metres (w).
    now: vec4<f32>,
    // The same for the picture drawn before.
    before: vec4<f32>,
    // The designs above the curl (x) and below it (y), as places in the picture of all three.
    designs: vec2<f32>,
    // How far the upper design has faded in below the curl, too.
    faded: f32,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(50) var<uniform> banner: BannerUniform;
// The designs side by side.
@if(!PREPASS_PIPELINE)
@group(constants::MATERIAL_BIND_GROUP) @binding(51) var designs: texture_2d<f32>;
@if(!PREPASS_PIPELINE)
@group(constants::MATERIAL_BIND_GROUP) @binding(52) var designs_sampler: sampler;

const TAU: f32 = 6.28318531;
const DESIGNS: f32 = 3.0;

// The most the two waves together push the free end to and fro, and the share of the long ones.
const SWAY_M: f32 = 0.9;
const LONG_SHARE: f32 = 0.75;
const LONG_WAVE_M: f32 = 18.0;
const SHORT_WAVE_M: f32 = 11.0;
// A waving cloth hangs less deep. Its mean loss at the free end, as a share of its length.
const LIFT_SHARE: f32 = 0.0045;
// The free end turns from this share of the length on and has its whole turn from the second one on.
const TURNS_FROM: f32 = 0.6;
const TURNS_TO: f32 = 0.92;
// The curl that brings a new cloth: how far it stands out and half its height.
const CURL_M: f32 = 0.8;
const CURL_HALF_M: f32 = 1.6;
// Below this depth the curl has its whole thickness.
const CURL_WHOLE_FROM_M: f32 = 3.0;
// The step over which the slope of the moved cloth is taken.
const SLOPE_STEP_M: f32 = 0.05;
// The hem of the new cloth: how soft its edge is and how it darkens the old cloth under it.
const HEM_SOFT_M: f32 = 0.06;
const HEM_SHADE: f32 = 0.35;
const HEM_SHADE_M: f32 = 0.9;

// Where the point `p` of the resting cloth hangs under `motion`. banners.rs has the same measures,
// and its tests keep the cloth off the wall behind it.
fn hung(p: vec3<f32>, motion: vec4<f32>) -> vec3<f32> {
    let depth_m = max(banner.top.y - p.y, 0.0);
    let share = min(depth_m / banner.length_m, 1.0);
    let waves = mix(sin(TAU * (depth_m / SHORT_WAVE_M - motion.y)),
                    sin(TAU * (depth_m / LONG_WAVE_M - motion.x)), LONG_SHARE);
    let from_curl = (depth_m - motion.w) / CURL_HALF_M;
    let curl = CURL_M * exp(-from_curl * from_curl) * smoothstep(0.0, CURL_WHOLE_FROM_M, depth_m);
    let turn = motion.z * smoothstep(TURNS_FROM, TURNS_TO, share);
    let across = p.x - banner.top.x;
    let out = p.z - banner.top.z;
    return vec3<f32>(
        banner.top.x + across * cos(turn) - out * sin(turn),
        p.y + LIFT_SHARE * depth_m * share * share * share,
        banner.top.z + across * sin(turn) + out * cos(turn)
            + SWAY_M * share * sqrt(share) * waves + curl);
}

// How the moved cloth stands at `p`: its ways across, up and out.
fn frame_at(p: vec3<f32>, motion: vec4<f32>) -> mat3x3<f32> {
    let here = hung(p, motion);
    let across = normalize(hung(p + vec3<f32>(SLOPE_STEP_M, 0.0, 0.0), motion) - here);
    // Down the cloth: over its upper edge there is nothing to lean on.
    let up = normalize(here - hung(p - vec3<f32>(0.0, SLOPE_STEP_M, 0.0), motion));
    return mat3x3<f32>(across, up, cross(across, up));
}

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    out.world_position = mesh_functions::mesh_position_local_to_world(
        world_from_local, vec4<f32>(hung(vertex.position, banner.now), 1.0));
    out.position = position_world_to_clip(out.world_position.xyz);

@if(PREPASS_PIPELINE && UNCLIPPED_DEPTH_ORTHO_EMULATION) {
    out.unclipped_depth = out.position.z;
    out.position.z = min(out.position.z, 1.0);
}

@if(VERTEX_UVS_A)
    out.uv = vertex.uv;
@if(VERTEX_UVS_B)
    out.uv_b = vertex.uv_b;

@if(VERTEX_NORMALS && (!PREPASS_PIPELINE || NORMAL_PREPASS_OR_DEFERRED_PREPASS)) {
    let stands = frame_at(vertex.position, banner.now);
    out.world_normal = mesh_functions::mesh_normal_local_to_world(
        stands * vertex.normal, vertex_in.instance_index);
    @if(VERTEX_TANGENTS)
    out.world_tangent = mesh_functions::mesh_tangent_local_to_world(
        world_from_local, vec4<f32>(stands * vertex.tangent.xyz, vertex.tangent.w),
        vertex_in.instance_index);
}

@if(VERTEX_COLORS)
    out.color = vertex.color;

    // The cloth where the picture before had it, so that the motion vector holds its own motion.
@if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS)
    out.previous_world_position = mesh_functions::mesh_position_local_to_world(
        mesh_functions::get_previous_world_from_local(vertex_in.instance_index),
        vec4<f32>(hung(vertex.position, banner.before), 1.0));

@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;

@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(
        vertex_in.instance_index, world_from_local[3]);

    return out;
}

// The colour of `design` at `uv`. `across` and `down` are the pixel's steps in `uv`: the picture's
// own steps would leap where one design ends and the next begins.
@if(!PREPASS_PIPELINE)
fn design_at(design: f32, uv: vec2<f32>, across: vec2<f32>, down: vec2<f32>) -> vec4<f32> {
    let one = vec2<f32>(1.0 / DESIGNS, 1.0);
    let place = vec2<f32>(clamp(uv.x, 0.001, 0.999) + design, uv.y) * one;
    return textureSampleGrad(designs, designs_sampler, place, across * one, down * one);
}

// The cloth's colour at `uv`: the new design down to the curl and the old one below it.
@if(!PREPASS_PIPELINE)
fn cloth_colour(uv: vec2<f32>) -> vec4<f32> {
    let finer = exp2(view.mip_bias);
    let across = dpdx(uv) * finer;
    let down = dpdy(uv) * finer;
    let upper = design_at(banner.designs.x, uv, across, down);
    if banner.designs.x == banner.designs.y {
        return upper;
    }
    let under_hem_m = uv.y * banner.length_m - banner.now.w;
    let lower = design_at(banner.designs.y, uv, across, down);
    let shaded = lower.rgb * (1.0 - HEM_SHADE * exp(-max(under_hem_m, 0.0) / HEM_SHADE_M));
    let old = vec4<f32>(mix(shaded, upper.rgb, banner.faded), lower.a);
    return mix(upper, old, smoothstep(-HEM_SOFT_M, HEM_SOFT_M, under_hem_m));
}

@if(!PREPASS_PIPELINE)
@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
@if(VISIBILITY_RANGE_DITHER)
    visibility_range_dither(in.position, in.visibility_range_dither);

    var pbr_input = pbr_input_from_standard_material(in, is_front);
@if(VERTEX_UVS_A)
    pbr_input.material.base_color *= cloth_colour(in.uv);
    apply_decals(&pbr_input);

    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
