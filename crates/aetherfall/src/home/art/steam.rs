//! The workshop steam (FX-07): dense, tall steam over the four vats of the two workshops, whose
//! puffs climb and drift as it bends downwind. The Home weather pass marches it (`weather.rs`,
//! `assets/shaders/home_weather.wesl`); this module holds what only the steam needs.
//!
//! - **Vents.** `data/home/steam.ron`, in metres from the city root.
//! - **When.** While the Settings row "Workshop steam" (stored as `game.steam`) is Low or High and
//!   the city shows. It needs neither the sky nor the clouds. F2 hides it with the districts. High
//!   is the default.
//! - **From above.** A camera that looks far down would see the vats through the whole height of
//!   their steam, so past the opening view's angle it thins with the camera's downward angle
//!   ([`thinning`]).
//! - **Cards.** The workshop modules carry card wisps, named `<vent>-wisp-NN`. While the render
//!   world draws the steam they are hidden; when the row is Off, or the pass cannot draw, they
//!   show again.
//! - **No silent failure.** A visit logs that the steam is on and how many cards it hid, and
//!   warns when the city shows the steam and no card was found.
//! - **`gt_*`.** None fits, as for the weather: the template has no volume render helper.

use std::{
    collections::BTreeSet,
    fmt,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};

use bevy::{
    camera::visibility::VisibilitySystems, ecs::system::SystemParam, prelude::*,
    render::render_resource::ShaderType, transform::TransformSystems,
};
use gt_settings::{GameChoice, GameRow, GameRows};
use serde::Deserialize;

use super::weather::{CompositeTarget, smoothstep};
use crate::home::{art::city::CityRoot, districts::DistrictBlocks, text::HomeText};

/// The Settings row's key: `game.steam` in the settings file.
pub(super) const STEAM_SETTING: &str = "steam";

const STEAM_RON: &str = include_str!("../../../../../data/home/steam.ron");

/// The shader's array of vents (`struct Steam`).
const MAX_VENTS: usize = 8;

/// How long, in real time, the steam may be on screen with no card found before it says so.
const CARDS_GRACE: Duration = Duration::from_secs(3);

/// The march's steps through each plume.
const LOW_STEPS: u32 = 24;
const HIGH_STEPS: u32 = 48;

/// The camera's downward angles, in degrees, between which the steam thins. The first is the
/// Table's opening view, which keeps the whole steam.
const THIN_FROM_DEG: f32 = 60.0;
const THIN_TO_DEG: f32 = 80.0;

/// From [`THIN_TO_DEG`] on: the share of the density that absorbs, so that the march still
/// measures the optical depth of the thick heart before it stops, and how much brighter the
/// steam is, so that it does not vanish into paving about as bright as itself. The light depends
/// on the target: a tonemapper after the blend lifts half-covering steam far more than one
/// before it, and with these two both targets show it about equally bright.
const ABOVE_DENSITY: f32 = 0.3;
const ABOVE_LIGHT_HDR: f32 = 1.15;
const ABOVE_LIGHT_DISPLAY: f32 = 1.9;

// ---- The vents -------------------------------------------------------------------------------

/// One vat's vent, in metres from the city root (+X east, +Z south, +Y up).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Vent {
    name: String,
    east_m: f32,
    south_m: f32,
    /// Height of the vat's mouth.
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

    pub(super) fn count(&self) -> usize {
        self.0.len()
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
            request: NO_REQUEST,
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
const WHOLE: Vec4 = Vec4::new(0.0, 1.0, 1.0, 1.0);

/// How a camera that looks `down_rad` below level sees a march of `steps`: in x how far it has
/// gone over to the view from above, in y the share of the steps it takes, in z the share of the
/// density that absorbs and in w the brightness of the steam. [`WHOLE`] up to [`THIN_FROM_DEG`];
/// from [`THIN_TO_DEG`] on all the way over, with no more than Low's steps, [`ABOVE_DENSITY`] and
/// [`ABOVE_LIGHT_HDR`]; smooth between, so a tilting camera sees no jump.
///
/// From above the march's shader also weighs what the steam covers by its optical depth
/// (`steam_veil`). One weight on the composited layer cannot: straight down the plume is opaque
/// all over, so a share of it is an even grey veil in which no puff shows.
fn thinning(down_rad: f32, steps: u32) -> Vec4 {
    let far = smoothstep(THIN_FROM_DEG, THIN_TO_DEG, down_rad.to_degrees());
    let least_steps = LOW_STEPS as f32 / steps.max(LOW_STEPS) as f32;
    let above = Vec4::new(1.0, least_steps, ABOVE_DENSITY, ABOVE_LIGHT_HDR);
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
    /// Vents in use, march steps through each, and 1 where the march gives display colour; the
    /// last is unused.
    counts: UVec4,
    vents: [VentUniform; MAX_VENTS],
    /// [`thinning`].
    thinning: Vec4,
}

impl SteamUniform {
    /// The same vents for a view whose camera looks along the unit vector `forward` and whose
    /// composite blends into `target`: thinned as that camera sees them and, where no tonemapping
    /// follows, told to give display colour, as bright from above as that target needs.
    pub(super) fn for_view(mut self, forward: Vec3, target: CompositeTarget) -> Self {
        let down_rad = (-forward.y).clamp(-1.0, 1.0).asin();
        self.thinning = thinning(down_rad, self.counts.y);
        if target == CompositeTarget::Display {
            self.counts.z = 1;
            self.thinning.w = 1.0 + self.thinning.x * (ABOVE_LIGHT_DISPLAY - 1.0);
        }
        self
    }
}

/// The steam one frame of the pass marches.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct SteamMarch {
    pub(super) quality: SteamQuality,
    pub(super) downscale: u32,
    pub(super) uniform: SteamUniform,
    /// The number of the request it is drawn for ([`SteamScreen::ask_for`]).
    pub(super) request: u32,
}

impl SteamMarch {
    pub(super) fn vent_count(&self) -> u32 {
        self.uniform.counts.x
    }

    pub(super) fn for_request(self, request: u32) -> Self {
        Self { request, ..self }
    }
}

/// Whether the city the vats stand in shows: a visible city root, and no F2.
#[derive(SystemParam)]
pub(super) struct ShownCity<'w, 's> {
    roots: Query<'w, 's, &'static Visibility, With<CityRoot>>,
    blocks: Option<Res<'w, DistrictBlocks>>,
}

impl ShownCity<'_, '_> {
    pub(super) fn shows(&self) -> bool {
        self.blocks.as_deref() != Some(&DistrictBlocks::Hidden)
            && self
                .roots
                .iter()
                .any(|visibility| *visibility != Visibility::Hidden)
    }
}

// ---- Whether the steam is on screen ------------------------------------------------------------

/// The number no request has: what the render world holds before any and after a blocked frame.
const NO_REQUEST: u32 = 0;

/// The request the render world last drew the steam for. The main and the render world share it.
#[derive(Resource, Clone, Default)]
pub(super) struct DrawnRequest(Arc<AtomicU32>);

impl DrawnRequest {
    pub(super) fn drew(&self, request: u32) {
        self.0.store(request, Ordering::Relaxed);
    }

    pub(super) fn blocked(&self) {
        self.0.store(NO_REQUEST, Ordering::Relaxed);
    }

    fn number(&self) -> u32 {
        self.0.load(Ordering::Relaxed)
    }
}

/// An unbroken stretch of frames in which a camera carries the steam.
#[derive(Clone, Copy)]
struct Request {
    number: u32,
    /// The Home visit it was made in.
    visit: u32,
}

/// What the main world asked the pass to draw, and what the render world did with it. The render
/// world runs a frame behind, so a request that was withdrawn can still be drawn: each one has a
/// number of its own, and only a frame drawn for the open one counts.
#[derive(Resource, Default)]
pub(super) struct SteamScreen {
    open: Option<Request>,
    requests_made: u32,
    drawn: DrawnRequest,
}

impl SteamScreen {
    /// The handle the render world reports drawn frames through.
    pub(super) fn drawn_request(&self) -> DrawnRequest {
        self.drawn.clone()
    }

    /// Keeps the request open for the `visit` in which a camera carries the steam this frame,
    /// opening a new one when none is, and withdraws it when no camera does. Returns the open
    /// request's number.
    pub(super) fn ask_for(&mut self, visit: Option<u32>) -> Option<u32> {
        self.open = visit.map(|visit| match self.open {
            Some(request) if request.visit == visit => request,
            _ => {
                self.requests_made += 1;
                Request {
                    number: self.requests_made,
                    visit,
                }
            }
        });
        self.open.map(|request| request.number)
    }

    pub(super) fn is_drawn(&self) -> bool {
        self.open
            .is_some_and(|request| self.drawn.number() == request.number)
    }

    fn visit(&self) -> Option<u32> {
        self.open.map(|request| request.visit)
    }
}

// ---- The card wisps ----------------------------------------------------------------------------

/// A card wisp of a vent, in a module the city spawned.
#[derive(Component)]
struct VentCard;

/// The visibility a card had before the steam hid it.
#[derive(Component)]
struct HiddenBySteam {
    had: Visibility,
}

/// The systems that hide and show the cards. The pass's rider runs before them.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct SteamCards;

pub(super) fn add(app: &mut App) {
    add_steam_setting(app);
    let vents = SteamVents::parse(STEAM_RON)
        .unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
    app.insert_resource(vents).init_resource::<SteamScreen>();
    add_card_systems(app);
}

fn add_card_systems(app: &mut App) {
    app.configure_sets(
        PostUpdate,
        SteamCards
            .after(TransformSystems::Propagate)
            .before(VisibilitySystems::VisibilityPropagate),
    )
    .add_systems(
        PostUpdate,
        (
            tag_vent_cards,
            hide_vent_cards.run_if(steam_drawn),
            report_vent_cards.run_if(steam_drawn),
            show_vent_cards.run_if(not(steam_drawn)),
        )
            .chain()
            .in_set(SteamCards),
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

/// Scenes arrive whenever their module has loaded, so cards are tagged as their names appear.
fn tag_vent_cards(
    mut commands: Commands,
    vents: Res<SteamVents>,
    names: Query<(Entity, &Name), Added<Name>>,
) {
    for (entity, name) in &names {
        if vents.owns_card(name.as_str()) {
            commands.entity(entity).insert(VentCard);
        }
    }
}

fn steam_drawn(screen: Res<SteamScreen>) -> bool {
    screen.is_drawn()
}

type ShowingCards<'w, 's> =
    Query<'w, 's, (Entity, Option<&'static Visibility>), (With<VentCard>, Without<HiddenBySteam>)>;

fn hide_vent_cards(
    mut commands: Commands,
    cards: ShowingCards,
    parents: Query<&ChildOf>,
    roots: Query<(), With<CityRoot>>,
) {
    for (card, visibility) in &cards {
        if parents
            .iter_ancestors(card)
            .any(|ancestor| roots.contains(ancestor))
        {
            let had = visibility.copied().unwrap_or_default();
            commands
                .entity(card)
                .try_insert((HiddenBySteam { had }, Visibility::Hidden));
        }
    }
}

fn show_vent_cards(mut commands: Commands, cards: Query<(Entity, &HiddenBySteam)>) {
    for (card, hidden) in &cards {
        commands
            .entity(card)
            .try_insert(hidden.had)
            .try_remove::<HiddenBySteam>();
    }
}

/// What the cards' report has said in a visit.
#[derive(Default)]
struct CardReport {
    visit: u32,
    said_hidden: bool,
    said_missing: bool,
    searched: Duration,
}

impl CardReport {
    fn follow(&mut self, visit: u32) {
        if self.visit != visit {
            *self = Self {
                visit,
                ..Self::default()
            };
        }
    }
}

fn report_vent_cards(
    screen: Res<SteamScreen>,
    vents: Res<SteamVents>,
    hidden: Query<(), With<HiddenBySteam>>,
    time: Res<Time<Real>>,
    mut report: Local<CardReport>,
) {
    let Some(visit) = screen.visit() else {
        return;
    };
    report.follow(visit);
    let count = hidden.iter().count();
    if count > 0 {
        if !report.said_hidden {
            report.said_hidden = true;
            info!("Home steam: hid {count} vent cards");
        }
        return;
    }
    report.searched += time.delta();
    if report.searched >= CARDS_GRACE && !report.said_missing {
        report.said_missing = true;
        warn!(
            "Home steam: no vent card found below the city for the {} vents",
            vents.count()
        );
    }
}

/// The march's geometry and curves in Rust, for the tests: `home_weather.wesl`'s functions of the
/// same names. A change on one side belongs on the other.
#[cfg(test)]
pub(super) mod shader_mirror {
    use bevy::prelude::*;

    use super::{Vent, smoothstep};

    pub(crate) const BANK_WIND: Vec3 = Vec3::new(1.17, 0.0, -0.43);
    const STEAM_RISE_MS: f32 = 4.2;
    const STEAM_SPREAD: f32 = 2.2;
    const STEAM_LEAN_AT_MOUTH: f32 = 0.55;
    const STEAM_GUST_SHARE: f32 = 0.14;
    const STEAM_GUST_S: f32 = 13.0;
    const STEAM_SWAY_M: f32 = 5.0;
    const STEAM_SWAY_S: f32 = 7.0;
    const STEAM_SWAY_CROSS_S: f32 = 11.0;
    const STEAM_SWAY_CROSS_SHARE: f32 = 0.6;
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
    const STEAM_EXTINCTION: f32 = 0.34;
    const STEAM_MOUTH_THICK: f32 = 1.6;
    const STEAM_MOUTH_THICK_TO: f32 = 0.3;
    const STEAM_THINNING: f32 = 0.6;
    const STEAM_MOUTH_FADE_M: f32 = 1.5;
    const STEAM_TOP_FADE: f32 = 0.6;
    const STEAM_CROWN: f32 = 1.2;
    const STEAM_CREVICE: f32 = 0.6;
    const STEAM_CROWN_BIG: f32 = 2.2;
    const STEAM_CROWN_FINE: f32 = 1.4;
    const STEAM_SIDE: f32 = 0.45;
    const STEAM_PROBE_RADII: f32 = 0.5;
    const STEAM_WHITE: f32 = 1.2;
    const STEAM_WHITE_TO: f32 = 0.35;
    const STEAM_OPAQUE: f32 = 0.02;
    const STEAM_JITTER_WIDTH: f32 = 1.0;
    const STEAM_SHOWN_LINEAR: f32 = 1.047;
    const STEAM_SHOWN_SQUARE: f32 = 0.671;
    const STEAM_SHOWN_CUBE: f32 = 0.177;
    const STEAM_SHOWN_MAX: f32 = 1.65;
    const STEAM_VEIL_FROM: f32 = 0.8;
    const STEAM_VEIL_KNEE: f32 = 3.0;
    const STEAM_VEIL_TO: f32 = 9.0;
    pub(crate) const STEAM_VEIL_BODY: f32 = 0.4;
    pub(crate) const STEAM_VEIL_CORE: f32 = 0.08;
    /// The shader's `TAU`, `MIN_FALL` and `MIN_SLOPE`, listed with the march's constants.
    const TAU: f32 = std::f32::consts::TAU;
    const MIN_FALL: f32 = 0.00001;
    const MIN_SLOPE: f32 = 0.001;

    /// Every `const STEAM_...: f32` of the march shader, and its `TAU`, with the Rust value.
    pub(crate) const STEAM_CONSTANTS: [(&str, f32); 59] = [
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
        ("STEAM_OPAQUE", STEAM_OPAQUE),
        ("STEAM_JITTER_WIDTH", STEAM_JITTER_WIDTH),
        ("STEAM_SHOWN_LINEAR", STEAM_SHOWN_LINEAR),
        ("STEAM_SHOWN_SQUARE", STEAM_SHOWN_SQUARE),
        ("STEAM_SHOWN_CUBE", STEAM_SHOWN_CUBE),
        ("STEAM_SHOWN_MAX", STEAM_SHOWN_MAX),
        ("STEAM_VEIL_FROM", STEAM_VEIL_FROM),
        ("STEAM_VEIL_KNEE", STEAM_VEIL_KNEE),
        ("STEAM_VEIL_TO", STEAM_VEIL_TO),
        ("STEAM_VEIL_BODY", STEAM_VEIL_BODY),
        ("STEAM_VEIL_CORE", STEAM_VEIL_CORE),
        ("TAU", TAU),
    ];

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
    /// shader's `steam_share`, less its gate.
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

    /// Where step `index` of a march of `steps` samples, and how much of a step it covers.
    pub(crate) fn steam_stride(index: u16, steps: f32, jitter: f32) -> Vec2 {
        let covered = (steps - f32::from(index)).min(1.0);
        Vec2::new(f32::from(index) + jitter * covered, covered)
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
}

#[cfg(test)]
mod tests {
    use bevy::time::TimeUpdateStrategy;

    use super::{
        shader_mirror::{
            STEAM_VEIL_BODY, STEAM_VEIL_CORE, steam_axis, steam_chord, steam_cone, steam_keep,
            steam_share, steam_shown, steam_span, steam_stride, steam_veil, widest_reach,
        },
        *,
    };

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
    fn the_shipped_file_holds_the_four_vats_about_three_card_heights_tall() {
        let vents = shipped();
        let names: Vec<&str> = vents.0.iter().map(|vent| vent.name.as_str()).collect();
        assert_eq!(names, VENT_NAMES);
        let card_heights_m = [33.448, 24.049, 33.528, 23.557];
        for (vent, card) in vents.0.iter().zip(card_heights_m) {
            assert!(
                (vent.plume_m - 3.0 * card).abs() < 0.1,
                "{}: {} m",
                vent.name,
                vent.plume_m
            );
        }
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
                mouth: Vec4::new(307.0, 45.035, 72.4, 6.072),
                plume: Vec4::new(100.3, 0.0, 0.0, 0.0),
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
        steam_axis(vent, above, time).dot(shader_mirror::BANK_WIND.xz().normalize())
    }

    #[test]
    fn the_axis_bends_downwind_more_the_higher_it_gets_through_every_gust() {
        let vents = shipped();
        let vent = &vents.0[EAST_VENT];
        let (mut low, mut top) = (0.0, 0.0);
        for time in times(2002, 0.5) {
            let at_top = downwind(vent, vent.plume_m, time);
            assert!((18.0..42.0).contains(&at_top), "{time} s: {at_top} m");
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

    // ---- From above --------------------------------------------------------------------------

    /// A camera's forward, `down_deg` below level and turned `yaw` radians about the vertical.
    fn looking(down_deg: f32, yaw: f32) -> Vec3 {
        let down = down_deg.to_radians();
        Quat::from_rotation_y(yaw) * Vec3::new(0.0, -down.sin(), -down.cos())
    }

    /// How a camera that looks along `forward` sees the steam at `quality`, and the steps its
    /// march takes.
    fn seen(quality: SteamQuality, forward: Vec3) -> (Vec4, f32) {
        let march = shipped().march(quality).expect("a quality that marches");
        let uniform = march.uniform.for_view(forward, CompositeTarget::Hdr);
        let steps = uniform.counts.y as f32 * uniform.thinning.y;
        (uniform.thinning, steps)
    }

    fn assert_seen(quality: SteamQuality, down_deg: f32, thinning: Vec3, steps: f32) {
        let (seen_as, taken) = seen(quality, looking(down_deg, 0.0));
        let shown = Vec3::new(seen_as.x, seen_as.z, seen_as.w);
        assert!(
            shown.abs_diff_eq(thinning, 1.0e-4),
            "{quality:?} {down_deg}: {seen_as}"
        );
        assert!(
            (taken - steps).abs() < 1.0e-3,
            "{quality:?} {down_deg}: {taken}"
        );
    }

    /// Far, density and light of the whole steam and of the view from above.
    const AS_IT_IS: Vec3 = Vec3::new(0.0, 1.0, 1.0);
    const FROM_ABOVE: Vec3 = Vec3::new(1.0, ABOVE_DENSITY, ABOVE_LIGHT_HDR);

    #[test]
    fn the_steam_is_whole_up_to_the_openings_60_degrees_down() {
        for down_deg in [-30.0, 0.0, 20.0, 45.0, 60.0] {
            assert_seen(SteamQuality::High, down_deg, AS_IT_IS, 48.0);
            assert_seen(SteamQuality::Low, down_deg, AS_IT_IS, 24.0);
        }
    }

    #[test]
    fn from_80_degrees_down_the_view_is_from_above_marched_with_lows_steps() {
        for down_deg in [80.0, 86.0, 90.0] {
            assert_seen(SteamQuality::High, down_deg, FROM_ABOVE, 24.0);
            assert_seen(SteamQuality::Low, down_deg, FROM_ABOVE, 24.0);
        }
    }

    #[test]
    fn display_colour_is_brighter_from_above_and_fades_in_with_the_tilt() {
        let march = shipped().march(SteamQuality::High).expect("High marches");
        let light = |down_deg| {
            let forward = looking(down_deg, 0.0);
            let seen = march.uniform.for_view(forward, CompositeTarget::Display);
            seen.thinning.w
        };
        for (down_deg, expected) in [(20.0, 1.0), (60.0, 1.0), (70.0, 1.45), (80.0, 1.9)] {
            let found = light(down_deg);
            assert!((found - expected).abs() < 1.0e-4, "{down_deg}: {found}");
        }
    }

    #[test]
    fn at_70_degrees_down_the_view_is_half_way_over() {
        let halfway = AS_IT_IS.lerp(FROM_ABOVE, 0.5);
        assert_seen(SteamQuality::High, 70.0, halfway, 36.0);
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
            assert!(
                (-1.0e-3..0.5).contains(&(before.1 - now.1)),
                "{down_deg}: {now:?}"
            );
            before = now;
        }
    }

    #[test]
    fn an_orbiting_camera_keeps_what_its_tilt_gives() {
        let (thinning, steps) = seen(SteamQuality::High, looking(70.0, 0.0));
        for yaw in [1.0, 2.5, 4.0] {
            let turned = seen(SteamQuality::High, looking(70.0, yaw));
            assert!(turned.0.abs_diff_eq(thinning, 1.0e-4), "{yaw}: {turned:?}");
            assert!((turned.1 - steps).abs() < 1.0e-3, "{yaw}: {turned:?}");
        }
    }

    #[test]
    fn a_fractional_march_covers_the_span_once_and_adds_its_next_step_from_nothing() {
        let march = |steps: f32| {
            (0_u16..)
                .take_while(|&index| f32::from(index) < steps)
                .map(|index| steam_stride(index, steps, 0.5))
                .collect::<Vec<_>>()
        };
        assert_eq!(march(24.0).last(), Some(&Vec2::new(23.5, 1.0)));
        for steps in [24.0, 24.001, 31.7, 47.999, 48.0] {
            let covered: f32 = march(steps).iter().map(|stride| stride.y).sum();
            assert!((covered - steps).abs() < 1.0e-3, "{steps}: {covered}");
            assert!(
                march(steps).iter().all(|stride| stride.x < steps),
                "{steps}"
            );
        }
        assert!(march(24.001)[24].y < 0.01);
    }

    // ---- Hiding the cards --------------------------------------------------------------------

    const VISIT: u32 = 1;

    fn card_app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                50,
            )))
            .insert_resource(shipped())
            .init_resource::<SteamScreen>();
        add_card_systems(&mut app);
        app
    }

    /// Asks for the steam and reports it drawn, as the pass and its draw would.
    fn ask_and_draw(screen: &mut SteamScreen) -> u32 {
        let request = screen.ask_for(Some(VISIT)).expect("a request");
        screen.drawn_request().drew(request);
        request
    }

    fn draw_the_steam(app: &mut App) {
        ask_and_draw(&mut app.world_mut().resource_mut::<SteamScreen>());
        app.update();
    }

    fn spawn_module(app: &mut App, parent: Entity) -> Entity {
        app.world_mut()
            .spawn((ChildOf(parent), Visibility::default()))
            .id()
    }

    fn spawn_card(app: &mut App, parent: Entity, name: &str, had: Visibility) -> Entity {
        app.world_mut()
            .spawn((ChildOf(parent), Name::new(name.to_owned()), had))
            .id()
    }

    fn visibility(app: &App, entity: Entity) -> Visibility {
        *app.world()
            .get::<Visibility>(entity)
            .expect("the card's visibility")
    }

    fn a_city(app: &mut App) -> Entity {
        app.world_mut().spawn((CityRoot, Visibility::Visible)).id()
    }

    #[test]
    fn drawn_steam_hides_the_cards_and_gives_back_what_they_had() {
        let mut app = card_app();
        let city = a_city(&mut app);
        let module = spawn_module(&mut app, city);
        let visible = spawn_card(
            &mut app,
            module,
            "south-works-vent-1-wisp-00",
            Visibility::Visible,
        );
        let inherited = spawn_card(
            &mut app,
            module,
            "north-works-vent-2-wisp-01",
            Visibility::Inherited,
        );
        let chimney = spawn_card(
            &mut app,
            module,
            "south-works-chimney",
            Visibility::Inherited,
        );
        app.update();
        assert_eq!(visibility(&app, visible), Visibility::Visible);

        draw_the_steam(&mut app);
        assert_eq!(visibility(&app, visible), Visibility::Hidden);
        assert_eq!(visibility(&app, inherited), Visibility::Hidden);
        assert_eq!(visibility(&app, chimney), Visibility::Inherited);

        app.world_mut().resource_mut::<SteamScreen>().ask_for(None);
        app.update();
        assert_eq!(visibility(&app, visible), Visibility::Visible);
        assert_eq!(visibility(&app, inherited), Visibility::Inherited);
    }

    #[test]
    fn a_scene_that_arrives_late_has_its_cards_hidden_too() {
        let mut app = card_app();
        let city = a_city(&mut app);
        draw_the_steam(&mut app);
        let module = spawn_module(&mut app, city);
        let card = spawn_card(
            &mut app,
            module,
            "south-works-vent-2-wisp-03",
            Visibility::Inherited,
        );
        app.update();
        assert_eq!(visibility(&app, card), Visibility::Hidden);
    }

    #[test]
    fn a_card_outside_the_city_is_left_alone() {
        let mut app = card_app();
        let elsewhere = app.world_mut().spawn(Visibility::default()).id();
        let card = spawn_card(
            &mut app,
            elsewhere,
            "south-works-vent-1-wisp-00",
            Visibility::Inherited,
        );
        draw_the_steam(&mut app);
        assert_eq!(visibility(&app, card), Visibility::Inherited);
    }

    #[test]
    fn steam_that_a_blocked_pass_stopped_drawing_shows_the_cards_again() {
        let mut app = card_app();
        let city = a_city(&mut app);
        let card = spawn_card(
            &mut app,
            city,
            "south-works-vent-1-wisp-00",
            Visibility::Inherited,
        );
        draw_the_steam(&mut app);
        assert_eq!(visibility(&app, card), Visibility::Hidden);

        app.world()
            .resource::<SteamScreen>()
            .drawn_request()
            .blocked();
        app.update();
        assert_eq!(visibility(&app, card), Visibility::Inherited);
    }

    #[test]
    fn a_request_keeps_its_number_while_it_stays_open() {
        let mut screen = SteamScreen::default();
        let request = ask_and_draw(&mut screen);
        assert_eq!(screen.ask_for(Some(VISIT)), Some(request));
        assert!(screen.is_drawn());
    }

    #[test]
    fn a_frame_in_flight_for_a_withdrawn_request_hides_nothing() {
        let mut screen = SteamScreen::default();
        let withdrawn = ask_and_draw(&mut screen);
        screen.ask_for(None);
        assert!(!screen.is_drawn(), "no camera carries the steam");

        let open = screen.ask_for(Some(VISIT)).expect("a request");
        assert_ne!(open, withdrawn);
        // The pipelined render world finishes the frame it had of the withdrawn request.
        screen.drawn_request().drew(withdrawn);
        assert!(!screen.is_drawn());
        screen.drawn_request().drew(open);
        assert!(screen.is_drawn());
    }

    #[test]
    fn a_frame_drawn_in_an_earlier_visit_hides_nothing() {
        let mut screen = SteamScreen::default();
        ask_and_draw(&mut screen);
        screen.ask_for(Some(VISIT + 1));
        assert!(!screen.is_drawn());
    }
}
