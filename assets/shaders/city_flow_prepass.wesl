// The surface of the flowing water, and the sheets' fragment shader in Bevy's prepass
// (home/art/water.rs).
//
// Compiled into the game. The flow's main pass (city_flow.wesl) imports the surface the ripples
// tilt from here. A normal prepass writes the same surface, so that screen-space occlusion, which
// takes its normals from that prepass, sees the level canal as level too. The rest it writes is
// what Bevy's prepass fragment (`bevy_pbr::render::pbr_prepass`) writes for an opaque,
// single-sided surface without maps or a visibility range, as the sheets are.

@if(PREPASS_PIPELINE && PREPASS_FRAGMENT)
import bevy_pbr::prepass::io as prepass_io;

@if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS)
import bevy_pbr::render::pbr_prepass_functions;

// The mesh normal blends back over this many seconds before the lip, on water that is still level.
const LIP_BLEND_S: f32 = 0.25;

// The export's arrival time at a point of a sheet: 1 - V of TEXCOORD_0. The lip is at 0.
fn arrival_seconds(uv: vec2<f32>) -> f32 {
    return 1.0 - uv.y;
}

// The surface the ripples tilt. The sheets carry a baked wave about 1.1 s of arrival long. It is
// regular and stands still, so the mirrored sky would stand in even rows across the stream while
// the ripples run through them. The level canal, before the lip, is therefore flat water. From the
// lip on, where the water falls, the surface is the mesh's own.
fn sheet_normal(mesh_normal: vec3<f32>, arrival_s: f32) -> vec3<f32> {
    if (arrival_s >= 0.0) {
        return mesh_normal;
    }
    let share = smoothstep(-LIP_BLEND_S, 0.0, arrival_s);
    return normalize(mix(vec3<f32>(0.0, 1.0, 0.0), mesh_normal, share));
}

@if(PREPASS_PIPELINE && PREPASS_FRAGMENT)
@fragment
fn fragment(in: prepass_io::VertexOutput) -> prepass_io::FragmentOutput {
    var out: prepass_io::FragmentOutput;

@if(NORMAL_PREPASS) {
    let normal = sheet_normal(normalize(in.world_normal), arrival_seconds(in.uv));
    out.normal = vec4<f32>(normal * 0.5 + vec3<f32>(0.5), 1.0);
}

@if(UNCLIPPED_DEPTH_ORTHO_EMULATION)
    out.frag_depth = in.unclipped_depth;

@if(MOTION_VECTOR_PREPASS)
    out.motion_vector = pbr_prepass_functions::calculate_motion_vector(
        in.world_position,
        in.previous_world_position,
    );

    return out;
}
