//! The player's save slots: the Save and the Load window over Pause, and the way from a chosen save
//! to its Month. The slots lie beside Home's one save file, which `driver`'s `SaveWriter` keeps and
//! the Load window offers as the autosave. Under them the Load window lists the finished Months
//! (`finished_months`), which are only looked at.

use std::{
    fmt, fs, iter,
    path::{Path, PathBuf},
    time::SystemTime,
};

use af_home::{
    save::{SaveFile, read_save},
    sim::HomeSim,
};
use bevy::{
    camera::visibility::VisibilitySystems,
    ecs::system::SystemParam,
    prelude::*,
    text::{LineBreak, LineHeight},
    ui::UiSystems,
    window::PrimaryWindow,
};
use gt_save::{
    AutosaveHold, LoadFailed, LoadFrom, Loaded, RonCodec, SaveCodec, SaveFailed, SavePlugin,
    SaveSlots, SaveTo, Saved, Slot, SlotEntry, SlotRow, save_rows,
};
use gt_settings::{
    AnswerOrder, Asked, DeletePlace, Dialog, DialogChoice, DialogChosen, DialogCursor,
    DialogDefaults, DialogHint, DialogPanel, DialogRow, DialogRowNode, DialogStyle, DialogSystems,
    DialogViewport, Question,
};

use super::{
    HomeMode,
    art::city,
    driver::{
        ChosenMonth, HomeActivity, HomeGame, HomeLook, HomePack, HomeReplay, SaveWriter,
        alert_no_next_month, alert_save_failed, next_month, write_the_save_now,
    },
    finished_months::{self, KeptMonth},
    hud_alerts::HomeAlerts,
    save_slot::{SaveError, saved_line},
    text::{HomeText, phase_name},
    travel::Weighing,
    unread_days,
};
use crate::{
    AppState, GAME_ID, GameFlags,
    pause::MatchPhase,
    text::{PAUSE_LOAD, PAUSE_SAVE},
    ui_theme::{
        ACTION_GAP_PX, ACTION_HEIGHT_PX, DIALOG_INSET_PX, DIALOG_TITLE_LINE_PX,
        FOCUS_RING_OFFSET_PX, FOCUS_RING_PX, FirstLine, LIFT_PX, SECTION_GAP_PX, SURFACE_BORDER_PX,
        whole_rows,
    },
};

/// How many slots the player saves into.
const PLAYER_SLOTS: u8 = 6;

/// Wide enough for the longest line of a save beside its row's Delete, with room to spare: by the
/// fonts' advances that line is 439 px with its digits in the mono font, and its room here 463 px.
/// Where the theme keeps the window narrower, the line takes two, which a row has room for.
const WINDOW_WIDTH_PX: f32 = 720.0;
/// As high as a row of Settings.
const ROW_HEIGHT_PX: f32 = 38.0;
/// A row's Delete is a target above the usual 24 px least, and with its focus ring around it
/// (`FOCUS_RING_OFFSET_PX` and `FOCUS_RING_PX` on each side) still as high as its row.
const ROW_DELETE_HEIGHT_PX: f32 = 28.0;
/// The part of the screen's height that a slot window fills at most, as Settings does.
const SCREEN_SHARE: f32 = 0.98;
/// The gap over the buttons gives way to show this many rows, and never below its least height.
const ROWS_BEFORE_THE_GAP: usize = 3;
const LEAST_GAP_PX: f32 = ACTION_HEIGHT_PX / 2.0;
/// What the ring around a lit and lifted row needs inside the list, which clips it.
const RING_ROOM_PX: f32 = LIFT_PX + FOCUS_RING_OFFSET_PX + FOCUS_RING_PX;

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
        .add_systems(Last, count_slot_writes.after(bevy::app::OnAppExitSystems))
        .add_systems(
            Update,
            (
                act_on_the_choice
                    .run_if(city::ready)
                    .run_if(any_with_component::<SlotWindow>),
                open_the_loaded_month
                    .run_if(city::ready)
                    .run_if(on_message::<Loaded<SaveFile>>),
                show_the_outcome.run_if(in_state(AppState::Home)),
            )
                .chain()
                .after(DialogSystems::Input)
                .before(DialogSystems::Draw),
        )
        .add_systems(
            PostUpdate,
            (
                (
                    widen_the_window,
                    name_the_finished_months_in_full,
                    fit_the_list,
                )
                    .chain()
                    // The theme lays the drawn dialog out before `Prepare`.
                    .after(UiSystems::Prepare)
                    .before(UiSystems::Propagate)
                    .before(UiSystems::Stack),
                whole_rows::show_signs
                    .after(UiSystems::Layout)
                    .before(VisibilitySystems::VisibilityPropagate),
            )
                .run_if(any_with_component::<SlotWindow>),
        );
}

/// The slots' folder beside the save file in use and named after it, so the slots of a playtest's
/// own save file are never the player's.
pub(super) fn slots_folder(save_path: &Path) -> PathBuf {
    let mut name = save_path.file_stem().unwrap_or_default().to_os_string();
    name.push("-slots");
    save_path.with_file_name(name)
}

fn month_as_it_stands(world: &mut World) -> Option<SaveFile> {
    if city::awaited(world) {
        return None;
    }
    Some(world.get_resource::<HomeGame>()?.sim.save())
}

/// gt_save writes synchronously in OnAppExitSystems. Count one outcome per
/// attempted slot, excluding duplicate requests and declined snapshots. The UI
/// reads these messages independently on the next Update, which F12 may skip.
pub(super) fn count_slot_writes(
    mut written: MessageReader<Saved>,
    mut failed: MessageReader<SaveFailed>,
    activity: Res<HomeActivity>,
) {
    activity.record_slot_writes(written.read().count() + failed.read().count());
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
    Weighing,
    RockCity,
    Replay,
    ClosedMonth,
}

impl NoSaving {
    fn text_key(self) -> &'static str {
        match self {
            Self::Battle => "saves.not_in_battle",
            Self::Weighing => "saves.saved_at_the_call",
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
            Some(NoSaving::Battle | NoSaving::Weighing | NoSaving::RockCity | NoSaving::Replay) => {
                false
            }
        }
    }
}

pub(crate) fn saves_on_offer(
    state: Res<State<AppState>>,
    mode: Res<HomeMode>,
    replay: Option<Res<HomeReplay>>,
    game: Option<Res<HomeGame>>,
    look: Res<HomeLook>,
    weighing: Option<Res<Weighing>>,
) -> SaveOffer {
    let no_saving = if weighing.is_some() {
        Some(NoSaving::Weighing)
    } else if *state.get() != AppState::Home {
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

/// A slot window, with what each of its rows stands for.
#[derive(Component, Debug)]
pub(super) struct SlotWindow {
    list: SlotList,
    /// The slot of each of the first rows.
    slots: Vec<Slot>,
    /// The finished Month of each of the rows under the slots.
    finished: Vec<KeptMonth>,
}

/// What a row of a slot window stands for.
enum Listed {
    Slot(Slot),
    Finished(KeptMonth),
}

impl SlotWindow {
    fn listed(&self, row: usize) -> Listed {
        match row.checked_sub(self.slots.len()) {
            Some(month) => Listed::Finished(self.finished[month].clone()),
            None => Listed::Slot(self.slots[row]),
        }
    }

    pub(super) fn is_a_finished_month(&self, row: usize) -> bool {
        row >= self.slots.len()
    }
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
        window_style(&defaults.0, saved.words("saves.back")),
        DespawnOnExit(MatchPhase::PauseMenu),
    ));
}

/// The theme's dialog over the Pause menu, with names in a column, details that wrap, a Delete on the
/// lit row (a pointer on its way to a Delete below the list would light the rows it crosses) and a
/// list that scrolls. Its panel and list stay the theme's, or the theme does not lay the drawn dialog
/// out (`ui_theme/dialogs.rs`); `widen_the_window` and `fit_the_list` change what was drawn.
fn window_style(theme: &DialogStyle, back: String) -> DialogStyle {
    let mut style = theme.clone();
    style.z += 1;
    style.answers = AnswerOrder::NoFirst;
    style.back_button = Some(back);
    style.delete_place = DeletePlace::OnLitRow;
    style.row_button.min_height = px(ROW_DELETE_HEIGHT_PX);
    style.row_button.align_self = AlignSelf::Center;
    style.row_button.align_items = AlignItems::Center;
    style.row_button.justify_content = JustifyContent::Center;
    style.detail_linebreak = LineBreak::WordOrCharacter;
    style.viewport = Some(Node {
        flex_shrink: 0.0,
        ..default()
    });
    style.row.min_height = px(ROW_HEIGHT_PX);
    style.name = Some(Node {
        width: px(72),
        flex_shrink: 0.0,
        ..default()
    });
    style
}

fn widen_the_window(
    windows: Query<(), With<SlotWindow>>,
    mut panels: Query<(&ChildOf, &mut Node), Added<DialogPanel>>,
) {
    for (window, mut panel) in &mut panels {
        if windows.contains(window.parent()) {
            panel.width = px(WINDOW_WIDTH_PX);
        }
    }
}

/// A finished Month's name is longer than the column the slots' names stand in, so it takes its
/// own width.
fn name_the_finished_months_in_full(
    windows: Query<&SlotWindow>,
    rows: Query<(&DialogRowNode, &Children), Added<DialogRowNode>>,
    faces: Query<&Children>,
    mut nodes: Query<&mut Node>,
) {
    for (row, row_parts) in &rows {
        let finished = windows
            .get(row.dialog)
            .is_ok_and(|window| window.is_a_finished_month(row.row));
        if !finished {
            continue;
        }
        let name = row_parts
            .first()
            .and_then(|&face| faces.get(face).ok()?.first().copied());
        if let Some(mut node) = name.and_then(|name| nodes.get_mut(name).ok()) {
            node.width = Val::Auto;
        }
    }
}

/// How high the list stands, in whole rows, and the gap between it and the buttons.
#[derive(Clone, Copy, Debug, PartialEq)]
struct ListFit {
    height: f32,
    gap: f32,
}

impl ListFit {
    /// Shares `room` between the list of `rows` and the gap.
    fn new(rows: usize, room: f32) -> Self {
        let whole_rows_in = |rows, room| {
            whole_rows::fitting_height(iter::repeat_n(ROW_HEIGHT_PX, rows), ACTION_GAP_PX, room)
        };
        let wanted = whole_rows_in(rows.min(ROWS_BEFORE_THE_GAP), f32::INFINITY);
        let mut height = whole_rows_in(rows, room - ACTION_HEIGHT_PX);
        if height < wanted {
            height = whole_rows_in(rows, room - LEAST_GAP_PX);
        }
        Self {
            height,
            gap: (room - height).clamp(LEAST_GAP_PX, ACTION_HEIGHT_PX),
        }
    }
}

/// What a window on a screen of `screen` px has for its list and the gap, under a hint that takes
/// `hint` px.
fn room_for_the_list(screen: f32, hint: f32) -> f32 {
    let frame = 2.0 * SURFACE_BORDER_PX + FirstLine::TITLE.top(DIALOG_INSET_PX) + DIALOG_INSET_PX;
    screen * SCREEN_SHARE - frame - DIALOG_TITLE_LINE_PX - hint - SECTION_GAP_PX - ACTION_HEIGHT_PX
}

/// The game's window, measured as the UI is.
#[derive(SystemParam)]
struct Screen<'w, 's> {
    window: Query<'w, 's, &'static Window, With<PrimaryWindow>>,
    scale: Option<Res<'w, UiScale>>,
}

impl Screen<'_, '_> {
    fn height(&self) -> Option<f32> {
        let scale = self.scale.as_ref().map_or(1.0, |scale| scale.0);
        Some(self.window.single().ok()?.height() / scale)
    }
}

/// What `fit_the_list` changes of a drawn window.
#[derive(SystemParam)]
struct DrawnParts<'w, 's> {
    nodes: Query<'w, 's, &'static mut Node>,
    line_heights: Query<'w, 's, &'static LineHeight, With<DialogHint>>,
    signs: Query<'w, 's, (Entity, &'static whole_rows::SignOf)>,
    commands: Commands<'w, 's>,
}

impl DrawnParts<'_, '_> {
    /// The height of a hint of one line and the gap over it, as the theme set them.
    fn hint_height(&self, hint: Entity) -> Option<f32> {
        let Val::Px(gap) = self.nodes.get(hint).ok()?.margin.top else {
            return None;
        };
        let LineHeight::Px(line) = self.line_heights.get(hint).ok()? else {
            return None;
        };
        Some(gap + line)
    }

    /// Shows the list in `viewport` at the height of `fit`. The room for the ring lies inside the
    /// viewport, and the margins take it back.
    fn show_the_list(&mut self, viewport: Entity, list: Entity, fit: ListFit) {
        let Ok([mut view, mut column]) = self.nodes.get_many_mut([viewport, list]) else {
            return;
        };
        let mut layout = view.clone();
        layout.height = px(fit.height + 2.0 * RING_ROOM_PX);
        layout.margin.top = px(SECTION_GAP_PX - RING_ROOM_PX);
        layout.margin.bottom = px(-RING_ROOM_PX);
        view.set_if_neq(layout);
        let mut layout = column.clone();
        layout.padding = UiRect::vertical(px(RING_ROOM_PX));
        column.set_if_neq(layout);
    }

    fn hide_the_list(&mut self, viewport: Entity) {
        if let Ok(mut view) = self.nodes.get_mut(viewport)
            && view.display != Display::None
        {
            view.display = Display::None;
        }
    }

    fn leave_the_gap(&mut self, buttons: Entity, gap: f32) {
        if let Ok(mut node) = self.nodes.get_mut(buttons)
            && node.margin.top != px(gap)
        {
            node.margin.top = px(gap);
        }
    }

    /// Puts the sign that more rows lie below in `viewport` at `middle`, from the top of the buttons.
    fn place_the_sign(&mut self, buttons: Entity, viewport: Entity, middle: f32) {
        let sign = self
            .signs
            .iter()
            .find_map(|(sign, list)| (list.0 == viewport).then_some(sign));
        let Some(sign) = sign else {
            self.commands
                .entity(buttons)
                .with_child((whole_rows::more_below(middle), whole_rows::SignOf(viewport)));
            return;
        };
        if let Ok(mut node) = self.nodes.get_mut(sign)
            && node.top != whole_rows::sign_top(middle)
        {
            node.top = whole_rows::sign_top(middle);
        }
    }
}

/// Gives the list as many whole rows as the game's window has room for. A window that is drawn again
/// has new parts, and the player may resize the game, so this looks at every frame.
fn fit_the_list(
    screen: Screen,
    windows: Query<(&Dialog, &DialogCursor), With<SlotWindow>>,
    viewports: Query<(Entity, &DialogViewport, &ChildOf, &Children)>,
    panels: Query<&Children, With<DialogPanel>>,
    mut parts: DrawnParts,
) {
    let Some(screen) = screen.height() else {
        return;
    };
    for (viewport, shown, panel, list) in &viewports {
        let Ok((dialog, cursor)) = windows.get(shown.dialog) else {
            continue;
        };
        // The theme hides the list under a question.
        if cursor.asking().is_some() {
            continue;
        }
        let Ok(&[_title, hint, _viewport, buttons]) = panels.get(panel.parent()).map(|it| &it[..])
        else {
            continue;
        };
        if dialog.rows.is_empty() {
            parts.hide_the_list(viewport);
            continue;
        }
        let Some(hint) = parts.hint_height(hint) else {
            warn_once!(
                "Home: the hint over the saves has no fixed height, so the list is not fitted"
            );
            continue;
        };
        let fit = ListFit::new(dialog.rows.len(), room_for_the_list(screen, hint));
        parts.show_the_list(viewport, list[0], fit);
        parts.leave_the_gap(buttons, fit.gap);
        parts.place_the_sign(buttons, viewport, -fit.gap / 2.0);
    }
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

    fn from_file(path: &Path) -> Result<Self, String> {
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
        let saves = self.rows(list);
        let months = self.finished_months(list);
        let mut rows: Vec<_> = saves.iter().map(|row| self.dialog_row(list, row)).collect();
        rows.extend(self.finished_rows(&months));
        let dialog = Dialog {
            title: list.label().into(),
            hint: self.hint(list, &rows),
            rows,
            delete_button: Some(self.words("saves.delete")),
            ..default()
        };
        let window = SlotWindow {
            list,
            slots: saves.iter().map(SlotRow::slot).collect(),
            finished: months,
        };
        (window, dialog)
    }

    /// Nothing is ever saved over a finished Month, so only the Load window lists them.
    fn finished_months(&self, list: SlotList) -> Vec<KeptMonth> {
        match list {
            SlotList::Save => Vec::new(),
            SlotList::Load => finished_months::kept_months(&self.game.save_path),
        }
    }

    fn finished_rows(&self, months: &[KeptMonth]) -> Vec<DialogRow> {
        let in_the_save = finished_months::closed_in_the_save(&self.game.save_path);
        months
            .iter()
            .map(|month| self.finished_row(month, in_the_save == Some(month.hash)))
            .collect()
    }

    fn finished_row(&self, month: &KeptMonth, still_in_the_save: bool) -> DialogRow {
        let stored = readable(&month.path.display(), StoredSave::from_file(&month.path));
        let contents = self.contents(stored.as_ref(), |file| self.finished_month_in(file));
        let name = self
            .words("saves.finished")
            .replace("{n}", &month.number.to_string());
        DialogRow {
            enabled: contents.is_ok(),
            detail: contents.unwrap_or_else(|refusal| self.words(refusal.text_key())),
            confirm: Some(self.load_question(self.words(self.what_a_look_saves()))),
            delete: Some(self.ask_delete_finished(&name, still_in_the_save)),
            name,
        }
    }

    /// Only a running Month is saved before a finished one is looked at (`look_at`).
    fn what_a_look_saves(&self) -> &'static str {
        if self.game.sim.ledger().closed {
            "saves.save_stays"
        } else {
            "saves.saved_first"
        }
    }

    /// What the window is for, and the Delete key while a row can be deleted.
    fn hint(&self, list: SlotList, rows: &[DialogRow]) -> String {
        let deletes = rows.iter().any(|row| row.delete.is_some());
        let key = match list {
            SlotList::Save if deletes => "saves.save_hint_with_delete",
            SlotList::Save => "saves.save_hint",
            SlotList::Load if rows.is_empty() => "saves.none",
            SlotList::Load if deletes => "saves.load_hint_with_delete",
            SlotList::Load => "saves.load_hint",
        };
        self.words(key)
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
                let slot = entry.slot;
                let stored = StoredSave::from_slot(entry);
                (slot, readable(&format_args!("{slot:?}"), stored))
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
        let stored = readable(&format_args!("{slot:?}"), StoredSave::from_file(path));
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
        let contents = self.contents(stored, |file| self.running_month_in(file));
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

    /// "Month 1, day 19, Dawn, 12 minutes ago", of the Month that `open` makes of the save.
    fn contents(
        &self,
        stored: Option<&StoredSave>,
        open: impl FnOnce(SaveFile) -> Result<HomeSim, Refusal>,
    ) -> Result<String, Refusal> {
        let stored = stored.ok_or(Refusal::Unreadable)?;
        let sim = open(stored.file.clone())?;
        let text = &self.look.text;
        let date = sim.date_of(sim.day());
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

    /// The Month of a slot or of the autosave, to be played on. A closed one is never played on.
    fn running_month_in(&self, file: SaveFile) -> Result<HomeSim, Refusal> {
        let sim = self.month_in(file)?;
        if sim.ledger().closed {
            return Err(Refusal::Closed);
        }
        Ok(sim)
    }

    /// The Month of a kept file, to be looked at. A file that holds a Month still running is none
    /// of the kept ones.
    fn finished_month_in(&self, file: SaveFile) -> Result<HomeSim, Refusal> {
        let sim = self.month_in(file)?;
        if !sim.ledger().closed {
            return Err(Refusal::Unreadable);
        }
        Ok(sim)
    }

    fn finished_month_at(&self, path: &Path) -> Result<HomeSim, Refusal> {
        let stored = readable(&path.display(), StoredSave::from_file(path));
        self.finished_month_in(stored.ok_or(Refusal::Unreadable)?.file)
    }

    /// The Month of `file` on the running game's data and pack.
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
        self.load_question(hint)
    }

    fn load_question(&self, hint: String) -> Question {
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

    /// Deleting a finished Month that the autosave still holds takes the autosave too, so the
    /// question says so.
    fn ask_delete_finished(&self, name: &str, still_in_the_save: bool) -> Question {
        let mut question = self.ask_delete(name);
        if still_in_the_save {
            question.hint = format!(
                "{} {}",
                self.words("saves.autosave_goes_too"),
                question.hint
            );
        }
        question
    }

    /// Keeps the save in `slot` before it is saved over, when its past days cannot be read, or gives
    /// the key of the line that says nothing was saved.
    fn keep_unread_days_in(&self, slot: Slot) -> Result<(), &'static str> {
        let rules = self.game.sim.data();
        unread_days::keep_a_slots_unread_days(&self.path_of(slot), rules).map_err(|error| {
            warn!("Home: {slot:?} was not saved over: {error}");
            "saves.save_failed"
        })
    }

    /// Deletes the save in `slot`, or gives the key of the line that says it is still there.
    fn delete(&self, slot: Slot) -> Result<(), &'static str> {
        self.slots.delete(slot).map_err(|error| {
            warn!("Home: the save in {slot:?} was not deleted: {error}");
            "saves.delete_failed"
        })
    }

    /// Deletes the finished `month`, or gives the key of the line that says it is still there.
    fn delete_finished(&self, month: &KeptMonth) -> Result<(), &'static str> {
        finished_months::delete(month, &self.game.save_path).map_err(|error| {
            warn!(
                "Home: the finished Month {} was not deleted: {error}",
                month.path.display()
            );
            "saves.delete_failed"
        })
    }

    fn words(&self, key: &str) -> String {
        self.look.text.line(key).to_owned()
    }
}

fn readable(place: &dyn fmt::Display, stored: Result<StoredSave, String>) -> Option<StoredSave> {
    stored
        .inspect_err(|error| warn!("Home: the save in {place} cannot be read: {error}"))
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

/// The way into another Month: Home is entered again on it.
#[derive(SystemParam)]
pub(super) struct Opening<'w, 's> {
    /// None where nothing of the player's is written: the Rock City preview, a replay and a film.
    writer: Option<ResMut<'w, SaveWriter>>,
    next_state: ResMut<'w, NextState<AppState>>,
    next_phase: ResMut<'w, NextState<MatchPhase>>,
    alerts: Option<ResMut<'w, HomeAlerts>>,
    commands: Commands<'w, 's>,
}

impl Opening<'_, '_> {
    fn open(&mut self, sim: HomeSim, path: PathBuf) {
        let sim = Box::new(sim);
        self.enter_home_on(ChosenMonth::Read { sim, path });
    }

    fn enter_home_on(&mut self, month: ChosenMonth) {
        // A save still queued is of the Month the player leaves.
        if let Some(writer) = &mut self.writer {
            writer.settle();
        }
        self.commands.insert_resource(month);
        self.next_state.set(AppState::Home);
        self.next_phase.set(MatchPhase::Running);
    }

    /// Saves the Month the player leaves, here and now, and gives the key of the line that says why
    /// nothing was loaded when that fails. A view that writes no save has nothing to save.
    fn save_first(&mut self, left: &HomeGame, text: &HomeText) -> Result<(), &'static str> {
        let Some(writer) = &mut self.writer else {
            return Ok(());
        };
        write_the_save_now(left, writer, self.alerts.as_deref_mut(), text)
            .map_err(|_alerted| NOT_SAVED_FIRST)
    }

    /// Keeps a finished Month that the player leaves for another one: the save it was closed with
    /// may have failed, and then it lies in no file. `HomeGame::save_no_more` ends that.
    fn keep_a_finished_month_left(&mut self, left: &HomeGame) -> Result<(), SaveError> {
        let Some(writer) = &mut self.writer else {
            return Ok(());
        };
        if !left.sim.ledger().closed || left.is_never_saved() {
            return Ok(());
        }
        // That write may be keeping a Month of its own, which takes the next number.
        writer.finish_the_write_in_flight();
        finished_months::keep_the_month_left(left.save_job())
    }

    fn tell_no_next_month(&mut self, left: &HomeGame, text: &HomeText, error: &str) {
        if let Some(alerts) = self.alerts.as_deref_mut() {
            alert_no_next_month(alerts, text, left.sim.tick(), error);
        }
    }

    /// Lets no write of the Month with `hash` come later: the player deletes it.
    fn forget(&mut self, hash: u64) {
        if let Some(writer) = &mut self.writer {
            writer.forget(hash);
        }
    }
}

/// The line of a load that was given up because the Month to be left could not be saved.
const NOT_SAVED_FIRST: &str = "saves.not_saved_first";

/// Logs why the finished Month to be left was not kept, and gives the key of the line that says so.
fn nothing_loaded(error: SaveError) -> &'static str {
    warn!("Home: nothing was loaded: {error}");
    NOT_SAVED_FIRST
}

/// The button of the plain summary writes the closed Month (HA 3.16), keeps it for the Load window
/// and opens the next one at once. When no Month can follow, or either write fails, there is one
/// alert, and the player stays on the summary.
pub(super) fn start_a_new_month(
    left: Res<HomeGame>,
    look: Res<HomeLook>,
    flags: Res<GameFlags>,
    pack: Res<HomePack>,
    mut opening: Opening,
) {
    let next = match next_month(&flags.0, &left.sim, &pack) {
        Ok(next) => Box::new(next),
        Err(error) => return opening.tell_no_next_month(&left, &look.text, &error),
    };
    if opening.save_first(&left, &look.text).is_err() {
        return;
    }
    if let Err(error) = opening.keep_a_finished_month_left(&left) {
        if let Some(alerts) = opening.alerts.as_deref_mut() {
            alert_save_failed(alerts, &look.text, left.sim.tick(), &error);
        }
        return;
    }
    opening.enter_home_on(ChosenMonth::AfterTheClose { next });
}

/// "Back" on the summary of a Month that was only looked at: the saved Month is opened again, or
/// what a start of the game opens where none runs in the save.
pub(super) fn go_back_to_the_saved_month(saved: SavedGames, mut opening: Opening) {
    let path = saved.path_of(Slot::Autosave);
    let running = read_save(&path)
        .map_err(|error| warn!("Home: no saved Month to go back to: {error}"))
        .and_then(|file| saved.running_month_in(file).map_err(|_refusal| ()));
    match running {
        Ok(sim) => opening.open(sim, path),
        Err(()) => opening.enter_home_on(ChosenMonth::AsAtStart),
    }
}

/// Stops the writes of the Month on the screen when it is the one that was just deleted.
fn save_a_deleted_month_no_more(In(hash): In<u64>, mut game: ResMut<HomeGame>) {
    if game.sim.ledger().closed && game.sim.state_hash() == hash {
        game.save_no_more();
    }
}

fn act_on_the_choice(
    mut choices: MessageReader<DialogChosen>,
    saved: SavedGames,
    mut windows: Query<(&mut SlotWindow, &mut Dialog)>,
    mut requests: SlotRequests,
    mut opening: Opening,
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
            } => {
                let picked = match window.listed(row) {
                    Listed::Slot(slot) => {
                        pick_a_slot(window.list, slot, &saved, &mut requests, &mut opening)
                    }
                    Listed::Finished(month) => look_at(&month, &saved, &mut opening),
                };
                if let Err(failure) = picked {
                    saved.refresh(&mut window, &mut contents, Some(failure));
                }
            }
            DialogChoice::Answer {
                row,
                asked: Asked::Delete,
                yes: true,
            } => {
                let deleted = match window.listed(row) {
                    Listed::Slot(slot) => saved.delete(slot),
                    Listed::Finished(month) => delete_finished(&month, &saved, &mut opening),
                };
                saved.refresh(&mut window, &mut contents, deleted.err());
            }
            DialogChoice::Answer { yes: false, .. } => {}
            DialogChoice::Back => opening.commands.entity(*dialog).despawn(),
        }
    }
}

/// Asks for the save or the load of `slot`, or gives the key of the line that says why not.
fn pick_a_slot(
    list: SlotList,
    slot: Slot,
    saved: &SavedGames,
    requests: &mut SlotRequests,
    opening: &mut Opening,
) -> Result<(), &'static str> {
    match list {
        SlotList::Save => saved.keep_unread_days_in(slot)?,
        SlotList::Load => opening
            .keep_a_finished_month_left(&saved.game)
            .map_err(nothing_loaded)?,
    }
    requests.pick(list, slot, &saved.game.save_path);
    Ok(())
}

/// Opens the finished `month` to be looked at, or gives the key of the line that says why not.
fn look_at(
    month: &KeptMonth,
    saved: &SavedGames,
    opening: &mut Opening,
) -> Result<(), &'static str> {
    let sim = saved.finished_month_at(&month.path).map_err(|refusal| {
        let reason = saved.words(refusal.text_key());
        warn!(
            "Home: the finished Month {} was not loaded: {reason}",
            month.path.display()
        );
        "saves.load_failed"
    })?;
    if saved.game.sim.ledger().closed {
        opening
            .keep_a_finished_month_left(&saved.game)
            .map_err(nothing_loaded)?;
    } else {
        opening.save_first(&saved.game, &saved.look.text)?;
    }
    opening.open(sim, month.path.clone());
    Ok(())
}

fn delete_finished(
    month: &KeptMonth,
    saved: &SavedGames,
    opening: &mut Opening,
) -> Result<(), &'static str> {
    opening.forget(month.hash);
    saved.delete_finished(month)?;
    let hash = month.hash;
    opening
        .commands
        .run_system_cached_with(save_a_deleted_month_no_more, hash);
    Ok(())
}

/// Enters Home again on the Month of a save that was read. A refused save changes nothing but the
/// window's hint.
fn open_the_loaded_month(
    mut loaded: MessageReader<Loaded<SaveFile>>,
    saved: SavedGames,
    mut opening: Opening,
    mut load_failed: MessageWriter<LoadFailed>,
) {
    let Some(Loaded { slot, data }) = loaded.read().last() else {
        return;
    };
    match saved.running_month_in(data.clone()) {
        Ok(sim) => opening.open(sim, saved.path_of(*slot)),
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
    use std::time::{Duration, Instant};

    use af_cards::{pack::builtin_slice, use_row::Area};
    use af_home::{
        command::{HomeAction, Prompt},
        data::HomeData,
        rate::HomeSpeed,
        save::write_save,
        sim::HomeSetup,
        testkit::{act, home_with, month_after, play_a_month, run_to_tick, start_day1},
        time::{HomeTick, dawn_of},
    };
    use bevy::{
        input::ButtonState,
        picking::PickingSettings,
        text::TextLayoutInfo,
        ui_widgets::{Activate, ButtonPlugin},
    };
    use gt_settings::{DialogAnswer, DialogDelete, PauseMenu};

    use super::*;
    use crate::{
        home::{
            cards::{
                BackToTheSavedMonthButton, FreeUseLater, NewMonthButton, SummaryDialog,
                card_homes::free_use_sim,
            },
            hud::{FlyQueue, HomeHud},
            hud_alerts::HomeAlerts,
            hud_model::{Alert, AlertKind},
            input::PreviousSpeed,
            layout::Place,
            month_window::OpenTheMonth,
            pick::HomeSelection,
            reach_tick, save_on_disk,
            save_slot::set_aside_path,
            texts,
            unread_days::fixtures::{
                FINISHED_DAYS_UNREAD, PAST_DAYS_UNREAD, block_the_copy, with_unread_days,
                write_unread_days,
            },
        },
        tests::{Scratch, app as battle_app, launch_app_with, tap},
        widgets::ui_fixtures::{
            SCREEN, WINDOW_VIEWS, WindowCase, add_ui_layout, face, is_seen_beside_or_over,
            load_theme_fonts, open_the_screen, parts, point_at, press_at, queue_button,
            queue_motion, rect_on_screen, release, resize_view,
        },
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
        let setup = HomeSetup::first_month(1);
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

    fn cursor(app: &mut App) -> DialogCursor {
        let world = app.world_mut();
        let mut cursors = world.query_filtered::<&DialogCursor, With<SlotWindow>>();
        *cursors.single(world).expect("one slot window")
    }

    fn is_asking(app: &mut App) -> bool {
        cursor(app).asking().is_some()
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
        tap(app, KeyCode::ArrowRight);
        tap(app, KeyCode::Enter);
    }

    /// Cancel is lit when a question is asked.
    fn answer_no(app: &mut App) {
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

    /// How long a test waits for the autosave.
    const AUTOSAVE_LIMIT: Duration = Duration::from_secs(10);

    /// Runs the app until the save file holds the Month as it stands now.
    fn until_the_autosave_is_written(app: &mut App) {
        let (path, tick) = (game(app).save_path.clone(), game(app).sim.tick());
        let deadline = Instant::now() + AUTOSAVE_LIMIT;
        while !read_save(&path).is_ok_and(|file| file.state.tick == tick) {
            assert!(
                Instant::now() < deadline,
                "the autosave of tick {tick} was not written"
            );
            app.update();
            std::thread::yield_now();
        }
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
    fn a_slot_of_a_later_month_shows_the_date_the_clock_had() {
        let scratch = Scratch::new("slots-save-later-month");
        let mut app = live_home(&scratch, &[]);
        let mut first = home_with(
            HomeData::builtin().unwrap(),
            HomeSetup::first_month(1),
            game(&app).sim.pack().cloned(),
        );
        play_a_month(&mut first, "PLA-2c", Area::People);
        stand_at(&mut app, month_after(&first), HomeSpeed::Paused);
        open(&mut app, SlotList::Save);
        tap(&mut app, KeyCode::Enter);
        assert_eq!(
            row(&mut app, FIRST).detail,
            "Month 2, day 16, Dawn, just now"
        );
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

    /// Saves over the used `slot` in the open Save window.
    fn save_over(app: &mut App, slot: Slot) {
        light(app, slot);
        tap(app, KeyCode::Enter);
        answer_yes(app);
    }

    #[test]
    fn a_slot_with_unread_past_days_is_kept_before_it_is_saved_over() {
        let scratch = Scratch::new("slots-unread-days");
        let mut app = live_home(&scratch, &[]);
        let path = slot_path(&scratch, SECOND);
        let old = write_unread_days(&path);
        let kept = set_aside_path(&path);
        stand_at(&mut app, evening_of_day_5(), HomeSpeed::Paused);
        open(&mut app, SlotList::Save);

        let block = block_the_copy(&kept);
        save_over(&mut app, SECOND);
        assert_eq!(fs::read(&path).unwrap(), old);
        let failed = HomeText::builtin().unwrap();
        assert_eq!(window(&mut app).1.hint, failed.line("saves.save_failed"));

        fs::remove_dir(block).unwrap();
        save_over(&mut app, SECOND);
        assert_eq!(hash_in(&path), game(&app).sim.state_hash());
        assert_eq!(fs::read(&kept).unwrap(), old);
        save_over(&mut app, SECOND);
        assert_eq!(
            set_aside_path(&path),
            path.with_file_name("save-2.bad-2.ron")
        );
        // The kept file is no slot of the list.
        assert_eq!(window(&mut app).0.len(), usize::from(PLAYER_SLOTS));
    }

    /// The game saves no finished Month in a slot, so nothing else keeps one that was put there.
    #[test]
    fn a_finished_month_in_a_slot_is_kept_with_its_unread_days_before_it_is_saved_over() {
        let scratch = Scratch::new("slots-unread-days-finished");
        let mut app = live_home(&scratch, &[]);
        let path = slot_path(&scratch, SECOND);
        write_save(&path, &with_unread_days(closed_month())).unwrap();
        let old = fs::read(&path).unwrap();
        let kept = set_aside_path(&path);
        stand_at(&mut app, evening_of_day_5(), HomeSpeed::Paused);

        open(&mut app, SlotList::Save);
        save_over(&mut app, SECOND);

        assert_eq!(hash_in(&path), game(&app).sim.state_hash());
        assert_eq!(fs::read(&kept).unwrap(), old);
    }

    fn times_alerted(app: &App, words: &str) -> usize {
        let alerts = app.world().resource::<HomeAlerts>().0.list();
        alerts.iter().filter(|alert| alert.text == words).count()
    }

    #[test]
    fn a_loaded_slot_with_unread_past_days_says_so_once_and_stays_as_it_was() {
        let scratch = Scratch::new("slots-unread-days-loaded");
        let mut app = live_home(&scratch, &[]);
        let path = slot_path(&scratch, FIRST);
        let old = write_unread_days(&path);

        load(&mut app, FIRST);
        frames(&mut app, 5);

        assert_eq!(game(&app).sim.day(), 8);
        assert_eq!(times_alerted(&app, PAST_DAYS_UNREAD), 1);
        assert_eq!(times_alerted(&app, FINISHED_DAYS_UNREAD), 0);
        assert_eq!(fs::read(&path).unwrap(), old);
    }

    #[test]
    fn a_slot_keeps_the_past_days_of_its_month() {
        let scratch = Scratch::new("slots-day-book");
        let mut app = live_home(&scratch, &[]);
        stand_at(&mut app, evening_of_day_5(), HomeSpeed::Paused);
        let days = game(&app).sim.day_book().clone();
        assert_eq!(days.pages().len(), 5);
        open(&mut app, SlotList::Save);
        tap(&mut app, KeyCode::Enter);
        let stored = read_save(&slot_path(&scratch, FIRST)).unwrap();
        assert_eq!(stored.day_book, days);

        let mut app = live_home(&scratch, &[]);
        load(&mut app, FIRST);
        assert_eq!(game(&app).sim.day_book(), &days);
    }

    #[test]
    fn enter_twice_changes_nothing() {
        for (list, asks) in [
            (SlotList::Save, KeyCode::Enter),
            (SlotList::Load, KeyCode::Enter),
            (SlotList::Load, KeyCode::Delete),
        ] {
            let scratch = Scratch::new("slots-enter-twice");
            let mut app = live_home(&scratch, &[]);
            let path = slot_path(&scratch, FIRST);
            write_save(&path, &staged("board_day8")).unwrap();
            let saved = fs::read(&path).unwrap();
            stand_at(&mut app, evening_of_day_5(), HomeSpeed::Paused);
            let running = game(&app).sim.state_hash();
            open(&mut app, list);

            tap(&mut app, asks);
            assert!(is_asking(&mut app));
            tap(&mut app, KeyCode::Enter);
            assert!(!is_asking(&mut app));
            frames(&mut app, 2);
            assert_eq!(fs::read(&path).unwrap(), saved, "{list:?} {asks:?}");
            assert_eq!(game(&app).sim.state_hash(), running);
            assert_eq!(phase(&app), MatchPhase::PauseMenu);
        }
    }

    #[test]
    fn a_save_that_cannot_be_written_says_so_in_the_window() {
        let scratch = Scratch::new("slots-save-failed");
        let mut app = live_home(&scratch, &[]);
        let job = game(&app).save_job();
        app.world_mut()
            .resource_mut::<SaveWriter>()
            .flush(job)
            .unwrap();
        assert_eq!(app.world().resource::<HomeActivity>().totals().1, 1);
        open(&mut app, SlotList::Save);
        fs::write(scratch.0.join("save-slots"), "a file, not a folder").unwrap();
        tap(&mut app, KeyCode::Enter);
        assert_eq!(app.world().resource::<HomeActivity>().totals().1, 2);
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
        tap(&mut app, KeyCode::ArrowRight);

        let in_flight = game(&app).save_job();
        stand_at(&mut app, month_at(dawn_of(8) + 60), HomeSpeed::Paused);
        let queued = game(&app).save_job();
        let mut writer = app.world_mut().resource_mut::<SaveWriter>();
        writer.submit(in_flight);
        assert_eq!(writer.start_next(), None);
        writer.submit(queued);
        tap(&mut app, KeyCode::Enter);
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
        use crate::home::trial_card::TrialCard;

        let scratch = Scratch::new("slots-load-record");
        let record = scratch.0.join("record.log");
        let mut app = live_home(&scratch, &["--home-record", record.to_str().unwrap()]);
        stand_at(&mut app, evening_of_day_5(), HomeSpeed::One);
        reach_tick(&mut app, dawn_of(6));
        let recorded = fs::read(&record).unwrap();
        write_save(&slot_path(&scratch, FIRST), &evening_of_day_5().save()).unwrap();

        // Long Count's Trial still owns Escape before the next dawn step.
        // Put it aside so the next Escape opens Pause and the load window.
        assert_eq!(count::<TrialCard>(&mut app), 1);
        tap(&mut app, KeyCode::Escape);
        assert_eq!(count::<TrialCard>(&mut app), 0);
        assert_eq!(phase(&app), MatchPhase::Running);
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

    /// The keys of the picture run ff596d3f: Escape on the load question keeps the light on its row,
    /// and Down steps on from there, round past the last row to the autosave.
    #[test]
    fn escape_on_the_load_question_leaves_the_arrows_at_its_row() {
        let scratch = Scratch::new("slots-load-cancel-arrows");
        let mut app = live_home(&scratch, &[]);
        let fifth = Slot::Player(5);
        for path in [FIRST, THIRD, fifth].map(|slot| slot_path(&scratch, slot)) {
            write_save(&path, &staged("board_day8")).unwrap();
        }
        write_save(&autosave_path(&scratch), &staged("board_day8")).unwrap();
        fs::write(slot_path(&scratch, FOURTH), "not a save").unwrap();
        open(&mut app, SlotList::Load);
        assert_eq!(
            window(&mut app).0,
            [Slot::Autosave, FIRST, THIRD, FOURTH, fifth]
        );

        light(&mut app, FIRST);
        tap(&mut app, KeyCode::Enter);
        assert_eq!(cursor(&mut app).asking(), Some((1, Asked::Pick)));
        tap(&mut app, KeyCode::Escape);
        assert!(!is_asking(&mut app));
        assert_eq!(phase(&app), MatchPhase::PauseMenu);
        for lit in [THIRD, FOURTH, fifth, Slot::Autosave] {
            tap(&mut app, KeyCode::ArrowDown);
            let (slots, _, at) = window(&mut app);
            assert_eq!(slots[at], lit);
        }
    }

    #[test]
    fn the_hint_names_the_delete_key_only_where_a_save_can_be_deleted() {
        let scratch = Scratch::new("slots-delete-hint");
        let mut app = live_home(&scratch, &[]);
        open(&mut app, SlotList::Save);
        assert_eq!(window(&mut app).1.hint, "Pick a slot to save in.");
        tap(&mut app, KeyCode::Escape);
        tap(&mut app, KeyCode::Escape);

        // The autosave cannot be deleted.
        write_save(&autosave_path(&scratch), &staged("board_day8")).unwrap();
        open(&mut app, SlotList::Load);
        assert_eq!(window(&mut app).0, [Slot::Autosave]);
        assert_eq!(window(&mut app).1.hint, "Pick a saved game.");
        tap(&mut app, KeyCode::Escape);
        tap(&mut app, KeyCode::Escape);

        write_save(&slot_path(&scratch, FIRST), &staged("board_day8")).unwrap();
        for (list, hint) in [
            (
                SlotList::Save,
                "Pick a slot to save in. Del deletes the lit one.",
            ),
            (
                SlotList::Load,
                "Pick a saved game. Del deletes the lit one.",
            ),
        ] {
            open(&mut app, list);
            assert_eq!(window(&mut app).1.hint, hint);
            tap(&mut app, KeyCode::Escape);
            tap(&mut app, KeyCode::Escape);
        }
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

    // Finished Months (owner, 23/12/2026).

    /// A finished Month kept beside the scratch save under `number`, written that many days after
    /// 1 January 1970.
    fn keep_a_month(scratch: &Scratch, number: u32) -> PathBuf {
        let path = scratch
            .0
            .join("save-slots")
            .join(format!("finished-{number}-{number:016x}.ron"));
        write_save(&path, &closed_month()).unwrap();
        let file = fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(u64::from(number) * DAY))
            .unwrap();
        path
    }

    /// Keeps the finished Month of the autosave as the write that replaces it does.
    fn keep_the_autosaves_month(scratch: &Scratch) {
        let rules = HomeData::builtin().unwrap();
        save_on_disk::keep_before_replacing(&autosave_path(scratch), &rules).unwrap();
    }

    fn row_names(app: &mut App) -> Vec<String> {
        let rows = window(app).1.rows;
        rows.into_iter().map(|row| row.name).collect()
    }

    /// Lights the first row whose name starts with `name`, and gives the row as it is.
    fn light_named(app: &mut App, name: &str) -> DialogRow {
        let (_, dialog, _) = window(app);
        let wanted = dialog
            .rows
            .iter()
            .position(|row| row.name.starts_with(name))
            .unwrap_or_else(|| panic!("no row named {name}"));
        while window(app).2 != wanted {
            tap(app, KeyCode::ArrowDown);
        }
        dialog.rows[wanted].clone()
    }

    fn load_a_finished_month(app: &mut App) {
        open(app, SlotList::Load);
        light_named(app, "Finished Month");
        tap(app, KeyCode::Enter);
        answer_yes(app);
        frames(app, 2);
    }

    #[test]
    fn rule_2_the_autosave_that_follows_a_loaded_slot_keeps_the_finished_month() {
        let scratch = Scratch::new("slots-finished-follows");
        let mut app = live_home(&scratch, &[]);
        write_save(&autosave_path(&scratch), &closed_month()).unwrap();
        let finished = fs::read(autosave_path(&scratch)).unwrap();
        write_save(&slot_path(&scratch, FIRST), &staged("board_day8")).unwrap();

        load(&mut app, FIRST);
        app.world_mut().write_message(AppExit::Success);
        app.update();

        let kept = finished_months::kept_months(&autosave_path(&scratch));
        assert_eq!(kept.len(), 1);
        assert_eq!(fs::read(&kept[0].path).unwrap(), finished);
        assert_eq!(
            hash_in(&autosave_path(&scratch)),
            game(&app).sim.state_hash()
        );
    }

    #[test]
    fn rule_6_a_finished_month_is_deleted_only_after_the_question_of_a_slot() {
        let scratch = Scratch::new("slots-finished-delete");
        let mut app = live_home(&scratch, &[]);
        let path = keep_a_month(&scratch, 2);
        open(&mut app, SlotList::Load);
        let question = light_named(&mut app, "Finished Month").delete.unwrap();
        assert_eq!(question.text, "Delete Finished Month 2?");
        assert_eq!(question.hint, "You cannot get it back.");

        tap(&mut app, KeyCode::Delete);
        answer_no(&mut app);
        assert!(path.exists());

        tap(&mut app, KeyCode::Delete);
        answer_yes(&mut app);
        assert!(!path.exists());
        assert!(window(&mut app).1.rows.is_empty());
    }

    #[test]
    fn rule_6_the_question_says_when_the_autosave_goes_with_the_month() {
        let scratch = Scratch::new("slots-finished-autosave-goes");
        let mut app = live_home(&scratch, &[]);
        let save = autosave_path(&scratch);
        write_save(&save, &closed_month()).unwrap();
        keep_the_autosaves_month(&scratch);
        open(&mut app, SlotList::Load);

        let question = light_named(&mut app, "Finished Month").delete.unwrap();
        assert_eq!(
            question.hint,
            "The autosave still holds this Month and is deleted with it. You cannot get it back."
        );
        tap(&mut app, KeyCode::Delete);
        answer_yes(&mut app);

        assert!(!save.exists());
        assert!(finished_months::kept_months(&save).is_empty());
    }

    #[test]
    fn rule_7_the_load_window_lists_finished_months_under_the_slots_newest_first() {
        let scratch = Scratch::new("slots-finished-listed");
        let mut app = live_home(&scratch, &[]);
        keep_a_month(&scratch, 1);
        keep_a_month(&scratch, 2);
        for path in [slot_path(&scratch, FIRST), autosave_path(&scratch)] {
            write_save(&path, &staged("board_day8")).unwrap();
        }

        open(&mut app, SlotList::Save);
        assert_eq!(window(&mut app).1.rows.len(), usize::from(PLAYER_SLOTS));
        tap(&mut app, KeyCode::Escape);
        tap(&mut app, KeyCode::Escape);

        open(&mut app, SlotList::Load);
        assert_eq!(
            row_names(&mut app),
            ["Autosave", "Slot 1", "Finished Month 2", "Finished Month 1",]
        );
        let finished = light_named(&mut app, "Finished Month");
        assert!(finished.enabled);
        assert!(
            finished.detail.starts_with("Month ") && finished.detail.ends_with(" days ago"),
            "{}",
            finished.detail
        );
    }

    #[test]
    fn rule_7_many_finished_months_scroll_with_each_name_on_one_line() {
        // More than the largest window has room for.
        const MONTHS: usize = 24;
        let scratch = Scratch::new("slots-finished-scroll");
        for number in 1..=MONTHS as u32 {
            keep_a_month(&scratch, number);
        }
        let (mut app, screen) = home_on_screen(&scratch);
        open_fully(&mut app, SlotList::Load);
        for (size, scale) in WINDOW_VIEWS {
            resize_view(&mut app, screen, size, scale);
            // The last step wraps round to the first row.
            for lit in 0..MONTHS {
                let drawn = Drawn::of(&mut app);
                assert_eq!(window(&mut app).2, lit);
                let in_view = drawn.rows_in_view(&app);
                assert!(in_view.len() < MONTHS);
                let row = drawn.rows(&app)[lit];
                assert!(in_view.contains(&row), "row {lit} at {size}");
                let face = face(&app, row);
                assert_near(rect_on_screen(&app, face).height(), ROW_HEIGHT_PX);
                let name = parts(&app, face)[0];
                assert_eq!(lines_of(&app, name), 1, "row {lit} at {size}");
                tap(&mut app, KeyCode::ArrowDown);
                frames(&mut app, 5);
            }
        }
    }

    #[test]
    fn a_finished_month_keeps_its_past_days_and_shows_them_when_it_is_looked_at() {
        let scratch = Scratch::new("slots-finished-day-book");
        let mut app = live_home(&scratch, &[]);
        let mut finished = home_with(
            HomeData::builtin().unwrap(),
            HomeSetup::first_month(1),
            game(&app).sim.pack().cloned(),
        );
        play_a_month(&mut finished, "PLA-2c", Area::People);
        let days = finished.day_book().clone();
        assert_eq!(days.pages().len(), 45);
        write_save(&autosave_path(&scratch), &finished.save()).unwrap();
        keep_the_autosaves_month(&scratch);
        stand_at(&mut app, evening_of_day_5(), HomeSpeed::Paused);

        load_a_finished_month(&mut app);

        assert_eq!(game(&app).sim.state_hash(), finished.state_hash());
        assert_eq!(game(&app).sim.day_book(), &days);
    }

    #[test]
    fn the_month_of_a_finished_month_that_is_looked_at_says_its_last_day() {
        let scratch = Scratch::new("slots-finished-month-title");
        let (mut app, _) = home_on_screen(&scratch);
        keep_a_month(&scratch, 1);
        stand_at(&mut app, evening_of_day_5(), HomeSpeed::Paused);
        open_the_month_on(&mut app, "Day 5 of 45");
        tap(&mut app, KeyCode::KeyM);

        load_a_finished_month(&mut app);

        open_the_month_on(&mut app, "Day 45 of 45");
    }

    fn open_the_month_on(app: &mut App, title: &str) {
        app.world_mut().trigger(OpenTheMonth);
        frames(app, 4);
        let words = texts::<Text>(app);
        assert!(words.iter().any(|line| line == title), "{words:?}");
    }

    #[test]
    fn a_finished_month_with_unread_days_says_that_its_file_still_holds_them() {
        let scratch = Scratch::new("slots-finished-unread-days");
        let mut app = live_home(&scratch, &[]);
        let path = keep_a_month(&scratch, 1);
        write_save(&path, &with_unread_days(closed_month())).unwrap();
        let old = fs::read(&path).unwrap();
        stand_at(&mut app, evening_of_day_5(), HomeSpeed::Paused);

        load_a_finished_month(&mut app);

        assert!(game(&app).sim.ledger().closed);
        assert_eq!(times_alerted(&app, FINISHED_DAYS_UNREAD), 1);
        assert_eq!(times_alerted(&app, PAST_DAYS_UNREAD), 0);
        go_back(&mut app);
        assert_eq!(fs::read(&path).unwrap(), old);
    }

    #[test]
    fn the_sentence_about_unread_days_is_seen_while_the_summary_of_the_finished_month_is_open() {
        let scratch = Scratch::new("slots-finished-unread-days-seen");
        let (mut app, _) = home_on_screen(&scratch);
        let path = keep_a_month(&scratch, 1);
        write_save(&path, &with_unread_days(closed_month())).unwrap();
        stand_at(&mut app, evening_of_day_5(), HomeSpeed::Paused);

        load_a_finished_month(&mut app);
        frames(&mut app, 20);

        let world = app.world_mut();
        let mut summaries = world.query_filtered::<Entity, With<SummaryDialog>>();
        let summary = summaries.single(world).expect("the summary");
        assert!(!rect_on_screen(&app, summary).is_empty());
        assert!(is_seen_beside_or_over(
            &mut app,
            FINISHED_DAYS_UNREAD,
            summary
        ));
    }

    #[test]
    fn rule_8_looking_at_a_finished_month_shows_its_summary_and_never_writes_the_save() {
        let scratch = Scratch::new("slots-finished-look");
        let mut app = live_home(&scratch, &[]);
        stand_at(&mut app, evening_of_day_5(), HomeSpeed::Paused);
        let running = game(&app).sim.state_hash();
        keep_a_month(&scratch, 1);

        load_a_finished_month(&mut app);
        let before = fs::read(autosave_path(&scratch)).unwrap();
        assert!(game(&app).sim.ledger().closed);
        assert_eq!(count::<SummaryDialog>(&mut app), 1);
        set_speed(&mut app, HomeSpeed::One);
        frames(&mut app, 20);
        assert_eq!(fs::read(autosave_path(&scratch)).unwrap(), before);

        assert_eq!(count::<NewMonthButton>(&mut app), 0);
        go_back(&mut app);
        assert_eq!(game(&app).sim.state_hash(), running);
    }

    #[test]
    fn rule_8_the_running_month_is_saved_before_a_finished_one_is_looked_at() {
        let scratch = Scratch::new("slots-finished-saved-first");
        let mut app = live_home(&scratch, &[]);
        stand_at(&mut app, evening_of_day_5(), HomeSpeed::Paused);
        let running = game(&app).sim.state_hash();
        keep_a_month(&scratch, 1);

        load_a_finished_month(&mut app);
        assert_eq!(hash_in(&autosave_path(&scratch)), running);

        go_back(&mut app);
        assert_eq!(game(&app).sim.state_hash(), running);
    }

    #[test]
    fn rule_8_back_with_no_running_month_in_the_save_begins_a_new_one() {
        let no_running_month: [fn(&Path); 3] = [
            |save| write_save(save, &closed_month()).unwrap(),
            |save| fs::write(save, "not a save").unwrap(),
            |save| fs::remove_file(save).unwrap(),
        ];
        for (case, change) in no_running_month.into_iter().enumerate() {
            let scratch = Scratch::new(&format!("slots-finished-back-new-{case}"));
            let mut app = live_home(&scratch, &[]);
            keep_a_month(&scratch, 1);
            load_a_finished_month(&mut app);
            change(&autosave_path(&scratch));

            go_back(&mut app);

            assert!(!game(&app).sim.ledger().closed, "case {case}");
            assert_eq!(game(&app).sim.day(), 1, "case {case}");
        }
    }

    #[test]
    fn rule_8_back_opens_the_running_month_of_a_launch_with_new_too() {
        let scratch = Scratch::new("slots-finished-back-flag-new");
        let mut app = live_home(&scratch, &["--new"]);
        stand_at(&mut app, evening_of_day_5(), HomeSpeed::Paused);
        let running = game(&app).sim.state_hash();
        keep_a_month(&scratch, 1);
        load_a_finished_month(&mut app);

        go_back(&mut app);

        assert_eq!(game(&app).sim.state_hash(), running);
    }

    #[test]
    fn rule_8_nothing_is_looked_at_while_the_running_month_cannot_be_saved() {
        let scratch = Scratch::new("slots-finished-save-blocked");
        let mut app = live_home(&scratch, &[]);
        stand_at(&mut app, evening_of_day_5(), HomeSpeed::Paused);
        let running = game(&app).sim.state_hash();
        keep_a_month(&scratch, 1);
        // No file can take the place of a folder.
        fs::create_dir(autosave_path(&scratch)).unwrap();

        load_a_finished_month(&mut app);

        assert_eq!(game(&app).sim.state_hash(), running);
        assert_eq!(
            window(&mut app).1.hint,
            "Nothing was loaded: the game you are in could not be saved first."
        );
    }

    #[test]
    fn rule_2_a_finished_month_whose_save_failed_is_kept_when_another_is_looked_at() {
        let scratch = Scratch::new("slots-finished-left-for-a-look");
        let mut app = live_home(&scratch, &[]);
        keep_a_month(&scratch, 1);
        let closed = stand_at_an_unsaved_close(&mut app);

        load_a_finished_month(&mut app);

        let kept = finished_months::kept_months(&autosave_path(&scratch));
        assert_eq!((kept.len(), kept[0].number), (2, 2));
        assert_eq!(kept[0].hash, closed);
        assert_eq!(hash_in(&kept[0].path), closed);
    }

    fn go_back(app: &mut App) {
        let world = app.world_mut();
        let back = world
            .query_filtered::<Entity, With<BackToTheSavedMonthButton>>()
            .single(world)
            .expect("the summary's Back");
        world.trigger(Activate { entity: back });
        frames(app, 2);
        assert_eq!(
            *app.world().resource::<State<AppState>>().get(),
            AppState::Home
        );
    }

    /// Stands Home on a Month that has just closed and whose save could not be written.
    fn stand_at_an_unsaved_close(app: &mut App) -> u64 {
        let pack = builtin_slice().ok();
        let month = HomeSim::from_save(HomeData::builtin().unwrap(), closed_month(), pack).unwrap();
        let hash = month.state_hash();
        stand_at(app, month, HomeSpeed::Paused);
        hash
    }

    #[test]
    fn rule_2_a_finished_month_whose_save_failed_is_kept_when_another_game_is_loaded() {
        let scratch = Scratch::new("slots-finished-left");
        let mut app = live_home(&scratch, &[]);
        write_save(&slot_path(&scratch, FIRST), &staged("board_day8")).unwrap();
        let closed = stand_at_an_unsaved_close(&mut app);

        load(&mut app, FIRST);

        assert_ne!(game(&app).sim.state_hash(), closed);
        let kept = finished_months::kept_months(&autosave_path(&scratch));
        assert_eq!(kept.len(), 1);
        assert_eq!(hash_in(&kept[0].path), closed);
    }

    #[cfg(unix)]
    #[test]
    fn rule_4_nothing_is_loaded_while_the_finished_month_left_cannot_be_kept() {
        use std::os::unix::fs::PermissionsExt;

        let scratch = Scratch::new("slots-finished-left-blocked");
        let mut app = live_home(&scratch, &[]);
        write_save(&slot_path(&scratch, FIRST), &staged("board_day8")).unwrap();
        let closed = stand_at_an_unsaved_close(&mut app);
        let folder = scratch.0.join("save-slots");
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o500)).unwrap();

        load(&mut app, FIRST);

        fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(game(&app).sim.state_hash(), closed);
        assert_eq!(
            window(&mut app).1.hint,
            "Nothing was loaded: the game you are in could not be saved first."
        );
    }

    #[test]
    fn rule_6_a_month_deleted_on_its_own_summary_does_not_come_back_at_quitting() {
        let scratch = Scratch::new("slots-finished-stays-deleted");
        let mut app = live_home(&scratch, &[]);
        let save = autosave_path(&scratch);
        write_save(&save, &closed_month()).unwrap();
        keep_the_autosaves_month(&scratch);
        stand_at_an_unsaved_close(&mut app);
        open(&mut app, SlotList::Load);
        light_named(&mut app, "Finished Month");
        tap(&mut app, KeyCode::Delete);
        answer_yes(&mut app);
        assert!(!save.exists());

        app.world_mut().write_message(AppExit::Success);
        app.update();

        assert!(!save.exists());
        assert!(finished_months::kept_months(&save).is_empty());
    }

    #[test]
    fn rule_8_quitting_from_a_finished_month_writes_nothing() {
        let scratch = Scratch::new("slots-finished-quit");
        let mut app = live_home(&scratch, &[]);
        stand_at(&mut app, evening_of_day_5(), HomeSpeed::Paused);
        keep_a_month(&scratch, 1);

        load_a_finished_month(&mut app);
        let before = fs::read(autosave_path(&scratch)).unwrap();
        app.world_mut().write_message(AppExit::Success);
        app.update();

        assert_eq!(fs::read(autosave_path(&scratch)).unwrap(), before);
    }

    #[test]
    fn rule_9_a_kept_file_that_cannot_be_read_is_grey_and_loads_nothing() {
        let scratch = Scratch::new("slots-finished-damaged");
        let mut app = live_home(&scratch, &[]);
        let path = keep_a_month(&scratch, 1);
        fs::write(&path, "(format: 1, game:").unwrap();
        let running = game(&app).sim.state_hash();
        open(&mut app, SlotList::Load);

        let damaged = light_named(&mut app, "Finished Month");

        assert!(!damaged.enabled);
        assert_eq!(damaged.name, "Finished Month 1");
        assert_eq!(damaged.detail, "This save cannot be read.");
        tap(&mut app, KeyCode::Enter);
        frames(&mut app, 2);
        assert_eq!(game(&app).sim.state_hash(), running);
    }

    #[test]
    fn the_gap_gives_way_only_to_show_a_third_row() {
        for (rows, room, height, gap) in [
            (7, 400.0, 338.0, 44.0),
            (7, 233.0, 188.0, 44.0),
            (7, 182.0, 138.0, 44.0),
            (7, 170.0, 138.0, 32.0),
            (7, 160.0, 138.0, 22.0),
            (7, 159.0, 88.0, 44.0),
            (2, 120.0, 88.0, 32.0),
        ] {
            let fit = ListFit { height, gap };
            assert_eq!(ListFit::new(rows, room), fit, "{rows} rows in {room}");
        }
    }

    /// The three sizes and the scales the windows are measured at.
    const SIZES: [(UVec2, f32); 5] = [
        WINDOW_VIEWS[0],
        (WINDOW_VIEWS[0].0, 1.25),
        WINDOW_VIEWS[1],
        WINDOW_VIEWS[2],
        WINDOW_VIEWS[3],
    ];
    /// The rows of a full Load window in view at each of `SIZES`.
    const LOAD_ROWS_IN_VIEW: [usize; 5] = [4, 2, 7, 7, 7];

    /// Live Home with real text on a screen of `SCREEN`, and that screen.
    fn home_on_screen(scratch: &Scratch) -> (App, Entity) {
        let mut app = live_home_with(scratch, &[], |app| {
            add_ui_layout(app);
            app.add_plugins(ButtonPlugin);
        });
        let screen = open_the_screen(&mut app);
        // `gt_settings` gives a new window its stored size.
        app.update();
        load_theme_fonts(&mut app);
        resize_view(&mut app, screen, SCREEN, 1.0);
        (app, screen)
    }

    /// Opens the window of `list` and waits until it has eased in to its full size.
    fn open_fully(app: &mut App, list: SlotList) {
        open(app, list);
        frames(app, 20);
    }

    /// Saves with the longest detail a row can show: the Commons of day 45, 59 minutes ago.
    fn fill_every_slot(scratch: &Scratch) {
        let mut file = staged("board_day8");
        file.data_hash ^= 1;
        file.state.ledger.day = 45;
        file.state.tick = dawn_of(45) + 120;
        let written = SystemTime::now() - Duration::from_secs(59 * MINUTE);
        let slots = (1..=PLAYER_SLOTS).map(|n| slot_path(scratch, Slot::Player(n)));
        for path in slots.chain([autosave_path(scratch)]) {
            write_save(&path, &file).unwrap();
            let saved = fs::File::options().write(true).open(&path).unwrap();
            saved.set_modified(written).unwrap();
        }
    }

    /// The parts of the drawn slot window, from the top.
    struct Drawn {
        panel: Entity,
        title: Entity,
        hint: Entity,
        viewport: Entity,
        buttons: Vec<Entity>,
        sign: Option<Entity>,
    }

    impl Drawn {
        fn of(app: &mut App) -> Self {
            let world = app.world_mut();
            let mut windows = world.query_filtered::<Entity, With<SlotWindow>>();
            let dialog = windows.single(world).unwrap();
            let panel = parts(app, dialog)[0];
            let &[title, hint, viewport, footer] = parts(app, panel) else {
                panic!("a title, a hint, a list and buttons");
            };
            let is_sign = |part: &Entity| app.world().get::<whole_rows::SignOf>(*part).is_some();
            let (signs, buttons): (Vec<_>, Vec<_>) =
                parts(app, footer).iter().copied().partition(is_sign);
            Self {
                panel,
                title,
                hint,
                viewport,
                buttons,
                sign: signs.first().copied(),
            }
        }

        fn rows<'a>(&self, app: &'a App) -> &'a [Entity] {
            parts(app, parts(app, self.viewport)[0])
        }

        fn rows_in_view(&self, app: &App) -> Vec<Entity> {
            let view = rect_on_screen(app, self.viewport);
            let in_view = |row: &Entity| {
                let row = rect_on_screen(app, *row);
                row.min.y < view.max.y && row.max.y > view.min.y
            };
            self.rows(app).iter().copied().filter(in_view).collect()
        }

        fn shows_the_list(&self, app: &App) -> bool {
            app.world().get::<Node>(self.viewport).unwrap().display != Display::None
        }

        /// The insets that every window has, and a row of buttons one button height under `content`.
        fn assert_frame(&self, app: &mut App, content: Entity, size: UVec2, scale: f32) {
            let last = *self.buttons.last().unwrap();
            WindowCase {
                name: "Saved games",
                panel: self.panel,
                first: self.title,
                content,
                actions: face(app, self.buttons[0]),
                last: face(app, last),
            }
            .check(app, &[], crate::ui_theme::DIALOG_INSET_PX);
            let frame = rect_on_screen(app, self.panel);
            let screen = Rect::from_corners(Vec2::ZERO, size.as_vec2() / scale);
            assert_inside(frame, screen);
            assert_near(frame.width(), self.width(app, screen));
            let buttons: Vec<_> = self
                .buttons
                .iter()
                .map(|&button| rect_on_screen(app, button))
                .collect();
            let content = rect_on_screen(app, content);
            assert_near(buttons[0].min.y - content.max.y, ACTION_HEIGHT_PX);
            for button in &buttons {
                assert_near(button.height(), ACTION_HEIGHT_PX);
            }
            for pair in buttons.windows(2) {
                assert_near(pair[1].min.x - pair[0].max.x, ACTION_GAP_PX);
            }
        }

        /// `WINDOW_WIDTH_PX`, or less where the theme's share of `screen` is less.
        fn width(&self, app: &App, screen: Rect) -> f32 {
            let Val::Percent(share) = app.world().get::<Node>(self.panel).unwrap().max_width else {
                panic!("the theme bounds the window by a share of the screen");
            };
            WINDOW_WIDTH_PX.min(screen.width() * share / 100.0)
        }

        /// The Delete on each row in view that has one, by the row's number.
        fn deletes_in_view(&self, app: &App) -> Vec<(usize, Entity)> {
            let in_view = self.rows_in_view(app);
            let rows = self.rows(app).iter().enumerate();
            rows.filter(|(_, row)| in_view.contains(*row))
                .filter_map(|(number, &row)| {
                    let parts = parts(app, face(app, row));
                    let is_delete =
                        |part: &&Entity| app.world().get::<DialogDelete>(**part).is_some();
                    parts.iter().find(is_delete).map(|&delete| (number, delete))
                })
                .collect()
        }

        /// `count` whole rows from the hint to the gap, and the sign when more lie below.
        fn assert_rows(&self, app: &App, count: usize) {
            let in_view = self.rows_in_view(app);
            assert_eq!(in_view.len(), count);
            let rows: Vec<_> = in_view
                .iter()
                .map(|&row| rect_on_screen(app, row))
                .collect();
            for row in &rows {
                assert_near(row.height(), ROW_HEIGHT_PX);
            }
            for pair in rows.windows(2) {
                assert_near(pair[1].min.y - pair[0].max.y, ACTION_GAP_PX);
            }
            let (first, last) = (rows[0], rows[count - 1]);
            let hint = rect_on_screen(app, self.hint);
            assert_near(first.min.y - hint.max.y, SECTION_GAP_PX);
            let view = rect_on_screen(app, self.viewport);
            assert_near(first.min.y - view.min.y, RING_ROOM_PX);
            assert_near(view.max.y - last.max.y, RING_ROOM_PX);

            let more_below = in_view.last() != self.rows(app).last();
            let sign = self.sign.expect("a sign that more rows lie below");
            let shown = *app.world().get::<Visibility>(sign).unwrap() != Visibility::Hidden;
            assert_eq!(shown, more_below);
            let gap = (last.max.y + rect_on_screen(app, self.buttons[0]).min.y) / 2.0;
            assert_near(rect_on_screen(app, sign).center().y, gap);
        }
    }

    /// Bevy lays out in whole physical pixels.
    fn assert_near(measured: f32, expected: f32) {
        assert!(
            (measured - expected).abs() <= 1.0,
            "{measured}, not {expected}"
        );
    }

    #[test]
    fn a_full_list_stands_in_whole_rows_one_button_height_over_the_buttons() {
        let scratch = Scratch::new("slots-layout-full");
        fill_every_slot(&scratch);
        let (mut app, screen) = home_on_screen(&scratch);
        open_fully(&mut app, SlotList::Save);
        for ((size, scale), count) in WINDOW_VIEWS.into_iter().zip([4, 6, 6, 6]) {
            resize_view(&mut app, screen, size, scale);
            let drawn = Drawn::of(&mut app);
            drawn.assert_rows(&app, count);
            let last = *drawn.rows_in_view(&app).last().unwrap();
            drawn.assert_frame(&mut app, last, size, scale);
            assert_eq!(drawn.buttons.len(), 1, "Back alone");
        }
    }

    #[test]
    fn a_load_window_without_a_save_has_its_hint_over_the_buttons() {
        let scratch = Scratch::new("slots-layout-none");
        let (mut app, screen) = home_on_screen(&scratch);
        open_fully(&mut app, SlotList::Load);
        for (size, scale) in WINDOW_VIEWS {
            resize_view(&mut app, screen, size, scale);
            let drawn = Drawn::of(&mut app);
            assert!(!drawn.shows_the_list(&app));
            drawn.assert_frame(&mut app, drawn.hint, size, scale);
            assert_eq!(drawn.buttons.len(), 1, "Back alone");
        }
    }

    #[test]
    fn a_question_has_cancel_left_and_lit_one_button_height_under_its_hint() {
        for (list, asks, lines) in [
            (SlotList::Save, KeyCode::Enter, 1.0),
            (SlotList::Load, KeyCode::Enter, 2.0),
            (SlotList::Load, KeyCode::Delete, 1.0),
        ] {
            let scratch = Scratch::new("slots-layout-question");
            fill_every_slot(&scratch);
            let (mut app, screen) = home_on_screen(&scratch);
            open_fully(&mut app, list);
            light(&mut app, FIRST);
            tap(&mut app, asks);
            assert!(!cursor(&mut app).yes_lit(), "Cancel is lit");
            for (size, scale) in WINDOW_VIEWS {
                resize_view(&mut app, screen, size, scale);
                let drawn = Drawn::of(&mut app);
                assert!(!drawn.shows_the_list(&app));
                let &LineHeight::Px(line) = app.world().get::<LineHeight>(drawn.hint).unwrap()
                else {
                    panic!("the theme sets the hint's line height");
                };
                let hint = rect_on_screen(&app, drawn.hint);
                assert_near(hint.height(), lines * line);
                drawn.assert_frame(&mut app, drawn.hint, size, scale);
                let answers: Vec<_> = drawn
                    .buttons
                    .iter()
                    .map(|&button| app.world().get::<DialogAnswer>(button).unwrap().yes)
                    .collect();
                assert_eq!(answers, [false, true]);
            }
        }
    }

    #[test]
    fn the_lit_row_scrolls_into_view_with_its_ring() {
        let scratch = Scratch::new("slots-layout-scroll");
        fill_every_slot(&scratch);
        let (mut app, screen) = home_on_screen(&scratch);
        open_fully(&mut app, SlotList::Load);
        for ((size, scale), count) in WINDOW_VIEWS.into_iter().zip([4, 7, 7, 7]) {
            resize_view(&mut app, screen, size, scale);
            // The last step wraps round to the first row.
            for lit in 0..=usize::from(PLAYER_SLOTS) {
                let drawn = Drawn::of(&mut app);
                assert_eq!(window(&mut app).2, lit);
                drawn.assert_rows(&app, count);
                let row = drawn.rows(&app)[lit];
                assert!(drawn.rows_in_view(&app).contains(&row), "row {lit}");
                let ring = FOCUS_RING_OFFSET_PX + FOCUS_RING_PX;
                let ringed = rect_on_screen(&app, face(&app, row)).inflate(ring);
                let view = rect_on_screen(&app, drawn.viewport);
                let panel = rect_on_screen(&app, drawn.panel);
                let free = Rect {
                    min: Vec2::new(panel.min.x, view.min.y),
                    max: Vec2::new(panel.max.x, view.max.y),
                };
                assert_inside(ringed, free.inflate(1.0));
                tap(&mut app, KeyCode::ArrowDown);
                frames(&mut app, 5);
            }
        }
    }

    /// The lines that the text `text` was laid out in.
    fn lines_of(app: &App, text: Entity) -> u32 {
        let layout = app.world().get::<TextLayoutInfo>(text).unwrap();
        let last = layout.glyphs.iter().map(|glyph| glyph.line_index).max();
        last.map_or(0, |last| last + 1)
    }

    /// Where the window is narrower than its own width the longest line takes two.
    #[test]
    fn the_words_of_a_row_stay_on_its_face_clear_of_its_delete() {
        let scratch = Scratch::new("slots-layout-words");
        fill_every_slot(&scratch);
        let (mut app, screen) = home_on_screen(&scratch);
        for ((size, scale), count) in SIZES.into_iter().zip(LOAD_ROWS_IN_VIEW) {
            resize_view(&mut app, screen, size, scale);
            open_fully(&mut app, SlotList::Load);
            assert_eq!(
                row(&mut app, FIRST).detail,
                "Month 2, day 15, Commons, 59 minutes ago, with earlier rules"
            );
            let drawn = Drawn::of(&mut app);
            drawn.assert_rows(&app, count);
            let screen_rect = Rect::from_corners(Vec2::ZERO, size.as_vec2() / scale);
            let capped = drawn.width(&app, screen_rect) < WINDOW_WIDTH_PX;
            let most_lines = if capped { 2 } else { 1 };
            for &row in drawn.rows(&app) {
                let face = face(&app, row);
                let room = room_for_words(&app, face);
                for &words in parts(&app, face) {
                    assert_inside(rect_on_screen(&app, words), room);
                }
            }
            let deletes = drawn.deletes_in_view(&app);
            assert_eq!(deletes.len(), count - 1, "all but the autosave");
            for (number, delete) in deletes {
                let face = face(&app, drawn.rows(&app)[number]);
                let &[_name, detail_room, _delete] = parts(&app, face) else {
                    panic!("a name, its detail and a Delete on row {number}");
                };
                let detail_text = parts(&app, detail_room)[0];
                let lines = lines_of(&app, detail_text);
                assert!(
                    (1..=most_lines).contains(&lines),
                    "{lines} lines on row {number} at {size} and {scale}"
                );
                let detail = rect_on_screen(&app, detail_text);
                assert_inside(detail, rect_on_screen(&app, detail_room).inflate(0.5));
                let Val::Px(gap) = app.world().get::<Node>(face).unwrap().column_gap else {
                    panic!("the row parts its words from its Delete by a gap");
                };
                let apart = rect_on_screen(&app, delete).min.x - detail.max.x;
                assert!(
                    apart >= gap - 1.0,
                    "{apart} on row {number} at {size} and {scale}"
                );
            }
            tap(&mut app, KeyCode::Escape);
            tap(&mut app, KeyCode::Escape);
        }
    }

    /// Prints the places for the walk, from the middle of the game's window in its pixels.
    #[test]
    fn each_rows_delete_stands_at_its_right_end_in_the_middle_of_its_height() {
        let scratch = Scratch::new("slots-layout-row-delete");
        fill_every_slot(&scratch);
        let (mut app, screen) = home_on_screen(&scratch);
        open_fully(&mut app, SlotList::Load);
        let ring = FOCUS_RING_OFFSET_PX + FOCUS_RING_PX;
        for ((size, scale), count) in SIZES.into_iter().zip(LOAD_ROWS_IN_VIEW) {
            resize_view(&mut app, screen, size, scale);
            let drawn = Drawn::of(&mut app);
            let middle = size.as_vec2() / scale / 2.0;
            let deletes = drawn.deletes_in_view(&app);
            assert_eq!(deletes.len(), count - 1, "all but the autosave");
            for (number, delete) in deletes {
                let face = face(&app, drawn.rows(&app)[number]);
                let button = rect_on_screen(&app, delete);
                let row = rect_on_screen(&app, face);
                assert_near(button.max.x, room_for_words(&app, face).max.x - 0.5);
                assert_near(button.center().y, row.center().y);
                assert_near(button.height(), ROW_DELETE_HEIGHT_PX);
                assert_inside(button.inflate(ring), row.inflate(1.0));
                let place = (button.center() - middle) * scale;
                let wide = button.size() * scale;
                println!("{size} at {scale}: row {number}'s Delete {wide} at {place}");
            }
            let back = rect_on_screen(&app, drawn.buttons[0]);
            let place = (back.center() - middle) * scale;
            println!("{size} at {scale}: Back {} at {place}", back.size() * scale);
        }
    }

    /// The question of a fast first click is drawn before the next one.
    fn click_fast(app: &mut App, screen: Entity, place: Vec2) {
        press_at(app, screen, place);
        release(app, screen);
    }

    /// Until a click is no longer the second half of a double click.
    fn wait_out_a_double_click(app: &mut App) {
        let interval = app
            .world()
            .resource::<PickingSettings>()
            .multi_click_interval;
        let now = |app: &App| app.world().resource::<Time<Real>>().elapsed();
        let end = now(app) + interval;
        while now(app) <= end {
            app.update();
        }
    }

    fn click_and_wait(app: &mut App, screen: Entity, place: Vec2) {
        click_fast(app, screen, place);
        wait_out_a_double_click(app);
    }

    fn click(app: &mut App, screen: Entity, button: Entity) {
        let middle = rect_on_screen(app, button).center();
        click_and_wait(app, screen, middle);
    }

    /// Double clicks `opener` where the yes of its question then stands, and gives that place. The
    /// key `asks` asks the same question.
    fn double_click_under_the_yes(
        app: &mut App,
        screen: Entity,
        opener: Rect,
        asks: KeyCode,
    ) -> Vec2 {
        tap(app, asks);
        let yes = Drawn::of(app).buttons[1];
        let shared = opener.intersect(rect_on_screen(app, yes));
        assert!(shared.size().min_element() > 10.0, "{shared:?}");
        tap(app, KeyCode::Escape);
        assert!(!is_asking(app));

        let place = shared.center();
        click_fast(app, screen, place);
        click_and_wait(app, screen, place);
        place
    }

    /// The Delete on row `number` of the slot window.
    fn row_delete(app: &mut App, number: usize) -> Entity {
        let world = app.world_mut();
        let mut deletes = world.query::<(Entity, &DialogDelete)>();
        deletes
            .iter(world)
            .find_map(|(delete, on)| (on.row == Some(number)).then_some(delete))
            .unwrap_or_else(|| panic!("no Delete on row {number}"))
    }

    /// Saves in `slots`, and their files.
    fn saved_in(scratch: &Scratch, slots: &[Slot]) -> Vec<PathBuf> {
        let paths: Vec<_> = slots.iter().map(|&slot| slot_path(scratch, slot)).collect();
        for path in &paths {
            write_save(path, &staged("board_day8")).unwrap();
        }
        paths
    }

    #[test]
    fn a_double_click_on_a_rows_delete_keeps_the_save() {
        let scratch = Scratch::new("slots-double-click-delete");
        let paths = saved_in(&scratch, &[FIRST, SECOND, THIRD]);
        let (mut app, screen) = home_on_screen(&scratch);
        open_fully(&mut app, SlotList::Load);
        assert_eq!(window(&mut app).0, [FIRST, SECOND, THIRD], "no autosave");
        // Of three rows, the Delete of the last stands where the yes of its question comes.
        light(&mut app, THIRD);
        let delete = row_delete(&mut app, 2);
        let delete = rect_on_screen(&app, delete);
        let place = double_click_under_the_yes(&mut app, screen, delete, KeyCode::Delete);
        assert!(is_asking(&mut app) && paths[2].exists());

        click_and_wait(&mut app, screen, place);
        assert!(!paths[2].exists());
    }

    #[test]
    fn a_double_click_on_a_row_saves_over_nothing_and_loads_nothing() {
        for (list, slot) in [(SlotList::Save, Slot::Player(5)), (SlotList::Load, FOURTH)] {
            let scratch = Scratch::new("slots-double-click-row");
            fill_every_slot(&scratch);
            let path = slot_path(&scratch, slot);
            let (mut app, screen) = home_on_screen(&scratch);
            stand_at(&mut app, evening_of_day_5(), HomeSpeed::Paused);
            let hashes = |app: &App| (hash_in(&path), game(app).sim.state_hash());
            let (saved, running) = hashes(&app);
            assert_ne!(saved, running);
            open_fully(&mut app, list);
            light(&mut app, slot);
            let lit = window(&mut app).2;
            let row = Drawn::of(&mut app).rows(&app)[lit];
            let delete = row_delete(&mut app, lit);
            let mut right_of_its_delete = rect_on_screen(&app, row);
            right_of_its_delete.min.x = rect_on_screen(&app, delete).max.x;
            let place =
                double_click_under_the_yes(&mut app, screen, right_of_its_delete, KeyCode::Enter);
            assert!(is_asking(&mut app), "{list:?}");
            assert_eq!(hashes(&app), (saved, running), "{list:?}");

            click_and_wait(&mut app, screen, place);
            let kept = match list {
                SlotList::Save => running,
                SlotList::Load => saved,
            };
            assert_eq!(hashes(&app), (kept, kept), "{list:?}");
        }
    }

    #[test]
    fn back_goes_back_to_pause_with_the_mouse() {
        let scratch = Scratch::new("slots-mouse-back");
        fill_every_slot(&scratch);
        let (mut app, screen) = home_on_screen(&scratch);
        open_fully(&mut app, SlotList::Load);
        let back = Drawn::of(&mut app).buttons[0];
        click(&mut app, screen, back);
        assert_eq!(count::<SlotWindow>(&mut app), 0);
        assert_eq!(count::<PauseMenu>(&mut app), 1);
        assert_eq!(phase(&app), MatchPhase::PauseMenu);
    }

    /// Moves the pointer from `from` to `to` in steps of at most 8 px, a frame each, as a hand does.
    fn move_in_steps(app: &mut App, screen: Entity, from: Vec2, to: Vec2) {
        let steps = (from.distance(to) / 8.0).ceil().max(1.0);
        for step in 0..=steps as u32 {
            point_at(app, screen, from.lerp(to, step as f32 / steps));
        }
    }

    /// Clicks the yes of the question asked.
    fn click_yes(app: &mut App, screen: Entity) {
        let yes = Drawn::of(app).buttons[1];
        click(app, screen, yes);
    }

    #[test]
    fn the_pointer_deletes_the_row_whose_delete_it_goes_to_over_the_others() {
        let slots = [FIRST, SECOND, THIRD];
        for (from, to) in [(0, 2), (2, 0)] {
            let scratch = Scratch::new("slots-mouse-delete");
            let paths = saved_in(&scratch, &slots);
            let (mut app, screen) = home_on_screen(&scratch);
            open_fully(&mut app, SlotList::Load);
            assert_eq!(window(&mut app).0, slots, "no autosave");
            let start = Drawn::of(&mut app).rows(&app)[from];
            let delete = row_delete(&mut app, to);
            let start = rect_on_screen(&app, start).center();
            let delete = rect_on_screen(&app, delete).center();
            move_in_steps(&mut app, screen, start, delete);
            click_and_wait(&mut app, screen, delete);
            assert_eq!(cursor(&mut app).asking(), Some((to, Asked::Delete)));
            click_yes(&mut app, screen);
            let kept: Vec<_> = paths.iter().map(|path| path.exists()).collect();
            let wanted: Vec<_> = (0..slots.len()).map(|row| row != to).collect();
            assert_eq!(kept, wanted, "from row {from} to the Delete of row {to}");
        }
    }

    /// A touch tap, or a pointer that jumps and presses in one frame, finds an unlit row's Delete still
    /// hidden: the press lands on the row, and nothing asks to delete.
    #[test]
    fn a_press_in_the_frame_the_pointer_jumps_to_an_unlit_rows_delete_deletes_nothing() {
        let scratch = Scratch::new("slots-mouse-jump-to-delete");
        let paths = saved_in(&scratch, &[FIRST, SECOND]);
        let (mut app, screen) = home_on_screen(&scratch);
        open_fully(&mut app, SlotList::Load);
        assert_eq!(window(&mut app).2, 0, "the first row is lit");
        let delete = row_delete(&mut app, 1);
        let delete = rect_on_screen(&app, delete).center();
        queue_motion(&mut app, screen, delete);
        queue_button(&mut app, screen, ButtonState::Pressed);
        app.update();
        release(&mut app, screen);
        wait_out_a_double_click(&mut app);
        let asking = cursor(&mut app).asking();
        assert!(!matches!(asking, Some((_, Asked::Delete))), "{asking:?}");
        assert!(paths.iter().all(|path| path.exists()));
    }

    /// Left and right of it, on its middle line: the row lifts 2 px under the pointer, so a point 1 px
    /// above or below the Delete could end up on it.
    #[test]
    fn a_click_one_pixel_beside_a_rows_delete_picks_the_row() {
        let scratch = Scratch::new("slots-mouse-beside-delete");
        let paths = saved_in(&scratch, &[FIRST]);
        let (mut app, screen) = home_on_screen(&scratch);
        open_fully(&mut app, SlotList::Load);
        let delete = row_delete(&mut app, 0);
        let delete = rect_on_screen(&app, delete);
        let line = delete.center().y;
        for x in [delete.min.x - 1.0, delete.max.x + 1.0] {
            click_and_wait(&mut app, screen, Vec2::new(x, line));
            assert_eq!(cursor(&mut app).asking(), Some((0, Asked::Pick)), "at {x}");
            tap(&mut app, KeyCode::Escape);
        }
        assert!(paths[0].exists());
    }

    #[test]
    fn the_delete_key_asks_for_the_row_the_pointer_lit() {
        let scratch = Scratch::new("slots-delete-key-pointer");
        saved_in(&scratch, &[FIRST, SECOND]);
        let (mut app, screen) = home_on_screen(&scratch);
        open_fully(&mut app, SlotList::Load);
        let second = Drawn::of(&mut app).rows(&app)[1];
        let second = rect_on_screen(&app, second).center();
        point_at(&mut app, screen, second);
        assert_eq!(window(&mut app).2, 1);
        tap(&mut app, KeyCode::Delete);
        assert_eq!(cursor(&mut app).asking(), Some((1, Asked::Delete)));
    }

    #[test]
    fn a_damaged_save_is_deleted_with_its_rows_delete() {
        let scratch = Scratch::new("slots-mouse-delete-damaged");
        let path = slot_path(&scratch, FIRST);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "not a save").unwrap();
        let (mut app, screen) = home_on_screen(&scratch);
        open_fully(&mut app, SlotList::Load);
        assert!(!row(&mut app, FIRST).enabled);
        let delete = row_delete(&mut app, 0);
        let delete = rect_on_screen(&app, delete).center();
        click_and_wait(&mut app, screen, delete);
        assert_eq!(cursor(&mut app).asking(), Some((0, Asked::Delete)));
        click_yes(&mut app, screen);
        assert!(!path.exists());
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
