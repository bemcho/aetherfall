//! The gardens in the running game: the Settings row, the release check, the planted entities,
//! the wind's clock and when the gardens show.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use af_home::{
    data::HomeData,
    ids::BenchId,
    sim::{HomeSetup, HomeSim},
    time::HomeTick,
};
use bevy::{
    anti_alias::{smaa::Smaa, taa::TemporalAntiAliasing},
    asset::{RenderAssetUsages, UntypedAssetId},
    camera::{
        Hdr, RenderTargetInfo,
        primitives::Aabb,
        visibility::{NoAutoAabb, VisibilityRange},
    },
    ecs::{change_detection::Tick, message::MessageCursor, schedule::ScheduleBuildError},
    gltf::Gltf,
    input::ButtonState,
    light::{NotShadowCaster, TransmittedShadowReceiver},
    mesh::MeshTag,
    picking::{backend::HitData, hover::HoverMap, pointer::PointerId},
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    window::PrimaryWindow,
    world_serialization::WorldSerializationPlugin,
};
use gt_settings::{OpenSettings, SetGameValue, SetReduceMotion};

use super::{
    changing::change_in_time,
    far::FarGroup,
    layout::{self, Refusal, fixtures},
    planting::{GardenDecoration, PLANT_REFLECTANCE, ULTRA_SHADES_LEAF_BACKS},
    swap::{CloseLoad, GardenBytes},
    swap_tests::{
        REPLACED, SUPERSEDED, garden_root_shown, make_the_read_never_return,
        run_the_logging_schedules_on_this_thread, run_until,
    },
    tiers::{
        Finest, SizeClass, ViewLines, far_shape_range, gone_to_its_far_shape, projected_size,
        tier_ranges,
    },
    *,
};
use crate::{
    home::{
        HomeScene,
        art::{
            city::{CityModule, GARDENS_FOLDER, GardenReplacement, HiddenByGardens, ModuleDigest},
            water::ShaderReport,
        },
        districts::DistrictBlocks,
        driver::{ChosenMonth, HomeGame, HomeLook},
        hud_alerts::HomeAlerts,
        input::test_view,
        layout::Place,
        light::daylight_pm,
        live_home_app,
        pick::HomeSelection,
        tests::add_headless_visibility,
        text::HomeText,
    },
    tests::{Scratch, launch_app_with, logged_by, tap},
    ui_feedback::fixtures::ui_tap,
    widgets::ui_fixtures::queue_button,
};

/// The tabs of the game's Settings screen: Display, Audio, Graphics, Controls, then Game.
const SETTINGS_TAB_COUNT: usize = 5;
/// The city root's height in the tests: the city altitude the gardens hang under.
const CITY_ALTITUDE_M: f32 = 1_600.0;
/// How long a test waits for the release check or a load, which run off the main thread.
const CHECK_DEADLINE: Duration = Duration::from_secs(20);
/// Frames of the game's test clock that outlast the pipelines' quiet time.
const WARM_FRAMES: usize = 12;
/// The surface a test hands every species file, so a test can tell it was adopted.
pub(super) const TEST_SURFACE: Color = Color::srgb(0.2, 0.6, 0.3);
/// The cover the fixture's replaced `infill` must keep.
pub(super) const INFILL_COVER: &str = "east gallery hanging flowers";
/// The city modules the fixture release knows, each with the digest it was fitted to, and one it
/// leaves alone.
pub(super) const CITY_MODULES: [(&str, char); 5] = [
    ("garden-09-cypress", 'b'),
    ("planting", 'c'),
    ("grove-0-0", 'd'),
    ("infill", 'e'),
    ("island", 'f'),
];

/// Where the fixture's grove stands: away from the city root, as a city module does.
const GROVE_STANDS_AT: Vec3 = Vec3::new(-346.0, -20.0, -314.0);

/// Stands a city root with the fixture's modules in it, as the streamed city does.
pub(super) fn stand_the_city(app: &mut App) {
    let root = app
        .world_mut()
        .spawn((
            CityRoot,
            Transform::from_xyz(0.0, CITY_ALTITUDE_M, 0.0),
            Visibility::Visible,
        ))
        .id();
    for (name, digit) in CITY_MODULES {
        let stands_at = match name {
            "grove-0-0" => GROVE_STANDS_AT,
            _ => Vec3::ZERO,
        };
        app.world_mut().spawn((
            ChildOf(root),
            CityModule(name.to_owned()),
            ModuleDigest(digit.to_string().repeat(64)),
            Transform::from_translation(stands_at),
            Visibility::Inherited,
        ));
    }
}

/// The names of the modules the gardens hide, sorted.
pub(super) fn hidden_modules(app: &mut App) -> Vec<String> {
    let world = app.world_mut();
    let mut names: Vec<String> = world
        .query_filtered::<(&CityModule, &Visibility), With<HiddenByGardens>>()
        .iter(world)
        .inspect(|(_, visibility)| assert_eq!(**visibility, Visibility::Hidden))
        .map(|(module, _)| module.0.clone())
        .collect();
    names.sort();
    names
}

/// The names of the replacement modules that are shown, sorted.
pub(super) fn shown_replacements(app: &mut App) -> Vec<String> {
    let world = app.world_mut();
    let mut names: Vec<String> = world
        .query_filtered::<(&CityModule, &Visibility), With<GardenReplacement>>()
        .iter(world)
        .filter(|(_, visibility)| **visibility == Visibility::Inherited)
        .map(|(module, _)| module.0.clone())
        .collect();
    names.sort();
    names
}

/// A test's settings file with the given `game.*` lines.
fn write_settings(scratch: &Scratch, lines: &[(&str, &str)]) {
    let file: String = lines
        .iter()
        .map(|(key, value)| format!("game.{key} = {value}\n"))
        .collect();
    std::fs::write(scratch.0.join("settings.txt"), file).expect("a settings file");
}

/// The fixture release in the scratch folder, as the `gardens/` beside a city folder holds it.
fn fixture_release(scratch: &Scratch) -> PathBuf {
    let folder = scratch.0.join(GARDENS_FOLDER);
    fixtures::write_release(&folder);
    folder
}

/// The Rock City preview with the gardens read from `folder` and the given settings, under a
/// city root of its own (the tests have no city files).
fn gardens_app(scratch: &Scratch, folder: PathBuf, settings: &[(&str, &str)]) -> App {
    gardens_app_with(scratch, folder, settings, |_| {})
}

/// `gardens_app` with more added to the app before the game is.
fn gardens_app_with(
    scratch: &Scratch,
    folder: PathBuf,
    settings: &[(&str, &str)],
    prepare: impl FnOnce(&mut App),
) -> App {
    write_settings(scratch, settings);
    let mut app = launch_app_with(scratch, &["--rock-city"], |app| {
        app.add_plugins(WorldSerializationPlugin)
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .insert_resource(GardenFolder(Ok(folder)));
        run_the_logging_schedules_on_this_thread(app);
        prepare(app);
    });
    give_the_close_files_all_the_time(&mut app);
    app.update();
    stand_the_city(&mut app);
    app.update();
    app
}

/// The settings of a player who never chose a Gardens quality.
const NO_GARDENS_ROW: &[(&str, &str)] = &[("gfx_home_look", "off")];

/// Live Home with the gardens on High, to be read from `folder`.
fn live_app_reading(scratch: &Scratch, folder: PathBuf) -> App {
    let settings = [(GARDENS_SETTING, "high"), ("gfx_home_look", "off")];
    live_app_storing(scratch, folder, &settings)
}

/// Live Home with the given `game.*` lines stored beside Clouds off (today's sky, so that the
/// camera has no `Hdr` of the clouds), its gardens to be read from `folder`.
fn live_app_storing(scratch: &Scratch, folder: PathBuf, settings: &[(&str, &str)]) -> App {
    let todays_sky: &[(&str, &str)] = &[("clouds", "off")];
    write_settings(scratch, &[todays_sky, settings].concat());
    let mut app = live_home_app(scratch, |app| {
        app.add_plugins(WorldSerializationPlugin)
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .init_resource::<HoverMap>()
            .insert_resource(GardenFolder(Ok(folder)));
        run_the_logging_schedules_on_this_thread(app);
    });
    give_the_close_files_all_the_time(&mut app);
    app
}

/// A close file is checked on another thread in real time, while the test's frames pass in none:
/// no limit may run out meanwhile.
fn give_the_close_files_all_the_time(app: &mut App) {
    app.insert_resource(CloseWaitLimit(f32::INFINITY));
}

/// Live Home with the gardens on High, fitted into a made-up city.
fn live_gardens_app(scratch: &Scratch) -> App {
    live_gardens_app_on(scratch, fixture_release(scratch))
}

/// `live_gardens_app` on the release in `folder`.
fn live_gardens_app_on(scratch: &Scratch, folder: PathBuf) -> App {
    let mut app = live_app_reading(scratch, folder);
    stand_the_city(&mut app);
    app.update();
    settle_the_check(&mut app);
    dress_the_gardens(&mut app);
    app
}

/// `gardens_app` on the fixture release with the Gardens row set to `quality`, its files handed
/// over before the loads, which have no source here, can report.
fn planted_app(scratch: &Scratch, quality: &str) -> App {
    planted_app_with(scratch, quality, |_| {})
}

/// `planted_app` with more added to the app before the game is.
fn planted_app_with(scratch: &Scratch, quality: &str, prepare: impl FnOnce(&mut App)) -> App {
    let folder = fixture_release(scratch);
    let mut app = gardens_app_with(scratch, folder, &[(GARDENS_SETTING, quality)], prepare);
    settle_the_check(&mut app);
    dress_the_gardens(&mut app);
    app
}

/// Runs frames until the release check has answered.
fn settle_the_check(app: &mut App) {
    let deadline = Instant::now() + CHECK_DEADLINE;
    while matches!(
        app.world().resource::<GardenState>().release,
        ReleaseCheck::NotAsked | ReleaseCheck::Checking(_)
    ) {
        assert!(
            Instant::now() < deadline,
            "the release check never answered"
        );
        app.update();
    }
}

/// Hands every requested file over and warms the pipelines of what they draw.
fn dress_the_gardens(app: &mut App) {
    settle_the_close_checks(app);
    hand_over_the_files(app);
    warm_the_pipelines(app);
}

/// Runs frames until every close file being checked has answered. What has been asked for is
/// handed over before each frame, in which its failed load could report.
fn settle_the_close_checks(app: &mut App) {
    let deadline = Instant::now() + CHECK_DEADLINE;
    while !app.world().resource::<CloseLoad>().checks.is_empty() {
        assert!(Instant::now() < deadline, "a close check never answered");
        hand_over_the_files(app);
        app.update();
    }
}

/// The source-free fixtures hand over both labels before the loader runs.
fn supply_surface_handles(app: &mut App) {
    let server = app.world().resource::<AssetServer>().clone();
    for ((tier, name), plant) in &mut app.world_mut().resource_mut::<GardenSpecies>().0 {
        plant.surface.get_or_insert_with(|| {
            server.load(planting::species_asset(*tier, name).with_label(planting::surface_label()))
        });
    }
}

/// Hands every requested file over, as the glTF loader would: each species its mesh and
/// surface, each replacement a scene with the flowers it must keep.
fn hand_over_the_files(app: &mut App) {
    supply_surface_handles(app);
    let species: Vec<_> = app
        .world()
        .resource::<GardenSpecies>()
        .0
        .values()
        .map(|meshes| (meshes.mesh.id(), meshes.surface.as_ref().unwrap().id()))
        .collect();
    let scenes: Vec<_> = app
        .world()
        .resource::<GardenScenes>()
        .0
        .values()
        .map(Handle::id)
        .collect();
    let far: Vec<_> = app
        .world()
        .resource::<FarGreen>()
        .meshes()
        .map(Handle::id)
        .collect();
    for mesh in far {
        hand_over(app, mesh, || Mesh::from(Cuboid::default()));
    }
    for (mesh, surface) in species {
        hand_over(app, mesh, || Mesh::from(Cuboid::default()));
        hand_over(app, surface, || StandardMaterial::from_color(TEST_SURFACE));
    }
    for scene in scenes {
        hand_over(app, scene, || {
            let mut flowers = World::new();
            flowers.spawn(Name::new(INFILL_COVER));
            WorldAsset::new(flowers)
        });
    }
}

/// Runs the frames in which the samples warm and the gardens are then fitted.
fn warm_the_pipelines(app: &mut App) {
    for _ in 0..WARM_FRAMES {
        app.update();
    }
}

/// Stores the asset behind a requested handle, unless it is there already.
fn hand_over<A: Asset>(app: &mut App, id: AssetId<A>, asset: impl FnOnce() -> A) {
    let mut assets = app.world_mut().resource_mut::<Assets<A>>();
    if !assets.contains(id) {
        assets.insert(id, asset()).expect("a live handle");
    }
}

fn refusal_of(app: &App) -> Option<Refusal> {
    match &app.world().resource::<GardenState>().release {
        ReleaseCheck::Refused(error) => Some(error.refusal()),
        _ => None,
    }
}

pub(super) fn count<C: Component>(app: &mut App) -> usize {
    let world = app.world_mut();
    world.query_filtered::<(), With<C>>().iter(world).count()
}

fn row(app: &App) -> GardenChoice {
    app.world().resource::<GardenRow>().0
}

/// Sets the Gardens row and runs the frame that takes the message.
fn set_gardens(app: &mut App, choice: &str) {
    app.world_mut().write_message(SetGameValue {
        key: GARDENS_SETTING.into(),
        value: choice.into(),
    });
    app.update();
}

fn choose_gardens(app: &mut App, choice: &str) {
    set_gardens(app, choice);
    dress_the_chosen_gardens(app);
}

/// Hands over what a choice just made by `set_gardens` asked for, and fits it.
fn dress_the_chosen_gardens(app: &mut App) {
    // The files have no source here: they are handed over in the frame that asked for them, before
    // a failed load can report and refuse the gardens. That is the frame above by the systems'
    // order; the loop is a margin of one more.
    for _ in 0..2 {
        hand_over_the_files(app);
        app.update();
    }
    dress_the_gardens(app);
}

/// The mesh and material a planted mesh draws with.
type DrawHandles = (AssetId<Mesh>, AssetId<GardenMaterial>);

/// One planted mesh as a test reads it back.
struct PlantView {
    name: String,
    mesh: AssetId<Mesh>,
    material: AssetId<GardenMaterial>,
    range: VisibilityRange,
    chunk: Entity,
    transform: Transform,
    /// The back of its leaves takes the sun's shadows.
    shaded_behind: bool,
}

fn plants(app: &mut App) -> Vec<PlantView> {
    let world = app.world_mut();
    let mut views: Vec<PlantView> = world
        .query::<(
            &GardenDecoration,
            &Mesh3d,
            &MeshMaterial3d<GardenMaterial>,
            &VisibilityRange,
            &ChildOf,
            &Transform,
            Has<TransmittedShadowReceiver>,
        )>()
        .iter(world)
        .map(
            |(plant, mesh, material, range, parent, transform, shaded_behind)| PlantView {
                name: plant.0.clone(),
                mesh: mesh.id(),
                material: material.id(),
                range: range.clone(),
                chunk: parent.parent(),
                transform: *transform,
                shaded_behind,
            },
        )
        .collect();
    views.sort_by(|a, b| a.name.cmp(&b.name));
    views
}

/// The fixture plant and the tier a planted mesh's name (`<id> <tier>`) gives.
fn fixture_of(name: &str) -> ((&'static str, &'static str, f32, f32, f32, f32), Tier) {
    let (id, tier) = name.split_once(' ').expect("a name of `<id> <tier>`");
    let plant = fixtures::PLANTS
        .into_iter()
        .find(|plant| plant.0 == id)
        .unwrap_or_else(|| panic!("no fixture plant {id}"));
    let tier = Tier::ALL
        .into_iter()
        .find(|known| known.name() == tier)
        .unwrap_or_else(|| panic!("no tier {tier}"));
    (plant, tier)
}

fn describe(range: &VisibilityRange) -> String {
    format!(
        "{:?} .. {:?} (use_aabb: {})",
        range.start_margin, range.end_margin, range.use_aabb
    )
}

fn the_garden_material(app: &App, id: AssetId<GardenMaterial>) -> GardenMaterial {
    app.world()
        .resource::<Assets<GardenMaterial>>()
        .get(id)
        .expect("the species material")
        .clone()
}

/// The seconds the gardens' shared clock buffer was last given.
fn wind_seconds(app: &App) -> f32 {
    app.world().resource::<WindClock>().seconds
}

fn weather_seconds(app: &App) -> f32 {
    app.world().resource::<WeatherClock>().seconds()
}

/// Whether the last frame was noted as showing swaying plants.
fn sways(app: &App) -> bool {
    app.world().resource::<WindClock>().sways
}

/// Gardens at `choice`, dressed and settled. The weather's clock runs in Home without clouds.
fn gardens_under_a_running_clock(scratch: &Scratch, choice: &str) -> App {
    let folder = fixture_release(scratch);
    let mut app = gardens_app(scratch, folder, &[(GARDENS_SETTING, choice)]);
    settle_the_check(&mut app);
    dress_the_gardens(&mut app);
    app.update();
    app.update();
    app
}

fn root_visibility(app: &mut App) -> Visibility {
    let world = app.world_mut();
    *world
        .query_filtered::<&Visibility, With<GardenRoot>>()
        .single(world)
        .expect("one garden root")
}

fn show_the_city_as(app: &mut App, visibility: Visibility) {
    let world = app.world_mut();
    let city = world
        .query_filtered::<Entity, With<CityRoot>>()
        .single(world)
        .expect("one city root");
    world.entity_mut(city).insert(visibility);
    app.update();
}

fn has_text(app: &mut App, line: &str) -> bool {
    let world = app.world_mut();
    world
        .query::<&Text>()
        .iter(world)
        .any(|text| text.0 == line)
}

/// Opens Settings and taps the tabs until the row labelled `row_label` shows.
fn open_the_game_tab(app: &mut App, row_label: &str) {
    app.world_mut().write_message(OpenSettings);
    app.update();
    for _ in 0..=SETTINGS_TAB_COUNT {
        if has_text(app, row_label) {
            return;
        }
        ui_tap(app, KeyCode::Tab);
    }
    panic!("the Game tab never showed {row_label:?}");
}

/// Every text of the screen that shows `line`, in the order the screen lays them out.
fn screen_texts_around(app: &mut App, line: &str) -> Vec<String> {
    let world = app.world_mut();
    let mut root = world
        .query::<(Entity, &Text)>()
        .iter(world)
        .find_map(|(entity, text)| (text.0 == line).then_some(entity))
        .unwrap_or_else(|| panic!("the screen shows no {line:?}"));
    while let Some(parent) = world.get::<ChildOf>(root) {
        root = parent.parent();
    }
    let mut lines = Vec::new();
    collect_texts(world, root, &mut lines);
    lines
}

fn collect_texts(world: &World, entity: Entity, texts: &mut Vec<String>) {
    if let Some(text) = world.get::<Text>(entity) {
        texts.push(text.0.clone());
    }
    if let Some(children) = world.get::<Children>(entity) {
        for child in children.iter() {
            collect_texts(world, child, texts);
        }
    }
}

#[test]
fn the_gardens_row_offers_off_low_high_and_ultra_and_marks_the_default() {
    let text = HomeText::builtin().expect("the home text");
    let row = gardens_row(&text);
    assert_eq!(row.key, "gardens");
    assert_eq!(row.label, "Gardens");
    assert_eq!(row.default, "auto");
    let choices: Vec<(&str, &str)> = row
        .choices
        .iter()
        .map(|choice| (choice.value.as_str(), choice.label.as_str()))
        .collect();
    assert_eq!(
        choices,
        [
            ("auto", text.line("gardens.quality.auto")),
            ("off", text.line("gardens.quality.off")),
            ("low", text.line("gardens.quality.low")),
            ("high", text.line("gardens.quality.high")),
            ("ultra", text.line("gardens.quality.ultra")),
        ]
    );

    for (value, choice) in [
        (None, GardenChoice::DEFAULT),
        (Some("auto"), GardenChoice::DEFAULT),
        (Some("off"), GardenChoice::Off),
        (Some("low"), GardenChoice::Low),
        (Some("high"), GardenChoice::High),
        (Some("ultra"), GardenChoice::Ultra),
    ] {
        assert_eq!(
            GardenChoice::from_setting(value, GardenChoice::DEFAULT),
            Ok(choice),
            "{value:?}"
        );
    }
    assert_eq!(
        GardenChoice::from_setting(Some("lush"), GardenChoice::DEFAULT),
        Err(UnknownGardens("lush".into()))
    );
    assert_eq!(GardenChoice::Off.held_tiers(), &[] as &[Tier]);
    assert_eq!(GardenChoice::Low.held_tiers(), &[Tier::Distance]);
    assert_eq!(GardenChoice::High.held_tiers(), &Tier::EVERY_PLANT);
    assert_eq!(GardenChoice::Ultra.held_tiers(), &Tier::EVERY_FORM);
    assert_eq!(
        GardenChoice::Low.breeze(),
        0.0,
        "Low holds the plants still"
    );
    assert!(GardenChoice::High.breeze() > 0.0);
    assert_eq!(GardenChoice::Ultra.breeze(), GardenChoice::High.breeze());
}

#[test]
fn the_gardens_row_sits_after_clouds_and_before_apply() {
    let scratch = Scratch::new("gardens-row-order");
    let folder = scratch.0.join("no-gardens");
    let mut app = gardens_app(&scratch, folder, &[(GARDENS_SETTING, "off")]);
    let text = HomeText::builtin().expect("the home text");
    let gardens = text.line("gardens.quality_label").to_owned();
    let expected = [
        text.line("weather.clouds_label").to_owned(),
        gardens.clone(),
        text.line("news.sources_label").to_owned(),
        text.line("news.switch_label").to_owned(),
        "Apply".to_owned(),
        "Back".to_owned(),
    ];

    open_the_game_tab(&mut app, &gardens);
    let order: Vec<String> = screen_texts_around(&mut app, &gardens)
        .into_iter()
        .filter(|line| expected.contains(line))
        .collect();
    assert_eq!(order, expected);
}

#[test]
fn the_gardens_choice_persists_and_replants_at_the_new_quality() {
    let scratch = Scratch::new("gardens-persists");
    let mut app = planted_app(&scratch, "high");
    assert_eq!(plants(&mut app).len(), 2 * fixtures::PLANTS.len());

    choose_gardens(&mut app, "low");
    let file = std::fs::read_to_string(scratch.0.join("settings.txt")).unwrap();
    assert!(
        file.lines().any(|line| line.trim() == "game.gardens = low"),
        "{file}"
    );
    assert_eq!(row(&app), GardenChoice::Low);
    let low = plants(&mut app);
    assert_eq!(
        low.len(),
        fixtures::PLANTS.len(),
        "one distance mesh a plant"
    );
    assert!(low.iter().all(|plant| plant.name.ends_with(" distance")));

    choose_gardens(&mut app, "off");
    assert_eq!(
        count::<GardenRoot>(&mut app),
        0,
        "Off takes the gardens away"
    );
    assert_eq!(count::<GardenDecoration>(&mut app), 0);
}

#[test]
fn a_small_budget_changes_the_gardens_default_without_storing_a_choice() {
    let text = HomeText::builtin().expect("the home text");
    for (profile, expected) in [
        (StartupGraphics::Minimum, GardenChoice::High),
        (StartupGraphics::Compact, GardenChoice::Ultra),
        (StartupGraphics::Balanced, GardenChoice::Ultra),
        (StartupGraphics::High, GardenChoice::Ultra),
        (StartupGraphics::Full, GardenChoice::Ultra),
    ] {
        let scratch = Scratch::new("gardens-startup");
        let mut app = gardens_app_with(
            &scratch,
            scratch.0.join("no-gardens"),
            NO_GARDENS_ROW,
            |app| {
                app.insert_resource(profile);
            },
        );
        assert_eq!(row(&app), expected);
        assert_eq!(gardens_row(&text).default, "auto");
        let tips = app.world().resource::<OpeningLines>();
        let warning = matches!(profile, StartupGraphics::Minimum | StartupGraphics::Compact)
            .then(|| text.line("gardens.ultra_memory"));
        assert_eq!(tips.line_of(GARDENS_SETTING, "ultra"), warning);
        assert_eq!(tips.line_of(GARDENS_SETTING, "high"), None);
        assert_eq!(
            app.world()
                .resource::<Settings>()
                .game_value(GARDENS_SETTING),
            None
        );
        choose_gardens(&mut app, "off");
        assert_eq!(row(&app), GardenChoice::Off);
    }
}

#[test]
fn compact_auto_limits_only_the_default_and_can_be_reselected_after_ultra() {
    let scratch = Scratch::new("gardens-compact-auto");
    let folder = scratch.0.join(GARDENS_FOLDER);
    fixtures::write_two_close_release(&folder);
    let mut app = gardens_app_with(&scratch, folder, NO_GARDENS_ROW, |app| {
        app.insert_resource(StartupGraphics::Compact);
    });
    let mut shared_tree = None;
    for (setting, expected) in [
        (None, vec!["cypress"]),
        (Some("ultra"), vec!["cypress", "dandelion"]),
        (Some("auto"), vec!["cypress"]),
        (Some("high"), vec![]),
    ] {
        if let Some(value) = setting {
            set_gardens(&mut app, value);
        }
        settle_the_check(&mut app);
        dress_the_gardens(&mut app);
        assert!(garden_root_shown(&mut app), "{setting:?}");
        assert_eq!(close_meshes_held(&app), expected, "{setting:?}");
        assert_eq!(plants(&mut app).len(), 8 + 2 * expected.len());
        let tree = &app.world().resource::<GardenSpecies>().0[&(Tier::Detail, "cypress".into())];
        let handles = (tree.mesh.id(), tree.material.id());
        assert_eq!(*shared_tree.get_or_insert(handles), handles, "{setting:?}");
    }
}

#[test]
fn minimum_auto_keeps_detail_on_trees_and_uses_one_mesh_for_dandelions() {
    let scratch = Scratch::new("gardens-minimum-auto");
    let mut app = planted_app_with(&scratch, "auto", |app| {
        app.insert_resource(StartupGraphics::Minimum);
    });
    assert_eq!(plants(&mut app).len(), 6);
    let species = &app.world().resource::<GardenSpecies>().0;
    assert!(species.contains_key(&(Tier::Detail, "cypress".into())));
    assert!(!species.contains_key(&(Tier::Detail, "dandelion".into())));
    set_gardens(&mut app, "high");
    settle_the_check(&mut app);
    dress_the_gardens(&mut app);
    assert_eq!(plants(&mut app).len(), 8);
}

#[test]
fn reduced_auto_keeps_earth_but_never_draws_the_plants_baked_into_its_distance_mesh() {
    use StartupGraphics::*;
    let earth = "bed-earth-p2p0";
    for profile in [Minimum, Compact, Balanced, High, Full] {
        let scratch = Scratch::new("gardens-baked-crowns");
        let folder = fixture_release(&scratch);
        let layout = fixtures::layout().to_string().replace("dandelion", earth);
        fixtures::write(&folder, "garden-layout.json", layout.as_bytes());
        for tier in Tier::EVERY_PLANT {
            std::fs::rename(
                folder.join(species_file(tier, "dandelion")),
                folder.join(species_file(tier, earth)),
            )
            .unwrap();
        }
        fixtures::seal(&folder);
        let mut app = gardens_app_with(&scratch, folder, NO_GARDENS_ROW, |app| {
            app.insert_resource(profile);
        });
        settle_the_check(&mut app);
        dress_the_gardens(&mut app);
        let held = &app.world().resource::<GardenSpecies>().0;
        assert!(
            held.contains_key(&(Tier::Detail, earth.to_owned())),
            "{profile}"
        );
        assert_eq!(
            held.contains_key(&(Tier::Distance, earth.to_owned())),
            profile == Full
        );
        let drawn = plants(&mut app);
        for id in ["sky-1", "sky-3"] {
            assert!(drawn.iter().any(|p| p.name == format!("{id} detail")));
            assert_eq!(
                drawn.iter().any(|p| p.name == format!("{id} distance")),
                profile == Full
            );
        }
        set_gardens(&mut app, "low");
        settle_the_check(&mut app);
        dress_the_gardens(&mut app);
        assert!(plants(&mut app).iter().any(|p| p.name == "sky-1 distance"));
    }
}

#[test]
fn an_unknown_gardens_value_is_warned_once_and_is_the_default() {
    let scratch = Scratch::new("gardens-unknown");
    let folder = scratch.0.join("no-gardens");
    let log = logged_by(&scratch, || {
        let mut app = gardens_app(&scratch, folder, &[(GARDENS_SETTING, "lush")]);
        for _ in 0..3 {
            app.update();
        }
        assert_eq!(row(&app), GardenChoice::DEFAULT);
    });
    assert_eq!(log.matches("Gardens falls back to").count(), 1, "{log}");
}

#[test]
fn off_reads_loads_and_spawns_nothing() {
    let scratch = Scratch::new("gardens-off");
    let folder = fixture_release(&scratch);
    let mut app = gardens_app(&scratch, folder, &[(GARDENS_SETTING, "off")]);
    for _ in 0..5 {
        app.update();
    }
    assert_eq!(row(&app), GardenChoice::Off);
    assert!(matches!(
        app.world().resource::<GardenState>().release,
        ReleaseCheck::NotAsked
    ));
    assert!(app.world().resource::<GardenSpecies>().0.is_empty());
    assert_eq!(count::<GardenRoot>(&mut app), 0);
    assert_eq!(count::<GardenDecoration>(&mut app), 0);
}

#[test]
fn a_missing_folder_a_pin_mismatch_and_invalid_json_refuse_and_spawn_nothing() {
    type Spoil = fn(&Path);
    let cases: [(&str, Spoil, Refusal); 3] = [
        (
            "missing",
            |folder| std::fs::remove_dir_all(folder).expect("the folder goes"),
            Refusal::Missing,
        ),
        (
            "pin",
            |folder| fixtures::write(folder, "flowering.json", b"{\"keep\": []}"),
            Refusal::Pin,
        ),
        (
            "invalid",
            |folder| {
                fixtures::write(folder, "garden-layout.json", b"{ not json");
                fixtures::seal(folder);
            },
            Refusal::Invalid,
        ),
    ];
    for (name, spoil, refusal) in cases {
        let scratch = Scratch::new(&format!("gardens-refuse-{name}"));
        let folder = fixture_release(&scratch);
        spoil(&folder);
        let mut app = gardens_app(&scratch, folder, &[(GARDENS_SETTING, "high")]);
        settle_the_check(&mut app);
        for _ in 0..3 {
            app.update();
        }
        assert_eq!(refusal_of(&app), Some(refusal), "{name}");
        assert_eq!(count::<GardenRoot>(&mut app), 0, "{name}");
        assert_eq!(count::<GardenDecoration>(&mut app), 0, "{name}");
        assert_eq!(hidden_modules(&mut app), Vec::<String>::new(), "{name}");
        assert!(
            app.world().resource::<GardenSpecies>().0.is_empty(),
            "{name}: a refused release loads no species"
        );
    }
}

#[test]
fn every_instance_shares_one_mesh_and_material_per_species_and_tier() {
    let scratch = Scratch::new("gardens-shared");
    let mut app = planted_app(&scratch, "high");
    let planted = plants(&mut app);
    assert_eq!(planted.len(), 2 * fixtures::PLANTS.len());

    let mut handles: BTreeMap<(&str, Tier), BTreeSet<DrawHandles>> = BTreeMap::new();
    for plant in &planted {
        let ((_, species, ..), tier) = fixture_of(&plant.name);
        handles
            .entry((species, tier))
            .or_default()
            .insert((plant.mesh, plant.material));
    }
    assert_eq!(
        handles.len(),
        fixtures::SPECIES.len() * Tier::EVERY_PLANT.len()
    );
    for (key, shared) in &handles {
        assert_eq!(shared.len(), 1, "{key:?} draws with one mesh and material");
    }
    let distinct: BTreeSet<_> = handles.values().flatten().collect();
    assert_eq!(
        distinct.len(),
        handles.len(),
        "no two species share handles"
    );
}

/// Every planted mesh shows over the range `choice` gives its plant's size and tier in a picture
/// `lines` high, the plants of the species in `close` with a close mesh.
fn assert_the_plants_are_ranged(
    app: &mut App,
    choice: GardenChoice,
    lines: ViewLines,
    close: &[&str],
) {
    for plant in plants(app) {
        let ((_, species, _, _, height, radius), tier) = fixture_of(&plant.name);
        let finest = match species {
            _ if !close.contains(&species) => Finest::Detail,
            "cypress" => Finest::CloseOnlyNear,
            _ => Finest::Close,
        };
        let class = SizeClass::of(projected_size(radius, height));
        let mut ranges = tier_ranges(choice, lines, finest.into(), class);
        if finest == Finest::CloseOnlyNear {
            change_in_time(&mut ranges).expect("a change from the close mesh to the next");
        }
        let (_, expected) = ranges
            .into_iter()
            .find(|(known, _)| *known == tier)
            .unwrap_or_else(|| panic!("{choice:?}: {} draws no {tier:?}", plant.name));
        assert!(
            plant.range == expected,
            "{choice:?} {}: {} is not {}",
            plant.name,
            describe(&plant.range),
            describe(&expected)
        );
    }
}

#[test]
fn each_plant_shows_over_the_range_its_projected_size_gives_its_tier() {
    for (ranged_as, choice) in [
        (GardenChoice::High, "high"),
        (GardenChoice::High, "ultra"),
        (GardenChoice::Low, "low"),
    ] {
        let scratch = Scratch::new(&format!("gardens-ranges-{choice}"));
        let mut app = planted_app(&scratch, choice);
        assert_the_plants_are_ranged(&mut app, ranged_as, ViewLines::L720, &[]);
    }
}

/// Makes every 3D camera draw into a picture `height_px` high, and runs the frame that sees it.
fn draw_a_picture(app: &mut App, height_px: u32) {
    let world = app.world_mut();
    let mut cameras = world.query_filtered::<&mut Camera, With<Camera3d>>();
    for mut camera in cameras.iter_mut(world) {
        camera.computed.target_info = Some(RenderTargetInfo {
            physical_size: UVec2::new(height_px * 16 / 9, height_px),
            scale_factor: 1.0,
        });
    }
    app.update();
}

/// Each planted mesh, when its range was last written, and the range.
fn ranges_written(app: &mut App) -> Vec<(Entity, Tick, VisibilityRange)> {
    let world = app.world_mut();
    let planted: Vec<Entity> = world
        .query_filtered::<Entity, With<GardenDecoration>>()
        .iter(world)
        .collect();
    planted
        .into_iter()
        .map(|plant| {
            let entity = world.entity(plant);
            let ticks = entity
                .get_change_ticks::<VisibilityRange>()
                .expect("a range");
            let range = entity.get::<VisibilityRange>().expect("a range").clone();
            (plant, ticks.changed, range)
        })
        .collect()
}

/// Each chunk reaches as far from its middle as the farthest of its plants still draws.
fn assert_the_chunks_reach_their_plants(app: &mut App) {
    let mut farthest: BTreeMap<Entity, f32> = BTreeMap::new();
    for plant in plants(app) {
        let reach = farthest.entry(plant.chunk).or_default();
        *reach = reach.max(plant.transform.translation.length() + plant.range.end_margin.end);
    }
    for (chunk, reach) in farthest {
        let told = app
            .world()
            .get::<GardenChunk>(chunk)
            .expect("a chunk")
            .reach_m;
        assert!((told - reach).abs() < 1e-3, "{told} m, not {reach} m");
    }
}

#[test]
fn ultra_ranges_its_standing_plants_anew_when_the_picture_takes_another_step() {
    let scratch = Scratch::new("gardens-ultra-lines");
    let mut app = planted_app_on(&scratch, "ultra", fixtures::write_close_release);
    let close = [fixtures::CLOSE_SPECIES];
    draw_a_picture(&mut app, 720);
    assert_the_plants_are_ranged(&mut app, GardenChoice::Ultra, ViewLines::L720, &close);
    let small = ranges_written(&mut app);

    draw_a_picture(&mut app, 700);
    assert!(
        ranges_written(&mut app) == small,
        "a step that stays writes nothing"
    );

    for (height, lines) in [
        (1080, ViewLines::L1080),
        (1440, ViewLines::L1440),
        (2160, ViewLines::L2160),
    ] {
        draw_a_picture(&mut app, height);
        assert_the_plants_are_ranged(&mut app, GardenChoice::Ultra, lines, &close);
        assert_the_chunks_reach_their_plants(&mut app);
    }
    let large = ranges_written(&mut app);
    let planted = |ranges: &[(Entity, Tick, VisibilityRange)]| -> BTreeSet<Entity> {
        ranges.iter().map(|(plant, ..)| *plant).collect()
    };
    assert_eq!(planted(&large), planted(&small), "nothing is planted anew");
    assert!(large != small, "the ranges follow the lines of the picture");

    draw_a_picture(&mut app, 720);
    assert_the_plants_are_ranged(&mut app, GardenChoice::Ultra, ViewLines::L720, &close);
    assert_the_chunks_reach_their_plants(&mut app);
    assert_eq!(planted(&ranges_written(&mut app)), planted(&small));
}

/// A minimized window can report a picture of no size.
#[test]
fn a_picture_of_no_height_writes_no_range() {
    let scratch = Scratch::new("gardens-ultra-no-height");
    let mut app = planted_app_on(&scratch, "ultra", fixtures::write_close_release);
    draw_a_picture(&mut app, 2160);
    let large = ranges_written(&mut app);

    draw_a_picture(&mut app, 0);

    assert!(ranges_written(&mut app) == large, "written anew");
}

#[test]
fn high_and_low_keep_their_ranges_on_a_taller_picture() {
    for (ranged_as, choice) in [(GardenChoice::High, "high"), (GardenChoice::Low, "low")] {
        let scratch = Scratch::new(&format!("gardens-taller-{choice}"));
        let mut app = planted_app(&scratch, choice);
        let before = ranges_written(&mut app);

        draw_a_picture(&mut app, 2160);

        assert!(ranges_written(&mut app) == before, "{choice}: written anew");
        assert_the_plants_are_ranged(&mut app, ranged_as, ViewLines::L720, &[]);
    }
}

/// `planted_app` on a release that `write` puts in the folder.
fn planted_app_on(scratch: &Scratch, choice: &str, write: impl FnOnce(&Path)) -> App {
    let folder = scratch.0.join(GARDENS_FOLDER);
    write(&folder);
    let mut app = gardens_app(scratch, folder, &[(GARDENS_SETTING, choice)]);
    settle_the_check(&mut app);
    dress_the_gardens(&mut app);
    app
}

/// The fixture release of two tiers, with shares of light through its leaves.
fn write_lit_release(folder: &Path) {
    fixtures::write_release(folder);
    let layout = fixtures::lit_layout().to_string();
    fixtures::write(folder, "garden-layout.json", layout.as_bytes());
    fixtures::seal(folder);
}

/// The species whose close mesh is asked for.
fn close_meshes_held(app: &App) -> Vec<String> {
    app.world()
        .resource::<GardenSpecies>()
        .0
        .keys()
        .filter(|(tier, _)| *tier == Tier::Close)
        .map(|(_, species)| species.clone())
        .collect()
}

/// The share of light through the leaves of each planted mesh's material, and whether the back of
/// the leaves takes shadows, by species.
fn light_through_the_plants(app: &mut App) -> BTreeSet<(&'static str, String, bool)> {
    plants(app)
        .iter()
        .map(|plant| {
            let ((_, species, ..), _) = fixture_of(&plant.name);
            let share = the_garden_material(app, plant.material)
                .base
                .diffuse_transmission;
            (species, share.to_string(), plant.shaded_behind)
        })
        .collect()
}

#[test]
fn the_close_meshes_are_planted_at_ultra_alone_and_let_go_when_it_is_left() {
    let scratch = Scratch::new("gardens-ultra-close");
    let mut app = planted_app_on(&scratch, "high", fixtures::write_close_release);
    assert_eq!(close_meshes_held(&app), Vec::<String>::new());

    choose_gardens(&mut app, "ultra");
    assert_eq!(close_meshes_held(&app), [fixtures::CLOSE_SPECIES]);
    let with_close = fixtures::PLANTS
        .iter()
        .filter(|plant| plant.1 == fixtures::CLOSE_SPECIES)
        .count();
    assert_eq!(
        plants(&mut app).len(),
        2 * fixtures::PLANTS.len() + with_close
    );

    choose_gardens(&mut app, "high");
    assert_eq!(close_meshes_held(&app), Vec::<String>::new());
    assert_eq!(plants(&mut app).len(), 2 * fixtures::PLANTS.len());
}

#[test]
fn ultra_lets_each_species_share_of_light_through_and_high_none() {
    let scratch = Scratch::new("gardens-ultra-light");
    let mut app = planted_app_on(&scratch, "ultra", fixtures::write_close_release);
    let shaded = ULTRA_SHADES_LEAF_BACKS;
    let lit = BTreeSet::from([
        ("cypress", fixtures::CYPRESS_LIGHT.to_string(), shaded),
        ("dandelion", fixtures::DANDELION_LIGHT.to_string(), shaded),
    ]);
    let unlit = BTreeSet::from([
        ("cypress", "0".to_owned(), false),
        ("dandelion", "0".to_owned(), false),
    ]);
    assert_eq!(light_through_the_plants(&mut app), lit);

    choose_gardens(&mut app, "high");
    assert_eq!(light_through_the_plants(&mut app), unlit);

    choose_gardens(&mut app, "ultra");
    assert_eq!(light_through_the_plants(&mut app), lit);
}

#[test]
fn a_release_of_two_tiers_is_planted_at_ultra_exactly_as_at_high() {
    /// All that a planted mesh is drawn from.
    type Drawn = (String, AssetId<Mesh>, AssetId<GardenMaterial>, f32, bool);
    fn drawn(app: &mut App) -> (Vec<Drawn>, Vec<(Transform, VisibilityRange)>) {
        plants(app)
            .into_iter()
            .map(|plant| {
                let share = the_garden_material(app, plant.material)
                    .base
                    .diffuse_transmission;
                let looks = (
                    plant.name,
                    plant.mesh,
                    plant.material,
                    share,
                    plant.shaded_behind,
                );
                (looks, (plant.transform, plant.range))
            })
            .unzip()
    }
    let scratch = Scratch::new("gardens-ultra-two-tiers");
    let mut app = planted_app_on(&scratch, "high", write_lit_release);
    let high = drawn(&mut app);
    assert_eq!(high.0.len(), 2 * fixtures::PLANTS.len());

    choose_gardens(&mut app, "ultra");

    assert!(drawn(&mut app) == high, "Ultra plants otherwise than High");
    for height in [1440, 2160] {
        draw_a_picture(&mut app, height);
        assert!(
            drawn(&mut app) == high,
            "Ultra plants otherwise than High at {height} lines"
        );
    }
}

#[test]
fn chunks_group_the_plants_by_their_64_m_cell() {
    let scratch = Scratch::new("gardens-chunks");
    let mut app = planted_app(&scratch, "high");
    let mut per_chunk: BTreeMap<Entity, usize> = BTreeMap::new();
    for plant in plants(&mut app) {
        *per_chunk.entry(plant.chunk).or_default() += 1;
    }

    let world = app.world_mut();
    let mut cells: BTreeMap<(i32, i32), usize> = BTreeMap::new();
    for (chunk, transform, parent) in world
        .query_filtered::<(Entity, &Transform, &ChildOf), With<GardenChunk>>()
        .iter(world)
    {
        assert!(
            world.entity(parent.parent()).contains::<GardenRoot>(),
            "every chunk hangs from the garden root"
        );
        let middle = transform.translation;
        let cell = (
            (middle.x / 64.0).floor() as i32,
            (middle.z / 64.0).floor() as i32,
        );
        assert_eq!(middle.y, 0.0, "the chunk sits on the deck");
        cells.insert(cell, per_chunk.get(&chunk).copied().unwrap_or(0));
    }
    // Two plants share the cell at the origin, one stands east of it and one across the origin;
    // High draws two meshes a plant.
    assert_eq!(
        cells,
        BTreeMap::from([((-1, -1), 2), ((0, 0), 4), ((1, 0), 2)])
    );
}

#[test]
fn the_gardens_hang_from_the_city_root_and_place_each_plant_in_deck_metres() {
    let scratch = Scratch::new("gardens-placement");
    let mut app = planted_app(&scratch, "high");
    let world = app.world_mut();
    let root_parent = world
        .query_filtered::<&ChildOf, With<GardenRoot>>()
        .single(world)
        .expect("one garden root")
        .parent();
    assert!(world.entity(root_parent).contains::<CityRoot>());

    let mut placed = world.query::<(&GardenDecoration, &GlobalTransform)>();
    // Transforms propagate in the frame after the spawn; the planted app has run it.
    for (GardenDecoration(name), transform) in placed.iter(world) {
        let ((_, _, east, south, ..), tier) = fixture_of(name);
        let elevation = match tier {
            Tier::Detail => 1.0,
            Tier::Distance => 1.02,
            Tier::Close | Tier::Middle => panic!("{name}: the fixture release has no close mesh"),
        };
        let expected = Vec3::new(east, CITY_ALTITUDE_M + elevation, south);
        let found = transform.translation();
        assert!(
            found.abs_diff_eq(expected, 1e-3),
            "{name}: {found} is not {expected}"
        );
    }
}

#[test]
fn plants_are_decoration_without_picking_or_colliders_and_their_bounds_hold_the_sway() {
    let scratch = Scratch::new("gardens-decoration");
    let mut app = planted_app(&scratch, "high");
    let world = app.world_mut();
    let planted: Vec<Entity> = world
        .query_filtered::<Entity, With<GardenDecoration>>()
        .iter(world)
        .collect();
    assert_eq!(planted.len(), 2 * fixtures::PLANTS.len());
    for plant in planted {
        assert_eq!(world.get::<Pickable>(plant), Some(&Pickable::IGNORE));
        let names: Vec<String> = world
            .inspect_entity(plant)
            .expect("a spawned plant")
            .map(|(_, info)| info.name().to_string())
            .collect();
        // Component names need Bevy's `debug` feature; without it this check sees none.
        assert!(
            names.iter().all(|name| !name.contains("Collider")),
            "a plant has no collider: {names:?}"
        );
        assert!(
            world.entity(plant).contains::<NoAutoAabb>(),
            "the plant keeps the bounds it was given"
        );
        let aabb = world.get::<Aabb>(plant).expect("explicit bounds");
        let half_height = fixtures::MESH_HEIGHT / 2.0;
        assert!(
            aabb.half_extents.x > 0.5,
            "the bounds reach past the mesh radius for the sway: {aabb:?}"
        );
        assert!((aabb.half_extents.y - half_height).abs() < 1e-4, "{aabb:?}");
    }
}

#[test]
fn the_all_near_assemblies_are_never_loaded() {
    let scratch = Scratch::new("gardens-assemblies");
    let app = planted_app(&scratch, "high");
    let server = app.world().resource::<AssetServer>().clone();
    let species = app.world().resource::<GardenSpecies>();
    let ids: Vec<UntypedAssetId> = species
        .0
        .values()
        .flat_map(|meshes| {
            [
                meshes.mesh.id().untyped(),
                meshes.surface.as_ref().unwrap().id().untyped(),
            ]
        })
        .collect();
    assert_eq!(
        ids.len(),
        2 * fixtures::SPECIES.len() * Tier::EVERY_PLANT.len()
    );
    for id in ids {
        let path = server.get_path(id).expect("a loaded path").to_string();
        assert!(
            path.starts_with("gardens://species/"),
            "only species files load: {path}"
        );
        assert!(
            !path.contains("gardens-detail.glb") && !path.contains("gardens-distance.glb"),
            "{path}"
        );
    }
}

#[test]
fn the_gardens_show_once_their_files_are_there_and_f2_leaves_them_alone() {
    let scratch = Scratch::new("gardens-f2");
    let folder = fixture_release(&scratch);
    let mut app = gardens_app(&scratch, folder, &[(GARDENS_SETTING, "high")]);
    settle_the_check(&mut app);
    assert_eq!(
        root_visibility(&mut app),
        Visibility::Hidden,
        "plants without their files stay hidden"
    );
    assert_eq!(hidden_modules(&mut app), Vec::<String>::new());

    dress_the_gardens(&mut app);
    assert_eq!(root_visibility(&mut app), Visibility::Inherited);
    let superseded = ["garden-09-cypress", "grove-0-0", "infill"];
    assert_eq!(hidden_modules(&mut app), superseded);
    assert_eq!(shown_replacements(&mut app), ["grove-0-0", "infill"]);
    for plant in plants(&mut app) {
        let material = the_garden_material(&app, plant.material);
        assert_eq!(
            material.base.base_color, TEST_SURFACE,
            "{}: the species wears its file's surface",
            plant.name
        );
    }

    let at_the_start = *app.world().resource::<DistrictBlocks>();
    let after_f2 = match at_the_start {
        DistrictBlocks::Shown => DistrictBlocks::Hidden,
        DistrictBlocks::Hidden => DistrictBlocks::Shown,
    };
    for blocks in [after_f2, at_the_start] {
        tap(&mut app, KeyCode::F2);
        assert_eq!(*app.world().resource::<DistrictBlocks>(), blocks);
        assert_eq!(root_visibility(&mut app), Visibility::Inherited);
        assert_eq!(hidden_modules(&mut app), superseded);
        assert_eq!(shown_replacements(&mut app), ["grove-0-0", "infill"]);
    }
}

#[test]
fn low_holds_the_plants_still_and_high_lets_the_wind_blow() {
    for (choice, breeze) in [("low", 0.0), ("high", BREEZE)] {
        let scratch = Scratch::new(&format!("gardens-breeze-{choice}"));
        let mut app = planted_app(&scratch, choice);
        for plant in plants(&mut app) {
            let wind = the_garden_material(&app, plant.material).extension.wind;
            assert_eq!(wind.breeze, breeze, "{choice} {}", plant.name);
            assert_eq!(wind.contact_gain, 0.0, "no walker brushes the plants yet");
            assert_eq!(wind.model_height, fixtures::MESH_HEIGHT);
        }
    }
}

#[test]
fn a_species_that_hangs_below_its_origin_is_given_the_wind_of_one() {
    let scratch = Scratch::new("gardens-hanging-species");
    let hanging = |folder: &Path| {
        fixtures::write_release(folder);
        let mut layout = fixtures::layout();
        for tier in ["detail", "distance"] {
            layout["species"]["dandelion"][tier]["base"] = (-fixtures::MESH_HEIGHT).into();
        }
        fixtures::write(folder, "garden-layout.json", layout.to_string().as_bytes());
        fixtures::seal(folder);
    };
    let mut app = planted_app_on(&scratch, "high", hanging);

    let heights: BTreeSet<(String, bool)> = plants(&mut app)
        .into_iter()
        .map(|plant| {
            let wind = the_garden_material(&app, plant.material).extension.wind;
            let id = plant.name.split(' ').next().expect("`<id> <tier>`");
            (id.to_owned(), wind.model_height < 0.0)
        })
        .collect();

    let hangs = fixtures::PLANTS.map(|(id, species, ..)| (id.to_owned(), species == "dandelion"));
    assert_eq!(heights, BTreeSet::from(hangs));
}

#[test]
fn a_dense_tree_is_planted_with_its_crown_and_a_flower_without() {
    let scratch = Scratch::new("gardens-crowns");
    let mut app = planted_app(&scratch, "high");

    let crowned: BTreeSet<(String, bool)> = plants(&mut app)
        .into_iter()
        .map(|plant| {
            let wind = the_garden_material(&app, plant.material).extension.wind;
            let id = plant.name.split(' ').next().expect("`<id> <tier>`");
            (id.to_owned(), wind.shade_from > 0.0)
        })
        .collect();

    let trees = fixtures::PLANTS.map(|(id, species, ..)| (id.to_owned(), species == "cypress"));
    assert_eq!(crowned, BTreeSet::from(trees));
}

#[test]
fn the_wind_runs_on_the_weather_clock_and_holds_under_reduce_motion() {
    let scratch = Scratch::new("gardens-clock");
    let mut app = gardens_under_a_running_clock(&scratch, "high");

    let before = wind_seconds(&app);
    app.update();
    let moving = wind_seconds(&app);
    assert!(moving > before, "the wind moves: {before} then {moving}");
    assert_eq!(moving.to_bits(), weather_seconds(&app).to_bits());

    app.world_mut().write_message(SetReduceMotion(true));
    app.update();
    let held = wind_seconds(&app);
    for _ in 0..3 {
        app.update();
        assert_eq!(wind_seconds(&app).to_bits(), held.to_bits());
    }

    app.world_mut().write_message(SetReduceMotion(false));
    app.update();
    app.update();
    assert!(wind_seconds(&app) > held);
    assert_eq!(
        wind_seconds(&app).to_bits(),
        weather_seconds(&app).to_bits()
    );
}

#[test]
fn a_clock_tick_changes_no_garden_material() {
    let scratch = Scratch::new("gardens-clock-assets");
    let mut app = gardens_under_a_running_clock(&scratch, "high");
    let shared = app.world().resource::<WindClock>().buffer.clone();
    for plant in plants(&mut app) {
        let material = the_garden_material(&app, plant.material);
        assert_eq!(material.extension.times, shared, "{}", plant.name);
    }
    let mut events = app
        .world()
        .resource::<Messages<AssetEvent<GardenMaterial>>>()
        .get_cursor_current();
    let start = wind_seconds(&app);

    for _ in 0..3 {
        app.update();
        let messages = app
            .world()
            .resource::<Messages<AssetEvent<GardenMaterial>>>();
        let modified = events
            .read(messages)
            .filter(|event| matches!(event, AssetEvent::Modified { .. }))
            .count();
        assert_eq!(modified, 0, "a modified material marks its every plant");
    }
    assert!(wind_seconds(&app) > start, "the clock did tick");
}

#[test]
fn the_wind_clock_is_left_alone_while_nothing_sways() {
    let scratch = Scratch::new("gardens-clock-still");
    let app = gardens_under_a_running_clock(&scratch, "low");
    assert!(weather_seconds(&app) > 0.0, "the weather clock runs");
    assert_eq!(wind_seconds(&app), 0.0, "Low has no wind to time");
}

#[test]
fn high_gardens_sway_in_the_frames_that_show_them() {
    let scratch = Scratch::new("gardens-sway-high");
    let mut app = planted_app_with(&scratch, "high", add_headless_visibility);
    assert!(sways(&app), "High and shown");

    tap(&mut app, KeyCode::F2);
    assert!(sways(&app), "F2 touches only the district blocks");

    show_the_city_as(&mut app, Visibility::Hidden);
    assert!(!sways(&app), "hidden with the city");
    show_the_city_as(&mut app, Visibility::Visible);
    assert!(sways(&app), "shown again");
}

#[test]
fn low_gardens_do_not_sway_though_shown() {
    let scratch = Scratch::new("gardens-sway-low");
    let mut app = planted_app_with(&scratch, "low", add_headless_visibility);
    assert_eq!(root_visibility(&mut app), Visibility::Inherited);
    assert!(!sways(&app));
}

#[test]
fn nothing_sways_on_high_without_gardens() {
    let scratch = Scratch::new("gardens-sway-none");
    let folder = scratch.0.join("no-gardens");
    let high = [(GARDENS_SETTING, "high")];
    let mut app = gardens_app_with(&scratch, folder, &high, add_headless_visibility);
    settle_the_check(&mut app);
    app.update();
    assert_eq!(count::<GardenRoot>(&mut app), 0);
    assert!(!sways(&app));
}

#[test]
fn new_plants_do_not_sway_before_they_are_fitted() {
    let scratch = Scratch::new("gardens-sway-unfitted");
    let mut app = planted_app_with(&scratch, "low", add_headless_visibility);

    set_gardens(&mut app, "high");
    assert_eq!(
        root_visibility(&mut app),
        Visibility::Hidden,
        "planted, not yet fitted"
    );
    assert!(!sways(&app));

    dress_the_chosen_gardens(&mut app);
    assert!(sways(&app), "fitted");
}

#[test]
fn off_lets_go_of_every_species_asset_and_a_later_choice_loads_them_again() {
    let scratch = Scratch::new("gardens-off-frees");
    let mut app = planted_app(&scratch, "high");

    choose_gardens(&mut app, "off");
    app.update();
    assert!(app.world().resource::<GardenSpecies>().0.is_empty());
    assert!(app.world().resource::<GardenScenes>().0.is_empty());
    assert_eq!(app.world().resource::<Assets<GardenMaterial>>().len(), 0);

    choose_gardens(&mut app, "low");
    assert_eq!(plants(&mut app).len(), fixtures::PLANTS.len());
}

#[test]
fn off_chosen_in_battle_lets_go_of_the_species_too() {
    let scratch = Scratch::new("gardens-off-in-battle");
    let mut app = planted_app(&scratch, "high");
    tap(&mut app, KeyCode::F9);

    choose_gardens(&mut app, "off");
    assert_eq!(
        *app.world().resource::<State<AppState>>().get(),
        AppState::Match
    );
    assert!(app.world().resource::<GardenSpecies>().0.is_empty());
}

#[test]
fn leaving_home_takes_the_gardens_and_coming_back_plants_them_again() {
    let scratch = Scratch::new("gardens-home-exit");
    let mut app = planted_app(&scratch, "high");
    assert_eq!(count::<GardenRoot>(&mut app), 1);
    for _ in 0..2 {
        tap(&mut app, KeyCode::F9);
        assert_eq!(
            *app.world().resource::<State<AppState>>().get(),
            AppState::Match
        );
        assert_eq!(
            count::<GardenRoot>(&mut app),
            0,
            "the battle has no gardens"
        );
        assert_eq!(count::<GardenDecoration>(&mut app), 0);
        assert_eq!(count::<GardenReplacement>(&mut app), 0);
        assert_eq!(hidden_modules(&mut app), Vec::<String>::new());

        tap(&mut app, KeyCode::F9);
        app.update();
        assert_eq!(
            *app.world().resource::<State<AppState>>().get(),
            AppState::Home
        );
        assert_eq!(count::<GardenRoot>(&mut app), 1, "Home plants them again");
        assert_eq!(plants(&mut app).len(), 2 * fixtures::PLANTS.len());
        assert_eq!(
            count::<GardenReplacement>(&mut app),
            2,
            "the held scenes stand again at once"
        );
        warm_the_pipelines(&mut app);
        assert_eq!(shown_replacements(&mut app), ["grove-0-0", "infill"]);
    }
}

/// The middle of a place on the deck top, and the camera that looks at it.
fn place_and_eye(app: &mut App, place: Place) -> (Vec3, Camera, GlobalTransform) {
    let table = &app.world().resource::<HomeLook>().table;
    let [east, south] = table.place_box(place).centre_m;
    let target = Vec3::new(east as f32, table.deck.top_alt_m as f32, south as f32);
    let world = app.world_mut();
    let mut cameras =
        world.query_filtered::<(&Camera, &GlobalTransform), (With<Camera3d>, With<HomeScene>)>();
    let (camera, eye) = cameras.single(world).expect("one home camera");
    (target, camera.clone(), *eye)
}

/// Moves the first entity marked `Marker` to `position` in the world, under whatever parent it
/// has, and returns it.
fn stand_at<Marker: Component>(app: &mut App, position: Vec3) -> Entity {
    let world = app.world_mut();
    let (entity, parent) = world
        .query_filtered::<(Entity, &ChildOf), With<Marker>>()
        .iter(world)
        .map(|(entity, parent)| (entity, parent.parent()))
        .next()
        .expect("a marked entity");
    let origin = world
        .get::<GlobalTransform>(parent)
        .expect("a placed parent")
        .translation();
    world
        .get_mut::<Transform>(entity)
        .expect("a transform")
        .translation = position - origin;
    entity
}

/// Makes these the mouse's hit, as picking's hover would leave them.
fn hover(app: &mut App, entities: &[Entity]) {
    let hits = entities
        .iter()
        .map(|&entity| (entity, HitData::new(Entity::PLACEHOLDER, 0.0, None, None)))
        .collect();
    app.world_mut()
        .resource_mut::<HoverMap>()
        .insert(PointerId::Mouse, hits);
}

fn click(app: &mut App, at: Vec2) {
    let world = app.world_mut();
    let window = world
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(world)
        .expect("one window");
    world
        .get_mut::<Window>(window)
        .expect("the window")
        .set_physical_cursor_position(Some(at.as_dvec2()));
    for state in [ButtonState::Pressed, ButtonState::Released] {
        queue_button(app, window, state);
        app.update();
    }
}

#[test]
fn a_click_through_a_plant_and_a_replacement_still_picks_the_hall_behind_them() {
    let scratch = Scratch::new("gardens-click");
    let mut app = live_gardens_app(&scratch);
    assert_eq!(shown_replacements(&mut app), ["grove-0-0", "infill"]);
    test_view(&mut app);
    let hall = Place::BenchHall(BenchId(0));
    let (target, camera, eye) = place_and_eye(&mut app, hall);
    let in_the_way = eye.translation().midpoint(target);
    let plant = stand_at::<GardenDecoration>(&mut app, in_the_way);
    let replacement = stand_at::<GardenReplacement>(&mut app, in_the_way);
    app.update();
    let at = camera
        .world_to_viewport(&eye, target)
        .expect("the hall is on screen");

    let window_over_it = app.world_mut().spawn(Node::default()).id();
    hover(&mut app, &[window_over_it]);
    click(&mut app, at);
    assert_eq!(
        app.world().resource::<HomeSelection>().place,
        None,
        "the click asks what the mouse hits"
    );

    hover(&mut app, &[plant, replacement]);
    click(&mut app, at);
    assert_eq!(app.world().resource::<HomeSelection>().place, Some(hall));
}

#[test]
fn a_replacement_stands_where_the_module_it_replaces_stands() {
    let scratch = Scratch::new("gardens-replacement-place");
    let mut app = planted_app(&scratch, "high");
    let world = app.world_mut();
    let grove = world
        .query_filtered::<(&CityModule, &Transform), With<GardenReplacement>>()
        .iter(world)
        .find_map(|(module, at)| (module.0 == "grove-0-0").then_some(*at));
    assert_eq!(grove, Some(Transform::from_translation(GROVE_STANDS_AT)));
}

/// The city's own module of this name, not its replacement.
fn original(app: &mut App, name: &str) -> Entity {
    let world = app.world_mut();
    world
        .query_filtered::<(Entity, &CityModule), Without<GardenReplacement>>()
        .iter(world)
        .find_map(|(entity, module)| (module.0 == name).then_some(entity))
        .unwrap_or_else(|| panic!("no city module {name}"))
}

fn visibility_of(app: &App, entity: Entity) -> Visibility {
    *app.world()
        .get::<Visibility>(entity)
        .expect("a module has a visibility")
}

#[test]
fn off_leaves_hidden_a_module_that_was_hidden_before_the_gardens() {
    let scratch = Scratch::new("gardens-already-hidden");
    let folder = fixture_release(&scratch);
    let mut app = gardens_app(&scratch, folder, &[(GARDENS_SETTING, "high")]);
    let hidden = original(&mut app, "garden-09-cypress");
    let shown = original(&mut app, "infill");
    app.world_mut()
        .entity_mut(hidden)
        .insert(Visibility::Hidden);
    settle_the_check(&mut app);
    dress_the_gardens(&mut app);
    assert!(hidden_modules(&mut app).contains(&"garden-09-cypress".to_owned()));

    choose_gardens(&mut app, "off");
    assert_eq!(visibility_of(&app, hidden), Visibility::Hidden);
    assert_eq!(visibility_of(&app, shown), Visibility::Inherited);
}

/// A surface's texture whose pixels have left main memory: 4 by 4 texels of 4 bytes and two
/// further mips, 64 + 16 + 4 bytes.
fn uploaded_texture() -> Image {
    let size = Extent3d {
        width: 4,
        height: 4,
        depth_or_array_layers: 1,
    };
    let mut image = Image::new_fill(
        size,
        TextureDimension::D2,
        &[0; 4],
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::default(),
    );
    image.texture_descriptor.mip_level_count = 3;
    image.data = None;
    image
}

#[test]
fn the_gardens_weigh_each_mesh_and_texture_once_even_without_its_pixels() {
    let scratch = Scratch::new("gardens-bytes");
    let folder = fixture_release(&scratch);
    let mut app = gardens_app(&scratch, folder, &[(GARDENS_SETTING, "high")]);
    settle_the_check(&mut app);
    let texture = app
        .world_mut()
        .resource_mut::<Assets<Image>>()
        .add(uploaded_texture());
    supply_surface_handles(&mut app);
    let surfaces: Vec<_> = app
        .world()
        .resource::<GardenSpecies>()
        .0
        .values()
        .map(|meshes| meshes.surface.as_ref().unwrap().id())
        .collect();
    for surface in surfaces {
        hand_over(&mut app, surface, || StandardMaterial {
            base_color_texture: Some(texture.clone()),
            ..StandardMaterial::from_color(TEST_SURFACE)
        });
    }
    dress_the_gardens(&mut app);

    // A cuboid has 24 vertices of 32 bytes and 36 indices of 4.
    let cuboids = fixtures::SPECIES.len() * Tier::EVERY_PLANT.len();
    assert_eq!(
        app.world().resource::<GardenState>().weighed,
        Some(GardenBytes {
            meshes: (cuboids * (24 * 32 + 36 * 4)) as u64,
            textures: 84,
        })
    );
}

/// Which of the two pictures a frame holds at the places the gardens change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AtThePlaces {
    Originals,
    Gardens,
}

/// Panics on a frame with a hole or a double at any of those places.
fn at_the_places(app: &mut App) -> AtThePlaces {
    if hidden_modules(app).is_empty() {
        assert_eq!(shown_replacements(app), Vec::<String>::new(), "a double");
        assert!(!garden_root_shown(app), "a double");
        AtThePlaces::Originals
    } else {
        assert_eq!(hidden_modules(app), SUPERSEDED, "a hole");
        assert_eq!(shown_replacements(app), REPLACED, "a hole");
        assert!(garden_root_shown(app), "a hole");
        AtThePlaces::Gardens
    }
}

fn home_camera_has<C: Component>(app: &mut App) -> bool {
    let world = app.world_mut();
    world
        .query_filtered::<Has<C>, With<Camera3d>>()
        .iter(world)
        .any(|has| has)
}

/// Chooses `value` in the row `key`, which gives or takes the camera's `C`: the originals show
/// in the very frame the camera changes, and the gardens swap in again.
fn switch_and_see_the_gardens_come_back<C: Component>(
    app: &mut App,
    key: &str,
    value: &str,
    wanted: bool,
) {
    app.world_mut().write_message(SetGameValue {
        key: key.into(),
        value: value.into(),
    });
    let changed = (0..WARM_FRAMES).any(|_| {
        app.update();
        let changed = home_camera_has::<C>(app) == wanted;
        if !changed {
            at_the_places(app);
        }
        changed
    });
    assert!(changed, "{key} {value}: the Home camera never changed");
    assert_eq!(
        at_the_places(app),
        AtThePlaces::Originals,
        "{key} {value}: no pipeline of the gardens is made for this camera yet"
    );
    let back = (0..WARM_FRAMES).any(|_| {
        app.update();
        at_the_places(app) == AtThePlaces::Gardens
    });
    assert!(back, "{key} {value}: the gardens swap in again");
}

#[test]
fn a_clouds_switch_shows_the_originals_in_the_frame_the_camera_changes() {
    let scratch = Scratch::new("gardens-clouds-switch");
    let mut app = live_gardens_app(&scratch);
    assert_eq!(at_the_places(&mut app), AtThePlaces::Gardens);
    assert!(!home_camera_has::<Hdr>(&mut app), "Clouds is stored off");

    for (clouds, hdr) in [("high", true), ("off", false)] {
        switch_and_see_the_gardens_come_back::<Hdr>(&mut app, "clouds", clouds, hdr);
    }
}

/// With Clouds Off a switch of the edges leaves `Hdr` alone, and TAA still draws into another
/// format, which needs pipelines of its own.
#[test]
fn an_antialiasing_switch_shows_the_originals_in_the_frame_the_camera_changes() {
    let scratch = Scratch::new("gardens-antialiasing-switch");
    let mut app = live_gardens_app(&scratch);
    assert_eq!(at_the_places(&mut app), AtThePlaces::Gardens);
    assert!(home_camera_has::<Smaa>(&mut app), "SMAA is the default");

    // TAA first, so that each choice changes the camera.
    for (edges, taa) in [("taa", true), ("smaa", false)] {
        switch_and_see_the_gardens_come_back::<TemporalAntiAliasing>(
            &mut app, "gfx_aa", edges, taa,
        );
        assert!(!home_camera_has::<Hdr>(&mut app), "{edges}: no Hdr");
    }
}

/// Each standing plant's place, and whether it throws a shadow. One that does not is tagged for the
/// shade of its own crown.
fn plants_and_their_shadows(app: &mut App) -> Vec<(Vec3, bool)> {
    app.world_mut()
        .query_filtered::<(&GlobalTransform, Has<NotShadowCaster>, Has<MeshTag>), With<GardenDecoration>>()
        .iter(app.world())
        .map(|(stands, casts_none, tagged)| {
            assert_eq!(casts_none, tagged, "both shades or none");
            (stands.translation(), !casts_none)
        })
        .collect()
}

#[test]
fn a_planted_plant_throws_a_shadow_from_the_very_frame_a_camera_stands_near_it() {
    let scratch = Scratch::new("gardens-casting");
    let mut app = planted_app(&scratch, "high");
    let from_the_opening = plants_and_their_shadows(&mut app);
    assert!(!from_the_opening.is_empty());
    assert!(from_the_opening.iter().all(|(_, casts)| !casts));

    let (plant, _) = from_the_opening[0];
    let beside_it = plant + Vec3::Y * 5.0;
    app.world_mut()
        .spawn((Camera3d::default(), Transform::from_translation(beside_it)));
    app.update();

    let shadows = plants_and_their_shadows(&mut app);
    assert!(
        shadows
            .iter()
            .filter(|(at, _)| at.distance(plant) < 0.01)
            .all(|(_, casts)| *casts),
        "the plant beside the camera"
    );
    assert!(
        shadows
            .iter()
            .filter(|(at, _)| at.distance(beside_it) > 100.0)
            .all(|(_, casts)| !casts),
        "the plants far from both cameras"
    );
}

/// The frame test above can pass by luck of the schedule; the order itself cannot: a swap that
/// is ordered after `set` cannot also be asked to run before it.
#[test]
fn the_gardens_swap_is_ordered_after_what_changes_the_cameras_look() {
    fn assert_the_swap_follows(set: impl SystemSet + Clone) {
        let scratch = Scratch::new("gardens-order");
        write_settings(&scratch, &[(GARDENS_SETTING, "off")]);
        let mut app = live_home_app(&scratch, |_| {});
        app.configure_sets(PostUpdate, GardenSwap.before(set.clone()));
        let built = app
            .world_mut()
            .try_schedule_scope(PostUpdate, |world, schedule| {
                schedule.initialize(world).map(|_| ())
            })
            .expect("the game has a PostUpdate schedule");
        assert!(
            matches!(built, Err(ScheduleBuildError::DependencySort(_))),
            "{set:?}: {built:?}"
        );
    }
    assert_the_swap_follows(SkyPrepasses);
    assert_the_swap_follows(HomeCameraRiding);
}

/// Makes the release in `folder` one that was fitted to another city, still sealed.
fn fit_to_another_city(folder: &Path) {
    let mut layout = fixtures::layout();
    layout["city"] = "a".repeat(64).into();
    fixtures::write(folder, "garden-layout.json", layout.to_string().as_bytes());
    fixtures::seal(folder);
}

/// Where `line` stands on Home's alerts bar, once for every time it is there.
fn on_the_bar(app: &App, line: &str) -> Vec<usize> {
    let alerts = app.world().resource::<HomeAlerts>().0.list();
    alerts
        .iter()
        .enumerate()
        .filter_map(|(index, alert)| (alert.text == line).then_some(index))
        .collect()
}

/// The alerts bar's line about `files` that Ultra lacks.
fn close_line_naming(app: &App, files: &str) -> String {
    app.world()
        .resource::<HomeText>()
        .line("gardens.close_unavailable")
        .replace("{file}", files)
}

fn run_until_on_the_bar(app: &mut App, line: &str) {
    run_until(app, "the alert", |app| !on_the_bar(app, line).is_empty());
    app.update();
}

/// Live Home at High on the close fixture without its close file.
fn live_app_without_the_close_file(scratch: &Scratch) -> App {
    let folder = scratch.0.join(GARDENS_FOLDER);
    fixtures::write_close_release(&folder);
    let file = layout::species_file(Tier::Close, fixtures::CLOSE_SPECIES);
    std::fs::remove_file(folder.join(file)).expect("the close file goes");
    let mut app = live_app_reading(scratch, folder);
    settle_the_check(&mut app);
    app.update();
    app
}

#[test]
fn ultra_names_once_the_close_file_it_cannot_use_until_ultra_is_left() {
    let scratch = Scratch::new("gardens-close-notice");
    let mut app = live_app_without_the_close_file(&scratch);
    let file = layout::species_file(Tier::Close, fixtures::CLOSE_SPECIES);
    let line = close_line_naming(&app, &file);
    assert_eq!(on_the_bar(&app, &line).len(), 0, "High is told nothing");
    assert_eq!(refusal_of(&app), None);

    for visit in ["first", "again"] {
        set_gardens(&mut app, "ultra");
        run_until_on_the_bar(&mut app, &line);
        assert_eq!(on_the_bar(&app, &line).len(), 1, "{visit}: Ultra");

        set_gardens(&mut app, "high");
        app.update();
        assert_eq!(on_the_bar(&app, &line).len(), 0, "{visit}: left");
    }

    set_gardens(&mut app, "ultra");
    run_until_on_the_bar(&mut app, &line);
    let clicked = on_the_bar(&app, &line)[0];
    app.world_mut().resource_mut::<HomeAlerts>().0.take(clicked);
    app.update();
    app.update();
    assert_eq!(on_the_bar(&app, &line).len(), 0, "clicked away");
}

fn enter_battle(app: &mut App) {
    tap(app, KeyCode::F9);
    assert_eq!(
        *app.world().resource::<State<AppState>>().get(),
        AppState::Match
    );
}

fn go_to_battle_and_back(app: &mut App, _scratch: &Scratch) {
    enter_battle(app);
    tap(app, KeyCode::F9);
    app.update();
}

fn enter_home(app: &mut App) {
    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(AppState::Home);
    app.update();
    app.update();
}

/// Chooses a Month to load, as Pause's Load game does.
fn load_a_month(app: &mut App, scratch: &Scratch) {
    let setup = HomeSetup {
        age_seed: 0,
        fast_from_start: false,
    };
    let data = HomeData::builtin().expect("the built-in data");
    let sim = HomeSim::new(data, &setup, None).expect("a Month");
    let path = scratch.0.join("loaded-save.ron");
    app.world_mut().insert_resource(ChosenMonth::Read {
        sim: Box::new(sim),
        path,
    });
    enter_home(app);
}

/// Home entered from the menu without a Month starts a new one.
fn start_a_new_month(app: &mut App, _scratch: &Scratch) {
    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(AppState::Menu);
    app.update();
    app.world_mut().remove_resource::<HomeGame>();
    enter_home(app);
}

#[test]
fn ultras_line_outlives_a_battle_a_loaded_month_and_a_new_one_without_doubling() {
    type Leave = fn(&mut App, &Scratch);
    let scratch = Scratch::new("gardens-close-notice-visits");
    let mut app = live_app_without_the_close_file(&scratch);
    let file = layout::species_file(Tier::Close, fixtures::CLOSE_SPECIES);
    let line = close_line_naming(&app, &file);
    set_gardens(&mut app, "ultra");
    run_until_on_the_bar(&mut app, &line);
    let ways: [(&str, Leave); 3] = [
        ("a battle", go_to_battle_and_back),
        ("a loaded Month", load_a_month),
        ("a new Month", start_a_new_month),
    ];

    for (way, leave) in ways {
        leave(&mut app, &scratch);
        assert_eq!(
            *app.world().resource::<State<AppState>>().get(),
            AppState::Home,
            "{way}"
        );
        assert_eq!(on_the_bar(&app, &line).len(), 1, "{way}");
    }

    enter_battle(&mut app);
    set_gardens(&mut app, "high");
    tap(&mut app, KeyCode::F9);
    app.update();
    assert_eq!(on_the_bar(&app, &line).len(), 0, "Ultra left in battle");
}

#[test]
fn several_bad_close_files_share_one_line() {
    let scratch = Scratch::new("gardens-close-notice-several");
    let folder = scratch.0.join(GARDENS_FOLDER);
    fixtures::write_two_close_release(&folder);
    let species = [fixtures::CLOSE_SPECIES, fixtures::OTHER_SPECIES];
    let files = species.map(|species| layout::species_file(Tier::Close, species));
    for file in &files {
        std::fs::remove_file(folder.join(file)).expect("the close file goes");
    }
    let mut app = live_app_reading(&scratch, folder);
    settle_the_check(&mut app);
    let both = app
        .world()
        .resource::<HomeText>()
        .line("gardens.close_more_files")
        .replace("{file}", &files[0])
        .replace("{more}", "1");
    let line = close_line_naming(&app, &both);

    set_gardens(&mut app, "ultra");
    run_until_on_the_bar(&mut app, &line);
    app.update();

    let alerts = app.world().resource::<HomeAlerts>().0.list();
    let about_close = alerts
        .iter()
        .filter(|alert| alert.text.contains("species/close/"))
        .count();
    assert_eq!(about_close, 1, "{alerts:?}");
}

#[test]
fn a_close_mesh_lost_while_fitting_is_named_too() {
    let scratch = Scratch::new("gardens-close-notice-fitting");
    let folder = scratch.0.join(GARDENS_FOLDER);
    fixtures::write_close_release(&folder);
    let mut app = live_gardens_app_on(&scratch, folder);
    let file = layout::species_file(Tier::Close, fixtures::CLOSE_SPECIES);
    let line = close_line_naming(&app, &file);

    // The file matches its line, and no test hands its mesh over: the load fails.
    set_gardens(&mut app, "ultra");
    run_until_on_the_bar(&mut app, &line);

    let ReleaseCheck::Ready(release) = &app.world().resource::<GardenState>().release else {
        panic!("the gardens are refused");
    };
    let why = &release.lost_close()[fixtures::CLOSE_SPECIES];
    assert!(why.to_string().contains("does not load"), "{why}");
}

#[test]
fn a_late_close_file_puts_no_line_on_the_alerts_bar_until_it_fails() {
    let scratch = Scratch::new("gardens-close-notice-late");
    let folder = scratch.0.join(GARDENS_FOLDER);
    fixtures::write_close_release(&folder);
    let mut app = live_gardens_app_on(&scratch, folder.clone());
    let file = layout::species_file(Tier::Close, fixtures::CLOSE_SPECIES);
    make_the_read_never_return(&folder, &file);
    let line = close_line_naming(&app, &file);

    app.insert_resource(CloseWaitLimit(0.0));
    set_gardens(&mut app, "ultra");
    run_until(&mut app, "the fit without the late mesh", |app| {
        hand_over_the_files(app);
        count::<Fitted>(app) > 0
    });
    for _ in 0..WARM_FRAMES {
        app.update();
    }
    assert_eq!(on_the_bar(&app, &line).len(), 0, "late is not lost");

    std::fs::write(folder.join(&file), b"damaged on the way").expect("the FIFO takes the bytes");
    run_until_on_the_bar(&mut app, &line);
}

#[test]
fn a_refused_release_tells_the_player_why_while_gardens_are_chosen() {
    type Spoil = fn(&Path);
    let cases: [(&str, Spoil, &str); 2] = [
        (
            "absent",
            |folder| std::fs::remove_dir_all(folder).expect("the folder goes"),
            "gardens.unavailable.missing",
        ),
        (
            "other-city",
            fit_to_another_city,
            "gardens.unavailable.other-city",
        ),
    ];
    for (name, spoil, key) in cases {
        let scratch = Scratch::new(&format!("gardens-notice-{name}"));
        let folder = fixture_release(&scratch);
        spoil(&folder);
        let mut app = live_app_reading(&scratch, folder);
        settle_the_check(&mut app);
        app.update();
        let line = app.world().resource::<HomeText>().line(key).to_owned();
        assert_eq!(on_the_bar(&app, &line).len(), 1, "{name}: told once");

        set_gardens(&mut app, "off");
        app.update();
        assert_eq!(on_the_bar(&app, &line).len(), 0, "{name}: Off");

        set_gardens(&mut app, "low");
        app.update();
        assert_eq!(on_the_bar(&app, &line).len(), 1, "{name}: Low");

        let clicked = on_the_bar(&app, &line)[0];
        app.world_mut().resource_mut::<HomeAlerts>().0.take(clicked);
        app.update();
        app.update();
        assert_eq!(on_the_bar(&app, &line).len(), 0, "{name}: clicked away");
    }
}

/// The alerts bar's line for a release refused for `reason`.
fn unavailable_line(app: &App, reason: &str) -> String {
    app.world()
        .resource::<HomeText>()
        .line(&format!("gardens.unavailable.{reason}"))
        .to_owned()
}

/// Live Home storing `settings` on the release in `folder`, once its check has answered, and what
/// was logged on the way.
fn live_app_checked(
    scratch: &Scratch,
    folder: PathBuf,
    settings: &[(&str, &str)],
) -> (App, String) {
    let mut app = None;
    let log = logged_by(scratch, || {
        let mut home = live_app_storing(scratch, folder, settings);
        settle_the_check(&mut home);
        home.update();
        app = Some(home);
    });
    (app.expect("Home ran"), log)
}

#[test]
fn a_city_with_no_gardens_is_only_logged_while_no_quality_is_stored() {
    let cases: [(&str, &[(&str, &str)]); 2] = [
        ("unstored", NO_GARDENS_ROW),
        ("unknown", &[(GARDENS_SETTING, "lush")]),
    ];
    for (name, settings) in cases {
        let scratch = Scratch::new(&format!("gardens-quiet-{name}"));
        let folder = scratch.0.join("no-gardens");
        let (app, log) = live_app_checked(&scratch, folder, settings);

        assert_eq!(row(&app), GardenChoice::DEFAULT, "{name}");
        assert_eq!(refusal_of(&app), Some(Refusal::Missing), "{name}");
        let said = log
            .matches("Home: gardens unavailable reason=missing")
            .count();
        assert_eq!(said, 1, "{name}: {log}");
        let line = unavailable_line(&app, "missing");
        assert_eq!(on_the_bar(&app, &line).len(), 0, "{name}");
    }
}

#[test]
fn a_city_with_no_gardens_is_told_of_to_a_player_who_stores_a_quality() {
    for quality in ["low", "high", "ultra"] {
        let scratch = Scratch::new(&format!("gardens-told-{quality}"));
        let folder = scratch.0.join("no-gardens");
        let (app, _) = live_app_checked(&scratch, folder, &[(GARDENS_SETTING, quality)]);

        let line = unavailable_line(&app, "missing");
        assert_eq!(on_the_bar(&app, &line).len(), 1, "{quality}");
    }
}

#[test]
fn a_quality_stored_during_the_visit_brings_the_notice_of_no_gardens() {
    let scratch = Scratch::new("gardens-told-later");
    let folder = scratch.0.join("no-gardens");
    let (mut app, _) = live_app_checked(&scratch, folder, NO_GARDENS_ROW);
    let line = unavailable_line(&app, "missing");
    assert_eq!(on_the_bar(&app, &line).len(), 0);

    set_gardens(&mut app, "low");
    app.update();

    assert_eq!(on_the_bar(&app, &line).len(), 1);
}

#[test]
fn a_damaged_release_is_told_of_while_no_quality_is_stored() {
    type Spoil = fn(&Path);
    let cases: [(&str, Spoil, &str); 4] = [
        (
            "file-gone",
            |folder| std::fs::remove_file(folder.join("flowering.json")).expect("the file goes"),
            "missing",
        ),
        (
            "pin",
            |folder| fixtures::write(folder, "flowering.json", b"{\"keep\": []}"),
            "pin",
        ),
        (
            "invalid",
            |folder| {
                fixtures::write(folder, "garden-layout.json", b"{ not json");
                fixtures::seal(folder);
            },
            "invalid",
        ),
        ("other-city", fit_to_another_city, "other-city"),
    ];
    for (name, spoil, reason) in cases {
        let scratch = Scratch::new(&format!("gardens-damaged-{name}"));
        let folder = fixture_release(&scratch);
        spoil(&folder);
        let (app, _) = live_app_checked(&scratch, folder, NO_GARDENS_ROW);

        let line = unavailable_line(&app, reason);
        assert_eq!(on_the_bar(&app, &line).len(), 1, "{name}");
    }
}

#[test]
fn the_default_plants_a_release_without_a_close_tier_without_a_word() {
    let scratch = Scratch::new("gardens-default-two-tiers");
    let folder = fixture_release(&scratch);
    let mut app = None;
    let log = logged_by(&scratch, || {
        let mut home = live_app_storing(&scratch, folder, NO_GARDENS_ROW);
        stand_the_city(&mut home);
        home.update();
        settle_the_check(&mut home);
        dress_the_gardens(&mut home);
        app = Some(home);
    });
    let mut app = app.expect("Home ran");

    assert_eq!(plants(&mut app).len(), 2 * fixtures::PLANTS.len());
    assert_eq!(refusal_of(&app), None);
    let alerts = app.world().resource::<HomeAlerts>().0.list();
    assert!(
        alerts
            .iter()
            .all(|alert| !alert.text.contains("close-up detail")),
        "{alerts:?}"
    );
    assert!(log.matches("close mesh").count() <= 1, "{log}");
    let complaint = log
        .lines()
        .find(|line| line.contains("WARN") && line.contains("Home: garden"));
    assert_eq!(complaint, None, "{log}");
}

#[test]
fn the_default_is_told_of_a_close_mesh_it_cannot_use() {
    assert!(
        GardenChoice::DEFAULT.held_tiers().contains(&Tier::Close),
        "only a default with close meshes has one to miss"
    );
    let scratch = Scratch::new("gardens-default-close-lost");
    let folder = scratch.0.join(GARDENS_FOLDER);
    fixtures::write_close_release(&folder);
    let file = layout::species_file(Tier::Close, fixtures::CLOSE_SPECIES);
    std::fs::remove_file(folder.join(&file)).expect("the close file goes");
    let (mut app, _) = live_app_checked(&scratch, folder, NO_GARDENS_ROW);

    let line = close_line_naming(&app, &file);
    run_until_on_the_bar(&mut app, &line);
    assert_eq!(on_the_bar(&app, &line).len(), 1);
}

#[test]
fn every_garden_plant_wears_its_surface_matte() {
    let scratch = Scratch::new("gardens-matte");
    let mut app = planted_app_on(&scratch, "ultra", fixtures::write_close_release);
    for plant in plants(&mut app) {
        let material = the_garden_material(&app, plant.material);
        assert_eq!(material.base.base_color, TEST_SURFACE, "{}", plant.name);
        assert_eq!(
            material.base.reflectance, PLANT_REFLECTANCE,
            "{}",
            plant.name
        );
    }
}

#[test]
fn a_broken_plant_shader_is_told_of_once_like_files_that_cannot_be_used() {
    let scratch = Scratch::new("gardens-shader-notice");
    let folder = fixture_release(&scratch);
    let (mut app, _) = live_app_checked(&scratch, folder, NO_GARDENS_ROW);
    let reason = "told of on the bar".to_owned();

    app.world()
        .resource::<ShaderWatch<Plants>>()
        .publish(ShaderReport::Failed(reason.clone()));
    let log = logged_by(&scratch, || (0..3).for_each(|_| app.update()));

    assert_eq!(refusal_of(&app), Some(Refusal::Invalid));
    let error = GardenError::BrokenShader { reason };
    let refused_for_this = format!("gardens unavailable reason=invalid: {error}\n");
    assert_eq!(log.matches(&refused_for_this).count(), 1, "{log}");
    let line = unavailable_line(&app, "invalid");
    assert_eq!(on_the_bar(&app, &line).len(), 1);
}

#[test]
fn a_test_build_reads_no_installed_gardens() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()));

    add(&mut app, false);

    assert!(matches!(
        app.world().resource::<GardenFolder>().0,
        Err(GardenError::MissingFolder(_))
    ));
}

/// An hour of each light: noon, part way into the dusk and the night.
const NOON_TICK: HomeTick = 100;
const MID_DUSK_TICK: HomeTick = 183;
const NIGHT_TICK: HomeTick = 220;
/// The fixture species whose test surface glows, and the one whose surface does not.
const GLOWING_SPECIES: &str = "cypress";
const UNLIT_SPECIES: &str = "dandelion";

/// The glow of a file as the glTF loader reads it: a blue factor times a strength of 3.
fn file_glow() -> LinearRgba {
    LinearRgba::rgb(0.05, 0.2, 1.0) * 3.0
}

fn colour_of(glow: LinearRgba) -> [f32; 3] {
    [glow.red, glow.green, glow.blue]
}

/// Sets the hour's daylight without running a frame.
fn set_the_hour(app: &mut App, tick: HomeTick) {
    app.world_mut().resource_mut::<TableLight>().daylight_pm = daylight_pm(tick);
}

fn turn_to(app: &mut App, tick: HomeTick) {
    set_the_hour(app, tick);
    app.update();
}

/// The gardens at High, planted, with no file handed over yet. No frame may run before the files
/// are there: their loads, which have no source here, would report and refuse the gardens.
fn gardens_awaiting_files(scratch: &Scratch) -> App {
    let folder = fixture_release(scratch);
    let mut app = gardens_app(scratch, folder, &[(GARDENS_SETTING, "high")]);
    settle_the_check(&mut app);
    app
}

/// Hands every surface of the glowing species over with `file_glow`; the files handed over after
/// keep what is there.
fn hand_over_the_glow(app: &mut App) {
    supply_surface_handles(app);
    let surfaces: Vec<_> = app
        .world()
        .resource::<GardenSpecies>()
        .0
        .iter()
        .filter(|((_, species), _)| species == GLOWING_SPECIES)
        .map(|(_, meshes)| meshes.surface.as_ref().unwrap().id())
        .collect();
    assert_eq!(surfaces.len(), Tier::EVERY_PLANT.len());
    for surface in surfaces {
        hand_over(app, surface, || StandardMaterial {
            emissive: file_glow(),
            ..StandardMaterial::from_color(TEST_SURFACE)
        });
    }
}

/// Settled gardens at High in which one species glows.
fn glowing_gardens(scratch: &Scratch) -> App {
    let mut app = gardens_awaiting_files(scratch);
    hand_over_the_glow(&mut app);
    dress_the_gardens(&mut app);
    app
}

/// The material of every mesh planted of `species`.
fn materials_of(app: &mut App, species: &str) -> Vec<AssetId<GardenMaterial>> {
    let materials: Vec<_> = plants(app)
        .into_iter()
        .filter(|plant| fixture_of(&plant.name).0.1 == species)
        .map(|plant| plant.material)
        .collect();
    assert!(!materials.is_empty(), "no {species} is planted");
    materials
}

fn glows_of(app: &mut App, species: &str) -> Vec<LinearRgba> {
    materials_of(app, species)
        .into_iter()
        .map(|id| the_garden_material(app, id).base.emissive)
        .collect()
}

fn material_events(app: &App) -> MessageCursor<AssetEvent<GardenMaterial>> {
    app.world()
        .resource::<Messages<AssetEvent<GardenMaterial>>>()
        .get_cursor_current()
}

/// The materials written since `events` was last read.
fn written_since(
    app: &App,
    events: &mut MessageCursor<AssetEvent<GardenMaterial>>,
) -> BTreeSet<AssetId<GardenMaterial>> {
    let messages = app
        .world()
        .resource::<Messages<AssetEvent<GardenMaterial>>>();
    events
        .read(messages)
        .filter_map(|event| match event {
            AssetEvent::Modified { id } => Some(*id),
            _ => None,
        })
        .collect()
}

#[test]
fn by_day_a_glowing_plant_has_no_glow() {
    let scratch = Scratch::new("gardens-glow-day");
    let mut app = glowing_gardens(&scratch);
    turn_to(&mut app, NIGHT_TICK);

    turn_to(&mut app, NOON_TICK);

    for glow in glows_of(&mut app, GLOWING_SPECIES) {
        assert_eq!(colour_of(glow), [0.0; 3]);
    }
}

#[test]
fn at_night_a_glowing_plant_has_exactly_its_files_glow() {
    let scratch = Scratch::new("gardens-glow-night");
    let mut app = glowing_gardens(&scratch);

    turn_to(&mut app, NIGHT_TICK);

    for glow in glows_of(&mut app, GLOWING_SPECIES) {
        assert_eq!(glow, file_glow());
    }
}

#[test]
fn at_dusk_a_glowing_plant_glows_between_nothing_and_its_files_glow() {
    let scratch = Scratch::new("gardens-glow-dusk");
    let mut app = glowing_gardens(&scratch);

    turn_to(&mut app, MID_DUSK_TICK);

    for glow in glows_of(&mut app, GLOWING_SPECIES) {
        for (lit, full) in colour_of(glow).into_iter().zip(colour_of(file_glow())) {
            assert!(0.0 < lit && lit < full, "{lit} of {full}");
        }
    }
}

#[test]
fn a_plant_without_a_glow_is_left_as_it_was_by_day_and_by_night() {
    let scratch = Scratch::new("gardens-glow-none");
    let mut app = glowing_gardens(&scratch);
    let unlit = materials_of(&mut app, UNLIT_SPECIES);
    let mut events = material_events(&app);

    for tick in [NIGHT_TICK, MID_DUSK_TICK, NOON_TICK] {
        turn_to(&mut app, tick);
        let written = written_since(&app, &mut events);
        assert!(unlit.iter().all(|id| !written.contains(id)), "tick {tick}");
        for glow in glows_of(&mut app, UNLIT_SPECIES) {
            assert_eq!(glow, LinearRgba::BLACK, "tick {tick}");
        }
    }
}

#[test]
fn a_standing_hour_writes_no_garden_material() {
    let scratch = Scratch::new("gardens-glow-standing");
    let mut app = glowing_gardens(&scratch);
    let glowing: BTreeSet<_> = materials_of(&mut app, GLOWING_SPECIES)
        .into_iter()
        .collect();
    let mut events = material_events(&app);

    for tick in [NIGHT_TICK, MID_DUSK_TICK, NOON_TICK] {
        turn_to(&mut app, tick);
        assert_eq!(written_since(&app, &mut events), glowing, "tick {tick}");
        for _ in 0..3 {
            app.update();
            assert!(written_since(&app, &mut events).is_empty(), "tick {tick}");
        }
    }
}

#[test]
fn settled_gardens_leave_species_and_materials_unchanged_until_a_surface_changes() {
    let scratch = Scratch::new("gardens-glow-idle");
    let mut app = glowing_gardens(&scratch);
    turn_to(&mut app, NIGHT_TICK);
    // Let Bevy publish the last material changes and the systems observe them.
    for _ in 0..3 {
        app.update();
    }
    let ticks = |app: &App| {
        let world = app.world();
        (
            world.resource_ref::<GardenSpecies>().last_changed(),
            world
                .resource_ref::<Assets<GardenMaterial>>()
                .last_changed(),
        )
    };
    let settled = ticks(&app);
    for _ in 0..3 {
        app.update();
        assert_eq!(ticks(&app), settled);
    }

    let id = materials_of(&mut app, GLOWING_SPECIES)[0];
    app.world_mut()
        .resource_mut::<Assets<GardenMaterial>>()
        .get_mut(id)
        .unwrap()
        .base
        .emissive = LinearRgba::BLACK;
    app.update();
    assert_eq!(the_garden_material(&app, id).base.emissive, file_glow());
}

#[test]
fn a_surface_adopted_at_noon_or_at_night_has_the_glow_of_its_hour_at_once() {
    for (name, tick, expected) in [
        ("noon", NOON_TICK, [0.0; 3]),
        ("night", NIGHT_TICK, colour_of(file_glow())),
    ] {
        let scratch = Scratch::new(&format!("gardens-glow-adopted-{name}"));
        let mut app = gardens_awaiting_files(&scratch);
        set_the_hour(&mut app, tick);
        hand_over_the_glow(&mut app);
        hand_over_the_files(&mut app);

        app.update();

        for id in materials_of(&mut app, GLOWING_SPECIES) {
            let surface = the_garden_material(&app, id).base;
            assert_eq!(surface.base_color, TEST_SURFACE, "{name}: adopted");
            assert_eq!(colour_of(surface.emissive), expected, "{name}");
        }
    }
}

#[test]
fn without_the_table_light_no_glow_is_written() {
    let scratch = Scratch::new("gardens-glow-no-light");
    let mut app = gardens_awaiting_files(&scratch);
    app.world_mut().remove_resource::<TableLight>();
    hand_over_the_glow(&mut app);

    dress_the_gardens(&mut app);

    for glow in glows_of(&mut app, GLOWING_SPECIES) {
        assert_eq!(glow, file_glow(), "the adopted surface as it was copied");
    }
}

/// The fixture release with far shapes, dressed at `quality`.
fn gardens_with_far_shapes(scratch: &Scratch, quality: &str) -> App {
    let folder = scratch.0.join(GARDENS_FOLDER);
    fixtures::write_far_release(&folder);
    // No loader is there for the far files: planting waits until that has shown.
    let mut app = gardens_app_with(scratch, folder, &[(GARDENS_SETTING, quality)], |app| {
        app.init_asset::<Gltf>();
    });
    // Requests can precede planting while the far files or Ultra checks are pending. Supply
    // each asset before the next update can report its missing loader. Give glow first.
    run_until(&mut app, "the planting", |app| {
        hand_over_the_far_glow(app);
        hand_over_the_files(app);
        count::<GardenRoot>(app) > 0
    });
    warm_the_pipelines(&mut app);
    assert_eq!(count::<Fitted>(&mut app), 1, "{quality}: fitted");
    if quality == "ultra" {
        let species = app.world().resource::<GardenSpecies>();
        assert!(species.close_of(fixtures::CLOSE_SPECIES).is_some());
    }
    app
}

/// Hands the glowing species' surfaces over with `file_glow`, in whatever tiers are asked for.
fn hand_over_the_far_glow(app: &mut App) {
    supply_surface_handles(app);
    let surfaces: Vec<_> = app
        .world()
        .resource::<GardenSpecies>()
        .0
        .iter()
        .filter(|((_, species), _)| species == GLOWING_SPECIES)
        .map(|(_, meshes)| meshes.surface.as_ref().unwrap().id())
        .collect();
    for surface in surfaces {
        hand_over(app, surface, || StandardMaterial {
            emissive: file_glow(),
            ..StandardMaterial::from_color(TEST_SURFACE)
        });
    }
}

/// The materials of the far shapes, in the release's order.
fn far_materials(app: &mut App) -> Vec<GardenMaterial> {
    let world = app.world_mut();
    let mut shapes: Vec<(String, AssetId<GardenMaterial>)> = world
        .query_filtered::<(&GardenDecoration, &MeshMaterial3d<GardenMaterial>), With<FarGroup>>()
        .iter(world)
        .map(|(shape, material)| (shape.0.clone(), material.id()))
        .collect();
    shapes.sort();
    shapes
        .into_iter()
        .map(|(_, id)| the_garden_material(app, id))
        .collect()
}

#[test]
fn far_shapes_stand_at_high_and_ultra_and_not_at_low() {
    for (quality, expected) in [("low", 0), ("high", 2), ("ultra", 2)] {
        let scratch = Scratch::new(&format!("gardens-far-{quality}"));
        let mut app = gardens_with_far_shapes(&scratch, quality);
        assert_eq!(count::<FarGroup>(&mut app), expected, "{quality}");
    }
}

#[test]
fn a_far_shape_stands_in_its_box_from_its_distance_on_without_shadow_or_tag() {
    let scratch = Scratch::new("gardens-far-plain");
    let mut app = gardens_with_far_shapes(&scratch, "ultra");
    let world = app.world_mut();
    let mut shapes: Vec<_> = world
        .query_filtered::<(
            &GardenDecoration,
            &VisibilityRange,
            &Aabb,
            &Transform,
            &Pickable,
            (Has<NoAutoAabb>, Has<NotShadowCaster>, Has<MeshTag>),
        ), With<FarGroup>>()
        .iter(world)
        .collect();
    shapes.sort_by_key(|(name, ..)| name.0.clone());

    assert_eq!(shapes.len(), fixtures::FAR_FROM_M.len());
    for (number, (_, range, bounds, stands, pickable, marks)) in shapes.into_iter().enumerate() {
        let (_, _, east, south, height, _) = fixtures::PLANTS[number];
        let expected = far_shape_range(fixtures::FAR_FROM_M[number]);
        assert_eq!(describe(range), describe(&expected), "shape {number}");
        assert_eq!(
            Vec3::from(bounds.half_extents),
            vec3(2.0, height / 2.0, 2.0)
        );
        assert_eq!(Vec3::from(bounds.center), Vec3::ZERO);
        assert_eq!(stands.translation, vec3(east, 1.0 + height / 2.0, south));
        assert_eq!(*pickable, Pickable::IGNORE);
        assert_eq!(marks, (true, true, false), "its own box, no shadow, no tag");
    }
}

#[test]
fn a_plant_with_a_far_shape_ends_and_one_without_draws_as_ever() {
    let scratch = Scratch::new("gardens-far-ends");
    let mut with = gardens_with_far_shapes(&scratch, "high");
    let other = Scratch::new("gardens-far-ends-without");
    let folder = other.0.join(GARDENS_FOLDER);
    fixtures::write_close_release(&folder);
    let mut without = gardens_app(&other, folder, &[(GARDENS_SETTING, "high")]);
    settle_the_check(&mut without);
    dress_the_gardens(&mut without);

    let ranges = |app: &mut App| -> BTreeMap<String, VisibilityRange> {
        plants(app)
            .into_iter()
            .filter(|plant| !plant.name.starts_with("far "))
            .map(|plant| (plant.name, plant.range))
            .collect()
    };
    let (with, without) = (ranges(&mut with), ranges(&mut without));
    let names = |ranges: &BTreeMap<String, VisibilityRange>| -> Vec<String> {
        ranges.keys().cloned().collect()
    };
    assert_eq!(names(&with), names(&without));
    for (name, range) in &with {
        let number = ["sky-0", "sky-1"]
            .iter()
            .position(|plant| name.starts_with(plant));
        let Some(number) = number.filter(|_| name.ends_with("distance")) else {
            if number.is_none() {
                assert_eq!(describe(range), describe(&without[name]), "{name}");
            }
            continue;
        };
        let half_height = fixtures::PLANTS[number].4 / 2.0;
        let radius_m = vec3(2.0, half_height, 2.0).length();
        let gone = gone_to_its_far_shape(fixtures::FAR_FROM_M[number], radius_m);
        assert_eq!(range.end_margin, gone, "{name}");
    }
}

#[test]
fn a_far_shape_glows_with_its_species_and_the_others_do_not() {
    let scratch = Scratch::new("gardens-far-glow");
    let mut app = gardens_with_far_shapes(&scratch, "high");
    for (tick, expected) in [
        (NIGHT_TICK, colour_of(file_glow())),
        (NOON_TICK, [0.0; 3]),
        (NIGHT_TICK, colour_of(file_glow())),
    ] {
        turn_to(&mut app, tick);
        let glows: Vec<_> = far_materials(&mut app)
            .iter()
            .map(|material| colour_of(material.base.emissive))
            .collect();
        assert_eq!(glows, [expected, [0.0; 3]], "tick {tick}");
    }
}

#[test]
fn far_shapes_stand_still_and_let_light_through_only_at_ultra() {
    for (quality, light) in [("high", 0.0), ("ultra", fixtures::FAR_LIGHT)] {
        let scratch = Scratch::new(&format!("gardens-far-light-{quality}"));
        let mut app = gardens_with_far_shapes(&scratch, quality);
        for material in far_materials(&mut app) {
            assert_eq!(material.extension.wind.breeze.to_bits(), 0.0_f32.to_bits());
            assert_eq!(
                material.base.diffuse_transmission.to_bits(),
                light.to_bits(),
                "{quality}"
            );
        }
    }
}

#[test]
fn off_lets_go_of_the_far_shapes() {
    let scratch = Scratch::new("gardens-far-off");
    let mut app = gardens_with_far_shapes(&scratch, "high");

    set_gardens(&mut app, "off");
    app.update();

    assert_eq!(count::<FarGroup>(&mut app), 0);
    assert!(app.world().resource::<FarGreen>().is_empty());
}
