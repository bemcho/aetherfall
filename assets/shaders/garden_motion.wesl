// The Home gardens' wind (home/art/gardens/wind.rs): the planting study's garden-motion.wgsl,
// run as the vertex stage of every garden pass. The forward pass and the prepass (depth, normals
// and the shadow maps) share this file, so the swayed plant, its depth and its shadow agree.
// Bevy's prepass pipeline defines PREPASS_PIPELINE and brings its own vertex structs.
//
// World metres, Y up. The root is the plant's origin, the translation of its world matrix. Its
// height is the species mesh height (`WindUniform`) times the length of the matrix's Y column. The
// wind weights are TEXCOORD_1: x the share of the bend, y the leaf flutter. The fragment stages are
// Bevy's standard ones, except in a depth-only prepass (the end of this file).
//
// An upright plant grows up from its root. A hanging one (ivy from the rock, a beam's bunches)
// holds on at its root and hangs below it, with what it hangs before at its local -Z.

import bevy_pbr::render::{
    mesh_functions,
    view_transformations::position_world_to_clip,
};
@if(PREPASS_PIPELINE) import bevy_pbr::prepass::io::{Vertex, VertexOutput, decompress_vertex};
@else import bevy_pbr::render::forward_io::{Vertex, VertexOutput, decompress_vertex};
@if(PREPASS_PIPELINE && VISIBILITY_RANGE_DITHER && !PREPASS_FRAGMENT)
import bevy_pbr::render::{pbr_functions, pbr_prepass_functions};
@if(BINDLESS) import bevy_pbr::render::mesh_bindings::mesh;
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
    // The two nearby bodies and their headings; held far outside the gardens.
    resident: vec3<f32>,
    dog: vec3<f32>,
    human_heading: vec2<f32>,
    dog_heading: vec2<f32>,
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

// A point `h` metres from its root is pushed at most this share of `h`, so the plant keeps its shape.
fn capped(push: vec2<f32>, h: f32) -> vec2<f32> {
    return push * min(1.0, 0.51 * h / max(0.0001, length(push)));
}

// The study's deformation of an upright plant: a world point moved by the wind and the bodies.
fn garden_position(wind: WindUniform, p: vec3<f32>, root: vec3<f32>, plant_height: f32,
                   weights: vec2<f32>, seconds: f32) -> vec3<f32> {
    let h = max(0.0, p.y - root.y);
    let tree = smoothstep(1.8, 3.8, plant_height);
    let drift = gust(p, root, weights, seconds) * clamp(wind.breeze, 0.0, 2.0)
                * mix(0.134, 0.022, tree) * h * weights.x;
    let d = capped(drift + contact_push(wind, p, h, tree, weights), h);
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
    let d = capped(push, h);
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

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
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

    return out;
}

// The depth-only prepass's fragment, which wind.rs gives a crossfading plant: the main pass's
// dithered discards, and a masked surface's alpha cut as Bevy's own fallback makes it.
@if(PREPASS_PIPELINE && VISIBILITY_RANGE_DITHER && !PREPASS_FRAGMENT)
@fragment
fn fragment(in: VertexOutput) {
    pbr_functions::visibility_range_dither(in.position, in.visibility_range_dither);
    pbr_prepass_functions::prepass_sample_color_and_alpha_discard(in);
}
