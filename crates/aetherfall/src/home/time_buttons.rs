//! Pause, play, 2x and 3x beside the date (owner, 23/12/2026 and 02/01/2027). Play is the normal
//! speed. The one in effect stays pressed in until another is, whatever set it: a press runs the same
//! functions as the speed keys (`input`), and every look is read from the game each frame.

use bevy::{ecs::system::SystemParam, prelude::*, ui::UiSystems, ui_widgets::Activate};
use gt_settings::SettingsOpen;

pub(super) use crate::time_buttons::TimeButton;
use crate::{
    AppState,
    pause::MatchPhase,
    time_buttons::{
        BareButtons, ButtonRoom, ButtonStand, ClockMoves, DressedButtons, TimeButtonNodes,
        TimeSigns, button_row, dress_buttons, row_px, spawn_time_button,
    },
    ui_feedback::UiFeedbackSystems,
    ui_theme::UiTheme,
};

use super::{
    cards::BenchPanelCard,
    driver::{HomeGame, HomeLook, HomeReplay, HomeSystems},
    hud::{self, ClockButtonRow, ClockButtons, ClockPanel, DateText, HomeHud},
    input::{PreviousSpeed, set_speed, toggle_pause},
    text::{longest_clock_line, speed_label},
};

/// Every sign of IBM Plex Mono is this part of the font's size wide.
const MONO_SIGN_WIDTH: f32 = 0.6;
pub(super) const FULL_ROW_PX: f32 = row_px(ButtonRoom::Full);
pub(super) const SLIM_ROW_PX: f32 = row_px(ButtonRoom::Slim);

/// A button that stands after the four, in their row. It takes their height, and the clock panel
/// counts its room.
#[derive(Component, Default)]
pub(super) struct BesideTheTimeButtons;

impl From<ClockButtons> for ButtonRoom {
    fn from(buttons: ClockButtons) -> Self {
        match buttons {
            ClockButtons::Full => Self::Full,
            ClockButtons::Slim => Self::Slim,
            ClockButtons::Compact => Self::Compact,
        }
    }
}

/// What holds the clock, so that a press cannot move it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ClockHold {
    Replay,
    PauseMenu,
    Settings,
    ClosedMonth,
    BenchPanel,
    Card,
}

/// What can stand between a press and the clock.
#[derive(SystemParam)]
pub(super) struct ClockHolds<'w, 's> {
    replay: Option<Res<'w, HomeReplay>>,
    phase: Option<Res<'w, State<MatchPhase>>>,
    settings: Option<Res<'w, SettingsOpen>>,
    bench_panels: Query<'w, 's, (), With<BenchPanelCard>>,
}

impl ClockHolds<'_, '_> {
    /// The first thing that holds the clock. A closed Month takes no step ever again, whatever lies
    /// over it. A replay reads no keys, the Pause menu and Settings hold the clock, the Bench panel
    /// pauses it every frame, and under a blocking card it takes no step.
    pub(super) fn hold(&self, game: &HomeGame) -> Option<ClockHold> {
        let menu_open = self
            .phase
            .as_ref()
            .is_some_and(|phase| *phase.get() == MatchPhase::PauseMenu);
        [
            (game.sim.ledger().closed, ClockHold::ClosedMonth),
            (self.replay.is_some(), ClockHold::Replay),
            (menu_open, ClockHold::PauseMenu),
            (self.settings.is_some(), ClockHold::Settings),
            (!self.bench_panels.is_empty(), ClockHold::BenchPanel),
            (game.sim.blocked(), ClockHold::Card),
        ]
        .into_iter()
        .find_map(|(holds, hold)| holds.then_some(hold))
    }

    fn clock(&self, game: &HomeGame) -> ClockMoves {
        match self.hold(game) {
            None => ClockMoves::Now,
            Some(ClockHold::ClosedMonth) => ClockMoves::NoMore,
            Some(_) => ClockMoves::Later,
        }
    }
}

/// Mounts the buttons on each clock panel that appears, behind its date. An observer of the panel
/// would run before the date is its child, and put them in front.
pub(super) fn add_time_buttons(app: &mut App) {
    app.init_resource::<PreviousSpeed>()
        .add_systems(
            Update,
            (
                add_buttons_beside_the_date,
                dress_time_buttons.before(UiFeedbackSystems::Animate),
                // After the feedback, which dims and restores a label's ink on its own.
                draw_time_signs.after(UiFeedbackSystems::Animate),
            )
                .chain()
                .in_set(HomeSystems::Sync)
                .run_if(resource_exists::<HomeGame>),
        )
        .add_systems(
            PostUpdate,
            fit_time_buttons
                .after(hud::FitWindows)
                .before(UiSystems::Layout)
                .run_if(in_state(AppState::Home)),
        );
}

/// The date takes the room of its longest line, or each press would move the buttons away from
/// under the pointer: "Paused" is longer than "1x".
pub(super) fn add_buttons_beside_the_date(
    panels: Query<(Entity, &Children), Added<ClockPanel>>,
    mut dates: Query<&mut Node, With<DateText>>,
    game: Res<HomeGame>,
    theme: Res<UiTheme>,
    assets: Res<AssetServer>,
    look: Res<HomeLook>,
    mut commands: Commands,
) {
    let signs = longest_clock_line(&look.text, &game.sim) as f32;
    let date_width = (signs * MONO_SIGN_WIDTH * UiTheme::HUD_TEXT_PX).ceil();
    for (panel, children) in &panels {
        for &child in children {
            if let Ok(mut date) = dates.get_mut(child) {
                date.min_width = px(date_width);
            }
        }
        // The row is pickable, so a click between two buttons does not reach the city.
        let row = commands
            .spawn((HomeHud, ClockButtonRow, ChildOf(panel), button_row()))
            .id();
        for button in TimeButton::ALL {
            let number = button.number(|speed| speed_label(&look.text, speed));
            let mut spawned =
                spawn_time_button(&mut commands, row, button, button, number, &theme, &assets);
            spawned.insert(HomeHud).observe(press_time_button);
        }
        commands.entity(panel).insert(ClockButtons::default());
    }
}

fn press_time_button(
    activate: On<Activate>,
    buttons: Query<&TimeButton>,
    mut game: ResMut<HomeGame>,
    mut previous: ResMut<PreviousSpeed>,
) {
    let Ok(&button) = buttons.get(activate.entity) else {
        return;
    };
    match button {
        pressed if pressed.speed() == game.speed => {}
        TimeButton::Pause => toggle_pause(&mut game, &mut previous),
        other => set_speed(&mut game, &mut previous, other.speed()),
    }
}

fn dress_time_buttons(
    game: Res<HomeGame>,
    holds: ClockHolds,
    mut buttons: BareButtons<TimeButton>,
    mut commands: Commands,
) {
    let clock = holds.clock(&game);
    dress_buttons(&mut buttons, &mut commands, |&button| {
        ButtonStand::of(button, game.speed, clock)
    });
}

fn draw_time_signs(buttons: DressedButtons<TimeButton>, mut signs: TimeSigns) {
    for (entity, &button, &skin, disabled) in &buttons {
        signs.draw(entity, button, skin, disabled);
    }
}

fn fit_time_buttons(
    panels: Query<&ClockButtons>,
    buttons: Query<(Entity, &TimeButton)>,
    beside: Query<Entity, With<BesideTheTimeButtons>>,
    mut nodes: TimeButtonNodes,
) {
    let Ok(&room) = panels.single() else {
        return;
    };
    for (entity, &button) in &buttons {
        nodes.fit(entity, button, room.into());
    }
    for entity in &beside {
        nodes.fit_beside(entity, room.into());
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use af_home::{
        command::{HomeAction, HomeCommand, Prompt},
        sim::HomeSim,
        testkit::{home, run_to_tick, start_day1},
        time::dusk_of,
    };
    use bevy::{
        ecs::schedule::SingleThreadedExecutor, time::TimeUpdateStrategy, ui::InteractionDisabled,
        ui_widgets::ButtonPlugin, window::PrimaryWindow,
    };
    use gt_save::{Loaded, Slot};

    use super::*;
    use crate::{
        home::{
            covenant_scene::say_homes::staged_save,
            driver::HomeSpeed,
            hud_alerts::HomeAlerts,
            hud_model::{Alert, AlertKind},
            live_home_app, live_home_playtest_app,
            news_panel::{NewsButton, NewsSwitchButton},
        },
        tests::{Scratch, logged_by, tap},
        time_buttons::{BUTTON_PX, COMPACT_BUTTON_HEIGHT_PX},
        ui_feedback::Skin,
        ui_theme::{ButtonLook, icons::StrokeIcon},
        widgets::{
            Draggable,
            ui_fixtures::{
                SCREEN, add_ui_layout, load_theme_fonts, open_the_screen, press_at, rect_on_screen,
                release, resize_view,
            },
        },
    };
    use TimeButton::{Double, Pause, Play, Triple};

    const SPEEDS: [HomeSpeed; 4] = [
        HomeSpeed::Paused,
        HomeSpeed::One,
        HomeSpeed::Two,
        HomeSpeed::Three,
    ];
    const FIXED_STEP: Duration = Duration::from_millis(50);

    /// A new Month in live Home before its first step, on a laid-out screen. Its time stands still,
    /// so only what a test does changes anything.
    fn live_table(scratch: &Scratch) -> (App, Entity) {
        let mut app = live_home_app(scratch, |app| {
            add_ui_layout(app);
            app.add_plugins(ButtonPlugin);
            open_the_screen(app);
        });
        load_theme_fonts(&mut app);
        // `logged_by` hears only the calling thread.
        app.edit_schedule(PreUpdate, |schedule| {
            schedule.set_executor(SingleThreadedExecutor::new());
        });
        app.edit_schedule(Update, |schedule| {
            schedule.set_executor(SingleThreadedExecutor::new());
        });
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        settle(&mut app);
        let world = app.world_mut();
        let screen = world
            .query_filtered::<Entity, With<PrimaryWindow>>()
            .single(world)
            .unwrap();
        (app, screen)
    }

    /// Lets Home's time run until `reached`, then holds it again.
    fn run_until(app: &mut App, reached: impl Fn(&HomeGame) -> bool) {
        app.insert_resource(TimeUpdateStrategy::ManualDuration(FIXED_STEP));
        for _ in 0..400 {
            if reached(app.world().resource::<HomeGame>()) {
                app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
                settle(app);
                return;
            }
            app.update();
        }
        panic!("Home never got there");
    }

    fn settle(app: &mut App) {
        for _ in 0..4 {
            app.update();
        }
    }

    /// Day 8 with no card open. The save is from a game that had not unlocked 3x yet.
    fn day_8() -> HomeSim {
        staged_save("board_day8")
    }

    /// The first day with no card open.
    fn day_1() -> HomeSim {
        let mut sim = home();
        start_day1(&mut sim);
        sim
    }

    fn act(sim: &mut HomeSim, action: HomeAction) {
        let tick = sim.tick();
        sim.apply_held(&[HomeCommand { tick, action }]);
    }

    fn stand(app: &mut App, sim: HomeSim, speed: HomeSpeed) {
        app.world_mut().resource_mut::<HomeGame>().sim = sim;
        set_the_speed(app, speed);
    }

    /// As any other system would, past the buttons and the keys. From a pause, play goes to 3x.
    fn set_the_speed(app: &mut App, speed: HomeSpeed) {
        app.world_mut().resource_mut::<HomeGame>().speed = speed;
        app.world_mut().resource_mut::<PreviousSpeed>().0 = match speed {
            HomeSpeed::Paused => HomeSpeed::Three,
            running => running,
        };
        settle(app);
    }

    fn speed(app: &App) -> HomeSpeed {
        app.world().resource::<HomeGame>().speed
    }

    fn entity_of(app: &mut App, kind: TimeButton) -> Entity {
        let world = app.world_mut();
        world
            .query::<(Entity, &TimeButton)>()
            .iter(world)
            .find(|&(_, &found)| found == kind)
            .expect("the button")
            .0
    }

    fn click(app: &mut App, screen: Entity, kind: TimeButton) {
        let button = entity_of(app, kind);
        let at = rect_on_screen(app, button).center();
        press_at(app, screen, at);
        release(app, screen);
    }

    fn with_look(app: &mut App, look: ButtonLook) -> Vec<TimeButton> {
        TimeButton::ALL
            .into_iter()
            .filter(|&kind| {
                let button = entity_of(app, kind);
                *app.world().get::<Skin>(button).unwrap() == Skin::Button(look)
            })
            .collect()
    }

    fn in_effect(app: &mut App) -> Vec<TimeButton> {
        with_look(app, ButtonLook::BrassIn)
    }

    fn going_on(app: &mut App) -> Vec<TimeButton> {
        with_look(app, ButtonLook::BrassInDimmed)
    }

    fn grey(app: &mut App) -> Vec<TimeButton> {
        TimeButton::ALL
            .into_iter()
            .filter(|&kind| {
                let button = entity_of(app, kind);
                app.world().get::<InteractionDisabled>(button).is_some()
            })
            .collect()
    }

    fn sign_of(app: &mut App, kind: TimeButton) -> String {
        let button = entity_of(app, kind);
        let world = app.world_mut();
        let mut children = world.query::<&Children>();
        let image = children
            .query(world)
            .iter_descendants(button)
            .find_map(|part| world.get::<ImageNode>(part))
            .expect("a sign");
        image.image.path().expect("a loaded mask").to_string()
    }

    fn speed_lines(log: &str) -> Vec<&str> {
        log.lines()
            .filter_map(|line| line.find("Home speed").map(|start| &line[start..]))
            .collect()
    }

    /// Whether neither the entity nor anything above it is hidden.
    fn shown(app: &App, entity: Entity) -> bool {
        let world = app.world();
        std::iter::successors(Some(entity), |&child| {
            world.get::<ChildOf>(child).map(ChildOf::parent)
        })
        .all(|node| world.get::<Visibility>(node) != Some(&Visibility::Hidden))
    }

    #[test]
    fn a_click_does_what_the_key_does_and_logs_the_same() {
        let scratch = Scratch::new("time-buttons-as-keys");
        let (mut app, screen) = live_table(&scratch);
        stand(&mut app, day_1(), HomeSpeed::Paused);
        for start in SPEEDS {
            for (kind, code) in [
                (Pause, KeyCode::Space),
                (Play, KeyCode::Digit0),
                (Double, KeyCode::Minus),
                (Triple, KeyCode::Equal),
            ] {
                if kind.speed() == start {
                    continue;
                }
                set_the_speed(&mut app, start);
                let by_key = logged_by(&scratch, || tap(&mut app, code));
                let (keyed, lit_by_key) = (speed(&app), in_effect(&mut app));
                set_the_speed(&mut app, start);
                let by_click = logged_by(&scratch, || click(&mut app, screen, kind));
                assert_eq!(speed(&app), keyed, "{kind:?} at {start:?}");
                assert_eq!(in_effect(&mut app), lit_by_key, "{kind:?} at {start:?}");
                assert_eq!(speed_lines(&by_click), speed_lines(&by_key));
                assert_eq!(speed_lines(&by_key).len(), 1, "{by_key}");
            }
        }
    }

    #[test]
    fn a_button_sets_its_speed_and_a_second_press_changes_nothing() {
        let scratch = Scratch::new("time-buttons-second-press");
        let (mut app, screen) = live_table(&scratch);
        stand(&mut app, day_1(), HomeSpeed::One);
        for kind in [Double, Triple, Pause, Play, Triple, Double, Pause] {
            click(&mut app, screen, kind);
            assert_eq!(speed(&app), kind.speed());
            assert_eq!(in_effect(&mut app), [kind]);
            let again = logged_by(&scratch, || click(&mut app, screen, kind));
            assert_eq!(speed(&app), kind.speed(), "again {kind:?}");
            assert_eq!(in_effect(&mut app), [kind]);
            assert!(speed_lines(&again).is_empty(), "{again}");
        }
    }

    #[test]
    fn twice_the_speed_works_from_the_first_day() {
        let scratch = Scratch::new("time-buttons-double-day-1");
        let (mut app, screen) = live_table(&scratch);
        stand(&mut app, day_1(), HomeSpeed::Paused);
        let log = logged_by(&scratch, || click(&mut app, screen, Double));
        assert_eq!(speed(&app), HomeSpeed::Two);
        assert_eq!(in_effect(&mut app), [Double]);
        assert_eq!(speed_lines(&log), ["Home speed: 2x"]);
    }

    #[test]
    fn space_goes_on_at_the_speed_before_the_pause_and_play_at_the_normal_one() {
        let scratch = Scratch::new("time-buttons-in-turn");
        let (mut app, screen) = live_table(&scratch);
        stand(&mut app, day_1(), HomeSpeed::One);
        click(&mut app, screen, Triple);
        tap(&mut app, KeyCode::Space);
        assert_eq!(speed(&app), HomeSpeed::Paused);
        tap(&mut app, KeyCode::Space);
        assert_eq!(speed(&app), HomeSpeed::Three);
        click(&mut app, screen, Pause);
        click(&mut app, screen, Pause);
        tap(&mut app, KeyCode::Space);
        assert_eq!(speed(&app), HomeSpeed::Three);
        click(&mut app, screen, Pause);
        click(&mut app, screen, Play);
        assert_eq!(speed(&app), HomeSpeed::One);
    }

    #[test]
    fn exactly_the_button_of_the_speed_is_in_effect_whoever_set_it() {
        let scratch = Scratch::new("time-buttons-follow");
        let (mut app, _) = live_table(&scratch);
        stand(&mut app, day_1(), HomeSpeed::Paused);
        for kind in TimeButton::ALL {
            set_the_speed(&mut app, kind.speed());
            assert_eq!(in_effect(&mut app), [kind]);
            assert!(going_on(&mut app).is_empty());
            for (kind, sign) in [
                (Pause, StrokeIcon::Pause),
                (Play, StrokeIcon::Play),
                (Double, StrokeIcon::Fast),
                (Triple, StrokeIcon::Fastest),
            ] {
                assert_eq!(sign_of(&mut app, kind), sign.path());
            }
        }
    }

    #[test]
    fn two_and_three_times_carry_their_numbers_and_the_others_none() {
        let scratch = Scratch::new("time-buttons-numbers");
        let (mut app, _) = live_table(&scratch);
        for (kind, words) in [
            (Pause, None),
            (Play, None),
            (Double, Some("2x")),
            (Triple, Some("3x")),
        ] {
            let button = entity_of(&mut app, kind);
            let world = app.world_mut();
            let mut children = world.query::<&Children>();
            let found = children
                .query(world)
                .iter_descendants(button)
                .find_map(|part| world.get::<Text>(part));
            assert_eq!(found.map(|text| text.0.as_str()), words, "{kind:?}");
        }
    }

    /// The ink of the button's arrows, then of its number, and the number's second drawing.
    fn inks_of(app: &mut App, kind: TimeButton) -> (Color, Color, Option<Color>) {
        let button = entity_of(app, kind);
        let world = app.world_mut();
        let mut children = world.query::<&Children>();
        let parts: Vec<Entity> = children.query(world).iter_descendants(button).collect();
        let sign = parts
            .iter()
            .find_map(|&part| world.get::<ImageNode>(part))
            .expect("a sign");
        let number = *parts
            .iter()
            .find(|&&part| world.get::<Text>(part).is_some())
            .expect("a number");
        let shadow = world.get::<TextShadow>(number).map(|shadow| shadow.color);
        let ink = world.get::<TextColor>(number).expect("its ink").0;
        (sign.color, ink, shadow)
    }

    #[test]
    fn the_number_on_a_lit_button_is_drawn_as_dark_as_its_arrows() {
        let scratch = Scratch::new("time-buttons-lit-ink");
        let (mut app, _) = live_table(&scratch);
        let (dark, light) = (UiTheme::ON_ACCENT, UiTheme::PRIMARY_TEXT);
        for (speed, lit, unlit) in [
            (HomeSpeed::Two, Double, Triple),
            (HomeSpeed::Three, Triple, Double),
        ] {
            stand(&mut app, day_1(), speed);
            assert_eq!(inks_of(&mut app, lit), (dark, dark, Some(dark)));
            assert_eq!(inks_of(&mut app, unlit), (light, light, None));
        }
    }

    #[test]
    fn the_card_that_pauses_the_clock_lights_pause() {
        let scratch = Scratch::new("time-buttons-tender");
        let (mut app, _) = live_table(&scratch);
        let mut sim = home();
        start_day1(&mut sim);
        run_to_tick(&mut sim, dusk_of(10));
        stand(&mut app, sim, HomeSpeed::One);
        run_until(&mut app, |game| game.speed == HomeSpeed::Paused);
        let ledger = app.world().resource::<HomeGame>().sim.ledger();
        assert!(ledger.prompts.contains(&Prompt::Tender));
        assert_eq!(in_effect(&mut app), [Pause]);
        assert!(grey(&mut app).is_empty());
    }

    #[test]
    fn a_loaded_month_lights_pause() {
        let scratch = Scratch::new("time-buttons-load");
        let (mut app, _) = live_table(&scratch);
        stand(&mut app, day_1(), HomeSpeed::One);
        let data = day_8().save();
        app.world_mut().write_message(Loaded {
            slot: Slot::Player(1),
            data,
        });
        settle(&mut app);
        assert_eq!(speed(&app), HomeSpeed::Paused);
        assert_eq!(in_effect(&mut app), [Pause]);
        assert!(grey(&mut app).is_empty());
    }

    #[test]
    fn the_way_back_from_a_battle_shows_the_speed_it_finds() {
        let scratch = Scratch::new("time-buttons-battle");
        let (mut app, _) = live_table(&scratch);
        stand(&mut app, day_1(), HomeSpeed::Paused);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(FIXED_STEP));
        tap(&mut app, KeyCode::F9);
        until_state(&mut app, AppState::Match);
        app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::Three;
        tap(&mut app, KeyCode::F9);
        until_state(&mut app, AppState::Home);
        settle(&mut app);
        assert_eq!(in_effect(&mut app), [Triple]);
    }

    fn until_state(app: &mut App, wanted: AppState) {
        for _ in 0..200 {
            if *app.world().resource::<State<AppState>>().get() == wanted {
                return;
            }
            app.update();
        }
        panic!("the app did not reach {wanted:?}");
    }

    #[test]
    fn three_times_works_in_a_saved_month_that_had_not_unlocked_it() {
        let scratch = Scratch::new("time-buttons-old-save");
        let (mut app, screen) = live_table(&scratch);
        assert!(!day_8().fast_allowed());
        stand(&mut app, day_8(), HomeSpeed::Paused);
        assert!(grey(&mut app).is_empty());
        click(&mut app, screen, Triple);
        assert_eq!(speed(&app), HomeSpeed::Three);
        assert_eq!(in_effect(&mut app), [Triple]);
    }

    #[test]
    fn no_text_says_that_three_times_has_to_be_earned() {
        for texts in [
            include_str!("../../../../data/home/text.ron"),
            include_str!("../../../../data/home/tooltips.ron"),
            include_str!("../../../../data/home/settings_help.ron"),
        ] {
            let about_it = texts.lines().filter(|line| line.contains("3x"));
            for line in about_it {
                let line = line.to_lowercase();
                for promise in [
                    "unlock",
                    "locked",
                    "day 16",
                    "from day",
                    "works from",
                    "after the say",
                ] {
                    assert!(!line.contains(promise), "{line}");
                }
            }
        }
    }

    #[test]
    fn a_press_sends_no_command_and_changes_no_hash() {
        let scratch = Scratch::new("time-buttons-no-command");
        let (mut app, screen) = live_table(&scratch);
        stand(&mut app, day_8(), HomeSpeed::Paused);
        let month = |app: &App| {
            let game = app.world().resource::<HomeGame>();
            (
                game.sim.state_hash(),
                game.log.commands.len(),
                game.outbox.len(),
            )
        };
        let before = month(&app);
        for kind in [Double, Pause, Play, Triple] {
            click(&mut app, screen, kind);
        }
        assert_eq!(month(&app), before);
    }

    #[test]
    fn every_button_is_grey_and_dead_at_the_start_card() {
        let scratch = Scratch::new("time-buttons-start-card");
        let (mut app, screen) = live_table(&scratch);
        run_until(&mut app, |game| {
            game.sim.ledger().prompts.contains(&Prompt::StartCard)
        });
        assert_eq!(grey(&mut app), TimeButton::ALL);
        assert!(in_effect(&mut app).is_empty());
        assert_eq!(going_on(&mut app), [Play], "a new Month begins at 1x");
        let before = speed(&app);
        click(&mut app, screen, Double);
        click(&mut app, screen, Play);
        assert_eq!(speed(&app), before);
    }

    #[test]
    fn a_blocking_card_and_a_closed_month_grey_every_button() {
        let scratch = Scratch::new("time-buttons-blocked");
        let (mut app, _) = live_table(&scratch);
        stand(&mut app, staged_save("say_people_win"), HomeSpeed::One);
        assert_eq!(grey(&mut app), TimeButton::ALL);
        assert!(in_effect(&mut app).is_empty());
        assert_eq!(going_on(&mut app), [Play]);
        let mut closed = staged_save("free_use_d46");
        act(&mut closed, HomeAction::CloseMonth);
        assert!(closed.ledger().closed);
        stand(&mut app, closed, HomeSpeed::One);
        assert_eq!(grey(&mut app), TimeButton::ALL);
        assert!(going_on(&mut app).is_empty(), "nothing goes on");
        app.world_mut()
            .resource_mut::<NextState<MatchPhase>>()
            .set(MatchPhase::PauseMenu);
        settle(&mut app);
        assert!(going_on(&mut app).is_empty(), "nor behind a menu");
    }

    #[test]
    fn the_pause_menu_settings_and_a_replay_grey_every_button() {
        let scratch = Scratch::new("time-buttons-holds");
        let (mut app, _) = live_table(&scratch);
        stand(&mut app, day_1(), HomeSpeed::Two);

        app.world_mut()
            .resource_mut::<NextState<MatchPhase>>()
            .set(MatchPhase::PauseMenu);
        settle(&mut app);
        assert_eq!(grey(&mut app), TimeButton::ALL);
        assert_eq!(going_on(&mut app), [Double]);
        let light = ButtonLook::BrassInDimmed.ink();
        assert_eq!(inks_of(&mut app, Double), (light, light, None));
        app.world_mut()
            .resource_mut::<NextState<MatchPhase>>()
            .set(MatchPhase::Running);
        settle(&mut app);
        assert!(grey(&mut app).is_empty());

        app.insert_resource(SettingsOpen);
        settle(&mut app);
        assert_eq!(grey(&mut app), TimeButton::ALL);
        app.world_mut().remove_resource::<SettingsOpen>();

        app.insert_resource(HomeReplay { until: None });
        settle(&mut app);
        assert_eq!(grey(&mut app), TimeButton::ALL);
    }

    #[test]
    fn f1_and_the_rock_city_view_hide_the_buttons() {
        let scratch = Scratch::new("time-buttons-hidden");
        let mut app = live_home_playtest_app(&scratch, |_| {});
        app.update();
        let buttons = TimeButton::ALL.map(|kind| entity_of(&mut app, kind));
        let all_shown = |app: &App| buttons.map(|button| shown(app, button));
        assert_eq!(all_shown(&app), [true; 4]);
        tap(&mut app, KeyCode::F1);
        assert_eq!(all_shown(&app), [false; 4]);
        tap(&mut app, KeyCode::F1);
        assert_eq!(all_shown(&app), [true; 4]);
        tap(&mut app, KeyCode::F3);
        assert_eq!(all_shown(&app), [false; 4]);
    }

    fn rects<C: Component>(app: &mut App) -> Vec<Rect> {
        let world = app.world_mut();
        let found: Vec<Entity> = world
            .query_filtered::<Entity, With<C>>()
            .iter(world)
            .collect();
        assert!(!found.is_empty());
        found
            .into_iter()
            .filter(|&entity| shown(app, entity))
            .map(|entity| rect_on_screen(app, entity))
            .collect()
    }

    #[test]
    fn a_second_press_at_the_same_spot_meets_the_same_button() {
        let scratch = Scratch::new("time-buttons-still");
        let (mut app, screen) = live_table(&scratch);
        stand(&mut app, day_8(), HomeSpeed::One);
        let button = entity_of(&mut app, Double);
        let rect = rect_on_screen(&app, button);
        let middle = rect.center().y;
        for at in [rect.min.x + 3., rect.max.x - 3.].map(|x| Vec2::new(x, middle)) {
            for wanted in [HomeSpeed::Two; 2] {
                press_at(&mut app, screen, at);
                release(&mut app, screen);
                settle(&mut app);
                assert_eq!(speed(&app), wanted, "at {at:?}");
            }
        }
    }

    #[test]
    fn the_speed_changes_no_size() {
        let scratch = Scratch::new("time-buttons-one-size");
        let (mut app, screen) = live_table(&scratch);
        stand(&mut app, day_8(), HomeSpeed::Paused);
        for size in [
            UVec2::new(1100, 700),
            UVec2::new(1152, 864),
            UVec2::new(1160, 864),
            UVec2::new(1200, 864),
            SCREEN,
        ] {
            resize_view(&mut app, screen, size, 1.);
            let layouts = SPEEDS.map(|speed| {
                set_the_speed(&mut app, speed);
                let world = app.world_mut();
                let room = *world.query::<&ClockButtons>().single(world).unwrap();
                let places = TimeButton::ALL.map(|kind| {
                    let button = entity_of(&mut app, kind);
                    rect_on_screen(&app, button)
                });
                (room, places)
            });
            assert!(
                layouts.iter().all(|layout| *layout == layouts[0]),
                "{size:?}"
            );
        }
    }

    #[test]
    fn the_buttons_keep_clear_of_the_date_the_news_the_windows_and_an_alert() {
        let scratch = Scratch::new("time-buttons-layout");
        let (mut app, screen) = live_table(&scratch);
        stand(&mut app, day_8(), HomeSpeed::Paused);
        app.world_mut().resource_mut::<HomeAlerts>().0.push(Alert {
            kind: AlertKind::Prompt,
            text: "A long alert that asks for the steward at the Tree Wall".to_owned(),
            place: None,
            day: 8,
        });
        let full_hd = UVec2::new(1920, 1080);
        for (size, scale, room) in [
            (SCREEN, 1., ClockButtons::Full),
            (full_hd, 1., ClockButtons::Full),
            (UVec2::new(1245, 864), 1., ClockButtons::Full),
            (UVec2::new(1200, 864), 1., ClockButtons::Slim),
            (UVec2::new(1152, 864), 1., ClockButtons::Compact),
            (UVec2::new(720, 400), 1., ClockButtons::Compact),
            (SCREEN, 2., ClockButtons::Compact),
            (full_hd, 2., ClockButtons::Compact),
        ] {
            resize_view(&mut app, screen, size, scale);
            settle(&mut app);
            let world = app.world_mut();
            let found = *world.query::<&ClockButtons>().single(world).unwrap();
            assert_eq!(found, room, "{size:?} x{scale}");
            let date = rects::<hud::DateText>(&mut app)[0];
            let others = [
                rects::<Draggable>(&mut app),
                rects::<NewsButton>(&mut app),
                rects::<NewsSwitchButton>(&mut app),
                rects::<crate::home::hud_alerts::AlertButton>(&mut app),
            ]
            .concat();
            let window = Rect::from_corners(Vec2::ZERO, size.as_vec2());
            let walk = rects::<BesideTheTimeButtons>(&mut app)[0];
            assert!(window.contains(walk.max), "{walk:?} at {size:?} x{scale}");
            for other in &others {
                let over = walk.intersect(*other);
                assert!(over.is_empty(), "Walk at {size:?} x{scale} over {other:?}");
            }
            for kind in TimeButton::ALL {
                let button = entity_of(&mut app, kind);
                let hit = rect_on_screen(&app, button);
                let at = format!("{kind:?} at {size:?} x{scale}: {hit:?}");
                assert!(!hit.is_empty() && window.contains(hit.min), "{at}");
                assert!(window.contains(hit.max), "{at}");
                assert!(date.max.x <= hit.min.x, "{at} over the date {date:?}");
                for other in &others {
                    assert!(hit.intersect(*other).is_empty(), "{at} over {other:?}");
                }
                if scale == 1. {
                    let height = match room {
                        ClockButtons::Compact => COMPACT_BUTTON_HEIGHT_PX,
                        _ => BUTTON_PX,
                    };
                    assert_eq!(
                        hit.size(),
                        Vec2::new(kind.width(room.into()), height),
                        "{at}"
                    );
                }
            }
        }
    }
}
