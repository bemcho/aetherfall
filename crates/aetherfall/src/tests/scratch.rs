//! The folders that tests write in.

use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    process,
    sync::Once,
};

/// A folder kept in memory, where Linux has it. A save syncs its file, and on a busy disk that
/// took up to 27 s. A test fails aloud if that memory is full or may not be written.
const IN_MEMORY: &str = "/dev/shm";
const PREFIX: &str = "aetherfall-";

/// A folder for the files one test writes, removed when the test ends, also when it fails.
pub(crate) struct Scratch(pub PathBuf);

impl Scratch {
    pub(crate) fn new(test: &str) -> Self {
        static SWEPT: Once = Once::new();
        let root = root();
        if root == Path::new(IN_MEMORY) {
            SWEPT.call_once(|| remove_folders_of_ended_programs(&root));
        }
        let path = root.join(format!("{PREFIX}{}-{test}", process::id()));
        remove(&path);
        fs::create_dir_all(&path).expect("a scratch folder");
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        remove(&self.0);
    }
}

/// Says what it could not remove. A panic here would hide why the test failed.
fn remove(folder: &Path) {
    if let Err(error) = fs::remove_dir_all(folder)
        && error.kind() != ErrorKind::NotFound
    {
        eprintln!("the scratch folder {} stays: {error}", folder.display());
    }
}

fn root() -> PathBuf {
    let memory = Path::new(IN_MEMORY);
    if memory.is_dir() {
        memory.to_owned()
    } else {
        std::env::temp_dir()
    }
}

/// A test program that was killed has removed nothing, and what is in memory would stay there
/// until the computer starts again.
fn remove_folders_of_ended_programs(root: &Path) {
    for folder in fs::read_dir(root).into_iter().flatten().flatten() {
        let name = folder.file_name();
        if name.to_str().and_then(program_of).is_some_and(has_ended) {
            remove(&folder.path());
        }
    }
}

/// The process that made the scratch folder `name`; none for any other name.
fn program_of(name: &str) -> Option<u32> {
    let (program, _test) = name.strip_prefix(PREFIX)?.split_once('-')?;
    program.parse().ok()
}

fn has_ended(program: u32) -> bool {
    !Path::new("/proc").join(program.to_string()).exists()
}

#[test]
#[cfg(target_os = "linux")]
fn a_scratch_folder_is_in_memory() {
    let scratch = Scratch::new("scratch-in-memory");
    assert!(scratch.0.starts_with(IN_MEMORY), "{}", scratch.0.display());
}

#[test]
fn a_test_that_fails_leaves_no_folder() {
    let mut made = PathBuf::new();
    let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let scratch = Scratch::new("scratch-of-a-failed-test");
        made.clone_from(&scratch.0);
        fs::write(scratch.0.join("save.ron"), "a save").unwrap();
        panic!("as a failed test does");
    }));
    assert!(failed.is_err());
    assert!(made.is_absolute() && !made.exists());
}

#[test]
#[cfg(target_os = "linux")]
fn only_folders_of_ended_programs_are_swept() {
    let scratch = Scratch::new("scratch-swept");
    let mut ended = process::Command::new("true").spawn().unwrap();
    ended.wait().unwrap();
    let of = |program: u32| scratch.0.join(format!("{PREFIX}{program}-some-test"));
    let kept = [of(process::id()), scratch.0.join("aetherfall-notes")];
    for folder in kept.iter().chain([&of(ended.id())]) {
        fs::create_dir(folder).unwrap();
        fs::write(folder.join("save.ron"), "a save").unwrap();
    }

    remove_folders_of_ended_programs(&scratch.0);

    assert!(!of(ended.id()).exists());
    assert!(kept.iter().all(|folder| folder.exists()));
}
