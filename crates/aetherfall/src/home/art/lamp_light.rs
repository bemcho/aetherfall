//! The lamps of the city light the stone around them from dusk to dawn: a soft pool at each lamp,
//! drawn by the stone's own shader (`lamp_light.wesl`).
//!
//! - **Which lamps.** A node of the city whose name is a `node` of `data/home/lamp_light.ron` and
//!   then a number. The light stands at the kind's `flame` in the node's own axes, so a lamp that
//!   is moved, turned or scaled takes its light along.
//! - **The map.** One small texture that every stone material holds, made once. Its first row is
//!   the head, below it each 2 m cell's two nearest lamps that reach it. It is written in place in
//!   the render world, so no asset changes and no material is prepared again.
//! - **When.** By the daylight Home shows ([`TableLight`]): [`lamp_share`]. The Game tab's
//!   "Lantern light" row switches it off.
//! - **`gt_*`.** Looked for many still lamps lighting surfaces in rust-game-template: `gt_vfx` has
//!   only the flashes of blasts and `gt_atmos` lights fog, so neither fits.

use std::{f32::consts::PI, fmt, ops::Range, sync::Arc};

use bevy::{
    asset::{RenderAssetUsages, uuid_handle},
    prelude::*,
    render::{
        Extract, ExtractSchedule, Render, RenderApp, RenderSystems,
        render_asset::RenderAssets,
        render_resource::{
            Extent3d, RenderPipelineDescriptor, TexelCopyBufferLayout, TextureDimension,
            TextureFormat, TextureId,
        },
        renderer::RenderQueue,
        texture::GpuImage,
    },
    shader::Shader,
    transform::TransformSystems,
};
use gt_settings::{
    GameChoice, GameRow, GameRows, RowCondition, RowConditions, Settings, SettingsSystems,
};
use serde::Deserialize;

use super::{
    city::CityRoot,
    glow::{TableLight, UpdateGlow, lamp_share},
};
use crate::home::{game_tab::GameTabRow, text::HomeText};

const LAMPS_RON: &str = include_str!("../../../../../data/home/lamp_light.ron");

/// The map every stone material holds.
pub(in crate::home) const MAP: Handle<Image> = uuid_handle!("9d4f1a86-2b7c-4e35-a0d9-6c8e51f3b724");
/// The shader module of the light, compiled into the game: `city_stone.wesl` imports it.
pub(in crate::home) const SHADER: Handle<Shader> =
    uuid_handle!("e27b8c05-94a1-4f6d-8b3e-0d5a2c9f7146");
/// The import the stone's shader names it by.
#[cfg(test)]
pub(in crate::home) const IMPORT: &str = "aetherfall::lamp_light";
const SHADER_PATH: &str = "embedded://aetherfall/lamp_light.wesl";
pub(in crate::home) const SOURCE: &str =
    include_str!("../../../../../assets/shaders/lamp_light.wesl");
/// Set for a stone that the lamps light.
pub(in crate::home) const SHADER_DEF: &str = "LAMP_LIGHT";

// The head's points, as `lamp_light.wesl` has them.
const SHARE_AT: usize = 0;
const GRID_AT: usize = 1;
const KINDS_AT: usize = 2;
const KIND_POINTS: usize = 2;

/// What the map covers at least, in metres from the city's root: east, then south.
const WEST_M: i16 = -492;
const EAST_M: i16 = 493;
const NORTH_M: i16 = -380;
const SOUTH_M: i16 = 381;
const CELL_M: f32 = 2.0;
const CELL_COLUMNS: usize = cells_between(WEST_M, EAST_M);
const CELL_ROWS: usize = cells_between(NORTH_M, SOUTH_M);
/// The cells' two halves lie side by side, below the head's row.
const MAP_WIDTH: usize = 2 * CELL_COLUMNS;
const MAP_HEIGHT: usize = 1 + CELL_ROWS;
/// Four half floats.
const TEXEL_BYTES: usize = 8;
/// What one unit of a kind's colour is in the map, in candela.
const CANDELA_PER_UNIT: f32 = 1024.0;
const LARGEST_HALF: f32 = 65_504.0;

const fn cells_between(from_m: i16, to_m: i16) -> usize {
    (to_m - from_m).unsigned_abs().div_ceil(CELL_M as u16) as usize
}

// ---- The table -------------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LampFile {
    lamps: Vec<LampRow>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LampRow {
    node: String,
    flame: (f32, f32, f32),
    colour: (f32, f32, f32),
    strength: f32,
    reach_m: f32,
    above_m: f32,
}

/// Why the table of the lamps cannot be used.
#[derive(Debug)]
enum LampTableError {
    Syntax(ron::error::SpannedError),
    NoLamps,
    UnnamedNode,
    NotFinite { node: String },
    NotPositive { node: String },
    TooStrong { node: String },
    Overlapping { node: String, other: String },
}

impl fmt::Display for LampTableError {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("lamp_light.ron: ")?;
        match self {
            Self::Syntax(error) => write!(formatter, "{error}"),
            Self::NoLamps => formatter.write_str("no lamp is named"),
            Self::UnnamedNode => formatter.write_str("a lamp has an empty node name"),
            Self::NotFinite { node } => {
                write!(formatter, "{node:?} has a number that is not finite")
            }
            Self::NotPositive { node } => write!(
                formatter,
                "{node:?} needs a colour, strength, reach_m and above_m above zero"
            ),
            Self::TooStrong { node } => write!(formatter, "{node:?} is too strong for the map"),
            Self::Overlapping { node, other } => {
                write!(formatter, "{other:?} begins with {node:?}")
            }
        }
    }
}

impl std::error::Error for LampTableError {}

/// One kind of lamp.
#[derive(Debug)]
struct LampKind {
    /// How the name of its node begins.
    node: String,
    flame: Vec3,
    /// Colour times strength, in the map's units.
    light: Vec3,
    reach_m: f32,
    above_m: f32,
}

impl LampKind {
    fn checked(row: LampRow) -> Result<Self, LampTableError> {
        let node = row.node;
        if node.is_empty() {
            return Err(LampTableError::UnnamedNode);
        }
        let (flame, colour) = (Vec3::from(row.flame), Vec3::from(row.colour));
        let amounts = [row.strength, row.reach_m, row.above_m];
        if !(flame.is_finite() && colour.is_finite() && amounts.iter().all(|one| one.is_finite())) {
            return Err(LampTableError::NotFinite { node });
        }
        if colour.min_element() <= 0.0 || amounts.iter().any(|&one| one <= 0.0) {
            return Err(LampTableError::NotPositive { node });
        }
        // A point light's lumens over the whole sphere are its candela.
        let light = colour * (row.strength / (4.0 * PI) / CANDELA_PER_UNIT);
        if light.max_element() > LARGEST_HALF {
            return Err(LampTableError::TooStrong { node });
        }
        Ok(Self {
            node,
            flame,
            light,
            reach_m: row.reach_m,
            above_m: row.above_m,
        })
    }
}

/// The kinds of lamp of `data/home/lamp_light.ron`.
#[derive(Resource, Debug)]
struct LampTable {
    kinds: Vec<LampKind>,
}

impl LampTable {
    fn parse(text: &str) -> Result<Self, LampTableError> {
        let file: LampFile = ron::from_str(text).map_err(LampTableError::Syntax)?;
        if file.lamps.is_empty() {
            return Err(LampTableError::NoLamps);
        }
        let kinds = file
            .lamps
            .into_iter()
            .map(LampKind::checked)
            .collect::<Result<Vec<_>, _>>()?;
        check_names_apart(&kinds)?;
        Ok(Self { kinds })
    }

    /// The kind of the lamp that a node called `name` is: the kind's `node` and then a number.
    fn kind_of(&self, name: &str) -> Option<usize> {
        self.kinds
            .iter()
            .position(|kind| name.strip_prefix(&kind.node).is_some_and(is_number))
    }

    /// Where the lamps' lights stand, in an order that depends on nothing but themselves.
    fn flames<'a>(
        &self,
        lamps: impl Iterator<Item = (&'a LampNode, &'a GlobalTransform)>,
    ) -> Vec<Flame> {
        let mut flames: Vec<Flame> = lamps
            .map(|(&LampNode(kind), node)| Flame {
                at: node.transform_point(self.kinds[kind].flame),
                kind,
            })
            .collect();
        flames.sort_by(Flame::order);
        flames
    }
}

/// No name may begin another, so that a node is one kind only.
fn check_names_apart(kinds: &[LampKind]) -> Result<(), LampTableError> {
    for (index, kind) in kinds.iter().enumerate() {
        let others = kinds
            .iter()
            .enumerate()
            .filter(|&(other, _)| other != index);
        for (_, other) in others {
            if other.node.starts_with(&kind.node) {
                return Err(LampTableError::Overlapping {
                    node: kind.node.clone(),
                    other: other.node.clone(),
                });
            }
        }
    }
    Ok(())
}

fn is_number(rest: &str) -> bool {
    !rest.is_empty() && rest.bytes().all(|byte| byte.is_ascii_digit())
}

// ---- The lamps that stand --------------------------------------------------------------------

/// A node of the city that is a lamp, of the kind at this place in the table.
#[derive(Component)]
struct LampNode(usize);

/// Where one lamp's light stands in the world.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Flame {
    at: Vec3,
    kind: usize,
}

impl Flame {
    fn order(&self, other: &Self) -> std::cmp::Ordering {
        self.kind
            .cmp(&other.kind)
            .then_with(|| self.at.x.total_cmp(&other.at.x))
            .then_with(|| self.at.y.total_cmp(&other.at.y))
            .then_with(|| self.at.z.total_cmp(&other.at.z))
    }
}

/// The lamps as last read, and whether the map has yet to be made of them.
#[derive(Default)]
struct Standing {
    flames: Vec<Flame>,
    is_new: bool,
}

impl Standing {
    /// Takes the lamps as they were `read` now, if they were, and gives them once they have stayed
    /// so for a frame.
    fn settle(&mut self, read: Option<Vec<Flame>>) -> Option<&[Flame]> {
        if let Some(flames) = read.filter(|flames| *flames != self.flames) {
            self.flames = flames;
            self.is_new = true;
            return None;
        }
        std::mem::take(&mut self.is_new).then_some(self.flames.as_slice())
    }
}

/// Nodes only: a mesh under a node is named after it too.
type ArrivedNodes = (Added<Name>, Without<Mesh3d>);

fn mark_lamps(
    mut commands: Commands,
    table: Res<LampTable>,
    arrived: Query<(Entity, &Name), ArrivedNodes>,
) {
    for (node, name) in &arrived {
        if let Some(kind) = table.kind_of(name.as_str()) {
            commands.entity(node).insert(LampNode(kind));
        }
    }
}

type ArrivedOrMoved = (
    With<LampNode>,
    Or<(Added<LampNode>, Changed<GlobalTransform>)>,
);

fn map_the_lamps(
    table: Res<LampTable>,
    lamps: Query<(&LampNode, &GlobalTransform)>,
    moved: Query<(), ArrivedOrMoved>,
    mut left: RemovedComponents<LampNode>,
    root: Single<&GlobalTransform, With<CityRoot>>,
    mut standing: Local<Standing>,
    mut map: ResMut<LampMap>,
) {
    let has_left = left.read().count() > 0;
    let read = (has_left || !moved.is_empty()).then(|| table.flames(lamps.iter()));
    let Some(flames) = standing.settle(read) else {
        return;
    };
    let grid = Grid::of_root(root.translation());
    map.0 = Some(make_map(&table, grid, flames).into_bytes());
    report(&table, grid, flames);
}

fn report(table: &LampTable, grid: Grid, flames: &[Flame]) {
    let counts: Vec<String> = table
        .kinds
        .iter()
        .enumerate()
        .map(|(kind, lamp)| {
            let count = flames.iter().filter(|flame| flame.kind == kind).count();
            format!("{count} {}", lamp.node)
        })
        .collect();
    info!("City lamps: {}", counts.join(", "));
    let outside = flames
        .iter()
        .filter(|flame| !grid.holds(flame.at.xz(), table.kinds[flame.kind].reach_m))
        .count();
    if outside > 0 {
        warn!("City lamps: {outside} reach past the map, where their light ends");
    }
}

// ---- The map ---------------------------------------------------------------------------------

/// Where the map lies in the world: the west and north edge of its cells, and the height that the
/// lamps' heights are counted from. All are whole metres, so that a half float holds them.
#[derive(Clone, Copy, Debug)]
struct Grid {
    west: f32,
    north: f32,
    base: f32,
}

impl Grid {
    fn of_root(root: Vec3) -> Self {
        Self {
            west: (root.x + f32::from(WEST_M)).round(),
            north: (root.z + f32::from(NORTH_M)).round(),
            base: root.y.round(),
        }
    }

    fn corner(self) -> Vec2 {
        Vec2::new(self.west, self.north)
    }

    fn middle(self, column: usize, row: usize) -> Vec2 {
        self.corner() + (Vec2::new(column as f32, row as f32) + 0.5) * CELL_M
    }

    /// Whether the circle of `reach` about `place` lies inside the map.
    fn holds(self, place: Vec2, reach: f32) -> bool {
        let from_corner = place - self.corner();
        let size = Vec2::new(CELL_COLUMNS as f32, CELL_ROWS as f32) * CELL_M;
        from_corner.cmpge(Vec2::splat(reach)).all() && (from_corner + reach).cmple(size).all()
    }

    /// The cells with a point nearer to `place` than `reach`, as column and row.
    fn cells_within(self, place: Vec2, reach: f32) -> impl Iterator<Item = (usize, usize)> {
        let from_corner = place - self.corner();
        let columns = cells_about(from_corner.x, reach, CELL_COLUMNS);
        let rows = cells_about(from_corner.y, reach, CELL_ROWS);
        rows.flat_map(move |row| columns.clone().map(move |column| (column, row)))
            .filter(move |&(column, row)| {
                let past_the_cell = (place - self.middle(column, row)).abs() - CELL_M / 2.0;
                past_the_cell.max(Vec2::ZERO).length_squared() < reach * reach
            })
    }
}

/// The cells along one axis that lie within `reach` of a place `from_edge` metres along it.
fn cells_about(from_edge: f32, reach: f32, count: usize) -> Range<usize> {
    let cell_of = |metres: f32| (metres / CELL_M).floor().clamp(0.0, count as f32) as usize;
    cell_of(from_edge - reach)..(cell_of(from_edge + reach) + 1).min(count)
}

/// A cell's two nearest lamps with their squared distances from its middle, the nearest first.
#[derive(Clone, Copy, Default)]
struct Nearest([Option<(f32, Flame)>; 2]);

impl Nearest {
    fn offer(&mut self, distance: f32, flame: Flame) {
        let is_nearer_than =
            |held: Option<(f32, Flame)>| held.is_none_or(|(held, _)| distance < held);
        if is_nearer_than(self.0[0]) {
            self.0 = [Some((distance, flame)), self.0[0]];
        } else if is_nearer_than(self.0[1]) {
            self.0[1] = Some((distance, flame));
        }
    }
}

/// Every cell's nearest lamps among those that reach it, row by row.
fn nearest_by_cell(table: &LampTable, grid: Grid, flames: &[Flame]) -> Vec<Nearest> {
    let mut cells = vec![Nearest::default(); CELL_COLUMNS * CELL_ROWS];
    for &flame in flames {
        let place = flame.at.xz();
        for (column, row) in grid.cells_within(place, table.kinds[flame.kind].reach_m) {
            let distance = grid.middle(column, row).distance_squared(place);
            cells[row * CELL_COLUMNS + column].offer(distance, flame);
        }
    }
    cells
}

/// The map's texels, row by row.
struct Texels(Vec<u8>);

impl Texels {
    fn blank() -> Self {
        Self(vec![0; MAP_WIDTH * MAP_HEIGHT * TEXEL_BYTES])
    }

    fn set(&mut self, column: usize, row: usize, point: [f32; 4]) {
        let start = (row * MAP_WIDTH + column) * TEXEL_BYTES;
        self.0[start..start + TEXEL_BYTES].copy_from_slice(&texel(point));
    }

    fn into_bytes(self) -> Arc<[u8]> {
        self.0.into()
    }
}

/// The whole map, but for the hour's point.
fn make_map(table: &LampTable, grid: Grid, flames: &[Flame]) -> Texels {
    let mut texels = Texels::blank();
    write_head(&mut texels, table, grid);
    write_cells(&mut texels, table, grid, flames);
    texels
}

fn write_head(texels: &mut Texels, table: &LampTable, grid: Grid) {
    texels.set(GRID_AT, 0, [grid.west, grid.north, CELL_M, grid.base]);
    for (index, kind) in table.kinds.iter().enumerate() {
        let first = KINDS_AT + index * KIND_POINTS;
        texels.set(first, 0, kind.light.extend(kind.reach_m).into());
        texels.set(first + 1, 0, [kind.above_m, 0.0, 0.0, 0.0]);
    }
}

fn write_cells(texels: &mut Texels, table: &LampTable, grid: Grid, flames: &[Flame]) {
    let cells = nearest_by_cell(table, grid, flames);
    for (cell, Nearest(nearest)) in cells.into_iter().enumerate() {
        let (column, row) = (cell % CELL_COLUMNS, cell / CELL_COLUMNS);
        let middle = grid.middle(column, row);
        let middle = Vec3::new(middle.x, grid.base, middle.y);
        for (half, (_, flame)) in nearest.into_iter().flatten().enumerate() {
            // The kind is counted from 1: 0 is no lamp.
            let entry = (flame.at - middle).extend((flame.kind + 1) as f32);
            texels.set(half * CELL_COLUMNS + column, 1 + row, entry.into());
        }
    }
}

fn texel(point: [f32; 4]) -> [u8; TEXEL_BYTES] {
    let halves = point.map(|value| half_bits(value).to_le_bytes());
    std::array::from_fn(|byte| halves[byte / 2][byte % 2])
}

/// The half float nearest to `value`, as its bits. Less than a half's smallest normal number is 0.
fn half_bits(value: f32) -> u16 {
    const SMALLEST: u32 = 0x3880_0000; // 2^-14
    const TOO_LARGE: u32 = 0x4780_0000; // 2^16
    const HALF_A_STEP: u32 = 0x0000_1000;
    const EXPONENT_REBIAS: u32 = 0x3800_0000;
    const INFINITY: u16 = 0x7c00;
    let bits = value.to_bits();
    let sign = (bits >> 16) as u16 & 0x8000;
    let rounded = (bits & 0x7fff_ffff).saturating_add(HALF_A_STEP);
    if rounded < SMALLEST {
        sign
    } else if rounded >= TOO_LARGE {
        sign | INFINITY
    } else {
        sign | ((rounded - EXPONENT_REBIAS) >> 13) as u16
    }
}

// ---- The hour --------------------------------------------------------------------------------

/// The whole map as the texture is to hold it; none until lamps were read.
#[derive(Resource, Default)]
struct LampMap(Option<Arc<[u8]>>);

/// How far the lamps are lit, 0 to 1.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
struct LampShare(f32);

fn share_of(light: Option<&TableLight>, row: LanternLight) -> f32 {
    match (row, light) {
        (LanternLight::On, Some(light)) => lamp_share(light.daylight_pm),
        (LanternLight::On, None) | (LanternLight::Off, _) => 0.0,
    }
}

fn work_out_the_share(
    light: Option<Res<TableLight>>,
    row: Res<LanternLight>,
    mut share: ResMut<LampShare>,
) {
    share.set_if_neq(LampShare(share_of(light.as_deref(), *row)));
}

// ---- The texture -----------------------------------------------------------------------------

/// What the render world is to draw with.
#[derive(Resource, Default)]
struct ExtractedLamps {
    map: Option<Arc<[u8]>>,
    share: f32,
}

/// What the lamps' texture holds.
#[derive(Default)]
struct Written {
    texture: Option<TextureId>,
    map: Option<Arc<[u8]>>,
    share: f32,
}

/// What has to be written into the texture now.
#[derive(Debug, Default, PartialEq)]
struct Due {
    map: Option<Arc<[u8]>>,
    share: Option<f32>,
}

impl Written {
    /// What `texture` lacks to show `lamps`, which counts as written from now on. Before there is
    /// a map nothing is due: the texture's zeros are a share of 0.
    fn due(&mut self, texture: TextureId, lamps: &ExtractedLamps) -> Due {
        let Some(map) = &lamps.map else {
            return Due::default();
        };
        let holds_the_map = self.texture == Some(texture)
            && self.map.as_ref().is_some_and(|held| Arc::ptr_eq(held, map));
        // The map's own point of the hour is 0, so a new map needs the share again.
        let due = Due {
            map: (!holds_the_map).then(|| map.clone()),
            share: (!holds_the_map || self.share != lamps.share).then_some(lamps.share),
        };
        *self = Self {
            texture: Some(texture),
            map: Some(map.clone()),
            share: lamps.share,
        };
        due
    }
}

fn extract_the_lamps(
    map: Extract<Res<LampMap>>,
    share: Extract<Res<LampShare>>,
    mut lamps: ResMut<ExtractedLamps>,
) {
    lamps.map.clone_from(&map.0);
    lamps.share = share.0;
}

fn write_the_lamps(
    lamps: Res<ExtractedLamps>,
    images: Res<RenderAssets<GpuImage>>,
    queue: Res<RenderQueue>,
    mut written: Local<Written>,
) {
    let Some(gpu) = images.get(MAP.id()) else {
        return;
    };
    let due = written.due(gpu.texture.id(), &lamps);
    if let Some(map) = due.map {
        write_texels(&queue, gpu, 0, &map, gpu.texture_descriptor.size);
    }
    if let Some(share) = due.share {
        let point = texel([share, 0.0, 0.0, 0.0]);
        write_texels(&queue, gpu, SHARE_AT as u32, &point, Extent3d::default());
    }
}

/// Writes `size` texels into the texture's first rows, from `column` on.
fn write_texels(queue: &RenderQueue, gpu: &GpuImage, column: u32, bytes: &[u8], size: Extent3d) {
    let mut at = gpu.texture.as_image_copy();
    at.origin.x = column;
    let layout = TexelCopyBufferLayout {
        offset: 0,
        bytes_per_row: Some(size.width * TEXEL_BYTES as u32),
        rows_per_image: None,
    };
    queue.write_texture(at, bytes, layout, size);
}

// ---- The row ---------------------------------------------------------------------------------

/// The choice's key: `game.gfx_lantern_light` in the settings file.
const LANTERN_LIGHT_SETTING: &str = "gfx_lantern_light";

/// The Game tab's "Lantern light" row, as the player chose.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
enum LanternLight {
    #[default]
    On,
    Off,
}

/// A stored `game.gfx_lantern_light` value that is neither `on` nor `off`.
#[derive(Debug, PartialEq, Eq)]
struct UnknownLanternLight(String);

impl fmt::Display for UnknownLanternLight {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(
            formatter,
            "the Lantern light value {:?} is not on or off",
            self.0
        )
    }
}

impl std::error::Error for UnknownLanternLight {}

impl LanternLight {
    const ALL: [Self; 2] = [Self::On, Self::Off];

    /// The value the settings file stores.
    fn stored(self) -> &'static str {
        match self {
            Self::On => "on",
            Self::Off => "off",
        }
    }

    /// The setting a stored value names; a missing one is the default.
    fn from_stored(value: Option<&str>) -> Result<Self, UnknownLanternLight> {
        let Some(value) = value else {
            return Ok(Self::default());
        };
        Self::ALL
            .into_iter()
            .find(|setting| setting.stored() == value)
            .ok_or_else(|| UnknownLanternLight(value.to_owned()))
    }
}

/// Keeps [`LanternLight`] at the stored choice. An unknown value counts as the default and is
/// warned of once.
fn read_the_setting(
    settings: Res<Settings>,
    mut row: ResMut<LanternLight>,
    mut has_warned: Local<bool>,
) {
    let stored = settings.game_value(LANTERN_LIGHT_SETTING);
    let chosen = LanternLight::from_stored(stored).unwrap_or_else(|unknown| {
        let default = LanternLight::default();
        if !std::mem::replace(&mut *has_warned, true) {
            warn!("{unknown}; it counts as {}", default.stored());
        }
        default
    });
    row.set_if_neq(chosen);
}

fn lantern_light_row(text: &HomeText) -> GameRow {
    let choice = |setting: LanternLight| GameChoice {
        value: setting.stored().to_owned(),
        label: text
            .line(&format!("lantern_light.{}", setting.stored()))
            .to_owned(),
    };
    GameRow {
        key: LANTERN_LIGHT_SETTING.to_owned(),
        label: text.line("lantern_light.label").to_owned(),
        choices: LanternLight::ALL.map(choice).to_vec(),
        default: LanternLight::default().stored().to_owned(),
    }
}

/// Adds the row on the Game tab, below every graphics row there is at start-up. `needs_stone` says
/// when it counts, for the stone's shader draws the light.
pub(in crate::home) fn add_row(app: &mut App, needs_stone: fn(&HomeText) -> RowCondition) {
    let register_the_row = move |text: Res<HomeText>,
                                 mut rows: ResMut<GameRows>,
                                 mut conditions: ResMut<RowConditions>| {
        rows.register_game_row(lantern_light_row(&text))
            .and_then(|()| conditions.enable_when(LANTERN_LIGHT_SETTING, needs_stone(&text)))
            .unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
    };
    app.add_systems(
        Startup,
        register_the_row
            .after(GameTabRow::StoneGrain)
            .run_if(resource_exists::<GameRows>)
            .run_if(resource_exists::<HomeText>),
    );
}

// ---- Wiring ----------------------------------------------------------------------------------

/// Makes the map that every stone material binds: all zeros, so no light, until lamps are read.
pub(in crate::home) fn add_map(app: &mut App) {
    if !app.world().contains_resource::<Assets<Image>>() {
        app.init_asset::<Image>();
    }
    let size = Extent3d {
        width: MAP_WIDTH as u32,
        height: MAP_HEIGHT as u32,
        depth_or_array_layers: 1,
    };
    let map = Image::new_uninit(
        size,
        TextureDimension::D2,
        TextureFormat::Rgba16Float,
        RenderAssetUsages::default(),
    );
    app.world_mut()
        .resource_mut::<Assets<Image>>()
        .insert(MAP.id(), map)
        .expect("a fixed id takes any asset");
}

/// Registers the shader module, whether or not any stone is lit.
pub(in crate::home) fn add_shader(shaders: &mut Assets<Shader>) {
    shaders
        .insert(SHADER.id(), Shader::from_wesl(SOURCE, SHADER_PATH))
        .expect("a fixed id takes any asset");
}

/// Lets the lamps light a stone's pipeline.
pub(in crate::home) fn specialize(descriptor: &mut RenderPipelineDescriptor) {
    if let Some(fragment) = descriptor.fragment.as_mut() {
        fragment.shader_defs.push(SHADER_DEF.into());
    }
}

/// Reads the lamps of the city and the hour, and with a renderer writes them to the map.
pub(in crate::home) fn add(app: &mut App) {
    let table = LampTable::parse(LAMPS_RON)
        .unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
    app.insert_resource(table)
        .init_resource::<LanternLight>()
        .init_resource::<LampShare>()
        .init_resource::<LampMap>()
        .add_systems(
            PreUpdate,
            read_the_setting
                .after(SettingsSystems::Apply)
                .run_if(resource_exists_and_changed::<Settings>),
        )
        .add_systems(
            PostUpdate,
            (
                work_out_the_share.in_set(UpdateGlow),
                // A node that has just arrived knows its place only after this.
                (mark_lamps, map_the_lamps)
                    .chain()
                    .after(TransformSystems::Propagate),
            ),
        );
    add_writer(app);
}

fn add_writer(app: &mut App) {
    let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    render_app
        .init_resource::<ExtractedLamps>()
        .add_systems(ExtractSchedule, extract_the_lamps)
        .add_systems(
            Render,
            write_the_lamps.in_set(RenderSystems::PrepareResources),
        );
}

#[cfg(test)]
mod tests {
    use std::{f32::consts::FRAC_PI_2, fs, path::PathBuf};

    use bevy::{
        asset::{AssetEvent, AssetPlugin},
        ecs::schedule::{ScheduleLabel, SingleThreadedExecutor},
        transform::TransformPlugin,
    };
    use gt_settings::SetGameValue;

    use super::*;
    use crate::{
        home::{
            art::water::{StoneMaterial, test_stone_material},
            game_tab::fixtures::open_the_tab_with,
            light::daylight_pm,
            live_home_app,
            row_conditions::fixtures::{choice_value, row_holding, row_is_grey, row_shows},
            tests::add_headless_visibility,
        },
        tests::{Scratch, launch_app_with, logged_by},
    };

    const LABEL: &str = "Lantern light";
    const NOON_TICK: af_home::time::HomeTick = 100;
    const NIGHT_TICK: af_home::time::HomeTick = 220;
    const ROOT: Vec3 = Vec3::new(0.0, 1600.0, 0.0);
    const ROW: &str = "(node: \"a-\", flame: (0.0, 1.0, 0.0), colour: (1.0, 0.5, 0.2), \
                       strength: 1000.0, reach_m: 3.0, above_m: 1.0)";

    fn table() -> LampTable {
        LampTable::parse(LAMPS_RON).expect("the shipped table")
    }

    fn kind(node: &str) -> usize {
        let kinds = table().kinds;
        let place = kinds.iter().position(|kind| kind.node == node);
        place.unwrap_or_else(|| panic!("no kind {node}"))
    }

    fn refusal(rows: &[String]) -> String {
        let text = format!("(lamps: [{}])", rows.join(", "));
        LampTable::parse(&text).expect_err("refused").to_string()
    }

    #[test]
    fn the_table_reads_and_refuses_a_bad_row() {
        assert_eq!(table().kinds.len(), 5);
        let changed = |from: &str, to: &str| {
            assert!(ROW.contains(from), "{from}");
            ROW.replace(from, to)
        };
        let bad = [
            (changed("reach_m: 3.0", "reach_m: 0.0"), "above zero"),
            (changed("above_m: 1.0", "above_m: -1.0"), "above zero"),
            (changed("strength: 1000.0", "strength: 0.0"), "above zero"),
            (changed("0.5, 0.2", "0.0, 0.2"), "above zero"),
            (changed("strength: 1000.0", "strength: inf"), "not finite"),
            (
                changed("flame: (0.0, 1.0", "flame: (0.0, NaN"),
                "not finite",
            ),
            (changed("strength: 1000.0", "strength: 1e12"), "too strong"),
            (changed("\"a-\"", "\"\""), "empty node name"),
            (changed("above_m", "below_m"), "below_m"),
        ];
        for (row, reason) in bad {
            let refused = refusal(std::slice::from_ref(&row));
            assert!(refused.contains(reason), "{row}: {refused}");
        }
        for second in [ROW.to_owned(), changed("\"a-\"", "\"a-b-\"")] {
            let refused = refusal(&[ROW.to_owned(), second]);
            assert!(refused.contains("begins with"), "{refused}");
        }
        assert!(refusal(&[]).contains("no lamp"));
    }

    #[test]
    fn a_lamps_flame_follows_its_nodes_place_turn_and_scale() {
        let node = GlobalTransform::from(Transform {
            translation: Vec3::new(10.0, 20.0, 30.0),
            rotation: Quat::from_rotation_y(FRAC_PI_2),
            scale: Vec3::splat(2.0),
        });
        let lamp = LampNode(kind("city-lamp-bridge-near-"));

        let flames = table().flames([(&lamp, &node)].into_iter());

        let expected = Vec3::new(10.06, 24.94, 30.0);
        assert!(
            flames[0].at.abs_diff_eq(expected, 1.0e-4),
            "{}",
            flames[0].at
        );
    }

    /// A root and the plugin's own systems, without a renderer.
    fn lamp_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), TransformPlugin));
        add_map(&mut app);
        add(&mut app);
        app.world_mut()
            .spawn((CityRoot, Transform::from_translation(ROOT)));
        app
    }

    fn spawn_node(app: &mut App, name: &str, at: Vec3) -> Entity {
        app.world_mut()
            .spawn((Name::new(name.to_owned()), Transform::from_translation(at)))
            .id()
    }

    fn map_of(app: &App) -> Option<Arc<[u8]>> {
        app.world().resource::<LampMap>().0.clone()
    }

    #[test]
    fn only_the_near_level_counts_so_a_lamp_counts_once() {
        let mut app = lamp_app();
        for level in ["near", "middle", "far"] {
            let name = format!("stair-lantern-{level}-01");
            spawn_node(&mut app, &name, ROOT);
        }
        let mesh = spawn_node(&mut app, "stair-lantern-near-01", ROOT);
        app.world_mut().entity_mut(mesh).insert(Mesh3d::default());
        for other in ["stair-lantern-near-", "stair-lantern-near-01.Stone"] {
            spawn_node(&mut app, other, ROOT);
        }
        spawn_node(&mut app, "stair-lantern-head-near-07", ROOT);

        app.update();

        let mut lamps = app.world_mut().query::<&LampNode>();
        let mut found: Vec<usize> = lamps.iter(app.world()).map(|lamp| lamp.0).collect();
        found.sort_unstable();
        assert_eq!(
            found,
            [
                kind("stair-lantern-near-"),
                kind("stair-lantern-head-near-")
            ]
        );
    }

    fn half_value(bits: u16) -> f32 {
        let sign = if bits & 0x8000 == 0 { 1.0 } else { -1.0 };
        let exponent = i32::from((bits >> 10) & 0x1f);
        let mantissa = f32::from(bits & 0x3ff);
        match exponent {
            0 => sign * mantissa * 2.0_f32.powi(-24),
            _ => sign * (1.0 + mantissa / 1024.0) * 2.0_f32.powi(exponent - 15),
        }
    }

    fn point_of(map: &[u8], column: usize, row: usize) -> [f32; 4] {
        let start = (row * MAP_WIDTH + column) * TEXEL_BYTES;
        std::array::from_fn(|channel| {
            let at = start + 2 * channel;
            half_value(u16::from_le_bytes([map[at], map[at + 1]]))
        })
    }

    /// The lamps a cell holds, as kinds and places in the world.
    fn held_by(map: &[u8], grid: Grid, column: usize, row: usize) -> Vec<(usize, Vec3)> {
        let middle = grid.middle(column, row);
        let middle = Vec3::new(middle.x, grid.base, middle.y);
        [column, CELL_COLUMNS + column]
            .into_iter()
            .map(|column| point_of(map, column, 1 + row))
            .filter(|entry| entry[3] > 0.0)
            .map(|[x, y, z, kind]| (kind as usize - 1, middle + Vec3::new(x, y, z)))
            .collect()
    }

    /// 351 lamps of every kind, strewn close enough that cells are contested.
    fn made_up_flames(kinds: usize) -> Vec<Flame> {
        let mut seed = 0x2545_f491_u32;
        let mut up_to = move |span: f32| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1 << 24) as f32 * span
        };
        (0..351)
            .map(|place| {
                let (x, y, z) = (up_to(200.0), up_to(60.0), up_to(200.0));
                Flame {
                    at: ROOT + Vec3::new(x - 100.0, y, z - 100.0),
                    kind: place % kinds,
                }
            })
            .collect()
    }

    #[test]
    fn each_cell_has_its_two_nearest_lamps_and_none_out_of_reach() {
        let table = table();
        let grid = Grid::of_root(ROOT);
        let flames = made_up_flames(table.kinds.len());
        let map = make_map(&table, grid, &flames).into_bytes();
        let strewn = |middle: Vec2| middle.abs().max_element() < 120.0;
        let mut most_reaching = 0;

        let cells =
            (0..CELL_ROWS).flat_map(|row| (0..CELL_COLUMNS).map(move |column| (column, row)));
        for (column, row) in cells {
            let middle = grid.middle(column, row);
            if !strewn(middle) {
                assert_eq!(held_by(&map, grid, column, row), []);
                continue;
            }
            let mut reaching: Vec<(f32, &Flame)> = flames
                .iter()
                .filter(|flame| {
                    let past_the_cell = (flame.at.xz() - middle).abs() - Vec2::ONE;
                    past_the_cell.max(Vec2::ZERO).length() < table.kinds[flame.kind].reach_m
                })
                .map(|flame| (middle.distance(flame.at.xz()), flame))
                .collect();
            reaching.sort_by(|first, second| first.0.total_cmp(&second.0));
            most_reaching = most_reaching.max(reaching.len());

            let held = held_by(&map, grid, column, row);

            assert_eq!(held.len(), reaching.len().min(2), "cell {column}, {row}");
            for ((kind, at), (_, flame)) in held.into_iter().zip(reaching) {
                assert_eq!(kind, flame.kind, "cell {column}, {row}");
                assert!(at.abs_diff_eq(flame.at, 0.04), "{at} for {}", flame.at);
            }
        }
        assert!(most_reaching > 2, "no cell was contested");
    }

    #[test]
    fn a_half_float_holds_a_lamps_place_to_4_cm() {
        let bits = [0.0, 1.0, -2.0, 1600.0, 65_504.0, 1.0e6].map(half_bits);
        assert_eq!(bits, [0x0000, 0x3c00, 0xc000, 0x6640, 0x7bff, 0x7c00]);
        for centimetres in -12_800..=12_800 {
            let metres = centimetres as f32 / 100.0;
            let held = half_value(half_bits(metres));
            assert!((held - metres).abs() <= 0.04, "{metres} as {held}");
        }
        let grid = Grid::of_root(ROOT);
        for whole in [grid.west, grid.north, CELL_M, grid.base] {
            assert_eq!(half_value(half_bits(whole)), whole);
        }
    }

    #[test]
    fn the_map_is_made_once_the_lamps_stand_still_and_a_lamp_that_leaves_takes_its_light() {
        let mut app = lamp_app();
        let at = ROOT + Vec3::new(11.0, 3.0, 21.0);
        let lamp = spawn_node(&mut app, "stair-lantern-near-01", at);
        let grid = Grid::of_root(ROOT);
        let (column, row) = ((11 + 492) / 2, (21 + 380) / 2);

        app.update();
        assert_eq!(map_of(&app), None, "they have only just arrived");
        app.update();
        let map = map_of(&app).expect("a map");
        let flame = at + Vec3::Y * 7.3;
        let held = held_by(&map, grid, column, row);
        assert_eq!(held.len(), 1);
        assert!(held[0].1.abs_diff_eq(flame, 0.04), "{}", held[0].1);
        app.update();
        let still = map_of(&app).expect("a map");
        assert!(Arc::ptr_eq(&map, &still), "a still city makes no map");

        app.world_mut().despawn(lamp);
        app.update();
        app.update();

        let emptied = map_of(&app).expect("a map");
        assert_eq!(held_by(&emptied, grid, column, row), []);
    }

    #[test]
    fn the_lamps_are_out_by_day_with_the_row_off_and_without_a_table_light() {
        let light = |tick| TableLight {
            daylight_pm: daylight_pm(tick),
        };
        let (noon, night) = (light(NOON_TICK), light(NIGHT_TICK));
        assert_eq!(share_of(Some(&noon), LanternLight::On), 0.0);
        assert_eq!(share_of(Some(&night), LanternLight::On), 1.0);
        assert_eq!(share_of(Some(&night), LanternLight::Off), 0.0);
        assert_eq!(share_of(None, LanternLight::On), 0.0);
    }

    fn extracted(app: &App) -> ExtractedLamps {
        ExtractedLamps {
            map: map_of(app),
            share: app.world().resource::<LampShare>().0,
        }
    }

    #[test]
    fn a_change_of_the_hour_writes_one_point_and_touches_no_material_or_image() {
        let mut app = lamp_app();
        app.init_asset::<StoneMaterial>();
        app.world_mut()
            .resource_mut::<Assets<StoneMaterial>>()
            .add(test_stone_material());
        spawn_node(&mut app, "stair-lantern-near-01", ROOT);
        app.insert_resource(TableLight {
            daylight_pm: daylight_pm(NOON_TICK),
        });
        app.update();
        app.update();
        let texture = TextureId::new();
        let mut written = Written::default();
        let first = written.due(texture, &extracted(&app));
        assert_eq!((first.map.is_some(), first.share), (true, Some(0.0)));
        let world = app.world();
        let mut images = world
            .resource::<Messages<AssetEvent<Image>>>()
            .get_cursor_current();
        let mut materials = world
            .resource::<Messages<AssetEvent<StoneMaterial>>>()
            .get_cursor_current();

        app.insert_resource(TableLight {
            daylight_pm: daylight_pm(NIGHT_TICK),
        });
        app.update();
        app.update();

        assert_eq!(images.read(app.world().resource()).count(), 0);
        assert_eq!(materials.read(app.world().resource()).count(), 0);
        let at_night = Due {
            map: None,
            share: Some(1.0),
        };
        assert_eq!(written.due(texture, &extracted(&app)), at_night);
        assert_eq!(written.due(texture, &extracted(&app)), Due::default());
    }

    #[test]
    fn a_new_texture_gets_the_whole_map_again_and_nothing_is_due_without_one() {
        let lamps = ExtractedLamps {
            map: Some(vec![0; TEXEL_BYTES].into()),
            share: 0.5,
        };
        let mut written = Written::default();
        assert_eq!(
            written.due(TextureId::new(), &ExtractedLamps::default()),
            Due::default()
        );
        written.due(TextureId::new(), &lamps);

        let due = written.due(TextureId::new(), &lamps);

        assert_eq!((due.map, due.share), (lamps.map.clone(), Some(0.5)));
    }

    /// The number the shader calls `name`.
    fn shader_number(name: &str) -> f32 {
        SOURCE
            .lines()
            .find_map(|line| {
                let (constant, value) = line.strip_prefix("const ")?.split_once(": ")?;
                let (_, value) = value.split_once(" = ")?;
                (constant == name).then_some(value.strip_suffix(';')?)
            })
            .and_then(|number| number.parse().ok())
            .unwrap_or_else(|| panic!("{name} in the shader"))
    }

    #[test]
    fn the_shader_and_the_game_lay_the_map_out_alike() {
        for (name, value) in [
            ("SHARE_AT", SHARE_AT as f32),
            ("GRID_AT", GRID_AT as f32),
            ("KINDS_AT", KINDS_AT as f32),
            ("KIND_POINTS", KIND_POINTS as f32),
            ("CELL_COLUMNS", CELL_COLUMNS as f32),
            ("CELL_ROWS", CELL_ROWS as f32),
            ("CANDELA_PER_UNIT", CANDELA_PER_UNIT),
        ] {
            assert_eq!(shader_number(name), value, "{name}");
        }
        assert_eq!((CELL_COLUMNS, CELL_ROWS), (493, 381));
    }

    /// The installed city's stair lanterns, the only lamps it has, or why there are none to read.
    fn installed_lanterns() -> Result<Vec<u8>, String> {
        let city = std::env::var_os("AETHERFALL_CITY_DIR")
            .map(PathBuf::from)
            .or_else(|| {
                let data = std::env::home_dir()?.join(".local/share/aetherfall");
                Some(data.join(crate::home::art::city::INSTALLED.folder_in_data))
            })
            .ok_or("no home folder")?;
        let model = city.join("modules/detail/stair-lanterns.glb");
        fs::read(&model).map_err(|error| format!("{}: {error}", model.display()))
    }

    #[test]
    fn every_installed_lamps_reach_lies_inside_the_map() {
        let glb = match installed_lanterns() {
            Ok(glb) => glb,
            Err(reason) => return eprintln!("skipped: {reason}"),
        };
        let length = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        let json: serde_json::Value = serde_json::from_slice(&glb[20..20 + length]).unwrap();
        let table = table();
        let grid = Grid::of_root(Vec3::ZERO);
        let mut lamps = 0;

        for node in json["nodes"].as_array().expect("nodes") {
            let name = node["name"].as_str().unwrap_or_default();
            let Some(kind) = table.kind_of(name) else {
                continue;
            };
            let along = |axis: usize| node["translation"][axis].as_f64().unwrap_or(0.0) as f32;
            let place = Vec2::new(along(0), along(2));
            assert!(grid.holds(place, table.kinds[kind].reach_m), "{name}");
            lamps += 1;
        }
        assert!(lamps > 0, "no lamp was read");
    }

    #[test]
    fn the_map_covers_the_whole_city() {
        let grid = Grid::of_root(Vec3::ZERO);
        for corner in [(WEST_M, NORTH_M), (EAST_M, SOUTH_M)] {
            let corner = Vec2::new(f32::from(corner.0), f32::from(corner.1));
            assert!(grid.holds(corner, 0.0), "{corner}");
        }
    }

    #[test]
    fn the_lantern_light_is_on_unless_the_file_says_off() {
        let table = [
            (None, Ok(LanternLight::On)),
            (Some("on"), Ok(LanternLight::On)),
            (Some("off"), Ok(LanternLight::Off)),
            (Some("no"), Err(UnknownLanternLight("no".to_owned()))),
        ];
        for (stored, expected) in table {
            assert_eq!(LanternLight::from_stored(stored), expected, "{stored:?}");
        }
    }

    fn store_settings(scratch: &Scratch, lines: &str) {
        std::fs::write(scratch.0.join("settings.txt"), lines).expect("a settings file");
    }

    #[test]
    fn an_unknown_stored_value_counts_as_on_with_one_warning() {
        let scratch = Scratch::new("lantern-light-unknown");
        store_settings(&scratch, "game.gfx_lantern_light = wild\n");
        let mut launched = None;

        let log = logged_by(&scratch, || {
            let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
            app.edit_schedule(PreUpdate.intern(), |schedule| {
                schedule.set_executor(SingleThreadedExecutor::new());
            });
            app.update();
            // Another row's Apply changes the settings and reads the stored value again.
            for aa in ["taa", "smaa"] {
                app.world_mut().write_message(SetGameValue {
                    key: "gfx_aa".to_owned(),
                    value: aa.to_owned(),
                });
                app.update();
            }
            launched = Some(app);
        });

        let app = launched.expect("launched");
        assert_eq!(*app.world().resource::<LanternLight>(), LanternLight::On);
        assert_eq!(log.matches("\"wild\" is not on or off").count(), 1, "{log}");
    }

    #[test]
    fn the_row_can_be_changed_only_while_the_city_stone_is_on() {
        for (stone, grey) in [("off", true), ("medium", false), ("strong", false)] {
            let scratch = Scratch::new(&format!("lantern-light-row-{stone}"));
            store_settings(&scratch, &format!("game.gfx_city_stone = {stone}\n"));
            let mut app = live_home_app(&scratch, add_headless_visibility);

            open_the_tab_with(&mut app, LABEL);

            assert_eq!(row_is_grey(&mut app, LABEL), grey, "City stone {stone}");
            assert_eq!(
                row_shows(&mut app, LABEL, "Only with City stone on"),
                grey,
                "City stone {stone}"
            );
            let row = row_holding(&mut app, LABEL);
            assert_eq!(choice_value(app.world(), row), "On", "City stone {stone}");
        }
    }
}
