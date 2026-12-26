// The room that is not there: what the city's panes share, the tall windows' rooms and the hall behind
// the Weigh House's gates. The line of sight goes through the glass into a box whose five sides are
// flat drawings, all on one sheet for the lamps' light and on another for the day's.
//
// All places are in metres from the box's lower left corner at the glass, with z into the room.

struct Lamps {
    // How far each lamp of the city burns, four to a vector.
    shares: array<vec4<f32>, 101>,
    // What a picture value of 1 shines with, in cd/m²: the lit rooms', and at this hour the day's.
    lit_cd_m2: f32,
    day_cd_m2: f32,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(51) var<uniform> lamps: Lamps;
@group(constants::MATERIAL_BIND_GROUP) @binding(52) var lit_rooms: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(53) var rooms_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(54) var day_rooms: texture_2d<f32>;

// Where a room's five sides are on its sheet: left, top, width and height in texels.
struct Sides {
    back: vec4<f32>,
    left: vec4<f32>,
    right: vec4<f32>,
    floor: vec4<f32>,
    ceiling: vec4<f32>,
    // How finely the back wall is drawn, and the other four.
    back_texels_per_m: f32,
    side_texels_per_m: f32,
    // The drawings' edges are repeated outwards on the sheet: at a smaller size than this one the
    // neighbouring drawing bleeds in.
    smallest_size: f32,
}

// A line of sight that has passed the pane: where, and in which direction.
struct Sight {
    origin: vec3<f32>,
    direction: vec3<f32>,
}

// A place in a drawing, from 0 to 1 with v down, and how small a size of the sheet shows it.
struct Spot {
    layer: vec4<f32>,
    uv: vec2<f32>,
    size: f32,
}

// How far it is to the wall of one pair that the sight runs towards.
fn way_to_wall(origin: f32, direction: f32, size: f32) -> f32 {
    let steepness = max(abs(direction), 0.00001);
    return select(origin, size - origin, direction > 0.0) / steepness;
}

// How far it is to each pair of walls. The pane is where the depth begins.
fn ways(sight: Sight, room: vec3<f32>) -> vec3<f32> {
    return vec3(
        way_to_wall(sight.origin.x, sight.direction.x, room.x),
        way_to_wall(sight.origin.y, sight.direction.y, room.y),
        room.z / sight.direction.z,
    );
}

fn size_of_texels(texels_per_m: f32, metres_per_pixel: f32, smallest: f32) -> f32 {
    return clamp(log2(texels_per_m * metres_per_pixel), 0.0, smallest);
}

// What of the room's five sides the sight meets first.
fn side_met(
    sight: Sight,
    way: vec3<f32>,
    room: vec3<f32>,
    sides: Sides,
    metres_per_pixel: f32,
) -> Spot {
    let nearest = min(way.x, min(way.y, way.z));
    let at = clamp((sight.origin + sight.direction * nearest) / room, vec3(0.0), vec3(1.0));
    let back = size_of_texels(sides.back_texels_per_m, metres_per_pixel, sides.smallest_size);
    let side = size_of_texels(sides.side_texels_per_m, metres_per_pixel, sides.smallest_size);
    if way.z <= nearest {
        return Spot(sides.back, vec2(at.x, 1.0 - at.y), back);
    }
    if way.x <= nearest {
        if sight.direction.x > 0.0 {
            return Spot(sides.right, vec2(1.0 - at.z, 1.0 - at.y), side);
        }
        return Spot(sides.left, vec2(at.z, 1.0 - at.y), side);
    }
    if sight.direction.y > 0.0 {
        return Spot(sides.ceiling, vec2(at.x, at.z), side);
    }
    return Spot(sides.floor, vec2(at.x, 1.0 - at.z), side);
}

// Where on a sheet of `sheet_texels` a spot is, never past its own drawing's edge. `corner` is where
// the drawings of its room begin.
fn sheet_uv(spot: Spot, corner: vec2<f32>, sheet_texels: f32) -> vec2<f32> {
    let margin = 0.5 * exp2(ceil(spot.size));
    let texel = clamp(spot.uv * spot.layer.zw, vec2(margin), spot.layer.zw - margin);
    return (corner + spot.layer.xy + texel) / sheet_texels;
}
