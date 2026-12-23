//! Lightning inside the fog under the island (owner, 23/12/2026): from time to time a soft glow
//! shines through the fog at Clouds Ultra, two or three flickers within half a second, and no bolt.
//! `sea.rs` carries the [`Glow`] to the fog's shader (`flash_glow`).
//!
//! - **Which flash.** The flashes are numbered, and [`Flash::numbered`] makes each one's pause, place
//!   and flickers from its number: a film repeats, and a player meets no pattern.
//! - **When.** [`FogLightning`] waits a pause, shorter in the storm, and plays the flash. Pause and
//!   Settings hold it.
//! - **Off** with its own row on the Game tab ([`FogLightningRow`]), with Reduce Motion, which ends
//!   even a flash that is held, and with `--no-sky-flashes`.

use std::f32::consts::{PI, TAU};
use std::fmt;

use bevy::{ecs::system::SystemParam, prelude::*};
use gt_settings::{
    GameChoice, GameRow, GameRows, ReduceMotion, RowConditions, Settings, SettingsSystems,
    settings_closed,
};

use super::{
    CLOUDS_SETTING, CloudQuality,
    clear_sky::{ByHour, by_hour},
    smoothstep,
};
use crate::{
    AppState, GameFlags,
    home::{art::storm::Storm, game_tab::GameTabRow, row_conditions::RowNeed, text::HomeText},
    pause::pause_closed,
};

// ---- One flash -------------------------------------------------------------------------------

/// The pause before a flash in fair weather, and how much faster it passes in the full storm.
const PAUSE_S: [f32; 2] = [45.0, 120.0];
const STORM_HURRY: f32 = 3.4;

/// A flicker's length, and the time from one's start to the next's. Three make a flash of 0.52 s.
const FLICKER_S: f32 = 0.20;
const NEXT_FLICKER_S: f32 = 0.16;
const MOST_FLICKERS: usize = 3;

/// The lightning stands so far out from an ellipse round the rock, in metres.
const ROCK_HALF_M: Vec2 = Vec2::new(450.0, 360.0);
const OUT_M: [f32; 2] = [60.0, 260.0];
/// Its height: 15 to 60 metres under the fog's top there.
const HEIGHT_M: [f32; 2] = [-205.0, -160.0];
/// How far from there its glow ends: on the fog's top it is 100 to 250 metres wide.
const REACH_M: [f32; 2] = [80.0, 140.0];

/// The glow's light in the middle of the strongest flicker: little against a sunlit noon.
const LIGHT: ByHour = by_hour([0.90, 1.10, 1.40], [0.55, 0.75, 1.10], [0.25, 0.36, 0.62]);

/// One flash of the lightning, the same for the same number.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Flash {
    pause_s: f32,
    place: Vec3,
    reach_m: f32,
    /// How strong each flicker is, 0 for one that is left out.
    flickers: [f32; MOST_FLICKERS],
}

impl Flash {
    fn numbered(number: u32) -> Self {
        let mut chance = Chance::of(number);
        let pause_s = chance.between(PAUSE_S);
        // By the golden angle and a little chance: never near the flash before.
        let bearing =
            number as f32 * PI * (3.0 - 5.0_f32.sqrt()) % TAU + chance.between([-0.6, 0.6]);
        let out = ROCK_HALF_M + Vec2::splat(chance.between(OUT_M));
        let height = chance.between(HEIGHT_M);
        let reach_m = chance.between(REACH_M);
        let mut flickers = [(); MOST_FLICKERS].map(|()| chance.between([0.55, 1.0]));
        if chance.share() < 0.5 {
            flickers[MOST_FLICKERS - 1] = 0.0;
        }
        Self {
            pause_s,
            place: Vec3::new(bearing.sin() * out.x, height, bearing.cos() * out.y),
            reach_m,
            flickers,
        }
    }

    /// How strong the glow is `age_s` seconds after the flash began, 0 to 1.
    fn strength(&self, age_s: f32) -> f32 {
        let flicker = |(index, strength): (usize, &f32)| {
            let share = (age_s - index as f32 * NEXT_FLICKER_S) / FLICKER_S;
            strength * smoothstep(0.0, 0.25, share) * (1.0 - smoothstep(0.25, 1.0, share))
        };
        self.flickers
            .iter()
            .enumerate()
            .map(flicker)
            .fold(0.0, f32::max)
    }

    /// When the last flicker a flash can have is over.
    const LENGTH_S: f32 = (MOST_FLICKERS - 1) as f32 * NEXT_FLICKER_S + FLICKER_S;
}

/// Even shares of 0 to 1, one after the other, the same row of them for the same number (SplitMix64).
struct Chance(u64);

impl Chance {
    fn of(number: u32) -> Self {
        // Far from the rows of the numbers next to it, which take steps of the odd constant below.
        Self(u64::from(number) << 32)
    }

    fn share(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mixed = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((mixed ^ (mixed >> 31)) >> 40) as f32 / (1_u32 << 24) as f32
    }

    fn between(&mut self, [least, most]: [f32; 2]) -> f32 {
        least + (most - least) * self.share()
    }
}

// ---- The lightning over time -----------------------------------------------------------------

/// The next flash, or the one that plays.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
struct FogLightning {
    number: u32,
    /// Seconds since the flash began; until then, less than 0.
    age_s: f32,
}

impl Default for FogLightning {
    fn default() -> Self {
        Self::before(0)
    }
}

impl FogLightning {
    fn before(number: u32) -> Self {
        Self {
            number,
            age_s: -Flash::numbered(number).pause_s,
        }
    }

    fn advance(&mut self, elapsed_s: f32, storm: Storm) {
        if self.age_s < 0.0 {
            let hurry = 1.0 + (STORM_HURRY - 1.0) * storm.share();
            // However long the frame, every flash is seen from its start.
            self.age_s = (self.age_s + elapsed_s * hurry).min(0.0);
            return;
        }
        self.age_s += elapsed_s;
        if self.age_s >= Flash::LENGTH_S {
            *self = Self::before(self.number + 1);
        }
    }

    fn glow(&self, daylight: f32) -> Glow {
        let flash = Flash::numbered(self.number);
        Glow {
            place: flash.place,
            reach_m: flash.reach_m,
            light: LIGHT.at(daylight) * flash.strength(self.age_s),
        }
    }
}

/// The light inside the fog in one frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Glow {
    pub(super) place: Vec3,
    /// How far from there it ends, never 0: the shader divides by it.
    pub(super) reach_m: f32,
    pub(super) light: Vec3,
}

impl Glow {
    pub(super) const NONE: Self = Self {
        place: Vec3::ZERO,
        reach_m: 1.0,
        light: Vec3::ZERO,
    };
}

/// The lightning and all that can forbid it.
#[derive(SystemParam)]
pub(super) struct LightningWorld<'w> {
    lightning: Res<'w, FogLightning>,
    row: Res<'w, FogLightningRow>,
    reduced: Option<Res<'w, ReduceMotion>>,
    flags: Option<Res<'w, GameFlags>>,
}

impl LightningWorld<'_> {
    fn is_allowed(&self) -> bool {
        *self.row == FogLightningRow::On
            && !self.reduced.as_ref().is_some_and(|reduced| reduced.on())
            && !self
                .flags
                .as_ref()
                .is_some_and(|flags| flags.0.no_sky_flashes)
    }

    pub(super) fn glow(&self, daylight: f32) -> Glow {
        if self.is_allowed() {
            self.lightning.glow(daylight)
        } else {
            Glow::NONE
        }
    }
}

fn play_the_lightning(
    time: Res<Time<Virtual>>,
    storm: Res<Storm>,
    mut lightning: ResMut<FogLightning>,
) {
    lightning.advance(time.delta_secs(), *storm);
}

pub(super) fn add(app: &mut App) {
    app.init_resource::<FogLightning>()
        .init_resource::<FogLightningRow>()
        .add_systems(
            PreUpdate,
            read_the_fog_lightning_setting.after(SettingsSystems::Apply),
        )
        .add_systems(
            Startup,
            register_the_row
                .in_set(GameTabRow::FogLightning)
                .run_if(resource_exists::<GameRows>)
                .run_if(resource_exists::<HomeText>),
        )
        .add_systems(
            Update,
            play_the_lightning
                .run_if(|world: LightningWorld| world.is_allowed())
                .run_if(in_state(AppState::Home))
                .run_if(pause_closed)
                .run_if(settings_closed()),
        );
}

// ---- The row ---------------------------------------------------------------------------------

/// The choice's key: `game.gfx_fog_lightning` in the settings file.
const FOG_LIGHTNING_SETTING: &str = "gfx_fog_lightning";

const LIGHTNING_NEEDS_THE_SEA: RowNeed = RowNeed {
    row: FOG_LIGHTNING_SETTING,
    other_row: CLOUDS_SETTING,
    other_value: CloudQuality::Ultra.word(),
    reason_key: "fog_lightning.needs_ultra",
};

/// The Game tab's "Lightning in the fog" row, as the player chose.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
enum FogLightningRow {
    #[default]
    On,
    Off,
}

/// A stored `game.gfx_fog_lightning` value that is neither `on` nor `off`.
#[derive(Debug, PartialEq, Eq)]
struct UnknownFogLightning(String);

impl fmt::Display for UnknownFogLightning {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(
            formatter,
            "the Lightning in the fog value {:?} is not on or off",
            self.0
        )
    }
}

impl std::error::Error for UnknownFogLightning {}

impl FogLightningRow {
    const ALL: [Self; 2] = [Self::On, Self::Off];

    /// The value the settings file stores.
    fn stored(self) -> &'static str {
        match self {
            Self::On => "on",
            Self::Off => "off",
        }
    }

    /// The setting a stored value names; a missing one is the default.
    fn from_stored(value: Option<&str>) -> Result<Self, UnknownFogLightning> {
        let Some(value) = value else {
            return Ok(Self::default());
        };
        Self::ALL
            .into_iter()
            .find(|setting| setting.stored() == value)
            .ok_or_else(|| UnknownFogLightning(value.to_owned()))
    }
}

/// Keeps [`FogLightningRow`] at the stored choice. An unknown value counts as the default and is
/// warned of once.
fn read_the_fog_lightning_setting(
    settings: Option<Res<Settings>>,
    mut row: ResMut<FogLightningRow>,
    mut has_warned: Local<bool>,
) {
    let stored = settings
        .as_deref()
        .and_then(|settings| settings.game_value(FOG_LIGHTNING_SETTING));
    let chosen = FogLightningRow::from_stored(stored).unwrap_or_else(|unknown| {
        let default = FogLightningRow::default();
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
    rows.register_game_row(fog_lightning_row(&text))
        .unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
    LIGHTNING_NEEDS_THE_SEA.register(&text, &mut conditions);
}

fn fog_lightning_row(text: &HomeText) -> GameRow {
    let choice = |setting: FogLightningRow| GameChoice {
        value: setting.stored().to_owned(),
        label: text
            .line(&format!("fog_lightning.{}", setting.stored()))
            .to_owned(),
    };
    GameRow {
        key: FOG_LIGHTNING_SETTING.to_owned(),
        label: text.line("fog_lightning.label").to_owned(),
        choices: FogLightningRow::ALL.map(choice).to_vec(),
        default: FogLightningRow::default().stored().to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;
    use gt_settings::{OpenSettings, SetGameValue};

    use super::*;
    use crate::{
        home::{
            game_tab::fixtures::open_the_tab_with,
            live_home_app,
            row_conditions::fixtures::{choice_value, row_holding, row_is_grey, row_shows},
            tests::add_headless_visibility,
        },
        tests::{Scratch, launch_app_with, tap},
    };

    const LABEL: &str = "Lightning in the fog";
    const DUSK: f32 = 0.5;
    /// The most flashes in three hours, all of them in a full storm.
    const IN_THREE_HOURS: u32 = 850;

    fn flashes() -> impl Iterator<Item = Flash> {
        (0..IN_THREE_HOURS).map(Flash::numbered)
    }

    #[test]
    fn a_flash_flickers_two_or_three_times_in_about_half_a_second_and_then_is_dark() {
        for flash in flashes() {
            let millis = (Flash::LENGTH_S * 1_000.0).round() as u32;
            let strengths: Vec<f32> = (0..=millis)
                .map(|at| flash.strength(at as f32 / 1_000.0))
                .collect();
            let peaks = strengths
                .windows(3)
                .filter(|near| near[1] > near[0] && near[1] >= near[2])
                .count();
            assert!((2..=3).contains(&peaks), "{peaks} flickers in {flash:?}");
            assert!(
                strengths
                    .iter()
                    .all(|strength| (0.0..=1.0).contains(strength))
            );
            assert_eq!((strengths[0], strengths[millis as usize]), (0.0, 0.0));
        }
        assert!((0.4..0.6).contains(&Flash::LENGTH_S));
    }

    /// The seconds from the end of each flash to the start of the next.
    fn pauses(storm: Storm) -> Vec<f32> {
        const FRAME_S: f32 = 1.0 / 30.0;
        let mut lightning = FogLightning::default();
        let (mut pauses, mut waited_s) = (Vec::new(), 0.0);
        while lightning.number < 60 {
            let waits = lightning.age_s < 0.0;
            lightning.advance(FRAME_S, storm);
            if waits {
                waited_s += FRAME_S;
            } else if waited_s > 0.0 {
                pauses.push(std::mem::take(&mut waited_s));
            }
        }
        pauses
    }

    #[test]
    fn the_pause_is_long_and_uneven_and_shorter_in_the_storm() {
        for (storm, least_s, most_s) in [(0.0, 45.0, 120.1), (1.0, 12.0, 40.0)] {
            let pauses = pauses(Storm::at(storm));
            let [shortest, longest] =
                [f32::min, f32::max].map(|pick| pauses.iter().copied().reduce(pick).unwrap());
            assert!(
                shortest >= least_s && longest <= most_s,
                "{storm}: {pauses:?}"
            );
            assert!(longest > 2.0 * shortest, "{storm}: {pauses:?}");
        }
    }

    #[test]
    fn a_long_frame_leaves_no_flash_out() {
        let mut lightning = FogLightning::default();
        lightning.advance(1_000.0, Storm::default());
        assert_eq!((lightning.number, lightning.age_s), (0, 0.0));
        lightning.advance(1_000.0, Storm::default());
        assert_eq!(lightning, FogLightning::before(1));
    }

    #[test]
    fn no_flash_is_like_the_one_before_and_no_two_follow_each_other_twice() {
        let flashes: Vec<Flash> = flashes().collect();
        for pair in flashes.windows(2) {
            let apart_m = pair[0].place.distance(pair[1].place);
            assert!(apart_m > 400.0, "{apart_m} m apart: {pair:?}");
        }
        let alike = |one: &Flash, other: &Flash| {
            one.place.distance(other.place) < 30.0 && (one.pause_s - other.pause_s).abs() < 5.0
        };
        let twos: Vec<&[Flash]> = flashes.windows(2).collect();
        for (index, two) in twos.iter().enumerate() {
            let again = twos[index + 1..]
                .iter()
                .any(|later| alike(&two[0], &later[0]) && alike(&two[1], &later[1]));
            assert!(!again, "{two:?} comes twice");
        }
    }

    #[test]
    fn the_glow_stands_in_the_fog_beside_the_rock_and_is_weakest_against_noon() {
        for flash in flashes() {
            let from_the_rock = (flash.place.xz() / ROCK_HALF_M).length();
            assert!((1.1..1.8).contains(&from_the_rock), "{flash:?}");
            assert!((HEIGHT_M[0]..=HEIGHT_M[1]).contains(&flash.place.y));
            assert!((REACH_M[0]..=REACH_M[1]).contains(&flash.reach_m));
        }
        let against_the_fog = |daylight| {
            let fog = super::super::sea::fog_light(daylight);
            LIGHT.at(daylight).element_sum() / fog.element_sum()
        };
        assert!(against_the_fog(1.0) < 0.5 * against_the_fog(DUSK));
        assert!(against_the_fog(DUSK) < against_the_fog(0.0));
    }

    fn live_home(scratch: &Scratch, flags: &[&str]) -> App {
        std::fs::write(scratch.0.join("settings.txt"), "game.clouds = ultra\n")
            .expect("a settings file");
        let mut all_flags = vec!["--rock-city"];
        all_flags.extend(flags);
        let mut app = launch_app_with(scratch, &all_flags, |_| {});
        app.update();
        app.update();
        app
    }

    /// Puts the lightning in the middle of its first flicker.
    fn strike(app: &mut App) {
        app.world_mut().resource_mut::<FogLightning>().age_s = 0.25 * FLICKER_S;
    }

    fn shows(app: &mut App) -> bool {
        app.world_mut()
            .run_system_once(|world: LightningWorld| world.glow(DUSK).light.max_element() > 0.0)
            .unwrap()
    }

    #[test]
    fn a_flash_shows_and_goes_on_in_play_and_pause_and_settings_hold_it() {
        let scratch = Scratch::new("fog-lightning-hold");
        let mut app = live_home(&scratch, &[]);
        strike(&mut app);
        assert!(shows(&mut app));
        let before = *app.world().resource::<FogLightning>();
        app.update();
        app.update();
        assert_ne!(*app.world().resource::<FogLightning>(), before);

        tap(&mut app, KeyCode::Escape);
        let held = *app.world().resource::<FogLightning>();
        app.update();
        assert_eq!(*app.world().resource::<FogLightning>(), held, "Pause");
        tap(&mut app, KeyCode::Escape);

        app.world_mut().write_message(OpenSettings);
        app.update();
        strike(&mut app);
        let held = *app.world().resource::<FogLightning>();
        app.update();
        assert_eq!(*app.world().resource::<FogLightning>(), held, "Settings");

        app.insert_resource(ReduceMotion {
            setting: true,
            ..default()
        });
        assert!(!shows(&mut app), "Reduce Motion ends the held flash");
    }

    #[test]
    fn the_row_and_the_flag_switch_the_lightning_off() {
        let scratch = Scratch::new("fog-lightning-off");
        let mut app = live_home(&scratch, &[]);
        app.world_mut().write_message(SetGameValue {
            key: FOG_LIGHTNING_SETTING.to_owned(),
            value: "off".to_owned(),
        });
        app.update();
        strike(&mut app);
        assert!(!shows(&mut app), "the row");

        let scratch = Scratch::new("fog-lightning-flag");
        let mut app = live_home(&scratch, &["--no-sky-flashes"]);
        strike(&mut app);
        assert!(!shows(&mut app), "the flag");
    }

    #[test]
    fn the_lightning_is_on_unless_the_file_says_off() {
        let table = [
            (None, Ok(FogLightningRow::On)),
            (Some("on"), Ok(FogLightningRow::On)),
            (Some("off"), Ok(FogLightningRow::Off)),
            (Some("no"), Err(UnknownFogLightning("no".to_owned()))),
        ];
        for (stored, expected) in table {
            assert_eq!(FogLightningRow::from_stored(stored), expected, "{stored:?}");
        }
    }

    #[test]
    fn the_row_can_be_changed_only_with_clouds_on_ultra() {
        for (clouds, grey) in [("ultra", false), ("high", true), ("off", true)] {
            let scratch = Scratch::new(&format!("fog-lightning-row-{clouds}"));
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
            assert_eq!(choice_value(app.world(), row), "On");
        }
    }
}
