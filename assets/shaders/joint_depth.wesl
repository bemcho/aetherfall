// Joints between the laid stones that are really deep, close to the camera. Compiled into the game
// (`home/art/stone/joints.rs`); city_stone.wesl calls `jointed` once for each pixel.
//
//  - The line of sight is followed through the relief map's height, so a joint's near edge hides
//    its floor, and every map is read where the line ends.
//  - A second, short walk towards the sun tells whether that place lies in the joint's own shadow.
//  - The sky's light falls with the depth under the slab's face.
//  - A shade that hangs on no direction darkens the stone from the bend of the slab's edge down, so
//    that a joint reads as a dark brown line from every side, by day and by night.
//
// Lengths are given on a sheet as it was made (`SHEET_M`, one repeat of the maps). A mesh that lays
// the sheet smaller, as the stairs do, has all of them smaller by the same share: the metres come
// from the surface gradient. The joints are whole up to `WHOLE_TO_M` from the eye and gone at
// `GONE_AT_M`; a joint of too few pixels ends before.
//
// `joint_point` is for whoever needs the joints' form alone, such as the wet stone.
//
// The relief lies in the material's emissive slot, which the city's stone leaves free. No bindless
// texture is handed to a function: each is read by its slot, for NVIDIA 620.73.04 crashes on the
// other way.

import bevy_pbr::{
    render::{
        forward_io::VertexOutput,
        mesh_bindings::mesh,
        mesh_view_bindings::{lights, view},
        pbr_bindings,
        pbr_functions::{
            apply_normal_mapping, calculate_tbn_mikktspace, prepare_world_normal,
            winding_corrected_front_facing,
        },
        pbr_types::{PbrInput, STANDARD_MATERIAL_FLAGS_DOUBLE_SIDED_BIT},
        view_transformations::{
            direction_view_to_world, frag_coord_to_ndc, position_ndc_to_view,
        },
    },
};

@if(BINDLESS)
import bevy_pbr::render::pbr_bindings::material_indices;

@if(BINDLESS)
import bevy_render::bindless::{bindless_samplers_filtering, bindless_textures_2d};

// One repeat of the family's maps as they were made, and the mips of the relief that show a slab's
// face without its joints (texels of 75 cm) and a joint without its details (4.7 cm).
@if(JOINT_SHEET_12M)
const SHEET_M: f32 = 12.0;
@if(JOINT_SHEET_12M)
const FACE_LEVEL: f32 = 8.0;
@if(JOINT_SHEET_12M)
const EDGE_LEVEL: f32 = 4.0;
@if(!JOINT_SHEET_12M)
const SHEET_M: f32 = 24.0;
@if(!JOINT_SHEET_12M)
const FACE_LEVEL: f32 = 7.0;
@if(!JOINT_SHEET_12M)
const EDGE_LEVEL: f32 = 3.0;

const SHEET_TEXELS: f32 = 4096.0;
// The height between the relief's 0 and 1 (`FULL_DEPTH_M` in the bake's limestone.py).
const HEIGHT_M: f32 = 0.06;
// The width of a joint, and of the rounded edge on each side of it.
const JOINT_M: f32 = 0.032;
const SHOULDER_M: f32 = 0.04;

// How far the coarse height lies under the face where a joint is near, from nothing to surely. Of
// the slabs' faces 95 % stay under 0.17 cm and 99 % under 0.26; in a joint the median is 1.0.
const NEAR_FROM_M: f32 = 0.002;
const NEAR_FULL_M: f32 = 0.005;
// The same for the fine height. What is less deep is the slab's lean and its grain.
const SUNK_FROM_M: f32 = 0.002;
const SUNK_FULL_M: f32 = 0.006;
// Deeper than this no joint is taken to be: 99 % of the floors are less.
const FLOOR_M: f32 = 0.056;

// The widths in pixels at which an effect is gone and at which it is whole.
const DEPTH_GONE_PX: f32 = 1.0;
const DEPTH_WHOLE_PX: f32 = 3.0;
const EDGE_GONE_PX: f32 = 1.0;
const EDGE_WHOLE_PX: f32 = 2.0;
// The way from the eye up to which the joints are whole, and at which they are gone.
const WHOLE_TO_M: f32 = 8.0;
const GONE_AT_M: f32 = 15.0;

// The walk along the line of sight: steps when seen from above and at the flattest, halvings of the
// last step, and the longest way along the face, four joints wide.
const FEWEST_STEPS: f32 = 8.0;
const MOST_STEPS: f32 = 24.0;
const HALVINGS: i32 = 4;
const LONGEST_M: f32 = 0.14;
const FLATTEST_COSINE: f32 = 0.05;
// A place less deep than this is taken for the face.
const FACE_M: f32 = 0.0003;

// The walk to the sun, and how far the stone stands over the ray where its shadow begins and is
// whole.
const SUN_STEPS: i32 = 8;
const SHADOW_FROM_M: f32 = 0.0;
const SHADOW_FULL_M: f32 = 0.010;
// The share of the sun that the walls throw back into its shadow.
const LEAST_SUN: f32 = 0.45;

// The least of the sky's light that reaches a joint's floor.
const LEAST_OPEN: f32 = 0.60;
// The rounded edge above this depth sees the whole sky.
const OPEN_TO_M: f32 = 0.008;
// The shade between the walls, on the sun's, the sky's and the lamps' light alike: a third is left
// with each step of this depth, and never less than the last share.
const SHADE_STEP_M: f32 = 0.0065;
const LEAST_BETWEEN: f32 = 0.20;
// The shade's depth is read from a mip of 1.7 cm texels, or the blocks of the compressed height
// would show as rungs.
const SHADE_LEVEL: f32 = 1.5;
// Only along the deepest line is it darker still, so that the walls run down into the dark.
const DARK_FROM_M: f32 = 0.014;
const DARK_AT_M: f32 = 0.036;
const LEAST_AT_THE_BOTTOM: f32 = 0.28;
// Between the walls the stone has the slabs' own colour, read from a mip of texels wide enough to
// take in little of a joint: 37 cm on the 24 m sheet, 19 cm on the 12 m one. Between these two
// depths it takes the painted colour's place.
const SLAB_COLOUR_LEVEL: f32 = 6.0;
const PAINTED_TO_M: f32 = 0.005;
const SLAB_FROM_M: f32 = 0.016;
// The grain is what the painted stone differs by from its own mean over 4.7 cm (2.3 cm on the 12 m
// sheet). The line that is painted along a joint is as narrow, so part of it stays in the grain and
// deepens the shade, by half at most.
const GRAIN_LEVEL: f32 = 3.0;
const LEAST_GRAIN: vec3<f32> = vec3<f32>(0.5);
const MOST_GRAIN: vec3<f32> = vec3<f32>(1.6);
// The worn edge of a slab is paler and yellower than its face, and as good as dull.
const WORN_EDGE: vec3<f32> = vec3<f32>(1.10, 1.05, 0.90);
const WORN_EDGE_GLOSS: f32 = 0.6;
// The face's own lean, which gets no shade, and the depth over which the shade sets in softly.
const UNSHADED_M: f32 = 0.0015;
const SOFT_START_M: f32 = 0.006;
// The share of the depth that is left where plants fill a joint.
const PLANTED_DEPTH: f32 = 0.35;

// How steep the rounded edge is for each unit of the coarse height's slope, and at most.
const EDGE_GAIN: f32 = 2.0;
const EDGE_STEEPEST: f32 = 0.6;
// The steepest wall that is drawn: the maps' own reach about 2.
const WALL_STEEPEST: f32 = 3.0;

// -------------------------------------------------------------------------------------- the maps

// The material's place in the bind group arrays. Without them it is not looked at.
@if(BINDLESS)
fn slot_of(instance: u32) -> u32 {
    return mesh[instance].material_and_lightmap_bind_group_slot & 0xffffu;
}

@if(!BINDLESS)
fn slot_of(instance: u32) -> u32 {
    return 0u;
}

// How the material's maps lie on the mesh's coordinates.
@if(BINDLESS)
fn uv_transform_of(slot: u32) -> mat3x3<f32> {
    return pbr_bindings::material_array[material_indices[slot].material].uv_transform;
}

@if(!BINDLESS)
fn uv_transform_of(slot: u32) -> mat3x3<f32> {
    return pbr_bindings::material.uv_transform;
}

// What the material multiplies its colour map with.
@if(BINDLESS)
fn colour_factor_of(slot: u32) -> vec3<f32> {
    return pbr_bindings::material_array[material_indices[slot].material].base_color.rgb;
}

@if(!BINDLESS)
fn colour_factor_of(slot: u32) -> vec3<f32> {
    return pbr_bindings::material.base_color.rgb;
}

@if(BINDLESS)
fn relief_map(slot: u32, uv: vec2<f32>, ddx: vec2<f32>, ddy: vec2<f32>) -> f32 {
    let texture_id = material_indices[slot].emissive_texture;
    let sampler_id = material_indices[slot].emissive_sampler;
    return textureSampleGrad(
        bindless_textures_2d[texture_id],
        bindless_samplers_filtering[sampler_id],
        uv,
        ddx,
        ddy,
    ).r;
}

@if(!BINDLESS)
fn relief_map(slot: u32, uv: vec2<f32>, ddx: vec2<f32>, ddy: vec2<f32>) -> f32 {
    return textureSampleGrad(
        pbr_bindings::emissive_texture,
        pbr_bindings::emissive_sampler,
        uv,
        ddx,
        ddy,
    ).r;
}

@if(BINDLESS)
fn colour_map(slot: u32, uv: vec2<f32>, ddx: vec2<f32>, ddy: vec2<f32>) -> vec3<f32> {
    return textureSampleGrad(
        bindless_textures_2d[material_indices[slot].base_color_texture],
        bindless_samplers_filtering[material_indices[slot].base_color_sampler],
        uv,
        ddx,
        ddy,
    ).rgb;
}

@if(!BINDLESS)
fn colour_map(slot: u32, uv: vec2<f32>, ddx: vec2<f32>, ddy: vec2<f32>) -> vec3<f32> {
    return textureSampleGrad(
        pbr_bindings::base_color_texture,
        pbr_bindings::base_color_sampler,
        uv,
        ddx,
        ddy,
    ).rgb;
}

// Red is 0 where plants stand in a joint and 1 elsewhere, green is the roughness.
@if(BINDLESS)
fn plant_roughness_map(slot: u32, sheet: Sheet, uv: vec2<f32>) -> vec2<f32> {
    return textureSampleGrad(
        bindless_textures_2d[material_indices[slot].metallic_roughness_texture],
        bindless_samplers_filtering[material_indices[slot].metallic_roughness_sampler],
        uv,
        sheet.ddx,
        sheet.ddy,
    ).rg;
}

@if(!BINDLESS)
fn plant_roughness_map(slot: u32, sheet: Sheet, uv: vec2<f32>) -> vec2<f32> {
    return textureSampleGrad(
        pbr_bindings::metallic_roughness_texture,
        pbr_bindings::metallic_roughness_sampler,
        uv,
        sheet.ddx,
        sheet.ddy,
    ).rg;
}

@if(BINDLESS)
fn roughness_factor(slot: u32) -> f32 {
    return pbr_bindings::material_array[material_indices[slot].material].perceptual_roughness;
}

@if(!BINDLESS)
fn roughness_factor(slot: u32) -> f32 {
    return pbr_bindings::material.perceptual_roughness;
}

@if(VERTEX_TANGENTS && STANDARD_MATERIAL_NORMAL_MAP && BINDLESS)
fn normal_map(slot: u32, sheet: Sheet, uv: vec2<f32>) -> vec3<f32> {
    return textureSampleGrad(
        bindless_textures_2d[material_indices[slot].normal_map_texture],
        bindless_samplers_filtering[material_indices[slot].normal_map_sampler],
        uv,
        sheet.ddx,
        sheet.ddy,
    ).rgb;
}

@if(VERTEX_TANGENTS && STANDARD_MATERIAL_NORMAL_MAP && !BINDLESS)
fn normal_map(slot: u32, sheet: Sheet, uv: vec2<f32>) -> vec3<f32> {
    return textureSampleGrad(
        pbr_bindings::normal_map_texture,
        pbr_bindings::normal_map_sampler,
        uv,
        sheet.ddx,
        sheet.ddy,
    ).rgb;
}

// Where a pixel lies on the relief map, and how the map's two coordinates rise over the surface.
struct Sheet {
    uv: vec2<f32>,
    ddx: vec2<f32>,
    ddy: vec2<f32>,
    u_rise: vec3<f32>,
    v_rise: vec3<f32>,
}

// Takes derivatives, so it comes before any branch. Those of the place come from the pixel's depth
// in the view: the world's height is about 1600 m, and there a 32-bit number steps by an eighth of
// a millimetre.
fn sheet_of(slot: u32, in: VertexOutput) -> Sheet {
    let seen = position_ndc_to_view(frag_coord_to_ndc(in.position));
    let px = direction_view_to_world(dpdx(seen));
    let py = direction_view_to_world(dpdy(seen));
    let normal = normalize(in.world_normal);
    let uv = (uv_transform_of(slot) * vec3<f32>(in.uv, 1.0)).xy;
    let ux = dpdx(uv);
    let uy = dpdy(uv);
    // Mikkelsen's surface gradient: it needs no tangents, so no mirrored map can turn it round.
    let r1 = cross(py, normal);
    let r2 = cross(normal, px);
    let area = dot(px, r1);
    let share = select(1.0 / area, 0.0, abs(area) < 1.0e-12);
    let bias = exp2(view.mip_bias);
    return Sheet(
        uv,
        ux * bias,
        uy * bias,
        (r1 * ux.x + r2 * uy.x) * share,
        (r1 * ux.y + r2 * uy.y) * share,
    );
}

// The relief's height at one of its mips, whatever the pixel covers.
fn height_at_level(slot: u32, uv: vec2<f32>, level: f32) -> f32 {
    let texel = exp2(level) / SHEET_TEXELS;
    return relief_map(slot, uv, vec2<f32>(texel, 0.0), vec2<f32>(0.0, texel));
}

// ------------------------------------------------------------------------------------- the joints

// The form of the joints near a point of the map.
struct JointPoint {
    // How high the point lies over the slab's own face, in metres: 0 on the face, less in a joint.
    height: f32,
    // How a joint's rounded edge rises there along the world's axes, metres to a metre.
    slope: vec3<f32>,
    // 0 on a slab's face, 1 in a joint and on its edges.
    joint: f32,
    // The slab's face on the relief's scale, and which of the map's two axes lies across the joint.
    face: f32,
    across: vec2<f32>,
}

// How large the sheet lies here, against how it was made.
fn sheet_scale(sheet: Sheet) -> f32 {
    let repeats = length(cross(sheet.u_rise, sheet.v_rise));
    return 1.0 / (SHEET_M * sqrt(max(repeats, 1.0e-8)));
}

// How far a height of the relief lies under the slab's face, on the sheet as it was made. Leaning
// slabs and their grain count as the face.
fn under_face(face: f32, height: f32) -> f32 {
    let under = clamp((face - height) * HEIGHT_M, 0.0, FLOOR_M);
    return under * smoothstep(SUNK_FROM_M, SUNK_FULL_M, under);
}

// Two reads on a slab's face, seven near a joint.
fn joint_point(slot: u32, sheet: Sheet, uv: vec2<f32>) -> JointPoint {
    var point: JointPoint;
    point.face = height_at_level(slot, uv, FACE_LEVEL);
    let here = height_at_level(slot, uv, EDGE_LEVEL);
    point.joint = smoothstep(NEAR_FROM_M, NEAR_FULL_M, (point.face - here) * HEIGHT_M);
    if point.joint <= 0.0 {
        return point;
    }
    let reach = 0.5 * exp2(EDGE_LEVEL) / SHEET_TEXELS;
    let right = height_at_level(slot, uv + vec2<f32>(reach, 0.0), EDGE_LEVEL);
    let left = height_at_level(slot, uv - vec2<f32>(reach, 0.0), EDGE_LEVEL);
    let down = height_at_level(slot, uv + vec2<f32>(0.0, reach), EDGE_LEVEL);
    let up = height_at_level(slot, uv - vec2<f32>(0.0, reach), EDGE_LEVEL);
    // In the middle of a joint the slope is nothing, but both its sides rise.
    let bend = vec2<f32>(abs(right - here) + abs(left - here), abs(down - here) + abs(up - here))
        + 1.0e-4;
    point.across = bend / (bend.x + bend.y);
    let scale = sheet_scale(sheet);
    point.slope = (sheet.u_rise * (right - left) + sheet.v_rise * (down - up))
        * (HEIGHT_M * scale / (2.0 * reach));
    let fine = relief_map(slot, uv, sheet.ddx, sheet.ddy);
    point.height = -scale * under_face(point.face, fine);
    return point;
}

// The joints as one pixel walks through them.
struct Trench {
    // The slab's face on the relief's scale.
    face: f32,
    // What a depth on the sheet is multiplied with: the sheet's scale, plants and the fading.
    deeper: f32,
    // How large the sheet lies here.
    scale: f32,
}

fn sunk(slot: u32, sheet: Sheet, trench: Trench, uv: vec2<f32>) -> f32 {
    return under_face(trench.face, relief_map(slot, uv, sheet.ddx, sheet.ddy)) * trench.deeper;
}

// A way along the face in the map's coordinates.
fn on_the_map(sheet: Sheet, way: vec3<f32>) -> vec2<f32> {
    return vec2<f32>(dot(sheet.u_rise, way), dot(sheet.v_rise, way));
}

// Where the line of sight meets the stone: the map's coordinates, and the depth in metres. A slab's
// face is where the triangle is. At a flat angle the way along the face is held to `LONGEST_M`:
// there the joint is drawn less deep, and does not swim.
fn met_by_the_eye(
    slot: u32,
    sheet: Sheet,
    trench: Trench,
    normal: vec3<f32>,
    to_eye: vec3<f32>,
) -> vec3<f32> {
    let start = sunk(slot, sheet, trench, sheet.uv);
    if start <= FACE_M * trench.scale {
        return vec3<f32>(sheet.uv, 0.0);
    }
    let facing = max(dot(to_eye, normal), FLATTEST_COSINE);
    let floor_m = FLOOR_M * trench.deeper;
    let way = (normal * dot(to_eye, normal) - to_eye) * (floor_m / facing);
    let held = min(1.0, LONGEST_M * trench.scale / max(length(way), 1.0e-6));
    let slide = on_the_map(sheet, way) * held;

    // Held to sound numbers, whatever a driver makes of a broken normal.
    let steps = clamp(i32(mix(MOST_STEPS, FEWEST_STEPS, facing)), 1, i32(MOST_STEPS));
    let stride = 1.0 / f32(steps);
    var above = 0.0;
    var below = 1.0;
    for (var i = 1; i < steps; i++) {
        let t = f32(i) * stride;
        if sunk(slot, sheet, trench, sheet.uv + slide * t) <= t * floor_m {
            below = t;
            break;
        }
        above = t;
    }
    below = min(below, above + stride);
    for (var i = 0; i < HALVINGS; i++) {
        let t = 0.5 * (above + below);
        if sunk(slot, sheet, trench, sheet.uv + slide * t) <= t * floor_m {
            below = t;
        } else {
            above = t;
        }
    }
    let t = 0.5 * (above + below);
    return vec3<f32>(sheet.uv + slide * t, t * floor_m);
}

// How much of the sun reaches a place `depth` metres deep, 0 to 1. The first directional light is
// the sun; Home has no other.
fn sun_reaching(
    slot: u32,
    sheet: Sheet,
    trench: Trench,
    normal: vec3<f32>,
    uv: vec2<f32>,
    depth: f32,
) -> f32 {
    if depth <= FACE_M * trench.scale || lights.n_directional_lights == 0u {
        return 1.0;
    }
    let sun = lights.directional_lights[0].direction_to_light;
    let height = dot(sun, normal);
    if height <= 0.0 {
        return LEAST_SUN;
    }
    let way = (sun - normal * height) * (depth / height);
    // Past the longest way nothing is looked at: along a joint the sun shines in.
    let share = min(1.0, LONGEST_M * trench.scale / max(length(way), 1.0e-6));
    let slide = on_the_map(sheet, way) * share;
    let whole = SHADOW_FULL_M * trench.scale;
    var over = 0.0;
    for (var i = 1; i <= SUN_STEPS; i++) {
        // Closer steps at the start: the wall next to a place is what shades it.
        let part = f32(i) / f32(SUN_STEPS);
        let t = part * sqrt(part);
        let ray = depth * (1.0 - t * share);
        over = max(over, ray - sunk(slot, sheet, trench, uv + slide * t));
        if over >= whole {
            return LEAST_SUN;
        }
    }
    return mix(1.0, LEAST_SUN, smoothstep(SHADOW_FROM_M * trench.scale, whole, over));
}

// The share of the sky seen from the middle of a long joint, `depth` metres under the face.
fn sky_reaching(depth: f32, scale: f32) -> f32 {
    let steep = 2.0 * max(depth - OPEN_TO_M * scale, 0.0) / (JOINT_M * scale);
    return max(1.0 / sqrt(1.0 + steep * steep), LEAST_OPEN);
}

// The depth of a place of the map that counts for the shade between the walls.
fn shaded_depth(slot: u32, face: f32, uv: vec2<f32>) -> f32 {
    let under = (face - height_at_level(slot, uv, SHADE_LEVEL)) * HEIGHT_M - UNSHADED_M;
    return clamp(under, 0.0, FLOOR_M);
}

// The share of all light that is left at a depth between the walls.
fn left_between_the_walls(depth: f32) -> f32 {
    let soft = depth * depth / (depth + SOFT_START_M);
    let bottom = smoothstep(DARK_FROM_M, DARK_AT_M, depth);
    return max(exp(-soft / SHADE_STEP_M), LEAST_BETWEEN) * mix(1.0, LEAST_AT_THE_BOTTOM, bottom);
}

// The colour of the slabs around a place of the map, with the grain that is painted at the place.
fn slab_colour(slot: u32, uv: vec2<f32>, painted: vec3<f32>) -> vec3<f32> {
    let grain = painted / max(colour_at_level(slot, uv, GRAIN_LEVEL), vec3<f32>(1.0e-3));
    return colour_at_level(slot, uv, SLAB_COLOUR_LEVEL) * clamp(grain, LEAST_GRAIN, MOST_GRAIN);
}

fn colour_at_level(slot: u32, uv: vec2<f32>, level: f32) -> vec3<f32> {
    let texel = exp2(level) / SHEET_TEXELS;
    return colour_map(slot, uv, vec2<f32>(texel, 0.0), vec2<f32>(0.0, texel));
}

// The share of the joints that is drawn at a way from the eye.
fn joints_at(metres: f32) -> f32 {
    return 1.0 - smoothstep(WHOLE_TO_M, GONE_AT_M, metres);
}

fn shown(width_px: f32, gone_px: f32, whole_px: f32) -> f32 {
    return saturate((width_px - gone_px) / (whole_px - gone_px));
}

// What one pixel shows of a joint.
struct Carving {
    // The map's coordinates of the stone the line of sight meets.
    uv: vec2<f32>,
    // Its depth under the face in metres, as it is drawn, and how large the sheet lies here.
    depth: f32,
    scale: f32,
    // The share of the joint's depth, and of its rounded edge, that is drawn.
    deep: f32,
    edge: f32,
    // How many times steeper than their maps the walls are.
    steeper: f32,
    // What reaches the place of the sun and of the sky.
    sun: f32,
    sky: f32,
    // The share of all light that is left between the walls.
    left: f32,
    // The share of the slabs' own colour in the place of the painted one.
    slab: f32,
    // The share of the surface that is stone and no plant.
    bare: f32,
    // How the rounded edge rises, along the world's axes.
    slope: vec3<f32>,
}

// The joint at a pixel. `kept` is the share of the laid stone where rock is mixed over it. `normal`
// is the mesh's, on the side the eye is on.
fn carve(slot: u32, sheet: Sheet, normal: vec3<f32>, to_eye: vec3<f32>, kept: f32) -> Carving {
    var carving: Carving;
    carving.uv = sheet.uv;
    carving.steeper = 1.0;
    carving.sun = 1.0;
    carving.sky = 1.0;
    carving.left = 1.0;
    carving.bare = 1.0;
    // How far each of the map's coordinates moves in a pixel.
    let pixel = vec2<f32>(
        length(vec2<f32>(sheet.ddx.x, sheet.ddy.x)),
        length(vec2<f32>(sheet.ddx.y, sheet.ddy.y)),
    );
    let widest_px = SHOULDER_M / SHEET_M / max(min(pixel.x, pixel.y), 1.0e-9);
    if kept <= 0.0 || widest_px <= EDGE_GONE_PX {
        return carving;
    }
    let point = joint_point(slot, sheet, sheet.uv);
    if point.joint <= 0.0 {
        return carving;
    }
    // Measured across the joint: one that runs along the line of sight stays wide at a flat angle.
    let sheet_px = 1.0 / max(dot(point.across, pixel) * SHEET_M, 1.0e-9);
    let here = kept * point.joint;
    carving.scale = sheet_scale(sheet);
    carving.slope = point.slope;
    carving.edge = here * shown(SHOULDER_M * sheet_px, EDGE_GONE_PX, EDGE_WHOLE_PX);
    carving.deep = here * shown(JOINT_M * sheet_px, DEPTH_GONE_PX, DEPTH_WHOLE_PX);
    if carving.deep <= 0.0 {
        return carving;
    }
    let bare = plant_roughness_map(slot, sheet, sheet.uv).r;
    let strength = mix(PLANTED_DEPTH, 1.0, bare);
    let trench = Trench(point.face, carving.scale * strength * carving.deep, carving.scale);
    let met = met_by_the_eye(slot, sheet, trench, normal, to_eye);
    carving.uv = met.xy;
    carving.depth = met.z;
    carving.steeper = mix(1.0, strength, carving.deep);
    carving.sun = sun_reaching(slot, sheet, trench, normal, met.xy, met.z);
    // Plants fill their joint up to the light, and their dark green is their own, no shade.
    carving.sky = mix(1.0, sky_reaching(met.z, carving.scale), bare);
    let under = shaded_depth(slot, point.face, met.xy);
    let between = carving.deep * bare;
    carving.left = mix(1.0, left_between_the_walls(under * strength), between);
    carving.slab = smoothstep(PAINTED_TO_M, SLAB_FROM_M, under) * between;
    carving.bare = mix(1.0, bare, carving.deep);
    return carving;
}

// ------------------------------------------------------------------------------------ the surface

@if(VERTEX_COLORS)
fn vertex_tint(in: VertexOutput) -> vec3<f32> {
    return in.color.rgb;
}

@if(!VERTEX_COLORS)
fn vertex_tint(in: VertexOutput) -> vec3<f32> {
    return vec3<f32>(1.0);
}

// The normal map's normal at the place the eye meets, as Bevy maps it.
@if(VERTEX_TANGENTS && STANDARD_MATERIAL_NORMAL_MAP)
fn normal_there(
    pbr_input: PbrInput,
    slot: u32,
    sheet: Sheet,
    uv: vec2<f32>,
    in: VertexOutput,
    is_front: bool,
) -> vec3<f32> {
    let flags = pbr_input.material.flags;
    let double_sided = (flags & STANDARD_MATERIAL_FLAGS_DOUBLE_SIDED_BIT) != 0u;
    let front = winding_corrected_front_facing(pbr_input.flags, is_front);
    let normal = prepare_world_normal(in.world_normal, double_sided, front);
    let tbn = calculate_tbn_mikktspace(normal, in.world_tangent);
    return apply_normal_mapping(flags, tbn, double_sided, front, normal_map(slot, sheet, uv));
}

@if(!(VERTEX_TANGENTS && STANDARD_MATERIAL_NORMAL_MAP))
fn normal_there(
    pbr_input: PbrInput,
    slot: u32,
    sheet: Sheet,
    uv: vec2<f32>,
    in: VertexOutput,
    is_front: bool,
) -> vec3<f32> {
    return pbr_input.N;
}

// The slope of the rounded edge that the normal map's own `slope` lacks. The map has part of the
// edge already, and that part is taken off, so nothing is counted twice.
fn edge_slope(carving: Carving, slope: vec3<f32>) -> vec3<f32> {
    let steep = length(carving.slope);
    if carving.edge <= 0.0 || steep < 1.0e-4 {
        return vec3<f32>(0.0);
    }
    let wanted = min(steep * EDGE_GAIN, EDGE_STEEPEST);
    let outward = carving.slope / steep;
    return outward * max(wanted - max(dot(slope, outward), 0.0), 0.0) * carving.edge;
}

// The finished surface with the joint in it. Bevy has read the maps at the unshifted place; where
// the line of sight went on, they are read again there.
fn carved(
    pbr_input: PbrInput,
    slot: u32,
    sheet: Sheet,
    carving: Carving,
    normal: vec3<f32>,
    in: VertexOutput,
    is_front: bool,
) -> PbrInput {
    if max(carving.deep, carving.edge) <= 0.0 {
        return pbr_input;
    }
    var out = pbr_input;
    var colour = out.material.base_color.rgb;
    if carving.depth > 0.0 {
        var stone = colour_map(slot, carving.uv, sheet.ddx, sheet.ddy);
        if carving.slab > 0.0 {
            stone = mix(stone, slab_colour(slot, carving.uv, stone), carving.slab);
        }
        colour = vertex_tint(in) * colour_factor_of(slot) * stone;
        out.material.perceptual_roughness =
            roughness_factor(slot) * plant_roughness_map(slot, sheet, carving.uv).g;
        let there = normal_there(pbr_input, slot, sheet, carving.uv, in, is_front);
        out.N = normalize(mix(out.N, there, carving.deep));
    }
    if carving.deep > 0.0 {
        // The sky's share dims the stone itself, so that lamps are dimmed with it, and is given
        // back to the sun, whose own shadow is known. A sun without shadows gets no such factor,
        // and is dimmed like the sky.
        colour *= carving.sky * carving.left;
        // The walls hide the sky's reflection still more: left as it is, it turns the dark grey.
        out.material.reflectance *= carving.sky * carving.left;
        out.directional_shadow_factor *= carving.sun / carving.sky;
    }
    let steep = min(length(carving.slope) * EDGE_GAIN / EDGE_STEEPEST, 1.0);
    let worn = carving.edge * carving.left * carving.bare * steep;
    colour *= mix(vec3<f32>(1.0), WORN_EDGE, worn);
    out.material.reflectance *= mix(1.0, WORN_EDGE_GLOSS, worn);
    out.material.base_color = vec4<f32>(colour, out.material.base_color.a);

    let upright = dot(out.N, normal);
    if upright <= 0.05 {
        return out;
    }
    let in_joint = smoothstep(0.0, SUNK_FULL_M * carving.scale, carving.depth);
    let mapped = normal - out.N / upright;
    let rounded = mapped + edge_slope(carving, mapped);
    var slope = mix(rounded, mapped * carving.steeper, in_joint);
    slope *= min(1.0, WALL_STEEPEST / max(length(slope), 1.0e-5));
    out.N = normalize(normal - slope);
    return out;
}

// The surface with the joint at its pixel. `kept` is the share of the laid stone where rock is
// mixed over it.
fn jointed(
    pbr_input: PbrInput,
    in: VertexOutput,
    instance: u32,
    kept: f32,
    is_front: bool,
) -> PbrInput {
    let slot = slot_of(instance);
    let sheet = sheet_of(slot, in);
    let way = view.world_position.xyz - in.world_position.xyz;
    let to_eye = normalize(way);
    let authored = normalize(in.world_normal);
    let seen = select(-authored, authored, dot(to_eye, authored) >= 0.0);
    let carving = carve(slot, sheet, seen, to_eye, kept * joints_at(length(way)));
    return carved(pbr_input, slot, sheet, carving, seen, in, is_front);
}
