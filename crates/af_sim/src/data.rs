//! RON data shared by the app and the pure simulation.

use std::{collections::BTreeSet, fmt, fs, path::Path};

use serde::{Deserialize, de::DeserializeOwned};

use crate::{CELL_LEN, Faction, IslandKind, LEN_PER_M, Lp, Seat, UnitTypeId, hash::fnv1a};

const FILES: [&str; 4] = [
    "balance.ron",
    "units.ron",
    "buildings.ron",
    "maps/cinder_strait.ron",
];

#[derive(Debug)]
pub struct GameData {
    pub balance: Balance,
    pub units: Vec<UnitDef>,
    pub buildings: Vec<BuildingDef>,
    pub map: MapData,
    source_hash: u64,
}

impl GameData {
    pub fn builtin() -> GameData {
        Self::parse([
            include_str!("../../../data/balance.ron"),
            include_str!("../../../data/units.ron"),
            include_str!("../../../data/buildings.ron"),
            include_str!("../../../data/maps/cinder_strait.ron"),
        ])
        .unwrap_or_else(|error| panic!("{error}"))
    }

    pub fn from_dir(dir: &Path) -> Result<GameData, DataError> {
        let [balance, units, buildings, map] = FILES;
        let read = |file| {
            fs::read_to_string(dir.join(file))
                .map_err(|error| DataError::new(file, error.to_string()))
        };
        Self::parse([
            &read(balance)?,
            &read(units)?,
            &read(buildings)?,
            &read(map)?,
        ])
    }

    pub fn hash(&self) -> u64 {
        self.source_hash
    }

    pub fn unit(&self, id: UnitTypeId) -> &UnitDef {
        &self.units[usize::from(id.0)]
    }

    pub fn unit_named(&self, name: &str) -> Option<UnitTypeId> {
        let index = self.units.iter().position(|unit| unit.name == name)?;
        u8::try_from(index).ok().map(UnitTypeId)
    }

    fn parse(texts: [&str; 4]) -> Result<Self, DataError> {
        let [balance_file, units_file, buildings_file, map_file] = FILES;
        let [balance, units, buildings, map] = texts;
        let data = Self {
            balance: parse_ron(balance_file, balance)?,
            units: parse_ron(units_file, units)?,
            buildings: parse_ron(buildings_file, buildings)?,
            map: parse_ron(map_file, map)?,
            source_hash: fnv1a(texts.concat().as_bytes()),
        };
        validate_balance(balance_file, &data.balance)?;
        validate_units(units_file, &data.units)?;
        validate_map(map_file, &data.map)?;
        Ok(data)
    }
}

#[derive(Debug)]
pub struct DataError {
    pub file: String,
    pub message: String,
}

impl DataError {
    fn new(file: &str, message: String) -> Self {
        Self {
            file: file.to_owned(),
            message,
        }
    }
}

impl fmt::Display for DataError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.file, self.message)
    }
}

impl std::error::Error for DataError {}

#[derive(Debug, Deserialize)]
pub struct Balance {
    #[serde(rename = "match")]
    pub match_rules: MatchRules,
}

#[derive(Debug, Deserialize)]
pub struct MatchRules {
    pub hard_stop_s: u32,
    pub start_aether: i32,
    pub standing_per_anchor: i32,
    pub input_delay_ticks: u32,
    pub hash_every_ticks: u32,
}

#[derive(Debug, Deserialize)]
pub struct MapData {
    pub name: String,
    pub islands: Vec<IslandData>,
}

#[derive(Debug, Deserialize)]
pub struct IslandData {
    pub name: String,
    pub kind: IslandKind,
    pub home_of: Option<Seat>,
    pub faction: Option<Faction>,
    pub centre_m: (i32, i32),
    pub size_m: (i32, i32),
    pub deck_m: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum Role {
    Line,
    Raider,
    Support,
    Ranged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum DamageType {
    Kinetic,
    Energy,
    Explosive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum ArmourType {
    Infantry,
    Structure,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum BuildingKind {
    CommandCore,
    Refinery,
    Barracks,
    Armory,
    Wall,
}

#[derive(Debug, Deserialize)]
pub struct UnitDef {
    pub name: String,
    pub faction: Faction,
    pub tier: u8,
    pub role: Role,
    pub cost: i32,
    pub soldiers: u8,
    pub soldier_hp: i32,
    pub armour: i32,
    pub speed_mps: i32,
    pub sight_m: i32,
    pub build_s: u32,
    pub weapon: WeaponDef,
    pub flood_immune: bool,
    pub capture_s: u32,
    pub cut_s: u32,
    pub bridge_terms: Option<BridgeTerms>,
}

#[derive(Debug, Deserialize)]
pub struct WeaponDef {
    pub name: String,
    pub damage: i32,
    pub kind: DamageType,
    pub fire_rate_pm: i32,
    pub range_m: i32,
    pub min_range_m: i32,
    pub suppression: i32,
    pub set_s: u32,
}

#[derive(Debug, Deserialize)]
pub struct BridgeTerms {
    pub cost: i32,
    pub build_s: u32,
}

#[derive(Debug, Deserialize)]
pub struct BuildingDef {
    pub kind: BuildingKind,
    pub cost: i32,
    pub lp: Lp,
    pub hp: i32,
    pub size_m: (i32, i32),
    pub build_s: u32,
    pub armour: ArmourType,
}

fn parse_ron<T: DeserializeOwned>(file: &str, text: &str) -> Result<T, DataError> {
    ron::from_str(text).map_err(|error| DataError::new(file, error.to_string()))
}

fn validate_balance(file: &str, balance: &Balance) -> Result<(), DataError> {
    let rules = &balance.match_rules;
    for (key, value) in [
        ("hash_every_ticks", rules.hash_every_ticks),
        ("hard_stop_s", rules.hard_stop_s),
    ] {
        if value == 0 {
            return Err(DataError::new(file, format!("{key} must be positive")));
        }
    }
    Ok(())
}

fn validate_units(file: &str, units: &[UnitDef]) -> Result<(), DataError> {
    let mut names = BTreeSet::new();
    for (index, unit) in units.iter().enumerate() {
        let error = |message| DataError::new(file, format!("{:?}: {message}", unit.name));
        if index > usize::from(u8::MAX) {
            return Err(error("units exceed the UnitTypeId range"));
        }
        if !names.insert(&unit.name) {
            return Err(error("name must be unique"));
        }
        for (key, value) in [
            ("soldiers", i32::from(unit.soldiers)),
            ("soldier_hp", unit.soldier_hp),
            ("speed_mps", unit.speed_mps),
        ] {
            if value <= 0 {
                return Err(DataError::new(
                    file,
                    format!("{:?}: {key} must be positive", unit.name),
                ));
            }
        }
    }
    Ok(())
}

fn validate_map(file: &str, map: &MapData) -> Result<(), DataError> {
    const CELL_M: i64 = CELL_LEN / LEN_PER_M;
    let mut names = BTreeSet::new();
    let mut flagships = [false; 2];
    for (index, island) in map.islands.iter().enumerate() {
        let error = |message| DataError::new(file, format!("{:?}: {message}", island.name));
        if index > usize::from(u8::MAX) / 2 {
            return Err(error("islands exceed the SectionId range"));
        }
        if !names.insert(&island.name) {
            return Err(error("name must be unique"));
        }
        for dim in [island.size_m.0, island.size_m.1].map(i64::from) {
            if dim <= 0 || dim % CELL_M != 0 {
                return Err(error("size_m entries must be positive multiples of 2"));
            }
            if u16::try_from(dim / CELL_M).is_err() {
                return Err(error("size_m entries exceed the grid's cell count range"));
            }
        }
        if island.kind == IslandKind::Flagship {
            let seat = island
                .home_of
                .ok_or_else(|| error("flagship home_of must name a seat"))?;
            if island.faction.is_none() {
                return Err(error("flagship faction must be set"));
            }
            if flagships[seat.index()] {
                return Err(error("home_of must name a seat with no other flagship"));
            }
            flagships[seat.index()] = true;
        } else {
            if island.home_of.is_some() {
                return Err(error("home_of is reserved for flagships"));
            }
            if island.faction.is_some() {
                return Err(error("faction is reserved for flagships"));
            }
        }
    }
    for seat in [Seat::West, Seat::East] {
        if !flagships[seat.index()] {
            return Err(DataError::new(
                file,
                format!("{:?}: no flagship with home_of set to {seat:?}", map.name),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn data_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
    }

    struct DataCopy(PathBuf);

    impl DataCopy {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let dir = loop {
                let serial = NEXT.fetch_add(1, Ordering::Relaxed);
                let path = std::env::temp_dir()
                    .join(format!("af_sim-data-{}-{serial}", std::process::id()));
                match fs::create_dir(&path) {
                    Ok(()) => break Self(path),
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(error) => panic!("{}: {error}", path.display()),
                }
            };
            fs::create_dir(dir.0.join("maps")).unwrap();
            for file in [
                "balance.ron",
                "units.ron",
                "buildings.ron",
                "maps/cinder_strait.ron",
            ] {
                fs::copy(data_dir().join(file), dir.0.join(file)).unwrap();
            }
            dir
        }

        fn change(&self, file: &str, change: impl FnOnce(String) -> String) {
            let path = self.0.join(file);
            let text = fs::read_to_string(&path).unwrap();
            let changed = change(text.clone());
            assert_ne!(text, changed, "{file}");
            fs::write(path, changed).unwrap();
        }

        fn error(&self, file: &str, message: &str) -> DataError {
            let error = GameData::from_dir(&self.0).expect_err("broken data loaded");
            assert_eq!(error.file, file);
            assert!(error.message.contains(message), "{error}");
            error
        }
    }

    impl Drop for DataCopy {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_builtin_data_loads() {
        let data = GameData::builtin();
        assert_eq!(
            (
                data.units.len(),
                data.buildings.len(),
                data.map.islands.len()
            ),
            (8, 0, 7)
        );
        assert_eq!(data.balance.match_rules.input_delay_ticks, 1);
        assert_eq!(data.balance.match_rules.hash_every_ticks, 40);
    }

    #[test]
    fn the_unit_rows_are_the_first_build_lines() {
        let expected = [
            ("Bulwark Squad", 130, 700, 4, 40, 45),
            ("Breacher Squad", 125, 650, 4, 35, 25),
            ("Shieldline Engineers", 110, 500, 4, 40, 40),
            ("Siege Mortar Team", 135, 600, 3, 90, 90),
            ("Tideline Skirmishers", 110, 550, 6, 45, 45),
            ("Salvage Crew", 100, 500, 5, 40, 35),
            ("Undertow Divers", 115, 450, 4, 35, 10),
            ("Stormlance Team", 105, 500, 4, 60, 60),
        ];
        let data = GameData::builtin();
        assert_eq!(data.units.len(), expected.len());
        for (unit, expected) in data.units.iter().zip(expected) {
            assert_eq!(
                (
                    unit.name.as_str(),
                    unit.cost,
                    i32::from(unit.soldiers) * unit.soldier_hp,
                    unit.speed_mps,
                    unit.sight_m,
                    unit.weapon.range_m
                ),
                expected,
            );
            assert_eq!(unit.soldiers, 5);
            assert_eq!(unit.flood_immune, unit.faction == Faction::Tidewardens);
        }
        assert_eq!(data.unit(UnitTypeId(6)).tier, 1);
        assert_eq!(data.unit_named("Bulwark Squad"), Some(UnitTypeId(0)));
        assert_eq!(data.unit_named("Line Rifle Squad"), None);
    }

    #[test]
    fn the_unit_weapon_and_special_action_values_match_the_roster() {
        // Damage, fire rate, suppression, setup, capture, cut, bridge terms.
        let expected = [
            (10, 900, 8, 1, 20, 4, None),
            (16, 500, 9, 1, 20, 4, None),
            (8, 1_000, 5, 1, 20, 4, Some((20, 5))),
            (30, 200, 5, 2, 20, 4, None),
            (8, 1_000, 5, 1, 20, 4, None),
            (6, 1_000, 4, 1, 10, 4, None),
            (14, 600, 5, 1, 20, 2, None),
            (20, 300, 3, 2, 20, 4, None),
        ];
        let data = GameData::builtin();
        assert_eq!(data.units.len(), expected.len());
        for (unit, expected) in data.units.iter().zip(expected) {
            let weapon = &unit.weapon;
            let bridge_terms = unit
                .bridge_terms
                .as_ref()
                .map(|terms| (terms.cost, terms.build_s));
            assert_eq!(
                (
                    weapon.damage,
                    weapon.fire_rate_pm,
                    weapon.suppression,
                    weapon.set_s,
                    unit.capture_s,
                    unit.cut_s,
                    bridge_terms
                ),
                expected,
                "{}",
                unit.name,
            );
        }
    }

    #[test]
    fn the_lane_is_laid_out_as_12_3_says() {
        let data = GameData::builtin();
        let islands = &data.map.islands;
        let lane = &islands[..6];
        let edges: Vec<_> = lane
            .iter()
            .map(|island| {
                let x = island.centre_m.0;
                let half = island.size_m.0 / 2;
                (x - half, x + half)
            })
            .collect();

        assert_eq!(
            edges,
            [
                (-730, -470),
                (-366, -216),
                (-112, -52),
                (52, 112),
                (216, 366),
                (470, 730)
            ]
        );
        for (pair, step) in lane.windows(2).zip([40, 40, 0, 40, 20]) {
            assert_eq!((pair[0].deck_m - pair[1].deck_m).abs(), step);
        }
        assert!(edges.windows(2).all(|pair| pair[1].0 - pair[0].1 == 104));

        let sink = &islands[6];
        let half = sink.size_m.1 / 2;
        assert_eq!((sink.centre_m.1 - half, sink.centre_m.1 + half), (130, 280));
        for spire in &lane[2..4] {
            assert_eq!(spire.centre_m.1 + spire.size_m.1 / 2, 30);
        }
        assert_eq!(lane[5].centre_m.0 - lane[0].centre_m.0, 1_200);

        for (west, east) in lane.iter().zip(lane.iter().rev()).chain([(sink, sink)]) {
            assert_eq!((west.kind, west.size_m), (east.kind, east.size_m));
            assert_eq!(
                (west.centre_m.0, west.centre_m.1),
                (-east.centre_m.0, east.centre_m.1)
            );
        }
    }

    #[test]
    fn the_data_hash_follows_the_file_texts() {
        let hash = GameData::builtin().hash();
        assert_eq!(GameData::builtin().hash(), hash);
        let copy = DataCopy::new();
        copy.change("balance.ron", |text| text.replacen("2100", "2101", 1));
        assert_ne!(GameData::from_dir(&copy.0).unwrap().hash(), hash);
    }

    #[test]
    fn from_dir_reads_the_same_data_as_builtin() {
        assert_eq!(
            GameData::from_dir(&data_dir()).unwrap().hash(),
            GameData::builtin().hash()
        );
    }

    #[test]
    fn a_broken_file_names_the_file_and_the_field() {
        let file = "units.ron";
        let copy = DataCopy::new();
        copy.change(file, |text| {
            text.split_once("soldier_hp: ").unwrap().0.to_owned() + "soldier_hp: "
        });
        let error = copy.error(file, "4:");
        assert!(error.message.contains("Unexpected end of RON"), "{error}");

        for (file, before, after, expected) in [
            (
                "balance.ron",
                "hash_every_ticks: 40",
                "hash_every_ticks: 0",
                "hash_every_ticks must be positive",
            ),
            (
                "balance.ron",
                "hard_stop_s: 2100",
                "hard_stop_s: 0",
                "hard_stop_s must be positive",
            ),
            (
                "units.ron",
                "faction: Ironcrown",
                "faction: Skyreach",
                "Skyreach",
            ),
            (
                "units.ron",
                "Breacher Squad",
                "Bulwark Squad",
                "Bulwark Squad",
            ),
            ("units.ron", "speed_mps: 4", "speed_mps: 0", "speed_mps"),
            ("units.ron", "soldiers: 5", "soldiers: 0", "soldiers"),
            (
                "units.ron",
                "soldier_hp: 140",
                "soldier_hp: 0",
                "soldier_hp",
            ),
            (
                "maps/cinder_strait.ron",
                "size_m: (260, 260)",
                "size_m: (261, 260)",
                "size_m",
            ),
            (
                "maps/cinder_strait.ron",
                "home_of: Some(West)",
                "home_of: None",
                "home_of",
            ),
            (
                "maps/cinder_strait.ron",
                "home_of: None",
                "home_of: Some(West)",
                "home_of",
            ),
            (
                "maps/cinder_strait.ron",
                "home_of: Some(East)",
                "home_of: Some(West)",
                "home_of",
            ),
            (
                "maps/cinder_strait.ron",
                "faction: Some(Ironcrown)",
                "faction: None",
                "faction",
            ),
            ("maps/cinder_strait.ron", "Bellwether", "Stillhold", "name"),
        ] {
            let copy = DataCopy::new();
            copy.change(file, |text| text.replacen(before, after, 1));
            copy.error(file, expected);
        }

        let copy = DataCopy::new();
        fs::remove_file(copy.0.join("balance.ron")).unwrap();
        copy.error("balance.ron", "");
    }
}
