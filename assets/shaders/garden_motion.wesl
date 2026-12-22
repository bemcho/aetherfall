// The Home gardens' wind (home/art/gardens/wind.rs): the planting study's garden-motion.wgsl,
// run as the vertex stage of every garden pass. The forward pass and the prepass (depth, normals
// and the shadow maps) share this file, so the swayed plant, its depth and its shadow agree.
// Bevy's prepass pipeline defines PREPASS_PIPELINE and brings its own vertex structs.
//
// World metres, Y up. The root is the plant's origin, the translation of its world matrix. Its
// height is the species mesh height (the uniform) times the length of the matrix's Y column. The
// wind weights are TEXCOORD_1: x the share of the bend, y the leaf flutter. The fragment stages are
// Bevy's standard ones, except in a depth-only prepass (the end of this file).

import bevy_pbr::render::{
    mesh_functions,
    view_transformations::position_world_to_clip,
};
@if(PREPASS_PIPELINE) import bevy_pbr::prepass::io::{Vertex, VertexOutput, decompress_vertex};
@else import bevy_pbr::render::forward_io::{Vertex, VertexOutput, decompress_vertex};
@if(PREPASS_PIPELINE && VISIBILITY_RANGE_DITHER && !PREPASS_FRAGMENT)
import bevy_pbr::render::{pbr_functions, pbr_prepass_functions};

// `WindUniform` of wind.rs.
struct WindUniform {
    // 0 holds the plants still; the study's slider runs 0 to 2 with 1 its default.
    breeze: f32,
    // 0 while contact with walkers is held.
    contact_gain: f32,
    // The species mesh's height in its own units, which the world matrix scales to metres.
    model_height: f32,
    // The two nearby bodies and their headings; held far outside the gardens.
    resident: vec3<f32>,
    dog: vec3<f32>,
    human_heading: vec2<f32>,
    dog_heading: vec2<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> wind: WindUniform;
// `WindTimes` of wind.rs: the weather clock's seconds (weather.rs `WeatherClock`) of this frame
// and of the frame drawn before it. One buffer for every species, written without touching the
// materials (wind.rs `WindClock`).
struct WindTimes {
    now: f32,
    before: f32,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(101) var<storage, read> wind_times: WindTimes;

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

// The study's deformation, unchanged: a world point of a plant moved by the wind and the bodies.
fn garden_position(p: vec3<f32>, root: vec3<f32>, plant_height: f32, weights: vec2<f32>,
                   seconds: f32, breeze: f32, contact_gain: f32,
                   resident: vec3<f32>, dog: vec3<f32>, human_heading: vec2<f32>,
                   dog_heading: vec2<f32>) -> vec3<f32> {
    let h = max(0.0, p.y - root.y);
    let tree = smoothstep(1.8, 3.8, plant_height);
    let u = seconds - dot(root.xz, vec2<f32>(0.21, 0.11));
    let pulse = max(0.0, sin(0.64 * u));
    let sway = 0.64 + 0.29 * sin(2.07 * u) + 0.14 * sin(3.42 * u + root.z);
    let air = vec2<f32>(0.91, 0.34 + 0.3 * sin(0.46 * seconds)) * (sway + 0.9 * pulse * pulse);
    let fine = sin(5.0 * seconds + dot(p, vec3<f32>(3.2, 1.3, 1.8))) * 0.15 * weights.y;
    let drift = (air + vec2<f32>(fine, -fine)) * clamp(breeze, 0.0, 2.0)
                * mix(0.134, 0.022, tree) * h * weights.x;
    var contact = vec2<f32>(0.0);
    if contact_gain > 0.0 && tree < 1.0 {
        let heading = vec3<f32>(human_heading.x, 0.0, human_heading.y);
        let canine = vec3<f32>(dog_heading.x, 0.0, dog_heading.y);
        contact = brush_plant(p, resident, 0.82, 1.5) + brush_plant(p, dog, 0.55, 0.72)
                + 0.46 * brush_plant(p, resident - heading * 0.29, 0.78, 1.4)
                + 0.38 * brush_plant(p, dog - canine * 0.34, 0.50, 0.7);
        let along = clamp(dot(resident - p, heading) * 1.8, 0.0, 4.0);
        let lateral = vec2<f32>(-human_heading.y, human_heading.x);
        let wake = sin(along * 2.9) * exp(-1.35 * along)
                 * (1.0 - smoothstep(0.0, 1.0, abs(dot(p.xz - resident.xz, lateral))))
                 * (1.0 - smoothstep(1.0, 1.6, p.y - resident.y))
                 * (1.0 - smoothstep(3.0, 4.0, along));
        contact -= (0.14 * human_heading + 0.08 * lateral) * wake;
    }
    let soft = clamp(contact_gain, 0.0, 1.0) * (1.0 - tree) * smoothstep(0.0, 0.44, weights.x);
    let push = drift + soft * contact * min(0.75, h * 1.6);
    let d = push * min(1.0, 0.51 * h / max(0.0001, length(push)));
    return p + vec3<f32>(d.x, sqrt(max(0.0, h * h - dot(d, d))) - h, d.y);
}

// A world point of the plant whose world matrix is `world_from_local`, moved by the wind of the
// time `seconds`.
fn swayed(world: vec3<f32>, world_from_local: mat4x4<f32>, weights: vec2<f32>,
          seconds: f32) -> vec3<f32> {
    let root = world_from_local[3].xyz;
    let plant_height = wind.model_height * length(world_from_local[1].xyz);
    return garden_position(world, root, plant_height, weights, seconds, wind.breeze,
                           wind.contact_gain, wind.resident, wind.dog, wind.human_heading,
                           wind.dog_heading);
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

    let rest = mesh_functions::mesh_position_local_to_world(
        world_from_local, vec4<f32>(vertex.position, 1.0));
    out.world_position = vec4<f32>(
        swayed(rest.xyz, world_from_local, weights, wind_times.now), 1.0);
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
        swayed(previous_rest.xyz, previous_from_local, weights, wind_times.before), 1.0);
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
