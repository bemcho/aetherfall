//! Aetherfall owns the pause lifetime and the shared menu owns its pages.

use af_home::rate::HomeSpeed;
use bevy::{picking::PickingSystems, prelude::*, state::condition::state_exists};
use gt_settings::{
    Actions, AnswerOrder, Binding, Bindings, Dialog, DialogDefaults, DialogPlugin, DialogRow,
    DialogStyle, DialogSystems, PauseAction, PauseMenu, PauseMenuAction, PauseMenuPlugin,
    PausePage, PauseStyles, PauseSystems, PauseTexts, Question, SettingsSystems, settings_closed,
};

use crate::{
    Action, AppState,
    driver::{BattlePace, Match},
    home::{
        SaveOffer, SlotList, driver::HomeLook, nature::credits, no_news_panel, on_foot::OnFoot,
        open_slot_window, saves_on_offer, text::HomeText, travel::Weighing,
    },
    text,
    ui_feedback::settings_closed_at_frame_start,
};

#[derive(SubStates, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[source(AppState = AppState::Home | AppState::Match)]
pub(crate) enum MatchPhase {
    #[default]
    Running,
    PauseMenu,
}

/// What the menu's game rows open, in their order.
const GAME_ROWS: [SlotList; 2] = [SlotList::Save, SlotList::Load];
const CREDITS_ROW: usize = GAME_ROWS.len();
/// A Weighing has one more game row, below those.
const SURRENDER_ROW: usize = CREDITS_ROW + 1;

/// What a row of the Pause menu does, for whoever describes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MenuRow {
    Resume,
    Save,
    Load,
    SoundCredits,
    Surrender,
    Settings,
    Quit,
    KeepPlaying,
    ConfirmQuit,
}

/// The row at `row` of a page with `rows` rows. The menu starts with Resume and ends with
/// Settings and Quit, with the game's rows between; the question starts with "no".
pub(crate) fn menu_row(page: PausePage, rows: usize, row: usize) -> MenuRow {
    match (page, row) {
        (PausePage::ConfirmQuit, 0) => MenuRow::KeepPlaying,
        (PausePage::ConfirmQuit, _) => MenuRow::ConfirmQuit,
        (PausePage::Menu, 0) => MenuRow::Resume,
        (PausePage::Menu, row) if row + 1 == rows => MenuRow::Quit,
        (PausePage::Menu, row) if row + 2 == rows => MenuRow::Settings,
        (PausePage::Menu, row) => game_row(row - 1),
    }
}

/// The game's row at `row` of its own list.
fn game_row(row: usize) -> MenuRow {
    match GAME_ROWS.get(row) {
        Some(SlotList::Save) => MenuRow::Save,
        Some(SlotList::Load) => MenuRow::Load,
        None if row == CREDITS_ROW => MenuRow::SoundCredits,
        None => MenuRow::Surrender,
    }
}

pub(crate) fn add_pause(app: &mut App) {
    credits::add(app);
    app.add_plugins((DialogPlugin, PauseMenuPlugin))
        .add_sub_state::<MatchPhase>()
        .add_systems(
            PreUpdate,
            open_pause
                .after(SettingsSystems::Actions)
                .after(crate::home::on_foot::WalkTakesItsKeys)
                .before(PickingSystems::Hover)
                .run_if(state_exists::<MatchPhase>)
                .run_if(settings_closed()),
        )
        .add_systems(
            OnEnter(MatchPhase::PauseMenu),
            saves_on_offer.pipe(spawn_menu),
        )
        .configure_sets(
            Update,
            DialogSystems::Keys.run_if(settings_closed_at_frame_start),
        )
        .add_systems(
            Update,
            (
                no_news_panel
                    .pipe(set_settings_available)
                    .after(DialogSystems::Keys)
                    .before(DialogSystems::Input),
                act_on_pause
                    .after(PauseSystems::Action)
                    .before(DialogSystems::Draw),
            )
                .run_if(in_state(MatchPhase::PauseMenu)),
        );
}

pub(crate) fn pause_closed(phase: Option<Res<State<MatchPhase>>>) -> bool {
    phase.is_none_or(|phase| *phase.get() == MatchPhase::Running)
}

fn open_pause(
    actions: Res<Actions<Action>>,
    bindings: Res<Bindings<Action>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    phase: Res<State<MatchPhase>>,
    other_dialogs: Query<(), (With<Dialog>, Without<PauseMenu>)>,
    mut next: ResMut<NextState<MatchPhase>>,
) {
    // A fresh shortcut can replace a pending Resume before the fixed loop.
    let destination = match *next {
        NextState::Pending(page) | NextState::PendingIfDifferent(page) => page,
        NextState::Unchanged => *phase.get(),
    };
    if destination == MatchPhase::Running
        && actions.just_pressed(Action::Pause)
        && other_dialogs.is_empty()
    {
        // Home also reads the action to suppress simultaneous preview shortcuts.
        match bindings.binding(Action::Pause) {
            Binding::Key(key) => keys.clear_just_pressed(key),
            Binding::Mouse(button) => mouse.clear_just_pressed(button),
        };
        next.set(MatchPhase::PauseMenu);
    }
}

fn spawn_menu(
    In(offer): In<SaveOffer>,
    weighing: Option<Res<Weighing>>,
    walk: Option<Res<OnFoot>>,
    look: Res<HomeLook>,
    defaults: Res<DialogDefaults>,
    mut commands: Commands,
) {
    let mut game_rows: Vec<_> = GAME_ROWS
        .map(|list| DialogRow {
            enabled: offer.enables(list),
            ..DialogRow::new(list.label())
        })
        .into();
    game_rows.push(DialogRow::new(look.text.line("nature.credits")));
    if walk.is_some() {
        game_rows.push(DialogRow::new("Leave walk"));
    }
    let styles = weighing.map(|_| {
        game_rows.push(surrender_row(&look.text));
        safe_answer_first(&defaults.0)
    });
    let menu = PauseMenu::spawn(
        &mut commands,
        PauseTexts {
            title: text::PAUSE_TITLE.into(),
            hint: offer.hint,
            resume: text::PAUSE_RESUME.into(),
            settings: text::PAUSE_SETTINGS.into(),
            quit: text::PAUSE_QUIT.into(),
            question: text::PAUSE_CONFIRM.into(),
            cancel: text::PAUSE_CANCEL.into(),
            confirm_quit: text::PAUSE_QUIT.into(),
        },
        game_rows,
        styles,
    );
    commands
        .entity(menu)
        .insert(DespawnOnExit(MatchPhase::PauseMenu));
}

fn surrender_row(text: &HomeText) -> DialogRow {
    DialogRow {
        confirm: Some(Question {
            text: text.line("travel.surrender_question").into(),
            hint: text.line("travel.surrender_hint").into(),
            yes: text.line("travel.surrender_yes").into(),
            no: text.line("travel.surrender_no").into(),
        }),
        ..DialogRow::new(text.line("travel.surrender"))
    }
}

/// The theme's Pause menu, with "no" lit first on its question, so a second Enter gives up nothing.
fn safe_answer_first(theme: &DialogStyle) -> PauseStyles {
    let mut menu = theme.clone();
    menu.answers = AnswerOrder::NoFirst;
    PauseStyles {
        menu,
        confirm_quit: theme.clone(),
    }
}

fn set_settings_available(In(available): In<bool>, mut menus: Query<(&PauseMenu, &mut Dialog)>) {
    for (menu, mut dialog) in &mut menus {
        if menu.page() == PausePage::Menu {
            // The shared menu ends with Settings and Quit after any game rows.
            let settings = dialog.rows.len() - 2;
            if dialog.rows[settings].enabled != available {
                dialog.rows[settings].enabled = available;
            }
        }
    }
}

pub(crate) fn act_on_pause(
    mut walk: Option<ResMut<OnFoot>>,
    mut actions: MessageReader<PauseMenuAction>,
    menus: Query<(), With<PauseMenu>>,
    mut next: ResMut<NextState<MatchPhase>>,
    mut exits: MessageWriter<AppExit>,
    (mut battle, mut pace): (ResMut<Match>, ResMut<BattlePace>),
    mut commands: Commands,
) {
    for action in actions.read().filter(|action| menus.contains(action.menu)) {
        match action.action {
            // Keep this frame held, including when Resume arrived on the opening frame.
            PauseAction::Resume => next.set(MatchPhase::Running),
            PauseAction::Quit => {
                exits.write(AppExit::Success);
            }
            PauseAction::GameRow(CREDITS_ROW) => {
                commands.run_system_cached(credits::open);
            }
            PauseAction::GameRow(SURRENDER_ROW) => {
                if let Some(person) = walk.as_deref_mut() {
                    person.leave = true;
                } else {
                    battle.outbox.push(af_sim::Action::Surrender);
                    // Surrender ends the battle, so it cannot wait in a paused order queue.
                    if pace.is_paused() {
                        pace.run_at(HomeSpeed::One);
                    }
                }
                next.set(MatchPhase::Running);
            }
            PauseAction::GameRow(row) => {
                commands.run_system_cached_with(open_slot_window, GAME_ROWS[row]);
            }
        }
    }
}
