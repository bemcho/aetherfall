//! The workshop steam (FX-07): dense, tall steam over the four chimneys of the two workshops,
//! whose puffs climb and drift as it bends downwind. The Home weather pass marches it (`weather.rs`,
//! `assets/shaders/home_weather.wesl`); this module holds what only the steam needs.
//!
//! - **Vents.** `data/home/steam.ron`, in metres from the city root.
//! - **When.** While the Settings row "Workshop steam" (stored as `game.steam`) is Low or High and
//!   the city shows. It needs neither the sky nor the clouds. High is the default.
//! - **Size.** `plume_m` over each mouth, 90 m and 84 m, growing by `STEAM_SPREAD` mouth radii: the
//!   owner's choice from pictures (22/12/2026). The two plumes of a hall run into each other; the
//!   march lays one over the other, the nearer entry first.
//! - **By night.** The shader lights the steam from the moon and sky, cool, and by the mouths from
//!   the lit halls, a little warm, by shares of its own day light below 1: seen against the dark
//!   city and never brighter than by day. With no night the added light is exactly zero. The
//!   shares are the owner's softer night: the hour's own light stays where it is the brighter,
//!   which is everywhere for the first two thirds of the way into the night.
//! - **From above.** A camera that looks far down would see the chimneys through the whole height
//!   of their steam, so past the opening view's angle it thins with the camera's downward angle
//!   ([`thinning`]).
//! - **Cards.** The workshop modules still carry the card wisps of the old vats' steam, named
//!   `<vent>-wisp-NN`. The chimneys stand elsewhere, so those cards would hang in the air: each is
//!   hidden in the frame its scene brings it, before visibility is worked out, whatever the Settings
//!   row, the view, F3 or a battle. Off means no steam, and so does a pass that cannot draw yet, as
//!   while its shader compiles.
//! - **No silent failure.** The log says how many cards were hidden, and the steam walk checks the
//!   count; the render world logs the first frame it draws with steam in each visit.
//! - **`gt_*`.** None fits, as for the weather: the template has no volume render helper.

use std::{collections::BTreeSet, fmt};

use bevy::{
    camera::visibility::VisibilitySystems, ecs::system::SystemParam, prelude::*,
    render::render_resource::ShaderType,
};
use gt_settings::{GameChoice, GameRow, GameRows};
use serde::Deserialize;

use super::weather::{CompositeTarget, smoothstep};
use crate::home::{art::city::CityRoot, text::HomeText};

/// The Settings row's key: `game.steam` in the settings file.
pub(super) const STEAM_SETTING: &str = "steam";

const STEAM_RON: &str = include_str!("../../../../../data/home/steam.ron");

/// The shader's array of vents (`struct Steam`).
const MAX_VENTS: usize = 8;

/// The march's steps through each plume, at every tilt. Low's longer steps draw a smoother
/// column: `steam_keep` fades the puffs that they are too long to hold.
const LOW_STEPS: u32 = 24;
const HIGH_STEPS: u32 = 48;

/// The camera's downward angles, in degrees, between which the steam thins. The first is the
/// Table's opening view, which keeps the whole steam.
const THIN_FROM_DEG: f32 = 60.0;
const THIN_TO_DEG: f32 = 80.0;

/// From [`THIN_TO_DEG`] on: the share of the density that absorbs, so that the march still
/// measures the optical depth of the thick heart before it stops, and how much brighter the
/// steam is, so that it does not vanish into paving about as bright as itself: in the game's
/// pictures from 80 degrees at noon it did with 1.15, and was faint with 1.5. By night the paving
/// is dark and the shader fades the brightening out (`steam_above_light`).
const ABOVE_DENSITY: f32 = 0.3;
const ABOVE_LIGHT: f32 = 1.9;

// ---- The vents -------------------------------------------------------------------------------

/// One chimney's vent, in metres from the city root (+X east, +Z south, +Y up).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Vent {
    name: String,
    east_m: f32,
    south_m: f32,
    /// Height of the chimney's mouth.
    mouth_m: f32,
    /// Inner radius of the mouth.
    radius_m: f32,
    /// Height of the steam above the mouth.
    plume_m: f32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SteamFile {
    vents: Vec<Vent>,
}

/// Why the steam's data cannot be used.
#[derive(Debug)]
pub(super) enum SteamDataError {
    Syntax(ron::error::SpannedError),
    VentCount(usize),
    Unnamed { index: usize },
    DuplicateName(String),
    NotFinite { vent: String, field: &'static str },
    NotPositive { vent: String, field: &'static str },
}

impl fmt::Display for SteamDataError {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("steam.ron: ")?;
        match self {
            Self::Syntax(error) => write!(formatter, "{error}"),
            Self::VentCount(count) => {
                write!(formatter, "{count} vents, expected 1 to {MAX_VENTS}")
            }
            Self::Unnamed { index } => write!(formatter, "vent {index} has no name"),
            Self::DuplicateName(name) => write!(formatter, "two vents are named {name:?}"),
            Self::NotFinite { vent, field } => {
                write!(formatter, "{vent}: {field} is not a finite number")
            }
            Self::NotPositive { vent, field } => {
                write!(formatter, "{vent}: {field} must be above 0")
            }
        }
    }
}

impl std::error::Error for SteamDataError {}

impl Vent {
    fn check(&self) -> Result<(), SteamDataError> {
        let sizes = [("radius_m", self.radius_m), ("plume_m", self.plume_m)];
        let places = [
            ("east_m", self.east_m),
            ("south_m", self.south_m),
            ("mouth_m", self.mouth_m),
        ];
        if let Some(&(field, _)) = places.iter().chain(&sizes).find(|(_, v)| !v.is_finite()) {
            return Err(SteamDataError::NotFinite {
                vent: self.name.clone(),
                field,
            });
        }
        if let Some(&(field, _)) = sizes.iter().find(|(_, size)| *size <= 0.0) {
            return Err(SteamDataError::NotPositive {
                vent: self.name.clone(),
                field,
            });
        }
        Ok(())
    }

    fn uniform(&self) -> VentUniform {
        VentUniform {
            mouth: Vec4::new(self.east_m, self.mouth_m, self.south_m, self.radius_m),
            plume: Vec4::new(self.plume_m, 0.0, 0.0, 0.0),
        }
    }

    /// Whether `name` is one of this vent's card wisps: `<vent>-wisp-NN`.
    fn owns_card(&self, name: &str) -> bool {
        name.strip_prefix(self.name.as_str())
            .and_then(|rest| rest.strip_prefix("-wisp-"))
            .is_some_and(|number| {
                !number.is_empty() && number.bytes().all(|digit| digit.is_ascii_digit())
            })
    }
}

/// The vents of `data/home/steam.ron`: 1 to [`MAX_VENTS`], each checked.
#[derive(Resource, Clone, Debug, PartialEq)]
pub(super) struct SteamVents(Vec<Vent>);

impl SteamVents {
    fn parse(text: &str) -> Result<Self, SteamDataError> {
        let file: SteamFile = ron::from_str(text).map_err(SteamDataError::Syntax)?;
        if !(1..=MAX_VENTS).contains(&file.vents.len()) {
            return Err(SteamDataError::VentCount(file.vents.len()));
        }
        let mut names = BTreeSet::new();
        for (index, vent) in file.vents.iter().enumerate() {
            if vent.name.trim().is_empty() {
                return Err(SteamDataError::Unnamed { index });
            }
            if !names.insert(vent.name.as_str()) {
                return Err(SteamDataError::DuplicateName(vent.name.clone()));
            }
            vent.check()?;
        }
        Ok(Self(file.vents))
    }

    /// What the pass marches of the shipped vents at `quality`, which must not be Off.
    #[cfg(test)]
    pub(super) fn builtin_march(quality: SteamQuality) -> SteamMarch {
        Self::parse(STEAM_RON)
            .expect("the shipped steam.ron")
            .march(quality)
            .expect("a quality that marches")
    }

    fn owns_card(&self, name: &str) -> bool {
        self.0.iter().any(|vent| vent.owns_card(name))
    }

    fn uniform(&self, steps: u32) -> SteamUniform {
        let mut vents = [VentUniform::default(); MAX_VENTS];
        for (slot, vent) in vents.iter_mut().zip(&self.0) {
            *slot = vent.uniform();
        }
        SteamUniform {
            counts: UVec4::new(self.0.len() as u32, steps, 0, 0),
            vents,
            thinning: WHOLE,
        }
    }

    /// What the pass marches at `quality`; nothing when Off.
    pub(super) fn march(&self, quality: SteamQuality) -> Option<SteamMarch> {
        let budget = quality.budget()?;
        Some(SteamMarch {
            quality,
            downscale: budget.downscale,
            uniform: self.uniform(budget.steps),
        })
    }
}

// ---- The quality row -------------------------------------------------------------------------

/// The Workshop steam row's choices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SteamQuality {
    Off,
    Low,
    High,
}

/// The target's divisor of the window on each axis, and the steps through each plume.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct SteamBudget {
    pub(super) downscale: u32,
    pub(super) steps: u32,
}

/// A stored `game.steam` value that names no quality.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct UnknownSteam(String);

impl fmt::Display for UnknownSteam {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(
            formatter,
            "the Workshop steam value {:?} is not off, low or high",
            self.0
        )
    }
}

impl std::error::Error for UnknownSteam {}

impl SteamQuality {
    pub(super) const DEFAULT: Self = Self::High;

    /// The quality a stored `game.steam` value names; a missing one is the default.
    pub(super) fn from_setting(value: Option<&str>) -> Result<Self, UnknownSteam> {
        match value {
            None => Ok(Self::DEFAULT),
            Some("off") => Ok(Self::Off),
            Some("low") => Ok(Self::Low),
            Some("high") => Ok(Self::High),
            Some(other) => Err(UnknownSteam(other.to_owned())),
        }
    }

    pub(super) fn budget(self) -> Option<SteamBudget> {
        match self {
            Self::Off => None,
            Self::Low => Some(SteamBudget {
                downscale: 4,
                steps: LOW_STEPS,
            }),
            Self::High => Some(SteamBudget {
                downscale: 2,
                steps: HIGH_STEPS,
            }),
        }
    }
}

// ---- From above ------------------------------------------------------------------------------

/// [`thinning`] of a camera that sees the whole steam.
const WHOLE: Vec4 = Vec4::new(0.0, 0.0, 1.0, 1.0);

/// How a camera that looks `down_rad` below level sees the steam: in x how far it has gone over
/// to the view from above, in y nothing, in z the share of the density that absorbs and in w the
/// brightness of the steam. [`WHOLE`] up to [`THIN_FROM_DEG`]; from [`THIN_TO_DEG`] on all the
/// way over, with [`ABOVE_DENSITY`] and [`ABOVE_LIGHT`]; smooth between, so a tilting camera
/// sees no jump.
///
/// From above the march's shader also weighs what the steam covers by its optical depth
/// (`steam_veil`). One weight on the composited layer cannot: straight down the plume is opaque
/// all over, so a share of it is an even grey veil in which no puff shows. High's steps hold the
/// puffs; Low's longer ones draw them softer.
fn thinning(down_rad: f32) -> Vec4 {
    let far = smoothstep(THIN_FROM_DEG, THIN_TO_DEG, down_rad.to_degrees());
    let above = Vec4::new(1.0, 0.0, ABOVE_DENSITY, ABOVE_LIGHT);
    WHOLE.lerp(above, far)
}

// ---- What the march reads --------------------------------------------------------------------

/// A vent in the march's terms. Keep in step with `struct Vent` in `home_weather.wesl`.
#[derive(ShaderType, Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct VentUniform {
    /// East, up and south of the mouth from the city root, and the mouth's radius.
    mouth: Vec4,
    /// The plume's height above the mouth; the rest unused.
    plume: Vec4,
}

/// Keep in step with `struct Steam` in `home_weather.wesl`. The default holds no vent.
#[derive(ShaderType, Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct SteamUniform {
    /// Vents in use, march steps through each, and 1 where nothing tonemaps the picture, so the
    /// march converts the finished steam for the blend; the last is unused.
    counts: UVec4,
    vents: [VentUniform; MAX_VENTS],
    /// [`thinning`].
    thinning: Vec4,
}

impl SteamUniform {
    /// The same vents for a view whose camera looks along the unit vector `forward` and whose
    /// composite blends into `target`: thinned as that camera sees them and, where no tonemapping
    /// follows, told to convert the steam for the blend (`steam_for_display`).
    pub(super) fn for_view(mut self, forward: Vec3, target: CompositeTarget) -> Self {
        let down_rad = (-forward.y).clamp(-1.0, 1.0).asin();
        self.thinning = thinning(down_rad);
        self.counts.z = u32::from(target == CompositeTarget::Display);
        self
    }
}

/// The steam one frame of the pass marches.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct SteamMarch {
    pub(super) quality: SteamQuality,
    pub(super) downscale: u32,
    pub(super) uniform: SteamUniform,
}

impl SteamMarch {
    pub(super) fn vent_count(&self) -> u32 {
        self.uniform.counts.x
    }
}

/// Whether the city the chimneys stand in shows: a visible city root.
#[derive(SystemParam)]
pub(super) struct ShownCity<'w, 's> {
    roots: Query<'w, 's, &'static Visibility, With<CityRoot>>,
}

impl ShownCity<'_, '_> {
    pub(super) fn shows(&self) -> bool {
        self.roots
            .iter()
            .any(|visibility| *visibility != Visibility::Hidden)
    }
}

// ---- The card wisps ----------------------------------------------------------------------------

pub(super) fn add(app: &mut App) {
    add_steam_setting(app);
    let vents = SteamVents::parse(STEAM_RON)
        .unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
    app.insert_resource(vents);
    add_card_hiding(app);
}

/// Every frame, in every state: a module's scene may arrive at any time.
fn add_card_hiding(app: &mut App) {
    app.add_systems(
        PostUpdate,
        hide_vent_cards.before(VisibilitySystems::VisibilityPropagate),
    );
}

/// Registers the Game tab's Workshop steam row in the first frame, after every startup row (the
/// Clouds and Gardens rows included), so the tab keeps its order whichever plugin comes first.
fn add_steam_setting(app: &mut App) {
    // `and_then` short-circuits: `run_once` is not used up before the row can be registered.
    app.add_systems(
        First,
        register_steam_setting.run_if(
            resource_exists::<GameRows>
                .and_then(resource_exists::<HomeText>)
                .and_then(run_once),
        ),
    );
}

fn register_steam_setting(text: Res<HomeText>, mut rows: ResMut<GameRows>) {
    rows.register_game_row(steam_row(&text))
        .unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
}

/// The Game tab's "Workshop steam" row: Off, Low and High, High by default.
fn steam_row(text: &HomeText) -> GameRow {
    let choice = |value: &str| GameChoice {
        value: value.to_owned(),
        label: text.line(&format!("steam.quality.{value}")).to_owned(),
    };
    GameRow {
        key: STEAM_SETTING.to_owned(),
        label: text.line("steam.quality_label").to_owned(),
        choices: ["off", "low", "high"].map(choice).to_vec(),
        default: "high".to_owned(),
    }
}

/// Hides the vents' card wisps as their names appear. Nothing shows them again.
fn hide_vent_cards(
    mut commands: Commands,
    vents: Res<SteamVents>,
    names: Query<(Entity, &Name), Added<Name>>,
) {
    let mut hidden = 0;
    for (card, name) in &names {
        if vents.owns_card(name.as_str()) {
            commands.entity(card).try_insert(Visibility::Hidden);
            hidden += 1;
        }
    }
    if hidden > 0 {
        info!("Home steam: hid {hidden} vent cards");
    }
}

/// The march's geometry and curves in Rust, for the tests: `home_weather.wesl`'s functions of the
/// same names. A change on one side belongs on the other.
#[cfg(test)]
pub(super) mod shader_mirror {
    use bevy::prelude::*;

    use super::{Vent, smoothstep};

    pub(crate) const BANK_WIND: Vec3 = Vec3::new(1.17, 0.0, -0.43);
    pub(crate) const STEAM_RISE_MS: f32 = 4.2;
    pub(crate) const STEAM_SPREAD: f32 = 7.0;
    const STEAM_LEAN_AT_MOUTH: f32 = 0.55;
    pub(crate) const STEAM_GUST_SHARE: f32 = 0.14;
    const STEAM_GUST_S: f32 = 13.0;
    pub(crate) const STEAM_SWAY_M: f32 = 5.0;
    const STEAM_SWAY_S: f32 = 7.0;
    const STEAM_SWAY_CROSS_S: f32 = 11.0;
    pub(crate) const STEAM_SWAY_CROSS_SHARE: f32 = 0.6;
    const STEAM_CORE: f32 = 0.55;
    const STEAM_BOUND_SHARE: f32 = 1.6;
    const STEAM_TILE: f32 = 10.5;
    const STEAM_FINE_TILE: f32 = 0.4;
    const STEAM_FINE_RISE_MS: f32 = 1.3;
    const STEAM_ROUND_CELLS: f32 = 8.0;
    const STEAM_WISP_CELLS: f32 = 11.0;
    const STEAM_ROUND_MEAN: f32 = 0.481;
    const STEAM_WISP_MEAN: f32 = 0.478;
    const STEAM_WANDER_MEAN: f32 = 0.5;
    const STEAM_OWN_SHIFT: f32 = 0.013;
    const STEAM_PUFF_BIG: f32 = 1.7;
    const STEAM_PUFF_FINE: f32 = 1.1;
    const STEAM_WANDER: f32 = 0.5;
    const STEAM_MOUTH_PUFF: f32 = 0.7;
    const STEAM_BROKEN_FROM: f32 = 0.15;
    const STEAM_BROKEN_TO: f32 = 0.85;
    const STEAM_BROKEN_LOW: f32 = 0.3;
    const STEAM_BROKEN_RISE: f32 = 0.14;
    const STEAM_BROKEN_HIGH: f32 = 0.66;
    const STEAM_LEVEL_MEAN: f32 = 0.5;
    const STEAM_BREAKS_BIG: f32 = 0.9;
    const STEAM_BREAKS_FINE: f32 = 0.5;
    const STEAM_BREAKS_WANDER: f32 = 0.4;
    pub(crate) const STEAM_EXTINCTION: f32 = 0.34;
    pub(crate) const STEAM_MOUTH_THICK: f32 = 1.6;
    const STEAM_MOUTH_THICK_TO: f32 = 0.3;
    const STEAM_THINNING: f32 = 0.6;
    const STEAM_MOUTH_FADE_M: f32 = 1.5;
    const STEAM_TOP_FADE: f32 = 0.6;
    const STEAM_CROWN: f32 = 1.2;
    const STEAM_CREVICE: f32 = 0.6;
    const STEAM_CROWN_BIG: f32 = 2.2;
    const STEAM_CROWN_FINE: f32 = 1.4;
    pub(crate) const STEAM_SIDE: f32 = 0.45;
    pub(crate) const STEAM_PROBE_RADII: f32 = 0.5;
    const STEAM_WHITE: f32 = 1.2;
    const STEAM_WHITE_TO: f32 = 0.35;
    pub(crate) const STEAM_HEARTH_TO: f32 = 0.2;
    const STEAM_OPAQUE: f32 = 0.02;
    const STEAM_JITTER_WIDTH: f32 = 1.0;
    const STEAM_SHOWN_LINEAR: f32 = 1.047;
    const STEAM_SHOWN_SQUARE: f32 = 0.671;
    const STEAM_SHOWN_CUBE: f32 = 0.177;
    const STEAM_SHOWN_MAX: f32 = 1.65;
    pub(crate) const STEAM_BRIGHT_BEHIND: f32 = 0.7;
    const STEAM_VEIL_FROM: f32 = 0.8;
    const STEAM_VEIL_KNEE: f32 = 3.0;
    const STEAM_VEIL_TO: f32 = 9.0;
    pub(crate) const STEAM_VEIL_BODY: f32 = 0.4;
    pub(crate) const STEAM_VEIL_CORE: f32 = 0.08;
    /// The colours of the steam's light, and the shader's night tint.
    pub(crate) const STEAM_AMBIENT: Vec3 = Vec3::new(0.24, 0.255, 0.29);
    pub(crate) const STEAM_SUNLIGHT: Vec3 = Vec3::new(0.62, 0.54, 0.45);
    pub(crate) const STEAM_MOON_SHARE: Vec3 = Vec3::new(0.20, 0.24, 0.30);
    pub(crate) const STEAM_HEARTH_SHARE: Vec3 = Vec3::new(0.25, 0.215, 0.19);
    pub(crate) const NIGHT_TINT: Vec3 = Vec3::new(0.45, 0.55, 0.85);
    pub(crate) const LUMINANCE: Vec3 = Vec3::new(0.2126, 0.7152, 0.0722);
    /// The shader's `TAU`, `MIN_FALL` and `MIN_SLOPE`, listed with the march's constants.
    const TAU: f32 = std::f32::consts::TAU;
    const MIN_FALL: f32 = 0.00001;
    const MIN_SLOPE: f32 = 0.001;

    /// Every `const STEAM_...: f32` of the march shader, and its `TAU`, with the Rust value.
    pub(crate) const STEAM_CONSTANTS: [(&str, f32); 61] = [
        ("STEAM_RISE_MS", STEAM_RISE_MS),
        ("STEAM_SPREAD", STEAM_SPREAD),
        ("STEAM_LEAN_AT_MOUTH", STEAM_LEAN_AT_MOUTH),
        ("STEAM_GUST_SHARE", STEAM_GUST_SHARE),
        ("STEAM_GUST_S", STEAM_GUST_S),
        ("STEAM_SWAY_M", STEAM_SWAY_M),
        ("STEAM_SWAY_S", STEAM_SWAY_S),
        ("STEAM_SWAY_CROSS_S", STEAM_SWAY_CROSS_S),
        ("STEAM_SWAY_CROSS_SHARE", STEAM_SWAY_CROSS_SHARE),
        ("STEAM_CORE", STEAM_CORE),
        ("STEAM_BOUND_SHARE", STEAM_BOUND_SHARE),
        ("STEAM_TILE", STEAM_TILE),
        ("STEAM_FINE_TILE", STEAM_FINE_TILE),
        ("STEAM_FINE_RISE_MS", STEAM_FINE_RISE_MS),
        ("STEAM_ROUND_CELLS", STEAM_ROUND_CELLS),
        ("STEAM_WISP_CELLS", STEAM_WISP_CELLS),
        ("STEAM_ROUND_MEAN", STEAM_ROUND_MEAN),
        ("STEAM_WISP_MEAN", STEAM_WISP_MEAN),
        ("STEAM_WANDER_MEAN", STEAM_WANDER_MEAN),
        ("STEAM_OWN_SHIFT", STEAM_OWN_SHIFT),
        ("STEAM_PUFF_BIG", STEAM_PUFF_BIG),
        ("STEAM_PUFF_FINE", STEAM_PUFF_FINE),
        ("STEAM_WANDER", STEAM_WANDER),
        ("STEAM_MOUTH_PUFF", STEAM_MOUTH_PUFF),
        ("STEAM_BROKEN_FROM", STEAM_BROKEN_FROM),
        ("STEAM_BROKEN_TO", STEAM_BROKEN_TO),
        ("STEAM_BROKEN_LOW", STEAM_BROKEN_LOW),
        ("STEAM_BROKEN_RISE", STEAM_BROKEN_RISE),
        ("STEAM_BROKEN_HIGH", STEAM_BROKEN_HIGH),
        ("STEAM_LEVEL_MEAN", STEAM_LEVEL_MEAN),
        ("STEAM_BREAKS_BIG", STEAM_BREAKS_BIG),
        ("STEAM_BREAKS_FINE", STEAM_BREAKS_FINE),
        ("STEAM_BREAKS_WANDER", STEAM_BREAKS_WANDER),
        ("STEAM_EXTINCTION", STEAM_EXTINCTION),
        ("STEAM_MOUTH_THICK", STEAM_MOUTH_THICK),
        ("STEAM_MOUTH_THICK_TO", STEAM_MOUTH_THICK_TO),
        ("STEAM_THINNING", STEAM_THINNING),
        ("STEAM_MOUTH_FADE_M", STEAM_MOUTH_FADE_M),
        ("STEAM_TOP_FADE", STEAM_TOP_FADE),
        ("STEAM_CROWN", STEAM_CROWN),
        ("STEAM_CREVICE", STEAM_CREVICE),
        ("STEAM_CROWN_BIG", STEAM_CROWN_BIG),
        ("STEAM_CROWN_FINE", STEAM_CROWN_FINE),
        ("STEAM_SIDE", STEAM_SIDE),
        ("STEAM_PROBE_RADII", STEAM_PROBE_RADII),
        ("STEAM_WHITE", STEAM_WHITE),
        ("STEAM_WHITE_TO", STEAM_WHITE_TO),
        ("STEAM_HEARTH_TO", STEAM_HEARTH_TO),
        ("STEAM_OPAQUE", STEAM_OPAQUE),
        ("STEAM_JITTER_WIDTH", STEAM_JITTER_WIDTH),
        ("STEAM_SHOWN_LINEAR", STEAM_SHOWN_LINEAR),
        ("STEAM_SHOWN_SQUARE", STEAM_SHOWN_SQUARE),
        ("STEAM_SHOWN_CUBE", STEAM_SHOWN_CUBE),
        ("STEAM_SHOWN_MAX", STEAM_SHOWN_MAX),
        ("STEAM_BRIGHT_BEHIND", STEAM_BRIGHT_BEHIND),
        ("STEAM_VEIL_FROM", STEAM_VEIL_FROM),
        ("STEAM_VEIL_KNEE", STEAM_VEIL_KNEE),
        ("STEAM_VEIL_TO", STEAM_VEIL_TO),
        ("STEAM_VEIL_BODY", STEAM_VEIL_BODY),
        ("STEAM_VEIL_CORE", STEAM_VEIL_CORE),
        ("TAU", TAU),
    ];

    /// The lines of the shader's `steam_colour` that [`steam_colour`] repeats.
    pub(crate) const STEAM_COLOUR_SOURCE: &str = r"    let white = mix(STEAM_WHITE, 1.0, smoothstep(0.0, STEAM_WHITE_TO, s));
    let shade = mix(STEAM_CREVICE, STEAM_CROWN, crown);
    let ambient = STEAM_AMBIENT * weather.steam_light.y;
    let sun = STEAM_SUNLIGHT * weather.steam_light.x * sun_seen;
    let by_hour = lit((ambient + sun) * shade * white);
    let share = mix(STEAM_HEARTH_SHARE, STEAM_MOON_SHARE, smoothstep(0.0, STEAM_HEARTH_TO, s));
    let moonlit = (STEAM_AMBIENT + STEAM_SUNLIGHT * sun_seen) * share * shade * white;
    return by_hour + weather.steam_light.z * max(moonlit - by_hour, vec3<f32>(0.0));";

    /// The line of the shader's `steam_above_light` that [`steam_above_light`] repeats.
    pub(crate) const STEAM_ABOVE_LIGHT_SOURCE: &str =
        "return mix(weather.steam.thinning.w, 1.0, weather.steam_light.z);";

    /// The lines of the shader's march that light a point with [`steam_colour`],
    /// [`steam_in_the_evening`] and [`steam_above_light`].
    pub(crate) const STEAM_POINT_COLOUR_SOURCE: &str = r"        let by_hour = steam_colour((p.y - vent.mouth.y) / vent.plume.x, here.crown, sun_seen);
        let colour = steam_in_the_evening(by_hour) * steam_above_light();";

    /// The lines of the shader's `steam_in_the_evening` that [`steam_in_the_evening`] repeats.
    pub(crate) const STEAM_EVENING_SOURCE: &str = r"    let brightness = dot(colour, LUMINANCE);
    return mix(colour, brightness * weather.evening.rgb, weather.evening.w);";

    /// The lines of the shader's `steam_for_display` that [`steam_for_display`] repeats.
    pub(crate) const STEAM_FOR_DISPLAY_SOURCE: &str = r"    if front.a >= 1.0 {
        return front;
    }
    let mean = dot(front.rgb, vec3<f32>(1.0 / 3.0));
    let greys = steam_shown(vec3<f32>(mean, mean + front.a * STEAM_BRIGHT_BEHIND,
        STEAM_BRIGHT_BEHIND));
    return vec4<f32>(steam_shown(front.rgb), (greys.y - greys.x) / greys.z);";

    /// The end of the shader's `steam_along`: the finished steam is converted once, after the veil.
    pub(crate) const STEAM_FINISHED_SOURCE: &str = r"    let seen = steam_veil(front);
    if weather.steam.counts.z != 0u {
        return steam_for_display(seen);
    }
    return seen;";

    /// `light` as a puff's crown or crevice takes it at share `s` of the height, whiter at the
    /// mouth.
    pub(crate) fn shaded(light: Vec3, s: f32, crown: f32) -> Vec3 {
        let white = STEAM_WHITE.lerp(1.0, smoothstep(0.0, STEAM_WHITE_TO, s));
        let shade = STEAM_CREVICE.lerp(STEAM_CROWN, crown);
        light * shade * white
    }

    /// The linear colour of the steam at share `s` of its plume's height, under the light
    /// `light` (the sun's and the ambient shares, and how far into the night).
    pub(crate) fn steam_colour(s: f32, crown: f32, sun_seen: f32, light: Vec4) -> Vec3 {
        let ambient = STEAM_AMBIENT * light.y;
        let sun = STEAM_SUNLIGHT * light.x * sun_seen;
        let by_hour = shaded(ambient + sun, s, crown) * Vec3::ONE.lerp(NIGHT_TINT, light.z);
        let share = STEAM_HEARTH_SHARE.lerp(STEAM_MOON_SHARE, smoothstep(0.0, STEAM_HEARTH_TO, s));
        let moonlit = shaded(
            (STEAM_AMBIENT + STEAM_SUNLIGHT * sun_seen) * share,
            s,
            crown,
        );
        by_hour + light.z * (moonlit - by_hour).max(Vec3::ZERO)
    }

    /// `colour`, as bright as it is, in the evening sky's own colour as far as the hour is dusk.
    pub(crate) fn steam_in_the_evening(colour: Vec3, evening: Vec4) -> Vec3 {
        colour.lerp(colour.dot(LUMINANCE) * evening.truncate(), evening.w)
    }

    /// How much brighter the view from above shows the steam, `night` into the night.
    pub(crate) fn steam_above_light(from_above: f32, night: f32) -> f32 {
        from_above.lerp(1.0, night)
    }

    /// Where the axis stands `above` metres over the mouth, east and south of it.
    pub(crate) fn steam_axis(vent: &Vent, above: f32, time: f32) -> Vec2 {
        let s = (above / vent.plume_m).clamp(0.0, 1.0);
        let phase = vent.east_m * 0.37 + vent.south_m * 0.19;
        let gust = 1.0 + STEAM_GUST_SHARE * (TAU * time / STEAM_GUST_S + phase).sin();
        let share = STEAM_LEAN_AT_MOUTH + (1.0 - STEAM_LEAN_AT_MOUTH) * s;
        let lean = above / STEAM_RISE_MS * share * gust;
        let carried = above / STEAM_RISE_MS - time;
        let sway = STEAM_SWAY_M * s * (TAU * carried / STEAM_SWAY_S + phase).sin();
        let cross_sway = STEAM_SWAY_M
            * STEAM_SWAY_CROSS_SHARE
            * s
            * (TAU * carried / STEAM_SWAY_CROSS_S + 2.0 * phase).sin();
        BANK_WIND.xz() * lean + Vec2::new(sway, cross_sway)
    }

    /// The straight line the bound stands about: metres of drift a metre of height.
    pub(crate) fn steam_chord() -> Vec2 {
        BANK_WIND.xz() * (0.5 * (1.0 + STEAM_LEAN_AT_MOUTH) / STEAM_RISE_MS)
    }

    /// The bound's radius at the mouth and its growth a metre of height.
    pub(crate) fn steam_cone(vent: &Vent) -> Vec2 {
        let off_chord = BANK_WIND.xz().length() / STEAM_RISE_MS
            * (0.5 * (1.0 - STEAM_LEAN_AT_MOUTH) + STEAM_GUST_SHARE);
        let swing = STEAM_SWAY_M * Vec2::new(1.0, STEAM_SWAY_CROSS_SHARE).length() / vent.plume_m;
        let base = vent.radius_m * STEAM_BOUND_SHARE;
        Vec2::new(base, base * STEAM_SPREAD / vent.plume_m + off_chord + swing)
    }

    /// The farthest from its axis the plume has any steam, `above` metres over the mouth.
    pub(crate) fn widest_reach(vent: &Vent, above: f32) -> f32 {
        vent.radius_m * (1.0 + STEAM_SPREAD * above / vent.plume_m) * STEAM_BOUND_SHARE
    }

    /// The stretch of the ray `eye + direction * t` inside `vent`'s bound, clipped to the first
    /// surface at `end`; empty (x >= y) when it misses.
    pub(crate) fn steam_span(vent: &Vent, eye: Vec3, direction: Vec3, end: f32) -> Vec2 {
        let from = eye - Vec3::new(vent.east_m, vent.mouth_m, vent.south_m);
        let mut span = Vec2::new(0.0, end);
        if direction.y.abs() > MIN_FALL {
            let mouth = -from.y / direction.y;
            let top = (vent.plume_m - from.y) / direction.y;
            span = Vec2::new(span.x.max(mouth.min(top)), span.y.min(mouth.max(top)));
        } else if from.y < 0.0 || from.y > vent.plume_m {
            return Vec2::ZERO;
        }
        let chord = steam_chord();
        let cone = steam_cone(vent);
        let origin = from.xz() - chord * from.y;
        let slope = direction.xz() - chord * direction.y;
        let radius = cone.x + cone.y * from.y;
        let widening = cone.y * direction.y;
        let a = slope.dot(slope) - widening * widening;
        let b = origin.dot(slope) - radius * widening;
        let c = origin.dot(origin) - radius * radius;
        if a.abs() > MIN_SLOPE * MIN_SLOPE {
            let disc = b * b - a * c;
            if a > 0.0 && disc <= 0.0 {
                return Vec2::ZERO;
            }
            let half_chord = disc.max(0.0).sqrt();
            let near = (-b - half_chord) / a;
            let far = (-b + half_chord) / a;
            if a > 0.0 {
                span = Vec2::new(span.x.max(near), span.y.min(far));
            } else if widening > 0.0 {
                span.x = span.x.max(near);
            } else {
                span.y = span.y.min(far);
            }
        } else if b > 0.0 {
            span.y = span.y.min(-0.5 * c / b);
        } else if b < 0.0 {
            span.x = span.x.max(-0.5 * c / b);
        } else if c > 0.0 {
            return Vec2::ZERO;
        }
        span
    }

    /// The share of a ray's way through the vents' bounds that lies before `distance`: the
    /// shader's `steam_share`.
    pub(crate) fn steam_share(vents: &[Vent], eye: Vec3, direction: Vec3, distance: f32) -> f32 {
        let (mut covered, mut total) = (0.0, 0.0);
        for vent in vents {
            let span = steam_span(vent, eye, direction, f32::MAX);
            if span.x < span.y {
                covered += (distance - span.x).clamp(0.0, span.y - span.x);
                total += span.y - span.x;
            }
        }
        if total > 0.0 { covered / total } else { 0.0 }
    }

    /// The composited steam `front` (light and transmittance) as `thinning` shows it.
    pub(crate) fn steam_veil(front: Vec4, thinning: Vec4) -> Vec4 {
        let alpha = 1.0 - front.w;
        if alpha <= 0.0 {
            return front;
        }
        let depth = -front.w.max(STEAM_OPAQUE).ln() / thinning.z;
        let cover = STEAM_VEIL_BODY * smoothstep(STEAM_VEIL_FROM, STEAM_VEIL_KNEE, depth)
            + STEAM_VEIL_CORE * smoothstep(STEAM_VEIL_KNEE, STEAM_VEIL_TO, depth);
        let light = front.truncate() * (cover / alpha);
        front.lerp(light.extend(1.0 - cover), thinning.x)
    }

    /// How much of a noise feature `cell` metres across a sample spaced `footprint` metres keeps.
    pub(crate) fn steam_keep(cell: f32, footprint: f32) -> f32 {
        (cell / footprint - 1.0).clamp(0.0, 1.0)
    }

    /// `steam_shown`, for one channel: the tonemapper's curve on the steam's near-grey colours.
    pub(crate) fn steam_shown(linear: f32) -> f32 {
        let x = linear.min(STEAM_SHOWN_MAX);
        x * (STEAM_SHOWN_LINEAR - x * (STEAM_SHOWN_SQUARE - x * STEAM_SHOWN_CUBE))
    }

    /// The finished steam `front` (light and transmittance) as a picture that nothing tonemaps
    /// has to blend it: the shader's `steam_for_display`.
    pub(crate) fn steam_for_display(front: Vec4) -> Vec4 {
        if front.w >= 1.0 {
            return front;
        }
        let mean = front.truncate().dot(Vec3::splat(1.0 / 3.0));
        let through = (steam_shown(mean + front.w * STEAM_BRIGHT_BEHIND) - steam_shown(mean))
            / steam_shown(STEAM_BRIGHT_BEHIND);
        Vec3::from_array(front.truncate().to_array().map(steam_shown)).extend(through)
    }
}

#[cfg(test)]
mod tests {
    use std::ops::RangeInclusive;

    use super::{
        super::weather::evening_light,
        shader_mirror::{
            BANK_WIND, LUMINANCE, NIGHT_TINT, STEAM_ABOVE_LIGHT_SOURCE, STEAM_AMBIENT,
            STEAM_BRIGHT_BEHIND, STEAM_COLOUR_SOURCE, STEAM_EVENING_SOURCE, STEAM_EXTINCTION,
            STEAM_FINISHED_SOURCE, STEAM_FOR_DISPLAY_SOURCE, STEAM_GUST_SHARE, STEAM_HEARTH_SHARE,
            STEAM_HEARTH_TO, STEAM_MOON_SHARE, STEAM_MOUTH_THICK, STEAM_POINT_COLOUR_SOURCE,
            STEAM_PROBE_RADII, STEAM_RISE_MS, STEAM_SIDE, STEAM_SPREAD, STEAM_SUNLIGHT,
            STEAM_SWAY_CROSS_SHARE, STEAM_SWAY_M, STEAM_VEIL_BODY, STEAM_VEIL_CORE, shaded,
            steam_above_light, steam_axis, steam_chord, steam_colour, steam_cone,
            steam_for_display, steam_in_the_evening, steam_keep, steam_share, steam_shown,
            steam_span, steam_veil, widest_reach,
        },
        *,
    };
    use crate::{home::live_home_app, tests::Scratch};

    const VENT_NAMES: [&str; 4] = [
        "south-works-vent-1",
        "south-works-vent-2",
        "north-works-vent-1",
        "north-works-vent-2",
    ];

    fn shipped() -> SteamVents {
        SteamVents::parse(STEAM_RON).expect("the shipped steam.ron")
    }

    fn vent_line(name: &str, radius: &str, plume: &str) -> String {
        format!(
            "(name: {name:?}, east_m: 1.0, south_m: 2.0, mouth_m: 3.0, radius_m: {radius}, \
             plume_m: {plume})"
        )
    }

    fn file(vents: &[String]) -> String {
        format!("(vents: [{}])", vents.join(", "))
    }

    fn one_vent(radius: &str, plume: &str) -> Result<SteamVents, SteamDataError> {
        SteamVents::parse(&file(&[vent_line("a", radius, plume)]))
    }

    #[test]
    fn the_shipped_file_holds_the_four_chimneys_of_the_engine_halls() {
        let vents = shipped();
        let names: Vec<&str> = vents.0.iter().map(|vent| vent.name.as_str()).collect();
        assert_eq!(names, VENT_NAMES);
        let mouths_and_plumes: Vec<(f32, f32)> = vents
            .0
            .iter()
            .map(|vent| (vent.mouth_m, vent.plume_m))
            .collect();
        // The owner's choice of 22/12/2026: 90 m over the taller chimneys' mouths and 84 m over
        // the shorter, three times what stood there. It replaces the rule of about three times
        // the chimney's own height.
        let of_r8 = [
            (40.477, 90.0),
            (39.797, 84.0),
            (40.477, 90.0),
            (39.797, 84.0),
        ];
        assert_eq!(mouths_and_plumes, of_r8);
    }

    /// The other half of the owner's picture: each plume grows to eight mouth radii.
    #[test]
    fn a_plume_widens_as_the_owners_picture_has_it() {
        assert_eq!(STEAM_SPREAD, 7.0);
    }

    #[test]
    fn data_that_names_no_usable_vent_is_a_typed_error() {
        assert!(matches!(
            SteamVents::parse("(vents: [(name: \"a\")])"),
            Err(SteamDataError::Syntax(_))
        ));
        assert!(matches!(
            SteamVents::parse("(vents: [], extra: 1)"),
            Err(SteamDataError::Syntax(_))
        ));
        assert!(matches!(
            SteamVents::parse(&file(&[])),
            Err(SteamDataError::VentCount(0))
        ));
        let many: Vec<String> = (0..9)
            .map(|index| vent_line(&format!("v{index}"), "1.0", "2.0"))
            .collect();
        assert!(matches!(
            SteamVents::parse(&file(&many)),
            Err(SteamDataError::VentCount(9))
        ));
        assert!(matches!(
            SteamVents::parse(&file(&[vent_line(" ", "1.0", "2.0")])),
            Err(SteamDataError::Unnamed { index: 0 })
        ));
        let twice = [vent_line("a", "1.0", "2.0"), vent_line("a", "1.0", "2.0")];
        assert!(matches!(
            SteamVents::parse(&file(&twice)),
            Err(SteamDataError::DuplicateName(name)) if name == "a"
        ));
    }

    #[test]
    fn a_size_that_is_not_positive_or_a_number_that_is_not_finite_is_refused() {
        for (radius, plume, field) in [("0.0", "2.0", "radius_m"), ("1.0", "-2.0", "plume_m")] {
            assert!(matches!(
                one_vent(radius, plume),
                Err(SteamDataError::NotPositive { field: found, .. }) if found == field
            ));
        }
        for (radius, plume, field) in [("NaN", "2.0", "radius_m"), ("1.0", "inf", "plume_m")] {
            assert!(matches!(
                one_vent(radius, plume),
                Err(SteamDataError::NotFinite { field: found, .. }) if found == field
            ));
        }
        assert!(one_vent("1.0", "2.0").is_ok());
    }

    #[test]
    fn the_quality_row_maps_off_low_and_high_to_their_budgets() {
        assert_eq!(SteamQuality::DEFAULT, SteamQuality::High);
        assert_eq!(SteamQuality::from_setting(None), Ok(SteamQuality::High));
        assert_eq!(
            SteamQuality::from_setting(Some("off")),
            Ok(SteamQuality::Off)
        );
        assert_eq!(
            SteamQuality::from_setting(Some("low")),
            Ok(SteamQuality::Low)
        );
        assert_eq!(
            SteamQuality::from_setting(Some("high")),
            Ok(SteamQuality::High)
        );
        assert_eq!(
            SteamQuality::from_setting(Some("thick")),
            Err(UnknownSteam("thick".to_owned()))
        );
        assert_eq!(shipped().march(SteamQuality::Off), None);
        let low = shipped().march(SteamQuality::Low).expect("Low marches");
        let high = shipped().march(SteamQuality::High).expect("High marches");
        assert!(low.downscale > high.downscale);
        assert!(low.uniform.counts.y < high.uniform.counts.y);
    }

    /// The camera's tonemapper on greys, read from `tony_mc_mapface.ktx2` of the pinned Bevy.
    #[expect(
        clippy::approx_constant,
        reason = "0.3180 is the table's value at 0.4, not 1/pi"
    )]
    const TONEMAPPED_GREYS: [(f32, f32); 8] = [
        (0.1, 0.1014),
        (0.2, 0.1861),
        (0.4, 0.3180),
        (0.6, 0.4171),
        (0.8, 0.4956),
        (1.0, 0.5544),
        (1.25, 0.6162),
        (1.6, 0.6811),
    ];

    /// The sRGB level, 0 to 255, a linear value is shown as.
    fn display_level(linear: f32) -> f32 {
        255.0 * Srgba::from(LinearRgba::rgb(linear, linear, linear)).red
    }

    #[test]
    fn the_display_curve_stays_within_three_levels_of_the_tonemapper_on_greys() {
        for (linear, tonemapped) in TONEMAPPED_GREYS {
            let apart = (display_level(steam_shown(linear)) - display_level(tonemapped)).abs();
            assert!(apart <= 3.0, "{linear}: {apart} levels apart");
        }
    }

    #[test]
    fn the_uniform_carries_the_count_and_each_vent_in_the_shaders_terms() {
        let march = shipped().march(SteamQuality::High).expect("High marches");
        assert_eq!(march.uniform.counts, UVec4::new(4, 48, 0, 0));
        assert_eq!(
            march.uniform.vents[0],
            VentUniform {
                mouth: Vec4::new(300.94, 40.477, 69.43, 1.462),
                plume: Vec4::new(90.0, 0.0, 0.0, 0.0),
            }
        );
        assert_eq!(march.uniform.vents[4], VentUniform::default());
    }

    #[test]
    fn a_card_is_a_vents_name_then_wisp_and_a_number() {
        let vents = shipped();
        for name in ["south-works-vent-1-wisp-00", "north-works-vent-2-wisp-09"] {
            assert!(vents.owns_card(name), "{name}");
        }
        for name in [
            "south-works-vent-1",
            "south-works-vent-1-wisp-",
            "south-works-vent-1-wisp-00.steam",
            "south-works-vent-3-wisp-00",
            "south-works-vent-10-wisp-00",
        ] {
            assert!(!vents.owns_card(name), "{name}");
        }
    }

    const EAST_VENT: usize = 0;
    const END: f32 = 1.0e7;
    /// Seconds over which the gust (13 s) and both swings (7 s and 11 s) come round together.
    const WHOLE_CYCLE_S: f32 = 1001.0;

    fn mouth_of(vent: &Vent) -> Vec3 {
        Vec3::new(vent.east_m, vent.mouth_m, vent.south_m)
    }

    /// The point `above` the mouth on the line the bound stands about.
    fn chord_at(vent: &Vent, above: f32) -> Vec3 {
        let drift = steam_chord() * above;
        mouth_of(vent) + Vec3::new(drift.x, above, drift.y)
    }

    fn times(count: u16, step_s: f32) -> impl Iterator<Item = f32> {
        (0..count).map(move |index| f32::from(index) * step_s)
    }

    /// How far downwind the axis stands `above` the mouth.
    fn downwind(vent: &Vent, above: f32, time: f32) -> f32 {
        steam_axis(vent, above, time).dot(BANK_WIND.xz().normalize())
    }

    /// Where the shader's constants allow the axis at the top of the plume, downwind of the mouth.
    /// The wind leans it by its speed for the `plume_m / STEAM_RISE_MS` seconds the steam takes to
    /// climb, more or less by the gust's share. The swings, `STEAM_SWAY_M` east and
    /// `STEAM_SWAY_CROSS_SHARE` of that south, move it by no more than what of each lies along
    /// the wind.
    fn downwind_at_the_top(vent: &Vent) -> RangeInclusive<f32> {
        let wind = BANK_WIND.xz();
        let lean = wind.length() * vent.plume_m / STEAM_RISE_MS;
        let swings = Vec2::new(STEAM_SWAY_M, STEAM_SWAY_M * STEAM_SWAY_CROSS_SHARE);
        let swing = wind.normalize().abs().dot(swings);
        lean * (1.0 - STEAM_GUST_SHARE) - swing..=lean * (1.0 + STEAM_GUST_SHARE) + swing
    }

    #[test]
    fn the_axis_bends_downwind_more_the_higher_it_gets_through_every_gust() {
        let vents = shipped();
        let vent = &vents.0[EAST_VENT];
        let allowed = downwind_at_the_top(vent);
        assert!(
            *allowed.start() > 0.0,
            "the top is never upwind: {allowed:?}"
        );
        let (mut low, mut top) = (0.0, 0.0);
        for time in times(2002, 0.5) {
            let at_top = downwind(vent, vent.plume_m, time);
            assert!(allowed.contains(&at_top), "{time} s: {at_top} m");
            low += downwind(vent, 0.2 * vent.plume_m, time) / (0.2 * vent.plume_m);
            top += at_top / vent.plume_m;
        }
        assert!(
            top > 1.2 * low,
            "drift a metre: {top} at the top, {low} low"
        );
    }

    #[test]
    fn the_outline_moves_by_metres_within_three_seconds() {
        for vent in &shipped().0 {
            for time in times(1000, 0.5) {
                let farthest = times(101, vent.plume_m / 100.0)
                    .map(|above| {
                        let later = steam_axis(vent, above, time + 3.0);
                        later.distance(steam_axis(vent, above, time))
                    })
                    .fold(0.0, f32::max);
                assert!(farthest >= 2.0, "{} at {time} s: {farthest} m", vent.name);
            }
        }
    }

    #[test]
    fn the_bound_holds_the_whole_swaying_plume_at_every_time() {
        for vent in &shipped().0 {
            let cone = steam_cone(vent);
            for above in times(51, vent.plume_m / 50.0) {
                for time in times(2002, WHOLE_CYCLE_S / 2002.0) {
                    let off_chord = steam_axis(vent, above, time).distance(steam_chord() * above);
                    let reach = off_chord + widest_reach(vent, above);
                    assert!(
                        reach <= cone.x + cone.y * above + 1.0e-3,
                        "{} {above} m at {time} s: {reach} m",
                        vent.name
                    );
                }
            }
        }
    }

    #[test]
    fn a_ray_through_the_widest_edge_from_any_side_has_it_in_its_span() {
        let vents = shipped();
        let vent = &vents.0[EAST_VENT];
        let cone = steam_cone(vent);
        let chord = steam_chord();
        let directions = [
            Vec3::NEG_Z,
            Vec3::X,
            Vec3::NEG_Y,
            Vec3::new(0.02, -1.0, 0.01),
            Vec3::new(0.3, 0.9, 0.3),
            // The walk's camera.
            Vec3::new(0.0, -0.345, -0.938),
            // Along the bound's side, where the quadratic has no square term.
            Vec3::new(chord.x + cone.y, 1.0, chord.y),
        ];
        for above in [1.0, vent.plume_m * 0.5, vent.plume_m - 1.0] {
            for time in times(16, 3.3) {
                for turn in times(12, std::f32::consts::TAU / 12.0) {
                    let edge = steam_axis(vent, above, time)
                        + Vec2::from_angle(turn) * 0.99 * widest_reach(vent, above);
                    let point = mouth_of(vent) + Vec3::new(edge.x, above, edge.y);
                    for direction in directions.map(Vec3::normalize) {
                        let span = steam_span(vent, point - direction * 400.0, direction, END);
                        assert!(
                            span.x < 400.0 && span.y > 400.0,
                            "{above} m, {time} s, {point} along {direction}: {span}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_ray_beside_over_or_under_the_bound_misses_it() {
        let vents = shipped();
        let vent = &vents.0[EAST_VENT];
        let cone = steam_cone(vent);
        let high = vent.plume_m * 0.5;
        let beside = chord_at(vent, high) + Vec3::new((cone.x + cone.y * high) * 1.2, 0.0, 400.0);
        let over = chord_at(vent, vent.plume_m) + Vec3::new(0.0, 1.0, 400.0);
        let under = mouth_of(vent) + Vec3::new(0.0, -1.0, 400.0);
        for eye in [beside, over, under] {
            let span = steam_span(vent, eye, Vec3::NEG_Z, END);
            assert!(span.x >= span.y, "{eye}: {span}");
        }
    }

    #[test]
    fn a_vertical_ray_runs_from_the_top_of_the_bound_to_the_mouth() {
        let vents = shipped();
        let vent = &vents.0[EAST_VENT];
        let eye = mouth_of(vent) + Vec3::Y * 500.0;
        let span = steam_span(vent, eye, Vec3::NEG_Y, END);
        assert!((span.x - (500.0 - vent.plume_m)).abs() < 0.01, "{span}");
        assert!(span.y <= 500.0 + 0.01, "{span}");
    }

    #[test]
    fn a_surface_in_front_of_the_bound_leaves_nothing_to_march() {
        let vents = shipped();
        let vent = &vents.0[EAST_VENT];
        let eye = chord_at(vent, vent.plume_m * 0.5) + Vec3::Z * 400.0;
        let span = steam_span(vent, eye, Vec3::NEG_Z, 100.0);
        assert!(span.x >= span.y, "{span}");
    }

    #[test]
    fn a_surface_gets_the_share_of_the_steam_that_lies_before_it() {
        let vents = shipped();
        let vent = &vents.0[EAST_VENT];
        let eye = chord_at(vent, vent.plume_m * 0.5) + Vec3::Z * 400.0;
        let span = steam_span(vent, eye, Vec3::NEG_Z, END);
        let share = |distance| steam_share(std::slice::from_ref(vent), eye, Vec3::NEG_Z, distance);
        assert_eq!(share(span.x - 1.0), 0.0, "a rail in front of the plume");
        assert_eq!(share(span.y + 1.0), 1.0, "a rail behind it");
        assert!((share(f32::midpoint(span.x, span.y)) - 0.5).abs() < 1.0e-3);
    }

    #[test]
    fn a_ray_that_misses_every_bound_gets_no_share() {
        let vents = shipped();
        let eye = mouth_of(&vents.0[EAST_VENT]) + Vec3::new(0.0, -1.0, 400.0);
        assert_eq!(steam_share(&vents.0, eye, Vec3::NEG_Y, 1.0e4), 0.0);
        assert_eq!(steam_share(&[], eye, Vec3::NEG_Z, 1.0e4), 0.0);
    }

    #[test]
    fn detail_finer_than_two_samples_fades_to_its_mean() {
        assert_eq!(steam_keep(4.0, 1.0), 1.0);
        assert_eq!(steam_keep(4.0, 2.0), 1.0);
        assert!((steam_keep(4.0, 3.0) - 1.0 / 3.0).abs() < 1.0e-6);
        assert_eq!(steam_keep(4.0, 4.0), 0.0);
        assert_eq!(steam_keep(4.0, 40.0), 0.0);
    }

    // ---- By night ----------------------------------------------------------------------------

    /// The steam's light at `night`'s share of the way into the night, as weather.rs gives it
    /// (`the_brighter_days_leave_the_steam_the_studys_light` pins its ends).
    fn light_at(night: f32) -> Vec4 {
        Vec4::new(1.0 - 0.92 * night, 1.0 - 0.65 * night, night, 0.0)
    }

    /// The least of the low sun any point sees: on the far side, behind the densest steam.
    fn darkest_sun_seen() -> f32 {
        let probe = STEAM_PROBE_RADII * shipped().0[EAST_VENT].radius_m;
        (1.0 - STEAM_SIDE) * (-STEAM_EXTINCTION * STEAM_MOUTH_THICK * probe).exp()
    }

    /// Points of a plume: the share of its height, the crown and the sun it sees.
    fn points() -> impl Iterator<Item = (f32, f32, f32)> {
        times(21, 0.05).flat_map(|s| {
            [0.0, 0.5, 1.0].into_iter().flat_map(move |crown| {
                [darkest_sun_seen(), 0.86, 1.0 + STEAM_SIDE].map(|sun_seen| (s, crown, sun_seen))
            })
        })
    }

    #[test]
    fn by_day_the_night_adds_exactly_nothing_to_the_steam() {
        for (s, crown, sun_seen) in points() {
            let day = shaded(STEAM_AMBIENT + STEAM_SUNLIGHT * sun_seen, s, crown);
            assert_eq!(steam_colour(s, crown, sun_seen, light_at(0.0)), day);
        }
        assert_eq!(steam_above_light(ABOVE_LIGHT, 0.0), ABOVE_LIGHT);
    }

    #[test]
    fn at_no_hour_is_any_point_of_the_steam_brighter_than_by_day() {
        for (s, crown, sun_seen) in points() {
            let day = steam_colour(s, crown, sun_seen, light_at(0.0));
            for night in times(21, 0.05) {
                let by_hour = steam_colour(s, crown, sun_seen, light_at(night));
                let now = steam_in_the_evening(by_hour, evening_light(1.0 - night));
                assert!(
                    now.cmple(day + 1.0e-6).all(),
                    "{s} {crown} {sun_seen} at {night}: {now} over {day}"
                );
            }
        }
    }

    #[test]
    fn at_dusk_the_steam_is_as_bright_as_before_and_warm_where_it_was_lilac() {
        for (s, crown, sun_seen) in points() {
            let lilac = steam_colour(s, crown, sun_seen, light_at(0.5));
            let warm = steam_in_the_evening(lilac, evening_light(0.5));
            assert!(lilac.z > lilac.y, "{s} {crown} {sun_seen}: {lilac}");
            assert!(
                warm.x > warm.y && warm.y > warm.z,
                "{s} {crown} {sun_seen}: {warm}"
            );
            let brightness_kept = warm.dot(LUMINANCE) / lilac.dot(LUMINANCE);
            assert!((brightness_kept - 1.0).abs() < 1.0e-4, "{brightness_kept}");
        }
    }

    #[test]
    fn at_noon_and_at_night_the_evening_changes_no_steam() {
        for (s, crown, sun_seen) in points() {
            for night in [0.0, 1.0] {
                let by_hour = steam_colour(s, crown, sun_seen, light_at(night));
                let evening = evening_light(1.0 - night);
                assert_eq!(steam_in_the_evening(by_hour, evening), by_hour);
            }
        }
    }

    /// What the hour's own light, dimmed and blued, gives a point `night` into the night.
    fn hour_alone(s: f32, crown: f32, sun_seen: f32, night: f32) -> Vec3 {
        let light = light_at(night);
        let dimmed = STEAM_AMBIENT * light.y + STEAM_SUNLIGHT * light.x * sun_seen;
        shaded(dimmed, s, crown) * Vec3::ONE.lerp(NIGHT_TINT, night)
    }

    /// By the mouths the halls' warm share holds little blue, so there blue is only never less.
    #[test]
    fn at_night_the_moon_and_the_halls_lift_the_steam_well_over_the_hours_own_light() {
        for (s, crown, sun_seen) in points() {
            let hour = hour_alone(s, crown, sun_seen, 1.0);
            let gain = steam_colour(s, crown, sun_seen, light_at(1.0)) / hour;
            let least_blue = if s < STEAM_HEARTH_TO {
                1.0 - 1.0e-6
            } else {
                1.35
            };
            assert!(
                gain.cmpgt(Vec3::new(1.35, 1.35, least_blue)).all(),
                "{s} {crown} {sun_seen}: {gain}"
            );
        }
    }

    #[test]
    fn by_the_mouths_the_shaded_steam_keeps_the_hours_blue_all_night() {
        let sun_seen = darkest_sun_seen();
        let night = steam_colour(0.0, 0.5, sun_seen, light_at(1.0));
        let hour = hour_alone(0.0, 0.5, sun_seen, 1.0);
        assert!((night.z - hour.z).abs() < 1.0e-6, "{night} over {hour}");
    }

    #[test]
    fn the_nights_light_takes_over_only_in_the_last_third_of_the_way_into_the_night() {
        let lifted = |night| {
            points().any(|(s, crown, sun_seen)| {
                let colour = steam_colour(s, crown, sun_seen, light_at(night));
                !colour.abs_diff_eq(hour_alone(s, crown, sun_seen, night), 1.0e-6)
            })
        };
        assert!(!lifted(2.0 / 3.0));
        assert!(lifted(0.75));
    }

    /// Behind the column the night city's green is shown near 70 of 255 in the plain light and
    /// near 92 under the golden one. The owner's softer night puts the column's middle over both,
    /// near 107.
    #[test]
    fn at_night_the_column_is_pale_and_cool_and_warm_only_by_the_mouths() {
        let shown = |s| {
            steam_colour(s, 0.5, 0.86, light_at(1.0))
                .to_array()
                .map(steam_shown)
        };
        let [red, green, blue] = shown(0.5).map(display_level);
        assert!(
            (100.0..115.0).contains(&green) && blue > red + 10.0,
            "{red} {green} {blue}"
        );
        for s in [STEAM_HEARTH_TO, 0.5, 0.9] {
            let [red, _, blue] = shown(s);
            assert!(blue > red, "{s}: {red} {blue}");
        }
        let [red, green, blue] = shown(0.02);
        assert!(red > green && green > blue, "{red} {green} {blue}");
        for share in [STEAM_MOON_SHARE, STEAM_HEARTH_SHARE] {
            assert!(share.cmplt(Vec3::ONE).all(), "{share}");
        }
    }

    #[test]
    fn from_above_the_night_brightens_no_steam() {
        assert_eq!(steam_above_light(ABOVE_LIGHT, 1.0), 1.0);
        let half = steam_above_light(ABOVE_LIGHT, 0.5);
        assert!((half - f32::midpoint(ABOVE_LIGHT, 1.0)).abs() < 1.0e-6);
    }

    /// A night colour of the steam: the point it belongs to (share of the height, crown, sun
    /// seen), its linear colour and what the camera's tonemapper makes of that, read from
    /// `tony_mc_mapface.ktx2` of the pinned Bevy.
    struct NightColour {
        point: (f32, f32, f32),
        linear: Vec3,
        tonemapped: Vec3,
    }

    /// The column's middle, its mouth and a crown.
    const TONEMAPPED_NIGHT: [NightColour; 3] = [
        NightColour {
            point: (0.5, 0.5, 0.86),
            linear: Vec3::new(0.139, 0.155, 0.183),
            tonemapped: Vec3::new(0.1344, 0.1489, 0.1738),
        },
        NightColour {
            point: (0.0, 0.5, 0.86),
            linear: Vec3::new(0.209, 0.167, 0.139),
            tonemapped: Vec3::new(0.1948, 0.1580, 0.1330),
        },
        NightColour {
            point: (0.5, 1.0, 1.0),
            linear: Vec3::new(0.206, 0.229, 0.266),
            tonemapped: Vec3::new(0.1876, 0.2061, 0.2368),
        },
    ];

    #[test]
    fn the_display_curve_stays_within_three_levels_of_the_tonemapper_on_the_night_steam() {
        for night in TONEMAPPED_NIGHT {
            let (s, crown, sun_seen) = night.point;
            let linear = steam_colour(s, crown, sun_seen, light_at(1.0));
            assert!(
                linear.abs_diff_eq(night.linear, 1.0e-3),
                "the tonemapper was read for {}, the steam is {linear}",
                night.linear
            );
            for (channel, expected) in linear
                .to_array()
                .into_iter()
                .zip(night.tonemapped.to_array())
            {
                let apart = (display_level(steam_shown(channel)) - display_level(expected)).abs();
                assert!(apart <= 3.0, "{linear}: {apart} levels apart");
            }
        }
    }

    #[test]
    fn the_shader_lights_the_steam_as_the_mirror_does() {
        let shader = include_str!("../../../../../assets/shaders/home_weather.wesl");
        for (name, value) in [
            ("NIGHT_TINT", NIGHT_TINT),
            ("LUMINANCE", LUMINANCE),
            ("STEAM_AMBIENT", STEAM_AMBIENT),
            ("STEAM_SUNLIGHT", STEAM_SUNLIGHT),
            ("STEAM_MOON_SHARE", STEAM_MOON_SHARE),
            ("STEAM_HEARTH_SHARE", STEAM_HEARTH_SHARE),
        ] {
            let Vec3 { x, y, z } = value;
            let declared = format!("const {name}: vec3<f32> = vec3<f32>({x}, {y}, {z});");
            assert!(shader.contains(&declared), "{declared}");
        }
        for lines in [
            STEAM_COLOUR_SOURCE,
            STEAM_EVENING_SOURCE,
            STEAM_ABOVE_LIGHT_SOURCE,
            STEAM_POINT_COLOUR_SOURCE,
            STEAM_FOR_DISPLAY_SOURCE,
            STEAM_FINISHED_SOURCE,
        ] {
            assert!(shader.contains(lines), "{lines}");
        }
        // Its definition and the two calls of `steam_for_display`: no sample is converted alone.
        assert_eq!(shader.matches("steam_shown(").count(), 3);
    }

    // ---- With and without HDR ----------------------------------------------------------------
    // The display curve stands for the tonemapper on both paths; how far it is from the
    // tonemapper is tested above.

    /// Linear backgrounds from black to stone in the sun.
    const BACKGROUNDS: [f32; 8] = [0.0, 0.05, 0.1, 0.2, 0.35, 0.5, STEAM_BRIGHT_BEHIND, 1.0];

    /// A column of one colour that lets `through` of what is behind it show.
    #[derive(Clone, Copy, Debug)]
    struct Column {
        colour: Vec3,
        through: f32,
    }

    fn shown(linear: Vec3) -> Vec3 {
        Vec3::from_array(linear.to_array().map(steam_shown))
    }

    impl Column {
        fn finished(self) -> Vec4 {
            (self.colour * (1.0 - self.through)).extend(self.through)
        }

        /// Blended in linear light, then tonemapped.
        fn with_hdr(self, behind: f32) -> Vec3 {
            let front = self.finished();
            shown(front.truncate() + front.w * Vec3::splat(behind))
        }

        /// Converted for the blend and laid over the tonemapped background.
        fn without_hdr(self, behind: f32) -> Vec3 {
            let blend = steam_for_display(self.finished());
            blend.truncate() + blend.w * shown(Vec3::splat(behind))
        }

        /// The rejected way: each sample tonemapped alone, then blended.
        fn tonemapped_before_the_blend(self, behind: f32) -> Vec3 {
            (1.0 - self.through) * shown(self.colour) + self.through * shown(Vec3::splat(behind))
        }
    }

    /// Thin, half and thick columns of the colour at mid-height, at the mouth and on a crown,
    /// `night` into the night.
    fn columns(night: f32) -> impl Iterator<Item = Column> {
        [(0.5, 0.5, 0.86), (0.0, 0.5, 0.86), (0.5, 1.0, 1.0)]
            .into_iter()
            .flat_map(move |(s, crown, sun_seen)| {
                let colour = steam_colour(s, crown, sun_seen, light_at(night));
                [0.85, 0.5, 0.15].map(|through| Column { colour, through })
            })
    }

    fn levels_apart(first: Vec3, second: Vec3) -> f32 {
        first
            .to_array()
            .into_iter()
            .zip(second.to_array())
            .map(|(a, b)| (display_level(a) - display_level(b)).abs())
            .fold(0.0, f32::max)
    }

    /// The most `drawn` differs from the HDR path over the backgrounds, `night` into the night.
    fn furthest_from_hdr(night: f32, drawn: fn(Column, f32) -> Vec3) -> f32 {
        columns(night)
            .flat_map(|column| {
                BACKGROUNDS
                    .map(|behind| levels_apart(drawn(column, behind), column.with_hdr(behind)))
            })
            .fold(0.0, f32::max)
    }

    #[test]
    fn both_drawing_paths_agree_within_five_levels_by_day_and_seven_by_night() {
        for (night, most) in [(0.0, 5.0), (1.0, 7.0)] {
            let apart = furthest_from_hdr(night, Column::without_hdr);
            assert!(apart <= most, "{night}: {apart} levels apart");
        }
    }

    /// Further, by day and by night, than the display curve is allowed to be.
    #[test]
    fn samples_tonemapped_before_the_blend_would_be_far_off() {
        for (night, least) in [(0.0, 20.0), (1.0, 10.0)] {
            let apart = furthest_from_hdr(night, Column::tonemapped_before_the_blend);
            assert!(apart >= least, "{night}: {apart} levels apart");
        }
    }

    #[test]
    fn grey_steam_is_exact_over_black_and_the_bright_background() {
        for grey in [0.1, 0.5, 1.0] {
            for through in [0.15, 0.5, 0.85] {
                let column = Column {
                    colour: Vec3::splat(grey),
                    through,
                };
                for behind in [0.0, STEAM_BRIGHT_BEHIND] {
                    let apart = levels_apart(column.without_hdr(behind), column.with_hdr(behind));
                    assert!(apart < 0.01, "{column:?} over {behind}: {apart}");
                }
            }
        }
    }

    #[test]
    fn no_steam_changes_nothing_in_the_blend() {
        let clear = Vec4::new(0.0, 0.0, 0.0, 1.0);
        assert_eq!(steam_for_display(clear), clear);
    }

    /// Also past the curve's end, where it is flat.
    #[test]
    fn what_shows_through_stays_between_none_and_all_and_none_through_opaque_steam() {
        for light in times(40, 0.05) {
            let front = Vec3::splat(light);
            assert_eq!(
                steam_for_display(front.extend(0.0)),
                shown(front).extend(0.0)
            );
            let mut before = 0.0;
            for through in times(100, 0.01) {
                let now = steam_for_display(front.extend(through)).w;
                assert!((before..=1.0).contains(&now), "{light}, {through}: {now}");
                before = now;
            }
        }
    }

    // ---- From above --------------------------------------------------------------------------

    /// A camera's forward, `down_deg` below level and turned `yaw` radians about the vertical.
    fn looking(down_deg: f32, yaw: f32) -> Vec3 {
        let down = down_deg.to_radians();
        Quat::from_rotation_y(yaw) * Vec3::new(0.0, -down.sin(), -down.cos())
    }

    /// How a camera that looks along `forward` sees the steam at `quality`, and the steps its
    /// march takes.
    fn seen(quality: SteamQuality, forward: Vec3) -> (Vec4, u32) {
        let march = shipped().march(quality).expect("a quality that marches");
        let uniform = march.uniform.for_view(forward, CompositeTarget::Hdr);
        (uniform.thinning, uniform.counts.y)
    }

    fn assert_seen(quality: SteamQuality, down_deg: f32, thinning: Vec3, steps: u32) {
        let (seen_as, taken) = seen(quality, looking(down_deg, 0.0));
        let shown = Vec3::new(seen_as.x, seen_as.z, seen_as.w);
        assert!(
            shown.abs_diff_eq(thinning, 1.0e-4),
            "{quality:?} {down_deg}: {seen_as}"
        );
        assert_eq!(taken, steps, "{quality:?} {down_deg}");
    }

    /// Far, density and light of the whole steam and of the view from above.
    const AS_IT_IS: Vec3 = Vec3::new(0.0, 1.0, 1.0);
    const FROM_ABOVE: Vec3 = Vec3::new(1.0, ABOVE_DENSITY, ABOVE_LIGHT);

    #[test]
    fn the_steam_is_whole_up_to_the_openings_60_degrees_down() {
        for down_deg in [-30.0, 0.0, 20.0, 45.0, 60.0] {
            assert_seen(SteamQuality::High, down_deg, AS_IT_IS, 48);
            assert_seen(SteamQuality::Low, down_deg, AS_IT_IS, 24);
        }
    }

    #[test]
    fn from_80_degrees_down_the_view_is_from_above_and_each_quality_keeps_its_steps() {
        for down_deg in [80.0, 86.0, 90.0] {
            assert_seen(SteamQuality::High, down_deg, FROM_ABOVE, 48);
            assert_seen(SteamQuality::Low, down_deg, FROM_ABOVE, 24);
        }
    }

    #[test]
    fn both_targets_get_the_same_brightness_from_above_and_only_one_converts_the_steam() {
        let march = shipped().march(SteamQuality::High).expect("High marches");
        for down_deg in [20.0, 60.0, 70.0, 80.0, 90.0] {
            let forward = looking(down_deg, 0.0);
            let hdr = march.uniform.for_view(forward, CompositeTarget::Hdr);
            let display = march.uniform.for_view(forward, CompositeTarget::Display);
            assert_eq!(display.thinning, hdr.thinning, "{down_deg}");
            assert_eq!((hdr.counts.z, display.counts.z), (0, 1), "{down_deg}");
        }
    }

    #[test]
    fn at_70_degrees_down_the_view_is_half_way_over() {
        let halfway = AS_IT_IS.lerp(FROM_ABOVE, 0.5);
        assert_seen(SteamQuality::High, 70.0, halfway, 48);
    }

    /// The steam a ray through `depth` of the whole density composites, seen from above, in a
    /// colour of 0.5: its cover and light.
    fn veiled_column(depth: f32) -> Vec4 {
        let (from_above, _) = seen(SteamQuality::High, looking(90.0, 0.0));
        let trans = (-depth * from_above.z).exp();
        let front = Vec3::splat(0.5 * (1.0 - trans)).extend(trans);
        steam_veil(front, from_above)
    }

    fn cover(depth: f32) -> f32 {
        1.0 - veiled_column(depth).w
    }

    #[test]
    fn seen_as_it_is_the_composited_steam_is_untouched() {
        let (whole, _) = seen(SteamQuality::High, looking(30.0, 0.0));
        for front in [
            Vec4::new(0.0, 0.0, 0.0, 1.0),
            Vec4::new(0.41, 0.4, 0.39, 0.13),
            Vec4::new(0.5, 0.5, 0.5, 0.004),
        ] {
            assert_eq!(steam_veil(front, whole), front);
        }
    }

    #[test]
    fn from_above_the_thin_edge_clears_and_the_heart_covers_less_than_half() {
        let heart = STEAM_VEIL_BODY + STEAM_VEIL_CORE;
        assert!((0.4..0.5).contains(&heart), "{heart}");
        assert_eq!(cover(0.5), 0.0);
        assert!((cover(3.0) - STEAM_VEIL_BODY).abs() < 1.0e-4);
        // A ray the march stopped on covers as much as any thicker one.
        for depth in [14.0, 40.0] {
            assert!((cover(depth) - heart).abs() < 1.0e-4, "{depth}");
        }
    }

    #[test]
    fn from_above_a_thicker_column_covers_more_all_the_way_through_the_plume() {
        for pair in [1.0_f32, 2.0, 4.0, 6.0, 8.0].windows(2) {
            assert!(cover(pair[1]) > cover(pair[0]) + 0.01, "{pair:?}");
        }
    }

    #[test]
    fn from_above_the_steam_keeps_its_own_colour() {
        for depth in [2.0, 5.0, 12.0] {
            let veiled = veiled_column(depth);
            let own = veiled.x / (1.0 - veiled.w);
            assert!((own - 0.5).abs() < 1.0e-4, "{depth}: {own}");
        }
    }

    #[test]
    fn a_tilting_camera_sees_the_steam_thin_without_a_jump() {
        let mut before = seen(SteamQuality::High, looking(0.0, 0.0));
        for quarter in 1..=360_u16 {
            let down_deg = f32::from(quarter) * 0.25;
            let now = seen(SteamQuality::High, looking(down_deg, 0.0));
            assert!(
                (before.0 - now.0).abs().max_element() < 0.03,
                "{down_deg}: {now:?}"
            );
            assert!(now.0.x >= before.0.x, "{down_deg}: {now:?}");
            before = now;
        }
    }

    #[test]
    fn an_orbiting_camera_keeps_what_its_tilt_gives() {
        let (thinning, steps) = seen(SteamQuality::High, looking(70.0, 0.0));
        for yaw in [1.0, 2.5, 4.0] {
            let turned = seen(SteamQuality::High, looking(70.0, yaw));
            assert!(turned.0.abs_diff_eq(thinning, 1.0e-4), "{yaw}: {turned:?}");
            assert_eq!(turned.1, steps, "{yaw}: {turned:?}");
        }
    }

    // ---- Hiding the cards --------------------------------------------------------------------

    fn spawn_named(app: &mut App, parent: Entity, name: &str) -> Entity {
        app.world_mut()
            .spawn((
                ChildOf(parent),
                Name::new(name.to_owned()),
                Visibility::Visible,
            ))
            .id()
    }

    fn visibility(app: &App, entity: Entity) -> Visibility {
        *app.world()
            .get::<Visibility>(entity)
            .expect("the node's visibility")
    }

    /// Live Home with the Workshop steam row stored as `choice` and a shown city, which brings
    /// each vent's card and a chimney.
    fn assert_only_the_cards_are_hidden(choice: &str) {
        let scratch = Scratch::new(&format!("steam-cards-{choice}"));
        let row = format!("game.{STEAM_SETTING} = {choice}\n");
        std::fs::write(scratch.0.join("settings.txt"), row).expect("a settings file");
        let mut app = live_home_app(&scratch, |_| {});
        let city = app
            .world_mut()
            .spawn((CityRoot, Transform::default(), Visibility::Visible))
            .id();
        let cards = VENT_NAMES.map(|vent| spawn_named(&mut app, city, &format!("{vent}-wisp-00")));
        let chimney = spawn_named(&mut app, city, "south-works-chimney");

        app.update();

        for card in cards {
            assert_eq!(visibility(&app, card), Visibility::Hidden, "{choice}");
        }
        assert_eq!(visibility(&app, chimney), Visibility::Visible, "{choice}");
    }

    #[test]
    fn no_vent_card_shows_with_the_steam_off() {
        assert_only_the_cards_are_hidden("off");
    }

    #[test]
    fn no_vent_card_shows_with_the_steam_on_and_nothing_drawn_yet() {
        assert_only_the_cards_are_hidden("high");
    }

    /// Each card's visibility as visibility propagation finds it.
    #[derive(Resource, Default)]
    struct ReadByPropagation(Vec<Visibility>);

    fn read_as_propagation_does(
        cards: Query<&Visibility, With<Name>>,
        mut read: ResMut<ReadByPropagation>,
    ) {
        read.0.extend(cards.iter().copied());
    }

    /// Stands in for the scene spawner.
    fn bring_a_card(mut commands: Commands) {
        commands.spawn((
            Name::new("south-works-vent-2-wisp-03"),
            Visibility::Inherited,
        ));
    }

    #[test]
    fn a_card_that_arrives_late_is_hidden_in_that_frame_before_visibility_is_worked_out() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(shipped())
            .init_resource::<ReadByPropagation>()
            .add_systems(
                PostUpdate,
                read_as_propagation_does.in_set(VisibilitySystems::VisibilityPropagate),
            );
        add_card_hiding(&mut app);
        app.update();

        app.add_systems(Update, bring_a_card);
        app.update();

        let read = &app.world().resource::<ReadByPropagation>().0;
        assert_eq!(read, &[Visibility::Hidden]);
    }
}
