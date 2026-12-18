//! Roof steam and hanging cloth for the ordinary Rock City preview.

mod banners;

use std::array;

use af_home::ids::BenchId;
use bevy::{
    asset::{AssetEventSystems, RenderAssetUsages},
    camera::visibility::VisibilitySystems,
    ecs::system::SystemParam,
    image::ImageSampler,
    light::NotShadowCaster,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    transform::TransformSystems,
};
use gt_camera::OrbitCameraPlace;
use gt_settings::{ReduceMotion, SettingsOpen};

use super::{
    HomeLook, HomeScene, OldCity,
    art::motion::{
        MotionClock, MotionPreferences, STEAM_MAX_OPACITY, STEAM_PER_WORKSHOP, WORKSHOPS,
    },
    preview_light::PreviewLight,
    scene::bench_roof_anchor,
};
use crate::{
    AppState,
    pause::{MatchPhase, pause_closed},
    ui_feedback::{FrameModal, settings_closed_at_frame_start},
};

const OPACITY_LEVELS: usize = 16;
const MASK_SIZE: u32 = 32;
// At the 900 m opening view the plume must rise clear of the hall label.
const PREVIEW_OFFSET_SCALE: Vec3 = Vec3::new(8.0, 6.0, 2.0);
const PREVIEW_CARD_SCALE: f32 = 3.5;

#[derive(Resource)]
struct SteamPool {
    clock: MotionClock,
    banners: banners::Banners,
    mesh: Handle<Mesh>,
    mask: Handle<Image>,
    materials: [Handle<StandardMaterial>; OPACITY_LEVELS],
}

#[derive(Component)]
struct SteamCard {
    anchor: Vec3,
    workshop: usize,
    slot: usize,
}

#[derive(SystemParam)]
struct SteamTiming<'w> {
    time: Res<'w, Time>,
    phase: Option<Res<'w, State<MatchPhase>>>,
    settings: Option<Res<'w, SettingsOpen>>,
    frame: Res<'w, FrameModal>,
    reduce_motion: Res<'w, ReduceMotion>,
}

pub(super) fn add(app: &mut App) {
    app.add_systems(OnEnter(AppState::Home), spawn)
        .add_systems(OnExit(AppState::Home), release_assets)
        .add_systems(
            PostUpdate,
            animate
                .after(OrbitCameraPlace)
                .before(AssetEventSystems)
                .before(TransformSystems::Propagate)
                .before(VisibilitySystems::VisibilityPropagate)
                .run_if(in_state(AppState::Home)),
        );
}

fn spawn(
    mut commands: Commands,
    preview: Res<HomeLook>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let banners =
        banners::Banners::spawn(&mut commands, &preview.table, &mut meshes, &mut materials);
    let mesh = meshes.add(Rectangle::new(1.0, 1.0));
    let mask = images.add(soft_mask());
    let materials = array::from_fn(|level| {
        let alpha = STEAM_MAX_OPACITY * level as f32 / (OPACITY_LEVELS - 1) as f32;
        materials.add(StandardMaterial {
            base_color: Color::srgba(0.90, 0.94, 1.0, alpha),
            base_color_texture: Some(mask.clone()),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            fog_enabled: false,
            ..default()
        })
    });

    for workshop in 0..WORKSHOPS {
        let bench = BenchId(u8::try_from(workshop).expect("workshop index fits in u8"));
        let anchor = bench_roof_anchor(&preview.table, bench);
        for slot in 0..STEAM_PER_WORKSHOP {
            commands.spawn((
                SteamCard {
                    anchor,
                    workshop,
                    slot,
                },
                Mesh3d(mesh.clone()),
                MeshMaterial3d(materials[0].clone()),
                Transform::from_translation(anchor),
                Visibility::Hidden,
                Pickable::IGNORE,
                NotShadowCaster,
                HomeScene,
                OldCity,
            ));
        }
    }
    commands.insert_resource(SteamPool {
        clock: MotionClock::default(),
        banners,
        mesh,
        mask,
        materials,
    });
}

fn soft_mask() -> Image {
    // Centers and radii in mask space, with a transparent margin around every lobe.
    let lobes = [
        (Vec2::ZERO, Vec2::new(0.74, 0.76), 1.0),
        (Vec2::new(-0.43, -0.34), Vec2::new(0.53, 0.57), 0.85),
        (Vec2::new(0.42, -0.20), Vec2::new(0.51, 0.54), 0.74),
        (Vec2::new(0.22, 0.48), Vec2::new(0.54, 0.45), 0.70),
    ];
    let mut pixels = Vec::with_capacity((MASK_SIZE * MASK_SIZE * 4) as usize);
    let axis = |pixel| 2.0 * pixel as f32 / (MASK_SIZE - 1) as f32 - 1.0;
    for y in 0..MASK_SIZE {
        for x in 0..MASK_SIZE {
            let point = Vec2::new(axis(x), axis(y));
            let mut transparency = 1.0;
            for (center, radii, opacity) in lobes {
                let offset = (point - center) / radii;
                let falloff = (1.0 - offset.length_squared()).max(0.0);
                transparency *= 1.0 - opacity * falloff.powi(2);
            }
            let alpha = (255.0 * (1.0 - transparency)).round() as u8;
            pixels.extend_from_slice(&[255, 255, 255, alpha]);
        }
    }
    let mut image = Image::new(
        Extent3d {
            width: MASK_SIZE,
            height: MASK_SIZE,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    image.sampler = ImageSampler::linear();
    image
}

fn animate(
    timing: SteamTiming,
    mut pool: ResMut<SteamPool>,
    mut meshes: ResMut<Assets<Mesh>>,
    camera: Single<&Transform, (With<PreviewLight>, Without<SteamCard>)>,
    mut cards: Query<(
        &SteamCard,
        &mut Transform,
        &mut Visibility,
        &mut MeshMaterial3d<StandardMaterial>,
    )>,
) {
    let paused = !pause_closed(timing.phase)
        || timing.settings.is_some()
        || !settings_closed_at_frame_start(timing.frame);
    let motion = pool.clock.advance(
        timing.time.delta(),
        paused,
        MotionPreferences {
            reduced_motion: timing.reduce_motion.on(),
            flashes_enabled: false,
        },
    );
    pool.banners.pose(&mut meshes, motion.banner_hem_m);

    for (card, mut transform, mut visibility, mut material) in &mut cards {
        let sample = motion.steam[card.workshop][card.slot];
        let level =
            (sample.opacity / STEAM_MAX_OPACITY * (OPACITY_LEVELS - 1) as f32).round() as usize;
        if level == 0 {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        }

        let position = card.anchor + PREVIEW_OFFSET_SCALE * Vec3::from_array(sample.offset_m);
        transform.set_if_neq(
            Transform::from_translation(position)
                .with_rotation(camera.rotation)
                .with_scale(Vec3::splat(PREVIEW_CARD_SCALE * sample.size_m)),
        );
        if material.0 != pool.materials[level] {
            material.0 = pool.materials[level].clone();
        }
        visibility.set_if_neq(Visibility::Inherited);
    }
}

fn release_assets(
    mut commands: Commands,
    pool: Res<SteamPool>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    pool.banners.release(&mut meshes, &mut materials);
    for material in &pool.materials {
        materials.remove(material.id());
    }
    images.remove(pool.mask.id());
    meshes.remove(pool.mesh.id());
    commands.remove_resource::<SteamPool>();
}

#[cfg(test)]
mod tests {
    use bevy::{
        camera::CameraProjection,
        image::ImageFilterMode,
        input::{
            ButtonState,
            mouse::{MouseScrollUnit, MouseWheel},
            touch::TouchPhase,
        },
    };
    use gt_camera::OrbitCamera;
    use gt_settings::{OpenSettings, SetReduceMotion};

    use super::*;
    use crate::{
        home::layout::Place,
        tests::{Scratch, key, launch_app_with, tap},
    };

    #[test]
    fn soft_mask_has_deterministic_asymmetric_falloff() {
        let pixels = soft_mask().data.unwrap();
        assert_eq!(pixels, soft_mask().data.unwrap());

        let size = MASK_SIZE as usize;
        let last = size - 1;
        let alpha = |x: usize, y: usize| pixels[(y * size + x) * 4 + 3];
        let mut asymmetric_x = false;
        let mut asymmetric_y = false;
        for y in 0..last {
            for x in 0..last {
                let here = alpha(x, y);
                asymmetric_x |= here.abs_diff(alpha(last - x, y)) >= 24;
                asymmetric_y |= here.abs_diff(alpha(x, last - y)) >= 24;

                let horizontal_step = here.abs_diff(alpha(x + 1, y));
                let vertical_step = here.abs_diff(alpha(x, y + 1));
                assert!(
                    horizontal_step.max(vertical_step) <= 64,
                    "abrupt alpha step at ({x}, {y})"
                );
            }
        }
        assert!(asymmetric_x && asymmetric_y, "expected uneven billows");
    }

    #[test]
    fn soft_mask_keeps_white_texels_a_clear_border_and_a_dense_center() {
        let image = soft_mask();
        let descriptor = &image.texture_descriptor;
        assert_eq!(descriptor.size.width, 32);
        assert_eq!(descriptor.size.height, 32);
        assert_eq!(descriptor.size.depth_or_array_layers, 1);
        assert_eq!(descriptor.dimension, TextureDimension::D2);
        assert_eq!(descriptor.format, TextureFormat::Rgba8UnormSrgb);
        let ImageSampler::Descriptor(sampler) = &image.sampler else {
            panic!("the steam mask needs its own sampler");
        };
        assert_eq!(sampler.min_filter, ImageFilterMode::Linear);
        assert_eq!(sampler.mag_filter, ImageFilterMode::Linear);

        let size = MASK_SIZE as usize;
        let pixels = image.data.unwrap();
        assert_eq!(pixels.len(), size * size * 4);
        let (texels, _) = pixels.as_chunks::<4>();
        let center = size / 2 - 1..=size / 2;
        for (index, rgba) in texels.iter().enumerate() {
            let (x, y) = (index % size, index / size);
            assert_eq!(rgba[..3], [255; 3]);
            if x == 0 || y == 0 || x == size - 1 || y == size - 1 {
                assert_eq!(rgba[3], 0, "border texel ({x}, {y})");
            }
            if center.contains(&x) && center.contains(&y) {
                assert!(rgba[3] >= 240, "center texel ({x}, {y})");
            }
        }
    }

    #[test]
    fn soft_mask_keeps_alpha_coverage_within_ten_percent_of_the_radial_mask() {
        let axis = |pixel| 2.0 * pixel as f32 / (MASK_SIZE - 1) as f32 - 1.0;
        let mut radial_sum = 0;
        for y in 0..MASK_SIZE {
            for x in 0..MASK_SIZE {
                let falloff = (1.0 - axis(x).powi(2) - axis(y).powi(2)).max(0.0);
                radial_sum += (255.0 * falloff.powi(2)).round() as u32;
            }
        }

        let pixels = soft_mask().data.unwrap();
        let (texels, _) = pixels.as_chunks::<4>();
        let alpha_sum = texels.iter().map(|rgba| u32::from(rgba[3])).sum::<u32>();
        assert!(
            10 * alpha_sum.abs_diff(radial_sum) <= radial_sum,
            "billow alpha sum {alpha_sum} differs from radial alpha sum {radial_sum} by over 10%"
        );
    }

    fn card_ids(world: &mut World) -> Vec<Entity> {
        let mut ids: Vec<_> = world
            .query_filtered::<Entity, With<SteamCard>>()
            .iter(world)
            .collect();
        ids.sort_unstable();
        ids
    }

    fn visible_card(world: &mut World) -> Entity {
        world
            .query::<(Entity, &SteamCard, &Visibility)>()
            .iter(world)
            .find(|(_, card, visibility)| card.slot == 4 && **visibility != Visibility::Hidden)
            .expect("a mid-plume slot is visible")
            .0
    }

    fn asset_counts(world: &World) -> [usize; 3] {
        [
            world.resource::<Assets<Mesh>>().len(),
            world.resource::<Assets<Image>>().len(),
            world.resource::<Assets<StandardMaterial>>().len(),
        ]
    }

    fn assert_plumes_project_in(
        world: &mut World,
        crops: [(Vec2, Vec2); WORKSHOPS],
    ) -> [bool; WORKSHOPS] {
        let (camera, projection) = world
            .query_filtered::<(&Transform, &Projection), With<PreviewLight>>()
            .single(world)
            .unwrap();
        let view_from_world = camera.compute_affine().inverse();
        let Projection::Perspective(mut lens) = projection.clone() else {
            panic!("the Home camera uses perspective");
        };
        let viewport = Vec2::new(1280.0, 720.0);
        lens.update(viewport.x, viewport.y);
        let clip_from_view = lens.get_clip_from_view();
        let screen = |position| {
            let ndc = clip_from_view.project_point3(view_from_world.transform_point3(position));
            (Vec2::new(ndc.x, -ndc.y) + Vec2::ONE) * viewport * 0.5
        };

        let mut clears_roof = [false; WORKSHOPS];
        for (card, pose, visibility) in world
            .query::<(&SteamCard, &Transform, &Visibility)>()
            .iter(world)
        {
            if *visibility == Visibility::Hidden {
                continue;
            }
            let (min, max) = crops[card.workshop];
            for x in [-0.5, 0.5] {
                for y in [-0.5, 0.5] {
                    let corner = screen(pose.transform_point(Vec3::new(x, y, 0.0)));
                    assert!(
                        corner.cmpge(min).all() && corner.cmplt(max).all(),
                        "workshop {} slot {} corner {corner:?} outside {min:?}..{max:?}",
                        card.workshop,
                        card.slot,
                    );
                }
            }
            clears_roof[card.workshop] |= screen(card.anchor).y - screen(pose.translation).y > 20.0;
        }
        clears_roof
    }

    #[test]
    fn both_plumes_clear_the_roofs_at_startup_and_in_the_walk_crop() {
        let scratch = Scratch::new("preview-steam-projection");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        app.update();
        let mut orbit = app
            .world_mut()
            .query_filtered::<&OrbitCamera, With<PreviewLight>>();
        let opening = orbit.single(app.world()).unwrap().0;
        assert_eq!(opening.focus, [0.0, 1600.0, 200.0]);
        assert_eq!(opening.distance, 970.0);
        let clears_roof = assert_plumes_project_in(
            app.world_mut(),
            [(Vec2::ZERO, Vec2::new(1280.0, 720.0)); WORKSHOPS],
        );
        assert_eq!(clears_roof, [true; WORKSHOPS]);

        // Match the walk's Down hold at 970 m, which reaches the south pan limit.
        key(&mut app, KeyCode::ArrowDown, ButtonState::Pressed);
        for _ in 0..20 {
            app.update();
        }
        key(&mut app, KeyCode::ArrowDown, ButtonState::Released);
        app.update();
        assert_eq!(
            orbit.single(app.world()).unwrap().0.focus,
            [0.0, 1600.0, 400.0]
        );
        // The X11 walker sends a press and a release per notch. Winit reports
        // a scroll line for each event, so scroll:2 delivers four lines.
        for _ in 0..2 {
            for _ in 0..2 {
                app.world_mut().write_message(MouseWheel {
                    unit: MouseScrollUnit::Line,
                    x: 0.0,
                    y: 1.0,
                    window: Entity::PLACEHOLDER,
                    phase: TouchPhase::Moved,
                });
            }
            app.update();
        }
        let framed = orbit.single(app.world()).unwrap().0;
        assert_eq!(framed.focus, [0.0, 1600.0, 400.0]);
        assert!((framed.distance - 636.417).abs() < 0.01);

        // Match walk_rock_motion.sh. The crops leave a few pixels around the cards
        // and exclude the central banner area, HUD and settled Pause.
        let crops = [
            (Vec2::new(597.0, 104.0), Vec2::new(644.0, 188.0)),
            (Vec2::new(861.0, 104.0), Vec2::new(933.0, 188.0)),
        ];
        // Four seconds at 50 ms per update cover every card's lifetime.
        for frame in 0..80 {
            let clears_roof = assert_plumes_project_in(app.world_mut(), crops);
            if frame == 0 {
                assert_eq!(clears_roof, [true; WORKSHOPS]);
            }
            app.update();
        }
    }

    #[test]
    fn preview_steam_reuses_24_cards_on_the_loaded_roofs() {
        let scratch = Scratch::new("preview-steam-pool");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        // Move the second hall and make it taller before entering Home.
        let mut preview = app.world_mut().resource_mut::<HomeLook>();
        let hall = preview
            .table
            .places
            .iter_mut()
            .find(|hall| hall.place == Place::BenchHall(BenchId(1)))
            .unwrap();
        hall.centre_m[0] += 10;
        hall.size_m[2] += 4;
        app.update();

        let world = app.world_mut();
        let ids = card_ids(world);
        assert_eq!(ids.len(), 24);
        let mut slots = [[false; STEAM_PER_WORKSHOP]; WORKSHOPS];
        let pool = world.resource::<SteamPool>();
        let anchors = [
            Vec3::new(-28.5, 1624.0, 249.0),
            Vec3::new(191.5, 1628.0, 249.0),
        ];
        for &id in &ids {
            let card = world.get::<SteamCard>(id).unwrap();
            let slot = &mut slots[card.workshop][card.slot];
            assert!(!*slot);
            *slot = true;
            assert_eq!(card.anchor, anchors[card.workshop]);
            assert_eq!(world.get::<Mesh3d>(id).unwrap().0, pool.mesh);
            let pickable = world.get::<Pickable>(id).unwrap();
            assert!(!pickable.is_hoverable && !pickable.should_block_lower);
        }
        assert!(slots.into_iter().flatten().all(|slot| slot));

        let counts = asset_counts(world);
        let card = visible_card(world);
        let before = *world.get::<Transform>(card).unwrap();
        for _ in 0..5 {
            app.update();
        }
        let world = app.world_mut();
        assert_eq!(card_ids(world), ids);
        assert_eq!(asset_counts(world), counts);
        let after = *world.get::<Transform>(card).unwrap();
        let camera = world
            .query_filtered::<&Transform, With<PreviewLight>>()
            .single(world)
            .unwrap();
        assert!(after.translation.y > before.translation.y);
        assert!(after.scale.x > before.scale.x);
        assert_eq!(after.rotation, camera.rotation);
    }

    #[test]
    fn preview_steam_freezes_in_both_modals_and_honors_reduce_motion() {
        let scratch = Scratch::new("preview-steam-freeze");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        app.update();
        let card = visible_card(app.world_mut());
        let pose = |app: &App| *app.world().get::<Transform>(card).unwrap();
        let before_pause = pose(&app);

        tap(&mut app, KeyCode::Escape);
        assert_eq!(
            *app.world().resource::<State<MatchPhase>>().get(),
            MatchPhase::PauseMenu
        );
        app.update();
        assert_eq!(pose(&app), before_pause);
        tap(&mut app, KeyCode::Escape);
        assert_eq!(
            *app.world().resource::<State<MatchPhase>>().get(),
            MatchPhase::Running
        );
        let before_settings = pose(&app);
        assert!(before_settings.translation.y > before_pause.translation.y);

        app.world_mut().write_message(OpenSettings);
        app.update();
        assert!(app.world().contains_resource::<SettingsOpen>());
        app.update();
        assert_eq!(pose(&app), before_settings);

        app.world_mut().write_message(SetReduceMotion(true));
        app.update();
        let world = app.world_mut();
        let mut visibility = world.query_filtered::<&Visibility, With<SteamCard>>();
        assert!(
            visibility
                .iter(world)
                .all(|value| *value == Visibility::Hidden)
        );
        assert_eq!(pose(&app), before_settings);

        app.world_mut().write_message(SetReduceMotion(false));
        app.update();
        assert_ne!(
            *app.world().get::<Visibility>(card).unwrap(),
            Visibility::Hidden
        );
        assert_eq!(pose(&app), before_settings);

        key(&mut app, KeyCode::Escape, ButtonState::Pressed);
        app.update();
        assert!(!app.world().contains_resource::<SettingsOpen>());
        assert_eq!(pose(&app), before_settings);
        key(&mut app, KeyCode::Escape, ButtonState::Released);
        app.update();
        let rise = pose(&app).translation.y - before_settings.translation.y;
        assert!((1.1..1.3).contains(&rise));
    }

    #[test]
    fn preview_steam_tears_down_cards_and_assets_on_every_f9_exit() {
        let scratch = Scratch::new("preview-steam-round-trips");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        app.update();

        for _ in 0..2 {
            let world = app.world_mut();
            let ids = card_ids(world);
            assert_eq!(ids.len(), 24);
            let pool = world.resource::<SteamPool>();
            let mesh = pool.mesh.id();
            let mask = pool.mask.id();
            let materials = pool.materials.each_ref().map(Handle::id);
            assert!(world.resource::<Assets<Mesh>>().contains(mesh));
            assert!(world.resource::<Assets<Image>>().contains(mask));
            assert!(
                materials
                    .iter()
                    .all(|id| world.resource::<Assets<StandardMaterial>>().contains(*id))
            );

            tap(&mut app, KeyCode::F9);
            let world = app.world_mut();
            assert_eq!(*world.resource::<State<AppState>>().get(), AppState::Match);
            assert!(card_ids(world).is_empty());
            assert!(!world.contains_resource::<SteamPool>());
            assert!(!world.resource::<Assets<Mesh>>().contains(mesh));
            assert!(!world.resource::<Assets<Image>>().contains(mask));
            assert!(
                materials
                    .iter()
                    .all(|id| !world.resource::<Assets<StandardMaterial>>().contains(*id))
            );

            tap(&mut app, KeyCode::F9);
            let world = app.world_mut();
            assert_eq!(*world.resource::<State<AppState>>().get(), AppState::Home);
            let returned = card_ids(world);
            assert_eq!(returned.len(), 24);
            assert!(returned.iter().all(|id| !ids.contains(id)));
            visible_card(world);
        }
    }
}
