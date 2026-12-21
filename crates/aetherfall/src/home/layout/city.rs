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
/// pins the placement and register on the exact bytes it parses.
pub(in crate::home) fn load_city_table(layout: &Path) -> io::Result<TableLayout> {
    let (table, heights) = INSTALLED.read_layout(layout)?;
    let text = std::str::from_utf8(&table).map_err(io::Error::other)?;
    parse_city_table(text, &heights).map_err(|error| io::Error::other(error.to_string()))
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
    if format!("{:x}", Sha256::digest(&bytes)) != digest {
        return Err(io::Error::other(format!(
            "{}: SHA-256 mismatch",
            path.display()
        )));
    }
    Ok(bytes)
}

const NORTH_WEST: [i32; 2] = [-492, -380];
const COLUMNS: usize = 985;
const ROWS: usize = 761;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct City {
    table: TableLayout,
    plaque: PlaceBox,
    roofs: Vec<Roof>,
}

/// Read the private layout and the matching headerless, little-endian centimetre grid.
/// Check street coverage before StreetGrid fills every hole with a neighbour's height.
pub fn parse_city_table(text: &str, heights: &[u8]) -> Result<TableLayout, TableLayoutError> {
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
    raw.validate(&table)?;
    table.street_grid = Some(
        StreetGrid::new(NORTH_WEST, COLUMNS, &raw.0)
            .map_err(|error| table_error("heights.bin", error.to_string()))?,
    );
    Ok(table)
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
                (cm != i16::MIN).then_some(f32::from(cm) / 100.0)
            })
            .collect();
        if cells.iter().flatten().count() != 171_795 {
            return Err(table_error("heights.bin", "expected 171795 street cells"));
        }
        Ok(Self(cells))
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

    fn validate(&self, table: &TableLayout) -> Result<(), TableLayoutError> {
        if table.stair_width_m != 6 || table.stair_segments != [[[3, 146], [3, 340]]] {
            return Err(table_error("stair_segments", "expected the 6 m main stair"));
        }
        for z in 146..=340 {
            self.require("stair_segments", [3, z], [3, 0])?;
        }
        if self.height([3, 146]) != Some(8.94) || self.height([3, 340]) != Some(0.47) {
            return Err(table_error("heights.bin", "wrong main stair elevations"));
        }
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
