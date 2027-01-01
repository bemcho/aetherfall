//! A list of past days that this game cannot read (DF-orc-1, 31/12/2026). A running Month goes on
//! with a new list, so the next save no longer holds the old one: the file that does is kept beside
//! it first, whole and once, as a save set aside is. A finished Month is never written again.

use std::path::Path;

use af_home::{data::HomeData, day_book::DayBookMisfit, sim::HomeSim};
use bevy::prelude::warn;

use super::{
    save_on_disk::SaveOnDisk,
    save_slot::{SaveError, keep_a_copy_aside},
};

/// What becomes of a list that cannot be read.
#[derive(Clone, Copy)]
pub(super) enum UnreadDays {
    BegunAgain,
    /// The Month is finished, and its file still holds the list.
    InTheFile,
}

impl UnreadDays {
    /// The list of the Month that `sim` was loaded from.
    pub(super) fn of(sim: &HomeSim) -> Self {
        if sim.ledger().closed {
            Self::InTheFile
        } else {
            Self::BegunAgain
        }
    }

    /// The key of the alert's words.
    pub(super) fn alert(self) -> &'static str {
        match self {
            Self::BegunAgain => "save.past_days_unread",
            Self::InTheFile => "save.finished_days_unread",
        }
    }

    /// "Home: <path>: <reason, with the day and the line>; the past days begin again today".
    pub(super) fn log_line(self, save_path: &Path, misfit: &DayBookMisfit) -> String {
        let path = save_path.display();
        let now = match self {
            Self::BegunAgain => "the past days begin again today",
            Self::InTheFile => "the finished Month's file still holds its past days",
        };
        format!("Home: {path}: {misfit}; {now}")
    }
}

/// Keeps the save at `save_path`, of a finished Month too, when `rules` cannot read its past days.
/// Run it before the player saves over a slot, and replace nothing when it fails.
pub(super) fn keep_a_slots_unread_days(
    save_path: &Path,
    rules: &HomeData,
) -> Result<(), SaveError> {
    match SaveOnDisk::at(save_path).map_err(SaveError::NotWritten)? {
        Some(before) => keep(save_path, &before, rules),
        None => Ok(()),
    }
}

/// Keeps `before`, the save at `save_path`, when `rules` cannot read its past days.
pub(super) fn keep(
    save_path: &Path,
    before: &SaveOnDisk,
    rules: &HomeData,
) -> Result<(), SaveError> {
    let Some(misfit) = before.save.day_book_misfit(rules) else {
        return Ok(());
    };
    let kept = keep_a_copy_aside(save_path, &before.text).map_err(|cause| {
        SaveError::NotWritten(format!("the save before it was not kept: {cause}"))
    })?;
    warn!("{}", kept_line(save_path, &kept, &misfit));
    Ok(())
}

/// Logs why `rules` cannot read the past days of `before`, the save at `save_path` that lies whole
/// in `kept`, if they cannot.
pub(super) fn log_kept(save_path: &Path, kept: &Path, before: &SaveOnDisk, rules: &HomeData) {
    if let Some(misfit) = before.save.day_book_misfit(rules) {
        warn!("{}", kept_line(save_path, kept, &misfit));
    }
}

/// "Home: <path> was kept as <kept>: <reason, with the day and the line>".
fn kept_line(save_path: &Path, kept: &Path, misfit: &DayBookMisfit) -> String {
    let (path, kept) = (save_path.display(), kept.display());
    format!("Home: {path} was kept as {kept}: {misfit}")
}

/// Saves with a list of past days that the game cannot read, for the tests of whoever meets one.
#[cfg(test)]
pub(super) mod fixtures {
    use std::{
        fs,
        path::{Path, PathBuf},
    };

    use af_home::save::{SaveFile, read_save, write_save};

    const STAGED: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/home/saves");

    /// What the player reads when the list of a running Month begins again.
    pub const PAST_DAYS_UNREAD: &str =
        "The list of past days could not be read. It begins again today.";
    /// What the player reads when they look at a finished Month.
    pub const FINISHED_DAYS_UNREAD: &str =
        "The list of days of this finished Month could not be read. Its file still holds it.";

    /// Why no game can read the list of `with_unread_days`.
    pub const UNREAD_REASON: &str =
        "the day book names, at line 2 of day 8, event flood, which this game does not have";

    /// `save`, of day 8 or later, with a list whose second line names an event no game has.
    pub fn with_unread_days(save: SaveFile) -> SaveFile {
        let purse = save.state.ledger.aether;
        let lines = r#"(fact:LampOut),(fact:EventOpened(id:"flood"))"#;
        let book = format!("(pages:[(day:8,purse:{purse},lines:[{lines}])])");
        SaveFile {
            day_book: ron::from_str(&book).unwrap(),
            ..save
        }
    }

    /// The staged Month of day 8 with such a list.
    pub fn day_8_with_unread_days() -> SaveFile {
        with_unread_days(read_save(&Path::new(STAGED).join("board_day8.ron")).unwrap())
    }

    /// That save at `path`, and the bytes of the file.
    pub fn write_unread_days(path: &Path) -> Vec<u8> {
        write_save(path, &day_8_with_unread_days()).unwrap();
        fs::read(path).unwrap()
    }

    /// Makes every copy named `copy` fail and leaves other writes in the folder alone.
    pub fn block_the_copy(copy: &Path) -> PathBuf {
        let temporary = copy.with_extension("ron.tmp");
        fs::create_dir(&temporary).unwrap();
        temporary
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, path::PathBuf};

    use af_home::{
        day_book::DayBook,
        save::{SaveFile, read_save, write_save},
    };

    use super::{fixtures::*, *};
    use crate::tests::Scratch;

    fn rules() -> HomeData {
        HomeData::builtin().unwrap()
    }

    fn files_in(folder: &Path) -> Vec<String> {
        let entries = fs::read_dir(folder).unwrap();
        let mut names: Vec<_> = entries
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    fn unread_save(scratch: &Scratch) -> (PathBuf, Vec<u8>) {
        let path = scratch.0.join("save.ron");
        let bytes = write_unread_days(&path);
        (path, bytes)
    }

    #[test]
    fn a_save_with_unread_days_is_kept_whole_and_once_however_often_the_write_after_it_fails() {
        let scratch = Scratch::new("unread-days-once");
        let (path, bytes) = unread_save(&scratch);
        for _ in 0..3 {
            keep_a_slots_unread_days(&path, &rules()).unwrap();
        }
        assert_eq!(files_in(&scratch.0), ["save.bad.ron", "save.ron"]);
        assert_eq!(fs::read(scratch.0.join("save.bad.ron")).unwrap(), bytes);
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }

    #[test]
    fn a_save_with_unread_days_is_kept_beside_an_earlier_kept_one() {
        let scratch = Scratch::new("unread-days-second");
        let (path, bytes) = unread_save(&scratch);
        fs::write(scratch.0.join("save.bad.ron"), "first").unwrap();
        keep_a_slots_unread_days(&path, &rules()).unwrap();
        let kept = |name: &str| fs::read(scratch.0.join(name)).unwrap();
        assert_eq!(kept("save.bad.ron"), b"first");
        assert_eq!(kept("save.bad-2.ron"), bytes);
    }

    #[test]
    fn a_file_without_unread_days_is_not_kept() {
        let scratch = Scratch::new("unread-days-none");
        let path = scratch.0.join("save.ron");
        keep_a_slots_unread_days(&path, &rules()).unwrap();
        assert!(files_in(&scratch.0).is_empty());

        let old = SaveFile {
            day_book: DayBook::default(),
            ..day_8_with_unread_days()
        };
        write_save(&path, &old).unwrap();
        keep_a_slots_unread_days(&path, &rules()).unwrap();
        fs::write(&path, "no save").unwrap();
        keep_a_slots_unread_days(&path, &rules()).unwrap();
        assert_eq!(files_in(&scratch.0), ["save.ron"]);
    }

    #[test]
    fn a_save_that_cannot_be_kept_is_reported_so_that_nothing_replaces_it() {
        let scratch = Scratch::new("unread-days-blocked");
        let (path, bytes) = unread_save(&scratch);
        block_the_copy(&scratch.0.join("save.bad.ron"));
        let failed = keep_a_slots_unread_days(&path, &rules());
        assert!(
            matches!(&failed, Err(SaveError::NotWritten(cause)) if cause.starts_with("the save before it was not kept: ")),
            "{failed:?}"
        );
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }

    #[test]
    fn the_log_lines_name_the_file_the_reason_the_day_and_the_line() {
        let scratch = Scratch::new("unread-days-lines");
        let (path, _) = unread_save(&scratch);
        let misfit = read_save(&path).unwrap().day_book_misfit(&rules()).unwrap();
        assert_eq!(
            UnreadDays::BegunAgain.log_line(Path::new("/s.ron"), &misfit),
            format!("Home: /s.ron: {UNREAD_REASON}; the past days begin again today")
        );
        assert_eq!(
            UnreadDays::InTheFile.log_line(Path::new("/s.ron"), &misfit),
            format!(
                "Home: /s.ron: {UNREAD_REASON}; the finished Month's file still holds its past days"
            )
        );
        assert_eq!(
            kept_line(Path::new("/s.ron"), Path::new("/s.bad.ron"), &misfit),
            format!("Home: /s.ron was kept as /s.bad.ron: {UNREAD_REASON}")
        );
    }
}
