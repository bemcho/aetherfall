//! The card of an open event and the Echo line (M17 Task 10; V2 L1548, L1570 to L1576).
//!
//! The event card is modal, as the event holds the Home clock until it is answered. It follows the
//! ledger, so a load shows it again. It has one button per choice and pick, with what that answer
//! will do under it. An answer cannot be undone, so no button is the default and Enter presses
//! nothing, on this card or on one it covers. Escape does not close it. In a window too small for
//! it, what stands under the title scrolls, so that every choice stays in reach.
//!
//! The Echo line holds nothing up: it waits until it is dismissed. It stands under the top row
//! unless the filing toast, the tree wall or the news digest is in the way. Then it tries the foot
//! of the screen. If neither place fits, it stays out of sight until there is room.

use std::ops::RangeInclusive;

use af_home::{
    command::{HomeAction, Prompt},
    events::{self, ScriptedEvent},
    sim::HomeSim,
};
use bevy::{
    prelude::*,
    text::LineBreak,
    ui::{ComputedUiRenderTargetInfo, InteractionDisabled, UiSystems},
    ui_widgets::Activate,
};
use gt_settings::settings_closed;

use super::{
    BELOW_TOP_ROW_PX, HomeScene, HomeSystems,
    cards::{FiledToast, card_body},
    driver::{HomeGame, HomeLook},
    hud_alerts::AlertButton,
    news_panel::NewsPanel,
    next_step_line::HintRoom,
    text::{ChoiceRow, HomeText, event_body, event_rows, event_title},
    tree_wall::TREE_WALL_WINDOW,
    ui_toggle::home_ui_shown,
};
use crate::{
    pause::pause_closed,
    ui_theme::{ACTION_GAP_PX, ACTION_HEIGHT_PX, DIALOG_INSET_PX, FirstLine, UiFont, UiTheme},
    widgets::{self, Draggable, MODAL_LAYER, PANEL_MARGIN_PX, PANEL_PAD_PX, ui_rect},
};

// No mockup draws the event card: it takes the close dialog's look (Board 11).
const CARD_WIDTH_PX: f32 = 520.0;
const CARD_MAX_WIDTH_PERCENT: f32 = 96.0;
const CARD_MAX_HEIGHT_PERCENT: f32 = 96.0;
const CARD_GAP_PX: f32 = ACTION_GAP_PX;
const TITLE_PX: f32 = 24.0;
const EVENT_TITLE: FirstLine = FirstLine::label_heading(TITLE_PX);
const ROW_RULE_PX: f32 = 1.0;
const ROW_GAP_PX: f32 = 6.0;
// Under the date row and the news row, where the filing toast and the tree wall also start.
const ECHO_TOP_PX: f32 = BELOW_TOP_ROW_PX + ACTION_HEIGHT_PX + PANEL_MARGIN_PX;
// Over the key hint and the refusal notice.
const ECHO_FOOT_PX: f32 = 50.0;

/// The card of the open event with this id.
#[derive(Component, Clone, PartialEq, Eq, Debug)]
pub struct EventCard(pub String);

/// The rows the card shows; it is rebuilt when they change.
#[derive(Component, Clone, PartialEq, Eq, Debug)]
struct EventRows(Vec<ChoiceRow>);

/// What the card holds under its title: the body, then the choices.
#[derive(Component)]
struct CardColumn;

/// A choice's button, with the answer it sends.
#[derive(Component)]
pub(super) struct ChoiceButton(pub(super) HomeAction);

/// The Echo's line at top centre.
#[derive(Component)]
pub struct EchoLine;

#[derive(Component)]
pub(super) struct DismissEchoButton;

pub(super) fn add_event_cards(app: &mut App) {
    app.add_systems(
        Update,
        keep_enter_from_the_cards_below
            .before(HomeSystems::Input)
            .run_if(any_with_component::<EventCard>)
            .run_if(pause_closed)
            .run_if(settings_closed())
            .run_if(home_ui_shown),
    )
    .add_systems(
        Update,
        (show_the_event_card, show_the_echo_line)
            .in_set(HomeSystems::Sync)
            .run_if(resource_exists::<HomeGame>),
    )
    .add_systems(
        PostUpdate,
        keep_the_echo_line_clear
            .after(UiSystems::Propagate)
            .before(UiSystems::Layout)
            .run_if(any_with_component::<EchoLine>),
    );
}

/// Enter would press the default button of a card this one covers.
fn keep_enter_from_the_cards_below(mut keys: ResMut<ButtonInput<KeyCode>>) {
    keys.clear_just_pressed(KeyCode::Enter);
}

fn open_event(sim: &HomeSim) -> Option<&ScriptedEvent> {
    let mut prompts = sim.ledger().prompts.iter();
    let id = prompts.find_map(|prompt| match prompt {
        Prompt::Event { id } => Some(id),
        _ => None,
    })?;
    let event = events::event(sim.data(), id);
    Some(event.unwrap_or_else(|| panic!("events.ron: no event {id:?}")))
}

fn show_the_event_card(
    mut commands: Commands,
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    theme: Res<UiTheme>,
    shown: Query<(Entity, &EventCard, &EventRows)>,
) {
    let wanted = open_event(&game.sim).map(|event| {
        let rows = event_rows(&game.sim, event, &look.text);
        (EventCard(event.id.clone()), EventRows(rows))
    });
    let is_wanted = |card, rows| wanted.as_ref().is_some_and(|(c, r)| (c, r) == (card, rows));
    if shown.iter().any(|(_, card, rows)| is_wanted(card, rows)) {
        return;
    }
    for (card, ..) in &shown {
        commands.entity(card).despawn();
    }
    if let Some((card, rows)) = wanted {
        spawn_event_card(&mut commands, &theme, &look.text, card, rows);
    }
}

/// The title, and under it the column of the body, then one row per choice and pick.
fn spawn_event_card(
    commands: &mut Commands,
    theme: &UiTheme,
    text: &HomeText,
    event: EventCard,
    rows: EventRows,
) {
    let card = commands
        .spawn((
            HomeScene,
            EVENT_TITLE,
            widgets::panel_at(card_node()),
            UiTransform::from_translation(Val2::percent(-50.0, -50.0)),
            GlobalZIndex(MODAL_LAYER),
        ))
        .insert(Pickable::default())
        .id();
    commands.spawn((
        ChildOf(card),
        widgets::label(
            theme,
            event_title(&event.0, text),
            TITLE_PX,
            UiFont::Heading,
            UiTheme::PRIMARY_TEXT,
        ),
    ));
    let column = card_body(commands, card, CARD_GAP_PX);
    commands.entity(column).insert(CardColumn);
    let body = event_body(&event.0, text);
    spawn_wrapped(commands, column, theme, body, UiTheme::PRIMARY_TEXT);
    for (index, row) in rows.0.iter().enumerate() {
        spawn_choice_row(commands, column, theme, row, index == 0);
    }
    commands.entity(card).insert((event, rows));
}

fn card_node() -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: Val::Percent(50.0),
        top: Val::Percent(50.0),
        width: Val::Px(CARD_WIDTH_PX),
        max_width: Val::Percent(CARD_MAX_WIDTH_PERCENT),
        max_height: Val::Percent(CARD_MAX_HEIGHT_PERCENT),
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(CARD_GAP_PX),
        padding: EVENT_TITLE.padding(DIALOG_INSET_PX),
        ..default()
    }
}

/// A ruled row: the choice's button, and under it what the answer will do.
fn spawn_choice_row(
    commands: &mut Commands,
    column: Entity,
    theme: &UiTheme,
    row: &ChoiceRow,
    first: bool,
) {
    // The column gap, rule and padding already separate the body from the button.
    let extra = if first {
        ACTION_HEIGHT_PX - 2. * CARD_GAP_PX - ROW_RULE_PX
    } else {
        0.
    };
    let ruled = commands
        .spawn((
            ChildOf(column),
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(ROW_GAP_PX),
                margin: UiRect::top(px(extra)),
                padding: UiRect::top(Val::Px(CARD_GAP_PX)),
                border: UiRect::top(Val::Px(ROW_RULE_PX)),
                ..default()
            },
            BorderColor::all(UiTheme::PANEL_BORDER),
            Pickable::IGNORE,
        ))
        .id();
    let mut button = commands.spawn((
        ChildOf(ruled),
        widgets::button(theme, &row.label, ChoiceButton(row.action.clone())),
    ));
    button.observe(answer_the_event);
    if !row.enabled {
        button.insert(InteractionDisabled);
    }
    spawn_wrapped(commands, ruled, theme, &row.detail, UiTheme::SECONDARY_TEXT);
}

/// Body text that wraps between words; `widgets::label` keeps a line whole.
fn spawn_wrapped(
    commands: &mut Commands,
    parent: Entity,
    theme: &UiTheme,
    words: &str,
    ink: Color,
) {
    commands
        .spawn((
            ChildOf(parent),
            widgets::label(theme, words, widgets::TEXT_PX, UiFont::Body, ink),
        ))
        .insert(TextLayout::linebreak(LineBreak::WordBoundary));
}

/// The first press answers the event. Until the sim has taken it, a press on any row is dropped.
fn answer_the_event(
    activate: On<Activate>,
    buttons: Query<&ChoiceButton, Without<InteractionDisabled>>,
    mut game: ResMut<HomeGame>,
) {
    let Ok(ChoiceButton(answer)) = buttons.get(activate.entity) else {
        return;
    };
    if !answer_is_on_its_way(&game.outbox) {
        game.outbox.push(answer.clone());
    }
}

fn answer_is_on_its_way(outbox: &[HomeAction]) -> bool {
    outbox
        .iter()
        .any(|action| matches!(action, HomeAction::AnswerEvent { .. }))
}

fn show_the_echo_line(
    mut commands: Commands,
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    theme: Res<UiTheme>,
    shown: Query<Entity, With<EchoLine>>,
) {
    if !game.sim.ledger().prompts.contains(&Prompt::Echo) {
        for line in &shown {
            commands.entity(line).despawn();
        }
    } else if shown.is_empty() {
        spawn_echo_line(&mut commands, &theme, &look.text);
    }
}

fn spawn_echo_line(commands: &mut Commands, theme: &UiTheme, text: &HomeText) {
    let panel = commands
        .spawn((
            EchoLine,
            HomeScene,
            widgets::panel_at(Node {
                position_type: PositionType::Absolute,
                left: Val::Percent(50.0),
                top: Val::Px(ECHO_TOP_PX),
                align_items: AlignItems::Center,
                column_gap: Val::Px(CARD_GAP_PX),
                padding: UiRect::all(Val::Px(PANEL_PAD_PX)),
                ..default()
            }),
            UiTransform::from_translation(Val2::percent(-50.0, 0.0)),
            children![widgets::label(
                theme,
                text.line("echo_line"),
                widgets::TEXT_PX,
                UiFont::Body,
                UiTheme::PRIMARY_TEXT,
            )],
        ))
        .id();
    commands
        .spawn((
            ChildOf(panel),
            widgets::button(theme, text.line("echo_dismiss"), DismissEchoButton),
        ))
        .observe(dismiss_the_echo);
}

/// A panel's place on the screen, as the last layout left it, and whether it is seen.
type Face = (
    &'static ComputedNode,
    &'static UiGlobalTransform,
    &'static InheritedVisibility,
);

type ToastsAndDigests<'w, 's> = Query<'w, 's, Face, Or<(With<FiledToast>, With<NewsPanel>)>>;

type EchoLines<'w, 's> = Query<
    'w,
    's,
    (
        &'static ComputedNode,
        &'static UiGlobalTransform,
        &'static ComputedUiRenderTargetInfo,
        &'static mut Node,
        &'static mut Visibility,
    ),
    With<EchoLine>,
>;

fn keep_the_echo_line_clear(
    toasts_and_digests: ToastsAndDigests,
    windows: Query<(&Draggable, Face)>,
    alerts: Query<Face, With<AlertButton>>,
    hint: Option<Res<HintRoom>>,
    mut lines: EchoLines,
) {
    let tree_walls = windows
        .iter()
        .filter(|(window, _)| **window == TREE_WALL_WINDOW)
        .map(|(_, face)| face);
    let in_the_way: Vec<Rect> = toasts_and_digests
        .iter()
        .chain(tree_walls)
        .filter_map(rect_if_seen)
        .collect();
    let alerts_top = alerts
        .iter()
        .filter_map(rect_if_seen)
        .map(|alert| alert.min.y)
        .fold(f32::INFINITY, f32::min);
    let own_top = ECHO_TOP_PX + hint.map_or(0., |room| room.below_top_row_px);
    for (measured, centre, screen, mut node, mut visibility) in &mut lines {
        let foot = (screen.logical_size().y - ECHO_FOOT_PX).min(alerts_top - PANEL_MARGIN_PX);
        let top = clear_top(ui_rect(measured, centre), own_top..=foot, &in_the_way);
        if let Some(top) = top.map(Val::Px)
            && node.top != top
        {
            node.top = top;
        }
        visibility.set_if_neq(match top {
            Some(_) => Visibility::Inherited,
            None => Visibility::Hidden,
        });
    }
}

fn rect_if_seen(
    (node, centre, seen): (&ComputedNode, &UiGlobalTransform, &InheritedVisibility),
) -> Option<Rect> {
    seen.get().then(|| ui_rect(node, centre))
}

/// The top of the first place in `room` where `line` covers nothing in its way: its own, at the start
/// of the room, or the one at the end.
fn clear_top(line: Rect, room: RangeInclusive<f32>, in_the_way: &[Rect]) -> Option<f32> {
    let height = line.height();
    let (own_top, foot) = room.into_inner();
    [own_top, foot - height].into_iter().find(|&top| {
        let place = Rect::new(line.min.x, top, line.max.x, top + height);
        let is_clear = |panel: &Rect| place.intersect(*panel).is_empty();
        top >= own_top && in_the_way.iter().all(is_clear)
    })
}

fn dismiss_the_echo(_activate: On<Activate>, mut game: ResMut<HomeGame>) {
    let dismiss = HomeAction::Dismiss(Prompt::Echo);
    if !game.outbox.contains(&dismiss) {
        game.outbox.push(dismiss);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use af_home::{
        command::HomeEvent,
        data::HomeData,
        save::{read_save, save_text, write_save_text},
        schedule::EventDay,
        testkit::{
            act_accepted, act_nothing, dismiss_start_card, from_state, home, month_after,
            open_event, refusal, run_quietly_to_dawn, run_quietly_to_tick, run_to_close, state_of,
            with_purse,
        },
        time::{Day, dawn_of},
        trace::HomeLog,
    };
    use af_news::date::day_of;
    use bevy::{
        input::{
            mouse::{MouseScrollUnit, MouseWheel},
            touch::TouchPhase,
        },
        ui::UiScale,
        ui_widgets::{ButtonPlugin, ScrollAreaPlugin},
        window::{WindowEvent, WindowResized},
    };

    use super::*;
    use crate::{
        home::{
            TestNewsCache,
            cards::{FreeUsePanel, add_cards, card_homes::free_use_sim},
            covenant_scene::say_homes::after_the_say,
            driver::{HomeEventMsg, HomeSpeed},
            home_app_mounting, home_app_with, hud,
            hud_alerts::HomeAlerts,
            hud_model::{Alert, AlertKind},
            news::{
                fixtures::{WORLD_FIXTURE_IDS, staged_cache},
                now_s,
            },
            news_panel::{NewsClose, add_news},
            reach_tick,
            tree_wall::{TreeWallOpen, add_tree_wall},
        },
        tests::{Scratch, tap},
        widgets::{
            add_widgets,
            ui_fixtures::{
                EDGE_TOLERANCE_PX, SCREEN, add_ui_layout, check_fading_button, load_theme_fonts,
                open_the_screen, point_at, press_at, rect_on_screen, release,
            },
        },
    };

    const FEVER: &str = "fever-on-a-terrace";

    /// Day 18 after a People win, the clock paused and the card of event `id` open.
    fn home_with_the_card(id: &str) -> HomeSim {
        let mut sim = after_the_say("say_people_tidewardens");
        assert!(!sim.blocked(), "{:?}", sim.ledger().prompts);
        open_event(&mut sim, id);
        sim
    }

    /// Fever's own day, its card just opened: the one day a save may hold it open.
    fn home_on_the_fever_day() -> HomeSim {
        let mut sim = after_the_say("say_people_tidewardens");
        let day = sim.schedule().day_of(FEVER).expect("a first Month's event");
        run_quietly_to_dawn(&mut sim, day);
        act_nothing(&mut sim);
        let card = Prompt::Event { id: FEVER.into() };
        assert!(sim.ledger().prompts.contains(&card));
        sim
    }

    /// Day 18 after a People win with the Echo waiting to be dismissed, as its dawn leaves it.
    fn home_with_the_echo() -> HomeSim {
        let sim = after_the_say("say_people_tidewardens");
        let mut state = state_of(&sim);
        state.ledger.prompts.push(Prompt::Echo);
        from_state(sim.data().clone(), sim.setup().clone(), state)
    }

    fn app_on(sim: HomeSim) -> App {
        let mut app = home_app_with(sim);
        add_event_cards(&mut app);
        app.update();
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

    fn all<C: Component>(app: &mut App) -> Vec<Entity> {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<C>>()
            .iter(world)
            .collect()
    }

    fn the_one<C: Component>(app: &mut App) -> Entity {
        let found = all::<C>(app);
        assert_eq!(found.len(), 1);
        found[0]
    }

    /// Everything under the one `C` root, depth first in child order: the order it shows in.
    fn parts_of<C: Component>(app: &mut App) -> Vec<Entity> {
        let root = the_one::<C>(app);
        let world = app.world_mut();
        let mut children = world.query::<&Children>();
        children
            .query(world)
            .iter_descendants_depth_first(root)
            .collect()
    }

    fn texts_under<C: Component>(app: &mut App) -> Vec<String> {
        let parts = parts_of::<C>(app);
        let texts = parts
            .into_iter()
            .filter_map(|part| app.world().get::<Text>(part));
        texts.map(|text| text.0.clone()).collect()
    }

    /// The card's buttons, first row first.
    fn choices(app: &mut App) -> Vec<Entity> {
        let mut parts = parts_of::<EventCard>(app);
        parts.retain(|part| app.world().get::<ChoiceButton>(*part).is_some());
        parts
    }

    fn press(app: &mut App, entity: Entity) {
        app.world_mut().trigger(Activate { entity });
    }

    fn is_disabled(app: &App, button: Entity) -> bool {
        app.world().get::<InteractionDisabled>(button).is_some()
    }

    fn fever_answer(choice: &str) -> HomeAction {
        HomeAction::AnswerEvent {
            id: FEVER.to_owned(),
            choice: choice.to_owned(),
            bench: None,
            project: None,
        }
    }

    #[test]
    fn an_open_event_shows_its_card_and_a_press_answers_it() {
        let mut app = app_on(home_with_the_card(FEVER));
        let card = the_one::<EventCard>(&mut app);
        assert_eq!(app.world().get::<EventCard>(card).unwrap().0, FEVER);
        let texts = texts_under::<EventCard>(&mut app);
        assert_eq!(texts[0], "Fever on a terrace");
        assert_eq!(
            texts[2..4],
            ["Send the courier to the Bower", "\u{2212}40 Aether"]
        );
        assert_eq!(texts.len(), 2 + 4 * 2, "{texts:?}");

        let courier = choices(&mut app)[0];
        press(&mut app, courier);
        assert_eq!(game(&app).outbox, [fever_answer("courier")]);
        frames(&mut app, 3);
        let sim = &game(&app).sim;
        assert_eq!(
            sim.ledger().events_done,
            [(FEVER.to_owned(), "courier".to_owned())]
        );
        assert!(all::<EventCard>(&mut app).is_empty());
    }

    #[test]
    fn a_home_with_no_open_event_or_echo_shows_neither() {
        let mut app = app_on(after_the_say("say_people_tidewardens"));
        assert!(all::<EventCard>(&mut app).is_empty());
        assert!(all::<EchoLine>(&mut app).is_empty());
    }

    #[test]
    fn only_the_first_press_is_sent() {
        let mut app = app_on(home_with_the_card(FEVER));
        let rows = choices(&mut app);
        let (courier, nothing) = (rows[0], rows[3]);
        press(&mut app, nothing);
        press(&mut app, nothing);
        press(&mut app, courier);
        assert_eq!(game(&app).outbox, [fever_answer("nothing")]);
    }

    #[test]
    fn a_disabled_row_does_nothing() {
        let mut sim = with_purse(&after_the_say("say_people_tidewardens"), 0);
        open_event(&mut sim, FEVER);
        let mut app = app_on(sim);
        let courier = choices(&mut app)[0];
        assert!(is_disabled(&app, courier));
        press(&mut app, courier);
        assert!(game(&app).outbox.is_empty());
    }

    #[test]
    fn the_card_is_rebuilt_when_the_purse_changes_its_rows() {
        let mut app = app_on(home_on_the_fever_day());
        let first = the_one::<EventCard>(&mut app);
        let courier = choices(&mut app)[0];
        assert!(!is_disabled(&app, courier));
        frames(&mut app, 3);
        assert_eq!(the_one::<EventCard>(&mut app), first, "nothing changed");

        let short = with_purse(&game(&app).sim, 0);
        app.world_mut().resource_mut::<HomeGame>().sim = short;
        app.update();
        let courier = choices(&mut app)[0];
        assert!(is_disabled(&app, courier));
    }

    #[test]
    fn escape_leaves_the_card_and_the_clock_held() {
        let mut app = app_on(home_with_the_card(FEVER));
        app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::One;
        let held_at = game(&app).sim.tick();
        tap(&mut app, KeyCode::Escape);
        frames(&mut app, 20);
        assert_eq!(all::<EventCard>(&mut app).len(), 1);
        assert_eq!(game(&app).sim.tick(), held_at);
        assert!(game(&app).sim.ledger().events_done.is_empty());
    }

    #[test]
    fn enter_presses_nothing_on_the_card_or_under_it() {
        let mut sim = free_use_sim();
        open_event(&mut sim, FEVER);
        let mut app = home_app_with(sim);
        add_cards(&mut app);
        add_event_cards(&mut app);
        app.update();
        assert_eq!(all::<FreeUsePanel>(&mut app).len(), 1);
        let before = game(&app).sim.state_hash();

        tap(&mut app, KeyCode::Enter);
        frames(&mut app, 3);
        assert_eq!(all::<EventCard>(&mut app).len(), 1);
        assert_eq!(game(&app).sim.state_hash(), before);
        // "Later", the free-use panel's default button, would have put it aside.
        assert_eq!(all::<FreeUsePanel>(&mut app).len(), 1);
    }

    #[test]
    fn the_card_returns_after_a_save_and_load() {
        let mut app = app_on(home_on_the_fever_day());
        let before = texts_under::<EventCard>(&mut app);
        let scratch = Scratch::new("event-card-reload");
        let path = scratch.0.join("home-save.ron");
        write_save_text(&path, &save_text(&game(&app).sim.save())).unwrap();

        let save = read_save(&path).unwrap();
        let loaded = HomeSim::from_save(HomeData::builtin().unwrap(), save, None).unwrap();
        let mut app = app_on(loaded);
        assert_eq!(texts_under::<EventCard>(&mut app), before);
    }

    #[test]
    fn the_echo_line_shows_and_dismiss_closes_it() {
        let mut app = app_on(home_with_the_echo());
        assert_eq!(
            texts_under::<EchoLine>(&mut app),
            ["Table-folk are reading the tide for themselves", "Dismiss"]
        );
        assert!(!game(&app).sim.blocked());

        let dismiss = the_one::<DismissEchoButton>(&mut app);
        press(&mut app, dismiss);
        press(&mut app, dismiss);
        assert_eq!(game(&app).outbox, [HomeAction::Dismiss(Prompt::Echo)]);
        frames(&mut app, 3);
        let sim = &game(&app).sim;
        assert_eq!(refusal(sim.events()), None);
        assert!(!sim.ledger().prompts.contains(&Prompt::Echo));
        assert!(all::<EchoLine>(&mut app).is_empty());
    }

    const SMALL_SCREEN: UVec2 = UVec2::new(720, 400);

    fn every_event() -> Vec<String> {
        let events = HomeData::builtin().unwrap().events.into_iter();
        events.map(|event| event.id).collect()
    }

    /// Steps the Home of `app` through the dawn of `day` with its clock running, as play does, and
    /// checks that the dawn opens the card of event `id` and tells of it.
    fn meet_the_event(app: &mut App, id: &str, day: Day) {
        let mut game_mut = app.world_mut().resource_mut::<HomeGame>();
        run_quietly_to_tick(&mut game_mut.sim, dawn_of(day));
        game_mut.speed = HomeSpeed::One;
        reach_tick(app, dawn_of(day) + 1);
        frames(app, 3);

        let title = title_of(id);
        assert_eq!(texts_under::<EventCard>(app)[0], title);
        let told = format!("{title}, day {day}");
        let alerts = app.world().resource::<HomeAlerts>().0.list();
        assert!(alerts.iter().any(|alert| alert.text == told), "{told}");
    }

    fn title_of(event: &str) -> String {
        let text = HomeText::builtin().unwrap();
        text.line(&format!("events.{event}.title")).to_owned()
    }

    fn answer_the_event(app: &mut App, id: &str) {
        let choices = choices(app);
        let mut open = choices.into_iter().filter(|row| !is_disabled(app, *row));
        let choice = open.next().expect("a choice the player can take");
        press(app, choice);
        frames(app, 3);
        assert!(all::<EventCard>(app).is_empty(), "{id} stays open");
        let answered = game(app).sim.ledger().events_done.last();
        assert_eq!(answered.map(|(event, _)| event.as_str()), Some(id));
    }

    /// Plays the Month of `app` to its close and begins the next.
    fn begin_the_next_month(app: &mut App) {
        let mut game_mut = app.world_mut().resource_mut::<HomeGame>();
        run_to_close(&mut game_mut.sim);
        act_accepted(&mut game_mut.sim, HomeAction::CloseMonth);
        let mut next = month_after(&game_mut.sim);
        dismiss_start_card(&mut next);
        game_mut.log = HomeLog::new(next.data().hash(), None, next.setup().clone());
        game_mut.sim = next;
    }

    #[test]
    fn every_event_opens_is_shown_and_is_answered_in_some_later_month() {
        const MOST_MONTHS: usize = 12;
        let mut first = home();
        dismiss_start_card(&mut first);
        let mut app = app_on(first);
        let mut met = BTreeSet::new();
        for _ in 0..MOST_MONTHS {
            begin_the_next_month(&mut app);
            for EventDay { id, day } in game(&app).sim.schedule().events().to_vec() {
                meet_the_event(&mut app, &id, day);
                answer_the_event(&mut app, &id);
                met.insert(id);
            }
        }
        assert_eq!(met, BTreeSet::from_iter(every_event()));
        assert_eq!(met.len(), 12);
    }

    #[test]
    fn event_card_insets() {
        use crate::widgets::ui_fixtures::{WINDOW_VIEWS, WindowCase, face, parts};
        for (size, ui_scale) in WINDOW_VIEWS {
            for id in every_event() {
                let mut shown = Shown::with_the_card(View { size, ui_scale }, &id);
                let app = &mut shown.app;
                let panel = the_one::<EventCard>(app);
                let column = the_one::<CardColumn>(app);
                let rows = parts(app, column).to_vec();
                assert!(rows.len() > 1);
                let last = parts(app, *rows.last().unwrap())[1];
                for (index, pair) in rows.windows(2).enumerate() {
                    let hit = parts(app, pair[1])[0];
                    let gap = if index == 0 { ACTION_HEIGHT_PX } else { 25. };
                    WindowCase {
                        name: id.clone().leak(),
                        panel,
                        first: parts(app, panel)[0],
                        content: pair[0],
                        actions: face(app, hit),
                        last,
                    }
                    .check(app, &[column], DIALOG_INSET_PX)
                    .check_action_gap(app, gap);
                }
            }
        }
    }

    /// A window's size, and the scale its UI is drawn at.
    #[derive(Clone, Copy, Debug)]
    struct View {
        size: UVec2,
        ui_scale: f32,
    }

    impl View {
        const fn unscaled(size: UVec2) -> Self {
            Self {
                size,
                ui_scale: 1.0,
            }
        }

        /// The whole window in UI pixels.
        fn window(self) -> Rect {
            Rect::from_corners(Vec2::ZERO, self.size.as_vec2() / self.ui_scale)
        }
    }

    const FULL_VIEW: View = View::unscaled(SCREEN);
    const DESKTOP: View = View::unscaled(UVec2::new(1920, 1080));
    const SMALL_VIEW: View = View::unscaled(SMALL_SCREEN);
    /// Settings has no UI scale. 2 is the largest the other Home layout tests use.
    const CARD_VIEWS: [View; 4] = [
        FULL_VIEW,
        SMALL_VIEW,
        View {
            size: SCREEN,
            ui_scale: 2.0,
        },
        View {
            size: SMALL_SCREEN,
            ui_scale: 2.0,
        },
    ];

    /// Home laid out with the real fonts, under a real pointer.
    struct Shown {
        app: App,
        screen: Entity,
        view: View,
    }

    impl Shown {
        /// Home over `sim` with the HUD, the news row and what `mount` adds.
        fn new(view: View, sim: HomeSim, mount: impl FnOnce(&mut App)) -> Self {
            let mut app = home_app_mounting(sim, |app| {
                app.insert_resource(HomeText::builtin().unwrap());
                add_ui_layout(app);
                crate::ui_theme::whole_rows::add_bottom_fades(app);
                app.add_plugins((ButtonPlugin, ScrollAreaPlugin));
                add_widgets(app);
                mount(app);
                hud::add_hud(app);
                let live_home = ["aetherfall", "--home"].map(str::to_owned);
                add_news(app, &crate::args::parse(&live_home).unwrap());
                add_event_cards(app);
            });
            app.insert_resource(UiScale(view.ui_scale));
            let screen = open_the_screen(&mut app);
            load_theme_fonts(&mut app);
            let mut shown = Self { app, screen, view };
            shown.settle();
            shown.resize_to_the_view();
            shown
        }

        /// Only once the first frame has passed: in it `gt_settings` gives the window its saved
        /// size. Bevy's camera reads the new size only when a `WindowResized` tells it to.
        fn resize_to_the_view(&mut self) {
            let (width, height) = self.view.size.as_vec2().into();
            let window = self.screen;
            let world = self.app.world_mut();
            let mut resized = world.get_mut::<Window>(window).unwrap();
            resized.resolution.set(width, height);
            world.write_message(WindowResized {
                window,
                width,
                height,
            });
            self.settle();
            self.assert_laid_out_at_the_view();
        }

        fn assert_laid_out_at_the_view(&mut self) {
            let view = self.view;
            let world = self.app.world_mut();
            let mut roots = world
                .query_filtered::<&ComputedUiRenderTargetInfo, (With<Node>, Without<ChildOf>)>();
            let sizes: Vec<Vec2> = roots.iter(world).map(|root| root.logical_size()).collect();
            assert!(!sizes.is_empty(), "{view:?}: no UI is up");
            let wanted = view.window().size();
            assert!(
                sizes.iter().all(|&size| size == wanted),
                "{view:?}: laid out at {sizes:?}"
            );
        }

        fn with_the_card(view: View, id: &str) -> Self {
            Self::new(view, home_with_the_card(id), |_| {})
        }

        fn settle(&mut self) {
            frames(&mut self.app, 4);
        }

        fn rect_of<C: Component>(&mut self) -> Rect {
            let entity = the_one::<C>(&mut self.app);
            rect_on_screen(&self.app, entity)
        }

        fn is_seen<C: Component>(&mut self) -> bool {
            let entity = the_one::<C>(&mut self.app);
            let seen = self.app.world().get::<InheritedVisibility>(entity);
            seen.unwrap().get()
        }

        fn shows_more_below(&mut self) -> bool {
            use crate::ui_theme::whole_rows::MoreBelow;
            let sign = parts_of::<EventCard>(&mut self.app)
                .into_iter()
                .find(|&part| self.app.world().get::<MoreBelow>(part).is_some())
                .unwrap();
            self.app
                .world()
                .get::<InheritedVisibility>(sign)
                .unwrap()
                .get()
        }

        fn title_rect(&mut self) -> Rect {
            let title = parts_of::<EventCard>(&mut self.app)[0];
            rect_on_screen(&self.app, title)
        }

        fn choice_rects(&mut self) -> Vec<Rect> {
            let choices = choices(&mut self.app);
            let rects = choices.into_iter();
            rects.map(|row| rect_on_screen(&self.app, row)).collect()
        }

        fn last_choice_rect(&mut self) -> Rect {
            *self.choice_rects().last().unwrap()
        }

        /// The wheel over the card's title, down by `px` UI pixels.
        fn scroll_the_card(&mut self, px: f32) {
            let over_the_title = self.title_rect().center() * self.view.ui_scale;
            point_at(&mut self.app, self.screen, over_the_title);
            let wheel = MouseWheel {
                unit: MouseScrollUnit::Pixel,
                x: 0.0,
                y: -px,
                window: self.screen,
                phase: TouchPhase::Moved,
            };
            let world = self.app.world_mut();
            world.write_message(WindowEvent::MouseWheel(wheel));
            self.app.update();
        }

        fn click(&mut self, ui_point: Vec2) {
            press_at(&mut self.app, self.screen, ui_point * self.view.ui_scale);
            release(&mut self.app, self.screen);
        }
    }

    const PAST_THE_END_PX: f32 = 10_000.0;

    fn inside(outer: Rect, inner: Rect) -> bool {
        let outer = outer.inflate(EDGE_TOLERANCE_PX);
        outer.contains(inner.min) && outer.contains(inner.max)
    }

    #[test]
    fn event_walk_targets() {
        let mut proof = Shown::with_the_card(FULL_VIEW, "proof-hall-failure");
        let answers = proof.choice_rects();
        let pay = answers[0];
        assert!(pay.contains(Vec2::new(440., 360.)));
        assert!(pay.contains(Vec2::new(640., 360.)));
        assert!(answers[1].contains(Vec2::new(440., 452.)));
        let mut small = Shown::with_the_card(SMALL_VIEW, "proof-hall-failure");
        assert!(small.choice_rects()[1].contains(Vec2::new(160., 292.)));
        let mut fever = Shown::with_the_card(FULL_VIEW, FEVER);
        assert!(fever.choice_rects()[0].contains(Vec2::new(640., 255.)));
    }

    #[test]
    fn the_event_card_fits_the_screen_and_holds_its_words() {
        for id in every_event() {
            let mut shown = Shown::with_the_card(FULL_VIEW, &id);
            let card = shown.rect_of::<EventCard>();
            assert!(inside(FULL_VIEW.window(), card), "{id}: {card:?}");
            for part in parts_of::<EventCard>(&mut shown.app) {
                if shown.app.world().get::<Text>(part).is_some() {
                    let words = rect_on_screen(&shown.app, part);
                    assert!(!words.is_empty(), "{id}: a text takes no room");
                    assert!(inside(card, words), "{id}: {words:?} leaves {card:?}");
                }
            }
        }
    }

    #[test]
    fn the_fever_card_is_the_tallest() {
        let height = |id: &str| {
            let mut shown = Shown::with_the_card(FULL_VIEW, id);
            shown.rect_of::<EventCard>().height()
        };
        let fever = height(FEVER);
        for id in every_event() {
            assert!(height(&id) <= fever, "{id}");
        }
    }

    #[test]
    fn a_card_that_fits_does_not_scroll() {
        let mut shown = Shown::with_the_card(FULL_VIEW, FEVER);
        assert!(!shown.shows_more_below());
        let before = shown.choice_rects();
        shown.scroll_the_card(PAST_THE_END_PX);
        assert_eq!(shown.choice_rects(), before);
    }

    #[test]
    fn the_tallest_card_stays_in_the_window_and_brings_every_choice_into_it() {
        const STEP_PX: f32 = 20.0;
        const MOST_STEPS: usize = 60;
        for view in CARD_VIEWS {
            let mut shown = Shown::with_the_card(view, FEVER);
            let window = view.window();
            let card = shown.rect_of::<EventCard>();
            let column = shown.rect_of::<CardColumn>();
            let title = shown.title_rect();
            if view.size == SMALL_SCREEN && view.ui_scale == 1. {
                assert!(shown.shows_more_below());
            }
            assert!(inside(window, card), "{view:?}: {card:?}");
            assert!(inside(card, title), "{view:?}: {title:?}");
            assert!(inside(card, column), "{view:?}: {column:?}");
            assert!(title.max.y <= column.min.y, "{view:?}: {title:?}");

            for choice in 0..shown.choice_rects().len() {
                let mut steps = 0;
                while !inside(column, shown.choice_rects()[choice]) {
                    assert!(steps < MOST_STEPS, "{view:?}: choice {choice} stays away");
                    shown.scroll_the_card(STEP_PX);
                    steps += 1;
                }
            }

            shown.scroll_the_card(PAST_THE_END_PX);
            assert!(!shown.shows_more_below());
            let last = shown.last_choice_rect();
            assert!(inside(window, last), "{view:?}: {last:?}");
            assert!(inside(column, last), "{view:?}: {last:?} in {column:?}");
            assert_eq!(shown.title_rect(), title, "{view:?}");
            assert_eq!(shown.rect_of::<EventCard>(), card, "{view:?}");
        }
    }

    #[test]
    fn the_last_answer_keeps_its_label_in_the_fade() {
        let mut shown = Shown::with_the_card(SMALL_VIEW, FEVER);
        let column = the_one::<CardColumn>(&mut shown.app);
        let button = *choices(&mut shown.app).last().unwrap();
        let bottom = rect_on_screen(&shown.app, column).max.y;
        let delta = rect_on_screen(&shown.app, button).max.y - bottom - 8.;
        assert!(delta > 0.);
        shown.scroll_the_card(delta);
        assert!(shown.shows_more_below());
        check_fading_button(&shown.app, button, column);
    }

    #[test]
    fn a_click_on_the_last_choice_answers_the_event_once_scrolled_to() {
        for view in CARD_VIEWS {
            let mut shown = Shown::with_the_card(view, FEVER);
            shown.scroll_the_card(PAST_THE_END_PX);
            assert!(!shown.shows_more_below());
            let last = shown.last_choice_rect();
            shown.click(last.center());
            frames(&mut shown.app, 3);
            assert_eq!(
                game(&shown.app).sim.ledger().events_done,
                [(FEVER.to_owned(), "nothing".to_owned())],
                "{view:?}"
            );
            assert!(all::<EventCard>(&mut shown.app).is_empty(), "{view:?}");
        }
    }

    #[test]
    fn the_echo_line_covers_no_other_panel() {
        let mut shown = Shown::new(FULL_VIEW, home_with_the_echo(), |_| {});
        let app = &mut shown.app;
        let echo = the_one::<EchoLine>(app);
        let echo_rect = rect_on_screen(app, echo);
        assert!(!echo_rect.is_empty());
        let world = app.world_mut();
        let panels: Vec<Entity> = world
            .query_filtered::<Entity, (With<Node>, Without<ChildOf>)>()
            .iter(world)
            .filter(|&panel| panel != echo)
            .collect();
        let named = world.query::<&Draggable>().iter(world).count();
        assert!(named >= 3, "the purse, the board and the Docket are up");
        for panel in panels {
            let rect = rect_on_screen(app, panel);
            assert!(
                echo_rect.intersect(rect).is_empty(),
                "the Echo line {echo_rect:?} covers {rect:?}"
            );
        }
    }

    const ECHO_VIEWS: [View; 2] = [FULL_VIEW, SMALL_VIEW];

    /// Home with the Echo line up. The toast and the tree wall can open over it.
    fn echo_home(view: View) -> Shown {
        Shown::new(view, home_with_the_echo(), add_toast_and_tree_wall)
    }

    /// The same Home, where the first visit has opened the news digest.
    fn echo_home_with_the_digest(view: View) -> Shown {
        Shown::new(view, home_with_the_echo(), |app| {
            add_toast_and_tree_wall(app);
            stage_a_digest(app);
        })
    }

    fn add_toast_and_tree_wall(app: &mut App) {
        add_cards(app);
        add_tree_wall(app);
    }

    fn stage_a_digest(app: &App) {
        let config = af_news::builtin_config().unwrap();
        let cache = staged_cache(&WORLD_FIXTURE_IDS, day_of(now_s()), &config);
        let path = &app.world().resource::<TestNewsCache>().0;
        af_news::cache::write(path, &cache).unwrap();
    }

    fn close_the_digest(shown: &mut Shown) {
        let digest = the_one::<NewsPanel>(&mut shown.app);
        shown.app.world_mut().entity_mut(digest).despawn();
        shown.settle();
    }

    /// Tells the HUD again that the rival filed, as its dawn did.
    fn raise_the_toast(shown: &mut Shown) {
        let sim = &game(&shown.app).sim;
        let mut tenders = sim.ledger().tenders.iter();
        let rival = tenders.find(|tender| tender.faction == sim.data().tender.rival);
        let rival = rival.expect("the rival filed before the Say");
        let filed = HomeEventMsg {
            tick: sim.tick(),
            event: HomeEvent::TenderFiled {
                faction: rival.faction,
                area: rival.area,
                by_keepers: rival.by_keepers,
            },
        };
        shown.app.world_mut().write_message(filed);
        shown.settle();
    }

    fn set_the_tree_wall(shown: &mut Shown, open: bool) {
        shown.app.world_mut().resource_mut::<TreeWallOpen>().0 = open;
        shown.settle();
    }

    fn tree_wall_rect(shown: &mut Shown) -> Rect {
        let world = shown.app.world_mut();
        let mut windows = world.query::<(Entity, &Draggable)>();
        let wall = windows
            .iter(world)
            .find_map(|(entity, window)| (*window == TREE_WALL_WINDOW).then_some(entity))
            .expect("the tree wall is open");
        rect_on_screen(&shown.app, wall)
    }

    fn assert_the_echo_is_clear_of(shown: &mut Shown, panel: Rect) {
        let view = shown.view;
        assert!(shown.is_seen::<EchoLine>(), "{view:?}");
        let echo = shown.rect_of::<EchoLine>();
        assert!(!echo.is_empty() && !panel.is_empty(), "{view:?}");
        assert!(inside(view.window(), echo), "{view:?}: {echo:?}");
        let covered = echo.intersect(panel);
        assert!(covered.is_empty(), "{view:?}: {echo:?} covers {panel:?}");
    }

    fn assert_the_echo_is_in_its_own_place(shown: &mut Shown) {
        let view = shown.view;
        assert!(shown.is_seen::<EchoLine>(), "{view:?}");
        assert_eq!(shown.rect_of::<EchoLine>().min.y, ECHO_TOP_PX, "{view:?}");
    }

    #[test]
    fn the_echo_line_is_clear_of_the_filing_toast() {
        for view in ECHO_VIEWS {
            let mut shown = echo_home(view);
            assert_the_echo_is_in_its_own_place(&mut shown);
            raise_the_toast(&mut shown);
            let toast = shown.rect_of::<FiledToast>();
            assert_the_echo_is_clear_of(&mut shown, toast);
        }
    }

    #[test]
    fn at_1920_by_1080_the_echo_fits_at_the_foot_until_the_wall_closes() {
        let mut shown = echo_home(DESKTOP);
        set_the_tree_wall(&mut shown, true);
        let wall = tree_wall_rect(&mut shown);
        assert_the_echo_is_clear_of(&mut shown, wall);
        assert_eq!(shown.rect_of::<EchoLine>().max.y, 1080. - ECHO_FOOT_PX);
        set_the_tree_wall(&mut shown, false);
        assert_the_echo_is_in_its_own_place(&mut shown);
    }

    fn assert_the_echo_waits_for_the_tree_wall_to_close(shown: &mut Shown) {
        assert!(!tree_wall_rect(shown).is_empty());
        assert!(!shown.is_seen::<EchoLine>());
        set_the_tree_wall(shown, false);
        assert_the_echo_is_in_its_own_place(shown);
    }

    #[test]
    fn at_1280_by_720_and_720_by_400_one_echo_waits_until_dismissed_even_after_another_line() {
        for view in ECHO_VIEWS {
            let mut shown = echo_home(view);
            let echo = the_one::<EchoLine>(&mut shown.app);
            set_the_tree_wall(&mut shown, true);
            assert!(!shown.is_seen::<EchoLine>());
            raise_the_toast(&mut shown);
            assert!(shown.is_seen::<FiledToast>());
            // The filing line expires after ten real seconds. Echo has no
            // deadline, so neither waiting nor reading consumes its lifetime.
            shown
                .app
                .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                    std::time::Duration::from_secs(1),
                ));
            frames(&mut shown.app, 12);
            assert!(all::<FiledToast>(&mut shown.app).is_empty());
            assert_the_echo_waits_for_the_tree_wall_to_close(&mut shown);
            frames(&mut shown.app, 12);
            assert_eq!(the_one::<EchoLine>(&mut shown.app), echo);
            assert_the_echo_is_in_its_own_place(&mut shown);
            let dismiss = the_one::<DismissEchoButton>(&mut shown.app);
            press(&mut shown.app, dismiss);
            shown.settle();
            assert!(all::<EchoLine>(&mut shown.app).is_empty());
        }
    }

    #[test]
    fn the_echo_line_keeps_its_place_over_an_open_digest() {
        let mut shown = echo_home_with_the_digest(FULL_VIEW);
        let digest = shown.rect_of::<NewsPanel>();
        assert_the_echo_is_clear_of(&mut shown, digest);
        assert_the_echo_is_in_its_own_place(&mut shown);
    }

    #[test]
    fn on_a_small_screen_the_echo_line_waits_out_of_sight_for_the_digest_to_close() {
        let mut shown = echo_home_with_the_digest(SMALL_VIEW);
        assert!(!shown.is_seen::<EchoLine>());

        let close = shown.rect_of::<NewsClose>().center();
        shown.click(close);
        shown.settle();
        assert!(all::<NewsPanel>(&mut shown.app).is_empty());
        assert_the_echo_is_in_its_own_place(&mut shown);

        let dismiss = shown.rect_of::<DismissEchoButton>().center();
        shown.click(dismiss);
        shown.settle();
        assert!(all::<EchoLine>(&mut shown.app).is_empty());
    }

    fn close_the_digest_with_the_tree_wall_open(view: View) -> Shown {
        let mut shown = echo_home_with_the_digest(view);
        set_the_tree_wall(&mut shown, true);
        assert!(!shown.is_seen::<EchoLine>(), "{view:?}");
        close_the_digest(&mut shown);
        shown
    }

    #[test]
    fn the_echo_line_is_out_of_sight_while_the_digest_and_another_panel_leave_no_room() {
        for view in ECHO_VIEWS {
            let mut shown = close_the_digest_with_the_tree_wall_open(view);
            assert_the_echo_waits_for_the_tree_wall_to_close(&mut shown);

            let mut shown = echo_home_with_the_digest(view);
            raise_the_toast(&mut shown);
            assert!(!shown.is_seen::<EchoLine>(), "{view:?}");
        }
    }

    #[test]
    fn at_the_foot_of_the_screen_the_echo_line_stands_over_the_alerts() {
        let mut shown = echo_home(DESKTOP);
        let mut alerts = shown.app.world_mut().resource_mut::<HomeAlerts>();
        alerts.0.push(Alert {
            kind: AlertKind::Prompt,
            text: "The Echo: Hearth +1, day 35".to_owned(),
            place: None,
            day: 35,
        });
        set_the_tree_wall(&mut shown, true);
        let alert = shown.rect_of::<AlertButton>();
        assert_the_echo_is_clear_of(&mut shown, alert);
        let wall = tree_wall_rect(&mut shown);
        assert_the_echo_is_clear_of(&mut shown, wall);
    }

    #[test]
    fn the_echo_line_never_goes_up_into_the_top_row() {
        let line = Rect::new(400.0, 112.0, 880.0, 182.0);
        let wall = Rect::new(150.0, 112.0, 1130.0, 255.0);
        assert_eq!(clear_top(line, ECHO_TOP_PX..=350.0, &[]), Some(ECHO_TOP_PX));
        assert_eq!(clear_top(line, ECHO_TOP_PX..=350.0, &[wall]), Some(280.0));
        assert_eq!(clear_top(line, ECHO_TOP_PX..=90.0, &[wall]), None);
    }
}
