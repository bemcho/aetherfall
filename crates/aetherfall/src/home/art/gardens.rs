//! The owner's vegetation in Home (veg-01): the planting study's gardens, drawn as instanced plants
//! with the study's wind.
//!
//! - **Default by graphics budget.** The Settings row "Gardens" (`game.gardens`) is Off,
//!   Low, High, Ultra or Auto. Auto selects placements and models on the release worker
//!   (see `preset.rs`). A manual quality always uses the complete layout.
//!   With Off nothing of the release
//!   is read, loaded or spawned (only the plants' shader is held), and turning it Off lets go of
//!   the species already loaded.
//!   Low draws the distance meshes alone, culled nearer and without wind; High draws the detail
//!   and distance tiers with the wind. An unknown value is warned once and is the default.
//! - **Ultra** is High with more, from a release that has a close tier: the close files are checked
//!   and loaded when it is chosen, and held until it is left. A species whose close mesh can be had
//!   draws it where its plants stand large on screen, and Ultra's distances follow the lines of the
//!   picture drawn (`tiers.rs`). Planting waits for close and middle geometry. If a form fails
//!   its checks or cannot load, the remaining forms can be planted without it. Light passes through the leaves by the release's shares, with
//!   the back of a leaf shaded by the sun's shadows. A release without a close tier is planted at
//!   Ultra exactly as at High.
//! - **A bad close file** refuses nothing, and Low and High never read one. It may have no line
//!   (`layout.rs`), be missing or differ from it, or not load or decode (`swap.rs`). That species
//!   loses its close mesh (`GardenRelease::has_usable_close`) for the launch. A line names the file
//!   and the reason,
//!   `Home: garden close mesh unavailable file=<file> reason=<missing|pin|invalid>: <detail>`,
//!   and while Ultra is chosen one line on the alerts bar says what it lacks. A mesh in
//!   `species/close/` that no species declares is logged once and ignored.
//! - **A late close file is late, not lost.** A player's gardens wait for every close file. In a
//!   playtest a close mesh or middle form that is not checked and loaded `CLOSE_WAIT_LIMIT_S` after
//!   every other file is done without for now: the gardens open
//!   with what is there, with one log line and no alert, and its read and load go on. Once all the
//!   late ones have arrived or failed, the gardens are planted anew with them, the planted ones
//!   standing until the new ones are fitted. A read that never ends keeps the others out too.
//!   Leaving Ultra or Home ends the lateness: the next visit waits for them with the whole limit.
//! - **A middle form** (the release's `middle` block) stands for a species between its close mesh
//!   and its detail mesh, to its own metres, at Ultra alone. It is asked for and let go with the
//!   close mesh. One whose file is missing, unlisted, damaged or does not load is given up for the
//!   launch with one line, `Home: garden middle form unavailable file=<file> ...`, and the species
//!   is drawn as without it.
//! - **The close meshes share their maps** (`species/close/maps/`), which are checked before any of
//!   those meshes is loaded. A map that is missing, differs from its line or has none costs every
//!   species its close mesh.
//! - **The release.** `<city dir>/../gardens/` (`layout.rs`, schema in
//!   `tools/check_garden_layout.py`), checked off the main thread the first time Home asks for the
//!   gardens. A missing folder, a file that differs from `SHA256SUMS`, a malformed file, another
//!   city's release, a file that then does not load (the plants' shader among them), a plants'
//!   shader that cannot be built (also once the gardens stand) or a replacement without a flower
//!   it must keep logs one line,
//!   `Home: gardens unavailable reason=<missing|pin|invalid|other-city>: <detail>`,
//!   and the city stands whole for the rest of the launch. Live Home's alerts bar says so to the
//!   player in one plain line, while Low, High or Ultra is chosen. A city with no gardens folder
//!   beside it is only logged unless the settings store that choice themselves.
//! - **The plants** (`planting.rs`): one entity per plant and tier under the city root, in 64 m
//!   chunks, decoration only. Each tier shows over the distances its projected size gives it
//!   (`tiers.rs`), crossfading at the switch. They show in Home's city view only, hide with the
//!   city and leave with Home.
//! - **No long picture.** Once the city shows, a picture plants or removes `MESHES_PER_PICTURE`
//!   meshes at most, in whole chunks. A bed goes in hidden and is a `GardenRoot` when whole; one
//!   that goes is out of the picture at once (`Uprooted`) and removed portion by portion, after any
//!   planting. Behind the loading cover a bed goes in whole, and leaving Home takes all at
//!   once.
//! - **The far shapes** (`far.rs`), if the release has some: from its distance on, one simple mesh
//!   stands for all plants of a small cell, at High and Ultra.
//! - **Home's first picture** has them. They are planted and warmed while the city is made ready
//!   under Home's loading cover. The city waits until they are planted or explicitly refused.
//! - **A glow** in a species file (its emissive) is out by day, rises at dusk and is the file's own
//!   by night, as the city's lamps do (`lamp_share` of `art/glow.rs`).
//! - **The wind** (`wind.rs`) runs on the weather's clock, so Pause, Settings and Reduce Motion
//!   hold it as they hold the clouds. Each frame also has the time of the frame drawn before, so
//!   the motion vectors hold the sway.
//! - **What the gardens take out of the city** (`subtractions.rs`) is a pure plan. `swap.rs`
//!   applies it: the modules stay loaded and are hidden, the replacements stand in their places,
//!   all in one frame, and come back when the gardens go.
//! - **No hole** (`warming.rs`). That frame waits for the files and for the plants' render
//!   pipelines, which tiny unseen samples ask for first. A new look of the camera gives the city
//!   back until the pipelines for it are made.
//! - **`gt_*`.** `gt_settings` for the row; `gt_stream`'s budgeted scene residency does not fit
//!   per-species mesh and material handles shared by thousands of instances. Bevy supplies the
//!   rest: `VisibilityRange`, `ExtendedMaterial` and GPU preprocessing.

mod casting;
mod changing;
mod far;
#[cfg(test)]
mod far_tests;
#[cfg(test)]
mod first_picture_tests;
mod house_plants;
mod layout;
mod leaf_shadows;
mod planting;
mod preset;
#[cfg(test)]
mod shader_check;
mod shadow_maps;
mod subtractions;
mod swap;
#[cfg(test)]
mod swap_tests;
#[cfg(test)]
mod tests;
mod tiers;
mod warming;
mod wind;

use std::{fmt, path::PathBuf};

use af_home::time::{Day, day_of};
use bevy::{
    asset::{AssetEventSystems, AssetTrackingSystems, handle_internal_asset_events},
    camera::{CameraUpdateSystems, visibility::VisibilitySystems},
    ecs::system::SystemParam,
    pbr::{MaterialPlugin, PbrPlugin},
    prelude::*,
    tasks::{AsyncComputeTaskPool, Task, block_on, poll_once},
    transform::TransformSystems,
};
use gt_gpu::PipelineBacklog;
use gt_settings::{GameChoice, GameRow, GameRows, Settings};

pub(in crate::home) use self::house_plants::InHouse;
pub(in crate::home) use self::planting::{
    GardenDecoration, GardenRoot, bending_tree_bounds, is_soil_sheet,
};
#[cfg(test)]
pub(in crate::home) use self::planting::{InstalledPlant, installed_plants, swaying_tree_box};
pub(super) use self::swap::Fitted as FittedGarden;
pub(super) use self::warming::three_corners;
use self::{
    far::FarGreen,
    layout::{
        GardenError, GardenRelease, Tier, discover_gardens_folder, read_for_planting, species_file,
    },
    planting::{BedBeingPlanted, GardenChunk, GardenSpecies, MeshRequests, Stock},
    swap::{CloseLoad, Fitted, GardenScenes, LateSpecies, OutgoingBed, Superseded},
    tiers::ViewLines,
    warming::{PipelineSample, Warmth},
    wind::{BREEZE, GardenMaterial, GardenShader, Plants, SHADER_PATH, WindClock, add_wind_clock},
};
use super::active_eyes::ActiveEyes;
use crate::{
    AppState,
    graphics::StartupGraphics,
    home::{
        TableLight,
        art::{
            city::{self, CityRoot, FirstPictureHold, LoadingStep},
            glow::lamp_share,
            sky::{HomeCameraRiding, SkyPrepasses, WeatherClock},
            water::ShaderWatch,
        },
        driver::HomeGame,
        game_tab::GameTabRow,
        hud_alerts::HomeAlerts,
        hud_model::{Alert, AlertKind},
        table_light_consumers,
        text::HomeText,
    },
    settings_help::OpeningLines,
};

/// The Settings row's key: `game.gardens` in the settings file.
pub(super) const GARDENS_SETTING: &str = "gardens";
const AUTO: &str = "auto";
/// In playtests, allow late close meshes to arrive after the initial planting.
/// The player's loading screen waits for them and shows progress.
const CLOSE_WAIT_LIMIT_S: f32 = 4.0;

/// The Gardens row's choices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GardenChoice {
    Off,
    Low,
    High,
    Ultra,
}

/// A stored `game.gardens` value that names no quality.
#[derive(Clone, Debug, PartialEq, Eq)]
struct UnknownGardens(String);

impl fmt::Display for UnknownGardens {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(
            formatter,
            "the Gardens value {:?} is not auto, off, low, high or ultra",
            self.0
        )
    }
}

impl std::error::Error for UnknownGardens {}

impl GardenChoice {
    /// The row's order.
    const ALL: [Self; 4] = [Self::Off, Self::Low, Self::High, Self::Ultra];

    /// Full quality where the close meshes and their maps fit.
    const DEFAULT: Self = Self::Ultra;

    fn unchosen(graphics: StartupGraphics) -> Self {
        match graphics {
            // The release worker selects which species get each of these tiers.
            StartupGraphics::Minimum => Self::High,
            _ => Self::Ultra,
        }
    }

    /// The word the settings file stores for this choice.
    const fn word(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Low => "low",
            Self::High => "high",
            Self::Ultra => "ultra",
        }
    }

    /// The choice a stored `game.gardens` value names; a missing one is the default.
    fn from_setting(value: Option<&str>, unchosen: Self) -> Result<Self, UnknownGardens> {
        let Some(value) = value.filter(|value| *value != AUTO) else {
            return Ok(unchosen);
        };
        Self::ALL
            .into_iter()
            .find(|choice| choice.word() == value)
            .ok_or_else(|| UnknownGardens(value.to_owned()))
    }

    /// The meshes this choice loads and holds, where a species has them.
    fn held_tiers(self) -> &'static [Tier] {
        match self {
            Self::Off => &[],
            Self::Low => &[Tier::Distance],
            Self::High => &Tier::EVERY_PLANT,
            Self::Ultra => &Tier::EVERY_FORM,
        }
    }

    /// Whether far plants give way to the release's far shapes. Low culls its plants near and draws
    /// but one mesh of each.
    fn draws_far_shapes(self) -> bool {
        matches!(self, Self::High | Self::Ultra)
    }

    /// How hard the wind blows: Low holds the plants still.
    fn breeze(self) -> f32 {
        match self {
            Self::High | Self::Ultra => BREEZE,
            Self::Off | Self::Low => 0.0,
        }
    }

    /// The share of light that passes through the leaves of `species`, in every tier of it.
    fn leaf_light(self, release: &GardenRelease, species: &str) -> f32 {
        match self {
            Self::Ultra => release.leaf_light(species),
            Self::Off | Self::Low | Self::High => 0.0,
        }
    }
}

/// The recorded sun maps contain every plant from the full Ultra layout.
pub(super) fn matches_recording(stored: Option<&str>, graphics: StartupGraphics) -> bool {
    match GardenChoice::from_setting(stored, GardenChoice::unchosen(graphics)) {
        Ok(GardenChoice::Ultra) | Err(_) => {
            stored == Some("ultra") || graphics == StartupGraphics::Full
        }
        _ => false,
    }
}

/// What the Gardens row asks for this frame.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
struct GardenRow(GardenChoice);

/// Where this launch looks for the gardens. A test inserts its own before the game is built.
#[derive(Resource, Clone, Debug)]
struct GardenFolder(Result<PathBuf, GardenError>);

/// `CLOSE_WAIT_LIMIT_S`, in seconds; a test that waits for its own loads sets another.
#[derive(Resource, Clone, Copy, Debug)]
struct CloseWaitLimit(f32);

/// The most plant meshes that one picture plants or removes once the city shows. By the game's
/// measure of 28/12/2026 (2560x1440, 391,155 meshes: 0.7 to 0.9 µs a mesh to plan and spawn, 1.3
/// with all that follows in the picture) that adds 11 to 20 ms to a picture. A chunk goes in
/// whole; the installed city's largest holds 8,922 meshes.
const MESHES_PER_PICTURE: usize = 15_000;

/// What this picture may still plant or remove of the gardens' beds.
#[derive(Resource)]
struct Portion {
    /// The most meshes of a picture once the city shows; a test sets a small one.
    size: usize,
    /// The most meshes of this picture.
    limit: usize,
    taken: usize,
}

impl Default for Portion {
    fn default() -> Self {
        Self {
            size: MESHES_PER_PICTURE,
            limit: MESHES_PER_PICTURE,
            taken: 0,
        }
    }
}

impl Portion {
    fn open_for_a_picture(&mut self, limit: usize) {
        self.limit = limit;
        self.taken = 0;
    }

    /// Takes `meshes` from this picture's portion, or says that they wait for a later one. The
    /// first take of a picture is always granted, so that a chunk larger than the portion goes in
    /// a picture of its own.
    fn take(&mut self, meshes: usize) -> bool {
        let wanted = self.taken.saturating_add(meshes);
        let granted = meshes == 0 || self.taken == 0 || wanted <= self.limit;
        if granted {
            self.taken = wanted;
        }
        granted
    }

    fn taken(&self) -> usize {
        self.taken
    }
}

/// Behind the loading cover no picture is seen, so a bed goes in whole there.
fn open_the_portion(In(city_shows): In<bool>, mut portion: ResMut<Portion>) {
    let limit = if city_shows { portion.size } else { usize::MAX };
    portion.open_for_a_picture(limit);
}

/// The city child that holds the file requests open for this choice. It becomes a `GardenRoot`
/// only when we know which tiers to plant, so a pending check needs no throwaway plant entities.
#[derive(Component)]
pub(in crate::home) struct GardenBed(GardenChoice);

#[cfg(test)]
impl GardenBed {
    pub(in crate::home) fn fixture() -> Self {
        Self(GardenChoice::High)
    }
}

/// The release is checked again when switching between a reduced and a full layout.
enum ReleaseCheck {
    NotAsked,
    Checking(Task<Result<(GardenRelease, CloseLoad), GardenError>>),
    Ready(Box<GardenRelease>),
    Refused(GardenError),
}

/// Only fitted base models and replacement scenes can cross a layout change.
/// The new layout still checks every pin. Close forms have their own checks
/// and compression rules, and far groups depend on the exact placement set.
struct SharedFiles {
    manifest: [u8; 32],
    species: GardenSpecies,
    scenes: GardenScenes,
}

#[derive(Resource)]
struct GardenState {
    release: ReleaseCheck,
    shared: Option<SharedFiles>,
    /// Manual choices always use Full here, regardless of the texture budget.
    profile: StartupGraphics,
    /// The settings name a quality themselves: the default does not stand in for one.
    quality_stored: bool,
    /// An unknown Gardens value has been reported.
    warned_unknown: bool,
    /// The player has been told, on this visit to Home, why the gardens are not there.
    told_unavailable: bool,
    /// The bytes the gardens hold, once logged in this visit to Home.
    weighed: Option<swap::GardenBytes>,
    /// The choice whose fit the log has told last, until its files are let go.
    told_fit: Option<GardenChoice>,
    /// The alerts bar's line about the close meshes Ultra lacks, while it applies.
    close_line: Option<String>,
    /// That line has been put on the bar on this visit to Home.
    told_close: bool,
}

/// The gardens' `PostUpdate` chain: it sees the camera's look as this frame will draw it, and
/// swaps before Bevy decides what is visible.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct GardenSwap;

pub(in crate::home) fn add(app: &mut App, playtest: bool) {
    add_gardens_setting(app);
    leaf_shadows::add(app);
    if !app.world().contains_resource::<GardenFolder>() {
        app.insert_resource(GardenFolder(folder_to_read()));
    }
    if app.is_plugin_added::<PbrPlugin>() {
        app.add_plugins(MaterialPlugin::<GardenMaterial>::default());
        let shader = app.world().resource::<AssetServer>().load(SHADER_PATH);
        app.insert_resource(GardenShader(shader));
    } else {
        app.init_asset::<GardenMaterial>();
    }
    add_wind_clock(app);
    add_planting(app, playtest);
    house_plants::add(app);
    app.add_systems(
        Update,
        read_the_gardens_row.before(swap::uproot_the_gardens),
    )
    .add_systems(
        Update,
        (
            tell_why_the_gardens_are_missing,
            tell_which_close_files_ultra_lacks,
        )
            .after(read_the_gardens_row)
            .run_if(resource_exists::<HomeText>)
            .run_if(in_state(AppState::Home)),
    );
    app.add_systems(
        PostUpdate,
        (
            follow_the_weather_clock,
            // A range rewritten this frame moves its chunk's reach.
            cull_far_chunks.after(planting::range_the_plants_anew),
        )
            .after(TransformSystems::Propagate)
            .before(VisibilitySystems::VisibilityPropagate)
            .run_if(in_state(AppState::Home)),
    )
    // In every state, as a frame without the gardens has to be told too; and after the
    // propagation, which decides what this frame shows.
    .add_systems(
        PostUpdate,
        note_whether_the_plants_sway.after(VisibilitySystems::VisibilityPropagate),
    );
}

/// The gardens folder this build reads. A test names its own: what is installed on the machine
/// that runs the tests must not decide them, now that the default plants it.
fn folder_to_read() -> Result<PathBuf, GardenError> {
    if cfg!(test) {
        return Err(GardenError::MissingFolder(PathBuf::from("no test folder")));
    }
    discover_gardens_folder()
}

/// The gardens' resources, and the systems that read the release, plant it, fit it into the city
/// and take it away again, as `GardenRow` asks.
fn add_planting(app: &mut App, playtest: bool) {
    shadow_maps::add(app);
    ShaderWatch::<Plants>::add_to(app);
    app.insert_resource(GardenRow(GardenChoice::DEFAULT))
        .insert_resource(GardenState {
            release: ReleaseCheck::NotAsked,
            shared: None,
            profile: StartupGraphics::Full,
            quality_stored: false,
            warned_unknown: false,
            told_unavailable: false,
            weighed: None,
            told_fit: None,
            close_line: None,
            told_close: false,
        })
        .insert_resource(CloseWaitLimit(if playtest {
            CLOSE_WAIT_LIMIT_S
        } else {
            f32::INFINITY
        }))
        .init_resource::<StartupGraphics>()
        .init_resource::<CloseLoad>()
        .init_resource::<LateSpecies>()
        .init_resource::<GardenSpecies>()
        .init_resource::<Portion>()
        .init_resource::<FarGreen>()
        .init_resource::<GardenScenes>()
        .init_resource::<Warmth>()
        .init_resource::<casting::TwinsAtHand>()
        .init_resource::<ViewLines>()
        // The city's streaming adds the plugin that counts; without a renderer the count stays 0.
        .init_resource::<PipelineBacklog>()
        .init_resource::<FirstPictureHold>()
        // The city writes them to the log with the graphics memory; twice adding is harmless.
        .add_message::<city::MemoryMoment>()
        // Keep the material label before Bevy drops the GLB scene, even if Home
        // was left while the file was loading.
        .add_systems(
            PreUpdate,
            (
                // Retire handles from a different release before asset tracking.
                // A same-frame load in Update can otherwise revive an old label.
                finish_the_check
                    .run_if(in_state(AppState::Home))
                    .run_if(gardens_wanted),
                // A fitted garden can still be waiting for late close
                // meshes. Their material labels must survive the first read.
                planting::retain_species_surfaces,
            )
                .chain()
                .after(handle_internal_asset_events)
                .before(AssetTrackingSystems),
        )
        // In every state: Off chosen in battle lets go of the files there.
        .add_systems(
            Update,
            (
                swap::uproot_the_gardens.run_if(clear_previous_planting),
                drop_the_files.run_if(clear_previous_planting),
                restart_the_close_try.run_if(not(ultra_chosen)),
                drop_the_close_files.run_if(not(ultra_chosen)),
            )
                .chain(),
        )
        .add_systems(
            Update,
            (
                ask_for_the_release.run_if(gardens_wanted),
                uproot_changed_gardens,
                swap::uproot_the_unfinished.run_if(city::stopped),
                city::ready.pipe(open_the_portion),
                swap::load_the_close_files
                    .run_if(gardens_standing)
                    .run_if(ultra_chosen)
                    .run_if(not(any_with_component::<GardenRoot>)),
                swap::bring_in_the_late
                    .run_if(gardens_standing)
                    .run_if(ultra_chosen),
                read_the_far_files.run_if(gardens_standing),
                (
                    swap::take_over_the_city.run_if(not(any_with_component::<Superseded>)),
                    lay_out_the_bed.run_if(not(any_with_component::<GardenRoot>)),
                    plant_the_gardens,
                )
                    .chain()
                    .run_if(gardens_standing)
                    .run_if(city::drawn),
                // After the planting, which so has the portion first: the city is without its
                // gardens until the next bed is whole, while the one that goes is hidden.
                swap::remove_the_uprooted,
                // Fitting requires all held surfaces to have been adopted. A new quality or
                // a replant removes the fitted root before new requests are made, but for the
                // one that brings in the late meshes: its bed stays beside the next.
                adopt_the_surfaces.run_if(
                    not(any_with_component::<Fitted>).or_else(any_with_component::<OutgoingBed>),
                ),
            )
                .chain()
                .after(drop_the_close_files)
                .run_if(in_state(AppState::Home)),
        )
        .configure_sets(
            PostUpdate,
            GardenSwap
                // Both change what pipelines the camera needs: a swap made before them would
                // draw a frame with a hole.
                .after(SkyPrepasses)
                .after(HomeCameraRiding)
                .after(TransformSystems::Propagate)
                .before(VisibilitySystems::VisibilityPropagate),
        )
        .add_systems(
            PostUpdate,
            (
                measure_the_picture.after(CameraUpdateSystems),
                planting::range_the_plants_anew.run_if(resource_changed::<ViewLines>),
                swap::refuse_a_broken_shader.run_if(gardens_standing),
                warming::keep_warm,
                swap::fit_the_gardens.run_if(any_with_component::<GardenBed>),
                swap::tell_the_fit.run_if(any_with_component::<Fitted>),
                swap::show_the_gardens,
                // Bevy looks for changed materials after the asset events: a swap made later
                // would leave the old pipeline in the draw lists for a picture. And a twin is
                // compared with its plain material once the hour has written that one.
                casting::cast_only_near_the_camera
                    .after(light_the_plants)
                    .before(AssetEventSystems),
                changing::change_the_forms,
            )
                .chain()
                .in_set(GardenSwap)
                .run_if(in_state(AppState::Home)),
        )
        .add_systems(
            OnExit(AppState::Home),
            (swap::take_the_gardens_away, end_the_visit),
        )
        // In every state: Home's entry asks before the first frame there.
        .add_systems(
            PostUpdate,
            hold_the_first_picture.after(swap::show_the_gardens),
        )
        // After every adoption in `Update`, so that no surface is drawn with another hour's glow,
        // and before this frame's material changes are published.
        .add_systems(
            PostUpdate,
            light_the_plants
                .in_set(table_light_consumers())
                .before(AssetEventSystems)
                .run_if(resource_exists::<TableLight>),
        );
}

/// Registers the Game tab's Gardens row in its place.
fn add_gardens_setting(app: &mut App) {
    app.init_resource::<StartupGraphics>()
        .init_resource::<OpeningLines>()
        .add_systems(
            Startup,
            register_gardens_setting
                .in_set(GameTabRow::Gardens)
                .run_if(resource_exists::<GameRows>)
                .run_if(resource_exists::<HomeText>),
        );
}

fn register_gardens_setting(
    text: Res<HomeText>,
    graphics: Res<StartupGraphics>,
    mut rows: ResMut<GameRows>,
    mut tips: ResMut<OpeningLines>,
) {
    rows.register_game_row(gardens_row(&text))
        .unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
    if *graphics <= StartupGraphics::Compact {
        tips.set(
            GARDENS_SETTING,
            GardenChoice::Ultra.word(),
            Some(text.line("gardens.ultra_memory")),
        );
    }
}

/// Mark the same default the renderer will use when the player has made no choice.
fn gardens_row(text: &HomeText) -> GameRow {
    let choice = |value: &str| GameChoice {
        value: value.to_owned(),
        label: text.line(&format!("gardens.quality.{value}")).to_owned(),
    };
    GameRow {
        key: GARDENS_SETTING.to_owned(),
        label: text.line("gardens.quality_label").to_owned(),
        choices: std::iter::once(AUTO)
            .chain(GardenChoice::ALL.map(GardenChoice::word))
            .map(choice)
            .collect(),
        default: AUTO.to_owned(),
    }
}

/// Reads the Gardens row; an unknown value is the default, and is reported once.
fn read_the_gardens_row(
    settings: Option<Res<Settings>>,
    graphics: Res<StartupGraphics>,
    mut state: ResMut<GardenState>,
    mut row: ResMut<GardenRow>,
    mut close: ResMut<CloseLoad>,
    mut species: ResMut<GardenSpecies>,
    mut scenes: ResMut<GardenScenes>,
) {
    let value = settings
        .as_deref()
        .and_then(|settings| settings.game_value(GARDENS_SETTING));
    let unchosen = GardenChoice::unchosen(*graphics);
    let named = GardenChoice::from_setting(value, unchosen);
    let quality_stored = value.is_some_and(|word| word != AUTO) && named.is_ok();
    if state.quality_stored != quality_stored {
        state.quality_stored = quality_stored;
    }
    let choice = named.unwrap_or_else(|unknown| {
        if !state.warned_unknown {
            state.warned_unknown = true;
            warn!("Home gardens: {unknown}; Gardens falls back to {unchosen:?}");
        }
        unchosen
    });
    let profile = if quality_stored {
        StartupGraphics::Full
    } else {
        *graphics
    };
    // Two choices can use the same renderer but different plants and files. Clear
    // the old bed and pending reads before asking for the other layout, even on
    // a direct switch from Auto to Ultra. A refused release stays refused.
    if choice != GardenChoice::Off && state.profile != profile {
        state.shared = match (&state.release, state.told_fit) {
            (ReleaseCheck::Ready(release), Some(previous)) => {
                let mut shared = std::mem::take(&mut *species);
                shared.0.retain(|(tier, name), _| {
                    previous.held_tiers().contains(tier)
                        && choice.held_tiers().contains(tier)
                        && preset::base_tiers(profile, name).contains(tier)
                });
                Some(SharedFiles {
                    manifest: release.manifest,
                    species: shared,
                    scenes: std::mem::take(&mut *scenes),
                })
            }
            _ => None,
        };
        state.profile = profile;
        if !matches!(state.release, ReleaseCheck::Refused(_)) {
            state.release = ReleaseCheck::NotAsked;
            state.weighed = None;
            *close = CloseLoad::default();
        }
    }
    row.set_if_neq(GardenRow(choice));
}

fn gardens_wanted(row: Res<GardenRow>) -> bool {
    row.0 != GardenChoice::Off
}

fn ultra_chosen(row: Res<GardenRow>) -> bool {
    row.0 == GardenChoice::Ultra
}

/// Keep the loading cover from opening on the original city even before
/// the first Home update can ask for the release.
fn gardens_standing(row: Res<GardenRow>, state: Res<GardenState>) -> bool {
    row.0 != GardenChoice::Off && !matches!(state.release, ReleaseCheck::Refused(_))
}

/// A new layout invalidates the previous bed even if both use the same quality.
fn clear_previous_planting(row: Res<GardenRow>, state: Res<GardenState>) -> bool {
    matches!(state.release, ReleaseCheck::NotAsked) || !gardens_standing(row, state)
}

/// Read the same files and shader samples that the first picture is waiting for.
/// The splash also runs in headless tests without the gardens plugin.
#[derive(SystemParam)]
pub(crate) struct GardenLoading<'w, 's> {
    state: Option<Res<'w, GardenState>>,
    row: Option<Res<'w, GardenRow>>,
    species: Option<Res<'w, GardenSpecies>>,
    samples: Query<'w, 's, (), With<PipelineSample>>,
    shaders: city::CityShaders<'w>,
}

impl GardenLoading<'_, '_> {
    pub(crate) fn step(&self) -> LoadingStep {
        if self.state.as_ref().is_some_and(|s| {
            matches!(
                s.release,
                ReleaseCheck::NotAsked | ReleaseCheck::Checking(_)
            )
        }) {
            return LoadingStep::CheckingGardens;
        }
        if !self.samples.is_empty() {
            return LoadingStep::GardenShaders(self.shaders.pending());
        }
        if let (Some(row), Some(species)) = (&self.row, &self.species) {
            let (done, total) = species.surface_progress(row.0);
            if done < total {
                return LoadingStep::PlantSurfaces(done, total);
            }
        }
        LoadingStep::Gardens
    }
}

/// Holds the city back from Home's first picture while wanted gardens have yet to stand in it.
fn hold_the_first_picture(
    row: Res<GardenRow>,
    state: Res<GardenState>,
    fitted: Query<(), With<Fitted>>,
    mut hold: ResMut<FirstPictureHold>,
) {
    let missing = gardens_standing(row, state) && fitted.is_empty();
    hold.set_if_neq(FirstPictureHold(missing));
}

/// Drop the old planting and samples. Off and a refused release also
/// release any files held over for the next layout.
fn drop_the_files(
    mut commands: Commands,
    row: Res<GardenRow>,
    mut state: ResMut<GardenState>,
    (mut species, mut late): (ResMut<GardenSpecies>, ResMut<LateSpecies>),
    mut far: ResMut<FarGreen>,
    mut scenes: ResMut<GardenScenes>,
    samples: Query<Entity, With<PipelineSample>>,
) {
    // A check left by a cancelled Ultra choice must not validate a subsequent visit.
    if row.0 == GardenChoice::Off && matches!(state.release, ReleaseCheck::Checking(_)) {
        state.release = ReleaseCheck::NotAsked;
    }
    if state.shared.is_some()
        && (row.0 == GardenChoice::Off || matches!(&state.release, ReleaseCheck::Refused(_)))
    {
        state.shared = None;
    }
    if state.told_fit.is_some() {
        state.told_fit = None;
    }
    for sample in &samples {
        commands.entity(sample).despawn();
    }
    if !species.is_empty() {
        species.0.clear();
    }
    if !late.0.is_empty() {
        late.0.0.clear();
    }
    if !far.is_empty() {
        far.let_go();
    }
    if !scenes.0.is_empty() {
        scenes.0.clear();
    }
}

/// While Ultra is not chosen: its next choice has the whole limit, for what was late too.
fn restart_the_close_try(
    mut state: ResMut<GardenState>,
    mut load: ResMut<CloseLoad>,
    mut species: ResMut<GardenSpecies>,
    mut late: ResMut<LateSpecies>,
) {
    load.restart_the_wait();
    swap::wait_for_the_late_again(&mut state.release, &mut species, &mut late);
}

/// While Ultra is not chosen: lets go of the close meshes, the middle forms and the samples that
/// draw them.
fn drop_the_close_files(
    mut commands: Commands,
    mut species: ResMut<GardenSpecies>,
    samples: Query<(Entity, &PipelineSample)>,
) {
    if !species.has_close_meshes() {
        return;
    }
    for (sample, _) in samples
        .iter()
        .filter(|(_, sample)| sample.draws(Tier::Close) || sample.draws(Tier::Middle))
    {
        commands.entity(sample).despawn();
    }
    species.drop_close();
}

fn end_the_visit(
    mut state: ResMut<GardenState>,
    mut load: ResMut<CloseLoad>,
    mut species: ResMut<GardenSpecies>,
    mut late: ResMut<LateSpecies>,
) {
    load.restart_the_wait();
    swap::wait_for_the_late_again(&mut state.release, &mut species, &mut late);
    state.told_unavailable = false;
    state.weighed = None;
    state.told_fit = None;
    state.told_close = false;
}

/// While gardens are asked for and the release is refused, puts one line on Home's alerts bar,
/// once a visit: the player can click it away like any alert. Off takes it off the bar. Gardens
/// that were never installed are not missed by a player who stored no quality.
fn tell_why_the_gardens_are_missing(
    row: Res<GardenRow>,
    text: Res<HomeText>,
    game: Option<Res<HomeGame>>,
    alerts: Option<ResMut<HomeAlerts>>,
    mut state: ResMut<GardenState>,
) {
    let (Some(game), Some(mut alerts)) = (game, alerts) else {
        return;
    };
    let ReleaseCheck::Refused(error) = &state.release else {
        return;
    };
    let line = text.line(&format!("gardens.unavailable.{}", error.refusal()));
    let never_installed = matches!(error, GardenError::MissingFolder(_));
    if row.0 == GardenChoice::Off || (never_installed && !state.quality_stored) {
        take_off_the_bar(&mut alerts, line);
        state.told_unavailable = false;
    } else if !state.told_unavailable {
        state.told_unavailable = true;
        raise_the_line_once(&mut alerts, line, day_of(game.sim.tick()));
    }
}

/// While Ultra is chosen and lacks a close mesh, puts one line about it on Home's alerts bar, once
/// a visit: the player can click it away, and it comes back with the next visit or Month. Leaving
/// Ultra takes it off the bar.
fn tell_which_close_files_ultra_lacks(
    row: Res<GardenRow>,
    text: Res<HomeText>,
    game: Option<Res<HomeGame>>,
    alerts: Option<ResMut<HomeAlerts>>,
    mut state: ResMut<GardenState>,
) {
    let (Some(game), Some(mut alerts)) = (game, alerts) else {
        return;
    };
    let state = &mut *state;
    let line = match &state.release {
        ReleaseCheck::Ready(release) if row.0 == GardenChoice::Ultra => close_line(release, &text),
        _ => None,
    };
    if state.close_line != line {
        if let Some(stale) = &state.close_line {
            take_off_the_bar(&mut alerts, stale);
        }
        state.close_line = line;
        state.told_close = false;
    }
    if let Some(line) = &state.close_line
        && !state.told_close
    {
        state.told_close = true;
        raise_the_line_once(&mut alerts, line, day_of(game.sim.tick()));
    }
}

/// The one line for every close mesh the release has lost: the first file by species, and how many
/// more there are.
fn close_line(release: &GardenRelease, text: &HomeText) -> Option<String> {
    let mut lost = release.lost_close().keys();
    let first = species_file(Tier::Close, lost.next()?);
    let more = lost.count();
    let files = if more == 0 {
        first
    } else {
        text.line("gardens.close_more_files")
            .replace("{file}", &first)
            .replace("{more}", &more.to_string())
    };
    Some(
        text.line("gardens.close_unavailable")
            .replace("{file}", &files),
    )
}

/// Gives up the close mesh of `species` for what is wrong with its file, and says so in the log.
fn give_up_close(release: &mut GardenRelease, species: &str, why: GardenError) {
    log_lost_close(species, &why);
    release.lose_close(species, why);
}

/// Gives up the middle form of `species` for what is wrong with its file, and says so in the log.
fn give_up_middle(release: &mut GardenRelease, species: &str, why: &GardenError) {
    log_lost_middle(species, why);
    release.lose_middle(species);
}

fn log_lost_middle(species: &str, why: &GardenError) {
    warn!(
        "Home: garden middle form unavailable file={} reason={}: {why}",
        species_file(Tier::Middle, species),
        why.refusal()
    );
}

fn log_lost_close(species: &str, why: &GardenError) {
    warn!(
        "Home: garden close mesh unavailable file={} reason={}: {why}",
        species_file(Tier::Close, species),
        why.refusal()
    );
}

/// Takes the alert that says `line` off the bar. The bar counts as changed only if it was there.
fn take_off_the_bar(alerts: &mut ResMut<HomeAlerts>, line: &str) {
    if let Some(index) = alerts.0.list().iter().position(|alert| alert.text == line) {
        alerts.0.take(index);
    }
}

/// Unless the bar has `line`, raises it as an alert of the HUD's prompt kind with no place to fly
/// to, logged as Home logs its alerts.
fn raise_the_line_once(alerts: &mut HomeAlerts, line: &str, day: Day) {
    if alerts.0.list().iter().any(|alert| alert.text == line) {
        return;
    }
    let alert = Alert {
        kind: AlertKind::Prompt,
        text: line.to_owned(),
        place: None,
        day,
    };
    info!("Home alert {}: {}", alert.kind.name(), alert.text);
    alerts.0.push(alert);
}

/// Starts the release check the first time the gardens are wanted.
fn ask_for_the_release(
    folder: Res<GardenFolder>,
    row: Res<GardenRow>,
    mut state: ResMut<GardenState>,
) {
    if !matches!(state.release, ReleaseCheck::NotAsked) {
        return;
    }
    state.release = match &folder.0 {
        Ok(path) => {
            let path = path.clone();
            let profile = state.profile;
            let ultra = row.0 == GardenChoice::Ultra;
            ReleaseCheck::Checking(AsyncComputeTaskPool::get().spawn(async move {
                let mut close = CloseLoad::default();
                let release = read_for_planting(&path, profile, |pins| {
                    if ultra {
                        close.start_maps(&path, pins);
                    }
                })?;
                Ok((release, close))
            }))
        }
        Err(error) => refused(error.clone()),
    };
}

fn finish_the_check(
    mut state: ResMut<GardenState>,
    mut species: ResMut<GardenSpecies>,
    mut scenes: ResMut<GardenScenes>,
    row: Res<GardenRow>,
    mut close: ResMut<CloseLoad>,
) {
    let ReleaseCheck::Checking(task) = &mut state.release else {
        return;
    };
    let Some(checked) = block_on(poll_once(task)) else {
        return;
    };
    let shared = state.shared.take();
    state.release = match checked {
        Ok((release, pending)) => {
            if row.0 == GardenChoice::Ultra {
                *close = pending;
            }
            if let Some(shared) = shared
                && shared.manifest == release.manifest
            {
                info!(
                    "Home gardens: reusing {} species models and {} replacement scenes",
                    shared.species.0.len(),
                    shared.scenes.0.len()
                );
                *species = shared.species;
                *scenes = shared.scenes;
            }
            log_what_the_check_left_out(&release);
            ReleaseCheck::Ready(Box::new(release))
        }
        Err(error) => refused(error),
    };
}

/// Says what the release check passed over: the close meshes without a line, the middle forms
/// with a bad file, and the files of the close meshes' folder that no species declares.
fn log_what_the_check_left_out(release: &GardenRelease) {
    for (species, why) in release.lost_close() {
        log_lost_close(species, why);
    }
    for (species, why) in release.faulty_middle() {
        log_lost_middle(species, why);
    }
    for file in release.stray_close() {
        warn!("Home: garden file ignored file={file}: no species declares it");
    }
}

/// The refused check, after logging why.
fn refused(error: GardenError) -> ReleaseCheck {
    warn!(
        "Home: gardens unavailable reason={}: {error}",
        error.refusal()
    );
    ReleaseCheck::Refused(error)
}

/// A change of quality cancels a pending planting as well as replacing a standing one.
fn uproot_changed_gardens(
    mut commands: Commands,
    row: Res<GardenRow>,
    gardens: Query<(Entity, &GardenBed)>,
) {
    for (entity, garden) in &gardens {
        if garden.0 != row.0 {
            swap::uproot(&mut commands, entity);
        }
    }
}

/// Asks for the far shapes' files as soon as the release is known: they come in while the city
/// loads, and planting waits for them.
fn read_the_far_files(
    state: Res<GardenState>,
    row: Res<GardenRow>,
    graphics: Res<StartupGraphics>,
    server: Res<AssetServer>,
    mut far: ResMut<FarGreen>,
) {
    if let ReleaseCheck::Ready(release) = &state.release
        && row.0.draws_far_shapes()
        && far.is_unread(release)
    {
        far.read_the_files(release, *graphics, &server);
    }
}

type BedsToPlant<'w, 's> =
    Query<'w, 's, (Entity, Has<BedBeingPlanted>), (With<GardenBed>, Without<OutgoingBed>)>;

/// What laying out a bed reads and writes besides the commands.
#[derive(SystemParam)]
struct Laying<'w, 's> {
    state: Res<'w, GardenState>,
    row: Res<'w, GardenRow>,
    wind: Res<'w, WindClock>,
    server: Res<'w, AssetServer>,
    meshes: ResMut<'w, Assets<Mesh>>,
    materials: ResMut<'w, Assets<GardenMaterial>>,
    species: ResMut<'w, GardenSpecies>,
    far: ResMut<'w, FarGreen>,
    cities: Query<'w, 's, Entity, With<CityRoot>>,
    /// The bed to plant into, and whether its planting has begun. One that is on its way out has
    /// its plants.
    beds: BedsToPlant<'w, 's>,
}

/// Lays the bed the row asks for under the city root: asks for the species meshes it holds, with
/// the wind and the light through the leaves the row asks for, and once every one is asked for
/// begins its planting. It waits for the far shapes' files.
fn lay_out_the_bed(mut commands: Commands, laying: Laying) {
    let Laying {
        state,
        row,
        wind,
        server,
        mut meshes,
        mut materials,
        mut species,
        mut far,
        cities,
        beds,
    } = laying;
    let (ReleaseCheck::Ready(release), Ok(city)) = (&state.release, cities.single()) else {
        return;
    };
    if row.0.draws_far_shapes() && !far.files_have_answered(&server) {
        return;
    }
    let (bed, begun) = beds.single().unwrap_or_else(|_| {
        MeshRequests {
            release,
            choice: row.0,
            clock: &wind.buffer,
            server: &server,
            materials: &mut materials,
            species: &mut species,
        }
        .every_species_meshes();
        far.ask(
            release,
            row.0,
            &wind.buffer,
            &server,
            &mut meshes,
            &mut materials,
        );
        let bed = commands.spawn((GardenBed(row.0), ChildOf(city))).id();
        (bed, false)
    });
    if begun || (row.0 == GardenChoice::Ultra && !species.ultra_meshes_ready(release, &meshes)) {
        return;
    }
    planting::begin(
        &mut commands,
        bed,
        BedBeingPlanted::new(release, row.0, &species),
    );
}

/// Plants into the bed as many chunks as this picture's portion still holds.
fn plant_the_gardens(
    mut commands: Commands,
    state: Res<GardenState>,
    species: Res<GardenSpecies>,
    far: Res<FarGreen>,
    lines: Res<ViewLines>,
    mut portion: ResMut<Portion>,
    mut beds: Query<(Entity, &mut BedBeingPlanted)>,
) {
    let ReleaseCheck::Ready(release) = &state.release else {
        return;
    };
    let stock = Stock {
        release,
        lines: *lines,
        species: &species,
        far: &far,
    };
    for (bed, mut being_planted) in &mut beds {
        being_planted.plant_a_portion(&mut commands, bed, &stock, &mut portion);
        planting::close_the_portion(&mut commands, bed);
    }
}

fn adopt_the_surfaces(
    mut species: ResMut<GardenSpecies>,
    surfaces: Res<Assets<StandardMaterial>>,
    mut materials: ResMut<Assets<GardenMaterial>>,
) {
    // With Gardens Off there is no fitted root to suppress this system. Leave the
    // resource ticks alone so the light and leaf systems can stay idle as well.
    if species.0.is_empty() {
        return;
    }
    planting::adopt_surfaces(&mut species, &surfaces, &mut materials);
}

/// Lights the plants' glow as the hour's daylight asks.
fn light_the_plants(
    light: Res<TableLight>,
    species: Res<GardenSpecies>,
    far: Res<FarGreen>,
    mut materials: ResMut<Assets<GardenMaterial>>,
    mut last_share: Local<Option<f32>>,
) {
    let share = lamp_share(light.daylight_pm);
    // Daytime and the darkest hours have a constant share. A new surface or a material
    // replacement still needs its glow even when the hour has not changed.
    if *last_share == Some(share)
        && !species.is_changed()
        && !far.is_changed()
        && !materials.is_changed()
    {
        return;
    }
    *last_share = Some(share);
    planting::light_the_glow(&species, share, &mut materials);
    far.light_the_glow(&species, share, &mut materials);
}

/// Notes the lines of the picture the active 3D camera draws into: the window's pixels times the
/// render scale, or a film's frame (`present.rs`). Without a camera or its size, or with a picture
/// of no height (a minimized window), the last stay.
fn measure_the_picture(cameras: Query<&Camera, With<Camera3d>>, mut lines: ResMut<ViewLines>) {
    let drawn = cameras
        .iter()
        .filter(|camera| camera.is_active)
        .find_map(Camera::physical_viewport_size);
    if let Some(size) = drawn
        && size.y > 0
    {
        lines.set_if_neq(ViewLines::of(size.y));
    }
}

/// Hands the weather clock's time to the gardens' shared buffer while their wind blows.
fn follow_the_weather_clock(
    row: Res<GardenRow>,
    weather: Res<WeatherClock>,
    mut wind: ResMut<WindClock>,
) {
    let seconds = weather.seconds();
    if row.0.breeze() > 0.0 && wind.seconds.to_bits() != seconds.to_bits() {
        wind.seconds = seconds;
    }
}

/// Tells the wind whether this frame shows swaying plants: the next one reports their sway only
/// if it did (`wind.rs`). The beds are asked, as an outgoing one shows its plants too.
fn note_whether_the_plants_sway(
    row: Res<GardenRow>,
    gardens: Query<&InheritedVisibility, With<GardenBed>>,
    mut wind: ResMut<WindClock>,
) {
    wind.sways = row.0.breeze() > 0.0 && gardens.iter().any(|shown| shown.get());
}

/// Hides each chunk that no active camera is within reach of.
fn cull_far_chunks(
    mut cameras: ActiveEyes,
    mut chunks: Query<(&GardenChunk, &GlobalTransform, &mut Visibility)>,
) {
    let (eyes, _) = cameras.sample();
    for (chunk, transform, mut visibility) in &mut chunks {
        let near = planting::chunk_in_reach(transform.translation(), chunk.reach_m, eyes);
        visibility.set_if_neq(if near {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}
