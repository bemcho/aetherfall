//! Validate addresses and already-fetched responses without network access.
use crate::{Feed, NewsConfig, TabItem, read_tab_items};
use std::fmt;
use url::Url;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FeedError {
    NotAnAddress,
    NotHttps,
    Blocked,
    Duplicate,
    Unreachable(String),
    Status(u16),
    TooLarge,
    NotAFeed,
    Empty,
}

impl fmt::Display for FeedError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAnAddress => out.write_str("This is not a web address."),
            Self::NotHttps => out.write_str("Only https addresses can be used."),
            Self::Blocked => out.write_str("This publisher's terms do not allow it in the game."),
            Self::Duplicate => out.write_str("This feed is already in your list."),
            Self::Unreachable(reason) => write!(out, "The address did not answer: {reason}"),
            Self::Status(code) => write!(out, "The address answered with status {code}."),
            Self::TooLarge => out.write_str("The feed is larger than 2 MiB."),
            Self::NotAFeed => out.write_str("The address does not serve an RSS or Atom feed."),
            Self::Empty => out.write_str("The feed has no items with a title and an https link."),
        }
    }
}

impl std::error::Error for FeedError {}

fn parse_address(text: &str) -> Result<Url, FeedError> {
    let mut url = Url::parse(text.trim()).map_err(|_| FeedError::NotAnAddress)?;
    if url.scheme() != "https" {
        return Err(FeedError::NotHttps);
    }
    if !url.username().is_empty() || url.password().is_some() || url.host_str().is_none() {
        return Err(FeedError::NotAnAddress);
    }
    url.set_fragment(None);
    if url.path() != "/" && url.path().ends_with('/') {
        let path = url.path().trim_end_matches('/').to_owned();
        url.set_path(&path);
    }
    Ok(url)
}

pub fn normalised_address(text: &str) -> Result<String, FeedError> {
    parse_address(text).map(String::from)
}

pub fn check_address(
    text: &str,
    known: &[String],
    config: &NewsConfig,
) -> Result<String, FeedError> {
    let url = parse_address(text)?;
    let host = url
        .host_str()
        .ok_or(FeedError::NotAnAddress)?
        .trim_end_matches('.');
    if config.blocked_hosts.iter().any(|blocked| {
        host.strip_suffix(blocked.as_str())
            .is_some_and(|prefix| prefix.is_empty() || prefix.ends_with('.'))
    }) {
        return Err(FeedError::Blocked);
    }
    let address = String::from(url);
    if known
        .iter()
        .any(|other| normalised_address(other).is_ok_and(|value| value == address))
    {
        return Err(FeedError::Duplicate);
    }
    Ok(address)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeedResponse {
    pub status: u16,
    pub body: String,
    pub over_limit: bool,
}

pub fn check_feed(
    response: &FeedResponse,
    feed: &Feed,
    config: &NewsConfig,
) -> Result<Vec<TabItem>, FeedError> {
    if response.status != 200 {
        return Err(FeedError::Status(response.status));
    }
    if response.over_limit || response.body.len() > config.fetch.max_feed_bytes as usize {
        return Err(FeedError::TooLarge);
    }
    let items = read_tab_items(feed, &response.body, config).map_err(|_| FeedError::NotAFeed)?;
    if items.is_empty() {
        return Err(FeedError::Empty);
    }
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{NewsSources, builtin_config, player_feed};

    const ADDRESS_ERRORS: [(&str, FeedError); 8] = [
        ("not a url", FeedError::NotAnAddress),
        ("http://phys.org/rss", FeedError::NotHttps),
        ("https://user@example.org", FeedError::NotAnAddress),
        ("https://a\u{200d}.org", FeedError::NotAnAddress),
        ("https://www.esa.int/rss", FeedError::Blocked),
        ("https://news.mpg.de/x", FeedError::Blocked),
        ("https://eumetsat.int", FeedError::Blocked),
        ("https://esa.int./", FeedError::Blocked),
    ];

    #[test]
    fn address_normalisation_is_idempotent() {
        let config = builtin_config().unwrap();
        let examples = [
            " https://notesa.int:443 ",
            "https://BÜCHER.org:8443/path//?x=1",
            "https://example.org////#copy",
            "https://example.org/feed///#copy",
        ];
        for text in examples
            .into_iter()
            .chain(
                ADDRESS_ERRORS
                    .into_iter()
                    .filter_map(|(text, error)| (error == FeedError::Blocked).then_some(text)),
            )
            .chain(config.feeds.iter().map(|feed| feed.url.as_str()))
        {
            let address = normalised_address(text).unwrap();
            assert_eq!(normalised_address(&address).unwrap(), address, "{text}");
        }
    }

    #[test]
    fn address_errors() {
        let config = builtin_config().unwrap();
        for (text, error) in ADDRESS_ERRORS {
            assert_eq!(check_address(text, &[], &config), Err(error), "{text}");
        }
        assert_eq!(
            check_address(" https://notesa.int:443 ", &[], &config).unwrap(),
            "https://notesa.int/"
        );
        assert_eq!(
            normalised_address("https://BÜCHER.org:8443/path//?x=1").unwrap(),
            "https://xn--bcher-kva.org:8443/path?x=1"
        );
    }

    #[test]
    fn same_feed_written_differently_is_duplicate() {
        let config = builtin_config().unwrap();
        let a = "https://example.org/feed";
        let b = "https://EXAMPLE.org:443/feed/";
        for (text, known) in [(a, b), (b, a)] {
            assert_eq!(
                check_address(text, &[known.to_owned()], &config),
                Err(FeedError::Duplicate)
            );
        }
    }

    fn check(status: u16, body: &str, over_limit: bool) -> Result<Vec<TabItem>, FeedError> {
        let mut sources = NewsSources::default();
        let feed = player_feed(sources.add("Ice", "https://arxiv.org/feed".into()).unwrap());
        check_feed(
            &FeedResponse {
                status,
                body: body.into(),
                over_limit,
            },
            &feed,
            &builtin_config().unwrap(),
        )
    }

    #[test]
    fn html_page_is_not_a_feed() {
        for body in [
            "<!doctype html><html>...",
            "<html/>",
            "<rss><channel></rss>",
        ] {
            assert_eq!(check(200, body, false), Err(FeedError::NotAFeed));
        }
    }

    #[test]
    fn status_and_size_errors() {
        assert_eq!(check(404, "", true), Err(FeedError::Status(404)));
        assert_eq!(check(200, "", true), Err(FeedError::TooLarge));
    }

    #[test]
    fn feed_without_items_is_empty() {
        assert_eq!(
            check(
                200,
                "<rss><channel><item><title>Ice</title></item></channel></rss>",
                false
            ),
            Err(FeedError::Empty)
        );
    }

    #[test]
    fn good_player_feed_gives_items_with_extracts() {
        let rows = check(
            200,
            include_str!("../tests/fixtures/extract-html.xml"),
            false,
        )
        .unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].extract, None);
        assert_eq!(rows[1].extract.as_deref(), Some("Light & sound"));
    }

    #[test]
    fn error_messages_are_exact() {
        use FeedError::*;
        for (error, message) in [
            (NotAnAddress, "This is not a web address."),
            (NotHttps, "Only https addresses can be used."),
            (
                Blocked,
                "This publisher's terms do not allow it in the game.",
            ),
            (Duplicate, "This feed is already in your list."),
            (
                Unreachable("timeout".into()),
                "The address did not answer: timeout",
            ),
            (Status(404), "The address answered with status 404."),
            (TooLarge, "The feed is larger than 2 MiB."),
            (NotAFeed, "The address does not serve an RSS or Atom feed."),
            (
                Empty,
                "The feed has no items with a title and an https link.",
            ),
        ] {
            assert_eq!(error.to_string(), message);
        }
    }
}
