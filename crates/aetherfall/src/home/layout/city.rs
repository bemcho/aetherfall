//! The pinned Rock City layout and its matching street heights.

use super::{
    CovenantPropLayout, Footprint, Place, PlaceBox, Roof, StreetGrid, Streets, TableLayout,
    TableLayoutError, play_spots, table_error,
};
use crate::home::art::city::{CityRelease, INSTALLED};
use af_sim::ids::Faction;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{fs, io, path::Path};

/// Keep the I/O kind for the recovery screen and walker. The art check separately
/// pins the placement and register on the exact bytes it parses. Only the installed
/// release's pair is read; the paired parser then holds it to that release's floor.
pub(in crate::home) fn load_city_table(layout: &Path) -> io::Result<TableLayout> {
    let (table, heights) = INSTALLED.read_layout(layout)?;
    paired::parse_paired_city(&table, &heights).map_err(|error| io::Error::other(error.to_string()))
}

#[cfg(test)]
impl TableLayout {
    /// The table of the release installed at `layout`, read as the game reads it.
    pub(crate) fn of_installed_city(layout: &Path) -> io::Result<Self> {
        load_city_table(layout)
    }
}

impl CityRelease<'_> {
    pub(in crate::home) fn read_layout(&self, layout: &Path) -> io::Result<(Vec<u8>, Vec<u8>)> {
        read_city_pair(layout, self.table_pin, self.heights_pin)
    }
}

fn read_city_pair(
    layout: &Path,
    table_digest: &str,
    heights_digest: &str,
) -> io::Result<(Vec<u8>, Vec<u8>)> {
    if !layout.is_absolute() {
        return Err(io::Error::other(
            "AETHERFALL_CITY_LAYOUT_DIR must be an absolute path",
        ));
    }
    let table = checked_file(&layout.join("table_city.ron"), table_digest)?;
    let heights = checked_file(&layout.join("heights.bin"), heights_digest)?;
    Ok((table, heights))
}

fn checked_file(path: &Path, digest: &str) -> io::Result<Vec<u8>> {
    let bytes = fs::read(path)
        .map_err(|error| io::Error::new(error.kind(), format!("{}: {error}", path.display())))?;
    if sha256_hex(&bytes) != digest {
        return Err(io::Error::other(format!(
            "{}: SHA-256 mismatch",
            path.display()
        )));
    }
    Ok(bytes)
}

fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

const NORTH_WEST: [i32; 2] = [-492, -380];
const COLUMNS: usize = 985;
const ROWS: usize = 761;

/// What one release's street grid must show: how many cells are measured, and the heights
/// of the two ends of the main stair, in centimetres. Every release's file has the same
/// size and marks a missing cell with `i16::MIN`, so these numbers tell the floors apart.
#[derive(Debug, PartialEq)]
struct FloorProfile {
    street_cells: usize,
    stair_top_cm: i16,
    stair_foot_cm: i16,
}

/// The floor of release 51e4bd78, the offline control. The live loader never reads it.
const CONTROL_FLOOR: FloorProfile = FloorProfile {
    street_cells: 171_795,
    stair_top_cm: 894,
    stair_foot_cm: 47,
};

const STAIR_TOP: [i32; 2] = [3, 146];
const STAIR_FOOT: [i32; 2] = [3, 340];

fn metres(cm: i16) -> f32 {
    f32::from(cm) / 100.0
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct City {
    table: TableLayout,
    plaque: PlaceBox,
    roofs: Vec<Roof>,
}

/// Read the 51e4bd78 control's layout and its headerless, little-endian centimetre grid,
/// for the offline tests measured on that city. Only the control's floor passes.
pub fn parse_city_table(text: &str, heights: &[u8]) -> Result<TableLayout, TableLayoutError> {
    parse_city_floor(text, heights, &CONTROL_FLOOR)
}

/// Check street coverage before StreetGrid fills every hole with a neighbour's height.
fn parse_city_floor(
    text: &str,
    heights: &[u8],
    floor: &FloorProfile,
) -> Result<TableLayout, TableLayoutError> {
    let City {
        mut table,
        plaque,
        roofs,
    } = ron::from_str(text).map_err(TableLayoutError::Parse)?;
    table.tally_plaque = Some(plaque);
    table.city_roofs = roofs;
    table.validate()?;
    validate_districts(&table)?;
    validate_plaque(&table)?;
    validate_roofs(&table)?;
    let raw = RawStreets::decode(heights)?;
    raw.validate(&table, floor)?;
    table.street_grid = Some(
        StreetGrid::new(NORTH_WEST, COLUMNS, &raw.0)
            .map_err(|error| table_error("heights.bin", error.to_string()))?,
    );
    Ok(table)
}

/// Tables and heights of the known releases, read together by their pinned digests.
/// The control's pins are its own: they do not follow `INSTALLED`.
pub(super) mod paired {
    use super::{
        CONTROL_FLOOR, FloorProfile, TableLayout, TableLayoutError, parse_city_floor, sha256_hex,
        table_error,
    };

    /// The floor of release 2c4e6706's R8, the RC-09 refit: the same main stair as the original
    /// floor, 37 more measured cells, and a table of its own.
    pub(super) const RC09_FLOOR: FloorProfile = FloorProfile {
        street_cells: 225_843,
        stair_top_cm: 3_495,
        stair_foot_cm: 79,
    };

    /// The SHA-256 of the two files of one release, and the floor they must show.
    pub(super) struct ReleasePins<'a> {
        pub(super) table_pin: &'a str,
        pub(super) heights_pin: &'a str,
        pub(super) floor: &'a FloorProfile,
    }

    /// Release 51e4bd78, the offline control.
    pub(super) const CONTROL_PINS: ReleasePins<'static> = ReleasePins {
        table_pin: "f79384e7030f21ad33c2bd173670884a6243131e67075db5c406d3a9c7fe1af9",
        heights_pin: "7a070d3cde643b952b019ebf6a5fe81ab58dab6a22568ef517577db8ad4aedcc",
        floor: &CONTROL_FLOOR,
    };

    pub(super) const RC09_PINS: ReleasePins<'static> = ReleasePins {
        table_pin: "04133c4f2913c152eff6ff476f61bd1b856bbfb63e0ba5cec01d76a12944c95f",
        heights_pin: "9c9e82f7c53e113a714d51e49fbf792aacc246042755d293ee56c1644c67f6a6",
        floor: &RC09_FLOOR,
    };

    const KNOWN_RELEASES: [ReleasePins<'static>; 2] = [CONTROL_PINS, RC09_PINS];

    /// Read a table and heights that are the pinned bytes of one known release.
    /// Mixed, corrupt, truncated and unknown files are refused before any is parsed.
    pub(in crate::home) fn parse_paired_city(
        table: &[u8],
        heights: &[u8],
    ) -> Result<TableLayout, TableLayoutError> {
        let floor = release_of(&KNOWN_RELEASES, table, heights)?;
        let text = std::str::from_utf8(table)
            .map_err(|error| table_error("table_city.ron", error.to_string()))?;
        parse_city_floor(text, heights, floor)
    }

    /// The floor of the release that both files belong to.
    pub(super) fn release_of<'a>(
        releases: &[ReleasePins<'a>],
        table: &[u8],
        heights: &[u8],
    ) -> Result<&'a FloorProfile, TableLayoutError> {
        let table_digest = sha256_hex(table);
        let Some(release) = releases
            .iter()
            .find(|release| release.table_pin == table_digest)
        else {
            return Err(table_error("table_city.ron", "matches no known release"));
        };
        let heights_digest = sha256_hex(heights);
        if release.heights_pin == heights_digest {
            return Ok(release.floor);
        }
        let reason = if releases
            .iter()
            .any(|other| other.heights_pin == heights_digest)
        {
            "belongs to another release than table_city.ron"
        } else {
            "matches no known release"
        };
        Err(table_error("heights.bin", reason))
    }
}

fn validate_districts(table: &TableLayout) -> Result<(), TableLayoutError> {
    const DISTRICTS: [(&str, Option<Faction>); 6] = [
        ("masts", None),
        ("bower", None),
        ("ledges", None),
        ("skirts", Some(Faction::Tidewardens)),
        ("stillworks", Some(Faction::Ironcrown)),
        ("roots", None),
    ];
    let count = table.silhouettes.len();
    if count != DISTRICTS.len() {
        return Err(table_error(
            "silhouettes",
            format!("expected {} entries, found {count}", DISTRICTS.len()),
        ));
    }
    for (index, row) in table.silhouettes.iter().enumerate() {
        let (district, faction) = DISTRICTS[index];
        if row.district != district {
            return Err(table_error(
                format!("silhouettes[{index}].district"),
                format!("expected {district}, found {:?}", row.district),
            ));
        }
        if row.faction != faction {
            return Err(table_error(
                format!("silhouettes[{index}].faction"),
                format!(
                    "expected {faction:?} for {district}, found {:?}",
                    row.faction
                ),
            ));
        }
    }
    Ok(())
}

fn validate_plaque(table: &TableLayout) -> Result<(), TableLayoutError> {
    let slab = table.place_box(Place::TallyWall);
    let plaque = table.tally_plaque.as_ref().expect("required in city data");
    let footprint = |part: &PlaceBox| {
        let [width, depth, _] = part.size_m;
        Footprint::centred(part.centre_m, [width, depth])
    };
    let wall = footprint(slab);
    let face = footprint(plaque);
    let top = |part: &PlaceBox| i64::from(part.foot_cm) + 100 * i64::from(part.size_m[2]);
    if plaque.place != Place::TallyWall
        || plaque.size_m.iter().any(|&size| size <= 0)
        || face.min[0] < wall.min[0]
        || face.max[0] > wall.max[0]
        || face.min[1] > wall.max[1]
        || face.max[1] < wall.max[1]
        || plaque.foot_cm < slab.foot_cm
        || top(plaque) > top(slab)
    {
        return Err(table_error(
            "plaque",
            "must fit the south face of the Tally Wall",
        ));
    }
    Ok(())
}

fn validate_roofs(table: &TableLayout) -> Result<(), TableLayoutError> {
    let roofs = &table.city_roofs;
    let deck = Footprint::centred([0, 0], table.deck.size_m);
    for roof in roofs {
        let bounds = &roof.footprint;
        if !deck.contains(bounds)
            || (0..2).any(|axis| bounds.min[axis] >= bounds.max[axis])
            || !roof.foot_alt_m.is_finite()
            || !roof.alt_m.is_finite()
            || roof.foot_alt_m >= roof.alt_m
            || matches!(roof.place, Some(Place::Plot(_)))
        {
            return Err(table_error("roofs", "invalid building bounds or owner"));
        }
        if let Some(place) = roof.place {
            table.validate_known_place("roofs", place)?;
        }
    }
    for part in &table.places {
        if matches!(part.place, Place::Plot(_)) {
            continue;
        }
        let count = roofs
            .iter()
            .filter(|roof| roof.place == Some(part.place))
            .count();
        if count == 0 || (part.place == Place::WeighHouse && count == 1) {
            return Err(table_error(
                "roofs",
                format!("missing parts of {}", part.place.key()),
            ));
        }
    }
    if !roofs.iter().any(|roof| roof.place.is_none()) {
        return Err(table_error("roofs", "missing ordinary buildings"));
    }
    Ok(())
}

struct RawStreets(Vec<Option<f32>>);

impl RawStreets {
    fn decode(bytes: &[u8]) -> Result<Self, TableLayoutError> {
        if bytes.len() != ROWS * COLUMNS * 2 {
            return Err(table_error(
                "heights.bin",
                "expected 985 × 761 signed centimetres",
            ));
        }
        let (pairs, _) = bytes.as_chunks::<2>();
        let cells: Vec<_> = pairs
            .iter()
            .map(|&pair| {
                let cm = i16::from_le_bytes(pair);
                (cm != i16::MIN).then_some(metres(cm))
            })
            .collect();
        let raw = Self(cells);
        if raw.measured() == 0 {
            return Err(table_error("heights.bin", "no street cells"));
        }
        Ok(raw)
    }

    fn measured(&self) -> usize {
        self.0.iter().flatten().count()
    }

    fn check_street_cells(&self, floor: &FloorProfile) -> Result<(), TableLayoutError> {
        let measured = self.measured();
        if measured != floor.street_cells {
            return Err(table_error(
                "heights.bin",
                format!(
                    "expected {} street cells, found {measured}",
                    floor.street_cells
                ),
            ));
        }
        Ok(())
    }

    fn check_stair_elevations(&self, floor: &FloorProfile) -> Result<(), TableLayoutError> {
        if self.height(STAIR_TOP) != Some(metres(floor.stair_top_cm))
            || self.height(STAIR_FOOT) != Some(metres(floor.stair_foot_cm))
        {
            return Err(table_error("heights.bin", "wrong main stair elevations"));
        }
        Ok(())
    }

    fn height(&self, [x, z]: [i32; 2]) -> Option<f32> {
        let col = usize::try_from(x.checked_sub(NORTH_WEST[0])?).ok()?;
        let row = usize::try_from(z.checked_sub(NORTH_WEST[1])?).ok()?;
        if col >= COLUMNS || row >= ROWS {
            return None;
        }
        self.0[row * COLUMNS + col]
    }

    fn require(
        &self,
        field: &str,
        centre: [i32; 2],
        half: [i32; 2],
    ) -> Result<(), TableLayoutError> {
        let [x, z] = centre;
        let [dx, dz] = half;
        for south in z - dz..=z + dz {
            for east in x - dx..=x + dx {
                if self.height([east, south]).is_none() {
                    return Err(table_error(
                        field,
                        format!("no street at ({east}, {south})"),
                    ));
                }
            }
        }
        Ok(())
    }

    fn validate(&self, table: &TableLayout, floor: &FloorProfile) -> Result<(), TableLayoutError> {
        self.check_street_cells(floor)?;
        if table.stair_width_m != 6 || table.stair_segments != [[[3, 146], [3, 340]]] {
            return Err(table_error("stair_segments", "expected the 6 m main stair"));
        }
        for z in 146..=340 {
            self.require("stair_segments", [3, z], [3, 0])?;
        }
        self.check_stair_elevations(floor)?;
        for plot in table.plots() {
            // Samples strictly inside the court. Its boundary can meet a neighbouring wall.
            let [w, d, _] = plot.size_m;
            self.require("plots", plot.centre_m, [(w - 1) / 2, (d - 1) / 2])?;
            if self.height(plot.centre_m) != Some(plot.foot_cm as f32 / 100.0) {
                return Err(table_error("plots", "foot must match the court"));
            }
        }
        self.require("notice_board", table.notice_board.at, [6, 1])?;
        self.require("kite", table.kite.at_m, [0, 0])?;
        self.require("cradle.door", table.cradle.door, [0, 0])?;
        for prop in table.covenant_props.values() {
            if let CovenantPropLayout::SeasonBoard { at, .. } = prop {
                self.require("SeasonBoard", *at, [13, 2])?;
            }
        }
        let life = &table.walkers.life;
        let radius = life.drawn_m(f32::from(life.child_near_m) * 100.0) * 0.5;
        let room = radius.ceil() as i32;
        if !play_spots(table, &Streets::of(table))
            .into_iter()
            .any(|[x, z]| {
                self.require("play", [x.floor() as i32, z.floor() as i32], [room; 2])
                    .is_ok()
            })
        {
            return Err(table_error(
                "town_anchors.plaza",
                "no play spot on real streets",
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::home::{
        layout::builtin_table,
        pick::{Solid, TableSolids, straight_down},
        text::HomeText,
        views::hall_lines,
    };
    use af_home::{
        command::{HomeAction, HomeCommand, Prompt},
        data::HomeData,
        save::save_text,
        sim::{HomeSetup, HomeSim},
    };
    use sha2::{Digest, Sha256};
    use std::{env, fs, path::PathBuf};

    const TABLE: &[u8] = b"(revision: 1)";
    const HEIGHTS: &[u8] = &[0, 0xff, 2, 0];

    struct PairDir(PathBuf);

    impl PairDir {
        fn new() -> Self {
            let dir = env::temp_dir().join(format!(
                "aetherfall-city-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            let dir = std::path::absolute(dir).unwrap();
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }

        fn read(&self) -> io::Result<(Vec<u8>, Vec<u8>)> {
            read_city_pair(
                &self.0,
                &format!("{:x}", Sha256::digest(TABLE)),
                &format!("{:x}", Sha256::digest(HEIGHTS)),
            )
        }

        fn write(&self, table: &[u8], heights: &[u8]) {
            fs::write(self.0.join("table_city.ron"), table).unwrap();
            fs::write(self.0.join("heights.bin"), heights).unwrap();
        }

        fn assert_mismatch(&self, file: &str) {
            let error = self.read().unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::Other);
            assert_eq!(
                error.to_string(),
                format!("{}: SHA-256 mismatch", self.0.join(file).display())
            );
        }
    }

    impl Drop for PairDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn city_pair_returns_matching_bytes_in_order() {
        let dir = PairDir::new();
        dir.write(TABLE, HEIGHTS);
        assert_eq!(dir.read().unwrap(), (TABLE.to_vec(), HEIGHTS.to_vec()));
    }

    #[test]
    fn city_pair_rejects_swapped_files() {
        let dir = PairDir::new();
        dir.write(HEIGHTS, TABLE);
        dir.assert_mismatch("table_city.ron");
        dir.write(TABLE, TABLE);
        dir.assert_mismatch("heights.bin");
    }

    #[test]
    fn city_pair_rejects_mixed_revisions() {
        let dir = PairDir::new();
        dir.write(b"(revision: 2)", HEIGHTS);
        dir.assert_mismatch("table_city.ron");
        dir.write(TABLE, &[4, 0, 5, 0]);
        dir.assert_mismatch("heights.bin");
    }

    #[test]
    fn city_pair_rejects_truncation_on_either_side() {
        let dir = PairDir::new();
        dir.write(&TABLE[..3], HEIGHTS);
        dir.assert_mismatch("table_city.ron");
        dir.write(TABLE, &HEIGHTS[..1]);
        dir.assert_mismatch("heights.bin");
    }

    #[test]
    fn city_pair_preserves_not_found_for_either_file() {
        let dir = PairDir::new();
        for file in ["table_city.ron", "heights.bin"] {
            dir.write(TABLE, HEIGHTS);
            let path = dir.0.join(file);
            fs::remove_file(&path).unwrap();
            let error = dir.read().unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::NotFound);
            assert!(error.to_string().starts_with(&path.display().to_string()));
        }
    }

    #[test]
    fn city_pair_rejects_relative_paths_before_reading() {
        let Err(error) = load_city_table(Path::new("synthetic-city")) else {
            panic!("accepted a relative city directory");
        };
        assert_eq!(error.kind(), io::ErrorKind::Other);
        assert!(error.to_string().contains("must be an absolute path"));
    }

    fn assert_district_error(table: &TableLayout, expected: &str) {
        let error = validate_districts(table).unwrap_err();
        let TableLayoutError::InvalidField { field, .. } = error else {
            panic!("expected an invalid field, got {error}");
        };
        assert_eq!(field, expected);
    }

    #[test]
    fn city_districts_accept_the_six_fixture_rows() {
        validate_districts(&builtin_table()).unwrap();
    }

    #[test]
    fn city_districts_reject_missing_and_extra_rows() {
        let mut table = builtin_table();
        let roots = table.silhouettes.pop().unwrap();
        assert_district_error(&table, "silhouettes");
        let mut table = builtin_table();
        table.silhouettes.push(roots);
        assert_district_error(&table, "silhouettes");
    }

    #[test]
    fn city_districts_reject_duplicate_reordered_and_renamed_rows() {
        let mut table = builtin_table();
        table.silhouettes[1].district = "masts".into();
        assert_district_error(&table, "silhouettes[1].district");
        let mut table = builtin_table();
        table.silhouettes.swap(0, 2);
        assert_district_error(&table, "silhouettes[0].district");
        let mut table = builtin_table();
        table.silhouettes[5].district = "root".into();
        assert_district_error(&table, "silhouettes[5].district");
    }

    #[test]
    fn city_districts_reject_swapped_and_missing_factions() {
        let mut table = builtin_table();
        table.silhouettes[3].faction = Some(Faction::Ironcrown);
        table.silhouettes[4].faction = Some(Faction::Tidewardens);
        assert_district_error(&table, "silhouettes[3].faction");
        table.silhouettes[3].faction = Some(Faction::Tidewardens);
        assert_district_error(&table, "silhouettes[4].faction");
        for index in [3, 4] {
            let mut table = builtin_table();
            table.silhouettes[index].faction = None;
            assert_district_error(&table, &format!("silhouettes[{index}].faction"));
        }
    }

    #[test]
    fn city_districts_reject_factions_on_neutral_rows() {
        for index in [0, 1, 2, 5] {
            let mut table = builtin_table();
            table.silhouettes[index].faction = Some(Faction::Ironcrown);
            assert_district_error(&table, &format!("silhouettes[{index}].faction"));
        }
    }

    #[test]
    fn raw_mask_keeps_holes_and_checks_both_edges_of_the_stair() {
        assert!(RawStreets::decode(&[0, 0]).is_err());
        let mut bytes = vec![0; ROWS * COLUMNS * 2];
        for pair in bytes.as_chunks_mut::<2>().0 {
            pair.copy_from_slice(&i16::MIN.to_le_bytes());
        }
        assert!(RawStreets::decode(&bytes).is_err());
        for pair in bytes.as_chunks_mut::<2>().0.iter_mut().take(171_795) {
            pair.copy_from_slice(&(-123_i16).to_le_bytes());
        }
        let mut raw = RawStreets::decode(&bytes).unwrap();
        assert_eq!(raw.height(NORTH_WEST), Some(-1.23));
        assert_eq!(raw.height([493, -380]), None);
        assert_eq!(raw.height([492, 380]), None);
        raw.0.fill(Some(0.0));
        for x in [0, 6] {
            let index = (243 + 380) * COLUMNS + x + 492;
            raw.0[index] = None;
            assert!(raw.require("stair", [3, 243], [3, 97]).is_err());
            raw.0[index] = Some(0.0);
        }
    }

    #[test]
    fn plaque_names_must_fit_the_plaque_and_legacy_names_the_slab() {
        let mut table = builtin_table();
        table.tally_wall.name_points[0][0] += 20;
        table.validate().unwrap();
        table.tally_plaque = Some(PlaceBox {
            place: Place::TallyWall,
            centre_m: [-180, 45],
            size_m: [12, 2, 30],
            foot_cm: 0,
            label_cm: 0,
        });
        validate_plaque(&table).unwrap();
        assert!(table.validate().is_err());
        table.tally_wall.name_points[0][0] -= 20;
        table.validate().unwrap();
        table.tally_plaque.as_mut().unwrap().centre_m[1] += 3;
        assert!(validate_plaque(&table).is_err());
        table.tally_plaque = None;
        table.tally_wall.name_points[0][1] += 1;
        assert!(table.validate().is_err());
    }

    fn check_required_maps(table: &mut TableLayout) {
        let (id, place) = table.use_props.pop_first().unwrap();
        assert!(table.validate().unwrap_err().to_string().contains(&id));
        table.use_props.insert(id, place);
        let (id, place) = table.event_places.pop_first().unwrap();
        assert!(table.validate().unwrap_err().to_string().contains(&id));
        table.event_places.insert(id, place);
        let (id, prop) = table.covenant_props.pop_first().unwrap();
        assert!(table.validate().unwrap_err().to_string().contains(&id));
        table.covenant_props.insert(id, prop);
        table.validate().unwrap();
    }

    fn check_saves(legacy: &TableLayout, city: &TableLayout) {
        let text = HomeText::builtin().unwrap();
        let setup = HomeSetup {
            age_seed: 1,
            fast_from_start: false,
        };
        let mut sim = HomeSim::new(HomeData::builtin().unwrap(), &setup, None).unwrap();
        sim.step(&[]);
        sim.step(&[HomeCommand {
            tick: 1,
            action: HomeAction::Dismiss(Prompt::StartCard),
        }]);
        let mut resumed =
            HomeSim::from_save(HomeData::builtin().unwrap(), sim.save(), None).unwrap();
        assert_eq!(sim.state_hash(), resumed.state_hash());
        for table in [legacy, city] {
            table.check_plot_count(sim.data().shelf.plots).unwrap();
        }
        for _ in 0..20 {
            assert_eq!(
                hall_lines(&sim, &text, legacy.ring.segments),
                hall_lines(&resumed, &text, city.ring.segments)
            );
            sim.step(&[]);
            resumed.step(&[]);
            assert_eq!(sim.state_hash(), resumed.state_hash());
        }
        assert!(sim.tick() > 2);
        assert_eq!(save_text(&sim.save()), save_text(&resumed.save()));
    }

    fn check_roof_hits(table: &TableLayout) {
        let solids = TableSolids {
            layout: table,
            case: None,
        };
        // Armillary, low east roof and the south steps belong to the same Place.
        for at in [(2.0, -108.0), (100.0, -163.0), (3.0, 10.0)] {
            assert_eq!(
                solids.place_under(straight_down(at)),
                Some(Place::WeighHouse)
            );
        }
        let archive = straight_down((-420.0, -245.0));
        assert_eq!(solids.first_under(archive), Some(Solid::House));
        assert_eq!(solids.place_under(archive), None);
        assert_eq!(
            solids.place_under(straight_down((-71.0, 194.0))),
            Some(Place::TallyWall)
        );
    }

    // The queue forwards test arguments, including libtest's --skip value. No machine path
    // or private files belong in a checkout, and this test never writes to the given folder.
    #[test]
    #[ignore = "requires --skip city-dir=<private step 6b folder>"]
    fn private_city_step6b() {
        let dir = env::args()
            .find_map(|arg| arg.strip_prefix("city-dir=").map(PathBuf::from))
            .expect("pass --skip city-dir=<private step 6b folder>");
        let text = fs::read_to_string(dir.join("table_city.ron")).unwrap();
        let bytes = fs::read(dir.join("heights.bin")).unwrap();
        assert_eq!(
            format!("{:x}", Sha256::digest(&bytes)),
            "7a070d3cde643b952b019ebf6a5fe81ab58dab6a22568ef517577db8ad4aedcc"
        );
        let mut city = parse_city_table(&text, &bytes).unwrap();
        let mut legacy = builtin_table();
        assert!(legacy.street_grid.is_none());
        assert_eq!(city.places.len(), 11);
        assert!(city.window_boxes.is_empty());
        let visible = &city.walkers.visible;
        assert_eq!(
            [
                visible.dawn_pm,
                visible.work_pm,
                visible.commons_pm,
                visible.night_pm
            ],
            [0; 4]
        );
        check_required_maps(&mut legacy);
        check_required_maps(&mut city);
        check_saves(&legacy, &city);
        check_roof_hits(&city);

        let raw = RawStreets::decode(&bytes).unwrap();
        for (name, at) in [
            ("north-east terrace", [101, -210]),
            ("east landing", [100, -183]),
        ] {
            let height = raw.height(at).expect("terrace focus on a real street");
            assert_eq!(
                city.ground_height_m(at.map(|m| m as f32)),
                city.root_height_m() + height
            );
            crate::camera::assert_close_view_clear(&city, name, at);
        }
    }
}

/// The street grid and the pair of files of each known release: one floor profile per release,
/// and a pair is accepted only when both files are the pinned bytes of the same release.
#[cfg(test)]
mod release_tests {
    use super::paired::{
        CONTROL_PINS, RC09_FLOOR, RC09_PINS, ReleasePins, parse_paired_city, release_of,
    };
    use super::*;
    use std::{env, fs, path::PathBuf};

    const TABLE_A: &[u8] = b"(release: a)";
    const TABLE_B: &[u8] = b"(release: b)";
    const HEIGHTS_A: &[u8] = b"heights of a";
    const HEIGHTS_B: &[u8] = b"heights of b";

    fn digest(bytes: &[u8]) -> String {
        format!("{:x}", Sha256::digest(bytes))
    }

    /// A grid of `measured` street cells: the given ones, then the first free cells in row order.
    fn grid_bytes(fixed: &[([i32; 2], i16)], measured: usize) -> Vec<u8> {
        let mut cells = vec![i16::MIN; ROWS * COLUMNS];
        for &([east, south], cm) in fixed {
            let column = usize::try_from(east - NORTH_WEST[0]).unwrap();
            let row = usize::try_from(south - NORTH_WEST[1]).unwrap();
            cells[row * COLUMNS + column] = cm;
        }
        let spare = measured
            .checked_sub(fixed.len())
            .expect("more fixed cells than measured cells");
        cells
            .iter_mut()
            .filter(|cell| **cell == i16::MIN)
            .take(spare)
            .for_each(|cell| *cell = 0);
        cells.iter().flat_map(|cell| cell.to_le_bytes()).collect()
    }

    fn stair_ends(top_cm: i16, foot_cm: i16) -> [([i32; 2], i16); 2] {
        [([3, 146], top_cm), ([3, 340], foot_cm)]
    }

    fn floor_bytes(floor: &FloorProfile) -> Vec<u8> {
        grid_bytes(
            &stair_ends(floor.stair_top_cm, floor.stair_foot_cm),
            floor.street_cells,
        )
    }

    fn floor_grid(floor: &FloorProfile) -> RawStreets {
        RawStreets::decode(&floor_bytes(floor)).unwrap()
    }

    fn field_and_message(error: TableLayoutError) -> (String, String) {
        let TableLayoutError::InvalidField { field, message } = error else {
            panic!("expected an invalid field, got {error}");
        };
        (field, message)
    }

    fn with_two_releases(check: impl FnOnce(&[ReleasePins<'_>])) {
        let (table_a, heights_a) = (digest(TABLE_A), digest(HEIGHTS_A));
        let (table_b, heights_b) = (digest(TABLE_B), digest(HEIGHTS_B));
        check(&[
            ReleasePins {
                table_pin: &table_a,
                heights_pin: &heights_a,
                floor: &CONTROL_FLOOR,
            },
            ReleasePins {
                table_pin: &table_b,
                heights_pin: &heights_b,
                floor: &RC09_FLOOR,
            },
        ]);
    }

    #[test]
    fn floor_profiles_hold_the_measured_numbers_of_each_release() {
        assert_eq!(
            CONTROL_FLOOR,
            FloorProfile {
                street_cells: 171_795,
                stair_top_cm: 894,
                stair_foot_cm: 47,
            }
        );
        assert_eq!(
            RC09_FLOOR,
            FloorProfile {
                street_cells: 225_843,
                stair_top_cm: 3_495,
                stair_foot_cm: 79,
            },
            "R8's floor: 393 more measured cells than R7's 225,450, the same main stair"
        );
    }

    #[test]
    fn both_releases_share_one_file_size_and_the_missing_sentinel() {
        for floor in [&CONTROL_FLOOR, &RC09_FLOOR] {
            let bytes = floor_bytes(floor);
            assert_eq!(bytes.len(), 1_499_170);
            assert_eq!(floor_grid(floor).measured(), floor.street_cells);
            assert!(RawStreets::decode(&bytes[..bytes.len() - 2]).is_err());
            assert!(RawStreets::decode(&bytes[..bytes.len() - 1]).is_err());
            let mut longer = bytes.clone();
            longer.extend([0, 0]);
            assert!(RawStreets::decode(&longer).is_err());
        }
        let no_sentinel = vec![0; ROWS * COLUMNS * 2];
        let raw = RawStreets::decode(&no_sentinel).unwrap();
        for floor in [&CONTROL_FLOOR, &RC09_FLOOR] {
            assert!(raw.check_street_cells(floor).is_err());
        }
    }

    #[test]
    fn a_floor_takes_exactly_its_own_street_count() {
        for (floor, other) in [(&CONTROL_FLOOR, &RC09_FLOOR), (&RC09_FLOOR, &CONTROL_FLOOR)] {
            let ends = stair_ends(floor.stair_top_cm, floor.stair_foot_cm);
            floor_grid(floor).check_street_cells(floor).unwrap();
            for measured in [floor.street_cells - 1, floor.street_cells + 1] {
                let raw = RawStreets::decode(&grid_bytes(&ends, measured)).unwrap();
                let (field, message) =
                    field_and_message(raw.check_street_cells(floor).unwrap_err());
                assert_eq!(field, "heights.bin");
                assert!(
                    message.contains(&floor.street_cells.to_string()),
                    "{message}"
                );
            }
            assert!(floor_grid(floor).check_street_cells(other).is_err());
        }
    }

    #[test]
    fn a_floor_takes_exactly_its_own_stair_ends() {
        for (floor, other) in [(&CONTROL_FLOOR, &RC09_FLOOR), (&RC09_FLOOR, &CONTROL_FLOOR)] {
            let raw = floor_grid(floor);
            raw.check_stair_elevations(floor).unwrap();
            let (field, _) = field_and_message(raw.check_stair_elevations(other).unwrap_err());
            assert_eq!(field, "heights.bin");
            let swapped = stair_ends(floor.stair_foot_cm, floor.stair_top_cm);
            let raw = RawStreets::decode(&grid_bytes(&swapped, floor.street_cells)).unwrap();
            assert!(raw.check_stair_elevations(floor).is_err());
            for (top_cm, foot_cm) in [
                (floor.stair_top_cm + 1, floor.stair_foot_cm),
                (floor.stair_top_cm, floor.stair_foot_cm - 1),
            ] {
                let ends = stair_ends(top_cm, foot_cm);
                let raw = RawStreets::decode(&grid_bytes(&ends, floor.street_cells)).unwrap();
                assert!(raw.check_stair_elevations(floor).is_err());
            }
        }
    }

    #[test]
    fn a_missing_stair_end_is_refused_not_read_as_zero() {
        for floor in [&CONTROL_FLOOR, &RC09_FLOOR] {
            for only in [
                [([3, 146], floor.stair_top_cm)],
                [([3, 340], floor.stair_foot_cm)],
            ] {
                let raw = RawStreets::decode(&grid_bytes(&only, floor.street_cells)).unwrap();
                assert!(raw.check_stair_elevations(floor).is_err());
            }
        }
    }

    #[test]
    fn a_grid_that_mixes_one_floors_count_with_the_others_stair_is_refused_by_both() {
        for (counted, staired) in [(&RC09_FLOOR, &CONTROL_FLOOR), (&CONTROL_FLOOR, &RC09_FLOOR)] {
            let ends = stair_ends(staired.stair_top_cm, staired.stair_foot_cm);
            let raw = RawStreets::decode(&grid_bytes(&ends, counted.street_cells)).unwrap();
            raw.check_street_cells(counted).unwrap();
            assert!(raw.check_stair_elevations(counted).is_err());
            assert!(raw.check_street_cells(staired).is_err());
            raw.check_stair_elevations(staired).unwrap();
        }
    }

    #[test]
    fn a_release_pair_is_the_two_pinned_files_of_one_release() {
        with_two_releases(|releases| {
            assert_eq!(
                release_of(releases, TABLE_A, HEIGHTS_A).unwrap(),
                &CONTROL_FLOOR
            );
            assert_eq!(
                release_of(releases, TABLE_B, HEIGHTS_B).unwrap(),
                &RC09_FLOOR
            );
        });
    }

    #[test]
    fn a_release_pair_refuses_a_table_and_heights_of_different_releases() {
        with_two_releases(|releases| {
            for (table, heights) in [(TABLE_A, HEIGHTS_B), (TABLE_B, HEIGHTS_A)] {
                let error = release_of(releases, table, heights).unwrap_err();
                let (field, message) = field_and_message(error);
                assert_eq!(field, "heights.bin");
                assert!(message.contains("another release"), "{message}");
            }
        });
    }

    #[test]
    fn a_release_pair_refuses_unknown_corrupt_and_truncated_files() {
        with_two_releases(|releases| {
            let mut flipped_table = TABLE_A.to_vec();
            flipped_table[0] ^= 1;
            let mut flipped_heights = HEIGHTS_A.to_vec();
            flipped_heights[0] ^= 1;
            let mut longer_table = TABLE_A.to_vec();
            longer_table.push(b' ');
            let tables: [&[u8]; 4] = [
                &flipped_table,
                &TABLE_A[..TABLE_A.len() - 1],
                &longer_table,
                b"",
            ];
            for table in tables {
                let error = release_of(releases, table, HEIGHTS_A).unwrap_err();
                assert_eq!(field_and_message(error).0, "table_city.ron");
            }
            let heights_list: [&[u8]; 3] =
                [&flipped_heights, &HEIGHTS_A[..HEIGHTS_A.len() - 1], b""];
            for heights in heights_list {
                let error = release_of(releases, TABLE_A, heights).unwrap_err();
                let (field, message) = field_and_message(error);
                assert_eq!(field, "heights.bin");
                assert!(message.contains("no known release"), "{message}");
            }
            let error = release_of(&[], TABLE_A, HEIGHTS_A).unwrap_err();
            assert_eq!(field_and_message(error).0, "table_city.ron");
        });
    }

    #[test]
    fn a_release_pair_refuses_an_impostor_grid_with_the_right_shape() {
        with_two_releases(|releases| {
            for floor in [&CONTROL_FLOOR, &RC09_FLOOR] {
                let impostor = floor_bytes(floor);
                for table in [TABLE_A, TABLE_B] {
                    let error = release_of(releases, table, &impostor).unwrap_err();
                    assert_eq!(field_and_message(error).0, "heights.bin");
                }
            }
        });
    }

    #[test]
    fn the_live_loader_reads_the_installed_rc09_pair_and_the_control_stays_51e4bd78() {
        assert_eq!(RC09_PINS.table_pin, INSTALLED.table_pin);
        assert_eq!(RC09_PINS.heights_pin, INSTALLED.heights_pin);
        assert_eq!(RC09_PINS.floor, &RC09_FLOOR);
        assert_eq!(
            RC09_PINS.heights_pin,
            "9c9e82f7c53e113a714d51e49fbf792aacc246042755d293ee56c1644c67f6a6",
            "the heights of R8, never R7's 2f2b9d76, R5a's fb6d055c or R2's ff129580"
        );
        // The offline control names its own digests and does not follow INSTALLED.
        assert_eq!(
            CONTROL_PINS.table_pin,
            "f79384e7030f21ad33c2bd173670884a6243131e67075db5c406d3a9c7fe1af9"
        );
        assert_eq!(
            CONTROL_PINS.heights_pin,
            "7a070d3cde643b952b019ebf6a5fe81ab58dab6a22568ef517577db8ad4aedcc"
        );
        assert_eq!(CONTROL_PINS.floor, &CONTROL_FLOOR);
        assert_ne!(CONTROL_PINS.table_pin, INSTALLED.table_pin);
        assert_ne!(CONTROL_PINS.heights_pin, INSTALLED.heights_pin);
        for pin in [
            CONTROL_PINS.table_pin,
            CONTROL_PINS.heights_pin,
            RC09_PINS.table_pin,
            RC09_PINS.heights_pin,
        ] {
            assert_eq!(pin.len(), 64);
            assert!(pin.bytes().all(|byte| byte.is_ascii_hexdigit()));
        }
    }

    #[test]
    fn the_paired_parser_refuses_unknown_files_before_reading_them() {
        let unknown: [(&[u8], &[u8]); 3] = [
            (b"(revision: 1)", &[0, 0xff, 2, 0]),
            (b"", b""),
            (b"\xff\xfe", b"\xff\xfe"),
        ];
        for (table, heights) in unknown {
            let Err(error) = parse_paired_city(table, heights) else {
                panic!("accepted unknown files");
            };
            assert_eq!(field_and_message(error).0, "table_city.ron");
        }
    }

    fn private_dir(name: &str) -> PathBuf {
        env::args()
            .find_map(|arg| {
                arg.strip_prefix(format!("{name}=").as_str())
                    .map(PathBuf::from)
            })
            .unwrap_or_else(|| panic!("pass --skip {name}=<private folder>"))
    }

    fn private_pair(table_dir: &Path, heights_dir: &Path) -> (Vec<u8>, Vec<u8>) {
        (
            fs::read(table_dir.join("table_city.ron")).unwrap(),
            fs::read(heights_dir.join("heights.bin")).unwrap(),
        )
    }

    fn assert_floor_kept(city: &TableLayout, heights: &[u8], floor: &FloorProfile) {
        assert_eq!(city.places.len(), 11);
        assert_eq!(city.silhouettes.len(), 6);
        assert!(city.tally_plaque.is_some());
        assert!(!city.city_roofs.is_empty());
        assert_eq!(city.stair_segments, vec![[[3, 146], [3, 340]]]);
        let raw = RawStreets::decode(heights).unwrap();
        assert_eq!(raw.measured(), floor.street_cells);
        let mut stair_samples = 0;
        for south in 146..=340 {
            raw.require("stair", [3, south], [3, 0]).unwrap();
            stair_samples += 7;
        }
        assert_eq!(stair_samples, 1_365);
        for (south, cm) in [(146, floor.stair_top_cm), (340, floor.stair_foot_cm)] {
            assert_eq!(
                city.ground_height_m([3.0, south as f32]),
                city.root_height_m() + metres(cm)
            );
        }
    }

    // The queue forwards test arguments, including libtest's --skip value. No machine path
    // or private files belong in a checkout, and this test never writes to the given folders.
    // The live loader on the installed release folder, and its refusal of the control's files.
    #[test]
    #[ignore = "requires --skip rc09-dir=<release-2c4e6706-r8e1/city folder> and --skip city-dir=<51e4bd78 folder>"]
    fn private_installed_layout_loads_through_the_live_loader_and_the_control_does_not() {
        let rc09_dir = private_dir("rc09-dir");
        let (_, heights) = private_pair(&rc09_dir, &rc09_dir);
        let city = load_city_table(&rc09_dir).unwrap();
        assert_floor_kept(&city, &heights, &RC09_FLOOR);
        let error = load_city_table(&private_dir("city-dir")).unwrap_err();
        assert!(error.to_string().contains("SHA-256 mismatch"), "{error}");
    }

    #[test]
    #[ignore = "requires --skip city-dir=<51e4bd78 folder>, --skip rc09-table-dir=<folder> and --skip rc09-heights-dir=<folder>"]
    fn private_city_pairs_parse_under_their_own_floor_and_refuse_every_other() {
        let control_dir = private_dir("city-dir");
        let control = private_pair(&control_dir, &control_dir);
        let rc09 = private_pair(
            &private_dir("rc09-table-dir"),
            &private_dir("rc09-heights-dir"),
        );
        for ((table, heights), floor) in [(&control, &CONTROL_FLOOR), (&rc09, &RC09_FLOOR)] {
            let city = parse_paired_city(table, heights).unwrap();
            assert_floor_kept(&city, heights, floor);
        }

        let text = |bytes: &[u8]| String::from_utf8(bytes.to_vec()).unwrap();
        parse_city_table(&text(&control.0), &control.1).unwrap();
        for table in [&control.0, &rc09.0] {
            assert!(parse_city_table(&text(table), &rc09.1).is_err());
        }

        for (table, heights) in [(&control.0, &rc09.1), (&rc09.0, &control.1)] {
            assert!(parse_paired_city(table, heights).is_err());
        }
        for (table, heights) in [&control, &rc09] {
            assert!(parse_paired_city(table, &heights[..heights.len() - 2]).is_err());
            assert!(parse_paired_city(&table[..table.len() - 1], heights).is_err());
            let mut longer = heights.clone();
            longer.extend([0, 0]);
            assert!(parse_paired_city(table, &longer).is_err());
            let mut flipped = table.clone();
            flipped[0] ^= 1;
            assert!(parse_paired_city(&flipped, heights).is_err());
        }
    }
}
