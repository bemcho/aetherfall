//! The Home clock line and the start-card placeholder (M9 T10, R011).
//!
//! The parent supplies the Home scene marker and schedules the HUD. The driver
//! supplies the simulation, speed and action outbox.

use af_home::{
    command::{HomeAction, Prompt},
    rate::HomeSpeed,
    sim::HomeSim,
};
use bevy::prelude::*;

use super::text::{HomeText, clock_line};
use crate::{
    ui_theme::{UiFont, UiTheme},
    widgets::{self, Corner},
};

// Placeholder spacing; M18's card replaces it.
const CARD_PAD_PX: f32 = 24.0;
const CARD_GAP_PX: f32 = 16.0;

/// The clock line at top centre.
#[derive(Component)]
pub struct DateText;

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
        widgets::panel(Corner::TopCentre),
        children![(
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
    for mut date in dates.iter_mut() {
        if date.0 != line {
            line.clone_into(&mut date.0);
        }
    }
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

#[cfg(test)]
mod tests {
    use std::{mem, time::Duration};

    use af_home::{
        command::{HomeCommand, HomeEvent},
        data::HomeData,
        rate::{FIXED_STEPS_PER_HOME_TICK, HomeRate},
        sim::HomeSetup,
    };
    use bevy::{
        camera::NormalizedRenderTarget,
        picking::{
            backend::HitData,
            events::{Pointer, PointerClick},
            pointer::{Location, PointerButton, PointerId},
        },
        text::FontSize,
        ui_widgets::Button,
    };

    use super::*;
    use crate::{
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
}
