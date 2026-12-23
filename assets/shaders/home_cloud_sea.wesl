// Clouds Ultra: one world of clouds round Rock City, marched in one go (home/art/weather/sea.rs). It takes the
// place of every cloud layer of home_weather.wesl, whose camera, steam and targets it shares.
//
// - The sea under the city and the towers of the ring are a height field (`Ground`): one top for each place.
// - The upper cloud is a slab (`Slab`): an underside and a top for each place. In the storm it closes and vaults
//   over the city, above every camera.
// - The cloud is the soft union of the two, so a tower that meets the upper cloud opens into it: its anvil.
// - A body of fog hides the lower edge of the island and the waterfall's end (`fog_top`). The veils between the
//   clouds and the storm's rain are thin air.
//
// Round the city the air is clear but in the storm (`is_clear_air`). A ray's way through it costs no march: a
// pixel of the city has no cloud before it, and any other ray starts where it leaves that air.
//
// The march hops through clear air: the maps keep a slope limit, so a height above a top is a safe way. Where
// there is cloud its steps are a few metres near the camera and a small share of the distance far off. The maps
// come from tools/bake_cloud_sea.py, whose head says what each channel holds.
//
// Metres, Y up, from the city root (x east, z south). Colours are linear light before tonemapping.

import super::home_weather::{
    weather, depth_texture, Ray, Marched, NO_SURFACE, pixel_ndc, camera_ray, surface_distance, view_depth,
    tile_jitter, pixel_jitter, steam_along, march_output,
};
import super::home_clear_sky::{PlainSky, plain_sky, air_share, falling};

// Keep in step with `SeaUniform` in sea.rs.
struct Sea {
    // Toward the sun, and how much of the storm's overcast stands in the clear sky's place.
    sun: vec4<f32>,
    // The light of a sunlit top; the sky's on a high top; what is left in the valleys; what is left under the
    // upper cloud.
    sun_rgb: vec4<f32>,
    sky_rgb: vec4<f32>,
    low_rgb: vec4<f32>,
    under_rgb: vec4<f32>,
    // The sky behind, which distance turns a cloud into.
    plain: PlainSky,
    // How far the wind has carried the clouds (x, z), and the ring's turn as its cosine and sine.
    drift_turn: vec4<f32>,
    // The weights of the ring maps' four storm values.
    storm_keys: vec4<f32>,
    // Seconds; metres the storm adds to the sea's tops; how much taller they stand; the storm itself, 0 to 1.
    time_growth: vec4<f32>,
    // Extinction per metre in a core of the sea and of the upper cloud, and in the thickest rain; how closed the
    // upper cloud is.
    density: vec4<f32>,
    // Metres in which the air takes 63 percent of a colour; unused; 1 where the outline map belongs to the shown
    // city; unused.
    air: vec4<f32>,
    // The lightning inside the fog under the island: its place on the map (x, z), how strong its first core glows (y) and
    // how many metres out that ends (w). Then its light, and how strong its second core glows. Both are 0 between flashes.
    flash: vec4<f32>,
    flash_rgb: vec4<f32>,
}

@group(1) @binding(0) var<uniform> sea: Sea;
@group(1) @binding(1) var heads: texture_3d<f32>;
@group(1) @binding(2) var repeating: sampler;
@group(1) @binding(3) var cloud_map: texture_2d<f32>;
@group(1) @binding(4) var ring_tops: texture_2d<f32>;
@group(1) @binding(5) var ring_deck: texture_2d<f32>;
@group(1) @binding(6) var ring_extra: texture_2d<f32>;
@group(1) @binding(7) var island_outline: texture_2d<f32>;
@group(1) @binding(8) var clamped: sampler;

// ---- The march's budget --------------------------------------------------------------------------------

const MOST_STEPS: i32 = 320;
// The last quarter of the steps shares out what is left of the ray, so that none stops short of the sky.
const LAST_STEPS: i32 = 80;
// A step in cloud: at least this many metres, or this share of the distance near and far.
const STEP_LEAST_M: f32 = 2.5;
// Through this much cloud no sun comes.
const OPAQUE_DEPTH: f32 = 9.0;
const STEP_NEAR_SHARE: f32 = 0.0036;
const STEP_FAR_SHARE: f32 = 0.0020;
// The world ends here, and begins to melt into the sky before.
const SEA_REACH_M: f32 = 12500.0;
const SEA_FADE_M: f32 = 8500.0;
// No cloud stands higher or lower.
const SEA_HIGHEST_M: f32 = 3250.0;
const SEA_LOWEST_M: f32 = -312.0;

// ---- The maps' own measures (tools/bake_cloud_sea.py) ---------------------------------------------------

const FIELD_TILE_M: f32 = 6144.0;
const FIELD_TEXEL_M: f32 = 6.0;
const FIELD_STEEPEST: f32 = 2.6;
const FIELD_SHIFT_M: vec2<f32> = vec2<f32>(2400.0, 3840.0);
const RING_HALF_M: f32 = 12288.0;
const RING_TEXEL_M: f32 = 24.0;
const HEADS_SIDE: f32 = 128.0;
const OUTLINE_HALF_M: f32 = 2048.0;
// The heights of the four outlines.
const OUTLINE_PLANES_M: vec4<f32> = vec4<f32>(-105.0, -55.0, 2.0, 60.0);

// The shares of a height that are a safe way: 1 / sqrt(1 + slope^2) for the towers' limit of 5.5, and for the
// upper cloud's cover limit of 1 / 420 a metre, alone and where the vault climbs too.
const TOWER_HOP: f32 = 0.178;
const DECK_HOP: f32 = 0.48;
const VAULT_HOP: f32 = 0.26;
// The sea's hop at its own slope limit, for the room its heads need.
const SEA_HOP: f32 = 0.36;

// ---- The shape ------------------------------------------------------------------------------------------

const SEA_BASE_M: f32 = -300.0;
// The most the heads add to the sea's surface, and how many times that a tower's do.
const HEADS_MOST_M: f32 = 46.0;
const TOWER_ROOM: f32 = 2.7;
const TOWER_HEADS: f32 = 2.1;
// The ring's maps are read from here outward.
const RING_FROM_M: f32 = 2300.0;
const DECK_FROM_M: f32 = 2700.0;
// The upper cloud's middle, and the vault that lifts it over the city between two distances.
const DECK_MIDDLE_M: f32 = 850.0;
const VAULT_FROM_M: f32 = 4100.0;
const VAULT_TO_M: f32 = 2500.0;
const VAULT_LIFT_M: f32 = 2200.0;
// Home's camera looks at places inside this box, a half to each side of its middle, and never flatter than this slope
// (the layout's `watch_bounds_m`, which hold `bounds_m` too, and the orbit's `min_pitch`).
const SIGHT_MIDDLE_M: vec2<f32> = vec2<f32>(450.0, 0.0);
const SIGHT_BOX_M: vec2<f32> = vec2<f32>(1050.0, 400.0);
const LOWEST_SIGHT: f32 = 0.2125;
// So often `clear_until` halves what it does not know yet: within 0.2 m at the longest ray, less than a step.
const CLEAR_WAY_HALVINGS: i32 = 16;
// The veils between the clouds end here.
const VEIL_TOP_M: f32 = -170.0;
// The fog under the island. Its top never rises over a line round the island, here every 15 degrees from the north by
// the west: it hides the rock's lower edge, and where the city is built into the cliff (its lowest part ends at
// -120.5 m) it stays at that height or just under it. The line follows one release of the city: a new one needs a new line.
const FOG_LINE_M: array<f32, 24> = array<f32, 24>(
    -52.0, -54.0, -57.0, -60.0, -64.0, -68.0, -84.0, -108.0, -123.0, -121.0, -112.0, -122.0,
    -120.0, -104.0, -100.0, -97.0, -74.0, -50.0, -46.0, -45.0, -45.0, -45.0, -48.0, -50.0);
const FOG_LINE_STEP: f32 = 0.2617994;
const FOG_HIGHEST_M: f32 = -45.0;
const FOG_FLOOR_M: f32 = -300.0;
// So far from the city's rim it lies level at this height. From FOG_TORN_M outward the noise tears it, and past FOG_REACH_M
// there is none.
const FOG_LEVEL_AT_M: f32 = 220.0;
const FOG_BANK_M: f32 = -131.0;
const FOG_TORN_M: f32 = 230.0;
const FOG_REACH_M: f32 = 830.0;
// No hole opens nearer to the rim than this.
const FOG_CLOSED_M: f32 = 250.0;
// Nearer than FOG_DIPS_M a hole is only a dip toward FOG_DIP_M with fog at its bottom: through a deeper one the dark
// under the clouds shows with a hard rim. From FOG_OPEN_M on it goes right through.
const FOG_DIP_M: f32 = -190.0;
const FOG_DIPS_M: f32 = 350.0;
const FOG_OPEN_M: f32 = 520.0;
// Extinction per metre under its soft top.
const FOG_EXTINCTION: f32 = 0.2;
// The share of the height over its highest line that is a safe way to it.
const FOG_HOP: f32 = 0.5;
// The least that the noise adds to the tearing: the hops count on it.
const FOG_LEAST_HOLE: f32 = -0.5;
// Metres a second that the fog's pattern moves: with the clouds to the east, and up as they boil.
const FOG_WIND: vec3<f32> = vec3<f32>(1.0, 0.4, 0.0);
// The island lies inside a box this wide and deep on each side.
const ISLAND_BOX_M: vec2<f32> = vec2<f32>(494.0, 398.0);
// Where the great waterfall goes into the fog: the middle of its water, and how high the fog stands there. The water
// ends at -209 m, in solid fog.
const FALL_AT_M: vec2<f32> = vec2<f32>(222.0, 322.0);
const FALL_FOG_M: f32 = -108.0;
// What a billow lets through of the lightning under it, and how deep a hollow in the fog's top is where that begins to
// grow, and where all of it comes through.
const FLASH_THROUGH_BILLOWS: f32 = 0.12;
const FLASH_HOLLOW_M: vec2<f32> = vec2<f32>(4.0, 38.0);
// How far the lightning's second core stands beside the first, and how far it reaches, as shares of the first's reach.
const FLASH_SECOND_AT: f32 = 0.65;
const FLASH_SECOND_REACH: f32 = 0.7;

// What no gap reaches: nothing here to hop to.
const NOWHERE_M: f32 = 1500.0;

// The sea and the towers over one place.
struct Ground {
    top: f32,
    // Turns a height under the top into a true depth.
    cosine: f32,
    torn: f32,
    // 0 a small puff, 1 a great cloud.
    size: f32,
    // 0 the sea, 1 a tower.
    tower: f32,
    // A safe way to it from the point it was asked for, less its heads.
    gap: f32,
    // The ring's extra map here, for the upper cloud over the same place.
    extra: vec4<f32>,
}

// The upper cloud over one place.
struct Slab {
    under: f32,
    over: f32,
    // 0 its edge, 1 closed, more over a tower.
    cover: f32,
    rain: f32,
    // The share of the height to it that is a safe way.
    hop: f32,
}

// The cloud at a point.
struct Body {
    // Metres under the surface, negative outside.
    inside: f32,
    // Density, 0 to 1.
    rho: f32,
    // 1 on a head, 0 in the fold between heads.
    fold: f32,
    // 1 in the upper cloud, 0 in the sea and the towers.
    deck: f32,
    // 1 a thin sheet that the light goes through.
    veil: f32,
}

// Heads on heads: metres they add to the surface, where the folds are, and the fractal's threads.
struct Heads {
    add: f32,
    fold: f32,
    thread: f32,
}

// What a ray sees of the cloud world: its own light, the share of light that is the haze's, and what of the
// picture behind comes through.
struct SeaSeen {
    light: vec3<f32>,
    haze: f32,
    trans: f32,
}

fn closed() -> f32 {
    return sea.density.w;
}

fn drift() -> vec2<f32> {
    return sea.drift_turn.xy;
}

// The mip whose texels are as wide as what a texel of the picture spans here. `spot` is that width in metres.
fn mip(spot: f32, texel: f32) -> f32 {
    return max(0.0, log2(max(spot, 1.0e-6) / texel));
}

// The volume of heads, repeating every `tile` metres.
fn read_heads(place: vec3<f32>, tile: f32, spot: f32) -> vec4<f32> {
    return textureSampleLevel(heads, repeating, place / tile, mip(spot, tile / HEADS_SIDE));
}

// A place as the turning ring has it: its maps and its towers' heads turn as one stiff disc.
fn on_the_ring(place: vec2<f32>) -> vec2<f32> {
    let turn = sea.drift_turn.zw;
    return vec2<f32>(turn.x * place.x + turn.y * place.y, turn.x * place.y - turn.y * place.x);
}

fn read_ring(map: texture_2d<f32>, place: vec2<f32>, spot: f32) -> vec4<f32> {
    let uv = on_the_ring(place) / (2.0 * RING_HALF_M) + 0.5;
    return textureSampleLevel(map, clamped, uv, mip(spot, RING_TEXEL_M));
}

// Fair weather has no vault: over the city the sky is clear.
fn has_vault() -> bool {
    return sea.storm_keys.z + sea.storm_keys.w > 0.001;
}

// How far out a place lies in halves of the island: 1 is about its edge.
fn island_ellipse(place: vec2<f32>) -> f32 {
    return length(place / vec2<f32>(500.0, 410.0));
}

// The lid over the sea: well under the rim, so that the island floats, and rising farther out.
fn lid_rise(out: f32) -> f32 {
    return 40.0 * smoothstep(1.10, 1.45, out) + 230.0 * smoothstep(1.35, 3.2, out);
}

// The sea's heights bend toward this limit instead of being cut by it.
fn height_limit(place: vec2<f32>, slow: f32) -> f32 {
    let lid = 148.0 + lid_rise(island_ellipse(place));
    // Far out it only rounds the very highest: a storm's top would else be drawn out to a needle.
    return lid * (0.78 + 0.44 * slow) + 280.0 * smoothstep(2500.0, 3700.0, length(place));
}

fn bent(height: f32, limit: f32) -> f32 {
    let q = height / limit;
    return height / pow(1.0 + q * q * q, 1.0 / 3.0);
}

// ---- The two shapes over a place -------------------------------------------------------------------------

fn ground_at(p: vec3<f32>, spot: f32) -> Ground {
    let place = p.xz;
    let field_uv = (place - drift() + FIELD_SHIFT_M) / FIELD_TILE_M;
    let column = textureSampleLevel(cloud_map, repeating, field_uv, mip(spot, FIELD_TEXEL_M));
    let r = length(place);
    var extra = vec4<f32>(1.0, 0.0, 0.0, 0.5);
    var tower = -NOWHERE_M;
    if r > RING_FROM_M {
        tower = dot(sea.storm_keys, read_ring(ring_tops, place, spot));
        extra = read_ring(ring_extra, place, spot);
    } else if has_vault() {
        extra = read_ring(ring_extra, place, spot);
    }
    let slow = select(0.5, extra.a, r > RING_FROM_M);
    // Heights differ from one part of the sea to the next, more so far out and in the storm.
    let higher = extra.b * smoothstep(2700.0, 4200.0, r);
    let gain = (1.0 + 0.65 * higher * column.a) * sea.time_growth.z;
    var height = select(column.r, column.r * gain, column.r > 0.0);
    // The storm fills the gaps, it does not lift the tops: no common ceiling. Round the island is a moat of air.
    height += sea.time_growth.y * exp(-max(height, 0.0) / 190.0)
        - 46.0 * falling(1.02, 1.30, island_ellipse(place));
    if height > 0.0 {
        height = bent(height, height_limit(place, slow));
    }
    let steep = (1.0 / (column.g * column.g) - 1.0) * gain * gain;
    let sea_top = SEA_BASE_M + height;
    let sea_slope = FIELD_STEEPEST * gain;
    var sea_gap = (p.y - sea_top) / sqrt(1.0 + sea_slope * sea_slope);
    if height < 0.0 {
        sea_gap = max(sea_gap, -0.9 * height);
    }
    let sea_ground = Ground(sea_top, 1.0 / sqrt(1.0 + steep), column.b, column.a, 0.0,
        min(sea_gap, (p.y - SEA_BASE_M - tower) * TOWER_HOP), extra);
    if tower <= -60.0 {
        return sea_ground;
    }
    return with_tower(sea_ground, SEA_BASE_M + tower, p.y);
}

// The sea with a tower's top melted into it.
fn with_tower(ground: Ground, tower_top: f32, y: f32) -> Ground {
    let share = saturate(0.5 + 0.5 * (tower_top - ground.top) / 60.0);
    let top = mix(ground.top, tower_top, share) + 60.0 * share * (1.0 - share);
    return Ground(
        top,
        mix(ground.cosine, ground.extra.r, share),
        mix(ground.torn, 0.06, share),
        mix(ground.size, 1.0, share),
        share,
        min(ground.gap, (y - top) * TOWER_HOP),
        ground.extra,
    );
}

fn slab_at(place: vec2<f32>, extra: vec4<f32>, spot: f32) -> Slab {
    let r = length(place);
    if r < DECK_FROM_M && !has_vault() {
        return Slab(SEA_HIGHEST_M, -SEA_HIGHEST_M, -3.0, 0.0, DECK_HOP);
    }
    let cover = dot(sea.storm_keys, read_ring(ring_deck, place, spot));
    let middle = DECK_MIDDLE_M - 110.0 * closed() + 330.0 * (extra.a - 0.5)
        + VAULT_LIFT_M * falling(VAULT_TO_M, VAULT_FROM_M, r);
    let core = max(cover - 0.85, 0.0);
    // Down the neck of the tower on one side, nearly flat on the other: an anvil bears no hat.
    return Slab(
        middle - 105.0 * cover - 470.0 * core * core - 60.0 * core,
        middle + 105.0 * cover - 70.0 * core,
        cover,
        extra.g,
        select(DECK_HOP, VAULT_HOP, r < VAULT_FROM_M),
    );
}

// ---- The cloud -------------------------------------------------------------------------------------------

// Heads at five sizes. In the sea, `large` 0, they are about 216, 90, 58, 24 and 11 m wide. On the ring, `large` 1,
// about 430, 180, 110, 46 and 20 m, and `high` times as high: a big cloud has big bulges. `near_edge` is the depth
// under the bare surface: the small heads are read only where they can show.
fn heads_at(q: vec3<f32>, large: f32, high: f32, big: f32, torn: f32, near_edge: f32, detail: f32,
    spot: f32) -> Heads {
    let tile = mix(1080.0, 2150.0, large);
    let fine_tile = mix(288.0, 545.0, large);
    // Turned about two axes, so that no row of cells runs along the view.
    let turned = vec3<f32>(
        0.80 * q.x + 0.36 * q.y - 0.48 * q.z,
        -0.60 * q.x + 0.48 * q.y - 0.64 * q.z,
        0.80 * q.y + 0.60 * q.z);
    let a = read_heads(turned, tile, spot);
    var found = Heads(
        big * high * (mix(44.0, 54.0, large) * (a.r - 0.63) + mix(34.0, 60.0, large) * (a.g - 0.64)),
        0.45 * a.r + 0.55 * a.g,
        0.3);
    let d = near_edge + found.add;
    if d <= -30.0 * high || d >= 42.0 * high {
        return found;
    }
    let b = read_heads(vec3<f32>(q.x + 0.4 * q.z, q.y + 0.5 * q.x, q.z - 0.4 * q.x), fine_tile, spot);
    // Heads do not sit everywhere: some flanks stay smooth.
    let lively = 0.35 + 0.95 * smoothstep(0.40, 0.62, a.a);
    let small = (0.45 + 0.55 * big) * (1.0 - 0.6 * torn) * mix(1.0, high, 0.6);
    let little = mix(1.0, 0.80, large);
    found.add += small * lively * (23.0 * (b.r - 0.63) + little * 16.0 * (b.g - 0.64)
        + little * detail * 9.0 * (b.b - 0.65));
    found.add -= torn * 40.0 * (b.a - 0.34);
    found.thread = b.a;
    found.fold = mix(0.14, 0.26, large) * a.r + mix(0.20, 0.32, large) * a.g + 0.27 * b.r
        + mix(0.24, 0.10, large) * b.g + mix(0.15, 0.05, large) * mix(0.65, b.b, detail);
    return found;
}

// The heads at `p`: `ride` of them turn with the ring, the rest drift with the sea.
fn heads_of_both(p: vec3<f32>, ride: f32, tower_high: f32, big: f32, torn: f32, near_edge: f32, detail: f32,
    spot: f32) -> Heads {
    // The clouds boil upward.
    let y = p.y - 1.6 * sea.time_growth.x;
    var found = Heads(0.0, 0.68, 0.3);
    if ride < 1.0 {
        let drifted = p.xz - drift();
        found = heads_at(vec3<f32>(drifted.x, y, drifted.y), 0.0, 1.0, big, torn, near_edge, detail, spot);
    }
    if ride > 0.0 {
        let turned = on_the_ring(p.xz);
        let far = heads_at(vec3<f32>(turned.x, y, turned.y), 1.0, tower_high, 1.0, torn, near_edge, detail, spot);
        found.add = mix(found.add, far.add, ride);
        found.fold = mix(found.fold, far.fold, ride);
        found.thread = mix(found.thread, far.thread, ride);
    }
    return found;
}

// The cloud at `p`. `detail` fades the smallest heads out far off; `blur` is the step beyond three metres: no
// edge is made sharper than the steps can show.
fn body_at(p: vec3<f32>, ground: Ground, slab: Slab, detail: f32, blur: f32, spot: f32) -> Body {
    let from_top = (ground.top - p.y) * ground.cosine;
    let from_slab = min(p.y - slab.under, slab.over - p.y) * 0.92;
    // The tower and the upper cloud melt together over so many metres.
    let deck = saturate(0.5 + 0.5 * (from_slab - from_top) / 120.0);
    let bare = mix(from_top, from_slab, deck) + 120.0 * deck * (1.0 - deck);
    let ride = saturate(ground.tower + deck);
    let height = p.y - SEA_BASE_M;
    if bare <= -HEADS_MOST_M * mix(1.0, TOWER_ROOM, ride) || height <= -12.0 {
        return Body(bare, 0.0, 1.0, deck, 0.0);
    }
    let cover = slab.cover;
    let veil = deck * falling(0.35, 1.0, cover) * (1.0 - 0.75 * closed());
    let tall = ground.top - SEA_BASE_M;
    let rise = saturate(height / max(tall, 40.0));
    let foot = falling(0.06, 0.42, rise) * (1.0 - 0.7 * ground.tower);
    let torn = mix(max(ground.torn, foot), mix(0.95, 0.30, smoothstep(0.15, 1.0, cover)), deck);
    let tower_high = TOWER_HEADS * (1.0 - 0.8 * veil)
        * mix(1.0, mix(0.55, 1.0, smoothstep(0.8, 1.2, cover)), deck);
    let big = 0.30 + 0.70 * saturate(tall / 150.0);
    let bumps = heads_of_both(p, ride, tower_high, big, torn, bare, detail, spot);
    var inside = bare + bumps.add;
    var fold = bumps.fold;
    var thin = 1.0;
    if deck > 0.02 {
        let sheet = sheets_at(p, spot);
        inside += deck * sheet * mix(90.0, 130.0, closed());
        thin = mix(1.0, sheet_density(sheet, cover), deck);
        fold = mix(fold, saturate(0.64 + 0.5 * sheet), deck * mix(0.8, 0.35, smoothstep(0.6, 1.2, cover)));
    }
    let soft = mix(3.2, 34.0, torn) + deck * 34.0 * (1.0 - 0.7 * smoothstep(0.8, 1.4, cover)) + 80.0 * veil
        + (1.3 + 5.0 * deck) * blur;
    var rho = smoothstep(0.0, soft, inside) * mix(1.0, 0.42, torn * (1.0 - deck));
    // Threads of thin cloud hang about the edge, thickest on torn clouds.
    rho = max(rho, mix(0.05, 0.14, torn) * smoothstep(-13.0, 5.0, inside + 40.0 * (bumps.thread - 0.55)));
    rho *= smoothstep(-10.0, 26.0, height) * thin * under_the_lid(p, deck);
    return Body(inside, rho, fold, deck, veil);
}

// Long torn sheets in the upper cloud, across which the light changes: about -0.5 to 0.5.
fn sheets_at(p: vec3<f32>, spot: f32) -> f32 {
    let q = on_the_ring(p.xz);
    let y = p.y - 1.6 * sea.time_growth.x;
    let place = vec3<f32>((0.94 * q.x + 0.34 * q.y) / 3400.0, y / 1900.0, (0.94 * q.y - 0.34 * q.x) / 1300.0);
    return read_heads(place, 1.0, spot / 1300.0).a - 0.5;
}

// What is left of the extinction where the upper cloud is a veil.
fn sheet_density(sheet: f32, cover: f32) -> f32 {
    let thinned = mix(smoothstep(-0.10, 1.0, cover), smoothstep(-0.05, 0.95, cover), closed());
    let patchy = mix(smoothstep(-0.25, 0.22, sheet), 1.0,
        saturate(0.5 * closed() + smoothstep(0.6, 1.1, cover)));
    return thinned * patchy;
}

// What the camera leaves to the sea: near the island nothing may stand higher than the walkway's camera sees over,
// and farther out nothing of it (`deck` 0) may reach the lowest line of sight to the city or to the Fallow, which the
// Watch Stair looks at.
fn under_the_lid(p: vec3<f32>, deck: f32) -> f32 {
    let out = island_ellipse(p.xz);
    if out < 1.7 {
        let lid = -122.0 + lid_rise(out);
        return falling(lid - 4.0, lid + 12.0, p.y);
    }
    if length(p.xz) > RING_FROM_M {
        return 1.0;
    }
    let sight = sight_height(p.xz);
    return max(deck, falling(sight - 16.0, sight, p.y));
}

// The height over a place up to which `under_the_lid` leaves cloud where it asks for the lines of sight.
fn sight_height(place: vec2<f32>) -> f32 {
    return LOWEST_SIGHT * length(max(abs(place - SIGHT_MIDDLE_M) - SIGHT_BOX_M, vec2<f32>(0.0)));
}

// ---- The clear air round the city ------------------------------------------------------------------------

// Whether `p` lies where no cloud, rain, veil or fog can be: over every line of sight, and so over the lid at
// the island too, and inside the ring. This space is convex: between two places in it all is clear.
fn is_clear_air(p: vec3<f32>) -> bool {
    return !has_vault() && length(p.xz) < RING_FROM_M && p.y > sight_height(p.xz);
}

// How far along `ray` the clear air surely lasts on the way from `clear`, which lies in it, to `beyond`, which does
// not. The way may lead back toward the eye.
fn clear_until(ray: Ray, clear: f32, beyond: f32) -> f32 {
    var last_clear = clear;
    var first_unsure = beyond;
    for (var halving = 0; halving < CLEAR_WAY_HALVINGS; halving++) {
        let middle = 0.5 * (last_clear + first_unsure);
        if is_clear_air(ray.eye + ray.direction * middle) {
            last_clear = middle;
        } else {
            first_unsure = middle;
        }
    }
    return last_clear;
}

// `reach` without the clear air at either end. Nowhere if both ends lie in it.
fn past_clear_air(ray: Ray, reach: vec2<f32>) -> vec2<f32> {
    let from_clear = is_clear_air(ray.eye + ray.direction * reach.x);
    let to_clear = is_clear_air(ray.eye + ray.direction * reach.y);
    if from_clear && to_clear {
        return vec2<f32>(reach.y);
    }
    if from_clear {
        return vec2<f32>(clear_until(ray, reach.x, reach.y), reach.y);
    }
    if to_clear {
        return vec2<f32>(reach.x, clear_until(ray, reach.y, reach.x));
    }
    return reach;
}

// ---- Rain, veils and the fog under the island ----------------------------------------------------

// Rain between the upper cloud and the sea: streaks that lean with the wind and thin out on the way down.
fn rain_at(p: vec3<f32>, slab: Slab, spot: f32) -> f32 {
    let fallen = slab.under + 60.0 - p.y;
    if sea.density.z <= 0.0 || slab.rain < 0.01 || fallen < 0.0 {
        return 0.0;
    }
    let place = vec3<f32>((p.x + 0.16 * fallen) / 560.0, (p.y + 40.0 * sea.time_growth.x) / 5200.0,
        (p.z - 0.07 * fallen) / 560.0);
    let streak = 0.30 + 0.70 * smoothstep(0.36, 0.66, read_heads(place, 1.0, spot / 560.0).a);
    return sea.density.z * slab.rain * streak * smoothstep(0.0, 130.0, fallen) * smoothstep(-260.0, 60.0, p.y);
}

// Thin veils between the sea's clouds.
fn veil_at(p: vec3<f32>, spot: f32) -> f32 {
    let height = smoothstep(SEA_BASE_M - 8.0, SEA_BASE_M + 26.0, p.y)
        * falling(VEIL_TOP_M - 60.0, VEIL_TOP_M, p.y);
    if height <= 0.0 {
        return 0.0;
    }
    let place = p.xz - 1.25 * drift();
    let n = read_heads(vec3<f32>(place.x / 1500.0, p.y / 520.0, place.y / 900.0), 1.0, spot / 520.0);
    let sheet = smoothstep(0.44, 0.72, n.a);
    if sheet <= 0.0 {
        return 0.0;
    }
    let s = read_heads(vec3<f32>((place.x + 60.0 * n.r) / 610.0, p.y / 330.0, (place.y + 60.0 * n.g) / 390.0), 1.0,
        spot / 330.0);
    return height * 0.0085 * sheet * smoothstep(0.42, 0.78, s.a) * (1.0 + 2.0 * sea.time_growth.w);
}

// Metres to the island's outline at the four heights, negative inside.
fn outlines_at(place: vec2<f32>) -> vec4<f32> {
    return textureSampleLevel(island_outline, clamped, place / (2.0 * OUTLINE_HALF_M) + 0.5, 0.0);
}

fn knows_the_island() -> bool {
    return sea.air.z > 0.5;
}

fn near_the_fall(place: vec2<f32>) -> f32 {
    return falling(45.0, 130.0, distance(place, FALL_AT_M));
}

// What the fog's height and density need to know of a place.
struct FogGround {
    line: f32,
    // Metres out from the city's rim.
    out: f32,
    // 1 at the great waterfall.
    fall: f32,
}

fn fog_ground(place: vec2<f32>) -> FogGround {
    return FogGround(fog_line(place), outlines_at(place).z, near_the_fall(place));
}

// The line that the fog's top keeps under, where it stands at the island.
fn fog_line(place: vec2<f32>) -> f32 {
    let along = atan2(place.x, place.y) / FOG_LINE_STEP + 12.0;
    let before = floor(along);
    let first = (i32(before) + 24) % 24;
    let line = mix(FOG_LINE_M[first], FOG_LINE_M[(first + 1) % 24], smoothstep(0.0, 1.0, along - before));
    return mix(line, FALL_FOG_M, near_the_fall(place));
}

// That line `out` metres from the city's rim, where `hole` (from FOG_LEAST_HOLE) is what the noise adds to the tearing:
// a level bank that comes apart outward.
fn fog_bank(line: f32, out: f32, hole: f32) -> f32 {
    let level = mix(line, FOG_BANK_M, smoothstep(0.0, FOG_LEVEL_AT_M, out));
    let torn = (out - FOG_TORN_M) / ((FOG_REACH_M - FOG_TORN_M) / 1.5) + hole;
    let bottom = mix(FOG_DIP_M, FOG_FLOOR_M, smoothstep(FOG_DIPS_M, FOG_OPEN_M, out));
    return mix(level, bottom, smoothstep(0.0, 1.0, torn) * smoothstep(FOG_CLOSED_M, FOG_CLOSED_M + 250.0, out));
}

// How far it is at least to the next place that could hold fog; 0 where it could be.
fn fog_gap(p: vec3<f32>) -> f32 {
    if !knows_the_island() {
        return NO_SURFACE;
    }
    if p.y > FOG_HIGHEST_M {
        return p.y - FOG_HIGHEST_M;
    }
    let outside = length(max(abs(p.xz) - ISLAND_BOX_M, vec2<f32>(0.0)));
    if outside > FOG_REACH_M {
        return outside - FOG_REACH_M;
    }
    return max((p.y - fog_bank(fog_line(p.xz), outlines_at(p.xz).z, FOG_LEAST_HOLE)) * FOG_HOP, 0.0);
}

// The height of the fog's top over `p`: round billows like the clouds', all of them down from its line. They are shallow
// where the line is low, for there the rock's tips are just under it, and at the waterfall, whose end they must not bare.
// Away from the rock small heads stand on them, as far off as a texel `spot` metres wide still shows them, and grow
// outward. All are looked up in space, not on a map: on a slope a map's would run down it as streaks.
fn fog_top(p: vec3<f32>, ground: FogGround, spot: f32) -> f32 {
    let blown = p - sea.time_growth.x * FOG_WIND;
    let broad = read_heads(blown, 1500.0, spot);
    let billow = read_heads(blown + 60.0 * (broad.rgb - 0.5), 640.0, spot);
    let head = read_heads(blown + 24.0 * (billow.rgb - 0.5), 190.0, spot);
    let hollow = falling(0.42, 0.86, 0.7 * billow.r + 0.3 * billow.g);
    let at_the_rock = mix(7.0, mix(24.0, 7.0, ground.fall), smoothstep(-122.0, -106.0, ground.line));
    let billows = hollow * mix(at_the_rock, 28.0, smoothstep(40.0, 140.0, ground.out));
    let small_heads = falling(0.36, 0.94, 0.6 * head.r + 0.4 * head.g)
        * mix(9.0 * smoothstep(15.0, 90.0, ground.out), 17.0, smoothstep(200.0, 480.0, ground.out));
    let hole = clamp(1.8 * (0.6 * broad.a + 0.4 * broad.r - 0.57), FOG_LEAST_HOLE, 0.7);
    // Where the bank comes down from a high line the billows move its foot: no long slope.
    let foot = ground.out + 90.0 * hollow * smoothstep(10.0, 60.0, ground.out);
    return fog_bank(ground.line, foot, hole) - billows - small_heads;
}

// The fog's extinction `under` metres below its top. At the waterfall the top is softer: the water is lost slowly. Outward
// it grows nearly as sharp as the clouds.
fn fog_at(p: vec3<f32>, ground: FogGround, under: f32) -> f32 {
    let at_the_rock = mix(22.0, 55.0, ground.fall);
    let soft = mix(at_the_rock, 14.0, smoothstep(150.0, 420.0, ground.out));
    return FOG_EXTINCTION * smoothstep(0.0, soft, under) * smoothstep(FOG_FLOOR_M, FOG_FLOOR_M + 30.0, p.y);
}

// ---- Light ----------------------------------------------------------------------------------------------

// The light that `mu` (the cosine to the sun) scatters toward the eye, for a forward share `g`.
fn forward_scatter(mu: f32, g: f32) -> f32 {
    let d = 1.0 + g * g - 2.0 * g * mu;
    return (1.0 - g * g) / (d * sqrt(d));
}

// How much of the sun the island takes from `p`: its outline at four heights, each looked up where the way to the
// sun crosses that height.
fn island_shade(p: vec3<f32>) -> f32 {
    if !knows_the_island() {
        return 0.0;
    }
    var shade = 0.0;
    for (var k = 0; k < 4 && shade < 1.0; k++) {
        let along = (OUTLINE_PLANES_M[k] - p.y) / max(sea.sun.y, 0.05);
        if along <= 0.0 {
            continue;
        }
        let soft = 7.0 + 0.045 * along;
        let away = outlines_at(p.xz + sea.sun.xz * along)[k];
        shade = max(shade, falling(-soft, soft, away));
    }
    return shade;
}

// The optical depth of the first 60 metres toward the sun (x), three samples of the cloud itself, and how squarely the
// surface faces it (y).
fn near_depth_to_sun(p: vec3<f32>, inside: f32, spot: f32) -> vec2<f32> {
    var distances = array<f32, 3>(6.0, 19.0, 44.0);
    var lengths = array<f32, 3>(11.0, 18.0, 32.0);
    var optical = 0.0;
    var facing = 1.0;
    for (var i = 0; i < 3; i++) {
        let q = p + sea.sun.xyz * distances[i];
        if q.y >= SEA_HIGHEST_M || optical > OPAQUE_DEPTH {
            break;
        }
        let ground = ground_at(q, spot);
        let slab = slab_at(q.xz, ground.extra, spot);
        let body = body_at(q, ground, slab, select(0.0, 1.0, i == 0), 3.0, spot);
        if i == 0 {
            facing = (inside - body.inside) / distances[0];
        }
        optical += mix(sea.density.x, sea.density.y, body.deck) * body.rho * lengths[i];
    }
    return vec2<f32>(optical, facing);
}

// The optical depth toward the sun beyond those: six samples of the clouds' smooth shapes, far enough for a tower's
// shadow on the next one and the upper cloud's on both. They take the pixel's jitter: a common start draws bands.
fn far_depth_to_sun(p: vec3<f32>, jitter: f32, spot: f32) -> f32 {
    var distances = array<f32, 6>(88.0, 165.0, 300.0, 520.0, 880.0, 1450.0);
    var lengths = array<f32, 6>(58.0, 100.0, 170.0, 280.0, 450.0, 700.0);
    var optical = 0.0;
    for (var i = 0; i < 6; i++) {
        let q = p + sea.sun.xyz * (distances[i] * (0.76 + 0.48 * jitter));
        if q.y >= SEA_HIGHEST_M || optical > OPAQUE_DEPTH {
            break;
        }
        let ground = ground_at(q, spot);
        let slab = slab_at(q.xz, ground.extra, spot);
        optical += sea.density.x * 0.55 * saturate((ground.top - q.y) * ground.cosine / 26.0) * lengths[i];
        let in_slab = min(q.y - slab.under, slab.over - q.y);
        optical += sea.density.y * saturate(in_slab / 60.0) * lengths[i]
            * mix(0.5 * smoothstep(0.1, 1.2, slab.cover), 0.8, closed());
    }
    return optical;
}

// The light a point of the cloud sends along `ray`. `toward` is the whole optical depth toward the sun and how
// squarely the surface faces it, `shade` what the island takes of the sun.
fn lit_cloud(p: vec3<f32>, ray: vec3<f32>, ground: Ground, slab: Slab, body: Body, toward: vec2<f32>,
    shade: f32) -> vec3<f32> {
    let fold = mix(smoothstep(0.44, 0.73, body.fold), 0.9, body.veil);
    let sun = sun_share(p, ray, toward, body, fold) * (1.0 - 0.88 * shade);

    // The light of the sky comes from above and from the open side; under the upper cloud little is left.
    let rise = saturate((p.y - SEA_BASE_M) / clamp(ground.top - SEA_BASE_M, 60.0, 520.0));
    let through_slab = saturate((p.y - slab.under) / max(slab.over - slab.under, 60.0));
    let roof = smoothstep(0.0, 0.7, slab.cover) * (1.0 - through_slab)
        * exp(-max(slab.under - p.y, 0.0) / 1100.0) * mix(0.30 * (1.0 - body.veil), 1.0, closed());
    let open = (0.40 + 0.60 * exp(-max(body.inside, 0.0) / 16.0))
        * mix(mix(mix(0.36, 0.24, closed()), 0.62, body.deck), 1.0, fold);
    // Even where the upper cloud hides the sun, more light comes from its side of the sky.
    let side = mix(1.0, mix(0.30, 1.55, smoothstep(-0.5, 0.9, toward.y)), closed() * (1.0 - 0.5 * body.deck));
    let sky = open * (1.0 - 0.30 * shade) * side;
    let high = mix(smoothstep(0.05, 0.85, rise), 1.0, body.deck);
    // A thin part of the upper cloud lets light down, a thick one hangs dark; its folds show from below.
    let glow = mix(1.0, mix(3.0, 0.35, smoothstep(0.45, 1.30, slab.cover))
        * mix(0.25, 1.8, smoothstep(0.45, 0.78, body.fold)), closed() * body.deck);
    let around = mix(mix(sea.low_rgb.rgb, sea.sky_rgb.rgb, high), sea.under_rgb.rgb * glow, roof);
    return sea.sun_rgb.rgb * sun + around * sky;
}

// How much of the sun's light a point of the cloud sends along `ray`. `toward` is `lit_cloud`'s.
fn sun_share(p: vec3<f32>, ray: vec3<f32>, toward: vec2<f32>, body: Body, fold: f32) -> f32 {
    let optical = toward.x;
    // Light that has bounced often reaches deep: a slower tail under the direct one.
    let thick = (0.86 * exp(-optical) + 0.14 * exp(-0.25 * optical))
        * mix(mix(0.30, 0.65, body.deck), 1.0, smoothstep(-0.45, 0.85, toward.y));
    let through = mix(thick, 0.80 * exp(-0.35 * optical), body.veil);
    let mu = dot(sea.sun.xyz, ray);
    let phase = 0.62 + 0.19 * (forward_scatter(mu, -0.2) + forward_scatter(mu, 0.7));
    // The samples toward the sun end below the vault: where the upper cloud climbs into it, its shadow is put in
    // by hand.
    let under_vault = closed() * body.deck * falling(4100.0, 5000.0, length(p.xz));
    return through * phase * mix(mix(0.22, 0.50, body.deck), 1.0, fold) * (1.0 - under_vault);
}

// ---- The march ------------------------------------------------------------------------------------------

// Where the ray can meet cloud: between the lowest and the highest cloud, up to its surface or the end of the world, and
// not in the clear air round the city. Nowhere if the end is not after the start.
fn sea_reach(ray: Ray, end: f32) -> vec2<f32> {
    var reach = vec2<f32>(0.0, min(end, SEA_REACH_M));
    if abs(ray.direction.y) > 1.0e-5 {
        let a = (SEA_HIGHEST_M - ray.eye.y) / ray.direction.y;
        let b = (SEA_LOWEST_M - ray.eye.y) / ray.direction.y;
        reach = vec2<f32>(max(min(a, b), 0.0), min(reach.y, max(a, b)));
    }
    if reach.x >= reach.y {
        return reach;
    }
    return past_clear_air(ray, reach);
}

// The step in cloud at `t`. `dense` is how many steps were in cloud so far and `left` how many are left for the
// `rest` of the ray. Only steps in cloud lengthen it: a long view through clear air keeps its fineness.
fn fine_step(t: f32, dense: i32, left: i32, rest: f32) -> f32 {
    let share = mix(STEP_NEAR_SHARE, STEP_FAR_SHARE, smoothstep(1500.0, 3000.0, t));
    let stretch = 1.0 + max(0.0, f32(dense) - 130.0) / 40.0;
    let fine = max(STEP_LEAST_M, t * share) * stretch;
    if left < LAST_STEPS {
        return max(fine, 1.15 * rest / f32(left));
    }
    return fine;
}

// A safe way to the towers, the sea and the upper cloud from `p`, with room for their heads.
fn cloud_gap(p: vec3<f32>, ground: Ground, slab: Slab) -> f32 {
    var to_slab = max(slab.under - p.y, p.y - slab.over) * slab.hop;
    if slab.cover < 0.0 {
        to_slab = max(to_slab, -slab.cover * 400.0);
    }
    let room = HEADS_MOST_M * SEA_HOP * select(1.0, TOWER_ROOM, p.y > -40.0);
    return min(ground.gap - room, to_slab - 95.0);
}

// The farthest a look from `t` along a ray vouches for clear air.
fn sight_most(t: f32) -> f32 {
    return 160.0 + 0.04 * t;
}

// How far to go from `t` with clear air for `gap` metres round it. While no rain falls, farther than that: the look from the
// other end must then show the rest to be clear. Rain counts in no gap, so in a storm no hop leaves the clear air.
fn hop_length(t: f32, gap: f32, jitter: f32) -> f32 {
    if sea.density.z > 0.0 {
        return min(gap * (0.72 + 0.28 * jitter), sight_most(t));
    }
    return min(gap, sight_most(t)) * (1.3 + 0.4 * jitter);
}

// The cloud world along `ray` up to `end`. `jitter` (0 to 1) moves the steps; `texel_angle` is what a texel of the
// picture spans a metre away.
fn sea_along(ray: Ray, end: f32, jitter: f32, texel_angle: f32) -> SeaSeen {
    var seen = SeaSeen(vec3<f32>(0.0), 0.0, 1.0);
    let reach = sea_reach(ray, end);
    var colour = vec3<f32>(0.0);
    var coloured = false;
    var shade = 0.0;
    var shade_until = -1.0;
    // The far clouds' shadow changes slowly along the ray: one look serves many steps.
    var far_depth = 0.0;
    var far_depth_until = -1.0;
    // The last hop: from where, and how far on from there the air was seen to be clear.
    var hop_from = 0.0;
    var hop_clear = NO_SURFACE;
    // Until where the last look at the fog says that none comes.
    var fog_from = 0.0;
    var dense = 0;
    var t = reach.x + jitter * max(STEP_LEAST_M, reach.x * STEP_FAR_SHARE);
    for (var i = 0; i < MOST_STEPS && t < reach.y; i++) {
        let p = ray.eye + ray.direction * t;
        let spot = t * texel_angle;
        let fine = fine_step(t, dense, MOST_STEPS - i, reach.y - t);
        if fog_from <= t {
            fog_from = t + fog_gap(p);
        }
        let to_fog = fog_from - t;
        let to_veil = (p.y - VEIL_TOP_M) / max(-ray.direction.y, 0.05);
        let ground = ground_at(p, spot);
        let slab = slab_at(p.xz, ground.extra, spot);
        let rain = rain_at(p, slab, spot);
        let gap = min(cloud_gap(p, ground, slab), min(to_fog, to_veil));
        if t - hop_from > hop_clear + clamp(gap, 0.0, sight_most(t)) {
            // The clear air of the hop's two ends does not meet: back to where it surely was.
            t = hop_from + hop_clear * (0.72 + 0.28 * jitter);
            hop_clear = NO_SURFACE;
            fog_from = 0.0;
            continue;
        }
        hop_clear = NO_SURFACE;
        if gap > fine && rain < 1.0e-5 {
            hop_from = t;
            hop_clear = min(gap, sight_most(t));
            if t + hop_clear >= reach.y {
                break;
            }
            // Never past the surface: nothing would look back from there.
            t = min(t + hop_length(t, gap, jitter), reach.y - 0.01);
            // What is left of the look at the fog says too little of the air behind the hop's far end.
            fog_from = 0.0;
            continue;
        }
        dense += 1;
        let detail = falling(900.0, mix(2600.0, 6000.0, ground.tower), t);
        var body = body_at(p, ground, slab, 0.15 + 0.85 * detail, max(fine - 3.0, 0.0), spot);
        // Far off a fold is smaller than a texel: only its mean is seen.
        body.fold = mix(body.fold, 0.66, 0.45 * smoothstep(1800.0, 7000.0, t));
        let rho = body.rho * mix(sea.density.x, sea.density.y, body.deck);
        let thin = veil_at(p, spot);
        var fog = 0.0;
        var under_fog = 0.0;
        if to_fog <= 0.0 {
            let place = fog_ground(p.xz);
            under_fog = fog_top(p, place, spot) - p.y;
            fog = fog_at(p, place, under_fog);
        }
        let total = rho + thin + fog + rain;

        // Short steps at the surface, longer ones away from it on either side.
        var ds = fine * (1.0 + 0.8 * saturate(body.inside / 30.0));
        if body.inside < 0.0 {
            ds = max(fine, -body.inside * 0.40);
        }
        // Clear of the clouds is not yet clear of the veils and the fog.
        ds = min(ds, max(to_veil, 0.0) + 4.0 * fine);
        if to_fog > 0.0 {
            ds = min(ds, to_fog + fine);
        } else {
            // At its top the fog thickens within a few steps: long ones would show as ripples.
            ds = min(ds, min(4.0 * fine, fine + 0.35 * max(-under_fog, 0.0)));
        }
        if rain > 1.0e-5 {
            ds = min(ds, max(45.0 + 0.004 * t, fine));
        }
        if body.inside < 0.0 {
            ds *= 0.70 + 0.60 * jitter;
        }
        if total > 1.0e-6 {
            let weight = seen.trans * (1.0 - exp(-total * ds));
            // A step that hardly counts keeps the colour of the one before.
            if !coloured || weight > 0.010 {
                if t > shade_until {
                    shade = island_shade(p);
                    // On the fog, a surface, every step shows the shadow's edge.
                    shade_until = t + select(25.0, 0.0, fog > 0.0);
                }
                colour = thin_colour(shade) * thin + rain_colour() * rain;
                if fog > 0.0 {
                    colour += fog_colour(p, under_fog, shade, spot) * fog;
                }
                if rho > 0.0 {
                    if t > far_depth_until {
                        far_depth = far_depth_to_sun(p, jitter, spot);
                        far_depth_until = t + max(40.0, 0.01 * t);
                    }
                    let toward = near_depth_to_sun(p, body.inside, spot) + vec2<f32>(far_depth, 0.0);
                    colour += lit_cloud(p, ray.direction, ground, slab, body, toward, shade) * rho;
                }
                colour /= total;
                coloured = true;
            }
            let air = air_share(t, p.y, sea.air.x, closed());
            let shown = weight * falling(SEA_FADE_M, SEA_REACH_M, t);
            seen.light += colour * (shown * (1.0 - air));
            seen.haze += shown * air;
            seen.trans -= shown;
            if seen.trans < 0.02 {
                // Nothing behind shows any more.
                let whole = 1.0 / (1.0 - seen.trans);
                return SeaSeen(seen.light * whole, seen.haze * whole, 0.0);
            }
        }
        t += ds;
    }
    return seen;
}

// The fog is lit like a cloud from above: the sun falls on the bumps that face it and not behind them, and little of
// it gets deep.
fn fog_colour(p: vec3<f32>, under: f32, shade: f32, spot: f32) -> vec3<f32> {
    let reach = 24.0;
    let toward = p + sea.sun.xyz * reach;
    let beside = fog_top(toward, fog_ground(toward.xz), spot) - toward.y;
    let rise = (beside + sea.sun.y * reach - under) / reach;
    let sun = 1.05 * exp(-max(under, 0.0) / 45.0) * falling(-0.30, 0.36, rise) * falling(-10.0, 40.0, beside)
        * (1.0 - 0.88 * shade);
    let sky = 0.45 + 0.40 * exp(-max(under, 0.0) / 30.0);
    return sea.sun_rgb.rgb * (0.10 * (1.0 - 0.85 * shade) + 0.45 * sun) + sea.sky_rgb.rgb * sky + flash_glow(p, under);
}

// What the lightning adds to the fog at `p`, `under` metres below its top. It shines from inside: the less fog stands
// over a place, the brighter it is, so the hollows glow and the billows between them stay dark.
fn flash_glow(p: vec3<f32>, under: f32) -> vec3<f32> {
    if sea.flash.y + sea.flash_rgb.w <= 0.0 {
        return vec3<f32>(0.0);
    }
    let ground = fog_ground(p.xz);
    let hollow = fog_bank(ground.line, ground.out, 0.0) - (p.y + under);
    let through = mix(FLASH_THROUGH_BILLOWS, 1.0, smoothstep(FLASH_HOLLOW_M.x, FLASH_HOLLOW_M.y, hollow));
    let first = sea.flash.xz;
    let second = first + FLASH_SECOND_AT * sea.flash.w * normalize(vec2<f32>(-first.y, first.x));
    let glow = sea.flash.y * falling(0.0, sea.flash.w, distance(p.xz, first))
        + sea.flash_rgb.w * falling(0.0, FLASH_SECOND_REACH * sea.flash.w, distance(p.xz, second));
    return sea.flash_rgb.rgb * (glow * through);
}

// The veils are lit from every side.
fn thin_colour(shade: f32) -> vec3<f32> {
    let lit = 0.20 * (1.0 - 0.85 * shade);
    return sea.sun_rgb.rgb * lit * vec3<f32>(0.80, 0.95, 1.10) + sea.sky_rgb.rgb * 0.7;
}

fn rain_colour() -> vec3<f32> {
    return sea.sky_rgb.rgb * vec3<f32>(0.62, 0.70, 0.74);
}

// The clouds before a pixel's surface: light and transmittance. What distance takes of a cloud becomes the plain sky
// of the same bearing and height, and under the horizon the horizon's own.
fn cloud_sea(ray: Ray, end: f32, jitter: f32, texel_angle: f32) -> vec4<f32> {
    let seen = sea_along(ray, end, jitter, texel_angle);
    let far = plain_sky(ray.direction, sea.sun, sea.plain);
    return vec4<f32>(seen.light + far * seen.haze, seen.trans);
}

// What a texel of a picture `rows` high spans a metre away.
fn texel_angle(rows: f32) -> f32 {
    return 2.0 * weather.view_from_clip[1][1] / rows;
}

// Where in its first step a texel's march starts: the still tile, which the sea's composite averages out. A start that
// moves on with every frame, for TAA to average, flickers wherever a step is longer than what it looks at.
fn sea_jitter(texel: vec2<u32>) -> f32 {
    return tile_jitter(texel);
}

// One texel: the pixel of the depth prepass at its centre, marched. The steam goes with it as in `march`.
@fragment
fn march_sea(@builtin(position) position: vec4<f32>) -> Marched {
    let low = vec2<u32>(position.xy);
    let full_size = textureDimensions(depth_texture);
    let scale = u32(weather.low_res.z);
    let full = min(low * scale + vec2<u32>(scale / 2u), full_size - vec2<u32>(1u));
    let ndc = pixel_ndc(full, full_size);
    let depth = textureLoad(depth_texture, vec2<i32>(full), 0);
    let ray = camera_ray(ndc);
    let end = surface_distance(ray, ndc, depth);
    let clouds = cloud_sea(ray, end, sea_jitter(low), texel_angle(weather.low_res.y));
    let steam = steam_along(ray, end, weather.origin_time.w, pixel_jitter(low));
    return march_output(clouds, view_depth(ndc, depth), steam);
}
