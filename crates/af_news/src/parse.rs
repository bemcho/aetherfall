//! RSS and Atom feeds read into plain-text news items. A feed that cannot be read is an error
//! naming the feed. An item that cannot be shown unchanged is left out, never edited.

use crate::date::{day_from_rfc2822, day_from_rfc3339};
use crate::feeds::{Feed, ItemFilter, NewsConfig, Source};
use crate::tab_items::ExtractKind;
use crate::tags::tag;
use af_cards::text::{first_sentence, words};
use af_cards::use_row::Field;
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::cmp::Reverse;
use std::fmt;
use url::Url;

/// The whitespace XML puts around the text of an element.
const XML_WHITESPACE: [char; 4] = [' ', '\t', '\n', '\r'];
const ARXIV_ABSTRACT_MARKER: &str = "Abstract:";
/// A sentence holding one of these is TeX or markup, and is not shown.
const TEX_AND_MARKUP: [char; 4] = ['$', '\\', '<', '>'];
/// RFC 3986 allows none of these in a link, and a link is kept exactly as written.
const FORBIDDEN_LINK_BYTES: [u8; 9] = *b"\"<>\\^`{|}";

// What marks an item of the European feeds as eligible, read from its article path. Read from
// the feeds' shapes; CORDIS confirmed against the live feed of 2026-12-13 (plan Task 3, step 6).
const ESO_RELEASE_PATH: &str = "/public/news/";
const HORIZON_ARTICLE_PATH: &str = "/horizon-magazine/";
const CORDIS_ARTICLE_PATH: &str = "/article/rcn/";
const JRC_RESEARCH_PATH: &str = "/jrc-news-and-updates/";

// Hacker News posts that are not headlines of the wider world: its own kinds of post, named by
// the title's prefix, and its job board (NEWS 4, owner decision 2026-12-14).
const HACKER_NEWS_OWN_POSTS: [&str; 4] = ["Ask HN", "Show HN", "Launch HN", "Tell HN"];
const HACKER_NEWS_HOST: &str = "news.ycombinator.com";
const HACKER_NEWS_JOBS_PATH: &str = "/jobs";

/// One headline of a feed, ready to show: plain text, a checked link and a whole day.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct NewsItem {
    pub feed: String,
    pub source: Source,
    pub field: Field,
    pub title: String,
    pub link: String,
    pub day: u32,
    pub first_sentence: Option<String>,
}

/// The items of one feed, newest first, at most `items_per_feed` of them.
pub fn parse(
    feed: &Feed,
    xml: &str,
    config: &NewsConfig,
    abbreviations: &[String],
) -> Result<Vec<NewsItem>, String> {
    read_items(feed, xml, config, abbreviations).map_err(|error| error.to_string())
}

/// Whether a headline can be shown as it stands: some text, with no markup delimiter, control
/// character or bidirectional override.
pub fn is_plain_text(text: &str) -> bool {
    !text.is_empty() && !text.chars().any(is_forbidden_in_plain_text)
}

/// The link to keep for an item of `feed`, or `None` when it may not be opened. It must be an
/// https link to one of the feed's exact article hosts, with no user info or other port, and
/// the feed's item filter must accept its path. Tracking parameters are removed and nothing
/// else changes; a link without any is returned as it was written.
pub fn checked_link(feed: &Feed, link: &str, config: &NewsConfig) -> Option<String> {
    if !is_url_safe_text(link) {
        return None;
    }
    let url = Url::parse(link).ok()?;
    let host_allowed = url
        .host_str()
        .is_some_and(|host| feed.link_hosts.iter().any(|allowed| allowed == host));
    let plain_https = url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none();
    let admitted = host_allowed && plain_https && admits_path(feed.filter, url.path());
    admitted.then(|| without_tracking(link, config))
}

/// Why a feed could not be read. Every case names the feed.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum ParseError {
    Gated { feed: String },
    Xml { feed: String, message: String },
    NotAFeed { feed: String, root: Option<String> },
    Truncated { feed: String, element: String },
}

impl fmt::Display for ParseError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Gated { feed } => {
                write!(out, "feed `{feed}`: needs written permission, never read")
            }
            Self::Xml { feed, message } => {
                write!(out, "feed `{feed}`: not well-formed XML: {message}")
            }
            Self::NotAFeed {
                feed,
                root: Some(root),
            } => write!(
                out,
                "feed `{feed}`: root <{root}> is neither <rss> nor <feed>"
            ),
            Self::NotAFeed { feed, root: None } => {
                write!(out, "feed `{feed}`: has no root element")
            }
            Self::Truncated { feed, element } => {
                write!(out, "feed `{feed}`: ends inside <{element}>")
            }
        }
    }
}

fn read_items(
    feed: &Feed,
    xml: &str,
    config: &NewsConfig,
    abbreviations: &[String],
) -> Result<Vec<NewsItem>, ParseError> {
    let document = read_document(feed, xml, Reading::Digest)?;
    let admission = Admission {
        feed,
        config,
        abbreviations,
        document: &document,
    };
    let admit = |entry: &RawEntry| admission.admit(entry);
    let mut items: Vec<NewsItem> = document.entries.iter().filter_map(admit).collect();
    items.sort_by_key(|item| Reverse(item.day));
    items.truncate(config.items_per_feed as usize);
    Ok(items)
}

/// What one pass over a feed's XML found, before any item is judged.
pub(crate) struct Document {
    format: Format,
    language: Option<String>,
    pub(crate) entries: Vec<RawEntry>,
}

/// One RSS item or Atom entry. Only tab summaries and content admit nested markup.
#[derive(Default)]
pub(crate) struct RawEntry {
    language: Option<String>,
    pub(crate) title: Option<String>,
    link: Option<String>,
    comments: Option<String>,
    published: Option<String>,
    updated: Option<String>,
    summary: Option<String>,
    content: Option<String>,
    reject_extract: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum EntryField {
    Title,
    Link,
    Comments,
    Published,
    Updated,
    Summary,
    Content,
    Language,
}

impl Document {
    /// The date as the feed's format writes it. An Atom entry's `published` is used when it is
    /// there, and `updated` only when it is not.
    pub(crate) fn day_of(&self, entry: &RawEntry) -> Option<u32> {
        match self.format {
            Format::Rss => day_from_rfc2822(entry.published.as_deref()?),
            Format::Atom => {
                let written = entry.published.as_deref().or(entry.updated.as_deref());
                day_from_rfc3339(written?)
            }
        }
    }
}

impl RawEntry {
    /// The address the row opens. A Hacker News row opens the item's discussion page, its
    /// `comments` link, never the article it points to; every other row opens the item's link.
    pub(crate) fn row_link(&self, source: Source) -> Option<&str> {
        match source {
            Source::HackerNews => self.comments.as_deref(),
            _ => self.link.as_deref(),
        }
    }

    pub(crate) fn extract_text(&self, source: Source) -> Option<&str> {
        if self.reject_extract {
            return None;
        }
        let text = self.summary.as_deref().or(self.content.as_deref())?;
        Some(if source == Source::Arxiv {
            after_abstract_marker(text)
        } else {
            text
        })
    }

    fn slot(&mut self, field: EntryField) -> &mut Option<String> {
        match field {
            EntryField::Title => &mut self.title,
            EntryField::Link => &mut self.link,
            EntryField::Comments => &mut self.comments,
            EntryField::Published => &mut self.published,
            EntryField::Updated => &mut self.updated,
            EntryField::Summary => &mut self.summary,
            EntryField::Content => &mut self.content,
            EntryField::Language => &mut self.language,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Format {
    Rss,
    Atom,
}

impl Format {
    fn of_root(name: &str) -> Option<Self> {
        match name {
            "rss" => Some(Self::Rss),
            "feed" => Some(Self::Atom),
            _ => None,
        }
    }
}

/// Where text read from an element is kept.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Target {
    DocumentLanguage,
    Entry(EntryField),
}

/// What an element is, judged by its path from the root.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Place {
    Entry,
    Text(Target),
    AtomLink,
    Other,
}

fn is_language_element(name: &str) -> bool {
    matches!(name, "language" | "dc:language")
}

fn rss_field(name: &str) -> Place {
    let field = match name {
        "title" => EntryField::Title,
        "link" => EntryField::Link,
        "comments" => EntryField::Comments,
        "pubDate" => EntryField::Published,
        "description" => EntryField::Summary,
        _ if is_language_element(name) => EntryField::Language,
        _ => return Place::Other,
    };
    Place::Text(Target::Entry(field))
}

fn atom_field(name: &str) -> Place {
    let field = match name {
        "link" => return Place::AtomLink,
        "title" => EntryField::Title,
        "published" => EntryField::Published,
        "updated" => EntryField::Updated,
        "summary" => EntryField::Summary,
        "content" => EntryField::Content,
        _ => return Place::Other,
    };
    Place::Text(Target::Entry(field))
}

fn place(format: Format, path: &[String]) -> Place {
    // The deepest recognised path is rss/channel/item/field.
    if path.len() > 4 {
        return Place::Other;
    }
    let names: Vec<&str> = path.iter().map(String::as_str).collect();
    match (format, names.as_slice()) {
        (Format::Rss, ["rss", "channel", "item"]) => Place::Entry,
        (Format::Atom, ["feed", "entry"]) => Place::Entry,
        (Format::Rss, ["rss", "channel", name]) if is_language_element(name) => {
            Place::Text(Target::DocumentLanguage)
        }
        (Format::Rss, ["rss", "channel", "item", name]) => rss_field(name),
        (Format::Atom, ["feed", "entry", name]) => atom_field(name),
        _ => Place::Other,
    }
}

/// The text of the element being read, built up as its text events arrive.
struct Capture {
    target: Target,
    depth: usize,
    text: Option<String>,
    extract: Option<ExtractKind>,
    visible: String,
}

impl Capture {
    fn new(
        target: Target,
        depth: usize,
        reading: Reading,
        format: Format,
        start: &BytesStart<'_>,
    ) -> Self {
        let mut capture = Self {
            target,
            depth,
            text: Some(String::new()),
            extract: None,
            visible: String::new(),
        };
        if reading == Reading::Tab
            && matches!(
                target,
                Target::Entry(EntryField::Summary | EntryField::Content)
            )
        {
            capture.extract = Some(match format {
                Format::Rss => ExtractKind::Html,
                Format::Atom => match start.try_get_attribute("type") {
                    Ok(None) => ExtractKind::Text,
                    Ok(Some(attr)) => match unescape(&utf8(&attr.value)).as_deref() {
                        Some("text") => ExtractKind::Text,
                        Some("html") => ExtractKind::Html,
                        Some("xhtml") => ExtractKind::Xhtml,
                        _ => ExtractKind::Unsupported,
                    },
                    Err(_) => ExtractKind::Unsupported,
                },
            });
        }
        capture
    }

    fn boundary(&mut self, name: Option<&str>) {
        let Some(kind) = self.extract else {
            if name.is_some() {
                self.spoil();
            }
            return;
        };
        if let Some(text) = &mut self.text {
            if kind.append(text, name, &mut self.visible).is_some() {
                text.clear();
            } else {
                self.spoil();
            }
        }
    }

    fn push_str(&mut self, piece: &str) {
        if let Some(text) = &mut self.text {
            text.push_str(piece);
        }
    }

    fn push(&mut self, character: char) {
        if let Some(text) = &mut self.text {
            text.push(character);
        }
    }

    /// The element held something other than text: nothing of it is kept.
    fn spoil(&mut self) {
        self.text = None;
    }

    fn into_value(self) -> Option<String> {
        let text = if self.extract.is_some() {
            self.visible
        } else {
            self.text?
        };
        let trimmed = text.trim_matches(XML_WHITESPACE);
        (!trimmed.is_empty()).then(|| trimmed.to_string())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reading {
    Digest,
    Tab,
}

pub(crate) fn read_document(
    feed: &Feed,
    xml: &str,
    reading: Reading,
) -> Result<Document, ParseError> {
    if feed.needs_written_permission {
        return Err(ParseError::Gated {
            feed: feed.id.clone(),
        });
    }
    let feed_id = feed.id.as_str();
    let mut reader = Reader::from_str(xml);
    let mut walker = Walker::new(feed_id, reading);
    loop {
        match reader.read_event() {
            Ok(Event::Eof) => return walker.finish(),
            Ok(event) => walker.accept(event)?,
            Err(error) => {
                return Err(ParseError::Xml {
                    feed: feed_id.to_string(),
                    message: error.to_string(),
                });
            }
        }
    }
}

/// Follows the elements of one feed and collects the text of the ones that matter.
struct Walker<'a> {
    reading: Reading,
    feed_id: &'a str,
    format: Option<Format>,
    path: Vec<String>,
    capture: Option<Capture>,
    document_language: Option<String>,
    entry: Option<RawEntry>,
    entries: Vec<RawEntry>,
}

impl<'a> Walker<'a> {
    fn new(feed_id: &'a str, reading: Reading) -> Self {
        Self {
            reading,
            feed_id,
            format: None,
            path: Vec::new(),
            capture: None,
            document_language: None,
            entry: None,
            entries: Vec::new(),
        }
    }

    fn accept(&mut self, event: Event<'_>) -> Result<(), ParseError> {
        match event {
            Event::Start(start) => self.open(&start)?,
            Event::Empty(start) => {
                self.open(&start)?;
                self.close();
            }
            Event::End(_) => self.close(),
            Event::Text(text) => self.text(&utf8(&text)),
            Event::CData(data) => self.text(&utf8(&data)),
            Event::GeneralRef(reference) => self.reference(&utf8(&reference)),
            // XML comments and processing instructions do not interrupt the HTML string.
            _ => {}
        }
        Ok(())
    }

    fn open(&mut self, start: &BytesStart<'_>) -> Result<(), ParseError> {
        let name = element_name(start);
        if let Some(capture) = &mut self.capture {
            capture.boundary(Some(&name));
            self.path.push(name);
            return Ok(());
        }
        self.path.push(name);
        let Some(format) = self.format else {
            return self.begin_document(start);
        };
        self.enter(format, start);
        Ok(())
    }

    fn begin_document(&mut self, start: &BytesStart<'_>) -> Result<(), ParseError> {
        let root = element_name(start);
        let Some(format) = Format::of_root(&root) else {
            return Err(ParseError::NotAFeed {
                feed: self.feed_id.to_string(),
                root: Some(root),
            });
        };
        self.format = Some(format);
        if format == Format::Atom {
            self.document_language = attribute(start, "xml:lang");
        }
        Ok(())
    }

    fn enter(&mut self, format: Format, start: &BytesStart<'_>) {
        let place = if self.reading == Reading::Tab
            && format == Format::Rss
            && self.path == ["rss", "channel", "item", "content:encoded"]
        {
            Place::Text(Target::Entry(EntryField::Content))
        } else {
            place(format, &self.path)
        };
        match place {
            Place::Entry => self.begin_entry(start),
            Place::Text(target) => {
                self.capture = Some(Capture::new(
                    target,
                    self.path.len(),
                    self.reading,
                    format,
                    start,
                ))
            }
            Place::AtomLink => self.read_atom_link(start),
            Place::Other => {}
        }
    }

    fn begin_entry(&mut self, start: &BytesStart<'_>) {
        let language = attribute(start, "xml:lang");
        self.entry = Some(RawEntry {
            language,
            ..RawEntry::default()
        });
    }

    /// An Atom link carries its address in `href`. Only the `alternate` link, or one with no
    /// `rel`, is the article.
    fn read_atom_link(&mut self, start: &BytesStart<'_>) {
        let Some(entry) = self.entry.as_mut() else {
            return;
        };
        let is_alternate = attribute(start, "rel").is_none_or(|rel| rel == "alternate");
        if is_alternate {
            keep_first(&mut entry.link, attribute(start, "href"));
        }
    }

    fn text(&mut self, piece: &str) {
        if let Some(capture) = self.capture_here() {
            capture.push_str(piece);
        }
    }

    fn reference(&mut self, name: &str) {
        let Some(capture) = self.capture_here() else {
            return;
        };
        match resolve_reference(name) {
            Some(character) => capture.push(character),
            None if capture.extract.is_some() => {
                if let Some(text) = quick_xml::escape::resolve_html5_entity(name) {
                    capture.push_str(text);
                } else {
                    capture.spoil();
                }
            }
            None => capture.spoil(),
        }
    }

    /// Only tab extracts may include text from nested elements.
    fn capture_here(&mut self) -> Option<&mut Capture> {
        let capture = self.capture.as_mut()?;
        if capture.depth == self.path.len() {
            return Some(capture);
        }
        capture.extract.is_some().then_some(capture)
    }

    fn close(&mut self) {
        let depth = self.path.len();
        if let Some(capture) = self.capture.take_if(|capture| capture.depth == depth) {
            self.store_capture(capture);
        } else if let Some(capture) = &mut self.capture {
            capture.boundary(self.path.last().map(String::as_str));
        } else if self.closes_entry() {
            self.entries.extend(self.entry.take());
        }
        self.path.pop();
    }

    fn closes_entry(&self) -> bool {
        let format = self.format;
        format.is_some_and(|format| place(format, &self.path) == Place::Entry)
    }

    fn store_capture(&mut self, mut capture: Capture) {
        let target = capture.target;
        if capture.extract.is_some() {
            capture.boundary(None);
            if capture.text.is_none() {
                if let Some(entry) = &mut self.entry {
                    entry.reject_extract = true;
                }
                return;
            }
        }
        self.store(target, capture.into_value());
    }

    fn store(&mut self, target: Target, value: Option<String>) {
        let slot = match target {
            Target::DocumentLanguage => Some(&mut self.document_language),
            Target::Entry(field) => self.entry.as_mut().map(|entry| entry.slot(field)),
        };
        if let Some(slot) = slot {
            keep_first(slot, value);
        }
    }

    fn finish(self) -> Result<Document, ParseError> {
        let feed = self.feed_id.to_string();
        let Some(format) = self.format else {
            return Err(ParseError::NotAFeed { feed, root: None });
        };
        if let Some(element) = self.path.last() {
            let element = element.clone();
            return Err(ParseError::Truncated { feed, element });
        }
        Ok(Document {
            format,
            language: self.document_language,
            entries: self.entries,
        })
    }
}

fn keep_first(slot: &mut Option<String>, value: Option<String>) {
    if slot.is_none() {
        *slot = value;
    }
}

/// The reader's input is a `&str`, so this never replaces anything.
fn utf8(bytes: &[u8]) -> Cow<'_, str> {
    String::from_utf8_lossy(bytes)
}

fn element_name(start: &BytesStart<'_>) -> String {
    utf8(start.name().as_ref()).into_owned()
}

/// An attribute's value with its entities decoded; `None` when it is absent or cannot be decoded.
fn attribute(start: &BytesStart<'_>, name: &str) -> Option<String> {
    let found = start.try_get_attribute(name).ok()??;
    unescape(&utf8(&found.value))
}

/// The text with every `&name;` replaced; `None` when one cannot be.
fn unescape(raw: &str) -> Option<String> {
    let mut decoded = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(start) = rest.find('&') {
        decoded.push_str(&rest[..start]);
        let (name, after) = rest[start + 1..].split_once(';')?;
        decoded.push(resolve_reference(name)?);
        rest = after;
    }
    decoded.push_str(rest);
    Some(decoded)
}

/// The character an entity or character reference stands for, given its name without `&` and
/// `;`. Only the five entities XML defines are known.
fn resolve_reference(name: &str) -> Option<char> {
    match name {
        "lt" => Some('<'),
        "gt" => Some('>'),
        "amp" => Some('&'),
        "apos" => Some('\''),
        "quot" => Some('"'),
        _ => resolve_character_reference(name.strip_prefix('#')?),
    }
}

fn resolve_character_reference(number: &str) -> Option<char> {
    let (radix, digits) = match number.strip_prefix('x') {
        Some(hexadecimal) => (16, hexadecimal),
        None => (10, number),
    };
    if digits.is_empty() || !digits.chars().all(|digit| digit.is_digit(radix)) {
        return None;
    }
    char::from_u32(u32::from_str_radix(digits, radix).ok()?)
}

/// Judges the entries of one document against one feed's rules.
struct Admission<'a> {
    feed: &'a Feed,
    config: &'a NewsConfig,
    abbreviations: &'a [String],
    document: &'a Document,
}

impl Admission<'_> {
    fn admit(&self, entry: &RawEntry) -> Option<NewsItem> {
        if !self.speaks_english(entry) {
            return None;
        }
        let title = entry.title.as_deref().filter(|text| is_plain_text(text))?;
        if self.is_post_left_out(entry, title) {
            return None;
        }
        let link = checked_link(self.feed, entry.row_link(self.feed.source)?, self.config)?;
        let day = self.document.day_of(entry)?;
        let field = self.field_of(title)?;
        Some(NewsItem {
            feed: self.feed.id.clone(),
            source: self.feed.source,
            field,
            title: title.to_string(),
            link,
            day,
            first_sentence: self.first_sentence_of(entry),
        })
    }

    /// The item's own language, else the feed's, else the endpoint's: English metadata of either
    /// kind, or no metadata from a verified English-only endpoint. Explicit non-English
    /// metadata always loses.
    fn speaks_english(&self, entry: &RawEntry) -> bool {
        let own = entry.language.as_deref();
        let inherited = self.document.language.as_deref();
        match own.or(inherited) {
            Some(language) => is_english_tag(language),
            None => self.feed.english_endpoint,
        }
    }

    /// The feed's fixed field, or the one its keywords give the headline.
    fn field_of(&self, title: &str) -> Option<Field> {
        let keyword_field = || tag(title, &self.feed.keyword_fields, &self.config.keywords);
        self.feed.field.or_else(keyword_field)
    }

    /// Hacker News's own posts (Ask, Show, Launch and Tell HN) and its job posts are left out.
    fn is_post_left_out(&self, entry: &RawEntry, title: &str) -> bool {
        self.feed.source == Source::HackerNews
            && (is_hacker_news_own_post(title) || is_hacker_news_job(entry))
    }

    /// arXiv's metadata is CC0, so its first sentence may be shown; no other source's text is.
    fn first_sentence_of(&self, entry: &RawEntry) -> Option<String> {
        if self.feed.source != Source::Arxiv {
            return None;
        }
        let summary = collapse_whitespace(entry.summary.as_deref()?);
        let sentence = first_sentence(after_abstract_marker(&summary), self.abbreviations);
        let max_words = self.config.first_sentence_max_words;
        let showable = is_showable_sentence(sentence, max_words);
        showable.then(|| sentence.to_string())
    }
}

fn is_hacker_news_own_post(title: &str) -> bool {
    let mut kinds = HACKER_NEWS_OWN_POSTS.iter();
    kinds.any(|kind| starts_with_ignore_case(title, kind))
}

/// A job post has no discussion page, or links to the job board.
fn is_hacker_news_job(entry: &RawEntry) -> bool {
    let to_job_board = entry.link.as_deref().is_some_and(is_hacker_news_job_board);
    entry.comments.is_none() || to_job_board
}

fn is_hacker_news_job_board(link: &str) -> bool {
    let Ok(url) = Url::parse(link) else {
        return false;
    };
    url.host_str() == Some(HACKER_NEWS_HOST) && url.path() == HACKER_NEWS_JOBS_PATH
}

fn is_english_tag(language: &str) -> bool {
    let primary = language.split(['-', '_']).next().unwrap_or_default();
    primary.eq_ignore_ascii_case("en")
}

fn collapse_whitespace(text: &str) -> String {
    text.split_ascii_whitespace().collect::<Vec<_>>().join(" ")
}

/// arXiv writes `arXiv:<id> Announce Type: <kind> Abstract: <text>`.
fn after_abstract_marker(summary: &str) -> &str {
    match summary.split_once(ARXIV_ABSTRACT_MARKER) {
        Some((_, abstract_text)) => abstract_text,
        None => summary,
    }
}

fn is_printable_ascii(character: char) -> bool {
    character == ' ' || character.is_ascii_graphic()
}

fn is_showable_sentence(sentence: &str, max_words: u32) -> bool {
    let printable = sentence.chars().all(is_printable_ascii);
    let plain = !sentence.contains(TEX_AND_MARKUP);
    !sentence.is_empty() && printable && plain && words(sentence) <= max_words
}

fn is_bidi_override(character: char) -> bool {
    matches!(character, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

pub(crate) fn is_forbidden_in_plain_text(character: char) -> bool {
    matches!(character, '<' | '>') || character.is_control() || is_bidi_override(character)
}

fn is_allowed_in_link(byte: u8) -> bool {
    byte.is_ascii_graphic() && !FORBIDDEN_LINK_BYTES.contains(&byte)
}

fn is_url_safe_text(link: &str) -> bool {
    link.bytes().all(is_allowed_in_link)
}

fn admits_path(filter: ItemFilter, path: &str) -> bool {
    match filter {
        ItemFilter::Editorial => true,
        ItemFilter::EsoRelease => path.starts_with(ESO_RELEASE_PATH),
        ItemFilter::HorizonArticle => path.contains(HORIZON_ARTICLE_PATH),
        ItemFilter::CordisEditorial => path.starts_with(CORDIS_ARTICLE_PATH),
        ItemFilter::JrcResearch => path.starts_with(JRC_RESEARCH_PATH),
    }
}

/// The link without its tracking parameters, the other query pairs kept raw and in order; the
/// link as written when it has none.
fn without_tracking(link: &str, config: &NewsConfig) -> String {
    let (before_fragment, fragment) = split_at_first(link, '#');
    let (base, query) = split_at_first(before_fragment, '?');
    let Some(query) = query else {
        return link.to_string();
    };
    let (kept, tracking): (Vec<&str>, Vec<&str>) = query
        .split('&')
        .partition(|pair| !is_tracking_pair(pair, config));
    if tracking.is_empty() {
        return link.to_string();
    }
    let mut cleaned = base.to_string();
    if !kept.is_empty() {
        cleaned.push('?');
        cleaned.push_str(&kept.join("&"));
    }
    if let Some(fragment) = fragment {
        cleaned.push('#');
        cleaned.push_str(fragment);
    }
    cleaned
}

fn split_at_first(text: &str, separator: char) -> (&str, Option<&str>) {
    match text.split_once(separator) {
        Some((before, after)) => (before, Some(after)),
        None => (text, None),
    }
}

fn is_tracking_pair(pair: &str, config: &NewsConfig) -> bool {
    let (key, _) = pair.split_once('=').unwrap_or((pair, ""));
    let is_named = |name: &String| key.eq_ignore_ascii_case(name);
    let is_prefixed = |prefix: &String| starts_with_ignore_case(key, prefix);
    config.tracking_keys.iter().any(is_named) || config.tracking_prefixes.iter().any(is_prefixed)
}

fn starts_with_ignore_case(text: &str, prefix: &str) -> bool {
    let head = text.get(..prefix.len());
    head.is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::date::iso_date;
    use crate::feeds::builtin_config;
    use af_cards::price::builtin_band;
    use std::collections::BTreeSet;

    const MATERIALS: &str = include_str!("../tests/fixtures/physorg-materials.xml");
    const PHYSICS: &str = include_str!("../tests/fixtures/physorg-physics.xml");
    const BIOLOGY: &str = include_str!("../tests/fixtures/physorg-biology.xml");
    const SPACE: &str = include_str!("../tests/fixtures/physorg-space.xml");
    const QUANT_PH: &str = include_str!("../tests/fixtures/arxiv-quant-ph.xml");
    const NASA: &str = include_str!("../tests/fixtures/nasa-science.xml");
    const HACKER_NEWS: &str = include_str!("../tests/fixtures/hackernews.xml");
    const ATOM: &str = include_str!("../tests/fixtures/atom-sample.xml");
    const BROKEN: &str = include_str!("../tests/fixtures/broken.xml");
    const ESO: &str = include_str!("../tests/fixtures/eso-press.xml");
    const WEBB: &str = include_str!("../tests/fixtures/esa-webb.xml");
    const HUBBLE: &str = include_str!("../tests/fixtures/esa-hubble.xml");
    const HORIZON: &str = include_str!("../tests/fixtures/horizon.xml");
    const CORDIS: &str = include_str!("../tests/fixtures/cordis.xml");
    const JRC: &str = include_str!("../tests/fixtures/jrc.xml");

    const WALK_FIXTURES: [(&str, &str); 7] = [
        ("physorg-materials", MATERIALS),
        ("physorg-physics", PHYSICS),
        ("physorg-biology", BIOLOGY),
        ("physorg-space", SPACE),
        ("arxiv-quant-ph", QUANT_PH),
        ("nasa-science", NASA),
        ("hackernews", HACKER_NEWS),
    ];
    const EUROPEAN_FIXTURES: [(&str, &str); 6] = [
        ("eso-press", ESO),
        ("esa-webb", WEBB),
        ("esa-hubble", HUBBLE),
        ("horizon", HORIZON),
        ("cordis", CORDIS),
        ("jrc", JRC),
    ];
    /// 2026-12-01 and 2026-12-10 as days: the span the walk fixtures are dated in.
    const FIRST_STAGED_DAY: u32 = 20788;
    const LAST_STAGED_DAY: u32 = 20797;

    fn abbreviations() -> Vec<String> {
        builtin_band().text.abbreviations
    }

    fn parse_fixture(id: &str, xml: &str) -> Vec<NewsItem> {
        let config = builtin_config().unwrap();
        let feed = config.feed(id).unwrap();
        parse(feed, xml, &config, &abbreviations()).unwrap()
    }

    fn titles(items: &[NewsItem]) -> Vec<&str> {
        items.iter().map(|item| item.title.as_str()).collect()
    }

    fn dates(items: &[NewsItem]) -> Vec<String> {
        items.iter().map(|item| iso_date(item.day)).collect()
    }

    fn shown(items: &[NewsItem]) -> Vec<(Field, &str, &str)> {
        items
            .iter()
            .map(|item| (item.field, item.title.as_str(), item.link.as_str()))
            .collect()
    }

    fn rss_item(title_xml: &str, number: u32, date: &str) -> String {
        format!(
            "<item><title>{title_xml}</title>\
             <link>https://phys.org/news/2026-12-inline-{number}.html</link>\
             <pubDate>{date} 10:00:00 +0000</pubDate></item>"
        )
    }

    fn rss(items: &[String]) -> String {
        let items = items.concat();
        format!("<rss><channel><language>en-us</language>{items}</channel></rss>")
    }

    #[test]
    fn an_rss_feed_gives_items_with_headlines_as_published() {
        let items = parse_fixture("physorg-materials", MATERIALS);
        assert_eq!(
            titles(&items),
            [
                "Coatings that heal their own scratches in daylight",
                "A lattice lighter than the foam it replaces",
                "Ceramic fibres that bend without breaking",
            ]
        );
        assert_eq!(dates(&items), ["2026-12-09", "2026-12-06", "2026-12-02"]);
        assert_eq!(
            items[0].link,
            "https://phys.org/news/2026-12-fixture-4.html"
        );
        for item in &items {
            assert_eq!(item.feed, "physorg-materials");
            assert_eq!((item.field, item.source), (Field::MAT, Source::PhysOrg));
            assert_eq!(item.first_sentence, None);
        }
    }

    #[test]
    fn a_headline_with_markup_is_dropped_and_entities_are_decoded() {
        let items = parse_fixture("physorg-physics", PHYSICS);
        assert_eq!(
            titles(&items),
            [
                "Spin & charge share a single wire",
                "Light & sound meet inside a crystal",
                "A magnet that changes its mind when warmed",
            ]
        );
        assert!(items.iter().all(|item| !item.title.contains('<')));
    }

    #[test]
    fn a_title_that_is_not_plain_text_is_left_out_and_never_edited() {
        let items = [
            rss_item("Fine headline", 1, "Wed, 09 Dec 2026"),
            rss_item("Nested <b>markup</b> here", 2, "Wed, 09 Dec 2026"),
            rss_item("Undefined&nbsp;entity", 3, "Wed, 09 Dec 2026"),
            rss_item("Bell&#7; rings", 4, "Wed, 09 Dec 2026"),
            rss_item("Flip &#x202E;this", 5, "Wed, 09 Dec 2026"),
            rss_item("   ", 6, "Wed, 09 Dec 2026"),
            rss_item("\n   Padded headline\n  ", 7, "Wed, 09 Dec 2026"),
        ];
        let items = parse_fixture("physorg-materials", &rss(&items));
        assert_eq!(titles(&items), ["Fine headline", "Padded headline"]);
    }

    #[test]
    fn items_with_a_link_to_another_host_or_not_https_are_dropped() {
        let items = parse_fixture("physorg-physics", PHYSICS);
        assert_eq!(items.len(), 3);
        for item in &items {
            assert!(item.link.starts_with("https://phys.org/"), "{}", item.link);
            assert!(!item.link.contains("fixture-10"), "{}", item.link);
        }
        let config = builtin_config().unwrap();
        let mut feed = config.feed("physorg-physics").unwrap().clone();
        feed.link_hosts = vec!["example.org".to_string()];
        let elsewhere = parse(&feed, PHYSICS, &config, &abbreviations()).unwrap();
        assert!(elsewhere.is_empty());
    }

    #[test]
    fn items_without_a_date_are_dropped() {
        let xml = rss(&[
            rss_item("Dated", 1, "Wed, 09 Dec 2026"),
            "<item><title>Undated</title>\
             <link>https://phys.org/news/2026-12-inline-2.html</link></item>"
                .to_string(),
            rss_item("Vague", 3, "yesterday"),
        ]);
        let items = parse_fixture("physorg-materials", &xml);
        assert_eq!(titles(&items), ["Dated"]);
    }

    #[test]
    fn an_atom_feed_gives_items_from_its_alternate_links() {
        let items = parse_fixture("arxiv-quant-ph", ATOM);
        let links: Vec<&str> = items.iter().map(|item| item.link.as_str()).collect();
        assert_eq!(
            links,
            [
                "https://arxiv.org/abs/2612.000026",
                "https://arxiv.org/abs/2612.000027",
            ]
        );
        assert_eq!(dates(&items), ["2026-12-09", "2026-12-05"]);
        assert_eq!(
            titles(&items),
            [
                "An atom entry with two links",
                "An atom entry with only an updated date",
            ]
        );
        let sentences: Vec<Option<&str>> = items
            .iter()
            .map(|item| item.first_sentence.as_deref())
            .collect();
        assert_eq!(
            sentences,
            [
                Some("A short atom summary."),
                Some("Entry two has an abstract marker."),
            ]
        );
    }

    #[test]
    fn an_arxiv_item_gets_its_first_sentence_without_the_announce_prefix() {
        let items = parse_fixture("arxiv-quant-ph", QUANT_PH);
        assert_eq!(items.len(), 2);
        let sentence = "We show that a ring of twelve trapped ions can hold a quantum state \
                        for a long time.";
        assert_eq!(items[0].first_sentence.as_deref(), Some(sentence));
        assert_eq!(items[1].first_sentence, None);
        for item in &items {
            assert_eq!((item.field, item.source), (Field::PHY, Source::Arxiv));
        }
    }

    #[test]
    fn a_long_arxiv_first_sentence_is_not_shown() {
        let mut config = builtin_config().unwrap();
        config.first_sentence_max_words = 5;
        let feed = config.feed("arxiv-quant-ph").unwrap();
        let items = parse(feed, QUANT_PH, &config, &abbreviations()).unwrap();
        assert!(items.iter().all(|item| item.first_sentence.is_none()));
    }

    #[test]
    fn the_newest_items_per_feed_are_kept() {
        let mut config = builtin_config().unwrap();
        config.items_per_feed = 2;
        let feed = config.feed("physorg-materials").unwrap();
        let items = parse(feed, MATERIALS, &config, &abbreviations()).unwrap();
        assert_eq!(dates(&items), ["2026-12-09", "2026-12-06"]);

        let unsorted = rss(&[
            rss_item("A", 1, "Sat, 05 Dec 2026"),
            rss_item("B", 2, "Wed, 09 Dec 2026"),
            rss_item("C", 3, "Wed, 09 Dec 2026"),
            rss_item("D", 4, "Mon, 07 Dec 2026"),
        ]);
        let items = parse(feed, &unsorted, &config, &abbreviations()).unwrap();
        assert_eq!(titles(&items), ["B", "C"]);
    }

    #[test]
    fn a_broken_feed_is_an_error_naming_the_feed() {
        let config = builtin_config().unwrap();
        let feed = config.feed("physorg-materials").unwrap();
        let mismatched = "<rss><channel></rss>";
        for xml in [
            BROKEN,
            "",
            "plain words",
            "<html><body/></html>",
            mismatched,
        ] {
            let error = parse(feed, xml, &config, &[]).unwrap_err();
            assert!(error.contains("physorg-materials"), "{error}");
        }
    }

    #[test]
    fn a_permission_gated_feed_is_never_read() {
        let config = builtin_config().unwrap();
        let gated = config.feed("esa-space-science").unwrap();
        let error = parse(gated, MATERIALS, &config, &[]).unwrap_err();
        assert!(error.contains("esa-space-science"), "{error}");
        assert!(error.contains("permission"), "{error}");
    }

    #[test]
    fn language_metadata_decides_which_items_are_english() {
        let config = builtin_config().unwrap();
        let mut feed = config.feed("physorg-materials").unwrap().clone();
        let cases = [
            ("<language>en-us</language>", "", false, 1),
            ("<language>EN</language>", "", false, 1),
            ("<language>de</language>", "", false, 0),
            (
                "<language>de</language>",
                "<language>en_GB</language>",
                false,
                1,
            ),
            (
                "<language>en</language>",
                "<dc:language>fr</dc:language>",
                false,
                0,
            ),
            ("", "", false, 0),
            ("", "", true, 1),
            ("", "<language>de</language>", true, 0),
        ];
        for (channel, item, english_endpoint, expected) in cases {
            feed.english_endpoint = english_endpoint;
            let xml = format!(
                "<rss><channel>{channel}<item><title>Only</title>\
                 <link>https://phys.org/news/2026-12-inline-1.html</link>\
                 <pubDate>Wed, 09 Dec 2026 10:00:00 +0000</pubDate>{item}</item>\
                 </channel></rss>"
            );
            let items = parse(&feed, &xml, &config, &[]).unwrap();
            let case = (channel, item, english_endpoint);
            assert_eq!(items.len(), expected, "{case:?}");
        }
    }

    #[test]
    fn the_walk_fixtures_give_items_dated_inside_the_staging_span() {
        for (id, xml) in WALK_FIXTURES {
            let items = parse_fixture(id, xml);
            let days: BTreeSet<u32> = items.iter().map(|item| item.day).collect();
            assert!(items.len() >= 2, "{id} gives {} items", items.len());
            assert_eq!(days.len(), items.len(), "{id}: two items share a day");
            for day in days {
                let staged = (FIRST_STAGED_DAY..=LAST_STAGED_DAY).contains(&day);
                assert!(staged, "{id}: {} is outside the span", iso_date(day));
            }
        }
    }

    #[test]
    fn no_two_fixture_items_share_a_headline_or_a_link() {
        let mut seen_titles = BTreeSet::new();
        let mut seen_links = BTreeSet::new();
        for (id, xml) in WALK_FIXTURES.into_iter().chain(EUROPEAN_FIXTURES) {
            for item in parse_fixture(id, xml) {
                let new_title = seen_titles.insert(item.title.to_ascii_lowercase());
                assert!(new_title, "{id}: `{}` repeats", item.title);
                let new_link = seen_links.insert(item.link.clone());
                assert!(new_link, "{id}: {} repeats", item.link);
            }
        }
    }

    #[test]
    fn all_six_european_fixtures_keep_only_eligible_english_items() {
        let site = "https://projects.research-and-innovation.ec.europa.eu";
        let eso = parse_fixture("eso-press", ESO);
        assert_eq!(
            shown(&eso),
            [
                (
                    Field::PLA,
                    "Ice on Europa\u{2019}s crust",
                    "https://www.eso.org/public/news/eso-fixture-28/"
                ),
                (
                    Field::PLA,
                    "A young star that blinks every few days",
                    "https://www.eso.org/public/news/eso-fixture-29/"
                ),
            ]
        );
        let webb = parse_fixture("esa-webb", WEBB);
        assert_eq!(
            shown(&webb),
            [
                (
                    Field::PLA,
                    "Science Release: A dusty ring around a young star",
                    "https://esawebb.org/news/weic-fixture-31/"
                ),
                (
                    Field::PLA,
                    "Science Release: Two galaxies in a slow embrace",
                    "https://esawebb.org/news/weic-fixture-32/"
                ),
            ]
        );
        let hubble = parse_fixture("esa-hubble", HUBBLE);
        assert_eq!(
            shown(&hubble),
            [(
                Field::PLA,
                "Hubble Release: A cluster that outshines its neighbours",
                "https://esahubble.org/news/heic-fixture-35/"
            )]
        );
        let horizon = parse_fixture("horizon", HORIZON);
        let horizon_link = format!("{site}/en/horizon-magazine/fixture-37");
        assert_eq!(
            shown(&horizon),
            [(
                Field::MAT,
                "A perovskite film for windows that make power",
                horizon_link.as_str()
            )]
        );
        let cordis = parse_fixture("cordis", CORDIS);
        assert_eq!(
            shown(&cordis),
            [(
                Field::BIO,
                "Biodiversity counts get a new pair of eyes",
                "https://cordis.europa.eu/article/rcn/42-fixture/en"
            )]
        );
        let jrc = parse_fixture("jrc", JRC);
        let jrc_site = "https://joint-research-centre.ec.europa.eu/jrc-news-and-updates";
        let jrc_links = [46, 47, 48, 49].map(|n| format!("{jrc_site}/fixture-{n}_en"));
        assert_eq!(
            shown(&jrc),
            [
                (
                    Field::ENG,
                    "Bridge monitoring with cheap sensors on three crossings",
                    jrc_links[0].as_str()
                ),
                (
                    Field::PLA,
                    "Earth observation shows a greener spring",
                    jrc_links[1].as_str()
                ),
                (
                    Field::COM,
                    "Machine learning reads thousands of old survey sheets",
                    jrc_links[2].as_str()
                ),
                (
                    Field::BIO,
                    "Biodiversity data gets a shared home",
                    jrc_links[3].as_str()
                ),
            ]
        );
        for items in [&eso, &webb, &hubble, &horizon, &cordis, &jrc] {
            assert!(items.iter().all(|item| item.first_sentence.is_none()));
        }
    }

    #[test]
    fn european_items_without_language_metadata_need_a_verified_english_endpoint() {
        let config = builtin_config().unwrap();
        let mut jrc = config.feed("jrc").unwrap().clone();
        jrc.english_endpoint = true;
        let items = parse(&jrc, JRC, &config, &[]).unwrap();
        let last = items.last().map(|item| item.title.as_str());
        assert_eq!(items.len(), 5);
        assert_eq!(last, Some("Earth observation for winter harvest planning"));

        let mut webb = config.feed("esa-webb").unwrap().clone();
        webb.english_endpoint = true;
        let items = parse(&webb, WEBB, &config, &[]).unwrap();
        assert_eq!(items.len(), 2, "explicit French still loses");
    }

    #[test]
    fn article_allowlists_are_exact_and_tracking_is_stripped() {
        let config = builtin_config().unwrap();
        let physorg = config.feed("physorg-materials").unwrap();
        let horizon = config.feed("horizon").unwrap();
        let site = "https://projects.research-and-innovation.ec.europa.eu";

        for refused in [
            "https://sub.phys.org/news/a.html",
            "https://phys.org.example.net/news/a.html",
            "https://notphys.org/news/a.html",
            "https://phys.org@example.net/news/a.html",
            "https://example.net@phys.org/news/a.html",
            "https://phys.org:8443/news/a.html",
            "http://phys.org/news/a.html",
            "javascript:alert(1)",
            "https://phys.org/news/a b.html",
            "https://phys.org/news/a.html\n",
            "",
        ] {
            assert_eq!(checked_link(physorg, refused, &config), None, "{refused}");
        }
        let faked = [
            format!("{site}/en/events/fixture-38"),
            format!("{site}/en/events/fixture-38?next=/horizon-magazine/x"),
            format!("{site}/en/events/fixture-38#/horizon-magazine/x"),
            "https://www.youtube.com/watch?v=fixture-40".to_string(),
        ];
        for refused in &faked {
            assert_eq!(checked_link(horizon, refused, &config), None, "{refused}");
        }
        let article = format!("{site}/en/horizon-magazine/fixture-37");
        assert_eq!(checked_link(horizon, &article, &config), Some(article));

        let tracked = [
            (
                "https://phys.org/news/a.html?WT.mc_id=feed&id=7&utm_source=rss&pk_campaign=x",
                "https://phys.org/news/a.html?id=7",
            ),
            (
                "https://phys.org/news/a.html?utm_source=rss",
                "https://phys.org/news/a.html",
            ),
            (
                "https://phys.org/news/a.html?utm_medium=x&b=2#top",
                "https://phys.org/news/a.html?b=2#top",
            ),
            (
                "https://phys.org/news/a.html?UTM_Source=rss&wt.mc_id=1&Keep=1",
                "https://phys.org/news/a.html?Keep=1",
            ),
        ];
        for (link, cleaned) in tracked {
            let kept = checked_link(physorg, link, &config);
            assert_eq!(kept.as_deref(), Some(cleaned), "{link}");
        }
        for clean in [
            "https://phys.org/news/a.html",
            "https://phys.org/news/a.html?b=2&a=1#top",
            "https://phys.org/news/a.html?my_utm_source=1&xpk_a=2",
        ] {
            let kept = checked_link(physorg, clean, &config);
            assert_eq!(kept.as_deref(), Some(clean), "{clean}");
        }
    }

    fn hacker_news_item(title: &str, link: &str, comments: Option<&str>) -> String {
        let comments = comments.map(|url| format!("<comments>{url}</comments>"));
        let comments = comments.unwrap_or_default();
        format!(
            "<item><title>{title}</title><link>{link}</link>\
             <pubDate>Wed, 09 Dec 2026 10:00:00 +0000</pubDate>{comments}</item>"
        )
    }

    fn hacker_news_feed(items: &[String]) -> String {
        let items = items.concat();
        format!("<rss version=\"2.0\"><channel>{items}</channel></rss>")
    }

    fn discussion_page(id: u32) -> String {
        format!("https://news.ycombinator.com/item?id={id}")
    }

    #[test]
    fn a_hacker_news_row_opens_its_discussion_page_not_the_article() {
        let items = parse_fixture("hackernews", HACKER_NEWS);
        let links = [46000001, 46000002, 46000010].map(discussion_page);
        assert_eq!(
            shown(&items),
            [
                (
                    Field::ENG,
                    "Grid-scale energy storage in disused mine shafts",
                    links[0].as_str()
                ),
                (
                    Field::COM,
                    "A compiler that proves its own optimisations",
                    links[1].as_str()
                ),
                (
                    Field::COM,
                    "Neural networks that sort recycling by sound",
                    links[2].as_str()
                ),
            ]
        );
        for item in &items {
            assert_eq!(item.source, Source::HackerNews);
            assert_eq!(item.first_sentence, None);
        }
        let discussion_elsewhere = hacker_news_item(
            "The physics of sand dunes",
            &discussion_page(8),
            Some("https://example.com/item?id=8"),
        );
        let feed = hacker_news_feed(&[discussion_elsewhere]);
        assert!(parse_fixture("hackernews", &feed).is_empty());
    }

    #[test]
    fn hacker_news_own_posts_and_job_posts_are_dropped() {
        let discussion = discussion_page(7);
        let article = "https://example.com/physics-of-sand";
        let job_board = "https://news.ycombinator.com/jobs";
        let comments = Some(discussion.as_str());
        let dropped = [
            hacker_news_item("Ask HN: Is physics still fun?", &discussion, comments),
            hacker_news_item("Show HN: A physics toy for the browser", article, comments),
            hacker_news_item("Launch HN: Physics tutors (YC W27)", article, comments),
            hacker_news_item(
                "Tell HN: My physics notes are online",
                &discussion,
                comments,
            ),
            hacker_news_item("A physics start-up wants a lead", article, None),
            hacker_news_item("Physics roles at a fixture start-up", job_board, comments),
        ];
        for item in &dropped {
            let feed = hacker_news_feed(std::slice::from_ref(item));
            assert!(parse_fixture("hackernews", &feed).is_empty(), "{item}");
        }
        let kept = hacker_news_item("The physics of sand dunes", article, comments);
        let items = parse_fixture("hackernews", &hacker_news_feed(&[kept]));
        let expected = (Field::PHY, "The physics of sand dunes", discussion.as_str());
        assert_eq!(shown(&items), [expected]);

        let not_hacker_news = rss(&[rss_item("Ask HN readers about moss", 1, "Wed, 09 Dec 2026")]);
        let items = parse_fixture("physorg-materials", &not_hacker_news);
        assert_eq!(titles(&items), ["Ask HN readers about moss"]);
    }

    #[test]
    fn plain_text_refuses_markup_control_characters_and_bidi_overrides() {
        for refused in [
            "",
            "<b>Bold</b>",
            "a > b",
            "two\nlines",
            "bell\u{7}",
            "flip\u{202e}text",
            "isolate\u{2066}text",
        ] {
            assert!(!is_plain_text(refused), "{refused:?}");
        }
        for accepted in [
            "Ice on Europa\u{2019}s crust",
            "Spin & charge",
            "Caf\u{e9} \u{201c}quoted\u{201d} \u{2013} dash",
        ] {
            assert!(is_plain_text(accepted), "{accepted:?}");
        }
    }
}
