// The city's weathered stone (`StoneMaterial`, home/art/stone.rs): Bevy's PBR path, with old
// limestone's unevenness in the base colour. Three things change a pixel's tone and warmth:
//
//  - its block, told apart by the colour map's own coordinates, so the edges lie in the drawn
//    joints. Stone without a regular grid gets soft variation of a block's size instead;
//  - wide patches from the world position, weaker far away;
//  - damp and dirt where the screen-space occlusion finds a hollow or a corner. Only a camera
//    with that occlusion has any.
//
// With the detail off (`SURFACE_PROCEDURAL` unset) a mesh that carries none of what follows is
// drawn by Bevy's own forward fragment.
//
// A marked mesh (`BORDER_BLEND`) has rock and paving mixed first (city_border.wesl), and then
// each side weathered by its own blocks. Dark rock with sand on it has the sand laid on before the
// floor.
//
// Rock whose map was laid on from three sides jumps where the side changes. A mesh with a second
// texture coordinate says how near its next jump is (`VERTEX_UVS_B`), and there the same map is laid
// on again without a jump. The same coordinate's second number says how near the foot of the rock is,
// where moss and earth have settled on it.
//
// Close to the camera the joints between laid blocks are really deep (`JOINT_DEPTH`,
// joint_depth.wesl), and the finished stone has the grain of rock (`STONE_GRAIN`,
// near_stone.wesl).
//
// While the stone is on, the city's lamps light it too (`LAMP_LIGHT`, lamp_light.wesl).
//
// Stone that stays as its maps draw it (`STONE_AS_DRAWN`), the great stair's steps and the doors,
// gets the lamps' light and nothing else of all this, also where its mesh has a second texture
// coordinate: there it is for its own maps.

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
import gt_surface::plugin::{filter::shows, noise::pcg2d};

@if(SURFACE_PROCEDURAL || VERTEX_UVS_B)
import gt_surface::plugin::noise::fbm;

@if(SURFACE_PROCEDURAL || BORDER_BLEND)
import aetherfall::city_border::{StoneUniform, stone_values};

@if(BORDER_BLEND)
import aetherfall::city_border::{
    GREY_SIDE, SANDY_DARK_SIDE, border_amount, border_rock, city_metres, face_normal,
    floor_from_above, incoming_colour, measured_amount, measures_its_line, relief_left,
    rock_brightness, rock_sample,
};

@if(STONE_GRAIN || VERTEX_UVS_B || BORDER_BLEND)
import aetherfall::city_border::stone_slot;

@if(JOINT_DEPTH)
import aetherfall::joint_depth::jointed;

@if(STONE_GRAIN)
import aetherfall::near_stone::near_stone;

@if(LAMP_LIGHT)
import aetherfall::lamp_light::lamp_light;

@if(STONE_GRAIN || VERTEX_UVS_B)
import aetherfall::near_stone::place_of;

@if(VERTEX_UVS_B || BORDER_BLEND)
import bevy_pbr::render::mesh_view_bindings::view as seen_from;

@if(VERTEX_UVS_B)
import bevy_pbr::render::pbr_bindings;

@if(VERTEX_UVS_B && BINDLESS)
import bevy_pbr::render::pbr_bindings::material_indices;

@if(VERTEX_UVS_B && BINDLESS)
import bevy_render::bindless::{bindless_samplers_filtering, bindless_textures_2d};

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

// One repeat of the rock's map as the city's rock wears it, in metres.
const SEAMLESS_REPEAT_M: f32 = 17.5;
// How far one side of the rock runs over the next, and how much of that the map's own light and dark
// decide, so that the line between them is as ragged as the rock.
const SIDE_BLEND: f32 = 0.16;
const SIDE_RAGGED: f32 = 0.5;
// The same for the line between the mesh's own picture and the one without jumps.
const PATCH_RAGGED: f32 = 0.9;
// The brightness about which the rock's maps are lighter and darker.
const ROCK_GREY: f32 = 0.5;
// Where grey rock meets sand rock, the sand runs over the grey, at most this far. The grey mesh's
// vertex alpha is 1 on the line and 0 this many metres off, far enough for its largest faces.
const SAND_REACH_M: f32 = 1.2;
const SAND_ALPHA_M: f32 = 16.0;
// The tint the release gives the sand rock along that line.
const SAND_TINT: vec3<f32> = vec3<f32>(0.343, 0.257, 0.176);

// Moss and earth at the foot of rock: linear colours, the width of their patches and of the stretches
// that wear one or the other.
const MOSS: vec3<f32> = vec3<f32>(0.075, 0.105, 0.024);
const EARTH: vec3<f32> = vec3<f32>(0.150, 0.098, 0.056);
const TUFT_M: f32 = 0.22;
const STRETCH_M: f32 = 7.0;
// How much of their edge the noise decides, and how much the rock's own cracks and pits, which fill
// first.
const TUFT_SHARE: f32 = 0.30;
const PIT_SHARE: f32 = 1.2;
const TUFT_EDGE: f32 = 0.07;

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

@if(SURFACE_PROCEDURAL || VERTEX_UVS_B)
fn slice_noise(p: vec2<f32>, slice: f32, period: f32, w: f32) -> f32 {
    return fbm(p + slice * SLICE_SHIFT, period, OCTAVES, w).x;
}

// Noise in the world's three dimensions, from -1 to 1 and 0 on average: the ground plane's noise,
// blended with height from one slice to the next. So a wall varies up its height as well as along
// it.
@if(SURFACE_PROCEDURAL || VERTEX_UVS_B)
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
    let incoming_grid = metres.xz / stone.incoming_repeat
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
    return near_stone(pbr_input, stone_slot(instance_of(in)), place, face, gloss_left);
}

@if(!STONE_GRAIN)
fn from_close_by(pbr_input: PbrInput, in: VertexOutput, gloss: f32) -> PbrInput {
    return pbr_input;
}

// A point of the rock's own maps: its colour, and how the relief leans along the map's two axes.
@if(VERTEX_UVS_B || BORDER_BLEND)
struct RockPoint {
    colour: vec3<f32>,
    lean: vec2<f32>,
}

@if(VERTEX_UVS_B && BINDLESS)
fn rock_point(slot: u32, uv: vec2<f32>, ddx: vec2<f32>, ddy: vec2<f32>) -> RockPoint {
    let maps = material_indices[slot];
    let colour = textureSampleGrad(
        bindless_textures_2d[maps.base_color_texture],
        bindless_samplers_filtering[maps.base_color_sampler],
        uv,
        ddx,
        ddy,
    ).rgb;
    let normal = textureSampleGrad(
        bindless_textures_2d[maps.normal_map_texture],
        bindless_samplers_filtering[maps.normal_map_sampler],
        uv,
        ddx,
        ddy,
    ).rg;
    return RockPoint(colour, normal * 2.0 - 1.0);
}

@if(VERTEX_UVS_B && !BINDLESS)
fn rock_point(slot: u32, uv: vec2<f32>, ddx: vec2<f32>, ddy: vec2<f32>) -> RockPoint {
    let colour = textureSampleGrad(
        pbr_bindings::base_color_texture, pbr_bindings::base_color_sampler, uv, ddx, ddy).rgb;
    let normal = textureSampleGrad(
        pbr_bindings::normal_map_texture, pbr_bindings::normal_map_sampler, uv, ddx, ddy).rg;
    return RockPoint(colour, normal * 2.0 - 1.0);
}

@if(VERTEX_UVS_B && BINDLESS)
fn material_tint(slot: u32) -> vec3<f32> {
    return pbr_bindings::material_array[material_indices[slot].material].base_color.rgb;
}

@if(VERTEX_UVS_B && !BINDLESS)
fn material_tint(slot: u32) -> vec3<f32> {
    return pbr_bindings::material.base_color.rgb;
}

// The rock laid on from three sides.
@if(VERTEX_UVS_B || BORDER_BLEND)
struct SeamlessRock {
    colour: vec3<f32>,
    // The relief's lean along the world's axes.
    lean: vec3<f32>,
}

// The three sides a point of rock is laid on from: the map's coordinates on each, their screen
// derivatives, and each side's share by the way the rock faces.
@if(VERTEX_UVS_B || BORDER_BLEND)
struct RockSides {
    uv: array<vec2<f32>, 3>,
    ddx: array<vec2<f32>, 3>,
    ddy: array<vec2<f32>, 3>,
    share: vec3<f32>,
}

@if(VERTEX_UVS_B || BORDER_BLEND)
fn rock_sides(
    p: vec3<f32>,
    px: vec3<f32>,
    py: vec3<f32>,
    normal: vec3<f32>,
    repeat: f32,
) -> RockSides {
    let scale = 1.0 / repeat;
    let bias = scale * exp2(seen_from.mip_bias);
    let upright = vec2<f32>(1.0, -1.0);
    return RockSides(
        array<vec2<f32>, 3>(p.zy * upright * scale, p.xz * scale, p.xy * upright * scale),
        array<vec2<f32>, 3>(px.zy * upright * bias, px.xz * bias, px.xy * upright * bias),
        array<vec2<f32>, 3>(py.zy * upright * bias, py.xz * bias, py.xy * upright * bias),
        abs(normal) / (abs(normal.x) + abs(normal.y) + abs(normal.z)),
    );
}

// The least share with which a side can win a pixel, however dark or light the maps are there.
@if(VERTEX_UVS_B || BORDER_BLEND)
fn least_share(share: vec3<f32>) -> f32 {
    return max(share.x, max(share.y, share.z)) - SIDE_BLEND * (1.0 + SIDE_RAGGED);
}

// The sides' points as one rock, each side running raggedly over the next.
@if(VERTEX_UVS_B || BORDER_BLEND)
fn laid_together(points: array<RockPoint, 3>, share: vec3<f32>) -> SeamlessRock {
    let light = vec3<f32>(
        dot(points[0].colour, LUMINANCE),
        dot(points[1].colour, LUMINANCE),
        dot(points[2].colour, LUMINANCE),
    );
    let ragged = clamp(light - ROCK_GREY, vec3<f32>(-0.5), vec3<f32>(0.5)) * SIDE_BLEND * SIDE_RAGGED;
    // A side too weak to win was not looked up.
    let rank = select(vec3<f32>(-1.0), share + ragged, share > vec3<f32>(least_share(share)));
    let cut = max(rank - max(rank.x, max(rank.y, rank.z)) + SIDE_BLEND, vec3<f32>(0.0));
    let weight = cut / (cut.x + cut.y + cut.z);
    // The map's green leans up its picture, against v.
    let lean = weight.x * vec3<f32>(0.0, points[0].lean.y, points[0].lean.x)
        + weight.y * vec3<f32>(points[1].lean.x, 0.0, -points[1].lean.y)
        + weight.z * vec3<f32>(points[2].lean.x, points[2].lean.y, 0.0);
    let colour = weight.x * points[0].colour + weight.y * points[1].colour + weight.z * points[2].colour;
    return SeamlessRock(colour, lean);
}

// The mesh's own rock without a jump.
@if(VERTEX_UVS_B)
fn seamless_rock(slot: u32, sides: RockSides) -> SeamlessRock {
    var points = array<RockPoint, 3>();
    let least = least_share(sides.share);
    if sides.share.x > least {
        points[0] = rock_point(slot, sides.uv[0], sides.ddx[0], sides.ddy[0]);
    }
    if sides.share.y > least {
        points[1] = rock_point(slot, sides.uv[1], sides.ddx[1], sides.ddy[1]);
    }
    if sides.share.z > least {
        points[2] = rock_point(slot, sides.uv[2], sides.ddx[2], sides.ddy[2]);
    }
    return laid_together(points, sides.share);
}

// The colour of the rock beside this mesh, laid as that rock lays itself at the line.
@if(BORDER_BLEND)
fn neighbour_rock(slot: u32, stone: StoneUniform, sides: RockSides) -> vec3<f32> {
    var points = array<RockPoint, 3>();
    let least = least_share(sides.share);
    if sides.share.x > least {
        points[0].colour = rock_sample(slot, stone, sides.uv[0], sides.ddx[0], sides.ddy[0]);
    }
    if sides.share.y > least {
        points[1].colour = rock_sample(slot, stone, sides.uv[1], sides.ddx[1], sides.ddy[1]);
    }
    if sides.share.z > least {
        points[2].colour = rock_sample(slot, stone, sides.uv[2], sides.ddx[2], sides.ddy[2]);
    }
    return laid_together(points, sides.share).colour;
}

// How much of a layer shows over another: all of it at nearness 1, none of it at 0, and between
// them as `rock_light` decides, how light the rock is there.
@if(VERTEX_UVS_B)
fn patch_share(nearness: f32, rock_light: f32) -> f32 {
    let light = clamp(2.0 * (rock_light - ROCK_GREY), -1.0, 1.0);
    let open = 4.0 * nearness * (1.0 - nearness);
    return smoothstep(0.25, 0.75, nearness + light * PATCH_RAGGED * 0.5 * open);
}

// The mesh's own rock, with the seamless one over the jumps of its map.
@if(VERTEX_UVS_B)
fn without_jumps(pbr_input: PbrInput, in: VertexOutput) -> PbrInput {
    // Derivatives come first, before any branch.
    let place = place_of(in.position, in.world_position.xyz);
    let nearness = saturate(in.uv_b.x);
    if nearness <= 0.0 {
        return pbr_input;
    }
    let slot = stone_slot(instance_of(in));
    let authored = normalize(in.world_normal);
    let sides = rock_sides(place.p, place.px, place.py, authored, SEAMLESS_REPEAT_M);
    let rock = seamless_rock(slot, sides);
    // Both layers decide: were it the upper one alone, its light parts would win and the rock turn
    // lighter wherever the two mix.
    let both = 0.5 * (map_light(pbr_input, in) + dot(rock.colour, LUMINANCE));
    let share = patch_share(nearness, both);
    var out = pbr_input;
    var tint = material_tint(slot);
@if(VERTEX_COLORS)
    tint *= in.color.rgb;
    let own = out.material.base_color;
    out.material.base_color = vec4<f32>(mix(own.rgb, rock.colour * tint, share), own.a);
    let face = select(-authored, authored, dot(out.N, authored) >= 0.0);
    let leaned = normalize(face + rock.lean - face * dot(rock.lean, face));
    out.N = normalize(mix(out.N, leaned, share));
    return out;
}

@if(!VERTEX_UVS_B)
fn without_jumps(pbr_input: PbrInput, in: VertexOutput) -> PbrInput {
    return pbr_input;
}

// How light the rock's own map is here, whatever tints it: its cracks and pits are dark.
@if(VERTEX_UVS_B)
fn map_light(pbr_input: PbrInput, in: VertexOutput) -> f32 {
    var tint = material_tint(stone_slot(instance_of(in)));
@if(VERTEX_COLORS)
    tint *= in.color.rgb;
    return dot(pbr_input.material.base_color.rgb, LUMINANCE) / max(dot(tint, LUMINANCE), 1.0e-4);
}

@if(!VERTEX_UVS_B)
fn map_light(pbr_input: PbrInput, in: VertexOutput) -> f32 {
    return 0.0;
}

// Moss and earth over the rock, whole at its foot and thinning out to single specks: they fill the
// cracks first. Steep rock wears moss, level rock earth, and wide stretches lean to one of them.
// `light` is the rock's `map_light`, and `room` the share of the surface that is rock. Only a mark
// above 0 asks for it: a floor has none or less, and so has dark rock at its line to one.
@if(VERTEX_UVS_B)
fn grown_over(pbr_input: PbrInput, in: VertexOutput, light: f32, room: f32) -> PbrInput {
    let p = in.world_position.xyz;
    // Derivatives come first, before any branch.
    let w = max(length(dpdx(p)), length(dpdy(p)));
    let nearness = saturate(in.uv_b.y);
    if nearness <= 0.0 {
        return pbr_input;
    }
    let tuft = world_noise(p, TUFT_M, TUFT_M, w);
    let ready = clamp(0.5 + TUFT_SHARE * tuft + PIT_SHARE * (ROCK_GREY - light), 0.1, 0.9);
    let share = room * smoothstep(1.0 - ready - TUFT_EDGE, 1.0 - ready + TUFT_EDGE, nearness);

    let up = normalize(in.world_normal).y;
    let stretch = world_noise(p, STRETCH_M, STRETCH_M, w);
    let mossy = smoothstep(-0.3, 0.3, 0.8 - up + 0.5 * stretch);
    let grown = mix(EARTH, MOSS, mossy) * (1.0 + 0.35 * tuft);

    var out = pbr_input;
    let own = out.material.base_color;
    out.material.base_color = vec4<f32>(mix(own.rgb, grown, share), own.a);
    out.material.perceptual_roughness = mix(out.material.perceptual_roughness, 1.0, share);
    return out;
}

@if(!VERTEX_UVS_B)
fn grown_over(pbr_input: PbrInput, in: VertexOutput, light: f32, room: f32) -> PbrInput {
    return pbr_input;
}

// The other side of a border over the mesh's own: its colour, and how much of it shows.
@if(BORDER_BLEND)
struct BorderLayer {
    colour: vec3<f32>,
    amount: f32,
}

// The sand rock over the grey, thinning out raggedly from the line where they meet.
@if(BORDER_BLEND && VERTEX_UVS_B)
fn sand_over_grey(in: VertexOutput, stone: StoneUniform, sides: RockSides) -> BorderLayer {
    let nearness = 1.0 - (1.0 - in.color.a) * SAND_ALPHA_M / SAND_REACH_M;
    if nearness <= 0.0 {
        return BorderLayer(vec3<f32>(0.0), 0.0);
    }
    let sand = neighbour_rock(stone_slot(instance_of(in)), stone, sides);
    return BorderLayer(sand * SAND_TINT, patch_share(nearness, dot(sand, LUMINANCE)));
}

// The mesh's second texture coordinate: none is nothing in both its numbers.
@if(BORDER_BLEND && VERTEX_UVS_B)
fn second_coordinate(in: VertexOutput) -> vec2<f32> {
    return in.uv_b;
}

@if(BORDER_BLEND && !VERTEX_UVS_B)
fn second_coordinate(in: VertexOutput) -> vec2<f32> {
    return vec2<f32>(0.0);
}

// The stone across a measured line. Rock runs on there in the pattern it has beyond the line. `ddx`
// and `ddy` are the screen derivatives of `metres`, and so of the world's. Where nothing of the
// stone shows its map is not read.
@if(BORDER_BLEND)
fn over_the_line(
    in: VertexOutput,
    stone: StoneUniform,
    metres: vec3<f32>,
    ddx: vec3<f32>,
    ddy: vec3<f32>,
    authored: vec3<f32>,
) -> BorderLayer {
    let mark = second_coordinate(in).y;
    let amount = measured_amount(stone, in.world_position, authored, in.color.a, mark);
    if amount <= 0.0 {
        return BorderLayer(vec3<f32>(0.0), 0.0);
    }
    let instance = instance_of(in);
    if stone.incoming_from_sides == 0u {
        let laid = floor_from_above(instance, stone, metres, ddx, ddy, stone.incoming_repeat);
        return BorderLayer(laid * stone.incoming_tint, amount);
    }
    let sides = rock_sides(in.world_position.xyz, ddx, ddy, authored, stone.incoming_repeat);
    let rock = neighbour_rock(stone_slot(instance), stone, sides);
    return BorderLayer(rock * stone.incoming_tint * rock_brightness(mark), amount);
}

@if(BORDER_BLEND)
fn laid_over(pbr_input: PbrInput, layer: BorderLayer) -> PbrInput {
    var out = pbr_input;
    let colour = out.material.base_color.rgb;
    out.material.base_color = vec4<f32>(mix(colour, layer.colour, layer.amount), 1.0);
    return out;
}

// The mesh's surface as its maps draw it.
@if(STONE_AS_DRAWN && !BORDER_BLEND)
fn surface(in: VertexOutput, is_front: bool) -> PbrInput {
    return pbr_input_from_standard_material(in, is_front);
}

// The mesh's surface, weathered.
@if(!STONE_AS_DRAWN && !BORDER_BLEND)
fn surface(in: VertexOutput, is_front: bool) -> PbrInput {
    var pbr_input = without_jumps(pbr_input_from_standard_material(in, is_front), in);
    let gloss = pbr_input.material.reflectance.x;
    let light = map_light(pbr_input, in);
@if(JOINT_DEPTH)
    pbr_input = jointed(pbr_input, in, instance_of(in), 1.0, is_front);
    return from_close_by(grown_over(weathered(pbr_input, in), in, light, 1.0), in, gloss);
}

// The mesh's own surface with the other side of the border mixed over it, then weathered.
@if(BORDER_BLEND)
fn surface(in: VertexOutput, is_front: bool) -> PbrInput {
    // The vertex colour tints the mesh's own surface only; its alpha is the mix, not an opacity.
    var own = in;
    own.color = vec4<f32>(in.color.rgb, 1.0);
    let plain = pbr_input_from_standard_material(own, is_front);
    var pbr_input = without_jumps(plain, own);
    let gloss = pbr_input.material.reflectance.x;
    let light = map_light(pbr_input, own);

    let instance = instance_of(in);
    let stone = stone_values(instance);
    let authored = normalize(in.world_normal);
    let face = face_normal(authored, pbr_input.flags, pbr_input.material.flags, is_front);
    let metres = city_metres(in.world_position, stone);
    // Derivatives come first, before any branch.
    let ddx = dpdx(metres);
    let ddy = dpdy(metres);
@if(VERTEX_UVS_B)
    let place = place_of(in.position, in.world_position.xyz);
    var sand = BorderLayer(vec3<f32>(0.0), 0.0);
@if(VERTEX_UVS_B) {
    if stone.side == GREY_SIDE || stone.side == SANDY_DARK_SIDE {
        let sides = rock_sides(place.p, place.px, place.py, authored, SEAMLESS_REPEAT_M);
        sand = sand_over_grey(in, stone, sides);
    }
}
    var over = BorderLayer(vec3<f32>(0.0), 0.0);
    if stone.side == GREY_SIDE {
        over = sand;
    } else if measures_its_line(stone) {
        over = over_the_line(in, stone, metres, ddx, ddy, authored);
    } else {
        let rock = border_rock(instance, stone, metres, ddx, ddy, authored);
        let amount = border_amount(stone, rock, authored, in.color.a);
        over = BorderLayer(incoming_colour(instance, stone, rock, metres, ddx, ddy), amount);
    }
    let rock_left = relief_left(stone, over.amount);
    // A camera with a normal prepass brings normals that are faded already. The rock laid on again
    // has its relief from here, so it fades back to them.
@if(LOAD_PREPASS_NORMALS && VERTEX_UVS_B)
    pbr_input.N = normalize(mix(plain.N, pbr_input.N, rock_left));
@if(JOINT_DEPTH)
    pbr_input = jointed(pbr_input, own, instance, 1.0 - over.amount, is_front);
    if stone.side == SANDY_DARK_SIDE {
        pbr_input = laid_over(pbr_input, sand);
    }
    pbr_input = laid_over(pbr_input, over);
@if(!LOAD_PREPASS_NORMALS)
    pbr_input.N = normalize(mix(face, pbr_input.N, rock_left));

    pbr_input = weathered_border(pbr_input, in, stone, metres, over.amount);
    return from_close_by(grown_over(pbr_input, in, light, rock_left), in, gloss);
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
@if(LAMP_LIGHT)
        out.color += vec4<f32>(lamp_light(pbr_input, instance_of(vertex_output)), 0.0);
    } else {
        out.color = pbr_input.material.base_color;
    }
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
