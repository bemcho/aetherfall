//! Only what can throw its shadow into the picture is drawn into the sun's shadow maps.
//!
//! Bevy keeps for each map whatever stands in the box round that map's part of the view, which goes
//! on under the city and through it. Looks end on the island's surface, though, so this lays
//! narrower planes round the ends of the looks. A caster outside them shades nothing that is seen.
//!
//! - **How.** The picture is cut into beams, and each is followed down until the island's grid
//!   (`cover_map/ground.rs`) says that it has ended. Seen from the sun, the ends of a map's beams
//!   have an outline of at most five edges, drawn outward only.
//! - **When in doubt** Bevy's planes stay: with no grid, an eye that is not clear of the city, or an
//!   outline that cannot be drawn.
//! - **Which planes.** Bevy's processor test takes the four sides and the far plane, never the near
//!   one. Its test on the card never takes the far one. The processor tests first, so the fifth
//!   edge, which goes into the far plane, works there. Nothing else of a map changes, so no shadow
//!   that is kept looks different.
//! - **Not for a map that stays standing** (`far_maps.rs`): it is still read when the view has moved.
//! - Plants are kept by the boxes the gardens give them, which already hold their sway.
//! - **`gt_*`.** None fits: `gt_gpu` sizes the shadow maps, and no template crate culls casters.

use std::array;

use bevy::{
    camera::primitives::{CascadesFrusta, Frustum},
    ecs::entity::EntityHashMap,
    light::{CascadeShadowConfig, Cascades, SimulationLightSystems},
    math::Vec3A,
    prelude::*,
    shape::{Aabb3d, BoundingVolume, HalfSpace, ViewFrustum},
};

use super::{FARTHEST_FIRST_BOUND_M, PreviewSun, far_maps::FarMaps, sun_penumbra::is_todays_sun};
use crate::{
    AppState,
    convert::mix,
    home::cover_map::{CoverMap, Ground, Way},
};

const BEAMS_ACROSS: u16 = 32;
const BEAMS_DOWN: u16 = 18;
/// A beam is followed in steps of this share of its length and this much more.
const STEP_SHARE: f32 = 0.04;
const STEP_M: f32 = 0.5;

/// The planes Bevy's processor tests a caster against.
const TESTED_PLANES: [usize; 5] = [0, 1, 2, 3, ViewFrustum::FAR_PLANE_IDX];
/// Neighbouring edges closer than this to parallel, as the sine between them, meet too far out.
const LEAST_TURN: f32 = 1e-5;
/// Farther than anything stands from the origin.
const NOWHERE_M: f32 = 1e9;

const MARGIN_M: f32 = 2.0;
/// Bevy's normal offset and its filter reach less than this many texels of the map aside.
const MARGIN_TEXELS: f32 = 5.0;

/// What `sun_penumbra.wesl` calls by the same names.
const WIDEST_EDGE_M: f32 = 1.2;
const LOOK_ASIDE: f32 = 1.6;
const NEXT_CASCADE_FROM_TEXELS: f32 = 24.0;
const ENGINE_FILTER_TEXELS: f32 = 4.4;

pub(super) fn add(app: &mut App) {
    app.add_systems(
        PostUpdate,
        leave_out_what_shades_nothing_in_the_picture
            .after(SimulationLightSystems::UpdateLightFrusta)
            .before(SimulationLightSystems::CheckLightVisibility)
            .run_if(in_state(AppState::Home)),
    );
}

type ShadowMaps = (
    &'static DirectionalLight,
    &'static GlobalTransform,
    &'static CascadeShadowConfig,
    &'static Cascades,
    &'static mut CascadesFrusta,
);

type Planes = [HalfSpace; TESTED_PLANES.len()];

/// A failed outline is also a result: leave Bevy's planes alone for this slice.
struct Outline {
    sun: GlobalTransform,
    slice: Slice,
    planes: Option<Planes>,
}

/// Each camera owns one set of beams and at most one outline per cascade.
struct CachedSight {
    view: View,
    sight: Sight,
    outlines: Vec<Option<Outline>>,
}

impl CachedSight {
    fn new(view: View, ground: &Ground) -> Self {
        Self {
            view,
            sight: Sight::of(&view, ground),
            outlines: Vec::new(),
        }
    }

    fn update(&mut self, view: View, ground: &Ground, maps: usize) {
        if self.view != view {
            self.view = view;
            self.sight = Sight::of(&view, ground);
            self.outlines.clear();
        }
        self.outlines.resize_with(maps, || None);
    }

    fn planes(&mut self, index: usize, slice: Slice, sun: &GlobalTransform) -> Option<Planes> {
        let cached = &mut self.outlines[index];
        if let Some(outline) = cached
            && outline.sun == *sun
            && outline.slice == slice
        {
            return outline.planes;
        }
        let planes = caster_planes(&self.sight, slice, sun);
        *cached = Some(Outline {
            sun: *sun,
            slice,
            planes,
        });
        planes
    }
}

/// Bevy lays the planes of a sun with shadows anew each frame, so these start from Bevy's each time.
fn leave_out_what_shades_nothing_in_the_picture(
    cover: Res<CoverMap>,
    far_maps: Option<Res<FarMaps>>,
    cameras: Query<(&GlobalTransform, &Projection), With<Camera3d>>,
    mut suns: Query<ShadowMaps, With<PreviewSun>>,
    mut sights: Local<EntityHashMap<CachedSight>>,
    mut texels_m: Local<Vec<f32>>,
) {
    if cover.is_changed() {
        sights.clear();
    } else {
        sights.retain(|view, _| cameras.contains(*view));
    }
    for (sun, placed, config, cascades, mut frusta) in &mut suns {
        if !sun.shadow_maps_enabled {
            continue;
        }
        for (view, maps) in frusta.frusta.iter_mut() {
            let (Ok((camera, projection)), Some(cascades), Some(&reach_m)) = (
                cameras.get(*view),
                cascades.cascades.get(view),
                config.bounds.last(),
            ) else {
                continue;
            };
            let Some(ground) = cover.ground_seen_from(camera.translation()) else {
                continue;
            };
            let current = View::new(camera, projection, reach_m);
            let sight = sights
                .entry(*view)
                .or_insert_with(|| CachedSight::new(current, ground));
            sight.update(current, ground, maps.len());
            texels_m.clear();
            texels_m.extend(cascades.iter().map(|cascade| cascade.texel_size));
            for (index, (map, slice)) in maps.iter_mut().zip(slices(config, &texels_m)).enumerate()
            {
                if far_maps.as_ref().is_some_and(|far| far.keeps(index)) {
                    continue;
                }
                if let Some(planes) = sight.planes(index, slice, placed) {
                    put_in(map, planes);
                }
            }
        }
    }
}

fn put_in(map: &mut Frustum, planes: Planes) {
    for (index, plane) in TESTED_PLANES.into_iter().zip(planes) {
        map.half_spaces[index] = plane;
    }
}

/// The part of the view, by its distance from the eye, for which the shader reads one map, and how
/// far aside of a place it may read there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Slice {
    pub(super) near_m: f32,
    pub(super) far_m: f32,
    pub(super) margin_m: f32,
}

pub(super) fn slices<'a>(
    config: &'a CascadeShadowConfig,
    texels_m: &'a [f32],
) -> impl Iterator<Item = Slice> + 'a {
    let first_read_m = move |map: usize| {
        map.checked_sub(1).map_or(0.0, |before| {
            (1.0 - config.overlap_proportion) * config.bounds[before]
        })
    };
    config
        .bounds
        .iter()
        .zip(texels_m)
        .enumerate()
        .map(move |(map, (&far_m, &texel_m))| {
            // A wide edge in the map before is filtered in this one.
            let taken_over = map.checked_sub(1).filter(|&before| {
                widest_edge_m(config, texels_m, before)
                    > NEXT_CASCADE_FROM_TEXELS * texels_m[before]
            });
            let farthest_look_m = 0.5 * LOOK_ASIDE * widest_edge_m(config, texels_m, map);
            Slice {
                near_m: first_read_m(taken_over.unwrap_or(map)),
                far_m,
                margin_m: MARGIN_M + MARGIN_TEXELS * texel_m + farthest_look_m,
            }
        })
}

/// No soft edge the shader draws in this map is wider; 0 under a sun without them.
///
/// `least_far_edge_m` of sun_penumbra.wesl is at most one over the steepness it mixes from, and that
/// steepness only falls with the distance from the eye. So the far end of the map has the widest.
fn widest_edge_m(config: &CascadeShadowConfig, texels_m: &[f32], map: usize) -> f32 {
    let (true, Some(last_texel_m)) = (is_todays_sun(config), texels_m.last()) else {
        return 0.0;
    };
    let steepness = steepness_with_the_farthest_bound(config, *last_texel_m, config.bounds[map]);
    WIDEST_EDGE_M.max(steepness.recip())
}

/// The function of the same name in sun_penumbra.wesl.
fn steepness_with_the_farthest_bound(
    config: &CascadeShadowConfig,
    last_texel_m: f32,
    eye_distance_m: f32,
) -> f32 {
    let last = config.bounds.len() - 1;
    let reach_m = config.bounds[last];
    let ratio = (reach_m / FARTHEST_FIRST_BOUND_M).powf(1.0 / last as f32);
    let step = ((eye_distance_m / FARTHEST_FIRST_BOUND_M).ln() / ratio.ln())
        .ceil()
        .max(0.0);
    let bound_m = FARTHEST_FIRST_BOUND_M * ratio.powf(step);
    let next_bound_m = (bound_m * ratio).min(reach_m);
    let next_share = share_of_next_cascade(config, bound_m, eye_distance_m);
    mix(bound_m.recip(), next_bound_m.recip(), next_share) * reach_m
        / (ENGINE_FILTER_TEXELS * last_texel_m)
}

/// The function of the same name in sun_penumbra.wesl.
fn share_of_next_cascade(config: &CascadeShadowConfig, bound_m: f32, eye_distance_m: f32) -> f32 {
    let overlap = config.overlap_proportion;
    ((eye_distance_m / bound_m - 1.0 + overlap) / overlap).clamp(0.0, 1.0)
}

/// A look from the eye, turned as the world is but measured from the eye.
#[derive(Clone, Copy)]
struct Ray {
    from: Vec3A,
    /// The way it goes for each metre of distance from the eye, straight ahead.
    per_m: Vec3A,
}

impl Ray {
    fn at(&self, depth_m: f32) -> Vec3A {
        self.from + self.per_m * depth_m
    }

    /// The depth from which on it is under a height; infinite where it never gets there.
    fn depth_under(&self, height_m: f32) -> f32 {
        if self.from.y <= height_m {
            0.0
        } else if self.per_m.y < 0.0 {
            (height_m - self.from.y) / self.per_m.y
        } else {
            f32::INFINITY
        }
    }
}

/// The exact inputs to a camera's beams over a given ground, including custom projections.
#[derive(Clone, Copy, PartialEq)]
struct View {
    camera: GlobalTransform,
    corners: [Vec3A; 8],
    reach_m: f32,
}

impl View {
    fn new(camera: &GlobalTransform, projection: &Projection, reach_m: f32) -> Self {
        Self {
            camera: *camera,
            corners: projection.get_frustum_corners(0.0, -1.0),
            reach_m,
        }
    }
}

/// The corners of the beams, row by row from the picture's top left.
fn rays_of(view: &View) -> Vec<Ray> {
    let corners = &view.corners;
    let turned = view.camera.affine().matrix3;
    // Bevy's order is bottom right, top right, top left, bottom left.
    let inside = |[_, top_right, top_left, bottom_left]: [Vec3A; 4], share: Vec2| {
        top_left + (top_right - top_left) * share.x + (bottom_left - top_left) * share.y
    };
    let [near, far]: [[Vec3A; 4]; 2] =
        [0, 4].map(|first| array::from_fn(|corner| corners[first + corner]));
    let mut rays = Vec::with_capacity(usize::from(BEAMS_DOWN + 1) * usize::from(BEAMS_ACROSS + 1));
    for down in 0..=BEAMS_DOWN {
        for across in 0..=BEAMS_ACROSS {
            let share = Vec2::new(
                f32::from(across) / f32::from(BEAMS_ACROSS),
                f32::from(down) / f32::from(BEAMS_DOWN),
            );
            let from = inside(near, share);
            rays.push(Ray {
                from: turned * from,
                per_m: turned * (inside(far, share) - from),
            });
        }
    }
    rays
}

/// What a camera sees of the city: its rays, each with the depth at which the last beam beside it
/// has ended.
struct Sight {
    eye: Vec3A,
    rays: Vec<(Ray, f32)>,
}

impl Sight {
    fn of(view: &View, ground: &Ground) -> Self {
        let eye = view.camera.translation_vec3a();
        let rays = rays_of(view);
        let mut ends_m = vec![0.0_f32; rays.len()];
        let row = usize::from(BEAMS_ACROSS) + 1;
        for down in 0..usize::from(BEAMS_DOWN) {
            for across in 0..usize::from(BEAMS_ACROSS) {
                let first = down * row + across;
                let corners = [first, first + 1, first + row, first + row + 1];
                let beam = Beam {
                    eye,
                    rays: corners.map(|corner| rays[corner]),
                };
                let end_m = beam.end_m(ground, view.reach_m);
                for corner in corners {
                    ends_m[corner] = ends_m[corner].max(end_m);
                }
            }
        }
        Self {
            eye,
            rays: rays.into_iter().zip(ends_m).collect(),
        }
    }

    /// The corners of all that is seen in the slice, measured from the eye.
    fn corners_in(&self, slice: Slice) -> impl Iterator<Item = Vec3A> {
        self.rays
            .iter()
            .filter(move |(_, end_m)| *end_m > slice.near_m)
            .flat_map(move |(ray, end_m)| {
                [slice.near_m, end_m.min(slice.far_m)].map(|depth_m| ray.at(depth_m))
            })
    }
}

struct Beam {
    eye: Vec3A,
    rays: [Ray; 4],
}

impl Beam {
    /// The depth past which nothing of the beam is seen, at most `reach_m`.
    fn end_m(&self, ground: &Ground, reach_m: f32) -> f32 {
        let depths_under = |height_m: f32| {
            self.rays
                .map(|ray| ray.depth_under(height_m - self.eye.y))
                .into_iter()
        };
        let bottom_m = depths_under(ground.lowest_m())
            .fold(0.0, f32::max)
            .min(reach_m);
        // Until then the whole beam is over the island.
        let mut depth_m = depths_under(ground.highest_m()).fold(f32::INFINITY, f32::min);
        if depth_m >= bottom_m {
            return bottom_m;
        }
        let mut passed = self.across(depth_m);
        let mut way = Way::OverRock;
        while depth_m < bottom_m {
            depth_m += depth_m * STEP_SHARE + STEP_M;
            if depth_m >= bottom_m {
                return bottom_m;
            }
            let here = self.across(depth_m);
            let crossed = ground.way_through(&passed.merge(&here));
            if crossed == Way::BesideTheIsland {
                return bottom_m;
            }
            if way == Way::OverRock && crossed == Way::OverGaps {
                way = Way::OverGaps;
                // Rock alone can never end this beam again. If one corner stays
                // above every cell's lower face, no remaining step can hide it.
                if self.clears_floor(depth_m, bottom_m, ground.highest_floor_m()) {
                    return bottom_m;
                }
            }
            if ground.hides(&here, way) {
                return depth_m;
            }
            passed = here;
        }
        bottom_m
    }

    /// Each corner travels in a straight line. Check its lower endpoint,
    /// using the same arithmetic and inclusive boundary as the box test.
    fn clears_floor(&self, from_m: f32, to_m: f32, floor_m: f32) -> bool {
        self.rays.iter().any(|ray| {
            let lower = if ray.per_m.y < 0.0 { to_m } else { from_m };
            self.eye.y + ray.at(lower).y >= floor_m
        })
    }

    /// The box round the beam's cross-section.
    fn across(&self, depth_m: f32) -> Aabb3d {
        let [a, b, c, d] = self.rays.map(|ray| self.eye + ray.at(depth_m));
        Aabb3d {
            min: a.min(b).min(c.min(d)),
            max: a.max(b).max(c.max(d)),
        }
    }
}

/// The planes round whatever can shade what is seen in the slice; none where they cannot be drawn.
fn caster_planes(sight: &Sight, slice: Slice, sun: &GlobalTransform) -> Option<Planes> {
    let [right, up] = [sun.right(), sun.up()].map(|axis| Vec3A::from(*axis));
    let seen: Vec<Vec2> = sight
        .corners_in(slice)
        .map(|corner| Vec2::new(corner.dot(right), corner.dot(up)))
        .collect();
    if seen.is_empty() {
        return Some([HalfSpace::new(Vec4::X.with_w(-NOWHERE_M)); TESTED_PLANES.len()]);
    }
    let outline = with_few_edges(outline_of(seen))?;
    let planes: Vec<HalfSpace> = outline
        .iter()
        .zip(outline.iter().cycle().skip(1))
        .map(|(&from, &to)| {
            let inward = (to - from).perp().try_normalize()?;
            let normal = right * inward.x + up * inward.y;
            let distance_m = slice.margin_m - inward.dot(from) - normal.dot(sight.eye);
            let plane = normal.extend(distance_m);
            plane.is_finite().then(|| HalfSpace::new(plane))
        })
        .collect::<Option<_>>()?;
    Some(array::from_fn(|side| planes[side % planes.len()]))
}

/// The convex outline of the points, turning left all the way round.
fn outline_of(mut points: Vec<Vec2>) -> Vec<Vec2> {
    points.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    let mut outline = one_side_of_the_outline(points.iter());
    outline.extend(one_side_of_the_outline(points.iter().rev()));
    outline
}

/// The outline to the right of the way through the sorted points, without the last of them.
fn one_side_of_the_outline<'a>(points: impl Iterator<Item = &'a Vec2>) -> Vec<Vec2> {
    let mut side: Vec<Vec2> = Vec::new();
    for &point in points {
        while let [.., a, b] = side[..]
            && (b - a).perp_dot(point - a) <= 0.0
        {
            side.pop();
        }
        side.push(point);
    }
    side.pop();
    side
}

/// The outline with at most as many edges as Bevy tests planes. The edge that costs the least area
/// goes first: its neighbours are drawn on until they meet, so no corner is ever cut off.
fn with_few_edges(mut outline: Vec<Vec2>) -> Option<Vec<Vec2>> {
    while outline.len() > TESTED_PLANES.len() {
        let count = outline.len();
        let (first, corner, _) = (0..count)
            .filter_map(|first| {
                let corners = array::from_fn(|step| outline[(first + step) % count]);
                let (corner, added_m2) = corner_without_the_middle_edge(corners)?;
                Some((first, corner, added_m2))
            })
            .min_by(|(.., a), (.., b)| a.total_cmp(b))?;
        outline[(first + 1) % count] = corner;
        outline.remove((first + 2) % count);
    }
    (outline.len() >= 3).then_some(outline)
}

/// Where the edges a-b and c-d meet beyond the edge b-c, and the area this adds.
fn corner_without_the_middle_edge([a, b, c, d]: [Vec2; 4]) -> Option<(Vec2, f32)> {
    let [before, middle, after] = [b - a, c - b, d - c];
    let turn = before.perp_dot(after);
    if turn <= LEAST_TURN * before.length() * after.length() {
        return None;
    }
    let onward = before * (middle.perp_dot(after) / turn);
    Some((b + onward, 0.5 * onward.perp_dot(middle)))
}

#[cfg(test)]
pub(super) mod tests {
    use bevy::{
        camera::{primitives::Aabb, visibility::CascadesVisibleEntities},
        light::{
            DirectionalLightShadowMap, LightPlugin, cascade::build_directional_light_cascades,
            check_dir_light_mesh_visibility, update_directional_light_frusta,
        },
        math::Affine3A,
    };

    use super::{
        super::{
            NEAREST_FIRST_BOUND_M, city_cascades, first_bound_m, shining_from,
            sun_penumbra::PENUMBRA, todays_cascades,
        },
        *,
    };

    const MAP_TEXELS: usize = 4096;
    const SQUARE: f32 = 1.0;
    const USUAL: f32 = 16.0 / 9.0;
    const VERY_WIDE: f32 = 32.0 / 9.0;

    /// Where Home spawns its sun.
    pub(in crate::home::preview_light) fn todays_sun() -> Transform {
        Transform::from_xyz(-3.0, 5.0, 2.0).looking_at(Vec3::ZERO, Vec3::Y)
    }

    fn lens(aspect_ratio: f32) -> Projection {
        Projection::from(PerspectiveProjection {
            aspect_ratio,
            ..default()
        })
    }

    /// Random numbers that are the same in every run.
    pub(in crate::home::preview_light) struct Chance(pub(in crate::home::preview_light) u64);

    impl Chance {
        pub(in crate::home::preview_light) fn between(&mut self, low: f32, high: f32) -> f32 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            let share = (self.0 >> 40) as f32 / (1_u32 << 24) as f32;
            mix(low, high, share)
        }

        fn one_of<const N: usize>(&mut self, choices: [f32; N]) -> f32 {
            choices[self.between(0.0, N as f32) as usize % N]
        }
    }

    type Face = [Vec3; 3];

    /// A square of four corners in turn, as two faces.
    fn square([a, b, c, d]: [Vec3; 4]) -> [Face; 2] {
        [[a, b, c], [c, d, a]]
    }

    /// Half the width of the made-up island.
    const SHORE_M: f32 = 240.0;
    const TILE_M: f32 = 16.0;

    /// The top of the made-up island: rolling land with a cliff 40 m high along x = 0.
    fn land_m(on_the_high_side: bool, x: f32, z: f32) -> f32 {
        let rolling_m = 3.0 * (x / 30.0).sin() + 2.0 * (z / 25.0).cos();
        rolling_m + if on_the_high_side { 60.0 } else { 20.0 }
    }

    fn underside_m(x: f32, z: f32) -> f32 {
        -40.0 + 6.0 * (x / 50.0).cos() * (z / 40.0).sin()
    }

    /// An island 480 m square. Two tiles by two are a hole with no walls, through which the hollow
    /// inside is seen, and two by three have only their underside.
    fn island() -> Vec<Face> {
        let tiles = (2.0 * SHORE_M / TILE_M) as u16;
        let within = |x: f32, z: f32, low: [f32; 2], high: [f32; 2]| {
            (low[0]..high[0]).contains(&x) && (low[1]..high[1]).contains(&z)
        };
        let mut faces = Vec::new();
        for south in 0..tiles {
            for east in 0..tiles {
                let [x, z] = [east, south].map(|tile| f32::from(tile) * TILE_M - SHORE_M);
                if within(x, z, [64.0, 32.0], [96.0, 64.0]) {
                    continue;
                }
                let (x_end, z_end) = (x + TILE_M, z + TILE_M);
                let corners = [(x, z), (x, z_end), (x_end, z_end), (x_end, z)];
                let [a, b, c, d] = corners.map(|(x, z)| Vec3::new(x, underside_m(x, z), z));
                faces.extend(square([d, c, b, a]));
                if !within(x, z, [-96.0, -80.0], [-64.0, -32.0]) {
                    let high = x < 0.0;
                    faces.extend(square(
                        corners.map(|(x, z)| Vec3::new(x, land_m(high, x, z), z)),
                    ));
                }
            }
            let [z, z_end] = [south, south + 1].map(|tile| f32::from(tile) * TILE_M - SHORE_M);
            faces.extend(square([
                Vec3::new(0.0, land_m(true, 0.0, z), z),
                Vec3::new(0.0, land_m(false, 0.0, z), z),
                Vec3::new(0.0, land_m(false, 0.0, z_end), z_end),
                Vec3::new(0.0, land_m(true, 0.0, z_end), z_end),
            ]));
        }
        faces
    }

    /// The distance along a ray, in lengths of `way`, at which it meets a face.
    fn meets([a, b, c]: Face, from: Vec3, way: Vec3) -> Option<f32> {
        let (ab, ac) = (b - a, c - a);
        let across = way.cross(ac);
        let volume = ab.dot(across);
        if volume.abs() < 1e-9 {
            return None;
        }
        let off = from - a;
        let to_b = off.dot(across) / volume;
        let around = off.cross(ab);
        let to_c = way.dot(around) / volume;
        let along = ac.dot(around) / volume;
        // A little past the edges, so that no look slips through between two faces.
        let inside = to_b >= -1e-3 && to_c >= -1e-3 && to_b + to_c <= 1.0 + 1e-3;
        (inside && along > 0.0).then_some(along)
    }

    /// One city with a sun and a camera, under Bevy's own light systems with ours among them.
    struct Scene {
        app: App,
        sun: Entity,
        view: Entity,
    }

    impl Scene {
        /// Only the systems a sun needs, in an order of the test's own.
        fn over(city: CoverMap) -> Self {
            let mut app = App::new();
            app.add_plugins(TaskPoolPlugin::default()).add_systems(
                Update,
                (
                    build_directional_light_cascades,
                    update_directional_light_frusta,
                    leave_out_what_shades_nothing_in_the_picture,
                    check_dir_light_mesh_visibility,
                )
                    .chain(),
            );
            Self::in_app(app, city)
        }

        /// Our system as the game adds it, beside Bevy's light plugin and what that cannot run
        /// without.
        fn as_the_game_orders_it(city: CoverMap) -> Self {
            let mut app = App::new();
            app.add_plugins((TaskPoolPlugin::default(), AssetPlugin::default()))
                .init_asset::<Image>()
                .init_asset::<GizmoAsset>()
                .add_plugins(LightPlugin)
                .insert_resource(State::new(AppState::Home));
            add(&mut app);
            Self::in_app(app, city)
        }

        fn in_app(mut app: App, city: CoverMap) -> Self {
            app.insert_resource(DirectionalLightShadowMap { size: MAP_TEXELS })
                .insert_resource(city);
            let world = app.world_mut();
            let view = world.spawn((Camera3d::default(), lens(USUAL))).id();
            let sun = world
                .spawn((
                    DirectionalLight {
                        shadow_maps_enabled: true,
                        ..default()
                    },
                    GlobalTransform::from(todays_sun()),
                    todays_cascades(NEAREST_FIRST_BOUND_M),
                    ViewVisibility::VISIBLE,
                    PreviewSun,
                ))
                .id();
            Self { app, sun, view }
        }

        fn light(&mut self, sun: Transform, cascades: CascadeShadowConfig) {
            let mut lit = self.app.world_mut().entity_mut(self.sun);
            lit.insert((GlobalTransform::from(sun), cascades));
        }

        fn look(&mut self, eye: Transform, lens: Projection) {
            let mut camera = self.app.world_mut().entity_mut(self.view);
            camera.insert((GlobalTransform::from(eye), lens));
            self.app.update();
        }

        fn of_sun<C: Component>(&self) -> &C {
            self.app.world().get::<C>(self.sun).expect("a sun has it")
        }

        fn maps(&self) -> &[Frustum] {
            &self.of_sun::<CascadesFrusta>().frusta[&self.view]
        }

        /// The planes Bevy itself lays for this view.
        fn bevys_maps(&self) -> Vec<Frustum> {
            self.of_sun::<Cascades>().cascades[&self.view]
                .iter()
                .map(|map| Frustum(ViewFrustum::from_clip_from_world(&map.clip_from_world)))
                .collect()
        }

        fn texels_m(&self) -> Vec<f32> {
            self.of_sun::<Cascades>().cascades[&self.view]
                .iter()
                .map(|map| map.texel_size)
                .collect()
        }

        /// The maps the shader may read for a place this far from the eye.
        fn maps_read_at(&self, depth_m: f32) -> Vec<usize> {
            let config = self.of_sun::<CascadeShadowConfig>();
            let texels_m = self.texels_m();
            let Some(own) = config.bounds.iter().position(|&bound_m| depth_m < bound_m) else {
                return Vec::new();
            };
            let mut read = vec![own];
            if depth_m > (1.0 - config.overlap_proportion) * config.bounds[own] {
                read.push(own + 1);
            }
            if is_todays_sun(config) {
                for map in read.clone() {
                    let Some(&texel_m) = texels_m.get(map) else {
                        continue;
                    };
                    let least_m = shaders_least_edge_m(config, &texels_m, map, depth_m);
                    if WIDEST_EDGE_M.max(least_m) > NEXT_CASCADE_FROM_TEXELS * texel_m {
                        read.push(map + 1);
                    }
                }
            }
            read.retain(|&map| map < texels_m.len());
            read
        }

        fn stand(&mut self, at: Vec3, half_m: f32) -> Entity {
            self.app
                .world_mut()
                .spawn((
                    Mesh3d(Handle::default()),
                    box_of(half_m),
                    GlobalTransform::from_translation(at),
                    InheritedVisibility::VISIBLE,
                ))
                .id()
        }

        /// Whether Bevy's own planes would keep a caster that is in none of the maps.
        fn only_bevy_keeps(&self, caster: Entity, at: Vec3, half_m: f32) -> bool {
            self.maps_with(caster).is_empty()
                && self.bevys_maps().iter().any(|map| keeps(map, at, half_m))
        }

        /// The maps Bevy's own check draws the caster into.
        fn maps_with(&self, caster: Entity) -> Vec<usize> {
            let drawn = &self.of_sun::<CascadesVisibleEntities>().entities[&self.view];
            (0..drawn.len())
                .filter(|&map| drawn[map].entities.contains(&caster))
                .collect()
        }
    }

    fn box_of(half_m: f32) -> Aabb {
        Aabb::from_min_max(Vec3::splat(-half_m), Vec3::splat(half_m))
    }

    fn keeps(map: &Frustum, at: Vec3, half_m: f32) -> bool {
        map.intersects_obb(
            &box_of(half_m),
            &Affine3A::from_translation(at),
            false,
            true,
        )
    }

    /// `least_far_edge_m` of sun_penumbra.wesl, line by line.
    fn shaders_least_edge_m(
        config: &CascadeShadowConfig,
        texels_m: &[f32],
        map: usize,
        eye_distance_m: f32,
    ) -> f32 {
        let last = texels_m.len() - 1;
        let engine_width_m = |map: usize| ENGINE_FILTER_TEXELS * texels_m[map];
        let steepness = steepness_with_the_farthest_bound(config, texels_m[last], eye_distance_m);
        let next_steepness = steepness.min(engine_width_m((map + 1).min(last)).recip());
        let next_share = share_of_next_cascade(config, config.bounds[map], eye_distance_m);
        let share = (1.0 - next_share).max(0.001);
        let width_m = share / (steepness - (1.0 - share) * next_steepness);
        if width_m > 1.01 * engine_width_m(map) {
            width_m
        } else {
            0.0
        }
    }

    #[test]
    fn the_shaders_edges_are_still_the_ones_the_slices_are_made_for() {
        for (name, value) in [
            ("WIDEST_EDGE_M", WIDEST_EDGE_M),
            ("LOOK_ASIDE", LOOK_ASIDE),
            ("NEXT_CASCADE_FROM_TEXELS", NEXT_CASCADE_FROM_TEXELS),
            ("ENGINE_FILTER_TEXELS", ENGINE_FILTER_TEXELS),
        ] {
            let line = format!("const {name}: f32 = {value:?};");
            assert!(PENUMBRA.contains(&line), "{line}");
        }
        for line in [
            "let ratio = pow(reach_m / FARTHEST_FIRST_BOUND_M, 1.0 / f32(TODAYS_CASCADES - 1u));",
            "let step = max(ceil(log(eye_distance_m / FARTHEST_FIRST_BOUND_M) / log(ratio)), 0.0);",
            "let next_bound_m = min(bound_m * ratio, reach_m);",
            "return mix(1.0 / bound_m, 1.0 / next_bound_m, next_share)\n        \
             * reach_m / engine_width_m(light_id, TODAYS_CASCADES - 1u);",
            "return saturate((eye_distance_m / bound_m - 1.0 + overlap) / overlap);",
            "let next_steepness = min(steepness, 1.0 / engine_width_m(light_id, next_index));",
            "let width_m = share / (steepness - (1.0 - share) * next_steepness);",
            "let farthest_look_m = 0.5 * LOOK_ASIDE * max(WIDEST_EDGE_M, least_m);",
            "smoothstep(NEXT_CASCADE_FROM_TEXELS, WIDEST_DISC_TEXELS, width_m / map.texel_m);",
        ] {
            assert!(PENUMBRA.contains(line), "{line}");
        }
    }

    /// The texels Bevy gives today's sun with this first bound.
    fn todays_texels_m(first_bound_m: f32) -> Vec<f32> {
        let mut scene = Scene::over(CoverMap::given_up());
        scene.light(todays_sun(), todays_cascades(first_bound_m));
        scene.look(Transform::IDENTITY, lens(USUAL));
        scene.texels_m()
    }

    #[test]
    fn no_edge_the_shader_asks_for_is_wider_than_the_widest() {
        for eye_m in [5.0, 9.0, 20.0, 33.0, 60.0, 2_400.0] {
            let config = todays_cascades(first_bound_m(eye_m));
            let texels_m = todays_texels_m(first_bound_m(eye_m));
            for (map, &far_m) in config.bounds.iter().enumerate() {
                let widest_m = widest_edge_m(&config, &texels_m, map);
                for step in 1..=2_000_u16 {
                    let depth_m = far_m * f32::from(step) / 2_000.0;
                    let least_m = shaders_least_edge_m(&config, &texels_m, map, depth_m);
                    assert!(
                        least_m <= widest_m * 1.001,
                        "{least_m} m over {widest_m} m, map {map}, {depth_m} m away"
                    );
                }
            }
        }
    }

    #[test]
    fn a_map_starts_where_bevy_blends_it_in_or_one_earlier_for_wide_edges() {
        let config = todays_cascades(NEAREST_FIRST_BOUND_M);
        let fine = [0.001; 4];
        let coarse = [10.0; 4];
        let starts = |texels_m: &[f32]| -> Vec<f32> {
            slices(&config, texels_m)
                .map(|slice| slice.near_m)
                .collect()
        };
        let blended = |map: usize| 0.8 * config.bounds[map];
        let close = |starts: Vec<f32>, expected: [f32; 4]| {
            assert_eq!(starts.len(), expected.len());
            for (start, expected) in starts.iter().zip(expected) {
                assert!((start - expected).abs() < 1e-2, "{starts:?}");
            }
        };
        close(starts(&fine), [0.0, 0.0, blended(0), blended(1)]);
        close(starts(&coarse), [0.0, blended(0), blended(1), blended(2)]);
    }

    #[test]
    fn golden_lights_maps_have_no_soft_edge() {
        let texels_m = [0.5, 1.5];
        for (slice, texel_m) in slices(&city_cascades(), &texels_m).zip(texels_m) {
            assert_eq!(slice.margin_m, MARGIN_M + MARGIN_TEXELS * texel_m);
        }
    }

    #[test]
    fn one_corner_must_clear_the_floor_for_the_whole_remaining_beam() {
        let ray = |start, slope| Ray {
            from: Vec3A::Y * start,
            per_m: Vec3A::Y * slope,
        };
        let rising = ray(-3.0, 1.0);
        let falling = ray(2.0, -1.0);
        let mut beam = Beam {
            eye: Vec3A::Y * 10.0,
            rays: [rising, falling, rising, falling],
        };
        // Different corners clear the floor at each end, but none in the middle.
        assert!(beam.across(1.0).max.y > 10.0 && beam.across(4.0).max.y > 10.0);
        assert!(beam.across(2.5).max.y < 10.0);
        assert!(!beam.clears_floor(1.0, 4.0, 10.0));
        for corner in [ray(4.0, -1.0), ray(-1.0, 1.0), ray(0.0, 0.0)] {
            beam.rays[3] = corner;
            assert!(beam.clears_floor(1.0, 4.0, 10.0));
            assert!(!beam.clears_floor(1.0, 4.0, 10.0_f32.next_up()));
        }
    }

    /// A level island 800 m square and 60 m thick, its top at height 0.
    fn level_island() -> CoverMap {
        level_island_at(0.0)
    }

    fn level_island_at(top_m: f32) -> CoverMap {
        let corners = |height_m: f32| {
            [(-1.0, -1.0), (-1.0, 1.0), (1.0, 1.0), (1.0, -1.0)]
                .map(|(x, z)| Vec3::new(x * 400.0, height_m, z * 400.0))
        };
        let [a, b, c, d] = corners(top_m - 60.0);
        let faces = [square(corners(top_m)), square([d, c, b, a])];
        CoverMap::of_island(faces.as_flattened())
    }

    /// Asserts that Bevy's check draws the caster into every map the shader may read for `shaded`.
    fn assert_shades(scene: &Scene, caster: Entity, eye: &Transform, shaded: Vec3) {
        let depth_m = (shaded - eye.translation).dot(*eye.forward());
        let kept = scene.maps_with(caster);
        for map in scene.maps_read_at(depth_m) {
            assert!(kept.contains(&map), "map {map} of {kept:?}");
        }
    }

    fn eye_on_the_middle() -> Transform {
        Transform::from_xyz(0.0, 30.0, 20.0).looking_at(Vec3::ZERO, Vec3::Y)
    }

    /// A place 300 m toward the sun, so far aside that its shadow misses what that eye sees.
    fn far_off_and_aside() -> Vec3 {
        let to_the_sun = *todays_sun().back();
        to_the_sun * 300.0 + to_the_sun.cross(Vec3::Y).normalize() * 150.0
    }

    #[test]
    fn a_tower_toward_the_sun_stays_only_while_its_shadow_falls_into_the_picture() {
        let mut scene = Scene::over(level_island());
        let eye = eye_on_the_middle();
        let far_off = *todays_sun().back() * 300.0;
        let shading = scene.stand(far_off, 5.0);
        let missing = scene.stand(far_off_and_aside(), 5.0);

        // Bevy rebuilds its planes even on a cache hit.
        for _ in 0..2 {
            scene.look(eye, lens(USUAL));
            assert!(!keeps(&picture_from(&eye), far_off, 5.0), "in sight");
            assert_shades(&scene, shading, &eye, Vec3::ZERO);
            assert!(scene.only_bevy_keeps(missing, far_off_and_aside(), 5.0));
        }
        scene.app.insert_resource(CoverMap::given_up());
        scene.look(eye, lens(USUAL));
        assert!(!scene.maps_with(missing).is_empty());
    }

    #[test]
    fn a_still_views_cached_planes_follow_each_sun_slice_and_lens() {
        let city = level_island();
        let eye = GlobalTransform::from(eye_on_the_middle());
        let ground = city.ground_seen_from(eye.translation()).unwrap();
        let view = View::new(&eye, &lens(USUAL), 500.0);
        let mut cached = CachedSight::new(view, ground);
        cached.update(view, ground, 2);
        let sun = GlobalTransform::from(todays_sun());
        let mut turned = todays_sun();
        turned.rotate_y(0.7);
        let turned = GlobalTransform::from(turned);
        let slice = Slice {
            near_m: 0.0,
            far_m: 180.0,
            margin_m: 2.0,
        };
        let wider = Slice {
            margin_m: 3.0,
            ..slice
        };
        let first = cached.planes(0, slice, &sun);
        assert!(first.is_some());
        assert_eq!(cached.planes(0, slice, &sun), first);
        let changed = cached.planes(0, wider, &sun);
        assert_ne!(changed, first);
        assert_eq!(changed, caster_planes(&cached.sight, wider, &sun));
        let other_light = cached.planes(0, wider, &turned);
        assert_ne!(other_light, changed);
        assert_eq!(other_light, caster_planes(&cached.sight, wider, &turned));
        assert_eq!(cached.planes(1, slice, &sun), first);

        let wide = View::new(&eye, &lens(VERY_WIDE), 500.0);
        cached.update(wide, ground, 1);
        assert_eq!(cached.outlines.len(), 1);
        assert!(cached.outlines[0].is_none());
        let expected = caster_planes(&Sight::of(&wide, ground), wider, &turned);
        assert_eq!(cached.planes(0, wider, &turned), expected);
    }

    #[test]
    fn a_still_camera_reads_the_new_ground_when_one_island_replaces_another() {
        let eye = eye_on_the_middle();
        let planes = |scene: &Scene| {
            scene
                .maps()
                .iter()
                .map(|map| map.half_spaces)
                .collect::<Vec<_>>()
        };
        let mut scene = Scene::over(level_island());
        scene.look(eye, lens(USUAL));
        let before = planes(&scene);

        scene.app.insert_resource(level_island_at(-80.0));
        scene.look(eye, lens(USUAL));
        let mut fresh = Scene::over(level_island_at(-80.0));
        fresh.look(eye, lens(USUAL));
        assert_ne!(before, planes(&fresh));
        assert_eq!(planes(&scene), planes(&fresh));
    }

    /// Without an order between the two, Bevy's check may still come second by chance, so the
    /// schedule itself is asked too.
    #[test]
    fn the_planes_are_laid_before_bevys_check_of_the_same_frame() {
        let mut scene = Scene::as_the_game_orders_it(level_island());
        let missing = scene.stand(far_off_and_aside(), 5.0);

        scene.look(eye_on_the_middle(), lens(USUAL));

        assert!(scene.only_bevy_keeps(missing, far_off_and_aside(), 5.0));
        let world = scene.app.world();
        let planes = world
            .component_id::<CascadesFrusta>()
            .expect("the planes are registered");
        let unordered = world
            .resource::<Schedules>()
            .get(PostUpdate)
            .expect("the schedule")
            .graph()
            .conflicting_systems()
            .iter()
            .any(|(.., over)| over.contains(&planes));
        assert!(!unordered, "nothing orders two systems that use the planes");
    }

    #[test]
    fn a_bush_behind_the_camera_stays_only_while_its_shadow_falls_into_the_picture() {
        let mut scene = Scene::over(level_island());
        let to_the_sun = *todays_sun().back();
        let away = -to_the_sun.with_y(0.0).normalize();
        // The sun stands behind the camera, 5 m over the ground.
        let eye = Transform::from_xyz(0.0, 5.0, 0.0).looking_at(away * 5.0, Vec3::Y);
        let shaded = away * 5.0;
        let over_the_shoulder = shaded + to_the_sun * 12.0;
        let behind = away * -14.0;
        let shading = scene.stand(over_the_shoulder, 0.5);
        let missing = scene.stand(behind, 0.5);

        scene.look(eye, lens(USUAL));

        assert!((over_the_shoulder - eye.translation).dot(*eye.forward()) < 0.0);
        assert_shades(&scene, shading, &eye, shaded);
        assert!(scene.only_bevy_keeps(missing, behind, 0.5));
    }

    /// A kept map is still read when the view has moved, so what is seen now lays no planes for it.
    #[test]
    fn a_kept_map_keeps_the_caster_that_the_present_view_has_no_use_for() {
        let mut scene = Scene::over(level_island());
        scene.app.insert_resource(FarMaps::keeping_the_far_ones());
        let aside = scene.stand(far_off_and_aside(), 5.0);
        let eye = eye_on_the_middle();

        scene.look(eye, lens(USUAL));

        assert!(
            !keeps(&picture_from(&eye), far_off_and_aside(), 5.0),
            "in sight"
        );
        assert_eq!(scene.maps_with(aside), [2, 3]);
    }

    /// What a camera with the usual window has in its picture.
    fn picture_from(eye: &Transform) -> Frustum {
        lens(USUAL).compute_frustum(&GlobalTransform::from(*eye))
    }

    /// An eye as the camera orbits, over a random place of the made-up island or its shores, clear of
    /// the land under it, and its distance from that place.
    fn random_eye(chance: &mut Chance, city: &CoverMap) -> (Transform, f32) {
        let [x, z] = [(); 2].map(|()| chance.between(-SHORE_M, SHORE_M));
        let focus = Vec3::new(x, land_m(x < 0.0, x, z), z);
        let turn = Quat::from_rotation_y(chance.between(0.0, std::f32::consts::TAU))
            * Quat::from_rotation_x(-chance.between(5.0, 86.0).to_radians());
        let distance_m = chance.between(5_f32.log2(), 2_400_f32.log2()).exp2();
        let mut eye = focus + turn * Vec3::Z * distance_m;
        let map = city.standing().expect("the made-up island has a map");
        eye.y = eye.y.max(map.height_m(eye).unwrap_or(f32::MIN));
        (
            Transform::from_translation(eye).with_rotation(turn),
            distance_m,
        )
    }

    /// Lights the scene for a view: today's sun or golden light's, which moves.
    fn light_at_random(scene: &mut Scene, chance: &mut Chance, eye_m: f32) -> Vec3 {
        let (sun, cascades) = if chance.between(0.0, 1.0) < 0.5 {
            (todays_sun(), todays_cascades(first_bound_m(eye_m)))
        } else {
            let bearing = Quat::from_rotation_y(chance.between(0.0, std::f32::consts::TAU));
            let elevation = chance.between(10.0, 80.0).to_radians();
            let sun = shining_from(todays_sun(), bearing * Vec3::X, elevation);
            (sun, city_cascades())
        };
        scene.light(sun, cascades);
        *sun.back()
    }

    /// Something the size of a post anywhere on the way from a seen place to the sun is in every map
    /// the shader may read there. The seen place is on the island, or in the air before it, where
    /// anything may stand; past the shores it is anywhere down to the waterfall's foot.
    #[test]
    fn whatever_shades_a_seen_place_is_kept_in_every_map_read_there() {
        const VIEWS: u16 = 500;
        const PLACES_A_VIEW: u16 = 48;
        const HALF_M: f32 = 0.3;
        let faces = island();
        let city = CoverMap::of_island(&faces);
        let mut scene = Scene::over(CoverMap::of_island(&faces));
        let mut chance = Chance(20_261_223);
        let (mut cases, mut narrowed) = (0_u32, 0_u32);
        for _ in 0..VIEWS {
            let (eye, eye_m) = random_eye(&mut chance, &city);
            let to_the_sun = light_at_random(&mut scene, &mut chance, eye_m);
            let aspect_ratio = chance.one_of([SQUARE, USUAL, VERY_WIDE]);
            scene.look(eye, lens(aspect_ratio));
            let ground = city
                .ground_seen_from(eye.translation)
                .expect("the eye is clear of the island");
            let bevys = scene.bevys_maps();
            narrowed += u32::from(
                scene
                    .maps()
                    .iter()
                    .zip(&bevys)
                    .any(|(ours, bevys)| ours.half_spaces[0] != bevys.half_spaces[0]),
            );
            let up_m = (std::f32::consts::FRAC_PI_4 / 2.0).tan();
            for _ in 0..PLACES_A_VIEW {
                let [across, up] = [(); 2].map(|()| chance.between(-1.0, 1.0));
                let way = eye.rotation * Vec3::new(across * up_m * aspect_ratio, up * up_m, -1.0);
                let foot_m = if way.y < 0.0 {
                    (ground.lowest_m() - eye.translation.y) / way.y
                } else {
                    f32::INFINITY
                };
                let end_m = faces
                    .iter()
                    .filter_map(|&face| meets(face, eye.translation, way))
                    .fold(foot_m.min(super::super::SHADOW_REACH_M), f32::min);
                let depth_m = end_m * chance.one_of([1.0, 1.0, 0.98, 0.7, 0.3]);
                let seen = eye.translation + way * depth_m;
                let caster = seen + to_the_sun * chance.between(0.0, 700.0);
                for map in scene.maps_read_at(depth_m) {
                    assert!(
                        keeps(&scene.maps()[map], caster, HALF_M),
                        "map {map} lost {caster}, which shades {seen}, {depth_m} m from {eye:?}, \
                         aspect {aspect_ratio}, sun {to_the_sun}"
                    );
                }
                cases += 1;
            }
        }
        assert!(cases >= 20_000, "{cases} cases");
        assert!(
            narrowed > u32::from(VIEWS) * 9 / 10,
            "only {narrowed} views have planes of ours"
        );
    }

    /// Every corner of what is seen lies inside every plane, by the whole margin.
    #[test]
    fn the_planes_keep_their_margin_from_the_ends_of_every_beam() {
        let city = CoverMap::of_island(&island());
        let mut chance = Chance(5);
        let texels_m = todays_texels_m(NEAREST_FIRST_BOUND_M);
        let config = todays_cascades(NEAREST_FIRST_BOUND_M);
        let sun = GlobalTransform::from(todays_sun());
        for _ in 0..200 {
            let (eye, _) = random_eye(&mut chance, &city);
            let camera = GlobalTransform::from(eye);
            let lens = lens(chance.one_of([SQUARE, USUAL, VERY_WIDE]));
            let ground = city.ground_seen_from(eye.translation).unwrap();
            let sight = Sight::of(&View::new(&camera, &lens, config.bounds[3]), ground);
            for slice in slices(&config, &texels_m) {
                let planes = caster_planes(&sight, slice, &sun).expect("an outline");
                for corner in sight.corners_in(slice) {
                    let at = (sight.eye + corner).extend(1.0);
                    for plane in planes {
                        let inside_m = plane.normal_d().dot(at);
                        assert!(
                            inside_m > slice.margin_m - 0.1,
                            "{inside_m} m inside, not {slice:?}, from {eye:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn five_edges_hold_every_corner_of_the_outline() {
        let mut chance = Chance(7);
        for _ in 0..2_000 {
            let size_m = chance.one_of([3.0, 40.0, 900.0, 4_000.0]);
            let flatness = chance.one_of([1.0, 0.3, 0.02]);
            let points: Vec<Vec2> = (0..60)
                .map(|_| {
                    let turn = chance.between(0.0, std::f32::consts::TAU);
                    let out_m = size_m * chance.between(0.0, 1.0).sqrt();
                    Vec2::from_angle(turn) * out_m * Vec2::new(1.0, flatness)
                })
                .collect();
            let outline = with_few_edges(outline_of(points.clone())).expect("an outline");
            assert!((3..=5).contains(&outline.len()));
            for (&from, &to) in outline.iter().zip(outline.iter().cycle().skip(1)) {
                let inward = (to - from).perp().normalize();
                for &point in &points {
                    let inside_m = inward.dot(point - from);
                    assert!(inside_m > -1e-5 * size_m - 1e-4, "{inside_m} of {size_m} m");
                }
            }
        }
    }

    #[test]
    fn points_on_one_line_have_no_outline() {
        let line = (0..10_u8).map(|step| Vec2::splat(f32::from(step)));
        assert!(with_few_edges(outline_of(line.collect())).is_none());
        assert!(with_few_edges(outline_of(vec![Vec2::ONE; 4])).is_none());
    }

    fn assert_bevys_planes_stay(city: CoverMap, eye: Transform) {
        let mut scene = Scene::over(city);
        scene.look(eye, lens(USUAL));
        let bevys = scene.bevys_maps();
        assert_eq!(scene.maps().len(), bevys.len());
        for (ours, bevys) in scene.maps().iter().zip(&bevys) {
            assert_eq!(ours.half_spaces, bevys.half_spaces);
        }
    }

    #[test]
    fn without_a_ground_or_from_under_the_surface_bevys_planes_stay() {
        assert_bevys_planes_stay(CoverMap::given_up(), eye_on_the_middle());
        assert_bevys_planes_stay(CoverMap::still_reading(), eye_on_the_middle());
        let under = Transform::from_xyz(0.0, -30.0, 20.0).looking_at(Vec3::ZERO, Vec3::Y);
        assert_bevys_planes_stay(level_island(), under);
    }

    #[test]
    fn a_near_look_at_the_ground_leaves_the_far_maps_empty_and_all_planes_whole() {
        let mut scene = Scene::over(level_island());
        let eye = Transform::from_xyz(0.0, 5.0, 0.1).looking_at(Vec3::ZERO, Vec3::Y);
        let caster = scene.stand(Vec3::ZERO, 1.0);
        scene.look(eye, lens(USUAL));
        let kept = scene.maps_with(caster);
        assert!(kept.contains(&0) && !kept.contains(&3), "{kept:?}");
        for plane in scene.maps().iter().flat_map(|map| map.half_spaces) {
            assert!(plane.normal_d().is_finite());
            assert!((plane.normal().length() - 1.0).abs() < 1e-4);
        }
    }

    /// From beside the island, lower than its top, no surface of it may end a look: what is seen may
    /// be its flank or its hollow.
    #[test]
    fn a_look_from_beside_the_island_goes_on_to_the_lowest_place() {
        let city = level_island();
        let eye = Vec3::new(500.0, -10.0, 0.0);
        let camera = Transform::from_translation(eye).looking_at(Vec3::Y * -30.0, Vec3::Y);
        let ground = city.ground_seen_from(eye).expect("clear of the island");
        let reach_m = super::super::SHADOW_REACH_M;
        let sight = Sight::of(&View::new(&camera.into(), &lens(USUAL), reach_m), ground);
        for (ray, end_m) in &sight.rays {
            let foot_m = ray.depth_under(ground.lowest_m() - eye.y).min(reach_m);
            assert!(*end_m >= foot_m, "{end_m} m of {foot_m} m");
        }
    }
}
