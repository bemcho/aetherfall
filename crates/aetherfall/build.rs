//! Tells the game which commit and profile it is built from: `AETHERFALL_REVISION` and
//! `AETHERFALL_PROFILE`. A copy without Git builds too, as revision `unknown`.

use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

/// What the program is compiled from, seen from the workspace. An edit elsewhere, such as in a
/// model that is read at start, leaves the program as it is and does not mark it.
const INPUTS: [&str; 11] = [
    ".cargo",
    "Cargo.lock",
    "Cargo.toml",
    "assets/audio",
    "assets/fonts",
    "assets/icon",
    "assets/shaders",
    "crates",
    "data",
    "packs",
    "rust-toolchain.toml",
];

fn main() {
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("Cargo sets it"));
    let root = manifest
        .ancestors()
        .nth(2)
        .expect("the crate is in crates/");
    println!("cargo::rerun-if-changed=build.rs");
    let revision = revision(root);
    if revision.is_some() {
        watch(root);
    }
    let revision = revision.as_deref().unwrap_or("unknown");
    println!("cargo::rustc-env=AETHERFALL_REVISION={revision}");
    println!("cargo::rustc-env=AETHERFALL_PROFILE={}", profile());
}

/// The full commit, with `-dirty` after it if an input differs from it.
fn revision(root: &Path) -> Option<String> {
    // Not empty inside a repository that only surrounds this copy.
    if !git(root, &["rev-parse", "--show-prefix"])?.is_empty() {
        return None;
    }
    let commit = git(root, &["rev-parse", "--verify", "HEAD^{commit}"])?;
    let mut status = vec!["status", "--porcelain", "--untracked-files=normal", "--"];
    status.extend(INPUTS);
    let edits = git(root, &status)?;
    Some(if edits.is_empty() {
        commit
    } else {
        format!("{commit}-dirty")
    })
}

/// Has Cargo run this again after an edit or a commit. Only paths that exist: for a missing one
/// it would build the game anew each time.
fn watch(root: &Path) {
    let inputs = INPUTS.iter().map(|input| root.join(input));
    for path in inputs
        .chain(commit_files(root))
        .filter(|path| path.exists())
    {
        println!("cargo::rerun-if-changed={}", path.display());
    }
}

/// The files of Git that change when this checkout moves to another commit. Not its index, which
/// a mere `git status` can write.
fn commit_files(root: &Path) -> Vec<PathBuf> {
    let file =
        |name: &str| git(root, &["rev-parse", "--git-path", name]).map(|path| root.join(path));
    let mut names = vec!["HEAD".to_owned(), "reftable".to_owned()];
    if let Some(branch) = git(root, &["symbolic-ref", "--quiet", "HEAD"]) {
        if file(&branch).is_some_and(|path| path.exists()) {
            names.push(branch);
        } else {
            // A packed branch gets its own file with the next commit, which the log notes as well.
            names.extend(["logs/HEAD".to_owned(), "packed-refs".to_owned()]);
        }
    }
    names.iter().filter_map(|name| file(name)).collect()
}

/// What Git answers for the checkout at `root`, or nothing if there is no Git or it refuses.
fn git(root: &Path, arguments: &[&str]) -> Option<String> {
    let mut command = Command::new("git");
    // Set while a hook of Git runs, for a repository that need not be this one.
    for name in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_COMMON_DIR",
        "GIT_PREFIX",
    ] {
        command.env_remove(name);
    }
    let output = command
        .arg("--no-optional-locks")
        .args(arguments)
        .current_dir(root)
        .output()
        .ok()?;
    let answer = String::from_utf8(output.stdout).ok()?;
    output
        .status
        .success()
        .then(|| answer.trim_end().to_owned())
}

/// Cargo's `PROFILE` knows only `debug` and `release`. The folder before the last `build` in
/// `OUT_DIR` has the name of the profile that was asked for.
fn profile() -> String {
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo sets it"));
    let folder = out
        .ancestors()
        .find(|path| path.ends_with("build"))
        .and_then(|build| build.parent()?.file_name()?.to_str().map(str::to_owned))
        .or_else(|| env::var("PROFILE").ok());
    match folder.as_deref() {
        Some("debug") => "dev".to_owned(),
        Some(name) => name.to_owned(),
        None => "unknown".to_owned(),
    }
}
