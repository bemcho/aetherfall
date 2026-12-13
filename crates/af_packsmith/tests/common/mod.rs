use std::{
    env, fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    process,
    sync::atomic::{AtomicUsize, Ordering},
};

use af_cards::{card::Card, pack::write_card, testkit::fixture_cards};

pub fn temp_workshop() -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = loop {
        let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = env::temp_dir().join(format!("af-packsmith-{}-{sequence}", process::id()));
        match fs::create_dir(&path) {
            Ok(()) => break path,
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(error) => panic!("{}: {error}", path.display()),
        }
    };
    let cards = root.join("cards-src/PLA");
    let candidates = root.join("candidates");
    let tables = root.join("tables");
    for dir in [&cards, &candidates, &tables] {
        fs::create_dir_all(dir).unwrap();
    }
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tables");
    for entry in fs::read_dir(fixtures).unwrap() {
        let entry = entry.unwrap();
        fs::copy(entry.path(), tables.join(entry.file_name())).unwrap();
    }

    let mut tsv = String::from(
        "id\tsource\ttitle\tauthors\tauthor_count\tbyline\tyear\tabstract\tlicence\tfields\n",
    );
    for card in fixture_cards() {
        let stem = card.id.replace(':', "_");
        fs::write(cards.join(format!("{stem}.ron")), write_card(&card)).unwrap();
        fs::write(cards.join(format!("{stem}.notes.md")), "state: approved\n").unwrap();
        tsv.push_str(&candidate_row(&card));
    }
    fs::write(candidates.join("fixture.tsv"), tsv).unwrap();
    root
}

/// The line of the workshop's candidates table that agrees with `card`.
pub fn candidate_row(card: &Card) -> String {
    let real = card.real.as_ref().unwrap();
    let fields = [
        card.id.as_str(),
        &card.prov.source,
        &real.title,
        &real.authors.join("; "),
        &real.author_count.to_string(),
        real.byline.as_deref().unwrap_or_default(),
        &real.year.to_string(),
        real.abstract_text.as_deref().unwrap_or_default(),
        card.prov.paper_licence_url.as_deref().unwrap_or_default(),
        "PLA",
    ];
    let mut row = String::new();
    for (index, field) in fields.into_iter().enumerate() {
        if index != 0 {
            row.push('\t');
        }
        if field.contains(['\t', '\r', '\n', '"']) {
            row.push('"');
            row.push_str(&field.replace('"', "\"\""));
            row.push('"');
        } else {
            row.push_str(field);
        }
    }
    row.push('\n');
    row
}
