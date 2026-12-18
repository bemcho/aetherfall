use crate::NewsSources;
use crate::tags::lowercase_words;
use af_cards::use_row::Field;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

const BUILTIN_FEEDS: &str = include_str!("../../../data/news/feeds.ron");

/// Where a feed's items come from. The gated sources are data only: no set lists them.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub enum Source {
    PhysOrg,
    Arxiv,
    Nasa,
    Eso,
    EsaWebb,
    EsaHubble,
    Horizon,
    Cordis,
    Jrc,
    HackerNews,
    Esa,
    MaxPlanck,
    Eumetsat,
    Player,
}

impl Source {
    /// Lower is picked first in a field. Sources that need written permission rank after the
    /// science sources, but no set lists them, so selection never sees them. Hacker News ranks
    /// below every other source: it fills a field only when no science source has an eligible
    /// item for it (NEWS 4, owner decision 2026-12-14).
    pub fn preference(self) -> u8 {
        match self {
            Self::PhysOrg => 0,
            Self::Nasa => 1,
            Self::Eso
            | Self::EsaWebb
            | Self::EsaHubble
            | Self::Horizon
            | Self::Cordis
            | Self::Jrc => 2,
            Self::Arxiv => 3,
            Self::Esa | Self::MaxPlanck | Self::Eumetsat => 4,
            Self::HackerNews => 5,
            Self::Player => 6,
        }
    }

    /// A last-resort source: its items fill rows only after every other eligible item has been
    /// offered (NEWS 4, owner decision 2026-12-14).
    pub fn is_fallback(self) -> bool {
        self == Self::HackerNews
    }
}

/// The player's choice of sources. A feed lists only `World` or `Europe`; `Both` is their union.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum SourceSet {
    #[default]
    World,
    Europe,
    Both,
}

impl SourceSet {
    fn bases(self) -> &'static [SourceSet] {
        match self {
            Self::World => &[Self::World],
            Self::Europe => &[Self::Europe],
            Self::Both => &[Self::World, Self::Europe],
        }
    }
}

/// How a feed's items are filtered before they are shown.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum ItemFilter {
    Editorial,
    EsoRelease,
    HorizonArticle,
    CordisEditorial,
    JrcResearch,
}

/// One feed. `link_hosts` are the hosts of its article links, not of the feed itself.
/// `field: None` means keyword-tagged: `keyword_fields` then lists the fields it may give.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Feed {
    pub id: String,
    pub url: String,
    pub link_hosts: Vec<String>,
    pub field: Option<Field>,
    pub keyword_fields: Vec<Field>,
    pub source: Source,
    pub sets: Vec<SourceSet>,
    pub needs_written_permission: bool,
    pub english_endpoint: bool,
    pub filter: ItemFilter,
    #[serde(default)]
    pub extract: bool,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Credit {
    pub row: String,
    pub footer: String,
    pub licence_url: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SelectRules {
    pub window_days: u32,
    pub stale_days: u32,
    pub max_rows: u32,
    pub min_rows: u32,
    pub per_field_cap: u32,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FetchRules {
    pub every_hours: u32,
    pub gap_ms: u32,
    pub timeout_ms: u32,
    pub max_feed_bytes: u32,
}

/// What the tagger reads for the feeds with no fixed field: phrases per field, and phrases that
/// rule a headline out. A phrase matches as whole words in any ASCII case; punctuation only
/// separates words.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeywordRules {
    pub fields: BTreeMap<Field, Vec<String>>,
    pub exclude: Vec<String>,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewsConfig {
    pub blocked_hosts: Vec<String>,
    pub select: SelectRules,
    pub fetch: FetchRules,
    pub extract_max_chars: u32,
    pub items_per_feed: u32,
    pub first_sentence_max_words: u32,
    pub feeds: Vec<Feed>,
    pub credits: BTreeMap<Source, Credit>,
    pub keywords: KeywordRules,
    pub tracking_keys: Vec<String>,
    pub tracking_prefixes: Vec<String>,
}

impl NewsConfig {
    pub fn feed(&self, id: &str) -> Option<&Feed> {
        self.feeds.iter().find(|feed| feed.id == id)
    }

    pub fn enabled_feeds(&self, sources: &NewsSources) -> impl Iterator<Item = &Feed> {
        let feeds = self.feeds.iter();
        feeds.filter(move |feed| {
            !feed.needs_written_permission && !sources.off.contains(&feed.source)
        })
    }
}

pub fn parse_config(text: &str) -> Result<NewsConfig, String> {
    load(text).map_err(|error| error.to_string())
}

pub fn builtin_config() -> Result<NewsConfig, String> {
    parse_config(BUILTIN_FEEDS)
}

fn load(text: &str) -> Result<NewsConfig, ConfigError> {
    let config: NewsConfig = ron::from_str(text).map_err(ConfigError::syntax)?;
    config.validate()?;
    Ok(config)
}

/// Why the feed list was refused: its text, one setting, or one field of one feed.
#[derive(Clone, PartialEq, Eq, Debug)]
enum ConfigError {
    Syntax(String),
    Setting {
        path: String,
        problem: String,
    },
    Feed {
        id: String,
        field: &'static str,
        problem: String,
    },
}

impl ConfigError {
    fn syntax(error: impl fmt::Display) -> Self {
        Self::Syntax(error.to_string())
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(message) => write!(out, "news config: {message}"),
            Self::Setting { path, problem } => write!(out, "news config: {path} {problem}"),
            Self::Feed { id, field, problem } => write!(out, "feed `{id}`, {field}: {problem}"),
        }
    }
}

fn bad_setting(path: &str, problem: &str) -> ConfigError {
    ConfigError::Setting {
        path: path.to_string(),
        problem: problem.to_string(),
    }
}

fn require_positive(numbers: &[(&str, u32)]) -> Result<(), ConfigError> {
    for (path, value) in numbers {
        if *value == 0 {
            return Err(bad_setting(path, "must be at least 1"));
        }
    }
    Ok(())
}

fn first_repeat<T: PartialEq>(items: &[T]) -> Option<&T> {
    for (index, item) in items.iter().enumerate() {
        if items[..index].contains(item) {
            return Some(item);
        }
    }
    None
}

fn has_duplicates<T: PartialEq>(items: &[T]) -> bool {
    first_repeat(items).is_some()
}

fn is_host_byte(byte: u8) -> bool {
    byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'
}

fn is_host_label(label: &str) -> bool {
    !label.is_empty()
        && !label.starts_with('-')
        && !label.ends_with('-')
        && label.bytes().all(is_host_byte)
}

/// A lower-case dotted host name and nothing else: no scheme, path, port or user.
fn is_exact_host(host: &str) -> bool {
    host.contains('.') && host.split('.').all(is_host_label)
}

fn is_https_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let printable = url.bytes().all(|byte| byte.is_ascii_graphic());
    let host = rest.split(['/', '?', '#']).next();
    printable && host.is_some_and(is_exact_host)
}

impl SelectRules {
    fn validate(&self) -> Result<(), ConfigError> {
        if self.window_days == 0 {
            return Err(bad_setting("select.window_days", "must be at least 1"));
        }
        if self.stale_days < self.window_days {
            return Err(bad_setting(
                "select.stale_days",
                "is shorter than window_days",
            ));
        }
        if !(1..=self.max_rows).contains(&self.min_rows) {
            return Err(bad_setting("select.min_rows", "must be from 1 to max_rows"));
        }
        if self.per_field_cap == 0 {
            return Err(bad_setting("select.per_field_cap", "must be at least 1"));
        }
        Ok(())
    }
}

impl FetchRules {
    fn validate(&self) -> Result<(), ConfigError> {
        let numbers = [
            ("fetch.every_hours", self.every_hours),
            ("fetch.gap_ms", self.gap_ms),
            ("fetch.timeout_ms", self.timeout_ms),
            ("fetch.max_feed_bytes", self.max_feed_bytes),
        ];
        require_positive(&numbers)
    }
}

impl Credit {
    fn defect(&self) -> Option<&'static str> {
        if self.row.trim().is_empty() {
            return Some("the row credit is empty");
        }
        if self.footer.trim().is_empty() {
            return Some("the footer credit is empty");
        }
        match self.licence_url.as_deref() {
            Some(url) if !is_https_url(url) => Some("licence_url is not an https URL"),
            _ => None,
        }
    }
}

/// Every phrase has a word, and no two phrases are the same words.
fn check_phrases(path: &str, phrases: &[String]) -> Result<(), ConfigError> {
    let words = phrases.iter().map(String::as_str).map(lowercase_words);
    let wordings: Vec<Vec<String>> = words.collect();
    if let Some(index) = wordings.iter().position(Vec::is_empty) {
        let problem = format!("holds `{}`, which has no word", phrases[index]);
        return Err(bad_setting(path, &problem));
    }
    if let Some(repeated) = first_repeat(&wordings) {
        let problem = format!("lists `{}` twice", repeated.join(" "));
        return Err(bad_setting(path, &problem));
    }
    Ok(())
}

impl KeywordRules {
    fn validate(&self) -> Result<(), ConfigError> {
        for (field, phrases) in &self.fields {
            check_phrases(&format!("keywords.fields.{field:?}"), phrases)?;
        }
        check_phrases("keywords.exclude", &self.exclude)
    }
}

impl Feed {
    fn error(&self, field: &'static str, problem: impl Into<String>) -> ConfigError {
        ConfigError::Feed {
            id: self.id.clone(),
            field,
            problem: problem.into(),
        }
    }

    /// An active feed with no fixed field: the tagger gives each of its items a field.
    fn is_keyword_tagged(&self) -> bool {
        !self.needs_written_permission && self.field.is_none()
    }

    pub(crate) fn is_active_in(&self, set: SourceSet) -> bool {
        let bases = set.bases();
        !self.needs_written_permission && self.sets.iter().any(|base| bases.contains(base))
    }

    fn validate(&self) -> Result<(), ConfigError> {
        self.check_id()?;
        self.check_url()?;
        self.check_link_hosts()?;
        self.check_sets()?;
        self.check_keyword_fields()
    }

    fn check_id(&self) -> Result<(), ConfigError> {
        if self.id.trim().is_empty() {
            return Err(self.error("id", "is empty"));
        }
        Ok(())
    }

    fn check_url(&self) -> Result<(), ConfigError> {
        if !is_https_url(&self.url) {
            return Err(self.error("url", "must be an https URL on a plain host name"));
        }
        Ok(())
    }

    fn check_link_hosts(&self) -> Result<(), ConfigError> {
        if self.link_hosts.is_empty() {
            return Err(self.error("link_hosts", "is empty"));
        }
        if let Some(host) = self.link_hosts.iter().find(|name| !is_exact_host(name)) {
            let problem = format!("`{host}` is not an exact host name");
            return Err(self.error("link_hosts", problem));
        }
        if has_duplicates(&self.link_hosts) {
            return Err(self.error("link_hosts", "lists a host twice"));
        }
        Ok(())
    }

    fn check_sets(&self) -> Result<(), ConfigError> {
        if self.needs_written_permission && !self.sets.is_empty() {
            return Err(self.error("sets", "needs written permission: no set may list it"));
        }
        if !self.needs_written_permission && self.sets.is_empty() {
            return Err(self.error("sets", "an active feed must be in World or Europe"));
        }
        if self.sets.contains(&SourceSet::Both) {
            return Err(self.error("sets", "Both is the union of World and Europe"));
        }
        if has_duplicates(&self.sets) {
            return Err(self.error("sets", "lists a set twice"));
        }
        Ok(())
    }

    fn check_keyword_fields(&self) -> Result<(), ConfigError> {
        let keyword_tagged = self.is_keyword_tagged();
        if keyword_tagged && self.keyword_fields.is_empty() {
            return Err(self.error("keyword_fields", "is empty: the feed has no fixed field"));
        }
        if !keyword_tagged && !self.keyword_fields.is_empty() {
            return Err(self.error("keyword_fields", "is only for keyword-tagged feeds"));
        }
        if has_duplicates(&self.keyword_fields) {
            return Err(self.error("keyword_fields", "lists a field twice"));
        }
        Ok(())
    }
}

impl NewsConfig {
    fn validate(&self) -> Result<(), ConfigError> {
        self.select.validate()?;
        self.fetch.validate()?;
        self.validate_counts()?;
        self.validate_tracking()?;
        self.validate_feeds()?;
        self.validate_keywords()
    }

    fn validate_counts(&self) -> Result<(), ConfigError> {
        let numbers = [
            ("extract_max_chars", self.extract_max_chars),
            ("items_per_feed", self.items_per_feed),
            ("first_sentence_max_words", self.first_sentence_max_words),
        ];
        require_positive(&numbers)
    }

    fn validate_tracking(&self) -> Result<(), ConfigError> {
        if self.tracking_keys.iter().any(String::is_empty) {
            return Err(bad_setting("tracking_keys", "holds an empty key"));
        }
        if self.tracking_prefixes.iter().any(String::is_empty) {
            return Err(bad_setting("tracking_prefixes", "holds an empty prefix"));
        }
        Ok(())
    }

    fn validate_feeds(&self) -> Result<(), ConfigError> {
        let mut seen_ids = BTreeSet::new();
        for feed in &self.feeds {
            if !seen_ids.insert(feed.id.as_str()) {
                return Err(feed.error("id", "is used by another feed"));
            }
            feed.validate()?;
            self.validate_credit(feed)?;
        }
        Ok(())
    }

    fn validate_keywords(&self) -> Result<(), ConfigError> {
        self.keywords.validate()?;
        let feeds = self.feeds.iter();
        for feed in feeds.filter(|feed| feed.is_keyword_tagged()) {
            self.check_keywords_cover(feed)?;
        }
        Ok(())
    }

    /// Each field a keyword-tagged feed may give has a phrase that can give it.
    fn check_keywords_cover(&self, feed: &Feed) -> Result<(), ConfigError> {
        for field in &feed.keyword_fields {
            if self.keywords.fields.get(field).is_none_or(Vec::is_empty) {
                let problem = format!("{field:?} has no keyword phrase");
                return Err(feed.error("keyword_fields", problem));
            }
        }
        Ok(())
    }

    fn validate_credit(&self, feed: &Feed) -> Result<(), ConfigError> {
        let credit = self.credits.get(&feed.source);
        if feed.needs_written_permission {
            return match credit {
                Some(_) => Err(feed.error("credits", "a gated source is never credited")),
                None => Ok(()),
            };
        }
        let Some(credit) = credit else {
            return Err(feed.error("credits", "its source has no credit"));
        };
        match credit.defect() {
            Some(problem) => Err(feed.error("credits", problem)),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL_FIELDS: [Field; 6] = [
        Field::ENG,
        Field::MAT,
        Field::PHY,
        Field::COM,
        Field::BIO,
        Field::PLA,
    ];

    /// The id of the file's first feed, which the refusal tests break.
    fn first_feed_id() -> String {
        builtin_config().unwrap().feeds[0].id.clone()
    }

    /// The keyword-tagged feed that validation names first when `field` loses its phrases: the
    /// first in file order that may give `field`.
    fn first_tagged_feed_giving(field: Field) -> String {
        let config = builtin_config().unwrap();
        let mut tagged = config.feeds.iter().filter(|feed| feed.is_keyword_tagged());
        let giving = tagged.find(|feed| feed.keyword_fields.contains(&field));
        giving.expect("a tagged feed gives the field").id.clone()
    }

    /// Refuses the list once `change` leaves `field` without a phrase, naming the first tagged
    /// feed that may give it, its `keyword_fields` and the field.
    fn reject_uncovered_field(field: Field, change: impl FnOnce(&mut NewsConfig)) {
        let problem = format!("keyword_fields: {field:?} has no keyword phrase");
        let feed = format!("feed `{}`", first_tagged_feed_giving(field));
        reject(&problem, change, &feed);
    }

    fn has_feed(config: &NewsConfig, field: Field, source: Source) -> bool {
        let mut feeds = config.feeds.iter();
        feeds.any(|feed| feed.field == Some(field) && feed.source == source)
    }

    fn ids(config: &NewsConfig, set: SourceSet) -> BTreeSet<&str> {
        let sources = NewsSources::from_set(set, config);
        let feeds = config.enabled_feeds(&sources);
        feeds.map(|row| row.id.as_str()).collect()
    }

    fn reject(field: &str, change: impl FnOnce(&mut NewsConfig), named: &str) {
        let mut cfg = builtin_config().unwrap();
        change(&mut cfg);
        let err = parse_config(&ron::to_string(&cfg).unwrap()).unwrap_err();
        assert!(err.contains(field) && err.contains(named), "{err}");
    }

    fn add_phrase(config: &mut NewsConfig, field: Field, phrase: &str) {
        let phrases = config.keywords.fields.get_mut(&field).unwrap();
        phrases.push(phrase.to_string());
    }

    #[test]
    fn the_builtin_feed_list_loads_and_tags_every_field() {
        let c = builtin_config().unwrap();
        for f in ALL_FIELDS {
            assert!(has_feed(&c, f, Source::Arxiv), "{f:?} has no arXiv feed");
        }
        for f in [Field::MAT, Field::PHY, Field::BIO, Field::PLA] {
            assert!(
                has_feed(&c, f, Source::PhysOrg),
                "{f:?} has no phys.org feed"
            );
        }
        assert!(has_feed(&c, Field::PLA, Source::Nasa));
        let hacker_news = c.feed("hackernews").unwrap();
        assert_eq!(hacker_news.keyword_fields, ALL_FIELDS);
    }

    #[test]
    fn the_numbers_are_news_numbers() {
        let c = builtin_config().unwrap();
        let (s, f) = (&c.select, &c.fetch);
        // NEWS 3, 5
        assert_eq!(
            (s.window_days, s.max_rows, s.min_rows, s.per_field_cap),
            (14, 8, 5, 2)
        );
        // NEWS 6
        assert_eq!((f.every_hours, f.gap_ms, f.timeout_ms), (24, 3000, 5000));
        // NEWS 5.1
        assert_eq!(s.stale_days, 30);
    }

    #[test]
    fn the_feed_list_refuses_bad_feeds() {
        let id = &first_feed_id();
        reject(
            "url",
            |c| c.feeds[0].url = "http://rss.arxiv.org/".into(),
            id,
        );
        reject(
            "id",
            |c| {
                let dup = c.feeds[0].clone();
                c.feeds.push(dup);
            },
            id,
        );
        reject("link_hosts", |c| c.feeds[0].link_hosts.clear(), id);
        reject(
            "link_hosts",
            |c| c.feeds[0].link_hosts = vec!["arxiv.org/abs".into()],
            id,
        );
        reject("keyword_fields", |c| c.feeds[0].field = None, id);
        reject(
            "keyword_fields",
            |c| c.feeds[0].keyword_fields = vec![Field::ENG],
            id,
        );
        reject(
            "sets",
            |c| {
                let gated = c.feeds.iter_mut().find(|f| f.id == "esa-space-science");
                gated.unwrap().sets.push(SourceSet::Europe);
            },
            "esa-space-science",
        );
        reject(
            "credits",
            |c| {
                let source = c.feeds[0].source;
                c.credits.remove(&source);
            },
            id,
        );
        reject("min_rows", |c| c.select.min_rows = 9, "select");
        reject("per_field_cap", |c| c.select.per_field_cap = 0, "select");
    }

    #[test]
    fn the_feed_list_refuses_a_union_set_and_a_credited_gated_source() {
        let id = &first_feed_id();
        reject("sets", |c| c.feeds[0].sets = vec![SourceSet::Both], id);
        reject(
            "credits",
            |c| {
                let credit = c.credits[&Source::PhysOrg].clone();
                c.credits.insert(Source::Esa, credit);
            },
            "esa-space-science",
        );
    }

    #[test]
    fn the_feed_list_refuses_a_field_a_tagged_feed_has_no_phrase_for() {
        reject_uncovered_field(Field::BIO, |c| {
            c.keywords.fields.remove(&Field::BIO);
        });
        reject_uncovered_field(Field::MAT, |c| {
            c.keywords.fields.get_mut(&Field::MAT).unwrap().clear();
        });
    }

    #[test]
    fn the_feed_list_refuses_a_keyword_phrase_without_a_word() {
        reject(
            "keywords.fields.MAT",
            |c| add_phrase(c, Field::MAT, "--"),
            "has no word",
        );
        reject(
            "keywords.exclude",
            |c| c.keywords.exclude.push(" ".into()),
            "has no word",
        );
    }

    #[test]
    fn the_feed_list_refuses_a_keyword_phrase_listed_twice() {
        reject(
            "keywords.fields.PHY",
            |c| add_phrase(c, Field::PHY, "Quantum-Optics"),
            "quantum optics",
        );
        reject(
            "keywords.exclude",
            |c| c.keywords.exclude.push("STAFF".into()),
            "staff",
        );
    }

    #[test]
    fn european_and_gated_rows_match_the_review() {
        let c = builtin_config().unwrap();
        for (id, source, wording) in [
            ("eso-press", Source::Eso, "Source: ESO (CC BY 4.0)"),
            ("esa-webb", Source::EsaWebb, "ESA/Webb (CC BY 4.0)"),
            ("esa-hubble", Source::EsaHubble, "ESA/Hubble (CC BY 4.0)"),
            (
                "horizon",
                Source::Horizon,
                "Horizon, the EU Research and Innovation Magazine (CC BY 4.0)",
            ),
            (
                "cordis",
                Source::Cordis,
                "CORDIS, (c) European Union, CC BY 4.0",
            ),
            (
                "jrc",
                Source::Jrc,
                "European Commission, Joint Research Centre (CC BY 4.0)",
            ),
        ] {
            let row = c.feed(id).unwrap();
            assert_eq!(row.source, source);
            assert_eq!(row.sets, [SourceSet::Europe]);
            assert!(!row.needs_written_permission);
            let credit = &c.credits[&source];
            assert_eq!(credit.row, wording);
            assert_eq!(credit.footer, wording);
            let licence = credit.licence_url.as_deref();
            assert!(licence.is_some_and(|url| url.starts_with("https://")));
        }
        for id in [
            "esa-space-science",
            "esa-space-news",
            "max-planck",
            "eumetsat",
        ] {
            let row = c.feed(id).unwrap();
            assert!(row.needs_written_permission && row.sets.is_empty());
            assert!(!c.credits.contains_key(&row.source));
        }
        assert!(Source::PhysOrg.preference() < Source::Nasa.preference());
        assert!(Source::Nasa.preference() < Source::Eso.preference());
        assert!(Source::Eso.preference() < Source::Arxiv.preference());
    }

    #[test]
    fn source_sets_exclude_permission_gated_feeds_and_share_arxiv() {
        let c = builtin_config().unwrap();
        let world = ids(&c, SourceSet::World);
        let europe = ids(&c, SourceSet::Europe);
        let both = ids(&c, SourceSet::Both);
        assert_eq!((world.len(), europe.len(), both.len()), (17, 16, 23));
        let union: BTreeSet<&str> = world.union(&europe).copied().collect();
        assert_eq!(union, both);
        let common: Vec<&str> = world.intersection(&europe).copied().collect();
        assert_eq!(common.len(), 10);
        for id in common {
            assert_eq!(c.feed(id).unwrap().source, Source::Arxiv);
        }
        let sources = NewsSources::from_set(SourceSet::Both, &c);
        let mut both_feeds = c.enabled_feeds(&sources);
        assert!(both_feeds.all(|row| !row.needs_written_permission));
    }

    #[test]
    fn hacker_news_is_the_keyword_tagged_world_fallback() {
        let c = builtin_config().unwrap();
        let row = c.feed("hackernews").unwrap();
        assert_eq!(row.url, "https://news.ycombinator.com/rss");
        assert_eq!(row.link_hosts, ["news.ycombinator.com"]);
        assert_eq!((row.field, row.source), (None, Source::HackerNews));
        assert_eq!(row.sets, [SourceSet::World]);
        assert_eq!(row.filter, ItemFilter::Editorial);
        assert!(!row.needs_written_permission);
        let credit = &c.credits[&Source::HackerNews];
        assert_eq!(credit.row, "Headlines: Hacker News");
        assert_eq!(credit.footer, "Headlines: Hacker News");
        let others = c.feeds.iter().map(|feed| feed.source);
        for source in others.filter(|source| *source != Source::HackerNews) {
            let below = source.preference() < Source::HackerNews.preference();
            assert!(below, "{source:?} must rank above Hacker News");
        }
    }

    #[test]
    fn the_phys_org_rows_follow_the_live_feeds() {
        let c = builtin_config().unwrap();
        assert!(c.feed("physorg-computer-sciences").is_none());
        assert!(c.feed("physorg-engineering").is_none());
        let materials = c.feed("physorg-materials").unwrap();
        let nanotechnology = "https://phys.org/rss-feed/physics-news/nanotechnology/";
        assert_eq!(materials.url, nanotechnology);
        assert_eq!(materials.link_hosts, ["phys.org"]);
    }

    #[test]
    fn world_is_the_default_source_set() {
        assert_eq!(SourceSet::default(), SourceSet::World);
    }

    #[test]
    fn the_world_credits_read_as_the_news_spec_asks() {
        let c = builtin_config().unwrap();
        let phys_org = &c.credits[&Source::PhysOrg];
        assert_eq!(phys_org.row, "Phys.org");
        assert_eq!(phys_org.footer, "News: Phys.org");
        let arxiv = &c.credits[&Source::Arxiv];
        assert_eq!(
            arxiv.footer,
            "Thank you to arXiv for use of its open access interoperability."
        );
    }

    #[test]
    fn a_gated_feed_is_never_active_even_when_a_set_lists_it() {
        let mut c = builtin_config().unwrap();
        let gated = c.feeds.iter_mut().find(|f| f.id == "eumetsat").unwrap();
        gated.sets = vec![SourceSet::World, SourceSet::Europe];
        let sources = NewsSources::from_set(SourceSet::Both, &c);
        let mut active = c.enabled_feeds(&sources);
        assert!(active.all(|row| row.id != "eumetsat"));
    }

    #[test]
    fn an_unknown_field_in_the_data_is_refused_and_named() {
        let extra =
            BUILTIN_FEEDS.replacen("items_per_feed: 30,", "items_per_feed: 30, extra: 1,", 1);
        let err = parse_config(&extra).unwrap_err();
        assert!(err.contains("extra"), "{err}");
    }

    #[test]
    fn an_unknown_field_in_the_keywords_is_refused_and_named() {
        let extra = BUILTIN_FEEDS.replacen("exclude: [", "extra: 1, exclude: [", 1);
        let err = parse_config(&extra).unwrap_err();
        assert!(err.contains("extra"), "{err}");
    }
}
