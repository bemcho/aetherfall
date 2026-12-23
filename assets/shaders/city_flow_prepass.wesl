// The surface of the flowing water, and the sheets' fragment shader in Bevy's prepass
// (home/art/water.rs).
//
// Compiled into the game. The flow's main pass (city_flow.wesl) imports the surface the ripples
// tilt from here. A normal prepass writes the same surface, so that screen-space occlusion, which
// takes its normals from that prepass, sees the level canal as level too. The rest it writes is
// what Bevy's prepass fragment (`bevy_pbr::render::pbr_prepass`) writes for an opaque,
// single-sided surface without maps or a visibility range, as the sheets are.
//
// MAY_DISCARD stands for the real waterfall (home/art/waterfall.rs): its sheets carry a mask, turn
// into torn white water past the lip and are gone after about a second of fall, where the marched
// volume carries the picture. Both passes ask `torn_water` here, so that they tear the same holes:
// a hole in only one of them would show what lies behind the stone. While the real waterfall does
// not stand, the masked sheets look as the plain ones do.
// A port of the waterfall study's `sheet_shade`.

@if(PREPASS_PIPELINE && (PREPASS_FRAGMENT || MAY_DISCARD))
import bevy_pbr::prepass::io as prepass_io;

@if(MAY_DISCARD)
import bevy_pbr::render::mesh_view_bindings::view;

@if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS)
import bevy_pbr::render::pbr_prepass_functions;

// The mesh normal blends back over this many seconds before the lip, on water that is still level.
const LIP_BLEND_S: f32 = 0.25;

// The export's arrival time at a point of a sheet: 1 - V of TEXCOORD_0. The lip is at 0.
fn arrival_seconds(uv: vec2<f32>) -> f32 {
    return 1.0 - uv.y;
}

// The surface the ripples tilt. The sheets carry a baked wave about 1.1 s of arrival long. It is
// regular and stands still, so the mirrored sky would stand in even rows across the stream while
// the ripples run through them. The level canal, before the lip, is therefore flat water. From the
// lip on, where the water falls, the surface is the mesh's own.
fn sheet_normal(mesh_normal: vec3<f32>, arrival_s: f32) -> vec3<f32> {
    if (arrival_s >= 0.0) {
        return mesh_normal;
    }
    let share = smoothstep(-LIP_BLEND_S, 0.0, arrival_s);
    return normalize(mix(vec3<f32>(0.0, 1.0, 0.0), mesh_normal, share));
}

// `FallSheet` of water.rs.
@if(MAY_DISCARD)
struct FallSheet {
    // The water's clock and its last step in seconds; what this frame adds to the dither, negative
    // without TAA; 1 while the real waterfall stands.
    clock: vec4<f32>,
    // The city root in the world.
    root: vec4<f32>,
    // The sky's light above, level and below, before the camera's exposure.
    zenith: vec4<f32>,
    horizon: vec4<f32>,
    nadir: vec4<f32>,
}

@if(MAY_DISCARD)
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var<uniform> fall_sheet: FallSheet;
@if(MAY_DISCARD)
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var plumes: texture_3d<f32>;
@if(MAY_DISCARD)
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var tiles: sampler;
@if(MAY_DISCARD)
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var shreds: texture_3d<f32>;
@if(MAY_DISCARD)
@group(constants::MATERIAL_BIND_GROUP) @binding(105) var web: texture_3d<f32>;
@if(MAY_DISCARD)
@group(constants::MATERIAL_BIND_GROUP) @binding(106) var stone_distance: texture_3d<f32>;
@if(MAY_DISCARD)
@group(constants::MATERIAL_BIND_GROUP) @binding(107) var clamped: sampler;

// Today's canal turns into the real waterfall's water between these arrival times, some 20 m of canal, at
// an uneven pace across the stream.
const TURNS_FROM_S: f32 = -5.4;
const TURNS_TO_S: f32 = -0.4;
// Near the eye the canal's shore foam is as fine as the sheet's from here on, and its motion known.
const FINE_FOAM_FROM_S: f32 = -15.0;
const FINE_FOAM_WHOLE_S: f32 = -11.0;
// The water's speed southward in the canal and off the lip, and how far it leans east for each metre
// south at the canal's west and east bank: the sheets' own way per arrival second.
const CANAL_MPS: f32 = 3.4;
const LIP_MPS: f32 = 6.5;
const WEST_LEAN: f32 = 0.50;
const EAST_LEAN: f32 = 0.07;
const GRAVITY: f32 = 9.81;
// The sheet stays closed until here, some 4 m under the lip where the eye is near; from afar the white
// body behind takes over sooner. Each part of the lip begins to tear up to `TEARS_LATE_S` later, and wears
// out in so many seconds.
const TEARS_FROM_S: f32 = 0.80;
const TEARS_FROM_AFAR_S: f32 = 0.30;
const TEARS_LATE_S: f32 = 0.42;
const WEARS_OUT_S: f32 = 0.75;
const NEAR_EYE_M: f32 = 20.0;
const FAR_EYE_M: f32 = 48.0;
// The west sheet's U ends here and the east one's begins; each is a fall of this half width.
const SHEET_U: f32 = 23.0;
const HALF_WIDTH_M: f32 = 9.8;
// As in home_waterfall.wesl.
const WEB_SPAN_M: f32 = 0.32;
const STONE_LOW: vec3<f32> = vec3<f32>(190.0, -80.0, 276.0);
const STONE_SIZE: vec3<f32> = vec3<f32>(64.0, 86.0, 28.0);
const STONE_SPAN_M: f32 = 7.96875;
const FAR_FROM_STONE_M: f32 = 9.0;

// The real waterfall's water at a pixel of the sheet.
@if(MAY_DISCARD)
struct TornWater {
    // How much of the pixel holds water, and how much of that is foam.
    cover: f32,
    foam: f32,
    // The foam's own light and dark, about 1.
    bright: f32,
    // The surface's slope, east and along the flow.
    slope: vec2<f32>,
    // The grain of the drops the water breaks into, 0 to 1: it falls with them.
    grain: f32,
}

// How far the sheet at this place is the real waterfall's: 0 on the canal.
@if(MAY_DISCARD)
fn real_water_share(uv: vec2<f32>) -> f32 {
    let age = arrival_seconds(uv);
    let uneven = 0.75 * sin(0.61 * uv.x + 0.8) + 0.45 * sin(1.37 * uv.x + 0.5 * (age - fall_sheet.clock.x));
    return fall_sheet.clock.w * smoothstep(TURNS_FROM_S, TURNS_TO_S, age + uneven * saturate(-0.4 * age));
}

// How far the canal's shore foam is drawn as the sheet's fine foam: near the lip and near the eye.
@if(MAY_DISCARD)
fn fine_foam_share(arrival_s: f32, world_position: vec3<f32>) -> f32 {
    return fall_sheet.clock.w * smoothstep(FINE_FOAM_FROM_S, FINE_FOAM_WHOLE_S, arrival_s)
        * (1.0 - smoothstep(0.02, 0.06, pixel_metres(world_position)));
}

// Where the banks and the pier turn the canal white: painted on the canal, and measured near the lip,
// where the paint is that of the fall the city has without this one.
@if(MAY_DISCARD)
fn shore_foam(painted: f32, uv: vec2<f32>) -> f32 {
    let u = uv.x % SHEET_U;
    let measured = saturate(1.0 - min(u, SHEET_U - u) / 2.6);
    return mix(painted, measured, smoothstep(-3.0, -1.6, arrival_seconds(uv)));
}

@if(MAY_DISCARD)
fn web_metres(at: vec3<f32>) -> vec2<f32> {
    return (textureSampleLevel(web, tiles, at, 0.0).rg * 2.0 - 1.0) * WEB_SPAN_M;
}

@if(MAY_DISCARD)
fn long_folds(across: f32, along: f32) -> f32 {
    return textureSampleLevel(shreds, tiles, vec3<f32>(across / 3.3, 0.37, along / 5.0), 0.0).r;
}

// The functions from here to `onset`, and `web_metres` above, are those of home_waterfall.wesl, to the
// letter: a test compares their text. `p` is a place from the city root.
@if(MAY_DISCARD)
fn to_stone(p: vec3<f32>) -> f32 {
    let at = (p - STONE_LOW) / STONE_SIZE;
    if any(at < vec3<f32>(0.0)) || any(at > vec3<f32>(1.0)) {
        return FAR_FROM_STONE_M;
    }
    return textureSampleLevel(stone_distance, clamped, at, 0.0).r * STONE_SPAN_M;
}

@if(MAY_DISCARD)
fn hump(x: f32, middle: f32, width: f32) -> f32 {
    let q = (x - middle) / width;
    return exp(-q * q);
}

// How the flow is shared out across a fall's lip: the west one full, the east one in a few streams.
@if(MAY_DISCARD)
fn strands(which: u32, u: f32, spread: f32) -> f32 {
    if which == 0u {
        return 0.80 + 0.20 * sin(u * 0.9 + 1.0) * sin(u * 0.37);
    }
    return 1.30 * hump(u, -3.6, 2.2 * spread) + 0.60 * hump(u, 2.3, 1.2 * spread) + 0.28 * hump(u, 6.6, 0.8 * spread);
}

// Seconds after the lip at which this place of the lip turns white. Tongues of clear water hang between.
@if(MAY_DISCARD)
fn onset(which: u32, u: f32, tau: f32) -> f32 {
    let k = f32(which);
    let a = sin(1.05 * u + 1.9 * k + 1.1 * sin(0.23 * tau)) + 0.7 * sin(2.35 * u + 0.9 + 0.31 * tau + 2.0 * k)
        + 0.45 * sin(5.1 * u + 1.7 * sin(0.53 * tau) + k);
    return max(select(0.42 + 0.30 * a, 0.50 + 0.34 * a, which == 0u), 0.0);
}

// Whether this is the back of the sheets as the release made them, which a plain material culls. The
// mask draws both sides, for a torn sheet is seen from behind and below as well.
@if(MAY_DISCARD)
fn is_a_back_nobody_sees(is_front: bool) -> bool {
    return fall_sheet.clock.w == 0.0 && !is_front;
}

// What a pixel spans at a point, in metres.
@if(MAY_DISCARD)
fn pixel_metres(world_position: vec3<f32>) -> f32 {
    let away = distance(world_position, view.world_position);
    return max(2.0 * away / (view.clip_from_view[1].y * view.viewport.w), 1.0e-4);
}

// A soft edge of a thread: 1 inside `half_width` of its middle, softer than the pixel is wide.
@if(MAY_DISCARD)
fn thread(off: f32, half_width: f32, softness: f32) -> f32 {
    return saturate(0.5 - (abs(off) - half_width) / softness);
}

// How much of the sheet is left as it wears out, 1 where it is whole. Every pattern in it rides with the
// water and is steeper than the wear, so a tear falls with the water it opened in. The small patterns
// break its edge into strings and drops.
@if(MAY_DISCARD)
fn left_of_the_sheet(x: f32, s: f32, wear: f32, supply: f32, fine: vec2<f32>, grain: f32) -> f32 {
    if (wear <= 0.0) {
        return 1.0;
    }
    let broad = web_metres(vec3<f32>(x / 2.6 + 0.4, 0.6 + 0.02 * s, s / 3.1)) / WEB_SPAN_M;
    let pattern = 0.60 * broad.y + 0.30 * broad.x + 0.60 * fine.y / WEB_SPAN_M + 0.22 * (grain - 1.0);
    let kept = smoothstep(-0.45, 0.45, 0.95 + pattern - 2.3 * wear - 1.2 * (1.0 - min(supply, 1.0)) * wear);
    return mix(1.0, kept * (1.0 - smoothstep(0.7, 1.0, wear)), smoothstep(0.0, 0.15, wear));
}

// How far the sheet is worn at a place: 0 whole, 1 gone. Where it tears first wanders with the water.
@if(MAY_DISCARD)
fn wear_of(is_east: bool, x: f32, born: f32, age: f32, away: f32) -> f32 {
    let k = select(0.0, 1.0, is_east);
    let late = 0.5 + 0.28 * sin(0.83 * x + 1.4 * sin(0.7 * born) + 2.1 * k) + 0.22 * sin(2.1 * x - 1.1 * born + k);
    let from_s = mix(TEARS_FROM_S, TEARS_FROM_AFAR_S, smoothstep(NEAR_EYE_M, FAR_EYE_M, away));
    return (age - from_s - TEARS_LATE_S * late) / WEARS_OUT_S;
}

// The water at an arrival time `age` after the lip: clear first, then under a net of foam that
// closes, then worn into strings and drops. Everything rides on `s`, the metres since a drop of
// water left the lip, so the pattern moves with the water. `shore` is the canal's own foam before the
// lip; past it both passes must see the same water, and it counts no more.
@if(MAY_DISCARD)
fn torn_water(uv: vec2<f32>, world_position: vec3<f32>, shore: f32) -> TornWater {
    let age = arrival_seconds(uv);
    let is_east = uv.x >= SHEET_U;
    let k = select(0.0, 1.0, is_east);
    let x = (uv.x / SHEET_U - k) * 2.0 * HALF_WIDTH_M - HALF_WIDTH_M;
    let from_side = HALF_WIDTH_M - abs(x);
    let born = age - fall_sheet.clock.x;
    let s = LIP_MPS * born;
    let pixel = pixel_metres(world_position);
    let cell = max(pixel, 0.004);
    let close = 1.0 - smoothstep(0.03, 0.10, pixel);
    let which = select(0u, 1u, is_east);
    let supply = strands(which, x, 1.0);
    let starts = onset(which, x, born);

    let a = long_folds(x, s);
    var b = 0.354;
    if (pixel < 0.1) {
        b = dot(textureSampleLevel(shreds, tiles, vec3<f32>(x / 1.3 + 0.3, 0.11, s / 1.7), 0.0).rg, vec2<f32>(0.5));
    }
    let c = textureSampleLevel(plumes, tiles, vec3<f32>(x / 12.0 + 0.5 * k, 0.2, s / 34.0), 1.0).r;
    let grain = 8.0 * (0.45 * a * a + 0.20 * b * b + 0.35 * c * c);

    // Stone in the way turns the water white early: the piers' cheeks and the basalt in the west.
    let from_stone_m = to_stone(world_position - fall_sheet.root.xyz);
    let stone = exp(-max(from_stone_m - 0.30, 0.0) / select(0.70, 0.35, age < 0.1));
    let struck = max(stone, 0.6 * exp(-from_side / 0.5));

    // The net of foam.
    let grow = smoothstep(-0.55, 0.30, age - starts)
        + max(0.75 * struck * smoothstep(-0.9, 0.05, age), shore * (1.0 - smoothstep(-0.5, 0.0, age)));
    let m_at = vec3<f32>(x / 2.6 + 0.10 * sin(s), 0.23 + 0.05 * s / 6.5, s / 5.2);
    let m = web_metres(m_at);
    let n = web_metres(vec3<f32>(0.71 + 0.03 * s, x / 0.95, s / 2.1 + 0.4));
    let net = thread(m.x + 0.35 * m.y, 0.012 + 0.11 * grow * grow * (0.4 + 0.5 * grain), 2.0 * cell + 0.012)
        * smoothstep(0.04, 0.28, grow);
    let fine_net = thread(0.32 * n.x + 0.1 * n.y, 0.004 + 0.045 * grow * grow * (0.3 + 0.6 * grain), 2.0 * cell + 0.006)
        * smoothstep(0.10, 0.50, grow);
    let closed = smoothstep(1.6 - 1.55 * grow, 2.3 - 1.45 * grow, grain + 0.5 * struck) * smoothstep(0.02, 0.20, grow)
        * (1.0 - 0.75 * saturate((n.y + 0.45 * m.y - 0.02) / (0.05 + cell)) * close);

    // Water that is about to tear is white, and its sides fray.
    let wear = wear_of(is_east, x, born, age, distance(world_position, view.world_position));
    let worn = smoothstep(-0.75, 0.05, wear + 1.0 * m.y + 0.6 * n.y);
    let foam = max(max(max(net, 0.85 * fine_net), closed), worn * saturate(0.45 + 0.35 * grain));
    // On the basalt in the west the outer water breaks up from the lip on.
    let on_rock = select(smoothstep(4.0, -6.0, x), 0.0, is_east) * smoothstep(0.05, 0.7, age);
    let frayed_m = (1.6 * smoothstep(-0.2, 1.0, wear) + 2.4 * on_rock) * max(1.0 + 4.0 * n.y + 3.0 * m.x + 2.0 * m.y, 0.0);
    let frayed = smoothstep(-0.02, 0.35 + 2.0 * cell, from_side - frayed_m + 0.36 * (1.0 - worn));
    // Out there only drops hold together: a larger piece would hang in the air as a flat flake.
    let loose = on_rock * (1.0 - smoothstep(0.6, 2.6, from_side + 1.5 * m.y));

    // Long folds along the flow, and the net's own relief.
    let step_m = 0.10;
    let steepness = 0.16 * mix(0.55, 1.0, smoothstep(-3.5, -0.4, age)) + 0.14 * smoothstep(-0.2, 0.2, age);
    let folds = 0.55 * steepness / step_m
        * vec2<f32>(long_folds(x + step_m, s) - a, long_folds(x, s + step_m) - a);
    let relief = 0.16 / step_m * (web_metres(m_at + vec3<f32>(step_m / 2.6, 0.0, 0.0)).x - m.x)
        * smoothstep(-0.4, 0.2, age);

    var water: TornWater;
    // Nearly whole is whole: no lone pixel falls out of it.
    let whole = saturate(1.12 * left_of_the_sheet(x, s, wear, supply, n, grain) * frayed - 0.05);
    water.bright = grain * (0.75 + 0.45 * saturate(1.0 - abs(m.x) / 0.12))
        * (1.0 + 0.55 * close * (saturate(0.5 + 6.0 * n.x) - 0.5)
            + 0.50 * close * (saturate(1.0 - abs(n.y) / 0.05) - 0.4))
        + 0.35 * worn;
    // Falling water is drawn out into strings.
    let strings = textureSampleLevel(shreds, tiles, vec3<f32>(x / 0.61 + 0.6 * m.x, 0.53, s / 4.3), clamp(log2(pixel / 0.005), 0.0, 4.0)).g;
    water.bright *= mix(1.0, 0.25 + 2.1 * strings, smoothstep(0.1, 0.7, age));
    water.slope = (folds + vec2<f32>(relief, 0.0)) * (1.0 - smoothstep(0.1, 0.6, pixel));
    // Read as coarsely as the pixel is wide: the tile's texels are 4 mm.
    let drops = textureSampleLevel(shreds, tiles, vec3<f32>(x / 0.53, 0.71, s / 1.1), clamp(log2(pixel / 0.004), 0.0, 4.0)).r;
    water.grain = smoothstep(0.08, 0.66, drops);
    let in_drops = smoothstep(0.0, 0.25, water.grain - 0.35 - 0.55 * loose);
    water.cover = whole * mix(1.0, in_drops, saturate(3.0 * loose));
    water.foam = max(foam, saturate(2.0 * loose));
    water.bright = mix(water.bright, max(water.bright, 1.4), saturate(2.0 * loose));
    return water;
}

// Whether the pixel at `frag_coord` shows this water. TAA gathers a dither into the true cover; without
// it the water breaks into its own drops, down to a pixel's size.
@if(MAY_DISCARD)
fn is_torn_away(water: TornWater, frag_coord: vec2<f32>) -> bool {
    let share = fall_sheet.clock.z;
    let noise = fract(52.9829189 * fract(dot(floor(frag_coord), vec2<f32>(0.06711056, 0.00583715))) + max(share, 0.0));
    return water.cover <= select(noise, mix(water.grain, noise, 0.35), share < 0.0);
}

// The normal on the side the eye sees, where the real waterfall stands.
@if(MAY_DISCARD)
fn toward_the_eye(normal: vec3<f32>, world_position: vec3<f32>) -> vec3<f32> {
    let is_turned_away = dot(normal, view.world_position - world_position) < 0.0;
    return select(normal, -normal, fall_sheet.clock.w > 0.0 && is_turned_away);
}

@if(MAY_DISCARD)
fn tear(uv: vec2<f32>, world_position: vec3<f32>, frag_coord: vec2<f32>, is_front: bool) {
    if (is_a_back_nobody_sees(is_front)) {
        discard;
    }
    // Before the lip nothing is torn.
    if (fall_sheet.clock.w > 0.0 && arrival_seconds(uv) > 0.0
        && is_torn_away(torn_water(uv, world_position, 0.0), frag_coord)) {
        discard;
    }
}

// How far the water moved in the last frame. The mesh stands still, so TAA would else smear it.
@if(MAY_DISCARD)
fn water_step(uv: vec2<f32>) -> vec3<f32> {
    let age = arrival_seconds(uv);
    let south = mix(CANAL_MPS, LIP_MPS, smoothstep(-6.0, 0.3, age));
    let lean = mix(WEST_LEAN, EAST_LEAN, uv.x / (2.0 * SHEET_U)) * (1.0 - smoothstep(-0.3, 0.1, age));
    let velocity = vec3<f32>(lean * south, -GRAVITY * max(age, 0.0), south);
    return velocity * fall_sheet.clock.y * fall_sheet.clock.w * smoothstep(FINE_FOAM_FROM_S, FINE_FOAM_WHOLE_S, age);
}

// A mask needs a fragment stage where the prepass writes only the depth.
@if(PREPASS_PIPELINE && !PREPASS_FRAGMENT && MAY_DISCARD)
@fragment
fn fragment(in: prepass_io::VertexOutput, @builtin(front_facing) is_front: bool) {
    tear(in.uv, in.world_position.xyz, in.position.xy, is_front);
}

@if(PREPASS_PIPELINE && PREPASS_FRAGMENT)
@fragment
fn fragment(
    in: prepass_io::VertexOutput,
    @if(MAY_DISCARD)
    @builtin(front_facing) is_front: bool,
) -> prepass_io::FragmentOutput {
    var out: prepass_io::FragmentOutput;

@if(MAY_DISCARD)
    tear(in.uv, in.world_position.xyz, in.position.xy, is_front);

@if(NORMAL_PREPASS) {
    var normal = sheet_normal(normalize(in.world_normal), arrival_seconds(in.uv));
@if(MAY_DISCARD)
    normal = toward_the_eye(normal, in.world_position.xyz);
    out.normal = vec4<f32>(normal * 0.5 + vec3<f32>(0.5), 1.0);
}

@if(UNCLIPPED_DEPTH_ORTHO_EMULATION)
    out.frag_depth = in.unclipped_depth;

@if(MOTION_VECTOR_PREPASS) {
    var before = in.previous_world_position;
@if(MAY_DISCARD)
    before -= vec4<f32>(water_step(in.uv), 0.0);
    out.motion_vector = pbr_prepass_functions::calculate_motion_vector(in.world_position, before);
}

    return out;
}
