//! Lightning inside the fog under the island (owner, 23/12/2026): from time to time it shines through
//! the fog's hollows at Clouds Ultra, two or three soft flickers in about half a second, and no bolt.
//! `sea.rs` carries the [`Glow`] to the fog's shader (`flash_glow`).
//!
//! - **Which flash.** The flashes are numbered, and [`Flash::numbered`] makes each one's pause, place
//!   and flickers from its number: a film repeats, and a player meets no pattern.
//! - **When.** [`FogLightning`] waits a pause of one to three minutes, shorter in the storm, and
//!   plays the flash. Pause and Settings hold it.
//! - **Off** with its own row on the Game tab ([`FogLightningRow`]), with Reduce Motion and with
//!   `--no-sky-flashes`. A flash that is cut short does not come back.
//! - **Safe for the eyes.** A flicker rises over [`RISE_S`], several frames; no second has more than
//!   three, at any game speed. The distant lightning (`sky.rs`) cannot add to them: at Ultra the
//!   computed sky hides it.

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

/// The pause before a flash in fair weather, and how much faster it passes in the full storm (owner,
/// 23/12/2026).
const PAUSE_S: [f32; 2] = [60.0, 180.0];
const STORM_HURRY: f32 = 3.4;

/// A flicker's rise and its whole length, and the time from one's start to the next's.
const RISE_S: f32 = 0.12;
const FLICKER_S: f32 = 0.26;
const NEXT_FLICKER_S: f32 = 0.20;
const MOST_FLICKERS: usize = 3;
/// The most that one frame moves a flash on: even when the game stutters, no flicker jumps from dark
/// to full.
const LONGEST_STEP_S: f32 = RISE_S / 2.0;

/// The lightning stands so far out from an ellipse round the rock, in metres.
const ROCK_HALF_M: Vec2 = Vec2::new(450.0, 360.0);
const OUT_M: [f32; 2] = [60.0, 260.0];
/// How far from its first core the glow ends: half as strong, it is about as wide as this.
const REACH_M: [f32; 2] = [280.0, 420.0];

/// The glow's light in the fog's deepest hollows at the peak of the strongest flicker: cool at night,
/// a touch of violet at dusk, little against a sunlit noon.
const LIGHT: ByHour = by_hour([0.60, 0.70, 0.90], [0.68, 0.66, 1.15], [0.55, 0.76, 1.20]);

/// One flash of the lightning, the same for the same number.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Flash {
    pause_s: f32,
    /// On the map: east and south of the city's middle.
    place: Vec2,
    reach_m: f32,
    /// How strong the two cores are in each flicker, 0 in one that is left out.
    flickers: [Vec2; MOST_FLICKERS],
}

impl Flash {
    fn numbered(number: u32) -> Self {
        let mut chance = Chance::of(number);
        let pause_s = chance.between(PAUSE_S);
        // By the golden angle and a little chance: never near the flash before.
        let bearing =
            number as f32 * PI * (3.0 - 5.0_f32.sqrt()) % TAU + chance.between([-0.6, 0.6]);
        let out = ROCK_HALF_M + Vec2::splat(chance.between(OUT_M));
        let reach_m = chance.between(REACH_M);
        // The second core comes with the second flicker, and softer.
        let mut flickers = [[0.0, 0.0], [0.45, 0.7], [0.3, 0.6]]
            .map(|second| Vec2::new(chance.between([0.6, 1.0]), chance.between(second)));
        if chance.share() < 0.5 {
            flickers[MOST_FLICKERS - 1] = Vec2::ZERO;
        }
        Self {
            pause_s,
            place: Vec2::new(bearing.sin(), bearing.cos()) * out,
            reach_m,
            flickers,
        }
    }

    /// How strong the two cores glow `age_s` seconds after the flash began, 0 to 1.
    fn cores(&self, age_s: f32) -> Vec2 {
        let flicker = |(index, cores): (usize, &Vec2)| {
            let age_s = age_s - index as f32 * NEXT_FLICKER_S;
            *cores * smoothstep(0.0, RISE_S, age_s) * (1.0 - smoothstep(RISE_S, FLICKER_S, age_s))
        };
        self.flickers
            .iter()
            .enumerate()
            .map(flicker)
            .fold(Vec2::ZERO, Vec2::max)
    }

    /// When the last flicker a flash can have is over.
    const LENGTH_S: f32 = (MOST_FLICKERS - 1) as f32 * NEXT_FLICKER_S + FLICKER_S;
}

/// Even shares of 0 to 1, one after the other, the same row of them for the same number (SplitMix64).
struct Chance(u64);

impl Chance {
    fn of(number: u32) -> Self {
        // The shift keeps the rows of neighbouring numbers apart.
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
        self.age_s += elapsed_s.min(LONGEST_STEP_S);
        if self.age_s >= Flash::LENGTH_S {
            *self = Self::before(self.number + 1);
        }
    }

    fn glow(&self, daylight: f32) -> Glow {
        let flash = Flash::numbered(self.number);
        Glow {
            place: flash.place,
            reach_m: flash.reach_m,
            light: LIGHT.at(daylight),
            cores: flash.cores(self.age_s),
        }
    }

    /// Leaves out the rest of a flash that plays: cut short, it never goes on later.
    fn end_the_flash(&mut self) {
        if self.age_s >= 0.0 {
            *self = Self::before(self.number + 1);
        }
    }
}

/// The light inside the fog in one frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Glow {
    /// The first core's place on the map; the shader puts the second beside it. Never the middle.
    pub(super) place: Vec2,
    /// How far from there it ends, never 0: the shader divides by it.
    pub(super) reach_m: f32,
    pub(super) light: Vec3,
    /// How strong its two cores glow, 0 between two flashes.
    pub(super) cores: Vec2,
}

impl Glow {
    pub(super) const NONE: Self = Self {
        place: Vec2::ONE,
        reach_m: 1.0,
        light: Vec3::ZERO,
        cores: Vec2::ZERO,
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

fn lightning_is_allowed(world: LightningWorld) -> bool {
    world.is_allowed()
}

fn play_the_lightning(
    time: Res<Time<Virtual>>,
    storm: Res<Storm>,
    mut lightning: ResMut<FogLightning>,
) {
    // At a higher game speed (`--speed`) the flickers would come too fast for the eyes.
    let elapsed_s = time.delta_secs() / time.relative_speed().max(1.0);
    lightning.advance(elapsed_s, *storm);
}

fn end_the_flash(mut lightning: ResMut<FogLightning>) {
    lightning.end_the_flash();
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
        .add_systems(OnExit(AppState::Home), end_the_flash)
        .add_systems(
            Update,
            (
                play_the_lightning
                    .run_if(lightning_is_allowed)
                    .run_if(in_state(AppState::Home))
                    .run_if(pause_closed)
                    .run_if(settings_closed()),
                end_the_flash.run_if(not(lightning_is_allowed)),
            ),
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

/// Puts the lightning at the peak of a flash's first flicker.
#[cfg(test)]
pub(super) fn strike(app: &mut App) {
    app.world_mut().resource_mut::<FogLightning>().age_s = RISE_S;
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
    const IN_THREE_HOURS: u32 = 620;

    fn flashes() -> impl Iterator<Item = Flash> {
        (0..IN_THREE_HOURS).map(Flash::numbered)
    }

    /// Each core and the two together, millisecond by millisecond.
    fn strengths(flash: &Flash) -> [Vec<f32>; 3] {
        let millis = (Flash::LENGTH_S * 1_000.0).round() as u32;
        [Vec2::X, Vec2::Y, Vec2::ONE].map(|cores| {
            (0..=millis)
                .map(|at| flash.cores(at as f32 / 1_000.0).dot(cores))
                .collect()
        })
    }

    #[test]
    fn a_flash_flickers_two_or_three_times_and_then_is_dark() {
        for flash in flashes() {
            for (index, strengths) in strengths(&flash).iter().enumerate() {
                let peaks = strengths
                    .windows(3)
                    .filter(|near| near[1] > near[0] && near[1] >= near[2])
                    .count();
                let least = if index == 1 { 1 } else { 2 };
                assert!(
                    (least..=3).contains(&peaks),
                    "{peaks} flickers in {flash:?}"
                );
                assert_eq!(strengths[0], 0.0);
                assert_eq!(strengths[strengths.len() - 1], 0.0);
            }
        }
        assert!((0.4..0.7).contains(&Flash::LENGTH_S));
    }

    #[test]
    fn a_flicker_comes_and_goes_over_several_frames() {
        const FRAME_MILLIS_AT_25_FPS: usize = 40;
        for flash in flashes() {
            let [first, second, _] = strengths(&flash);
            for strengths in [first, second] {
                for (from, to) in strengths
                    .iter()
                    .zip(strengths.iter().skip(FRAME_MILLIS_AT_25_FPS))
                {
                    assert!((to - from).abs() < 0.5, "{from} to {to} in {flash:?}");
                }
            }
        }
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
    fn a_pause_lasts_one_to_three_minutes_and_less_in_the_storm() {
        // A frame, and what thousands of them add up to in rounding.
        const SLACK_S: f32 = 0.2;
        for (storm, least_s, most_s) in [(0.0, 60.0, 180.0), (1.0, 17.6, 53.0)] {
            let pauses = pauses(Storm::at(storm));
            let allowed = least_s - SLACK_S..=most_s + SLACK_S;
            assert!(
                pauses.iter().all(|pause_s| allowed.contains(pause_s)),
                "{storm}: {pauses:?}"
            );
        }
        for flash in (0..10_000).map(Flash::numbered) {
            assert!((60.0..=180.0).contains(&flash.pause_s), "{flash:?}");
        }
    }

    #[test]
    fn the_pauses_vary() {
        let pauses = pauses(Storm::default());
        let [shortest, longest] =
            [f32::min, f32::max].map(|pick| pauses.iter().copied().reduce(pick).unwrap());
        assert!(
            shortest < 75.0 && longest > 165.0,
            "{shortest} to {longest} s"
        );
        let unlike = |pair: &&[f32]| (pair[0] - pair[1]).abs() > 10.0;
        let changes = pauses.windows(2).filter(unlike).count();
        assert!(4 * changes > 3 * pauses.len(), "{changes} of {pauses:?}");
    }

    /// Owner, 23/12/2026: lightning on some days and none on others.
    #[test]
    fn in_fair_weather_some_days_have_one_flash_and_some_have_none() {
        /// Of Home's 4 Hz clock at normal speed.
        const DAY_S: f32 = af_home::time::TICKS_PER_DAY as f32 / 4.0;
        const DAYS: usize = 200;
        let mut flashes_of_day = [0; DAYS];
        let mut at_s = 0.0;
        for flash in (0..).map(Flash::numbered) {
            at_s += flash.pause_s;
            let Some(flashes) = flashes_of_day.get_mut((at_s / DAY_S) as usize) else {
                break;
            };
            *flashes += 1;
            at_s += Flash::LENGTH_S;
        }
        let days_with = |count| flashes_of_day.iter().filter(|&&day| day == count).count();
        assert_eq!(days_with(0) + days_with(1), DAYS, "never two on one day");
        assert!(days_with(0) > DAYS / 3 && days_with(1) > DAYS / 3);
    }

    #[test]
    fn a_higher_game_speed_does_not_hurry_the_flickers() {
        let scratch = Scratch::new("fog-lightning-speed");
        let mut app = live_home(&scratch, &[]);
        app.world_mut()
            .resource_mut::<Time<Virtual>>()
            .set_relative_speed(4.0);
        strike(&mut app);
        let before_s = age_s(&app);
        app.update();
        let elapsed_s = app.world().resource::<Time<Virtual>>().delta_secs();
        let grown_s = age_s(&app) - before_s;
        assert!(elapsed_s > 0.0);
        assert!(
            (grown_s - elapsed_s / 4.0).abs() < 1.0e-4,
            "{grown_s} of {elapsed_s} s"
        );
    }

    #[test]
    fn frames_of_any_length_show_every_flash_and_never_jump_to_full() {
        for frame_s in [1.0 / 60.0, 1.0 / 25.0, 0.12, 0.3, 1_000.0] {
            for number in 0..100 {
                let mut lightning = FogLightning::before(number);
                lightning.age_s = 0.0;
                let mut before = Vec2::ZERO;
                let mut brightest = 0.0_f32;
                while lightning.number == number {
                    lightning.advance(frame_s, Storm::default());
                    let cores = lightning.glow(DUSK).cores;
                    let rise = (cores - before).max_element();
                    assert!(rise < 0.75, "flash {number}, frames of {frame_s} s: {rise}");
                    brightest = brightest.max(cores.max_element());
                    before = cores;
                }
                assert!(brightest > 0.4, "flash {number}, frames of {frame_s} s");
            }
        }
        let mut waits = FogLightning::default();
        waits.advance(1_000.0, Storm::default());
        assert_eq!((waits.number, waits.age_s), (0, 0.0), "from its start");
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
    fn the_glow_stands_beside_the_rock_and_is_weakest_against_noon() {
        for flash in flashes() {
            let from_the_rock = (flash.place / ROCK_HALF_M).length();
            assert!((1.1..1.8).contains(&from_the_rock), "{flash:?}");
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

    fn age_s(app: &App) -> f32 {
        app.world().resource::<FogLightning>().age_s
    }

    fn shows(app: &mut App) -> bool {
        app.world_mut()
            .run_system_once(|world: LightningWorld| world.glow(DUSK).cores.max_element() > 0.0)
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
        assert!(!shows(&mut app), "Reduce Motion hides the held flash");
        app.update();
        app.insert_resource(ReduceMotion::default());
        assert!(!shows(&mut app), "and it does not come back");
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
        app.update();
        assert!(age_s(&app) < 0.0, "the flash that was cut short is over");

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
