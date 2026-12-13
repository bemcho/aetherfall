use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::process::{self, Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("the test clock is after the Unix epoch")
            .as_nanos();
        let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!(
            "tally-deliverable-{label}-{}-{timestamp}",
            process::id()
        ));
        fs::create_dir(&path).expect("create a private Tally test directory");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run_sheet(out: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_af-tally"))
        .args(["sheet", "--out"])
        .arg(out)
        .output()
        .expect("run the af-tally sheet command")
}

fn sheet_part() -> Vec<&'static str> {
    // The layout header and 64 golden pins precede the sheet's own pins.
    // Four golden pins also have sheet: names, so the prefix alone is ambiguous.
    include_str!("fixtures/rasters_v1.hashes")
        .lines()
        .skip(1 + 64)
        .filter(|line| line.starts_with("sheet:"))
        .collect()
}

fn png_size(path: &Path) -> (u32, u32) {
    let file = File::open(path).expect("open the generated grid PNG");
    let mut reader = png::Decoder::new(BufReader::new(file))
        .read_info()
        .expect("read the grid PNG header");
    let mut pixels = vec![
        0;
        reader
            .output_buffer_size()
            .expect("grid PNG buffer size fits")
    ];
    let frame = reader.next_frame(&mut pixels).expect("decode the grid PNG");
    (frame.width, frame.height)
}

fn assert_one_repeated_pair(key: &str) {
    let mut repeats = key
        .lines()
        .filter_map(|line| line.strip_prefix("castings same "));
    let pair = repeats.next().expect("the key names the repeated casting");
    assert!(repeats.next().is_none(), "the key names multiple pairs");
    let (first, second) = pair.split_once(' ').expect("the key names two cells");
    let first: u32 = first.parse().expect("the first cell has a number");
    let second: u32 = second.parse().expect("the second cell has a number");
    assert!((1..=7).contains(&first), "invalid castings cell {first}");
    assert!((1..=7).contains(&second), "invalid castings cell {second}");
    assert_ne!(first, second, "the repeat occupies two distinct cells");
}

#[test]
fn the_af_tally_binary_writes_the_sheet_with_the_pinned_hashes() {
    let temp = TempDir::new("sheet");
    let out = temp.path();
    let output = run_sheet(out);
    assert_eq!(
        output.status.code(),
        Some(0),
        "af-tally stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).expect("the sheet report is UTF-8");
    assert!(
        stdout.lines().any(|line| line.starts_with("sheet: ")),
        "{stdout}"
    );
    assert!(
        stdout
            .lines()
            .any(|line| line.starts_with("rasters: 29 Tallies")),
        "{stdout}"
    );

    let hashes =
        fs::read_to_string(out.join("hashes.txt")).expect("read the generated raster hashes");
    let mut lines = hashes.lines();
    assert_eq!(lines.next(), Some("generator 1"));
    assert_eq!(lines.collect::<Vec<_>>(), sheet_part());

    // Both grids have 64 px tiles and 8 px gutters between and around them.
    assert_eq!(
        png_size(&out.join("quiz_64.png")),
        (6 * 64 + 7 * 8, 4 * 64 + 5 * 8)
    );
    assert_eq!(
        png_size(&out.join("castings_64.png")),
        (7 * 64 + 8 * 8, 64 + 2 * 8)
    );
    let key = fs::read_to_string(out.join("key.txt")).expect("read the generated answer key");
    assert_one_repeated_pair(&key);
}

#[test]
fn the_binary_reports_a_bad_out_with_exit_2() {
    let temp = TempDir::new("bad-out");
    let out = temp.path().join("existing-file");
    fs::write(&out, "keep me").expect("create a file to pass as --out");

    let output = run_sheet(&out);
    let stderr = String::from_utf8(output.stderr).expect("the sheet diagnostic is UTF-8");
    assert_eq!(output.status.code(), Some(2), "{stderr}");
    assert!(stderr.contains(out.to_string_lossy().as_ref()), "{stderr}");
    assert_eq!(
        fs::read_to_string(out).expect("read the existing output file"),
        "keep me"
    );
}
