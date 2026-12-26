// The sun's light at a place that the record of `sun_record.rs` holds, read in the place of live
// Home's shadow maps.
//
// With a record to read, `sun_penumbra.rs` appends this text to the engine's shadow shader behind its
// own, whose `sample_directional_cascade` it renames to `sample_live_cascade`. `recorded_light.rs`
// writes the record's own numbers before it: the constants, a RecordedSquare for each square and
// `recorded_square_at`.
//
// 1. The record counts in its squares and near the eye. There it alone gives the light. Toward its
//    border and its reach it goes over into the live light, and only there both are asked.
// 2. What stands throws its edge as the sun's disc made it: each ray has the share of the sun at the
//    first surface it meets and at the second, which an outline hides from the sun's middle only.
// 3. The plants' share lies on what stands, and a gust pushes it to and fro. A leaf in a crown asks
//    how high the first leaf over it hangs.
// 4. Far from the eye the coarse copy answers. What stands is read there by four points or sixteen
//    too, which smooths the teeth of its edges, and a leaf gets one look.
//
// Without the decal that carries the pictures nothing counts. "Across" is the plane square to the
// sun's rays; "city" is the world with the city's root at height 0.

/// The record counts nearer to the eye than this, in full up to RANGE_MIX_FROM of it.
const RANGE_M: f32 = 250.0;
const RANGE_MIX_FROM: f32 = 0.8;
/// The width of the way from the live light to the record's inside the border of what is recorded.
const BORDER_MIX_M: f32 = 4.0;
const COARSE_FROM_M: f32 = 60.0;

/// A code that says nothing is there, and the height that then stands for it.
const NOTHING_CODE: f32 = 65535.0;
const NOWHERE_M: f32 = -1.0e9;
/// Up to so far over a surface a point still belongs to it.
const SURFACE_REACH_M: f32 = 0.5;
/// So far toward the sun a point is looked up, lest its own surface shade it.
const LIFT_M: f32 = 0.03;

/// A face whose cosine to the sun's rays is below the first is read wide, above the second not.
const WIDE_COS: f32 = 0.15;
const NARROW_COS: f32 = 0.25;

/// The most a gust pushes the plants' shade, and the distances from the eye between which that ends.
const PUSH_M: f32 = 0.05;
const PUSH_WHOLE_TO_M: f32 = 28.0;
const PUSH_ENDS_M: f32 = 40.0;

/// Between these distances from the eye leaf on leaf goes over into the coarse rule: farther off the
/// game draws lighter shapes than the recorded ones.
const LEAF_ON_LEAF_WHOLE_TO_M: f32 = 12.0;
const LEAF_ON_LEAF_ENDS_M: f32 = 25.0;
/// The coarse rule: whole sun down to the first depth under the first leaf, none from the second on.
const CROWN_LIT_TO_M: f32 = 0.12;
const CROWN_DARK_FROM_M: f32 = 0.45;
const LEAF_LIFT_M: f32 = 0.008;
const LEAST_LEAF_COS: f32 = 0.05;
const MOST_LEAF_STEEPNESS: f32 = 6.0;

/// Bevy asks again at the same place: for the next cascade, the light through a leaf and the haze.
const SAME_PLACE_M: f32 = 0.05;
const NO_LIGHT_ID: u32 = 0xffffffffu;

struct HeightCode {
    low_m: f32,
    step_m: f32,
}

struct RecordedSquare {
    is_recorded: bool,
    low_m: vec2<f32>,
    corner: vec2<i32>,
    coarse_corner: vec2<i32>,
    is_in_the_second_pictures: bool,
    first: HeightCode,
    second: HeightCode,
    leaf: HeightCode,
    /// Which neighbours are not recorded: left, right, below and above; then below left, below
    /// right, above left and above right.
    open_sides: vec4<bool>,
    open_corners: vec4<bool>,
}

const NO_CODE: HeightCode = HeightCode(0.0, 0.0);
const NO_SQUARE: RecordedSquare = RecordedSquare(
    false,
    vec2<f32>(0.0),
    vec2<i32>(0),
    vec2<i32>(0),
    false,
    NO_CODE,
    NO_CODE,
    NO_CODE,
    vec4<bool>(true),
    vec4<bool>(true),
);

/// What the decal of `sun_record.rs` brings: the pictures and the time of the wind.
struct RecordCarrier {
    hangs: bool,
    /// The first and the second picture of each kind.
    surfaces: vec2<i32>,
    plants: vec2<i32>,
    wind_seconds: f32,
}

const NO_CARRIER: RecordCarrier = RecordCarrier(false, vec2<i32>(0), vec2<i32>(0), 0.0);

/// One copy of a square in the pictures.
struct RecordPage {
    square: RecordedSquare,
    surfaces: i32,
    plants: i32,
    corner: vec2<i32>,
    side: i32,
    point_m: f32,
}

/// What one ray meets, as heights toward the sun, and the share of the sun at the first two.
struct RecordedRay {
    first_m: f32,
    second_m: f32,
    leaf_m: f32,
    first_share: f32,
    second_share: f32,
}

struct RecordedSun {
    /// How much of the light is the record's.
    counts: f32,
    light: f32,
}

const NOT_RECORDED: RecordedSun = RecordedSun(0.0, 0.0);

var<private> recorded_answer: RecordedSun = NOT_RECORDED;
var<private> answered_at: vec3<f32> = vec3<f32>(0.0);
var<private> answered_light_id: u32 = NO_LIGHT_ID;

/// Where the wind's mean pose, in which the plants are recorded, holds the leaf at this point, and
/// how the leaf itself faces there. Only the plants' shader sets them (`garden_motion.wesl`).
var<private> is_a_leaf: bool = false;
var<private> leaf_in_the_mean_pose: vec3<f32> = vec3<f32>(0.0);
var<private> leaf_facing: vec3<f32> = vec3<f32>(0.0);

/// `across` is any vector square to the leaf at `place`.
fn set_leaf_in_the_mean_pose(place: vec3<f32>, across: vec3<f32>) {
    is_a_leaf = true;
    leaf_in_the_mean_pose = place;
    leaf_facing = across / max(length(across), 1e-12);
}

@if(CLUSTERED_DECALS_ARE_USABLE)
fn record_carrier() -> RecordCarrier {
    // Bevy's buffer never shrinks and is bound whole, so `count` takes in entries of earlier
    // frames. Ours is the game's only ClusteredDecal, so it is only ever entry 0, which is written
    // anew. With a second one, a stale entry of ours could be found after the decal is gone.
    let count = arrayLength(&view_bindings::clustered_decals.decals);
    for (var number = 0u; number < count; number += 1u) {
        let decal = &view_bindings::clustered_decals.decals[number];
        if ((*decal).tag == RECORD_TAG) {
            return RecordCarrier(
                true,
                vec2<i32>((*decal).base_color_texture_index, (*decal).emissive_texture_index),
                vec2<i32>(
                    (*decal).normal_map_texture_index,
                    (*decal).metallic_roughness_texture_index,
                ),
                // The decal hangs as far east as the wind has seconds.
                -(*decal).local_from_world[3].x,
            );
        }
    }
    return NO_CARRIER;
}
@if(!CLUSTERED_DECALS_ARE_USABLE)
fn record_carrier() -> RecordCarrier {
    return NO_CARRIER;
}

@if(CLUSTERED_DECALS_ARE_USABLE)
fn texel_of(picture: i32, texel: vec2<i32>) -> vec4<f32> {
    return textureLoad(view_bindings::clustered_decal_textures[picture], texel, 0);
}
@if(!CLUSTERED_DECALS_ARE_USABLE)
fn texel_of(picture: i32, texel: vec2<i32>) -> vec4<f32> {
    return vec4<f32>(0.0);
}

fn across_m(city: vec3<f32>) -> vec2<f32> {
    return vec2<f32>(dot(city, SUN_RIGHT), dot(city, SUN_UP));
}

fn fine_page(carrier: RecordCarrier, square: RecordedSquare) -> RecordPage {
    let picture = select(0, 1, square.is_in_the_second_pictures);
    return RecordPage(
        square,
        carrier.surfaces[picture],
        carrier.plants[picture],
        square.corner,
        FINE_SIDE,
        FINE_POINT_M,
    );
}

fn coarse_page(carrier: RecordCarrier, square: RecordedSquare) -> RecordPage {
    return RecordPage(
        square,
        carrier.surfaces.y,
        carrier.plants.y,
        square.coarse_corner,
        COARSE_SIDE,
        COARSE_POINT_M,
    );
}

/// Where the page has a place across, in points from its corner.
fn place_on(page: RecordPage, at_m: vec2<f32>) -> vec2<f32> {
    return (at_m - page.square.low_m) / page.point_m;
}

fn texel_on(page: RecordPage, point: vec2<i32>) -> vec2<i32> {
    return page.corner + clamp(point, vec2<i32>(0), vec2<i32>(page.side - 1));
}

fn height_m(code: f32, coded: HeightCode) -> f32 {
    return select(coded.low_m + code * coded.step_m, NOWHERE_M, code == NOTHING_CODE);
}

fn ray_at(page: RecordPage, point: vec2<i32>) -> RecordedRay {
    let codes = round(65535.0 * texel_of(page.surfaces, texel_on(page, point)));
    let first_byte = floor(codes.w / 256.0);
    return RecordedRay(
        height_m(codes.x, page.square.first),
        height_m(codes.y, page.square.second),
        height_m(codes.z, page.square.leaf),
        first_byte / 255.0,
        (codes.w - 256.0 * first_byte) / 255.0,
    );
}

fn plants_share_at(page: RecordPage, point: vec2<i32>) -> f32 {
    return texel_of(page.plants, texel_on(page, point)).x;
}

/// The points round a place whose values are mixed there: from `first` on, by `part`.
struct PointsRound {
    first: vec2<i32>,
    part: vec2<f32>,
}

fn points_round(place: vec2<f32>) -> PointsRound {
    let first = floor(place - 0.5);
    return PointsRound(vec2<i32>(first), place - 0.5 - first);
}

fn corner_step(number: u32) -> vec2<i32> {
    return vec2<i32>(i32(number & 1u), i32(number >> 1u));
}

fn between_four(values: vec4<f32>, part: vec2<f32>) -> f32 {
    return mix(mix(values.x, values.y, part.x), mix(values.z, values.w, part.x), part.y);
}

/// The four weights of a cubic spline, which leaves no trace of the single points.
fn spline_weights(part: f32) -> vec4<f32> {
    let left = 1.0 - part;
    return vec4<f32>(
        left * left * left,
        (3.0 * part - 6.0) * part * part + 4.0,
        ((3.0 - 3.0 * part) * part + 3.0) * part + 1.0,
        part * part * part,
    ) / 6.0;
}

/// Where a point of a surface is looked up: a little off it, and further the more it slopes.
fn off_the_surface(city: vec3<f32>, normal: vec3<f32>, point_m: f32) -> vec3<f32> {
    let slope = clamp(1.0 - dot(normal, TO_SUN), 0.0, 1.0);
    return city + normal * (point_m * (0.7 + slope)) + TO_SUN * LIFT_M;
}

/// The sun that what stands leaves on this ray at a height.
fn standing_share(ray: RecordedRay, toward_sun_m: f32) -> f32 {
    if (ray.first_m == NOWHERE_M) {
        return 1.0;
    }
    if (toward_sun_m >= ray.first_m) {
        return ray.first_share;
    }
    let over_second_m = toward_sun_m - ray.second_m;
    return select(0.0, ray.second_share, over_second_m >= 0.0 && over_second_m <= SURFACE_REACH_M);
}

fn standing_by_one(page: RecordPage, point: vec3<f32>) -> f32 {
    let place = place_on(page, across_m(point));
    return standing_share(ray_at(page, vec2<i32>(floor(place))), dot(point, TO_SUN));
}

fn standing_by_four(page: RecordPage, point: vec3<f32>) -> f32 {
    let around = points_round(place_on(page, across_m(point)));
    let toward_sun_m = dot(point, TO_SUN);
    var shares: vec4<f32>;
    for (var number = 0u; number < 4u; number += 1u) {
        let ray = ray_at(page, around.first + corner_step(number));
        shares[number] = standing_share(ray, toward_sun_m);
    }
    return between_four(shares, around.part);
}

fn standing_by_sixteen(page: RecordPage, point: vec3<f32>) -> f32 {
    let around = points_round(place_on(page, across_m(point)));
    let toward_sun_m = dot(point, TO_SUN);
    let along = spline_weights(around.part.x);
    let up = spline_weights(around.part.y);
    var share = 0.0;
    for (var number = 0; number < 16; number += 1) {
        let step = vec2<i32>(number % 4, number / 4);
        let ray = ray_at(page, around.first + step - 1);
        share += along[step.x] * up[step.y] * standing_share(ray, toward_sun_m);
    }
    return share;
}

/// How much a face needs the wide reading. One that runs nearly along the sun's rays stretches a
/// fine point of the record to a hand's length, and its rim would show the teeth of a comb.
fn share_read_wide(at: vec3<f32>) -> f32 {
    let across = cross(dpdx(at), dpdy(at));
    let cos_to_sun = abs(dot(across, TO_SUN)) / max(length(across), 1e-12);
    return 1.0 - smoothstep(WIDE_COS, NARROW_COS, cos_to_sun);
}

fn standing_on_a_face(page: RecordPage, point: vec3<f32>, read_wide: f32) -> f32 {
    if (read_wide == 0.0) {
        return standing_by_four(page, point);
    }
    if (read_wide == 1.0) {
        return standing_by_sixteen(page, point);
    }
    return mix(standing_by_four(page, point), standing_by_sixteen(page, point), read_wide);
}

/// How far the gusts of `gust` in garden_motion.wesl push the plants' shade here, across.
fn push_across_m(wind_seconds: f32, city: vec3<f32>, from_eye_m: f32) -> vec2<f32> {
    let u = wind_seconds - dot(city.xz, vec2<f32>(0.21, 0.11));
    let pulse = max(0.0, sin(0.64 * u));
    let gust = 0.29 * sin(2.07 * u) + 0.14 * sin(3.42 * u) + 0.9 * pulse * pulse;
    let moves = 1.0 - smoothstep(PUSH_WHOLE_TO_M, PUSH_ENDS_M, from_eye_m);
    return across_m(vec3<f32>(0.91, 0.0, 0.34) * (PUSH_M * moves * min(gust, 1.0)));
}

/// What is higher than all that is recorded on its ray, such as somebody who walks past the weeds,
/// has no plant over it.
fn is_over_all_recorded(ray: RecordedRay, toward_sun_m: f32) -> bool {
    return toward_sun_m > max(ray.first_m + SURFACE_REACH_M, ray.leaf_m);
}

fn plants_share_by_four(page: RecordPage, place: vec2<f32>) -> f32 {
    let around = points_round(place);
    var shares: vec4<f32>;
    for (var number = 0u; number < 4u; number += 1u) {
        shares[number] = plants_share_at(page, around.first + corner_step(number));
    }
    return between_four(shares, around.part);
}

/// The sun that the plants leave to a place on what stands, whose square's page is `page`.
fn plants_share_on_what_stands(
    carrier: RecordCarrier,
    page: RecordPage,
    city: vec3<f32>,
    from_eye_m: f32,
) -> f32 {
    let ray = ray_at(page, vec2<i32>(floor(place_on(page, across_m(city)))));
    if (is_over_all_recorded(ray, dot(city, TO_SUN))) {
        return 1.0;
    }
    let pushed_m = across_m(city) - push_across_m(carrier.wind_seconds, city, from_eye_m);
    let pushed_square = recorded_square_at(pushed_m);
    if (!pushed_square.is_recorded) {
        return 1.0;
    }
    let pushed_page = fine_page(carrier, pushed_square);
    return plants_share_by_four(pushed_page, place_on(pushed_page, pushed_m));
}

/// The sun at a depth under the first leaf of a crown.
fn light_under_the_first_leaf(leaf_m: f32, toward_sun_m: f32) -> f32 {
    return 1.0 - smoothstep(CROWN_LIT_TO_M, CROWN_DARK_FROM_M, leaf_m - toward_sun_m);
}

fn light_by_depth_in_the_crown(
    carrier: RecordCarrier,
    city: vec3<f32>,
    from_eye_m: f32,
) -> f32 {
    let pushed_m = across_m(city) - push_across_m(carrier.wind_seconds, city, from_eye_m);
    let square = recorded_square_at(pushed_m);
    if (!square.is_recorded) {
        return 1.0;
    }
    let page = fine_page(carrier, square);
    let ray = ray_at(page, vec2<i32>(floor(place_on(page, pushed_m))));
    return light_under_the_first_leaf(ray.leaf_m, dot(city, TO_SUN));
}

/// The sun that the leaves over it leave to a leaf. It is asked from the leaf's place in the mean
/// pose, so the shade stays on the leaf in the wind.
fn light_by_leaf_on_leaf(carrier: RecordCarrier) -> f32 {
    // Across one point of the record a leaf rises by its steepness to the ray: with less lift than
    // that it would shade itself in stripes.
    let facing = max(abs(dot(leaf_facing, TO_SUN)), LEAST_LEAF_COS);
    let steepness = min(sqrt(1.0 - facing * facing) / facing, MOST_LEAF_STEEPNESS);
    let lift_m = LEAF_LIFT_M + FINE_POINT_M * (0.5 + 1.5 * steepness);
    let point = leaf_in_the_mean_pose - vec3<f32>(0.0, CITY_LEVEL_M, 0.0) + TO_SUN * lift_m;
    let square = recorded_square_at(across_m(point));
    if (!square.is_recorded) {
        return 1.0;
    }
    let page = fine_page(carrier, square);
    let around = points_round(place_on(page, across_m(point)));
    let toward_sun_m = dot(point, TO_SUN);
    var lit: vec4<f32>;
    for (var number = 0u; number < 4u; number += 1u) {
        let ray = ray_at(page, around.first + corner_step(number));
        lit[number] = select(0.0, 1.0, toward_sun_m >= ray.leaf_m);
    }
    return between_four(lit, around.part);
}

fn light_in_the_crown(carrier: RecordCarrier, city: vec3<f32>, from_eye_m: f32) -> f32 {
    let by_leaf = 1.0 - smoothstep(LEAF_ON_LEAF_WHOLE_TO_M, LEAF_ON_LEAF_ENDS_M, from_eye_m);
    if (by_leaf == 1.0) {
        return light_by_leaf_on_leaf(carrier);
    }
    let by_depth = light_by_depth_in_the_crown(carrier, city, from_eye_m);
    if (by_leaf == 0.0) {
        return by_depth;
    }
    return mix(by_depth, light_by_leaf_on_leaf(carrier), by_leaf);
}

/// The light far from the eye.
fn light_far_off(coarse: RecordPage, city: vec3<f32>, normal: vec3<f32>, read_wide: f32) -> f32 {
    let point = off_the_surface(city, normal, coarse.point_m);
    if (is_a_leaf) {
        let toward_sun_m = dot(point, TO_SUN);
        let ray = ray_at(coarse, vec2<i32>(floor(place_on(coarse, across_m(point)))));
        return standing_share(ray, toward_sun_m)
            * light_under_the_first_leaf(ray.leaf_m, toward_sun_m);
    }
    let standing = standing_on_a_face(coarse, point, read_wide);
    let place = place_on(coarse, across_m(city));
    if (is_over_all_recorded(ray_at(coarse, vec2<i32>(floor(place))), dot(city, TO_SUN))) {
        return standing;
    }
    return standing * plants_share_by_four(coarse, place);
}

fn recorded_light(
    carrier: RecordCarrier,
    square: RecordedSquare,
    city: vec3<f32>,
    normal: vec3<f32>,
    from_eye_m: f32,
    read_wide: f32,
) -> f32 {
    if (from_eye_m > COARSE_FROM_M) {
        return light_far_off(coarse_page(carrier, square), city, normal, read_wide);
    }
    let page = fine_page(carrier, square);
    let point = off_the_surface(city, normal, page.point_m);
    if (is_a_leaf) {
        // Many leaves lie over each other, and a point is small beside each: one look will do.
        return standing_by_one(page, point) * light_in_the_crown(carrier, city, from_eye_m);
    }
    return standing_on_a_face(page, point, read_wide)
        * plants_share_on_what_stands(carrier, page, city, from_eye_m);
}

/// How far a place lies from the nearest square beside its own that is not recorded.
fn metres_to_the_unrecorded(square: RecordedSquare, inside_m: vec2<f32>) -> f32 {
    let left_m = SQUARE_M - inside_m;
    let sides_m = vec4<f32>(inside_m.x, left_m.x, inside_m.y, left_m.y);
    let corners_m = vec4<f32>(
        length(inside_m),
        length(vec2<f32>(left_m.x, inside_m.y)),
        length(vec2<f32>(inside_m.x, left_m.y)),
        length(left_m),
    );
    let nearest_m = min(
        select(vec4<f32>(SQUARE_M), sides_m, square.open_sides),
        select(vec4<f32>(SQUARE_M), corners_m, square.open_corners),
    );
    return min(min(nearest_m.x, nearest_m.y), min(nearest_m.z, nearest_m.w));
}

/// How much the record counts at a place of a recorded square.
fn share_of_the_record(square: RecordedSquare, inside_m: vec2<f32>, from_eye_m: f32) -> f32 {
    let past_border_m = metres_to_the_unrecorded(square, inside_m) - BORDER_M;
    return smoothstep(0.0, BORDER_MIX_M, past_border_m)
        * (1.0 - smoothstep(RANGE_MIX_FROM * RANGE_M, RANGE_M, from_eye_m));
}

fn is_the_recorded_sun(light_id: u32) -> bool {
    let to_light = view_bindings::lights.directional_lights[light_id].direction_to_light;
    return dot(to_light, TO_SUN) >= 0.9999;
}

fn ask_the_record(light_id: u32, at: vec3<f32>, normal: vec3<f32>) -> RecordedSun {
    let carrier = record_carrier();
    if (!carrier.hangs || !is_the_recorded_sun(light_id)) {
        return NOT_RECORDED;
    }
    // Asked before any branch on the record. Bevy asks for the sun inside branches of its own, so
    // at their edge a derivative may be undefined: that pixel may then be read the other way.
    let read_wide = share_read_wide(at);
    let city = at - vec3<f32>(0.0, CITY_LEVEL_M, 0.0);
    let square = recorded_square_at(across_m(city));
    if (!square.is_recorded) {
        return NOT_RECORDED;
    }
    let from_eye_m = distance(at, view_bindings::view.world_position);
    let counts = share_of_the_record(square, across_m(city) - square.low_m, from_eye_m);
    if (counts == 0.0) {
        return NOT_RECORDED;
    }
    return RecordedSun(
        counts,
        recorded_light(carrier, square, city, normal, from_eye_m, read_wide),
    );
}

/// The record's answer at a place, one for all who ask there, whichever way they face.
fn recorded_sun(light_id: u32, at: vec3<f32>, normal: vec3<f32>) -> RecordedSun {
    if (answered_light_id != light_id || distance(answered_at, at) > SAME_PLACE_M) {
        recorded_answer = ask_the_record(light_id, at, normal);
        answered_at = at;
        answered_light_id = light_id;
    }
    return recorded_answer;
}

/// What Bevy asks for the sun's light at a point.
fn sample_directional_cascade(
    light_id: u32,
    cascade_index: u32,
    frag_position: vec4<f32>,
    surface_normal: vec3<f32>,
    frag_coord_xy: vec2<f32>,
) -> f32 {
    let recorded = recorded_sun(light_id, frag_position.xyz, surface_normal);
    if (recorded.counts == 1.0) {
        return recorded.light;
    }
    let live = sample_live_cascade(
        light_id, cascade_index, frag_position, surface_normal, frag_coord_xy);
    if (recorded.counts == 0.0) {
        return live;
    }
    return mix(live, recorded.light, recorded.counts);
}
