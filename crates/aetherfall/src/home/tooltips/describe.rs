//! Which words each node has. Nodes whose words never change stand in one table,
//! `add_fixed_words`, by their marker. Those whose words follow what they show are written from
//! the game each frame, and only a change reaches a node's [`Tooltip`].

use std::fmt;

use af_cards::use_row::Measure;
use af_home::{command::HomeRefusal, ids::BenchId};
use bevy::{ecs::system::SystemParam, prelude::*, ui::InteractionDisabled};
use gt_settings::{
    Binding, Bindings, Dialog, DialogAnswer, DialogBack, DialogDelete, DialogRowNode, PauseMenu,
    Tooltip, display_name,
};

use super::words::{Tip, TipWords};
use crate::{
    Action, AppState,
    home::{
        HomeHint,
        cards::{
            AssignButton, BackToTheSavedMonthButton, BenchOption, CallBanner, CloseButton,
            CloseDialog, CloseMonthButton, ConfirmButton, ContinueButton, FiledToast,
            FreeUseButton, GoToTheCradleButton, GoToWeighingButton, LaterButton, NewMonthButton,
            SayCard, SealColumn, StoryBox, StoryContinueButton, SummaryDialog,
            WeighingNotFinishedCard,
        },
        driver::{HomeGame, HomeLook, HomeSpeed, HomeSystems, SaveWriter},
        event_cards::{ChoiceButton, DismissEchoButton, EchoLine, EventCard},
        hud::{
            BoardCause, BoardLine, BoardValue, DateText, DocketDays, DocketPeg, DocketTitle,
            HomeNotice, HudState, PlaceholderBegin, ProvedLineButton, PurseAether, PurseBenches,
            PurseHeadroom, PurseIncome, StackRowButton, StartCardPlaceholder,
        },
        hud_alerts::{
            AlertButton, BenchBar, BoardFixedLine, FactionCardText, FlyToButton, Notification,
            PlaceLine, SelBenchDays, SelDetail, SelDue, SelFaction, SelJob, StartingDiscovery,
            StopButton,
        },
        hud_model::{HudModel, PegKind},
        layout::Place,
        library::{
            AbstractToggle, CloseLeads, CloseLibrary, LabelPill, LibraryMarker, PickButton,
            ShelfItem, SourceLink,
        },
        month_window::{CloseTheMonth, DayCell},
        month_words::{date_words, words_of_day},
        news_panel::{NewsButton, NewsClose, NewsOpen, NewsSwitchButton},
        next_step_line::NextStepLine,
        on_foot::{WALK_KEY, WalkButton},
        reading::LabelPillKind,
        saved_games::SlotWindow,
        scene::{
            LampPlate, PlaceLabel, PropLabel, SilhouetteLabel, TallyName, TallyWallLine, VaultCard,
        },
        text::{HomeText, Pick, faction_name},
        time_buttons::{ClockHold, ClockHolds, TimeButton},
        travel::ResultCard,
        tree_wall::{CloseTreeWall, FieldColumn, HallTarget, QuestionTile, TagButton, TreeCard},
        trial_card::{ConfirmTrial, MannerColumn, TrialCard},
        views::{HallLabel, ShelfLabel},
    },
    pause::{MenuRow, menu_row},
    widgets::{Draggable, TrayChip, WindowAction},
};

/// Writes tooltips in the words of `tooltips.ron`.
#[derive(SystemParam)]
pub(crate) struct Pen<'w, 's> {
    words: Res<'w, TipWords>,
    bindings: Option<Res<'w, Bindings<Action>>>,
    shown: Query<'w, 's, &'static mut Tooltip>,
    commands: Commands<'w, 's>,
}

impl Pen<'_, '_> {
    /// Gives `node` these words. Words that it already has are not written again.
    pub(crate) fn put(&mut self, node: Entity, wanted: Tooltip) {
        match self.shown.get_mut(node) {
            Ok(mut shown) => {
                shown.set_if_neq(wanted);
            }
            Err(_) => {
                self.commands.entity(node).try_insert(wanted);
            }
        }
    }

    pub(crate) fn line(&self, tip: Tip) -> &str {
        self.words.line(tip)
    }

    pub(crate) fn filled(&self, tip: Tip, values: &[(&str, &dyn fmt::Display)]) -> String {
        self.words.filled(tip, values)
    }

    pub(crate) fn about(&self, tip: Tip) -> Tooltip {
        Tooltip::new(self.line(tip))
    }

    pub(crate) fn two(&self, about: Tip, detail: Tip) -> Tooltip {
        self.about(about).with_detail(self.line(detail))
    }

    /// `about` with a second line naming the key that is bound to `action` now. An app without a
    /// key table has no such line.
    pub(crate) fn keyed(&self, about: Tooltip, line: Tip, action: Action) -> Tooltip {
        match &self.bindings {
            Some(bindings) => {
                let key = key_cap(bindings.binding(action));
                about.with_detail(self.filled(line, &[("key", &key)]))
            }
            None => about,
        }
    }
}

/// A key's name, or the sign on its cap where the name would not be known for it.
pub(crate) fn key_cap(binding: Binding) -> String {
    match binding {
        Binding::Key(KeyCode::Equal) => "=".to_owned(),
        Binding::Key(KeyCode::Minus) => "-".to_owned(),
        other => display_name(other),
    }
}

pub(super) fn add(app: &mut App) {
    add_fixed_words(app);
    app.add_systems(
        Update,
        (
            describe_windows,
            describe_window_buttons,
            describe_menu_rows,
            describe_menu_answers,
            describe_library_pills,
            describe_alert_buttons,
            describe_stop_buttons,
            describe_board_lines,
            describe_bench_picks,
            describe_confirm_buttons,
            describe_assign_buttons,
            describe_free_use_buttons,
            describe_hall_labels,
            describe_walk_button,
        ),
    )
    .add_systems(
        Update,
        (
            describe_time_buttons,
            describe_date,
            describe_board_values,
            // A `--rock-city` launch has a Month and no HUD.
            describe_docket_days.run_if(resource_exists::<HudState>),
            describe_stack_row,
            describe_notice,
            describe_place_labels,
            describe_district_labels,
            describe_event_choices,
        )
            // After the game has drawn what these words speak of.
            .after(HomeSystems::Sync)
            .run_if(resource_exists::<HomeGame>),
    );
}

/// The table of the nodes whose words never change, by their marker.
fn add_fixed_words(app: &mut App) {
    fixed_pair::<PurseAether>(app, Tip::PurseAether, Tip::PurseAetherMoves);
    fixed_pair::<PurseIncome>(app, Tip::PurseIncome, Tip::PurseIncomeMoves);
    fixed_pair::<PurseBenches>(app, Tip::PurseBenches, Tip::PurseBenchesMoves);
    fixed_pair::<PurseHeadroom>(app, Tip::PurseHeadroom, Tip::PurseHeadroomMoves);

    fixed::<BoardCause>(app, Tip::BoardCause);
    fixed::<BoardLine>(app, Tip::BoardMarks);
    fixed::<ProvedLineButton>(app, Tip::BoardProved);
    fixed_on_parent::<FactionCardText>(app, Tip::BoardFaction);
    fixed::<StartingDiscovery>(app, Tip::BoardDiscovery);
    fixed::<DocketDays>(app, Tip::DocketDays);
    keyed::<DocketTitle>(app, Tip::DocketTitle, Action::HomeMonth);
    fixed::<DayCell>(app, Tip::CalendarDay);
    keyed::<CloseTheMonth>(app, Tip::CalendarClose, Action::HomeMonth);
    keyed::<NextStepLine>(app, Tip::NextStep, Action::HomeNextStep);

    fixed::<Notification>(app, Tip::AlertLatest);
    fixed::<SelFaction>(app, Tip::SelectionFaction);
    fixed::<SelJob>(app, Tip::SelectionJob);
    fixed::<SelDetail>(app, Tip::SelectionDetail);
    fixed_pair::<SelBenchDays>(app, Tip::SelectionDays, Tip::SelectionDaysMoves);
    fixed_pair::<BenchBar>(app, Tip::SelectionDays, Tip::SelectionDaysMoves);
    fixed::<SelDue>(app, Tip::SelectionDue);
    fixed::<FlyToButton>(app, Tip::SelectionFly);
    fixed::<PlaceLine>(app, Tip::SelectionLine);

    fixed::<HomeHint>(app, Tip::KeyHint);
    fixed::<TallyName>(app, Tip::Fall);
    fixed::<VaultCard>(app, Tip::VaultCard);
    fixed::<PropLabel>(app, Tip::CityProp);
    fixed::<ShelfLabel>(app, Tip::CityProp);
    fixed::<TallyWallLine>(app, Tip::TallyLine);
    fixed::<LampPlate>(app, Tip::LampPlate);
    fixed::<TrayChip>(app, Tip::WindowChip);

    fixed::<NewsButton>(app, Tip::NewsButton);
    fixed::<NewsSwitchButton>(app, Tip::NewsSwitch);
    fixed::<NewsOpen>(app, Tip::NewsStory);
    fixed::<NewsClose>(app, Tip::NewsClose);

    fixed::<SealColumn>(app, Tip::TenderSeal);
    fixed::<CloseButton>(app, Tip::TenderClose);
    fixed::<SayCard>(app, Tip::SayWindow);
    fixed::<ContinueButton>(app, Tip::SayContinue);
    fixed::<LaterButton>(app, Tip::FreeUseLater);
    fixed::<CloseDialog>(app, Tip::MonthWindow);
    fixed::<SummaryDialog>(app, Tip::MonthWindow);
    fixed::<CloseMonthButton>(app, Tip::MonthClose);
    fixed::<NewMonthButton>(app, Tip::MonthNew);
    fixed::<BackToTheSavedMonthButton>(app, Tip::MonthBack);
    fixed::<WeighingNotFinishedCard>(app, Tip::WeighingUnfinished);
    fixed::<GoToTheCradleButton>(app, Tip::WeighingGo);
    fixed::<GoToWeighingButton>(app, Tip::WeighingGo);
    fixed::<StoryBox>(app, Tip::StoryWindow);
    fixed::<StoryContinueButton>(app, Tip::StoryContinue);
    fixed::<CallBanner>(app, Tip::WeighingBanner);
    fixed::<FiledToast>(app, Tip::TenderFiled);
    fixed::<EventCard>(app, Tip::EventWindow);
    fixed::<EchoLine>(app, Tip::EchoWindow);
    fixed::<DismissEchoButton>(app, Tip::EchoDismiss);
    fixed::<StartCardPlaceholder>(app, Tip::StartWindow);
    fixed::<PlaceholderBegin>(app, Tip::StartBegin);

    fixed::<LibraryMarker>(app, Tip::LibraryOpen);
    fixed::<ShelfItem>(app, Tip::LibraryCard);
    fixed::<AbstractToggle>(app, Tip::LibraryAbstract);
    fixed::<SourceLink>(app, Tip::LibrarySource);
    fixed::<CloseLibrary>(app, Tip::LibraryClose);
    fixed::<PickButton>(app, Tip::LeadsPick);
    fixed::<CloseLeads>(app, Tip::LeadsClose);
    fixed::<TrialCard>(app, Tip::TrialWindow);
    fixed::<MannerColumn>(app, Tip::TrialChoice);
    fixed::<ConfirmTrial>(app, Tip::TrialConfirm);

    fixed_pair::<TreeCard>(app, Tip::TreeCard, Tip::TreeCardDrag);
    fixed_pair::<QuestionTile>(app, Tip::TreeTile, Tip::TreeTileDrag);
    fixed::<TagButton>(app, Tip::TreeTag);
    fixed::<HallTarget>(app, Tip::TreeHall);
    fixed::<FieldColumn>(app, Tip::TreeField);
    fixed::<CloseTreeWall>(app, Tip::TreeClose);
}

/// Gives every node marked `M` that has no tooltip yet the line `about`.
pub(crate) fn fixed<M: Component>(app: &mut App, about: Tip) {
    app.add_systems(
        Update,
        move |mut pen: Pen, bare: Query<Entity, (With<M>, Without<Tooltip>)>| {
            for node in &bare {
                let words = pen.about(about);
                pen.put(node, words);
            }
        },
    );
}

/// [`fixed`] with a second line.
pub(crate) fn fixed_pair<M: Component>(app: &mut App, about: Tip, detail: Tip) {
    app.add_systems(
        Update,
        move |mut pen: Pen, bare: Query<Entity, (With<M>, Without<Tooltip>)>| {
            for node in &bare {
                let words = pen.two(about, detail);
                pen.put(node, words);
            }
        },
    );
}

/// [`fixed`] with a second line that names the key of `action`, which the player can change.
fn keyed<M: Component>(app: &mut App, about: Tip, action: Action) {
    app.add_systems(
        Update,
        move |mut pen: Pen, nodes: Query<Entity, With<M>>| {
            for node in &nodes {
                let words = pen.keyed(pen.about(about), Tip::KeyPress, action);
                pen.put(node, words);
            }
        },
    );
}

/// [`fixed`] for the node above each one marked `M`, which holds it and its neighbours.
fn fixed_on_parent<M: Component>(app: &mut App, about: Tip) {
    app.add_systems(
        Update,
        move |mut pen: Pen, marked: Query<&ChildOf, With<M>>, bare: Query<(), Without<Tooltip>>| {
            for parent in marked.iter().map(ChildOf::parent) {
                if bare.contains(parent) {
                    let words = pen.about(about);
                    pen.put(parent, words);
                }
            }
        },
    );
}

/// A window says what it is wherever nothing inside it says more, and so also hides the values of
/// a window below it.
fn describe_windows(mut pen: Pen, bare: Query<(Entity, &Draggable), Without<Tooltip>>) {
    for (window, name) in &bare {
        if let Some(tip) = window_tip(name) {
            let words = pen.about(tip);
            pen.put(window, words);
        }
    }
}

fn window_tip(window: &Draggable) -> Option<Tip> {
    Some(match window.0 {
        "aether" => Tip::PurseWindow,
        "board" => Tip::BoardWindow,
        "docket" => Tip::DocketWindow,
        "covenants" => Tip::StackWindow,
        "alerts" => Tip::AlertsWindow,
        "selection" => Tip::SelectionWindow,
        "news" => Tip::NewsWindow,
        "leads" => Tip::LeadsWindow,
        "library" => Tip::LibraryWindow,
        "tree_wall" => Tip::TreeWindow,
        "tender" => Tip::TenderWindow,
        "free_use" => Tip::FreeUseWindow,
        "bench_panel" => Tip::BenchesWindow,
        "month" => Tip::CalendarWindow,
        _ => return None,
    })
}

fn describe_window_buttons(mut pen: Pen, buttons: Query<(Entity, &WindowAction)>) {
    for (button, action) in &buttons {
        let tip = match action {
            WindowAction::Minimize => Tip::WindowMinimise,
            WindowAction::Restore => Tip::WindowRestore,
            WindowAction::Hide => Tip::WindowHide,
        };
        let words = pen.about(tip);
        pen.put(button, words);
    }
}

/// A dialog, and the marker that says which of the game's own it is.
type MarkedDialog = (
    &'static Dialog,
    Option<&'static PauseMenu>,
    Option<&'static SlotWindow>,
    Has<ResultCard>,
);

fn describe_menu_rows(
    mut pen: Pen,
    rows: Query<(Entity, &DialogRowNode)>,
    dialogs: Query<MarkedDialog>,
    look: Res<HomeLook>,
    state: Res<State<AppState>>,
    saves: Option<Res<SaveWriter>>,
) {
    let quit = what_quitting_keeps(*state.get(), saves.is_some());
    for (node, row) in &rows {
        let Ok((dialog, menu, slot_window, result)) = dialogs.get(row.dialog) else {
            continue;
        };
        let Some(shown) = dialog.rows.get(row.row) else {
            continue;
        };
        let words = match menu {
            Some(menu) => {
                let offered = shown.enabled;
                let place = menu_row(menu.page(), dialog.rows.len(), row.row);
                if place == MenuRow::Surrender && *state.get() == AppState::Home {
                    continue;
                }
                menu_words(&pen, place, offered, quit, &look)
            }
            None => match slot_window {
                Some(window) if shown.enabled && window.is_a_finished_month(row.row) => {
                    pen.about(Tip::MenuFinishedMonth)
                }
                // A slot with a save in it asks before it is saved over or loaded.
                Some(_) if shown.confirm.is_none() => pen.about(Tip::MenuEmptySlot),
                Some(_) => pen.about(Tip::MenuSlot),
                None if result => pen.about(Tip::WeighingBack),
                None => continue,
            },
        };
        pen.put(node, words);
    }
}

/// Only live Home saves itself on the way out (`driver::add_save_writer`).
fn what_quitting_keeps(state: AppState, live_home: bool) -> Option<Tip> {
    match state {
        AppState::Match => Some(Tip::MenuQuitBattle),
        AppState::Home if live_home => Some(Tip::MenuQuitSaves),
        _ => None,
    }
}

fn menu_words(
    pen: &Pen,
    row: MenuRow,
    offered: bool,
    quit: Option<Tip>,
    look: &HomeLook,
) -> Tooltip {
    let about = pen.about(match row {
        MenuRow::Resume => Tip::MenuResume,
        MenuRow::Save => Tip::MenuSave,
        MenuRow::Load => Tip::MenuLoad,
        MenuRow::SoundCredits => return Tooltip::new(look.text.line("nature.credit_help")),
        MenuRow::Surrender => Tip::MenuSurrender,
        MenuRow::Settings => Tip::MenuSettings,
        MenuRow::Quit => Tip::MenuQuit,
        MenuRow::KeepPlaying => Tip::MenuQuitNo,
        MenuRow::ConfirmQuit => Tip::MenuQuitYes,
    });
    match row {
        MenuRow::Save | MenuRow::Load if !offered => about.with_detail(pen.line(Tip::MenuNoSave)),
        MenuRow::Quit | MenuRow::ConfirmQuit => match quit {
            Some(kept) => about.with_detail(pen.line(kept)),
            None => about,
        },
        _ => about,
    }
}

/// The buttons of a dialog that are not its rows.
fn describe_menu_answers(
    mut pen: Pen,
    answers: Query<(Entity, &DialogAnswer)>,
    backs: Query<Entity, With<DialogBack>>,
    deletes: Query<Entity, With<DialogDelete>>,
) {
    let answers = answers.iter().map(|(node, answer)| {
        let tip = if answer.yes {
            Tip::MenuYes
        } else {
            Tip::MenuNo
        };
        (node, tip)
    });
    let backs = backs.iter().map(|node| (node, Tip::MenuBack));
    let deletes = deletes.iter().map(|node| (node, Tip::MenuDelete));
    for (node, tip) in answers.chain(backs).chain(deletes) {
        let words = pen.about(tip);
        pen.put(node, words);
    }
}

fn describe_library_pills(mut pen: Pen, pills: Query<(Entity, &LabelPill), Without<Tooltip>>) {
    for (pill, &LabelPill(kind)) in &pills {
        let tip = match kind {
            LabelPillKind::Real => Tip::LibraryReal,
            LabelPillKind::Fiction => Tip::LibraryFiction,
        };
        let words = pen.about(tip);
        pen.put(pill, words);
    }
}

fn describe_alert_buttons(mut pen: Pen, alerts: Query<Entity, With<AlertButton>>) {
    for alert in &alerts {
        let words = pen.keyed(pen.about(Tip::Alert), Tip::AlertKey, Action::HomeAlerts);
        pen.put(alert, words);
    }
}

fn describe_stop_buttons(mut pen: Pen, stops: Query<Entity, With<StopButton>>) {
    for stop in &stops {
        let words = pen.keyed(pen.about(Tip::SelectionStop), Tip::KeyPress, Action::Stop);
        pen.put(stop, words);
    }
}

/// The Weigh House's numbers, in the order the panel lists them.
fn describe_board_lines(mut pen: Pen, lines: Query<(Entity, &BoardFixedLine), Without<Tooltip>>) {
    for (line, &BoardFixedLine(number)) in &lines {
        let tip = match number {
            0 => Tip::BoardLift,
            1 => Tip::BoardLoad,
            _ => Tip::BoardHeadroom,
        };
        let words = pen.two(tip, Tip::BoardFixed);
        pen.put(line, words);
    }
}

fn describe_bench_picks(mut pen: Pen, options: Query<(Entity, &BenchOption), Without<Tooltip>>) {
    for (option, shown) in &options {
        let tip = match shown.pick {
            Pick::Keep => Tip::BenchesKeep,
            Pick::Idle => Tip::BenchesIdle,
            Pick::Job(_) => Tip::BenchesJob,
        };
        let words = pen.about(tip);
        pen.put(option, words);
    }
}

fn describe_confirm_buttons(
    mut pen: Pen,
    buttons: Query<(Entity, Has<InteractionDisabled>), With<ConfirmButton>>,
) {
    for (button, grey) in &buttons {
        let words = with_reason(
            &pen,
            Tip::TenderConfirm,
            grey.then_some(Tip::TenderUnpicked),
        );
        pen.put(button, words);
    }
}

fn describe_assign_buttons(
    mut pen: Pen,
    buttons: Query<(Entity, Has<InteractionDisabled>), With<AssignButton>>,
) {
    for (button, grey) in &buttons {
        let reason = grey.then_some(Tip::BenchesUnpicked);
        let words = with_reason(&pen, Tip::BenchesAssign, reason);
        pen.put(button, words);
    }
}

/// A grey free use is one the purse cannot pay for.
fn describe_free_use_buttons(
    mut pen: Pen,
    buttons: Query<(Entity, Has<InteractionDisabled>), With<FreeUseButton>>,
) {
    for (button, grey) in &buttons {
        let reason = grey.then_some(Tip::EventNoAether);
        let words = with_reason(&pen, Tip::FreeUseBuild, reason);
        pen.put(button, words);
    }
}

/// Grey says why.
fn with_reason(pen: &Pen, about: Tip, reason: Option<Tip>) -> Tooltip {
    match reason {
        Some(reason) => pen.two(about, reason),
        None => pen.about(about),
    }
}

fn describe_event_choices(
    mut pen: Pen,
    game: Res<HomeGame>,
    choices: Query<(Entity, &ChoiceButton, Has<InteractionDisabled>)>,
) {
    for (button, choice, grey) in &choices {
        let reason = grey.then(|| why_not(game.sim.check(&choice.0)));
        let words = with_reason(&pen, Tip::EventChoice, reason);
        pen.put(button, words);
    }
}

fn why_not(answer: Result<(), HomeRefusal>) -> Tip {
    match answer {
        Err(HomeRefusal::NotEnoughAether) => Tip::EventNoAether,
        Err(
            HomeRefusal::BenchBusy
            | HomeRefusal::BenchAway
            | HomeRefusal::WrongBench
            | HomeRefusal::NeedsBench,
        ) => Tip::EventNoBench,
        _ => Tip::EventNotNow,
    }
}

fn describe_time_buttons(
    mut pen: Pen,
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    holds: ClockHolds,
    buttons: Query<(Entity, &TimeButton)>,
) {
    let hold = holds.hold(&game);
    for (node, &button) in &buttons {
        let words = time_words(&pen, &game, &look.text, button, hold);
        pen.put(node, words);
    }
}

/// The walk's key is not in the key table, so its cap is written from the walk's own key.
fn describe_walk_button(mut pen: Pen, bare: Query<Entity, (With<WalkButton>, Without<Tooltip>)>) {
    for node in &bare {
        let key = key_cap(Binding::Key(WALK_KEY));
        let words = pen
            .about(Tip::TimeWalk)
            .with_detail(pen.filled(Tip::KeyPress, &[("key", &key)]));
        pen.put(node, words);
    }
}

/// What a time button does, and then why it is grey, or else its key.
fn time_words(
    pen: &Pen,
    game: &HomeGame,
    text: &HomeText,
    button: TimeButton,
    hold: Option<ClockHold>,
) -> Tooltip {
    let about = pen.about(time_about(button, game.speed == HomeSpeed::Paused));
    if button == TimeButton::Triple && !game.sim.fast_allowed() {
        let from = words_of_day(game.sim.data().clock.fast_from_day, &game.sim, text);
        return about.with_detail(pen.filled(Tip::TimeLocked, &[("date", &from)]));
    }
    if let Some(hold) = hold {
        return match held_tip(hold) {
            Some(held) => about.with_detail(pen.line(held)),
            None => about,
        };
    }
    pen.keyed(about, Tip::KeyPress, time_key(button))
}

/// What a press on a time button does.
pub(crate) fn time_about(button: TimeButton, paused: bool) -> Tip {
    match button {
        TimeButton::PausePlay if paused => Tip::TimePlay,
        TimeButton::PausePlay => Tip::TimePause,
        TimeButton::Double => Tip::TimeDouble,
        TimeButton::Triple => Tip::TimeTriple,
    }
}

/// The action whose key does what a time button does.
pub(crate) fn time_key(button: TimeButton) -> Action {
    match button {
        TimeButton::PausePlay => Action::HomePause,
        TimeButton::Double => Action::HomeDouble,
        TimeButton::Triple => Action::HomeTriple,
    }
}

/// The Pause menu and Settings lie over the time buttons, so nobody can ask what holds them then.
fn held_tip(hold: ClockHold) -> Option<Tip> {
    match hold {
        ClockHold::Replay => Some(Tip::HeldByReplay),
        ClockHold::ClosedMonth => Some(Tip::HeldByClose),
        ClockHold::BenchPanel => Some(Tip::HeldByBenches),
        ClockHold::Card => Some(Tip::HeldByCard),
        ClockHold::PauseMenu | ClockHold::Settings => None,
    }
}

fn describe_date(
    mut pen: Pen,
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    dates: Query<Entity, With<DateText>>,
) {
    let today = date_words(&game.sim, &look.text);
    for date in &dates {
        let words = pen
            .about(Tip::DateAbout)
            .with_detail(pen.filled(Tip::DateMonth, &[("date", &today)]));
        pen.put(date, words);
    }
}

/// The row of a measure: its name and its number.
fn describe_board_values(mut pen: Pen, values: Query<(&BoardValue, &ChildOf)>) {
    for (&BoardValue(measure), row) in &values {
        let Some((about, moves)) = measure_tips(measure) else {
            continue;
        };
        let words = pen.two(about, moves);
        pen.put(row.parent(), words);
    }
}

/// The three measures the board shows. The others have no row there.
fn measure_tips(measure: Measure) -> Option<(Tip, Tip)> {
    match measure {
        Measure::Hearth => Some((Tip::Hearth, Tip::HearthMoves)),
        Measure::Guard => Some((Tip::Guard, Tip::GuardMoves)),
        Measure::Accord => Some((Tip::Accord, Tip::AccordMoves)),
        Measure::Learning | Measure::Share | Measure::Ground => None,
    }
}

/// The row of a day: its number, its peg and its words.
fn describe_docket_days(mut pen: Pen, state: Res<HudState>, pegs: Query<(&DocketPeg, &ChildOf)>) {
    let Some(HudModel { docket, .. }) = &state.0 else {
        return;
    };
    for (&DocketPeg(day), row) in &pegs {
        let Some(peg) = docket.iter().find(|peg| peg.day == day) else {
            continue;
        };
        let words = pen.about(match peg.kind {
            PegKind::Past => Tip::DayPast,
            PegKind::Today => Tip::DayToday,
            PegKind::Key => Tip::DayMarked,
            PegKind::Covenant => Tip::DayCovenant,
            PegKind::Plain => Tip::DayPlain,
        });
        pen.put(row.parent(), words);
    }
}

fn describe_stack_row(
    mut pen: Pen,
    look: Res<HomeLook>,
    rows: Query<Entity, With<StackRowButton>>,
) {
    let days = look.table.hud.stack_flash_days;
    for row in &rows {
        let words = pen
            .about(Tip::StackRow)
            .with_detail(pen.filled(Tip::StackFlashes, &[("days", &days)]));
        pen.put(row, words);
    }
}

/// An empty notice says nothing.
fn describe_notice(mut pen: Pen, notices: Query<(Entity, &Text), With<HomeNotice>>) {
    for (notice, text) in &notices {
        let words = if text.0.is_empty() {
            Tooltip::default()
        } else {
            pen.about(Tip::Notice)
        };
        pen.put(notice, words);
    }
}

fn describe_place_labels(mut pen: Pen, labels: Query<(Entity, &PlaceLabel)>) {
    for (label, &PlaceLabel(place)) in &labels {
        let about = place_words(&pen, place);
        let words = match place {
            Place::WatchStair => pen.keyed(about, Tip::KeyHold, Action::WatchStair),
            _ => about.with_detail(pen.line(Tip::PlaceClick)),
        };
        pen.put(label, words);
    }
}

fn place_words(pen: &Pen, place: Place) -> Tooltip {
    let tip = match place {
        Place::BenchHall(bench) => return hall_words(pen, bench),
        Place::WeighHouse => Tip::WeighHouse,
        Place::Cradle => Tip::Cradle,
        Place::TallyWall => Tip::TallyWall,
        Place::Vault => Tip::Vault,
        Place::TreeWall => Tip::TreeWallPlace,
        Place::CovenantLamp => Tip::CovenantLamp,
        Place::WatchStair => Tip::WatchStair,
        Place::Plot(_) => Tip::Plot,
    };
    pen.about(tip)
}

/// A Bench is numbered from 1 on screen.
fn hall_words(pen: &Pen, BenchId(bench): BenchId) -> Tooltip {
    Tooltip::new(pen.filled(Tip::BenchHall, &[("number", &(u16::from(bench) + 1))]))
}

fn describe_hall_labels(mut pen: Pen, labels: Query<(Entity, &HallLabel), Without<Tooltip>>) {
    for (label, &HallLabel(bench)) in &labels {
        let words = hall_words(&pen, bench);
        pen.put(label, words);
    }
}

fn describe_district_labels(
    mut pen: Pen,
    look: Res<HomeLook>,
    labels: Query<(Entity, &SilhouetteLabel), Without<Tooltip>>,
) {
    for (label, &SilhouetteLabel(index)) in &labels {
        let faction = look
            .table
            .silhouettes
            .get(usize::from(index))
            .and_then(|silhouette| silhouette.faction);
        let words = match faction {
            Some(faction) => Tooltip::new(pen.filled(
                Tip::DistrictFaction,
                &[("faction", &faction_name(faction, &look.text))],
            )),
            None => pen.about(Tip::District),
        };
        pen.put(label, words);
    }
}
