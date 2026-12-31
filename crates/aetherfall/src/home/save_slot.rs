//! Opening the one Home save at start (HA 3.16, 3.27; M13 Task 9): a new Month, the saved Month,
//! a new Month after a closed one (M14 Task 10, H15), or a new Month beside a save set aside
//! because it could not be loaded. Also the save's log lines and the write job the step hands to
//! the app's `SaveWriter`. No Bevy here.

use std::{
    fmt, fs, io,
    path::{Path, PathBuf},
    sync::Arc,
};

use af_cards::pack::SlicePack;
use af_home::{
    data::HomeData,
    save::{read_save, write_save_text},
    sim::{HomeSetup, HomeSim},
    time::HomeTick,
};

use super::save_folder::keep_name_of;

/// What opening the save found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opened {
    /// A new Month: `--new`, or no save file yet.
    New,
    /// The Month saved at `path`, whose state hashes to `hash`.
    Loaded { path: PathBuf, hash: u64 },
    /// The saved Month was closed, so a new Month began; the file is left as it is until the new
    /// Month's first save replaces it (H15, HA 3.16), which keeps the closed one first.
    NewAfterClosed,
    /// The save could not be gone on from for `reason`; it was renamed to `bad` and a new Month began.
    SetAside { bad: PathBuf, reason: String },
}

/// One save to write: the text and the tick and hash of the state it holds, so that the `saved`
/// line names the state written, not the state current when the write ends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveJob {
    pub path: PathBuf,
    pub text: String,
    pub tick: HomeTick,
    pub hash: u64,
    /// The rules of the game that writes: they tell what of the file before it can still be read.
    pub rules: Arc<HomeData>,
}

/// Why a save was not written. Either way the file holds what it held.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveError {
    /// The finished Month in the file could not be kept, so the file was not replaced.
    NotKept(String),
    /// The file itself was not written.
    NotWritten(String),
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotKept(cause) => write!(f, "the finished Month was not kept: {cause}"),
            Self::NotWritten(cause) => f.write_str(cause),
        }
    }
}

/// Opens Home on `pack` from the save at `path` when `want_continue`, else starts a new Month and
/// leaves the file alone. A closed Month is never opened again: its save starts the Month after it
/// and stays as it is. A save that cannot be read or loaded, or that no Month can follow, is never
/// loaded in part and never overwritten: it is renamed to `set_aside_path(path)` and a new home
/// begins.
///
/// # Errors
/// When the new Month cannot be set up, or a refused save cannot be renamed out of the way (it
/// would otherwise be overwritten at the next save point).
pub fn open_home(
    path: &Path,
    want_continue: bool,
    data: HomeData,
    setup: &HomeSetup,
    pack: Option<SlicePack>,
) -> Result<(HomeSim, Opened), String> {
    if !want_continue || !save_exists(path)? {
        return Ok((first_month(data, setup, pack)?, Opened::New));
    }
    go_on_from(path, data.clone(), setup, pack.clone()).or_else(|reason| {
        let bad = set_aside(path, &reason)?;
        let first = first_month(data, setup, pack)?;
        Ok((first, Opened::SetAside { bad, reason }))
    })
}

/// The Month saved at `path`, or the one after it when it is closed.
fn go_on_from(
    path: &Path,
    data: HomeData,
    setup: &HomeSetup,
    pack: Option<SlicePack>,
) -> Result<(HomeSim, Opened), String> {
    let saved = load(path, data.clone(), pack.clone())?;
    if !saved.ledger().closed {
        let (path, hash) = (path.to_owned(), saved.state_hash());
        return Ok((saved, Opened::Loaded { path, hash }));
    }
    let next = month_after(&saved, data, setup.clone(), pack)
        .map_err(|error| format!("no Month can follow save {}: {error}", path.display()))?;
    Ok((next, Opened::NewAfterClosed))
}

fn save_exists(path: &Path) -> Result<bool, String> {
    path.try_exists()
        .map_err(|error| format!("could not look for save {}: {error}", path.display()))
}

fn first_month(
    data: HomeData,
    setup: &HomeSetup,
    pack: Option<SlicePack>,
) -> Result<HomeSim, String> {
    HomeSim::new(data, setup, pack).map_err(|error| error.to_string())
}

/// The Month that follows `closed`, on its Age seed, with what it hands on; all else is `setup`'s.
/// Both ways into it, the summary's button and a start on a closed save, come through here.
///
/// # Errors
/// When `closed` is not closed, or `data` and `pack` have no Month for what it hands on.
pub fn month_after(
    closed: &HomeSim,
    data: HomeData,
    setup: HomeSetup,
    pack: Option<SlicePack>,
) -> Result<HomeSim, String> {
    let carried = closed
        .carried_over()
        .ok_or("the Month before the new one is not closed")?;
    let setup = HomeSetup {
        age_seed: closed.setup().age_seed,
        carried,
        ..setup
    };
    HomeSim::new(data, &setup, pack).map_err(|error| error.to_string())
}

fn load(path: &Path, data: HomeData, pack: Option<SlicePack>) -> Result<HomeSim, String> {
    let save = read_save(path)?;
    HomeSim::from_save(data, save, pack)
        .map_err(|error| format!("could not load save {}: {error}", path.display()))
}

fn set_aside(path: &Path, reason: &str) -> Result<PathBuf, String> {
    let bad = set_aside_path(path);
    fs::rename(path, &bad).map_err(|error| {
        format!(
            "{reason}; it could not be set aside as {}: {error}",
            bad.display()
        )
    })?;
    Ok(bad)
}

/// The first of `set_aside_names` that is free, so an earlier bad save is never overwritten.
pub fn set_aside_path(path: &Path) -> PathBuf {
    set_aside_names(path)
        .find(|candidate| !taken(candidate))
        .expect("an unbounded range has a free name")
}

/// `<stem>.bad.ron` beside `path`, then `<stem>.bad-2.ron`, `<stem>.bad-3.ron` and on.
fn set_aside_names(path: &Path) -> impl Iterator<Item = PathBuf> {
    let stem = path
        .file_stem()
        .map_or_else(|| "save".into(), |stem| stem.to_string_lossy());
    (1..).map(move |n| match n {
        1 => path.with_file_name(format!("{stem}.bad.ron")),
        n => path.with_file_name(format!("{stem}.bad-{n}.ron")),
    })
}

/// Keeps `text`, which the file at `path` holds, whole in a file named as a save set aside, and
/// gives that file. One that holds it already, from a try whose save was not written, is enough.
///
/// # Errors
/// When it is not safely on the disk: the file at `path` must then not be replaced.
pub fn keep_a_copy_aside(path: &Path, text: &str) -> Result<PathBuf, String> {
    let kept = set_aside_names(path)
        .take_while(|name| taken(name))
        .find(|name| fs::read(name).is_ok_and(|held| held == text.as_bytes()));
    let copy = match kept {
        Some(copy) => copy,
        None => {
            let copy = set_aside_path(path);
            write_save_text(&copy, text)?;
            copy
        }
    };
    keep_name_of(&copy).map_err(|error| format!("could not sync {}: {error}", copy.display()))?;
    Ok(copy)
}

/// The text of the save file at `path`; `None` where there is no file, or one that is no text.
///
/// # Errors
/// When the file may hold a save that cannot be looked at now.
pub fn text_at(path: &Path) -> Result<Option<String>, String> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if holds_no_save(error.kind()) => Ok(None),
        Err(error) => Err(format!("could not read save {}: {error}", path.display())),
    }
}

/// No file, no folder to hold one, or bytes that are no text.
fn holds_no_save(kind: io::ErrorKind) -> bool {
    matches!(
        kind,
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory | io::ErrorKind::InvalidData
    )
}

/// A name that exists, or whose existence cannot be checked, is not free.
fn taken(path: &Path) -> bool {
    !matches!(path.try_exists(), Ok(false))
}

/// The log line of a closed save that started a new Month.
pub const NEW_AFTER_CLOSED_LINE: &str = "Home: the saved Month was closed; a new Month begins";

/// "Home <tick>: saved <path> hash <16 hex>".
pub fn saved_line(tick: HomeTick, path: &Path, hash: u64) -> String {
    format!("Home {tick}: saved {} hash {hash:016x}", path.display())
}

/// "Home <tick>: loaded <path> hash <16 hex>".
pub fn loaded_line(tick: HomeTick, path: &Path, hash: u64) -> String {
    format!("Home {tick}: loaded {} hash {hash:016x}", path.display())
}

/// "Home <tick>: save failed <path>: <error>".
pub fn failed_line(tick: HomeTick, path: &Path, error: &str) -> String {
    format!("Home {tick}: save failed {}: {error}", path.display())
}

/// The log line of a finished write: `saved_line` or `failed_line`.
pub fn written_line(job: &SaveJob, result: &Result<(), SaveError>) -> String {
    match result {
        Ok(()) => saved_line(job.tick, &job.path, job.hash),
        Err(error) => failed_line(job.tick, &job.path, &error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use af_cards::pack::builtin_slice;
    use af_home::{
        command::HomeAction,
        ids::ProjectId,
        save::{SaveFile, save_text},
        testkit::{self, replay_events},
        time::dusk_of,
        trace::HomeLog,
    };
    use bevy::{
        ecs::schedule::{ScheduleLabel, SingleThreadedExecutor},
        prelude::*,
        ui_widgets::{Activate, ButtonPlugin},
    };

    use super::*;
    use crate::{
        AppState,
        home::{
            cards::NewMonthButton,
            driver::{HomeGame, SaveWriter},
            finished_months::kept_months,
            hud_alerts::HomeAlerts,
            unread_days::fixtures::{
                FINISHED_DAYS_UNREAD, PAST_DAYS_UNREAD, block_the_copy, with_unread_days,
                write_unread_days,
            },
        },
        tests::{Scratch, launch_app_with, logged_by},
        widgets::ui_fixtures::{
            SCREEN, add_ui_layout, load_theme_fonts, open_the_screen, rect_on_screen,
        },
    };

    const STAGED: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/home/saves");
    const FREE_USE_CLOSE_LOG: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../af_home/tests/fixtures/free_use_close.log"
    );

    fn setup() -> HomeSetup {
        HomeSetup::first_month(1)
    }

    fn data() -> HomeData {
        HomeData::builtin().unwrap()
    }

    /// The pack the app runs on with no `--pack`, which the staged saves are stamped with.
    fn installed() -> Option<SlicePack> {
        Some(builtin_slice().unwrap())
    }

    /// A scratch copy of the staged save `name`, so no test touches the committed file.
    fn staged_copy(scratch: &Scratch, name: &str) -> PathBuf {
        let path = scratch.0.join("save.ron");
        fs::copy(Path::new(STAGED).join(format!("{name}.ron")), &path).unwrap();
        path
    }

    fn edit_save(path: &Path, edit: impl FnOnce(&mut SaveFile)) {
        let mut save = read_save(path).unwrap();
        edit(&mut save);
        write_save_text(path, &save_text(&save)).unwrap();
    }

    #[test]
    fn continue_with_no_file_starts_new() {
        let scratch = Scratch::new("save-slot-missing");
        let path = scratch.0.join("save.ron");
        let (sim, opened) = open_home(&path, true, data(), &setup(), installed()).unwrap();
        assert_eq!(opened, Opened::New);
        assert_eq!(sim.tick(), 0);
        assert!(!path.exists());
    }

    #[test]
    fn continue_loads_the_save_with_its_hash() {
        let scratch = Scratch::new("save-slot-load");
        let path = staged_copy(&scratch, "say_people_win");
        let saved = read_save(&path).unwrap();
        let (sim, opened) = open_home(&path, true, data(), &setup(), installed()).unwrap();
        assert_eq!(
            opened,
            Opened::Loaded {
                path,
                hash: sim.state_hash()
            }
        );
        assert_eq!(sim.save().state, saved.state);
        assert_eq!(sim.save().setup, saved.setup);
        // A save from before there was a day book begins one today.
        assert_eq!(sim.day_book().from_day(), Some(sim.ledger().day));
        assert_eq!(sim.refused_day_book(), None);
    }

    #[test]
    fn a_damaged_save_is_set_aside_and_a_new_home_starts() {
        let scratch = Scratch::new("save-slot-damaged");
        let path = scratch.0.join("save.ron");
        fs::write(&path, "(format: 1, game:").unwrap();
        let (sim, opened) = open_home(&path, true, data(), &setup(), installed()).unwrap();
        assert!(matches!(
            opened,
            Opened::SetAside { ref bad, .. } if bad.ends_with("save.bad.ron") && bad.exists()
        ));
        assert!(!path.exists());
        assert_eq!(sim.tick(), 0);
        assert_eq!(
            fs::read_to_string(scratch.0.join("save.bad.ron")).unwrap(),
            "(format: 1, game:"
        );
    }

    #[test]
    fn the_game_starts_a_new_month_beside_a_save_that_reads_but_names_no_real_project() {
        let scratch = Scratch::new("save-slot-no-such-project");
        let path = staged_copy(&scratch, "board_day8");
        edit_save(&path, |save| {
            save.state.ledger.benches[0].project = Some(ProjectId(99));
        });
        let damaged = fs::read(&path).unwrap();

        let args = ["--home", "--home-save", path.to_str().unwrap()];
        let mut app = launch_app_with(&scratch, &args, |_| {});
        app.update();
        app.update();

        assert!(app.world().resource::<HomeGame>().sim.tick() <= 1);
        let bad = scratch.0.join("save.bad.ron");
        assert_eq!(fs::read(&bad).unwrap(), damaged);
        let notice = format!(
            "Your save could not be read and was kept as {}. A new Month has begun.",
            bad.display()
        );
        let alerts = app.world().resource::<HomeAlerts>().0.list();
        assert!(alerts.iter().any(|alert| alert.text == notice));
    }

    /// Writes the save of the running Month as a save point does.
    fn write_the_save(app: &mut App) -> Result<(), SaveError> {
        let job = app.world().resource::<HomeGame>().save_job();
        app.world_mut().resource_mut::<SaveWriter>().flush(job)
    }

    #[test]
    fn a_month_whose_past_days_cannot_be_read_goes_on_and_the_screen_says_so() {
        let scratch = Scratch::new("save-slot-unread-days");
        let path = scratch.0.join("save.ron");
        let old = write_unread_days(&path);

        let mut app = home_on_the_screen(&scratch, &path);
        assert!(is_on_the_screen(&mut app, PAST_DAYS_UNREAD));
        let sim = &app.world().resource::<HomeGame>().sim;
        assert_eq!((sim.tick(), sim.day()), (1_800, 8));
        assert_eq!(sim.day_book().from_day(), Some(8));
        // Nothing is written yet, so nothing is kept.
        let bad = scratch.0.join("save.bad.ron");
        assert!(!bad.exists());
        assert_eq!(fs::read(&path).unwrap(), old);

        write_the_save(&mut app).unwrap();
        assert_eq!(fs::read(&bad).unwrap(), old);
        let saved = read_save(&path).unwrap();
        assert_eq!(saved.day_book_misfit(&data()), None);
        write_the_save(&mut app).unwrap();
        assert!(!scratch.0.join("save.bad-2.ron").exists());
    }

    #[test]
    fn a_save_with_unread_days_is_not_replaced_while_it_cannot_be_kept() {
        let scratch = Scratch::new("save-slot-unread-days-blocked");
        let path = scratch.0.join("save.ron");
        let old = write_unread_days(&path);
        let mut app = home_on_the_screen(&scratch, &path);
        let block = block_the_copy(&scratch.0.join("save.bad.ron"));

        assert!(write_the_save(&mut app).is_err());
        assert_eq!(fs::read(&path).unwrap(), old);

        fs::remove_dir(block).unwrap();
        write_the_save(&mut app).unwrap();
        assert_eq!(fs::read(scratch.0.join("save.bad.ron")).unwrap(), old);
    }

    /// Whether the app alerted, in either of the two ways, that a list of days could not be read.
    fn told_of_unread_days(app: &App) -> bool {
        let alerts = app.world().resource::<HomeAlerts>().0.list();
        alerts
            .iter()
            .any(|alert| [PAST_DAYS_UNREAD, FINISHED_DAYS_UNREAD].contains(&alert.text.as_str()))
    }

    #[test]
    fn a_save_from_before_there_was_a_list_of_past_days_raises_no_alert() {
        let scratch = Scratch::new("save-slot-no-days");
        let path = staged_copy(&scratch, "board_day8");
        let app = home_on_the_screen(&scratch, &path);
        assert!(!told_of_unread_days(&app));
    }

    #[test]
    fn a_month_whose_past_days_can_be_read_keeps_them_and_raises_no_alert() {
        let scratch = Scratch::new("save-slot-read-days");
        let path = scratch.0.join("save.ron");
        let mut month = testkit::home_with(data(), setup(), installed());
        testkit::start_day1(&mut month);
        testkit::run_to_tick(&mut month, dusk_of(5));
        assert_eq!(month.day_book().pages().len(), 5);
        write_save_text(&path, &save_text(&month.save())).unwrap();

        let app = home_on_the_screen(&scratch, &path);
        let sim = &app.world().resource::<HomeGame>().sim;
        assert_eq!(sim.day_book(), month.day_book());
        assert!(!told_of_unread_days(&app));
    }

    /// Runs what opening a save does on the calling thread, where `logged_by` listens.
    fn open_on_this_thread(app: &mut App) {
        for schedule in [StateTransition.intern(), OnEnter(AppState::Home).intern()] {
            app.edit_schedule(schedule, |schedule| {
                schedule.set_executor(SingleThreadedExecutor::new());
            });
        }
    }

    #[test]
    fn the_log_names_the_line_that_cannot_be_read_when_the_save_is_opened_and_when_it_is_kept() {
        let scratch = Scratch::new("save-slot-unread-days-log");
        let path = scratch.0.join("save.ron");
        write_unread_days(&path);
        let args = ["--home", "--home-save", path.to_str().unwrap()];

        let log = logged_by(&scratch, || {
            let mut app = launch_app_with(&scratch, &args, open_on_this_thread);
            frames(&mut app, 2);
            write_the_save(&mut app).unwrap();
        });

        let (path, kept) = (path.display(), scratch.0.join("save.bad.ron"));
        let reason =
            "the day book names, at line 2 of day 8, event flood, which this game does not have";
        let opened = format!("Home: {path}: {reason}; the past days begin again today");
        let kept = format!("Home: {path} was kept as {}: {reason}", kept.display());
        assert_eq!(log.matches(&opened).count(), 1, "{log}");
        assert_eq!(log.matches(&kept).count(), 1, "{log}");
    }

    #[test]
    fn a_closed_month_with_unread_days_is_kept_once_when_the_next_month_is_saved() {
        let scratch = Scratch::new("save-slot-closed-unread-days");
        let (path, closed) = closed_staged_month(&scratch);
        write_save_text(&path, &save_text(&with_unread_days(closed.save()))).unwrap();
        let old = fs::read(&path).unwrap();

        let mut app = home_on_the_screen(&scratch, &path);
        assert!(!told_of_unread_days(&app));
        write_the_save(&mut app).unwrap();

        let finished = kept_months(&path);
        assert_eq!(finished.len(), 1);
        assert_eq!(fs::read(&finished[0].path).unwrap(), old);
        assert!(!scratch.0.join("save.bad.ron").exists());
        assert!(!read_save(&path).unwrap().state.ledger.closed);
    }

    /// The staged `free_use_d46` closed, and the save it is written to.
    fn closed_staged_month(scratch: &Scratch) -> (PathBuf, HomeSim) {
        let path = staged_copy(scratch, "free_use_d46");
        let mut month = load(&path, data(), installed()).unwrap();
        testkit::act_accepted(&mut month, HomeAction::CloseMonth);
        write_save_text(&path, &save_text(&month.save())).unwrap();
        (path, month)
    }

    /// The Month after the staged `free_use_d46`, saved at `path` with an event no game has.
    fn save_a_second_month_with_an_unknown_event(scratch: &Scratch) -> PathBuf {
        let (path, first) = closed_staged_month(scratch);
        let second = testkit::month_after(&first);
        write_save_text(&path, &save_text(&second.save())).unwrap();
        edit_save(&path, |save| {
            let days = save.setup.event_days.as_mut().expect("drawn days");
            days[0].id = "flood".into();
        });
        path
    }

    fn frames(app: &mut App, count: u32) {
        for _ in 0..count {
            app.update();
        }
    }

    fn is_on_the_screen(app: &mut App, words: &str) -> bool {
        let world = app.world_mut();
        let mut texts = world.query::<(Entity, &Text, &InheritedVisibility)>();
        let shown = texts
            .iter(world)
            .filter(|(_, text, seen)| text.0 == words && seen.get());
        let shown: Vec<Entity> = shown.map(|(text, ..)| text).collect();
        let screen = Rect::from_corners(Vec2::ZERO, SCREEN.as_vec2());
        shown.into_iter().any(|text| {
            let words = rect_on_screen(app, text);
            !words.is_empty() && screen.contains(words.min) && screen.contains(words.max)
        })
    }

    /// Live Home started on the save at `path`, on a laid-out screen.
    fn home_on_the_screen(scratch: &Scratch, path: &Path) -> App {
        let args = ["--home", "--home-save", path.to_str().unwrap()];
        let mut app = launch_app_with(scratch, &args, |app| {
            add_ui_layout(app);
            app.add_plugins(ButtonPlugin);
        });
        frames(&mut app, 2);
        open_the_screen(&mut app);
        load_theme_fonts(&mut app);
        frames(&mut app, 4);
        app
    }

    /// The save at `path` is kept byte for byte, a new home begins, and the screen says where the
    /// save is.
    fn assert_set_aside_and_told(scratch: &Scratch, path: &Path) {
        let refused = fs::read(path).unwrap();

        let mut app = home_on_the_screen(scratch, path);

        let bad = scratch.0.join("save.bad.ron");
        assert_eq!(fs::read(&bad).unwrap(), refused);
        let sim = &app.world().resource::<HomeGame>().sim;
        assert!(sim.tick() <= 1 && sim.setup().carried.is_nothing());
        let line = format!(
            "Your save could not be read and was kept as {}. A new Month has begun.",
            bad.display()
        );
        assert!(is_on_the_screen(&mut app, &line), "{line}");
    }

    #[test]
    fn a_refused_later_month_is_kept_whole_and_the_screen_says_where() {
        let scratch = Scratch::new("save-slot-later-month-refused");
        let path = save_a_second_month_with_an_unknown_event(&scratch);
        assert_set_aside_and_told(&scratch, &path);
    }

    #[test]
    fn a_closed_month_with_a_use_built_twice_is_kept_whole_and_the_screen_says_where() {
        let scratch = Scratch::new("save-slot-closed-use-twice");
        let (path, _) = closed_staged_month(&scratch);
        edit_save(&path, |save| {
            let built = &mut save.state.ledger.built;
            built.push(built[0].clone());
        });
        assert_set_aside_and_told(&scratch, &path);
    }

    /// Makes `save` one that had every event there is, so that the next Month has none to draw.
    fn answer_every_event(save: &mut SaveFile) {
        let answers = data().events.into_iter().map(|event| {
            let choice = event.choices[0].id.clone();
            (event.id, choice)
        });
        save.state.ledger.events_done = answers.collect();
    }

    #[test]
    fn a_closed_month_that_no_month_can_follow_is_kept_whole_and_the_screen_says_where() {
        let scratch = Scratch::new("save-slot-no-month-follows");
        let (path, _) = closed_staged_month(&scratch);
        edit_save(&path, answer_every_event);
        assert_set_aside_and_told(&scratch, &path);
    }

    /// The button of the summary, which is on the screen.
    fn new_month_button(app: &mut App) -> Entity {
        let world = app.world_mut();
        let mut buttons = world.query_filtered::<Entity, With<NewMonthButton>>();
        buttons.single(world).expect("the summary's button")
    }

    #[test]
    fn the_button_says_on_the_screen_why_no_new_month_begins_and_the_closed_one_stays() {
        let scratch = Scratch::new("save-slot-button-refused");
        let path = staged_copy(&scratch, "free_use_d46");
        edit_save(&path, answer_every_event);
        let mut app = home_on_the_screen(&scratch, &path);
        let mut game = app.world_mut().resource_mut::<HomeGame>();
        game.outbox.push(HomeAction::CloseMonth);
        frames(&mut app, 4);
        let closed = app.world().resource::<HomeGame>().sim.state_hash();

        let button = new_month_button(&mut app);
        app.world_mut().trigger(Activate { entity: button });
        frames(&mut app, 4);

        let sim = &app.world().resource::<HomeGame>().sim;
        assert!(sim.ledger().closed);
        assert_eq!(sim.state_hash(), closed);
        assert_eq!(new_month_button(&mut app), button);
        let line = "No new Month can begin: the events of the last Month leave none for days 37 to 41 of the new one. The finished Month stays.";
        assert!(is_on_the_screen(&mut app, line));
        assert!(!scratch.0.join("save.bad.ron").exists());
    }

    #[test]
    fn a_save_from_other_rules_that_still_fit_is_loaded_and_left_as_it_was() {
        let scratch = Scratch::new("save-slot-other-rules");
        let path = staged_copy(&scratch, "gate_planet");
        edit_save(&path, |save| save.data_hash ^= 1);
        let before = fs::read(&path).unwrap();
        let saved = read_save(&path).unwrap();
        let (sim, opened) = open_home(&path, true, data(), &setup(), installed()).unwrap();
        assert_eq!(
            opened,
            Opened::Loaded {
                path: path.clone(),
                hash: sim.state_hash()
            }
        );
        assert_eq!(sim.save().state, saved.state);
        assert_eq!(fs::read(&path).unwrap(), before);
        assert!(!scratch.0.join("save.bad.ron").exists());
    }

    #[test]
    fn a_save_the_rules_do_not_fit_is_set_aside_naming_why() {
        let scratch = Scratch::new("save-slot-misfit");
        let path = staged_copy(&scratch, "gate_planet");
        edit_save(&path, |save| {
            save.data_hash ^= 1;
            save.state.ledger.marks.insert("Lost Mark".into());
        });
        let (_, opened) = open_home(&path, true, data(), &setup(), installed()).unwrap();
        let Opened::SetAside { reason, .. } = opened else {
            panic!("expected the save set aside, got {opened:?}");
        };
        assert!(reason.contains("the save holds Mark Lost Mark"), "{reason}");
        assert!(reason.contains(&path.display().to_string()), "{reason}");
    }

    #[test]
    fn a_save_from_another_pack_is_set_aside_naming_both() {
        let scratch = Scratch::new("save-slot-other-pack");
        let path = scratch.0.join("save.ron");
        let (sim, _) = open_home(&path, false, data(), &setup(), None).unwrap();
        write_save_text(&path, &save_text(&sim.save())).unwrap();
        let (sim, opened) = open_home(&path, true, data(), &setup(), installed()).unwrap();
        let Opened::SetAside { reason, .. } = opened else {
            panic!("expected the save set aside, got {opened:?}");
        };
        let installed = installed().unwrap().stamp();
        assert!(
            reason.contains("pack none") && reason.contains(&installed.content_hash),
            "{reason}"
        );
        assert_eq!(sim.ledger().pack, Some(installed));
    }

    #[test]
    fn a_second_bad_save_does_not_overwrite_the_first() {
        let scratch = Scratch::new("save-slot-second-bad");
        let path = scratch.0.join("save.ron");
        fs::write(scratch.0.join("save.bad.ron"), "first").unwrap();
        fs::write(&path, "second").unwrap();
        let (_, opened) = open_home(&path, true, data(), &setup(), installed()).unwrap();
        assert!(matches!(
            opened,
            Opened::SetAside { ref bad, .. } if bad.ends_with("save.bad-2.ron")
        ));
        assert_eq!(
            fs::read_to_string(scratch.0.join("save.bad.ron")).unwrap(),
            "first"
        );
        assert_eq!(
            fs::read_to_string(scratch.0.join("save.bad-2.ron")).unwrap(),
            "second"
        );
        assert_eq!(set_aside_path(&path), scratch.0.join("save.bad-3.ron"));
    }

    #[test]
    fn open_home_on_a_closed_save_starts_a_new_month() {
        let scratch = Scratch::new("save-slot-closed");
        let path = scratch.0.join("save.ron");
        write_save_text(&path, &save_text(&closed_month().save())).unwrap();
        let before = fs::read_to_string(&path).unwrap();
        let (sim, opened) = open_home(&path, true, data(), &setup(), None).unwrap();
        assert_eq!(opened, Opened::NewAfterClosed);
        assert_eq!((sim.tick(), sim.day(), sim.month().get()), (0, 1, 2));
        assert_eq!(sim.setup().carried, closed_month().carried_over().unwrap());
        assert!(!sim.ledger().closed);
        assert_eq!(fs::read_to_string(&path).unwrap(), before);
        assert!(!scratch.0.join("save.bad.ron").exists());
    }

    #[test]
    fn no_month_follows_one_that_is_still_running() {
        let running = testkit::home();
        let refused = month_after(&running, data(), setup(), None).err();
        assert_eq!(
            refused.as_deref(),
            Some("the Month before the new one is not closed")
        );
    }

    /// `free_use_close` replayed to its close (M14 Task 8): the Month closed at tick 10,801.
    fn closed_month() -> HomeSim {
        let text = fs::read_to_string(FREE_USE_CLOSE_LOG).unwrap();
        let log = HomeLog::from_text(&text).unwrap();
        let (sim, _) = replay_events(&log, dusk_of(46));
        assert!(sim.ledger().closed);
        sim
    }

    #[test]
    fn new_ignores_an_existing_save_and_does_not_touch_it() {
        let scratch = Scratch::new("save-slot-new");
        let path = staged_copy(&scratch, "say_people_win");
        let before = fs::read_to_string(&path).unwrap();
        let (sim, opened) = open_home(&path, false, data(), &setup(), installed()).unwrap();
        assert_eq!(opened, Opened::New);
        assert_eq!(sim.tick(), 0);
        assert_eq!(fs::read_to_string(&path).unwrap(), before);
        assert!(!scratch.0.join("save.bad.ron").exists());
    }

    #[test]
    fn the_log_lines_carry_the_tick_the_path_and_the_hash() {
        assert_eq!(
            saved_line(3600, Path::new("/s.ron"), 0xAB),
            "Home 3600: saved /s.ron hash 00000000000000ab"
        );
        assert_eq!(
            loaded_line(3601, Path::new("/s.ron"), 0xAB),
            "Home 3601: loaded /s.ron hash 00000000000000ab"
        );
        assert_eq!(
            failed_line(240, Path::new("/s.ron"), "disk full"),
            "Home 240: save failed /s.ron: disk full"
        );
    }
}
