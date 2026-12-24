//! Where a kept map lies: a square of the scene as wide and as fine as Bevy's own map, and the part
//! of the scene that a picture reads from it.

use bevy::{
    light::{CascadeShadowConfig, Cascades, cascade::Cascade},
    math::{BVec3, Mat3A, Vec3A},
    prelude::*,
    shape::{Aabb3d, BoundingVolume},
};

use super::{
    super::{
        PreviewSun, TODAYS_CASCADES,
        caster_planes::{Slice, slices},
        sun_penumbra::is_todays_sun,
    },
    FIRST_KEPT, FarMap, FarMaps, PICTURES_AT_REST, Redraw, SunAndView,
};
use crate::home::{art::city::NewCity, driver::HomeLook};

/// What throws or takes a shadow in Home and is no part of the city, as boxes in the world (east,
/// up, south). The city's own box comes from its register.
const BESIDE_THE_CITY_M: [[Vec3; 2]; 7] = [
    // The waterfall, down to where it fades.
    [
        Vec3::new(186.0, 1_270.0, 274.0),
        Vec3::new(353.0, 1_602.0, 350.0),
    ],
    // The districts F2 shows: masts, bower, ledges, skirts, stillworks and roots.
    [
        Vec3::new(-600.0, 1_650.0, -680.0),
        Vec3::new(-100.0, 1_750.0, -560.0),
    ],
    [
        Vec3::new(50.0, 1_500.0, -740.0),
        Vec3::new(550.0, 1_600.0, -540.0),
    ],
    [
        Vec3::new(700.0, 1_450.0, -350.0),
        Vec3::new(1_300.0, 1_600.0, 350.0),
    ],
    [
        Vec3::new(-1_150.0, 1_450.0, -350.0),
        Vec3::new(-750.0, 1_550.0, 350.0),
    ],
    [
        Vec3::new(-450.0, 1_480.0, 450.0),
        Vec3::new(450.0, 1_590.0, 510.0),
    ],
    [
        Vec3::new(-700.0, 1_400.0, 450.0),
        Vec3::new(-500.0, 1_440.0, 510.0),
    ],
];
/// Room round the scene for what sways, turns or rises.
const SPARE_M: f32 = 10.0;

/// Asks the city for its box until it has one; its parts do not change after that.
pub(super) fn learn_the_citys_box(
    city: Option<Res<NewCity>>,
    look: Option<Res<HomeLook>>,
    mut far: ResMut<FarMaps>,
) {
    if far.city.is_some() {
        return;
    }
    if let (Some(city), Some(look)) = (city, look) {
        far.city = city.box_round_its_parts(Vec3::Y * look.table.root_height_m());
    }
}

impl FarMap {
    /// Keeps the map where it is if it still serves, and else has one drawn for this picture.
    fn lay(&mut self, wanted: &Wanted) {
        self.stands = false;
        self.drawn_anew = self.outdated_by(wanted).map(|outdated| {
            self.kept = None;
            self.draw_anew(wanted, outdated)
        });
    }

    fn outdated_by(&self, wanted: &Wanted) -> Option<Redraw> {
        match &self.kept {
            Some(kept) => kept.outdated_by(wanted),
            None => Some(Redraw::NothingStood),
        }
    }

    /// Keeps the candidate once the view rests in it. Until then the picture has Bevy's own map.
    /// Tells why the map is drawn.
    fn draw_anew(&mut self, wanted: &Wanted, outdated: Redraw) -> Redraw {
        let before = self.candidate.take();
        let why = before.as_ref().map_or(outdated, |candidate| candidate.why);
        let Some(mut candidate) = before
            .filter(|candidate| candidate.square.outdated_by(wanted).is_none())
            .or_else(|| Candidate::for_view(wanted, why))
        else {
            return Redraw::DoesNotFit;
        };
        if candidate.pictures_served == PICTURES_AT_REST {
            self.kept = Some(candidate.square);
            return why;
        }
        candidate.pictures_served += 1;
        self.candidate = Some(candidate);
        Redraw::OnTheMove
    }
}

/// A square that is kept if it goes on serving the view.
pub(super) struct Candidate {
    square: Kept,
    /// Why the map before it was given up.
    why: Redraw,
    pictures_served: u32,
}

impl Candidate {
    fn for_view(wanted: &Wanted, why: Redraw) -> Option<Self> {
        Some(Self {
            square: Kept::for_view(wanted)?,
            why,
            pictures_served: 0,
        })
    }
}

/// What a picture asks of a map.
struct Wanted<'a> {
    /// The part of the scene the picture reads from the map, along the light's right and up.
    read: Rect,
    /// The map as Bevy lays it.
    fresh: &'a Cascade,
    sun: Quat,
    /// The scene along the light's own axes: right, up and toward the sun.
    scene: &'a Aabb3d,
}

/// A map that stays in its place.
pub(super) struct Kept {
    sun: Quat,
    square: Rect,
    cascade: Cascade,
}

impl Kept {
    #[cfg(test)]
    pub(super) fn anywhere() -> Self {
        Self {
            sun: Quat::IDENTITY,
            square: Rect::default(),
            cascade: Cascade::default(),
        }
    }

    /// A map as wide and as fine as Bevy's round what is read. It hangs over the scene's edge as
    /// little as it can, for nothing is read out there. None if it cannot hold all that is read.
    fn for_view(wanted: &Wanted) -> Option<Self> {
        let &Wanted {
            read,
            fresh,
            sun,
            scene,
        } = wanted;
        let diameter_m = 2.0 / fresh.clip_from_cascade.x_axis.x;
        let texel_m = fresh.texel_size;
        let half = Vec2::splat(0.5 * diameter_m);
        let lowest = scene.min.truncate() + half;
        // The snap below takes up to a texel off, which must not bare the scene's far edge. The
        // second texel is for rounding.
        let highest = scene.max.truncate() - half + 2.0 * texel_m;
        let middle = Vec2::select(
            lowest.cmpgt(highest),
            0.5 * (lowest + highest),
            read.center().max(lowest).min(highest),
        );
        // On Bevy's grid of texels, where edges stay still from one map to the next.
        let middle = (middle / texel_m).floor() * texel_m;
        let square = Rect {
            min: middle - half,
            max: middle + half,
        };
        holds(square, read).then(|| Self {
            sun,
            square,
            cascade: cascade_over(middle, fresh, sun, scene),
        })
    }

    fn outdated_by(&self, wanted: &Wanted) -> Option<Redraw> {
        if self.sun != wanted.sun {
            Some(Redraw::Sun)
        } else if fineness(&self.cascade) != fineness(wanted.fresh) {
            Some(Redraw::Size)
        } else if !holds(self.square, wanted.read) {
            Some(Redraw::View)
        } else {
            None
        }
    }
}

/// Bevy's map moved over `middle` along the light's right and up, and as deep as the whole scene.
fn cascade_over(middle: Vec2, fresh: &Cascade, sun: Quat, scene: &Aabb3d) -> Cascade {
    // As Bevy does it: the inverse of a turn is its transpose, and never drifts.
    let world_from_light = Mat4::from_quat(sun);
    let light_from_world = world_from_light.transpose();
    let nearest_to_the_sun = middle.extend(scene.max.z);
    let clip_from_cascade = Mat4::from_cols(
        fresh.clip_from_cascade.x_axis,
        fresh.clip_from_cascade.y_axis,
        // Depth is 1 at the end nearer to the sun and 0 at the other.
        Vec4::Z / (scene.max.z - scene.min.z),
        Vec4::new(0.0, 0.0, 1.0, 1.0),
    );
    let cascade_from_world = Mat4::from_cols(
        light_from_world.x_axis,
        light_from_world.y_axis,
        light_from_world.z_axis,
        (-nearest_to_the_sun).extend(1.0),
    );
    Cascade {
        world_from_cascade: Mat4::from_cols(
            world_from_light.x_axis,
            world_from_light.y_axis,
            world_from_light.z_axis,
            world_from_light * nearest_to_the_sun.extend(1.0),
        ),
        clip_from_cascade,
        clip_from_world: clip_from_cascade * cascade_from_world,
        texel_size: fresh.texel_size,
    }
}

/// A map's scale and the size of its texels, to the bit.
fn fineness(cascade: &Cascade) -> [u32; 2] {
    [cascade.clip_from_cascade.x_axis.x, cascade.texel_size].map(f32::to_bits)
}

fn holds(outer: Rect, inner: Rect) -> bool {
    outer.min.cmple(inner.min).all() && outer.max.cmpge(inner.max).all()
}

fn box_round(points: impl IntoIterator<Item = Vec3A>) -> Aabb3d {
    let none = Aabb3d {
        min: Vec3A::INFINITY,
        max: Vec3A::NEG_INFINITY,
    };
    points.into_iter().fold(none, |round, point| Aabb3d {
        min: round.min.min(point),
        max: round.max.max(point),
    })
}

/// The city and what is beside it, with spare room, along the axes of a light.
fn scene_along(light_from_world: Mat3A, city: Aabb3d) -> Aabb3d {
    let city = [city.min, city.max].map(Vec3::from);
    let boxes = std::iter::once(city).chain(BESIDE_THE_CITY_M);
    let corners = boxes.flat_map(|[from, to]| {
        (0..8_u8).map(move |corner| {
            let far_side = BVec3::new(corner & 1 != 0, corner & 2 != 0, corner & 4 != 0);
            light_from_world * Vec3A::from(Vec3::select(far_side, to, from))
        })
    });
    box_round(corners).grow(Vec3A::splat(SPARE_M))
}

/// The part of the scene for which the picture reads a map, along the light's right and up. For a
/// view past the scene it is the scene's edge beside the view.
fn read_part(
    slice: Slice,
    camera: &GlobalTransform,
    lens: &Projection,
    light_from_world: Mat3A,
    scene: &Aabb3d,
) -> Rect {
    let corners = lens
        .get_frustum_corners(-slice.near_m, -slice.far_m)
        .map(|corner| light_from_world * camera.affine().transform_point3a(corner));
    let seen = box_round(corners);
    let margin = Vec2::splat(slice.margin_m);
    let [from, to] = [scene.min, scene.max].map(Vec3A::truncate);
    Rect {
        min: (seen.min.truncate() - margin).clamp(from, to),
        max: (seen.max.truncate() + margin).clamp(from, to),
    }
}

type SunOfTheMaps = (
    Entity,
    &'static DirectionalLight,
    &'static GlobalTransform,
    &'static CascadeShadowConfig,
    &'static mut Cascades,
);

/// Puts the kept maps in the place of the ones Bevy has just laid.
pub(super) fn lay_the_far_maps(
    mut far: ResMut<FarMaps>,
    cameras: Query<(Entity, &GlobalTransform, &Projection), With<Camera3d>>,
    mut suns: Query<SunOfTheMaps, With<PreviewSun>>,
) {
    let (Ok((view, camera, lens)), Ok((sun, light, placed, config, mut cascades))) =
        (cameras.single(), suns.single_mut())
    else {
        far.let_go();
        return;
    };
    let Some(city) = far.city else {
        far.let_go();
        return;
    };
    let is_kept = light.shadow_maps_enabled && is_todays_sun(config);
    let Some(maps) = cascades
        .cascades
        .get_mut(&view)
        .filter(|maps| is_kept && maps.len() == TODAYS_CASCADES)
    else {
        far.let_go();
        return;
    };
    let drawn_for = Some(SunAndView { sun, view });
    if far.drawn_for != drawn_for {
        far.let_go();
        far.drawn_for = drawn_for;
    }

    let turn = placed.rotation();
    let light_from_world = Mat3A::from_quat(turn).transpose();
    let scene = scene_along(light_from_world, city);
    let texels_m: Vec<f32> = maps.iter().map(|map| map.texel_size).collect();
    let far_ones = maps
        .iter_mut()
        .zip(slices(config, &texels_m))
        .skip(FIRST_KEPT);
    for (far_map, (map, slice)) in far.maps.iter_mut().zip(far_ones) {
        far_map.lay(&Wanted {
            read: read_part(slice, camera, lens, light_from_world, &scene),
            fresh: map,
            sun: turn,
            scene: &scene,
        });
        if let Some(kept) = &far_map.kept {
            *map = kept.cascade.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::{FRAC_PI_4, TAU};

    use bevy::{ecs::system::RunSystemOnce, light::DirectionalLightShadowMap};

    use super::{
        super::{
            super::{
                NEAREST_FIRST_BOUND_M,
                caster_planes::tests::{Chance, todays_sun},
                first_bound_m, todays_cascades,
            },
            PICTURES_A_ROUND,
            tests::{
                BOTH, CITY, FAR_EAST, FAR_WEST, MIDDLE, NOTHING, Scene,
                assert_both_are_kept_once_at_rest, both, eye_on, eye_on_the_middle, lens,
            },
        },
        *,
    };
    use crate::{
        home::{art::city::stand_in, layout::builtin_table},
        tests::Scratch,
    };

    /// The jump takes Bevy's own map, and a square is kept once the view is seen to rest.
    #[test]
    fn a_jump_of_the_camera_draws_the_map_it_leaves_in_that_picture() {
        let mut scene = Scene::at_rest();
        scene.look_from(eye_on(FAR_EAST));
        // The last map's square holds the whole scene, so no jump leaves it.
        assert_the_third_map_is_bevys_until_the_view_rests(&mut scene);
        assert_eq!(scene.picture_but_turns(), [(2, Redraw::View)]);
        assert!(scene.keeps(2));
        assert_eq!(scene.picture_but_turns(), NOTHING);
    }

    fn assert_the_third_map_is_bevys_until_the_view_rests(scene: &mut Scene) {
        for _ in 0..PICTURES_AT_REST {
            assert_eq!(scene.picture_but_turns(), [(2, Redraw::OnTheMove)]);
            assert!(!scene.keeps(2));
        }
    }

    /// Only the third map: the last one's square serves wherever the view goes, so it may be kept.
    #[test]
    fn a_view_that_leaves_every_square_after_a_few_pictures_never_gets_a_kept_map() {
        let mut scene = Scene::at_rest();
        for place in [FAR_EAST, FAR_WEST, MIDDLE].repeat(4) {
            scene.look_from(eye_on(place));
            assert_the_third_map_is_bevys_until_the_view_rests(&mut scene);
        }
        assert_eq!(scene.picture_but_turns(), [(2, Redraw::View)]);
        assert_eq!(scene.picture_but_turns(), NOTHING);
    }

    /// No square serves both places, so neither picture's square is ever worth keeping.
    #[test]
    fn a_view_that_alternates_between_two_places_never_pays_for_a_whole_square() {
        let mut scene = Scene::at_rest();
        for place in [FAR_EAST, MIDDLE].repeat(6) {
            scene.look_from(eye_on(place));
            assert_eq!(scene.picture_but_turns(), [(2, Redraw::OnTheMove)]);
            assert!(!scene.keeps(2));
        }
    }

    /// Looks from ever farther east, coming back in between, until a kept map is left.
    fn move_just_past_the_edge(scene: &mut Scene) -> Vec<(usize, Redraw)> {
        for step in 1..=250_u8 {
            scene.look_from(eye_on(MIDDLE + Vec3::X * 5.0 * f32::from(step)));
            let drawn = scene.picture_but_turns();
            if !drawn.is_empty() {
                return drawn;
            }
            scene.look_from(eye_on_the_middle());
            assert_eq!(scene.picture_but_turns(), NOTHING);
        }
        panic!("no move left a square");
    }

    #[test]
    fn a_small_move_past_the_edge_costs_a_few_of_bevys_maps_and_one_kept_drawing() {
        let mut scene = Scene::at_rest();
        assert_eq!(
            move_just_past_the_edge(&mut scene),
            [(2, Redraw::OnTheMove)]
        );
        for _ in 1..PICTURES_AT_REST {
            assert_eq!(scene.picture_but_turns(), [(2, Redraw::OnTheMove)]);
        }
        assert_eq!(scene.picture_but_turns(), [(2, Redraw::View)]);
        for _ in 0..PICTURES_A_ROUND {
            assert_eq!(scene.picture_but_turns(), NOTHING);
        }
    }

    #[test]
    fn another_lens_draws_both() {
        let mut scene = Scene::at_rest();
        scene.give(scene.view, lens(4.0 / 3.0));
        assert_both_are_kept_once_at_rest(&mut scene, Redraw::Size);
    }

    #[test]
    fn a_size_that_changes_in_every_picture_keeps_no_map() {
        let mut scene = Scene::at_rest();
        for aspect_ratio in [4.0 / 3.0, 16.0 / 9.0].repeat(6) {
            scene.give(scene.view, lens(aspect_ratio));
            assert_eq!(scene.picture_but_turns(), both(Redraw::OnTheMove));
            assert!(BOTH.iter().all(|&map| !scene.keeps(map)));
        }
    }

    #[test]
    fn after_a_quick_movement_both_maps_are_kept_once_the_view_rests() {
        let mut scene = Scene::at_rest();
        for (place, aspect_ratio) in [(FAR_EAST, 4.0 / 3.0), (MIDDLE, 16.0 / 9.0)].repeat(3) {
            scene.look_from(eye_on(place));
            scene.give(scene.view, lens(aspect_ratio));
            scene.picture();
            assert!(!scene.keeps(2));
        }
        scene.look_from(eye_on(FAR_WEST));
        scene.give(scene.view, lens(4.0 / 3.0));
        assert_both_are_kept_once_at_rest(&mut scene, Redraw::Size);
        assert_eq!(scene.picture_but_turns(), NOTHING);
    }

    #[test]
    fn another_size_of_the_shadow_maps_draws_both() {
        let mut scene = Scene::at_rest();
        scene
            .app
            .insert_resource(DirectionalLightShadowMap { size: 2_048 });
        assert_both_are_kept_once_at_rest(&mut scene, Redraw::Size);
    }

    /// The last map is as wide with either, so it still is what it would be drawn as.
    #[test]
    fn other_cascades_draw_the_map_they_change() {
        let mut scene = Scene::at_rest();
        scene.give(scene.sun, todays_cascades(first_bound_m(33.0)));
        assert_the_third_map_is_bevys_until_the_view_rests(&mut scene);
        assert_eq!(scene.picture_but_turns(), [(2, Redraw::Size)]);
    }

    #[test]
    fn a_sun_that_turns_draws_both() {
        let mut scene = Scene::at_rest();
        let turned = Transform::from_rotation(Quat::from_rotation_y(0.001)) * todays_sun();
        scene.give(scene.sun, GlobalTransform::from(turned));
        assert_both_are_kept_once_at_rest(&mut scene, Redraw::Sun);
    }

    fn is_in_one_of(boxes: impl IntoIterator<Item = [Vec3; 2]>, place: Vec3) -> bool {
        boxes
            .into_iter()
            .any(|[from, to]| place.cmpge(from).all() && place.cmple(to).all())
    }

    fn is_in_the_scene(place: Vec3) -> bool {
        let city = [CITY.min, CITY.max].map(Vec3::from);
        is_in_one_of(std::iter::once(city).chain(BESIDE_THE_CITY_M), place)
    }

    /// An eye as the camera orbits, over any part of the scene, and its distance from its focus.
    fn random_eye(chance: &mut Chance) -> (Transform, f32) {
        let focus = Vec3::new(
            chance.between(-1_150.0, 1_300.0),
            chance.between(1_600.0, 1_700.0),
            chance.between(-740.0, 510.0),
        );
        let turn = Quat::from_rotation_y(chance.between(0.0, TAU))
            * Quat::from_rotation_x(-chance.between(12.0, 86.0).to_radians());
        let distance_m = chance.between(5_f32.log2(), 2_400_f32.log2()).exp2();
        let eye = Transform::from_translation(focus + turn * Vec3::Z * distance_m);
        (eye.with_rotation(turn), distance_m)
    }

    /// Asserts that the maps hold, with the room the shader needs beside it, each place the picture
    /// reads from them. Returns how many places it found.
    fn assert_the_maps_hold_what_is_read(
        scene: &Scene,
        chance: &mut Chance,
        eye: &Transform,
        config: &CascadeShadowConfig,
    ) -> u32 {
        let maps = scene.maps();
        let texels_m: Vec<f32> = maps.iter().map(|map| map.texel_size).collect();
        let half_height = (FRAC_PI_4 / 2.0).tan();
        let mut places = 0;
        for (map, slice) in slices(config, &texels_m).into_iter().enumerate() {
            if !scene.keeps(map) {
                continue;
            }
            // In the last map this room may lie past the scene, where nothing is read.
            let room_m = slice.margin_m.min(SPARE_M);
            let edge = 1.0 - room_m * maps[map].clip_from_cascade.x_axis.x;
            for _ in 0..200 {
                let depth_m = chance.between(slice.near_m, slice.far_m);
                let [across, up] = [(); 2].map(|()| chance.between(-1.0, 1.0) * half_height);
                let look = Vec3::new(across * 16.0 / 9.0, up, -1.0) * depth_m;
                let place = eye.transform_point(look);
                if !is_in_the_scene(place) {
                    continue;
                }
                places += 1;
                let clip = maps[map].clip_from_world.project_point3(place);
                assert!(
                    clip.truncate().abs().max_element() <= edge + 1e-3
                        && (0.0..=1.0).contains(&clip.z),
                    "map {map}, eye {eye:?}: {place} is at {clip}"
                );
            }
        }
        places
    }

    /// Each eye stays for some pictures and drifts, so that maps kept from an earlier picture are
    /// asked too: the first pictures of an eye mostly have Bevy's own map. The near and far ends of
    /// each part and the room beside it are those of `slices`, as in the game, so a wrong margin
    /// there would pass here: the tests of `caster_planes.rs` tie these numbers to the shader.
    #[test]
    fn a_kept_map_holds_every_place_the_picture_can_read_from_it() {
        let mut scene = Scene::at_rest();
        let mut chance = Chance(24_122_026);
        let (mut places, mut stood) = (0, [0; 2]);
        for _ in 0..300 {
            let (mut eye, distance_m) = random_eye(&mut chance);
            let config = todays_cascades(first_bound_m(distance_m));
            scene.give(scene.sun, config.clone());
            for _ in 0..PICTURES_AT_REST + 4 {
                scene.look_from(eye);
                scene.app.update();
                for (count, map) in stood.iter_mut().zip(BOTH) {
                    *count += usize::from(scene.stands(map));
                }
                places += assert_the_maps_hold_what_is_read(&scene, &mut chance, &eye, &config);
                eye.translation += eye.right() * chance.between(0.0, 0.1) * distance_m;
            }
        }
        assert!(places > 10_000, "only {places} places were asked");
        assert!(
            stood.iter().all(|&count| count > 100),
            "only {stood:?} of 2,400 pictures found the maps standing"
        );
    }

    /// Some close and steep views read from a wider part than a map as wide as Bevy's can cover.
    #[test]
    fn a_view_that_no_square_holds_gets_bevys_map_and_one_that_fits_is_kept_again() {
        let mut scene = Scene::at_rest();
        let mut chance = Chance(24_122_026);
        let found = (0..2_000).any(|_| {
            let (eye, distance_m) = random_eye(&mut chance);
            scene.give(scene.sun, todays_cascades(first_bound_m(distance_m)));
            scene.look_from(eye);
            scene.picture().contains(&(2, Redraw::DoesNotFit))
        });
        assert!(found, "a square held every view");
        assert!(!scene.keeps(2));
        assert!(scene.picture().contains(&(2, Redraw::DoesNotFit)));

        // Back to a view that fits: Bevy's map until it is seen to rest.
        scene.give(scene.sun, todays_cascades(NEAREST_FIRST_BOUND_M));
        scene.look_from(eye_on_the_middle());
        assert_the_third_map_is_bevys_until_the_view_rests(&mut scene);
        assert!(scene.picture().contains(&(2, Redraw::NothingStood)));
        assert!(scene.keeps(2));
        assert!(scene.picture().iter().all(|&(_, why)| why == Redraw::Turn));
    }

    #[test]
    fn the_far_maps_learn_the_box_round_the_citys_parts_from_its_root() {
        let scratch = Scratch::new("far-maps-city-box");
        let mut app = App::new();
        app.add_plugins((TaskPoolPlugin::default(), AssetPlugin::default()))
            .init_asset::<WorldAsset>()
            .init_resource::<FarMaps>();
        stand_in::stream_into(&mut app, &scratch.0.join("city"));
        let world = app.world_mut();
        world.run_system_once(learn_the_citys_box).unwrap();
        let round = world.resource::<FarMaps>().city;
        let round = round.expect("the parts are known");
        let [min, max] = [
            Vec3A::new(0.0, 1_600.0, -40.0),
            Vec3A::new(130.0, 1_628.9, 180.0),
        ];
        assert!(round.min.abs_diff_eq(min, 1e-3), "{}", round.min);
        assert!(round.max.abs_diff_eq(max, 1e-3), "{}", round.max);
    }

    /// F2's districts throw shadows too.
    #[test]
    fn the_scene_holds_every_district() {
        for district in builtin_table().silhouettes {
            let [x, z] = district.centre_m.map(|middle| middle as f32);
            let [width, depth] = district.size_m.map(|size| size as f32 * 0.5);
            let [bottom, top] = district.alt_m.map(|height| height as f32);
            for corner in [
                Vec3::new(x - width, bottom, z - depth),
                Vec3::new(x + width, top, z + depth),
            ] {
                assert!(
                    is_in_one_of(BESIDE_THE_CITY_M, corner),
                    "{}: {corner}",
                    district.district
                );
            }
        }
    }
}
