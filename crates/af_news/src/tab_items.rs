//! Source tabs keep checked headlines even without a date or digest field.
use crate::parse::{
    Reading, checked_link, is_forbidden_in_plain_text, is_plain_text, read_document,
};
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
                    .and_then(|text| finish_extract(text, config.extract_max_chars))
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

pub(crate) fn is_hidden_element(name: &str) -> bool {
    let name = name.rsplit(':').next().unwrap_or(name);
    ["script", "style", "noscript", "template"]
        .iter()
        .any(|hidden| name.eq_ignore_ascii_case(hidden))
}

pub(crate) fn is_block_element(name: &str) -> bool {
    let name = name.rsplit(':').next().unwrap_or(name);
    [
        "p",
        "br",
        "div",
        "li",
        "ul",
        "ol",
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        "tr",
        "td",
        "th",
        "table",
        "blockquote",
        "hr",
        "section",
        "article",
        "figure",
        "figcaption",
        "dt",
        "dd",
        "pre",
        "header",
        "footer",
    ]
    .iter()
    .any(|block| name.eq_ignore_ascii_case(block))
}

fn starts_tag(after_lt: &str) -> bool {
    matches!(
        after_lt.as_bytes().first(),
        Some(b'a'..=b'z' | b'A'..=b'Z' | b'/' | b'!' | b'?')
    )
}

fn tag_end(tag: &str) -> Option<usize> {
    let mut quote = None;
    for (index, byte) in tag.bytes().enumerate() {
        match quote {
            Some(open) if byte == open => quote = None,
            None if matches!(byte, b'\'' | b'"') => quote = Some(byte),
            None if byte == b'>' => return Some(index),
            _ => {}
        }
    }
    None
}

fn strip_tags(mut rest: &str) -> Option<String> {
    let mut text = String::new();
    while let Some((before, tag)) = rest.split_once('<') {
        text.push_str(before);
        rest = tag;
        if let Some(comment) = tag.strip_prefix("!--") {
            rest = comment.split_once("-->")?.1;
            continue;
        }
        if !starts_tag(tag) {
            text.push('<');
            continue;
        }
        let end = tag_end(tag)?;
        let name = tag[..end]
            .trim_start_matches('/')
            .split(|ch: char| ch == '/' || ch.is_ascii_whitespace())
            .next()?;
        if is_hidden_element(name) {
            return None;
        }
        if is_block_element(name) {
            text.push(' ');
        }
        rest = &tag[end + 1..];
    }
    text.push_str(rest);
    Some(text)
}

fn is_plain_extract(text: &str) -> bool {
    !text.is_empty()
        && !text.chars().any(|ch| {
            matches!(ch, '\u{061c}' | '\u{200e}' | '\u{200f}')
                || (!matches!(ch, '<' | '>') && is_forbidden_in_plain_text(ch))
        })
        && !text.split('&').skip(1).any(|tail| {
            let Some((name, _)) = tail.split_once(';') else {
                return false;
            };
            let name = name.strip_prefix('#').unwrap_or(name);
            !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_alphanumeric())
        })
}

/// Scan raw attributes so encoded quotes cannot change tag boundaries.
pub(crate) fn visible_text(markup: &str) -> Option<String> {
    let text = strip_tags(markup)?;
    let mut decoded = String::with_capacity(text.len());
    decode_entities(&text, &mut decoded);
    if decoded.split('<').skip(1).any(starts_tag) {
        return None;
    }
    Some(decoded)
}

pub fn plain_extract(markup: &str, max_chars: u32) -> Option<String> {
    finish_extract(&visible_text(markup)?, max_chars)
}

fn finish_extract(text: &str, max_chars: u32) -> Option<String> {
    let plain = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if !is_plain_extract(&plain) || max_chars == 0 {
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

    fn arxiv_description(description: &str) -> Option<String> {
        let xml = format!(
            "<rss><channel><item><title>Ice</title><link>https://arxiv.org/abs/1</link>
            <description>{description}</description></item></channel></rss>"
        );
        let rows = items("arxiv-quant-ph", &xml);
        assert_eq!(rows[0].title, "Ice");
        rows.into_iter().next().unwrap().extract
    }

    #[test]
    fn hidden_elements_reject_the_extract_before_the_abstract_marker() {
        let html = "<p>Ice</p><script src=/assets/>alert(1)</script>";
        for description in [
            format!("<![CDATA[{html}]]>"),
            html.replace('<', "&lt;").replace('>', "&gt;"),
            "<![CDATA[<script>Abstract: alert(1)</script><p>Ice</p>]]>".to_owned(),
            "<![CDATA[<STYLE>b{}</STYLE>Ice]]>".to_owned(),
            "<style>b{}</style>Ice".to_owned(),
            "Ice<template><p>hidden</p></template>".to_owned(),
            "Ice<noscript/>".to_owned(),
            "<![CDATA[&amp;lt;script&amp;gt;Ice]]>".to_owned(),
        ] {
            assert_eq!(arxiv_description(&description), None, "{description}");
        }
    }

    #[test]
    fn cdata_scans_raw_tags_and_comments_before_decoding() {
        for html in [
            r#"<p title="&quot;">Ice</p><script title="&quot;">alert(1);if(a<b)f();</script>"#,
            "Ice<!-- open",
            "&lt;b&gt;bold&lt;/b&gt;",
            "&amp;lt;b&amp;gt;Ice&amp;lt;/b&amp;gt;",
        ] {
            assert_eq!(
                arxiv_description(&format!("<![CDATA[{html}]]>")),
                None,
                "{html}"
            );
        }
        assert_eq!(
            arxiv_description("<![CDATA[Ice<!-- measurement > confidential -->fire]]>").as_deref(),
            Some("Icefire")
        );
        assert_eq!(
            arxiv_description("<![CDATA[For x &lt; 5 and y &gt; 3, we observe a transition.]]>")
                .as_deref(),
            Some("For x < 5 and y > 3, we observe a transition.")
        );
    }

    #[test]
    fn cdata_and_nested_xml_separate_only_blocks() {
        for (markup, expected) in [
            (
                "The H<sub>2</sub>O molecule is stable.",
                "The H2O molecule is stable.",
            ),
            ("micro<em>scope</em>", "microscope"),
            ("<p>Ice</p><p>fire</p>", "Ice fire"),
            ("a<DIV>b</DIV>c<br/>d", "a b c d"),
        ] {
            for description in [markup.to_owned(), format!("<![CDATA[{markup}]]>")] {
                assert_eq!(
                    arxiv_description(&description).as_deref(),
                    Some(expected),
                    "{description}"
                );
            }
        }
    }

    #[test]
    fn quoted_tag_delimiters_stay_in_the_attribute() {
        for markup in [
            r#"<p title="&quot;">Ice</p>"#,
            r#"<p title="x > y">Ice</p>"#,
            r#"<p title="x &gt; y">Ice</p>"#,
            "<p title='x > y'>Ice</p>",
        ] {
            assert_eq!(plain_extract(markup, 50).as_deref(), Some("Ice"));
        }
        assert_eq!(plain_extract(r#"<p title="x>Ice"#, 50), None);
        assert_eq!(plain_extract("Ice<p", 50), None);
    }

    #[test]
    fn deeply_nested_description_keeps_visible_text() {
        let description = format!("{}Ice{}", "<b> ".repeat(5000), "</b>".repeat(5000));
        assert_eq!(arxiv_description(&description).as_deref(), Some("Ice"));
    }

    #[test]
    fn atom_extracts_reject_nested_hidden_text_and_references() {
        for (field, other) in [("summary", "content"), ("content", "summary")] {
            let xml = format!(
                "<feed><entry><title>Ice</title><link href='https://arxiv.org/abs/1'/>
                <{field}>Ice<template><p>hidden &amp; text</p></template>
                <script>alert(1)</script><style>b{{x:y}}</style><noscript>hidden</noscript>
                fire</{field}><{other}>Fallback</{other}></entry></feed>"
            );
            let rows = items("arxiv-quant-ph", &xml);
            assert_eq!(rows[0].extract, None, "{field}");
        }
    }

    #[test]
    fn extracts_reject_unresolved_references_and_bidi_marks() {
        for text in [
            "Ice &bogus; fire",
            "&#x110000;",
            "&#1114112;",
            "&amp;amp;lt;",
            "Ice&#x061C;fire",
            "Ice&#x200E;fire",
            "Ice&#x200F;fire",
        ] {
            assert_eq!(plain_extract(text, 50), None, "{text}");
        }
    }

    #[test]
    fn extracts_keep_literal_ampersands_and_comparisons() {
        for text in [
            "R&D at A & B",
            "For x < 5 and y > 3, we observe a transition.",
        ] {
            assert_eq!(plain_extract(text, 50).as_deref(), Some(text));
        }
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
