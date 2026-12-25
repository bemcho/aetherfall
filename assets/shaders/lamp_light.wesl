// The light of the city's lamps on its stone (home/art/lamp_light.rs). Compiled into the game;
// city_stone.wesl imports it.
//
// Every stone material binds one small map. Its first row is the head: the hour's share, the grid
// and each kind of lamp. Below it lie the cells, side by side once for each of the nearest lamps
// that reach them, the nearest first: the lamp's place from the cell's middle and the base height,
// and its kind counted from 1, 0 where there are no more lamps.
//
// Only diffuse light, in the units and with the exposure of Bevy's point lights.

import bevy_pbr::render::{
    mesh_view_bindings::view,
    pbr_lighting::getRangeFalloff,
    pbr_types::PbrInput,
};

@if(BINDLESS)
import aetherfall::city_border::{stone_indices, stone_slot};

@if(BINDLESS)
import bevy_render::bindless::bindless_textures_2d;

// The head's points: home/art/lamp_light/map.rs holds the same numbers.
const SHARE_AT: i32 = 0;
const GRID_AT: i32 = 1;
const KINDS_AT: i32 = 2;
const KIND_POINTS: i32 = 2;
// The cells, and how many lamps each holds.
const CELL_COLUMNS: i32 = 493;
const CELL_ROWS: i32 = 381;
const LAMPS_PER_CELL: i32 = 4;
// What one unit of a kind's colour is, in candela: a half float holds no more than 65504.
const CANDELA_PER_UNIT: f32 = 1024.0;

// The lamp's own size: much nearer than this the light grows no more.
const CORE_M: f32 = 1.5;
// A face turned away from the lamp gets nothing, and one that hardly looks at it little.
const FACE_SOFT: f32 = 0.15;
// Over how much height the light ends above a lamp.
const ABOVE_SOFT_M: f32 = 0.5;
const INVERSE_PI: f32 = 0.31830988618;

@if(!BINDLESS)
@group(constants::MATERIAL_BIND_GROUP) @binding(53) var lamp_map: texture_2d<f32>;

@if(BINDLESS)
fn map_point(instance: u32, at: vec2<i32>) -> vec4<f32> {
    return textureLoad(bindless_textures_2d[stone_indices[stone_slot(instance)].lamps], at, 0);
}

@if(!BINDLESS)
fn map_point(instance: u32, at: vec2<i32>) -> vec4<f32> {
    return textureLoad(lamp_map, at, 0);
}

// What the light falls on.
struct Lit {
    at: vec3<f32>,
    // The finished normal, and the mesh's own face.
    normal: vec3<f32>,
    face: vec3<f32>,
}

// The light one lamp of a cell brings to the surface, before the surface's colour.
fn from_lamp(instance: u32, entry: vec4<f32>, middle: vec3<f32>, surface: Lit) -> vec3<f32> {
    let first = KINDS_AT + (i32(entry.w) - 1) * KIND_POINTS;
    // Colour times strength, and in w the reach.
    let light = map_point(instance, vec2<i32>(first, 0));
    let above_m = map_point(instance, vec2<i32>(first + 1, 0)).x;

    let to_lamp = middle + entry.xyz - surface.at;
    let distance_square = dot(to_lamp, to_lamp);
    let towards = to_lamp * inverseSqrt(max(distance_square, 1.0e-6));
    // No light on the far side of a wall, nor on a roof over the lamp.
    let facing = max(dot(surface.normal, towards), 0.0)
        * smoothstep(0.0, FACE_SOFT, dot(surface.face, towards));
    let below = 1.0 - smoothstep(above_m - ABOVE_SOFT_M, above_m, -to_lamp.y);
    let fading = getRangeFalloff(distance_square, 1.0 / (light.w * light.w));
    return light.rgb * (facing * below * fading / (distance_square + CORE_M * CORE_M));
}

// The light the lamps add to this pixel, exposed as Bevy's own.
fn lamp_light(pbr_input: PbrInput, instance: u32) -> vec3<f32> {
    let share = map_point(instance, vec2<i32>(SHARE_AT, 0)).x;
    if share <= 0.0 {
        return vec3<f32>(0.0);
    }
    // The map's west and north edge, the cell's size and the base height.
    let grid = map_point(instance, vec2<i32>(GRID_AT, 0));
    let at = pbr_input.world_position.xyz;
    let cell = vec2<i32>(floor((at.xz - grid.xy) / grid.z));
    if any(cell < vec2<i32>(0)) || any(cell >= vec2<i32>(CELL_COLUMNS, CELL_ROWS)) {
        return vec3<f32>(0.0);
    }
    let middle_xz = grid.xy + (vec2<f32>(cell) + 0.5) * grid.z;
    let middle = vec3<f32>(middle_xz.x, grid.w, middle_xz.y);
    let surface = Lit(at, pbr_input.N, normalize(pbr_input.world_normal));
    var light = vec3<f32>(0.0);
    for (var place = 0; place < LAMPS_PER_CELL; place++) {
        let entry = map_point(instance, vec2<i32>(cell.x + place * CELL_COLUMNS, cell.y + 1));
        if entry.w == 0.0 {
            break;
        }
        light += from_lamp(instance, entry, middle, surface);
    }

    let material = pbr_input.material;
    let diffuse = material.base_color.rgb * (1.0 - material.metallic) * INVERSE_PI;
    let exposed = share * CANDELA_PER_UNIT * view.exposure;
    return diffuse * light * pbr_input.diffuse_occlusion * exposed;
}
