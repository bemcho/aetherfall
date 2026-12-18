//! `af-news`: lists the feeds of a source set, parses saved feed files and stages a cache from
//! them. It does no networking: the files it reads were fetched by something else.

use af_cards::price::builtin_band;
use af_news::cache::{self, Cache};
use af_news::date::{day_of, iso_date};
use af_news::parse::{NewsItem, parse};
use af_news::{Feed, NewsConfig, NewsSources, SourceSet, builtin_config};
use std::collections::BTreeMap;
use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "usage: af-news feeds [--set world|europe|both]\n       \
                     af-news parse --feed ID FILE\n       \
                     af-news stage --out FILE FIXTURE.xml...";

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match run(&words) {
        Ok(output) => {
            print!("{output}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("af-news: {message}");
            ExitCode::from(2)
        }
    }
}

fn run(arguments: &[&str]) -> Result<String, String> {
    let config = builtin_config()?;
    match arguments {
        ["feeds", options @ ..] => list_feeds(&config, options),
        ["parse", options @ ..] => parse_file(&config, options),
        ["stage", options @ ..] => stage(&config, options),
        _ => Err(USAGE.to_string()),
    }
}

fn list_feeds(config: &NewsConfig, options: &[&str]) -> Result<String, String> {
    let set = match options {
        [] => SourceSet::default(),
        ["--set", name] => named_set(name)?,
        _ => return Err(USAGE.to_string()),
    };
    let sources = NewsSources::from_set(set, config);
    let feeds = config.enabled_feeds(&sources);
    Ok(lines(feeds.map(|feed| format!("{} {}", feed.id, feed.url))))
}

fn named_set(name: &str) -> Result<SourceSet, String> {
    match name {
        "world" => Ok(SourceSet::World),
        "europe" => Ok(SourceSet::Europe),
        "both" => Ok(SourceSet::Both),
        _ => Err(format!("unknown set `{name}`: use world, europe or both")),
    }
}

fn parse_file(config: &NewsConfig, options: &[&str]) -> Result<String, String> {
    let ["--feed", id, file] = options else {
        return Err(USAGE.to_string());
    };
    let feed = config
        .feed(id)
        .ok_or_else(|| format!("unknown feed `{id}`"))?;
    let read = std::fs::read_to_string(file);
    let xml = read.map_err(|error| format!("cannot read {file}: {error}"))?;
    let abbreviations = builtin_band().text.abbreviations;
    let items = parse(feed, &xml, config, &abbreviations)?;
    Ok(report(&items))
}

fn report(items: &[NewsItem]) -> String {
    let summary = format!("parse ok: {} items", items.len());
    lines(items.iter().map(item_line).chain(std::iter::once(summary)))
}

/// Writes a cache for saved feed files: each file's stem names its feed, both of its times are
/// now, and every item is restaged so that the newest is today.
fn stage(config: &NewsConfig, options: &[&str]) -> Result<String, String> {
    let (out, files) = match options {
        ["--out", out, files @ ..] if !files.is_empty() => (*out, files),
        _ => return Err(USAGE.to_string()),
    };
    let now_s = unix_seconds()?;
    let abbreviations = builtin_band().text.abbreviations;
    let mut items = Vec::new();
    let mut tab_items = BTreeMap::new();
    for file in files {
        let feed = staged_feed(config, file)?;
        let read = std::fs::read_to_string(file);
        let xml = read.map_err(|error| format!("cannot read {file}: {error}"))?;
        items.extend(parse(feed, &xml, config, &abbreviations)?);
        tab_items.insert(
            feed.id.clone(),
            af_news::read_tab_items(feed, &xml, config)?,
        );
    }
    let today = day_of(now_s);
    let times: BTreeMap<String, u64> = tab_items.keys().map(|id| (id.clone(), now_s)).collect();
    let mut staged_cache = Cache {
        attempted_s: times.clone(),
        fetched_s: times,
        items,
        tab_items,
    };
    staged_cache.restage(today);
    cache::write(Path::new(out), &staged_cache)?;
    Ok(format!(
        "stage ok: {} items -> {out}\n",
        staged_cache.items.len()
    ))
}

/// The configured feed a saved file is named after: its file stem is the feed ID.
fn staged_feed<'a>(config: &'a NewsConfig, file: &str) -> Result<&'a Feed, String> {
    let stem = Path::new(file)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .ok_or_else(|| format!("{file}: has no feed name"))?;
    config
        .feed(stem)
        .ok_or_else(|| format!("unknown feed `{stem}`: {file}"))
}

fn unix_seconds() -> Result<u64, String> {
    let elapsed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|error| format!("the system clock is before 1970: {error}"))?;
    Ok(elapsed.as_secs())
}

fn item_line(item: &NewsItem) -> String {
    let date = iso_date(item.day);
    let (field, source) = (item.field, item.source);
    format!("{date} {field:?} {source:?} {} {}", item.link, item.title)
}

fn lines(rows: impl Iterator<Item = String>) -> String {
    rows.map(|row| row + "\n").collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");

    fn feed_ids(output: &str) -> Vec<&str> {
        let first_words = output.lines().map(|line| line.split(' ').next());
        first_words.map(Option::unwrap_or_default).collect()
    }

    #[test]
    fn feeds_lists_the_world_set_unless_told_otherwise() {
        let world = run(&["feeds"]).unwrap();
        assert_eq!(world, run(&["feeds", "--set", "world"]).unwrap());
        let ids = feed_ids(&world);
        assert!(ids.contains(&"physorg-materials"));
        assert!(!ids.contains(&"eso-press"));
        assert!(world.contains("physorg-materials https://phys.org/"));
    }

    #[test]
    fn feeds_lists_the_other_sets_and_never_a_gated_feed() {
        let europe = run(&["feeds", "--set", "europe"]).unwrap();
        let both = run(&["feeds", "--set", "both"]).unwrap();
        let (europe_ids, both_ids) = (feed_ids(&europe), feed_ids(&both));
        assert!(europe_ids.contains(&"eso-press"));
        assert!(!europe_ids.contains(&"physorg-materials"));
        assert!(both_ids.contains(&"eso-press") && both_ids.contains(&"physorg-materials"));
        assert!(!both_ids.contains(&"esa-space-science"));
    }

    fn parse_fixture(feed: &str, name: &str) -> Result<String, String> {
        let file = format!("{FIXTURES}/{name}");
        run(&["parse", "--feed", feed, &file])
    }

    #[test]
    fn parse_prints_one_line_per_item_then_the_count() {
        let result = parse_fixture("physorg-materials", "physorg-materials.xml");
        let output = result.unwrap();
        let rows: Vec<&str> = output.lines().collect();
        assert_eq!(rows.len(), 4);
        assert_eq!(
            rows[0],
            "2026-12-09 MAT PhysOrg https://phys.org/news/2026-12-fixture-4.html \
             Coatings that heal their own scratches in daylight"
        );
        assert_eq!(rows[3], "parse ok: 3 items");
    }

    #[test]
    fn a_bad_feed_file_or_set_is_an_error_naming_it() {
        let unknown = parse_fixture("no-such-feed", "physorg-materials.xml");
        assert!(unknown.unwrap_err().contains("no-such-feed"));
        let gated = parse_fixture("esa-space-science", "physorg-materials.xml");
        assert!(gated.unwrap_err().contains("esa-space-science"));
        let missing = parse_fixture("physorg-materials", "missing.xml");
        assert!(missing.unwrap_err().contains("missing.xml"));
        let broken = parse_fixture("physorg-materials", "broken.xml");
        assert!(broken.unwrap_err().contains("physorg-materials"));
        let bad_set = run(&["feeds", "--set", "mars"]);
        assert!(bad_set.unwrap_err().contains("mars"));
    }

    #[test]
    fn no_command_or_an_unknown_one_prints_the_usage() {
        let no_command = run(&[]);
        let unknown_command = run(&["jump"]);
        let missing_options = run(&["parse", "physorg-materials"]);
        let stage_without_out = run(&["stage", "physorg-materials.xml"]);
        for result in [
            no_command,
            unknown_command,
            missing_options,
            stage_without_out,
        ] {
            assert!(result.unwrap_err().contains("usage"));
        }
    }
}
