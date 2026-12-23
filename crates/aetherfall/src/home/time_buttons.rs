//! Pause/play, 2x and 3x beside the date (owner, 23/12/2026). Play is the normal speed, and a press
//! on the lit 2x or 3x goes back to it. A press runs the same functions as the speed keys (`input`),
//! and every look is read from the game each frame.

use af_home::sim::HomeSim;
use bevy::{
    ecs::system::SystemParam,
    picking::events::PointerClick,
    prelude::*,
    text::LineHeight,
    ui::{InteractionDisabled, UiSystems},
    ui_widgets::Activate,
};
use gt_settings::SettingsOpen;

use crate::{
    AppState,
    pause::MatchPhase,
    ui_feedback::{Skin, UiFeedbackSystems},
    ui_theme::{ButtonLook, DISABLED_TEXT, UiFont, UiTheme, icons::StrokeIcon},
    widgets,
};

use super::{
    cards::BenchPanelCard,
    driver::{HomeGame, HomeLook, HomeReplay, HomeSpeed, HomeSystems},
    hud::{self, ClockButtonRow, ClockButtons, ClockPanel, DateText, HomeHud, HomeNotice},
    input::{PreviousSpeed, ask_for_fast, set_speed, toggle_pause},
    text::{HomeText, longest_clock_line, speed_label},
};

const BUTTON_PX: f32 = 40.0;
/// Room for the arrow, the number and the same margin on both sides.
const NUMBERED_BUTTON_WIDTH_PX: f32 = 48.0;
/// The heading font at this size: thinner strokes fade on gold.
const NUMBER_PX: f32 = 16.0;
/// Text is blended in linear light, so the thin strokes of a dark number look pale on gold beside the
/// solid arrows of the same ink. Drawing the ink again this far to the side gives them its weight.
const THICKEN_ON_GOLD: Vec2 = Vec2::new(0.5, 0.0);
/// Room for the number without its arrow.
const SLIM_BUTTON_WIDTH_PX: f32 = 28.0;
/// On a low window the panel stands above the windows' top row, so the buttons are lower there.
const COMPACT_BUTTON_HEIGHT_PX: f32 = 20.0;
const SIGN_PX: f32 = 18.0;
const SIGN_GAP_PX: f32 = 2.0;
const BUTTON_GAP_PX: f32 = 4.0;
/// Every sign of IBM Plex Mono is this part of the font's size wide.
const MONO_SIGN_WIDTH: f32 = 0.6;
pub(super) const FULL_ROW_PX: f32 = row_px(ClockButtons::Full);
pub(super) const SLIM_ROW_PX: f32 = row_px(ClockButtons::Slim);

const fn row_px(room: ClockButtons) -> f32 {
    TimeButton::PausePlay.width(room)
        + TimeButton::Double.width(room)
        + TimeButton::Triple.width(room)
        + 2.0 * BUTTON_GAP_PX
}

/// Which of the buttons beside the date an entity is, for a tooltip to find.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TimeButton {
    PausePlay,
    Double,
    Triple,
}

impl TimeButton {
    const ALL: [Self; 3] = [Self::PausePlay, Self::Double, Self::Triple];

    const fn width(self, room: ClockButtons) -> f32 {
        match (room, self) {
            (ClockButtons::Slim, _) => SLIM_BUTTON_WIDTH_PX,
            (_, Self::PausePlay) => BUTTON_PX,
            (_, Self::Double | Self::Triple) => NUMBERED_BUTTON_WIDTH_PX,
        }
    }

    /// The speed whose being in force lights the button.
    fn speed(self) -> HomeSpeed {
        match self {
            Self::PausePlay => HomeSpeed::Paused,
            Self::Double => HomeSpeed::Two,
            Self::Triple => HomeSpeed::Three,
        }
    }

    /// The sign while the game stands at `speed`. Pause/play shows what a press does.
    fn sign(self, speed: HomeSpeed) -> StrokeIcon {
        match self {
            Self::PausePlay if speed == HomeSpeed::Paused => StrokeIcon::Play,
            Self::PausePlay => StrokeIcon::Pause,
            Self::Double => StrokeIcon::Fast,
            Self::Triple => StrokeIcon::Fastest,
        }
    }

    /// The number beside the arrows, which alone tells 2x and 3x apart where the arrows have no room.
    fn number(self, text: &HomeText) -> Option<&str> {
        (self != Self::PausePlay).then(|| speed_label(text, self.speed()))
    }
}

/// Whether a press can move the clock now, and at what speed it stands.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Clock {
    Runs(HomeSpeed),
    Held,
}

impl Clock {
    fn lights(self, button: TimeButton) -> bool {
        self == Self::Runs(button.speed())
    }

    fn takes(self, button: TimeButton, sim: &HomeSim) -> bool {
        self != Self::Held && (button != TimeButton::Triple || sim.fast_allowed())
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
    /// The first thing that holds the clock. A replay reads no keys, the Pause menu and Settings
    /// hold the clock, a closed Month takes no step, the Bench panel pauses it every frame, and
    /// under a blocking card it takes no step.
    pub(super) fn hold(&self, game: &HomeGame) -> Option<ClockHold> {
        let menu_open = self
            .phase
            .as_ref()
            .is_some_and(|phase| *phase.get() == MatchPhase::PauseMenu);
        [
            (self.replay.is_some(), ClockHold::Replay),
            (menu_open, ClockHold::PauseMenu),
            (self.settings.is_some(), ClockHold::Settings),
            (game.sim.ledger().closed, ClockHold::ClosedMonth),
            (!self.bench_panels.is_empty(), ClockHold::BenchPanel),
            (game.sim.blocked(), ClockHold::Card),
        ]
        .into_iter()
        .find_map(|(holds, hold)| holds.then_some(hold))
    }

    fn clock(&self, game: &HomeGame) -> Clock {
        match self.hold(game) {
            Some(_) => Clock::Held,
            None => Clock::Runs(game.speed),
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
                light_time_buttons.before(UiFeedbackSystems::Animate),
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
fn add_buttons_beside_the_date(
    panels: Query<(Entity, &Children), Added<ClockPanel>>,
    mut dates: Query<&mut Node, With<DateText>>,
    game: Res<HomeGame>,
    theme: Res<UiTheme>,
    assets: Res<AssetServer>,
    look: Res<HomeLook>,
    mut commands: Commands,
) {
    let signs = longest_clock_line(&look.text, game.sim.data()) as f32;
    let date_width = (signs * MONO_SIGN_WIDTH * UiTheme::HUD_TEXT_PX).ceil();
    for (panel, children) in &panels {
        for &child in children {
            if let Ok(mut date) = dates.get_mut(child) {
                date.min_width = px(date_width);
            }
        }
        // The row is pickable, so a click between two buttons does not reach the city.
        let row = commands
            .spawn((
                HomeHud,
                ClockButtonRow,
                ChildOf(panel),
                Node {
                    column_gap: px(BUTTON_GAP_PX),
                    ..default()
                },
            ))
            .id();
        for button in TimeButton::ALL {
            spawn_time_button(&mut commands, row, button, &theme, &assets, &look.text);
        }
        commands.entity(panel).insert(ClockButtons::default());
    }
}

fn spawn_time_button(
    commands: &mut Commands,
    row: Entity,
    button: TimeButton,
    theme: &UiTheme,
    assets: &AssetServer,
    text: &HomeText,
) {
    let sign = button
        .sign(button.speed())
        .bundle(assets, UiTheme::PRIMARY_TEXT, SIGN_PX);
    let place = (HomeHud, ChildOf(row));
    let mut spawned = match button.number(text) {
        None => commands.spawn((place, widgets::icon_button(button, BUTTON_PX, sign))),
        Some(number) => {
            let number = (
                widgets::label(
                    theme,
                    number,
                    NUMBER_PX,
                    UiFont::Heading,
                    UiTheme::PRIMARY_TEXT,
                ),
                // No air above and below, or the number would not fit the compact height.
                LineHeight::Px(NUMBER_PX),
            );
            let side_by_side = (
                Node {
                    column_gap: px(SIGN_GAP_PX),
                    align_items: AlignItems::Center,
                    ..default()
                },
                Pickable::IGNORE,
                children![sign, number],
            );
            commands.spawn((place, widgets::icon_button(button, BUTTON_PX, side_by_side)))
        }
    };
    spawned.observe(press_time_button);
    if button == TimeButton::Triple {
        spawned.observe(say_why_fast_is_locked);
    }
}

fn press_time_button(
    activate: On<Activate>,
    buttons: Query<&TimeButton>,
    mut game: ResMut<HomeGame>,
    mut previous: ResMut<PreviousSpeed>,
    look: Res<HomeLook>,
    mut notices: Query<&mut Text, With<HomeNotice>>,
) {
    let Ok(&button) = buttons.get(activate.entity) else {
        return;
    };
    match button {
        TimeButton::PausePlay => toggle_pause(&mut game, &mut previous),
        lit if lit.speed() == game.speed => set_speed(&mut game, &mut previous, HomeSpeed::One),
        TimeButton::Double => set_speed(&mut game, &mut previous, HomeSpeed::Two),
        TimeButton::Triple => ask_for_fast(&mut game, &mut previous, &look.text, &mut notices),
    }
}

/// A grey button sends no `Activate`, so the click itself tells from which day 3x works.
fn say_why_fast_is_locked(
    _: On<PointerClick>,
    replay: Option<Res<HomeReplay>>,
    mut game: ResMut<HomeGame>,
    mut previous: ResMut<PreviousSpeed>,
    look: Res<HomeLook>,
    mut notices: Query<&mut Text, With<HomeNotice>>,
) {
    if replay.is_none() && !game.sim.fast_allowed() {
        ask_for_fast(&mut game, &mut previous, &look.text, &mut notices);
    }
}

fn light_time_buttons(
    game: Res<HomeGame>,
    holds: ClockHolds,
    mut buttons: Query<(Entity, &TimeButton, &mut Skin, Has<InteractionDisabled>)>,
    mut commands: Commands,
) {
    let clock = holds.clock(&game);
    for (entity, &button, mut skin, was_grey) in &mut buttons {
        let look = if clock.lights(button) {
            ButtonLook::Brass
        } else {
            ButtonLook::Slate
        };
        skin.set_if_neq(Skin::Button(look));
        let grey = !clock.takes(button, &game.sim);
        if grey && !was_grey {
            commands.entity(entity).insert(InteractionDisabled);
        } else if !grey && was_grey {
            commands.entity(entity).remove::<InteractionDisabled>();
        }
    }
}

fn draw_time_signs(
    game: Res<HomeGame>,
    assets: Res<AssetServer>,
    buttons: Query<(Entity, &TimeButton, &Skin, Has<InteractionDisabled>)>,
    children: Query<&Children>,
    mut images: Query<&mut ImageNode>,
    mut numbers: Query<(&mut TextColor, Option<&TextShadow>)>,
    mut commands: Commands,
) {
    for (entity, &button, &skin, grey) in &buttons {
        let ink = ink_on(skin, grey);
        let thickening = thickening_on(skin, grey);
        let sign: Handle<Image> = assets.load(button.sign(game.speed).path());
        for part in children.iter_descendants(entity) {
            if let Ok(mut image) = images.get_mut(part)
                && (image.image != sign || image.color != ink)
            {
                image.image = sign.clone();
                image.color = ink;
            }
            if let Ok((mut color, shadow)) = numbers.get_mut(part) {
                color.set_if_neq(TextColor(ink));
                if shadow.copied() != thickening {
                    match thickening {
                        Some(thickening) => commands.entity(part).insert(thickening),
                        None => commands.entity(part).remove::<TextShadow>(),
                    };
                }
            }
        }
    }
}

fn ink_on(skin: Skin, grey: bool) -> Color {
    if grey {
        DISABLED_TEXT
    } else if skin == Skin::Button(ButtonLook::Brass) {
        UiTheme::ON_ACCENT
    } else {
        UiTheme::PRIMARY_TEXT
    }
}

/// The number on a lit button is drawn twice, to be as dark as its arrows.
fn thickening_on(skin: Skin, grey: bool) -> Option<TextShadow> {
    let lit = !grey && skin == Skin::Button(ButtonLook::Brass);
    lit.then_some(TextShadow {
        offset: THICKEN_ON_GOLD,
        color: UiTheme::ON_ACCENT,
    })
}

fn fit_time_buttons(
    panels: Query<&ClockButtons>,
    buttons: Query<(Entity, &TimeButton, &Children)>,
    parts: Query<&Children>,
    signs: Query<(), With<ImageNode>>,
    mut nodes: Query<&mut Node>,
) {
    let Ok(&room) = panels.single() else {
        return;
    };
    let height = match room {
        ClockButtons::Full | ClockButtons::Slim => BUTTON_PX,
        ClockButtons::Compact => COMPACT_BUTTON_HEIGHT_PX,
    };
    for (button, kind, faces) in &buttons {
        let width = kind.width(room);
        // The hit target and the face inside it.
        for part in std::iter::once(button).chain(faces.iter()) {
            if let Ok(mut node) = nodes.get_mut(part)
                && (node.min_width, node.min_height) != (px(width), px(height))
            {
                (node.min_width, node.min_height) = (px(width), px(height));
            }
        }
        // Where there is no room for both, the number tells more than its arrow.
        let sign = if room == ClockButtons::Slim && *kind != TimeButton::PausePlay {
            Display::None
        } else {
            Display::Flex
        };
        for part in parts.iter_descendants(button) {
            if signs.contains(part)
                && let Ok(node) = nodes.get_mut(part)
            {
                node.map_unchanged(|node| &mut node.display)
                    .set_if_neq(sign);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use af_cards::pack::builtin_slice;
    use af_home::{
        command::{HomeAction, HomeCommand, Prompt},
        data::HomeData,
        sim::HomeSetup,
        testkit::{home, home_with, run_to_tick, start_day1},
        time::dusk_of,
    };
    use bevy::{
        ecs::schedule::SingleThreadedExecutor, time::TimeUpdateStrategy, ui_widgets::ButtonPlugin,
        window::PrimaryWindow,
    };
    use gt_save::{Loaded, Slot};

    use super::*;
    use crate::{
        home::{
            covenant_scene::say_homes::staged_save,
            hud_alerts::HomeAlerts,
            hud_model::{Alert, AlertKind},
            live_home_app, live_home_playtest_app,
            news_panel::{NewsButton, NewsSwitchButton},
            texts,
        },
        tests::{Scratch, logged_by, tap},
        widgets::{
            Draggable,
            ui_fixtures::{
                SCREEN, add_ui_layout, load_theme_fonts, open_the_screen, press_at, rect_on_screen,
                release, resize_view,
            },
        },
    };
    use TimeButton::{Double, PausePlay, Triple};

    const SPEEDS: [HomeSpeed; 4] = [
        HomeSpeed::Paused,
        HomeSpeed::One,
        HomeSpeed::Two,
        HomeSpeed::Three,
    ];
    const LOCKED_NOTICE: &str = "3x works from day 16";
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

    /// Day 8 with no card open. 3x is still locked.
    fn day_8() -> HomeSim {
        staged_save("board_day8")
    }

    /// A Month with no card open and 3x unlocked from the start.
    fn unlocked_month() -> HomeSim {
        let setup = HomeSetup {
            age_seed: 1,
            fast_from_start: true,
        };
        let data = HomeData::builtin().unwrap();
        let mut sim = home_with(data, setup, builtin_slice().ok());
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

    fn lit(app: &mut App) -> Vec<TimeButton> {
        TimeButton::ALL
            .into_iter()
            .filter(|&kind| {
                let button = entity_of(app, kind);
                *app.world().get::<Skin>(button).unwrap() == Skin::Button(ButtonLook::Brass)
            })
            .collect()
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

    fn clear_the_notice(app: &mut App) {
        let world = app.world_mut();
        for mut notice in world
            .query_filtered::<&mut Text, With<HomeNotice>>()
            .iter_mut(world)
        {
            notice.0.clear();
        }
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
        stand(&mut app, unlocked_month(), HomeSpeed::Paused);
        for start in SPEEDS {
            // A press on the lit 3x goes back to normal, which is another key's work.
            let triple = if start == HomeSpeed::Three {
                KeyCode::Minus
            } else {
                KeyCode::Equal
            };
            for (kind, code) in [(PausePlay, KeyCode::Space), (Triple, triple)] {
                set_the_speed(&mut app, start);
                let by_key = logged_by(&scratch, || tap(&mut app, code));
                let (keyed, lit_by_key) = (speed(&app), lit(&mut app));
                set_the_speed(&mut app, start);
                let by_click = logged_by(&scratch, || click(&mut app, screen, kind));
                assert_eq!(speed(&app), keyed, "{kind:?} at {start:?}");
                assert_eq!(lit(&mut app), lit_by_key, "{kind:?} at {start:?}");
                assert_eq!(speed_lines(&by_click), speed_lines(&by_key));
                assert_eq!(speed_lines(&by_key).len(), 1, "{by_key}");
            }
        }
    }

    #[test]
    fn a_fast_button_sets_its_speed_and_a_second_press_goes_back_to_normal() {
        let scratch = Scratch::new("time-buttons-back-to-normal");
        let (mut app, screen) = live_table(&scratch);
        stand(&mut app, unlocked_month(), HomeSpeed::One);
        for (kind, wanted) in [
            (Double, HomeSpeed::Two),
            (Double, HomeSpeed::One),
            (Triple, HomeSpeed::Three),
            (Triple, HomeSpeed::One),
            (Double, HomeSpeed::Two),
            (Triple, HomeSpeed::Three),
            (Double, HomeSpeed::Two),
            (PausePlay, HomeSpeed::Paused),
            (PausePlay, HomeSpeed::Two),
            (PausePlay, HomeSpeed::Paused),
            (Triple, HomeSpeed::Three),
        ] {
            click(&mut app, screen, kind);
            assert_eq!(speed(&app), wanted, "after {kind:?}");
        }
    }

    #[test]
    fn twice_the_speed_works_from_the_first_day() {
        let scratch = Scratch::new("time-buttons-double-day-1");
        let (mut app, screen) = live_table(&scratch);
        let mut sim = home();
        start_day1(&mut sim);
        assert!(!sim.fast_allowed());
        stand(&mut app, sim, HomeSpeed::Paused);
        let log = logged_by(&scratch, || click(&mut app, screen, Double));
        assert_eq!(speed(&app), HomeSpeed::Two);
        assert_eq!(lit(&mut app), [Double]);
        assert_eq!(speed_lines(&log), ["Home speed: 2x"]);
    }

    #[test]
    fn play_returns_to_the_speed_before_the_pause_by_click_and_key_in_turn() {
        let scratch = Scratch::new("time-buttons-in-turn");
        let (mut app, screen) = live_table(&scratch);
        stand(&mut app, unlocked_month(), HomeSpeed::One);
        click(&mut app, screen, Triple);
        assert_eq!(speed(&app), HomeSpeed::Three);
        tap(&mut app, KeyCode::Space);
        assert_eq!(speed(&app), HomeSpeed::Paused);
        click(&mut app, screen, PausePlay);
        assert_eq!(speed(&app), HomeSpeed::Three);
        click(&mut app, screen, PausePlay);
        tap(&mut app, KeyCode::Space);
        assert_eq!(speed(&app), HomeSpeed::Three);
        tap(&mut app, KeyCode::Minus);
        click(&mut app, screen, PausePlay);
        tap(&mut app, KeyCode::Space);
        assert_eq!(speed(&app), HomeSpeed::One);
    }

    #[test]
    fn the_lit_button_and_the_pause_sign_follow_the_speed_whoever_set_it() {
        let scratch = Scratch::new("time-buttons-follow");
        let (mut app, _) = live_table(&scratch);
        stand(&mut app, unlocked_month(), HomeSpeed::Paused);
        for (speed, buttons, sign) in [
            (HomeSpeed::Paused, &[PausePlay][..], StrokeIcon::Play),
            (HomeSpeed::One, &[], StrokeIcon::Pause),
            (HomeSpeed::Two, &[Double], StrokeIcon::Pause),
            (HomeSpeed::Three, &[Triple], StrokeIcon::Pause),
        ] {
            set_the_speed(&mut app, speed);
            assert_eq!(lit(&mut app), buttons);
            assert_eq!(sign_of(&mut app, PausePlay), sign.path());
        }
    }

    #[test]
    fn two_and_three_times_carry_their_numbers_and_play_carries_none() {
        let scratch = Scratch::new("time-buttons-numbers");
        let (mut app, _) = live_table(&scratch);
        for (kind, words) in [
            (PausePlay, None),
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
            stand(&mut app, unlocked_month(), speed);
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
        assert_eq!(lit(&mut app), [PausePlay]);
        assert_eq!(grey(&mut app), [Triple], "only 3x waits for its day");
    }

    #[test]
    fn a_loaded_month_lights_pause() {
        let scratch = Scratch::new("time-buttons-load");
        let (mut app, _) = live_table(&scratch);
        stand(&mut app, unlocked_month(), HomeSpeed::One);
        let data = day_8().save();
        app.world_mut().write_message(Loaded {
            slot: Slot::Player(1),
            data,
        });
        settle(&mut app);
        assert_eq!(speed(&app), HomeSpeed::Paused);
        assert_eq!(lit(&mut app), [PausePlay]);
        assert_eq!(grey(&mut app), [Triple]);
    }

    #[test]
    fn the_way_back_from_a_battle_shows_the_speed_it_finds() {
        let scratch = Scratch::new("time-buttons-battle");
        let (mut app, _) = live_table(&scratch);
        stand(&mut app, unlocked_month(), HomeSpeed::Paused);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(FIXED_STEP));
        tap(&mut app, KeyCode::F9);
        until_state(&mut app, AppState::Match);
        app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::Three;
        tap(&mut app, KeyCode::F9);
        until_state(&mut app, AppState::Home);
        settle(&mut app);
        assert_eq!(lit(&mut app), [Triple]);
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
    fn three_times_is_grey_before_its_day_and_says_from_when_by_click_and_key() {
        let scratch = Scratch::new("time-buttons-locked");
        let (mut app, screen) = live_table(&scratch);
        stand(&mut app, day_8(), HomeSpeed::Paused);
        assert_eq!(grey(&mut app), [Triple]);
        let by_click = logged_by(&scratch, || click(&mut app, screen, Triple));
        assert_eq!(speed(&app), HomeSpeed::Paused);
        assert_eq!(texts::<HomeNotice>(&mut app), [LOCKED_NOTICE]);
        clear_the_notice(&mut app);
        let by_key = logged_by(&scratch, || tap(&mut app, KeyCode::Equal));
        assert_eq!(speed(&app), HomeSpeed::Paused);
        assert_eq!(texts::<HomeNotice>(&mut app), [LOCKED_NOTICE]);
        assert_eq!(
            speed_lines(&by_click),
            ["Home speed: 3x is locked until day 16"]
        );
        assert_eq!(speed_lines(&by_key), speed_lines(&by_click));
    }

    #[test]
    fn three_times_works_from_its_day_on() {
        let scratch = Scratch::new("time-buttons-unlocked");
        let (mut app, screen) = live_table(&scratch);
        let mut sim = staged_save("say_people_win");
        act(&mut sim, HomeAction::Dismiss(Prompt::Say));
        assert!(!sim.blocked() && sim.fast_allowed());
        stand(&mut app, sim, HomeSpeed::Paused);
        assert!(grey(&mut app).is_empty());
        click(&mut app, screen, Triple);
        assert_eq!(speed(&app), HomeSpeed::Three);
        assert_eq!(lit(&mut app), [Triple]);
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
        for kind in [Double, PausePlay, PausePlay, Triple] {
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
        assert!(lit(&mut app).is_empty());
        let before = speed(&app);
        click(&mut app, screen, Double);
        click(&mut app, screen, PausePlay);
        assert_eq!(speed(&app), before);
    }

    #[test]
    fn a_blocking_card_and_a_closed_month_grey_every_button() {
        let scratch = Scratch::new("time-buttons-blocked");
        let (mut app, _) = live_table(&scratch);
        stand(&mut app, staged_save("say_people_win"), HomeSpeed::One);
        assert_eq!(grey(&mut app), TimeButton::ALL);
        assert!(lit(&mut app).is_empty());
        let mut closed = staged_save("free_use_d46");
        act(&mut closed, HomeAction::CloseMonth);
        assert!(closed.ledger().closed);
        stand(&mut app, closed, HomeSpeed::One);
        assert_eq!(grey(&mut app), TimeButton::ALL);
    }

    #[test]
    fn the_pause_menu_settings_and_a_replay_grey_every_button() {
        let scratch = Scratch::new("time-buttons-holds");
        let (mut app, _) = live_table(&scratch);
        stand(&mut app, unlocked_month(), HomeSpeed::One);

        app.world_mut()
            .resource_mut::<NextState<MatchPhase>>()
            .set(MatchPhase::PauseMenu);
        settle(&mut app);
        assert_eq!(grey(&mut app), TimeButton::ALL);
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
        assert_eq!(all_shown(&app), [true; 3]);
        tap(&mut app, KeyCode::F1);
        assert_eq!(all_shown(&app), [false; 3]);
        tap(&mut app, KeyCode::F1);
        assert_eq!(all_shown(&app), [true; 3]);
        tap(&mut app, KeyCode::F3);
        assert_eq!(all_shown(&app), [false; 3]);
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
        let button = entity_of(&mut app, PausePlay);
        let rect = rect_on_screen(&app, button);
        let middle = rect.center().y;
        for at in [rect.min.x + 3., rect.max.x - 3.].map(|x| Vec2::new(x, middle)) {
            for wanted in [HomeSpeed::Paused, HomeSpeed::One] {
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
            (UVec2::new(1152, 864), 1., ClockButtons::Slim),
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
                    assert_eq!(hit.size(), Vec2::new(kind.width(room), height), "{at}");
                }
            }
        }
    }
}
