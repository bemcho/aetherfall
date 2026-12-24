//! Whether Home's camera leaves out what stands wholly behind houses and rock (Bevy's occlusion
//! culling): the Game tab's "Skip hidden things" row, stored as `game.gfx_skip_hidden`, On by
//! default. The graphics card does the leaving out, so a card that cannot draws everything. Bevy sees
//! to that by itself, and nothing here knows of it: the log names the choice, not what is left out.
//!
//! What counts as hidden is judged by the game's own test: Bevy's draws much of what is hidden, so
//! `hidden_tiles.wesl` takes its place (`engine_shader.rs`). Bevy's `mesh_preprocess.wesl` calls it
//! under the same name.
//!
//! `gt_*`: none fits: no template crate culls or changes an engine shader.

use std::fmt;

use bevy::{prelude::*, shader::Shader};
use gt_settings::{GameChoice, GameRow, GameRows, Settings, SettingsSystems};

use super::antialiasing::{ChoiceReader, StoredChoice};
use crate::{
    engine_shader::{self, EngineShaderChange, EngineText},
    home::text::HomeText,
};

const ENGINE_PATH: &str = "embedded://bevy_pbr/render/occlusion_culling.wesl";
/// The `occlusion_culling.wesl` of Bevy 0.20.1. With another, check `hidden_tiles.wesl` against it,
/// and its coarsest level against the way the new Bevy writes its depth pyramid.
const ENGINE_SHA256: &str = "296459c7e90f4ed8c72fbce1d8316eba3bc52fa0b9d8aad5fdb253d64cc68489";
const ENGINE_TEST: &str = "fn get_occluder_depth(";
const RENAMED_ENGINE_TEST: &str = "fn get_occluder_depth_of_four(";
const HIDDEN_TILES: &str = include_str!("hidden_tiles.wesl");

/// The choice's key: `game.gfx_skip_hidden` in the settings file.
pub(super) const SKIP_HIDDEN_SETTING: &str = "gfx_skip_hidden";

/// The system that registers the row. The Game tab gives it its place.
#[derive(SystemSet, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) struct RegisterSkipHiddenRow;

/// Whether hidden things are left out, as the player chose.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum SkipHidden {
    #[default]
    On,
    Off,
}

/// A stored `game.gfx_skip_hidden` value that is neither `on` nor `off`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct UnknownSkipHidden(String);

impl fmt::Display for UnknownSkipHidden {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(
            formatter,
            "the Skip hidden things value {:?} is not on or off",
            self.0
        )
    }
}

impl std::error::Error for UnknownSkipHidden {}

impl SkipHidden {
    const ALL: [Self; 2] = [Self::On, Self::Off];

    /// The value the settings file stores.
    fn stored(self) -> &'static str {
        match self {
            Self::On => "on",
            Self::Off => "off",
        }
    }
}

impl StoredChoice for SkipHidden {
    const KEY: &'static str = SKIP_HIDDEN_SETTING;
    type Unknown = UnknownSkipHidden;

    fn from_setting(value: Option<&str>) -> Result<Self, UnknownSkipHidden> {
        let Some(value) = value else {
            return Ok(Self::default());
        };
        Self::ALL
            .into_iter()
            .find(|setting| setting.stored() == value)
            .ok_or_else(|| UnknownSkipHidden(value.to_owned()))
    }
}

/// Bevy's occlusion test, until its text is changed or given up.
#[derive(Resource)]
struct EngineOcclusionTest(Handle<Shader>);

impl EngineShaderChange for EngineOcclusionTest {
    const ENGINE: EngineText = EngineText {
        path: ENGINE_PATH,
        sha256: ENGINE_SHA256,
        game_file: "hidden_tiles.wesl",
        kept: "Skip hidden things keeps Bevy's test",
    };

    fn awaiting(shader: Handle<Shader>) -> Self {
        Self(shader)
    }

    fn shader(&self) -> &Handle<Shader> {
        &self.0
    }

    fn changed(known: &str) -> String {
        let engine = known.replacen(ENGINE_TEST, RENAMED_ENGINE_TEST, 1);
        format!("{engine}\n{HIDDEN_TILES}")
    }

    fn report(_commands: &mut Commands) {
        info!("Skip hidden things: hidden things are looked for in finer tiles");
    }
}

pub(super) fn add(app: &mut App) {
    engine_shader::add::<EngineOcclusionTest>(app);
    app.init_resource::<SkipHidden>()
        // Ahead of the camera's plan in `Update`, so a choice reaches the camera in its frame.
        .add_systems(
            PreUpdate,
            read_the_skip_hidden_setting.after(SettingsSystems::Apply),
        )
        .add_systems(
            Startup,
            register_skip_hidden_row
                .in_set(RegisterSkipHiddenRow)
                .run_if(resource_exists::<GameRows>)
                .run_if(resource_exists::<HomeText>),
        );
}

/// Keeps [`SkipHidden`] at the stored choice, and logs it at the first read and at each change.
fn read_the_skip_hidden_setting(
    settings: Option<Res<Settings>>,
    mut skip_hidden: ResMut<SkipHidden>,
    mut reader: Local<ChoiceReader<SkipHidden>>,
) {
    let chosen = reader.read(settings.as_deref()).unwrap_or_else(|unknown| {
        let default = SkipHidden::default();
        warn!("{unknown}; it counts as {}", default.stored());
        default
    });
    let first_read = skip_hidden.is_added();
    if skip_hidden.set_if_neq(chosen) || first_read {
        info!("Skip hidden things, as chosen: {chosen:?}");
    }
}

fn register_skip_hidden_row(text: Res<HomeText>, mut rows: ResMut<GameRows>) {
    rows.register_game_row(skip_hidden_row(&text))
        .unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
}

/// The Game tab's "Skip hidden things" row: On and Off, On by default.
fn skip_hidden_row(text: &HomeText) -> GameRow {
    let choice = |setting: SkipHidden| GameChoice {
        value: setting.stored().to_owned(),
        label: text
            .line(&format!("skip_hidden.{}", setting.stored()))
            .to_owned(),
    };
    GameRow {
        key: SKIP_HIDDEN_SETTING.to_owned(),
        label: text.line("skip_hidden.label").to_owned(),
        choices: SkipHidden::ALL.map(choice).to_vec(),
        default: SkipHidden::default().stored().to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::{schedule::SingleThreadedExecutor, system::RunSystemOnce};
    use gt_settings::SetGameValue;
    use sha2::{Digest, Sha256};
    use wesl::{
        CompileOptions,
        resolver::VirtualResolver,
        syntax::{ModulePath, PathOrigin},
    };

    use super::*;
    use crate::{
        engine_shader::{
            EngineShaderError, changed_text, put_the_change_in_place,
            testing::{self, run_until},
        },
        home::live_home_app,
        tests::{Scratch, logged_by},
    };

    #[test]
    fn the_stored_values_name_on_and_off_and_a_missing_one_is_on() {
        let table = [
            (None, Ok(SkipHidden::On)),
            (Some("on"), Ok(SkipHidden::On)),
            (Some("off"), Ok(SkipHidden::Off)),
            (Some("maybe"), Err(UnknownSkipHidden("maybe".to_owned()))),
        ];
        for (stored, expected) in table {
            assert_eq!(SkipHidden::from_setting(stored), expected, "{stored:?}");
        }
    }

    /// Live Home with `settings` in its file, logging its choice on the test's own thread, where
    /// `logged_by` listens.
    fn live_home_logging_here(scratch: &Scratch, settings: &str) -> App {
        std::fs::write(scratch.0.join("settings.txt"), settings).expect("a settings file");
        live_home_app(scratch, |app| {
            app.edit_schedule(PreUpdate, |schedule| {
                schedule.set_executor(SingleThreadedExecutor::new());
            });
        })
    }

    fn choose(app: &mut App, value: &str) {
        app.world_mut().write_message(SetGameValue {
            key: SKIP_HIDDEN_SETTING.to_owned(),
            value: value.to_owned(),
        });
        app.update();
    }

    #[test]
    fn an_unknown_value_counts_as_on_and_is_warned_of_once() {
        let scratch = Scratch::new("skip-hidden-unknown");
        let mut chosen = None;

        let log = logged_by(&scratch, || {
            let line = format!("game.{SKIP_HIDDEN_SETTING} = maybe\n");
            let mut app = live_home_logging_here(&scratch, &line);
            app.update();
            app.update();
            chosen = Some(*app.world().resource::<SkipHidden>());
        });

        let warning = "is not on or off; it counts as on";
        assert_eq!(log.matches(warning).count(), 1, "{log}");
        assert_eq!(chosen, Some(SkipHidden::On));
    }

    #[test]
    fn the_choice_is_logged_at_the_first_read_and_at_each_change() {
        let scratch = Scratch::new("skip-hidden-log");

        let log = logged_by(&scratch, || {
            let mut app = live_home_logging_here(&scratch, "");
            app.update();
            choose(&mut app, "off");
            app.update();
            choose(&mut app, "on");
            app.update();
        });

        let on = log.matches("Skip hidden things, as chosen: On").count();
        let off = log.matches("Skip hidden things, as chosen: Off").count();
        assert_eq!((on, off), (2, 1), "{log}");
    }

    fn engine_test(world: &World) -> Result<String, String> {
        testing::engine_text(world, ENGINE_PATH)
    }

    #[test]
    fn bevys_own_test_gives_way_from_the_first_frame_it_is_there() {
        let mut app = testing::engine_app(add);

        let culling = run_until(&mut app, engine_test);

        assert!(
            culling.ends_with(HIDDEN_TILES),
            "a new Bevy: check hidden_tiles.wesl against its occlusion_culling.wesl"
        );
        assert_eq!(culling.matches(ENGINE_TEST).count(), 1);
        assert_eq!(culling.matches(RENAMED_ENGINE_TEST).count(), 1);
        assert!(!app.world().contains_resource::<EngineOcclusionTest>());
    }

    /// The texts of Bevy 0.20.1 that `hidden_tiles.wesl` relies on and does not change: which pixels
    /// a tile counts and which levels are whole, and what the test is called with.
    const RELIED_ON: [(&str, &str); 2] = [
        (
            "embedded://bevy_core_pipeline/mip_generation/experimental/downsample_depth.wesl",
            "b6af6beaee45da0968df79aac22b72588c77cdcdd52c558af81ed89e8c009f34",
        ),
        (
            "embedded://bevy_pbr/render/mesh_preprocess.wesl",
            "aeeed30d74bbc88f1037113b6385ab8002c15245a9a2a1b2157d370e01dd26ea",
        ),
    ];

    #[test]
    fn what_the_test_relies_on_in_bevy_is_as_it_was() {
        let mut app = testing::engine_app(add);
        for (path, sha256) in RELIED_ON {
            let _kept: Handle<Shader> = app.world().resource::<AssetServer>().load(path);

            let text = run_until(&mut app, |world| testing::engine_text(world, path));

            assert_eq!(
                format!("{:x}", Sha256::digest(text)),
                sha256,
                "a new Bevy: check hidden_tiles.wesl against its {path}"
            );
        }
    }

    #[test]
    fn a_text_we_do_not_know_is_refused_with_its_checksum() {
        let unknown = "fn get_occluder_depth() {}";
        let sha256 = format!("{:x}", Sha256::digest(unknown));

        let error = changed_text::<EngineOcclusionTest>(unknown).unwrap_err();

        assert!(error.to_string().contains(&sha256), "{error}");
        assert!(error.to_string().contains(ENGINE_PATH), "{error}");
        let engine = EngineOcclusionTest::ENGINE;
        assert_eq!(error, EngineShaderError::UnknownText { engine, sha256 });
    }

    #[test]
    fn a_text_we_do_not_know_stays_as_it_is() {
        let mut world = World::new();
        let mut shaders = Assets::<Shader>::default();
        let unknown = shaders.add(Shader::from_wesl("const NEW: u32 = 1u;", ENGINE_PATH));
        world.insert_resource(shaders);
        world.insert_resource(EngineOcclusionTest(unknown.clone()));

        let put_in_place = put_the_change_in_place::<EngineOcclusionTest>;
        world.run_system_once(put_in_place).unwrap();

        let shader = world.resource::<Assets<Shader>>().get(&unknown).unwrap();
        assert_eq!(shader.source.as_str(), "const NEW: u32 = 1u;");
        assert!(!world.contains_resource::<EngineOcclusionTest>());
    }

    /// Calls the test as `mesh_preprocess.wesl` does.
    const CALLER: &str = "
@group(0) @binding(0) var pyramid: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> occluder: f32;

@compute @workgroup_size(1)
fn call_the_test() {
    let aabb = vec4<f32>(0.25, 0.25, 0.5, 0.5);
    let aabb_pixel_size = get_aabb_size_in_pixels(aabb, pyramid);
    occluder = get_occluder_depth(aabb, aabb_pixel_size, pyramid);
}
";

    /// `shader`, which imports nothing, built by WESL and checked by naga.
    fn built(shader: &str) -> Result<String, String> {
        let root = ModulePath::new(PathOrigin::Absolute, vec!["culling".into()]);
        let mut modules = VirtualResolver::new();
        modules.add_module(root.clone(), shader.into());
        let options = CompileOptions {
            imports: true,
            condcomp: true,
            visibility: false,
            ..Default::default()
        };
        let wgsl = wesl::compile(&root, &options, &modules)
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

    /// It proves that the changed text builds, not what the graphics card then leaves out.
    #[test]
    fn the_changed_text_builds_with_the_games_test_in_it() {
        let mut app = testing::engine_app(add);
        let culling = run_until(&mut app, engine_test);

        let wgsl = built(&format!("{culling}\n{CALLER}")).unwrap_or_else(|error| panic!("{error}"));

        assert!(wgsl.contains("occluder_level"), "{wgsl}");
    }

    /// The choice of tiles of `hidden_tiles.wesl` in Rust.
    /// `the_shader_chooses_the_tiles_as_the_mirror_does` holds it to the shader.
    mod mirror {
        use bevy::prelude::*;

        pub(super) const FINER_BY: i32 = 2;
        pub(super) const COARSEST_LEVEL: i32 = 5;
        pub(super) const MOST_TILES: i32 = 400;

        /// The tiles of one level, from `first` to `last`, both read.
        pub(super) struct Tiles {
            pub(super) level: u32,
            pub(super) first: IVec2,
            pub(super) last: IVec2,
        }

        /// Bevy's pyramid for a picture: each side rounded down to a power of two.
        pub(super) fn pyramid_of(picture: UVec2) -> UVec2 {
            UVec2::new(1 << picture.x.ilog2(), 1 << picture.y.ilog2())
        }

        pub(super) fn level_size(pyramid: UVec2, level: u32) -> UVec2 {
            UVec2::new(pyramid.x >> level, pyramid.y >> level).max(UVec2::ONE)
        }

        pub(super) fn occluder_level(aabb_pixel_size: Vec2, levels: i32) -> i32 {
            let longer_side = aabb_pixel_size.x.max(aabb_pixel_size.y).max(1.0);
            let asked_for = longer_side.log2().ceil() as i32;
            (asked_for - FINER_BY).clamp(0, COARSEST_LEVEL.min(levels - 1))
        }

        fn occluder_tile(uv: Vec2, size: IVec2) -> IVec2 {
            (uv * size.as_vec2())
                .floor()
                .as_ivec2()
                .clamp(IVec2::ZERO, size - 1)
        }

        /// The tiles read for the box `aabb`, its corners in UV, or `None` for a box that counts
        /// as visible unread.
        pub(super) fn tiles_read(aabb: Rect, pyramid: UVec2) -> Option<Tiles> {
            let levels = pyramid.max_element().ilog2() as i32 + 1;
            let level = occluder_level(aabb.size() * pyramid.as_vec2(), levels) as u32;
            let size = level_size(pyramid, level).as_ivec2();
            let first = occluder_tile(aabb.min, size);
            let last = occluder_tile(aabb.max, size);
            let count = last - first + 1;
            (count.x * count.y <= MOST_TILES).then_some(Tiles { level, first, last })
        }
    }

    /// What `mirror` repeats of the shader, as it was when the mirror was written.
    const MIRRORED_STEPS: [&str; 3] = [
        r"fn occluder_level(aabb_pixel_size: vec2<f32>, levels: i32) -> i32 {
    let longer_side = max(max(aabb_pixel_size.x, aabb_pixel_size.y), 1.0);
    let asked_for = i32(ceil(log2(longer_side)));
    return clamp(asked_for - FINER_BY, 0, min(COARSEST_LEVEL, levels - 1));
}",
        r"fn occluder_tile(uv: vec2<f32>, size: vec2<i32>) -> vec2<i32> {
    return clamp(vec2<i32>(floor(uv * vec2<f32>(size))), vec2<i32>(0), size - 1);
}",
        r"    let level = occluder_level(aabb_pixel_size, i32(textureNumLevels(depth_pyramid)));
    let size = vec2<i32>(textureDimensions(depth_pyramid, level));
    let first = occluder_tile(aabb.xy, size);
    let last = occluder_tile(aabb.zw, size);
    let count = last - first + 1;
    if count.x * count.y > MOST_TILES {
        return 0.0;
    }
    var farthest = 1.0;
    for (var y = first.y; y <= last.y; y += 1) {
        for (var x = first.x; x <= last.x; x += 1) {
            farthest = min(farthest, textureLoad(depth_pyramid, vec2<i32>(x, y), level).x);
        }
    }
    return farthest;",
    ];

    #[test]
    fn the_shader_chooses_the_tiles_as_the_mirror_does() {
        for (name, value) in [
            ("FINER_BY", mirror::FINER_BY),
            ("COARSEST_LEVEL", mirror::COARSEST_LEVEL),
            ("MOST_TILES", mirror::MOST_TILES),
        ] {
            let declared = format!("const {name}: i32 = {value};");
            assert!(HIDDEN_TILES.contains(&declared), "{declared}");
        }
        for step in MIRRORED_STEPS {
            assert!(HIDDEN_TILES.contains(step), "the shader changed:\n{step}");
        }
    }

    #[test]
    fn the_level_is_two_finer_than_the_box_asks_for_within_what_is_there() {
        for (longer_side, levels, level) in [
            (0.5, 13, 0),
            (4.0, 13, 0),
            (5.0, 13, 1),
            (64.0, 13, 4),
            (65.0, 13, 5),
            (4096.0, 13, 5),
            (4096.0, 3, 2),
        ] {
            let chosen = mirror::occluder_level(Vec2::new(longer_side, 1.0), levels);
            assert_eq!(chosen, level, "{longer_side} of {levels} levels");
        }
    }

    /// The owner's picture, and others on both sides of the width where Bevy's pyramid breaks.
    const PICTURES: [UVec2; 6] = [
        UVec2::new(2560, 1440),
        UVec2::new(3840, 2160),
        UVec2::new(5120, 2880),
        UVec2::new(4095, 2160),
        UVec2::new(4096, 2160),
        UVec2::new(1921, 1083),
    ];

    /// The middle and the four edges, as shares of the room a box leaves free in the picture.
    const PLACES: [Vec2; 5] = [
        Vec2::new(0.5, 0.5),
        Vec2::new(0.0, 0.5),
        Vec2::new(1.0, 0.5),
        Vec2::new(0.5, 0.0),
        Vec2::new(0.5, 1.0),
    ];

    /// Lengths from 1 pixel to `longest`: the powers of two, their neighbours and `longest`.
    fn lengths_up_to(longest: u32) -> impl Iterator<Item = u32> {
        (0..=longest.ilog2())
            .flat_map(|power| {
                let length = 1_u32 << power;
                [length - 1, length, length + 1]
            })
            .chain([longest])
            .filter(move |length| (1..=longest).contains(length))
    }

    /// Square, flat and thin boxes of every length, in picture pixels, kept within the picture.
    fn boxes_in(picture: UVec2) -> impl Iterator<Item = UVec2> {
        lengths_up_to(picture.max_element()).flat_map(move |length| {
            [(length, length), (length, 1), (1, length)]
                .map(|(width, height)| UVec2::new(width, height).min(picture))
        })
    }

    /// The box of `pixels` at `place`, in UV.
    fn standing_at(place: Vec2, pixels: UVec2, picture: UVec2) -> Rect {
        let min = place * (picture - pixels).as_vec2();
        let max = min + pixels.as_vec2();
        Rect::from_corners(min / picture.as_vec2(), max / picture.as_vec2())
    }

    /// Bevy 0.20.1's `downsample_depth.wesl`: its first pass writes levels 0 to 5 in full, and its
    /// second runs once and reads only 64x64 texels of level 5.
    fn bevy_writes_all_of(level: u32, pyramid: UVec2) -> bool {
        level <= 5 || (level <= 11 && mirror::level_size(pyramid, 5).max_element() <= 64)
    }

    /// The tiles read for `aabb` hold all of it that is in the picture, in a level that is whole.
    fn assert_read_whole(aabb: Rect, picture: UVec2) {
        let pyramid = mirror::pyramid_of(picture);
        let Some(tiles) = mirror::tiles_read(aabb, pyramid) else {
            return;
        };
        let seen = format!("{aabb:?} of {picture}, level {}", tiles.level);
        assert!(bevy_writes_all_of(tiles.level, pyramid), "{seen}");
        let size = mirror::level_size(pyramid, tiles.level).as_vec2();
        let inside = aabb.intersect(Rect::new(0.0, 0.0, 1.0, 1.0));
        let from = tiles.first.as_vec2() / size;
        let to = (tiles.last + 1).as_vec2() / size;
        assert!(from.cmple(inside.min).all(), "{seen}: from {from}");
        assert!(to.cmpge(inside.max).all(), "{seen}: to {to}");
    }

    #[test]
    fn the_tiles_hold_the_whole_box_in_levels_that_bevy_writes_completely() {
        for picture in PICTURES {
            for pixels in boxes_in(picture) {
                for place in PLACES {
                    assert_read_whole(standing_at(place, pixels, picture), picture);
                }
            }
        }
    }

    #[test]
    fn a_box_partly_outside_the_picture_is_held_where_it_is_inside() {
        for picture in PICTURES {
            for pixels in boxes_in(picture) {
                for place in PLACES {
                    let inside = standing_at(place, pixels, picture);
                    let over_the_edge = (place - 0.5) * inside.size();
                    let aabb =
                        Rect::from_corners(inside.min + over_the_edge, inside.max + over_the_edge);
                    assert_read_whole(aabb, picture);
                }
            }
        }
    }

    #[test]
    fn a_box_up_to_a_tenth_of_the_picture_is_always_read() {
        for picture in PICTURES {
            let tenth = picture / 10;
            for pixels in boxes_in(picture).map(|pixels| pixels.min(tenth)) {
                for place in PLACES {
                    let aabb = standing_at(place, pixels, picture);
                    let tiles = mirror::tiles_read(aabb, mirror::pyramid_of(picture));
                    assert!(tiles.is_some(), "{pixels} of {picture}");
                }
            }
        }
    }

    /// Twenty rows of tiles in the coarsest level, and `columns` of them.
    fn coarse_tiles(columns: u32, pyramid: UVec2) -> Rect {
        let size = mirror::level_size(pyramid, mirror::COARSEST_LEVEL as u32).as_vec2();
        let last = Vec2::new(columns as f32, 20.0) - 0.5;
        Rect::from_corners(Vec2::splat(0.5) / size, last / size)
    }

    #[test]
    fn four_hundred_tiles_are_read_and_a_column_more_is_not() {
        let pyramid = mirror::pyramid_of(UVec2::new(5120, 2880));

        assert!(mirror::tiles_read(coarse_tiles(20, pyramid), pyramid).is_some());
        assert!(mirror::tiles_read(coarse_tiles(21, pyramid), pyramid).is_none());
    }

    #[test]
    fn a_box_that_touches_too_many_tiles_counts_as_visible() {
        for picture in PICTURES {
            let whole = Rect::new(0.0, 0.0, 1.0, 1.0);

            let tiles = mirror::tiles_read(whole, mirror::pyramid_of(picture));

            assert!(tiles.is_none(), "{picture}");
        }
    }
}
