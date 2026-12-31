//! App data for the Table's grey-box scene and HUD.

mod city;
pub(super) use city::load_city_table;
pub use city::parse_city_table;

use af_home::{
    data::HomeData,
    events::ScriptedEvent,
    ids::{BenchId, PlotId},
    time::{Day, HomeTick, dawn_of},
};
use af_sim::ids::{Faction, IslandId};
use bevy::{math::Vec3, shape::Aabb3d};
use gt_camera::Orbit;
use serde::{Deserialize, Deserializer, de::Error as _};
use std::{
    collections::{BTreeMap, BTreeSet},
    error::Error,
    fmt, io,
    path::PathBuf,
    sync::LazyLock,
};

use super::{
    Extent,
    crowd::{Streets, TICKS_PER_PHASE, WalkerRules},
    ground::StreetGrid,
    walkers::life::{LifeRules, MIN_STAGE_M, play_spots},
};
use crate::{camera, pick::DeckRect};

const TABLE_RON: &str = include_str!("../../../../data/home/table.ron");
const MIN_TABLE_ZOOM_M: i32 = 5; // Owner, 2026-12-22
const MAX_TABLE_ZOOM_M: i32 = 2_400; // V2 L1324, M9 Task 7
// The steward's faction, whose colours the Bench hall crews wear (V2 L1431, L1535).
const HALL_CREW_FACTION: &str = "Tidewardens";
const FACTION_COUNT: usize = 6; // V2 L601-L606

#[derive(Debug)]
pub enum TableLayoutError {
    Read {
        path: PathBuf,
        source: io::Error,
    },
    Parse(ron::error::SpannedError),
    InvalidField {
        field: String,
        message: String,
    },
    /// The Table's Plots differ in number from the Plots `home.ron`'s `shelf.plots` rules on.
    PlotCount {
        table: usize,
        home: u8,
    },
}

impl fmt::Display for TableLayoutError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read { path, source } => write!(formatter, "{}: {source}", path.display()),
            Self::Parse(source) => write!(formatter, "table.ron: (parse): {source}"),
            Self::InvalidField { field, message } => {
                write!(formatter, "table.ron: {field}: {message}")
            }
            Self::PlotCount { table, home } => write!(
                formatter,
                "table.ron: places: {table} Plots, but home.ron shelf.plots is {home}"
            ),
        }
    }
}

impl Error for TableLayoutError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Read { source, .. } => Some(source),
            Self::Parse(source) => Some(source),
            Self::InvalidField { .. } | Self::PlotCount { .. } => None,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TableLayout {
    pub deck: Deck,
    pub places: Vec<PlaceBox>,
    pub window_boxes: Vec<[i32; 2]>,
    pub window_box_size_m: [i32; 3],
    pub stair_segments: Vec<[[i32; 2]; 2]>,
    pub stair_width_m: i32,
    pub silhouettes: Vec<Silhouette>,
    pub camera: TableCamera,
    pub hud: HudLayout,
    pub lamp: LampLayout,
    pub tally_wall: TallyWallLayout,
    pub vault: VaultLayout,
    pub cradle: CradleLayout,
    pub watch_stair: WatchStairLayout,
    pub fallow: FallowLayout,
    pub ring: RingLayout,
    pub kite: KiteLayout,
    pub case_offset_m: [i32; 2],
    pub shelf_box_m: [i32; 3],
    pub use_props: BTreeMap<String, Place>,
    pub event_places: BTreeMap<String, Place>,
    pub covenant_props: BTreeMap<String, CovenantPropLayout>,
    /// How far a prop's label stands over the prop's foot.
    pub prop_label_height_m: i32,
    pub notice_board: NoticeBoardLayout,
    pub town_anchors: TownAnchors,
    pub walkers: WalkerRules,
    /// Each faction's name and cloak colour, as sRGB from 0 to 1.
    #[serde(deserialize_with = "named_colours")]
    pub faction_colours: Vec<(String, [f32; 3])>,
    /// The heights of the city's streets. `table.ron` has none, so its ground is flat.
    #[serde(skip)]
    pub street_grid: Option<StreetGrid>,
    /// Only the separate city reader supplies measured building parts and a name plaque.
    #[serde(skip)]
    city_roofs: Vec<Roof>,
    #[serde(skip)]
    tally_plaque: Option<PlaceBox>,
}

/// Reads `(name, "#RRGGBB")` pairs. The refusal names the entry.
fn named_colours<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<(String, [f32; 3])>, D::Error> {
    Vec::<(String, String)>::deserialize(deserializer)?
        .into_iter()
        .enumerate()
        .map(|(index, (name, colour))| match srgb(&colour) {
            Some(srgb) => Ok((name, srgb)),
            None => Err(D::Error::custom(format!(
                "faction_colours[{index}]: expected #RRGGBB"
            ))),
        })
        .collect()
}

/// The sRGB channels of `#RRGGBB`, from 0 to 1.
fn srgb(colour: &str) -> Option<[f32; 3]> {
    let digits = colour.strip_prefix('#')?;
    if digits.len() != 6 || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let [_, red, green, blue] = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
    Some([red, green, blue].map(|channel| f32::from(channel) / 255.0))
}

/// Where and how a covenant use's prop stands on the Table (HA 4.6), keyed by use id.
#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum CovenantPropLayout {
    /// A tall board of day-tiles at `at`.
    SeasonBoard { at: [i32; 2], tiles: u8 },
    /// The first `raised` Fallow island impostors drawn `step_m` higher, and a number at
    /// `number_at`.
    FallowTrim {
        raised: u8,
        step_m: u32,
        number_at: Place,
    },
    /// A text line over the hall of Bench `over`.
    SeasonTables { over: BenchId },
    /// A text line over the Place `over`, for a use that has no model.
    Label { over: Place },
}

/// The built-in table. A city's table that has no label for a use, or no Place for an event, takes
/// it from here: both stand by a Place, never by coordinates, so they fit any table. Parsed without
/// `validate`, which reads this.
static BUILTIN_TABLE: LazyLock<TableLayout> =
    LazyLock::new(|| ron::from_str(TABLE_RON).unwrap_or_else(|error| panic!("{error}")));

fn builtin_label(use_id: &str) -> Option<&'static CovenantPropLayout> {
    let prop = BUILTIN_TABLE.covenant_props.get(use_id);
    prop.filter(|prop| matches!(prop, CovenantPropLayout::Label { .. }))
}

/// The uses a Month can build, from the tree's data, read once for every table check.
static BUILDABLE_USE_IDS: LazyLock<BTreeSet<String>> = LazyLock::new(|| {
    let data = HomeData::builtin().unwrap_or_else(|error| panic!("{error}"));
    data.topic_uses().map(|row| row.id.clone()).collect()
});

/// The Open Almanac notice board's spot on the deck (V2 L1547).
#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoticeBoardLayout {
    pub at: [i32; 2],
}

/// Where the town's life gathers (LIFE-04).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TownAnchors {
    pub plaza: PlazaLayout,
    pub doors: Vec<DoorLayout>,
}

/// The round open ground of Compass Plaza.
#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlazaLayout {
    pub centre_m: [i32; 2],
    pub radius_m: i32,
}

/// A door walkers may use, with its points in metres east and south of its Place's centre.
#[derive(Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DoorLayout {
    /// The Place's `key()`.
    pub place: String,
    pub approach_m: [f32; 2],
    pub sill_m: [f32; 2],
    pub inside_m: [f32; 2],
    /// The outward direction as `atan2(south, east)`: 0 faces east and 90 south.
    pub facing_deg: f32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Deck {
    pub size_m: [i32; 2],
    pub top_alt_m: i32,
    pub thickness_m: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
pub enum Place {
    WeighHouse,
    Cradle,
    TallyWall,
    Vault,
    BenchHall(BenchId),
    TreeWall,
    CovenantLamp,
    WatchStair,
    Plot(PlotId),
}

const REQUIRED_PLACES: [Place; 11] = [
    Place::WeighHouse,
    Place::Cradle,
    Place::TallyWall,
    Place::Vault,
    Place::BenchHall(BenchId(0)),
    Place::BenchHall(BenchId(1)),
    Place::TreeWall,
    Place::CovenantLamp,
    Place::WatchStair,
    Place::Plot(PlotId(0)),
    Place::Plot(PlotId(1)),
];

impl Place {
    pub fn key(&self) -> String {
        match self {
            Self::WeighHouse => "weigh_house",
            Self::Cradle => "cradle",
            Self::TallyWall => "tally_wall",
            Self::Vault => "vault",
            Self::BenchHall(BenchId(id)) => return numbered_key("bench_hall", *id),
            Self::TreeWall => "tree_wall",
            Self::CovenantLamp => "covenant_lamp",
            Self::WatchStair => "watch_stair",
            Self::Plot(PlotId(id)) => return numbered_key("plot", *id),
        }
        .to_owned()
    }
}

/// Ids count from zero in the sim; the player-facing keys count from one.
fn numbered_key(prefix: &str, id: u8) -> String {
    format!("{prefix}_{}", u16::from(id) + 1)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlaceBox {
    pub place: Place,
    pub centre_m: [i32; 2],
    pub size_m: [i32; 3],
    /// How far the foot stands over the city's root.
    #[serde(default)]
    pub foot_cm: i32,
    /// How far the name label stands over the roof.
    #[serde(default)]
    pub label_cm: i32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Silhouette {
    pub district: String,
    pub faction: Option<Faction>,
    pub centre_m: [i32; 2],
    pub size_m: [i32; 2],
    pub alt_m: [i32; 2],
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TableCamera {
    pub start_focus_m: [i32; 2],
    pub start_distance_m: i32,
    pub bounds_m: [[i32; 2]; 2],
    pub watch_bounds_m: [[i32; 2]; 2],
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HudLayout {
    pub stack_flash_days: u16,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LampLayout {
    pub segments: u16,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TallyWallLayout {
    /// Points in map x, map y, absolute altitude order, in metres.
    pub name_points: Vec<[i32; 3]>,
    /// Where the "Library" label stands, over the slab, in the same order (H34).
    pub library_marker: [i32; 3],
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VaultLayout {
    pub light: VaultLightLayout,
    /// Where the Tender cards hang, in ledger order: metres east, south and up from the Vault's
    /// foot centre (V2 L1523, M12 Task 10).
    pub card_offsets: [[i32; 3]; 2],
    /// The door box in the south face: width, depth and height.
    pub door_size_m: [i32; 3],
}

/// The Cradle's box rigs and its door (Addition A23). Its footprint stays
/// `place_box(Place::Cradle)`; the door is a point on or inside it, in whole map metres.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CradleLayout {
    pub rigs: u8,
    pub rig_cols: u8,
    pub door: [i32; 2],
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VaultLightLayout {
    pub colour: String,
    pub range_m: i32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WatchStairLayout {
    pub steps: u8,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FallowLayout {
    pub spot_m: [i32; 2],
    pub island_offsets_m: Vec<[i32; 2]>,
    pub island_size_m: [i32; 3],
    pub view_distance_m: i32,
    /// The two flagship impostors, Ironcrown's then the Tidewardens' (V2 L1312, M12 Task 10).
    pub flagships: [FlagshipLayout; 2],
}

/// A flagship impostor's slide in map metres: from `rim` to `ring`, a point on the amber ring.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FlagshipLayout {
    pub rim: [i32; 2],
    pub ring: [i32; 2],
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RingLayout {
    pub segments: u16,
    pub radius_m: i32,
    pub height_m: i32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KiteLayout {
    pub at_m: [i32; 2],
    pub height_m: i32,
    pub line_m: i32,
}

// Doubled metres keep half-metre edges exact for odd box sizes.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Footprint {
    min: [i64; 2],
    max: [i64; 2],
}

impl Footprint {
    fn centred(centre_m: [i32; 2], size_m: [i32; 2]) -> Self {
        let centre = centre_m.map(|metres| i64::from(metres) * 2);
        let size = size_m.map(i64::from);
        Self {
            min: [0, 1].map(|axis| centre[axis] - size[axis]),
            max: [0, 1].map(|axis| centre[axis] + size[axis]),
        }
    }

    fn contains(&self, other: &Self) -> bool {
        (0..2).all(|axis| self.min[axis] <= other.min[axis] && other.max[axis] <= self.max[axis])
    }

    fn contains_point(&self, point_m: [i32; 2]) -> bool {
        self.contains(&Self::centred(point_m, [0, 0]))
    }

    fn overlaps(&self, other: &Self) -> bool {
        (0..2).all(|axis| self.min[axis] < other.max[axis] && other.min[axis] < self.max[axis])
    }

    /// How far outside the footprint a point is, or 0 within it.
    fn outside_m(&self, point_m: [f32; 2]) -> f32 {
        let [east, south] = [0, 1].map(|axis| {
            let [min_m, max_m] = [self.min, self.max].map(|corner| corner[axis] as f32 * 0.5);
            (min_m - point_m[axis]).max(point_m[axis] - max_m).max(0.0)
        });
        east.hypot(south)
    }
}

/// The top of a building.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Roof {
    /// The Place the building is, or `None` for an ordinary house.
    pub place: Option<Place>,
    footprint: Footprint,
    pub foot_alt_m: f32,
    pub alt_m: f32,
}

impl Roof {
    /// How far outside the building's walls a point is, or 0 over it.
    pub fn outside_m(&self, point_m: [f32; 2]) -> f32 {
        self.footprint.outside_m(point_m)
    }

    /// The building's box from its foot to its roof, world X east, Y up and Z south.
    pub fn bounds(&self) -> Aabb3d {
        let [min, max] = [self.footprint.min, self.footprint.max]
            .map(|corner| corner.map(|doubled_m| doubled_m as f32 * 0.5));
        Aabb3d::from_min_max(
            Vec3::new(min[0], self.foot_alt_m, min[1]),
            Vec3::new(max[0], self.alt_m, max[1]),
        )
    }
}

impl TableLayout {
    pub fn place_box(&self, place: Place) -> &PlaceBox {
        self.places
            .iter()
            .find(|box_| box_.place == place)
            .unwrap_or_else(|| panic!("table.ron: places: missing {}", place.key()))
    }

    /// The altitude of the ground `box_` stands on.
    pub fn foot_alt_m(&self, box_: &PlaceBox) -> f32 {
        self.root_height_m() + box_.foot_cm as f32 / 100.0
    }

    /// The altitude of the roof of `box_`.
    pub fn roof_alt_m(&self, box_: &PlaceBox) -> f32 {
        let [_, _, height] = box_.size_m;
        self.foot_alt_m(box_) + height as f32
    }

    /// The altitude of the name label of `box_`.
    pub fn label_alt_m(&self, box_: &PlaceBox) -> f32 {
        self.roof_alt_m(box_) + box_.label_cm as f32 / 100.0
    }

    /// The roofs of the Places and the window boxes. Whatever needs the city's height reads it here.
    pub fn roofs(&self) -> impl Iterator<Item = Roof> {
        let places = self
            .places
            .iter()
            .filter(|box_| self.city_roofs.is_empty() || matches!(box_.place, Place::Plot(_)))
            .map(|box_| {
                let foot_alt_m = self.foot_alt_m(box_);
                (Some(box_.place), box_.centre_m, box_.size_m, foot_alt_m)
            });
        let windows = self.window_boxes.iter().map(|&centre_m| {
            let foot_alt_m = self.ground_height_m(centre_m.map(|metres| metres as f32));
            (None, centre_m, self.window_box_size_m, foot_alt_m)
        });
        places
            .chain(windows)
            .map(
                |(place, centre_m, [width, depth, height], foot_alt_m)| Roof {
                    place,
                    footprint: Footprint::centred(centre_m, [width, depth]),
                    foot_alt_m,
                    alt_m: foot_alt_m + height as f32,
                },
            )
            .chain(self.city_roofs.iter().copied())
    }

    /// The roof of what stands built on `plot`, which reaches as far as `extent`.
    pub(crate) fn built_shelf_roof(&self, plot: PlotId, extent: Extent) -> Roof {
        let place = Place::Plot(plot);
        let box_ = self.place_box(place);
        let [east, south] = box_.centre_m.map(|metres| i64::from(metres) * 2);
        // A footprint counts in half metres; a wall between two of them takes the outer one.
        let doubled = |metres: f32| (metres * 2.0).ceil() as i64;
        let foot_alt_m = self.roof_alt_m(box_);
        Roof {
            place: Some(place),
            footprint: Footprint {
                min: [
                    east - doubled(extent.west_m),
                    south - doubled(extent.north_m),
                ],
                max: [
                    east + doubled(extent.east_m),
                    south + doubled(extent.south_m),
                ],
            },
            foot_alt_m,
            alt_m: foot_alt_m + extent.height_m,
        }
    }

    /// The prop of the use `use_id`; loading checks that every use a Month can build has one.
    pub fn covenant_prop(&self, use_id: &str) -> &CovenantPropLayout {
        self.covenant_prop_entry(use_id)
            .unwrap_or_else(|| panic!("table.ron: covenant_props: missing {use_id}"))
    }

    /// This table's prop for the use, else the built-in table's label for it.
    fn covenant_prop_entry(&self, use_id: &str) -> Option<&CovenantPropLayout> {
        self.covenant_props
            .get(use_id)
            .or_else(|| builtin_label(use_id))
    }

    /// Where the card of event `id` stands. `check_event_places` has found every event of the data.
    pub fn event_place(&self, id: &str) -> Place {
        self.find_event_place(id)
            .unwrap_or_else(|| panic!("table.ron: event_places: missing {id}"))
    }

    /// This table's Place for the event, else the built-in table's.
    fn find_event_place(&self, id: &str) -> Option<Place> {
        let own = self.event_places.get(id);
        own.or_else(|| BUILTIN_TABLE.event_places.get(id)).copied()
    }

    /// The Place the use `use_id` stands at: a label's own, else the one `use_props` names.
    pub fn use_place(&self, use_id: &str) -> Place {
        if let CovenantPropLayout::Label { over } = *self.covenant_prop(use_id) {
            return over;
        }
        *self
            .use_props
            .get(use_id)
            .unwrap_or_else(|| panic!("table.ron: use_props: missing {use_id}"))
    }

    /// Where the sealed case stands: Bench 1's hall centre moved by `case_offset_m`.
    pub fn case_centre_m(&self) -> [i32; 2] {
        let hall = self.place_box(Place::BenchHall(BenchId(0))).centre_m;
        let offset = self.case_offset_m;
        [0, 1].map(|axis| hall[axis].saturating_add(offset[axis]))
    }

    /// The entry of `faction_colours` the Bench hall crews wear; loading checks there is one.
    pub fn hall_crew_cloak(&self) -> usize {
        self.hall_crew_colour()
            .unwrap_or_else(|| panic!("table.ron: faction_colours: missing {HALL_CREW_FACTION}"))
    }

    fn hall_crew_colour(&self) -> Option<usize> {
        self.faction_colours
            .iter()
            .position(|(faction, _)| faction == HALL_CREW_FACTION)
    }

    fn validate(&self) -> Result<(), TableLayoutError> {
        if self.deck.size_m.iter().any(|&size| size <= 0) {
            return Err(table_error("deck.size_m", "dimensions must be positive"));
        }
        if self.deck.thickness_m <= 0 {
            return Err(table_error("deck.thickness_m", "must be positive"));
        }
        let deck = Footprint::centred([0, 0], self.deck.size_m);
        self.validate_places()?;
        self.validate_boxes(&deck)?;

        if self.stair_width_m <= 0 {
            return Err(table_error("stair_width_m", "must be positive"));
        }
        for (index, segment) in self.stair_segments.iter().enumerate() {
            for (end, point) in segment.iter().enumerate() {
                if !deck.contains_point(*point) {
                    return Err(table_error(
                        format!("stair_segments[{index}][{end}]"),
                        "endpoint is outside the deck",
                    ));
                }
            }
            if segment[0] == segment[1] {
                return Err(table_error(
                    format!("stair_segments[{index}]"),
                    "endpoints must be distinct",
                ));
            }
            if segment[0][0] != segment[1][0] && segment[0][1] != segment[1][1] {
                return Err(table_error(
                    format!("stair_segments[{index}]"),
                    "must run due east or due south",
                ));
            }
        }
        self.camera.validate(&deck, self.fallow.spot_m)?;
        self.validate_hud_layout()?;
        self.validate_bench_scene(&deck)?;
        self.validate_shelf_box()?;
        self.validate_covenant_props(&deck)?;
        self.validate_walkers()?;
        self.validate_life()?;
        self.validate_town_anchors(&deck)?;
        self.validate_faction_colours()
    }

    fn validate_places(&self) -> Result<(), TableLayoutError> {
        let mut seen = BTreeSet::new();
        for (index, box_) in self.places.iter().enumerate() {
            let place = box_.place;
            if !REQUIRED_PLACES.contains(&place) {
                return Err(table_error(
                    format!("places[{index}].place"),
                    format!("unexpected {}", place.key()),
                ));
            }
            if !seen.insert(place) {
                return Err(table_error(
                    format!("places[{index}].place"),
                    format!("duplicate {}", place.key()),
                ));
            }
        }
        for place in REQUIRED_PLACES {
            if !seen.contains(&place) {
                return Err(table_error("places", format!("missing {}", place.key())));
            }
        }
        Ok(())
    }

    fn validate_boxes(&self, deck: &Footprint) -> Result<(), TableLayoutError> {
        if self.window_box_size_m.iter().any(|&size| size <= 0) {
            return Err(table_error(
                "window_box_size_m",
                "dimensions must be positive",
            ));
        }
        let places = self
            .places
            .iter()
            .enumerate()
            .map(|(index, box_)| (format!("places[{index}]"), box_.centre_m, box_.size_m));
        let windows = self
            .window_boxes
            .iter()
            .enumerate()
            .map(|(index, &centre)| {
                (
                    format!("window_boxes[{index}]"),
                    centre,
                    self.window_box_size_m,
                )
            });
        let mut checked: Vec<(String, Footprint)> = Vec::new();
        for (field, centre, [width, depth, height]) in places.chain(windows) {
            if width <= 0 || depth <= 0 || height <= 0 {
                return Err(table_error(
                    format!("{field}.size_m"),
                    "dimensions must be positive",
                ));
            }
            let footprint = Footprint::centred(centre, [width, depth]);
            if !deck.contains(&footprint) {
                return Err(table_error(field, "footprint extends outside the deck"));
            }
            if let Some((other, _)) = checked.iter().find(|(_, other)| footprint.overlaps(other)) {
                return Err(table_error(field, format!("overlaps {other}")));
            }
            checked.push((field, footprint));
        }
        Ok(())
    }

    fn validate_hud_layout(&self) -> Result<(), TableLayoutError> {
        require_positive(&[
            ("hud.stack_flash_days", i32::from(self.hud.stack_flash_days)),
            ("lamp.segments", i32::from(self.lamp.segments)),
            ("vault.light.range_m", self.vault.light.range_m),
            ("watch_stair.steps", i32::from(self.watch_stair.steps)),
        ])?;
        if srgb(&self.vault.light.colour).is_none() {
            return Err(table_error("vault.light.colour", "expected #RRGGBB"));
        }
        self.vault.validate_cards()?;
        self.vault.validate_door()?;
        self.cradle.validate(self.place_box(Place::Cradle))?;
        self.tally_wall.validate(
            self.place_box(Place::TallyWall),
            self.tally_plaque.as_ref(),
            self.deck.top_alt_m,
        )?;
        self.fallow.validate(self.place_box(Place::WatchStair))?;
        self.validate_use_props()?;
        self.validate_known_places("event_places", &self.event_places)
    }

    /// Every use that is not a label has its Place here.
    fn validate_use_props(&self) -> Result<(), TableLayoutError> {
        let ids = &*BUILDABLE_USE_IDS;
        let is_label = |id: &str| {
            let prop = self.covenant_prop_entry(id);
            matches!(prop, Some(CovenantPropLayout::Label { .. }))
        };
        let required: Vec<&str> = ids
            .iter()
            .map(String::as_str)
            .filter(|id| !is_label(id))
            .collect();
        validate_ids("use_props", &self.use_props, &required)?;
        self.validate_known_places("use_props", &self.use_props)
    }

    fn validate_bench_scene(&self, deck: &Footprint) -> Result<(), TableLayoutError> {
        require_positive(&[
            ("ring.segments", i32::from(self.ring.segments)),
            ("ring.radius_m", self.ring.radius_m),
            ("ring.height_m", self.ring.height_m),
            ("kite.height_m", self.kite.height_m),
            ("kite.line_m", self.kite.line_m),
        ])?;
        if !deck.contains_point(self.kite.at_m) {
            return Err(table_error("kite.at_m", "must lie on the deck"));
        }
        if !deck.contains_point(self.case_centre_m()) {
            return Err(table_error(
                "case_offset_m",
                "the sealed case must lie on the deck",
            ));
        }
        Ok(())
    }

    fn validate_shelf_box(&self) -> Result<(), TableLayoutError> {
        if self.shelf_box_m.iter().any(|&size| size <= 0) {
            return Err(table_error("shelf_box_m", "dimensions must be positive"));
        }
        let [width, depth, _] = self.shelf_box_m;
        for plot in self.plots() {
            let [plot_width, plot_depth, _] = plot.size_m;
            let plot_footprint = Footprint::centred(plot.centre_m, [plot_width, plot_depth]);
            let shelf_footprint = Footprint::centred(plot.centre_m, [width, depth]);
            if !plot_footprint.contains(&shelf_footprint) {
                return Err(table_error(
                    "shelf_box_m",
                    format!("does not fit on {}", plot.place.key()),
                ));
            }
        }
        Ok(())
    }

    pub(super) fn plots(&self) -> impl Iterator<Item = &PlaceBox> {
        self.places
            .iter()
            .filter(|box_| matches!(box_.place, Place::Plot(_)))
    }

    /// Refuses a Table with a different number of Plots than `home.ron`'s `shelf.plots`.
    pub fn check_plot_count(&self, home_plots: u8) -> Result<(), TableLayoutError> {
        let table = self.plots().count();
        if table == usize::from(home_plots) {
            Ok(())
        } else {
            Err(TableLayoutError::PlotCount {
                table,
                home: home_plots,
            })
        }
    }

    /// Refuses the first of the data's `events` that has no Place on the Table.
    pub fn check_event_places(&self, events: &[ScriptedEvent]) -> Result<(), TableLayoutError> {
        let mut ids = events.iter().map(|event| event.id.as_str());
        match ids.find(|id| self.find_event_place(id).is_none()) {
            Some(id) => Err(table_error("event_places", format!("missing {id}"))),
            None => Ok(()),
        }
    }

    fn validate_known_places(
        &self,
        field: &str,
        anchors: &BTreeMap<String, Place>,
    ) -> Result<(), TableLayoutError> {
        for (id, &place) in anchors {
            self.validate_known_place(&format!("{field}[{id}]"), place)?;
        }
        Ok(())
    }

    fn validate_known_place(&self, field: &str, place: Place) -> Result<(), TableLayoutError> {
        if self.places.iter().any(|box_| box_.place == place) {
            Ok(())
        } else {
            Err(table_error(field, format!("unknown place {}", place.key())))
        }
    }

    /// The street walkers have a street to walk, and no rule leaves them still or countless.
    fn validate_walkers(&self) -> Result<(), TableLayoutError> {
        if self.stair_segments.is_empty() {
            return Err(table_error(
                "stair_segments",
                "the street walkers need at least one segment",
            ));
        }
        let rules = &self.walkers;
        for (field, value) in [
            ("count", u32::from(rules.count)),
            ("per_hall", u32::from(rules.per_hall)),
            ("speed_cm_s", rules.speed_cm_s),
            ("ramp_ticks", rules.ramp_ticks),
        ] {
            if value == 0 {
                return Err(table_error(format!("walkers.{field}"), "must be positive"));
            }
        }
        if rules.ramp_ticks > TICKS_PER_PHASE {
            return Err(table_error(
                "walkers.ramp_ticks",
                format!("must fit in a phase of {TICKS_PER_PHASE} ticks"),
            ));
        }
        let visible = &rules.visible;
        for (field, share_pm) in [
            ("dawn_pm", visible.dawn_pm),
            ("work_pm", visible.work_pm),
            ("commons_pm", visible.commons_pm),
            ("night_pm", visible.night_pm),
        ] {
            require_share(&format!("walkers.visible.{field}"), share_pm)?;
        }
        Ok(())
    }

    fn validate_life(&self) -> Result<(), TableLayoutError> {
        let life = &self.walkers.life;
        let LifeRules {
            heights,
            build_pm,
            build_share_pm,
            trips,
            activities,
            talk,
            ..
        } = life;
        let build_shares_pm = build_share_pm.in_order();
        for (field, sizes) in [
            ("household_size_pm", life.household_size_pm.as_slice()),
            ("group_size_pm", life.group_size_pm.as_slice()),
            ("build_share_pm", build_shares_pm.as_slice()),
        ] {
            if sizes.iter().map(|&share| u32::from(share)).sum::<u32>() != 1_000 {
                return Err(table_error(
                    format!("walkers.life.{field}"),
                    "shares must add up to 1000",
                ));
            }
        }
        require_positive(&[("walkers.life.people_scale", life.people_scale)])?;
        for (field, share_pm) in [
            ("child_pm", life.child_pm),
            ("dog_pm", life.dog_pm),
            ("mixed_party_pm", life.mixed_party_pm),
            ("trips.plaza_pm", trips.plaza_pm),
            ("trips.hall_pm", trips.hall_pm),
            ("activities.greet_pm", activities.greet_pm),
            ("activities.play_pm", activities.play_pm),
            ("talk.silence_pm", talk.silence_pm),
        ] {
            require_share(&format!("walkers.life.{field}"), share_pm)?;
        }
        if trips.plaza_pm + trips.hall_pm >= 1_000 {
            return Err(table_error(
                "walkers.life.trips.hall_pm",
                "must leave a share of the trips to the streets",
            ));
        }
        for (field, range) in [
            ("heights.adult_cm", heights.adult_cm),
            ("heights.child_cm", heights.child_cm),
            ("heights.dog_cm", heights.dog_cm),
            ("build_pm.slim", build_pm.slim),
            ("build_pm.usual", build_pm.usual),
            ("build_pm.broad", build_pm.broad),
            ("trips.pause_s", trips.pause_s),
            ("activities.stand_s", activities.stand_s),
            ("activities.greet_s", activities.greet_s),
            ("activities.play_s", activities.play_s),
            ("talk.turn_s", talk.turn_s),
            ("talk.gap_s", talk.gap_s),
        ] {
            if range[0] == 0 || range[0] > range[1] {
                return Err(table_error(
                    format!("walkers.life.{field}"),
                    "must be positive and in rising order",
                ));
            }
        }
        if life.child_near_m == 0 {
            return Err(table_error("walkers.life.child_near_m", "must be positive"));
        }
        if life.lag_m() >= MIN_STAGE_M {
            return Err(table_error(
                "walkers.life.trips.lag_cm",
                format!(
                    "times walkers.life.people_scale must stay under the shortest stage, \
                     {MIN_STAGE_M} m, so a whole file is on its way before its first row waits"
                ),
            ));
        }
        let [slim, usual, broad] = build_pm.in_order();
        if slim[1] > usual[0] || usual[1] > broad[0] {
            return Err(table_error(
                "walkers.life.build_pm",
                "slim, usual and broad must rise without overlapping",
            ));
        }
        Ok(())
    }

    fn validate_town_anchors(&self, deck: &Footprint) -> Result<(), TableLayoutError> {
        let plaza = &self.town_anchors.plaza;
        require_positive(&[("town_anchors.plaza.radius_m", plaza.radius_m)])?;
        let ground = Footprint::centred(plaza.centre_m, [plaza.radius_m.saturating_mul(2); 2]);
        if !deck.contains(&ground) {
            return Err(table_error(
                "town_anchors.plaza.centre_m",
                "the plaza must lie on the deck",
            ));
        }
        if play_spots(self, &Streets::of(self)).is_empty() {
            return Err(table_error(
                "town_anchors.plaza.radius_m",
                "leaves no room to play beside the streets",
            ));
        }
        for (index, door) in self.town_anchors.doors.iter().enumerate() {
            self.validate_door(&format!("town_anchors.doors[{index}]"), door)?;
        }
        Ok(())
    }

    /// The door belongs to a Place and leads into it.
    fn validate_door(&self, field: &str, door: &DoorLayout) -> Result<(), TableLayoutError> {
        let Some(place) = self
            .places
            .iter()
            .find(|box_| box_.place.key() == door.place)
        else {
            return Err(table_error(
                format!("{field}.place"),
                format!("unknown place {}", door.place),
            ));
        };
        for (name, point) in [
            ("approach_m", door.approach_m),
            ("sill_m", door.sill_m),
            ("inside_m", door.inside_m),
        ] {
            if !point.iter().all(|metres| metres.is_finite()) {
                return Err(table_error(format!("{field}.{name}"), "must be finite"));
            }
        }
        let is_indoors = |point: [f32; 2]| {
            (0..2).all(|axis| point[axis].abs() < place.size_m[axis] as f32 * 0.5)
        };
        if is_indoors(door.approach_m) {
            return Err(table_error(
                format!("{field}.approach_m"),
                "must be outside the Place's walls",
            ));
        }
        if !is_indoors(door.inside_m) {
            return Err(table_error(
                format!("{field}.inside_m"),
                "must be inside the Place's walls",
            ));
        }
        if !(0.0..360.0).contains(&door.facing_deg) {
            return Err(table_error(
                format!("{field}.facing_deg"),
                "must be from 0 up to 360",
            ));
        }
        Ok(())
    }

    /// One cloak colour for each faction, the hall crews' among them.
    fn validate_faction_colours(&self) -> Result<(), TableLayoutError> {
        let field = "faction_colours";
        let count = self.faction_colours.len();
        if count != FACTION_COUNT {
            return Err(table_error(
                field,
                format!("expected {FACTION_COUNT} entries, found {count}"),
            ));
        }
        if self.hall_crew_colour().is_none() {
            return Err(table_error(field, format!("missing {HALL_CREW_FACTION}")));
        }
        Ok(())
    }

    /// Every use a Month can build has a prop or a label that stands on the deck, here or in the
    /// built-in table, and the notice board stands there too.
    fn validate_covenant_props(&self, deck: &Footprint) -> Result<(), TableLayoutError> {
        let ids = &*BUILDABLE_USE_IDS;
        self.validate_prop_ids(ids)?;
        require_positive(&[("prop_label_height_m", self.prop_label_height_m)])?;
        for id in ids {
            let field = format!("covenant_props[{id}]");
            self.validate_covenant_prop(&field, self.covenant_prop(id), deck)?;
        }
        if !deck.contains_point(self.notice_board.at) {
            return Err(table_error("notice_board.at", "must lie on the deck"));
        }
        Ok(())
    }

    /// No use is left without a prop, and no prop is for an unknown use.
    fn validate_prop_ids(&self, ids: &BTreeSet<String>) -> Result<(), TableLayoutError> {
        if let Some(id) = ids.iter().find(|id| self.covenant_prop_entry(id).is_none()) {
            return Err(table_error("covenant_props", format!("missing {id}")));
        }
        if let Some(id) = self.covenant_props.keys().find(|id| !ids.contains(*id)) {
            return Err(table_error("covenant_props", format!("unexpected {id}")));
        }
        Ok(())
    }

    fn validate_covenant_prop(
        &self,
        field: &str,
        prop: &CovenantPropLayout,
        deck: &Footprint,
    ) -> Result<(), TableLayoutError> {
        match *prop {
            CovenantPropLayout::SeasonBoard { at, tiles } => {
                if !deck.contains_point(at) {
                    return Err(table_error(format!("{field}.at"), "must lie on the deck"));
                }
                if tiles == 0 {
                    return Err(table_error(format!("{field}.tiles"), "must be positive"));
                }
                Ok(())
            }
            CovenantPropLayout::FallowTrim {
                raised,
                step_m,
                number_at,
            } => {
                let islands = self.fallow.island_offsets_m.len();
                if raised == 0 || usize::from(raised) > islands {
                    return Err(table_error(
                        format!("{field}.raised"),
                        format!("must be between 1 and the {islands} Fallow islands"),
                    ));
                }
                if step_m == 0 {
                    return Err(table_error(format!("{field}.step_m"), "must be positive"));
                }
                self.validate_known_place(&format!("{field}.number_at"), number_at)
            }
            CovenantPropLayout::SeasonTables { over } => {
                self.validate_known_place(&format!("{field}.over"), Place::BenchHall(over))
            }
            CovenantPropLayout::Label { over } => {
                self.validate_known_place(&format!("{field}.over"), over)
            }
        }
    }
}

impl TallyWallLayout {
    fn validate(
        &self,
        slab: &PlaceBox,
        plaque: Option<&PlaceBox>,
        deck_alt_m: i32,
    ) -> Result<(), TableLayoutError> {
        let foot = |part: &PlaceBox| i64::from(deck_alt_m) * 100 + i64::from(part.foot_cm);
        let face = plaque.unwrap_or(slab);
        self.validate_names(face, foot(face))?;
        self.validate_library_marker(slab, foot(slab))
    }

    fn validate_library_marker(
        &self,
        slab: &PlaceBox,
        foot_alt_cm: i64,
    ) -> Result<(), TableLayoutError> {
        let [width, depth, height] = slab.size_m;
        let top = Footprint::centred(slab.centre_m, [width, depth]);
        let [x, y, alt] = self.library_marker.map(i64::from);
        let over_the_slab = (top.min[0]..=top.max[0]).contains(&(x * 2))
            && (top.min[1]..=top.max[1]).contains(&(y * 2))
            && alt * 100 > foot_alt_cm + i64::from(height) * 100;
        if over_the_slab {
            Ok(())
        } else {
            Err(table_error(
                "tally_wall.library_marker",
                "the marker must stand over the slab",
            ))
        }
    }

    fn validate_names(&self, slab: &PlaceBox, foot_alt_cm: i64) -> Result<(), TableLayoutError> {
        let field = "tally_wall.name_points";
        if self.name_points.len() != 9 {
            return Err(table_error(field, "expected nine name points"));
        }
        let [width, depth, height] = slab.size_m;
        let face = Footprint::centred(slab.centre_m, [width, depth]);
        let top_alt_cm = foot_alt_cm + i64::from(height) * 100;
        let altitude_cm = |index: usize| i64::from(self.name_points[index][2]) * 100;
        for (index, &[x, y, _]) in self.name_points.iter().enumerate() {
            let x = i64::from(x) * 2;
            if !(face.min[0]..=face.max[0]).contains(&x)
                || i64::from(y) * 2 != face.max[1]
                || !(foot_alt_cm..=top_alt_cm).contains(&altitude_cm(index))
            {
                return Err(table_error(
                    format!("{field}[{index}]"),
                    "point must lie on the slab's south face",
                ));
            }
        }
        let span_cm = top_alt_cm - foot_alt_cm - 600;
        if altitude_cm(0) != top_alt_cm - 300
            || altitude_cm(8) != foot_alt_cm + 300
            || span_cm <= 0
            || (0..8).any(|index| (altitude_cm(index) - altitude_cm(index + 1)) * 8 != span_cm)
        {
            return Err(table_error(
                field,
                "altitudes must descend evenly from 3 m below the top to 3 m above the foot",
            ));
        }
        Ok(())
    }
}

impl VaultLayout {
    fn validate_cards(&self) -> Result<(), TableLayoutError> {
        for (index, [_, _, up]) in self.card_offsets.iter().enumerate() {
            if *up <= 0 {
                return Err(table_error(
                    format!("vault.card_offsets[{index}]"),
                    "a card must hang above the deck",
                ));
            }
        }
        if self.card_offsets[0] == self.card_offsets[1] {
            return Err(table_error(
                "vault.card_offsets",
                "the two cards must hang apart",
            ));
        }
        Ok(())
    }

    fn validate_door(&self) -> Result<(), TableLayoutError> {
        if self.door_size_m.iter().any(|&size| size <= 0) {
            return Err(table_error(
                "vault.door_size_m",
                "dimensions must be positive",
            ));
        }
        Ok(())
    }
}

impl CradleLayout {
    /// The rigs fill whole columns from the left, and the door stands on the Cradle's footprint;
    /// its edge counts as inside.
    fn validate(&self, cradle: &PlaceBox) -> Result<(), TableLayoutError> {
        if self.rig_cols == 0 {
            return Err(table_error("cradle.rig_cols", "must be positive"));
        }
        let [width, depth, _] = cradle.size_m;
        if !Footprint::centred(cradle.centre_m, [width, depth]).contains_point(self.door) {
            return Err(table_error(
                "cradle.door",
                "must lie on the Cradle's footprint",
            ));
        }
        Ok(())
    }

    fn rows(&self) -> u8 {
        self.rigs.div_ceil(self.rig_cols)
    }
}

/// The Cradle's `rigs` box rigs as map points (east, south) on a grid of `rig_cols` columns, each
/// at the centre of its cell inside `place_box(Place::Cradle)`, row by row from the north west.
pub fn cradle_rigs(layout: &TableLayout) -> Vec<[f32; 2]> {
    let cradle = &layout.cradle;
    let place = layout.place_box(Place::Cradle);
    let [width, depth] = [place.size_m[0], place.size_m[1]].map(|metres| metres as f32);
    let [east, south] = place.centre_m.map(|metres| metres as f32);
    let cell = [
        width / f32::from(cradle.rig_cols),
        depth / f32::from(cradle.rows().max(1)),
    ];
    (0..cradle.rigs)
        .map(|index| {
            let (column, row) = (index % cradle.rig_cols, index / cradle.rig_cols);
            [
                east - width * 0.5 + (f32::from(column) + 0.5) * cell[0],
                south - depth * 0.5 + (f32::from(row) + 0.5) * cell[1],
            ]
        })
        .collect()
}

impl FallowLayout {
    /// The amber ring's radius: how far the flagships' ring points lie from `spot_m`.
    pub fn ring_radius_m(&self) -> f32 {
        (self.squared_distance_m(self.flagships[0].ring) as f32).sqrt()
    }

    /// In `i128`, so that no pair of `i32` points can overflow it.
    fn squared_distance_m(&self, point_m: [i32; 2]) -> i128 {
        (0..2)
            .map(|axis| (i128::from(point_m[axis]) - i128::from(self.spot_m[axis])).pow(2))
            .sum()
    }

    /// Both ring points lie on one ring round the islands, and each rim point outside it.
    fn validate_flagships(&self) -> Result<(), TableLayoutError> {
        let ring_squared = self.squared_distance_m(self.flagships[0].ring);
        if self.squared_distance_m(self.flagships[1].ring) != ring_squared {
            return Err(table_error(
                "fallow.flagships[1].ring",
                "must lie as far from fallow.spot_m as fallow.flagships[0].ring",
            ));
        }
        if !self.ring_encloses_the_islands(ring_squared) {
            return Err(table_error(
                "fallow.flagships[0].ring",
                "the ring must enclose the Fallow islands",
            ));
        }
        for (index, flagship) in self.flagships.iter().enumerate() {
            if self.squared_distance_m(flagship.rim) <= ring_squared {
                return Err(table_error(
                    format!("fallow.flagships[{index}].rim"),
                    "must lie outside the ring",
                ));
            }
        }
        Ok(())
    }

    /// Every island corner lies inside the ring. Doubled metres keep half-metre corners exact.
    fn ring_encloses_the_islands(&self, ring_squared: i128) -> bool {
        let [width, depth, _] = self.island_size_m.map(i128::from);
        self.island_offsets_m.iter().all(|&[east, south]| {
            let (east, south) = (i128::from(east) * 2, i128::from(south) * 2);
            [(-1_i128, -1_i128), (-1, 1), (1, -1), (1, 1)]
                .iter()
                .all(|&(x, y)| {
                    let (corner_east, corner_south) = (east + x * width, south + y * depth);
                    corner_east.pow(2) + corner_south.pow(2) < ring_squared * 4
                })
        })
    }

    fn validate(&self, watch_stair: &PlaceBox) -> Result<(), TableLayoutError> {
        if self.spot_m[0] <= watch_stair.centre_m[0] {
            return Err(table_error(
                "fallow.spot_m",
                "must lie east of the Watch Stair",
            ));
        }
        if self.island_offsets_m.len() != 7 {
            return Err(table_error(
                "fallow.island_offsets_m",
                "expected seven island offsets",
            ));
        }
        let mut offsets = BTreeSet::new();
        for (index, &offset) in self.island_offsets_m.iter().enumerate() {
            if !offsets.insert(offset) {
                return Err(table_error(
                    format!("fallow.island_offsets_m[{index}]"),
                    "duplicate island offset",
                ));
            }
            if (0..2).any(|axis| self.spot_m[axis].checked_add(offset[axis]).is_none()) {
                return Err(table_error(
                    format!("fallow.island_offsets_m[{index}]"),
                    "island centre exceeds the coordinate range",
                ));
            }
        }
        if self.island_size_m.iter().any(|&size| size <= 0) {
            return Err(table_error(
                "fallow.island_size_m",
                "dimensions must be positive",
            ));
        }
        validate_zoom("fallow.view_distance_m", self.view_distance_m)?;
        self.validate_flagships()
    }
}

impl TableCamera {
    /// Low and high focus corners in world metres, ordered by `validate`.
    pub fn focus_corners(&self) -> [[f32; 2]; 2] {
        self.bounds_m
            .map(|corner| corner.map(|metres| metres as f32))
    }

    fn validate(&self, deck: &Footprint, fallow_spot_m: [i32; 2]) -> Result<(), TableLayoutError> {
        let [min_m, max_m] = self.bounds_m;
        if (0..2).any(|axis| min_m[axis] > max_m[axis]) {
            return Err(table_error("camera.bounds_m", "bounds must be ordered"));
        }
        for (index, corner) in self.bounds_m.into_iter().enumerate() {
            if !deck.contains_point(corner) {
                return Err(table_error(
                    format!("camera.bounds_m[{index}]"),
                    "corner is outside the deck",
                ));
            }
        }
        if !(0..2).all(|axis| (min_m[axis]..=max_m[axis]).contains(&self.start_focus_m[axis])) {
            return Err(table_error(
                "camera.start_focus_m",
                "must lie within camera.bounds_m",
            ));
        }
        validate_zoom("camera.start_distance_m", self.start_distance_m)?;
        let [watch_min, watch_max] = self.watch_bounds_m;
        if (0..2).any(|axis| {
            watch_min[axis] > min_m[axis]
                || watch_max[axis] < max_m[axis]
                || !(watch_min[axis]..=watch_max[axis]).contains(&fallow_spot_m[axis])
        }) {
            return Err(table_error(
                "camera.watch_bounds_m",
                "must enclose camera.bounds_m and fallow.spot_m",
            ));
        }
        Ok(())
    }
}

fn validate_zoom(field: &str, distance_m: i32) -> Result<(), TableLayoutError> {
    if !(MIN_TABLE_ZOOM_M..=MAX_TABLE_ZOOM_M).contains(&distance_m) {
        return Err(table_error(
            field,
            format!("must be between {MIN_TABLE_ZOOM_M} and {MAX_TABLE_ZOOM_M} metres"),
        ));
    }
    Ok(())
}

/// `entries` names exactly the ids in `required`.
fn validate_ids<V>(
    field: &str,
    entries: &BTreeMap<String, V>,
    required: &[&str],
) -> Result<(), TableLayoutError> {
    if let Some(id) = required.iter().find(|id| !entries.contains_key(**id)) {
        return Err(table_error(field, format!("missing {id}")));
    }
    if let Some(id) = entries.keys().find(|id| !required.contains(&id.as_str())) {
        return Err(table_error(field, format!("unexpected {id}")));
    }
    Ok(())
}

fn require_positive(fields: &[(&str, i32)]) -> Result<(), TableLayoutError> {
    for &(field, value) in fields {
        if value <= 0 {
            return Err(table_error(field, "must be positive"));
        }
    }
    Ok(())
}

fn require_share(field: &str, share_pm: u16) -> Result<(), TableLayoutError> {
    if share_pm > 1_000 {
        return Err(table_error(field, "must be at most 1000"));
    }
    Ok(())
}

fn table_error(field: impl Into<String>, message: impl Into<String>) -> TableLayoutError {
    TableLayoutError::InvalidField {
        field: field.into(),
        message: message.into(),
    }
}

pub fn parse_table(text: &str) -> Result<TableLayout, TableLayoutError> {
    let table: TableLayout = ron::from_str(text).map_err(TableLayoutError::Parse)?;
    table.validate()?;
    Ok(table)
}

pub fn builtin_table() -> TableLayout {
    parse_table(TABLE_RON).unwrap_or_else(|error| panic!("{error}"))
}

// Only isolated tests exercise the original fixture and its validation errors.
#[cfg(test)]
pub(super) fn load_table(dir: Option<&std::path::Path>) -> Result<TableLayout, TableLayoutError> {
    let Some(dir) = dir else {
        return parse_table(TABLE_RON);
    };
    let path = dir.join("home/table.ron");
    let text =
        std::fs::read_to_string(&path).map_err(|source| TableLayoutError::Read { path, source })?;
    parse_table(&text)
}

pub fn table_orbit(layout: &TableLayout) -> Orbit {
    let deck = &layout.deck;
    let camera_layout = &layout.camera;
    let start_focus_m = camera_layout.start_focus_m.map(|metres| metres as f32);
    let mut orbit = camera::start_orbit(&DeckRect {
        island: IslandId(0), // start_orbit only reads the centre and altitude.
        centre: start_focus_m,
        half: deck.size_m.map(|metres| metres as f32 / 2.0),
        alt: layout.ground_height_m(start_focus_m),
    });
    orbit.distance = camera_layout.start_distance_m as f32;
    orbit.min_distance = MIN_TABLE_ZOOM_M as f32;
    orbit.max_distance = MAX_TABLE_ZOOM_M as f32;
    orbit.min_pitch = 12.0_f32.to_radians();
    orbit.max_pitch = 86.0_f32.to_radians();
    orbit.focus_bounds = Some(camera::CameraBounds::table(layout).corners());
    orbit
}

/// How far a slide from the dawn of `from_day` to the dawn of `to_day` has gone at `tick`, in
/// thousandths: 0 before it starts, 1000 once it ends, linear between, truncated. A slide that
/// ends on or before its start day is already over.
pub fn slide_pm(tick: HomeTick, from_day: Day, to_day: Day) -> u32 {
    if from_day >= to_day {
        return 1_000;
    }
    let (start, end) = (dawn_of(from_day), dawn_of(to_day));
    let elapsed = u64::from(tick.clamp(start, end) - start);
    let span = u64::from(end - start);
    u32::try_from(elapsed * 1_000 / span).expect("a slide's thousandths fit in u32")
}

/// The point `pm` thousandths of the way from `rim` to `ring`.
pub fn slide_point(rim: [f32; 2], ring: [f32; 2], pm: u32) -> [f32; 2] {
    let fraction = pm as f32 / 1_000.0;
    [0, 1].map(|axis| rim[axis] + (ring[axis] - rim[axis]) * fraction)
}

/// Centre, length and yaw for a strip whose long axis is +X in its local frame.
pub fn segment_pose(a: [i32; 2], b: [i32; 2]) -> ([f32; 2], f32, f32) {
    let centre = [0, 1].map(|axis| (i64::from(a[axis]) + i64::from(b[axis])) as f32 * 0.5);
    let [dx, dy] = [0, 1].map(|axis| (i64::from(b[axis]) - i64::from(a[axis])) as f32);
    // Map south is world +Z. Positive yaw about +Y turns +X toward -Z.
    (centre, dx.hypot(dy), -dy.atan2(dx))
}

#[cfg(test)]
mod tests {
    use bevy::{
        camera::CameraProjection,
        prelude::{PerspectiveProjection, Transform, Vec2, Vec3},
    };

    use super::*;

    #[test]
    fn the_builtin_table_is_1200_by_800_at_1600_m() {
        let table = builtin_table();
        assert_eq!(table.deck.size_m, [1_200, 800]); // V2 L1519
        assert_eq!(table.deck.top_alt_m, 1_600); // V2 L442
        assert_eq!(table.deck.thickness_m, 40);
    }

    #[test]
    fn the_builtin_table_has_40_window_boxes_12_segments_and_6_silhouettes() {
        let table = builtin_table();
        assert_eq!(table.window_boxes.len(), 40); // V2 L1519
        assert_eq!(table.stair_segments.len(), 12); // V2 L1519
        assert_eq!(table.silhouettes.len(), 6); // V2 L462
    }

    #[test]
    fn the_builtin_table_has_one_box_per_place() {
        let table = builtin_table();
        assert_eq!(table.places.len(), 11);
        for place in REQUIRED_PLACES {
            assert_eq!(
                table
                    .places
                    .iter()
                    .filter(|box_| box_.place == place)
                    .count(),
                1
            );
        }
        assert_eq!(
            table.place_box(Place::BenchHall(BenchId(0))).centre_m,
            [-60, 270]
        );
        assert_eq!(
            table.place_box(Place::BenchHall(BenchId(1))).centre_m,
            [150, 270]
        );
    }

    #[test]
    fn the_builtin_places_stand_on_the_root_with_their_labels_at_the_roof() {
        for box_ in &builtin_table().places {
            assert_eq!(
                (box_.foot_cm, box_.label_cm),
                (0, 0),
                "{}",
                box_.place.key()
            );
        }
    }

    #[test]
    fn a_raised_tally_wall_counts_its_names_from_its_foot() {
        let size = "size_m: (100, 12, 30)";
        let raised = TABLE_RON.replace(size, &format!("{size}, foot_cm: 1000, label_cm: 250"));
        let error = parse_table(&raised).unwrap_err().to_string();
        assert!(error.contains("tally_wall.name_points"), "{error}");

        let names_raised = (1_603..=1_627).step_by(3).fold(raised, |table, alt_m| {
            table.replace(
                &format!("(-180, 46, {alt_m})"),
                &format!("(-180, 46, {})", alt_m + 10),
            )
        });
        let table = parse_table(&names_raised).unwrap();
        let wall = table.place_box(Place::TallyWall);
        assert_eq!(table.foot_alt_m(wall), 1_610.0);
        assert_eq!(wall.label_cm, 250);
    }

    #[test]
    fn a_raised_place_lifts_its_roof_and_its_label_stands_over_the_roof() {
        let raised = PlaceBox {
            place: Place::Vault,
            centre_m: [0, 0],
            size_m: [60, 50, 20],
            foot_cm: 1_000,
            label_cm: 250,
        };
        let table = builtin_table();
        assert_eq!(table.roof_alt_m(&raised), 1_630.0);
        assert_eq!(table.label_alt_m(&raised), 1_632.5);
    }

    #[test]
    fn a_window_box_has_its_roof_over_the_street_it_stands_on() {
        let mut table = builtin_table();
        let first_window = table.window_boxes[0];
        table.street_grid = Some(StreetGrid::new(first_window, 1, &[Some(7.5)]).unwrap());
        let window_roofs: Vec<[f32; 2]> = table
            .roofs()
            .skip(table.places.len())
            .map(|roof| [roof.foot_alt_m, roof.alt_m])
            .collect();
        assert_eq!(window_roofs[0], [1_607.5, 1_617.5]);
        assert_eq!(window_roofs[1], [1_600.0, 1_610.0]);
    }

    #[test]
    fn a_built_shelf_stands_on_its_plot_with_its_own_walls() {
        // The Plot is 60 by 40 by 1 m round (-200, 330).
        let house = Extent {
            west_m: 19.9,
            north_m: 4.0,
            east_m: 19.9,
            south_m: 16.0,
            height_m: 8.5,
        };
        let roof = builtin_table().built_shelf_roof(PlotId(0), house);
        assert_eq!([roof.foot_alt_m, roof.alt_m], [1_601.0, 1_609.5]);
        assert_eq!(roof.outside_m([-220.0, 346.0]), 0.0);
        assert_eq!(roof.outside_m([-223.0, 322.0]), 5.0);
    }

    #[test]
    fn the_vault_door_and_the_prop_label_height_come_from_the_table() {
        let table = builtin_table();
        assert_eq!(table.vault.door_size_m, [10, 1, 14]);
        assert_eq!(table.prop_label_height_m, 70);
        for (original, replacement, field) in [
            (
                "door_size_m: (10, 1, 14)",
                "door_size_m: (10, 0, 14)",
                "vault.door_size_m",
            ),
            (
                "prop_label_height_m: 70",
                "prop_label_height_m: 0",
                "prop_label_height_m",
            ),
        ] {
            let error = parse_table(&TABLE_RON.replacen(original, replacement, 1))
                .unwrap_err()
                .to_string();
            assert!(
                error.starts_with(&format!("table.ron: {field}:")),
                "{error}"
            );
        }
    }

    #[test]
    fn the_opening_view_looks_at_the_ground_under_its_focus() {
        let mut table = builtin_table();
        let street = StreetGrid::new(table.camera.start_focus_m, 1, &[Some(7.5)]).unwrap();
        table.street_grid = Some(street);
        assert_eq!(table_orbit(&table).focus, [0.0, 1_607.5, 200.0]);
    }

    #[test]
    fn place_keys_number_halls_from_1() {
        assert_eq!(Place::WeighHouse.key(), "weigh_house");
        assert_eq!(Place::BenchHall(BenchId(0)).key(), "bench_hall_1");
        assert_eq!(Place::BenchHall(BenchId(1)).key(), "bench_hall_2");
        assert_eq!(Place::WatchStair.key(), "watch_stair");
    }

    #[test]
    fn plot_keys_are_numbered_from_one() {
        assert_eq!(Place::Plot(PlotId(0)).key(), "plot_1");
        assert_eq!(Place::Plot(PlotId(1)).key(), "plot_2");
        assert_eq!(Place::Plot(PlotId(u8::MAX)).key(), "plot_256");
        let table = builtin_table();
        for plot in [PlotId(0), PlotId(1)] {
            let boxes = table
                .places
                .iter()
                .filter(|box_| box_.place == Place::Plot(plot))
                .count();
            assert_eq!(boxes, 1, "{}", Place::Plot(plot).key());
        }
    }

    #[test]
    fn the_two_plots_are_flat_grey_boxes() {
        let table = builtin_table();
        let first = table.place_box(Place::Plot(PlotId(0)));
        let second = table.place_box(Place::Plot(PlotId(1)));
        assert_eq!((first.centre_m, first.size_m), ([-200, 330], [60, 40, 1])); // V2 L1528
        assert_eq!((second.centre_m, second.size_m), ([40, 340], [60, 40, 1]));
    }

    #[test]
    fn every_box_and_segment_end_is_on_the_deck_and_no_boxes_overlap() {
        let table = builtin_table();
        let deck = Footprint::centred([0, 0], table.deck.size_m);
        table.validate_boxes(&deck).unwrap();
        for (index, segment) in table.stair_segments.iter().enumerate() {
            for (end, point) in segment.iter().enumerate() {
                assert!(
                    deck.contains_point(*point),
                    "stair_segments[{index}][{end}]"
                );
            }
        }
    }

    #[test]
    fn a_box_off_the_table_is_refused_naming_it() {
        for (original, replacement, field) in [
            ("(-180, -370)", "(700, -370)", "window_boxes[3]"),
            ("(-180, -370)", "(595, -370)", "window_boxes[3]"),
            // The centre is on the deck but the footprint crosses the east rim.
            ("(520, -250)", "(561, -250)", "places[8]"),
            ("(420, 20)", "(601, 20)", "stair_segments[11][1]"),
        ] {
            let error = parse_table(&TABLE_RON.replace(original, replacement)).unwrap_err();
            assert!(
                matches!(&error, TableLayoutError::InvalidField { field: name, .. } if name == field),
                "{error}"
            );
            assert!(
                error
                    .to_string()
                    .starts_with(&format!("table.ron: {field}:")),
                "{error}"
            );
        }
    }

    #[test]
    fn overlapping_boxes_are_refused_across_box_types() {
        for (original, replacement, earlier, later) in [
            ("(520, -250)", "(40, -60)", "places[0]", "places[8]"),
            ("(-180, -370)", "(40, -60)", "places[0]", "window_boxes[3]"),
            (
                "(-180, -370)",
                "(-300, -370)",
                "window_boxes[2]",
                "window_boxes[3]",
            ),
        ] {
            let error = parse_table(&TABLE_RON.replace(original, replacement)).unwrap_err();
            assert_eq!(
                error.to_string(),
                format!("table.ron: {later}: overlaps {earlier}")
            );
        }
    }

    #[test]
    fn odd_footprints_keep_their_half_metre_edges() {
        let deck = Footprint::centred([0, 0], [1_200, 800]);
        let at_edge = Footprint::centred([600, 0], [1, 1]);
        let just_inside = Footprint::centred([599, 0], [1, 1]);
        let touching = Footprint::centred([598, 0], [1, 1]);
        assert!(!deck.contains(&at_edge));
        assert!(deck.contains(&just_inside));
        assert!(!just_inside.overlaps(&touching));
    }

    #[test]
    fn duplicate_missing_and_unknown_places_are_refused() {
        let duplicate = TABLE_RON.replace("BenchHall(1)", "BenchHall(0)");
        assert_eq!(
            parse_table(&duplicate).unwrap_err().to_string(),
            "table.ron: places[6].place: duplicate bench_hall_1"
        );
        assert_eq!(
            parse_table(&without_lines_containing("BenchHall(1)"))
                .unwrap_err()
                .to_string(),
            "table.ron: places: missing bench_hall_2"
        );
        let unknown = TABLE_RON.replace("BenchHall(1)", "BenchHall(2)");
        assert_eq!(
            parse_table(&unknown).unwrap_err().to_string(),
            "table.ron: places[6].place: unexpected bench_hall_3"
        );
    }

    fn without_lines_containing(needle: &str) -> String {
        TABLE_RON
            .lines()
            .filter(|line| !line.contains(needle))
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn both_plots_are_required_and_no_third_is_allowed() {
        assert_eq!(
            parse_table(&without_lines_containing("Plot(0)"))
                .unwrap_err()
                .to_string(),
            "table.ron: places: missing plot_1"
        );
        assert_eq!(
            parse_table(&without_lines_containing("Plot(1)"))
                .unwrap_err()
                .to_string(),
            "table.ron: places: missing plot_2"
        );
        assert_eq!(
            parse_table(&TABLE_RON.replace("Plot(1)", "Plot(0)"))
                .unwrap_err()
                .to_string(),
            "table.ron: places[10].place: duplicate plot_1"
        );
        assert_eq!(
            parse_table(&TABLE_RON.replace("Plot(1)", "Plot(2)"))
                .unwrap_err()
                .to_string(),
            "table.ron: places[10].place: unexpected plot_3"
        );
    }

    #[test]
    fn an_unknown_key_in_table_ron_is_refused() {
        let error =
            parse_table(&TABLE_RON.replace("thickness_m: 40", "thickness: 40")).unwrap_err();
        assert!(
            matches!(
                &error,
                TableLayoutError::Parse(source)
                    if matches!(&source.code, ron::Error::NoSuchStructField { found, .. } if found == "thickness")
            ),
            "{error}"
        );
        let message = error.to_string();
        assert!(message.starts_with("table.ron: (parse):"), "{error}");
        assert!(message.contains("thickness"), "{error}");
    }

    #[test]
    fn the_camera_start_is_inside_its_bounds_and_its_zoom_range() {
        let camera = builtin_table().camera;
        assert_eq!(camera.bounds_m, [[-600, -400], [600, 400]]);
        assert_eq!(camera.start_focus_m, [0, 200]);
        assert_eq!(camera.start_distance_m, 970);
        assert!(parse_table(&TABLE_RON.replace("(600, 400)", "(600, 200)")).is_ok());
        for (original, replacement, field) in [
            ("(600, 400)", "(601, 400)", "camera.bounds_m[1]"),
            (
                "((-600, -400), (600, 400))",
                "((600, 400), (-600, -400))",
                "camera.bounds_m",
            ),
            (
                "start_focus_m: (0, 200)",
                "start_focus_m: (0, 401)",
                "camera.start_focus_m",
            ),
            ("(600, 400)", "(600, 199)", "camera.start_focus_m"),
            (
                "start_distance_m: 970",
                "start_distance_m: 4",
                "camera.start_distance_m",
            ),
            (
                "start_distance_m: 970",
                "start_distance_m: 2401",
                "camera.start_distance_m",
            ),
        ] {
            let error = parse_table(&TABLE_RON.replace(original, replacement)).unwrap_err();
            assert!(
                error
                    .to_string()
                    .starts_with(&format!("table.ron: {field}:")),
                "{error}"
            );
        }
    }

    #[test]
    fn the_builtin_table_has_the_m11_anchors_and_numbers() {
        let table = builtin_table();
        assert_eq!(table.hud.stack_flash_days, 3);
        assert_eq!(table.lamp.segments, 30);
        assert_eq!(table.watch_stair.steps, 4);
        assert_eq!(table.vault.light.colour, "#FFD9A0");
        assert_eq!(table.vault.light.range_m, 60);
        assert_eq!(
            table.tally_wall.name_points,
            [1627, 1624, 1621, 1618, 1615, 1612, 1609, 1606, 1603].map(|alt| [-180, 46, alt])
        );
        assert_eq!(table.tally_wall.library_marker, [-180, 40, 1690]);
        assert_eq!(table.fallow.island_offsets_m.len(), 7);
        assert_eq!(
            table.use_props,
            BTreeMap::from([
                ("PLA-2c.People".to_owned(), Place::WeighHouse),
                ("PLA-2c.Planet".to_owned(), Place::WatchStair),
                ("PLA-2c.Science".to_owned(), Place::BenchHall(BenchId(0))),
            ])
        );
        for (event, place) in [
            ("proof-hall-failure", Place::BenchHall(BenchId(0))),
            ("fever-on-a-terrace", Place::WeighHouse),
            ("mist-net-tear", Place::WatchStair),
            ("lantern-bloom", Place::WatchStair),
            ("old-script-found", Place::Vault),
        ] {
            assert_eq!(table.event_place(event), place, "{event}");
        }
        let [min, max] = table.camera.watch_bounds_m;
        for point in table
            .camera
            .bounds_m
            .into_iter()
            .chain([table.fallow.spot_m])
        {
            assert!((0..2).all(|axis| (min[axis]..=max[axis]).contains(&point[axis])));
        }
    }

    #[test]
    fn m11_layout_fields_are_required_and_deny_unknown_fields() {
        for (original, replacement, field) in [
            ("hud: (stack_flash_days: 3),", "", "hud"),
            ("light: (colour:", "glow: (colour:", "glow"),
            ("view_distance_m: 360,", "", "view_distance_m"),
            (
                "watch_bounds_m: ((-600, -400), (1500, 400)),",
                "",
                "watch_bounds_m",
            ),
            ("library_marker: (-180, 40, 1690),", "", "library_marker"),
        ] {
            let error = parse_table(&TABLE_RON.replacen(original, replacement, 1))
                .unwrap_err()
                .to_string();
            assert!(error.starts_with("table.ron: (parse):"), "{error}");
            assert!(error.contains(field), "{error}");
        }
    }

    #[test]
    fn malformed_m11_values_name_their_field() {
        for (original, replacement, field) in [
            (
                "stack_flash_days: 3",
                "stack_flash_days: 0",
                "hud.stack_flash_days",
            ),
            ("segments: 30", "segments: 0", "lamp.segments"),
            ("steps: 4", "steps: 0", "watch_stair.steps"),
            ("#FFD9A0", "#FFD9AZ", "vault.light.colour"),
            ("range_m: 60", "range_m: 0", "vault.light.range_m"),
            ("(-180, 46, 1627),", "", "tally_wall.name_points"),
            (
                "(-180, 46, 1627)",
                "(-180, 34, 1627)",
                "tally_wall.name_points[0]",
            ),
            (
                "(-180, 46, 1624)",
                "(-180, 46, 1625)",
                "tally_wall.name_points",
            ),
            (
                "(-180, 40, 1690)",
                "(-180, 40, 1630)",
                "tally_wall.library_marker",
            ),
            (
                "(-180, 40, 1690)",
                "(-180, 47, 1690)",
                "tally_wall.library_marker",
            ),
            (
                "spot_m: (1500, -250)",
                "spot_m: (500, -250)",
                "fallow.spot_m",
            ),
            (", (0, 41)", "", "fallow.island_offsets_m"),
            ("(0, 41)", "(-120, 0)", "fallow.island_offsets_m[6]"),
            (
                "island_size_m: (24, 24, 8)",
                "island_size_m: (24, 24, 0)",
                "fallow.island_size_m",
            ),
            (
                "view_distance_m: 360",
                "view_distance_m: 2401",
                "fallow.view_distance_m",
            ),
            ("(1500, 400)", "(1499, 400)", "camera.watch_bounds_m"),
            (
                "watch_bounds_m: ((-600, -400)",
                "watch_bounds_m: ((-599, -400)",
                "camera.watch_bounds_m",
            ),
            ("(1500, 400)", "(1500, -401)", "camera.watch_bounds_m"),
        ] {
            let error = parse_table(&TABLE_RON.replacen(original, replacement, 1)).unwrap_err();
            assert!(
                error
                    .to_string()
                    .starts_with(&format!("table.ron: {field}:")),
                "{error}"
            );
        }
    }

    #[test]
    fn m11_place_maps_require_ids_and_existing_destinations() {
        for (original, replacement, field, reason) in [
            (
                "\"PLA-2c.People\": WeighHouse,",
                "",
                "use_props",
                "missing PLA-2c.People",
            ),
            (
                "\"PLA-2c.Science\": BenchHall(0)",
                "\"PLA-2c.Science\": BenchHall(2)",
                "use_props[PLA-2c.Science]",
                "unknown place bench_hall_3",
            ),
            (
                "\"old-script-found\": Vault,",
                "\"old-script-found\": BenchHall(2),",
                "event_places[old-script-found]",
                "unknown place bench_hall_3",
            ),
        ] {
            let error = parse_table(&TABLE_RON.replacen(original, replacement, 1)).unwrap_err();
            assert_eq!(error.to_string(), format!("table.ron: {field}: {reason}"));
        }
    }

    #[test]
    fn the_builtin_table_has_the_m13_covenant_props_and_notice_board() {
        let table = builtin_table();
        assert_eq!(
            table.covenant_props,
            BTreeMap::from([
                (
                    "PLA-2c.People".to_owned(),
                    CovenantPropLayout::SeasonBoard {
                        at: [125, -60],
                        tiles: 30
                    }
                ),
                (
                    "PLA-2c.Planet".to_owned(),
                    CovenantPropLayout::FallowTrim {
                        raised: 3,
                        step_m: 20,
                        number_at: Place::WatchStair
                    }
                ),
                (
                    "PLA-2c.Science".to_owned(),
                    CovenantPropLayout::SeasonTables { over: BenchId(0) }
                ),
                (
                    "PLA-2d.Planet".to_owned(),
                    CovenantPropLayout::Label { over: Place::Vault }
                ),
                (
                    "PLA-2d.Science".to_owned(),
                    CovenantPropLayout::Label {
                        over: Place::BenchHall(BenchId(0))
                    }
                ),
                (
                    "PLA-2d.War".to_owned(),
                    CovenantPropLayout::Label {
                        over: Place::WatchStair
                    }
                ),
            ])
        );
        assert_eq!(table.notice_board, NoticeBoardLayout { at: [-45, -60] });
    }

    #[test]
    fn a_table_without_labels_takes_them_from_the_built_in_table() {
        let mut city = builtin_table();
        city.covenant_props
            .retain(|_, prop| !matches!(prop, CovenantPropLayout::Label { .. }));
        city.validate().unwrap();
        assert_eq!(city.use_place("PLA-2d.War"), Place::WatchStair);
        assert_eq!(
            city.use_place("PLA-2d.Science"),
            Place::BenchHall(BenchId(0))
        );
        assert_eq!(city.use_place("PLA-2d.Planet"), Place::Vault);
        assert_eq!(city.use_place("PLA-2c.People"), Place::WeighHouse);
    }

    #[test]
    fn a_use_with_a_place_in_neither_table_is_refused() {
        let mut ids = BUILDABLE_USE_IDS.clone();
        ids.insert("PLA-2d.Nowhere".to_owned());
        let error = builtin_table().validate_prop_ids(&ids).unwrap_err();
        assert_eq!(
            error.to_string(),
            "table.ron: covenant_props: missing PLA-2d.Nowhere"
        );
    }

    #[test]
    fn m13_layout_fields_are_required_and_deny_unknown_fields() {
        for (original, replacement, field) in [
            ("notice_board: (at: (-45, -60)),", "", "notice_board"),
            ("SeasonTables(over: 0)", "SeasonTables(above: 0)", "above"),
            ("SeasonBoard(at:", "NoticeBoard(at:", "NoticeBoard"),
        ] {
            let error = parse_table(&TABLE_RON.replacen(original, replacement, 1))
                .unwrap_err()
                .to_string();
            assert!(error.starts_with("table.ron: (parse):"), "{error}");
            assert!(error.contains(field), "{error}");
        }
    }

    #[test]
    fn malformed_m13_values_name_their_field() {
        for (original, replacement, message) in [
            (
                "\"PLA-2c.Planet\": FallowTrim",
                "\"PLA-2c.Moon\": FallowTrim",
                "covenant_props: missing PLA-2c.Planet",
            ),
            (
                "SeasonBoard(at: (125, -60)",
                "SeasonBoard(at: (601, -60)",
                "covenant_props[PLA-2c.People].at: must lie on the deck",
            ),
            (
                "tiles: 30",
                "tiles: 0",
                "covenant_props[PLA-2c.People].tiles: must be positive",
            ),
            (
                "raised: 3",
                "raised: 8",
                "covenant_props[PLA-2c.Planet].raised: must be between 1 and the 7 Fallow islands",
            ),
            (
                "step_m: 20",
                "step_m: 0",
                "covenant_props[PLA-2c.Planet].step_m: must be positive",
            ),
            (
                "number_at: WatchStair",
                "number_at: Plot(2)",
                "covenant_props[PLA-2c.Planet].number_at: unknown place plot_3",
            ),
            (
                "SeasonTables(over: 0)",
                "SeasonTables(over: 2)",
                "covenant_props[PLA-2c.Science].over: unknown place bench_hall_3",
            ),
            (
                "notice_board: (at: (-45, -60))",
                "notice_board: (at: (-45, 401))",
                "notice_board.at: must lie on the deck",
            ),
        ] {
            let error = parse_table(&TABLE_RON.replacen(original, replacement, 1)).unwrap_err();
            assert_eq!(error.to_string(), format!("table.ron: {message}"));
        }
    }

    #[test]
    fn the_builtin_table_has_the_m10_scene_numbers() {
        let table = builtin_table();
        assert_eq!(table.ring.segments, 20);
        assert_eq!((table.ring.radius_m, table.ring.height_m), (24, 30));
        assert_eq!(table.kite.at_m, [260, 400]);
        assert_eq!((table.kite.height_m, table.kite.line_m), (40, 60));
        assert_eq!(table.case_offset_m, [0, 30]);
        assert_eq!(table.case_centre_m(), [-60, 300]);
        assert_eq!(table.shelf_box_m, [40, 20, 8]);
    }

    #[test]
    fn m10_layout_fields_are_required_and_deny_unknown_fields() {
        for (original, replacement, field) in [
            (
                "ring: (segments: 20, radius_m: 24, height_m: 30),",
                "",
                "ring",
            ),
            (
                "kite: (at_m: (260, 400), height_m: 40, line_m: 60),",
                "",
                "kite",
            ),
            ("case_offset_m: (0, 30),", "", "case_offset_m"),
            ("shelf_box_m: (40, 20, 8),", "", "shelf_box_m"),
            ("radius_m: 24", "radius: 24", "radius"),
        ] {
            let error = parse_table(&TABLE_RON.replacen(original, replacement, 1))
                .unwrap_err()
                .to_string();
            assert!(error.starts_with("table.ron: (parse):"), "{error}");
            assert!(error.contains(field), "{error}");
        }
    }

    #[test]
    fn malformed_m10_values_name_their_field() {
        for (original, replacement, field) in [
            ("segments: 20", "segments: 0", "ring.segments"),
            ("radius_m: 24", "radius_m: 0", "ring.radius_m"),
            ("height_m: 30", "height_m: 0", "ring.height_m"),
            ("height_m: 40", "height_m: 0", "kite.height_m"),
            ("line_m: 60", "line_m: 0", "kite.line_m"),
            ("at_m: (260, 400)", "at_m: (260, 401)", "kite.at_m"),
            // Bench 1's hall stands at y 270, so 131 puts the case 1 m past the south rim.
            (
                "case_offset_m: (0, 30)",
                "case_offset_m: (0, 131)",
                "case_offset_m",
            ),
            (
                "shelf_box_m: (40, 20, 8)",
                "shelf_box_m: (40, 20, 0)",
                "shelf_box_m",
            ),
        ] {
            let error = parse_table(&TABLE_RON.replacen(original, replacement, 1)).unwrap_err();
            assert!(
                error
                    .to_string()
                    .starts_with(&format!("table.ron: {field}:")),
                "{error}"
            );
        }
    }

    #[test]
    fn the_builtin_table_has_as_many_plots_as_the_shipped_home_ron() {
        let home_plots = af_home::data::HomeData::builtin().unwrap().shelf.plots;
        assert_eq!(home_plots, 2);
        builtin_table().check_plot_count(home_plots).unwrap();
    }

    fn shipped_events() -> Vec<ScriptedEvent> {
        HomeData::builtin().unwrap().events
    }

    #[test]
    fn the_builtin_table_has_a_place_for_each_shipped_event_and_no_other() {
        let events = shipped_events();
        let shipped: BTreeSet<&String> = events.iter().map(|event| &event.id).collect();
        let table = builtin_table();
        assert_eq!(table.event_places.keys().collect::<BTreeSet<_>>(), shipped);
        table.check_event_places(&events).unwrap();
    }

    #[test]
    fn an_event_without_a_place_is_refused_by_its_name() {
        let mut events = shipped_events();
        events[3].id = "ferry-late".into();
        let error = builtin_table().check_event_places(&events).unwrap_err();
        assert_eq!(
            error.to_string(),
            "table.ron: event_places: missing ferry-late"
        );
    }

    #[test]
    fn a_table_older_than_an_event_takes_the_builtin_place_for_it() {
        let mut table = builtin_table();
        table.event_places = BTreeMap::from([("mist-net-tear".to_owned(), Place::Cradle)]);
        table.validate().unwrap();
        table.check_event_places(&shipped_events()).unwrap();
        assert_eq!(table.event_place("mist-net-tear"), Place::Cradle);
        assert_eq!(table.event_place("bumper-harvest"), Place::WeighHouse);
    }

    #[test]
    fn a_plot_count_other_than_home_ron_is_refused_naming_both_files() {
        let error = builtin_table().check_plot_count(3).unwrap_err();
        assert!(
            matches!(error, TableLayoutError::PlotCount { table: 2, home: 3 }),
            "{error:?}"
        );
        assert_eq!(
            error.to_string(),
            "table.ron: places: 2 Plots, but home.ron shelf.plots is 3"
        );
        assert!(matches!(
            builtin_table().check_plot_count(1),
            Err(TableLayoutError::PlotCount { table: 2, home: 1 })
        ));
    }

    #[test]
    fn a_shelf_box_wider_than_a_plot_names_the_plot() {
        let wide = TABLE_RON.replacen("shelf_box_m: (40, 20, 8)", "shelf_box_m: (61, 20, 8)", 1);
        assert_eq!(
            parse_table(&wide).unwrap_err().to_string(),
            "table.ron: shelf_box_m: does not fit on plot_1"
        );
    }

    #[test]
    fn the_table_orbit_uses_layout_start_and_camera_bounds() {
        let mut table = builtin_table();
        table.camera.start_focus_m = [135, 265];
        table.camera.start_distance_m = 900;
        let orbit = table_orbit(&table);
        assert_eq!(orbit.focus, [135.0, 1_600.0, 265.0]);
        assert_eq!(orbit.yaw, 0.0);
        assert_eq!(orbit.pitch, 60.0_f32.to_radians());
        assert_eq!(orbit.distance, 900.0);
        assert_eq!(orbit.min_distance, 5.0);
        assert_eq!(orbit.max_distance, 2_400.0);
        assert_eq!(orbit.focus_bounds, Some([[-600.0, -400.0], [600.0, 400.0]]));
    }

    fn table_art_frame(table: &TableLayout) -> Vec<Vec2> {
        let orbit = table_orbit(table);
        let camera_pose =
            Transform::from_translation(orbit.eye().into()).looking_at(orbit.focus.into(), Vec3::Y);
        let view_from_world = camera_pose.compute_affine().inverse();
        let mut lens = PerspectiveProjection {
            near: camera::STRATEGY_NEAR_M,
            far: camera::FAR_M,
            ..Default::default()
        };
        lens.update(1920.0, 1080.0);
        let clip_from_view = lens.get_clip_from_view();
        let project = |position| {
            let view = view_from_world.transform_point3(position);
            assert!((lens.near..=lens.far).contains(&-view.z), "{position:?}");
            let ndc = clip_from_view.project_point3(view);
            (Vec2::new(ndc.x, -ndc.y) + Vec2::ONE) * 0.5
        };

        let [half_width, half_depth] = table.deck.size_m.map(|metres| metres as f32 * 0.5);
        let top = table.deck.top_alt_m as f32;
        let bottom = top - table.deck.thickness_m as f32;
        let mut frame = Vec::new();
        for z in [-half_depth, half_depth] {
            for y in [top, bottom] {
                for x in [-half_width, half_width] {
                    frame.push(project(Vec3::new(x, y, z)));
                }
            }
        }
        for place in REQUIRED_PLACES {
            if !matches!(place, Place::Plot(_)) {
                let [x, z] = table.place_box(place).centre_m;
                frame.push(project(Vec3::new(x as f32, top, z as f32)));
            }
        }
        let hall = table.place_box(Place::WeighHouse);
        let [x, z] = hall.centre_m;
        // The grey-box hall apex is the centre of its roof.
        frame.push(project(Vec3::new(
            x as f32,
            top + hall.size_m[2] as f32,
            z as f32,
        )));
        frame
    }

    #[test]
    fn table_art_frame_fits_the_shipped_deck_landmarks_and_hall_apex() {
        let frame = table_art_frame(&builtin_table());
        let expected = [
            [0.17921, 0.00612], // Far deck, top left.
            [0.82079, 0.00612],
            [0.18773, 0.03774],
            [0.81227, 0.03774],
            [0.03173, 0.74032], // Near deck, top left.
            [0.96827, 0.74032],
            [0.04966, 0.75780],
            [0.95034, 0.75780],
            [0.52469, 0.25291], // Nine footprint centres in REQUIRED_PLACES order.
            [0.71239, 0.33155],
            [0.38360, 0.34070],
            [0.26537, 0.53284],
            [0.45643, 0.57826],
            [0.60893, 0.57826],
            [0.73711, 0.55531],
            [0.41972, 0.40731],
            [0.79546, 0.10634],
            [0.52549, 0.22221], // Grey-box hall apex.
        ];
        assert_eq!(frame.len(), expected.len());
        for (index, (&point, expected)) in frame.iter().zip(expected).enumerate() {
            let margin = if (4..8).contains(&index) { 0.03 } else { 0.0 };
            assert!(
                point.cmpge(Vec2::splat(margin)).all()
                    && point.cmple(Vec2::splat(1.0 - margin)).all(),
                "point {index} at {point:?} needs a margin of {margin}"
            );
            let expected = Vec2::from_array(expected);
            assert!(
                point.abs_diff_eq(expected, 0.0001),
                "point {index} at {point:?}, expected {expected:?}"
            );
        }
    }

    #[test]
    fn table_art_frame_preserves_the_clipped_m9_baseline() {
        let mut table = builtin_table();
        table.camera.start_focus_m = [0, 0];
        table.camera.start_distance_m = 900;
        let frame = table_art_frame(&table);
        let (near_left, near_right) = (frame[4], frame[5]);
        assert!(near_left.x < 0.0 && near_left.y > 1.0, "{near_left:?}");
        assert!(near_right.x > 1.0 && near_right.y > 1.0, "{near_right:?}");
    }

    #[test]
    fn a_segment_pose_is_centred_and_turned_along_it() {
        let (centre, length, yaw) = segment_pose([0, 0], [10, 0]);
        assert_eq!(centre, [5.0, 0.0]);
        assert_eq!(length, 10.0);
        assert_eq!(yaw, 0.0);
        let (centre, length, yaw) = segment_pose([0, 0], [0, 10]);
        assert_eq!(centre, [0.0, 5.0]);
        assert_eq!(length, 10.0);
        assert!((yaw + std::f32::consts::FRAC_PI_2).abs() < 1e-6);
    }

    #[test]
    fn every_place_and_district_has_a_label() {
        let table = builtin_table();
        let text = super::super::text::HomeText::builtin().unwrap();
        for box_ in table.places {
            assert!(
                !text
                    .line(&format!("places.{}", box_.place.key()))
                    .is_empty()
            );
        }
        for silhouette in table.silhouettes {
            assert!(
                !text
                    .line(&format!("districts.{}", silhouette.district))
                    .is_empty()
            );
        }
    }

    #[test]
    fn the_flagships_slide_from_the_rim_at_dawn_of_day_eleven_to_the_ring_at_dawn_of_day_fifteen() {
        assert_eq!(slide_pm(dawn_of(11) - 1, 11, 15), 0);
        assert_eq!(slide_pm(dawn_of(11), 11, 15), 0);
        assert_eq!(slide_pm(dawn_of(13), 11, 15), 500);
        assert_eq!(slide_pm(dawn_of(15), 11, 15), 1000);
        assert_eq!(slide_pm(dawn_of(15) + 999, 11, 15), 1000);
        assert_eq!(slide_pm(dawn_of(15), 15, 15), 1000);
        assert_eq!(slide_point([0.0, 0.0], [100.0, -40.0], 500), [50.0, -20.0]);
    }

    #[test]
    fn a_slide_truncates_its_thousandths_and_a_late_start_is_already_over() {
        // One tick of a four-day slide is 1000 / 960 thousandths, truncated to 1.
        assert_eq!(slide_pm(dawn_of(11) + 1, 11, 15), 1);
        assert_eq!(slide_pm(0, 16, 15), 1000);
        assert_eq!(slide_point([10.0, 20.0], [30.0, 60.0], 0), [10.0, 20.0]);
        assert_eq!(slide_point([10.0, 20.0], [30.0, 60.0], 1000), [30.0, 60.0]);
    }

    #[test]
    fn the_builtin_table_has_the_m12_flagships_and_vault_cards() {
        let table = builtin_table();
        let slides: Vec<_> = table
            .fallow
            .flagships
            .iter()
            .map(|flagship| (flagship.rim, flagship.ring))
            .collect();
        assert_eq!(
            slides,
            [
                ([1_280, -250], [1_360, -250]),
                ([1_720, -250], [1_640, -250])
            ]
        );
        assert_eq!(table.fallow.ring_radius_m(), 140.0);
        assert_eq!(table.vault.card_offsets, [[0, 0, 56], [0, 0, 38]]);
    }

    #[test]
    fn malformed_m12_values_name_their_field() {
        for (replacements, field) in [
            (
                &[("ring: (1640, -250)", "ring: (1641, -250)")][..],
                "fallow.flagships[1].ring",
            ),
            (
                &[
                    ("ring: (1360, -250)", "ring: (1380, -250)"),
                    ("ring: (1640, -250)", "ring: (1620, -250)"),
                ],
                "fallow.flagships[0].ring",
            ),
            (
                &[("rim: (1720, -250)", "rim: (1640, -250)")],
                "fallow.flagships[1].rim",
            ),
            (&[("(0, 0, 38)", "(0, 0, 0)")], "vault.card_offsets[1]"),
            (&[("(0, 0, 38)", "(0, 0, 56)")], "vault.card_offsets"),
        ] {
            let text =
                replacements
                    .iter()
                    .fold(TABLE_RON.to_owned(), |text, (original, replacement)| {
                        assert!(text.contains(original), "{original}");
                        text.replacen(original, replacement, 1)
                    });
            let error = parse_table(&text).unwrap_err();
            assert!(
                matches!(&error, TableLayoutError::InvalidField { field: name, .. } if name == field),
                "{error}"
            );
        }
    }

    #[test]
    fn m12_layout_fields_are_required_and_hold_two_each() {
        for (original, replacement, field) in [
            (
                "card_offsets: ((0, 0, 56), (0, 0, 38)),",
                "",
                "card_offsets",
            ),
            (
                "card_offsets: ((0, 0, 56), (0, 0, 38)),",
                "card_offsets: ((0, 0, 56)),",
                "length 2",
            ),
            ("flagships: (", "fleet: (", "fleet"),
            ("(rim: (1280, -250)", "(rim: (1280, -250), mast: 1", "mast"),
        ] {
            assert!(TABLE_RON.contains(original), "{original}");
            let error = parse_table(&TABLE_RON.replacen(original, replacement, 1))
                .unwrap_err()
                .to_string();
            assert!(error.starts_with("table.ron: (parse):"), "{error}");
            assert!(error.contains(field), "{error}");
        }
    }

    /// Whether `p` lies on `b`'s footprint, its edge included.
    fn inside(b: &PlaceBox, p: [f32; 2]) -> bool {
        (0..2).all(|axis| (p[axis] - b.centre_m[axis] as f32).abs() <= b.size_m[axis] as f32 / 2.0)
    }

    #[test]
    fn the_cradle_holds_twenty_six_rigs_inside_its_walls() {
        let l = builtin_table();
        let rigs = cradle_rigs(&l);
        assert_eq!((rigs.len(), l.cradle.rigs, l.cradle.rig_cols), (26, 26, 13));
        assert!(rigs.iter().all(|p| inside(l.place_box(Place::Cradle), *p)));
        // Two rows of 13, one rig to a cell: no two rigs share a point.
        let mut points: Vec<_> = rigs.iter().map(|p| p.map(f32::to_bits)).collect();
        points.sort_unstable();
        points.dedup();
        assert_eq!(points.len(), 26);
        // Row by row from the north west: rig 13 starts the second row under rig 0.
        assert_eq!((rigs[0][1], rigs[13][1]), (5.0, 55.0));
        assert_eq!(rigs[13][0], rigs[0][0]);
        assert!(rigs[0][0] < rigs[12][0]);
        assert!(inside(
            l.place_box(Place::Cradle),
            l.cradle.door.map(|m| m as f32)
        ));
    }

    #[test]
    fn a_cradle_with_no_columns_or_a_door_off_its_footprint_is_refused_naming_the_field() {
        for (original, replacement, field) in [
            ("rig_cols: 13", "rig_cols: 0", "cradle.rig_cols"),
            ("door: (330, 80)", "door: (330, 81)", "cradle.door"),
            ("door: (330, 80)", "door: (249, 30)", "cradle.door"),
        ] {
            assert!(TABLE_RON.contains(original), "{original}");
            let error = parse_table(&TABLE_RON.replacen(original, replacement, 1)).unwrap_err();
            assert!(
                matches!(&error, TableLayoutError::InvalidField { field: name, .. } if name == field),
                "{error}"
            );
        }
        // The footprint's edge counts as inside.
        for door in ["door: (250, -20)", "door: (410, 80)"] {
            let text = TABLE_RON.replacen("door: (330, 80)", door, 1);
            assert!(parse_table(&text).is_ok(), "{door}");
        }
        let error = parse_table(&TABLE_RON.replacen("rig_cols: 13, ", "", 1))
            .unwrap_err()
            .to_string();
        assert!(
            error.starts_with("table.ron: (parse):") && error.contains("rig_cols"),
            "{error}"
        );
    }

    #[test]
    fn the_builtin_table_has_the_m17_walkers() {
        let rules = builtin_table().walkers;
        assert_eq!((rules.count, rules.per_hall), (200, 12)); // V2 L1529, L1524
        assert_eq!(rules.speed_cm_s, 140);
        assert_eq!((rules.ramp_ticks, rules.hall_loop_offset_m), (20, 5));
    }

    #[test]
    fn malformed_walker_rules_name_their_field() {
        for (original, replacement, field) in [
            ("count: 200", "count: 0", "walkers.count"),
            ("per_hall: 12", "per_hall: 0", "walkers.per_hall"),
            ("speed_cm_s: 140", "speed_cm_s: 0", "walkers.speed_cm_s"),
            ("ramp_ticks: 20", "ramp_ticks: 0", "walkers.ramp_ticks"),
            ("ramp_ticks: 20", "ramp_ticks: 61", "walkers.ramp_ticks"),
            ("work_pm: 400", "work_pm: 1001", "walkers.visible.work_pm"),
        ] {
            let error = refusal_of(original, replacement);
            assert!(
                error.starts_with(&format!("table.ron: {field}:")),
                "{error}"
            );
        }
    }

    #[test]
    fn malformed_life_rules_name_their_field() {
        for (original, replacement, field) in [
            (
                "adult_cm: (170, 300)",
                "adult_cm: (300, 170)",
                "heights.adult_cm",
            ),
            (
                "child_cm: (124, 194)",
                "child_cm: (0, 194)",
                "heights.child_cm",
            ),
            ("people_scale: 4", "people_scale: 0", "people_scale"),
            ("people_scale: 4", "people_scale: -4", "people_scale"),
            ("dog_cm: (30, 60)", "dog_cm: (60, 30)", "heights.dog_cm"),
            ("slim: 150", "slim: 151", "build_share_pm"),
            ("slim: (800, 900)", "slim: (900, 800)", "build_pm.slim"),
            ("usual: (900, 1100)", "usual: (0, 1100)", "build_pm.usual"),
            ("broad: (1150, 1350)", "broad: (1050, 1350)", "build_pm"),
            (
                "(250, 250, 180, 170, 100, 50)",
                "(250, 250, 180, 170, 100, 51)",
                "household_size_pm",
            ),
            (
                "(300, 300, 190, 130, 80)",
                "(300, 300, 190, 130, 0)",
                "group_size_pm",
            ),
            ("dog_pm: 250", "dog_pm: 1001", "dog_pm"),
            ("hall_pm: 200", "hall_pm: 550", "trips.hall_pm"),
            ("play_s: (30, 60)", "play_s: (60, 30)", "activities.play_s"),
            ("turn_s: (2, 6)", "turn_s: (0, 6)", "talk.turn_s"),
            ("silence_pm: 250", "silence_pm: 1001", "talk.silence_pm"),
            ("child_near_m: 5", "child_near_m: 0", "child_near_m"),
            // 10 m and 10.2 m of drawn lag: not under the 10 m shortest stage.
            ("lag_cm: 60", "lag_cm: 250", "trips.lag_cm"),
            ("people_scale: 4", "people_scale: 17", "trips.lag_cm"),
        ] {
            let error = refusal_of(original, replacement);
            assert!(
                error.starts_with(&format!("table.ron: walkers.life.{field}:")),
                "{error}"
            );
        }
    }

    const DOOR: &str = "(place: \"weigh_house\", approach_m: (0, 46), sill_m: (0, 40), \
                        inside_m: (0, 34.5), facing_deg: 90)";

    fn with_door(door: &str) -> String {
        assert!(TABLE_RON.contains("doors: []"));
        TABLE_RON.replace("doors: []", &format!("doors: [{door}]"))
    }

    #[test]
    fn the_builtin_town_has_the_plaza_and_waits_for_its_doors() {
        let anchors = builtin_table().town_anchors;
        let plaza = PlazaLayout {
            centre_m: [40, 100],
            radius_m: 44,
        };
        assert_eq!(anchors.plaza, plaza);
        assert!(anchors.doors.is_empty());
    }

    #[test]
    fn a_door_reads_its_place_points_and_facing() {
        let table = parse_table(&with_door(DOOR)).unwrap();
        let door = DoorLayout {
            place: "weigh_house".to_owned(),
            approach_m: [0.0, 46.0],
            sill_m: [0.0, 40.0],
            inside_m: [0.0, 34.5],
            facing_deg: 90.0,
        };
        assert_eq!(table.town_anchors.doors, [door]);
    }

    #[test]
    fn a_malformed_door_names_its_field() {
        for (original, replacement, field) in [
            ("weigh_house", "weigh_hose", "place"),
            ("(0, 46)", "(0, 20)", "approach_m"),
            ("(0, 40)", "(0, inf)", "sill_m"),
            ("(0, 34.5)", "(0, 41)", "inside_m"),
            ("facing_deg: 90", "facing_deg: 360", "facing_deg"),
        ] {
            assert!(DOOR.contains(original), "{original}");
            let door = DOOR.replace(original, replacement);
            let error = parse_table(&with_door(&door)).unwrap_err().to_string();
            assert!(
                error.starts_with(&format!("table.ron: town_anchors.doors[0].{field}:")),
                "{error}"
            );
        }
    }

    #[test]
    fn a_malformed_plaza_names_its_field() {
        for (original, replacement, field) in [
            ("radius_m: 44", "radius_m: 0", "radius_m"),
            ("radius_m: 44", "radius_m: 8", "radius_m"),
            (
                "centre_m: (40, 100), radius",
                "centre_m: (580, 100), radius",
                "centre_m",
            ),
        ] {
            let error = refusal_of(original, replacement);
            assert!(
                error.starts_with(&format!("table.ron: town_anchors.plaza.{field}:")),
                "{error}"
            );
        }
        let error = refusal_of("radius_m: 44", "radius: 44");
        assert!(
            error.starts_with("table.ron: (parse):") && error.contains("radius"),
            "{error}"
        );
    }

    #[test]
    fn a_slanted_stair_segment_is_refused() {
        assert_eq!(
            refusal_of("((480, 20), (420, 20))", "((480, 20), (420, 30))"),
            "table.ron: stair_segments[11]: must run due east or due south"
        );
    }

    /// Why the built-in Table is refused with `original` replaced.
    fn refusal_of(original: &str, replacement: &str) -> String {
        assert!(TABLE_RON.contains(original), "{original}");
        parse_table(&TABLE_RON.replace(original, replacement))
            .unwrap_err()
            .to_string()
    }

    // M17 Task 9's `the_battle_factions_cloaks_are_their_mark_colours` waits for battle M8: the
    // app has no `TextData::faction(f).mark` yet to hold the Ironcrown and Tidewardens cloaks
    // against. The pylon tints in `scene.rs` are placeholders in other colours.

    #[test]
    fn cloak_colours_are_read_as_srgb_fractions() {
        let table = builtin_table();
        let (name, rust) = &table.faction_colours[table.hall_crew_cloak()];
        assert_eq!(name, "Tidewardens");
        assert_eq!(
            *rust,
            [181.0, 84.0, 45.0].map(|channel: f32| channel / 255.0)
        ); // #B5542D
    }

    #[test]
    fn a_faction_colours_list_without_six_entries_is_refused() {
        let error = parse_table(&without_lines_containing("\"Vesper\""))
            .unwrap_err()
            .to_string();
        assert_eq!(
            error,
            "table.ron: faction_colours: expected 6 entries, found 5"
        );
    }

    #[test]
    fn a_faction_colours_list_without_the_hall_crews_faction_is_refused() {
        assert_eq!(
            refusal_of("\"Tidewardens\"", "\"Tidewarden\""),
            "table.ron: faction_colours: missing Tidewardens"
        );
    }

    #[test]
    fn a_cloak_colour_without_its_hash_is_refused() {
        for colour in ["\"7E62A8\"", "\"#7E62A\"", "\"#7E62AG\""] {
            let error = refusal_of("\"#7E62A8\"", colour);
            assert!(error.starts_with("table.ron:"), "{error}");
            assert!(
                error.contains("faction_colours[3]: expected #RRGGBB"),
                "{error}"
            );
        }
    }
}
