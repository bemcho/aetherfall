//! The Cut 0 contact sheet: the cards it shows, the Tallies cast from them, the quiz, and the
//! files `af-tally sheet` writes (ADD L930 to L933; M19 plan Task 10).
//!
//! Integer only. A layout is whole pixels, a distance comes from `distance.rs`, and a raster hash
//! is the pinned one of `raster.rs`.

use crate::GENERATOR_VERSION;
use crate::crown::{CrownInput, turn_mdeg};
use crate::data::{Glyphs, Rgb, StepA};
use crate::distance::{Distance, distance};
use crate::height::{Tally, build_tally};
use crate::raster::raster_hash;
use crate::render::{BYTES_PER_PIXEL, Image, Look, OPAQUE, over_background, render, resample};
use crate::seed::{Casting, LedgerId, Owner, ProfileKey, cast};
use crate::spec::{Parent, TallyKind, TallySpec};
use af_cards::hash::HashValue::Str;
use af_cards::hash::h;
use af_cards::use_row::Area::{Horizon, People, Planet, Science, War};
use af_cards::use_row::{Area, Field};
use af_sim::ids::Faction;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Display;
use std::fs::{self, File};
use std::iter::once;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// The key of "the player": the one the reals, kinds and Braids are cast with.
pub const PLAYER_KEY: usize = 0;
/// The flag `distances.txt` puts on a Braid that is nearer to a Real than to every other Braid
/// (ADD L851's release condition).
pub const NEARER_A_REAL: &str = "NEARER_A_REAL";
pub const DISTANCES_FILE: &str = "distances.txt";

const BUILTIN_CARDS: &str = include_str!("../tests/fixtures/sheet_cards.ron");
const CHECKED: &str = "load_sheet_cards checked this";
const QUIZ_DOMAIN: &str = "QUIZ";
const REPEAT_DOMAIN: &str = "REPEAT";
const REPEAT_SUFFIX: &str = "@repeat";
const PARTIAL_FOLDER: &str = ".partial";
const TOKENS_FOLDER: &str = "tokens";
/// A sheet needs a second key to show a repeated casting and a second Braid to compare a Braid with.
const MIN_KEYS: usize = 2;
const MIN_BRAIDS: usize = 2;
/// The Real Tallies a Braid is shown beside are of this tier (MOCK "Three Braids").
const BRAID_COMPARISON_TIER: u8 = 3;
/// Space round and between the tiles of a grid, in pixels.
const GUTTER_PX: u32 = 8;
const MDEG_PER_DEGREE: i32 = 1_000;

/// The golden set (A12): the six fields, in field order, by tiers 1 to 5 and kinds Real and Relic.
const FIELDS: [Field; 6] = [
    Field::ENG,
    Field::MAT,
    Field::PHY,
    Field::COM,
    Field::BIO,
    Field::PLA,
];
const GOLDEN_TIERS: std::ops::RangeInclusive<u8> = 1..=5;
const GOLDEN_KINDS: [TallyKind; 2] = [TallyKind::Real, TallyKind::Relic];
const PRIMER_TIER: u8 = 1;
const REAL_TAGS_PER_FIELD: usize = 5;
const RELIC_TAG_K: u8 = 6;

/// The three areas of each tag, by field and then by the tag's position k - 1 (V3 frame 3).
const TAG_AREAS: [[[Area; 3]; 6]; 6] = [
    // ENG: structures, damping, machines, fabrication, testing, anchor-craft (V3 L441 to L446)
    [
        [War, People, Planet],
        [Science, Planet, Horizon],
        [War, People, Science],
        [War, People, Horizon],
        [Science, People, Planet],
        [Science, Planet, Horizon],
    ],
    // MAT: stone-ceramics, composites, self-repair, chemistry, energy-materials, hull-stone (L447 to L452)
    [
        [War, Planet, People],
        [War, Science, Horizon],
        [Science, Planet, People],
        [Science, Planet, Horizon],
        [War, People, Horizon],
        [Planet, People, Horizon],
    ],
    // PHY: flight, fields, sensing, propulsion, quantum-matter, gravity-lift (L453 to L458)
    [
        [War, People, Horizon],
        [War, Planet, People],
        [Science, Planet, People],
        [Science, People, Horizon],
        [Science, Planet, Horizon],
        [War, Science, Horizon],
    ],
    // COM: signals, reckoning, learning-machines, language, control, the-link (L459 to L464)
    [
        [War, People, Horizon],
        [War, Science, People],
        [Science, Planet, Horizon],
        [Science, People, Horizon],
        [War, Planet, Horizon],
        [Science, Planet, People],
    ],
    // BIO: growth, medicine, ecology, heredity, closed-life, living-links (L465 to L470)
    [
        [People, Science, Horizon],
        [War, People, Science],
        [War, Planet, Horizon],
        [Science, Planet, Horizon],
        [People, Planet, Horizon],
        [War, Planet, People],
    ],
    // PLA: weather, climate, giant-planets, deep-survey, recovery, the-tide (L471 to L476)
    [
        [Science, People, Planet],
        [Science, Planet, People],
        [Science, Planet, Horizon],
        [War, Science, Horizon],
        [War, Planet, Horizon],
        [War, Planet, People],
    ],
];

/// One card of the sheet, named as its cell is.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SheetCard {
    pub name: String,
    pub spec: TallySpec,
}

/// The cards of the sheet and the profile keys they are cast with (ADD L932).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SheetCards {
    /// `keys[PLAYER_KEY]` is the player's; the others cast the castings.
    pub keys: Vec<(u64, u64)>,
    pub ledger_id: u64,
    pub faction: Faction,
    pub day_known: u16,
    /// Field by field, tier by tier.
    pub reals: Vec<SheetCard>,
    pub kinds: Vec<SheetCard>,
    pub braids: Vec<SheetCard>,
    /// The card cast from every key for the castings question.
    pub castings_of: String,
    pub print_preview: Vec<String>,
}

pub fn load_sheet_cards(text: &str) -> Result<SheetCards, String> {
    let cards: SheetCards = ron::from_str(text).map_err(|error| format!("sheet cards: {error}"))?;
    cards.check()?;
    Ok(cards)
}

/// The sheet the addendum lists (ADD L932, D14); a broken shipped file is a build bug.
pub fn builtin_sheet_cards() -> SheetCards {
    load_sheet_cards(BUILTIN_CARDS).expect("tests/fixtures/sheet_cards.ron is valid")
}

impl SheetCards {
    /// Reals, then kinds, then Braids: the order of the cells and of the quiz's names.
    fn all(&self) -> impl Iterator<Item = &SheetCard> + '_ {
        self.reals.iter().chain(&self.kinds).chain(&self.braids)
    }

    fn card(&self, name: &str) -> Option<&SheetCard> {
        self.all().find(|card| card.name == name)
    }

    pub fn owner(&self, key_index: usize) -> Owner {
        let (high, low) = self.keys[key_index];
        Owner {
            profile: ProfileKey { high, low },
            ledger: LedgerId(self.ledger_id),
            faction: self.faction,
        }
    }

    fn real_fields(&self) -> usize {
        let fields: BTreeSet<Field> = self.reals.iter().map(|card| card.spec.field).collect();
        fields.len()
    }

    /// The tiers of a field: the columns of the reals grid.
    fn real_columns(&self) -> usize {
        self.reals.len() / self.real_fields()
    }

    /// The Real Tally a Braid's parent is shown beside: its crown's field, at tier 3.
    fn comparison_real(&self, parent: &Parent) -> Option<&SheetCard> {
        let field = crown_field(parent);
        let is_comparison =
            |card: &&SheetCard| card.spec.field == field && card.spec.tier == BRAID_COMPARISON_TIER;
        self.reals.iter().find(is_comparison)
    }

    /// The first name a second card of the reals, kinds and Braids already has.
    fn duplicate_name(&self) -> Option<&str> {
        let mut seen = BTreeSet::new();
        self.all()
            .map(|card| card.name.as_str())
            .find(|name| !seen.insert(*name))
    }

    fn check(&self) -> Result<(), String> {
        if let Some(card) = self.all().find(|card| card.name != card.spec.card_id) {
            return Err(format!(
                "sheet card {:?} has a spec with card_id {:?}",
                card.name, card.spec.card_id
            ));
        }
        if let Some(name) = self.duplicate_name() {
            return Err(format!("sheet card {name:?} is listed more than once"));
        }
        for name in once(&self.castings_of).chain(&self.print_preview) {
            if self.card(name).is_none() {
                return Err(format!(
                    "{name:?} is named by the sheet but is not a card of it"
                ));
            }
        }
        if self.keys.len() < MIN_KEYS || self.braids.len() < MIN_BRAIDS {
            return Err(format!(
                "a sheet needs at least {MIN_KEYS} keys and {MIN_BRAIDS} Braids, not {} and {}",
                self.keys.len(),
                self.braids.len()
            ));
        }
        if self.print_preview.is_empty() {
            return Err("print_preview is empty: a sheet previews at least one card".to_string());
        }
        if self.reals.is_empty() || !self.reals.len().is_multiple_of(self.real_fields()) {
            return Err("the reals must hold the same number of tiers for every field".to_string());
        }
        for braid in &self.braids {
            let parents = braid
                .spec
                .braid
                .as_ref()
                .ok_or_else(|| format!("sheet braid {:?} has no parents", braid.name))?;
            for parent in [&parents.stem, &parents.graft] {
                if self.comparison_real(parent).is_none() {
                    return Err(format!(
                        "sheet braid {:?} has a parent with no Real tier-{BRAID_COMPARISON_TIER} card beside it",
                        braid.name
                    ));
                }
            }
        }
        Ok(())
    }
}

/// The field of the crown a parent shows: its own, or for a Braid its stem's (ADD L689).
fn crown_field(parent: &Parent) -> Field {
    match &parent.spec.braid {
        None => parent.spec.field,
        Some(braid) => crown_field(&braid.stem),
    }
}

// The golden set.

/// 64 fixed Tallies (A12, ADD L722): the six fields by tiers 1 to 5 by kinds Real and Relic, the
/// sheet's Story Tally and its three Braids. Cast them with `keys[PLAYER_KEY]`.
pub fn golden_set() -> Vec<SheetCard> {
    let sheet = builtin_sheet_cards();
    let mut golden = Vec::new();
    for field in FIELDS {
        for tier in GOLDEN_TIERS {
            for kind in GOLDEN_KINDS {
                golden.push(golden_card(field, tier, kind));
            }
        }
    }
    let stories = sheet
        .kinds
        .iter()
        .filter(|card| card.spec.kind == TallyKind::Story);
    golden.extend(stories.chain(&sheet.braids).cloned());
    golden
}

/// A Primer (tier 1 Real) or a Founding card (tier 1 Relic) has no areas; every other card has its
/// primary tag's three.
fn golden_card(field: Field, tier: u8, kind: TallyKind) -> SheetCard {
    let name = format!("golden:{}-{tier}-{}", lowercase(field), lowercase(kind));
    let primary_k = match kind {
        TallyKind::Real => real_primary_k(field, tier),
        _ => RELIC_TAG_K,
    };
    SheetCard {
        spec: TallySpec {
            card_id: name.clone(),
            kind,
            field,
            tier,
            primary_k,
            second_k: None,
            areas: (tier > PRIMER_TIER).then(|| tag_areas(field, primary_k)),
            braid: None,
        },
        name,
    }
}

fn lowercase(value: impl std::fmt::Debug) -> String {
    format!("{value:?}").to_lowercase()
}

/// A Real card's primary tag: 1 + (field index + tier) mod 5 (plan Task 10, the sheet's reals).
fn real_primary_k(field: Field, tier: u8) -> u8 {
    let slot = (field_index(field) + usize::from(tier)) % REAL_TAGS_PER_FIELD;
    1 + u8::try_from(slot).expect("a slot below five fits a byte")
}

fn field_index(field: Field) -> usize {
    FIELDS
        .iter()
        .position(|&candidate| candidate == field)
        .expect("FIELDS lists every field")
}

fn tag_areas(field: Field, k: u8) -> [Area; 3] {
    TAG_AREAS[field_index(field)][usize::from(k) - 1]
}

// Casting the cells.

/// One Tally of the sheet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    pub name: String,
    pub tally: Tally,
}

/// A cell still to be cast: the card, the key it is cast with and the name it goes by.
struct CellRequest<'a> {
    name: String,
    card: &'a SheetCard,
    key_index: usize,
}

fn casting_name(cards: &SheetCards, key_index: usize) -> String {
    format!("{}@key{key_index}", cards.castings_of)
}

fn repeat_name(cards: &SheetCards) -> String {
    format!("{}{REPEAT_SUFFIX}", cards.castings_of)
}

fn cell_requests(cards: &SheetCards) -> Vec<CellRequest<'_>> {
    let own = cards.all().map(|card| CellRequest {
        name: card.name.clone(),
        card,
        key_index: PLAYER_KEY,
    });
    let castings_card = cards.card(&cards.castings_of).expect(CHECKED);
    let castings = (0..cards.keys.len()).map(move |key_index| CellRequest {
        name: casting_name(cards, key_index),
        card: castings_card,
        key_index,
    });
    own.chain(castings).collect()
}

/// The reals, kinds and Braids with `keys[PLAYER_KEY]`, then the castings of `castings_of` with
/// each key, in key order.
pub fn cast_sheet(cards: &SheetCards, data: &StepA, glyphs: &Glyphs) -> Vec<Cell> {
    cast_timed(cards, data, glyphs)
        .into_iter()
        .map(|(cell, _)| cell)
        .collect()
}

/// Every cell of the sheet with the milliseconds `build_tally` took for it (ADD 7.3 item 8).
fn cast_timed(cards: &SheetCards, data: &StepA, glyphs: &Glyphs) -> Vec<(Cell, u32)> {
    let cast_request = |request: &CellRequest| {
        let owner = cards.owner(request.key_index);
        let started = Instant::now();
        let cell = cast_cell(
            &request.name,
            request.card,
            &owner,
            cards.day_known,
            data,
            glyphs,
        );
        let millis =
            u32::try_from(started.elapsed().as_millis()).expect("a raster takes less than 49 days");
        (cell, millis)
    };
    cell_requests(cards).iter().map(cast_request).collect()
}

/// The Tally of a card as `owner` holds it, named for its card.
pub fn cast_card(
    card: &SheetCard,
    owner: &Owner,
    day_known: u16,
    data: &StepA,
    glyphs: &Glyphs,
) -> Cell {
    cast_cell(&card.name, card, owner, day_known, data, glyphs)
}

fn cast_cell(
    name: &str,
    card: &SheetCard,
    owner: &Owner,
    day_known: u16,
    data: &StepA,
    glyphs: &Glyphs,
) -> Cell {
    let casting = casting_of(card, owner, day_known, data);
    Cell {
        name: name.to_string(),
        tally: build_tally(&card.spec, &casting, owner, data, glyphs),
    }
}

/// The first casting of the card for this owner: no other Tally of the profile is listed here.
fn casting_of(card: &SheetCard, owner: &Owner, day_known: u16, data: &StepA) -> Casting {
    cast(owner, &card.spec.card_id, day_known, &BTreeSet::new(), data)
}

// The quiz.

/// The positions of `names` sorted by H("QUIZ", name): a fixed order no one chose by hand.
pub fn quiz_order(names: &[String]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..names.len()).collect();
    order.sort_by_key(|&index| h(&[Str(QUIZ_DOMAIN), Str(&names[index])]));
    order
}

/// Which casting the castings question shows twice: H("REPEAT", castings_of) mod the key count.
pub fn repeated_casting(cards: &SheetCards) -> usize {
    let hash = h(&[Str(REPEAT_DOMAIN), Str(&cards.castings_of)]);
    (hash % cards.keys.len() as u64) as usize
}

/// The cards of the reading question in the order of its grid.
fn quiz_cards(cards: &SheetCards) -> Vec<&SheetCard> {
    let all: Vec<&SheetCard> = cards.all().collect();
    let names: Vec<String> = all.iter().map(|card| card.name.clone()).collect();
    quiz_order(&names)
        .into_iter()
        .map(|index| all[index])
        .collect()
}

/// For each slot of the castings grid the casting it shows: every casting once and one of them
/// again, the repeat standing among the others by the quiz order of its own name.
fn castings_grid(cards: &SheetCards) -> Vec<usize> {
    let count = cards.keys.len();
    let names: Vec<String> = (0..count)
        .map(|key_index| casting_name(cards, key_index))
        .chain(once(repeat_name(cards)))
        .collect();
    let repeated = repeated_casting(cards);
    quiz_order(&names)
        .into_iter()
        .map(|slot| if slot == count { repeated } else { slot })
        .collect()
}

// Images.

/// One cell drawn: at each sheet size on the background, and at the icon size on nothing.
struct CellImages {
    on_background: BTreeMap<u32, Image>,
    icon: Image,
}

impl CellImages {
    fn at(&self, px: u32) -> &Image {
        self.on_background
            .get(&px)
            .expect("every size of the sheet is drawn")
    }
}

/// The smallest sheet size, the 64 px icon of ADD L786.
fn icon_px(data: &StepA) -> u32 {
    data.sheet
        .sizes_px
        .into_iter()
        .min()
        .expect("the sheet has sizes")
}

/// The largest sheet size, which the print preview is drawn at.
fn large_px(data: &StepA) -> u32 {
    data.sheet
        .sizes_px
        .into_iter()
        .max()
        .expect("the sheet has sizes")
}

fn cell_images(tally: &Tally, data: &StepA) -> CellImages {
    let full = render(tally, Look::Screen, data);
    let on_background = data
        .sheet
        .sizes_px
        .into_iter()
        .map(|px| {
            (
                px,
                over_background(&resample(&full, px), data.view.background),
            )
        })
        .collect();
    CellImages {
        on_background,
        icon: resample(&full, icon_px(data)),
    }
}

fn print_image(tally: &Tally, data: &StepA) -> Image {
    let grey = render(tally, Look::PrintPreview, data);
    over_background(&resample(&grey, large_px(data)), data.view.background)
}

fn blank(width: u32, height: u32, (red, green, blue): Rgb) -> Image {
    Image {
        width,
        height,
        rgba: [red, green, blue, OPAQUE].repeat(width as usize * height as usize),
    }
}

fn paste(canvas: &mut Image, tile: &Image, left: u32, top: u32) {
    let row_bytes = tile.width as usize * BYTES_PER_PIXEL;
    for row in 0..tile.height as usize {
        let from = row * row_bytes;
        let to = ((top as usize + row) * canvas.width as usize + left as usize) * BYTES_PER_PIXEL;
        canvas.rgba[to..to + row_bytes].copy_from_slice(&tile.rgba[from..from + row_bytes]);
    }
}

/// The tiles, all of one size, left to right and top to bottom, `columns` to a row, with a
/// gutter round and between them.
fn grid_image(images: &[&Image], columns: usize, background: Rgb) -> Image {
    let tile_px = images.first().expect("a grid shows a tile").width;
    let rows = images.len().div_ceil(columns);
    let extent = |count: usize| count as u32 * tile_px + (count as u32 + 1) * GUTTER_PX;
    let place = |index: usize| GUTTER_PX + index as u32 * (tile_px + GUTTER_PX);
    let mut grid = blank(extent(columns), extent(rows), background);
    for (index, image) in images.iter().enumerate() {
        paste(
            &mut grid,
            image,
            place(index % columns),
            place(index / columns),
        );
    }
    grid
}

/// A cell cast, drawn and timed.
struct Rendered {
    cell: Cell,
    images: CellImages,
    raster_ms: u32,
}

fn render_cells(cards: &SheetCards, data: &StepA, glyphs: &Glyphs) -> Vec<Rendered> {
    cast_timed(cards, data, glyphs)
        .into_iter()
        .map(|(cell, raster_ms)| Rendered {
            images: cell_images(&cell.tally, data),
            cell,
            raster_ms,
        })
        .collect()
}

fn named<'a>(rendered: &'a [Rendered], name: &str) -> &'a Rendered {
    rendered
        .iter()
        .find(|item| item.cell.name == name)
        .expect("the sheet looks up only cells it cast")
}

fn tiles<'a>(items: impl IntoIterator<Item = &'a Rendered>, px: u32) -> Vec<&'a Image> {
    items.into_iter().map(|item| item.images.at(px)).collect()
}

fn between(a: &Rendered, b: &Rendered) -> Distance {
    distance(&a.images.icon, &b.images.icon)
}

// The files.

/// What `write_sheet` wrote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetReport {
    pub files: Vec<PathBuf>,
    /// The raster hash of every cell, in cell order.
    pub hashes: Vec<(String, u64)>,
    pub raster_ms: Vec<(String, u32)>,
}

/// The mean of the timings in whole milliseconds; 0 when there are none.
pub fn mean_ms(timings: &[(String, u32)]) -> u32 {
    let total: u64 = timings.iter().map(|(_, millis)| u64::from(*millis)).sum();
    let mean = total.checked_div(timings.len() as u64).unwrap_or(0);
    u32::try_from(mean).expect("a mean of 32-bit timings fits 32 bits")
}

/// The longest of the timings; 0 when there are none.
pub fn max_ms(timings: &[(String, u32)]) -> u32 {
    timings.iter().map(|(_, millis)| *millis).max().unwrap_or(0)
}

fn io_error(action: &str, path: &Path, error: &dyn Display) -> String {
    format!("cannot {action} {}: {error}", path.display())
}

/// A folder being filled, and the paths written so far relative to it.
struct Folder {
    root: PathBuf,
    written: Vec<PathBuf>,
}

impl Folder {
    /// A fresh, empty folder with its `tokens` folder in it; what an earlier failed run left at
    /// `root` is removed.
    fn create(root: &Path) -> Result<Folder, String> {
        remove_existing(root)?;
        fs::create_dir_all(root.join(TOKENS_FOLDER))
            .map_err(|error| io_error("create", root, &error))?;
        Ok(Folder {
            root: root.to_path_buf(),
            written: Vec::new(),
        })
    }

    fn write_png(&mut self, relative: &str, image: &Image) -> Result<(), String> {
        encode_png(&self.root.join(relative), image)?;
        self.written.push(PathBuf::from(relative));
        Ok(())
    }

    fn write_text(&mut self, relative: &str, text: &str) -> Result<(), String> {
        let path = self.root.join(relative);
        fs::write(&path, text).map_err(|error| io_error("write", &path, &error))?;
        self.written.push(PathBuf::from(relative));
        Ok(())
    }
}

fn encode_png(path: &Path, image: &Image) -> Result<(), String> {
    let file = File::create(path).map_err(|error| io_error("create", path, &error))?;
    let mut encoder = png::Encoder::new(file, image.width, image.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let failed = |error: png::EncodingError| io_error("encode", path, &error);
    let mut writer = encoder.write_header().map_err(failed)?;
    writer.write_image_data(&image.rgba).map_err(failed)
}

fn remove_existing(path: &Path) -> Result<(), String> {
    let removal = if path.is_dir() {
        fs::remove_dir_all(path)
    } else if path.exists() {
        fs::remove_file(path)
    } else {
        return Ok(());
    };
    removal.map_err(|error| io_error("remove", path, &error))
}

fn entries_of(folder: &Path) -> Result<Vec<fs::DirEntry>, String> {
    let failed = |error: std::io::Error| io_error("read", folder, &error);
    let entries = fs::read_dir(folder).map_err(failed)?;
    entries.map(|entry| entry.map_err(failed)).collect()
}

/// Moves each file and folder of the partial folder into `out`, then removes the partial folder.
/// An entry replaces whatever `out` holds under its name (the `tokens` folder as a whole) and
/// nothing else in `out` is touched. The partial folder is listed before the first move.
///
/// A failure while publishing leaves a mix of the two sheets: the entries moved so far are the new
/// sheet's, the entry that failed may be missing, and the rest are still the previous sheet's. The
/// partial folder is kept with what was not moved.
fn publish(partial: &Path, out: &Path) -> Result<(), String> {
    for entry in entries_of(partial)? {
        let target = out.join(entry.file_name());
        remove_existing(&target)?;
        fs::rename(entry.path(), &target).map_err(|error| io_error("move", &target, &error))?;
    }
    fs::remove_dir(partial).map_err(|error| io_error("remove", partial, &error))
}

/// Writes the sheet into `out` (created if need be). Everything is written into `out/.partial`
/// first, so a failure before publishing leaves the previous sheet whole (a half-written partial
/// folder stays, and the next run removes it). Publishing then replaces only this sheet's own
/// names in `out` and leaves every other file there alone; see `publish` for a failure inside it.
pub fn write_sheet(
    cards: &SheetCards,
    data: &StepA,
    glyphs: &Glyphs,
    out: &Path,
) -> Result<SheetReport, String> {
    if out.is_file() {
        return Err(format!(
            "{} is a file, not a folder: give --out a folder",
            out.display()
        ));
    }
    let partial = out.join(PARTIAL_FOLDER);
    let mut folder = Folder::create(&partial)?;
    let rendered = render_cells(cards, data, glyphs);
    let hashes: Vec<(String, u64)> = rendered
        .iter()
        .map(|item| (item.cell.name.clone(), raster_hash(&item.cell.tally.raster)))
        .collect();
    let raster_ms: Vec<(String, u32)> = rendered
        .iter()
        .map(|item| (item.cell.name.clone(), item.raster_ms))
        .collect();
    write_token_files(&mut folder, data, &rendered)?;
    write_grid_files(&mut folder, cards, data, &rendered)?;
    write_print_files(&mut folder, cards, data, &rendered)?;
    write_text_files(&mut folder, cards, data, &rendered, &hashes, &raster_ms)?;
    publish(&partial, out)?;
    Ok(SheetReport {
        files: folder.written.iter().map(|path| out.join(path)).collect(),
        hashes,
        raster_ms,
    })
}

fn sized_file(stem: &str, px: u32) -> String {
    format!("{stem}_{px}.png")
}

fn write_token_files(
    folder: &mut Folder,
    data: &StepA,
    rendered: &[Rendered],
) -> Result<(), String> {
    for item in rendered {
        for px in data.sheet.sizes_px {
            let file = format!("{TOKENS_FOLDER}/{}", sized_file(&item.cell.name, px));
            folder.write_png(&file, item.images.at(px))?;
        }
    }
    Ok(())
}

fn write_grid_files(
    folder: &mut Folder,
    cards: &SheetCards,
    data: &StepA,
    rendered: &[Rendered],
) -> Result<(), String> {
    let background = data.view.background;
    for px in data.sheet.sizes_px {
        let reals = tiles(
            cards.reals.iter().map(|card| named(rendered, &card.name)),
            px,
        );
        let reals = grid_image(&reals, cards.real_columns(), background);
        folder.write_png(&sized_file("reals", px), &reals)?;
        let braid_rows: Vec<&Rendered> = cards
            .braids
            .iter()
            .flat_map(|braid| braid_row(cards, rendered, braid))
            .collect();
        let braids = grid_image(&tiles(braid_rows, px), BRAID_ROW_TILES, background);
        folder.write_png(&sized_file("braids", px), &braids)?;
    }
    let icon = icon_px(data);
    let castings: Vec<&Rendered> = castings_grid(cards)
        .into_iter()
        .map(|index| named(rendered, &casting_name(cards, index)))
        .collect();
    let castings = grid_image(
        &tiles(castings.iter().copied(), icon),
        castings.len(),
        background,
    );
    folder.write_png(&sized_file("castings", icon), &castings)?;
    let quiz = tiles(
        quiz_cards(cards)
            .iter()
            .map(|card| named(rendered, &card.name)),
        icon,
    );
    let quiz = grid_image(&quiz, data.sheet.grid_columns as usize, background);
    folder.write_png(&sized_file("quiz", icon), &quiz)
}

/// A Braid and the two Real Tallies it is shown beside: stem's field, the Braid, graft's field.
const BRAID_ROW_TILES: usize = 3;

fn braid_row<'a>(
    cards: &SheetCards,
    rendered: &'a [Rendered],
    braid: &SheetCard,
) -> [&'a Rendered; BRAID_ROW_TILES] {
    let parents = braid.spec.braid.as_ref().expect(CHECKED);
    let beside = |parent: &Parent| {
        let real = cards.comparison_real(parent).expect(CHECKED);
        named(rendered, &real.name)
    };
    [
        beside(&parents.stem),
        named(rendered, &braid.name),
        beside(&parents.graft),
    ]
}

fn write_print_files(
    folder: &mut Folder,
    cards: &SheetCards,
    data: &StepA,
    rendered: &[Rendered],
) -> Result<(), String> {
    let large = large_px(data);
    let mut prints = Vec::new();
    for name in &cards.print_preview {
        let print = print_image(&named(rendered, name).cell.tally, data);
        let stem = format!("{name}_print");
        folder.write_png(
            &format!("{TOKENS_FOLDER}/{}", sized_file(&stem, large)),
            &print,
        )?;
        prints.push(print);
    }
    let shown: Vec<&Image> = prints.iter().collect();
    let preview = grid_image(&shown, shown.len(), data.view.background);
    folder.write_png(&sized_file("print_preview", large), &preview)
}

fn write_text_files(
    folder: &mut Folder,
    cards: &SheetCards,
    data: &StepA,
    rendered: &[Rendered],
    hashes: &[(String, u64)],
    raster_ms: &[(String, u32)],
) -> Result<(), String> {
    folder.write_text("key.txt", &key_text(cards, data))?;
    folder.write_text(DISTANCES_FILE, &distances_text(cards, rendered))?;
    folder.write_text("hashes.txt", &hashes_text(hashes))?;
    folder.write_text("timing.txt", &timing_text(raster_ms))?;
    folder.write_text("index.html", &index_html(cards, data, rendered))
}

// The text files.

fn join_lines(lines: impl IntoIterator<Item = String>) -> String {
    lines.into_iter().map(|line| line + "\n").collect()
}

fn hashes_text(hashes: &[(String, u64)]) -> String {
    let cells = hashes
        .iter()
        .map(|(name, hash)| format!("{name} {hash:016x}"));
    join_lines(once(format!("generator {GENERATOR_VERSION}")).chain(cells))
}

fn timing_text(raster_ms: &[(String, u32)]) -> String {
    let cells = raster_ms
        .iter()
        .map(|(name, millis)| format!("{name} {millis} ms"));
    let summary = [
        format!("mean {} ms", mean_ms(raster_ms)),
        format!("max {} ms", max_ms(raster_ms)),
    ];
    join_lines(cells.chain(summary))
}

/// `field` of a Braid names its parents' fields, a generation-2 Braid's three.
fn field_label(spec: &TallySpec) -> String {
    match &spec.braid {
        None => format!("{:?}", spec.field),
        Some(braid) => format!(
            "{}+{}",
            field_label(&braid.stem.spec),
            field_label(&braid.graft.spec)
        ),
    }
}

/// The answers: each cell of the reading question by number, which two cells of the castings
/// grid are one casting, and each casting's serial and crown turn.
fn key_text(cards: &SheetCards, data: &StepA) -> String {
    let quiz = quiz_cards(cards)
        .into_iter()
        .enumerate()
        .map(|(index, card)| {
            let spec = &card.spec;
            let (field, tier, kind) = (field_label(spec), spec.tier, spec.kind);
            format!("quiz {} {} {field} {tier} {kind:?}", index + 1, card.name)
        });
    let repeated = repeated_casting(cards);
    let same: Vec<String> = castings_grid(cards)
        .iter()
        .enumerate()
        .filter(|&(_, &casting)| casting == repeated)
        .map(|(slot, _)| (slot + 1).to_string())
        .collect();
    let castings = (0..cards.keys.len()).map(|key_index| casting_line(cards, data, key_index));
    join_lines(
        quiz.chain(once(format!("castings same {}", same.join(" "))))
            .chain(castings),
    )
}

fn casting_line(cards: &SheetCards, data: &StepA, key_index: usize) -> String {
    let card = cards.card(&cards.castings_of).expect(CHECKED);
    let casting = casting_of(card, &cards.owner(key_index), cards.day_known, data);
    let turn = turn_mdeg(&CrownInput::of(&card.spec, &casting), data) / MDEG_PER_DEGREE;
    format!(
        "casting {} serial {} turn {turn} deg",
        casting_name(cards, key_index),
        casting.serial
    )
}

fn describe(distance: &Distance) -> String {
    format!(
        "silhouette {} colour {} total {}",
        distance.silhouette_pm, distance.colour_milli, distance.total_milli
    )
}

/// The 15 pairs of the six castings, then for each Braid its distance to every Real and to the
/// other Braids and which of them is nearest (ADD L851).
fn distances_text(cards: &SheetCards, rendered: &[Rendered]) -> String {
    let castings: Vec<&Rendered> = (0..cards.keys.len())
        .map(|key_index| named(rendered, &casting_name(cards, key_index)))
        .collect();
    let mut lines = Vec::new();
    for (first, a) in castings.iter().enumerate() {
        for b in &castings[first + 1..] {
            lines.push(format!(
                "{} {} {}",
                a.cell.name,
                b.cell.name,
                describe(&between(a, b))
            ));
        }
    }
    for braid in &cards.braids {
        lines.extend(braid_lines(cards, rendered, braid));
    }
    join_lines(lines)
}

/// A cell and how far it is from the one it was measured against.
type Measured<'a> = (&'a Rendered, Distance);

fn measured<'a>(
    from: &Rendered,
    others: impl Iterator<Item = &'a SheetCard>,
    rendered: &'a [Rendered],
) -> Vec<Measured<'a>> {
    others
        .map(|card| {
            let other = named(rendered, &card.name);
            (other, between(from, other))
        })
        .collect()
}

fn braid_lines(cards: &SheetCards, rendered: &[Rendered], braid: &SheetCard) -> Vec<String> {
    let from = named(rendered, &braid.name);
    let reals = measured(from, cards.reals.iter(), rendered);
    let other_braids = cards.braids.iter().filter(|other| other.name != braid.name);
    let braids = measured(from, other_braids, rendered);
    let mut lines: Vec<String> = reals
        .iter()
        .chain(&braids)
        .map(|(other, apart)| format!("{} {} {}", from.cell.name, other.cell.name, describe(apart)))
        .collect();
    lines.push(summary_line(from, &reals, &braids));
    lines
}

fn nearest(group: &[Measured]) -> (String, u32) {
    let (other, apart) = group
        .iter()
        .min_by_key(|(_, apart)| apart.total_milli)
        .expect(CHECKED);
    (other.cell.name.clone(), apart.total_milli)
}

fn summary_line(from: &Rendered, reals: &[Measured], braids: &[Measured]) -> String {
    let (real, real_total) = nearest(reals);
    let (braid, braid_total) = nearest(braids);
    let flag = if real_total < braid_total {
        format!(" {NEARER_A_REAL}")
    } else {
        String::new()
    };
    format!(
        "{} nearest_real {real} {real_total} nearest_braid {braid} {braid_total}{flag}",
        from.cell.name
    )
}

// The page.

const PAGE_HEAD: &str = "<!doctype html>
<html lang=\"en\"><head><meta charset=\"utf-8\"><title>Cut 0 contact sheet</title>
<style>
body { background: #1E252E; color: #E8E4DA; font-family: sans-serif; max-width: 1200px; margin: 1em auto; }
img { max-width: 100%; image-rendering: pixelated; }
.cap, td, th { font-size: 0.85em; color: #A9B0B8; }
td, th { border: 1px solid #3A4450; padding: 2px 6px; text-align: left; }
a { color: #C89B3C; }
</style></head><body>";
const PAGE_TAIL: &str = "</body></html>";
const QUESTIONS: [&str; 3] = [
    "Read field, tier and kind at 64 px.",
    "Tell the six castings apart.",
    "Tell a Braid of two Real cards from a Real Tally at a glance.",
];
/// ADD L951 with D15.
const STOP_RULE: &str = "The stop rule fires when the owner misreads the kind of any cell of the \
    reading grid, or fails to find the repeated casting. The owner may overrule it in the results \
    file with a reason.";
/// ADD 5.11: feature, what it encodes, then readable at 64 px, in inspect, in a one-colour print.
const READABILITY: [[&str; 5]; 10] = [
    ["Outline", "Field", "Yes", "Yes", "Yes"],
    [
        "Crown pattern and count",
        "Field, primary tag",
        "Pattern yes, count partly",
        "Yes, where the crown can show it",
        "Yes",
    ],
    ["Material family", "Field (redundant)", "Yes", "Yes", "No"],
    ["Steps", "Tier", "Yes, by shadow lines", "Yes", "Yes"],
    [
        "Rim, plinth tone, glyph, word",
        "Kind",
        "Rim and tone yes; word no",
        "Yes",
        "Rim, glyph and word (word at 50 and 80 mm)",
    ],
    ["Seam and halves", "A Braid's parents", "Yes", "Yes", "Yes"],
    ["Tag glyphs or pips", "Tags", "No", "Yes", "Yes"],
    [
        "Seats and the struck seat",
        "Areas, the area named",
        "The lit seat only",
        "Yes",
        "Yes",
    ],
    [
        "Maker's mark and crown turn",
        "This casting",
        "Partly",
        "Yes",
        "Yes",
    ],
    [
        "Serial",
        "Identity",
        "No",
        "Yes",
        "50 and 80 mm; in the file name at 30 mm",
    ],
];

fn escape_html(text: &str) -> String {
    text.chars()
        .map(|character| match character {
            '&' => "&amp;".to_string(),
            '<' => "&lt;".to_string(),
            '>' => "&gt;".to_string(),
            '"' => "&quot;".to_string(),
            other => other.to_string(),
        })
        .collect()
}

fn image_tag(file: &str, alt: &str) -> String {
    format!(
        "<img src=\"{}\" alt=\"{}\">",
        escape_html(file),
        escape_html(alt)
    )
}

/// A heading and the image of each sheet size.
fn sized_images(data: &StepA, stem: &str, alt: &str) -> Vec<String> {
    data.sheet
        .sizes_px
        .into_iter()
        .flat_map(|px| {
            [
                format!("<h3>{px} px</h3>"),
                image_tag(&sized_file(stem, px), &format!("{alt} at {px} px")),
            ]
        })
        .collect()
}

fn field_line(field: Field) -> (&'static str, &'static str) {
    match field {
        Field::ENG => (
            "Engineering",
            "Square with each corner chamfered; crown is a brushed-steel truss wheel",
        ),
        Field::MAT => (
            "Materials",
            "Regular hexagon with a flat side to the front; crown is a glazed-ceramic gem dome",
        ),
        Field::PHY => ("Physics", "Circle; crown is dark-glass Chladni ridges"),
        Field::COM => (
            "Computation",
            "Pixel disc of square cells; crown is a cellular-automaton grid in anodised dark metal",
        ),
        Field::BIO => (
            "Biology",
            "Five-lobed rosette, one lobe to the front; crown is amber-resin phyllotaxis dots",
        ),
        Field::PLA => (
            "Planetary science",
            "Ellipse, longer front to back; crown is a two-tone banded-stone globe with a vortex",
        ),
    }
}

fn real_section(cards: &SheetCards, data: &StepA) -> Vec<String> {
    let fields: BTreeSet<Field> = cards.reals.iter().map(|card| card.spec.field).collect();
    let tiers: Vec<String> = cards
        .reals
        .iter()
        .take(cards.real_columns())
        .map(|card| format!("tier {}", card.spec.tier))
        .collect();
    let mut lines = vec![
        "<h2>Cut 0 contact sheet: Real Tallies</h2>".to_string(),
        format!(
            "<p class=\"cap\">{} fields by {} tiers. Rows run from the first field to the last; columns are {}.</p>",
            fields.len(),
            tiers.len(),
            tiers.join(", ")
        ),
        "<ol>".to_string(),
    ];
    lines.extend(fields.into_iter().map(|field| {
        let (name, outline) = field_line(field);
        format!("<li>{name} {field:?}: {outline}</li>")
    }));
    lines.push("</ol>".to_string());
    lines.extend(sized_images(data, "reals", "Real Tallies"));
    lines
}

fn braid_caption(item: &Rendered, card: &SheetCard) -> String {
    let parents = card.spec.braid.as_ref().expect(CHECKED);
    let kind = match card.spec.generation() {
        0 | 1 => format!(
            "{:?} + {:?}",
            parents.stem.spec.kind, parents.graft.spec.kind
        ),
        generation => format!("Generation {generation}"),
    };
    format!(
        "<li>{}: {} {}, tier {}, serial {}</li>",
        escape_html(&kind),
        escape_html(&card.name),
        field_label(&card.spec),
        card.spec.tier,
        escape_html(&item.cell.tally.serial)
    )
}

fn braid_section(cards: &SheetCards, data: &StepA, rendered: &[Rendered]) -> Vec<String> {
    let mut lines = vec![
        "<h2>Braids</h2>".to_string(),
        "<p class=\"cap\">Each Braid stands between the Real tier-3 Tallies of its two fields.</p>"
            .to_string(),
        "<ul>".to_string(),
    ];
    lines.extend(
        cards
            .braids
            .iter()
            .map(|card| braid_caption(named(rendered, &card.name), card)),
    );
    lines.push("</ul>".to_string());
    lines.extend(sized_images(data, "braids", "Braids"));
    lines
}

fn print_section(cards: &SheetCards, data: &StepA) -> Vec<String> {
    vec![
        "<h2>Grey print preview</h2>".to_string(),
        format!(
            "<p class=\"cap\">One colour, one matte grey: {}. Outline, steps, seats, glyphs and serial all remain as geometry.</p>",
            escape_html(&cards.print_preview.join(", "))
        ),
        image_tag(
            &sized_file("print_preview", large_px(data)),
            "Grey print preview",
        ),
    ]
}

fn measure_section() -> Vec<String> {
    let mut lines = vec![
        "<h2>What Cut 0 measures</h2>".to_string(),
        "<p class=\"cap\">The owner and two others, at 64 px. Tick each one you can do.</p>"
            .to_string(),
        "<ol>".to_string(),
    ];
    lines.extend(
        QUESTIONS
            .iter()
            .map(|question| format!("<li>{question}</li>")),
    );
    lines.push("</ol>".to_string());
    lines.push(format!("<p class=\"cap\">{STOP_RULE}</p>"));
    lines
}

fn readability_section() -> Vec<String> {
    let mut lines = vec![
        "<h2>Readable at 64 px icon (5.11)</h2>".to_string(),
        "<table><tr><th>Feature</th><th>Encodes</th><th>64 px icon</th><th>Inspect</th><th>One-colour print</th></tr>".to_string(),
    ];
    lines.extend(READABILITY.iter().map(|row| {
        let cells = row.map(|cell| format!("<td>{cell}</td>")).concat();
        format!("<tr>{cells}</tr>")
    }));
    lines.push("</table>".to_string());
    lines
}

fn blind_section(cards: &SheetCards, data: &StepA) -> Vec<String> {
    let icon = icon_px(data);
    let card = cards.card(&cards.castings_of).expect(CHECKED);
    let field_name = field_line(card.spec.field).0;
    vec![
        "<h2>The quiz</h2>".to_string(),
        "<p><a href=\"key.txt\">Show answers</a></p>".to_string(),
        "<h3>Reading</h3>".to_string(),
        "<p class=\"cap\">Name the field, tier and kind of every cell.</p>".to_string(),
        image_tag(&sized_file("quiz", icon), "Reading grid, no labels"),
        "<h3>Castings</h3>".to_string(),
        format!(
            "<p class=\"cap\">One {field_name} tier-{} card from {} profile keys. Which two cells are the same casting?</p>",
            card.spec.tier,
            cards.keys.len()
        ),
        image_tag(&sized_file("castings", icon), "Castings grid, no labels"),
    ]
}

fn index_html(cards: &SheetCards, data: &StepA, rendered: &[Rendered]) -> String {
    join_lines(
        once(PAGE_HEAD.to_string())
            .chain(real_section(cards, data))
            .chain(braid_section(cards, data, rendered))
            .chain(print_section(cards, data))
            .chain(measure_section())
            .chain(readability_section())
            .chain(blind_section(cards, data))
            .chain(once(PAGE_TAIL.to_string())),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use af_cards::hash::HashValue::Int;
    use std::io::BufReader;

    /// A path under the system's temp folder, unique to the test and the process, removed when
    /// dropped whether the test passed or not.
    struct TempPath(PathBuf);

    impl TempPath {
        fn new(test: &str) -> TempPath {
            let name = format!("af_tally_{test}_{}", std::process::id());
            TempPath(std::env::temp_dir().join(name))
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempPath {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
            let _ = fs::remove_file(&self.0);
        }
    }

    fn cast_builtin() -> (SheetCards, Vec<Cell>) {
        let cards = builtin_sheet_cards();
        let cells = cast_sheet(&cards, &StepA::builtin(), &Glyphs::builtin());
        (cards, cells)
    }

    #[test]
    fn the_builtin_sheet_has_the_addendum_list() {
        let c = builtin_sheet_cards();
        assert_eq!(
            (c.reals.len(), c.kinds.len(), c.braids.len(), c.keys.len()),
            (18, 2, 3, 6)
        );
        assert_eq!(
            c.braids
                .iter()
                .map(|b| b.spec.generation())
                .collect::<Vec<_>>(),
            vec![1, 1, 2]
        );
    }

    #[test]
    fn the_player_key_leads_and_the_keys_differ() {
        let keys = builtin_sheet_cards().keys;
        assert_eq!(
            keys[PLAYER_KEY],
            (0x0123_4567_89AB_CDEF, 0xFEDC_BA98_7654_3210)
        );
        let distinct: BTreeSet<&(u64, u64)> = keys.iter().collect();
        assert_eq!(distinct.len(), keys.len());
    }

    #[test]
    fn the_sheet_reals_follow_the_tag_rule_of_the_plan() {
        let cards = builtin_sheet_cards();
        for card in &cards.reals {
            let spec = &card.spec;
            let k = real_primary_k(spec.field, spec.tier);
            let name = format!("sheet:{}-{}", lowercase(spec.field), spec.tier);
            assert_eq!(
                (
                    card.name.as_str(),
                    spec.primary_k,
                    spec.second_k,
                    spec.areas
                ),
                (
                    name.as_str(),
                    k,
                    Some(k % 5 + 1),
                    Some(tag_areas(spec.field, k))
                ),
                "{}",
                card.name
            );
        }
        let story = &cards.kinds[1].spec;
        assert_eq!(story.areas, Some(tag_areas(story.field, RELIC_TAG_K)));
    }

    #[test]
    fn the_golden_set_has_64_distinctly_named_tallies() {
        let golden = golden_set();
        let names: BTreeSet<&str> = golden.iter().map(|card| card.name.as_str()).collect();
        assert_eq!((golden.len(), names.len()), (64, 64));
        assert!(names.contains("golden:eng-1-real") && names.contains("sheet:braid-g2"));
        let primers = |card: &&SheetCard| card.spec.tier == PRIMER_TIER;
        assert!(golden.iter().any(|card| primers(&card)));
        assert!(
            golden
                .iter()
                .filter(primers)
                .all(|card| card.spec.areas.is_none())
        );
    }

    #[test]
    fn a_cards_file_that_names_a_missing_card_is_refused() {
        let text = BUILTIN_CARDS.replace(
            "castings_of: \"sheet:pla-2\"",
            "castings_of: \"sheet:nope\"",
        );
        let error = load_sheet_cards(&text).unwrap_err();
        assert!(error.contains("sheet:nope"), "{error}");
    }

    #[test]
    fn a_cards_file_with_no_print_preview_is_refused() {
        let text = BUILTIN_CARDS.replace(
            "print_preview: [\"sheet:pla-3\", \"sheet:braid-rr\"]",
            "print_preview: []",
        );
        let error = load_sheet_cards(&text).unwrap_err();
        assert!(error.contains("print_preview"), "{error}");
    }

    #[test]
    fn a_cards_file_that_lists_a_card_twice_is_refused() {
        let text = BUILTIN_CARDS.replace(
            "name: \"sheet:eng-3\", spec: (card_id: \"sheet:eng-3\"",
            "name: \"sheet:eng-2\", spec: (card_id: \"sheet:eng-2\"",
        );
        let error = load_sheet_cards(&text).unwrap_err();
        assert!(error.contains("sheet:eng-2"), "{error}");
    }

    #[test]
    fn the_six_castings_have_six_serials() {
        let (cards, cells) = cast_builtin();
        let castings = &cells[cards.all().count()..];
        let serials: BTreeSet<&str> = castings
            .iter()
            .map(|cell| cell.tally.serial.as_str())
            .collect();
        assert_eq!((castings.len(), serials.len()), (6, 6));
        let card = cards.card(&cards.castings_of).unwrap();
        let data = StepA::builtin();
        let marks: BTreeSet<u8> = (0..cards.keys.len())
            .map(|key| casting_of(card, &cards.owner(key), cards.day_known, &data).mark)
            .collect();
        assert!(marks.len() >= 4, "{marks:?}");
        let real = cells
            .iter()
            .find(|cell| cell.name == cards.castings_of)
            .unwrap();
        assert_eq!(castings[PLAYER_KEY].tally, real.tally);
        assert_eq!(real.tally.serial, "9VAQCK5Q");
    }

    #[test]
    fn quiz_order_is_a_fixed_permutation() {
        let cards = builtin_sheet_cards();
        let names: Vec<String> = cards.all().map(|card| card.name.clone()).collect();
        let order = quiz_order(&names);
        assert_eq!(names.len(), 23);
        assert_eq!(order, quiz_order(&names));
        assert_ne!(order, (0..names.len()).collect::<Vec<_>>());
        let mut sorted = order.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, (0..names.len()).collect::<Vec<_>>());
    }

    #[test]
    fn the_castings_grid_shows_one_casting_twice() {
        let cards = builtin_sheet_cards();
        let grid = castings_grid(&cards);
        let repeated = repeated_casting(&cards);
        assert_eq!(grid.len(), cards.keys.len() + 1);
        assert!(repeated < cards.keys.len());
        for casting in 0..cards.keys.len() {
            let shown = grid.iter().filter(|&&slot| slot == casting).count();
            assert_eq!(shown, if casting == repeated { 2 } else { 1 });
        }
    }

    #[test]
    fn sheet_refuses_an_out_path_that_is_a_file() {
        let temp = TempPath::new("out_is_a_file");
        fs::write(temp.path(), "keep me").unwrap();
        let (cards, data, glyphs) = (builtin_sheet_cards(), StepA::builtin(), Glyphs::builtin());
        let error = write_sheet(&cards, &data, &glyphs, temp.path()).unwrap_err();
        assert!(
            error.contains(&temp.path().display().to_string()),
            "{error}"
        );
        assert_eq!(fs::read_to_string(temp.path()).unwrap(), "keep me");
    }

    #[test]
    fn sheet_refuses_an_out_path_it_cannot_create() {
        let temp = TempPath::new("out_under_a_file");
        fs::write(temp.path(), "keep me").unwrap();
        let out = temp.path().join("sheet");
        let (cards, data, glyphs) = (builtin_sheet_cards(), StepA::builtin(), Glyphs::builtin());
        let error = write_sheet(&cards, &data, &glyphs, &out).unwrap_err();
        assert!(error.contains(&out.display().to_string()), "{error}");
        assert_eq!(fs::read_to_string(temp.path()).unwrap(), "keep me");
    }

    fn png_size(path: &Path) -> (u32, u32) {
        let file = File::open(path).unwrap();
        let mut reader = png::Decoder::new(BufReader::new(file)).read_info().unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        let frame = reader.next_frame(&mut pixels).unwrap();
        (frame.width, frame.height)
    }

    fn grid_size(px: u32, columns: u32, rows: u32) -> (u32, u32) {
        let extent = |count: u32| count * px + (count + 1) * GUTTER_PX;
        (extent(columns), extent(rows))
    }

    /// Every file the plan's table lists, relative to the sheet folder, with the size of each PNG.
    fn expected_files(cards: &SheetCards, data: &StepA) -> Vec<(String, Option<(u32, u32)>)> {
        let mut files = Vec::new();
        let names = cards.all().map(|card| card.name.clone());
        let castings = (0..cards.keys.len()).map(|key| casting_name(cards, key));
        for name in names.chain(castings) {
            for px in data.sheet.sizes_px {
                files.push((format!("tokens/{name}_{px}.png"), Some((px, px))));
            }
        }
        for name in &cards.print_preview {
            files.push((format!("tokens/{name}_print_512.png"), Some((512, 512))));
        }
        for px in data.sheet.sizes_px {
            let (columns, rows) = (cards.real_columns() as u32, cards.real_fields() as u32);
            files.push((
                format!("reals_{px}.png"),
                Some(grid_size(px, columns, rows)),
            ));
            let braids = cards.braids.len() as u32;
            files.push((format!("braids_{px}.png"), Some(grid_size(px, 3, braids))));
        }
        let castings = cards.keys.len() as u32 + 1;
        files.push((
            "castings_64.png".to_string(),
            Some(grid_size(64, castings, 1)),
        ));
        files.push(("quiz_64.png".to_string(), Some(grid_size(64, 6, 4))));
        let previews = cards.print_preview.len() as u32;
        files.push((
            "print_preview_512.png".to_string(),
            Some(grid_size(512, previews, 1)),
        ));
        for text in [
            "key.txt",
            "distances.txt",
            "hashes.txt",
            "timing.txt",
            "index.html",
        ] {
            files.push((text.to_string(), None));
        }
        files
    }

    #[test]
    fn the_sheet_writes_every_file() {
        let temp = TempPath::new("writes_every_file");
        let (cards, data, glyphs) = (builtin_sheet_cards(), StepA::builtin(), Glyphs::builtin());
        let report = write_sheet(&cards, &data, &glyphs, temp.path()).unwrap();
        let out = temp.path();
        let expected = expected_files(&cards, &data);
        for (relative, size) in &expected {
            let path = out.join(relative);
            assert!(path.is_file(), "{relative} is missing");
            if let Some(size) = size {
                assert_eq!(png_size(&path), *size, "{relative}");
            }
        }
        assert_eq!(report.files.len(), expected.len());
        assert!(!out.join(PARTIAL_FOLDER).exists());
        let key = fs::read_to_string(out.join("key.txt")).unwrap();
        let quiz_lines = key.lines().filter(|line| line.starts_with("quiz ")).count();
        let same_lines = key
            .lines()
            .filter(|line| line.starts_with("castings same "))
            .count();
        assert_eq!((quiz_lines, same_lines), (23, 1));
        let hashes = fs::read_to_string(out.join("hashes.txt")).unwrap();
        assert_eq!(hashes.lines().count(), 1 + 29);
        assert_eq!(hashes.lines().next(), Some("generator 1"));
        assert_eq!((report.hashes.len(), report.raster_ms.len()), (29, 29));
    }

    #[test]
    fn a_second_sheet_replaces_the_first_whole() {
        let temp = TempPath::new("second_sheet");
        let (cards, data, glyphs) = (builtin_sheet_cards(), StepA::builtin(), Glyphs::builtin());
        let first = write_sheet(&cards, &data, &glyphs, temp.path()).unwrap();
        let key = temp.path().join("key.txt");
        let reals = temp.path().join(sized_file("reals", icon_px(&data)));
        let (key_before, reals_before) = (fs::read_to_string(&key).unwrap(), png_size(&reals));
        fs::write(&key, "stale").unwrap();
        fs::write(&reals, "stale").unwrap();
        let again = write_sheet(&cards, &data, &glyphs, temp.path()).unwrap();
        assert_eq!(first.hashes, again.hashes);
        assert!(again.files.iter().all(|path| path.is_file()));
        assert_eq!(fs::read_to_string(&key).unwrap(), key_before);
        assert_eq!(png_size(&reals), reals_before);
    }

    #[test]
    fn the_listed_keys_follow_the_sheet_key_rule() {
        let keys = builtin_sheet_cards().keys;
        assert_eq!(keys.len(), 6);
        for (index, key) in (1..).zip(&keys[1..]) {
            let in_lane = |lane| h(&[Str("SHEET-KEY"), Int(index), Int(lane)]);
            assert_eq!(*key, (in_lane(0), in_lane(1)), "key {index}");
        }
    }
}
