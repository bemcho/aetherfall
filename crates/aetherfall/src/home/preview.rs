//! Read-only Home and Science Bench overlays for the Rock City preview.

use af_home::{
    command::{HomeAction, HomeCommand, Prompt},
    data::HomeData,
    ids::{BenchId, PlotId},
    jobs::JobChoice,
    ledger::DiscoveryState,
    sim::{HomeSetup, HomeSim},
    time::{HomeTick, TICKS_PER_DAY, dawn_of},
};
use af_sim::fixed::AETHER60_PER_AETHER;
use bevy::{prelude::*, ui::UiSystems};
use gt_settings::{Actions, settings_closed};

use crate::{
    Action, AppState,
    pause::pause_closed,
    ui_feedback::settings_closed_at_frame_start,
    ui_theme::{UiFont, UiTheme},
    widgets::{self, PANEL_MARGIN_PX, PANEL_PAD_PX, WorldAnchorExclusion},
};

use super::{PreviewTable, layout::Place, text, views};

const PREVIEW_TOP_PX: f32 = 48.0;
const GAP: Val = Val::Px(6.0);
const PROGRESS_SCALE: u16 = 1000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Panel {
    Home,
    Science,
}

impl Panel {
    fn title(self) -> &'static str {
        match self {
            Self::Home => "Home overview",
            Self::Science => "Science Bench",
        }
    }
}

#[derive(Resource, Default)]
struct Session {
    sim: Option<HomeSim>,
    open: Option<(Panel, Entity)>,
}

pub(super) fn add(app: &mut App) {
    app.add_systems(OnEnter(AppState::Home), |mut commands: Commands| {
        commands.init_resource::<Session>();
    })
    .add_systems(OnExit(AppState::Home), |mut commands: Commands| {
        commands.remove_resource::<Session>();
    })
    .add_systems(
        // Settings requests and dialog key handling finish in Update.
        PostUpdate,
        handle_keys
            .before(UiSystems::Prepare)
            .run_if(in_state(AppState::Home))
            .run_if(pause_closed)
            .run_if(settings_closed())
            .run_if(settings_closed_at_frame_start),
    );
}

fn handle_keys(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    actions: Res<Actions<Action>>,
    theme: Res<UiTheme>,
    table: Res<PreviewTable>,
    mut session: ResMut<Session>,
) {
    if actions.just_pressed(Action::Pause)
        || keys.any_just_pressed([KeyCode::F6, KeyCode::F9, KeyCode::F12])
    {
        return;
    }

    let panel = match (
        keys.just_pressed(KeyCode::F7),
        keys.just_pressed(KeyCode::F8),
        keys.just_pressed(KeyCode::F5),
    ) {
        (true, false, false) => Panel::Home,
        (false, true, false) => Panel::Science,
        (false, false, true) => {
            let (Some((panel, root)), Some(sim)) = (session.open, &mut session.sim) else {
                return;
            };
            let before = sim.tick();
            step_until(sim, before.saturating_add(TICKS_PER_DAY));
            if sim.tick() > before {
                commands.entity(root).despawn();
                let root = spawn(&mut commands, panel, sim, &table, &theme);
                session.open = Some((panel, root));
                info!("Science Bench advanced");
            }
            return;
        }
        _ => return,
    };

    if let Some((old, root)) = session.open.take() {
        commands.entity(root).despawn();
        match old {
            Panel::Home => info!("Home overview closed"),
            Panel::Science => info!("Science Bench closed"),
        }
        if old == panel {
            return;
        }
    }

    let sim = session.sim.get_or_insert_with(seed);
    let root = spawn(&mut commands, panel, sim, &table, &theme);
    session.open = Some((panel, root));
    match panel {
        Panel::Home => info!("Home overview opened"),
        Panel::Science => info!("Science Bench opened"),
    }
}

fn new_sim() -> HomeSim {
    HomeSim::new(
        HomeData::builtin().expect("valid built-in Home data"),
        &HomeSetup {
            age_seed: 1,
            fast_from_start: false,
        },
    )
    .expect("valid Home preview setup")
}

fn seed() -> HomeSim {
    let mut sim = new_sim();
    sim.step(&[]);
    act(&mut sim, HomeAction::Dismiss(Prompt::StartCard));

    let bench = BenchId(sim.data().jobs.long_count.bench);
    let job = sim
        .offers(bench)
        .into_iter()
        .find(|job| matches!(job, JobChoice::Research { .. }))
        .expect("research is offered at the preview's start");
    act(&mut sim, HomeAction::Assign { bench, job });
    act(&mut sim, HomeAction::PlaceShelf { plot: PlotId(0) });
    // Include the first dusk's project credit and the following dawn's rules.
    step_until(&mut sim, dawn_of(2) + 1);
    sim
}

fn act(sim: &mut HomeSim, action: HomeAction) {
    sim.check(&action).expect("valid Home preview action");
    sim.step(&[HomeCommand {
        tick: sim.tick(),
        action,
    }]);
}

fn month_end(sim: &HomeSim) -> HomeTick {
    dawn_of(sim.data().clock.month_days + 1)
}

fn step_until(sim: &mut HomeSim, end: HomeTick) {
    let end = end.min(month_end(sim));
    while sim.tick() < end && !sim.blocked() {
        sim.step(&[]);
    }
}

fn spawn(
    commands: &mut Commands,
    panel: Panel,
    sim: &HomeSim,
    table: &PreviewTable,
    theme: &UiTheme,
) -> Entity {
    let margin = Val::Px(PANEL_MARGIN_PX);
    let root = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: margin,
                right: margin,
                top: Val::Px(PREVIEW_TOP_PX),
                bottom: margin,
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Start,
                overflow: Overflow::clip(),
                ..default()
            },
            Pickable::IGNORE,
            GlobalZIndex(2),
            DespawnOnExit(AppState::Home),
        ))
        .id();
    let advance = if sim.blocked() {
        "F5 · Advance held"
    } else if sim.tick() >= month_end(sim) {
        "F5 · Month ended"
    } else {
        "F5 · Advance one day"
    };
    commands.entity(root).with_children(|parent| {
        parent
            .spawn((
                widgets::panel_at(Node {
                    width: Val::Percent(100.0),
                    max_width: Val::Px(400.0),
                    max_height: Val::Percent(100.0),
                    flex_direction: FlexDirection::Column,
                    padding: UiRect::all(Val::Px(PANEL_PAD_PX)),
                    row_gap: GAP,
                    overflow: Overflow::clip(),
                    ..default()
                }),
                WorldAnchorExclusion,
            ))
            .with_children(|body| {
                body.spawn(row()).with_children(|header| {
                    header.spawn(widgets::label(
                        theme,
                        panel.title(),
                        20.0,
                        UiFont::Heading,
                        UiTheme::PRIMARY_TEXT,
                    ));
                    header.spawn(small(theme, "Preview", UiTheme::ACCENT));
                });
                body.spawn(row()).with_children(|details| {
                    details.spawn(small(
                        theme,
                        text::date_line(&sim.data().calendar, sim.ledger().day),
                        UiTheme::SECONDARY_TEXT,
                    ));
                    details.spawn(small(theme, advance, UiTheme::ACCENT));
                });
                match panel {
                    Panel::Home => home(body, sim, table, theme),
                    Panel::Science => science(body, sim, table, theme),
                }
            });
    });
    root
}

fn row() -> impl Bundle {
    (
        Node {
            align_items: AlignItems::Baseline,
            flex_wrap: FlexWrap::Wrap,
            flex_shrink: 0.0,
            column_gap: Val::Px(10.0),
            row_gap: GAP,
            ..default()
        },
        Pickable::IGNORE,
    )
}

fn small(theme: &UiTheme, text: impl Into<String>, color: Color) -> impl Bundle {
    widgets::label(
        theme,
        text,
        widgets::SMALL_TEXT_PX,
        UiFont::BodyMedium,
        color,
    )
}

fn card(theme: &UiTheme, title: impl Into<String>, detail: impl Into<String>) -> impl Bundle {
    widgets::chip_at(
        Node {
            flex_direction: FlexDirection::Column,
            flex_grow: 1.0,
            row_gap: Val::Px(3.0),
            ..default()
        },
        (
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(2.0),
                ..default()
            },
            Pickable::IGNORE,
            children![
                small(theme, title, UiTheme::PRIMARY_TEXT),
                small(theme, detail, UiTheme::SECONDARY_TEXT),
            ],
        ),
    )
}

fn home(body: &mut ChildSpawnerCommands, sim: &HomeSim, table: &PreviewTable, theme: &UiTheme) {
    let ledger = sim.ledger();
    let aether = ledger.aether / AETHER60_PER_AETHER;
    let income = sim.income_per_day() / AETHER60_PER_AETHER;
    let shelves = views::shelf_views(sim, &table.text);
    let built = shelves.iter().filter(|shelf| shelf.built).count();
    let plots = sim.data().shelf.plots;
    let shelf_status = shelves.first().map_or("No shelves placed", |shelf| {
        shelf
            .line
            .split_once(": ")
            .map_or(shelf.line.as_str(), |(_, status)| status)
    });
    let proved = ledger
        .discoveries
        .values()
        .filter(|&&state| state == DiscoveryState::Proved)
        .count();
    let running = ledger
        .discoveries
        .values()
        .filter(|&&state| state == DiscoveryState::Running)
        .count();

    body.spawn(small(
        theme,
        format!("{aether} Aether · Income {income:+} / day"),
        UiTheme::PRIMARY_TEXT,
    ));
    body.spawn(row()).with_children(|cards| {
        cards.spawn(card(
            theme,
            format!("Shelves · {built}/{plots} built"),
            shelf_status,
        ));
        cards.spawn(card(
            theme,
            "Discoveries",
            format!("{proved} proved · {running} running"),
        ));
    });
}

fn science(body: &mut ChildSpawnerCommands, sim: &HomeSim, table: &PreviewTable, theme: &UiTheme) {
    body.spawn(row()).with_children(|cards| {
        for hall in views::hall_lines(sim, &table.text, PROGRESS_SCALE) {
            let place = Place::BenchHall(hall.bench);
            let title = table.text.line(&format!("places.{}", place.key()));
            let status = hall
                .line
                .split_once(": ")
                .map_or(hall.line.as_str(), |(_, status)| status);
            let (status, progress) = if hall.case && status == "idle" {
                ("Long Count proved", PROGRESS_SCALE)
            } else {
                (status, hall.ring_lit)
            };
            cards
                .spawn(card(theme, title, status))
                .with_child(widgets::bar(i32::from(progress), 96.0, UiTheme::ACCENT));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::input::ButtonState;
    use gt_settings::{OpenSettings, SettingsOpen};

    use crate::{
        driver::Match,
        tests::{Scratch, key, launch_app_with, tap},
    };

    fn launch(scratch: &Scratch) -> App {
        let mut app = launch_app_with(scratch, &[], |_| {});
        app.update();
        app
    }

    fn chord(app: &mut App, keys: &[KeyCode]) {
        for &code in keys {
            key(app, code, ButtonState::Pressed);
        }
        app.update();
        for &code in keys {
            key(app, code, ButtonState::Released);
        }
        app.update();
    }

    fn session(app: &App) -> &Session {
        app.world().resource::<Session>()
    }

    fn assert_panel(app: &App, panel: Option<Panel>) {
        assert_eq!(session(app).open.map(|(panel, _)| panel), panel);
    }

    fn assert_text(app: &mut App, expected: &[&str]) {
        let world = app.world_mut();
        let mut labels = world.query::<&Text>();
        for text in expected {
            assert!(labels.iter(world).any(|label| label.0 == *text), "{text}");
        }
    }

    #[test]
    fn rock_city_walk_opens_and_closes_real_home_views() {
        let scratch = Scratch::new("rock-city-preview-walk");
        let mut app = launch(&scratch);
        assert_panel(&app, None);
        assert_text(&mut app, &[super::super::TO_BATTLE]);
        tap(&mut app, KeyCode::F5);
        assert!(session(&app).sim.is_none());
        let battle_tick = app.world().resource::<Match>().sim.tick();

        tap(&mut app, KeyCode::F7);
        assert_panel(&app, Some(Panel::Home));
        assert_text(
            &mut app,
            &[
                "Home overview",
                "Preview",
                "Year 340, Month 1, day 2",
                "125 Aether · Income +15 / day",
                "Shelves · 0/2 built",
                "ready on day 5",
                "Discoveries",
                "0 proved · 1 running",
                "F5 · Advance one day",
            ],
        );
        let (_, home_root) = session(&app).open.unwrap();
        tap(&mut app, KeyCode::F7);
        assert_panel(&app, None);
        assert!(app.world().get_entity(home_root).is_err());

        tap(&mut app, KeyCode::F8);
        assert_panel(&app, Some(Panel::Science));
        assert_text(
            &mut app,
            &[
                "Science Bench",
                "Bench 1 hall",
                "Bench 2 hall",
                "Long Count 1 / 10",
                "Mending nets 1 / 10",
            ],
        );
        let tick = session(&app).sim.as_ref().unwrap().tick();
        tap(&mut app, KeyCode::F5);
        assert_eq!(
            session(&app).sim.as_ref().unwrap().tick(),
            tick + TICKS_PER_DAY
        );
        assert_text(&mut app, &["Long Count 2 / 10", "Mending nets 2 / 10"]);
        let (_, bench_root) = session(&app).open.unwrap();
        tap(&mut app, KeyCode::F8);
        assert_panel(&app, None);
        assert!(app.world().get_entity(bench_root).is_err());
        assert_eq!(app.world().resource::<Match>().sim.tick(), battle_tick);
    }

    #[test]
    fn direct_switches_keep_progress_until_home_exits() {
        let scratch = Scratch::new("rock-city-preview-session");
        let mut app = launch(&scratch);
        tap(&mut app, KeyCode::F8);
        let (_, science_root) = session(&app).open.unwrap();
        tap(&mut app, KeyCode::F7);
        assert_panel(&app, Some(Panel::Home));
        assert!(app.world().get_entity(science_root).is_err());
        tap(&mut app, KeyCode::F5);
        assert_text(&mut app, &["Year 340, Month 1, day 3"]);
        tap(&mut app, KeyCode::F8);
        assert_panel(&app, Some(Panel::Science));
        assert_text(&mut app, &["Long Count 2 / 10"]);

        let (_, science_root) = session(&app).open.unwrap();
        chord(&mut app, &[KeyCode::F9, KeyCode::F7]);
        assert_eq!(
            *app.world().resource::<State<AppState>>().get(),
            AppState::Match
        );
        assert!(!app.world().contains_resource::<Session>());
        assert!(app.world().get_entity(science_root).is_err());
        tap(&mut app, KeyCode::F9);
        assert_panel(&app, None);
        tap(&mut app, KeyCode::F8);
        assert_text(&mut app, &["Long Count 1 / 10"]);
    }

    #[test]
    fn modals_and_simultaneous_shortcuts_guard_the_preview() {
        let scratch = Scratch::new("rock-city-preview-guards");
        let mut app = launch(&scratch);
        chord(&mut app, &[KeyCode::F7, KeyCode::F8]);
        chord(&mut app, &[KeyCode::F6, KeyCode::F7]);
        assert_panel(&app, None);
        tap(&mut app, KeyCode::F7);
        let tick = session(&app).sim.as_ref().unwrap().tick();
        chord(&mut app, &[KeyCode::F5, KeyCode::F8]);
        assert_panel(&app, Some(Panel::Home));

        chord(&mut app, &[KeyCode::Escape, KeyCode::F8]);
        tap(&mut app, KeyCode::F5);
        assert_panel(&app, Some(Panel::Home));
        tap(&mut app, KeyCode::Escape);

        app.world_mut().write_message(OpenSettings);
        tap(&mut app, KeyCode::F8);
        assert!(app.world().contains_resource::<SettingsOpen>());
        tap(&mut app, KeyCode::F5);
        chord(&mut app, &[KeyCode::Escape, KeyCode::F5]);
        assert!(!app.world().contains_resource::<SettingsOpen>());
        assert_panel(&app, Some(Panel::Home));
        assert_eq!(session(&app).sim.as_ref().unwrap().tick(), tick);

        tap(&mut app, KeyCode::F5);
        assert_eq!(
            session(&app).sim.as_ref().unwrap().tick(),
            tick + TICKS_PER_DAY
        );
    }

    #[test]
    fn advance_respects_holds_and_the_final_day() {
        let scratch = Scratch::new("rock-city-preview-bounds");
        let mut app = launch(&scratch);
        let mut held = new_sim();
        held.step(&[]);
        assert!(held.blocked());
        let held_hash = held.state_hash();
        app.world_mut().resource_mut::<Session>().sim = Some(held);
        tap(&mut app, KeyCode::F8);
        tap(&mut app, KeyCode::F5);
        assert_eq!(session(&app).sim.as_ref().unwrap().state_hash(), held_hash);
        assert_text(&mut app, &["F5 · Advance held"]);

        let mut last_day = seed();
        let end = month_end(&last_day);
        step_until(&mut last_day, end - 1);
        assert_eq!(last_day.tick(), end - 1);
        app.world_mut().resource_mut::<Session>().sim = Some(last_day);
        tap(&mut app, KeyCode::F5);
        assert_eq!(session(&app).sim.as_ref().unwrap().tick(), end);
        assert_text(&mut app, &["F5 · Month ended"]);
        tap(&mut app, KeyCode::F5);
        assert_eq!(session(&app).sim.as_ref().unwrap().tick(), end);
    }
}
