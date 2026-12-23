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
//
// A marked mesh (`BORDER_BLEND`) has rock and paving mixed first (city_border.wesl), and then
// each side weathered by its own blocks.
//
// Close to the camera the joints between laid blocks are really deep (`JOINT_DEPTH`,
// joint_depth.wesl), and the finished stone has the grain of a scanned rock (`STONE_GRAIN`,
// near_stone.wesl).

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

@if(SURFACE_PROCEDURAL || BORDER_BLEND)
import aetherfall::city_border::{StoneUniform, stone_values};

@if(BORDER_BLEND)
import aetherfall::city_border::{
    PAVING_REPEAT_M, border_amount, border_rock, city_metres, face_normal, incoming_colour,
};

@if(JOINT_DEPTH)
import aetherfall::joint_depth::jointed;

@if(STONE_GRAIN)
import aetherfall::near_stone::{near_stone, place_of, slot_of};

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

// The mesh's place in the frame's instances. Without it the bind group arrays are not used.
fn instance_of(in: VertexOutput) -> u32 {
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    return in.instance_index;
@else
    return 0u;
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

// How much one side's stone differs from its map here, as tone and warmth: by its block, or
// softly where the map has no regular ones.
@if(SURFACE_PROCEDURAL)
fn variation(grid: vec2<f32>, columns: f32, p: vec3<f32>, w: f32, stone: StoneUniform) -> vec2<f32> {
    let footprint = fwidth(grid);
    if columns > 0.0 {
        // A block finer than the pixel fades to the average of all blocks, which is no change.
        let seen = shows(1.0, max(footprint.x, footprint.y));
        let block = block_values(grid, edge_soft(footprint)) * seen;
        return vec2<f32>(block.x * stone.block_tone, block.y * stone.block_warmth);
    }
    let mottle = world_noise(p, MOTTLE_M, MOTTLE_SLICE_M, w);
    return vec2<f32>(mottle * stone.mottle_tone, -mottle * stone.block_warmth * PATCH_WARMTH);
}

// The stone's own variation with the wide patches and the damp over it.
@if(SURFACE_PROCEDURAL)
fn toned(
    pbr_input: PbrInput,
    own: vec2<f32>,
    p: vec3<f32>,
    w: f32,
    stone: StoneUniform,
) -> PbrInput {
    var tone = own.x;
    var warmth = own.y;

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

// Old limestone: lighter and darker, warmer and cooler around the map's own colour, and darker
// where it is damp.
@if(SURFACE_PROCEDURAL)
fn weathered(pbr_input: PbrInput, in: VertexOutput) -> PbrInput {
    let stone = stone_values(instance_of(in));
    let p = in.world_position.xyz;
    // Derivatives come first, before any branch.
    let w = max(length(dpdx(p)), length(dpdy(p)));
    let grid = map_uv(pbr_input, in) * vec2<f32>(stone.columns, stone.rows);
    return toned(pbr_input, variation(grid, stone.columns, p, w, stone), p, w, stone);
}
@else
fn weathered(pbr_input: PbrInput, in: VertexOutput) -> PbrInput {
    return pbr_input;
}

// The same for a marked mesh: each side by its own laying, the other side's seen from above.
@if(SURFACE_PROCEDURAL && BORDER_BLEND)
fn weathered_border(
    pbr_input: PbrInput,
    in: VertexOutput,
    stone: StoneUniform,
    metres: vec3<f32>,
    amount: f32,
) -> PbrInput {
    let p = in.world_position.xyz;
    let w = max(length(dpdx(p)), length(dpdy(p)));
    let grid = map_uv(pbr_input, in) * vec2<f32>(stone.columns, stone.rows);
    let incoming_grid = metres.xz / PAVING_REPEAT_M
        * vec2<f32>(stone.incoming_columns, stone.incoming_rows);
    let own = variation(grid, stone.columns, p, w, stone);
    let incoming = variation(incoming_grid, stone.incoming_columns, p, w, stone);
    return toned(pbr_input, mix(own, incoming, amount), p, w, stone);
}

@if(!SURFACE_PROCEDURAL && BORDER_BLEND)
fn weathered_border(
    pbr_input: PbrInput,
    in: VertexOutput,
    stone: StoneUniform,
    metres: vec3<f32>,
    amount: f32,
) -> PbrInput {
    return pbr_input;
}

// The finished stone with its grain. `gloss` is what the stone had before the joints took some.
@if(STONE_GRAIN)
fn from_close_by(pbr_input: PbrInput, in: VertexOutput, gloss: f32) -> PbrInput {
    // Derivatives come first, before any branch.
    let place = place_of(in.position, in.world_position.xyz);
    let authored = normalize(in.world_normal);
    let face = select(-authored, authored, dot(pbr_input.N, authored) >= 0.0);
    let gloss_left = pbr_input.material.reflectance.x / max(gloss, 1.0e-4);
    return near_stone(pbr_input, slot_of(instance_of(in)), place, face, gloss_left);
}

@if(!STONE_GRAIN)
fn from_close_by(pbr_input: PbrInput, in: VertexOutput, gloss: f32) -> PbrInput {
    return pbr_input;
}

// The mesh's surface, weathered.
@if(!BORDER_BLEND)
fn surface(in: VertexOutput, is_front: bool) -> PbrInput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    let gloss = pbr_input.material.reflectance.x;
@if(JOINT_DEPTH)
    pbr_input = jointed(pbr_input, in, instance_of(in), 1.0, is_front);
    return from_close_by(weathered(pbr_input, in), in, gloss);
}

// The mesh's own surface with the other side of the border mixed over it, then weathered.
@if(BORDER_BLEND)
fn surface(in: VertexOutput, is_front: bool) -> PbrInput {
    // The vertex colour tints the mesh's own surface only; its alpha is the mix, not an opacity.
    var own = in;
    own.color = vec4<f32>(in.color.rgb, 1.0);
    var pbr_input = pbr_input_from_standard_material(own, is_front);
    let gloss = pbr_input.material.reflectance.x;

    let instance = instance_of(in);
    let stone = stone_values(instance);
    let authored = normalize(in.world_normal);
    let face = face_normal(authored, pbr_input.flags, pbr_input.material.flags, is_front);
    let metres = city_metres(in.world_position, stone);
    // Derivatives come first, before any branch.
    let ddx = dpdx(metres);
    let ddy = dpdy(metres);
    let rock = border_rock(instance, stone, metres, ddx, ddy, authored);
    let amount = border_amount(stone, rock, authored, in.color.a);
    let incoming = incoming_colour(instance, stone, rock, metres, ddx, ddy);
@if(JOINT_DEPTH)
    pbr_input = jointed(pbr_input, own, instance, 1.0 - amount, is_front);
    let colour = pbr_input.material.base_color.rgb;
    pbr_input.material.base_color = vec4<f32>(mix(colour, incoming, amount), 1.0);
    // A camera with a normal prepass brings normals that are faded already.
@if(!LOAD_PREPASS_NORMALS)
    pbr_input.N = normalize(mix(face, pbr_input.N, 1.0 - amount));

    return from_close_by(weathered_border(pbr_input, in, stone, metres, amount), in, gloss);
}

@fragment
fn fragment(
    vertex_output: VertexOutput,
    @builtin(front_facing) is_front: bool,
) -> FragmentOutput {
@if(VISIBILITY_RANGE_DITHER)
    visibility_range_dither(vertex_output.position, vertex_output.visibility_range_dither);

    var pbr_input = surface(vertex_output, is_front);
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
