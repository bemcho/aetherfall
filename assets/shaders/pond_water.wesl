// The still water of the two lantern towers' ponds (`PondMaterial`, home/art/pond_water.rs): Bevy's
// PBR path for the sun and its shadows, and on top what still water mirrors: the sky of the hour
// and, at night, the tower's lamp as a long path the ripples break up. In a breeze the ripples are
// small waves that travel with the wind, higher in the gusts that wander over the pond.
//
// The colour leaves here premultiplied: what the surface mirrors is not thinned by clear water.
// COLOR_0's alpha is the water's depth, as a share of FULL_DEPTH_M.

import bevy_pbr::{
    render::{
        forward_io::{VertexOutput, FragmentOutput},
        mesh_view_bindings::{lights, view},
        pbr_fragment::pbr_input_from_standard_material,
        pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
    },
};

@if(VISIBILITY_RANGE_DITHER)
import bevy_pbr::render::pbr_functions::visibility_range_dither;

// `PondUniform` of pond_water.rs.
struct PondUniform {
    // The middle of the tower's lamp room in the world.
    lamp: vec3<f32>,
    // How strongly the lamp shows: 0 while it is out.
    lamp_strength: f32,
    zenith: vec3<f32>,
    // How much of the mirrored sky the water adds itself: none where the view brings its own.
    sky_share: f32,
    horizon: vec3<f32>,
    // 0 leaves the water as it is without a breeze; the waves' height grows with it.
    breeze: f32,
    // How far the broad (xy) and the fine (zw) reading of the ripples have moved, in repeats of the
    // map. The swell moves with the broad one.
    drift: vec4<f32>,
    // How far the breeze has carried the long waves (x), the short ones (y) and the lamp's swell
    // (z), in repeats of the map.
    waves: vec3<f32>,
    // How far the three waves of the gusts have moved, in repeats of their own.
    gusts: vec3<f32>,
    // The way the wind blows across the ground (x, z), a unit vector.
    downwind: vec2<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(50) var<uniform> pond: PondUniform;
// The tilt of the surface, x and z, as the red and green of a normal map.
@group(constants::MATERIAL_BIND_GROUP) @binding(51) var ripples: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(52) var ripples_sampler: sampler;

const PI: f32 = 3.14159265;

// Metres one repeat of the map covers in each reading, and the turn of the second one. The two
// repeats share no small multiple, so the eye finds no pattern.
const BROAD_REPEAT_M: f32 = 8.0;
const FINE_REPEAT_M: f32 = 3.4;
const FINE_TURN: mat2x2<f32> = mat2x2<f32>(0.7986, 0.6018, -0.6018, 0.7986);
const FINE_SHARE: f32 = 0.6;
// The variance of both readings' tilt together, and the pixel width in metres at which half of it
// is lost, as ripple_map.py prints them for its map.
const TILT_VARIANCE: f32 = 0.0101;
const HALF_LOST_M: f32 = 0.089;
// A pixel wider than the largest ripple shows none: the map is not read there.
const LARGEST_RIPPLE_M: f32 = 1.2;

// The breeze's long and short waves head 0.25 rad to one side of the wind and 0.35 rad to the
// other, so that they cross and change their shape.
const LONG_SWERVE: mat2x2<f32> = mat2x2<f32>(0.9689, 0.2474, -0.2474, 0.9689);
const SHORT_SWERVE: mat2x2<f32> = mat2x2<f32>(0.9394, -0.3429, 0.3429, 0.9394);
// The waves' height as a share of the map's own in a breeze of 1: between the gusts, where the
// water is nearly a mirror, and in the middle of one.
const CALM_HEIGHT: f32 = 0.3;
const GUST_HEIGHT: f32 = 1.4;
// Over the shallows at the rim the waves are lower, so that the bed stays clear.
const RIM_HEIGHT: f32 = 0.25;
const RIM_DEPTH_M: f32 = 0.6;
// The three waves whose sum is the gusts, in radians a metre across the wind and along it.
const GUST_WAVE_1: vec2<f32> = vec2<f32>(0.0, 0.27);
const GUST_WAVE_2: vec2<f32> = vec2<f32>(0.31, 0.2);
const GUST_WAVE_3: vec2<f32> = vec2<f32>(-0.17, 0.11);
// The lamp breaks on gentler waves than the eye sees, so that its light stays a path.
const LAMP_WAVE_SHARE: f32 = 0.6;

// The body under the surface, linear, from the approved water study.
const SHALLOW_WATER: vec3<f32> = vec3<f32>(0.010, 0.046, 0.046);
const DEEP_WATER: vec3<f32> = vec3<f32>(0.001, 0.017, 0.027);
const FULL_DEPTH_M: f32 = 1.75;
// How fast the water hides its bed: eight tenths at 1 m.
const MURK_PER_M: f32 = 1.7;
const LEAST_ROUGHNESS: f32 = 0.10;

// How fast the sky turns from the horizon's colour to the zenith's, as in home/art/look.rs.
const ZENITH_EASE: f32 = 0.6;

// The lit panes of the lamp room as seen from one side, and how far their size alone spreads the
// tilts that show them.
const PANES_M2: f32 = 36.0;
const LAMP_SPREAD: f32 = 0.022;
// The lamp's light where a ripple shows little of it, and where one shows it whole. Brighter than
// the screen's white and almost without blue: the city's tone curve pales whatever is bright, and
// this comes out as the orange gold of the owner's reference 48.
const LAMP_EDGE: vec3<f32> = vec3<f32>(1.1, 0.36, 0.03);
const LAMP_CORE: vec3<f32> = vec3<f32>(3.2, 1.15, 0.01);
// The tower's windows stand one over the other from its door to the lamp room, so the water mirrors
// a column of light, not one point: weak at its foot, whole at the lamp. The path begins at the
// tower and runs toward the eye (owner's reference 48).
const COLUMN_FOOT_M: f32 = 4.0;
const COLUMN_FOOT_SHARE: f32 = 0.12;
// The path is broken into bars by a third, broad reading of the map that shows from far away too.
// Under the bars lies a faint sheen, which holds the path together.
const PATH_REPEAT_M: f32 = 21.0;
const PATH_LENGTH: f32 = 3.0;
const PATH_WIDTH: f32 = 0.2;
const RIPPLES_ACROSS: f32 = 0.3;
const SHEEN_SHARE: f32 = 0.01;
// The widest pixel that still shows the bars at their own size. Farther out the ripples that carry
// the lamp's light grow with the pixel, as steep as before: bars finer than a pixel average out to
// a brown smear.
const FINEST_BARS_M: f32 = 0.07;
// The strongest ripples are nearly white, and how many times the light of a whole bar they need.
const LAMP_HOT: vec3<f32> = vec3<f32>(7.4, 5.9, 0.5);
const HOT_AFTER: f32 = 25.0;

// How bright the sky the pond mirrors is beside the fill light of the view. Rock, trees and the
// tower stand round the pond, so little of the bright low sky reaches it.
const SKY_PER_FILL: f32 = 1.6;

fn fresnel(cosine: f32) -> f32 {
    return 0.02 + 0.98 * pow(1.0 - saturate(cosine), 5.0);
}

// The surface's tilt at a point: the x and z of a normal whose y is 1.
// `across` and `down` say how far the point moves from one pixel to the next. Dividing all three by
// a number makes the ripples that many times larger.
fn ripple_tilt(at: vec2<f32>, across: vec2<f32>, down: vec2<f32>) -> vec2<f32> {
    let broad = textureSampleGrad(
        ripples,
        ripples_sampler,
        at / BROAD_REPEAT_M + pond.drift.xy,
        across / BROAD_REPEAT_M,
        down / BROAD_REPEAT_M,
    ).xy;
    let fine = textureSampleGrad(
        ripples,
        ripples_sampler,
        FINE_TURN * at / FINE_REPEAT_M + pond.drift.zw,
        FINE_TURN * across / FINE_REPEAT_M,
        FINE_TURN * down / FINE_REPEAT_M,
    ).xy;
    // A row vector times the matrix turns back.
    return (broad * 2.0 - 1.0) + FINE_SHARE * ((fine * 2.0 - 1.0) * FINE_TURN);
}

// The frame of waves that head `heading`: across them and along their way, as columns.
fn wave_frame(heading: vec2<f32>) -> mat2x2<f32> {
    return mat2x2<f32>(vec2<f32>(heading.y, -heading.x), heading);
}

// The tilt of one reading of the map whose waves head `heading` and have come `travelled` repeats.
fn travelling_tilt(
    at: vec2<f32>,
    across: vec2<f32>,
    down: vec2<f32>,
    heading: vec2<f32>,
    repeat_m: f32,
    travelled: f32,
) -> vec2<f32> {
    let turn = wave_frame(heading);
    let texel = textureSampleGrad(
        ripples,
        ripples_sampler,
        at * turn / repeat_m - vec2<f32>(0.0, travelled),
        across * turn / repeat_m,
        down * turn / repeat_m,
    ).xy;
    return turn * (texel * 2.0 - 1.0);
}

fn long_waves(at: vec2<f32>, across: vec2<f32>, down: vec2<f32>) -> vec2<f32> {
    let heading = LONG_SWERVE * pond.downwind;
    return travelling_tilt(at, across, down, heading, BROAD_REPEAT_M, pond.waves.x);
}

// The surface's tilt at a point before the waves' height there: all of it for the eye, and the
// part that the lamp's light breaks on.
struct SurfaceTilt {
    eye: vec2<f32>,
    lamp: vec2<f32>,
}

fn surface_tilt(at: vec2<f32>, across: vec2<f32>, down: vec2<f32>) -> SurfaceTilt {
    if pond.breeze > 0.0 {
        let broad = long_waves(at, across, down);
        let heading = SHORT_SWERVE * pond.downwind;
        let fine = travelling_tilt(at, across, down, heading, FINE_REPEAT_M, pond.waves.y);
        return SurfaceTilt(broad + FINE_SHARE * fine, broad);
    }
    let still = ripple_tilt(at, across, down);
    return SurfaceTilt(still, still);
}

// `surface_tilt(..).lamp` alone, without the reading that only the eye needs.
fn lamp_tilt(at: vec2<f32>, across: vec2<f32>, down: vec2<f32>) -> vec2<f32> {
    if pond.breeze > 0.0 {
        return long_waves(at, across, down);
    }
    return ripple_tilt(at, across, down);
}

// How deep in a gust a place is: 0 in the calm, 1 in the middle of a patch 5 to 15 m wide. The
// patches wander downwind.
fn gust_at(at: vec2<f32>) -> f32 {
    let place = at * wave_frame(pond.downwind);
    let moved = 2.0 * PI * pond.gusts;
    let sum = sin(dot(place, GUST_WAVE_1) - moved.x)
        + sin(dot(place, GUST_WAVE_2) - moved.y)
        + sin(dot(place, GUST_WAVE_3) - moved.z);
    return smoothstep(-0.4, 1.4, sum);
}

// How high the waves stand at a place, as a share of the map's own height.
fn wave_height(at: vec2<f32>, depth_m: f32) -> f32 {
    if pond.breeze <= 0.0 {
        return 1.0;
    }
    let rim = mix(RIM_HEIGHT, 1.0, smoothstep(0.0, RIM_DEPTH_M, depth_m));
    return pond.breeze * mix(CALM_HEIGHT, GUST_HEIGHT, gust_at(at)) * rim;
}

// The slow swell that breaks the lamp's path into bars.
fn swell_tilt(at: vec2<f32>, across: vec2<f32>, down: vec2<f32>) -> vec2<f32> {
    if pond.breeze > 0.0 {
        return travelling_tilt(at, across, down, pond.downwind, PATH_REPEAT_M, pond.waves.z);
    }
    let swell = textureSampleGrad(
        ripples,
        ripples_sampler,
        FINE_TURN * at / PATH_REPEAT_M + pond.drift.xy,
        FINE_TURN * across / PATH_REPEAT_M,
        FINE_TURN * down / PATH_REPEAT_M,
    ).xy;
    return (swell * 2.0 - 1.0) * FINE_TURN;
}

// The tilts that carry the lamp's light: the ripples in xy, the swell in zw.
struct LampRipples {
    tilts: vec4<f32>,
    lost: f32,
}

// Ripples a whole number of octaves larger, mixed from the two nearest sizes and kept as steep.
fn lamp_ripples(
    at: vec2<f32>,
    across: vec2<f32>,
    down: vec2<f32>,
    tilt: vec2<f32>,
    pixel_m: f32,
) -> LampRipples {
    let octave = log2(max(pixel_m / FINEST_BARS_M, 1.0));
    if octave <= 0.0 {
        return LampRipples(vec4<f32>(tilt, swell_tilt(at, across, down)), lost_variance(pixel_m));
    }
    let small = exp2(-floor(octave));
    let large = 0.5 * small;
    let part = fract(octave);
    let mixed = mix(
        vec4<f32>(
            lamp_tilt(at * small, across * small, down * small),
            swell_tilt(at * small, across * small, down * small),
        ),
        vec4<f32>(
            lamp_tilt(at * large, across * large, down * large),
            swell_tilt(at * large, across * large, down * large),
        ),
        part,
    );
    let steepness = inverseSqrt((1.0 - part) * (1.0 - part) + part * part);
    return LampRipples(mixed * steepness, lost_variance(FINEST_BARS_M));
}

// The lamp's ripples where the waves stand `height` high. In a breeze they stay gentler than the
// eye's, and no higher than the map's own.
fn at_height(found: LampRipples, height: f32) -> LampRipples {
    var share = 1.0;
    if pond.breeze > 0.0 {
        share = LAMP_WAVE_SHARE * min(height, 1.0);
    }
    let tilts = vec4<f32>(found.tilts.xy * share, found.tilts.zw);
    return LampRipples(tilts, found.lost * share * share);
}

// The variance of the ripples a pixel this wide can no longer show. The map's smaller steps have
// flattened them, so they widen the highlights instead.
fn lost_variance(pixel_m: f32) -> f32 {
    let width = pixel_m / HALF_LOST_M;
    return TILT_VARIANCE * width * width / (1.0 + width * width);
}

fn mirrored_sky(eye_ray: vec3<f32>, normal: vec3<f32>) -> vec3<f32> {
    let up = max(reflect(-eye_ray, normal).y, 0.0);
    let sky = mix(pond.horizon, pond.zenith, pow(up, ZENITH_EASE));
    // The view's own fill is the light its sky gives.
    let fill = dot(lights.ambient_color.rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    return pond.sky_share * SKY_PER_FILL * fill * view.exposure * sky;
}

// How dense tilts are at `off` from the middle of a spread with these variances.
fn tilt_density(off: vec2<f32>, variance: vec2<f32>) -> f32 {
    return exp(-0.5 * dot(off, off / variance)) / (2.0 * PI * sqrt(variance.x * variance.y));
}

// The lamp in the ripples: the share of the surface here that is tilted so that it throws the
// lamp's light into the eye.
fn lamp_path(
    place: vec3<f32>,
    eye_ray: vec3<f32>,
    ripples_here: LampRipples,
) -> vec3<f32> {
    let foot = place.y + COLUMN_FOOT_M;
    // Unknown or below the water: there is nothing to mirror.
    if pond.lamp.y <= foot || eye_ray.y <= 0.0 {
        return vec3<f32>(0.0);
    }
    // The point of the column that still water would show here.
    let run = dot(place.xz - pond.lamp.xz, eye_ray.xz) / max(dot(eye_ray.xz, eye_ray.xz), 1e-6);
    let height = clamp(place.y + run * eye_ray.y, foot, pond.lamp.y);
    let climbed = (height - foot) / (pond.lamp.y - foot);
    let column = mix(COLUMN_FOOT_SHARE, 1.0, climbed * climbed);
    let way = vec3<f32>(pond.lamp.x, height, pond.lamp.z) - place;
    let distance_2 = dot(way, way);
    let lamp_ray = way * inverseSqrt(distance_2);
    let facet = normalize(eye_ray + lamp_ray);
    let wanted = facet.xz / facet.y;
    let ahead = eye_ray.xz / max(length(eye_ray.xz), 1e-4);
    let aside = vec2<f32>(-ahead.y, ahead.x);
    let middle = vec2<f32>(dot(wanted, ahead), dot(wanted, aside));
    let ripple = vec2<f32>(
        dot(ripples_here.tilts.xy + PATH_LENGTH * ripples_here.tilts.zw, ahead),
        dot(RIPPLES_ACROSS * ripples_here.tilts.xy + PATH_WIDTH * ripples_here.tilts.zw, aside),
    );
    let gains = vec2<f32>(
        1.0 + PATH_LENGTH * PATH_LENGTH,
        RIPPLES_ACROSS * RIPPLES_ACROSS + PATH_WIDTH * PATH_WIDTH,
    );
    let own = vec2<f32>(LAMP_SPREAD * LAMP_SPREAD);
    let whole = own + TILT_VARIANCE * gains;
    let bars = tilt_density(
        middle - ripple,
        own + ripples_here.lost * vec2<f32>(1.0, RIPPLES_ACROSS * RIPPLES_ACROSS),
    );
    let share = mix(bars, tilt_density(middle, whole), SHEEN_SHARE);
    let panes = PANES_M2 * sqrt(max(1.0 - lamp_ray.y * lamp_ray.y, 0.0)) / distance_2;
    let facing = facet.y * facet.y;
    let bounced = column * fresnel(dot(eye_ray, facet)) * share * panes
        / (4.0 * max(eye_ray.y, 0.05) * facing * facing);
    let light = pond.lamp_strength * bounced;
    let shown = 1.0 - exp(-light);
    let hot = 1.0 - exp(-light / HOT_AFTER);
    return (mix(LAMP_EDGE, LAMP_CORE, shown) + hot * (LAMP_HOT - LAMP_CORE)) * shown;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
@if(VISIBILITY_RANGE_DITHER)
    visibility_range_dither(in.position, in.visibility_range_dither);

    let at = in.world_position.xz;
    let across = dpdx(at);
    let down = dpdy(at);
    let pixel_m = max(length(across), length(down));
    var depth_m = FULL_DEPTH_M;
@if(VERTEX_COLORS)
    depth_m = in.color.a * FULL_DEPTH_M;

    let height = wave_height(at, depth_m);
    var surface = SurfaceTilt(vec2<f32>(0.0), vec2<f32>(0.0));
    if pixel_m < LARGEST_RIPPLE_M {
        surface = surface_tilt(at, across, down);
    }
    let tilt = surface.eye * height;
    let lost = lost_variance(pixel_m) * height * height;
    let normal = normalize(vec3<f32>(tilt.x, 1.0, tilt.y));

    let murk = 1.0 - exp(-MURK_PER_M * depth_m);

    var pbr_input = pbr_input_from_standard_material(in, is_front);
    pbr_input.N = normal;
    pbr_input.clearcoat_N = normal;
    pbr_input.material.base_color = vec4<f32>(mix(SHALLOW_WATER, DEEP_WATER, murk) * murk, murk);
    pbr_input.material.perceptual_roughness = max(LEAST_ROUGHNESS, sqrt(sqrt(2.0 * lost)));

    let mirror = fresnel(dot(normal, pbr_input.V));
    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    var light = out.color.rgb + mirrored_sky(pbr_input.V, normal) * mirror;
    // By day the lamp is out, and its ripples would be read for nothing.
    if pond.lamp_strength > 0.0 {
        let found = lamp_ripples(at, across, down, surface.lamp, pixel_m);
        light += lamp_path(in.world_position.xyz, pbr_input.V, at_height(found, height));
    }
    out.color = vec4<f32>(light, mix(murk, 1.0, mirror));
    // Bevy's fog adds its whole colour, but the bed under clear water has its own fog already: the
    // water takes only its share.
@if(DISTANCE_FOG)
    out.color = vec4<f32>(out.color.rgb / out.color.a, out.color.a);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
@if(DISTANCE_FOG)
    out.color = vec4<f32>(out.color.rgb * out.color.a, out.color.a);
    return out;
}
