//! `home-summary`, `home-run --measures` and their `--help`, run through the built binary.

use af_home::playtest::MONTH_HEADER;
use std::{
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

/// The plan's Appendix A, "The two CSV rows".
const WIN_LINE: &str = "app,0x0000000000000007,tidewardens,carried,tidewardens,people,0,7200,7200,0,1040,55,60,60,60,50,4,4,answered,0,1,2,1,none";
const LOSS_LINE: &str = "app,0x0000000000000007,ironcrown,weighed_close,ironcrown,science,1,3600,3600,0,1080,55,57,60,60,50,2,4,none,1,0,3,1,none";

/// A fresh folder under the system's temporary directory, removed when dropped.
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "af-home-summary-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
    /// A measures file holding the header and `row`.
    fn measures(&self, name: &str, row: &str) -> PathBuf {
        let path = self.file(name);
        fs::write(&path, format!("{MONTH_HEADER}\n{row}\n")).unwrap();
        path
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

/// Runs `af-headless args...`, asserts its exit code and returns its stdout and stderr.
fn check<A: AsRef<OsStr>>(args: &[A], code: i32) -> (String, String) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_af-headless"));
    let output = command.args(args).output().unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(
        output.status.code(),
        Some(code),
        "{command:?}: {stdout} {stderr}"
    );
    (stdout, stderr)
}

#[test]
fn home_summary_prints_the_verdict_of_all_files_together() {
    let scratch = Scratch::new();
    let win = scratch.measures("win.csv", WIN_LINE);
    let loss = scratch.measures("loss.csv", LOSS_LINE);
    let (stdout, stderr) = check(&[Path::new("home-summary"), &win, &loss], 0);
    assert_eq!(
        stdout,
        "Months: 2 (2 with the whole covenant observed)\n\
         Coverage: win yes, loss yes, People yes, Planet no, Science yes\n\
         3x speed: 0 of 2 players used 3x for more than half the covenant (mean 0.0%); need not more than half: PASS\n\
         Aether: 2 of 2 players ended above 600 Aether; need fewer than half: FAIL (the five event costs are too low)\n"
    );
    assert_eq!(stderr, "");
}

#[test]
fn home_summary_refuses_a_damaged_file_with_its_line_number() {
    let scratch = Scratch::new();
    let good = scratch.measures("good.csv", WIN_LINE);
    let damaged = scratch.measures("damaged.csv", &WIN_LINE.replace("carried", "dropped"));
    let (stdout, stderr) = check(&[Path::new("home-summary"), &good, &damaged], 2);
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        format!(
            "{}:2: column result cannot be \"dropped\"\n",
            damaged.display()
        )
    );
}

#[test]
fn home_summary_without_a_file_is_a_usage_error() {
    for args in [&["home-summary"][..], &["home-summary", "--files"]] {
        let (stdout, stderr) = check(args, 2);
        assert_eq!(stdout, "");
        assert_eq!(stderr, "usage: af-headless home-summary FILE...\n");
    }
}

#[test]
fn home_run_with_measures_on_an_unclosed_run_writes_nothing() {
    let scratch = Scratch::new();
    let measures = scratch.file("m.csv");
    let log =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../af_home/tests/fixtures/home_clock_days.log");
    let args = [
        Path::new("home-run"),
        Path::new("--log"),
        &log,
        Path::new("--measures"),
        &measures,
    ];
    let (stdout, _) = check(&args, 1);
    let lines: Vec<&str> = stdout.lines().collect();
    assert!(lines[0].starts_with("home run: tick "), "{stdout}");
    assert_eq!(
        lines.last(),
        Some(&"home-run: the Month did not close; no row written")
    );
    assert!(!measures.exists());
}

#[test]
fn both_home_subcommands_have_help() {
    let (summary, stderr) = check(&["home-summary", "--help"], 0);
    assert_eq!(summary, "usage: af-headless home-summary FILE...\n");
    assert_eq!(stderr, "");
    let (run, stderr) = check(&["home-run", "--help"], 0);
    assert!(
        run.starts_with("usage: af-headless home-run --log FILE "),
        "{run}"
    );
    assert!(run.contains("[--measures FILE]"), "{run}");
    assert_eq!(run.lines().count(), 1, "{run}");
    assert_eq!(stderr, "");
}
