use std::{
    fs,
    path::{Path, PathBuf},
    process::{self, Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

fn fixture(ext: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../af_sim/tests/fixtures")
        .join(format!("skeleton_walk.{ext}"))
}

fn headless() -> Command {
    Command::new(env!("CARGO_BIN_EXE_af-headless"))
}

fn replay(log: &Path) -> Command {
    let mut cmd = headless();
    cmd.arg("replay").arg(log);
    cmd
}

fn replay_hashes(log: &Path, hashes: &Path) -> Output {
    replay(log).arg("--hashes").arg(hashes).output().unwrap()
}

fn check_exit(output: &Output, code: i32) {
    assert_eq!(
        output.status.code(),
        Some(code),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("af-headless-{}-{id}", process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn write(&self, ext: &str, text: &str) -> PathBuf {
        let path = self.0.join(format!("skeleton_walk.{ext}"));
        fs::write(&path, text).unwrap();
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn change_tick_120(text: &str) -> String {
    let start = text.find("\n120 ").unwrap() + "\n120 ".len();
    let digit = if text.as_bytes()[start] == b'0' {
        "1"
    } else {
        "0"
    };
    let mut result = text.to_owned();
    result.replace_range(start..start + 1, digit);
    result
}

#[test]
fn replay_of_the_committed_walk_exits_0() {
    let output = replay_hashes(&fixture("log"), &fixture("hashes"));
    check_exit(&output, 0);
    let stdout = String::from_utf8(output.stdout).unwrap();
    let mut lines: Vec<_> = stdout.lines().collect();
    let summary = lines.pop().unwrap();
    let committed = fs::read_to_string(fixture("hashes")).unwrap();
    assert_eq!(lines, committed.lines().skip(1).collect::<Vec<_>>());
    assert_eq!(lines.len(), 10);
    assert_eq!(summary, format!("replay ok: 10 lines, last {}", lines[9]));
    assert!(lines[9].starts_with("400 "));
}

#[test]
fn replay_reports_the_first_differing_tick() {
    let scratch = Scratch::new();
    let text = fs::read_to_string(fixture("hashes")).unwrap();
    let hashes = scratch.write("hashes", &change_tick_120(&text));
    let output = replay_hashes(&fixture("log"), &hashes);
    check_exit(&output, 1);
    assert!(String::from_utf8_lossy(&output.stderr).contains("mismatch at tick 120"));
}

#[test]
fn replay_of_another_layout_exits_1() {
    let scratch = Scratch::new();
    let text = fs::read_to_string(fixture("hashes")).unwrap();
    let (_, lines) = text.split_once('\n').unwrap();
    let hashes = scratch.write("hashes", &format!("layout 0\n{lines}"));
    let output = replay_hashes(&fixture("log"), &hashes);
    check_exit(&output, 1);
    assert!(String::from_utf8_lossy(&output.stderr).contains("state layout changed"));
}

#[test]
fn replay_without_hashes_prints_the_lines() {
    let output = replay(&fixture("log"))
        .args(["--until", "80"])
        .output()
        .unwrap();
    check_exit(&output, 0);
    let stdout = String::from_utf8(output.stdout).unwrap();
    let ticks: Vec<_> = stdout
        .lines()
        .map(|line| line.split_once(' ').unwrap().0)
        .collect();
    assert_eq!(ticks, ["40", "80"]);
}

#[test]
fn replay_of_a_missing_file_exits_2() {
    let scratch = Scratch::new();
    let missing = scratch.0.join("missing.log");
    let output = replay(&missing).output().unwrap();
    check_exit(&output, 2);
    assert!(String::from_utf8_lossy(&output.stderr).contains(missing.to_str().unwrap()));
}

#[test]
fn rerecord_rewrites_the_hashes_from_the_log() {
    let scratch = Scratch::new();
    let log = fs::read_to_string(fixture("log")).unwrap();
    let copied_log = scratch.write("log", &log);
    let recorded = fs::read_to_string(fixture("hashes")).unwrap();
    let wrong = change_tick_120(&recorded);
    let (_, lines) = wrong.split_once('\n').unwrap();
    let hashes = scratch.write("hashes", &format!("layout 0\n{lines}"));
    let output = headless()
        .args(["rerecord", "--all", "--fixtures"])
        .arg(&scratch.0)
        .output()
        .unwrap();
    check_exit(&output, 0);
    assert!(String::from_utf8_lossy(&output.stdout).contains("rerecorded skeleton_walk: 10 lines"));
    assert_eq!(fs::read_to_string(hashes).unwrap(), recorded);
    assert_eq!(fs::read_to_string(copied_log).unwrap(), log);
}

#[test]
fn rerecord_accepts_the_fixtures_flag_first() {
    let scratch = Scratch::new();
    scratch.write("log", &fs::read_to_string(fixture("log")).unwrap());
    let hashes = fs::read_to_string(fixture("hashes")).unwrap();
    let path = scratch.write("hashes", &change_tick_120(&hashes));
    let output = headless()
        .args(["rerecord", "--fixtures"])
        .arg(&scratch.0)
        .arg("--all")
        .output()
        .unwrap();
    check_exit(&output, 0);
    assert_eq!(fs::read_to_string(path).unwrap(), hashes);
}

#[test]
fn rerecord_refuses_a_fixture_without_hash_lines() {
    let scratch = Scratch::new();
    let log = scratch.write("log", &fs::read_to_string(fixture("log")).unwrap());
    let hashes = scratch.write("hashes", "layout 1\n");
    let output = headless().arg("rerecord").arg(log).output().unwrap();
    check_exit(&output, 2);
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains(hashes.to_str().unwrap()), "{error}");
    assert!(
        error.contains("no hash lines to determine the replay end"),
        "{error}"
    );
    assert_eq!(fs::read_to_string(hashes).unwrap(), "layout 1\n");
}

#[test]
fn replay_warns_about_a_different_data_hash() {
    let scratch = Scratch::new();
    let text = fs::read_to_string(fixture("log")).unwrap();
    let (_, lines) = text.split_once('\n').unwrap();
    let log = scratch.write(
        "log",
        &format!("aetherfall-log 1 data=0000000000000000\n{lines}"),
    );
    let output = replay_hashes(&log, &fixture("hashes"));
    check_exit(&output, 0);
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("warning: the log was recorded with other data")
    );
}
