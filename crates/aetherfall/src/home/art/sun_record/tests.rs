//! The recorded shadows' tests, on made-up records of a few points and without a graphics card:
//! the tests take the strips that the card would take.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use bevy::{
    camera::visibility::NoFrustumCulling,
    ecs::schedule::SingleThreadedExecutor,
    image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor},
    light::ClusteredDecal,
    prelude::*,
    render::render_resource::TextureFormat,
    ui_widgets::ButtonPlugin,
    world_serialization::WorldAsset,
};
use gt_settings::{
    MissingHelp, OpenSettings, RowHelp, RowHelps, RowId, SetGameValue, rows_without_help,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::{
    Carrying, GARDENS_SETTING, RECORD_TAG, RecordSources, ShadowShader, StartupGraphics,
    conditions::{Card, SPARE_BYTES, Surroundings, UltraGardens, Unused},
    index::{Grain, INDEX, IndexError, Installed, SUMS, Slot, SunRecordIndex, WIND, read_index},
    matches_recording,
    opening_line::OpeningLine,
    reading::{Delivery, PictureFile, ReadError, Strip},
    the_card_is_asked,
};
use crate::{
    Action,
    home::{
        art::{
            city::{FirstPictureHold, installed_register_digest},
            gardens::{FittedGarden, GardenDecoration, GardenRoot, InHouse},
            sky::WeatherClock,
        },
        live_home_app,
        preview_light::PreviewSun,
        row_conditions::fixtures::rest_on_row,
        sun_shadows::SUN_SHADOWS_SETTING,
        tests::add_headless_visibility,
        text::HomeText,
    },
    settings_help::OpeningLines,
    tests::{Scratch, launch_app_with, logged_by, tap},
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
            "fine": {"side": FINE, "point_m": 6.4},
            "coarse": {"side": COARSE, "point_m": 32.0},
        },
        "pose": "mean",
        "wind": wind,
        "ground_models": [{"name": "cypress.glb", "sha256": sha256_of(b"a finer cypress")}],
        "pictures": pictures,
        "squares": [{
            "cell": [3, -2],
            "low_m": [64.0, -256.0],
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
        point_m: 6.4,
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
    let table: [(Spoil, IndexError); 14] = [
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
            |index| index["grid"]["fine"]["point_m"] = json!(6.3),
            IndexError::Sizes,
        ),
        (
            |index| index["grid"]["coarse"]["point_m"] = json!(31.0),
            IndexError::Sizes,
        ),
        (
            |index| index["squares"][0]["low_m"][0] = json!(65.0),
            IndexError::Place(0),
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
    fs::write(made_up.folder.join(INDEX), [0xff]).expect("an index that is no text");
    assert!(matches!(made_up.read(), Err(IndexError::Malformed(_))));
    fs::remove_file(made_up.folder.join(INDEX)).expect("the index goes");
    fs::create_dir(made_up.folder.join(INDEX)).expect("a folder in its place");
    assert!(matches!(made_up.read(), Err(IndexError::Unreadable(_))));
}

/// The index with a second square beside the first, its coarse copy from `coarse_corner` on.
fn two_squares(coarse_corner: [u32; 2]) -> Value {
    let mut index = good_index();
    let mut second = index["squares"][0].clone();
    second["cell"] = json!([4, -2]);
    second["low_m"] = json!([128.0, -256.0]);
    second["place"] = json!(1);
    second["corner"] = json!([FINE, 0]);
    second["coarse_corner"] = json!(coarse_corner);
    index["squares"]
        .as_array_mut()
        .expect("the squares")
        .push(second);
    index
}

#[test]
fn coarse_copies_may_touch_but_not_overlap() {
    let scratch = Scratch::new("sun-record-coarse-copies");
    let made_up = MadeUp::in_scratch(&scratch);
    let table = [
        ([FINE + COARSE, FINE], None),
        ([FINE, FINE + COARSE], None),
        ([FINE + COARSE - 1, FINE], Some(IndexError::Place(1))),
        ([FINE, FINE], Some(IndexError::Place(1))),
    ];
    for (coarse_corner, refusal) in table {
        made_up.write_index(&two_squares(coarse_corner));

        assert_eq!(made_up.read().err(), refusal, "{coarse_corner:?}");
    }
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
        gardens: UltraGardens::Planted,
        shader: ShadowShader::ReadsTheRecord,
        card: card(),
    }
}

#[test]
fn each_missing_condition_gives_its_own_reason() {
    type Take = fn(&mut Surroundings);
    let table: [(Take, Unused); 9] = [
        (|there| there.live_home = false, Unused::NotLiveHome),
        (|there| there.golden_light = true, Unused::GoldenLight),
        (
            |there| there.gardens = UltraGardens::Lacking,
            Unused::GardensNotAtUltra,
        ),
        (
            |there| there.gardens = UltraGardens::ToCome,
            Unused::PlantsToCome,
        ),
        (
            |there| there.shader = ShadowShader::Awaited,
            Unused::ShaderToCome,
        ),
        (
            |there| there.shader = ShadowShader::Unknown,
            Unused::UnknownShader,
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

/// What the card is asked by: nothing of its own answers.
#[test]
fn what_is_lacking_or_waited_for_holds_back_the_question_to_the_card() {
    let mut there = all_there();
    there.card = Card::default();
    assert_eq!(there.before_the_card(), None);

    there.gardens = UltraGardens::ToCome;
    assert_eq!(there.before_the_card(), Some(Unused::PlantsToCome));

    there.gardens = UltraGardens::Lacking;
    assert_eq!(there.before_the_card(), Some(Unused::GardensNotAtUltra));
}

/// Told after the gardens, it would send the player to a choice that changes nothing.
#[test]
fn an_unknown_engine_text_is_told_before_the_gardens() {
    for gardens in [UltraGardens::Lacking, UltraGardens::ToCome] {
        let there = Surroundings {
            gardens,
            shader: ShadowShader::Unknown,
            ..all_there()
        };

        assert_eq!(
            there.lacking(SIDE),
            Some(Unused::UnknownShader),
            "{gardens:?}"
        );
    }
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
fn recorded_shadows_require_the_full_ultra_layout() {
    let table = [
        (Some("auto"), true),
        (None, true),
        (Some("ultra"), true),
        (Some("lush"), true),
        (Some("high"), false),
        (Some("low"), false),
        (Some("off"), false),
    ];
    for (stored, expected) in table {
        assert_eq!(
            matches_recording(stored, StartupGraphics::Full),
            expected,
            "{stored:?}"
        );
        for profile in [
            StartupGraphics::Minimum,
            StartupGraphics::Compact,
            StartupGraphics::Balanced,
            StartupGraphics::High,
        ] {
            assert_eq!(
                matches_recording(stored, profile),
                stored == Some("ultra"),
                "{stored:?} {profile:?}"
            );
        }
    }
}

/// Each option on the Gardens row is covered by the recording decision above.
#[test]
fn the_gardens_choices_known_here_are_those_of_the_row() {
    let scratch = Scratch::new("sun-record-gardens-choices");
    let mut app = live_home_app(&scratch, |_| {});
    let row = RowId::GameRow(GARDENS_SETTING.to_owned());
    let choices = ["auto", "off", "low", "high", "ultra"]
        .iter()
        .map(|&value| (value.to_owned(), "Known.".to_owned()))
        .collect();
    let help = RowHelp {
        about: "Gardens.".to_owned(),
        choices,
    };
    let mut helps = RowHelps::default();
    helps.describe(row.clone(), help).expect("a description");
    app.insert_resource(helps);

    let world = app.world();
    let unknown_here: Vec<_> = rows_without_help::<Action>(world)
        .into_iter()
        .filter(|missing| matches!(missing, MissingHelp::Choices { row: of, .. } if *of == row))
        .collect();
    assert!(unknown_here.is_empty(), "{unknown_here:?}");
    // A choice the row no longer has, or a row under another key.
    assert_eq!(RowHelps::problems::<Action>(world), Vec::<String>::new());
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

// Log capture is local to the test thread. Otherwise another test polling
// Bevy's shared task pool can run this fixture's PostUpdate and log its reason.
fn keep_record_logs_on_this_thread(app: &mut App) {
    app.edit_schedule(PostUpdate, |schedule| {
        schedule.set_executor(SingleThreadedExecutor::new());
    });
}

/// Live Home with Recorded chosen, before its first frame, that looks for a record in `sources`.
fn unstarted_home(scratch: &Scratch, sources: RecordSources) -> App {
    let settings = format!("game.{SUN_SHADOWS_SETTING} = recorded\n");
    fs::write(scratch.0.join("settings.txt"), settings).expect("a settings file");
    let save = scratch.0.join("home-save.ron");
    let save = save.to_str().expect("a UTF-8 path");
    let flags = ["--home", "--new", "--home-save", save, "--agent-playtest"];
    let mut app = launch_app_with(scratch, &flags, |app| {
        add_headless_visibility(app);
        // A fitted garden reports the assets it holds, including replacement scenes.
        app.init_asset::<WorldAsset>();
        app.insert_resource(sources);
    });
    keep_record_logs_on_this_thread(&mut app);
    // These apps have no engine shader to answer.
    app.insert_resource(ShadowShader::ReadsTheRecord);
    app
}

fn plant_garden(app: &mut App, name: &str) -> Entity {
    let world = app.world_mut();
    let root = world
        .spawn((GardenRoot::fixture(), FittedGarden { full_ultra: true }))
        .id();
    world.spawn((GardenDecoration(name.to_owned()), ChildOf(root)));
    root
}

fn uproot_garden(app: &mut App) {
    let world = app.world_mut();
    let root = world
        .query_filtered::<Entity, With<GardenRoot>>()
        .single(world)
        .unwrap();
    world.despawn(root);
}

/// [`unstarted_home`] run until the card can hold the made-up record and a plant stands for the
/// gardens.
fn recorded_home(scratch: &Scratch, sources: RecordSources) -> App {
    let mut app = unstarted_home(scratch, sources);
    app.update();
    app.insert_resource(card());
    plant_garden(&mut app, "cypress");
    // In its first frame a plant still counts as to come.
    app.update();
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
        assert_eq!(
            format!("{:?}", picture.sampler),
            format!("{:?}", clouds_sampler())
        );
    }
}

/// The sampler of `weather/cloud_shade.rs`, which Bevy would replace by that of the record's first
/// picture if the decal came first.
fn clouds_sampler() -> ImageSampler {
    ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        ..ImageSamplerDescriptor::linear()
    })
}

/// Behind every eye that looks down, so that Bevy slices the lamps' clusters no farther for it.
#[test]
fn the_decal_hangs_behind_homes_eye() {
    let scratch = Scratch::new("sun-record-behind-the-eye");
    let made_up = MadeUp::in_scratch(&scratch);
    let mut app = recorded_home(&scratch, made_up.sources());
    assert_eq!(drained(&on_the_way(&app)).1, Ok(()));
    for _ in 0..3 {
        app.update();
    }

    let world = app.world_mut();
    let decal = world
        .query_filtered::<&GlobalTransform, With<ClusteredDecal>>()
        .single(world)
        .expect("the record's decal")
        .translation();
    let eyes: Vec<GlobalTransform> = world
        .query_filtered::<&GlobalTransform, With<Camera3d>>()
        .iter(world)
        .copied()
        .collect();
    assert!(!eyes.is_empty());
    for eye in eyes {
        let ahead_m = (decal - eye.translation()).dot(*eye.forward());
        assert!(ahead_m < 0.0, "{ahead_m} m ahead of the eye");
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
    type Change = fn(&mut App);
    let scratch = Scratch::new("sun-record-falls-away");
    let made_up = MadeUp::in_scratch(&scratch);
    let mut app = recorded_home(&scratch, made_up.sources());
    let falls_away: [(&str, Change, Change); 5] = [
        (
            "Sun shadows Live",
            |app| choose(app, SUN_SHADOWS_SETTING, "on"),
            |app| choose(app, SUN_SHADOWS_SETTING, "recorded"),
        ),
        (
            "Gardens High",
            |app| choose(app, "gardens", "high"),
            |app| choose(app, "gardens", "ultra"),
        ),
        (
            "Golden light",
            |app| choose(app, "gfx_home_look", "on"),
            |app| choose(app, "gfx_home_look", "off"),
        ),
        (
            "F3",
            |app| tap(app, KeyCode::F3),
            |app| tap(app, KeyCode::F3),
        ),
        (
            "F9",
            |app| tap(app, KeyCode::F9),
            |app| tap(app, KeyCode::F9),
        ),
    ];
    for (case, fall_away, come_back) in falls_away {
        assert_eq!(drained(&on_the_way(&app)).1, Ok(()), "{case}");
        app.update();
        assert_eq!(record_decals(&mut app).len(), 1, "{case}");

        fall_away(&mut app);
        assert!(record_decals(&mut app).is_empty(), "{case}");

        // A change of camera can invalidate the fit. This fixture has no
        // meshes to warm, so supply the refit that a real bed would get.
        come_back(&mut app);
        let world = app.world_mut();
        let root = world
            .query_filtered::<Entity, With<GardenRoot>>()
            .single(world)
            .unwrap();
        if world.get::<FittedGarden>(root).is_none() {
            world
                .entity_mut(root)
                .insert(FittedGarden { full_ultra: true });
            app.update();
            assert_eq!(judged_gardens(&app), UltraGardens::ToCome, "{case}");
        }
        app.update();
    }
}

/// Whether the card would be asked now, had the game a renderer.
fn card_is_asked(app: &mut App) -> bool {
    app.world_mut()
        .run_system_cached(the_card_is_asked)
        .expect("the condition runs")
}

fn wait_a_second(app: &mut App) {
    app.world_mut()
        .resource_mut::<Time<Real>>()
        .advance_by(Duration::from_secs(1));
}

/// Live Home with Recorded chosen and a record, on a card with no room for it.
fn home_without_room(scratch: &Scratch) -> App {
    let made_up = MadeUp::in_scratch(scratch);
    let mut app = unstarted_home(scratch, made_up.sources());
    // Let the first camera initialise its pipelines before fitting the mock bed.
    app.update();
    app.insert_resource(Card {
        free_bytes: Some(0),
        ..card()
    });
    plant_garden(&mut app, "cypress");
    for _ in 0..3 {
        app.update();
    }
    app
}

#[test]
fn a_card_short_of_memory_is_asked_once_a_second() {
    let scratch = Scratch::new("sun-record-asked-once-a-second");
    let mut app = home_without_room(&scratch);

    assert!(card_is_asked(&mut app));
    assert!(!card_is_asked(&mut app));
    wait_a_second(&mut app);
    assert!(card_is_asked(&mut app));
}

#[test]
fn the_card_is_not_asked_while_something_else_is_lacking() {
    let scratch = Scratch::new("sun-record-not-asked");
    let mut app = home_without_room(&scratch);
    let lacks = [
        ("gfx_home_look", "on", "off"),
        ("gardens", "high", "ultra"),
        (SUN_SHADOWS_SETTING, "on", "recorded"),
    ];
    for (key, away, back) in lacks {
        choose(&mut app, key, away);
        wait_a_second(&mut app);
        assert!(!card_is_asked(&mut app), "{key} = {away}");
        choose(&mut app, key, back);
    }
}

#[test]
fn the_card_is_asked_before_a_reading_and_not_during_one() {
    let scratch = Scratch::new("sun-record-asked-before-a-reading");
    let mut app = home_without_room(&scratch);
    assert!(card_is_asked(&mut app));

    app.insert_resource(card());
    app.update();

    on_the_way(&app);
    wait_a_second(&mut app);
    assert!(!card_is_asked(&mut app));
}

#[test]
fn without_a_record_the_card_is_never_asked() {
    let scratch = Scratch::new("sun-record-never-asked");
    let mut app = recorded_home(&scratch, RecordSources::none());

    assert!(!card_is_asked(&mut app));
}

/// Chosen but not planted yet, the gardens of Ultra are on their way: the record is loading with
/// them, and nothing is lacking until they turn out not to come.
#[test]
fn gardens_still_to_be_planted_are_waited_for_in_silence() {
    let scratch = Scratch::new("sun-record-plants-to-come");
    let made_up = MadeUp::in_scratch(&scratch);

    let logged = logged_by(&scratch, || {
        let mut app = unstarted_home(&scratch, made_up.sources());
        app.insert_resource(card());
        for _ in 0..3 {
            // As gardens on their way answer: these tests have none to read.
            app.insert_resource(FirstPictureHold(true));
            app.update();
        }
        assert_eq!(line_now(&app), Some("Loading the recording."));
        assert!(app.world().resource::<Carrying>().delivery().is_none());

        // Refused, as the gardens of these tests are, they hold nothing back.
        app.update();
        app.update();
        assert_eq!(
            line_now(&app),
            Some("Not in use now: needs Gardens on Ultra.")
        );
    });

    let lacking = "recorded shadows unused: no gardens are planted at Ultra";
    assert_eq!(logged.matches(lacking).count(), 1, "{logged}");
    assert!(!logged.contains("not planted yet"), "{logged}");
}

/// The gardens hold their first picture back until their files are on the card: only then does the
/// card's free memory tell what is left for the record.
#[test]
fn a_new_reading_waits_for_the_gardens_to_be_fitted_and_the_card_is_not_asked() {
    let scratch = Scratch::new("sun-record-waits-for-the-fit");
    let made_up = MadeUp::in_scratch(&scratch);
    let mut app = unstarted_home(&scratch, made_up.sources());
    app.update();
    app.insert_resource(card());
    plant_garden(&mut app, "cypress");

    for _ in 0..3 {
        app.insert_resource(FirstPictureHold(true));
        app.update();
        assert!(app.world().resource::<Carrying>().delivery().is_none());
        assert_eq!(line_now(&app), Some("Loading the recording."));
        assert!(!card_is_asked(&mut app));
    }

    app.update();
    app.update();
    on_the_way(&app);
}

#[test]
fn a_record_that_hangs_stays_while_the_gardens_are_replanted() {
    let scratch = Scratch::new("sun-record-replanted");
    let made_up = MadeUp::in_scratch(&scratch);
    let mut app = recorded_home(&scratch, made_up.sources());
    assert_eq!(drained(&on_the_way(&app)).1, Ok(()));
    app.update();
    uproot_garden(&mut app);

    app.insert_resource(FirstPictureHold(true));
    app.update();

    assert_eq!(record_decals(&mut app).len(), 1);
    assert_eq!(line_now(&app), None);
}

/// High to Ultra replants before the gardens say that they hold the first picture back.
#[test]
fn plants_new_in_a_frame_are_waited_for_though_nothing_is_held_back_yet() {
    let scratch = Scratch::new("sun-record-new-plants");
    let made_up = MadeUp::in_scratch(&scratch);
    let mut app = recorded_home(&scratch, made_up.sources());
    choose(&mut app, GARDENS_SETTING, "high");
    assert!(!app.world().resource::<FirstPictureHold>().0);

    uproot_garden(&mut app);
    plant_garden(&mut app, "olive");
    choose(&mut app, GARDENS_SETTING, "ultra");

    assert!(app.world().resource::<Carrying>().delivery().is_none());
    app.update();
    on_the_way(&app);
}

fn judged_gardens(app: &App) -> UltraGardens {
    *app.world().resource::<UltraGardens>()
}

#[test]
fn plants_left_by_a_removed_bed_cannot_start_loading_a_recording() {
    let mut app = App::new();
    app.init_resource::<UltraGardens>()
        .add_systems(PostUpdate, super::judge_the_gardens);
    // The old bed is hidden and its root and fit are gone. Its plants
    // remain for several frames while the next Ultra layout loads.
    let old = app.world_mut().spawn(Visibility::Hidden).id();
    app.world_mut()
        .spawn((GardenDecoration("olive".into()), ChildOf(old)));
    app.update();
    assert_ne!(judged_gardens(&app), UltraGardens::Planted);
    app.world_mut().spawn(FittedGarden { full_ultra: false });
    app.update();
    app.update();
    assert_ne!(judged_gardens(&app), UltraGardens::Planted);
    plant_garden(&mut app, "cypress");
    app.update();
    assert_eq!(judged_gardens(&app), UltraGardens::ToCome);
    app.update();
    assert_eq!(judged_gardens(&app), UltraGardens::Planted);
}

#[test]
fn greenhouse_chunks_count_as_new_for_one_frame_without_replacing_the_garden() {
    let mut app = App::new();
    app.init_resource::<UltraGardens>()
        .add_systems(PostUpdate, super::judge_the_gardens);
    let root = plant_garden(&mut app, "cypress");
    app.update();
    assert_eq!(judged_gardens(&app), UltraGardens::ToCome);
    app.update();
    assert_eq!(judged_gardens(&app), UltraGardens::Planted);

    let world = app.world_mut();
    let chunk = world.spawn((InHouse(Vec3::ZERO), ChildOf(root))).id();
    world.spawn((GardenDecoration("olive".to_owned()), ChildOf(chunk)));
    app.update();
    assert_eq!(judged_gardens(&app), UltraGardens::ToCome);
    app.update();
    assert_eq!(judged_gardens(&app), UltraGardens::Planted);

    app.world_mut().despawn(chunk);
    app.update();
    assert_eq!(judged_gardens(&app), UltraGardens::Planted);
    uproot_garden(&mut app);
    app.update();
    assert_eq!(judged_gardens(&app), UltraGardens::Lacking);
}

#[test]
fn without_a_record_the_gardens_are_never_judged() {
    let scratch = Scratch::new("sun-record-never-judged");

    let app = recorded_home(&scratch, RecordSources::none());

    // Plants stand, so a judgement would say `Planted`.
    assert_eq!(judged_gardens(&app), UltraGardens::Lacking);
}

#[test]
fn the_gardens_are_not_judged_while_recorded_is_not_chosen() {
    let scratch = Scratch::new("sun-record-not-judged-on-live");
    let made_up = MadeUp::in_scratch(&scratch);
    let mut app = recorded_home(&scratch, made_up.sources());
    assert_eq!(judged_gardens(&app), UltraGardens::Planted);

    choose(&mut app, SUN_SHADOWS_SETTING, "on");
    choose(&mut app, GARDENS_SETTING, "high");

    assert_eq!(judged_gardens(&app), UltraGardens::Planted);
}

/// The system has not seen them, so in its first frame back they count as new.
#[test]
fn plants_that_came_while_live_was_chosen_cost_one_frame_of_waiting_at_most() {
    let scratch = Scratch::new("sun-record-plants-while-live");
    let made_up = MadeUp::in_scratch(&scratch);
    let mut app = recorded_home(&scratch, made_up.sources());
    choose(&mut app, SUN_SHADOWS_SETTING, "on");
    uproot_garden(&mut app);
    plant_garden(&mut app, "olive");
    app.update();

    choose(&mut app, SUN_SHADOWS_SETTING, "recorded");
    assert_eq!(judged_gardens(&app), UltraGardens::ToCome);
    assert!(app.world().resource::<Carrying>().delivery().is_none());
    app.update();

    on_the_way(&app);
}

/// The last answer, `Planted`, is stale by then: the gardens have gone to High meanwhile.
#[test]
fn an_answer_from_before_starts_no_reading_when_recorded_is_chosen_again() {
    let scratch = Scratch::new("sun-record-stale-answer");
    let made_up = MadeUp::in_scratch(&scratch);
    let mut app = recorded_home(&scratch, made_up.sources());
    choose(&mut app, SUN_SHADOWS_SETTING, "on");
    choose(&mut app, GARDENS_SETTING, "high");

    choose(&mut app, SUN_SHADOWS_SETTING, "recorded");

    assert!(app.world().resource::<Carrying>().delivery().is_none());
    assert_eq!(
        line_now(&app),
        Some("Not in use now: needs Gardens on Ultra.")
    );
}

#[test]
fn nothing_is_loaded_for_a_shader_that_cannot_read_the_record() {
    let scratch = Scratch::new("sun-record-unknown-shader");
    let made_up = MadeUp::in_scratch(&scratch);

    let logged = logged_by(&scratch, || {
        let mut app = unstarted_home(&scratch, made_up.sources());
        app.insert_resource(ShadowShader::Unknown);
        app.insert_resource(card());
        plant_garden(&mut app, "cypress");
        for _ in 0..3 {
            app.update();
        }
        assert!(app.world().resource::<Carrying>().delivery().is_none());
        assert!(!card_is_asked(&mut app));
        assert_eq!(
            line_now(&app),
            Some("Not in use now: the recording could not be read, drawn live instead.")
        );
    });

    let warning = "recorded shadows unused: the engine's shadow shader is not the one";
    assert_eq!(logged.matches(warning).count(), 1, "{logged}");
}

/// The Rust files under `folder` but the tests' own.
fn sources_under(folder: &Path) -> Vec<PathBuf> {
    fs::read_dir(folder)
        .expect("a source folder")
        .map(|entry| entry.expect("a source").path())
        .flat_map(|path| {
            if path.is_dir() {
                sources_under(&path)
            } else {
                vec![path]
            }
        })
        .filter(|path| path.extension().is_some_and(|extension| extension == "rs"))
        .filter(|path| !path.ends_with("tests.rs"))
        .collect()
}

/// The shaders look for the record's tag through the whole decal buffer, stale entries too: see
/// `record_carrier` in `recorded_light.wesl`.
#[test]
fn the_records_decal_is_the_only_one_the_game_builds() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let naming: Vec<(PathBuf, usize)> = sources_under(&source)
        .into_iter()
        .filter_map(|path| {
            let text = fs::read_to_string(&path).expect("a source text");
            let names_it = text
                .split(|letter: char| !letter.is_alphanumeric() && letter != '_')
                .any(|word| word == "ClusteredDecal");
            names_it.then(|| (path, text.matches("ClusteredDecal {").count()))
        })
        .collect();

    assert_eq!(naming, [(source.join("home/art/sun_record.rs"), 1)]);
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
    use OpeningLine::{
        CardCannot, Damaged, Loading, NeedsGardens, NeedsMemory, NoRecording, Unread,
    };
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
        (index(IndexError::Unreadable(String::new())), Some(Unread)),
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
        (
            Unused::Unread(ReadError::Length {
                file: "plants-0.r8",
                found: 1,
                expected: 2,
            }),
            Some(Damaged),
        ),
        (
            Unused::Unread(ReadError::Unreadable {
                file: "plants-0.r8",
                reason: String::new(),
            }),
            Some(Unread),
        ),
        (
            Unused::Unread(ReadError::NoThread(String::new())),
            Some(Unread),
        ),
        (Unused::Unread(ReadError::Broke), Some(Unread)),
        (Unused::PlantsToCome, Some(Loading)),
        (Unused::ShaderToCome, Some(Loading)),
        (Unused::UnknownShader, Some(Unread)),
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
            OpeningLine::Unread,
            "Not in use now: the recording could not be read, drawn live instead.",
        ),
        (
            OpeningLine::NeedsGardens,
            "Not in use now: needs Gardens on Ultra.",
        ),
        (
            OpeningLine::NeedsMemory,
            "Not in use now: needs about 4 GB of free graphics memory.",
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

#[test]
fn the_opening_line_is_set_only_when_it_changes() {
    let scratch = Scratch::new("sun-record-line-set-on-change");
    let mut app = recorded_home(&scratch, RecordSources::none());
    let stays_untouched = |app: &mut App| {
        app.world_mut().resource_mut::<OpeningLines>().set(
            SUN_SHADOWS_SETTING,
            "recorded",
            Some("Untouched."),
        );
        app.update();
        assert_eq!(line_now(app), Some("Untouched."));
    };
    stays_untouched(&mut app);

    choose(&mut app, SUN_SHADOWS_SETTING, "on");
    assert_eq!(line_now(&app), None);
    stays_untouched(&mut app);
}

/// The tabs of the Settings screen: Display, Audio, Graphics, Controls, then Game.
const SETTINGS_TAB_COUNT: usize = 5;
const RECORDED_SAYS: &str = "Shows finer shadows of plants and houses in recorded areas and live \
    shadows elsewhere. Needs Gardens on Ultra or Auto with the 16 GB preset, about 4 GB of free \
    graphics memory and a recording made for this city. Unavailable on Mac.";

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
        keep_record_logs_on_this_thread(app);
        add_ui_layout(app);
        app.init_asset::<WorldAsset>();
        app.add_plugins(ButtonPlugin);
        open_the_screen(app);
        app.insert_resource(sources);
    });
    load_theme_fonts(&mut app);
    app.insert_resource(ShadowShader::ReadsTheRecord);
    app.insert_resource(card);
    plant_garden(&mut app, "cypress");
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
fn the_settings_row_logs_its_card_shortage_on_the_calling_thread() {
    let scratch = Scratch::new("sun-record-settings-log");
    let made_up = MadeUp::in_scratch(&scratch);
    let no_room = Card {
        free_bytes: Some(0),
        ..card()
    };
    let logged = logged_by(&scratch, || {
        let _app = resting_on_the_row(&scratch, made_up.sources(), no_room);
    });

    let needed = SPARE_BYTES + u64::from(SIDE * SIDE) * 18;
    let reason = Unused::MemoryShort { needed };
    let warning = format!("Home: recorded shadows unused: {reason}");
    assert_eq!(logged.matches(&warning).count(), 1, "{logged}");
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
    let memory = says("Not in use now: needs about 4 GB of free graphics memory.");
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
