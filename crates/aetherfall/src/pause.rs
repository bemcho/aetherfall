//! Match pause and quit confirmation, drawn by the template dialogs.

use bevy::{ecs::system::SystemParam, prelude::*};
use gt_settings::{
    Actions, Dialog, DialogChoice, DialogChosen, DialogCursor, DialogDirection, DialogPlugin,
    DialogRow, DialogSystems, OpenSettings, SettingsOpen, SettingsSystems, settings_closed,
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
        .add_systems(
            PreUpdate,
            open_pause
                .after(SettingsSystems::Actions)
                .run_if(in_state(MatchPhase::Running))
                .run_if(settings_closed()),
        )
        .add_systems(OnEnter(MatchPhase::PauseMenu), spawn_menu)
        .add_systems(OnEnter(MatchPhase::ConfirmQuit), spawn_confirmation)
        .configure_sets(
            Update,
            DialogSystems::Keys
                .run_if(settings_closed_at_frame_start)
                .run_if(pause_page_is_ready),
        )
        .add_systems(
            Update,
            act_on_pause
                .after(DialogSystems::Input)
                .before(DialogSystems::Draw)
                .run_if(in_state(AppState::Match)),
        );
}

pub(crate) fn pause_closed(phase: Option<Res<State<MatchPhase>>>) -> bool {
    phase.is_none_or(|phase| *phase.get() == MatchPhase::Running)
}

fn open_pause(
    actions: Res<Actions<Action>>,
    dialogs: Query<(), With<Dialog>>,
    mut next: ResMut<NextState<MatchPhase>>,
    mut menu_row: ResMut<MenuRow>,
) {
    if actions.just_pressed(Action::Pause) && dialogs.is_empty() {
        menu_row.0 = 0;
        next.set(MatchPhase::PauseMenu);
    }
}

fn pause_page_is_ready(added: Query<(), Added<PauseDialog>>) -> bool {
    // The press that opened the page belongs to the previous layer.
    added.is_empty()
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
    open_settings: MessageWriter<'w, OpenSettings>,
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
    if settings.is_some() || !settings_closed_at_frame_start(frame) {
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
        Some(Item::Settings) => {
            effects.open_settings.write(OpenSettings);
        }
        Some(Item::AskToQuit) => effects.next.set(MatchPhase::ConfirmQuit),
        Some(Item::Cancel) => effects.next.set(MatchPhase::PauseMenu),
        Some(Item::Quit) => {
            effects.exits.write(AppExit::Success);
        }
        None => {}
    }
}
