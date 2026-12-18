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
    let allow_extract = feed.extract && !xml.contains("<!DOCTYPE") && !xml.contains("<!ENTITY");
    let mut items: Vec<_> = document
        .entries
        .iter()
        .filter_map(|entry| {
            let title = entry
                .title
                .as_deref()
                .filter(|title| is_plain_text(title))?;
            let link = checked_link(feed, entry.row_link(feed.source)?, config)?;
            let extract = if allow_extract {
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

/// Both XML boundaries and HTML tokens use the same replacement.
fn separator(name: &str) -> Option<&'static str> {
    match name.to_ascii_lowercase().as_str() {
        "p" | "br" | "div" | "li" | "ul" | "ol" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6"
        | "blockquote" | "hr" | "pre" | "table" | "tr" | "td" | "th" | "dt" | "dd" | "dl"
        | "figure" | "figcaption" | "section" | "article" | "header" | "footer" => Some(" "),
        "a" | "em" | "i" | "b" | "strong" | "sub" | "sup" | "span" | "abbr" | "code" | "small"
        | "mark" | "cite" | "q" | "s" | "u" | "time" => Some(""),
        _ => None,
    }
}

fn name_and_rest(input: &str) -> Option<(&str, &str)> {
    if !input.as_bytes().first()?.is_ascii_alphabetic() {
        return None;
    }
    let len = input
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'-')
        .count();
    Some(input.split_at(len))
}

fn after_value(input: &str) -> Option<&str> {
    if let Some(quote @ ('\'' | '"')) = input.chars().next() {
        let (value, rest) = input[1..].split_once(quote)?;
        return (!value.contains(['<', '>'])).then_some(rest);
    }
    let end = input.find(|ch: char| ch.is_whitespace() || "\"'<>=`".contains(ch))?;
    (end > 0).then_some(&input[end..])
}

fn after_tag<'a>(input: &'a str, output: &mut String) -> Option<&'a str> {
    if let Some(comment) = input.strip_prefix("!--") {
        return Some(comment.split_once("-->")?.1);
    }
    let (name, mut rest) = name_and_rest(input.strip_prefix('/').unwrap_or(input))?;
    output.push_str(separator(name)?);
    loop {
        let trimmed = rest.trim_start();
        if let Some(after) = trimmed
            .strip_prefix('>')
            .or_else(|| trimmed.strip_prefix("/>"))
        {
            return Some(after);
        }
        if trimmed.len() == rest.len() {
            return None;
        }
        let (_, tail) = name_and_rest(trimmed)?;
        rest = match tail.strip_prefix('=') {
            Some(value) => after_value(value)?,
            None => tail,
        };
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExtractKind {
    Text,
    Html,
    Xhtml,
    Unsupported,
}

fn contains_tag_start(text: &str, kind: ExtractKind) -> bool {
    text.as_bytes().windows(2).enumerate().any(|(index, pair)| {
        if !matches!(pair, [b'<', b'a'..=b'z' | b'A'..=b'Z' | b'/' | b'!' | b'?']) {
            return false;
        }
        // Keep plain comparisons such as x<y, including before another word.
        let comparison = kind == ExtractKind::Text
            && text[..index].ends_with(|c: char| c.is_ascii_alphanumeric())
            && pair[1].is_ascii_alphabetic()
            && text[index + 2..]
                .chars()
                .next()
                .is_none_or(char::is_whitespace);
        !comparison
    })
}

fn check_segment(text: &str, kind: ExtractKind) -> Option<()> {
    if text.chars().any(|ch| {
        matches!(ch, '\u{061c}' | '\u{200e}' | '\u{200f}')
            || (!matches!(ch, '<' | '>' | '\t' | '\n' | '\r') && is_forbidden_in_plain_text(ch))
    }) || text.split('&').skip(1).any(|tail| {
        let Some((name, _)) = tail.split_once(';') else {
            return false;
        };
        let name = name.strip_prefix('#').unwrap_or(name);
        !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric())
    }) {
        return None;
    }
    if kind != ExtractKind::Text && contains_tag_start(text, kind) {
        return None;
    }
    Some(())
}

fn append_html_segment(text: &str, output: &mut String) -> Option<()> {
    let start = output.len();
    decode_entities(text, output);
    check_segment(&output[start..], ExtractKind::Html)
}

fn append_html(mut text: &str, output: &mut String) -> Option<()> {
    let mut offset = 0;
    while let Some(index) = text[offset..].find('<') {
        let end = offset + index;
        let tail = &text[end + 1..];
        if tail
            .chars()
            .next()
            .is_none_or(|ch| ch.is_whitespace() || ch.is_ascii_digit() || ch == '=')
        {
            offset = end + 1;
            continue;
        }
        append_html_segment(&text[..end], output)?;
        text = after_tag(tail, output)?;
        offset = 0;
    }
    append_html_segment(text, output)
}

impl ExtractKind {
    /// Process accumulated text at nested element tags and at the end of the extract.
    pub(crate) fn append(
        self,
        text: &str,
        boundary: Option<&str>,
        output: &mut String,
    ) -> Option<()> {
        match self {
            Self::Unsupported => return None,
            Self::Html => append_html(text, output)?,
            Self::Text | Self::Xhtml => {
                check_segment(text, self)?;
                output.push_str(text);
            }
        }
        if let Some(name) = boundary {
            if self == Self::Text {
                return None;
            }
            output.push_str(separator(name)?);
        } else if contains_tag_start(output, self) {
            // Removing inline tags can join a literal '<' to a tag name.
            return None;
        }
        Some(())
    }
}

pub fn plain_extract(markup: &str, max_chars: u32) -> Option<String> {
    let mut text = String::new();
    ExtractKind::Html.append(markup, None, &mut text)?;
    finish_extract(&text, max_chars)
}

fn finish_extract(text: &str, max_chars: u32) -> Option<String> {
    let plain = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if plain.is_empty() || max_chars == 0 {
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
        let markup = "<p>Ice &amp; <b>fire</b></p><br/>";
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
            "x<y <script>Abstract: alert(1);if(a<b)f();</script>",
            "For x<y and z>3, we observe a transition.",
            r#"<p title="x > y">Ice</p>"#,
            "<p title='x > y'>Ice</p>",
            "Ice &bogus; fire",
            "Ice&#x061C;fire",
            "Ice&#x200E;fire",
            "Ice&#x200F;fire",
            "Ice&#x110000;fire",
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
            r#"<p title="x &gt; y">Ice</p>"#,
            "<p data-id=42 hidden>Ice</p>",
        ] {
            assert_eq!(
                arxiv_description(&format!("<![CDATA[{markup}]]>")).as_deref(),
                Some("Ice")
            );
        }
        assert_eq!(plain_extract(r#"<p title="x>Ice"#, 50), None);
        assert_eq!(plain_extract("Ice<p", 50), None);
    }

    #[test]
    fn only_complete_allowed_tags_are_removed() {
        for markup in [
            "Ice<iframe>",
            "Ice<object>",
            "Ice<svg>",
            "Ice<math>",
            "Ice<img src=x>",
            "Ice<unknown/>",
            "Ice<p _id>",
            "Ice<p title =x>",
            "Ice<p title= x>",
            "Ice<p title=>",
            "Ice<p x='a'b>",
            "Ice<p x=a=b>",
            "Ice<p x=`a`>",
            "Ice<p <b>",
            "Ice<p title='<b'>",
            "Ice<?xml?>",
            "Ice<>",
            "Ice<:p>",
        ] {
            assert_eq!(plain_extract(markup, 50), None, "{markup}");
        }
        let text = "x<5 y<=2 z < 3 <";
        assert_eq!(plain_extract(text, 50).as_deref(), Some(text));
    }

    #[test]
    fn xml_comments_and_processing_instructions_do_not_split_html_tags() {
        for gap in ["<!-- -->", "<?note ignored?>"] {
            let body = format!("&lt;{gap}script&gt;alert(1)&lt;{gap}/script&gt;");
            let atom = format!(
                r#"<feed><entry><title>Ice</title><link href="https://arxiv.org/abs/1"/>
                <summary type="html">{body}</summary></entry></feed>"#
            );
            assert_eq!(items("arxiv-quant-ph", &atom)[0].extract, None);
            assert_eq!(arxiv_description(&body), None);
        }
    }

    #[test]
    fn extract_collapses_xml_whitespace_and_rejects_other_controls() {
        assert_eq!(
            arxiv_description("<![CDATA[Ice\t\n\r and&#10;fire]]>").as_deref(),
            Some("Ice and fire")
        );
        assert_eq!(arxiv_description("<![CDATA[Ice\u{0007}fire]]>"), None);
    }

    #[test]
    fn joined_html_and_xml_segments_must_not_form_tag_starts() {
        for (body, expected) in [
            (
                "&lt;<em>script</em>&gt;alert(1)&lt;<em>/script</em>&gt;",
                None,
            ),
            ("a &lt;<em>b</em>", None),
            ("For x &lt; <em>5</em>", Some("For x < 5")),
        ] {
            let cdata = format!("<![CDATA[{body}]]>");
            assert_eq!(arxiv_description(&cdata).as_deref(), expected, "{cdata}");
            assert_eq!(arxiv_description(body).as_deref(), expected, "{body}");
        }
    }

    #[test]
    fn xml_and_html_boundaries_keep_references_literal() {
        for description in [
            "<![CDATA[The notation &<em>alpha</em>; is literal.]]>",
            "The notation &amp;<em>alpha</em>; is literal.",
            "<![CDATA[The notation &<!-- note -->alpha; is literal.]]>",
        ] {
            assert_eq!(
                arxiv_description(description).as_deref(),
                Some("The notation &alpha; is literal.")
            );
        }
        for text in ["R&D", "For x < 5 and y > 3, we observe a transition."] {
            assert_eq!(
                arxiv_description(&format!("<![CDATA[{text}]]>")).as_deref(),
                Some(text)
            );
        }
        let hidden = "<p>Ice</p><script>alert(1)</script><style>body{display:none}</style>";
        assert_eq!(arxiv_description(hidden), None);
        assert_eq!(arxiv_description(&format!("<![CDATA[{hidden}]]>")), None);
    }

    #[test]
    fn dtd_disables_all_extracts_but_keeps_rows() {
        for (entity, summary) in [
            (
                "format \"html\"",
                r#"<summary type="&format;">&lt;script&gt;alert(1)&lt;/script&gt;</summary>"#,
            ),
            ("alpha \"Ice\"", r#"<summary type="text">&alpha;</summary>"#),
        ] {
            let xml = format!(
                r#"<!DOCTYPE feed [<!ENTITY {entity}>]><feed>
                <entry><title>Ice</title><link href="https://arxiv.org/abs/1"/>{summary}</entry>
                <entry><title>Snow</title><link href="https://arxiv.org/abs/2"/><summary>Safe</summary></entry></feed>"#
            );
            let rows = items("arxiv-quant-ph", &xml);
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[0].title, "Ice");
            assert_eq!(rows[0].link, "https://arxiv.org/abs/1");
            assert!(rows.iter().all(|row| row.extract.is_none()));
        }
    }

    #[test]
    fn atom_text_preserves_comparisons_and_html_rejects_unknown_tags() {
        let sentence = "For x&lt;y and z&gt;3, we observe a transition.";
        for field in ["summary", "content"] {
            for (attr, body, expected) in [
                (
                    "",
                    sentence,
                    Some("For x<y and z>3, we observe a transition."),
                ),
                (
                    " type='text'",
                    sentence,
                    Some("For x<y and z>3, we observe a transition."),
                ),
                (" type='html'", sentence, None),
                (
                    " type='xhtml'",
                    "<div>micro<em>scope</em></div>",
                    Some("microscope"),
                ),
                (" type='xhtml'", "<div>Ice<y/>fire</div>", None),
                (" type='other'", "Ice", None),
                (" type='&format;'", "Ice", None),
                (" type='foo'", "Ice", None),
                ("", "Ice", Some("Ice")),
                (" type='text'", "For x&lt;y", Some("For x<y")),
                (" type='text'", "&lt;script", None),
            ] {
                let xml = format!(
                    "<feed><entry><title>Ice</title><link href='https://arxiv.org/abs/1'/><{field}{attr}>{body}</{field}></entry></feed>"
                );
                assert_eq!(
                    items("arxiv-quant-ph", &xml)[0].extract.as_deref(),
                    expected,
                    "{xml}"
                );
            }
        }
    }

    #[test]
    fn encoded_content_checks_html_before_finding_the_decoded_marker() {
        let xml = "<rss><channel><item><title>Ice</title><link>https://arxiv.org/abs/1</link>
            <content:encoded><![CDATA[Metadata Abstr&#97;ct: <p>Ice &amp; fire</p>]]></content:encoded>
            </item></channel></rss>";
        assert_eq!(
            items("arxiv-quant-ph", xml)[0].extract.as_deref(),
            Some("Ice & fire")
        );
    }

    #[test]
    fn deeply_nested_extension_preserves_the_headline() {
        let xml = format!(
            "<rss><channel><item><extension>{}{}</extension>
            <title>Ice</title><link>https://arxiv.org/abs/1</link></item></channel></rss>",
            "<b>".repeat(5000),
            "</b>".repeat(5000)
        );
        assert_eq!(items("arxiv-quant-ph", &xml)[0].title, "Ice");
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
        assert_eq!(
            rows[0].extract.as_deref(),
            Some(
                "We show that a ring of twelve trapped ions can hold a quantum state for a long time. A second sentence adds detail about the method."
            )
        );
        assert_eq!(
            rows[1].extract.as_deref(),
            Some(
                r"$\alpha$-stable noise limits the fidelity of a two-qubit gate. We bound the effect."
            )
        );
        assert_eq!(
            arxiv_description("Metadata Abstract: Ice").as_deref(),
            Some("Ice")
        );
    }

    #[test]
    fn html_description_fixture_reads_as_plain_text() {
        let rows = items(
            "arxiv-quant-ph",
            include_str!("../tests/fixtures/extract-html.xml"),
        );
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].extract, None); // The fixture includes an img tag.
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
