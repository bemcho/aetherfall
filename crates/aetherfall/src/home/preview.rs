//! The Home overview, and the read-only Science Bench of the Rock City preview. F8 in live Home
//! opens the window in [`bench`] instead.

use af_home::{
    command::{HomeAction, Prompt},
    ids::{BenchId, PlotId},
    jobs::JobChoice,
    ledger::{DiscoveryState, Job, Ledger},
    sim::HomeSim,
    time::{HomeTick, TICKS_PER_DAY, dawn_of},
};
use af_sim::fixed::AETHER60_PER_AETHER;
use bevy::{prelude::*, text::LineBreak, ui::UiSystems};
use gt_settings::{Actions, DialogSystems, WidgetSystems, settings_closed};

use crate::{
    Action, AppState,
    pause::pause_closed,
    ui_feedback::settings_closed_at_frame_start,
    ui_theme::{ACTION_GAP_PX, CARD_INSET_PX, Elevation, TITLE_TEXT_GAP_PX, UiFont, UiTheme},
    widgets::{self, BadgeFill, PANEL_MARGIN_PX, TextStyle, WorldAnchorExclusion},
};

use super::{
    HomeMode, HomeScene, HomeSystems, bench,
    cards::BenchPanelCard,
    driver::{HomeEventMsg, HomeGame, HomeLook, HomeSpeed},
    layout::Place,
    scene::proved_findings,
    text,
    ui_toggle::RockCityView,
    views,
};

use super::SHORT_VIEW_PX;
const SHORT_INSET_PX: f32 = 8.;
const SHORT_PADDING: UiRect = UiRect::axes(Val::Px(SHORT_INSET_PX), Val::Vh(1.5));
const PREVIEW_TOP_PX: f32 = 48.0;
const PREVIEW_WIDTH_PX: f32 = 464.0;
// Vertical spacing compresses in short viewports while text follows UI scale.
const LABEL_GAP: Val = Val::Vh(0.55);
pub(super) const PROGRESS_SCALE: u16 = 1000;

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
pub(super) struct Session {
    selected: Option<Panel>,
    /// The panel of the view F3 left, which opens again on the way back.
    set_aside: Option<Panel>,
    open: Option<(Panel, Entity)>,
    advance: &'static str,
}

impl Session {
    /// Live Home's Science Bench is a window of its own, which takes orders.
    pub(super) fn shows_the_live_bench(&self, mode: HomeMode) -> bool {
        mode == HomeMode::Live && self.selected == Some(Panel::Science)
    }

    fn read_only_panel(&self, mode: HomeMode) -> Option<Panel> {
        self.selected.filter(|_| !self.shows_the_live_bench(mode))
    }

    pub(super) fn close(&mut self) {
        if let Some(panel) = self.selected.take() {
            info!("{} closed", panel.title());
        }
    }
}

pub(super) fn add(app: &mut App) {
    bench::add_science_bench(app);
    app.add_systems(
        PostUpdate,
        fit_preview
            .after(UiSystems::Propagate)
            .before(UiSystems::Layout),
    )
    .add_systems(OnEnter(AppState::Home), |mut commands: Commands| {
        commands.init_resource::<Session>();
    })
    .add_systems(OnExit(AppState::Home), |mut commands: Commands| {
        commands.remove_resource::<Session>();
    })
    .add_systems(
        Update,
        handle_keys
            .run_if(super::city_ready)
            .after(DialogSystems::Draw)
            .after(WidgetSystems::Moved)
            .after(HomeSystems::Input)
            .before(HomeSystems::Sync)
            .run_if(in_state(AppState::Home))
            .run_if(pause_closed)
            .run_if(settings_closed())
            .run_if(settings_closed_at_frame_start),
    )
    .add_systems(
        PostUpdate,
        refresh_panel
            .before(UiSystems::Prepare)
            .run_if(in_state(AppState::Home)),
    );
}

/// The streamed city disables live controls in a standalone preview. Give its
/// playtest the same pause key so lamps and crowds can hold an hour for a picture.
/// On the fallback Table the usual input system already handles this key.
pub(super) fn add_clock_key(app: &mut App) {
    app.add_systems(
        Update,
        pause_the_clock
            .after(HomeSystems::Input)
            .before(handle_keys)
            .run_if(in_state(AppState::Home))
            .run_if(resource_equals(HomeMode::RockCity))
            .run_if(super::art::city::shows)
            .run_if(not(any_with_component::<crate::scene::HomeCover>))
            .run_if(gt_hud::keys_on_world())
            .run_if(pause_closed)
            .run_if(settings_closed())
            .run_if(settings_closed_at_frame_start),
    );
}

fn pause_the_clock(
    actions: Res<Actions<Action>>,
    mut game: ResMut<HomeGame>,
    mut previous: ResMut<super::input::PreviousSpeed>,
) {
    if actions.just_pressed(Action::HomePause) && !actions.just_pressed(Action::Pause) {
        super::input::toggle_pause(&mut game, &mut previous);
    }
}

fn handle_keys(
    keys: Res<ButtonInput<KeyCode>>,
    actions: Res<Actions<Action>>,
    mode: Res<HomeMode>,
    bench_panels: Query<(), With<BenchPanelCard>>,
    mut session: ResMut<Session>,
    mut game: ResMut<HomeGame>,
    mut events: MessageWriter<HomeEventMsg>,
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
            // A speed key of this frame has already started the clock that the Bench panel holds.
            let held = !bench_panels.is_empty() || clock_stands(*mode, &game);
            if session.selected.is_some() && !held {
                let before = game.sim.tick();
                step_until(&mut game, &mut events, before.saturating_add(TICKS_PER_DAY));
                if game.sim.tick() > before {
                    info!("Science Bench advanced");
                }
            }
            return;
        }
        _ => return,
    };

    let old = session.selected;
    session.close();
    if old == Some(panel) {
        return;
    }
    session.selected = Some(panel);
    info!("{} opened", panel.title());
}

/// F3 keeps one panel for each view.
pub(super) fn swap_the_panels(mut session: ResMut<Session>) {
    let Session {
        selected,
        set_aside,
        ..
    } = &mut *session;
    std::mem::swap(selected, set_aside);
}

fn refresh_panel(
    mut commands: Commands,
    mut session: ResMut<Session>,
    mode: Res<HomeMode>,
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    theme: Res<UiTheme>,
    mut events: MessageReader<HomeEventMsg>,
) {
    let changed = !events.is_empty();
    events.clear();
    let wanted = session.read_only_panel(*mode);
    if wanted.is_none() && session.open.is_none() {
        return;
    }
    let advance = advance_hint(*mode, &game);
    if wanted == session.open.map(|(panel, _)| panel) && !changed && session.advance == advance {
        return;
    }
    if let Some((_, root)) = session.open.take() {
        commands.entity(root).despawn();
    }
    if let Some(panel) = wanted {
        let root = spawn(&mut commands, panel, &game.sim, &look, &theme, advance);
        session.open = Some((panel, root));
    }
    session.advance = advance;
}

/// The player paused the clock, or F3 shows Rock City over a Month that must not move.
fn clock_stands(mode: HomeMode, game: &HomeGame) -> bool {
    mode == HomeMode::Preview || game.speed == HomeSpeed::Paused
}

pub(super) fn advance_hint(mode: HomeMode, game: &HomeGame) -> &'static str {
    if game.sim.blocked() {
        "F5 · Advance held"
    } else if game.sim.tick() >= month_end(&game.sim) {
        "F5 · Month ended"
    } else if clock_stands(mode, game) {
        "F5 · Advance paused"
    } else {
        "F5 · Advance one day"
    }
}

pub(super) fn seed_rock_city(mut game: ResMut<HomeGame>, mut events: MessageWriter<HomeEventMsg>) {
    if game.sim.tick() != 0 {
        return;
    }
    game.step(&mut events);
    preview_action(
        &mut game,
        &mut events,
        HomeAction::Dismiss(Prompt::StartCard),
    );

    let bench = BenchId(game.sim.data().jobs.research.bench);
    let job = game
        .sim
        .offers(bench)
        .into_iter()
        .find(|job| matches!(job, JobChoice::Research { .. }));
    // A later Month may have no topic left.
    if let Some(job) = job {
        preview_action(&mut game, &mut events, HomeAction::Assign { bench, job });
    }
    preview_action(
        &mut game,
        &mut events,
        HomeAction::PlaceShelf { plot: PlotId(0) },
    );
    // Include the first dusk's project credit and the following dawn's rules.
    step_until(&mut game, &mut events, dawn_of(2) + 1);
}

fn preview_action(
    game: &mut HomeGame,
    events: &mut MessageWriter<HomeEventMsg>,
    action: HomeAction,
) {
    game.outbox.push(action);
    game.step(events);
}

fn month_end(sim: &HomeSim) -> HomeTick {
    dawn_of(sim.data().clock.month_days + 1)
}

fn step_until(game: &mut HomeGame, events: &mut MessageWriter<HomeEventMsg>, end: HomeTick) {
    let end = end.min(month_end(&game.sim));
    while game.sim.tick() < end && !game.sim.blocked() {
        game.step(events);
    }
}

#[derive(Component)]
enum PreviewPart {
    Root,
    Panel,
    Card,
}

fn fit_preview(
    mut parts: Query<
        (
            &PreviewPart,
            &bevy::ui::ComputedUiRenderTargetInfo,
            &mut Node,
        ),
        Changed<bevy::ui::ComputedUiRenderTargetInfo>,
    >,
) {
    for (part, target, mut node) in &mut parts {
        let short = target.logical_size().y < SHORT_VIEW_PX;
        match part {
            PreviewPart::Root => {
                node.padding.top = px(if short {
                    PANEL_MARGIN_PX
                } else {
                    PREVIEW_TOP_PX
                });
            }
            PreviewPart::Panel | PreviewPart::Card => {
                node.padding = if short {
                    SHORT_PADDING
                } else {
                    UiRect::all(px(CARD_INSET_PX))
                };
                node.row_gap = if short {
                    LABEL_GAP
                } else {
                    px(TITLE_TEXT_GAP_PX)
                };
            }
        }
    }
}

fn spawn(
    commands: &mut Commands,
    panel: Panel,
    sim: &HomeSim,
    look: &HomeLook,
    theme: &UiTheme,
    advance: &str,
) -> Entity {
    let margin = Val::Px(PANEL_MARGIN_PX);
    let root = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                padding: UiRect {
                    left: margin,
                    right: margin,
                    top: Val::Px(PREVIEW_TOP_PX),
                    bottom: px(SHORT_INSET_PX),
                },
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Start,
                ..default()
            },
            Pickable::IGNORE,
            GlobalZIndex(2),
            HomeScene,
            RockCityView,
            PreviewPart::Root,
        ))
        .id();
    commands.entity(root).with_children(|parent| {
        parent
            .spawn((
                widgets::panel_at(Node {
                    width: percent(100),
                    max_width: px(PREVIEW_WIDTH_PX),
                    flex_direction: FlexDirection::Column,
                    flex_shrink: 0.0,
                    ..default()
                }),
                WorldAnchorExclusion,
                PreviewPart::Panel,
            ))
            .with_children(|body| {
                body.spawn(header_row()).with_children(|header| {
                    header.spawn(widgets::styled_text(
                        theme,
                        panel.title(),
                        TextStyle::WindowTitle,
                    ));
                    header.spawn(widgets::badge(theme, "Preview", BadgeFill::Slate));
                });
                body.spawn(header_row()).with_children(|details| {
                    details.spawn(widgets::styled_text(
                        theme,
                        text::date_line(sim, sim.ledger().day),
                        TextStyle::Figure,
                    ));
                    label(
                        details,
                        theme,
                        advance,
                        12.0,
                        UiFont::BodyMedium,
                        UiTheme::ACCENT,
                    );
                });
                match panel {
                    Panel::Home => home(body, sim, look, theme),
                    Panel::Science => science(body, sim, look, theme),
                }
            });
    });
    root
}

pub(super) fn header_row() -> impl Bundle {
    (
        Node {
            align_items: AlignItems::Center,
            justify_content: JustifyContent::SpaceBetween,
            flex_wrap: FlexWrap::Wrap,
            column_gap: px(10),
            row_gap: LABEL_GAP,
            ..default()
        },
        Pickable::IGNORE,
    )
}

fn label(
    parent: &mut ChildSpawnerCommands,
    theme: &UiTheme,
    text: impl Into<String>,
    size: f32,
    font: UiFont,
    color: Color,
) {
    parent
        .spawn(widgets::label(theme, text, size, font, color))
        .insert(TextLayout::linebreak(LineBreak::WordOrCharacter));
}

fn card_row() -> impl Bundle {
    (
        Node {
            column_gap: px(ACTION_GAP_PX),
            ..default()
        },
        Pickable::IGNORE,
    )
}

struct BenchProgress {
    filled: u16,
    tint: Color,
    caption: Option<String>,
}

fn card(
    cards: &mut ChildSpawnerCommands,
    theme: &UiTheme,
    title: impl Into<String>,
    detail: impl Into<String>,
    progress: Option<BenchProgress>,
) {
    cards
        .spawn((
            PreviewPart::Card,
            widgets::panel_at(Node {
                flex_direction: FlexDirection::Column,
                flex_basis: px(0),
                flex_grow: 1.0,
                min_width: px(0),
                ..default()
            }),
        ))
        .with_children(|body| {
            body.spawn(widgets::styled_text(theme, title, TextStyle::CardTitle));
            body.spawn(widgets::styled_text(theme, detail, TextStyle::Body));
            if let Some(BenchProgress {
                filled,
                tint,
                caption,
            }) = progress
            {
                body.spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        margin: UiRect::top(Val::Auto),
                        row_gap: LABEL_GAP,
                        ..default()
                    },
                    Pickable::IGNORE,
                ))
                .with_children(|progress| {
                    if let Some(caption) = caption {
                        label(
                            progress,
                            theme,
                            caption,
                            widgets::SMALL_TEXT_PX,
                            UiFont::Mono,
                            tint,
                        );
                    }
                    progress.spawn(progress_track(filled, tint));
                });
            }
        });
}

pub(super) fn progress_track(progress: u16, fill_color: Color) -> impl Bundle {
    let mut track = Node {
        height: px(8),
        ..default()
    };
    let surface = Elevation::Flush.components(&mut track);
    let filled = f32::from(progress.min(PROGRESS_SCALE)) * 100.0 / f32::from(PROGRESS_SCALE);
    (
        track,
        surface,
        Pickable::IGNORE,
        children![(
            Node {
                width: percent(filled),
                border_radius: BorderRadius::MAX,
                ..default()
            },
            BackgroundColor(fill_color),
            Pickable::IGNORE,
        )],
    )
}

fn home(body: &mut ChildSpawnerCommands, sim: &HomeSim, look: &HomeLook, theme: &UiTheme) {
    let ledger = sim.ledger();
    let aether = ledger.aether / AETHER60_PER_AETHER;
    let income = sim.income_per_day() / AETHER60_PER_AETHER;
    let shelves = views::shelf_views(sim, &look.text);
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
        .keys()
        .filter(|discovery| is_proved(ledger, discovery))
        .count();
    let running = ledger
        .discoveries
        .values()
        .filter(|&&state| state == DiscoveryState::Running)
        .count();

    body.spawn(widgets::styled_text(
        theme,
        format!("{aether} Aether · Income {income:+} / day"),
        TextStyle::Figure,
    ));
    body.spawn(card_row()).with_children(|cards| {
        card(
            cards,
            theme,
            format!("Shelves · {built}/{plots} built"),
            shelf_status,
            None,
        );
        card(
            cards,
            theme,
            "Discoveries",
            format!("{proved} proved · {running} running"),
            None,
        );
    });
}

fn science(body: &mut ChildSpawnerCommands, sim: &HomeSim, look: &HomeLook, theme: &UiTheme) {
    body.spawn(card_row()).with_children(|cards| {
        for hall in views::hall_lines(sim, &look.text, PROGRESS_SCALE) {
            let place = Place::BenchHall(hall.bench);
            let title = look.text.line(&format!("places.{}", place.key()));
            let completed = completed_job(sim, hall.bench, &look.text);
            let (detail, filled, tint, caption) = if let Some(completed) = &completed {
                (
                    completed.as_str(),
                    PROGRESS_SCALE,
                    UiTheme::SUCCESS,
                    Some("100%".into()),
                )
            } else {
                let caption = bench_progress_caption(sim, hall.bench, hall.ring_lit);
                (hall.status(), hall.ring_lit, UiTheme::ACCENT, caption)
            };
            let progress = BenchProgress {
                filled,
                tint,
                caption,
            };
            card(cards, theme, title, detail, Some(progress));
        }
    });
}

pub(super) fn bench_progress_caption(sim: &HomeSim, bench: BenchId, filled: u16) -> Option<String> {
    let ledger = sim.ledger();
    let bench = ledger.benches[usize::from(bench.0)];
    if bench.away.is_some() {
        return Some("Away".into());
    }
    let percent = u32::from(filled) * 100 / u32::from(PROGRESS_SCALE);
    let Some(project_id) = bench.project else {
        // hall_lines projects the first unassigned research onto the research bench.
        // Its fill already comes from that project.
        let paused_research = bench.id.0 == sim.data().jobs.research.bench
            && ledger.projects.values().any(|project| {
                project.bench.is_none() && matches!(project.job, Job::Research { .. })
            });
        return paused_research.then(|| format!("{percent}%"));
    };
    let project = &ledger.projects[&project_id];
    if sim.blocked() {
        return Some("Held".into());
    }
    if sim.tick() >= month_end(sim) {
        return Some("Month ended".into());
    }

    let remaining = match project.needed.saturating_sub(project.done) {
        0 => return None,
        1 => "1 day left".into(),
        days => format!("{days} days left"),
    };
    if matches!(project.job, Job::Research { .. }) {
        Some(format!("{remaining} {percent}%"))
    } else {
        Some(remaining)
    }
}

/// A bench proof stands, and still stands once the discovery goes free at its own covenant's
/// lamp-out. A held row that starts `Free` was never proved (V2 L1668).
fn is_proved(ledger: &Ledger, discovery: &str) -> bool {
    ledger
        .discoveries
        .get(discovery)
        .is_some_and(|state| state.is_proved_before_free())
        || freed_at_its_lamp_out(ledger, discovery)
}

fn freed_at_its_lamp_out(ledger: &Ledger, discovery: &str) -> bool {
    ledger
        .covenant
        .as_ref()
        .is_some_and(|covenant| covenant.out && covenant.discovery == discovery)
}

fn completed_job(sim: &HomeSim, bench: BenchId, labels: &text::HomeText) -> Option<String> {
    let ledger = sim.ledger();
    let bench = ledger.benches[usize::from(bench.0)];
    if bench.project.is_some() || bench.away.is_some() {
        return None;
    }

    let data = sim.data();
    if bench.id.0 == data.jobs.research.bench
        && let Some(discovery) = proved_findings(ledger, data).next_back()
    {
        let entry = data.entry(discovery).expect("validated research row");
        return Some(format!("{} proved", entry.name));
    }

    // The preview never assigns nets manually. Every credited round comes from the fixed bench.
    let nets = &data.jobs.mending_nets;
    if bench.id.0 == nets.fixed_bench && ledger.nets_rounds > 0 {
        return Some(format!("{} complete", labels.line("jobs.mending_nets")));
    }
    None
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use af_cards::use_row::Area;
    use af_home::{
        ledger::{Away, AwayReason},
        testkit,
        trace::run_to_block,
    };
    use af_sim::outcome::EndReason;
    use bevy::{
        asset::AssetEventSystems,
        camera::{CameraPlugin, CameraUpdateSystems, RenderTarget, visibility::update_frusta},
        image::{ImagePlugin, TextureAtlasPlugin},
        input::ButtonState,
        mesh::MeshPlugin,
        picking::DefaultPickingPlugins,
        render::{camera::camera_system, texture::ManualTextureViews},
        text::{TextLayoutInfo, TextPlugin},
        time::TimeUpdateStrategy,
        ui::{
            ComputedUiRenderTargetInfo, ComputedUiTargetCamera, IsDefaultUiCamera,
            UiGlobalTransform, UiPlugin, UiScale,
        },
        ui_widgets::Button,
        window::ExitCondition,
    };
    use gt_settings::{OpenSettings, SettingsOpen};

    use crate::{
        driver::Match,
        home::{cards::card_homes::quiet_say_sim, live_home_playtest_app},
        tests::{FRAME, Scratch, key, launch_app_with, tap},
        widgets::ui_fixtures::load_theme_fonts,
    };

    fn launch(scratch: &Scratch) -> App {
        let mut app = launch_app_with(scratch, &["--rock-city"], |_| {});
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        app.update();
        app
    }

    #[test]
    fn f3_keeps_one_panel_for_each_view_and_f5_leaves_the_live_month_alone() {
        let scratch = Scratch::new("preview-f3-panels");
        let mut app = live_home_playtest_app(&scratch, |_| {});
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        tap(&mut app, KeyCode::F7);
        assert_panel(&app, Some(Panel::Home));

        tap(&mut app, KeyCode::F3);
        assert_panel(&app, None);
        tap(&mut app, KeyCode::F8);
        assert_panel(&app, Some(Panel::Science));
        assert_eq!(session(&app).advance, "F5 · Advance paused");
        let before = home_sim(&app).state_hash();
        tap(&mut app, KeyCode::F5);
        assert_eq!(home_sim(&app).state_hash(), before);

        tap(&mut app, KeyCode::F3);
        assert_panel(&app, Some(Panel::Home));
        tap(&mut app, KeyCode::F3);
        assert_panel(&app, Some(Panel::Science));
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

    /// Answers the Call and the Weighing gate with a drawn report, as the trip to the match
    /// will (M12 Tasks 11 and 13). Until then the preview holds at the Call (M12 Task 5).
    /// The Say then runs at the dawn of day 16 and its card holds the clock (M13 Task 5); it is
    /// dismissed as the Say card's button will (M13 Task 10), so the month runs on.
    fn weigh_at_the_call(sim: &mut HomeSim) {
        run_to_block(sim, TICKS_PER_DAY * 15);
        assert!(
            sim.ledger().prompts.contains(&Prompt::Call),
            "no Call at tick {}",
            sim.tick()
        );
        accept(sim, HomeAction::GoToWeighing);
        run_to_block(sim, TICKS_PER_DAY);
        let draw = testkit::report(None, EndReason::Timeout, (600, 600), (0, 0), (0, 0), (0, 0));
        accept(sim, HomeAction::RecordWeighing(draw));
        assert!(
            sim.ledger().prompts.contains(&Prompt::Say),
            "no Say at tick {}",
            sim.tick()
        );
        accept(sim, HomeAction::Dismiss(Prompt::Say));
    }

    fn accept(sim: &mut HomeSim, action: HomeAction) {
        let events = testkit::act(sim, action);
        assert_eq!(testkit::refusal(&events), None);
    }

    fn session(app: &App) -> &Session {
        app.world().resource::<Session>()
    }

    fn home_sim(app: &App) -> &HomeSim {
        &app.world().resource::<HomeGame>().sim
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

    fn layout_app(scratch: &Scratch, size: UVec2) -> (App, Entity) {
        let mut app = launch_app_with(scratch, &["--rock-city"], |app| {
            app.add_plugins((
                WindowPlugin {
                    primary_window: None,
                    exit_condition: ExitCondition::DontExit,
                    ..default()
                },
                CameraPlugin,
                ImagePlugin::default(),
                TextureAtlasPlugin,
                MeshPlugin,
                TextPlugin,
                UiPlugin,
                DefaultPickingPlugins,
            ));
            // Run Bevy's render-side camera update before UI target propagation, without a GPU.
            app.init_resource::<ManualTextureViews>().add_systems(
                PostUpdate,
                camera_system
                    .in_set(CameraUpdateSystems)
                    .before(AssetEventSystems)
                    .before(update_frusta),
            );
        });
        let camera = app
            .world_mut()
            .spawn((Camera2d, RenderTarget::None { size }, IsDefaultUiCamera))
            .id();
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        app.update();
        load_theme_fonts(&mut app);
        (app, camera)
    }

    fn bounds(world: &World, entity: Entity, context: &str) -> Rect {
        let size = world.get::<ComputedNode>(entity).unwrap().size();
        let centre = world.get::<UiGlobalTransform>(entity).unwrap().translation;
        assert!(
            size.cmpgt(Vec2::ZERO).all(),
            "{context}, node {entity} has size {size:?}, parent {:?}, text {:?}, target {:?}",
            world.get::<ChildOf>(entity).map(ChildOf::parent),
            world.get::<Text>(entity).map(|text| text.0.as_str()),
            world.get::<ComputedUiRenderTargetInfo>(entity),
        );
        Rect::from_center_size(centre, size)
    }

    fn assert_fits(world: &World, entity: Entity, available: Rect, context: &str) {
        let bounds = bounds(world, entity, context);
        let rounding = Vec2::ONE;
        assert!(
            bounds.min.cmpge(available.min - rounding).all()
                && bounds.max.cmple(available.max + rounding).all(),
            "{context}, node {entity} bounds {bounds:?} exceed {available:?}"
        );
        assert_eq!(world.get::<Pickable>(entity), Some(&Pickable::IGNORE));
        assert!(world.get::<Button>(entity).is_none());
        if let Some(text) = world.get::<Text>(entity) {
            let layout = world.get::<TextLayoutInfo>(entity).unwrap();
            assert!(
                !layout.glyphs.is_empty(),
                "{context}, node {entity} has no glyphs for {:?}",
                text.0,
            );
            assert!(
                layout.size.cmple(bounds.size() + rounding).all(),
                "{context}, node {entity} text {:?} measures {:?} within {bounds:?}",
                text.0,
                layout.size,
            );
        }
        if let Some(children) = world.get::<Children>(entity) {
            let inset = world.get::<ComputedNode>(entity).unwrap().content_inset();
            let content =
                Rect::from_corners(bounds.min + inset.min_inset, bounds.max - inset.max_inset);
            for &child in children {
                assert_fits(world, child, content, context);
            }
        }
    }

    fn preview_cards(world: &World, panel: Entity) -> [Entity; 2] {
        let row = *world.get::<Children>(panel).unwrap().last().unwrap();
        let &[left, right] = &**world.get::<Children>(row).unwrap() else {
            panic!("expected two preview cards");
        };
        [left, right]
    }

    #[test]
    fn preview_surfaces_keep_text_and_raised_cards_inside_the_viewport() {
        let scratch = Scratch::new("rock-city-preview-layout");
        let cases = [
            (UVec2::new(1280, 720), 1.0),
            (UVec2::new(1280, 720), 2.0),
            (UVec2::new(640, 360), 1.5),
            (UVec2::new(720, 400), 1.0),
            (UVec2::new(720, 400), 2.0),
        ];
        let (mut app, camera) = layout_app(&scratch, cases[0].0);
        for (panel, shortcut) in [(Panel::Home, KeyCode::F7), (Panel::Science, KeyCode::F8)] {
            key(&mut app, shortcut, ButtonState::Pressed);
            for (index, (size, scale)) in cases.into_iter().enumerate() {
                app.insert_resource(UiScale(scale));
                *app.world_mut().get_mut::<RenderTarget>(camera).unwrap() =
                    RenderTarget::None { size };
                app.update();
                if index == 0 {
                    key(&mut app, shortcut, ButtonState::Released);
                }
                assert_panel(&app, Some(panel));
                let (_, root) = session(&app).open.unwrap();
                let world = app.world();
                let context = format!("{panel:?} at {size} physical pixels, UI scale {scale}");
                let viewport = Rect::from_corners(Vec2::ZERO, size.as_vec2());
                assert_eq!(
                    world
                        .get::<Camera>(camera)
                        .unwrap()
                        .physical_viewport_size(),
                    Some(size),
                    "{context}, camera {camera} viewport",
                );
                assert_eq!(
                    world.get::<ComputedUiTargetCamera>(root).unwrap().get(),
                    Some(camera),
                    "{context}, root {root} camera",
                );
                let target = world.get::<ComputedUiRenderTargetInfo>(root).unwrap();
                assert_eq!(
                    (target.physical_size(), target.scale_factor()),
                    (size, scale),
                    "{context}, root {root} target",
                );
                assert_eq!(
                    bounds(world, root, &context),
                    viewport,
                    "{context}, root {root}"
                );
                let surface = world.get::<Children>(root).unwrap()[0];
                assert!(world.get::<WorldAnchorExclusion>(surface).is_some());
                assert_fits(world, root, viewport, &context);
                let rows = world.get::<Children>(surface).unwrap();
                let header = world.get::<Children>(rows[0]).unwrap();
                let near = |actual: f32, logical: f32| {
                    assert!(
                        (actual - logical * scale).abs() <= widgets::ui_fixtures::EDGE_TOLERANCE_PX,
                        "{context}: {actual} vs {logical} at {scale}"
                    );
                };
                near(bounds(world, header[0], &context).height(), 30.);
                let badge = world.get::<Children>(header[1]).unwrap()[0];
                assert_eq!(world.get::<Text>(badge).unwrap().0, "Preview");
                let date = world.get::<Children>(rows[1]).unwrap()[0];
                assert_eq!(world.get::<TextColor>(date).unwrap().0, UiTheme::ACCENT);
                let cards = preview_cards(world, surface);
                use widgets::ui_fixtures::check_type;
                check_type(world, badge, 12., 14.4, scale);
                check_type(world, date, 13., 15.6, scale);
                if panel == Panel::Home {
                    check_type(world, rows[2], 13., 15.6, scale);
                }
                for card in cards {
                    check_type(
                        world,
                        world.get::<Children>(card).unwrap()[0],
                        17.,
                        20.4,
                        scale,
                    );
                }
                if target.logical_size().y >= SHORT_VIEW_PX {
                    near(
                        bounds(world, rows[1], &context).min.y
                            - bounds(world, rows[0], &context).max.y,
                        TITLE_TEXT_GAP_PX,
                    );
                    for card in cards {
                        let lines = world.get::<Children>(card).unwrap();
                        let name = bounds(world, lines[0], &context);
                        let detail = bounds(world, lines[1], &context);
                        near(detail.min.y - name.max.y, TITLE_TEXT_GAP_PX);
                        near(
                            name.min.x - bounds(world, card, &context).min.x,
                            CARD_INSET_PX + crate::ui_theme::SURFACE_BORDER_PX,
                        );
                        near(detail.height(), 19.);
                    }
                }
                let [left, right] = cards.map(|card| bounds(world, card, &context));
                assert!(
                    right.min.x > left.max.x,
                    "{context}, cards {left:?} and {right:?} overlap"
                );
                assert!(
                    (left.width() - right.width()).abs() <= 1.0,
                    "{context}, cards {left:?} and {right:?} differ in width",
                );
                for raised in [surface, cards[0], cards[1]] {
                    assert_eq!(world.get::<BoxShadow>(raised).unwrap().len(), 2);
                    assert!(world.get::<BorderGradient>(raised).is_some());
                    assert!(
                        world
                            .get::<ComputedNode>(raised)
                            .unwrap()
                            .padding()
                            .min_inset
                            .x
                            > 0.0
                    );
                }
                if panel == Panel::Science {
                    assert_science_cards(
                        &app,
                        ["Long Count 1 / 10", "Mending nets 1 / 10"],
                        [Some("9 days left 10%"), Some("9 days left")],
                        [0.1; 2],
                        [UiTheme::ACCENT; 2],
                        &context,
                    );
                }
            }
        }
        tap(&mut app, KeyCode::F5);
        assert_science_cards(
            &app,
            ["Long Count 2 / 10", "Mending nets 2 / 10"],
            [Some("8 days left 20%"), Some("8 days left")],
            [0.2; 2],
            [UiTheme::ACCENT; 2],
            "Science after F5",
        );
    }

    fn assert_science_cards(
        app: &App,
        details: [&str; 2],
        captions: [Option<&str>; 2],
        fractions: [f32; 2],
        tints: [Color; 2],
        context: &str,
    ) {
        assert_panel(app, Some(Panel::Science));
        let world = app.world();
        let (_, root) = session(app).open.unwrap();
        let surface = world.get::<Children>(root).unwrap()[0];
        let cards = preview_cards(world, surface);
        for (index, card) in cards.into_iter().enumerate() {
            let children = world.get::<Children>(card).unwrap();
            assert_eq!(
                world.get::<Text>(children[1]).unwrap().0,
                details[index],
                "{context}"
            );
            let progress = world.get::<Children>(children[2]).unwrap();
            let (&track, labels) = progress.split_last().unwrap();
            let track_bounds = bounds(world, track, context);
            let card_inset = world.get::<ComputedNode>(card).unwrap().content_inset();
            let card_bottom = bounds(world, card, context).max.y - card_inset.max_inset.y;
            assert!(
                (track_bounds.max.y - card_bottom).abs() <= 1.0,
                "{context}, progress bar is not at the bottom of its card",
            );
            if let Some(expected) = captions[index] {
                let &[label] = labels else {
                    panic!("{context}, expected a progress caption");
                };
                assert_eq!(world.get::<Text>(label).unwrap().0, expected, "{context}");
                assert_eq!(
                    world.get::<TextColor>(label).unwrap().0,
                    tints[index],
                    "{context}, caption {expected:?} tint",
                );
                let layout = world.get::<TextLayoutInfo>(label).unwrap();
                let caption_bounds = bounds(world, label, context);
                assert!(
                    !layout.glyphs.is_empty()
                        && layout.glyphs.iter().all(|glyph| glyph.line_index == 0)
                        && layout.size.cmple(caption_bounds.size() + Vec2::ONE).all(),
                    "{context}, caption {expected:?} does not fit on one line",
                );
                assert!(
                    bounds(world, children[1], context).max.y < caption_bounds.min.y
                        && caption_bounds.max.y < track_bounds.min.y,
                    "{context}, caption {expected:?} overlaps the elapsed count or progress bar",
                );
            } else {
                assert!(labels.is_empty(), "{context}, unexpected progress caption");
            }
            let fill = world.get::<Children>(track).unwrap()[0];
            assert_eq!(
                world.get::<BackgroundColor>(fill).unwrap().0,
                tints[index],
                "{context}, {} fill color",
                details[index],
            );
            let track_width = world
                .get::<ComputedNode>(track)
                .unwrap()
                .content_box()
                .width();
            let actual = world.get::<ComputedNode>(fill).unwrap().size().x;
            let expected = track_width * fractions[index];
            assert!(
                (actual - expected).abs() <= 1.0,
                "{context}, track {track} fill is {actual}px, expected {expected}px",
            );
        }
    }

    #[test]
    fn science_research_percent_rounds_down_and_respects_bench_status() {
        let scratch = Scratch::new("rock-city-preview-percent");
        let small = UVec2::new(720, 400);
        let (mut app, camera) = layout_app(&scratch, small);
        let sim = home_sim(&app);
        let data = sim.data().clone();
        let setup = sim.setup().clone();
        let mut active = testkit::state_of(sim);
        let bench = usize::from(data.jobs.research.bench);
        let project = active.ledger.benches[bench].project.unwrap();
        active.ledger.projects.get_mut(&project).unwrap().needed = 6;

        let mut held = active.clone();
        held.ledger.prompts.push(Prompt::StartCard);
        let mut away = active.clone();
        away.ledger.benches[bench].away = Some(Away {
            back_on: 3,
            reason: AwayReason::Nursing,
            pay_on_return: 0,
        });
        let mut ended = active.clone();
        ended.tick = month_end(sim);
        ended.ledger.day = data.clock.month_days;
        // Keep the project assigned while exercising a full-width fill.
        let mut full = active.clone();
        full.ledger.projects.get_mut(&project).unwrap().done = 6;

        for (size, scale) in [(small, 2.0), (UVec2::new(1280, 720), 1.0)] {
            app.insert_resource(UiScale(scale));
            *app.world_mut().get_mut::<RenderTarget>(camera).unwrap() = RenderTarget::None { size };
            for (state, done, fraction, captions) in [
                (
                    &active,
                    1,
                    0.166,
                    [Some("5 days left 16%"), Some("9 days left")],
                ),
                (&held, 1, 0.166, [Some("Held"); 2]),
                (&away, 1, 0.166, [Some("Away"), Some("9 days left")]),
                (&ended, 1, 0.166, [Some("Month ended"); 2]),
                (&full, 6, 1.0, [None, Some("9 days left")]),
            ] {
                app.world_mut().resource_mut::<HomeGame>().sim =
                    testkit::from_state(data.clone(), setup.clone(), state.clone());
                tap(&mut app, KeyCode::F8);
                let context = format!("{:?} at {size}, UI scale {scale}", captions[0]);
                assert_science_cards(
                    &app,
                    [&format!("Long Count {done} / 6"), "Mending nets 1 / 10"],
                    captions,
                    [fraction, 0.1],
                    [UiTheme::ACCENT; 2],
                    &context,
                );
                assert_fits(
                    app.world(),
                    session(&app).open.unwrap().1,
                    Rect::from_corners(Vec2::ZERO, size.as_vec2()),
                    &context,
                );
                tap(&mut app, KeyCode::F8);
            }
        }
    }

    #[test]
    fn science_cards_show_completed_jobs_after_advancing_at_narrow_size() {
        let scratch = Scratch::new("rock-city-preview-completed");
        let size = UVec2::new(720, 400);
        let (mut app, camera) = layout_app(&scratch, size);
        app.insert_resource(UiScale(2.0));
        tap(&mut app, KeyCode::F8);
        assert_science_cards(
            &app,
            ["Long Count 1 / 10", "Mending nets 1 / 10"],
            [Some("9 days left 10%"), Some("9 days left")],
            [0.1; 2],
            [UiTheme::ACCENT; 2],
            "first open",
        );

        for _ in 2..10 {
            tap(&mut app, KeyCode::F5);
        }
        assert_science_cards(
            &app,
            ["Long Count 9 / 10", "Mending nets 9 / 10"],
            [Some("1 day left 90%"), Some("1 day left")],
            [0.9; 2],
            [UiTheme::ACCENT; 2],
            "before the first completions",
        );
        tap(&mut app, KeyCode::F5);
        let ledger = home_sim(&app).ledger();
        assert_eq!(ledger.day, 11);
        // At the dawn of day 11 the Keepers and the rival file (V2 L1540, R62-R65).
        assert_eq!(ledger.discoveries["PLA-2c"], DiscoveryState::Docketed);
        assert!(ledger.benches[0].project.is_none());
        assert_eq!(ledger.nets_rounds, 1);
        let nets = &ledger.projects[&ledger.benches[1].project.unwrap()];
        assert_eq!(nets.job, Job::MendingNets);
        assert_eq!(nets.done, 0);
        assert_science_cards(
            &app,
            ["Long Count proved", "Mending nets 0 / 10"],
            [Some("100%"), Some("10 days left")],
            [1.0, 0.0],
            [UiTheme::SUCCESS, UiTheme::ACCENT],
            "first nets round replaced by ongoing work",
        );

        tap(&mut app, KeyCode::F5);
        let tick = home_sim(&app).tick();
        tap(&mut app, KeyCode::F8);
        assert_panel(&app, None);
        tap(&mut app, KeyCode::F8);
        assert_eq!(home_sim(&app).tick(), tick);
        assert_science_cards(
            &app,
            ["Long Count proved", "Mending nets 1 / 10"],
            [Some("100%"), Some("9 days left")],
            [1.0, 0.1],
            [UiTheme::SUCCESS, UiTheme::ACCENT],
            "reopened with one completed and one active job",
        );

        for _ in 12..15 {
            tap(&mut app, KeyCode::F5);
        }
        // The Call opens at the dawn of day 15 and F5 is held until it is answered.
        let at_call = home_sim(&app).tick();
        assert_eq!(
            (home_sim(&app).ledger().day, at_call),
            (15, dawn_of(15) + 1)
        );
        tap(&mut app, KeyCode::F5);
        assert_eq!(home_sim(&app).tick(), at_call);
        weigh_at_the_call(&mut app.world_mut().resource_mut::<HomeGame>().sim);
        for _ in 16..21 {
            tap(&mut app, KeyCode::F5);
            // The event card of day 19 holds F5 too.
            testkit::answer_quietly(&mut app.world_mut().resource_mut::<HomeGame>().sim);
        }
        let sim = home_sim(&app);
        let ledger = sim.ledger();
        assert_eq!(ledger.day, 21);
        assert_eq!(ledger.nets_rounds, 2);
        assert!(ledger.benches.iter().all(|bench| bench.project.is_none()));
        let tick = sim.tick();
        let completed = ["Long Count proved", "Mending nets complete"];
        let captions = [Some("100%"); 2];
        assert_science_cards(
            &app,
            completed,
            captions,
            [1.0; 2],
            [UiTheme::SUCCESS; 2],
            "both benches idle after completion",
        );

        for (size, scale) in [(size, 2.0), (UVec2::new(640, 360), 1.5)] {
            tap(&mut app, KeyCode::F7);
            assert_panel(&app, Some(Panel::Home));
            app.insert_resource(UiScale(scale));
            *app.world_mut().get_mut::<RenderTarget>(camera).unwrap() = RenderTarget::None { size };
            tap(&mut app, KeyCode::F8);
            assert_eq!(home_sim(&app).tick(), tick);
            let context = format!("completed Science after reopening at {size}, UI scale {scale}");
            assert_science_cards(
                &app,
                completed,
                captions,
                [1.0; 2],
                [UiTheme::SUCCESS; 2],
                &context,
            );
            assert_fits(
                app.world(),
                session(&app).open.unwrap().1,
                Rect::from_corners(Vec2::ZERO, size.as_vec2()),
                &context,
            );
        }
        tap(&mut app, KeyCode::F5);
        assert_eq!(home_sim(&app).tick(), tick + TICKS_PER_DAY);
        assert_science_cards(
            &app,
            completed,
            captions,
            [1.0; 2],
            [UiTheme::SUCCESS; 2],
            "a day later with both benches idle",
        );
    }

    #[test]
    fn science_cards_keep_paused_progress_without_a_countdown() {
        let scratch = Scratch::new("rock-city-preview-paused");
        let size = UVec2::new(720, 400);
        let (mut app, _) = layout_app(&scratch, size);
        app.insert_resource(UiScale(2.0));
        let bench = BenchId(home_sim(&app).data().jobs.research.bench);
        app.world_mut()
            .resource_mut::<HomeGame>()
            .outbox
            .push(HomeAction::Stop { bench });
        tap(&mut app, KeyCode::F8);
        for (detail, caption, fill) in [
            ("Mending nets 2 / 10", "8 days left", 0.2),
            ("Mending nets 3 / 10", "7 days left", 0.3),
        ] {
            tap(&mut app, KeyCode::F5);
            let context = format!("paused Science after F5 at 720x400 and UI scale 2, {detail}");
            assert_science_cards(
                &app,
                ["paused, Long Count 1 / 10", detail],
                [Some("10%"), Some(caption)],
                [0.1, fill],
                [UiTheme::ACCENT; 2],
                &context,
            );
            assert_fits(
                app.world(),
                session(&app).open.unwrap().1,
                Rect::from_corners(Vec2::ZERO, size.as_vec2()),
                &context,
            );
        }
    }

    #[test]
    fn science_cards_keep_an_empty_research_bench_without_a_caption() {
        let scratch = Scratch::new("rock-city-preview-empty-research");
        let (mut app, _) = layout_app(&scratch, UVec2::new(720, 400));
        app.insert_resource(UiScale(2.0));
        let mut sim = testkit::home();
        testkit::dismiss_start_card(&mut sim);
        app.world_mut().resource_mut::<HomeGame>().sim = sim;
        tap(&mut app, KeyCode::F8);
        assert_science_cards(
            &app,
            ["idle", "Mending nets 0 / 10"],
            [None, Some("10 days left")],
            [0.0; 2],
            [UiTheme::ACCENT; 2],
            "Science with an empty research bench",
        );
    }

    #[test]
    fn rock_city_walk_opens_and_closes_real_home_views() {
        let scratch = Scratch::new("rock-city-preview-walk");
        let mut app = launch(&scratch);
        assert_panel(&app, None);
        assert_text(&mut app, &[super::super::TO_BATTLE]);
        let tick = home_sim(&app).tick();
        tap(&mut app, KeyCode::F5);
        assert_eq!(home_sim(&app).tick(), tick);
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
        let tick = home_sim(&app).tick();
        tap(&mut app, KeyCode::F5);
        assert_eq!(home_sim(&app).tick(), tick + TICKS_PER_DAY);
        assert_text(&mut app, &["Long Count 2 / 10", "Mending nets 2 / 10"]);
        let (_, bench_root) = session(&app).open.unwrap();
        tap(&mut app, KeyCode::F8);
        assert_panel(&app, None);
        assert!(app.world().get_entity(bench_root).is_err());
        assert_eq!(app.world().resource::<Match>().sim.tick(), battle_tick);
    }

    #[test]
    fn the_preview_of_a_later_month_names_its_date() {
        let scratch = Scratch::new("rock-city-preview-later-month");
        let mut app = launch(&scratch);
        let mut first = testkit::home();
        testkit::play_a_month(&mut first, "PLA-2c", Area::People);
        app.world_mut().resource_mut::<HomeGame>().sim = testkit::month_after(&first);
        tap(&mut app, KeyCode::F7);
        assert_text(&mut app, &["Year 340, Month 2, day 16"]);
    }

    #[test]
    fn direct_switches_and_f9_keep_the_live_bench_progress() {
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
        assert_text(&mut app, &["Long Count 2 / 10", "8 days left 20%"]);
        let tick = home_sim(&app).tick();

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
        assert_eq!(home_sim(&app).tick(), tick);
        assert_text(
            &mut app,
            &[
                "Long Count 2 / 10",
                "Mending nets 2 / 10",
                "8 days left 20%",
            ],
        );
    }

    #[test]
    fn the_live_clock_advances_the_open_science_bench() {
        let scratch = Scratch::new("rock-city-live-bench");
        let mut app = launch(&scratch);
        tap(&mut app, KeyCode::F8);
        assert_text(&mut app, &["Long Count 1 / 10", "Mending nets 1 / 10"]);
        let tick = home_sim(&app).tick();

        app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
        for _ in 0..1200 {
            app.update();
        }

        assert_eq!(home_sim(&app).tick(), tick + TICKS_PER_DAY);
        assert_text(&mut app, &["Long Count 2 / 10", "Mending nets 2 / 10"]);
    }

    #[test]
    fn modals_and_simultaneous_shortcuts_guard_the_preview() {
        let scratch = Scratch::new("rock-city-preview-guards");
        let mut app = launch(&scratch);
        chord(&mut app, &[KeyCode::F7, KeyCode::F8]);
        chord(&mut app, &[KeyCode::F6, KeyCode::F7]);
        assert_panel(&app, None);
        tap(&mut app, KeyCode::F7);
        let tick = home_sim(&app).tick();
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
        assert_eq!(home_sim(&app).tick(), tick);

        tap(&mut app, KeyCode::F5);
        assert_eq!(home_sim(&app).tick(), tick + TICKS_PER_DAY);
    }

    #[test]
    fn advance_respects_holds_and_the_final_day() {
        let scratch = Scratch::new("rock-city-preview-bounds");
        let (mut app, _) = layout_app(&scratch, UVec2::new(720, 400));
        let mut held = testkit::home();
        held.step(&[]);
        assert!(held.blocked());
        let held_hash = held.state_hash();
        let mut last_day =
            std::mem::replace(&mut app.world_mut().resource_mut::<HomeGame>().sim, held);
        tap(&mut app, KeyCode::F8);
        tap(&mut app, KeyCode::F5);
        assert_eq!(home_sim(&app).state_hash(), held_hash);
        assert_text(&mut app, &["F5 · Advance held"]);
        assert_science_cards(
            &app,
            ["idle", "Mending nets 0 / 10"],
            [None, Some("Held")],
            [0.0; 2],
            [UiTheme::ACCENT; 2],
            "after F5 with a held advance",
        );

        let end = month_end(&last_day);
        weigh_at_the_call(&mut last_day);
        testkit::run_quietly_to_tick(&mut last_day, end - 2);
        let bench = BenchId(last_day.data().jobs.mending_nets.fixed_bench);
        let events = testkit::act(
            &mut last_day,
            HomeAction::Assign {
                bench,
                job: JobChoice::MendingNets,
            },
        );
        assert_eq!(testkit::refusal(&events), None);
        assert_eq!(last_day.tick(), end - 1);
        app.world_mut().resource_mut::<HomeGame>().sim = last_day;
        tap(&mut app, KeyCode::F5);
        assert_eq!(home_sim(&app).tick(), end);
        assert_text(&mut app, &["F5 · Month ended"]);
        assert_science_cards(
            &app,
            ["Long Count proved", "Mending nets 0 / 10"],
            [Some("100%"), Some("Month ended")],
            [1.0, 0.0],
            [UiTheme::SUCCESS, UiTheme::ACCENT],
            "after the month ends with unfinished work",
        );
        tap(&mut app, KeyCode::F5);
        assert_eq!(home_sim(&app).tick(), end);
    }

    #[test]
    fn an_idle_bench_1_names_the_finding_proved_last_of_the_two() {
        let mut sim = quiet_say_sim();
        let text = text::HomeText::builtin().unwrap();
        let both_proved = |sim: &HomeSim| {
            let findings: Vec<_> = proved_findings(sim.ledger(), sim.data()).collect();
            assert_eq!(findings, ["PLA-2c", "PLA-2d"]);
            completed_job(sim, BenchId(0), &text)
        };

        let waiting = both_proved(&sim);
        testkit::act_accepted(&mut sim, HomeAction::NameQuietArea { area: Area::War });
        let named = both_proved(&sim);

        for line in [waiting, named] {
            assert_eq!(line.as_deref(), Some("Storm Salt proved"));
        }
    }
}
