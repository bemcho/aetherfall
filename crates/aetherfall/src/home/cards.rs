//! The home cards. The Tender card at the Vault (M12 Task 9, MOCK TenderCard; V2 L1540): the
//! finder picks one of the three seals and confirms it, which files the Tender as a home command.
//! The card opens when the Tender prompt opens, and again on `OpenTenderCard` (a click on the case
//! or the Vault). It closes on Confirm, Close or Escape, and whenever the prompt closes.
//!
//! The quiet Say's card (V2 L402, L1975): while a finding that no Weighing takes waits for its
//! area, "Nobody objects" shows the finding, one seal per use and what every faction receives. It
//! is a modal: only Confirm closes it, with a seal picked by a click or the left and right arrows.
//!
//! The Say card at the Weigh House (M13 Task 10, MOCK SayCard; V2 L1543, L1551, L1569): V2's lines
//! of the Say, the day-16 consequences and the Cantor's box. It shows while the Say prompt waits,
//! and Continue dismisses the Say. Continue never scrolls: the text above it does, when the window
//! is too small for the card.
//!
//! The Bench panel (M13 Task 11, MOCK SayCard "Both Benches are free"; V2 L1569, R58): it opens
//! on day 16 when Continue dismisses the Say, unless both Benches work (owner decision 2026-12-16),
//! and again whenever a Bench finishes its job from then on (owner decision 2026-12-15, R-HALL). It
//! holds the clock paused (H23). Each Bench takes one pick, and a free Bench opens on the first
//! job that costs nothing (owner 24/12/2026). Where there is none, nothing is picked and the button
//! waits, saying "Pick a job". "Assign both Benches" sends the picks' commands, which the driver
//! applies at the held tick. Esc closes it with no commands.
//!
//! The free-use panel once the lamp is out (M14 Task 9; no mockup, V2 L1550, L1578): one row per
//! free-use button, its price and what it moves; a button the purse cannot pay for is disabled.
//! "Later" puts the panel aside until a fly to the Covenant lamp, which the free-use alert's click
//! and Tab make, shows it again.
//!
//! The close dialog at the dawn of day 46 (M14 Task 10, MOCK SummaryCard; V2 L1578): while
//! "Close the Month" waits, "The Month closes" shows the free-use rows, without "Later", over
//! "Close the Month", which sends `CloseMonth`. The plain summary follows the closed Month (M18
//! replaces it with the full card): the Say, the measures, the Aims and the purse, and "Main
//! menu", which writes the closed save and leaves for the menu.
//!
//! The card a gate save opens on (M13 Task 9; HA 3.26 "A quit during the match"): while the gate
//! waits for the Weighing's result, "The Weighing was not finished" offers "Go to the Cradle",
//! which counts a new start of the Weighing (`StartWeighing`). The trip that follows is
//! `travel.rs`'s.
//!
//! The Call (M12 Task 11; V2 L1302, L1542, L1551; HA 3.26 "To the match"): while the Call waits,
//! Nadia's box (`StoryBox`) shows first; its Continue shows the call banner (`CallBanner`) with the
//! Sealing's three lines, hung under the Cradle door on the screen. "Go to the Cradle", Enter or a
//! click on the Cradle pushes `GoToWeighing` once. Both views follow the ledger: they show while
//! the Call is open, after a load too, and close when it closes (Decision M12-10). The driver runs
//! Home to the Weighing gate on the `Called` that follows; `travel.rs` opens the battle there.
//!
//! The filing toast (M12 Task 10; V2 L1540, L1541): when the Keepers or the rival file a Tender,
//! its line shows at top centre for 10 s of real time. It asks nothing and the clock runs on. It
//! is the one Home view that follows an event, so it is not rebuilt on entering Home, and a replay
//! never shows it. It hangs under the top row and the news row, clear of the refusal notice and
//! the alerts bar at bottom centre.
//!
//! Enter presses the default button of the topmost open card (HA 3.26 Keys).

use std::time::Duration;

use af_cards::{tree::TreeEntry, use_row::Area};
use af_home::{
    command::{HomeAction, HomeEvent, Prompt},
    covenant::quiet_options,
    docket::CovenantView,
    ledger::{HomeState, Ledger, Tender},
    sim::HomeSim,
    tender::{self, TenderOption},
    time::day_of,
};
use bevy::{
    camera::CameraUpdateSystems,
    input::InputSystems,
    input_focus::{FocusCause, InputFocus, InputFocusSystems, InputFocusVisible},
    picking::events::PointerScroll,
    prelude::*,
    text::{LineBreak, LineHeight},
    transform::TransformSystems,
    ui::{InteractionDisabled, UiScale, UiSystems},
    ui_widgets::{Activate, ScrollArea},
};
use gt_hud::{HudSystems, keys_on_world};
use gt_settings::settings_closed;

use super::{
    BELOW_TOP_ROW_PX, HomeScene, HomeSystems,
    driver::{HomeEventMsg, HomeGame, HomeLook, HomeSpeed, replaying},
    escape::{ClosesOnEscape, despawn_on_escape},
    hud::{HomeNotice, fly_to, show_in_notice},
    layout::{Place, TableLayout},
    next_step_line::BelowTheHint,
    refusal::home_refusal_line,
    saved_games::{go_back_to_the_saved_month, start_a_new_month},
    scene::map_point,
    text::{
        BenchPanel, BenchRow, HomeText, Pick, PickWords, QuietSayCardText, SayCardText,
        TenderCardText, TenderColumn, UseButtonText, area_name, bench_panel,
        checked_panel_commands, field_name, filed_line, picks_after,
        quiet_say_card_after_the_trial, say_card, sealing_lines, summary_dialog_lines,
        summary_v3_lines, tender_card_text, use_button_lines, use_object_name, was_fixed_line,
    },
    trial_card::{TrialPutAside, trial_on_screen},
    ui_toggle::{HeaderIsFull, HoldsTheClock, OpenInFull, home_ui_shown},
    views::confirm_label,
    window_order::WindowOrder,
};
use crate::{
    camera::a_card_picks_with_the_arrows,
    driver::LookAt,
    pause::pause_closed,
    ui_feedback::{Interactive, Lift, Skin},
    ui_theme::{
        ACTION_GAP_PX, ACTION_HEIGHT_PX, ButtonLook, ButtonState, CARD_INSET_PX, DIALOG_INSET_PX,
        Elevation, FirstLine, SURFACE_BORDER_PX, TITLE_TEXT_GAP_PX, UiFont, UiTheme,
        icons::ResearchPill, whole_rows,
    },
    widgets::{self, Draggable, MODAL_LAYER, OpensInFront, TextStyle, WindowHeader},
};

// Look values from MOCK TenderCard: the panel's width and padding, the seal columns' gap, padding
// and height, the area swatch, and the title size of the Board 11 dialogs.
const CARD_WIDTH_PX: f32 = 1064.0;
const CARD_MAX_WIDTH_PERCENT: f32 = 96.0;
const CARD_GAP_PX: f32 = ACTION_GAP_PX;
const COLUMN_GAP_PX: f32 = 16.0;
const COLUMN_PAD_PX: f32 = 16.0;
// The live Fallow Trim copy takes six lines at the reference width.
const SEAL_DESCRIPTION_PX: f32 = 102.0;
const COLUMN_HEIGHT_PX: f32 = 364.0;
const COLUMN_ROW_GAP_PX: f32 = 6.0;
const SWATCH_PX: f32 = 12.0;
const TITLE_PX: f32 = 24.0;
const USE_NAME_PX: f32 = 22.0;
// Look values from MOCK SayCard: the Say panel's width, the row labels' width and the rows'
// padding, the Cantor's box's width and padding, and its name's size.
const SAY_ROWS_WIDTH_PX: f32 = 692.0;
const SAY_LABEL_WIDTH_PX: f32 = 150.0;
const SAY_ROW_PAD_PX: f32 = 6.0;
const CANTOR_WIDTH_PX: f32 = 308.0;
const CANTOR_PAD: UiRect = UiRect::axes(Val::Px(16.0), Val::Px(14.0));
const CANTOR_NAME_PX: f32 = 15.0;
const BENCH_PANEL_WIDTH_PX: f32 = 456.0;
const BENCH_JOB_MIN_PX: f32 = 48.;
// The free-use panel and the gate card have no mockup: they take Board 11's dialog width.
const FREE_USE_PANEL_WIDTH_PX: f32 = 520.0;
const GATE_CARD_WIDTH_PX: f32 = 520.0;
// Nadia's box takes Board 11's dialog width; the call banner, which no mockup draws, a narrower
// panel that leaves the Cradle above it in view, hung this far under the door's point.
const STORY_BOX_WIDTH_PX: f32 = 520.0;
const SUMMARY_DIALOG_WIDTH_PX: f32 = 520.0;

const CLOSE_DIALOG_WIDTH_PX: f32 = 520.0;
const FREE_USE_ROW_RULE_PX: f32 = 1.0;
const CALL_BANNER_WIDTH_PX: f32 = 420.0;
const CALL_BANNER_BELOW_DOOR_PX: f32 = 12.0;
const TENDER_WINDOW: Draggable = Draggable("tender");
const FREE_USE_WINDOW: Draggable = Draggable("free_use");
const BENCH_PANEL_WINDOW: Draggable = Draggable("bench_panel");
// The filing toast (M12 Task 10): 10 s of real time, under the date row and the news row at top
// centre, above any card it might meet there, a modal too; it takes no pointer.
const TOAST_SHOWN: Duration = Duration::from_secs(10);
const TOAST_TOP_PX: f32 = BELOW_TOP_ROW_PX + ACTION_HEIGHT_PX + widgets::PANEL_MARGIN_PX;
const TOAST_Z: i32 = MODAL_LAYER + 1;

/// A home card's root: a centred, raised panel above the HUD. Cards stack by `GlobalZIndex`.
#[derive(Component)]
pub(super) struct HomeCard;

/// The button Enter presses on its card (HA 3.26 Keys).
#[derive(Component)]
pub(super) struct DefaultButton;

#[derive(Component)]
pub struct TenderCard;

/// The card that asks a quiet finding's area.
#[derive(Component)]
pub struct QuietSayCard;

/// The seal the player has chosen on a card of seals, if any.
#[derive(Component, Default, PartialEq)]
struct PickedSeal(Option<Area>);

/// Opens the Tender card while the Tender prompt is open: written by a click on the case or the
/// Vault.
#[derive(Message)]
pub struct OpenTenderCard;

/// One seal's column, a card that picks its area when clicked.
#[derive(Component)]
pub(super) struct SealColumn(Area);

/// The "Selected" badge on a seal's column.
#[derive(Component)]
struct SelectedBadge(Area);

#[derive(Component)]
pub(super) struct ConfirmButton;

#[derive(Component)]
pub(super) struct CloseButton;

/// The Say card: it shows while the Say prompt waits to be dismissed.
#[derive(Component)]
pub struct SayCard;

#[derive(Component)]
struct SayLamp;

#[derive(Component)]
pub(super) struct ContinueButton;

/// The Bench panel; `picks` are Bench 1's and Bench 2's picks, the defaults at first.
#[derive(Component)]
pub struct BenchPanelCard {
    pub picks: [Option<Pick>; 2],
}

impl BenchPanelCard {
    /// Both Benches' picks, once each has one.
    fn chosen(&self) -> Option<[Pick; 2]> {
        match &self.picks {
            [Some(first), Some(second)] => Some([first.clone(), second.clone()]),
            _ => None,
        }
    }
}

/// The jobs and prices the open Bench panel shows. A Month that has moved on since offers others.
#[derive(Component)]
struct ShownJobs(BenchPanel);

/// The player asks for the Bench panel. It opens while a Bench is idle and no card waits.
#[derive(Event)]
pub(super) struct OpenBenchPanel;

/// One pick on the panel: the row of its Bench and what it picks.
#[derive(Component)]
pub(super) struct BenchOption {
    row: usize,
    pub(super) pick: Pick,
}

#[derive(Component)]
pub(super) struct AssignButton;

/// The free-use panel: it shows while `Prompt::FreeUse` is open and "Later" has not put it aside.
#[derive(Component)]
pub struct FreeUsePanel;

/// A free-use button; its id is the use it builds. Its Activate observer sends `BuildUse`.
#[derive(Component)]
pub struct FreeUseButton(pub String);

/// What the free-use panel shows; it is rebuilt when a build or the purse changes it.
#[derive(Component, Clone, PartialEq, Eq, Debug)]
struct FreeUseRows(Vec<FreeUseRow>);

#[derive(Clone, PartialEq, Eq, Debug)]
struct FreeUseRow {
    use_id: String,
    words: UseButtonText,
}

#[derive(Component)]
pub(super) struct LaterButton;

/// Whether "Later" has put the free-use panel aside.
#[derive(Resource, Default)]
pub(super) struct FreeUseLater(pub(super) bool);

/// The close dialog: it shows while "Close the Month" waits, with the free-use rows it carries.
#[derive(Component)]
pub struct CloseDialog;

/// "Close the Month"; its Activate observer sends `CloseMonth` once.
#[derive(Component)]
pub struct CloseMonthButton;

/// The plain summary of the closed Month, with "Start a new Month".
#[derive(Component)]
pub struct SummaryDialog;

/// "Back" on the summary of a Month that is only looked at, in the place of "Start a new Month".
#[derive(Component)]
pub(super) struct BackToTheSavedMonthButton;

/// "Start a new Month" on the plain summary.
#[derive(Component)]
pub struct NewMonthButton;

/// "The Weighing was not finished": it shows when Home opens on a gate save, until the player goes
/// to the Cradle or the result is in.
#[derive(Component)]
pub struct WeighingNotFinishedCard;

#[derive(Component)]
pub(super) struct GoToTheCradleButton;

/// Whether Home opened on a save made while the gate waited for the result, and the player has not
/// yet gone back to the Cradle. Only then is the Weighing unfinished; in live play the player who
/// just went to the Weighing sees no card (HA 3.26).
#[derive(Resource, Default)]
pub(crate) struct LoadedAtTheGate(bool);

impl LoadedAtTheGate {
    /// A Month loaded as `sim` opens on the card when it was saved at the gate.
    pub(crate) fn opened_on(sim: &HomeSim) -> Self {
        Self(gate_open(sim))
    }
}

/// Nadia's box at the Call (V2 L1551, R87); its Continue shows the call banner.
#[derive(Component)]
pub struct StoryBox;

/// The call banner at the Cradle door: the Sealing's lines, the hint and "Go to the Cradle".
#[derive(Component)]
pub struct CallBanner;

#[derive(Component)]
pub(super) struct StoryContinueButton;

#[derive(Component)]
pub(super) struct GoToWeighingButton;

/// The filing toast, taken down once real time reaches `until`.
#[derive(Component)]
pub struct FiledToast {
    until: Duration,
}

pub fn add_cards(app: &mut App) {
    // The free-use panel reads the flies the alerts make; the HUD registers them in live play.
    app.add_message::<OpenTenderCard>()
        .add_message::<LookAt>()
        .init_resource::<FreeUseLater>()
        .init_resource::<LoadedAtTheGate>()
        .add_observer(drop_the_focus_with_continue)
        .add_observer(open_the_bench_panel_when_asked)
        .add_systems(
            PreUpdate,
            (
                lend_the_focus_to_home
                    .after(InputSystems)
                    .before(HudSystems::Input),
                take_the_focus_back.after(InputFocusSystems::Dispatch),
            )
                .run_if(any_with_component::<ContinueButton>),
        )
        .add_systems(
            Update,
            (
                press_the_default_button_on_enter,
                move_the_quiet_pick_with_the_arrows.run_if(a_card_picks_with_the_arrows),
            )
                .in_set(HomeSystems::Input)
                .run_if(keys_on_world())
                .run_if(pause_closed)
                .run_if(settings_closed())
                .run_if(home_ui_shown)
                .run_if(any_with_component::<HomeCard>),
        )
        .add_systems(
            Update,
            (
                open_tender_card,
                close_card_when_the_prompt_closes,
                close_the_quiet_say_card_once_it_may_not_ask,
                open_quiet_say_card,
                show_the_picked_seal,
                name_the_picked_seal_on_confirm,
                close_say_card_when_the_say_is_dismissed,
                open_say_card,
                reopen_the_bench_panel_when_a_job_ends.run_if(not(replaying)),
                show_the_bench_picks,
                (name_the_assign_button, enable_the_assign_button),
                hold_the_clock_while_the_bench_panel_is_open
                    .run_if(any_with_component::<BenchPanelCard>),
                show_the_free_use_panel_again,
                forget_later_once_the_free_use_closes,
                show_the_free_use_panel,
                show_the_close_dialog,
                show_the_summary_dialog,
                close_the_gate_card_once_the_result_is_in,
                open_the_gate_card,
            )
                .chain()
                .in_set(HomeSystems::Sync)
                .run_if(resource_exists::<HomeGame>),
        )
        .add_systems(
            Update,
            (close_the_call_views_while_they_may_not_ask, open_nadias_box)
                .chain()
                .in_set(HomeSystems::Sync)
                .run_if(resource_exists::<HomeGame>),
        )
        .add_systems(
            PostUpdate,
            fit_tender
                .run_if(not(resource_exists::<widgets::HudEdges>))
                .after(UiSystems::Propagate)
                .before(UiSystems::Layout),
        )
        .add_systems(PostUpdate, seat_the_says_continue.after(UiSystems::Layout))
        .add_systems(
            PostUpdate,
            hang_the_call_banner_at_the_door
                .after(CameraUpdateSystems)
                .after(TransformSystems::Propagate)
                .before(UiSystems::Layout)
                .run_if(any_with_component::<CallBanner>),
        )
        .add_systems(
            Update,
            (
                show_the_filed_toast.run_if(not(replaying)),
                take_down_the_filed_toast,
            )
                .chain()
                .in_set(HomeSystems::Sync)
                .run_if(resource_exists::<HomeGame>),
        );
}

/// The Keepers' and the rival's filings of this frame, one line each in filing order, replace any
/// toast still up.
fn show_the_filed_toast(
    mut commands: Commands,
    mut events: MessageReader<HomeEventMsg>,
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    theme: Res<UiTheme>,
    time: Res<Time<Real>>,
    toasts: Query<Entity, With<FiledToast>>,
) {
    let ledger = game.sim.ledger();
    let lines: Vec<String> = events
        .read()
        .filter_map(|message| filed_tender(message, ledger))
        .filter_map(|tender| filed_line(tender, game.sim.data(), &look.text))
        .collect();
    if lines.is_empty() {
        return;
    }
    for toast in &toasts {
        commands.entity(toast).despawn();
    }
    let until = time.elapsed() + TOAST_SHOWN;
    spawn_filed_toast(&mut commands, &theme, lines.join("\n"), until);
}

/// The ledger's Tender a `TenderFiled` names; a faction files at most one Tender a Month.
fn filed_tender<'a>(message: &HomeEventMsg, ledger: &'a Ledger) -> Option<&'a Tender> {
    match &message.event {
        HomeEvent::TenderFiled { faction, .. } => ledger
            .tenders
            .iter()
            .find(|tender| tender.faction == *faction),
        _ => None,
    }
}

fn spawn_filed_toast(commands: &mut Commands, theme: &UiTheme, words: String, until: Duration) {
    commands.spawn((
        FiledToast { until },
        BelowTheHint(TOAST_TOP_PX),
        HomeScene,
        widgets::panel_at(Node {
            position_type: PositionType::Absolute,
            left: Val::Percent(50.0),
            top: Val::Px(TOAST_TOP_PX),
            padding: UiRect::all(Val::Px(widgets::PANEL_PAD_PX)),
            ..default()
        }),
        UiTransform::from_translation(Val2::percent(-50.0, 0.0)),
        GlobalZIndex(TOAST_Z),
        children![widgets::label(
            theme,
            words,
            widgets::TEXT_PX,
            UiFont::Body,
            UiTheme::PRIMARY_TEXT
        )],
    ));
}

fn take_down_the_filed_toast(
    mut commands: Commands,
    time: Res<Time<Real>>,
    toasts: Query<(Entity, &FiledToast)>,
) {
    for (toast, shown) in &toasts {
        if time.elapsed() >= shown.until {
            commands.entity(toast).despawn();
        }
    }
}

/// Enter presses the enabled default button of the card in front; a disabled one (Confirm before a
/// seal is picked) ignores it. Under another window the card is not in front: the player may not
/// see what Enter would order.
fn press_the_default_button_on_enter(
    keys: Res<ButtonInput<KeyCode>>,
    mut commands: Commands,
    cards: Query<Entity, With<HomeCard>>,
    order: WindowOrder,
    children: Query<&Children>,
    defaults: Query<(), (With<DefaultButton>, Without<InteractionDisabled>)>,
) {
    if !keys.just_pressed(KeyCode::Enter) {
        return;
    }
    let Some(topmost) = order.front_of(cards) else {
        return;
    };
    if order.lies_under_a_window(topmost) {
        return;
    }
    let pressed = children
        .iter_descendants(topmost)
        .find(|&entity| defaults.contains(entity));
    if let Some(entity) = pressed {
        commands.trigger(Activate { entity });
    }
}

/// Keep the fade pinned to the viewport, independent of the height of the footer.
pub(super) fn card_body(commands: &mut Commands, card: Entity, gap: f32) -> Entity {
    scroll_frame(commands, card, gap).1
}

pub(super) fn scroll_frame(commands: &mut Commands, card: Entity, gap: f32) -> (Entity, Entity) {
    let frame = commands
        .spawn((
            ChildOf(card),
            Node {
                min_height: px(0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    let body = commands
        .spawn((
            ChildOf(frame),
            ScrollArea,
            Node {
                row_gap: px(gap),
                min_height: px(0),
                overflow: Overflow::scroll_y(),
                ..widgets::action_column()
            },
            Pickable::default(),
        ))
        .id();
    commands.spawn((
        ChildOf(frame),
        whole_rows::bottom_fade(body, 0., 0.),
        whole_rows::FadeButtonLabels,
    ));
    // ScrollArea stops its own events. Forward those over the title, padding or footer.
    // A Trial rewrite replaces the frame. Retire its observer with it.
    commands.entity(frame).insert(
        Observer::new(
            move |mut wheel: On<PointerScroll>, mut commands: Commands| {
                wheel.propagate(false);
                if wheel.original_event_target() == body {
                    return;
                }
                commands.trigger(PointerScroll {
                    entity: body,
                    ..wheel.event().clone()
                });
            },
        )
        .with_entity(card),
    );
    (frame, body)
}

/// The parent column already supplies one ordinary row gap.
pub(super) fn action_section(commands: &mut Commands, card: Entity) -> Entity {
    commands
        .spawn((
            ChildOf(card),
            Node {
                margin: UiRect::top(px(ACTION_HEIGHT_PX - CARD_GAP_PX)),
                flex_shrink: 0.,
                ..widgets::action_column()
            },
            Pickable::IGNORE,
        ))
        .id()
}

/// A card that refuses every other order until it is answered. It stands above the windows the
/// player can drag, and cannot be dragged itself.
fn spawn_modal_card(
    commands: &mut Commands,
    width_px: f32,
    first: FirstLine,
    card: impl Bundle,
) -> Entity {
    let root = spawn_raised_card(
        commands,
        width_px,
        first,
        card,
        CardSurface::Panel,
        percent(96),
    );
    commands.entity(root).insert(GlobalZIndex(MODAL_LAYER));
    root
}

pub(super) enum CardSurface {
    Panel,
    Dialog,
}

pub(super) fn spawn_raised_card(
    commands: &mut Commands,
    width_px: f32,
    first: FirstLine,
    card: impl Bundle,
    surface: CardSurface,
    max_height: Val,
) -> Entity {
    let mut node = Node {
        position_type: PositionType::Absolute,
        left: Val::Percent(50.0),
        top: Val::Percent(50.0),
        width: Val::Px(width_px),
        max_width: Val::Percent(CARD_MAX_WIDTH_PERCENT),
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(CARD_GAP_PX),
        padding: first.padding(DIALOG_INSET_PX),
        max_height,
        ..default()
    };
    let elevation = match surface {
        CardSurface::Panel => Elevation::Panel,
        CardSurface::Dialog => Elevation::Dialog,
    };
    let surface = elevation.components(&mut node);
    commands
        .spawn((
            card,
            first,
            HomeCard,
            HomeScene,
            node,
            surface,
            BackgroundColor(UiTheme::PANEL_BG),
            BorderColor::all(UiTheme::PANEL_BORDER),
            UiTransform::from_translation(Val2::percent(-50.0, -50.0)),
            OpensInFront,
            Pickable::default(),
        ))
        .id()
}

fn say_prompt_open(sim: &HomeSim) -> bool {
    sim.ledger().prompts.contains(&Prompt::Say)
}

/// The card shows while the Say waits, opening after a load too; not once Continue has sent the
/// dismissal, so it does not open again before the dismissal applies.
fn open_say_card(
    mut commands: Commands,
    cards: Query<(), With<SayCard>>,
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    theme: Res<UiTheme>,
    focus: Option<ResMut<InputFocus>>,
    visible: Option<ResMut<InputFocusVisible>>,
) {
    let dismissing = game.outbox.contains(&HomeAction::Dismiss(Prompt::Say));
    if !cards.is_empty() || dismissing || !say_prompt_open(&game.sim) {
        return;
    }
    let words = say_card(&game.sim, &look.text)
        .expect("the Say opens its prompt after it makes the covenant");
    let covenant = game.sim.covenant_view().expect("the Say has a covenant");
    let continue_button = spawn_say_card(&mut commands, &theme, &look.text, &words, &covenant);
    if let (Some(mut focus), Some(mut visible)) = (focus, visible) {
        focus.set(continue_button, FocusCause::Auto);
        visible.0 = true;
    }
}

/// Seats Continue by what the last layout showed of the Say's text. The card opens with Continue under
/// the text, where it covers no line in the frame before this can tell.
fn seat_the_says_continue(
    footers: Query<(Entity, &SayFooter)>,
    bodies: Query<&ComputedNode>,
    mut nodes: Query<&mut Node>,
) {
    for (footer, say) in &footers {
        let seat = bodies.get(say.body).ok().and_then(ContinueSeat::for_text);
        let Some(seat) = seat else {
            continue;
        };
        let Ok([mut footer, mut ledger]) = nodes.get_many_mut([footer, say.ledger]) else {
            continue;
        };
        if footer.margin.top != seat.footer_margin_top() {
            footer.margin.top = seat.footer_margin_top();
            ledger.padding.bottom = seat.ledger_reserve();
        }
    }
}

/// Continue's focus only draws its ring. A focused button would press itself on Enter and Space,
/// even under a pause dialog, and keep Home's actions from Home, whether a key or a mouse button
/// is bound to them. So Continue gives the focus up while each frame's input is handed out.
fn lend_the_focus_to_home(
    focus: Option<ResMut<InputFocus>>,
    buttons: Query<(), With<ContinueButton>>,
) {
    if let Some(mut focus) = focus
        && focus.get().is_some_and(|holder| buttons.contains(holder))
    {
        focus.clear();
    }
}

/// Continue takes back the focus it lent. A click also clears the focus, but hides it too, so the
/// ring stays away after one.
fn take_the_focus_back(
    focus: Option<ResMut<InputFocus>>,
    visible: Option<Res<InputFocusVisible>>,
    button: Single<Entity, With<ContinueButton>>,
) {
    if let Some(mut focus) = focus
        && visible.is_some_and(|visible| visible.0)
        && focus.get().is_none()
    {
        focus.set(*button, FocusCause::Auto);
    }
}

/// However the Say card closes, the focus goes with Continue, unless something else has taken it.
fn drop_the_focus_with_continue(
    gone: On<Remove<ContinueButton>>,
    focus: Option<ResMut<InputFocus>>,
    visible: Option<ResMut<InputFocusVisible>>,
) {
    if let (Some(mut focus), Some(mut visible)) = (focus, visible)
        && focus.get() == Some(gone.entity)
    {
        focus.clear();
        visible.0 = false;
    }
}

fn close_say_card_when_the_say_is_dismissed(
    mut commands: Commands,
    game: Res<HomeGame>,
    cards: Query<Entity, With<SayCard>>,
) {
    if !say_prompt_open(&game.sim) {
        for card in &cards {
            commands.entity(card).despawn();
        }
    }
}

/// Continue dismisses the Say, closes the card and opens the Bench panel if a Bench is idle.
fn continue_after_the_say(
    _activate: On<Activate>,
    mut commands: Commands,
    cards: Query<Entity, With<SayCard>>,
    mut game: ResMut<HomeGame>,
    look: Res<HomeLook>,
    theme: Res<UiTheme>,
) {
    game.outbox.push(HomeAction::Dismiss(Prompt::Say));
    for card in &cards {
        commands.entity(card).despawn();
    }
    open_bench_panel_if_a_bench_is_idle(&mut commands, &mut game, &theme, &look.text);
}

/// The panel pauses home as it opens (H23), so the Say's dismissal and the panel's commands apply
/// at the Say's tick. While both Benches work, home runs on and the next job's end opens the panel.
fn open_bench_panel_if_a_bench_is_idle(
    commands: &mut Commands,
    game: &mut HomeGame,
    theme: &UiTheme,
    text: &HomeText,
) {
    let Some(panel) = bench_panel(&game.sim, text) else {
        return;
    };
    game.speed = HomeSpeed::Paused;
    info!("Home speed: paused");
    let was_fixed = was_fixed_line(game.sim.data(), text);
    let hint = panel.hint.clone();
    spawn_bench_panel(commands, theme, text, panel, &hint, &was_fixed);
}

fn open_the_bench_panel_when_asked(
    _asked: On<OpenBenchPanel>,
    mut commands: Commands,
    open: Query<(), With<BenchPanelCard>>,
    mut game: ResMut<HomeGame>,
    look: Res<HomeLook>,
    theme: Res<UiTheme>,
) {
    if game.sim.blocked() {
        return;
    }
    commands.trigger(OpenInFull(BENCH_PANEL_WINDOW));
    if open.is_empty() {
        open_bench_panel_if_a_bench_is_idle(&mut commands, &mut game, &theme, &look.text);
    }
}

/// A job that ends once no Bench is fixed any more leaves its Bench idle, so the panel opens again:
/// once for all the jobs that end together. A Bench the player stops, or frees by building the use
/// it was readying, opens nothing. A replay never pauses itself, so it never opens the panel.
fn reopen_the_bench_panel_when_a_job_ends(
    mut commands: Commands,
    mut events: MessageReader<HomeEventMsg>,
    mut game: ResMut<HomeGame>,
    look: Res<HomeLook>,
    theme: Res<UiTheme>,
) {
    let last_end = events
        .read()
        .filter(|message| leaves_a_bench_idle_today(message, &game.sim))
        .last();
    if let Some(end) = last_end {
        info!("Home {}: Bench panel reopened", end.tick);
        open_bench_panel_if_a_bench_is_idle(&mut commands, &mut game, &theme, &look.text);
    }
}

/// Up to `fixed_to_day` the fixed nets start again by themselves. Rock City's F5 skips a whole day,
/// and an end the clock has skipped past must not hold the skipping.
fn leaves_a_bench_idle_today(message: &HomeEventMsg, sim: &HomeSim) -> bool {
    let day = day_of(message.tick);
    matches!(message.event, HomeEvent::ProjectDone { .. })
        && day > sim.data().jobs.mending_nets.fixed_to_day
        && day == sim.day()
}

/// The speed keys cannot start the clock while the panel is open.
fn hold_the_clock_while_the_bench_panel_is_open(mut game: ResMut<HomeGame>) {
    if game.speed != HomeSpeed::Paused {
        game.speed = HomeSpeed::Paused;
    }
}

fn pick_bench_option(
    activate: On<Activate>,
    options: Query<&BenchOption>,
    mut panels: Query<&mut BenchPanelCard>,
    game: Res<HomeGame>,
) {
    let Ok(option) = options.get(activate.entity) else {
        return;
    };
    for mut panel in &mut panels {
        panel.picks = picks_after(&game.sim, &panel.picks, option.row, &option.pick);
    }
}

/// Each Bench's picked job wears the brass rim.
fn show_the_bench_picks(
    panels: Query<&BenchPanelCard, Changed<BenchPanelCard>>,
    mut options: Query<(&BenchOption, &mut Skin)>,
) {
    let Ok(panel) = panels.single() else {
        return;
    };
    for (option, mut skin) in &mut options {
        skin.set_if_neq(Skin::Card {
            chosen: panel.picks[option.row].as_ref() == Some(&option.pick),
        });
    }
}

/// "Assign both Benches" says "Pick a job" until each Bench has its pick (owner 24/12/2026).
fn name_the_assign_button(
    look: Res<HomeLook>,
    panels: Query<&BenchPanelCard, Changed<BenchPanelCard>>,
    buttons: Query<Entity, With<AssignButton>>,
    children: Query<&Children>,
    mut texts: Query<&mut Text>,
) {
    let Ok(panel) = panels.single() else {
        return;
    };
    let words = look.text.line(if panel.chosen().is_some() {
        "bench_panel.assign"
    } else {
        "bench_panel.pick_a_job"
    });
    for button in &buttons {
        relabel(button, words, &children, &mut texts);
    }
}

/// The button waits, disabled, for the same.
fn enable_the_assign_button(
    mut commands: Commands,
    panels: Query<&BenchPanelCard, Changed<BenchPanelCard>>,
    buttons: Query<Entity, With<AssignButton>>,
) {
    let Ok(panel) = panels.single() else {
        return;
    };
    for button in &buttons {
        if panel.chosen().is_some() {
            commands.entity(button).remove::<InteractionDisabled>();
        } else {
            commands.entity(button).insert(InteractionDisabled);
        }
    }
}

/// Rewrites the words on `button`.
pub(super) fn relabel(
    button: Entity,
    words: &str,
    children: &Query<&Children>,
    texts: &mut Query<&mut Text>,
) {
    for label in children.iter_descendants(button) {
        if let Ok(mut text) = texts.get_mut(label) {
            words.clone_into(&mut text.0);
        }
    }
}

/// "Assign both Benches" sends the picks' commands in one frame and closes the panel. An untouched
/// free Bench sends its first free job. A panel whose jobs or prices no longer hold sends nothing
/// and shows the new ones, and a refused job leaves the panel open with the reason in the notice.
fn assign_the_bench_picks(
    _activate: On<Activate>,
    mut commands: Commands,
    panels: Query<(Entity, &BenchPanelCard, &ShownJobs)>,
    mut game: ResMut<HomeGame>,
    look: Res<HomeLook>,
    theme: Res<UiTheme>,
    mut notices: Query<&mut Text, With<HomeNotice>>,
) {
    for (panel, card, shown) in &panels {
        let Some(picks) = card.chosen() else {
            continue;
        };
        let now = bench_panel(&game.sim, &look.text);
        if now.as_ref() != Some(&shown.0) {
            commands.entity(panel).despawn();
            if let Some(now) = now {
                let hint = look.text.line("bench_panel.changed");
                let was_fixed = was_fixed_line(game.sim.data(), &look.text);
                spawn_bench_panel(&mut commands, &theme, &look.text, now, hint, &was_fixed);
            }
            continue;
        }
        match checked_panel_commands(&game.sim, &picks) {
            Ok(actions) => {
                game.outbox.extend(actions);
                commands.entity(panel).despawn();
            }
            Err(reason) => show_in_notice(&mut notices, home_refusal_line(reason)),
        }
    }
}

/// The title and hint, each Bench's heading over its picks, the notes, and the Assign button.
fn spawn_bench_panel(
    commands: &mut Commands,
    theme: &UiTheme,
    text: &HomeText,
    panel: BenchPanel,
    hint: &str,
    was_fixed: &str,
) {
    let picks = panel.rows.each_ref().map(|row| row.default_pick().cloned());
    let card = spawn_raised_card(
        commands,
        BENCH_PANEL_WIDTH_PX,
        FirstLine::TITLE,
        (
            BenchPanelCard { picks },
            ClosesOnEscape,
            BENCH_PANEL_WINDOW,
            HoldsTheClock,
        ),
        CardSurface::Panel,
        // A centred panel leaves 54 px above it at 720p, below the clock.
        percent(85),
    );
    commands.entity(card).observe(despawn_on_escape);
    commands.spawn((
        ChildOf(card),
        WindowHeader,
        widgets::styled_text(theme, &panel.title, TextStyle::WindowTitle),
    ));
    let body = card_body(commands, card, ACTION_GAP_PX);
    commands.spawn((
        ChildOf(body),
        widgets::styled_text(theme, hint, TextStyle::Note),
    ));
    for (index, row) in panel.rows.iter().enumerate() {
        spawn_bench_heading(commands, body, theme, row, was_fixed);
        spawn_bench_options(commands, body, theme, index, row);
    }
    for note in &panel.notes {
        commands.spawn((
            ChildOf(body),
            widgets::styled_text(theme, note, TextStyle::Note),
        ));
    }
    let actions = action_section(commands, card);
    commands
        .spawn((
            ChildOf(actions),
            widgets::button(theme, text.line("bench_panel.assign"), AssignButton),
            DefaultButton,
        ))
        .observe(assign_the_bench_picks);
    commands.entity(card).insert(ShownJobs(panel));
}

/// "Bench 2: Mending nets 3 / 10 (was fixed on Mending nets to day 15)".
fn spawn_bench_heading(
    commands: &mut Commands,
    card: Entity,
    theme: &UiTheme,
    row: &BenchRow,
    was_fixed: &str,
) {
    let heading = commands
        .spawn((
            ChildOf(card),
            Node {
                flex_wrap: FlexWrap::Wrap,
                align_items: AlignItems::Baseline,
                column_gap: Val::Px(COLUMN_ROW_GAP_PX),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    commands.spawn((
        ChildOf(heading),
        widgets::styled_text(theme, &row.now, TextStyle::CardTitle),
    ));
    if row.was_fixed {
        commands.spawn((
            ChildOf(heading),
            widgets::styled_text(theme, was_fixed, TextStyle::Note),
        ));
    }
}

/// One full-width card per pick, the Bench's default picked.
fn spawn_bench_options(
    commands: &mut Commands,
    card: Entity,
    theme: &UiTheme,
    index: usize,
    row: &BenchRow,
) {
    let list = commands
        .spawn((
            ChildOf(card),
            Node {
                flex_shrink: 0.,
                ..widgets::action_column()
            },
            Pickable::IGNORE,
        ))
        .id();
    for (pick, words) in &row.options {
        let node = Node {
            min_height: px(BENCH_JOB_MIN_PX),
            flex_shrink: 0.,
            padding: UiRect::all(px(CARD_INSET_PX)),
            border: UiRect::all(px(SURFACE_BORDER_PX)),
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::Center,
            row_gap: Val::Px(TITLE_TEXT_GAP_PX),
            ..default()
        };
        let option = commands
            .spawn((
                ChildOf(list),
                BenchOption {
                    row: index,
                    pick: pick.clone(),
                },
                choice_card(node, row.default_pick() == Some(pick)),
            ))
            .observe(pick_bench_option)
            .id();
        spawn_pick_words(commands, option, theme, words);
    }
}

/// The pick's label, and under it a Ready a use row's bench-days (MOCK SayCard).
fn spawn_pick_words(commands: &mut Commands, option: Entity, theme: &UiTheme, words: &PickWords) {
    commands.spawn((
        ChildOf(option),
        widgets::styled_text(theme, &words.label, TextStyle::CardTitle),
    ));
    if let Some(meta) = &words.meta {
        commands.spawn((
            ChildOf(option),
            widgets::styled_text(theme, meta, TextStyle::Body),
        ));
    }
}

/// A raised card the player picks with a click; the chosen one wears the brass rim.
pub(super) fn choice_card(node: Node, chosen: bool) -> impl Bundle {
    (
        bevy::ui_widgets::Button,
        Interactive,
        Lift::card(),
        Skin::Card { chosen },
        node,
    )
}

/// The row under the Say card's scrolling text that holds Continue. `body` is that text and
/// `ledger` the column in it beside the Cantor's.
#[derive(Component)]
struct SayFooter {
    body: Entity,
    ledger: Entity,
}

/// Continue stands level with the Cantor's foot while the card's text fits, pulled up into room the
/// ledger column keeps for it. Once the text scrolls, that room would hide lines, so Continue stands
/// under all of it.
#[derive(Clone, Copy)]
enum ContinueSeat {
    BesideTheCantor,
    UnderTheText,
}

impl ContinueSeat {
    /// `None` while the text is past its view by no more than the pixel rounding may cost, so the
    /// two seats cannot take turns.
    fn for_text(body: &ComputedNode) -> Option<Self> {
        let past_the_view = body.content_size().y - body.size().y;
        if past_the_view > 1.0 {
            Some(Self::UnderTheText)
        } else if past_the_view <= 0.0 {
            Some(Self::BesideTheCantor)
        } else {
            None
        }
    }

    /// The footer's margin over the text. It never pulls the footer up by more than its own height:
    /// the layout counts an item of less than no height as none, and the card would end too low.
    fn footer_margin_top(self) -> Val {
        match self {
            Self::BesideTheCantor => px(-ACTION_HEIGHT_PX),
            Self::UnderTheText => px(ACTION_HEIGHT_PX),
        }
    }

    /// The room the ledger column keeps at its foot for Continue and the gap over it.
    fn ledger_reserve(self) -> Val {
        match self {
            Self::BesideTheCantor => px(2.0 * ACTION_HEIGHT_PX),
            Self::UnderTheText => px(0),
        }
    }
}

/// The heading, the verdict, the held Say and the ledger beside the Cantor scroll. Continue does not.
fn spawn_say_card(
    commands: &mut Commands,
    theme: &UiTheme,
    text: &HomeText,
    words: &SayCardText,
    covenant: &CovenantView,
) -> Entity {
    let width = SAY_ROWS_WIDTH_PX + COLUMN_GAP_PX + CANTOR_WIDTH_PX + 2.0 * DIALOG_INSET_PX;
    let card = spawn_modal_card(commands, width, FirstLine::heading(28., 34.), SayCard);
    // Between the text and Continue stands the footer's margin alone.
    commands
        .entity(card)
        .entry::<Node>()
        .and_modify(|mut node| node.row_gap = px(0));
    let body = card_body(commands, card, CARD_GAP_PX);
    let heading = commands
        .spawn((
            ChildOf(body),
            Node {
                flex_direction: FlexDirection::Column,
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    commands.spawn((
        ChildOf(heading),
        widgets::label(
            theme,
            &words.title,
            28.0,
            UiFont::Heading,
            UiTheme::PRIMARY_TEXT,
        ),
        LineHeight::Px(34.0),
    ));
    wrapped(commands.spawn((
        ChildOf(heading),
        widgets::label(
            theme,
            &words.subtitle,
            widgets::SMALL_TEXT_PX,
            UiFont::Body,
            UiTheme::SECONDARY_TEXT,
        ),
        LineHeight::Px(18.0),
    )));

    // say_card supplies the result, player and rival standings, then the holder and use.
    let [result, player, rival, held, rows @ ..] = words.rows.as_slice() else {
        unreachable!("the Say always includes its verdict");
    };
    let verdict = commands
        .spawn((
            ChildOf(body),
            Node {
                column_gap: px(CARD_GAP_PX),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    for (entry, style) in [
        (result, SayFact::Result),
        (player, SayFact::Standing(UiTheme::PRIMARY_TEXT)),
        (rival, SayFact::Standing(UiTheme::SECONDARY_TEXT)),
    ] {
        spawn_say_fact(commands, verdict, theme, entry, style);
    }
    spawn_say_fact(commands, body, theme, held, SayFact::Use(covenant.area));

    let columns = commands
        .spawn((
            ChildOf(body),
            Node {
                column_gap: px(COLUMN_GAP_PX),
                align_items: AlignItems::End,
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    let ledger = commands
        .spawn((
            ChildOf(columns),
            Node {
                padding: UiRect::bottom(ContinueSeat::UnderTheText.ledger_reserve()),
                ..ledger_column()
            },
            Pickable::IGNORE,
        ))
        .id();
    let table = spawn_say_rows(commands, ledger, theme, text, rows, covenant);
    wrapped(commands.spawn((
        ChildOf(table),
        widgets::label(
            theme,
            &words.note,
            12.0,
            UiFont::Body,
            UiTheme::SECONDARY_TEXT,
        ),
    )));

    let aside = commands
        .spawn((ChildOf(columns), cantor_column(), Pickable::IGNORE))
        .id();
    spawn_cantor_box(commands, aside, theme, text, &words.cantor);
    spawn_say_footer(commands, card, theme, text, SayFooter { body, ledger })
}

/// The column of the Say card that takes what the Cantor's leaves.
fn ledger_column() -> Node {
    Node {
        flex_grow: 1.,
        flex_basis: Val::ZERO,
        ..widgets::action_column()
    }
}

/// The Cantor's column of the Say card.
fn cantor_column() -> Node {
    Node {
        width: px(CANTOR_WIDTH_PX),
        max_width: percent(32),
        flex_shrink: 0.0,
        flex_direction: FlexDirection::Column,
        row_gap: px(CARD_GAP_PX),
        ..default()
    }
}

/// Continue, outside the scrolling text, in a column as wide as the ledger's: an empty Cantor's
/// column stands beside it. Returns the button.
fn spawn_say_footer(
    commands: &mut Commands,
    card: Entity,
    theme: &UiTheme,
    text: &HomeText,
    footer: SayFooter,
) -> Entity {
    let row = commands
        .spawn((
            ChildOf(card),
            footer,
            Node {
                column_gap: px(COLUMN_GAP_PX),
                margin: UiRect::top(ContinueSeat::UnderTheText.footer_margin_top()),
                flex_shrink: 0.,
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    let slot = commands
        .spawn((ChildOf(row), ledger_column(), Pickable::IGNORE))
        .id();
    commands.spawn((ChildOf(row), cantor_column(), Pickable::IGNORE));
    commands
        .spawn((
            ChildOf(slot),
            widgets::button(theme, text.line("say_card.continue"), ContinueButton),
            DefaultButton,
        ))
        .observe(continue_after_the_say)
        .id()
}

enum SayFact {
    Result,
    Standing(Color),
    Use(Area),
}

fn spawn_say_fact(
    commands: &mut Commands,
    parent: Entity,
    theme: &UiTheme,
    (label, value): &(String, String),
    style: SayFact,
) {
    let (font, size, ink, border) = match style {
        SayFact::Result => (UiFont::Heading, 34.0, UiTheme::ACCENT, UiRect::all(px(1))),
        SayFact::Standing(ink) => (UiFont::Mono, 30.0, ink, UiRect::default()),
        SayFact::Use(area) => (
            UiFont::BodyMedium,
            16.0,
            area_ink(area),
            UiRect::left(px(4)),
        ),
    };
    let tile = commands
        .spawn((
            ChildOf(parent),
            Node {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                flex_basis: if matches!(style, SayFact::Use(_)) {
                    Val::Auto
                } else {
                    Val::ZERO
                },
                padding: UiRect::axes(px(14), px(10)),
                row_gap: px(2),
                border,
                border_radius: BorderRadius::all(px(6)),
                ..default()
            },
            BorderColor::all(ink),
            BackgroundColor(UiTheme::PANEL_BG),
            Pickable::IGNORE,
        ))
        .id();
    commands.spawn((
        ChildOf(tile),
        widgets::label(theme, label, 12.0, UiFont::Body, UiTheme::SECONDARY_TEXT),
    ));
    wrapped(commands.spawn((ChildOf(tile), widgets::label(theme, value, size, font, ink))));
}

/// Ruled ledger rows keep the labels aligned when longer values wrap.
fn spawn_say_rows(
    commands: &mut Commands,
    body: Entity,
    theme: &UiTheme,
    text: &HomeText,
    rows: &[(String, String)],
    covenant: &CovenantView,
) -> Entity {
    let table = commands
        .spawn((
            ChildOf(body),
            Node {
                flex_direction: FlexDirection::Column,
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    for (label, value) in rows {
        let row = commands
            .spawn((
                ChildOf(table),
                Node {
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(CARD_GAP_PX),
                    padding: UiRect::vertical(Val::Px(SAY_ROW_PAD_PX)),
                    border: UiRect::top(Val::Px(1.0)),
                    ..default()
                },
                BorderColor::all(UiTheme::PANEL_BORDER),
                Pickable::IGNORE,
            ))
            .id();
        let mut label_cell = commands.spawn((
            ChildOf(row),
            widgets::label(
                theme,
                label,
                widgets::SMALL_TEXT_PX,
                UiFont::Body,
                UiTheme::SECONDARY_TEXT,
            ),
        ));
        label_cell.insert(LineHeight::Px(18.0));
        label_cell.insert(Node {
            width: Val::Px(SAY_LABEL_WIDTH_PX),
            flex_shrink: 0.0,
            ..default()
        });
        wrapped(label_cell);
        let lamp = label == text.line("say_card.lamp");
        let value = if lamp {
            spawn_say_lamp(commands, row, covenant);
            // At the Say the lamp is newly lit. Its capacity stays fixed even under Shorten.
            text.line("say_card.lamp_lit")
                .replace("{area}", area_name(covenant.area, text))
                .replace("{left}", &covenant.rings_left.to_string())
                .replace("{days}", &covenant.segments.to_string())
        } else {
            value.clone()
        };
        let font = if lamp || label == text.line("say_card.tally_wall") {
            UiFont::Mono
        } else {
            UiFont::Body
        };
        wrapped(commands.spawn((
            ChildOf(row),
            widgets::label(
                theme,
                value,
                widgets::SMALL_TEXT_PX,
                font,
                UiTheme::PRIMARY_TEXT,
            ),
            LineHeight::Px(18.0),
        )));
    }
    table
}

/// Shorten lights half the rings without changing the lamp's capacity.
fn spawn_say_lamp(commands: &mut Commands, row: Entity, covenant: &CovenantView) {
    let bar = commands
        .spawn((
            SayLamp,
            ChildOf(row),
            Node {
                flex_grow: 1.0,
                flex_basis: Val::ZERO,
                height: px(12),
                column_gap: px(2),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    for ring in 0..covenant.segments {
        let ink = if ring < covenant.rings_left {
            area_ink(covenant.area)
        } else {
            UiTheme::PANEL_BORDER
        };
        commands.spawn((
            ChildOf(bar),
            Node {
                flex_grow: 1.0,
                ..default()
            },
            BackgroundColor(ink),
            Pickable::IGNORE,
        ));
    }
}

/// The Cantor reads the Say (V2 L1551).
fn spawn_cantor_box(
    commands: &mut Commands,
    body: Entity,
    theme: &UiTheme,
    text: &HomeText,
    cantor: &str,
) {
    let mut node = Node {
        flex_direction: FlexDirection::Column,
        row_gap: px(10),
        padding: CANTOR_PAD,
        ..default()
    };
    let surface = Elevation::Panel.components(&mut node);
    let cantor_box = commands
        .spawn((ChildOf(body), node, surface, Pickable::IGNORE))
        .id();
    commands.spawn((
        ChildOf(cantor_box),
        widgets::label(
            theme,
            text.line("say_card.cantor_name"),
            CANTOR_NAME_PX,
            UiFont::Heading,
            UiTheme::PRIMARY_TEXT,
        ),
    ));
    wrapped(commands.spawn((
        ChildOf(cantor_box),
        LineHeight::Px(21.0),
        widgets::label(
            theme,
            cantor,
            widgets::TEXT_PX,
            UiFont::Body,
            UiTheme::PRIMARY_TEXT,
        ),
    )));
}

fn gate_open(sim: &HomeSim) -> bool {
    sim.ledger().prompts.contains(&Prompt::AwaitResult)
}

/// The card opens on a loaded gate save while the gate still waits, until the player has chosen to
/// go to the Cradle.
fn open_the_gate_card(
    mut commands: Commands,
    cards: Query<(), With<WeighingNotFinishedCard>>,
    at_the_gate: Res<LoadedAtTheGate>,
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    theme: Res<UiTheme>,
) {
    if !cards.is_empty() || !at_the_gate.0 || !gate_open(&game.sim) {
        return;
    }
    spawn_gate_card(&mut commands, &theme, &look.text);
}

fn close_the_gate_card_once_the_result_is_in(
    mut commands: Commands,
    game: Res<HomeGame>,
    cards: Query<Entity, With<WeighingNotFinishedCard>>,
    mut at_the_gate: ResMut<LoadedAtTheGate>,
) {
    if gate_open(&game.sim) {
        return;
    }
    if at_the_gate.0 {
        at_the_gate.0 = false;
    }
    for card in &cards {
        commands.entity(card).despawn();
    }
}

/// "Go to the Cradle" counts a new start of the Weighing; a paused Home applies it at once.
fn go_to_the_cradle(
    _activate: On<Activate>,
    mut commands: Commands,
    cards: Query<Entity, With<WeighingNotFinishedCard>>,
    mut game: ResMut<HomeGame>,
    mut at_the_gate: ResMut<LoadedAtTheGate>,
) {
    game.outbox.push(HomeAction::StartWeighing);
    at_the_gate.0 = false;
    for card in &cards {
        commands.entity(card).despawn();
    }
}

fn spawn_gate_card(commands: &mut Commands, theme: &UiTheme, text: &HomeText) {
    let card = spawn_modal_card(
        commands,
        GATE_CARD_WIDTH_PX,
        FirstLine::label_heading(TITLE_PX),
        WeighingNotFinishedCard,
    );
    commands.spawn((
        ChildOf(card),
        widgets::label(
            theme,
            text.line("weighing_not_finished.title"),
            TITLE_PX,
            UiFont::Heading,
            UiTheme::PRIMARY_TEXT,
        ),
    ));
    let actions = action_section(commands, card);
    commands
        .spawn((
            ChildOf(actions),
            widgets::button(
                theme,
                text.line("weighing_not_finished.button"),
                GoToTheCradleButton,
            ),
            DefaultButton,
        ))
        .observe(go_to_the_cradle);
}

fn call_open(sim: &HomeSim) -> bool {
    sim.ledger().prompts.contains(&Prompt::Call)
}

/// The Call waits for the player: it is open, and no `GoToWeighing` is in the outbox yet.
fn call_waiting(game: &HomeGame) -> bool {
    call_open(&game.sim) && !game.outbox.contains(&HomeAction::GoToWeighing)
}

/// Answers the Call: pushes `GoToWeighing` once while the Call waits, and nothing after, so a
/// second press, a held Enter or a click during the run to the gate gives no second command. The
/// banner's button, Enter on it and a click on the Cradle all come here.
pub(super) fn go_to_the_weighing(game: &mut HomeGame) {
    if call_waiting(game) {
        game.outbox.push(HomeAction::GoToWeighing);
    }
}

/// Nadia's box and the Call banner, the two views of a waiting Call.
type CallViews<'w, 's, D> = Query<'w, 's, D, Or<(With<StoryBox>, With<CallBanner>)>>;

/// The Home scene's 3D camera, which projects the Cradle door for the banner.
type HomeCameras<'w, 's> =
    Query<'w, 's, (&'static Camera, &'static GlobalTransform), (With<Camera3d>, With<HomeScene>)>;

/// Nadia's box opens while the Call waits, after a load too, unless the banner already shows or a
/// Trial asks first: the journey to the Weighing would end its choice.
fn open_nadias_box(
    mut commands: Commands,
    views: CallViews<()>,
    game: Res<HomeGame>,
    put_aside: Option<Res<TrialPutAside>>,
    look: Res<HomeLook>,
    theme: Res<UiTheme>,
) {
    let trial_first = trial_on_screen(&game, put_aside.as_deref()).is_some();
    if views.is_empty() && call_waiting(&game) && !trial_first {
        spawn_nadias_box(&mut commands, &theme, &look.text);
    }
}

/// Neither Nadia's box nor the banner shows once the Call is answered (or was never open), nor
/// while a Trial's card is on screen.
fn close_the_call_views_while_they_may_not_ask(
    mut commands: Commands,
    game: Res<HomeGame>,
    put_aside: Option<Res<TrialPutAside>>,
    views: CallViews<Entity>,
) {
    let trial_first = trial_on_screen(&game, put_aside.as_deref()).is_some();
    if call_open(&game.sim) && !trial_first {
        return;
    }
    for view in &views {
        commands.entity(view).despawn();
    }
}

fn spawn_nadias_box(commands: &mut Commands, theme: &UiTheme, text: &HomeText) {
    let card = spawn_modal_card(
        commands,
        STORY_BOX_WIDTH_PX,
        FirstLine::label_body(widgets::TEXT_PX),
        StoryBox,
    );
    wrapped(commands.spawn((
        ChildOf(card),
        widgets::label(
            theme,
            text.line("nadia"),
            widgets::TEXT_PX,
            UiFont::Body,
            UiTheme::PRIMARY_TEXT,
        ),
    )));
    let actions = action_section(commands, card);
    commands
        .spawn((
            ChildOf(actions),
            widgets::button(theme, text.line("story_box.continue"), StoryContinueButton),
            DefaultButton,
        ))
        .observe(continue_to_the_call_banner);
}

/// Continue closes Nadia's box and shows the call banner.
fn continue_to_the_call_banner(
    _activate: On<Activate>,
    mut commands: Commands,
    boxes: Query<Entity, With<StoryBox>>,
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    theme: Res<UiTheme>,
) {
    for story in &boxes {
        commands.entity(story).despawn();
    }
    let weighing = game
        .sim
        .ledger()
        .weighing
        .as_ref()
        .expect("the Call opens only on the day of a Weighing");
    let lines = sealing_lines(weighing, game.sim.data(), &look.text);
    spawn_call_banner(&mut commands, &theme, &look.text, &lines);
}

/// The banner starts centred like any card; `hang_the_call_banner_at_the_door` moves it under the
/// door once the camera can project it.
fn spawn_call_banner(commands: &mut Commands, theme: &UiTheme, text: &HomeText, lines: &[String]) {
    let card = spawn_modal_card(
        commands,
        CALL_BANNER_WIDTH_PX,
        FirstLine::label_body(widgets::TEXT_PX),
        CallBanner,
    );
    let body = card_body(commands, card, CARD_GAP_PX);
    for line in lines {
        wrapped(commands.spawn((
            ChildOf(body),
            widgets::label(
                theme,
                line,
                widgets::TEXT_PX,
                UiFont::Body,
                UiTheme::PRIMARY_TEXT,
            ),
        )));
    }
    wrapped(commands.spawn((
        ChildOf(body),
        widgets::label(
            theme,
            text.line("call_hint"),
            widgets::SMALL_TEXT_PX,
            UiFont::Body,
            UiTheme::SECONDARY_TEXT,
        ),
    )));
    let actions = action_section(commands, card);
    commands
        .spawn((
            ChildOf(actions),
            widgets::button(theme, text.line("call_button"), GoToWeighingButton),
            DefaultButton,
        ))
        .observe(press_go_to_the_cradle);
}

fn press_go_to_the_cradle(_activate: On<Activate>, mut game: ResMut<HomeGame>) {
    go_to_the_weighing(&mut game);
}

/// The banner hangs under the Cradle door's point on the screen, clamped to the window (HA 3.26).
/// Until the camera can project the door it stays where it is.
fn hang_the_call_banner_at_the_door(
    cameras: HomeCameras,
    look: Res<HomeLook>,
    scale: Option<Res<UiScale>>,
    mut banners: Query<(&ComputedNode, &mut Node, &mut UiTransform), With<CallBanner>>,
) {
    let Ok((camera, eye)) = cameras.single() else {
        return;
    };
    let door = call_banner_door(&look.table);
    let (Some(viewport), Ok(point)) = (
        camera.logical_viewport_rect(),
        camera.world_to_viewport(eye, door),
    ) else {
        return;
    };
    let scale = scale.as_deref().map_or(1.0, |scale| scale.0);
    let door = (point - viewport.min) / scale;
    let view = viewport.size() / scale;
    for (measured, mut node, mut transform) in &mut banners {
        let size = measured.size() * measured.inverse_scale_factor();
        let at = banner_top_left(door, size, view);
        let (left, top) = (Val::Px(at.x), Val::Px(at.y));
        if node.left != left || node.top != top {
            node.left = left;
            node.top = top;
        }
        transform.set_if_neq(UiTransform::IDENTITY);
    }
}

fn call_banner_door(table: &TableLayout) -> Vec3 {
    let door = table.cradle.door;
    map_point(door, table.ground_height_m(door.map(|m| m as f32)))
}

/// The top left corner of a banner of `size` centred under `door`, kept inside `view`.
fn banner_top_left(door: Vec2, size: Vec2, view: Vec2) -> Vec2 {
    let wanted = Vec2::new(door.x - size.x * 0.5, door.y + CALL_BANNER_BELOW_DOOR_PX);
    wanted.clamp(Vec2::ZERO, (view - size).max(Vec2::ZERO))
}

fn tender_prompt_open(sim: &HomeSim) -> bool {
    sim.ledger().prompts.contains(&Prompt::Tender)
}

// Image registration adds AssetEvent<Image>. Headless Home only installs image storage.
type TenderImages<'w> = (Res<'w, AssetServer>, Res<'w, Messages<AssetEvent<Image>>>);

/// The card opens when the Tender prompt opens or a click asks for it, while the prompt is open. The
/// click shows it in full.
fn open_tender_card(
    mut commands: Commands,
    mut requests: MessageReader<OpenTenderCard>,
    mut events: MessageReader<HomeEventMsg>,
    cards: Query<(), With<TenderCard>>,
    game: Res<HomeGame>,
    (look, theme): (Res<HomeLook>, Res<UiTheme>),
    images: Option<TenderImages>,
) {
    let asked = requests.read().count() > 0;
    let prompted = events
        .read()
        .filter(|message| matches!(message.event, HomeEvent::PromptOpened(Prompt::Tender)))
        .count()
        > 0;
    if !(asked || prompted) || !tender_prompt_open(&game.sim) {
        return;
    }
    if asked {
        commands.trigger(OpenInFull(TENDER_WINDOW));
    }
    if !cards.is_empty() {
        return;
    }
    let options = tender_options(&game.sim);
    // The prompt is open only from the proof at dusk to the next dawn's Keepers' filing.
    let proved_on = game.sim.ledger().day;
    let words = tender_card_text(
        &options,
        proved_on,
        game.sim.income_per_day(),
        game.sim.data(),
        &look.text,
    );
    let areas: Vec<Area> = options.iter().map(|option| option.area).collect();
    let data = game.sim.data();
    let discovery = options
        .first()
        .and_then(|option| data.use_row(&option.use_id))
        .and_then(|row| data.entry(&row.discovery));
    spawn_tender_card(
        &mut commands,
        &theme,
        &look.text,
        &words,
        &areas,
        discovery,
        images.map(|(assets, _)| assets.into_inner()),
    );
}

fn tender_options(sim: &HomeSim) -> Vec<TenderOption> {
    tender::options(&home_state(sim), sim.data())
}

fn home_state(sim: &HomeSim) -> HomeState {
    HomeState {
        tick: sim.tick(),
        ledger: sim.ledger().clone(),
    }
}

/// A filing by the Keepers or a script closes the card with the prompt.
fn close_card_when_the_prompt_closes(
    mut commands: Commands,
    game: Res<HomeGame>,
    cards: Query<Entity, With<TenderCard>>,
) {
    if !tender_prompt_open(&game.sim) {
        despawn_cards(&mut commands, &cards);
    }
}

fn despawn_cards(commands: &mut Commands, cards: &Query<Entity, With<TenderCard>>) {
    for card in cards {
        commands.entity(card).despawn();
    }
}

fn pick_seal(
    activate: On<Activate>,
    seals: Query<&SealColumn>,
    parents: Query<&ChildOf>,
    mut cards: Query<&mut PickedSeal>,
) {
    let Ok(seal) = seals.get(activate.entity) else {
        return;
    };
    let Some(card) = parents
        .iter_ancestors(activate.entity)
        .find(|&ancestor| cards.contains(ancestor))
    else {
        return;
    };
    if let Ok(mut picked) = cards.get_mut(card) {
        picked.set_if_neq(PickedSeal(Some(seal.0)));
    }
}

/// Confirm files the picked seal and closes the card; with no seal picked it does nothing.
fn confirm_seal(
    _activate: On<Activate>,
    mut commands: Commands,
    cards: Query<(Entity, &PickedSeal), With<TenderCard>>,
    mut game: ResMut<HomeGame>,
) {
    send_the_picked_seal(&mut commands, &cards, &mut game, |area| {
        HomeAction::FileTender { area }
    });
}

/// Sends the `order` for the seal picked on a card of seals and closes it; with none picked it
/// does nothing.
fn send_the_picked_seal<C: Component>(
    commands: &mut Commands,
    cards: &Query<(Entity, &PickedSeal), With<C>>,
    game: &mut HomeGame,
    order: impl Fn(Area) -> HomeAction,
) {
    for (card, picked) in cards {
        if let Some(area) = picked.0 {
            game.outbox.push(order(area));
            commands.entity(card).despawn();
        }
    }
}

fn close_card(
    _activate: On<Activate>,
    mut commands: Commands,
    cards: Query<Entity, With<TenderCard>>,
) {
    despawn_cards(&mut commands, &cards);
}

/// The picked seal's column wears the brass rim and its "Selected" badge.
fn show_the_picked_seal(
    cards: Query<&PickedSeal, Changed<PickedSeal>>,
    mut seals: Query<(&SealColumn, &mut Skin)>,
    mut badges: Query<(&SelectedBadge, &mut Visibility)>,
) {
    let Ok(card) = cards.single() else {
        return;
    };
    for (seal, mut skin) in &mut seals {
        skin.set_if_neq(Skin::Card {
            chosen: card.0 == Some(seal.0),
        });
    }
    for (badge, mut visibility) in &mut badges {
        visibility.set_if_neq(shown_if(card.0 == Some(badge.0)));
    }
}

/// Confirm names the picked seal, and stays disabled until one is picked.
fn name_the_picked_seal_on_confirm(
    mut commands: Commands,
    look: Res<HomeLook>,
    cards: Query<&PickedSeal, Changed<PickedSeal>>,
    confirms: Query<Entity, With<ConfirmButton>>,
    children: Query<&Children>,
    mut texts: Query<&mut Text>,
) {
    let Ok(card) = cards.single() else {
        return;
    };
    let words = confirm_words(card.0, &look.text);
    for confirm in &confirms {
        match card.0 {
            Some(_) => commands.entity(confirm).remove::<InteractionDisabled>(),
            None => commands.entity(confirm).insert(InteractionDisabled),
        };
        relabel(confirm, &words, &children, &mut texts);
    }
}

fn confirm_words(picked: Option<Area>, text: &HomeText) -> String {
    match picked {
        Some(area) => confirm_label(area, text),
        None => text.line("tender_card.confirm_unpicked").to_owned(),
    }
}

fn shown_if(shown: bool) -> Visibility {
    if shown {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    }
}

/// The centred frame leaves the clock row clear at either end.
pub(super) fn tender_limit(height: f32) -> Val {
    px((height - 2. * BELOW_TOP_ROW_PX).max(0.))
}

fn fit_tender(
    mut cards: Query<(&bevy::ui::ComputedUiRenderTargetInfo, &mut Node), With<TenderCard>>,
) {
    for (target, mut card) in &mut cards {
        let cap = tender_limit(target.logical_size().y);
        if card.max_height != cap {
            card.max_height = cap;
        }
    }
}

fn spawn_tender_card(
    commands: &mut Commands,
    theme: &UiTheme,
    text: &HomeText,
    words: &TenderCardText,
    areas: &[Area],
    discovery: Option<&TreeEntry>,
    assets: Option<&AssetServer>,
) {
    let card = spawn_raised_card(
        commands,
        CARD_WIDTH_PX,
        FirstLine::label_body(13.),
        (
            TenderCard,
            PickedSeal::default(),
            ClosesOnEscape,
            TENDER_WINDOW,
            HeaderIsFull,
            HoldsTheClock,
        ),
        CardSurface::Dialog,
        Val::Auto,
    );
    commands.entity(card).observe(despawn_on_escape);
    spawn_title_accent(commands, card);
    commands.spawn((
        ChildOf(card),
        WindowHeader,
        title_row(),
        children![card_title(theme, &words.title)],
    ));
    let body = card_body(commands, card, ACTION_GAP_PX);
    spawn_tender_heading(commands, body, theme, text, words, discovery, assets);
    wrapped(commands.spawn((
        ChildOf(body),
        widgets::label(
            theme,
            &words.prompt,
            15.,
            UiFont::Body,
            UiTheme::PRIMARY_TEXT,
        ),
    )));
    spawn_seals(commands, body, theme, text, &words.columns, areas);
    let [keepers, rival] = &words.footer;
    spawn_notices(
        commands,
        body,
        theme,
        &[
            (keepers.as_str(), UiTheme::SECONDARY_TEXT),
            (rival.as_str(), UiTheme::WAR),
        ],
    );
    let footer = spawn_seal_actions(commands, card);
    spawn_tender_buttons(commands, footer, theme, text);
}

/// The short brass rule over a card's title.
pub(super) fn spawn_title_accent(commands: &mut Commands, card: Entity) {
    commands.spawn((
        ChildOf(card),
        Node {
            position_type: PositionType::Absolute,
            top: px(-1),
            left: px(-1),
            width: px(62),
            height: px(3),
            ..default()
        },
        BackgroundColor(UiTheme::ACCENT),
        Pickable::IGNORE,
    ));
}

pub(super) fn title_row() -> Node {
    Node {
        flex_shrink: 0.,
        align_items: AlignItems::Start,
        ..default()
    }
}

pub(super) fn card_title(theme: &UiTheme, title: &str) -> impl Bundle {
    widgets::wrapped_label(
        theme,
        title.to_uppercase(),
        13.,
        UiFont::BodyMedium,
        UiTheme::SECONDARY_TEXT,
    )
}

/// The row under a card of seals that holds its buttons.
fn spawn_seal_actions(commands: &mut Commands, card: Entity) -> Entity {
    commands
        .spawn((
            ChildOf(card),
            Node {
                justify_content: JustifyContent::End,
                margin: UiRect::top(px(ACTION_HEIGHT_PX - CARD_GAP_PX)),
                ..widgets::action_row()
            },
            Pickable::IGNORE,
        ))
        .id()
}

/// The card shows while a quiet finding waits for its area and no event asks, after a load too;
/// not once the pick has been sent, so it does not open again before the command applies.
fn open_quiet_say_card(
    mut commands: Commands,
    cards: Query<(), With<QuietSayCard>>,
    game: Res<HomeGame>,
    (look, theme): (Res<HomeLook>, Res<UiTheme>),
    images: Option<TenderImages>,
) {
    let sent = game
        .outbox
        .iter()
        .any(|action| matches!(action, HomeAction::NameQuietArea { .. }));
    if !cards.is_empty() || sent || !quiet_say_may_ask(&game.sim) {
        return;
    }
    let data = game.sim.data();
    let options = quiet_options(&home_state(&game.sim), data);
    let words = quiet_say_card_after_the_trial(
        &options,
        game.sim.income_per_day(),
        game.sim.ledger(),
        data,
        &look.text,
    );
    let areas: Vec<Area> = options.iter().map(|option| option.area).collect();
    spawn_quiet_say_card(
        &mut commands,
        &theme,
        &look.text,
        &words,
        &areas,
        images.map(|(assets, _)| assets.into_inner()),
    );
}

fn quiet_say_open(sim: &HomeSim) -> bool {
    sim.ledger()
        .prompts
        .iter()
        .any(|prompt| matches!(prompt, Prompt::QuietSay { .. }))
}

/// One question at a time: an event's card is answered first.
fn quiet_say_may_ask(sim: &HomeSim) -> bool {
    let event_asks = sim
        .ledger()
        .prompts
        .iter()
        .any(|prompt| matches!(prompt, Prompt::Event { .. }));
    quiet_say_open(sim) && !event_asks
}

fn close_the_quiet_say_card_once_it_may_not_ask(
    mut commands: Commands,
    game: Res<HomeGame>,
    cards: Query<Entity, With<QuietSayCard>>,
) {
    if !quiet_say_may_ask(&game.sim) {
        for card in &cards {
            commands.entity(card).despawn();
        }
    }
}

/// A modal of the Tender card's look: the finding and the question, its seals, what every faction
/// receives and Confirm.
fn spawn_quiet_say_card(
    commands: &mut Commands,
    theme: &UiTheme,
    text: &HomeText,
    words: &QuietSayCardText,
    areas: &[Area],
    assets: Option<&AssetServer>,
) {
    let card = spawn_raised_card(
        commands,
        CARD_WIDTH_PX,
        FirstLine::label_body(13.),
        (QuietSayCard, PickedSeal::default()),
        CardSurface::Dialog,
        percent(96),
    );
    commands.entity(card).insert(GlobalZIndex(MODAL_LAYER));
    spawn_title_accent(commands, card);
    commands.spawn((
        ChildOf(card),
        title_row(),
        children![card_title(theme, &words.title)],
    ));
    let body = card_body(commands, card, ACTION_GAP_PX);
    spawn_finding_name(commands, body, theme, &words.name, assets);
    wrapped(commands.spawn((
        ChildOf(body),
        widgets::label(
            theme,
            &words.prompt,
            15.,
            UiFont::Body,
            UiTheme::PRIMARY_TEXT,
        ),
    )));
    spawn_seals(commands, body, theme, text, &words.columns, areas);
    spawn_notices(
        commands,
        body,
        theme,
        &[(words.gain.as_str(), UiTheme::SECONDARY_TEXT)],
    );
    let footer = spawn_seal_actions(commands, card);
    spawn_confirm(commands, footer, theme, text).observe(confirm_quiet_area);
}

/// Confirm names the picked area and closes the card; with none picked it does nothing.
fn confirm_quiet_area(
    _activate: On<Activate>,
    mut commands: Commands,
    cards: Query<(Entity, &PickedSeal), With<QuietSayCard>>,
    mut game: ResMut<HomeGame>,
) {
    send_the_picked_seal(&mut commands, &cards, &mut game, |area| {
        HomeAction::NameQuietArea { area }
    });
}

/// Left and right move the pick along the quiet Say's seals, which have no other key.
fn move_the_quiet_pick_with_the_arrows(
    keys: Res<ButtonInput<KeyCode>>,
    mut cards: Query<(Entity, &mut PickedSeal), With<QuietSayCard>>,
    children: Query<&Children>,
    seals: Query<&SealColumn>,
) {
    let step = if keys.just_pressed(KeyCode::ArrowLeft) {
        -1
    } else if keys.just_pressed(KeyCode::ArrowRight) {
        1
    } else {
        return;
    };
    for (card, mut picked) in &mut cards {
        let areas: Vec<Area> = children
            .iter_descendants(card)
            .filter_map(|entity| seals.get(entity).ok())
            .map(|seal| seal.0)
            .collect();
        let next = stepped_pick(&areas, picked.0, step);
        picked.set_if_neq(PickedSeal(next));
    }
}

/// The area one `step` on from `picked`, round the row; with none picked, the row's first area on
/// a step right and its last on a step left.
fn stepped_pick(areas: &[Area], picked: Option<Area>, step: isize) -> Option<Area> {
    let count = isize::try_from(areas.len())
        .ok()
        .filter(|&count| count > 0)?;
    let from = picked
        .and_then(|picked| areas.iter().position(|&area| area == picked))
        .and_then(|at| isize::try_from(at).ok())
        .unwrap_or(if step > 0 { -1 } else { count });
    let at = usize::try_from((from + step).rem_euclid(count)).ok()?;
    areas.get(at).copied()
}

fn spawn_tender_heading(
    commands: &mut Commands,
    card: Entity,
    theme: &UiTheme,
    text: &HomeText,
    words: &TenderCardText,
    discovery: Option<&TreeEntry>,
    assets: Option<&AssetServer>,
) {
    let [name, proved, finder] = &words.header;
    let header = commands
        .spawn((
            ChildOf(card),
            Node {
                justify_content: JustifyContent::SpaceBetween,
                flex_wrap: FlexWrap::Wrap,
                flex_shrink: 0.,
                column_gap: px(CARD_GAP_PX),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    let title = commands
        .spawn((
            ChildOf(header),
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(4),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    spawn_finding_name(commands, title, theme, name, assets);
    let details = commands
        .spawn((
            ChildOf(header),
            Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::End,
                row_gap: px(4),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    commands.spawn((
        ChildOf(details),
        widgets::label(theme, proved, 13.0, UiFont::Mono, UiTheme::PRIMARY_TEXT),
    ));
    commands.spawn((
        ChildOf(details),
        widgets::label(theme, finder, 13.0, UiFont::Body, UiTheme::SECONDARY_TEXT),
    ));
    if let Some(entry) = discovery {
        wrapped(commands.spawn((
            ChildOf(title),
            widgets::label(
                theme,
                &entry.what,
                15.0,
                UiFont::Body,
                UiTheme::PRIMARY_TEXT,
            ),
        )));
        let field = format!("{}, tier {}", field_name(entry.field, text), entry.tier);
        commands.spawn((
            ChildOf(details),
            widgets::label(theme, field, 13.0, UiFont::Body, UiTheme::SECONDARY_TEXT),
        ));
    }
}

/// The finding's name, large, with its "Aetherfall fiction" pill.
fn spawn_finding_name(
    commands: &mut Commands,
    parent: Entity,
    theme: &UiTheme,
    name: &str,
    assets: Option<&AssetServer>,
) {
    let row = commands
        .spawn((
            ChildOf(parent),
            Node {
                align_items: AlignItems::Center,
                flex_wrap: FlexWrap::Wrap,
                flex_shrink: 0.,
                column_gap: px(CARD_GAP_PX),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    commands.spawn((
        ChildOf(row),
        widgets::label(theme, name, 34.0, UiFont::Heading, UiTheme::PRIMARY_TEXT),
    ));
    if let Some(assets) = assets {
        let pill = commands.spawn((ChildOf(row), widgets::row())).id();
        commands.spawn((
            ChildOf(pill),
            ResearchPill::AetherfallFiction.bundle(theme, assets),
        ));
    }
}

fn spawn_seals(
    commands: &mut Commands,
    card: Entity,
    theme: &UiTheme,
    text: &HomeText,
    columns: &[TenderColumn],
    areas: &[Area],
) {
    let seals = commands
        .spawn((
            ChildOf(card),
            Node {
                flex_shrink: 0.,
                column_gap: Val::Px(COLUMN_GAP_PX),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    for (column, &area) in columns.iter().zip(areas) {
        let seal = commands
            .spawn((
                ChildOf(seals),
                SealColumn(area),
                choice_card(
                    Node {
                        flex_grow: 1.0,
                        flex_basis: Val::ZERO,
                        min_height: Val::Px(COLUMN_HEIGHT_PX),
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(COLUMN_ROW_GAP_PX),
                        padding: UiRect::all(Val::Px(COLUMN_PAD_PX)),
                        ..default()
                    },
                    false,
                ),
            ))
            .observe(pick_seal)
            .id();
        spawn_seal_lines(commands, seal, theme, text, column, area);
    }
}

/// A seal's area, use, kind and first use, its measures, Aether and Mark, and what it adds at home.
fn spawn_seal_lines(
    commands: &mut Commands,
    seal: Entity,
    theme: &UiTheme,
    text: &HomeText,
    column: &TenderColumn,
    area: Area,
) {
    spawn_area_heading(commands, seal, theme, text, column, area);
    // An owned line, so the label does not borrow from the closure's argument.
    let line = |words: &str, px: f32, role: UiFont, colour: Color| {
        (
            ChildOf(seal),
            widgets::label(theme, words.to_owned(), px, role, colour),
        )
    };
    wrapped(commands.spawn(line(
        &column.use_name,
        USE_NAME_PX,
        UiFont::Heading,
        UiTheme::PRIMARY_TEXT,
    )));
    wrapped(commands.spawn(line(
        &column.object,
        widgets::SMALL_TEXT_PX,
        UiFont::Body,
        UiTheme::SECONDARY_TEXT,
    )));
    wrapped(commands.spawn((
        line(
            &column.text,
            widgets::TEXT_PX,
            UiFont::Body,
            UiTheme::PRIMARY_TEXT,
        ),
        Node {
            min_height: px(SEAL_DESCRIPTION_PX),
            ..default()
        },
    )));
    let facts = commands
        .spawn((
            ChildOf(seal),
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(3),
                border: UiRect::top(px(1)),
                padding: UiRect::top(px(8)),
                ..default()
            },
            BorderColor::all(UiTheme::PANEL_BORDER),
            Pickable::IGNORE,
        ))
        .id();
    for (label_key, value) in [
        ("tender_card.measures_label", &column.measures),
        ("tender_card.aether_label", &column.aether),
        ("tender_card.mark_label", &column.mark),
    ] {
        spawn_fact(commands, facts, theme, text.line(label_key), value);
    }
    if let Some(payment) = &column.payment {
        let label = text.line("quiet_say.payment_label");
        spawn_fact(commands, facts, theme, label, payment);
    }
    let at_home = format!(
        "{} {}",
        text.line("tender_card.at_home_label"),
        column.at_home
    );
    wrapped(commands.spawn((
        ChildOf(seal),
        widgets::label(
            theme,
            at_home,
            widgets::SMALL_TEXT_PX,
            UiFont::Body,
            UiTheme::SECONDARY_TEXT,
        ),
    )));
}

/// The area's swatch and word, and the "Selected" badge shown while it is picked.
fn spawn_area_heading(
    commands: &mut Commands,
    seal: Entity,
    theme: &UiTheme,
    text: &HomeText,
    column: &TenderColumn,
    area: Area,
) {
    let ink = area_ink(area);
    let heading = commands
        .spawn((
            ChildOf(seal),
            Node {
                flex_wrap: FlexWrap::Wrap,
                align_items: AlignItems::Center,
                column_gap: px(8),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    commands.spawn((
        ChildOf(heading),
        Node {
            width: Val::Px(SWATCH_PX),
            height: Val::Px(SWATCH_PX),
            ..default()
        },
        BackgroundColor(ink),
        Pickable::IGNORE,
    ));
    commands.spawn((
        ChildOf(heading),
        widgets::label(
            theme,
            &column.area,
            widgets::TEXT_PX,
            UiFont::BodyMedium,
            ink,
        ),
    ));
    // The selected state is raised brass with dark ink, as a selected button wears it.
    let mut badge = Node {
        margin: UiRect::left(Val::Auto),
        padding: UiRect::axes(px(8), px(2)),
        ..default()
    };
    let brass = ButtonLook::Brass.components(ButtonState::Rest, &mut badge);
    commands.spawn((
        ChildOf(heading),
        SelectedBadge(area),
        Visibility::Hidden,
        badge,
        brass,
        Pickable::IGNORE,
        children![widgets::label(
            theme,
            text.line("tender_card.selected"),
            widgets::SMALL_TEXT_PX,
            UiFont::BodyMedium,
            UiTheme::ON_ACCENT,
        )],
    ));
}

/// "Measures   Hearth +3, Guard -1": the label, then the value, which wraps.
fn spawn_fact(commands: &mut Commands, seal: Entity, theme: &UiTheme, label: &str, value: &str) {
    let fact = commands
        .spawn((
            ChildOf(seal),
            Node {
                justify_content: JustifyContent::SpaceBetween,
                column_gap: Val::Px(CARD_GAP_PX),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    commands.spawn((
        ChildOf(fact),
        widgets::label(
            theme,
            label,
            widgets::TEXT_PX,
            UiFont::Body,
            UiTheme::SECONDARY_TEXT,
        ),
    ));
    wrapped(commands.spawn((
        ChildOf(fact),
        widgets::label(
            theme,
            value,
            widgets::TEXT_PX,
            UiFont::Mono,
            UiTheme::PRIMARY_TEXT,
        ),
    )));
}

fn footer_layout(
    commands: &mut Commands,
    card: Entity,
    align_items: AlignItems,
    gap: f32,
) -> (Entity, Entity) {
    let row = commands
        .spawn((
            ChildOf(card),
            Node {
                column_gap: Val::Px(COLUMN_GAP_PX),
                align_items,
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    let column = commands
        .spawn((
            ChildOf(row),
            Node {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                flex_basis: Val::ZERO,
                row_gap: px(gap),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    (row, column)
}

/// Each line in a frame of its ink. Long notices scroll with the seals so the actions stay
/// reachable.
fn spawn_notices(commands: &mut Commands, card: Entity, theme: &UiTheme, lines: &[(&str, Color)]) {
    for &(line, ink) in lines {
        let notice = commands
            .spawn((
                ChildOf(card),
                Node {
                    flex_shrink: 0.,
                    border: UiRect::left(px(3)),
                    padding: UiRect::axes(px(12), px(5)),
                    ..default()
                },
                BorderColor::all(ink),
                BackgroundColor(UiTheme::PANEL_BG),
                Pickable::IGNORE,
            ))
            .id();
        wrapped(commands.spawn((
            ChildOf(notice),
            widgets::label(
                theme,
                line,
                widgets::TEXT_PX,
                UiFont::Body,
                UiTheme::PRIMARY_TEXT,
            ),
        )));
    }
}

/// A card's footer: its `lines` on the left. The caller puts the buttons on the right.
fn spawn_footer(
    commands: &mut Commands,
    card: Entity,
    theme: &UiTheme,
    lines: &[String],
) -> Entity {
    let (row, column) = footer_layout(commands, card, AlignItems::End, COLUMN_ROW_GAP_PX);
    for line in lines {
        commands.spawn((
            ChildOf(column),
            widgets::styled_text(theme, line, TextStyle::Note),
        ));
    }
    row
}

/// Confirm, a card of seals' default, disabled until a seal is picked.
fn spawn_confirm<'a>(
    commands: &'a mut Commands,
    footer: Entity,
    theme: &UiTheme,
    text: &HomeText,
) -> EntityCommands<'a> {
    commands.spawn((
        ChildOf(footer),
        widgets::button(
            theme,
            text.line("tender_card.confirm_unpicked"),
            ConfirmButton,
        ),
        DefaultButton,
        InteractionDisabled,
    ))
}

/// Close, and Confirm.
fn spawn_tender_buttons(commands: &mut Commands, footer: Entity, theme: &UiTheme, text: &HomeText) {
    commands
        .spawn((
            ChildOf(footer),
            widgets::button(theme, text.line("tender_card.close"), CloseButton),
        ))
        .observe(close_card);
    spawn_confirm(commands, footer, theme, text).observe(confirm_seal);
}

fn free_use_open(sim: &HomeSim) -> bool {
    sim.ledger().prompts.contains(&Prompt::FreeUse)
}

/// One row per free-use button, in the order the sim gives them.
fn free_use_rows(sim: &HomeSim, text: &HomeText) -> Vec<FreeUseRow> {
    let purse = sim.ledger().aether;
    sim.buttons()
        .iter()
        .map(|button| {
            let use_name = use_object_name(&button.use_id, sim.data());
            FreeUseRow {
                use_id: button.use_id.clone(),
                words: use_button_lines(button, use_name, purse, text),
            }
        })
        .collect()
}

/// The panel shows the buttons while the free use is open and not put aside, after a load too,
/// and is rebuilt when a build or the purse changes its rows. It steps back while the Bench panel
/// is open. At the close the close dialog carries the rows in its place.
fn show_the_free_use_panel(
    mut commands: Commands,
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    theme: Res<UiTheme>,
    later: Res<FreeUseLater>,
    bench_panels: Query<(), With<BenchPanelCard>>,
    shown: Query<(Entity, &FreeUseRows), With<FreeUsePanel>>,
) {
    let covered = close_open(&game.sim) || !bench_panels.is_empty();
    let wanted = (free_use_open(&game.sim) && !later.0 && !covered)
        .then(|| FreeUseRows(free_use_rows(&game.sim, &look.text)))
        .filter(|rows| !rows.0.is_empty());
    let shown = shown.iter().next();
    if shown.map(|(_, rows)| rows) == wanted.as_ref() {
        return;
    }
    match (shown, wanted) {
        (Some((panel, _)), Some(rows)) => {
            // New words are no new opening: the panel keeps its place among the windows.
            commands.entity(panel).despawn_children();
            write_free_use_panel(&mut commands, panel, &theme, &look.text, rows);
        }
        (Some((panel, _)), None) => commands.entity(panel).despawn(),
        (None, Some(rows)) => {
            let panel = spawn_free_use_panel(&mut commands);
            write_free_use_panel(&mut commands, panel, &theme, &look.text, rows);
        }
        (None, None) => {}
    }
}

/// A fly to the Covenant lamp, which the free-use alert's click and Tab make (M11, H10), shows
/// the panel again after "Later", in full.
fn show_the_free_use_panel_again(
    mut flies: MessageReader<LookAt>,
    look: Res<HomeLook>,
    game: Res<HomeGame>,
    mut later: ResMut<FreeUseLater>,
    mut commands: Commands,
) {
    let lamp = fly_to(&look.table, Place::CovenantLamp);
    let flown_to_the_lamp = flies.read().any(|fly| looks_at_the_same_spot(fly, &lamp));
    if flown_to_the_lamp && free_use_open(&game.sim) {
        later.0 = false;
        commands.trigger(OpenInFull(FREE_USE_WINDOW));
    }
}

fn looks_at_the_same_spot(a: &LookAt, b: &LookAt) -> bool {
    (a.x_m, a.y_m, a.distance_m) == (b.x_m, b.y_m, b.distance_m)
}

/// "Later" lasts only while the free use is open.
fn forget_later_once_the_free_use_closes(game: Res<HomeGame>, mut later: ResMut<FreeUseLater>) {
    if later.0 && !free_use_open(&game.sim) {
        later.0 = false;
    }
}

/// A button the purse can pay for sends its build once; a disabled one does nothing (V2 L1550).
fn build_the_use(
    activate: On<Activate>,
    buttons: Query<&FreeUseButton, Without<InteractionDisabled>>,
    mut game: ResMut<HomeGame>,
) {
    let Ok(button) = buttons.get(activate.entity) else {
        return;
    };
    let build = HomeAction::BuildUse {
        use_id: button.0.clone(),
    };
    if !game.outbox.contains(&build) {
        game.outbox.push(build);
    }
}

fn put_the_free_use_panel_aside(_activate: On<Activate>, mut later: ResMut<FreeUseLater>) {
    later.0 = true;
}

/// The title, one row per button, then the note beside "Later", the default.
fn spawn_free_use_panel(commands: &mut Commands) -> Entity {
    spawn_raised_card(
        commands,
        FREE_USE_PANEL_WIDTH_PX,
        FirstLine::TITLE,
        (FreeUsePanel, FREE_USE_WINDOW, HoldsTheClock),
        CardSurface::Panel,
        percent(96),
    )
}

fn write_free_use_panel(
    commands: &mut Commands,
    card: Entity,
    theme: &UiTheme,
    text: &HomeText,
    rows: FreeUseRows,
) {
    commands.spawn((
        ChildOf(card),
        WindowHeader,
        widgets::styled_text(theme, text.line("free_use_title"), TextStyle::WindowTitle),
    ));
    if !rows.0.is_empty() {
        let body = card_body(commands, card, CARD_GAP_PX);
        for row in &rows.0 {
            spawn_free_use_row(commands, body, theme, text, row);
        }
    }
    let actions = action_section(commands, card);
    let footer = spawn_footer(
        commands,
        actions,
        theme,
        &[text.line("free_use_note").to_owned()],
    );
    commands
        .spawn((
            ChildOf(footer),
            widgets::button(theme, text.line("free_use_later"), LaterButton),
            DefaultButton,
        ))
        .observe(put_the_free_use_panel_aside);
    commands.entity(card).insert(rows);
}

/// A ruled row: the button, its price ("Not enough Aether" beside a price the purse cannot pay)
/// and what the build moves.
fn spawn_free_use_row(
    commands: &mut Commands,
    card: Entity,
    theme: &UiTheme,
    text: &HomeText,
    row: &FreeUseRow,
) {
    let words = &row.words;
    let ruled = commands
        .spawn((
            ChildOf(card),
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(COLUMN_ROW_GAP_PX),
                padding: UiRect::top(Val::Px(CARD_GAP_PX)),
                border: UiRect::top(Val::Px(FREE_USE_ROW_RULE_PX)),
                ..default()
            },
            BorderColor::all(UiTheme::PANEL_BORDER),
            Pickable::IGNORE,
        ))
        .id();
    let mut button = commands.spawn((
        ChildOf(ruled),
        widgets::button(theme, &words.title, FreeUseButton(row.use_id.clone())),
    ));
    button.observe(build_the_use);
    if !words.affordable {
        button.insert(InteractionDisabled);
    }
    let price = commands
        .spawn((
            ChildOf(ruled),
            Node {
                margin: UiRect::top(px(ACTION_GAP_PX - COLUMN_ROW_GAP_PX)),
                align_items: AlignItems::Center,
                column_gap: px(COLUMN_GAP_PX),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    commands.spawn((
        ChildOf(price),
        widgets::styled_text(theme, &words.price, TextStyle::Figure),
    ));
    if !words.affordable {
        commands.spawn((
            ChildOf(price),
            widgets::styled_text(theme, text.line("free_use_short"), TextStyle::Body),
        ));
    }
    commands.spawn((
        ChildOf(ruled),
        widgets::styled_text(theme, &words.effect, TextStyle::Body),
    ));
}

fn close_open(sim: &HomeSim) -> bool {
    sim.ledger().prompts.contains(&Prompt::Close)
}

/// The close dialog shows while "Close the Month" waits, after a load too, and is rebuilt when a
/// build or the purse changes its rows; "Later" does not put it aside. It waits while a quiet
/// finding asks, for the sim refuses the close until then.
fn show_the_close_dialog(
    mut commands: Commands,
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    theme: Res<UiTheme>,
    shown: Query<(Entity, &FreeUseRows), With<CloseDialog>>,
) {
    let wanted = (close_open(&game.sim) && !quiet_say_open(&game.sim))
        .then(|| FreeUseRows(free_use_rows(&game.sim, &look.text)));
    if shown.iter().any(|(_, rows)| Some(rows) == wanted.as_ref()) {
        return;
    }
    for (dialog, _) in &shown {
        commands.entity(dialog).despawn();
    }
    if let Some(rows) = wanted {
        spawn_close_dialog(&mut commands, &theme, &look.text, rows);
    }
}

/// Closing cannot be undone, so Close the Month is never the default button.
fn spawn_close_dialog(
    commands: &mut Commands,
    theme: &UiTheme,
    text: &HomeText,
    rows: FreeUseRows,
) {
    let card = spawn_raised_card(
        commands,
        CLOSE_DIALOG_WIDTH_PX,
        FirstLine::TITLE,
        CloseDialog,
        CardSurface::Dialog,
        percent(96),
    );
    commands.entity(card).insert(GlobalZIndex(MODAL_LAYER));
    let body = card_body(commands, card, CARD_GAP_PX);
    commands.spawn((
        ChildOf(body),
        widgets::styled_text(theme, text.line("close_title"), TextStyle::WindowTitle),
    ));
    for row in &rows.0 {
        spawn_free_use_row(commands, body, theme, text, row);
    }
    let bottom = action_section(commands, card);
    commands
        .spawn((
            ChildOf(bottom),
            widgets::button(theme, text.line("close_button"), CloseMonthButton),
        ))
        .observe(close_the_month);
    commands.entity(card).insert(rows);
}

/// "Close the Month" sends `CloseMonth` once; a paused Home applies it at once.
fn close_the_month(_activate: On<Activate>, mut game: ResMut<HomeGame>) {
    if !game.outbox.contains(&HomeAction::CloseMonth) {
        game.outbox.push(HomeAction::CloseMonth);
    }
}

/// The plain summary shows once the Month is closed.
fn show_the_summary_dialog(
    mut commands: Commands,
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    theme: Res<UiTheme>,
    shown: Query<(), With<SummaryDialog>>,
) {
    if !shown.is_empty() {
        return;
    }
    if let Some(summary) = game.sim.summary() {
        let mut lines = summary_dialog_lines(&summary, game.sim.data(), &look.text);
        lines.extend(summary_v3_lines(&summary, game.sim.pack(), &look.text));
        let actions = spawn_summary_dialog(&mut commands, &theme, &lines);
        if game.is_never_saved() {
            commands
                .spawn((
                    ChildOf(actions),
                    widgets::button(
                        &theme,
                        look.text.line("saves.back"),
                        BackToTheSavedMonthButton,
                    ),
                    DefaultButton,
                ))
                .observe(go_back_from_a_finished_month);
        } else {
            commands
                .spawn((
                    ChildOf(actions),
                    widgets::button(&theme, look.text.line("start_a_new_month"), NewMonthButton),
                    DefaultButton,
                ))
                .observe(start_a_new_month_from_the_summary);
        }
    }
}

/// Spawns the summary and gives the place of its button.
fn spawn_summary_dialog(commands: &mut Commands, theme: &UiTheme, lines: &[String]) -> Entity {
    let card = spawn_modal_card(
        commands,
        SUMMARY_DIALOG_WIDTH_PX,
        FirstLine::label_body(widgets::TEXT_PX),
        SummaryDialog,
    );
    let body = card_body(commands, card, CARD_GAP_PX);
    for line in lines {
        wrapped(commands.spawn((
            ChildOf(body),
            widgets::label(
                theme,
                line,
                widgets::TEXT_PX,
                UiFont::Body,
                UiTheme::PRIMARY_TEXT,
            ),
        )));
    }
    action_section(commands, card)
}

fn start_a_new_month_from_the_summary(_activate: On<Activate>, mut commands: Commands) {
    commands.run_system_cached(start_a_new_month);
}

fn go_back_from_a_finished_month(_activate: On<Activate>, mut commands: Commands) {
    commands.run_system_cached(go_back_to_the_saved_month);
}

/// Long lines wrap at word boundaries; `widgets::label` keeps a line whole.
fn wrapped(mut label: EntityCommands) {
    label.insert(TextLayout::linebreak(LineBreak::WordBoundary));
}

/// The area's mark colour, named with its word beside it (HA section 8).
fn area_ink(area: Area) -> Color {
    match area {
        Area::War => UiTheme::WAR,
        Area::Science => UiTheme::SCIENCE,
        Area::Planet => UiTheme::PLANET,
        Area::People => UiTheme::PEOPLE,
        Area::Horizon => UiTheme::HORIZON,
        Area::Common => UiTheme::NEUTRAL,
    }
}

/// The homes whose cards more than one module's tests open.
#[cfg(test)]
pub(crate) mod card_homes {
    use af_cards::{testkit::test_pack, use_row::Area};
    use af_home::{
        command::{HomeAction, Prompt},
        data::HomeData,
        ids::BenchId,
        jobs::JobChoice,
        ledger::BuiltUse,
        measures::BuildFrom,
        sim::HomeSim,
        testkit::{
            act_accepted, carried, from_state, home, home_with, run_quietly_to_tick, run_to_tick,
            start_day1, state_of, to_covenant,
        },
        time::{HomeTick, dawn_of},
    };
    use af_sim::{fixed::aether, ids::Faction};

    use crate::home::{covenant_scene::say_homes::staged_save, library::question_homes::day16};

    /// Day 16 of the People Month with Storm Salt's Science use, Weighed Salt, built.
    pub(crate) fn weighed_salt_sim() -> HomeSim {
        let sim = day16(Some(test_pack()));
        let mut save = sim.save();
        save.state.ledger.built.push(BuiltUse {
            use_id: "PLA-2d.Science".to_owned(),
            from: BuildFrom::Say,
            day: 16,
        });
        HomeSim::from_save(sim.data().clone(), save, Some(test_pack())).unwrap()
    }

    /// Home after the start card and Long Count's start, run to `tick`. Long Count is proved at the
    /// dusk of day 10, and the Tender card can be filed from the next tick.
    pub(crate) fn staged_at(tick: HomeTick) -> HomeSim {
        let mut sim = home();
        start_day1(&mut sim);
        run_to_tick(&mut sim, tick);
        sim
    }

    /// The standing Month at its quiet Say: Long Count weighed and said, then Storm Salt
    /// researched and proved, so the card waits at the dawn of day 26.
    pub(crate) fn quiet_say_sim() -> HomeSim {
        let data = HomeData::builtin().unwrap();
        let mut sim = home_with(data, home().setup().clone(), Some(test_pack()));
        to_covenant(&mut sim, Area::People, carried(Faction::Tidewardens));
        let storm_salt = JobChoice::Research {
            discovery: "PLA-2d".to_owned(),
        };
        let assign = HomeAction::Assign {
            bench: BenchId(0),
            job: storm_salt,
        };
        act_accepted(&mut sim, assign);
        run_quietly_to_tick(&mut sim, dawn_of(26) + 1);
        assert!(matches!(
            sim.ledger().prompts.as_slice(),
            [Prompt::QuietSay { .. }]
        ));
        sim
    }

    /// Home loaded from the staged save `free_use_d46`: the lamp out at the dawn of day 46, Season
    /// Board readied, the purse able to pay for Fallow Trim. The close prompt is taken away, so the
    /// free use stands as it does from the lamp going out until the close (the close dialog carries
    /// the rows at the close, M14 Task 10).
    pub(crate) fn free_use_sim() -> HomeSim {
        let at_the_close = close_sim();
        let mut state = state_of(&at_the_close);
        state
            .ledger
            .prompts
            .retain(|prompt| *prompt != Prompt::Close);
        let sim = from_state(
            at_the_close.data().clone(),
            at_the_close.setup().clone(),
            state,
        );
        let ledger = sim.ledger();
        assert!(ledger.prompts.contains(&Prompt::FreeUse));
        assert!(
            ledger
                .covenant
                .as_ref()
                .is_some_and(|covenant| covenant.out)
        );
        assert_eq!(ledger.readied.iter().collect::<Vec<_>>(), ["PLA-2c.People"]);
        assert!(ledger.aether >= aether(100));
        sim
    }

    /// Home loaded from the staged save `free_use_d46`: both the free use and "Close the Month"
    /// wait at the dawn of day 46, the clock paused as a load leaves it.
    pub(crate) fn close_sim() -> HomeSim {
        let sim = staged_save("free_use_d46");
        assert_eq!(sim.ledger().prompts, [Prompt::FreeUse, Prompt::Close]);
        assert!(!sim.ledger().closed);
        sim
    }
}

#[cfg(test)]
mod tests {
    use crate::widgets::ui_fixtures::EDGE_TOLERANCE_PX;
    use af_cards::{pack::SlicePack, testkit::test_pack};
    use af_home::{
        command::HomeCommand,
        data::{HomeData, JobKind},
        ids::BenchId,
        jobs::JobChoice,
        ledger::{BuiltUse, DiscoveryState},
        measures::BuildFrom,
        testkit::{
            act, carried, close, dismiss_start_card, from_state, home, quiet_answer, refusal,
            run_quietly_to_tick, run_to_tick, state_of, to_covenant,
        },
        time::{dawn_of, dusk_of},
    };
    use af_sim::{fixed::aether, ids::Faction};
    use bevy::{
        camera::NormalizedRenderTarget,
        input::{
            ButtonState,
            keyboard::{Key, KeyboardInput},
        },
        input_focus::{InputDispatchPlugin, InputFocusPlugin},
        picking::{
            backend::HitData,
            events::{Pointer, PointerClick, PointerPress, PointerRelease},
            pointer::{Location, PointerButton, PointerId},
        },
        time::TimeUpdateStrategy,
        ui::UiGlobalTransform,
        ui_widgets::ButtonPlugin,
        window::PrimaryWindow,
    };
    use gt_settings::{Binding, Rebind};

    use super::{
        card_homes::{close_sim, free_use_sim, quiet_say_sim, staged_at},
        *,
    };
    use crate::{
        Action, AppState,
        home::{
            covenant_scene::say_homes::{SAY_FIXTURES, at_the_say, staged_save},
            event_cards::{EventCard, add_event_cards},
            ground::StreetGrid,
            home_app_mounting, home_app_with,
            layout::builtin_table,
            library::{
                LibraryPanel, OpenLibrary,
                fixtures::mount_library,
                question_homes::{ask, at_the_trial, day16},
            },
            reach_tick,
            scene::{CaseSpot, SealedCase, add_sealed_case, case_point},
            trial_card::trial_homes::bid_sim,
            ui_toggle::{
                add_ui_toggle,
                fixtures::{Showing, put_away, showing},
            },
        },
        tests::{key, mouse, tap},
        widgets::{
            add_widgets,
            ui_fixtures::{self, drag, header_of, load_theme_fonts, open_the_screen},
        },
    };

    fn tender_app(sim: HomeSim) -> App {
        let mut app = home_app_with(sim);
        add_cards(&mut app);
        add_sealed_case(&mut app);
        app.update();
        app
    }

    /// Home loaded from the staged save `say_people_win`, at the Say on day 16, clock paused.
    fn say_app() -> App {
        let mut app = home_app_with(staged_save("say_people_win"));
        add_cards(&mut app);
        app.update();
        app
    }

    fn quiet_app(sim: HomeSim) -> App {
        let mut app = home_app_with(sim);
        add_cards(&mut app);
        app.update();
        app
    }

    /// Home with `discovery` proved and waiting on `prompt`.
    fn waiting_on(discovery: &str, prompt: Prompt) -> HomeSim {
        let sim = home();
        let mut state = state_of(&sim);
        let proved = (discovery.to_owned(), DiscoveryState::Proved);
        state.ledger.discoveries.extend([proved]);
        state.ledger.prompts = vec![prompt];
        from_state(sim.data().clone(), sim.setup().clone(), state)
    }

    /// `sim` with Season Board built, which brings 3 Aether a day on top of the 15.
    fn with_season_board(sim: HomeSim) -> HomeSim {
        let mut state = state_of(&sim);
        state.ledger.built.push(BuiltUse {
            use_id: "PLA-2c.People".to_owned(),
            from: BuildFrom::Say,
            day: 1,
        });
        from_state(sim.data().clone(), sim.setup().clone(), state)
    }

    fn quiet_pick(app: &mut App) -> Option<Area> {
        let card = the_one::<QuietSayCard>(app);
        app.world().get::<PickedSeal>(card).unwrap().0
    }

    #[test]
    fn both_cards_of_seals_open_for_every_topic() {
        for topic in &HomeData::builtin().unwrap().jobs.research.topics {
            let discovery = topic.discovery.clone();
            let mut app = tender_app(waiting_on(&discovery, Prompt::Tender));
            open_card(&mut app);
            assert_eq!(count::<SealColumn>(&mut app), 3, "{discovery}");
            let quiet = Prompt::QuietSay {
                discovery: discovery.clone(),
            };
            let mut app = quiet_app(waiting_on(&discovery, quiet));
            assert_eq!(count::<SealColumn>(&mut app), 3, "{discovery}");
        }
    }

    #[test]
    fn both_cards_of_seals_show_the_days_income_with_season_board_built() {
        let tender_sim = with_season_board(waiting_on("PLA-2d", Prompt::Tender));
        let mut tender = tender_app(tender_sim);
        open_card(&mut tender);
        let quiet_say = Prompt::QuietSay {
            discovery: "PLA-2d".to_owned(),
        };
        let mut quiet = quiet_app(with_season_board(waiting_on("PLA-2d", quiet_say)));

        for shown in [
            texts_under::<TenderCard>(&mut tender),
            texts_under::<QuietSayCard>(&mut quiet),
        ] {
            assert!(
                shown.contains(&"18 a day, unchanged".to_owned()),
                "{shown:?}"
            );
        }
    }

    #[test]
    fn a_reload_with_the_quiet_card_open_asks_again_and_pays_once() {
        let asked = quiet_say_sim();
        let save = asked.save();
        let reloaded =
            HomeSim::from_save(asked.data().clone(), save, asked.pack().cloned()).unwrap();
        let purse = reloaded.ledger().aether;
        let mut app = quiet_app(reloaded);
        assert_eq!(count::<QuietSayCard>(&mut app), 1);

        name_the_quiet_area(&mut app, Area::War);

        assert_eq!(count::<QuietSayCard>(&mut app), 0);
        let ledger = game(&app).sim.ledger();
        assert_eq!(ledger.quiet_says.len(), 1);
        assert_eq!(ledger.aether - purse, aether(100));
    }

    #[test]
    fn a_bid_is_named_with_what_each_use_pays_before_the_pick() {
        let mut app = quiet_app(bid_sim());
        let shown = texts_under::<QuietSayCard>(&mut app);
        for line in [
            "IRONCROWN MAKES A BID",
            "Storm Salt is proved. Ironcrown pays 100 Aether if it is first used for War. What should it be used for first?",
            "You choose freely. Any other use pays no Aether, and every use keeps its own gains.",
        ] {
            assert!(shown.contains(&line.to_owned()), "{line}: {shown:?}");
        }
        let paid = |words: &str| shown.iter().filter(|line| *line == words).count();
        assert_eq!((paid("100 Aether"), paid("0 Aether")), (1, 2));

        let mut unopposed = quiet_app(quiet_say_sim());
        let shown = texts_under::<QuietSayCard>(&mut unopposed);
        assert!(shown.contains(&"NOBODY OBJECTS".to_owned()), "{shown:?}");
        assert!(!shown.contains(&"Paid now".to_owned()), "{shown:?}");
    }

    #[test]
    fn a_refused_bid_pays_nothing_and_the_rivals_use_pays_the_bid() {
        for (area, paid) in [(Area::War, 100), (Area::Planet, 0)] {
            let mut app = quiet_app(bid_sim());
            let purse = game(&app).sim.ledger().aether;
            name_the_quiet_area(&mut app, area);
            let ledger = game(&app).sim.ledger();
            assert_eq!(ledger.aether - purse, aether(paid), "{area:?}");
            assert_eq!(ledger.quiet_says.last().unwrap().area, area);
        }
    }

    #[test]
    fn the_quiet_card_hidden_with_f1_takes_no_key() {
        let mut app = quiet_app(quiet_say_sim());
        add_ui_toggle(&mut app);
        tap(&mut app, KeyCode::ArrowRight);
        let sent = game(&app).log.commands.len();

        tap(&mut app, KeyCode::F1);
        tap(&mut app, KeyCode::ArrowRight);
        tap(&mut app, KeyCode::Enter);
        frames(&mut app, 2);

        assert_eq!(quiet_pick(&mut app), Some(Area::War));
        assert_eq!(game(&app).log.commands.len(), sent);

        tap(&mut app, KeyCode::F1);
        tap(&mut app, KeyCode::Enter);
        frames(&mut app, 2);

        assert_eq!(count::<QuietSayCard>(&mut app), 0);
    }

    #[test]
    fn the_quiet_say_card_ends_the_standing_month() {
        let mut app = quiet_app(quiet_say_sim());
        let tick = game(&app).sim.tick();
        assert!(game(&app).sim.blocked());

        let war = seal(&mut app, Area::War);
        app.world_mut().trigger(Activate { entity: war });
        app.update();
        let confirm = the_one::<ConfirmButton>(&mut app);
        app.world_mut().trigger(Activate { entity: confirm });
        frames(&mut app, 3);

        let named = HomeCommand {
            tick,
            action: HomeAction::NameQuietArea { area: Area::War },
        };
        assert_eq!(game(&app).log.commands, [named]);
        assert_eq!(count::<QuietSayCard>(&mut app), 0);
        assert!(!game(&app).sim.blocked());
    }

    /// Long Count given to Bench 1 at the dawn of `from_day`, too late for the Weighing.
    fn long_count_given_at(from_day: af_home::time::Day) -> HomeSim {
        let mut sim = home();
        dismiss_start_card(&mut sim);
        run_quietly_to_tick(&mut sim, dawn_of(from_day) + 1);
        let long_count = JobChoice::Research {
            discovery: "PLA-2c".to_owned(),
        };
        assign_on(&mut sim, BenchId(0), long_count);
        sim
    }

    fn name_the_quiet_area(app: &mut App, area: Area) {
        let seal = seal(app, area);
        app.world_mut().trigger(Activate { entity: seal });
        app.update();
        let confirm = the_one::<ConfirmButton>(app);
        app.world_mut().trigger(Activate { entity: confirm });
        frames(app, 3);
    }

    /// Long Count named for the Science, so that Season Tables stand, and Storm Salt on Bench 1
    /// from day 16: proved at the dusk of day 23, it asks at the dawn of day 24, as an event does.
    fn storm_salt_under_the_tables_at_dawn_24() -> HomeSim {
        let mut sim = home();
        to_covenant(&mut sim, Area::People, carried(Faction::Ironcrown));
        let storm_salt = JobChoice::Research {
            discovery: "PLA-2d".to_owned(),
        };
        assign_on(&mut sim, BenchId(0), storm_salt);
        run_quietly_to_tick(&mut sim, dusk_of(23) + 1);
        run_to_tick(&mut sim, dawn_of(24) + 1);
        sim
    }

    #[test]
    fn the_quiet_say_card_waits_while_an_event_asks() {
        let sim = storm_salt_under_the_tables_at_dawn_24();
        assert!(matches!(
            sim.ledger().prompts.as_slice(),
            [Prompt::Event { .. }, Prompt::QuietSay { .. }]
        ));
        let mut app = home_app_with(sim);
        add_cards(&mut app);
        add_event_cards(&mut app);
        app.update();
        let tick = game(&app).sim.tick();
        assert_eq!(count::<EventCard>(&mut app), 1);
        assert_eq!(count::<QuietSayCard>(&mut app), 0);

        answer_the_event_quietly(&mut app);
        frames(&mut app, 3);

        assert_eq!(count::<EventCard>(&mut app), 0);
        assert_eq!(count::<QuietSayCard>(&mut app), 1);
        assert_eq!(game(&app).sim.tick(), tick);

        name_the_quiet_area(&mut app, Area::War);
        app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::One;

        assert_eq!(count::<QuietSayCard>(&mut app), 0);
        reach_tick(&mut app, tick + 1);
    }

    #[test]
    fn the_close_dialog_waits_while_a_quiet_finding_asks() {
        // Proved at the dusk of day 45, the Month's last.
        let mut sim = long_count_given_at(38);
        run_quietly_to_tick(&mut sim, dawn_of(46) + 1);
        let mut app = quiet_app(sim);
        assert_eq!(count::<QuietSayCard>(&mut app), 1);
        assert_eq!(count::<CloseDialog>(&mut app), 0);

        name_the_quiet_area(&mut app, Area::People);

        assert_eq!(count::<QuietSayCard>(&mut app), 0);
        assert_eq!(count::<CloseDialog>(&mut app), 1);
    }

    #[test]
    fn the_arrows_move_the_quiet_pick_and_enter_names_it() {
        let mut app = quiet_app(quiet_say_sim());
        let tick = game(&app).sim.tick();

        tap(&mut app, KeyCode::Enter);
        assert_eq!(count::<QuietSayCard>(&mut app), 1);
        assert_eq!(quiet_pick(&mut app), None);
        for (key_code, picked) in [
            (KeyCode::ArrowRight, Area::War),
            (KeyCode::ArrowRight, Area::Science),
            (KeyCode::ArrowRight, Area::Planet),
            (KeyCode::ArrowRight, Area::War),
            (KeyCode::ArrowLeft, Area::Planet),
        ] {
            tap(&mut app, key_code);
            assert_eq!(quiet_pick(&mut app), Some(picked), "{key_code:?}");
        }
        tap(&mut app, KeyCode::Enter);
        frames(&mut app, 2);

        let named = HomeCommand {
            tick,
            action: HomeAction::NameQuietArea { area: Area::Planet },
        };
        assert_eq!(game(&app).log.commands, [named]);
    }

    /// The Bench panel after the Say's Continue, on a home loaded as `--continue` loads it, whose
    /// Bench 1 is offered one paid job and no free one.
    fn panel_without_a_free_job() -> App {
        let staged = staged_save("say_people_win");
        let mut data = staged.data().clone();
        data.jobs.hall_jobs[0] = vec![JobKind::Research];
        let mut save = staged.save();
        save.data_hash = data.hash();
        save.state.ledger.aether = aether(400);
        let sim = HomeSim::from_save(data, save, staged.pack().cloned()).unwrap();
        let mut app = home_app_with(sim);
        app.add_plugins(ButtonPlugin);
        add_cards(&mut app);
        app.update();
        // The Say card's Continue opens the Bench panel.
        tap(&mut app, KeyCode::Enter);
        app.update();
        app
    }

    /// A press, a click and a release on `button`, as the mouse makes them: unlike a bare
    /// `Activate`, a disabled button ignores it.
    fn click(app: &mut App, button: Entity) {
        let pointer = || {
            let nowhere = NormalizedRenderTarget::None {
                width: 0,
                height: 0,
            };
            let location = Location {
                target: nowhere,
                position: Vec2::ZERO,
            };
            Pointer::new(PointerId::Mouse, location)
        };
        let hit = || HitData::new(Entity::PLACEHOLDER, 0., None, None);
        app.world_mut().trigger(PointerPress {
            entity: button,
            pointer: pointer(),
            button: PointerButton::Primary,
            hit: hit(),
            count: 1,
        });
        app.world_mut().flush();
        app.world_mut().trigger(PointerClick {
            entity: button,
            pointer: pointer(),
            button: PointerButton::Primary,
            hit: hit(),
            duration: Duration::ZERO,
            count: 1,
        });
        app.world_mut().flush();
        app.world_mut().trigger(PointerRelease {
            entity: button,
            pointer: pointer(),
            button: PointerButton::Primary,
            hit: hit(),
        });
        app.update();
    }

    #[test]
    fn a_bench_with_no_free_job_takes_no_enter_and_no_click_before_a_pick() {
        let mut app = panel_without_a_free_job();
        let assign = the_one::<AssignButton>(&mut app);
        assert!(app.world().get::<InteractionDisabled>(assign).is_some());
        assert!(texts_under::<BenchPanelCard>(&mut app).contains(&"Pick a job".to_owned()));
        let sent = game(&app).log.commands.len();

        tap(&mut app, KeyCode::Enter);
        click(&mut app, assign);
        frames(&mut app, 2);

        assert_eq!(count::<BenchPanelCard>(&mut app), 1);
        assert_eq!(game(&app).log.commands.len(), sent);
        assert!(game(&app).outbox.is_empty());
    }

    #[test]
    fn enter_and_a_click_give_the_picked_job() {
        let enter: fn(&mut App) = |app| tap(app, KeyCode::Enter);
        let mouse: fn(&mut App) = |app| {
            let assign = the_one::<AssignButton>(app);
            click(app, assign);
        };
        let storm_salt = JobChoice::Research {
            discovery: "PLA-2d".to_owned(),
        };
        for give in [enter, mouse] {
            let mut app = panel_without_a_free_job();
            let option = bench_option(&mut app, 0, &Pick::Job(storm_salt.clone()));
            app.world_mut().trigger(Activate { entity: option });
            app.update();

            give(&mut app);
            frames(&mut app, 2);

            assert_eq!(count::<BenchPanelCard>(&mut app), 0);
            let assigned = HomeAction::Assign {
                bench: BenchId(0),
                job: storm_salt.clone(),
            };
            let commands = &game(&app).log.commands;
            assert!(commands.iter().any(|command| command.action == assigned));
        }
    }

    #[test]
    fn quiet_say_insets() {
        for (size, scale) in ui_fixtures::WINDOW_VIEWS {
            let mut app = card_layout(quiet_say_sim(), size, scale);
            add_cards(&mut app);
            frames(&mut app, 3);
            let panel = the_one::<QuietSayCard>(&mut app);
            let frame = rect_of(&app, panel);
            let screen = Rect::from_corners(Vec2::ZERO, size.as_vec2());
            assert!(
                screen.contains(frame.min) && screen.contains(frame.max),
                "{size} at {scale}: {frame:?}"
            );
            check_card::<QuietSayCard, ConfirmButton>(&mut app, "Quiet Say");
            let war = seal(&mut app, Area::War);
            app.world_mut().trigger(Activate { entity: war });
            frames(&mut app, 2);
            check_card::<QuietSayCard, ConfirmButton>(&mut app, "Quiet Say with seal");
        }
    }

    fn count<C: Component>(app: &mut App) -> usize {
        let world = app.world_mut();
        world.query_filtered::<(), With<C>>().iter(world).count()
    }

    fn game(app: &App) -> &HomeGame {
        app.world().resource::<HomeGame>()
    }

    fn cards(app: &mut App) -> Vec<Entity> {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<TenderCard>>()
            .iter(world)
            .collect()
    }

    fn the_one<C: Component>(app: &mut App) -> Entity {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<C>>()
            .single(world)
            .unwrap()
    }

    fn seal(app: &mut App, area: Area) -> Entity {
        let world = app.world_mut();
        world
            .query::<(Entity, &SealColumn)>()
            .iter(world)
            .find_map(|(entity, seal)| (seal.0 == area).then_some(entity))
            .unwrap()
    }

    fn open_card(app: &mut App) {
        app.world_mut().write_message(OpenTenderCard);
        app.update();
        assert_eq!(cards(app).len(), 1);
    }

    fn frames(app: &mut App, count: u32) {
        for _ in 0..count {
            app.update();
        }
    }

    fn card_layout(sim: HomeSim, size: UVec2, scale: f32) -> App {
        let mut app = home_app_mounting(sim, |app| {
            ui_fixtures::add_ui_layout(app);
            widgets::add_header_layout(app);
        });
        let screen = open_the_screen(&mut app);
        app.update();
        load_theme_fonts(&mut app);
        ui_fixtures::resize_view(&mut app, screen, size, scale);
        app
    }

    fn card_viewport(app: &App, frame: Entity) -> Option<Entity> {
        let body = *app.world().get::<Children>(frame)?.first()?;
        app.world().get::<ScrollArea>(body).map(|_| body)
    }

    fn check_card<C: Component, B: Component>(app: &mut App, name: &'static str) {
        use crate::widgets::ui_fixtures::{WindowCase, face, parts};
        let panel = the_one::<C>(app);
        let hit = the_one::<B>(app);
        let actions = face(app, hit);
        let mut first = panel;
        while app.world().get::<Text>(first).is_none() {
            first = *parts(app, first)
                .iter()
                .find(|&&child| {
                    app.world().get::<Node>(child).unwrap().position_type != PositionType::Absolute
                })
                .unwrap();
        }
        let parent = app.world().get::<ChildOf>(hit).unwrap().parent();
        let rows = parts(app, panel);
        let scroll: Vec<_> = rows
            .iter()
            .filter_map(|&row| card_viewport(app, row))
            .collect();
        let mut content = rows[rows.len() - 2];
        if let Some(body) = card_viewport(app, content) {
            content = *parts(app, body).last().unwrap();
        }
        // Continue may stand beside the Cantor: its gap is measured from the ledger's table.
        if app.world().get::<SayCard>(panel).is_some() {
            content = say_table(app);
        }
        // The Tender card and the quiet Say's share their footer.
        let seals = app.world().get::<PickedSeal>(panel).is_some();
        let free = app.world().get::<FreeUsePanel>(panel).is_some();
        let case = WindowCase {
            name,
            panel,
            first,
            content,
            // Later shares its row with the free-use note. Measure the whole footer.
            actions: if free { hit } else { actions },
            last: if seals || free { parent } else { actions },
        };
        case.check(app, &scroll, DIALOG_INSET_PX)
            .check_action_gap(app, ACTION_HEIGHT_PX);
    }

    fn live_card(scratch: &crate::tests::Scratch, sim: HomeSim, size: UVec2, scale: f32) -> App {
        let mut app = crate::home::live_home_app(scratch, |app| {
            ui_fixtures::add_ui_layout(app);
            app.add_plugins((
                ButtonPlugin,
                bevy::ui_widgets::ScrollAreaPlugin,
                InputFocusPlugin,
                InputDispatchPlugin,
            ));
            open_the_screen(app);
        });
        let mut game = app.world_mut().resource_mut::<HomeGame>();
        game.log = af_home::trace::HomeLog::new(sim.data().hash(), None, sim.setup().clone());
        game.sim = sim;
        game.speed = HomeSpeed::Paused;
        game.outbox.clear();
        let screen = the_one::<PrimaryWindow>(&mut app);
        load_theme_fonts(&mut app);
        ui_fixtures::resize_view(&mut app, screen, size, scale);
        frames(&mut app, 3);
        app
    }

    fn wheel_at(app: &mut App, point: Vec2, y: f32) {
        let screen = the_one::<PrimaryWindow>(app);
        let unit = bevy::input::mouse::MouseScrollUnit::Pixel;
        ui_fixtures::wheel_at(app, screen, point, unit, y);
    }

    fn check_card_wheel<C: Component, B: Component>(app: &mut App) {
        use crate::{camera::wheel_tests::camera_distance, widgets::ui_fixtures::parts};
        let panel = the_one::<C>(app);
        let button = the_one::<B>(app);
        let frame = *parts(app, panel)
            .iter()
            .find(|&&row| card_viewport(app, row).is_some())
            .unwrap();
        let body = card_viewport(app, frame).unwrap();
        let fade = parts(app, frame)[1];
        let sign = parts(app, fade)[0];
        assert!(app.world().get::<whole_rows::MoreBelow>(sign).is_some());
        let shown = |app: &App| app.world().get::<InheritedVisibility>(sign).unwrap().get();
        let viewport = rect_of(app, body);
        let last = *parts(app, body).last().unwrap();
        let tender = app.world().get::<TenderCard>(panel).is_some();
        let last_line = if tender {
            parts(app, last)[0]
        } else if app.world().get::<SayCard>(panel).is_some() {
            let table = say_table(app);
            *parts(app, table).last().unwrap()
        } else {
            last
        };
        let title = if tender {
            parts(app, panel)[1]
        } else if frame == parts(app, panel)[0] {
            parts(app, body)[0]
        } else {
            parts(app, panel)[0]
        };
        let before = camera_distance(app);
        assert!(shown(app));
        assert_eq!(rect_of(app, fade).max.y, viewport.max.y);
        assert!(rect_of(app, last).max.y > viewport.max.y);
        let title_point = rect_of(app, title).center();
        wheel_at(app, title_point, -8.);
        assert_eq!(camera_distance(app), before);
        assert!(
            app.world()
                .get::<ComputedNode>(body)
                .unwrap()
                .scroll_position
                .y
                > 0.
        );
        wheel_at(app, viewport.center(), -2000.);
        assert_eq!(camera_distance(app), before);
        assert!(!shown(app));
        let end = rect_of(app, last).max.y;
        assert!((end - viewport.max.y).abs() <= EDGE_TOLERANCE_PX);
        assert!(app.world().get::<Text>(last_line).is_some());
        let line = rect_of(app, last_line);
        assert!(line.min.y >= viewport.min.y && line.max.y <= viewport.max.y + EDGE_TOLERANCE_PX);
        let clip = app.world().get::<CalculatedClip>(last_line).unwrap();
        assert!(clip.contains_point(line.center()));
        let button_point = rect_of(app, button).center();
        assert!(rect_of(app, panel).contains(button_point));
        wheel_at(app, button_point, 2000.);
        assert_eq!(camera_distance(app), before);
        assert!(shown(app));
    }

    #[test]
    fn short_cards_scroll_to_the_end_without_zooming_the_table() {
        let size = UVec2::new(720, 400);
        let scratch = crate::tests::Scratch::new("card-wheel-say");
        let mut app = live_card(&scratch, staged_save("say_people_win"), size, 1.);
        check_card_wheel::<SayCard, ContinueButton>(&mut app);

        for size in [size, ui_fixtures::SCREEN] {
            let scratch = crate::tests::Scratch::new("card-wheel-tender");
            let mut app = live_card(&scratch, staged_at(dusk_of(10) + 1), size, 1.);
            open_card(&mut app);
            frames(&mut app, 3);
            check_card_wheel::<TenderCard, ConfirmButton>(&mut app);

            let scratch = crate::tests::Scratch::new("card-wheel-bench");
            let mut app = live_card(&scratch, after_the_say_at_dusk(None, 20), size, 1.);
            app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::One;
            reach_tick(&mut app, dusk_of(20) + 1);
            frames(&mut app, 3);
            check_card_wheel::<BenchPanelCard, AssignButton>(&mut app);
        }
        let scratch = crate::tests::Scratch::new("card-wheel-summary");
        let mut app = live_card(&scratch, close_sim(), size, 1.);
        let entity = the_one::<CloseMonthButton>(&mut app);
        app.world_mut().trigger(Activate { entity });
        frames(&mut app, 3);
        check_card_wheel::<SummaryDialog, NewMonthButton>(&mut app);
    }

    /// The Say card's footer: the scrolling text above it and the ledger column beside the Cantor.
    fn say_footer(app: &mut App) -> (Entity, Entity) {
        let world = app.world_mut();
        let footer = world.query::<&SayFooter>().single(world).unwrap();
        (footer.body, footer.ledger)
    }

    fn say_table(app: &mut App) -> Entity {
        let (_, ledger) = say_footer(app);
        ui_fixtures::parts(app, ledger)[0]
    }

    fn say_cantor_box(app: &mut App) -> Entity {
        let (_, ledger) = say_footer(app);
        let columns = app.world().get::<ChildOf>(ledger).unwrap().parent();
        let aside = ui_fixtures::parts(app, columns)[1];
        ui_fixtures::parts(app, aside)[0]
    }

    fn text_scrolls(app: &mut App) -> bool {
        let (body, _) = say_footer(app);
        let view = app.world().get::<ComputedNode>(body).unwrap();
        view.content_size().y - view.size().y > EDGE_TOLERANCE_PX
    }

    /// Continue's ring is on the card and in the window, nothing clips it, and no line of the
    /// table or of the Cantor lies under it. No scroll holds it.
    fn assert_continue_is_seen_whole(app: &mut App, size: UVec2, case: &str) {
        let button = the_one::<ContinueButton>(app);
        let card = the_rect::<SayCard>(app);
        let (body, _) = say_footer(app);
        let table = say_table(app);
        let cantor = say_cantor_box(app);
        assert_eq!(focused(app), Some(button), "{case}");
        let mut above = button;
        while let Some(parent) = app.world().get::<ChildOf>(above) {
            above = parent.parent();
            assert!(app.world().get::<ScrollArea>(above).is_none(), "{case}");
        }
        let node = app.world().get::<ComputedNode>(button).unwrap();
        assert!(node.outline_width() > 0., "{case}");
        let ring = Rect::from_center_size(rect_of(app, button).center(), node.outlined_node_size());
        let window = Rect::from_corners(Vec2::ZERO, size.as_vec2());
        for outer in [card, window] {
            assert!(
                outer.contains(ring.min) && outer.contains(ring.max),
                "{case}: {ring:?} in {outer:?}"
            );
        }
        if let Some(clip) = app.world().get::<CalculatedClip>(button) {
            assert!(
                clip.contains_point(ring.min) && clip.contains_point(ring.max),
                "{case}"
            );
        }
        let lines_end = rect_of(app, table).max.y.min(rect_of(app, body).max.y);
        assert!(
            lines_end <= ring.min.y,
            "{case}: {lines_end} under {ring:?}"
        );
        let cantor = rect_of(app, cantor);
        let cantor_end = cantor.max.y.min(rect_of(app, body).max.y);
        assert!(
            ring.max.x <= cantor.min.x || cantor_end <= ring.min.y,
            "{case}: {cantor:?} under {ring:?}"
        );
    }

    /// Every staged Say on a live Home with its HUD, at each of `views`.
    fn each_say_on(views: &[(UVec2, f32)], mut check: impl FnMut(&mut App, UVec2, &str)) {
        for name in SAY_FIXTURES {
            let scratch = crate::tests::Scratch::new(&format!("say-views-{name}-{}", views[0].0.x));
            let mut app = live_card(&scratch, at_the_say(name), views[0].0, views[0].1);
            let screen = the_one::<PrimaryWindow>(&mut app);
            for &(size, scale) in views {
                ui_fixtures::resize_view(&mut app, screen, size, scale);
                frames(&mut app, 3);
                check(&mut app, size, &format!("{name} {size} @{scale}"));
            }
        }
    }

    #[test]
    fn every_says_continue_is_seen_whole_without_scrolling_from_1280_by_720_up() {
        let views = [
            (ui_fixtures::SCREEN, 1.),
            (UVec2::new(1920, 1080), 1.),
            (UVec2::new(1920, 1080), 1.25),
            (UVec2::new(2560, 1440), 1.),
        ];
        each_say_on(&views, assert_continue_is_seen_whole);
    }

    #[test]
    fn every_says_continue_stays_while_the_text_scrolls_on_720_by_400() {
        each_say_on(&[(UVec2::new(720, 400), 1.)], |app, size, case| {
            assert!(text_scrolls(app), "{case}");
            assert_continue_is_seen_whole(app, size, case);
            let (body, _) = say_footer(app);
            let centre = rect_of(app, body).center();
            wheel_at(app, centre, -2000.);
            assert_continue_is_seen_whole(app, size, case);
        });
    }

    #[test]
    fn continue_stands_beside_the_cantor_again_whenever_the_say_card_fits() {
        let scratch = crate::tests::Scratch::new("say-seats");
        let large = UVec2::new(1920, 1080);
        let mut app = live_card(&scratch, staged_save("say_people_win"), large, 1.);
        let screen = the_one::<PrimaryWindow>(&mut app);
        for size in [large, UVec2::new(720, 400), large] {
            ui_fixtures::resize_view(&mut app, screen, size, 1.);
            frames(&mut app, 3);
            let button = the_one::<ContinueButton>(&mut app);
            let button = rect_of(&app, button);
            let cantor = say_cantor_box(&mut app);
            let cantor = rect_of(&app, cantor);
            let (body, _) = say_footer(&mut app);
            if size == large {
                assert!(!text_scrolls(&mut app));
                assert!(button.max.x <= cantor.min.x);
                assert!((button.max.y - cantor.max.y).abs() <= EDGE_TOLERANCE_PX);
            } else {
                assert!(text_scrolls(&mut app));
                let gap = button.min.y - rect_of(&app, body).max.y;
                assert!((gap - ACTION_HEIGHT_PX).abs() <= EDGE_TOLERANCE_PX, "{gap}");
            }
        }
    }

    fn check_length(actual: f32, logical: f32, scale: f32) {
        assert!(
            (actual - logical * scale).abs() <= EDGE_TOLERANCE_PX,
            "{actual} vs {logical} at {scale}"
        );
    }

    fn check_pick(app: &mut App, viewport: Rect, row: usize, job: JobChoice, y: f32) {
        let option = bench_option(app, row, &Pick::Job(job));
        let target = Vec2::new(640., y);
        assert!(viewport.contains(target));
        assert!(rect_of(app, option).contains(target));
    }

    #[test]
    fn day_twenty_bench_walk_targets() {
        for (size, scale) in ui_fixtures::WINDOW_VIEWS {
            let mut app = card_layout(after_the_say_at_dusk(None, 20), size, scale);
            add_cards(&mut app);
            app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::One;
            reach_tick(&mut app, dusk_of(20) + 1);
            frames(&mut app, 3);
            let panel = the_one::<BenchPanelCard>(&mut app);
            let parts = ui_fixtures::parts(&app, panel);
            check_length(rect_of(&app, parts[0]).height(), 30., scale);
            let body = card_viewport(&app, parts[1]).unwrap();
            let rows = ui_fixtures::parts(&app, body);
            assert_eq!(rows.len(), 7);
            check_length(rect_of(&app, rows[0]).height(), 18., scale);
            for list in [rows[2], rows[4]] {
                let jobs = ui_fixtures::parts(&app, list);
                for pair in jobs.windows(2) {
                    let gap = rect_of(&app, pair[1]).min.y - rect_of(&app, pair[0]).max.y;
                    check_length(gap, ACTION_GAP_PX, scale);
                }
                for &job in jobs {
                    let hit = rect_of(&app, job);
                    assert!(hit.height() >= BENCH_JOB_MIN_PX * scale);
                    let lines = ui_fixtures::parts(&app, job);
                    let title = rect_of(&app, lines[0]);
                    check_length(
                        title.min.x - hit.min.x,
                        CARD_INSET_PX + SURFACE_BORDER_PX,
                        scale,
                    );
                    check_length(
                        title.min.y - hit.min.y,
                        CARD_INSET_PX + SURFACE_BORDER_PX,
                        scale,
                    );
                    if let [_, detail] = lines {
                        let description = rect_of(&app, *detail);
                        check_length(description.min.y - title.max.y, TITLE_TEXT_GAP_PX, scale);
                        check_length(description.height(), 19., scale);
                    }
                }
            }
            let viewport = rect_of(&app, body);
            let note = rows[6];
            if size.y <= 720 {
                check_length(rect_of(&app, panel).height(), size.y as f32 * 0.85, scale);
                assert!(whole_rows::lies_below(
                    app.world().get::<ComputedNode>(body).unwrap()
                ));
            }
            if size == ui_fixtures::SCREEN {
                assert!(the_rect::<BenchPanelCard>(&mut app).min.y >= BELOW_TOP_ROW_PX);
                check_pick(&mut app, viewport, 0, ready_fallow_trim(), 383.);
            }
            check_card::<BenchPanelCard, AssignButton>(&mut app, "Day 20 Bench");
            assert!(rect_of(&app, note).max.y <= viewport.max.y + EDGE_TOLERANCE_PX);
            if size == ui_fixtures::SCREEN {
                let tables = JobChoice::ReadyUse {
                    use_id: "PLA-2c.Science".into(),
                };
                check_pick(&mut app, viewport, 1, tables, 453.);
                assert!(the_rect::<AssignButton>(&mut app).contains(Vec2::new(640., 619.)));
            }
        }
    }

    /// `tools/walk_home_*.sh` click Idle where the panel would otherwise assign a first job.
    fn assert_idle_at(app: &mut App, row: usize, point: Vec2) {
        let idle = bench_option(app, row, &Pick::Idle);
        let hit = rect_of(app, idle);
        assert!(
            hit.contains(point),
            "{point} is not on Idle of row {row}: {hit:?}"
        );
        let panel = the_one::<BenchPanelCard>(app);
        let body = card_viewport(app, ui_fixtures::parts(app, panel)[1]).unwrap();
        assert!(
            rect_of(app, body).contains(point),
            "{point} is scrolled off"
        );
    }

    fn scroll_the_bench_panel_to_the_end(app: &mut App) {
        let panel = the_one::<BenchPanelCard>(app);
        let body = card_viewport(app, ui_fixtures::parts(app, panel)[1]).unwrap();
        app.world_mut().get_mut::<ScrollPosition>(body).unwrap().y = 100_000.;
        frames(app, 2);
    }

    #[test]
    fn the_walks_idle_click_after_the_say_lands_on_bench_1s_idle() {
        for (size, point) in [
            (ui_fixtures::SCREEN, Vec2::new(640., 219.)),
            (UVec2::new(720, 400), Vec2::new(360., 194.)),
        ] {
            let mut app = card_layout(staged_save("say_people_win"), size, 1.);
            add_cards(&mut app);
            frames(&mut app, 3);
            dismiss_the_say(&mut app);
            frames(&mut app, 3);
            assert_idle_at(&mut app, 0, point);
        }
    }

    #[test]
    fn the_question_walks_idle_clicks_land_on_idle_while_it_asks_and_after_the_proof() {
        let mut sim = at_the_trial(test_pack());
        let card = sim.ledger().question.as_ref().unwrap().leads[1].clone();
        let events = act(&mut sim, HomeAction::PickLead { card });
        assert_eq!(refusal(&events), None);
        run_quietly_to_tick(&mut sim, dusk_of(20));
        let mut app = card_layout(sim, ui_fixtures::SCREEN, 1.);
        add_cards(&mut app);
        app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::One;
        reach_tick(&mut app, dusk_of(20) + 1);
        frames(&mut app, 3);
        assert_idle_at(&mut app, 1, Vec2::new(640., 386.));

        let idle = bench_option(&mut app, 1, &Pick::Idle);
        app.world_mut().trigger(Activate { entity: idle });
        let assign = the_one::<AssignButton>(&mut app);
        app.world_mut().trigger(Activate { entity: assign });
        app.update();
        app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::One;
        reach_tick(&mut app, dawn_of(24) + 1);
        answer_the_event_quietly(&mut app);
        reach_tick(&mut app, dusk_of(25) + 1);
        frames(&mut app, 3);
        assert_idle_at(&mut app, 0, Vec2::new(640., 219.));
        scroll_the_bench_panel_to_the_end(&mut app);
        assert_idle_at(&mut app, 1, Vec2::new(640., 214.));
    }

    #[test]
    fn home_card_insets() {
        for (size, scale) in ui_fixtures::WINDOW_VIEWS {
            let mount = |sim| {
                let mut app = card_layout(sim, size, scale);
                add_cards(&mut app);
                frames(&mut app, 3);
                app
            };
            let mut app = mount(staged_save("say_people_win"));
            check_card::<SayCard, ContinueButton>(&mut app, "The Say");
            dismiss_the_say(&mut app);
            frames(&mut app, 3);
            if size == ui_fixtures::SCREEN {
                assert!(the_rect::<BenchPanelCard>(&mut app).min.y >= BELOW_TOP_ROW_PX);
            }
            check_card::<BenchPanelCard, AssignButton>(&mut app, "Bench");

            let mut app = mount(staged_save("call_planet"));
            check_card::<StoryBox, StoryContinueButton>(&mut app, "Nadia");
            tap(&mut app, KeyCode::Enter);
            frames(&mut app, 2);
            check_card::<CallBanner, GoToWeighingButton>(&mut app, "Call banner");

            let mut app = mount(close_sim());
            let entity = the_one::<CloseMonthButton>(&mut app);
            app.world_mut().trigger(Activate { entity });
            frames(&mut app, 3);
            check_card::<SummaryDialog, NewMonthButton>(&mut app, "Summary");
        }
    }

    fn check_tender_bounds(app: &mut App, size: UVec2, scale: f32) {
        let panel = the_one::<TenderCard>(app);
        let frame = rect_of(app, panel);
        let screen = Rect::from_corners(Vec2::ZERO, size.as_vec2());
        assert!(frame.min.y >= BELOW_TOP_ROW_PX * scale);
        assert!(screen.contains(frame.min) && screen.contains(frame.max));
        let rows = ui_fixtures::parts(app, panel);
        let body = card_viewport(app, rows[2]).unwrap();
        let viewport = rect_of(app, body);
        assert!(viewport.height() >= ACTION_HEIGHT_PX * scale);
        assert!(
            rect_of(app, rows[1]).max.y + ACTION_GAP_PX * scale
                <= viewport.min.y + EDGE_TOLERANCE_PX
        );
        for button in [the_one::<CloseButton>(app), the_one::<ConfirmButton>(app)] {
            let hit = rect_of(app, button);
            assert!(frame.contains(hit.min) && frame.contains(hit.max));
            check_length(hit.min.y - viewport.max.y, ACTION_HEIGHT_PX, scale);
        }
        if size.y <= ui_fixtures::SCREEN.y {
            let view = app.world().get::<ComputedNode>(body).unwrap();
            assert!(view.content_size().y > view.size().y);
        }
    }

    #[test]
    fn tender_insets() {
        for (size, scale) in ui_fixtures::WINDOW_VIEWS {
            let mut app = card_layout(staged_at(dusk_of(10) + 1), size, scale);
            add_cards(&mut app);
            app.update();
            open_card(&mut app);
            frames(&mut app, 2);
            let planet = seal(&mut app, Area::Planet);
            check_tender_bounds(&mut app, size, scale);
            if size == ui_fixtures::SCREEN {
                assert!(rect_of(&app, planet).contains(Vec2::new(640., 412.)));
            }
            check_card::<TenderCard, ConfirmButton>(&mut app, "Tender");
            app.world_mut().trigger(Activate { entity: planet });
            frames(&mut app, 2);
            check_tender_bounds(&mut app, size, scale);
            if size == ui_fixtures::SCREEN {
                assert!(the_rect::<ConfirmButton>(&mut app).contains(Vec2::new(1100., 616.)));
            }
            check_card::<TenderCard, ConfirmButton>(&mut app, "Tender with seal");
        }
    }

    #[test]
    fn free_use_and_month_insets() {
        use bevy::ecs::system::RunSystemOnce;
        for (size, scale) in ui_fixtures::WINDOW_VIEWS {
            for (count_rows, free, close) in [
                (0, "Free use 0", "Month 0"),
                (1, "Free use 1", "Month 1"),
                (2, "Free use 2", "Month 2"),
            ] {
                let mut app = card_layout(close_sim(), size, scale);
                // The live game hides the free-use panel when no uses remain.
                app.world_mut()
                    .run_system_once(
                        move |mut commands: Commands,
                              theme: Res<UiTheme>,
                              look: Res<HomeLook>,
                              game: Res<HomeGame>| {
                            let mut rows = free_use_rows(&game.sim, &look.text);
                            assert_eq!(rows.len(), 2);
                            rows.truncate(count_rows);
                            let rows = FreeUseRows(rows);
                            let panel = spawn_free_use_panel(&mut commands);
                            let text = &look.text;
                            write_free_use_panel(&mut commands, panel, &theme, text, rows.clone());
                            spawn_close_dialog(&mut commands, &theme, &look.text, rows);
                            spawn_gate_card(&mut commands, &theme, &look.text);
                        },
                    )
                    .unwrap();
                frames(&mut app, 3);
                assert_eq!(count::<HomeCard>(&mut app), 3);
                let panel = the_one::<FreeUsePanel>(&mut app);
                let title = ui_fixtures::parts(&app, panel)[0];
                check_length(rect_of(&app, title).height(), 30., scale);
                let later = the_one::<LaterButton>(&mut app);
                let footer = app.world().get::<ChildOf>(later).unwrap().parent();
                let note = ui_fixtures::parts(&app, footer)[0];
                let words = ui_fixtures::parts(&app, note)[0];
                ui_fixtures::check_type(app.world(), words, 12., 18., scale);
                check_length(
                    rect_of(&app, later).min.x - rect_of(&app, note).max.x,
                    COLUMN_GAP_PX,
                    scale,
                );
                let close_panel = the_one::<CloseDialog>(&mut app);
                let body = card_viewport(&app, ui_fixtures::parts(&app, close_panel)[0]).unwrap();
                check_length(
                    rect_of(&app, ui_fixtures::parts(&app, body)[0]).height(),
                    30.,
                    scale,
                );
                let builds = app
                    .world_mut()
                    .query_filtered::<Entity, With<FreeUseButton>>()
                    .iter(app.world())
                    .collect::<Vec<_>>();
                assert_eq!(builds.len(), count_rows * 2);
                for build in builds {
                    let row = app.world().get::<ChildOf>(build).unwrap().parent();
                    let lines = ui_fixtures::parts(&app, row);
                    let hit = rect_of(&app, build);
                    check_length(hit.height(), ACTION_HEIGHT_PX, scale);
                    let figure = ui_fixtures::parts(&app, lines[1])[0];
                    ui_fixtures::check_type(app.world(), figure, 13., 15.6, scale);
                    ui_fixtures::check_type(app.world(), lines[2], 13., 19., scale);
                    let price = rect_of(&app, lines[1]);
                    check_length(price.min.y - hit.max.y, ACTION_GAP_PX, scale);
                    check_length(
                        rect_of(&app, lines[2]).min.y - price.max.y,
                        COLUMN_ROW_GAP_PX,
                        scale,
                    );
                }
                check_card::<FreeUsePanel, LaterButton>(&mut app, free);
                check_card::<CloseDialog, CloseMonthButton>(&mut app, close);
                check_card::<WeighingNotFinishedCard, GoToTheCradleButton>(&mut app, "Gate");
            }
        }
    }

    fn case_translation(app: &mut App) -> Vec3 {
        let case = the_one::<SealedCase>(app);
        app.world().get::<Transform>(case).unwrap().translation
    }

    #[test]
    fn the_tender_prompt_opens_the_card_and_pauses_home() {
        let mut app = tender_app(staged_at(dusk_of(10)));
        assert!(cards(&mut app).is_empty());
        app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::One;
        for _ in 0..20 {
            if game(&app).sim.tick() > dusk_of(10) {
                break;
            }
            app.update();
        }
        assert_eq!(game(&app).sim.tick(), dusk_of(10) + 1);
        assert_eq!(cards(&mut app).len(), 1);
        assert_eq!(game(&app).speed, HomeSpeed::Paused);
        frames(&mut app, 20);
        assert_eq!(game(&app).sim.tick(), dusk_of(10) + 1);
        assert_eq!(cards(&mut app).len(), 1);
    }

    #[test]
    fn confirm_is_disabled_until_an_area_is_picked() {
        let mut app = tender_app(staged_at(dusk_of(10) + 1));
        open_card(&mut app);
        let confirm = the_one::<ConfirmButton>(&mut app);
        assert!(app.world().get::<InteractionDisabled>(confirm).is_some());
        app.world_mut().trigger(Activate { entity: confirm });
        assert!(game(&app).outbox.is_empty());
        app.update();
        assert_eq!(cards(&mut app).len(), 1);

        let planet = seal(&mut app, Area::Planet);
        app.world_mut().trigger(Activate { entity: planet });
        app.update();
        assert!(app.world().get::<InteractionDisabled>(confirm).is_none());
    }

    #[test]
    fn confirm_files_the_picked_area() {
        let mut app = tender_app(staged_at(dusk_of(10) + 1));
        open_card(&mut app);
        let planet = seal(&mut app, Area::Planet);
        app.world_mut().trigger(Activate { entity: planet });
        app.update();
        let confirm = the_one::<ConfirmButton>(&mut app);
        app.world_mut().trigger(Activate { entity: confirm });
        assert_eq!(
            game(&app).outbox,
            [HomeAction::FileTender { area: Area::Planet }]
        );
        app.update();
        assert!(cards(&mut app).is_empty());
        let ledger = game(&app).sim.ledger();
        assert_eq!(ledger.discoveries["PLA-2c"], DiscoveryState::Sealed);
        assert!(!ledger.prompts.contains(&Prompt::Tender));
    }

    #[test]
    fn the_card_closed_without_filing_opens_again_from_the_vault() {
        let mut app = tender_app(staged_at(dusk_of(10) + 1));
        open_card(&mut app);
        tap(&mut app, KeyCode::Escape);
        assert!(cards(&mut app).is_empty());
        assert!(game(&app).sim.ledger().prompts.contains(&Prompt::Tender));
        open_card(&mut app);

        let close = the_one::<CloseButton>(&mut app);
        app.world_mut().trigger(Activate { entity: close });
        app.update();
        assert!(cards(&mut app).is_empty());
        assert!(game(&app).outbox.is_empty());
        open_card(&mut app);
    }

    #[test]
    fn a_filed_tender_moves_the_case_to_the_vault() {
        let mut app = tender_app(staged_at(dusk_of(10) + 1));
        let table = &app.world().resource::<HomeLook>().table;
        let (hall, vault) = (
            case_point(table, CaseSpot::BenchHall),
            case_point(table, CaseSpot::VaultDoor),
        );
        assert_eq!(case_translation(&mut app), hall);

        app.world_mut()
            .resource_mut::<HomeGame>()
            .outbox
            .push(HomeAction::FileTender { area: Area::Planet });
        frames(&mut app, 10);
        let moving = case_translation(&mut app);
        assert!(moving != hall && moving != vault, "{moving}");
        // 2 s of 50 ms frames, and a few more.
        frames(&mut app, 40);
        assert_eq!(case_translation(&mut app), vault);
    }

    #[test]
    fn shorten_lights_fifteen_of_thirty_rings_on_the_say_card() {
        let sim = at_the_say("say_close_shorten");
        let lit = area_ink(sim.covenant_view().unwrap().area);
        let mut app = home_app_with(sim);
        add_cards(&mut app);
        app.update();

        let lines = texts_under::<SayCard>(&mut app);
        assert!(lines.iter().any(|line| line == "Lit, People, 15 / 30"));
        assert!(lines.iter().any(|line| line.starts_with("15 days,")));

        let world = app.world_mut();
        let rings = world
            .query_filtered::<&Children, With<SayLamp>>()
            .single(world)
            .unwrap();
        assert_eq!(rings.len(), 30);
        for (index, ring) in rings.iter().enumerate() {
            let expected = if index < 15 {
                lit
            } else {
                UiTheme::PANEL_BORDER
            };
            assert_eq!(world.get::<BackgroundColor>(ring).unwrap().0, expected);
        }
    }

    #[test]
    fn the_say_card_opens_with_the_say_and_enter_dismisses_it() {
        let mut app = say_app();
        assert_eq!(count::<SayCard>(&mut app), 1);
        assert_eq!(count::<ContinueButton>(&mut app), 1);
        let tick = game(&app).sim.tick();

        tap(&mut app, KeyCode::Enter);
        app.update();
        assert_eq!(
            game(&app).log.commands,
            [HomeCommand {
                tick,
                action: HomeAction::Dismiss(Prompt::Say),
            }]
        );
        assert!(!game(&app).sim.ledger().prompts.contains(&Prompt::Say));
        assert_eq!(count::<SayCard>(&mut app), 0);
        frames(&mut app, 5);
        assert_eq!(count::<SayCard>(&mut app), 0);
    }

    #[test]
    fn continue_dismisses_the_say_once() {
        let mut app = say_app();
        let continue_button = the_one::<ContinueButton>(&mut app);
        app.world_mut().trigger(Activate {
            entity: continue_button,
        });
        assert_eq!(game(&app).outbox, [HomeAction::Dismiss(Prompt::Say)]);
        frames(&mut app, 5);
        assert_eq!(count::<SayCard>(&mut app), 0);
        assert_eq!(game(&app).log.commands.len(), 1);
    }

    /// `say_app` with the game's input focus and the buttons that hear a focused key.
    fn focused_say_app() -> App {
        let mut app = home_app_with(staged_save("say_people_win"));
        app.add_plugins((ButtonPlugin, InputFocusPlugin, InputDispatchPlugin));
        app.world_mut().spawn((Window::default(), PrimaryWindow));
        add_cards(&mut app);
        app.update();
        app
    }

    fn focused(app: &App) -> Option<Entity> {
        app.world().resource::<InputFocus>().get()
    }

    fn focus_visible(app: &App) -> bool {
        app.world().resource::<InputFocusVisible>().0
    }

    #[test]
    fn the_say_card_focuses_continue_and_enter_continues_once() {
        let mut app = focused_say_app();
        let continue_button = the_one::<ContinueButton>(&mut app);
        assert_eq!(focused(&app), Some(continue_button));
        assert!(focus_visible(&app));

        let tick = dismiss_the_say(&mut app);
        frames(&mut app, 5);
        assert_eq!(game(&app).log.commands, [dismissed_at(tick)]);
        assert_eq!(count::<SayCard>(&mut app), 0);
        // The same Enter does not reach the Bench panel's default button.
        assert_eq!(count::<BenchPanelCard>(&mut app), 1);
        assert_eq!(focused(&app), None);
        assert!(!focus_visible(&app));
    }

    #[test]
    fn space_still_runs_the_clock_while_continue_is_focused() {
        let mut app = focused_say_app();
        crate::home::input::add_input(&mut app);
        let continue_button = the_one::<ContinueButton>(&mut app);
        tap(&mut app, KeyCode::Space);
        assert_eq!(game(&app).speed, HomeSpeed::One);
        assert_eq!(count::<SayCard>(&mut app), 1);
        assert!(game(&app).log.commands.is_empty());
        assert_eq!(focused(&app), Some(continue_button));
        assert!(focus_visible(&app));
    }

    #[test]
    fn a_mouse_bound_action_still_runs_the_clock_while_continue_is_focused() {
        let mut app = focused_say_app();
        crate::home::input::add_input(&mut app);
        let continue_button = the_one::<ContinueButton>(&mut app);
        app.world_mut().write_message(Rebind {
            action: Action::HomePause,
            binding: Binding::Mouse(MouseButton::Back),
        });
        app.update();
        assert_eq!(game(&app).speed, HomeSpeed::Paused);
        assert_eq!(focused(&app), Some(continue_button));

        mouse(&mut app, MouseButton::Back, ButtonState::Pressed);
        app.update();
        assert_eq!(game(&app).speed, HomeSpeed::One);
        assert_eq!(count::<SayCard>(&mut app), 1);
        assert!(game(&app).log.commands.is_empty());
        assert_eq!(focused(&app), Some(continue_button));
        assert!(focus_visible(&app));
    }

    #[test]
    fn closing_the_say_card_leaves_a_focus_taken_elsewhere() {
        let mut app = focused_say_app();
        let continue_button = the_one::<ContinueButton>(&mut app);
        let holder = app.world_mut().spawn_empty().id();
        app.world_mut()
            .resource_mut::<InputFocus>()
            .set(holder, FocusCause::Navigated);
        app.world_mut().trigger(Activate {
            entity: continue_button,
        });
        app.update();
        assert_eq!(count::<SayCard>(&mut app), 0);
        assert_eq!(focused(&app), Some(holder));
        assert!(focus_visible(&app));
    }

    fn dismiss_the_say(app: &mut App) -> af_home::time::HomeTick {
        let tick = game(app).sim.tick();
        tap(app, KeyCode::Enter);
        tick
    }

    fn bench_option(app: &mut App, row: usize, pick: &Pick) -> Entity {
        let world = app.world_mut();
        world
            .query::<(Entity, &BenchOption)>()
            .iter(world)
            .find_map(|(entity, option)| {
                (option.row == row && option.pick == *pick).then_some(entity)
            })
            .unwrap()
    }

    fn dismissed_at(tick: af_home::time::HomeTick) -> HomeCommand {
        HomeCommand {
            tick,
            action: HomeAction::Dismiss(Prompt::Say),
        }
    }

    #[test]
    fn dismissing_the_say_opens_the_bench_panel_paused() {
        let mut app = say_app();
        app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::One;
        assert_eq!(count::<BenchPanelCard>(&mut app), 0);
        let tick = dismiss_the_say(&mut app);
        assert_eq!(count::<SayCard>(&mut app), 0);
        assert_eq!(count::<BenchPanelCard>(&mut app), 1);
        assert_eq!(game(&app).speed, HomeSpeed::Paused);
        frames(&mut app, 20);
        assert_eq!(game(&app).sim.tick(), tick);
        assert!(!game(&app).sim.ledger().prompts.contains(&Prompt::Say));
        assert_eq!(count::<BenchPanelCard>(&mut app), 1);

        // The speed keys do not start the clock while the panel is open: `=` is allowed after the
        // Say, and the panel pauses home again in the same frame.
        crate::home::input::add_input(&mut app);
        tap(&mut app, KeyCode::Equal);
        frames(&mut app, 20);
        assert_eq!(game(&app).speed, HomeSpeed::Paused);
        assert_eq!(game(&app).sim.tick(), tick);

        // Enter on the untouched panel presses "Assign both Benches": Bench 1 takes its first
        // job, and Bench 2 keeps its nets.
        tap(&mut app, KeyCode::Enter);
        app.update();
        assert_eq!(count::<BenchPanelCard>(&mut app), 0);
        let first_job = HomeCommand {
            tick,
            action: HomeAction::Assign {
                bench: BenchId(0),
                job: ready_fallow_trim(),
            },
        };
        assert_eq!(game(&app).log.commands, [dismissed_at(tick), first_job]);
        assert!(refusal(game(&app).sim.events()).is_none());
    }

    /// One press of Enter that is not let go: the system sends repeats for as long as it is held.
    fn hold_enter(app: &mut App, for_frames: u32) {
        key(app, KeyCode::Enter, ButtonState::Pressed);
        app.update();
        for _ in 0..for_frames {
            app.world_mut().write_message(KeyboardInput {
                key_code: KeyCode::Enter,
                logical_key: Key::Enter,
                state: ButtonState::Pressed,
                text: None,
                repeat: true,
                window: Entity::PLACEHOLDER,
            });
            app.update();
        }
    }

    #[test]
    fn an_enter_held_on_the_say_card_assigns_nothing() {
        let mut app = focused_say_app();
        let tick = game(&app).sim.tick();
        hold_enter(&mut app, 60);
        assert_eq!(count::<SayCard>(&mut app), 0);
        assert_eq!(count::<BenchPanelCard>(&mut app), 1);
        assert_eq!(game(&app).log.commands, [dismissed_at(tick)]);
        assert!(game(&app).outbox.is_empty());
    }

    #[test]
    fn the_picked_jobs_are_assigned_at_the_says_tick() {
        let mut app = say_app();
        let tick = dismiss_the_say(&mut app);
        let ready = Pick::Job(ready_fallow_trim());
        let option = bench_option(&mut app, 0, &ready);
        app.world_mut().trigger(Activate { entity: option });
        let option = bench_option(&mut app, 1, &Pick::Idle);
        app.world_mut().trigger(Activate { entity: option });
        app.update();
        let mut picked: Vec<(usize, Pick)> = {
            let world = app.world_mut();
            world
                .query::<(&BenchOption, &Skin)>()
                .iter(world)
                .filter(|(_, skin)| **skin == Skin::Card { chosen: true })
                .map(|(option, _)| (option.row, option.pick.clone()))
                .collect()
        };
        picked.sort_by_key(|(row, _)| *row);
        assert_eq!(picked, [(0, ready), (1, Pick::Idle)]);

        let assign = the_one::<AssignButton>(&mut app);
        app.world_mut().trigger(Activate { entity: assign });
        app.update();
        assert_eq!(count::<BenchPanelCard>(&mut app), 0);
        let at_tick = |action| HomeCommand { tick, action };
        assert_eq!(
            game(&app).log.commands,
            [
                dismissed_at(tick),
                at_tick(HomeAction::Assign {
                    bench: BenchId(0),
                    job: ready_fallow_trim(),
                }),
                at_tick(HomeAction::Stop { bench: BenchId(1) }),
            ]
        );
        let sim = &game(&app).sim;
        assert_eq!(sim.tick(), tick);
        assert!(af_home::testkit::refusal(sim.events()).is_none());
        let benches = sim.ledger().benches;
        assert!(benches[0].project.is_some() && benches[1].project.is_none());
    }

    /// The panel after the Say with Ready Fallow Trim picked for Bench 1, once `change` has moved
    /// the Month on under it, and Assign pressed.
    fn assign_after(change: impl FnOnce(&mut HomeState)) -> App {
        let mut app = say_app();
        dismiss_the_say(&mut app);
        frames(&mut app, 20);
        let sim = &game(&app).sim;
        let mut save = sim.save();
        change(&mut save.state);
        let moved = HomeSim::from_save(sim.data().clone(), save, sim.pack().cloned()).unwrap();
        app.world_mut().resource_mut::<HomeGame>().sim = moved;
        let assign = the_one::<AssignButton>(&mut app);
        app.world_mut().trigger(Activate { entity: assign });
        app.update();
        app
    }

    fn sent_jobs(app: &App) -> usize {
        let game = game(app);
        let logged = game.log.commands.iter().map(|command| &command.action);
        logged
            .chain(&game.outbox)
            .filter(|action| matches!(action, HomeAction::Assign { .. }))
            .count()
    }

    #[test]
    fn assign_on_jobs_that_have_changed_sends_nothing_and_shows_the_new_ones() {
        let mut app = assign_after(|state| {
            let JobChoice::ReadyUse { use_id } = ready_fallow_trim() else {
                panic!("Fallow Trim is a use to ready");
            };
            state.ledger.readied.insert(use_id);
        });

        assert_eq!(sent_jobs(&app), 0);
        assert_eq!(count::<BenchPanelCard>(&mut app), 1);
        let hint = "The jobs or prices have changed. Look again, then press Assign.";
        assert!(texts_under::<BenchPanelCard>(&mut app).contains(&hint.to_owned()));

        let assign = the_one::<AssignButton>(&mut app);
        app.world_mut().trigger(Activate { entity: assign });
        app.update();
        assert_eq!(count::<BenchPanelCard>(&mut app), 0);
        assert_eq!(sent_jobs(&app), 1, "the new default job");
    }

    #[test]
    fn assign_on_an_unchanged_month_sends_the_job() {
        let mut app = assign_after(|_| {});

        assert_eq!(count::<BenchPanelCard>(&mut app), 0);
        assert_eq!(sent_jobs(&app), 1);
    }

    #[test]
    fn a_job_the_purse_can_no_longer_pay_for_leaves_the_panel_open() {
        let mut app = panel_without_a_free_job();
        let storm_salt = Pick::Job(JobChoice::Research {
            discovery: "PLA-2d".to_owned(),
        });
        let option = bench_option(&mut app, 0, &storm_salt);
        app.world_mut().trigger(Activate { entity: option });
        frames(&mut app, 20);
        let sim = &game(&app).sim;
        let mut save = sim.save();
        save.state.ledger.aether = 0;
        let poor = HomeSim::from_save(sim.data().clone(), save, sim.pack().cloned()).unwrap();
        app.world_mut().resource_mut::<HomeGame>().sim = poor;

        let assign = the_one::<AssignButton>(&mut app);
        app.world_mut().trigger(Activate { entity: assign });
        app.update();

        assert_eq!(count::<BenchPanelCard>(&mut app), 1);
        assert_eq!(sent_jobs(&app), 0);
        let notice = the_one::<HomeNotice>(&mut app);
        assert_eq!(
            app.world().get::<Text>(notice).unwrap().0,
            "Not enough Aether"
        );
    }

    #[test]
    fn escape_closes_the_bench_panel_with_no_commands() {
        let mut app = say_app();
        let tick = dismiss_the_say(&mut app);
        let option = bench_option(&mut app, 1, &Pick::Idle);
        app.world_mut().trigger(Activate { entity: option });
        tap(&mut app, KeyCode::Escape);
        frames(&mut app, 5);
        assert_eq!(count::<BenchPanelCard>(&mut app), 0);
        assert_eq!(game(&app).log.commands, [dismissed_at(tick)]);
        assert!(game(&app).sim.ledger().benches[1].project.is_some());
    }

    fn say_app_with_the_library() -> App {
        let mut app = home_app_with(staged_save("say_people_win"));
        add_cards(&mut app);
        mount_library(&mut app);
        app.update();
        app
    }

    fn open_the_library(app: &mut App) {
        app.world_mut().trigger(OpenLibrary { card: None });
        app.update();
        assert_eq!(count::<LibraryPanel>(app), 1);
    }

    #[test]
    fn escape_closes_the_bench_panel_opened_over_the_library_first() {
        let mut app = say_app_with_the_library();
        open_the_library(&mut app);
        dismiss_the_say(&mut app);
        assert_eq!(count::<BenchPanelCard>(&mut app), 1);

        tap(&mut app, KeyCode::Escape);
        assert_eq!(count::<BenchPanelCard>(&mut app), 0);
        assert_eq!(count::<LibraryPanel>(&mut app), 1);

        tap(&mut app, KeyCode::Escape);
        assert_eq!(count::<LibraryPanel>(&mut app), 0);
    }

    #[test]
    fn escape_closes_the_library_opened_over_the_bench_panel_first() {
        let mut app = say_app_with_the_library();
        dismiss_the_say(&mut app);
        assert_eq!(count::<BenchPanelCard>(&mut app), 1);
        open_the_library(&mut app);

        tap(&mut app, KeyCode::Escape);
        assert_eq!(count::<LibraryPanel>(&mut app), 0);
        assert_eq!(count::<BenchPanelCard>(&mut app), 1);

        tap(&mut app, KeyCode::Escape);
        assert_eq!(count::<BenchPanelCard>(&mut app), 0);
    }

    /// Home with the cards mounted, run live from `sim` over the dusk of `day`.
    fn app_over_the_dusk_of(sim: HomeSim, day: af_home::time::Day) -> App {
        let mut app = home_app_with(sim);
        add_cards(&mut app);
        app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::One;
        reach_tick(&mut app, dusk_of(day) + 1);
        frames(&mut app, 2);
        app
    }

    /// Day 16 on `pack` after the People Say, run to the dusk of `day`. The events on the way get
    /// their quiet answers, as in every run here that passes the dawn of day 19.
    fn after_the_say_at_dusk(pack: Option<SlicePack>, day: af_home::time::Day) -> HomeSim {
        let mut sim = day16(pack);
        run_quietly_to_tick(&mut sim, dusk_of(day));
        sim
    }

    /// Sends the open event card its quiet answer, as a press on the card does.
    fn answer_the_event_quietly(app: &mut App) {
        let mut game = app.world_mut().resource_mut::<HomeGame>();
        let answer = quiet_answer(&game.sim).expect("an event card is open");
        game.outbox.push(answer);
    }

    fn assign_on(sim: &mut HomeSim, bench: BenchId, job: JobChoice) {
        assert_eq!(refusal(&act(sim, HomeAction::Assign { bench, job })), None);
    }

    fn ready_fallow_trim() -> JobChoice {
        JobChoice::ReadyUse {
            use_id: "PLA-2c.Planet".into(),
        }
    }

    /// The Say waiting at `tick` of day 20 with both Benches busy: Bench 2's nets round ends at that
    /// day's dusk, Bench 1's use a day later. Play leaves Bench 1 idle at the Say, so the Say is
    /// opened again here.
    fn at_the_say_with_both_benches_busy(tick: af_home::time::HomeTick) -> HomeSim {
        let mut sim = after_the_say_at_dusk(None, 16);
        run_to_tick(&mut sim, dusk_of(16) + 1);
        assign_on(&mut sim, BenchId(0), ready_fallow_trim()); // 5 bench-days: the dusk of day 21
        run_quietly_to_tick(&mut sim, tick);
        let mut state = state_of(&sim);
        state.ledger.prompts.push(Prompt::Say);
        from_state(sim.data().clone(), sim.setup().clone(), state)
    }

    /// Home running at the Say that `sim` waits on, its Say card open.
    fn running_say_app(sim: HomeSim) -> App {
        let mut app = home_app_with(sim);
        add_cards(&mut app);
        app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::One;
        app.update();
        assert_eq!(count::<SayCard>(&mut app), 1);
        app
    }

    fn assert_the_bench_panel_is_titled(app: &mut App, title: &str) {
        assert_eq!(count::<BenchPanelCard>(app), 1);
        let lines = texts_under::<BenchPanelCard>(app);
        assert!(lines.iter().any(|line| line == title), "{lines:?}");
    }

    #[test]
    fn dismissing_the_say_with_both_benches_busy_opens_the_bench_panel_at_the_first_jobs_end() {
        // Owner decision 2026-12-16 (R-LOOK-8)
        let mut app = running_say_app(at_the_say_with_both_benches_busy(dusk_of(20) - 2));
        let tick = dismiss_the_say(&mut app);
        assert_eq!(count::<SayCard>(&mut app), 0);
        reach_tick(&mut app, dusk_of(20));
        assert_eq!(count::<BenchPanelCard>(&mut app), 0);
        assert_eq!(game(&app).speed, HomeSpeed::One);
        assert_eq!(game(&app).log.commands, [dismissed_at(tick)]);

        reach_tick(&mut app, dusk_of(20) + 1);
        assert_the_bench_panel_is_titled(&mut app, "Bench 2 is free");
        assert_eq!(game(&app).speed, HomeSpeed::Paused);
    }

    #[test]
    fn a_job_ending_on_the_tick_the_say_is_dismissed_opens_the_bench_panel() {
        let mut app = running_say_app(at_the_say_with_both_benches_busy(dusk_of(20)));
        let tick = dismiss_the_say(&mut app);
        assert_eq!(count::<BenchPanelCard>(&mut app), 0);

        reach_tick(&mut app, tick + 1);
        assert_the_bench_panel_is_titled(&mut app, "Bench 2 is free");
        assert_eq!(game(&app).log.commands, [dismissed_at(tick)]);
    }

    #[test]
    fn dismissing_the_say_with_one_bench_idle_names_it_on_the_bench_panel() {
        let mut app = running_say_app(staged_save("say_people_win")); // Bench 2 mends its nets
        dismiss_the_say(&mut app);
        assert_the_bench_panel_is_titled(&mut app, "Bench 1 is free");
        assert_eq!(game(&app).speed, HomeSpeed::Paused);
    }

    #[test]
    fn the_bench_panel_reopens_paused_when_bench_2s_nets_round_ends_and_readies_a_use() {
        // Owner decision 2026-12-15 (R-HALL)
        let mut app = app_over_the_dusk_of(after_the_say_at_dusk(None, 20), 20);
        let tick = dusk_of(20) + 1;
        assert_eq!(count::<BenchPanelCard>(&mut app), 1);
        assert_eq!(game(&app).speed, HomeSpeed::Paused);
        frames(&mut app, 20);
        assert_eq!(game(&app).sim.tick(), tick);
        assert_eq!(count::<BenchPanelCard>(&mut app), 1);

        let option = bench_option(&mut app, 0, &Pick::Idle);
        app.world_mut().trigger(Activate { entity: option });
        let option = bench_option(&mut app, 1, &Pick::Job(ready_fallow_trim()));
        app.world_mut().trigger(Activate { entity: option });
        tap(&mut app, KeyCode::Enter);
        app.update();
        assert_eq!(count::<BenchPanelCard>(&mut app), 0);
        assert_eq!(
            game(&app).log.commands,
            [HomeCommand {
                tick,
                action: HomeAction::Assign {
                    bench: BenchId(1),
                    job: ready_fallow_trim(),
                },
            }]
        );
        assert!(refusal(game(&app).sim.events()).is_none());
        assert!(game(&app).sim.ledger().benches[1].project.is_some());
    }

    #[test]
    fn a_job_clicked_for_bench_2_is_taken_from_bench_1_and_assign_is_not_refused() {
        let mut app = app_over_the_dusk_of(after_the_say_at_dusk(None, 20), 20);
        let option = bench_option(&mut app, 1, &Pick::Job(ready_fallow_trim()));
        app.world_mut().trigger(Activate { entity: option });
        tap(&mut app, KeyCode::Enter);
        app.update();

        let jobs: Vec<(BenchId, JobChoice)> = game(&app)
            .log
            .commands
            .iter()
            .filter_map(|command| match &command.action {
                HomeAction::Assign { bench, job } => Some((*bench, job.clone())),
                _ => None,
            })
            .collect();
        assert_eq!(jobs.len(), 2, "{jobs:?}");
        assert_eq!(jobs[1], (BenchId(1), ready_fallow_trim()));
        assert_ne!(jobs[0].1, ready_fallow_trim());
        assert!(refusal(game(&app).sim.events()).is_none());
    }

    #[test]
    fn the_bench_panel_that_reopens_by_itself_stays_minimized_or_hidden() {
        for away in [Showing::Minimized, Showing::Hidden] {
            let mut app = app_over_the_dusk_of(after_the_say_at_dusk(None, 20), 20);
            add_ui_toggle(&mut app);
            app.update();
            put_away(&mut app, "bench_panel", away);

            let option = bench_option(&mut app, 0, &Pick::Idle);
            app.world_mut().trigger(Activate { entity: option });
            let option = bench_option(&mut app, 1, &Pick::Job(ready_fallow_trim()));
            app.world_mut().trigger(Activate { entity: option });
            let assign = the_one::<AssignButton>(&mut app);
            app.world_mut().trigger(Activate { entity: assign });
            app.update();
            assert_eq!(count::<BenchPanelCard>(&mut app), 0);

            app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::One;
            reach_tick(&mut app, dawn_of(24) + 1);
            answer_the_event_quietly(&mut app);
            reach_tick(&mut app, dusk_of(25) + 1); // Fallow Trim takes 5 bench-days
            frames(&mut app, 2);
            assert_eq!(count::<BenchPanelCard>(&mut app), 1);
            assert_eq!(showing(&mut app, "bench_panel"), away);
            assert_eq!(game(&app).speed, HomeSpeed::Paused);
        }
    }

    #[test]
    fn a_click_on_the_case_shows_a_put_away_tender_card_in_full() {
        let mut app = tender_app(staged_at(dusk_of(10) + 1));
        add_ui_toggle(&mut app);
        open_card(&mut app);
        let card = the_one::<TenderCard>(&mut app);
        for away in [Showing::Minimized, Showing::Hidden] {
            put_away(&mut app, "tender", away);
            open_card(&mut app);
            assert_eq!(showing(&mut app, "tender"), Showing::InFull);
            assert_eq!(the_one::<TenderCard>(&mut app), card);
        }
    }

    #[test]
    fn a_fly_to_the_lamp_shows_a_put_away_free_use_panel_in_full() {
        let mut app = free_use_app(free_use_sim());
        add_ui_toggle(&mut app);
        app.update();
        for away in [Showing::Minimized, Showing::Hidden] {
            put_away(&mut app, "free_use", away);
            let table = &app.world().resource::<HomeLook>().table;
            let to_the_lamp = fly_to(table, Place::CovenantLamp);
            app.world_mut().write_message(to_the_lamp);
            frames(&mut app, 2);
            assert_eq!(showing(&mut app, "free_use"), Showing::InFull);
        }
    }

    #[test]
    fn escape_skips_a_put_away_bench_panel_and_closes_the_library_under_it() {
        for away in [Showing::Minimized, Showing::Hidden] {
            let mut app = say_app_with_the_library();
            add_ui_toggle(&mut app);
            open_the_library(&mut app);
            dismiss_the_say(&mut app);
            put_away(&mut app, "bench_panel", away);

            tap(&mut app, KeyCode::Escape);
            assert_eq!(count::<LibraryPanel>(&mut app), 0);
            assert_eq!(count::<BenchPanelCard>(&mut app), 1);

            tap(&mut app, KeyCode::Escape);
            assert_eq!(count::<BenchPanelCard>(&mut app), 1);
            assert_eq!(showing(&mut app, "bench_panel"), away);
        }
    }

    #[test]
    fn a_reopened_bench_panel_closed_with_escape_stays_closed() {
        let mut app = app_over_the_dusk_of(after_the_say_at_dusk(None, 20), 20);
        tap(&mut app, KeyCode::Escape);
        assert_eq!(count::<BenchPanelCard>(&mut app), 0);
        app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::One;
        reach_tick(&mut app, dawn_of(21) + 1);
        assert_eq!(count::<BenchPanelCard>(&mut app), 0);
        assert!(game(&app).log.commands.is_empty());
    }

    #[test]
    fn two_jobs_ending_at_one_dusk_reopen_one_bench_panel() {
        let mut sim = day16(Some(test_pack()));
        ask(&mut sim, "weather"); // 10 bench-days: ends at the dusk of day 25
        run_quietly_to_tick(&mut sim, dusk_of(20) + 1);
        assign_on(&mut sim, BenchId(1), ready_fallow_trim()); // 5 bench-days: the same dusk
        run_quietly_to_tick(&mut sim, dusk_of(25));
        let mut app = app_over_the_dusk_of(sim, 25);
        assert_eq!(count::<BenchPanelCard>(&mut app), 1);
        let lines = texts_under::<BenchPanelCard>(&mut app);
        assert!(lines.iter().any(|line| line == "Both Benches are free"));
        tap(&mut app, KeyCode::Escape);
        frames(&mut app, 5);
        assert_eq!(count::<BenchPanelCard>(&mut app), 0);
    }

    #[test]
    fn jobs_ending_before_day_16_open_no_bench_panel() {
        // Long Count and the first nets round both end at the dusk of day 10.
        let mut app = app_over_the_dusk_of(staged_at(dusk_of(10)), 10);
        assert_eq!(count::<BenchPanelCard>(&mut app), 0);
        assert_eq!(count::<TenderCard>(&mut app), 1);
    }

    #[test]
    fn stopping_a_bench_opens_no_bench_panel() {
        let mut app = home_app_with(day16(None));
        add_cards(&mut app);
        app.world_mut()
            .resource_mut::<HomeGame>()
            .outbox
            .push(HomeAction::Stop { bench: BenchId(1) });
        frames(&mut app, 3);
        assert_eq!(game(&app).sim.ledger().benches[1].project, None);
        assert_eq!(count::<BenchPanelCard>(&mut app), 0);
    }

    #[test]
    fn the_free_use_panel_steps_back_while_the_bench_panel_is_open() {
        // The lamp goes out at the dawn of day 31; Bench 2's nets round ends at its dusk.
        let mut sim = home();
        to_covenant(&mut sim, Area::People, close(Faction::Tidewardens));
        run_quietly_to_tick(&mut sim, dawn_of(22));
        assign_on(&mut sim, BenchId(1), JobChoice::MendingNets);
        run_quietly_to_tick(&mut sim, dusk_of(31));
        assert!(free_use_open(&sim));
        let mut app = app_over_the_dusk_of(sim, 31);
        assert_eq!(count::<BenchPanelCard>(&mut app), 1);
        assert_eq!(count::<FreeUsePanel>(&mut app), 0);
        tap(&mut app, KeyCode::Escape);
        frames(&mut app, 2);
        assert_eq!(count::<BenchPanelCard>(&mut app), 0);
        assert_eq!(count::<FreeUsePanel>(&mut app), 1);
    }

    fn pick_the_planet(app: &mut App) {
        let planet = seal(app, Area::Planet);
        app.world_mut().trigger(Activate { entity: planet });
        app.update();
    }

    #[test]
    fn enter_confirms_the_picked_seal_and_not_before() {
        let mut app = tender_app(staged_at(dusk_of(10) + 1));
        open_card(&mut app);
        tap(&mut app, KeyCode::Enter);
        assert!(game(&app).outbox.is_empty());
        assert_eq!(cards(&mut app).len(), 1);

        pick_the_planet(&mut app);
        tap(&mut app, KeyCode::Enter);
        app.update();
        assert!(cards(&mut app).is_empty());
        assert_eq!(
            game(&app).sim.ledger().discoveries["PLA-2c"],
            DiscoveryState::Sealed
        );
    }

    #[test]
    fn enter_files_no_tender_while_the_card_is_minimized_or_hidden() {
        for away in [Showing::Minimized, Showing::Hidden] {
            let mut app = tender_app(staged_at(dusk_of(10) + 1));
            add_ui_toggle(&mut app);
            open_card(&mut app);
            pick_the_planet(&mut app);
            put_away(&mut app, "tender", away);

            tap(&mut app, KeyCode::Enter);
            app.update();
            assert_eq!(cards(&mut app).len(), 1);

            open_card(&mut app);
            tap(&mut app, KeyCode::Enter);
            app.update();
            assert!(cards(&mut app).is_empty());
        }
    }

    #[test]
    fn enter_files_no_tender_while_f1_hides_the_card() {
        let mut app = tender_app(staged_at(dusk_of(10) + 1));
        add_ui_toggle(&mut app);
        open_card(&mut app);
        pick_the_planet(&mut app);

        tap(&mut app, KeyCode::F1);
        tap(&mut app, KeyCode::Enter);
        app.update();
        assert_eq!(cards(&mut app).len(), 1);
        assert_ne!(
            game(&app).sim.ledger().discoveries["PLA-2c"],
            DiscoveryState::Sealed
        );

        tap(&mut app, KeyCode::F1);
        tap(&mut app, KeyCode::Enter);
        app.update();
        assert!(cards(&mut app).is_empty());
        assert_eq!(
            game(&app).sim.ledger().discoveries["PLA-2c"],
            DiscoveryState::Sealed
        );
    }

    fn free_use_app(sim: HomeSim) -> App {
        let mut app = home_app_with(sim);
        add_cards(&mut app);
        app.update();
        app
    }

    /// The descendants of the one `C` root, depth first in child order: the order they show in.
    fn parts_of<C: Component>(app: &mut App) -> Vec<Entity> {
        fn walk(world: &World, entity: Entity, found: &mut Vec<Entity>) {
            for child in world.get::<Children>(entity).into_iter().flatten() {
                found.push(*child);
                walk(world, *child, found);
            }
        }
        let root = the_one::<C>(app);
        let mut found = Vec::new();
        walk(app.world(), root, &mut found);
        found
    }

    /// The free-use buttons under the one `C` root in the order they show, with their use ids.
    fn free_use_buttons_of<C: Component>(app: &mut App) -> Vec<(Entity, String)> {
        let parts = parts_of::<C>(app);
        let world = app.world();
        parts
            .into_iter()
            .filter_map(|entity| {
                let button = world.get::<FreeUseButton>(entity)?;
                Some((entity, button.0.clone()))
            })
            .collect()
    }

    /// The free-use panel's buttons in the order they show, with their use ids.
    fn free_use_buttons(app: &mut App) -> Vec<(Entity, String)> {
        free_use_buttons_of::<FreeUsePanel>(app)
    }

    fn panel_texts(app: &mut App) -> Vec<String> {
        let parts = parts_of::<FreeUsePanel>(app);
        let world = app.world();
        parts
            .into_iter()
            .filter_map(|entity| world.get::<Text>(entity).map(|text| text.0.clone()))
            .collect()
    }

    fn ids(buttons: &[(Entity, String)]) -> Vec<&str> {
        buttons.iter().map(|(_, id)| id.as_str()).collect()
    }

    /// As a new window it would jump before one that the player opened over it.
    #[test]
    fn a_free_use_panel_with_new_rows_stays_the_same_window() {
        let mut app = free_use_app(free_use_sim());
        let panel = the_one::<FreeUsePanel>(&mut app);
        let world = app.world_mut();
        world.get_mut::<FreeUseRows>(panel).unwrap().0.pop();

        frames(&mut app, 2);

        assert_eq!(the_one::<FreeUsePanel>(&mut app), panel);
        let buttons = free_use_buttons(&mut app);
        assert_eq!(ids(&buttons), ["PLA-2c.People", "PLA-2c.Planet"]);
    }

    #[test]
    fn the_free_use_panel_lists_both_buttons_in_order() {
        let mut app = free_use_app(free_use_sim());
        assert_eq!(count::<FreeUsePanel>(&mut app), 1);
        let buttons = free_use_buttons(&mut app);
        assert_eq!(ids(&buttons), ["PLA-2c.People", "PLA-2c.Planet"]);
        let texts = panel_texts(&mut app);
        for words in [
            "Free use",
            "Build Season Board",
            "free (readied)",
            "Build Fallow Trim",
            "100 Aether",
            "Hearth +1, Guard -1, Aether +3 a day. No Mark.",
            "Built at once. Gains at half, rounded down; losses in full.",
            "Later",
        ] {
            assert!(texts.iter().any(|text| text == words), "{words}: {texts:?}");
        }
        assert!(!texts.iter().any(|text| text == "Not enough Aether"));
    }

    #[test]
    fn pressing_a_free_use_button_pushes_build_use() {
        let mut app = free_use_app(free_use_sim());
        let purse = game(&app).sim.ledger().aether;
        let (first, _) = free_use_buttons(&mut app)[0].clone();
        app.world_mut().trigger(Activate { entity: first });
        app.world_mut().trigger(Activate { entity: first });
        assert_eq!(
            game(&app).outbox,
            [HomeAction::BuildUse {
                use_id: "PLA-2c.People".into()
            }]
        );
        frames(&mut app, 5);
        let sim = &game(&app).sim;
        assert!(af_home::testkit::refusal(sim.events()).is_none());
        assert!(
            sim.ledger()
                .built
                .iter()
                .any(|built| built.use_id == "PLA-2c.People")
        );
        assert_eq!(sim.ledger().aether, purse, "a readied use is free");
        assert_eq!(ids(&free_use_buttons(&mut app)), ["PLA-2c.Planet"]);
    }

    #[test]
    fn a_button_the_purse_cannot_pay_for_does_nothing() {
        let sim = free_use_sim();
        let mut state = state_of(&sim);
        state.ledger.aether = aether(100) - 1;
        let short = from_state(sim.data().clone(), sim.setup().clone(), state);
        let mut app = free_use_app(short);
        let buttons = free_use_buttons(&mut app);
        let (trim, _) = buttons[1].clone();
        assert!(app.world().get::<InteractionDisabled>(trim).is_some());
        assert!(
            app.world()
                .get::<InteractionDisabled>(buttons[0].0)
                .is_none()
        );
        assert!(
            panel_texts(&mut app)
                .iter()
                .any(|text| text == "Not enough Aether")
        );
        app.world_mut().trigger(Activate { entity: trim });
        assert!(game(&app).outbox.is_empty());
    }

    #[test]
    fn later_puts_the_panel_aside_until_a_fly_to_the_lamp() {
        let mut app = free_use_app(free_use_sim());
        let later = the_one::<LaterButton>(&mut app);
        app.world_mut().trigger(Activate { entity: later });
        frames(&mut app, 3);
        assert_eq!(count::<FreeUsePanel>(&mut app), 0);
        assert!(game(&app).sim.ledger().prompts.contains(&Prompt::FreeUse));
        assert!(game(&app).outbox.is_empty());

        let table = &app.world().resource::<HomeLook>().table;
        let to_the_lamp = fly_to(table, Place::CovenantLamp);
        app.world_mut().write_message(to_the_lamp);
        frames(&mut app, 2);
        assert_eq!(count::<FreeUsePanel>(&mut app), 1);
    }

    #[test]
    fn the_close_dialog_carries_the_free_use_rows_without_later() {
        let mut app = free_use_app(close_sim());
        assert_eq!(count::<FreeUsePanel>(&mut app), 0);
        assert_eq!(count::<CloseDialog>(&mut app), 1);
        assert_eq!(
            ids(&free_use_buttons_of::<CloseDialog>(&mut app)),
            ["PLA-2c.People", "PLA-2c.Planet"]
        );
        let texts = texts_under::<CloseDialog>(&mut app);
        assert_eq!(texts.first().map(String::as_str), Some("The Month closes"));
        assert_eq!(texts.last().map(String::as_str), Some("Close the Month"));
        assert!(!texts.iter().any(|text| text == "Later"), "{texts:?}");

        // A build moves Fallow Trim up to the first row, and the dialog stays.
        let (board, _) = free_use_buttons_of::<CloseDialog>(&mut app)[0].clone();
        app.world_mut().trigger(Activate { entity: board });
        frames(&mut app, 3);
        assert_eq!(
            ids(&free_use_buttons_of::<CloseDialog>(&mut app)),
            ["PLA-2c.Planet"]
        );
        assert_eq!(count::<CloseDialog>(&mut app), 1);
    }

    fn the_rect<C: Component>(app: &mut App) -> Rect {
        let entity = the_one::<C>(app);
        rect_of(app, entity)
    }

    fn rect_of(app: &App, entity: Entity) -> Rect {
        let world = app.world();
        let size = world.get::<ComputedNode>(entity).unwrap().size();
        let centre = world.get::<UiGlobalTransform>(entity).unwrap().translation;
        Rect::from_center_size(centre, size)
    }

    #[test]
    fn a_drag_of_the_close_dialogs_title_moves_nothing() {
        let mut app = home_app_mounting(close_sim(), |app| {
            ui_fixtures::add_ui_layout(app);
            add_widgets(app);
        });
        add_cards(&mut app);
        let screen = open_the_screen(&mut app);
        load_theme_fonts(&mut app);
        frames(&mut app, 3);
        let before = the_rect::<CloseDialog>(&mut app);
        let on_the_title = Vec2::new(before.center().x, before.min.y + DIALOG_INSET_PX + 10.0);
        drag(&mut app, screen, on_the_title, Vec2::new(200.0, 100.0));
        assert_eq!(the_rect::<CloseDialog>(&mut app), before);
    }

    fn assert_movable<C: Component>(app: &mut App) {
        let card = the_one::<C>(app);
        assert!(app.world().get::<Draggable>(card).is_some());
        assert!(app.world().get::<GlobalZIndex>(card).unwrap().0 < MODAL_LAYER);
        header_of(app, card);
    }

    fn assert_modal<C: Component>(app: &mut App) {
        let card = the_one::<C>(app);
        let world = app.world();
        assert!(world.get::<Draggable>(card).is_none());
        assert_eq!(
            world.get::<GlobalZIndex>(card),
            Some(&GlobalZIndex(MODAL_LAYER))
        );
    }

    #[test]
    fn only_the_cards_that_leave_home_open_to_other_orders_can_be_moved() {
        let mut tender = tender_app(staged_at(dusk_of(10) + 1));
        open_card(&mut tender);
        assert_movable::<TenderCard>(&mut tender);
        assert_movable::<FreeUsePanel>(&mut free_use_app(free_use_sim()));

        let mut say = say_app();
        assert_modal::<SayCard>(&mut say);
        dismiss_the_say(&mut say);
        assert_movable::<BenchPanelCard>(&mut say);

        assert_modal::<CloseDialog>(&mut free_use_app(close_sim()));
        assert_modal::<StoryBox>(&mut call_app());
    }

    #[test]
    fn each_build_recentres_the_month_without_putting_close_under_the_pointer() {
        for (size, scale) in ui_fixtures::WINDOW_VIEWS {
            for first in [0, 1] {
                let mut app = card_layout(close_sim(), size, scale);
                add_cards(&mut app);
                frames(&mut app, 3);
                let mut panel = the_rect::<CloseDialog>(&mut app);
                for (index, remaining, y) in [(first, 1, 256.), (0, 0, 318.)] {
                    let rows = free_use_buttons_of::<CloseDialog>(&mut app);
                    assert_eq!(rows.len(), remaining + 1);
                    let entity = rows[index].0;
                    let pressed = rect_of(&app, entity);
                    if size == ui_fixtures::SCREEN && first == 0 {
                        assert!(pressed.contains(Vec2::new(640., y)), "{pressed:?}");
                    }
                    assert!(panel.center().distance(size.as_vec2() / 2.) <= EDGE_TOLERANCE_PX);
                    assert!((panel.width() - 520. * scale).abs() <= EDGE_TOLERANCE_PX);
                    app.world_mut().trigger(Activate { entity });
                    frames(&mut app, 3);
                    assert_eq!(
                        free_use_buttons_of::<CloseDialog>(&mut app).len(),
                        remaining
                    );
                    let next = the_rect::<CloseDialog>(&mut app);
                    assert!(next.height() < panel.height());
                    assert!(next.center().distance(size.as_vec2() / 2.) <= EDGE_TOLERANCE_PX);
                    panel = next;
                    let close = the_one::<CloseMonthButton>(&mut app);
                    assert!(app.world().get::<DefaultButton>(close).is_none());
                    let close = rect_of(&app, close);
                    assert!(
                        pressed.max.y < close.min.y,
                        "{size:?} {pressed:?} {close:?}"
                    );
                    if size == ui_fixtures::SCREEN && remaining == 0 {
                        assert!(close.contains(Vec2::new(640., 395.)));
                        assert!((panel.height() - 162.).abs() <= EDGE_TOLERANCE_PX);
                    }
                }
            }
        }
    }

    #[test]
    fn close_the_month_pushes_close_month_and_shows_the_summary() {
        let mut app = free_use_app(close_sim());
        assert_eq!(count::<SummaryDialog>(&mut app), 0);
        let close = the_one::<CloseMonthButton>(&mut app);
        app.world_mut().trigger(Activate { entity: close });
        app.world_mut().trigger(Activate { entity: close });
        assert_eq!(game(&app).outbox, [HomeAction::CloseMonth]);

        // Paused at the close, the held apply closes the Month at once.
        app.update();
        let sim = &game(&app).sim;
        assert!(sim.ledger().closed);
        assert!(sim.events().contains(&HomeEvent::MonthClosed));
        app.update();
        assert_eq!(count::<CloseDialog>(&mut app), 0);
        assert_eq!(count::<SummaryDialog>(&mut app), 1);
        let texts = texts_under::<SummaryDialog>(&mut app);
        for words in [
            "The Say: Long Count, named for Science (Tidewardens)",
            "Measure, Day 1, Day 46",
            "Aims",
            "Hearth 58 or more: 57, missed",
            "Guard 60 or more: 61, met",
            // The staged save has paid the 120 of the quiet answers (V2 L1570 to L1576).
            "800 Aether in the purse: 945, met",
            "Aether: 945",
            "A question asked and answered: missed",
            "Age seed: 0x0000000000000001",
        ] {
            assert!(texts.iter().any(|text| text == words), "{words}: {texts:?}");
        }
        assert_eq!(texts.last().map(String::as_str), Some("Start a new Month"));
    }

    /// What the filing toasts up now say, one entry per toast.
    fn toast_lines(app: &mut App) -> Vec<String> {
        let mut toasts = app
            .world_mut()
            .query_filtered::<&Children, With<FiledToast>>();
        let world = app.world();
        toasts
            .iter(world)
            .flat_map(|children| children.iter())
            .filter_map(|child| world.get::<Text>(child).map(|text| text.0.clone()))
            .collect()
    }

    /// Runs Home at speed One from `sim` until the dawn of day 11 has run, with the toast mounted.
    fn through_the_dawn_of_day_eleven(sim: HomeSim) -> App {
        assert_eq!(sim.tick(), dawn_of(11) - 1);
        let mut app = tender_app(sim);
        assert!(toast_lines(&mut app).is_empty());
        app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::One;
        reach_tick(&mut app, dawn_of(11) + 1);
        assert_eq!(game(&app).sim.ledger().tenders.len(), 2);
        app
    }

    #[test]
    fn the_rivals_tender_shows_its_line_for_ten_seconds_and_the_clock_runs_on() {
        let mut sim = staged_at(dusk_of(10) + 1);
        let filed = act(&mut sim, HomeAction::FileTender { area: Area::Planet });
        assert_eq!(refusal(&filed), None);
        run_to_tick(&mut sim, dawn_of(11) - 1);
        assert_eq!(sim.ledger().tenders.len(), 1);
        let mut app = through_the_dawn_of_day_eleven(sim);
        assert_eq!(
            toast_lines(&mut app),
            ["Ironcrown files a rival Tender: Long Count for People, Season Board."]
        );
        assert_eq!(game(&app).speed, HomeSpeed::One);

        // Real time, not the Home clock: up after 5 s more, down by 10 s from its first frame.
        *app.world_mut().resource_mut::<TimeUpdateStrategy>() =
            TimeUpdateStrategy::ManualDuration(Duration::from_secs(5));
        app.update();
        assert_eq!(toast_lines(&mut app).len(), 1);
        app.update();
        assert!(toast_lines(&mut app).is_empty());
        assert_eq!(game(&app).speed, HomeSpeed::One);
    }

    #[test]
    fn an_idle_finder_hears_the_keepers_and_then_the_rival_on_one_toast() {
        let sim = staged_at(dawn_of(11) - 1);
        assert!(sim.ledger().prompts.contains(&Prompt::Tender));
        assert!(sim.ledger().tenders.is_empty());
        let mut app = through_the_dawn_of_day_eleven(sim);
        assert!(game(&app).sim.ledger().tenders[0].by_keepers);
        assert_eq!(
            toast_lines(&mut app),
            [concat!(
                "No Tender came down by dawn. The Keepers file Planet for the Tidewardens.\n",
                "Ironcrown files a rival Tender: Long Count for People, Season Board."
            )]
        );
    }

    #[test]
    fn the_players_own_filing_shows_no_toast() {
        let mut app = tender_app(staged_at(dusk_of(10) + 1));
        app.world_mut()
            .resource_mut::<HomeGame>()
            .outbox
            .push(HomeAction::FileTender { area: Area::Planet });
        frames(&mut app, 5);
        assert_eq!(game(&app).sim.ledger().tenders.len(), 1);
        assert!(toast_lines(&mut app).is_empty());
    }

    /// Home loaded from the staged save `call_planet`: the Call open at the dawn of day 15, the
    /// clock paused as a load leaves it, Nadia's box opened by the first update.
    fn call_app() -> App {
        let sim = staged_save("call_planet");
        assert_eq!(sim.ledger().prompts, [Prompt::Call]);
        let mut app = home_app_with(sim);
        add_cards(&mut app);
        app.update();
        app
    }

    /// The texts of every node under the one `C` root, in child order.
    fn texts_under<C: Component>(app: &mut App) -> Vec<String> {
        let root = the_one::<C>(app);
        let world = app.world_mut();
        let mut children = world.query::<&Children>();
        let mut texts = world.query::<&Text>();
        let (children, texts) = (children.query(world), texts.query(world));
        children
            .iter_descendants_depth_first(root)
            .filter_map(|entity| texts.get(entity).ok())
            .map(|text| text.0.clone())
            .collect()
    }

    fn go_to_weighings(app: &App) -> usize {
        let logged = game(app)
            .log
            .commands
            .iter()
            .filter(|command| command.action == HomeAction::GoToWeighing);
        let queued = game(app)
            .outbox
            .iter()
            .filter(|action| **action == HomeAction::GoToWeighing);
        logged.count() + queued.count()
    }

    #[test]
    fn the_call_shows_nadia_then_the_banner() {
        let mut app = call_app();
        assert_eq!(count::<StoryBox>(&mut app), 1);
        assert_eq!(count::<CallBanner>(&mut app), 0);
        let nadia = app
            .world()
            .resource::<HomeLook>()
            .text
            .line("nadia")
            .to_owned();
        assert_eq!(
            texts_under::<StoryBox>(&mut app),
            [nadia, "Continue".to_owned()]
        );

        tap(&mut app, KeyCode::Enter);
        assert_eq!(count::<StoryBox>(&mut app), 0);
        assert_eq!(count::<CallBanner>(&mut app), 1);
        assert_eq!(
            texts_under::<CallBanner>(&mut app),
            [
                "The ground: Cinder Strait, Bare Ground.",
                "The tide table: the Count House's posted tides for the Strait.",
                "What is Long Count first used for?",
                "Click the Cradle or press Enter to link in.",
                "Go to the Cradle",
            ]
        );
        // Continue answers nothing: the Call still waits, and Nadia does not come back.
        assert!(game(&app).outbox.is_empty() && game(&app).log.commands.is_empty());
        frames(&mut app, 5);
        assert_eq!(
            (count::<StoryBox>(&mut app), count::<CallBanner>(&mut app)),
            (0, 1)
        );
    }

    #[test]
    fn enter_before_the_call_does_nothing() {
        // One step past the dawn tick, so the dawn of day 12 has run.
        let mut app = tender_app(staged_at(dawn_of(12) + 1));
        let sim = &game(&app).sim;
        assert_eq!(sim.ledger().day, 12);
        assert!(!sim.ledger().prompts.contains(&Prompt::Call));
        assert_eq!(count::<HomeCard>(&mut app), 0);

        tap(&mut app, KeyCode::Enter);
        tap(&mut app, KeyCode::Enter);
        assert!(game(&app).outbox.is_empty() && game(&app).log.commands.is_empty());
        assert_eq!(
            count::<StoryBox>(&mut app) + count::<CallBanner>(&mut app),
            0
        );
        assert_eq!(
            *app.world().resource::<State<AppState>>().get(),
            AppState::Home
        );
    }

    #[test]
    fn the_banners_button_pushes_go_to_weighing_once_and_the_gate_closes_the_call_views() {
        let mut app = call_app();
        tap(&mut app, KeyCode::Enter);
        let button = the_one::<GoToWeighingButton>(&mut app);
        app.world_mut().trigger(Activate { entity: button });
        app.world_mut().trigger(Activate { entity: button });
        assert_eq!(game(&app).outbox, [HomeAction::GoToWeighing]);

        // Paused at the Call, the held apply answers it and the run goes to the gate at once.
        app.update();
        let sim = &game(&app).sim;
        assert_eq!(sim.tick(), dawn_of(16));
        assert_eq!(sim.ledger().prompts, [Prompt::AwaitResult]);
        assert_eq!(go_to_weighings(&app), 1);
        assert_eq!(
            count::<StoryBox>(&mut app) + count::<CallBanner>(&mut app),
            0
        );
        // A press on a banner that is gone, or Enter, adds nothing.
        go_to_the_weighing(&mut app.world_mut().resource_mut::<HomeGame>());
        tap(&mut app, KeyCode::Enter);
        assert_eq!(go_to_weighings(&app), 1);
    }

    #[test]
    fn the_call_banner_uses_the_deck_at_the_door_without_streets() {
        let table = builtin_table();
        assert_eq!(
            call_banner_door(&table),
            map_point(table.cradle.door, table.deck.top_alt_m as f32)
        );
    }

    #[test]
    #[ignore = "requires --skip city-dir=<private step 6b folder>"]
    fn private_city_step6b_call_banner_at_cradle_door() {
        use crate::home::layout;
        use std::{env, fs, path::PathBuf};

        let dir = env::args()
            .find_map(|arg| arg.strip_prefix("city-dir=").map(PathBuf::from))
            .expect("pass --skip city-dir=<private step 6b folder>");
        let text = fs::read_to_string(dir.join("table_city.ron")).unwrap();
        let bytes = fs::read(dir.join("heights.bin")).unwrap();
        let table = layout::parse_city_table(&text, &bytes).unwrap();
        assert_eq!(table.cradle.door, [271, 107]);
        let streets = table.street_grid.as_ref().unwrap();
        assert_eq!(streets.street_height_m([271.0, 107.0]), Some(6.59));

        let door = call_banner_door(&table);
        assert_eq!(door, Vec3::new(271.0, 1606.59, 107.0));
        assert_ne!(door.y, table.deck.top_alt_m as f32);
        assert_ne!(door.y, table.foot_alt_m(table.place_box(Place::Cradle)));
    }

    #[test]
    fn the_call_banner_follows_the_raised_street_at_the_door() {
        let mut table = builtin_table();
        let door = table.cradle.door;
        table.street_grid = Some(StreetGrid::new(door, 1, &[Some(3.5)]).unwrap());
        assert_eq!(
            call_banner_door(&table),
            map_point(door, table.root_height_m() + 3.5)
        );
    }

    #[test]
    fn the_banner_hangs_centred_under_the_door_and_stays_in_the_window() {
        let (size, view) = (Vec2::new(420.0, 200.0), Vec2::new(1_280.0, 720.0));
        assert_eq!(
            banner_top_left(Vec2::new(640.0, 300.0), size, view),
            Vec2::new(430.0, 300.0 + CALL_BANNER_BELOW_DOOR_PX)
        );
        assert_eq!(
            banner_top_left(Vec2::new(10.0, 700.0), size, view),
            Vec2::new(0.0, 520.0)
        );
        assert_eq!(
            banner_top_left(Vec2::new(1_300.0, -50.0), size, view),
            Vec2::new(860.0, 0.0)
        );
        // A window narrower than the banner pins it to the left edge.
        assert_eq!(
            banner_top_left(Vec2::new(100.0, 0.0), size, Vec2::new(300.0, 150.0)),
            Vec2::new(0.0, 0.0)
        );
    }
}
