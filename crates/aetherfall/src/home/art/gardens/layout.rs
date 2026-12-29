//! The gardens release (`<city dir>/../gardens/`), read and checked before a single plant spawns.
//!
//! The schema is the `SCHEMA` section of `tools/check_garden_layout.py`, which 3d_assets runs on a
//! release before shipping it. That tool is stricter on purpose: it also refuses what this reader
//! never looks at, such as an unlisted file or the inside of a species GLB. Every file the game
//! reads is pinned by `SHA256SUMS`. A file that differs from its line is a pin mismatch. The check
//! reads the whole required payload off the main thread and parses the same bytes it checked.
//!
//! The detail and distance tiers are every species' and every plant's. A release may also have a
//! close tier, for the species that have a close mesh, and may give a species the share of light
//! that passes through its leaves. What is half there refuses the release.
//!
//! A release may also have far shapes, each one mesh that stands from afar for the plants that name
//! it (`far.rs`).
//!
//! The check opens no file of `species/close/`: Low and High never wait for one. It holds each close
//! mesh to its line in `SHA256SUMS`, and Ultra reads the file against it (`check_close_file`,
//! `swap.rs`). A close mesh without a line, or whose file fails later, does not refuse the release:
//! that species alone loses its close mesh (`GardenRelease::has_usable_close`). A file there that
//! no species declares is ignored.
//!
//! A release may give a species with a close mesh one more form, between that mesh and the detail
//! mesh, in its `middle` block. Its plants have no rows of their own for it: it stands as the
//! detail mesh does. The check reads its file, in `species/middle/`, and the maps the forms share
//! there, and a fault in them costs the species the form alone: it refuses nothing.
//! `species/middle/` holds no other file that is read.
//!
//! The close meshes may name their images in `species/close/maps/`, which they share. Ultra reads
//! those files against their lines before it asks for any close mesh (`check_close_maps`). Which
//! mesh names which file is not known, so a map that is bad, missing or without a line costs every
//! species its close mesh.
//!
//! A release may say how far each plant's shadow goes (`shadow_m`), and for which city and sun that
//! was traced (`shadows`). Lengths traced in another city than the installed one are left unused.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt, fs,
    io::{self, Read},
    path::{Path, PathBuf},
};

use bevy::{
    log::{info, warn},
    math::Vec3,
};
use serde::{Deserialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};

use super::subtractions::{FloweringCover, PlanError, Subtraction};
use super::{casting::REACH_M, is_soil_sheet, preset};
use crate::graphics::StartupGraphics;
use crate::home::art::city::{
    CityProblem, folder_of_this_launch, gardens_folder, installed_register_digest,
};

const SUMS: &str = "SHA256SUMS";
const LAYOUT: &str = "garden-layout.json";
const SUBTRACTIONS: &str = "subtractions.json";
const FLOWERING: &str = "flowering.json";
const HASH_BLOCK_BYTES: usize = 1 << 20;
/// The layout format this game reads.
const FORMAT: u32 = 1;
/// A species may not take the name of the study's all-near inspection assemblies.
const ASSEMBLY_PREFIX: &str = "gardens-";
/// The folder of the far shapes, relative to the gardens folder.
const FAR_FOLDER: &str = "far/";

/// The meshes of a species, nearest first: the close one, for a plant that stands large on screen,
/// which not every species has; the middle one, which a species with a close one may have; the
/// detail one and the distance one, which every species has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Tier {
    Close,
    Middle,
    Detail,
    Distance,
}

impl Tier {
    /// The tier list of a release with a close tier: the tiers its rows give values for.
    pub(super) const ALL: [Self; 3] = [Self::Close, Self::Detail, Self::Distance];
    /// Every mesh a plant can be drawn from, nearest first: [`Self::ALL`] and the middle form.
    pub(super) const EVERY_FORM: [Self; 4] =
        [Self::Close, Self::Middle, Self::Detail, Self::Distance];
    /// The tiers every species and plant has, and the tier list of a release without a close one.
    pub(super) const EVERY_PLANT: [Self; 2] = [Self::Detail, Self::Distance];

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Close => "close",
            Self::Middle => "middle",
            Self::Detail => "detail",
            Self::Distance => "distance",
        }
    }

    /// Whether Ultra alone holds and draws the meshes of this tier.
    pub(super) fn is_ultras_alone(self) -> bool {
        matches!(self, Self::Close | Self::Middle)
    }
}

/// One value for each tier, as the release's files give them: `close` only where there is a close
/// mesh.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub(super) struct PerTier<T> {
    pub(super) close: Option<T>,
    pub(super) detail: T,
    pub(super) distance: T,
}

impl<T> PerTier<T> {
    /// The value of `tier`; `None` for the close tier where there is no close mesh. The middle
    /// form has no value of its own in a plant's rows: it stands as the detail mesh does. Its
    /// bounds are its own (`GardenRelease::bounds_of`).
    pub(super) fn of(&self, tier: Tier) -> Option<&T> {
        match tier {
            Tier::Close => self.close.as_ref(),
            Tier::Middle | Tier::Detail => Some(&self.detail),
            Tier::Distance => Some(&self.distance),
        }
    }
}

/// What the release takes out of the city, for each of the city's two tiers.
#[derive(Clone, Debug, Deserialize)]
pub(super) struct Subtractions {
    pub(super) detail: Vec<Subtraction>,
    pub(super) distance: Vec<Subtraction>,
}

/// A species mesh's bounds in its own units: the farthest point from its Y axis, its lowest Y
/// and its Y extent.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub(super) struct SpeciesBounds {
    pub(super) radius: f32,
    pub(super) base: f32,
    pub(super) height: f32,
}

/// A species' form between its close mesh and its detail mesh: the bounds of its mesh, and the
/// metres to which it shows.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub(super) struct MiddleForm {
    #[serde(flatten)]
    pub(super) bounds: SpeciesBounds,
    pub(super) until_m: f32,
}

/// A mesh hangs when more than this share of its height lies below its origin. The releases'
/// upright plants dip less than a tenth of theirs; their mats with hanging bunches reach a third
/// and more, their ivy all of it.
const HANGING_DEPTH_SHARE: f32 = 0.2;

impl SpeciesBounds {
    /// Whether the plant holds on at its origin and hangs below it, rather than growing up.
    pub(super) fn hangs(&self) -> bool {
        -self.base > HANGING_DEPTH_SHARE * self.height
    }

    /// Whether these can be a mesh's bounds.
    fn is_true(&self) -> bool {
        positive(self.radius) && self.base.is_finite() && positive(self.height)
    }
}

/// One plant of the release: metres from the city deck, X east, Y up, Z south.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(super) struct Plant {
    pub(super) id: String,
    pub(super) species: String,
    pub(super) east: f32,
    pub(super) south: f32,
    /// Radians about +Y.
    pub(super) yaw: f32,
    /// The drawn plant's height and radius in metres, which set its projected size.
    pub(super) height: f32,
    pub(super) radius: f32,
    /// The Y of the mesh origin in each tier.
    pub(super) elevation: PerTier<f32>,
    /// The tier's mesh scale: [horizontal, vertical].
    pub(super) scale: PerTier<[f32; 2]>,
    /// The number of the far shape that stands for the plant from afar.
    pub(super) far: Option<usize>,
    /// How far along the sun's ray, from the middle of the plant's box, its shadow was traced to
    /// go, on lines 2.5 cm apart.
    pub(super) shadow_m: Option<f32>,
}

/// The city and the sun for which the plants' `shadow_m` were traced. The release's
/// `shadows.gardens`, what else they were traced from, is not read here: the release check
/// (`tools/check_garden_layout.py`) refuses lengths that are older than that.
#[derive(Deserialize)]
struct ShadowTrace {
    /// The digest of the city's register.
    city: String,
    to_sun: [f32; 3],
}

impl ShadowTrace {
    /// The direction to the sun, of length one; `None` where the numbers give no direction.
    fn direction_to_sun(&self) -> Option<Vec3> {
        Vec3::from(self.to_sun).try_normalize()
    }
}

/// One mesh that stands from afar for all plants that name it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(super) struct FarShape {
    pub(super) file: String,
    /// Which of the file's meshes it is.
    pub(super) mesh: usize,
    /// The distance from the shape's middle at which it takes over.
    pub(super) from_m: f32,
    /// The middle of its box, in the plants' metres, and half the box's sides. The mesh's points
    /// count from the middle.
    pub(super) middle: [f32; 3],
    pub(super) half: [f32; 3],
    pub(super) two_sided: bool,
    /// The species whose glow it has.
    pub(super) glow: Option<String>,
}

impl FarShape {
    /// The farthest from its middle that one of its plants may stand.
    pub(super) fn radius_m(&self) -> f32 {
        Vec3::from(self.half).length()
    }

    /// Whether the mesh of `plant` stands within the box's sphere in every tier.
    fn holds(&self, plant: &Plant) -> bool {
        let middle = Vec3::from(self.middle);
        Tier::ALL
            .into_iter()
            .filter_map(|tier| plant.elevation.of(tier))
            .all(|&up| middle.distance(Vec3::new(plant.east, up, plant.south)) <= self.radius_m())
    }
}

/// The far shapes of a release: none, if it gives none.
#[derive(Clone, Debug, Default, Deserialize)]
pub(super) struct FarShapes {
    /// The share of light that passes through the shapes at Ultra, 0 to 1.
    leaf_light: f32,
    shapes: Vec<FarShape>,
}

/// `garden-layout.json` as the release writes it.
#[derive(Deserialize)]
struct LayoutFile {
    format: u32,
    city: String,
    tiers: Vec<Tier>,
    species: BTreeMap<String, PerTier<SpeciesBounds>>,
    counts: PerTier<BTreeMap<String, usize>>,
    plants: Vec<Plant>,
    /// Species to the share of light that passes through its leaves, 0 to 1.
    #[serde(default)]
    diffuse_transmission: BTreeMap<String, f32>,
    #[serde(default)]
    far: FarShapes,
    #[serde(default)]
    shadows: Option<ShadowTrace>,
    /// Species to its form between its close mesh and its detail mesh.
    #[serde(default)]
    middle: BTreeMap<String, MiddleForm>,
}

#[derive(Deserialize)]
struct FloweringFile {
    keep: Vec<FloweringCover>,
}

/// A checked release: its species, its plants, and what it changes in the city.
#[derive(Clone, Debug)]
pub(super) struct GardenRelease {
    /// Identifies the verified models, textures and placements as a set.
    pub(super) manifest: [u8; 32],
    pub(super) profile: StartupGraphics,
    pub(super) species: BTreeMap<String, PerTier<SpeciesBounds>>,
    pub(super) plants: Vec<Plant>,
    pub(super) subtractions: Subtractions,
    pub(super) flowering: Vec<FloweringCover>,
    /// The sun under which the plants' `shadow_m` hold. `None` where they are not to be used.
    traced_to_sun: Option<Vec3>,
    diffuse_transmission: BTreeMap<String, f32>,
    far: FarShapes,
    /// The `SHA256SUMS` line of each close mesh that has one, by species.
    close_pins: BTreeMap<String, String>,
    /// The `SHA256SUMS` line of each listed map of the close meshes, by file.
    close_map_pins: BTreeMap<String, String>,
    /// The listed files of the close meshes' folder that no species declares, its maps aside.
    stray_close: Vec<String>,
    /// The species whose close mesh is given up, each with why.
    lost_close: BTreeMap<String, GardenError>,
    /// The species whose close mesh is late: not drawn from until all that is late has settled.
    late_close: BTreeSet<String>,
    /// The species whose middle form is late, likewise.
    late_middle: BTreeSet<String>,
    /// The middle forms that can be used, by species.
    middle: BTreeMap<String, MiddleForm>,
    /// The species whose middle form's files did not pass the check, each with why.
    faulty_middle: BTreeMap<String, GardenError>,
}

impl GardenRelease {
    /// Apply only after validating the complete layout and its file checksums. Preserve source order
    /// and keep species declarations for plants added later inside greenhouses.
    pub(super) fn for_profile(mut self, profile: StartupGraphics) -> Self {
        if profile == StartupGraphics::Full {
            return self;
        }
        self.profile = profile;
        let keep = preset::select(&self.plants, profile);
        // A far mesh depicts its whole group. If even one member was removed, let the
        // survivors use their own distance meshes out to their normal cull range.
        let mut whole = vec![profile != StartupGraphics::Minimum; self.far.shapes.len()];
        for (plant, keep) in self.plants.iter().zip(&keep) {
            if !keep && let Some(group) = plant.far {
                whole[group] = false;
            }
        }
        let mut remap = vec![None; whole.len()];
        for (i, shape) in std::mem::take(&mut self.far.shapes).into_iter().enumerate() {
            if whole[i] {
                remap[i] = Some(self.far.shapes.len());
                self.far.shapes.push(shape);
            }
        }
        let mut kept = keep.into_iter();
        self.plants.retain_mut(|plant| {
            plant.far = plant.far.and_then(|group| remap[group]);
            kept.next().expect("one decision per plant")
        });
        self.close_pins
            .retain(|name, _| preset::close(profile, name));
        self.lost_close
            .retain(|name, _| preset::close(profile, name));
        self.middle.retain(|name, _| preset::close(profile, name));
        self.faulty_middle
            .retain(|name, _| preset::close(profile, name));
        let beds = self
            .plants
            .iter()
            .filter(|p| is_soil_sheet(&p.species))
            .count();
        let detail = self
            .species
            .keys()
            .filter(|name| self.base_tiers(name).contains(&Tier::Detail))
            .count();
        info!(
            "Home garden preset: {profile} plants={} beds={beds} detail={detail} close={} far={}",
            self.plants.len() - beds,
            self.close_pins.len(),
            self.far.shapes.len()
        );
        self
    }

    pub(super) fn base_tiers(&self, name: &str) -> &'static [Tier] {
        preset::base_tiers(self.profile, name)
    }

    /// Whether any species of the release has a close mesh, usable or not.
    pub(super) fn has_close_tier(&self) -> bool {
        self.species.values().any(|bounds| bounds.close.is_some())
    }

    /// Whether `species` has a close mesh that can be used: the one answer to which species Ultra
    /// draws from a close mesh.
    pub(super) fn has_usable_close(&self, species: &str) -> bool {
        self.close_pins.contains_key(species)
            && !self.lost_close.contains_key(species)
            && !self.late_close.contains(species)
    }

    /// The metres to which the middle form of `species` shows, if it has one that can be used.
    pub(super) fn middle_until_m(&self, species: &str) -> Option<f32> {
        self.middle
            .get(species)
            .filter(|_| !self.late_middle.contains(species))
            .map(|form| form.until_m)
    }

    /// The bounds of the mesh of `species` in `tier`, if it has one there; of a middle form only
    /// while it is not given up, late or not.
    pub(super) fn bounds_of(&self, species: &str, tier: Tier) -> Option<&SpeciesBounds> {
        match tier {
            Tier::Middle => self.middle.get(species).map(|form| &form.bounds),
            Tier::Close | Tier::Detail | Tier::Distance => self.species.get(species)?.of(tier),
        }
    }

    /// Gives up the middle form of `species`: it is drawn as without one.
    pub(super) fn lose_middle(&mut self, species: &str) {
        self.middle.remove(species);
        self.late_middle.remove(species);
    }

    /// The species whose middle form's files did not pass the check, each with why.
    pub(super) fn faulty_middle(&self) -> &BTreeMap<String, GardenError> {
        &self.faulty_middle
    }

    /// The `SHA256SUMS` line of the close mesh of `species`, if it has one.
    pub(super) fn close_pin(&self, species: &str) -> Option<&str> {
        self.close_pins.get(species).map(String::as_str)
    }

    /// The `SHA256SUMS` line of each listed map of the close meshes, by file.
    pub(super) fn close_map_pins(&self) -> &BTreeMap<String, String> {
        &self.close_map_pins
    }

    /// The listed files of the close meshes' folder that no species declares, its maps aside.
    pub(super) fn stray_close(&self) -> &[String] {
        &self.stray_close
    }

    /// Gives up the close mesh of `species` for what is wrong with its file. The first reason
    /// stays. Its middle form is no longer awaited either.
    pub(super) fn lose_close(&mut self, species: &str, why: GardenError) {
        self.lost_close.entry(species.to_owned()).or_insert(why);
        self.late_close.remove(species);
        self.late_middle.remove(species);
    }

    /// The species whose close mesh is given up, each with why.
    pub(super) fn lost_close(&self) -> &BTreeMap<String, GardenError> {
        &self.lost_close
    }

    /// Notes that the gardens are planted without the close mesh or the middle form of `species`,
    /// which is late.
    pub(super) fn note_late(&mut self, tier: Tier, species: &str) {
        let late = match tier {
            Tier::Close => &mut self.late_close,
            Tier::Middle => &mut self.late_middle,
            Tier::Detail | Tier::Distance => return,
        };
        late.insert(species.to_owned());
    }

    pub(super) fn late_close(&self) -> &BTreeSet<String> {
        &self.late_close
    }

    pub(super) fn late_middle(&self) -> &BTreeSet<String> {
        &self.late_middle
    }

    pub(super) fn has_late(&self) -> bool {
        !(self.late_close.is_empty() && self.late_middle.is_empty())
    }

    /// Nothing is late any more: all of it has settled, or is to be waited for anew.
    pub(super) fn end_lateness(&mut self) {
        self.late_close.clear();
        self.late_middle.clear();
    }

    /// How far the shadow of `plant` goes, and the direction to the sun for which that holds.
    pub(super) fn traced_shadow(&self, plant: &Plant) -> Option<(f32, Vec3)> {
        plant.shadow_m.zip(self.traced_to_sun)
    }

    pub(super) fn far_shapes(&self) -> &[FarShape] {
        &self.far.shapes
    }

    /// The share of light that Ultra lets through the far shapes, 0 to 1: none without a close
    /// tier, as for the plants (`leaf_light`).
    pub(super) fn far_leaf_light(&self) -> f32 {
        if self.has_close_tier() {
            self.far.leaf_light
        } else {
            0.0
        }
    }

    /// The far shape that stands for `plant` from afar.
    pub(super) fn far_shape_of(&self, plant: &Plant) -> Option<&FarShape> {
        self.far.shapes.get(plant.far?)
    }

    /// The share of light that Ultra lets through the leaves of `species`, 0 to 1. A release
    /// without a close tier gives none, so that Ultra plants it exactly as High does.
    pub(super) fn leaf_light(&self, species: &str) -> f32 {
        if !self.has_close_tier() {
            return 0.0;
        }
        self.diffuse_transmission
            .get(species)
            .copied()
            .unwrap_or_default()
    }
}

/// What a refusal says in the log: `Home: gardens unavailable reason=<word>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Refusal {
    Missing,
    Pin,
    Invalid,
    /// The release was fitted to another city than the installed one.
    OtherCity,
}

impl fmt::Display for Refusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Missing => "missing",
            Self::Pin => "pin",
            Self::Invalid => "invalid",
            Self::OtherCity => "other-city",
        })
    }
}

/// Why the gardens cannot be shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum GardenError {
    /// The launch names no city folder to look beside.
    CityFolder(CityProblem),
    MissingFolder(PathBuf),
    MissingFile(String),
    Unreadable {
        file: String,
        reason: String,
    },
    /// The file differs from its `SHA256SUMS` line.
    PinMismatch {
        file: String,
    },
    Invalid {
        file: String,
        reason: String,
    },
    /// The digests of the register the release was fitted to and of the installed one.
    OtherCity {
        fitted: String,
        installed: &'static str,
    },
    /// The loaded city is not the one the subtractions were fitted to.
    Plan(PlanError),
    /// Files that pass the pins and then do not load: the first by name, and how many.
    DoesNotLoad {
        first: String,
        count: usize,
    },
    /// A replacement arrived without a flowering cover it must keep.
    LostCover {
        module: String,
        cover: String,
    },
    /// The plants' shader is there and a pipeline of it cannot be built.
    BrokenShader {
        reason: String,
    },
}

impl GardenError {
    pub(super) fn refusal(&self) -> Refusal {
        match self {
            Self::CityFolder(CityProblem::NoDataFolder)
            | Self::MissingFolder(_)
            | Self::MissingFile(_) => Refusal::Missing,
            Self::PinMismatch { .. } => Refusal::Pin,
            Self::OtherCity { .. } => Refusal::OtherCity,
            Self::CityFolder(_)
            | Self::Unreadable { .. }
            | Self::Invalid { .. }
            | Self::Plan(_)
            | Self::DoesNotLoad { .. }
            | Self::LostCover { .. }
            | Self::BrokenShader { .. } => Refusal::Invalid,
        }
    }

    fn invalid(file: &str, reason: impl Into<String>) -> Self {
        Self::Invalid {
            file: file.to_owned(),
            reason: reason.into(),
        }
    }
}

impl fmt::Display for GardenError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CityFolder(problem) => problem.fmt(formatter),
            Self::MissingFolder(path) => {
                write!(
                    formatter,
                    "the gardens folder {} is missing",
                    path.display()
                )
            }
            Self::MissingFile(file) => write!(formatter, "the gardens file {file} is missing"),
            Self::Unreadable { file, reason } => {
                write!(
                    formatter,
                    "the gardens file {file} cannot be read: {reason}"
                )
            }
            Self::PinMismatch { file } => {
                write!(formatter, "the gardens file {file} differs from {SUMS}")
            }
            Self::Invalid { file, reason } => {
                write!(formatter, "the gardens file {file} is not valid: {reason}")
            }
            Self::OtherCity { fitted, installed } => write!(
                formatter,
                "the gardens fit the city with register {fitted}, not the installed {installed}"
            ),
            Self::Plan(error) => error.fmt(formatter),
            Self::DoesNotLoad { first, count } => {
                write!(formatter, "{first} does not load (files lost: {count})")
            }
            Self::LostCover { module, cover } => write!(
                formatter,
                "the replacement of {module} does not show its cover {cover:?}"
            ),
            Self::BrokenShader { reason } => {
                write!(formatter, "the plants' shader cannot be built: {reason}")
            }
        }
    }
}

/// The gardens folder of this launch's environment: beside its city folder.
pub(super) fn discover_gardens_folder() -> Result<PathBuf, GardenError> {
    folder_of_this_launch()
        .map(|city| gardens_folder(&city))
        .map_err(GardenError::CityFolder)
}

/// The species mesh of `tier`, relative to the gardens folder.
pub(super) fn species_file(tier: Tier, species: &str) -> String {
    format!("species/{}/{species}.glb", tier.name())
}

/// A full fixture release without starting the optional map check.
#[cfg(test)]
pub(super) fn read_release(folder: &Path) -> Result<GardenRelease, GardenError> {
    read_for_planting(folder, StartupGraphics::Full, |_| {})
}

/// Check the release and select its planting. Once the layout and declared pins are known,
/// the caller can start reading optional maps while this worker checks the required files.
/// No mesh is loaded until the release passes.
pub(super) fn read_for_planting(
    folder: &Path,
    profile: StartupGraphics,
    start_maps: impl FnOnce(&BTreeMap<String, String>),
) -> Result<GardenRelease, GardenError> {
    if !folder.is_dir() {
        return Err(GardenError::MissingFolder(folder.to_owned()));
    }
    let manifest = read_text(folder, SUMS)?;
    let sums = parse_sums(&manifest)?;
    let layout: LayoutFile = read_pinned_json(folder, LAYOUT, &sums)?;
    let subtractions: Subtractions = read_pinned_json(folder, SUBTRACTIONS, &sums)?;
    let flowering: FloweringFile = read_pinned_json(folder, FLOWERING, &sums)?;
    check_layout(&layout, &sums)?;
    let (close_pins, lost_close) = pin_close_meshes(&layout.species, &sums);
    let stray_close = stray_close_files(&layout.species, &sums);
    let close_map_pins = pin_maps(&sums, Tier::Close);
    check_subtractions(&subtractions, &sums)?;
    check_flowering(&flowering.keep)?;
    if !close_map_pins.is_empty() && close_pins.keys().any(|name| preset::close(profile, name)) {
        start_maps(&close_map_pins);
    }
    check_pins(
        folder,
        sums.iter().filter(|(file, _)| {
            !matches!(file.as_str(), LAYOUT | SUBTRACTIONS | FLOWERING)
                && !is_checked_on_its_own(file)
        }),
    )?;
    let traced_to_sun = sun_of_usable_lengths(layout.shadows.as_ref(), &layout.plants);
    let (middle, faulty_middle) = check_middle_files(folder, layout.middle, &sums);
    Ok(GardenRelease {
        manifest: Sha256::digest(manifest.as_bytes()).into(),
        profile: StartupGraphics::Full,
        species: layout.species,
        plants: layout.plants,
        subtractions,
        flowering: flowering.keep,
        traced_to_sun,
        diffuse_transmission: layout.diffuse_transmission,
        far: layout.far,
        close_pins,
        close_map_pins,
        stray_close,
        lost_close,
        late_close: BTreeSet::new(),
        late_middle: BTreeSet::new(),
        middle,
        faulty_middle,
    }
    .for_profile(profile))
}

/// The sun for which the plants' `shadow_m` hold, if they were traced in the installed city.
/// Lengths of another city, or of no named one, are left unused with a warning.
fn sun_of_usable_lengths(shadows: Option<&ShadowTrace>, plants: &[Plant]) -> Option<Vec3> {
    let traced_in = match shadows {
        Some(trace) if trace.city == installed_register_digest() => {
            info!(
                "Home: gardens shadow lengths read, for the traced sun only: {} of {} plants have one",
                plants
                    .iter()
                    .filter(|plant| plant.shadow_m.is_some())
                    .count(),
                plants.len()
            );
            return trace.direction_to_sun();
        }
        Some(trace) => trace.city.as_str(),
        None if plants.iter().any(|plant| plant.shadow_m.is_some()) => "(none named)",
        None => return None,
    };
    warn!(
        "Home: gardens shadow lengths unused: traced in the city with register {traced_in}, not \
         the installed {}",
        installed_register_digest()
    );
    None
}

/// The folder of the meshes of `tier`, relative to the gardens folder.
fn tier_folder(tier: Tier) -> String {
    format!("species/{}/", tier.name())
}

/// The folder of the images that the meshes of `tier` share, relative to the gardens folder.
fn maps_folder(tier: Tier) -> String {
    format!("{}maps/", tier_folder(tier))
}

/// The folder of the images that the close meshes name, relative to the gardens folder.
pub(super) fn close_maps_folder() -> String {
    maps_folder(Tier::Close)
}

/// The lines of `sums` for the maps of the meshes of `tier`.
fn pin_maps(sums: &BTreeMap<String, String>, tier: Tier) -> BTreeMap<String, String> {
    let maps = maps_folder(tier);
    sums.iter()
        .filter(|(file, _)| file.starts_with(&maps))
        .map(|(file, sha256)| (file.clone(), sha256.clone()))
        .collect()
}

/// Reads every map of the close meshes against its line in `pins`, and refuses a file of their
/// folder that has none: a mesh that names it would draw it unread.
pub(super) fn check_close_maps(
    folder: &Path,
    pins: &BTreeMap<String, String>,
) -> Result<(), GardenError> {
    check_maps(folder, Tier::Close, pins)
}

/// `check_close_maps` for the maps of the meshes of `tier`.
fn check_maps(
    folder: &Path,
    tier: Tier,
    pins: &BTreeMap<String, String>,
) -> Result<(), GardenError> {
    if !pins.is_empty() {
        check_pins(folder, pins)?;
    }
    let maps = maps_folder(tier);
    let entries = match fs::read_dir(folder.join(&maps)) {
        Ok(entries) => entries,
        // A release whose close meshes hold their images has no such folder.
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(io_error(&maps, &error)),
    };
    for entry in entries {
        let name = entry.map_err(|error| io_error(&maps, &error))?.file_name();
        listed(pins, &format!("{maps}{}", name.to_string_lossy()))?;
    }
    Ok(())
}

/// Whether `file` is one that a fault costs no more than the mesh that draws it, and so is not
/// among those that refuse the release.
fn is_checked_on_its_own(file: &str) -> bool {
    [Tier::Close, Tier::Middle]
        .into_iter()
        .any(|tier| file.starts_with(&tier_folder(tier)))
}

/// Reuse one read buffer across a batch of model and texture checks.
fn check_pins<'a>(
    folder: &Path,
    pins: impl IntoIterator<Item = (&'a String, &'a String)>,
) -> Result<(), GardenError> {
    let mut block = vec![0; HASH_BLOCK_BYTES];
    for (file, sha256) in pins {
        check_pinned(folder, file, sha256, &mut block)?;
    }
    Ok(())
}

/// Reads the whole close mesh's file of `species` against its line `sha256`.
pub(super) fn check_close_file(
    folder: &Path,
    species: &str,
    sha256: &str,
) -> Result<(), GardenError> {
    check_pinned(
        folder,
        &species_file(Tier::Close, species),
        sha256,
        &mut vec![0; HASH_BLOCK_BYTES],
    )
}

/// The species that declare a close mesh.
fn with_close(species: &BTreeMap<String, PerTier<SpeciesBounds>>) -> impl Iterator<Item = &String> {
    species
        .iter()
        .filter(|(_, bounds)| bounds.close.is_some())
        .map(|(name, _)| name)
}

/// The forms of `declared` whose files can be used, and why each other cannot. No file of the
/// folder is read where no form is declared.
fn check_middle_files(
    folder: &Path,
    declared: BTreeMap<String, MiddleForm>,
    sums: &BTreeMap<String, String>,
) -> (BTreeMap<String, MiddleForm>, BTreeMap<String, GardenError>) {
    let maps = pin_maps(sums, Tier::Middle);
    let mut usable = BTreeMap::new();
    let mut faulty = BTreeMap::new();
    for (name, form) in declared {
        match check_middle_file(folder, &name, sums, &maps) {
            Ok(()) => {
                usable.insert(name, form);
            }
            Err(why) => {
                faulty.insert(name, why);
            }
        }
    }
    (usable, faulty)
}

/// Reads the middle form's mesh of `species` against its line, and the maps the forms share.
fn check_middle_file(
    folder: &Path,
    species: &str,
    sums: &BTreeMap<String, String>,
    maps: &BTreeMap<String, String>,
) -> Result<(), GardenError> {
    let file = species_file(Tier::Middle, species);
    check_pinned(
        folder,
        &file,
        listed(sums, &file)?,
        &mut vec![0; HASH_BLOCK_BYTES],
    )?;
    check_maps(folder, Tier::Middle, maps)
}

/// The line of each close mesh in `sums`, and why the close meshes without one are given up.
fn pin_close_meshes(
    species: &BTreeMap<String, PerTier<SpeciesBounds>>,
    sums: &BTreeMap<String, String>,
) -> (BTreeMap<String, String>, BTreeMap<String, GardenError>) {
    let mut pins = BTreeMap::new();
    let mut lost = BTreeMap::new();
    for name in with_close(species) {
        match listed(sums, &species_file(Tier::Close, name)) {
            Ok(sha256) => {
                pins.insert(name.clone(), sha256.to_owned());
            }
            Err(unlisted) => {
                lost.insert(name.clone(), unlisted);
            }
        }
    }
    (pins, lost)
}

/// The listed files of the close meshes' folder that are neither a declared close mesh nor a map.
fn stray_close_files(
    species: &BTreeMap<String, PerTier<SpeciesBounds>>,
    sums: &BTreeMap<String, String>,
) -> Vec<String> {
    let (close_folder, maps) = (tier_folder(Tier::Close), close_maps_folder());
    let meshes: BTreeSet<String> = with_close(species)
        .map(|name| species_file(Tier::Close, name))
        .collect();
    sums.keys()
        .filter(|file| file.starts_with(&close_folder) && !file.starts_with(&maps))
        .filter(|file| !meshes.contains(*file))
        .cloned()
        .collect()
}

/// `SHA256SUMS`: one `<sha256>  <path>` line per file, `*` and a leading `./` accepted.
fn parse_sums(text: &str) -> Result<BTreeMap<String, String>, GardenError> {
    let mut sums = BTreeMap::new();
    for (number, line) in text
        .lines()
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty())
    {
        let malformed = || GardenError::invalid(SUMS, format!("line {} is malformed", number + 1));
        let (sha256, name) = line.split_once(' ').ok_or_else(malformed)?;
        let name = name.strip_prefix([' ', '*']).ok_or_else(malformed)?;
        let name = inside_folder(name).ok_or_else(malformed)?;
        if !is_sha256(sha256) || sums.insert(name, sha256.to_owned()).is_some() {
            return Err(malformed());
        }
    }
    Ok(sums)
}

/// `name` as a plain relative path inside the folder, or `None` when it would leave it.
fn inside_folder(name: &str) -> Option<String> {
    let name = name.strip_prefix("./").unwrap_or(name);
    let parts: Vec<&str> = name.split('/').collect();
    let plain = !name.is_empty()
        && !name.starts_with('/')
        && parts
            .iter()
            .all(|part| !part.is_empty() && *part != "." && *part != "..");
    plain.then(|| name.to_owned())
}

fn is_sha256(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn listed<'a>(sums: &'a BTreeMap<String, String>, file: &str) -> Result<&'a str, GardenError> {
    sums.get(file)
        .map(String::as_str)
        .ok_or_else(|| GardenError::invalid(file, format!("not listed in {SUMS}")))
}

fn check_digest(file: &str, expected: &str, actual: &str) -> Result<(), GardenError> {
    if expected == actual {
        Ok(())
    } else {
        Err(GardenError::PinMismatch {
            file: file.to_owned(),
        })
    }
}

fn check_pinned(
    folder: &Path,
    file: &str,
    sha256: &str,
    block: &mut [u8],
) -> Result<(), GardenError> {
    let mut reader = fs::File::open(folder.join(file)).map_err(|error| io_error(file, &error))?;
    let mut hasher = Sha256::new();
    loop {
        let read = reader.read(block).map_err(|error| io_error(file, &error))?;
        if read == 0 {
            return check_digest(file, sha256, &format!("{:x}", hasher.finalize()));
        }
        hasher.update(&block[..read]);
    }
}

fn read_text(folder: &Path, file: &str) -> Result<String, GardenError> {
    fs::read_to_string(folder.join(file)).map_err(|error| io_error(file, &error))
}

fn read_pinned_json<T: DeserializeOwned>(
    folder: &Path,
    file: &str,
    sums: &BTreeMap<String, String>,
) -> Result<T, GardenError> {
    let pin = listed(sums, file)?;
    let bytes = fs::read(folder.join(file)).map_err(|error| io_error(file, &error))?;
    check_digest(file, pin, &format!("{:x}", Sha256::digest(&bytes)))?;
    let text = std::str::from_utf8(&bytes)
        .map_err(|error| io_error(file, &io::Error::new(io::ErrorKind::InvalidData, error)))?;
    serde_json::from_str(text).map_err(|error| GardenError::invalid(file, error.to_string()))
}

fn io_error(file: &str, error: &io::Error) -> GardenError {
    if error.kind() == io::ErrorKind::NotFound {
        GardenError::MissingFile(file.to_owned())
    } else {
        GardenError::Unreadable {
            file: file.to_owned(),
            reason: error.to_string(),
        }
    }
}

fn check_layout(layout: &LayoutFile, sums: &BTreeMap<String, String>) -> Result<(), GardenError> {
    let refuse = |reason: String| Err(GardenError::invalid(LAYOUT, reason));
    if layout.format != FORMAT {
        return refuse(format!("format {} is not {FORMAT}", layout.format));
    }
    check_city(&layout.city)?;
    let close_tier = layout.tiers == Tier::ALL;
    if !close_tier && layout.tiers != Tier::EVERY_PLANT {
        return refuse(format!(
            "tiers are {:?}, not detail and distance, with or without close before them",
            layout.tiers
        ));
    }
    check_species(&layout.species, close_tier, sums)?;
    check_middle_forms(&layout.middle, &layout.species)?;
    let tally = check_plants(&layout.plants, &layout.species)?;
    let counted = counts_by_tier(tally, &layout.species, close_tier);
    for tier in Tier::ALL {
        if layout.counts.of(tier) != counted.of(tier) {
            return refuse(format!("the {} counts differ from the plants", tier.name()));
        }
    }
    check_leaf_light(&layout.diffuse_transmission, &layout.species)?;
    check_far_shapes(layout, sums)?;
    check_shadows(layout)
}

/// Only a species with a close mesh has a middle form, and that form has true bounds and shows
/// to some distance.
fn check_middle_forms(
    forms: &BTreeMap<String, MiddleForm>,
    species: &BTreeMap<String, PerTier<SpeciesBounds>>,
) -> Result<(), GardenError> {
    for (name, form) in forms {
        let refuse = |reason: &str| {
            Err(GardenError::invalid(
                LAYOUT,
                format!("middle of {name:?}: {reason}"),
            ))
        };
        let Some(meshes) = species.get(name) else {
            return refuse("no such species in the species list");
        };
        if meshes.close.is_none() {
            return refuse("the species has no close mesh");
        }
        if !(form.bounds.is_true() && positive(form.until_m)) {
            return refuse("radius, height and until_m are not all positive numbers, with a base");
        }
    }
    Ok(())
}

/// The sun of the trace is a direction, and no shadow has a length below nothing.
fn check_shadows(layout: &LayoutFile) -> Result<(), GardenError> {
    let refuse = |reason: String| Err(GardenError::invalid(LAYOUT, reason));
    if layout
        .shadows
        .as_ref()
        .is_some_and(|trace| trace.direction_to_sun().is_none())
    {
        return refuse("shadows.to_sun is no direction".to_owned());
    }
    let is_no_length = |metres: f32| !(metres.is_finite() && metres >= 0.0);
    match layout
        .plants
        .iter()
        .find(|plant| plant.shadow_m.is_some_and(is_no_length))
    {
        Some(plant) => refuse(format!(
            "plant {}: shadow_m is not a length of 0 or more",
            plant.id
        )),
        None => Ok(()),
    }
}

/// Every far shape has a listed file, a true box and plants, and every plant that names one stands
/// in its box: only then is the shape there wherever the plant goes.
fn check_far_shapes(
    layout: &LayoutFile,
    sums: &BTreeMap<String, String>,
) -> Result<(), GardenError> {
    if !(0.0..=1.0).contains(&layout.far.leaf_light) {
        return Err(GardenError::invalid(
            LAYOUT,
            "the leaf_light of the far shapes is not within 0 to 1",
        ));
    }
    for (number, shape) in layout.far.shapes.iter().enumerate() {
        listed(sums, &shape.file)?;
        if let Some(fault) = fault_of(shape, &layout.species) {
            return Err(bad_far_shape(number, fault));
        }
    }
    check_the_plants_of_far_shapes(layout)
}

fn bad_far_shape(number: usize, fault: &str) -> GardenError {
    GardenError::invalid(LAYOUT, format!("far shape {number}: {fault}"))
}

/// What is wrong with `shape` by itself.
fn fault_of(
    shape: &FarShape,
    species: &BTreeMap<String, PerTier<SpeciesBounds>>,
) -> Option<&'static str> {
    let sizes = shape.half.into_iter().chain([shape.from_m]);
    if !shape.file.starts_with(FAR_FOLDER) {
        Some("its file is not in the far folder")
    } else if !shape.middle.into_iter().all(f32::is_finite) || !sizes.into_iter().all(positive) {
        Some("a place, size or distance is not a finite positive number")
    } else if shape.from_m < REACH_M {
        Some("it takes over where its plants still throw shadows")
    } else if shape
        .glow
        .as_ref()
        .is_some_and(|glow| !species.contains_key(glow))
    {
        Some("no such species as its glow names")
    } else {
        None
    }
}

fn check_the_plants_of_far_shapes(layout: &LayoutFile) -> Result<(), GardenError> {
    let mut stood_for = BTreeSet::new();
    for plant in &layout.plants {
        let Some(number) = plant.far else {
            continue;
        };
        let Some(shape) = layout.far.shapes.get(number) else {
            return Err(bad_far_shape(
                number,
                &format!("plant {} names it", plant.id),
            ));
        };
        if !shape.holds(plant) {
            let fault = format!("plant {} stands outside its box", plant.id);
            return Err(bad_far_shape(number, &fault));
        }
        stood_for.insert(number);
    }
    match (0..layout.far.shapes.len()).find(|number| !stood_for.contains(number)) {
        Some(number) => Err(bad_far_shape(number, "it stands for no plant")),
        None => Ok(()),
    }
}

/// What `counts` must say of a release whose plants number `tally` by species.
fn counts_by_tier(
    tally: BTreeMap<String, usize>,
    species: &BTreeMap<String, PerTier<SpeciesBounds>>,
    close_tier: bool,
) -> PerTier<BTreeMap<String, usize>> {
    let has_close = |name: &str| {
        species
            .get(name)
            .is_some_and(|bounds| bounds.close.is_some())
    };
    let close = close_tier.then(|| {
        tally
            .iter()
            .filter(|(name, _)| has_close(name))
            .map(|(name, &count)| (name.clone(), count))
            .collect()
    });
    PerTier {
        close,
        detail: tally.clone(),
        distance: tally,
    }
}

fn check_leaf_light(
    shares: &BTreeMap<String, f32>,
    species: &BTreeMap<String, PerTier<SpeciesBounds>>,
) -> Result<(), GardenError> {
    for (name, share) in shares {
        let refuse = |reason: &str| {
            Err(GardenError::invalid(
                LAYOUT,
                format!("diffuse_transmission of {name:?}: {reason}"),
            ))
        };
        if !species.contains_key(name) {
            return refuse("no such species in the species list");
        }
        if !(0.0..=1.0).contains(share) {
            return refuse("the share is not within 0 to 1");
        }
    }
    Ok(())
}

/// The release must have been fitted to the installed city.
fn check_city(fitted: &str) -> Result<(), GardenError> {
    if !is_sha256(fitted) {
        Err(GardenError::invalid(
            LAYOUT,
            "city is not a lowercase SHA-256",
        ))
    } else if fitted != installed_register_digest() {
        Err(GardenError::OtherCity {
            fitted: fitted.to_owned(),
            installed: installed_register_digest(),
        })
    } else {
        Ok(())
    }
}

/// Every species has its detail and distance meshes, and a release with a close tier, and no
/// other, has close meshes.
fn check_species(
    species: &BTreeMap<String, PerTier<SpeciesBounds>>,
    close_tier: bool,
    sums: &BTreeMap<String, String>,
) -> Result<(), GardenError> {
    if species.is_empty() {
        return Err(GardenError::invalid(LAYOUT, "no species"));
    }
    for (name, bounds) in species {
        if !is_species_name(name) {
            return Err(GardenError::invalid(
                LAYOUT,
                format!("{name:?} is not a species name"),
            ));
        }
        if bounds.close.is_some() && !close_tier {
            return Err(GardenError::invalid(
                LAYOUT,
                format!("{name} has close bounds and tiers lists no close"),
            ));
        }
        for tier in Tier::ALL {
            let Some(mesh) = bounds.of(tier) else {
                continue;
            };
            if !mesh.is_true() {
                return Err(GardenError::invalid(
                    LAYOUT,
                    format!("{name} {} has no positive radius and height", tier.name()),
                ));
            }
            // A close mesh without a line is given up, not refused (`pin_close_meshes`).
            if tier != Tier::Close {
                listed(sums, &species_file(tier, name))?;
            }
        }
    }
    if close_tier && species.values().all(|bounds| bounds.close.is_none()) {
        return Err(GardenError::invalid(
            LAYOUT,
            "tiers lists close and no species has a close mesh",
        ));
    }
    Ok(())
}

fn is_species_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    let first_plain = bytes
        .next()
        .is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit());
    first_plain
        && bytes.all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-'
        })
        && !name.starts_with(ASSEMBLY_PREFIX)
}

fn positive(value: f32) -> bool {
    value.is_finite() && value > 0.0
}

/// Checks each plant and counts the plants of each species.
fn check_plants(
    plants: &[Plant],
    species: &BTreeMap<String, PerTier<SpeciesBounds>>,
) -> Result<BTreeMap<String, usize>, GardenError> {
    if plants.is_empty() {
        return Err(GardenError::invalid(LAYOUT, "no plants"));
    }
    let mut ids = BTreeSet::new();
    let mut tally = BTreeMap::new();
    for plant in plants {
        let refuse = |reason: &str| {
            Err(GardenError::invalid(
                LAYOUT,
                format!("plant {}: {reason}", plant.id),
            ))
        };
        if plant.id.is_empty() || !ids.insert(plant.id.as_str()) {
            return refuse("its id is empty or repeats");
        }
        let Some(bounds) = species.get(&plant.species) else {
            return refuse(&format!(
                "species {} is not in the species list",
                plant.species
            ));
        };
        let has_close = bounds.close.is_some();
        if plant.elevation.close.is_some() != has_close || plant.scale.close.is_some() != has_close
        {
            return refuse(&format!(
                "a close elevation and scale belong to a plant exactly when its species has a \
                 close mesh, which {} {}",
                plant.species,
                if has_close { "has" } else { "has not" }
            ));
        }
        if !plant_numbers_valid(plant) {
            return refuse("a place, size or scale is not a finite positive number");
        }
        *tally.entry(plant.species.clone()).or_insert(0) += 1;
    }
    Ok(tally)
}

fn plant_numbers_valid(plant: &Plant) -> bool {
    let place = [plant.east, plant.south, plant.yaw]
        .into_iter()
        .chain(
            Tier::ALL
                .into_iter()
                .filter_map(|tier| plant.elevation.of(tier).copied()),
        )
        .all(f32::is_finite);
    let sizes = [plant.height, plant.radius]
        .into_iter()
        .chain(
            Tier::ALL
                .into_iter()
                .filter_map(|tier| plant.scale.of(tier))
                .flatten()
                .copied(),
        )
        .all(positive);
    place && sizes
}

fn check_subtractions(
    subtractions: &Subtractions,
    sums: &BTreeMap<String, String>,
) -> Result<(), GardenError> {
    let tiers = [
        (Tier::Detail, &subtractions.detail),
        (Tier::Distance, &subtractions.distance),
    ];
    for (tier, entries) in tiers {
        let mut modules = BTreeSet::new();
        for subtraction in entries {
            let refuse = |reason: &str| {
                Err(GardenError::invalid(
                    SUBTRACTIONS,
                    format!("{} {}: {reason}", tier.name(), subtraction.module()),
                ))
            };
            if subtraction.module().is_empty() || !modules.insert(subtraction.module()) {
                return refuse("the module is empty or repeats");
            }
            if !is_sha256(subtraction.original_sha256()) {
                return refuse("original_sha256 is not set to a lowercase SHA-256");
            }
            if let Some((file, sha256)) = subtraction.replacement() {
                let file = inside_folder(file);
                // A fault there refuses nothing, so none may stand in for a module.
                if file.as_deref().is_some_and(is_checked_on_its_own) {
                    return refuse(
                        "the replacement stands among the close meshes or the middle forms",
                    );
                }
                let pinned = file.and_then(|file| sums.get(&file));
                if pinned.is_none_or(|pinned| pinned != sha256) {
                    return refuse("the replacement is not listed in SHA256SUMS with its hash");
                }
            }
        }
    }
    Ok(())
}

fn check_flowering(keep: &[FloweringCover]) -> Result<(), GardenError> {
    match keep
        .iter()
        .find(|cover| cover.module.is_empty() || cover.cover.is_empty())
    {
        Some(_) => Err(GardenError::invalid(
            FLOWERING,
            "a cover without its module or name",
        )),
        None => Ok(()),
    }
}

/// A small valid release for the tests, written into a scratch folder.
#[cfg(test)]
pub(super) mod fixtures {
    use std::path::Path;

    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};

    use crate::home::art::city::installed_register_digest;

    /// The fixture's species, each with both tiers.
    pub(in crate::home) const SPECIES: [&str; 2] = ["cypress", "dandelion"];
    /// The fixture's plants: (id, species, east, south, height, radius). Cells of 64 m: the first
    /// two share one, the third stands in the next cell east, the fourth across the origin.
    pub(in crate::home) const PLANTS: [(&str, &str, f32, f32, f32, f32); 4] = [
        ("sky-0", "cypress", 10.0, 20.0, 15.0, 2.0),
        ("sky-1", "dandelion", 30.0, 40.0, 0.9, 0.4),
        ("sky-2", "cypress", 70.0, 20.0, 8.0, 1.5),
        ("sky-3", "dandelion", -5.0, -5.0, 1.2, 0.5),
    ];
    /// The mesh height of each species in its own units, both tiers.
    pub(in crate::home) const MESH_HEIGHT: f32 = 0.99;

    pub(in crate::home) fn layout() -> Value {
        let bounds = json!({"radius": 0.5, "base": 0.002, "height": MESH_HEIGHT});
        let plants: Vec<Value> = PLANTS
            .iter()
            .map(|&(id, species, east, south, height, radius)| {
                let scale = [radius / 0.5, height / MESH_HEIGHT];
                json!({
                    "id": id, "species": species, "east": east, "south": south, "yaw": 0.5,
                    "height": height, "radius": radius,
                    "elevation": {"detail": 1.0, "distance": 1.02},
                    "scale": {"detail": scale, "distance": scale},
                })
            })
            .collect();
        let counts = json!({"cypress": 2, "dandelion": 2});
        json!({
            "format": 1,
            "city": installed_register_digest(),
            "tiers": ["detail", "distance"],
            "species": {"cypress": {"detail": bounds, "distance": bounds},
                        "dandelion": {"detail": bounds, "distance": bounds}},
            "counts": {"detail": counts, "distance": counts},
            "plants": plants,
        })
    }

    /// The species of the close fixture that has a close mesh; the other has none.
    pub(in crate::home) const CLOSE_SPECIES: &str = "cypress";
    /// The species that only `two_close_layout` gives a close mesh.
    pub(in crate::home) const OTHER_SPECIES: &str = "dandelion";
    /// The shares of light through the leaves that the fixtures give.
    pub(in crate::home) const CYPRESS_LIGHT: f32 = 0.085;
    pub(in crate::home) const DANDELION_LIGHT: f32 = 0.25;

    /// `layout` with a share of light through the leaves of each species, as a release of two
    /// tiers may give them.
    pub(in crate::home) fn lit_layout() -> Value {
        let mut layout = layout();
        layout["diffuse_transmission"] =
            json!({"cypress": CYPRESS_LIGHT, "dandelion": DANDELION_LIGHT});
        layout
    }

    /// `lit_layout` with a close tier, which `CLOSE_SPECIES` alone has a mesh of.
    pub(in crate::home) fn close_layout() -> Value {
        let mut layout = lit_layout();
        layout["tiers"] = json!(["close", "detail", "distance"]);
        give_close(&mut layout, CLOSE_SPECIES);
        layout
    }

    /// `close_layout` with a close mesh of `OTHER_SPECIES` too.
    pub(in crate::home) fn two_close_layout() -> Value {
        let mut layout = close_layout();
        give_close(&mut layout, OTHER_SPECIES);
        layout
    }

    /// Gives `species`, which has two plants, its close mesh in a layout with a close tier.
    fn give_close(layout: &mut Value, species: &str) {
        layout["species"][species]["close"] = layout["species"][species]["detail"].clone();
        layout["counts"]["close"][species] = json!(2);
        for plant in layout["plants"].as_array_mut().expect("a list") {
            if plant["species"] == species {
                plant["elevation"]["close"] = json!(1.01);
                plant["scale"]["close"] = plant["scale"]["detail"].clone();
            }
        }
    }

    /// `write_release` with the close tier of `close_layout`.
    pub(in crate::home) fn write_close_release(folder: &Path) {
        write_release(folder);
        write(
            folder,
            "garden-layout.json",
            close_layout().to_string().as_bytes(),
        );
        write(
            folder,
            &format!("species/close/{CLOSE_SPECIES}.glb"),
            format!("{CLOSE_SPECIES} close").as_bytes(),
        );
        seal(folder);
    }

    /// `write_release` with the close tier of `two_close_layout`.
    pub(in crate::home) fn write_two_close_release(folder: &Path) {
        write_close_release(folder);
        write(
            folder,
            "garden-layout.json",
            two_close_layout().to_string().as_bytes(),
        );
        write(
            folder,
            &format!("species/close/{OTHER_SPECIES}.glb"),
            format!("{OTHER_SPECIES} close").as_bytes(),
        );
        seal(folder);
    }

    /// The metres to which the middle fixture's form shows: beyond the close mesh and short of
    /// the detail switch of both of the fixture's cypresses in 720 lines.
    pub(in crate::home) const MIDDLE_UNTIL_M: f32 = 60.0;
    /// The radius of the middle fixture's form, unlike the other meshes' of its species.
    pub(in crate::home) const MIDDLE_RADIUS: f32 = 0.6;

    /// `close_layout` with a middle form of `CLOSE_SPECIES`.
    pub(in crate::home) fn middle_layout() -> Value {
        let mut layout = close_layout();
        layout["middle"][CLOSE_SPECIES] = json!({
            "radius": MIDDLE_RADIUS, "base": 0.002, "height": MESH_HEIGHT,
            "until_m": MIDDLE_UNTIL_M,
        });
        layout
    }

    /// `write_close_release` with the middle form of `middle_layout` and a map beside it.
    pub(in crate::home) fn write_middle_release(folder: &Path) {
        write_close_release(folder);
        write(
            folder,
            "garden-layout.json",
            middle_layout().to_string().as_bytes(),
        );
        write(
            folder,
            &format!("species/middle/{CLOSE_SPECIES}.glb"),
            format!("{CLOSE_SPECIES} middle").as_bytes(),
        );
        write(folder, "species/middle/maps/bark.ktx2", b"bark");
        seal(folder);
    }

    /// The file of the far fixture's two shapes, and the distances they take over from.
    pub(in crate::home) const FAR_FILE: &str = "far/20-20.glb";
    pub(in crate::home) const FAR_FROM_M: [f32; 2] = [300.0, 60.0];
    /// The share of light through the far fixture's shapes.
    pub(in crate::home) const FAR_LIGHT: f32 = 0.2;

    /// `close_layout` with two far shapes: one with the cypress's glow for the first plant, one plain
    /// for the second. The other two plants have none.
    pub(in crate::home) fn far_layout() -> Value {
        let mut layout = close_layout();
        let shape = |number: usize, two_sided: bool| {
            let (_, _, east, south, height, _) = PLANTS[number];
            json!({
                "file": FAR_FILE, "mesh": number, "from_m": FAR_FROM_M[number],
                "two_sided": two_sided, "middle": [east, 1.0 + height / 2.0, south],
                "half": [2.0, height / 2.0, 2.0],
            })
        };
        let (mut glowing, plain) = (shape(0, true), shape(1, false));
        glowing["glow"] = json!(PLANTS[0].1);
        layout["far"] = json!({"leaf_light": FAR_LIGHT, "shapes": [glowing, plain]});
        for number in 0..2 {
            layout["plants"][number]["far"] = json!(number);
        }
        layout
    }

    /// `write_close_release` with the shapes of `far_layout`.
    pub(in crate::home) fn write_far_release(folder: &Path) {
        write_close_release(folder);
        write(
            folder,
            "garden-layout.json",
            far_layout().to_string().as_bytes(),
        );
        write(folder, FAR_FILE, b"far shapes");
        seal(folder);
    }

    pub(in crate::home) fn subtractions() -> Value {
        let tier = |name: &str| {
            json!([
                {"module": "garden-09-cypress", "action": "omit",
                 "original_sha256": "b".repeat(64)},
                {"module": "planting", "action": "omit", "original_sha256": "c".repeat(64)},
                {"module": "grove-0-0", "action": "replace", "original_sha256": "d".repeat(64),
                 "replacement": format!("replacements/{name}/grove-0-0.glb"),
                 "replacement_sha256": sha256(format!("grove {name}").as_bytes())},
                {"module": "infill", "action": "replace", "original_sha256": "e".repeat(64),
                 "replacement": format!("replacements/{name}/infill.glb"),
                 "replacement_sha256": sha256(format!("infill {name}").as_bytes())},
            ])
        };
        json!({"detail": tier("detail"), "distance": tier("distance")})
    }

    pub(in crate::home) fn flowering() -> Value {
        json!({"keep": [
            {"module": "planting", "cover": "Houses | Wisteria"},
            {"module": "infill", "cover": "east gallery hanging flowers"},
        ]})
    }

    pub(in crate::home) fn sha256(bytes: &[u8]) -> String {
        format!("{:x}", Sha256::digest(bytes))
    }

    /// Writes the fixture release into `folder` and seals it with its `SHA256SUMS`.
    pub(in crate::home) fn write_release(folder: &Path) {
        write(
            folder,
            "garden-layout.json",
            layout().to_string().as_bytes(),
        );
        write(
            folder,
            "subtractions.json",
            subtractions().to_string().as_bytes(),
        );
        write(folder, "flowering.json", flowering().to_string().as_bytes());
        for tier in ["detail", "distance"] {
            for species in SPECIES {
                write(
                    folder,
                    &format!("species/{tier}/{species}.glb"),
                    format!("{species} {tier}").as_bytes(),
                );
            }
            write(
                folder,
                &format!("replacements/{tier}/grove-0-0.glb"),
                format!("grove {tier}").as_bytes(),
            );
            write(
                folder,
                &format!("replacements/{tier}/infill.glb"),
                format!("infill {tier}").as_bytes(),
            );
        }
        seal(folder);
    }

    pub(in crate::home) fn write(folder: &Path, file: &str, bytes: &[u8]) {
        let path = folder.join(file);
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("a folder");
        std::fs::write(path, bytes).expect("a fixture file");
    }

    /// Takes the line of `file` out of `SHA256SUMS`.
    pub(in crate::home) fn unlist(folder: &Path, file: &str) {
        let path = folder.join("SHA256SUMS");
        let sums = std::fs::read_to_string(&path).expect("the sums");
        let kept: String = sums
            .lines()
            .filter(|line| !line.ends_with(file))
            .map(|line| format!("{line}\n"))
            .collect();
        std::fs::write(path, kept).expect("the sums");
    }

    /// Lists every file of `folder` but `SHA256SUMS` in its `SHA256SUMS`.
    pub(in crate::home) fn seal(folder: &Path) {
        let mut lines = Vec::new();
        collect(folder, folder, &mut lines);
        lines.sort();
        std::fs::write(folder.join("SHA256SUMS"), lines.concat()).expect("the sums");
    }

    fn collect(root: &Path, folder: &Path, lines: &mut Vec<String>) {
        for entry in std::fs::read_dir(folder).expect("a folder").flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect(root, &path, lines);
            } else if path.file_name().is_some_and(|name| name != "SHA256SUMS") {
                let name = path
                    .strip_prefix(root)
                    .expect("inside")
                    .to_string_lossy()
                    .into_owned();
                let bytes = std::fs::read(&path).expect("a file");
                lines.push(format!("{}  ./{name}\n", sha256(&bytes)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{fixtures::*, *};
    use crate::{
        home::art::city::{GARDENS_FOLDER, INSTALLED},
        tests::Scratch,
    };

    fn release_in(name: &str) -> (Scratch, PathBuf) {
        let scratch = Scratch::new(name);
        let folder = scratch.0.join(GARDENS_FOLDER);
        write_release(&folder);
        (scratch, folder)
    }

    fn edit_layout(folder: &Path, change: impl FnOnce(&mut Value)) {
        let mut value = layout();
        change(&mut value);
        write(folder, LAYOUT, value.to_string().as_bytes());
        seal(folder);
    }

    fn refusal(folder: &Path) -> GardenError {
        read_release(folder).expect_err("the release is refused")
    }

    /// A release with far shapes, its layout changed.
    fn far_release(name: &str, change: impl FnOnce(&mut Value)) -> (Scratch, PathBuf) {
        let (scratch, folder) = release_in(name);
        write_far_release(&folder);
        let mut value = far_layout();
        change(&mut value);
        write(&folder, LAYOUT, value.to_string().as_bytes());
        seal(&folder);
        (scratch, folder)
    }

    #[test]
    fn a_plant_finds_the_far_shape_it_names() {
        let (_scratch, folder) = far_release("gardens-layout-far", |_| {});
        let release = read_release(&folder).expect("a valid release");
        let from: Vec<Option<f32>> = release
            .plants
            .iter()
            .map(|plant| Some(release.far_shape_of(plant)?.from_m))
            .collect();
        assert_eq!(from, [Some(FAR_FROM_M[0]), Some(FAR_FROM_M[1]), None, None]);
    }

    #[test]
    fn a_release_that_gives_no_far_shapes_has_none() {
        let (_scratch, folder) = release_in("gardens-layout-no-far");
        let release = read_release(&folder).expect("a valid release");
        assert!(release.far_shapes().is_empty());
        assert!(release.plants.iter().all(|plant| plant.far.is_none()));
    }

    #[test]
    fn a_far_shape_that_could_leave_a_hole_refuses_the_release() {
        type Change = fn(&mut Value);
        let changes: [(&str, Change); 10] = [
            ("no such shape", |layout| {
                layout["plants"][0]["far"] = 7.into()
            }),
            ("plant outside", |layout| {
                layout["plants"][0]["far"] = 1.into()
            }),
            ("a tier outside", |layout| {
                layout["plants"][1]["elevation"]["detail"] = 90.0.into();
            }),
            ("no plant", |layout| {
                layout["plants"][0]["far"] = Value::Null
            }),
            ("no distance", |layout| {
                layout["far"]["shapes"][0]["from_m"] = 0.0.into();
            }),
            ("among the shadows", |layout| {
                layout["far"]["shapes"][0]["from_m"] = 59.0.into();
            }),
            ("no size", |layout| {
                layout["far"]["shapes"][0]["half"][1] = 0.0.into();
            }),
            ("other folder", |layout| {
                layout["far"]["shapes"][0]["file"] = "species/detail/cypress.glb".into();
            }),
            ("no such glow", |layout| {
                layout["far"]["shapes"][0]["glow"] = "rose".into();
            }),
            ("too much light", |layout| {
                layout["far"]["leaf_light"] = 1.5.into()
            }),
        ];
        for (what, change) in changes {
            let (_scratch, folder) = far_release("gardens-layout-far-bad", change);
            assert_eq!(refusal(&folder).refusal(), Refusal::Invalid, "{what}");
        }
    }

    /// The sun of the trace in the tests, not of length one.
    const TO_SUN: [f32; 3] = [-3.0, 5.0, 2.0];

    /// The fixture release with a length for its first plant, traced in the city `traced_in`.
    fn traced_release(name: &str, traced_in: &str) -> (Scratch, PathBuf) {
        let (scratch, folder) = release_in(name);
        edit_layout(&folder, |layout| {
            layout["shadows"] =
                json!({"city": traced_in, "gardens": "b".repeat(64), "to_sun": TO_SUN});
            layout["plants"][0]["shadow_m"] = json!(7.5);
        });
        (scratch, folder)
    }

    fn traced_shadows(release: &GardenRelease) -> Vec<Option<(f32, Vec3)>> {
        release
            .plants
            .iter()
            .map(|plant| release.traced_shadow(plant))
            .collect()
    }

    #[test]
    fn a_length_of_the_installed_city_comes_with_its_sun() {
        let (_scratch, folder) =
            traced_release("gardens-layout-shadows", installed_register_digest());
        let release = read_release(&folder).expect("a valid release");
        let sun = Vec3::from(TO_SUN).normalize();
        assert_eq!(
            traced_shadows(&release),
            [Some((7.5, sun)), None, None, None]
        );
    }

    #[test]
    fn a_release_without_shadow_lengths_loads_and_has_none() {
        let (_scratch, folder) = release_in("gardens-layout-no-shadows");
        let release = read_release(&folder).expect("a valid release");
        assert_eq!(traced_shadows(&release), [None; 4]);
    }

    #[test]
    fn the_lengths_of_another_city_are_left_unused_and_the_gardens_stand() {
        let (_scratch, folder) = traced_release("gardens-layout-shadows-stale", &"a".repeat(64));
        let release = read_release(&folder).expect("the gardens stand");
        assert_eq!(traced_shadows(&release), [None; 4]);
    }

    #[test]
    fn lengths_that_name_no_city_are_left_unused() {
        let (_scratch, folder) = release_in("gardens-layout-shadows-unnamed");
        edit_layout(&folder, |layout| {
            layout["plants"][0]["shadow_m"] = json!(7.5);
        });
        let release = read_release(&folder).expect("the gardens stand");
        assert_eq!(traced_shadows(&release), [None; 4]);
    }

    #[test]
    fn a_bad_length_or_sun_refuses_the_release() {
        type Change = fn(&mut Value);
        let cases: [(&str, Change, &str); 4] = [
            (
                "negative",
                |layout| layout["plants"][0]["shadow_m"] = json!(-0.1),
                "shadow_m is not a length",
            ),
            (
                "too-large",
                |layout| layout["plants"][0]["shadow_m"] = json!(1e39),
                "shadow_m is not a length",
            ),
            (
                "no-number",
                |layout| layout["plants"][0]["shadow_m"] = json!("7"),
                "invalid type",
            ),
            (
                "no-sun",
                |layout| {
                    layout["shadows"] =
                        json!({"city": installed_register_digest(), "to_sun": [0, 0, 0]});
                },
                "no direction",
            ),
        ];
        for (name, change, reason) in cases {
            let (_scratch, folder) = release_in(&format!("gardens-layout-shadow-{name}"));
            edit_layout(&folder, change);
            assert_names_the_fault(&refusal(&folder), Refusal::Invalid, reason);
        }
    }

    #[test]
    fn a_far_file_without_a_line_refuses_the_release() {
        let (_scratch, folder) = far_release("gardens-layout-far-unlisted", |_| {});
        unlist(&folder, FAR_FILE);
        assert_eq!(refusal(&folder).refusal(), Refusal::Invalid);
    }

    #[test]
    fn the_gardens_stand_beside_the_city_folder() {
        assert_eq!(
            gardens_folder(Path::new("/srv/release/city")),
            PathBuf::from("/srv/release/gardens")
        );
        let data = Path::new("/data/aetherfall");
        assert_eq!(
            gardens_folder(&data.join(INSTALLED.folder_in_data)),
            data.join("release-2c4e6706-r19/gardens")
        );
    }

    #[test]
    fn a_launch_that_names_no_city_folder_is_refused_with_the_citys_words() {
        let error = GardenError::CityFolder(CityProblem::NoDataFolder);
        assert_eq!(error.refusal(), Refusal::Missing);
        assert_eq!(error.to_string(), CityProblem::NoDataFolder.to_string());
        let relative = GardenError::CityFolder(CityProblem::RelativeFolder("city".into()));
        assert_eq!(relative.refusal(), Refusal::Invalid);
    }

    #[test]
    fn a_release_fitted_to_another_city_is_refused() {
        let (_scratch, folder) = release_in("gardens-layout-other-city");
        edit_layout(&folder, |layout| layout["city"] = "a".repeat(64).into());
        let error = refusal(&folder);
        assert_eq!(
            error,
            GardenError::OtherCity {
                fitted: "a".repeat(64),
                installed: installed_register_digest(),
            }
        );
        assert_eq!(error.refusal(), Refusal::OtherCity);
    }

    #[test]
    fn a_sealed_release_reads_with_every_plant_and_species() {
        let (_scratch, folder) = release_in("gardens-layout-valid");
        let release = read_release(&folder).expect("the fixture release");
        assert_eq!(release.plants.len(), PLANTS.len());
        assert_eq!(
            release.species.keys().collect::<Vec<_>>(),
            SPECIES.iter().collect::<Vec<_>>()
        );
        assert_eq!(release.subtractions.detail.len(), 4);
        assert_eq!(release.flowering.len(), 2);
        let first = &release.plants[0];
        assert_eq!((first.east, first.south), (10.0, 20.0));
        assert_eq!(first.elevation.of(Tier::Distance), Some(&1.02));
        assert_eq!(first.elevation.of(Tier::Close), None, "no close tier");
        assert!(
            SPECIES
                .iter()
                .all(|species| release.leaf_light(species) == 0.0)
        );
    }

    fn close_release_in(name: &str) -> (Scratch, PathBuf) {
        let scratch = Scratch::new(name);
        let folder = scratch.0.join(GARDENS_FOLDER);
        write_close_release(&folder);
        (scratch, folder)
    }

    fn edit_close_layout(folder: &Path, change: impl FnOnce(&mut Value)) {
        let mut value = close_layout();
        change(&mut value);
        write(folder, LAYOUT, value.to_string().as_bytes());
        seal(folder);
    }

    #[test]
    fn a_release_with_a_close_tier_gives_a_close_mesh_to_the_species_that_have_one() {
        let (_scratch, folder) = close_release_in("gardens-layout-close");
        let release = read_release(&folder).expect("the close fixture");

        assert!(release.species[CLOSE_SPECIES].close.is_some());
        assert!(release.species["dandelion"].close.is_none());
        let cypress = &release.plants[0];
        assert_eq!(cypress.elevation.of(Tier::Close), Some(&1.01));
        assert_eq!(
            cypress.scale.of(Tier::Close),
            cypress.scale.of(Tier::Detail)
        );
        assert_eq!(release.leaf_light(CLOSE_SPECIES), CYPRESS_LIGHT);
        assert_eq!(release.leaf_light("dandelion"), DANDELION_LIGHT);
    }

    #[test]
    fn a_release_of_two_tiers_reads_its_shares_of_light_and_lets_none_through() {
        let (_scratch, folder) = release_in("gardens-layout-two-tiers-lit");
        write(&folder, LAYOUT, lit_layout().to_string().as_bytes());
        seal(&folder);
        let release = read_release(&folder).expect("a release of two tiers");

        assert_eq!(release.leaf_light(CLOSE_SPECIES), 0.0);
        assert_eq!(release.leaf_light("dandelion"), 0.0);
    }

    #[test]
    fn a_close_tier_that_is_half_there_is_refused() {
        type Change = fn(&mut Value);
        let cases: [(&str, Change, &str); 10] = [
            (
                "tiers-without-close",
                |layout| layout["tiers"] = json!(["detail", "distance"]),
                "tiers lists no close",
            ),
            (
                "no-species",
                |layout| {
                    let cypress = layout["species"][CLOSE_SPECIES].as_object_mut().unwrap();
                    cypress.remove("close");
                },
                "no species has a close mesh",
            ),
            (
                "tiers-out-of-order",
                |layout| layout["tiers"] = json!(["detail", "distance", "close"]),
                "tiers are",
            ),
            (
                "plant-without-scale",
                |layout| {
                    let scale = layout["plants"][0]["scale"].as_object_mut().unwrap();
                    scale.remove("close");
                },
                "which cypress has",
            ),
            (
                "plant-without-elevation",
                |layout| {
                    let elevation = layout["plants"][0]["elevation"].as_object_mut().unwrap();
                    elevation.remove("close");
                },
                "which cypress has",
            ),
            (
                "plant-without-species",
                |layout| layout["plants"][1]["scale"]["close"] = json!([1.0, 1.0]),
                "which dandelion has not",
            ),
            (
                "a-scale-of-nothing",
                |layout| layout["plants"][0]["scale"]["close"] = json!([0.0, 1.0]),
                "not a finite positive number",
            ),
            (
                "no-close-counts",
                |layout| {
                    let counts = layout["counts"].as_object_mut().unwrap();
                    counts.remove("close");
                },
                "close counts",
            ),
            (
                "share-above-one",
                |layout| layout["diffuse_transmission"]["cypress"] = json!(1.01),
                "not within 0 to 1",
            ),
            (
                "share-of-no-species",
                |layout| layout["diffuse_transmission"]["pine"] = json!(0.1),
                "no such species",
            ),
        ];
        for (name, change, reason) in cases {
            let (_scratch, folder) = close_release_in(&format!("gardens-layout-half-{name}"));
            edit_close_layout(&folder, change);
            let error = refusal(&folder);
            assert!(error.to_string().contains(reason), "{name}: {error}");
            assert_eq!(error.refusal(), Refusal::Invalid, "{name}");
        }
    }

    #[test]
    fn a_share_below_nothing_and_close_counts_without_the_tier_are_refused() {
        type Change = fn(&mut Value);
        let cases: [(&str, Change, &str); 2] = [
            (
                "share-below-zero",
                |layout| layout["diffuse_transmission"] = json!({"cypress": -0.1}),
                "not within 0 to 1",
            ),
            (
                "close-counts",
                |layout| layout["counts"]["close"] = json!({"cypress": 2}),
                "close counts",
            ),
        ];
        for (name, change, reason) in cases {
            let (_scratch, folder) = release_in(&format!("gardens-layout-two-tiers-{name}"));
            edit_layout(&folder, change);
            let error = refusal(&folder);
            assert!(error.to_string().contains(reason), "{name}: {error}");
        }
    }

    /// The close fixture with a close mesh of both species.
    fn two_close_release_in(name: &str) -> (Scratch, PathBuf) {
        let scratch = Scratch::new(name);
        let folder = scratch.0.join(GARDENS_FOLDER);
        write_two_close_release(&folder);
        (scratch, folder)
    }

    fn middle_release_in(name: &str) -> (Scratch, PathBuf) {
        let scratch = Scratch::new(name);
        let folder = scratch.0.join(GARDENS_FOLDER);
        write_middle_release(&folder);
        (scratch, folder)
    }

    #[test]
    fn a_middle_form_is_read_with_its_own_bounds_and_distance() {
        let (_scratch, folder) = middle_release_in("gardens-layout-middle");

        let release = read_release(&folder).expect("the middle fixture");

        assert_eq!(release.middle_until_m(CLOSE_SPECIES), Some(MIDDLE_UNTIL_M));
        let form = release.bounds_of(CLOSE_SPECIES, Tier::Middle);
        assert_eq!(form.expect("its bounds").radius, MIDDLE_RADIUS);
        assert_eq!(release.bounds_of("dandelion", Tier::Middle), None);
        assert!(release.faulty_middle().is_empty());
        let cypress = &release.plants[0];
        assert_eq!(
            cypress.elevation.of(Tier::Middle),
            cypress.elevation.of(Tier::Detail)
        );
        assert_eq!(
            cypress.scale.of(Tier::Middle),
            cypress.scale.of(Tier::Detail)
        );
    }

    #[test]
    fn a_release_without_the_block_has_no_middle_form() {
        let (_scratch, folder) = close_release_in("gardens-layout-no-middle");

        let release = read_release(&folder).expect("the close fixture");

        assert_eq!(release.middle_until_m(CLOSE_SPECIES), None);
        assert_eq!(release.bounds_of(CLOSE_SPECIES, Tier::Middle), None);
        assert!(release.faulty_middle().is_empty());
    }

    #[test]
    fn a_wrong_middle_block_refuses_the_release() {
        type Change = fn(&mut Value);
        let cases: [(&str, Change, &str); 7] = [
            (
                "unknown-kind",
                |layout| layout["middle"]["pine"] = layout["middle"][CLOSE_SPECIES].clone(),
                "no such species",
            ),
            (
                "no-close-mesh",
                |layout| layout["middle"]["dandelion"] = layout["middle"][CLOSE_SPECIES].clone(),
                "has no close mesh",
            ),
            (
                "no-radius",
                |layout| layout["middle"][CLOSE_SPECIES]["radius"] = json!(0.0),
                "positive numbers",
            ),
            (
                "negative-height",
                |layout| layout["middle"][CLOSE_SPECIES]["height"] = json!(-1.0),
                "positive numbers",
            ),
            (
                "endless-base",
                |layout| layout["middle"][CLOSE_SPECIES]["base"] = json!(1e39),
                "positive numbers",
            ),
            (
                "no-distance",
                |layout| layout["middle"][CLOSE_SPECIES]["until_m"] = json!(0),
                "positive numbers",
            ),
            (
                "endless-distance",
                |layout| layout["middle"][CLOSE_SPECIES]["until_m"] = json!(1e39),
                "positive numbers",
            ),
        ];
        for (name, change, reason) in cases {
            let (_scratch, folder) = middle_release_in(&format!("gardens-layout-middle-{name}"));
            let mut layout = middle_layout();
            change(&mut layout);
            write(&folder, LAYOUT, layout.to_string().as_bytes());
            seal(&folder);

            let error = refusal(&folder);

            assert!(error.to_string().contains(reason), "{name}: {error}");
            assert_eq!(error.refusal(), Refusal::Invalid, "{name}");
        }
    }

    #[test]
    fn a_bad_middle_file_gives_up_the_form_and_nothing_else() {
        type Spoil = fn(&Path);
        let cases: [(&str, Spoil, Refusal, &str); 6] = [
            (
                "missing",
                |folder| {
                    let file = species_file(Tier::Middle, CLOSE_SPECIES);
                    std::fs::remove_file(folder.join(file)).expect("the file goes");
                },
                Refusal::Missing,
                "is missing",
            ),
            (
                "pin",
                |folder| {
                    let file = species_file(Tier::Middle, CLOSE_SPECIES);
                    write(folder, &file, b"changed after sealing");
                },
                Refusal::Pin,
                "differs from",
            ),
            (
                "unlisted",
                |folder| unlist(folder, &species_file(Tier::Middle, CLOSE_SPECIES)),
                Refusal::Invalid,
                "not listed",
            ),
            (
                "bad-map",
                |folder| write(folder, "species/middle/maps/bark.ktx2", b"other bark"),
                Refusal::Pin,
                "differs from",
            ),
            (
                "missing-map",
                |folder| {
                    let map = folder.join("species/middle/maps/bark.ktx2");
                    std::fs::remove_file(map).expect("the map goes");
                },
                Refusal::Missing,
                "is missing",
            ),
            (
                "unlisted-map",
                |folder| unlist(folder, "species/middle/maps/bark.ktx2"),
                Refusal::Invalid,
                "not listed",
            ),
        ];
        for (name, spoil, reason, words) in cases {
            let (_scratch, folder) = middle_release_in(&format!("gardens-layout-middle-{name}"));
            spoil(&folder);

            let release = read_release(&folder).expect("a middle form refuses nothing");

            assert_eq!(release.middle_until_m(CLOSE_SPECIES), None, "{name}");
            assert!(release.has_usable_close(CLOSE_SPECIES), "{name}");
            assert!(release.lost_close().is_empty(), "{name}");
            assert_names_the_fault(&release.faulty_middle()[CLOSE_SPECIES], reason, words);
        }
    }

    fn assert_names_the_fault(why: &GardenError, reason: Refusal, words: &str) {
        assert_eq!(why.refusal(), reason, "{why}");
        assert!(why.to_string().contains(words), "{why}");
    }

    #[test]
    fn the_release_is_read_without_its_close_files_which_are_checked_on_their_own() {
        type Spoil = fn(&Path, &str);
        let cases: [(&str, Spoil, Refusal, &str); 2] = [
            (
                "missing",
                |folder, file| std::fs::remove_file(folder.join(file)).expect("the file goes"),
                Refusal::Missing,
                "is missing",
            ),
            (
                "pin",
                |folder, file| write(folder, file, b"changed after sealing"),
                Refusal::Pin,
                "differs from",
            ),
        ];
        for (name, spoil, reason, words) in cases {
            let (_scratch, folder) = two_close_release_in(&format!("gardens-layout-bad-{name}"));
            spoil(&folder, &species_file(Tier::Close, OTHER_SPECIES));

            let release = read_release(&folder).expect("a bad close file is not read");

            assert!(release.lost_close().is_empty(), "{name}");
            let check = |species: &str| {
                let sha256 = release.close_pin(species).expect("a line");
                check_close_file(&folder, species, sha256)
            };
            assert_eq!(check(CLOSE_SPECIES), Ok(()), "{name}");
            let why = check(OTHER_SPECIES).expect_err("the spoiled file");
            assert_names_the_fault(&why, reason, words);
        }
    }

    #[test]
    fn a_close_mesh_without_a_line_is_given_up_and_refuses_nothing() {
        let (_scratch, folder) = two_close_release_in("gardens-layout-bad-unlisted");
        unlist(&folder, &species_file(Tier::Close, OTHER_SPECIES));

        let release = read_release(&folder).expect("a close mesh without a line refuses nothing");

        assert!(release.has_usable_close(CLOSE_SPECIES));
        assert!(!release.has_usable_close(OTHER_SPECIES));
        let lost: Vec<&String> = release.lost_close().keys().collect();
        assert_eq!(lost, [OTHER_SPECIES]);
        let why = &release.lost_close()[OTHER_SPECIES];
        assert_names_the_fault(why, Refusal::Invalid, "not listed");
    }

    #[test]
    fn a_late_close_mesh_is_not_used_and_not_lost_until_the_lateness_ends() {
        let (_scratch, folder) = two_close_release_in("gardens-layout-late");
        let mut release = read_release(&folder).expect("the fixture release");

        release.note_late(Tier::Close, CLOSE_SPECIES);

        assert!(!release.has_usable_close(CLOSE_SPECIES));
        assert!(release.has_usable_close(OTHER_SPECIES));
        assert!(release.has_late());
        assert!(release.lost_close().is_empty());

        release.end_lateness();

        assert!(release.has_usable_close(CLOSE_SPECIES));
        assert!(!release.has_late());
    }

    #[test]
    fn a_late_close_mesh_that_is_lost_is_late_no_more() {
        let (_scratch, folder) = two_close_release_in("gardens-layout-late-lost");
        let mut release = read_release(&folder).expect("the fixture release");
        release.note_late(Tier::Close, CLOSE_SPECIES);
        release.note_late(Tier::Middle, CLOSE_SPECIES);

        let file = species_file(Tier::Close, CLOSE_SPECIES);
        release.lose_close(CLOSE_SPECIES, GardenError::PinMismatch { file });

        assert!(!release.has_late());
        assert!(!release.has_usable_close(CLOSE_SPECIES));
    }

    #[test]
    fn a_late_middle_form_is_not_ranged_and_keeps_its_bounds_to_be_asked_for() {
        let (_scratch, folder) = middle_release_in("gardens-layout-late-middle");
        let mut release = read_release(&folder).expect("the fixture release");

        release.note_late(Tier::Middle, CLOSE_SPECIES);

        assert_eq!(release.middle_until_m(CLOSE_SPECIES), None);
        assert!(release.bounds_of(CLOSE_SPECIES, Tier::Middle).is_some());
        assert!(release.has_usable_close(CLOSE_SPECIES));

        release.end_lateness();

        assert!(release.middle_until_m(CLOSE_SPECIES).is_some());
    }

    #[test]
    fn a_file_of_the_close_folder_that_no_species_declares_is_ignored() {
        let stray = "species/close/pine.glb";
        let (_scratch, folder) = close_release_in("gardens-layout-stray");
        write(&folder, stray, b"a pine");
        seal(&folder);
        write(&folder, stray, b"changed after sealing");

        let release = read_release(&folder).expect("a stray close file refuses nothing");

        assert_eq!(release.stray_close(), [stray]);
        assert!(release.lost_close().is_empty());
        assert!(release.has_usable_close(CLOSE_SPECIES));
    }

    #[test]
    fn a_map_of_the_close_meshes_is_pinned_and_no_stray() {
        let map = format!("{}leaf.ktx2", close_maps_folder());
        let (_scratch, folder) = close_release_in("gardens-layout-close-map");
        write(&folder, &map, b"a leaf");
        seal(&folder);
        write(&folder, &map, b"changed after sealing");

        let release = read_release(&folder).expect("Low and High read no close map");

        assert_eq!(release.stray_close(), Vec::<String>::new());
        assert_eq!(release.close_map_pins().keys().collect::<Vec<_>>(), [&map]);
        let why = check_close_maps(&folder, release.close_map_pins()).expect_err("a bad map");
        assert_names_the_fault(&why, Refusal::Pin, "differs from");
    }

    #[test]
    fn only_selected_close_models_start_their_maps_before_the_base_payload() {
        let (_scratch, folder) = close_release_in("gardens-early-close-maps");
        let map = format!("{}leaf.ktx2", close_maps_folder());
        write(&folder, &map, b"a leaf");
        seal(&folder);
        read_for_planting(&folder, StartupGraphics::Minimum, |_| {
            panic!("Minimum uses no close maps")
        })
        .expect("the detail planting");

        let base = species_file(Tier::Detail, "cypress");
        let result = read_for_planting(&folder, StartupGraphics::Compact, |pins| {
            assert!(pins.contains_key(&map));
            // The required model must still be checked after the map work starts.
            write(&folder, &base, b"changed during the check");
        });
        assert_eq!(result.unwrap_err(), GardenError::PinMismatch { file: base });
    }

    #[test]
    fn the_close_maps_are_whole_only_when_each_is_there_as_listed_and_no_other() {
        type Spoil = fn(&Path, &str);
        let cases: [(&str, Spoil, Refusal, &str); 3] = [
            (
                "missing",
                |folder, map| std::fs::remove_file(folder.join(map)).expect("the map goes"),
                Refusal::Missing,
                "is missing",
            ),
            (
                "pin",
                |folder, map| write(folder, map, b"changed after sealing"),
                Refusal::Pin,
                "differs from",
            ),
            ("unlisted", unlist, Refusal::Invalid, "not listed"),
        ];
        for (name, spoil, reason, words) in cases {
            let map = format!("{}leaf.ktx2", close_maps_folder());
            let (_scratch, folder) = close_release_in(&format!("gardens-layout-maps-{name}"));
            write(&folder, &map, b"a leaf");
            seal(&folder);
            let sealed = read_release(&folder).expect("the fixture release");
            assert_eq!(
                check_close_maps(&folder, sealed.close_map_pins()),
                Ok(()),
                "{name}"
            );
            spoil(&folder, &map);

            let release = read_release(&folder).expect("a bad close map refuses nothing");

            let why = check_close_maps(&folder, release.close_map_pins()).expect_err(name);
            assert_names_the_fault(&why, reason, words);
        }
    }

    #[test]
    fn close_meshes_that_hold_their_images_have_no_maps_to_check() {
        let (_scratch, folder) = close_release_in("gardens-layout-no-maps");
        let release = read_release(&folder).expect("the close fixture");

        assert!(release.close_map_pins().is_empty());
        assert_eq!(check_close_maps(&folder, release.close_map_pins()), Ok(()));
    }

    #[test]
    fn a_species_hangs_when_much_of_its_mesh_is_below_its_origin() {
        let hangs = |base, height| {
            SpeciesBounds {
                radius: 0.5,
                base,
                height,
            }
            .hangs()
        };
        // Ivy, ivy with a cushion on the edge, and a mat with bunches under it.
        assert!(hangs(-1.0, 1.0) && hangs(-0.93, 1.0) && hangs(-0.35, 1.0));
        // Plants on their soil, a strip with leaves below it, and one that floats.
        assert!(!hangs(0.0, 1.0) && !hangs(-0.082, 1.0) && !hangs(0.036, 1.0));
    }

    #[test]
    fn a_replacement_among_the_close_meshes_or_the_middle_forms_is_invalid() {
        for tier in [Tier::Close, Tier::Middle] {
            let name = tier.name();
            let (_scratch, folder) =
                middle_release_in(&format!("gardens-layout-{name}-replacement"));
            let mut value = subtractions();
            value["detail"][2]["replacement"] = species_file(tier, CLOSE_SPECIES).into();
            value["detail"][2]["replacement_sha256"] =
                sha256(format!("{CLOSE_SPECIES} {name}").as_bytes()).into();
            write(&folder, SUBTRACTIONS, value.to_string().as_bytes());
            seal(&folder);

            let error = refusal(&folder);

            assert!(
                error.to_string().contains("among the close meshes"),
                "{name}: {error}"
            );
        }
    }

    #[test]
    fn a_missing_folder_or_file_is_refused_as_missing() {
        let scratch = Scratch::new("gardens-layout-missing");
        let absent = scratch.0.join(GARDENS_FOLDER);
        assert_eq!(refusal(&absent).refusal(), Refusal::Missing);

        let (_scratch, folder) = release_in("gardens-layout-missing-file");
        std::fs::remove_file(folder.join(species_file(Tier::Detail, "cypress"))).unwrap();
        assert_eq!(
            refusal(&folder),
            GardenError::MissingFile("species/detail/cypress.glb".to_owned())
        );
        assert_eq!(refusal(&folder).refusal(), Refusal::Missing);
    }

    #[test]
    fn a_file_that_differs_from_its_sum_is_a_pin_mismatch() {
        let (_scratch, folder) = release_in("gardens-layout-pin");
        write(
            &folder,
            &species_file(Tier::Distance, "dandelion"),
            b"changed after sealing",
        );
        let error = refusal(&folder);
        assert_eq!(
            error,
            GardenError::PinMismatch {
                file: "species/distance/dandelion.glb".to_owned()
            }
        );
        assert_eq!(error.refusal(), Refusal::Pin);
    }

    #[test]
    fn each_garden_document_must_match_its_pin_before_parsing() {
        for file in [LAYOUT, SUBTRACTIONS, FLOWERING] {
            let (_scratch, folder) = release_in("gardens-document-pin");
            write(&folder, file, b"{ incomplete");
            assert_eq!(
                refusal(&folder),
                GardenError::PinMismatch { file: file.into() }
            );
            seal(&folder);
            assert_eq!(refusal(&folder).refusal(), Refusal::Invalid, "{file}");
            write(&folder, file, &[0xff]);
            seal(&folder);
            assert!(
                matches!(refusal(&folder), GardenError::Unreadable { .. }),
                "{file}"
            );
            unlist(&folder, file);
            assert_eq!(refusal(&folder).refusal(), Refusal::Invalid, "{file}");
        }
    }

    #[test]
    fn a_plant_naming_a_missing_species_is_invalid() {
        let (_scratch, folder) = release_in("gardens-layout-species");
        edit_layout(&folder, |layout| {
            layout["plants"][1]["species"] = "pine".into()
        });
        let error = refusal(&folder);
        assert!(error.to_string().contains("species pine"), "{error}");
        assert_eq!(error.refusal(), Refusal::Invalid);
    }

    #[test]
    fn counts_that_differ_from_the_plants_are_invalid() {
        let (_scratch, folder) = release_in("gardens-layout-counts");
        edit_layout(&folder, |layout| {
            layout["counts"]["distance"]["cypress"] = 3.into()
        });
        assert!(refusal(&folder).to_string().contains("distance counts"));
    }

    #[test]
    fn a_species_file_left_out_of_the_sums_is_invalid() {
        let (_scratch, folder) = release_in("gardens-layout-unlisted");
        unlist(&folder, "species/detail/dandelion.glb");
        let error = refusal(&folder);
        assert!(error.to_string().contains("not listed"), "{error}");
        assert_eq!(error.refusal(), Refusal::Invalid);
    }

    #[test]
    fn a_sums_line_that_leaves_the_folder_is_invalid() {
        let (_scratch, folder) = release_in("gardens-layout-escape");
        let mut sums = std::fs::read_to_string(folder.join(SUMS)).unwrap();
        sums.push_str(&format!("{}  ../parts.json\n", "f".repeat(64)));
        std::fs::write(folder.join(SUMS), sums).unwrap();
        assert_eq!(refusal(&folder).refusal(), Refusal::Invalid);
    }

    #[test]
    fn a_subtraction_without_its_original_hash_is_invalid() {
        let (_scratch, folder) = release_in("gardens-layout-original");
        let mut value = subtractions();
        value["detail"][0]["original_sha256"] = "".into();
        write(&folder, SUBTRACTIONS, value.to_string().as_bytes());
        seal(&folder);
        assert!(refusal(&folder).to_string().contains("original_sha256"));
    }

    #[test]
    fn a_species_may_not_take_an_inspection_assemblys_name() {
        assert!(is_species_name("holm-oak"));
        assert!(is_species_name("tree_big"));
        assert!(!is_species_name("gardens-detail"));
        assert!(!is_species_name("Pine"));
        assert!(!is_species_name("../pine"));
    }
}
