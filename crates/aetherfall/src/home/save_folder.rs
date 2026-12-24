//! Where the player's Month lies: `home/save.ron` in the system's data folder, with its slots
//! beside it. Earlier builds took the Linux folder on every system
//! (`af_home::save::old_save_path_from`), so a run that writes the save first brings over what it
//! finds there.

use std::{
    collections::BTreeSet,
    ffi::OsString,
    fmt,
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    sync::OnceLock,
};

use af_home::save::old_save_path_from;
use bevy::prelude::{info, warn};

use super::saved_games::slots_folder;
use crate::GAME_ID;

/// The save's place in the data folder, found without a look at the disk: for a run that does not
/// write the save, and for what lies beside it.
pub(super) fn in_data_folder() -> PathBuf {
    Places::of_this_system().new
}

/// The save of a run that writes it, brought to the data folder first. Decided once in a run, so
/// that the slots and the Month never come from two places.
pub(super) fn brought_over() -> PathBuf {
    static IN_USE: OnceLock<PathBuf> = OnceLock::new();
    IN_USE
        .get_or_init(|| bring_over(&Places::of_this_system()))
        .clone()
}

/// The old and the new place of the player's save. On Linux they are one.
struct Places {
    old: PathBuf,
    new: PathBuf,
}

impl Places {
    /// Without a data folder the old place stays the only one.
    fn between(data_folder: Option<PathBuf>, old: PathBuf) -> Self {
        let new = data_folder.map_or_else(
            || old.clone(),
            |folder| folder.join("home").join("save.ron"),
        );
        Self { old, new }
    }

    fn of_this_system() -> Self {
        let old = old_save_path_from(|name| std::env::var_os(name));
        let data_folder = gt_settings::data_folder(GAME_ID)
            .inspect_err(|error| {
                warn!(
                    "Home save: no data folder ({error}), so it stays at {}",
                    full(&old).display()
                );
            })
            .ok();
        Self::between(data_folder, old)
    }
}

/// Brings the old save over and returns the place to use. After a failure that is the old one,
/// unless the data folder has a save: nothing may hide that.
fn bring_over(places: &Places) -> PathBuf {
    if places.old == places.new {
        return places.new.clone();
    }
    let Err(error) = move_old_saves(places) else {
        return places.new.clone();
    };
    // A place that cannot be looked at may hold the save, and no empty Month may stand in for it.
    let new_has_the_save = places.new.try_exists();
    let in_use = if new_has_the_save.unwrap_or_else(|_| !places.old.exists()) {
        &places.new
    } else {
        &places.old
    };
    warn!(
        "Home save: {error}; the game uses {} and tries again at the next start",
        full(in_use).display()
    );
    in_use.clone()
}

fn move_old_saves(places: &Places) -> Result<(), MoveError> {
    if !exists(&places.old)? && files_in(&slots_folder(&places.old))?.is_empty() {
        return Ok(());
    }
    let _until_moved = one_game_at_a_time(places)?;
    let Plan { moves, left } = plan(places, &look(places)?);
    for file in &left {
        warn!(
            "Home save: {} stays where it is, for nothing in the data folder is written over",
            full(&file.from).display()
        );
    }
    move_all(&moves)?;
    for file in &moves {
        info!(
            "Home save: moved {} to {}",
            full(&file.from).display(),
            full(&file.to).display()
        );
    }
    Ok(())
}

/// Holds back another game that starts now until this one has moved everything. The system frees
/// the lock when the file closes, after a crash too.
fn one_game_at_a_time(places: &Places) -> Result<File, MoveError> {
    let path = places.new.with_file_name("save-move.lock");
    let locked = || {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let file = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)?;
        file.lock()?;
        Ok(file)
    };
    locked().map_err(|cause| MoveError::Lock {
        path: path.clone(),
        cause,
    })
}

/// The path as the player can find it: the oldest place of all is relative to the started folder.
fn full(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_owned())
}

/// What lies at the two places.
struct Found {
    old_save: bool,
    new_save: bool,
    old_slots: BTreeSet<PathBuf>,
    new_slots: BTreeSet<PathBuf>,
}

fn look(places: &Places) -> Result<Found, MoveError> {
    Ok(Found {
        old_save: exists(&places.old)?,
        new_save: exists(&places.new)?,
        old_slots: files_in(&slots_folder(&places.old))?,
        new_slots: files_in(&slots_folder(&places.new))?,
    })
}

fn exists(path: &Path) -> Result<bool, MoveError> {
    path.try_exists()
        .map_err(|cause| MoveError::look(path, cause))
}

/// The files in `folder`; none when there is no such folder.
fn files_in(folder: &Path) -> Result<BTreeSet<PathBuf>, MoveError> {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(BTreeSet::new()),
        Err(cause) => return Err(MoveError::look(folder, cause)),
    };
    entries
        .map(|entry| entry.map(|entry| entry.path()))
        .filter(|path| !matches!(path, Ok(path) if !path.is_file()))
        .collect::<io::Result<_>>()
        .map_err(|cause| MoveError::look(folder, cause))
}

#[derive(Clone, Debug)]
struct FileMove {
    from: PathBuf,
    to: PathBuf,
}

impl FileMove {
    fn back(&self) -> Self {
        Self {
            from: self.to.clone(),
            to: self.from.clone(),
        }
    }
}

/// The files to move, in order, and those that stay.
struct Plan {
    moves: Vec<FileMove>,
    left: Vec<FileMove>,
}

/// A save in the data folder keeps the whole old place as it is. Without one, every old file whose
/// name is free moves, the slots first and the save last: a start cut short then still finds the
/// save at the old place, and the next one goes on.
fn plan(places: &Places, found: &Found) -> Plan {
    let new_slots = slots_folder(&places.new);
    let slots = found.old_slots.iter().filter_map(|from| {
        Some(FileMove {
            from: from.clone(),
            to: new_slots.join(from.file_name()?),
        })
    });
    let save = found.old_save.then(|| FileMove {
        from: places.old.clone(),
        to: places.new.clone(),
    });
    let (left, moves) = slots
        .chain(save)
        .partition(|file| found.new_save || found.new_slots.contains(&file.to));
    Plan { moves, left }
}

/// Moves every file, in order, or none: after a failure those already moved go back.
fn move_all(moves: &[FileMove]) -> Result<(), MoveError> {
    for (done, file) in moves.iter().enumerate() {
        if let Err(cause) = move_file(file) {
            move_back(&moves[..done]);
            return Err(MoveError::Move {
                file: file.clone(),
                cause,
            });
        }
    }
    Ok(())
}

fn move_back(moved: &[FileMove]) {
    for file in moved.iter().rev().map(FileMove::back) {
        if let Err(cause) = move_file(&file) {
            warn!("Home save: {}", MoveError::Move { file, cause });
        }
    }
}

/// Moves one file without writing over another: the old name goes only after a whole copy has the
/// new one, so that a crash at any moment leaves the file whole at one of them at least.
fn move_file(file: &FileMove) -> io::Result<()> {
    copy_whole(&file.from, &file.to)?;
    keep_name_of(&file.to)
        .and_then(|()| fs::remove_file(&file.from))
        .inspect_err(|_| remove_spare_copy(file))
}

/// The old file stays, so its copy goes: two saves of one name would drift apart.
fn remove_spare_copy(file: &FileMove) {
    if file.from.exists() {
        remove_copy(&file.to);
    }
}

fn remove_copy(copy: &Path) {
    if let Err(error) = fs::remove_file(copy) {
        warn!(
            "Home save: could not remove the copy {}: {error}",
            full(copy).display()
        );
    }
}

/// Copies under a name of its own, syncs and renames, so that `to` is never there in part.
fn copy_whole(from: &Path, to: &Path) -> io::Result<()> {
    if to.try_exists()? {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder)?;
    }
    let partial = partial_path(to);
    let mut source = File::open(from)?;
    let copy = File::create(&partial)?;
    // On a full disk the leftover would take the room that the way back needs.
    fill_copy(&mut source, copy)
        .and_then(|()| fs::rename(&partial, to))
        .inspect_err(|_| remove_copy(&partial))
}

fn fill_copy(source: &mut File, mut copy: File) -> io::Result<()> {
    io::copy(source, &mut copy)?;
    // The Load window dates and orders the slots by this time.
    copy.set_modified(source.metadata()?.modified()?)?;
    copy.sync_all()
}

fn partial_path(to: &Path) -> PathBuf {
    let mut name = OsString::from(to);
    name.push(".moving");
    name.into()
}

/// Keeps the new name through a power cut: only then may the old file go.
#[cfg(unix)]
pub(super) fn keep_name_of(file: &Path) -> io::Result<()> {
    let folder = file
        .parent()
        .filter(|folder| !folder.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    File::open(folder)?.sync_all()
}

/// Other systems open no folder as a file. There a sync of the renamed file writes its name too.
#[cfg(not(unix))]
pub(super) fn keep_name_of(file: &Path) -> io::Result<()> {
    File::options().write(true).open(file)?.sync_all()
}

/// Why the old save could not be brought over.
#[derive(Debug)]
enum MoveError {
    Look { path: PathBuf, cause: io::Error },
    Lock { path: PathBuf, cause: io::Error },
    Move { file: FileMove, cause: io::Error },
}

impl MoveError {
    fn look(path: &Path, cause: io::Error) -> Self {
        Self::Look {
            path: path.to_owned(),
            cause,
        }
    }
}

impl fmt::Display for MoveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Look { path, cause } => {
                write!(f, "could not look for {}: {cause}", full(path).display())
            }
            Self::Lock { path, cause } => {
                write!(f, "could not lock {}: {cause}", full(path).display())
            }
            Self::Move { file, cause } => write!(
                f,
                "could not move {} to {}: {cause}",
                full(&file.from).display(),
                full(&file.to).display()
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use af_home::{data::HomeData, sim::HomeSetup};

    use super::*;
    use crate::{
        home::save_slot::{Opened, open_home},
        tests::Scratch,
    };

    const NOTHING: [Option<String>; 3] = [None, None, None];

    /// The save and two slots, as `fill` writes them.
    fn whole() -> [Option<String>; 3] {
        ["month", "first", "third"].map(|text| Some(text.to_owned()))
    }

    fn slot(save: &Path, number: u8) -> PathBuf {
        slots_folder(save).join(format!("save-{number}.txt"))
    }

    fn put(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn fill(save: &Path) {
        put(save, "month");
        put(&slot(save, 1), "first");
        put(&slot(save, 3), "third");
    }

    fn held(save: &Path) -> [Option<String>; 3] {
        [save.to_owned(), slot(save, 1), slot(save, 3)].map(|path| fs::read_to_string(path).ok())
    }

    /// A Mac whose home folder is in `scratch`.
    fn mac(scratch: &Scratch) -> Places {
        let home = scratch.0.join("Users/player");
        let old =
            old_save_path_from(|name| (name == "HOME").then(|| home.clone().into_os_string()));
        Places::between(
            Some(home.join("Library/Application Support/aetherfall")),
            old,
        )
    }

    /// A Windows without `HOME`, the game started from `scratch`'s `game` folder.
    fn windows(scratch: &Scratch) -> Places {
        let old = scratch.0.join("game").join(old_save_path_from(|_| None));
        Places::between(Some(scratch.0.join("AppData/Roaming/aetherfall")), old)
    }

    #[cfg(unix)]
    #[test]
    fn on_linux_every_path_is_what_it_was() {
        for (xdg, data_folder) in [
            (Some("/x"), "/x/aetherfall"),
            (Some("relative"), "/h/.local/share/aetherfall"),
            (None, "/h/.local/share/aetherfall"),
        ] {
            let old = old_save_path_from(|name| match name {
                "XDG_DATA_HOME" => xdg.map(OsString::from),
                "HOME" => Some(OsString::from("/h")),
                _ => None,
            });
            let places = Places::between(Some(data_folder.into()), old);
            assert_eq!(places.old, places.new);
            assert_eq!(places.new, Path::new(data_folder).join("home/save.ron"));
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn on_this_linux_the_template_names_the_old_data_folder() {
        let places = Places::of_this_system();
        assert_eq!(places.old, places.new);
    }

    #[test]
    fn a_mac_save_moves_to_the_data_folder_with_its_slots() {
        let scratch = Scratch::new("save-folder-mac");
        let places = mac(&scratch);
        fill(&places.old);
        let written: SystemTime = UNIX_EPOCH + Duration::from_secs(1_000_000);
        let old_slot = File::options()
            .write(true)
            .open(slot(&places.old, 1))
            .unwrap();
        old_slot.set_modified(written).unwrap();
        drop(old_slot);

        assert_eq!(bring_over(&places), places.new);
        assert_eq!(held(&places.new), whole());
        assert_eq!(held(&places.old), NOTHING);
        let moved = fs::metadata(slot(&places.new, 1)).unwrap();
        assert_eq!(moved.modified().unwrap(), written);
    }

    #[test]
    fn a_windows_save_beside_the_game_moves_with_its_slots() {
        let scratch = Scratch::new("save-folder-windows");
        let places = windows(&scratch);
        let beside_the_game = scratch.0.join("game/aetherfall-home-save-slots");
        assert_eq!(slots_folder(&places.old), beside_the_game);
        assert_eq!(
            slots_folder(&places.new),
            scratch.0.join("AppData/Roaming/aetherfall/home/save-slots")
        );
        fill(&places.old);

        assert_eq!(bring_over(&places), places.new);
        assert_eq!(held(&places.new), whole());
        assert_eq!(held(&places.old), NOTHING);
    }

    #[test]
    fn a_second_start_moves_nothing() {
        let scratch = Scratch::new("save-folder-second-start");
        let places = mac(&scratch);
        fill(&places.old);
        bring_over(&places);

        let second = plan(&places, &look(&places).unwrap());
        assert!(second.moves.is_empty() && second.left.is_empty());
        assert_eq!(bring_over(&places), places.new);
        assert_eq!(held(&places.new), whole());
    }

    #[test]
    fn a_save_in_the_data_folder_is_never_written_over() {
        let scratch = Scratch::new("save-folder-both");
        let places = mac(&scratch);
        fill(&places.old);
        put(&places.new, "newer month");

        assert_eq!(bring_over(&places), places.new);
        assert_eq!(held(&places.old), whole());
        assert_eq!(
            held(&places.new),
            [Some("newer month".to_owned()), None, None]
        );
    }

    #[test]
    fn a_slot_name_taken_in_the_data_folder_keeps_both_files() {
        let scratch = Scratch::new("save-folder-taken-slot");
        let places = mac(&scratch);
        fill(&places.old);
        put(&slot(&places.new, 1), "other first");

        assert_eq!(bring_over(&places), places.new);
        assert_eq!(held(&places.old), [None, Some("first".to_owned()), None]);
        assert_eq!(
            held(&places.new),
            ["month", "other first", "third"].map(|text| Some(text.to_owned()))
        );
    }

    #[test]
    fn a_move_cut_short_between_the_slots_and_the_save_is_completed() {
        let scratch = Scratch::new("save-folder-cut-short");
        let places = mac(&scratch);
        put(&places.old, "month");
        put(&slot(&places.new, 1), "first");
        put(&slot(&places.new, 3), "third");

        assert_eq!(bring_over(&places), places.new);
        assert_eq!(held(&places.new), whole());
        assert_eq!(held(&places.old), NOTHING);
    }

    #[cfg(unix)]
    fn set_mode(folder: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt;

        fs::set_permissions(folder, fs::Permissions::from_mode(mode)).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_read_only_data_folder_leaves_the_old_place_in_use() {
        let scratch = Scratch::new("save-folder-read-only-new");
        let places = mac(&scratch);
        fill(&places.old);
        let data_folder = places.new.parent().unwrap().parent().unwrap();
        fs::create_dir_all(data_folder).unwrap();
        set_mode(data_folder, 0o555);
        let in_use = bring_over(&places);
        set_mode(data_folder, 0o755);

        assert_eq!(in_use, places.old);
        assert_eq!(held(&places.old), whole());
        assert_eq!(held(&places.new), NOTHING);
    }

    #[cfg(unix)]
    #[test]
    fn a_data_folder_that_cannot_be_looked_at_is_not_taken_for_an_empty_one() {
        let scratch = Scratch::new("save-folder-shut-new");
        let places = mac(&scratch);
        fill(&places.old);
        bring_over(&places);
        put(&slot(&places.old, 2), "left behind");
        let new_folder = places.new.parent().unwrap();
        set_mode(new_folder, 0o000);
        let in_use = bring_over(&places);
        set_mode(new_folder, 0o755);

        assert_eq!(in_use, places.new);
        assert_eq!(held(&places.new), whole());
    }

    #[test]
    fn games_started_at_once_all_find_the_moved_saves() {
        let scratch = Scratch::new("save-folder-at-once");
        let places = mac(&scratch);
        fill(&places.old);
        let start = std::sync::Barrier::new(4);
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    start.wait();
                    assert_eq!(bring_over(&places), places.new);
                });
            }
        });
        assert_eq!(held(&places.new), whole());
        assert_eq!(held(&places.old), NOTHING);
    }

    /// The slots can leave their folder and the save cannot leave its own.
    #[cfg(unix)]
    #[test]
    fn a_save_that_cannot_leave_takes_its_slots_back() {
        let scratch = Scratch::new("save-folder-read-only-old");
        let places = mac(&scratch);
        fill(&places.old);
        let old_folder = places.old.parent().unwrap();
        set_mode(old_folder, 0o555);
        let in_use = bring_over(&places);
        set_mode(old_folder, 0o755);

        assert_eq!(in_use, places.old);
        assert_eq!(held(&places.old), whole());
        assert_eq!(held(&places.new), NOTHING);
    }

    #[test]
    fn a_damaged_old_save_moves_as_it_is_and_is_then_set_aside() {
        let scratch = Scratch::new("save-folder-damaged");
        let places = mac(&scratch);
        put(&places.old, "(format: 1, game:");
        let in_use = bring_over(&places);
        assert_eq!(fs::read_to_string(&in_use).unwrap(), "(format: 1, game:");

        let setup = HomeSetup {
            age_seed: 1,
            fast_from_start: false,
        };
        let data = HomeData::builtin().unwrap();
        let (_, opened) = open_home(&in_use, true, data, &setup, None).unwrap();
        let Opened::SetAside { bad, .. } = opened else {
            panic!("expected the save set aside, got {opened:?}");
        };
        assert_eq!(bad.parent(), places.new.parent());
        assert_eq!(fs::read_to_string(bad).unwrap(), "(format: 1, game:");
    }
}
