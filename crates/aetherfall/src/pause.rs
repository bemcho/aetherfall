//! Match pause and quit confirmation, drawn by the template dialogs.

use std::mem;

use bevy::{ecs::entity_disabling::Disabled, ecs::system::SystemParam, prelude::*};
use gt_settings::{
    Actions, Binding, Bindings, Dialog, DialogChoice, DialogChosen, DialogCursor, DialogDirection,
    DialogPlugin, DialogRow, DialogSystems, MenuKey, OpenSettings, PendingDisplay, SettingsOpen,
    SettingsSystems, WidgetSystems, menu_keys, settings_closed,
};

use crate::{
    Action, AppState, text,
    ui_feedback::{FrameModal, settings_closed_at_frame_start},
};

#[derive(SubStates, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[source(AppState = AppState::Match)]
pub(crate) enum MatchPhase {
    #[default]
    Running,
    PauseMenu,
    ConfirmQuit,
}

#[derive(Component)]
struct PauseDialog;

#[derive(Resource, Default)]
struct MenuRow(usize);

#[derive(Resource, Default)]
struct SettingsHandoff {
    requested: bool,
    opening: bool,
    opening_keys: Option<ButtonInput<KeyCode>>,
    live_keys: Option<ButtonInput<KeyCode>>,
}

#[derive(Clone, Copy)]
enum Item {
    Resume,
    Settings,
    AskToQuit,
    Cancel,
    Quit,
}

impl Item {
    fn row(self) -> DialogRow {
        DialogRow::new(match self {
            Self::Resume => text::PAUSE_RESUME,
            Self::Settings => text::PAUSE_SETTINGS,
            Self::AskToQuit | Self::Quit => text::PAUSE_QUIT,
            Self::Cancel => text::PAUSE_CANCEL,
        })
    }
}

const MENU: [Item; 3] = [Item::Resume, Item::Settings, Item::AskToQuit];
const CONFIRM_QUIT: [Item; 2] = [Item::Cancel, Item::Quit];

pub(crate) fn add_pause(app: &mut App) {
    app.add_plugins(DialogPlugin)
        .add_sub_state::<MatchPhase>()
        .init_resource::<MenuRow>()
        .init_resource::<SettingsHandoff>()
        .add_systems(
            PreUpdate,
            (
                open_pause
                    .run_if(in_state(MatchPhase::Running))
                    .run_if(settings_closed()),
                open_requested_settings,
            )
                .after(SettingsSystems::Actions),
        )
        .add_systems(OnEnter(MatchPhase::PauseMenu), spawn_menu)
        .add_systems(OnEnter(MatchPhase::ConfirmQuit), spawn_confirmation)
        .configure_sets(Update, DialogSystems::Keys.run_if(pause_dialogs_have_input))
        .add_systems(
            Update,
            (
                suspend_pause_dialogs.before(DialogSystems::Keys),
                replay_settings_opening_keys
                    .after(DialogSystems::Keys)
                    .before(WidgetSystems::Moved),
                (
                    restore_pause_dialogs,
                    act_on_pause.run_if(in_state(AppState::Match)),
                )
                    .chain()
                    .after(DialogSystems::Input)
                    .before(DialogSystems::Draw),
                restore_live_keys.after(WidgetSystems::Moved),
            ),
        );
}

pub(crate) fn pause_closed(phase: Option<Res<State<MatchPhase>>>) -> bool {
    phase.is_none_or(|phase| *phase.get() == MatchPhase::Running)
}

fn open_pause(
    actions: Res<Actions<Action>>,
    bindings: Res<Bindings<Action>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    dialogs: Query<(), With<Dialog>>,
    mut next: ResMut<NextState<MatchPhase>>,
    mut menu_row: ResMut<MenuRow>,
) {
    if actions.just_pressed(Action::Pause) && dialogs.is_empty() {
        // The menu appears in this frame, before the dialog reads raw keys.
        if let Binding::Key(key) = bindings.binding(Action::Pause) {
            keys.clear_just_pressed(key);
        }
        menu_row.0 = 0;
        next.set(MatchPhase::PauseMenu);
    }
}

fn open_requested_settings(
    mut handoff: ResMut<SettingsHandoff>,
    keys: Res<ButtonInput<KeyCode>>,
    pending_display: Option<Res<PendingDisplay>>,
    mut open: MessageWriter<OpenSettings>,
) {
    handoff.opening = mem::take(&mut handoff.requested);
    if !handoff.opening {
        return;
    }
    let fresh = menu_keys(&keys);
    // Back before Settings appears cancels the request. A pending display
    // change gives Back a different meaning, handled by Settings itself.
    if fresh == [MenuKey::Back] && pending_display.is_none() {
        return;
    }
    open.write(OpenSettings);
    handoff.opening_keys = (!fresh.is_empty()).then(|| keys.clone());
}

fn replay_settings_opening_keys(
    mut handoff: ResMut<SettingsHandoff>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    settings: Option<Res<SettingsOpen>>,
) {
    if handoff.opening {
        return;
    }
    let Some(opening_keys) = handoff.opening_keys.take().filter(|_| settings.is_some()) else {
        return;
    };

    // The pinned template skips input on its first pass. Feed it the fresh
    // presses from that pass once, with the live presses, on its next pass.
    let mut combined = keys.clone();
    for &key in opening_keys.get_just_pressed() {
        if !combined.just_pressed(key) {
            combined.release(key);
            combined.press(key);
        }
    }
    if opening_keys.just_pressed(KeyCode::Tab) && !keys.just_pressed(KeyCode::Tab) {
        for shift in [KeyCode::ShiftLeft, KeyCode::ShiftRight] {
            if opening_keys.pressed(shift) {
                combined.press(shift);
            } else {
                combined.release(shift);
            }
        }
    }
    handoff.live_keys = Some(mem::replace(&mut *keys, combined));
}

fn restore_live_keys(mut handoff: ResMut<SettingsHandoff>, mut keys: ResMut<ButtonInput<KeyCode>>) {
    if let Some(live) = handoff.live_keys.take() {
        *keys = live;
    }
}

fn pause_dialogs_have_input(frame: Res<FrameModal>, handoff: Res<SettingsHandoff>) -> bool {
    !handoff.opening && settings_closed_at_frame_start(frame)
}

fn suspend_pause_dialogs(
    mut commands: Commands,
    dialogs: Query<Entity, With<PauseDialog>>,
    frame: Res<FrameModal>,
    handoff: Res<SettingsHandoff>,
) {
    if !pause_dialogs_have_input(frame, handoff) {
        // Let the template drain queued pointer input without a pause target.
        for dialog in &dialogs {
            commands.entity(dialog).insert(Disabled);
        }
    }
}

fn restore_pause_dialogs(
    mut commands: Commands,
    dialogs: Query<Entity, (With<PauseDialog>, With<Disabled>)>,
) {
    for dialog in &dialogs {
        commands.entity(dialog).remove::<Disabled>();
    }
}

fn spawn_menu(mut commands: Commands, row: Res<MenuRow>) {
    commands.spawn((
        Dialog {
            title: text::PAUSE_TITLE.to_owned(),
            rows: MENU.into_iter().map(Item::row).collect(),
            ..default()
        },
        DialogCursor::at(row.0),
        PauseDialog,
        DespawnOnExit(MatchPhase::PauseMenu),
    ));
}

fn spawn_confirmation(mut commands: Commands) {
    commands.spawn((
        Dialog {
            title: text::PAUSE_CONFIRM.to_owned(),
            rows: CONFIRM_QUIT.into_iter().map(Item::row).collect(),
            direction: DialogDirection::Row,
            ..default()
        },
        DialogCursor::at(0),
        PauseDialog,
        DespawnOnExit(MatchPhase::ConfirmQuit),
    ));
}

#[derive(SystemParam)]
struct PauseEffects<'w> {
    next: ResMut<'w, NextState<MatchPhase>>,
    settings: ResMut<'w, SettingsHandoff>,
    exits: MessageWriter<'w, AppExit>,
}

fn act_on_pause(
    mut chosen: MessageReader<DialogChosen>,
    dialogs: Query<(), With<PauseDialog>>,
    phase: Res<State<MatchPhase>>,
    settings: Option<Res<SettingsOpen>>,
    frame: Res<FrameModal>,
    mut menu_row: ResMut<MenuRow>,
    mut effects: PauseEffects,
) {
    let choice = chosen
        .read()
        .find_map(|msg| dialogs.contains(msg.dialog).then_some(msg.choice));
    // Only the first choice on a page acts, even if a click and key arrive together.
    chosen.clear();
    if settings.is_some() || effects.settings.opening || !settings_closed_at_frame_start(frame) {
        return;
    }
    let item = match (*phase.get(), choice) {
        (MatchPhase::PauseMenu, Some(DialogChoice::Back)) => Some(Item::Resume),
        (MatchPhase::ConfirmQuit, Some(DialogChoice::Back)) => Some(Item::Cancel),
        (MatchPhase::PauseMenu, Some(DialogChoice::Row(row))) => {
            menu_row.0 = row;
            MENU.get(row).copied()
        }
        (MatchPhase::ConfirmQuit, Some(DialogChoice::Row(row))) => CONFIRM_QUIT.get(row).copied(),
        _ => None,
    };
    match item {
        Some(Item::Resume) => effects.next.set(MatchPhase::Running),
        Some(Item::Settings) => effects.settings.requested = true,
        Some(Item::AskToQuit) => effects.next.set(MatchPhase::ConfirmQuit),
        Some(Item::Cancel) => effects.next.set(MatchPhase::PauseMenu),
        Some(Item::Quit) => {
            effects.exits.write(AppExit::Success);
        }
        None => {}
    }
}
