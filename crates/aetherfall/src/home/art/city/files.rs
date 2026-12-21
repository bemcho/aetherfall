//! What the new city's folder must hold, and the check of every file against the register.
//!
//! The folder is read-only and private to the owner for now. Nothing in it enters the repository.
//! A check names the first problem it finds and stops: a city is complete or it is not shown.

use std::{
    collections::{BTreeMap, btree_map::Entry},
    ffi::OsString,
    fmt,
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
};

use super::{ArtPins, FilePin, INSTALLED, PinnedReplacement};
use bevy::math::Vec3;
use serde::{Deserialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};

/// The folder of the new city, when the player's data folder is not where it stands.
pub(super) const FOLDER_VARIABLE: &str = "AETHERFALL_CITY_DIR";
/// The installed release's own city folder in the player's data folder.
const FOLDER_IN_DATA: &str = INSTALLED.folder_in_data;
/// Where each part stands and the box it fills, `(east, up, south)` in metres from the city root.
const PLACEMENT: &str = "threshold/placement.json";
/// The folder the placement's file names are relative to.
const PLACEMENT_FOLDER: &str = "threshold";
/// A release's flowing water: two sheets in one instance at the city root, outside the register.
pub(super) const FLOW_FILE: &str = "water/flow.glb";
/// The flowing water's scene in `FLOW_FILE`.
pub(super) const FLOW_SCENE: &str = "water/flow.glb#Scene0";

/// The box of a part in the city's frame: `east, up, south` in metres, up from the city root.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
pub(super) struct Bounds {
    pub(super) min: [f32; 3],
    pub(super) max: [f32; 3],
}

impl Bounds {
    pub(super) fn middle_east(self) -> f32 {
        (self.min[0] + self.max[0]) * 0.5
    }

    pub(super) fn middle_south(self) -> f32 {
        (self.min[2] + self.max[2]) * 0.5
    }

    pub(super) fn top(self) -> f32 {
        self.max[1]
    }
}

/// One part of the city, checked against the register.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct CityPart {
    /// The part's name in the placement (`armillary`).
    pub(super) id: String,
    /// The full-detail file, relative to the city folder (`modules/detail/island.glb`).
    pub(super) path: String,
    pub(super) translation: Vec3,
    pub(super) bounds: Bounds,
    pub(super) bytes: u64,
    sha256: String,
}

/// Why Rock City cannot be shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum CityProblem {
    Layout {
        missing: bool,
        detail: String,
    },
    RelativeFolder(PathBuf),
    NoDataFolder,
    MissingFolder(PathBuf),
    MissingFile(String),
    Unreadable {
        file: String,
        reason: String,
    },
    Malformed {
        file: &'static str,
        reason: String,
    },
    UnsafePath(String),
    NoParts,
    PartsDiffer {
        id: String,
    },
    /// A pinned replacement replaces no part, or the register's entry for its file is not the
    /// exact original it replaces: the files belong to different releases.
    ReplacedFileDiffers {
        path: String,
    },
    /// A paired part names the flowing water, which stands once, outside the parts.
    FlowInParts {
        id: String,
    },
    /// A pipeline of the flowing water's shader cannot be built, or Bevy kept retrying it.
    FlowShader {
        shader: String,
        reason: String,
    },
    ChangedFile {
        path: String,
        what: &'static str,
    },
    /// The streaming budget kept this many parts off the graphics card.
    Incomplete {
        missing: usize,
        first: String,
    },
    /// The city was not shown in time: it stopped at this phase when the limit ran out.
    TooSlow {
        phase: &'static str,
        limit_s: u64,
    },
}

impl fmt::Display for CityProblem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Layout { detail, .. } => formatter.write_str(detail),
            Self::RelativeFolder(path) => write!(
                formatter,
                "{FOLDER_VARIABLE} must be an absolute path, not {}",
                path.display()
            ),
            Self::NoDataFolder => write!(formatter, "the game has no data folder to look in"),
            Self::MissingFolder(path) => {
                write!(formatter, "the city folder {} is missing", path.display())
            }
            Self::MissingFile(path) => write!(formatter, "the city file {path} is missing"),
            Self::Unreadable { file, reason } => {
                write!(formatter, "the city file {file} cannot be read: {reason}")
            }
            Self::Malformed { file, reason } => {
                write!(formatter, "the city file {file} is not valid: {reason}")
            }
            Self::UnsafePath(path) => {
                write!(
                    formatter,
                    "the city file name {path} leaves the city folder"
                )
            }
            Self::NoParts => write!(formatter, "the city has no parts"),
            Self::PartsDiffer { id } => write!(
                formatter,
                "part {id} is not the same in {PLACEMENT} and {}",
                INSTALLED.art.register
            ),
            Self::ReplacedFileDiffers { path } => write!(
                formatter,
                "the city file {path} is not the original the release's pinned replacement is for"
            ),
            Self::FlowInParts { id } => write!(
                formatter,
                "part {id} names {FLOW_FILE}, which the release keeps outside its parts"
            ),
            Self::FlowShader { shader, reason } => {
                write!(
                    formatter,
                    "the flowing water's shader {shader} failed: {reason}"
                )
            }
            Self::ChangedFile { path, what } => {
                write!(formatter, "the city file {path} has a changed {what}")
            }
            Self::Incomplete { missing, first } => write!(
                formatter,
                "{missing} city parts unavailable, first {first}. Check graphics memory and the installation."
            ),
            Self::TooSlow { phase, limit_s } => {
                write!(formatter, "not shown after {limit_s} s, still {phase}")
            }
        }
    }
}

/// Where the game looks for the city: the variable if it is set, else the installed release's
/// own folder (`aetherfall/release-2c4e6706-r2/city`) in the player's data folder. A folder that
/// is not there is the first problem of the check, not of this.
pub(super) fn city_folder(
    variable: Option<OsString>,
    data_folder: Option<PathBuf>,
) -> Result<PathBuf, CityProblem> {
    match variable {
        Some(value) => {
            let path = PathBuf::from(value);
            if path.is_absolute() {
                Ok(path)
            } else {
                Err(CityProblem::RelativeFolder(path))
            }
        }
        None => data_folder
            .map(|folder| folder.join(FOLDER_IN_DATA))
            .ok_or(CityProblem::NoDataFolder),
    }
}

#[cfg(test)]
pub(super) fn check_city(folder: &Path) -> Result<Vec<CityPart>, CityProblem> {
    check_release(folder, &INSTALLED.art)
}

#[cfg(test)]
pub(super) fn check_release(
    folder: &Path,
    release: &ArtPins<'_>,
) -> Result<Vec<CityPart>, CityProblem> {
    check_for_streaming(folder, release).map(|city| city.parts)
}

pub(super) struct CheckedCity {
    pub parts: Vec<CityPart>,
    pub maps: Vec<SharedMap>,
}

pub(super) struct SharedMap {
    pub path: String,
    pub is_srgb: bool,
}

/// Check the pinned register, placement and every detail, map and flow file off the main thread.
pub(super) fn check_for_streaming(
    folder: &Path,
    release: &ArtPins<'_>,
) -> Result<CheckedCity, CityProblem> {
    check_folder(folder)?;
    let placement = read_json(folder, PLACEMENT, Some(release.placement_pin))?;
    let register: Register = read_json(folder, release.register, Some(release.register_pin))?;
    let maps = match &register.maps_sha256 {
        Some(pin) => check_maps(folder, pin)?,
        None => Vec::new(), // Synthetic releases can have no external maps.
    };
    let parts = check_parts(folder, placement, register, release.replacements)?;
    if let Some(water) = &release.water {
        check_payload(folder, FLOW_FILE, water.bytes, water.sha256)?;
    }
    Ok(CheckedCity { parts, maps })
}

fn check_maps(folder: &Path, pin: &str) -> Result<Vec<SharedMap>, CityProblem> {
    const MAPS: &str = "modules/maps.json";
    #[derive(Deserialize)]
    struct Map {
        file: String,
        bytes: u64,
        sha256: String,
        bindings: BTreeMap<String, String>,
    }

    let manifest: BTreeMap<String, Map> = read_json(folder, MAPS, Some(pin))?;
    let mut maps = Vec::with_capacity(manifest.len());
    for (name, map) in manifest {
        if !name.ends_with(".png")
            || name.contains(['/', '\\', '#', ':'])
            || map.file != format!("maps/{name}")
        {
            return Err(CityProblem::UnsafePath(map.file));
        }
        let is_srgb = match map.bindings.values().next().map(String::as_str) {
            Some("sRGB") if map.bindings.values().all(|v| v == "sRGB") => true,
            Some("linear") if map.bindings.values().all(|v| v == "linear") => false,
            _ => {
                return Err(CityProblem::Malformed {
                    file: MAPS,
                    reason: format!("ambiguous colour space for {name}"),
                });
            }
        };
        let path = format!("modules/{}", map.file);
        check_payload(folder, &path, map.bytes, &map.sha256)?;
        maps.push(SharedMap { path, is_srgb });
    }
    Ok(maps)
}

#[cfg(test)]
pub(super) fn check_fixture(folder: &Path) -> Result<Vec<CityPart>, CityProblem> {
    check_folder(folder)?;
    let placement = read_json(folder, PLACEMENT, None)?;
    let register = read_json(folder, INSTALLED.art.register, None)?;
    check_parts(folder, placement, register, &[])
}

fn check_folder(folder: &Path) -> Result<(), CityProblem> {
    if !folder.is_dir() {
        return Err(CityProblem::MissingFolder(folder.to_owned()));
    }
    Ok(())
}

fn check_parts(
    folder: &Path,
    placement: Placement,
    register: Register,
    replacements: &[PinnedReplacement<'_>],
) -> Result<Vec<CityPart>, CityProblem> {
    if placement.parts.is_empty() {
        return Err(CityProblem::NoParts);
    }
    let mut registered = BTreeMap::new();
    for part in register.parts {
        match registered.entry(part.id) {
            Entry::Vacant(slot) => {
                slot.insert(part.detail);
            }
            Entry::Occupied(slot) => {
                return Err(CityProblem::PartsDiffer {
                    id: slot.key().clone(),
                });
            }
        }
    }
    let mut parts = Vec::with_capacity(placement.parts.len());
    for placed in placement.parts {
        let differ = || CityProblem::PartsDiffer {
            id: placed.id.clone(),
        };
        let entry = registered.remove(&placed.id).ok_or_else(differ)?;
        if placed.detail.file != entry.file {
            return Err(differ());
        }
        let path = path_in_folder(&entry.file)?;
        if path == FLOW_FILE {
            return Err(CityProblem::FlowInParts { id: placed.id });
        }
        parts.push(CityPart {
            path,
            translation: Vec3::from(placed.translation),
            bounds: placed.bounds,
            id: placed.id,
            bytes: entry.bytes,
            sha256: entry.sha256,
        });
    }
    if let Some(id) = registered.into_keys().next() {
        return Err(CityProblem::PartsDiffer { id });
    }
    replacements
        .iter()
        .try_for_each(|replacement| apply_replacement(&mut parts, replacement))?;
    parts
        .iter()
        .try_for_each(|part| check_payload(folder, &part.path, part.bytes, &part.sha256))?;
    Ok(parts)
}

/// Puts the shipped size and digest of `replacement` on the one part whose registered entry is
/// exactly the original it replaces. Any other entry, or no part at all, mixes releases.
fn apply_replacement(
    parts: &mut [CityPart],
    replacement: &PinnedReplacement<'_>,
) -> Result<(), CityProblem> {
    let differs = || CityProblem::ReplacedFileDiffers {
        path: replacement.path.to_owned(),
    };
    let part = parts
        .iter_mut()
        .find(|part| part.path == replacement.path)
        .ok_or_else(differs)?;
    let FilePin { bytes, sha256 } = replacement.registered;
    if part.bytes != bytes || part.sha256 != sha256 {
        return Err(differs());
    }
    part.bytes = replacement.shipped.bytes;
    part.sha256 = replacement.shipped.sha256.to_owned();
    Ok(())
}

fn read_json<T: DeserializeOwned>(
    folder: &Path,
    file: &'static str,
    pin: Option<&str>,
) -> Result<T, CityProblem> {
    let bytes = fs::read(folder.join(file)).map_err(|error| unreadable(file, &error))?;
    if pin.is_some_and(|pin| format!("{:x}", Sha256::digest(&bytes)) != pin) {
        return Err(CityProblem::ChangedFile {
            path: file.to_owned(),
            what: "release pin",
        });
    }
    serde_json::from_slice(&bytes).map_err(|error| CityProblem::Malformed {
        file,
        reason: error.to_string(),
    })
}

fn unreadable(file: &str, error: &io::Error) -> CityProblem {
    if error.kind() == io::ErrorKind::NotFound {
        CityProblem::MissingFile(file.to_owned())
    } else {
        CityProblem::Unreadable {
            file: file.to_owned(),
            reason: error.to_string(),
        }
    }
}

/// A file name of the placement (`../modules/detail/island.glb`) as a path under the city folder.
fn path_in_folder(file: &str) -> Result<String, CityProblem> {
    let unsafe_path = || CityProblem::UnsafePath(file.to_owned());
    if file.starts_with('/') || file.contains('\\') {
        return Err(unsafe_path());
    }
    let mut steps = vec![PLACEMENT_FOLDER];
    for step in file.split('/') {
        match step {
            "" | "." => {}
            ".." => {
                steps.pop().ok_or_else(unsafe_path)?;
            }
            name => steps.push(name),
        }
    }
    if steps.is_empty() {
        return Err(unsafe_path());
    }
    Ok(steps.join("/"))
}

/// Checks the file `file` under the city folder against its registered size and SHA-256.
fn check_payload(folder: &Path, file: &str, bytes: u64, sha256: &str) -> Result<(), CityProblem> {
    let path = folder.join(file);
    let changed = |what| CityProblem::ChangedFile {
        path: file.to_owned(),
        what,
    };
    let metadata = fs::metadata(&path).map_err(|error| unreadable(file, &error))?;
    if metadata.len() != bytes {
        return Err(changed("size"));
    }
    let checksum = sha256_of(&path).map_err(|error| unreadable(file, &error))?;
    if checksum.eq_ignore_ascii_case(sha256) {
        Ok(())
    } else {
        Err(changed("checksum"))
    }
}

fn sha256_of(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut block = vec![0_u8; 1 << 20];
    loop {
        let read = file.read(&mut block)?;
        if read == 0 {
            break;
        }
        hasher.update(&block[..read]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

#[derive(Deserialize)]
struct Placement {
    parts: Vec<PlacedPart>,
}

#[derive(Deserialize)]
struct PlacedPart {
    id: String,
    translation: [f32; 3],
    bounds: Bounds,
    detail: FileName,
}

#[derive(Deserialize)]
struct FileName {
    file: String,
}

#[derive(Deserialize)]
struct Register {
    parts: Vec<RegisteredPart>,
    maps_sha256: Option<String>,
}

#[derive(Deserialize)]
struct RegisteredPart {
    id: String,
    detail: RegisteredFile,
}

#[derive(Deserialize)]
struct RegisteredFile {
    file: String,
    bytes: u64,
    sha256: String,
}

/// A small made-up city on disk, for the tests of this module and its parent.
#[cfg(test)]
pub(super) mod fixtures {
    use super::*;

    /// A valid glTF binary with one empty scene, padded with `filler` so each file differs.
    pub(in crate::home) fn tiny_glb(filler: u8) -> Vec<u8> {
        let mut json = br#"{"asset":{"version":"2.0"},"scenes":[{}],"scene":0}"#.to_vec();
        while !json.len().is_multiple_of(4) {
            json.push(b' ');
        }
        let length = 12 + 8 + json.len() + 8 + 4;
        let mut glb = Vec::with_capacity(length);
        glb.extend(b"glTF");
        glb.extend(2_u32.to_le_bytes());
        glb.extend((length as u32).to_le_bytes());
        glb.extend((json.len() as u32).to_le_bytes());
        glb.extend(b"JSON");
        glb.extend(json);
        glb.extend(4_u32.to_le_bytes());
        glb.extend(b"BIN\0");
        glb.extend([filler; 4]);
        glb
    }

    /// The parts of the made-up city: id, file name in the placement, translation.
    pub(in crate::home) const PARTS: [(&str, &str, [f32; 3]); 3] = [
        ("island", "../modules/detail/island.glb", [0.0, 0.0, 0.0]),
        ("tower", "../modules/detail/tower.glb", [120.0, 8.5, -40.0]),
        ("east-threshold", "east-threshold.glb", [23.0, 8.9, 150.0]),
    ];

    /// Writes the made-up city into `folder`: files, placement and register that agree.
    pub(in crate::home) fn write_city(folder: &Path) {
        let mut placed = Vec::new();
        let mut registered = Vec::new();
        for (index, (id, file, translation)) in PARTS.into_iter().enumerate() {
            let glb = tiny_glb(index as u8 + 1);
            let path = folder.join(super::path_in_folder(file).unwrap());
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, &glb).unwrap();
            placed.push(placed_entry(id, file, translation));
            let sha256: String = Sha256::digest(&glb)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect();
            registered.push(format!(
                r#"{{"id":"{id}","detail":{{"file":"{file}","bytes":{},"sha256":"{sha256}"}}}}"#,
                glb.len()
            ));
        }
        write_list(folder, PLACEMENT, &placed);
        write_list(folder, INSTALLED.art.register, &registered);
    }

    /// The box the made-up part with this translation fills: 10 east, 20 up and 30 south of it.
    pub(super) fn bounds_at(translation: [f32; 3]) -> Bounds {
        Bounds {
            min: translation,
            max: [
                translation[0] + 10.0,
                translation[1] + 20.0,
                translation[2] + 30.0,
            ],
        }
    }

    /// One part of the made-up placement, as the placement file writes it.
    pub(super) fn placed_entry(id: &str, file: &str, translation: [f32; 3]) -> String {
        let Bounds { min, max } = bounds_at(translation);
        format!(
            r#"{{"id":"{id}","translation":{translation:?},"bounds":{{"min":{min:?},"max":{max:?}}},"detail":{{"file":"{file}"}}}}"#
        )
    }

    pub(in crate::home) fn write_list(folder: &Path, file: &str, parts: &[String]) {
        let path = folder.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, format!(r#"{{"parts":[{}]}}"#, parts.join(","))).unwrap();
    }

    pub(in crate::home) fn placement_file() -> &'static str {
        PLACEMENT
    }

    pub(in crate::home) fn register_file() -> &'static str {
        INSTALLED.art.register
    }
}

#[cfg(test)]
mod tests {
    use super::{fixtures::*, *};
    use crate::tests::Scratch;
    use serde_json::{Value, json};

    // Frozen values from tools/check_city_full_release.py. Synthetic data has its own pins.
    const CANDIDATE: ArtPins<'static> = ArtPins {
        register: "release-f09a4544/parts.json",
        placement_pin: "f09a4544c9f9e7b0d8193279c0cc744f891e90764c3e396df628b12306490161",
        register_pin: "dcb9bb06a82ab240cae10ed1aa7daea8bb9ce94d85a38eb9d17d5610f748cac8",
        water: None,
        replacements: &[],
    };

    const PAYLOAD: &[u8] = b"synthetic tower";

    #[test]
    fn shared_maps_check_pins_paths_and_binding_colour_spaces() {
        let scratch = Scratch::new("city-shared-maps");
        let folder = &scratch.0;
        fs::create_dir_all(folder.join("modules/maps")).unwrap();
        let mut maps = json!({});
        for (name, role, space) in [
            ("colour.png", "baseColorTexture", "sRGB"),
            ("normal.png", "normalTexture", "linear"),
        ] {
            fs::write(folder.join("modules/maps").join(name), PAYLOAD).unwrap();
            maps[name] = json!({"file": format!("maps/{name}"), "bytes": PAYLOAD.len(),
                "sha256": digest(PAYLOAD), "bindings": {(role): space}});
        }
        let manifest = folder.join("modules/maps.json");
        let raw = maps.to_string();
        fs::write(&manifest, &raw).unwrap();
        let pin = digest(raw.as_bytes());
        let checked = check_maps(folder, &pin).unwrap();
        assert_eq!(checked.len(), 2);
        assert_eq!(checked[0].path, "modules/maps/colour.png");
        assert!(checked[0].is_srgb);
        assert!(!checked[1].is_srgb);
        assert!(check_maps(folder, "wrong").is_err());
        fs::write(folder.join("modules/maps/normal.png"), b"bad").unwrap();
        assert!(check_maps(folder, &pin).is_err());
        maps["colour.png"]["file"] = json!("maps/../elsewhere");
        let bad = maps.to_string();
        fs::write(manifest, &bad).unwrap();
        assert!(matches!(
            check_maps(folder, &digest(bad.as_bytes())),
            Err(CityProblem::UnsafePath(_))
        ));
    }

    fn digest(bytes: &[u8]) -> String {
        format!("{:x}", Sha256::digest(bytes))
    }

    fn rows(id: &str) -> (Value, Value) {
        let placed = json!({
            "id": id, "detail": {"file": "tower.glb"},
            "translation": [-2.5, 3.0, 7.0],
            "bounds": {"min": [-4, 1, 5], "max": [0, 12, 9]}
        });
        let registered = json!({"id": id, "detail": {
            "file": "tower.glb", "bytes": PAYLOAD.len(), "sha256": digest(PAYLOAD)
        }});
        (placed, registered)
    }

    fn manifests(placed: &[Value], registered: &[Value]) -> (String, String) {
        (
            json!({"parts": placed}).to_string(),
            json!({"parts": registered}).to_string(),
        )
    }

    fn write_manifest(folder: &Path, file: &str, contents: &str) {
        let path = folder.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    fn check_rows(
        folder: &Path,
        placed: &[Value],
        registered: &[Value],
    ) -> Result<Vec<CityPart>, CityProblem> {
        let (placement, register) = manifests(placed, registered);
        write_manifest(folder, PLACEMENT, &placement);
        write_manifest(folder, CANDIDATE.register, &register);
        fs::write(folder.join("threshold/tower.glb"), PAYLOAD).unwrap();
        check_release(
            folder,
            &ArtPins {
                register: CANDIDATE.register,
                placement_pin: &digest(placement.as_bytes()),
                register_pin: &digest(register.as_bytes()),
                water: None,
                replacements: &[],
            },
        )
    }

    #[test]
    fn matching_pins_preserve_the_part_and_its_geometry() {
        let scratch = Scratch::new("city-pinned-part");
        let (placed, registered) = rows("tower");
        let parts = check_rows(&scratch.0, &[placed], &[registered]).unwrap();
        assert_eq!(
            parts,
            [CityPart {
                id: "tower".into(),
                path: "threshold/tower.glb".into(),
                translation: Vec3::new(-2.5, 3.0, 7.0),
                bounds: Bounds {
                    min: [-4.0, 1.0, 5.0],
                    max: [0.0, 12.0, 9.0]
                },
                bytes: PAYLOAD.len() as u64,
                sha256: digest(PAYLOAD),
            }]
        );
    }

    #[test]
    fn mixed_pins_fail_on_the_changed_manifest() {
        let scratch = Scratch::new("city-mixed-pins");
        let (placed, registered) = rows("tower");
        let (placement, register) = manifests(&[placed], &[registered]);
        let (other, other_register) = rows("island");
        let (other, other_register) = manifests(&[other], &[other_register]);
        for release in [&INSTALLED.art, &CANDIDATE] {
            let pins = ArtPins {
                register: release.register,
                placement_pin: &digest(placement.as_bytes()),
                register_pin: &digest(register.as_bytes()),
                water: None,
                replacements: &[],
            };
            for (p, r, path) in [
                (&other, &register, PLACEMENT),
                (&placement, &other_register, release.register),
            ] {
                write_manifest(&scratch.0, PLACEMENT, p);
                write_manifest(&scratch.0, release.register, r);
                assert_eq!(
                    check_release(&scratch.0, &pins),
                    Err(CityProblem::ChangedFile {
                        path: path.into(),
                        what: "release pin",
                    })
                );
            }
        }
    }

    #[test]
    fn the_other_register_is_never_a_fallback() {
        let scratch = city("city-wrong-register");
        let folder = &scratch.0;
        let mut release = ArtPins {
            register: CANDIDATE.register,
            placement_pin: &digest(&fs::read(folder.join(PLACEMENT)).unwrap()),
            register_pin: &digest(&fs::read(folder.join(INSTALLED.art.register)).unwrap()),
            water: None,
            replacements: &[],
        };
        assert_eq!(
            check_release(folder, &release),
            Err(CityProblem::MissingFile(CANDIDATE.register.into()))
        );
        let expected = check_fixture(folder).unwrap();
        let candidate = folder.join(CANDIDATE.register);
        fs::create_dir_all(candidate.parent().unwrap()).unwrap();
        fs::rename(folder.join(INSTALLED.art.register), candidate).unwrap();
        assert_eq!(check_release(folder, &release), Ok(expected));
        release.register = INSTALLED.art.register;
        assert_eq!(
            check_release(folder, &release),
            Err(CityProblem::MissingFile(INSTALLED.art.register.into()))
        );
        for pinned in [&INSTALLED.art, &CANDIDATE] {
            assert_eq!(
                check_release(folder, pinned),
                Err(CityProblem::ChangedFile {
                    path: PLACEMENT.into(),
                    what: "release pin",
                })
            );
        }
        assert_eq!(check_city(folder), check_release(folder, &INSTALLED.art));
    }

    #[test]
    fn pinned_lists_reject_duplicate_missing_and_extra_ids() {
        let scratch = Scratch::new("city-pinned-ids");
        let (p, r) = rows("tower");
        let (_, extra) = rows("extra");
        for (placed, registered, id) in [
            (vec![p.clone()], vec![r.clone(), r.clone()], "tower"),
            (vec![p.clone(), p.clone()], vec![r.clone()], "tower"),
            (vec![p.clone()], vec![], "tower"),
            (vec![p], vec![r, extra], "extra"),
        ] {
            assert_eq!(
                check_rows(&scratch.0, &placed, &registered),
                Err(CityProblem::PartsDiffer { id: id.into() })
            );
        }
    }

    #[test]
    fn a_part_that_names_the_flowing_water_is_refused() {
        let scratch = Scratch::new("city-flow-as-part");
        let (mut placed, mut registered) = rows("rc-22");
        placed["detail"]["file"] = json!("../water/flow.glb");
        registered["detail"]["file"] = json!("../water/flow.glb");
        fs::create_dir_all(scratch.0.join("water")).unwrap();
        fs::write(scratch.0.join(FLOW_FILE), PAYLOAD).unwrap();
        assert_eq!(
            check_rows(&scratch.0, &[placed], &[registered]),
            Err(CityProblem::FlowInParts { id: "rc-22".into() }),
            "the flowing water stands once, outside the paired parts"
        );
        assert!(
            CityProblem::FlowInParts { id: "rc-22".into() }
                .to_string()
                .contains(FLOW_FILE)
        );
    }

    #[test]
    fn pinned_lists_cannot_authorize_unsafe_paths() {
        let scratch = Scratch::new("city-pinned-path");
        for path in ["../../outside.glb", "/tower.glb", r"..\tower.glb"] {
            let (mut placed, mut registered) = rows("tower");
            placed["detail"]["file"] = json!(path);
            registered["detail"]["file"] = json!(path);
            assert_eq!(
                check_rows(&scratch.0, &[placed], &[registered]),
                Err(CityProblem::UnsafePath(path.into()))
            );
        }
    }

    #[test]
    fn pinned_register_still_requires_matching_size_and_digest() {
        let scratch = Scratch::new("city-pinned-detail");
        for (field, value, what) in [
            ("bytes", json!(PAYLOAD.len() + 1), "size"),
            ("sha256", json!(digest(b"other")), "checksum"),
        ] {
            let (placed, mut registered) = rows("tower");
            registered["detail"][field] = value;
            assert_eq!(
                check_rows(&scratch.0, &[placed], &[registered]),
                Err(CityProblem::ChangedFile {
                    path: "threshold/tower.glb".into(),
                    what
                })
            );
        }
    }

    /// The re-encoded tower a pinned replacement ships in place of `PAYLOAD`, longer than it.
    const SHIPPED: &[u8] = b"synthetic tower, re-encoded";

    fn file_pin(bytes: &[u8]) -> FilePin<'static> {
        FilePin {
            bytes: bytes.len() as u64,
            sha256: Box::leak(digest(bytes).into_boxed_str()),
        }
    }

    /// The tower replacement: the register's `PAYLOAD` entry admits `SHIPPED` and nothing else.
    fn tower_replacement() -> PinnedReplacement<'static> {
        PinnedReplacement {
            path: "threshold/tower.glb",
            registered: file_pin(PAYLOAD),
            shipped: file_pin(SHIPPED),
        }
    }

    /// Writes the tower rows, `on_disk` as the tower's file, and checks them under `replacements`.
    fn check_replaced(
        folder: &Path,
        registered: Value,
        on_disk: &[u8],
        replacements: &'static [PinnedReplacement<'static>],
    ) -> Result<Vec<CityPart>, CityProblem> {
        let (placed, _) = rows("tower");
        let (placement, register) = manifests(&[placed], &[registered]);
        write_manifest(folder, PLACEMENT, &placement);
        write_manifest(folder, CANDIDATE.register, &register);
        fs::write(folder.join("threshold/tower.glb"), on_disk).unwrap();
        check_release(
            folder,
            &ArtPins {
                register: CANDIDATE.register,
                placement_pin: &digest(placement.as_bytes()),
                register_pin: &digest(register.as_bytes()),
                water: None,
                replacements,
            },
        )
    }

    fn replaced(
        replacements: Vec<PinnedReplacement<'static>>,
    ) -> &'static [PinnedReplacement<'static>] {
        Box::leak(replacements.into_boxed_slice())
    }

    #[test]
    fn a_pinned_replacement_admits_its_shipped_bytes_in_place_of_the_registered_ones() {
        let scratch = Scratch::new("city-replaced-part");
        let (_, registered) = rows("tower");
        let parts = check_replaced(
            &scratch.0,
            registered,
            SHIPPED,
            replaced(vec![tower_replacement()]),
        )
        .unwrap();
        assert_eq!(
            (parts[0].bytes, parts[0].sha256.as_str()),
            (SHIPPED.len() as u64, digest(SHIPPED).as_str()),
            "the part streams with the shipped size and is checked against the shipped digest"
        );
    }

    #[test]
    fn a_pinned_replacement_refuses_the_old_file_or_any_other() {
        let scratch = Scratch::new("city-replaced-old");
        let refused = |on_disk: &[u8], what| {
            let (_, registered) = rows("tower");
            assert_eq!(
                check_replaced(
                    &scratch.0,
                    registered,
                    on_disk,
                    replaced(vec![tower_replacement()])
                ),
                Err(CityProblem::ChangedFile {
                    path: "threshold/tower.glb".into(),
                    what,
                })
            );
        };
        refused(PAYLOAD, "size");
        let mut same_size = SHIPPED.to_vec();
        same_size[0] ^= 0xff;
        refused(&same_size, "checksum");
    }

    #[test]
    fn without_its_replacement_the_shipped_file_is_refused() {
        let scratch = Scratch::new("city-not-replaced");
        let (_, registered) = rows("tower");
        assert_eq!(
            check_replaced(&scratch.0, registered, SHIPPED, &[]),
            Err(CityProblem::ChangedFile {
                path: "threshold/tower.glb".into(),
                what: "size",
            }),
            "no generic bypass: only a pinned replacement admits other bytes"
        );
    }

    #[test]
    fn a_register_entry_other_than_the_replaced_original_is_refused() {
        let scratch = Scratch::new("city-replaced-mixed");
        for (field, value) in [
            ("sha256", json!(digest(SHIPPED))),
            ("bytes", json!(SHIPPED.len())),
            ("sha256", json!(digest(b"another original"))),
            ("bytes", json!(PAYLOAD.len() + 1)),
        ] {
            let (_, mut registered) = rows("tower");
            registered["detail"][field] = value;
            assert_eq!(
                check_replaced(
                    &scratch.0,
                    registered,
                    SHIPPED,
                    replaced(vec![tower_replacement()])
                ),
                Err(CityProblem::ReplacedFileDiffers {
                    path: "threshold/tower.glb".into()
                }),
                "a register naming {field} other than the pinned original mixes releases"
            );
        }
        let (_, mut registered) = rows("tower");
        registered["detail"]["sha256"] = json!(digest(PAYLOAD).to_uppercase());
        assert_eq!(
            check_replaced(
                &scratch.0,
                registered,
                SHIPPED,
                replaced(vec![tower_replacement()])
            ),
            Err(CityProblem::ReplacedFileDiffers {
                path: "threshold/tower.glb".into()
            }),
            "the original's digest must match exactly as pinned"
        );
    }

    #[test]
    fn a_replacement_no_part_names_is_refused() {
        let scratch = Scratch::new("city-replaced-unused");
        for path in ["threshold/other.glb", FLOW_FILE, "modules/detail/tower.glb"] {
            let (_, registered) = rows("tower");
            let replacement = PinnedReplacement {
                path,
                ..tower_replacement()
            };
            assert_eq!(
                check_replaced(&scratch.0, registered, PAYLOAD, replaced(vec![replacement])),
                Err(CityProblem::ReplacedFileDiffers { path: path.into() }),
                "a replacement that replaces nothing is a release mismatch"
            );
        }
        assert!(
            CityProblem::ReplacedFileDiffers {
                path: "threshold/other.glb".into()
            }
            .to_string()
            .contains("threshold/other.glb"),
            "the refusal names the file"
        );
    }

    #[test]
    fn a_replacement_leaves_every_other_part_to_its_own_register_entry() {
        let scratch = Scratch::new("city-replaced-other");
        let (tower, tower_registered) = rows("tower");
        let (mut island, mut island_registered) = rows("island");
        island["detail"]["file"] = json!("island.glb");
        island_registered["detail"]["file"] = json!("island.glb");
        island_registered["detail"]["bytes"] = json!(SHIPPED.len());
        island_registered["detail"]["sha256"] = json!(digest(SHIPPED));
        let (placement, register) =
            manifests(&[tower, island], &[tower_registered, island_registered]);
        write_manifest(&scratch.0, PLACEMENT, &placement);
        write_manifest(&scratch.0, CANDIDATE.register, &register);
        fs::write(scratch.0.join("threshold/tower.glb"), SHIPPED).unwrap();
        fs::write(scratch.0.join("threshold/island.glb"), PAYLOAD).unwrap();
        assert_eq!(
            check_release(
                &scratch.0,
                &ArtPins {
                    register: CANDIDATE.register,
                    placement_pin: &digest(placement.as_bytes()),
                    register_pin: &digest(register.as_bytes()),
                    water: None,
                    replacements: replaced(vec![tower_replacement()]),
                },
            ),
            Err(CityProblem::ChangedFile {
                path: "threshold/island.glb".into(),
                what: "size",
            }),
            "the island keeps its own registered size and digest"
        );
    }

    fn city(test: &str) -> Scratch {
        let scratch = Scratch::new(test);
        write_city(&scratch.0);
        scratch
    }

    fn problem(folder: &Path) -> CityProblem {
        check_fixture(folder).expect_err("the city should be refused")
    }

    #[test]
    fn a_good_city_gives_every_part_at_its_translation_with_its_file_under_the_folder() {
        let scratch = city("city-good");
        let parts = check_fixture(&scratch.0).unwrap();
        let places: Vec<_> = parts
            .iter()
            .map(|part| (part.path.as_str(), part.translation.to_array()))
            .collect();
        assert_eq!(
            places,
            [
                ("modules/detail/island.glb", [0.0, 0.0, 0.0]),
                ("modules/detail/tower.glb", [120.0, 8.5, -40.0]),
                ("threshold/east-threshold.glb", [23.0, 8.9, 150.0]),
            ],
            "without the join of the two lists no part would carry both its place and its file"
        );
    }

    #[test]
    fn a_good_city_gives_every_part_its_name_and_its_box() {
        let scratch = city("city-good-boxes");
        let parts = check_fixture(&scratch.0).unwrap();
        let boxes: Vec<_> = parts
            .iter()
            .map(|part| (part.id.as_str(), part.bounds))
            .collect();
        let expected: Vec<_> = PARTS
            .iter()
            .map(|(id, _, translation)| (*id, bounds_at(*translation)))
            .collect();
        assert_eq!(
            boxes, expected,
            "without the box in the placement's parse the place names could not stand over a roof"
        );
    }

    #[test]
    fn a_part_without_a_box_is_malformed() {
        let scratch = city("city-no-box");
        let placed: Vec<String> = PARTS
            .iter()
            .map(|(id, file, t)| {
                if *id == "tower" {
                    format!(r#"{{"id":"{id}","translation":{t:?},"detail":{{"file":"{file}"}}}}"#)
                } else {
                    placed_entry(id, file, *t)
                }
            })
            .collect();
        write_list(&scratch.0, placement_file(), &placed);
        assert!(matches!(
            problem(&scratch.0),
            CityProblem::Malformed { file, .. } if file == placement_file()
        ));
    }

    #[test]
    fn a_missing_folder_is_the_problem() {
        let scratch = Scratch::new("city-no-folder");
        let folder = scratch.0.join("not-there");
        assert_eq!(problem(&folder), CityProblem::MissingFolder(folder));
    }

    #[test]
    fn a_missing_file_is_named() {
        let scratch = city("city-no-file");
        fs::remove_file(scratch.0.join("modules/detail/tower.glb")).unwrap();
        assert_eq!(
            problem(&scratch.0),
            CityProblem::MissingFile("modules/detail/tower.glb".into())
        );
    }

    #[test]
    fn a_missing_register_is_named() {
        let scratch = city("city-no-register");
        fs::remove_file(scratch.0.join(register_file())).unwrap();
        assert_eq!(
            problem(&scratch.0),
            CityProblem::MissingFile(register_file().into())
        );
    }

    #[test]
    fn a_changed_file_fails_by_size_or_by_checksum() {
        let scratch = city("city-changed");
        let tower = scratch.0.join("modules/detail/tower.glb");
        let mut same_size = fs::read(&tower).unwrap();
        *same_size.last_mut().unwrap() ^= 0xff;
        fs::write(&tower, &same_size).unwrap();
        assert_eq!(
            problem(&scratch.0),
            CityProblem::ChangedFile {
                path: "modules/detail/tower.glb".into(),
                what: "checksum"
            },
            "the size alone would not see this"
        );
        same_size.push(0);
        fs::write(tower, same_size).unwrap();
        assert_eq!(
            problem(&scratch.0),
            CityProblem::ChangedFile {
                path: "modules/detail/tower.glb".into(),
                what: "size"
            }
        );
    }

    #[test]
    fn a_placement_that_does_not_match_the_register_is_refused() {
        let scratch = city("city-mismatch");
        let mut placed: Vec<String> = PARTS
            .iter()
            .map(|(id, file, t)| placed_entry(id, file, *t))
            .collect();
        placed.push(placed_entry(
            "cabin",
            "../modules/detail/cabin.glb",
            [1.0, 2.0, 3.0],
        ));
        write_list(&scratch.0, placement_file(), &placed);
        assert_eq!(
            problem(&scratch.0),
            CityProblem::PartsDiffer { id: "cabin".into() },
            "a part the register does not know is not to be shown"
        );
    }

    #[test]
    fn a_register_part_the_placement_leaves_out_is_refused() {
        let scratch = city("city-left-out");
        let placed: Vec<String> = PARTS[..2]
            .iter()
            .map(|(id, file, t)| placed_entry(id, file, *t))
            .collect();
        write_list(&scratch.0, placement_file(), &placed);
        assert_eq!(
            problem(&scratch.0),
            CityProblem::PartsDiffer {
                id: "east-threshold".into()
            }
        );
    }

    #[test]
    fn a_part_whose_file_differs_between_the_lists_is_refused() {
        let scratch = city("city-other-file");
        let placed: Vec<String> = PARTS
            .iter()
            .map(|(id, file, t)| {
                let file = if *id == "tower" {
                    "../modules/detail/island.glb"
                } else {
                    *file
                };
                placed_entry(id, file, *t)
            })
            .collect();
        write_list(&scratch.0, placement_file(), &placed);
        assert_eq!(
            problem(&scratch.0),
            CityProblem::PartsDiffer { id: "tower".into() }
        );
    }

    #[test]
    fn a_broken_list_is_malformed() {
        let scratch = city("city-broken-list");
        fs::write(scratch.0.join(placement_file()), "{ not json").unwrap();
        assert!(matches!(
            problem(&scratch.0),
            CityProblem::Malformed { file, .. } if file == placement_file()
        ));
    }

    #[test]
    fn file_names_stay_inside_the_folder() {
        assert_eq!(
            path_in_folder("../modules/detail/a.glb").as_deref(),
            Ok("modules/detail/a.glb")
        );
        assert_eq!(
            path_in_folder("east-threshold.glb").as_deref(),
            Ok("threshold/east-threshold.glb")
        );
        for outside in ["../../etc/passwd", "/etc/passwd", "..\\x.glb", "../.."] {
            assert!(
                matches!(path_in_folder(outside), Err(CityProblem::UnsafePath(_))),
                "{outside}"
            );
        }
    }

    #[test]
    fn the_variable_wins_over_the_data_folder_and_must_be_absolute() {
        let data = Some(PathBuf::from("/data/aetherfall"));
        assert_eq!(
            city_folder(Some("/elsewhere/city".into()), data.clone()),
            Ok(PathBuf::from("/elsewhere/city"))
        );
        assert_eq!(
            city_folder(None, data.clone()),
            Ok(PathBuf::from("/data/aetherfall/release-2c4e6706-r4/city")),
            "R4's own folder, never R2's, the original 2c4e6706 folder or the retired aetherfall/city"
        );
        assert_eq!(
            city_folder(Some("relative/city".into()), data),
            Err(CityProblem::RelativeFolder("relative/city".into()))
        );
        assert_eq!(city_folder(None, None), Err(CityProblem::NoDataFolder));
    }
}
