mod common;

use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn check_workshop(workshop: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_packsmith"))
        .current_dir(workshop)
        .args([
            "check",
            "cards-src",
            "--data",
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"),
        ])
        .output()
        .unwrap()
}

#[test]
fn check_on_the_fixture_workshop_passes() {
    let workshop = common::temp_workshop();
    let output = check_workshop(&workshop);
    fs::remove_dir_all(workshop).unwrap();
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "checked 11 cards: 11 pass, 0 fail\n"
    );
}

#[test]
fn an_unknown_flag_exits_2_and_names_it() {
    let output = Command::new(env!("CARGO_BIN_EXE_packsmith"))
        .args(["check", ".", "--colour"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("--colour"));
}

#[test]
fn schema_failures_exit_1_in_path_order_and_skip_rejected_cards() {
    let workshop = common::temp_workshop();
    let cards = workshop.join("cards-src/PLA");
    for name in [
        "arxiv_fixture.02.ron",
        "arxiv_fixture.01.ron",
        "rejected/ignored.ron",
    ] {
        let path = cards.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "\u{feff}").unwrap();
    }
    let output = check_workshop(&workshop);
    fs::remove_dir_all(workshop).unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty());
    let stdout = String::from_utf8(output.stdout).unwrap();
    let lines: Vec<_> = stdout.lines().collect();
    assert_eq!(lines.len(), 3, "{stdout}");
    assert!(lines[0].starts_with("FAIL 1 arxiv_fixture.01.ron file:"));
    assert!(lines[1].starts_with("FAIL 1 arxiv_fixture.02.ron file:"));
    assert_eq!(lines[2], "checked 11 cards: 9 pass, 2 fail");
}
