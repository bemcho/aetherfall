//! Pause and quit confirmation, drawn by the template dialogs.

use std::mem;

use bevy::state::condition::state_exists;
use bevy::{ecs::entity_disabling::Disabled, ecs::system::SystemParam, prelude::*};
use gt_settings::{
    Actions, Binding, Bindings, Dialog, DialogChoice, DialogChosen, DialogCursor, DialogDirection,
    DialogPlugin, DialogRow, DialogSystems, MenuKey, MenuMove, OpenSettings, PendingDisplay,
    SettingsOpen, SettingsSystems, WidgetMoved, WidgetSystems, menu_keys, settings_closed,
};

use crate::{
    Action, AppState, text,
    ui_feedback::{FrameModal, settings_closed_at_frame_start},
};

#[derive(SubStates, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[source(AppState = AppState::Home | AppState::Match)]
pub(crate) enum MatchPhase {
    #[default]
    Running,
    PauseMenu,
    ConfirmQuit,
}

#[derive(Component)]
struct PauseDialog {
    initial_row: usize,
}

#[derive(Resource, Default)]
struct MenuRow(usize);

#[derive(Resource, Default)]
struct SettingsHandoff {
    requested: bool,
    opening: bool,
    deferred_keys: Option<ButtonInput<KeyCode>>,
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
                    .run_if(in_state(AppState::Match))
                    .run_if(settings_closed()),
                open_home_settings
                    .run_if(in_state(AppState::Home))
                    .run_if(settings_closed())
                    .run_if(not(any_with_component::<Dialog>))
                    .run_if(crate::home::no_news_panel),
                open_requested_settings.run_if(crate::home::no_news_panel),
            )
                .after(SettingsSystems::Actions),
        )
        .add_systems(OnEnter(MatchPhase::PauseMenu), spawn_menu)
        .add_systems(OnEnter(MatchPhase::ConfirmQuit), spawn_confirmation)
        .configure_sets(Update, DialogSystems::Keys.run_if(pause_dialogs_have_input))
        .add_systems(
            Update,
            (
                cue_opening_move
                    .after(DialogSystems::Input)
                    .in_set(WidgetSystems::Moved),
                suspend_pause_dialogs.before(DialogSystems::Keys),
                feed_settings_keys
                    .after(DialogSystems::Keys)
                    .before(WidgetSystems::Moved),
                (
                    restore_pause_dialogs,
                    act_on_pause.run_if(state_exists::<MatchPhase>),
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

type OtherDialogs<'w, 's> = Query<'w, 's, (), (With<Dialog>, Without<PauseDialog>)>;

fn open_home_settings(actions: Res<Actions<Action>>, mut open: MessageWriter<OpenSettings>) {
    if actions.just_pressed(Action::Pause) {
        open.write(OpenSettings);
    }
}

fn open_pause(
    actions: Res<Actions<Action>>,
    bindings: Res<Bindings<Action>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    phase: Res<State<MatchPhase>>,
    other_dialogs: OtherDialogs,
    mut next: ResMut<NextState<MatchPhase>>,
    mut menu_row: ResMut<MenuRow>,
) {
    // Route the press to the page that will own this frame, before FixedUpdate.
    let destination = match *next {
        NextState::Pending(page) | NextState::PendingIfDifferent(page) => page,
        NextState::Unchanged => *phase.get(),
    };
    if destination == MatchPhase::Running
        && actions.just_pressed(Action::Pause)
        && other_dialogs.is_empty()
    {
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
    handoff.deferred_keys = (!fresh.is_empty()).then(|| keys.clone());
}

fn feed_settings_keys(
    mut handoff: ResMut<SettingsHandoff>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    settings: Option<Res<SettingsOpen>>,
) {
    if handoff.opening {
        return;
    }
    let Some(deferred_keys) = handoff.deferred_keys.take().filter(|_| settings.is_some()) else {
        return;
    };

    // Settings skips its opening pass. Give each subsequent pass one frame
    // of input, preserving modifiers and repeated presses until an idle frame.
    let live = mem::replace(&mut *keys, deferred_keys);
    if live.get_just_pressed().next().is_some() {
        handoff.deferred_keys = Some(live.clone());
    }
    handoff.live_keys = Some(live);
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

type OpeningDialogs<'w, 's> =
    Query<'w, 's, (Entity, &'static PauseDialog, &'static DialogCursor), Added<PauseDialog>>;

// The template only emits WidgetMoved for dialogs it has already drawn.
fn cue_opening_move(opened: OpeningDialogs, mut moves: MessageWriter<WidgetMoved>) {
    for (widget, page, cursor) in &opened {
        if cursor.lit() != page.initial_row {
            moves.write(WidgetMoved {
                widget,
                kind: MenuMove::Step,
            });
        }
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
        PauseDialog { initial_row: row.0 },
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
        PauseDialog { initial_row: 0 },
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
