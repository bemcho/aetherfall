//! The workshop steam (FX-07): dense, tall steam over the four vats of the two workshops, leaning
//! and drifting downwind. The Home weather pass marches it (`weather.rs`,
//! `assets/shaders/home_weather.wesl`); this module holds what only the steam needs.
//!
//! - **Vents.** `data/home/steam.ron`, in metres from the city root.
//! - **When.** While the Settings row "Workshop steam" (stored as `game.steam`) is Low or High and
//!   the city shows. It needs neither the sky nor the clouds. F2 hides it with the districts. Off
//!   is the default.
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

use crate::home::{art::city::CityRoot, districts::DistrictBlocks, text::HomeText};

/// The Settings row's key: `game.steam` in the settings file.
pub(super) const STEAM_SETTING: &str = "steam";

const STEAM_RON: &str = include_str!("../../../../../data/home/steam.ron");

/// The shader's array of vents (`struct Steam`).
const MAX_VENTS: usize = 8;

/// How long, in real time, the steam may be on screen with no card found before it says so.
const CARDS_GRACE: Duration = Duration::from_secs(3);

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
    pub(super) const DEFAULT: Self = Self::Off;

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
                steps: 16,
            }),
            Self::High => Some(SteamBudget {
                downscale: 2,
                steps: 32,
            }),
        }
    }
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
}

impl SteamUniform {
    /// The same vents for a composite no tonemapping follows: the march gives display colour.
    pub(super) fn in_display_colour(mut self) -> Self {
        self.counts.z = 1;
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

/// The Game tab's "Workshop steam" row: Off, Low and High, Off by default.
fn steam_row(text: &HomeText) -> GameRow {
    let choice = |value: &str| GameChoice {
        value: value.to_owned(),
        label: text.line(&format!("steam.quality.{value}")).to_owned(),
    };
    GameRow {
        key: STEAM_SETTING.to_owned(),
        label: text.line("steam.quality_label").to_owned(),
        choices: ["off", "low", "high"].map(choice).to_vec(),
        default: "off".to_owned(),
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

/// The march's reach test in Rust, for the tests: `steam_span` of `home_weather.wesl` under the
/// same name. A change on one side belongs on the other.
#[cfg(test)]
pub(super) mod shader_mirror {
    use bevy::prelude::*;

    use super::Vent;

    pub(crate) const BANK_WIND: Vec3 = Vec3::new(1.17, 0.0, -0.43);
    const STEAM_RISE_MS: f32 = 4.2;
    const STEAM_SPREAD: f32 = 2.2;
    const STEAM_CORE: f32 = 0.35;
    const STEAM_TURBULENCE: f32 = 1.0;
    const STEAM_FINE: f32 = 0.4;
    const STEAM_BOUND_SHARE: f32 = 1.7;
    const STEAM_COARSE_M: f32 = 80.0;
    const STEAM_FINE_M: f32 = 30.0;
    const STEAM_PUFF_LOW: f32 = 0.3;
    const STEAM_PUFF_RISE: f32 = 0.04;
    const STEAM_PUFF_HIGH: f32 = 0.62;
    const STEAM_BREAK_UP: f32 = 0.2;
    const STEAM_EXTINCTION: f32 = 0.36;
    const STEAM_THINNING: f32 = 0.6;
    const STEAM_MOUTH_FADE_M: f32 = 1.5;
    const STEAM_TOP_FADE: f32 = 0.88;
    const STEAM_BASE_SHADE: f32 = 0.75;
    const STEAM_SHADOW_STEP_M: f32 = 6.0;
    const STEAM_OPAQUE: f32 = 0.02;
    const STEAM_JITTER_WIDTH: f32 = 2.0;
    const STEAM_SHOWN_LINEAR: f32 = 1.084;
    const STEAM_SHOWN_SQUARE: f32 = 0.861;
    const STEAM_SHOWN_CUBE: f32 = 0.345;
    const STEAM_SHOWN_MAX: f32 = 1.2;
    /// The shader's `MIN_FALL` and `MIN_SLOPE`, listed with the march's constants.
    const MIN_FALL: f32 = 0.00001;
    const MIN_SLOPE: f32 = 0.001;

    /// Every `const STEAM_...: f32` of the march shader, with its Rust value.
    pub(crate) const STEAM_CONSTANTS: [(&str, f32); 24] = [
        ("STEAM_RISE_MS", STEAM_RISE_MS),
        ("STEAM_SPREAD", STEAM_SPREAD),
        ("STEAM_CORE", STEAM_CORE),
        ("STEAM_TURBULENCE", STEAM_TURBULENCE),
        ("STEAM_FINE", STEAM_FINE),
        ("STEAM_BOUND_SHARE", STEAM_BOUND_SHARE),
        ("STEAM_COARSE_M", STEAM_COARSE_M),
        ("STEAM_FINE_M", STEAM_FINE_M),
        ("STEAM_PUFF_LOW", STEAM_PUFF_LOW),
        ("STEAM_PUFF_RISE", STEAM_PUFF_RISE),
        ("STEAM_PUFF_HIGH", STEAM_PUFF_HIGH),
        ("STEAM_BREAK_UP", STEAM_BREAK_UP),
        ("STEAM_EXTINCTION", STEAM_EXTINCTION),
        ("STEAM_THINNING", STEAM_THINNING),
        ("STEAM_MOUTH_FADE_M", STEAM_MOUTH_FADE_M),
        ("STEAM_TOP_FADE", STEAM_TOP_FADE),
        ("STEAM_BASE_SHADE", STEAM_BASE_SHADE),
        ("STEAM_SHADOW_STEP_M", STEAM_SHADOW_STEP_M),
        ("STEAM_OPAQUE", STEAM_OPAQUE),
        ("STEAM_JITTER_WIDTH", STEAM_JITTER_WIDTH),
        ("STEAM_SHOWN_LINEAR", STEAM_SHOWN_LINEAR),
        ("STEAM_SHOWN_SQUARE", STEAM_SHOWN_SQUARE),
        ("STEAM_SHOWN_CUBE", STEAM_SHOWN_CUBE),
        ("STEAM_SHOWN_MAX", STEAM_SHOWN_MAX),
    ];

    /// `steam_shown`, for one channel: the tonemapper's curve on the steam's near-grey colours.
    pub(crate) fn steam_shown(linear: f32) -> f32 {
        let x = linear.min(STEAM_SHOWN_MAX);
        x * (STEAM_SHOWN_LINEAR - x * (STEAM_SHOWN_SQUARE - x * STEAM_SHOWN_CUBE))
    }

    /// The stretch of the ray `eye + direction * t` inside `vent`'s bound, clipped to the first
    /// surface at `end`; empty (x >= y) when it misses.
    pub(crate) fn steam_span(vent: &Vent, eye: Vec3, direction: Vec3, end: f32) -> Vec2 {
        let lean = BANK_WIND.xz() / STEAM_RISE_MS;
        let from = eye - Vec3::new(vent.east_m, vent.mouth_m, vent.south_m);
        let origin = from.xz() - lean * from.y;
        let slope = direction.xz() - lean * direction.y;
        let radius = vent.radius_m * (1.0 + STEAM_SPREAD) * STEAM_BOUND_SHARE;
        let a = slope.dot(slope);
        let b = origin.dot(slope);
        let c = origin.dot(origin) - radius * radius;
        let mut span = Vec2::new(0.0, end);
        if a > MIN_SLOPE * MIN_SLOPE {
            let disc = b * b - a * c;
            if disc <= 0.0 {
                return Vec2::ZERO;
            }
            let half_chord = disc.sqrt();
            span = Vec2::new(
                span.x.max((-b - half_chord) / a),
                span.y.min((-b + half_chord) / a),
            );
        } else if c > 0.0 {
            return Vec2::ZERO;
        }
        if direction.y.abs() > MIN_FALL {
            let mouth = -from.y / direction.y;
            let top = (vent.plume_m - from.y) / direction.y;
            span = Vec2::new(span.x.max(mouth.min(top)), span.y.min(mouth.max(top)));
        } else if from.y < 0.0 || from.y > vent.plume_m {
            return Vec2::ZERO;
        }
        span
    }

    /// How far the plume's axis has leaned `above` metres over the mouth.
    pub(crate) fn lean_at(above: f32) -> Vec2 {
        BANK_WIND.xz() * (above / STEAM_RISE_MS)
    }

    /// The radius of the bound of `vent`.
    pub(crate) fn bound_radius(vent: &Vent) -> f32 {
        vent.radius_m * (1.0 + STEAM_SPREAD) * STEAM_BOUND_SHARE
    }

    /// The widest the noise can pull the plume's edge, in radii.
    pub(crate) fn widest_edge() -> f32 {
        1.0 + 0.5 * (STEAM_TURBULENCE + STEAM_FINE)
    }

    pub(crate) const BOUND_SHARE: f32 = STEAM_BOUND_SHARE;
}

#[cfg(test)]
mod tests {
    use bevy::time::TimeUpdateStrategy;

    use super::{
        shader_mirror::{BOUND_SHARE, bound_radius, lean_at, steam_shown, steam_span, widest_edge},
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
        assert_eq!(SteamQuality::DEFAULT, SteamQuality::Off);
        assert_eq!(SteamQuality::from_setting(None), Ok(SteamQuality::Off));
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
    const TONEMAPPED_GREYS: [(f32, f32); 6] = [
        (0.1, 0.1014),
        (0.2, 0.1861),
        (0.4, 0.3180),
        (0.6, 0.4171),
        (0.8, 0.4956),
        (1.0, 0.5544),
    ];

    /// The sRGB level, 0 to 255, a linear value is shown as.
    fn display_level(linear: f32) -> f32 {
        255.0 * Srgba::from(LinearRgba::rgb(linear, linear, linear)).red
    }

    #[test]
    fn the_display_colour_stays_within_three_levels_of_the_tonemapper() {
        for (linear, tonemapped) in TONEMAPPED_GREYS {
            let apart = (display_level(steam_shown(linear)) - display_level(tonemapped)).abs();
            assert!(apart <= 3.0, "{linear}: {apart} levels apart");
        }
    }

    #[test]
    fn the_uniform_carries_the_count_and_each_vent_in_the_shaders_terms() {
        let march = shipped().march(SteamQuality::High).expect("High marches");
        assert_eq!(march.uniform.counts, UVec4::new(4, 32, 0, 0));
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

    fn mouth_of(vent: &Vent) -> Vec3 {
        Vec3::new(vent.east_m, vent.mouth_m, vent.south_m)
    }

    fn leaning_axis_at(vent: &Vent, above: f32) -> Vec3 {
        let lean = lean_at(above);
        mouth_of(vent) + Vec3::new(lean.x, above, lean.y)
    }

    #[test]
    fn the_axis_leans_twenty_to_thirty_five_metres_at_the_top_of_a_hundred_metre_plume() {
        let lean = lean_at(100.0).length();
        assert!((20.0..35.0).contains(&lean), "{lean} m");
    }

    #[test]
    fn a_ray_across_the_leaning_axis_runs_through_the_bound() {
        let vents = shipped();
        let vent = &vents.0[EAST_VENT];
        for above in [1.0, vent.plume_m * 0.5, vent.plume_m - 1.0] {
            let on_axis = leaning_axis_at(vent, above);
            let span = steam_span(vent, on_axis + Vec3::Z * 400.0, Vec3::NEG_Z, END);
            assert!(span.x < 400.0 && span.y > 400.0, "{above} m: {span}");
        }
    }

    #[test]
    fn a_ray_beside_over_or_under_the_bound_misses_it() {
        let vents = shipped();
        let vent = &vents.0[EAST_VENT];
        let radius = bound_radius(vent);
        let high = vent.plume_m * 0.5;
        let beside = leaning_axis_at(vent, high) + Vec3::new(radius * 1.2, 0.0, 400.0);
        let over = leaning_axis_at(vent, vent.plume_m) + Vec3::new(0.0, 1.0, 400.0);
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
        let eye = leaning_axis_at(vent, vent.plume_m * 0.5) + Vec3::Z * 400.0;
        let span = steam_span(vent, eye, Vec3::NEG_Z, 100.0);
        assert!(span.x >= span.y, "{span}");
    }

    #[test]
    fn the_bound_holds_the_widest_edge_the_noise_can_make() {
        assert!(BOUND_SHARE >= widest_edge() - 1.0e-6);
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
