//! The one Home save file (HA 3.16): its RON text, its atomic write and its read, beside the
//! place that earlier builds saved it at, which is resolved without touching the filesystem.

use crate::{
    data::HomeData,
    day_book::{DayBook, DayBookMisfit},
    ledger::HomeState,
    sim::HomeSetup,
};
use ron::ser::PrettyConfig;
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsString,
    fs::File,
    io::Write,
    path::{Path, PathBuf},
};

/// Stays 1 through the slice: there are no released saves, and staged saves regenerate.
pub const SAVE_FORMAT: u32 = 1;
pub const SAVE_GAME: &str = "aetherfall-home";

/// A home at one tick: the state, not the commands that led to it (HA 3.16), and what the player
/// may read of the days before.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SaveFile {
    pub format: u32,
    pub game: String,
    pub data_hash: u64,
    pub setup: HomeSetup,
    pub state: HomeState,
    /// Beside the state, so that the state's hash leaves it out; left out of the file when empty,
    /// as it is in the files of builds from before there was a day book.
    #[serde(default, skip_serializing_if = "DayBook::is_empty")]
    pub day_book: DayBook,
}

impl SaveFile {
    /// Whether the save was made under other rules than `data`. Such a save still loads when
    /// `data` has all it names (HA 3.16).
    pub fn made_with_other_rules(&self, data: &HomeData) -> bool {
        self.data_hash != data.hash()
    }

    /// Why the day book is not that of the saved Month under `data`, if it is not. The Month loads
    /// all the same: the book is only a record for the player.
    pub fn day_book_misfit(&self, data: &HomeData) -> Option<DayBookMisfit> {
        self.day_book.check(&self.state.ledger, data).err()
    }

    /// Why this game cannot read the save, whatever its rules are, if it cannot.
    pub(crate) fn check_loadable(&self) -> Result<(), String> {
        if self.format != SAVE_FORMAT {
            return Err(format!(
                "save format {}, this game reads {SAVE_FORMAT}",
                self.format
            ));
        }
        if self.game != SAVE_GAME {
            return Err(format!(
                "save of game {}, this game is {SAVE_GAME}",
                self.game
            ));
        }
        Ok(())
    }
}

/// The save as pretty RON with a final newline; the same save always gives the same text.
pub fn save_text(save: &SaveFile) -> String {
    let text = ron::ser::to_string_pretty(save, PrettyConfig::default())
        .expect("a home save serializes to RON");
    text + "\n"
}

/// Writes `text` to `<file name>.tmp` beside `path`, syncs it and renames it over `path`, so the
/// file holds the old text or the new, never part of one. Creates the folder first.
pub fn write_save_text(path: &Path, text: &str) -> Result<(), String> {
    let fail = |step: &str, error: std::io::Error| {
        format!("could not write save {}: {step}: {error}", path.display())
    };
    if let Some(folder) = path
        .parent()
        .filter(|folder| !folder.as_os_str().is_empty())
    {
        std::fs::create_dir_all(folder).map_err(|e| fail("create folder", e))?;
    }
    let temporary = temporary_path(path)?;
    write_synced(&temporary, text).map_err(|e| fail("write temporary file", e))?;
    std::fs::rename(&temporary, path).map_err(|e| fail("rename temporary file", e))
}

/// `save.ron` gives `save.ron.tmp` (HA 3.16), not `gt_save`'s `save.tmp`.
fn temporary_path(path: &Path) -> Result<PathBuf, String> {
    let mut name = path
        .file_name()
        .ok_or_else(|| format!("could not write save {}: no file name", path.display()))?
        .to_os_string();
    name.push(".tmp");
    Ok(path.with_file_name(name))
}

fn write_synced(path: &Path, text: &str) -> std::io::Result<()> {
    let mut file = File::create(path)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()
}

pub fn write_save(path: &Path, save: &SaveFile) -> Result<(), String> {
    write_save_text(path, &save_text(save))
}

/// Reads and parses the save at `path`; every error names the path.
pub fn read_save(path: &Path) -> Result<SaveFile, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("could not read save {}: {e}", path.display()))?;
    ron::from_str(&text).map_err(|e| format!("could not parse save {}: {e}", path.display()))
}

/// Where builds saved on every system before the app took the system's data folder. On Linux it
/// is that folder's place too; elsewhere the app moves a save found here.
pub fn old_save_path_from(var: impl Fn(&str) -> Option<OsString>) -> PathBuf {
    let data_home = var("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| var("HOME").map(|home| PathBuf::from(home).join(".local/share")));
    data_home.map_or_else(
        || PathBuf::from("aetherfall-home-save.ron"),
        |path| path.join("aetherfall/home/save.ron"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_old_save_path_follows_xdg_then_home() {
        for (xdg, home, expected) in [
            (Some("/x"), Some("/h"), "/x/aetherfall/home/save.ron"),
            (
                Some("rel"),
                Some("/h"),
                "/h/.local/share/aetherfall/home/save.ron",
            ),
            (None, None, "aetherfall-home-save.ron"),
        ] {
            let path = old_save_path_from(|name| match name {
                "XDG_DATA_HOME" => xdg.map(OsString::from),
                "HOME" => home.map(OsString::from),
                _ => None,
            });
            assert_eq!(path, PathBuf::from(expected));
        }
    }
}
