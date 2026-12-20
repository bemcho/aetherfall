//! What the new city's folder must hold, and the check of every file against the register.
//!
//! The folder is read-only and private to the owner for now. Nothing in it enters the repository.
//! A check names the first problem it finds and stops: a city is complete or it is not shown.

use std::{
    collections::BTreeMap,
    ffi::OsString,
    fmt,
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
};

use bevy::math::Vec3;
use serde::{Deserialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};

/// The folder of the new city, when the player's data folder is not where it stands.
pub(super) const FOLDER_VARIABLE: &str = "AETHERFALL_CITY_DIR";
/// The city's folder in the player's data folder.
const FOLDER_IN_DATA: &str = "city";
/// Where each part stands and the box it fills, `(east, up, south)` in metres from the city root.
const PLACEMENT: &str = "threshold/placement.json";
/// The register of the frozen release: each part's file, size and SHA-256.
const REGISTER: &str = "release-51e4bd78/parts.json";
/// The folder the placement's file names are relative to.
const PLACEMENT_FOLDER: &str = "threshold";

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

    pub(super) fn south_face(self) -> f32 {
        self.max[2]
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
                "part {id} is not the same in {PLACEMENT} and {REGISTER}"
            ),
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

/// Where the game looks for the city: the variable if it is set, else `aetherfall/city` in the
/// player's data folder. A folder that is not there is the first problem of the check, not of this.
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

/// Reads the placement and the register, joins them, and checks every file's size and SHA-256.
/// It reads about 300 MB, so it runs off the main thread.
pub(super) fn check_city(folder: &Path) -> Result<Vec<CityPart>, CityProblem> {
    check_parts(
        folder,
        Some((
            "51e4bd7815ca056a58159a32fd597850a29e6a9fdc678ca3416ee07ce239ff32",
            "a7517b233db4577be3f9af35bc6bebd793f792250412a98428e8e8643d600e68",
        )),
    )
}

#[cfg(test)]
pub(super) fn check_fixture(folder: &Path) -> Result<Vec<CityPart>, CityProblem> {
    check_parts(folder, None)
}

fn check_parts(folder: &Path, pins: Option<(&str, &str)>) -> Result<Vec<CityPart>, CityProblem> {
    if !folder.is_dir() {
        return Err(CityProblem::MissingFolder(folder.to_owned()));
    }
    let parts = read_parts(folder, pins)?;
    parts.iter().try_for_each(|part| check_file(folder, part))?;
    Ok(parts)
}

fn read_parts(folder: &Path, pins: Option<(&str, &str)>) -> Result<Vec<CityPart>, CityProblem> {
    let placement: Placement = read_json(folder, PLACEMENT, pins.map(|pair| pair.0))?;
    let register: Register = read_json(folder, REGISTER, pins.map(|pair| pair.1))?;
    if placement.parts.is_empty() {
        return Err(CityProblem::NoParts);
    }
    let mut registered: BTreeMap<String, RegisteredPart> = register
        .parts
        .into_iter()
        .map(|part| (part.id.clone(), part))
        .collect();
    let mut parts = Vec::with_capacity(placement.parts.len());
    for placed in placement.parts {
        let differ = || CityProblem::PartsDiffer {
            id: placed.id.clone(),
        };
        let entry = registered.remove(&placed.id).ok_or_else(differ)?;
        if placed.detail.file != entry.detail.file {
            return Err(differ());
        }
        parts.push(CityPart {
            path: path_in_folder(&entry.detail.file)?,
            translation: Vec3::from(placed.translation),
            bounds: placed.bounds,
            id: placed.id,
            bytes: entry.detail.bytes,
            sha256: entry.detail.sha256,
        });
    }
    match registered.into_keys().next() {
        Some(id) => Err(CityProblem::PartsDiffer { id }),
        None => Ok(parts),
    }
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

fn check_file(folder: &Path, part: &CityPart) -> Result<(), CityProblem> {
    let path = folder.join(&part.path);
    let changed = |what| CityProblem::ChangedFile {
        path: part.path.clone(),
        what,
    };
    let metadata = fs::metadata(&path).map_err(|error| unreadable(&part.path, &error))?;
    if metadata.len() != part.bytes {
        return Err(changed("size"));
    }
    let checksum = sha256_of(&path).map_err(|error| unreadable(&part.path, &error))?;
    if checksum.eq_ignore_ascii_case(&part.sha256) {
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
        write_list(folder, REGISTER, &registered);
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
        REGISTER
    }
}

#[cfg(test)]
mod tests {
    use super::{fixtures::*, *};
    use crate::tests::Scratch;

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
            Ok(PathBuf::from("/data/aetherfall/city"))
        );
        assert_eq!(
            city_folder(Some("relative/city".into()), data),
            Err(CityProblem::RelativeFolder("relative/city".into()))
        );
        assert_eq!(city_folder(None, None), Err(CityProblem::NoDataFolder));
    }
}
