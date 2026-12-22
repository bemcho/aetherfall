// The city's weathered stone (`StoneMaterial`, home/art/stone.rs): Bevy's PBR path, with old
// limestone's unevenness in the base colour. Three things change a pixel's tone and warmth:
//
//  - its block, told apart by the colour map's own coordinates, so the edges lie in the drawn
//    joints. Stone without a regular grid gets soft variation of a block's size instead;
//  - wide patches from the world position, weaker far away;
//  - damp and dirt where the screen-space occlusion finds a hollow or a corner. Only a camera
//    with that occlusion has any.
//
// With the detail off (`SURFACE_PROCEDURAL` unset) this is Bevy's own forward fragment.

import bevy_pbr::{
    decal::clustered::apply_decals,
    render::{
        forward_io::{VertexOutput, FragmentOutput},
        pbr_fragment::pbr_input_from_standard_material,
        pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
        pbr_types::{PbrInput, STANDARD_MATERIAL_FLAGS_UNLIT_BIT},
    },
};

@if(VISIBILITY_RANGE_DITHER)
import bevy_pbr::render::pbr_functions::visibility_range_dither;

@if(SURFACE_PROCEDURAL)
import bevy_pbr::render::mesh_view_bindings::view;

@if(SURFACE_PROCEDURAL)
import gt_surface::plugin::{filter::shows, noise::{fbm, pcg2d}};

@if(SURFACE_PROCEDURAL && BINDLESS)
import bevy_pbr::render::mesh_bindings::mesh;

// The block grid of the map and the strengths: home/art/stone.rs holds their values. The tones
// are shares of the stone's brightness (linear colour), the warmths shares moved from blue to red.
struct StoneUniform {
    // Blocks along and up one repeat of the colour map; no columns means no regular blocks.
    columns: f32,
    rows: f32,
    block_tone: f32,
    block_warmth: f32,
    wide_tone: f32,
    mottle_tone: f32,
    dirt_tone: f32,
    dirt_warmth: f32,
}

@if(SURFACE_PROCEDURAL && BINDLESS)
struct StoneIndices {
    material: u32,
}

@if(SURFACE_PROCEDURAL && BINDLESS)
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<storage> stone_indices: array<StoneIndices>;

@if(SURFACE_PROCEDURAL && BINDLESS)
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var<storage> stone_array: array<StoneUniform>;

@if(SURFACE_PROCEDURAL && !BINDLESS)
@group(constants::MATERIAL_BIND_GROUP) @binding(50) var<uniform> stone_uniform: StoneUniform;

// Each noise has this many octaves: its own width and about half of it.
const OCTAVES: i32 = 2;
// The width of the widest patches, and the height between the noise slices that a wall's patches
// are blended from.
const WIDE_M: f32 = 80.0;
const WIDE_SLICE_M: f32 = 24.0;
// The camera distances between which the wide patches weaken, and what is left of them far away,
// so that the whole city does not look blotchy.
const WIDE_NEAR_M: f32 = 150.0;
const WIDE_FAR_M: f32 = 700.0;
const WIDE_FAR_SHARE: f32 = 0.4;
// The soft variation of stone without regular blocks, about a block wide and high.
const MOTTLE_M: f32 = 2.5;
const MOTTLE_SLICE_M: f32 = 2.5;
// The noise value that takes a full strength; about one pixel in twelve (8%) lies beyond it.
const NOISE_SPAN: f32 = 0.35;
// How far a block's edge is softened, as a share of the block: inside the drawn joint.
const JOINT_SOFT: f32 = 0.02;
// The share of the blocks' warmth that darker patches gain and lighter ones lose.
const PATCH_WARMTH: f32 = 0.5;
// The share of the light an occluded pixel loses where damp starts and where it is full.
const DIRT_FROM: f32 = 0.05;
const DIRT_FULL: f32 = 0.35;
// How far the noise's domain moves from one height slice to the next, so the slices differ.
const SLICE_SHIFT: vec2<f32> = vec2<f32>(317.0, 191.0);
const LUMINANCE: vec3<f32> = vec3<f32>(0.2126, 0.7152, 0.0722);

@if(SURFACE_PROCEDURAL && BINDLESS)
fn stone_values(in: VertexOutput) -> StoneUniform {
    let slot = mesh[in.instance_index].material_and_lightmap_bind_group_slot & 0xffffu;
    return stone_array[stone_indices[slot].material];
}

@if(SURFACE_PROCEDURAL && !BINDLESS)
fn stone_values(in: VertexOutput) -> StoneUniform {
    return stone_uniform;
}

// The colour map's coordinates, as Bevy samples it. They count on past one repeat.
@if(SURFACE_PROCEDURAL && VERTEX_UVS_A)
fn map_uv(pbr_input: PbrInput, in: VertexOutput) -> vec2<f32> {
    return (pbr_input.material.uv_transform * vec3<f32>(in.uv, 1.0)).xy;
}

@if(SURFACE_PROCEDURAL && !VERTEX_UVS_A)
fn map_uv(pbr_input: PbrInput, in: VertexOutput) -> vec2<f32> {
    return vec2<f32>(0.0);
}

// Two numbers from -1 to 1 for a block: its tone and its warmth. The block is counted in whole
// numbers and hashed as integers, so it stays the same block far from the origin and below it.
@if(SURFACE_PROCEDURAL)
fn block_random(block: vec2<i32>) -> vec2<f32> {
    return vec2<f32>(pcg2d(bitcast<vec2<u32>>(block))) * (2.0 / 4294967295.0) - 1.0;
}

// The values of the row `row` at `x` blocks along it, mixed across the nearest head joint.
// Every second row is shifted by half a block, as the maps lay them.
@if(SURFACE_PROCEDURAL)
fn row_values(x: f32, row: i32, soft: f32) -> vec2<f32> {
    let along = x - 0.5 * f32(row & 1);
    let joint = round(along);
    let after = smoothstep(-soft, soft, along - joint);
    let next = i32(joint);
    return mix(
        block_random(vec2<i32>(next - 1, row)),
        block_random(vec2<i32>(next, row)),
        after,
    );
}

// The values of the block at `grid`, mixed across the nearest course joint too.
@if(SURFACE_PROCEDURAL)
fn block_values(grid: vec2<f32>, soft: vec2<f32>) -> vec2<f32> {
    let joint = round(grid.y);
    let above = smoothstep(-soft.y, soft.y, grid.y - joint);
    let next = i32(joint);
    return mix(row_values(grid.x, next - 1, soft.x), row_values(grid.x, next, soft.x), above);
}

// How far a block's edge is mixed: over the pixel, but never less than the joint hides.
@if(SURFACE_PROCEDURAL && SURFACE_UNFILTERED)
fn edge_soft(footprint: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(JOINT_SOFT);
}

@if(SURFACE_PROCEDURAL && !SURFACE_UNFILTERED)
fn edge_soft(footprint: vec2<f32>) -> vec2<f32> {
    return clamp(footprint, vec2<f32>(JOINT_SOFT), vec2<f32>(0.5));
}

@if(SURFACE_PROCEDURAL)
fn slice_noise(p: vec2<f32>, slice: f32, period: f32, w: f32) -> f32 {
    return fbm(p + slice * SLICE_SHIFT, period, OCTAVES, w).x;
}

// Noise in the world's three dimensions, from -1 to 1 and 0 on average: the ground plane's noise,
// blended with height from one slice to the next. So a wall varies up its height as well as along
// it.
@if(SURFACE_PROCEDURAL)
fn world_noise(p: vec3<f32>, period: f32, slice_m: f32, w: f32) -> f32 {
    let height = p.y / slice_m;
    let below = floor(height);
    let t = smoothstep(0.0, 1.0, height - below);
    let low = slice_noise(p.xz, below, period, w);
    let high = slice_noise(p.xz, below + 1.0, period, w);
    // A mix of two unrelated fields has less contrast than either; the division gives it back.
    let noise = mix(low, high, t) / sqrt((1.0 - t) * (1.0 - t) + t * t);
    return clamp(noise / NOISE_SPAN, -1.0, 1.0);
}

// The colour moved towards red (or blue) by `warmth`, at the same brightness.
@if(SURFACE_PROCEDURAL)
fn warmed(colour: vec3<f32>, warmth: f32) -> vec3<f32> {
    let tinted = colour * vec3<f32>(1.0 + warmth, 1.0, 1.0 - warmth);
    return tinted * (dot(colour, LUMINANCE) / max(dot(tinted, LUMINANCE), 1.0e-5));
}

// Old limestone: lighter and darker, warmer and cooler around the map's own colour, and darker
// where it is damp.
@if(SURFACE_PROCEDURAL)
fn weathered(pbr_input: PbrInput, in: VertexOutput) -> PbrInput {
    let stone = stone_values(in);
    let p = in.world_position.xyz;
    // Derivatives come first, before any branch.
    let w = max(length(dpdx(p)), length(dpdy(p)));
    let grid = map_uv(pbr_input, in) * vec2<f32>(stone.columns, stone.rows);
    let footprint = fwidth(grid);

    var tone = 0.0;
    var warmth = 0.0;
    if stone.columns > 0.0 {
        // A block finer than the pixel fades to the average of all blocks, which is no change.
        let seen = shows(1.0, max(footprint.x, footprint.y));
        let block = block_values(grid, edge_soft(footprint)) * seen;
        tone = block.x * stone.block_tone;
        warmth = block.y * stone.block_warmth;
    } else {
        let mottle = world_noise(p, MOTTLE_M, MOTTLE_SLICE_M, w);
        tone = mottle * stone.mottle_tone;
        warmth = -mottle * stone.block_warmth * PATCH_WARMTH;
    }

    let far = smoothstep(WIDE_NEAR_M, WIDE_FAR_M, length(view.world_position.xyz - p));
    let wide = world_noise(p, WIDE_M, WIDE_SLICE_M, w) * mix(1.0, WIDE_FAR_SHARE, far);
    tone += wide * stone.wide_tone;
    warmth -= wide * stone.block_warmth * PATCH_WARMTH;

    // Without screen-space occlusion this is 1 everywhere, and nothing is damp.
    let occluded = 1.0 - dot(pbr_input.diffuse_occlusion, LUMINANCE);
    let damp = smoothstep(DIRT_FROM, DIRT_FULL, occluded);
    tone -= damp * stone.dirt_tone;
    warmth += damp * stone.dirt_warmth;

    var out = pbr_input;
    let colour = out.material.base_color;
    out.material.base_color = vec4<f32>(warmed(colour.rgb, warmth) * max(1.0 + tone, 0.0), colour.a);
    return out;
}
@else
fn weathered(pbr_input: PbrInput, in: VertexOutput) -> PbrInput {
    return pbr_input;
}

@fragment
fn fragment(
    vertex_output: VertexOutput,
    @builtin(front_facing) is_front: bool,
) -> FragmentOutput {
@if(VISIBILITY_RANGE_DITHER)
    visibility_range_dither(vertex_output.position, vertex_output.visibility_range_dither);

    var pbr_input = weathered(
        pbr_input_from_standard_material(vertex_output, is_front),
        vertex_output,
    );
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color
    );
    apply_decals(&pbr_input);

    var out: FragmentOutput;
    if (pbr_input.material.flags & STANDARD_MATERIAL_FLAGS_UNLIT_BIT) == 0u {
        out.color = apply_pbr_lighting(pbr_input);
    } else {
        out.color = pbr_input.material.base_color;
    }
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
