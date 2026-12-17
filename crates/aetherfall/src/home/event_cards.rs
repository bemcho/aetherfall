//! The card of an open event and the Echo line (M17 Task 10; V2 L1548, L1570 to L1576).
//!
//! The event card is modal, as the event holds the Home clock until it is answered. It follows the
//! ledger, so a load shows it again. It has one button per choice and pick, with what that answer
//! will do under it. An answer cannot be undone, so no button is the default and Enter presses
//! nothing, on this card or on one it covers. Escape does not close it.
//!
//! The Echo line holds nothing up: it stands under the top row until it is dismissed.

use af_home::{
    command::{HomeAction, Prompt},
    events::{self, ScriptedEvent},
    sim::HomeSim,
};
use bevy::{prelude::*, text::LineBreak, ui::InteractionDisabled, ui_widgets::Activate};
use gt_settings::settings_closed;

use super::{
    BELOW_TOP_ROW_PX, HomeScene, HomeSystems,
    driver::{HomeGame, HomeLook},
    text::{ChoiceRow, HomeText, event_body, event_rows, event_title},
    ui_toggle::home_ui_shown,
};
use crate::{
    pause::pause_closed,
    ui_theme::{ACTION_HEIGHT_PX, UiFont, UiTheme},
    widgets::{self, MODAL_LAYER, PANEL_MARGIN_PX, PANEL_PAD_PX},
};

// No mockup draws the event card: it takes the close dialog's look (Board 11).
const CARD_WIDTH_PX: f32 = 520.0;
const CARD_MAX_WIDTH_PERCENT: f32 = 96.0;
const CARD_PAD_PX: f32 = 20.0;
const CARD_GAP_PX: f32 = 12.0;
const TITLE_PX: f32 = 24.0;
const ROW_RULE_PX: f32 = 1.0;
const ROW_GAP_PX: f32 = 6.0;
// Under the date row and the news row, where the filing toast and the tree wall also start.
const ECHO_TOP_PX: f32 = BELOW_TOP_ROW_PX + ACTION_HEIGHT_PX + PANEL_MARGIN_PX;

/// The card of the open event with this id.
#[derive(Component, Clone, PartialEq, Eq, Debug)]
pub struct EventCard(pub String);

/// The rows the card shows; it is rebuilt when they change.
#[derive(Component, Clone, PartialEq, Eq, Debug)]
struct EventRows(Vec<ChoiceRow>);

/// A choice's button, with the answer it sends.
#[derive(Component)]
struct ChoiceButton(HomeAction);

/// The Echo's line at top centre.
#[derive(Component)]
pub struct EchoLine;

#[derive(Component)]
struct DismissEchoButton;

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

/// The title and the body, then one row per choice and pick.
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
    let body = event_body(&event.0, text);
    spawn_wrapped(commands, card, theme, body, UiTheme::PRIMARY_TEXT);
    for row in &rows.0 {
        spawn_choice_row(commands, card, theme, row);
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
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(CARD_GAP_PX),
        padding: UiRect::all(Val::Px(CARD_PAD_PX)),
        ..default()
    }
}

/// A ruled row: the choice's button, and under it what the answer will do.
fn spawn_choice_row(commands: &mut Commands, card: Entity, theme: &UiTheme, row: &ChoiceRow) {
    let ruled = commands
        .spawn((
            ChildOf(card),
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(ROW_GAP_PX),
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

fn dismiss_the_echo(_activate: On<Activate>, mut game: ResMut<HomeGame>) {
    let dismiss = HomeAction::Dismiss(Prompt::Echo);
    if !game.outbox.contains(&dismiss) {
        game.outbox.push(dismiss);
    }
}

#[cfg(test)]
mod tests {
    use af_home::{
        data::HomeData,
        save::{read_save, save_text, write_save_text},
        testkit::{from_state, open_event, refusal, state_of, with_purse},
    };

    use super::*;
    use crate::{
        home::{
            cards::{FreeUsePanel, add_cards, card_homes::free_use_sim},
            covenant_scene::say_homes::after_the_say,
            driver::HomeSpeed,
            home_app_mounting, home_app_with, hud,
            news_panel::add_news,
        },
        tests::{Scratch, tap},
        widgets::{
            Draggable, add_widgets,
            ui_fixtures::{
                SCREEN, add_ui_layout, load_theme_fonts, open_the_screen, rect_on_screen,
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

    /// The same day with the Echo waiting to be dismissed, as its dawn leaves it.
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
        let mut app = app_on(home_with_the_card(FEVER));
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
        let mut app = app_on(home_with_the_card(FEVER));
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

    /// Home over `sim` with the HUD and the news row, laid out on a screen with the real fonts.
    fn laid_out(sim: HomeSim) -> App {
        let mut app = home_app_mounting(sim, |app| {
            app.insert_resource(HomeText::builtin().unwrap());
            add_ui_layout(app);
            add_widgets(app);
            hud::add_hud(app);
            let live_home = ["aetherfall", "--home"].map(str::to_owned);
            add_news(app, &crate::args::parse(&live_home).unwrap());
            add_event_cards(app);
        });
        open_the_screen(&mut app);
        load_theme_fonts(&mut app);
        frames(&mut app, 4);
        app
    }

    fn inside(outer: Rect, inner: Rect) -> bool {
        outer.contains(inner.min) && outer.contains(inner.max)
    }

    #[test]
    fn the_event_card_fits_the_screen_and_holds_its_words() {
        for id in [
            "proof-hall-failure",
            FEVER,
            "mist-net-tear",
            "lantern-bloom",
            "old-script-found",
        ] {
            let mut app = laid_out(home_with_the_card(id));
            let card = the_one::<EventCard>(&mut app);
            let card = rect_on_screen(&app, card);
            let screen = Rect::from_corners(Vec2::ZERO, SCREEN.as_vec2());
            assert!(inside(screen, card), "{id}: {card:?}");
            for part in parts_of::<EventCard>(&mut app) {
                if app.world().get::<Text>(part).is_some() {
                    let words = rect_on_screen(&app, part);
                    assert!(!words.is_empty(), "{id}: a text takes no room");
                    assert!(inside(card, words), "{id}: {words:?} leaves {card:?}");
                }
            }
        }
    }

    #[test]
    fn the_echo_line_covers_no_other_panel() {
        let mut app = laid_out(home_with_the_echo());
        let echo = the_one::<EchoLine>(&mut app);
        let echo_rect = rect_on_screen(&app, echo);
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
            let rect = rect_on_screen(&app, panel);
            assert!(
                echo_rect.intersect(rect).is_empty(),
                "the Echo line {echo_rect:?} covers {rect:?}"
            );
        }
    }
}
