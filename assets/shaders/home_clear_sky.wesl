// The sky behind the sea of clouds at Clouds Ultra (home/art/weather/clear_sky.rs), by day, at dusk, by night and in
// the storm. Every part of it is computed from the ray, so it is as sharp as the window and stands still while the
// camera turns.
//
// `plain_sky` is the sky without anything in it. Far cloud fades into it (home_cloud_sea.wesl), so the two can never
// show a seam. The sun or the moon, the stars, the Scar and a breath of the highest cloud stand in it, and
// below the horizon lies the dark that shows through the gaps of the sea.
//
// The islands far out stand in this sky's light and air (`in_weather`): with OUTLYING_LAND this is the shader of the
// shelves of rock (home/art/weather/outlying.rs). The painted islands' own shader is plain WGSL, which cannot import,
// so table_clouds.wgsl repeats everything from `PlainSky` to `in_weather`, letter for letter.
//
// Colours are linear light before tonemapping.

import bevy_pbr::render::mesh_view_bindings::view;

// The colours of an hour: a clear sky's and a storm's, on the side away from the sun and on the sun's.
struct PlainSky {
    horizon_away: vec4<f32>,
    horizon_sunward: vec4<f32>,
    middle_away: vec4<f32>,
    middle_sunward: vec4<f32>,
    zenith_away: vec4<f32>,
    zenith_sunward: vec4<f32>,
    storm_away: vec4<f32>,
    storm_sunward: vec4<f32>,
    storm_above: vec4<f32>,
}

// Keep in step with `ClearSkyUniform` in clear_sky.rs.
struct ClearSky {
    // Toward the sun or the moon, and how much of the storm's overcast stands in the clear sky's place.
    sun: vec4<f32>,
    plain: PlainSky,
    // The light round the sun or the moon, and its disc: none while it stands under the horizon.
    halo_rgb: vec4<f32>,
    disc_rgb: vec4<f32>,
    // The light in the highest cloud, and the dark below the horizon.
    veil_rgb: vec4<f32>,
    deep_rgb: vec4<f32>,
    // How bright the stars and the Scar are; the rest unused.
    night: vec4<f32>,
    // The light on the islands far out, as a share of a fair noon's.
    land_rgb: vec4<f32>,
    // Metres in which the air takes 63 percent of a colour; how closed the upper cloud is; the rest unused.
    air: vec4<f32>,
}

@group(3) @binding(3) var<uniform> clear: ClearSky;

// 1 at `near` and below, 0 at `far` and above.
fn falling(near: f32, far: f32, x: f32) -> f32 {
    return 1.0 - smoothstep(near, far, x);
}

// ---- The plain sky ---------------------------------------------------------------------------------------

// The sine of the lowest height the sky's colours are taken at: under it stands the same colour.
const LOWEST_SKY: f32 = 0.012;

// 1 where `ray` bears toward the sun, -1 where it bears away from it.
fn toward_sun(ray: vec3<f32>, sun: vec4<f32>) -> f32 {
    return dot(ray.xz, sun.xz) / max(length(ray.xz) * length(sun.xz), 1.0e-4);
}

fn plain_fair(ray: vec3<f32>, sun: vec4<f32>, sky: PlainSky) -> vec3<f32> {
    let y = max(ray.y, LOWEST_SKY);
    let sunward = smoothstep(-0.6, 1.0, toward_sun(ray, sun)) * falling(0.75, 1.0, y);
    let horizon = mix(sky.horizon_away.rgb, sky.horizon_sunward.rgb, sunward);
    let middle = mix(sky.middle_away.rgb, sky.middle_sunward.rgb, sunward);
    let zenith = mix(sky.zenith_away.rgb, sky.zenith_sunward.rgb, sunward);
    return mix(mix(horizon, middle, 1.0 - exp(-17.0 * y)), zenith, 1.0 - exp(-2.6 * y));
}

// A pale strip low down and dark slate above it.
fn plain_storm(ray: vec3<f32>, sun: vec4<f32>, sky: PlainSky) -> vec3<f32> {
    let low = mix(sky.storm_away.rgb, sky.storm_sunward.rgb, smoothstep(0.1, 1.0, toward_sun(ray, sun)));
    return mix(low, sky.storm_above.rgb, smoothstep(0.02, 0.17, max(ray.y, LOWEST_SKY)));
}

// The sky without anything in it: what distance turns a cloud into. `sun` as in `ClearSky`.
fn plain_sky(ray: vec3<f32>, sun: vec4<f32>, sky: PlainSky) -> vec3<f32> {
    return mix(plain_fair(ray, sun, sky), plain_storm(ray, sun, sky), sun.w);
}

// ---- The air --------------------------------------------------------------------------------------------

// The share of a colour that the air takes on `t` metres, where it takes 63 percent in `reach_m`. It is thinner
// higher up, `y` metres over the city: the upper cloud and the towers' tops stay clear longer.
fn air_share(t: f32, y: f32, reach_m: f32, closed: f32) -> f32 {
    let reach = reach_m * (1.0 + mix(0.00055, 0.0015, closed) * max(y, 0.0));
    return 1.0 - exp(-max(0.0, t - 1100.0) / reach);
}

// An island below the city, `from_eye` away and painted in a fair noon's light, as the hour and the weather show it.
fn in_weather(painted: vec3<f32>, from_eye: vec3<f32>) -> vec3<f32> {
    let t = length(from_eye);
    let air = air_share(t, 0.0, clear.air.x, clear.air.y);
    return mix(painted * clear.land_rgb.rgb, plain_sky(from_eye / t, clear.sun, clear.plain), air);
}

// ---- Noise ----------------------------------------------------------------------------------------------

// Integer lattice points to 0..1. A floating-point hash can give one corner two values on either side of a cell.
// This noise is table_clouds.wgsl's, which is plain WGSL and cannot be imported.
fn hash21(p: vec2<f32>) -> f32 {
    let cell = vec2<u32>(vec2<i32>(p));
    let state = cell.x * 1597334677u + cell.y * 3812015801u + 2891336453u;
    let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return f32((word >> 22u) ^ word) * (1.0 / 4294967296.0);
}

fn value_noise(p: vec2<f32>) -> f32 {
    let cell = floor(p);
    let f = p - cell;
    let u = f * f * (3.0 - 2.0 * f);
    let top = mix(hash21(cell), hash21(cell + vec2<f32>(1.0, 0.0)), u.x);
    let bottom = mix(hash21(cell + vec2<f32>(0.0, 1.0)), hash21(cell + vec2<f32>(1.0, 1.0)), u.x);
    return mix(top, bottom, u.y);
}

fn fbm(p: vec2<f32>, octaves: i32) -> f32 {
    var sum = 0.0;
    var amplitude = 0.5;
    var q = p;
    for (var i = 0; i < octaves; i++) {
        sum += amplitude * value_noise(q);
        q = vec2<f32>(0.8 * q.x - 0.6 * q.y, 0.6 * q.x + 0.8 * q.y) * 2.03 + vec2<f32>(17.1, 9.2);
        amplitude *= 0.5;
    }
    return sum;
}

// ---- What stands in it ----------------------------------------------------------------------------------

// The cosines of the disc's edge, 0.75 to 1.05 degrees from its middle.
const DISC_INSIDE: f32 = 0.99991433;
const DISC_OUTSIDE: f32 = 0.99983209;

// The sun or the moon, with the light round it.
fn sun_or_moon(ray: vec3<f32>) -> vec3<f32> {
    let mu = min(dot(ray, clear.sun.xyz), 1.0);
    let halo = 0.6 * exp((mu - 1.0) * 26.0) + 0.6 * exp((mu - 1.0) * 320.0);
    return clear.halo_rgb.rgb * halo + clear.disc_rgb.rgb * smoothstep(DISC_OUTSIDE, DISC_INSIDE, mu);
}

// A star is never drawn narrower than this many pixels, and spreads the same light: one that fell between two
// pixels would flicker as the camera turns.
const STAR_LEAST_PIXELS: f32 = 1.0;

// One layer of stars: a grid of cells round the eye, some of which hold a star.
struct StarField {
    // How many cells the sky is away.
    cells: f32,
    // The share of cells without a star; the angle at which a star's light has fallen to 37 percent; its light.
    empty: f32,
    size: f32,
    light: f32,
}

// At most one star stands in each cell. `pixel` is the angle between two pixels.
fn stars_of(field: StarField, ray: vec3<f32>, pixel: f32) -> vec3<f32> {
    let place_in_sky = ray * field.cells;
    let cell = floor(place_in_sky);
    let column = cell.x + 157.0 * cell.z;
    let bright = smoothstep(field.empty, 1.0, hash21(vec2<f32>(column, cell.y + 911.0)));
    if bright <= 0.0 {
        return vec3<f32>(0.0);
    }
    let place = vec3<f32>(
        hash21(vec2<f32>(column + 31.0, cell.y - 57.0)),
        hash21(vec2<f32>(column + 62.0, cell.y - 114.0)),
        hash21(vec2<f32>(column + 93.0, cell.y - 171.0)),
    );
    let star = normalize(cell + vec3<f32>(0.25) + 0.5 * place);
    let away = length(cross(ray, star));
    let wide = max(field.size, STAR_LEAST_PIXELS * pixel);
    let kept = field.size * field.size / (wide * wide);
    let near = away / wide;
    let glow = kept * exp(-near * near) + 0.03 * exp(-away / (3.5 * field.size));
    let warm = hash21(vec2<f32>(cell.y + 5.0, cell.x - 9.0));
    let tint = mix(vec3<f32>(0.70, 0.85, 1.25), vec3<f32>(1.10, 0.95, 0.75), warm);
    // A star can lie across its cell's border. It ends there softly: a hard cut would flicker.
    let inside = 0.5 - abs(place_in_sky - cell - vec3<f32>(0.5));
    let uncut = smoothstep(0.0, wide * field.cells, min(min(inside.x, inside.y), inside.z));
    return tint * (field.light * bright * bright * glow * uncut);
}

// Few bright stars and many faint ones, none in the haze of the horizon.
fn stars(ray: vec3<f32>, pixel: f32) -> vec3<f32> {
    let few = StarField(62.0, 0.90, 0.00125, 1.0);
    let many = StarField(118.0, 0.80, 0.00075, 0.45);
    return (stars_of(few, ray, pixel) + stars_of(many, ray, pixel)) * smoothstep(0.02, 0.11, ray.y);
}

// The thin ring of light in the night sky, in the painted sky's place.
fn scar(ray: vec3<f32>, pixel: f32) -> vec3<f32> {
    let away = abs(ray.y - 0.095 + 0.035 * ray.x);
    let line = 0.32 * falling(0.0007, 0.0007 + max(0.0011, pixel), away) + 0.09 * exp(-145.0 * away);
    return vec3<f32>(0.71, 0.79, 0.93) * line;
}

// The highest cloud: a breath of white with soft edges, never more than an eighth.
fn high_veil(ray: vec3<f32>) -> f32 {
    let reach = 1.0 / (max(ray.y, 0.0) + 0.22);
    let p = vec2<f32>(0.88 * ray.x + 0.47 * ray.z, 0.88 * ray.z - 0.47 * ray.x) * reach;
    let bend = fbm(p * 0.6 + vec2<f32>(3.1, 8.7), 3);
    let white = fbm(vec2<f32>(p.x * 0.8 + 21.0, p.y * 1.5 + 1.3 * bend + 4.0), 4);
    return 0.13 * smoothstep(0.36, 0.80, white) * smoothstep(0.02, 0.14, ray.y);
}

// How the storm's overcast is lighter and darker from place to place.
fn overcast_folds(ray: vec3<f32>) -> f32 {
    let reach = 0.8 / (max(ray.y, 0.0) + 0.25);
    let soft = fbm(ray.xz * reach + vec2<f32>(3.0, 7.0), 3) - 0.44;
    return 1.0 + 0.7 * soft * smoothstep(0.0, 0.15, ray.y);
}

// The whole sky along `ray`. `pixel` is the angle between two pixels.
fn sky_along(ray: vec3<f32>, pixel: f32) -> vec3<f32> {
    let fair = plain_fair(ray, clear.sun, clear.plain)
        + stars(ray, pixel) * clear.night.x
        + sun_or_moon(ray)
        + clear.veil_rgb.rgb * high_veil(ray)
        + scar(ray, pixel) * clear.night.y;
    let storm = plain_storm(ray, clear.sun, clear.plain) * overcast_folds(ray);
    return mix(mix(fair, storm, clear.sun.w), clear.deep_rgb.rgb, smoothstep(0.03, 0.30, -ray.y));
}

// Bevy's mesh vertex stage gives the card's place in the world.
struct Surface {
    @location(0) world_position: vec4<f32>,
}

@if(!OUTLYING_LAND)
@fragment
fn clear_sky(surface: Surface) -> @location(0) vec4<f32> {
    let ray = normalize(surface.world_position.xyz - view.world_position);
    let pixel = max(length(dpdx(ray)), length(dpdy(ray)));
    return vec4<f32>(sky_along(ray, pixel), 1.0);
}

struct Land {
    @location(0) world_position: vec4<f32>,
    @location(5) color: vec4<f32>,
}

@if(OUTLYING_LAND)
@fragment
fn outlying_land(land: Land) -> @location(0) vec4<f32> {
    return vec4<f32>(in_weather(land.color.rgb, land.world_position.xyz - view.world_position), 1.0);
}
