use af_home::{
    testkit,
    time::dawn_of,
    trace::{HOME_LAYOUT_VERSION, HomeLog},
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn fixture(ext: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../af_home/tests/fixtures")
        .join(format!("home_clock_days.{ext}"))
}
fn read(ext: &str) -> String {
    fs::read_to_string(fixture(ext)).unwrap()
}
fn cli(sub: &str) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_af-headless"));
    cmd.arg(sub);
    cmd
}
fn run(log: &Path) -> Command {
    let mut cmd = cli("home-run");
    cmd.arg("--log").arg(log);
    cmd
}
fn check(cmd: &mut Command, code: i32) -> (String, String) {
    let output = cmd.output().unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(
        output.status.code(),
        Some(code),
        "{cmd:?}: {stdout} {stderr}"
    );
    (stdout, stderr)
}
fn replay(hashes: &Path, code: i32) -> (String, String) {
    check(
        cli("home-replay")
            .arg(fixture("log"))
            .arg("--hashes")
            .arg(hashes),
        code,
    )
}
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "af-home-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn write(&self, ext: &str, text: &str) -> PathBuf {
        let path = self.0.join(format!("copy.{ext}"));
        fs::write(&path, text).unwrap();
        path
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}
/// The fixture log cut before its first command, so the start card stays up at tick 1.
fn log_that_never_dismisses_the_start_card() -> String {
    read("log").lines().take(2).collect::<Vec<_>>().join("\n")
}
/// The fixture log played on to the dawn of day 46, with the five events answered quietly.
fn log_of_the_whole_month() -> String {
    let mut log = HomeLog::from_text(&read("log")).unwrap();
    let mut sim = testkit::home();
    testkit::dismiss_start_card(&mut sim);
    testkit::run_quietly_to_tick_logged(&mut sim, &mut log, dawn_of(46));
    log.to_text()
}
fn changed_hashes() -> String {
    let mut text = read("hashes");
    let start = text.find("\n240 ").unwrap() + 5;
    let digit = if text.as_bytes()[start] == b'0' {
        "1"
    } else {
        "0"
    };
    text.replace_range(start..start + 1, digit);
    text
}
fn stale_data_header(text: &str) -> String {
    let mut stale = text.to_owned();
    let start = stale.find("data=").unwrap() + 5;
    stale.replace_range(start..start + 16, "0000000000000000");
    stale
}
/// Checks the `home run: ...` line, the first `home-run` prints, ending in a 16-digit hash.
fn expect_summary(stdout: &str, prefix: &str) {
    let run_line = stdout.lines().next().unwrap_or_default();
    let hash = run_line.strip_prefix(prefix).unwrap();
    assert_eq!(hash.len(), 16);
    assert!(u64::from_str_radix(hash, 16).is_ok());
}
fn repo_file(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(relative)
}
/// The lines `home-run --print summary` prints after its `home run: ...` line.
fn summary_after_run_line(stdout: &str) -> Vec<&str> {
    stdout.lines().skip(1).collect()
}

#[test]
fn home_replay_of_the_committed_fixture_exits_0() {
    let (out, err) = replay(&fixture("hashes"), 0);
    assert!(err.is_empty());
    assert_eq!(
        out.trim_end(),
        format!(
            "home replay ok: 12 lines, last {}",
            read("hashes").lines().last().unwrap()
        )
    );
}
#[test]
fn home_replay_names_the_first_differing_tick() {
    let dir = Scratch::new();
    let (_, err) = replay(&dir.write("hashes", &changed_hashes()), 1);
    assert!(err.contains("mismatch at tick 240"));
}
#[test]
fn home_replay_of_another_layout_exits_1() {
    let dir = Scratch::new();
    let (_, err) = replay(
        &dir.write(
            "hashes",
            &read("hashes").replace(&format!("layout {HOME_LAYOUT_VERSION}"), "layout 0"),
        ),
        1,
    );
    assert!(err.contains("home state layout changed"));
}
#[test]
fn home_run_prints_three_day_began_lines_for_three_days() {
    let (out, _) = check(
        run(&fixture("log")).args(["--until-day", "3", "--print", "events"]),
        0,
    );
    assert_eq!(
        out.lines().collect::<Vec<_>>(),
        [
            "Home 0: DayBegan { day: 1 }",
            "Home 0: PromptOpened(StartCard)",
            "Home 180: Dusk { banked: 900 }",
            "Home 180: BenchDay { bench: BenchId(1), project: ProjectId(1) }",
            "Home 240: DayBegan { day: 2 }",
            "Home 420: Dusk { banked: 900 }",
            "Home 420: BenchDay { bench: BenchId(1), project: ProjectId(1) }",
            "Home 480: DayBegan { day: 3 }",
            "Home 660: Dusk { banked: 900 }",
            "Home 660: BenchDay { bench: BenchId(1), project: ProjectId(1) }"
        ]
    );
}
#[test]
fn home_run_of_a_log_that_never_dismisses_the_start_card_stops_at_tick_1() {
    let dir = Scratch::new();
    let log = dir.write("log", &log_that_never_dismisses_the_start_card());
    let (out, _) = check(&mut run(&log), 0);
    expect_summary(&out, "home run: tick 1, day 1, Dawn, hash ");
}
#[test]
fn home_run_of_a_log_with_other_data_warns_and_runs() {
    let dir = Scratch::new();
    let log = dir.write("log", &stale_data_header(&read("log")));
    let (out, err) = check(run(&log).args(["--until-day", "1", "--print", "hashes"]), 0);
    assert!(err.contains("warning: the home log was recorded with other data"));
    assert_eq!(
        out.lines().collect::<Vec<_>>(),
        read("hashes").lines().skip(1).take(4).collect::<Vec<_>>()
    );
}
#[test]
fn home_run_summary_reads_the_end_of_the_month() {
    let dir = Scratch::new();
    let log = dir.write("log", &log_of_the_whole_month());
    let (out, _) = check(&mut run(&log), 0);
    expect_summary(&out, "home run: tick 10800, day 46, Dawn, hash ");
}
#[test]
fn home_run_summary_says_month_not_closed_before_the_close() {
    let dir = Scratch::new();
    let log = dir.write("log", &log_that_never_dismisses_the_start_card());
    let (out, _) = check(run(&log).args(["--print", "summary"]), 0);
    expect_summary(&out, "home run: tick 1, day 1, Dawn, hash ");
    assert_eq!(summary_after_run_line(&out), ["summary: month not closed"]);
}
#[test]
fn home_run_summary_appends_the_month_summary_once_closed() {
    let log = repo_file("crates/af_home/tests/fixtures/free_use_close.log");
    let (out, _) = check(
        run(&log).args(["--until-day", "46", "--print", "summary"]),
        0,
    );
    expect_summary(&out, "home run: tick 10801, day 46, Dawn, hash ");
    // M14 Task 10 Step 6: the 14 lines of the Month's summary, then M16 Task 7's three (HA 3.12).
    // The purse has paid the 120 of the quiet answers (V2 L1570 to L1576).
    assert_eq!(
        summary_after_run_line(&out),
        [
            "summary: say Tidewardens Science PLA-2c.Science",
            "summary: result WeighedClose",
            "summary: hearth 55 57",
            "summary: guard 60 61",
            "summary: accord 50 50",
            "summary: aim hearth 57 of 58 missed",
            "summary: aim guard 61 of 60 met",
            "summary: aim purse 910 of 800 met",
            "summary: aether 910",
            "summary: dissents tidewardens 0 ironcrown 1",
            "summary: hands tidewardens 2 ironcrown 3",
            "summary: notes PLA 3",
            "summary: mark none",
            "summary: tally day 15 PLA-2c WeighedClose 900 450",
            "summary: aim question 0 of 1 missed",
            "summary: sealed none",
            "summary: age_seed 0x0000000000000001",
        ]
    );
}
#[test]
fn home_run_summary_says_month_not_closed_at_the_close_prompt() {
    let log = repo_file("data/home/saves/free_use_d46.log");
    let (out, _) = check(
        run(&log).args(["--until-day", "46", "--print", "summary"]),
        0,
    );
    expect_summary(&out, "home run: tick 10801, day 46, Dawn, hash ");
    assert_eq!(summary_after_run_line(&out), ["summary: month not closed"]);
}
#[test]
fn home_rerecord_all_rewrites_the_hashes_and_refreshes_the_header() {
    let dir = Scratch::new();
    let expected_log = read("log");
    let log = dir.write("log", &stale_data_header(&expected_log));
    let hashes = dir.write(
        "hashes",
        &changed_hashes().replace(&format!("layout {HOME_LAYOUT_VERSION}"), "layout 0"),
    );
    let (out, _) = check(
        cli("home-rerecord")
            .args(["--all", "--fixtures"])
            .arg(&dir.0),
        0,
    );
    assert_eq!(
        out,
        format!("home rerecorded copy: 12 lines, layout {HOME_LAYOUT_VERSION}\n")
    );
    assert_eq!(fs::read_to_string(hashes).unwrap(), read("hashes"));
    assert_eq!(fs::read_to_string(log).unwrap(), expected_log);
}
#[test]
fn home_rerecord_one_creates_the_first_hashes_and_changes_only_the_data_header() {
    let dir = Scratch::new();
    // Keep CRLF and an unterminated final command to catch regeneration of the log body.
    let original = read("log").trim_end().replace('\n', "\r\n");
    let log = dir.write("log", &stale_data_header(&original));
    let hashes = log.with_extension("hashes");
    assert!(!hashes.exists());

    let (out, _) = check(cli("home-rerecord").arg(&log).args(["--until", "120"]), 0);
    assert_eq!(
        out,
        format!("home rerecorded copy: 2 lines, layout {HOME_LAYOUT_VERSION}\n")
    );
    let expected_hashes = read("hashes")
        .lines()
        .take(3)
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    assert_eq!(fs::read_to_string(&hashes).unwrap(), expected_hashes);
    assert_eq!(fs::read_to_string(&log).unwrap(), original);
    let (_, warning) = check(cli("home-replay").arg(&log).arg("--hashes").arg(&hashes), 0);
    assert!(warning.is_empty());
}
#[test]
fn home_rerecord_one_rejects_an_invalid_end_without_creating_hashes() {
    let dir = Scratch::new();
    let original = stale_data_header(&read("log"));
    let log = dir.write("log", &original);
    for (tick, message) in [
        ("0", "positive home tick"),
        ("61", "not a hash tick"),
        ("4294967295", "exceeds the home calendar"),
    ] {
        let (_, err) = check(cli("home-rerecord").arg(&log).args(["--until", tick]), 2);
        assert!(err.contains(message), "{err}");
        assert!(!log.with_extension("hashes").exists());
        assert_eq!(fs::read_to_string(&log).unwrap(), original);
    }
}
#[test]
fn home_rerecord_keeps_the_header_when_the_hashes_cannot_be_written() {
    let dir = Scratch::new();
    let original = stale_data_header(&read("log"));
    let log = dir.write("log", &original);
    fs::create_dir(log.with_extension("hashes")).unwrap();
    check(cli("home-rerecord").arg(&log).args(["--until", "120"]), 2);
    assert_eq!(fs::read_to_string(log).unwrap(), original);
}
#[test]
fn a_missing_log_exits_2_naming_it() {
    let (_, err) = check(cli("home-replay").arg("missing-home.log"), 2);
    assert!(err.contains("missing-home.log"));
}
#[test]
fn home_run_rejects_bad_options() {
    for args in [
        ["--until-day", "0"],
        ["--print", "bogus"],
        ["--until-day", "65535"],
        ["--log", "again"],
    ] {
        check(run(&fixture("log")).args(args), 2);
    }
}
#[test]
fn home_replay_without_hashes_uses_the_supplied_data() {
    let dir = Scratch::new();
    fs::create_dir(dir.0.join("home")).unwrap();
    fs::write(
        dir.0.join("home/tree_pla.ron"),
        include_str!("../../../data/home/tree_pla.ron"),
    )
    .unwrap();
    fs::write(
        dir.0.join("home/pattern_book.ron"),
        include_str!("../../../data/home/pattern_book.ron"),
    )
    .unwrap();
    // The shipped events fall after day 15, so this short Month has none.
    let no_events = "(plan: (written: {}, drawn: (windows: [], unseen_last_month: 0)), events: [])";
    fs::write(dir.0.join("home/events.ron"), no_events).unwrap();
    let short_month_data = include_str!("../../../data/home/home.ron")
        .replace("month_days: 45", "month_days: 15")
        .replace("weighing_day: 15", "weighing_day: 14");
    fs::write(dir.0.join("home/home.ron"), short_month_data).unwrap();
    let (out, err) = check(
        cli("home-replay")
            .arg(fixture("log"))
            .arg("--data")
            .arg(&dir.0),
        0,
    );
    let logged = af_home::trace::HomeLog::from_text(&read("log"))
        .unwrap()
        .data_hash;
    let loaded = af_home::data::HomeData::from_dir(&dir.0).unwrap().hash();
    assert_ne!(logged, loaded);
    assert_eq!(
        err.trim_end(),
        format!(
            "warning: the home log was recorded with other data (log {logged:016x}, loaded {loaded:016x})"
        )
    );
    assert_eq!(out.lines().count(), 60);
    assert!(out.lines().last().unwrap().starts_with("3600 "));
}

#[test]
fn home_rerecord_preserves_the_fixture_when_a_block_prevents_reaching_its_end() {
    let dir = Scratch::new();
    let original = stale_data_header(&log_that_never_dismisses_the_start_card());
    let log = dir.write("log", &original);
    let hashes = dir.write("hashes", &read("hashes"));
    let (_, err) = check(
        cli("home-rerecord")
            .args(["--all", "--fixtures"])
            .arg(&dir.0),
        2,
    );
    assert!(err.contains("720"));
    assert_eq!(fs::read_to_string(hashes).unwrap(), read("hashes"));
    assert_eq!(fs::read_to_string(log).unwrap(), original);
}

#[test]
fn home_replay_rejects_an_unavailable_pack() {
    let dir = Scratch::new();
    let log = dir.write("log", &read("log").replace("pack=none", "pack=abc123"));
    let (_, err) = check(cli("home-replay").arg(log), 2);
    let installed = af_cards::pack::builtin_slice().unwrap().pack.content_hash;
    assert!(
        err.contains("pack abc123") && err.contains(&installed),
        "{err}"
    );
}
