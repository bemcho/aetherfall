//! The hint line under the date: the one useful thing to do next, and why. It says what the rules
//! answer and works nothing out. A click or its key goes to the place where the player can do the
//! thing, and never does it.
//!
//! The rules are asked once after a Home step, a command or a load, however many steps a frame
//! took, and not at all while the line is off or out of sight.

mod place;
mod setting;
#[cfg(test)]
mod tests;

use af_home::{
    next_step::{NextStep, next_step},
    sim::HomeSim,
    time::HomeTick,
};
use bevy::{
    picking::hover::Hovered,
    prelude::*,
    ui_widgets::{Activate, Button},
};
use gt_hud::keys_on_world;
use gt_settings::{Actions, SettingsSystems, settings_closed};

use self::{
    place::{Ways, place_of},
    setting::{NextStepSwitch, read_the_setting},
};
use super::{
    BELOW_TOP_ROW_PX, HomeMode, HomeScene, HomeSystems,
    driver::{HomeGame, HomeLook, HomeReplay, replaying},
    hud::{ClockButtons, ClockPanel, height_px},
    next_step_words::{HintWords, hint_words},
    text::HomeText,
    ui_toggle::{HomeWindows, home_ui_shown},
};
use crate::{
    Action,
    frame_rate::BELOW_READOUT_PX,
    pause::pause_closed,
    ui_feedback::Interactive,
    ui_theme::{ACTION_GAP_PX, FOCUS_RING_PX, UiFont, UiTheme},
    widgets::{self, KeepLabelsOff},
};

pub(super) use self::setting::add_row;

/// Over the line, to the clock's panel, and under it.
const GAP_PX: f32 = 2.0;
const TOP_PX: f32 = BELOW_TOP_ROW_PX + GAP_PX;
/// Right under the low clock of a compact view, where the purse and the board stand without a line.
const COMPACT_TOP_PX: f32 = BELOW_READOUT_PX;
/// As much as a window 720 wide has between its margins. A longer hint takes a second line.
const MAX_WIDTH_PX: f32 = 704.0;
const PADDING: UiRect = UiRect::axes(Val::Px(11.0), Val::ZERO);
/// One line of words has room over and under it. A second one takes that room, and so still ends
/// over the window "The Month".
const MIN_HEIGHT_PX: f32 = 27.0;
/// Over the panels that stand at the screen's edges, under every window that opens.
const LAYER: i32 = 1;

/// The line, and what it says.
#[derive(Component, Clone, PartialEq, Eq, Debug)]
#[require(KeepLabelsOff)]
pub(super) struct NextStepLine(HintWords);

/// Asks the rules for the next step. It is a resource so that a test can count the questions.
#[derive(Resource)]
struct Adviser(Box<dyn Fn(&HomeSim) -> NextStep + Send + Sync>);

/// What the rules answered, and when. A new or loaded Month forgets it.
#[derive(Resource, Default)]
pub(super) struct Hint {
    step: Option<NextStep>,
    asked_at: Option<Moment>,
}

/// A step moves the tick and a command makes the log longer. Only the gate of the Weighing opens
/// without either, and `run_to_gate` takes its steps in the same frame.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Moment {
    tick: HomeTick,
    commands: usize,
}

impl Moment {
    fn of(game: &HomeGame) -> Self {
        Self {
            tick: game.sim.tick(),
            commands: game.log.commands.len(),
        }
    }
}

/// How far the line moves its neighbours down: not at all while there is no line.
#[derive(Resource, Default, Clone, Copy, PartialEq, Debug)]
pub(super) struct HintRoom {
    /// For what hangs under the top row.
    pub(super) below_top_row_px: f32,
    /// For the purse, the board and the Docket, which only a compact view has under the line.
    pub(super) above_panels_px: f32,
}

impl HintRoom {
    fn of_a_line(top_px: f32, height_px: f32) -> Self {
        let taken_px = height_px + GAP_PX;
        Self {
            below_top_row_px: (top_px + taken_px - BELOW_TOP_ROW_PX).max(0.),
            above_panels_px: if top_px < BELOW_TOP_ROW_PX {
                taken_px
            } else {
                0.
            },
        }
    }
}

/// Hangs under the top row, this far down where there is no hint line, and lower by its room.
#[derive(Component)]
pub(super) struct BelowTheHint(pub(super) f32);

pub(super) fn add_next_step_line(app: &mut App) {
    app.insert_resource(Adviser(Box::new(next_step)))
        .init_resource::<Hint>()
        .init_resource::<HintRoom>()
        .init_resource::<NextStepSwitch>()
        .add_systems(PreUpdate, read_the_setting.after(SettingsSystems::Apply))
        .add_systems(
            Update,
            go_there_on_the_key
                .in_set(HomeSystems::Input)
                .run_if(resource_exists::<HomeGame>)
                .run_if(keys_on_world())
                .run_if(pause_closed)
                .run_if(settings_closed())
                .run_if(is_in_sight),
        )
        .add_systems(
            Update,
            (
                (ask_what_is_next, write_the_line)
                    .chain()
                    .run_if(is_in_sight),
                take_the_line_away.run_if(not(is_on)),
                ring_the_line_under_the_pointer,
                stand_under_the_clock,
                hang_the_rest_lower,
            )
                .chain()
                .in_set(HomeSystems::Sync)
                .run_if(resource_exists::<HomeGame>),
        );
}

/// A replay takes no orders, so it has no hint for any.
fn is_on(switch: Res<NextStepSwitch>, replays: Option<Res<HomeReplay>>) -> bool {
    *switch == NextStepSwitch::On && !replaying(replays)
}

fn is_in_sight(
    switch: Res<NextStepSwitch>,
    replays: Option<Res<HomeReplay>>,
    windows: Option<Res<HomeWindows>>,
    mode: Option<Res<HomeMode>>,
) -> bool {
    is_on(switch, replays) && home_ui_shown(windows, mode)
}

/// A Month begins with its first step, which opens the start card. Before it there is no hint.
fn ask_what_is_next(game: Res<HomeGame>, adviser: Res<Adviser>, mut hint: ResMut<Hint>) {
    let now = Moment::of(&game);
    if hint.asked_at != Some(now) {
        let has_begun = now.tick > 0;
        *hint = Hint {
            step: has_begun.then(|| (adviser.0)(&game.sim)),
            asked_at: Some(now),
        };
    }
}

fn write_the_line(
    hint: Res<Hint>,
    (game, look, theme): (Res<HomeGame>, Res<HomeLook>, Res<UiTheme>),
    lines: Query<(Entity, &NextStepLine)>,
    mut commands: Commands,
) {
    let written = lines.single().ok();
    if written.is_some() && !hint.is_changed() && !look.is_changed() {
        return;
    }
    let Some(step) = &hint.step else {
        return;
    };
    let wanted = NextStepLine(hint_words(step, &game.sim, &look.text));
    if written.map(|(_, line)| line) == Some(&wanted) {
        return;
    }
    let line = match written {
        Some((line, _)) => line,
        None => spawn_an_empty_line(&mut commands),
    };
    commands
        .entity(line)
        .despawn_children()
        .with_children(|line| spawn_words(line, &wanted.0, &theme, &look.text))
        .insert(wanted);
}

fn spawn_an_empty_line(commands: &mut Commands) -> Entity {
    let node = Node {
        position_type: PositionType::Absolute,
        left: percent(50),
        top: px(TOP_PX),
        max_width: px(MAX_WIDTH_PX),
        min_height: px(MIN_HEIGHT_PX),
        padding: PADDING,
        align_items: AlignItems::Baseline,
        align_content: AlignContent::Center,
        justify_content: JustifyContent::Center,
        flex_wrap: FlexWrap::Wrap,
        column_gap: px(ACTION_GAP_PX),
        ..default()
    };
    commands
        .spawn((
            HomeScene,
            Button,
            Interactive,
            GlobalZIndex(LAYER),
            UiTransform::from_translation(Val2::percent(-50.0, 0.0)),
            Outline::new(px(FOCUS_RING_PX), px(0), Color::NONE),
            widgets::panel_at(node),
        ))
        // The panels of the HUD let the pointer through; this one takes a click.
        .insert(Pickable::default())
        .observe(go_there_on_a_click)
        .id()
}

fn spawn_words(line: &mut ChildSpawnerCommands, words: &HintWords, theme: &UiTheme, t: &HomeText) {
    line.spawn(widgets::label(
        theme,
        t.line("next.label"),
        UiTheme::HUD_TEXT_PX,
        UiFont::BodyMedium,
        UiTheme::ACCENT,
    ));
    line.spawn(widgets::wrapped_label(
        theme,
        &words.what,
        UiTheme::HUD_TEXT_PX,
        UiFont::BodyMedium,
        UiTheme::PRIMARY_TEXT,
    ));
    line.spawn(widgets::wrapped_label(
        theme,
        &words.why,
        UiTheme::HUD_SMALL_PX,
        UiFont::Body,
        UiTheme::SECONDARY_TEXT,
    ));
}

fn take_the_line_away(lines: Query<Entity, With<NextStepLine>>, mut commands: Commands) {
    for line in &lines {
        commands.entity(line).despawn();
    }
}

type NewlyHoveredLines<'w, 's> =
    Query<'w, 's, (&'static Hovered, &'static mut Outline), (With<NextStepLine>, Changed<Hovered>)>;

fn ring_the_line_under_the_pointer(mut lines: NewlyHoveredLines) {
    for (hovered, mut ring) in &mut lines {
        ring.color = if hovered.get() {
            UiTheme::ACCENT
        } else {
            Color::NONE
        };
    }
}

fn stand_under_the_clock(
    clocks: Query<&ClockButtons, With<ClockPanel>>,
    mut lines: Query<(&mut Node, &ComputedNode), With<NextStepLine>>,
    mut room: ResMut<HintRoom>,
) {
    let top_px = match clocks.single() {
        Ok(ClockButtons::Compact) => COMPACT_TOP_PX,
        _ => TOP_PX,
    };
    let mut taken = HintRoom::default();
    for (mut node, measured) in &mut lines {
        if node.top != px(top_px) {
            node.top = px(top_px);
        }
        if !measured.is_empty() {
            taken = HintRoom::of_a_line(top_px, height_px(measured));
        }
    }
    room.set_if_neq(taken);
}

fn hang_the_rest_lower(room: Res<HintRoom>, mut hanging: Query<(&BelowTheHint, &mut Node)>) {
    for (place, mut node) in &mut hanging {
        let top = px(place.0 + room.below_top_row_px);
        if node.top != top {
            node.top = top;
        }
    }
}

fn go_there_on_a_click(_click: On<Activate>, hint: Res<Hint>, game: Res<HomeGame>, mut ways: Ways) {
    go_there(&hint, &game, &mut ways);
}

fn go_there_on_the_key(
    actions: Res<Actions<Action>>,
    hint: Res<Hint>,
    game: Res<HomeGame>,
    mut ways: Ways,
) {
    if actions.just_pressed(Action::HomeNextStep) {
        go_there(&hint, &game, &mut ways);
    }
}

fn go_there(hint: &Hint, game: &HomeGame, ways: &mut Ways) {
    if let Some(step) = &hint.step {
        ways.go_to(place_of(step, &game.sim));
    }
}
