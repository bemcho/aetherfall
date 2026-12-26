//! The record's index, `sun-record.json`, which `tools/sun_record/pack.py` writes, read and checked
//! against the installed city, its gardens, the game's sun and the wind. Only a record that has
//! passed here is ever known to the game.

use std::{
    collections::BTreeMap,
    fmt, fs, io,
    path::{Path, PathBuf},
};

use bevy::{
    math::{DVec3, IVec2, UVec2, Vec2},
    prelude::*,
    render::render_resource::TextureFormat,
};
use serde::{Deserialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};

pub(super) const INDEX: &str = "sun-record.json";
pub(super) const SUMS: &str = "SHA256SUMS";
const FORMAT: u32 = 2;
const POSE: &str = "mean";
const SQUARES_AT_MOST: usize = 7;
/// The place in the pictures that holds the coarse copies of all squares.
const COARSE_PLACE: u32 = 7;
/// A picture holds two by two places.
const PLACES_IN_A_PICTURE: u32 = 4;
const COARSE_IN_A_ROW: u32 = 5;
/// No card takes a picture wider than two of these.
const WIDEST_PLACE: u32 = 8192;
const CLOSE_ENOUGH: f32 = 1e-6;
/// How far a length of the record may be from what its other numbers make of it.
const LENGTH_SLACK_M: f32 = 1e-3;
/// Where Home's sun stands to shine on the origin, as `spawn_home` places it.
const SUN_STANDS_AT: Vec3 = Vec3::new(-3.0, 5.0, 2.0);

/// The numbers of the wind under which the plants are recorded: those of
/// `assets/shaders/garden_motion.wesl`, and `BREEZE` of `gardens/wind.rs`.
pub(super) const WIND: [(&str, f32); 11] = [
    ("sway", 0.64),
    ("across_east", 0.91),
    ("across_south", 0.34),
    ("low_strength", 0.134),
    ("tree_strength", 0.022),
    ("tree_from_m", 1.8),
    ("tree_to_m", 3.8),
    ("hanging_sway", 0.063),
    ("hanging_shortest_m", 0.25),
    ("gust_at_most", 2.41),
    ("breeze", 1.0),
];

/// One of the record's four pictures, in the order the index names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::home) enum Slot {
    FirstSurfaces,
    SecondSurfaces,
    FirstPlants,
    SecondPlants,
}

impl Slot {
    pub(in crate::home) const ALL: [Self; 4] = [
        Self::FirstSurfaces,
        Self::SecondSurfaces,
        Self::FirstPlants,
        Self::SecondPlants,
    ];

    pub(super) const fn file_name(self) -> &'static str {
        match self {
            Self::FirstSurfaces => "surfaces-0.rgba16",
            Self::SecondSurfaces => "surfaces-1.rgba16",
            Self::FirstPlants => "plants-0.r8",
            Self::SecondPlants => "plants-1.r8",
        }
    }

    pub(super) const fn format(self) -> TextureFormat {
        match self {
            Self::FirstSurfaces | Self::SecondSurfaces => TextureFormat::Rgba16Unorm,
            Self::FirstPlants | Self::SecondPlants => TextureFormat::R8Unorm,
        }
    }

    pub(super) const fn point_bytes(self) -> u32 {
        match self {
            Self::FirstSurfaces | Self::SecondSurfaces => 8,
            Self::FirstPlants | Self::SecondPlants => 1,
        }
    }
}

/// One copy of a square: its points a side and their distance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::home) struct Grain {
    pub(in crate::home) side: u32,
    pub(in crate::home) point_m: f32,
}

/// The grid of squares on the plane square to the sun.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::home) struct Grid {
    #[allow(
        dead_code,
        reason = "the tests read it; the light takes each square's own low_m"
    )]
    pub(in crate::home) corner_m: Vec2,
    pub(in crate::home) cell_m: f32,
    pub(in crate::home) fine: Grain,
    pub(in crate::home) coarse: Grain,
}

/// The points round a square that the sun's disc can reach, in each copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub(in crate::home) struct Borders {
    pub(in crate::home) fine: u32,
    pub(in crate::home) coarse: u32,
}

/// How one kind of height is coded: `low + code * step`.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub(in crate::home) struct Code {
    pub(in crate::home) low: f32,
    pub(in crate::home) step: f32,
}

/// The codes of a square's three heights.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub(in crate::home) struct Heights {
    pub(in crate::home) first: Code,
    pub(in crate::home) second: Code,
    pub(in crate::home) leaf: Code,
}

/// One recorded square.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::home) struct Square {
    pub(in crate::home) cell: IVec2,
    pub(in crate::home) low_m: Vec2,
    pub(in crate::home) place: u32,
    /// Where its fine copy starts in its picture, in points.
    pub(in crate::home) corner: UVec2,
    /// Where its coarse copy starts in the second picture, in points.
    pub(in crate::home) coarse_corner: UVec2,
    pub(in crate::home) borders: Borders,
    pub(in crate::home) heights: Heights,
}

impl Square {
    /// Whether its fine copy lies in the second picture of each kind.
    pub(super) fn is_in_the_second_pictures(&self) -> bool {
        self.place / PLACES_IN_A_PICTURE == 1
    }
}

/// A checked record.
#[derive(Resource, Clone, Debug, PartialEq)]
pub(in crate::home) struct SunRecordIndex {
    pub(super) folder: PathBuf,
    pub(in crate::home) grid: Grid,
    pub(in crate::home) squares: Vec<Square>,
    /// The SHA-256 of each picture's file, in the order of [`Slot::ALL`].
    pub(super) sums: [String; 4],
}

impl SunRecordIndex {
    /// The points a side of every picture: two places of a fine copy.
    pub(super) fn picture_side(&self) -> u32 {
        2 * self.grid.fine.side
    }

    /// The bytes of the four pictures together.
    pub(super) fn picture_bytes(&self) -> u64 {
        let points = u64::from(self.picture_side()).pow(2);
        Slot::ALL
            .iter()
            .map(|slot| points * u64::from(slot.point_bytes()))
            .sum()
    }
}

/// Why an index is refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum IndexError {
    /// The packer writes the index last, so a folder without one holds no finished record.
    Missing,
    Unreadable(String),
    Malformed(String),
    Format(u32),
    OtherCity(String),
    NoGardens(String),
    OtherGardens(String),
    OtherSun,
    OtherWind(&'static str),
    OtherPose(String),
    Sizes,
    SquareCount(usize),
    Place(usize),
    Codes(usize),
    Pictures,
}

impl fmt::Display for IndexError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing => write!(formatter, "the folder has no {INDEX}"),
            Self::Unreadable(reason) => write!(formatter, "{INDEX} cannot be read: {reason}"),
            Self::Malformed(reason) => write!(formatter, "{INDEX} is no record's index: {reason}"),
            Self::Format(found) => {
                write!(
                    formatter,
                    "{INDEX} has format {found}, and {FORMAT} is read"
                )
            }
            Self::OtherCity(recorded) => write!(
                formatter,
                "the record is of the city with register {recorded}, not the installed one"
            ),
            Self::NoGardens(reason) => {
                write!(
                    formatter,
                    "the installed gardens' {SUMS} cannot be read: {reason}"
                )
            }
            Self::OtherGardens(recorded) => write!(
                formatter,
                "the record is of the gardens with {SUMS} {recorded}, not the installed ones"
            ),
            Self::OtherSun => formatter.write_str("the record is of another sun"),
            Self::OtherWind(name) => {
                write!(
                    formatter,
                    "the record is of another wind: {name:?} differs or is missing"
                )
            }
            Self::OtherPose(pose) => {
                write!(formatter, "the record's pose is {pose:?}, not {POSE:?}")
            }
            Self::Sizes => formatter.write_str("the record's grid has sizes out of range"),
            Self::SquareCount(count) => write!(
                formatter,
                "the record has {count} squares, and 1 to {SQUARES_AT_MOST} are read"
            ),
            Self::Place(number) => {
                write!(formatter, "square {number} of the record is out of place")
            }
            Self::Codes(number) => {
                write!(
                    formatter,
                    "square {number} of the record codes no heights that can be"
                )
            }
            Self::Pictures => {
                formatter.write_str("the record does not name its four pictures and their sums")
            }
        }
    }
}

impl std::error::Error for IndexError {}

/// What the game has installed, which a record must have been made of.
pub(super) struct Installed<'a> {
    /// The SHA-256 of the city's part register.
    pub(super) register: &'a str,
    /// The gardens' folder, or why there is none.
    pub(super) gardens: Result<&'a Path, &'a str>,
}

#[derive(Deserialize)]
struct Head {
    format: u32,
}

#[derive(Deserialize)]
struct RawIndex {
    city: RawCity,
    sun: RawSun,
    grid: RawGrid,
    pose: String,
    wind: BTreeMap<String, f64>,
    pictures: Vec<RawPicture>,
    squares: Vec<RawSquare>,
}

#[derive(Deserialize)]
struct RawCity {
    register: String,
    gardens: String,
}

#[derive(Deserialize)]
struct RawSun {
    to_sun: [f64; 3],
    right: [f64; 3],
    up: [f64; 3],
}

#[derive(Deserialize)]
struct RawGrid {
    corner_m: [f32; 2],
    cell_m: f32,
    fine: RawGrain,
    coarse: RawGrain,
}

#[derive(Deserialize)]
struct RawGrain {
    side: u32,
    point_m: f32,
}

#[derive(Deserialize)]
struct RawPicture {
    file: String,
    sha256: String,
}

#[derive(Deserialize)]
struct RawSquare {
    cell: [i32; 2],
    low_m: [f32; 2],
    place: u32,
    corner: [u32; 2],
    coarse_corner: [u32; 2],
    border_points: Borders,
    codes: Heights,
}

/// Reads and checks the index of the record in `folder`; the first thing wrong refuses it.
pub(super) fn read_index(
    folder: &Path,
    installed: &Installed,
) -> Result<SunRecordIndex, IndexError> {
    let text = fs::read_to_string(folder.join(INDEX)).map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => IndexError::Missing,
        // Read, and found to be no text.
        io::ErrorKind::InvalidData => IndexError::Malformed(error.to_string()),
        _ => IndexError::Unreadable(error.to_string()),
    })?;
    // Before anything else: another format need not have any of the fields.
    let Head { format } = parse(&text)?;
    if format != FORMAT {
        return Err(IndexError::Format(format));
    }
    let raw: RawIndex = parse(&text)?;
    check_city(&raw.city, installed)?;
    check_sun(&raw.sun)?;
    check_wind(&raw.wind)?;
    if raw.pose != POSE {
        return Err(IndexError::OtherPose(raw.pose));
    }
    let grid = checked_grid(&raw.grid)?;
    Ok(SunRecordIndex {
        folder: folder.to_owned(),
        grid,
        squares: checked_squares(&raw.squares, &grid)?,
        sums: checked_sums(&raw.pictures)?,
    })
}

fn parse<T: DeserializeOwned>(text: &str) -> Result<T, IndexError> {
    serde_json::from_str(text).map_err(|error| IndexError::Malformed(error.to_string()))
}

fn check_city(city: &RawCity, installed: &Installed) -> Result<(), IndexError> {
    if city.register != installed.register {
        return Err(IndexError::OtherCity(city.register.clone()));
    }
    let gardens = installed
        .gardens
        .map_err(|reason| IndexError::NoGardens(reason.to_owned()))?;
    let sums =
        fs::read(gardens.join(SUMS)).map_err(|error| IndexError::NoGardens(error.to_string()))?;
    if city.gardens == format!("{:x}", Sha256::digest(&sums)) {
        Ok(())
    } else {
        Err(IndexError::OtherGardens(city.gardens.clone()))
    }
}

/// How Home's sun is turned: its rays come from its back, and the plane square to them has its
/// right and up.
pub(super) fn homes_sun() -> Transform {
    Transform::from_translation(SUN_STANDS_AT).looking_at(Vec3::ZERO, Vec3::Y)
}

fn check_sun(sun: &RawSun) -> Result<(), IndexError> {
    let home = homes_sun();
    let directions = [
        (sun.to_sun, home.back()),
        (sun.right, home.right()),
        (sun.up, home.up()),
    ];
    let is_homes = directions.into_iter().all(|(recorded, homes)| {
        DVec3::from_array(recorded)
            .as_vec3()
            .abs_diff_eq(*homes, CLOSE_ENOUGH)
    });
    if is_homes {
        Ok(())
    } else {
        Err(IndexError::OtherSun)
    }
}

fn check_wind(wind: &BTreeMap<String, f64>) -> Result<(), IndexError> {
    let differs = WIND.iter().find(|(name, number)| {
        !wind
            .get(*name)
            .is_some_and(|&recorded| (recorded as f32 - number).abs() <= CLOSE_ENOUGH)
    });
    match differs {
        None => Ok(()),
        Some(&(name, _)) => Err(IndexError::OtherWind(name)),
    }
}

fn is_length(metres: f32) -> bool {
    metres.is_finite() && metres > 0.0
}

/// Whether a copy's points cover its square, no more and no less.
fn covers(grain: &RawGrain, cell_m: f32) -> bool {
    (grain.side as f32 * grain.point_m - cell_m).abs() <= LENGTH_SLACK_M
}

fn checked_grid(raw: &RawGrid) -> Result<Grid, IndexError> {
    let (fine, coarse) = (&raw.fine, &raw.coarse);
    let sides_fit = (1..=WIDEST_PLACE).contains(&fine.side)
        && coarse.side >= 1
        && coarse.side <= fine.side / COARSE_IN_A_ROW;
    let lengths_hold = [raw.cell_m, fine.point_m, coarse.point_m]
        .into_iter()
        .all(is_length)
        && [fine, coarse]
            .into_iter()
            .all(|grain| covers(grain, raw.cell_m));
    let corner_m = Vec2::from_array(raw.corner_m);
    if !(sides_fit && lengths_hold && corner_m.is_finite()) {
        return Err(IndexError::Sizes);
    }
    let grain = |grain: &RawGrain| Grain {
        side: grain.side,
        point_m: grain.point_m,
    };
    Ok(Grid {
        corner_m,
        cell_m: raw.cell_m,
        fine: grain(fine),
        coarse: grain(coarse),
    })
}

fn checked_squares(raw: &[RawSquare], grid: &Grid) -> Result<Vec<Square>, IndexError> {
    if !(1..=SQUARES_AT_MOST).contains(&raw.len()) {
        return Err(IndexError::SquareCount(raw.len()));
    }
    let mut squares: Vec<Square> = Vec::with_capacity(raw.len());
    for (number, raw) in raw.iter().enumerate() {
        let square = checked_square(number, raw, grid)?;
        if squares
            .iter()
            .any(|earlier| claim_the_same_points(earlier, &square, grid.coarse.side))
        {
            return Err(IndexError::Place(number));
        }
        squares.push(square);
    }
    Ok(squares)
}

/// Whether two squares claim one place, or coarse copies that lie over each other.
fn claim_the_same_points(first: &Square, second: &Square, coarse_side: u32) -> bool {
    let (one, other) = (first.coarse_corner, second.coarse_corner);
    let apart = one.max(other) - one.min(other);
    first.place == second.place || apart.cmplt(UVec2::splat(coarse_side)).all()
}

/// The column and row of a place in its picture, in points.
fn place_corner(place: u32, side: u32) -> UVec2 {
    UVec2::new(place % 2, place % PLACES_IN_A_PICTURE / 2) * side
}

fn checked_square(number: usize, raw: &RawSquare, grid: &Grid) -> Result<Square, IndexError> {
    let (fine, coarse) = (grid.fine.side, grid.coarse.side);
    let (corner, coarse_corner) = (
        UVec2::from_array(raw.corner),
        UVec2::from_array(raw.coarse_corner),
    );
    let low_m = Vec2::from_array(raw.low_m);
    let cell = IVec2::from_array(raw.cell);
    let cell_stands_m = grid.corner_m + cell.as_vec2() * grid.cell_m;
    let coarse_place = place_corner(COARSE_PLACE, fine);
    let is_in_place = raw.place < COARSE_PLACE
        && corner == place_corner(raw.place, fine)
        && coarse_corner.cmpge(coarse_place).all()
        && coarse_corner.cmple(coarse_place + (fine - coarse)).all()
        && raw.border_points.fine < fine / 2
        && raw.border_points.coarse < coarse / 2
        && low_m.abs_diff_eq(cell_stands_m, LENGTH_SLACK_M);
    if !is_in_place {
        return Err(IndexError::Place(number));
    }
    let codes_hold = [raw.codes.first, raw.codes.second, raw.codes.leaf]
        .into_iter()
        .all(|code| code.low.is_finite() && is_length(code.step));
    if !codes_hold {
        return Err(IndexError::Codes(number));
    }
    Ok(Square {
        cell,
        low_m,
        place: raw.place,
        corner,
        coarse_corner,
        borders: raw.border_points,
        heights: raw.codes,
    })
}

fn checked_sums(pictures: &[RawPicture]) -> Result<[String; 4], IndexError> {
    let is_sum = |text: &str| {
        text.len() == 64
            && text
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    };
    let named_in_order = pictures.len() == Slot::ALL.len()
        && Slot::ALL
            .iter()
            .zip(pictures)
            .all(|(slot, picture)| picture.file == slot.file_name() && is_sum(&picture.sha256));
    if !named_in_order {
        return Err(IndexError::Pictures);
    }
    Ok(std::array::from_fn(|slot| pictures[slot].sha256.clone()))
}
