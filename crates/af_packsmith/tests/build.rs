mod common;

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

use af_cards::{
    card::Card,
    pack::{SourceUse, content_hash, load_pack_dir, write_card},
    price::builtin_band,
    testkit::fixture_cards,
    text::sentences,
};
use serde_json::{Value, json};

const PACK_FILES: [&str; 3] = ["CREDITS.md", "cards.ron", "pack.ron"];
const BUILD_DATE: &str = "2026-12-12";
const TAMPERED_CARD: &str = "arxiv:fixture.01";
const DIGEST_REFUSAL: &str = "card_digest does not match card evidence";

struct Workshop(PathBuf);

impl Workshop {
    fn approved() -> Self {
        let workshop = Self(common::temp_workshop());
        let candidates_path = workshop.0.join("candidates/fixture.tsv");
        let mut candidates = fs::read_to_string(&candidates_path).unwrap();
        let abbreviations = builtin_band().text.abbreviations;
        for mut card in fixture_cards() {
            // Exercise author and byline ordering, and distinguish ID ties from attribution order.
            match card.id.as_str() {
                "arxiv:fixture.01" => {
                    change_credit(&mut card, &mut candidates, &["Zoe Sample"], None)
                }
                "arxiv:fixture.03" => change_credit(
                    &mut card,
                    &mut candidates,
                    &["Ada Sample", "Ben Sample"],
                    None,
                ),
                "primer:Qfixture1" => {
                    change_credit(&mut card, &mut candidates, &[], Some("Zoe Sample"))
                }
                _ => {}
            }
            let path = workshop.0.join(card_path(&card.id));
            write_approved_card(&path, &card, &abbreviations);
        }
        fs::write(candidates_path, candidates).unwrap();
        workshop
    }
}

impl Drop for Workshop {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn card_path(id: &str) -> PathBuf {
    // Keep the dots in the fixture IDs, as the checker requires.
    Path::new("cards-src/PLA").join(format!("{}.ron", id.replace(':', "_")))
}

fn change_credit(card: &mut Card, candidates: &mut String, authors: &[&str], byline: Option<&str>) {
    let real = card.real.as_mut().unwrap();
    let attribution = byline.map_or_else(|| authors.join(" and "), str::to_owned);
    let count = u32::try_from(authors.len().max(1)).unwrap();
    let prefix = format!("{}\t{}\t{}", card.id, card.prov.source, real.title);
    let old_fields = format!("{prefix}\t{}\t{}\t\t", real.authors[0], real.author_count);
    let new_fields = format!(
        "{prefix}\t{}\t{count}\t{}\t",
        authors.join("; "),
        byline.unwrap_or_default()
    );
    assert!(candidates.contains(&old_fields), "{}", card.id);
    *candidates = candidates.replacen(&old_fields, &new_fields, 1);

    card.prov.attribution = card
        .prov
        .attribution
        .replacen(&real.authors[0], &attribution, 1);
    real.authors = authors.iter().map(|&name| name.to_owned()).collect();
    real.author_count = count;
    real.byline = byline.map(str::to_owned);
}

fn write_approved_card(path: &Path, card: &Card, abbreviations: &[String]) {
    let signed = write_card(card);
    let mut unsigned = card.clone();
    unsigned.prov.reviewed_by.clear();
    unsigned.prov.reviewed_on.clear();
    let card_digest = content_hash(write_card(&unsigned).as_bytes());
    let bundle_digest = content_hash(b"synthetic approval evidence");
    let real = card.real.as_ref().unwrap();
    let mut sentence_findings = Vec::new();
    for (field, text) in [
        ("known", &real.known),
        ("found", &real.found),
        ("matters", &real.matters),
    ] {
        for index in 1..=sentences(text, abbreviations).len() {
            sentence_findings.push(json!({
                "field": field,
                "sentence_index": index,
                "source_location": "Fixture evidence",
                "status": "supported",
                "reason": "Fixture finding",
                "limit_preserved": true,
            }));
        }
    }

    let primer = card.game.as_ref().unwrap().primer_of.is_some();
    let independent = [
        1, 2, 3, 4, 7, 8, 9, 10, 11, 12, 13, 17, 18, 19, 20, 21, 22, 23,
    ];
    let independent_na: &[u64] = if primer { &[19, 20, 23] } else { &[] };
    let final_na: &[u64] = if primer { &[15, 19, 20, 23] } else { &[] };
    let approval = json!({
        "card_id": card.id,
        "rev": card.rev,
        "card_digest": card_digest,
        "signed_card_digest": content_hash(signed.as_bytes()),
        "bundle_digest": bundle_digest,
        "draft_model": card.prov.drafted_by,
        "check_result": {
            "card_id": card.id,
            "rev": card.rev,
            "attempt": 1,
            "card_digest": card_digest,
            "bundle_digest": bundle_digest,
            "model": card.prov.reviewed_by,
            "date": card.prov.reviewed_on,
            "passed": true,
            "sentence_findings": sentence_findings,
            "checklist_findings": checklist(independent, independent_na),
            "cost_usd": null,
            "error": null,
        },
        "retraction": {
            "clean": true,
            "date": card.prov.retraction_checked_on,
            "notices": [],
            "evidence": ["Fixture retraction lookup"],
            "error": null,
        },
        "mechanical_pass": true,
        "checklist_findings": checklist(1..=25, final_na),
    });
    fs::write(path, signed).unwrap();
    fs::write(path.with_extension("approval.json"), approval.to_string()).unwrap();
}

fn checklist(numbers: impl IntoIterator<Item = u64>, not_applicable: &[u64]) -> Vec<Value> {
    numbers
        .into_iter()
        .map(|number| {
            let status = if not_applicable.contains(&number) {
                "not-applicable"
            } else {
                "pass"
            };
            json!({"number": number, "status": status, "reason": "Fixture finding"})
        })
        .collect()
}

fn run_build(workshop: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_packsmith"))
        .current_dir(workshop)
        .args([
            "build",
            "cards-src",
            "--out",
            "slice",
            "--version",
            "0.1.0",
            "--title",
            "Fixture pack",
            "--date",
            BUILD_DATE,
            "--data",
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"),
        ])
        .output()
        .unwrap()
}

fn build(workshop: &Path) -> String {
    let output = run_build(workshop);
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert_eq!(
        output.status.code(),
        Some(0),
        "stdout: {stdout}\nstderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    stdout
}

// Build refusals use exit code 1 and print their reasons to stdout.
fn build_refusal(workshop: &Path) -> String {
    let output = run_build(workshop);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        output.status.code(),
        Some(1),
        "stdout: {stdout}\nstderr: {stderr}"
    );
    stdout.into_owned()
}

fn assert_card_refused(workshop: &Path, reason: &str) {
    let path = card_path(TAMPERED_CARD);
    let stdout = build_refusal(workshop);
    assert_eq!(stdout, format!("{}: {reason}\n", path.display()));
}

fn pack_files(out: &Path) -> Vec<String> {
    let mut files: Vec<_> = fs::read_dir(out)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    files.sort_unstable();
    files
}

#[test]
fn build_writes_three_files_that_the_game_loads() {
    let workshop = Workshop::approved();
    let stdout = build(&workshop.0);
    let out = workshop.0.join("slice");
    assert_eq!(pack_files(&out), PACK_FILES);

    let pack = load_pack_dir(&out, false).unwrap();
    assert_eq!(pack.pool().len(), 6);
    assert_eq!(pack.primers().len(), 5);
    assert_eq!(pack.pack.card_count, 11);
    assert_eq!(pack.pack.id, "slice");
    assert_eq!(pack.pack.version, (0, 1, 0));
    assert_eq!(pack.pack.format, 1);
    assert_eq!(pack.pack.title, "Fixture pack");
    assert_eq!(pack.pack.build_date, BUILD_DATE);
    assert_eq!(
        stdout,
        format!("built slice: 11 cards, {}\n", pack.pack.content_hash)
    );
}

#[test]
fn build_refuses_a_card_marked_drafted_even_with_passing_evidence() {
    let workshop = Workshop::approved();
    let notes = card_path(TAMPERED_CARD).with_extension("notes.md");
    fs::write(workshop.0.join(&notes), "state: drafted\n").unwrap();

    let stdout = build_refusal(&workshop.0);

    assert_eq!(
        stdout,
        format!(
            "{}: first line must be `state: approved`\n",
            notes.display()
        )
    );
    assert!(!workshop.0.join("slice").exists());
}

#[test]
fn build_refuses_a_signed_card_without_approval_evidence() {
    let workshop = Workshop::approved();
    let card = card_path(TAMPERED_CARD);
    let sidecar = card.with_extension("approval.json");
    fs::remove_file(workshop.0.join(&sidecar)).unwrap();

    let stdout = build_refusal(&workshop.0);

    let prefix = format!("{}: {}: ", card.display(), sidecar.display());
    assert!(stdout.starts_with(&prefix), "{stdout}");
    assert!(!workshop.0.join("slice").exists());
}

#[test]
fn build_refuses_failed_approval_evidence() {
    let workshop = Workshop::approved();
    let sidecar = workshop
        .0
        .join(card_path(TAMPERED_CARD).with_extension("approval.json"));
    let mut approval: Value = serde_json::from_slice(&fs::read(&sidecar).unwrap()).unwrap();
    approval["mechanical_pass"] = json!(false);
    fs::write(sidecar, approval.to_string()).unwrap();

    assert_card_refused(&workshop.0, "mechanical_pass must be true");
    assert!(!workshop.0.join("slice").exists());
}

#[test]
fn changing_card_bytes_invalidates_approval() {
    let workshop = Workshop::approved();
    let path = workshop.0.join(card_path(TAMPERED_CARD));
    let mut card = fs::read_to_string(&path).unwrap();
    card.push('\n');
    fs::write(path, card).unwrap();

    assert_card_refused(&workshop.0, DIGEST_REFUSAL);
    assert!(!workshop.0.join("slice").exists());
}

#[test]
fn removing_the_reviewer_invalidates_the_signed_digest() {
    let workshop = Workshop::approved();
    let path = workshop.0.join(card_path(TAMPERED_CARD));
    let mut card: Card = ron::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert!(!card.prov.reviewed_by.is_empty());
    card.prov.reviewed_by.clear();
    fs::write(path, write_card(&card)).unwrap();

    assert_card_refused(
        &workshop.0,
        "signed_card_digest does not match card evidence",
    );
    assert!(!workshop.0.join("slice").exists());
}

#[test]
fn changing_only_retraction_checked_on_invalidates_approval() {
    let workshop = Workshop::approved();
    build(&workshop.0);
    let out = workshop.0.join("slice");
    let before = PACK_FILES.map(|file| fs::read(out.join(file)).unwrap());
    let path = workshop.0.join(card_path(TAMPERED_CARD));
    let card = fs::read_to_string(&path).unwrap();
    assert!(card.contains("retraction_checked_on: \"2026-12-11\""));
    let changed = card.replacen(
        "retraction_checked_on: \"2026-12-11\"",
        "retraction_checked_on: \"2026-12-12\"",
        1,
    );
    fs::write(&path, &changed).unwrap();

    assert_card_refused(&workshop.0, DIGEST_REFUSAL);
    for (file, bytes) in PACK_FILES.into_iter().zip(before) {
        assert!(fs::read(out.join(file)).unwrap() == bytes, "{file} changed");
    }
    assert!(!workshop.0.join("slice.tmp").exists());
    assert!(!workshop.0.join("slice.old").exists());

    let card = ron::from_str(&changed).unwrap();
    write_approved_card(&path, &card, &builtin_band().text.abbreviations);
    build(&workshop.0);
    let pack = load_pack_dir(&out, false).unwrap();
    assert_eq!(
        pack.card(TAMPERED_CARD).unwrap().prov.retraction_checked_on,
        "2026-12-12"
    );
}

#[test]
fn build_replaces_an_existing_pack_folder_and_removes_stale_files() {
    let workshop = Workshop::approved();
    let out = workshop.0.join("slice");
    fs::create_dir_all(out.join("obsolete/nested")).unwrap();
    fs::write(out.join("obsolete/nested/stale.txt"), "stale").unwrap();
    fs::write(out.join("old-pack.txt"), "stale").unwrap();
    fs::write(out.join("pack.ron"), "stale").unwrap();

    build(&workshop.0);

    assert_eq!(pack_files(&out), PACK_FILES);
    assert!(!workshop.0.join("slice.tmp").exists());
    assert!(!workshop.0.join("slice.old").exists());
    // Loading also proves that the stale manifest was overwritten.
    assert_eq!(load_pack_dir(&out, false).unwrap().pack.card_count, 11);
}

#[test]
fn sources_name_each_source_once_with_its_count() {
    let workshop = Workshop::approved();
    build(&workshop.0);
    let pack = load_pack_dir(&workshop.0.join("slice"), false).unwrap();
    assert_eq!(
        pack.pack.sources,
        [
            SourceUse {
                name: "arXiv".into(),
                cards: 6,
                licence: "CC0-1.0 (metadata)".into(),
                url: "https://arxiv.org".into(),
            },
            SourceUse {
                name: "Wikidata".into(),
                cards: 5,
                licence: "PD-old".into(),
                url: "https://www.wikidata.org".into(),
            },
        ]
    );
}

#[test]
fn credits_open_with_the_five_paragraphs_then_lines_by_source() {
    let workshop = Workshop::approved();
    build(&workshop.0);
    let out = workshop.0.join("slice");
    let pack = load_pack_dir(&out, false).unwrap();
    let intro = fs::read_to_string(workshop.0.join("tables/credits_intro.md")).unwrap();
    let credits = fs::read_to_string(out.join("CREDITS.md")).unwrap();
    let attribution = |id| pack.card(id).unwrap().prov.attribution.as_str();
    // Sections follow the pack's source order. Within one, lines sort by the first author or
    // byline and then by card ID: the "Ada Sample" cards tie on name, so their IDs decide.
    let lines = [
        "",
        "## arXiv",
        attribution("arxiv:fixture.02"),
        attribution("arxiv:fixture.03"),
        attribution("arxiv:fixture.04"),
        attribution("arxiv:fixture.05"),
        attribution("arxiv:fixture.06"),
        attribution("arxiv:fixture.01"),
        "",
        "## Wikidata",
        attribution("primer:Qfixture2"),
        attribution("primer:Qfixture3"),
        attribution("primer:Qfixture4"),
        attribution("primer:Qfixture5"),
        attribution("primer:Qfixture1"),
    ];
    assert_eq!(credits, format!("{intro}{}\n", lines.join("\n")));
}

#[test]
fn two_builds_from_the_same_cards_are_byte_identical() {
    let workshop = Workshop::approved();
    let copy = workshop.0.join("reordered");
    for dir in ["cards-src/PLA", "candidates", "tables"] {
        let destination = copy.join(dir);
        fs::create_dir_all(&destination).unwrap();
        let mut entries: Vec<_> = fs::read_dir(workshop.0.join(dir))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        entries.sort_unstable_by_key(fs::DirEntry::file_name);
        for entry in entries.into_iter().rev() {
            fs::copy(entry.path(), destination.join(entry.file_name())).unwrap();
        }
    }

    assert_eq!(build(&workshop.0), build(&copy));
    for file in PACK_FILES {
        let first = fs::read(workshop.0.join("slice").join(file)).unwrap();
        let second = fs::read(copy.join("slice").join(file)).unwrap();
        assert!(first == second, "{file} differs between builds");
    }
}
