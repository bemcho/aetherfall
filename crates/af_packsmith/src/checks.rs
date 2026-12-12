use std::{
    collections::BTreeMap,
    fmt,
    path::{Path, PathBuf},
};

use af_cards::{
    card::Card,
    price::{Band, parse_band},
    tags::{TagRow, parse_tags},
    tree::{DiscoveryKind, parse_tree},
    use_row::Field,
};
use ron::error::Error;

use crate::{
    read_text, sorted_entries,
    tables::{Candidate, Tables, read_candidates, read_tables},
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

pub fn check_card(_card: &Card, _ctx: &CheckContext) -> Vec<Finding> {
    // M15 Tasks 5 and 6 add checks here in SLICE_CHECKS order.
    Vec::new()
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

    const FILE_NAME: &str = "arxiv_fixture.01.ron";

    fn good_text() -> String {
        write_card(&fixture_cards()[0])
    }

    fn only_check_1(result: Result<Card, Vec<Finding>>, field: &str) {
        let findings = result.unwrap_err();
        assert_eq!(findings.len(), 1, "{findings:?}");
        assert_eq!((findings[0].check, findings[0].field.as_str()), (1, field));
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
}
