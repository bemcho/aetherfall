//! The new city's states and its placing, over the made-up city of `files::fixtures` and a
//! `StreamedModels` the tests fill by hand where a real card would.

use std::time::{Duration, Instant};

use bevy::{
    ecs::schedule::SingleThreadedExecutor,
    gltf::{Gltf, GltfMaterial, GltfMesh},
    image::ImageFilterMode,
    state::app::StatesPlugin,
    time::TimeUpdateStrategy,
};
use gt_stream::VramReading;

use super::hide::LiveLabel;
use super::{
    files::fixtures::{PARTS, write_city},
    *,
};
use crate::{
    camera::{CameraBounds, FocusAlt},
    home::{
        art::greenhouse,
        art::water::{CityFlow, FlowMaterial, FlowShaderReport, FlowShaderWatch, FlowWater},
        driver::{HomeGame, HomeSpeed, build_home},
        ground::StreetGrid,
        hud::fly_to,
        input::ShelfTool,
        layout::builtin_table,
        pick::{TableSolids, straight_down},
        scene::{PlotOutline, SilhouetteLabel, SilhouetteView, TableDeck},
        tests::{assert_no_legacy_effects, run},
        text::HomeText,
    },
    tests::{Scratch, launch_app_with, tap},
    widgets::WorldAnchor,
};

const ROOT_HEIGHT_M: f32 = 1_600.0;
const PLENTY: u64 = 1 << 30;

#[test]
fn shared_maps_stay_alive_after_streaming_starts_and_wait_for_the_last_image() {
    let mut city = NewCity::awaiting();
    let mut models = StreamedModels::new(PLENTY);
    let mut images = Assets::<Image>::default();
    let first = images.add(Image::default());
    let last = images.add(Image::default());
    let last_id = last.id();
    city.shared_maps = vec![first, last];
    city.phase = Phase::Maps(PendingMaps::default());
    city.wait_for_maps(
        &mut models,
        None,
        |id| {
            if id == last_id {
                LoadState::Loading
            } else {
                LoadState::Loaded
            }
        },
        |_, _| panic!("one map is still loading"),
        |_| panic!("no further maps"),
    );
    assert!(matches!(city.phase, Phase::Maps(_)));
    assert_eq!(city.loading_step(), Some(LoadingStep::Textures(1, 2)));
    let mut prepared = false;
    city.wait_for_maps(
        &mut models,
        None,
        |_| LoadState::Loaded,
        |maps, _| {
            assert_eq!(maps.len(), 2);
            prepared = true;
        },
        |_| panic!("no further maps"),
    );
    assert!(prepared);
    assert!(matches!(city.phase, Phase::Streaming));
    assert_eq!(city.shared_maps.len(), 2);
    assert_eq!(city.shared_maps[1].id(), last_id);
}

#[test]
fn limited_ram_prepares_each_batch_before_requesting_more_and_preserves_total_progress() {
    let mut city = NewCity::awaiting();
    let mut models = StreamedModels::new(PLENTY);
    let mut images = Assets::<Image>::default();
    let files = (0..5)
        .map(|i| SharedMap {
            path: format!("{i}.png"),
            is_srgb: true,
            format: MapFormat::Png,
        })
        .collect();
    let mut request = |_: SharedMap| images.add(Image::default());
    city.begin_maps(
        files::CheckedCity {
            parts: Vec::new(),
            maps: files,
        },
        2,
        &mut request,
    );
    assert_eq!(city.shared_maps.len(), 2);
    assert_eq!(city.loading_step(), Some(LoadingStep::Textures(0, 5)));
    let first = city.shared_maps[0].id();
    let mut batches = Vec::new();
    for (loaded, requested) in [(2, 4), (4, 5), (5, 5)] {
        city.wait_for_maps(
            &mut models,
            None,
            |_| LoadState::Loaded,
            |handles, _| batches.push(handles.len()),
            &mut request,
        );
        assert_eq!(city.shared_maps.len(), requested);
        if loaded < 5 {
            assert_eq!(city.loading_step(), Some(LoadingStep::Textures(loaded, 5)));
            assert!(matches!(city.phase, Phase::Maps(_)));
        }
    }
    assert_eq!(batches, [2, 2, 1]);
    assert!(matches!(city.phase, Phase::Streaming));
    assert_eq!(city.shared_maps[0].id(), first);
}

#[test]
fn a_late_map_failure_stops_the_next_batch_after_trimming_the_first() {
    use bevy::image::ImageLoader;

    let mut app = App::new();
    let folder = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/models/table/textures"
    );
    register_folder(&mut app, SOURCE, folder.into());
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<Image>()
        .register_asset_loader(ImageLoader::new(CompressedImageFormats::BC))
        .insert_resource(StreamedModels::new(PLENTY))
        .insert_resource(StartupGraphics::Minimum)
        .add_systems(Update, finish_checking);
    let mut pending = NewCity::awaiting();
    let server = app.world().resource::<AssetServer>();
    let maps = ["metal_base.ktx2", "missing.ktx2", "masonry_base.ktx2"].map(|name| SharedMap {
        path: name.into(),
        is_srgb: true,
        format: MapFormat::Ktx2,
    });
    pending.begin_maps(
        files::CheckedCity {
            parts: vec![],
            maps: maps.into(),
        },
        1,
        |map| request_map(server, None, map),
    );
    app.insert_resource(pending);
    let deadline = Instant::now() + Duration::from_secs(10);
    while matches!(city(&app).phase, Phase::Maps(_)) {
        assert!(Instant::now() < deadline, "the failed map never settled");
        app.update();
        std::thread::yield_now();
    }
    let city = city(&app);
    assert!(matches!(city.phase, Phase::Failed));
    assert!(city.failure.as_deref().unwrap().contains("missing.ktx2"));
    assert_eq!(city.shared_maps.len(), 2);
    let images = app.world().resource::<Assets<Image>>();
    assert_eq!(images.get(&city.shared_maps[0]).unwrap().width(), 512);
}

#[test]
fn shared_map_settings_match_the_default_gltf_sampler_and_stream_upload_policy() {
    for is_srgb in [false, true] {
        let mut settings = ImageLoaderSettings::default();
        configure_map(&mut settings, is_srgb, ImageSamplerDescriptor::linear());
        assert_eq!(settings.is_srgb, is_srgb);
        assert_eq!(settings.asset_usage, RenderAssetUsages::MAIN_WORLD);
        let ImageSampler::Descriptor(sampler) = settings.sampler else {
            panic!("expected glTF texture sampler");
        };
        assert_eq!(sampler.address_mode_u, ImageAddressMode::Repeat);
        assert_eq!(sampler.address_mode_v, ImageAddressMode::Repeat);
        assert_eq!(sampler.anisotropy_clamp, 16);
        for filter in [
            sampler.mag_filter,
            sampler.min_filter,
            sampler.mipmap_filter,
        ] {
            assert_eq!(filter, ImageFilterMode::Linear);
        }
    }
}

/// A made-up release in `folder` whose register names one shared map, `name`.
fn release_with_map(folder: &std::path::Path, name: &str) -> &'static ArtPins<'static> {
    write_city(folder);
    let payload = b"synthetic shared map";
    let maps_folder = folder.join("modules/maps");
    std::fs::create_dir_all(&maps_folder).unwrap();
    std::fs::write(maps_folder.join(name), payload).unwrap();
    let manifest = serde_json::json!({name: {
        "file": format!("maps/{name}"), "bytes": payload.len(),
        "sha256": sha256_hex(payload), "bindings": {"baseColorTexture": "sRGB"}
    }})
    .to_string();
    std::fs::write(folder.join("modules/maps.json"), &manifest).unwrap();
    let register_file = folder.join(files::fixtures::register_file());
    let mut register: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&register_file).unwrap()).unwrap();
    register["maps_sha256"] = sha256_hex(manifest.as_bytes()).into();
    std::fs::write(register_file, register.to_string()).unwrap();
    fixture_release(folder, None)
}

/// The made-up city with one shared map, after the real check of its files on a card with these
/// compressed formats, or with no reading of the card.
fn checked_map_city(scratch: &Scratch, map: &str, card: Option<CompressedImageFormats>) -> App {
    let release = release_with_map(&scratch.0, map);
    let folder = scratch.0.clone();
    let mut app = App::new();
    app.register_asset_source(
        SOURCE,
        AssetSourceBuilder::new(move || Box::new(FileAssetReader::new(&folder))),
    );
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<Image>()
        .insert_resource(StreamedModels::new(PLENTY))
        .insert_resource(NewCity::new(Ok(scratch.0.clone())).with_release(release))
        .add_systems(Update, (begin_checking, finish_checking).chain());
    if let Some(formats) = card {
        app.insert_resource(CompressedImageFormatSupport(formats));
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    while matches!(city(&app).phase, Phase::Idle | Phase::Checking { .. }) {
        assert!(Instant::now() < deadline, "the check did not end");
        app.update();
        std::thread::yield_now();
    }
    app
}

fn assert_loading_maps(app: &App, what: &str) {
    assert!(
        matches!(city(app).phase, Phase::Maps(_)),
        "{what}: {:?}",
        city(app).failure
    );
    assert_eq!(city(app).shared_maps.len(), 1, "{what}");
}

#[test]
fn a_png_city_is_never_refused_for_the_card() {
    for (card, what) in [
        (Some(CompressedImageFormats::BC), "BC"),
        (Some(CompressedImageFormats::NONE), "no BC"),
        (None, "no reading of the card"),
    ] {
        let scratch = Scratch::new("city-png-card");
        let app = checked_map_city(&scratch, "colour.png", card);
        assert_loading_maps(&app, what);
    }
}

#[test]
fn a_ktx2_city_loads_on_a_card_that_reads_bc() {
    let scratch = Scratch::new("city-ktx2-bc");
    let app = checked_map_city(&scratch, "colour.ktx2", Some(CompressedImageFormats::BC));
    assert_loading_maps(&app, "BC");
}

#[test]
fn a_ktx2_city_is_refused_before_any_map_loads_on_a_card_without_bc() {
    for card in [Some(CompressedImageFormats::NONE), None] {
        let scratch = Scratch::new("city-ktx2-no-bc");
        let app = checked_map_city(&scratch, "colour.ktx2", card);
        assert!(matches!(city(&app).phase, Phase::Failed), "{card:?}");
        assert!(city(&app).shared_maps.is_empty(), "{card:?}");
        let server = app.world().resource::<AssetServer>();
        assert_eq!(
            server.get_path_id(city_asset("modules/maps/colour.ktx2")),
            None,
            "{card:?}"
        );
        assert_eq!(
            city(&app).failure.as_deref(),
            Some(
                format!(
                    "Rock City unavailable\n\n{}\nthis graphics card cannot read the city's \
                     compressed textures (BC)\n\nRestoring the city files will not help: use a \
                     graphics card and driver that read BC textures, then restart.\n\n\
                     Press F12 to quit.",
                    scratch.0.display()
                )
                .as_str()
            )
        );
    }
}

#[test]
fn another_problem_still_advises_restoring_the_city_files() {
    let folder = PathBuf::from("/made-up/city");
    let mut city = NewCity::fixture(Ok(folder));
    city.fail(&CityProblem::NoParts, None);
    assert_eq!(
        city.failure.as_deref(),
        Some(
            "Rock City unavailable\n\n/made-up/city\nthe city has no parts\n\nRestore the matching \
             city files, layout and heights. Check AETHERFALL_CITY_DIR and \
             AETHERFALL_CITY_LAYOUT_DIR, then restart.\n\nPress F12 to quit."
        )
    );
}

#[test]
fn split_roots_accept_a_a_and_reject_a_b_and_b_a() {
    use serde_json::json;
    use sha2::{Digest, Sha256};
    use std::{fs, io, path};

    let scratch = Scratch::new("city-split-release");
    let root = path::absolute(&scratch.0).unwrap();
    let art_a = root.join("art-a");
    let art_b = root.join("art-b");
    let layout_a = root.join("layout-a");
    let layout_b = root.join("layout-b");
    let digest = |bytes: &[u8]| format!("{:x}", Sha256::digest(bytes));
    let payload = b"synthetic tower";
    let register = json!({"parts": [{"id": "tower", "detail": {
        "file": "tower.glb", "bytes": payload.len(), "sha256": digest(payload)
    }}]})
    .to_string();
    let placement = |x: i32| {
        json!({"parts": [{
            "id": "tower", "detail": {"file": "tower.glb"},
            "translation": [x, 0, 0], "bounds": {"min": [x, 0, 0], "max": [x + 1, 1, 1]}
        }]})
        .to_string()
    };
    let placed_a = placement(1);
    let placed_b = placement(2);
    let table = b"(revision: 1)";
    let heights = [1, 0];
    let release = CityRelease {
        folder_in_data: "synthetic/city",
        art: ArtPins {
            register: "synthetic/parts.json",
            placement_pin: &digest(placed_a.as_bytes()),
            register_pin: &digest(register.as_bytes()),
            water: None,
        },
        table_pin: &digest(table),
        heights_pin: &digest(&heights),
    };
    for (folder, placed) in [(&art_a, placed_a), (&art_b, placed_b)] {
        fs::create_dir_all(folder.join("threshold")).unwrap();
        fs::create_dir_all(folder.join("synthetic")).unwrap();
        fs::write(folder.join(files::fixtures::placement_file()), placed).unwrap();
        fs::write(folder.join(release.art.register), &register).unwrap();
        fs::write(folder.join("threshold/tower.glb"), payload).unwrap();
    }
    for (folder, grid) in [(&layout_a, heights), (&layout_b, [2, 0])] {
        fs::create_dir(folder).unwrap();
        fs::write(folder.join("table_city.ron"), table).unwrap();
        fs::write(folder.join("heights.bin"), grid).unwrap();
    }

    // Only the pinned bytes are under test here, before layout parsing or streaming.
    let check = |art: &path::Path, layout: &path::Path| {
        (
            files::check_release(art, &release.art),
            release.read_layout(layout),
        )
    };
    let (parts, pair) = check(&art_a, &layout_a);
    let parts = parts.unwrap();
    assert_eq!(parts[0].translation, Vec3::X);
    let pair = pair.unwrap();
    assert_eq!(pair, (table.to_vec(), heights.to_vec()));

    let (art, layout) = check(&art_a, &layout_b);
    assert_eq!(art.unwrap(), parts);
    let error = layout.unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Other);
    assert_eq!(
        error.to_string(),
        format!(
            "{}: SHA-256 mismatch",
            layout_b.join("heights.bin").display()
        )
    );

    let (art, layout) = check(&art_b, &layout_a);
    assert_eq!(layout.unwrap(), pair);
    assert_eq!(
        art,
        Err(CityProblem::ChangedFile {
            path: files::fixtures::placement_file().into(),
            what: "release pin",
        })
    );
}

#[test]
#[ignore = "requires --skip city-dir=<private step 6b folder> and installed city art"]
fn private_city_step7a() {
    let layout = std::env::args()
        .find_map(|arg| arg.strip_prefix("city-dir=").map(PathBuf::from))
        .expect("pass --skip city-dir=<private step 6b folder>");
    let art = locate().unwrap();
    let checked = files::check_city(&art).unwrap();
    let count = checked.len();
    assert!(count > 0);
    let scratch = Scratch::new("city-live-save");
    let copy = scratch.0.join("month.ron");
    std::fs::copy(
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../data/home/saves/board_day8.ron"
        ),
        &copy,
    )
    .unwrap();
    let flags = [
        "--home",
        "--continue",
        "--home-save",
        copy.to_str().unwrap(),
    ];
    let args = flags
        .iter()
        .map(|flag| (*flag).to_owned())
        .collect::<Vec<_>>();
    let expected = build_home(&crate::args::parse(&args).unwrap()).unwrap();
    let mut app = launch_app_with(&scratch, &flags, |app| {
        app.insert_resource(CityLocation {
            art: Ok(art),
            layout: Some(layout),
        })
        .insert_resource(StreamedModels::new(PLENTY))
        .insert_resource(PipelineBacklog::default());
    });
    assert!(awaited(app.world()));
    assert!(!app.world().contains_resource::<HomeGame>());
    app.world_mut()
        .resource_scope(|world, mut models: Mut<StreamedModels>| {
            world
                .resource_mut::<NewCity>()
                .start_streaming(checked, &mut models);
        });
    land(&mut app, 0..count);
    run(&mut app, 20);
    let sim = &app.world().resource::<HomeGame>().sim;
    assert!(sim.tick() > 0);
    assert_eq!(sim.tick(), expected.sim.tick());
    assert_eq!(sim.state_hash(), expected.sim.state_hash());
    let table = &app.world().resource::<HomeLook>().table;
    assert!(city(&app).shows());
    assert_eq!(
        CameraBounds::table(table).focus_alt_m,
        FocusAlt::TableGround
    );
    table.check_plot_count(sim.data().shelf.plots).unwrap();
    assert_eq!(table.places.len(), 11);
    let solids = TableSolids {
        layout: table,
        case: None,
    };
    for part in &table.places {
        let target = fly_to(table, part.place);
        assert_eq!(
            solids.place_under(straight_down((target.x_m, target.y_m))),
            Some(part.place)
        );
    }
}

fn activity(app: &App) -> (u64, u64, u64) {
    app.world().resource::<HomeActivity>().totals()
}

fn quit_stopped(app: &mut App) {
    assert_no_legacy_effects(app.world_mut());
    assert!(matches!(city(app).phase, Phase::Failed));
    let before = activity(app);
    crate::tests::key(app, KeyCode::F12, bevy::input::ButtonState::Pressed);
    app.update();
    assert!(matches!(app.should_exit(), Some(AppExit::Success)));
    assert_eq!(city(app).reported_totals, Some(before));
    assert_eq!(activity(app), before);
}

#[test]
fn missing_or_corrupt_city_refuses_before_opening_the_save() {
    let scratch = Scratch::new("city-refusal");
    let save = scratch.0.join("month.ron");
    std::fs::write(&save, "damaged").unwrap();
    std::fs::write(scratch.0.join("table_city.ron"), "wrong export").unwrap();
    for art in [
        Err(CityProblem::MissingFolder(scratch.0.join("absent"))),
        Ok(scratch.0.clone()),
    ] {
        let flags = [
            "--home",
            "--continue",
            "--home-save",
            save.to_str().unwrap(),
        ];
        let mut app = launch_app_with(&scratch, &flags, |app| {
            app.insert_resource(CityLocation { art, layout: None });
        });
        run(&mut app, 2);
        let world = app.world_mut();
        let screen = world.query::<&Text>().iter(world).any(|text| {
            text.0.contains(scratch.0.to_str().unwrap())
                && text.0.contains("Restore")
                && text.0.contains("F12")
        });
        assert!(screen);
        assert!(!world.contains_resource::<HomeLook>());
        assert!(!world.contains_resource::<HomeGame>());
        quit_stopped(&mut app);
        assert_eq!(activity(&app), (0, 0, 0));
        assert_eq!(std::fs::read(&save).unwrap(), b"damaged");
        assert!(!save.with_extension("bad.ron").exists());
    }
}

/// Home with a checked made-up city that is streaming, its parts pinned and none on the card yet.
fn streaming_app(scratch: &Scratch, mode: HomeMode, budget: u64) -> App {
    write_city(&scratch.0);
    let checked = files::check_fixture(&scratch.0).unwrap();
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            100,
        )))
        .insert_resource(mode)
        .insert_resource(HomeLook {
            table: builtin_table(),
            text: HomeText::builtin().unwrap(),
        })
        .insert_resource(PipelineBacklog::default())
        .insert_resource(StreamedModels::new(budget));
    let mut city = NewCity::fixture(Ok(scratch.0.clone()));
    city.start_streaming(
        checked,
        &mut app.world_mut().resource_mut::<StreamedModels>(),
    );
    app.insert_resource(city);
    add_streaming_systems(&mut app, || true);
    // All tests share one task pool. As a task there, `stream_city` could write its line about the
    // given-up hold into the log of a gardens test whose thread happens to run it.
    app.edit_schedule(Update, |schedule| {
        schedule.set_executor(SingleThreadedExecutor::new());
    });
    app
}

/// The card has these parts, as the render world's confirmation would say.
fn land(app: &mut App, parts: impl IntoIterator<Item = usize>) {
    let paths: Vec<&'static str> = app
        .world()
        .resource::<NewCity>()
        .parts
        .iter()
        .map(|part| part.path)
        .collect();
    let mut models = app.world_mut().resource_mut::<StreamedModels>();
    for index in parts {
        models.insert_resident(paths[index], Handle::default());
    }
}

/// The card holds exactly these parts, as if the others were dropped (an out-of-memory recovery
/// drops them) or had never come.
fn card_with(app: &mut App, parts: impl IntoIterator<Item = usize>) {
    let paths: Vec<&'static str> = city(app).parts.iter().map(|part| part.path).collect();
    let mut models = StreamedModels::new(PLENTY);
    for path in &paths {
        models.estimate(path, 1);
        models.pin(path);
    }
    for index in parts {
        models.insert_resident(paths[index], Handle::default());
    }
    app.insert_resource(models);
}

fn city(app: &App) -> &NewCity {
    app.world().resource::<NewCity>()
}

fn covers(app: &mut App) -> usize {
    let world = app.world_mut();
    world
        .query_filtered::<(), With<HomeCover>>()
        .iter(world)
        .count()
}

/// What the loading cover does when the picture is prepared.
fn lift_the_cover(app: &mut App) {
    let world = app.world_mut();
    let covers: Vec<Entity> = world
        .query_filtered::<Entity, With<HomeCover>>()
        .iter(world)
        .collect();
    for cover in covers {
        world.despawn(cover);
    }
}

fn root_visibility(app: &mut App) -> Option<Visibility> {
    let world = app.world_mut();
    world
        .query_filtered::<&Visibility, With<CityRoot>>()
        .iter(world)
        .next()
        .copied()
}

/// The player's picture is never half a city: the old city is hidden only over a complete new
/// one, and the new root is drawn beside the old city only under the loading cover.
fn assert_no_half_city(app: &mut App, when: &str) {
    let old_hidden = app.world_mut().run_system_cached(shows).unwrap();
    let drawn = root_visibility(app) == Some(Visibility::Visible);
    let complete = placed(app).len() == PARTS.len();
    assert!(
        !old_hidden || (drawn && complete),
        "{when}: the old city is hidden and the new one is not complete"
    );
    assert!(
        !drawn || old_hidden || covers(app) > 0,
        "{when}: both cities are in sight"
    );
}

/// A Rock City launch whose city stands complete and shown, its cover lifted.
fn shown_city(scratch: &Scratch) -> App {
    let mut app = streaming_app(scratch, HomeMode::RockCity, PLENTY);
    land(&mut app, 0..PARTS.len());
    run(&mut app, 10);
    assert!(matches!(city(&app).phase, Phase::Shown));
    lift_the_cover(&mut app);
    app
}

/// Runs frames, checking after each that the picture is not half a city.
fn run_watched(app: &mut App, frames: usize) {
    for frame in 0..frames {
        app.update();
        assert_no_half_city(app, &format!("frame {frame}"));
    }
}

/// Each standing part: its number, its parent and its translation.
fn placed(app: &mut App) -> Vec<(usize, Entity, Vec3)> {
    let world = app.world_mut();
    let mut standing = world.query::<(&PartNumber, &ChildOf, &Transform)>();
    let mut placed: Vec<_> = standing
        .iter(world)
        .map(|(number, parent, at)| (number.0, parent.parent(), at.translation))
        .collect();
    placed.sort_by_key(|(number, ..)| *number);
    placed
}

#[test]
fn every_part_stands_at_its_translation_under_one_root_at_1600_m() {
    let scratch = Scratch::new("city-placed");
    let mut app = streaming_app(&scratch, HomeMode::RockCity, PLENTY);
    land(&mut app, 0..PARTS.len());
    run(&mut app, 2);

    let world = app.world_mut();
    let root = world
        .query_filtered::<(Entity, &Transform), With<CityRoot>>()
        .single(world)
        .map(|(root, at)| (root, at.translation))
        .expect("one root, and no second one from a second frame");
    assert_eq!(
        builtin_table().root_height_m(),
        ROOT_HEIGHT_M,
        "the city root is today's deck height"
    );
    assert_eq!(root.1, Vec3::new(0.0, ROOT_HEIGHT_M, 0.0));
    let expected: Vec<_> = PARTS
        .iter()
        .enumerate()
        .map(|(index, (_, _, at))| (index, root.0, Vec3::from(*at)))
        .collect();
    assert_eq!(
        placed(&mut app),
        expected,
        "without the placing no part would stand anywhere, or under another parent"
    );
}

#[test]
fn the_city_shows_only_when_every_part_is_there_and_the_shaders_are_quiet() {
    let scratch = Scratch::new("city-warm");
    let mut app = streaming_app(&scratch, HomeMode::RockCity, PLENTY);
    land(&mut app, [0, 1]);
    run(&mut app, 5);
    assert!(!city(&app).shows(), "one part is still off the card");
    assert_eq!(placed(&mut app).len(), 2, "the two that landed stand");

    land(&mut app, [2]);
    app.world().resource::<PipelineBacklog>().publish(2);
    run(&mut app, 10);
    assert!(
        matches!(city(&app).phase, Phase::Warming(_)) && !city(&app).shows(),
        "the city warms up while the old one still stands, for the cover to hide"
    );
    assert_eq!(root_visibility(&mut app), Some(Visibility::Visible));
    assert_eq!(covers(&mut app), 1, "the warm-up is under the cover");

    app.world().resource::<PipelineBacklog>().publish(0);
    run(&mut app, 6);
    assert!(
        matches!(city(&app).phase, Phase::Shown),
        "quiet shaders end the warm-up"
    );
    assert!(city(&app).shows());
    assert!(!awaited(app.world()), "the cover may lift");
}

#[test]
fn the_log_names_the_release_and_says_loaded_only_for_a_complete_city() {
    assert_eq!(
        INSTALLED.folder_in_data,
        format!("{}/city", INSTALLED.name())
    );

    let scratch = Scratch::new("city-reported-loaded");
    let mut app = streaming_app(&scratch, HomeMode::RockCity, PLENTY);
    run(&mut app, 2);
    assert!(!city(&app).reported_loaded, "no part is on the card yet");
    land(&mut app, 0..PARTS.len());
    run(&mut app, 10);
    assert!(city(&app).reported_loaded);

    let scratch = Scratch::new("city-reported-too-big");
    let mut app = streaming_app(&scratch, HomeMode::RockCity, 1);
    run(&mut app, 2);
    assert!(matches!(city(&app).phase, Phase::Failed));
    assert!(!city(&app).reported_loaded);
}

#[test]
fn a_city_that_does_not_fit_the_card_is_not_shown_at_all() {
    let scratch = Scratch::new("city-too-big");
    let mut app = streaming_app(&scratch, HomeMode::RockCity, 1);
    run(&mut app, 2);
    assert!(
        matches!(city(&app).phase, Phase::Failed),
        "settled is also true for parts that did not fit, so every part must be counted"
    );
    assert!(placed(&mut app).is_empty());
    assert!(awaited(app.world()));
    assert!(!city(&app).shows());
}

#[test]
fn a_consistent_export_without_the_release_pin_is_refused() {
    let scratch = Scratch::new("city-wrong-pin");
    write_city(&scratch.0);
    assert!(files::check_fixture(&scratch.0).is_ok());
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(StreamedModels::new(PLENTY))
        .insert_resource(NewCity::new(Ok(scratch.0.clone())))
        .add_systems(Update, (begin_checking, finish_checking).chain());
    let deadline = Instant::now() + Duration::from_secs(10);
    while matches!(city(&app).phase, Phase::Idle | Phase::Checking { .. }) {
        assert!(Instant::now() < deadline, "the check did not end");
        app.update();
        std::thread::yield_now();
    }
    assert!(matches!(city(&app).phase, Phase::Failed));
    assert!(city(&app).failure.as_ref().unwrap().contains("release pin"));
    assert!(city(&app).parts.is_empty());
}

#[test]
fn every_home_view_requires_the_complete_city() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    let cases = [
        (HomeMode::RockCity, Phase::Shown, true),
        (HomeMode::Preview, Phase::Warming(WarmUp::default()), false),
        (HomeMode::Live, Phase::Shown, true),
        (HomeMode::Preview, Phase::Shown, true),
        (HomeMode::Preview, Phase::Streaming, false),
        (HomeMode::RockCity, Phase::Failed, false),
    ];
    for (mode, phase, shown) in cases {
        let mut city = NewCity::awaiting();
        city.parts.push(Part {
            id: "island".into(),
            path: "island.glb",
            translation: Vec3::ZERO,
            bounds: Bounds {
                min: [0.; 3],
                max: [1.; 3],
            },
        });
        city.phase = phase;
        app.insert_resource(mode).insert_resource(city);
        let answer = app.world_mut().run_system_cached(shows).unwrap();
        assert_eq!(answer, shown, "{mode:?}");
    }
}

/// Live labels currently participating in world-anchor layout.
fn live_label_anchors(app: &mut App) -> Vec<(Entity, Vec3)> {
    let world = app.world_mut();
    let mut anchors: Vec<_> = world
        .query_filtered::<(Entity, &WorldAnchor), With<LiveLabel>>()
        .iter(world)
        .map(|(label, anchor)| (label, anchor.0))
        .collect();
    anchors.sort_by_key(|(label, _)| *label);
    anchors
}

fn deck_visibility(app: &mut App) -> Visibility {
    let world = app.world_mut();
    *world
        .query_filtered::<&Visibility, With<TableDeck>>()
        .single(world)
        .unwrap()
}

/// Run the real Home schedules with a stand-in street grid and a card we control.
fn live_stream(scratch: &Scratch) -> App {
    live_stream_with(scratch, &[])
}

/// `live_stream` started as a walk starts the game, the only start where F3 works.
fn playtest_stream(scratch: &Scratch) -> App {
    live_stream_with(scratch, &["--agent-playtest"])
}

fn live_stream_with(scratch: &Scratch, extra: &[&str]) -> App {
    let save = scratch.0.join("month.ron");
    let mut flags = vec![
        "--home",
        "--continue",
        "--home-save",
        save.to_str().unwrap(),
    ];
    flags.extend_from_slice(extra);
    stream_with(scratch, &flags)
}

fn stream_with(scratch: &Scratch, flags: &[&str]) -> App {
    write_city(&scratch.0);
    let mut app = launch_app_with(scratch, flags, |app| {
        crate::home::tests::add_headless_visibility(app);
        let mut models = StreamedModels::new(PLENTY);
        let mut city = NewCity::fixture(Ok(scratch.0.clone()));
        city.start_streaming(files::check_fixture(&scratch.0).unwrap(), &mut models);
        app.insert_resource(city)
            .insert_resource(models)
            .insert_resource(PipelineBacklog::default());
    });
    app.world_mut().resource_mut::<HomeLook>().table.street_grid =
        Some(StreetGrid::new([0, 0], 1, &[Some(0.0)]).unwrap());
    app
}

#[test]
fn only_the_standalone_playtest_can_hold_the_streamed_preview_clock() {
    for agent in [false, true] {
        let scratch = Scratch::new("rock-city-clock");
        let mut flags = vec!["--rock-city"];
        if agent {
            flags.push("--agent-playtest");
        }
        let mut app = stream_with(&scratch, &flags);
        run(&mut app, 2);
        land(&mut app, 0..PARTS.len());
        run(&mut app, 22);
        assert!(city(&app).shows());
        lift_the_cover(&mut app);
        let speed = |app: &App| app.world().resource::<HomeGame>().speed;
        assert_eq!(speed(&app), HomeSpeed::One);
        tap(&mut app, KeyCode::Space);
        assert_eq!(speed(&app) == HomeSpeed::Paused, agent);
        if agent {
            let tick = app.world().resource::<HomeGame>().sim.tick();
            run(&mut app, 12);
            assert_eq!(app.world().resource::<HomeGame>().sim.tick(), tick);
            tap(&mut app, KeyCode::Space);
            assert_eq!(speed(&app), HomeSpeed::One);
            run(&mut app, 12);
            assert!(app.world().resource::<HomeGame>().sim.tick() > tick);
        }
    }
}

#[test]
fn good_boot_preserves_live_controls_and_all_six_districts() {
    let scratch = Scratch::new("city-live-stream");
    let mut app = playtest_stream(&scratch);
    run(&mut app, 2);
    assert!(awaited(app.world()));
    assert!(!app.world_mut().run_system_cached(can_interact).unwrap());
    land(&mut app, 0..PARTS.len());
    run(&mut app, 2);
    assert!(matches!(city(&app).phase, Phase::Warming(_)));
    assert!(!app.world().contains_resource::<HomeGame>());
    assert_eq!(activity(&app), (0, 0, 0));
    run(&mut app, 20);
    assert!(app.world_mut().run_system_cached(shows).unwrap());
    assert_eq!(deck_visibility(&mut app), Visibility::Hidden);
    assert_eq!(
        app.world().resource::<CameraBounds>().focus_alt_m,
        FocusAlt::TableGround
    );
    lift_the_cover(&mut app);
    assert!(activity(&app).0 > 0);
    assert_districts(&mut app, false);
    tap(&mut app, KeyCode::F2);
    assert_districts(&mut app, true);
    tap(&mut app, KeyCode::F2);
    assert_districts(&mut app, false);
    app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::Paused;
    assert!(!live_label_anchors(&mut app).is_empty());
    tap(&mut app, KeyCode::KeyL);
    assert!(live_label_anchors(&mut app).is_empty());
    assert_no_legacy_effects(app.world_mut());
    tap(&mut app, KeyCode::KeyL);
    assert!(!live_label_anchors(&mut app).is_empty());
    tap(&mut app, KeyCode::F3);
    assert!(app.world_mut().run_system_cached(shows).unwrap());
    tap(&mut app, KeyCode::KeyB);
    assert!(!app.world().resource::<ShelfTool>().0);
    tap(&mut app, KeyCode::F3);
    tap(&mut app, KeyCode::KeyB);
    assert!(app.world().resource::<ShelfTool>().0);
    let world = app.world_mut();
    assert_eq!(
        world
            .query_filtered::<&Visibility, With<PlotOutline>>()
            .iter(world)
            .filter(|visibility| **visibility != Visibility::Hidden)
            .count(),
        2
    );

    let writes = activity(&app).1;
    app.world_mut().write_message(AppExit::Success);
    app.update();
    assert!(activity(&app).1 > writes);
}

#[test]
fn live_clicks_on_the_case_and_vault_open_one_tender_after_preview() {
    use crate::home::{
        cards::TenderCard,
        input::test_view,
        layout::Place,
        pick::HomeSelection,
        scene::{CaseSpot, case_point, place_roof},
        tests::tender_open,
    };
    use crate::widgets::ui_fixtures::queue_button;
    use bevy::input::ButtonState;

    for target in ["case", "vault"] {
        let scratch = Scratch::new(&format!("city-click-{target}"));
        let mut app = playtest_stream(&scratch);
        land(&mut app, 0..PARTS.len());
        run(&mut app, 20);
        lift_the_cover(&mut app);
        {
            let mut game = app.world_mut().resource_mut::<HomeGame>();
            game.sim = tender_open();
            game.speed = HomeSpeed::Paused;
            game.outbox.clear();
        }
        app.update();
        tap(&mut app, KeyCode::F3);
        tap(&mut app, KeyCode::KeyL);
        tap(&mut app, KeyCode::F3);
        assert!(live_label_anchors(&mut app).is_empty());
        let window = test_view(&mut app);
        let world = app.world_mut();
        let mut cards = world.query_filtered::<(), With<TenderCard>>();
        assert_eq!(cards.iter(world).count(), 0);
        let table = &world.resource::<HomeLook>().table;
        let point = if target == "case" {
            case_point(table, CaseSpot::BenchHall) + Vec3::new(0., 18., 7.5)
        } else {
            place_roof(table, table.place_box(Place::Vault))
        };
        let (camera, eye) = world
            .query_filtered::<(&Camera, &GlobalTransform), With<Camera3d>>()
            .single(world)
            .unwrap();
        let pixel = camera.world_to_viewport(eye, point).unwrap();
        world
            .get_mut::<Window>(window)
            .unwrap()
            .set_physical_cursor_position(Some(pixel.as_dvec2()));
        for state in [ButtonState::Pressed, ButtonState::Released] {
            queue_button(&mut app, window, state);
            app.update();
        }
        app.update();
        assert_eq!(cards.iter(app.world()).count(), 1, "{target}");
        assert_eq!(
            *app.world().resource::<HomeSelection>(),
            HomeSelection::default()
        );
        assert_no_legacy_effects(app.world_mut());
    }
}

fn assert_districts(app: &mut App, shown: bool) {
    let world = app.world_mut();
    assert_no_legacy_effects(world);
    let blocks = world
        .query_filtered::<&Visibility, (With<SilhouetteView>, Without<LiveLabel>)>()
        .iter(world)
        .filter(|visibility| **visibility != Visibility::Hidden)
        .count();
    assert_eq!(blocks, if shown { 6 } else { 0 });
    let labels = world
        .query_filtered::<&WorldAnchor, (With<SilhouetteLabel>, Without<LiveLabel>)>()
        .iter(world)
        .count();
    assert_eq!(labels, 6);
}

#[test]
fn losing_a_part_during_warmup_blocks_rename_first_dawn_and_quit_save() {
    let scratch = Scratch::new("city-warm-loss");
    let save = scratch.0.join("month.ron");
    std::fs::write(&save, "damaged").unwrap();
    let mut app = live_stream(&scratch);
    land(&mut app, 0..PARTS.len());
    app.world().resource::<PipelineBacklog>().publish(1);
    run(&mut app, 20);
    assert!(matches!(city(&app).phase, Phase::Warming(_)));
    assert!(!app.world().contains_resource::<HomeGame>());
    card_with(&mut app, [0, 1]);
    app.update();
    quit_stopped(&mut app);
    assert_eq!(activity(&app), (0, 0, 0));
    assert_eq!(std::fs::read(&save).unwrap(), b"damaged");
    assert!(!save.with_extension("bad.ron").exists());
}

#[test]
fn f12_reports_manual_slot_writes_and_refuses_new_requests_on_city_loss() {
    use gt_save::{SaveTo, Slot};

    let scratch = Scratch::new("city-slot-loss");
    let mut app = live_stream(&scratch);
    land(&mut app, 0..PARTS.len());
    run(&mut app, 20);
    let slots = scratch.0.join("month-slots");
    let saved = Slot::Player(1);
    let refused = Slot::Player(2);
    let path = slots.join(saved.file_name());
    assert_eq!(activity(&app).1, 0);
    for _ in 0..2 {
        app.world_mut().write_message(SaveTo(saved));
    }
    app.update();
    let original = std::fs::read(&path).unwrap();
    assert!(!original.is_empty());
    let before = activity(&app);
    assert_eq!(before.1, 1, "gt_save writes each requested slot once");

    // Lose the city and quit before the slot window gets another Update.
    card_with(&mut app, [0, 1]);
    app.world_mut().write_message(SaveTo(saved));
    app.world_mut().write_message(SaveTo(refused));
    crate::tests::key(&mut app, KeyCode::F12, bevy::input::ButtonState::Pressed);
    app.update();
    assert!(matches!(app.should_exit(), Some(AppExit::Success)));
    assert_eq!(city(&app).reported_totals, Some(before));
    assert_eq!(activity(&app), before);
    assert_eq!(std::fs::read(path).unwrap(), original);
    assert!(!slots.join(refused.file_name()).exists());
    assert!(!scratch.0.join("month.ron").exists());
}

#[test]
fn city_loss_cancels_a_dispatched_write_before_f12_reports() {
    let scratch = Scratch::new("city-dispatched-loss");
    let mut app = live_stream(&scratch);
    land(&mut app, 0..PARTS.len());
    run(&mut app, 20);
    let job = app.world().resource::<HomeGame>().save_job();
    std::fs::write(&job.path, "previous save").unwrap();
    let before = activity(&app);
    let mut writer = app.world_mut().resource_mut::<SaveWriter>();
    writer.dispatch_after(job.clone(), std::future::pending());
    writer.submit(job.clone());

    card_with(&mut app, [0, 1]);
    app.update();
    let mut writer = app.world_mut().resource_mut::<SaveWriter>();
    assert!(writer.idle());
    writer.submit(job.clone());
    assert!(writer.idle());
    assert!(writer.flush(job.clone()).is_err());
    quit_stopped(&mut app);
    assert_eq!(activity(&app), before);
    assert_eq!(std::fs::read(&job.path).unwrap(), b"previous save");
}

#[test]
fn late_loss_stops_the_month_and_cannot_flush_a_queued_save() {
    let scratch = Scratch::new("city-live-loss");
    let save = scratch.0.join("month.ron");
    std::fs::write(&save, "damaged").unwrap();
    let mut app = live_stream(&scratch);
    assert_eq!(activity(&app), (0, 0, 0));
    land(&mut app, 0..PARTS.len());
    run(&mut app, 20);
    let before = activity(&app);
    assert!(before.0 > 0);
    assert_eq!(before.2, 1);
    let game = app.world().resource::<HomeGame>();
    let hash = game.sim.state_hash();
    let job = game.save_job();
    app.world_mut().resource_mut::<SaveWriter>().submit(job);
    card_with(&mut app, [0, 1]);
    app.update();
    assert_no_legacy_effects(app.world_mut());
    assert!(live_label_anchors(&mut app).is_empty());
    card_with(&mut app, 0..PARTS.len());
    run(&mut app, 5);
    assert!(!app.world_mut().run_system_cached(can_interact).unwrap());
    assert!(
        app.world()
            .resource::<HomeLook>()
            .table
            .street_grid
            .is_some()
    );
    assert_eq!(app.world().resource::<HomeGame>().sim.state_hash(), hash);
    quit_stopped(&mut app);
    assert_eq!(activity(&app), before);
}

#[test]
fn the_cover_waits_for_the_last_shader_even_after_minutes_of_compilation() {
    let scratch = Scratch::new("city-slow-shaders");
    let mut app = landed_city(&scratch);
    app.world().resource::<PipelineBacklog>().publish(2);
    run_watched(&mut app, frames_in(125.0));
    assert_eq!(city(&app).loading_step(), Some(LoadingStep::Shaders(2)));
    assert!(matches!(city(&app).phase, Phase::Warming(_)));
    assert!(awaited(app.world()));
    assert_eq!(placed(&mut app).len(), PARTS.len());
    app.world().resource::<PipelineBacklog>().publish(0);
    run_watched(&mut app, 2 * QUIET_FRAMES);
    assert!(city(&app).shows());
    assert_eq!(city(&app).loading_step(), Some(LoadingStep::FirstFrame));
}

/// As behind a dark screen, where a window that waits for it gets one picture a second.
#[test]
fn a_city_that_gets_a_picture_a_second_is_not_given_up_while_its_parts_still_arrive() {
    let scratch = Scratch::new("city-dark-screen");
    let mut app = streaming_app(&scratch, HomeMode::RockCity, PLENTY);
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs(1)));
    land(&mut app, 0..PARTS.len() - 1);

    run_watched(&mut app, 650);
    assert_eq!(
        city(&app).loading_step(),
        Some(LoadingStep::CityParts(PARTS.len() - 1, PARTS.len()))
    );
    assert!(
        matches!(city(&app).phase, Phase::Streaming),
        "{:?}",
        city(&app).failure
    );

    land(&mut app, PARTS.len() - 1..PARTS.len());
    run_watched(&mut app, 2 * QUIET_FRAMES);
    assert!(
        matches!(city(&app).phase, Phase::Shown),
        "{:?}",
        city(&app).failure
    );
}

#[test]
fn a_slow_upload_completes_after_the_playtest_diagnostic() {
    let scratch = Scratch::new("city-slow-part");
    let mut app = streaming_app(&scratch, HomeMode::RockCity, PLENTY);
    app.add_systems(Update, report_stalled_load.after(CityUpdate));
    land(&mut app, 0..PARTS.len() - 1);
    run_watched(&mut app, frames_in(65.0));
    assert!(matches!(city(&app).phase, Phase::Streaming));
    assert!(city(&app).failure.is_none());
    land(&mut app, PARTS.len() - 1..PARTS.len());
    run_watched(&mut app, 2 * QUIET_FRAMES);
    assert!(city(&app).shows());
}

#[test]
fn a_shown_city_preserves_its_change_tick_until_a_part_is_lost() {
    let scratch = Scratch::new("city-quiet");
    let mut app = shown_city(&scratch);
    let written = |app: &App| app.world().resource_ref::<NewCity>().last_changed();
    let settled = written(&app);
    for _ in 0..3 {
        app.update();
        assert_eq!(written(&app), settled);
    }
    card_with(&mut app, 0..PARTS.len() - 1);
    app.update();
    assert_ne!(written(&app), settled);
    assert!(matches!(city(&app).phase, Phase::Failed));
}

#[test]
fn a_computer_that_slept_while_the_city_loaded_does_not_fail_it() {
    let scratch = Scratch::new("city-slept");
    let mut app = streaming_app(&scratch, HomeMode::RockCity, PLENTY);
    land(&mut app, 0..PARTS.len() - 1);
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs(
        3_600,
    )));

    // Bevy's first frame has no length.
    run_watched(&mut app, 2);

    assert!(
        matches!(city(&app).phase, Phase::Streaming),
        "{:?}",
        city(&app).failure
    );
}

#[test]
fn a_residency_failure_does_not_blame_the_installation() {
    let problem = CityProblem::Incomplete {
        missing: 1,
        first: "armillary.glb".to_owned(),
    };
    assert!(problem.to_string().contains("armillary.glb"));
    assert!(problem.to_string().contains("passed validation"));
    assert!(!problem.to_string().contains("missing"));
    assert!(problem.advice().contains("graphics memory"));
    assert!(!problem.advice().contains("Restore"));
}

#[test]
fn a_failed_city_leaves_no_part_in_the_scene() {
    let scratch = Scratch::new("city-failed");
    let mut app = shown_city(&scratch);
    assert_eq!(placed(&mut app).len(), PARTS.len());
    app.world_mut()
        .resource_mut::<NewCity>()
        .fail(&CityProblem::NoParts, None);
    run(&mut app, 2);
    assert!(placed(&mut app).is_empty());
    assert_eq!(root_visibility(&mut app), Some(Visibility::Hidden));
    assert!(!city(&app).shows());
}

#[test]
fn losing_the_whole_city_reports_every_part_after_startup() {
    let scratch = Scratch::new("city-lost-all");
    let mut app = shown_city(&scratch);
    card_with(&mut app, []);
    app.update();
    let failure = city(&app).failure.as_deref().unwrap();
    assert!(
        failure.contains(&format!("Unloaded parts: {},", PARTS.len())),
        "{failure}"
    );
    assert!(failure.contains("modules/detail/island.glb"), "{failure}");
}

#[test]
fn a_lost_part_is_terminal_even_if_it_returns() {
    let scratch = Scratch::new("city-lost-part");
    let mut app = shown_city(&scratch);
    card_with(&mut app, [0, 1]);
    run_watched(&mut app, 1);
    assert_eq!(root_visibility(&mut app), Some(Visibility::Hidden));
    card_with(&mut app, 0..PARTS.len());
    run_watched(&mut app, 12);
    assert!(matches!(city(&app).phase, Phase::Failed));
    assert!(placed(&mut app).is_empty());
}

#[test]
fn the_return_from_battle_is_covered_until_the_new_city_stands_again() {
    let scratch = Scratch::new("city-return");
    let mut app = shown_city(&scratch);

    app.world_mut().run_system_cached(hide_root).unwrap();
    assert_eq!(root_visibility(&mut app), Some(Visibility::Hidden));
    assert_eq!(placed(&mut app).len(), PARTS.len());
    app.world_mut().run_system_cached(warm_on_return).unwrap();

    app.update();
    assert!(
        !city(&app).shows(),
        "the return sends the city back through its warm-up"
    );
    assert_return_frame_is_covered(&mut app, 0);
    for frame in 1..12 {
        app.update();
        assert_return_frame_is_covered(&mut app, frame);
    }
    assert!(city(&app).shows());
    assert_eq!(placed(&mut app).len(), PARTS.len());
}

/// A model beside the city's parts, as the greenhouse is.
const HOUSE: &str = "greenhouse://level-1.glb";

#[test]
fn a_house_that_never_arrives_does_not_keep_the_city_from_returning() {
    let scratch = Scratch::new("city-return-slow-house");
    let mut app = shown_city(&scratch);
    let mut models = app.world_mut().resource_mut::<StreamedModels>();
    models.want(HOUSE, 1.0);
    assert_eq!(models.plan(0.0).load, [HOUSE]);
    assert!(!models.settled(), "the house is on its way for good");
    app.world_mut().run_system_cached(hide_root).unwrap();
    app.world_mut().run_system_cached(warm_on_return).unwrap();

    run(&mut app, 12);

    assert!(city(&app).shows());
}

fn assert_return_frame_is_covered(app: &mut App, frame: usize) {
    assert_no_half_city(app, &format!("return frame {frame}"));
    assert_eq!(
        covers(app),
        1,
        "return frame {frame}: without the cover the old city, or nothing, is in sight"
    );
}

const GIB: u64 = 1 << 30;
/// What all but the parts holds in the made-up driver readings.
const REST_OF_GAME_BYTES: u64 = 4 * GIB;
const ROOMY_BUDGET_BYTES: u64 = 6 * GIB;
/// The driver gives the game no more than the rest of it holds already.
const CRAMPED_BUDGET_BYTES: u64 = REST_OF_GAME_BYTES;

/// The made-up city streaming under `gt_stream`'s own plugin, which plans each frame and unloads
/// what its plan drops. Every part is on the card, no frame has run, and the city's systems run
/// in Home only, as in the game.
fn landed_under_gt_stream(scratch: &Scratch, state: AppState) -> App {
    write_city(&scratch.0);
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin, AssetPlugin::default()))
        .init_asset::<Mesh>()
        .init_asset::<Image>()
        .init_asset::<Gltf>()
        .init_asset::<GltfMesh>()
        .init_asset::<GltfMaterial>()
        .init_asset::<WorldAsset>()
        .insert_state(state)
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            100,
        )))
        .insert_resource(HomeMode::RockCity)
        .insert_resource(HomeLook {
            table: builtin_table(),
            text: HomeText::builtin().unwrap(),
        });
    install_streaming(&mut app);
    let mut new_city = NewCity::fixture(Ok(scratch.0.clone()));
    new_city.start_streaming(
        files::check_fixture(&scratch.0).unwrap(),
        &mut app.world_mut().resource_mut::<StreamedModels>(),
    );
    app.insert_resource(new_city);
    add_visit_systems(&mut app);
    add_streaming_systems(&mut app, in_state(AppState::Home));
    land(&mut app, 0..PARTS.len());
    app
}

fn shown_under_gt_stream(scratch: &Scratch) -> App {
    let mut app = landed_under_gt_stream(scratch, AppState::Home);
    run(&mut app, 10);
    assert!(matches!(city(&app).phase, Phase::Shown));
    app
}

fn read_driver(app: &mut App, budget: u64) {
    let mut models = app.world_mut().resource_mut::<StreamedModels>();
    let reading = VramReading {
        budget,
        usage: REST_OF_GAME_BYTES + models.resident_bytes(),
        card: 8 * GIB,
    };
    assert!(
        models.apply_reading(reading, None, 0.0),
        "no part is uploading"
    );
}

/// A reading that leaves the parts their room, then one after another program took it.
fn take_the_room_away(app: &mut App) {
    read_driver(app, ROOMY_BUDGET_BYTES);
    app.update();
    read_driver(app, CRAMPED_BUDGET_BYTES);
    let models = app.world().resource::<StreamedModels>();
    assert!(
        models.budget() < models.resident_bytes(),
        "the parts are over the budget"
    );
}

/// Runs a frame for each part, as `gt_stream` drops at most one a frame.
fn assert_no_part_leaves(app: &mut App) {
    for _ in 0..PARTS.len() {
        app.update();
        let models = app.world().resource::<StreamedModels>();
        for part in &city(app).parts {
            assert!(
                models.scene(part.path).is_some(),
                "{} left the card",
                part.path
            );
        }
    }
}

/// When `gt_stream` last took each part as showing, which it does only for a wanted one.
fn parts_last_shown(app: &App) -> Vec<Option<f32>> {
    let models = app.world().resource::<StreamedModels>();
    city(app)
        .parts
        .iter()
        .map(|part| models.last_shown(part.path))
        .collect()
}

#[test]
fn a_shown_city_keeps_every_part_when_the_drivers_budget_falls() {
    let scratch = Scratch::new("city-budget-falls");
    let mut app = shown_under_gt_stream(&scratch);

    take_the_room_away(&mut app);

    assert_no_part_leaves(&mut app);
    assert!(
        matches!(city(&app).phase, Phase::Shown),
        "{:?}",
        city(&app).failure
    );
    assert_eq!(root_visibility(&mut app), Some(Visibility::Visible));
}

#[test]
fn a_falling_budget_takes_the_greenhouse_and_no_part_of_the_city() {
    let scratch = Scratch::new("city-budget-house");
    let mut app = shown_under_gt_stream(&scratch);
    greenhouse::stand_in::ask_for(&mut app, HOUSE);
    app.world_mut()
        .resource_mut::<StreamedModels>()
        .insert_resident(HOUSE, Handle::default());
    let stands = |app: &App| {
        let models = app.world().resource::<StreamedModels>();
        models.scene(HOUSE).is_some()
    };

    take_the_room_away(&mut app);
    assert!(stands(&app), "it stands while there is room");

    assert_no_part_leaves(&mut app);
    assert!(!stands(&app), "it made way");
}

#[test]
fn a_battle_keeps_every_part_of_the_hidden_city_on_the_card() {
    let scratch = Scratch::new("city-budget-battle");
    let mut app = shown_under_gt_stream(&scratch);
    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(AppState::Match);
    app.update();
    assert_eq!(root_visibility(&mut app), Some(Visibility::Hidden));

    take_the_room_away(&mut app);

    assert_no_part_leaves(&mut app);
}

#[test]
fn nothing_of_the_city_is_wanted_before_it_draws() {
    let scratch = Scratch::new("city-unwanted-before");
    let mut app = landed_under_gt_stream(&scratch, AppState::Menu);

    run(&mut app, 3);

    assert!(matches!(city(&app).phase, Phase::Streaming));
    assert_eq!(parts_last_shown(&app), [None; PARTS.len()]);
}

#[test]
fn nothing_of_a_failed_city_is_wanted() {
    let scratch = Scratch::new("city-unwanted-failed");
    let mut app = shown_under_gt_stream(&scratch);
    app.world_mut()
        .resource_mut::<NewCity>()
        .fail(&CityProblem::NoParts, None);
    let at_failure = parts_last_shown(&app);
    assert!(at_failure.iter().all(Option::is_some), "{at_failure:?}");

    run(&mut app, 3);

    assert_eq!(parts_last_shown(&app), at_failure);
}

/// A made-up flow file for releases with water.
const FLOW_BYTES: &[u8] = b"synthetic flowing water";

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(bytes))
}

fn leaked(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

/// The made-up city in `folder` as a pinned release, with this flowing water or none.
fn fixture_release(
    folder: &std::path::Path,
    water: Option<FilePin<'static>>,
) -> &'static ArtPins<'static> {
    let pin = |file: &str| leaked(sha256_hex(&std::fs::read(folder.join(file)).unwrap()));
    Box::leak(Box::new(ArtPins {
        register: files::fixtures::register_file(),
        placement_pin: pin(files::fixtures::placement_file()),
        register_pin: pin(files::fixtures::register_file()),
        water,
    }))
}

/// Writes `bytes` as the release's flow file and returns the pin that admits them.
fn write_flow(folder: &std::path::Path, bytes: &[u8]) -> FilePin<'static> {
    let path = folder.join(files::FLOW_FILE);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
    FilePin {
        bytes: bytes.len() as u64,
        sha256: leaked(sha256_hex(bytes)),
    }
}

/// Release 2c4e6706 as first installed: its placement and register, which R28 must not stand for.
const ORIGINAL_PLACEMENT_PIN: &str =
    "2c4e6706d343469df3bad4ab0c9d7a13975ff149dc685dc1b8c2d437c17ea769";
const ORIGINAL_REGISTER_PIN: &str =
    "bad92f2e04ddd14297f9df86a89a2fbb1cbc66b3dba87a3307b58bdd33f3bf5c";
/// The retired R2: its folder, placement, register and floor, which R28 must not stand for.
const R2_FOLDER: &str = "release-2c4e6706-r2/city";
const R2_PLACEMENT_PIN: &str = "d94c2d6d8122a3856f77864c15296123ebcee3789df27d92d7aa1ead1e62ead5";
const R2_REGISTER_PIN: &str = "e702c2acafbfec8368ba5779d6fbba8eafdf8fdefd424f1c560d8a69b61547c4";
const R2_HEIGHTS_PIN: &str = "ff129580b7af35000ccf443c80b147217485c8c181c2b22d359df86f076b1ff1";
/// The retired R4: its folder, placement and register, which R28 must not stand for.
const R4_FOLDER: &str = "release-2c4e6706-r4/city";
const R4_PLACEMENT_PIN: &str = "39cf52c1ecdbd0d7b6d302bce959a3c22710d571a8360dfa07a2d647bb8d03ba";
const R4_REGISTER_PIN: &str = "bb2f567534c048076c867306490b11d9e34035496da32827a89adecd7515b3e5";
/// The retired R4a: its folder, placement and register, which R28 must not stand for.
const R4A_FOLDER: &str = "release-2c4e6706-r4a/city";
const R4A_PLACEMENT_PIN: &str = "570332a2bf35a6977ebafda80e20bffe6d781b092a0ddc552bee1c390c4945e8";
const R4A_REGISTER_PIN: &str = "5e4d2d2d42659350adda73b30cdd13985fb5cb11d9e69e7e1eeefb871fd4bd89";
/// The retired R4c: its folder, placement and register, which R28 must not stand for.
const R4C_FOLDER: &str = "release-2c4e6706-r4c/city";
const R4C_PLACEMENT_PIN: &str = "bd52a849b734eb834e257d91e16001b9d53f7e78b58cbd5aa8c68619558f34a0";
const R4C_REGISTER_PIN: &str = "6b7ab0691c753ffe42cfaa6b901d1d343d2e007c5d989161d2573f4f44d385a9";
/// R5a with PNG maps, which was never installed: the compressed release was made from it.
const PNG_R5A_FOLDER: &str = "release-2c4e6706-r5a/city";
const PNG_R5A_PLACEMENT_PIN: &str =
    "87b57db5045dfed44f1235a110bafbaaf9a1a84b8430d5e85c922caafb7b8e7d";
const PNG_R5A_REGISTER_PIN: &str =
    "9248e69106fae890d707aa3bf85dacc1aa34c998a8c7ce2a26d989b0a5d04278";
/// The retired compressed R5a: its folder, placement, register and floor, which R28 must
/// not stand for.
const R5A_FOLDER: &str = "release-2c4e6706-r5a-ktx2/city";
const R5A_PLACEMENT_PIN: &str = "1b0a6fd28387acfb3407fe59e23da8cb84992f964e7296939c0f2b21233a10b2";
const R5A_REGISTER_PIN: &str = "967480e4d7cd3b0e023f610271daee8842cba972917b62b1dc2d245dc4cab97e";
const R5A_HEIGHTS_PIN: &str = "fb6d055cd8e64945fa4adea05795f1af537df6482478ff75cd94be83b814edd4";
/// R6 with PNG maps, which was never installed: the compressed release was made from it.
const PNG_R6_FOLDER: &str = "release-2c4e6706-r6-look02/city";
const PNG_R6_PLACEMENT_PIN: &str =
    "6d2260a17b9cd658e6e3048bbdcb24f5e112581d0af76385c05a616d7a3f8a22";
const PNG_R6_REGISTER_PIN: &str =
    "9636d8e6ecc7ea27768aed84bc17b3377e1f7be5476b85b41d37011dc7dde263";
/// The retired compressed R6: its folder, placement and register, which R28 must not stand for.
/// Its table and floor are R7's.
const R6_FOLDER: &str = "release-2c4e6706-r6-look02-ktx2/city";
const R6_PLACEMENT_PIN: &str = "ae0aecafed401cb86076dab64110be49a673330498b01e96058a9359b08582ef";
const R6_REGISTER_PIN: &str = "ff1b21985ef2ead356ba27dfb3a7a7b43918a8ca72c231d5dcd6bde743cb165a";
/// R7 with PNG maps, which was never installed: the compressed release was made from it.
const PNG_R7_FOLDER: &str = "release-2c4e6706-r7-map38/city";
const PNG_R7_PLACEMENT_PIN: &str =
    "3e734966c4b358c8c625a31d54700f96e151a6799b96a94418766ab89a03a08a";
const PNG_R7_REGISTER_PIN: &str =
    "e7f2064961c3fbb9eca3b57de7ea28606c9475abb2b3f754fb99dfc30861279a";
/// The retired compressed R7: its folder, placement, register, table and floor, which R28 must
/// not stand for.
const R7_FOLDER: &str = "release-2c4e6706-r7-map38-ktx2/city";
const R7_PLACEMENT_PIN: &str = "0528dcd3ffba0f56ab3bc39a53f77ca4e8194c222784a74c70aa10f02d6dd5cf";
const R7_REGISTER_PIN: &str = "6fde3a20981fd43d621655ecca280d5c02483d11b51a9d55e5801418c7f11bb9";
const R7_TABLE_PIN: &str = "b6e6d0708ee27ce3ade7e1797c5ca1ce24679986a63ad95e7b64cf9478d8c620";
const R7_HEIGHTS_PIN: &str = "2f2b9d769af5281ca03a279cafc0e9b18abcc7b7be727865bd11c66f421bdc1e";
/// The retired R8b: its folder, placement and register, which R28 must not stand for. Its floor
/// is R12's too.
const R8B_FOLDER: &str = "release-2c4e6706-r8b/city";
const R8B_PLACEMENT_PIN: &str = "c02f06cb59eef6eb316870d3d43ac1e4df0040402b75871677a7c487747276f2";
const R8B_REGISTER_PIN: &str = "1897f39a470192e59a3c69fb91b1ee9c5e355cb9d58e07860ed2326a4a5b31d1";
/// The retired R8e1: its folder, placement and register, which R28 must not stand for.
/// Its table is R8's, its floor is R12's too.
const R8E1_FOLDER: &str = "release-2c4e6706-r8e1/city";
const R8E1_PLACEMENT_PIN: &str = "c714d59311f9904ce129e258aa8880fb45ec448de0ba62c9597bc4f941da3588";
const R8E1_REGISTER_PIN: &str = "1557caca2d2294f56873bbd959e3703ce6924d3e709faeb0eeff3f9bedad18b1";
const R8E1_TABLE_PIN: &str = "04133c4f2913c152eff6ff476f61bd1b856bbfb63e0ba5cec01d76a12944c95f";
/// The retired R9: its folder, placement and register, which R28 must not stand for.
/// Its floor is R12's too, its table R10's.
const R9_FOLDER: &str = "release-2c4e6706-r9/city";
const R9_PLACEMENT_PIN: &str = "1568e6132b3dc9c7ca262664b122c164e4d45f6d910e87c0b40724fc5bf6505c";
const R9_REGISTER_PIN: &str = "66916b813f8c5b7dc93dc28ae6058d133eeabb7713a844786614653788b7279c";
/// The retired R10: its folder, placement, register and table, which R28 must not stand
/// for. Its floor is R12's too.
const R10_FOLDER: &str = "release-2c4e6706-r10/city";
const R10_PLACEMENT_PIN: &str = "32b2bc2bbbdeac680dd4b5d2399851604abf190e02bdfe08a2ee8ba807b80244";
const R10_REGISTER_PIN: &str = "e06948a85fa4eed3404a6fbe8a2407154a1a8913e667b0a78b846a0ae73a0b2c";
const R10_TABLE_PIN: &str = "5a5a67acad06560eed893ff22d9055d8636226c9c66f99828a5afdb870accecf";
/// The retired R11: its folder, placement, register and table, which R28 must not stand for.
const R11_FOLDER: &str = "release-2c4e6706-r11/city";
const R11_PLACEMENT_PIN: &str = "e842dfea72461a79a60d1987a3f71b30e27078f7590301acb0a2a74083d82a76";
const R11_REGISTER_PIN: &str = "58259e1f71a13ccfcbd79d6441222b4de651d4f17bc1b70eb9c93f172713596d";
const R11_TABLE_PIN: &str = "edbefa09214dc6404f61066fc49d3fb6ff1218a3838d04d973f63b2c5b3f7093";
/// The retired R12: its folder, placement, register, table and floor, which R28 must not
/// stand for.
const R12_FOLDER: &str = "release-2c4e6706-r12/city";
const R12_PLACEMENT_PIN: &str = "2ddffaf5b7d5622f618cc5a8de895d5dd84c6b1b83f970927764550da6dfb58f";
const R12_REGISTER_PIN: &str = "c79c30cd0059b09fac82ad29bc3a68d64383753a103cd636d7ae91ff28fd5574";
const R12_TABLE_PIN: &str = "b34d25700c6b61998acc76740dbf7d24b231f8ea67093bab2f2e4aa8de76a7d7";
const R12_HEIGHTS_PIN: &str = "9c9e82f7c53e113a714d51e49fbf792aacc246042755d293ee56c1644c67f6a6";
/// The retired R13: its folder, placement and register, which R28 must not stand for. Its
/// table and its floor are R14's too.
const R13_FOLDER: &str = "release-2c4e6706-r13/city";
const R13_PLACEMENT_PIN: &str = "6767b514b0f911a577ad8b64e292eda30517df8eae641ab8833bb1f9cbb0c8d7";
const R13_REGISTER_PIN: &str = "a69647834b5f120469ddbeba3e98e13e5587c2b3b177765116f574178cb77688";
/// The retired R14: its folder, placement, register, table and floor, which R28 must
/// not stand for.
const R14_FOLDER: &str = "release-2c4e6706-r14/city";
const R14_PLACEMENT_PIN: &str = "abbba6c4edac0e3d047bb4a723ea7718fcd64d475baf90563d402bbdc0411982";
const R14_REGISTER_PIN: &str = "b994f420f8e92c81b491363e75a734ab6b92763507ddf179a1f498bdedfc13af";
const R14_TABLE_PIN: &str = "12d42bb0973037bfc7cd36e38992b8f95764d15b4c00902d02aa21c58f375c8e";
const R14_HEIGHTS_PIN: &str = "a8aae30a7ffe93e0dc62ffb1762c27553bb768e36e95e90908c02319d52db2d4";
/// The retired R15: its folder, placement, register and table, which R28 must not stand
/// for. Its floor is R28's too.
const R15_FOLDER: &str = "release-2c4e6706-r15/city";
const R15_PLACEMENT_PIN: &str = "98ba97d08562ca00d6f54e13b75a45a40d55b4f3e6d35a55c45ec36902f9d86b";
const R15_REGISTER_PIN: &str = "846152c77932200723952d24f967a217e552ca415d90c05481a683bbf60feb2d";
const R15_TABLE_PIN: &str = "92126047f679ac0e66c9449788f7c781b4aa9a48a799c1509ea47d778589b757";
/// R16 and R17 share one city. They have separate folders but the same placement and
/// register, which R28 must not stand for. Their table is R19's, their floor R28's too.
const R16_FOLDER: &str = "release-2c4e6706-r16/city";
const R17_FOLDER: &str = "release-2c4e6706-r17/city";
const R17_PLACEMENT_PIN: &str = "9733c3b40be8c97a024b117cfb9abc085f1f418feafa85c081adaaac8a5b0a37";
const R17_REGISTER_PIN: &str = "ec5ec2df74d5a3366fe3867ca5ff78abc0864f18f6bfad7a2914e94d36f9b49e";
/// R18 still has all three benches in their old places.
const R18_FOLDER: &str = "release-2c4e6706-r18/city";
const R18_PLACEMENT_PIN: &str = "e4798785513c79ecaab0973da43e277476b32ac92e36ce0dcd8cbdb432f55b07";
const R18_REGISTER_PIN: &str = "e4b73514a2ec725744404a4aa3d68a8d28d82555cdf24b8760db604977cf916b";
/// R19 still has the raised earth strips and the gaps beside the paving. Its table is R16's.
const R19_FOLDER: &str = "release-2c4e6706-r19/city";
const R19_PLACEMENT_PIN: &str = "0778d6dd290ae7324a820a7185ab9b9119e7ffd39bb402dd78e07f83d6b6151d";
const R19_REGISTER_PIN: &str = "c8391349f24f9f24fd63895288662d56a102c4ed2b77e7c6938d60b1f49bd671";
const R19_TABLE_PIN: &str = "0ac6644ec17bbbbcc9c5dad8d52f27be147bf1074150749c85225aea20271266";

/// R20 and R21 have the same street heights and table, with different garden banks.
const R20_FOLDER: &str = "release-2c4e6706-r20/city";
const R20_PLACEMENT_PIN: &str = "0ba6cd59ae928d66b78e27742fd852b23423d7e2e3e4ca7c380f0f07c191b216";
const R20_REGISTER_PIN: &str = "295595e9ad786af38b9006a486cff70b2e4db3455d9a2fab7d670474f51fea5d";

/// R21 has no stair to door 021 and the old lower bound for RC31.
const R21_FOLDER: &str = "release-2c4e6706-r21/city";
const R21_TABLE_PIN: &str = "4ec54850855f86dfe85df7fb6cca5eebda8b77e2f30f5df94bae77ffc213ae00";
const R21_PLACEMENT_PIN: &str = "57d79ef4906533fd6368dc6cc11c43a279e6252f247f7eccd64da7872e037935";
const R21_REGISTER_PIN: &str = "22126d8095d7edaf3aa9ef9b3efe6941277e9c7891dcb698fc461b9d0f75bebe";

/// R22 still has the ridge at the west lodge and the opening beyond the stair.
const R22_FOLDER: &str = "release-2c4e6706-r22/city";
const R22_TABLE_PIN: &str = "486995b8a0c71f65a785959658bb5c1cc6db53bd6f027c18b7819c79d1a3d21b";
const R22_PLACEMENT_PIN: &str = "5bd49d16bbe8a54a0f3c3c89bfc736a5cf819949065c11908dafa84c9edb7256";
const R22_REGISTER_PIN: &str = "2cb0d013003c26a3116dee3942c12c01c61bb5b6e401553dec6db9fa08e5d1c4";

/// R23 has the same street map but lacks the west pond repair.
const R23_FOLDER: &str = "release-2c4e6706-r23/city";
const R23_PLACEMENT_PIN: &str = "4cb18374120809ead153cbb8b9c7d8590d0650f11de57facd80376795a94c4a6";
const R23_REGISTER_PIN: &str = "d0162e4269efbd52615d12c037cbb053f43d9a460e82ee0536490f757aecaefb";

/// R24 has the pond repair but lacks the opening doors and entry passages.
const R24_TABLE_PIN: &str = "b17fd01695219f5f2a306d5052dfd7d2e43697237f00d4fedf395853e7aa91ee";
const R24_FOLDER: &str = "release-2c4e6706-r24/city";
const R24_PLACEMENT_PIN: &str = "3cd2a73670d721d4d12231923270c370d296cf4d727c42db685d9c4432ca5b30";
const R24_REGISTER_PIN: &str = "1bcf7b9d3f3f05c160990f17606d44a28b660323e8daa5d5dfaff08b560dd5fc";

/// R25 has the opening doors but the low old bars on the side flights. Its table is R26's too.
const R25_FOLDER: &str = "release-2c4e6706-r25/city";
const R25_PLACEMENT_PIN: &str = "5f6d2a2e19fe66abaf0f2065787698f59072fa6be76fc835ac8ee274ab5bd1a5";
const R25_REGISTER_PIN: &str = "0a130e25e71e7e6d2b2a03a2dce4dda26901640b8a103707d5bf34069181a3f6";

/// R26 has the railing one real metre over the steps but none of the six later benches, and its
/// lantern towers are closed.
const R26_FOLDER: &str = "release-2c4e6706-r26/city";
const R26_TABLE_PIN: &str = "370ab89f4e6a77f80e65ed9bd6b81823dfb557a422c836c0b2685739cc594eb0";
const R26_PLACEMENT_PIN: &str = "45578b8d1631abca9e6f0928715434b24fc81c441c2242ea489136cdc4fa40db";
const R26_REGISTER_PIN: &str = "4db11c652b3011e6fded57be1432eee719696af11a98eadccaccd75d92a04c72";

/// R27 lets sky and water show through the walls inside the lantern towers. Its table is
/// R28's too.
const R27_FOLDER: &str = "release-2c4e6706-r27/city";
const R27_PLACEMENT_PIN: &str = "7f6835d982c391cda785b2d49c0e94a815bb91726f7e5bfcc4fbfe36661816ea";
const R27_REGISTER_PIN: &str = "a5199a6169748e80da9974b88105e4c99140f177c2d38822939240f84480e7be";

#[test]
fn the_installed_release_is_compressed_r28_in_its_own_folder_with_one_flow_pin() {
    assert_eq!(INSTALLED.folder_in_data, "release-2c4e6706-r28/city");
    assert_eq!(INSTALLED.art.register, "release-2c4e6706/parts.json");
    assert_eq!(
        INSTALLED.art.placement_pin,
        "e5d731cda8dfb542b1aca4b915b3b2b5adb6be5b458c88729a79d6fd21c988ad"
    );
    assert_eq!(
        INSTALLED.art.register_pin,
        "b86004561800a8bf5724386ad824cf4857dc29b68daffe5c89184ac7cb0db0e0"
    );
    assert_eq!(
        INSTALLED.table_pin, "b7ed8b36a357cd8e61919cf8dfb7f7fe5c18997f6d47b19f21cd040cccb63897",
        "R28 keeps R27's table, which gives the two lantern towers room for their terraces"
    );
    assert_eq!(
        INSTALLED.heights_pin, "1b5e3fdea936c623485240fb6973a595d76c8be1ae92638020a0d7191307c30b",
        "R15's own floor: the ponds are no street"
    );
    let water = INSTALLED
        .art
        .water
        .expect("the RC-09 v2 city declares its flowing water");
    assert_eq!(
        (water.bytes, water.sha256),
        (
            3_572_996,
            "b53ec23f5cddd928287531b49105078986f0e50498c590264f275a09912cbd58"
        ),
        "R28 keeps R7's water"
    );
    assert!(
        NewCity::fixture(Err(CityProblem::NoDataFolder))
            .art
            .water
            .is_none(),
        "the made-up city of the tests has no water"
    );
    assert!(NewCity::awaiting().art.water.is_none());
}

#[test]
fn compressed_r28_never_stands_for_the_original_its_png_source_a_retired_release_or_the_control() {
    assert_ne!(INSTALLED.folder_in_data, "release-2c4e6706/city");
    assert_ne!(INSTALLED.art.placement_pin, ORIGINAL_PLACEMENT_PIN);
    assert_ne!(INSTALLED.art.register_pin, ORIGINAL_REGISTER_PIN);
    assert_ne!(INSTALLED.folder_in_data, R2_FOLDER);
    assert_ne!(INSTALLED.art.placement_pin, R2_PLACEMENT_PIN);
    assert_ne!(INSTALLED.art.register_pin, R2_REGISTER_PIN);
    assert_ne!(INSTALLED.heights_pin, R2_HEIGHTS_PIN);
    assert_ne!(INSTALLED.folder_in_data, R4_FOLDER);
    assert_ne!(INSTALLED.art.placement_pin, R4_PLACEMENT_PIN);
    assert_ne!(INSTALLED.art.register_pin, R4_REGISTER_PIN);
    assert_ne!(INSTALLED.folder_in_data, R4A_FOLDER);
    assert_ne!(INSTALLED.art.placement_pin, R4A_PLACEMENT_PIN);
    assert_ne!(INSTALLED.art.register_pin, R4A_REGISTER_PIN);
    assert_ne!(INSTALLED.folder_in_data, R4C_FOLDER);
    assert_ne!(INSTALLED.art.placement_pin, R4C_PLACEMENT_PIN);
    assert_ne!(INSTALLED.art.register_pin, R4C_REGISTER_PIN);
    assert_ne!(INSTALLED.folder_in_data, PNG_R5A_FOLDER);
    assert_ne!(INSTALLED.art.placement_pin, PNG_R5A_PLACEMENT_PIN);
    assert_ne!(INSTALLED.art.register_pin, PNG_R5A_REGISTER_PIN);
    assert_ne!(INSTALLED.folder_in_data, R5A_FOLDER);
    assert_ne!(INSTALLED.art.placement_pin, R5A_PLACEMENT_PIN);
    assert_ne!(INSTALLED.art.register_pin, R5A_REGISTER_PIN);
    assert_ne!(INSTALLED.heights_pin, R5A_HEIGHTS_PIN);
    assert_ne!(INSTALLED.folder_in_data, PNG_R6_FOLDER);
    assert_ne!(INSTALLED.art.placement_pin, PNG_R6_PLACEMENT_PIN);
    assert_ne!(INSTALLED.art.register_pin, PNG_R6_REGISTER_PIN);
    assert_ne!(INSTALLED.folder_in_data, R6_FOLDER);
    assert_ne!(INSTALLED.art.placement_pin, R6_PLACEMENT_PIN);
    assert_ne!(INSTALLED.art.register_pin, R6_REGISTER_PIN);
    assert_ne!(INSTALLED.folder_in_data, PNG_R7_FOLDER);
    assert_ne!(INSTALLED.art.placement_pin, PNG_R7_PLACEMENT_PIN);
    assert_ne!(INSTALLED.art.register_pin, PNG_R7_REGISTER_PIN);
    assert_ne!(INSTALLED.folder_in_data, R7_FOLDER);
    assert_ne!(INSTALLED.art.placement_pin, R7_PLACEMENT_PIN);
    assert_ne!(INSTALLED.art.register_pin, R7_REGISTER_PIN);
    assert_ne!(INSTALLED.table_pin, R7_TABLE_PIN);
    assert_ne!(INSTALLED.heights_pin, R7_HEIGHTS_PIN);
    assert_ne!(INSTALLED.folder_in_data, R8B_FOLDER);
    assert_ne!(INSTALLED.art.placement_pin, R8B_PLACEMENT_PIN);
    assert_ne!(INSTALLED.art.register_pin, R8B_REGISTER_PIN);
    assert_ne!(INSTALLED.folder_in_data, R8E1_FOLDER);
    assert_ne!(INSTALLED.art.placement_pin, R8E1_PLACEMENT_PIN);
    assert_ne!(INSTALLED.art.register_pin, R8E1_REGISTER_PIN);
    assert_ne!(INSTALLED.table_pin, R8E1_TABLE_PIN);
    assert_ne!(INSTALLED.folder_in_data, R9_FOLDER);
    assert_ne!(INSTALLED.art.placement_pin, R9_PLACEMENT_PIN);
    assert_ne!(INSTALLED.art.register_pin, R9_REGISTER_PIN);
    assert_ne!(INSTALLED.folder_in_data, R10_FOLDER);
    assert_ne!(INSTALLED.art.placement_pin, R10_PLACEMENT_PIN);
    assert_ne!(INSTALLED.art.register_pin, R10_REGISTER_PIN);
    assert_ne!(INSTALLED.table_pin, R10_TABLE_PIN);
    assert_ne!(INSTALLED.folder_in_data, R11_FOLDER);
    assert_ne!(INSTALLED.art.placement_pin, R11_PLACEMENT_PIN);
    assert_ne!(INSTALLED.art.register_pin, R11_REGISTER_PIN);
    assert_ne!(INSTALLED.table_pin, R11_TABLE_PIN);
    assert_ne!(INSTALLED.folder_in_data, R12_FOLDER);
    assert_ne!(INSTALLED.art.placement_pin, R12_PLACEMENT_PIN);
    assert_ne!(INSTALLED.art.register_pin, R12_REGISTER_PIN);
    assert_ne!(INSTALLED.table_pin, R12_TABLE_PIN);
    assert_ne!(INSTALLED.heights_pin, R12_HEIGHTS_PIN);
    assert_ne!(INSTALLED.folder_in_data, R13_FOLDER);
    assert_ne!(INSTALLED.art.placement_pin, R13_PLACEMENT_PIN);
    assert_ne!(INSTALLED.art.register_pin, R13_REGISTER_PIN);
    assert_ne!(INSTALLED.folder_in_data, R14_FOLDER);
    assert_ne!(INSTALLED.art.placement_pin, R14_PLACEMENT_PIN);
    assert_ne!(INSTALLED.art.register_pin, R14_REGISTER_PIN);
    assert_ne!(INSTALLED.table_pin, R14_TABLE_PIN);
    assert_ne!(INSTALLED.heights_pin, R14_HEIGHTS_PIN);
    assert_ne!(INSTALLED.folder_in_data, R15_FOLDER);
    assert_ne!(INSTALLED.art.placement_pin, R15_PLACEMENT_PIN);
    assert_ne!(INSTALLED.art.register_pin, R15_REGISTER_PIN);
    assert_ne!(INSTALLED.table_pin, R15_TABLE_PIN);
    assert_ne!(INSTALLED.folder_in_data, R16_FOLDER);
    assert_ne!(INSTALLED.folder_in_data, R17_FOLDER);
    assert_ne!(INSTALLED.art.placement_pin, R17_PLACEMENT_PIN);
    assert_ne!(INSTALLED.art.register_pin, R17_REGISTER_PIN);
    assert_ne!(INSTALLED.folder_in_data, R18_FOLDER);
    assert_ne!(INSTALLED.art.placement_pin, R18_PLACEMENT_PIN);
    assert_ne!(INSTALLED.art.register_pin, R18_REGISTER_PIN);
    assert_ne!(INSTALLED.folder_in_data, R19_FOLDER);
    assert_ne!(INSTALLED.art.placement_pin, R19_PLACEMENT_PIN);
    assert_ne!(INSTALLED.art.register_pin, R19_REGISTER_PIN);
    assert_ne!(INSTALLED.table_pin, R19_TABLE_PIN);
    assert_ne!(INSTALLED.folder_in_data, R20_FOLDER);
    assert_ne!(INSTALLED.art.placement_pin, R20_PLACEMENT_PIN);
    assert_ne!(INSTALLED.art.register_pin, R20_REGISTER_PIN);
    assert_ne!(INSTALLED.folder_in_data, R21_FOLDER);
    assert_ne!(INSTALLED.art.placement_pin, R21_PLACEMENT_PIN);
    assert_ne!(INSTALLED.art.register_pin, R21_REGISTER_PIN);
    assert_ne!(INSTALLED.table_pin, R21_TABLE_PIN);
    assert_ne!(INSTALLED.folder_in_data, R22_FOLDER);
    assert_ne!(INSTALLED.art.placement_pin, R22_PLACEMENT_PIN);
    assert_ne!(INSTALLED.art.register_pin, R22_REGISTER_PIN);
    assert_ne!(INSTALLED.table_pin, R22_TABLE_PIN);
    assert_ne!(INSTALLED.folder_in_data, R23_FOLDER);
    assert_ne!(INSTALLED.art.placement_pin, R23_PLACEMENT_PIN);
    assert_ne!(INSTALLED.art.register_pin, R23_REGISTER_PIN);
    assert_ne!(INSTALLED.table_pin, R24_TABLE_PIN);
    assert_ne!(INSTALLED.folder_in_data, R24_FOLDER);
    assert_ne!(INSTALLED.art.placement_pin, R24_PLACEMENT_PIN);
    assert_ne!(INSTALLED.art.register_pin, R24_REGISTER_PIN);
    assert_ne!(INSTALLED.folder_in_data, R25_FOLDER);
    assert_ne!(INSTALLED.art.placement_pin, R25_PLACEMENT_PIN);
    assert_ne!(INSTALLED.art.register_pin, R25_REGISTER_PIN);
    assert_ne!(INSTALLED.folder_in_data, R26_FOLDER);
    assert_ne!(INSTALLED.art.placement_pin, R26_PLACEMENT_PIN);
    assert_ne!(INSTALLED.art.register_pin, R26_REGISTER_PIN);
    assert_ne!(INSTALLED.table_pin, R26_TABLE_PIN);
    assert_ne!(INSTALLED.folder_in_data, R27_FOLDER);
    assert_ne!(INSTALLED.art.placement_pin, R27_PLACEMENT_PIN);
    assert_ne!(INSTALLED.art.register_pin, R27_REGISTER_PIN);
    assert_ne!(
        INSTALLED.art.placement_pin,
        "51e4bd7815ca056a58159a32fd597850a29e6a9fdc678ca3416ee07ce239ff32"
    );
    assert!(
        !INSTALLED.folder_in_data.starts_with("city"),
        "never the retired aetherfall/city folder"
    );
}

#[test]
fn a_release_without_water_never_reads_a_flow_file() {
    let scratch = Scratch::new("city-no-water-pin");
    write_city(&scratch.0);
    let release = fixture_release(&scratch.0, None);
    let expected = files::check_fixture(&scratch.0).unwrap();
    assert_eq!(
        files::check_release(&scratch.0, release),
        Ok(expected.clone())
    );
    let flow = scratch.0.join(files::FLOW_FILE);
    std::fs::create_dir_all(flow.parent().unwrap()).unwrap();
    std::fs::write(flow, b"not the water").unwrap();
    assert_eq!(
        files::check_release(&scratch.0, release),
        Ok(expected),
        "a stray flow file beside a release without water is never read"
    );
}

#[test]
fn a_water_pin_checks_the_flow_file_like_a_part() {
    let scratch = Scratch::new("city-water-pin");
    write_city(&scratch.0);
    let pin = write_flow(&scratch.0, FLOW_BYTES);
    let expected = files::check_fixture(&scratch.0).unwrap();
    let check = |water| files::check_release(&scratch.0, fixture_release(&scratch.0, Some(water)));
    assert_eq!(check(pin), Ok(expected));

    let changed = |what| CityProblem::ChangedFile {
        path: files::FLOW_FILE.into(),
        what,
    };
    let wrong_size = FilePin {
        bytes: pin.bytes + 1,
        ..pin
    };
    assert_eq!(check(wrong_size), Err(changed("size")));
    let wrong_digest = FilePin {
        sha256: leaked(sha256_hex(b"other water")),
        ..pin
    };
    assert_eq!(check(wrong_digest), Err(changed("checksum")));
    assert!(
        changed("checksum").to_string().contains(files::FLOW_FILE),
        "the refusal names the file"
    );
    std::fs::remove_file(scratch.0.join(files::FLOW_FILE)).unwrap();
    assert_eq!(
        check(pin),
        Err(CityProblem::MissingFile(files::FLOW_FILE.into()))
    );
}

/// `streaming_app` with an asset server over the made-up city and the flowing water wired by
/// the plugin's own `add_city_flow`.
fn flow_app(scratch: &Scratch, mut city: NewCity) -> App {
    let checked = files::check_fixture(&scratch.0).unwrap();
    let folder = scratch.0.clone();
    let mut app = App::new();
    app.register_asset_source(
        SOURCE,
        AssetSourceBuilder::new(move || Box::new(FileAssetReader::new(&folder))),
    );
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<bevy::world_serialization::WorldAsset>()
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            100,
        )))
        .insert_resource(HomeMode::RockCity)
        .insert_resource(HomeLook {
            table: builtin_table(),
            text: HomeText::builtin().unwrap(),
        })
        .insert_resource(PipelineBacklog::default())
        .insert_resource(StreamedModels::new(PLENTY));
    city.start_streaming(
        checked,
        &mut app.world_mut().resource_mut::<StreamedModels>(),
    );
    app.insert_resource(city);
    add_streaming_systems(&mut app, || true);
    crate::AetherfallPlugin::add_city_flow(&mut app);
    app
}

fn flow_roots(app: &mut App) -> Vec<(Entity, Transform, Option<AssetPath<'static>>)> {
    let world = app.world_mut();
    world
        .query_filtered::<(&ChildOf, &Transform, &WorldAssetRoot), With<FlowWater>>()
        .iter(world)
        .map(|(parent, at, scene)| (parent.parent(), *at, scene.0.path().cloned()))
        .collect()
}

#[test]
fn a_release_without_water_requests_no_flow_file_and_spawns_no_flow() {
    let scratch = Scratch::new("city-dry-no-flow");
    write_city(&scratch.0);
    let mut app = flow_app(&scratch, NewCity::fixture(Ok(scratch.0.clone())));
    land(&mut app, 0..PARTS.len());
    run(&mut app, 12);
    assert!(city(&app).shows());
    assert_eq!(city(&app).flow_scene(), None);
    assert!(!app.world().contains_resource::<CityFlow>());
    assert!(flow_roots(&mut app).is_empty());
    let server = app.world().resource::<AssetServer>();
    for file in [files::FLOW_FILE, files::FLOW_SCENE] {
        assert_eq!(server.get_path_id(city_asset(file)), None, "{file}");
    }
}

#[test]
fn a_release_with_water_spawns_one_flow_under_the_city_root() {
    let scratch = Scratch::new("city-flow");
    write_city(&scratch.0);
    let pin = write_flow(&scratch.0, FLOW_BYTES);
    let release = fixture_release(&scratch.0, Some(pin));
    let mut app = flow_app(
        &scratch,
        NewCity::new(Ok(scratch.0.clone())).with_release(release),
    );
    assert_eq!(
        city(&app).flow_scene(),
        Some(city_asset(files::FLOW_SCENE)),
        "the checked release asks for its water"
    );
    run(&mut app, 3);
    let world = app.world_mut();
    let root = world
        .query_filtered::<Entity, With<CityRoot>>()
        .single(world)
        .unwrap();
    let expected = [(
        root,
        Transform::IDENTITY,
        Some(city_asset(files::FLOW_SCENE)),
    )];
    assert_eq!(flow_roots(&mut app), expected);
    run(&mut app, 12);
    assert_eq!(flow_roots(&mut app), expected, "one flow, not one a frame");
}

/// A checked release with water whose flow is already requested as a scene that has not loaded:
/// its sheets stand only once the test spawns them, as the scene's instance would.
fn water_release_app(scratch: &Scratch) -> App {
    write_city(&scratch.0);
    let release = fixture_release(&scratch.0, Some(write_flow(&scratch.0, FLOW_BYTES)));
    let mut app = flow_app(
        scratch,
        NewCity::new(Ok(scratch.0.clone())).with_release(release),
    );
    let world = app.world_mut();
    let scene = world
        .resource::<Assets<bevy::world_serialization::WorldAsset>>()
        .reserve_handle();
    let flow = CityFlow::of_scene(scene, &mut world.resource_mut::<Assets<FlowMaterial>>());
    world.insert_resource(flow);
    app
}

/// The flow scene's two sheets under the flow root, with the standard material glTF gives them.
fn spawn_flow_sheets(app: &mut App) -> [Entity; 2] {
    let world = app.world_mut();
    let root = world
        .query_filtered::<Entity, With<FlowWater>>()
        .single(world)
        .expect("the flow root stands under the city root");
    ["RC22 | West", "RC22 | East"].map(|name| {
        world
            .spawn((
                ChildOf(root),
                Name::new(name),
                Mesh3d::default(),
                MeshMaterial3d(Handle::<StandardMaterial>::default()),
            ))
            .id()
    })
}

#[test]
fn a_release_with_water_is_shown_only_once_its_flow_is_bound_and_its_shaders_are_quiet() {
    let scratch = Scratch::new("city-flow-warm");
    let mut app = water_release_app(&scratch);
    land(&mut app, 0..PARTS.len());
    run(&mut app, 30);
    assert!(
        matches!(city(&app).phase, Phase::Warming(_)),
        "every part is warm, but the water has not come"
    );
    assert!(awaited(app.world()), "the cover is held for the water");

    let sheets = spawn_flow_sheets(&mut app);
    app.update();
    app.world().resource::<PipelineBacklog>().publish(2);
    run(&mut app, 10);
    for sheet in sheets {
        assert!(
            app.world()
                .entity(sheet)
                .contains::<MeshMaterial3d<FlowMaterial>>()
        );
    }
    assert!(
        matches!(city(&app).phase, Phase::Warming(_)),
        "the bound water's shaders compile under the cover, under the same warm-up rules"
    );

    app.world().resource::<PipelineBacklog>().publish(0);
    run(&mut app, 6);
    assert!(
        city(&app).shows(),
        "a bound flow and quiet shaders end the warm-up"
    );
    assert!(!awaited(app.world()));
}

#[test]
fn a_flow_that_cannot_load_fails_the_city_and_names_the_flow_file() {
    let scratch = Scratch::new("city-flow-unreadable");
    write_city(&scratch.0);
    let release = fixture_release(&scratch.0, Some(write_flow(&scratch.0, FLOW_BYTES)));
    let mut app = flow_app(
        &scratch,
        NewCity::new(Ok(scratch.0.clone())).with_release(release),
    );
    // Frames so short that the wait limit cannot be what ends the wait. The made-up flow file is
    // no glTF, and this app has no glTF loader, so the asset server reports the load failed.
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_micros(
        10,
    )));
    land(&mut app, 0..PARTS.len());
    let deadline = Instant::now() + Duration::from_secs(10);
    while !matches!(city(&app).phase, Phase::Failed) {
        assert!(
            Instant::now() < deadline,
            "the city still waits, {}, on a flow that cannot load",
            city(&app).phase.name()
        );
        app.update();
        std::thread::yield_now();
    }
    let failure = city(&app).failure.clone().expect("a failed city says why");
    assert!(
        failure.contains(&format!(
            "the city file {} cannot be read",
            files::FLOW_FILE
        )),
        "{failure}"
    );
    assert!(awaited(app.world()), "the cover stays over a failed city");
}

#[test]
fn a_wrong_flow_digest_fails_the_real_check_and_never_asks_for_the_flow() {
    let scratch = Scratch::new("city-flow-digest");
    write_city(&scratch.0);
    let pin = FilePin {
        sha256: leaked(sha256_hex(b"other water")),
        ..write_flow(&scratch.0, FLOW_BYTES)
    };
    let release = fixture_release(&scratch.0, Some(pin));
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(StreamedModels::new(PLENTY))
        .insert_resource(NewCity::new(Ok(scratch.0.clone())).with_release(release))
        .add_systems(Update, (begin_checking, finish_checking).chain());
    let deadline = Instant::now() + Duration::from_secs(10);
    while matches!(city(&app).phase, Phase::Idle | Phase::Checking { .. }) {
        assert!(Instant::now() < deadline, "the check did not end");
        assert_eq!(city(&app).flow_scene(), None, "{}", city(&app).phase.name());
        app.update();
        std::thread::yield_now();
    }
    assert!(matches!(city(&app).phase, Phase::Failed));
    let failure = city(&app).failure.as_ref().expect("a failed city says why");
    assert!(
        failure.contains(&format!(
            "the city file {} has a changed checksum",
            files::FLOW_FILE
        )),
        "{failure}"
    );
    assert_eq!(city(&app).flow_scene(), None, "failed");
}

/// The release with water, every part landed and both sheets bound: only the shader is left.
fn bound_water(scratch: &Scratch) -> App {
    let mut app = water_release_app(scratch);
    land(&mut app, 0..PARTS.len());
    run(&mut app, 3);
    spawn_flow_sheets(&mut app);
    run(&mut app, 2);
    app
}

/// What the render world's watch on the flow shader's pipelines says this frame.
fn report_flow_shader(app: &mut App, report: FlowShaderReport) {
    app.world().resource::<FlowShaderWatch>().publish(report);
}

fn assert_failed_naming_the_shader(app: &App, detail: &str) {
    assert!(
        matches!(city(app).phase, Phase::Failed),
        "still {}",
        city(app).phase.name()
    );
    let failure = city(app).failure.clone().expect("a failed city says why");
    assert!(
        failure.contains("the flowing water's shader shaders/city_flow.wesl failed"),
        "{failure}"
    );
    assert!(failure.contains(detail), "{failure}");
    assert!(awaited(app.world()), "the cover stays over a failed city");
}

#[test]
fn a_flow_shader_that_cannot_be_built_fails_the_city_and_names_the_shader() {
    let scratch = Scratch::new("city-flow-shader-failed");
    let mut app = bound_water(&scratch);
    assert!(matches!(city(&app).phase, Phase::Warming(_)));
    report_flow_shader(
        &mut app,
        FlowShaderReport::Failed("expected `;`, found `}`".into()),
    );
    run(&mut app, 2);
    assert_failed_naming_the_shader(&app, "expected `;`, found `}`");
}

#[test]
fn a_flow_shader_that_fails_after_the_city_shows_still_fails_the_city() {
    let scratch = Scratch::new("city-flow-shader-late");
    let mut app = bound_water(&scratch);
    run(&mut app, 8);
    assert!(
        city(&app).shows(),
        "bound water and quiet shaders show the city"
    );
    // A new view (the Night look, a resize) specialises a new pipeline of the same shader.
    report_flow_shader(
        &mut app,
        FlowShaderReport::Failed("could not create shader module".into()),
    );
    run(&mut app, 2);
    assert_failed_naming_the_shader(&app, "could not create shader module");
}

#[test]
fn a_pending_water_shader_is_not_a_compile_error_even_on_a_slow_machine() {
    let scratch = Scratch::new("city-flow-shader-import");
    let mut app = bound_water(&scratch);
    report_flow_shader(
        &mut app,
        FlowShaderReport::Retrying("Shader import not yet available.".into()),
    );
    run(&mut app, frames_in(65.0));
    assert!(matches!(city(&app).phase, Phase::Warming(_)));
    assert_eq!(city(&app).loading_step(), Some(LoadingStep::Water));
    report_flow_shader(&mut app, FlowShaderReport::Clear);
    run(&mut app, QUIET_FRAMES);
    assert!(city(&app).shows());
}

/// Frames in which a quiet city warms up and any hold of it takes effect.
const QUIET_FRAMES: usize = 10;

/// A launch whose parts are all on the card, its warm-up not yet begun.
fn landed_city(scratch: &Scratch) -> App {
    let mut app = streaming_app(scratch, HomeMode::RockCity, PLENTY);
    land(&mut app, 0..PARTS.len());
    app
}

/// Someone is, or is no longer, preparing their part of Home's first picture.
fn hold_the_first_picture(app: &mut App, held: bool) {
    app.insert_resource(FirstPictureHold(held));
}

/// A return from battle: Home's exit hides the city and its entry warms it again.
fn come_back(app: &mut App) {
    app.world_mut().run_system_cached(hide_root).unwrap();
    app.world_mut().run_system_cached(warm_on_return).unwrap();
}

fn assert_holding(app: &mut App) {
    assert!(
        matches!(city(app).phase, Phase::Holding),
        "{}",
        city(app).phase.name()
    );
    assert!(
        !city(app).shows() && awaited(app.world()),
        "the cover stays"
    );
    assert_eq!(covers(app), 1);
    assert_eq!(root_visibility(app), Some(Visibility::Visible));
}

/// Runs a warming city beside a warm-up of its own kind fed the same frames: the city must show
/// in the very frame that one settles, and go there straight from warming.
fn assert_shows_as_a_plain_warm_up_would(app: &mut App) {
    let rules = WarmUpRules::default();
    let mut plain = WarmUp::default();
    let busy = [
        false, false, true, true, false, false, false, false, false, false,
    ];
    for (frame, busy) in busy.into_iter().enumerate() {
        app.world()
            .resource::<PipelineBacklog>()
            .publish(usize::from(busy));
        app.update();
        plain.step(0.1, busy, rules);
        if plain.settled() >= rules.settle_s {
            assert!(matches!(city(app).phase, Phase::Shown), "frame {frame}");
            return;
        }
        assert!(
            matches!(city(app).phase, Phase::Warming(_)),
            "frame {frame}"
        );
        assert_eq!(covers(app), 1, "frame {frame}");
    }
    panic!("the city never showed");
}

#[test]
fn with_nobody_preparing_the_city_warms_and_shows_frame_for_frame_as_before() {
    let scratch = Scratch::new("city-first-picture-nobody");
    let mut app = landed_city(&scratch);
    run(&mut app, 2);
    assert!(matches!(city(&app).phase, Phase::Warming(_)));

    assert_shows_as_a_plain_warm_up_would(&mut app);
    lift_the_cover(&mut app);
    come_back(&mut app);
    assert_shows_as_a_plain_warm_up_would(&mut app);
}

#[test]
fn a_warming_city_waits_for_whoever_still_prepares_the_first_picture() {
    let scratch = Scratch::new("city-first-picture-launch");
    let mut app = landed_city(&scratch);
    hold_the_first_picture(&mut app, true);

    run(&mut app, QUIET_FRAMES);
    assert_holding(&mut app);

    hold_the_first_picture(&mut app, false);
    app.update();
    assert!(matches!(city(&app).phase, Phase::Shown));
    assert!(!awaited(app.world()), "the cover may lift");
}

#[test]
fn a_return_to_home_is_held_too() {
    let scratch = Scratch::new("city-first-picture-return");
    let mut app = shown_city(&scratch);
    hold_the_first_picture(&mut app, true);
    come_back(&mut app);

    run(&mut app, QUIET_FRAMES);
    assert_holding(&mut app);

    hold_the_first_picture(&mut app, false);
    app.update();
    assert!(matches!(city(&app).phase, Phase::Shown));
}

#[test]
fn a_city_shown_before_home_is_held_while_homes_loading_cover_stands() {
    let scratch = Scratch::new("city-first-picture-under-the-cover");
    let mut app = shown_city(&scratch);
    app.world_mut().commands().queue(HomeCover::raise);
    app.world_mut().flush();
    hold_the_first_picture(&mut app, true);

    app.update();
    assert_holding(&mut app);

    hold_the_first_picture(&mut app, false);
    app.update();
    assert!(matches!(city(&app).phase, Phase::Shown));
}

#[test]
fn a_city_shown_with_no_cover_is_left_alone() {
    let scratch = Scratch::new("city-first-picture-no-cover");
    let mut app = shown_city(&scratch);

    hold_the_first_picture(&mut app, true);
    run(&mut app, QUIET_FRAMES);

    assert!(matches!(city(&app).phase, Phase::Shown));
    assert_eq!(
        covers(&mut app),
        0,
        "no cover is raised over a running Home"
    );
}

/// The frames of a test that make up `seconds`.
fn frames_in(seconds: f32) -> usize {
    (seconds * 10.0) as usize
}

#[test]
fn a_hold_of_twenty_seconds_still_waits_for_its_owner() {
    let scratch = Scratch::new("city-first-picture-twenty-seconds");
    let mut app = landed_city(&scratch);
    hold_the_first_picture(&mut app, true);

    run_watched(&mut app, frames_in(20.0) + QUIET_FRAMES);
    assert_holding(&mut app);

    hold_the_first_picture(&mut app, false);
    app.update();
    assert!(matches!(city(&app).phase, Phase::Shown));
}

#[test]
fn the_time_the_warm_up_took_does_not_shorten_the_hold() {
    let scratch = Scratch::new("city-first-picture-slow-warm-up");
    let mut app = landed_city(&scratch);
    hold_the_first_picture(&mut app, true);
    app.world().resource::<PipelineBacklog>().publish(1);
    run_watched(&mut app, frames_in(20.0));
    assert!(matches!(city(&app).phase, Phase::Warming(_)));
    app.world().resource::<PipelineBacklog>().publish(0);

    run_watched(&mut app, frames_in(20.0));

    assert_holding(&mut app);
}

#[test]
fn long_frames_do_not_run_the_hold_out() {
    let scratch = Scratch::new("city-first-picture-long-frames");
    let mut app = landed_city(&scratch);
    hold_the_first_picture(&mut app, true);
    run(&mut app, QUIET_FRAMES);
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs(4)));

    run_watched(&mut app, QUIET_FRAMES);

    assert_holding(&mut app);
}

#[test]
fn a_slow_first_picture_waits_for_the_last_shader() {
    let scratch = Scratch::new("city-first-picture-slow");
    let mut app = landed_city(&scratch);
    hold_the_first_picture(&mut app, true);
    run(&mut app, QUIET_FRAMES);
    assert_holding(&mut app);
    app.world().resource::<PipelineBacklog>().publish(1);
    hold_the_first_picture(&mut app, false);
    run_watched(&mut app, frames_in(65.0));
    assert_holding(&mut app);
    app.world().resource::<PipelineBacklog>().publish(0);
    app.update();
    assert!(matches!(city(&app).phase, Phase::Shown));
    assert_eq!(placed(&mut app).len(), PARTS.len());
}

#[test]
fn a_part_lost_while_the_city_is_held_still_fails_it() {
    let scratch = Scratch::new("city-first-picture-loss");
    let mut app = landed_city(&scratch);
    hold_the_first_picture(&mut app, true);
    run(&mut app, QUIET_FRAMES);

    card_with(&mut app, [0, 1]);
    app.update();

    assert!(matches!(city(&app).phase, Phase::Failed));
}

#[test]
fn a_held_city_keeps_its_flowing_water() {
    let mut city = NewCity::new(Err(CityProblem::NoDataFolder));
    city.phase = Phase::Holding;
    assert!(city.flow_scene().is_some());
}

#[test]
fn what_the_city_carries_is_prepared_once_drawn_and_sampled_once_its_own_picture_is_complete() {
    let mut app = App::new();
    let cases = [
        (Phase::Streaming, false, false),
        (Phase::Warming(WarmUp::default()), true, false),
        (Phase::Holding, true, true),
        (Phase::Shown, true, true),
        (Phase::Failed, false, false),
    ];
    for (phase, is_drawn, is_complete) in cases {
        let name = phase.name();
        let mut city = NewCity::awaiting();
        city.phase = phase;
        app.insert_resource(city);
        let world = app.world_mut();
        assert_eq!(world.run_system_cached(drawn).unwrap(), is_drawn, "{name}");
        assert_eq!(
            world.run_system_cached(own_picture_complete).unwrap(),
            is_complete,
            "{name}"
        );
    }
}
