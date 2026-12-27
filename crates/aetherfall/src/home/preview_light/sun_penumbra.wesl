
// The edges of the sun's shadows in live Home's own light, as wide as the real sun makes them.
//
// `sun_penumbra.rs` appends this text to Bevy's `bevy_pbr/render/shadows.wesl`, whose own
// `sample_directional_cascade` it renames to `sample_cascade_at_fixed_width` and whose
// `fetch_directional_shadow` to `fetch_one_lights_shadow`. Before it it writes the constants
// TODAYS_CASCADES, SHADOW_REACH_M, FARTHEST_FIRST_BOUND_M and PEOPLE_MAPS, and `suns.wesl`.
//
// 1. What throws a shadow from less than NEAR_THROW_M off is drawn by Bevy's own filter, in full
//    detail. The map holds only the topmost thrower, so under a far one the shade of the near is
//    taken from the open places beside it: something wide keeps its shadow through the whole soft
//    edge, a thin rail's grows faint on the dark half.
// 2. For the rest the shader looks round the point for the thrower and its distance along the
//    sun's ray. That gives the width of the edge in metres, the same in every cascade.
// 3. An edge wider than Bevy's filter is filtered over the sun's disc at just that width, in the
//    cascade whose texels are fine enough for it.
// 4. Bevy's filter is left alone where nobody sees the difference: in open sun with no far thrower
//    in sight, on an edge hardly wider than a pixel, and far from the eye on leaves that let light
//    through, which the plants have in the finest gardens only. The player can choose it for all
//    such leaves, near ones too (`leaf_shadow_softness`).
// 5. Where Bevy's filter sees past the far throwers, the near ones are its own to draw: a point it
//    then finds dark is dark to within a thousandth of the sun, and else no tap asks for them.
//
// The looks are the same for every pixel, and the number of taps changes only with the edge's width
// in pixels, so nothing here can show as grain. Lengths "across" are in the plane square to the sun's rays.

/// The sun's disc as seen from the ground: 0.53 degrees across.
const EDGE_M_PER_THROW_M: f32 = 0.0093;
/// The edge is as wide as the sun makes it up to this width, reached 130 m behind the thrower.
const WIDEST_EDGE_M: f32 = 1.2;
/// Up to NEAR_THROW_M a thrower is near. From FAR_THROW_M on an edge is at least as
/// wide as with a first cascade of 90 m.
const NEAR_THROW_M: f32 = 3.0;
const FAR_THROW_M: f32 = 10.0;

/// The width of the sun's disc whose edge is the most like that of Bevy's Gaussian filter
/// (Castano 13): nowhere more than 0.03 of the full light apart.
const ENGINE_FILTER_TEXELS: f32 = 4.4;
/// The share of that width up to which Bevy's filter draws the edge alone.
const ENGINE_FILTER_ALONE: f32 = 0.8;

const LOOKS: u32 = 48u;
/// A thrower is noticed up to this many times as far aside as its edge reaches. Below 1.3 the
/// looks miss it at the edge's rim; far above, a higher thrower further aside widens the edge.
const LOOK_ASIDE: f32 = 1.6;

/// In open sun two rings of looks come first, one as far aside as the looks go and one half as far.
/// They meet every wall; a thin rail only now and then.
const RING_LOOKS: u32 = 8u;
const TURN_IN_RING: mat2x2<f32> = mat2x2<f32>(0.7071068, 0.7071068, -0.7071068, 0.7071068);
/// The inner ring looks between the directions of the outer one.
const HALF_TURN_IN_RING: mat2x2<f32> = mat2x2<f32>(0.9238795, 0.3826834, -0.3826834, 0.9238795);
/// Bevy's filter gives more light than this where all it reads is lit.
const FULLY_LIT: f32 = 0.999;

/// Fewer taps show as stripes along the edge.
const TAPS_PER_PIXEL: f32 = 2.0;
const FEWEST_TAPS: u32 = 16u;
const MOST_TAPS: u32 = 64u;
/// An edge up to the first width in pixels of the picture is Bevy's alone, from the second on ours.
const ENGINE_EDGE_PIXELS: f32 = 1.5;
const SUNS_EDGE_PIXELS: f32 = 2.5;
/// In a wider disc the taps lie too far apart on the map: the next cascade takes over.
const WIDEST_DISC_TEXELS: f32 = 32.0;
const NEXT_CASCADE_FROM_TEXELS: f32 = 24.0;
/// The least cosine between the surface and the sun at which its slope is followed in full.
const GRAZING_COS: f32 = 0.2;

/// From the first distance to the second a leaf goes over to Bevy's own edge.
@if(STANDARD_MATERIAL_DIFFUSE_TRANSMISSION)
const LEAF_SUNS_EDGE_M: f32 = 50.0;
@if(STANDARD_MATERIAL_DIFFUSE_TRANSMISSION)
const LEAF_ENGINE_EDGE_M: f32 = 60.0;

/// The golden angle, by which each look and tap is turned from the one before.
const GOLDEN_TURN: mat2x2<f32> = mat2x2<f32>(-0.7373688, 0.6754903, -0.6754903, -0.7373688);

/// One cascade's shadow map round a surface point.
struct SunMap {
    layer: i32,
    texel_m: f32,
    size: vec2<f32>,
    /// The point's place on the map and its depth, which grows toward the sun.
    uv: vec2<f32>,
    depth: f32,
    depth_per_m: f32,
    /// How far the surface rises toward the sun for each metre across.
    slope: vec2<f32>,
    cos_to_sun: f32,
    /// How far over the surface a tap looks, so that the surface's own texels do not shade it. Never
    /// past the near throwers, or more light would pass all throwers than passes the far ones.
    clearance_m: f32,
    holds_the_point: bool,
}

fn is_todays_sun(light_id: u32) -> bool {
    let light = &view_bindings::lights.directional_lights[light_id];
    return (*light).num_cascades == TODAYS_CASCADES
        && abs((*light).cascades[TODAYS_CASCADES - 1u].far_bound - SHADOW_REACH_M) < 1.0;
}

fn sun_map(
    light_id: u32,
    cascade_index: u32,
    point: vec4<f32>,
    surface_normal: vec3<f32>,
) -> SunMap {
    let light = &view_bindings::lights.directional_lights[light_id];
    let cascade = &(*light).cascades[cascade_index];
    let clip_from_world = (*cascade).clip_from_world;
    let local = world_to_directional_light_local(light_id, cascade_index, point);
    let size = vec2<f32>(textureDimensions(view_bindings::directional_shadow_textures));
    let depth_per_m = length(vec3(clip_from_world[0].z, clip_from_world[1].z, clip_from_world[2].z));

    let half_extent_m = 0.5 * (*cascade).texel_size * size;
    let sunward_normal = (clip_from_world * vec4(surface_normal, 0.0)).xyz
        * vec3(half_extent_m, 1.0 / depth_per_m);

    var map: SunMap;
    map.layer = i32((*light).depth_texture_base_index + cascade_index);
    map.texel_m = (*cascade).texel_size;
    map.size = size;
    map.uv = local.xy;
    map.depth = local.z;
    map.depth_per_m = depth_per_m;
    map.cos_to_sun = sunward_normal.z;
    let followed_cos = max(sunward_normal.z, GRAZING_COS);
    map.slope = -sunward_normal.xy / followed_cos;
    map.clearance_m =
        min((*light).shadow_normal_bias * (*cascade).texel_size / followed_cos, NEAR_THROW_M);
    map.holds_the_point = local.w != 0.0;
    return map;
}

fn uv_across(map: SunMap, across_m: vec2<f32>) -> vec2<f32> {
    return map.uv + across_m * vec2(1.0, -1.0) / (map.texel_m * map.size);
}

/// How far toward the sun the map holds something over the surface; about 0 where it is the surface.
fn thrower_distance_m(map: SunMap, across_m: vec2<f32>) -> f32 {
    let texel = vec2<i32>(uv_across(map, across_m) * map.size);
    let held = clamp(texel, vec2<i32>(0), vec2<i32>(map.size) - 1);
    let depth = textureLoad(view_bindings::directional_shadow_textures, held, map.layer, 0);
    return (depth - map.depth) / map.depth_per_m - dot(map.slope, across_m);
}

/// The width of an edge that Bevy's filter draws in this cascade.
fn engine_width_m(light_id: u32, cascade_index: u32) -> f32 {
    return ENGINE_FILTER_TEXELS
        * view_bindings::lights.directional_lights[light_id].cascades[cascade_index].texel_size;
}

/// How much of the next cascade Bevy mixes into the one that ends at `bound_m`.
fn share_of_next_cascade(light_id: u32, bound_m: f32, eye_distance_m: f32) -> f32 {
    let overlap = view_bindings::lights.directional_lights[light_id].cascades_overlap_proportion;
    return saturate((eye_distance_m / bound_m - 1.0 + overlap) / overlap);
}

/// How steep an edge is, one over its width, at this distance from the eye with a first cascade of
/// 90 m. Where Bevy mixes two cascades their steepnesses mix, not their widths. All cascades of one
/// sun have the same ratio of texel to far bound.
fn steepness_with_the_farthest_bound(light_id: u32, eye_distance_m: f32) -> f32 {
    let light = &view_bindings::lights.directional_lights[light_id];
    let reach_m = (*light).cascades[TODAYS_CASCADES - 1u].far_bound;
    let ratio = pow(reach_m / FARTHEST_FIRST_BOUND_M, 1.0 / f32(TODAYS_CASCADES - 1u));
    let step = max(ceil(log(eye_distance_m / FARTHEST_FIRST_BOUND_M) / log(ratio)), 0.0);
    let bound_m = FARTHEST_FIRST_BOUND_M * pow(ratio, step);
    let next_bound_m = min(bound_m * ratio, reach_m);
    let next_share = share_of_next_cascade(light_id, bound_m, eye_distance_m);
    return mix(1.0 / bound_m, 1.0 / next_bound_m, next_share)
        * reach_m / engine_width_m(light_id, TODAYS_CASCADES - 1u);
}

/// The width a far-thrown edge needs in this cascade to be, once Bevy has mixed in the next one, no
/// narrower than with a first cascade of 90 m. 0 where Bevy's own filter does it, so at 90 m always;
/// the hundredth is for Bevy's rounding of the texels.
fn least_far_edge_m(light_id: u32, cascade_index: u32, eye_distance_m: f32) -> f32 {
    let bound_m =
        view_bindings::lights.directional_lights[light_id].cascades[cascade_index].far_bound;
    let next_index = min(cascade_index + 1u, TODAYS_CASCADES - 1u);
    let steepness = steepness_with_the_farthest_bound(light_id, eye_distance_m);
    let next_steepness = min(steepness, 1.0 / engine_width_m(light_id, next_index));
    let share = max(1.0 - share_of_next_cascade(light_id, bound_m, eye_distance_m), 0.001);
    let width_m = share / (steepness - (1.0 - share) * next_steepness);
    return select(0.0, width_m, width_m > 1.01 * engine_width_m(light_id, cascade_index));
}

fn edge_width_m(distance_m: f32, least_m: f32) -> f32 {
    let suns = min(distance_m * EDGE_M_PER_THROW_M, WIDEST_EDGE_M);
    return max(suns, least_m * smoothstep(NEAR_THROW_M, FAR_THROW_M, distance_m));
}

/// Whether one of two rings of looks round the point meets a far thrower.
fn far_thrower_in_sight(map: SunMap, farthest_look_m: f32) -> bool {
    var look_m = vec2(farthest_look_m, 0.0);
    for (var look = 0u; look < RING_LOOKS; look += 1u) {
        let inner_look_m = 0.5 * HALF_TURN_IN_RING * look_m;
        if (thrower_distance_m(map, look_m) > NEAR_THROW_M
            || thrower_distance_m(map, inner_look_m) > NEAR_THROW_M) {
            return true;
        }
        look_m = TURN_IN_RING * look_m;
    }
    return false;
}

/// The width of the shadow's edge at the point: the mean over the far throwers in sight, each
/// counting less the further it lies aside of its own edge. `narrowest_m` where there is none.
///
/// The looks spiral out from one texel, each the same factor further than the one before, so a low
/// thrower close by and a tower far aside are both met by several.
fn sought_edge_width_m(
    map: SunMap,
    farthest_look_m: f32,
    least_m: f32,
    narrowest_m: f32,
) -> f32 {
    let growth = pow(farthest_look_m / map.texel_m, 1.0 / f32(LOOKS - 1u));
    var look_m = vec2(map.texel_m, 0.0);
    var weighted_width_m = 0.0;
    var weights = 0.0;
    for (var look = 0u; look < LOOKS; look += 1u) {
        let distance_m = thrower_distance_m(map, look_m);
        if (distance_m > NEAR_THROW_M) {
            let width_m = max(edge_width_m(distance_m, least_m), narrowest_m);
            let aside = length(look_m) / (0.5 * LOOK_ASIDE * width_m);
            let weight = saturate(1.0 - aside * aside);
            weighted_width_m += weight * width_m;
            weights += weight;
        }
        look_m = GOLDEN_TURN * look_m * growth;
    }
    if (weights == 0.0) {
        return narrowest_m;
    }
    return weighted_width_m / weights;
}

/// The width of an edge on the surface it falls on, which it crosses at a slant: its longest, but
/// where the sun all but grazes.
fn width_on_the_surface_m(map: SunMap, width_m: f32) -> f32 {
    return width_m / max(map.cos_to_sun, GRAZING_COS);
}

/// How many pixels of the picture a length takes at this distance from the eye, seen square on.
fn pixels_along(length_m: f32, eye_distance_m: f32) -> f32 {
    let view = &view_bindings::view;
    return 0.5 * (*view).viewport.w * (*view).clip_from_view[1].y * length_m / eye_distance_m;
}

/// The share of our edge where the eye is this far off; the rest is Bevy's.
@if(STANDARD_MATERIAL_DIFFUSE_TRANSMISSION)
fn share_by_distance(eye_distance_m: f32) -> f32 {
    return 1.0 - smoothstep(LEAF_SUNS_EDGE_M, LEAF_ENGINE_EDGE_M, eye_distance_m);
}
@if(!STANDARD_MATERIAL_DIFFUSE_TRANSMISSION)
fn share_by_distance(eye_distance_m: f32) -> f32 {
    return 1.0;
}

/// What a disc laid along the surface round the point sees of the sun.
struct DiscLight {
    past_far_throwers: f32,
    /// The share of that light which near throwers let through, where the taps nearest to the point
    /// count most. 0 where nobody asked.
    share_past_near: f32,
}

fn light_over_disc(map: SunMap, width_m: f32, taps: u32, asks_for_near: bool) -> DiscLight {
    var direction = vec2(1.0, 0.0);
    var past_far = 0.0;
    var weighted_past_far = 0.0;
    var weighted_past_all = 0.0;
    for (var tap = 0u; tap < taps; tap += 1u) {
        let across_m = direction * 0.5 * width_m * sqrt((f32(tap) + 0.5) / f32(taps));
        let uv = uv_across(map, across_m);
        let surface_m = dot(map.slope, across_m);
        let light_past_far = package::render::shadow_sampling::sample_shadow_map_hardware(
            uv,
            map.depth + (surface_m + NEAR_THROW_M) * map.depth_per_m,
            map.layer,
        );
        past_far += light_past_far;
        if (asks_for_near) {
            let light_past_all = package::render::shadow_sampling::sample_shadow_map_hardware(
                uv,
                map.depth + (surface_m + map.clearance_m) * map.depth_per_m,
                map.layer,
            );
            // One over the square of the tap's distance.
            let nearness = 1.0 / (f32(tap) + 0.5);
            weighted_past_far += nearness * light_past_far;
            weighted_past_all += nearness * light_past_all;
        }
        direction = GOLDEN_TURN * direction;
    }
    return DiscLight(
        past_far / f32(taps),
        weighted_past_all / max(weighted_past_far, 0.0001),
    );
}

/// The light through an edge `width_m` wide. Both cascades filter at that same width. The coarser
/// texels of the next one miss near throwers that hardly stand out of the surface.
fn light_through_far_edge(
    light_id: u32,
    cascade_index: u32,
    map: SunMap,
    point: vec4<f32>,
    surface_normal: vec3<f32>,
    width_m: f32,
    taps: u32,
    asks_for_near: bool,
) -> DiscLight {
    let next_share = smoothstep(NEXT_CASCADE_FROM_TEXELS, WIDEST_DISC_TEXELS, width_m / map.texel_m);
    if (next_share == 0.0 || cascade_index + 1u >= TODAYS_CASCADES) {
        return light_over_disc(map, width_m, taps, asks_for_near);
    }
    let next_map = sun_map(light_id, cascade_index + 1u, point, surface_normal);
    if (!next_map.holds_the_point) {
        return light_over_disc(map, width_m, taps, asks_for_near);
    }
    let next_light = light_over_disc(next_map, width_m, taps, asks_for_near);
    if (next_share == 1.0) {
        return next_light;
    }
    let light = light_over_disc(map, width_m, taps, asks_for_near);
    return DiscLight(
        mix(light.past_far_throwers, next_light.past_far_throwers, next_share),
        mix(light.share_past_near, next_light.share_past_near, next_share),
    );
}

/// How much of what Bevy's filter reads round the point lies free of far throwers.
fn sight_past_far_throwers(map: SunMap, frag_coord_xy: vec2<f32>) -> f32 {
    return package::render::shadow_sampling::sample_shadow_map(
        map.uv,
        map.depth + NEAR_THROW_M * map.depth_per_m,
        map.layer,
        frag_coord_xy,
        map.texel_m,
    );
}

/// The light past far and near throwers. Where Bevy's filter sees past the far ones it finds the near
/// ones in full detail, else the disc's taps beside the far ones tell of them.
fn light_past_near_throwers(disc: DiscLight, engine_light: f32, sight_past_far: f32) -> f32 {
    return disc.past_far_throwers
        * (engine_light + (1.0 - sight_past_far) * disc.share_past_near);
}

fn distance_from_eye_m(world_position: vec4<f32>) -> f32 {
    let view_from_world = view_bindings::view.view_from_world;
    return -dot(
        vec4(view_from_world[0].z, view_from_world[1].z, view_from_world[2].z, view_from_world[3].z),
        world_position,
    );
}

fn sample_soft_cascade(
    light_id: u32,
    cascade_index: u32,
    frag_position: vec4<f32>,
    surface_normal: vec3<f32>,
    frag_coord_xy: vec2<f32>,
) -> f32 {
    let engine_light = sample_cascade_at_fixed_width(
        light_id,
        cascade_index,
        frag_position,
        surface_normal,
        frag_coord_xy,
    );
    if (!is_todays_sun(light_id)) {
        return engine_light;
    }

    let own_width_m = engine_width_m(light_id, cascade_index);
    let eye_distance_m = max(distance_from_eye_m(frag_position), 0.01);
    let share_here = share_by_distance(eye_distance_m);
    if (share_here == 0.0) {
        return engine_light;
    }
    let least_m = least_far_edge_m(light_id, cascade_index, eye_distance_m);
    // In the far cascades Bevy's filter is wider than any edge can be.
    if (own_width_m > max(WIDEST_EDGE_M, least_m)) {
        return engine_light;
    }

    // Bevy's own offsets against a surface that shades itself. Both cascades of an edge take the same
    // point: with an offset of its own each would draw the edge at another place.
    let light = &view_bindings::lights.directional_lights[light_id];
    let normal_offset = (*light).shadow_normal_bias
        * (*light).cascades[cascade_index].texel_size * surface_normal;
    let depth_offset = (*light).shadow_depth_bias * (*light).direction_to_light;
    let point = vec4(frag_position.xyz + normal_offset + depth_offset, frag_position.w);
    let map = sun_map(light_id, cascade_index, point, surface_normal);
    if (!map.holds_the_point || map.cos_to_sun <= 0.0) {
        return engine_light;
    }

    let farthest_look_m = 0.5 * LOOK_ASIDE * max(WIDEST_EDGE_M, least_m);
    if (engine_light > FULLY_LIT && !far_thrower_in_sight(map, farthest_look_m)) {
        return engine_light;
    }
    let sight_past_far = sight_past_far_throwers(map, frag_coord_xy);
    let asks_for_near = sight_past_far <= FULLY_LIT;
    if (engine_light == 0.0 && !asks_for_near) {
        return 0.0;
    }
    let narrowest_m = ENGINE_FILTER_ALONE * own_width_m;
    let width_m = sought_edge_width_m(map, farthest_look_m, least_m, narrowest_m);
    let width_pixels = pixels_along(width_on_the_surface_m(map, width_m), eye_distance_m);
    let share = share_here
        * smoothstep(narrowest_m, own_width_m, width_m)
        * smoothstep(ENGINE_EDGE_PIXELS, SUNS_EDGE_PIXELS, width_pixels);
    if (share == 0.0) {
        return engine_light;
    }
    let disc = light_through_far_edge(
        light_id,
        cascade_index,
        map,
        point,
        surface_normal,
        width_m,
        clamp(u32(TAPS_PER_PIXEL * width_pixels), FEWEST_TAPS, MOST_TAPS),
        asks_for_near,
    );
    return mix(engine_light, light_past_near_throwers(disc, engine_light, sight_past_far), share);
}

/// The share of the sun that a plant's own crown lets through to this point. Only the plants' shader
/// sets it (`garden_motion.wesl`), and to less than 1 on a tree that throws no shadow.
var<private> plant_own_shade: f32 = 1.0;

fn set_plant_own_shade(shade: f32) {
    plant_own_shade = shade;
}

/// The normal by which the plant at this point is lit, and that of its surface, which Bevy hands to
/// the shadows, turned round for the light through a leaf. Both 0 where nothing sets them: on all
/// but the plants (`garden_motion.wesl`).
var<private> plant_lit_normal: vec3<f32> = vec3<f32>(0.0);
var<private> plant_surface_normal: vec3<f32> = vec3<f32>(0.0);

/// What the map has said of a leaf at this point, in an even and an odd cascade: Bevy mixes two
/// that follow each other. `asked_of` tells of which.
const NOT_ASKED: u32 = 0xffffffffu;
var<private> asked_of: vec2<u32> = vec2<u32>(NOT_ASKED);
var<private> sun_on_the_leaf: vec2<f32> = vec2<f32>(0.0);

fn set_plant_normals(lit: vec3<f32>, surface: vec3<f32>) {
    plant_lit_normal = lit;
    plant_surface_normal = surface;
    asked_of = vec2<u32>(NOT_ASKED);
}

/// Below a half a leaf takes Bevy's own narrow edge, which costs far less than the wide one: a leaf's
/// pixels are many and small (`art/gardens/leaf_shadows.rs`).
var<private> leaf_shadow_softness: f32 = 0.0;

fn set_leaf_shadow_softness(softness: f32) {
    leaf_shadow_softness = softness;
}

/// Whether this side of a leaf is turned away from the sun: Bevy multiplies what the map says there by
/// 0, as long as no plant has a clear coat, whose normal is its own.
/// `tests::is_turned_from_the_sun` is its twin.
fn is_turned_from_the_sun(light_id: u32, surface_normal: vec3<f32>) -> bool {
    let to_sun = view_bindings::lights.directional_lights[light_id].direction_to_light;
    let side = sign(dot(plant_surface_normal, surface_normal));
    return side * dot(plant_lit_normal, to_sun) < 0.0;
}

/// The sun on the side of the leaf that is turned to it, asked once and given for both sides: on the
/// other Bevy multiplies it by 0. To leave out just the turned side would save little. The card
/// draws pixels in groups, and where some of a group ask for the front and some for the light
/// through the leaf, all of them wait for both. A plant's leaves have no thickness, so both sides
/// lie at the same place.
@if(STANDARD_MATERIAL_DIFFUSE_TRANSMISSION)
fn sun_on_either_side(
    light_id: u32,
    cascade_index: u32,
    frag_position: vec4<f32>,
    surface_normal: vec3<f32>,
    frag_coord_xy: vec2<f32>,
) -> f32 {
    let place = cascade_index % 2u;
    let question = light_id * MOST_CASCADES + cascade_index;
    if (asked_of[place] != question) {
        let turned = is_turned_from_the_sun(light_id, surface_normal);
        let sunny_side = select(surface_normal, -surface_normal, turned);
        if (leaf_shadow_softness < 0.5) {
            sun_on_the_leaf[place] = sample_cascade_at_fixed_width(
                light_id, cascade_index, frag_position, sunny_side, frag_coord_xy);
        } else {
            sun_on_the_leaf[place] = sample_soft_cascade(
                light_id, cascade_index, frag_position, sunny_side, frag_coord_xy);
        }
        asked_of[place] = question;
    }
    return sun_on_the_leaf[place];
}
/// At least as many as a light of Bevy's has, `MAX_CASCADES_PER_LIGHT`.
@if(STANDARD_MATERIAL_DIFFUSE_TRANSMISSION)
const MOST_CASCADES: u32 = 16u;

/// What Bevy asks for the sun's light at a point, on a surface and through a leaf alike.
fn sample_directional_cascade(
    light_id: u32,
    cascade_index: u32,
    frag_position: vec4<f32>,
    surface_normal: vec3<f32>,
    frag_coord_xy: vec2<f32>,
) -> f32 {
    if (plant_own_shade <= 0.0) {
        return 0.0;
    }
@if(STANDARD_MATERIAL_DIFFUSE_TRANSMISSION) {
    if (any(plant_surface_normal != vec3<f32>(0.0))) {
        return plant_own_shade
            * sun_on_either_side(light_id, cascade_index, frag_position, surface_normal, frag_coord_xy);
    }
}
    if (is_turned_from_the_sun(light_id, surface_normal)) {
        return 0.0;
    }
    return plant_own_shade
        * sample_soft_cascade(light_id, cascade_index, frag_position, surface_normal, frag_coord_xy);
}

// The people's shadow. Beside the sun Home has a second light without brightness, turned as the sun,
// whose two maps hold only people and dogs (`home/people_shadow.rs`). What it says is multiplied
// into the sun's light, recorded or live, here and nowhere else.

/// Over this last share of its reach the people's shadow fades out.
const PEOPLE_FADE_SHARE: f32 = 0.1;

/// Whether this light holds somebody's shadow for this picture. The game flags the people's sun only
/// while somebody's figure or shadow can be in the picture. The flag says what a lightmapped mesh
/// takes from the light, and a black light gives such a mesh nothing either way.
fn shows_somebody(light_id: u32) -> bool {
    let light = &view_bindings::lights.directional_lights[light_id];
    return !is_the_sun((*light).color.rgb)
        && (*light).num_cascades == PEOPLE_MAPS
        && ((*light).flags
            & package::render::mesh_view_types::DIRECTIONAL_LIGHT_FLAGS_AFFECTS_LIGHTMAPPED_MESH_DIFFUSE_BIT)
            != 0u;
}

/// The share of the sun that the people leave at a point, from whichever of their two maps serves
/// its depth. The last fifth of the near map is mixed into the far one, as Bevy does with the sun's
/// own maps. Bevy's own filter reads them: neither the record nor the soft edges know of a person.
fn sun_past_the_people(
    people_id: u32,
    frag_position: vec4<f32>,
    surface_normal: vec3<f32>,
    view_z: f32,
    frag_coord_xy: vec2<f32>,
) -> f32 {
    let light = &view_bindings::lights.directional_lights[people_id];
    let depth_m = -view_z;
    let near_end_m = (*light).cascades[0].far_bound;
    let reach_m = (*light).cascades[1].far_bound;
    if (depth_m >= reach_m) {
        return 1.0;
    }
    let mixed_from_m = (1.0 - (*light).cascades_overlap_proportion) * near_end_m;
    let far_share = saturate((depth_m - mixed_from_m) / (near_end_m - mixed_from_m));
    var seen = 1.0;
    if (far_share < 1.0) {
        seen = sample_cascade_at_fixed_width(
            people_id, 0u, frag_position, surface_normal, frag_coord_xy);
    }
    if (far_share > 0.0) {
        let far_seen = sample_cascade_at_fixed_width(
            people_id, 1u, frag_position, surface_normal, frag_coord_xy);
        seen = mix(seen, far_seen, far_share);
    }
    return mix(seen, 1.0, saturate((depth_m / reach_m - 1.0) / PEOPLE_FADE_SHARE + 1.0));
}

/// What Bevy asks for a directional light at a point: the sun's light past all else and past the
/// people. For the people's own sun, which is black, nothing is asked.
fn fetch_directional_shadow(
    light_id: u32,
    frag_position: vec4<f32>,
    surface_normal: vec3<f32>,
    view_z: f32,
    frag_coord_xy: vec2<f32>,
) -> f32 {
    if (!is_the_sun(view_bindings::lights.directional_lights[light_id].color.rgb)) {
        return 1.0;
    }
    let past_all_else =
        fetch_one_lights_shadow(light_id, frag_position, surface_normal, view_z, frag_coord_xy);
    if (past_all_else == 0.0) {
        return 0.0;
    }
    for (var other = 0u; other < view_bindings::lights.n_directional_lights; other += 1u) {
        if (shows_somebody(other)) {
            return past_all_else
                * sun_past_the_people(other, frag_position, surface_normal, view_z, frag_coord_xy);
        }
    }
    return past_all_else;
}
