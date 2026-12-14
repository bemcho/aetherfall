use super::{RunError, fixture_logs, load_hashes, recorded_end};
use af_home::{
    command::{HomeAction, HomeCommand, HomeEvent, Prompt},
    data::HomeData,
    sim::HomeSim,
    time::{Day, HomeTick, TICKS_PER_DAY, dawn_of},
    trace::{
        HOME_LAYOUT_VERSION, HomeLog, hash_line_after, home_hashes_text, replay_steps, run_log,
    },
    weighing::{WeighingReport, result_name},
};
use af_sim::trace::first_difference;
use std::{collections::BTreeMap, fmt, fmt::Write as _, fs, path::Path};

const FIXTURES: &str = "crates/af_home/tests/fixtures";
pub(super) const USAGE: &str = "af-headless home-run --log FILE [--until-day D] [--report FILE] [--print events|hashes|summary] [--data DIR]\n       af-headless home-replay LOG [--hashes FILE] [--data DIR]\n       af-headless home-rerecord --all [--fixtures DIR]";

pub fn run_home(sub: &str, args: &[String]) -> Result<String, RunError> {
    match sub {
        "home-run" => run_home_run(args).map_err(|e| RunError::Input(e.to_string())),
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

/// Where `home-run` takes the Weighing's report when the clock stops at the gate.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum GateSource {
    /// No report: the run stops at the gate.
    None,
    /// The report read from `--report FILE`, recorded at the gate.
    Report(WeighingReport),
}

/// Where a headless home run stopped (A12).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct HomeRunOutcome {
    pub tick: HomeTick,
    /// `ledger.day`: the last day begun.
    pub day: Day,
    /// The report recorded from the gate source, if the run reached the gate and recorded it.
    pub recorded: Option<WeighingReport>,
    /// The run stopped with `Prompt::AwaitResult` open.
    pub at_gate: bool,
}

/// Runs `log` to the end of `until_day`, recording the gate source's report at the Weighing gate.
///
/// # Panics
/// Panics if the log's setup cannot start a home, as `run_log` does.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the headless Weighing API (HA A12); the CLI prints each step through home_run_observed"
    )
)]
pub fn home_run(
    data: HomeData,
    log: &HomeLog,
    until_day: Day,
    gate: &GateSource,
) -> HomeRunOutcome {
    home_run_observed(data, log, until_day, gate, |_, _| {}).1
}

/// `home_run`, showing each attempted step to `observe` and keeping the sim.
///
/// The log's commands drive the run. When it stops at the gate with no command left for that
/// tick, a supplied report is recorded there and the run goes on; any other unanswered block
/// ends it.
fn home_run_observed(
    data: HomeData,
    log: &HomeLog,
    until_day: Day,
    gate: &GateSource,
    mut observe: impl FnMut(HomeTick, &HomeSim),
) -> (HomeSim, HomeRunOutcome) {
    let until = end_of_day(until_day);
    let mut sim = HomeSim::new(data, &log.setup).unwrap_or_else(|e| panic!("{e}"));
    replay_steps(&mut sim, log, until, &mut observe);
    let recorded = match gate {
        GateSource::Report(report) if awaits_result(&sim) => {
            record_at_gate(&mut sim, report, &mut observe).then(|| report.clone())
        }
        GateSource::Report(_) | GateSource::None => None,
    };
    if recorded.is_some() {
        replay_steps(&mut sim, log, until, &mut observe);
    }
    let outcome = HomeRunOutcome {
        tick: sim.tick(),
        day: sim.ledger().day,
        recorded,
        at_gate: awaits_result(&sim),
    };
    (sim, outcome)
}

fn awaits_result(sim: &HomeSim) -> bool {
    sim.ledger().prompts.contains(&Prompt::AwaitResult)
}

/// Steps the held gate tick with `RecordWeighing(report)`; true when the sim recorded it.
fn record_at_gate(
    sim: &mut HomeSim,
    report: &WeighingReport,
    observe: &mut impl FnMut(HomeTick, &HomeSim),
) -> bool {
    let gate_tick = sim.tick();
    sim.step(&[HomeCommand {
        tick: gate_tick,
        action: HomeAction::RecordWeighing(report.clone()),
    }]);
    observe(gate_tick, sim);
    recorded_weighing(sim)
}

fn recorded_weighing(sim: &HomeSim) -> bool {
    sim.events()
        .iter()
        .any(|event| matches!(event, HomeEvent::WeighingRecorded { .. }))
}

/// Why `home-run` could not run; each exits 2.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum HomeRunError {
    /// The arguments do not match the usage.
    Usage(String),
    /// `--bots SEED` needs the live bot Weighing, which is deferred with the M12 battle scope.
    BotsNotAvailable,
    /// The log, the data or the report could not be read.
    File(String),
}

impl fmt::Display for HomeRunError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage(message) | Self::File(message) => f.write_str(message),
            Self::BotsNotAvailable => write!(
                f,
                "home-run: --bots SEED is not available yet (the live bot Weighing is deferred); pass --report FILE\n{USAGE}"
            ),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PrintMode {
    Summary,
    Events,
    Hashes,
}

impl PrintMode {
    fn parse(value: &str) -> Result<Self, HomeRunError> {
        match value {
            "summary" => Ok(Self::Summary),
            "events" => Ok(Self::Events),
            "hashes" => Ok(Self::Hashes),
            other => Err(HomeRunError::Usage(format!(
                "invalid --print value: {other}"
            ))),
        }
    }
}

/// The parsed `home-run` arguments; `until_day: None` runs the whole month.
#[derive(Clone, PartialEq, Eq, Debug)]
struct HomeRunArgs<'a> {
    log: &'a Path,
    data_dir: Option<&'a str>,
    until_day: Option<Day>,
    report: Option<&'a Path>,
    print: PrintMode,
}

fn parse_home_run(args: &[String]) -> Result<HomeRunArgs<'_>, HomeRunError> {
    let opts = options(
        args,
        &[
            "--log",
            "--data",
            "--until-day",
            "--report",
            "--bots",
            "--print",
        ],
    )
    .map_err(HomeRunError::Usage)?;
    if opts.contains_key("--bots") {
        return Err(HomeRunError::BotsNotAvailable);
    }
    let log = opts
        .get("--log")
        .copied()
        .ok_or_else(|| HomeRunError::Usage(USAGE.to_owned()))?;
    Ok(HomeRunArgs {
        log: Path::new(log),
        data_dir: opts.get("--data").copied(),
        until_day: opts
            .get("--until-day")
            .copied()
            .map(parse_day)
            .transpose()?,
        report: opts.get("--report").copied().map(Path::new),
        print: PrintMode::parse(opts.get("--print").copied().unwrap_or("summary"))?,
    })
}

fn parse_day(value: &str) -> Result<Day, HomeRunError> {
    value
        .parse::<Day>()
        .ok()
        .filter(|d| (1..Day::MAX).contains(d))
        .ok_or_else(|| HomeRunError::Usage(format!("invalid day: {value}")))
}

fn load_report(path: &Path) -> Result<WeighingReport, HomeRunError> {
    let text = fs::read_to_string(path).map_err(|e| file_error(path, e))?;
    ron::from_str(&text).map_err(|e| file_error(path, e))
}

fn file_error(path: &Path, error: impl fmt::Display) -> HomeRunError {
    HomeRunError::File(format!("{}: {error}", path.display()))
}

fn run_home_run(args: &[String]) -> Result<String, HomeRunError> {
    let request = parse_home_run(args)?;
    let (data, log) = load(request.log, request.data_dir).map_err(HomeRunError::File)?;
    let gate = match request.report {
        Some(path) => GateSource::Report(load_report(path)?),
        None => GateSource::None,
    };
    let until_day = request.until_day.unwrap_or(data.clock.month_days);
    let mut printer = RunPrinter::new(request.print);
    let (sim, outcome) = home_run_observed(data, &log, until_day, &gate, |before, sim| {
        printer.observe(before, sim)
    });
    Ok(printer.finish(&sim, &outcome))
}

/// Collects what `home-run` prints: the `--print` lines, then the gate lines.
struct RunPrinter {
    mode: PrintMode,
    out: String,
    recorded_at: Option<HomeTick>,
}

impl RunPrinter {
    fn new(mode: PrintMode) -> Self {
        Self {
            mode,
            out: String::new(),
            recorded_at: None,
        }
    }

    fn observe(&mut self, before: HomeTick, sim: &HomeSim) {
        match self.mode {
            PrintMode::Events => {
                for event in sim.events() {
                    writeln!(self.out, "Home {before}: {event:?}").unwrap();
                }
            }
            PrintMode::Hashes => {
                if let Some(line) = hash_line_after(before, sim) {
                    writeln!(self.out, "{line}").unwrap();
                }
            }
            PrintMode::Summary => {}
        }
        if recorded_weighing(sim) {
            self.recorded_at = Some(before);
        }
    }

    fn finish(mut self, sim: &HomeSim, outcome: &HomeRunOutcome) -> String {
        if self.mode == PrintMode::Summary {
            writeln!(
                self.out,
                "home run: tick {}, day {}, {:?}, hash {:016x}",
                sim.tick(),
                sim.day(),
                sim.phase(),
                sim.state_hash()
            )
            .unwrap();
        }
        if let (Some(report), Some(tick)) = (&outcome.recorded, self.recorded_at) {
            let result = result_name(report, &sim.data().weighing);
            writeln!(
                self.out,
                "home-run: weighing recorded at tick {tick}: {result:?}"
            )
            .unwrap();
        }
        if outcome.at_gate {
            writeln!(
                self.out,
                "home-run: stopped at the Weighing gate, tick {}; pass --report FILE",
                outcome.tick
            )
            .unwrap();
        }
        if outcome.recorded.is_some() || outcome.at_gate {
            writeln!(
                self.out,
                "home-run: stopped at tick {}, day {}",
                outcome.tick, outcome.day
            )
            .unwrap();
        }
        self.out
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

#[cfg(test)]
mod tests {
    use super::*;
    use af_home::testkit;
    use af_sim::{ids::Faction, outcome::EndReason};
    use std::path::PathBuf;

    fn builtin() -> HomeData {
        HomeData::builtin().unwrap()
    }
    fn fixture_path(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../af_home/tests/fixtures")
            .join(format!("{name}.log"))
    }
    /// Read at run time: the `tender_each_area_*` logs are recorded by M12 Task 6 (R057).
    fn fixture(name: &str) -> HomeLog {
        let path = fixture_path(name);
        let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        HomeLog::from_text(&text).unwrap()
    }
    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }
    fn cli(values: &[&str]) -> Result<String, RunError> {
        run_home("home-run", &args(values))
    }
    fn planet_log() -> String {
        fixture_path("tender_each_area_planet")
            .to_string_lossy()
            .into_owned()
    }
    fn a_tidewarden_timeout() -> WeighingReport {
        testkit::report(
            Some(Faction::Tidewardens),
            EndReason::Timeout,
            (1050, 450),
            (3, 2),
            (2, 3),
            (410, 280),
        )
    }
    fn input_error(result: Result<String, RunError>) -> String {
        match result {
            Err(RunError::Input(message)) => message,
            other => panic!("expected a usage or file error (exit 2), got {other:?}"),
        }
    }

    /// A file in the temp directory, removed when dropped.
    struct ScratchFile(PathBuf);
    impl ScratchFile {
        fn new(name: &str, text: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("af-headless-{}-{name}", std::process::id()));
            fs::write(&path, text).unwrap();
            Self(path)
        }
        fn path(&self) -> &str {
            self.0.to_str().unwrap()
        }
    }
    impl Drop for ScratchFile {
        fn drop(&mut self) {
            fs::remove_file(&self.0).unwrap();
        }
    }

    #[test]
    fn without_a_report_home_run_stops_at_the_gate() {
        let o = home_run(
            builtin(),
            &fixture("tender_each_area_planet"),
            45,
            &GateSource::None,
        );
        // Day 16 has not begun.
        assert_eq!(
            (o.tick, o.day, o.at_gate, o.recorded.is_none()),
            (3_600, 15, true, true)
        );
    }
    #[test]
    fn a_report_file_is_recorded_at_the_gate_and_the_month_runs_on() {
        let rep = a_tidewarden_timeout();
        let o = home_run(
            builtin(),
            &fixture("tender_each_area_planet"),
            16,
            &GateSource::Report(rep.clone()),
        );
        assert_eq!((o.day, o.recorded), (16, Some(rep)));
    }
    #[test]
    fn bots_is_refused_until_the_live_weighing_exists() {
        let bots = ["--log", "x.log", "--bots", "1"];
        assert_eq!(
            parse_home_run(&args(&bots)),
            Err(HomeRunError::BotsNotAvailable)
        );
        let message = input_error(cli(&bots));
        assert!(
            message.contains("--bots SEED is not available yet"),
            "{message}"
        );
        assert!(message.contains("--report FILE"), "{message}");
    }
    #[test]
    fn the_cli_stops_at_the_gate_and_asks_for_a_report() {
        let out = cli(&["--log", planet_log().as_str()]).unwrap();
        let lines: Vec<_> = out.lines().collect();
        assert_eq!(
            lines[lines.len() - 2..],
            [
                "home-run: stopped at the Weighing gate, tick 3600; pass --report FILE",
                "home-run: stopped at tick 3600, day 15",
            ]
        );
    }
    #[test]
    fn the_cli_records_the_report_file_and_names_its_result() {
        let rep = a_tidewarden_timeout();
        let file = ScratchFile::new("weighing.ron", &ron::to_string(&rep).unwrap());
        let out = cli(&[
            "--log",
            planet_log().as_str(),
            "--until-day",
            "16",
            "--report",
            file.path(),
        ])
        .unwrap();
        let result = result_name(&rep, &builtin().weighing);
        let lines: Vec<_> = out.lines().collect();
        assert_eq!(
            lines[lines.len() - 2..],
            [
                format!("home-run: weighing recorded at tick 3600: {result:?}"),
                // M13: the Say follows the gate at dawn 16 and holds the clock; the log has no
                // command to answer it, so the run ends there.
                "home-run: stopped at tick 3601, day 16".to_owned(),
            ]
        );
    }
    #[test]
    fn an_unreadable_report_is_a_file_error() {
        let log = fixture_path("home_clock_days");
        let log = log.to_str().unwrap();
        let missing = input_error(cli(&["--log", log, "--report", "missing-report.ron"]));
        assert!(missing.contains("missing-report.ron"), "{missing}");
        let bad = ScratchFile::new("bad-weighing.ron", "(winner: Some(Tidewardens))");
        let malformed = input_error(cli(&["--log", log, "--report", bad.path()]));
        assert!(malformed.contains(bad.path()), "{malformed}");
    }
    #[test]
    fn a_log_that_never_reaches_the_gate_prints_only_its_summary() {
        let log = fixture_path("home_clock_days");
        let out = cli(&["--log", log.to_str().unwrap(), "--until-day", "3"]).unwrap();
        let lines: Vec<_> = out.lines().collect();
        assert_eq!(lines.len(), 1, "{out}");
        assert!(lines[0].starts_with("home run: tick 720, day 4, "), "{out}");
    }
}
