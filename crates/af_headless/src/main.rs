#![forbid(unsafe_code)]

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::ExitCode,
};

use af_sim::{
    Tick,
    data::GameData,
    hash::LAYOUT_VERSION,
    trace::{CommandLog, hashes_text, read_fixture, try_run_log},
};

const FIXTURES: &str = "crates/af_sim/tests/fixtures";
const USAGE: &str = "usage: af-headless replay <LOG> [--hashes FILE] [--until TICK] [--data DIR]\n       af-headless rerecord <LOG> | --all [--fixtures DIR]";

fn main() -> ExitCode {
    let args: Vec<_> = env::args().skip(1).collect();
    match run(&args) {
        Ok(stdout) => {
            print!("{stdout}");
            ExitCode::SUCCESS
        }
        Err((code, message)) => {
            eprintln!("{message}");
            ExitCode::from(code as u8)
        }
    }
}

fn run(args: &[String]) -> Result<String, (i32, String)> {
    match args
        .split_first()
        .map(|(command, rest)| (command.as_str(), rest))
    {
        Some(("replay", args)) => replay(args),
        Some(("rerecord", args)) => rerecord(args).map_err(|error| (2, error)),
        _ => Err((2, USAGE.to_owned())),
    }
}

fn replay(args: &[String]) -> Result<String, (i32, String)> {
    let (path, args) = args
        .split_first()
        .filter(|(path, _)| !path.starts_with("--"))
        .ok_or_else(|| (2, USAGE.to_owned()))?;
    let (mut hashes, mut until, mut data_dir) = (None, None, None);
    let mut args = args.iter();
    while let Some(flag) = args.next() {
        let value = args
            .next()
            .filter(|arg| !arg.starts_with("--"))
            .ok_or_else(|| (2, format!("missing value for {flag}")))?;
        match flag.as_str() {
            "--hashes" if hashes.is_none() => hashes = Some(Path::new(value)),
            "--until" if until.is_none() => {
                until = Some(
                    value
                        .parse::<Tick>()
                        .map_err(|_| (2, format!("invalid tick: {value}")))?,
                );
            }
            "--data" if data_dir.is_none() => data_dir = Some(Path::new(value)),
            _ => return Err((2, format!("unknown or repeated replay option: {flag}"))),
        }
    }

    let path = Path::new(path);
    let log = load_log(path).map_err(|error| (2, error))?;
    let recorded = hashes
        .map(load_hashes)
        .transpose()
        .map_err(|error| (2, error))?;
    let until = match (until, &recorded, log.commands.last()) {
        (Some(tick), _, _) => tick,
        (None, Some((_, lines)), _) => recorded_end(lines, &log),
        (None, None, Some(last)) => last.tick.checked_add(1).ok_or_else(|| {
            (
                2,
                format!(
                    "{}: last command tick has no following tick",
                    path.display()
                ),
            )
        })?,
        (None, None, None) => log.setup.scenario.start_tick,
    };
    let data = if let Some(dir) = data_dir {
        GameData::from_dir(dir).map_err(|error| (2, format!("{}: {error}", dir.display())))?
    } else {
        GameData::builtin()
    };
    let lines = replay_lines(path, data, &log, until).map_err(|error| (2, error))?;
    for line in &lines {
        println!("{line}");
    }

    if let Some((layout, recorded)) = recorded {
        if layout != LAYOUT_VERSION {
            return Err((
                1,
                "state layout changed: run af-headless rerecord --all in its own commit".to_owned(),
            ));
        }
        for index in 0..recorded.len().max(lines.len()) {
            let expected = recorded.get(index);
            let actual = lines.get(index);
            if expected != actual {
                return Err((1, mismatch(expected, actual)));
            }
        }
        if let Some(last) = lines.last() {
            return Ok(format!("replay ok: {} lines, last {last}\n", lines.len()));
        }
        return Ok("replay ok: 0 lines\n".to_owned());
    }
    Ok(String::new())
}

fn mismatch(recorded: Option<&String>, replayed: Option<&String>) -> String {
    // When one list omits a tick, report the first tick with a missing line.
    let (tick, recorded, replayed) = match (
        recorded.map(|line| hash_parts(line)),
        replayed.map(|line| hash_parts(line)),
    ) {
        (Some((tick, hash)), Some((other, _))) if tick_num(tick) < tick_num(other) => {
            (tick, hash, "missing")
        }
        (Some((tick, _)), Some((other, hash))) if tick_num(tick) > tick_num(other) => {
            (other, "missing", hash)
        }
        (Some((tick, hash)), Some((_, other))) => (tick, hash, other),
        (Some((tick, hash)), None) => (tick, hash, "missing"),
        (None, Some((tick, hash))) => (tick, "missing", hash),
        (None, None) => unreachable!("equal lines"),
    };
    format!("replay mismatch at tick {tick}: recorded {recorded} replayed {replayed}")
}

fn hash_parts(line: &str) -> (&str, &str) {
    line.split_once(' ').expect("validated hash line")
}

fn tick_num(tick: &str) -> Tick {
    tick.parse().expect("validated hash tick")
}

fn load_log(path: &Path) -> Result<CommandLog, String> {
    let text = fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    CommandLog::from_text(&text).map_err(|error| format!("{}: {error}", path.display()))
}

fn load_hashes(path: &Path) -> Result<(u32, Vec<String>), String> {
    let text = fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    read_fixture(&text).map_err(|error| format!("{}: {error}", path.display()))
}

fn recorded_end(lines: &[String], log: &CommandLog) -> Tick {
    lines.last().map_or(log.setup.scenario.start_tick, |line| {
        tick_num(hash_parts(line).0)
    })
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
        [all, fixtures, dir] if all == "--all" && fixtures == "--fixtures" => {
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
        let lines = replay_lines(
            &path,
            GameData::builtin(),
            &log,
            recorded_end(&recorded, &log),
        )?;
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
