// The city's weathered stone (`StoneMaterial`, home/art/stone.rs): Bevy's PBR path, with the stone
// darkened and dulled in wide patches. The patches come from the world position, never from the
// texture coordinates, so they do not repeat with the maps and run on over neighbouring parts.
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
import gt_surface::plugin::noise::fbm;

@if(SURFACE_PROCEDURAL && BINDLESS)
import bevy_pbr::render::mesh_bindings::mesh;

// The strengths and sizes: home/art/stone.rs holds their values.
struct StoneUniform {
    strength: f32,
    darkest: f32,
    dulled: f32,
    roughened: f32,
    patch_m: f32,
    slice_m: f32,
    onset: f32,
    full: f32,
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

// The noise octaves: patches of the uniform's `patch_m`, then about a half and a quarter of it.
const OCTAVES: i32 = 3;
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

@if(SURFACE_PROCEDURAL)
fn slice_noise(p: vec2<f32>, slice: f32, period: f32, w: f32) -> f32 {
    return fbm(p + slice * SLICE_SHIFT, period, OCTAVES, w).x;
}

// Noise in the world's three dimensions, about -0.8 to 0.9: the ground plane's noise, blended with
// height from one slice to the next. So a wall varies up its height as well as along it.
@if(SURFACE_PROCEDURAL)
fn world_noise(p: vec3<f32>, stone: StoneUniform, w: f32) -> f32 {
    let height = p.y / stone.slice_m;
    let below = floor(height);
    let t = smoothstep(0.0, 1.0, height - below);
    let low = slice_noise(p.xz, below, stone.patch_m, w);
    let high = slice_noise(p.xz, below + 1.0, stone.patch_m, w);
    // A mix of two unrelated fields has less contrast than either; the division gives it back.
    return mix(low, high, t) / sqrt((1.0 - t) * (1.0 - t) + t * t);
}

// Old stone: darker, duller and a little rougher where the noise is high. Nothing turns lighter and
// no hue moves.
@if(SURFACE_PROCEDURAL)
fn weathered(pbr_input: PbrInput, in: VertexOutput) -> PbrInput {
    let stone = stone_values(in);
    let p = in.world_position.xyz;
    let w = max(length(dpdx(p)), length(dpdy(p)));
    let depth = smoothstep(stone.onset, stone.full, world_noise(p, stone, w)) * stone.strength;
    var out = pbr_input;
    let colour = out.material.base_color.rgb;
    let grey = vec3<f32>(dot(colour, LUMINANCE));
    let shade = mix(1.0, stone.darkest, depth);
    out.material.base_color = vec4<f32>(
        mix(colour, grey, depth * stone.dulled) * shade,
        out.material.base_color.a,
    );
    out.material.perceptual_roughness =
        saturate(out.material.perceptual_roughness + depth * stone.roughened);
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
