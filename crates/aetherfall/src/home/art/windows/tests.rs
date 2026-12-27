use std::time::Duration;

use af_home::time::TICKS_PER_DAY;
use bevy::{
    asset::RenderAssetUsages, ecs::schedule::SingleThreadedExecutor, math::Vec4Swizzles,
    shader::ShaderImport, state::app::StatesPlugin, time::TimeUpdateStrategy,
};

use super::{
    super::{
        look::home_daylight_at,
        water::{ShaderReport, shader_build},
    },
    *,
};
use crate::{
    home::{
        live_home_app,
        tests::{add_headless_visibility, stand_the_clock_at},
    },
    tests::{Scratch, logged_by},
};

const NOON: HomeTick = 100;
const EVENING: HomeTick = 208;
const HOUSE: &str = "rc-24-southwest-dome";

/// The panes as `add` wires them, in an app without a renderer.
fn pane_app() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin));
    app.init_asset::<Image>()
        .init_asset::<Shader>()
        .init_asset::<StandardMaterial>()
        .init_resource::<HomeLookSetting>()
        .insert_resource(HomeMode::Live)
        .insert_state(AppState::Home);
    add(&mut app);
    list_pictures(&mut app, &[LIT_ROOMS, DAY_ROOMS]);
    app
}

/// A city that lists these maps.
fn list_pictures(app: &mut App, maps: &[&'static str]) {
    let server = app.world().resource::<AssetServer>();
    let maps = maps
        .iter()
        .map(|&map| server.load(AssetPath::from(map).with_source(city::SOURCE)))
        .collect();
    app.insert_resource(NewCity::holding(maps));
}

fn source(app: &mut App) -> Handle<StandardMaterial> {
    app.world_mut()
        .resource_mut::<Assets<StandardMaterial>>()
        .add(StandardMaterial::default())
}

/// The pane of one level under a node called `window`, as the model has it.
fn pane(app: &mut App, material: &Handle<StandardMaterial>, window: &str) -> Entity {
    glass_under(app, material, window, PANE)
}

/// A pane whose model calls its glass `glass`, one level below a node called `window`.
fn glass_under(
    app: &mut App,
    material: &Handle<StandardMaterial>,
    window: &str,
    glass: &str,
) -> Entity {
    let window = app.world_mut().spawn(Name::new(window.to_owned())).id();
    let level = (Name::new("tall-window-far"), ChildOf(window));
    let level = app.world_mut().spawn(level).id();
    let mesh = (
        Mesh3d::default(),
        MeshMaterial3d(material.clone()),
        GltfMaterialName(glass.to_owned()),
        ChildOf(level),
    );
    app.world_mut().spawn(mesh).id()
}

fn window(number: usize) -> String {
    format!("{HOUSE}{WINDOW_MARK}{number:02}")
}

fn glass_of(app: &App, mesh: Entity) -> Option<AssetId<PaneMaterial>> {
    let worn = app.world().get::<MeshMaterial3d<PaneMaterial>>(mesh);
    worn.map(|material| material.0.id())
}

fn is_plain(app: &App, mesh: Entity) -> bool {
    app.world()
        .get::<MeshMaterial3d<StandardMaterial>>(mesh)
        .is_some()
}

fn tag_of(app: &App, mesh: Entity) -> Option<u32> {
    app.world().get::<MeshTag>(mesh).map(|tag| tag.value)
}

fn rooms_of(app: &App, mesh: Entity) -> &Rooms {
    let glass = glass_of(app, mesh).expect("a pane with a room");
    let materials = app.world().resource::<Assets<PaneMaterial>>();
    &materials.get(glass).expect("the pane's material").extension
}

/// What Home's cover still misses, with all uploaded and built.
fn cover_misses(app: &mut App) -> Vec<&'static str> {
    let ready = crate::home::picture_prepared(
        app.world_mut(),
        |_| true,
        |_| true,
        |_| true,
        &mut Vec::new(),
    );
    ready
        .into_iter()
        .filter_map(|(name, ready)| (!ready).then_some(name))
        .collect()
}

#[test]
fn all_panes_share_one_material_and_each_carries_its_windows_tag() {
    let mut app = pane_app();
    let plain = source(&mut app);
    let panes = [0, 1, 2].map(|number| pane(&mut app, &plain, &window(number)));

    app.update();

    for (number, pane) in panes.into_iter().enumerate() {
        assert!(!is_plain(&app, pane), "one material per mesh");
        assert_eq!(glass_of(&app, pane), glass_of(&app, panes[0]));
        let WindowTag(tag) = WindowTag::of_window(HOUSE, number);
        assert_eq!(tag_of(&app, pane), Some(tag));
    }
    assert!(!pending(app.world()));
    assert_eq!(cover_misses(&mut app), [""; 0]);
}

/// Puts the pictures of the rooms into main memory only, as the city loads its shared maps.
fn hold_the_pictures(app: &mut App) -> [Handle<Image>; 2] {
    let pictures =
        pictures_of(Behind::Room, app.world().get_resource::<NewCity>()).expect("both are listed");
    let mut images = app.world_mut().resource_mut::<Assets<Image>>();
    for picture in &pictures {
        let held = Image {
            asset_usage: RenderAssetUsages::MAIN_WORLD,
            ..default()
        };
        images.insert(picture.id(), held).expect("a known handle");
    }
    pictures
}

fn usages(app: &App, pictures: &[Handle<Image>; 2]) -> [RenderAssetUsages; 2] {
    let images = app.world().resource::<Assets<Image>>();
    pictures
        .each_ref()
        .map(|picture| images.get(picture).expect("the picture").asset_usage)
}

/// Only what a model's own material binds is released for it, and no model binds the rooms.
#[test]
fn the_pictures_of_the_rooms_go_to_the_graphics_card() {
    let mut app = pane_app();
    let pictures = hold_the_pictures(&mut app);
    app.update();
    let held = [RenderAssetUsages::MAIN_WORLD; 2];
    assert_eq!(usages(&app, &pictures), held, "no pane");

    let plain = source(&mut app);
    pane(&mut app, &plain, &window(0));
    app.update();

    assert_eq!(
        usages(&app, &pictures),
        [RenderAssetUsages::RENDER_WORLD; 2]
    );
}

#[test]
fn the_pictures_wait_until_the_city_draws() {
    let mut app = pane_app();
    let plain = source(&mut app);
    pane(&mut app, &plain, &window(0));
    app.update();
    let pictures = hold_the_pictures(&mut app);
    app.insert_resource(NewCity::awaiting());

    app.update();

    let held = [RenderAssetUsages::MAIN_WORLD; 2];
    assert_eq!(usages(&app, &pictures), held);
}

#[test]
fn a_mesh_of_another_material_stays_plain_and_holds_no_cover() {
    let mut app = pane_app();
    let plain = source(&mut app);
    let bronze = pane(&mut app, &plain, &window(0));
    app.world_mut()
        .entity_mut(bronze)
        .insert(GltfMaterialName("Window | Bronze".to_owned()));

    app.update();

    assert!(is_plain(&app, bronze));
    assert!(!pending(app.world()));
}

#[test]
fn the_cover_waits_for_the_shader_and_no_longer() {
    let mut app = pane_app();
    app.insert_resource(PaneShader(Handle::default()));
    let plain = source(&mut app);
    let glass = pane(&mut app, &plain, &window(0));
    app.update();
    assert!(pending(app.world()), "while the shader loads");

    app.world_mut().remove_resource::<PaneShader>();
    app.update();

    assert!(glass_of(&app, glass).is_some());
    assert!(!pending(app.world()));
}

#[test]
fn a_city_without_the_windows_holds_no_cover() {
    let mut app = pane_app();
    app.insert_resource(PaneShader(Handle::default()));

    app.update();

    assert!(!pending(app.world()));
    assert!(app.world().resource::<Assets<PaneMaterial>>().is_empty());
}

#[test]
fn without_the_pictures_or_a_windows_name_a_pane_stays_plain_and_holds_no_cover() {
    for (maps, name) in [
        (&[][..], window(0)),
        (&[LIT_ROOMS][..], window(0)),
        (&[LIT_ROOMS, DAY_ROOMS][..], "a-node".to_owned()),
    ] {
        let mut app = pane_app();
        list_pictures(&mut app, maps);
        let plain = source(&mut app);
        let glass = pane(&mut app, &plain, &name);

        (0..3).for_each(|_| app.update());

        assert!(is_plain(&app, glass), "{maps:?} {name}");
        assert!(!pending(app.world()));
        assert_eq!(cover_misses(&mut app), [""; 0]);
    }
}

#[test]
fn a_broken_shader_puts_the_plain_glass_back_with_one_warning_and_holds_no_cover() {
    let scratch = Scratch::new("tall-windows-broken-shader");
    let mut app = pane_app();
    app.edit_schedule(PostUpdate, |schedule| {
        // On the test's thread, where `logged_by` listens.
        schedule.set_executor(SingleThreadedExecutor::new());
    });
    let plain = source(&mut app);
    let early = pane(&mut app, &plain, &window(0));
    app.update();
    assert!(glass_of(&app, early).is_some());

    app.world()
        .resource::<ShaderWatch<Pane>>()
        .publish(ShaderReport::Failed("expected `;`".into()));
    let mut late = None;
    let log = logged_by(&scratch, || {
        app.update();
        late = Some(pane(&mut app, &plain, &window(1)));
        (0..2).for_each(|_| app.update());
    });

    for pane in [early, late.expect("a later pane")] {
        assert!(is_plain(&app, pane));
        assert_eq!((glass_of(&app, pane), tag_of(&app, pane)), (None, None));
    }
    assert_eq!(log.matches("Tall windows:").count(), 1, "{log}");
    assert!(!pending(app.world()));
    assert_eq!(cover_misses(&mut app), [""; 0]);
}

/// Live Home with a city that lists the rooms, and one pane in it.
fn home_with_a_pane(scratch: &Scratch) -> (App, Entity) {
    let mut app = live_home_app(scratch, add_headless_visibility);
    list_pictures(&mut app, &[LIT_ROOMS, DAY_ROOMS, hall::LIT, hall::DAY]);
    let plain = source(&mut app);
    let glass = pane(&mut app, &plain, &window(0));
    app.update();
    (app, glass)
}

#[test]
fn the_rooms_have_the_clocks_lamps_and_daylight_and_mirror_its_sky() {
    let scratch = Scratch::new("tall-windows-hours");
    let (mut app, glass) = home_with_a_pane(&scratch);

    stand_the_clock_at(&mut app, NOON);
    let noon = rooms_of(&app, glass).clone();
    assert_eq!(noon.lamps.shares, [Vec4::ZERO; LAMP_VECTORS]);
    assert_eq!(noon.lamps.day_cd_m2, DAY_CD_M2);
    assert_eq!(
        noon.surroundings,
        Surroundings::of_the_hour(home_daylight_at(NOON), 0.0)
    );

    stand_the_clock_at(&mut app, EVENING);
    let evening = rooms_of(&app, glass);
    assert!(evening.lamps.shares.iter().any(|&four| four != Vec4::ZERO));
    assert_eq!(evening.lamps.day_cd_m2, 0.0);
}

#[test]
fn the_same_hour_of_another_night_has_other_lamps() {
    const DEAD_OF_NIGHT: HomeTick = 228;
    let scratch = Scratch::new("tall-windows-nights");
    let (mut app, glass) = home_with_a_pane(&scratch);
    // Jump from noon once, then change nights without changing the displayed hour.
    stand_the_clock_at(&mut app, NOON);
    let mut lamps_at = |tick| {
        stand_the_clock_at(&mut app, tick);
        rooms_of(&app, glass).lamps
    };

    let first = lamps_at(DEAD_OF_NIGHT);
    let second = lamps_at(DEAD_OF_NIGHT + TICKS_PER_DAY);

    assert_ne!(first, second);
    assert_eq!(first, Lamps::at(Hour(228.0), Night::at(DEAD_OF_NIGHT)));
    assert_eq!(
        second,
        Lamps::at(Hour(228.0), Night::at(DEAD_OF_NIGHT + TICKS_PER_DAY))
    );
    assert_eq!(lamps_at(DEAD_OF_NIGHT), first);
}

#[test]
fn a_clock_that_stands_writes_no_material() {
    let scratch = Scratch::new("tall-windows-still-hour");
    let (mut app, _) = home_with_a_pane(&scratch);
    stand_the_clock_at(&mut app, EVENING);
    app.update();
    let shown_at = app.world().resource_ref::<ShownHour>().last_changed();
    let mut cursor = app
        .world()
        .resource::<Messages<AssetEvent<PaneMaterial>>>()
        .get_cursor_current();
    let mut writes = |app: &mut App| {
        app.update();
        let events = app.world().resource::<Messages<AssetEvent<PaneMaterial>>>();
        cursor
            .read(events)
            .filter(|event| matches!(event, AssetEvent::Modified { .. }))
            .count()
    };

    assert_eq!((0..5).map(|_| writes(&mut app)).sum::<usize>(), 0);
    assert_eq!(
        app.world().resource_ref::<ShownHour>().last_changed(),
        shown_at
    );

    stand_the_clock_at(&mut app, NOON);
    assert!(writes(&mut app) > 0, "a new hour is written");
    assert_ne!(
        app.world().resource_ref::<ShownHour>().last_changed(),
        shown_at
    );
}

#[test]
fn the_lamps_glide_to_the_next_tick_over_several_frames() {
    let scratch = Scratch::new("tall-windows-glide");
    let (mut app, glass) = home_with_a_pane(&scratch);
    let frame = Duration::from_millis(16);
    app.insert_resource(TimeUpdateStrategy::ManualDuration(frame));
    stand_the_clock_at(&mut app, EVENING);
    let before = rooms_of(&app, glass).lamps;

    stand_the_clock_at(&mut app, EVENING + 1);
    let first = rooms_of(&app, glass).lamps;
    (0..100).for_each(|_| app.update());
    let last = rooms_of(&app, glass).lamps;

    let next = Lamps::at(Hour(209.0), Night::at(EVENING + 1));
    assert_eq!(last, next);
    assert_ne!(first, last);
    assert_ne!(first, before);
}

#[test]
fn the_panes_follow_a_running_clock_and_go_at_once_to_one_that_was_set() {
    let frame_s = 0.016;
    let near = |hour: Hour, tick: f32| (hour.0 - tick).abs() < 1e-3;

    let on_the_way = glided(Hour(200.0), Hour(201.0), frame_s);
    assert!((200.0..201.0).contains(&on_the_way.0) && on_the_way.0 > 200.0);
    let over_midnight = glided(Hour(239.9), Hour(0.0), frame_s);
    assert!(over_midnight.0 > 239.9 && over_midnight.0 < 240.0);
    assert!(
        near(glided(Hour(239.0), Hour(1.0), 10.0), 1.0),
        "a long frame"
    );

    assert_eq!(glided(Hour(100.0), Hour(200.0), frame_s), Hour(200.0));
    assert_eq!(glided(Hour(200.0), Hour(190.0), frame_s), Hour(190.0));
    assert_eq!(glided(Hour(200.0), Hour(200.0), frame_s), Hour(200.0));
}

#[test]
fn neighbours_have_different_rooms_and_a_house_shows_every_look() {
    let looks: Vec<u32> = (0..8)
        .map(|number| WindowTag::of_window(HOUSE, number).0 & 7)
        .collect();

    for pair in looks.windows(2) {
        assert_ne!(pair[0] & 3, pair[1] & 3);
    }
    let mut every_look = looks;
    every_look.sort_unstable();
    assert_eq!(every_look, [0, 1, 2, 3, 4, 5, 6, 7]);
}

#[test]
fn a_node_is_a_window_by_its_house_and_number() {
    let tag = WindowTag::of_window(HOUSE, 7);

    assert_eq!(WindowTag::of_node(&window(7)), Some(tag));
    for name in [HOUSE, "tall-window-far", "rc-24.window-", "rc-24.window-x"] {
        assert_eq!(WindowTag::of_node(name), None, "{name}");
    }
}

#[test]
fn a_room_grows_dark_faster_than_the_street() {
    let day_at =
        |tick: u16| Lamps::at(Hour(f32::from(tick)), Night::at(tick.into())).day_cd_m2 / DAY_CD_M2;

    assert_eq!(day_at(180), 1.0);
    assert!((day_at(190) - 0.28).abs() < 0.01, "{}", day_at(190));
    assert_eq!(day_at(200), 0.0);
}

/// The asset loader fetches what a shader borrows from by its file's path. A name under
/// `aetherfall::` belongs to the shaders this crate registers by hand, and none of those is
/// borrowed from here: the pane's shader would wait for it for ever.
#[test]
fn the_shaders_borrow_only_from_bevy_and_from_files_beside_them() {
    let assets = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets");
    let is_shader = |name: &str| std::path::Path::new(&format!("{assets}{name}.wesl")).is_file();
    for (shader, borrowed_files) in [(SHADER_PATH, 4), (HALL_SHADER, 1), (BOX_SHADER, 0)] {
        let mut files = 0;
        for import in Shader::from_wesl(shader_build::source(shader), shader).imports {
            match import {
                // Bevy lists a file, and what is taken from it as if that were a file inside it.
                ShaderImport::AssetPath(path) if is_shader(&path) => files += 1,
                ShaderImport::AssetPath(path) => {
                    let file = path.rsplit_once('/').map(|(file, _)| file);
                    assert!(file.is_some_and(is_shader), "there is no shader {path}");
                }
                ShaderImport::Custom(name) => {
                    assert!(name.starts_with("bevy_"), "nobody registers {name}");
                }
            }
        }
        assert_eq!(files, borrowed_files, "{shader}");
    }
}

const HALL_SHADER: &str = "shaders/city_hall.wesl";
const BOX_SHADER: &str = "shaders/room_box.wesl";

/// The pane's shader as its pipeline with these defs gets it.
fn built_pane(defs: &[&str], view: &[&str]) -> String {
    const MESH: &[&str] = &[
        "VERTEX_POSITIONS",
        "VERTEX_NORMALS",
        "VERTEX_UVS",
        "VERTEX_UVS_A",
        "VERTEX_TANGENTS",
        "VERTEX_OUTPUT_INSTANCE_INDEX",
        "VIEW_PROJECTION_PERSPECTIVE",
        "SHADOW_FILTER_METHOD_GAUSSIAN",
        "STANDARD_MATERIAL_NORMAL_MAP",
    ];
    // The harness finds no neighbour of a file, only a library's modules: the files beside the
    // pane's are handed to it as one.
    let beside = |file: &str| shader_build::source(file).replace("super::", "library::");
    let [metal, sky, hall, room] = [
        "shaders/city_metal.wesl",
        "shaders/home_clear_sky.wesl",
        HALL_SHADER,
        BOX_SHADER,
    ]
    .map(beside);
    let library = [
        ("library::city_metal", metal.as_str()),
        ("library::home_clear_sky", &sky),
        ("library::city_hall", &hall),
        ("library::room_box", &room),
    ];
    shader_build::compile(
        SHADER_PATH,
        &beside(SHADER_PATH),
        &[MESH, defs, view],
        &library,
    )
    .unwrap_or_else(|error| panic!("{defs:?} {view:?}: {error}"))
}

#[test]
fn a_window_draws_its_room_and_a_gate_the_hall_in_every_build() {
    for view in [shader_build::PLAIN_VIEW, shader_build::CITY_LOOK] {
        for range in [&[][..], &["VISIBILITY_RANGE_DITHER"][..]] {
            let window = built_pane(range, view);
            assert!(window.contains("room_behind(") && !window.contains("hall_behind("));

            let gate = built_pane(&[range, &[hall::SHADER_DEF]].concat(), view);
            assert!(gate.contains("hall_behind("));
        }
    }
}

#[test]
fn the_shader_reads_the_lamps_in_their_field_order() {
    assert_eq!(
        shader_build::wgsl_fields(&shader_build::source(BOX_SHADER), "Lamps"),
        ["shares", "lit_cd_m2", "day_cd_m2"]
    );
}

#[test]
fn only_the_halls_pipelines_get_its_def() {
    use bevy::{render::render_resource::FragmentState, shader::ShaderDefVal};

    let defs_of = |behind: Behind| {
        let mut descriptor = RenderPipelineDescriptor {
            fragment: Some(FragmentState::default()),
            ..default()
        };
        let rooms = Rooms::new(behind, [Handle::default(), Handle::default()]);
        Behind::from(&rooms).define(&mut descriptor);
        descriptor.fragment.expect("kept").shader_defs
    };

    assert_eq!(
        defs_of(Behind::Hall),
        [ShaderDefVal::from(hall::SHADER_DEF)]
    );
    assert!(defs_of(Behind::Room).is_empty());

    let mut shadow_pass = RenderPipelineDescriptor::default();
    Behind::Hall.define(&mut shadow_pass);
    assert!(shadow_pass.fragment.is_none());
}

/// The numbers of the constant `name` in the hall's shader, in order.
fn hall_numbers(name: &str) -> Vec<f32> {
    let source = shader_build::source(HALL_SHADER);
    let (_, value) = source
        .split_once(&format!("const {name}: "))
        .and_then(|(_, rest)| rest.split_once(';')?.0.split_once('='))
        .unwrap_or_else(|| panic!("no constant {name}"));
    value
        .split(|sign: char| !sign.is_ascii_digit() && !"-.".contains(sign))
        // What is left of a type's name, as the 4 of `vec4`, has no point.
        .filter(|number| number.contains('.'))
        .map(|number| number.parse().expect("a number"))
        .collect()
}

#[test]
fn the_halls_drawings_keep_clear_of_each_other_on_their_sheet() {
    let sides = hall_numbers("SIDES");
    let sheet = hall_numbers("SHEET_TEXELS")[0];
    let gap = sides[22].max(hall_numbers("SMALLEST_LAMP_SIZE")[0]).exp2();
    let mut drawings: Vec<_> = sides[..20].chunks(4).map(Vec4::from_slice).collect();
    drawings.push(Vec4::from_slice(&hall_numbers("LAMP")));

    for (at, one) in drawings.iter().enumerate() {
        let end = one.xy() + one.zw();
        assert!(
            one.min_element() >= 0.0 && end.max_element() <= sheet,
            "{one}"
        );
        for other in &drawings[at + 1..] {
            let clear = (other.xy() - end).max(one.xy() - other.xy() - other.zw());
            assert!(clear.max_element() >= gap, "{one} and {other}");
        }
    }
}

#[test]
fn every_part_with_a_gate_has_its_floor_and_every_lamp_its_reach() {
    assert_eq!(hall_numbers("FLOOR_AT").len(), hall::PARTS.len());

    let middles: Vec<_> = hall_numbers("LAMPS_M")
        .windows(2)
        .map(|pair| f32::midpoint(pair[0], pair[1]))
        .collect();
    let between = hall_numbers("BETWEEN_LAMPS_M");
    assert_eq!(between.len(), middles.len());
    for (between, middle) in between.into_iter().zip(middles) {
        assert!((between - middle).abs() < 0.01, "{between} for {middle}");
    }
    assert!(hall_numbers("ROWS_M").is_sorted_by(|far, near| far > near));
}

#[test]
fn the_glass_before_the_hall_has_no_glow_or_picture_of_its_own() {
    let own = StandardMaterial {
        emissive: LinearRgba::RED,
        emissive_texture: Some(Handle::default()),
        base_color_texture: Some(Handle::default()),
        perceptual_roughness: 0.3,
        ..default()
    };

    let clear = Behind::Hall.glass(&own);

    assert_eq!(clear.emissive, LinearRgba::BLACK);
    assert!(clear.emissive_texture.is_none() && clear.base_color_texture.is_none());
    assert_eq!(clear.perceptual_roughness, own.perceptual_roughness);
    assert_eq!(Behind::Room.glass(&own).emissive, own.emissive);
}

/// The nodes that hold the glass of the great gate and of the two at its sides, in the order of the
/// floors in the shader. Written out here, so that a change of the game's own list is noticed.
const GATES: [&str; 2] = ["meridian-great-doors", "weigh-house"];

fn gate(app: &mut App, material: &Handle<StandardMaterial>, part: &str) -> Entity {
    glass_under(app, material, part, hall::GLASS)
}

#[test]
fn the_gates_show_the_hall_and_the_windows_beside_them_their_rooms() {
    let mut app = pane_app();
    list_pictures(&mut app, &[LIT_ROOMS, DAY_ROOMS, hall::LIT, hall::DAY]);
    let [of_gates, of_window] = [(); 2].map(|()| source(&mut app));
    let gates = GATES.map(|part| gate(&mut app, &of_gates, part));
    let beside = pane(&mut app, &of_window, &window(0));

    app.update();

    let city = app.world().get_resource::<NewCity>();
    for (behind, pane) in [
        (Behind::Hall, gates[0]),
        (Behind::Hall, gates[1]),
        (Behind::Room, beside),
    ] {
        let rooms = rooms_of(&app, pane);
        assert_eq!(rooms.behind, behind);
        assert_eq!(
            Some(rooms.pictures().map(Clone::clone)),
            pictures_of(behind, city)
        );
    }
    assert_eq!(gates.map(|gate| tag_of(&app, gate)), [Some(0), Some(1)]);
    assert!(!pending(app.world()));
}

#[test]
fn without_the_halls_pictures_the_gates_keep_their_own_glass_and_hold_no_cover() {
    for maps in [
        &[LIT_ROOMS, DAY_ROOMS][..],
        &[LIT_ROOMS, DAY_ROOMS, hall::LIT],
    ] {
        let mut app = pane_app();
        list_pictures(&mut app, maps);
        let plain = source(&mut app);
        let gates = GATES.map(|part| gate(&mut app, &plain, part));
        let beside = pane(&mut app, &plain, &window(0));

        app.update();

        assert!(
            gates.into_iter().all(|gate| is_plain(&app, gate)),
            "{maps:?}"
        );
        assert!(glass_of(&app, beside).is_some(), "the windows have theirs");
        assert!(!pending(app.world()));
        assert_eq!(cover_misses(&mut app), [""; 0]);
    }
}

#[test]
fn the_halls_lamps_burn_as_one_from_dusk_until_the_morning() {
    let share_at = |tick: u16| {
        let shares = hall::lamps_at(Hour(f32::from(tick))).shares;
        assert!(shares.iter().all(|four| *four == Vec4::splat(shares[0].x)));
        shares[0].x
    };

    assert_eq!([100, 180].map(share_at), [0.0; 2], "by day");
    assert!((184..188).map(share_at).is_sorted() && share_at(186) > 0.0);
    assert_eq!([190, 215, 239, 0, 40].map(share_at), [1.0; 5], "by night");
    assert_eq!(share_at(48), 0.0, "in the morning");
}

#[test]
fn a_gate_follows_the_clock_with_the_halls_lamps_and_not_the_windows() {
    let scratch = Scratch::new("gates-hours");
    let (mut app, window) = home_with_a_pane(&scratch);
    let glowing = source(&mut app);
    let gate = gate(&mut app, &glowing, GATES[0]);
    app.update();

    for tick in [NOON, EVENING] {
        stand_the_clock_at(&mut app, tick);
        let hour = clock_of(app.world().resource::<HomeGame>());
        let of_gate = rooms_of(&app, gate);
        assert_eq!(of_gate.lamps, hall::lamps_at(hour), "tick {tick}");
        assert_eq!(of_gate.surroundings, rooms_of(&app, window).surroundings);
    }
    assert_ne!(rooms_of(&app, gate).lamps, rooms_of(&app, window).lamps);
}

/// While the one light goes the other comes: the hall is never black.
#[test]
fn the_hall_always_has_the_lamps_or_the_day() {
    let brightest = hall::lamps_at(Hour(100.0)).day_cd_m2;
    for quarter in 0..4 * 240_u16 {
        let tick = f32::from(quarter) / 4.0;
        let lamps = hall::lamps_at(Hour(tick));
        let light = lamps.shares[0].x * lamps.lit_cd_m2 + lamps.day_cd_m2;
        assert!(light > 0.5 * brightest, "tick {tick}: {light} cd/m²");
    }
}
