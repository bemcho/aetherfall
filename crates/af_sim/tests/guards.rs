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
const TALLY_CRATE: &str = "af_tally";
/// The only `af_tally` files that may name a float type: the shape files. M21 adds `mesh.rs`,
/// `bake.rs` and `stl.rs` when it creates them.
const TALLY_FLOAT_FILES: [&str; 5] = [
    "outline.rs",
    "height.rs",
    "crown.rs",
    "render.rs",
    "distance.rs",
];
/// Float methods that call the platform's maths library, which differs between machines. Each
/// has a `libm::` function of the same name.
const STD_FLOAT_METHODS: [&str; 24] = [
    ".sin(",
    ".cos(",
    ".tan(",
    ".asin(",
    ".acos(",
    ".atan(",
    ".atan2(",
    ".sin_cos(",
    ".exp(",
    ".exp2(",
    ".ln(",
    ".log(",
    ".log2(",
    ".log10(",
    ".powf(",
    ".powi(",
    ".sqrt(",
    ".cbrt(",
    ".hypot(",
    ".mul_add(",
    ".round(",
    ".floor(",
    ".ceil(",
    ".trunc(",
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

/// Every Rust source file in the source directories of the named crates.
fn sources_of(names: &[&str]) -> Vec<(PathBuf, String)> {
    let mut sources = Vec::new();
    for name in names {
        rust_sources(&crates_dir().join(name).join("src"), &mut sources);
    }
    sources
}

fn pure_sources() -> Vec<(PathBuf, String)> {
    sources_of(&PURE_CRATES)
}

fn tally_sources() -> Vec<(PathBuf, String)> {
    sources_of(&[TALLY_CRATE])
}

fn assert_lines_clean(path: &Path, text: &str, forbidden: impl Fn(&str) -> bool) {
    for (index, line) in text.lines().enumerate() {
        assert!(!forbidden(line), "{}:{}: {line}", path.display(), index + 1);
    }
}

fn names_a_float_type(line: &str) -> bool {
    line.split(|c: char| !c.is_alphanumeric() && c != '_')
        .any(|word| matches!(word, "f32" | "f64"))
}

fn calls_a_std_float_method(line: &str) -> bool {
    STD_FLOAT_METHODS.iter().any(|&call| line.contains(call))
}

fn is_tally_float_file(path: &Path) -> bool {
    let file = path.file_name().and_then(|name| name.to_str());
    file.is_some_and(|file| TALLY_FLOAT_FILES.contains(&file))
}

#[test]
fn the_pure_crates_have_no_floats() {
    for (path, source) in pure_sources() {
        assert_lines_clean(&path, &source, names_a_float_type);
    }
}

#[test]
fn af_tally_floats_only_in_shape_files() {
    for (path, source) in tally_sources() {
        if !is_tally_float_file(&path) {
            assert_lines_clean(&path, &source, names_a_float_type);
        }
    }
}

#[test]
fn af_tally_float_functions_go_through_libm() {
    for (path, source) in tally_sources() {
        assert_lines_clean(&path, &source, calls_a_std_float_method);
    }
}

#[test]
fn the_libm_guard_flags_float_methods_and_not_integer_ones() {
    assert!(calls_a_std_float_method("let y = x.sin();"));
    assert!(calls_a_std_float_method("let r = (a * a + b * b).sqrt();"));
    assert!(!calls_a_std_float_method("let y = libm::sin(x);"));
    assert!(!calls_a_std_float_method(
        "let r = n.isqrt() + 2_u32.pow(3);"
    ));
}

#[test]
fn the_pure_crates_have_no_hash_collections() {
    for (path, source) in pure_sources().into_iter().chain(tally_sources()) {
        assert_lines_clean(&path, &source, |line| {
            line.contains("HashMap") || line.contains("HashSet")
        });
    }
}

#[test]
fn the_pure_crates_do_not_name_bevy() {
    for name in PURE_CRATES.into_iter().chain([TALLY_CRATE]) {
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

const NEWS_CRATE: &str = "af_news";
/// Crates that must never depend on `af_news`: the home simulation and its headless runner.
const NEWS_FREE_CRATES: [&str; 2] = ["af_home", "af_headless"];
/// Dependency names, or the starts of names, that would give `af_news` a window or a network.
const NEWS_BANNED_DEPENDENCIES: [&str; 16] = [
    "bevy",
    "ureq",
    "reqwest",
    "hyper",
    "curl",
    "isahc",
    "attohttpc",
    "minreq",
    "surf",
    "tokio",
    "async-std",
    "rustls",
    "native-tls",
    "openssl",
    "socket2",
    "mio",
];

fn news_sources() -> Vec<(PathBuf, String)> {
    sources_of(&[NEWS_CRATE])
}

fn bare_name(name: &str) -> &str {
    name.trim().trim_matches(['"', '\''])
}

fn is_banned_news_name(name: &str) -> bool {
    let mut banned = NEWS_BANNED_DEPENDENCIES.iter();
    banned.any(|prefix| name.starts_with(prefix))
}

/// True for a manifest line that names a banned dependency as a key (`ureq = "3"`,
/// `ureq.workspace = true`) or in a table header (`[dependencies.ureq]`).
fn names_a_banned_news_dependency(line: &str) -> bool {
    let line = line.trim();
    let path = match line.strip_prefix('[') {
        Some(header) => header.trim_matches(['[', ']']),
        None => line.split('=').next().unwrap_or_default(),
    };
    let mut names = path.split('.').map(bare_name);
    names.any(is_banned_news_name)
}

#[test]
fn af_news_has_no_bevy_or_network_dependency() {
    let manifest = crates_dir().join(NEWS_CRATE).join("Cargo.toml");
    let text = fs::read_to_string(&manifest).unwrap();
    assert_lines_clean(&manifest, &text, names_a_banned_news_dependency);
    for (path, source) in news_sources() {
        assert_lines_clean(&path, &source, |line| {
            line.contains("std::net") || line.contains("unsafe")
        });
    }
    for name in NEWS_FREE_CRATES {
        let manifest = crates_dir().join(name).join("Cargo.toml");
        let text = fs::read_to_string(&manifest).unwrap();
        assert_lines_clean(&manifest, &text, |line| line.contains(NEWS_CRATE));
    }
}

#[test]
fn af_news_has_no_floats_or_hash_collections() {
    for (path, source) in news_sources() {
        assert_lines_clean(&path, &source, |line| {
            names_a_float_type(line) || line.contains("HashMap") || line.contains("HashSet")
        });
    }
}

#[test]
fn the_news_guard_reads_keys_and_table_names() {
    let banned = [
        "ureq.workspace = true",
        "reqwest = { version = \"0.12\" }",
        "\"tokio\" = \"1\"",
        "[dependencies.hyper]",
        "[target.'cfg(unix)'.dependencies.mio]",
    ];
    let allowed = [
        "af_cards.workspace = true",
        "name = \"af_news\"",
        "[package]",
    ];
    for line in banned {
        assert!(names_a_banned_news_dependency(line), "{line}");
    }
    for line in allowed {
        assert!(!names_a_banned_news_dependency(line), "{line}");
    }
}
