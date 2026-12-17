#![forbid(unsafe_code)]
#![deny(clippy::float_arithmetic)]

mod homes;
mod playtest;
use std::{
    env,
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
};

use af_sim::{
    Tick,
    data::GameData,
    hash::LAYOUT_VERSION,
    trace::{CommandLog, first_difference, hashes_text, read_fixture, try_run_log},
};

const FIXTURES: &str = "crates/af_sim/tests/fixtures";
const USAGE: &str = "usage: af-headless replay <LOG> [--hashes FILE] [--until TICK] [--data DIR]\n       af-headless rerecord <LOG> | --all [--fixtures DIR]";
/// The subcommands that answer `--help`; another joins by its name.
const WITH_HELP: [&str; 2] = ["home-run", "home-summary"];

#[derive(Debug)]
enum RunError {
    Input(String),
    Verification {
        stdout: String,
        message: String,
    },
    /// A check whose printout already ends in the reason it failed.
    CheckFailed {
        stdout: String,
    },
}

impl From<String> for RunError {
    fn from(message: String) -> Self {
        Self::Input(message)
    }
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args().skip(1).collect();
    match run(&args) {
        Ok(stdout) => {
            print!("{stdout}");
            ExitCode::SUCCESS
        }
        Err(RunError::Verification { stdout, message }) => {
            print!("{stdout}");
            eprintln!("{message}");
            ExitCode::from(1)
        }
        Err(RunError::CheckFailed { stdout }) => {
            print!("{stdout}");
            ExitCode::from(1)
        }
        Err(RunError::Input(message)) => {
            eprintln!("{message}");
            ExitCode::from(2)
        }
    }
}

fn run(args: &[String]) -> Result<String, RunError> {
    match args
        .split_first()
        .map(|(command, rest)| (command.as_str(), rest))
    {
        Some((sub, args)) if WITH_HELP.contains(&sub) && asks_for_help(args) => {
            Ok(usage_of(sub) + "\n")
        }
        Some((
            sub @ ("home-run" | "home-summary" | "home-replay" | "home-rerecord" | "draws"
            | "test-pack"),
            args,
        )) => homes::run_home(sub, args),
        Some(("replay", args)) => replay(args),
        Some(("rerecord", args)) => rerecord(args).map_err(RunError::Input),
        _ => Err(RunError::Input(usage())),
    }
}

fn asks_for_help(args: &[String]) -> bool {
    args.iter().any(|arg| arg == "--help")
}

fn usage() -> String {
    format!("{USAGE}\n       {}", homes::USAGE)
}

/// The lines of `usage()` that show how to call `sub`.
fn usage_of(sub: &str) -> String {
    let usage = usage();
    let forms: Vec<&str> = usage
        .lines()
        .map(|line| line.trim_start_matches("usage:").trim_start())
        .filter(|form| form.split(' ').nth(1) == Some(sub))
        .collect();
    format!("usage: {}", forms.join("\n       "))
}

struct ReplayOptions<'a> {
    path: &'a Path,
    hashes: Option<&'a Path>,
    until: Option<Tick>,
    data_dir: Option<&'a Path>,
}

fn replay_options(args: &[String]) -> Result<ReplayOptions<'_>, String> {
    let (path, args) = args
        .split_first()
        .filter(|(path, _)| !path.starts_with("--"))
        .ok_or_else(|| USAGE.to_owned())?;
    let mut options = ReplayOptions {
        path: Path::new(path),
        hashes: None,
        until: None,
        data_dir: None,
    };
    let mut args = args.iter();
    while let Some(flag) = args.next() {
        let value = args
            .next()
            .filter(|arg| !arg.starts_with("--"))
            .ok_or_else(|| format!("missing value for {flag}"))?;
        match flag.as_str() {
            "--hashes" if options.hashes.is_none() => options.hashes = Some(Path::new(value)),
            "--until" if options.until.is_none() => {
                options.until = Some(
                    value
                        .parse()
                        .map_err(|_| format!("invalid tick: {value}"))?,
                );
            }
            "--data" if options.data_dir.is_none() => options.data_dir = Some(Path::new(value)),
            _ => return Err(format!("unknown or repeated replay option: {flag}")),
        }
    }
    Ok(options)
}

fn replay(args: &[String]) -> Result<String, RunError> {
    let ReplayOptions {
        path,
        hashes,
        until,
        data_dir,
    } = replay_options(args)?;
    let log = load_log(path)?;
    let recorded = hashes.map(load_hashes).transpose()?;
    let until = match (until, &recorded, log.commands.last()) {
        (Some(tick), _, _) => tick,
        (None, Some((_, lines)), _) => recorded_end(lines).unwrap_or(log.setup.scenario.start_tick),
        (None, None, Some(last)) => last.tick.checked_add(1).ok_or_else(|| {
            format!(
                "{}: last command tick has no following tick",
                path.display()
            )
        })?,
        (None, None, None) => log.setup.scenario.start_tick,
    };
    let data = if let Some(dir) = data_dir {
        GameData::from_dir(dir).map_err(|error| format!("{}: {error}", dir.display()))?
    } else {
        GameData::builtin()
    };
    let lines = replay_lines(path, data, &log, until)?;
    let mut stdout = String::new();
    for line in &lines {
        writeln!(stdout, "{line}").unwrap();
    }

    if let Some((layout, recorded)) = recorded {
        let failure = if layout != LAYOUT_VERSION {
            Some(
                "state layout changed: run af-headless rerecord --all in its own commit".to_owned(),
            )
        } else {
            first_difference(&recorded, &lines).map(|(tick, recorded, replayed)| {
                let recorded = recorded.unwrap_or("missing");
                let replayed = replayed.unwrap_or("missing");
                format!("replay mismatch at tick {tick}: recorded {recorded} replayed {replayed}")
            })
        };
        if let Some(message) = failure {
            return Err(RunError::Verification { stdout, message });
        }
        if let Some(last) = lines.last() {
            writeln!(stdout, "replay ok: {} lines, last {last}", lines.len()).unwrap();
        } else {
            stdout.push_str("replay ok: 0 lines\n");
        }
    }
    Ok(stdout)
}

fn load_log(path: &Path) -> Result<CommandLog, String> {
    let text = fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    CommandLog::from_text(&text).map_err(|error| format!("{}: {error}", path.display()))
}

fn load_hashes(path: &Path) -> Result<(u32, Vec<String>), String> {
    let text = fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    read_fixture(&text).map_err(|error| format!("{}: {error}", path.display()))
}

fn recorded_end(lines: &[String]) -> Option<Tick> {
    let (tick, _) = lines.last()?.split_once(' ')?;
    tick.parse().ok()
}

fn replay_lines(
    path: &Path,
    data: GameData,
    log: &CommandLog,
    until: Tick,
) -> Result<Vec<String>, String> {
    if data.hash() != log.data_hash {
        eprintln!("warning: the log was recorded with other data");
    }
    try_run_log(data, log, until).map_err(|error| format!("{}: {error}", path.display()))
}

fn rerecord(args: &[String]) -> Result<String, String> {
    let paths = match args {
        [all] if all == "--all" => fixture_logs(Path::new(FIXTURES))?,
        [all, fixtures, dir] | [fixtures, dir, all]
            if all == "--all" && fixtures == "--fixtures" =>
        {
            fixture_logs(Path::new(dir))?
        }
        [log] if !log.starts_with("--") => vec![PathBuf::from(log)],
        _ => return Err(USAGE.to_owned()),
    };
    let mut messages = String::new();
    for path in paths {
        let log = load_log(&path)?;
        let hashes = path.with_extension("hashes");
        if !hashes
            .try_exists()
            .map_err(|error| format!("{}: {error}", hashes.display()))?
        {
            messages.push_str(&format!(
                "skipped {}: missing {}\n",
                path.display(),
                hashes.display()
            ));
            continue;
        }
        let (_, recorded) = load_hashes(&hashes)?;
        let until = recorded_end(&recorded).ok_or_else(|| {
            format!(
                "{}: no hash lines to determine the replay end",
                hashes.display()
            )
        })?;
        let lines = replay_lines(&path, GameData::builtin(), &log, until)?;
        fs::write(&hashes, hashes_text(&lines))
            .map_err(|error| format!("{}: {error}", hashes.display()))?;
        let name = path
            .file_stem()
            .unwrap_or(path.as_os_str())
            .to_string_lossy();
        messages.push_str(&format!(
            "rerecorded {name}: {} lines, layout {LAYOUT_VERSION}\n",
            lines.len()
        ));
    }
    Ok(messages)
}

fn fixture_logs(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut paths = Vec::new();
    let dir_error = |error| format!("{}: {error}", dir.display());
    for entry in fs::read_dir(dir).map_err(dir_error)? {
        let entry = entry.map_err(dir_error)?;
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "log") && path.is_file() {
            paths.push(path);
        }
    }
    paths.sort_unstable();
    Ok(paths)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_returns_replayed_hash_lines() {
        let log = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../af_sim/tests/fixtures/skeleton_walk.log");
        let stdout = run(&[
            "replay".to_owned(),
            log.to_str().unwrap().to_owned(),
            "--until".to_owned(),
            "40".to_owned(),
        ])
        .unwrap();
        let hashes = include_str!("../../af_sim/tests/fixtures/skeleton_walk.hashes");
        assert_eq!(stdout, format!("{}\n", hashes.lines().nth(1).unwrap()));
    }
}
