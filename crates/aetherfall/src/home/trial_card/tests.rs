use af_home::{
    command::HomeCommand,
    ids::BenchId,
    testkit::{act_accepted, from_state, state_of},
    time::dawn_of,
};

use super::{
    trial_homes::{LONG_COUNT, STORM_SALT, trial_and_call_sim, trial_sim},
    *,
};
use crate::{
    home::{
        cards::{CallBanner, StoryBox, add_cards},
        driver::HomeSpeed,
        home_app_with, reach_tick,
        ui_toggle::add_ui_toggle,
    },
    tests::tap,
};

fn trial_app(sim: af_home::sim::HomeSim) -> App {
    let mut app = home_app_with(sim);
    add_cards(&mut app);
    add_trial_card(&mut app);
    add_ui_toggle(&mut app);
    settle(&mut app);
    app
}

/// Enough frames for the held apply and for the card to follow it.
fn settle(app: &mut App) {
    for _ in 0..3 {
        app.update();
    }
}

fn press(app: &mut App, key: KeyCode) {
    tap(app, key);
    settle(app);
}

fn count<C: Component>(app: &mut App) -> usize {
    let world = app.world_mut();
    world.query_filtered::<(), With<C>>().iter(world).count()
}

fn call_views(app: &mut App) -> (usize, usize) {
    (count::<StoryBox>(app), count::<CallBanner>(app))
}

fn game(app: &App) -> &HomeGame {
    app.world().resource::<HomeGame>()
}

fn manners(app: &App) -> Vec<(String, TrialManner)> {
    let manners = &game(app).sim.ledger().trial_manners;
    manners
        .iter()
        .map(|(discovery, manner)| (discovery.clone(), *manner))
        .collect()
}

fn activate(app: &mut App, entity: Entity) {
    app.world_mut().trigger(Activate { entity });
    settle(app);
}

fn column(app: &mut App, wanted: TrialManner) -> Entity {
    let world = app.world_mut();
    world
        .query::<(Entity, &MannerColumn)>()
        .iter(world)
        .find_map(|(entity, column)| (column.0 == wanted).then_some(entity))
        .unwrap()
}

fn confirm(app: &mut App) -> Entity {
    let world = app.world_mut();
    let mut buttons = world.query_filtered::<Entity, With<ConfirmTrial>>();
    buttons.single(world).unwrap()
}

#[test]
fn the_card_says_what_each_choice_brings_before_it_is_made() {
    let data = HomeData::builtin().unwrap();
    let text = HomeText::builtin().unwrap();
    for (discovery, name) in [(LONG_COUNT, "Long Count"), (STORM_SALT, "Storm Salt")] {
        let words = TrialWords::of(discovery, &data, &text);
        let wanted = data.jobs.research.topic(discovery).unwrap().rival_names;
        let area = area_name(wanted, &text);
        assert_eq!(
            words.open,
            [
                format!("Ironcrown Trust +1 when {name} is proved."),
                format!(
                    "If no Weighing decides its use, Ironcrown bids: 100 Aether for {area}, 0 for any other use."
                ),
            ]
        );
        assert_eq!(
            words.closed[1],
            "If no Weighing decides its use, nobody bids: 100 Aether for any use."
        );
    }
}

#[test]
fn a_click_on_a_column_and_confirm_send_one_choice() {
    for manner in [TrialManner::Open, TrialManner::Closed] {
        let mut app = trial_app(trial_sim());
        let tick = game(&app).sim.tick();
        assert_eq!(count::<TrialCard>(&mut app), 1);
        let button = confirm(&mut app);
        assert!(app.world().get::<InteractionDisabled>(button).is_some());

        let picked = column(&mut app, manner);
        activate(&mut app, picked);
        assert!(app.world().get::<InteractionDisabled>(button).is_none());
        assert!(manners(&app).is_empty(), "a pick sends nothing");
        app.world_mut().trigger(Activate { entity: button });
        activate(&mut app, button);

        let action = HomeAction::ChooseTrial {
            discovery: LONG_COUNT.to_owned(),
            manner,
        };
        assert_eq!(game(&app).log.commands, [HomeCommand { tick, action }]);
        assert_eq!(manners(&app), [(LONG_COUNT.to_owned(), manner)]);
        assert_eq!(count::<TrialCard>(&mut app), 0);
    }
}

#[test]
fn the_arrows_pick_and_enter_confirms_only_what_is_picked() {
    let mut app = trial_app(trial_sim());
    press(&mut app, KeyCode::Enter);
    assert!(manners(&app).is_empty(), "Enter alone chooses nothing");

    press(&mut app, KeyCode::ArrowRight);
    press(&mut app, KeyCode::ArrowLeft);
    press(&mut app, KeyCode::Enter);

    assert_eq!(manners(&app), [(LONG_COUNT.to_owned(), TrialManner::Open)]);
}

#[test]
fn hidden_with_f1_the_card_takes_no_key() {
    let mut app = trial_app(trial_sim());
    press(&mut app, KeyCode::ArrowLeft);
    press(&mut app, KeyCode::F1);
    press(&mut app, KeyCode::Enter);
    assert!(manners(&app).is_empty());

    press(&mut app, KeyCode::F1);
    press(&mut app, KeyCode::Enter);
    assert_eq!(manners(&app), [(LONG_COUNT.to_owned(), TrialManner::Open)]);
}

#[test]
fn escape_puts_the_card_aside_and_the_hall_of_its_bench_brings_it_back() {
    let mut app = trial_app(trial_sim());
    press(&mut app, KeyCode::Escape);
    assert_eq!(count::<TrialCard>(&mut app), 0);
    assert!(game(&app).log.commands.is_empty());

    for (bench, shown) in [(1, 0), (0, 1)] {
        let place = Some(Place::BenchHall(BenchId(bench)));
        app.world_mut().resource_mut::<HomeSelection>().place = place;
        settle(&mut app);
        assert_eq!(count::<TrialCard>(&mut app), shown, "Bench {bench}");
    }
}

#[test]
fn put_aside_until_the_next_dawn_the_trial_is_closed_and_asks_no_more() {
    let mut app = trial_app(trial_sim());
    press(&mut app, KeyCode::Escape);
    app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::One;
    reach_tick(&mut app, dawn_of(6) + 1);
    settle(&mut app);

    assert_eq!(
        manners(&app),
        [(LONG_COUNT.to_owned(), TrialManner::Closed)]
    );
    app.world_mut().trigger(ShowTheTrial);
    settle(&mut app);
    assert_eq!(count::<TrialCard>(&mut app), 0);
}

#[test]
fn on_day_15_the_trial_stands_before_the_call_and_escape_shows_the_call() {
    let mut app = trial_app(trial_and_call_sim());
    assert_eq!(count::<TrialCard>(&mut app), 1);
    assert_eq!(call_views(&mut app), (0, 0));

    press(&mut app, KeyCode::Enter);
    assert!(game(&app).log.commands.is_empty(), "Enter is the Trial's");

    press(&mut app, KeyCode::Escape);
    assert_eq!(count::<TrialCard>(&mut app), 0);
    assert_eq!(call_views(&mut app), (1, 0));
    press(&mut app, KeyCode::Enter);
    assert_eq!(call_views(&mut app), (0, 1));

    app.world_mut().trigger(ShowTheTrial);
    settle(&mut app);
    assert_eq!(count::<TrialCard>(&mut app), 1);
    assert_eq!(call_views(&mut app), (0, 0), "the banner waits again");
}

#[test]
fn on_day_15_the_answer_brings_the_call_and_the_battle_follows() {
    let mut app = trial_app(trial_and_call_sim());
    // The first project passed its own Trial before Storm Salt was assigned.
    assert_eq!(
        manners(&app),
        [(LONG_COUNT.to_owned(), TrialManner::Closed)]
    );
    press(&mut app, KeyCode::ArrowLeft);
    press(&mut app, KeyCode::Enter);
    assert_eq!(
        manners(&app),
        [
            (LONG_COUNT.to_owned(), TrialManner::Closed),
            (STORM_SALT.to_owned(), TrialManner::Open),
        ]
    );
    assert_eq!(call_views(&mut app), (1, 0));

    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Enter);

    let sim = &game(&app).sim;
    assert_eq!(sim.tick(), dawn_of(16));
    assert_eq!(sim.ledger().prompts, [Prompt::AwaitResult]);
}

#[test]
fn going_to_the_battle_with_the_trial_put_aside_closes_it() {
    let mut app = trial_app(trial_and_call_sim());
    assert_eq!(
        manners(&app),
        [(LONG_COUNT.to_owned(), TrialManner::Closed)]
    );
    press(&mut app, KeyCode::Escape);
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Enter);

    assert_eq!(
        manners(&app),
        [
            (LONG_COUNT.to_owned(), TrialManner::Closed),
            (STORM_SALT.to_owned(), TrialManner::Closed),
        ]
    );
    assert_eq!(game(&app).sim.ledger().prompts, [Prompt::AwaitResult]);
    assert_eq!(count::<TrialCard>(&mut app), 0);
}

#[test]
fn an_event_is_answered_before_the_trial() {
    let asked = trial_sim();
    let mut state = state_of(&asked);
    let id = asked.data().events[0].id.clone();
    state.ledger.prompts.push(Prompt::Event { id });
    let sim = from_state(asked.data().clone(), asked.setup().clone(), state);
    let mut app = trial_app(sim);
    assert_eq!(count::<TrialCard>(&mut app), 0);

    app.world_mut().resource_mut::<HomeGame>().sim = trial_sim();
    settle(&mut app);
    assert_eq!(count::<TrialCard>(&mut app), 1);
}

#[test]
fn a_topic_answered_in_an_earlier_run_asks_nothing() {
    let mut sim = trial_sim();
    let choice = HomeAction::ChooseTrial {
        discovery: LONG_COUNT.to_owned(),
        manner: TrialManner::Closed,
    };
    act_accepted(&mut sim, choice);
    assert_eq!(count::<TrialCard>(&mut trial_app(sim)), 0);
}
