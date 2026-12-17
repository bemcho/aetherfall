//! The player's save slots: the Save and the Load window over Pause, and the way from a chosen save
//! to its Month. The slots lie beside Home's one save file, which `driver`'s `SaveWriter` keeps and
//! the Load window offers as the autosave.

use std::{
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

use af_home::{
    save::{SaveFile, read_save},
    sim::HomeSim,
};
use bevy::{ecs::system::SystemParam, prelude::*};
use gt_save::{
    AutosaveHold, LoadFailed, LoadFrom, Loaded, RonCodec, SaveCodec, SaveFailed, SavePlugin,
    SaveSlots, SaveTo, Saved, Slot, SlotEntry, SlotRow, save_rows,
};
use gt_settings::{
    Asked, Dialog, DialogChoice, DialogChosen, DialogDefaults, DialogRow, DialogStyle,
    DialogSystems, Question,
};

use super::{
    HomeMode,
    driver::{ChosenMonth, HomeGame, HomeLook, HomePack, HomeReplay, SaveWriter},
    save_slot::saved_line,
    text::{HomeText, phase_name},
};
use crate::{
    AppState, GAME_ID,
    pause::MatchPhase,
    text::{PAUSE_LOAD, PAUSE_SAVE},
};

/// How many slots the player saves into.
const PLAYER_SLOTS: u8 = 6;

const MINUTE: u64 = 60;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;

/// Adds the slots and their windows to a live Home that writes its save.
pub(super) fn add_saved_games(app: &mut App) {
    let folder = slots_folder(&app.world().resource::<HomeGame>().save_path);
    let mut slots = SavePlugin::new(GAME_ID, RonCodec, month_as_it_stands, AppState::Home);
    slots.player_slots = PLAYER_SLOTS;
    app.add_plugins(slots.with_dir(folder))
        // `SaveWriter` writes the save on quitting.
        .init_resource::<AutosaveHold>()
        .add_message::<DialogChosen>()
        .add_systems(
            Update,
            (
                act_on_the_choice.run_if(any_with_component::<SlotWindow>),
                open_the_loaded_month.run_if(on_message::<Loaded<SaveFile>>),
                show_the_outcome.run_if(in_state(AppState::Home)),
            )
                .chain()
                .after(DialogSystems::Input)
                .before(DialogSystems::Draw),
        );
}

/// The slots' folder beside the save file in use and named after it, so the slots of a playtest's
/// own save file are never the player's.
fn slots_folder(save_path: &Path) -> PathBuf {
    let mut name = save_path.file_stem().unwrap_or_default().to_os_string();
    name.push("-slots");
    save_path.with_file_name(name)
}

fn month_as_it_stands(world: &mut World) -> Option<SaveFile> {
    Some(world.get_resource::<HomeGame>()?.sim.save())
}

/// What a slot window is open for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SlotList {
    Save,
    Load,
}

impl SlotList {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Save => PAUSE_SAVE,
            Self::Load => PAUSE_LOAD,
        }
    }
}

/// Why the player cannot save now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NoSaving {
    Battle,
    RockCity,
    Replay,
    ClosedMonth,
}

impl NoSaving {
    fn text_key(self) -> &'static str {
        match self {
            Self::Battle => "saves.not_in_battle",
            Self::RockCity => "saves.not_in_rock_city",
            Self::Replay => "saves.not_in_replay",
            Self::ClosedMonth => "saves.not_after_the_close",
        }
    }
}

/// What Pause offers of the slots, and its hint when it does not offer both lists.
pub(crate) struct SaveOffer {
    no_saving: Option<NoSaving>,
    pub(crate) hint: String,
}

impl SaveOffer {
    /// A closed Month cannot be saved, but another one can be loaded in its place.
    pub(crate) fn enables(&self, list: SlotList) -> bool {
        match self.no_saving {
            None => true,
            Some(NoSaving::ClosedMonth) => list == SlotList::Load,
            Some(NoSaving::Battle | NoSaving::RockCity | NoSaving::Replay) => false,
        }
    }
}

pub(crate) fn saves_on_offer(
    state: Res<State<AppState>>,
    mode: Res<HomeMode>,
    replay: Option<Res<HomeReplay>>,
    game: Option<Res<HomeGame>>,
    look: Res<HomeLook>,
) -> SaveOffer {
    let no_saving = if *state.get() != AppState::Home {
        Some(NoSaving::Battle)
    } else if *mode == HomeMode::RockCity {
        Some(NoSaving::RockCity)
    } else if replay.is_some() {
        Some(NoSaving::Replay)
    } else if game.is_some_and(|game| game.sim.ledger().closed) {
        Some(NoSaving::ClosedMonth)
    } else {
        None
    };
    SaveOffer {
        no_saving,
        hint: no_saving.map_or_else(String::new, |reason| {
            look.text.line(reason.text_key()).to_owned()
        }),
    }
}

/// A slot window, with the slot of each of its rows.
#[derive(Component, Debug)]
struct SlotWindow {
    list: SlotList,
    slots: Vec<Slot>,
}

/// Run it after `DialogSystems::Keys`, or the Enter that opens the window also picks its first row.
pub(crate) fn open_slot_window(
    In(list): In<SlotList>,
    saved: SavedGames,
    defaults: Res<DialogDefaults>,
    mut commands: Commands,
) {
    commands.spawn((
        saved.window(list),
        window_style(&defaults.0),
        DespawnOnExit(MatchPhase::PauseMenu),
    ));
}

/// The theme's dialog over the Pause menu, with names in a column, and low rows so that the
/// autosave, all slots and the delete button fit a window 400 px high.
fn window_style(theme: &DialogStyle) -> DialogStyle {
    let mut style = theme.clone();
    style.z += 1;
    style.panel.width = px(660);
    style.panel.padding = UiRect::axes(px(24), px(12));
    style.list.margin.top = px(8);
    style.list.row_gap = px(4);
    style.list.flex_wrap = FlexWrap::NoWrap;
    style.list.justify_content = JustifyContent::FlexStart;
    style.row.min_height = px(30);
    style.buttons.margin.top = px(8);
    style.name = Some(Node {
        width: px(72),
        flex_shrink: 0.0,
        ..default()
    });
    style
}

/// A save that was read, and when it was written.
#[derive(Clone)]
struct StoredSave {
    file: SaveFile,
    written: Option<SystemTime>,
}

impl StoredSave {
    fn from_slot(entry: SlotEntry) -> Result<Self, String> {
        let text = entry.text.ok_or("the file cannot be read")?;
        Ok(Self {
            file: RonCodec.decode(&text)?,
            written: entry.modified,
        })
    }

    fn from_autosave(path: &Path) -> Result<Self, String> {
        Ok(Self {
            file: read_save(path)?,
            written: fs::metadata(path).and_then(|file| file.modified()).ok(),
        })
    }
}

/// Why a save cannot be loaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Refusal {
    Unreadable,
    OtherPack,
    OtherRules,
    Closed,
}

impl Refusal {
    fn text_key(self) -> &'static str {
        match self {
            Self::Unreadable => "saves.refused.unreadable",
            Self::OtherPack => "saves.refused.other_pack",
            Self::OtherRules => "saves.refused.other_rules",
            Self::Closed => "saves.refused.closed",
        }
    }
}

/// The saves as they lie on the disk, and what the windows tell of them.
#[derive(SystemParam)]
pub(crate) struct SavedGames<'w> {
    slots: Res<'w, SaveSlots>,
    game: Res<'w, HomeGame>,
    pack: Res<'w, HomePack>,
    look: Res<'w, HomeLook>,
}

impl SavedGames<'_> {
    fn window(&self, list: SlotList) -> (SlotWindow, Dialog) {
        let rows = self.rows(list);
        let hint = match list {
            SlotList::Save => "saves.save_hint",
            SlotList::Load if rows.is_empty() => "saves.none",
            SlotList::Load => "saves.load_hint",
        };
        let dialog = Dialog {
            title: list.label().into(),
            hint: self.words(hint),
            rows: rows.iter().map(|row| self.dialog_row(list, row)).collect(),
            delete_button: Some(self.words("saves.delete")),
            ..default()
        };
        let slots = rows.iter().map(SlotRow::slot).collect();
        (SlotWindow { list, slots }, dialog)
    }

    /// Reads the disk again for an open window, whose hint then is the line `failure`, if any.
    fn refresh(&self, window: &mut SlotWindow, dialog: &mut Dialog, failure: Option<&str>) {
        (*window, *dialog) = self.window(window.list);
        if let Some(key) = failure {
            dialog.hint = self.words(key);
        }
    }

    fn rows(&self, list: SlotList) -> Vec<SlotRow<StoredSave>> {
        let listed: Vec<_> = self
            .slots
            .list()
            .into_iter()
            .map(|entry| {
                (
                    entry.slot,
                    readable(entry.slot, StoredSave::from_slot(entry)),
                )
            })
            .collect();
        let slots = save_rows(PLAYER_SLOTS, &listed);
        match list {
            SlotList::Save => slots,
            SlotList::Load => {
                let used = slots
                    .into_iter()
                    .filter(|row| !matches!(row, SlotRow::Empty(_)));
                self.autosave_row().into_iter().chain(used).collect()
            }
        }
    }

    fn autosave_row(&self) -> Option<SlotRow<StoredSave>> {
        let path = &self.game.save_path;
        if matches!(path.try_exists(), Ok(false)) {
            return None;
        }
        let slot = Slot::Autosave;
        let stored = readable(slot, StoredSave::from_autosave(path));
        Some(SlotRow::Saved(slot, stored))
    }

    fn dialog_row(&self, list: SlotList, row: &SlotRow<StoredSave>) -> DialogRow {
        let slot = row.slot();
        let name = self.slot_name(slot);
        let stored = match row {
            SlotRow::Empty(_) => {
                return DialogRow {
                    detail: self.words("saves.empty"),
                    ..DialogRow::new(name)
                };
            }
            SlotRow::Saved(_, stored) => stored.as_ref(),
            SlotRow::Continue(stored, _) => Some(stored),
        };
        let contents = self.contents(stored);
        DialogRow {
            enabled: list == SlotList::Save || contents.is_ok(),
            detail: contents.unwrap_or_else(|refusal| self.words(refusal.text_key())),
            confirm: Some(match list {
                SlotList::Save => self.ask_save(&name),
                SlotList::Load => self.ask_load(slot),
            }),
            delete: (slot != Slot::Autosave).then(|| self.ask_delete(&name)),
            name,
        }
    }

    /// "Month 1, day 19, Dawn, 12 minutes ago".
    fn contents(&self, stored: Option<&StoredSave>) -> Result<String, Refusal> {
        let stored = stored.ok_or(Refusal::Unreadable)?;
        let sim = self.month_in(stored.file.clone())?;
        let text = &self.look.text;
        let date = sim.data().calendar.date_of(sim.day());
        let month = text
            .line("saves.month")
            .replace("{month}", &date.month.to_string())
            .replace("{day}", &date.day.to_string())
            .replace("{phase}", phase_name(text, sim.phase()))
            .replace("{age}", &age_line(stored.written, SystemTime::now(), text));
        Ok(if stored.file.made_with_other_rules(sim.data()) {
            text.line("saves.earlier_rules").replace("{month}", &month)
        } else {
            month
        })
    }

    /// The Month of `file` on the running game's data and pack. A closed Month is never opened.
    fn month_in(&self, file: SaveFile) -> Result<HomeSim, Refusal> {
        let pack = self.pack.installed();
        let saved_on = file.state.ledger.pack.as_ref();
        let same_pack = saved_on.map(|stamp| &stamp.content_hash)
            == pack.as_ref().map(|pack| &pack.pack.content_hash);
        let data = self.game.sim.data().clone();
        let sim = HomeSim::from_save(data, file, pack).map_err(|error| {
            warn!("Home: a save cannot be loaded: {error}");
            if same_pack {
                Refusal::OtherRules
            } else {
                Refusal::OtherPack
            }
        })?;
        if sim.ledger().closed {
            return Err(Refusal::Closed);
        }
        Ok(sim)
    }

    fn path_of(&self, slot: Slot) -> PathBuf {
        match slot {
            Slot::Autosave => self.game.save_path.clone(),
            Slot::Player(_) => slots_folder(&self.game.save_path).join(slot.file_name()),
        }
    }

    fn slot_name(&self, slot: Slot) -> String {
        match slot {
            Slot::Autosave => self.words("saves.autosave"),
            Slot::Player(n) => self.words("saves.slot").replace("{n}", &n.to_string()),
        }
    }

    fn ask_save(&self, name: &str) -> Question {
        Question {
            text: self.words("saves.ask_save").replace("{save}", name),
            hint: self.words("saves.ask_save_hint"),
            yes: self.words("saves.save"),
            no: self.words("saves.cancel"),
        }
    }

    /// Home goes on saving to the autosave, so loading a slot gives up the Month that lies there.
    fn ask_load(&self, slot: Slot) -> Question {
        let lost = self.words("saves.ask_load_hint");
        let hint = match slot {
            Slot::Autosave => lost,
            Slot::Player(_) => format!("{lost} {}", self.words("saves.autosave_follows")),
        };
        Question {
            text: self.words("saves.ask_load"),
            hint,
            yes: self.words("saves.load"),
            no: self.words("saves.cancel"),
        }
    }

    fn ask_delete(&self, name: &str) -> Question {
        Question {
            text: self.words("saves.ask_delete").replace("{save}", name),
            hint: self.words("saves.ask_delete_hint"),
            yes: self.words("saves.delete"),
            no: self.words("saves.cancel"),
        }
    }

    /// Deletes the save in `slot`, or gives the key of the line that says it is still there.
    fn delete(&self, slot: Slot) -> Result<(), &'static str> {
        self.slots.delete(slot).map_err(|error| {
            warn!("Home: the save in {slot:?} was not deleted: {error}");
            "saves.delete_failed"
        })
    }

    fn words(&self, key: &str) -> String {
        self.look.text.line(key).to_owned()
    }
}

fn readable(slot: Slot, stored: Result<StoredSave, String>) -> Option<StoredSave> {
    stored
        .inspect_err(|error| warn!("Home: the save in {slot:?} cannot be read: {error}"))
        .ok()
}

/// "just now", "12 minutes ago"; a file with no date, or one dated after `now`, has no age.
fn age_line(written: Option<SystemTime>, now: SystemTime, text: &HomeText) -> String {
    let Some(age) = written.and_then(|written| now.duration_since(written).ok()) else {
        return text.line("saves.age.unknown").to_owned();
    };
    let seconds = age.as_secs();
    let (one, many, count) = match seconds {
        0..MINUTE => return text.line("saves.age.now").to_owned(),
        MINUTE..HOUR => ("saves.age.minute", "saves.age.minutes", seconds / MINUTE),
        HOUR..DAY => ("saves.age.hour", "saves.age.hours", seconds / HOUR),
        _ => ("saves.age.day", "saves.age.days", seconds / DAY),
    };
    let key = if count == 1 { one } else { many };
    text.line(key).replace("{n}", &count.to_string())
}

/// The saves and loads a window asks for. The plugin's `LoadFrom` reads the slots only, so the
/// autosave is read here and answered with the plugin's own messages.
#[derive(SystemParam)]
struct SlotRequests<'w> {
    saves: MessageWriter<'w, SaveTo>,
    loads: MessageWriter<'w, LoadFrom>,
    loaded: MessageWriter<'w, Loaded<SaveFile>>,
    load_failed: MessageWriter<'w, LoadFailed>,
}

impl SlotRequests<'_> {
    fn pick(&mut self, list: SlotList, slot: Slot, autosave: &Path) {
        match (list, slot) {
            (SlotList::Save, slot) => {
                self.saves.write(SaveTo(slot));
            }
            (SlotList::Load, Slot::Autosave) => self.load_the_autosave(autosave),
            (SlotList::Load, slot) => {
                self.loads.write(LoadFrom(slot));
            }
        }
    }

    fn load_the_autosave(&mut self, path: &Path) {
        let slot = Slot::Autosave;
        match read_save(path) {
            Ok(data) => {
                self.loaded.write(Loaded { slot, data });
            }
            Err(error) => {
                warn!("Home: the autosave was not loaded: {error}");
                self.load_failed.write(LoadFailed { slot, error });
            }
        }
    }
}

fn act_on_the_choice(
    mut choices: MessageReader<DialogChosen>,
    saved: SavedGames,
    mut windows: Query<(&mut SlotWindow, &mut Dialog)>,
    mut requests: SlotRequests,
    mut commands: Commands,
) {
    for DialogChosen { dialog, choice } in choices.read() {
        let Ok((mut window, mut contents)) = windows.get_mut(*dialog) else {
            continue;
        };
        match *choice {
            DialogChoice::Row(row)
            | DialogChoice::Answer {
                row,
                asked: Asked::Pick,
                yes: true,
            } => requests.pick(window.list, window.slots[row], &saved.game.save_path),
            DialogChoice::Answer {
                row,
                asked: Asked::Delete,
                yes: true,
            } => {
                let failure = saved.delete(window.slots[row]).err();
                saved.refresh(&mut window, &mut contents, failure);
            }
            DialogChoice::Answer { yes: false, .. } => {}
            DialogChoice::Back => commands.entity(*dialog).despawn(),
        }
    }
}

/// Enters Home again on the Month of a save that was read. A refused save changes nothing but the
/// window's hint.
fn open_the_loaded_month(
    mut loaded: MessageReader<Loaded<SaveFile>>,
    saved: SavedGames,
    mut writer: ResMut<SaveWriter>,
    mut next_state: ResMut<NextState<AppState>>,
    mut next_phase: ResMut<NextState<MatchPhase>>,
    mut load_failed: MessageWriter<LoadFailed>,
    mut commands: Commands,
) {
    let Some(Loaded { slot, data }) = loaded.read().last() else {
        return;
    };
    match saved.month_in(data.clone()) {
        Ok(sim) => {
            // A save still queued is of the Month the player leaves.
            writer.settle();
            let path = saved.path_of(*slot);
            commands.insert_resource(ChosenMonth { sim, path });
            next_state.set(AppState::Home);
            next_phase.set(MatchPhase::Running);
        }
        Err(refusal) => {
            let (slot, error) = (*slot, saved.words(refusal.text_key()));
            warn!("Home: the save in {slot:?} was not loaded: {error}");
            load_failed.write(LoadFailed { slot, error });
        }
    }
}

/// Logs a written slot and shows in the open window what became of a save or a load. Why one failed
/// is already in the log.
fn show_the_outcome(
    mut written: MessageReader<Saved>,
    mut save_failed: MessageReader<SaveFailed>,
    mut load_failed: MessageReader<LoadFailed>,
    saved: SavedGames,
    mut windows: Query<(&mut SlotWindow, &mut Dialog)>,
) {
    let nothing_written = written.is_empty();
    for Saved(slot) in written.read() {
        let sim = &saved.game.sim;
        let path = saved.path_of(*slot);
        info!("{}", saved_line(sim.tick(), &path, sim.state_hash()));
    }
    let not_saved = save_failed.read().map(|_| "saves.save_failed");
    let not_loaded = load_failed.read().map(|_| "saves.load_failed");
    let failure = not_saved.chain(not_loaded).last();
    if nothing_written && failure.is_none() {
        return;
    }
    for (mut window, mut dialog) in &mut windows {
        saved.refresh(&mut window, &mut dialog, failure);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use af_cards::pack::builtin_slice;
    use af_home::{
        command::{HomeAction, Prompt},
        data::HomeData,
        rate::HomeSpeed,
        save::write_save,
        sim::HomeSetup,
        testkit::{act, home_with, run_to_tick, start_day1},
        time::{HomeTick, dawn_of},
    };
    use bevy::{camera::RenderTarget, ui::IsDefaultUiCamera, ui_widgets::ButtonPlugin};
    use gt_settings::{DialogCursor, DialogPanel, DialogRowNode, PauseMenu};

    use super::*;
    use crate::{
        home::{
            cards::{FreeUseLater, card_homes::free_use_sim},
            hud::{FlyQueue, HomeHud},
            hud_alerts::HomeAlerts,
            hud_model::{Alert, AlertKind},
            input::PreviousSpeed,
            layout::Place,
            pick::HomeSelection,
            reach_tick,
        },
        tests::{Scratch, app as battle_app, launch_app_with, tap},
        widgets::ui_fixtures::{add_ui_layout, load_theme_fonts, rect_on_screen},
    };

    const STAGED: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/home/saves");
    const REPLAY_LOG: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../af_home/tests/fixtures/long_count_day10.log"
    );
    const FIRST: Slot = Slot::Player(1);
    const SECOND: Slot = Slot::Player(2);
    const THIRD: Slot = Slot::Player(3);
    const FOURTH: Slot = Slot::Player(4);
    /// The smallest window the Pause dialogs are walked in.
    const SMALL_WINDOW: UVec2 = UVec2::new(720, 400);

    fn autosave_path(scratch: &Scratch) -> PathBuf {
        scratch.0.join("save.ron")
    }

    fn slot_path(scratch: &Scratch, slot: Slot) -> PathBuf {
        scratch.0.join("save-slots").join(slot.file_name())
    }

    /// Live Home on `<scratch>/save.ron`.
    fn live_home(scratch: &Scratch, extra: &[&str]) -> App {
        live_home_with(scratch, extra, |_| {})
    }

    fn live_home_with(scratch: &Scratch, extra: &[&str], prepare: impl FnOnce(&mut App)) -> App {
        let save = autosave_path(scratch);
        let args = [
            &["--home", "--home-save", save.to_str().unwrap()][..],
            extra,
        ]
        .concat();
        let mut app = launch_app_with(scratch, &args, prepare);
        frames(&mut app, 2);
        app
    }

    fn frames(app: &mut App, count: u32) {
        for _ in 0..count {
            app.update();
        }
    }

    fn game(app: &App) -> &HomeGame {
        app.world().resource::<HomeGame>()
    }

    fn phase(app: &App) -> MatchPhase {
        *app.world().resource::<State<MatchPhase>>().get()
    }

    fn stand_at(app: &mut App, sim: HomeSim, speed: HomeSpeed) {
        let mut game = app.world_mut().resource_mut::<HomeGame>();
        game.sim = sim;
        game.speed = speed;
        game.outbox.clear();
    }

    fn set_speed(app: &mut App, speed: HomeSpeed) {
        app.world_mut().resource_mut::<HomeGame>().speed = speed;
    }

    /// A Month at `tick`, with Long Count on Bench 1 since day 1.
    fn month_at(tick: HomeTick) -> HomeSim {
        let setup = HomeSetup {
            age_seed: 1,
            fast_from_start: false,
        };
        let pack = builtin_slice().ok();
        let mut sim = home_with(HomeData::builtin().unwrap(), setup, pack);
        start_day1(&mut sim);
        run_to_tick(&mut sim, tick);
        sim
    }

    fn evening_of_day_5() -> HomeSim {
        month_at(dawn_of(6) - 5)
    }

    fn staged(name: &str) -> SaveFile {
        read_save(&Path::new(STAGED).join(format!("{name}.ron"))).unwrap()
    }

    fn closed_month() -> SaveFile {
        let pack = builtin_slice().ok();
        let file = staged("free_use_d46");
        let mut sim = HomeSim::from_save(HomeData::builtin().unwrap(), file, pack).unwrap();
        act(&mut sim, HomeAction::CloseMonth);
        assert!(sim.ledger().closed);
        sim.save()
    }

    /// Opens Pause and the window of `list` with the keys.
    fn open(app: &mut App, list: SlotList) {
        tap(app, KeyCode::Escape);
        assert_eq!(phase(app), MatchPhase::PauseMenu);
        let row = match list {
            SlotList::Save => 1,
            SlotList::Load => 2,
        };
        for _ in 0..row {
            tap(app, KeyCode::ArrowDown);
        }
        tap(app, KeyCode::Enter);
        let world = app.world_mut();
        assert_eq!(
            world.query::<&SlotWindow>().single(world).unwrap().list,
            list
        );
    }

    fn window(app: &mut App) -> (Vec<Slot>, Dialog, usize) {
        let world = app.world_mut();
        let (window, dialog, cursor) = world
            .query::<(&SlotWindow, &Dialog, &DialogCursor)>()
            .single(world)
            .expect("one slot window");
        (window.slots.clone(), dialog.clone(), cursor.lit())
    }

    fn row(app: &mut App, slot: Slot) -> DialogRow {
        let (slots, dialog, _) = window(app);
        let row = slots.iter().position(|shown| *shown == slot);
        dialog.rows[row.unwrap_or_else(|| panic!("no row for {slot:?}"))].clone()
    }

    fn light(app: &mut App, slot: Slot) {
        let (slots, _, mut lit) = window(app);
        assert!(slots.contains(&slot), "{slots:?}");
        while slots[lit] != slot {
            tap(app, KeyCode::ArrowDown);
            lit = window(app).2;
        }
    }

    fn answer_yes(app: &mut App) {
        tap(app, KeyCode::Enter);
    }

    fn answer_no(app: &mut App) {
        tap(app, KeyCode::ArrowRight);
        tap(app, KeyCode::Enter);
    }

    fn load(app: &mut App, slot: Slot) {
        open(app, SlotList::Load);
        load_from_the_open_window(app, slot);
    }

    fn load_from_the_open_window(app: &mut App, slot: Slot) {
        light(app, slot);
        tap(app, KeyCode::Enter);
        answer_yes(app);
        app.update();
    }

    fn count<C: Component>(app: &mut App) -> usize {
        let world = app.world_mut();
        world.query_filtered::<(), With<C>>().iter(world).count()
    }

    fn hash_in(path: &Path) -> u64 {
        let file = read_save(path).unwrap();
        let pack = builtin_slice().ok();
        let sim = HomeSim::from_save(HomeData::builtin().unwrap(), file, pack).unwrap();
        sim.state_hash()
    }

    /// Runs the app until the save file holds the Month as it stands now.
    fn until_the_autosave_is_written(app: &mut App) {
        let (path, tick) = (game(app).save_path.clone(), game(app).sim.tick());
        for _ in 0..200 {
            if read_save(&path).is_ok_and(|file| file.state.tick == tick) {
                return;
            }
            app.update();
            std::thread::yield_now();
        }
        panic!("the autosave of tick {tick} was not written");
    }

    #[test]
    fn the_slots_folder_is_named_after_the_save_file() {
        for (save, folder) in [
            ("/d/home/save.ron", "/d/home/save-slots"),
            ("/d/home/playtest.ron", "/d/home/playtest-slots"),
        ] {
            assert_eq!(slots_folder(Path::new(save)), Path::new(folder));
        }
    }

    #[test]
    fn a_save_tells_how_long_ago_it_was_written() {
        let text = HomeText::builtin().unwrap();
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(100 * DAY);
        for (seconds, line) in [
            (0, "just now"),
            (MINUTE - 1, "just now"),
            (MINUTE, "1 minute ago"),
            (12 * MINUTE + 30, "12 minutes ago"),
            (HOUR, "1 hour ago"),
            (DAY - 1, "23 hours ago"),
            (DAY, "1 day ago"),
            (40 * DAY, "40 days ago"),
        ] {
            let written = now - Duration::from_secs(seconds);
            assert_eq!(age_line(Some(written), now, &text), line, "{seconds} s");
        }
        let in_the_future = now + Duration::from_secs(HOUR);
        for written in [Some(in_the_future), None] {
            assert_eq!(age_line(written, now, &text), "time unknown");
        }
    }

    #[test]
    fn a_free_slot_is_saved_at_once_and_the_window_shows_it() {
        let scratch = Scratch::new("slots-save-free");
        let mut app = live_home(&scratch, &[]);
        stand_at(&mut app, evening_of_day_5(), HomeSpeed::Paused);
        open(&mut app, SlotList::Save);
        let (slots, dialog, _) = window(&mut app);
        assert_eq!(slots.len(), usize::from(PLAYER_SLOTS));
        assert!(dialog.rows.iter().all(|row| row.detail == "Empty"));

        tap(&mut app, KeyCode::Enter);
        assert_eq!(
            hash_in(&slot_path(&scratch, FIRST)),
            game(&app).sim.state_hash()
        );
        let saved = row(&mut app, FIRST);
        assert_eq!(saved.name, "Slot 1");
        assert_eq!(saved.detail, "Month 1, day 5, Night, just now");
        assert_eq!(row(&mut app, SECOND).detail, "Empty");
        assert!(!autosave_path(&scratch).exists());
    }

    #[test]
    fn a_used_slot_is_saved_over_only_after_a_yes() {
        let scratch = Scratch::new("slots-save-over");
        let mut app = live_home(&scratch, &[]);
        let path = slot_path(&scratch, SECOND);
        write_save(&path, &staged("board_day8")).unwrap();
        let before = fs::read(&path).unwrap();
        stand_at(&mut app, evening_of_day_5(), HomeSpeed::Paused);
        open(&mut app, SlotList::Save);
        light(&mut app, SECOND);

        let question = row(&mut app, SECOND).confirm.unwrap();
        assert_eq!(question.text, "Save over Slot 2?");
        tap(&mut app, KeyCode::Enter);
        answer_no(&mut app);
        assert_eq!(fs::read(&path).unwrap(), before);

        tap(&mut app, KeyCode::Enter);
        answer_yes(&mut app);
        assert_eq!(hash_in(&path), game(&app).sim.state_hash());
    }

    #[test]
    fn a_save_that_cannot_be_written_says_so_in_the_window() {
        let scratch = Scratch::new("slots-save-failed");
        let mut app = live_home(&scratch, &[]);
        open(&mut app, SlotList::Save);
        fs::write(scratch.0.join("save-slots"), "a file, not a folder").unwrap();
        tap(&mut app, KeyCode::Enter);
        assert_eq!(
            window(&mut app).1.hint,
            "The game was not saved. The file could not be written."
        );
    }

    #[test]
    fn a_load_opens_home_paused_on_the_saved_month_which_then_plays_on() {
        let scratch = Scratch::new("slots-load");
        let mut app = live_home(&scratch, &[]);
        let saved = evening_of_day_5();
        write_save(&slot_path(&scratch, FIRST), &saved.save()).unwrap();
        stand_at(&mut app, month_at(dawn_of(8)), HomeSpeed::One);
        let scene = |app: &mut App| (count::<Camera3d>(app), count::<HomeHud>(app));
        let before = scene(&mut app);

        load(&mut app, FIRST);
        assert_eq!(game(&app).sim.tick(), saved.tick());
        assert_eq!(game(&app).sim.state_hash(), saved.state_hash());
        assert_eq!(game(&app).speed, HomeSpeed::Paused);
        assert_eq!(phase(&app), MatchPhase::Running);
        assert_eq!(count::<Dialog>(&mut app), 0);
        assert_eq!(scene(&mut app), before);

        // No dawn runs by itself.
        frames(&mut app, 20);
        assert_eq!(game(&app).sim.tick(), saved.tick());

        set_speed(&mut app, HomeSpeed::One);
        reach_tick(&mut app, dawn_of(6) + 1);
        set_speed(&mut app, HomeSpeed::Paused);
        until_the_autosave_is_written(&mut app);
        assert_eq!(
            hash_in(&autosave_path(&scratch)),
            game(&app).sim.state_hash()
        );
    }

    #[test]
    fn the_enter_that_confirms_a_load_presses_nothing_in_the_loaded_home() {
        let scratch = Scratch::new("slots-load-enter");
        let mut app = live_home(&scratch, &[]);
        reach_tick(&mut app, 1);
        let at_the_start_card = game(&app).sim.save();
        assert!(
            at_the_start_card
                .state
                .ledger
                .prompts
                .contains(&Prompt::StartCard)
        );
        write_save(&slot_path(&scratch, FIRST), &at_the_start_card).unwrap();
        stand_at(&mut app, month_at(dawn_of(8)), HomeSpeed::Paused);

        load(&mut app, FIRST);
        frames(&mut app, 5);
        assert!(game(&app).sim.ledger().prompts.contains(&Prompt::StartCard));
        assert!(game(&app).log.commands.is_empty());
    }

    #[test]
    fn nothing_of_the_left_month_stays_on_screen() {
        let scratch = Scratch::new("slots-load-stale");
        let mut app = live_home(&scratch, &[]);
        write_save(&slot_path(&scratch, FIRST), &evening_of_day_5().save()).unwrap();
        stand_at(&mut app, month_at(dawn_of(8)), HomeSpeed::Paused);
        let world = app.world_mut();
        world.resource_mut::<HomeAlerts>().0.push(Alert {
            kind: AlertKind::Prompt,
            text: "Of the left Month".into(),
            place: None,
            day: 8,
        });
        world.resource_mut::<HomeSelection>().place = Some(Place::Cradle);
        // A stop far enough away in time to outlast the load.
        let mut flight = world.resource_mut::<FlyQueue>();
        flight.stops.push_back(Place::Cradle);
        flight.next_in_ms = 60_000;
        world.insert_resource(HomeMode::Preview);
        // Space would go back to a speed that the loaded Month has not unlocked.
        world.resource_mut::<PreviousSpeed>().0 = HomeSpeed::Three;

        load(&mut app, FIRST);
        let world = app.world();
        assert!(world.resource::<HomeAlerts>().0.list().is_empty());
        assert_eq!(*world.resource::<HomeSelection>(), HomeSelection::default());
        assert!(world.resource::<FlyQueue>().stops.is_empty());
        assert_eq!(*world.resource::<HomeMode>(), HomeMode::Live);
        assert_eq!(world.resource::<PreviousSpeed>().0, HomeSpeed::One);
    }

    /// "Later" ends by itself when the free use closes, so it is open in both Months here.
    #[test]
    fn a_load_forgets_the_later_of_the_left_month() {
        let scratch = Scratch::new("slots-load-later");
        let mut app = live_home(&scratch, &[]);
        write_save(&slot_path(&scratch, FIRST), &staged("free_use_d46")).unwrap();
        stand_at(&mut app, free_use_sim(), HomeSpeed::Paused);
        app.world_mut().resource_mut::<FreeUseLater>().0 = true;
        open(&mut app, SlotList::Load);
        assert!(app.world().resource::<FreeUseLater>().0);

        load_from_the_open_window(&mut app, FIRST);
        let prompts = &game(&app).sim.ledger().prompts;
        assert_eq!(*prompts, [Prompt::FreeUse, Prompt::Close]);
        assert!(!app.world().resource::<FreeUseLater>().0);
    }

    #[test]
    fn a_write_of_the_left_month_never_replaces_the_save_after_a_load() {
        let scratch = Scratch::new("slots-load-writes");
        let mut app = live_home(&scratch, &[]);
        let saved = evening_of_day_5();
        write_save(&slot_path(&scratch, FIRST), &saved.save()).unwrap();
        stand_at(&mut app, month_at(dawn_of(8)), HomeSpeed::Paused);
        open(&mut app, SlotList::Load);
        light(&mut app, FIRST);
        tap(&mut app, KeyCode::Enter);

        let in_flight = game(&app).save_job();
        stand_at(&mut app, month_at(dawn_of(8) + 60), HomeSpeed::Paused);
        let queued = game(&app).save_job();
        let mut writer = app.world_mut().resource_mut::<SaveWriter>();
        writer.submit(in_flight);
        assert_eq!(writer.start_next(), None);
        writer.submit(queued);
        answer_yes(&mut app);
        app.update();
        assert_eq!(game(&app).sim.state_hash(), saved.state_hash());

        let after_the_load = fs::read(autosave_path(&scratch)).unwrap();
        frames(&mut app, 20);
        assert_eq!(fs::read(autosave_path(&scratch)).unwrap(), after_the_load);
        app.world_mut().write_message(AppExit::Success);
        app.update();
        assert_eq!(hash_in(&autosave_path(&scratch)), saved.state_hash());
    }

    #[test]
    fn a_loaded_month_is_not_recorded() {
        let scratch = Scratch::new("slots-load-record");
        let record = scratch.0.join("record.log");
        let mut app = live_home(&scratch, &["--home-record", record.to_str().unwrap()]);
        stand_at(&mut app, evening_of_day_5(), HomeSpeed::One);
        reach_tick(&mut app, dawn_of(6));
        let recorded = fs::read(&record).unwrap();
        write_save(&slot_path(&scratch, FIRST), &evening_of_day_5().save()).unwrap();

        load(&mut app, FIRST);
        set_speed(&mut app, HomeSpeed::One);
        reach_tick(&mut app, dawn_of(6) + 1);
        assert_eq!(fs::read(&record).unwrap(), recorded);
    }

    #[test]
    fn the_load_window_lists_the_autosave_then_the_used_slots_in_order() {
        let scratch = Scratch::new("slots-load-order");
        let mut app = live_home(&scratch, &[]);
        open(&mut app, SlotList::Load);
        let (slots, dialog, _) = window(&mut app);
        assert!(slots.is_empty());
        assert_eq!(dialog.hint, "There is no saved game yet.");
        tap(&mut app, KeyCode::Escape);
        assert_eq!(count::<SlotWindow>(&mut app), 0);
        assert_eq!(count::<PauseMenu>(&mut app), 1, "Escape goes back to Pause");
        tap(&mut app, KeyCode::Escape);

        // Written last to first, so that the order is not the files' age.
        for path in [
            slot_path(&scratch, THIRD),
            slot_path(&scratch, FIRST),
            autosave_path(&scratch),
        ] {
            write_save(&path, &staged("board_day8")).unwrap();
        }
        open(&mut app, SlotList::Load);
        assert_eq!(window(&mut app).0, [Slot::Autosave, FIRST, THIRD]);
    }

    #[test]
    fn the_load_question_tells_that_the_autosave_follows_a_loaded_slot() {
        let scratch = Scratch::new("slots-load-question");
        let mut app = live_home(&scratch, &[]);
        for path in [slot_path(&scratch, FIRST), autosave_path(&scratch)] {
            write_save(&path, &staged("board_day8")).unwrap();
        }
        open(&mut app, SlotList::Load);
        for (slot, hint) in [
            (Slot::Autosave, "What you did since your last save is lost."),
            (
                FIRST,
                "What you did since your last save is lost. The autosave then follows the loaded game. \
                 To keep the game you are in, save it to a slot first.",
            ),
        ] {
            let question = row(&mut app, slot).confirm.unwrap();
            assert_eq!(question.text, "Load this game?");
            assert_eq!(question.hint, hint);
        }
    }

    #[test]
    fn the_autosave_loads() {
        let scratch = Scratch::new("slots-load-autosave");
        let mut app = live_home(&scratch, &[]);
        write_save(&autosave_path(&scratch), &staged("board_day8")).unwrap();
        open(&mut app, SlotList::Load);
        assert_eq!(
            row(&mut app, Slot::Autosave).detail,
            "Month 1, day 8, Commons, just now"
        );
        load_from_the_open_window(&mut app, Slot::Autosave);
        assert_eq!(game(&app).sim.tick(), staged("board_day8").state.tick);
        assert_eq!(phase(&app), MatchPhase::Running);
    }

    #[test]
    fn a_save_that_cannot_be_loaded_is_grey_and_tells_why() {
        let scratch = Scratch::new("slots-refused");
        let mut app = live_home(&scratch, &[]);
        let other_pack = staged("say_people_win_test_pack");
        write_save(&slot_path(&scratch, SECOND), &other_pack).unwrap();
        write_save(&slot_path(&scratch, THIRD), &closed_month()).unwrap();
        fs::write(slot_path(&scratch, FIRST), "(format: 1, game:").unwrap();
        let mut beyond_the_month = staged("board_day8");
        beyond_the_month.state.tick = HomeTick::MAX;
        write_save(&slot_path(&scratch, FOURTH), &beyond_the_month).unwrap();
        stand_at(&mut app, evening_of_day_5(), HomeSpeed::Paused);
        let running = game(&app).sim.state_hash();

        open(&mut app, SlotList::Load);
        for (slot, reason) in [
            (FIRST, "This save cannot be read."),
            (SECOND, "This save was made with another card pack."),
            (THIRD, "The Month of this save is closed."),
            (FOURTH, "This save does not fit the rules of this game."),
        ] {
            let refused = row(&mut app, slot);
            assert!(!refused.enabled, "{slot:?}");
            assert_eq!(refused.detail, reason);
            load_from_the_open_window(&mut app, slot);
            assert_eq!(game(&app).sim.state_hash(), running);
            assert_eq!(phase(&app), MatchPhase::PauseMenu);
        }
    }

    #[test]
    fn a_save_damaged_while_the_window_is_open_changes_nothing() {
        for slot in [Slot::Autosave, FIRST] {
            let scratch = Scratch::new("slots-damaged-late");
            let mut app = live_home(&scratch, &[]);
            let path = match slot {
                Slot::Autosave => autosave_path(&scratch),
                Slot::Player(_) => slot_path(&scratch, slot),
            };
            write_save(&path, &staged("board_day8")).unwrap();
            stand_at(&mut app, evening_of_day_5(), HomeSpeed::Paused);
            let running = game(&app).sim.state_hash();
            open(&mut app, SlotList::Load);
            fs::write(&path, "(format: 1, game:").unwrap();

            load_from_the_open_window(&mut app, slot);
            assert_eq!(
                window(&mut app).1.hint,
                "The game was not loaded. The save is missing or cannot be used."
            );
            assert!(!row(&mut app, slot).enabled);
            assert_eq!(game(&app).sim.state_hash(), running);
        }
    }

    #[test]
    fn a_save_that_cannot_be_deleted_says_so_in_the_window() {
        let scratch = Scratch::new("slots-delete-failed");
        let mut app = live_home(&scratch, &[]);
        // A folder is listed as a save that cannot be read, and is not removed as a file.
        let folder = slot_path(&scratch, FIRST);
        fs::create_dir_all(&folder).unwrap();
        open(&mut app, SlotList::Load);
        tap(&mut app, KeyCode::Delete);
        answer_yes(&mut app);
        assert_eq!(
            window(&mut app).1.hint,
            "The save was not deleted. The file could not be removed."
        );
        assert!(folder.exists());
    }

    #[test]
    fn a_save_of_earlier_rules_says_so_and_loads() {
        let scratch = Scratch::new("slots-earlier-rules");
        let mut app = live_home(&scratch, &[]);
        let mut file = staged("board_day8");
        file.data_hash ^= 1;
        write_save(&slot_path(&scratch, FIRST), &file).unwrap();
        open(&mut app, SlotList::Load);
        let shown = row(&mut app, FIRST);
        assert!(shown.enabled);
        assert_eq!(
            shown.detail,
            "Month 1, day 8, Commons, just now, with earlier rules"
        );
        load_from_the_open_window(&mut app, FIRST);
        assert_eq!(game(&app).sim.tick(), file.state.tick);
    }

    #[test]
    fn delete_removes_only_the_lit_slot_and_only_after_a_yes() {
        let scratch = Scratch::new("slots-delete");
        let mut app = live_home(&scratch, &[]);
        let (first, second) = (slot_path(&scratch, FIRST), slot_path(&scratch, SECOND));
        for path in [&first, &autosave_path(&scratch)] {
            write_save(path, &staged("board_day8")).unwrap();
        }
        fs::write(&second, "not a save").unwrap();
        open(&mut app, SlotList::Load);
        assert_eq!(row(&mut app, Slot::Autosave).delete, None);
        tap(&mut app, KeyCode::Delete);
        assert_eq!(window(&mut app).0, [Slot::Autosave, FIRST, SECOND]);

        light(&mut app, SECOND);
        let question = row(&mut app, SECOND).delete.unwrap();
        assert_eq!(question.text, "Delete Slot 2?");
        tap(&mut app, KeyCode::Delete);
        answer_no(&mut app);
        assert!(second.exists());

        tap(&mut app, KeyCode::Delete);
        answer_yes(&mut app);
        assert!(!second.exists());
        assert!(first.exists() && autosave_path(&scratch).exists());
        assert_eq!(window(&mut app).0, [Slot::Autosave, FIRST]);
    }

    /// Whether Pause offers to save and to load, and its hint.
    fn pause_offer(app: &mut App) -> (bool, bool, String) {
        tap(app, KeyCode::Escape);
        let world = app.world_mut();
        let dialog = world
            .query_filtered::<&Dialog, With<PauseMenu>>()
            .single(world)
            .expect("the Pause menu");
        let enabled = |name: &str| {
            let row = dialog.rows.iter().find(|row| row.name == name);
            row.expect("a game row").enabled
        };
        (
            enabled(PAUSE_SAVE),
            enabled(PAUSE_LOAD),
            dialog.hint.clone(),
        )
    }

    #[test]
    fn pause_offers_the_slots_only_where_home_is_played() {
        let scratch = Scratch::new("slots-offer");
        let mut home = live_home(&scratch, &[]);
        assert_eq!(pause_offer(&mut home), (true, true, String::new()));

        let grey = |hint: &str| (false, false, hint.to_owned());
        let mut battle = battle_app(&scratch, &[]);
        assert_eq!(
            pause_offer(&mut battle),
            grey("You can save and load at Home, not in a battle.")
        );
        let mut rock_city = launch_app_with(&scratch, &["--rock-city"], |_| {});
        frames(&mut rock_city, 2);
        assert_eq!(
            pause_offer(&mut rock_city),
            grey("Rock City is a preview. It has no saves.")
        );
        let mut replay = live_home(&scratch, &["--home-replay", REPLAY_LOG]);
        assert_eq!(pause_offer(&mut replay), grey("A replay has no saves."));
    }

    #[test]
    fn a_closed_month_offers_only_to_load() {
        let scratch = Scratch::new("slots-offer-closed");
        let mut app = live_home(&scratch, &[]);
        let pack = builtin_slice().ok();
        let closed =
            HomeSim::from_save(HomeData::builtin().unwrap(), closed_month(), pack).unwrap();
        stand_at(&mut app, closed, HomeSpeed::Paused);
        app.world_mut()
            .resource_mut::<NextState<MatchPhase>>()
            .set(MatchPhase::PauseMenu);
        app.update();
        let world = app.world_mut();
        let dialog = world
            .query_filtered::<&Dialog, With<PauseMenu>>()
            .single(world)
            .expect("the Pause menu");
        assert!(!dialog.rows[1].enabled && dialog.rows[2].enabled);
        assert_eq!(
            dialog.hint,
            "This Month is closed. There is nothing more to save."
        );
    }

    #[test]
    fn the_autosave_and_every_slot_fit_the_smallest_window() {
        let scratch = Scratch::new("slots-layout");
        let mut app = live_home_with(&scratch, &[], |app| {
            add_ui_layout(app);
            app.add_plugins(ButtonPlugin);
        });
        app.world_mut().spawn((
            Camera2d,
            RenderTarget::None { size: SMALL_WINDOW },
            IsDefaultUiCamera,
        ));
        load_theme_fonts(&mut app);
        // The longest detail a row can show: the Commons of day 45, 59 minutes ago.
        let mut file = staged("board_day8");
        file.data_hash ^= 1;
        file.state.ledger.day = 45;
        file.state.tick = dawn_of(45) + 120;
        let written = SystemTime::now() - Duration::from_secs(59 * MINUTE);
        let slots = (1..=PLAYER_SLOTS).map(|n| slot_path(&scratch, Slot::Player(n)));
        for path in slots.chain([autosave_path(&scratch)]) {
            write_save(&path, &file).unwrap();
            let saved = fs::File::options().write(true).open(&path).unwrap();
            saved.set_modified(written).unwrap();
        }
        open(&mut app, SlotList::Load);
        assert_eq!(
            row(&mut app, FIRST).detail,
            "Month 2, day 15, Commons, 59 minutes ago, with earlier rules"
        );
        // The panel eases in to its full size.
        frames(&mut app, 20);

        let world = app.world_mut();
        let dialog = world
            .query_filtered::<Entity, With<SlotWindow>>()
            .single(world)
            .unwrap();
        let panel = world
            .query_filtered::<(Entity, &ChildOf), With<DialogPanel>>()
            .iter(world)
            .find_map(|(panel, parent)| (parent.parent() == dialog).then_some(panel))
            .unwrap();
        let rows: Vec<Entity> = world
            .query::<(Entity, &DialogRowNode)>()
            .iter(world)
            .filter_map(|(entity, row)| (row.dialog == dialog).then_some(entity))
            .collect();
        assert_eq!(rows.len(), usize::from(PLAYER_SLOTS) + 1);
        let screen = Rect::from_corners(Vec2::ZERO, SMALL_WINDOW.as_vec2());
        assert_inside(rect_on_screen(&app, panel), screen);
        for row in rows {
            let face = app.world().get::<Children>(row).unwrap()[0];
            let room = room_for_words(&app, face);
            for &words in app.world().get::<Children>(face).unwrap() {
                assert_inside(rect_on_screen(&app, words), room);
            }
        }
    }

    /// What the border and the padding of `face` leave, with half a pixel for rounding.
    fn room_for_words(app: &App, face: Entity) -> Rect {
        let node = app.world().get::<ComputedNode>(face).unwrap();
        let (inset, scale) = (node.content_inset(), node.inverse_scale_factor());
        let mut room = rect_on_screen(app, face);
        room.min += inset.min_inset * scale;
        room.max -= inset.max_inset * scale;
        room.inflate(0.5)
    }

    fn assert_inside(inner: Rect, outer: Rect) {
        assert!(
            outer.contains(inner.min) && outer.contains(inner.max),
            "{inner:?} outside {outer:?}"
        );
    }
}
