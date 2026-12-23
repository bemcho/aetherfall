// The city's stone from close by (home/art/stone/grain.rs): the grain, pores and spots of a scanned
// rock, and the patches feet have polished on level ground. Compiled into the game; city_stone.wesl
// imports it.
//
// Its two maps lie in texture slots of the standard material that the city's stone leaves free, so
// no binding is added:
//  - the occlusion slot. Red is 1 everywhere, so Bevy's own reading of it changes nothing. Green and
//    blue are the slopes' normal, alpha the height;
//  - the depth slot, whose march is off: grey, warmth, roughness and openness.
// All but that red are around 0.5, and only their differences from it count, so the stone keeps its
// own mean colour, brightness and roughness.
//
// Every effect is exactly nothing beyond its far distance. No derivative is taken inside a branch:
// the caller takes them all first, in `place_of`.

import bevy_pbr::render::{
    mesh_bindings::mesh,
    mesh_view_bindings::view,
    pbr_types::PbrInput,
    view_transformations::{direction_view_to_world, frag_coord_to_ndc, position_ndc_to_view},
};

@if(!BINDLESS)
import bevy_pbr::render::pbr_bindings;

@if(BINDLESS)
import bevy_pbr::render::pbr_bindings::material_indices;

@if(BINDLESS)
import bevy_render::bindless::{bindless_samplers_filtering, bindless_textures_2d};

import gt_surface::plugin::layers::{lattice_offset, lattice_weights};

// The averages of the two maps.
const RELIEF_MEAN: vec4<f32> = vec4<f32>(1.0, 0.5, 0.5, 0.5);
const SURFACE_MEAN: vec4<f32> = vec4<f32>(0.5);

// One repeat of the scan is as large as the rock was. The coarse layer is the same rock, larger and
// flatter, or its few long cracks would be known again, and turned by about 37 degrees, so that the
// two do not repeat together.
const FINE_REPEAT_M: f32 = 1.65;
const COARSE_REPEAT_M: f32 = 7.3;
const COARSE_SLOPE: f32 = 0.4;
const TURN: mat2x2<f32> = mat2x2<f32>(0.8, 0.6, -0.6, 0.8);
// The share of the colour, roughness and openness that the coarse layer shows, and of both layers'
// heights where they add up.
const COARSE_SURFACE: f32 = 0.5;
const LAYER_HEIGHT: f32 = 0.7;

// The camera distances between which each part goes.
const FINE_NEAR_M: f32 = 8.0;
const FINE_FAR_M: f32 = 20.0;
const COARSE_NEAR_M: f32 = 12.0;
const COARSE_FAR_M: f32 = 28.0;
const POLISH_NEAR_M: f32 = 30.0;
const POLISH_FAR_M: f32 = 70.0;

// Faces of the box projection with less weight are not sampled.
const LEAST_WEIGHT: f32 = 0.02;

// How much lighter a high grain is than the stone, and how much darker a pit.
const GRAIN_TONE: f32 = 0.2;
// The one direction in which the scan leaves grey, at the same brightness.
const SCAN_WARM: vec3<f32> = vec3<f32>(1.0, -0.185, -1.111);
// The least of the stone's own colour a pit keeps.
const DARKEST_PIT: f32 = 0.15;

// A joint between two slabs has its own shade, so the grain ends in it, by the share of its gloss
// that the joint leaves the stone. A slab's face keeps all of it and its worn edge as much as
// `WORN_EDGE_GLOSS` of joint_depth.wesl: up to there the grain is whole.
const GONE_AT_GLOSS: f32 = 0.30;
const WHOLE_AT_GLOSS: f32 = 0.60;

// Feet polish what lies level, in patches. No map tells where people walk: a tread and a roof
// terrace are taken for walked, too.
const POLISH_REPEAT_M: f32 = 80.0;
const POLISH: f32 = 0.30;
const SMOOTHEST_STONE: f32 = 0.35;

// A point of a surface with its screen derivatives, in metres.
struct Place {
    p: vec3<f32>,
    px: vec3<f32>,
    py: vec3<f32>,
    away: f32,
}

// The derivatives come from the pixel's depth in the view: the world's height is about 1600 m, and
// there a 32-bit number steps by an eighth of a millimetre.
fn place_of(frag_coord: vec4<f32>, world_position: vec3<f32>) -> Place {
    let seen = position_ndc_to_view(frag_coord_to_ndc(frag_coord));
    return Place(
        world_position,
        direction_view_to_world(dpdx(seen)),
        direction_view_to_world(dpdy(seen)),
        distance(view.world_position.xyz, world_position),
    );
}

// The material's place in the bind group arrays. Without them it is not looked at.
@if(BINDLESS)
fn slot_of(instance: u32) -> u32 {
    return mesh[instance].material_and_lightmap_bind_group_slot & 0xffffu;
}

@if(!BINDLESS)
fn slot_of(instance: u32) -> u32 {
    return 0u;
}

// A point of the scan, from both of its maps.
struct Scanned {
    relief: vec4<f32>,
    surface: vec4<f32>,
}

// Reads both maps by the material's slot: a bindless texture handed to a function as an argument, as
// `gt_surface`'s `stochastic` takes it, is the suspect for a crash in NVIDIA's shader compiler, 620.73.
@if(BINDLESS)
fn scan_texel(slot: u32, uv: vec2<f32>, ddx: vec2<f32>, ddy: vec2<f32>) -> Scanned {
    return Scanned(
        textureSampleGrad(
            bindless_textures_2d[material_indices[slot].occlusion_texture],
            bindless_samplers_filtering[material_indices[slot].occlusion_sampler],
            uv,
            ddx,
            ddy,
        ),
        textureSampleGrad(
            bindless_textures_2d[material_indices[slot].depth_map_texture],
            bindless_samplers_filtering[material_indices[slot].depth_map_sampler],
            uv,
            ddx,
            ddy,
        ),
    );
}

@if(!BINDLESS)
fn scan_texel(slot: u32, uv: vec2<f32>, ddx: vec2<f32>, ddy: vec2<f32>) -> Scanned {
    return Scanned(
        textureSampleGrad(pbr_bindings::occlusion_texture, pbr_bindings::occlusion_sampler, uv, ddx, ddy),
        textureSampleGrad(pbr_bindings::depth_map_texture, pbr_bindings::depth_map_sampler, uv, ddx, ddy),
    );
}

// The scan with every repeat at its own place on it, so that none is seen again. Both maps move
// together.
fn scan_spread(slot: u32, uv: vec2<f32>, ddx: vec2<f32>, ddy: vec2<f32>) -> Scanned {
    let cell = floor(uv);
    let t = fract(uv);
    let weights = lattice_weights(t * t * (3.0 - 2.0 * t));
    var relief = vec4<f32>(0.0);
    var surface = vec4<f32>(0.0);
    for (var j = 0; j < 2; j++) {
        for (var i = 0; i < 2; i++) {
            let lattice = cell + vec2<f32>(f32(i), f32(j));
            let weight = weights[j * 2 + i];
            let texel = scan_texel(slot, uv + lattice_offset(lattice), ddx, ddy);
            relief += texel.relief * weight;
            surface += texel.surface * weight;
        }
    }
    let gain = 1.0 / length(weights);
    return Scanned(
        RELIEF_MEAN + (relief - RELIEF_MEAN) * gain,
        SURFACE_MEAN + (surface - SURFACE_MEAN) * gain,
    );
}

// The grain on one face of the box projection.
struct FaceGrain {
    // The slope along the face's two axes.
    slope: vec2<f32>,
    height: f32,
    surface: vec4<f32>,
}

// The grain of all three faces.
struct Grain {
    // How the surface rises along the world's axes.
    slope: vec3<f32>,
    height: f32,
    // How grey, warmth, roughness and openness differ from their averages.
    surface: vec4<f32>,
}

// The slope along a face's two axes that a texel of the relief holds.
fn slope_of(relief: vec4<f32>) -> vec2<f32> {
    let normal = relief.gb * 2.0 - 1.0;
    let up = sqrt(max(1.0 - dot(normal, normal), 0.05));
    // The map's v runs down its picture, along the face's second axis.
    return vec2<f32>(-normal.x, normal.y) / up;
}

// The shares of the fine and the coarse layer at this distance.
fn layer_shares(away: f32) -> vec2<f32> {
    return vec2<f32>(
        1.0 - smoothstep(FINE_NEAR_M, FINE_FAR_M, away),
        1.0 - smoothstep(COARSE_NEAR_M, COARSE_FAR_M, away),
    );
}

fn face_grain(slot: u32, q: vec2<f32>, qx: vec2<f32>, qy: vec2<f32>, shares: vec2<f32>) -> FaceGrain {
    let bias = exp2(view.mip_bias);
    var fine = Scanned(RELIEF_MEAN, SURFACE_MEAN);
    if shares.x > 0.0 {
        let scale = bias / FINE_REPEAT_M;
        fine = scan_spread(slot, q / FINE_REPEAT_M, qx * scale, qy * scale);
    }
    let scale = bias / COARSE_REPEAT_M;
    let coarse = scan_spread(slot, TURN * q / COARSE_REPEAT_M, TURN * qx * scale, TURN * qy * scale);
    return FaceGrain(
        slope_of(fine.relief) * shares.x
            + transpose(TURN) * slope_of(coarse.relief) * shares.y * COARSE_SLOPE,
        dot(vec2<f32>(fine.relief.a, coarse.relief.a) - 0.5, shares) * LAYER_HEIGHT,
        (fine.surface - SURFACE_MEAN) * shares.x
            + (coarse.surface - SURFACE_MEAN) * shares.y * COARSE_SURFACE,
    );
}

// The grain, box-projected along the world's axes.
fn grain_at(slot: u32, place: Place, normal: vec3<f32>, shares: vec2<f32>) -> Grain {
    var grain: Grain;
    let p = place.p;
    let px = place.px;
    let py = place.py;
    let cut = pow(abs(normal), vec3<f32>(6.0));
    let weight = cut / (cut.x + cut.y + cut.z);
    if weight.x > LEAST_WEIGHT {
        let face = face_grain(slot, vec2<f32>(p.z, -p.y), vec2<f32>(px.z, -px.y), vec2<f32>(py.z, -py.y), shares);
        grain.slope += weight.x * vec3<f32>(0.0, -face.slope.y, face.slope.x);
        grain.height += weight.x * face.height;
        grain.surface += weight.x * face.surface;
    }
    if weight.y > LEAST_WEIGHT {
        let face = face_grain(slot, p.xz, px.xz, py.xz, shares);
        grain.slope += weight.y * vec3<f32>(face.slope.x, 0.0, face.slope.y);
        grain.height += weight.y * face.height;
        grain.surface += weight.y * face.surface;
    }
    if weight.z > LEAST_WEIGHT {
        let face = face_grain(slot, vec2<f32>(p.x, -p.y), vec2<f32>(px.x, -px.y), vec2<f32>(py.x, -py.y), shares);
        grain.slope += weight.z * vec3<f32>(face.slope.x, -face.slope.y, 0.0);
        grain.height += weight.z * face.height;
        grain.surface += weight.z * face.surface;
    }
    return grain;
}

// The normal leaned by a slope along the world's axes.
fn tilted(normal: vec3<f32>, slope: vec3<f32>) -> vec3<f32> {
    return normalize(normal - (slope - normal * dot(slope, normal)));
}

// The shade is of the light from all round only: the sun has the slopes.
fn grained(pbr_input: PbrInput, grain: Grain, face: vec3<f32>) -> PbrInput {
    var out = pbr_input;
    let colour = out.material.base_color;
    // The maps hold half of what the stone is multiplied with.
    let spots = 1.0 + 2.0 * (grain.surface.x + grain.surface.y * SCAN_WARM) + GRAIN_TONE * grain.height;
    out.material.base_color = vec4<f32>(colour.rgb * max(spots, vec3<f32>(DARKEST_PIT)), colour.a);
    // A joint's rounded edge leans away from the face. Where it turns from the sun, single grains
    // would catch the light and make it look hairy, so the slopes go as the edge leans.
    let level = abs(dot(out.N, face));
    out.N = tilted(out.N, grain.slope * pow(level, 4.0));
    out.material.perceptual_roughness += grain.surface.z;
    out.diffuse_occlusion *= 1.0 + 2.0 * grain.surface.w;
    return out;
}

// How much feet have polished the stone here, 0 to 1: wide patches of the scan's own heights.
fn polish_at(slot: u32, place: Place, normal: vec3<f32>) -> f32 {
    let near = 1.0 - smoothstep(POLISH_NEAR_M, POLISH_FAR_M, place.away);
    let level = smoothstep(0.85, 0.97, normal.y);
    if near * level <= 0.0 {
        return 0.0;
    }
    let bias = exp2(view.mip_bias) / POLISH_REPEAT_M;
    let height = scan_texel(slot, place.p.xz / POLISH_REPEAT_M, place.px.xz * bias, place.py.xz * bias).relief.a;
    return near * level * smoothstep(-0.1, 0.3, height - 0.5);
}

// The finished stone as it looks from this near. `face` is the mesh's own normal, without the maps',
// and `gloss_left` the share of its gloss that a joint left the stone here, 1 where there is none.
fn near_stone(
    pbr_input: PbrInput,
    slot: u32,
    place: Place,
    face: vec3<f32>,
    gloss_left: f32,
) -> PbrInput {
    let on_the_face = smoothstep(GONE_AT_GLOSS, WHOLE_AT_GLOSS, gloss_left);
    if on_the_face <= 0.0 {
        return pbr_input;
    }
    let shares = layer_shares(place.away) * on_the_face;
    let polish = polish_at(slot, place, face) * on_the_face;
    if max(shares.y, polish) <= 0.0 {
        return pbr_input;
    }
    var out = pbr_input;
    if shares.y > 0.0 {
        out = grained(out, grain_at(slot, place, face, shares), face);
    }
    out.material.perceptual_roughness =
        clamp(out.material.perceptual_roughness - POLISH * polish, SMOOTHEST_STONE, 1.0);
    return out;
}
