
// The edges of the sun's shadows in live Home's own light, as wide as the real sun makes them.
//
// `sun_penumbra.rs` appends this text to Bevy's `bevy_pbr/render/shadows.wesl`, whose own
// `sample_directional_cascade` it renames to `sample_cascade_at_fixed_width`, and writes the
// constants TODAYS_CASCADES, SHADOW_REACH_M and FARTHEST_FIRST_BOUND_M before it.
//
// 1. What throws a shadow from less than NEAR_THROW_M off is drawn by Bevy's own filter, in full
//    detail, also inside the soft edge of something far above.
// 2. For the rest the shader looks round the point for the thrower and its distance along the
//    sun's ray. That gives the width of the edge in metres, the same in every cascade.
// 3. An edge wider than Bevy's filter is filtered over the sun's disc at just that width, in the
//    cascade whose texels are fine enough for it.
//
// The looks and the taps are the same for every pixel, so nothing here can show as grain. Lengths
// "across" are in the plane square to the sun's rays.

/// The sun's disc as seen from the ground: 0.53 degrees across.
const EDGE_M_PER_THROW_M: f32 = 0.0093;
/// The edge is as wide as the sun makes it up to this width, reached 130 m behind the thrower.
const WIDEST_EDGE_M: f32 = 1.2;
/// Up to NEAR_THROW_M Bevy's filter draws the shadow. From FAR_THROW_M on an edge is at least as
/// wide as it was with a first cascade of 90 m.
const NEAR_THROW_M: f32 = 3.0;
const FAR_THROW_M: f32 = 10.0;

/// The width of the sun's disc that blurs an edge as much as Bevy's Gaussian filter (Castano 13).
const ENGINE_FILTER_TEXELS: f32 = 4.9;
/// The share of that width up to which Bevy's filter draws the edge alone.
const ENGINE_FILTER_ALONE: f32 = 0.8;

const LOOKS: u32 = 48u;
/// A thrower is noticed up to this many times as far aside as its edge reaches. Below 1.3 the
/// looks miss it at the edge's rim; far above, a higher thrower further aside widens the edge.
const LOOK_ASIDE: f32 = 1.6;

/// Fewer taps show as stripes along a wide edge.
const DISC_TAPS: u32 = 64u;
/// In a wider disc the taps lie too far apart on the map: the next cascade takes over.
const WIDEST_DISC_TEXELS: f32 = 32.0;
const NEXT_CASCADE_FROM_TEXELS: f32 = 24.0;
/// The least cosine between the surface and the sun at which its slope is followed in full.
const GRAZING_COS: f32 = 0.2;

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
    holds_the_point: bool,
}

fn is_todays_sun(light_id: u32) -> bool {
    let light = &view_bindings::lights.directional_lights[light_id];
    return (*light).num_cascades == TODAYS_CASCADES
        && abs((*light).cascades[TODAYS_CASCADES - 1u].far_bound - SHADOW_REACH_M) < 1.0;
}

fn sun_map(light_id: u32, cascade_index: u32, point: vec4<f32>, normal: vec3<f32>) -> SunMap {
    let light = &view_bindings::lights.directional_lights[light_id];
    let cascade = &(*light).cascades[cascade_index];
    let clip_from_world = (*cascade).clip_from_world;
    let local = world_to_directional_light_local(light_id, cascade_index, point);
    let size = vec2<f32>(textureDimensions(view_bindings::directional_shadow_textures));
    let depth_per_m = length(vec3(clip_from_world[0].z, clip_from_world[1].z, clip_from_world[2].z));

    let half_extent_m = 0.5 * (*cascade).texel_size * size;
    let sunward_normal = (clip_from_world * vec4(normal, 0.0)).xyz
        * vec3(half_extent_m, 1.0 / depth_per_m);

    var map: SunMap;
    map.layer = i32((*light).depth_texture_base_index + cascade_index);
    map.texel_m = (*cascade).texel_size;
    map.size = size;
    map.uv = local.xy;
    map.depth = local.z;
    map.depth_per_m = depth_per_m;
    map.cos_to_sun = sunward_normal.z;
    map.slope = -sunward_normal.xy / max(sunward_normal.z, GRAZING_COS);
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

/// The width of a far-thrown edge in the days of a first cascade of 90 m: Bevy's filter in the
/// cascade that then held this distance from the eye, blended with the next as Bevy blends them.
/// All cascades of one sun have the same ratio of texel to far bound.
fn far_edge_width_m(light_id: u32, eye_distance_m: f32) -> f32 {
    let light = &view_bindings::lights.directional_lights[light_id];
    let last = &(*light).cascades[TODAYS_CASCADES - 1u];
    let ratio = pow((*last).far_bound / FARTHEST_FIRST_BOUND_M, 1.0 / f32(TODAYS_CASCADES - 1u));
    let step = max(ceil(log(eye_distance_m / FARTHEST_FIRST_BOUND_M) / log(ratio)), 0.0);
    let bound_m = FARTHEST_FIRST_BOUND_M * pow(ratio, step);
    let next_bound_m = min(bound_m * ratio, (*last).far_bound);
    let overlap = (*light).cascades_overlap_proportion;
    let next_share = saturate((eye_distance_m / bound_m - 1.0 + overlap) / overlap);
    let texel_per_bound = (*last).texel_size / (*last).far_bound;
    return ENGINE_FILTER_TEXELS * texel_per_bound * mix(bound_m, next_bound_m, next_share);
}

fn edge_width_m(distance_m: f32, far_edge_m: f32) -> f32 {
    let suns = min(distance_m * EDGE_M_PER_THROW_M, WIDEST_EDGE_M);
    return max(suns, far_edge_m * smoothstep(NEAR_THROW_M, FAR_THROW_M, distance_m));
}

/// The width of the shadow's edge at the point: the mean over the far throwers in sight, each
/// counting less the further it lies aside of its own edge. `narrowest_m` where there is none.
///
/// The looks spiral out from one texel, each the same factor further than the one before, so a low
/// thrower close by and a tower far aside are both met by several.
fn sought_edge_width_m(map: SunMap, far_edge_m: f32, narrowest_m: f32) -> f32 {
    let farthest_look_m = 0.5 * LOOK_ASIDE * max(WIDEST_EDGE_M, far_edge_m);
    let growth = pow(farthest_look_m / map.texel_m, 1.0 / f32(LOOKS - 1u));
    var look_m = vec2(map.texel_m, 0.0);
    var weighted_width_m = 0.0;
    var weights = 0.0;
    for (var look = 0u; look < LOOKS; look += 1u) {
        let distance_m = thrower_distance_m(map, look_m);
        if (distance_m > NEAR_THROW_M) {
            let width_m = max(edge_width_m(distance_m, far_edge_m), narrowest_m);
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

/// The share of a disc `width_m` wide, laid along the surface round the point, that no far thrower
/// shades.
fn light_past_far_throwers(map: SunMap, width_m: f32) -> f32 {
    var direction = vec2(1.0, 0.0);
    var lit = 0.0;
    for (var tap = 0u; tap < DISC_TAPS; tap += 1u) {
        let across_m = direction * 0.5 * width_m * sqrt((f32(tap) + 0.5) / f32(DISC_TAPS));
        let near_top_m = dot(map.slope, across_m) + NEAR_THROW_M;
        lit += package::render::shadow_sampling::sample_shadow_map_hardware(
            uv_across(map, across_m),
            map.depth + near_top_m * map.depth_per_m,
            map.layer,
        );
        direction = GOLDEN_TURN * direction;
    }
    return lit / f32(DISC_TAPS);
}

/// The light past the far throwers through an edge `width_m` wide. Both cascades filter at that same
/// width, so going from one to the other changes nothing but the texels.
fn light_through_far_edge(
    light_id: u32,
    cascade_index: u32,
    map: SunMap,
    point: vec4<f32>,
    normal: vec3<f32>,
    width_m: f32,
) -> f32 {
    let next_share = smoothstep(NEXT_CASCADE_FROM_TEXELS, WIDEST_DISC_TEXELS, width_m / map.texel_m);
    if (next_share == 0.0 || cascade_index + 1u >= TODAYS_CASCADES) {
        return light_past_far_throwers(map, width_m);
    }
    let next_map = sun_map(light_id, cascade_index + 1u, point, normal);
    if (!next_map.holds_the_point) {
        return light_past_far_throwers(map, width_m);
    }
    let next_light = light_past_far_throwers(next_map, width_m);
    if (next_share == 1.0) {
        return next_light;
    }
    return mix(light_past_far_throwers(map, width_m), next_light, next_share);
}

/// The share of the light that near throwers take: what Bevy's filter finds shaded only as long as
/// they count.
fn shade_of_near_throwers(map: SunMap, engine_light: f32, frag_coord_xy: vec2<f32>) -> f32 {
    let light_past_far = package::render::shadow_sampling::sample_shadow_map(
        map.uv,
        map.depth + NEAR_THROW_M * map.depth_per_m,
        map.layer,
        frag_coord_xy,
        map.texel_m,
    );
    return light_past_far - engine_light;
}

fn distance_from_eye_m(world_position: vec4<f32>) -> f32 {
    let view_from_world = view_bindings::view.view_from_world;
    return -dot(
        vec4(view_from_world[0].z, view_from_world[1].z, view_from_world[2].z, view_from_world[3].z),
        world_position,
    );
}

fn sample_directional_cascade(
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

    let light = &view_bindings::lights.directional_lights[light_id];
    let engine_width_m = ENGINE_FILTER_TEXELS * (*light).cascades[cascade_index].texel_size;
    let far_edge_m = far_edge_width_m(light_id, max(distance_from_eye_m(frag_position), 0.01));
    // In the far cascades Bevy's filter is wider than any edge can be.
    if (engine_width_m > 0.99 * max(WIDEST_EDGE_M, far_edge_m)) {
        return engine_light;
    }

    // Bevy's own offsets against a surface that shades itself.
    let normal_offset = (*light).shadow_normal_bias
        * (*light).cascades[cascade_index].texel_size * surface_normal;
    let depth_offset = (*light).shadow_depth_bias * (*light).direction_to_light;
    let point = vec4(frag_position.xyz + normal_offset + depth_offset, frag_position.w);
    let map = sun_map(light_id, cascade_index, point, surface_normal);
    if (!map.holds_the_point || map.cos_to_sun <= 0.0) {
        return engine_light;
    }

    let narrowest_m = ENGINE_FILTER_ALONE * engine_width_m;
    let width_m = sought_edge_width_m(map, far_edge_m, narrowest_m);
    let share = smoothstep(narrowest_m, engine_width_m, width_m);
    if (share == 0.0) {
        return engine_light;
    }
    let far_light = light_through_far_edge(
        light_id,
        cascade_index,
        map,
        point,
        surface_normal,
        width_m,
    );
    // On the map a near thrower fills only what the far ones leave, so the two shades add up.
    let near_shade = shade_of_near_throwers(map, engine_light, frag_coord_xy);
    return mix(engine_light, saturate(far_light - near_shade), share);
}
