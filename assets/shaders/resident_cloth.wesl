// The clothes of the people close by (`ClothMaterial`, home/art/resident_cloth.rs): Bevy's standard
// surface of the figure's model, its cloth dyed under the figure's mask before the light. Only the
// main pass is changed; depth and shadow passes are Bevy's.
//
// Which outfit a skin wears is its `MeshTag`: 0 the model's own clothes, which draws as the
// standard surface does, and 1 to 3 the dyes. A dyed cloth keeps its folds: the model's luminance
// over that of its cloth shades the dye.
//
// The steps of the fragment stage are those of Bevy 0.20.1's `pbr.wesl`, held by a test.

import bevy_pbr::{
    decal::clustered::apply_decals,
    render::{
        forward_io::{FragmentOutput, VertexOutput},
        mesh_functions,
        mesh_view_bindings::view,
        pbr_fragment::pbr_input_from_standard_material,
        pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
        pbr_types::STANDARD_MATERIAL_FLAGS_UNLIT_BIT,
    },
};
@if(VISIBILITY_RANGE_DITHER)
import bevy_pbr::render::pbr_functions::visibility_range_dither;

// `ClothUniform` of resident_cloth.rs.
struct ClothUniform {
    // The mean linear luminance of the model's cloth under each channel of the mask.
    cloth: vec4<f32>,
    // For the outfits 1 to 3, each channel's dye in linear colour; its alpha is 0 where the
    // garment keeps the model's colour.
    dyes: array<vec4<f32>, 12>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(50) var<uniform> clothes: ClothUniform;
// Coat, trousers, boots and trim; skin and hair are in none.
@group(constants::MATERIAL_BIND_GROUP) @binding(51) var cloth_mask: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(52) var cloth_mask_sampler: sampler;

const LUMINANCE: vec3<f32> = vec3<f32>(0.2126, 0.7152, 0.0722);
// Added to both luminances: it takes the noise out of very dark cloth.
const DARK: f32 = 0.007;
const DARKEST_SHADE: f32 = 0.12;
const LIGHTEST_SHADE: f32 = 1.70;

// `colour` of the model with the garments under `weights` in the dyes of `outfit`, 1 to 3.
fn dyed(colour: vec3<f32>, weights: vec4<f32>, outfit: u32) -> vec3<f32> {
    let luminance = dot(colour, LUMINANCE);
    var worn = colour;
    for (var garment = 0u; garment < 4u; garment++) {
        let dye = clothes.dyes[(outfit - 1u) * 4u + garment];
        if dye.a > 0.0 {
            let shade = clamp((luminance + DARK) / (clothes.cloth[garment] + DARK),
                              DARKEST_SHADE, LIGHTEST_SHADE);
            worn += weights[garment] * (shade * dye.rgb - colour);
        }
    }
    return worn;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
@if(VISIBILITY_RANGE_DITHER)
    visibility_range_dither(in.position, in.visibility_range_dither);

    var pbr_input = pbr_input_from_standard_material(in, is_front);
    // Sampled for every skin alike: a texture may not be sampled behind a choice of one.
    var weights = vec4<f32>(0.0);
@if(VERTEX_UVS_A) {
    weights = textureSampleBias(cloth_mask, cloth_mask_sampler, in.uv, view.mip_bias);
}
    let outfit = mesh_functions::get_tag(in.instance_index);
    if outfit != 0u {
        let base = pbr_input.material.base_color;
        pbr_input.material.base_color = vec4<f32>(dyed(base.rgb, weights, outfit), base.a);
    }
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color);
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
