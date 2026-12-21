#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use bevy::{
        camera::Hdr, core_pipeline::tonemapping::Tonemapping, input::ButtonState,
        post_process::bloom::Bloom,
    };
    use gt_camera::OrbitCamera;
    use gt_settings::{GameRows, SetGameValue, SetReduceMotion};
    use sha2::{Digest, Sha256};

    use super::*;
    use crate::{
        home::live_home_app,
        tests::{Scratch, key, launch_app_with, tap},
    };

    /// The study's file (`cliff-weather/SHA256SUMS`): 128³ RGBA8 texels.
    const BILLOWS_BYTES: u64 = 128 * 128 * 128 * 4;
    const BILLOWS_SHA256: &str = "a13f7153fbb244a1de61bf06e7322422eb389e124276890be9823934cbd101a5";

    fn asset(path: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets")
            .join(path)
    }

    /// A test's Settings file with the Clouds row set to `choice`, or without the row.
    fn clouds_settings(scratch: &Scratch, choice: Option<&str>) {
        let lines = choice.map_or_else(String::new, |choice| format!("game.clouds = {choice}\n"));
        std::fs::write(scratch.0.join("settings.txt"), lines).expect("a settings file");
    }

    /// The Rock City preview (the look's bloom brings its own `Hdr`) with the Clouds row set.
    fn rock_city_app(scratch: &Scratch, choice: Option<&str>) -> App {
        clouds_settings(scratch, choice);
        let mut app = launch_app_with(scratch, &["--rock-city"], |_| {});
        app.update();
        app.update();
        app
    }

    /// Live Home (no look, so no `Hdr` of its own) with the Clouds row set.
    fn live_app(scratch: &Scratch, choice: &str) -> App {
        clouds_settings(scratch, Some(choice));
        let mut app = live_home_app(scratch, |_| {});
        app.update();
        app
    }

    fn choose_clouds(app: &mut App, choice: &str) {
        app.world_mut().write_message(SetGameValue {
            key: CLOUDS_SETTING.into(),
            value: choice.into(),
        });
        app.update();
        app.update();
    }

    fn weather_cameras(app: &mut App) -> Vec<Entity> {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<HomeWeather>>()
            .iter(world)
            .collect()
    }

    fn the_weather(app: &mut App) -> HomeWeather {
        let world = app.world_mut();
        world
            .query::<&HomeWeather>()
            .single(world)
            .expect("one camera carries the weather")
            .clone()
    }

    fn active_perspective_camera(app: &mut App) -> Entity {
        let world = app.world_mut();
        let cameras: Vec<Entity> = world
            .query_filtered::<(Entity, &Camera, &Projection), With<Camera3d>>()
            .iter(world)
            .filter(|(_, camera, projection)| {
                camera.is_active && matches!(projection, Projection::Perspective(_))
            })
            .map(|(entity, _, _)| entity)
            .collect();
        let [camera] = cameras.as_slice() else {
            panic!("expected one active perspective camera, found {cameras:?}");
        };
        *camera
    }

    fn state(app: &App) -> AppState {
        *app.world().resource::<State<AppState>>().get()
    }

    #[test]
    fn the_quality_row_maps_off_low_and_high_to_their_budgets() {
        assert_eq!(CloudQuality::from_setting(Some("off")).budget(), None);
        let low = CloudQuality::from_setting(Some("low")).budget().unwrap();
        assert_eq!(
            (low.downscale, low.sun_steps),
            (4, 4),
            "quarter-res, 4 sun steps"
        );
        let high = CloudQuality::from_setting(Some("high")).budget().unwrap();
        assert_eq!(
            (high.downscale, high.sun_steps),
            (2, 6),
            "half-res, 6 sun steps"
        );
        for primary in [
            |budget: MarchBudget| budget.bank_steps,
            |budget: MarchBudget| budget.mist_steps,
            |budget: MarchBudget| budget.ring_steps,
            |budget: MarchBudget| budget.shell_steps,
        ] {
            assert!(primary(low) > 0 && primary(low) < primary(high));
        }
    }

    #[test]
    fn the_clouds_default_is_off_until_the_budget_walk_measures_them() {
        assert_eq!(CloudQuality::DEFAULT, CloudQuality::Off);
        assert_eq!(CloudQuality::from_setting(None), CloudQuality::Off);
        assert_eq!(
            CloudQuality::from_setting(Some("bright")),
            CloudQuality::Off
        );

        let scratch = Scratch::new("weather-default-off");
        let mut app = rock_city_app(&scratch, None);
        assert!(weather_cameras(&mut app).is_empty());
        let world = app.world_mut();
        assert_eq!(world.query::<&WeatherHdr>().iter(world).count(), 0);
    }

    #[test]
    fn the_clouds_row_offers_off_low_and_high_from_the_home_text() {
        let scratch = Scratch::new("weather-row");
        let mut app = rock_city_app(&scratch, None);
        let text = app.world().resource::<HomeText>().clone();
        let row = clouds_row(&text);
        // GameRows has no reader: a second row with the key is refused once the first is in.
        let refusal = app
            .world_mut()
            .resource_mut::<GameRows>()
            .register_game_row(row.clone())
            .expect_err("the Clouds row is registered on startup");
        assert!(refusal.contains("already registered"), "{refusal}");

        assert_eq!(row.key, CLOUDS_SETTING);
        assert_eq!(row.label, text.line("weather.clouds_label"));
        assert_eq!(row.default, "off");
        let choices: Vec<_> = row
            .choices
            .iter()
            .map(|choice| (choice.value.as_str(), choice.label.as_str()))
            .collect();
        assert_eq!(
            choices,
            [
                ("off", text.line("weather.clouds.off")),
                ("low", text.line("weather.clouds.low")),
                ("high", text.line("weather.clouds.high")),
            ]
        );
    }

    #[test]
    fn the_clouds_choice_persists_like_the_news_rows() {
        let scratch = Scratch::new("weather-persists");
        let mut app = rock_city_app(&scratch, None);
        choose_clouds(&mut app, "low");

        let file = std::fs::read_to_string(scratch.0.join("settings.txt")).unwrap();
        assert!(
            file.lines().any(|line| line.trim() == "game.clouds = low"),
            "{file}"
        );
        assert_eq!(
            Some(the_weather(&mut app).budget()),
            CloudQuality::Low.budget()
        );
    }

    #[test]
    fn the_weather_rides_only_the_active_home_camera_and_leaves_with_home() {
        let scratch = Scratch::new("weather-home-only");
        let mut app = rock_city_app(&scratch, Some("high"));
        let idle = app
            .world_mut()
            .spawn((
                Camera3d::default(),
                Camera {
                    is_active: false,
                    ..default()
                },
            ))
            .id();
        app.update();
        let camera = active_perspective_camera(&mut app);
        assert_eq!(weather_cameras(&mut app), [camera]);
        assert!(!app.world().entity(idle).contains::<HomeWeather>());

        for _ in 0..2 {
            tap(&mut app, KeyCode::F9);
            assert_eq!(state(&app), AppState::Match);
            assert!(
                weather_cameras(&mut app).is_empty(),
                "the battle has no weather"
            );
            let world = app.world_mut();
            assert_eq!(world.query::<&WeatherHdr>().iter(world).count(), 0);

            tap(&mut app, KeyCode::F9);
            app.update();
            assert_eq!(state(&app), AppState::Home);
            let camera = active_perspective_camera(&mut app);
            assert_eq!(weather_cameras(&mut app), [camera]);
        }
    }

    #[test]
    fn f6_hides_the_weather_with_the_sky_and_brings_it_back() {
        let scratch = Scratch::new("weather-f6");
        let mut app = rock_city_app(&scratch, Some("high"));
        assert_eq!(weather_cameras(&mut app).len(), 1);
        for _ in 0..2 {
            tap(&mut app, KeyCode::F6);
            assert!(weather_cameras(&mut app).is_empty());
            tap(&mut app, KeyCode::F6);
            assert_eq!(weather_cameras(&mut app).len(), 1);
        }
    }

    #[test]
    fn reduce_motion_holds_the_weather_clock() {
        let scratch = Scratch::new("weather-reduce-motion");
        let mut app = rock_city_app(&scratch, Some("high"));
        let before = the_weather(&mut app).time_s();
        app.update();
        let moving = the_weather(&mut app).time_s();
        assert!(moving > before, "the clouds drift: {before} then {moving}");

        app.world_mut().write_message(SetReduceMotion(true));
        app.update();
        let held = the_weather(&mut app).time_s();
        for _ in 0..3 {
            app.update();
            assert_eq!(the_weather(&mut app).time_s().to_bits(), held.to_bits());
        }

        app.world_mut().write_message(SetReduceMotion(false));
        app.update();
        app.update();
        assert!(the_weather(&mut app).time_s() > held);
    }

    #[test]
    fn f4_changes_the_weather_light_with_the_sky() {
        let scratch = Scratch::new("weather-f4");
        let mut app = rock_city_app(&scratch, Some("high"));
        let mut lights = vec![the_weather(&mut app).light()];
        // F4 cycles Original, Dawn, Night and back to Original (sky.rs).
        for _ in 0..3 {
            key(&mut app, KeyCode::F4, ButtonState::Pressed);
            app.update();
            lights.push(the_weather(&mut app).light());
            key(&mut app, KeyCode::F4, ButtonState::Released);
            app.update();
        }
        let [original, dawn, night, again] = lights.as_slice() else {
            unreachable!()
        };
        assert_ne!(original, dawn);
        assert_ne!(dawn, night);
        assert_eq!(original, again);
        assert!(
            night.x < dawn.x && dawn.x < original.x,
            "the sun share dims"
        );
        assert!(night.y < original.y, "the ambient share dims");
    }

    #[test]
    fn the_weather_adds_hdr_to_live_home_and_restores_the_camera() {
        let scratch = Scratch::new("weather-hdr-live");
        clouds_settings(&scratch, Some("off"));
        let mut app = live_home_app(&scratch, |_| {});
        app.update();
        let camera = active_perspective_camera(&mut app);
        let tonemapping = *app.world().get::<Tonemapping>(camera).unwrap();
        assert!(!app.world().entity(camera).contains::<Hdr>());

        for _ in 0..2 {
            choose_clouds(&mut app, "high");
            let entity = app.world().entity(camera);
            assert!(entity.contains::<HomeWeather>());
            assert!(entity.contains::<Hdr>() && entity.contains::<WeatherHdr>());
            assert_eq!(entity.get::<Tonemapping>(), Some(&tonemapping));

            choose_clouds(&mut app, "off");
            let entity = app.world().entity(camera);
            assert!(!entity.contains::<HomeWeather>());
            assert!(!entity.contains::<Hdr>() && !entity.contains::<WeatherHdr>());
            assert_eq!(entity.get::<Tonemapping>(), Some(&tonemapping));
        }
    }

    #[test]
    fn the_weather_never_removes_the_hdr_the_look_owns() {
        let scratch = Scratch::new("weather-hdr-look");
        let mut app = rock_city_app(&scratch, Some("high"));
        let camera = active_perspective_camera(&mut app);
        let entity = app.world().entity(camera);
        assert!(entity.contains::<Hdr>() && entity.contains::<Bloom>());
        assert!(
            !entity.contains::<WeatherHdr>(),
            "the look's Hdr is not the weather's"
        );

        choose_clouds(&mut app, "off");
        assert!(app.world().entity(camera).contains::<Hdr>());

        // Live Home: the weather's own Hdr, then the look's bloom arrives over it.
        let scratch = Scratch::new("weather-hdr-shared");
        let mut app = live_app(&scratch, "high");
        let camera = active_perspective_camera(&mut app);
        assert!(app.world().entity(camera).contains::<WeatherHdr>());
        app.world_mut().entity_mut(camera).insert(Bloom::NATURAL);
        choose_clouds(&mut app, "off");
        let entity = app.world().entity(camera);
        assert!(entity.contains::<Hdr>(), "bloom still needs the HDR target");
        assert!(!entity.contains::<WeatherHdr>());
    }

    #[test]
    fn the_weather_takes_hdr_back_when_the_look_leaves_with_it() {
        let scratch = Scratch::new("weather-hdr-return");
        let mut app = live_app(&scratch, "high");
        let camera = active_perspective_camera(&mut app);
        // What look.rs does on F3 back to live Home: Hdr goes with the bloom.
        app.world_mut().entity_mut(camera).remove::<Hdr>();
        app.update();
        let entity = app.world().entity(camera);
        assert!(entity.contains::<Hdr>() && entity.contains::<WeatherHdr>());
    }

    #[test]
    fn the_region_guard_drops_the_layers_it_cannot_order() {
        let clear = Vec3::new(0.0, 100.0, 0.0);
        assert_eq!(orderable_layers(clear), Layers::ALL);

        let past_the_rim = orderable_layers(Vec3::new(900.0, 100.0, 0.0));
        assert!(!past_the_rim.contains(Layers::RING));
        assert!(past_the_rim.contains(Layers::BANK | Layers::MIST | Layers::SHELL));

        let in_the_bank = orderable_layers(Vec3::new(0.0, -100.0, 0.0));
        assert!(!in_the_bank.contains(Layers::BANK) && !in_the_bank.contains(Layers::VEIL));
        assert!(in_the_bank.contains(Layers::RING | Layers::MIST | Layers::SHELL));

        let in_the_shell = orderable_layers(Vec3::new(0.0, 600.0, 0.0));
        assert!(!in_the_shell.contains(Layers::SHELL));
        assert!(in_the_shell.contains(Layers::BANK | Layers::RING | Layers::MIST));
    }

    #[test]
    fn the_weather_follows_the_guard_as_the_camera_zooms_out() {
        let scratch = Scratch::new("weather-guard");
        let mut app = rock_city_app(&scratch, Some("high"));
        let camera = active_perspective_camera(&mut app);
        app.world_mut()
            .get_mut::<OrbitCamera>(camera)
            .unwrap()
            .0
            .distance = 2_400.0;
        app.update();
        app.update();
        let eye = app
            .world()
            .get::<GlobalTransform>(camera)
            .unwrap()
            .translation();
        let weather = the_weather(&mut app);
        assert_eq!(weather.layers(), orderable_layers(eye - weather.origin()));
        assert_ne!(
            weather.layers(),
            Layers::ALL,
            "2,400 m leaves the clear region"
        );
    }

    #[test]
    fn the_uniform_matches_both_shaders() {
        for shader in [MARCH_SHADER, UPSAMPLE_SHADER] {
            let source = std::fs::read_to_string(asset(shader)).unwrap();
            assert_eq!(
                shader_check::struct_fields(&source, "Weather"),
                WeatherUniform::FIELDS,
                "{shader}"
            );
        }
    }

    #[test]
    fn both_shaders_validate_on_the_desktop_def_set() {
        for shader in [MARCH_SHADER, UPSAMPLE_SHADER] {
            let source = std::fs::read_to_string(asset(shader)).unwrap();
            for multisampled in [false, true] {
                if let Err(error) = shader_check::validate(shader, &source, multisampled) {
                    panic!("{shader} (multisampled {multisampled}): {error}");
                }
            }
        }
    }

    #[test]
    fn a_broken_shader_fails_the_check() {
        let source = std::fs::read_to_string(asset(MARCH_SHADER)).unwrap();
        let broken = source.replace("fn cloud_bank(", "fn cloud_banks(");
        assert_ne!(broken, source, "the function to rename is gone");
        assert!(shader_check::validate(MARCH_SHADER, &broken, false).is_err());
    }

    #[test]
    fn the_billows_come_through_git_lfs_byte_for_byte() {
        let attributes = std::fs::read_to_string(asset("art/home/.gitattributes")).unwrap();
        assert!(
            attributes
                .lines()
                .any(|line| line.trim() == "*.rgba8 filter=lfs diff=lfs merge=lfs -text"),
            "{attributes}"
        );
        assert!(BILLOWS.ends_with(".rgba8"), "the LFS rule covers {BILLOWS}");

        let bytes = std::fs::read(asset(BILLOWS)).unwrap();
        assert_eq!(
            bytes.len() as u64,
            BILLOWS_BYTES,
            "an LFS pointer is not the noise"
        );
        assert_eq!(format!("{:x}", Sha256::digest(&bytes)), BILLOWS_SHA256);

        let sources = std::fs::read_to_string(asset("art/home/SOURCES.md")).unwrap();
        assert!(
            sources.contains(BILLOWS_SHA256),
            "SOURCES.md names the sha256"
        );
    }

    #[test]
    fn the_billows_load_as_a_repeating_volume() {
        let bytes = vec![0_u8; BILLOWS_BYTES as usize];
        let image = billows_image(bytes).unwrap();
        assert_eq!(image.texture_descriptor.size.width, 128);
        assert_eq!(image.texture_descriptor.size.depth_or_array_layers, 128);
        assert_eq!(
            image.texture_descriptor.dimension,
            bevy::render::render_resource::TextureDimension::D3
        );
        let bevy::image::ImageSampler::Descriptor(sampler) = &image.sampler else {
            panic!("the billows need their own repeating sampler");
        };
        assert_eq!(
            sampler.address_mode_w,
            bevy::image::ImageAddressMode::Repeat
        );

        assert!(
            billows_image(vec![0_u8; 16]).is_err(),
            "a pointer file is refused"
        );
    }

    /// The two weather shaders compiled offline the way Bevy's shader cache compiles a `.wesl`
    /// asset: conditional translation with the pipeline's shader defs as feature flags, then
    /// naga's validator. The shaders import nothing, so one virtual module is the whole source.
    /// It proves that they build, not that they look right or that the GPU accepts them.
    mod shader_check {
        use std::borrow::Cow;

        use wesl::{
            CompileOptions,
            resolver::VirtualResolver,
            syntax::{ModulePath, PathOrigin},
        };

        /// The defs Bevy's pipeline cache adds for a desktop device (see `water.rs`): the
        /// storage-buffer flags. The weather reads no storage buffer, so they only have to pass.
        const DESKTOP_DEVICE: &[&str] = &[
            "AVAILABLE_STORAGE_BUFFER_BINDINGS__GE_3",
            "AVAILABLE_STORAGE_BUFFER_BINDINGS__GE_6",
        ];

        /// The module path Bevy gives a `.wesl` asset: its asset path without the extension.
        fn asset_module(path: &str) -> ModulePath {
            let (stem, _) = path.rsplit_once('.').expect("an extension");
            ModulePath {
                origin: PathOrigin::Absolute,
                components: stem.split('/').map(str::to_owned).collect(),
            }
        }

        /// Compiles `source` (the asset at `path`) with or without a multisampled depth
        /// prepass, validates it and returns the WGSL.
        pub(super) fn validate(
            path: &str,
            source: &str,
            multisampled: bool,
        ) -> Result<String, String> {
            let mut options = CompileOptions {
                imports: true,
                condcomp: true,
                visibility: false,
                ..Default::default()
            };
            for flag in DESKTOP_DEVICE {
                options.features.flags.insert((*flag).into(), true.into());
            }
            options
                .features
                .flags
                .insert("MULTISAMPLED".into(), multisampled.into());
            let root = asset_module(path);
            let mut resolver = VirtualResolver::new();
            resolver.add_module(root.clone(), Cow::Borrowed(source));

            let wgsl = wesl::compile(&root, &options, &resolver)
                .map_err(|error| format!("WESL: {}", error.diagnostic().render_plain()))?
                .to_string();
            let module = naga::front::wgsl::parse_str(&wgsl)
                .map_err(|error| format!("WGSL: {}", error.emit_to_string(&wgsl)))?;
            naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::all(),
            )
            .validate(&module)
            .map_err(|error| format!("naga: {}", error.emit_to_string(&wgsl)))?;
            Ok(wgsl)
        }

        /// The field names of `struct name { ... }` in a shader, in order.
        pub(super) fn struct_fields(source: &str, name: &str) -> Vec<String> {
            let header = format!("struct {name} {{");
            let body = source
                .split_once(&header)
                .and_then(|(_, rest)| rest.split_once('}'))
                .map_or("", |(body, _)| body);
            body.lines()
                .filter_map(|line| line.trim().split_once(':'))
                .map(|(field, _)| field.trim().to_owned())
                .filter(|field| !field.starts_with("//"))
                .collect()
        }
    }
}
