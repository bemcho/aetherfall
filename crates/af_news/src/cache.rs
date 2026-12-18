//! The digest cache on disk: the items of every feed, when each feed was last fetched and when it
//! was last attempted, the merge after a fetch and the digest a source set shows offline
//! (NEWS 3, 5, 6).

use crate::date::day_of;
use crate::feeds::{NewsConfig, SelectRules};
use crate::parse::NewsItem;
use crate::select::{Digest, select};
use crate::{NewsSources, TabItem};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// The cache file's contents: each feed's items and the Unix seconds of its last fetch and last
/// attempt, by feed ID. The attempt times are what the 24-hour fetch rule reads (NEWS 6).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Cache {
    pub attempted_s: BTreeMap<String, u64>,
    pub fetched_s: BTreeMap<String, u64>,
    pub items: Vec<NewsItem>,
    #[serde(default)]
    pub tab_items: BTreeMap<String, Vec<TabItem>>,
}

/// A digest and how many days before `today` its newest fetch was; 0 when the clock is behind
/// that fetch.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Shown {
    pub digest: Digest,
    pub age_days: u32,
}

/// The cache at `path`, or `None` when there is no file yet. A file that cannot be read or holds
/// no cache is an error naming the path, never a panic (a broken cache must not crash the game).
pub fn read(path: &Path) -> Result<Option<Cache>, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
    };
    ron::from_str(&text)
        .map(Some)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))
}

/// Writes the cache at `path` whole: `<file name>.tmp` beside it, then a rename, so a crash leaves
/// either the old cache or the new one and never half of either. A missing folder is created.
pub fn write(path: &Path, cache: &Cache) -> Result<(), String> {
    write_ron(path, cache)
}

pub(crate) fn write_ron(path: &Path, value: &impl Serialize) -> Result<(), String> {
    create_folder(path)?;
    let text = ron::ser::to_string_pretty(value, pretty_ron())
        .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    let temporary = temporary_path(path);
    std::fs::write(&temporary, text)
        .map_err(|error| format!("cannot write {}: {error}", temporary.display()))?;
    std::fs::rename(&temporary, path)
        .map_err(|error| format!("cannot replace {}: {error}", path.display()))
}

/// Both views of one response succeed or fail together.
pub type FeedRead = (String, Result<(Vec<NewsItem>, Vec<TabItem>), String>);

/// The cache after `fetched` was read: a feed read without error replaces its items and takes the
/// fetch time; a feed that failed keeps its old items and both of its times. Items 30 days old or
/// more are dropped, so no source revives one from the offline cache (NEWS 5.1).
pub fn merge(mut cache: Cache, fetched: &[FeedRead], now_s: u64, rules: &SelectRules) -> Cache {
    let today = day_of(now_s);
    let mut items: Vec<NewsItem> = cache
        .items
        .into_iter()
        .filter(|item| !was_read(&item.feed, fetched))
        .collect();
    for (feed, result) in fetched {
        if let Ok((parsed, tabs)) = result {
            cache.tab_items.insert(feed.clone(), tabs.clone());
            cache.fetched_s.insert(feed.clone(), now_s);
            items.extend_from_slice(parsed);
        }
    }
    items.retain(|item| within_staleness(item.day, today, rules.stale_days));
    cache.items = items;
    cache
}

/// The digest `sources` shows on `today`, or `None` when it has nothing to show. Only active feeds'
/// young items take part. The 14-day window is tried on `today` first; when it gives no rows, the
/// latest fetch day of an active feed with showable items is used, so an offline game keeps its
/// last digest until the items reach the staleness limit (NEWS 3, 5).
pub fn digest_for(
    cache: &Cache,
    today: u32,
    sources: &NewsSources,
    config: &NewsConfig,
) -> Option<Shown> {
    let items = showable_items(cache, today, sources, config);
    let digest = select(&items, today, &config.select);
    let digest = if digest.rows.is_empty() {
        let latest = latest_fetch_day(cache, &items)?;
        select(&items, latest, &config.select)
    } else {
        digest
    };
    if digest.rows.is_empty() {
        return None;
    }
    let age_days = age_days(cache, &digest, today);
    Some(Shown { digest, age_days })
}

impl Cache {
    /// Stage both views against the digest's original clock so extra tab rows
    /// cannot change the golden walk. A tab-only cache uses its own newest date.
    pub fn restage(&mut self, today: u32) {
        let newest = self.items.iter().map(|item| item.day).max().or_else(|| {
            self.tab_items
                .values()
                .flatten()
                .filter_map(|item| item.day)
                .max()
        });
        if let Some(newest) = newest {
            let shift = i64::from(today) - i64::from(newest);
            shift_items(&mut self.items, shift);
            for item in self.tab_items.values_mut().flatten() {
                item.day = item.day.map(|day| shifted_day(day, shift));
            }
        }
    }
}

/// The items with every day shifted so that the newest is `today`; the gaps between their days are
/// kept. The walk stages its fixtures to the day it runs on.
pub fn restage(mut items: Vec<NewsItem>, today: u32) -> Vec<NewsItem> {
    let Some(newest) = items.iter().map(|item| item.day).max() else {
        return items;
    };
    let shift = i64::from(today) - i64::from(newest);
    shift_items(&mut items, shift);
    items
}

/// The cache file's readable RON: pretty printed and named, so a hand-edited file shows what it is.
fn pretty_ron() -> ron::ser::PrettyConfig {
    ron::ser::PrettyConfig::default().struct_names(true)
}

/// Creates the folder the cache file lives in, when it has one.
fn create_folder(path: &Path) -> Result<(), String> {
    match path.parent() {
        Some(folder) if !folder.as_os_str().is_empty() => std::fs::create_dir_all(folder)
            .map_err(|error| format!("cannot create {}: {error}", folder.display())),
        _ => Ok(()),
    }
}

/// `<file name>.tmp` in the cache file's folder: where the cache is written before its rename.
fn temporary_path(path: &Path) -> PathBuf {
    let mut name = match path.file_name() {
        Some(name) => name.to_os_string(),
        None => std::ffi::OsString::new(),
    };
    name.push(".tmp");
    path.with_file_name(name)
}

/// Whether a feed was read successfully in this fetch.
fn was_read(feed: &str, fetched: &[FeedRead]) -> bool {
    fetched
        .iter()
        .any(|(id, result)| id == feed && result.is_ok())
}

/// Whether an item dated `day` is young enough to show on `today`.
fn within_staleness(day: u32, today: u32, stale_days: u32) -> bool {
    today.saturating_sub(day) < stale_days
}

/// The cached items a set may show on `today`: those of its active feeds, none at or past the
/// staleness limit.
fn showable_items(
    cache: &Cache,
    today: u32,
    sources: &NewsSources,
    config: &NewsConfig,
) -> Vec<NewsItem> {
    let active: BTreeSet<&str> = config
        .enabled_feeds(sources)
        .map(|feed| feed.id.as_str())
        .collect();
    let stale_days = config.select.stale_days;
    let items = cache.items.iter();
    items
        .filter(|item| active.contains(item.feed.as_str()))
        .filter(|item| within_staleness(item.day, today, stale_days))
        .cloned()
        .collect()
}

/// The newest fetch day among the feeds that have `items` to show. A feed with no showable item,
/// or one the set does not use, cannot make the offline window newer.
fn latest_fetch_day(cache: &Cache, items: &[NewsItem]) -> Option<u32> {
    let fetched = items
        .iter()
        .filter_map(|item| cache.fetched_s.get(&item.feed));
    fetched.map(|&seconds| day_of(seconds)).max()
}

/// How many days before `today` the newest shown row's feed was fetched; 0 when the clock stands
/// before that fetch or no shown feed has a fetch time.
fn age_days(cache: &Cache, digest: &Digest, today: u32) -> u32 {
    let fetched = digest
        .rows
        .iter()
        .filter_map(|row| cache.fetched_s.get(&row.feed));
    let newest = fetched.map(|&seconds| day_of(seconds)).max();
    newest.map_or(0, |day| today.saturating_sub(day))
}

fn shift_items(items: &mut [NewsItem], shift: i64) {
    for item in items {
        item.day = shifted_day(item.day, shift);
    }
}

fn shifted_day(day: u32, shift: i64) -> u32 {
    u32::try_from((i64::from(day) + shift).max(0)).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feeds::{Source, SourceSet, builtin_config};
    use af_cards::use_row::Field;
    use std::fs;

    /// 2026-12-11, the day the cache tests ask for.
    const T: u32 = 20_798;
    const DAY_S: u64 = 86_400;

    fn preset_digest(
        cache: &Cache,
        today: u32,
        set: SourceSet,
        config: &NewsConfig,
    ) -> Option<Shown> {
        digest_for(cache, today, &NewsSources::from_set(set, config), config)
    }

    fn rules() -> SelectRules {
        builtin_config().unwrap().select
    }

    /// The World feed that gives a field its editorial items, and its source: Phys.org, or Hacker
    /// News for the fields no Phys.org feed covers.
    fn world_feed(field: Field) -> (&'static str, Source) {
        match field {
            Field::ENG | Field::COM => ("hackernews", Source::HackerNews),
            Field::MAT => ("physorg-materials", Source::PhysOrg),
            Field::PHY => ("physorg-physics", Source::PhysOrg),
            Field::BIO => ("physorg-biology", Source::PhysOrg),
            Field::PLA => ("physorg-space", Source::PhysOrg),
        }
    }

    /// One cached item, its link shaped as its source's links are.
    fn item(feed: &str, source: Source, field: Field, day: u32, number: u32) -> NewsItem {
        NewsItem {
            feed: feed.to_string(),
            source,
            field,
            title: format!("{field:?} headline {number}"),
            link: link_of(source, number),
            day,
            first_sentence: None,
        }
    }

    fn link_of(source: Source, number: u32) -> String {
        match source {
            Source::Eso => format!("https://www.eso.org/public/news/eso-fixture-{number}/"),
            Source::Nasa => format!("https://science.nasa.gov/fixture-{number}/"),
            Source::Arxiv => format!("https://arxiv.org/abs/2612.{number:06}"),
            Source::HackerNews => format!("https://news.ycombinator.com/item?id={number}"),
            _ => format!("https://phys.org/news/2026-12-fixture-{number}.html"),
        }
    }

    fn world_item(field: Field, day: u32, number: u32) -> NewsItem {
        let (feed, source) = world_feed(field);
        item(feed, source, field, day, number)
    }

    /// The fetch times of every feed the items belong to, all on `day`.
    fn fetched_at(items: &[NewsItem], day: u32) -> BTreeMap<String, u64> {
        let seconds = u64::from(day) * DAY_S;
        items
            .iter()
            .map(|item| (item.feed.clone(), seconds))
            .collect()
    }

    /// A test folder under the system temporary folder, removed when the test ends.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(test: &str) -> Self {
            let path = std::env::temp_dir().join(format!("af_news-{test}"));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).expect("a scratch folder");
            Self(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn names_in(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    fn sample_cache() -> Cache {
        let items = [
            world_item(Field::ENG, T, 1),
            item("arxiv-quant-ph", Source::Arxiv, Field::PHY, T - 1, 2),
        ];
        Cache {
            tab_items: BTreeMap::new(),
            attempted_s: fetched_at(&items, T),
            fetched_s: fetched_at(&items, T - 1),
            items: items.to_vec(),
        }
    }

    #[test]
    fn a_cache_round_trips_through_its_file_and_leaves_no_temporary() {
        let scratch = Scratch::new("a_cache_round_trips_through_its_file");
        let path = scratch.0.join("news-cache.ron");
        let cache = sample_cache();
        write(&path, &cache).unwrap();
        assert_eq!(read(&path), Ok(Some(cache.clone())));
        assert_eq!(names_in(&scratch.0), ["news-cache.ron"]);

        let replaced = Cache {
            items: Vec::new(),
            ..cache
        };
        write(&path, &replaced).unwrap();
        assert_eq!(read(&path), Ok(Some(replaced)));
        assert_eq!(names_in(&scratch.0), ["news-cache.ron"]);
    }

    #[test]
    fn a_missing_cache_is_none() {
        let scratch = Scratch::new("a_missing_cache_is_none");
        assert_eq!(read(&scratch.0.join("news-cache.ron")), Ok(None));
    }

    #[test]
    fn an_unreadable_cache_is_an_error_not_a_panic() {
        let scratch = Scratch::new("an_unreadable_cache_is_an_error_not_a_panic");
        let path = scratch.0.join("news-cache.ron");
        fs::write(&path, "Cache(attempted_s: {").unwrap();
        let error = read(&path).unwrap_err();
        assert!(error.contains(&path.display().to_string()), "{error}");

        let folder = scratch.0.join("a-folder");
        fs::create_dir(&folder).unwrap();
        let error = read(&folder).unwrap_err();
        assert!(error.contains(&folder.display().to_string()), "{error}");
    }

    #[test]
    fn merge_keeps_the_old_items_of_a_feed_that_failed() {
        let old_a = world_item(Field::ENG, T - 1, 1);
        let old_b = world_item(Field::MAT, T - 2, 2);
        let new_a = world_item(Field::ENG, T, 3);
        let cache = Cache {
            tab_items: BTreeMap::new(),
            attempted_s: BTreeMap::from([
                ("hackernews".to_string(), 100),
                ("physorg-materials".to_string(), 200),
            ]),
            fetched_s: BTreeMap::from([
                ("hackernews".to_string(), 90),
                ("physorg-materials".to_string(), 190),
            ]),
            items: vec![old_a, old_b.clone()],
        };
        let now_s = u64::from(T) * DAY_S;
        let fetched: [FeedRead; 2] = [
            ("hackernews".to_string(), Ok((vec![new_a.clone()], vec![]))),
            ("physorg-materials".to_string(), Err("timeout".to_string())),
        ];
        let merged = merge(cache, &fetched, now_s, &rules());

        let items_of = |feed: &str| -> Vec<NewsItem> {
            merged
                .items
                .iter()
                .filter(|item| item.feed == feed)
                .cloned()
                .collect()
        };
        assert_eq!(items_of("hackernews"), [new_a]);
        assert_eq!(items_of("physorg-materials"), [old_b]);
        assert_eq!(merged.fetched_s["hackernews"], now_s);
        assert_eq!(merged.fetched_s["physorg-materials"], 190);
        assert_eq!(merged.attempted_s["hackernews"], 100);
        assert_eq!(merged.attempted_s["physorg-materials"], 200);
    }

    #[test]
    fn merge_drops_items_at_the_staleness_cutoff() {
        let at_cutoff = world_item(Field::ENG, T - 30, 1);
        let before_cutoff = world_item(Field::MAT, T - 29, 2);
        let cache = Cache {
            tab_items: BTreeMap::new(),
            attempted_s: BTreeMap::new(),
            fetched_s: BTreeMap::new(),
            items: vec![at_cutoff, before_cutoff.clone()],
        };
        let merged = merge(cache, &[], u64::from(T) * DAY_S, &rules());
        assert_eq!(merged.items, [before_cutoff]);
    }

    #[test]
    fn merge_preserves_young_items_and_attempts_when_all_reads_fail() {
        let young_a = world_item(Field::ENG, T - 1, 1);
        let young_b = world_item(Field::MAT, T - 2, 2);
        let untouched = world_item(Field::PHY, T - 3, 3);
        let attempts = BTreeMap::from([
            ("hackernews".to_string(), 300),
            ("physorg-materials".to_string(), 400),
        ]);
        let fetches = BTreeMap::from([
            ("hackernews".to_string(), 200),
            ("physorg-materials".to_string(), 100),
            ("physorg-physics".to_string(), 150),
        ]);
        let cache = Cache {
            tab_items: BTreeMap::new(),
            attempted_s: attempts.clone(),
            fetched_s: fetches.clone(),
            items: vec![young_a.clone(), young_b.clone(), untouched.clone()],
        };
        let fetched: [FeedRead; 2] = [
            ("hackernews".to_string(), Err("timeout".to_string())),
            (
                "physorg-materials".to_string(),
                Err("broken feed".to_string()),
            ),
        ];
        let merged = merge(cache, &fetched, u64::from(T) * DAY_S, &rules());
        assert_eq!(merged.items, [young_a, young_b, untouched]);
        assert_eq!(merged.fetched_s, fetches);
        assert_eq!(merged.attempted_s, attempts);
    }

    #[test]
    fn offline_shows_the_last_digest_only_while_items_are_under_30_days() {
        let items = [
            world_item(Field::ENG, T - 2, 1),
            world_item(Field::MAT, T - 1, 2),
            world_item(Field::PHY, T - 1, 3),
            world_item(Field::COM, T, 4),
            world_item(Field::BIO, T, 5),
            world_item(Field::PLA, T, 6),
        ];
        let cache = Cache {
            tab_items: BTreeMap::new(),
            attempted_s: BTreeMap::new(),
            fetched_s: fetched_at(&items, T),
            items: items.to_vec(),
        };
        let config = builtin_config().unwrap();
        let last_digest = select(&items, T, &config.select);

        let shown = preset_digest(&cache, T + 20, SourceSet::World, &config).unwrap();
        assert_eq!(shown.digest, last_digest);
        assert_eq!(shown.age_days, 20);

        assert_eq!(
            preset_digest(&cache, T + 30, SourceSet::World, &config),
            None
        );
    }

    #[test]
    fn a_cached_item_at_day_30_is_never_reanimated_offline() {
        let only = item("arxiv-quant-ph", Source::Arxiv, Field::PHY, T, 1);
        let cache = Cache {
            tab_items: BTreeMap::new(),
            attempted_s: BTreeMap::new(),
            fetched_s: fetched_at(std::slice::from_ref(&only), T),
            items: vec![only],
        };
        let config = builtin_config().unwrap();
        let everywhere = [SourceSet::World, SourceSet::Europe, SourceSet::Both];

        for set in everywhere {
            let shown = preset_digest(&cache, T + 29, set, &config).unwrap();
            assert_eq!(shown.age_days, 29, "{set:?}");
            assert_eq!(preset_digest(&cache, T + 30, set, &config), None, "{set:?}");
        }

        let stale = world_item(Field::PLA, T, 2);
        let young = item("eso-press", Source::Eso, Field::PLA, T + 29, 3);
        let mixed = Cache {
            tab_items: BTreeMap::new(),
            attempted_s: BTreeMap::new(),
            fetched_s: BTreeMap::from([
                (stale.feed.clone(), u64::from(T) * DAY_S),
                (young.feed.clone(), u64::from(T + 29) * DAY_S),
            ]),
            items: vec![stale, young.clone()],
        };

        assert_eq!(
            preset_digest(&mixed, T + 30, SourceSet::World, &config),
            None
        );
        for set in [SourceSet::Europe, SourceSet::Both] {
            let shown = preset_digest(&mixed, T + 30, set, &config).unwrap();
            assert_eq!(shown.digest.rows, std::slice::from_ref(&young), "{set:?}");
            assert_eq!(shown.age_days, 1, "{set:?}");
        }
    }

    #[test]
    fn switching_sets_filters_one_cache_before_both_selection_passes() {
        let items = [
            world_item(Field::MAT, T, 1),
            item("eso-press", Source::Eso, Field::PLA, T, 2),
            item("arxiv-quant-ph", Source::Arxiv, Field::PHY, T, 3),
            item("nasa-science", Source::Nasa, Field::PLA, T, 4),
        ];
        let cache = Cache {
            tab_items: BTreeMap::new(),
            attempted_s: BTreeMap::new(),
            fetched_s: fetched_at(&items, T),
            items: items.to_vec(),
        };
        let config = builtin_config().unwrap();
        let sources = |shown: &Shown| -> BTreeSet<Source> {
            shown.digest.rows.iter().map(|row| row.source).collect()
        };

        let world = preset_digest(&cache, T, SourceSet::World, &config).unwrap();
        assert_eq!(
            sources(&world),
            BTreeSet::from([Source::PhysOrg, Source::Arxiv, Source::Nasa])
        );
        let europe = preset_digest(&cache, T, SourceSet::Europe, &config).unwrap();
        assert_eq!(
            sources(&europe),
            BTreeSet::from([Source::Eso, Source::Arxiv])
        );
        let both = preset_digest(&cache, T, SourceSet::Both, &config).unwrap();
        let all = BTreeSet::from([Source::PhysOrg, Source::Eso, Source::Arxiv, Source::Nasa]);
        assert_eq!(sources(&both), all);

        let offline = preset_digest(&cache, T + 20, SourceSet::World, &config).unwrap();
        assert_eq!(offline.digest, world.digest);
        assert_eq!(offline.age_days, 20);

        let older_world = world_item(Field::ENG, T - 10, 5);
        let newer_inactive = item("eso-press", Source::Eso, Field::PLA, T - 2, 6);
        let cache = Cache {
            tab_items: BTreeMap::new(),
            attempted_s: BTreeMap::new(),
            fetched_s: BTreeMap::from([
                ("hackernews".to_string(), u64::from(T) * DAY_S),
                ("eso-press".to_string(), u64::from(T + 5) * DAY_S),
            ]),
            items: vec![older_world.clone(), newer_inactive],
        };
        let shown = preset_digest(&cache, T + 13, SourceSet::World, &config).unwrap();
        assert_eq!(shown.digest.rows, [older_world]);
        assert_eq!(shown.age_days, 13);
    }

    #[test]
    fn a_clock_before_the_fetch_day_shows_no_age_and_does_not_panic() {
        let row = world_item(Field::ENG, T, 1);
        let cache = Cache {
            tab_items: BTreeMap::new(),
            attempted_s: BTreeMap::new(),
            fetched_s: fetched_at(std::slice::from_ref(&row), T),
            items: vec![row],
        };
        let config = builtin_config().unwrap();

        let shown = preset_digest(&cache, T - 3, SourceSet::World, &config).unwrap();
        assert_eq!(shown.digest.rows.len(), 1);
        assert_eq!(shown.digest.rows[0].day, T - 3);
        assert_eq!(shown.age_days, 0);
    }

    #[test]
    fn a_cache_with_nothing_to_show_is_none() {
        let at = u64::from(T) * DAY_S;
        let cache = Cache {
            tab_items: BTreeMap::new(),
            attempted_s: BTreeMap::from([("hackernews".to_string(), at)]),
            fetched_s: BTreeMap::from([("hackernews".to_string(), at)]),
            items: Vec::new(),
        };
        let config = builtin_config().unwrap();
        for set in [SourceSet::World, SourceSet::Europe, SourceSet::Both] {
            assert_eq!(preset_digest(&cache, T, set, &config), None, "{set:?}");
        }
    }

    #[test]
    fn restage_moves_the_newest_to_today_and_keeps_the_gaps() {
        let items = [
            world_item(Field::ENG, 10, 1),
            world_item(Field::MAT, 12, 2),
            world_item(Field::PHY, 15, 3),
        ];
        let days = |items: &[NewsItem]| -> Vec<u32> { items.iter().map(|item| item.day).collect() };

        assert_eq!(days(&restage(items.to_vec(), 100)), [95, 97, 100]);
        assert_eq!(days(&restage(items.to_vec(), 15)), [10, 12, 15]);
        assert!(restage(Vec::new(), 100).is_empty());
    }
}
