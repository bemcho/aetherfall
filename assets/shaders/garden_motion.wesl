// The Home gardens' wind (home/art/gardens/wind.rs): the planting study's garden-motion.wgsl,
// run as the vertex stage of every garden pass. The forward pass and the prepass (depth, normals
// and the shadow maps) share this file, so the swayed plant, its depth and its shadow agree.
// Bevy's prepass pipeline defines PREPASS_PIPELINE and brings its own vertex structs.
//
// World metres, Y up. The root is the plant's origin, the translation of its world matrix. Its
// height is the species mesh height (`WindUniform`) times the length of the matrix's Y column. The
// wind weights are TEXCOORD_1: x the share of the bend, y the leaf flutter. This file has three
// fragment stages of its own: the depth-only prepass, the sun's shadow maps of a plant whose shadow
// is on its way in or out or whose meshes change in time, and the main pass with a plant's own shade.
// All others are Bevy's.
//
// An upright plant grows up from its root. A hanging one (ivy from the rock, a beam's bunches)
// holds on at its root and hangs below it, with what it hangs before at its local -Z.

import bevy_pbr::render::{
    mesh_functions,
    view_transformations::position_world_to_clip,
};
@if(PREPASS_PIPELINE) import bevy_pbr::prepass::io::{Vertex, VertexOutput, decompress_vertex};
@else import bevy_pbr::render::forward_io::{Vertex, VertexOutput, decompress_vertex};
@if(PREPASS_PIPELINE && (BLENDED_SHADOW || (VISIBILITY_RANGE_DITHER && !PREPASS_FRAGMENT)))
import bevy_pbr::render::pbr_functions;
@if(PREPASS_PIPELINE && (THINNED_SHADOW || BLENDED_SHADOW || (VISIBILITY_RANGE_DITHER && !PREPASS_FRAGMENT)))
import bevy_pbr::render::pbr_prepass_functions;
@if(THINNED_SHADOW)
import bevy_pbr::render::pbr_functions::DITHER_THRESHOLD_MAP;
@if(!PREPASS_PIPELINE)
import bevy_pbr::render::{
    forward_io::FragmentOutput,
    mesh_view_bindings as view_bindings,
    mesh_view_types::DIRECTIONAL_LIGHT_FLAGS_SHADOWS_ENABLED_BIT,
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
    pbr_types::STANDARD_MATERIAL_FLAGS_UNLIT_BIT,
    // Not Bevy's own: `sun_penumbra.rs` puts them there.
    shadows::set_leaf_shadow_softness,
    shadows::set_plant_normals,
    shadows::set_plant_own_shade,
};
// There only in a launch with a record of the sun's shadows (`home/art/sun_record.rs`), which then
// defines SUN_RECORDED.
@if(!PREPASS_PIPELINE && SUN_RECORDED && STANDARD_MATERIAL_DIFFUSE_TRANSMISSION)
import bevy_pbr::render::shadows::set_leaf_in_the_mean_pose;
// Not Bevy's own either, and there only with PEOPLE_SUN.
@if(!PREPASS_PIPELINE && PEOPLE_SUN)
import bevy_pbr::render::shadows::is_the_sun;
@if(!PREPASS_PIPELINE) import bevy_pbr::decal::clustered::apply_decals;
@if(!PREPASS_PIPELINE && VISIBILITY_RANGE_DITHER)
import bevy_pbr::render::pbr_functions::visibility_range_dither;
@if(BINDLESS || BLENDED_SHADOW) import bevy_pbr::render::mesh_bindings::mesh;
@if(BINDLESS) import bevy_render::bindless::bindless_textures_2d;

// `WindUniform` of wind.rs.
struct WindUniform {
    // 0 holds the plants still; the study's slider runs 0 to 2 with 1 its default.
    breeze: f32,
    // 0 while contact with walkers is held.
    contact_gain: f32,
    // The species mesh's height in its own units, which the world matrix scales to metres; below
    // zero for a hanging species (wind.rs).
    model_height: f32,
    // 0 for a narrow edge of the sun's shadows on leaves, 1 for a wide one.
    leaf_shadow_softness: f32,
    // The two nearby bodies and their headings; held far outside the gardens.
    resident: vec3<f32>,
    dog: vec3<f32>,
    human_heading: vec2<f32>,
    dog_heading: vec2<f32>,
    // `Crown` of wind.rs: an ellipsoid in the model's own units. `shade_from` is 0 for a species
    // without own shade.
    crown_middle: vec3<f32>,
    sun_to: f32,
    crown_radii: vec3<f32>,
    shade_from: f32,
}

// Where a material's own things lie in the arrays that the plants' materials share: one entry for
// each binding of the extension, used or not. The sampler is not used: wind.rs `GardenWind` says
// why it is bound.
@if(BINDLESS)
struct WindIndices {
    wind: u32,
    times: u32,
    times_sampler: u32,
}

@if(BINDLESS)
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<storage> wind_indices: array<WindIndices>;

@if(BINDLESS)
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var<storage> wind_array: array<WindUniform>;

@if(!BINDLESS)
@group(constants::MATERIAL_BIND_GROUP) @binding(50) var<uniform> wind_uniform: WindUniform;

@if(!BINDLESS)
@group(constants::MATERIAL_BIND_GROUP) @binding(51) var wind_times: texture_2d<f32>;

// `WindTimes` of wind.rs: the weather clock's seconds (weather.rs `WeatherClock`) of this frame and
// of the frame drawn before it, a texel each. One picture for every species, written without
// touching the materials (wind.rs `WindClock`).
const WIND_NOW: i32 = 0;
const WIND_BEFORE: i32 = 1;

// The place of the instance's material in the shared arrays. Without them it is not looked at.
@if(BINDLESS)
fn wind_slot(instance: u32) -> u32 {
    return mesh[instance].material_and_lightmap_bind_group_slot & 0xffffu;
}

@if(!BINDLESS)
fn wind_slot(instance: u32) -> u32 {
    return 0u;
}

@if(BINDLESS)
fn wind_values(slot: u32) -> WindUniform {
    return wind_array[wind_indices[slot].wind];
}

@if(!BINDLESS)
fn wind_values(slot: u32) -> WindUniform {
    return wind_uniform;
}

// The seconds in one texel of the clock's picture: its four bytes are the number's own, lowest in
// red, so it arrives to the last bit. The picture is read where it lies in the array: one handed to
// a function crashed NVIDIA's shader compiler.
@if(BINDLESS)
fn wind_seconds(slot: u32, texel: i32) -> f32 {
    let bytes = textureLoad(
        bindless_textures_2d[wind_indices[slot].times], vec2<i32>(texel, 0), 0);
    return bitcast<f32>(pack4x8unorm(bytes));
}

@if(!BINDLESS)
fn wind_seconds(slot: u32, texel: i32) -> f32 {
    let bytes = textureLoad(wind_times, vec2<i32>(texel, 0), 0);
    return bitcast<f32>(pack4x8unorm(bytes));
}

// The plants' bend when no weights come with the mesh: the whole bend and no flutter.
const NO_WEIGHTS: vec2<f32> = vec2<f32>(1.0, 0.0);

// The push of one body on a plant point, in metres across the ground.
fn brush_plant(p: vec3<f32>, body: vec3<f32>, radius: f32, height: f32) -> vec2<f32> {
    let dir = p.xz - body.xz;
    let distance = length(dir);
    let falloff = (1.0 - smoothstep(0.20 * radius, radius, distance))
                * (1.0 - smoothstep(0.55 * height, height, abs(p.y - body.y)));
    return falloff * radius * (dir + vec2<f32>(0.17 * radius, 0.0)) / max(0.32 * radius, distance);
}

// The push of the wind on a plant point before the plant's own strength: the gusts that cross the
// gardens, and the leaf's flutter.
fn gust(p: vec3<f32>, root: vec3<f32>, weights: vec2<f32>, seconds: f32) -> vec2<f32> {
    let u = seconds - dot(root.xz, vec2<f32>(0.21, 0.11));
    let pulse = max(0.0, sin(0.64 * u));
    let sway = 0.64 + 0.29 * sin(2.07 * u) + 0.14 * sin(3.42 * u + root.z);
    let air = vec2<f32>(0.91, 0.34 + 0.3 * sin(0.46 * seconds)) * (sway + 0.9 * pulse * pulse);
    let fine = sin(5.0 * seconds + dot(p, vec3<f32>(3.2, 1.3, 1.8))) * 0.15 * weights.y;
    return air + vec2<f32>(fine, -fine);
}

// The push of the two bodies on a plant point `h` metres from its root; none on a tree.
fn contact_push(wind: WindUniform, p: vec3<f32>, h: f32, tree: f32,
                weights: vec2<f32>) -> vec2<f32> {
    var contact = vec2<f32>(0.0);
    if wind.contact_gain > 0.0 && tree < 1.0 {
        let heading = vec3<f32>(wind.human_heading.x, 0.0, wind.human_heading.y);
        let canine = vec3<f32>(wind.dog_heading.x, 0.0, wind.dog_heading.y);
        contact = brush_plant(p, wind.resident, 0.82, 1.5) + brush_plant(p, wind.dog, 0.55, 0.72)
                + 0.46 * brush_plant(p, wind.resident - heading * 0.29, 0.78, 1.4)
                + 0.38 * brush_plant(p, wind.dog - canine * 0.34, 0.50, 0.7);
        let along = clamp(dot(wind.resident - p, heading) * 1.8, 0.0, 4.0);
        let lateral = vec2<f32>(-wind.human_heading.y, wind.human_heading.x);
        let wake = sin(along * 2.9) * exp(-1.35 * along)
                 * (1.0 - smoothstep(0.0, 1.0, abs(dot(p.xz - wind.resident.xz, lateral))))
                 * (1.0 - smoothstep(1.0, 1.6, p.y - wind.resident.y))
                 * (1.0 - smoothstep(3.0, 4.0, along));
        contact -= (0.14 * wind.human_heading + 0.08 * lateral) * wake;
    }
    let soft = clamp(wind.contact_gain, 0.0, 1.0) * (1.0 - tree) * smoothstep(0.0, 0.44, weights.x);
    return soft * contact * min(0.75, h * 1.6);
}

// The most that `gust` gives: both of its parts at their strongest together.
const GUST_AT_MOST: f32 = 2.41;

// A point `h` metres from its root, in a plant of this `strength`, is pushed no farther than the
// strongest gust at a breeze of 1 takes it. The wind alone never reaches this; a stronger breeze
// or a body is held here, inside the box that planting.rs gives the plant for culling.
fn capped(push: vec2<f32>, strength: f32, h: f32) -> vec2<f32> {
    return push * min(1.0, GUST_AT_MOST * strength * h / max(0.000001, length(push)));
}

// The study's deformation of an upright plant: a world point moved by the wind and the bodies.
fn garden_position(wind: WindUniform, p: vec3<f32>, root: vec3<f32>, plant_height: f32,
                   weights: vec2<f32>, seconds: f32) -> vec3<f32> {
    let h = max(0.0, p.y - root.y);
    let tree = smoothstep(1.8, 3.8, plant_height);
    let strength = mix(0.134, 0.022, tree);
    let drift = gust(p, root, weights, seconds) * clamp(wind.breeze, 0.0, 2.0)
                * strength * h * weights.x;
    let d = capped(drift + contact_push(wind, p, h, tree, weights), strength, h);
    return p + vec3<f32>(d.x, sqrt(max(0.0, h * h - dot(d, d))) - h, d.y);
}

// A hanging plant's free end moves this far, in metres, for a unit of gust, a unit of breeze and a
// plant one metre long; a longer one moves further, by the square root of its length.
const HANGING_SWAY: f32 = 0.063;
// A hanging plant shorter than this, in metres, moves as one of this length does, share for share.
const HANGING_SHORTEST_M: f32 = 0.25;
// The seconds by which the gusts are later for each metre across a hanging plant's free end, so
// that its shoots do not swing as one board.
const HANGING_LAG_S_PER_M: f32 = 0.35;

// `push` with no part toward what a plant hangs before. Its part along `outward`, a unit vector,
// is taken away where it points in; where it points out it becomes its square over the push's
// length. So a push straight out stays, one straight in ends as nothing and one along what the
// plant hangs before is left as it is, without a stop or a jump between.
fn off_the_rock(push: vec2<f32>, outward: vec2<f32>) -> vec2<f32> {
    let outward_part = dot(push, outward);
    let away = max(0.0, outward_part);
    let folded = away * away / max(0.000001, length(push));
    return push + (folded - outward_part) * outward;
}

// A world point of a hanging plant moved by the wind and the bodies. `across` and `outward` are the
// plant's local X and Z over the ground. The bend is measured by the point's distance from the
// hold, and the correction that keeps its length lifts what hangs below.
fn hanging_position(wind: WindUniform, p: vec3<f32>, root: vec3<f32>, plant_height: f32,
                    weights: vec2<f32>, seconds: f32, across: vec2<f32>,
                    outward: vec2<f32>) -> vec3<f32> {
    let h = abs(p.y - root.y);
    let tree = smoothstep(1.8, 3.8, plant_height);
    let lag = dot(p.xz - root.xz, across) * HANGING_LAG_S_PER_M * weights.x;
    let strength = HANGING_SWAY / sqrt(max(HANGING_SHORTEST_M, plant_height));
    let drift = gust(p, root, weights, seconds - lag) * clamp(wind.breeze, 0.0, 2.0)
                * strength * h * weights.x;
    let push = off_the_rock(drift + contact_push(wind, p, h, tree, weights), outward);
    let d = capped(push, strength, h);
    let kept = h - sqrt(max(0.0, h * h - dot(d, d)));
    return p + vec3<f32>(d.x, sign(root.y - p.y) * kept, d.y);
}

// A world point of the plant whose world matrix is `world_from_local`, moved by the wind of the
// time `seconds`.
fn swayed(wind: WindUniform, world: vec3<f32>, world_from_local: mat4x4<f32>,
          weights: vec2<f32>, seconds: f32) -> vec3<f32> {
    let root = world_from_local[3].xyz;
    let plant_height = abs(wind.model_height) * length(world_from_local[1].xyz);
    if wind.model_height < 0.0 {
        return hanging_position(wind, world, root, plant_height, weights, seconds,
                                normalize(world_from_local[0].xz),
                                normalize(world_from_local[2].xz));
    }
    return garden_position(wind, world, root, plant_height, weights, seconds);
}

// The constant part of `gust`: its sway along its way over the ground.
@if(!PREPASS_PIPELINE && SUN_RECORDED)
const MEAN_GUST: vec2<f32> = 0.64 * vec2<f32>(0.91, 0.34);

// The plant's world point where the wind holds it on the mean: every sine of `gust` at 0, and no
// body near. So `sway` of tools/sun_record/record.c stands the plants whose shadows it records.
@if(!PREPASS_PIPELINE && SUN_RECORDED)
fn in_the_mean_pose(wind: WindUniform, world: vec3<f32>, world_from_local: mat4x4<f32>,
                    bend: f32) -> vec3<f32> {
    let up = world.y - world_from_local[3].y;
    let plant_height = abs(wind.model_height) * length(world_from_local[1].xyz);
    let gust_by_bend = MEAN_GUST * clamp(wind.breeze, 0.0, 2.0) * bend;
    if wind.model_height < 0.0 {
        let h = abs(up);
        let strength = HANGING_SWAY / sqrt(max(HANGING_SHORTEST_M, plant_height));
        let outward = normalize(world_from_local[2].xz);
        let d = capped(off_the_rock(gust_by_bend * strength * h, outward), strength, h);
        let kept = h - sqrt(max(0.0, h * h - dot(d, d)));
        return world + vec3<f32>(d.x, -sign(up) * kept, d.y);
    }
    let h = max(0.0, up);
    let strength = mix(0.134, 0.022, smoothstep(1.8, 3.8, plant_height));
    let d = capped(gust_by_bend * strength * h, strength, h);
    return world + vec3<f32>(d.x, sqrt(max(0.0, h * h - dot(d, d))) - h, d.y);
}

fn placed_vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
@if(VERTEX_UVS_B)
    let weights = vertex.uv_b;
@else
    let weights = NO_WEIGHTS;

    let slot = wind_slot(vertex_in.instance_index);
    let wind = wind_values(slot);
    let rest = mesh_functions::mesh_position_local_to_world(
        world_from_local, vec4<f32>(vertex.position, 1.0));
    out.world_position = vec4<f32>(
        swayed(wind, rest.xyz, world_from_local, weights, wind_seconds(slot, WIND_NOW)), 1.0);
    out.position = position_world_to_clip(out.world_position.xyz);

@if(PREPASS_PIPELINE && UNCLIPPED_DEPTH_ORTHO_EMULATION) {
    out.unclipped_depth = out.position.z;
    out.position.z = min(out.position.z, 1.0);
}

@if(VERTEX_UVS_A)
    out.uv = vertex.uv;
@if(VERTEX_UVS_B)
    out.uv_b = vertex.uv_b;

@if(!PREPASS_PIPELINE && VERTEX_NORMALS)
    out.world_normal = mesh_functions::mesh_normal_local_to_world(
        vertex.normal, vertex_in.instance_index);
@if(PREPASS_PIPELINE && NORMAL_PREPASS_OR_DEFERRED_PREPASS && VERTEX_NORMALS)
    out.world_normal = mesh_functions::mesh_normal_local_to_world(
        vertex.normal, vertex_in.instance_index);

@if(!PREPASS_PIPELINE && VERTEX_TANGENTS)
    out.world_tangent = mesh_functions::mesh_tangent_local_to_world(
        world_from_local, vertex.tangent, vertex_in.instance_index);
@if(PREPASS_PIPELINE && NORMAL_PREPASS_OR_DEFERRED_PREPASS && VERTEX_TANGENTS)
    out.world_tangent = mesh_functions::mesh_tangent_local_to_world(
        world_from_local, vertex.tangent, vertex_in.instance_index);

@if(VERTEX_COLORS)
    out.color = vertex.color;

    // The previous frame's place for motion vectors: the previous matrix under the wind of the
    // frame drawn before, so the vector holds the sway's own motion. wind.rs gives both times
    // alike where there is no such frame, and while the clock stands.
@if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS) {
    let previous_from_local = mesh_functions::get_previous_world_from_local(
        vertex_in.instance_index);
    let previous_rest = mesh_functions::mesh_position_local_to_world(
        previous_from_local, vec4<f32>(vertex.position, 1.0));
    out.previous_world_position = vec4<f32>(
        swayed(wind, previous_rest.xyz, previous_from_local, weights,
               wind_seconds(slot, WIND_BEFORE)), 1.0);
}

@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;

@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(
        vertex_in.instance_index, world_from_local[3]);
@if(BLENDED_SHADOW) {
    // A mesh without a range, such as a plant's stand-in, is drawn whole. Bevy never asks for its
    // level, and would get one at which nothing is drawn.
    if (mesh[vertex_in.instance_index].flags & 0xffffu) == 0xffffu {
        out.visibility_range_dither = 0;
    }
}
@if(VISIBILITY_RANGE_DITHER) {
    // A plant that changes its form in time says how far it is, wherever the camera stands.
    let change = mesh_functions::get_tag(vertex_in.instance_index) >> CHANGE_SHIFT;
    if change != 0u {
        out.visibility_range_dither = i32(change) - NO_LEVEL;
    }
}

    return out;
}

// The depth-only prepass's fragment, which wind.rs gives a crossfading plant: the main pass's
// dithered discards, and a masked surface's alpha cut as Bevy's own fallback makes it.
@if(PREPASS_PIPELINE && VISIBILITY_RANGE_DITHER && !PREPASS_FRAGMENT && !BLENDED_SHADOW)
@fragment
fn fragment(in: VertexOutput) {
    pbr_functions::visibility_range_dither(in.position, in.visibility_range_dither);
    pbr_prepass_functions::prepass_sample_color_and_alpha_discard(in);
}

@if(PREPASS_PIPELINE)
@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    return placed_vertex(vertex_in);
}

// A plant that throws no shadow keeps the shade of its own crown: the way that the sun's ray runs
// through the crown to a leaf says how much of the sun is left there. The leaf's place is its
// resting one, so the wind does not move the shade.
//
// While its shadow comes in or goes out, its tag counts one shade after the other: from
// `OWN_SHADE` of casting.rs down to `PAINT_STEPS` the sun's shadow maps fill under the whole own
// shade, and from there down to 0 the own shade goes under the whole shadow. With both half way at
// once the dark side would light up, for `sun_penumbra.wesl` multiplies the one by the other. A
// plant without a tag has the shadow alone.
//
// That is the lower byte of the tag. Above it stands how far the plant is in changing its form
// (`changing.rs`): Bevy's level from -16 to 16 with `NO_LEVEL` added, or 0 for no change.
const SHADOW_BITS: u32 = 0xffu;
const CHANGE_SHIFT: u32 = 8u;
const NO_LEVEL: i32 = 17;
const PAINT_STEPS: u32 = 16u;
// As many as the texels of Bevy's 4 by 4 dither.
const MAP_STEPS: u32 = 16u;

// The share of its own shade that a plant with `tag` is painted with. `tests::painted_share` of
// wind.rs is its twin.
@if(!PREPASS_PIPELINE)
fn painted_share(tag: u32) -> f32 {
    return f32(min(tag, PAINT_STEPS)) / f32(PAINT_STEPS);
}

// How many of each 4 by 4 texels of a thinned shadow map a plant with `tag` leaves empty.
// `tests::empty_texels` of wind.rs is its twin.
@if(PREPASS_PIPELINE && THINNED_SHADOW)
fn empty_texels(tag: u32) -> u32 {
    return max(tag, PAINT_STEPS) - PAINT_STEPS;
}

// Whether a thinned plant leaves this texel of a shadow map empty, in the dots of Bevy's own
// dither. `tests::is_thinned_away` of wind.rs is its twin.
@if(PREPASS_PIPELINE && THINNED_SHADOW)
fn is_thinned_away(texel: vec4<f32>, tag: u32) -> bool {
    let coords = vec2<u32>(floor(texel.xy)) % 4u;
    let threshold = (DITHER_THRESHOLD_MAP[coords.y] >> (coords.x * 8u)) & 0xffu;
    return empty_texels(tag) + threshold >= MAP_STEPS;
}

// Discards what a plant leaves empty in a shadow map: while its mesh changes, the other mesh's
// texels, in the same dots as in the picture; while its shadow is on its way, those of its tag.
@if(PREPASS_PIPELINE && (THINNED_SHADOW || BLENDED_SHADOW))
fn leave_texels_empty(in: VertexOutput) {
    @if(BLENDED_SHADOW)
    pbr_functions::visibility_range_dither(in.position, in.visibility_range_dither);
    @if(THINNED_SHADOW) {
        let tag = mesh_functions::get_tag(in.instance_index) & SHADOW_BITS;
        if is_thinned_away(in.position, tag) {
            discard;
        }
    }
    pbr_prepass_functions::prepass_sample_color_and_alpha_discard(in);
}

// The shadow maps' fragment, which wind.rs gives a plant whose shadow is on its way or whose meshes
// change in time.
@if(PREPASS_PIPELINE && (THINNED_SHADOW || BLENDED_SHADOW) && !UNCLIPPED_DEPTH_ORTHO_EMULATION)
@fragment
fn fragment(in: VertexOutput) {
    leave_texels_empty(in);
}

// The same on a card without unclipped depth: the depth is written here, as Bevy's fragment would.
@if(PREPASS_PIPELINE && (THINNED_SHADOW || BLENDED_SHADOW) && UNCLIPPED_DEPTH_ORTHO_EMULATION)
@fragment
fn fragment(in: VertexOutput) -> @builtin(frag_depth) f32 {
    leave_texels_empty(in);
    return in.unclipped_depth;
}

// Bevy's `VertexOutput` and what the own shade needs.
@if(!PREPASS_PIPELINE)
struct PlantVertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) world_position: vec4<f32>,
    @location(1) world_normal: vec3<f32>,
    @if(VERTEX_UVS_A)
    @location(2) uv: vec2<f32>,
    @if(VERTEX_UVS_B)
    @location(3) uv_b: vec2<f32>,
    @if(VERTEX_TANGENTS)
    @location(4) world_tangent: vec4<f32>,
    @if(VERTEX_COLORS)
    @location(5) color: vec4<f32>,
    @if(VERTEX_OUTPUT_INSTANCE_INDEX)
    @location(6) @interpolate(flat) instance_index: u32,
    @if(VISIBILITY_RANGE_DITHER)
    @location(7) @interpolate(flat) visibility_range_dither: i32,
    // The resting place from the crown's middle, in its radii.
    @location(8) in_crown: vec3<f32>,
    @location(9) @interpolate(flat) crown_radii: vec3<f32>,
    // `sun_to` and `shade_from`; both 0 on a plant without own shade.
    @location(10) @interpolate(flat) sun_way: vec2<f32>,
    @location(11) @interpolate(flat) leaf_shadow_softness: f32,
    // The share of the own shade left: 1 on a plant that throws no shadow, and while the maps fill.
    @location(12) @interpolate(flat) own_shade_left: f32,
    // The world place in the wind's mean pose.
    @if(SUN_RECORDED)
    @location(13) mean_position: vec3<f32>,
}

@if(!PREPASS_PIPELINE)
@vertex
fn vertex(vertex_in: Vertex) -> PlantVertexOutput {
    let placed = placed_vertex(vertex_in);
    var out: PlantVertexOutput;
    out.position = placed.position;
    out.world_position = placed.world_position;
@if(VERTEX_NORMALS)
    out.world_normal = placed.world_normal;
@if(VERTEX_UVS_A)
    out.uv = placed.uv;
@if(VERTEX_UVS_B)
    out.uv_b = placed.uv_b;
@if(VERTEX_TANGENTS)
    out.world_tangent = placed.world_tangent;
@if(VERTEX_COLORS)
    out.color = placed.color;
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = placed.instance_index;
@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = placed.visibility_range_dither;

    let wind = wind_values(wind_slot(vertex_in.instance_index));
    let resting = decompress_vertex(vertex_in, vertex_in.instance_index).position;
    // A species without a crown has radii of 0.
    out.crown_radii = max(wind.crown_radii, vec3<f32>(0.001));
    out.in_crown = (resting - wind.crown_middle) / out.crown_radii;
    let tag = mesh_functions::get_tag(vertex_in.instance_index) & SHADOW_BITS;
    out.own_shade_left = painted_share(tag);
    out.sun_way = select(vec2<f32>(0.0), vec2<f32>(wind.sun_to, wind.shade_from), tag > 0u);
    out.leaf_shadow_softness = wind.leaf_shadow_softness;
@if(SUN_RECORDED) {
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    let rest = mesh_functions::mesh_position_local_to_world(
        world_from_local, vec4<f32>(resting, 1.0));
@if(VERTEX_UVS_B)
    let bend = placed.uv_b.x;
@else
    let bend = NO_WEIGHTS.x;
    out.mean_position = in_the_mean_pose(wind, rest.xyz, world_from_local, bend);
}
    return out;
}

// The direction to the sun in the model's own units, a metre long in the world.
@if(!PREPASS_PIPELINE)
fn in_model_units(to_sun: vec3<f32>, instance: u32) -> vec3<f32> {
    let world_from_local = mesh_functions::get_world_from_local(instance);
    let x = world_from_local[0].xyz;
    let y = world_from_local[1].xyz;
    let z = world_from_local[2].xyz;
    return vec3<f32>(dot(x, to_sun) / dot(x, x), dot(y, to_sun) / dot(y, y),
                     dot(z, to_sun) / dot(z, z));
}

// How far the ray `to_sun` runs through the crown from `in_crown` on, in the model's units: a plant
// stretched wide is no denser for it. `tests::way_through_crown` of wind.rs is its twin.
@if(!PREPASS_PIPELINE)
fn way_through_crown(in_crown: vec3<f32>, crown_radii: vec3<f32>, to_sun: vec3<f32>) -> f32 {
    let along = to_sun / crown_radii;
    let a = dot(along, along);
    let b = dot(in_crown, along);
    let c = dot(in_crown, in_crown) - 1.0;
    let inside = b * b - a * c;
    if inside <= 0.0 {
        return 0.0;
    }
    let half_chord = sqrt(inside);
    let way = (max(0.0, half_chord - b) - max(0.0, -half_chord - b)) / a;
    return way * length(to_sun);
}

// The share of the sun, the light that throws shadows, which the plant's own crown lets through.
@if(!PREPASS_PIPELINE)
fn own_shade(in: PlantVertexOutput) -> f32 {
    if in.sun_way.y <= 0.0 {
        return 1.0;
    }
    let lights = &view_bindings::lights;
    for (var i = 0u; i < (*lights).n_directional_lights; i += 1u) {
        let light = &(*lights).directional_lights[i];
        @if(PEOPLE_SUN)
        if !is_the_sun((*light).color.rgb) {
            continue;
        }
        if ((*light).flags & DIRECTIONAL_LIGHT_FLAGS_SHADOWS_ENABLED_BIT) != 0u {
            let to_sun = in_model_units((*light).direction_to_light, in.instance_index);
            let way = way_through_crown(in.in_crown, in.crown_radii, to_sun);
            return 1.0 - in.own_shade_left * smoothstep(in.sun_way.x, in.sun_way.y, way);
        }
    }
    return 1.0;
}

// The steps of Bevy's `pbr.wesl` in the main pass, with the own shade and the normals set before the
// light. A test in shader_check.rs fails when that file changes. A plant that Bevy leaves out of the
// prepass, one with specular transmission, would lack the depth that this pass relies on:
// planting.rs gives no plant any.
@if(!PREPASS_PIPELINE)
@fragment
fn fragment(plant: PlantVertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var in: VertexOutput;
    in.position = plant.position;
    in.world_position = plant.world_position;
    in.world_normal = plant.world_normal;
@if(VERTEX_UVS_A)
    in.uv = plant.uv;
@if(VERTEX_UVS_B)
    in.uv_b = plant.uv_b;
@if(VERTEX_TANGENTS)
    in.world_tangent = plant.world_tangent;
@if(VERTEX_COLORS)
    in.color = plant.color;
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    in.instance_index = plant.instance_index;
@if(VISIBILITY_RANGE_DITHER)
    in.visibility_range_dither = plant.visibility_range_dither;

@if(SUN_RECORDED && STANDARD_MATERIAL_DIFFUSE_TRANSMISSION)
    set_leaf_in_the_mean_pose(
        plant.mean_position, cross(dpdx(plant.mean_position), dpdy(plant.mean_position)));

@if(VISIBILITY_RANGE_DITHER)
    visibility_range_dither(in.position, in.visibility_range_dither);

    var pbr_input = pbr_input_from_standard_material(in, is_front);
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color,
    );
    apply_decals(&pbr_input);

    var out: FragmentOutput;
    if (pbr_input.material.flags & STANDARD_MATERIAL_FLAGS_UNLIT_BIT) == 0u {
        set_plant_own_shade(own_shade(plant));
        set_plant_normals(pbr_input.N, pbr_input.world_normal);
        set_leaf_shadow_softness(plant.leaf_shadow_softness);
        out.color = apply_pbr_lighting(pbr_input);
        // The fog asks for the sun's shadow too, and for all directions.
        set_plant_normals(vec3<f32>(0.0), vec3<f32>(0.0));
    } else {
        out.color = pbr_input.material.base_color;
    }
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
