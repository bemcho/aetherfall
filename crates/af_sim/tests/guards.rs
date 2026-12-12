use std::fs;
use std::path::{Path, PathBuf};

const PURE_CRATES: [&str; 6] = [
    "af_cards",
    "af_sim",
    "af_bot",
    "af_headless",
    "af_home",
    "af_packsmith",
];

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

/// Every Rust source file in the pure crates' source directories.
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

#[test]
fn no_embedded_text_has_a_carriage_return() {
    let found = files_with_cr(crates_dir().parent().unwrap());
    assert!(found.is_empty(), "Carriage returns in {found:?}");
}
#[test]
fn the_carriage_return_guard_names_a_file_with_crlf() {
    let root = std::env::temp_dir().join(format!("af-cr-{}", std::process::id()));
    let file = root.join("data/home/x.ron");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, "a\r\nb").unwrap();
    let found = files_with_cr(&root);
    fs::remove_dir_all(root).unwrap();
    assert_eq!(found, [file]);
}

fn files_with_cr(root: &Path) -> Vec<PathBuf> {
    let mut dirs = vec![root.join("data"), root.join("packs")];
    let crates = root.join("crates");
    if crates.try_exists().unwrap() {
        for entry in fs::read_dir(crates).unwrap() {
            dirs.push(entry.unwrap().path().join("tests/fixtures"));
        }
    }
    let mut found = Vec::new();
    while let Some(dir) = dirs.pop() {
        if !dir.try_exists().unwrap() {
            continue;
        }
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else if fs::read(&path).unwrap().contains(&b'\r') {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}
