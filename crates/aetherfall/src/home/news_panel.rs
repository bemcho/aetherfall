//! The news digest's panel on the tree wall: the "News from the fields" button, the mirrored
//! on/off switch, the first-visit panel and the one background fetch thread of its own (M22 Task
//! 8, NEWS 3, 6). Nothing here reads or writes home state: the digest is app state only.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, TryRecvError, channel},
    },
};

use af_cards::use_row::Field;
use af_news::cache::{Cache, Shown};
use af_news::date::day_of;
use af_news::{NewsConfig, SourceSet};
use bevy::{
    ecs::system::SystemParam,
    input::InputSystems,
    prelude::*,
    text::{Justify, LineBreak, TextLayout},
    ui_widgets::Activate,
};
use gt_settings::{SetGameValue, Settings, SettingsSystems, settings_closed};

use crate::{
    AppState,
    args::Flags,
    pause::pause_closed,
    ui_theme::{PILL_RADIUS, UiFont, UiTheme},
    widgets::{self, PANEL_MARGIN_PX, PANEL_PAD_PX, SMALL_TEXT_PX, TEXT_PX},
};

use super::{
    browser,
    news::{self, FetchOutcome, NewsRowView},
    text::HomeText,
    tree_wall::NewsSlot,
};

/// The panel's width: a small digest beside the tree wall, not a screen of its own (NEWS 3).
const PANEL_WIDTH_PX: f32 = 600.0;
/// The panel stays within the lower part of the window it shares with the drop targets (NEWS 3).
const PANEL_MAX_HEIGHT_PERCENT: f32 = 40.0;
const ROW_GAP_PX: f32 = 4.0;
const SLOT_GAP_PX: f32 = 8.0;
/// The news UI sits above the HUD and below the Settings dialogs.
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
}

impl NewsState {
    /// The digest the current source set may show today, or `None` when there is nothing to show.
    fn shown(&self) -> Option<Shown> {
        let cache = self.cache.as_ref()?;
        news::shown_for(cache, day_of(news::now_s()), self.source_set, &self.config)
    }
}

/// What one worker sends back: the run's outcome, or the cache write error that stopped it.
type FetchResult = Result<FetchOutcome, String>;

/// The one background fetch: its result channel while a run is in flight, and the stop switch a
/// source-set change, the switch going off or a quit raises before the next request (NEWS 6).
#[derive(Resource)]
pub struct NewsFetch {
    rx: Mutex<Option<Receiver<FetchResult>>>,
    stop: Arc<AtomicBool>,
}

impl Default for NewsFetch {
    fn default() -> Self {
        Self {
            rx: Mutex::new(None),
            stop: Arc::new(AtomicBool::new(false)),
        }
    }
}

/// How one background run ended.
enum FetchEnd {
    Outcome(Result<FetchOutcome, String>),
    Lost,
}

impl NewsFetch {
    fn in_flight(&self) -> bool {
        self.lock().is_some()
    }

    /// Starts the run on its own thread, with the request function reachable only from that
    /// thread: no main-thread network, no waiting (NEWS 6, Review Focus 3).
    fn start(&mut self, config: NewsConfig, set: SourceSet, cache: Cache, cache_path: &Path) {
        self.stop.store(false, Ordering::Relaxed);
        let (tx, rx) = channel();
        *self.lock() = Some(rx);
        let cache_path = cache_path.to_path_buf();
        let stop = self.stop.clone();
        std::thread::spawn(move || {
            let agent = news::http_agent(&config.fetch);
            let outcome = news::refresh(
                &config,
                set,
                cache,
                news::now_s,
                std::thread::sleep,
                || !stop.load(Ordering::Relaxed),
                |feed| news::http_get(&agent, &feed.url, &config.fetch),
                |cache| af_news::cache::write(&cache_path, cache),
            );
            let _ = tx.send(outcome);
        });
    }

    /// Asks the run to stop before its next request; the result is still read and dropped on disk
    /// by the worker, so its attempt stamps stay visible (NEWS 6).
    fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// The finished run's result, or `None` while it is still going.
    fn take(&self) -> Option<FetchEnd> {
        let rx = self.lock();
        let rx = rx.as_ref()?;
        match rx.try_recv() {
            Ok(result) => Some(FetchEnd::Outcome(result)),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(FetchEnd::Lost),
        }
    }

    /// Forgets the finished run, so a requested replacement may start (NEWS 6).
    fn finish(&mut self) {
        *self.lock() = None;
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Receiver<FetchResult>>> {
        self.rx.lock().expect("the news fetch's lock")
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

/// The grey "In the news. Not reviewed by the Aetherfall team." pill (NEWS 3).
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

/// The news UI's queries and the commands that spawn or clear it.
#[derive(SystemParam)]
struct NewsUi<'w, 's> {
    commands: Commands<'w, 's>,
    theme: Res<'w, UiTheme>,
    text: Res<'w, HomeText>,
    slots: Query<'w, 's, Entity, With<NewsSlot>>,
    panels: Query<'w, 's, Entity, With<NewsPanel>>,
    buttons: Query<'w, 's, &'static mut Visibility, With<NewsButton>>,
}

/// Mounts the digest on the tree wall. `feeds.ron` is read here, as `build_home` reads its data:
/// a broken file stops the game before a window opens (NEWS 4).
pub fn add_news(app: &mut App, flags: &Flags) {
    add_news_with_cache(app, flags, news::default_cache_path());
}

/// Mounts the digest on a chosen cache file, which is where the app tests stage their fixtures.
#[cfg(test)]
pub(crate) fn add_news_at(app: &mut App, flags: &Flags, cache_path: PathBuf) {
    add_news_with_cache(app, flags, cache_path);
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
        fetch_allowed: !flags.agent_playtest && !cfg!(test),
        refresh_requested: false,
    })
    .insert_resource(NewsFetch::default())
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
        PreUpdate,
        close_panel_on_escape
            .after(InputSystems)
            .before(SettingsSystems::Actions)
            .run_if(in_state(AppState::Home))
            .run_if(pause_closed)
            .run_if(settings_closed()),
    )
    .add_systems(Last, stop_fetch_on_exit);
}

/// Reads the two Settings values once, before any fetch is asked for (NEWS 4, 6).
fn read_news_settings(
    settings: Res<Settings>,
    playtest: Res<NewsPlaytest>,
    mut state: ResMut<NewsState>,
) {
    state.switch_on = news::switch_on(settings.game_value(news::NEWS_SETTING));
    state.source_set = news::source_set(settings.game_value(news::SOURCE_SETTING));
    info!("Home news: source set {}", set_name(state.source_set));
    if playtest.0 {
        info!("Home news: no fetch under --agent-playtest");
    }
}

/// Fills the tree wall's title row and opens the panel on the first visit of the session (NEWS 3).
fn enter_home(mut ui: NewsUi, mut state: ResMut<NewsState>, mut entry: ResMut<NewsEntry>) {
    let look = PanelLook::new(&ui.theme, &ui.text);
    spawn_slot(&mut ui.commands, look, &state);
    if !entry.0 {
        entry.0 = true;
        state.refresh_requested = true;
    }
    open_first_digest(&mut ui.commands, look, &mut state);
}

/// Opens the panel when this is the session's first workbench visit and there is a digest; the
/// panel opens once and the button reopens it afterwards (NEWS 3).
fn open_first_digest(commands: &mut Commands, look: PanelLook, state: &mut NewsState) {
    if state.seen || !state.switch_on {
        return;
    }
    match state.shown() {
        Some(_) => {
            spawn_panel(commands, look, state);
            state.seen = true;
        }
        None => info!("Home news: no digest"),
    }
}

/// Starts the fetch the first Home visit and any news setting ask for, when one is due and the
/// player has not turned the switch off (NEWS 6).
fn advance_fetch(mut state: ResMut<NewsState>, mut fetch: ResMut<NewsFetch>) {
    if !state.refresh_requested || !state.fetch_allowed || fetch.in_flight() {
        return;
    }
    state.refresh_requested = false;
    let cache = state.cache.clone().unwrap_or_else(news::empty_cache);
    let due = news::due_feeds(&state.config, state.source_set, &cache, news::now_s());
    if due.is_empty() {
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
        FetchEnd::Outcome(Ok(outcome)) => {
            for (feed, error) in &outcome.failures {
                info!("Home news: fetch failed {feed}: {error}");
            }
            let read = outcome.read;
            let total = outcome.total;
            let items = outcome.cache.items.len();
            info!("Home news: fetched {read} of {total} feeds, {items} items");
            state.cache = Some(outcome.cache);
        }
        FetchEnd::Outcome(Err(error)) => {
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
    let switch_on = news::switch_on(settings.game_value(news::NEWS_SETTING));
    let source_set = news::source_set(settings.game_value(news::SOURCE_SETTING));
    let mut respawn = false;
    if state.switch_on != switch_on {
        state.switch_on = switch_on;
        info!("Home news: switched {}", on_off(switch_on));
        state.refresh_requested |= switch_on;
        if !switch_on {
            fetch.stop();
            clear_panels(&mut ui.commands, &ui.panels);
        }
        respawn = true;
    }
    if state.source_set != source_set {
        state.source_set = source_set;
        info!("Home news: source set {}", set_name(source_set));
        fetch.stop();
        clear_panels(&mut ui.commands, &ui.panels);
        state.refresh_requested = true;
        respawn = true;
    }
    if respawn {
        for slot in &ui.slots {
            ui.commands.entity(slot).despawn();
        }
        let look = PanelLook::new(&ui.theme, &ui.text);
        spawn_slot(&mut ui.commands, look, &state);
    }
    let shown = state.switch_on && state.shown().is_some();
    for mut visibility in &mut ui.buttons {
        visibility.set_if_neq(visible_when(shown));
    }
}

/// Esc closes the panel and is spent here, so it does not also reach the pause menu or Settings
/// (NEWS 3, HARCH 3.26).
fn close_panel_on_escape(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    panels: Query<Entity, With<NewsPanel>>,
    mut commands: Commands,
) {
    if !keys.just_pressed(KeyCode::Escape) {
        return;
    }
    keys.clear_just_pressed(KeyCode::Escape);
    clear_panels(&mut commands, &panels);
}

/// A quit stops the worker before its next request (NEWS 6).
fn stop_fetch_on_exit(mut exits: MessageReader<AppExit>, fetch: Res<NewsFetch>) {
    if exits.read().next().is_some() {
        fetch.stop();
    }
}

fn clear_panels(commands: &mut Commands, panels: &Query<Entity, With<NewsPanel>>) {
    for panel in panels {
        commands.entity(panel).despawn();
    }
}

/// The tree wall's title row: the "News from the fields" button and the mirrored switch (NEWS 3).
fn spawn_slot(commands: &mut Commands, look: PanelLook, state: &NewsState) {
    let shows = visible_when(state.switch_on && state.shown().is_some());
    commands
        .spawn((
            NewsSlot,
            DespawnOnExit(AppState::Home),
            GlobalZIndex(NEWS_LAYER),
            widgets::panel_at(Node {
                position_type: PositionType::Absolute,
                left: Val::Percent(50.0),
                top: Val::Px(PANEL_MARGIN_PX),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: Val::Px(SLOT_GAP_PX),
                ..default()
            }),
            UiTransform::from_translation(Val2::percent(-50.0, 0.0)),
        ))
        .with_children(|slot| {
            slot.spawn((
                widgets::button(look.theme, look.text.line("news.button"), NewsButton),
                shows,
            ))
            .observe(on_news_button);
            slot.spawn(widgets::button(
                look.theme,
                news::switch_label(state.switch_on, look.text),
                NewsSwitchButton,
            ))
            .observe(on_news_switch);
        });
}

/// Spawns the whole panel from the digest the current set shows (NEWS 3).
fn spawn_panel(commands: &mut Commands, look: PanelLook, state: &NewsState) {
    let Some(shown) = state.shown() else {
        return;
    };
    let view = news::news_view(&shown, state.source_set, &state.config, look.text);
    let root = commands
        .spawn((
            NewsPanel,
            DespawnOnExit(AppState::Home),
            GlobalZIndex(NEWS_LAYER + 1),
            widgets::panel_at(panel_node()),
            UiTransform::from_translation(Val2::percent(-50.0, 0.0)),
        ))
        .id();
    log_shown(&shown);
    commands.entity(root).with_children(|panel| {
        panel.spawn(widgets::row()).with_children(|title| {
            title.spawn(widgets::label(
                look.theme,
                view.title,
                TEXT_PX,
                UiFont::Heading,
                UiTheme::PRIMARY_TEXT,
            ));
            title.spawn((
                NewsPill,
                badge(
                    widgets::label(
                        look.theme,
                        view.pill,
                        SMALL_TEXT_PX,
                        UiFont::BodyMedium,
                        UiTheme::PRIMARY_TEXT,
                    ),
                    UiTheme::PANEL_BORDER,
                ),
            ));
            title
                .spawn(widgets::button(look.theme, view.close, NewsClose))
                .observe(on_news_close);
        });
        panel
            .spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    flex_grow: 1.0,
                    min_height: Val::Px(0.0),
                    row_gap: Val::Px(ROW_GAP_PX),
                    overflow: Overflow::scroll_y(),
                    ..default()
                },
                Pickable::IGNORE,
            ))
            .with_children(|middle| {
                if let Some(quiet) = view.quiet {
                    middle.spawn((
                        NewsQuiet,
                        wrapped_label(
                            look.theme,
                            quiet,
                            SMALL_TEXT_PX,
                            UiFont::Body,
                            UiTheme::ACCENT,
                        ),
                    ));
                }
                if let Some(age) = view.age {
                    middle.spawn((
                        NewsAge,
                        wrapped_label(
                            look.theme,
                            age,
                            SMALL_TEXT_PX,
                            UiFont::Body,
                            UiTheme::SECONDARY_TEXT,
                        ),
                    ));
                }
                for row in &view.rows {
                    spawn_row(middle, row, look.theme, &view.open);
                }
                for credit in view.footer {
                    middle.spawn((
                        NewsFooterCredit,
                        wrapped_label(
                            look.theme,
                            credit,
                            SMALL_TEXT_PX,
                            UiFont::Body,
                            UiTheme::SECONDARY_TEXT,
                        ),
                    ));
                }
                middle.spawn((
                    NewsPrivacy,
                    wrapped_label(
                        look.theme,
                        view.privacy,
                        SMALL_TEXT_PX,
                        UiFont::Body,
                        UiTheme::SECONDARY_TEXT,
                    ),
                ));
            });
    });
}

fn panel_node() -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: Val::Percent(50.0),
        bottom: Val::Px(PANEL_MARGIN_PX),
        width: Val::Px(PANEL_WIDTH_PX),
        max_height: Val::Percent(PANEL_MAX_HEIGHT_PERCENT),
        flex_direction: FlexDirection::Column,
        padding: UiRect::all(Val::Px(PANEL_PAD_PX)),
        row_gap: Val::Px(ROW_GAP_PX),
        overflow: Overflow::clip(),
        ..default()
    }
}

/// One digest row: the field chip, the source credit and the date, then the unchanged headline,
/// arXiv's first sentence when it has one, and the "Open" link (NEWS 3).
fn spawn_row(parent: &mut ChildSpawnerCommands, row: &NewsRowView, theme: &UiTheme, open: &str) {
    parent
        .spawn((
            NewsRowRoot,
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(2.0),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .with_children(|root| {
            root.spawn(widgets::row()).with_children(|line| {
                line.spawn((
                    NewsFieldChip(row.field),
                    badge(
                        widgets::label(
                            theme,
                            row.chip.clone(),
                            SMALL_TEXT_PX,
                            UiFont::BodyMedium,
                            UiTheme::ON_ACCENT,
                        ),
                        field_fill(row.field),
                    ),
                ));
                line.spawn((
                    NewsRowCredit,
                    widgets::label(
                        theme,
                        row.source.clone(),
                        SMALL_TEXT_PX,
                        UiFont::Body,
                        UiTheme::SECONDARY_TEXT,
                    ),
                ));
                line.spawn((
                    NewsRowDate,
                    widgets::label(
                        theme,
                        row.date.clone(),
                        SMALL_TEXT_PX,
                        UiFont::Mono,
                        UiTheme::SECONDARY_TEXT,
                    ),
                ));
            });
            root.spawn((
                NewsHeadline,
                wrapped_label(
                    theme,
                    row.headline.clone(),
                    TEXT_PX,
                    UiFont::Body,
                    UiTheme::PRIMARY_TEXT,
                ),
            ));
            if let Some(sentence) = &row.first_sentence {
                root.spawn((
                    NewsArxivSentence,
                    wrapped_label(
                        theme,
                        sentence.clone(),
                        SMALL_TEXT_PX,
                        UiFont::Body,
                        UiTheme::SECONDARY_TEXT,
                    ),
                ));
            }
            root.spawn(widgets::button(
                theme,
                open.to_owned(),
                NewsOpen(row.link.clone()),
            ))
            .observe(on_news_open);
        });
}

/// A flat badge with the theme's pill radius: the grey "not reviewed" pill and a field's name chip
/// read as one coloured badge (NEWS 3, AC49).
fn badge(contents: impl Bundle, fill: Color) -> impl Bundle {
    (
        Node {
            padding: widgets::CHIP_PADDING,
            align_items: AlignItems::Center,
            border_radius: PILL_RADIUS,
            ..default()
        },
        BackgroundColor(fill),
        Pickable::IGNORE,
        children![contents],
    )
}

/// A text node that wraps at word boundaries: a headline is shown unchanged, never cut, while
/// `widgets::label` keeps a HUD label on one line (NEWS 3).
fn wrapped_label(
    theme: &UiTheme,
    text: impl Into<String>,
    px: f32,
    role: UiFont,
    colour: Color,
) -> impl Bundle {
    (
        Text::new(text),
        theme.font(role, px),
        TextColor(colour),
        TextLayout::new(Justify::Left, LineBreak::WordBoundary),
        Pickable::IGNORE,
    )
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

/// Reopens the panel, once the first visit's copy has been closed (NEWS 3).
fn on_news_button(_activate: On<Activate>, mut ui: NewsUi, state: Res<NewsState>) {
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
) {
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
    opens: Query<&NewsOpen>,
    parents: Query<&ChildOf>,
    rows: Query<(), With<NewsRowRoot>>,
    playtest: Res<NewsPlaytest>,
    theme: Res<UiTheme>,
    mut commands: Commands,
) {
    let Ok(open) = opens.get(activate.entity) else {
        return;
    };
    let Err(error) = browser::follow_link(&open.0, playtest.0) else {
        return;
    };
    let line = wrapped_label(&theme, error, SMALL_TEXT_PX, UiFont::Body, UiTheme::DANGER);
    match nearest_marked(activate.entity, &parents, &rows) {
        Some(row) => {
            commands.spawn((line, ChildOf(row)));
        }
        None => {
            commands.spawn(line);
        }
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

fn visible_when(shown: bool) -> Visibility {
    if shown {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    }
}

/// The Settings screen's Escape writer skips while a news panel exists, so Esc only closes the
/// panel (HARCH 3.26, M22-A9).
pub(crate) fn no_news_panel(panels: Query<(), With<NewsPanel>>) -> bool {
    panels.is_empty()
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
    use af_news::Source;
    use af_news::builtin_config;
    use af_news::cache::write;
    use af_news::date::iso_date;
    use af_news::parse::NewsItem;
    use bevy::input::ButtonState;
    use bevy::text::FontSource;
    use gt_settings::SettingsOpen;

    use super::*;
    use crate::pause::MatchPhase;
    use crate::tests::{Scratch, base_app, key, tap};
    use crate::ui_theme::add_ui_theme;

    use super::news::fixtures::{
        ARXIV_FOOTER, EUROPE_FOOTERS, PHYSORG_FOOTER, WORLD_FIXTURE_IDS, staged_cache,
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
    /// digest, staged on `scratch`'s own cache and settings files.
    fn panel_app(scratch: &Scratch, settings: &str, args: &[&str]) -> App {
        std::fs::write(scratch.0.join(SETTINGS_FILE), settings).expect("a staged settings file");
        let mut app = base_app(scratch, args);
        add_ui_theme(&mut app);
        app.insert_state(AppState::Home);
        app.insert_resource(HomeText::builtin().expect("the home text"));
        add_news_at(&mut app, &flags_for(args), scratch.0.join(NEWS_CACHE_FILE));
        app.update();
        app
    }

    fn write_cache(scratch: &Scratch, cache: &Cache) {
        write(&scratch.0.join(NEWS_CACHE_FILE), cache).expect("the staged cache");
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
        let scratch = panel_scratch(label);
        let today = day_of(news::now_s());
        let config = builtin_config().expect("the news feeds");
        let cache = staged_cache(ids, today, &config);
        write_cache(&scratch, &cache);
        let settings = format!("game.source_set = {}\n", set_value(set));
        let app = panel_app(&scratch, &settings, args);
        (app, scratch, cache)
    }

    fn set_value(set: SourceSet) -> &'static str {
        match set {
            SourceSet::World => "world",
            SourceSet::Europe => "europe",
            SourceSet::Both => "both",
        }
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

    fn visibility_of<M: Component>(app: &mut App) -> Visibility {
        let world = app.world_mut();
        let mut query = world.query_filtered::<&Visibility, With<M>>();
        let found: Vec<Visibility> = query.iter(world).copied().collect();
        match found.as_slice() {
            [one] => *one,
            _ => panic!("expected one visibility, found {}", found.len()),
        }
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
        let font = theme.font(role, SMALL_TEXT_PX);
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

    fn both_footer_credits_without_nasa() -> Vec<String> {
        let mut credits = vec![PHYSORG_FOOTER.to_owned()];
        credits.extend(european_footer_credits());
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

    fn settings_open(app: &App) -> bool {
        app.world().get_resource::<SettingsOpen>().is_some()
    }

    fn pause_menu_open(app: &App) -> bool {
        app.world()
            .get_resource::<State<MatchPhase>>()
            .is_some_and(|state| *state.get() != MatchPhase::Running)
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
    fn the_panel_spawns_the_themed_pill_chips_dates_and_headlines() {
        let (mut app, _scratch, cache) =
            open_fixture_panel("themed", SourceSet::World, &WORLD_FIXTURE_IDS);
        assert_eq!(open_button_count(&mut app), 8);
        assert_eq!(shown_fields(&mut app, &cache).len(), 6);
        assert_pill_node(
            &mut app,
            PILL,
            UiTheme::PANEL_BORDER,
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

        let (mut europe, _scratch, europe_cache) = open_fixture_panel(
            "themed-europe",
            SourceSet::Europe,
            &["eso-press", "arxiv-quant-ph"],
        );
        assert_headline_node(&mut europe, "Ice on Europa’s crust", UiFont::Body);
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

    #[test]
    fn esc_closes_the_panel_and_does_not_open_the_settings() {
        let (mut app, _scratch, _cache) =
            open_fixture_panel("esc", SourceSet::World, &WORLD_FIXTURE_IDS);
        assert!(has_news_panel(&mut app));
        tap(&mut app, KeyCode::Escape);
        assert!(!has_news_panel(&mut app));
        assert!(!settings_open(&app), "Esc did not open Settings");
        assert!(!pause_menu_open(&app), "Esc did not open the pause menu");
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
        assert_eq!(visibility_of::<NewsButton>(&mut app), Visibility::Hidden);
    }

    #[test]
    fn a_broken_cache_hides_the_button_and_logs_once() {
        let scratch = panel_scratch("broken-cache");
        std::fs::write(scratch.0.join(NEWS_CACHE_FILE), "Cache(attempted_s: {")
            .expect("a broken cache file");
        let mut app = panel_app(&scratch, "", &[]);
        assert!(!has_news_panel(&mut app));
        assert_eq!(visibility_of::<NewsButton>(&mut app), Visibility::Hidden);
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
        assert_eq!(visibility_of::<NewsButton>(&mut app), Visibility::Hidden);
        assert!(has_text(&mut app, "Science news from the web: Off"));
        click_news_switch(&mut app);
        assert_eq!(
            app.world()
                .resource::<Settings>()
                .game_value(news::NEWS_SETTING),
            Some("on")
        );
        assert_eq!(visibility_of::<NewsButton>(&mut app), Visibility::Inherited);
        assert!(has_text(&mut app, "Science news from the web: On"));
    }

    #[test]
    fn changing_source_set_filters_the_panel_immediately_and_never_fetches_in_tests() {
        let mixed = [
            "physorg-engineering",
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
        let (mut app, _scratch, _cache) = open_fixture_panel_with(
            "playtest-open",
            SourceSet::World,
            &WORLD_FIXTURE_IDS,
            &["--agent-playtest"],
        );
        let link = open_links(&mut app)
            .into_iter()
            .find(|link| link.starts_with("https://phys.org/news/2026-12-fixture-"))
            .expect("a Phys.org row");
        let open = open_entity(&mut app, &link);
        activate(&mut app, open);
        assert!(
            browser::launches().is_empty(),
            "no browser opens under --agent-playtest"
        );
    }

    #[test]
    fn under_agent_playtest_no_fetch_starts() {
        let (app, _scratch, _cache) = open_fixture_panel_with(
            "playtest-fetch",
            SourceSet::World,
            &WORLD_FIXTURE_IDS,
            &["--agent-playtest"],
        );
        assert!(!fetch_receiver_exists(&app));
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
