use std::{collections::BTreeMap, fs};

use af_home::{sim::HomeSim, time::dawn_of};
use bevy::{
    ecs::system::RunSystemOnce,
    picking::{hover::HoverMap, pointer::PointerId},
    prelude::*,
    ui_widgets::{Button, ButtonPlugin},
    window::PrimaryWindow,
};
use gt_settings::{Binding, DialogRowNode, Rebind, SetGameValue, Tooltip, TooltipsEnabled};

use super::{
    setting::TOOLTIPS_SETTING,
    words::{CATALOGUE, TipWords, TipWordsError},
};
use crate::{
    Action,
    home::{
        cards::{OpenTenderCard, card_homes::staged_at},
        covenant_scene::say_homes::staged_save,
        driver::HomeGame,
        hud::{DateText, PurseAether, PurseBenches, PurseHeadroom, PurseIncome},
        library::OpenLibrary,
        live_home_app,
        time_buttons::TimeButton,
        tree_wall::TreeWallOpen,
    },
    pause::MatchPhase,
    tests::{Scratch, tap},
    ui_feedback::Interactive,
    widgets::ui_fixtures::{
        add_ui_layout, load_theme_fonts, open_the_screen, point_at, rect_on_screen,
    },
};

const BUILTIN: &str = include_str!("../../../../../data/home/tooltips.ron");
/// What fits one line of a box, `ScreenStyle::tooltip_width` wide at its font.
const LINE_CHARS: usize = 52;
/// A key's name must come from the bindings, in braces.
const KEY_NAMES: [&str; 10] = [
    "Space", "Tab", "Escape", "Esc", "Enter", "Return", "Shift", "Ctrl", "Control", "Alt",
];

fn entries() -> BTreeMap<String, String> {
    ron::from_str(BUILTIN).expect("the built-in words")
}

fn parse(entries: &BTreeMap<String, String>) -> Result<TipWords, TipWordsError> {
    TipWords::parse(&ron::to_string(entries).expect("a map"))
}

#[test]
fn the_built_in_words_load() {
    assert!(TipWords::load(None).is_ok());
}

#[test]
fn a_missing_line_is_refused() {
    let mut entries = entries();
    entries.remove("date.about");

    let refused = parse(&entries);

    assert!(matches!(refused, Err(TipWordsError::Missing("date.about"))));
}

#[test]
fn a_line_that_nothing_shows_is_refused() {
    let mut entries = entries();
    entries.insert("nobody.reads".to_owned(), "Words.".to_owned());

    let refused = parse(&entries);

    assert!(matches!(refused, Err(TipWordsError::Unknown(key)) if key == "nobody.reads"));
}

#[test]
fn a_wrong_word_in_braces_is_refused() {
    let mut entries = entries();
    entries.insert("time.locked".to_owned(), "3x works from {date}.".to_owned());

    let refused = parse(&entries);

    assert!(matches!(
        refused,
        Err(TipWordsError::Slot {
            key: "time.locked",
            ..
        })
    ));
}

#[test]
fn every_line_is_short_enough_for_one_line_of_the_box() {
    let entries = entries();

    let long: Vec<_> = CATALOGUE
        .iter()
        .map(|line| (line.key, entries[line.key].chars().count()))
        .filter(|&(_, length)| length > LINE_CHARS)
        .collect();

    assert!(long.is_empty(), "{long:?}");
}

#[test]
fn no_line_names_a_key_as_a_fixed_letter() {
    let names_a_key = |word: &str| {
        let capital = word.len() == 1 && word.chars().all(|c| c.is_ascii_uppercase());
        let function = word
            .strip_prefix('F')
            .is_some_and(|number| !number.is_empty() && number.chars().all(|c| c.is_ascii_digit()));
        KEY_NAMES.contains(&word) || (capital && word != "A" && word != "I") || function
    };

    let named: Vec<_> = entries()
        .into_iter()
        .filter(|(_, line)| {
            line.split(|c: char| !c.is_ascii_alphanumeric())
                .any(names_a_key)
        })
        .collect();

    assert!(named.is_empty(), "{named:?}");
}

/// Live Home on a laid-out screen that the pointer can move over.
fn table(scratch: &Scratch) -> (App, Entity) {
    let mut app = live_home_app(scratch, |app| {
        add_ui_layout(app);
        app.add_plugins(ButtonPlugin);
        open_the_screen(app);
    });
    load_theme_fonts(&mut app);
    settle(&mut app);
    let world = app.world_mut();
    let screen = world
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(world)
        .expect("one window");
    (app, screen)
}

fn settle(app: &mut App) {
    for _ in 0..4 {
        app.update();
    }
}

fn stand(app: &mut App, sim: HomeSim) {
    app.world_mut().resource_mut::<HomeGame>().sim = sim;
    settle(app);
}

/// The components of each control on screen that has no words.
fn speechless(app: &mut App) -> Vec<String> {
    let world = app.world_mut();
    let controls: Vec<Entity> = world
        .query_filtered::<Entity, Or<(With<Button>, With<Interactive>, With<DialogRowNode>)>>()
        .iter(world)
        .collect();
    assert!(!controls.is_empty(), "the screen has no control to check");
    controls
        .into_iter()
        .filter(|&control| {
            world
                .get::<Tooltip>(control)
                .is_none_or(|tooltip| tooltip.about.is_empty())
        })
        .map(|control| components_of(world, control))
        .collect()
}

fn components_of(world: &World, entity: Entity) -> String {
    world
        .inspect_entity(entity)
        .expect("a living entity")
        .map(|component| component.name().to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

#[test]
fn every_control_of_a_new_month_has_words() {
    let scratch = Scratch::new("tooltips-day-1");
    let (mut app, _) = table(&scratch);

    assert_eq!(speechless(&mut app), Vec::<String>::new());
}

#[test]
fn every_control_of_day_8_has_words() {
    let scratch = Scratch::new("tooltips-day-8");
    let (mut app, _) = table(&scratch);
    stand(&mut app, staged_save("board_day8"));

    assert_eq!(speechless(&mut app), Vec::<String>::new());
}

#[test]
fn every_control_of_an_open_card_has_words() {
    let scratch = Scratch::new("tooltips-card");
    let (mut app, _) = table(&scratch);
    stand(&mut app, staged_at(dawn_of(11)));
    app.world_mut().write_message(OpenTenderCard);
    settle(&mut app);

    assert_eq!(speechless(&mut app), Vec::<String>::new());
}

#[test]
fn every_control_of_the_library_has_words() {
    let scratch = Scratch::new("tooltips-library");
    let (mut app, _) = table(&scratch);
    stand(&mut app, staged_save("board_day8"));
    app.world_mut().trigger(OpenLibrary { card: None });
    settle(&mut app);

    assert_eq!(speechless(&mut app), Vec::<String>::new());
}

#[test]
fn every_control_of_the_tree_wall_has_words() {
    let scratch = Scratch::new("tooltips-tree-wall");
    let (mut app, _) = table(&scratch);
    stand(&mut app, staged_save("board_day8"));
    app.world_mut().resource_mut::<TreeWallOpen>().0 = true;
    settle(&mut app);

    assert_eq!(speechless(&mut app), Vec::<String>::new());
}

#[test]
fn every_row_of_the_pause_menu_has_words() {
    let scratch = Scratch::new("tooltips-pause");
    let (mut app, _) = table(&scratch);
    stand(&mut app, staged_save("board_day8"));
    app.world_mut()
        .resource_mut::<NextState<MatchPhase>>()
        .set(MatchPhase::PauseMenu);
    settle(&mut app);

    assert_eq!(speechless(&mut app), Vec::<String>::new());
}

#[test]
fn quitting_from_home_says_that_the_game_is_saved() {
    let scratch = Scratch::new("tooltips-quit");
    let (mut app, _) = table(&scratch);
    stand(&mut app, staged_save("board_day8"));
    tap(&mut app, KeyCode::Escape);
    settle(&mut app);

    let world = app.world_mut();
    let saved = world
        .query_filtered::<&Tooltip, With<DialogRowNode>>()
        .iter(world)
        .find(|tooltip| tooltip.about == "Closes the game.")
        .and_then(|tooltip| tooltip.detail.clone());

    assert_eq!(saved.as_deref(), Some("Your game is saved first."));
}

fn has_words<M: Component>(app: &mut App) -> bool {
    let world = app.world_mut();
    let mut nodes = world.query_filtered::<Has<Tooltip>, With<M>>();
    let said: Vec<bool> = nodes.iter(world).collect();
    !said.is_empty() && said.into_iter().all(|has| has)
}

#[test]
fn the_date_and_the_purse_have_words() {
    let scratch = Scratch::new("tooltips-values");
    let (mut app, _) = table(&scratch);
    stand(&mut app, staged_save("board_day8"));

    assert!(has_words::<DateText>(&mut app));
    assert!(has_words::<PurseAether>(&mut app));
    assert!(has_words::<PurseIncome>(&mut app));
    assert!(has_words::<PurseBenches>(&mut app));
    assert!(has_words::<PurseHeadroom>(&mut app));
}

fn detail_of(app: &mut App, button: TimeButton) -> Option<String> {
    let world = app.world_mut();
    world
        .query::<(&TimeButton, &Tooltip)>()
        .iter(world)
        .find(|&(&found, _)| found == button)
        .expect("the button has words")
        .1
        .detail
        .clone()
}

#[test]
fn a_grey_triple_names_its_day() {
    let scratch = Scratch::new("tooltips-locked");
    let (mut app, _) = table(&scratch);
    stand(&mut app, staged_save("board_day8"));

    assert_eq!(
        detail_of(&mut app, TimeButton::Triple).as_deref(),
        Some("3x works from day 16.")
    );
}

#[test]
fn a_held_clock_says_what_holds_it() {
    let scratch = Scratch::new("tooltips-held");
    let (mut app, _) = table(&scratch);
    stand(&mut app, staged_save("board_day8"));
    app.world_mut()
        .resource_mut::<NextState<MatchPhase>>()
        .set(MatchPhase::PauseMenu);
    settle(&mut app);

    assert_eq!(
        detail_of(&mut app, TimeButton::PausePlay).as_deref(),
        Some("The clock waits while this menu is open.")
    );
}

#[test]
fn a_key_bound_anew_shows_in_the_box() {
    let scratch = Scratch::new("tooltips-rebound");
    let (mut app, _) = table(&scratch);
    stand(&mut app, staged_save("board_day8"));

    app.world_mut().write_message(Rebind {
        action: Action::HomePause,
        binding: Binding::Key(KeyCode::KeyP),
    });
    settle(&mut app);

    assert_eq!(
        detail_of(&mut app, TimeButton::PausePlay).as_deref(),
        Some("Key: P")
    );
}

#[test]
fn a_pause_key_on_the_menu_row_is_the_bound_one() {
    let scratch = Scratch::new("tooltips-menu-key");
    let (mut app, _) = table(&scratch);
    stand(&mut app, staged_save("board_day8"));
    tap(&mut app, KeyCode::Escape);
    settle(&mut app);

    let world = app.world_mut();
    let keys: Vec<String> = world
        .query_filtered::<&Tooltip, With<DialogRowNode>>()
        .iter(world)
        .filter_map(|tooltip| tooltip.detail.clone())
        .collect();

    assert!(keys.contains(&"Key: Escape".to_owned()), "{keys:?}");
}

fn choose(app: &mut App, value: &str) {
    app.world_mut().write_message(SetGameValue {
        key: TOOLTIPS_SETTING.to_owned(),
        value: value.to_owned(),
    });
    settle(app);
}

fn boxes_on(app: &App) -> bool {
    app.world().resource::<TooltipsEnabled>().0
}

#[test]
fn the_boxes_are_on_until_the_player_turns_them_off() {
    let scratch = Scratch::new("tooltips-switch");
    let (mut app, _) = table(&scratch);
    assert!(boxes_on(&app));

    choose(&mut app, "off");
    assert!(!boxes_on(&app));

    choose(&mut app, "on");
    assert!(boxes_on(&app));
}

#[test]
fn the_choice_is_stored_and_read_again() {
    let scratch = Scratch::new("tooltips-stored");
    let (mut app, _) = table(&scratch);
    choose(&mut app, "off");
    drop(app);

    let stored = fs::read_to_string(scratch.0.join("settings.txt")).expect("the settings file");
    let (app, _) = table(&scratch);

    assert!(stored.contains("game.tooltips = off"), "{stored}");
    assert!(!boxes_on(&app));
}

#[test]
fn a_click_through_a_value_reaches_the_city() {
    let scratch = Scratch::new("tooltips-see-through");
    let (mut app, screen) = table(&scratch);
    stand(&mut app, staged_save("board_day8"));
    let world = app.world_mut();
    let headroom = world
        .query_filtered::<Entity, With<PurseHeadroom>>()
        .single(world)
        .expect("one headroom line");
    let at = rect_on_screen(&app, headroom).center();

    point_at(&mut app, screen, at);
    point_at(&mut app, screen, at);

    let world = app.world_mut();
    let reaches = world
        .run_system_once(crate::input::pointer_reaches_scene)
        .expect("the run condition");
    let hovered: Vec<Entity> = world.resource::<HoverMap>()[&PointerId::Mouse]
        .keys()
        .copied()
        .collect();
    let stands_in_for_it = hovered.iter().any(|&hit| {
        world.get::<Node>(hit).is_none()
            && world.get::<ChildOf>(hit).map(ChildOf::parent) == Some(headroom)
    });
    assert!(reaches, "a value stops the pointer short of the city");
    assert!(
        stands_in_for_it,
        "nothing speaks for the value: {hovered:?}"
    );
}
