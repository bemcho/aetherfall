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
use serde_json::{Map, Value, json};

const PACK_FILES: [&str; 3] = ["CREDITS.md", "cards.ron", "pack.ron"];
const BUILD_DATE: &str = "2026-12-12";
const TAMPERED_CARD: &str = "arxiv:fixture.01";
const TAMPERED_PRIMER: &str = "primer:Qfixture2";
const INDEPENDENT_FINDINGS: [u64; 18] = [
    1, 2, 3, 4, 7, 8, 9, 10, 11, 12, 13, 17, 18, 19, 20, 21, 22, 23,
];
const DIGEST_FIXTURE: &str = include_str!("fixtures/approval_digest.json");
const DIGEST_FIXTURE_KEYS: [&str; 4] = [
    "card_digest",
    "signed_card",
    "signed_card_digest",
    "unsigned_card",
];
const SENTENCES_POINTER: &str = "/check_result/sentence_findings";

// The reasons the build gives, in the words of its approval interface.
const DIGEST_REFUSAL: &str = "card_digest does not match card evidence";
const SIGNED_DIGEST_REFUSAL: &str = "signed_card_digest does not match card evidence";
const REV_REFUSAL: &str = "rev does not match card evidence";
const UNSIGNED_REFUSAL: &str = "reviewed_by and a valid reviewed_on date are required";
const MECHANICAL_REFUSAL: &str = "mechanical_pass must be true";
const UNPASSED_REFUSAL: &str = "check_result must be passing with no error";
const ATTEMPT_REFUSAL: &str = "check_result.attempt must be 1 or 2";
const KEYS_REFUSAL: &str = "JSON object has missing or unexpected keys";
const SENTENCE_COVERAGE_REFUSAL: &str =
    "sentence_findings must cover each known/found/matters sentence exactly once";
const SENTENCE_REPEAT_REFUSAL: &str = "sentence finding has an unknown or duplicate field/index";
const RETRACTION_REFUSAL: &str =
    "retraction result must be clean, dated, supported by evidence and have no notices or error";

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

    /// A workshop whose only card is `card`, stored as `text`, with an approval for `digests`.
    fn with_only_card(card: &Card, text: &str, digests: &CardDigests) -> Self {
        let workshop = Self(common::temp_workshop());
        for entry in fs::read_dir(workshop.0.join("cards-src/PLA")).unwrap() {
            fs::remove_file(entry.unwrap().path()).unwrap();
        }
        let candidates_path = workshop.0.join("candidates/fixture.tsv");
        let mut candidates = fs::read_to_string(&candidates_path).unwrap();
        candidates.push_str(&common::candidate_row(card));
        fs::write(candidates_path, candidates).unwrap();

        let path = workshop.0.join(card_path(&card.id));
        fs::write(&path, text).unwrap();
        fs::write(path.with_extension("notes.md"), "state: approved\n").unwrap();
        write_approval(&path, card, digests, &builtin_band().text.abbreviations);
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

fn card_file_name(id: &str) -> String {
    card_path(id)
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned()
}

fn approval_path(workshop: &Path, id: &str) -> PathBuf {
    workshop.join(card_path(id).with_extension("approval.json"))
}

fn read_card(path: &Path) -> Card {
    ron::from_str(&fs::read_to_string(path).unwrap()).unwrap()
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

/// The two digests an approval sidecar claims for a card file.
struct CardDigests {
    card: String,
    signed: String,
}

fn write_approved_card(path: &Path, card: &Card, abbreviations: &[String]) {
    let signed = write_card(card);
    let mut unsigned = card.clone();
    unsigned.prov.reviewed_by.clear();
    unsigned.prov.reviewed_on.clear();
    let digests = CardDigests {
        card: content_hash(write_card(&unsigned).as_bytes()),
        signed: content_hash(signed.as_bytes()),
    };
    fs::write(path, signed).unwrap();
    write_approval(path, card, &digests, abbreviations);
}

fn write_approval(path: &Path, card: &Card, digests: &CardDigests, abbreviations: &[String]) {
    let approval = approval_sidecar(card, digests, abbreviations);
    fs::write(path.with_extension("approval.json"), approval.to_string()).unwrap();
}

fn approval_sidecar(card: &Card, digests: &CardDigests, abbreviations: &[String]) -> Value {
    let bundle_digest = content_hash(b"synthetic approval evidence");
    let primer = card.game.as_ref().unwrap().primer_of.is_some();
    let independent_na: &[u64] = if primer { &[19, 20, 23] } else { &[] };
    let final_na: &[u64] = if primer { &[15, 19, 20, 23] } else { &[] };
    json!({
        "card_id": card.id,
        "rev": card.rev,
        "card_digest": digests.card,
        "signed_card_digest": digests.signed,
        "bundle_digest": bundle_digest,
        "draft_model": card.prov.drafted_by,
        "check_result": {
            "card_id": card.id,
            "rev": card.rev,
            "attempt": 1,
            "card_digest": digests.card,
            "bundle_digest": bundle_digest,
            "model": card.prov.reviewed_by,
            "date": card.prov.reviewed_on,
            "passed": true,
            "sentence_findings": sentence_findings(card, abbreviations),
            "checklist_findings": checklist(INDEPENDENT_FINDINGS, independent_na),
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
    })
}

fn sentence_findings(card: &Card, abbreviations: &[String]) -> Vec<Value> {
    let real = card.real.as_ref().unwrap();
    let mut findings = Vec::new();
    for (field, text) in [
        ("known", &real.known),
        ("found", &real.found),
        ("matters", &real.matters),
    ] {
        for index in 1..=sentences(text, abbreviations).len() {
            findings.push(json!({
                "field": field,
                "sentence_index": index,
                "source_location": "Fixture evidence",
                "status": "supported",
                "reason": "Fixture finding",
                "limit_preserved": true,
            }));
        }
    }
    findings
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

fn refusal_line(id: &str, reason: &str) -> String {
    format!("{}: {reason}\n", card_path(id).display())
}

fn assert_card_refused(workshop: &Path, reason: &str) {
    let stdout = build_refusal(workshop);
    assert_eq!(stdout, refusal_line(TAMPERED_CARD, reason));
}

fn assert_missing_sidecar_refused(id: &str) {
    let workshop = Workshop::approved();
    let card = card_path(id);
    let sidecar = card.with_extension("approval.json");
    fs::remove_file(workshop.0.join(&sidecar)).unwrap();

    let stdout = build_refusal(&workshop.0);

    let prefix = format!("{}: {}: ", card.display(), sidecar.display());
    assert!(stdout.starts_with(&prefix), "{stdout}");
    assert!(!workshop.0.join("slice").exists());
}

/// Why building `workshop` is not a refusal that starts with `prefix`; `None` when it is one.
fn refusal_mismatch(workshop: &Path, prefix: &str) -> Option<String> {
    let output = run_build(workshop);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let out = workshop.join("slice");
    let wrote_pack = out.exists();
    if wrote_pack {
        // Leave nothing behind, so that the next build of this workshop starts clean.
        fs::remove_dir_all(out).unwrap();
    }
    let refused = output.status.code() == Some(1) && stdout.starts_with(prefix);
    (!refused || wrote_pack).then(|| {
        format!(
            "exit {:?}, wrote a pack: {wrote_pack}, stdout {stdout:?}, wanted {prefix:?}",
            output.status.code()
        )
    })
}

fn assert_no_mismatches(mismatches: &[String]) {
    assert!(
        mismatches.is_empty(),
        "{} builds differ from the wanted refusal:\n{}",
        mismatches.len(),
        mismatches.join("\n")
    );
}

fn pack_files(out: &Path) -> Vec<String> {
    let mut files: Vec<_> = fs::read_dir(out)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    files.sort_unstable();
    files
}

/// One way to damage an approval sidecar, and the reason the build must give for refusing it.
struct Fault {
    label: String,
    sidecar: Value,
    reason: String,
}

impl Fault {
    fn damaging(
        pristine: &Value,
        label: String,
        reason: &str,
        damage: impl FnOnce(&mut Value),
    ) -> Self {
        let mut sidecar = pristine.clone();
        damage(&mut sidecar);
        Self {
            label,
            sidecar,
            reason: reason.to_owned(),
        }
    }
}

/// The two findings arrays of an approval sidecar.
#[derive(Clone, Copy)]
enum Checklist {
    Independent,
    Final,
}

impl Checklist {
    const BOTH: [Self; 2] = [Self::Independent, Self::Final];

    fn name(self) -> &'static str {
        match self {
            Self::Independent => "independent",
            Self::Final => "final",
        }
    }

    fn pointer(self) -> &'static str {
        match self {
            Self::Independent => "/check_result/checklist_findings",
            Self::Final => "/checklist_findings",
        }
    }

    fn rows(self, sidecar: &Value) -> &[Value] {
        let rows = sidecar.pointer(self.pointer()).unwrap();
        rows.as_array().unwrap()
    }

    fn rows_mut(self, sidecar: &mut Value) -> &mut Vec<Value> {
        let rows = sidecar.pointer_mut(self.pointer()).unwrap();
        rows.as_array_mut().unwrap()
    }
}

fn without_row(checklist: Checklist, position: usize) -> impl FnOnce(&mut Value) {
    move |sidecar| {
        checklist.rows_mut(sidecar).remove(position);
    }
}

fn with_extra_row(checklist: Checklist, row: Value) -> impl FnOnce(&mut Value) {
    move |sidecar| checklist.rows_mut(sidecar).push(row)
}

fn with_status(
    checklist: Checklist,
    position: usize,
    status: &'static str,
) -> impl FnOnce(&mut Value) {
    move |sidecar| {
        checklist.rows_mut(sidecar)[position]["status"] = json!(status);
    }
}

fn finding_faults(pristine: &Value, checklist: Checklist, position: usize) -> [Fault; 4] {
    let name = checklist.name();
    let rows = checklist.rows(pristine);
    let number = rows[position]["number"].as_u64().unwrap();
    let required = rows[position]["status"].as_str().unwrap();
    let other_status = if required == "pass" {
        "not-applicable"
    } else {
        "pass"
    };
    let wrong_count = format!(
        "{name} checklist must contain exactly {} findings",
        rows.len()
    );
    let wrong_status = format!("{name} finding {number} must be {required}");
    [
        Fault::damaging(
            pristine,
            format!("{name} finding {number} omitted"),
            &wrong_count,
            without_row(checklist, position),
        ),
        Fault::damaging(
            pristine,
            format!("{name} finding {number} duplicated"),
            &wrong_count,
            with_extra_row(checklist, rows[position].clone()),
        ),
        Fault::damaging(
            pristine,
            format!("{name} finding {number} failed"),
            &wrong_status,
            with_status(checklist, position, "fail"),
        ),
        Fault::damaging(
            pristine,
            format!("{name} finding {number} marked {other_status}"),
            &wrong_status,
            with_status(checklist, position, other_status),
        ),
    ]
}

fn repeated_number_fault(pristine: &Value, checklist: Checklist) -> Fault {
    let name = checklist.name();
    let first = checklist.rows(pristine)[0].clone();
    let number = first["number"].as_u64().unwrap();
    Fault::damaging(
        pristine,
        format!("{name} finding {number} copied over the next one"),
        &format!("{name} checklist repeats finding {number}"),
        move |sidecar| {
            checklist.rows_mut(sidecar)[1] = first;
        },
    )
}

fn checklist_faults(pristine: &Value) -> Vec<Fault> {
    let mut faults = Vec::new();
    for checklist in Checklist::BOTH {
        faults.push(repeated_number_fault(pristine, checklist));
        for position in 0..checklist.rows(pristine).len() {
            faults.extend(finding_faults(pristine, checklist, position));
        }
    }
    faults
}

fn sentence_rows(sidecar: &mut Value) -> &mut Vec<Value> {
    let rows = sidecar.pointer_mut(SENTENCES_POINTER).unwrap();
    rows.as_array_mut().unwrap()
}

fn sentence_faults(pristine: &Value) -> Vec<Fault> {
    let rows = pristine.pointer(SENTENCES_POINTER).unwrap();
    let rows = rows.as_array().unwrap();
    let mut faults = Vec::new();
    for (position, row) in rows.iter().enumerate() {
        let field = row["field"].as_str().unwrap();
        let sentence = format!("{field} sentence {}", row["sentence_index"]);
        let copy = row.clone();
        faults.push(Fault::damaging(
            pristine,
            format!("{sentence} omitted"),
            SENTENCE_COVERAGE_REFUSAL,
            move |sidecar| {
                sentence_rows(sidecar).remove(position);
            },
        ));
        faults.push(Fault::damaging(
            pristine,
            format!("{sentence} duplicated"),
            SENTENCE_COVERAGE_REFUSAL,
            move |sidecar| sentence_rows(sidecar).push(copy),
        ));
    }
    let first = rows[0].clone();
    faults.push(Fault::damaging(
        pristine,
        "first sentence finding copied over the second".to_owned(),
        SENTENCE_REPEAT_REFUSAL,
        move |sidecar| {
            sentence_rows(sidecar)[1] = first;
        },
    ));
    faults
}

fn object_at<'a>(sidecar: &'a mut Value, pointer: &str) -> &'a mut Map<String, Value> {
    let object = sidecar.pointer_mut(pointer).unwrap();
    object.as_object_mut().unwrap()
}

/// Every key of each sidecar object is required and no other key is allowed.
fn key_faults(pristine: &Value) -> Vec<Fault> {
    let mut faults = Vec::new();
    for object in ["", "/check_result", "/retraction"] {
        let keys = pristine.pointer(object).unwrap().as_object().unwrap();
        for key in keys.keys() {
            faults.push(Fault::damaging(
                pristine,
                format!("{object}/{key} removed"),
                KEYS_REFUSAL,
                move |sidecar| {
                    object_at(sidecar, object).remove(key);
                },
            ));
        }
        faults.push(Fault::damaging(
            pristine,
            format!("{object}/unexpected added"),
            KEYS_REFUSAL,
            move |sidecar| {
                object_at(sidecar, object).insert("unexpected".to_owned(), json!(true));
            },
        ));
    }
    faults
}

fn value_faults(pristine: &Value) -> Vec<Fault> {
    let other_digest = json!(content_hash(b"other evidence"));
    let uppercase_digest = json!(format!("sha256:{}", "A".repeat(64)));
    // Each of these must equal what the build recomputes from the card.
    let mismatches = [
        ("/card_id", json!("arxiv:other")),
        ("/rev", json!(2)),
        ("/card_digest", other_digest.clone()),
        ("/signed_card_digest", other_digest.clone()),
        ("/bundle_digest", other_digest.clone()),
        ("/check_result/card_id", json!("arxiv:other")),
        ("/check_result/rev", json!(2)),
        ("/check_result/card_digest", other_digest.clone()),
        ("/check_result/bundle_digest", other_digest),
        ("/check_result/model", json!("Another check model")),
        ("/check_result/date", json!("2026-01-01")),
    ];
    let refusals = [
        (
            "/bundle_digest",
            uppercase_digest,
            "bundle_digest must be a lowercase sha256 digest",
        ),
        (
            "/draft_model",
            json!("Another draft model"),
            "draft_model does not match drafted_by provenance",
        ),
        ("/mechanical_pass", json!(false), MECHANICAL_REFUSAL),
        ("/mechanical_pass", json!("true"), MECHANICAL_REFUSAL),
        ("/check_result/attempt", json!(0), ATTEMPT_REFUSAL),
        ("/check_result/attempt", json!(3), ATTEMPT_REFUSAL),
        (
            "/check_result/cost_usd",
            json!(25),
            "check_result.cost_usd must be a decimal string or null",
        ),
        ("/check_result/passed", json!(false), UNPASSED_REFUSAL),
        (
            "/check_result/error",
            json!("lookup failed"),
            UNPASSED_REFUSAL,
        ),
        ("/retraction/clean", json!(false), RETRACTION_REFUSAL),
        ("/retraction/date", json!("2026-01-01"), RETRACTION_REFUSAL),
        ("/retraction/date", json!(null), RETRACTION_REFUSAL),
        (
            "/retraction/notices",
            json!(["Retracted"]),
            RETRACTION_REFUSAL,
        ),
        ("/retraction/evidence", json!([]), RETRACTION_REFUSAL),
        ("/retraction/evidence", json!([""]), RETRACTION_REFUSAL),
        (
            "/retraction/error",
            json!("lookup failed"),
            RETRACTION_REFUSAL,
        ),
    ];
    mismatches
        .into_iter()
        .map(|(pointer, wrong)| {
            let key = pointer.rsplit('/').next().unwrap();
            (
                pointer,
                wrong,
                format!("{key} does not match card evidence"),
            )
        })
        .chain(
            refusals
                .into_iter()
                .map(|(pointer, wrong, reason)| (pointer, wrong, reason.to_owned())),
        )
        .map(|(pointer, wrong, reason)| {
            Fault::damaging(
                pristine,
                format!("{pointer} set to {wrong}"),
                &reason,
                move |sidecar| {
                    *sidecar.pointer_mut(pointer).unwrap() = wrong;
                },
            )
        })
        .collect()
}

fn approval_faults(pristine: &Value) -> Vec<Fault> {
    [
        checklist_faults(pristine),
        sentence_faults(pristine),
        key_faults(pristine),
        value_faults(pristine),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn assert_approval_damage_refused(id: &str) {
    assert_missing_sidecar_refused(id);

    let workshop = Workshop::approved();
    let sidecar = approval_path(&workshop.0, id);
    let pristine: Value = serde_json::from_slice(&fs::read(&sidecar).unwrap()).unwrap();
    let mut mismatches = Vec::new();
    for fault in approval_faults(&pristine) {
        fs::write(&sidecar, fault.sidecar.to_string()).unwrap();
        let prefix = refusal_line(id, &fault.reason);
        if let Some(difference) = refusal_mismatch(&workshop.0, &prefix) {
            mismatches.push(format!("{}: {difference}", fault.label));
        }
    }
    assert_no_mismatches(&mismatches);
}

/// The shared digest fixture: one card unsigned and signed, and the digests of both.
struct DigestFixture {
    unsigned_card: String,
    signed_card: String,
    card_digest: String,
    signed_card_digest: String,
}

/// A build of the fixture's card as `text` that must be refused with output starting `prefix`.
struct DigestRefusal {
    label: &'static str,
    text: String,
    digests: CardDigests,
    prefix: String,
}

impl DigestFixture {
    fn load() -> Self {
        let fixture: Value = serde_json::from_str(DIGEST_FIXTURE).unwrap();
        let mut keys: Vec<_> = fixture
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(keys, DIGEST_FIXTURE_KEYS);
        let text = |key: &str| fixture[key].as_str().unwrap().to_owned();
        Self {
            unsigned_card: text("unsigned_card"),
            signed_card: text("signed_card"),
            card_digest: text("card_digest"),
            signed_card_digest: text("signed_card_digest"),
        }
    }

    fn digests(&self) -> CardDigests {
        CardDigests {
            card: self.card_digest.clone(),
            signed: self.signed_card_digest.clone(),
        }
    }

    fn refused(&self, label: &'static str, text: String, prefix: String) -> DigestRefusal {
        DigestRefusal {
            label,
            text,
            digests: self.digests(),
            prefix,
        }
    }
}

fn is_sha256_digest(text: &str) -> bool {
    text.strip_prefix("sha256:").is_some_and(|hex| {
        hex.len() == 64
            && hex
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    })
}

fn assert_skeleton_style_text(card: &str) {
    assert!(!card.contains('\r'), "cards use LF only");
    assert!(card.ends_with('\n'), "cards end with a line feed");
    assert!(!card.is_ascii(), "the fixture needs non-ASCII text");
    assert!(card.contains('\t'), "the fixture needs a tab");
    assert!(
        card.lines().any(|line| line.ends_with(' ')),
        "the fixture needs trailing spaces"
    );
}

fn assert_only_signature_values_differ(fixture: &DigestFixture, unsigned: &Card, signed: &Card) {
    let mut blanked = signed.clone();
    blanked.prov.reviewed_by.clear();
    blanked.prov.reviewed_on.clear();
    assert_eq!(&blanked, unsigned);

    let unsigned_lines: Vec<_> = fixture.unsigned_card.split_inclusive('\n').collect();
    let signed_lines: Vec<_> = fixture.signed_card.split_inclusive('\n').collect();
    assert_eq!(unsigned_lines.len(), signed_lines.len());
    let differing = unsigned_lines
        .iter()
        .zip(&signed_lines)
        .filter(|(left, right)| left != right)
        .count();
    assert_eq!(differing, 2, "only the two signature lines may differ");
}

fn signature_line<'a>(card: &'a str, key: &str) -> &'a str {
    let prefix = format!("{key}: ");
    card.split_inclusive('\n')
        .find(|line| line.trim_start().starts_with(&prefix))
        .unwrap()
}

fn replace_once(text: &str, from: &str, to: &str) -> String {
    assert!(text.contains(from), "{from:?} is not in the card");
    text.replacen(from, to, 1)
}

fn with_trailing_space(card: &str) -> String {
    let body = card.strip_suffix('\n').unwrap();
    format!("{body} \n")
}

fn digest_refusals(fixture: &DigestFixture, signed: &Card) -> Vec<DigestRefusal> {
    let id = signed.id.as_str();
    let reviewer = &signed.prov.reviewed_by;
    let card = fixture.signed_card.as_str();
    let by_line = signature_line(card, "reviewed_by");
    let on_line = signature_line(card, "reviewed_on");
    let refused = |reason: &str| refusal_line(id, reason);
    // A card the parser itself refuses is reported as a failure of check 1 on its file.
    let schema_failure = format!("FAIL 1 {} ", card_file_name(id));
    let renamed = |name: &str| {
        let signed_by = format!("reviewed_by: \"{reviewer}\"");
        replace_once(card, &signed_by, &format!("reviewed_by: \"{name}\""))
    };
    let one_line = format!("{} {}", by_line.trim_end(), on_line.trim_start());
    // The unsigned card hashes the same signed or not, so both digests are its card digest.
    let unsigned_digests = CardDigests {
        card: fixture.card_digest.clone(),
        signed: fixture.card_digest.clone(),
    };
    vec![
        DigestRefusal {
            label: "the unsigned card",
            text: fixture.unsigned_card.clone(),
            digests: unsigned_digests,
            prefix: refused(UNSIGNED_REFUSAL),
        },
        fixture.refused(
            "a space added after the card",
            with_trailing_space(card),
            refused(DIGEST_REFUSAL),
        ),
        fixture.refused(
            "a signature line indented with spaces",
            replace_once(card, "\treviewed_by", "  reviewed_by"),
            refused(DIGEST_REFUSAL),
        ),
        fixture.refused(
            "another reviewer name",
            renamed("Check Model 9"),
            refused(SIGNED_DIGEST_REFUSAL),
        ),
        fixture.refused(
            "a non-ASCII reviewer name",
            renamed("Prüfer"),
            refused("malformed reviewed_by signature value"),
        ),
        fixture.refused(
            "no space after a signature colon",
            replace_once(card, "reviewed_on: \"", "reviewed_on:\""),
            refused("malformed reviewed_on signature line"),
        ),
        fixture.refused(
            "both signatures on one line",
            replace_once(card, &format!("{by_line}{on_line}"), &one_line),
            refused("malformed reviewed_by signature value"),
        ),
        fixture.refused(
            "a missing signature line",
            replace_once(card, on_line, ""),
            schema_failure.clone(),
        ),
        fixture.refused(
            "a duplicate signature line",
            replace_once(card, by_line, &by_line.repeat(2)),
            schema_failure,
        ),
    ]
}

fn digest_refusal_mismatch(refusal: &DigestRefusal, card: &Card) -> Option<String> {
    let workshop = Workshop::with_only_card(card, &refusal.text, &refusal.digests);
    refusal_mismatch(&workshop.0, &refusal.prefix)
        .map(|difference| format!("{}: {difference}", refusal.label))
}

/// One edit to the approved card, and the reason the build must give for refusing the result.
struct CardEdit {
    label: &'static str,
    apply: fn(&mut Card),
    reason: &'static str,
}

/// Stores an edited card in the workshop, with or without evidence for the edit.
type StoreCard = fn(&Path, &Card);

fn reapproved(path: &Path, card: &Card) {
    write_approved_card(path, card, &builtin_band().text.abbreviations);
}

fn rewritten(path: &Path, card: &Card) {
    fs::write(path, write_card(card)).unwrap();
}

fn unsigned_edits() -> [CardEdit; 3] {
    [
        CardEdit {
            label: "reviewed_by cleared",
            apply: |card| card.prov.reviewed_by.clear(),
            reason: UNSIGNED_REFUSAL,
        },
        CardEdit {
            label: "reviewed_on cleared",
            apply: |card| card.prov.reviewed_on.clear(),
            reason: UNSIGNED_REFUSAL,
        },
        CardEdit {
            label: "reviewed_on not a calendar date",
            apply: |card| card.prov.reviewed_on = "2026-02-30".into(),
            reason: UNSIGNED_REFUSAL,
        },
    ]
}

fn changed_card_edits() -> [CardEdit; 2] {
    [
        CardEdit {
            label: "a found sentence changed",
            apply: |card| {
                let real = card.real.as_mut().unwrap();
                real.found = replace_once(&real.found, "stronger", "weaker");
            },
            reason: DIGEST_REFUSAL,
        },
        CardEdit {
            label: "rev raised",
            // The build compares the sidecar's old rev before it compares the digests.
            apply: |card| card.rev += 1,
            reason: REV_REFUSAL,
        },
    ]
}

fn assert_edits_refused(edits: &[CardEdit], store: StoreCard) {
    let workshop = Workshop::approved();
    let path = workshop.0.join(card_path(TAMPERED_CARD));
    let approved = read_card(&path);
    let mut mismatches = Vec::new();
    for edit in edits {
        let mut card = approved.clone();
        (edit.apply)(&mut card);
        store(&path, &card);
        let prefix = refusal_line(TAMPERED_CARD, edit.reason);
        if let Some(difference) = refusal_mismatch(&workshop.0, &prefix) {
            mismatches.push(format!("{}: {difference}", edit.label));
        }
    }
    assert_no_mismatches(&mismatches);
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
fn build_refuses_a_card_that_fails_a_check() {
    let workshop = Workshop::approved();
    let path = workshop.0.join(card_path(TAMPERED_CARD));
    let mut card = read_card(&path);
    card.game.as_mut().unwrap().name = "Storm Salt".into();
    // Approve the changed card again, so that the failed check is the only reason to refuse.
    write_approved_card(&path, &card, &builtin_band().text.abbreviations);

    let stdout = build_refusal(&workshop.0);

    assert_eq!(
        stdout,
        format!("FAIL 30 {TAMPERED_CARD} game.name: matches a fictional name\n")
    );
    assert!(!workshop.0.join("slice").exists());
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
fn build_refuses_an_unsigned_card() {
    // Each edited card is approved again, so that the missing signature is the only fault.
    assert_edits_refused(&unsigned_edits(), reapproved);
}

#[test]
fn build_refuses_a_signed_card_without_approval_evidence() {
    assert_missing_sidecar_refused(TAMPERED_CARD);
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

    assert_card_refused(&workshop.0, MECHANICAL_REFUSAL);
    assert!(!workshop.0.join("slice").exists());
}

#[test]
fn build_refuses_missing_or_failed_approval_result() {
    assert_approval_damage_refused(TAMPERED_CARD);
}

#[test]
fn build_refuses_missing_or_failed_approval_result_for_a_primer() {
    assert_approval_damage_refused(TAMPERED_PRIMER);
}

#[test]
fn build_refuses_changed_card_after_approval() {
    // Each edited card keeps its signatures but is stored without new approval evidence.
    assert_edits_refused(&changed_card_edits(), rewritten);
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
    let mut card = read_card(&path);
    assert!(!card.prov.reviewed_by.is_empty());
    card.prov.reviewed_by.clear();
    fs::write(path, write_card(&card)).unwrap();

    assert_card_refused(&workshop.0, SIGNED_DIGEST_REFUSAL);
    assert!(!workshop.0.join("slice").exists());
}

#[test]
fn shared_approval_digest_fixture_matches() {
    let fixture = DigestFixture::load();
    for digest in [&fixture.card_digest, &fixture.signed_card_digest] {
        assert!(
            is_sha256_digest(digest),
            "{digest:?} is not a sha256 digest"
        );
    }
    for card in [&fixture.unsigned_card, &fixture.signed_card] {
        assert_skeleton_style_text(card);
    }
    let unsigned: Card = ron::from_str(&fixture.unsigned_card).unwrap();
    let signed: Card = ron::from_str(&fixture.signed_card).unwrap();
    assert_only_signature_values_differ(&fixture, &unsigned, &signed);
    assert_ne!(write_card(&signed), fixture.signed_card);

    // Blanking both signature values of either card gives the unsigned card's own bytes.
    assert_eq!(
        content_hash(fixture.unsigned_card.as_bytes()),
        fixture.card_digest
    );
    assert_eq!(
        content_hash(fixture.signed_card.as_bytes()),
        fixture.signed_card_digest
    );

    // The build recomputes both digests, so it accepts the signed card only if they match.
    let workshop = Workshop::with_only_card(&signed, &fixture.signed_card, &fixture.digests());
    build(&workshop.0);
    let pack = load_pack_dir(&workshop.0.join("slice"), false).unwrap();
    assert_eq!(pack.card(&signed.id), Some(&signed));

    let mismatches: Vec<_> = digest_refusals(&fixture, &signed)
        .iter()
        .filter_map(|refusal| digest_refusal_mismatch(refusal, &signed))
        .collect();
    assert_no_mismatches(&mismatches);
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
