use super::{RunError, fixture_logs, load_hashes, playtest, recorded_end};
use af_cards::{
    card::Card,
    draw::{DrawStats, draw_stats},
    pack::{PackError, SlicePack, builtin_slice, load_pack_dir, write_cards},
    testkit::test_pack,
};
use af_home::{
    command::{HomeAction, HomeCommand, HomeEvent, HomeRefusal, Prompt},
    data::{ClampRules, HomeData, HomeDataError, QuestionRules},
    day_book::DayBook,
    playtest::{CovenantSpeed, MonthRow, append},
    save::{SaveFile, write_save, write_save_text},
    sim::{HomeSetupError, HomeSim},
    summary::summary_lines,
    time::{Day, HomeTick, TICKS_PER_DAY, dawn_of},
    trace::{
        HOME_LAYOUT_VERSION, HomeLog, hash_line_after, home_hashes_text, pack_for_log,
        replay_steps, run_log,
    },
    weighing::{WeighingReport, result_name},
};
use af_sim::trace::first_difference;
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    fmt,
    fmt::Write as _,
    fs, io,
    ops::RangeInclusive,
    path::{Path, PathBuf},
};

const FIXTURES: &str = "crates/af_home/tests/fixtures";
const SAVES: &str = "data/home/saves";
pub(super) const USAGE: &str = "af-headless home-run --log FILE [--until-day D] [--report FILE] [--print events|hashes|summary] [--data DIR] [--pack DIR] [--save-to FILE] [--measures FILE]\n       af-headless home-summary FILE...\n       af-headless home-replay LOG [--hashes FILE] [--data DIR] [--pack DIR]\n       af-headless home-rerecord --all [--fixtures DIR] [--saves DIR]\n       af-headless home-rerecord LOG --until TICK\n       af-headless draws --tag TAG --seeds A..B [--pack DIR]\n       af-headless test-pack --out DIR";

pub fn run_home(sub: &str, args: &[String]) -> Result<String, RunError> {
    match sub {
        "home-run" => run_home_run(args).map_err(RunError::from),
        "home-summary" => playtest::home_summary(args).map_err(|e| RunError::Input(e.to_string())),
        "home-replay" => replay(args),
        "home-rerecord" => rerecord(args).map_err(RunError::Input),
        "draws" => draws(args),
        "test-pack" => run_test_pack(args).map_err(|e| RunError::Input(e.to_string())),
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

fn load(path: &Path, dir: Option<&str>) -> Result<(HomeData, HomeLog, String), String> {
    let data = match dir {
        Some(dir) => HomeData::from_dir(Path::new(dir)),
        None => HomeData::builtin(),
    }
    .map_err(|e| e.to_string())?;
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let log = HomeLog::from_text(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok((data, log, text))
}

/// The slice pack at `source` could not be loaded.
#[derive(Clone, PartialEq, Eq, Debug)]
struct PackLoadError {
    source: String,
    error: PackError,
}

impl fmt::Display for PackLoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {:?}", self.source, self.error)
    }
}

/// The pack in `dir`, else the built-in slice.
fn load_slice(dir: Option<&Path>) -> Result<SlicePack, PackLoadError> {
    let (source, loaded) = match dir {
        Some(dir) => (dir.display().to_string(), load_pack_dir(dir, false)),
        None => ("built-in slice".to_owned(), builtin_slice()),
    };
    loaded.map_err(|error| PackLoadError { source, error })
}

/// `load_slice`, where a pack that does not load counts as none installed, with a warning.
fn installed_pack(dir: Option<&Path>) -> Option<SlicePack> {
    load_slice(dir)
        .inspect_err(|error| eprintln!("warning: no home pack installed: {error}"))
        .ok()
}

/// The pack the log at `path` runs on (HA 3.17), taken from `--pack DIR` when given.
fn pack_to_run(
    path: &Path,
    log: &HomeLog,
    pack_dir: Option<&Path>,
) -> Result<Option<SlicePack>, String> {
    let pack = if log.pack_hash.is_none() && pack_dir.is_some() {
        Err("the log was recorded with no pack".to_owned())
    } else {
        pack_for_log(log, installed_pack(pack_dir))
    };
    pack.map_err(|message| format!("{}: {message}", path.display()))
}

/// `test_pack()`, when the header of `log` names it.
fn recorded_test_pack(log: &HomeLog) -> Option<SlicePack> {
    let pack = test_pack();
    (log.pack_hash.as_ref() == Some(&pack.pack.content_hash)).then_some(pack)
}

/// The pack `home-replay` and `home-rerecord` run the log at `path` on: `pack_to_run`, except that
/// with no `--pack DIR` a log recorded on `test_pack()` runs on it (M15 N6).
fn pack_to_replay(
    path: &Path,
    log: &HomeLog,
    pack_dir: Option<&Path>,
) -> Result<Option<SlicePack>, String> {
    match (pack_dir, recorded_test_pack(log)) {
        (None, Some(pack)) => Ok(Some(pack)),
        _ => pack_to_run(path, log, pack_dir),
    }
}

fn warn_other_data(log: &HomeLog, loaded: u64) {
    if log.data_hash != loaded {
        eprintln!(
            "warning: the home log was recorded with other data (log {:016x}, loaded {loaded:016x})",
            log.data_hash
        );
    }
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
    pack: Option<SlicePack>,
    log: &HomeLog,
    until_day: Day,
    gate: &GateSource,
) -> HomeRunOutcome {
    home_run_sim(data, pack, log, until_day, gate).1
}

/// `home_run`, keeping the sim where the run stopped.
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
pub fn home_run_sim(
    data: HomeData,
    pack: Option<SlicePack>,
    log: &HomeLog,
    until_day: Day,
    gate: &GateSource,
) -> (HomeSim, HomeRunOutcome) {
    home_run_observed(data, pack, log, until_day, gate, |_, _| {})
}

/// `home_run`, showing each attempted step to `observe` and keeping the sim.
///
/// The log's commands drive the run. When it stops at the gate with no command left for that
/// tick, a supplied report is recorded there and the run goes on; any other unanswered block
/// ends it.
fn home_run_observed(
    data: HomeData,
    pack: Option<SlicePack>,
    log: &HomeLog,
    until_day: Day,
    gate: &GateSource,
    mut observe: impl FnMut(HomeTick, &HomeSim),
) -> (HomeSim, HomeRunOutcome) {
    let until = end_of_day(until_day);
    let mut sim = HomeSim::new(data, &log.setup, pack).unwrap_or_else(|e| panic!("{e}"));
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

/// Why `home-run` failed. `MonthNotClosed` exits 1, every other case 2.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum HomeRunError {
    /// The arguments do not match the usage.
    Usage(String),
    /// `--bots SEED` needs the live bot Weighing, which is deferred with the M12 battle scope.
    BotsNotAvailable,
    /// The log, the data or the report could not be read, or a result not written.
    File(String),
    /// The log cannot run on the pack at hand.
    Pack(String),
    /// `--measures` has no row to write: the run, which printed `printed`, ended before the close.
    MonthNotClosed { printed: String },
}

impl fmt::Display for HomeRunError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage(message) | Self::File(message) => f.write_str(message),
            Self::Pack(message) => write!(f, "home-run: {message}"),
            Self::BotsNotAvailable => write!(
                f,
                "home-run: --bots SEED is not available yet (the live bot Weighing is deferred); pass --report FILE\n{USAGE}"
            ),
            Self::MonthNotClosed { .. } => {
                f.write_str("home-run: the Month did not close; no row written")
            }
        }
    }
}

impl From<HomeRunError> for RunError {
    fn from(error: HomeRunError) -> Self {
        let message = error.to_string();
        match error {
            HomeRunError::MonthNotClosed { printed } => Self::CheckFailed {
                stdout: format!("{printed}{message}\n"),
            },
            HomeRunError::Usage(_)
            | HomeRunError::BotsNotAvailable
            | HomeRunError::File(_)
            | HomeRunError::Pack(_) => Self::Input(message),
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

/// The parsed `home-run` arguments.
#[derive(Clone, PartialEq, Eq, Debug)]
struct HomeRunArgs<'a> {
    log: &'a Path,
    data_dir: Option<&'a str>,
    pack_dir: Option<&'a Path>,
    until_day: Option<Day>,
    report: Option<&'a Path>,
    print: PrintMode,
    save_to: Option<&'a Path>,
    measures: Option<&'a Path>,
}

impl HomeRunArgs<'_> {
    /// The last day to run: `--until-day`, else the last of the Month. `--measures` goes on by
    /// default to the day after it, when the Month is closed.
    fn last_day(&self, month_days: Day) -> Day {
        let default = month_days + Day::from(self.measures.is_some());
        self.until_day.unwrap_or(default)
    }
}

fn parse_home_run(args: &[String]) -> Result<HomeRunArgs<'_>, HomeRunError> {
    let opts = options(
        args,
        &[
            "--log",
            "--data",
            "--pack",
            "--until-day",
            "--report",
            "--bots",
            "--print",
            "--save-to",
            "--measures",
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
        pack_dir: opts.get("--pack").copied().map(Path::new),
        until_day: opts
            .get("--until-day")
            .copied()
            .map(parse_day)
            .transpose()?,
        report: opts.get("--report").copied().map(Path::new),
        print: PrintMode::parse(opts.get("--print").copied().unwrap_or("summary"))?,
        save_to: opts.get("--save-to").copied().map(Path::new),
        measures: opts.get("--measures").copied().map(Path::new),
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
    let (data, log, _) = load(request.log, request.data_dir).map_err(HomeRunError::File)?;
    let pack = pack_to_run(request.log, &log, request.pack_dir).map_err(HomeRunError::Pack)?;
    warn_other_data(&log, data.hash());
    let gate = match request.report {
        Some(path) => GateSource::Report(load_report(path)?),
        None => GateSource::None,
    };
    let until_day = request.last_day(data.clock.month_days);
    let mut printer = RunPrinter::new(request.print);
    let mut speed = CovenantSpeed::default();
    let (sim, outcome) = home_run_observed(data, pack, &log, until_day, &gate, |before, sim| {
        printer.observe(before, sim);
        speed.observe(before, sim, false);
    });
    let mut out = printer.finish(&sim, &outcome);
    if let Some(path) = request.save_to {
        out += &save_run(path, &sim)?;
    }
    if let Some(path) = request.measures {
        match measure_run(path, &sim, &speed)? {
            Some(line) => out += &line,
            None => return Err(HomeRunError::MonthNotClosed { printed: out }),
        }
    }
    Ok(out)
}

/// Writes the home where the run stopped to `path` and names the saved hash.
fn save_run(path: &Path, sim: &HomeSim) -> Result<String, HomeRunError> {
    write_save(path, &sim.save()).map_err(HomeRunError::File)?;
    Ok(format!(
        "home-run: saved {} hash {:016x}\n",
        path.display(),
        sim.state_hash()
    ))
}

/// Appends the closed Month's row to `path` and names the file; `None` when the Month is open.
fn measure_run(
    path: &Path,
    sim: &HomeSim,
    speed: &CovenantSpeed,
) -> Result<Option<String>, HomeRunError> {
    let Some(row) = MonthRow::from_sim("headless", sim, speed) else {
        return Ok(None);
    };
    append(path, &row).map_err(|e| file_error(path, e))?;
    Ok(Some(format!(
        "home-run: wrote one row to {}\n",
        path.display()
    )))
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
            for line in month_summary_lines(sim) {
                writeln!(self.out, "summary: {line}").unwrap();
            }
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

/// The closed Month's summary lines (HA 3.12), or one line saying the Month is still open.
fn month_summary_lines(sim: &HomeSim) -> Vec<String> {
    match sim.summary() {
        Some(summary) => summary_lines(&summary),
        None => vec!["month not closed".to_owned()],
    }
}

fn print_hashes(data: HomeData, pack: Option<SlicePack>, log: &HomeLog, until: HomeTick) -> String {
    let mut out = String::new();
    for line in run_log(data, pack, log, until) {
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
    let path = Path::new(path);
    let opts = options(args, &["--data", "--hashes", "--pack"])?;
    let (data, log, _) = load(path, opts.get("--data").copied())?;
    let pack_dir = opts.get("--pack").copied().map(Path::new);
    let pack = pack_to_replay(path, &log, pack_dir).map_err(|e| format!("home-replay: {e}"))?;
    warn_other_data(&log, data.hash());
    let Some(hashes) = opts.get("--hashes") else {
        let until = end_of_day(data.clock.month_days);
        return Ok(print_hashes(data, pack, &log, until));
    };
    let (layout, recorded) = load_hashes(Path::new(hashes))?;
    if layout != HOME_LAYOUT_VERSION {
        return Err(failure(
            "home state layout changed: run af-headless home-rerecord --all in its own commit"
                .into(),
        ));
    }
    let until = replay_end(Path::new(hashes), &recorded)?;
    let lines = run_log(data, pack, &log, until);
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
    validate_replay_tick(path, tick)?;
    Ok(tick)
}

fn validate_replay_tick(path: &Path, tick: HomeTick) -> Result<(), String> {
    if tick >= HomeTick::from(Day::MAX) * TICKS_PER_DAY {
        return Err(format!(
            "{}: tick exceeds the home calendar",
            path.display()
        ));
    }
    Ok(())
}

/// The parsed `home-rerecord` arguments; `saves: None` is the default saves folder.
struct RerecordArgs<'a> {
    fixtures: &'a Path,
    saves: Option<&'a Path>,
}

fn parse_rerecord(args: &[String]) -> Result<RerecordArgs<'_>, String> {
    let flags = match args {
        [all, flags @ ..] | [flags @ .., all] if all == "--all" => flags,
        _ => return Err(USAGE.into()),
    };
    let opts = options(flags, &["--fixtures", "--saves"]).map_err(|e| format!("{e}\n{USAGE}"))?;
    Ok(RerecordArgs {
        fixtures: Path::new(opts.get("--fixtures").copied().unwrap_or(FIXTURES)),
        saves: opts.get("--saves").copied().map(Path::new),
    })
}

fn rerecord(args: &[String]) -> Result<String, String> {
    if let [path, flags @ ..] = args
        && !path.starts_with("--")
    {
        return rerecord_one(Path::new(path), flags);
    }
    let request = parse_rerecord(args)?;
    let mut out = rerecord_fixtures(request.fixtures)?;
    match request.saves {
        Some(dir) => out += &rerecord_saves(dir)?,
        None if Path::new(SAVES).is_dir() => out += &rerecord_saves(Path::new(SAVES))?,
        // The default folder is relative to the repository root; elsewhere there is no save to
        // stage, which is said on stderr so stdout keeps only the rerecorded lines.
        None => eprintln!("home rerecord: no {SAVES} folder here; no saves written"),
    }
    Ok(out)
}

fn rerecord_one(path: &Path, flags: &[String]) -> Result<String, String> {
    if path.extension().is_none_or(|ext| ext != "log") {
        return Err(format!("{}: expected a .log file", path.display()));
    }
    let opts = options(flags, &["--until"])?;
    let until = opts
        .get("--until")
        .ok_or_else(|| USAGE.to_owned())?
        .parse::<HomeTick>()
        .map_err(|_| "--until must be a positive home tick".to_owned())?;
    if until == 0 {
        return Err("--until must be a positive home tick".into());
    }
    validate_replay_tick(path, until)?;
    rerecord_fixture(path, &path.with_extension("hashes"), until)
}

fn rerecord_fixtures(dir: &Path) -> Result<String, String> {
    let mut out = String::new();
    for path in fixture_logs(dir)? {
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
        out += &rerecord_fixture(&path, &hashes, until)?;
    }
    Ok(out)
}

fn rerecord_fixture(path: &Path, hashes: &Path, until: HomeTick) -> Result<String, String> {
    let (data, log, text) = load(path, None)?;
    let pack = pack_to_replay(path, &log, None).map_err(|e| format!("home-rerecord: {e}"))?;
    let data_hash = data.hash();
    let hash_every = data.clock.hash_every_ticks;
    if !until.is_multiple_of(hash_every) {
        return Err(format!(
            "{}: tick {until} is not a hash tick (every {hash_every} ticks)",
            path.display()
        ));
    }
    let lines = run_log(data, pack, &log, until);
    if recorded_end(&lines) != Some(until) {
        return Err(format!(
            "{}: no home hash at the requested end tick {until}, keeping existing files",
            path.display()
        ));
    }
    write_save_text(hashes, &home_hashes_text(&lines))?;
    refresh_data_header(path, text, log.data_hash, data_hash)?;
    Ok(format!(
        "home rerecorded {}: {} lines, layout {HOME_LAYOUT_VERSION}\n",
        file_stem(path),
        lines.len()
    ))
}

fn refresh_data_header(path: &Path, mut text: String, old: u64, loaded: u64) -> Result<(), String> {
    if old != loaded {
        // HomeLog::from_text already validated that the first line has this exact header format.
        let key = " data=";
        let start = text.find(key).expect("validated Home log header") + key.len();
        text.replace_range(start..start + 16, &format!("{loaded:016x}"));
        write_save_text(path, &text)?;
    }
    Ok(())
}

fn file_stem(path: &Path) -> std::borrow::Cow<'_, str> {
    path.file_stem()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
}

/// `data/home/saves/<name>.stage.ron`: the tick a staged save stops at and, where play cannot
/// reach it, the Hearth the save is given there (HA 5.2).
#[derive(Clone, PartialEq, Eq, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stage {
    pub until_tick: HomeTick,
    pub hearth: Option<i32>,
}

/// Where `staged_sim` stops a log.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StagedStop {
    /// At this tick, from the log's stage file.
    AtTick(HomeTick),
    /// At the first blocked tick with no command left, which must be `limit` at the latest.
    AtBlock { limit: HomeTick },
}

/// What `staged_sim` does before a step.
enum NextStep {
    Step,
    Stop,
    Refuse(String),
}

/// Why no save can be made from a staged log.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum StagedError {
    /// The log cannot start a home or does not reach its stop; it gets no save.
    NoStop(String),
    /// The home refused a command, so the log no longer plays the state it was staged for.
    CommandRefused { tick: HomeTick, reason: HomeRefusal },
}

impl fmt::Display for StagedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoStop(reason) => f.write_str(reason),
            Self::CommandRefused { tick, reason } => {
                write!(f, "command at tick {tick} refused: {reason:?}")
            }
        }
    }
}

/// Steps the log on `pack` from its setup, applying each command once at its stamped tick, until
/// `stop`.
pub fn staged_sim(
    data: HomeData,
    pack: Option<SlicePack>,
    log: &HomeLog,
    stop: StagedStop,
) -> Result<HomeSim, StagedError> {
    let mut sim = HomeSim::new(data, &log.setup, pack)
        .map_err(|error| StagedError::NoStop(error.to_string()))?;
    let mut cursor = 0;
    loop {
        let rest = &log.commands[cursor..];
        match next_step(&sim, rest.first().map(|command| command.tick), stop) {
            NextStep::Stop => return Ok(sim),
            NextStep::Refuse(reason) => return Err(StagedError::NoStop(reason)),
            NextStep::Step => {
                let tick = sim.tick();
                let due = &rest[..rest.partition_point(|command| command.tick == tick)];
                sim.step(due);
                if let Some(reason) = first_refusal(&sim) {
                    return Err(StagedError::CommandRefused { tick, reason });
                }
                cursor += due.len();
            }
        }
    }
}

fn first_refusal(sim: &HomeSim) -> Option<HomeRefusal> {
    sim.events().iter().find_map(|event| match event {
        HomeEvent::Refused { reason } => Some(*reason),
        _ => None,
    })
}

/// The stop rules in their order: the stop tick, a block the log does not answer, the limit.
/// It never waits at a held tick for a later command.
fn next_step(sim: &HomeSim, next_command: Option<HomeTick>, stop: StagedStop) -> NextStep {
    let tick = sim.tick();
    if stop == StagedStop::AtTick(tick) {
        return NextStep::Stop;
    }
    if sim.blocked() && next_command != Some(tick) {
        return match (stop, next_command) {
            (StagedStop::AtBlock { .. }, None) => NextStep::Stop,
            (StagedStop::AtBlock { .. }, Some(next)) => NextStep::Refuse(format!(
                "is blocked at tick {tick} with its next command at tick {next}"
            )),
            (StagedStop::AtTick(until), _) => NextStep::Refuse(format!(
                "is blocked at tick {tick} before its stop tick {until}"
            )),
        };
    }
    match stop {
        StagedStop::AtBlock { limit } if tick == limit => NextStep::Refuse(format!(
            "does not stop at a blocked tick before tick {limit}"
        )),
        _ => NextStep::Step,
    }
}

/// Writes `<name>.ron` beside each `<name>.log` in `dir`, or says why a log gets none. A staged
/// save is a start state for the app, so a log runs on the installed pack, whatever its header
/// names (HA 1.5). The exception is a log recorded on `test_pack()`: it stays on that pack, which
/// the walk that loads its save passes with `--pack` (M15 N6 items 4 and 5).
fn rerecord_saves(dir: &Path) -> Result<String, String> {
    let installed = load_slice(None).map_err(|error| format!("home-rerecord: {error}"))?;
    let mut out = String::new();
    for log_path in fixture_logs(dir)? {
        out += &rerecord_save(&log_path, &installed)?;
    }
    Ok(out)
}

fn rerecord_save(log_path: &Path, installed: &SlicePack) -> Result<String, String> {
    let (data, log, _) = load(log_path, None)?;
    let stage = read_stage(&log_path.with_extension("stage.ron"), &data.clamp)
        .map_err(|error| format!("home-rerecord: {error}"))?;
    let stop = staged_stop(stage.as_ref(), &data);
    let log_name = log_path
        .file_name()
        .unwrap_or(log_path.as_os_str())
        .to_string_lossy();
    let pack = recorded_test_pack(&log).unwrap_or_else(|| installed.clone());
    match staged_sim(data, Some(pack), &log, stop) {
        Ok(played) => {
            let sim = match stage.and_then(|stage| stage.hearth) {
                Some(hearth) => with_hearth(&played, hearth)
                    .map_err(|error| format!("home-rerecord: {log_name}: {error}"))?,
                None => played,
            };
            write_staged_save(log_path, &log, &sim)
        }
        Err(StagedError::NoStop(reason)) => Ok(format!(
            "home rerecord: {log_name} {reason}; no save written\n"
        )),
        Err(error @ StagedError::CommandRefused { .. }) => {
            Err(format!("home-rerecord: {log_name}: {error}"))
        }
    }
}

/// The home of `sim` reloaded through its save with Hearth at `hearth` and no cause line for it.
fn with_hearth(sim: &HomeSim, hearth: i32) -> Result<HomeSim, HomeSetupError> {
    let mut save = sim.save();
    save.state.ledger.measures.hearth = hearth;
    HomeSim::from_save(sim.data().clone(), save, sim.pack().cloned())
}

/// Writes `sim` beside the log that was staged into it, and returns the lines that tell it. The
/// save holds no day book: a staged save is a start state, and no walk's file changes with the book.
fn write_staged_save(log_path: &Path, log: &HomeLog, sim: &HomeSim) -> Result<String, String> {
    let save = SaveFile {
        day_book: DayBook::default(),
        ..sim.save()
    };
    write_save(&log_path.with_extension("ron"), &save)?;
    let pack_line = refresh_staged_header(log_path, log, sim)?;
    Ok(format!(
        "{pack_line}home rerecorded save {}: tick {}, hash {:016x}\n",
        file_stem(log_path),
        sim.tick(),
        sim.state_hash()
    ))
}

/// Rewrites a staged log whose header names other data or another pack than `sim` ran on, its
/// commands unchanged. Returns the line that tells a pack change, empty when there is none.
fn refresh_staged_header(path: &Path, log: &HomeLog, sim: &HomeSim) -> Result<String, String> {
    let refreshed = HomeLog {
        data_hash: sim.data().hash(),
        pack_hash: sim.pack().map(|pack| pack.pack.content_hash.clone()),
        ..log.clone()
    };
    if refreshed == *log {
        return Ok(String::new());
    }
    write_save_text(path, &refreshed.to_text())?;
    if refreshed.pack_hash == log.pack_hash {
        return Ok(String::new());
    }
    Ok(format!(
        "home rerecorded save {}: pack {} -> {}\n",
        file_stem(path),
        pack_name(log),
        pack_name(&refreshed)
    ))
}

/// The pack in the log's header, as the header spells it.
fn pack_name(log: &HomeLog) -> &str {
    log.pack_hash.as_deref().unwrap_or("none")
}

/// The stage's tick when the log has one, else the first block up to the Close prompt, which the
/// dawn step of the day after the month opens (M14).
fn staged_stop(stage: Option<&Stage>, data: &HomeData) -> StagedStop {
    match stage {
        Some(stage) => StagedStop::AtTick(stage.until_tick),
        None => StagedStop::AtBlock {
            limit: dawn_of(data.clock.month_days + 1) + 1,
        },
    }
}

/// The stage file at `path`; `None` when there is none. Refuses a Hearth no home can stand at.
fn read_stage(path: &Path, clamp: &ClampRules) -> Result<Option<Stage>, HomeDataError> {
    let error = |field: &str, message: String| HomeDataError {
        file: path.display().to_string(),
        field: field.to_owned(),
        message,
    };
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(error("(read)", e.to_string())),
    };
    let stage: Stage = ron::from_str(&text).map_err(|e| error("(parse)", e.to_string()))?;
    match stage.hearth {
        Some(hearth) if clamp.limit(hearth) != hearth => Err(error(
            "hearth",
            format!("{hearth} is outside {} to {}", clamp.min, clamp.max),
        )),
        _ => Ok(Some(stage)),
    }
}

/// The share of seeds on which the line's tag must supply a lead (V3 L6092 test 3).
const MIN_SUPPLIED_PERCENT: u64 = 95;

/// Why `draws` could not run; each exits 2.
#[derive(Clone, PartialEq, Eq, Debug)]
enum DrawsError {
    /// The arguments do not match the usage.
    Usage(String),
    /// The built-in home data could not be read.
    Data(HomeDataError),
    /// The pack could not be loaded.
    Pack(PackLoadError),
}

impl fmt::Display for DrawsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage(message) => write!(f, "draws: {message}\n{USAGE}"),
            Self::Data(error) => write!(f, "draws: {error}"),
            Self::Pack(error) => write!(f, "draws: {error}"),
        }
    }
}

/// The parsed `draws` arguments; `pack_dir: None` draws from the built-in slice.
#[derive(Clone, PartialEq, Eq, Debug)]
struct DrawsArgs<'a> {
    tag: &'a str,
    seeds: RangeInclusive<u64>,
    pack_dir: Option<&'a Path>,
}

fn parse_draws(args: &[String]) -> Result<DrawsArgs<'_>, DrawsError> {
    let opts = options(args, &["--tag", "--seeds", "--pack"]).map_err(DrawsError::Usage)?;
    let required = |flag: &str| {
        opts.get(flag)
            .copied()
            .ok_or_else(|| DrawsError::Usage(format!("missing {flag}")))
    };
    Ok(DrawsArgs {
        tag: required("--tag")?,
        seeds: parse_seeds(required("--seeds")?)?,
        pack_dir: opts.get("--pack").copied().map(Path::new),
    })
}

/// `A..B`, both ends drawn; the number of seeds must fit the `u32` that `DrawStats` counts in.
fn parse_seeds(value: &str) -> Result<RangeInclusive<u64>, DrawsError> {
    value
        .split_once("..")
        .and_then(|(first, last)| Some((first.parse().ok()?, last.parse().ok()?)))
        .filter(|&(first, last): &(u64, u64)| first <= last && last - first < u64::from(u32::MAX))
        .map(|(first, last)| first..=last)
        .ok_or_else(|| DrawsError::Usage(format!("invalid seeds: {value}")))
}

fn check_line_tag(data: &HomeData, tag: &str) -> Result<(), DrawsError> {
    let tags = &data.jobs.question.tags;
    if tags.iter().any(|known| known == tag) {
        return Ok(());
    }
    Err(DrawsError::Usage(format!(
        "unknown tag: {tag}, expected one of {}",
        tags.join(", ")
    )))
}

fn run_draws(args: &[String]) -> Result<(i32, String), DrawsError> {
    let request = parse_draws(args)?;
    let data = HomeData::builtin().map_err(DrawsError::Data)?;
    check_line_tag(&data, request.tag)?;
    let pack = load_slice(request.pack_dir).map_err(DrawsError::Pack)?;
    Ok(draws_text(&pack, &data, request.tag, request.seeds))
}

fn draws(args: &[String]) -> Result<String, RunError> {
    match run_draws(args).map_err(|e| RunError::Input(e.to_string()))? {
        (0, stdout) => Ok(stdout),
        (_, stdout) => Err(RunError::CheckFailed { stdout }),
    }
}

/// What `draws` prints, and its exit code: 0 when every candidate leads on some seed and the tag
/// supplies a lead on enough of them, else 1.
fn draws_text(
    pack: &SlicePack,
    data: &HomeData,
    tag: &str,
    seeds: RangeInclusive<u64>,
) -> (i32, String) {
    let question = &data.jobs.question;
    let pool = pack.pool();
    let mut out = format!("draws tag={tag} seeds={}..{}", seeds.start(), seeds.end());
    let stats = draw_stats(
        &pool,
        question.field,
        question.tier,
        tag,
        seeds,
        &question.draw_weights,
    );
    writeln!(out, " runs={} pack={}", stats.runs, pack.pack.content_hash).unwrap();
    let counts = lead_counts(&pool, question, &stats);
    for (id, count) in &counts {
        writeln!(out, "lead {id} {count}").unwrap();
    }
    writeln!(out, "supplied {} of {}", stats.supplied, stats.runs).unwrap();
    match draws_failure(&counts, &stats) {
        None => (0, out + "draws ok\n"),
        Some(reason) => (1, out + &format!("draws check failed: {reason}\n")),
    }
}

/// Every pool card the question can draw, by id, with the seeds it led on: zeros included.
fn lead_counts<'a>(
    pool: &[&'a Card],
    question: &QuestionRules,
    stats: &DrawStats,
) -> BTreeMap<&'a str, u32> {
    pool.iter()
        .filter(|card| {
            card.game
                .as_ref()
                .is_some_and(|game| game.field == question.field && game.tier == question.tier)
        })
        .map(|card| {
            let count = stats.leads.get(&card.id).copied().unwrap_or(0);
            (card.id.as_str(), count)
        })
        .collect()
}

/// The first part of test 3 that the counts fail, if any.
fn draws_failure(counts: &BTreeMap<&str, u32>, stats: &DrawStats) -> Option<String> {
    if counts.is_empty() {
        return Some("no candidates".to_owned());
    }
    let never_led: Vec<_> = counts
        .iter()
        .filter(|&(_, &count)| count == 0)
        .map(|(&id, _)| id)
        .collect();
    if !never_led.is_empty() {
        return Some(format!("never led: {}", never_led.join(", ")));
    }
    let enough = u64::from(stats.supplied) * 100 >= MIN_SUPPLIED_PERCENT * u64::from(stats.runs);
    (!enough).then(|| format!("the tag supplied a lead on under {MIN_SUPPLIED_PERCENT}% of seeds"))
}

/// Why `test-pack` could not write its folder; each exits 2.
#[derive(Clone, PartialEq, Eq, Debug)]
enum TestPackError {
    /// The arguments do not match the usage.
    Usage(String),
    /// The folder already holds files, which are never overwritten.
    NotEmpty(PathBuf),
    /// The folder could not be read or written.
    File(String),
}

impl fmt::Display for TestPackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage(message) => write!(f, "test-pack: {message}\n{USAGE}"),
            Self::NotEmpty(dir) => write!(f, "test-pack: {}: not empty", dir.display()),
            Self::File(message) => write!(f, "test-pack: {message}"),
        }
    }
}

/// Writes `af_cards`' `test_pack()` as a folder that `--pack DIR` loads (M15 N6).
fn run_test_pack(args: &[String]) -> Result<String, TestPackError> {
    let opts = options(args, &["--out"]).map_err(TestPackError::Usage)?;
    let dir = opts
        .get("--out")
        .copied()
        .map(Path::new)
        .ok_or_else(|| TestPackError::Usage("missing --out".to_owned()))?;
    require_no_files(dir)?;
    let pack = test_pack();
    write_pack(dir, &pack).map_err(TestPackError::File)?;
    Ok(format!(
        "test-pack: wrote {} cards to {} pack={}\n",
        pack.cards.len(),
        dir.display(),
        pack.pack.content_hash
    ))
}

/// A missing or an empty folder passes.
fn require_no_files(dir: &Path) -> Result<(), TestPackError> {
    match fs::read_dir(dir) {
        Ok(mut entries) => match entries.next() {
            None => Ok(()),
            Some(_) => Err(TestPackError::NotEmpty(dir.to_owned())),
        },
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(TestPackError::File(format!("{}: {error}", dir.display()))),
    }
}

/// Writes `pack` into `dir` as the two files `load_pack_dir` reads, creating the folder first.
fn write_pack(dir: &Path, pack: &SlicePack) -> Result<(), String> {
    let manifest = ron::to_string(&pack.pack).expect("a serializable pack manifest");
    write_save_text(&dir.join("pack.ron"), &manifest)?;
    write_save_text(&dir.join("cards.ron"), &write_cards(&pack.cards))
}

#[cfg(test)]
mod tests {
    use super::*;
    use af_cards::use_row::Area;
    use af_home::testkit;
    use af_sim::{ids::Faction, outcome::EndReason};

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
            None,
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
            None,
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
        assert_eq!(lines.len(), 2, "{out}");
        assert!(lines[0].starts_with("home run: tick 720, day 4, "), "{out}");
        assert_eq!(lines[1], "summary: month not closed", "{out}");
    }
    /// A carried Science Say and nothing built, held at the Close prompt of day 46, with the
    /// log that played it.
    fn at_the_close() -> (HomeSim, HomeLog) {
        let mut sim = testkit::home();
        let mut log = empty_log();
        testkit::to_gate_logged(&mut sim, Area::Science, &mut log);
        let carried = HomeAction::RecordWeighing(testkit::carried(Faction::Tidewardens));
        testkit::act_logged(&mut sim, &mut log, carried);
        testkit::act_logged(&mut sim, &mut log, HomeAction::Dismiss(Prompt::Say));
        testkit::run_to_close_logged(&mut sim, &mut log);
        (sim, log)
    }
    /// `at_the_close`, with "Close the Month" pressed at the held tick.
    fn closed_month() -> (HomeSim, HomeLog) {
        let (mut sim, mut log) = at_the_close();
        testkit::act_logged(&mut sim, &mut log, HomeAction::CloseMonth);
        (sim, log)
    }
    #[test]
    fn the_summary_follows_the_run_line_once_the_month_is_closed() {
        let (closed, log) = closed_month();
        let file = ScratchFile::new("closed-month.log", &log.to_text());
        let out = cli(&["--log", file.path(), "--until-day", "46"]).unwrap();
        let lines: Vec<_> = out.lines().collect();
        let run_line = format!(
            "home run: tick {}, day 46, Dawn, hash {:016x}",
            closed.tick(),
            closed.state_hash()
        );
        assert_eq!(lines[0], run_line, "{out}");
        let expected: Vec<_> = summary_lines(&closed.summary().unwrap())
            .iter()
            .map(|line| format!("summary: {line}"))
            .collect();
        assert_eq!(lines[1..], expected, "{out}");
    }

    /// An empty folder in the temp directory, removed with its contents when dropped.
    struct ScratchDir(PathBuf);
    impl ScratchDir {
        fn new(name: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("af-headless-{}-{name}", std::process::id()));
            if path.exists() {
                fs::remove_dir_all(&path).unwrap();
            }
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
        fn path(&self) -> &str {
            self.0.to_str().unwrap()
        }
        fn join(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
    }
    impl Drop for ScratchDir {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    fn empty_log() -> HomeLog {
        let sim = testkit::home();
        HomeLog::new(sim.data().hash(), None, sim.setup().clone())
    }
    /// A log whose only command dismisses the Start card at `tick`; the card holds the clock at
    /// tick 1, where the first step opens it.
    fn start_card_dismissed_at(tick: HomeTick) -> HomeLog {
        let mut log = empty_log();
        log.push(HomeCommand {
            tick,
            action: HomeAction::Dismiss(Prompt::StartCard),
        });
        log
    }
    /// A home at the gate with Planet filed, and the log that played it.
    fn planet_at_the_gate() -> (HomeSim, HomeLog) {
        let mut sim = testkit::home();
        let mut log = empty_log();
        testkit::to_gate_logged(&mut sim, Area::Planet, &mut log);
        (sim, log)
    }
    fn repo_save(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../data/home/saves")
            .join(name)
    }
    /// The save at `path`, loaded on the pack it was made with.
    fn loaded(path: &Path, pack: Option<SlicePack>) -> HomeSim {
        HomeSim::from_save(builtin(), af_home::save::read_save(path).unwrap(), pack).unwrap()
    }
    /// The pack the staged saves are made with.
    fn installed() -> Option<SlicePack> {
        Some(builtin_slice().unwrap())
    }
    fn installed_hash() -> String {
        builtin_slice().unwrap().pack.content_hash
    }
    /// Copies the staged log `name` into `dir` with the header `pack=<pack_hash>`, whatever the
    /// committed one names. Returns the copy's path and log.
    fn staged_log_on(
        pack_hash: Option<String>,
        dir: &ScratchDir,
        name: &str,
    ) -> (PathBuf, HomeLog) {
        let text = fs::read_to_string(repo_save(&format!("{name}.log"))).unwrap();
        let mut log = HomeLog::from_text(&text).unwrap();
        log.pack_hash = pack_hash;
        let path = dir.join(&format!("{name}.log"));
        fs::write(&path, log.to_text()).unwrap();
        (path, log)
    }
    /// A log that runs on from tick 1, recorded on the pack `pack_hash`.
    fn running_log_on(pack_hash: &str) -> HomeLog {
        let mut log = start_card_dismissed_at(1);
        log.pack_hash = Some(pack_hash.to_owned());
        log
    }
    /// The file at `copy` holds the bytes of the one at `source`, for each extension in `exts`.
    fn assert_same_bytes(copy: &Path, source: &Path, exts: &[&str]) {
        for ext in exts {
            assert_eq!(
                fs::read(copy.with_extension(ext)).unwrap(),
                fs::read(source.with_extension(ext)).unwrap(),
                "{ext}"
            );
        }
    }
    fn rerecord_into(fixtures: &ScratchDir, saves: &ScratchDir) -> Result<String, RunError> {
        let all = [
            "--all",
            "--fixtures",
            fixtures.path(),
            "--saves",
            saves.path(),
        ];
        run_home("home-rerecord", &args(&all))
    }

    #[test]
    fn staged_sim_stops_at_the_first_blocked_tick_with_no_command_left() {
        let (gate, log) = planet_at_the_gate();
        let limit = dawn_of(46);
        let sim = staged_sim(builtin(), None, &log, StagedStop::AtBlock { limit }).unwrap();
        assert_eq!(sim.tick(), 3_600);
        assert_eq!(sim.ledger().prompts, [Prompt::AwaitResult]);
        assert_eq!(sim.state_hash(), gate.state_hash());
    }
    #[test]
    fn a_log_with_no_stage_file_is_staged_at_the_close_prompt_of_day_46() {
        // free_use_d46 (M14 Task 8): the dawn step of day 46 opens the Close prompt at 10,800,
        // so the clock is held at 10,801.
        let (held, log) = at_the_close();
        let no_file = Path::new("unstaged/at-the-close.stage.ron");
        let stage = read_stage(no_file, &builtin().clamp).unwrap();
        assert_eq!(stage, None);
        let stop = staged_stop(stage.as_ref(), &builtin());
        let sim = staged_sim(builtin(), None, &log, stop).unwrap();
        assert_eq!(sim.tick(), dawn_of(46) + 1);
        assert!(sim.ledger().prompts.contains(&Prompt::Close));
        assert_eq!(sim.state_hash(), held.state_hash());
    }
    #[test]
    fn staged_sim_stops_at_a_stage_tick() {
        let log = testkit::staged_log(testkit::Staged::ShelfDayEight).unwrap();
        let sim = staged_sim(builtin(), None, &log, StagedStop::AtTick(1_800)).unwrap();
        let staged = testkit::staged(testkit::Staged::ShelfDayEight);
        assert_eq!((sim.tick(), sim.state_hash()), (1_800, staged.state_hash()));
    }
    #[test]
    fn staged_sim_refuses_a_log_that_never_blocks() {
        let limit = dawn_of(3);
        let log = start_card_dismissed_at(1);
        let reason = staged_sim(builtin(), None, &log, StagedStop::AtBlock { limit })
            .err()
            .expect("the log never blocks")
            .to_string();
        assert!(
            reason.contains("does not stop at a blocked tick before tick 480"),
            "{reason}"
        );
    }
    #[test]
    fn staged_sim_does_not_wait_at_a_held_tick_for_a_later_command() {
        let limit = dawn_of(46);
        let log = start_card_dismissed_at(50);
        let reason = staged_sim(builtin(), None, &log, StagedStop::AtBlock { limit })
            .err()
            .expect("the Start card holds the clock")
            .to_string();
        assert_eq!(
            reason,
            "is blocked at tick 1 with its next command at tick 50"
        );
    }
    #[test]
    fn staged_sim_refuses_a_block_before_the_stop_tick() {
        let log = start_card_dismissed_at(50);
        let reason = staged_sim(builtin(), None, &log, StagedStop::AtTick(1_800))
            .err()
            .expect("the Start card holds the clock")
            .to_string();
        assert_eq!(reason, "is blocked at tick 1 before its stop tick 1800");
    }
    #[test]
    fn rerecord_writes_a_staged_save_from_its_log() {
        let fixtures = ScratchDir::new("write-fixtures");
        let saves = ScratchDir::new("write-saves");
        let stage = "board_day8.stage.ron";
        fs::copy(repo_save(stage), saves.join(stage)).unwrap();
        staged_log_on(Some(installed_hash()), &saves, "board_day8");
        let (say_log_path, mut say_log) =
            staged_log_on(Some(installed_hash()), &saves, "say_people_win");
        say_log.data_hash = 0;
        fs::write(&say_log_path, say_log.to_text()).unwrap();

        let out = rerecord_into(&fixtures, &saves).unwrap();
        let say = loaded(&saves.join("say_people_win.ron"), installed());
        say_log.data_hash = say.data().hash();
        assert_eq!(fs::read_to_string(say_log_path).unwrap(), say_log.to_text());
        assert_eq!(say.tick(), 3_601);
        assert!(say.ledger().prompts.contains(&Prompt::Say));
        let board = loaded(&saves.join("board_day8.ron"), installed());
        assert_eq!(board.tick(), 1_800);
        // The pack moves the stamp alone: the rest of the ledger is the pack=none home's.
        let mut ledger = board.ledger().clone();
        assert_eq!(ledger.pack.take(), installed().map(|pack| pack.stamp()));
        let staged = testkit::staged(testkit::Staged::ShelfDayEight);
        assert_eq!(&ledger, staged.ledger());
        assert_eq!(
            out,
            format!(
                "home rerecorded save board_day8: tick 1800, hash {:016x}\n\
                 home rerecorded save say_people_win: tick 3601, hash {:016x}\n",
                board.state_hash(),
                say.state_hash()
            )
        );
    }
    /// Writes `stage` and the log of a Planet Month into `dir`, and returns the home of that Month
    /// on the evening of day 20, at tick 4,760.
    fn staged_evening(dir: &ScratchDir, stage: &str) -> HomeSim {
        let (mut sim, mut log) = planet_at_the_gate();
        let carried = HomeAction::RecordWeighing(testkit::carried(Faction::Tidewardens));
        testkit::act_logged(&mut sim, &mut log, carried);
        testkit::act_logged(&mut sim, &mut log, HomeAction::Dismiss(Prompt::Say));
        testkit::run_quietly_to_tick_logged(&mut sim, &mut log, 4_760);
        fs::write(dir.join("evening.log"), log.to_text()).unwrap();
        fs::write(dir.join("evening.stage.ron"), stage).unwrap();
        sim
    }
    #[test]
    fn rerecord_applies_a_stage_file() {
        let fixtures = ScratchDir::new("stage-fixtures");
        let saves = ScratchDir::new("stage-saves");
        let played = staged_evening(&saves, "Stage(until_tick: 4760, hearth: Some(50))");
        assert_ne!(played.ledger().measures.hearth, 50);
        let out = rerecord_into(&fixtures, &saves).unwrap();
        let staged = loaded(&saves.join("evening.ron"), installed());
        assert_eq!(staged.tick(), 4_760);
        // Hearth and the pack's stamp are all that differs from the home as played.
        let mut expected = played.ledger().clone();
        expected.measures.hearth = 50;
        expected.pack = installed().map(|pack| pack.stamp());
        assert_eq!(staged.ledger(), &expected);
        let saved = format!(
            "home rerecorded save evening: tick 4760, hash {:016x}\n",
            staged.state_hash()
        );
        assert!(out.ends_with(&saved), "{out}");
    }
    #[test]
    fn rerecord_refuses_a_broken_stage_file_naming_the_file_and_the_key() {
        for (name, stage, key) in [
            (
                "above",
                "Stage(until_tick: 4760, hearth: Some(101))",
                "hearth: 101 is",
            ),
            (
                "below",
                "Stage(until_tick: 4760, hearth: Some(-1))",
                "hearth: -1 is",
            ),
            (
                "unknown",
                "Stage(until_tick: 4760, guard: Some(50))",
                "guard",
            ),
        ] {
            let fixtures = ScratchDir::new(&format!("{name}-stage-fixtures"));
            let saves = ScratchDir::new(&format!("{name}-stage-saves"));
            staged_evening(&saves, stage);
            let message = input_error(rerecord_into(&fixtures, &saves));
            assert!(
                message.contains("evening.stage.ron") && message.contains(key),
                "{message}"
            );
            assert!(!saves.join("evening.ron").exists());
        }
    }
    #[test]
    fn rerecord_skips_a_log_it_cannot_stage() {
        let fixtures = ScratchDir::new("skip-fixtures");
        let saves = ScratchDir::new("skip-saves");
        let log_path = saves.join("bad.log");
        let mut log = start_card_dismissed_at(50);
        log.data_hash = 0;
        let original = log.to_text();
        fs::write(&log_path, &original).unwrap();
        let out = rerecord_into(&fixtures, &saves).unwrap();
        assert_eq!(
            out,
            "home rerecord: bad.log is blocked at tick 1 with its next command at tick 50; no save written\n"
        );
        assert!(!saves.join("bad.ron").exists());
        assert_eq!(fs::read_to_string(log_path).unwrap(), original);
    }
    #[test]
    fn home_rerecord_puts_staged_saves_on_the_installed_pack() {
        let fixtures = ScratchDir::new("pack-fixtures");
        let saves = ScratchDir::new("pack-saves");
        let (path, mut log) = staged_log_on(None, &saves, "say_people_win");
        let out = rerecord_into(&fixtures, &saves).unwrap();
        let hash = installed_hash();
        assert!(
            out.starts_with(&format!(
                "home rerecorded save say_people_win: pack none -> {hash}\n"
            )),
            "{out}"
        );
        log.pack_hash = Some(hash);
        assert_eq!(fs::read_to_string(&path).unwrap(), log.to_text());
        let say = loaded(&path.with_extension("ron"), installed());
        assert_eq!(say.tick(), 3_601);
        let again = rerecord_into(&fixtures, &saves).unwrap();
        assert!(!again.contains(": pack "), "{again}");
    }
    #[test]
    fn home_rerecord_keeps_a_staged_save_on_the_test_pack_its_header_names() {
        let fixtures = ScratchDir::new("staged-test-pack-fixtures");
        let saves = ScratchDir::new("staged-test-pack-saves");
        let test_pack_hash = test_pack().pack.content_hash;
        let (path, log) = staged_log_on(Some(test_pack_hash), &saves, "say_people_win");
        let out = rerecord_into(&fixtures, &saves).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), log.to_text());
        let say = loaded(&path.with_extension("ron"), Some(test_pack()));
        assert_eq!(
            out,
            format!(
                "home rerecorded save say_people_win: tick 3601, hash {:016x}\n",
                say.state_hash()
            )
        );
    }
    #[test]
    fn home_rerecord_reproduces_the_committed_test_pack_save() {
        let saves = ScratchDir::new("committed-test-pack-saves");
        let source = repo_save("say_people_win_test_pack.log");
        let copy = saves.join("say_people_win_test_pack.log");
        fs::copy(&source, &copy).unwrap();
        rerecord_saves(&saves.0).unwrap();
        assert_same_bytes(&copy, &source, &["log", "ron"]);
    }
    fn repo_folder(path: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(path)
    }
    fn copy_folder(from: &Path, to: &ScratchDir) {
        for entry in fs::read_dir(from).unwrap() {
            let path = entry.unwrap().path();
            fs::copy(&path, to.0.join(path.file_name().unwrap())).unwrap();
        }
    }
    fn assert_same_folder(copy: &ScratchDir, source: &Path) {
        let mut files = 0;
        for entry in fs::read_dir(source).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap();
            assert!(
                fs::read(copy.0.join(name)).unwrap() == fs::read(&path).unwrap(),
                "{} differs",
                name.display()
            );
            files += 1;
        }
        assert_eq!(fs::read_dir(&copy.0).unwrap().count(), files);
    }
    #[test]
    fn home_rerecord_gives_every_committed_fixture_and_staged_save_byte_for_byte() {
        let (fixtures, saves) = (
            ScratchDir::new("all-fixtures"),
            ScratchDir::new("all-saves"),
        );
        let (recorded, staged) = (repo_folder(FIXTURES), repo_folder(SAVES));
        copy_folder(&recorded, &fixtures);
        copy_folder(&staged, &saves);
        rerecord_into(&fixtures, &saves).unwrap();
        assert_same_folder(&fixtures, &recorded);
        assert_same_folder(&saves, &staged);
    }
    #[test]
    fn a_staged_save_holds_no_day_book() {
        let saves = ScratchDir::new("no-day-book");
        staged_log_on(Some(installed_hash()), &saves, "say_people_win");
        rerecord_saves(&saves.0).unwrap();
        let path = saves.join("say_people_win.ron");
        assert!(af_home::save::read_save(&path).unwrap().day_book.is_empty());
        // The one a player's home writes does.
        let played = loaded(&path, installed());
        assert!(!played.save().day_book.is_empty());
    }
    #[test]
    fn home_rerecord_stops_at_a_staged_command_the_home_refuses() {
        let fixtures = ScratchDir::new("refused-fixtures");
        let saves = ScratchDir::new("refused-saves");
        let log_path = saves.join("bad.log");
        let mut log = empty_log();
        log.push(HomeCommand {
            tick: 1,
            action: HomeAction::Dismiss(Prompt::Say),
        });
        fs::write(&log_path, log.to_text()).unwrap();
        assert_eq!(
            input_error(rerecord_into(&fixtures, &saves)),
            "home-rerecord: bad.log: command at tick 1 refused: Blocked"
        );
        assert!(!saves.join("bad.ron").exists());
        assert_eq!(fs::read_to_string(log_path).unwrap(), log.to_text());
    }
    #[test]
    fn home_rerecord_keeps_pack_none_fixtures_on_no_pack() {
        let fixtures = ScratchDir::new("none-fixtures");
        let saves = ScratchDir::new("none-saves");
        let source = fixture_path("long_count_day10");
        let copy = fixtures.join("long_count_day10.log");
        for ext in ["log", "hashes"] {
            fs::copy(source.with_extension(ext), copy.with_extension(ext)).unwrap();
        }
        rerecord_into(&fixtures, &saves).unwrap();
        assert_same_bytes(&copy, &source, &["log", "hashes"]);
    }
    #[test]
    fn home_rerecord_stops_at_a_fixture_from_another_pack() {
        let fixtures = ScratchDir::new("other-fixtures");
        let saves = ScratchDir::new("other-saves");
        let path = fixtures.join("other.log");
        fs::write(&path, running_log_on("sha256:00").to_text()).unwrap();
        let hashes = fs::read(fixture_path("home_clock_days").with_extension("hashes")).unwrap();
        fs::write(path.with_extension("hashes"), &hashes).unwrap();
        let message = input_error(rerecord_into(&fixtures, &saves));
        assert!(
            message.starts_with(&format!("home-rerecord: {}: ", path.display()))
                && message.contains("sha256:00"),
            "{message}"
        );
        assert_eq!(fs::read(path.with_extension("hashes")).unwrap(), hashes);
    }
    #[test]
    fn a_log_recorded_on_the_test_pack_rerecords_and_replays_with_no_pack_given() {
        let pack = test_pack();
        let dir = ScratchDir::new("test-pack-log");
        let path = dir.join("on_test_pack.log");
        let hashes = path.with_extension("hashes");
        let log = running_log_on(&pack.pack.content_hash);
        fs::write(&path, log.to_text()).unwrap();
        let (log_arg, hashes_arg) = (path.to_str().unwrap(), hashes.to_str().unwrap());

        let until = dawn_of(2);
        let rerecord = [log_arg, "--until", &until.to_string()];
        run_home("home-rerecord", &args(&rerecord)).unwrap();
        let on_the_test_pack = run_log(builtin(), Some(pack), &log, until);
        assert_eq!(
            fs::read_to_string(&hashes).unwrap(),
            home_hashes_text(&on_the_test_pack)
        );

        let replay = [log_arg, "--hashes", hashes_arg];
        let out = run_home("home-replay", &args(&replay)).unwrap();
        assert!(out.starts_with("home replay ok: "), "{out}");
    }
    #[test]
    fn home_replay_of_a_pack_none_fixture_still_passes() {
        let log = fixture_path("long_count_day10");
        let hashes = log.with_extension("hashes");
        let run = [log.to_str().unwrap(), "--hashes", hashes.to_str().unwrap()];
        let out = run_home("home-replay", &args(&run)).unwrap();
        assert!(out.starts_with("home replay ok: "), "{out}");
    }
    #[test]
    fn home_replay_refuses_a_log_from_another_pack() {
        let log = ScratchFile::new("other-pack.log", &running_log_on("sha256:00").to_text());
        let message = input_error(run_home("home-replay", &args(&[log.path()])));
        assert_eq!(
            message,
            format!(
                "home-replay: {}: the log was recorded on pack sha256:00, the installed pack is {}",
                log.path(),
                installed_hash()
            )
        );
    }
    #[test]
    fn home_run_and_home_replay_read_the_pack_given() {
        let pack = test_pack();
        let dir = ScratchDir::new("run-pack");
        write_pack(&dir.0, &pack).unwrap();
        let recorded = &pack.pack.content_hash;
        let log = ScratchFile::new("test-pack.log", &running_log_on(recorded).to_text());
        let on_the_pack = ["--pack", dir.path()];
        let run = ["--log", log.path(), "--until-day", "2"];
        cli(&[&run[..], &on_the_pack].concat()).unwrap();
        let replay = [&[log.path()][..], &on_the_pack].concat();
        run_home("home-replay", &args(&replay)).unwrap();

        let message = input_error(cli(&run));
        assert!(
            message.starts_with(&format!("home-run: {}: ", log.path()))
                && message.contains(recorded.as_str())
                && message.contains(&installed_hash()),
            "{message}"
        );
    }
    #[test]
    fn a_pack_given_for_a_pack_none_log_is_a_usage_error() {
        let dir = ScratchDir::new("pack-for-none");
        write_pack(&dir.0, &test_pack()).unwrap();
        let path = fixture_path("home_clock_days");
        let log = path.to_str().unwrap();
        let refused = format!("{log}: the log was recorded with no pack");
        let run = ["--log", log, "--pack", dir.path()];
        assert_eq!(input_error(cli(&run)), format!("home-run: {refused}"));
        let replay = [log, "--pack", dir.path()];
        assert_eq!(
            input_error(run_home("home-replay", &args(&replay))),
            format!("home-replay: {refused}")
        );
    }
    #[test]
    fn a_pack_that_does_not_load_counts_as_none_installed() {
        let dir = ScratchDir::new("run-no-pack");
        let log = ScratchFile::new("no-pack.log", &running_log_on("sha256:00").to_text());
        let message = input_error(cli(&["--log", log.path(), "--pack", dir.path()]));
        assert!(message.ends_with("the installed pack is none"), "{message}");
    }
    #[test]
    fn home_run_save_to_writes_a_loadable_save() {
        let dir = ScratchDir::new("save-to-draw");
        let path = dir.join("d.ron");
        let log = fixture_path("say_draw");
        let run = [
            "--log",
            log.to_str().unwrap(),
            "--until-day",
            "18",
            "--save-to",
            path.to_str().unwrap(),
        ];
        let out = cli(&run).unwrap();
        let sim = loaded(&path, None);
        let saved = format!(
            "home-run: saved {} hash {:016x}",
            path.display(),
            sim.state_hash()
        );
        assert_eq!(out.lines().last(), Some(saved.as_str()));
        let m = &sim.ledger().measures;
        assert_eq!((m.hearth, m.guard), (54, 62));
    }
    #[test]
    fn home_run_save_to_saves_where_the_run_stopped() {
        let dir = ScratchDir::new("save-to-days");
        let path = dir.join("days.ron");
        let log = fixture_path("home_clock_days");
        let run = [
            "--log",
            log.to_str().unwrap(),
            "--until-day",
            "3",
            "--save-to",
            path.to_str().unwrap(),
        ];
        let out = cli(&run).unwrap();
        let sim = loaded(&path, None);
        assert_eq!(sim.tick(), 720);
        let saved = format!(
            "home-run: saved {} hash {:016x}",
            path.display(),
            sim.state_hash()
        );
        assert_eq!(out.lines().last(), Some(saved.as_str()));
    }
    #[test]
    fn home_run_save_to_an_unwritable_path_exits_2_naming_it() {
        let blocker = ScratchFile::new("not-a-folder", "");
        let path = format!("{}/d.ron", blocker.path());
        let log = fixture_path("home_clock_days");
        let run = [
            "--log",
            log.to_str().unwrap(),
            "--until-day",
            "3",
            "--save-to",
            path.as_str(),
        ];
        let message = input_error(cli(&run));
        assert!(message.contains(&path), "{message}");
    }
    #[test]
    fn home_run_measures_runs_to_the_close_unless_a_day_is_given() {
        let last_day = |flags: &[&str]| {
            let flags = args(&[&["--log", "x.log"], flags].concat());
            parse_home_run(&flags).unwrap().last_day(45)
        };
        assert_eq!(last_day(&[]), 45);
        assert_eq!(last_day(&["--measures", "m.csv"]), 46);
        assert_eq!(last_day(&["--measures", "m.csv", "--until-day", "3"]), 3);
    }
    #[test]
    fn home_run_measures_to_an_unwritable_path_exits_2_naming_it() {
        let (_, log) = closed_month();
        let log = ScratchFile::new("measured-month.log", &log.to_text());
        let dir = ScratchDir::new("measures-missing-folder");
        let path = dir.join("missing/m.csv");
        let run = ["--log", log.path(), "--measures", path.to_str().unwrap()];
        let message = input_error(cli(&run));
        assert!(
            message.starts_with(&format!("{}: ", path.display())),
            "{message}"
        );
    }

    fn draws_cli(values: &[&str]) -> Result<String, RunError> {
        run_home("draws", &args(values))
    }
    /// `test_pack()` with only the cards `ids` names.
    fn test_pack_of(ids: &[&str]) -> SlicePack {
        let mut pack = test_pack();
        pack.cards.retain(|card| ids.contains(&card.id.as_str()));
        pack
    }
    #[test]
    fn draws_prints_the_counts_and_passes_on_the_test_pack() {
        let (code, out) = draws_text(&test_pack(), &builtin(), "weather", 0..=999);
        assert_eq!(code, 0, "{out}");
        assert!(
            out.starts_with("draws tag=weather seeds=0..999 runs=1000 pack=sha256:"),
            "{out}"
        );
        assert!(out.contains("\nlead test:w1 583\n"), "{out}");
        assert!(out.contains("\nsupplied 996 of 1000\n"), "{out}");
        assert!(out.ends_with("draws ok\n"), "{out}");
    }
    #[test]
    fn draws_lists_every_tier_2_card_by_id_with_its_zeros() {
        let (_, out) = draws_text(&test_pack(), &builtin(), "weather", 1..=1);
        let leads: Vec<_> = out
            .lines()
            .filter(|line| line.starts_with("lead "))
            .collect();
        // Seed 1 leads with test:w2 and test:c1 (af_cards' draw tests).
        assert_eq!(
            leads,
            [
                "lead test:c1 1",
                "lead test:c2 0",
                "lead test:g1 0",
                "lead test:g2 0",
                "lead test:w1 0",
                "lead test:w2 1",
            ]
        );
    }
    #[test]
    fn draws_fails_when_a_card_never_leads() {
        let (code, out) = draws_text(&test_pack(), &builtin(), "weather", 1..=1);
        assert_eq!(code, 1, "{out}");
        assert!(
            out.ends_with("draws check failed: never led: test:c2, test:g1, test:g2, test:w1\n"),
            "{out}"
        );
    }
    #[test]
    fn draws_fails_when_the_tag_supplies_too_few_leads() {
        let pack = test_pack_of(&["test:c1", "test:g1"]);
        let (code, out) = draws_text(&pack, &builtin(), "weather", 0..=9);
        assert_eq!(code, 1, "{out}");
        assert!(
            out.ends_with(
                "\nsupplied 0 of 10\ndraws check failed: the tag supplied a lead on under 95% of seeds\n"
            ),
            "{out}"
        );
    }
    #[test]
    fn draws_fails_without_candidates() {
        let (code, out) = draws_text(&test_pack_of(&[]), &builtin(), "weather", 0..=9);
        assert_eq!(code, 1, "{out}");
        assert!(
            out.ends_with("\nsupplied 0 of 10\ndraws check failed: no candidates\n"),
            "{out}"
        );
    }
    #[test]
    fn the_draws_command_prints_the_same_text_for_a_pack_folder_each_time() {
        let pack = test_pack();
        let dir = ScratchDir::new("draws-pack");
        write_pack(&dir.0, &pack).unwrap();
        let run = [
            "--tag",
            "weather",
            "--seeds",
            "0..999",
            "--pack",
            dir.path(),
        ];
        let (_, expected) = draws_text(&pack, &builtin(), "weather", 0..=999);
        assert_eq!(draws_cli(&run).unwrap(), expected);
        assert_eq!(draws_cli(&run).unwrap(), expected);
    }
    #[test]
    fn a_failed_draws_check_exits_1_with_its_printout() {
        // One seed gives two leads at most, so the built-in slice fails whatever it holds.
        let result = draws_cli(&["--tag", "weather", "--seeds", "0..0"]);
        let Err(RunError::CheckFailed { stdout }) = result else {
            panic!("expected a failed check (exit 1), got {result:?}");
        };
        assert!(stdout.contains("\ndraws check failed: "), "{stdout}");
    }
    #[test]
    fn draws_refuses_a_tag_the_question_does_not_offer() {
        let message = input_error(draws_cli(&["--tag", "recovery", "--seeds", "0..9"]));
        assert!(
            message
                .contains("unknown tag: recovery, expected one of weather, climate, giant-planets"),
            "{message}"
        );
    }
    #[test]
    fn draws_refuses_missing_flags_and_bad_seeds() {
        let missing_tag = input_error(draws_cli(&["--seeds", "0..9"]));
        assert!(missing_tag.contains("missing --tag"), "{missing_tag}");
        let missing_seeds = input_error(draws_cli(&["--tag", "weather"]));
        assert!(missing_seeds.contains("missing --seeds"), "{missing_seeds}");
        for seeds in ["9", "9..0", "0..", "a..b", "0..=9", "0..4294967295"] {
            let message = input_error(draws_cli(&["--tag", "weather", "--seeds", seeds]));
            assert!(
                message.contains(&format!("invalid seeds: {seeds}")),
                "{message}"
            );
        }
    }
    #[test]
    fn draws_names_a_pack_folder_it_cannot_load() {
        let dir = ScratchDir::new("draws-no-pack");
        let run = ["--tag", "weather", "--seeds", "0..9", "--pack", dir.path()];
        let message = input_error(draws_cli(&run));
        assert!(message.contains(dir.path()), "{message}");
        assert!(message.contains("pack.ron"), "{message}");
    }
    fn test_pack_cli(values: &[&str]) -> Result<String, RunError> {
        run_home("test-pack", &args(values))
    }
    #[test]
    fn test_pack_writes_a_folder_that_loads_as_the_test_pack() {
        let scratch = ScratchDir::new("test-pack-out");
        let dir = scratch.join("pack"); // missing, so the command creates it
        let out = test_pack_cli(&["--out", dir.to_str().unwrap()]).unwrap();
        let hash = test_pack().pack.content_hash;
        assert_eq!(
            out,
            format!(
                "test-pack: wrote 9 cards to {} pack={hash}\n",
                dir.display()
            )
        );
        let loaded = load_pack_dir(&dir, false).unwrap();
        assert_eq!(loaded.pack.content_hash, hash);
        assert_eq!(loaded, test_pack());
    }
    #[test]
    fn test_pack_refuses_a_folder_that_holds_a_file() {
        let dir = ScratchDir::new("test-pack-full");
        fs::write(dir.join("notes.txt"), "kept").unwrap();
        let message = input_error(test_pack_cli(&["--out", dir.path()]));
        assert_eq!(message, format!("test-pack: {}: not empty", dir.path()));
        assert!(!dir.join("pack.ron").exists());
    }
    #[test]
    fn test_pack_refuses_a_missing_out() {
        let message = input_error(test_pack_cli(&[]));
        assert!(
            message.starts_with("test-pack: missing --out\n"),
            "{message}"
        );
    }
}
