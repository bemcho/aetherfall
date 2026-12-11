use std::fs;
use std::path::{Path, PathBuf};

const PURE_CRATES: [&str; 3] = ["af_sim", "af_bot", "af_headless"];

fn crates_dir() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
}

fn rust_sources(dir: &Path, sources: &mut Vec<(PathBuf, String)>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_sources(&path, sources);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            let source = fs::read_to_string(&path).unwrap();
            sources.push((path, source));
        }
    }
}

/// Every Rust source file in the three pure crates' source directories.
fn pure_sources() -> Vec<(PathBuf, String)> {
    let mut sources = Vec::new();
    for name in PURE_CRATES {
        rust_sources(&crates_dir().join(name).join("src"), &mut sources);
    }
    sources
}

fn assert_lines_clean(path: &Path, text: &str, forbidden: impl Fn(&str) -> bool) {
    for (index, line) in text.lines().enumerate() {
        assert!(!forbidden(line), "{}:{}: {line}", path.display(), index + 1);
    }
}

#[test]
fn the_pure_crates_have_no_floats() {
    for (path, source) in pure_sources() {
        assert_lines_clean(&path, &source, |line| {
            line.split(|c: char| !c.is_alphanumeric() && c != '_')
                .any(|word| matches!(word, "f32" | "f64"))
        });
    }
}

#[test]
fn the_pure_crates_have_no_hash_collections() {
    for (path, source) in pure_sources() {
        assert_lines_clean(&path, &source, |line| {
            line.contains("HashMap") || line.contains("HashSet")
        });
    }
}

#[test]
fn the_pure_crates_do_not_name_bevy() {
    for name in PURE_CRATES {
        let path = crates_dir().join(name).join("Cargo.toml");
        assert_lines_clean(&path, &fs::read_to_string(&path).unwrap(), |line| {
            line.contains("bevy") || line.contains("gt_")
        });
    }
}
