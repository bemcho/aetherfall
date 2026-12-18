//! Player-owned switches and sources, independent of game saves.
use crate::parse::is_plain_text;
use crate::{Feed, ItemFilter, NewsConfig, Source, SourceSet, builtin_config, check_address};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::io::ErrorKind;
use std::path::Path;
use url::Url;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlayerSource {
    pub id: String,
    pub name: String,
    pub url: String,
    pub on: bool,
}

pub fn player_feed(source: &PlayerSource) -> Feed {
    let host = Url::parse(&source.url)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned));
    Feed {
        id: source.id.clone(),
        url: source.url.clone(),
        link_hosts: host.into_iter().collect(),
        field: None,
        keyword_fields: vec![],
        source: Source::Player,
        sets: vec![],
        needs_written_permission: false,
        english_endpoint: false,
        filter: ItemFilter::Editorial,
        extract: true,
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewsSources {
    pub off: BTreeSet<Source>,
    pub players: Vec<PlayerSource>,
}

fn checked_name(name: &str) -> Result<&str, String> {
    let name = name.trim();
    if !is_plain_text(name) || name.chars().count() > 40 {
        return Err("Use 1 to 40 plain text characters for the source name.".into());
    }
    Ok(name)
}

fn counter(id: &str) -> Option<u64> {
    id.strip_prefix("player-")?.parse().ok()
}

impl NewsSources {
    pub fn preset(set: SourceSet, config: &NewsConfig) -> BTreeSet<Source> {
        config
            .feeds
            .iter()
            .filter(|feed| !feed.is_active_in(set))
            .map(|feed| feed.source)
            .collect()
    }

    pub fn from_set(set: SourceSet, config: &NewsConfig) -> Self {
        Self {
            off: Self::preset(set, config),
            players: vec![],
        }
    }

    pub fn add(&mut self, name: &str, url: String) -> Result<&PlayerSource, String> {
        let name = checked_name(name)?.to_owned();
        let config = builtin_config()?;
        let known = config
            .feeds
            .iter()
            .map(|feed| feed.url.clone())
            .chain(self.players.iter().map(|p| p.url.clone()))
            .collect::<Vec<_>>();
        let url = check_address(&url, &known, &config).map_err(|error| error.to_string())?;
        let last = self
            .players
            .iter()
            .filter_map(|p| counter(&p.id))
            .max()
            .unwrap_or(0);
        let next = last
            .checked_add(1)
            .ok_or("No more player source IDs available.")?;
        let index = self.players.len();
        self.players.push(PlayerSource {
            id: format!("player-{next}"),
            name,
            url,
            on: true,
        });
        Ok(&self.players[index])
    }

    pub fn remove(&mut self, id: &str) -> bool {
        let Some(index) = self.players.iter().position(|p| p.id == id) else {
            return false;
        };
        self.players.remove(index);
        true
    }

    fn validate(&self) -> Result<(), String> {
        let config = builtin_config()?;
        let mut ids = BTreeSet::new();
        let mut addresses = config
            .feeds
            .iter()
            .filter_map(|feed| crate::normalised_address(&feed.url).ok())
            .collect::<BTreeSet<_>>();
        for player in &self.players {
            if counter(&player.id).is_none() || !ids.insert(&player.id) {
                return Err(format!("invalid or duplicate source ID {}", player.id));
            }
            if checked_name(&player.name)? != player.name {
                return Err(format!("untrimmed name for {}", player.id));
            }
            let address =
                check_address(&player.url, &[], &config).map_err(|error| error.to_string())?;
            if !addresses.insert(address) {
                return Err(crate::FeedError::Duplicate.to_string());
            }
        }
        Ok(())
    }
}

pub fn read_sources(path: &Path) -> Result<NewsSources, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(NewsSources::default()),
        Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
    };
    let sources: NewsSources =
        ron::from_str(&text).map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    sources
        .validate()
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    Ok(sources)
}

pub fn write_sources(path: &Path, sources: &NewsSources) -> Result<(), String> {
    sources
        .validate()
        .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    crate::cache::write_ron(path, sources)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn path(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("af-news-{name}-{}.ron", std::process::id()))
    }

    #[test]
    fn damaged_sources_file_is_an_error_naming_it() {
        let path = path("damaged");
        for text in [
            "NewsSources(",
            r#"(off:[],players:[(id:"player-1",name:"Ice",url:"https://esa.int",on:true)])"#,
        ] {
            fs::write(&path, text).unwrap();
            let error = read_sources(&path).unwrap_err();
            assert!(error.contains(&path.display().to_string()));
            assert_eq!(fs::read_to_string(&path).unwrap(), text);
        }
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn missing_sources_file_is_default() {
        assert_eq!(
            read_sources(&path("missing")).unwrap(),
            NewsSources::default()
        );
    }

    #[test]
    fn player_name_rules() {
        let mut sources = NewsSources::default();
        for name in [" ", &"x".repeat(41), "<b>x", "x\ny"] {
            assert!(sources.add(name, "https://example.org".into()).is_err());
        }
        let name = "冬".repeat(40);
        let source = sources
            .add(&format!(" {name} "), "https://example.org".into())
            .unwrap();
        assert_eq!(source.name, name);
        assert!(source.on);
    }

    #[test]
    fn player_sources_cannot_duplicate_builtins_or_each_other() {
        let config = builtin_config().unwrap();
        let mut sources = NewsSources::default();
        let duplicate = crate::FeedError::Duplicate.to_string();
        assert_eq!(
            sources
                .add("Copy", config.feeds[0].url.clone())
                .unwrap_err(),
            duplicate
        );
        sources
            .add("Ice", "https://example.org/feed".into())
            .unwrap();
        for url in [
            "https://EXAMPLE.org/feed/",
            "https://example.org/feed//",
            "https://phys.org/rss-feed/physics-news/#copy",
        ] {
            assert_eq!(
                sources.add("Copy", url.into()).unwrap_err(),
                duplicate,
                "{url}"
            );
        }
        assert_eq!(sources.players.len(), 1);
    }

    #[test]
    fn each_added_source_list_round_trips_with_normalised_addresses() {
        let path = path("normalised");
        let mut sources = NewsSources::default();
        for (input, expected) in [
            ("https://example.org////#copy", "https://example.org/"),
            ("https://example.org/feed//", "https://example.org/feed"),
            (
                "https://example.org/feed///?x=1#copy",
                "https://example.org/feed?x=1",
            ),
            (
                "https://BÜCHER.org:8443/path//?x=1",
                "https://xn--bcher-kva.org:8443/path?x=1",
            ),
        ] {
            let source = sources.add("Ice", input.into()).unwrap();
            assert_eq!(source.url, expected);
            write_sources(&path, &sources).unwrap();
            assert_eq!(read_sources(&path).unwrap(), sources);
        }
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn switches_and_players_round_trip() {
        let path = path("switches");
        let mut sources = NewsSources::default();
        sources.off.insert(Source::Arxiv);
        for n in 1..=3 {
            sources
                .add("Ice", format!("https://example.org/{n}"))
                .unwrap();
        }
        assert!(sources.remove("player-2"));
        assert!(!sources.remove("player-2"));
        sources.add("Snow", "https://example.org/4".into()).unwrap();
        assert_eq!(sources.players[2].id, "player-4");
        sources.players[0].on = false;
        write_sources(&path, &sources).unwrap();
        assert_eq!(read_sources(&path).unwrap(), sources);
        let config = builtin_config().unwrap();
        assert!(
            config
                .enabled_feeds(&sources)
                .all(|f| f.source != Source::Arxiv && !f.needs_written_permission)
        );
        write_sources(&path, &NewsSources::default()).unwrap();
        assert_eq!(read_sources(&path).unwrap(), NewsSources::default());
        fs::remove_file(path).unwrap();
    }
}
