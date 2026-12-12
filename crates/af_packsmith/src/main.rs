#![forbid(unsafe_code)]
#![deny(clippy::float_arithmetic)]

mod build;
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

const CHECK_USAGE: &str =
    "usage: packsmith check <cards-src> [--candidates PATH] [--tables DIR] [--data DIR]";
const BUILD_USAGE: &str = "usage: packsmith build <cards-src> --out DIR --version X.Y.Z --title TEXT --date YYYY-MM-DD [--candidates PATH] [--tables DIR] [--data DIR]";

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
    let command = args.next().ok_or(CHECK_USAGE)?;
    let cards_src = args
        .next()
        .filter(|value| !is_flag(value))
        .map(PathBuf::from)
        .ok_or_else(|| {
            if command == OsStr::new("build") {
                BUILD_USAGE
            } else {
                CHECK_USAGE
            }
        })?;
    let is_build = command == OsStr::new("build");
    if !is_build && command != OsStr::new("check") {
        return Err(format!(
            "unknown command {}\n{CHECK_USAGE}\n{BUILD_USAGE}",
            command.to_string_lossy()
        ));
    }
    let mut out = None;
    let mut version = None;
    let mut title = None;
    let mut date = None;
    let mut candidates = None;
    let mut tables = None;
    let mut data = None;
    while let Some(flag) = args.next() {
        let option = match flag.to_str() {
            Some("--out") if is_build => &mut out,
            Some("--version") if is_build => &mut version,
            Some("--title") if is_build => &mut title,
            Some("--date") if is_build => &mut date,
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

    let workshop = cards_src.parent().unwrap_or_else(|| Path::new("."));
    let candidates = candidates.unwrap_or_else(|| workshop.join("candidates"));
    let tables = tables.unwrap_or_else(|| workshop.join("tables"));
    let data = data.unwrap_or_else(|| PathBuf::from("data"));
    let ctx = CheckContext::load(&cards_src, &data, &tables, &candidates)?;

    if is_build {
        let out = out.map(PathBuf::from).ok_or(BUILD_USAGE)?;
        let version = version
            .as_deref()
            .and_then(|value| parse_version(value.as_os_str()))
            .ok_or_else(|| "--version must be X.Y.Z with each component fitting u16".to_owned())?;
        let title = title
            .as_deref()
            .and_then(|value| value.to_str())
            .ok_or(BUILD_USAGE)?;
        let date = date
            .as_deref()
            .and_then(|value| value.to_str())
            .ok_or(BUILD_USAGE)?;
        let report = match build::build(&cards_src, &out, version, title, date, &ctx) {
            Ok(report) => report,
            Err(reasons) => {
                for reason in reasons {
                    println!("{reason}");
                }
                return Ok(1);
            }
        };
        println!(
            "built {}: {} cards, {}",
            out.display(),
            report.cards,
            report.content_hash
        );
        return Ok(0);
    }

    let cards = read_cards(&cards_src)?;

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

fn parse_version(value: &OsStr) -> Option<(u16, u16, u16)> {
    let text = value.to_str()?;
    let mut parts = text.split('.');
    let version = (
        parse_version_part(parts.next()?)?,
        parse_version_part(parts.next()?)?,
        parse_version_part(parts.next()?)?,
    );
    parts.next().is_none().then_some(version)
}

fn parse_version_part(part: &str) -> Option<u16> {
    if part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    part.parse().ok()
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
