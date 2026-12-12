use super::{RunError, fixture_logs, load_hashes, recorded_end};
use af_home::{
    data::HomeData,
    sim::HomeSim,
    time::{Day, HomeTick, TICKS_PER_DAY, dawn_of},
    trace::{HOME_LAYOUT_VERSION, HomeLog, home_hashes_text, replay_steps, run_log},
};
use af_sim::trace::first_difference;
use std::{collections::BTreeMap, fmt::Write as _, fs, path::Path};

const FIXTURES: &str = "crates/af_home/tests/fixtures";
pub(super) const USAGE: &str = "af-headless home-run --log FILE [--until-day D] [--print events|hashes|summary] [--data DIR]\n       af-headless home-replay LOG [--hashes FILE] [--data DIR]\n       af-headless home-rerecord --all [--fixtures DIR]";

pub fn run_home(sub: &str, args: &[String]) -> Result<String, RunError> {
    match sub {
        "home-run" => home_run(args).map_err(RunError::Input),
        "home-replay" => replay(args),
        "home-rerecord" => rerecord(args).map_err(RunError::Input),
        _ => Err(RunError::Input(USAGE.to_owned())),
    }
}

fn options<'a>(args: &'a [String], allowed: &[&str]) -> Result<BTreeMap<&'a str, &'a str>, String> {
    let (pairs, rest) = args.as_chunks::<2>();
    if let [flag] = rest {
        return Err(format!("missing value for {flag}"));
    }
    let mut values = BTreeMap::new();
    for [flag, value] in pairs {
        if value.starts_with("--") {
            return Err(format!("missing value for {flag}"));
        }
        if !allowed.contains(&flag.as_str())
            || values.insert(flag.as_str(), value.as_str()).is_some()
        {
            return Err(format!("unknown or repeated option: {flag}"));
        }
    }
    Ok(values)
}

fn load(path: &Path, dir: Option<&str>) -> Result<(HomeData, HomeLog), String> {
    let data = match dir {
        Some(dir) => HomeData::from_dir(Path::new(dir)),
        None => HomeData::builtin(),
    }
    .map_err(|e| e.to_string())?;
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let log = HomeLog::from_text(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    if let Some(pack) = &log.pack_hash {
        return Err(format!(
            "{}: line 1: unsupported home pack {pack}, expected pack=none",
            path.display()
        ));
    }
    if log.data_hash != data.hash() {
        eprintln!("warning: the home log was recorded with other data");
    }
    Ok((data, log))
}

fn end_of_day(day: Day) -> HomeTick {
    dawn_of(day) + TICKS_PER_DAY
}

fn home_run(args: &[String]) -> Result<String, String> {
    let opts = options(args, &["--log", "--data", "--until-day", "--print"])?;
    let path = opts.get("--log").ok_or(USAGE)?;
    let (data, log) = load(Path::new(path), opts.get("--data").copied())?;
    let day = match opts.get("--until-day") {
        None => data.clock.month_days,
        Some(value) => value
            .parse::<Day>()
            .ok()
            .filter(|d| (1..Day::MAX).contains(d))
            .ok_or_else(|| format!("invalid day: {value}"))?,
    };
    let until = end_of_day(day);
    match opts.get("--print").copied().unwrap_or("summary") {
        "hashes" => Ok(print_hashes(data, &log, until)),
        "events" => {
            let mut sim = HomeSim::new(data, &log.setup).map_err(|e| e.to_string())?;
            let mut out = String::new();
            replay_steps(&mut sim, &log, until, |tick, sim| {
                for event in sim.events() {
                    writeln!(out, "Home {tick}: {event:?}").unwrap();
                }
            });
            Ok(out)
        }
        "summary" => {
            let mut sim = HomeSim::new(data, &log.setup).map_err(|e| e.to_string())?;
            replay_steps(&mut sim, &log, until, |_, _| {});
            Ok(format!(
                "home run: tick {}, day {}, {:?}, hash {:016x}\n",
                sim.tick(),
                sim.day(),
                sim.phase(),
                sim.state_hash()
            ))
        }
        other => Err(format!("invalid --print value: {other}")),
    }
}

fn print_hashes(data: HomeData, log: &HomeLog, until: HomeTick) -> String {
    let mut out = String::new();
    for line in run_log(data, log, until) {
        writeln!(out, "{line}").unwrap();
    }
    out
}

fn failure(message: String) -> RunError {
    RunError::Verification {
        stdout: String::new(),
        message,
    }
}

fn replay(args: &[String]) -> Result<String, RunError> {
    let (path, args) = args
        .split_first()
        .filter(|(p, _)| !p.starts_with("--"))
        .ok_or_else(|| USAGE.to_owned())?;
    let opts = options(args, &["--data", "--hashes"])?;
    let (data, log) = load(Path::new(path), opts.get("--data").copied())?;
    let Some(hashes) = opts.get("--hashes") else {
        let until = end_of_day(data.clock.month_days);
        return Ok(print_hashes(data, &log, until));
    };
    let (layout, recorded) = load_hashes(Path::new(hashes))?;
    if layout != HOME_LAYOUT_VERSION {
        return Err(failure(
            "home state layout changed: run af-headless home-rerecord --all in its own commit"
                .into(),
        ));
    }
    let until = replay_end(Path::new(hashes), &recorded)?;
    let lines = run_log(data, &log, until);
    if let Some((tick, expected, actual)) = first_difference(&recorded, &lines) {
        return Err(failure(format!(
            "home replay mismatch at tick {tick}: recorded {} replayed {}",
            expected.unwrap_or("missing"),
            actual.unwrap_or("missing")
        )));
    }
    Ok(format!(
        "home replay ok: {} lines, last {}\n",
        lines.len(),
        lines.last().expect("nonempty matching fixture")
    ))
}

fn replay_end(path: &Path, lines: &[String]) -> Result<HomeTick, String> {
    let tick = recorded_end(lines).ok_or_else(|| {
        format!(
            "{}: no hash lines to determine the replay end",
            path.display()
        )
    })?;
    if tick >= HomeTick::from(Day::MAX) * TICKS_PER_DAY {
        return Err(format!(
            "{}: tick exceeds the home calendar",
            path.display()
        ));
    }
    Ok(tick)
}

fn rerecord(args: &[String]) -> Result<String, String> {
    let dir = match args {
        [all] if all == "--all" => FIXTURES,
        [all, flag, dir] | [flag, dir, all]
            if all == "--all" && flag == "--fixtures" && !dir.starts_with("--") =>
        {
            dir
        }
        _ => return Err(USAGE.into()),
    };
    let mut out = String::new();
    for path in fixture_logs(Path::new(dir))? {
        let hashes = path.with_extension("hashes");
        if !hashes
            .try_exists()
            .map_err(|e| format!("{}: {e}", hashes.display()))?
        {
            writeln!(
                out,
                "skipped {}: missing {}",
                path.display(),
                hashes.display()
            )
            .unwrap();
            continue;
        }
        let (_, old) = load_hashes(&hashes)?;
        let until = replay_end(&hashes, &old)?;
        let (data, log) = load(&path, None)?;
        let lines = run_log(data, &log, until);
        if recorded_end(&lines) != Some(until) {
            return Err(format!(
                "{}: no home hash at the recorded end tick {until}, keeping existing hashes",
                path.display()
            ));
        }
        fs::write(&hashes, home_hashes_text(&lines))
            .map_err(|e| format!("{}: {e}", hashes.display()))?;
        let name = path
            .file_stem()
            .unwrap_or(path.as_os_str())
            .to_string_lossy();
        writeln!(
            out,
            "home rerecorded {name}: {} lines, layout {HOME_LAYOUT_VERSION}",
            lines.len()
        )
        .unwrap();
    }
    Ok(out)
}
