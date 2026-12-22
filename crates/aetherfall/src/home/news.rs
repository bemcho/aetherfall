//! The news digest's app side: where its cache lives, when a feed is due, the one fetch loop with
//! its one HTTP call, the rows as plain text (NEWS 3, 5, 6) and the two Settings game rows the
//! digest reads back (NEWS 4, 6). Nothing fetches in tests.

use super::browser::{Os, browser_command};
use super::row_conditions::RowNeed;
use super::text::HomeText;
use af_cards::price::builtin_band;
use af_cards::use_row::Field;
use af_home::save::default_save_path;
use af_news::cache::{Cache, FeedRead, Shown, digest_for, merge};
use af_news::date::iso_date;
use af_news::parse::{NewsItem, checked_link, parse};
use af_news::select::Digest;
use af_news::{Feed, FetchRules, NewsConfig, NewsSources, Source, SourceSet, read_tab_items};
use bevy::prelude::{Res, ResMut};
use gt_settings::{GameChoice, GameRow, GameRows, RowConditions};
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The `gt_settings` game value of the digest's on/off switch, stored as `game.news_from_web`.
pub const NEWS_SETTING: &str = "news_from_web";
/// The `gt_settings` game value of the source set, stored as `game.source_set`.
pub const SOURCE_SETTING: &str = "source_set";

const CACHE_FILE_NAME: &str = "news-cache.ron";
const SECONDS_PER_HOUR: u64 = 3_600;
const REDIRECT_LIMIT: u32 = 3;
const HTTP_OK: u16 = 200;
/// The browser command's link checks are the same on every desktop; only its launcher differs.
const LINK_CHECK_OS: Os = Os::Linux;

/// The source set a stored `game.source_set` value names: Europe and Both by name, World for a
/// missing or unknown value (NEWS 4).
pub fn source_set(value: Option<&str>) -> SourceSet {
    match value {
        Some("europe") => SourceSet::Europe,
        Some("both") => SourceSet::Both,
        _ => SourceSet::World,
    }
}

/// Whether the web switch is on: it is off only when the stored value says so (NEWS 6).
pub fn switch_on(value: Option<&str>) -> bool {
    value != Some("off")
}

/// The source-set choices in the order the arrows cycle them, World first (NEWS 4).
const SOURCE_CHOICES: [(&str, &str); 3] = [
    ("world", "news.source.world"),
    ("europe", "news.source.europe"),
    ("both", "news.source.both"),
];
/// The web switch's choices, on first (NEWS 6).
const SWITCH_CHOICES: [(&str, &str); 2] = [("on", "news.switch.on"), ("off", "news.switch.off")];

/// The source set decides only what is fetched and shown from the web, so its row is grey while
/// the web switch is off.
const SOURCES_NEED_THE_SWITCH: RowNeed = RowNeed {
    row: SOURCE_SETTING,
    other_row: NEWS_SETTING,
    other_value: "on",
    reason_key: "news.sources_need_switch",
};

/// Registers the digest's two rows in the Settings screen's Game tab: the source set, then the
/// independent web switch (NEWS 4, 6; owner decision 2026-12-11), and what the source set needs.
/// It runs on startup, after the Home text is loaded and before any Settings screen can open.
pub fn register_news_settings(
    text: Res<HomeText>,
    mut rows: ResMut<GameRows>,
    mut conditions: ResMut<RowConditions>,
) {
    let source_row = game_row(
        &text,
        SOURCE_SETTING,
        "news.sources_label",
        &SOURCE_CHOICES,
        "world",
    );
    let switch_row = game_row(
        &text,
        NEWS_SETTING,
        "news.switch_label",
        &SWITCH_CHOICES,
        "on",
    );
    for row in [source_row, switch_row] {
        rows.register_game_row(row)
            .unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
    }
    SOURCES_NEED_THE_SWITCH.register(&text, &mut conditions);
}

/// One themed Game-tab row: `key` stores the chosen value, `label_key` names the row, and each of
/// `choices` pairs a stored value with the text key of its label.
fn game_row(
    text: &HomeText,
    key: &str,
    label_key: &str,
    choices: &[(&str, &str)],
    default: &str,
) -> GameRow {
    GameRow {
        key: key.to_owned(),
        label: text.line(label_key).to_owned(),
        choices: choices
            .iter()
            .map(|&(value, choice_label_key)| GameChoice {
                value: value.to_owned(),
                label: text.line(choice_label_key).to_owned(),
            })
            .collect(),
        default: default.to_owned(),
    }
}

/// The digest cache's file, beside the save it belongs to (NEWS 6).
pub fn cache_path_beside(save: &Path) -> PathBuf {
    save.with_file_name(CACHE_FILE_NAME)
}

/// The digest cache's file in the user's data folder, beside the home save (NEWS 6).
pub fn default_cache_path() -> PathBuf {
    cache_path_beside(&default_save_path())
}

/// The current Unix time in whole seconds; 0 when the clock stands before 1970.
pub fn now_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// The active feeds the 24-hour rule lets fetch now, in file order: one with no attempt yet, or
/// one whose last attempt (failed or not) is at least `every_hours` old. An attempt stamped in
/// the future is not due, whatever the clock did (NEWS 6).
pub fn due_feeds(config: &NewsConfig, set: SourceSet, cache: &Cache, now_s: u64) -> Vec<Feed> {
    let interval_s = u64::from(config.fetch.every_hours) * SECONDS_PER_HOUR;
    let due = |feed: &&Feed| {
        let attempted_s = cache.attempted_s.get(&feed.id).copied();
        is_due(attempted_s, now_s, interval_s)
    };
    config
        .enabled_feeds(&NewsSources::from_set(set, config))
        .filter(due)
        .cloned()
        .collect()
}

/// Whether a feed with `attempted_s` as its last attempt may fetch at `now_s`.
fn is_due(attempted_s: Option<u64>, now_s: u64, interval_s: u64) -> bool {
    match attempted_s {
        None => true,
        Some(attempted_s) if attempted_s > now_s => false,
        Some(attempted_s) => now_s - attempted_s >= interval_s,
    }
}

/// Visits `feeds` in file order, one at a time: every request after the first waits `gap` first,
/// and `keep_going` is asked once the wait is over and before every request, so a stop keeps the
/// visits so far and makes no reservation for the rest (NEWS 6).
pub fn for_each_due(
    feeds: &[Feed],
    gap: Duration,
    mut wait: impl FnMut(Duration),
    keep_going: impl Fn() -> bool,
    mut visit: impl FnMut(&Feed),
) {
    for (index, feed) in feeds.iter().enumerate() {
        if index > 0 {
            wait(gap);
        }
        if !keep_going() {
            return;
        }
        visit(feed);
    }
}

/// What one fetch run read: the feeds parsed without error, the feeds attempted, the failures by
/// feed ID, and the cache as the run left it (NEWS 6).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FetchOutcome {
    pub read: usize,
    pub total: usize,
    pub failures: Vec<(String, String)>,
    pub cache: Cache,
}

/// Fetches every due feed of `set`, one at a time. Each attempt is written before its request,
/// and each result is merged and written at once; a failed cache write ends the run with its
/// error and no further request (NEWS 6). The clock, the wait, the stop switch, the request and
/// the cache write are injected, so a test fakes every effect and never touches the network.
#[expect(
    clippy::too_many_arguments,
    reason = "each effect of the fetch is injected as its own function, so a test fakes every one"
)]
pub fn refresh(
    config: &NewsConfig,
    set: SourceSet,
    cache: Cache,
    clock: impl Fn() -> u64,
    wait: impl FnMut(Duration),
    keep_going: impl Fn() -> bool,
    request: impl FnMut(&Feed) -> Result<String, String>,
    write: impl FnMut(&Cache) -> Result<(), String>,
) -> Result<FetchOutcome, String> {
    let due = due_feeds(config, set, &cache, clock());
    let gap = Duration::from_millis(u64::from(config.fetch.gap_ms));
    let mut batch = FetchBatch {
        config,
        abbreviations: builtin_band().text.abbreviations,
        cache,
        clock,
        request,
        write,
        read: 0,
        total: 0,
        failures: Vec::new(),
        error: None,
    };
    let stopped = Cell::new(false);
    for_each_due(
        &due,
        gap,
        wait,
        || !stopped.get() && keep_going(),
        |feed| {
            if !batch.visit(feed) {
                stopped.set(true);
            }
        },
    );
    batch.finish()
}

/// A cache with nothing in it: what stands in the batch's place while a merge takes ownership.
pub(crate) fn empty_cache() -> Cache {
    Cache {
        attempted_s: BTreeMap::new(),
        fetched_s: BTreeMap::new(),
        items: Vec::new(),
        tab_items: BTreeMap::new(),
    }
}

/// One fetch run's state: the cache it owns, its counts, its failures and its first cache error.
struct FetchBatch<'a, C, R, W> {
    config: &'a NewsConfig,
    abbreviations: Vec<String>,
    cache: Cache,
    clock: C,
    request: R,
    write: W,
    read: usize,
    total: usize,
    failures: Vec<(String, String)>,
    error: Option<String>,
}

impl<C, R, W> FetchBatch<'_, C, R, W>
where
    C: Fn() -> u64,
    R: FnMut(&Feed) -> Result<String, String>,
    W: FnMut(&Cache) -> Result<(), String>,
{
    /// Fetches `feed`: reserves its attempt on disk, asks the request, parses and merges the body
    /// and writes the merged cache. Returns whether the run may go on.
    fn visit(&mut self, feed: &Feed) -> bool {
        self.total += 1;
        if let Err(error) = self.reserve(feed) {
            self.error = Some(error);
            return false;
        }
        let body = (self.request)(feed);
        let result = body.and_then(|body| {
            let items = parse(feed, &body, self.config, &self.abbreviations)?;
            let tabs = read_tab_items(feed, &body, self.config)?;
            Ok((items, tabs))
        });
        match &result {
            Ok(_) => self.read += 1,
            Err(error) => self.failures.push((feed.id.clone(), error.clone())),
        }
        // `merge` takes the cache by value; the merged one is put back once it is written.
        let cache = std::mem::replace(&mut self.cache, empty_cache());
        let fetched: FeedRead = (feed.id.clone(), result);
        let merged = merge(cache, &[fetched], (self.clock)(), &self.config.select);
        if let Err(error) = (self.write)(&merged) {
            self.error = Some(error);
            return false;
        }
        self.cache = merged;
        true
    }

    /// Writes `feed`'s attempt before its request; a failed write puts the previous stamp back
    /// and is the error, so the request is never made (NEWS 6).
    fn reserve(&mut self, feed: &Feed) -> Result<(), String> {
        let previous = self
            .cache
            .attempted_s
            .insert(feed.id.clone(), (self.clock)());
        match (self.write)(&self.cache) {
            Ok(()) => Ok(()),
            Err(error) => {
                self.restore(feed, previous);
                Err(error)
            }
        }
    }

    /// Puts `feed`'s attempt stamp back to `previous`.
    fn restore(&mut self, feed: &Feed, previous: Option<u64>) {
        match previous {
            Some(attempted_s) => self.cache.attempted_s.insert(feed.id.clone(), attempted_s),
            None => self.cache.attempted_s.remove(&feed.id),
        };
    }

    /// The run's outcome, or the cache write error that stopped it.
    fn finish(self) -> Result<FetchOutcome, String> {
        let FetchBatch {
            cache,
            read,
            total,
            failures,
            error,
            ..
        } = self;
        match error {
            Some(error) => Err(error),
            None => Ok(FetchOutcome {
                read,
                total,
                failures,
                cache,
            }),
        }
    }
}

/// The game's User-Agent: its name and version, and nothing about the player (NEWS 6).
pub fn user_agent() -> String {
    format!("Aetherfall/{}", env!("CARGO_PKG_VERSION"))
}

/// One HTTP agent for a fetch run: HTTPS only (redirects included), a global `timeout_ms`, three
/// redirects at most, the game's User-Agent, and no cookie store (no cookies feature, NEWS 6).
pub fn http_agent(rules: &FetchRules) -> ureq::Agent {
    let name = user_agent();
    ureq::Agent::config_builder()
        .tls_config(tls_with_ring())
        .https_only(true)
        .max_redirects(REDIRECT_LIMIT)
        .timeout_global(Some(Duration::from_millis(u64::from(rules.timeout_ms))))
        .user_agent(name.as_str())
        .http_status_as_error(false)
        .build()
        .new_agent()
}

/// TLS through rustls with the ring provider, so no C crypto library is built (owner 2026-12-13).
#[expect(
    deprecated,
    reason = "ring lacks post-quantum key exchange; public feed reads do not need it, and ring avoids the C crypto build (owner 2026-12-13)"
)]
fn tls_with_ring() -> ureq::tls::TlsConfig {
    let ring = Arc::new(rustls::crypto::ring::default_provider());
    ureq::tls::TlsConfig::builder()
        .unversioned_rustls_crypto_provider(ring)
        .build()
}

/// The one network call: the body of `url`, at most `max_feed_bytes`, or why it could not be
/// read. A status other than 200 is an error naming the URL and the code (NEWS 6).
pub fn http_get(agent: &ureq::Agent, url: &str, rules: &FetchRules) -> Result<String, String> {
    let call = agent.get(url).call();
    let mut response = call.map_err(|error| format!("{url}: {error}"))?;
    let status = response.status().as_u16();
    if status != HTTP_OK {
        return Err(format!("{url}: HTTP {status}"));
    }
    response
        .body_mut()
        .with_config()
        .limit(u64::from(rules.max_feed_bytes))
        .read_to_string()
        .map_err(|error| format!("{url}: {error}"))
}

/// The digest `set` may show on `today`, or `None` when it has nothing to show. Every row's feed
/// and link is checked again first, so a link the feed no longer allows, or the browser refuses,
/// is left out of the selection and the footer alike (NEWS 6).
pub fn shown_for(cache: &Cache, today: u32, set: SourceSet, config: &NewsConfig) -> Option<Shown> {
    let items = cache
        .items
        .iter()
        .filter(|item| link_still_opens(item, config))
        .cloned()
        .collect();
    let revalidated = Cache {
        attempted_s: cache.attempted_s.clone(),
        fetched_s: cache.fetched_s.clone(),
        items,
        tab_items: BTreeMap::new(),
    };
    digest_for(
        &revalidated,
        today,
        &NewsSources::from_set(set, config),
        config,
    )
}

/// Whether an item still belongs to its feed (so its source has a credit row), that feed still
/// allows its link, and the browser command would open it. An older or edited cache that fails
/// any of these drops the item instead of breaking the panel.
fn link_still_opens(item: &NewsItem, config: &NewsConfig) -> bool {
    let Some(feed) = config.feed(&item.feed) else {
        return false;
    };
    item.source == feed.source
        && config.credits.contains_key(&item.source)
        && checked_link(feed, &item.link, config).is_some()
        && browser_command(&item.link, LINK_CHECK_OS).is_ok()
}

/// One row of the panel, as the plain text the panel draws (NEWS 3).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct NewsRowView {
    pub field: Field,
    pub chip: String,
    pub source: String,
    pub date: String,
    pub headline: String,
    pub first_sentence: Option<String>,
    pub link: String,
}

/// The panel's whole text: its title and grey pill, the rows, the quiet-week and age lines, the
/// active set's footer credits, and the privacy line (NEWS 3, 6).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct NewsView {
    pub title: String,
    pub pill: String,
    pub rows: Vec<NewsRowView>,
    pub quiet: Option<String>,
    pub age: Option<String>,
    pub footer: Vec<String>,
    pub privacy: String,
    pub close: String,
    pub open: String,
}

/// The panel's text for `shown` in `set`: headlines exactly as published, arXiv's first sentence
/// only on its rows, the set's credits in data order (NASA only when a NASA row shows), and the
/// authored labels from `text` (NEWS 3, 4).
pub fn news_view(shown: &Shown, set: SourceSet, config: &NewsConfig, text: &HomeText) -> NewsView {
    let rows = shown
        .digest
        .rows
        .iter()
        .map(|row| row_view(row, config, text))
        .collect();
    NewsView {
        title: text.line("news.title").to_owned(),
        pill: text.line("news.pill").to_owned(),
        rows,
        quiet: shown
            .digest
            .quiet
            .then(|| text.line("news.quiet").to_owned()),
        age: age_line(shown.age_days, text),
        footer: footer_credits(set, &shown.digest, config),
        privacy: text.line("news.privacy").to_owned(),
        close: text.line("news.close").to_owned(),
        open: text.line("news.open").to_owned(),
    }
}

/// The switch's state on the tree wall: "Science news from the web: On" or ": Off" (NEWS 6).
pub fn switch_label(on: bool, text: &HomeText) -> String {
    let key = if on {
        "news.switch_on"
    } else {
        "news.switch_off"
    };
    text.line(key).to_owned()
}

/// One digest row as the panel shows it; the headline and the link are unchanged.
fn row_view(row: &NewsItem, config: &NewsConfig, text: &HomeText) -> NewsRowView {
    NewsRowView {
        field: row.field,
        chip: text.line(field_name_key(row.field)).to_owned(),
        source: config.credits[&row.source].row.clone(),
        date: iso_date(row.day),
        headline: row.title.clone(),
        first_sentence: arxiv_sentence(row),
        link: row.link.clone(),
    }
}

/// An arXiv item's first sentence; no other feed's item carries one (NEWS 3).
fn arxiv_sentence(row: &NewsItem) -> Option<String> {
    match row.source {
        Source::Arxiv => row.first_sentence.clone(),
        _ => None,
    }
}

/// The text key of a field's name in words (NEWS 4).
fn field_name_key(field: Field) -> &'static str {
    match field {
        Field::ENG => "news.field.ENG",
        Field::MAT => "news.field.MAT",
        Field::PHY => "news.field.PHY",
        Field::COM => "news.field.COM",
        Field::BIO => "news.field.BIO",
        Field::PLA => "news.field.PLA",
    }
}

/// The "From N days ago" line: none for today, the singular form for one day, the counted form
/// from two on (NEWS 3).
fn age_line(age_days: u32, text: &HomeText) -> Option<String> {
    match age_days {
        0 => None,
        1 => Some(text.line("news.age_one").to_owned()),
        days => Some(text.line("news.age").replace("{n}", &days.to_string())),
    }
}

/// The active set's footer credits in feed-file order, each source once; NASA's credit only when
/// a NASA row is shown (NEWS 3).
fn footer_credits(set: SourceSet, digest: &Digest, config: &NewsConfig) -> Vec<String> {
    let nasa_shown = digest.rows.iter().any(|row| row.source == Source::Nasa);
    let mut credited = BTreeSet::new();
    let mut footer = Vec::new();
    for feed in config.enabled_feeds(&NewsSources::from_set(set, config)) {
        let source = feed.source;
        let worth_crediting = source != Source::Nasa || nasa_shown;
        if worth_crediting && credited.insert(source) {
            footer.push(config.credits[&source].footer.clone());
        }
    }
    footer
}

/// The feed files the app tests stage and the caches `af-news stage` writes from them, shared by
/// `news_panel`'s tests (M22 Task 8).
#[cfg(test)]
pub(crate) mod fixtures {
    use super::*;

    /// 2026-12-11, the day the tests stage their cache to.
    pub(crate) const T: u32 = 20_798;
    pub(crate) const DAY_S: u64 = 86_400;

    /// Every feed file the tests stage, by the file stem its feed ID is.
    pub(crate) const FIXTURES: [(&str, &str); 13] = [
        (
            "physorg-materials",
            include_str!("../../../af_news/tests/fixtures/physorg-materials.xml"),
        ),
        (
            "physorg-physics",
            include_str!("../../../af_news/tests/fixtures/physorg-physics.xml"),
        ),
        (
            "physorg-biology",
            include_str!("../../../af_news/tests/fixtures/physorg-biology.xml"),
        ),
        (
            "physorg-space",
            include_str!("../../../af_news/tests/fixtures/physorg-space.xml"),
        ),
        (
            "arxiv-quant-ph",
            include_str!("../../../af_news/tests/fixtures/arxiv-quant-ph.xml"),
        ),
        (
            "nasa-science",
            include_str!("../../../af_news/tests/fixtures/nasa-science.xml"),
        ),
        (
            "hackernews",
            include_str!("../../../af_news/tests/fixtures/hackernews.xml"),
        ),
        (
            "eso-press",
            include_str!("../../../af_news/tests/fixtures/eso-press.xml"),
        ),
        (
            "esa-webb",
            include_str!("../../../af_news/tests/fixtures/esa-webb.xml"),
        ),
        (
            "esa-hubble",
            include_str!("../../../af_news/tests/fixtures/esa-hubble.xml"),
        ),
        (
            "horizon",
            include_str!("../../../af_news/tests/fixtures/horizon.xml"),
        ),
        (
            "cordis",
            include_str!("../../../af_news/tests/fixtures/cordis.xml"),
        ),
        (
            "jrc",
            include_str!("../../../af_news/tests/fixtures/jrc.xml"),
        ),
    ];

    /// The seven World feeds the `home-news` walk stages.
    pub(crate) const WORLD_FIXTURE_IDS: [&str; 7] = [
        "physorg-materials",
        "physorg-physics",
        "physorg-biology",
        "physorg-space",
        "arxiv-quant-ph",
        "nasa-science",
        "hackernews",
    ];

    /// A European digest's feeds: arXiv plus the six European sources.
    pub(crate) const EUROPE_FIXTURE_IDS: [&str; 7] = [
        "arxiv-quant-ph",
        "eso-press",
        "esa-webb",
        "esa-hubble",
        "horizon",
        "cordis",
        "jrc",
    ];

    pub(crate) const ARXIV_FOOTER: &str =
        "Thank you to arXiv for use of its open access interoperability.";
    pub(crate) const PHYSORG_FOOTER: &str = "News: Phys.org";
    pub(crate) const NASA_FOOTER: &str = "News: NASA (public domain)";
    pub(crate) const HACKER_NEWS_FOOTER: &str = "Headlines: Hacker News";
    /// The six European footer credits, in the spec table's order (NEWS 4).
    pub(crate) const EUROPE_FOOTERS: [&str; 6] = [
        "Source: ESO (CC BY 4.0)",
        "ESA/Webb (CC BY 4.0)",
        "ESA/Hubble (CC BY 4.0)",
        "Horizon, the EU Research and Innovation Magazine (CC BY 4.0)",
        "CORDIS, (c) European Union, CC BY 4.0",
        "European Commission, Joint Research Centre (CC BY 4.0)",
    ];

    pub(crate) fn t_s() -> u64 {
        u64::from(T) * DAY_S
    }

    /// `id`'s fixture feed file.
    pub(crate) fn fixture_text(id: &str) -> &'static str {
        let fixture = FIXTURES.iter().find(|fixture| fixture.0 == id);
        fixture.expect("a staged feed").1
    }

    /// The cache `af-news stage` writes for `ids`: every feed attempted and fetched on `day`, and
    /// every item restaged so the newest is `day`.
    pub(crate) fn staged_cache(ids: &[&str], day: u32, config: &NewsConfig) -> Cache {
        let abbreviations = builtin_band().text.abbreviations;
        let mut cache = empty_cache();
        for id in ids {
            let feed = config.feed(id).expect("a staged feed");
            let xml = fixture_text(id);
            let parsed = parse(feed, xml, config, &abbreviations);
            cache.items.extend(parsed.expect("a fixture feed"));
            let tabs = read_tab_items(feed, xml, config).expect("a fixture feed");
            cache.tab_items.insert(feed.id.clone(), tabs);
            cache
                .fetched_s
                .insert(feed.id.clone(), u64::from(day) * DAY_S);
        }
        cache.attempted_s.clone_from(&cache.fetched_s);
        cache.restage(day);
        cache
    }

    /// A cache whose every item's feed was fetched at `t_s()`.
    pub(crate) fn cache_of(items: Vec<NewsItem>) -> Cache {
        let times: BTreeMap<String, u64> = items
            .iter()
            .map(|item| (item.feed.clone(), t_s()))
            .collect();
        Cache {
            attempted_s: times.clone(),
            fetched_s: times,
            items,
            tab_items: BTreeMap::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use af_news::builtin_config;
    use af_news::cache::{read, write};
    use bevy::ecs::message::MessageCursor;
    use bevy::prelude::*;
    use bevy::text::FontSource;
    use bevy::ui::InteractionDisabled;
    use gt_settings::{OpenSettings, ScreenStyle, Settings, SettingsChanged};
    use std::collections::BTreeMap;

    use super::fixtures::*;
    use crate::home::add_news_settings;
    use crate::tests::{Scratch, base_app};
    use crate::ui_feedback::fixtures::{press, release, ui_app_with, ui_tap};
    use crate::ui_theme::{UiTheme, add_ui_theme};

    /// Three World feeds in file order, for the fetch-order tests.
    const MATERIALS_PHYSICS_BIOLOGY: [&str; 3] =
        ["physorg-materials", "physorg-physics", "physorg-biology"];

    /// The builtin config with only `ids` left, so a fetch test reads a few feeds in file order.
    fn clipped(ids: &[&str]) -> NewsConfig {
        let mut config = builtin_config().unwrap();
        config.feeds.retain(|feed| ids.contains(&feed.id.as_str()));
        config
    }

    /// A cache holding nothing but `id`'s last attempt, made at `attempted_s`.
    fn attempted(id: &str, attempted_s: u64) -> Cache {
        Cache {
            attempted_s: BTreeMap::from([(id.to_string(), attempted_s)]),
            ..empty_cache()
        }
    }

    fn is_printable_ascii(text: &str) -> bool {
        text.chars()
            .all(|character| character.is_ascii() && !character.is_control())
    }

    /// Every shown row credits its source as the feed data does and shows the published headline
    /// and link unchanged (NEWS 3, 8 #1).
    fn assert_each_row_credit(shown: &Shown, view: &NewsView, config: &NewsConfig) {
        assert_eq!(view.rows.len(), shown.digest.rows.len());
        for (row, source_row) in view.rows.iter().zip(&shown.digest.rows) {
            assert_eq!(row.source, config.credits[&source_row.source].row);
            assert_eq!(row.headline, source_row.title);
            assert_eq!(row.link, source_row.link);
        }
    }

    #[test]
    fn the_switch_is_on_unless_the_setting_says_off() {
        assert!(switch_on(None));
        assert!(switch_on(Some("on")));
        assert!(!switch_on(Some("off")));
        assert!(switch_on(Some("?")));
    }

    #[test]
    fn the_cache_sits_beside_the_save() {
        assert_eq!(
            cache_path_beside(Path::new("/d/aetherfall/home/save.ron")),
            PathBuf::from("/d/aetherfall/home/news-cache.ron")
        );
        assert_eq!(
            cache_path_beside(Path::new("aetherfall-home-save.ron")),
            PathBuf::from("news-cache.ron")
        );
    }

    #[test]
    fn a_feed_is_due_after_24_hours_even_if_its_last_attempt_failed() {
        let config = builtin_config().unwrap();
        let due_at = |cache: &Cache, set: SourceSet, now_s: u64, id: &str| {
            let due = due_feeds(&config, set, cache, now_s);
            due.iter().any(|feed| feed.id == id)
        };
        const MATERIALS: &str = "physorg-materials";
        const ARXIV: &str = "arxiv-quant-ph";
        const ESO: &str = "eso-press";

        let materials = attempted(MATERIALS, t_s());
        assert!(!due_at(
            &materials,
            SourceSet::World,
            t_s() + DAY_S - 1,
            MATERIALS
        ));
        assert!(due_at(
            &materials,
            SourceSet::World,
            t_s() + DAY_S,
            MATERIALS
        ));
        assert!(
            !due_at(&materials, SourceSet::World, t_s() - 1, MATERIALS),
            "an attempt later than the clock is not due"
        );

        let folder = std::env::temp_dir().join("aetherfall-news-feed-due");
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join(CACHE_FILE_NAME);
        write(&path, &materials).unwrap();
        let loaded = read(&path).unwrap().expect("the cache just written");
        let _ = std::fs::remove_dir_all(&folder);
        assert!(
            due_at(&loaded, SourceSet::World, t_s() + DAY_S, MATERIALS),
            "the attempt survives the cache file"
        );

        let arxiv = attempted(ARXIV, t_s());
        assert!(!due_at(&arxiv, SourceSet::World, t_s(), ARXIV));
        for set in [SourceSet::Europe, SourceSet::Both] {
            assert!(!due_at(&arxiv, set, t_s(), ARXIV), "{set:?}");
            assert!(due_at(&arxiv, set, t_s(), ESO), "{set:?}");
        }
    }

    #[test]
    fn fetch_fills_tab_items_for_a_built_in_feed() {
        const ARXIV: &str = "arxiv-quant-ph";
        let config = clipped(&[ARXIV]);
        let outcome = refresh(
            &config,
            SourceSet::World,
            empty_cache(),
            t_s,
            |_| {},
            || true,
            |feed| Ok(fixture_text(&feed.id).to_string()),
            |_| Ok(()),
        )
        .unwrap();
        assert_eq!(outcome.read, 1);
        let items = &outcome.cache.tab_items[ARXIV];
        assert_eq!(items.len(), 2);
        for item in items {
            assert_eq!(item.feed, ARXIV);
            assert!(item.extract.as_deref().is_some_and(|text| !text.is_empty()));
        }
    }

    #[test]
    fn a_failed_reservation_never_sends_a_request() {
        let config = clipped(&["physorg-materials", "physorg-physics"]);
        let mut requested = Vec::new();
        let result = refresh(
            &config,
            SourceSet::World,
            empty_cache(),
            t_s,
            |_gap| {},
            || true,
            |feed| {
                requested.push(feed.id.clone());
                Ok(fixture_text(&feed.id).to_string())
            },
            |_cache| Err("cannot write news-cache.ron: no space".to_string()),
        );
        assert_eq!(
            result,
            Err("cannot write news-cache.ron: no space".to_string())
        );
        assert!(requested.is_empty(), "{requested:?}");
    }

    #[test]
    fn visits_go_in_file_order_one_at_a_time_with_the_gap_between() {
        let config = clipped(&MATERIALS_PHYSICS_BIOLOGY);
        let mut asked = Vec::new();
        let mut waits = Vec::new();
        let outcome = refresh(
            &config,
            SourceSet::World,
            empty_cache(),
            t_s,
            |gap| waits.push(gap),
            || true,
            |feed| {
                asked.push(feed.url.clone());
                Ok(fixture_text(&feed.id).to_string())
            },
            |_cache| Ok(()),
        )
        .unwrap();
        let urls: Vec<String> = config
            .enabled_feeds(&NewsSources::from_set(SourceSet::World, &config))
            .map(|feed| feed.url.clone())
            .collect();
        assert_eq!(asked, urls);
        assert_eq!(
            waits,
            [Duration::from_secs(3), Duration::from_secs(3)],
            "one gap between each two requests"
        );
        assert_eq!((outcome.read, outcome.total), (3, 3));
        assert!(outcome.failures.is_empty(), "{:?}", outcome.failures);
    }

    #[test]
    fn the_loop_stops_before_the_next_request_when_told() {
        let config = clipped(&MATERIALS_PHYSICS_BIOLOGY);
        let calls = Cell::new(0_usize);
        let mut asked = Vec::new();
        let outcome = refresh(
            &config,
            SourceSet::World,
            empty_cache(),
            t_s,
            |_gap| {},
            || {
                let before = calls.get();
                calls.set(before + 1);
                before == 0
            },
            |feed| {
                asked.push(feed.id.clone());
                Ok(fixture_text(&feed.id).to_string())
            },
            |_cache| Ok(()),
        )
        .unwrap();
        assert_eq!(asked, ["physorg-materials"]);
        assert_eq!((outcome.read, outcome.total), (1, 1));
    }

    #[test]
    fn one_failing_feed_does_not_stop_the_others() {
        let config = clipped(&WORLD_FIXTURE_IDS);
        let outcome = refresh(
            &config,
            SourceSet::World,
            empty_cache(),
            t_s,
            |_gap| {},
            || true,
            |feed| {
                if feed.id == "physorg-physics" {
                    Err("timeout".to_string())
                } else {
                    Ok(fixture_text(&feed.id).to_string())
                }
            },
            |_cache| Ok(()),
        )
        .unwrap();

        assert_eq!(outcome.read, 6);
        assert_eq!(outcome.total, 7);
        assert_eq!(
            outcome.failures,
            [("physorg-physics".to_string(), "timeout".to_string())]
        );
        let kept = outcome
            .cache
            .items
            .iter()
            .any(|item| item.feed == "physorg-physics");
        assert!(!kept, "a failed feed keeps no items of its own");
        assert_eq!(outcome.cache.attempted_s["physorg-physics"], t_s());
    }

    #[test]
    fn the_user_agent_names_the_game_and_its_version_only() {
        assert_eq!(
            user_agent(),
            format!("Aetherfall/{}", env!("CARGO_PKG_VERSION"))
        );
    }

    #[test]
    fn items_whose_link_the_browser_refuses_are_not_shown() {
        let config = builtin_config().unwrap();
        let refused = NewsItem {
            feed: "physorg-materials".to_string(),
            source: Source::PhysOrg,
            field: Field::MAT,
            title: "A materials headline".to_string(),
            link: "https://phys.org/news/a&b.html".to_string(),
            day: T,
            first_sentence: None,
        };
        let opens = NewsItem {
            feed: "physorg-physics".to_string(),
            field: Field::PHY,
            title: "A physics headline".to_string(),
            link: "https://phys.org/news/2026-12-a.html".to_string(),
            ..refused.clone()
        };

        let cache = cache_of(vec![refused.clone(), opens.clone()]);
        let shown = shown_for(&cache, T, SourceSet::World, &config).expect("one row still opens");
        assert_eq!(shown.digest.rows, [opens]);

        let only_refused = cache_of(vec![refused]);
        assert_eq!(shown_for(&only_refused, T, SourceSet::World, &config), None);
    }

    #[test]
    fn the_view_has_the_pill_rows_credits_and_privacy_line() {
        let config = builtin_config().unwrap();
        let text = HomeText::builtin().unwrap();
        let cache = staged_cache(&WORLD_FIXTURE_IDS, T, &config);
        let shown = shown_for(&cache, T, SourceSet::World, &config).expect("a World digest");
        let view = news_view(&shown, SourceSet::World, &config, &text);

        assert_eq!(
            view.pill,
            "In the news. Not reviewed by the Aetherfall team."
        );
        assert_eq!(view.rows.len(), 8);
        for row in view
            .rows
            .iter()
            .filter(|row| row.link.starts_with("https://phys.org/"))
        {
            assert_eq!(row.source, "Phys.org");
        }
        for row in view.rows.iter().filter(|row| {
            row.link
                .starts_with("https://news.ycombinator.com/item?id=")
        }) {
            assert_eq!(row.source, config.credits[&Source::HackerNews].row);
        }
        assert_eq!(view.footer[0], PHYSORG_FOOTER);
        assert_eq!(view.footer[1], ARXIV_FOOTER);
        assert_eq!(
            view.footer.last().map(String::as_str),
            Some(HACKER_NEWS_FOOTER)
        );
        let nasa_shown = shown
            .digest
            .rows
            .iter()
            .any(|row| row.source == Source::Nasa);
        let nasa_credited = view.footer.iter().any(|line| line == NASA_FOOTER);
        assert_eq!(nasa_credited, nasa_shown);

        let labels = [
            &view.title,
            &view.pill,
            &view.privacy,
            &view.close,
            &view.open,
        ];
        for label in labels {
            assert!(is_printable_ascii(label), "{label}");
        }
        for row in &view.rows {
            // Headlines stay as the feed wrote them, typographic punctuation included (NEWS 5.2).
            for line in [&row.chip, &row.source, &row.date] {
                assert!(is_printable_ascii(line), "{line}");
            }
            assert!(row.link.starts_with("https://"), "{}", row.link);
        }
        for credit in &view.footer {
            assert!(is_printable_ascii(credit), "{credit}");
        }
    }

    #[test]
    fn the_age_line_reads_from_n_days_ago() {
        let config = builtin_config().unwrap();
        let text = HomeText::builtin().unwrap();
        let cache = staged_cache(&WORLD_FIXTURE_IDS, T, &config);
        let age_at = |days: u32| {
            let shown = shown_for(&cache, T + days, SourceSet::World, &config).expect("a digest");
            news_view(&shown, SourceSet::World, &config, &text).age
        };

        assert_eq!(age_at(0), None);
        assert_eq!(age_at(1).as_deref(), Some("From 1 day ago"));
        assert_eq!(age_at(3).as_deref(), Some("From 3 days ago"));
    }

    #[test]
    fn footer_credits_follow_the_set_without_duplicate_arxiv_or_inactive_sources() {
        let config = builtin_config().unwrap();
        let text = HomeText::builtin().unwrap();

        let world_cache = staged_cache(&WORLD_FIXTURE_IDS, T, &config);
        let world_shown = shown_for(&world_cache, T, SourceSet::World, &config).expect("a digest");
        let world = news_view(&world_shown, SourceSet::World, &config, &text);
        let nasa_shown = world_shown
            .digest
            .rows
            .iter()
            .any(|row| row.source == Source::Nasa);
        let mut expected = vec![PHYSORG_FOOTER.to_string(), ARXIV_FOOTER.to_string()];
        if nasa_shown {
            expected.push(NASA_FOOTER.to_string());
        }
        expected.push(HACKER_NEWS_FOOTER.to_string());
        assert_eq!(world.footer, expected);
        for credit in EUROPE_FOOTERS {
            assert!(!world.footer.iter().any(|line| line == credit), "{credit}");
        }
        assert_each_row_credit(&world_shown, &world, &config);

        let europe_cache = staged_cache(&EUROPE_FIXTURE_IDS, T, &config);
        let europe_shown =
            shown_for(&europe_cache, T, SourceSet::Europe, &config).expect("a European digest");
        let europe = news_view(&europe_shown, SourceSet::Europe, &config, &text);
        let mut expected = vec![ARXIV_FOOTER.to_string()];
        expected.extend(EUROPE_FOOTERS.map(str::to_string));
        assert_eq!(europe.footer, expected);
        let world_credits = [PHYSORG_FOOTER, NASA_FOOTER, HACKER_NEWS_FOOTER];
        for credit in world_credits {
            assert!(!europe.footer.iter().any(|line| line == credit), "{credit}");
        }
        assert_eq!(
            europe
                .footer
                .iter()
                .filter(|line| *line == ARXIV_FOOTER)
                .count(),
            1
        );
        assert_each_row_credit(&europe_shown, &europe, &config);

        let both_shown = shown_for(&world_cache, T, SourceSet::Both, &config).expect("a digest");
        let both = news_view(&both_shown, SourceSet::Both, &config, &text);
        let mut expected = vec![PHYSORG_FOOTER.to_string(), ARXIV_FOOTER.to_string()];
        if nasa_shown {
            expected.push(NASA_FOOTER.to_string());
        }
        expected.push(HACKER_NEWS_FOOTER.to_string());
        expected.extend(EUROPE_FOOTERS.map(str::to_string));
        assert_eq!(both.footer, expected);
        assert_eq!(
            both.footer
                .iter()
                .filter(|line| *line == ARXIV_FOOTER)
                .count(),
            1
        );
    }

    /// The Game tab's own name.
    const GAME_TAB_LABEL: &str = "Game";
    /// The source row's label in the Game tab, as the Home text words it (NEWS 4).
    const SOURCES_LABEL: &str = "Science news sources";
    /// The web switch row's label in the Game tab (NEWS 6).
    const SWITCH_LABEL: &str = "Science news from the web";
    /// The line the grey source row shows, as the Home text words it.
    const SOURCES_REASON: &str = "Only with science news on";
    /// The Game tab's two action rows.
    const APPLY_LABEL: &str = "Apply";
    const BACK_LABEL: &str = "Back";
    /// The tabs on the game's screen: Display, Audio, Graphics, Controls, then Game.
    const VISIBLE_TAB_COUNT: usize = 5;
    /// The most arrow presses a keyboard walk from one Game-tab row to another may take. It bounds
    /// the walk rather than counting the tab's rows, because other modules add rows to the tab (the
    /// Clouds row sits between the news rows and Apply), and the news tests find their rows by
    /// label, not by position.
    const ARROW_PRESS_LIMIT: usize = 8;
    /// The source set's three choices, so an arrow reaches any of them in two presses.
    const SOURCE_CHOICE_COUNT: usize = 3;
    /// The template's settings file, the one the fixture hands to `--settings`.
    const SETTINGS_FILE: &str = "settings.txt";
    /// A staged home save: no Settings write may touch it (HARCH 1.9 keeps the digest out of saves).
    const SAVE_FILE: &str = "save.ron";
    const SAVE_FIXTURE: &str = "(home_save: staged)\n";
    /// A Game-tab row another module adds after the news rows, as the Clouds row does.
    const ANOTHER_ROW_LABEL: &str = "Another module's row";

    /// Counts the writes the Settings screen's Apply makes, so a test can wait for one and check
    /// it happened.
    #[derive(Resource, Default)]
    struct SettingsChangeLog {
        cursor: MessageCursor<SettingsChanged>,
        since_drain: usize,
    }

    // The running test's name, so two tests that use the settings fixture never share a folder.
    fn test_name() -> String {
        std::thread::current()
            .name()
            .unwrap_or("news-settings")
            .to_owned()
    }

    /// A scratch folder with a staged home save that Settings may not change.
    fn news_settings_scratch() -> Scratch {
        let scratch = Scratch::new(&format!("news-settings-{}", test_name()));
        std::fs::write(scratch.0.join(SAVE_FILE), SAVE_FIXTURE).expect("a staged home save");
        scratch
    }

    /// The scratch settings fixture with `contents` already in the settings file.
    fn news_settings_scratch_with(contents: &str) -> Scratch {
        let scratch = news_settings_scratch();
        std::fs::write(scratch.0.join(SETTINGS_FILE), contents).expect("a staged settings file");
        scratch
    }

    /// The staged home save's bytes, which every news Settings write must leave as they were.
    fn save_bytes(scratch: &Scratch) -> Vec<u8> {
        std::fs::read(scratch.0.join(SAVE_FILE)).expect("the staged home save")
    }

    fn original_save_fixture_bytes() -> Vec<u8> {
        SAVE_FIXTURE.as_bytes().to_vec()
    }

    /// The app tests' headless Settings app: `base_app` with the one UiTheme, the Home text
    /// resource and the real registration system, all in place before the first update.
    fn news_settings_app(scratch: &Scratch) -> App {
        let mut app = base_app(scratch, &[]);
        add_ui_theme(&mut app);
        add_news_settings(&mut app, HomeText::builtin().expect("the home text"));
        watch_settings_changes(&mut app);
        app
    }

    /// The pointer fixture: the app's screen and picking setup, with the same Home text and
    /// registration installed before the first update.
    fn news_settings_pointer_app(scratch: &Scratch) -> App {
        let mut app = ui_app_with(scratch, &[], false, |app| {
            add_news_settings(app, HomeText::builtin().expect("the home text"))
        });
        watch_settings_changes(&mut app);
        app
    }

    /// Registers a row after the news rows, so it sits between the web switch and Apply.
    fn add_another_row_after_the_news_rows(app: &mut App) {
        app.add_systems(Startup, register_another_row.after(register_news_settings));
    }

    fn register_another_row(mut rows: ResMut<GameRows>) {
        let choice = |value: &str| GameChoice {
            value: value.to_owned(),
            label: value.to_uppercase(),
        };
        rows.register_game_row(GameRow {
            key: "another_row".to_owned(),
            label: ANOTHER_ROW_LABEL.to_owned(),
            choices: vec![choice("a"), choice("b")],
            default: "a".to_owned(),
        })
        .expect("a free Game-tab key");
    }

    fn watch_settings_changes(app: &mut App) {
        app.init_resource::<SettingsChangeLog>()
            .add_systems(Update, count_settings_changes);
    }

    fn count_settings_changes(
        mut log: ResMut<SettingsChangeLog>,
        messages: Res<Messages<SettingsChanged>>,
    ) {
        let log = &mut *log;
        let seen = log.cursor.read(&messages).count();
        log.since_drain += seen;
    }

    /// The settings writes since the last call, counted past this frame's write first.
    fn drain_settings_changes(app: &mut App) -> usize {
        app.update();
        let mut log = app.world_mut().resource_mut::<SettingsChangeLog>();
        std::mem::take(&mut log.since_drain)
    }

    fn loaded_home_text(app: &App) -> HomeText {
        app.world().resource::<HomeText>().clone()
    }

    fn live_source_set(app: &App) -> SourceSet {
        source_set(
            app.world()
                .resource::<Settings>()
                .game_value(SOURCE_SETTING),
        )
    }

    fn live_news_switch(app: &App) -> bool {
        switch_on(app.world().resource::<Settings>().game_value(NEWS_SETTING))
    }

    fn open_settings(app: &mut App) {
        app.world_mut().write_message(OpenSettings);
        app.update();
    }

    /// Opens Settings and taps the tabs until the Game tab shows.
    fn open_game_tab(app: &mut App) {
        open_settings(app);
        for _ in 0..=VISIBLE_TAB_COUNT {
            if has_row(app, SOURCES_LABEL) {
                return;
            }
            ui_tap(app, KeyCode::Tab);
        }
        panic!("the Game tab was never reached");
    }

    fn has_row(app: &mut App, label: &str) -> bool {
        let world = app.world_mut();
        let mut texts = world.query::<&Text>();
        texts.iter(world).any(|text| text.0 == label)
    }

    fn click(app: &mut App, control: Entity) {
        press(app, control);
        release(app, control);
    }

    fn click_game_tab(app: &mut App) {
        let tab = button_for(app, GAME_TAB_LABEL);
        click(app, tab);
    }

    fn click_source_step_right(app: &mut App) {
        let row = row_holding(app, SOURCES_LABEL);
        let step = forward_step(app.world(), row);
        click(app, step);
    }

    fn click_apply(app: &mut App) {
        let apply = button_for(app, APPLY_LABEL);
        click(app, apply);
    }

    /// Steps the source set to `label` and applies it, from the keyboard as a player would.
    fn choose_source_and_apply(app: &mut App, label: &str) {
        focus_source_row(app);
        step_source_to(app, label);
        apply_from_the_keyboard(app);
    }

    fn apply_from_the_keyboard(app: &mut App) {
        focus_apply(app);
        ui_tap(app, KeyCode::Enter);
        app.update();
    }

    fn source_row_is_grey(app: &mut App) -> bool {
        let row = row_holding(app, SOURCES_LABEL);
        app.world().get::<InteractionDisabled>(row).is_some()
    }

    fn source_row_shows_the_reason(app: &mut App) -> bool {
        let row = row_holding(app, SOURCES_LABEL);
        subtree_has_text(app.world(), row, SOURCES_REASON)
    }

    /// Walks the keyboard cursor up to the grey source row, which wears the outline itself, not
    /// on a face as a normal row does.
    fn rest_on_the_grey_source_row(app: &mut App) {
        for _ in 0..ARROW_PRESS_LIMIT {
            let row = row_holding(app, SOURCES_LABEL);
            if app.world().get::<Outline>(row).is_some() {
                return;
            }
            ui_tap(app, KeyCode::ArrowUp);
        }
        panic!("the cursor never rested on the grey source row");
    }

    fn focus_source_row(app: &mut App) {
        for _ in 0..ARROW_PRESS_LIMIT {
            if source_row_is_the_screen_row(app) {
                return;
            }
            ui_tap(app, KeyCode::ArrowUp);
        }
        assert!(
            source_row_is_the_screen_row(app),
            "the source row never held the focus"
        );
    }

    /// Walks the keyboard focus down to Apply, past any row between it and the source row.
    fn focus_apply(app: &mut App) {
        for _ in 0..ARROW_PRESS_LIMIT {
            if apply_holds_the_focus(app) {
                return;
            }
            ui_tap(app, KeyCode::ArrowDown);
        }
        assert!(apply_holds_the_focus(app), "Apply never held the focus");
    }

    fn step_source_to(app: &mut App, label: &str) {
        for _ in 0..SOURCE_CHOICE_COUNT {
            if source_row_text(app).1 == label {
                return;
            }
            ui_tap(app, KeyCode::ArrowRight);
        }
        assert_eq!(
            source_row_text(app).1,
            label,
            "the source row never reached {label}"
        );
    }

    fn source_row_text(app: &mut App) -> (String, String) {
        let row = row_holding(app, SOURCES_LABEL);
        (SOURCES_LABEL.to_owned(), choice_value(app.world(), row))
    }

    fn source_row_font(app: &mut App) -> Handle<Font> {
        let row = row_holding(app, SOURCES_LABEL);
        let world = app.world();
        let children = world.get::<Children>(row).expect("a choice row's children");
        let label = children
            .iter()
            .find(|&child| {
                world
                    .get::<Text>(child)
                    .is_some_and(|text| text.0 == SOURCES_LABEL)
            })
            .expect("the source row's label");
        let font = world.get::<TextFont>(label).expect("a text node's font");
        let FontSource::Handle(handle) = &font.font else {
            panic!("the source row's label uses the bundled font");
        };
        handle.clone()
    }

    fn body_font(app: &App) -> Handle<Font> {
        app.world()
            .resource::<ScreenStyle>()
            .font
            .clone()
            .expect("the themed body font")
    }

    /// The Apply button's face fill (AC48 brass primary action).
    fn apply_fill(app: &mut App) -> Color {
        let face = apply_face(app);
        app.world()
            .get::<BackgroundColor>(face)
            .expect("the Apply button's fill")
            .0
    }

    /// The Apply button's label ink (on-accent text).
    fn apply_ink(app: &mut App) -> Color {
        let world = app.world_mut();
        let label = text_entity(world, APPLY_LABEL);
        world
            .get::<TextColor>(label)
            .expect("the Apply label's ink")
            .0
    }

    fn apply_face(app: &mut App) -> Entity {
        let row = button_for(app, APPLY_LABEL);
        row_face(app.world(), row).expect("the Apply row's face")
    }

    /// Whether the source row is the screen's row. The keyboard focus draws an outline; the
    /// pointer selects without one, so with no news row outlined its row is read from the brass
    /// selection band. Apply's primary band is brass too, so only the source row is read this way.
    fn source_row_is_the_screen_row(app: &mut App) -> bool {
        let source = row_holding(app, SOURCES_LABEL);
        let news_rows = news_rows(app);
        let world = app.world();
        match news_rows.iter().find(|&&row| row_has_focus(world, row)) {
            Some(&focused) => focused == source,
            None => row_is_selected(world, source),
        }
    }

    /// Whether Apply holds the keyboard focus. Read from Apply's own outline only: its brass
    /// primary band shows whichever row holds the focus, including a row the news code does not
    /// own, such as Clouds.
    fn apply_holds_the_focus(app: &mut App) -> bool {
        let apply = button_for(app, APPLY_LABEL);
        row_has_focus(app.world(), apply)
    }

    /// The Game-tab rows the news code owns or relies on, found by their labels.
    fn news_rows(app: &mut App) -> [Entity; 4] {
        [
            row_holding(app, SOURCES_LABEL),
            row_holding(app, SWITCH_LABEL),
            button_for(app, APPLY_LABEL),
            button_for(app, BACK_LABEL),
        ]
    }

    fn row_has_focus(world: &World, row: Entity) -> bool {
        row_face(world, row).is_some_and(|face| world.get::<Outline>(face).is_some())
    }

    fn row_is_selected(world: &World, row: Entity) -> bool {
        row_face(world, row)
            .and_then(|face| world.get::<BackgroundColor>(face))
            .is_some_and(|fill| fill.0 == UiTheme::ACCENT)
    }

    fn row_face(world: &World, row: Entity) -> Option<Entity> {
        let children = world.get::<Children>(row)?;
        children.first().copied()
    }

    /// The row that shows `label` beside a value and its two arrows.
    fn row_holding(app: &mut App, label: &str) -> Entity {
        let world = app.world_mut();
        let text = text_entity(world, label);
        let mut node = world
            .get::<ChildOf>(text)
            .expect("a row label inside the screen")
            .parent();
        loop {
            if is_choice_row(world, node) {
                return node;
            }
            node = world
                .get::<ChildOf>(node)
                .expect("the screen above every row")
                .parent();
        }
    }

    fn is_choice_row(world: &World, row: Entity) -> bool {
        world.get::<Children>(row).is_some_and(|children| {
            children.iter().any(|child| {
                subtree_has_text(world, child, "<") && subtree_has_text(world, child, ">")
            })
        })
    }

    /// The control a click on `label` reaches: the highest ancestor whose only text is that label.
    fn button_for(app: &mut App, label: &str) -> Entity {
        let world = app.world_mut();
        let text = text_entity(world, label);
        let mut node = world
            .get::<ChildOf>(text)
            .expect("a label inside the screen")
            .parent();
        let mut button = None;
        loop {
            if subtree_texts(world, node) == [label.to_owned()] {
                button = Some(node);
            }
            match world.get::<ChildOf>(node) {
                Some(parent) => node = parent.parent(),
                None => break,
            }
        }
        button.unwrap_or_else(|| panic!("no control around {label:?}"))
    }

    fn text_entity(world: &mut World, line: &str) -> Entity {
        let mut texts = world.query::<(Entity, &Text)>();
        texts
            .iter(world)
            .find_map(|(entity, text)| (text.0 == line).then_some(entity))
            .unwrap_or_else(|| panic!("the screen shows no {line:?}"))
    }

    fn subtree_texts(world: &World, root: Entity) -> Vec<String> {
        let mut texts = Vec::new();
        collect_texts(world, root, &mut texts);
        texts
    }

    fn collect_texts(world: &World, entity: Entity, texts: &mut Vec<String>) {
        if let Some(text) = world.get::<Text>(entity) {
            texts.push(text.0.clone());
        }
        if let Some(children) = world.get::<Children>(entity) {
            for child in children.iter() {
                collect_texts(world, child, texts);
            }
        }
    }

    fn subtree_has_text(world: &World, root: Entity, line: &str) -> bool {
        world.get::<Text>(root).is_some_and(|text| text.0 == line)
            || world.get::<Children>(root).is_some_and(|children| {
                children
                    .iter()
                    .any(|child| subtree_has_text(world, child, line))
            })
    }

    /// The value between a choice row's arrows.
    fn choice_value(world: &World, row: Entity) -> String {
        let controls = world
            .get::<Children>(row)
            .and_then(|children| children.last().copied())
            .expect("a choice row's controls");
        world
            .get::<Children>(controls)
            .expect("the controls' children")
            .iter()
            .find_map(|child| world.get::<Text>(child))
            .map(|text| text.0.clone())
            .expect("the value between the arrows")
    }

    fn forward_step(world: &World, row: Entity) -> Entity {
        let controls = world
            .get::<Children>(row)
            .and_then(|children| children.last().copied())
            .expect("a choice row's controls");
        world
            .get::<Children>(controls)
            .expect("the controls' children")
            .iter()
            .find(|&child| subtree_has_text(world, child, ">"))
            .expect("a forward arrow beside the value")
    }

    #[test]
    fn settings_shows_world_by_default_and_persists_europe_and_both() {
        let scratch = news_settings_scratch();
        let mut app = news_settings_app(&scratch);
        open_game_tab(&mut app);
        assert_eq!(
            source_row_text(&mut app),
            ("Science news sources".into(), "World".into())
        );
        assert_eq!(live_source_set(&app), SourceSet::World);
        for (next, label, set) in [
            ("europe", "Europe", SourceSet::Europe),
            ("both", "Both", SourceSet::Both),
        ] {
            choose_source_and_apply(&mut app, label);
            assert_eq!(
                app.world().resource::<Settings>().game_value("source_set"),
                Some(next)
            );
            assert_eq!(live_source_set(&app), set);
            assert!(live_news_switch(&app));
            app = news_settings_app(&scratch);
            open_game_tab(&mut app);
            assert_eq!(source_row_text(&mut app).1, label);
        }
        assert!(
            std::fs::read_to_string(scratch.0.join(SETTINGS_FILE))
                .unwrap()
                .contains("game.source_set = both\n")
        );
    }

    #[test]
    fn invalid_source_set_defaults_to_world_without_changing_on_off() {
        assert_eq!(source_set(None), SourceSet::World);
        assert_eq!(source_set(Some("unknown")), SourceSet::World);
        let scratch =
            news_settings_scratch_with("game.source_set = unknown\ngame.news_from_web = off\n");
        let mut app = news_settings_app(&scratch);
        open_game_tab(&mut app);
        assert_eq!(source_row_text(&mut app).1, "World");
        apply_from_the_keyboard(&mut app);
        assert!(!live_news_switch(&app));
        assert_eq!(live_source_set(&app), SourceSet::World);
        assert_eq!(save_bytes(&scratch), original_save_fixture_bytes());
    }

    #[test]
    fn the_source_row_is_grey_with_the_reason_while_the_switch_is_off() {
        let scratch =
            news_settings_scratch_with("game.source_set = both\ngame.news_from_web = off\n");
        let mut app = news_settings_app(&scratch);
        open_game_tab(&mut app);
        assert!(source_row_is_grey(&mut app));
        assert!(source_row_shows_the_reason(&mut app));
        assert_eq!(source_row_text(&mut app).1, "Both");

        rest_on_the_grey_source_row(&mut app);
        ui_tap(&mut app, KeyCode::ArrowRight);
        ui_tap(&mut app, KeyCode::ArrowLeft);
        assert_eq!(source_row_text(&mut app).1, "Both");

        apply_from_the_keyboard(&mut app);
        assert_eq!(live_source_set(&app), SourceSet::Both);
        assert!(
            std::fs::read_to_string(scratch.0.join(SETTINGS_FILE))
                .unwrap()
                .contains("game.source_set = both\n")
        );
    }

    #[test]
    fn the_source_row_follows_the_staged_switch_at_once() {
        let scratch = news_settings_scratch_with("game.news_from_web = off\n");
        let mut app = news_settings_app(&scratch);
        open_game_tab(&mut app);
        rest_on_the_grey_source_row(&mut app);
        // The switch is the next row down; its choices are On, then Off.
        ui_tap(&mut app, KeyCode::ArrowDown);

        ui_tap(&mut app, KeyCode::ArrowLeft);
        assert!(!source_row_is_grey(&mut app));
        assert!(!source_row_shows_the_reason(&mut app));
        ui_tap(&mut app, KeyCode::ArrowRight);
        assert!(source_row_is_grey(&mut app));
        ui_tap(&mut app, KeyCode::ArrowLeft);

        choose_source_and_apply(&mut app, "Europe");
        assert!(live_news_switch(&app));
        assert_eq!(live_source_set(&app), SourceSet::Europe);
    }

    #[test]
    fn the_keyboard_reaches_apply_past_a_row_another_module_adds() {
        let scratch = news_settings_scratch();
        let mut app = news_settings_app(&scratch);
        add_another_row_after_the_news_rows(&mut app);
        open_game_tab(&mut app);
        assert!(has_row(&mut app, ANOTHER_ROW_LABEL));
        choose_source_and_apply(&mut app, "Europe");
        assert_eq!(live_source_set(&app), SourceSet::Europe);
    }

    #[test]
    fn science_news_settings_use_the_existing_ui_theme() {
        let scratch = news_settings_scratch();
        let mut app = news_settings_pointer_app(&scratch);
        open_settings(&mut app);
        click_game_tab(&mut app);
        let text = loaded_home_text(&app);
        for (key, wording) in [
            ("news.sources_label", "Science news sources"),
            ("news.source.world", "World"),
            ("news.source.europe", "Europe"),
            ("news.source.both", "Both"),
        ] {
            assert_eq!(text.line(key), wording);
        }
        assert_eq!(source_row_text(&mut app).0, "Science news sources");
        assert_eq!(source_row_font(&mut app), body_font(&app));
        assert_eq!(apply_fill(&mut app), UiTheme::ACCENT);
        assert_eq!(apply_ink(&mut app), UiTheme::ON_ACCENT);
        click_source_step_right(&mut app);
        assert_eq!(source_row_text(&mut app).1, "Europe");
        assert!(source_row_is_the_screen_row(&mut app));
        drain_settings_changes(&mut app);
        click_apply(&mut app);
        app.update();
        assert!(drain_settings_changes(&mut app) > 0);
        assert_eq!(live_source_set(&app), SourceSet::Europe);
    }
}
