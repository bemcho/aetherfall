//! The gardens release (`<city dir>/../gardens/`), read and checked before a single plant spawns.
//!
//! The schema is the `SCHEMA` section of `tools/check_garden_layout.py`, which 3d_assets runs on a
//! release before shipping it. That tool is stricter on purpose: it also refuses what this reader
//! never looks at, such as an unlisted file or the inside of a species GLB. Every file the game
//! reads is pinned by `SHA256SUMS`: a file that differs from its line is a pin mismatch. The check
//! reads every listed file, tens of megabytes, so it runs off the main thread.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt, fs,
    io::{self, Read},
    path::{Path, PathBuf},
};

use serde::{Deserialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};

use super::subtractions::{FloweringCover, PlanError, Subtraction};
use crate::home::art::city::{
    CityProblem, folder_of_this_launch, gardens_folder, installed_register_digest,
};

const SUMS: &str = "SHA256SUMS";
const LAYOUT: &str = "garden-layout.json";
const SUBTRACTIONS: &str = "subtractions.json";
const FLOWERING: &str = "flowering.json";
/// The layout format this game reads.
const FORMAT: u32 = 1;
/// A species may not take the name of the study's all-near inspection assemblies.
const ASSEMBLY_PREFIX: &str = "gardens-";

/// The two meshes of every species: the close one and the far one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Tier {
    Detail,
    Distance,
}

impl Tier {
    pub(super) const ALL: [Self; 2] = [Self::Detail, Self::Distance];

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Detail => "detail",
            Self::Distance => "distance",
        }
    }
}

/// One value for each tier, as the release's files give them.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub(super) struct PerTier<T> {
    pub(super) detail: T,
    pub(super) distance: T,
}

impl<T> PerTier<T> {
    pub(super) fn of(&self, tier: Tier) -> &T {
        match tier {
            Tier::Detail => &self.detail,
            Tier::Distance => &self.distance,
        }
    }
}

/// A species mesh's bounds in its own units: the farthest point from its Y axis, its lowest Y
/// and its Y extent.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub(super) struct SpeciesBounds {
    pub(super) radius: f32,
    pub(super) base: f32,
    pub(super) height: f32,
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
}

#[derive(Deserialize)]
struct FloweringFile {
    keep: Vec<FloweringCover>,
}

/// A checked release: its species, its plants, and what it changes in the city.
#[derive(Clone, Debug)]
pub(super) struct GardenRelease {
    pub(super) species: BTreeMap<String, PerTier<SpeciesBounds>>,
    pub(super) plants: Vec<Plant>,
    pub(super) subtractions: PerTier<Vec<Subtraction>>,
    pub(super) flowering: Vec<FloweringCover>,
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
            | Self::LostCover { .. } => Refusal::Invalid,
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

/// Reads and checks the whole release in `folder`; the first problem found refuses it.
pub(super) fn read_release(folder: &Path) -> Result<GardenRelease, GardenError> {
    if !folder.is_dir() {
        return Err(GardenError::MissingFolder(folder.to_owned()));
    }
    let sums = read_sums(folder)?;
    for required in [LAYOUT, SUBTRACTIONS, FLOWERING] {
        listed(&sums, required)?;
    }
    for (file, sha256) in &sums {
        check_pinned(folder, file, sha256)?;
    }
    let layout: LayoutFile = read_json(folder, LAYOUT)?;
    let subtractions: PerTier<Vec<Subtraction>> = read_json(folder, SUBTRACTIONS)?;
    let flowering: FloweringFile = read_json(folder, FLOWERING)?;
    check_layout(&layout, &sums)?;
    check_subtractions(&subtractions, &sums)?;
    check_flowering(&flowering.keep)?;
    Ok(GardenRelease {
        species: layout.species,
        plants: layout.plants,
        subtractions,
        flowering: flowering.keep,
    })
}

/// `SHA256SUMS`: one `<sha256>  <path>` line per file, `*` and a leading `./` accepted.
fn read_sums(folder: &Path) -> Result<BTreeMap<String, String>, GardenError> {
    let text = read_text(folder, SUMS)?;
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

fn check_pinned(folder: &Path, file: &str, sha256: &str) -> Result<(), GardenError> {
    if sha256_of(folder, file)? == sha256 {
        Ok(())
    } else {
        Err(GardenError::PinMismatch {
            file: file.to_owned(),
        })
    }
}

fn sha256_of(folder: &Path, file: &str) -> Result<String, GardenError> {
    let mut reader = fs::File::open(folder.join(file)).map_err(|error| io_error(file, &error))?;
    let mut hasher = Sha256::new();
    let mut block = vec![0; 1 << 20];
    loop {
        let read = reader
            .read(&mut block)
            .map_err(|error| io_error(file, &error))?;
        if read == 0 {
            return Ok(format!("{:x}", hasher.finalize()));
        }
        hasher.update(&block[..read]);
    }
}

fn read_text(folder: &Path, file: &str) -> Result<String, GardenError> {
    fs::read_to_string(folder.join(file)).map_err(|error| io_error(file, &error))
}

fn read_json<T: DeserializeOwned>(folder: &Path, file: &str) -> Result<T, GardenError> {
    serde_json::from_str(&read_text(folder, file)?)
        .map_err(|error| GardenError::invalid(file, error.to_string()))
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
    if layout.tiers != Tier::ALL {
        return refuse(format!(
            "tiers are {:?}, not detail and distance",
            layout.tiers
        ));
    }
    check_species(&layout.species, sums)?;
    let tally = check_plants(&layout.plants, &layout.species)?;
    for tier in Tier::ALL {
        if *layout.counts.of(tier) != tally {
            return refuse(format!("the {} counts differ from the plants", tier.name()));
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

fn check_species(
    species: &BTreeMap<String, PerTier<SpeciesBounds>>,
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
        for tier in Tier::ALL {
            let SpeciesBounds {
                radius,
                base,
                height,
            } = *bounds.of(tier);
            if !(positive(radius) && base.is_finite() && positive(height)) {
                return Err(GardenError::invalid(
                    LAYOUT,
                    format!("{name} {} has no positive radius and height", tier.name()),
                ));
            }
            listed(sums, &species_file(tier, name))?;
        }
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
        if !species.contains_key(&plant.species) {
            return refuse(&format!(
                "species {} is not in the species list",
                plant.species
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
        .chain(Tier::ALL.map(|tier| *plant.elevation.of(tier)))
        .all(f32::is_finite);
    let sizes = [plant.height, plant.radius]
        .into_iter()
        .chain(Tier::ALL.into_iter().flat_map(|tier| *plant.scale.of(tier)))
        .all(positive);
    place && sizes
}

fn check_subtractions(
    subtractions: &PerTier<Vec<Subtraction>>,
    sums: &BTreeMap<String, String>,
) -> Result<(), GardenError> {
    for tier in Tier::ALL {
        let mut modules = BTreeSet::new();
        for subtraction in subtractions.of(tier) {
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
                let pinned = inside_folder(file).and_then(|file| sums.get(&file));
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
    use serde_json::Value;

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

    #[test]
    fn the_gardens_stand_beside_the_city_folder() {
        assert_eq!(
            gardens_folder(Path::new("/srv/release/city")),
            PathBuf::from("/srv/release/gardens")
        );
        let data = Path::new("/data/aetherfall");
        assert_eq!(
            gardens_folder(&data.join(INSTALLED.folder_in_data)),
            data.join("release-2c4e6706-r6-look02-ktx2/gardens")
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
        assert_eq!(*first.elevation.of(Tier::Distance), 1.02);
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
    fn malformed_json_is_invalid() {
        let (_scratch, folder) = release_in("gardens-layout-json");
        write(&folder, LAYOUT, b"{ not json");
        seal(&folder);
        assert_eq!(refusal(&folder).refusal(), Refusal::Invalid);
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
        let sums = std::fs::read_to_string(folder.join(SUMS)).unwrap();
        let kept: String = sums
            .lines()
            .filter(|line| !line.ends_with("species/detail/dandelion.glb"))
            .map(|line| format!("{line}\n"))
            .collect();
        std::fs::write(folder.join(SUMS), kept).unwrap();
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
