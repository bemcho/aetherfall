//! RON data shared by the app and the pure simulation.

use std::{collections::BTreeSet, fmt, fs, path::Path};

use serde::{Deserialize, de::DeserializeOwned};

use crate::{
    CELL_LEN, Cell, CellRect, Faction, IslandKind, LEN_PER_M, Layer, Lp, MilliHp, PerMille, Pos2,
    Seat, TICK_HZ, Tick, UnitTypeId, decimetres,
    grid::{Grid, snap_inside},
    hash::fnv1a,
    hp_per_tick, seconds,
};

const BALANCE_FILE: &str = "balance.ron";
pub(crate) const MAP_FILE: &str = "maps/cinder_strait.ron";
const FILES: [&str; 4] = [BALANCE_FILE, "units.ron", "buildings.ron", MAP_FILE];
const CELL_M: i64 = CELL_LEN / LEN_PER_M;

/// The fall rule starts a countdown when both pillars of a section are down (Req 44), so the
/// map must give every section that many.
pub const PILLARS_PER_SECTION: usize = 2;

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

    /// The loader guarantees one row per kind, in `BuildingKind` order.
    pub fn building(&self, kind: BuildingKind) -> &BuildingDef {
        &self.buildings[kind as usize]
    }

    pub fn unit_named(&self, name: &str) -> Option<UnitTypeId> {
        let index = self.units.iter().position(|unit| unit.name == name)?;
        u8::try_from(index).ok().map(UnitTypeId)
    }

    fn parse(texts: [&str; 4]) -> Result<Self, DataError> {
        let [_, units_file, buildings_file, _] = FILES;
        let [balance, units, buildings, map] = texts;
        let data = Self {
            balance: parse_balance(balance)?,
            units: parse_ron(units_file, units)?,
            buildings: parse_ron(buildings_file, buildings)?,
            map: parse_map(map)?,
            source_hash: fnv1a(texts.concat().as_bytes()),
        };
        validate_units(units_file, &data.units, &data.balance)?;
        validate_buildings(buildings_file, &data.buildings)?;
        Ok(data)
    }
}

#[derive(Debug)]
pub struct DataError {
    pub file: String,
    pub message: String,
}

impl DataError {
    pub(crate) fn new(file: &str, message: String) -> Self {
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
    pub tide: TideRules,
    pub caps: CapRules,
    pub fall: FallRules,
    pub bridge: BridgeRules,
    pub combat: CombatRules,
    pub suppression: SuppressionRules,
    pub vision: VisionRules,
}

#[derive(Debug, Deserialize, Hash)]
pub struct CombatRules {
    pub accumulator_full: i32,
    pub retarget_every_ticks: u32,
    pub cover_reach_m: i32,
    pub min_damage_hp: i32,
    pub type_pm: ByDamage<ByArmour>,
    pub low_cover_pm: ByDamage<PerMille>,
    pub high_cover_pm: ByDamage<PerMille>,
}
#[derive(Debug, Deserialize, Hash)]
pub struct ByDamage<T> {
    pub kinetic: T,
    pub energy: T,
    pub explosive: T,
}
impl<T> ByDamage<T> {
    pub fn get(&self, kind: DamageType) -> &T {
        match kind {
            DamageType::Kinetic => &self.kinetic,
            DamageType::Energy => &self.energy,
            DamageType::Explosive => &self.explosive,
        }
    }
}
#[derive(Debug, Deserialize, Hash)]
pub struct ByArmour {
    pub infantry: PerMille,
    pub structure: PerMille,
}
impl ByArmour {
    pub fn get(&self, armour: ArmourType) -> PerMille {
        match armour {
            ArmourType::Infantry => self.infantry,
            ArmourType::Structure => self.structure,
        }
    }
}
#[derive(Debug, Deserialize, Hash)]
pub struct SuppressionRules {
    pub pinned_at: i32,
    pub max: i32,
    pub decay_per_s: i32,
    pub decay_after_s: u32,
    pub pinned_fire_pm: PerMille,
    pub pinned_speed_pm: PerMille,
}
#[derive(Debug, Deserialize, Hash)]
pub struct VisionRules {
    pub every_ticks: u32,
    pub structure_sight_m: i32,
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
pub struct TideRules {
    pub trough_hold_s: u32,
    pub rise_s: u32,
    pub peak_hold_s: u32,
    pub fall_s: u32,
    pub trough_m: i32,
    pub peak_m: i32,
    pub rate_dm_per_s: i32,
    pub flood_hp_per_s: i32,
    pub swallow_ticks: u32,
    pub seal_before_s: u32,
    pub seal_after_s: u32,
    pub peak_notice_s: u32,
    pub deck_band_from_m: i32,
}

impl TideRules {
    pub fn cycle_ticks(&self) -> Tick {
        seconds(self.trough_hold_s + self.rise_s + self.peak_hold_s + self.fall_s)
    }
}

#[derive(Debug, Deserialize)]
pub struct CapRules {
    pub hp_per_s: i32,
    pub pool_s: u32,
}

impl CapRules {
    pub fn per_tick(&self) -> MilliHp {
        hp_per_tick(i64::from(self.hp_per_s))
    }

    pub fn pool(&self) -> MilliHp {
        self.per_tick() * i64::from(seconds(self.pool_s))
    }
}

#[derive(Debug, Deserialize)]
pub struct FallRules {
    pub countdown_s: u32,
    pub gravity_per_tick: i32,
    pub terminal_per_tick: i32,
    pub pay_share_pm: i32,
    pub pay_cap: i32,
    pub lean_mdeg: i32,
    pub underside_drop_m: i32,
    pub share_lp_per_anchor: i32,
}

#[derive(Debug, Deserialize)]
pub struct BridgeRules {
    pub cost: i32,
    pub hp: i32,
    pub build_s: u32,
    pub head_lp: Lp,
    pub max_span_m: i32,
    pub max_rise_m: i32,
    pub placer_reach_m: i32,
    pub cut_reach_m: i32,
    pub cut_block_m: i32,
    pub head_size_m: i32,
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
    pub command_core_dm: Option<(i32, i32)>,
    pub anchors: Vec<AnchorData>,
    pub pillars: Vec<PillarData>,
    pub veins: Vec<PointData>,
    pub sockets: Vec<PointData>,
    pub lips: Vec<PointData>,
    pub outcrops: Vec<OutcropData>,
}

/// A Pylon on the deck with its Gravity Core directly below it.
#[derive(Debug, Deserialize)]
pub struct AnchorData {
    pub at_dm: (i32, i32),
    pub lp: Lp,
    pub pylon_hp: i32,
    pub core_hp: i32,
}

#[derive(Debug, Deserialize)]
pub struct PillarData {
    pub at_dm: (i32, i32),
    pub hp: i32,
    pub targetable: bool,
}

#[derive(Debug, Deserialize)]
pub struct PointData {
    pub at_dm: (i32, i32),
}

#[derive(Debug, Deserialize)]
pub struct OutcropData {
    pub centre_dm: (i32, i32),
    pub size_cells: (u16, u16),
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

/// The declaration order is the row order of `buildings.ron`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum BuildingKind {
    CommandCore,
    Refinery,
    Barracks,
    Armory,
    Wall,
}

const BUILDING_KINDS: [BuildingKind; 5] = [
    BuildingKind::CommandCore,
    BuildingKind::Refinery,
    BuildingKind::Barracks,
    BuildingKind::Armory,
    BuildingKind::Wall,
];

#[derive(Debug, Clone, Deserialize)]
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

#[derive(Debug, Clone, Deserialize)]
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

#[derive(Debug, Clone, Deserialize)]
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

/// Parses and validates `balance.ron`.
pub fn parse_balance(text: &str) -> Result<Balance, DataError> {
    let balance: Balance = parse_ron(BALANCE_FILE, text)?;
    validate_balance(BALANCE_FILE, &balance)?;
    Ok(balance)
}

fn valid_radius(radius_m: i32) -> bool {
    (0..=i64::MAX.isqrt() / LEN_PER_M).contains(&i64::from(radius_m))
}

fn validate_balance(file: &str, balance: &Balance) -> Result<(), DataError> {
    let rules = &balance.match_rules;
    for (key, value) in [
        ("hash_every_ticks", rules.hash_every_ticks),
        ("hard_stop_s", rules.hard_stop_s),
        (
            "combat.retarget_every_ticks",
            balance.combat.retarget_every_ticks,
        ),
        ("vision.every_ticks", balance.vision.every_ticks),
    ] {
        if value == 0 {
            return Err(DataError::new(file, format!("{key} must be positive")));
        }
    }
    if balance.combat.accumulator_full <= 0 {
        return Err(DataError::new(
            file,
            "combat.accumulator_full must be positive".to_owned(),
        ));
    }
    if !valid_radius(balance.combat.cover_reach_m) {
        return Err(DataError::new(
            file,
            "combat.cover_reach_m must be a nonnegative, squareable distance".to_owned(),
        ));
    }
    validate_tide(file, &balance.tide)?;
    validate_caps(file, &balance.caps)?;
    validate_fall(file, &balance.fall)
}

/// The cap drains at a positive rate, and a full pool is a whole number of milli-HP in `i64`.
fn validate_caps(file: &str, caps: &CapRules) -> Result<(), DataError> {
    let error = |message: &str| DataError::new(file, format!("caps: {message}"));
    if caps.hp_per_s <= 0 {
        return Err(error("hp_per_s must be positive"));
    }
    let pool_ticks = caps.pool_s.checked_mul(TICK_HZ);
    if caps.pool_s == 0
        || pool_ticks.is_none_or(|ticks| caps.per_tick().checked_mul(i64::from(ticks)).is_none())
    {
        return Err(error(
            "pool_s must be positive and give a pool that fits in i64",
        ));
    }
    Ok(())
}

/// A countdown is at least one tick and fits a section's `u16` tick counter; a fall has positive
/// gravity and terminal speed.
fn validate_fall(file: &str, fall: &FallRules) -> Result<(), DataError> {
    let error = |message: &str| DataError::new(file, format!("fall: {message}"));
    let countdown_ticks = u64::from(fall.countdown_s) * u64::from(TICK_HZ);
    if countdown_ticks == 0 || u16::try_from(countdown_ticks).is_err() {
        return Err(error("countdown_s must be positive and at most 3276"));
    }
    for (key, value) in [
        ("gravity_per_tick", fall.gravity_per_tick),
        ("terminal_per_tick", fall.terminal_per_tick),
    ] {
        if value <= 0 {
            return Err(error(&format!("{key} must be positive")));
        }
    }
    Ok(())
}

/// The surface must reach `peak_m` from `trough_m` over the rise, and return over the fall.
fn validate_tide(file: &str, tide: &TideRules) -> Result<(), DataError> {
    let error = |message| DataError::new(file, format!("tide: {message}"));
    let span_dm = (i64::from(tide.peak_m) - i64::from(tide.trough_m)) * 10;
    if span_dm < 0 {
        return Err(error("peak_m must be at least trough_m"));
    }
    let rate = i64::from(tide.rate_dm_per_s);
    if rate <= 0 {
        return Err(error("rate_dm_per_s must be positive"));
    }
    if tide.flood_hp_per_s < 0 {
        return Err(error("flood_hp_per_s must not be negative"));
    }
    if tide.swallow_ticks == 0 {
        return Err(error("swallow_ticks must be positive"));
    }
    let cycle_s: u64 = [
        tide.trough_hold_s,
        tide.rise_s,
        tide.peak_hold_s,
        tide.fall_s,
    ]
    .into_iter()
    .map(u64::from)
    .sum();
    let cycle_ticks = cycle_s * u64::from(TICK_HZ);
    if cycle_ticks == 0 || Tick::try_from(cycle_ticks).is_err() {
        return Err(error(
            "trough_hold_s + rise_s + peak_hold_s + fall_s must give a nonzero cycle that fits in Tick",
        ));
    }
    for (key, duration_s) in [("rise_s", tide.rise_s), ("fall_s", tide.fall_s)] {
        if rate * i64::from(duration_s) != span_dm {
            return Err(DataError::new(
                file,
                format!("tide: trough_m + rate_dm_per_s * {key} must equal peak_m"),
            ));
        }
    }
    Ok(())
}

fn validate_units(file: &str, units: &[UnitDef], balance: &Balance) -> Result<(), DataError> {
    let mut names = BTreeSet::new();
    for (index, unit) in units.iter().enumerate() {
        let error = |message| DataError::new(file, format!("{:?}: {message}", unit.name));
        if index > usize::from(u8::MAX) {
            return Err(error("units exceed the UnitTypeId range"));
        }
        if unit.weapon.set_s == 0 {
            return Err(error("set_s must be positive"));
        }
        if !valid_radius(unit.sight_m) {
            return Err(error("sight_m must be a nonnegative, squareable distance"));
        }
        if !valid_radius(unit.weapon.range_m) {
            return Err(error("range_m must be a nonnegative, squareable distance"));
        }
        if unit.weapon.min_range_m < 0 || unit.weapon.range_m < unit.weapon.min_range_m {
            return Err(error("range_m must reach a nonnegative min_range_m"));
        }
        if !names.insert(&unit.name) {
            return Err(error("name must be unique"));
        }
        for (key, value) in [
            ("soldiers", i32::from(unit.soldiers)),
            ("soldier_hp", unit.soldier_hp),
            ("speed_mps", unit.speed_mps),
            ("fire_rate_pm", unit.weapon.fire_rate_pm),
        ] {
            if value <= 0 {
                return Err(DataError::new(
                    file,
                    format!("{:?}: {key} must be positive", unit.name),
                ));
            }
        }
        let full = i64::from(balance.combat.accumulator_full);
        if i64::from(unit.weapon.fire_rate_pm) > full {
            return Err(error(
                "fire_rate_pm must not exceed combat.accumulator_full",
            ));
        }
        let pinned_rate = i64::from(unit.weapon.fire_rate_pm)
            * i64::from(balance.suppression.pinned_fire_pm)
            / 1_000;
        if !(0..=full).contains(&pinned_rate) {
            return Err(error(
                "pinned fire rate must be between zero and combat.accumulator_full",
            ));
        }
    }
    Ok(())
}

fn validate_buildings(file: &str, buildings: &[BuildingDef]) -> Result<(), DataError> {
    for (index, kind) in BUILDING_KINDS.iter().enumerate() {
        let error =
            |message: String| DataError::new(file, format!("buildings[{index}]: {message}"));
        let row = match buildings.get(index) {
            Some(row) if row.kind == *kind => row,
            Some(row) => return Err(error(format!("expected {kind:?}, found {:?}", row.kind))),
            None => return Err(error(format!("missing the {kind:?} row"))),
        };
        for dim in [row.size_m.0, row.size_m.1].map(i64::from) {
            if dim <= 0 || dim % CELL_M != 0 || u16::try_from(dim / CELL_M).is_err() {
                return Err(error(format!(
                    "{kind:?} size_m entries must be positive multiples of {CELL_M} m that fit in a u16 cell count"
                )));
            }
        }
    }
    if buildings.len() > BUILDING_KINDS.len() {
        let message = format!("buildings[{}]: unexpected extra row", BUILDING_KINDS.len());
        return Err(DataError::new(file, message));
    }
    Ok(())
}

/// Parses and validates `maps/cinder_strait.ron`.
pub fn parse_map(text: &str) -> Result<MapData, DataError> {
    let map: MapData = parse_ron(MAP_FILE, text)?;
    validate_map(MAP_FILE, &map)?;
    Ok(map)
}

fn validate_map(file: &str, map: &MapData) -> Result<(), DataError> {
    const ITEM_CAPACITY: usize = u8::MAX as usize + 1;
    let mut names = BTreeSet::new();
    let mut flagships = [false; 2];
    let mut item_counts = [0; 6];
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
            if island.command_core_dm.is_none() {
                return Err(error("flagship command_core_dm must be set"));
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
            if island.command_core_dm.is_some() {
                return Err(error("command_core_dm is reserved for flagships"));
            }
        }
        let lists = [
            ("anchors", island.anchors.len()),
            ("pillars", island.pillars.len()),
            ("veins", island.veins.len()),
            ("sockets", island.sockets.len()),
            ("lips", island.lips.len()),
            ("outcrops", island.outcrops.len()),
        ];
        for ((list, count), total) in lists.into_iter().zip(&mut item_counts) {
            let remaining = ITEM_CAPACITY - *total;
            if count > remaining {
                return Err(DataError::new(
                    file,
                    format!(
                        "{:?}: {list}[{remaining}] exceeds the map-wide limit of {ITEM_CAPACITY} {list}",
                        island.name
                    ),
                ));
            }
            *total += count;
        }
        ItemCheck::new(file, island).run()?;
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

/// Checks one island's item lists against its deck (design volume 1, 12.3). Every position is
/// on the deck and off the break line, every footprint fits whole inside one section, sockets and
/// Lip points are on a deck edge, and no two targets share a cell on one layer (L3991).
struct ItemCheck<'a> {
    file: &'a str,
    island: &'a IslandData,
    grid: Grid,
    /// Cells taken so far, by `Layer`.
    taken: [BTreeSet<Cell>; 2],
}

impl<'a> ItemCheck<'a> {
    fn new(file: &'a str, island: &'a IslandData) -> Self {
        let cells = |size_m: i32| u16::try_from(i64::from(size_m) / (CELL_LEN / LEN_PER_M));
        let grid = Grid::new(
            cells(island.size_m.0).expect("validated width"),
            cells(island.size_m.1).expect("validated height"),
        );
        Self {
            file,
            island,
            grid,
            taken: [BTreeSet::new(), BTreeSet::new()],
        }
    }

    fn run(mut self) -> Result<(), DataError> {
        let island = self.island;
        if let Some(at_dm) = island.command_core_dm {
            self.position("command_core_dm", at_dm)?;
        }
        for (index, anchor) in island.anchors.iter().enumerate() {
            // The Pylon stands on the deck and its Gravity Core directly below it.
            let cells = self.footprint(format!("anchors[{index}]"), anchor.at_dm, (2, 2))?;
            self.claim(Layer::Deck, format!("anchors[{index}]"), cells)?;
            self.claim(Layer::Underside, format!("anchors[{index}]"), cells)?;
        }
        for (index, outcrop) in island.outcrops.iter().enumerate() {
            let what = format!("outcrops[{index}]");
            let cells = self.footprint(what.clone(), outcrop.centre_dm, outcrop.size_cells)?;
            self.claim(Layer::Deck, what, cells)?;
        }
        for (index, lip) in island.lips.iter().enumerate() {
            let what = format!("lips[{index}]");
            let pos = self.position(&what, lip.at_dm)?;
            self.on_edge(&what, lip.at_dm)?;
            let cell = self.grid.cell_at(pos).expect("a position on the deck");
            self.claim(
                Layer::Deck,
                what,
                CellRect {
                    min: cell,
                    cols: 1,
                    rows: 1,
                },
            )?;
        }
        let north_rows = self.grid.rows().div_ceil(2);
        let mut per_section = [0; 2]; // north, south
        for (index, pillar) in island.pillars.iter().enumerate() {
            let what = format!("pillars[{index}]");
            let cells = self.footprint(what.clone(), pillar.at_dm, (2, 2))?;
            per_section[usize::from(cells.min.row >= north_rows)] += 1;
            self.claim(Layer::Underside, what, cells)?;
        }
        for (count, half) in per_section.into_iter().zip(["north", "south"]) {
            if count != PILLARS_PER_SECTION {
                let message = format!(
                    "the {half} section has {count} pillars, the fall rule needs exactly {PILLARS_PER_SECTION}"
                );
                return Err(self.error("pillars", &message));
            }
        }
        for (index, vein) in island.veins.iter().enumerate() {
            self.position(&format!("veins[{index}]"), vein.at_dm)?;
        }
        for (index, socket) in island.sockets.iter().enumerate() {
            let what = format!("sockets[{index}]");
            self.position(&what, socket.at_dm)?;
            self.on_edge(&what, socket.at_dm)?;
        }
        Ok(())
    }

    fn error(&self, what: &str, message: &str) -> DataError {
        DataError::new(
            self.file,
            format!("{:?}: {what}: {message}", self.island.name),
        )
    }

    /// Half the deck's width and height in decimetres.
    fn half_dm(&self) -> (i32, i32) {
        let size = self.island.size_m;
        (size.0 * 5, size.1 * 5)
    }

    /// The island-local position of `at_dm`, which must be on the deck but off the break line.
    fn position(&self, what: &str, at_dm: (i32, i32)) -> Result<Pos2, DataError> {
        let (half_x, half_y) = self.half_dm();
        if !(-half_x..=half_x).contains(&at_dm.0) || !(-half_y..=half_y).contains(&at_dm.1) {
            return Err(self.error(what, "at_dm is outside the deck"));
        }
        if at_dm.1 == 0 {
            return Err(self.error(what, "at_dm is on the break line (y = 0)"));
        }
        Ok(Pos2 {
            x: decimetres(at_dm.0.into()),
            y: decimetres(at_dm.1.into()),
        })
    }

    fn on_edge(&self, what: &str, at_dm: (i32, i32)) -> Result<(), DataError> {
        let (half_x, half_y) = self.half_dm();
        if at_dm.0 == -half_x || at_dm.0 == half_x || at_dm.1 == -half_y || at_dm.1 == half_y {
            Ok(())
        } else {
            Err(self.error(what, "at_dm must be on a deck edge"))
        }
    }

    /// The snapped cells of a footprint, whole inside the deck and inside one section.
    fn footprint(
        &self,
        what: String,
        at_dm: (i32, i32),
        (cols, rows): (u16, u16),
    ) -> Result<CellRect, DataError> {
        let pos = self.position(&what, at_dm)?;
        let cells = snap_inside(&self.grid, pos, cols, rows)
            .ok_or_else(|| self.error(&what, "footprint is not inside the deck"))?;
        let north_rows = self.grid.rows().div_ceil(2);
        if cells.min.row < north_rows && cells.min.row + cells.rows > north_rows {
            return Err(self.error(&what, "footprint straddles the break line"));
        }
        Ok(cells)
    }

    fn claim(&mut self, layer: Layer, what: String, cells: CellRect) -> Result<(), DataError> {
        for row in cells.min.row..cells.min.row + cells.rows {
            for col in cells.min.col..cells.min.col + cells.cols {
                let cell = Cell { col, row };
                if !self.taken[layer as usize].insert(cell) {
                    let message = format!("cell {cell:?} on the {layer:?} is already taken");
                    return Err(self.error(&what, &message));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_combat_blocks_hold_the_canon_values() {
        let b = GameData::builtin().balance;
        assert_eq!(b.combat.accumulator_full, 20_000);
        assert_eq!(b.combat.retarget_every_ticks, 5);
        assert_eq!(b.combat.cover_reach_m, 3);
        assert_eq!(
            b.combat
                .type_pm
                .get(DamageType::Kinetic)
                .get(ArmourType::Structure),
            250
        );
        assert_eq!(
            b.combat
                .type_pm
                .get(DamageType::Energy)
                .get(ArmourType::Structure),
            500
        );
        assert_eq!(
            b.combat
                .type_pm
                .get(DamageType::Explosive)
                .get(ArmourType::Infantry),
            1_250
        );
        assert_eq!(*b.combat.low_cover_pm.get(DamageType::Energy), 800);
        assert_eq!(*b.combat.high_cover_pm.get(DamageType::Kinetic), 350);
        assert_eq!(*b.combat.high_cover_pm.get(DamageType::Energy), 600);
        assert_eq!(
            (
                b.suppression.pinned_at,
                b.suppression.max,
                b.suppression.decay_per_s,
                b.suppression.decay_after_s
            ),
            (50, 100, 5, 3)
        );
        assert_eq!(
            (b.suppression.pinned_fire_pm, b.suppression.pinned_speed_pm),
            (500, 500)
        );
        assert_eq!((b.vision.every_ticks, b.vision.structure_sight_m), (5, 40));
    }

    #[test]
    fn a_nonpositive_combat_accumulator_threshold_is_refused_at_load() {
        for value in ["0", "-2147483648"] {
            let text = include_str!("../../../data/balance.ron").replace(
                "accumulator_full: 20000",
                &format!("accumulator_full: {value}"),
            );
            let error = parse_balance(&text).expect_err("invalid combat threshold loaded");
            assert_eq!(error.file, BALANCE_FILE);
            assert!(error.message.contains("combat.accumulator_full"), "{error}");
        }
    }

    #[test]
    fn fire_rates_above_the_single_volley_threshold_are_refused_at_load() {
        let copy = DataCopy::new();
        copy.change("units.ron", |s| {
            s.replacen("fire_rate_pm: 900", "fire_rate_pm: 20001", 1)
        });
        copy.error(
            "units.ron",
            "fire_rate_pm must not exceed combat.accumulator_full",
        );
    }

    #[test]
    fn pinned_fire_rates_above_the_single_volley_threshold_are_refused_at_load() {
        let copy = DataCopy::new();
        copy.change("balance.ron", |s| {
            s.replace("pinned_fire_pm: 500", "pinned_fire_pm: 30000")
        });
        copy.error(
            "units.ron",
            "pinned fire rate must be between zero and combat.accumulator_full",
        );
    }

    #[test]
    fn the_eight_units_have_the_first_build_combat_values() {
        // (name, soldier_hp, armour, speed, sight, damage, kind, fire_rate_pm, range, min_range, suppression, set_s): L3950 to L3959 with the roster rows L3018 to L3021 and L3132 to L3135
        let rows = [
            (
                "Bulwark Squad",
                140,
                1,
                4,
                40,
                10,
                DamageType::Kinetic,
                900,
                45,
                0,
                8,
                1,
            ),
            (
                "Breacher Squad",
                130,
                0,
                4,
                35,
                16,
                DamageType::Explosive,
                500,
                25,
                0,
                9,
                1,
            ),
            (
                "Shieldline Engineers",
                100,
                0,
                4,
                40,
                8,
                DamageType::Kinetic,
                1_000,
                40,
                0,
                5,
                1,
            ),
            (
                "Siege Mortar Team",
                120,
                0,
                3,
                90,
                30,
                DamageType::Explosive,
                200,
                90,
                40,
                5,
                2,
            ),
            (
                "Tideline Skirmishers",
                110,
                0,
                6,
                45,
                8,
                DamageType::Kinetic,
                1_000,
                45,
                0,
                5,
                1,
            ),
            (
                "Salvage Crew",
                100,
                0,
                5,
                40,
                6,
                DamageType::Kinetic,
                1_000,
                35,
                0,
                4,
                1,
            ),
            (
                "Undertow Divers",
                90,
                0,
                4,
                35,
                14,
                DamageType::Explosive,
                600,
                10,
                0,
                5,
                1,
            ),
            (
                "Stormlance Team",
                100,
                0,
                4,
                60,
                20,
                DamageType::Energy,
                300,
                60,
                0,
                3,
                2,
            ),
        ];

        let data = GameData::builtin();
        assert_eq!(data.units.len(), rows.len());
        for row in rows {
            let u = data.unit(data.unit_named(row.0).unwrap());
            let w = &u.weapon;
            assert_eq!(u.soldiers, 5);
            assert_eq!(
                (
                    u.name.as_str(),
                    u.soldier_hp,
                    u.armour,
                    u.speed_mps,
                    u.sight_m,
                    w.damage,
                    w.kind,
                    w.fire_rate_pm,
                    w.range_m,
                    w.min_range_m,
                    w.suppression,
                    w.set_s
                ),
                row
            );
        }
    }
    #[test]
    fn a_unit_with_no_soldier_hp_is_refused_at_load() {
        for (from, to, field) in [
            ("soldier_hp: 140", "soldier_hp: 0", "soldier_hp"),
            ("soldiers: 5", "soldiers: 0", "soldiers"),
            ("fire_rate_pm: 900", "fire_rate_pm: 0", "fire_rate_pm"),
            ("sight_m: 40", "sight_m: -1", "sight_m"),
            ("sight_m: 40", "sight_m: 2147483647", "sight_m"),
            ("range_m: 45", "range_m: 2147483647", "range_m"),
            ("min_range_m: 0", "min_range_m: 46", "range_m"),
            ("set_s: 1", "set_s: 0", "set_s"),
        ] {
            let copy = DataCopy::new();
            copy.change("units.ron", |s| s.replacen(from, to, 1));
            copy.error("units.ron", field);
        }
    }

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
            (8, 5, 7)
        );
        assert_eq!(data.balance.match_rules.input_delay_ticks, 1);
        assert_eq!(data.balance.match_rules.hash_every_ticks, 40);
    }

    #[test]
    fn the_rule_blocks_hold_the_specs_values() {
        let b = GameData::builtin().balance;
        // Tide: canon 4 L408-415, 12.1 L3924, L3932
        assert_eq!(
            (
                b.tide.trough_hold_s,
                b.tide.rise_s,
                b.tide.peak_hold_s,
                b.tide.fall_s
            ),
            (30, 150, 30, 150)
        );
        assert_eq!(
            (b.tide.trough_m, b.tide.peak_m, b.tide.rate_dm_per_s),
            (120, 360, 16)
        );
        assert_eq!((b.tide.flood_hp_per_s, b.tide.swallow_ticks), (10, 1200));
        assert_eq!(
            (
                b.tide.seal_before_s,
                b.tide.seal_after_s,
                b.tide.peak_notice_s,
                b.tide.deck_band_from_m
            ),
            (60, 45, 60, 300)
        );
        assert_eq!(b.tide.cycle_ticks(), 7_200);
        // Caps: canon 6 L531, E69
        assert_eq!((b.caps.per_tick(), b.caps.pool()), (2_000, 160_000));
        // Fall: 12.1 L3938, part 04 2.4 L2483, E5
        assert_eq!(
            (
                b.fall.countdown_s,
                b.fall.gravity_per_tick,
                b.fall.terminal_per_tick
            ),
            (15, 245, 10_000)
        );
        assert_eq!(
            (
                b.fall.pay_share_pm,
                b.fall.pay_cap,
                b.fall.share_lp_per_anchor
            ),
            (250, 40, 150)
        );
        assert_eq!((b.fall.lean_mdeg, b.fall.underside_drop_m), (3_000, 40));
        // Bridge limits: 12.1 L3940
        assert_eq!((b.bridge.max_span_m, b.bridge.max_rise_m), (120, 40));
    }

    #[test]
    fn a_tide_block_that_does_not_reach_its_peak_is_refused() {
        // trough_m + rate * rise_s must equal peak_m (architecture 4.1)
        let text = include_str!("../../../data/balance.ron").replace("rise_s: 150", "rise_s: 140");
        let error = parse_balance(&text).unwrap_err();
        assert_eq!(error.file, "balance.ron");
        assert!(error.message.contains("tide"), "{}", error.message);
    }

    #[test]
    fn a_zero_length_tide_cycle_names_the_file_and_the_phase_fields() {
        let copy = DataCopy::new();
        copy.change(BALANCE_FILE, |text| {
            text.replace("hold_s: 30", "hold_s: 0")
                .replace("rise_s: 150", "rise_s: 0")
                .replace("fall_s: 150", "fall_s: 0")
                .replace("peak_m: 360", "peak_m: 120")
        });
        let error = copy.error(BALANCE_FILE, "tide");
        for field in ["trough_hold_s", "rise_s", "peak_hold_s", "fall_s"] {
            assert!(error.message.contains(field), "{error}");
        }
    }

    #[test]
    fn a_tide_cycle_that_exceeds_tick_names_the_file_and_the_phase_fields() {
        for hold in [Tick::MAX / crate::TICK_HZ, u32::MAX] {
            let copy = DataCopy::new();
            copy.change(BALANCE_FILE, |text| {
                text.replace("trough_hold_s: 30", &format!("trough_hold_s: {hold}"))
            });
            let error = copy.error(BALANCE_FILE, "tide");
            for field in ["trough_hold_s", "rise_s", "peak_hold_s", "fall_s"] {
                assert!(error.message.contains(field), "{error}");
            }
        }
    }

    #[test]
    fn inverted_tide_endpoints_name_the_file_and_peak_field() {
        let copy = DataCopy::new();
        copy.change(BALANCE_FILE, |text| {
            text.replace("trough_m: 120", "trough_m: 360")
                .replace("peak_m: 360", "peak_m: 120")
                .replace("rate_dm_per_s: 16", "rate_dm_per_s: -16")
        });
        let error = copy.error(BALANCE_FILE, "tide");
        assert!(error.message.contains("peak_m"), "{error}");
    }

    #[test]
    fn a_nonpositive_tide_rate_names_the_file_and_rate_field() {
        for rate in [0, -16] {
            let copy = DataCopy::new();
            copy.change(BALANCE_FILE, |text| {
                text.replace("rise_s: 150", "rise_s: 0")
                    .replace("fall_s: 150", "fall_s: 0")
                    .replace("peak_m: 360", "peak_m: 120")
                    .replace("rate_dm_per_s: 16", &format!("rate_dm_per_s: {rate}"))
            });
            let error = copy.error(BALANCE_FILE, "tide");
            assert!(error.message.contains("rate_dm_per_s"), "{error}");
        }
    }

    #[test]
    fn cover_reach_must_be_safe_to_square() {
        refused_balance(
            "cover_reach_m: 3",
            "cover_reach_m: 2147483647",
            "combat",
            "cover_reach_m",
        );
    }

    /// Loads a copy of the data with one `balance.ron` text replaced and names the field.
    fn refused_balance(from: &str, to: &str, block: &str, field: &str) {
        let copy = DataCopy::new();
        copy.change(BALANCE_FILE, |text| text.replace(from, to));
        let error = copy.error(BALANCE_FILE, block);
        assert!(error.message.contains(field), "{error}");
    }

    #[test]
    fn a_countdown_that_is_zero_or_too_long_for_a_section_state_names_its_field() {
        // 15 s is 300 ticks; a section holds at most u16::MAX = 3,276 s
        for countdown in ["0", "3277", "4294967295"] {
            refused_balance(
                "countdown_s: 15",
                &format!("countdown_s: {countdown}"),
                "fall",
                "countdown_s",
            );
        }
        let text = include_str!("../../../data/balance.ron")
            .replace("countdown_s: 15", "countdown_s: 3276");
        assert_eq!(parse_balance(&text).unwrap().fall.countdown_s, 3276);
    }

    #[test]
    fn fall_speeds_that_are_not_positive_name_their_field() {
        for value in ["0", "-245"] {
            refused_balance(
                "gravity_per_tick: 245",
                &format!("gravity_per_tick: {value}"),
                "fall",
                "gravity_per_tick",
            );
            refused_balance(
                "terminal_per_tick: 10000",
                &format!("terminal_per_tick: {value}"),
                "fall",
                "terminal_per_tick",
            );
        }
    }

    #[test]
    fn a_nonpositive_damage_cap_or_pool_names_its_field() {
        for value in ["0", "-40"] {
            refused_balance(
                "hp_per_s: 40",
                &format!("hp_per_s: {value}"),
                "caps",
                "hp_per_s",
            );
        }
        refused_balance("pool_s: 4", "pool_s: 0", "caps", "pool_s");
    }

    #[test]
    fn a_damage_pool_that_overflows_milli_hp_names_its_field() {
        let text = include_str!("../../../data/balance.ron")
            .replace("hp_per_s: 40", "hp_per_s: 2000000000")
            .replace("pool_s: 4", "pool_s: 4000000000");
        let error = parse_balance(&text).unwrap_err();
        assert!(
            error.message.contains("caps") && error.message.contains("pool_s"),
            "{error}"
        );
    }

    #[test]
    fn negative_flood_damage_and_a_zero_swallow_threshold_name_their_field() {
        refused_balance(
            "flood_hp_per_s: 10",
            "flood_hp_per_s: -10",
            "tide",
            "flood_hp_per_s",
        );
        refused_balance(
            "swallow_ticks: 1200",
            "swallow_ticks: 0",
            "tide",
            "swallow_ticks",
        );
    }

    #[test]
    fn a_tide_with_widely_separated_endpoints_validates_without_overflow() {
        let text = include_str!("../../../data/balance.ron")
            .replace("trough_m: 120", "trough_m: -1500000000")
            .replace("peak_m: 360", "peak_m: 1500000000")
            .replace("rate_dm_per_s: 16", "rate_dm_per_s: 300000000")
            .replace("rise_s: 150", "rise_s: 100")
            .replace("fall_s: 150", "fall_s: 100");
        let tide = parse_balance(&text).unwrap().tide;
        assert_eq!(tide.cycle_ticks(), 5_200);
        assert_eq!(
            crate::tide::surface(&tide, seconds(tide.trough_hold_s) + 1),
            crate::metres(-1_500_000_000) + 15_000_000_000
        );
    }

    #[test] // Req 58; canon building table L323-336
    fn the_five_first_build_buildings_have_the_canon_values() {
        let d = GameData::builtin();
        let r = d.building(BuildingKind::Refinery);
        assert_eq!(
            (r.cost, r.lp, r.hp, r.size_m, r.build_s),
            (50, 25, 400, (10, 10), 20)
        );
        let c = d.building(BuildingKind::CommandCore);
        assert_eq!((c.lp, c.hp, c.size_m), (120, 3_000, (30, 30)));
        assert_eq!(d.building(BuildingKind::Wall).size_m, (10, 2));
    }

    #[test]
    fn a_buildings_file_with_a_row_out_of_order_names_the_row() {
        let copy = DataCopy::new();
        copy.change("buildings.ron", |text| {
            text.replacen("kind: Refinery", "kind: Armory", 1)
        });
        copy.error("buildings.ron", "buildings[1]");
    }

    fn bad_refinery_size_names_the_file_row_and_field(size: (i32, i32)) {
        let file = "buildings.ron";
        let copy = DataCopy::new();
        copy.change(file, |text| {
            text.replacen("size_m: (10, 10)", &format!("size_m: {size:?}"), 1)
        });
        let error = copy.error(file, "buildings[1]");
        assert!(error.message.contains("Refinery"), "{error}");
        assert!(error.message.contains("size_m"), "{error}");
    }

    #[test]
    fn nonpositive_building_dimensions_are_refused() {
        bad_refinery_size_names_the_file_row_and_field((-2, 10));
        bad_refinery_size_names_the_file_row_and_field((10, 0));
    }

    #[test]
    fn a_building_dimension_that_splits_a_cell_is_refused() {
        bad_refinery_size_names_the_file_row_and_field((11, 10));
    }

    #[test]
    fn a_building_dimension_that_exceeds_the_cell_count_is_refused() {
        bad_refinery_size_names_the_file_row_and_field((10, 131_072));
    }

    const MAP: &str = include_str!("../../../data/maps/cinder_strait.ron");

    #[test] // Review Focus 4
    fn an_outcrop_off_its_deck_names_the_file_and_the_field() {
        let text = MAP.replacen("centre_dm: (1180, -150)", "centre_dm: (1300, -150)", 1);
        let error = parse_map(&text).unwrap_err();
        assert_eq!(error.file, "maps/cinder_strait.ron");
        assert!(
            error.message.contains("Stillhold") && error.message.contains("outcrops[0]"),
            "{}",
            error.message
        );
    }

    #[test] // Req 44: the fall rule needs two pillars on every section
    fn a_section_with_one_pillar_names_the_island_and_the_section() {
        let text = MAP.replacen("(at_dm: (375, -375), hp: 1600, targetable: true), ", "", 1);
        let error = parse_map(&text).unwrap_err();
        assert_eq!(error.file, "maps/cinder_strait.ron");
        assert!(
            error.message.contains("Bellwether")
                && error.message.contains("pillars")
                && error.message.contains("north section"),
            "{}",
            error.message
        );
    }

    #[test] // Req 44: the layout gives every section exactly two pillars
    fn a_section_with_three_pillars_is_refused() {
        let pillar = "(at_dm: (375, -375), hp: 1600, targetable: true), ";
        let extra = "(at_dm: (-600, -375), hp: 1600, targetable: true), ";
        let text = MAP.replacen(pillar, &format!("{pillar}{extra}"), 1);
        let error = parse_map(&text).unwrap_err();
        assert!(
            error.message.contains("Bellwether")
                && error.message.contains("north section has 3 pillars"),
            "{}",
            error.message
        );
    }

    #[test] // L3991: no two targets share a cell
    fn a_pillar_under_a_gravity_core_is_refused() {
        let text = MAP.replacen(
            "(at_dm: (-375, -375), hp: 1600",
            "(at_dm: (0, -375), hp: 1600",
            1,
        );
        let error = parse_map(&text).unwrap_err();
        assert!(
            error.message.contains("Bellwether")
                && error.message.contains("pillars[0]")
                && error.message.contains("cell"),
            "{}",
            error.message
        );
    }

    #[test]
    fn a_socket_that_is_not_on_a_deck_edge_is_refused() {
        let text = MAP.replacen(
            "sockets: [(at_dm: (1300, -150))",
            "sockets: [(at_dm: (1200, -150))",
            1,
        );
        assert!(parse_map(&text).unwrap_err().message.contains("sockets[0]"));
    }

    #[test]
    fn a_socket_at_the_i32_minimum_names_the_file_and_the_field() {
        let text = MAP.replacen(
            "sockets: [(at_dm: (1300, -150))",
            "sockets: [(at_dm: (-2147483648, -1300))",
            1,
        );
        let error = parse_map(&text).unwrap_err();
        assert_eq!(error.file, MAP_FILE);
        assert!(error.message.contains("Stillhold"), "{error}");
        assert!(error.message.contains("sockets[0]"), "{error}");
        assert!(error.message.contains("at_dm"), "{error}");
    }

    #[test]
    fn the_257th_socket_across_islands_names_the_file_and_the_field() {
        let socket_count: usize = parse_map(MAP)
            .unwrap()
            .islands
            .iter()
            .map(|island| island.sockets.len())
            .sum();
        let to_capacity = usize::from(u8::MAX) + 1 - socket_count;
        let add_sockets = |count| {
            let points: String = (0..count)
                .map(|x| format!("(at_dm: ({x}, -1300)), "))
                .collect();
            MAP.replacen("sockets: [", &format!("sockets: [{points}"), 1)
        };
        assert!(parse_map(&add_sockets(to_capacity)).is_ok());
        let error = parse_map(&add_sockets(to_capacity + 1)).unwrap_err();
        assert_eq!(error.file, MAP_FILE);
        assert!(error.message.contains("The Sink"), "{error}");
        assert!(error.message.contains("sockets[1]"), "{error}");
    }

    #[test]
    fn a_flagship_without_a_command_core_position_is_refused() {
        let text = MAP.replacen(
            "command_core_dm: Some((0, -650))",
            "command_core_dm: None",
            1,
        );
        assert!(
            parse_map(&text)
                .unwrap_err()
                .message
                .contains("command_core_dm")
        );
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
