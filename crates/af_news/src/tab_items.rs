//! Source tabs keep checked headlines even without a date or digest field.
use crate::parse::{Reading, checked_link, is_plain_text, read_document};
use crate::{Feed, NewsConfig};
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabItem {
    pub feed: String,
    pub title: String,
    pub link: String,
    pub day: Option<u32>,
    pub extract: Option<String>,
}

pub fn read_tab_items(feed: &Feed, xml: &str, config: &NewsConfig) -> Result<Vec<TabItem>, String> {
    let document = read_document(feed, xml, Reading::Tab).map_err(|error| error.to_string())?;
    let mut items: Vec<_> = document
        .entries
        .iter()
        .filter_map(|entry| {
            let title = entry
                .title
                .as_deref()
                .filter(|title| is_plain_text(title))?;
            let link = checked_link(feed, entry.row_link(feed.source)?, config)?;
            let extract = if feed.extract {
                entry
                    .extract_text(feed.source)
                    .and_then(|text| plain_extract(text, config.extract_max_chars))
            } else {
                None
            };
            Some(TabItem {
                feed: feed.id.clone(),
                title: title.to_owned(),
                link,
                day: document.day_of(entry),
                extract,
            })
        })
        .collect();
    items.sort_by_key(|item| Reverse(item.day));
    items.truncate(config.items_per_feed as usize);
    Ok(items)
}

/// Decode only entity references, preserving literal ampersands such as "R&D".
fn decode_entities(text: &str, output: &mut String) {
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('&') {
        output.push_str(before);
        // HTML5 names have at most 31 characters. Bound the scan for a missing semicolon.
        let end = after.bytes().take(32).position(|byte| byte == b';');
        if let Some(end) = end
            && let Ok(decoded) =
                quick_xml::escape::unescape(&rest[before.len()..before.len() + end + 2])
        {
            output.push_str(&decoded);
            rest = &after[end + 1..];
        } else {
            output.push('&');
            rest = after;
        }
    }
    output.push_str(rest);
}

/// Treat tags as separators and reject incomplete markup or unsafe decoded text.
pub fn plain_extract(markup: &str, max_chars: u32) -> Option<String> {
    let mut text = String::new();
    let mut rest = markup;
    while let Some((before, tag)) = rest.split_once('<') {
        decode_entities(before, &mut text);
        text.push(' ');
        rest = tag.split_once('>')?.1;
    }
    decode_entities(rest, &mut text);
    let plain = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if !is_plain_text(&plain) || max_chars == 0 {
        return None;
    }
    let Some((limit, _)) = plain.char_indices().nth(max_chars as usize) else {
        return Some(plain);
    };
    let (words, _) = plain[..limit].rsplit_once(' ')?;
    Some(format!("{words}…"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builtin_config;

    #[test]
    fn extract_drops_tags_and_decodes_entities() {
        let markup = "<p>Ice &amp; <b>fire</b></p>\n\n<img src=x>";
        assert_eq!(plain_extract(markup, 50).as_deref(), Some("Ice & fire"));
    }

    #[test]
    fn extract_cuts_at_a_word_with_ellipsis() {
        let words = ["123456789"; 30].join(" ");
        let text = plain_extract(&words, 50).unwrap();
        assert_eq!(text, format!("{}…", ["123456789"; 5].join(" ")));
        assert!(text.chars().count() <= 50);
    }

    #[test]
    fn extract_none_for_empty_or_markup_only() {
        for markup in ["", "<br/>", "&#x202e;unsafe", "&lt;b&gt;"] {
            assert_eq!(plain_extract(markup, 50), None);
        }
    }

    fn items(id: &str, xml: &str) -> Vec<TabItem> {
        let config = builtin_config().unwrap();
        read_tab_items(config.feed(id).unwrap(), xml, &config).unwrap()
    }

    #[test]
    fn physorg_and_hacker_news_items_have_no_extract() {
        for (id, xml, count) in [
            (
                "physorg-physics",
                include_str!("../tests/fixtures/physorg-physics.xml"),
                3,
            ),
            (
                "hackernews",
                include_str!("../tests/fixtures/hackernews.xml"),
                9,
            ),
        ] {
            let rows = items(id, xml);
            assert_eq!(rows.len(), count);
            assert!(rows.iter().all(|row| row.extract.is_none()));
        }
    }

    #[test]
    fn arxiv_items_have_extract() {
        let rows = items(
            "arxiv-quant-ph",
            include_str!("../tests/fixtures/arxiv-quant-ph.xml"),
        );
        assert_eq!(rows.len(), 2);
        for (row, start) in rows
            .iter()
            .zip(["We show that a ring", r"$\alpha$-stable noise"])
        {
            assert!(row.extract.as_deref().unwrap().starts_with(start));
        }
    }

    #[test]
    fn html_description_fixture_reads_as_plain_text() {
        let rows = items(
            "arxiv-quant-ph",
            include_str!("../tests/fixtures/extract-html.xml"),
        );
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].extract.as_deref(), Some("Ice & fire"));
        assert_eq!(rows[1].extract.as_deref(), Some("Light & sound"));
    }

    #[test]
    fn atom_prefers_summary_and_sorts_undated_content_last() {
        let xml = include_str!("../tests/fixtures/extract-atom.xml");
        let rows = items("arxiv-quant-ph", xml);
        assert_eq!(rows.len(), 2);
        assert!(rows[0].day.is_some());
        assert_eq!(rows[0].extract.as_deref(), Some("Ice & fire"));
        assert_eq!(rows[1].day, None);
        assert_eq!(rows[1].extract.as_deref(), Some("Stars shine"));
        let mut config = builtin_config().unwrap();
        config.items_per_feed = 1;
        let feed = config.feed("arxiv-quant-ph").unwrap();
        assert_eq!(read_tab_items(feed, xml, &config).unwrap(), rows[..1]);
    }
}
