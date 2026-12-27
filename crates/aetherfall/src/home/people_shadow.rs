//! People's and dogs' shadows in Home.
//!
//! A second light without brightness stands turned as the sun. Its two shadow maps hold only what
//! wears [`ThrowsPeopleShadow`], so the sun's own maps, whose price goes with the city, never hold a
//! person. `sun_penumbra.wesl` multiplies the sun's light by what the two maps say.
//!
//! The light lives as long as Home, so that the layers of Bevy's shadow texture never change in
//! number. While nobody is in the picture its maps are neither drawn nor looked up, and Bevy's light
//! loop passes over the black light.
//!
//! None of the `gt_*` crates has anything for shadows.

use bevy::{
    camera::visibility::RenderLayers,
    light::{CascadeShadowConfig, CascadeShadowConfigBuilder},
    pbr::{ExtractedDirectionalLight, LightEntity, ViewLightEntities, prepare_lights},
    prelude::*,
    render::{Render, RenderApp, RenderSystems},
    shader::Shader,
    transform::TransformSystems,
};
use gt_camera::{OrbitCamera, OrbitCameraSystems};

use super::{
    HomeScene,
    city_scale::CityScale,
    preview_light::{PreviewSun, in_bound_steps, sun_penumbra::SUNS},
};
use crate::{
    AppState,
    engine_shader::{self, EngineShaderChange, EngineText},
};

/// The render layer of whatever throws its shadow into the people's maps. Home's camera sees it, the
/// sun does not.
const PEOPLE_LAYER: usize = 7;
/// The people's maps: a near, finer one and one from there to the reach.
pub(super) const PEOPLE_MAPS: usize = 2;
/// How far from the eye a person's shadow is drawn, in real metres.
const REACH_M: f32 = 90.0;
/// The near map reaches this many times as far as the eye stands from its focus,
const NEAR_END_PER_EYE: f32 = 3.0;
/// but at least and at most this far, in real metres.
const NEAREST_NEAR_END_M: f32 = 12.0;
const FARTHEST_NEAR_END_M: f32 = 45.0;

const LOOP_TAKES_A_LIGHT: &str = "let light = &view_bindings::lights.directional_lights[i];\n";
const PASSES_OVER_BLACK: &str = "        if (!is_the_sun((*light).color.rgb)) {
            continue;
        }
";

/// Whoever wears this throws its shadow into the people's maps, and into no map of the sun's.
#[derive(Component, Default)]
#[require(RenderLayers = RenderLayers::layer(PEOPLE_LAYER))]
pub(super) struct ThrowsPeopleShadow;

/// The light whose maps hold the people.
#[derive(Component)]
struct PeoplesSun;

/// What Home's camera sees: all that it saw before, and the people.
pub(super) fn seen_by_the_eye() -> RenderLayers {
    RenderLayers::from_layers(&[0, PEOPLE_LAYER])
}

/// Asserts that `skin` throws into the people's maps and into no map of the sun's.
#[cfg(test)]
pub(super) fn assert_throws_a_peoples_shadow(world: &World, skin: Entity) {
    assert!(
        world.get::<ThrowsPeopleShadow>(skin).is_some(),
        "{skin} throws no people's shadow"
    );
    assert_eq!(
        world.get::<RenderLayers>(skin),
        Some(&RenderLayers::layer(PEOPLE_LAYER)),
        "the layers of {skin}"
    );
}

pub(super) fn add(app: &mut App) {
    // Without a renderer nothing is shadowed, and headless Home keeps its one light.
    if app.get_sub_app(RenderApp).is_none() {
        return;
    }
    add_light_loop_change(app);
    add_the_light(app);
    app.sub_app_mut(RenderApp).add_systems(
        Render,
        draw_no_map_for_nobody
            .in_set(RenderSystems::PrepareViews)
            .after(prepare_lights),
    );
}

pub(super) fn add_light_loop_change(app: &mut App) {
    engine_shader::add::<EngineLightLoop>(app);
}

fn add_the_light(app: &mut App) {
    app.init_resource::<CityScale>()
        .add_systems(OnEnter(AppState::Home), raise_the_peoples_sun)
        .add_systems(
            PostUpdate,
            follow_the_sun
                .after(OrbitCameraSystems)
                .before(TransformSystems::Propagate)
                .run_if(in_state(AppState::Home)),
        );
}

fn raise_the_peoples_sun(mut commands: Commands, scale: Res<CityScale>) {
    commands.spawn((
        DirectionalLight {
            illuminance: 0.0,
            shadow_maps_enabled: true,
            affects_lightmapped_mesh_diffuse: false,
            ..default()
        },
        people_maps(*scale, 0.0),
        RenderLayers::layer(PEOPLE_LAYER),
        PeoplesSun,
        HomeScene,
    ));
}

/// The near map of the people and the far one, for an eye `eye_units` from its focus.
fn people_maps(scale: CityScale, eye_units: f32) -> CascadeShadowConfig {
    let near_end = in_bound_steps(NEAR_END_PER_EYE * eye_units).clamp(
        scale.metres(NEAREST_NEAR_END_M),
        scale.metres(FARTHEST_NEAR_END_M),
    );
    CascadeShadowConfigBuilder {
        num_cascades: PEOPLE_MAPS,
        first_cascade_far_bound: near_end,
        maximum_distance: scale.metres(REACH_M),
        ..default()
    }
    .build()
}

type RealSun<'w, 's> = Query<
    'w,
    's,
    (&'static DirectionalLight, &'static Transform),
    (With<PreviewSun>, Without<PeoplesSun>),
>;

type PeoplesLight<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut DirectionalLight,
        &'static mut Transform,
        &'static mut Visibility,
        &'static mut CascadeShadowConfig,
    ),
    With<PeoplesSun>,
>;

type HomesEye<'w, 's> = Query<
    'w,
    's,
    (&'static Transform, &'static OrbitCamera),
    (With<HomeScene>, Without<PeoplesSun>),
>;

/// Turns the people's sun as the sun, fits its near map to the eye, and says whether somebody is in
/// the picture: figures are there only while they or their shadows can be.
fn follow_the_sun(
    scale: Res<CityScale>,
    sun: RealSun,
    eye: HomesEye,
    throwers: Query<(), With<ThrowsPeopleShadow>>,
    mut people: PeoplesLight,
) {
    let (Ok((sun, turned)), Ok((eye, orbit)), Ok((mut light, mut place, mut shown, mut maps))) =
        (sun.single(), eye.single(), people.single_mut())
    else {
        return;
    };
    place.set_if_neq(*turned);
    light.shadow_depth_bias = sun.shadow_depth_bias;
    light.shadow_normal_bias = sun.shadow_normal_bias;
    light.affects_lightmapped_mesh_diffuse = !throwers.is_empty();
    // A sun that casts no shadow leaves none to the people either.
    shown.set_if_neq(if sun.shadow_maps_enabled {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    let eye_units = eye.translation.distance(Vec3::from_array(orbit.0.focus));
    let wanted = people_maps(*scale, eye_units);
    if maps.bounds != wanted.bounds {
        *maps = wanted;
    }
}

/// Takes the people's maps off each view's list of maps to draw while nobody is in the picture. Bevy
/// then neither clears nor draws them, and their layers stay in its texture.
fn draw_no_map_for_nobody(
    mut views: Query<&mut ViewLightEntities>,
    maps: Query<&LightEntity>,
    lights: Query<&ExtractedDirectionalLight>,
) {
    let is_for_nobody = |map: Entity| match maps.get(map) {
        Ok(&LightEntity::Directional { light_entity, .. }) => {
            lights.get(light_entity).is_ok_and(holds_nobody)
        }
        _ => false,
    };
    for mut view in &mut views {
        view.lights.retain(|&map| !is_for_nobody(map));
    }
}

/// The people's sun while it is not flagged: the sun itself is never black.
fn holds_nobody(light: &ExtractedDirectionalLight) -> bool {
    light.illuminance == 0.0 && !light.affects_lightmapped_mesh_diffuse
}

/// Bevy's light loop works out every directional light at every point, a black one too.
#[derive(Resource)]
struct EngineLightLoop(Handle<Shader>);

impl EngineShaderChange for EngineLightLoop {
    const ENGINE: EngineText = EngineText {
        path: "embedded://bevy_pbr/render/pbr_functions.wesl",
        sha256: "a38760a16001ac6379a38c134f9a2127d0f86fb8f114b40021951655ecff2757",
        game_file: "people_shadow.rs",
        kept: "Bevy's light loop works out the people's black light too",
    };

    fn awaiting(shader: Handle<Shader>) -> Self {
        Self(shader)
    }

    fn shader(&self) -> &Handle<Shader> {
        &self.0
    }

    fn changed(known: &str) -> String {
        let passing = format!("{LOOP_TAKES_A_LIGHT}{PASSES_OVER_BLACK}");
        let looped = known.replacen(LOOP_TAKES_A_LIGHT, &passing, 1);
        format!("{looped}\n{SUNS}")
    }

    fn report(_commands: &mut Commands) {
        info!("People shadows: Bevy's light loop passes over a black light");
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;
    use crate::{
        engine_shader::testing::{self, run_until},
        home::layout::{builtin_table, table_orbit},
    };

    #[test]
    fn the_eye_sees_the_people_and_the_suns_own_layer_does_not() {
        let mut world = World::new();

        let person = world.spawn(ThrowsPeopleShadow).id();

        let layers = world.get::<RenderLayers>(person).unwrap();
        assert!(seen_by_the_eye().intersects(layers));
        assert!(seen_by_the_eye().intersects(&RenderLayers::default()));
        assert!(!RenderLayers::default().intersects(layers));
    }

    #[test]
    fn the_near_map_reaches_three_times_the_eye_between_12_and_45_real_metres() {
        let scale = CityScale::shipped();
        let near_end_m = |eye_m| scale.real(people_maps(scale, scale.metres(eye_m)).bounds[0]);

        assert_eq!(near_end_m(1.0), NEAREST_NEAR_END_M);
        // The bound moves in eighths of an octave.
        assert!((near_end_m(8.0) - 24.0).abs() < 1.5);
        assert_eq!(near_end_m(300.0), FARTHEST_NEAR_END_M);
    }

    #[test]
    fn two_maps_reach_90_real_metres_and_mix_over_the_last_fifth_of_the_near_one() {
        let scale = CityScale::shipped();

        let maps = people_maps(scale, scale.metres(10.0));

        assert_eq!(maps.bounds.len(), PEOPLE_MAPS);
        assert!((scale.real(maps.bounds[1]) - REACH_M).abs() < 0.01);
        assert_eq!(maps.overlap_proportion, 0.2);
    }

    fn peoples_light(world: &mut World) -> (DirectionalLight, Transform) {
        let mut lights =
            world.query_filtered::<(&DirectionalLight, &Transform), With<PeoplesSun>>();
        let (light, place) = lights.single(world).unwrap();
        (*light, *place)
    }

    #[test]
    fn the_peoples_sun_follows_the_sun_and_is_flagged_only_with_somebody() {
        let mut world = World::new();
        world.init_resource::<CityScale>();
        world.run_system_once(raise_the_peoples_sun).unwrap();
        let turned = Transform::from_xyz(-3.0, 5.0, 2.0).looking_at(Vec3::ZERO, Vec3::Y);
        let sun = DirectionalLight {
            shadow_depth_bias: 0.5,
            shadow_maps_enabled: true,
            ..default()
        };
        world.spawn((sun, turned, PreviewSun));
        let view = table_orbit(&builtin_table());
        world.spawn((Transform::default(), OrbitCamera(view), HomeScene));

        world.run_system_once(follow_the_sun).unwrap();

        let (light, place) = peoples_light(&mut world);
        assert_eq!(place, turned);
        assert_eq!(light.shadow_depth_bias, 0.5);
        assert_eq!(light.illuminance, 0.0);
        assert!(!light.affects_lightmapped_mesh_diffuse);

        world.spawn(ThrowsPeopleShadow);
        world.run_system_once(follow_the_sun).unwrap();

        assert!(peoples_light(&mut world).0.affects_lightmapped_mesh_diffuse);
    }

    fn extracted(
        illuminance: f32,
        affects_lightmapped_mesh_diffuse: bool,
    ) -> ExtractedDirectionalLight {
        ExtractedDirectionalLight {
            color: LinearRgba::WHITE,
            illuminance,
            transform: GlobalTransform::default(),
            shadow_maps_enabled: true,
            contact_shadows_enabled: false,
            volumetric: false,
            affects_lightmapped_mesh_diffuse,
            shadow_depth_bias: 0.0,
            shadow_normal_bias: 0.0,
            cascade_shadow_config: CascadeShadowConfig::default(),
            cascades: Default::default(),
            frusta: Default::default(),
            soft_shadow_size: None,
            occlusion_culling: false,
            sun_disk_angular_size: 0.0,
            sun_disk_intensity: 0.0,
        }
    }

    /// The maps still on a view's list after the step, of one map for each of the lights.
    fn drawn_of(lights: [ExtractedDirectionalLight; 2]) -> Vec<usize> {
        let mut world = World::new();
        let maps = lights.map(|light| {
            let light_entity = world.spawn(light).id();
            let map = LightEntity::Directional {
                light_entity,
                cascade_index: 0,
            };
            world.spawn(map).id()
        });
        let view = world
            .spawn(ViewLightEntities {
                lights: maps.to_vec(),
            })
            .id();

        world.run_system_once(draw_no_map_for_nobody).unwrap();

        let drawn = &world.get::<ViewLightEntities>(view).unwrap().lights;
        (0..maps.len())
            .filter(|&at| drawn.contains(&maps[at]))
            .collect()
    }

    #[test]
    fn the_peoples_map_is_drawn_only_while_somebody_is_in_the_picture() {
        let sun = || extracted(10_000.0, false);

        assert_eq!(drawn_of([extracted(0.0, false), sun()]), [1]);
        assert_eq!(drawn_of([extracted(0.0, true), sun()]), [0, 1]);
    }

    #[test]
    fn bevys_light_loop_passes_over_a_black_light() {
        let mut app = testing::engine_app(add_light_loop_change);

        let text = run_until(&mut app, |world| {
            testing::engine_text(world, EngineLightLoop::ENGINE.path)
        });

        assert_eq!(
            text.matches(PASSES_OVER_BLACK).count(),
            1,
            "a new Bevy: check people_shadow.rs against its pbr_functions.wesl"
        );
        assert!(text.ends_with(SUNS));
    }

    /// Bevy may put the people's sun first, so no shader takes a light for the sun by its place.
    #[test]
    fn every_shader_that_reads_the_lights_asks_which_is_the_sun() {
        for (shader, text, guard) in [
            (
                "joint_depth",
                include_str!("../../../../assets/shaders/joint_depth.wesl"),
                "if is_the_sun(lights.directional_lights[i].color.rgb) {",
            ),
            (
                "home_waterfall",
                include_str!("../../../../assets/shaders/home_waterfall.wesl"),
                "if is_the_sun(lights.directional_lights[i].color.rgb) {",
            ),
            (
                "city_flow",
                include_str!("../../../../assets/shaders/city_flow.wesl"),
                "if !is_the_sun(lights.directional_lights[i].color.rgb) {",
            ),
            (
                "garden_motion",
                include_str!("../../../../assets/shaders/garden_motion.wesl"),
                "if !is_the_sun((*light).color.rgb) {",
            ),
            (
                "sun_penumbra",
                include_str!("preview_light/sun_penumbra.wesl"),
                "if (!is_the_sun(view_bindings::lights.directional_lights[light_id].color.rgb)) {",
            ),
        ] {
            assert!(
                text.lines().any(|line| line.trim() == guard),
                "{shader} lost its guard: {guard}"
            );
            assert!(!text.contains("directional_lights[0]"), "{shader}");
        }
    }
}
