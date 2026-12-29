//! Tests of the lamps' light on the stone.

use std::{f32::consts::FRAC_PI_2, fs, path::PathBuf};

use bevy::{
    asset::{AssetEvent, AssetPlugin},
    ecs::schedule::{ScheduleLabel, SingleThreadedExecutor},
    render::render_resource::TextureId,
    transform::TransformPlugin,
};
use gt_settings::SetGameValue;

use super::{
    lamps::{Flame, LampNode},
    map::*,
    setting::UnknownLanternLight,
    table::CANDELA_PER_UNIT,
    texture::{Due, ExtractedLamps, Written},
    *,
};
use crate::{
    home::{
        art::{
            city::CityRoot,
            water::{StoneMaterial, test_stone_material},
        },
        game_tab::fixtures::open_the_tab_with,
        light::daylight_pm,
        live_home_app,
        row_conditions::fixtures::{choice_value, row_holding, row_is_grey, row_shows},
        tests::add_headless_visibility,
    },
    tests::{Scratch, launch_app_with, logged_by},
};

const LABEL: &str = "Lantern light";
const NOON_TICK: af_home::time::HomeTick = 100;
const NIGHT_TICK: af_home::time::HomeTick = 220;
const ROOT: Vec3 = Vec3::new(0.0, 1600.0, 0.0);
const ROW: &str = "(node: \"a-\", flame: (0.0, 1.0, 0.0), colour: (1.0, 0.5, 0.2), \
                   strength: 1000.0, reach_m: 3.0, above_m: 1.0)";

fn table() -> LampTable {
    LampTable::parse(LAMPS_RON).expect("the shipped table")
}

fn kind(node: &str) -> usize {
    let kinds = table().kinds;
    let place = kinds.iter().position(|kind| kind.node == node);
    place.unwrap_or_else(|| panic!("no kind {node}"))
}

fn refusal(rows: &[String]) -> String {
    let text = format!("(lamps: [{}])", rows.join(", "));
    LampTable::parse(&text).expect_err("refused").to_string()
}

#[test]
fn the_table_reads_and_refuses_a_bad_row() {
    assert_eq!(table().kinds.len(), 7);
    let changed = |from: &str, to: &str| {
        assert!(ROW.contains(from), "{from}");
        ROW.replace(from, to)
    };
    let bad = [
        (changed("reach_m: 3.0", "reach_m: 0.0"), "above zero"),
        (changed("above_m: 1.0", "above_m: -1.0"), "above zero"),
        (changed("strength: 1000.0", "strength: 0.0"), "above zero"),
        (changed("0.5, 0.2", "0.0, 0.2"), "above zero"),
        (changed("strength: 1000.0", "strength: inf"), "not finite"),
        (
            changed("flame: (0.0, 1.0", "flame: (0.0, NaN"),
            "not finite",
        ),
        (changed("strength: 1000.0", "strength: 1e12"), "too strong"),
        (changed("\"a-\"", "\"\""), "empty node name"),
        (changed("above_m", "below_m"), "below_m"),
    ];
    for (row, reason) in bad {
        let refused = refusal(std::slice::from_ref(&row));
        assert!(refused.contains(reason), "{row}: {refused}");
    }
    for second in [ROW.to_owned(), changed("\"a-\"", "\"a-b-\"")] {
        let refused = refusal(&[ROW.to_owned(), second]);
        assert!(refused.contains("begins with"), "{refused}");
    }
    assert!(refusal(&[]).contains("no lamp"));
}

#[test]
fn a_lamps_flame_follows_its_nodes_place_turn_and_scale() {
    let place = Vec3::new(10.0, 20.0, 30.0);
    let node = GlobalTransform::from(Transform {
        translation: place,
        rotation: Quat::from_rotation_y(FRAC_PI_2),
        scale: Vec3::splat(2.0),
    });
    let offsets = [
        ("city-lamp-bridge-near-", Vec3::new(0.06, 4.94, 0.0)),
        ("city-lamp-wall-near-", Vec3::new(0.89, 1.12, 0.0)),
    ];
    for (name, offset) in offsets {
        let lamp = LampNode(kind(name));

        let flames = table().flames([(&lamp, &node)].into_iter());

        assert!(
            flames[0].at.abs_diff_eq(place + offset, 1.0e-4),
            "{name}: {}",
            flames[0].at
        );
    }
}

#[test]
fn no_height_ends_the_light_of_a_lamp_beside_a_wall_or_under_a_roof() {
    let table = table();
    for name in ["city-lamp-wall-near-", "greenhouse-lamp-near-"] {
        let lamp = &table.kinds[kind(name)];

        assert!(
            lamp.above_m - shader_number("ABOVE_SOFT_M") >= lamp.reach_m,
            "{name}: {lamp:?}"
        );
    }
}

#[test]
fn a_greenhouse_lamp_lights_the_paving_as_far_as_the_next_lamp() {
    // As the installed house places them: the node above the paving, and from one lamp to the next.
    const NODE_ABOVE_PAVING_M: f32 = 8.23;
    const NEXT_LAMP_M: f32 = 2.67;
    let table = table();
    let lamp = &table.kinds[kind("greenhouse-lamp-near-")];

    let under_the_next = Vec2::new(NODE_ABOVE_PAVING_M + lamp.flame.y, NEXT_LAMP_M);

    assert!(under_the_next.length() < lamp.reach_m, "{lamp:?}");
}

/// A root and the plugin's own systems, without a renderer.
fn lamp_app() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default(), TransformPlugin));
    add_map(&mut app);
    add(&mut app);
    app.world_mut()
        .spawn((CityRoot, Transform::from_translation(ROOT)));
    app
}

fn spawn_node(app: &mut App, name: &str, at: Vec3) -> Entity {
    app.world_mut()
        .spawn((Name::new(name.to_owned()), Transform::from_translation(at)))
        .id()
}

fn map_of(app: &App) -> Option<LampPixels> {
    app.world().resource::<LampMap>().0.clone()
}

#[test]
fn only_the_near_level_counts_so_a_lamp_counts_once() {
    let mut app = lamp_app();
    for level in ["near", "middle", "far"] {
        let name = format!("stair-lantern-{level}-01");
        spawn_node(&mut app, &name, ROOT);
    }
    let mesh = spawn_node(&mut app, "stair-lantern-near-01", ROOT);
    app.world_mut().entity_mut(mesh).insert(Mesh3d::default());
    for other in ["stair-lantern-near-", "stair-lantern-near-01.Stone"] {
        spawn_node(&mut app, other, ROOT);
    }
    spawn_node(&mut app, "stair-lantern-head-near-07", ROOT);

    app.update();

    let mut lamps = app.world_mut().query::<&LampNode>();
    let mut found: Vec<usize> = lamps.iter(app.world()).map(|lamp| lamp.0).collect();
    found.sort_unstable();
    assert_eq!(
        found,
        [
            kind("stair-lantern-near-"),
            kind("stair-lantern-head-near-")
        ]
    );
}

fn half_value(bits: u16) -> f32 {
    let sign = if bits & 0x8000 == 0 { 1.0 } else { -1.0 };
    let exponent = i32::from((bits >> 10) & 0x1f);
    let mantissa = f32::from(bits & 0x3ff);
    match exponent {
        0 => sign * mantissa * 2.0_f32.powi(-24),
        _ => sign * (1.0 + mantissa / 1024.0) * 2.0_f32.powi(exponent - 15),
    }
}

fn point_of(map: &[u8], column: usize, row: usize) -> [f32; 4] {
    let start = (row * MAP_WIDTH + column) * TEXEL_BYTES;
    std::array::from_fn(|channel| {
        let at = start + 2 * channel;
        half_value(u16::from_le_bytes([map[at], map[at + 1]]))
    })
}

/// The lamps a cell holds, as kinds and places in the world.
fn held_by(map: &[u8], grid: Grid, column: usize, row: usize) -> Vec<(usize, Vec3)> {
    let middle = grid.middle(column, row);
    let middle = Vec3::new(middle.x, grid.base, middle.y);
    (0..LAMPS_PER_CELL)
        .map(|place| point_of(map, place * CELL_COLUMNS + column, 1 + row))
        .filter(|entry| entry[3] > 0.0)
        .map(|[x, y, z, kind]| (kind as usize - 1, middle + Vec3::new(x, y, z)))
        .collect()
}

/// 351 lamps of every kind, strewn close enough that cells are contested.
fn made_up_flames(kinds: usize) -> Vec<Flame> {
    let mut seed = 0x2545_f491_u32;
    let mut up_to = move |span: f32| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as f32 / (1 << 24) as f32 * span
    };
    (0..351)
        .map(|place| {
            let (x, y, z) = (up_to(200.0), up_to(60.0), up_to(200.0));
            Flame {
                at: ROOT + Vec3::new(x - 100.0, y, z - 100.0),
                kind: place % kinds,
            }
        })
        .collect()
}

#[test]
fn each_cell_has_its_nearest_lamps_and_none_out_of_reach() {
    let table = table();
    let grid = Grid::of_root(ROOT);
    let flames = made_up_flames(table.kinds.len());
    let cells = nearest_by_cell(&table, grid, &flames);
    let map = make_map(&table, grid, &cells).into_bytes();
    let mut contested = 0;
    let strewn = |middle: Vec2| middle.abs().max_element() < 120.0;

    let places = (0..CELL_ROWS).flat_map(|row| (0..CELL_COLUMNS).map(move |column| (column, row)));
    for (column, row) in places {
        let middle = grid.middle(column, row);
        if !strewn(middle) {
            assert_eq!(held_by(&map, grid, column, row), []);
            continue;
        }
        let mut reaching: Vec<(f32, &Flame)> = flames
            .iter()
            .filter(|flame| {
                let past_the_cell = (flame.at.xz() - middle).abs() - Vec2::ONE;
                past_the_cell.max(Vec2::ZERO).length() < table.kinds[flame.kind].reach_m
            })
            .map(|flame| (middle.distance(flame.at.xz()), flame))
            .collect();
        reaching.sort_by(|first, second| first.0.total_cmp(&second.0));
        contested += usize::from(reaching.len() > LAMPS_PER_CELL);

        let held = held_by(&map, grid, column, row);

        assert_eq!(
            held.len(),
            reaching.len().min(LAMPS_PER_CELL),
            "cell {column}, {row}"
        );
        for ((kind, at), (_, flame)) in held.into_iter().zip(reaching) {
            assert_eq!(kind, flame.kind, "cell {column}, {row}");
            assert!(at.abs_diff_eq(flame.at, 0.04), "{at} for {}", flame.at);
        }
    }
    assert!(contested > 0, "no cell was contested");
    assert_eq!(full_cells_with_more(&cells), contested);
}

/// How many cells more lamps reach than they hold.
fn full_cells_with_more(cells: &[Nearest<'_>]) -> usize {
    cells.iter().filter(|cell| cell.left_out.is_some()).count()
}

/// The greenhouse's lamps as the installed house places them, from the root.
fn greenhouse_lamps() -> [Vec3; 8] {
    std::array::from_fn(|place| Vec3::new(-9.345 + 2.67 * place as f32, 8.35, 5.37))
}

/// What the lamps' systems log as lamps of these names stand at these places from the root.
fn log_of_lamps(scratch_name: &str, lamps: &[(&str, Vec3)]) -> String {
    let scratch = Scratch::new(scratch_name);
    logged_by(&scratch, || {
        let mut app = lamp_app();
        app.edit_schedule(PostUpdate.intern(), |schedule| {
            schedule.set_executor(SingleThreadedExecutor::new());
        });
        for (number, &(node, place)) in lamps.iter().enumerate() {
            spawn_node(&mut app, &format!("{node}{number}"), ROOT + place);
        }
        app.update();
        app.update();
    })
}

#[test]
fn the_greenhouses_eight_lamps_raise_no_warning() {
    let lamps = greenhouse_lamps().map(|place| ("greenhouse-lamp-near-", place));

    let log = log_of_lamps("greenhouse-lamps", &lamps);

    assert!(log.contains("8 greenhouse-lamp-near-"), "{log}");
    assert!(!log.contains("end in a line"), "{log}");
}

#[test]
fn the_greenhouses_left_out_lamps_go_unmissed_wherever_the_cells_lie() {
    let table = table();
    let grid = Grid::of_root(ROOT);
    let quarters = [0.0, 0.5, 1.0, 1.5];
    let shifts = quarters
        .into_iter()
        .flat_map(|east| quarters.map(|south| Vec3::new(east, 0.0, south)));
    for shift in shifts {
        let flames = greenhouse_lamps().map(|place| Flame {
            at: ROOT + place + shift,
            kind: kind("greenhouse-lamp-near-"),
        });

        let cells = nearest_by_cell(&table, grid, &flames);

        assert!(full_cells_with_more(&cells) > 0, "{shift}: no cell is full");
        assert_eq!(cells_missing_light(&table, &cells), 0, "{shift}");
    }
}

#[test]
fn what_a_cell_leaves_out_does_not_depend_on_the_lamps_order() {
    let table = table();
    let grid = Grid::of_root(ROOT);
    let flames = greenhouse_lamps().map(|place| Flame {
        at: ROOT + place,
        kind: kind("greenhouse-lamp-near-"),
    });
    let mut from_the_east = flames;
    from_the_east.reverse();

    let cells = nearest_by_cell(&table, grid, &flames);
    let turned_round = nearest_by_cell(&table, grid, &from_the_east);

    assert!(full_cells_with_more(&cells) > 0, "no cell is full");
    for (cell, turned) in cells.iter().zip(&turned_round) {
        let [light, other] = [cell, turned].map(|cell| cell.left_out.unwrap_or_default());
        assert!((light - other).abs() <= 1e-4 * light, "{light} and {other}");
    }
}

#[test]
fn a_strong_lamp_left_out_of_a_full_cell_is_warned_of() {
    let street = "city-lamp-street-near-";
    let lamps = [
        (street, Vec3::new(0.5, 0.0, 0.5)),
        (street, Vec3::new(1.5, 0.0, 0.5)),
        (street, Vec3::new(0.5, 0.0, 1.5)),
        (street, Vec3::new(1.5, 0.0, 1.5)),
        ("stair-lantern-near-", Vec3::new(5.0, 0.0, 1.0)),
    ];

    let log = log_of_lamps("strong-lamp-left-out", &lamps);

    assert!(log.contains("WARN"), "{log}");
    assert!(log.contains("end in a line"), "{log}");
}

#[test]
fn a_half_float_holds_a_lamps_place_to_4_cm() {
    let bits = [0.0, 1.0, -2.0, 1600.0, 65_504.0, 1.0e6].map(half_bits);
    assert_eq!(bits, [0x0000, 0x3c00, 0xc000, 0x6640, 0x7bff, 0x7c00]);
    for centimetres in -12_800..=12_800 {
        let metres = centimetres as f32 / 100.0;
        let held = half_value(half_bits(metres));
        assert!((held - metres).abs() <= 0.04, "{metres} as {held}");
    }
    let grid = Grid::of_root(ROOT);
    for whole in [grid.west, grid.north, CELL_M, grid.base] {
        assert_eq!(half_value(half_bits(whole)), whole);
    }
}

#[test]
fn quiet_frames_between_streamed_lamps_publish_only_the_finished_map() {
    use crate::home::NewCity;

    let mut app = lamp_app();
    app.insert_resource(NewCity::awaiting());
    let lamp = spawn_node(&mut app, "stair-lantern-near-01", ROOT);
    for _ in 0..4 {
        app.update();
        assert!(map_of(&app).is_none());
    }
    let at = ROOT + Vec3::X * 50.0;
    spawn_node(&mut app, "stair-lantern-near-02", at);
    app.world_mut().despawn(lamp);
    for _ in 0..4 {
        app.update();
        assert!(map_of(&app).is_none());
    }
    app.insert_resource(NewCity::showing());
    app.update();
    app.update();
    let grid = Grid::of_root(ROOT);
    let map = map_of(&app).expect("a map after streaming");
    assert!(held_by(&map, grid, 246, 190).is_empty());
    assert_eq!(held_by(&map, grid, 271, 190).len(), 1);
    app.update();
    assert!(Arc::ptr_eq(&map, &map_of(&app).unwrap()));
}

#[test]
fn the_map_is_made_once_the_lamps_stand_still_and_a_lamp_that_leaves_takes_its_light() {
    let mut app = lamp_app();
    let at = ROOT + Vec3::new(11.0, 3.0, 21.0);
    let lamp = spawn_node(&mut app, "stair-lantern-near-01", at);
    let grid = Grid::of_root(ROOT);
    let (column, row) = ((11 + 492) / 2, (21 + 380) / 2);

    app.update();
    assert_eq!(map_of(&app), None, "they have only just arrived");
    app.update();
    let map = map_of(&app).expect("a map");
    let flame = at + Vec3::Y * 7.3;
    let held = held_by(&map, grid, column, row);
    assert_eq!(held.len(), 1);
    assert!(held[0].1.abs_diff_eq(flame, 0.04), "{}", held[0].1);
    app.update();
    let still = map_of(&app).expect("a map");
    assert!(Arc::ptr_eq(&map, &still), "a still city makes no map");

    app.world_mut().despawn(lamp);
    app.update();
    app.update();

    let emptied = map_of(&app).expect("a map");
    assert_eq!(held_by(&emptied, grid, column, row), []);
}

#[test]
fn the_lamps_are_out_by_day_with_the_row_off_and_without_a_table_light() {
    let light = |tick| TableLight {
        daylight_pm: daylight_pm(tick),
    };
    let (noon, night) = (light(NOON_TICK), light(NIGHT_TICK));
    assert_eq!(share_of(Some(&noon), LanternLight::On), 0.0);
    assert_eq!(share_of(Some(&night), LanternLight::On), 1.0);
    assert_eq!(share_of(Some(&night), LanternLight::Off), 0.0);
    assert_eq!(share_of(None, LanternLight::On), 0.0);
}

fn extracted(app: &App) -> ExtractedLamps {
    ExtractedLamps {
        map: map_of(app),
        share: app.world().resource::<LampShare>().0,
    }
}

#[test]
fn a_change_of_the_hour_writes_one_point_and_touches_no_material_or_image() {
    let mut app = lamp_app();
    app.init_asset::<StoneMaterial>();
    app.world_mut()
        .resource_mut::<Assets<StoneMaterial>>()
        .add(test_stone_material());
    spawn_node(&mut app, "stair-lantern-near-01", ROOT);
    app.insert_resource(TableLight {
        daylight_pm: daylight_pm(NOON_TICK),
    });
    app.update();
    app.update();
    let texture = TextureId::new();
    let mut written = Written::default();
    let first = written.due(texture, &extracted(&app));
    assert_eq!((first.map.is_some(), first.share), (true, Some(0.0)));
    let world = app.world();
    let mut images = world
        .resource::<Messages<AssetEvent<Image>>>()
        .get_cursor_current();
    let mut materials = world
        .resource::<Messages<AssetEvent<StoneMaterial>>>()
        .get_cursor_current();

    app.insert_resource(TableLight {
        daylight_pm: daylight_pm(NIGHT_TICK),
    });
    app.update();
    app.update();

    assert_eq!(images.read(app.world().resource()).count(), 0);
    assert_eq!(materials.read(app.world().resource()).count(), 0);
    let at_night = Due {
        map: None,
        share: Some(1.0),
    };
    assert_eq!(written.due(texture, &extracted(&app)), at_night);
    assert_eq!(written.due(texture, &extracted(&app)), Due::default());
}

#[test]
fn a_new_texture_gets_the_whole_map_again_and_nothing_is_due_without_one() {
    let lamps = ExtractedLamps {
        map: Some(vec![0; TEXEL_BYTES].into()),
        share: 0.5,
    };
    let mut written = Written::default();
    assert_eq!(
        written.due(TextureId::new(), &ExtractedLamps::default()),
        Due::default()
    );
    written.due(TextureId::new(), &lamps);

    let due = written.due(TextureId::new(), &lamps);

    assert_eq!((due.map, due.share), (lamps.map.clone(), Some(0.5)));
}

/// The number the shader calls `name`.
fn shader_number(name: &str) -> f32 {
    SOURCE
        .lines()
        .find_map(|line| {
            let (constant, value) = line.strip_prefix("const ")?.split_once(": ")?;
            let (_, value) = value.split_once(" = ")?;
            (constant == name).then_some(value.strip_suffix(';')?)
        })
        .and_then(|number| number.parse().ok())
        .unwrap_or_else(|| panic!("{name} in the shader"))
}

#[test]
fn the_shader_and_the_game_lay_the_map_out_alike() {
    for (name, value) in [
        ("SHARE_AT", SHARE_AT as f32),
        ("GRID_AT", GRID_AT as f32),
        ("KINDS_AT", KINDS_AT as f32),
        ("KIND_POINTS", KIND_POINTS as f32),
        ("CELL_COLUMNS", CELL_COLUMNS as f32),
        ("CELL_ROWS", CELL_ROWS as f32),
        ("LAMPS_PER_CELL", LAMPS_PER_CELL as f32),
        ("CORE_M", CORE_M),
        ("CANDELA_PER_UNIT", CANDELA_PER_UNIT),
    ] {
        assert_eq!(shader_number(name), value, "{name}");
    }
    assert_eq!((CELL_COLUMNS, CELL_ROWS), (493, 381));
}

/// The installed city's folder, if it is there.
fn installed_city() -> Option<PathBuf> {
    std::env::var_os("AETHERFALL_CITY_DIR")
        .map(PathBuf::from)
        .or_else(|| {
            let data = std::env::home_dir()?.join(".local/share/aetherfall");
            Some(data.join(crate::home::art::city::INSTALLED.folder_in_data))
        })
        .filter(|city| city.is_dir())
}

/// The `N` numbers a node has under `key`, or `or` where it has none.
fn numbers<const N: usize>(node: &serde_json::Value, key: &str, or: [f32; N]) -> [f32; N] {
    std::array::from_fn(|at| {
        node[key][at]
            .as_f64()
            .map_or(or[at], |number| number as f32)
    })
}

/// The lights of the lamps in a model of the city.
fn flames_in(glb: &[u8], table: &LampTable) -> Vec<Flame> {
    let length = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
    let json: serde_json::Value = serde_json::from_slice(&glb[20..20 + length]).unwrap();
    let nodes = json["nodes"].as_array().expect("nodes");
    nodes
        .iter()
        .filter_map(|node| {
            let kind = table.kind_of(node["name"].as_str()?)?;
            let place = Transform {
                translation: numbers(node, "translation", [0.0; 3]).into(),
                rotation: Quat::from_array(numbers(node, "rotation", [0.0, 0.0, 0.0, 1.0])),
                scale: numbers(node, "scale", [1.0; 3]).into(),
            };
            Some(Flame {
                at: place.transform_point(table.kinds[kind].flame),
                kind,
            })
        })
        .collect()
}

#[test]
fn the_installed_lamps_lie_inside_the_map_and_no_cell_lacks_one_that_reaches_it() {
    let Some(city) = installed_city() else {
        return eprintln!("skipped: no city is installed");
    };
    let table = table();
    let grid = Grid::of_root(Vec3::ZERO);
    let flames: Vec<Flame> = ["city-lamps", "stair-lanterns", "great-doors"]
        .into_iter()
        .flat_map(|part| {
            let model = city.join(format!("modules/detail/{part}.glb"));
            let glb = fs::read(&model).unwrap_or_else(|error| panic!("{model:?}: {error}"));
            flames_in(&glb, &table)
        })
        .collect();
    for (node, lamps) in [
        ("city-lamp-street-near-", 202),
        ("city-lamp-head-near-", 52),
        ("city-lamp-bridge-near-", 10),
        ("stair-lantern-near-", 38),
        ("stair-lantern-head-near-", 31),
        ("city-lamp-wall-near-", 74),
    ] {
        let of_the_kind = flames.iter().filter(|flame| flame.kind == kind(node));
        assert_eq!(of_the_kind.count(), lamps, "{node}");
    }

    let inside = |flame: &&Flame| grid.holds(flame.at.xz(), table.kinds[flame.kind].reach_m);

    assert_eq!(flames.iter().filter(inside).count(), flames.len());
    assert_eq!(
        full_cells_with_more(&nearest_by_cell(&table, grid, &flames)),
        0
    );
}

#[test]
fn the_map_covers_the_whole_city() {
    let grid = Grid::of_root(Vec3::ZERO);
    for corner in [(WEST_M, NORTH_M), (EAST_M, SOUTH_M)] {
        let corner = Vec2::new(f32::from(corner.0), f32::from(corner.1));
        assert!(grid.holds(corner, 0.0), "{corner}");
    }
}

#[test]
fn the_lantern_light_is_on_unless_the_file_says_off() {
    let table = [
        (None, Ok(LanternLight::On)),
        (Some("on"), Ok(LanternLight::On)),
        (Some("off"), Ok(LanternLight::Off)),
        (Some("no"), Err(UnknownLanternLight("no".to_owned()))),
    ];
    for (stored, expected) in table {
        assert_eq!(LanternLight::from_stored(stored), expected, "{stored:?}");
    }
}

fn store_settings(scratch: &Scratch, lines: &str) {
    std::fs::write(scratch.0.join("settings.txt"), lines).expect("a settings file");
}

#[test]
fn an_unknown_stored_value_counts_as_on_with_one_warning() {
    let scratch = Scratch::new("lantern-light-unknown");
    store_settings(&scratch, "game.gfx_lantern_light = wild\n");
    let mut launched = None;

    let log = logged_by(&scratch, || {
        let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        app.edit_schedule(PreUpdate.intern(), |schedule| {
            schedule.set_executor(SingleThreadedExecutor::new());
        });
        app.update();
        // Another row's Apply changes the settings and reads the stored value again.
        for aa in ["taa", "smaa"] {
            app.world_mut().write_message(SetGameValue {
                key: "gfx_aa".to_owned(),
                value: aa.to_owned(),
            });
            app.update();
        }
        launched = Some(app);
    });

    let app = launched.expect("launched");
    assert_eq!(*app.world().resource::<LanternLight>(), LanternLight::On);
    assert_eq!(log.matches("\"wild\" is not on or off").count(), 1, "{log}");
}

#[test]
fn the_row_can_be_changed_only_while_the_city_stone_is_on() {
    for (stone, grey) in [("off", true), ("medium", false), ("strong", false)] {
        let scratch = Scratch::new(&format!("lantern-light-row-{stone}"));
        store_settings(&scratch, &format!("game.gfx_city_stone = {stone}\n"));
        let mut app = live_home_app(&scratch, add_headless_visibility);

        open_the_tab_with(&mut app, LABEL);

        assert_eq!(row_is_grey(&mut app, LABEL), grey, "City stone {stone}");
        assert_eq!(
            row_shows(&mut app, LABEL, "Only with City stone on"),
            grey,
            "City stone {stone}"
        );
        let row = row_holding(&mut app, LABEL);
        assert_eq!(choice_value(app.world(), row), "On", "City stone {stone}");
    }
}
