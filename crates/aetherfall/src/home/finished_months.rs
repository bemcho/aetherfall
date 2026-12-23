//! Finished Months (owner, 23/12/2026): before the Home save that holds a closed Month is
//! replaced, the Month is kept in a file of its own, `finished-<state hash>.ron` in the slots'
//! folder. The game deletes none of them; the player may, in the Load window.

use std::{
    ffi::OsStr,
    fs::{self, File},
    hash::{Hash, Hasher},
    io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use af_home::save::{SaveFile, write_save_text};
use af_news::date::{day_of, iso_date};
use af_sim::hash::Fnv64;
use bevy::prelude::{info, warn};

use super::{save_slot::SaveError, saved_games::slots_folder, text::HomeText};

const NAME_PREFIX: &str = "finished-";
const NAME_SUFFIX: &str = ".ron";

const SECONDS_PER_DAY: u64 = 24 * 60 * 60;

/// Keeps the closed Month that lies at `save_path`, unless it is kept already or none lies there.
/// Run it before the file at `save_path` is replaced, and replace nothing when it fails.
pub(super) fn keep_before_replacing(save_path: &Path) -> Result<(), SaveError> {
    let Some((text, month)) = closed_month_at(save_path).map_err(SaveError::NotWritten)? else {
        return Ok(());
    };
    let kept = kept_path(save_path, &month);
    if kept.is_file() {
        return Ok(());
    }
    write_save_text(&kept, &text).map_err(SaveError::NotKept)?;
    date_as_the_save(&kept, save_path);
    info!("Home: the finished Month was kept as {}", kept.display());
    Ok(())
}

/// The text and the content of the closed Month at `path`. None lies where there is no file, or
/// where the file is no save.
fn closed_month_at(path: &Path) -> Result<Option<(String, SaveFile)>, String> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if holds_no_month(error.kind()) => return Ok(None),
        Err(error) => return Err(format!("could not read save {}: {error}", path.display())),
    };
    let month = ron::from_str::<SaveFile>(&text)
        .ok()
        .filter(|save| save.state.ledger.closed);
    Ok(month.map(|month| (text, month)))
}

/// No file, no folder to hold one, or bytes that are no text.
fn holds_no_month(kind: io::ErrorKind) -> bool {
    matches!(
        kind,
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory | io::ErrorKind::InvalidData
    )
}

fn kept_path(save_path: &Path, month: &SaveFile) -> PathBuf {
    let hash = state_hash(month);
    slots_folder(save_path).join(format!("{NAME_PREFIX}{hash:016x}{NAME_SUFFIX}"))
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

/// A kept Month, and when its save was written, if the system can tell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct KeptMonth {
    pub(super) path: PathBuf,
    pub(super) written: Option<SystemTime>,
}

/// The kept Months beside `save_path`, the newest write first.
pub(super) fn kept_months(save_path: &Path) -> Vec<KeptMonth> {
    let folder = slots_folder(save_path);
    let entries = match fs::read_dir(&folder) {
        Ok(entries) => entries,
        Err(error) => {
            if error.kind() != io::ErrorKind::NotFound {
                warn!(
                    "Home: the finished Months in {} cannot be listed: {error}",
                    folder.display()
                );
            }
            return Vec::new();
        }
    };
    let mut months: Vec<_> = entries
        .filter_map(|entry| {
            entry
                .inspect_err(|error| warn!("Home: a finished Month cannot be listed: {error}"))
                .ok()
        })
        .filter(|entry| is_kept_name(&entry.file_name()))
        .map(|entry| KeptMonth {
            written: entry.metadata().and_then(|file| file.modified()).ok(),
            path: entry.path(),
        })
        .collect();
    months.sort_by(|a, b| (b.written, &a.path).cmp(&(a.written, &b.path)));
    months
}

fn is_kept_name(name: &OsStr) -> bool {
    name.to_str()
        .is_some_and(|name| name.starts_with(NAME_PREFIX) && name.ends_with(NAME_SUFFIX))
}

/// Deletes the kept Month at `kept`. While the save file still holds that same Month, its next
/// write would keep it again, so the save file goes with it.
pub(super) fn delete(kept: &Path, save_path: &Path) -> io::Result<()> {
    let still_saved = closed_month_at(save_path)
        .is_ok_and(|held| held.is_some_and(|(_, month)| kept_path(save_path, &month) == kept));
    if still_saved {
        fs::remove_file(save_path)?;
    }
    fs::remove_file(kept)
}

/// The day and the time of a write, in UTC.
struct Stamp {
    date: String,
    minute: String,
    second: String,
}

impl Stamp {
    fn of(written: SystemTime) -> Option<Self> {
        let unix_s = written.duration_since(UNIX_EPOCH).ok()?.as_secs();
        // Day, month, year.
        let date = iso_date(day_of(unix_s))
            .split('-')
            .rev()
            .collect::<Vec<_>>()
            .join("/");
        let of_day = unix_s % SECONDS_PER_DAY;
        let minute = format!("{:02}:{:02}", of_day / 3600, of_day / 60 % 60);
        let second = format!("{minute}:{:02}", of_day % 60);
        Some(Self {
            date,
            minute,
            second,
        })
    }
}

/// "Finished Month, 23/12/2026" for each of `months`, in their order. Months finished on one day
/// name the time too.
pub(super) fn row_names(months: &[KeptMonth], text: &HomeText) -> Vec<String> {
    let stamps: Vec<_> = months
        .iter()
        .map(|month| month.written.and_then(Stamp::of))
        .collect();
    stamps
        .iter()
        .map(|stamp| match stamp {
            Some(stamp) => row_name(stamp, &stamps, text),
            None => text
                .line("saves.finished")
                .replace("{date}", text.line("saves.age.unknown")),
        })
        .collect()
}

fn row_name(stamp: &Stamp, all: &[Option<Stamp>], text: &HomeText) -> String {
    let same_day: Vec<_> = all
        .iter()
        .flatten()
        .filter(|other| other.date == stamp.date)
        .collect();
    if same_day.len() == 1 {
        return text.line("saves.finished").replace("{date}", &stamp.date);
    }
    let same_minute = same_day.iter().filter(|other| other.minute == stamp.minute);
    let time = if same_minute.count() > 1 {
        &stamp.second
    } else {
        &stamp.minute
    };
    text.line("saves.finished_at")
        .replace("{date}", &stamp.date)
        .replace("{time}", time)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use af_cards::pack::builtin_slice;
    use af_home::{
        command::HomeAction,
        data::HomeData,
        save::{read_save, save_text, write_save},
        sim::HomeSim,
        testkit::act,
    };

    use super::*;
    use crate::tests::Scratch;

    const STAGED: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/home/saves");
    /// 23/12/2026, 14:05:07 UTC.
    const DECEMBER_23: u64 = 1_798_034_707;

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

    fn written_at(unix_s: u64) -> KeptMonth {
        KeptMonth {
            path: PathBuf::new(),
            written: Some(UNIX_EPOCH + Duration::from_secs(unix_s)),
        }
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
        assert_eq!(months[0].written, written_at(DECEMBER_23).written);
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
        let name = format!("finished-{:016x}.ron", sim_of(month).state_hash());
        assert_eq!(files_in(&slots_folder(&save)), [name.clone()]);
        let kept = slots_folder(&save).join(name);
        fs::write(&kept, "as the first try left it").unwrap();

        keep_before_replacing(&save).unwrap();

        assert_eq!(
            fs::read_to_string(&kept).unwrap(),
            "as the first try left it"
        );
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

        delete(&kept_months(&save)[0].path, &save).unwrap();

        assert!(kept_months(&save).is_empty());
        assert!(!save.exists(), "its next write would keep it again");
    }

    #[test]
    fn rule_6_deleting_another_month_leaves_the_save() {
        let scratch = Scratch::new("finished-delete-other");
        let save = saved(&scratch, &closed_month());
        keep_before_replacing(&save).unwrap();
        write_save(&save, &running_month()).unwrap();

        delete(&kept_months(&save)[0].path, &save).unwrap();

        assert!(kept_months(&save).is_empty());
        assert_eq!(
            fs::read_to_string(&save).unwrap(),
            save_text(&running_month())
        );
    }

    #[test]
    fn rule_7_kept_months_are_listed_newest_write_first() {
        let scratch = Scratch::new("finished-order");
        let save = scratch.0.join("save.ron");
        let folder = slots_folder(&save);
        fs::create_dir_all(&folder).unwrap();
        for (name, unix_s) in [
            ("finished-a.ron", 20),
            ("finished-b.ron", 30),
            ("finished-c.ron", 10),
        ] {
            fs::write(folder.join(name), "a Month").unwrap();
            date_file(&folder.join(name), unix_s);
        }
        for other in ["save-1.txt", "autosave.txt", "finished-d.ron.tmp"] {
            fs::write(folder.join(other), "not a kept Month").unwrap();
        }

        let listed: Vec<_> = kept_months(&save)
            .into_iter()
            .map(|month| month.path)
            .collect();

        let newest_first = ["finished-b.ron", "finished-a.ron", "finished-c.ron"];
        assert_eq!(listed, newest_first.map(|name| folder.join(name)));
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

    #[test]
    fn rule_7_a_month_is_named_with_its_day_month_and_year() {
        let text = HomeText::builtin().unwrap();
        assert_eq!(
            row_names(&[written_at(DECEMBER_23)], &text),
            ["Finished Month, 23/12/2026"]
        );
    }

    #[test]
    fn rule_11_months_of_one_day_name_the_time_so_no_two_lines_are_equal() {
        let text = HomeText::builtin().unwrap();
        let months = [
            written_at(DECEMBER_23 + 3600),
            written_at(DECEMBER_23 + 20),
            written_at(DECEMBER_23),
            written_at(DECEMBER_23 - SECONDS_PER_DAY),
        ];

        assert_eq!(
            row_names(&months, &text),
            [
                "Finished Month, 23/12/2026, 15:05 UTC",
                "Finished Month, 23/12/2026, 14:05:27 UTC",
                "Finished Month, 23/12/2026, 14:05:07 UTC",
                "Finished Month, 22/12/2026",
            ]
        );
    }
}
