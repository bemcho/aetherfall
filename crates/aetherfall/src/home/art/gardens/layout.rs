//! The gardens release (`<city dir>/gardens/`), read and checked before a single plant spawns.
//!
//! The schema is the `SCHEMA` section of `tools/check_garden_layout.py`, which 3d_assets runs on a
//! release before shipping it; this check refuses the same folder for the same reasons. Every file
//! the game reads is pinned by `SHA256SUMS`: a file that differs from its line is a pin mismatch.
//! The check reads every listed file, tens of megabytes, so it runs off the main thread.

/// A small valid release for the tests, written into a scratch folder.
#[cfg(test)]
pub(super) mod fixtures {
    use std::path::Path;

    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};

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
            "city": "a".repeat(64),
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
    use crate::tests::Scratch;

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
    fn the_folder_is_gardens_in_the_city_folder() {
        assert_eq!(
            gardens_folder(Some("/srv/city".into()), None),
            Ok(PathBuf::from("/srv/city/gardens"))
        );
        assert_eq!(
            gardens_folder(None, Some(PathBuf::from("/data/aetherfall"))),
            Ok(PathBuf::from("/data/aetherfall/city/gardens"))
        );
        assert_eq!(gardens_folder(None, None), Err(GardenError::NoDataFolder));
        let relative = gardens_folder(Some("city".into()), None).expect_err("relative");
        assert_eq!(relative.refusal(), Refusal::Invalid);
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
