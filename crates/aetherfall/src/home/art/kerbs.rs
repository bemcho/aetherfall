//! The levels of the kerbs between the alleys and the bare rock. The part `island` holds them in
//! cells of 32 m, each as two meshes round the cell's middle: its stones with their bits of bronze, and
//! one strip with two sides and no bronze.
//!
//! - **Its names.** They end in the number of the cell.
//! - **Only with a raised strip.** The strip draws alone far off, so its top must lie as high as the
//!   stones. Up to r10 it lay about 9 cm lower, mostly under the paving, and showed no kerb at all.
//! - **Its distance.** It is measured to the middle of the cell. No cell is scaled, so it is the
//!   same for all.
//! - **`gt_*`.** None fits: the template has no levels by distance.

use super::levels::{Family, Level};

/// Every stone nearer than this is drawn as a stone.
const STONES_TO_M: f32 = 40.0;
/// A stone can lie this much nearer than the middle of its cell: half the cell's diagonal and a
/// little for its height. In r9 the farthest lies 22.74 m from it.
const REACH_OF_A_CELL_M: f32 = 22.8;
const STRIP_FROM_M: f32 = STONES_TO_M + REACH_OF_A_CELL_M;

/// There is no middle level, so the near one hands over to the far one.
pub(super) const FAMILY: Family = Family {
    prefix: "kerb-",
    meshes: &[("near", Level::Near), ("far", Level::Far)],
    middle_from_m: STRIP_FROM_M,
    far_from_m: STRIP_FROM_M,
};

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use bevy::gltf::gltf;

    use super::*;

    const CELL_M: f32 = 32.0;
    /// The strips of r10 lie three times as far below their stones.
    const LEVEL_WITH_THE_STONES_M: f32 = 0.03;

    /// How high the kerb stone of each cell reaches in one of its two meshes, by the cell's number.
    fn tops_m(island: &gltf::Gltf, form: &str) -> BTreeMap<String, f32> {
        let top_of = |mesh: &gltf::Mesh| {
            mesh.primitives()
                .filter(|part| part.material().name() == Some("Kerb stone"))
                .map(|part| part.bounding_box().max[1])
                .reduce(f32::max)
        };
        island
            .meshes()
            .filter_map(|mesh| {
                let cell = mesh.name()?.strip_prefix(form)?.to_owned();
                Some((cell, top_of(&mesh)?))
            })
            .collect()
    }

    #[test]
    fn the_installed_strips_lie_as_high_as_the_stones_they_stand_for() {
        let city = std::env::var_os("AETHERFALL_CITY_DIR").map_or_else(
            || {
                std::env::home_dir()
                    .unwrap_or_default()
                    .join(".local/share/aetherfall")
                    .join(crate::home::art::city::INSTALLED.folder_in_data)
            },
            std::path::PathBuf::from,
        );
        if !city.is_dir() {
            return eprintln!("skipped: no city at {}", city.display());
        }
        let island = gltf::Gltf::open(city.join("modules/detail/island.glb")).expect("the island");
        let [stones, strips] = ["kerb-near-", "kerb-far-"].map(|form| tops_m(&island, form));
        assert!(!stones.is_empty(), "no kerb was read");
        assert!(stones.keys().eq(strips.keys()), "a cell lacks one form");

        let mut above_m: Vec<f32> = stones
            .iter()
            .map(|(cell, stone_m)| strips[cell] - stone_m)
            .collect();
        above_m.sort_by(f32::total_cmp);
        let middle_m = above_m[above_m.len() / 2];

        assert!(middle_m.abs() < LEVEL_WITH_THE_STONES_M, "{middle_m} m");
    }

    #[test]
    fn the_strip_begins_where_the_whole_cell_is_past_the_stones_distance() {
        let farthest_middle_m = STONES_TO_M + CELL_M.hypot(CELL_M) / 2.0;
        let past_it_m = FAMILY.far_from_m - farthest_middle_m;

        assert!((0.0..0.5).contains(&past_it_m), "{past_it_m}");
    }
}
