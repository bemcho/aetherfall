use std::{
    collections::BTreeMap,
    fmt,
    path::{Path, PathBuf},
};

use af_cards::{
    card::{Card, CardKind, GameHalf},
    price::{Band, band_findings, forbidden_findings, parse_band, shape_findings},
    tags::{TagRow, parse_tags, tag},
    text::{first_sentence, sentences, words},
    tree::{DiscoveryKind, parse_tree},
    use_row::{Field, Use},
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
        let founding = read_founding(&read_text(&tree_path)?)
            .map_err(|error| format!("{}: {error}", tree_path.display()))?;
        Ok(Self {
            tags,
            band,
            tables: read_tables(tables)?,
            candidates: read_candidates(candidates)?,
            founding,
        })
    }
}

fn read_founding(text: &str) -> Result<BTreeMap<String, Field>, String> {
    Ok(parse_tree(text)?
        .into_iter()
        .filter(|entry| entry.kind == DiscoveryKind::Held)
        .map(|entry| (entry.id, entry.field))
        .collect())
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
    check_16(card, ctx, &mut findings);
    check_17(card, &mut findings);
    check_18(card, ctx, &mut findings);
    check_23(card, ctx, &mut findings);
    check_24(card, ctx, &mut findings);
    check_26(card, ctx, &mut findings);
    check_27(card, ctx, &mut findings);
    check_28(card, ctx, &mut findings);
    check_30(card, ctx, &mut findings);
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

fn is_arxiv(card: &Card, candidate: Option<&Candidate>) -> bool {
    card.prov.source == "arXiv" || candidate.is_some_and(|row| row.source == "arXiv")
}

fn check_16(card: &Card, ctx: &CheckContext, findings: &mut Vec<Finding>) {
    if card.real.is_none() {
        return;
    }
    let prov = &card.prov;
    let licences = &ctx.tables.licences;
    let shown = licences.shown.contains(&prov.licence);
    if !shown && !prov.licence.ends_with(&licences.link_only_suffix) {
        findings.push(finding(16, card, "prov.licence", "unknown licence"));
    }
    if prov.abstract_ok != shown {
        findings.push(finding(
            16,
            card,
            "prov.abstract_ok",
            format!("expected {shown} under {}", prov.licence),
        ));
    }

    let candidate = ctx.candidates.get(&card.id);
    if is_arxiv(card, candidate) {
        if candidate.is_some_and(|row| row.source != prov.source) {
            findings.push(finding(
                16,
                card,
                "prov.source",
                "does not match the candidate source",
            ));
        }
        if prov.licence != "CC0-1.0 (metadata)" {
            findings.push(finding(
                16,
                card,
                "prov.licence",
                "arXiv metadata requires CC0-1.0 (metadata)",
            ));
        }
        if candidate.is_some_and(|row| row.paper_licence_url != prov.paper_licence_url) {
            findings.push(finding(
                16,
                card,
                "prov.paper_licence_url",
                "does not match the candidate licence URL",
            ));
        }
    }
}

fn check_17(card: &Card, findings: &mut Vec<Finding>) {
    if !card.prov.abstract_ok
        && card
            .real
            .as_ref()
            .is_some_and(|real| real.abstract_text.is_some())
    {
        findings.push(finding(
            17,
            card,
            "real.abstract_text",
            "abstract is present on a link-only card",
        ));
    }
}

fn check_18(card: &Card, ctx: &CheckContext, findings: &mut Vec<Finding>) {
    let Some(real) = &card.real else { return };
    let Some(candidate) = ctx.candidates.get(&card.id) else {
        return;
    };
    let stored = real.abstract_text.as_deref();
    let harvested = candidate.abstract_text.as_deref();
    if is_arxiv(card, Some(candidate)) {
        let expected = harvested.map(|text| text.split_whitespace().collect::<Vec<_>>().join(" "));
        if expected.as_deref().is_none_or(str::is_empty) || stored != expected.as_deref() {
            findings.push(finding(
                18,
                card,
                "real.abstract_text",
                "expected the harvested arXiv abstract with normalized whitespace",
            ));
        }
    } else if let Some(text) = stored {
        if Some(text) != harvested {
            findings.push(finding(
                18,
                card,
                "real.abstract_text",
                "does not match the candidate abstract",
            ));
        }
        if has_markup(text) {
            findings.push(finding(18, card, "real.abstract_text", "contains markup"));
        }
    }
}

fn has_markup(text: &str) -> bool {
    let angle_tag = text.match_indices('<').any(|(index, _)| {
        let rest = &text[index + 1..];
        rest.contains('>')
            && rest
                .trim_start_matches('/')
                .starts_with(|ch: char| ch.is_ascii_alphabetic() || matches!(ch, '!' | '?'))
    });
    let tex_command = text.match_indices('\\').any(|(index, _)| {
        text[index + 1..]
            .starts_with(|ch: char| ch.is_ascii_alphabetic() || matches!(ch, '(' | ')' | '[' | ']'))
    });
    let tex_math = text.split_inclusive('$').skip(1).step_by(2).any(|part| {
        part.strip_suffix('$').is_some_and(|body| {
            !body.starts_with(char::is_whitespace) && !body.ends_with(char::is_whitespace)
        })
    });
    angle_tag || tex_command || tex_math
}

fn check_23(card: &Card, ctx: &CheckContext, findings: &mut Vec<Finding>) {
    let Some(game) = &card.game else { return };
    match ctx.candidates.get(&card.id) {
        None => findings.push(finding(23, card, "candidate", "candidate row is missing")),
        Some(row) if !row.fields.contains(&game.field) => findings.push(finding(
            23,
            card,
            "game.field",
            format!("{:?} is outside the candidate fields", game.field),
        )),
        Some(_) => {}
    }

    if let Some(founding) = &game.primer_of {
        if ctx.founding.get(founding) != Some(&game.field) {
            findings.push(finding(
                23,
                card,
                "game.primer_of",
                "must name a Founding card of the same field",
            ));
        }
        for (invalid, field, message) in [
            (game.tier != 1, "game.tier", "a Primer must have tier 1"),
            (
                !game.uses.is_empty(),
                "game.uses",
                "a Primer cannot have uses",
            ),
            (
                game.common_use.is_some(),
                "game.common_use",
                "a Primer cannot have a common use",
            ),
            (
                game.bridge.is_some(),
                "game.bridge",
                "a Primer cannot have a bridge",
            ),
        ] {
            if invalid {
                findings.push(finding(23, card, field, message));
            }
        }
    } else if !game.uses.is_empty() && ctx.band.tier(game.tier).is_none() {
        findings.push(finding(
            23,
            card,
            "game.tier",
            format!("no use band for tier {}", game.tier),
        ));
    }
}

fn real_tag<'a>(ctx: &'a CheckContext, id: &str) -> Option<&'a TagRow> {
    tag(&ctx.tags, id).filter(|row| !row.relic)
}

fn check_24(card: &Card, ctx: &CheckContext, findings: &mut Vec<Finding>) {
    let Some(game) = &card.game else { return };
    if !(1..=2).contains(&game.tags.len()) {
        findings.push(finding(
            24,
            card,
            "game.tags",
            "expected a primary tag and at most one secondary tag",
        ));
    }
    let primary = game.tags.first().and_then(|id| real_tag(ctx, id));
    let secondary = game.tags.get(1).and_then(|id| real_tag(ctx, id));
    if !game.tags.is_empty() && primary.is_none_or(|row| row.field != game.field) {
        findings.push(finding(
            24,
            card,
            "game.tags[0]",
            "expected a real tag of the card's field",
        ));
    }
    if game.tags.len() > 1 && secondary.is_none() {
        findings.push(finding(24, card, "game.tags[1]", "expected a real tag"));
    }
    if let Some((a, b)) = game.join {
        let valid_pair = primary.zip(secondary).is_some_and(|(first, second)| {
            (first.field, second.field) == (a, b) || (first.field, second.field) == (b, a)
        });
        if a == b || !valid_pair {
            findings.push(finding(
                24,
                card,
                "game.tags",
                "expected one real tag from each Join field",
            ));
        }
    }
}

fn playable_game(card: &Card) -> Option<&GameHalf> {
    card.game.as_ref().filter(|game| game.primer_of.is_none())
}

fn check_26(card: &Card, ctx: &CheckContext, findings: &mut Vec<Finding>) {
    let Some(game) = playable_game(card) else {
        return;
    };
    let Some(primary) = game.tags.first().and_then(|id| real_tag(ctx, id)) else {
        return;
    };
    let secondary = game.tags.get(1).and_then(|id| real_tag(ctx, id));
    let areas: Vec<_> = game.uses.iter().map(|row| row.area).collect();
    let distinct = areas
        .iter()
        .enumerate()
        .all(|(index, area)| !areas[..index].contains(area));
    let mut swaps = areas.iter().filter(|area| !primary.areas.contains(area));
    let valid_swap = match (swaps.next(), swaps.next()) {
        (None, None) => true,
        (Some(area), None) => secondary.is_some_and(|row| row.areas.contains(area)),
        _ => false,
    };
    if areas.len() != primary.areas.len() || !distinct || !valid_swap {
        findings.push(finding(
            26,
            card,
            "game.uses",
            "expected three distinct primary areas, with at most one swap from the secondary tag",
        ));
    }

    for (index, row) in game.uses.iter().enumerate() {
        check_use_identity(
            card,
            row,
            &format!("game.uses[{index}]"),
            &format!("{:?}", row.area),
            findings,
        );
    }
    if let Some(common) = &game.common_use {
        check_use_identity(card, common, "game.common_use", "Common", findings);
    } else {
        findings.push(finding(
            26,
            card,
            "game.common_use",
            "common use is missing",
        ));
    }
}

fn check_use_identity(
    card: &Card,
    row: &Use,
    field: &str,
    suffix: &str,
    findings: &mut Vec<Finding>,
) {
    let expected = format!("{}.{suffix}", card.id);
    if row.id != expected {
        findings.push(finding(
            26,
            card,
            &format!("{field}.id"),
            format!("expected {expected:?}"),
        ));
    }
    if row.discovery != card.id {
        findings.push(finding(
            26,
            card,
            &format!("{field}.discovery"),
            "expected the card id",
        ));
    }
}

fn check_27(card: &Card, ctx: &CheckContext, findings: &mut Vec<Finding>) {
    let Some(game) = playable_game(card) else {
        return;
    };
    for (index, row) in game.uses.iter().enumerate() {
        let field = format!("game.uses[{index}]");
        findings.extend(
            band_findings(row, game.tier, &ctx.band)
                .into_iter()
                .map(|message| finding(27, card, &field, message)),
        );
    }

    // The shared shape checker prefixes messages with the row id. Give its copy
    // positional ids so even duplicate or malformed input ids name the right field.
    let mut diagnostic_card = card.clone();
    if let Some(game) = &mut diagnostic_card.game {
        for (index, row) in game.uses.iter_mut().enumerate() {
            row.id = format!("game.uses[{index}]");
        }
        if let Some(common) = &mut game.common_use {
            common.id = "game.common_use".into();
        }
    }
    for message in shape_findings(&diagnostic_card, &ctx.band) {
        let (field, reason) = message.split_once(": ").unwrap_or(("game", &message));
        findings.push(finding(27, card, field, reason));
    }
}

fn check_28(card: &Card, ctx: &CheckContext, findings: &mut Vec<Finding>) {
    let Some(game) = playable_game(card) else {
        return;
    };
    for (index, row) in game.uses.iter().enumerate() {
        let field = format!("game.uses[{index}]");
        findings.extend(
            forbidden_findings(row, &ctx.band)
                .into_iter()
                .map(|message| finding(28, card, &field, message)),
        );
    }
    if let Some(common) = &game.common_use {
        findings.extend(
            forbidden_findings(common, &ctx.band)
                .into_iter()
                .map(|message| finding(28, card, "game.common_use", message)),
        );
    }
}

fn check_30(card: &Card, ctx: &CheckContext, findings: &mut Vec<Finding>) {
    const NAME_MAX_WORDS: u32 = 4; // V3 L2054
    let Some(game) = &card.game else { return };
    if words(&game.name) > NAME_MAX_WORDS {
        findings.push(finding(
            30,
            card,
            "game.name",
            format!("exceeds {NAME_MAX_WORDS} words"),
        ));
    }
    let name = game
        .name
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    if ctx
        .tables
        .fictional_names
        .iter()
        .any(|fictional| fictional.to_lowercase() == name)
    {
        findings.push(finding(30, card, "game.name", "matches a fictional name"));
    }
    if game.primer_of.is_some() {
        return;
    }
    let Some(bridge) = game.bridge.as_deref() else {
        findings.push(finding(30, card, "game.bridge", "bridge is missing"));
        return;
    };
    if sentences(bridge, &ctx.band.text.abbreviations).len() != 1 {
        findings.push(finding(30, card, "game.bridge", "expected one sentence"));
    }
    if bridge
        .split(|ch: char| !ch.is_alphanumeric())
        .any(|word| word.len() == 4 && word.bytes().all(|byte| byte.is_ascii_digit()))
    {
        findings.push(finding(30, card, "game.bridge", "contains a year"));
    }
    let Some(real) = &card.real else { return };
    let bridge = bridge.to_lowercase();
    let surnames = real
        .authors
        .iter()
        .chain(&real.byline)
        .filter_map(|name| name.split_whitespace().next_back());
    for name in surnames {
        let name = name.to_lowercase();
        if bridge.match_indices(&name).any(|(index, _)| {
            !bridge[..index].ends_with(char::is_alphanumeric)
                && !bridge[index + name.len()..].starts_with(char::is_alphanumeric)
        }) {
            findings.push(finding(
                30,
                card,
                "game.bridge",
                format!("contains author name {name:?}"),
            ));
        }
    }
    if !real.venue.is_empty() && bridge.contains(&real.venue.to_lowercase()) {
        findings.push(finding(30, card, "game.bridge", "contains the venue"));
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
    use af_cards::{
        pack::write_card,
        tags::builtin_tags,
        testkit::fixture_cards,
        use_row::{Discount, DiscountTarget, Effect, HoldTarget},
    };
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
        fixture_context(std::slice::from_ref(card))
    }

    fn fixture_context(cards: &[Card]) -> CheckContext {
        let tables_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tables");
        CheckContext {
            tags: builtin_tags(),
            band: af_cards::price::builtin_band(),
            tables: read_tables(&tables_path).unwrap(),
            candidates: cards
                .iter()
                .map(|card| (card.id.clone(), candidate(card)))
                .collect(),
            founding: read_founding(include_str!("../../../data/home/tree_pla.ron")).unwrap(),
        }
    }

    fn candidate(card: &Card) -> Candidate {
        let real = card.real.as_ref().unwrap();
        Candidate {
            id: card.id.clone(),
            source: card.prov.source.clone(),
            title: real.title.clone(),
            authors: real.authors.clone(),
            author_count: real.author_count,
            byline: real.byline.clone(),
            abstract_text: real.abstract_text.clone(),
            paper_licence_url: card.prov.paper_licence_url.clone(),
            fields: vec![Field::PLA],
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
        let authors = vec!["Able".into(), "Baker".into(), "Clark".into(), "Dunn".into()];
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
        real.authors = vec!["Baker".into(), "Able".into()];
        real.author_count = 2;
        let mut ctx = context(&card);
        ctx.candidates.get_mut(&card.id).unwrap().authors = vec!["Able".into(), "Baker".into()];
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
        let mut known = vec!["wind"; 39];
        known[0] = "altitude";
        card.real.as_mut().unwrap().known = format!("{}.", known.join(" "));
        has_check(&check_card(&card, &context(&card)), 13);
    }

    #[test]
    fn check_13_refuses_a_lead_over_lead_max_words() {
        let mut card = fixture_cards()[0].clone();
        let real = card.real.as_mut().unwrap();
        let mut known = vec!["wind"; 30];
        known[0] = "altitude";
        real.known = format!("{}.", known.join(" "));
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

    fn assert_field(findings: &[Finding], check: u8, field: &str) {
        assert!(
            findings
                .iter()
                .any(|f| f.check == check && f.field == field),
            "expected check {check} on {field}: {findings:?}"
        );
    }

    fn use_other_source(card: &mut Card, ctx: &mut CheckContext) {
        card.prov.source = "Fixture Journal".into();
        card.prov.licence = "CC0-1.0".into();
        card.prov.paper_licence_url = None;
        let candidate = ctx.candidates.get_mut(&card.id).unwrap();
        candidate.source = card.prov.source.clone();
        candidate.paper_licence_url = None;
    }

    #[test]
    fn check_16_refuses_abstract_ok_false_under_cc0() {
        let mut card = fixture_cards().remove(0);
        let ctx = context(&card);
        card.prov.abstract_ok = false;
        card.real.as_mut().unwrap().abstract_text = None;
        let findings = check_card(&card, &ctx);
        assert_field(&findings, 16, "prov.abstract_ok");
        assert_field(&findings, 18, "real.abstract_text");
    }

    #[test]
    fn check_16_refuses_an_unknown_licence_string() {
        let mut card = fixture_cards().remove(0);
        let mut ctx = context(&card);
        use_other_source(&mut card, &mut ctx);
        card.prov.licence = "Mystery Public Domain".into();
        assert_field(&check_card(&card, &ctx), 16, "prov.licence");
    }

    #[test]
    fn check_16_refuses_a_paper_licence_different_from_the_harvest() {
        let mut card = fixture_cards().remove(0);
        let mut ctx = context(&card);
        card.prov.paper_licence_url = None;
        let findings = check_card(&card, &ctx);
        has_check(&findings, 16);
        assert_field(&findings, 16, "prov.paper_licence_url");

        ctx.candidates.get_mut(&card.id).unwrap().paper_licence_url = None;
        assert!(check_card(&card, &ctx).is_empty());
    }

    #[test]
    fn arxiv_licence_and_abstract_rules_follow_the_harvested_source() {
        let mut card = fixture_cards().remove(0);
        let ctx = context(&card);
        card.prov.source = "Fixture Journal".into();
        card.prov.licence = "none found (link only)".into();
        card.prov.abstract_ok = false;
        card.real.as_mut().unwrap().abstract_text = None;
        let findings = check_card(&card, &ctx);
        assert_field(&findings, 16, "prov.source");
        assert_field(&findings, 16, "prov.licence");
        assert_field(&findings, 18, "real.abstract_text");
    }

    #[test]
    fn check_18_accepts_literal_arxiv_tex_and_refuses_changed_text() {
        let mut card = fixture_cards().remove(0);
        let mut ctx = context(&card);
        ctx.candidates.get_mut(&card.id).unwrap().abstract_text =
            Some("  $\\alpha$\t grows <b>quickly</b>.\n".into());
        card.real.as_mut().unwrap().abstract_text = Some("$\\alpha$ grows <b>quickly</b>.".into());
        assert!(check_card(&card, &ctx).is_empty());

        card.real.as_mut().unwrap().abstract_text = Some("$\\alpha$ glows <b>quickly</b>.".into());
        assert_field(&check_card(&card, &ctx), 18, "real.abstract_text");
    }

    #[test]
    fn check_18_refuses_markup_from_other_sources() {
        let mut card = fixture_cards().remove(0);
        let mut ctx = context(&card);
        use_other_source(&mut card, &mut ctx);
        for text in ["<em>Wind</em> shifts.", "$\\alpha$ grows.", "$x$ grows."] {
            ctx.candidates.get_mut(&card.id).unwrap().abstract_text = Some(text.into());
            card.real.as_mut().unwrap().abstract_text = Some(text.into());
            let findings = check_card(&card, &ctx);
            has_check(&findings, 18);
            assert_field(&findings, 18, "real.abstract_text");
        }
    }

    #[test]
    fn check_23_refuses_tier_5() {
        let mut card = fixture_cards().remove(0);
        let ctx = context(&card);
        card.game.as_mut().unwrap().tier = 5;
        let findings = check_card(&card, &ctx);
        has_check(&findings, 23);
        assert_field(&findings, 23, "game.tier");
    }

    #[test]
    fn check_23_refuses_a_primer_with_a_use() {
        let cards = fixture_cards();
        let mut card = cards[6].clone();
        let ctx = context(&card);
        card.game.as_mut().unwrap().uses = cards[0].game.as_ref().unwrap().uses.clone();
        let findings = check_card(&card, &ctx);
        has_check(&findings, 23);
        assert_field(&findings, 23, "game.uses");
    }

    #[test]
    fn check_23_refuses_a_primer_of_long_count() {
        let mut card = fixture_cards().remove(6);
        let ctx = context(&card);
        card.game.as_mut().unwrap().primer_of = Some("PLA-2c".into());
        assert_field(&check_card(&card, &ctx), 23, "game.primer_of");
    }

    #[test]
    fn check_23_refuses_a_card_with_no_candidates_row() {
        let card = fixture_cards().remove(0);
        let ctx = fixture_context(&[]);
        assert_field(&check_card(&card, &ctx), 23, "candidate");
    }

    #[test]
    fn check_24_refuses_a_relic_primary_or_second_tag() {
        for index in 0..=1 {
            let mut card = fixture_cards().remove(1);
            let ctx = context(&card);
            card.game.as_mut().unwrap().tags[index] = "the-tide".into();
            let findings = check_card(&card, &ctx);
            has_check(&findings, 24);
            assert_field(&findings, 24, &format!("game.tags[{index}]"));
        }
    }

    #[test]
    fn check_24_requires_one_tag_from_each_join_field() {
        let mut card = fixture_cards().remove(1);
        let mut ctx = context(&card);
        card.game.as_mut().unwrap().join = Some((Field::ENG, Field::PLA));
        assert_field(&check_card(&card, &ctx), 24, "game.tags");

        ctx.tags
            .iter_mut()
            .find(|row| row.id == "climate")
            .unwrap()
            .field = Field::ENG;
        assert!(check_card(&card, &ctx).is_empty());
    }

    #[test]
    fn check_26_accepts_one_swap_from_the_second_tag() {
        let mut card = fixture_cards().remove(3);
        let ctx = context(&card);
        assert!(check_card(&card, &ctx).is_empty());

        card.game.as_mut().unwrap().tags[1] = "the-tide".into();
        assert_field(&check_card(&card, &ctx), 26, "game.uses");
    }

    #[test]
    fn check_26_refuses_wrong_use_ids_and_discoveries() {
        let mut card = fixture_cards().remove(0);
        let ctx = context(&card);
        let game = card.game.as_mut().unwrap();
        game.uses[0].id = "another.Science".into();
        game.uses[0].discovery = "another".into();
        let common = game.common_use.as_mut().unwrap();
        common.id = "another.Common".into();
        common.discovery = "another".into();
        let findings = check_card(&card, &ctx);
        has_check(&findings, 26);
        assert_field(&findings, 26, "game.uses[0].id");
        assert_field(&findings, 26, "game.uses[0].discovery");
        assert_field(&findings, 26, "game.common_use.id");
        assert_field(&findings, 26, "game.common_use.discovery");
    }

    #[test]
    fn check_27_names_the_row_with_a_shape_error_even_when_ids_repeat() {
        let mut card = fixture_cards().remove(0);
        let ctx = context(&card);
        let game = card.game.as_mut().unwrap();
        game.uses[1].sounding = true;
        game.uses[1].id = game.uses[0].id.clone();
        let findings = check_card(&card, &ctx);
        assert_field(&findings, 27, "game.uses[1]");
        assert!(
            !findings
                .iter()
                .any(|f| f.check == 27 && f.field == "game.uses[0]")
        );
    }

    #[test]
    fn check_28_refuses_a_keel_part_and_discounts_on_keel_parts() {
        let mut card = fixture_cards().remove(0);
        let ctx = context(&card);
        let game = card.game.as_mut().unwrap();
        game.uses[1].keel_part = Some(Field::PLA);
        game.uses[1].effects.push(Effect::HoldDiscount {
            target: HoldTarget::KeelParts,
            lp: 5,
        });
        game.common_use
            .as_mut()
            .unwrap()
            .effects
            .push(Effect::AetherDiscount {
                target: DiscountTarget::KeelParts,
                amount: Discount::Percent(10),
                days: None,
            });
        let findings = check_card(&card, &ctx);
        has_check(&findings, 28);
        assert_eq!(findings.len(), 3, "{findings:?}");
        assert_field(&findings, 28, "game.uses[1]");
        assert_field(&findings, 28, "game.common_use");
    }

    #[test]
    fn check_30_refuses_storm_salt_as_a_name() {
        let mut card = fixture_cards().remove(0);
        let ctx = context(&card);
        card.game.as_mut().unwrap().name = "storm SALT".into();
        assert_field(&check_card(&card, &ctx), 30, "game.name");
    }

    #[test]
    fn check_30_refuses_author_year_venue_and_multiple_sentences() {
        let mut card = fixture_cards().remove(0);
        card.real.as_mut().unwrap().byline = Some("Wind Survey Alliance".into());
        let ctx = context(&card);
        for bridge in [
            "The crew followed SAMPLE's guidance.",
            "The crew followed the Alliance guidelines.",
            "The survey began in (2024).",
            "The crew read the fixture JOURNAL article.",
            "The crew took shelter. The wind grew stronger.",
        ] {
            card.game.as_mut().unwrap().bridge = Some(bridge.into());
            let findings = check_card(&card, &ctx);
            has_check(&findings, 30);
            assert_field(&findings, 30, "game.bridge");
        }
        card.game.as_mut().unwrap().bridge = Some("The crew sampled G2024 wind readings.".into());
        assert!(check_card(&card, &ctx).is_empty());
    }

    #[test]
    fn every_slice_check_refuses_one_fixture_card() {
        let cards = fixture_cards();
        for check in SLICE_CHECKS {
            let (findings, field) = refused_example(check, &cards);
            assert!(
                findings.iter().all(|finding| finding.check == check),
                "check {check} produced cross-check findings: {findings:?}"
            );
            assert_field(&findings, check, field);
        }
    }

    fn refused_example(check: u8, cards: &[Card]) -> (Vec<Finding>, &'static str) {
        let mut card = cards[0].clone();
        if check == 1 {
            let text = write_card(&card).replacen("rev: 1,", "rev: 1, colour: 3,", 1);
            return (parse_card(FILE_NAME, &text).unwrap_err(), "colour");
        }
        // Keep the harvested candidate rows tied to the unchanged fixture card.
        // Each refusal below should introduce only its intended check finding.
        let mut ctx = context(&card);
        let real = card.real.as_mut().unwrap();
        let game = card.game.as_mut().unwrap();
        let field = match check {
            4 => {
                card.game = None;
                "game"
            }
            5 => {
                real.title = "A different title".into();
                "real.title"
            }
            6 => {
                real.authors
                    .extend(["Able".into(), "Baker".into(), "Clark".into()]);
                "real.authors"
            }
            12 => {
                let other_words = words(&real.known) + words(&real.found);
                let count = (ctx.band.text.max_words + 1 - other_words) as usize;
                real.matters = format!("{}.", vec!["wind"; count].join(" "));
                "real"
            }
            13 => {
                real.found = format!("{}. The wind strengthened.", ["wind"; 23].join(" "));
                "real.found"
            }
            14 => {
                real.found = "The observers measured a core. The wind strengthened.".into();
                "text"
            }
            16 => {
                real.abstract_text = None;
                use_other_source(&mut card, &mut ctx);
                card.prov.abstract_ok = false;
                "prov.abstract_ok"
            }
            17 => {
                use_other_source(&mut card, &mut ctx);
                card.prov.licence = "none found (link only)".into();
                card.prov.abstract_ok = false;
                "real.abstract_text"
            }
            18 => {
                real.abstract_text.as_mut().unwrap().push('!');
                "real.abstract_text"
            }
            23 => {
                ctx.candidates.get_mut(&card.id).unwrap().fields.clear();
                "game.field"
            }
            24 => {
                game.tags[0] = "reckoning".into();
                "game.tags[0]"
            }
            26 => {
                let mut horizon = cards[3].game.as_ref().unwrap().uses[2].clone();
                horizon.id = format!("{}.Horizon", card.id);
                horizon.discovery = card.id.clone();
                game.uses[2] = horizon;
                "game.uses"
            }
            27 => {
                game.uses[1].effects.push(Effect::Headroom(40));
                "game.uses[1]"
            }
            28 => {
                game.uses[1].effects.push(Effect::CityLift(1));
                "game.uses[1]"
            }
            30 => {
                game.name = "Forecasts Along The Windy Coast".into();
                "game.name"
            }
            _ => unreachable!("missing refusal example for check {check}"),
        };
        (check_card(&card, &ctx), field)
    }
}
