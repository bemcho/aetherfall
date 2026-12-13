//! The Home clock line, the start-card placeholder (M9 T10, R011) and the purse and board
//! (M11 T8).
//!
//! The parent supplies the Home scene marker and schedules the HUD. The driver
//! supplies the simulation, speed and action outbox.

use af_cards::use_row::Measure;
use af_home::{
    command::{HomeAction, Prompt},
    rate::HomeSpeed,
    sim::HomeSim,
};
use bevy::prelude::*;

use super::{
    PreviewTable,
    driver::{HomeGame, HomeSystems},
    hud_model::{Arrow, HudModel, hud_model},
    pick::HomeSelection,
    text::{HomeText, clock_line, measure_name},
};
use crate::{
    AppState,
    ui_theme::{UiFont, UiTheme},
    widgets::{self, Corner},
};

const BOARD_MEASURES: [Measure; 3] = [Measure::Hearth, Measure::Guard, Measure::Accord];

// Placeholder spacing; M18's card replaces it.
const CARD_PAD_PX: f32 = 24.0;
const CARD_GAP_PX: f32 = 16.0;

/// The clock line at top centre.
#[derive(Component)]
pub struct DateText;

/// Marks every node of the Home HUD.
#[derive(Component)]
pub struct HomeHud;

/// The HUD's read model, rebuilt from the simulation each frame.
#[derive(Resource, Default)]
pub struct HudState(pub Option<HudModel>);

/// The Aether in the purse.
#[derive(Component)]
pub struct PurseAether;

/// The purse's daily income.
#[derive(Component)]
pub struct PurseIncome;

/// The purse's Headroom line.
#[derive(Component)]
pub struct PurseHeadroom;

/// The busy Benches against the total.
#[derive(Component)]
pub struct PurseBenches;

/// One measure's value and arrow mark on the board.
#[derive(Component)]
pub struct BoardValue(pub Measure);

/// One measure's cause line on the board.
#[derive(Component)]
pub struct BoardCause(pub Measure);

/// The centred start-card panel.
#[derive(Component)]
pub struct StartCardPlaceholder;

/// The Begin button's hit target. The caller attaches the click observer here.
#[derive(Component)]
pub struct PlaceholderBegin;

/// Use the simulation's tick-derived day so the date turns at dawn.
pub fn clock_text(text: &HomeText, sim: &HomeSim, speed: HomeSpeed) -> String {
    clock_line(text, &sim.data().calendar, sim.day(), sim.phase(), speed)
}

/// One `DateText` at top centre: UiTheme::HUD_TEXT_PX, PRIMARY_TEXT, `UiFont::Mono`.
/// The caller adds the `HomeScene` root.
pub fn date_panel(theme: &UiTheme, line: impl Into<String>) -> impl Bundle {
    (
        HomeHud,
        widgets::panel(Corner::TopCentre),
        children![(
            HomeHud,
            DateText,
            widgets::label(
                theme,
                line,
                UiTheme::HUD_TEXT_PX,
                UiFont::Mono,
                UiTheme::PRIMARY_TEXT
            )
        )],
    )
}

/// Write the clock line, touching the text only when it changed.
pub fn sync_date_text(line: &str, dates: &mut Query<&mut Text, With<DateText>>) {
    sync_text(line, dates);
}

/// Call from `HomeSystems::Sync` with the current ledger prompts and the
/// `HomeScene` marker. On spawn, returns Begin so the caller can attach its
/// `PointerClick` observer and pass live prompts and the outbox to the guard.
pub fn sync_start_card(
    commands: &mut Commands,
    theme: &UiTheme,
    text: &HomeText,
    prompts: &[Prompt],
    cards: &Query<Entity, With<StartCardPlaceholder>>,
    scene: impl Bundle,
) -> Option<Entity> {
    if prompts.contains(&Prompt::StartCard) {
        return cards
            .is_empty()
            .then(|| spawn_start_card(commands, theme, text, scene));
    }
    for card in cards.iter() {
        commands.entity(card).despawn();
    }
    None
}

fn spawn_start_card(
    commands: &mut Commands,
    theme: &UiTheme,
    text: &HomeText,
    scene: impl Bundle,
) -> Entity {
    let node = Node {
        position_type: PositionType::Absolute,
        left: Val::Percent(50.0),
        top: Val::Percent(50.0),
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::Center,
        row_gap: Val::Px(CARD_GAP_PX),
        padding: UiRect::all(Val::Px(CARD_PAD_PX)),
        ..default()
    };
    let card = commands
        .spawn((
            scene,
            StartCardPlaceholder,
            widgets::panel_at(node),
            UiTransform::from_translation(Val2::percent(-50.0, -50.0)),
            children![widgets::label(
                theme,
                text.line("placeholder.start_card"),
                widgets::TEXT_PX,
                UiFont::Body,
                UiTheme::PRIMARY_TEXT
            )],
        ))
        .id();
    commands
        .spawn((
            widgets::button(theme, text.line("placeholder.begin"), PlaceholderBegin),
            ChildOf(card),
        ))
        .id()
}

/// Queue one dismissal for a live prompt. The outbox can hold it until the next
/// Home tick, and the panel can linger until Sync after the driver applies it.
pub fn dismiss_start_card(prompts: &[Prompt], outbox: &mut Vec<HomeAction>) -> bool {
    let dismiss = HomeAction::Dismiss(Prompt::StartCard);
    if !prompts.contains(&Prompt::StartCard) || outbox.contains(&dismiss) {
        return false;
    }
    outbox.push(dismiss);
    true
}

/// Handle the card's default button in `HomeSystems::Input`.
pub fn enter_begins(
    keys: &ButtonInput<KeyCode>,
    prompts: &[Prompt],
    outbox: &mut Vec<HomeAction>,
) -> bool {
    keys.just_pressed(KeyCode::Enter) && dismiss_start_card(prompts, outbox)
}

/// Register the HUD's model and its purse and board panels.
pub(crate) fn add_hud(app: &mut App) {
    app.init_resource::<HudState>()
        .add_systems(OnEnter(AppState::Home), spawn_hud)
        .add_systems(
            Update,
            (
                update_hud_state.run_if(resource_exists::<HomeGame>),
                sync_purse.after(update_hud_state),
                sync_board.after(update_hud_state),
            )
                .in_set(HomeSystems::Sync)
                .run_if(in_state(AppState::Home)),
        );
}

fn spawn_hud(mut commands: Commands, theme: Res<UiTheme>, look: Res<PreviewTable>) {
    spawn_purse(&mut commands, &theme, &look.text);
    spawn_board(&mut commands, &theme, &look.text);
}

fn spawn_purse(commands: &mut Commands, theme: &UiTheme, text: &HomeText) {
    commands.spawn((
        HomeHud,
        DespawnOnExit(AppState::Home),
        widgets::panel(Corner::TopLeft),
        children![
            (
                HomeHud,
                widgets::row(),
                children![
                    (
                        HomeHud,
                        widgets::label(
                            theme,
                            text.line("purse.aether"),
                            widgets::SMALL_TEXT_PX,
                            UiFont::BodyMedium,
                            UiTheme::SECONDARY_TEXT
                        )
                    ),
                    (
                        HomeHud,
                        PurseAether,
                        widgets::label(
                            theme,
                            "",
                            widgets::TEXT_PX,
                            UiFont::Mono,
                            UiTheme::PRIMARY_TEXT
                        )
                    ),
                    (
                        HomeHud,
                        PurseIncome,
                        widgets::label(
                            theme,
                            "",
                            widgets::SMALL_TEXT_PX,
                            UiFont::BodyMedium,
                            UiTheme::SECONDARY_TEXT
                        )
                    ),
                ],
            ),
            (
                HomeHud,
                widgets::row(),
                children![
                    (
                        HomeHud,
                        widgets::label(
                            theme,
                            text.line("purse.benches"),
                            widgets::SMALL_TEXT_PX,
                            UiFont::BodyMedium,
                            UiTheme::SECONDARY_TEXT
                        )
                    ),
                    (
                        HomeHud,
                        PurseBenches,
                        widgets::label(
                            theme,
                            "",
                            widgets::SMALL_TEXT_PX,
                            UiFont::BodyMedium,
                            UiTheme::PRIMARY_TEXT
                        )
                    ),
                ],
            ),
            (
                HomeHud,
                PurseHeadroom,
                widgets::label(
                    theme,
                    "",
                    widgets::SMALL_TEXT_PX,
                    UiFont::BodyMedium,
                    UiTheme::SECONDARY_TEXT
                )
            ),
        ],
    ));
}

fn spawn_board(commands: &mut Commands, theme: &UiTheme, text: &HomeText) {
    let board = commands
        .spawn((
            HomeHud,
            DespawnOnExit(AppState::Home),
            widgets::panel(Corner::TopRight),
        ))
        .id();
    commands.spawn((
        HomeHud,
        widgets::label(
            theme,
            text.line("board.title"),
            widgets::TEXT_PX,
            UiFont::Heading,
            UiTheme::PRIMARY_TEXT,
        ),
        ChildOf(board),
    ));
    for measure in BOARD_MEASURES {
        spawn_measure_row(commands, theme, text, board, measure);
    }
}

fn spawn_measure_row(
    commands: &mut Commands,
    theme: &UiTheme,
    text: &HomeText,
    board: Entity,
    measure: Measure,
) {
    commands.spawn((
        HomeHud,
        widgets::column(),
        ChildOf(board),
        children![
            (
                HomeHud,
                widgets::row(),
                children![
                    (
                        HomeHud,
                        widgets::label(
                            theme,
                            measure_name(measure, text),
                            widgets::SMALL_TEXT_PX,
                            UiFont::BodyMedium,
                            UiTheme::SECONDARY_TEXT
                        )
                    ),
                    (
                        HomeHud,
                        BoardValue(measure),
                        widgets::label(
                            theme,
                            "",
                            widgets::TEXT_PX,
                            UiFont::Mono,
                            UiTheme::PRIMARY_TEXT
                        )
                    ),
                ],
            ),
            (
                HomeHud,
                BoardCause(measure),
                widgets::label(
                    theme,
                    "",
                    widgets::SMALL_TEXT_PX,
                    UiFont::Body,
                    UiTheme::SECONDARY_TEXT
                )
            ),
        ],
    ));
}

fn update_hud_state(
    game: Res<HomeGame>,
    selection: Res<HomeSelection>,
    look: Res<PreviewTable>,
    mut state: ResMut<HudState>,
) {
    state.0 = Some(hud_model(&game.sim, &look.text, &look.layout, &selection));
}

/// The purse's four text lines, one query each.
type PurseLines = (
    Query<'static, 'static, &'static mut Text, With<PurseAether>>,
    Query<'static, 'static, &'static mut Text, With<PurseIncome>>,
    Query<'static, 'static, &'static mut Text, With<PurseHeadroom>>,
    Query<'static, 'static, &'static mut Text, With<PurseBenches>>,
);

/// The board's value texts with their ink, and its cause lines.
type BoardRows = (
    Query<
        'static,
        'static,
        (
            &'static BoardValue,
            &'static mut Text,
            &'static mut TextColor,
        ),
    >,
    Query<'static, 'static, (&'static BoardCause, &'static mut Text)>,
);

fn sync_purse(state: Res<HudState>, mut lines: ParamSet<PurseLines>) {
    let Some(model) = state.0.as_ref() else {
        return;
    };
    let purse = &model.purse;
    sync_text(&purse.aether, &mut lines.p0());
    sync_text(&purse.income, &mut lines.p1());
    sync_text(&purse.headroom, &mut lines.p2());
    sync_text(&purse.benches, &mut lines.p3());
}

fn sync_board(state: Res<HudState>, mut rows: ParamSet<BoardRows>) {
    let Some(model) = state.0.as_ref() else {
        return;
    };
    for row in &model.board {
        for (marked, mut text, mut colour) in rows.p0().iter_mut() {
            if marked.0 == row.measure {
                write_text(&mut text, &row.value);
                let ink = arrow_colour(row.arrow);
                if colour.0 != ink {
                    colour.0 = ink;
                }
            }
        }
    }
    for row in &model.board {
        for (marked, mut text) in rows.p1().iter_mut() {
            if marked.0 == row.measure {
                write_text(&mut text, &row.cause);
            }
        }
    }
}

fn arrow_colour(arrow: Arrow) -> Color {
    match arrow {
        Arrow::Up => UiTheme::SUCCESS,
        Arrow::Down => UiTheme::DANGER,
        Arrow::Level => UiTheme::NEUTRAL,
    }
}

fn sync_text<C: Component>(line: &str, labels: &mut Query<&mut Text, With<C>>) {
    for mut label in labels.iter_mut() {
        write_text(&mut label, line);
    }
}

/// Compares through `Deref` and writes only on a difference, so an unchanged label is not
/// flagged `Changed<Text>` and re-measured every frame.
fn write_text(text: &mut Mut<Text>, line: &str) {
    if text.0 != line {
        line.clone_into(&mut text.0);
    }
}

#[cfg(test)]
mod tests {
    use std::{mem, time::Duration};

    use af_home::{
        command::{HomeCommand, HomeEvent},
        data::HomeData,
        rate::{FIXED_STEPS_PER_HOME_TICK, HomeRate},
        sim::HomeSetup,
        testkit::{Staged, staged},
        time::{TICKS_PER_DAY, dusk_of},
    };
    use bevy::{
        camera::NormalizedRenderTarget,
        picking::{
            backend::HitData,
            events::{Pointer, PointerClick},
            pointer::{Location, PointerButton, PointerId},
        },
        text::FontSize,
        time::TimeUpdateStrategy,
        ui_widgets::Button,
    };

    use super::*;
    use crate::{
        home::{home_app_with, hud_format::whole_aether, texts},
        tests::{Scratch, base_app},
        ui_theme::{CONTROL_LABEL_PADDING, add_ui_theme},
    };

    #[derive(Component)]
    struct TestScene;

    #[derive(Resource)]
    struct TestHome {
        sim: HomeSim,
        outbox: Vec<HomeAction>,
    }

    impl TestHome {
        fn new() -> Self {
            let setup = HomeSetup {
                age_seed: 1,
                fast_from_start: false,
            };
            Self {
                sim: HomeSim::new(HomeData::builtin().unwrap(), &setup).unwrap(),
                outbox: Vec::new(),
            }
        }

        fn step(&mut self) -> Vec<HomeCommand> {
            let tick = self.sim.tick();
            let commands: Vec<_> = mem::take(&mut self.outbox)
                .into_iter()
                .map(|action| HomeCommand { tick, action })
                .collect();
            self.sim.step(&commands);
            assert!(
                self.sim
                    .events()
                    .iter()
                    .all(|event| !matches!(event, HomeEvent::Refused { .. }))
            );
            commands
        }
    }

    fn theme(test: &str) -> UiTheme {
        let scratch = Scratch::new(test);
        let mut app = base_app(&scratch, &[]);
        add_ui_theme(&mut app);
        app.update();
        app.world_mut().remove_resource::<UiTheme>().unwrap()
    }

    fn card_app(test: &str) -> App {
        let mut app = App::new();
        app.insert_resource(theme(test))
            .insert_resource(TestHome::new());
        let text = HomeText::builtin().unwrap();
        app.add_systems(
            Update,
            move |mut commands: Commands,
                  theme: Res<UiTheme>,
                  home: Res<TestHome>,
                  cards: Query<Entity, With<StartCardPlaceholder>>| {
                if let Some(begin) = sync_start_card(
                    &mut commands,
                    &theme,
                    &text,
                    &home.sim.ledger().prompts,
                    &cards,
                    TestScene,
                ) {
                    commands.entity(begin).observe(
                        |_: On<PointerClick>, mut home: ResMut<TestHome>| {
                            let home = &mut *home;
                            dismiss_start_card(&home.sim.ledger().prompts, &mut home.outbox);
                        },
                    );
                }
            },
        );
        app
    }

    fn click(app: &mut App, entity: Entity) {
        app.world_mut().trigger(PointerClick {
            entity,
            pointer: Pointer::new(
                PointerId::Mouse,
                Location {
                    target: NormalizedRenderTarget::None {
                        width: 0,
                        height: 0,
                    },
                    position: Vec2::ZERO,
                },
            ),
            button: PointerButton::Primary,
            hit: HitData::new(Entity::PLACEHOLDER, 0.0, None, None),
            duration: Duration::ZERO,
            count: 1,
        });
    }

    fn press_enter(app: &mut App) -> bool {
        let mut keys = ButtonInput::default();
        keys.press(KeyCode::Enter);
        let home = &mut *app.world_mut().resource_mut::<TestHome>();
        enter_begins(&keys, &home.sim.ledger().prompts, &mut home.outbox)
    }

    #[test]
    fn begin_queues_once_before_the_step_and_ignores_stale_input_after_it() {
        let dismiss = HomeAction::Dismiss(Prompt::StartCard);
        for (enter_first, name) in [(true, "home-hud-enter"), (false, "home-hud-click")] {
            let mut app = card_app(name);
            app.update();
            assert!(!press_enter(&mut app));
            let world = app.world_mut();
            let mut cards = world.query_filtered::<Entity, With<StartCardPlaceholder>>();
            assert_eq!(cards.iter(world).count(), 0);

            world.resource_mut::<TestHome>().step();
            app.update();
            let world = app.world_mut();
            let mut buttons = world.query_filtered::<Entity, With<PlaceholderBegin>>();
            let begin = buttons.single(world).unwrap();

            if enter_first {
                assert!(press_enter(&mut app));
            }
            click(&mut app, begin);
            assert!(!press_enter(&mut app));
            app.update();
            click(&mut app, begin);
            assert!(!press_enter(&mut app));
            assert_eq!(
                app.world().resource::<TestHome>().outbox.as_slice(),
                std::slice::from_ref(&dismiss)
            );
            assert_eq!(cards.iter(app.world()).count(), 1);
            assert_eq!(buttons.single(app.world()).unwrap(), begin);

            // The driver applies the dismiss before the HUD syncs.
            let mut home = app.world_mut().resource_mut::<TestHome>();
            assert_eq!(
                home.step(),
                [HomeCommand {
                    tick: 1,
                    action: dismiss.clone(),
                }]
            );
            assert!(home.sim.ledger().prompts.is_empty());
            assert_eq!(home.sim.tick(), 2);

            assert_eq!(buttons.single(app.world()).unwrap(), begin);
            click(&mut app, begin);
            assert!(!press_enter(&mut app));
            assert!(app.world().resource::<TestHome>().outbox.is_empty());

            app.update();
            assert_eq!(cards.iter(app.world()).count(), 0);
            assert_eq!(buttons.iter(app.world()).count(), 0);
        }
    }

    #[test]
    fn the_clock_turns_at_tick_240_and_uses_the_paused_label() {
        let text = HomeText::builtin().unwrap();
        let mut home = TestHome::new();
        assert_eq!(
            clock_text(&text, &home.sim, HomeSpeed::One),
            "Year 340, Month 1, day 1, Dawn, 1x"
        );

        home.step();
        assert!(dismiss_start_card(
            &home.sim.ledger().prompts,
            &mut home.outbox
        ));
        for _ in 1..239 {
            home.step();
        }
        assert_eq!(home.sim.tick(), 239);
        assert_eq!(
            clock_text(&text, &home.sim, HomeSpeed::One),
            "Year 340, Month 1, day 1, Night, 1x"
        );
        home.step();
        assert_eq!(home.sim.tick(), 240);
        assert_eq!(
            clock_text(&text, &home.sim, HomeSpeed::One),
            "Year 340, Month 1, day 2, Dawn, 1x"
        );

        let mut rate = HomeRate::new(home.sim.data().clock.fast_multiplier);
        for _ in 0..FIXED_STEPS_PER_HOME_TICK {
            for _ in 0..rate.advance(HomeSpeed::Paused) {
                home.step();
            }
        }
        assert_eq!(home.sim.tick(), 240);
        assert_eq!(
            clock_text(&text, &home.sim, HomeSpeed::Paused),
            "Year 340, Month 1, day 2, Dawn, Paused"
        );
    }

    #[test]
    fn the_date_panel_updates_one_primary_mono_label_at_top_centre() {
        let theme = theme("home-hud-date");
        let mut app = App::new();
        let world = app.world_mut();
        let initial_line = "Year 340, Month 1, day 1, Dawn, 1x";
        let panel = world.spawn(date_panel(&theme, initial_line)).id();
        let node = world.get::<Node>(panel).unwrap();
        assert_eq!(node.position_type, PositionType::Absolute);
        assert_eq!(node.left, Val::Percent(50.0));
        assert_eq!(node.top, Val::Px(widgets::PANEL_MARGIN_PX));
        assert_eq!(
            world.get::<UiTransform>(panel).unwrap().translation.x,
            Val::Percent(-50.0)
        );

        let date = world
            .query_filtered::<Entity, With<DateText>>()
            .single(world)
            .unwrap();
        assert!(world.get::<HomeHud>(panel).is_some());
        assert!(world.get::<HomeHud>(date).is_some());
        assert_eq!(world.get::<ChildOf>(date).unwrap().parent(), panel);
        assert_eq!(world.get::<Text>(date).unwrap().0, initial_line);
        assert_eq!(
            world.get::<TextColor>(date).unwrap().0,
            UiTheme::PRIMARY_TEXT
        );
        let font = world.get::<TextFont>(date).unwrap();
        assert_eq!(
            font.font,
            theme.font(UiFont::Mono, UiTheme::HUD_TEXT_PX).font
        );
        assert_eq!(font.font_size, FontSize::Px(UiTheme::HUD_TEXT_PX));

        let paused_line = "Year 340, Month 1, day 2, Dawn, Paused";
        app.add_systems(
            Update,
            move |mut dates: Query<&mut Text, With<DateText>>| {
                sync_date_text(paused_line, &mut dates);
            },
        );
        app.update();
        assert_eq!(app.world().get::<Text>(date).unwrap().0, paused_line);
    }

    #[test]
    fn the_start_card_has_an_elevated_centred_panel_and_a_padded_begin() {
        let text = HomeText::builtin().unwrap();
        let mut app = card_app("home-hud-card");
        app.world_mut().resource_mut::<TestHome>().step();
        app.update();
        let world = app.world_mut();
        let card = world
            .query_filtered::<Entity, With<StartCardPlaceholder>>()
            .single(world)
            .unwrap();
        assert!(world.get::<TestScene>(card).is_some());
        let node = world.get::<Node>(card).unwrap();
        assert_eq!(node.position_type, PositionType::Absolute);
        assert_eq!(
            (node.left, node.top),
            (Val::Percent(50.0), Val::Percent(50.0))
        );
        let shift = world.get::<UiTransform>(card).unwrap().translation;
        assert_eq!(
            (shift.x, shift.y),
            (Val::Percent(-50.0), Val::Percent(-50.0))
        );
        assert!(world.get::<BoxShadow>(card).is_some());

        let children = world.get::<Children>(card).unwrap();
        assert_eq!(children.len(), 2);
        let (words, begin) = (children[0], children[1]);
        assert_eq!(
            world.get::<Text>(words).unwrap().0,
            text.line("placeholder.start_card")
        );
        assert!(world.get::<PlaceholderBegin>(begin).is_some());
        assert!(world.get::<Button>(begin).is_some());
        assert_ne!(world.get::<Pickable>(begin), Some(&Pickable::IGNORE));
        let face = world.get::<Children>(begin).unwrap()[0];
        assert_eq!(
            world.get::<Node>(face).unwrap().padding,
            CONTROL_LABEL_PADDING
        );
        let label = world.get::<Children>(face).unwrap()[0];
        assert_eq!(
            world.get::<Text>(label).unwrap().0,
            text.line("placeholder.begin")
        );
    }

    #[test]
    fn the_purse_and_board_show_the_shelf_day_eight_numbers() {
        let mut app = home_app_with(staged(Staged::ShelfDayEight));
        app.update();
        app.update();
        assert_eq!(texts::<PurseAether>(&mut app), ["215"]);
        assert_eq!(
            texts::<PurseHeadroom>(&mut app),
            ["Headroom 200, holding 20 LP"]
        );
        assert_eq!(texts::<BoardValue>(&mut app).len(), 3); // R41: three measures only
        assert!(texts::<BoardCause>(&mut app).contains(&"Garden shelf +1, day 5".to_string()));
    }

    #[test]
    fn the_purse_follows_the_sim_after_a_dusk() {
        let mut app = home_app_with(staged(Staged::DayOneWork));
        app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::One;
        *app.world_mut().resource_mut::<TimeUpdateStrategy>() =
            TimeUpdateStrategy::ManualDuration(Duration::from_millis(250));
        let dusk = dusk_of(1);
        for _ in 0..=TICKS_PER_DAY {
            if app.world().resource::<HomeGame>().sim.tick() > dusk {
                break;
            }
            app.update();
        }

        let tick = app.world().resource::<HomeGame>().sim.tick();
        let aether = whole_aether(app.world().resource::<HomeGame>().sim.ledger().aether);
        assert!(tick > dusk);
        assert_eq!(aether, 215); // V2 L1536: 200 at dawn plus the day's 15
        assert_eq!(texts::<PurseAether>(&mut app), [aether.to_string()]);
    }

    #[test]
    fn every_home_hud_node_is_marked_and_layout_nodes_ignore_the_pointer() {
        let mut app = home_app_with(staged(Staged::DayOneWork));
        app.update();
        let world = app.world_mut();
        let marked: Vec<Entity> = world
            .query_filtered::<Entity, With<HomeHud>>()
            .iter(world)
            .collect();
        assert!(marked.len() > 4, "the purse and board have nodes");

        let mut roots: Vec<Entity> = marked
            .iter()
            .copied()
            .filter(|entity| world.get::<ChildOf>(*entity).is_none())
            .collect();
        roots.sort_unstable();
        assert_eq!(roots.len(), 2, "the purse and the board");

        let mut stack = roots;
        let mut seen = 0;
        while let Some(entity) = stack.pop() {
            seen += 1;
            assert!(
                world.get::<HomeHud>(entity).is_some(),
                "{entity:?} is marked"
            );
            assert_eq!(
                world.get::<Pickable>(entity),
                Some(&Pickable::IGNORE),
                "{entity:?} ignores the pointer"
            );
            if let Some(children) = world.get::<Children>(entity) {
                stack.extend(children.iter());
            }
        }
        assert_eq!(
            seen,
            marked.len(),
            "every HUD node hangs under the two panels"
        );
    }
}
