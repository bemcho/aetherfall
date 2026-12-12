use std::{collections::BTreeMap, iter::Peekable, path::Path, str::Chars};

use af_cards::use_row::Field;
use serde::Deserialize;

use crate::{read_text, sorted_entries};

#[expect(dead_code, reason = "M15 Tasks 5 to 7 consume the workshop tables")]
pub struct Tables {
    pub relic_nouns: Vec<String>,
    pub fictional_names: Vec<String>,
    pub licences: Licences,
    pub credits_intro: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[expect(dead_code, reason = "M15 Tasks 6 and 7 consume the licence table")]
pub struct Licences {
    pub shown: Vec<String>,
    pub link_only_suffix: String,
    pub source_urls: BTreeMap<String, String>,
}

#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "M15 Tasks 5 and 6 compare candidate facts with cards"
    )
)]
pub struct Candidate {
    pub id: String,
    pub source: String,
    pub title: String,
    pub authors: Vec<String>,
    pub author_count: u32,
    pub byline: Option<String>,
    pub abstract_text: Option<String>,
    pub paper_licence_url: Option<String>,
    pub fields: Vec<Field>,
}

pub fn read_tables(dir: &Path) -> Result<Tables, String> {
    let names = |name: &str| {
        read_text(&dir.join(name)).map(|text| text.lines().map(String::from).collect::<Vec<_>>())
    };
    let licences_path = dir.join("licences.ron");
    let licences = ron::from_str(&read_text(&licences_path)?)
        .map_err(|error| format!("{}: {error}", licences_path.display()))?;
    Ok(Tables {
        relic_nouns: names("relic_nouns.txt")?,
        fictional_names: names("fictional_names.txt")?,
        licences,
        credits_intro: read_text(&dir.join("credits_intro.md"))?,
    })
}

pub fn read_candidates(path: &Path) -> Result<BTreeMap<String, Candidate>, String> {
    let files = if path.is_dir() {
        sorted_entries(path)?
            .into_iter()
            .filter(|file| file.extension().is_some_and(|ext| ext == "tsv") && !file.is_dir())
            .collect()
    } else {
        vec![path.to_path_buf()]
    };
    let mut candidates = BTreeMap::new();
    for file in files {
        read_candidate_tsv(&read_text(&file)?, &mut candidates)
            .map_err(|error| format!("{}: {error}", file.display()))?;
    }
    Ok(candidates)
}

fn read_candidate_tsv(
    text: &str,
    candidates: &mut BTreeMap<String, Candidate>,
) -> Result<(), String> {
    let mut input = text.chars().peekable();
    let headers = tsv_record(&mut input).map_err(|error| format!("header: {error}"))?;
    let mut columns = BTreeMap::new();
    for (index, header) in headers.iter().enumerate() {
        if columns.insert(header.as_str(), index).is_some() {
            return Err(format!("duplicate column {header:?}"));
        }
    }
    for name in [
        "id",
        "source",
        "title",
        "authors",
        "author_count",
        "byline",
        "abstract",
        "licence",
        "fields",
    ] {
        if !columns.contains_key(name) {
            return Err(format!("missing column {name:?}"));
        }
    }

    let mut index = 1;
    while input.peek().is_some() {
        index += 1;
        let row = tsv_record(&mut input).map_err(|error| format!("record {index}: {error}"))?;
        if row.is_empty() {
            continue;
        }
        if row.len() != headers.len() {
            return Err(format!(
                "record {index}: expected {} columns, found {}",
                headers.len(),
                row.len()
            ));
        }
        let value = |name: &str| row[columns[name]].as_str();
        let id = value("id");
        if id.is_empty() {
            return Err(format!("record {index}: empty candidate id"));
        }
        let author_count = value("author_count")
            .parse()
            .map_err(|_| format!("record {index} ({id}): invalid author_count"))?;
        let fields = value("fields")
            .split(|c: char| c == ',' || c.is_ascii_whitespace())
            .filter(|part| !part.is_empty())
            .map(|part| {
                ron::from_str(part)
                    .map_err(|_| format!("record {index} ({id}): invalid field {part:?}"))
            })
            .collect::<Result<_, _>>()?;
        let authors = value("authors");
        let optional = |name| {
            let text = value(name);
            (!text.is_empty()).then(|| text.to_owned())
        };
        let candidate = Candidate {
            id: id.into(),
            source: value("source").into(),
            title: value("title").into(),
            authors: if authors.is_empty() {
                Vec::new()
            } else {
                authors.split("; ").map(String::from).collect()
            },
            author_count,
            byline: optional("byline"),
            abstract_text: optional("abstract"),
            paper_licence_url: optional("licence"),
            fields,
        };
        if candidates.insert(candidate.id.clone(), candidate).is_some() {
            return Err(format!("record {index}: duplicate candidate id {id:?}"));
        }
    }
    Ok(())
}

// The workshop uses Python's CSV quoting with a tab delimiter. A quoted field
// can span physical lines, and a pair of quotes inside it represents one quote.
fn tsv_record(input: &mut Peekable<Chars<'_>>) -> Result<Vec<String>, &'static str> {
    let mut row = Vec::new();
    if matches!(input.peek(), None | Some('\r' | '\n')) {
        if input.next() == Some('\r') {
            input.next_if_eq(&'\n');
        }
        return Ok(row);
    }
    loop {
        let mut field = String::new();
        if input.next_if_eq(&'"').is_some() {
            loop {
                match input.next() {
                    Some('"') if input.next_if_eq(&'"').is_none() => break,
                    Some(ch) => field.push(ch),
                    None => return Err("unterminated quoted field"),
                }
            }
        } else {
            while let Some(ch) = input.next_if(|&ch| !matches!(ch, '\t' | '\n' | '\r')) {
                field.push(ch);
            }
        }
        row.push(field);
        match input.next() {
            Some('\t') => {}
            None | Some('\n') => return Ok(row),
            Some('\r') => {
                input.next_if_eq(&'\n');
                return Ok(row);
            }
            Some(_) => return Err("expected tab or record end after quoted field"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_dir() -> &'static Path {
        Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures"))
    }

    #[test]
    fn the_tables_hold_84_fictional_names_and_9_relic_nouns() {
        let tables = read_tables(&fixture_dir().join("tables")).unwrap();
        assert_eq!(
            (tables.fictional_names.len(), tables.relic_nouns.len()),
            (84, 9)
        );
        assert!(
            tables
                .fictional_names
                .iter()
                .any(|name| name == "Storm Salt")
        );
        assert!(
            tables
                .fictional_names
                .iter()
                .any(|name| name == "Long Count")
        );
        assert!(
            tables
                .licences
                .shown
                .iter()
                .any(|licence| licence == "CC0-1.0 (metadata)")
        );
    }

    #[test]
    fn a_candidates_row_is_read_by_header_name_and_unquotes_workshop_fields() {
        let candidates = read_candidates(&fixture_dir().join("quoted_candidate.tsv")).unwrap();
        let row = &candidates["arxiv:1"];
        assert_eq!(row.source, "arXiv");
        assert_eq!(row.title, "A title about the \"Great Red Spot\"");
        assert_eq!(row.authors, ["A One", "B Two"]);
        assert_eq!(row.author_count, 2);
        assert_eq!(row.fields, [Field::PLA]);
        assert_eq!(row.byline, None);
        assert_eq!(
            row.abstract_text.as_deref(),
            Some("An abstract with a\ttab and a\nline break.")
        );
        assert_eq!(
            row.paper_licence_url.as_deref(),
            Some("https://creativecommons.org/licenses/by/4.0/")
        );
    }

    #[test]
    fn a_malformed_quoted_field_is_a_read_error() {
        let mut input = "\"quoted\"extra\tfield".chars().peekable();
        assert_eq!(
            tsv_record(&mut input),
            Err("expected tab or record end after quoted field")
        );
        let mut input = "\"unterminated".chars().peekable();
        assert_eq!(tsv_record(&mut input), Err("unterminated quoted field"));
    }
}
