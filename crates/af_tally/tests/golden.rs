//! The pinned raster hashes of the golden set and of the sheet's cells (ADD L722; A9, A12), and
//! the check that the filters have settled on every golden Tally (ADD 5.6 check 5, L754).
//!
//! The pins file is `layout <generator version>`, then one `<name> <16 hex digits>` line for each
//! Tally of the golden set and then of the sheet. `af_sim::trace` reads only `<tick> <hash>`
//! lines, so this file reads its own.

use af_tally::GENERATOR_VERSION;
use af_tally::data::{Glyphs, StepA};
use af_tally::raster::{raster_hash, settle};
use af_tally::sheet::{Cell, PLAYER_KEY, builtin_sheet_cards, cast_card, cast_sheet, golden_set};
use std::fmt;

const FIXTURE_FILE: &str = "rasters_v1.hashes";
const LAYOUT_PREFIX: &str = "layout ";
const LAYOUT_SHAPE: &str = "layout <version>";
const PIN_SHAPE: &str = "<name> <16 hex digits>";
const HASH_DIGITS: usize = 16;
const HEX_RADIX: u32 = 16;
const LAYOUT_LINE: usize = 1;
const FIRST_PIN_LINE: usize = 2;

/// The raster hash of one Tally, by name.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Pin {
    name: String,
    hash: u64,
}

impl fmt::Display for Pin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {:016x}", self.name, self.hash)
    }
}

/// A line of the pins file that is not what it should be.
#[derive(Debug, PartialEq, Eq)]
struct FixtureError {
    /// Counted from 1.
    line: usize,
    expected: &'static str,
}

impl FixtureError {
    fn at(line: usize, expected: &'static str) -> FixtureError {
        FixtureError { line, expected }
    }
}

impl fmt::Display for FixtureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: expected {}", self.line, self.expected)
    }
}

fn parse_layout(line: &str) -> Option<u32> {
    line.strip_prefix(LAYOUT_PREFIX)?.parse().ok()
}

fn parse_hash(digits: &str) -> Option<u64> {
    let is_hex = digits.bytes().all(|byte| byte.is_ascii_hexdigit());
    if digits.len() != HASH_DIGITS || !is_hex {
        return None;
    }
    u64::from_str_radix(digits, HEX_RADIX).ok()
}

fn parse_pin(line: &str) -> Option<Pin> {
    let (name, digits) = line.split_once(' ')?;
    if name.is_empty() {
        return None;
    }
    Some(Pin {
        name: name.to_owned(),
        hash: parse_hash(digits)?,
    })
}

/// The generator version of the first line and the pins of the others.
fn read_pins(text: &str) -> Result<(u32, Vec<Pin>), FixtureError> {
    let mut lines = text.lines();
    let layout = lines.next().and_then(parse_layout);
    let generator = layout.ok_or_else(|| FixtureError::at(LAYOUT_LINE, LAYOUT_SHAPE))?;
    let mut pins = Vec::new();
    for (line, number) in lines.zip(FIRST_PIN_LINE..) {
        let pin = parse_pin(line).ok_or_else(|| FixtureError::at(number, PIN_SHAPE))?;
        pins.push(pin);
    }
    Ok((generator, pins))
}

/// Where the pins and the Tallies as they are cast now first part ways.
#[derive(Debug, PartialEq, Eq)]
enum Difference {
    /// The Tally is pinned here, but is no longer cast.
    Missing(String),
    /// The Tally is cast here, but the pins list another in its place.
    Extra(String),
    /// The Tally is where it was pinned, but its raster hash was `was` and is now `now`.
    Changed { name: String, was: u64, now: u64 },
}

impl fmt::Display for Difference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Difference::Missing(name) => write!(f, "{name} is pinned but no longer cast"),
            Difference::Extra(name) => write!(f, "{name} is cast but has no pin here"),
            Difference::Changed { name, was, now } => {
                write!(f, "{name}: pinned {was:016x}, now {now:016x}")
            }
        }
    }
}

fn changed(pin: &Pin, cast: &Pin) -> Difference {
    Difference::Changed {
        name: pin.name.clone(),
        was: pin.hash,
        now: cast.hash,
    }
}

/// Two Tallies of different names stand at one place. If the pinned name is cast further on, the
/// one here is extra; if it is not cast at all, the pinned one is missing.
fn out_of_step(pin: &Pin, cast: &Pin, cast_from_here: &[Pin]) -> Difference {
    if cast_from_here.iter().any(|later| later.name == pin.name) {
        Difference::Extra(cast.name.clone())
    } else {
        Difference::Missing(pin.name.clone())
    }
}

fn difference_at(index: usize, pinned: &[Pin], now: &[Pin]) -> Option<Difference> {
    match (pinned.get(index), now.get(index)) {
        (None, None) => None,
        (Some(pin), None) => Some(Difference::Missing(pin.name.clone())),
        (None, Some(cast)) => Some(Difference::Extra(cast.name.clone())),
        (Some(pin), Some(cast)) if pin.name != cast.name => {
            Some(out_of_step(pin, cast, &now[index..]))
        }
        (Some(pin), Some(cast)) if pin.hash != cast.hash => Some(changed(pin, cast)),
        (Some(_), Some(_)) => None,
    }
}

/// The first place, Tally by Tally and name by name, where `now` is not what was `pinned`.
fn first_difference(pinned: &[Pin], now: &[Pin]) -> Option<Difference> {
    let places = pinned.len().max(now.len());
    (0..places).find_map(|index| difference_at(index, pinned, now))
}

/// The 64 golden Tallies, all cast with the sheet's player key.
fn golden_cells() -> Vec<Cell> {
    let (cards, data, glyphs) = (builtin_sheet_cards(), StepA::builtin(), Glyphs::builtin());
    let owner = cards.owner(PLAYER_KEY);
    golden_set()
        .iter()
        .map(|card| cast_card(card, &owner, cards.day_known, &data, &glyphs))
        .collect()
}

/// The golden set, then the sheet's cells, each with the hash of its raster.
fn golden_pins() -> Vec<Pin> {
    let sheet = cast_sheet(
        &builtin_sheet_cards(),
        &StepA::builtin(),
        &Glyphs::builtin(),
    );
    golden_cells()
        .iter()
        .chain(&sheet)
        .map(|cell| Pin {
            name: cell.name.clone(),
            hash: raster_hash(&cell.tally.raster),
        })
        .collect()
}

/// The lines of the pins file, the layout line first.
fn recorded_lines() -> Vec<String> {
    let mut lines = vec![format!("{LAYOUT_PREFIX}{GENERATOR_VERSION}")];
    lines.extend(golden_pins().iter().map(Pin::to_string));
    lines
}

#[test]
fn golden_rasters_match_their_pins() {
    let text = include_str!("fixtures/rasters_v1.hashes");
    let (generator, pinned) = match read_pins(text) {
        Ok(read) => read,
        Err(error) => panic!("{FIXTURE_FILE}: {error}"),
    };
    assert_eq!(
        generator, GENERATOR_VERSION,
        "generator changed: re-pin under A9 in its own commit"
    );
    if let Some(difference) = first_difference(&pinned, &golden_pins()) {
        panic!("a golden raster no longer matches its pins: {difference}");
    }
}

#[test]
fn a_second_filter_pass_moves_no_height_more_than_two_units() {
    let data = StepA::builtin();
    let tolerance = data.filters.settle_tolerance_um / data.filters.round_to_um;
    for cell in golden_cells() {
        let mut again = cell.tally.raster.clone();
        settle(&mut again, &data.filters, data.size.raster_step_um);
        let moved = cell
            .tally
            .raster
            .z
            .iter()
            .zip(&again.z)
            .map(|(before, after)| (before - after).abs())
            .max()
            .expect("a raster has samples");
        assert!(
            moved <= tolerance,
            "{}: a second filter pass moved a height by {moved} units",
            cell.name
        );
    }
}

#[test]
#[ignore]
fn record_rasters_v1() {
    af_sim::trace::print_recording(FIXTURE_FILE, &recorded_lines());
}

fn pin(name: &str, hash: u64) -> Pin {
    Pin {
        name: name.to_string(),
        hash,
    }
}

/// The message of the first difference between two lists of pins.
fn difference(pinned: &[Pin], now: &[Pin]) -> String {
    let found = first_difference(pinned, now);
    found.expect("the pins differ").to_string()
}

#[test]
fn a_recorded_file_reads_back_as_the_pins_it_was_made_from() {
    let pins = [
        pin("golden:eng-1-real", 0x0123_4567_89ab_cdef),
        pin("sheet:pla-2", 7),
    ];
    let text = format!("layout 1\n{}\n{}\n", pins[0], pins[1]);
    assert_eq!(read_pins(&text), Ok((1, pins.to_vec())));
}

#[test]
fn a_line_that_is_no_pin_is_refused_with_its_number() {
    let error = read_pins("layout 1\ngolden:a 0123456789abcdef\ngolden:b 0123\n").unwrap_err();
    assert_eq!(error.line, 3);
    assert!(error.to_string().contains("line 3"), "{error}");
    assert_eq!(read_pins("").unwrap_err().line, 1);
    assert_eq!(read_pins("1 0123456789abcdef\n").unwrap_err().line, 1);
}

#[test]
fn the_first_difference_names_the_tally() {
    let pins = [pin("a", 1), pin("b", 2), pin("c", 3)];
    assert_eq!(first_difference(&pins, &pins), None);
    let rehashed = [pin("a", 1), pin("b", 9), pin("c", 8)];
    assert!(difference(&pins, &rehashed).starts_with("b:"));
    let fewer = [pin("a", 1), pin("b", 2)];
    assert!(difference(&pins, &fewer).starts_with("c "));
    let more = [pin("a", 1), pin("b", 2), pin("c", 3), pin("d", 4)];
    assert!(difference(&pins, &more).starts_with("d "));
    let inserted = [pin("a", 1), pin("x", 5), pin("b", 2), pin("c", 3)];
    assert!(difference(&pins, &inserted).starts_with("x "));
    let renamed = [pin("a", 1), pin("y", 2), pin("c", 3)];
    assert!(difference(&pins, &renamed).starts_with("b "));
}
