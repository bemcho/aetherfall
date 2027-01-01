//! The save that lies where another is about to be written, and what of it is kept first: a finished
//! Month (`finished_months`), or a list of past days that the game cannot read (`unread_days`).

use std::{fs, io, path::Path};

use af_home::{data::HomeData, save::SaveFile};

use super::{
    finished_months::{self, ClosedMonth},
    save_slot::SaveError,
    unread_days,
};

/// A save file as text and as what it says.
pub(super) struct SaveOnDisk {
    pub(super) text: String,
    pub(super) save: SaveFile,
}

impl SaveOnDisk {
    /// `None` where there is no file, or one that is no save.
    ///
    /// # Errors
    /// When the file may hold a save that cannot be looked at now.
    pub(super) fn at(path: &Path) -> Result<Option<Self>, String> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if holds_no_save(error.kind()) => return Ok(None),
            Err(error) => return Err(format!("could not read save {}: {error}", path.display())),
        };
        let save = ron::from_str(&text).ok();
        Ok(save.map(|save| Self { text, save }))
    }
}

/// No file, no folder to hold one, or bytes that are no text.
fn holds_no_save(kind: io::ErrorKind) -> bool {
    matches!(
        kind,
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory | io::ErrorKind::InvalidData
    )
}

/// Keeps what the player would lose with the save at `save_path`: a finished Month, or a running
/// one whose past days `rules` cannot read. Run it before the file is replaced, and replace nothing
/// when it fails.
pub(super) fn keep_before_replacing(save_path: &Path, rules: &HomeData) -> Result<(), SaveError> {
    let Some(before) = SaveOnDisk::at(save_path).map_err(SaveError::NotWritten)? else {
        return Ok(());
    };
    let Some(month) = ClosedMonth::of(&before) else {
        return unread_days::keep(save_path, &before, rules);
    };
    let kept = finished_months::keep_replaced(save_path, &month)?;
    unread_days::log_kept(save_path, &kept, &before, rules);
    Ok(())
}
