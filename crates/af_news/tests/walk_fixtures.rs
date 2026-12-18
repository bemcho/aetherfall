//! The digest the `home-news` walk shows, checked headless on the same seven staged feed files.
//! The walk stages them into a cache (`af-news stage`) and opens the panel on it; this test pins
//! what that panel must show (M22 Task 5).

use af_cards::price::builtin_band;
use af_cards::use_row::Field;
use af_news::cache::{Cache, Shown, digest_for, merge};
use af_news::parse::{NewsItem, parse};
use af_news::read_tab_items;
use af_news::select::select;
use af_news::{NewsConfig, NewsSources, SelectRules, Source, SourceSet, builtin_config};
use std::collections::{BTreeMap, BTreeSet};

/// 2026-12-11: the day the walk stages its cache to.
const T: u32 = 20_798;
const DAY_S: u64 = 86_400;

const WALK_FIXTURES: [(&str, &str); 7] = [
    (
        "physorg-materials",
        include_str!("fixtures/physorg-materials.xml"),
    ),
    (
        "physorg-physics",
        include_str!("fixtures/physorg-physics.xml"),
    ),
    (
        "physorg-biology",
        include_str!("fixtures/physorg-biology.xml"),
    ),
    ("physorg-space", include_str!("fixtures/physorg-space.xml")),
    (
        "arxiv-quant-ph",
        include_str!("fixtures/arxiv-quant-ph.xml"),
    ),
    ("nasa-science", include_str!("fixtures/nasa-science.xml")),
    ("hackernews", include_str!("fixtures/hackernews.xml")),
];

/// Hacker News is the World set's last resort (NEWS 4): no staged science feed gives these.
const HACKER_NEWS_FIELDS: [Field; 2] = [Field::ENG, Field::COM];

fn parsed_fixture_items(config: &NewsConfig) -> Vec<NewsItem> {
    let abbreviations = builtin_band().text.abbreviations;
    let mut items = Vec::new();
    for (id, xml) in WALK_FIXTURES {
        let feed = config.feed(id).expect("a staged feed");
        items.extend(parse(feed, xml, config, &abbreviations).expect("a fixture feed"));
    }
    items
}

/// The cache `af-news stage` writes for these fixtures: every feed attempted and fetched on `T`,
/// and every item restaged so the newest is `T`.
fn staged_cache(config: &NewsConfig) -> Cache {
    let times: BTreeMap<String, u64> = WALK_FIXTURES
        .iter()
        .map(|(id, _)| (id.to_string(), u64::from(T) * DAY_S))
        .collect();
    let mut cache = Cache {
        tab_items: WALK_FIXTURES
            .into_iter()
            .map(|(id, xml)| {
                let feed = config.feed(id).unwrap();
                (id.to_owned(), read_tab_items(feed, xml, config).unwrap())
            })
            .collect(),
        attempted_s: times.clone(),
        fetched_s: times,
        items: parsed_fixture_items(config),
    };
    cache.restage(T);
    cache
}

#[test]
fn the_walk_fixtures_give_eight_rows_over_six_fields() {
    let config = builtin_config().unwrap();
    let cache = staged_cache(&config);

    let shown = digest_for(
        &cache,
        T,
        &NewsSources::from_set(SourceSet::World, &config),
        &config,
    )
    .expect("a digest");
    assert_eq!(shown.digest.rows.len(), 8);
    let fields: BTreeSet<Field> = shown.digest.rows.iter().map(|row| row.field).collect();
    assert_eq!(fields.len(), 6, "every field has a row");
    assert!(!shown.digest.quiet);
    assert_eq!(shown.age_days, 0);

    let six_fields = SelectRules {
        max_rows: 6,
        ..config.select.clone()
    };
    let first_picks = select(&cache.items, T, &six_fields);
    assert_eq!(first_picks.rows.len(), 6, "one first pick per field");
    for row in &first_picks.rows {
        let expected = if HACKER_NEWS_FIELDS.contains(&row.field) {
            Source::HackerNews
        } else {
            Source::PhysOrg
        };
        assert_eq!(row.source, expected, "{}", row.title);
    }
}

#[test]
fn hacker_news_tab_keeps_the_whole_front_page() {
    let cache = staged_cache(&builtin_config().unwrap());
    let rows = &cache.tab_items["hackernews"];
    assert_eq!(rows.len(), 9);
    assert!(rows.iter().all(|row| {
        row.link
            .starts_with("https://news.ycombinator.com/item?id=")
    }));
    for prefix in ["Ask HN", "Show HN"] {
        assert!(rows.iter().any(|row| row.title.starts_with(prefix)));
        assert!(!cache.items.iter().any(|row| row.title.starts_with(prefix)));
    }
}

#[test]
fn old_cache_without_tab_items_still_reads() {
    let cache: Cache = ron::from_str("Cache(attempted_s: {}, fetched_s: {}, items: [])").unwrap();
    assert!(cache.tab_items.is_empty());
}

#[test]
fn merge_keeps_tab_items_of_a_failed_feed() {
    let config = builtin_config().unwrap();
    let cache = staged_cache(&config);
    let original = cache.tab_items["arxiv-quant-ph"].clone();
    assert!(!original.is_empty());
    let fetched = [
        ("arxiv-quant-ph".to_owned(), Err("offline".to_owned())),
        ("hackernews".to_owned(), Ok((vec![], vec![]))),
    ];
    let merged = merge(cache, &fetched, u64::from(T) * DAY_S, &config.select);
    assert_eq!(merged.tab_items["arxiv-quant-ph"], original);
    assert!(merged.tab_items["hackernews"].is_empty());
}

fn assert_preset_matches_old_digest(set: SourceSet) {
    let config = builtin_config().unwrap();
    let cache = staged_cache(&config);
    // Reproduce the old per-feed membership rule independently of the switches.
    let items: Vec<_> = cache
        .items
        .iter()
        .filter(|item| {
            let feed = config.feed(&item.feed).unwrap();
            !feed.needs_written_permission
                && feed
                    .sets
                    .iter()
                    .any(|base| set == SourceSet::Both || *base == set)
        })
        .cloned()
        .collect();
    let expected = Shown {
        digest: select(&items, T, &config.select),
        age_days: 0,
    };
    let sources = NewsSources::from_set(set, &config);
    assert_eq!(digest_for(&cache, T, &sources, &config), Some(expected));
}

#[test]
fn world_preset_digest_matches_the_old_world_digest() {
    assert_preset_matches_old_digest(SourceSet::World);
}

#[test]
fn europe_and_both_presets_match_the_old_digests() {
    assert_preset_matches_old_digest(SourceSet::Europe);
    assert_preset_matches_old_digest(SourceSet::Both);
}
