//! The shade of drifting clouds over the city at Clouds Ultra (owner, 23/12/2026). `spells.rs` says
//! which weather a day has; this gives live Home's sun a tiled pattern that dims it under the clouds.
//!
//! - **Only the direct sun.** The fill light stays the fair hour's, in the shade too. Raised to keep a
//!   covered city bright it washed out every roof and tree (pictures of 23/12/2026).
//! - **The same clouds grow** from half to wide: one number lifts the threshold of the pattern.
//! - **The wind** is the cloud sea's ([`SeaMotion`]), which Pause, Settings and Reduce Motion hold.
//! - **By night** no shade drifts. The moon is dimmed evenly ([`Moonlight`]).
//! - **Cost.** The clouds' heights are computed once. The picture is written anew only while the
//!   weather or the evening changes, and a sunny day has none.

use std::fmt;

use bevy::{
    asset::RenderAssetUsages,
    ecs::system::SystemParam,
    image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor},
    light::DirectionalLightTexture,
    math::{DVec2, DVec3},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};

use gt_settings::{GameChoice, GameRow, GameRows, RowConditions, Settings, SettingsSystems};

use super::{CLOUDS_SETTING, CloudQuality, sea::SeaMotion, smoothstep, spells::CityClouds};
use crate::{
    AppState,
    home::{
        HomeMode, TableLight,
        art::storm::{SeaDrawn, Storm},
        driver::HomeGame,
        game_tab::GameTabRow,
        light::{Moonlight, daylight_fraction},
        preview_light::PreviewSun,
        row_conditions::RowNeed,
        text::HomeText,
    },
};

/// Half the side of the pattern's tile across the sun's rays, in metres: as Bevy scales a sun's pattern.
/// On the ground the tile is longer the way the sun shines.
const HALF_TILE_M: f32 = 900.0;
/// The pattern's texels a side: one is 7 m, less than the soft edge of a cloud.
const TILE_PX: u32 = 256;
/// The heights between which a cloud's edge goes from clear to thick.
const EDGE: [f32; 2] = [-0.22, 0.24];

/// How the clouds of one width look.
#[derive(Clone, Copy, Debug)]
struct Clouds {
    /// How far the threshold of the pattern lies below that of the half clouds.
    wider: f32,
    /// The share of the sun that the thickest cloud takes.
    takes: f32,
    /// The share of the ground that they shade, which follows from `wider`.
    shaded: f32,
}

/// Chosen on pictures (DF-orc-1 for the owner, 23/12/2026). Wide ones stand over the city a third of
/// the time and leave more of the sun, so that it is not gloomy. For a city of 450 m radius, and over
/// the whole drift, three times in four a sunlit patch is left under them.
const HALF: Clouds = Clouds {
    wider: 0.0,
    takes: 0.85,
    shaded: 0.5,
};
const WIDE: Clouds = Clouds {
    wider: 0.25,
    takes: 0.75,
    shaded: 0.8,
};

impl Clouds {
    /// The clouds that have grown by `width` from half (0) to wide (1).
    fn grown(width: f32) -> Self {
        let between = |half: f32, wide: f32| half + (wide - half) * width;
        Self {
            wider: between(HALF.wider, WIDE.wider),
            takes: between(HALF.takes, WIDE.takes),
            shaded: between(HALF.shaded, WIDE.shaded),
        }
    }
}

/// The share of the moon's light that `clouds` leave at an hour of `daylight` (0 at night to 1 by
/// day).
fn moonlight_under(clouds: CityClouds, daylight: f32) -> Moonlight {
    let Clouds { takes, shaded, .. } = Clouds::grown(clouds.width);
    Moonlight(1.0 - takes * shaded * clouds.strength * (1.0 - daylight))
}

/// The pattern at one moment, in the steps its picture can show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Shade {
    strength: u8,
    width: u8,
}

impl Shade {
    /// The drifting shade of `clouds`, or `None` where there is none to see.
    fn of(clouds: CityClouds, daylight: f32) -> Option<Self> {
        let step = |share: f32| (share * f32::from(u8::MAX)).round() as u8;
        let strength = step(clouds.strength * daylight);
        (strength > 0).then_some(Self {
            strength,
            width: step(clouds.width),
        })
    }
}

/// The clouds' heights over the tile, from which every shade is cut.
struct CloudHeights(Vec<f32>);

impl CloudHeights {
    fn compute() -> Self {
        let place =
            |texel: u32| UVec2::new(texel % TILE_PX, texel / TILE_PX).as_vec2() / TILE_PX as f32;
        Self((0..TILE_PX * TILE_PX).map(place).map(height).collect())
    }

    /// What the clouds let through, a byte a texel: 255 in a gap.
    fn let_through(&self, shade: Shade) -> Vec<u8> {
        let share = |step: u8| f32::from(step) / f32::from(u8::MAX);
        let clouds = Clouds::grown(share(shade.width));
        let depth = clouds.takes * share(shade.strength);
        self.0
            .iter()
            .map(|height| {
                let cloud = smoothstep(EDGE[0], EDGE[1], height + clouds.wider);
                ((1.0 - depth * cloud) * 255.0).round() as u8
            })
            .collect()
    }

    fn picture(&self, shade: Shade) -> Image {
        let mut picture = Image::new(
            Extent3d {
                width: TILE_PX,
                height: TILE_PX,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            self.let_through(shade),
            TextureFormat::R8Unorm,
            RenderAssetUsages::RENDER_WORLD,
        );
        picture.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
            address_mode_u: ImageAddressMode::Repeat,
            address_mode_v: ImageAddressMode::Repeat,
            ..ImageSamplerDescriptor::linear()
        });
        picture
    }
}

/// The picture a sun wears, what it shows, and how the sun stood without it.
#[derive(Component)]
struct WornShade {
    shows: Shade,
    picture: Handle<Image>,
    unmoved: Transform,
}

/// Puts `shade` on a sun that wears `worn`, or takes it off and puts the sun back in its `place`. The
/// picture is made anew only for a shade of another strength or width.
fn dress(
    sun: &mut EntityCommands,
    worn: Option<&mut WornShade>,
    place: &mut Mut<Transform>,
    shade: Option<Shade>,
    heights: &mut Option<CloudHeights>,
    images: &mut Assets<Image>,
) {
    let mut paint = |shade| {
        heights
            .get_or_insert_with(CloudHeights::compute)
            .picture(shade)
    };
    match (worn, shade) {
        (None, None) => {}
        (Some(worn), None) => {
            place.translation = worn.unmoved.translation;
            place.scale = worn.unmoved.scale;
            sun.remove::<(WornShade, DirectionalLightTexture)>();
        }
        (Some(worn), Some(shade)) if worn.shows == shade => {}
        (Some(worn), Some(shade)) => {
            worn.shows = shade;
            images
                .insert(&worn.picture, paint(shade))
                .expect("a picture that the sun holds is still there");
        }
        (None, Some(shows)) => {
            let picture = images.add(paint(shows));
            sun.insert((
                DirectionalLightTexture {
                    image: picture.clone(),
                    tiled: true,
                },
                WornShade {
                    shows,
                    picture,
                    unmoved: **place,
                },
            ));
        }
    }
}

/// Moves a sun so that its pattern lies `drift_m` to the east and south. A sun lights everything alike
/// from any place, so nothing else changes. Bevy repeats the pattern along the sun's own right and up,
/// so only a whole tile along these can be left out unseen.
fn drift(sun: &mut Transform, drift_m: DVec2) {
    let drift_m = DVec3::new(drift_m.x, 0.0, drift_m.y);
    let on_the_tile = |way: Dir3| {
        let along_m = drift_m.dot(way.as_dvec3());
        way * along_m.rem_euclid(2.0 * f64::from(HALF_TILE_M)) as f32
    };
    sun.translation = on_the_tile(sun.right()) + on_the_tile(sun.up());
    sun.scale = Vec3::splat(HALF_TILE_M);
}

// ---- The clouds over live Home -----------------------------------------------------------------

/// What decides which clouds stand over the city.
#[derive(SystemParam)]
struct CityWeather<'w> {
    game: Option<Res<'w, HomeGame>>,
    mode: Option<Res<'w, HomeMode>>,
    sea: Res<'w, SeaDrawn>,
    storm: Res<'w, Storm>,
    row: Res<'w, CityCloudsRow>,
}

impl CityWeather<'_> {
    /// None in the preview, without the cloud sea and with the row Off. The storm, whose own clouds
    /// darken everything, takes them away as it comes.
    fn clouds(&self) -> CityClouds {
        let is_live = self.mode.as_deref() != Some(&HomeMode::Preview);
        let game = self
            .game
            .as_ref()
            .filter(|_| is_live && self.sea.0 && *self.row == CityCloudsRow::On);
        let Some(game) = game else {
            return CityClouds::NONE;
        };
        let clouds = CityClouds::at(game.sim.ledger().age_seed, game.sim.tick());
        CityClouds {
            strength: clouds.strength * (1.0 - self.storm.share()),
            ..clouds
        }
    }
}

fn daylight_of(light: Option<Res<TableLight>>) -> f32 {
    light.map_or(1.0, |light| daylight_fraction(light.daylight_pm))
}

fn follow_the_weather(
    weather: CityWeather,
    light: Option<Res<TableLight>>,
    mut clouds: ResMut<CityClouds>,
    mut moonlight: ResMut<Moonlight>,
) {
    clouds.set_if_neq(weather.clouds());
    moonlight.set_if_neq(moonlight_under(*clouds, daylight_of(light)));
}

fn shade_the_city(
    mut commands: Commands,
    clouds: Res<CityClouds>,
    light: Option<Res<TableLight>>,
    motion: Res<SeaMotion>,
    mut heights: Local<Option<CloudHeights>>,
    mut images: ResMut<Assets<Image>>,
    mut suns: Query<(Entity, &mut Transform, Option<&mut WornShade>), With<PreviewSun>>,
) {
    let shade = Shade::of(*clouds, daylight_of(light));
    for (sun, mut place, worn) in &mut suns {
        let worn = worn.map(Mut::into_inner);
        dress(
            &mut commands.entity(sun),
            worn,
            &mut place,
            shade,
            &mut heights,
            &mut images,
        );
        if shade.is_some() {
            drift(&mut place, motion.drift_m);
        }
    }
}

pub(super) fn add(app: &mut App) {
    app.init_resource::<CityClouds>()
        .init_resource::<Moonlight>()
        .init_resource::<CityCloudsRow>()
        .add_systems(
            PreUpdate,
            read_the_city_clouds_setting.after(SettingsSystems::Apply),
        )
        .add_systems(
            Startup,
            register_the_row
                .in_set(GameTabRow::CityClouds)
                .run_if(resource_exists::<GameRows>)
                .run_if(resource_exists::<HomeText>),
        )
        .add_systems(
            PostUpdate,
            (
                follow_the_weather,
                shade_the_city.run_if(resource_exists::<Assets<Image>>),
            )
                .chain()
                .before(TransformSystems::Propagate)
                .run_if(in_state(AppState::Home)),
        );
}

// ---- The row -----------------------------------------------------------------------------------

/// The choice's key: `game.gfx_city_clouds` in the settings file.
const CITY_CLOUDS_SETTING: &str = "gfx_city_clouds";

const CITY_CLOUDS_NEED_THE_SEA: RowNeed = RowNeed {
    row: CITY_CLOUDS_SETTING,
    other_row: CLOUDS_SETTING,
    other_value: CloudQuality::Ultra.word(),
    reason_key: "city_clouds.needs_ultra",
};

/// The Game tab's "Clouds over the city" row, as the player chose.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
enum CityCloudsRow {
    #[default]
    On,
    Off,
}

/// A stored `game.gfx_city_clouds` value that is neither `on` nor `off`.
#[derive(Debug, PartialEq, Eq)]
struct UnknownCityClouds(String);

impl fmt::Display for UnknownCityClouds {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(
            formatter,
            "the Clouds over the city value {:?} is not on or off",
            self.0
        )
    }
}

impl std::error::Error for UnknownCityClouds {}

impl CityCloudsRow {
    const ALL: [Self; 2] = [Self::On, Self::Off];

    /// The value the settings file stores.
    fn stored(self) -> &'static str {
        match self {
            Self::On => "on",
            Self::Off => "off",
        }
    }

    /// The setting a stored value names; a missing one is the default.
    fn from_stored(value: Option<&str>) -> Result<Self, UnknownCityClouds> {
        let Some(value) = value else {
            return Ok(Self::default());
        };
        Self::ALL
            .into_iter()
            .find(|setting| setting.stored() == value)
            .ok_or_else(|| UnknownCityClouds(value.to_owned()))
    }
}

/// Keeps [`CityCloudsRow`] at the stored choice. An unknown value counts as the default and is warned
/// of once.
fn read_the_city_clouds_setting(
    settings: Option<Res<Settings>>,
    mut row: ResMut<CityCloudsRow>,
    mut has_warned: Local<bool>,
) {
    let stored = settings
        .as_deref()
        .and_then(|settings| settings.game_value(CITY_CLOUDS_SETTING));
    let chosen = CityCloudsRow::from_stored(stored).unwrap_or_else(|unknown| {
        let default = CityCloudsRow::default();
        if !std::mem::replace(&mut *has_warned, true) {
            warn!("{unknown}; it counts as {}", default.stored());
        }
        default
    });
    row.set_if_neq(chosen);
}

fn register_the_row(
    text: Res<HomeText>,
    mut rows: ResMut<GameRows>,
    mut conditions: ResMut<RowConditions>,
) {
    rows.register_game_row(city_clouds_row(&text))
        .unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
    CITY_CLOUDS_NEED_THE_SEA.register(&text, &mut conditions);
}

fn city_clouds_row(text: &HomeText) -> GameRow {
    let choice = |setting: CityCloudsRow| GameChoice {
        value: setting.stored().to_owned(),
        label: text
            .line(&format!("city_clouds.{}", setting.stored()))
            .to_owned(),
    };
    GameRow {
        key: CITY_CLOUDS_SETTING.to_owned(),
        label: text.line("city_clouds.label").to_owned(),
        choices: CityCloudsRow::ALL.map(choice).to_vec(),
        default: CityCloudsRow::default().stored().to_owned(),
    }
}

// ---- The clouds' shape -------------------------------------------------------------------------

/// How high the clouds stand at a place of the tile (0 to 1), about -0.9 to 0.9.
fn height(place: Vec2) -> f32 {
    // Bent a little, so that no cloud shows the lattice it comes from.
    let bend = Vec2::new(tiled_noise(place, 5, 11), tiled_noise(place, 5, 12));
    let place = (place + 0.05 * bend).rem_euclid(Vec2::ONE);
    [(1.0, 4), (0.5, 8), (0.28, 16), (0.15, 32)]
        .into_iter()
        .zip(1..)
        .map(|((share, cells), seed)| share * tiled_noise(place, cells, seed))
        .sum()
}

/// Gradient noise of `cells` lattice cells a side, about -0.7 to 0.7, which meets itself at the tile's
/// edges.
fn tiled_noise(place: Vec2, cells: u32, seed: u32) -> f32 {
    let scaled = place * cells as f32;
    let cell = scaled.floor();
    let way = scaled - cell;
    let eased = way * way * way * (way * (way * 6.0 - 15.0) + 10.0);
    let corner = |x: u32, y: u32| {
        let (column, row) = ((cell.x as u32 + x) % cells, (cell.y as u32 + y) % cells);
        slope(column + 57 * row + 1_013 * seed).dot(way - Vec2::new(x as f32, y as f32))
    };
    let near = corner(0, 0) + (corner(1, 0) - corner(0, 0)) * eased.x;
    let far = corner(0, 1) + (corner(1, 1) - corner(0, 1)) * eased.x;
    near + (far - near) * eased.y
}

/// A direction by chance, the same for the same corner.
fn slope(corner: u32) -> Vec2 {
    let mixed = corner.wrapping_mul(0x9E37_79B1);
    let mixed = (mixed ^ (mixed >> 15)).wrapping_mul(0x85EB_CA77);
    let turn = ((mixed ^ (mixed >> 13)) & 0xFFFF) as f32 / 65_536.0;
    Vec2::from_angle(turn * std::f32::consts::TAU)
}

#[cfg(test)]
mod tests {
    use af_home::{data::HomeData, sim::HomeSetup, testkit};
    use bevy::ecs::system::RunSystemOnce;

    use super::*;
    use crate::{
        home::{
            game_tab::fixtures::open_the_tab_with,
            live_home_app,
            row_conditions::fixtures::{choice_value, row_holding, row_is_grey, row_shows},
            tests::add_headless_visibility,
        },
        tests::Scratch,
    };

    const LABEL: &str = "Clouds over the city";
    const NOON: f32 = 1.0;
    const NIGHT: f32 = 0.0;
    const HALF_DAY: CityClouds = CityClouds {
        strength: 1.0,
        width: 0.0,
    };
    const WIDE_DAY: CityClouds = CityClouds {
        strength: 1.0,
        width: 1.0,
    };

    fn heights() -> CloudHeights {
        CloudHeights::compute()
    }

    fn let_through(clouds: CityClouds) -> Vec<u8> {
        heights().let_through(Shade::of(clouds, NOON).expect("a shade by day"))
    }

    /// The share of the ground that the clouds shade, a thin edge for as much as it takes.
    fn shaded(clouds: CityClouds) -> f32 {
        let texels = let_through(clouds);
        let takes = Clouds::grown(clouds.width).takes;
        let taken = |light: &u8| (1.0 - f32::from(*light) / 255.0) / takes;
        texels.iter().map(taken).sum::<f32>() / texels.len() as f32
    }

    #[test]
    fn half_clouds_shade_half_the_ground_and_wide_ones_most_of_it() {
        for (day, clouds) in [(HALF_DAY, HALF), (WIDE_DAY, WIDE)] {
            let shaded = shaded(day);
            let step = (shaded - clouds.shaded).abs();
            assert!(step < 0.02, "{day:?} shades {shaded}");
        }
    }

    #[test]
    fn wide_clouds_are_the_half_ones_grown() {
        let is_shaded = |light: &u8| *light < 255;
        let (half, wide) = (let_through(HALF_DAY), let_through(WIDE_DAY));
        for (half, wide) in half.iter().zip(&wide) {
            assert!(is_shaded(wide) || !is_shaded(half));
        }
    }

    #[test]
    fn a_gap_has_the_whole_sun_and_the_thickest_cloud_leaves_a_share() {
        for (day, clouds) in [(HALF_DAY, HALF), (WIDE_DAY, WIDE)] {
            let texels = let_through(day);
            assert_eq!(texels.iter().max(), Some(&255));
            let darkest = f32::from(*texels.iter().min().unwrap()) / 255.0;
            assert!((darkest - (1.0 - clouds.takes)).abs() < 0.01, "{darkest}");
        }
    }

    #[test]
    fn the_pattern_meets_itself_at_the_tiles_edges() {
        const JUST_INSIDE: f32 = 1.0 - 1.0e-4;
        for step in 0..64 {
            let along = step as f32 / 64.0;
            for (one, other) in [
                (Vec2::new(0.0, along), Vec2::new(JUST_INSIDE, along)),
                (Vec2::new(along, 0.0), Vec2::new(along, JUST_INSIDE)),
            ] {
                let step = (height(one) - height(other)).abs();
                assert!(step < 0.02, "{one} and {other}: {step}");
            }
        }
    }

    #[test]
    fn a_sunny_day_and_the_night_have_no_drifting_shade() {
        assert_eq!(Shade::of(CityClouds::NONE, NOON), None);
        assert_eq!(Shade::of(WIDE_DAY, NIGHT), None);
    }

    /// An app whose one sun stands under `clouds` by day.
    fn sun_under(clouds: CityClouds) -> (App, Entity) {
        let mut app = App::new();
        app.init_resource::<Assets<Image>>()
            .insert_resource(clouds)
            .insert_resource(SeaMotion {
                drift_m: DVec2::new(-10.0, 2_000.0),
                ..default()
            })
            .add_systems(Update, shade_the_city);
        let sun = app.world_mut().spawn((PreviewSun, Transform::default()));
        let sun = sun.id();
        app.update();
        (app, sun)
    }

    fn picture_of(app: &App, sun: Entity) -> Option<AssetId<Image>> {
        let texture = app.world().get::<DirectionalLightTexture>(sun);
        texture.map(|texture| texture.image.id())
    }

    #[test]
    fn a_sun_wears_one_picture_while_the_clouds_grow_and_takes_it_off_after_them() {
        let (mut app, sun) = sun_under(HALF_DAY);
        let half = picture_of(&app, sun).expect("a shade");

        app.insert_resource(WIDE_DAY);
        app.update();
        assert_eq!(picture_of(&app, sun), Some(half));

        app.insert_resource(CityClouds::NONE);
        app.update();
        assert_eq!(picture_of(&app, sun), None);
        assert!(app.world().get::<WornShade>(sun).is_none());
        assert_eq!(app.world().get(sun), Some(&Transform::default()));
    }

    /// Where on the pattern the ground at the city's middle lies, in tiles, as Bevy's
    /// `directional_light` finds it.
    fn place_on_the_pattern(sun: &Transform) -> Vec2 {
        let local = sun.compute_affine().inverse().transform_point3(Vec3::ZERO);
        local.truncate() * Vec2::new(-0.5, 0.5) + 0.5
    }

    #[test]
    fn the_shade_never_jumps_as_it_drifts() {
        const STEP_M: f64 = 5.0;
        let standing = Transform::from_xyz(-3.0, 5.0, 2.0).looking_at(Vec3::ZERO, Vec3::Y);
        for way in [DVec2::X, DVec2::NEG_Y, DVec2::new(0.9, -0.4).normalize()] {
            let place_after = |step: u32| {
                let mut sun = standing;
                drift(&mut sun, way * (STEP_M * f64::from(step)));
                place_on_the_pattern(&sun)
            };
            // Ten kilometres: several tiles along each of the sun's axes.
            for step in 0..2_000 {
                let moved = place_after(step + 1) - place_after(step);
                let seen_m = (moved - moved.round()).length() * 2.0 * HALF_TILE_M;
                assert!(
                    (0.5..STEP_M as f32 + 0.1).contains(&seen_m),
                    "{way}, step {step}: {seen_m} m"
                );
            }
        }
    }

    /// Live Home on a clouded day with everything there that the clouds need.
    fn clouded_home(scratch: &Scratch) -> App {
        let age_seed = (0..)
            .find(|seed| CityClouds::at(*seed, 0).strength == 1.0)
            .expect("a Home that begins under clouds");
        let setup = HomeSetup {
            age_seed,
            fast_from_start: false,
        };
        let mut app = live_home_app(scratch, add_headless_visibility);
        app.world_mut().resource_mut::<HomeGame>().sim =
            testkit::home_with(HomeData::builtin().unwrap(), setup, None);
        app.insert_resource(SeaDrawn(true));
        app
    }

    /// How strong the clouds are that the weather's rules give `app` as it stands.
    fn strength_in(app: &mut App) -> f32 {
        app.world_mut().run_system_once(follow_the_weather).unwrap();
        app.world().resource::<CityClouds>().strength
    }

    #[test]
    fn clouds_stand_over_live_home_with_the_sea_and_the_row_on() {
        let scratch = Scratch::new("city-clouds-rules");
        let mut app = clouded_home(&scratch);
        assert_eq!(strength_in(&mut app), 1.0);

        app.insert_resource(HomeMode::Preview);
        assert_eq!(strength_in(&mut app), 0.0, "the preview");
        app.insert_resource(HomeMode::Live);
        assert_eq!(strength_in(&mut app), 1.0, "back from the preview");

        app.insert_resource(CityCloudsRow::Off);
        assert_eq!(strength_in(&mut app), 0.0, "the row Off");
        app.insert_resource(CityCloudsRow::On);

        app.insert_resource(SeaDrawn(false));
        assert_eq!(strength_in(&mut app), 0.0, "no cloud sea");
        app.insert_resource(SeaDrawn(true));

        app.insert_resource(Storm::at(0.5));
        assert_eq!(strength_in(&mut app), 0.5, "half a storm");
        app.insert_resource(Storm::at(1.0));
        assert_eq!(strength_in(&mut app), 0.0, "the storm");
    }

    #[test]
    fn a_sunny_day_leaves_the_sun_as_it_was() {
        let (app, sun) = sun_under(CityClouds::NONE);
        assert_eq!(picture_of(&app, sun), None);
        assert_eq!(app.world().get(sun), Some(&Transform::default()));
    }

    #[test]
    fn on_a_sunny_day_the_sun_does_not_count_as_moved() {
        #[derive(Resource, Default)]
        struct Moved(usize);
        let (mut app, _) = sun_under(CityClouds::NONE);
        app.init_resource::<Moved>().add_systems(
            PostUpdate,
            |suns: Query<(), Changed<Transform>>, mut moved: ResMut<Moved>| {
                moved.0 = suns.iter().count();
            },
        );
        app.update();
        app.update();
        assert_eq!(app.world().resource::<Moved>().0, 0);
    }

    #[test]
    fn the_row_is_on_until_the_player_turns_it_off() {
        assert_eq!(CityCloudsRow::from_stored(None), Ok(CityCloudsRow::On));
        assert_eq!(
            CityCloudsRow::from_stored(Some("off")),
            Ok(CityCloudsRow::Off)
        );
        assert_eq!(
            CityCloudsRow::from_stored(Some("dim")),
            Err(UnknownCityClouds("dim".to_owned()))
        );
    }

    #[test]
    fn the_row_can_be_changed_only_with_clouds_on_ultra() {
        for (clouds, grey) in [("ultra", false), ("high", true), ("off", true)] {
            let scratch = Scratch::new(&format!("city-clouds-row-{clouds}"));
            std::fs::write(
                scratch.0.join("settings.txt"),
                format!("game.clouds = {clouds}\n"),
            )
            .expect("a settings file");
            let mut app = live_home_app(&scratch, add_headless_visibility);
            open_the_tab_with(&mut app, LABEL);
            assert_eq!(row_is_grey(&mut app, LABEL), grey, "Clouds {clouds}");
            assert_eq!(
                row_shows(&mut app, LABEL, "Only with Clouds on Ultra"),
                grey,
                "Clouds {clouds}"
            );
            let row = row_holding(&mut app, LABEL);
            assert_eq!(choice_value(app.world(), row), "On", "Clouds {clouds}");
        }
    }

    #[test]
    fn clouds_dim_the_moon_and_never_the_day() {
        assert_eq!(moonlight_under(WIDE_DAY, NOON), Moonlight(1.0));
        assert_eq!(moonlight_under(CityClouds::NONE, NIGHT), Moonlight(1.0));
        let [half, wide] = [HALF_DAY, WIDE_DAY].map(|clouds| moonlight_under(clouds, NIGHT).0);
        assert!(0.0 < wide && wide < half && half < 1.0, "{wide}, {half}");
    }
}
