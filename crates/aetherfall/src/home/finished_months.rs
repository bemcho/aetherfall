//! Finished Months (owner, 23/12/2026): before the Home save that holds a closed Month is
//! replaced, the Month is kept in a file of its own, `finished-<number>-<state hash>.ron` in the
//! slots' folder. A Month gets its number when it is kept, and it goes with the file, so no name
//! shifts when another Month is deleted. The game deletes none of them; the player may, in the Load
//! window.

use std::{
    ffi::OsStr,
    fs::{self, File},
    hash::{Hash, Hasher},
    io,
    path::{Path, PathBuf},
};

use af_home::save::{SaveFile, write_save_text};
use af_sim::hash::Fnv64;
use bevy::prelude::{info, warn};

use super::{
    save_folder::keep_name_of,
    save_on_disk::SaveOnDisk,
    save_slot::{SaveError, SaveJob, keep_a_copy_aside},
    saved_games::slots_folder,
};

const NAME_PREFIX: &str = "finished-";
const NAME_SUFFIX: &str = ".ron";

/// A closed Month as text, and the hash of its state.
pub(super) struct ClosedMonth {
    text: String,
    hash: u64,
}

impl ClosedMonth {
    /// `None` when the Month of the save still runs.
    pub(super) fn of(on_disk: &SaveOnDisk) -> Option<Self> {
        let closed = on_disk.save.state.ledger.closed;
        closed.then(|| Self {
            text: on_disk.text.clone(),
            hash: state_hash(&on_disk.save),
        })
    }
}

/// Keeps `month`, which lies at `save_path` and is about to be replaced there, and gives the file
/// that holds it byte for byte.
pub(super) fn keep_replaced(save_path: &Path, month: &ClosedMonth) -> Result<PathBuf, SaveError> {
    let kept = keep(save_path, month)?;
    date_as_the_save(&kept, save_path);
    Ok(kept)
}

/// Keeps the closed Month of `job`, which the player leaves. The save file stays as it is.
pub(super) fn keep_the_month_left(job: SaveJob) -> Result<(), SaveError> {
    let month = ClosedMonth {
        text: job.text,
        hash: job.hash,
    };
    keep(&job.path, &month).map(drop)
}

/// Gives the file beside `save_path` that holds `month` byte for byte, and writes it when there is
/// none. A damaged copy is written again under its number.
fn keep(save_path: &Path, month: &ClosedMonth) -> Result<PathBuf, SaveError> {
    let months = list(save_path)
        .map_err(|error| SaveError::NotKept(format!("could not list the kept Months: {error}")))?;
    let Some(same) = months.iter().find(|kept| kept.hash == month.hash) else {
        let name = file_name(next_number(&months), month.hash);
        return write_kept(slots_folder(save_path).join(name), month);
    };
    match same.whole_month() {
        None => write_kept(same.path.clone(), month),
        Some(kept) if kept.text == month.text => {
            // The try that wrote it may have ended before its names were safe.
            keep_names_of(&same.path)?;
            Ok(same.path.clone())
        }
        Some(_) => keep_other_text_of(save_path, month),
    }
}

fn write_kept(kept: PathBuf, month: &ClosedMonth) -> Result<PathBuf, SaveError> {
    write_save_text(&kept, &month.text).map_err(SaveError::NotKept)?;
    keep_names_of(&kept)?;
    info!("Home: the finished Month was kept as {}", kept.display());
    Ok(kept)
}

/// The hash is of the state alone, so the kept file of `month` can hold another list of past days.
/// The Load window lists a finished Month once, so this text is kept as a save set aside is.
fn keep_other_text_of(save_path: &Path, month: &ClosedMonth) -> Result<PathBuf, SaveError> {
    let kept = keep_a_copy_aside(save_path, &month.text).map_err(SaveError::NotKept)?;
    info!(
        "Home: another save of a finished Month already kept was kept as {}",
        kept.display()
    );
    Ok(kept)
}

/// Keeps the names of the file and of its folder through a power cut: only then may the save be
/// replaced.
fn keep_names_of(kept: &Path) -> Result<(), SaveError> {
    let folder = kept.parent().filter(|_| cfg!(unix));
    [Some(kept), folder]
        .into_iter()
        .flatten()
        .try_for_each(|path| {
            keep_name_of(path).map_err(|error| {
                SaveError::NotKept(format!("could not sync {}: {error}", path.display()))
            })
        })
}

fn next_number(months: &[KeptMonth]) -> u32 {
    let highest = months.iter().map(|month| month.number).max();
    highest.unwrap_or(0).saturating_add(1)
}

fn file_name(number: u32, hash: u64) -> String {
    format!("{NAME_PREFIX}{number}-{hash:016x}{NAME_SUFFIX}")
}

/// The closed Month at `path`. None lies where there is no file, or where the file is no save.
fn closed_month_at(path: &Path) -> Result<Option<ClosedMonth>, String> {
    let on_disk = SaveOnDisk::at(path)?;
    Ok(on_disk.as_ref().and_then(ClosedMonth::of))
}

/// As `HomeSim::state_hash`, of the state as the file holds it.
fn state_hash(month: &SaveFile) -> u64 {
    let mut hasher = Fnv64::default();
    month.state.hash(&mut hasher);
    hasher.finish()
}

/// Dates the kept file as the save was, when the finished Month was written, not when it was
/// copied.
fn date_as_the_save(kept: &Path, save_path: &Path) {
    let dated = fs::metadata(save_path)
        .and_then(|save| save.modified())
        .and_then(|written| {
            File::options()
                .write(true)
                .open(kept)?
                .set_modified(written)
        });
    if let Err(error) = dated {
        warn!(
            "Home: {} has today's date, not the save's: {error}",
            kept.display()
        );
    }
}

/// A kept Month, as its file's name tells of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct KeptMonth {
    pub(super) path: PathBuf,
    pub(super) number: u32,
    pub(super) hash: u64,
}

impl KeptMonth {
    fn at(path: PathBuf) -> Option<Self> {
        let (number, hash) = path
            .file_name()
            .and_then(OsStr::to_str)?
            .strip_prefix(NAME_PREFIX)?
            .strip_suffix(NAME_SUFFIX)?
            .split_once('-')?;
        Some(Self {
            number: number.parse().ok()?,
            hash: u64::from_str_radix(hash, 16).ok()?,
            path,
        })
    }

    /// The Month the file is named after, while the file still holds it.
    fn whole_month(&self) -> Option<ClosedMonth> {
        let month = closed_month_at(&self.path).ok()??;
        (month.hash == self.hash).then_some(month)
    }
}

/// The kept Months beside `save_path`, the last kept first.
pub(super) fn kept_months(save_path: &Path) -> Vec<KeptMonth> {
    list(save_path).unwrap_or_else(|error| {
        warn!("Home: the finished Months cannot be listed: {error}");
        Vec::new()
    })
}

fn list(save_path: &Path) -> io::Result<Vec<KeptMonth>> {
    let entries = match fs::read_dir(slots_folder(save_path)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries?,
    };
    let paths = entries
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<io::Result<Vec<_>>>()?;
    let mut months: Vec<_> = paths.into_iter().filter_map(KeptMonth::at).collect();
    months.sort_by(|a, b| (b.number, &a.path).cmp(&(a.number, &b.path)));
    Ok(months)
}

/// The hash of the closed Month that the save file holds, if it holds one.
pub(super) fn closed_in_the_save(save_path: &Path) -> Option<u64> {
    closed_month_at(save_path).ok()?.map(|month| month.hash)
}

/// Deletes `month`. While the save file still holds that same Month, its next write would keep it
/// again, so the save file goes with it.
pub(super) fn delete(month: &KeptMonth, save_path: &Path) -> io::Result<()> {
    if closed_in_the_save(save_path) == Some(month.hash) {
        fs::remove_file(save_path)?;
    }
    fs::remove_file(&month.path)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use af_cards::pack::builtin_slice;
    use af_home::{
        command::HomeAction,
        data::HomeData,
        day_book::DayBook,
        save::{read_save, save_text, write_save},
        sim::HomeSim,
        testkit::act,
    };

    use super::*;
    use crate::{
        home::{
            save_on_disk,
            unread_days::fixtures::{block_the_copy, with_unread_days},
        },
        tests::Scratch,
    };

    const STAGED: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/home/saves");
    /// A time a file can be dated with: 23/12/2026, in the afternoon.
    const DECEMBER_23: u64 = 1_798_034_707;

    fn keep_before_replacing(save_path: &Path) -> Result<(), SaveError> {
        save_on_disk::keep_before_replacing(save_path, &HomeData::builtin().unwrap())
    }

    fn running_month() -> SaveFile {
        read_save(&Path::new(STAGED).join("free_use_d46.ron")).unwrap()
    }

    fn sim_of(save: SaveFile) -> HomeSim {
        HomeSim::from_save(HomeData::builtin().unwrap(), save, builtin_slice().ok()).unwrap()
    }

    fn closed_month() -> SaveFile {
        let mut sim = sim_of(running_month());
        act(&mut sim, HomeAction::CloseMonth);
        assert!(sim.ledger().closed);
        sim.save()
    }

    /// `<scratch>/save.ron`, holding `month`.
    fn saved(scratch: &Scratch, month: &SaveFile) -> PathBuf {
        let path = scratch.0.join("save.ron");
        write_save(&path, month).unwrap();
        path
    }

    fn files_in(folder: &Path) -> Vec<String> {
        let Ok(entries) = fs::read_dir(folder) else {
            return Vec::new();
        };
        let mut names: Vec<_> = entries
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    fn date_file(path: &Path, unix_s: u64) {
        let file = File::options().write(true).open(path).unwrap();
        file.set_modified(UNIX_EPOCH + Duration::from_secs(unix_s))
            .unwrap();
    }

    #[test]
    fn rule_1_a_closed_month_is_kept_whole_before_its_save_is_replaced() {
        let scratch = Scratch::new("finished-kept-whole");
        let save = saved(&scratch, &closed_month());
        date_file(&save, DECEMBER_23);

        keep_before_replacing(&save).unwrap();

        let months = kept_months(&save);
        assert_eq!(months.len(), 1);
        assert_eq!(
            fs::read_to_string(&months[0].path).unwrap(),
            fs::read_to_string(&save).unwrap()
        );
        assert_eq!(files_in(&slots_folder(&save)).len(), 1, "no temporary file");
        assert_eq!(
            fs::metadata(&months[0].path).unwrap().modified().unwrap(),
            UNIX_EPOCH + Duration::from_secs(DECEMBER_23)
        );
    }

    #[test]
    fn rule_1_a_running_month_or_no_save_keeps_nothing() {
        let scratch = Scratch::new("finished-running");
        let missing = scratch.0.join("missing.ron");
        keep_before_replacing(&missing).unwrap();
        let save = saved(&scratch, &running_month());

        keep_before_replacing(&save).unwrap();

        assert!(kept_months(&save).is_empty());
    }

    #[test]
    fn rule_3_a_finished_month_is_kept_once_under_its_state_hash() {
        let scratch = Scratch::new("finished-once");
        let month = closed_month();
        let save = saved(&scratch, &month);

        keep_before_replacing(&save).unwrap();
        keep_before_replacing(&save).unwrap();

        let name = file_name(1, sim_of(month).state_hash());
        assert_eq!(files_in(&slots_folder(&save)), [name]);
    }

    #[test]
    fn rule_3_a_damaged_kept_file_is_written_again_from_the_whole_save() {
        let scratch = Scratch::new("finished-heals");
        let save = saved(&scratch, &closed_month());
        let whole = fs::read_to_string(&save).unwrap();
        keep_before_replacing(&save).unwrap();
        let kept = kept_months(&save).remove(0).path;
        let running = save_text(&running_month());
        for damaged in ["", &whole[..whole.len() / 2], &running] {
            fs::write(&kept, damaged).unwrap();

            keep_before_replacing(&save).unwrap();

            assert_eq!(fs::read_to_string(&kept).unwrap(), whole);
            assert_eq!(kept_months(&save).len(), 1);
        }
    }

    /// The state's hash leaves the list of past days out, so one hash can stand for two files.
    #[test]
    fn a_kept_month_that_is_saved_with_another_list_is_kept_with_that_one_too() {
        let unread = with_unread_days(closed_month());
        let without_a_list = SaveFile {
            day_book: DayBook::default(),
            ..closed_month()
        };
        for (name, other) in [("unread", unread), ("none", without_a_list)] {
            let scratch = Scratch::new(&format!("finished-other-list-{name}"));
            let save = saved(&scratch, &closed_month());
            keep_before_replacing(&save).unwrap();
            let first = fs::read(&save).unwrap();
            write_save(&save, &other).unwrap();
            let replaced = fs::read(&save).unwrap();
            assert_ne!(replaced, first);

            keep_before_replacing(&save).unwrap();
            keep_before_replacing(&save).unwrap();

            assert_eq!(
                files_in(&scratch.0),
                ["save-slots", "save.bad.ron", "save.ron"]
            );
            let beside = scratch.0.join("save.bad.ron");
            assert_eq!(fs::read(beside).unwrap(), replaced, "{name}");
            let months = kept_months(&save);
            assert_eq!(months.len(), 1, "{months:?}");
            assert_eq!(fs::read(&months[0].path).unwrap(), first, "{name}");
        }
    }

    #[test]
    fn a_month_whose_other_list_cannot_be_kept_is_reported_as_not_kept() {
        let scratch = Scratch::new("finished-other-list-blocked");
        let save = saved(&scratch, &closed_month());
        keep_before_replacing(&save).unwrap();
        write_save(&save, &with_unread_days(closed_month())).unwrap();
        block_the_copy(&scratch.0.join("save.bad.ron"));

        let failed = keep_before_replacing(&save);

        assert!(matches!(failed, Err(SaveError::NotKept(_))), "{failed:?}");
    }

    /// Kept Months as the files in the slots' folder tell of them.
    fn numbers(save: &Path) -> Vec<u32> {
        kept_months(save).iter().map(|month| month.number).collect()
    }

    #[test]
    fn rule_7_a_month_keeps_its_number_when_another_is_deleted() {
        let scratch = Scratch::new("finished-numbers");
        let save = scratch.0.join("save.ron");
        for hash in 1..=3 {
            let month = ClosedMonth {
                text: "a Month".into(),
                hash,
            };
            keep(&save, &month).unwrap();
        }
        assert_eq!(numbers(&save), [3, 2, 1]);

        delete(&kept_months(&save)[1], &save).unwrap();
        assert_eq!(numbers(&save), [3, 1]);

        let next = ClosedMonth {
            text: "a Month".into(),
            hash: 4,
        };
        keep(&save, &next).unwrap();
        assert_eq!(numbers(&save), [4, 3, 1]);
    }

    #[test]
    fn rule_4_a_month_that_cannot_be_written_is_reported_as_not_kept() {
        let scratch = Scratch::new("finished-not-kept");
        let save = saved(&scratch, &closed_month());
        fs::write(slots_folder(&save), "a file, not a folder").unwrap();

        let failed = keep_before_replacing(&save);

        assert!(matches!(failed, Err(SaveError::NotKept(_))), "{failed:?}");
    }

    /// Without a look into the save nobody knows that no finished Month lies there.
    #[cfg(unix)]
    #[test]
    fn rule_4_a_save_that_may_not_be_read_is_not_replaced() {
        use std::os::unix::fs::PermissionsExt;

        let scratch = Scratch::new("finished-unreadable");
        let save = saved(&scratch, &closed_month());
        fs::set_permissions(&save, fs::Permissions::from_mode(0o000)).unwrap();

        let failed = keep_before_replacing(&save);

        fs::set_permissions(&save, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(
            matches!(failed, Err(SaveError::NotWritten(_))),
            "{failed:?}"
        );
    }

    #[test]
    fn rule_5_a_kept_month_leaves_the_six_slots_alone() {
        let scratch = Scratch::new("finished-slots");
        let save = saved(&scratch, &closed_month());
        fs::create_dir_all(slots_folder(&save)).unwrap();
        let slots: Vec<_> = (1..=6)
            .map(|n| slots_folder(&save).join(format!("save-{n}.txt")))
            .collect();
        for slot in &slots {
            fs::write(slot, "the player's").unwrap();
        }

        keep_before_replacing(&save).unwrap();

        for slot in &slots {
            assert_eq!(fs::read_to_string(slot).unwrap(), "the player's");
        }
        assert_eq!(files_in(&slots_folder(&save)).len(), slots.len() + 1);
    }

    #[test]
    fn rule_6_deleting_the_month_that_the_save_still_holds_takes_the_save_too() {
        let scratch = Scratch::new("finished-delete");
        let save = saved(&scratch, &closed_month());
        keep_before_replacing(&save).unwrap();

        delete(&kept_months(&save)[0], &save).unwrap();

        assert!(kept_months(&save).is_empty());
        assert!(!save.exists(), "its next write would keep it again");
    }

    #[test]
    fn rule_6_deleting_another_month_leaves_the_save() {
        let scratch = Scratch::new("finished-delete-other");
        let save = saved(&scratch, &closed_month());
        keep_before_replacing(&save).unwrap();
        write_save(&save, &running_month()).unwrap();

        delete(&kept_months(&save)[0], &save).unwrap();

        assert!(kept_months(&save).is_empty());
        assert_eq!(
            fs::read_to_string(&save).unwrap(),
            save_text(&running_month())
        );
    }

    #[test]
    fn rule_7_kept_months_are_listed_by_their_numbers_the_last_first() {
        let scratch = Scratch::new("finished-order");
        let save = scratch.0.join("save.ron");
        let folder = slots_folder(&save);
        fs::create_dir_all(&folder).unwrap();
        for number in [2, 10, 9] {
            fs::write(folder.join(file_name(number, 7)), "a Month").unwrap();
        }
        for other in [
            "save-1.txt",
            "autosave.txt",
            "finished-3-0000000000000007.ron.tmp",
            "finished-x.ron",
        ] {
            fs::write(folder.join(other), "not a kept Month").unwrap();
        }

        assert_eq!(numbers(&save), [10, 9, 2]);
    }

    #[test]
    fn rule_9_a_save_that_cannot_be_read_is_not_a_finished_month() {
        let scratch = Scratch::new("finished-damaged");
        let save = scratch.0.join("save.ron");
        for damaged in [&b"(format: 1, game:"[..], &[0xff, 0xfe, 0x00]] {
            fs::write(&save, damaged).unwrap();
            keep_before_replacing(&save).unwrap();
            assert!(kept_months(&save).is_empty());
        }
    }

    /// `save_folder` moves every file of the slots' folder (its own tests cover the move), and a
    /// kept Month is such a file.
    #[test]
    fn rule_10_a_kept_month_is_a_file_of_the_slots_folder_and_is_found_after_its_move() {
        let scratch = Scratch::new("finished-moves");
        let save = saved(&scratch, &closed_month());
        keep_before_replacing(&save).unwrap();
        let kept = kept_months(&save).remove(0).path;
        assert_eq!(kept.parent(), Some(slots_folder(&save).as_path()));
        assert!(kept.is_file());

        let new_save = scratch.0.join("data/save.ron");
        fs::create_dir_all(slots_folder(&new_save)).unwrap();
        let moved = slots_folder(&new_save).join(kept.file_name().unwrap());
        fs::rename(&kept, &moved).unwrap();

        assert_eq!(kept_months(&new_save)[0].path, moved);
    }
}
