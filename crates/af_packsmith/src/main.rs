#![forbid(unsafe_code)]
#![deny(clippy::float_arithmetic)]

mod checks;
mod tables;
mod words;

use std::{
    env,
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
};

use checks::{CheckContext, check_card, parse_card, read_cards};

const USAGE: &str =
    "usage: packsmith check <cards-src> [--candidates PATH] [--tables DIR] [--data DIR]";

fn main() -> ExitCode {
    match run() {
        Ok(0) => ExitCode::SUCCESS,
        Ok(_) => ExitCode::from(1),
        Err(message) => {
            eprintln!("packsmith: {message}");
            ExitCode::from(2)
        }
    }
}

fn run() -> Result<usize, String> {
    let mut args = env::args_os().skip(1);
    if args.next().as_deref() != Some(OsStr::new("check")) {
        return Err(USAGE.into());
    }
    let cards_src = args
        .next()
        .filter(|value| !is_flag(value))
        .map(PathBuf::from)
        .ok_or(USAGE)?;
    let mut candidates = None;
    let mut tables = None;
    let mut data = None;
    while let Some(flag) = args.next() {
        let option = match flag.to_str() {
            Some("--candidates") => &mut candidates,
            Some("--tables") => &mut tables,
            Some("--data") => &mut data,
            _ => return Err(format!("unknown option {}", flag.to_string_lossy())),
        };
        if option.is_some() {
            return Err(format!("repeated option {}", flag.to_string_lossy()));
        }
        *option = Some(
            args.next()
                .filter(|value| !is_flag(value))
                .map(PathBuf::from)
                .ok_or_else(|| format!("missing value for {}", flag.to_string_lossy()))?,
        );
    }

    let cards = read_cards(&cards_src)?;
    let workshop = cards_src.parent().unwrap_or_else(|| Path::new("."));
    let candidates = candidates.unwrap_or_else(|| workshop.join("candidates"));
    let tables = tables.unwrap_or_else(|| workshop.join("tables"));
    let data = data.unwrap_or_else(|| PathBuf::from("data"));
    let ctx = CheckContext::load(&cards_src, &data, &tables, &candidates)?;

    let total = cards.len();
    let mut failed = 0;
    for (path, text) in cards {
        let name = path
            .file_name()
            .and_then(OsStr::to_str)
            .ok_or_else(|| format!("{}: expected a UTF-8 card file name", path.display()))?;
        let findings = match parse_card(name, &text) {
            Ok(card) => check_card(&card, &ctx),
            Err(findings) => findings,
        };
        if !findings.is_empty() {
            failed += 1;
        }
        for finding in findings {
            println!("{finding}");
        }
    }
    let passed = total - failed;
    println!("checked {total} cards: {passed} pass, {failed} fail");
    Ok(failed)
}

fn is_flag(arg: &OsStr) -> bool {
    arg.as_encoded_bytes().starts_with(b"--")
}

fn read_text(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))
}

fn sorted_entries(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = fs::read_dir(dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    let mut paths = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| format!("{}: {error}", dir.display()))?;
        paths.push(entry.path());
    }
    paths.sort();
    Ok(paths)
}
