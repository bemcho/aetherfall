//! The recorded shadows' tests, on made-up records of a few points and without a graphics card:
//! the tests take the strips that the card would take.

use std::{
    fs,
    path::PathBuf,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use bevy::{
    camera::visibility::NoFrustumCulling, ecs::schedule::SingleThreadedExecutor,
    light::ClusteredDecal, prelude::*, render::render_resource::TextureFormat,
    ui_widgets::ButtonPlugin,
};
use gt_settings::{OpenSettings, SetGameValue};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::{
    Carrying, RECORD_TAG, RecordSources,
    conditions::{Card, SPARE_BYTES, Surroundings, Unused},
    index::{Grain, INDEX, IndexError, Installed, SUMS, Slot, SunRecordIndex, WIND, read_index},
    is_ultra,
    opening_line::OpeningLine,
    reading::{Delivery, PictureFile, ReadError, Strip},
};
use crate::{
    home::{
        art::{city::installed_register_digest, gardens::GardenDecoration, sky::WeatherClock},
        live_home_app,
        preview_light::PreviewSun,
        row_conditions::fixtures::rest_on_row,
        sun_shadows::SUN_SHADOWS_SETTING,
        tests::add_headless_visibility,
        text::HomeText,
    },
    settings_help::OpeningLines,
    tests::{Scratch, launch_app_with, logged_by},
    ui_feedback::fixtures::{step, ui_tap},
    widgets::ui_fixtures::{add_ui_layout, load_theme_fonts, open_the_screen},
};

const FINE: u32 = 10;
const COARSE: u32 = 2;
/// The points a side of the made-up pictures.
const SIDE: u32 = 2 * FINE;
const GARDEN_SUMS: &str = "made-up gardens\n";
/// Home's sun, as `tools/sun_record` writes it.
const TO_SUN: [f64; 3] = [-0.48666426339228763, 0.8111071056538127, 0.3244428422615251];
const RIGHT: [f64; 3] = [0.5547001962252291, 0.0, 0.8320502943378437];
const UP: [f64; 3] = [0.6748819059987714, 0.5848976518656019, -0.4499212706658476];

fn sha256_of(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// What the made-up picture `slot` holds: bytes that differ along it and from the other pictures.
fn contents(slot: Slot) -> Vec<u8> {
    let bytes = SIDE * SIDE * slot.point_bytes();
    (0..bytes).map(|at| (at % 251) as u8 ^ slot as u8).collect()
}

fn good_index() -> Value {
    let pictures: Vec<_> = Slot::ALL
        .iter()
        .map(|&slot| json!({"file": slot.file_name(), "sha256": sha256_of(&contents(slot))}))
        .collect();
    let wind: serde_json::Map<_, _> = WIND
        .iter()
        .map(|&(name, number)| (name.to_owned(), json!(number)))
        .collect();
    let code = json!({"low": -1.0, "step": 0.001});
    json!({
        "format": 2,
        "city": {
            "register": installed_register_digest(),
            "gardens": sha256_of(GARDEN_SUMS.as_bytes()),
        },
        "sun": {"to_sun": TO_SUN, "right": RIGHT, "up": UP},
        "grid": {
            "corner_m": [-128.0, -128.0],
            "cell_m": 64.0,
            "fine": {"side": FINE, "point_m": 0.01},
            "coarse": {"side": COARSE, "point_m": 0.08},
        },
        "pose": "mean",
        "wind": wind,
        "ground_models": [{"name": "cypress.glb", "sha256": sha256_of(b"a finer cypress")}],
        "pictures": pictures,
        "squares": [{
            "cell": [3, -2],
            "low_m": [1.5, -4.0],
            "place": 0,
            "corner": [0, 0],
            "coarse_corner": [FINE, FINE],
            "border_points": {"fine": 1, "coarse": 0},
            "codes": {"first": code, "second": code, "leaf": code},
        }],
        "a_key_of_a_later_packer": true,
    })
}

/// A made-up record of one square of a few points, and the gardens it was made of.
struct MadeUp {
    folder: PathBuf,
    gardens: PathBuf,
}

impl MadeUp {
    fn in_scratch(scratch: &Scratch) -> Self {
        let made_up = Self {
            folder: scratch.0.join("record"),
            gardens: scratch.0.join("gardens"),
        };
        fs::create_dir_all(&made_up.folder).expect("a record folder");
        fs::create_dir_all(&made_up.gardens).expect("a gardens folder");
        fs::write(made_up.gardens.join(SUMS), GARDEN_SUMS).expect("the gardens' sums");
        for slot in Slot::ALL {
            made_up.write_picture(slot, &contents(slot));
        }
        made_up.write_index(&good_index());
        made_up
    }

    fn write_index(&self, index: &Value) {
        fs::write(self.folder.join(INDEX), index.to_string()).expect("an index");
    }

    fn write_picture(&self, slot: Slot, bytes: &[u8]) {
        fs::write(self.folder.join(slot.file_name()), bytes).expect("a picture");
    }

    fn read(&self) -> Result<SunRecordIndex, IndexError> {
        let installed = Installed {
            register: installed_register_digest(),
            gardens: Ok(&self.gardens),
        };
        read_index(&self.folder, &installed)
    }

    fn sources(&self) -> RecordSources {
        RecordSources {
            folder: Some(self.folder.clone()),
            gardens: Ok(self.gardens.clone()),
        }
    }

    /// The pictures read in strips of about `strip_bytes`, with no card behind them.
    fn delivery(&self, strip_bytes: usize) -> Delivery {
        let files = Slot::ALL.map(|slot| PictureFile {
            slot,
            side: SIDE,
            sha256: sha256_of(&contents(slot)),
        });
        let pictures = [AssetId::default(); 4];
        Delivery::start(self.folder.clone(), files, strip_bytes, pictures).expect("a reading")
    }
}

/// Until `done` says so, or the test has waited too long.
fn wait_until(mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < deadline, "the reading went on too long");
        thread::sleep(Duration::from_millis(1));
    }
}

/// Plays the graphics card until `count` strips are taken.
fn take_strips(delivery: &Delivery, count: usize) {
    let mut taken = 0;
    wait_until(|| {
        delivery.hand_on(|_| taken += 1);
        taken == count
    });
}

/// Plays the graphics card to the end of the reading: the strips it took and how it ended.
fn drained(delivery: &Delivery) -> (Vec<Strip>, Result<(), ReadError>) {
    let mut strips = Vec::new();
    wait_until(|| {
        delivery.hand_on(|strip| {
            strips.push(Strip {
                slot: strip.slot,
                first_row: strip.first_row,
                rows: strip.rows,
                bytes: strip.bytes.clone(),
            });
        });
        delivery.outcome().is_some()
    });
    let outcome = delivery.outcome().expect("an outcome").clone();
    (strips, outcome)
}

#[test]
fn a_good_index_is_read_with_its_numbers() {
    let scratch = Scratch::new("sun-record-good-index");

    let index = MadeUp::in_scratch(&scratch).read().expect("a good index");

    let fine = Grain {
        side: FINE,
        point_m: 0.01,
    };
    assert_eq!(index.grid.fine, fine);
    assert_eq!(index.grid.corner_m, Vec2::splat(-128.0));
    let square = index.squares[0];
    assert_eq!(index.squares.len(), 1);
    assert_eq!(
        (
            square.cell,
            square.place,
            square.corner,
            square.coarse_corner
        ),
        (IVec2::new(3, -2), 0, UVec2::ZERO, UVec2::splat(FINE))
    );
    assert_eq!(index.picture_side(), SIDE);
    // Two pictures of 8 bytes a point and two of 1.
    assert_eq!(index.picture_bytes(), u64::from(SIDE * SIDE) * 18);
}

#[test]
fn each_fault_of_an_index_is_refused_with_its_own_reason() {
    type Spoil = fn(&mut Value);
    let table: [(Spoil, IndexError); 11] = [
        (
            |index| {
                index["format"] = json!(1);
                index.as_object_mut().expect("an object").remove("city");
            },
            IndexError::Format(1),
        ),
        (
            |index| index["city"]["register"] = json!("other"),
            IndexError::OtherCity("other".to_owned()),
        ),
        (
            |index| index["city"]["gardens"] = json!("other"),
            IndexError::OtherGardens("other".to_owned()),
        ),
        (
            |index| index["sun"]["to_sun"][1] = json!(0.8),
            IndexError::OtherSun,
        ),
        (
            |index| index["wind"]["sway"] = json!(0.5),
            IndexError::OtherWind("sway"),
        ),
        (
            |index| index["pose"] = json!("swayed"),
            IndexError::OtherPose("swayed".to_owned()),
        ),
        (
            |index| index["squares"][0]["place"] = json!(7),
            IndexError::Place(0),
        ),
        (
            |index| {
                let square = index["squares"][0].clone();
                index["squares"] = Value::Array(vec![square; 8]);
            },
            IndexError::SquareCount(8),
        ),
        (
            |index| index["grid"]["fine"]["side"] = json!(0),
            IndexError::Sizes,
        ),
        (
            |index| index["squares"][0]["codes"]["leaf"]["step"] = json!(0.0),
            IndexError::Codes(0),
        ),
        (
            |index| index["pictures"][0]["sha256"] = json!("short"),
            IndexError::Pictures,
        ),
    ];
    let scratch = Scratch::new("sun-record-bad-index");
    let made_up = MadeUp::in_scratch(&scratch);
    for (spoil, reason) in table {
        let mut index = good_index();
        spoil(&mut index);
        made_up.write_index(&index);

        assert_eq!(made_up.read(), Err(reason));
    }

    fs::write(made_up.folder.join(INDEX), "{").expect("an index cut short");
    assert!(matches!(made_up.read(), Err(IndexError::Malformed(_))));
}

#[test]
fn a_record_without_its_index_or_its_gardens_is_refused() {
    let scratch = Scratch::new("sun-record-missing-files");
    let made_up = MadeUp::in_scratch(&scratch);

    fs::remove_file(made_up.gardens.join(SUMS)).expect("the sums go");
    assert!(matches!(made_up.read(), Err(IndexError::NoGardens(_))));

    fs::remove_file(made_up.folder.join(INDEX)).expect("the index goes");
    assert_eq!(made_up.read(), Err(IndexError::Missing));
}

#[test]
fn the_record_is_held_to_the_sun_that_home_spawns() {
    let scratch = Scratch::new("sun-record-homes-sun");
    let made_up = MadeUp::in_scratch(&scratch);
    let mut app = live_home_app(&scratch, |_| {});
    let world = app.world_mut();
    let sun = *world
        .query_filtered::<&Transform, With<PreviewSun>>()
        .single(world)
        .expect("Home's sun");
    let mut index = good_index();
    for (key, direction) in [
        ("to_sun", sun.back()),
        ("right", sun.right()),
        ("up", sun.up()),
    ] {
        index["sun"][key] = json!(direction.as_dvec3().to_array());
    }
    made_up.write_index(&index);

    assert!(made_up.read().is_ok());
}

#[test]
fn the_winds_numbers_are_those_of_the_shader_and_the_breeze() {
    let shader = include_str!("../../../../../../assets/shaders/garden_motion.wesl");
    let wind = include_str!("../gardens/wind.rs");
    let number = |name: &str| {
        WIND.iter()
            .find(|(known, _)| *known == name)
            .map(|&(_, number)| number)
            .expect("a number of the wind")
    };
    let fragments = [
        format!("let sway = {:?} +", number("sway")),
        format!(
            "vec2<f32>({:?}, {:?} +",
            number("across_east"),
            number("across_south")
        ),
        format!(
            "mix({:?}, {:?}, tree)",
            number("low_strength"),
            number("tree_strength")
        ),
        format!(
            "smoothstep({:?}, {:?}, plant_height)",
            number("tree_from_m"),
            number("tree_to_m")
        ),
        format!("const HANGING_SWAY: f32 = {:?};", number("hanging_sway")),
        format!(
            "const HANGING_SHORTEST_M: f32 = {:?};",
            number("hanging_shortest_m")
        ),
        format!("const GUST_AT_MOST: f32 = {:?};", number("gust_at_most")),
    ];
    for fragment in fragments {
        assert!(shader.contains(&fragment), "{fragment}");
    }
    let breeze = format!("const BREEZE: f32 = {:?};", number("breeze"));
    assert!(wind.contains(&breeze), "{breeze}");
}

fn card() -> Card {
    Card {
        reads_16_bit: true,
        widest_picture: 16_384,
        clustered_decals: true,
        free_bytes: Some(8 << 30),
    }
}

fn all_there() -> Surroundings {
    Surroundings {
        live_home: true,
        golden_light: false,
        gardens_at_ultra: true,
        card: card(),
    }
}

#[test]
fn each_missing_condition_gives_its_own_reason() {
    type Take = fn(&mut Surroundings);
    let table: [(Take, Unused); 6] = [
        (|there| there.live_home = false, Unused::NotLiveHome),
        (|there| there.golden_light = true, Unused::GoldenLight),
        (
            |there| there.gardens_at_ultra = false,
            Unused::GardensNotAtUltra,
        ),
        (
            |there| there.card.reads_16_bit = false,
            Unused::No16BitPictures,
        ),
        (
            |there| there.card.widest_picture = SIDE - 1,
            Unused::PictureTooWide {
                side: SIDE,
                widest: SIDE - 1,
            },
        ),
        (
            |there| there.card.clustered_decals = false,
            Unused::NoClusteredDecals,
        ),
    ];
    for (take, reason) in table {
        let mut there = all_there();
        take(&mut there);

        assert_eq!(there.lacking(SIDE), Some(reason));
    }
    assert_eq!(all_there().lacking(SIDE), None);
}

#[test]
fn a_reading_needs_room_for_the_pictures_and_a_gibibyte_more() {
    let bytes = 1000;
    let needed = bytes + SPARE_BYTES;
    let table = [
        (None, Some(Unused::NoMemoryReported)),
        (Some(needed - 1), Some(Unused::MemoryShort { needed })),
        (Some(needed), None),
    ];
    for (free_bytes, expected) in table {
        let mut there = all_there();
        there.card.free_bytes = free_bytes;

        assert_eq!(there.lacking_room(bytes), expected, "{free_bytes:?}");
    }
}

#[test]
fn the_gardens_count_as_ultra_unless_a_lower_choice_is_stored() {
    let table = [
        (None, true),
        (Some("ultra"), true),
        (Some("lush"), true),
        (Some("high"), false),
        (Some("low"), false),
        (Some("off"), false),
    ];
    for (stored, expected) in table {
        assert_eq!(is_ultra(stored), expected, "{stored:?}");
    }
}

#[test]
fn strips_of_whole_rows_come_in_order_and_hold_the_files_bytes() {
    let scratch = Scratch::new("sun-record-strips");
    // Three rows of a 16-bit picture and half a row more.
    let row_bytes = SIDE as usize * 8;
    let delivery = MadeUp::in_scratch(&scratch).delivery(3 * row_bytes + row_bytes / 2);

    let (strips, outcome) = drained(&delivery);

    assert_eq!(outcome, Ok(()));
    let mut order: Vec<_> = strips.iter().map(|strip| strip.slot).collect();
    order.dedup();
    assert_eq!(order, Slot::ALL);
    for slot in Slot::ALL {
        let mut next_row = 0;
        let mut bytes = Vec::new();
        for strip in strips.iter().filter(|strip| strip.slot == slot) {
            assert_eq!(strip.first_row, next_row, "{slot:?}");
            assert_eq!(
                strip.bytes.len(),
                (strip.rows * SIDE * slot.point_bytes()) as usize
            );
            next_row += strip.rows;
            bytes.extend_from_slice(&strip.bytes);
        }
        assert_eq!(next_row, SIDE, "{slot:?}");
        assert_eq!(bytes, contents(slot), "{slot:?}");
    }
    // 3 rows a strip for the two 16-bit pictures, and the others whole.
    assert_eq!(strips.len(), 2 * 7 + 2);
}

#[test]
fn a_wrong_sum_a_short_file_and_a_missing_file_are_refused() {
    let scratch = Scratch::new("sun-record-bad-pictures");
    let made_up = MadeUp::in_scratch(&scratch);
    let outcome = || drained(&made_up.delivery(1 << 20)).1;

    let mut other = contents(Slot::SecondPlants);
    other[7] ^= 1;
    made_up.write_picture(Slot::SecondPlants, &other);
    let wrong_sum = ReadError::Sum {
        file: "plants-1.r8",
    };
    assert_eq!(outcome(), Err(wrong_sum));

    let whole = contents(Slot::SecondSurfaces);
    made_up.write_picture(Slot::SecondSurfaces, &whole[1..]);
    let short = ReadError::Length {
        file: "surfaces-1.rgba16",
        found: 3199,
        expected: 3200,
    };
    assert_eq!(outcome(), Err(short));

    fs::remove_file(made_up.folder.join("surfaces-0.rgba16")).expect("a picture goes");
    assert!(matches!(
        outcome(),
        Err(ReadError::Unreadable {
            file: "surfaces-0.rgba16",
            ..
        })
    ));
}

/// Live Home with Recorded chosen, before its first frame, that looks for a record in `sources`.
/// It logs from this thread.
fn unstarted_home(scratch: &Scratch, sources: RecordSources) -> App {
    let settings = format!("game.{SUN_SHADOWS_SETTING} = recorded\n");
    fs::write(scratch.0.join("settings.txt"), settings).expect("a settings file");
    let save = scratch.0.join("home-save.ron");
    let save = save.to_str().expect("a UTF-8 path");
    let flags = ["--home", "--new", "--home-save", save];
    let mut app = launch_app_with(scratch, &flags, |app| {
        add_headless_visibility(app);
        app.insert_resource(sources);
    });
    app.edit_schedule(PostUpdate, |schedule| {
        schedule.set_executor(SingleThreadedExecutor::new());
    });
    app
}

/// [`unstarted_home`] run until the card can hold the made-up record and a plant stands for the
/// gardens.
fn recorded_home(scratch: &Scratch, sources: RecordSources) -> App {
    let mut app = unstarted_home(scratch, sources);
    app.update();
    app.insert_resource(card());
    app.world_mut()
        .spawn(GardenDecoration("cypress".to_owned()));
    app.update();
    app
}

fn on_the_way(app: &App) -> Arc<Delivery> {
    let carrying = app.world().resource::<Carrying>();
    carrying.delivery().expect("pictures on their way").clone()
}

/// The decals that hold a record, and whether each is kept from culling.
fn record_decals(app: &mut App) -> Vec<(ClusteredDecal, bool)> {
    let world = app.world_mut();
    world
        .query::<(&ClusteredDecal, Has<NoFrustumCulling>)>()
        .iter(world)
        .filter(|(decal, _)| decal.tag == RECORD_TAG)
        .map(|(decal, unculled)| (decal.clone(), unculled))
        .collect()
}

fn choose(app: &mut App, key: &str, value: &str) {
    app.world_mut().write_message(SetGameValue {
        key: key.to_owned(),
        value: value.to_owned(),
    });
    app.update();
}

#[test]
fn the_decal_hangs_only_once_all_four_pictures_are_on_the_card() {
    let scratch = Scratch::new("sun-record-four-pictures");
    let made_up = MadeUp::in_scratch(&scratch);
    let mut app = recorded_home(&scratch, made_up.sources());
    assert!(app.world().contains_resource::<SunRecordIndex>());
    let delivery = on_the_way(&app);

    take_strips(&delivery, 3);
    app.update();
    assert!(record_decals(&mut app).is_empty());

    assert_eq!(drained(&delivery).1, Ok(()));
    app.update();
    app.update();

    let decals = record_decals(&mut app);
    let [(decal, unculled)] = decals.as_slice() else {
        panic!("one decal, not {}", decals.len());
    };
    assert!(*unculled);
    let slots = [
        &decal.base_color_texture,
        &decal.emissive_texture,
        &decal.normal_map_texture,
        &decal.metallic_roughness_texture,
    ]
    .map(|picture| picture.as_ref().map(Handle::id));
    assert_eq!(slots, delivery.pictures().map(Some));
    let images = app.world().resource::<Assets<Image>>();
    for (slot, picture) in Slot::ALL.into_iter().zip(delivery.pictures()) {
        let picture = images.get(picture).expect("a picture");
        assert_eq!(picture.texture_descriptor.size.width, SIDE);
        assert_eq!(picture.data, None);
        let format = match slot {
            Slot::FirstSurfaces | Slot::SecondSurfaces => TextureFormat::Rgba16Unorm,
            Slot::FirstPlants | Slot::SecondPlants => TextureFormat::R8Unorm,
        };
        assert_eq!(picture.texture_descriptor.format, format);
    }
}

/// By its place the shaders push the plants' shade with the gusts that sway the plants.
#[test]
fn the_decal_hangs_as_far_east_as_the_wind_has_seconds() {
    let scratch = Scratch::new("sun-record-winds-time");
    let made_up = MadeUp::in_scratch(&scratch);
    let mut app = recorded_home(&scratch, made_up.sources());
    assert_eq!(drained(&on_the_way(&app)).1, Ok(()));

    for _ in 0..3 {
        app.update();
    }

    let world = app.world_mut();
    let seconds = world.resource::<WeatherClock>().seconds();
    let place = world
        .query_filtered::<&GlobalTransform, With<ClusteredDecal>>()
        .single(world)
        .expect("the record's decal")
        .affine()
        .inverse()
        .translation;
    assert!(seconds > 0.0, "the wind stands still");
    assert_eq!(-place.x, seconds);
}

#[test]
fn the_decal_goes_in_the_frame_the_record_may_no_longer_be_used() {
    let scratch = Scratch::new("sun-record-falls-away");
    let made_up = MadeUp::in_scratch(&scratch);
    let mut app = recorded_home(&scratch, made_up.sources());
    let falls_away = [
        (SUN_SHADOWS_SETTING, "on", "recorded"),
        ("gardens", "high", "ultra"),
    ];
    for (key, away, back) in falls_away {
        assert_eq!(drained(&on_the_way(&app)).1, Ok(()), "{key}");
        app.update();
        assert_eq!(record_decals(&mut app).len(), 1, "{key}");

        choose(&mut app, key, away);
        assert!(record_decals(&mut app).is_empty(), "{key} = {away}");

        // It is read again.
        choose(&mut app, key, back);
    }
}

#[test]
fn a_choice_taken_back_while_reading_lets_the_reading_go() {
    let scratch = Scratch::new("sun-record-taken-back");
    let made_up = MadeUp::in_scratch(&scratch);
    let mut app = recorded_home(&scratch, made_up.sources());
    let delivery = on_the_way(&app);

    choose(&mut app, SUN_SHADOWS_SETTING, "off");

    // Nothing holds it but this test, so that dropping it ends the reading.
    assert_eq!(Arc::strong_count(&delivery), 1);
    assert!(matches!(
        app.world().resource::<Carrying>(),
        Carrying::Nowhere
    ));
}

#[test]
fn a_picture_that_differs_from_its_sum_leaves_no_decal_and_is_warned_of_once() {
    let scratch = Scratch::new("sun-record-spoilt-picture");
    let made_up = MadeUp::in_scratch(&scratch);
    let mut other = contents(Slot::SecondPlants);
    other[7] ^= 1;
    made_up.write_picture(Slot::SecondPlants, &other);

    let logged = logged_by(&scratch, || {
        let mut app = recorded_home(&scratch, made_up.sources());
        let spoilt = ReadError::Sum {
            file: "plants-1.r8",
        };
        assert_eq!(drained(&on_the_way(&app)).1, Err(spoilt));
        for _ in 0..3 {
            app.update();
        }
        assert!(record_decals(&mut app).is_empty());
    });

    let warning = "recorded shadows unused: plants-1.r8 differs from its sum";
    assert_eq!(logged.matches(warning).count(), 1, "{logged}");
}

#[test]
fn a_bad_index_is_warned_of_and_leaves_live_shadows() {
    let scratch = Scratch::new("sun-record-old-format");
    let made_up = MadeUp::in_scratch(&scratch);
    let mut index = good_index();
    index["format"] = json!(1);
    made_up.write_index(&index);

    let logged = logged_by(&scratch, || {
        let mut app = recorded_home(&scratch, made_up.sources());
        assert!(!app.world().contains_resource::<SunRecordIndex>());
        assert!(record_decals(&mut app).is_empty());
    });

    let warning = "recorded shadows unused: sun-record.json has format 1";
    assert_eq!(logged.matches(warning).count(), 1, "{logged}");
}

#[test]
fn a_record_that_is_used_is_told_once_when_ready() {
    let scratch = Scratch::new("sun-record-ready");
    let made_up = MadeUp::in_scratch(&scratch);

    let logged = logged_by(&scratch, || {
        let mut app = recorded_home(&scratch, made_up.sources());
        assert_eq!(drained(&on_the_way(&app)).1, Ok(()));
        for _ in 0..3 {
            app.update();
        }
    });

    let ready = "Home: recorded shadows ready: 1 squares in ";
    assert_eq!(logged.matches(ready).count(), 1, "{logged}");
}

#[test]
fn without_a_folder_there_is_no_decal_and_no_error() {
    let scratch = Scratch::new("sun-record-no-folder");

    let logged = logged_by(&scratch, || {
        let mut app = recorded_home(&scratch, RecordSources::none());
        app.update();
        assert!(record_decals(&mut app).is_empty());
    });

    let told: Vec<_> = logged
        .lines()
        .filter(|line| line.contains("recorded shadows"))
        .collect();
    let [line] = told.as_slice() else {
        panic!("one line: {told:?}");
    };
    assert!(line.contains("unused: AETHERFALL_SUN_RECORD_DIR is not set"));
    assert!(line.contains(" INFO "), "{line}");
}

#[test]
fn every_reason_has_its_line_but_a_view_with_a_light_of_its_own() {
    use OpeningLine::{CardCannot, Damaged, NeedsGardens, NeedsMemory, NoRecording};
    let index = Unused::BadIndex;
    let table = [
        (Unused::NoFolder, Some(NoRecording)),
        (index(IndexError::Missing), Some(NoRecording)),
        (index(IndexError::Format(1)), Some(NoRecording)),
        (
            index(IndexError::OtherCity(String::new())),
            Some(NoRecording),
        ),
        (
            index(IndexError::NoGardens(String::new())),
            Some(NoRecording),
        ),
        (
            index(IndexError::OtherGardens(String::new())),
            Some(NoRecording),
        ),
        (index(IndexError::OtherSun), Some(NoRecording)),
        (index(IndexError::OtherWind("sway")), Some(NoRecording)),
        (
            index(IndexError::OtherPose(String::new())),
            Some(NoRecording),
        ),
        (index(IndexError::Unreadable(String::new())), Some(Damaged)),
        (index(IndexError::Malformed(String::new())), Some(Damaged)),
        (index(IndexError::Sizes), Some(Damaged)),
        (index(IndexError::SquareCount(8)), Some(Damaged)),
        (index(IndexError::Place(0)), Some(Damaged)),
        (index(IndexError::Codes(0)), Some(Damaged)),
        (index(IndexError::Pictures), Some(Damaged)),
        (
            Unused::Unread(ReadError::Sum {
                file: "plants-0.r8",
            }),
            Some(Damaged),
        ),
        (Unused::Unread(ReadError::Broke), Some(Damaged)),
        (Unused::GardensNotAtUltra, Some(NeedsGardens)),
        (Unused::MemoryShort { needed: 1 }, Some(NeedsMemory)),
        (Unused::No16BitPictures, Some(CardCannot)),
        (
            Unused::PictureTooWide { side: 2, widest: 1 },
            Some(CardCannot),
        ),
        (Unused::NoClusteredDecals, Some(CardCannot)),
        (Unused::NoMemoryReported, Some(CardCannot)),
        (Unused::NotLiveHome, None),
        (Unused::GoldenLight, None),
    ];
    for (why, expected) in table {
        assert_eq!(OpeningLine::of(&why), expected, "{why:?}");
    }
}

#[test]
fn the_lines_are_worded_as_approved() {
    let text = HomeText::builtin().expect("the home text");
    let table = [
        (
            OpeningLine::NoRecording,
            "Not in use now: no recording for this city.",
        ),
        (
            OpeningLine::Damaged,
            "Not in use now: the recording is damaged, drawn live instead.",
        ),
        (
            OpeningLine::NeedsGardens,
            "Not in use now: needs Gardens on Ultra.",
        ),
        (
            OpeningLine::NeedsMemory,
            "Not in use now: needs 3 GB of free graphics memory.",
        ),
        (
            OpeningLine::CardCannot,
            "Not in use now: this graphics card cannot use it.",
        ),
        (OpeningLine::Loading, "Loading the recording."),
    ];
    for (opening, words) in table {
        assert_eq!(text.line(opening.text_key()), words);
    }
}

fn line_now(app: &App) -> Option<&str> {
    app.world()
        .resource::<OpeningLines>()
        .line_of(SUN_SHADOWS_SETTING, "recorded")
}

#[test]
fn without_a_folder_the_line_stands_only_while_the_row_counts_and_is_recorded() {
    let scratch = Scratch::new("sun-record-line-no-folder");
    let mut app = recorded_home(&scratch, RecordSources::none());
    let no_recording = Some("Not in use now: no recording for this city.");
    assert_eq!(line_now(&app), no_recording);
    let takes_it_away = [
        ("gfx_home_look", "on", "off"),
        (SUN_SHADOWS_SETTING, "on", "recorded"),
    ];

    for (key, away, back) in takes_it_away {
        choose(&mut app, key, away);
        assert_eq!(line_now(&app), None, "{key} = {away}");
        choose(&mut app, key, back);
        assert_eq!(line_now(&app), no_recording, "{key} = {back}");
    }
}

/// The tabs of the Settings screen: Display, Audio, Graphics, Controls, then Game.
const SETTINGS_TAB_COUNT: usize = 5;
const RECORDED_SAYS: &str = "Finer shadows of plants and houses in parts of the city, recorded \
    beforehand; everywhere else they are drawn live. Needs Gardens on Ultra, about 3 GB of free \
    graphics memory and a recording made for this city. Not available on Mac.";

fn shows(app: &mut App, line: &str) -> bool {
    let world = app.world_mut();
    world
        .query::<&Text>()
        .iter(world)
        .any(|text| text.0 == line)
}

/// Long enough for a tooltip's delay and fade.
fn dwell(app: &mut App) {
    for _ in 0..10 {
        step(app, 100);
    }
}

/// Live Home with Recorded chosen, laid out, with the Settings screen's cursor on the row and a
/// card that can hold the made-up record but for what `card` lacks.
fn resting_on_the_row(scratch: &Scratch, sources: RecordSources, card: Card) -> App {
    let settings = format!("game.{SUN_SHADOWS_SETTING} = recorded\n");
    fs::write(scratch.0.join("settings.txt"), settings).expect("a settings file");
    let mut app = live_home_app(scratch, |app| {
        add_ui_layout(app);
        app.add_plugins(ButtonPlugin);
        open_the_screen(app);
        app.insert_resource(sources);
    });
    load_theme_fonts(&mut app);
    app.insert_resource(card);
    app.world_mut()
        .spawn(GardenDecoration("cypress".to_owned()));
    app.world_mut().write_message(OpenSettings);
    app.update();
    for _ in 0..SETTINGS_TAB_COUNT {
        if shows(&mut app, "Sun shadows") {
            break;
        }
        ui_tap(&mut app, KeyCode::Tab);
    }
    rest_on_row(&mut app, "Sun shadows");
    dwell(&mut app);
    app
}

fn says(line: &str) -> String {
    format!("Recorded: {line} {RECORDED_SAYS}")
}

#[test]
fn the_open_box_shows_the_line_as_it_comes_changes_and_goes() {
    let scratch = Scratch::new("sun-record-line-in-the-box");
    let made_up = MadeUp::in_scratch(&scratch);
    let no_room = Card {
        free_bytes: Some(0),
        ..card()
    };
    let mut app = resting_on_the_row(&scratch, made_up.sources(), no_room);
    let memory = says("Not in use now: needs 3 GB of free graphics memory.");
    assert!(shows(&mut app, &memory));

    app.insert_resource(Card {
        reads_16_bit: false,
        ..card()
    });
    dwell(&mut app);
    let cannot = says("Not in use now: this graphics card cannot use it.");
    assert!(shows(&mut app, &cannot));
    assert!(!shows(&mut app, &memory));

    app.insert_resource(card());
    dwell(&mut app);
    assert!(shows(&mut app, &says("Loading the recording.")));

    assert_eq!(drained(&on_the_way(&app)).1, Ok(()));
    dwell(&mut app);
    assert!(shows(&mut app, &format!("Recorded: {RECORDED_SAYS}")));
    assert!(!shows(&mut app, &says("Loading the recording.")));
}

#[test]
fn other_rows_keep_their_words_while_the_line_stands() {
    let scratch = Scratch::new("sun-record-line-other-rows");
    let mut app = resting_on_the_row(&scratch, RecordSources::none(), card());
    let no_recording = says("Not in use now: no recording for this city.");
    assert!(shows(&mut app, &no_recording));

    rest_on_row(&mut app, "City stone");
    dwell(&mut app);

    assert!(shows(&mut app, "Strong: The full weathering."));
    assert!(!shows(&mut app, &no_recording));
}
