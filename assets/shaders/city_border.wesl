// The border between rock and paving on a marked mesh (home/art/stone/border.rs): a soft, opaque
// mix driven by the vertex colour's alpha, 1 on paving and 0 on rock, by the equations of the
// release's shader contract (evidence/shader-contract.md). On the grey rock the sand rock runs out
// instead, which city_stone.wesl draws; here it only keeps its own relief.
//
// Compiled into the game. The stone's main pass (city_stone.wesl) imports the material's bindings
// and the mix from here. In a normal prepass this module is the marked mesh's fragment shader, so
// that screen-space occlusion sees the surface that is drawn: a camera with that prepass takes its
// normals from it.

import bevy_pbr::render::mesh_bindings::mesh;

@if(BORDER_BLEND)
import bevy_pbr::render::{mesh_view_bindings::view, pbr_bindings};

@if(BORDER_BLEND && BINDLESS)
import bevy_pbr::render::pbr_bindings::material_indices;

@if(BORDER_BLEND && BINDLESS)
import bevy_render::bindless::{bindless_samplers_filtering, bindless_textures_2d};

@if(BORDER_BLEND)
import bevy_pbr::render::{pbr_functions, pbr_types};

@if(BORDER_BLEND && PREPASS_PIPELINE && NORMAL_PREPASS)
import bevy_pbr::{
    prepass::io as prepass_io,
    render::{pbr_functions::SampleBias, pbr_prepass_functions},
};

// The block grid of the map, the strengths and the border: home/art/stone.rs holds their values.
// The tones are shares of the stone's brightness (linear colour), the warmths shares moved from
// blue to red.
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
    // Only a marked mesh reads the rest: which side of the border it is (`PAVING_SIDE` and so on),
    // the blocks of the other side's map, and where the city's root stands, from which the
    // contract's metres are counted.
    side: u32,
    incoming_columns: f32,
    incoming_rows: f32,
    city_root: vec3<f32>,
}

// The sides of a border: `Side::in_shader` of home/art/stone/border.rs holds their numbers.
const PAVING_SIDE: u32 = 0u;
const ROCK_SIDE: u32 = 1u;
const GREY_SIDE: u32 = 2u;

// One entry for each binding of the extension, used or not: the game fills all four.
@if(BINDLESS)
struct StoneIndices {
    material: u32,
    incoming: u32,
    incoming_sampler: u32,
    lamps: u32,
}

@if(BINDLESS)
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<storage> stone_indices: array<StoneIndices>;

@if(BINDLESS)
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var<storage> stone_array: array<StoneUniform>;

@if(!BINDLESS)
@group(constants::MATERIAL_BIND_GROUP) @binding(50) var<uniform> stone_uniform: StoneUniform;

// The other side's colour map: the sand rock's for the paving and the grey rock, the paving's for
// the rock side.
@if(BORDER_BLEND && !BINDLESS)
@group(constants::MATERIAL_BIND_GROUP) @binding(51) var incoming_texture: texture_2d<f32>;

@if(BORDER_BLEND && !BINDLESS)
@group(constants::MATERIAL_BIND_GROUP) @binding(52) var incoming_sampler: sampler;

// The mesh's place in the bind group arrays. Without them it is not looked at.
@if(BINDLESS)
fn stone_slot(instance: u32) -> u32 {
    return mesh[instance].material_and_lightmap_bind_group_slot & 0xffffu;
}

@if(BINDLESS)
fn stone_values(instance: u32) -> StoneUniform {
    return stone_array[stone_indices[stone_slot(instance)].material];
}

@if(!BINDLESS)
fn stone_values(instance: u32) -> StoneUniform {
    return stone_uniform;
}

// One repeat of the rock, box-projected, and of the paving, in metres.
const ROCK_REPEAT_M: f32 = 7.5;
const PAVING_REPEAT_M: f32 = 24.0;
// What the other side's map is tinted with, on the paving side and on the rock side. The installed
// city decides it: each is the other side's material factor times its mean corner tint.
const ROCK_ON_PAVING: vec3<f32> = vec3<f32>(0.368, 0.275, 0.190);
const PAVING_ON_ROCK: vec3<f32> = vec3<f32>(0.695, 0.690, 0.488);
// How sharply the box projection passes from one face to the next.
const BOX_BLEND: f32 = 0.28;
const ROCK_LUMINANCE: vec3<f32> = vec3<f32>(0.2126, 0.7152, 0.0722);

// The point in the contract's metres: from the city's root, x east, y up, z south.
@if(BORDER_BLEND)
fn city_metres(world_position: vec4<f32>, stone: StoneUniform) -> vec3<f32> {
    return world_position.xyz - stone.city_root;
}

// The contract's Blender coordinates, in which its preview projects the rock: east, north, up.
@if(BORDER_BLEND)
fn blender(v: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(v.x, -v.z, v.y);
}

@if(BORDER_BLEND && BINDLESS)
fn rock_sample(
    slot: u32,
    stone: StoneUniform,
    uv: vec2<f32>,
    ddx: vec2<f32>,
    ddy: vec2<f32>,
) -> vec3<f32> {
    var texture_id = stone_indices[slot].incoming;
    var sampler_id = stone_indices[slot].incoming_sampler;
    // The rock side's own colour map is the rock.
    if stone.side == ROCK_SIDE {
        texture_id = material_indices[slot].base_color_texture;
        sampler_id = material_indices[slot].base_color_sampler;
    }
    return textureSampleGrad(
        bindless_textures_2d[texture_id],
        bindless_samplers_filtering[sampler_id],
        uv,
        ddx,
        ddy,
    ).rgb;
}

@if(BORDER_BLEND && !BINDLESS)
fn rock_sample(
    slot: u32,
    stone: StoneUniform,
    uv: vec2<f32>,
    ddx: vec2<f32>,
    ddy: vec2<f32>,
) -> vec3<f32> {
    // The rock side's own colour map is the rock.
    if stone.side == ROCK_SIDE {
        return textureSampleGrad(
            pbr_bindings::base_color_texture,
            pbr_bindings::base_color_sampler,
            uv,
            ddx,
            ddy,
        ).rgb;
    }
    return textureSampleGrad(incoming_texture, incoming_sampler, uv, ddx, ddy).rgb;
}

// One face of the box: `point` and its screen derivatives lie in the face's plane, in metres.
// `turn` is -1 on the faces whose map the contract mirrors. The map's v runs down in glTF, up in
// Blender.
@if(BORDER_BLEND)
fn rock_face(
    slot: u32,
    stone: StoneUniform,
    point: vec2<f32>,
    ddx: vec2<f32>,
    ddy: vec2<f32>,
    turn: f32,
) -> vec3<f32> {
    let flip = vec2<f32>(turn, -1.0) / ROCK_REPEAT_M;
    let bias = exp2(view.mip_bias);
    let uv = point * flip + vec2<f32>(0.0, 1.0);
    return rock_sample(slot, stone, uv, ddx * flip * bias, ddy * flip * bias);
}

// The rock of the border, box-projected from the mesh's own normal. `ddx` and `ddy` are the screen
// derivatives of `metres`, taken by the caller before any branch.
@if(BORDER_BLEND)
fn border_rock(
    instance: u32,
    stone: StoneUniform,
    metres: vec3<f32>,
    ddx: vec3<f32>,
    ddy: vec3<f32>,
    normal: vec3<f32>,
) -> vec3<f32> {
    // The grey rock takes nothing from here, neither its mix nor its relief.
    if stone.side == GREY_SIDE {
        return vec3<f32>(0.0);
    }
@if(BINDLESS)
    let slot = stone_slot(instance);
@else
    let slot = 0u;
    let p = blender(metres);
    let px = blender(ddx);
    let py = blender(ddy);
    let n = blender(normal);
    let share = abs(n) / (abs(n.x) + abs(n.y) + abs(n.z));
    let cut = max(share - max(share.x, max(share.y, share.z)) + BOX_BLEND, vec3<f32>(0.0));
    let weight = cut / (cut.x + cut.y + cut.z);
    let x = rock_face(slot, stone, p.yz, px.yz, py.yz, select(1.0, -1.0, n.x > 0.0));
    let y = rock_face(slot, stone, p.xz, px.xz, py.xz, select(1.0, -1.0, n.y < 0.0));
    let z = rock_face(slot, stone, p.xy, px.xy, py.xy, select(1.0, -1.0, n.z > 0.0));
    return x * weight.x + y * weight.y + z * weight.z;
}

// The contract's fade: the vertex's share sharpened by the rock's brightness, then eased.
@if(BORDER_BLEND)
fn faded(share: f32, rock: vec3<f32>) -> f32 {
    let luminance = dot(rock, ROCK_LUMINANCE);
    let t = clamp((share * (0.94 + 0.85 * luminance) - 0.035) / 0.905, 0.0, 1.0);
    return t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
}

// Which normal a use takes. What the surface is (the rock's box projection, its mirrored U, the
// rock side's up-facing gate) goes by `authored`, the mesh's own vertex normal, so that nothing
// changes with where it is seen from. The mix with the mapped normal goes by the face seen: on the
// back of a double-sided surface Bevy turns the mapped normal round, and the two must agree.
@if(BORDER_BLEND)
fn face_normal(
    authored: vec3<f32>,
    mesh_flags: u32,
    material_flags: u32,
    is_front: bool,
) -> vec3<f32> {
    let double_sided = (material_flags & pbr_types::STANDARD_MATERIAL_FLAGS_DOUBLE_SIDED_BIT) != 0u;
    let front = pbr_functions::winding_corrected_front_facing(mesh_flags, is_front);
    if double_sided && !front {
        return -authored;
    }
    return authored;
}

// How much of the other side shows. `alpha` is the vertex colour's: 1 on paving, 0 on rock. The
// rock takes paving only where it faces up.
@if(BORDER_BLEND)
fn border_amount(stone: StoneUniform, rock: vec3<f32>, authored: vec3<f32>, alpha: f32) -> f32 {
    if stone.side == GREY_SIDE {
        return 0.0;
    }
    let paving = clamp(alpha, 0.0, 1.0);
    if stone.side == ROCK_SIDE {
        return faded(paving, rock) * clamp((authored.y - 0.15) * 1.75, 0.0, 1.0);
    }
    return faded(1.0 - paving, rock);
}

// How much of the mesh's own relief is left under `amount` of the other side. The two rocks share
// one relief map, so the grey rock keeps all of it.
@if(BORDER_BLEND)
fn relief_left(stone: StoneUniform, amount: f32) -> f32 {
    return select(1.0 - amount, 1.0, stone.side == GREY_SIDE);
}

// The other side's colour, tinted: the rock on the paving side, the paving on the rock side.
@if(BORDER_BLEND)
fn incoming_colour(
    instance: u32,
    stone: StoneUniform,
    rock: vec3<f32>,
    metres: vec3<f32>,
    ddx: vec3<f32>,
    ddy: vec3<f32>,
) -> vec3<f32> {
    let bias = exp2(view.mip_bias) / PAVING_REPEAT_M;
    let uv = metres.xz / PAVING_REPEAT_M;
    let uv_ddx = ddx.xz * bias;
    let uv_ddy = ddy.xz * bias;
@if(BINDLESS) {
    let slot = stone_slot(instance);
    let paving = textureSampleGrad(
        bindless_textures_2d[stone_indices[slot].incoming],
        bindless_samplers_filtering[stone_indices[slot].incoming_sampler],
        uv,
        uv_ddx,
        uv_ddy,
    ).rgb;
}
@else {
    let paving = textureSampleGrad(incoming_texture, incoming_sampler, uv, uv_ddx, uv_ddy).rgb;
}
    if stone.side == ROCK_SIDE {
        return paving * PAVING_ON_ROCK;
    }
    return rock * ROCK_ON_PAVING;
}

// Bevy's prepass fragment for this surface (`bevy_pbr::render::pbr_prepass`), with the normal
// map's strength fading where the other side takes over, as the main pass fades it.
@if(BORDER_BLEND && PREPASS_PIPELINE && NORMAL_PREPASS)
@fragment
fn fragment(
    in: prepass_io::VertexOutput,
    @builtin(front_facing) is_front: bool,
) -> prepass_io::FragmentOutput {
@if(BINDLESS)
    let slot = stone_slot(in.instance_index);
@if(BINDLESS)
    let flags = pbr_bindings::material_array[material_indices[slot].material].flags;
@if(BINDLESS)
    let uv_transform = pbr_bindings::material_array[material_indices[slot].material].uv_transform;
@if(!BINDLESS)
    let flags = pbr_bindings::material.flags;
@if(!BINDLESS)
    let uv_transform = pbr_bindings::material.uv_transform;

@if(VISIBILITY_RANGE_DITHER)
    pbr_functions::visibility_range_dither(in.position, in.visibility_range_dither);

    pbr_prepass_functions::prepass_sample_color_and_alpha_discard(in);

    var out: prepass_io::FragmentOutput;

@if(UNCLIPPED_DEPTH_ORTHO_EMULATION)
    out.frag_depth = in.unclipped_depth;

    let double_sided = (flags & pbr_types::STANDARD_MATERIAL_FLAGS_DOUBLE_SIDED_BIT) != 0u;
    let is_logically_front = pbr_functions::winding_corrected_front_facing(
        mesh[in.instance_index].flags,
        is_front,
    );
    let world_normal = pbr_functions::prepare_world_normal(
        in.world_normal,
        double_sided,
        is_logically_front,
    );
    var normal = world_normal;
    // The mix comes first: derivatives before any branch.
    let authored = normalize(in.world_normal);
    let face = face_normal(authored, mesh[in.instance_index].flags, flags, is_front);
    let stone = stone_values(in.instance_index);
    let metres = city_metres(in.world_position, stone);
    let ddx = dpdx(metres);
    let ddy = dpdy(metres);
    let rock = border_rock(in.instance_index, stone, metres, ddx, ddy, authored);
    let amount = border_amount(stone, rock, authored, in.color.a);

    if (flags & pbr_types::STANDARD_MATERIAL_FLAGS_UNLIT_BIT) == 0u {
@if(VERTEX_UVS && VERTEX_TANGENTS && STANDARD_MATERIAL_NORMAL_MAP) {
@if(STANDARD_MATERIAL_NORMAL_MAP_UV_B)
        let uv = (uv_transform * vec3(in.uv_b, 1.0)).xy;
@else
        let uv = (uv_transform * vec3(in.uv, 1.0)).xy;

        var bias: SampleBias;
        bias.mip_bias = view.mip_bias;

@if(BINDLESS)
        let texture = bindless_textures_2d[material_indices[slot].normal_map_texture];
@else
        let texture = pbr_bindings::normal_map_texture;
@if(BINDLESS)
        let sampler_ = bindless_samplers_filtering[material_indices[slot].normal_map_sampler];
@else
        let sampler_ = pbr_bindings::normal_map_sampler;

        let Nt = textureSampleBias(texture, sampler_, uv, bias.mip_bias).rgb;
        let TBN = pbr_functions::calculate_tbn_mikktspace(normal, in.world_tangent);
        normal = pbr_functions::apply_normal_mapping(
            flags,
            TBN,
            double_sided,
            is_logically_front,
            Nt,
        );
}

        normal = normalize(mix(face, normalize(normal), relief_left(stone, amount)));

        out.normal = vec4(normal * 0.5 + vec3(0.5), 1.0);
    } else {
        out.normal = vec4(in.world_normal * 0.5 + vec3(0.5), 1.0);
    }

@if(MOTION_VECTOR_PREPASS)
    out.motion_vector = pbr_prepass_functions::calculate_motion_vector(in.world_position, in.previous_world_position);

    return out;
}
