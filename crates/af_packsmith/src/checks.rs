use std::{
    collections::BTreeMap,
    fmt,
    path::{Path, PathBuf},
};

use af_cards::{
    card::{Card, CardKind},
    price::{Band, parse_band},
    tags::{TagRow, parse_tags},
    text::{first_sentence, sentences, words},
    tree::{DiscoveryKind, parse_tree},
    use_row::Field,
};
use ron::error::Error;

use crate::{
    read_text, sorted_entries,
    tables::{Candidate, Tables, read_candidates, read_tables},
    words::contains_term,
};

pub const SLICE_CHECKS: [u8; 16] = [1, 4, 5, 6, 12, 13, 14, 16, 17, 18, 23, 24, 26, 27, 28, 30]; // V3 L6075, L2786

#[derive(Debug)]
pub struct Finding {
    pub check: u8,
    pub card: String,
    pub field: String,
    pub message: String,
}

impl fmt::Display for Finding {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            out,
            "FAIL {} {} {}: {}",
            self.check, self.card, self.field, self.message
        )
    }
}

#[expect(
    dead_code,
    reason = "M15 Tasks 5 to 7 consume the loaded check context"
)]
pub struct CheckContext {
    pub tags: Vec<TagRow>,
    pub band: Band,
    pub tables: Tables,
    pub candidates: BTreeMap<String, Candidate>,
    pub founding: BTreeMap<String, Field>,
}

impl CheckContext {
    pub fn load(
        _cards_src: &Path,
        data: &Path,
        tables: &Path,
        candidates: &Path,
    ) -> Result<Self, String> {
        let tags_path = data.join("cards/tags.ron");
        let tags = parse_tags(&read_text(&tags_path)?)
            .map_err(|error| format!("{}: {error}", tags_path.display()))?;
        let band_path = data.join("cards/bands.ron");
        let band = parse_band(&read_text(&band_path)?)
            .map_err(|error| format!("{}: {error}", band_path.display()))?;
        let tree_path = data.join("home/tree_pla.ron");
        let founding = parse_tree(&read_text(&tree_path)?)
            .map_err(|error| format!("{}: {error}", tree_path.display()))?
            .into_iter()
            .filter(|entry| entry.kind == DiscoveryKind::Held)
            .map(|entry| (entry.id, entry.field))
            .collect();
        Ok(Self {
            tags,
            band,
            tables: read_tables(tables)?,
            candidates: read_candidates(candidates)?,
            founding,
        })
    }
}

pub fn parse_card(file_name: &str, text: &str) -> Result<Card, Vec<Finding>> {
    if text.starts_with('\u{feff}') {
        return Err(schema_failure(
            file_name,
            "file",
            "unexpected UTF-8 byte order mark".into(),
        ));
    }
    let card: Card = ron::from_str(text).map_err(|error| {
        let field = match &error.code {
            Error::NoSuchStructField { found, .. } => found.as_str(),
            Error::MissingStructField { field, .. } | Error::DuplicateStructField { field, .. } => {
                field
            }
            _ => "file",
        };
        schema_failure(file_name, field, error.to_string())
    })?;
    let expected = format!("{}.ron", card.id.replace(':', "_"));
    if file_name != expected {
        return Err(schema_failure(
            &card.id,
            "id",
            format!("file {file_name:?} should be named {expected:?}"),
        ));
    }
    Ok(card)
}

fn schema_failure(card: &str, field: &str, message: String) -> Vec<Finding> {
    vec![Finding {
        check: SLICE_CHECKS[0],
        card: card.into(),
        field: field.into(),
        message,
    }]
}

pub fn check_card(card: &Card, ctx: &CheckContext) -> Vec<Finding> {
    let mut findings = Vec::new();
    check_4(card, &mut findings);
    check_5(card, ctx, &mut findings);
    check_6(card, ctx, &mut findings);
    check_12(card, ctx, &mut findings);
    check_13(card, ctx, &mut findings);
    check_14(card, ctx, &mut findings);
    findings
}

fn finding(check: u8, card: &Card, field: &str, message: impl Into<String>) -> Finding {
    Finding {
        check,
        card: card.id.clone(),
        field: field.into(),
        message: message.into(),
    }
}

fn check_4(card: &Card, findings: &mut Vec<Finding>) {
    match &card.kind {
        CardKind::Real if card.real.is_none() || card.game.is_none() => findings.push(finding(
            4,
            card,
            if card.real.is_none() { "real" } else { "game" },
            "Real cards require both real and game halves",
        )),
        CardKind::Relic | CardKind::Story if card.real.is_some() => findings.push(finding(
            4,
            card,
            "real",
            "Relic and Story cards cannot have a real half",
        )),
        _ => {}
    }
}

fn check_5(card: &Card, ctx: &CheckContext, findings: &mut Vec<Finding>) {
    let Some(real) = &card.real else { return };
    let Some(candidate) = ctx.candidates.get(&card.id) else {
        findings.push(finding(5, card, "candidate", "candidate row is missing"));
        return;
    };
    if normalise_title(&real.title) != normalise_title(&candidate.title) {
        findings.push(finding(
            5,
            card,
            "real.title",
            "does not match the candidate title",
        ));
    }
}

pub fn normalise_title(text: &str) -> String {
    let mut normalized = String::new();
    let mut pending_space = false;
    for character in text.trim().chars() {
        if character.is_whitespace() {
            pending_space = !normalized.is_empty();
            continue;
        }
        if pending_space {
            normalized.push(' ');
            pending_space = false;
        }
        normalized.push(match character {
            '‘' | '’' | 'ʼ' => '\'',
            '“' | '”' => '"',
            '‐' | '‑' | '‒' | '–' | '—' | '−' => '-',
            other => other,
        });
    }
    normalized
}

fn check_6(card: &Card, ctx: &CheckContext, findings: &mut Vec<Finding>) {
    let Some(real) = &card.real else { return };
    let Some(candidate) = ctx.candidates.get(&card.id) else {
        findings.push(finding(6, card, "candidate", "candidate row is missing"));
        return;
    };
    let expected_authors =
        &candidate.authors[..candidate.authors.len().min(ctx.band.author_cap as usize)];
    if real.authors != expected_authors {
        findings.push(finding(
            6,
            card,
            "real.authors",
            "does not match the candidate author order and cap",
        ));
    }
    if real.author_count != candidate.author_count {
        findings.push(finding(
            6,
            card,
            "real.author_count",
            "does not match the candidate author count",
        ));
    }
    if real.byline != candidate.byline {
        findings.push(finding(
            6,
            card,
            "real.byline",
            "does not match the candidate byline",
        ));
    }
}

fn check_12(card: &Card, ctx: &CheckContext, findings: &mut Vec<Finding>) {
    let Some(real) = &card.real else { return };
    let limits = &ctx.band.text;
    if words(&format!("{} {} {}", real.known, real.found, real.matters)) > limits.max_words {
        findings.push(finding(
            12,
            card,
            "real",
            "known, found, and matters exceed the word limit",
        ));
    }
    for (field, text, (minimum, maximum)) in [
        ("real.known", &real.known, limits.known_sentences),
        ("real.found", &real.found, limits.found_sentences),
        ("real.matters", &real.matters, limits.matters_sentences),
    ] {
        let count = sentences(text, &limits.abbreviations).len();
        if count < minimum as usize || count > maximum as usize {
            findings.push(finding(
                12,
                card,
                field,
                format!("has {count} sentences; expected {minimum} to {maximum}"),
            ));
        }
    }
    if real.terms.len() > limits.max_terms as usize {
        findings.push(finding(12, card, "real.terms", "exceeds the term limit"));
    }
    for (term, _) in &real.terms {
        if ![&real.known, &real.found, &real.matters]
            .into_iter()
            .any(|text| contains_term(text, term))
        {
            findings.push(finding(
                12,
                card,
                "real.terms",
                format!("term {term:?} does not occur in the text"),
            ));
        }
    }
}

fn check_13(card: &Card, ctx: &CheckContext, findings: &mut Vec<Finding>) {
    let Some(real) = &card.real else { return };
    let limits = &ctx.band.text;
    let lead_words = words(&real.known) + words(first_sentence(&real.found, &limits.abbreviations));
    if words(first_sentence(&real.found, &limits.abbreviations)) > limits.found_first_max_words {
        findings.push(finding(
            13,
            card,
            "real.found",
            "first sentence exceeds its word limit",
        ));
    }
    if words(&real.known) > limits.known_max_words {
        findings.push(finding(13, card, "real.known", "exceeds its word limit"));
    }
    if lead_words > limits.lead_max_words {
        findings.push(finding(
            13,
            card,
            "real.known+found",
            "lead exceeds its word limit",
        ));
    }
}

fn check_14(card: &Card, ctx: &CheckContext, findings: &mut Vec<Finding>) {
    let mut texts = Vec::new();
    if let Some(real) = &card.real {
        texts.extend([
            real.known.as_str(),
            real.found.as_str(),
            real.matters.as_str(),
        ]);
        for (term, meaning) in &real.terms {
            texts.extend([term.as_str(), meaning.as_str()]);
        }
    }
    if let Some(game) = &card.game {
        texts.push(game.name.as_str());
    }
    for relic in &ctx.tables.relic_nouns {
        if texts.iter().any(|text| contains_term(text, relic)) {
            findings.push(finding(
                14,
                card,
                "text",
                format!("contains relic noun {relic:?}"),
            ));
        }
    }
}

pub fn read_cards(cards_src: &Path) -> Result<Vec<(PathBuf, String)>, String> {
    let mut cards = Vec::new();
    for field in sorted_entries(cards_src)? {
        if !field.is_dir()
            || !field
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| ron::from_str::<Field>(name).is_ok())
        {
            continue;
        }
        for path in sorted_entries(&field)? {
            if path.extension().is_some_and(|extension| extension == "ron") && !path.is_dir() {
                let text = read_text(&path)?;
                cards.push((path, text));
            }
        }
    }
    Ok(cards)
}

#[cfg(test)]
mod tests {
    use super::*;
    use af_cards::{pack::write_card, testkit::fixture_cards};
    use std::path::Path;

    const FILE_NAME: &str = "arxiv_fixture.01.ron";

    fn good_text() -> String {
        write_card(&fixture_cards()[0])
    }

    fn only_check_1(result: Result<Card, Vec<Finding>>, field: &str) {
        let findings = result.unwrap_err();
        assert_eq!(findings.len(), 1, "{findings:?}");
        assert_eq!((findings[0].check, findings[0].field.as_str()), (1, field));
    }

    fn context(card: &Card) -> CheckContext {
        let real = card.real.as_ref().unwrap();
        let candidate = Candidate {
            id: card.id.clone(),
            source: card.prov.source.clone(),
            title: real.title.clone(),
            authors: real.authors.clone(),
            author_count: real.author_count,
            byline: real.byline.clone(),
            abstract_text: real.abstract_text.clone(),
            paper_licence_url: card.prov.paper_licence_url.clone(),
            fields: vec![],
        };
        let tables_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tables");
        let data = include_str!("../../../data/cards/bands.ron");
        CheckContext {
            tags: vec![],
            band: parse_band(data).unwrap(),
            tables: read_tables(&tables_path).unwrap(),
            candidates: BTreeMap::from([(card.id.clone(), candidate)]),
            founding: BTreeMap::new(),
        }
    }

    fn has_check(findings: &[Finding], check: u8) {
        assert!(
            findings.iter().any(|finding| finding.check == check),
            "{findings:?}"
        );
        assert!(
            findings.iter().all(|finding| finding.check == check),
            "{findings:?}"
        );
    }

    #[test]
    fn the_slice_checks_are_the_sixteen_of_v3_11_3() {
        assert_eq!(
            SLICE_CHECKS,
            [1, 4, 5, 6, 12, 13, 14, 16, 17, 18, 23, 24, 26, 27, 28, 30]
        );
    }

    #[test]
    fn check_1_refuses_an_unknown_field() {
        let text = good_text().replacen("rev: 1,", "rev: 1, colour: 3,", 1);
        only_check_1(parse_card(FILE_NAME, &text), "colour");
    }

    #[test]
    fn check_1_refuses_a_missing_required_field() {
        // Change just the field list and preserve the rest of the serialized card.
        let original = good_text();
        let venue = original
            .lines()
            .find(|line| line.trim_start().starts_with("venue:"))
            .unwrap();
        let text = original.replacen(venue, "", 1);
        only_check_1(parse_card(FILE_NAME, &text), "venue");
    }

    #[test]
    fn check_1_refuses_a_file_named_for_another_id() {
        only_check_1(parse_card("arxiv_fixture.02.ron", &good_text()), "id");
    }

    #[test]
    fn check_1_refuses_a_byte_order_mark() {
        only_check_1(
            parse_card(FILE_NAME, &format!("\u{feff}{}", good_text())),
            "file",
        );
    }

    #[test]
    fn check_1_accepts_windows_line_ends() {
        let text = good_text().replace('\n', "\r\n");
        assert!(parse_card(FILE_NAME, &text).is_ok());
    }

    #[test]
    fn check_4_refuses_a_real_card_without_a_game_half() {
        let mut card = fixture_cards()[0].clone();
        card.game = None;
        has_check(&check_card(&card, &context(&card)), 4);
    }

    #[test]
    fn check_5_refuses_a_different_title() {
        let card = fixture_cards()[0].clone();
        let mut ctx = context(&card);
        ctx.candidates.get_mut(&card.id).unwrap().title = "A different title".into();
        has_check(&check_card(&card, &ctx), 5);
    }

    #[test]
    fn check_5_accepts_curly_apostrophes_dashes_and_double_spaces() {
        let mut card = fixture_cards()[0].clone();
        let real = card.real.as_mut().unwrap();
        real.title = "Jupiter’s  storm – rings".into();
        let mut ctx = context(&card);
        ctx.candidates.get_mut(&card.id).unwrap().title = "Jupiter's storm - rings".into();
        assert!(
            !check_card(&card, &ctx)
                .iter()
                .any(|finding| finding.check == 5)
        );
    }

    #[test]
    fn check_6_refuses_four_authors() {
        let mut card = fixture_cards()[0].clone();
        let authors = vec!["A".into(), "B".into(), "C".into(), "D".into()];
        let real = card.real.as_mut().unwrap();
        real.authors = authors.clone();
        real.author_count = 4;
        let mut ctx = context(&card);
        ctx.candidates.get_mut(&card.id).unwrap().authors = authors;
        has_check(&check_card(&card, &ctx), 6);
    }

    #[test]
    fn check_6_refuses_a_wrong_author_count() {
        let card = fixture_cards()[0].clone();
        let mut ctx = context(&card);
        ctx.candidates.get_mut(&card.id).unwrap().author_count += 1;
        has_check(&check_card(&card, &ctx), 6);
    }

    #[test]
    fn check_6_refuses_authors_out_of_order() {
        let mut card = fixture_cards()[0].clone();
        let real = card.real.as_mut().unwrap();
        real.authors = vec!["B".into(), "A".into()];
        real.author_count = 2;
        let mut ctx = context(&card);
        ctx.candidates.get_mut(&card.id).unwrap().authors = vec!["A".into(), "B".into()];
        has_check(&check_card(&card, &ctx), 6);
    }

    #[test]
    fn check_12_refuses_121_words() {
        let mut card = fixture_cards()[0].clone();
        let real = card.real.as_mut().unwrap();
        real.found = format!(
            "{}. {}.",
            vec!["wind"; 22].join(" "),
            vec!["wind"; 94].join(" ")
        );
        has_check(&check_card(&card, &context(&card)), 12);
    }

    #[test]
    fn check_12_refuses_a_one_sentence_found() {
        let mut card = fixture_cards()[0].clone();
        card.real.as_mut().unwrap().found = "Only one sentence.".into();
        has_check(&check_card(&card, &context(&card)), 12);
    }

    #[test]
    fn check_12_refuses_five_terms() {
        let mut card = fixture_cards()[0].clone();
        card.real.as_mut().unwrap().terms.extend(
            ["wind", "speeds", "altitude", "winter"]
                .into_iter()
                .map(|term| (term.into(), "meaning".into())),
        );
        let ctx = context(&card);
        let findings = check_card(&card, &ctx);
        has_check(&findings, 12);
        assert!(findings.iter().any(|finding| finding.field == "real.terms"));
    }

    #[test]
    fn check_12_refuses_a_term_not_in_the_text() {
        let mut card = fixture_cards()[0].clone();
        card.real.as_mut().unwrap().terms[0].0 = "cyclone".into();
        has_check(&check_card(&card, &context(&card)), 12);
    }

    #[test]
    fn check_13_refuses_a_23_word_first_sentence_of_found() {
        let mut card = fixture_cards()[0].clone();
        card.real.as_mut().unwrap().found = format!(
            "{}. The change persisted through winter.",
            vec!["wind"; 23].join(" ")
        );
        has_check(&check_card(&card, &context(&card)), 13);
    }

    #[test]
    fn check_13_refuses_a_39_word_known() {
        let mut card = fixture_cards()[0].clone();
        card.real.as_mut().unwrap().known = format!("{}.", vec!["wind"; 39].join(" "));
        has_check(&check_card(&card, &context(&card)), 13);
    }

    #[test]
    fn check_13_refuses_a_lead_over_lead_max_words() {
        let mut card = fixture_cards()[0].clone();
        let real = card.real.as_mut().unwrap();
        real.known = format!("{}.", vec!["wind"; 30].join(" "));
        real.found = format!(
            "{}. The change persisted through winter.",
            vec!["wind"; 21].join(" ")
        );
        let mut ctx = context(&card);
        ctx.band.text.lead_max_words = 50;
        let findings = check_card(&card, &ctx);
        has_check(&findings, 13);
        assert_eq!(findings[0].field, "real.known+found");
    }

    #[test]
    fn check_14_refuses_core_in_found() {
        let mut card = fixture_cards()[0].clone();
        card.real.as_mut().unwrap().found =
            "A core was measured. The change persisted through winter.".into();
        has_check(&check_card(&card, &context(&card)), 14);
    }

    #[test]
    fn check_14_refuses_cores_in_matters() {
        let mut card = fixture_cards()[0].clone();
        card.real.as_mut().unwrap().matters = "Cores affect the forecast.".into();
        has_check(&check_card(&card, &context(&card)), 14);
    }

    #[test]
    fn check_14_refuses_the_link_in_a_term_meaning() {
        let mut card = fixture_cards()[0].clone();
        card.real.as_mut().unwrap().terms[0].1 = "the Link guides the route".into();
        has_check(&check_card(&card, &context(&card)), 14);
    }

    #[test]
    fn check_14_refuses_aethers_in_the_play_name() {
        let mut card = fixture_cards()[0].clone();
        card.game.as_mut().unwrap().name = "Aether's Edge".into();
        has_check(&check_card(&card, &context(&card)), 14);
    }

    #[test]
    fn check_14_passes_score_nanolattice_and_linked() {
        let mut card = fixture_cards()[0].clone();
        card.real.as_mut().unwrap().found = "The score, nanolattice, and linked result were measured. The change persisted through winter.".into();
        assert!(
            !check_card(&card, &context(&card))
                .iter()
                .any(|finding| finding.check == 14)
        );
    }

    #[test]
    fn check_14_does_not_search_the_title() {
        let mut card = fixture_cards()[0].clone();
        card.real.as_mut().unwrap().title = "Core of the storm".into();
        assert!(
            !check_card(&card, &context(&card))
                .iter()
                .any(|finding| finding.check == 14)
        );
    }

    #[test]
    fn a_card_with_no_candidates_row_gets_check_5_and_6_findings() {
        let card = fixture_cards()[0].clone();
        let mut ctx = context(&card);
        ctx.candidates.clear();
        let findings = check_card(&card, &ctx);
        assert!(findings.iter().any(|finding| finding.check == 5));
        assert!(findings.iter().any(|finding| finding.check == 6));
    }
}
