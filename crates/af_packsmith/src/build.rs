use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Component, Path, PathBuf},
};

use af_cards::{
    card::Card,
    pack::{PACK_FORMAT, Pack, SourceUse, content_hash, load_pack, write_cards},
    text::sentences,
};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::checks::{CheckContext, check_card, parse_card, read_cards};
use crate::tables::Tables;

const INDEPENDENT: [u64; 18] = [
    1, 2, 3, 4, 7, 8, 9, 10, 11, 12, 13, 17, 18, 19, 20, 21, 22, 23,
];
const FINAL: [u64; 25] = [
    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25,
];

pub struct BuildReport {
    pub cards: u32,
    pub content_hash: String,
}

pub fn build(
    cards_src: &Path,
    out: &Path,
    version: (u16, u16, u16),
    title: &str,
    date: &str,
    ctx: &CheckContext,
) -> Result<BuildReport, Vec<String>> {
    let mut errors = Vec::new();
    if title.trim().is_empty() {
        errors.push("--title must not be empty".into());
    }
    if !valid_date(date) {
        errors.push("--date must be YYYY-MM-DD".into());
    }
    let id = out
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    if id.is_empty() {
        errors.push("--out must have a UTF-8 final path component".into());
    }
    match paths_overlap(cards_src, out) {
        Ok(true) => errors.push("--out must not overlap the --cards-src tree".into()),
        Ok(false) => {}
        Err(error) => errors.push(error),
    }
    if !errors.is_empty() {
        return Err(errors);
    }

    let cards = match read_cards(cards_src) {
        Ok(cards) => cards,
        Err(error) => return Err(vec![error]),
    };
    if cards.is_empty() {
        errors.push(format!("{}: no card files found", cards_src.display()));
    }
    let mut parsed = Vec::with_capacity(cards.len());
    for (path, text) in &cards {
        let filename = match path.file_name().and_then(|name| name.to_str()) {
            Some(filename) => filename,
            None => {
                errors.push(format!(
                    "{}: expected a UTF-8 card file name",
                    path.display()
                ));
                continue;
            }
        };
        let card = match parse_card(filename, text) {
            Ok(card) => card,
            Err(findings) => {
                errors.extend(findings.into_iter().map(|finding| finding.to_string()));
                continue;
            }
        };
        let check_findings = check_card(&card, ctx);
        errors.extend(
            check_findings
                .into_iter()
                .map(|finding| finding.to_string()),
        );
        let notes_path = path.with_extension("notes.md");
        match fs::read_to_string(&notes_path) {
            Ok(notes) if notes.lines().next() == Some("state: approved") => {}
            Ok(_) => errors.push(format!(
                "{}: first line must be `state: approved`",
                notes_path.display()
            )),
            Err(error) => errors.push(format!("{}: {error}", notes_path.display())),
        }
        let card_bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) => {
                errors.push(format!("{}: {error}", path.display()));
                continue;
            }
        };
        if card_bytes != text.as_bytes() {
            errors.push(format!("{}: card must be UTF-8 LF text", path.display()));
            continue;
        }
        match validate_approval(path, &card_bytes, &card, &ctx.band.text.abbreviations) {
            Ok(()) => parsed.push(card),
            Err(error) => errors.push(format!("{}: {error}", path.display())),
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }

    let (sources, credits) = source_credits(&parsed, &ctx.tables).map_err(|error| vec![error])?;

    let cards_ron = write_cards(&parsed);
    let hash = content_hash(cards_ron.as_bytes());
    let pack = Pack {
        id: id.into(),
        title: title.into(),
        version,
        format: PACK_FORMAT,
        card_count: parsed.len() as u32,
        content_hash: hash.clone(),
        build_date: date.into(),
        sources,
    };
    let pack_ron = ron::ser::to_string_pretty(
        &pack,
        ron::ser::PrettyConfig::new()
            .depth_limit(8)
            .indentor("    ")
            .new_line("\n")
            .separate_tuple_members(false)
            .enumerate_arrays(false)
            .struct_names(true),
    )
    .map_err(|error| vec![format!("could not serialize pack.ron: {error}")])?
        + "\n";

    if let Err(error) = load_pack(&pack_ron, cards_ron.as_bytes(), &[], false) {
        return Err(vec![format!("pack failed loader validation: {error:?}")]);
    }
    replace_pack(out, &pack_ron, &cards_ron, &credits).map_err(|error| vec![error])?;
    Ok(BuildReport {
        cards: parsed.len() as u32,
        content_hash: hash,
    })
}

fn source_credits(cards: &[Card], tables: &Tables) -> Result<(Vec<SourceUse>, String), String> {
    let mut source_cards: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for card in cards {
        let source = card.prov.source.as_str();
        // The exact name breaks lowercase ties and keeps case variants in separate groups.
        source_cards
            .entry((source.to_lowercase(), source))
            .or_default()
            .push(card);
    }
    let mut sources = Vec::with_capacity(source_cards.len());
    let mut credits = tables.credits_intro.clone();
    if !credits.ends_with('\n') {
        credits.push('\n');
    }
    for ((_, source), mut source_rows) in source_cards {
        let licences: BTreeSet<_> = source_rows
            .iter()
            .map(|card| card.prov.licence.as_str())
            .collect();
        if licences.len() != 1 {
            return Err(format!("source {source:?} uses more than one licence"));
        }
        let Some(url) = tables.licences.source_urls.get(source) else {
            return Err(format!("source {source:?} has no URL in licences.ron"));
        };
        source_rows.sort_by(|left, right| {
            credit_name(left)
                .cmp(credit_name(right))
                .then_with(|| left.id.cmp(&right.id))
        });
        sources.push(SourceUse {
            name: source.into(),
            cards: source_rows.len() as u32,
            licence: licences.into_iter().next().unwrap_or_default().into(),
            url: url.clone(),
        });
        credits.push_str(&format!("\n## {source}\n"));
        for card in source_rows {
            credits.push_str(&card.prov.attribution);
            credits.push('\n');
        }
    }
    Ok((sources, credits))
}

fn credit_name(card: &Card) -> &str {
    card.real
        .as_ref()
        .and_then(|real| real.authors.first())
        .map(String::as_str)
        .or_else(|| card.real.as_ref().and_then(|real| real.byline.as_deref()))
        .unwrap_or("")
}

fn validate_approval(
    path: &Path,
    bytes: &[u8],
    card: &af_cards::card::Card,
    abbreviations: &[String],
) -> Result<(), String> {
    let card_digest = card_digest(bytes)?;
    let signature_values = signature_values(bytes)?;
    if signature_values.0 != card.prov.reviewed_by || signature_values.1 != card.prov.reviewed_on {
        return Err("signature-line values do not match parsed provenance".into());
    }
    let signed_digest = signed_card_digest(bytes);
    let sidecar = path.with_extension("approval.json");
    let raw = fs::read(&sidecar).map_err(|error| format!("{}: {error}", sidecar.display()))?;
    let value: Value =
        serde_json::from_slice(&raw).map_err(|error| format!("{}: {error}", sidecar.display()))?;
    exact_keys(
        &value,
        &[
            "card_id",
            "rev",
            "card_digest",
            "signed_card_digest",
            "bundle_digest",
            "draft_model",
            "check_result",
            "retraction",
            "mechanical_pass",
            "checklist_findings",
        ],
    )?;
    expect_str(&value, "card_id", &card.id)?;
    expect_u64(&value, "rev", u64::from(card.rev))?;
    expect_str(&value, "card_digest", &card_digest)?;
    expect_str(&value, "signed_card_digest", &signed_digest)?;
    let bundle_digest = required_digest(&value, "bundle_digest")?;
    let draft_model = required_str(&value, "draft_model")?;
    if draft_model != card.prov.drafted_by || draft_model.trim().is_empty() {
        return Err("draft_model does not match drafted_by provenance".into());
    }
    if card.prov.reviewed_by.trim().is_empty() || !valid_date(&card.prov.reviewed_on) {
        return Err("reviewed_by and a valid reviewed_on date are required".into());
    }
    if !valid_date(&card.prov.retraction_checked_on) {
        return Err("retraction_checked_on must be a date".into());
    }
    if value.get("mechanical_pass").and_then(Value::as_bool) != Some(true) {
        return Err("mechanical_pass must be true".into());
    }

    let check = value.get("check_result").ok_or("missing check_result")?;
    exact_keys(
        check,
        &[
            "card_id",
            "rev",
            "attempt",
            "card_digest",
            "bundle_digest",
            "model",
            "date",
            "passed",
            "sentence_findings",
            "checklist_findings",
            "cost_usd",
            "error",
        ],
    )?;
    expect_str(check, "card_id", &card.id)?;
    expect_u64(check, "rev", u64::from(card.rev))?;
    if !matches!(check.get("attempt").and_then(Value::as_u64), Some(1 | 2)) {
        return Err("check_result.attempt must be 1 or 2".into());
    }
    expect_str(check, "card_digest", &card_digest)?;
    expect_str(check, "bundle_digest", &bundle_digest)?;
    expect_str(check, "model", &card.prov.reviewed_by)?;
    expect_str(check, "date", &card.prov.reviewed_on)?;
    if !check
        .get("cost_usd")
        .is_some_and(|cost| cost.is_null() || cost.as_str().is_some())
    {
        return Err("check_result.cost_usd must be a decimal string or null".into());
    }
    if check.get("passed").and_then(Value::as_bool) != Some(true) || !check["error"].is_null() {
        return Err("check_result must be passing with no error".into());
    }
    validate_independent_findings(
        check
            .get("checklist_findings")
            .ok_or("missing independent checklist_findings")?,
        card,
    )?;
    validate_sentences(
        check
            .get("sentence_findings")
            .ok_or("missing sentence_findings")?,
        card,
        abbreviations,
    )?;

    let retraction = value.get("retraction").ok_or("missing retraction")?;
    exact_keys(
        retraction,
        &["clean", "date", "notices", "evidence", "error"],
    )?;
    if retraction.get("clean").and_then(Value::as_bool) != Some(true)
        || retraction.get("date").and_then(Value::as_str)
            != Some(card.prov.retraction_checked_on.as_str())
        || retraction
            .get("error")
            .is_some_and(|error| !error.is_null())
        || retraction
            .get("notices")
            .and_then(Value::as_array)
            .is_none_or(|rows| !rows.is_empty())
        || retraction
            .get("evidence")
            .and_then(Value::as_array)
            .is_none_or(|rows| {
                rows.is_empty()
                    || rows
                        .iter()
                        .any(|row| row.as_str().is_none_or(str::is_empty))
            })
    {
        return Err("retraction result must be clean, dated, supported by evidence and have no notices or error".into());
    }
    validate_final_findings(
        value
            .get("checklist_findings")
            .ok_or("missing final checklist_findings")?,
        card,
    )?;
    Ok(())
}

fn validate_independent_findings(value: &Value, card: &af_cards::card::Card) -> Result<(), String> {
    let rows = value
        .as_array()
        .ok_or("checklist_findings must be an array")?;
    let primer = card
        .game
        .as_ref()
        .is_some_and(|game| game.primer_of.is_some());
    validate_findings(
        rows,
        &INDEPENDENT,
        if primer { &[19, 20, 23][..] } else { &[] },
        "independent",
    )
}

fn validate_final_findings(value: &Value, card: &af_cards::card::Card) -> Result<(), String> {
    let rows = value
        .as_array()
        .ok_or("checklist_findings must be an array")?;
    let primer = card
        .game
        .as_ref()
        .is_some_and(|game| game.primer_of.is_some());
    validate_findings(
        rows,
        &FINAL,
        if primer { &[15, 19, 20, 23][..] } else { &[] },
        "final",
    )
}

fn validate_findings(
    rows: &[Value],
    required: &[u64],
    not_applicable: &[u64],
    label: &str,
) -> Result<(), String> {
    if rows.len() != required.len() {
        return Err(format!(
            "{label} checklist must contain exactly {} findings",
            required.len()
        ));
    }
    let mut found = BTreeMap::new();
    for row in rows {
        exact_keys(row, &["number", "status", "reason"])?;
        let number = row
            .get("number")
            .and_then(Value::as_u64)
            .ok_or_else(|| format!("{label} finding number must be an integer"))?;
        if found.insert(number, row).is_some() {
            return Err(format!("{label} checklist repeats finding {number}"));
        }
        if required.binary_search(&number).is_err() {
            return Err(format!("{label} checklist has unexpected finding {number}"));
        }
        if required_str(row, "reason")?.trim().is_empty() {
            return Err(format!("{label} finding {number} requires a reason"));
        }
        let expected = if not_applicable.contains(&number) {
            "not-applicable"
        } else {
            "pass"
        };
        if required_str(row, "status")? != expected {
            return Err(format!("{label} finding {number} must be {expected}"));
        }
    }
    Ok(())
}

fn validate_sentences(
    value: &Value,
    card: &af_cards::card::Card,
    abbreviations: &[String],
) -> Result<(), String> {
    let rows = value
        .as_array()
        .ok_or("sentence_findings must be an array")?;
    let real = card.real.as_ref().ok_or("Real card requires a real half")?;
    let mut expected = BTreeSet::new();
    for (field, text) in [
        ("known", &real.known),
        ("found", &real.found),
        ("matters", &real.matters),
    ] {
        for (index, _) in sentences(text, abbreviations).iter().enumerate() {
            expected.insert((field, (index + 1) as u64));
        }
    }
    if rows.len() != expected.len() {
        return Err(
            "sentence_findings must cover each known/found/matters sentence exactly once".into(),
        );
    }
    let mut found = BTreeSet::new();
    for row in rows {
        exact_keys(
            row,
            &[
                "field",
                "sentence_index",
                "source_location",
                "status",
                "reason",
                "limit_preserved",
            ],
        )?;
        let field = required_str(row, "field")?;
        let index = row
            .get("sentence_index")
            .and_then(Value::as_u64)
            .ok_or("sentence_index must be an integer")?;
        if !expected.contains(&(field, index)) || !found.insert((field, index)) {
            return Err("sentence finding has an unknown or duplicate field/index".into());
        }
        if required_str(row, "source_location")?.trim().is_empty()
            || required_str(row, "reason")?.trim().is_empty()
        {
            return Err("sentence findings require source_location and reason".into());
        }
        if !matches!(required_str(row, "status")?, "supported" | "partly") {
            return Err("every sentence finding must be supported or partly supported".into());
        }
        if row.get("limit_preserved").and_then(Value::as_bool) != Some(true) {
            return Err("every sentence finding must preserve claim limits".into());
        }
    }
    Ok(())
}

pub fn card_digest(bytes: &[u8]) -> Result<String, String> {
    let (digest, _) = digest_with_signatures(bytes)?;
    Ok(digest)
}

pub fn signed_card_digest(bytes: &[u8]) -> String {
    digest(bytes)
}

fn signature_values(bytes: &[u8]) -> Result<(String, String), String> {
    digest_with_signatures(bytes).map(|(_, values)| values)
}

fn digest_with_signatures(bytes: &[u8]) -> Result<(String, (String, String)), String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "card must be UTF-8")?;
    if text.contains('\r') {
        return Err("card must use LF line endings".into());
    }
    let mut ranges = BTreeMap::new();
    let mut values = BTreeMap::new();
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        for name in ["reviewed_by", "reviewed_on"] {
            if line.trim_start_matches([' ', '\t']).starts_with(name) {
                let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
                let rest = &line[indent..];
                let Some(after_key) = rest.strip_prefix(name) else {
                    continue;
                };
                if after_key
                    .chars()
                    .next()
                    .is_some_and(|ch| ch.is_ascii_alphanumeric() || ch == '_')
                {
                    continue;
                }
                let prefix = format!("{name}: \"");
                let parsed = rest
                    .strip_prefix(&prefix)
                    .and_then(|tail| tail.strip_suffix(",\n"));
                let value = match parsed {
                    Some(value) if value.ends_with('"') => &value[..value.len() - 1],
                    _ => return Err(format!("malformed {name} signature line")),
                };
                if !value
                    .bytes()
                    .all(|byte| (0x20..=0x7e).contains(&byte) && !matches!(byte, b'"' | b'\\'))
                {
                    return Err(format!("malformed {name} signature value"));
                }
                let start = offset + indent + prefix.len();
                let end = start + value.len();
                if ranges.insert(name, (start, end)).is_some() {
                    return Err(format!("duplicate {name} signature line"));
                }
                values.insert(name, value.to_owned());
            }
        }
        offset += line.len();
    }
    if ranges.len() != 2 {
        return Err("card requires one reviewed_by and one reviewed_on signature line".into());
    }
    let mut unsigned = bytes.to_vec();
    let mut content_ranges: Vec<_> = ranges.values().copied().collect();
    content_ranges.sort_unstable_by_key(|range| std::cmp::Reverse(range.0));
    for (start, end) in content_ranges {
        unsigned.drain(start..end);
    }
    let reviewed_by = values.remove("reviewed_by").ok_or("missing reviewed_by")?;
    let reviewed_on = values.remove("reviewed_on").ok_or("missing reviewed_on")?;
    Ok((digest(&unsigned), (reviewed_by, reviewed_on)))
}

fn digest(bytes: &[u8]) -> String {
    format!("sha256:{:x}", Sha256::digest(bytes))
}

fn required_digest(value: &Value, key: &str) -> Result<String, String> {
    let text = required_str(value, key)?;
    if text.len() != 71
        || !text.starts_with("sha256:")
        || !text[7..]
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return Err(format!("{key} must be a lowercase sha256 digest"));
    }
    Ok(text.to_owned())
}

fn exact_keys(value: &Value, expected: &[&str]) -> Result<(), String> {
    let object = value.as_object().ok_or("expected JSON object")?;
    let actual: BTreeSet<_> = object.keys().map(String::as_str).collect();
    let expected: BTreeSet<_> = expected.iter().copied().collect();
    if actual != expected {
        return Err("JSON object has missing or unexpected keys".into());
    }
    Ok(())
}

fn required_str<'a>(value: &'a Value, key: &str) -> Result<&'a str, String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{key} must be a string"))
}

fn expect_str(value: &Value, key: &str, expected: &str) -> Result<(), String> {
    if required_str(value, key)? != expected {
        return Err(format!("{key} does not match card evidence"));
    }
    Ok(())
}

fn expect_u64(value: &Value, key: &str, expected: u64) -> Result<(), String> {
    if value.get(key).and_then(Value::as_u64) != Some(expected) {
        return Err(format!("{key} does not match card evidence"));
    }
    Ok(())
}

fn valid_date(value: &str) -> bool {
    if value.len() != 10
        || !value.is_ascii()
        || value.as_bytes()[4] != b'-'
        || value.as_bytes()[7] != b'-'
    {
        return false;
    }
    let Ok(year) = value[..4].parse::<u32>() else {
        return false;
    };
    let Ok(month) = value[5..7].parse::<u32>() else {
        return false;
    };
    let Ok(day) = value[8..].parse::<u32>() else {
        return false;
    };
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year % 400 == 0 || (year % 4 == 0 && year % 100 != 0) => 29,
        2 => 28,
        _ => 0,
    };
    (1..=days).contains(&day)
}

fn replace_pack(out: &Path, pack: &str, cards: &str, credits: &str) -> Result<(), String> {
    let tmp = suffixed_path(out, ".tmp");
    let old = suffixed_path(out, ".old");
    if tmp.exists() {
        fs::remove_dir_all(&tmp).map_err(|error| format!("{}: {error}", tmp.display()))?;
    }
    fs::create_dir_all(&tmp).map_err(|error| format!("{}: {error}", tmp.display()))?;
    let write = || -> Result<(), String> {
        fs::write(tmp.join("pack.ron"), pack).map_err(|error| error.to_string())?;
        fs::write(tmp.join("cards.ron"), cards).map_err(|error| error.to_string())?;
        fs::write(tmp.join("CREDITS.md"), credits).map_err(|error| error.to_string())?;
        Ok(())
    };
    if let Err(error) = write() {
        let _ = fs::remove_dir_all(&tmp);
        return Err(error);
    }
    if old.exists() {
        fs::remove_dir_all(&old).map_err(|error| format!("{}: {error}", old.display()))?;
    }
    if out.exists() {
        fs::rename(out, &old).map_err(|error| format!("{}: {error}", out.display()))?;
    }
    if let Err(error) = fs::rename(&tmp, out) {
        if old.exists() {
            let _ = fs::rename(&old, out);
        }
        let _ = fs::remove_dir_all(&tmp);
        return Err(format!("{}: {error}", out.display()));
    }
    if old.exists() {
        cleanup_backup(out, &old, |path| fs::remove_dir_all(path))?;
    }
    Ok(())
}

fn cleanup_backup(
    out: &Path,
    old: &Path,
    remove_dir: impl FnOnce(&Path) -> std::io::Result<()>,
) -> Result<(), String> {
    remove_dir(old).map_err(|error| {
        format!(
            "pack at {} was replaced, but backup {} could not be removed: {error}",
            out.display(),
            old.display()
        )
    })
}

fn paths_overlap(cards_src: &Path, out: &Path) -> Result<bool, String> {
    let cards_src = resolve_path(cards_src)?;
    [
        out.to_owned(),
        suffixed_path(out, ".tmp"),
        suffixed_path(out, ".old"),
    ]
    .into_iter()
    .map(|path| resolve_path(&path))
    .collect::<Result<Vec<_>, _>>()
    .map(|paths| {
        paths
            .iter()
            .any(|path| cards_src.starts_with(path) || path.starts_with(&cards_src))
    })
}

fn resolve_path(path: &Path) -> Result<PathBuf, String> {
    let absolute = if path.is_absolute() {
        path.to_owned()
    } else {
        std::env::current_dir()
            .map_err(|error| format!("could not resolve {}: {error}", path.display()))?
            .join(path)
    };
    let mut normalized = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }

    let mut ancestor = normalized.as_path();
    let mut missing = Vec::new();
    while !ancestor.exists() {
        let Some(name) = ancestor.file_name() else {
            return Err(format!("could not resolve {}", path.display()));
        };
        missing.push(name.to_owned());
        ancestor = ancestor
            .parent()
            .ok_or_else(|| format!("could not resolve {}", path.display()))?;
    }
    let mut resolved = fs::canonicalize(ancestor)
        .map_err(|error| format!("could not resolve {}: {error}", path.display()))?;
    for component in missing.iter().rev() {
        resolved.push(component);
    }
    Ok(resolved)
}

fn suffixed_path(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

#[cfg(test)]
mod tests {
    use super::{cleanup_backup, paths_overlap, source_credits};
    use crate::tables::{Tables, read_tables};
    use af_cards::testkit::fixture_cards;
    use std::{fs, path::Path};

    fn fixture_tables() -> Tables {
        read_tables(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tables")).unwrap()
    }

    fn credit_headings(credits: &str) -> Vec<&str> {
        credits
            .lines()
            .filter_map(|line| line.strip_prefix("## "))
            .collect()
    }

    #[test]
    fn source_entries_and_credit_headings_share_case_insensitive_order() {
        let mut cards = fixture_cards();
        let tables = fixture_tables();

        let (sources, credits) = source_credits(&cards, &tables).unwrap();
        let counts: Vec<_> = sources
            .iter()
            .map(|source| (source.name.as_str(), source.cards))
            .collect();
        assert_eq!(counts, [("arXiv", 6), ("Wikidata", 5)]);
        assert_eq!(credit_headings(&credits), ["arXiv", "Wikidata"]);

        cards.reverse();
        assert_eq!(source_credits(&cards, &tables).unwrap(), (sources, credits));
    }

    #[test]
    fn lowercase_ties_keep_distinct_source_names_and_exact_urls() {
        let mut cards = fixture_cards();
        cards.truncate(2);
        cards[1].prov.source = "ARXIV".into();
        let mut tables = fixture_tables();

        assert_eq!(
            source_credits(&cards, &tables).unwrap_err(),
            "source \"ARXIV\" has no URL in licences.ron"
        );
        tables
            .licences
            .source_urls
            .insert("ARXIV".into(), "https://example.test/uppercase".into());

        let (sources, credits) = source_credits(&cards, &tables).unwrap();
        let entries: Vec<_> = sources
            .iter()
            .map(|source| (source.name.as_str(), source.cards, source.url.as_str()))
            .collect();
        assert_eq!(
            entries,
            [
                ("ARXIV", 1, "https://example.test/uppercase"),
                ("arXiv", 1, "https://arxiv.org"),
            ]
        );
        assert_eq!(credit_headings(&credits), ["ARXIV", "arXiv"]);
    }

    #[test]
    fn rejects_output_inside_or_around_cards_source() {
        let root = std::env::temp_dir().join(format!("packsmith-paths-{}", std::process::id()));
        let cards = root.join("cards-src");
        fs::create_dir_all(&cards).unwrap();

        assert!(paths_overlap(&cards, &cards).unwrap());
        assert!(paths_overlap(&cards, &cards.join("pack")).unwrap());
        assert!(paths_overlap(&cards, &root).unwrap());
        assert!(!paths_overlap(&cards, &root.join("packs/slice")).unwrap());

        let temp_path = root.join("slice.tmp");
        fs::create_dir_all(&temp_path).unwrap();
        assert!(paths_overlap(&temp_path, &root.join("slice")).unwrap());

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn cleanup_failure_reports_that_pack_was_replaced() {
        let root = std::env::temp_dir().join(format!("packsmith-cleanup-{}", std::process::id()));
        let out = root.join("slice");
        let old = root.join("slice.old");
        fs::create_dir_all(&out).unwrap();
        fs::create_dir_all(&old).unwrap();
        fs::write(out.join("pack.ron"), "new pack").unwrap();
        fs::write(old.join("pack.ron"), "previous pack").unwrap();

        let result = cleanup_backup(&out, &old, |_| Err(std::io::Error::other("simulated")));

        let message = result.unwrap_err();
        assert!(message.contains("was replaced"));
        assert!(message.contains("slice.old"));
        assert_eq!(fs::read(out.join("pack.ron")).unwrap(), b"new pack");
        assert!(old.exists());
        fs::remove_dir_all(root).unwrap();
    }
}
