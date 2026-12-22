// The metal of the two engine halls (`MetalMaterial`, home/art/metal.rs): Bevy's PBR path, and on
// top what a metal would mirror where there is no environment light: the sky of the hour above, a
// dark ground below and the bright line of the horizon between them. The sun's own highlight stays
// the engine's.

import bevy_pbr::{
    decal::clustered::apply_decals,
    render::{
        forward_io::{VertexOutput, FragmentOutput},
        mesh_view_bindings::{lights, view},
        pbr_fragment::pbr_input_from_standard_material,
        pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
        pbr_lighting::F_AB,
        pbr_types::PbrInput,
        shadows::fetch_directional_shadow,
    },
};

@if(VISIBILITY_RANGE_DITHER)
import bevy_pbr::render::pbr_functions::visibility_range_dither;

struct Surroundings {
    zenith: vec3<f32>,
    strength: f32,
    horizon: vec3<f32>,
    sky_light_cd_m2: f32,
    nadir: vec3<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(50) var<uniform> surroundings: Surroundings;

// How fast the sky turns from the horizon's colour to the zenith's, as in home/art/look.rs.
const ZENITH_EASE: f32 = 0.6;
// The ground under the sky: only the light it throws back.
const GROUND_SHARE: f32 = 0.22;
// The bright line over the horizon: how much brighter than the sky there, and how high it reaches,
// as the sine of its height. A rough metal spreads the same light wider and dimmer.
const LINE_GAIN: f32 = 2.2;
const LINE_WIDTH: f32 = 0.09;
// How far the smoothest and the roughest metal blur the edge of sky and ground.
const SHARP_EDGE: f32 = 0.03;
const SOFT_EDGE: f32 = 0.75;
// What a metal still mirrors where the sun does not reach, in hollows and behind walls.
const SHADED_SHARE: f32 = 0.5;
// How fast the mirrored light fades once the mirrored ray dips into the metal's own face: none is
// left where the sine of its angle below the face is one over this.
const OWN_FACE_FADE: f32 = 2.0;
// The least cosine between the face and the view that Bevy's reflectance table is asked for.
const LEAST_VIEW_COSINE: f32 = 0.0001;

// What a metal of this roughness sees in a direction whose sine over the horizon is `up`.
fn mirrored(up: f32, roughness: f32) -> vec3<f32> {
    let edge = mix(SHARP_EDGE, SOFT_EDGE, roughness);
    let sky = mix(surroundings.horizon, surroundings.zenith, pow(max(up, 0.0), ZENITH_EASE));
    let ground = surroundings.nadir * GROUND_SHARE;
    let width = LINE_WIDTH + edge;
    // Squared by hand: `pow` of a negative base is undefined, and the ground is below zero.
    let reach = up / width;
    let line = LINE_GAIN * LINE_WIDTH / width * exp(-reach * reach);
    return mix(ground, sky, smoothstep(-edge, edge, up)) + surroundings.horizon * line;
}

// How far in front of the camera this point lies, which picks the sun's shadow cascade.
fn view_depth(world_position: vec4<f32>) -> f32 {
    return dot(vec4<f32>(
        view.view_from_world[0].z,
        view.view_from_world[1].z,
        view.view_from_world[2].z,
        view.view_from_world[3].z
    ), world_position);
}

// The share of the surroundings that reaches this point: less in the sun's shadow, in occluded
// corners, and where the mirrored ray starts into the metal's own face.
fn open_share(in: PbrInput, mirror_ray: vec3<f32>) -> f32 {
    var lit = 1.0;
    if lights.n_directional_lights > 0u {
        lit = fetch_directional_shadow(
            0u,
            in.world_position,
            in.world_normal,
            view_depth(in.world_position),
            in.frag_coord.xy,
        );
    }
    let own_face = saturate(1.0 + OWN_FACE_FADE * dot(mirror_ray, in.world_normal));
    return mix(SHADED_SHARE, 1.0, lit) * own_face * in.specular_occlusion;
}

fn surroundings_on(in: PbrInput) -> vec3<f32> {
    let roughness = in.material.perceptual_roughness;
    let mirror_ray = reflect(-in.V, in.N);
    // The metal's own colour tints all of it, the grazing part too, so that teal stays teal.
    let bounce = F_AB(roughness, max(dot(in.N, in.V), LEAST_VIEW_COSINE));
    let tint = in.material.base_color.rgb * (bounce.x + bounce.y) * in.material.metallic;
    let radiance = mirrored(mirror_ray.y, roughness) * surroundings.sky_light_cd_m2;
    return radiance * tint * open_share(in, mirror_ray) * surroundings.strength * view.exposure;
}

@fragment
fn fragment(
    vertex_output: VertexOutput,
    @builtin(front_facing) is_front: bool,
) -> FragmentOutput {
@if(VISIBILITY_RANGE_DITHER)
    visibility_range_dither(vertex_output.position, vertex_output.visibility_range_dither);

    var pbr_input = pbr_input_from_standard_material(vertex_output, is_front);
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color
    );
    apply_decals(&pbr_input);

    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    out.color = vec4<f32>(out.color.rgb + surroundings_on(pbr_input), out.color.a);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
