//! `af-tally sheet [--out DIR] [--cards FILE]`: writes the Cut 0 contact sheet (M19 Task 10; A4).
//!
//! Prints the report and exits 0, or prints one error line and exits 2.

use af_tally::data::{Glyphs, StepA};
use af_tally::sheet::{
    DISTANCES_FILE, NEARER_A_REAL, SheetCards, SheetReport, builtin_sheet_cards, load_sheet_cards,
    max_ms, mean_ms, write_sheet,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const DEFAULT_OUT: &str = "target/tally-sheet";
const USAGE: &str = "usage: af-tally sheet [--out DIR] [--cards FILE]";
const FAILURE: u8 = 2;

#[derive(Debug, PartialEq, Eq)]
struct Options {
    out: PathBuf,
    cards: Option<PathBuf>,
}

fn main() -> ExitCode {
    match run(std::env::args().skip(1)) {
        Ok(lines) => {
            for line in lines {
                println!("{line}");
            }
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("af-tally: {message}");
            ExitCode::from(FAILURE)
        }
    }
}

fn run(args: impl Iterator<Item = String>) -> Result<Vec<String>, String> {
    let options = parse_args(args)?;
    let cards = match &options.cards {
        Some(path) => read_cards(path)?,
        None => builtin_sheet_cards(),
    };
    let report = write_sheet(&cards, &StepA::builtin(), &Glyphs::builtin(), &options.out)?;
    report_lines(&report, &options.out)
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Options, String> {
    if args.next().as_deref() != Some("sheet") {
        return Err(USAGE.to_string());
    }
    let mut options = Options {
        out: PathBuf::from(DEFAULT_OUT),
        cards: None,
    };
    while let Some(flag) = args.next() {
        let value = args
            .next()
            .ok_or_else(|| format!("{flag} needs a value; {USAGE}"))?;
        match flag.as_str() {
            "--out" => options.out = PathBuf::from(value),
            "--cards" => options.cards = Some(PathBuf::from(value)),
            _ => return Err(format!("unknown option {flag}; {USAGE}")),
        }
    }
    Ok(options)
}

fn read_cards(path: &Path) -> Result<SheetCards, String> {
    let text = fs::read_to_string(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    load_sheet_cards(&text).map_err(|error| format!("{}: {error}", path.display()))
}

/// What the run prints: the file count, the raster timings and each Braid the distinctness
/// measure finds nearer to a Real Tally than to every other Braid.
fn report_lines(report: &SheetReport, out: &Path) -> Result<Vec<String>, String> {
    let distances_path = out.join(DISTANCES_FILE);
    let distances = fs::read_to_string(&distances_path)
        .map_err(|error| format!("cannot read {}: {error}", distances_path.display()))?;
    let mut lines = vec![
        format!("sheet: {} files in {}", report.files.len(), out.display()),
        format!(
            "rasters: {} Tallies, mean {} ms, max {} ms",
            report.raster_ms.len(),
            mean_ms(&report.raster_ms),
            max_ms(&report.raster_ms)
        ),
    ];
    let flagged = distances
        .lines()
        .filter(|line| line.contains(NEARER_A_REAL));
    lines.extend(flagged.map(str::to_string));
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(args: &[&str]) -> Result<Options, String> {
        parse_args(args.iter().map(|arg| arg.to_string()))
    }

    #[test]
    fn the_sheet_command_defaults_to_the_target_folder_and_the_builtin_cards() {
        assert_eq!(
            parsed(&["sheet"]),
            Ok(Options {
                out: PathBuf::from(DEFAULT_OUT),
                cards: None
            })
        );
    }

    #[test]
    fn both_flags_are_read_in_either_order() {
        let options = parsed(&["sheet", "--cards", "mine.ron", "--out", "here"]).unwrap();
        assert_eq!(options.out, PathBuf::from("here"));
        assert_eq!(options.cards, Some(PathBuf::from("mine.ron")));
    }

    #[test]
    fn an_unknown_command_flag_or_missing_value_is_refused() {
        assert!(parsed(&[]).unwrap_err().contains("usage"));
        assert!(parsed(&["draw"]).unwrap_err().contains("usage"));
        assert!(
            parsed(&["sheet", "--into", "x"])
                .unwrap_err()
                .contains("--into")
        );
        assert!(
            parsed(&["sheet", "--out"])
                .unwrap_err()
                .contains("--out needs a value")
        );
    }
}
