//! Giving a headline from a keyword-tagged feed one of the fields that feed may give.
use crate::feeds::KeywordRules;
use af_cards::use_row::Field;
use std::cmp::Reverse;
use std::collections::BTreeSet;

/// The field of a headline, or `None` when the item is left out.
///
/// A headline holding an excluded phrase (staff, an event, a tender) is left out. Otherwise the
/// allowed field with the most distinct keyword phrases in the headline wins, and the earlier
/// `Field` wins a tie. A field that is not in `allowed` is never chosen.
pub fn tag(title: &str, allowed: &[Field], keywords: &KeywordRules) -> Option<Field> {
    let title = lowercase_words(title);
    if is_excluded(&title, keywords) {
        return None;
    }
    let matches_of = |field: Field| distinct_matches(&title, phrases_of(keywords, field));
    let candidates = allowed.iter().map(|&field| (matches_of(field), field));
    let matched = candidates.filter(|&(matches, _)| matches > 0);
    let best = matched.max_by_key(|&(matches, field)| (matches, Reverse(field)));
    best.map(|(_, field)| field)
}

/// The words of a text in lower case: runs of letters and digits, anything else separates them.
/// Only ASCII letters change case. A headline and a keyword are split the same way.
pub(crate) fn lowercase_words(text: &str) -> Vec<String> {
    let words = text.split(|c: char| !c.is_alphanumeric());
    words
        .filter(|word| !word.is_empty())
        .map(str::to_ascii_lowercase)
        .collect()
}

/// Whether `phrase` is a run of whole words in `title`. A phrase with no word is never found, so
/// an empty phrase cannot match every headline.
fn occurs_in(title: &[String], phrase: &[String]) -> bool {
    !phrase.is_empty() && title.windows(phrase.len()).any(|run| run == phrase)
}

fn is_excluded(title: &[String], keywords: &KeywordRules) -> bool {
    let excluded = keywords.exclude.iter().map(String::as_str);
    excluded
        .map(lowercase_words)
        .any(|phrase| occurs_in(title, &phrase))
}

fn phrases_of(keywords: &KeywordRules, field: Field) -> &[String] {
    let phrases = keywords.fields.get(&field);
    phrases.map(Vec::as_slice).unwrap_or_default()
}

/// How many different phrases of `phrases` occur in `title`. A phrase counts once, however often
/// the headline says it and however often, or in however many spellings, the list holds it.
fn distinct_matches(title: &[String], phrases: &[String]) -> usize {
    let phrase_words = phrases.iter().map(String::as_str).map(lowercase_words);
    let found = phrase_words.filter(|phrase| occurs_in(title, phrase));
    found.collect::<BTreeSet<_>>().len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feeds::{NewsConfig, builtin_config};

    const ALL_FIELDS: &[Field] = &[
        Field::ENG,
        Field::MAT,
        Field::PHY,
        Field::COM,
        Field::BIO,
        Field::PLA,
    ];

    fn builtin_keywords() -> KeywordRules {
        builtin_config().unwrap().keywords
    }

    /// `title` as the feed `feed_id` would have it tagged: with the fields that feed may give.
    fn tag_in_feed(config: &NewsConfig, feed_id: &str, title: &str) -> Option<Field> {
        let feed = config.feed(feed_id).unwrap();
        tag(title, &feed.keyword_fields, &config.keywords)
    }

    fn assert_tags(config: &NewsConfig, feed_id: &str, cases: &[(&str, Option<Field>)]) {
        for &(title, expected) in cases {
            let tagged = tag_in_feed(config, feed_id, title);
            assert_eq!(tagged, expected, "{feed_id}: {title}");
        }
    }

    fn reversed(keywords: &KeywordRules) -> KeywordRules {
        let mut keywords = keywords.clone();
        for phrases in keywords.fields.values_mut() {
            phrases.reverse();
        }
        keywords.exclude.reverse();
        keywords
    }

    #[test]
    fn horizon_headlines_get_their_fields() {
        let config = builtin_config().unwrap();
        let cases = [
            ("A new perovskite coating", Some(Field::MAT)),
            ("Wetland biodiversity rises", Some(Field::BIO)),
        ];
        assert_tags(&config, "horizon", &cases);
    }

    #[test]
    fn cordis_headlines_get_their_fields() {
        let config = builtin_config().unwrap();
        let cases = [
            ("Quantum optics in a new laboratory", Some(Field::PHY)),
            ("Machine learning improves a forecast", Some(Field::COM)),
        ];
        assert_tags(&config, "cordis", &cases);
    }

    #[test]
    fn jrc_headlines_get_their_fields() {
        let config = builtin_config().unwrap();
        let cases = [
            ("Earth observation tracks drought", Some(Field::PLA)),
            ("Bridge monitoring improves inspections", Some(Field::ENG)),
            ("Particle physics detector upgraded", Some(Field::PHY)),
            ("Biodiversity and genomics in focus", Some(Field::BIO)),
        ];
        assert_tags(&config, "jrc", &cases);
    }

    #[test]
    fn the_review_terms_tag_their_fields() {
        let config = builtin_config().unwrap();
        let cases = [
            ("Engineering teams test a design", Some(Field::ENG)),
            ("Energy storage reaches a milestone", Some(Field::ENG)),
            ("Materials science meets recycling", Some(Field::MAT)),
            ("Particle physics detector upgraded", Some(Field::PHY)),
            (
                "Artificial intelligence reads satellite images",
                Some(Field::COM),
            ),
            ("Supercomputing speeds up a simulation", Some(Field::COM)),
            ("Genomics maps a rare disease", Some(Field::BIO)),
            ("Climate shapes coastal towns", Some(Field::PLA)),
            ("Planetary science guides a new mission", Some(Field::PLA)),
        ];
        assert_tags(&config, "horizon", &cases);
    }

    #[test]
    fn the_widened_phrases_tag_the_2026_12_13_capture() {
        let config = builtin_config().unwrap();
        let cordis = [
            ("A smarter route to renewable methanol", Some(Field::ENG)),
            (
                "Transforming wind turbine waste into valuable industrial resources",
                Some(Field::ENG),
            ),
            (
                "Discover the Horizon projects strengthening Europe’s advanced therapies ecosystem",
                Some(Field::BIO),
            ),
            (
                "Love it or hate it, ignoring AI won’t stop its impact on you",
                None,
            ),
            ("Do you know what science means? Think again", None),
        ];
        assert_tags(&config, "cordis", &cordis);
        let jrc = [
            (
                "El Niño drives early season drought in Southern Africa and both dry and wet extremes in South America",
                Some(Field::PLA),
            ),
            (
                "2025 fire season: official data from 35 countries show how record season unfolded",
                Some(Field::PLA),
            ),
            (
                "Fusion energy: EU leads research, China drives innovation, the US tops investments",
                Some(Field::ENG),
            ),
            (
                "Combining solar PV and farming can be a win-win for energy and food",
                Some(Field::ENG),
            ),
            (
                "E-bike batteries: new guidelines for quantifying the carbon footprint",
                Some(Field::ENG),
            ),
            (
                "EU hydrogen expansion unlikely to strain most water supplies",
                Some(Field::ENG),
            ),
            // Materials and biology, which the JRC feed may also give (owner 2026-12-15).
            (
                "Advanced materials key to cutting critical raw material reliance in strategic sectors",
                Some(Field::MAT),
            ),
            (
                "New JRC laboratory method strengthens Europe’s early\u{2011}warning system for bird flu",
                Some(Field::BIO),
            ),
            ("How can Europe counter hybrid warfare?", None),
        ];
        assert_tags(&config, "jrc", &jrc);
        let horizon = [
            (
                "Powered by algae: Could planes and ships run on biofuels?",
                Some(Field::ENG),
            ),
            (
                "Dung beetles’ inner compass could inspire cutting-edge miniature robotics",
                Some(Field::ENG),
            ),
            (
                "Sunlight, water and a new, cleaner way to make green hydrogen",
                Some(Field::ENG),
            ),
            (
                "Digital tools help hydropower plants respect nature while generating energy",
                Some(Field::ENG),
            ),
            (
                "New advanced materials could give electric motors an efficiency boost",
                Some(Field::MAT),
            ),
            (
                "Growing greener materials for Europe’s home renovations",
                Some(Field::MAT),
            ),
            (
                "Ladybirds and faba beans help fight crop pests",
                Some(Field::BIO),
            ),
            (
                "Finding better options when brain cancer returns",
                Some(Field::BIO),
            ),
            ("How AI could replace animal testing", Some(Field::BIO)),
            (
                "Using AI to stay one step ahead of dementia",
                Some(Field::BIO),
            ),
            (
                "From ancient ruins to vanishing beaches: Mapping risks to Europe’s shores",
                Some(Field::PLA),
            ),
            ("Next steps", None),
            ("Win-win: Making remote work work for everyone", None),
        ];
        assert_tags(&config, "horizon", &horizon);
        let hacker_news = [
            (
                "Engineered fabric cools skin by up to 12°C in extreme heat",
                Some(Field::MAT),
            ),
            (
                "AI agent cracks HDMI's HDCP 2.x encryption with keys from 303 monitors",
                Some(Field::COM),
            ),
            ("Young viewers are losing interest in AI-made content", None),
            ("Bild AI (YC W25) Is a Founding Product Engineer", None),
            ("Serial Diners Official Rules", None),
            (
                "A guide through civil court for people who show up alone",
                None,
            ),
        ];
        assert_tags(&config, "hackernews", &hacker_news);
    }

    #[test]
    fn an_untagged_story_gives_none() {
        let keywords = builtin_keywords();
        let title = "Ministers meet to discuss the annual budget";
        assert_eq!(tag(title, ALL_FIELDS, &keywords), None);
    }

    #[test]
    fn a_field_outside_the_allowed_ones_is_never_chosen() {
        let keywords = builtin_keywords();
        let title = "Biodiversity and genomics meet earth observation";
        assert_eq!(tag(title, ALL_FIELDS, &keywords), Some(Field::BIO));
        let without_biology = [Field::ENG, Field::COM, Field::PLA];
        assert_eq!(tag(title, &without_biology, &keywords), Some(Field::PLA));
    }

    #[test]
    fn no_allowed_field_and_no_words_give_none() {
        let keywords = builtin_keywords();
        let title = "Quantum optics in a new laboratory";
        assert_eq!(tag(title, &[], &keywords), None);
        assert_eq!(tag("", ALL_FIELDS, &keywords), None);
    }

    #[test]
    fn a_staff_event_or_tender_headline_gives_none() {
        let keywords = builtin_keywords();
        let without_exclusions = KeywordRules {
            exclude: Vec::new(),
            ..keywords.clone()
        };
        let cases = [
            ("New staff join the quantum optics team", Field::PHY),
            ("Save the date: biodiversity info day", Field::BIO),
            ("Call for tenders: earth observation services", Field::PLA),
        ];
        for (title, field) in cases {
            let kept_without_the_rule = tag(title, ALL_FIELDS, &without_exclusions);
            assert_eq!(kept_without_the_rule, Some(field), "{title}");
            assert_eq!(tag(title, ALL_FIELDS, &keywords), None, "{title}");
        }
    }

    #[test]
    fn an_excluded_phrase_is_a_whole_word_too() {
        let keywords = builtin_keywords();
        let title = "Staffordshire university tests quantum optics";
        assert_eq!(tag(title, ALL_FIELDS, &keywords), Some(Field::PHY));
    }

    #[test]
    fn a_keyword_inside_an_unrelated_word_gives_none() {
        let keywords = builtin_keywords();
        let title = "Hikers acclimate to altitude";
        assert_eq!(tag(title, ALL_FIELDS, &keywords), None);
    }

    #[test]
    fn a_letter_outside_ascii_does_not_end_a_word() {
        let keywords = builtin_keywords();
        let title = "Perovskite\u{e9} sensors";
        assert_eq!(tag(title, ALL_FIELDS, &keywords), None);
    }

    #[test]
    fn a_phrase_needs_its_words_next_to_each_other() {
        let keywords = builtin_keywords();
        let title = "Machine tools and deep learning methods";
        assert_eq!(tag(title, ALL_FIELDS, &keywords), None);
    }

    #[test]
    fn case_and_punctuation_do_not_matter() {
        let keywords = builtin_keywords();
        let shouted = "QUANTUM-OPTICS: a new laboratory";
        assert_eq!(tag(shouted, ALL_FIELDS, &keywords), Some(Field::PHY));
        let typeset = "Europe\u{2019}s earth observation\u{2026} tracks drought";
        assert_eq!(tag(typeset, ALL_FIELDS, &keywords), Some(Field::PLA));
    }

    #[test]
    fn the_field_with_the_most_distinct_matches_wins() {
        let keywords = builtin_keywords();
        let title = "Perovskite sensors track biodiversity and genomics";
        assert_eq!(tag(title, ALL_FIELDS, &keywords), Some(Field::BIO));
    }

    #[test]
    fn an_equal_match_goes_to_the_earlier_field_whatever_the_order_of_the_inputs() {
        let keywords = builtin_keywords();
        let title = "Perovskite sensors measure biodiversity";
        let forward = tag(title, &[Field::MAT, Field::BIO], &keywords);
        let backward = tag(title, &[Field::BIO, Field::MAT], &keywords);
        let reordered = tag(title, ALL_FIELDS, &reversed(&keywords));
        assert_eq!(forward, Some(Field::MAT));
        assert_eq!(backward, Some(Field::MAT));
        assert_eq!(reordered, Some(Field::MAT));
    }

    #[test]
    fn reordering_the_keywords_changes_no_tag() {
        let keywords = builtin_keywords();
        let reordered = reversed(&keywords);
        let titles = [
            "A new perovskite coating",
            "Quantum optics and machine learning meet",
            "Perovskite sensors track biodiversity and genomics",
            "Call for tenders: earth observation services",
        ];
        for title in titles {
            let before = tag(title, ALL_FIELDS, &keywords);
            assert_eq!(tag(title, ALL_FIELDS, &reordered), before, "{title}");
        }
    }

    #[test]
    fn a_phrase_said_twice_in_a_headline_counts_once() {
        let keywords = builtin_keywords();
        let title = "Biodiversity, biodiversity and perovskite sensors";
        assert_eq!(tag(title, ALL_FIELDS, &keywords), Some(Field::MAT));
    }

    #[test]
    fn a_phrase_listed_twice_counts_once() {
        let mut keywords = builtin_keywords();
        let materials = keywords.fields.get_mut(&Field::MAT).unwrap();
        materials.push("PEROVSKITE".into());
        let title = "Genomics and biodiversity with perovskite";
        assert_eq!(tag(title, ALL_FIELDS, &keywords), Some(Field::BIO));
    }

    #[test]
    fn a_phrase_without_a_word_matches_nothing() {
        let mut keywords = builtin_keywords();
        let physics = keywords.fields.get_mut(&Field::PHY).unwrap();
        physics.push(String::new());
        keywords.exclude.push(" - ".into());
        assert_eq!(tag("Anything at all", ALL_FIELDS, &keywords), None);
        let title = "Quantum optics in a new laboratory";
        assert_eq!(tag(title, ALL_FIELDS, &keywords), Some(Field::PHY));
    }

    #[test]
    fn words_are_lower_case_runs_of_letters_and_digits() {
        let words = lowercase_words("Machine-Learning, 2026!  Zürich");
        assert_eq!(words, ["machine", "learning", "2026", "zürich"]);
    }
}
