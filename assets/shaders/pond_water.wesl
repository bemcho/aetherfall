// The still water of the two lantern towers' ponds (`PondMaterial`, home/art/pond_water.rs): Bevy's
// PBR path for the sun and its shadows, and on top what still water mirrors: the sky of the hour
// and, at night, the tower's lamp as a long path the ripples break up.
//
// The colour leaves here premultiplied: what the surface mirrors is not thinned by clear water.
// COLOR_0's alpha is the water's depth, as a share of FULL_DEPTH_M.

import bevy_pbr::{
    render::{
        forward_io::{VertexOutput, FragmentOutput},
        mesh_view_bindings::view,
        pbr_fragment::pbr_input_from_standard_material,
        pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
    },
};

@if(VISIBILITY_RANGE_DITHER)
import bevy_pbr::render::pbr_functions::visibility_range_dither;

// `PondUniform` of pond_water.rs.
struct PondUniform {
    // The middle of the tower's lamp room in the world.
    lamp: vec3<f32>,
    // How strongly the lamp shows: 0 while it is out.
    lamp_strength: f32,
    zenith: vec3<f32>,
    sky_light_cd_m2: f32,
    horizon: vec3<f32>,
    // How far each of the two readings of the ripples has moved, in repeats of the map.
    drift: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(50) var<uniform> pond: PondUniform;
// The tilt of the surface, x and z, as the red and green of a normal map.
@group(constants::MATERIAL_BIND_GROUP) @binding(51) var ripples: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(52) var ripples_sampler: sampler;

const PI: f32 = 3.14159265;

// Metres one repeat of the map covers in each reading, and the turn of the second one. The two
// repeats share no small multiple, so the eye finds no pattern.
const BROAD_REPEAT_M: f32 = 8.0;
const FINE_REPEAT_M: f32 = 3.4;
const FINE_TURN: mat2x2<f32> = mat2x2<f32>(0.7986, 0.6018, -0.6018, 0.7986);
const FINE_SHARE: f32 = 0.6;
// The variance of both readings' tilt together, and the pixel width in metres at which half of it
// is lost, as ripple_map.py prints them for its map.
const TILT_VARIANCE: f32 = 0.0101;
const HALF_LOST_M: f32 = 0.089;
// A pixel wider than the largest ripple shows none: the map is not read there.
const LARGEST_RIPPLE_M: f32 = 1.2;

// The body under the surface, linear, from the approved water study.
const SHALLOW_WATER: vec3<f32> = vec3<f32>(0.020, 0.070, 0.066);
const DEEP_WATER: vec3<f32> = vec3<f32>(0.002, 0.030, 0.046);
const FULL_DEPTH_M: f32 = 1.75;
// How fast the water hides its bed: nine tenths at 1.5 m.
const MURK_PER_M: f32 = 1.55;
const LEAST_ROUGHNESS: f32 = 0.10;

// How fast the sky turns from the horizon's colour to the zenith's, as in home/art/look.rs.
const ZENITH_EASE: f32 = 0.6;

// The lit panes of the lamp room as seen from one side, and how far their size alone spreads the
// tilts that show them.
const PANES_M2: f32 = 36.0;
const LAMP_SPREAD: f32 = 0.04;
const LAMP_LIGHT: vec3<f32> = vec3<f32>(1.0, 0.50, 0.14);

fn fresnel(cosine: f32) -> f32 {
    return 0.02 + 0.98 * pow(1.0 - saturate(cosine), 5.0);
}

// The surface's tilt at a point: the x and z of a normal whose y is 1.
// `across` and `down` say how far the point moves from one pixel to the next.
fn ripple_tilt(at: vec2<f32>, across: vec2<f32>, down: vec2<f32>) -> vec2<f32> {
    let broad = textureSampleGrad(
        ripples,
        ripples_sampler,
        at / BROAD_REPEAT_M + pond.drift.xy,
        across / BROAD_REPEAT_M,
        down / BROAD_REPEAT_M,
    ).xy;
    let fine = textureSampleGrad(
        ripples,
        ripples_sampler,
        FINE_TURN * at / FINE_REPEAT_M + pond.drift.zw,
        FINE_TURN * across / FINE_REPEAT_M,
        FINE_TURN * down / FINE_REPEAT_M,
    ).xy;
    // A row vector times the matrix turns back.
    return (broad * 2.0 - 1.0) + FINE_SHARE * ((fine * 2.0 - 1.0) * FINE_TURN);
}

// The variance of the ripples a pixel this wide can no longer show. The map's smaller steps have
// flattened them, so they widen the highlights instead.
fn lost_variance(pixel_m: f32) -> f32 {
    let width = pixel_m / HALF_LOST_M;
    return TILT_VARIANCE * width * width / (1.0 + width * width);
}

fn mirrored_sky(eye_ray: vec3<f32>, normal: vec3<f32>) -> vec3<f32> {
    let up = max(reflect(-eye_ray, normal).y, 0.0);
    let sky = mix(pond.horizon, pond.zenith, pow(up, ZENITH_EASE));
    return sky * pond.sky_light_cd_m2 * view.exposure;
}

// The lamp in the ripples: the share of the surface here that is tilted so that it throws the
// lamp's light into the eye.
fn lamp_path(place: vec3<f32>, eye_ray: vec3<f32>, tilt: vec2<f32>, lost: f32) -> vec3<f32> {
    let way = pond.lamp - place;
    // Unlit, unknown or below the water: there is nothing to mirror.
    if pond.lamp_strength <= 0.0 || way.y <= 0.0 || eye_ray.y <= 0.0 {
        return vec3<f32>(0.0);
    }
    let distance_2 = dot(way, way);
    let lamp_ray = way * inverseSqrt(distance_2);
    let facet = normalize(eye_ray + lamp_ray);
    let off = facet.xz / facet.y - tilt;
    let variance = LAMP_SPREAD * LAMP_SPREAD + lost;
    let share = exp(-dot(off, off) / (2.0 * variance)) / (2.0 * PI * variance);
    let panes = PANES_M2 * sqrt(max(1.0 - lamp_ray.y * lamp_ray.y, 0.0)) / distance_2;
    let facing = facet.y * facet.y;
    let bounced = fresnel(dot(eye_ray, facet)) * share * panes
        / (4.0 * max(eye_ray.y, 0.05) * facing * facing);
    return LAMP_LIGHT * pond.lamp_strength * bounced;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
@if(VISIBILITY_RANGE_DITHER)
    visibility_range_dither(in.position, in.visibility_range_dither);

    let at = in.world_position.xz;
    let across = dpdx(at);
    let down = dpdy(at);
    let pixel_m = max(length(across), length(down));
    var tilt = vec2<f32>(0.0);
    if pixel_m < LARGEST_RIPPLE_M {
        tilt = ripple_tilt(at, across, down);
    }
    let lost = lost_variance(pixel_m);
    let normal = normalize(vec3<f32>(tilt.x, 1.0, tilt.y));

    var depth_m = FULL_DEPTH_M;
@if(VERTEX_COLORS)
    depth_m = in.color.a * FULL_DEPTH_M;
    let murk = 1.0 - exp(-MURK_PER_M * depth_m);

    var pbr_input = pbr_input_from_standard_material(in, is_front);
    pbr_input.N = normal;
    pbr_input.clearcoat_N = normal;
    pbr_input.material.base_color = vec4<f32>(mix(SHALLOW_WATER, DEEP_WATER, murk) * murk, murk);
    pbr_input.material.perceptual_roughness = max(LEAST_ROUGHNESS, sqrt(sqrt(2.0 * lost)));

    let mirror = fresnel(dot(normal, pbr_input.V));
    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    let light = out.color.rgb
        + mirrored_sky(pbr_input.V, normal) * mirror
        + lamp_path(in.world_position.xyz, pbr_input.V, tilt, lost);
    out.color = vec4<f32>(light, mix(murk, 1.0, mirror));
    // Bevy's fog adds its whole colour, but the bed under clear water has its own fog already: the
    // water takes only its share.
@if(DISTANCE_FOG)
    out.color = vec4<f32>(out.color.rgb / out.color.a, out.color.a);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
@if(DISTANCE_FOG)
    out.color = vec4<f32>(out.color.rgb * out.color.a, out.color.a);
    return out;
}
