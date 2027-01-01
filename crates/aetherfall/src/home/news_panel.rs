//! The news digest's panel on the tree wall: the "News from the fields" button, the mirrored
//! on/off switch, the first-visit panel and its scrolling column (M22 Task 8, NEWS 3, 6). Nothing
//! here reads or writes home state: the digest is app state only.

use std::{collections::BTreeSet, path::PathBuf};

use af_cards::use_row::Field;
use af_news::cache::{Cache, Shown};
use af_news::date::day_of;
use af_news::{NewsConfig, SourceSet};
use bevy::{
    ecs::system::SystemParam,
    input::mouse::MouseScrollUnit,
    picking::events::PointerScroll,
    prelude::*,
    ui::{UiScale, UiSystems},
    ui_widgets::Activate,
    window::PrimaryWindow,
};
use gt_settings::{SetGameValue, Settings};

use crate::{
    AppState,
    args::Flags,
    ui_theme::{
        ACTION_HEIGHT_PX, CARD_INSET_PX, DIALOG_INSET_PX, Elevation, FOCUS_RING_OFFSET_PX,
        FOCUS_RING_PX, ROW_ACTION_GAP_PX, SECTION_GAP_PX, TITLE_TEXT_GAP_PX, UiTheme,
    },
    widgets::{
        self, BadgeFill, Draggable, KeepLabelsOff, PANEL_MARGIN_PX, TextStyle, WindowHeader, badge,
        styled_text,
    },
};

use super::{
    BELOW_TOP_ROW_PX, HomeMode, HomeScene, browser,
    escape::{ClosesOnEscape, despawn_on_escape},
    month_window::MonthInView,
    news::{self, NewsRowView},
    news_fetch::{FetchEnd, FetchRequests, NewsFetch},
    next_step_line::BelowTheHint,
    text::HomeText,
    tree_wall::{NewsSlot, TreeWallOpen},
    ui_toggle::{HeaderIsFull, HomeWindows, OpenInFull, WindowsInFull, home_ui_shown},
};

const NEWS_WINDOW: Draggable = Draggable("news");

const PANEL_WIDTH_PX: f32 = 720.0;
/// Reserve the external Minimize and Hide strip on both sides to keep the panel centred.
const WINDOW_CONTROLS_PX: f32 = 48.0;
/// Leave the Bench hall drop targets above the digest free.
const PANEL_HEIGHT_FRACTION: f32 = 0.4;
/// Keep room for a story on short screens while the Bench halls stay accessible above.
const PANEL_MIN_HEIGHT_PX: f32 = 240.0;
const FOCUSED_OPEN_PX: f32 = ACTION_HEIGHT_PX + 2.0 * (FOCUS_RING_OFFSET_PX + FOCUS_RING_PX);
const CREDIT_GAP_PX: f32 = 8.0; // Owner 2026-12-17
const FOOTER_GAP_PX: f32 = 4.0; // Owner 2026-12-17
const SLOT_GAP_PX: f32 = 8.0;
/// Distance per wheel line (NEWS 3).
const SCROLL_LINE_PX: f32 = 40.0;
/// The news UI sits above the home hint (z 1, M9) and the preview panels (z 2, M11), and below the
/// template's dialogs and Settings screen (`DialogStyle::default` z 950, `SCREEN_Z` 1000).
const NEWS_LAYER: i32 = 4;

/// The digest's app state: the feed list, the cache it read, the two Settings values and the fetch
/// flags (NEWS 3, 4, 6). None of it is saved or reaches the home simulation.
#[derive(Resource)]
pub struct NewsState {
    pub config: NewsConfig,
    pub cache_path: PathBuf,
    pub cache: Option<Cache>,
    pub switch_on: bool,
    pub source_set: SourceSet,
    pub seen: bool,
    pub fetch_allowed: bool,
    pub refresh_requested: bool,
    /// The digest `refresh_digest` last found, and what it was computed from.
    digest: Option<Shown>,
    digest_key: Option<DigestKey>,
    /// How many fetches replaced `cache`, so a digest from an older cache is never shown.
    cache_writes: u32,
}

/// What the digest was computed from: the cache, the switch, the source set and the day (NEWS 3).
#[derive(Clone, Copy, PartialEq, Eq)]
struct DigestKey {
    cache_writes: u32,
    switch_on: bool,
    source_set: SourceSet,
    today: u32,
}

impl NewsState {
    /// Recomputes the digest only when the cache, the switch, the source set or the day changed,
    /// so a frame that changes nothing costs one comparison instead of a cache clone (NEWS 3).
    fn refresh_digest(&mut self) {
        let today = day_of(news::now_s());
        let key = DigestKey {
            cache_writes: self.cache_writes,
            switch_on: self.switch_on,
            source_set: self.source_set,
            today,
        };
        if self.digest_key == Some(key) {
            return;
        }
        let digest = if self.switch_on {
            self.cache
                .as_ref()
                .and_then(|cache| news::shown_for(cache, today, self.source_set, &self.config))
        } else {
            None
        };
        self.digest = digest;
        self.digest_key = Some(key);
    }

    /// The digest the panel may show, as the last `refresh_digest` found it (NEWS 3).
    fn digest(&self) -> Option<&Shown> {
        self.digest.as_ref()
    }
}

/// Whether a link click opens the browser; an agent playtest only logs it (M22-A8).
#[derive(Resource)]
struct NewsPlaytest(bool);

/// Whether the first Home visit of this session has already asked for a fetch (NEWS 6).
#[derive(Resource, Default)]
struct NewsEntry(bool);

/// The tree wall's title row, which the digest's button and switch fill (M22-A8).
#[derive(Component)]
pub struct NewsButton;

/// The mirrored "Science news from the web" switch (NEWS 6).
#[derive(Component)]
pub struct NewsSwitchButton;

/// The digest panel itself (NEWS 3).
#[derive(Component)]
pub struct NewsPanel;

/// The link of one row's "Open" button; the click goes through `browser::follow_link` (M22-A8).
#[derive(Component)]
pub struct NewsOpen(pub String);

/// The panel's fixed Close button (NEWS 3).
#[derive(Component)]
pub struct NewsClose;

#[derive(Component)]
struct NewsTitle;

#[derive(Component)]
struct NewsRowText;

/// The slate review disclaimer (NEWS 3).
#[derive(Component)]
struct NewsPill;

/// One row's field chip, tinted with the field's area colour (NEWS 3).
#[derive(Component)]
struct NewsFieldChip(
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "tests find a field's chip by it; the chip is drawn from its fill"
        )
    )]
    Field,
);

/// One row's root, so its marked descendants stay together (NEWS 3).
#[derive(Component)]
struct NewsRowRoot;

/// One row's source credit, as the feed data words it (NEWS 3).
#[derive(Component)]
struct NewsRowCredit;

/// One row's ISO date (NEWS 3).
#[derive(Component)]
struct NewsRowDate;

/// One row's headline, exactly as published (NEWS 3, 8 #1).
#[derive(Component)]
struct NewsHeadline;

/// An arXiv row's first sentence; no other source's text is shown (NEWS 3).
#[derive(Component)]
struct NewsArxivSentence;

/// One footer credit of the active source set (NEWS 3).
#[derive(Component)]
struct NewsFooterCredit;

/// The "A quiet week in the fields" note (NEWS 5.4).
#[derive(Component)]
struct NewsQuiet;

/// The "From N days ago" line of an offline digest (NEWS 3).
#[derive(Component)]
struct NewsAge;

/// The panel's one-line privacy note (NEWS 6).
#[derive(Component)]
struct NewsPrivacy;

/// The panel's scrolling middle column: the age and quiet lines, the rows and the footer (NEWS 3).
#[derive(Component)]
#[require(ScrollPosition)]
struct NewsScroll;

/// The one theme and Home text the digest draws with, so its spawn helpers borrow no resource
/// pair a system is still using.
#[derive(Clone, Copy)]
struct PanelLook<'a> {
    theme: &'a UiTheme,
    text: &'a HomeText,
}

impl<'a> PanelLook<'a> {
    fn new(theme: &'a UiTheme, text: &'a HomeText) -> Self {
        Self { theme, text }
    }
}

/// How far down the title row stands: live Home play leaves the top row to the date line.
#[derive(Resource, Clone, Copy)]
struct NewsSlotTop(f32);

impl NewsSlotTop {
    fn of(mode: HomeMode) -> Self {
        match mode {
            HomeMode::RockCity => Self(PANEL_MARGIN_PX),
            HomeMode::Live | HomeMode::Preview => Self(BELOW_TOP_ROW_PX),
        }
    }
}

/// The news UI's queries and the commands that spawn or clear it.
#[derive(SystemParam)]
struct NewsUi<'w, 's> {
    commands: Commands<'w, 's>,
    theme: Res<'w, UiTheme>,
    text: Res<'w, HomeText>,
    slot_top: Res<'w, NewsSlotTop>,
    slots: Query<'w, 's, Entity, With<NewsSlot>>,
    panels: Query<'w, 's, Entity, With<NewsPanel>>,
    buttons: Query<'w, 's, &'static mut Node, With<NewsButton>>,
}

/// Mounts the digest on the tree wall. `feeds.ron` is read here, as `build_home` reads its data:
/// a broken file stops the game before a window opens (NEWS 4).
pub fn add_news(app: &mut App, flags: &Flags) {
    let cache_path = cache_file(app.world());
    add_news_with_cache(app, flags, cache_path);
}

#[cfg(not(test))]
fn cache_file(_world: &World) -> PathBuf {
    news::default_cache_path()
}

/// A test's own digest cache: the shared app harness names one in the test's scratch folder, so
/// no test reads the developer's cache (plan Step 1, NEWS 6).
#[cfg(test)]
#[derive(Resource)]
pub(crate) struct TestNewsCache(pub PathBuf);

/// An app test reads only the cache its harness named; with none it starts with no digest (the
/// empty path reads as a missing file).
#[cfg(test)]
fn cache_file(world: &World) -> PathBuf {
    world
        .get_resource::<TestNewsCache>()
        .map_or_else(PathBuf::new, |file| file.0.clone())
}

fn add_news_with_cache(app: &mut App, flags: &Flags, cache_path: PathBuf) {
    let config = af_news::builtin_config()
        .unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
    let cache = match af_news::cache::read(&cache_path) {
        Ok(cache) => cache,
        Err(error) => {
            info!(
                "Home news: cache unreadable {}: {error}",
                cache_path.display()
            );
            None
        }
    };
    app.insert_resource(NewsState {
        config,
        cache_path,
        cache,
        switch_on: true,
        source_set: SourceSet::World,
        seen: false,
        fetch_allowed: may_fetch(flags.agent_playtest, cfg!(test)),
        refresh_requested: false,
        digest: None,
        digest_key: None,
        cache_writes: 0,
    })
    .insert_resource(NewsSlotTop::of(HomeMode::of(flags)))
    .init_resource::<NewsFetch>()
    .init_resource::<FetchRequests>()
    .insert_resource(NewsPlaytest(flags.agent_playtest))
    .init_resource::<NewsEntry>()
    .add_systems(Startup, read_news_settings)
    .add_systems(OnEnter(AppState::Home), enter_home)
    .add_systems(
        Update,
        (poll_fetch, advance_fetch, sync_news)
            .chain()
            .run_if(in_state(AppState::Home)),
    )
    .add_systems(
        PostUpdate,
        hide_news_controls
            .before(UiSystems::Layout)
            .before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate),
    )
    .add_systems(
        PostUpdate,
        fit_news_panel
            .after(UiSystems::Propagate)
            .before(UiSystems::Content)
            .before(UiSystems::Layout),
    )
    .add_systems(Last, stop_fetch_on_exit);
}

/// Whether this build may reach the network: never under `--agent-playtest`, and never in a test
/// app, which stages its own cache instead (NEWS 6).
fn may_fetch(agent_playtest: bool, is_test: bool) -> bool {
    !agent_playtest && !is_test
}

/// Reads the two Settings values once, before any fetch is asked for, and logs the startup source
/// set the walks grep (NEWS 4, 6).
fn read_news_settings(
    settings: Res<Settings>,
    playtest: Res<NewsPlaytest>,
    mut state: ResMut<NewsState>,
) {
    let (switch_on, source_set) = read_settings(&settings);
    state.switch_on = switch_on;
    state.source_set = source_set;
    info!("Home news: source set {}", set_name(state.source_set));
    if playtest.0 {
        info!("Home news: no fetch under --agent-playtest");
    }
}

/// The digest's two Settings values: the web switch and the source set (NEWS 4, 6).
fn read_settings(settings: &Settings) -> (bool, SourceSet) {
    let switch_on = news::switch_on(settings.game_value(news::NEWS_SETTING));
    let set = news::source_set(settings.game_value(news::SOURCE_SETTING));
    (switch_on, set)
}

/// Applies the two Settings values to `state`, logging each one that changed (NEWS 4, 6).
fn apply_settings(settings: &Settings, state: &mut NewsState) -> SettingsChange {
    let (switch_on, set) = read_settings(settings);
    let switch = state.switch_on != switch_on;
    let set_changed = state.source_set != set;
    if switch {
        state.switch_on = switch_on;
        info!("Home news: switched {}", on_off(switch_on));
    }
    if set_changed {
        state.source_set = set;
        info!("Home news: source set {}", set_name(set));
    }
    SettingsChange {
        switch,
        source_set: set_changed,
    }
}

/// Which of the digest's two Settings values changed, so the sync system answers each once
/// (NEWS 4, 6).
struct SettingsChange {
    switch: bool,
    source_set: bool,
}

/// Fills the tree wall's title row and opens the panel on the first visit of the session (NEWS 3).
fn enter_home(
    settings: Res<Settings>,
    mut ui: NewsUi,
    mut state: ResMut<NewsState>,
    mut entry: ResMut<NewsEntry>,
) {
    apply_settings(&settings, &mut state);
    state.refresh_digest();
    if !entry.0 {
        entry.0 = true;
        state.refresh_requested = state.switch_on;
    }
    let look = PanelLook::new(&ui.theme, &ui.text);
    spawn_slot(&mut ui.commands, look, &state, *ui.slot_top);
    open_first_digest(&mut ui.commands, look, &mut state);
}

/// Opens the panel when this is the session's first workbench visit and there is a digest; the
/// panel opens once and the button reopens it afterwards (NEWS 3).
fn open_first_digest(commands: &mut Commands, look: PanelLook, state: &mut NewsState) {
    if state.seen || !state.switch_on {
        return;
    }
    if state.digest().is_none() {
        info!("Home news: no digest");
        return;
    }
    spawn_panel(commands, look, state);
    state.seen = true;
}

/// Starts the fetch the first Home visit and any news setting ask for, when the switch is on,
/// something is due and the app may fetch (NEWS 6).
fn advance_fetch(
    mut state: ResMut<NewsState>,
    mut fetch: ResMut<NewsFetch>,
    mut requests: ResMut<FetchRequests>,
) {
    if !state.refresh_requested {
        return;
    }
    if !state.switch_on {
        state.refresh_requested = false;
        return;
    }
    if fetch.in_flight() {
        return;
    }
    state.refresh_requested = false;
    let cache = state.cache.clone().unwrap_or_else(news::empty_cache);
    let due = news::due_feeds(&state.config, state.source_set, &cache, news::now_s());
    if due.is_empty() {
        return;
    }
    requests.ask();
    if !state.fetch_allowed {
        return;
    }
    info!("Home news: fetch started {} feeds", due.len());
    fetch.start(
        state.config.clone(),
        state.source_set,
        cache,
        &state.cache_path,
    );
}

/// Reads the finished run's result and puts it in the digest's cache (NEWS 6).
fn poll_fetch(mut state: ResMut<NewsState>, mut fetch: ResMut<NewsFetch>) {
    let Some(end) = fetch.take() else {
        return;
    };
    fetch.finish();
    match end {
        FetchEnd::Done(outcome) => {
            for (feed, error) in &outcome.failures {
                info!("Home news: fetch failed {feed}: {error}");
            }
            let read = outcome.read;
            let total = outcome.total;
            let items = outcome.cache.items.len();
            info!("Home news: fetched {read} of {total} feeds, {items} items");
            state.cache = Some(outcome.cache);
            state.cache_writes += 1;
            state.refresh_digest();
        }
        FetchEnd::Failed(error) => {
            info!(
                "Home news: cache not written {}: {error}",
                state.cache_path.display()
            );
        }
        FetchEnd::Lost => info!("Home news: fetch failed the thread: it stopped without a result"),
    }
}

/// Mirrors the two Settings values: a set change re-filters the digest at once and closes the
/// panel, and the switch going off stops the worker and hides the panel and the button (NEWS 4, 6).
fn sync_news(
    settings: Res<Settings>,
    mut state: ResMut<NewsState>,
    fetch: Res<NewsFetch>,
    mut ui: NewsUi,
) {
    let change = apply_settings(&settings, &mut state);
    state.refresh_digest();
    if change.source_set {
        fetch.stop();
        clear_panels(&mut ui.commands, &ui.panels);
        state.refresh_requested = state.switch_on;
    }
    if change.switch {
        if state.switch_on {
            state.refresh_requested = true;
        } else {
            fetch.stop();
            clear_panels(&mut ui.commands, &ui.panels);
        }
    }
    if change.switch || change.source_set {
        respawn_slot(&mut ui, &state);
    }
    let display = button_display(&state);
    for mut node in &mut ui.buttons {
        if node.display != display {
            node.display = display;
        }
    }
}

/// Redraws the tree wall's title row after a setting changed: its button's display and its
/// switch label follow the digest (NEWS 3, 6).
fn respawn_slot(ui: &mut NewsUi, state: &NewsState) {
    for slot in &ui.slots {
        ui.commands.entity(slot).despawn();
    }
    let look = PanelLook::new(&ui.theme, &ui.text);
    spawn_slot(&mut ui.commands, look, state, *ui.slot_top);
}

/// A quit stops the worker before its next request (NEWS 6).
fn stop_fetch_on_exit(mut exits: MessageReader<AppExit>, fetch: Res<NewsFetch>) {
    if exits.read().next().is_some() {
        fetch.stop();
    }
}

/// Wheel events bubble from Open to the digest. Keep them here even at a scroll limit.
fn scroll_news_panel(
    mut wheel: On<PointerScroll>,
    mut columns: Query<
        (&InheritedVisibility, &ComputedNode, &mut ScrollPosition),
        With<NewsScroll>,
    >,
) {
    wheel.propagate(false);
    let Ok((visible, computed, mut scroll)) = columns.get_mut(wheel.entity) else {
        return;
    };
    if !visible.get() {
        return;
    }
    let delta = match wheel.unit {
        MouseScrollUnit::Line => wheel.y * SCROLL_LINE_PX,
        MouseScrollUnit::Pixel => wheel.y,
    };
    let limit = scroll_limit(computed);
    scroll.y = (scroll.y.clamp(0.0, limit) - delta).clamp(0.0, limit);
}

/// How far the column may scroll: its content beyond its own height, never below zero (NEWS 3).
fn scroll_limit(computed: &ComputedNode) -> f32 {
    let hidden = computed.content_size().y - computed.size().y;
    (hidden * computed.inverse_scale_factor()).max(0.0)
}

fn clear_panels(commands: &mut Commands, panels: &Query<Entity, With<NewsPanel>>) {
    for panel in panels {
        commands.entity(panel).despawn();
    }
}

type NewsControls = Or<(With<NewsButton>, With<NewsSwitchButton>)>;

fn hide_news_controls(
    wall: Option<Res<TreeWallOpen>>,
    month: MonthInView,
    mut controls: Query<&mut Visibility, NewsControls>,
    mut slots: Query<&mut Node, With<NewsSlot>>,
) {
    let hidden = wall.is_some_and(|open| open.0) || month.is_in_view();
    for mut visibility in &mut controls {
        visibility.set_if_neq(if hidden {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
    }
    // Remove the slot's own picking surface as well as both buttons.
    for mut slot in &mut slots {
        let display = if hidden { Display::None } else { Display::Flex };
        if slot.display != display {
            slot.display = display;
        }
    }
}

/// The tree wall's title row: the "News from the fields" button and the mirrored switch (NEWS 3).
fn spawn_slot(commands: &mut Commands, look: PanelLook, state: &NewsState, top: NewsSlotTop) {
    let display = button_display(state);
    commands
        .spawn((
            NewsSlot,
            BelowTheHint(top.0),
            KeepLabelsOff,
            HomeScene,
            GlobalZIndex(NEWS_LAYER),
            widgets::panel_at(Node {
                position_type: PositionType::Absolute,
                left: Val::Percent(50.0),
                top: Val::Px(top.0),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: Val::Px(SLOT_GAP_PX),
                ..default()
            }),
            UiTransform::from_translation(Val2::percent(-50.0, 0.0)),
        ))
        .with_children(|slot| {
            slot.spawn(widgets::button(
                look.theme,
                look.text.line("news.button"),
                NewsButton,
            ))
            .observe(on_news_button)
            .entry::<Node>()
            .and_modify(move |mut node| node.display = display);
            slot.spawn(widgets::secondary_button(
                look.theme,
                news::switch_label(state.switch_on, look.text),
                NewsSwitchButton,
            ))
            .observe(on_news_switch);
        });
}

/// Spawns the whole panel from the digest the current set shows (NEWS 3).
fn spawn_panel(commands: &mut Commands, look: PanelLook, state: &NewsState) {
    let Some(shown) = state.digest() else {
        return;
    };
    let view = news::news_view(shown, state.source_set, &state.config, look.text);
    let root = commands
        .spawn((
            NewsPanel,
            HomeScene,
            ClosesOnEscape,
            NEWS_WINDOW,
            HeaderIsFull,
            GlobalZIndex(NEWS_LAYER + 1),
            widgets::dialog_at(panel_node()),
            UiTransform::from_translation(Val2::percent(-50.0, 0.0)),
        ))
        .observe(despawn_on_escape)
        .id();
    log_shown(shown);
    commands.entity(root).with_children(|panel| {
        spawn_header(panel, look.theme, &view);
        panel
            .spawn((NewsScroll, scroll_node(), Pickable::default()))
            .observe(scroll_news_panel)
            .with_children(|middle| {
                if let Some(quiet) = view.quiet {
                    middle
                        .spawn((NewsQuiet, styled_text(look.theme, quiet, TextStyle::Body)))
                        .insert(TextColor(UiTheme::ACCENT));
                }
                if let Some(age) = view.age {
                    middle.spawn((NewsAge, styled_text(look.theme, age, TextStyle::Body)));
                }
                for row in &view.rows {
                    spawn_row(middle, row, look.theme, &view.open);
                }
                // Size the window to the stories. The credits flow past this anchor into
                // the scrollable area without making a quiet digest as tall as a full one.
                let anchor = Node {
                    height: px(0),
                    min_height: px(0),
                    flex_direction: FlexDirection::Column,
                    ..default()
                };
                middle
                    .spawn((anchor, Pickable::IGNORE))
                    .with_children(|end| {
                        spawn_footer(end, look.theme, view.footer, view.privacy);
                    });
            });
    });
}

fn panel_node() -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: percent(50),
        bottom: px(PANEL_MARGIN_PX),
        width: px(PANEL_WIDTH_PX),
        flex_direction: FlexDirection::Column,
        // Share any shortage between both insets instead of clipping the scroll viewport.
        justify_content: JustifyContent::Center,
        padding: UiRect::all(px(DIALOG_INSET_PX)),
        overflow: Overflow::clip(),
        ..default()
    }
}

// A fixed min_height would win over the available height on a scaled, short screen.
fn fit_news_panel(
    windows: Query<&Window, With<PrimaryWindow>>,
    scale: Option<Res<UiScale>>,
    in_full: WindowsInFull,
    mut panels: Query<(Entity, &mut Node), With<NewsPanel>>,
    mut columns: Query<&mut Node, (With<NewsScroll>, Without<NewsPanel>)>,
) {
    let Ok(window) = windows.single() else { return };
    let scale = scale.map_or(1.0, |scale| scale.0);
    let width = window.width() / scale;
    let height = window.height() / scale;
    let previous_width = (width * 0.96).min(600.0);
    let fitted_width = (width - 2.0 * WINDOW_CONTROLS_PX).clamp(previous_width, PANEL_WIDTH_PX);
    let room = (height - 2.0 * PANEL_MARGIN_PX).max(0.0);
    let minimum = PANEL_MIN_HEIGHT_PX.min(room);
    let maximum = (height * PANEL_HEIGHT_FRACTION).clamp(minimum, room);
    let (inset, gap) = if room < PANEL_MIN_HEIGHT_PX {
        (SECTION_GAP_PX, TITLE_TEXT_GAP_PX)
    } else {
        (DIALOG_INSET_PX, SECTION_GAP_PX)
    };
    for (entity, mut panel) in &mut panels {
        // Folding resets height to Auto. Its header must also be free of both limits.
        let (min_height, max_height) = if in_full.shows_panel(entity) {
            (px(minimum), px(maximum))
        } else {
            (Val::Auto, Val::Auto)
        };
        let fitted = Node {
            width: px(fitted_width),
            min_height,
            max_height,
            padding: UiRect::all(px(inset)),
            ..panel.clone()
        };
        panel.set_if_neq(fitted);
    }
    // Put the header gap inside the clip so the first card can cast its shadow into it.
    for mut column in &mut columns {
        let fitted = Node {
            margin: UiRect::horizontal(px(-inset)),
            padding: UiRect {
                top: px(gap),
                ..UiRect::horizontal(px(inset))
            },
            ..column.clone()
        };
        column.set_if_neq(fitted);
    }
}

fn scroll_node() -> Node {
    Node {
        flex_grow: 1.0,
        min_height: px(FOCUSED_OPEN_PX),
        overflow: Overflow::scroll_y(),
        ..widgets::action_column()
    }
}

fn trailing_button_row() -> Node {
    Node {
        column_gap: px(ROW_ACTION_GAP_PX),
        ..widgets::action_row()
    }
}

fn text_column() -> Node {
    Node {
        flex_direction: FlexDirection::Column,
        flex_grow: 1.0,
        flex_basis: px(0),
        min_width: px(0),
        row_gap: px(TITLE_TEXT_GAP_PX),
        ..default()
    }
}

fn spawn_header(panel: &mut ChildSpawnerCommands, theme: &UiTheme, view: &news::NewsView) {
    panel
        .spawn((WindowHeader, trailing_button_row(), Pickable::default()))
        .with_children(|header| {
            header
                .spawn((
                    Node {
                        flex_direction: FlexDirection::Row,
                        flex_wrap: FlexWrap::Wrap,
                        align_items: AlignItems::Center,
                        column_gap: px(SECTION_GAP_PX),
                        ..text_column()
                    },
                    Pickable::IGNORE,
                ))
                .with_children(|left| {
                    left.spawn((
                        NewsTitle,
                        styled_text(theme, &view.title, TextStyle::WindowTitle),
                    ));
                    left.spawn((NewsPill, badge(theme, &view.pill, BadgeFill::Slate)));
                });
            header
                .spawn(widgets::secondary_button(theme, &view.close, NewsClose))
                .observe(on_news_close)
                .entry::<Node>()
                .and_modify(|mut node| node.align_self = AlignSelf::Start);
        });
}

fn spawn_row(parent: &mut ChildSpawnerCommands, row: &NewsRowView, theme: &UiTheme, open: &str) {
    parent
        .spawn((NewsRowRoot, widgets::card_at(trailing_button_row())))
        .with_children(|card| {
            card.spawn((NewsRowText, text_column(), Pickable::IGNORE))
                .with_children(|text| {
                    spawn_row_text(text, row, theme);
                });
            card.spawn(widgets::secondary_button(
                theme,
                open,
                NewsOpen(row.link.clone()),
            ))
            .observe(on_news_open);
        });
}

fn spawn_row_text(text: &mut ChildSpawnerCommands, row: &NewsRowView, theme: &UiTheme) {
    let credit = Node {
        flex_wrap: FlexWrap::Wrap,
        align_items: AlignItems::Center,
        column_gap: px(CREDIT_GAP_PX),
        row_gap: px(CREDIT_GAP_PX),
        margin: UiRect::bottom(px(CREDIT_GAP_PX - TITLE_TEXT_GAP_PX)),
        ..default()
    };
    text.spawn((credit, Pickable::IGNORE))
        .with_children(|line| {
            line.spawn((
                NewsFieldChip(row.field),
                badge(theme, &row.chip, BadgeFill::Tint(field_fill(row.field))),
            ));
            line.spawn((
                NewsRowCredit,
                styled_text(theme, &row.source, TextStyle::Body),
            ));
            line.spawn((
                NewsRowDate,
                styled_text(theme, &row.date, TextStyle::Figure),
            ))
            .insert(TextLayout::no_wrap());
        });
    text.spawn((
        NewsHeadline,
        styled_text(theme, &row.headline, TextStyle::CardTitle),
    ));
    if let Some(sentence) = &row.first_sentence {
        text.spawn((
            NewsArxivSentence,
            styled_text(theme, sentence, TextStyle::Body),
        ));
    }
}

fn spawn_footer(
    parent: &mut ChildSpawnerCommands,
    theme: &UiTheme,
    credits: Vec<String>,
    privacy: String,
) {
    let mut node = Node {
        flex_direction: FlexDirection::Column,
        flex_shrink: 0.0,
        padding: UiRect::all(px(CARD_INSET_PX)),
        row_gap: px(FOOTER_GAP_PX),
        ..default()
    };
    let well = Elevation::Flush.components(&mut node);
    parent
        .spawn((node, well, Pickable::IGNORE))
        .with_children(|footer| {
            for credit in credits {
                footer.spawn((
                    NewsFooterCredit,
                    styled_text(theme, credit, TextStyle::Note),
                ));
            }
            footer.spawn((NewsPrivacy, styled_text(theme, privacy, TextStyle::Note)));
        });
}

/// The field chip's fill, from the area colours of HARCH 3.25 (NEWS 3).
fn field_fill(field: Field) -> Color {
    match field {
        Field::ENG => UiTheme::PEOPLE,
        Field::MAT => UiTheme::SCIENCE,
        Field::PHY => UiTheme::HORIZON,
        Field::COM => UiTheme::SCIENCE,
        Field::BIO => UiTheme::PLANET,
        Field::PLA => UiTheme::HORIZON,
    }
}

/// The line the walks grep for one shown digest (HARCH 3.26): its rows, fields and age.
fn log_shown(shown: &Shown) {
    let fields: BTreeSet<Field> = shown.digest.rows.iter().map(|row| row.field).collect();
    let rows = shown.digest.rows.len();
    let field_count = fields.len();
    let age = shown.age_days;
    let quiet = if shown.digest.quiet { ", quiet" } else { "" };
    info!("Home news: shown {rows} rows ({field_count} fields), age {age} days{quiet}");
}

/// Reopens the panel, once the first visit's copy has been closed (NEWS 3), and brings one the
/// player put away back in full.
fn on_news_button(
    _activate: On<Activate>,
    mut ui: NewsUi,
    state: Res<NewsState>,
    wall: Option<Res<TreeWallOpen>>,
) {
    if wall.is_some_and(|open| open.0) {
        return;
    }
    ui.commands.trigger(OpenInFull(NEWS_WINDOW));
    if ui.panels.is_empty() {
        let look = PanelLook::new(&ui.theme, &ui.text);
        spawn_panel(&mut ui.commands, look, &state);
    }
}

/// The mirrored switch writes the real Settings value; the sync system applies and redraws it
/// (NEWS 6).
fn on_news_switch(
    _activate: On<Activate>,
    state: Res<NewsState>,
    mut values: MessageWriter<SetGameValue>,
    wall: Option<Res<TreeWallOpen>>,
) {
    if wall.is_some_and(|open| open.0) {
        return;
    }
    values.write(SetGameValue {
        key: news::NEWS_SETTING.to_owned(),
        value: on_off(!state.switch_on).to_owned(),
    });
}

fn on_news_close(
    activate: On<Activate>,
    parents: Query<&ChildOf>,
    panels: Query<(), With<NewsPanel>>,
    mut commands: Commands,
) {
    if let Some(panel) = nearest_marked(activate.entity, &parents, &panels) {
        commands.entity(panel).despawn();
    }
}

/// A click on a row's "Open" link: the shared browser click, and the failure under that row
/// (NEWS 3, M22-A8).
fn on_news_open(
    activate: On<Activate>,
    opens: Query<(&NewsOpen, &ChildOf)>,
    rows: Query<&Children, With<NewsRowRoot>>,
    columns: Query<(), With<NewsRowText>>,
    playtest: Res<NewsPlaytest>,
    theme: Res<UiTheme>,
    mut commands: Commands,
) {
    let Ok((open, parent)) = opens.get(activate.entity) else {
        return;
    };
    let Err(error) = browser::follow_link(&open.0, playtest.0) else {
        return;
    };
    if let Ok(children) = rows.get(parent.parent())
        && let Some(column) = children.iter().find(|&child| columns.contains(child))
    {
        commands
            .spawn((styled_text(&theme, error, TextStyle::Body), ChildOf(column)))
            .insert(TextColor(UiTheme::DANGER));
    }
}

/// The nearest ancestor of `entity`, itself included, that holds `M`.
fn nearest_marked<M: Component>(
    mut entity: Entity,
    parents: &Query<&ChildOf>,
    marked: &Query<(), With<M>>,
) -> Option<Entity> {
    loop {
        if marked.contains(entity) {
            return Some(entity);
        }
        entity = parents.get(entity).ok()?.parent();
    }
}

/// With no digest the button leaves the layout: a `Visibility::Hidden` one would keep its width as
/// an empty stretch of the title row's panel.
fn button_display(state: &NewsState) -> Display {
    if state.digest().is_some() {
        Display::Flex
    } else {
        Display::None
    }
}

/// The Settings screen's Escape writer skips while a news panel shows in full, so Esc only closes
/// the panel (HARCH 3.26, M22-A9). Esc does not close a panel the player put away, so Pause can open
/// over one, and its Settings row must still work.
pub(crate) fn no_news_panel(
    panels: Query<Entity, With<NewsPanel>>,
    in_full: WindowsInFull,
    windows: Option<Res<HomeWindows>>,
    mode: Option<Res<HomeMode>>,
) -> bool {
    !home_ui_shown(windows, mode) || !panels.iter().any(|panel| in_full.shows_panel(panel))
}

fn on_off(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

fn set_name(set: SourceSet) -> &'static str {
    match set {
        SourceSet::World => "world",
        SourceSet::Europe => "europe",
        SourceSet::Both => "both",
    }
}

#[cfg(test)]
mod tests {
    use crate::camera::wheel_tests::{camera_distance, wheel_over};
    use af_news::Source;
    use af_news::builtin_config;
    use af_news::cache::write;
    use af_news::date::iso_date;
    use af_news::parse::NewsItem;
    use bevy::input::ButtonState;
    use bevy::picking::hover::HoverMap;
    use bevy::text::FontSource;
    use gt_settings::SettingsOpen;

    use super::*;
    use crate::home::escape;
    use crate::home::library::{LibraryPanel, OpenLibrary};
    use crate::home::tests::add_headless_visibility;
    use crate::home::ui_toggle::fixtures::{Showing, put_away, showing};
    use crate::pause::MatchPhase;
    use crate::tests::{Scratch, base_app, key, launch_app_with, tap};
    use crate::ui_theme::fixtures::light_settings;
    use crate::ui_theme::{CARD_BODY_PX, UiFont, add_ui_theme, card_spec, surface};
    use crate::widgets::ui_fixtures::{
        add_ui_layout, header_of, load_theme_fonts, open_the_screen, rect_on_screen, window_named,
    };

    use super::news::fixtures::{
        ARXIV_FOOTER, EUROPE_FOOTERS, HACKER_NEWS_FOOTER, PHYSORG_FOOTER, WORLD_FIXTURE_IDS,
        staged_cache,
    };

    const NEWS_CACHE_FILE: &str = "news-cache.ron";
    const SETTINGS_FILE: &str = "settings.txt";
    const PILL: &str = "In the news. Not reviewed by the Aetherfall team.";

    fn test_name() -> String {
        std::thread::current()
            .name()
            .unwrap_or("news-panel")
            .to_owned()
    }

    fn panel_scratch(label: &str) -> Scratch {
        Scratch::new(&format!("news-panel-{}-{label}", test_name()))
    }

    fn flags_for(args: &[&str]) -> Flags {
        let argv: Vec<String> = std::iter::once(crate::GAME_ID.to_owned())
            .chain(args.iter().map(|arg| (*arg).to_owned()))
            .collect();
        crate::args::parse(&argv).expect("the test's flags")
    }

    /// The app tests' headless news app: `base_app` with the one UiTheme, the Home text and the
    /// digest, which reads `scratch`'s own cache file and stores its Settings in `scratch`.
    fn panel_app(scratch: &Scratch, settings: &str, args: &[&str]) -> App {
        panel_app_with(scratch, settings, args, |_| {})
    }

    fn panel_app_with(
        scratch: &Scratch,
        settings: &str,
        args: &[&str],
        prepare: impl FnOnce(&mut App),
    ) -> App {
        std::fs::write(scratch.0.join(SETTINGS_FILE), settings).expect("a staged settings file");
        let mut app = base_app(scratch, args);
        prepare(&mut app);
        add_ui_theme(&mut app);
        app.insert_state(AppState::Loading);
        app.insert_resource(HomeText::builtin().expect("the home text"));
        escape::add_escape(&mut app);
        add_news(&mut app, &flags_for(args));
        // Bevy runs the first state's OnEnter before PreStartup installs the theme, so the app
        // starts loading and enters Home on the next frame, as the game does.
        app.update();
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::Home);
        app.update();
        app
    }

    fn write_cache(scratch: &Scratch, cache: &Cache) {
        write(&scratch.0.join(NEWS_CACHE_FILE), cache).expect("the staged cache");
    }

    /// A cache of `ids` staged for `day` and written on `scratch`; the app under test reads it.
    fn stage_digest(scratch: &Scratch, ids: &[&str], day: u32) -> Cache {
        let config = builtin_config().expect("the news feeds");
        let cache = staged_cache(ids, day, &config);
        write_cache(scratch, &cache);
        cache
    }

    /// The app on a digest staged from `ids` for today, with `settings` as its settings file.
    fn staged_panel(
        label: &str,
        settings: &str,
        ids: &[&str],
        args: &[&str],
    ) -> (App, Scratch, Cache) {
        let scratch = panel_scratch(label);
        let cache = stage_digest(&scratch, ids, day_of(news::now_s()));
        let app = panel_app(&scratch, settings, args);
        (app, scratch, cache)
    }

    /// The app on a digest staged from `ids` for `set`, with the panel opened on the first visit.
    fn open_fixture_panel(label: &str, set: SourceSet, ids: &[&str]) -> (App, Scratch, Cache) {
        open_fixture_panel_with(label, set, ids, &[])
    }

    fn open_fixture_panel_with(
        label: &str,
        set: SourceSet,
        ids: &[&str],
        args: &[&str],
    ) -> (App, Scratch, Cache) {
        let settings = format!("game.source_set = {}\n", set_name(set));
        staged_panel(label, &settings, ids, args)
    }

    fn count<T: Component>(app: &mut App) -> usize {
        let world = app.world_mut();
        world.query::<&T>().iter(world).count()
    }

    fn has_news_panel(app: &mut App) -> bool {
        count::<NewsPanel>(app) > 0
    }

    fn open_button_count(app: &mut App) -> usize {
        count::<NewsOpen>(app)
    }

    fn has_text(app: &mut App, line: &str) -> bool {
        let world = app.world_mut();
        let mut texts = world.query::<&Text>();
        texts.iter(world).any(|text| text.0 == line)
    }

    fn text_entity(app: &mut App, line: &str) -> Entity {
        let world = app.world_mut();
        let mut texts = world.query::<(Entity, &Text)>();
        texts
            .iter(world)
            .find_map(|(entity, text)| (text.0 == line).then_some(entity))
            .unwrap_or_else(|| panic!("the screen shows no {line:?}"))
    }

    fn panel_root(app: &mut App) -> Entity {
        single_marked::<NewsPanel>(app)
    }

    fn single_marked<M: Component>(app: &mut App) -> Entity {
        let world = app.world_mut();
        let mut query = world.query_filtered::<Entity, With<M>>();
        let found: Vec<Entity> = query.iter(world).collect();
        match found.as_slice() {
            [one] => *one,
            _ => panic!("expected one marked entity, found {}", found.len()),
        }
    }

    fn display_of<M: Component>(app: &mut App) -> Display {
        let entity = single_marked::<M>(app);
        app.world().get::<Node>(entity).expect("a UI node").display
    }

    /// The title row's children that take up space in its panel, in document order.
    fn laid_out_in_slot(app: &mut App) -> Vec<Entity> {
        let slot = single_marked::<NewsSlot>(app);
        let world = app.world();
        let children = world.get::<Children>(slot).expect("the title row's nodes");
        children
            .iter()
            .filter(|&child| world.get::<Node>(child).expect("a UI node").display != Display::None)
            .collect()
    }

    fn descendants(world: &World, root: Entity) -> Vec<Entity> {
        let mut all = Vec::new();
        collect_descendants(world, root, &mut all);
        all
    }

    fn collect_descendants(world: &World, entity: Entity, all: &mut Vec<Entity>) {
        all.push(entity);
        if let Some(children) = world.get::<Children>(entity) {
            for child in children.iter() {
                collect_descendants(world, child, all);
            }
        }
    }

    /// The text of every descendant of `root` that holds `M`, in document order.
    fn texts_marked<M: Component>(world: &World, root: Entity) -> Vec<String> {
        descendants(world, root)
            .into_iter()
            .filter(|&entity| world.get::<M>(entity).is_some())
            .filter_map(|entity| world.get::<Text>(entity).map(|text| text.0.clone()))
            .collect()
    }

    fn font_handle(world: &World, entity: Entity) -> Handle<Font> {
        let font = world.get::<TextFont>(entity).expect("a text node's font");
        let FontSource::Handle(handle) = &font.font else {
            panic!("the theme's bundled font");
        };
        handle.clone()
    }

    fn theme_font(app: &App, role: UiFont) -> Handle<Font> {
        let theme = app.world().resource::<UiTheme>();
        let font = theme.font(role, CARD_BODY_PX);
        let FontSource::Handle(handle) = font.font else {
            panic!("the theme's bundled font");
        };
        handle
    }

    fn row_root(world: &World, mut entity: Entity) -> Option<Entity> {
        loop {
            if world.get::<NewsRowRoot>(entity).is_some() {
                return Some(entity);
            }
            entity = world.get::<ChildOf>(entity)?.parent();
        }
    }

    fn item_for<'a>(cache: &'a Cache, link: &str) -> &'a NewsItem {
        cache
            .items
            .iter()
            .find(|item| item.link == link)
            .unwrap_or_else(|| panic!("{link} is in the staged cache"))
    }

    fn open_links(app: &mut App) -> Vec<String> {
        let world = app.world_mut();
        let mut opens = world.query::<&NewsOpen>();
        opens.iter(world).map(|open| open.0.clone()).collect()
    }

    fn open_entity(app: &mut App, link: &str) -> Entity {
        let world = app.world_mut();
        let mut opens = world.query::<(Entity, &NewsOpen)>();
        opens
            .iter(world)
            .find_map(|(entity, open)| (open.0 == link).then_some(entity))
            .unwrap_or_else(|| panic!("no Open button for {link}"))
    }

    fn shown_sources(app: &mut App, cache: &Cache) -> Vec<Source> {
        let mut sources: Vec<Source> = open_links(app)
            .iter()
            .map(|link| item_for(cache, link).source)
            .collect();
        sources.sort();
        sources.dedup();
        sources
    }

    fn shown_fields(app: &mut App, cache: &Cache) -> Vec<Field> {
        let mut fields: Vec<Field> = open_links(app)
            .iter()
            .map(|link| item_for(cache, link).field)
            .collect();
        fields.sort();
        fields.dedup();
        fields
    }

    fn footer_credit_nodes(app: &mut App) -> Vec<String> {
        let root = panel_root(app);
        let world = app.world();
        texts_marked::<NewsFooterCredit>(world, root)
    }

    fn assert_footer_contains(app: &mut App, line: &str) {
        let credits = footer_credit_nodes(app);
        assert!(credits.iter().any(|credit| credit == line), "{credits:?}");
    }

    fn european_footer_credits() -> Vec<String> {
        let mut credits = vec![ARXIV_FOOTER.to_owned()];
        credits.extend(EUROPE_FOOTERS.map(str::to_string));
        credits
    }

    /// Both's footer in feed-file order: Phys.org, arXiv, Hacker News (always credited while
    /// active), then the six European sources.
    fn both_footer_credits_without_nasa() -> Vec<String> {
        let world = [PHYSORG_FOOTER, ARXIV_FOOTER, HACKER_NEWS_FOOTER];
        let mut credits = Vec::from(world.map(str::to_string));
        credits.extend(EUROPE_FOOTERS.map(str::to_string));
        credits
    }

    fn activate(app: &mut App, entity: Entity) {
        app.world_mut().trigger(Activate { entity });
        app.update();
    }

    fn click_news_button(app: &mut App) {
        let button = single_marked::<NewsButton>(app);
        activate(app, button);
    }

    fn click_news_switch(app: &mut App) {
        let switch = single_marked::<NewsSwitchButton>(app);
        activate(app, switch);
    }

    fn save_source_choice(app: &mut App, value: &str) {
        app.world_mut().write_message(SetGameValue {
            key: news::SOURCE_SETTING.to_owned(),
            value: value.to_owned(),
        });
        app.update();
    }

    fn go_to(app: &mut App, state: AppState) {
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(state);
        app.update();
    }

    fn fetch_receiver_exists(app: &App) -> bool {
        app.world().resource::<NewsFetch>().in_flight()
    }

    fn fetch_requests(app: &App) -> usize {
        app.world().resource::<FetchRequests>().0
    }

    fn fetch_stopped(app: &App) -> bool {
        app.world().resource::<NewsFetch>().stopped()
    }

    fn phase(app: &App) -> MatchPhase {
        *app.world().resource::<State<MatchPhase>>().get()
    }

    fn settings_open(app: &App) -> bool {
        app.world().get_resource::<SettingsOpen>().is_some()
    }

    fn pause_menu_open(app: &App) -> bool {
        phase(app) != MatchPhase::Running
    }

    /// Clicks the "Open" button of the digest's first Phys.org row.
    fn open_first_physorg_row(app: &mut App) {
        let link = open_links(app)
            .into_iter()
            .find(|link| link.starts_with("https://phys.org/"))
            .expect("a Phys.org row");
        let open = open_entity(app, &link);
        activate(app, open);
    }

    fn scroll_of(app: &App, column: Entity) -> f32 {
        app.world()
            .get::<ScrollPosition>(column)
            .expect("the column's scroll position")
            .y
    }

    fn assert_pill_node(app: &mut App, line: &str, fill: Color, ink: Color, role: UiFont) {
        let pill = text_entity(app, line);
        let expected_font = theme_font(app, role);
        let world = app.world();
        let node = world
            .get::<ChildOf>(pill)
            .expect("the pill's node")
            .parent();
        assert_eq!(
            world
                .get::<BackgroundColor>(node)
                .expect("the pill's fill")
                .0,
            fill
        );
        assert_eq!(world.get::<TextColor>(pill).expect("the pill's ink").0, ink);
        assert_eq!(font_handle(world, pill), expected_font);
    }

    fn assert_chip_nodes(
        app: &mut App,
        field: Field,
        name: &str,
        fill: Color,
        ink: Color,
        role: UiFont,
    ) {
        let expected_font = theme_font(app, role);
        let world = app.world_mut();
        let mut chips = world.query::<(Entity, &NewsFieldChip)>();
        let chip = chips
            .iter(world)
            .find_map(|(entity, chip)| (chip.0 == field).then_some(entity))
            .unwrap_or_else(|| panic!("no chip for {field:?}"));
        let world = app.world();
        assert_eq!(
            world
                .get::<BackgroundColor>(chip)
                .expect("the chip's fill")
                .0,
            fill
        );
        let label = descendants(world, chip)
            .into_iter()
            .find(|&entity| world.get::<Text>(entity).is_some())
            .expect("the chip's label");
        assert_eq!(world.get::<Text>(label).unwrap().0, name);
        assert_eq!(world.get::<TextColor>(label).unwrap().0, ink);
        assert_eq!(font_handle(world, label), expected_font);
    }

    fn assert_row_dates_and_fonts(app: &mut App, cache: &Cache, role: UiFont) {
        let expected_font = theme_font(app, role);
        let world = app.world_mut();
        let mut opens = world.query::<(Entity, &NewsOpen)>();
        let rows: Vec<(Entity, String)> = opens
            .iter(world)
            .map(|(entity, open)| (entity, open.0.clone()))
            .collect();
        let world = app.world();
        assert!(!rows.is_empty(), "a row with an Open button");
        for (open, link) in rows {
            let item = item_for(cache, &link);
            let root = row_root(world, open).expect("the row's root");
            let date = descendants(world, root)
                .into_iter()
                .find(|&entity| world.get::<NewsRowDate>(entity).is_some())
                .expect("the row's date");
            assert_eq!(
                world.get::<Text>(date).unwrap().0,
                iso_date(item.day),
                "{link}"
            );
            assert_eq!(font_handle(world, date), expected_font, "{link}");
        }
    }

    fn assert_physorg_credit_on_each_physorg_row(app: &mut App) {
        let credit = builtin_config().expect("the news feeds").credits[&Source::PhysOrg]
            .row
            .clone();
        let world = app.world_mut();
        let mut opens = world.query::<(Entity, &NewsOpen)>();
        let rows: Vec<(Entity, String)> = opens
            .iter(world)
            .map(|(entity, open)| (entity, open.0.clone()))
            .collect();
        let world = app.world();
        let mut physorg_rows = 0;
        for (open, link) in rows {
            if !link.starts_with("https://phys.org/") {
                continue;
            }
            physorg_rows += 1;
            let root = row_root(world, open).expect("the row's root");
            assert_eq!(
                texts_marked::<NewsRowCredit>(world, root),
                std::slice::from_ref(&credit)
            );
        }
        assert!(physorg_rows > 0, "the World digest has a Phys.org row");
    }

    fn assert_headline_node(app: &mut App, line: &str, role: UiFont) {
        let headline = text_entity(app, line);
        let expected_font = theme_font(app, role);
        let world = app.world();
        assert!(
            world.get::<NewsHeadline>(headline).is_some(),
            "{line} is a row's headline"
        );
        assert_eq!(font_handle(world, headline), expected_font);
    }

    fn assert_arxiv_sentence_is_visible(app: &mut App) {
        let root = panel_root(app);
        let world = app.world();
        let sentences = texts_marked::<NewsArxivSentence>(world, root);
        let expected = "We show that a ring of twelve trapped ions can hold a quantum state for a \
                        long time.";
        assert!(
            sentences.iter().any(|sentence| sentence == expected),
            "{sentences:?}"
        );
    }

    fn assert_eu_credit_nodes(feed: &str, credit: &str) {
        let (mut app, _scratch, cache) =
            open_fixture_panel(feed, SourceSet::Europe, &[feed, "arxiv-quant-ph"]);
        let link = cache
            .items
            .iter()
            .find(|item| item.feed == feed)
            .expect("an item of the staged feed")
            .link
            .clone();
        let open = open_entity(&mut app, &link);
        let world = app.world();
        let root = row_root(world, open).expect("the row's root");
        assert_eq!(
            texts_marked::<NewsRowCredit>(world, root),
            [credit.to_owned()]
        );
        assert!(
            footer_credit_nodes(&mut app)
                .iter()
                .any(|line| line == credit),
            "the footer credits {credit}"
        );
    }

    fn resize_screen(app: &mut App, screen: Entity, size: UVec2) {
        use bevy::window::WindowResized;

        app.world_mut()
            .get_mut::<Window>(screen)
            .unwrap()
            .resolution
            .set_physical_resolution(size.x, size.y);
        app.world_mut().write_message(WindowResized {
            window: screen,
            width: size.x as f32,
            height: size.y as f32,
        });
    }

    fn layout_digest(set: SourceSet, ids: &[&str], size: UVec2, scale: f32) -> (App, Scratch) {
        let scratch = panel_scratch(set_name(set));
        stage_digest(&scratch, ids, day_of(news::now_s()));
        let settings = format!("game.source_set = {}\n", set_name(set));
        let mut app = panel_app_with(&scratch, &settings, &[], add_ui_layout);
        let screen = open_the_screen(&mut app);
        // Let gt_settings apply the saved window size before resizing for this case.
        app.update();
        resize_screen(&mut app, screen, size);
        app.insert_resource(UiScale(scale));
        load_theme_fonts(&mut app);
        app.update();
        app.update();
        let window = app.world().get::<Window>(screen).unwrap();
        assert_eq!(window.physical_size(), size);
        (app, scratch)
    }

    #[test]
    fn news_insets() {
        use crate::widgets::ui_fixtures::{WINDOW_VIEWS, WindowInsets};
        for (size, scale) in WINDOW_VIEWS {
            let (mut app, _scratch) =
                layout_digest(SourceSet::World, &WORLD_FIXTURE_IDS, size, scale);
            let panel = single_marked::<NewsPanel>(&mut app);
            let close = single_marked::<NewsClose>(&mut app);
            let scroll = single_marked::<NewsScroll>(&mut app);
            WindowInsets::header(&app, "News", panel, close).check(&mut app, &[scroll]);
        }
    }

    fn marked_rect<M: Component>(app: &mut App) -> Rect {
        let entity = single_marked::<M>(app);
        rect_on_screen(app, entity)
    }

    fn assert_inside(inner: Rect, outer: Rect) {
        assert!(
            outer.contains(inner.min) && outer.contains(inner.max),
            "{inner:?} outside {outer:?}"
        );
    }

    fn assert_header(app: &mut App, panel: Rect) {
        let header = marked_rect::<WindowHeader>(app);
        let title = marked_rect::<NewsTitle>(app);
        let badge = marked_rect::<NewsPill>(app);
        let close = marked_rect::<NewsClose>(app);
        assert_inside(header, panel);
        let review = text_entity(app, PILL);
        assert_inside(rect_on_screen(app, review), badge);
        for part in [title, badge, close] {
            assert_inside(part, header);
        }
        if panel.width() == 720.0 {
            assert_eq!(title.height(), 30.0);
            assert_eq!(rect_on_screen(app, review).height(), 15.0);
            assert_eq!(badge.height(), 25.0);
            assert!(header.height() <= 60.0, "{header:?}");
            assert_eq!(badge.min.x - title.max.x, 12.0);
            assert!((title.center().y - badge.center().y).abs() <= 0.5);
        } else {
            let expected = if panel.width() == 624.0 { 61.0 } else { 105.0 };
            assert!(header.height() <= expected + 2.0, "{header:?}");
            assert!(title.max.y + 6.0 <= badge.min.y);
        }
        assert!(title.max.x.max(badge.max.x) + 16.0 <= close.min.x);
    }

    fn assert_card_layout(app: &App, card: Entity, column: Rect) -> Rect {
        let world = app.world();
        let bounds = rect_on_screen(app, card);
        assert!(bounds.min.x >= column.min.x && bounds.max.x <= column.max.x);
        let children = descendants(world, card);
        let button = children
            .iter()
            .copied()
            .find(|&e| world.get::<NewsOpen>(e).is_some())
            .unwrap();
        let open = rect_on_screen(app, button);
        assert_inside(open, bounds);
        let button_parts = descendants(world, button);
        for child in children {
            if world.get::<Text>(child).is_some() && !button_parts.contains(&child) {
                let text = rect_on_screen(app, child);
                assert_inside(text, bounds);
                assert!(text.max.x + 12.0 <= open.min.x, "{text:?} beside {open:?}");
            }
        }
        open
    }

    fn assert_first_card_at_rest(app: &App, card: Entity, column: Rect, open: Rect) {
        assert_inside(rect_on_screen(app, card), column);
        assert_inside(open, column);
        let world = app.world();
        let children = descendants(world, card);
        let part = |matches: fn(EntityRef) -> bool| {
            let entity = children
                .iter()
                .copied()
                .find(|&e| matches(world.entity(e)))
                .unwrap();
            rect_on_screen(app, entity)
        };
        let badge = part(|e| e.contains::<NewsFieldChip>());
        let credit = part(|e| e.contains::<NewsRowCredit>());
        let date = part(|e| e.contains::<NewsRowDate>());
        assert_eq!(badge.height(), 25.0);
        assert_eq!(credit.height(), 19.0);
        assert_eq!(date.height(), 16.0);
        assert!(badge.max.x <= credit.min.x && credit.max.x <= date.min.x);
        for text in [credit, date] {
            assert!((text.center().y - badge.center().y).abs() <= 0.5);
        }
    }

    fn assert_cards(app: &mut App, column: Rect, header_gap: f32, screen: UVec2) {
        let root = panel_root(app);
        let header = marked_rect::<WindowHeader>(app);
        assert_eq!(column.min.y, header.max.y);
        let cards: Vec<_> = descendants(app.world(), root)
            .into_iter()
            .filter(|&e| app.world().get::<NewsRowRoot>(e).is_some())
            .collect();
        assert_eq!(cards.len(), 8);
        let mut previous = None;
        for card in cards {
            let bounds = rect_on_screen(app, card);
            assert_eq!(bounds.min.x, header.min.x);
            assert_eq!(bounds.max.x, header.max.x);
            let open = assert_card_layout(app, card, column);
            if let Some((bottom, right, width)) = previous {
                assert_eq!(bounds.min.y - bottom, 12.0);
                assert_eq!((open.max.x, open.width()), (right, width));
            } else {
                assert_eq!(bounds.min.y - column.min.y, header_gap);
                if screen == UVec2::new(1280, 720) {
                    assert_first_card_at_rest(app, card, column, open);
                }
            }
            previous = Some((bounds.max.y, open.max.x, open.width()));
        }
    }

    fn assert_open_rings_reachable(app: &mut App, column: Entity) {
        let viewport = rect_on_screen(app, column);
        let limit = scroll_limit(app.world().get::<ComputedNode>(column).unwrap());
        let buttons: Vec<_> = descendants(app.world(), column)
            .into_iter()
            .filter(|&e| app.world().get::<NewsOpen>(e).is_some())
            .collect();
        assert_eq!(buttons.len(), 8);
        for button in buttons {
            let offset = rect_on_screen(app, button).center().y - viewport.center().y;
            let target = (scroll_of(app, column) + offset).clamp(0.0, limit);
            app.world_mut().get_mut::<ScrollPosition>(column).unwrap().y = target;
            app.update();
            let ring = rect_on_screen(app, button).inflate(5.0);
            assert!(ring.height() >= 54.0);
            assert_inside(ring, viewport);
        }
    }

    fn scroll_to_footer(app: &mut App, column: Entity) {
        let limit = scroll_limit(app.world().get::<ComputedNode>(column).unwrap());
        assert!(limit > 0.0);
        app.world_mut().get_mut::<ScrollPosition>(column).unwrap().y = limit;
        app.update();
        let privacy = marked_rect::<NewsPrivacy>(app);
        let viewport = rect_on_screen(app, column);
        // At double scale a multi-line note can exceed the viewport.
        assert!(privacy.max.y <= viewport.max.y && privacy.max.y - 18.0 >= viewport.min.y);
        assert!(privacy.min.x >= viewport.min.x && privacy.max.x <= viewport.max.x);
    }

    #[test]
    fn one_quiet_story_fits_below_the_cap_and_scrolls_to_the_privacy_note() {
        let scratch = panel_scratch("one-story");
        let mut cache = stage_digest(&scratch, &["hackernews"], day_of(news::now_s()));
        cache.items.truncate(1);
        write_cache(&scratch, &cache);
        let mut app = panel_app_with(&scratch, "", &[], add_ui_layout);
        open_the_screen(&mut app);
        load_theme_fonts(&mut app);
        app.update();
        assert_eq!(count::<NewsRowRoot>(&mut app), 1);
        let panel = marked_rect::<NewsPanel>(&mut app);
        assert!((240.0..288.0).contains(&panel.height()), "{panel:?}");
        let column = single_marked::<NewsScroll>(&mut app);
        let viewport = rect_on_screen(&app, column);
        assert_inside(marked_rect::<NewsQuiet>(&mut app), viewport);
        assert_inside(marked_rect::<NewsRowRoot>(&mut app), viewport);
        scroll_to_footer(&mut app, column);
    }

    #[test]
    fn news_fits_on_the_first_frame_of_open_resize_and_restore() {
        use crate::home::ui_toggle::{add_ui_toggle, fixtures::press_the_chip_of};

        let scratch = panel_scratch("fit-news");
        stage_digest(&scratch, &WORLD_FIXTURE_IDS, day_of(news::now_s()));
        let mut app = panel_app_with(&scratch, "", &[], |app| {
            add_ui_layout(app);
            add_ui_toggle(app);
        });
        let screen = open_the_screen(&mut app);
        load_theme_fonts(&mut app);
        app.update();
        let close = single_marked::<NewsClose>(&mut app);
        activate(&mut app, close);
        click_news_button(&mut app);
        let panel = panel_root(&mut app);
        assert_eq!(rect_on_screen(&app, panel).size(), Vec2::new(720.0, 288.0));
        let node = app.world().get::<Node>(panel).unwrap();
        assert_eq!(node.height, Val::Auto);
        assert_eq!((node.min_height, node.max_height), (px(240), px(288)));
        put_away(&mut app, "news", Showing::Minimized);
        assert_eq!(rect_on_screen(&app, panel).height(), 94.0);
        click_news_button(&mut app);
        assert_eq!(rect_on_screen(&app, panel).height(), 288.0);
        resize_screen(&mut app, screen, UVec2::new(800, 600));
        app.update();
        let full = rect_on_screen(&app, panel).size();
        assert_eq!(full, Vec2::new(704.0, 240.0));
        let header = header_of(&mut app, panel);
        let frame = 2.0 * (DIALOG_INSET_PX + crate::ui_theme::SURFACE_BORDER_PX);
        let folded = Vec2::new(full.x, rect_on_screen(&app, header).height() + frame);
        put_away(&mut app, "news", Showing::Minimized);
        assert_eq!(rect_on_screen(&app, panel).size(), folded);
        let node = app.world().get::<Node>(panel).unwrap();
        assert_eq!((node.min_height, node.max_height), (Val::Auto, Val::Auto));
        for visibility in [Visibility::Hidden, Visibility::Inherited] {
            tap(&mut app, KeyCode::F1);
            assert_eq!(*app.world().get::<Visibility>(panel).unwrap(), visibility);
            assert_eq!(rect_on_screen(&app, panel).size(), folded);
        }
        put_away(&mut app, "news", Showing::Hidden);
        assert_eq!(
            *app.world().get::<Visibility>(panel).unwrap(),
            Visibility::Hidden
        );
        press_the_chip_of(&mut app, "news");
        assert_eq!(rect_on_screen(&app, panel).size(), full);
    }

    #[test]
    fn news_layout_keeps_the_header_fixed_and_cards_in_the_column() {
        for (size, scale, width, height, header_gap) in [
            (UVec2::new(1280, 720), 1.0, 720.0, 288.0, 12.0),
            (UVec2::new(720, 400), 1.0, 624.0, 240.0, 12.0),
            (UVec2::new(720, 400), 2.0, 345.6, 168.0, 6.0),
        ] {
            for (set, ids) in [
                (SourceSet::World, WORLD_FIXTURE_IDS),
                (SourceSet::Europe, news::fixtures::EUROPE_FIXTURE_IDS),
            ] {
                let (mut app, _scratch) = layout_digest(set, &ids, size, scale);
                let panel = marked_rect::<NewsPanel>(&mut app);
                let screen = size.as_vec2() / scale;
                assert!(panel.min.y >= 16.0 && panel.max.y <= screen.y - 16.0);
                assert_eq!(panel.height(), height);
                assert!((panel.width() - width).abs() <= 0.5);
                assert_header(&mut app, panel);
                let column = single_marked::<NewsScroll>(&mut app);
                let viewport = rect_on_screen(&app, column);
                assert!(viewport.height() >= 54.0);
                assert_inside(viewport, panel);
                assert_cards(&mut app, viewport, header_gap, size);
                assert_open_rings_reachable(&mut app, column);
                scroll_to_footer(&mut app, column);
                assert_header(&mut app, panel);
            }
        }
    }

    #[test]
    fn full_world_digest_leaves_both_bench_halls_above_the_panel() {
        let (mut app, _scratch) = layout_digest(
            SourceSet::World,
            &WORLD_FIXTURE_IDS,
            UVec2::new(1280, 720),
            1.0,
        );
        let panel = marked_rect::<NewsPanel>(&mut app);
        assert_eq!(panel, Rect::new(280.0, 416.0, 1000.0, 704.0));
        for hall in [Vec2::new(583.0, 392.0), Vec2::new(783.0, 392.0)] {
            assert!(!panel.contains(hall));
        }
    }

    #[test]
    fn unbroken_headline_wraps_beside_open_in_a_narrow_card() {
        let (mut app, _scratch) = layout_digest(
            SourceSet::World,
            &WORLD_FIXTURE_IDS,
            UVec2::new(720, 400),
            2.0,
        );
        let column = marked_rect::<NewsScroll>(&mut app);
        let world = app.world_mut();
        let headline = world
            .query_filtered::<Entity, With<NewsHeadline>>()
            .iter(world)
            .next()
            .unwrap();
        let card = row_root(world, headline).unwrap();
        world.get_mut::<Text>(headline).unwrap().0 = "W".repeat(200);
        app.update();
        assert!(rect_on_screen(&app, headline).height() > 200.0);
        assert_card_layout(&app, card, column);
    }

    #[test]
    fn walk_home_news_and_europe_hit_the_fixed_controls_and_physorg() {
        let europe = [
            "physorg-materials",
            "arxiv-quant-ph",
            "eso-press",
            "horizon",
            "cordis",
            "jrc",
        ];
        for (set, ids) in [
            (SourceSet::World, WORLD_FIXTURE_IDS.as_slice()),
            (SourceSet::Europe, europe.as_slice()),
            (SourceSet::Both, europe.as_slice()),
        ] {
            let (mut app, _scratch) = layout_digest(set, ids, UVec2::new(1280, 720), 1.0);
            let column = single_marked::<NewsScroll>(&mut app);
            assert!(
                scroll_limit(app.world().get::<ComputedNode>(column).unwrap())
                    < 20.0 * 2.0 * SCROLL_LINE_PX
            );
            assert!(marked_rect::<NewsClose>(&mut app).contains(Vec2::new(934.0, 463.0)));
            assert!(rect_on_screen(&app, column).contains(Vec2::new(640.0, 590.0)));
            if set == SourceSet::World {
                let open = open_entity(&mut app, "https://phys.org/news/2026-12-fixture-18.html");
                app.world_mut().get_mut::<ScrollPosition>(column).unwrap().y =
                    2.0 * 2.0 * SCROLL_LINE_PX;
                app.update();
                let target = rect_on_screen(&app, open);
                assert_inside(target, rect_on_screen(&app, column));
                assert!(target.contains(Vec2::new(918.0, 606.0)), "{target:?}");
            }
            scroll_to_footer(&mut app, column);
        }
    }

    #[test]
    fn cards_have_their_resting_surface() {
        let (mut app, _scratch, _) =
            open_fixture_panel("surfaces", SourceSet::World, &WORLD_FIXTURE_IDS);
        let mut node = Node::default();
        let expected = surface(&card_spec(false, false), &mut node);
        let world = app.world_mut();
        let mut cards = world.query_filtered::<Entity, With<NewsRowRoot>>();
        assert_eq!(cards.iter(world).count(), 8);
        for card in cards.iter(world) {
            let face = world.entity(card);
            let actual = face.get::<Node>().unwrap();
            assert_eq!(actual.border, node.border);
            assert_eq!(actual.border_radius, node.border_radius);
            assert_eq!(face.get::<BoxShadow>(), Some(&expected.shadow));
            assert_eq!(face.get::<BorderGradient>(), Some(&expected.border));
            assert_eq!(face.get::<BackgroundGradient>(), Some(&expected.fill));
        }
    }

    #[test]
    fn the_panel_opens_once_on_the_first_tree_wall_visit() {
        let (mut app, _scratch, _cache) =
            open_fixture_panel("once", SourceSet::World, &WORLD_FIXTURE_IDS);
        assert_eq!(count::<NewsPanel>(&mut app), 1);
        assert_eq!(open_button_count(&mut app), 8);
        tap(&mut app, KeyCode::Escape);
        assert!(!has_news_panel(&mut app));
        go_to(&mut app, AppState::Loading);
        go_to(&mut app, AppState::Home);
        assert!(!has_news_panel(&mut app), "the panel opens once a session");
    }

    #[test]
    fn the_panel_moves_by_its_title_row() {
        let (mut app, _scratch, _cache) =
            open_fixture_panel("header", SourceSet::World, &WORLD_FIXTURE_IDS);
        let panel = panel_root(&mut app);
        assert_eq!(window_named(&mut app, "news"), panel);
        let close = single_marked::<NewsClose>(&mut app);
        let header = header_of(&mut app, panel);
        assert_eq!(app.world().get::<ChildOf>(close).unwrap().parent(), header);
    }

    #[test]
    fn the_panel_spawns_the_themed_pill_chips_dates_and_headlines() {
        let (mut app, _scratch, cache) =
            open_fixture_panel("themed", SourceSet::World, &WORLD_FIXTURE_IDS);
        assert_eq!(open_button_count(&mut app), 8);
        assert_eq!(shown_fields(&mut app, &cache).len(), 6);
        assert_pill_node(
            &mut app,
            PILL,
            UiTheme::PANEL_BG,
            UiTheme::PRIMARY_TEXT,
            UiFont::BodyMedium,
        );
        for (field, name, fill) in [
            (Field::ENG, "Engineering", UiTheme::PEOPLE),
            (Field::MAT, "Materials", UiTheme::SCIENCE),
            (Field::PHY, "Physics", UiTheme::HORIZON),
            (Field::COM, "Computation", UiTheme::SCIENCE),
            (Field::BIO, "Biology", UiTheme::PLANET),
            (Field::PLA, "Planetary science", UiTheme::HORIZON),
        ] {
            assert_chip_nodes(
                &mut app,
                field,
                name,
                fill,
                UiTheme::ON_ACCENT,
                UiFont::BodyMedium,
            );
        }
        assert_row_dates_and_fonts(&mut app, &cache, UiFont::Mono);
        assert_physorg_credit_on_each_physorg_row(&mut app);
        assert_footer_contains(&mut app, PHYSORG_FOOTER);
        assert_footer_contains(&mut app, HACKER_NEWS_FOOTER);

        let (mut europe, _scratch, europe_cache) = open_fixture_panel(
            "themed-europe",
            SourceSet::Europe,
            &["eso-press", "arxiv-quant-ph"],
        );
        assert_headline_node(&mut europe, "Ice on Europa’s crust", UiFont::Heading);
        assert_row_dates_and_fonts(&mut europe, &europe_cache, UiFont::Mono);
        assert_arxiv_sentence_is_visible(&mut europe);
    }

    #[test]
    fn the_european_panel_spawns_exact_row_and_footer_credits() {
        assert_eu_credit_nodes("eso-press", "Source: ESO (CC BY 4.0)");
        assert_eu_credit_nodes("esa-webb", "ESA/Webb (CC BY 4.0)");
        assert_eu_credit_nodes("esa-hubble", "ESA/Hubble (CC BY 4.0)");
        assert_eu_credit_nodes(
            "horizon",
            "Horizon, the EU Research and Innovation Magazine (CC BY 4.0)",
        );
        assert_eu_credit_nodes("cordis", "CORDIS, (c) European Union, CC BY 4.0");
        assert_eu_credit_nodes(
            "jrc",
            "European Commission, Joint Research Centre (CC BY 4.0)",
        );
    }

    /// Esc closes the panel first. With the panel closed, another Esc opens Pause.
    ///
    /// The app is the real Home route (`launch_app_with`), so the pause and Settings plugins it
    /// uses are the ones the player has (M22 Task 8, HARCH 3.26).
    #[test]
    fn esc_closes_the_panel_and_does_not_open_the_settings() {
        let scratch = panel_scratch("esc");
        let cache = stage_digest(&scratch, &WORLD_FIXTURE_IDS, day_of(news::now_s()));
        assert!(!cache.items.is_empty(), "the staged digest has rows");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        app.update();
        assert!(has_news_panel(&mut app), "the first visit opens the panel");

        tap(&mut app, KeyCode::Escape);
        assert!(!has_news_panel(&mut app), "Esc closed the panel");
        assert!(!settings_open(&app), "Esc did not open Settings");
        assert!(!pause_menu_open(&app), "the panel's Esc did not pause");

        tap(&mut app, KeyCode::Escape);
        assert_eq!(
            phase(&app),
            MatchPhase::PauseMenu,
            "Esc pauses with no panel"
        );
    }

    /// The real Home route with the digest's panel open from the first visit.
    fn launched_on_the_news(label: &str) -> (App, Scratch) {
        launched_on_the_news_with(label, |_| {})
    }

    fn launched_on_the_news_with(label: &str, prepare: impl FnOnce(&mut App)) -> (App, Scratch) {
        let scratch = panel_scratch(label);
        stage_digest(&scratch, &WORLD_FIXTURE_IDS, day_of(news::now_s()));
        let mut app = launch_app_with(&scratch, &["--rock-city"], prepare);
        app.update();
        assert!(has_news_panel(&mut app), "the first visit opens the panel");
        (app, scratch)
    }

    #[test]
    fn the_news_button_shows_a_put_away_panel_in_full() {
        let (mut app, _scratch) = launched_on_the_news("put-away");
        let panel = panel_root(&mut app);
        for away in [Showing::Minimized, Showing::Hidden] {
            put_away(&mut app, "news", away);
            click_news_button(&mut app);
            app.update();
            assert_eq!(showing(&mut app, "news"), Showing::InFull);
            assert_eq!(panel_root(&mut app), panel);
        }
    }

    #[test]
    fn esc_over_a_put_away_panel_opens_pause() {
        for away in [Showing::Minimized, Showing::Hidden] {
            let (mut app, _scratch) = launched_on_the_news(&format!("esc-{away:?}"));
            put_away(&mut app, "news", away);

            tap(&mut app, KeyCode::Escape);
            assert!(has_news_panel(&mut app));
            assert_eq!(phase(&app), MatchPhase::PauseMenu);
        }
    }

    fn open_the_library(app: &mut App) {
        app.world_mut().trigger(OpenLibrary { card: None });
        app.update();
        assert_eq!(count::<LibraryPanel>(app), 1);
    }

    #[test]
    fn esc_closes_the_library_opened_over_the_news_first() {
        let (mut app, _scratch) = launched_on_the_news("library-last");
        open_the_library(&mut app);

        tap(&mut app, KeyCode::Escape);
        assert_eq!(count::<LibraryPanel>(&mut app), 0);
        assert!(has_news_panel(&mut app));

        tap(&mut app, KeyCode::Escape);
        assert!(!has_news_panel(&mut app));
        assert!(!pause_menu_open(&app), "both presses were spent on panels");
    }

    #[test]
    fn esc_closes_the_news_opened_over_the_library_first() {
        let (mut app, _scratch) = launched_on_the_news("news-last");
        tap(&mut app, KeyCode::Escape);
        open_the_library(&mut app);
        click_news_button(&mut app);
        assert!(has_news_panel(&mut app));

        tap(&mut app, KeyCode::Escape);
        assert!(!has_news_panel(&mut app));
        assert_eq!(count::<LibraryPanel>(&mut app), 1);

        tap(&mut app, KeyCode::Escape);
        assert_eq!(count::<LibraryPanel>(&mut app), 0);
        assert!(!pause_menu_open(&app), "both presses were spent on panels");
    }

    #[test]
    fn pause_disables_settings_until_the_visible_news_panel_closes() {
        use gt_settings::{Binding, Dialog, DialogCursor, DialogRowNode, Rebind};

        let (mut app, _scratch) = launched_on_the_news("visible-settings");
        app.world_mut().write_message(Rebind {
            action: crate::Action::Pause,
            binding: Binding::Key(KeyCode::KeyP),
        });
        app.update();
        assert_eq!(showing(&mut app, "news"), Showing::InFull);

        key(&mut app, KeyCode::KeyP, ButtonState::Pressed);
        app.update();
        assert_eq!(phase(&app), MatchPhase::PauseMenu);
        assert_eq!(showing(&mut app, "news"), Showing::InFull);
        let world = app.world_mut();
        let settings = *world
            .query::<&DialogRowNode>()
            .iter(world)
            .find(|row| world.get::<Dialog>(row.dialog).unwrap().rows[row.row].name == "Settings")
            .expect("Settings drawn on the opening frame");
        let enabled = |app: &App| {
            app.world().get::<Dialog>(settings.dialog).unwrap().rows[settings.row].enabled
        };
        assert!(!enabled(&app));
        key(&mut app, KeyCode::KeyP, ButtonState::Released);
        app.update();
        light_settings(&mut app);
        let cursor = app.world().get::<DialogCursor>(settings.dialog).unwrap();
        assert_eq!(cursor.lit(), settings.row);
        tap(&mut app, KeyCode::Enter);
        assert!(!settings_open(&app));

        let close = single_marked::<NewsClose>(&mut app);
        activate(&mut app, close);
        assert!(!has_news_panel(&mut app));
        assert!(!settings_open(&app));
        app.update();
        assert!(enabled(&app));
        assert!(!settings_open(&app));
        tap(&mut app, KeyCode::Enter);
        assert!(settings_open(&app));
    }

    #[test]
    fn pause_opens_settings_over_a_hidden_news_panel() {
        let (mut app, _scratch) = launched_on_the_news("hidden-settings");
        tap(&mut app, KeyCode::F1);
        tap(&mut app, KeyCode::Escape);
        assert_eq!(phase(&app), MatchPhase::PauseMenu);

        light_settings(&mut app);
        tap(&mut app, KeyCode::Enter);
        assert!(settings_open(&app));
        assert!(has_news_panel(&mut app));
    }

    #[test]
    fn the_news_button_reopens_the_panel() {
        let (mut app, _scratch, _cache) =
            open_fixture_panel("reopen", SourceSet::World, &WORLD_FIXTURE_IDS);
        tap(&mut app, KeyCode::Escape);
        assert!(!has_news_panel(&mut app));
        click_news_button(&mut app);
        assert_eq!(count::<NewsPanel>(&mut app), 1);
    }

    #[test]
    fn with_no_cache_the_button_is_hidden_and_nothing_opens() {
        let scratch = panel_scratch("no-cache");
        let mut app = panel_app(&scratch, "", &[]);
        assert!(!has_news_panel(&mut app));
        assert_eq!(display_of::<NewsButton>(&mut app), Display::None);
    }

    #[test]
    fn with_no_digest_the_title_row_lays_out_only_the_switch() {
        let scratch = panel_scratch("bare-slot");
        let mut app = panel_app(&scratch, "", &[]);
        let switch = single_marked::<NewsSwitchButton>(&mut app);
        assert_eq!(laid_out_in_slot(&mut app), [switch]);
    }

    #[test]
    fn with_a_digest_the_title_row_lays_out_the_button_and_the_switch() {
        let (mut app, _scratch, _cache) =
            open_fixture_panel("full-slot", SourceSet::World, &WORLD_FIXTURE_IDS);
        let button = single_marked::<NewsButton>(&mut app);
        let switch = single_marked::<NewsSwitchButton>(&mut app);
        assert_eq!(laid_out_in_slot(&mut app), [button, switch]);
    }

    #[test]
    fn tree_wall_blocks_both_news_activations_until_closed() {
        let (mut app, _scratch, _cache) =
            open_fixture_panel("hidden-slot", SourceSet::World, &WORLD_FIXTURE_IDS);
        tap(&mut app, KeyCode::Escape);
        app.insert_resource(TreeWallOpen(true));
        app.update();
        click_news_button(&mut app);
        click_news_switch(&mut app);
        app.update();
        assert!(!has_news_panel(&mut app));
        assert!(app.world().resource::<NewsState>().switch_on);
        app.insert_resource(TreeWallOpen(false));
        app.update();
        click_news_button(&mut app);
        assert!(has_news_panel(&mut app));
        click_news_switch(&mut app);
        app.update();
        assert!(!app.world().resource::<NewsState>().switch_on);
    }

    #[test]
    fn a_broken_cache_hides_the_button_and_logs_once() {
        let scratch = panel_scratch("broken-cache");
        std::fs::write(scratch.0.join(NEWS_CACHE_FILE), "Cache(attempted_s: {")
            .expect("a broken cache file");
        let mut app = panel_app(&scratch, "", &[]);
        assert!(!has_news_panel(&mut app));
        assert_eq!(display_of::<NewsButton>(&mut app), Display::None);
    }

    /// The digest reads the cache file the app was given, never the developer's own (NEWS 6).
    #[test]
    fn the_app_reads_its_own_cache_file() {
        let scratch = panel_scratch("cache-file");
        let app = panel_app(&scratch, "", &[]);
        assert_eq!(
            app.world().resource::<NewsState>().cache_path,
            scratch.0.join(NEWS_CACHE_FILE)
        );
    }

    #[test]
    fn offline_the_panel_shows_the_age() {
        let scratch = panel_scratch("offline");
        let today = day_of(news::now_s());
        let config = builtin_config().expect("the news feeds");
        let cache = staged_cache(&WORLD_FIXTURE_IDS, today - 3, &config);
        write_cache(&scratch, &cache);
        let mut app = panel_app(&scratch, "", &[]);
        assert!(has_news_panel(&mut app));
        assert!(has_text(&mut app, "From 3 days ago"));
    }

    #[test]
    fn switching_off_hides_the_button_and_stores_off() {
        let (mut app, _scratch, _cache) =
            open_fixture_panel("switch", SourceSet::World, &WORLD_FIXTURE_IDS);
        assert!(has_news_panel(&mut app));
        click_news_switch(&mut app);
        assert_eq!(
            app.world()
                .resource::<Settings>()
                .game_value(news::NEWS_SETTING),
            Some("off")
        );
        assert!(!has_news_panel(&mut app));
        assert_eq!(display_of::<NewsButton>(&mut app), Display::None);
        assert!(has_text(&mut app, "Science news from the web: Off"));
        click_news_switch(&mut app);
        assert_eq!(
            app.world()
                .resource::<Settings>()
                .game_value(news::NEWS_SETTING),
            Some("on")
        );
        assert_eq!(display_of::<NewsButton>(&mut app), Display::Flex);
        assert!(has_text(&mut app, "Science news from the web: On"));
    }

    #[test]
    fn changing_source_set_filters_the_panel_immediately_and_never_fetches_in_tests() {
        let mixed = [
            "physorg-materials",
            "arxiv-quant-ph",
            "eso-press",
            "horizon",
            "cordis",
            "jrc",
        ];
        let (mut app, _scratch, cache) = open_fixture_panel("mixed", SourceSet::World, &mixed);
        assert!(has_news_panel(&mut app));
        assert_eq!(
            shown_sources(&mut app, &cache),
            [Source::PhysOrg, Source::Arxiv]
        );
        save_source_choice(&mut app, "europe");
        assert!(!has_news_panel(&mut app));
        click_news_button(&mut app);
        assert_eq!(
            shown_sources(&mut app, &cache),
            [
                Source::Arxiv,
                Source::Eso,
                Source::Horizon,
                Source::Cordis,
                Source::Jrc
            ]
        );
        assert_eq!(footer_credit_nodes(&mut app), european_footer_credits());
        save_source_choice(&mut app, "both");
        assert!(!has_news_panel(&mut app));
        click_news_button(&mut app);
        assert_eq!(
            shown_sources(&mut app, &cache),
            [
                Source::PhysOrg,
                Source::Arxiv,
                Source::Eso,
                Source::Horizon,
                Source::Cordis,
                Source::Jrc
            ]
        );
        assert_eq!(
            footer_credit_nodes(&mut app),
            both_footer_credits_without_nasa()
        );
        assert_eq!(
            app.world()
                .resource::<Settings>()
                .game_value(news::SOURCE_SETTING),
            Some("both")
        );
        assert!(!fetch_receiver_exists(&app));
    }

    #[test]
    fn an_open_click_under_agent_playtest_logs_and_opens_nothing() {
        let (mut playtest, _scratch, _cache) = open_fixture_panel_with(
            "playtest-open",
            SourceSet::World,
            &WORLD_FIXTURE_IDS,
            &["--agent-playtest"],
        );
        let before = browser::launches().len();
        open_first_physorg_row(&mut playtest);
        assert_eq!(
            browser::launches().len(),
            before,
            "no browser opens under --agent-playtest"
        );

        let (mut plain, _scratch, _cache) =
            open_fixture_panel("plain-open", SourceSet::World, &WORLD_FIXTURE_IDS);
        open_first_physorg_row(&mut plain);
        assert_eq!(
            browser::launches().len(),
            before + 1,
            "the same click without the flag opens the browser"
        );
    }

    #[test]
    fn an_open_click_the_browser_refuses_shows_the_error_under_its_row() {
        let (mut app, _scratch, _cache) =
            open_fixture_panel("open-error", SourceSet::World, &WORLD_FIXTURE_IDS);
        let link = open_links(&mut app).first().cloned().expect("a row");
        let open = open_entity(&mut app, &link);
        let root = {
            let world = app.world();
            row_root(world, open).expect("the row's root")
        };
        let refused = "http://phys.org/news/1.html";
        app.world_mut()
            .entity_mut(open)
            .insert(NewsOpen(refused.to_owned()));
        activate(&mut app, open);

        let world = app.world();
        let errors: Vec<String> = descendants(world, root)
            .into_iter()
            .filter_map(|entity| world.get::<Text>(entity).map(|text| text.0.clone()))
            .filter(|text| text.starts_with(refused))
            .collect();
        assert_eq!(errors, [format!("{refused}: not an https link")]);
        assert!(
            browser::launches().is_empty(),
            "a refused link opens nothing"
        );
    }

    #[test]
    fn under_agent_playtest_no_fetch_starts() {
        let scratch = panel_scratch("playtest-fetch");
        let app = panel_app(&scratch, "", &["--agent-playtest"]);
        assert_eq!(
            fetch_requests(&app),
            1,
            "the first visit asks for its fetch"
        );
        assert!(
            !fetch_receiver_exists(&app),
            "no thread starts in a test app"
        );
        assert!(
            !may_fetch(true, false),
            "a real build under --agent-playtest starts no thread"
        );
    }

    #[test]
    fn the_switch_off_never_asks_for_a_fetch() {
        let scratch = panel_scratch("switch-off-fetch");
        let mut app = panel_app(&scratch, "game.news_from_web = off\n", &[]);
        assert_eq!(
            fetch_requests(&app),
            0,
            "the first Home visit asks for nothing while off"
        );

        click_news_switch(&mut app);
        app.update();
        assert_eq!(
            fetch_requests(&app),
            1,
            "switching on asks for the due feeds"
        );

        click_news_switch(&mut app);
        app.update();
        assert_eq!(fetch_requests(&app), 1, "switching off asks for nothing");
        assert!(fetch_stopped(&app), "the switch off stops the worker");

        save_source_choice(&mut app, "europe");
        app.update();
        assert_eq!(
            fetch_requests(&app),
            1,
            "a set change while off asks for nothing"
        );
    }

    #[test]
    fn a_quit_stops_the_fetch() {
        let (mut app, _scratch, _cache) =
            open_fixture_panel("quit-stop", SourceSet::World, &WORLD_FIXTURE_IDS);
        assert!(!fetch_stopped(&app));
        app.world_mut().write_message(AppExit::Success);
        app.update();
        assert!(
            fetch_stopped(&app),
            "a quit stops the worker before its next request"
        );
    }

    #[test]
    fn only_the_topmost_surface_gets_the_wheel() {
        use MouseScrollUnit::{Line, Pixel};

        let (mut app, _scratch) = launched_on_the_news_with("scroll", add_scroll_visibility);
        let (window, column) = scroll_fixture(&mut app);
        let panel = panel_root(&mut app);
        let link = open_links(&mut app).remove(0);
        let open = open_entity(&mut app, &link);
        for target in [panel, column] {
            assert_eq!(
                app.world().get::<Pickable>(target),
                Some(&Pickable::default())
            );
        }
        let before = camera_distance(&mut app);
        wheel_over(&mut app, window, open, Line, -3.0);
        assert_eq!(scroll_of(&app, column), 3.0 * SCROLL_LINE_PX);
        assert_eq!(camera_distance(&mut app), before);
        wheel_over(&mut app, window, column, Pixel, -7.0);
        assert_eq!(scroll_of(&app, column), 3.0 * SCROLL_LINE_PX + 7.0);
        wheel_over(&mut app, window, column, Line, -100.0);
        wheel_over(&mut app, window, column, Line, -1.0);
        assert_eq!(scroll_of(&app, column), 612.0, "clamped to the last row");
        assert_eq!(camera_distance(&mut app), before);
        wheel_over(&mut app, window, column, Line, 100.0);
        wheel_over(&mut app, window, column, Line, 1.0);
        assert_eq!(scroll_of(&app, column), 0.0, "clamped at the first row");
        assert_eq!(camera_distance(&mut app), before);

        let cover = app
            .world_mut()
            .spawn(widgets::dialog_at(Node::default()))
            .id();
        for hit in [panel, cover] {
            wheel_over(&mut app, window, hit, Line, -1.0);
            assert_eq!(scroll_of(&app, column), 0.0);
            assert_eq!(camera_distance(&mut app), before);
        }
        wheel_over(&mut app, window, window, Line, 1.0);
        assert_eq!(scroll_of(&app, column), 0.0);
        assert!(camera_distance(&mut app) < before, "the world still zooms");
    }

    /// The shared headless visibility, with the hover map the wheel tests read.
    fn add_scroll_visibility(app: &mut App) {
        app.init_resource::<HoverMap>();
        add_headless_visibility(app);
    }

    fn scroll_fixture(app: &mut App) -> (Entity, Entity) {
        let window = app.world_mut().spawn(Window::default()).id();
        let column = single_marked::<NewsScroll>(app);
        // The headless app has no layout pass.
        app.world_mut().entity_mut(column).insert(ComputedNode {
            size: Vec2::new(576.0, 288.0),
            content_size: Vec2::new(576.0, 900.0),
            inverse_scale_factor: 1.0,
            ..default()
        });

        (window, column)
    }

    #[test]
    fn the_wheel_leaves_a_hidden_panel_where_it_was() {
        let (mut app, _scratch) = launched_on_the_news_with("hidden-scroll", add_scroll_visibility);
        let (window, column) = scroll_fixture(&mut app);
        wheel_over(&mut app, window, column, MouseScrollUnit::Line, -3.0);
        let before = scroll_of(&app, column);
        assert_eq!(before, 3.0 * SCROLL_LINE_PX);

        tap(&mut app, KeyCode::F1);
        wheel_over(&mut app, window, column, MouseScrollUnit::Line, -3.0);
        assert_eq!(scroll_of(&app, column), before);

        tap(&mut app, KeyCode::F1);
        assert_eq!(scroll_of(&app, column), before);
        wheel_over(&mut app, window, column, MouseScrollUnit::Line, -3.0);
        assert_eq!(scroll_of(&app, column), 2.0 * before);
    }

    #[test]
    fn the_news_panel_neither_pauses_nor_changes_home() {
        let (mut always, _scratch, _cache) =
            open_fixture_panel("still-open", SourceSet::World, &WORLD_FIXTURE_IDS);
        let (mut other, _scratch, _cache) =
            open_fixture_panel("still-closed", SourceSet::World, &WORLD_FIXTURE_IDS);
        step_both(&mut always, &mut other, 10);
        close_while_stepping(&mut other, &mut always);
        assert!(!has_news_panel(&mut other));
        step_both(&mut always, &mut other, 190);
        reopen_while_stepping(&mut other, &mut always);
        assert!(has_news_panel(&mut other));
        step_both(&mut always, &mut other, 200);
        assert_eq!(fixed_elapsed(&always), fixed_elapsed(&other));
        assert!(has_news_panel(&mut always));
        assert_eq!(count::<NewsPanel>(&mut other), 1);
    }

    fn step_both(one: &mut App, other: &mut App, steps: usize) {
        for _ in 0..steps {
            one.update();
            other.update();
        }
    }

    /// Esc on `app` for one frame pair, with the same number of updates given to `spectator`.
    fn close_while_stepping(app: &mut App, spectator: &mut App) {
        key(app, KeyCode::Escape, ButtonState::Pressed);
        spectator.update();
        app.update();
        key(app, KeyCode::Escape, ButtonState::Released);
        spectator.update();
        app.update();
    }

    /// The button click on `app`, with the same number of updates given to `spectator`.
    fn reopen_while_stepping(app: &mut App, spectator: &mut App) {
        let button = single_marked::<NewsButton>(app);
        app.world_mut().trigger(Activate { entity: button });
        spectator.update();
        app.update();
    }

    fn fixed_elapsed(app: &App) -> std::time::Duration {
        app.world().resource::<Time<Fixed>>().elapsed()
    }
}
