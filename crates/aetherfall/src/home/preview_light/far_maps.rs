//! The two far shadow maps of today's sun stay standing and are drawn again only when needed.
//!
//! Bevy lays each map round the view and draws it anew in every picture. The third and the fourth
//! map show what is far from the eye, where almost nothing moves.
//!
//! - **How.** A kept map covers a fixed square of the scene, as wide and as fine as Bevy's own, so it
//!   serves every view that reads only from inside the square. The render world takes a map that
//!   stands off the view's list of maps to draw, and then nothing clears it.
//! - **Drawn at once**, in the same picture, when anything it was drawn from changes: [`Redraw`] has
//!   the reasons. What throws shadows into a map is compared by [`Throwers`]. A map that has to be
//!   laid anew waits for the view to rest, and the picture takes Bevy's own map until it does.
//! - **Drawn in turn**, every eighth picture and the two never in the same one, while anything
//!   changes and for a while after: that puts right whatever [`Throwers`] cannot see and whatever
//!   was not ready. Then the maps rest until the next change. `far_maps/unrest.rs` tells which is so.
//! - **The whole square.** A kept map outlives the view it was drawn in, so what the picture sees must
//!   not choose its casters: `caster_planes.rs` and `gardens/shadow_maps.rs` ask [`FarMaps::keeps`]
//!   and leave such a map alone.
//! - **When in doubt** Bevy's own way: with a second 3D camera or none, another sun than today's, a
//!   city whose parts are not known yet, a square that cannot hold all that the picture reads, or a
//!   view on the move. A kept map draws its whole square and Bevy's only what the picture needs, so
//!   one laid anew every few pictures would be the dearer. So a square is kept only after it would
//!   have served [`PICTURES_AT_REST`] pictures in a row.
//! - **Hidden things.** Bevy's hiding test never reads a kept map's old depth: it runs in a shadow map
//!   only when the light carries `OcclusionCulling`, and here only cameras do.
//! - **Faster movers**, such as walkers and birds one day, would show their steps in a kept map: such
//!   a thing would say "not in a kept map" by a marker of its own, and [`decide_which_maps_stand`]
//!   would take it off the lists of the kept maps.
//! - **Its parts:** where a kept map lies (`far_maps/square.rs`), what throws into it and whether it
//!   stands (`far_maps/throwers.rs`), how long the turns go on (`far_maps/unrest.rs`), and the
//!   render world's step (`far_maps/standing.rs`).
//! - **`gt_*`.** None fits: `gt_gpu` sizes the shadow maps, and no template crate draws them.

mod square;
mod standing;
mod throwers;
mod unrest;

use std::{
    array,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use bevy::{
    asset::AssetEventSystems,
    light::SimulationLightSystems,
    pbr::prepare_lights,
    prelude::*,
    render::{ExtractSchedule, Render, RenderApp, RenderSystems},
    shape::Aabb3d,
};

use self::{
    square::{Candidate, Kept, lay_the_far_maps, learn_the_citys_box},
    standing::{Standing, leave_standing_maps_alone, take_over_which_maps_stand},
    throwers::{ForAMap, Throwers, decide_which_maps_stand},
    unrest::{Calm, WaitingCasters, tell_of_waiting_casters},
};
use super::{TODAYS_CASCADES, sun_penumbra::stretch_the_cascades_along_the_rays};
use crate::{AppState, home::art::sun_record::RecordCarried};

/// The maps before this one show what is near the eye.
const FIRST_KEPT: usize = 2;
const KEPT: usize = TODAYS_CASCADES - FIRST_KEPT;

/// Until the maps rest, each has its turn once in so many pictures.
const PICTURES_A_ROUND: u32 = 8;
/// The picture of the round in which each kept map has its turn.
const TURNS: [u32; KEPT] = [0, PICTURES_A_ROUND / 2];
/// So many pictures after the city is ready both maps are still drawn in each: two rounds, for
/// what arrives with the first ones.
const FIRST_PICTURES: u32 = 2 * PICTURES_A_ROUND;
/// So many pictures a square must serve before it is kept: a whole square drawn costs about as much
/// as so many of Bevy's own maps.
const PICTURES_AT_REST: u32 = 4;

pub(super) fn add(app: &mut App) {
    let redraws = Redraws::default();
    let waiting_casters = WaitingCasters::default();
    app.init_resource::<FarMaps>()
        .init_resource::<Time<Real>>()
        .insert_resource(redraws.clone())
        .insert_resource(waiting_casters.clone())
        .add_systems(OnExit(AppState::Home), forget_the_far_maps)
        .add_systems(
            PostUpdate,
            (
                learn_the_citys_box.before(lay_the_far_maps),
                lay_the_far_maps
                    .after(SimulationLightSystems::UpdateDirectionalLightCascades)
                    .after(stretch_the_cascades_along_the_rays)
                    .before(SimulationLightSystems::UpdateLightFrusta),
                decide_which_maps_stand
                    .in_set(FarMapsDecided)
                    .after(RecordCarried)
                    .after(SimulationLightSystems::CheckLightVisibility)
                    // A mesh that has just loaded is drawn in this very picture.
                    .after(AssetEventSystems),
            )
                .run_if(in_state(AppState::Home)),
        );
    if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
        standing::add_shadow_batching(render_app);
        render_app
            .init_resource::<Standing>()
            .insert_resource(redraws)
            .insert_resource(waiting_casters)
            .add_systems(ExtractSchedule, take_over_which_maps_stand)
            .add_systems(
                Render,
                (
                    leave_standing_maps_alone
                        .in_set(RenderSystems::PrepareViews)
                        .after(prepare_lights),
                    tell_of_waiting_casters.in_set(RenderSystems::Cleanup),
                ),
            );
    }
}

/// Reads Bevy's lists of casters. Whoever changes the lists comes after it.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub(in crate::home) struct FarMapsDecided;

/// Why a far map is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Redraw {
    /// There was no map to keep: at the start, or shadows, today's light or a view that fits came
    /// back.
    NothingStood,
    /// No square of its size holds all that the picture reads, so Bevy's own map serves this one.
    DoesNotFit,
    /// The view does not rest, so Bevy's own map serves this picture.
    OnTheMove,
    /// The picture reads from outside the square.
    View,
    /// The sun has turned.
    Sun,
    /// Its width or its texels are others: the lens, the cascades or the shadow maps' size.
    Size,
    /// The recorded sun shadows have come or gone. While they are in use, the plants that they hold
    /// whole are in no map, and Bevy's lists, which [`Throwers`] compares, do not show it.
    Record,
    /// A mesh has finished loading.
    Mesh,
    /// Something that throws a shadow into it has come, gone or been hidden.
    Throwers,
    /// The city has only just arrived, or not yet.
    Arriving,
    /// Its turn, while the maps do not rest yet.
    Turn,
    /// The shadow texture is another one, which holds nothing yet.
    Texture,
}

const REASONS: usize = Redraw::Texture as usize + 1;

/// How often each far map was drawn since the game started, by the reason. The render world counts
/// into the same numbers.
#[derive(Resource, Clone, Default)]
pub(crate) struct Redraws(Arc<[[AtomicU64; REASONS]; KEPT]>);

impl Redraws {
    /// The map is counted from 0, so the far ones are 2 and 3. Every other map has no count.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "for the slow-spot recorder, which does not ask yet"
        )
    )]
    pub(crate) fn of(&self, map: usize, why: Redraw) -> Option<u64> {
        let counts = self.0.get(map.checked_sub(FIRST_KEPT)?)?;
        Some(counts[why as usize].load(Ordering::Relaxed))
    }

    fn count(&self, kept: usize, why: Redraw) {
        self.0[kept][why as usize].fetch_add(1, Ordering::Relaxed);
    }
}

#[derive(Resource, Default)]
pub(in crate::home) struct FarMaps {
    maps: [FarMap; KEPT],
    drawn_for: Option<SunAndView>,
    /// Counted from the city's arrival.
    pictures: u32,
    calm: Calm,
    /// The box round the city's parts in the world, made once when they are known.
    city: Option<Aabb3d>,
}

#[derive(Clone, Copy, PartialEq)]
struct SunAndView {
    sun: Entity,
    view: Entity,
}

#[derive(Default)]
struct FarMap {
    kept: Option<Kept>,
    /// Why this picture cannot do with the map as it stood, if so.
    drawn_anew: Option<Redraw>,
    /// The square that will be kept if the view rests.
    candidate: Option<Candidate>,
    /// Keep the last drawing intact while collecting this frame's casters.
    thrown_by: Throwers,
    picture: ForAMap,
    stands: bool,
}

impl FarMaps {
    /// Whether today's sun has this map kept, so that it needs the casters of its whole square.
    pub(in crate::home) fn keeps(&self, map: usize) -> bool {
        map.checked_sub(FIRST_KEPT)
            .and_then(|kept| self.maps.get(kept))
            .is_some_and(|map| map.kept.is_some())
    }

    fn let_go(&mut self) {
        self.maps = default();
        self.drawn_for = None;
    }

    fn count_the_picture(&mut self, city_is_ready: bool) {
        self.pictures = if city_is_ready {
            self.pictures.wrapping_add(1)
        } else {
            0
        };
    }

    fn city_is_arriving(&self) -> bool {
        self.pictures <= FIRST_PICTURES
    }

    /// Why each map would be drawn in this picture though it shows nothing new.
    fn routine(&self) -> [Option<Redraw>; KEPT] {
        TURNS.map(|turn| {
            if self.city_is_arriving() {
                Some(Redraw::Arriving)
            } else {
                let has_its_turn = self.pictures % PICTURES_A_ROUND == turn;
                (has_its_turn && !self.calm.has_settled()).then_some(Redraw::Turn)
            }
        })
    }

    fn standing(&self) -> Standing {
        Standing(array::from_fn(|kept| self.maps[kept].stands))
    }
}

#[cfg(test)]
impl FarMaps {
    /// With a made-up box for the city. The game learns it from the city's parts, which only the
    /// city can make.
    fn over_a_city(city: Aabb3d) -> Self {
        Self {
            city: Some(city),
            ..default()
        }
    }

    /// Far maps that are kept wherever they are, for the tests of those who ask [`Self::keeps`].
    pub(in crate::home) fn keeping_the_far_ones() -> Self {
        let mut far = Self::default();
        for map in &mut far.maps {
            map.kept = Some(Kept::anywhere());
        }
        far
    }
}

/// Another state's sun may draw into the same texture.
fn forget_the_far_maps(mut far: ResMut<FarMaps>) {
    *far = default();
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::{
        camera::primitives::Aabb,
        light::{Cascades, DirectionalLightShadowMap, LightPlugin, cascade::Cascade},
        math::Vec3A,
    };

    use super::{
        super::{
            NEAREST_FIRST_BOUND_M, PreviewSun, caster_planes::tests::todays_sun, city_cascades,
            todays_cascades,
        },
        *,
    };
    use crate::home::art::{city::NewCity, gardens::GardenDecoration};

    pub(super) const BOTH: [usize; KEPT] = [2, 3];
    /// The installed city's box in the world, to the metre.
    pub(super) const CITY: Aabb3d = Aabb3d {
        min: Vec3A::new(-490.0, 1_446.0, -380.0),
        max: Vec3A::new(493.0, 1_781.0, 396.0),
    };
    const EVERY_REASON: [Redraw; REASONS] = [
        Redraw::NothingStood,
        Redraw::DoesNotFit,
        Redraw::OnTheMove,
        Redraw::View,
        Redraw::Sun,
        Redraw::Size,
        Redraw::Record,
        Redraw::Mesh,
        Redraw::Throwers,
        Redraw::Arriving,
        Redraw::Turn,
        Redraw::Texture,
    ];
    pub(super) const NOTHING: [(usize, Redraw); 0] = [];
    /// Over the city's middle, which is in both squares.
    pub(super) const MIDDLE: Vec3 = Vec3::new(0.0, 1_600.0, 0.0);

    /// Home's sun and camera under Bevy's own light systems, with ours as the game orders them.
    pub(super) struct Scene {
        pub(super) app: App,
        pub(super) sun: Entity,
        pub(super) view: Entity,
    }

    impl Scene {
        pub(super) fn in_state(state: AppState) -> Self {
            let mut app = App::new();
            app.add_plugins((TaskPoolPlugin::default(), AssetPlugin::default()))
                .init_asset::<Image>()
                .init_asset::<GizmoAsset>()
                .init_asset::<Mesh>()
                .add_plugins(LightPlugin)
                .insert_resource(State::new(state))
                .insert_resource(DirectionalLightShadowMap { size: 4_096 });
            add(&mut app);
            app.insert_resource(FarMaps::over_a_city(CITY));
            let world = app.world_mut();
            let view = world
                .spawn((
                    Camera3d::default(),
                    lens(16.0 / 9.0),
                    GlobalTransform::from(eye_on_the_middle()),
                ))
                .id();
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
            let mut scene = Self { app, sun, view };
            scene.each_picture_takes(Duration::from_millis(100));
            scene
        }

        /// Nothing else moves this clock in a test, so each picture finds the same step.
        pub(super) fn each_picture_takes(&mut self, time: Duration) {
            let mut clock = self.app.world_mut().resource_mut::<Time<Real>>();
            clock.advance_by(time);
        }

        /// Long after the city has arrived, and before the next turn of either map.
        pub(super) fn at_rest() -> Self {
            let mut scene = Self::in_state(AppState::Home);
            scene.come_to_rest();
            scene
        }

        fn come_to_rest(&mut self) {
            for _ in 0..FIRST_PICTURES {
                self.app.update();
            }
            assert_eq!(self.picture(), NOTHING, "nothing has changed");
        }

        /// Shows one picture and tells which far maps were drawn in it for more than their turn.
        pub(super) fn picture_but_turns(&mut self) -> Vec<(usize, Redraw)> {
            let mut drawn = self.picture();
            drawn.retain(|&(_, why)| why != Redraw::Turn);
            drawn
        }

        /// Shows one picture and tells which far maps were drawn in it and why.
        pub(super) fn picture(&mut self) -> Vec<(usize, Redraw)> {
            let before = self.counts();
            self.app.update();
            let drawn: Vec<(usize, Redraw)> = before
                .into_iter()
                .zip(self.counts())
                .filter(|((_, before), (_, after))| before != after)
                .map(|((drawn, _), _)| drawn)
                .collect();
            for map in BOTH {
                let was_drawn = drawn.iter().any(|&(drawn, _)| drawn == map);
                assert_eq!(self.stands(map), self.keeps(map) && !was_drawn, "map {map}");
            }
            drawn
        }

        fn counts(&self) -> Vec<((usize, Redraw), u64)> {
            let redraws = self.app.world().resource::<Redraws>();
            BOTH.into_iter()
                .flat_map(|map| EVERY_REASON.map(|why| (map, why)))
                .map(|(map, why)| ((map, why), redraws.of(map, why).expect("a far map")))
                .collect()
        }

        pub(super) fn far_maps(&self) -> &FarMaps {
            self.app.world().resource::<FarMaps>()
        }

        pub(super) fn stands(&self, map: usize) -> bool {
            self.far_maps().standing().has(map)
        }

        pub(super) fn keeps(&self, map: usize) -> bool {
            self.far_maps().keeps(map)
        }

        pub(super) fn maps(&self) -> &[Cascade] {
            let cascades = self.app.world().get::<Cascades>(self.sun);
            &cascades.expect("a sun has them").cascades[&self.view]
        }

        pub(super) fn give<B: Bundle>(&mut self, entity: Entity, parts: B) {
            self.app.world_mut().entity_mut(entity).insert(parts);
        }

        pub(super) fn look_from(&mut self, eye: Transform) {
            self.give(self.view, GlobalTransform::from(eye));
        }

        fn cast_shadows(&mut self, enabled: bool) {
            let light = DirectionalLight {
                shadow_maps_enabled: enabled,
                ..default()
            };
            self.give(self.sun, light);
        }

        /// Something that throws a shadow on the city's middle.
        pub(super) fn stand<B: Bundle>(&mut self, kind: B) -> Entity {
            let half_m = Vec3::splat(2.0);
            let world = self.app.world_mut();
            world
                .spawn((
                    Mesh3d(Handle::default()),
                    Aabb::from_min_max(-half_m, half_m),
                    GlobalTransform::from_translation(MIDDLE),
                    InheritedVisibility::VISIBLE,
                    kind,
                ))
                .id()
        }

        pub(super) fn plant(&mut self) -> Entity {
            self.stand(GardenDecoration("p close".to_owned()))
        }

        pub(super) fn remove(&mut self, entity: Entity) {
            self.app.world_mut().despawn(entity);
        }
    }

    pub(super) fn lens(aspect_ratio: f32) -> Projection {
        Projection::from(PerspectiveProjection {
            aspect_ratio,
            ..default()
        })
    }

    /// Places so far apart that no square of the third map serves views of two of them.
    pub(super) const FAR_EAST: Vec3 = Vec3::new(1_250.0, 1_600.0, 0.0);
    pub(super) const FAR_WEST: Vec3 = Vec3::new(-1_100.0, 1_600.0, 0.0);

    pub(super) fn eye_on_the_middle() -> Transform {
        eye_on(MIDDLE)
    }

    /// The same look at another place.
    pub(super) fn eye_on(place: Vec3) -> Transform {
        Transform::from_translation(place + Vec3::new(0.0, 50.0, 100.0)).looking_at(place, Vec3::Y)
    }

    pub(super) fn both(why: Redraw) -> [(usize, Redraw); KEPT] {
        BOTH.map(|map| (map, why))
    }

    /// What has no kept map takes Bevy's own until the view is seen to rest.
    pub(super) fn assert_both_are_kept_once_at_rest(scene: &mut Scene, why: Redraw) {
        for _ in 0..PICTURES_AT_REST {
            assert_eq!(scene.picture(), both(Redraw::OnTheMove));
            assert!(BOTH.iter().all(|&map| !scene.keeps(map)));
        }
        assert_eq!(scene.picture(), both(why));
        assert!(BOTH.iter().all(|&map| scene.keeps(map)));
    }

    /// Bevy's own at first, and kept once the view is seen to rest.
    #[test]
    fn shadows_that_come_back_on_draw_both() {
        let mut scene = Scene::at_rest();
        scene.cast_shadows(false);
        assert_eq!(scene.picture(), NOTHING);
        assert!(BOTH.iter().all(|&map| !scene.keeps(map)));
        scene.cast_shadows(true);
        assert_both_are_kept_once_at_rest(&mut scene, Redraw::NothingStood);
    }

    /// Shown again, its maps are Bevy's at first and then kept.
    #[test]
    fn a_hidden_sun_keeps_no_map() {
        let mut scene = Scene::at_rest();
        scene.give(scene.sun, ViewVisibility::HIDDEN);
        assert_eq!(scene.picture(), NOTHING);
        scene.give(scene.sun, ViewVisibility::VISIBLE);
        assert_both_are_kept_once_at_rest(&mut scene, Redraw::NothingStood);
    }

    /// Today's are kept again once the view is seen to rest.
    #[test]
    fn golden_lights_two_maps_are_bevys_and_todays_are_drawn_when_it_ends() {
        let mut scene = Scene::at_rest();
        scene.give(scene.sun, city_cascades());
        assert_eq!(scene.picture(), NOTHING);
        assert!(BOTH.iter().all(|&map| !scene.keeps(map)));
        scene.give(scene.sun, todays_cascades(NEAREST_FIRST_BOUND_M));
        assert_both_are_kept_once_at_rest(&mut scene, Redraw::NothingStood);
    }

    /// With one camera again they are kept once the view is seen to rest.
    #[test]
    fn with_a_second_3d_camera_or_none_the_maps_are_bevys() {
        let mut scene = Scene::at_rest();
        let second = scene
            .app
            .world_mut()
            .spawn((Camera3d::default(), lens(1.0)))
            .id();
        assert_eq!(scene.picture(), NOTHING);
        assert!(BOTH.iter().all(|&map| !scene.keeps(map)));
        scene.remove(second);
        assert_both_are_kept_once_at_rest(&mut scene, Redraw::NothingStood);
        scene.remove(scene.view);
        assert_eq!(scene.picture(), NOTHING);
        assert!(BOTH.iter().all(|&map| !scene.keeps(map)));
    }

    #[test]
    fn outside_home_the_maps_are_left_alone() {
        let mut scene = Scene::in_state(AppState::Match);
        for _ in 0..2 * FIRST_PICTURES {
            assert_eq!(scene.picture(), NOTHING);
        }
        assert!(BOTH.iter().all(|&map| !scene.keeps(map)));
        // Bevy's own start at the part of the view they cover, and the kept ones at the scene's edge.
        let depths = |scene: &Scene| BOTH.map(|map| scene.maps()[map].clip_from_cascade.z_axis.z);
        assert_ne!(depths(&scene), depths(&Scene::at_rest()));
    }

    /// Once known, they are kept as soon as the view is seen to rest.
    #[test]
    fn until_the_citys_parts_are_known_the_maps_are_bevys() {
        let mut scene = Scene::at_rest();
        scene
            .app
            .insert_resource(NewCity::awaiting())
            .insert_resource(FarMaps::default());
        assert_eq!(scene.picture(), NOTHING);
        assert!(BOTH.iter().all(|&map| !scene.keeps(map)));
        scene.app.insert_resource(FarMaps::over_a_city(CITY));
        assert_both_are_kept_once_at_rest(&mut scene, Redraw::NothingStood);
    }

    #[test]
    fn leaving_home_forgets_the_maps() {
        let mut scene = Scene::at_rest();
        scene.app.world_mut().run_schedule(OnExit(AppState::Home));
        assert_eq!(scene.far_maps().standing(), Standing::default());
        assert!(BOTH.iter().all(|&map| !scene.keeps(map)));
    }
}
