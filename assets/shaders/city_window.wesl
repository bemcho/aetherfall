// The pane of the city's tall windows (`PaneMaterial`, home/art/windows.rs): amber glass with a room
// behind it that is not there. The line of sight goes through the pane into a box of five flat
// pictures, the lamp hangs in the middle depth as a sixth, and the glass mirrors the sky of the hour
// as the city's metals do. No light falls on the pane itself but the sun's highlight.
//
// Every level of a window and every distance goes through the same steps, so that a pane's light
// does not change where one level hands over to the next.
//
// All places are in the window's own axes: x to the right seen from the street, y up from the foot
// of the glass, z towards the street, in metres before the node's scale.

import bevy_pbr::{
    render::{
        forward_io::{VertexOutput, FragmentOutput},
        mesh_functions::{get_local_from_world, get_tag, get_world_from_local},
        mesh_view_bindings::view,
        pbr_fragment::pbr_input_from_standard_material,
        pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
    },
};
import aetherfall::city_metal::{mirrored, surroundings};
import aetherfall::home_clear_sky::fbm;

@if(VISIBILITY_RANGE_DITHER)
import bevy_pbr::render::pbr_functions::visibility_range_dither;

struct Lamps {
    // How far each lamp of the city burns, four to a vector.
    shares: array<vec4<f32>, 96>,
    // What a picture value of 1 shines with, in cd/m²: the lit rooms', and at this hour the day's.
    lit_cd_m2: f32,
    day_cd_m2: f32,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(51) var<uniform> lamps: Lamps;
@group(constants::MATERIAL_BIND_GROUP) @binding(52) var lit_rooms: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(53) var rooms_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(54) var day_rooms: texture_2d<f32>;

// What a window's tag holds, as `WindowTag` packs it: its room, whether that is mirrored, its lamp.
const ROOM_MASK: u32 = 3u;
const MIRRORED_BIT: u32 = 4u;
const LAMP_SHIFT: u32 = 3u;

// The box behind the pane: how wide, high and deep, and how far its floor lies under the glass.
const ROOM: vec3<f32> = vec3(3.6, 8.0, 4.0);
const FLOOR_BELOW: f32 = 0.15;

// Both pictures hold four rooms, one in each quarter, in the same places.
const PICTURE_TEXELS: f32 = 2048.0;
const QUARTER_TEXELS: f32 = 1024.0;
// Every layer's place in a quarter: left, top, width and height in texels.
const BACK: vec4<f32> = vec4(0.0, 0.0, 460.0, 1024.0);
const LEFT: vec4<f32> = vec4(464.0, 0.0, 256.0, 512.0);
const RIGHT: vec4<f32> = vec4(464.0, 516.0, 256.0, 508.0);
const FLOOR: vec4<f32> = vec4(724.0, 0.0, 230.0, 256.0);
const CEILING: vec4<f32> = vec4(724.0, 260.0, 230.0, 256.0);
const LAMP: vec4<f32> = vec4(724.0, 520.0, 128.0, 504.0);
const BACK_TEXELS_PER_M: f32 = 128.0;
const SIDE_TEXELS_PER_M: f32 = 64.0;
// The layers' edges are repeated two texels outwards: at a smaller size than this one the
// neighbouring layer bleeds in.
const SMALLEST_SIZE: f32 = 3.0;

// The lamp's own picture: how wide and high, and how far it reaches over the shade's rim.
const LAMP_SIZE: vec2<f32> = vec2(1.0, 4.0);
const LAMP_OVER_RIM: f32 = 3.7;
// Where each room's lamp hangs: from the window's middle, over the floor, behind the pane.
const LAMP_PLACES: array<vec3<f32>, 4> = array(
    vec3(0.0, 4.25, 1.1),
    vec3(-0.45, 3.7, 2.0),
    vec3(0.5, 4.7, 1.5),
    vec3(0.0, 3.3, 2.2),
);

// How far the glass's hammered relief turns the line of sight. Less towards the lamp, which falls
// apart otherwise.
const BEND: f32 = 0.13;
const LAMP_BEND: f32 = 0.07;
// Every blow of the hammer is a small lens: how much its side towards the lamp gathers, and the
// limits of that.
const GATHER: f32 = 6.5;
const LEAST_GATHERED: f32 = 0.45;
const MOST_GATHERED: f32 = 2.2;
// The glow round the bulb: its colour and strength, and how far it reaches.
const GLOW: vec3<f32> = vec3(0.55, 0.341, 0.132);
const GLOW_REACH_M: f32 = 0.55;
const BULB_BELOW_RIM_M: f32 = 0.06;
// The lamp's light gathers round it on the pane: how far, what is left far away, how strong it is.
const POOL_REACH_M: f32 = 1.5;
const POOL_REST: f32 = 0.14;
const POOL_GAIN: f32 = 1.7;
const POOL_SQUEEZE: vec2<f32> = vec2(1.0, 0.62);

// What glass mirrors when looked at straight, and how much of the metals' sky it takes: with all of
// it the panes turn grey-blue at noon.
const GLASS_REFLECTANCE: f32 = 0.05;
const SKY_SHARE: f32 = 0.52;

// The soft clouds in the mirrored sky: how many to how much of it, where in the noise they begin
// and are full, how thick and how bright against the horizon they are, and how fast they rise from
// it. They stand still, and move over the glass with the one who looks.
const CLOUDS_ACROSS: vec2<f32> = vec2(2.3, 5.06);
const CLOUDS_FROM: f32 = 0.4875;
const CLOUDS_FULL: f32 = 0.644;
const CLOUD_THICKNESS: f32 = 0.7;
const CLOUD_BRIGHTNESS: f32 = 1.35;
const CLOUD_RISE: f32 = 5.0;
const CLOUD_OCTAVES: i32 = 3;
// The most that so many octaves add up to.
const CLOUD_NOISE_TOP: f32 = 0.875;
// From here on they go over into their mean, which is all there is beyond the middle level.
const CLOUDS_FADE_FROM_M: f32 = 100.0;
const CLOUDS_GONE_M: f32 = 160.0;
const MEAN_CLOUDS: f32 = 0.337;

const LEAST_DEPTH: f32 = 0.001;

// A line of sight that has passed the pane: where, and in which direction, with z into the room.
struct Sight {
    origin: vec3<f32>,
    direction: vec3<f32>,
}

// A place in a layer, from 0 to 1 with v down, and how small a size of the picture shows it.
struct Spot {
    layer: vec4<f32>,
    uv: vec2<f32>,
    size: f32,
}

// The line of sight as the relief bends it, with z counted into the room.
fn bent(direction: vec3<f32>, normal: vec3<f32>, share: f32) -> vec3<f32> {
    let ray = normalize(direction - vec3(share * normal.xy, 0.0));
    return vec3(ray.xy, max(-ray.z, LEAST_DEPTH));
}

// How far it is to the wall of one pair that the sight runs towards.
fn way_to_wall(origin: f32, direction: f32, size: f32) -> f32 {
    let steepness = max(abs(direction), 0.00001);
    return select(origin, size - origin, direction > 0.0) / steepness;
}

// How far it is to each pair of walls. The pane is where the depth begins.
fn ways(sight: Sight) -> vec3<f32> {
    return vec3(
        way_to_wall(sight.origin.x, sight.direction.x, ROOM.x),
        way_to_wall(sight.origin.y, sight.direction.y, ROOM.y),
        ROOM.z / sight.direction.z,
    );
}

fn size_of_texels(texels_per_m: f32, metres_per_pixel: f32) -> f32 {
    return clamp(log2(texels_per_m * metres_per_pixel), 0.0, SMALLEST_SIZE);
}

// What of the room's five sides the sight meets first.
fn side_met(sight: Sight, way: vec3<f32>, metres_per_pixel: f32) -> Spot {
    let nearest = min(way.x, min(way.y, way.z));
    let at = clamp((sight.origin + sight.direction * nearest) / ROOM, vec3(0.0), vec3(1.0));
    let back = size_of_texels(BACK_TEXELS_PER_M, metres_per_pixel);
    let side = size_of_texels(SIDE_TEXELS_PER_M, metres_per_pixel);
    if way.z <= nearest {
        return Spot(BACK, vec2(at.x, 1.0 - at.y), back);
    }
    if way.x <= nearest {
        if sight.direction.x > 0.0 {
            return Spot(RIGHT, vec2(1.0 - at.z, 1.0 - at.y), side);
        }
        return Spot(LEFT, vec2(at.z, 1.0 - at.y), side);
    }
    if sight.direction.y > 0.0 {
        return Spot(CEILING, vec2(at.x, at.z), side);
    }
    return Spot(FLOOR, vec2(at.x, 1.0 - at.z), side);
}

// Where in both pictures a spot of `room` is, never past its own layer's edge.
fn picture_uv(room: u32, spot: Spot) -> vec2<f32> {
    let quarter = vec2(f32(room % 2u), f32(room / 2u)) * QUARTER_TEXELS;
    let margin = 0.5 * exp2(ceil(spot.size));
    let texel = clamp(spot.uv * spot.layer.zw, vec2(margin), spot.layer.zw - margin);
    return (quarter + spot.layer.xy + texel) / PICTURE_TEXELS;
}

// What the lamp does to the light on the pane where the sight passes it at `off`, from the lamp.
fn lamplight(room_light: vec3<f32>, off: vec2<f32>, normal: vec3<f32>) -> vec3<f32> {
    let away = sqrt(dot(off, off) + 0.25);
    let gathered = clamp(1.0 - GATHER * dot(off, normal.xy) / away, LEAST_GATHERED, MOST_GATHERED);
    let from_bulb = length(off + vec2(0.0, BULB_BELOW_RIM_M)) / GLOW_REACH_M;
    let glow = GLOW * exp(-pow(from_bulb, 1.2));
    let from_lamp = length(off * POOL_SQUEEZE) / POOL_REACH_M;
    let pool = mix(POOL_REST, 1.0, exp(-pow(from_lamp, 1.6)));
    return (room_light * gathered + glow) * POOL_GAIN * pool;
}

// The light in cd/m² that comes through the pane at `at`, before the glass colours it.
fn room_behind(
    tag: u32,
    at: vec2<f32>,
    direction: vec3<f32>,
    normal: vec3<f32>,
    camera_m: f32,
) -> vec3<f32> {
    let room = tag & ROOM_MASK;
    let lamp = tag >> LAMP_SHIFT;
    let lit = lamps.shares[lamp / 4u][lamp % 4u] * lamps.lit_cd_m2;

    // A mirrored room is the same room, looked at from the other side of the window's middle.
    let side = select(1.0, -1.0, (tag & MIRRORED_BIT) != 0u);
    let flip = vec3(side, 1.0, 1.0);
    let bumps = normal * flip;
    let origin = vec3(at.x * side + 0.5 * ROOM.x, at.y + FLOOR_BELOW, 0.0);
    let sight = Sight(origin, bent(direction * flip, bumps, BEND));
    let to_lamp = bent(direction * flip, bumps, LAMP_BEND);

    let way = ways(sight);
    let wall_m = min(way.x, min(way.y, way.z));
    // One pixel's width one metre away.
    let pixel = 2.0 / (view.clip_from_view[1][1] * view.viewport.w);
    let wall = side_met(sight, way, pixel * (camera_m + wall_m));
    let wall_uv = picture_uv(room, wall);

    let place = LAMP_PLACES[room];
    let lamp_m = place.z / to_lamp.z;
    let passed = origin.xy + to_lamp.xy * lamp_m;
    let off = passed - vec2(0.5 * ROOM.x + place.x, place.y);
    let lamp_uv = vec2(off.x, LAMP_OVER_RIM - off.y) / LAMP_SIZE + vec2(0.5, 0.0);
    let is_on_lamp = all(lamp_uv > vec2(0.0)) && all(lamp_uv < vec2(1.0))
        && passed.y < ROOM.y && lamp_m < wall_m;
    let lamp_size = size_of_texels(BACK_TEXELS_PER_M, pixel * (camera_m + lamp_m));
    let lamp_picture_uv = picture_uv(room, Spot(LAMP, lamp_uv, lamp_size));

    var light = vec3(0.0);
    if lit > 0.0 {
        var seen = textureSampleLevel(lit_rooms, rooms_sampler, wall_uv, wall.size).rgb;
        if is_on_lamp {
            let own = textureSampleLevel(lit_rooms, rooms_sampler, lamp_picture_uv, lamp_size);
            seen = mix(seen, own.rgb, own.a);
        }
        light += lamplight(seen, off, bumps) * lit;
    }
    if lamps.day_cd_m2 > 0.0 {
        var seen = textureSampleLevel(day_rooms, rooms_sampler, wall_uv, wall.size).rgb;
        if is_on_lamp {
            let own = textureSampleLevel(day_rooms, rooms_sampler, lamp_picture_uv, lamp_size);
            seen = mix(seen, own.rgb, own.a);
        }
        light += seen * lamps.day_cd_m2;
    }
    return light;
}

// How much of the mirrored sky at `ray` is cloud. Each window mirrors another piece of it.
fn clouds_at(ray: vec3<f32>, tag: u32, camera_m: f32) -> f32 {
    let gone = smoothstep(CLOUDS_FADE_FROM_M, CLOUDS_GONE_M, camera_m);
    var cover = MEAN_CLOUDS;
    if gone < 1.0 {
        let piece = vec2(f32(tag >> LAMP_SHIFT), f32(tag & ROOM_MASK) * 7.0);
        let noise = fbm(ray.xy * CLOUDS_ACROSS + piece, CLOUD_OCTAVES) / CLOUD_NOISE_TOP;
        let own = saturate((noise - CLOUDS_FROM) / (CLOUDS_FULL - CLOUDS_FROM));
        cover = mix(own, MEAN_CLOUDS, gone);
    }
    return cover * saturate(ray.y * CLOUD_RISE);
}

// What the glass mirrors in the direction `ray` of the window's axes, in cd/m².
fn mirrored_sky(ray: vec3<f32>, roughness: f32, tag: u32, camera_m: f32) -> vec3<f32> {
    let cloud = surroundings.horizon * CLOUD_BRIGHTNESS;
    let share = CLOUD_THICKNESS * clouds_at(ray, tag, camera_m);
    let sky = mix(mirrored(ray.y, roughness), cloud, share);
    return sky * surroundings.sky_light_cd_m2 * surroundings.strength * SKY_SHARE;
}

@fragment
fn fragment(
    vertex_output: VertexOutput,
    @builtin(front_facing) is_front: bool,
) -> FragmentOutput {
@if(VISIBILITY_RANGE_DITHER)
    visibility_range_dither(vertex_output.position, vertex_output.visibility_range_dither);

    var pbr_input = pbr_input_from_standard_material(vertex_output, is_front);
    let amber = pbr_input.material.base_color.rgb;
    // Glass scatters nothing: only its highlight is left to the lamps of the scene. The even fill of
    // the shade has a mirrored part too, which would lie on the pane as a grey veil.
    pbr_input.material.base_color = vec4(0.0, 0.0, 0.0, 1.0);
    pbr_input.diffuse_occlusion = vec3(0.0);

    let from_window = get_world_from_local(vertex_output.instance_index);
    let to_window = get_local_from_world(vertex_output.instance_index);
    let at = (to_window * vec4(vertex_output.world_position.xyz, 1.0)).xyz;
    let direction = normalize((to_window * vec4(-pbr_input.V, 0.0)).xyz);
    // A normal goes by the transpose of the way back, or a wide window's relief leans too little.
    let normal = normalize((vec4(pbr_input.N, 0.0) * from_window).xyz);
    let camera_m = distance(view.world_position, vertex_output.world_position.xyz);
    let tag = get_tag(vertex_output.instance_index);
    let room = room_behind(tag, at.xy, direction, normal, camera_m);

    let straight = saturate(dot(pbr_input.N, pbr_input.V));
    let reflectance = GLASS_REFLECTANCE + (1.0 - GLASS_REFLECTANCE) * pow(1.0 - straight, 5.0);
    let roughness = pbr_input.material.perceptual_roughness;
    let sky = mirrored_sky(reflect(direction, normal), roughness, tag, camera_m);
    let glass = mix(room * amber, sky, reflectance);

    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    out.color = vec4(out.color.rgb + glass * view.exposure, 1.0);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
