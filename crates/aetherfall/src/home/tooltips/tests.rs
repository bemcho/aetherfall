use std::{collections::BTreeMap, fs};

use af_home::{
    command::HomeAction,
    save::{save_text, write_save_text},
    sim::HomeSim,
    testkit::{act, act_accepted, home, month_after},
    time::dawn_of,
};
use bevy::{
    ecs::system::RunSystemOnce,
    input_focus::{InputFocus, InputFocusVisible},
    picking::{hover::HoverMap, pointer::PointerId},
    prelude::*,
    ui_widgets::Button,
};
use gt_save::{SaveTo, Slot};
use gt_settings::{
    Binding, Dialog, DialogAnswer, DialogRow, DialogRowNode, Question, Rebind, SetGameValue,
    Tooltip, TooltipSelection, TooltipsEnabled,
};

use super::{
    setting::TOOLTIPS_SETTING,
    words::{CATALOGUE, TipWords, TipWordsError},
};
use crate::{
    Action,
    home::{
        StartCardPlaceholder,
        cards::{OpenTenderCard, card_homes::staged_at},
        covenant_scene::say_homes::staged_save,
        driver::HomeGame,
        hud::{DateText, DocketTitle, PurseAether, PurseBenches, PurseHeadroom, PurseIncome},
        library::OpenLibrary,
        month_window::{DayCell, OpenTheMonth},
        next_step_line::NextStepLine,
        saved_games::{SlotList, SlotWindow, open_slot_window, slots_folder},
        table_fixture::{settle, stand, table},
        time_buttons::TimeButton,
        travel::ResultCard,
        tree_wall::TreeWallOpen,
        trial_card::trial_homes::trial_sim,
    },
    pause::MatchPhase,
    scene::HomeCover,
    tests::{Scratch, tap},
    ui_feedback::Interactive,
    widgets::ui_fixtures::{point_at, rect_on_screen},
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
    entries.insert(
        "time.locked".to_owned(),
        "3x works from day {day}.".to_owned(),
    );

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
        .map(|(_, component)| component.name().to_string())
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
fn every_control_of_a_trial_has_words() {
    let scratch = Scratch::new("tooltips-trial");
    let (mut app, _) = table(&scratch);
    stand(&mut app, trial_sim());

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
fn every_control_of_the_month_has_words() {
    let scratch = Scratch::new("tooltips-the-month");
    let (mut app, _) = table(&scratch);
    stand(&mut app, staged_save("board_day8"));
    app.world_mut().trigger(OpenTheMonth);
    settle(&mut app);

    assert_eq!(speechless(&mut app), Vec::<String>::new());
    assert!(has_words::<DayCell>(&mut app));
    assert!(has_words::<DocketTitle>(&mut app));
    assert!(has_words::<NextStepLine>(&mut app));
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

/// The words of the start card of `sim`, which stands at its first dawn.
fn start_card_says(app: &mut App, mut sim: HomeSim) -> String {
    sim.step(&[]);
    stand(app, sim);
    let world = app.world_mut();
    let mut cards = world.query_filtered::<&Tooltip, With<StartCardPlaceholder>>();
    cards.single(world).expect("one start card").about.clone()
}

#[test]
fn the_start_card_says_the_same_true_words_in_every_month() {
    let scratch = Scratch::new("tooltips-start-card");
    let (mut app, _) = table(&scratch);
    let mut finished = staged_save("free_use_d46");
    act_accepted(&mut finished, HomeAction::CloseMonth);

    for month in [home(), month_after(&finished)] {
        assert_eq!(
            start_card_says(&mut app, month),
            "A new Month is ready to start."
        );
    }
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
        Some("3x works from Day 16 of 45.")
    );
}

/// The clock has the story's date; its words name the day as The Month counts it.
#[test]
fn the_words_of_the_date_count_the_day_as_the_month_does() {
    let scratch = Scratch::new("tooltips-date");
    let (mut app, _) = table(&scratch);
    stand(&mut app, staged_save("board_day8"));
    settle(&mut app);

    let world = app.world_mut();
    let mut dates = world.query_filtered::<&Tooltip, With<DateText>>();
    let words = dates.single(world).expect("one date with words");
    assert_eq!(words.detail.as_deref(), Some("The Month: Day 8 of 45."));
}

#[test]
fn a_held_clock_says_what_holds_it() {
    let scratch = Scratch::new("tooltips-held");
    let (mut app, _) = table(&scratch);
    // A new Month opens its start card on its first step.
    app.world_mut().resource_mut::<HomeGame>().sim.step(&[]);
    settle(&mut app);

    assert_eq!(
        detail_of(&mut app, TimeButton::PausePlay).as_deref(),
        Some("Answer the open card first.")
    );
}

#[test]
fn the_2x_button_names_its_key() {
    let scratch = Scratch::new("tooltips-double-key");
    let (mut app, _) = table(&scratch);
    stand(&mut app, staged_save("board_day8"));

    assert_eq!(
        detail_of(&mut app, TimeButton::Double).as_deref(),
        Some("Key: -")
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

/// The first line of the box of each row of the dialog marked `M`, from the top.
fn rows_say<M: Component>(app: &mut App) -> Vec<String> {
    let world = app.world_mut();
    let dialog = world
        .query_filtered::<Entity, (With<Dialog>, With<M>)>()
        .single(world)
        .expect("one such dialog");
    let mut rows: Vec<(usize, String)> = world
        .query::<(&DialogRowNode, &Tooltip)>()
        .iter(world)
        .filter(|(row, _)| row.dialog == dialog)
        .map(|(row, tooltip)| (row.row, tooltip.about.clone()))
        .collect();
    rows.sort();
    rows.into_iter().map(|(_, words)| words).collect()
}

#[test]
fn the_save_window_tells_an_empty_slot_from_a_saved_game() {
    let scratch = Scratch::new("tooltips-slots");
    let (mut app, _) = table(&scratch);
    stand(&mut app, staged_save("board_day8"));
    app.world_mut().write_message(SaveTo(Slot::Player(1)));
    tap(&mut app, KeyCode::Escape);
    app.world_mut()
        .run_system_cached_with(open_slot_window, SlotList::Save)
        .expect("the window opens");
    settle(&mut app);

    assert_eq!(
        rows_say::<SlotWindow>(&mut app)[..2],
        ["A saved game.", "An empty place for a save."]
    );
}

#[test]
fn a_kept_months_row_says_that_it_opens_the_summary() {
    let mut month = staged_save("free_use_d46");
    act(&mut month, HomeAction::CloseMonth);
    let kept = save_text(&month.save());
    assert_eq!(
        a_kept_months_row_says("tooltips-finished", &kept),
        "A finished Month. Opens its summary."
    );
}

#[test]
fn a_kept_months_row_that_cannot_be_opened_promises_no_summary() {
    assert_eq!(
        a_kept_months_row_says("tooltips-finished-damaged", "not a save"),
        "A saved game."
    );
}

/// What the Load window says of a kept Month whose file holds `text`.
fn a_kept_months_row_says(name: &str, text: &str) -> String {
    let scratch = Scratch::new(name);
    let (mut app, _) = table(&scratch);
    let save = app.world().resource::<HomeGame>().save_path.clone();
    let kept = slots_folder(&save).join("finished-1-0000000000000001.ron");
    write_save_text(&kept, text).expect("kept");
    tap(&mut app, KeyCode::Escape);
    app.world_mut()
        .run_system_cached_with(open_slot_window, SlotList::Load)
        .expect("the window opens");
    settle(&mut app);

    let world = app.world_mut();
    let row = world
        .query_filtered::<&Dialog, With<SlotWindow>>()
        .single(world)
        .expect("the Load window")
        .rows
        .iter()
        .position(|row| row.name.starts_with("Finished Month"))
        .expect("the kept Month's row");
    rows_say::<SlotWindow>(&mut app).swap_remove(row)
}

#[test]
fn the_result_card_says_that_the_result_counts() {
    let scratch = Scratch::new("tooltips-result");
    let (mut app, _) = table(&scratch);
    let rows = vec![DialogRow::new("Back to the Table")];
    app.world_mut()
        .spawn((Dialog { rows, ..default() }, ResultCard));
    settle(&mut app);

    assert_eq!(
        rows_say::<ResultCard>(&mut app),
        ["Goes back to the city. The result counts."]
    );
}

fn selected(app: &App) -> Option<Entity> {
    app.world().resource::<TooltipSelection>().0
}

fn node_of_row(app: &mut App, wanted: usize) -> Entity {
    let world = app.world_mut();
    world
        .query::<(Entity, &DialogRowNode)>()
        .iter(world)
        .find(|(_, row)| row.row == wanted)
        .expect("the row is drawn")
        .0
}

#[test]
fn the_box_goes_with_the_row_that_the_keys_light() {
    let scratch = Scratch::new("tooltips-lit-row");
    let (mut app, _) = table(&scratch);
    stand(&mut app, staged_save("board_day8"));
    tap(&mut app, KeyCode::Escape);
    settle(&mut app);
    assert_eq!(selected(&app), Some(node_of_row(&mut app, 0)));

    tap(&mut app, KeyCode::ArrowDown);
    settle(&mut app);
    assert_eq!(selected(&app), Some(node_of_row(&mut app, 1)));
}

#[test]
fn the_box_goes_with_the_lit_answer_of_a_question() {
    let scratch = Scratch::new("tooltips-lit-answer");
    let (mut app, _) = table(&scratch);
    stand(&mut app, staged_save("board_day8"));
    let sure = Question {
        text: "Sure?".to_owned(),
        hint: String::new(),
        yes: "Yes".to_owned(),
        no: "No".to_owned(),
    };
    let row = DialogRow {
        confirm: Some(sure),
        ..DialogRow::new("Ask")
    };
    app.world_mut().spawn(Dialog {
        rows: vec![row],
        ..default()
    });
    settle(&mut app);
    tap(&mut app, KeyCode::Enter);
    settle(&mut app);
    assert!(is_selected_answer_yes(&app));

    tap(&mut app, KeyCode::ArrowRight);
    settle(&mut app);
    assert!(!is_selected_answer_yes(&app));
}

fn is_selected_answer_yes(app: &App) -> bool {
    let lit = selected(app).expect("an answer is lit");
    let answer = app.world().get::<DialogAnswer>(lit);
    answer.expect("the lit node is an answer").yes
}

#[test]
fn resume_names_no_key() {
    let scratch = Scratch::new("tooltips-resume");
    let (mut app, _) = table(&scratch);
    stand(&mut app, staged_save("board_day8"));
    tap(&mut app, KeyCode::Escape);
    settle(&mut app);

    let resume = node_of_row(&mut app, 0);
    let words = app
        .world()
        .get::<Tooltip>(resume)
        .expect("Resume has words");
    // A Pause key bound anew opens the menu and does not close it.
    assert_eq!(words.detail, None);
}

#[test]
fn the_box_goes_with_the_focus_ring_and_never_through_the_loading_cover() {
    let scratch = Scratch::new("tooltips-focus");
    let (mut app, _) = table(&scratch);
    stand(&mut app, staged_save("board_day8"));
    let button = app.world_mut().spawn(Node::default()).id();
    app.insert_resource(InputFocus::from_entity(button));
    app.insert_resource(InputFocusVisible(false));
    settle(&mut app);
    assert_eq!(selected(&app), None, "a focus without its ring");

    app.insert_resource(InputFocusVisible(true));
    settle(&mut app);
    assert_eq!(selected(&app), Some(button));

    app.world_mut().spawn(HomeCover);
    settle(&mut app);
    assert_eq!(selected(&app), None, "a box over the loading cover");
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
