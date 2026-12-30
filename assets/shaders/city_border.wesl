// The border between rock and paving on a marked mesh (home/art/stone/border.rs): a soft, opaque
// mix driven by the vertex colour's alpha, 1 on paving and 0 on rock, by the equations of the
// release's shader contract (evidence/shader-contract.md). On the grey rock the sand rock runs out
// instead, which city_stone.wesl draws; here it only keeps its own relief.
//
// A mesh of the city's seams part says instead how far each point lies from the line where a floor
// and a rock meet. Band, waves and worn edge are made from that here, by one sum for both sides
// (`floor_share`), so that they agree wherever they touch. No map has a say in it, nor has the
// surface's own tilt.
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

@if(BORDER_BLEND)
import gt_surface::plugin::{filter::shows, noise::fbm};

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
    // The stone across the border: its tint, how far one repeat of its map reaches, and whether it
    // is rock, laid on from three sides, or a floor, laid on from above. The first three sides have
    // tints and layings of their own and read only the repeat, for the other side's blocks.
    incoming_tint: vec3<f32>,
    incoming_repeat: f32,
    incoming_from_sides: u32,
}

// The sides of a border: `Side::in_shader` of home/art/stone/border.rs holds their numbers.
const PAVING_SIDE: u32 = 0u;
const ROCK_SIDE: u32 = 1u;
const GREY_SIDE: u32 = 2u;
// From here on each point says how far it lies from the line: a floor and the pale rock in the
// vertex alpha, the dark rock in its second texture coordinate, because the alpha of the sandy one
// is the sand's.
const MEETS_SIDE: u32 = 3u;
const DARK_SIDE: u32 = 4u;
const SANDY_DARK_SIDE: u32 = 5u;
const SANDSTONE_SIDE: u32 = 6u;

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
// the rock side, and across a measured line the stone that lies there. The sandy dark rock has the
// sand rock's here and its floor's in the emissive slot.
@if(BORDER_BLEND && !BINDLESS)
@group(constants::MATERIAL_BIND_GROUP) @binding(51) var incoming_texture: texture_2d<f32>;

@if(BORDER_BLEND && !BINDLESS)
@group(constants::MATERIAL_BIND_GROUP) @binding(52) var incoming_sampler: sampler;

// The mesh's place in the bind group arrays. Without them it is not looked at.
@if(BINDLESS)
fn stone_slot(instance: u32) -> u32 {
    return mesh[instance].material_and_lightmap_bind_group_slot & 0xffffu;
}

@if(!BINDLESS)
fn stone_slot(instance: u32) -> u32 {
    return 0u;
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

// The measured line, in the city's units, three to a real metre. The vertex alpha is 0.5 on it and
// spans this far.
const ALPHA_SPAN: f32 = 128.0;
// The whole width of the band in which the stones mix. Waves swing it at most this far to either
// side, and past its reach each side is wholly itself, whatever waves and wear do.
const BAND: f32 = 1.2;
const WAVE: f32 = 0.225;
const BAND_REACH: f32 = 0.75;
// The coarsest waves. The finer ones of the worn edge move it by a share of the band; their noise is
// read at another place than the waves'.
const WAVE_PERIOD: f32 = 2.4;
const WEAR: f32 = 0.45;
const WEAR_PERIOD: f32 = 0.45;
const WEAR_AT: vec2<f32> = vec2<f32>(31.7, 11.3);
const LINE_OCTAVES: i32 = 3;
// The noise value that takes a full swing.
const LINE_NOISE_SPAN: f32 = 0.35;
// How flat a ray from the eye may count, as the share of it that goes down. Seen from the side, a
// pixel on level ground would have no end.
const LEAST_UP: f32 = 0.05;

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
    let slot = stone_slot(instance);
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

@if(BORDER_BLEND)
fn measures_its_line(stone: StoneUniform) -> bool {
    return stone.side >= MEETS_SIDE;
}

// How far a point lies from the line, more than 0 on the floor and less on the rock. `mark` is the
// second number of the second texture coordinate.
@if(BORDER_BLEND)
fn line_distance(stone: StoneUniform, alpha: f32, mark: f32) -> f32 {
    if stone.side == MEETS_SIDE {
        return (alpha - 0.5) * ALPHA_SPAN;
    }
@if(VERTEX_UVS_B)
    return mark;
@else
    // Dark rock without that coordinate knows no line and keeps its hard edge.
    return -ALPHA_SPAN;
}

// How large a pixel is at a point, by the point's place and the camera alone. The screen derivatives
// hold the surface's tilt too, and would give a level floor and a leaning rock two sizes at one point
// of their line.
@if(BORDER_BLEND)
struct PixelSize {
    // Square to the ray from the eye.
    away: f32,
    // On level ground, where a low view draws it out.
    on_level: f32,
}

@if(BORDER_BLEND)
fn pixel_at(world_position: vec3<f32>) -> PixelSize {
    let ray = world_position - view.world_position;
    let reach = length(ray);
    let away = 2.0 * reach / (view.clip_from_view[1][1] * view.viewport.w);
    return PixelSize(away, away / max(abs(ray.y) / reach, LEAST_UP));
}

@if(BORDER_BLEND)
fn line_noise(place: vec2<f32>, period: f32, pixel: f32) -> f32 {
    return clamp(fbm(place, period, LINE_OCTAVES, pixel).x / LINE_NOISE_SPAN, -1.0, 1.0);
}

// How much of the floor shows `distance` from the line, at `place` east and south of the city's root:
// the same on both sides, whichever way each of them leans. The band fades to the plain line as it
// gets too narrow to see, so it stays soft at a low view. The noise fades by the pixel on level
// ground, so that it does not sparkle there.
@if(BORDER_BLEND)
fn floor_share(distance: f32, place: vec2<f32>, pixel: PixelSize) -> f32 {
    let plain = select(0.0, 1.0, distance > 0.0);
    let seen = shows(BAND, pixel.away);
    if abs(distance) >= BAND_REACH || seen <= 0.0 {
        return plain;
    }
    let wave = WAVE * line_noise(place, WAVE_PERIOD, pixel.on_level);
    let near = clamp(0.5 + (distance + wave) / BAND, 0.0, 1.0);
    let wear = line_noise(place + WEAR_AT, WEAR_PERIOD, pixel.on_level);
    let worn = smoothstep(0.25, 0.75, near + wear * WEAR * 4.0 * near * (1.0 - near));
    return mix(plain, worn, seen);
}

// A vertical wall has the same east and south coordinates from top to bottom. Floor noise would
// repeat up the whole wall and cut stripes into the bond. Follow its measured edge in both passes.
@if(BORDER_BLEND)
fn sandstone_amount(alpha: f32) -> f32 {
    let distance = (alpha - 0.5) * ALPHA_SPAN;
    return 1.0 - smoothstep(-0.25 * BAND, 0.25 * BAND, distance);
}

// How much of the stone across a measured line shows. Where that is rock the mesh is a floor, and
// gives up what the sum does not leave it. A rock takes floor only where it faces up.
@if(BORDER_BLEND)
fn measured_amount(
    stone: StoneUniform,
    world_position: vec4<f32>,
    authored: vec3<f32>,
    alpha: f32,
    mark: f32,
) -> f32 {
    let place = city_metres(world_position, stone).xz;
    let pixel = pixel_at(world_position.xyz);
    if stone.side == SANDSTONE_SIDE {
        return sandstone_amount(alpha);
    }
    let share = floor_share(line_distance(stone, alpha, mark), place, pixel);
    if stone.incoming_from_sides != 0u {
        return 1.0 - share;
    }
    return share * clamp((authored.y - 0.15) / 0.35, 0.0, 1.0);
}

// How bright the rock across the line is beside this point of a floor, against its mean. The floor
// carries it as a negative `mark`: a positive one is moss, and none at all is the mean.
@if(BORDER_BLEND)
fn rock_brightness(mark: f32) -> f32 {
    return select(1.0, -mark, mark < 0.0);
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

// How much of the other side shows where the vertex alpha is the mix: 1 on paving, 0 on rock. The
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
// one relief map, so the grey rock keeps all of it, and the sand on dark rock takes none: there
// `amount` is the floor's alone.
@if(BORDER_BLEND)
fn relief_left(stone: StoneUniform, amount: f32) -> f32 {
    return select(1.0 - amount, 1.0, stone.side == GREY_SIDE);
}

// The floor's map that a rock binds.
@if(BORDER_BLEND && BINDLESS)
fn floor_sample(
    slot: u32,
    stone: StoneUniform,
    uv: vec2<f32>,
    ddx: vec2<f32>,
    ddy: vec2<f32>,
) -> vec3<f32> {
    var texture_id = stone_indices[slot].incoming;
    var sampler_id = stone_indices[slot].incoming_sampler;
    if stone.side == SANDY_DARK_SIDE {
        texture_id = material_indices[slot].emissive_texture;
        sampler_id = material_indices[slot].emissive_sampler;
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
fn floor_sample(
    slot: u32,
    stone: StoneUniform,
    uv: vec2<f32>,
    ddx: vec2<f32>,
    ddy: vec2<f32>,
) -> vec3<f32> {
    if stone.side == SANDY_DARK_SIDE {
        return textureSampleGrad(
            pbr_bindings::emissive_texture,
            pbr_bindings::emissive_sampler,
            uv,
            ddx,
            ddy,
        ).rgb;
    }
    return textureSampleGrad(incoming_texture, incoming_sampler, uv, ddx, ddy).rgb;
}

// A floor laid on from above, `repeat` metres to one repeat of its map.
@if(BORDER_BLEND)
fn floor_from_above(
    instance: u32,
    stone: StoneUniform,
    metres: vec3<f32>,
    ddx: vec3<f32>,
    ddy: vec3<f32>,
    repeat: f32,
) -> vec3<f32> {
    let bias = exp2(view.mip_bias) / repeat;
    let uv = metres.xz / repeat;
    return floor_sample(stone_slot(instance), stone, uv, ddx.xz * bias, ddy.xz * bias);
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
    let paving = floor_from_above(instance, stone, metres, ddx, ddy, PAVING_REPEAT_M);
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
    var amount = 0.0;
    if measures_its_line(stone) {
        var mark = 0.0;
@if(VERTEX_UVS_B)
        mark = in.uv_b.y;
        amount = measured_amount(stone, in.world_position, authored, in.color.a, mark);
    } else {
        let rock = border_rock(in.instance_index, stone, metres, ddx, ddy, authored);
        amount = border_amount(stone, rock, authored, in.color.a);
    }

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
