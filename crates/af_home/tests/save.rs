//! The one save file (M13 Task 7, HA 3.16): it reloads to the same hash, holds every V2 field,
//! is written whole, and refuses saves of another format, game or data.

use af_cards::use_row::Area;
use af_home::{
    command::{HomeAction, Prompt},
    data::HomeData,
    save::{SaveFile, read_save, save_text, write_save},
    sim::HomeSim,
    testkit,
    time::{TICKS_PER_DAY, dawn_of, dusk_of},
    trace::run_to_block,
};
use std::path::{Path, PathBuf};

/// An empty scratch folder path for `test` under the system's temporary folder. The folder is
/// removed, not created, so the first write proves that saving creates it.
fn scratch(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("aetherfall-af_home-save-{test}"));
    if dir.exists() {
        std::fs::remove_dir_all(&dir).unwrap();
    }
    dir
}

fn reload(sim: &HomeSim, dir: &Path) -> HomeSim {
    let path = dir.join("save.ron");
    write_save(&path, &sim.save()).unwrap();
    HomeSim::from_save(
        HomeData::builtin().unwrap(),
        read_save(&path).unwrap(),
        None,
    )
    .unwrap()
}

/// The message `from_save` refuses `save` with.
fn refusal(data: HomeData, save: SaveFile) -> String {
    HomeSim::from_save(data, save, None)
        .err()
        .expect("the save is refused")
        .message
}

/// An independent copy of `sim`, standing at the same tick and state.
fn copy(sim: &HomeSim) -> HomeSim {
    testkit::from_state(
        sim.data().clone(),
        sim.setup().clone(),
        testkit::state_of(sim),
    )
}

fn act_accepted(sim: &mut HomeSim, action: HomeAction) {
    let events = testkit::act(sim, action);
    assert_eq!(testkit::refusal(&events), None);
}

/// A home at each open prompt: the Start card opened at tick 0, the Tender card the tick after
/// the dusk of day 10, the Call at the dawn of day 15, the gate's AwaitResult, and the Say
/// after the Weighing is recorded.
fn five_stops() -> Vec<HomeSim> {
    let mut start = testkit::home();
    start.step(&[]);
    assert_eq!(start.ledger().prompts, [Prompt::StartCard]);

    let mut sim = testkit::home();
    testkit::start_day1(&mut sim);
    testkit::run_to_tick(&mut sim, dusk_of(10) + 1);
    assert!(sim.ledger().prompts.contains(&Prompt::Tender));
    let tender = copy(&sim);

    act_accepted(&mut sim, HomeAction::FileTender { area: Area::People });
    run_to_block(&mut sim, TICKS_PER_DAY * 5);
    assert!(sim.ledger().prompts.contains(&Prompt::Call) && sim.blocked());
    let call = copy(&sim);

    act_accepted(&mut sim, HomeAction::GoToWeighing);
    run_to_block(&mut sim, TICKS_PER_DAY);
    assert_eq!(sim.ledger().prompts, [Prompt::AwaitResult]);
    let gate = copy(&sim);

    act_accepted(&mut sim, HomeAction::RecordWeighing(testkit::report_a()));
    assert!(sim.ledger().prompts.contains(&Prompt::Say) && sim.blocked());

    vec![start, tender, call, gate, sim]
}

#[test]
fn a_saved_and_loaded_home_has_the_same_hash() {
    let mut sim = testkit::home();
    testkit::start_day1(&mut sim);
    testkit::run_to_tick(&mut sim, dawn_of(3) + 77);
    let back = reload(&sim, &scratch("same_hash"));
    assert_eq!(
        (back.tick(), back.state_hash()),
        (sim.tick(), sim.state_hash())
    );
}

#[test]
fn a_save_at_each_open_prompt_reloads_to_the_same_hash_and_prompt() {
    for mut sim in five_stops() {
        let mut back = reload(&sim, &scratch("prompts"));
        assert_eq!(back.ledger().prompts, sim.ledger().prompts);
        assert_eq!(
            (back.blocked(), back.state_hash()),
            (sim.blocked(), sim.state_hash())
        );
        sim.step(&[]);
        back.step(&[]);
        assert_eq!(back.state_hash(), sim.state_hash());
    }
}

#[test]
fn the_save_holds_every_v2_field() {
    let mut sim = testkit::home();
    testkit::to_gate(&mut sim, Area::People);
    testkit::act(&mut sim, HomeAction::RecordWeighing(testkit::report_a()));
    let path = scratch("fields").join("s.ron");
    write_save(&path, &sim.save()).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    for key in [
        "discoveries",
        "projects",
        "tenders",
        "weighing",
        "covenant",
        "marks",
        "echo",
        "measures",
        "trust",
        "dissents",
        "notes",
        "day",
        "tally_line",
    ] {
        assert!(text.contains(&format!("{key}:")), "save lacks {key}");
    }
    let l = read_save(&path).unwrap().state.ledger;
    assert_eq!((l.discoveries.len(), l.tenders.len(), l.day), (7, 2, 16));
    assert!(
        l.weighing.is_some()
            && l.covenant.is_some()
            && l.tally_line.is_some()
            && l.marks.contains("Open Almanac")
    );
}

#[test]
fn a_save_from_other_data_is_refused_naming_both_hashes() {
    let sim = testkit::home();
    let mut save = sim.save();
    save.data_hash ^= 1;
    let data = HomeData::builtin().unwrap();
    let e = refusal(data.clone(), save.clone());
    assert!(
        e.contains(&format!("{:016x}", save.data_hash))
            && e.contains(&format!("{:016x}", data.hash())),
        "{e}"
    );
}

#[test]
fn a_save_of_another_format_or_game_is_refused() {
    let sim = testkit::home();
    let data = HomeData::builtin().unwrap();

    let mut other_format = sim.save();
    other_format.format = 2;
    let e = refusal(data.clone(), other_format);
    assert!(e.contains("save format 2"), "{e}");

    let mut other_game = sim.save();
    other_game.game = "other".into();
    let e = refusal(data, other_game);
    assert!(e.contains("other"), "{e}");
}

#[test]
fn writing_twice_replaces_the_file_whole_and_leaves_no_temporary_file() {
    let dir = scratch("twice");
    let path = dir.join("save.ron");
    let mut sim = testkit::home();
    write_save(&path, &sim.save()).unwrap();
    testkit::dismiss_start_card(&mut sim);
    testkit::act_nothing(&mut sim);
    write_save(&path, &sim.save()).unwrap();
    assert_eq!(read_save(&path).unwrap(), sim.save());
    let names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    // Neither save.ron.tmp nor save.tmp is left.
    assert_eq!(names, vec!["save.ron".to_string()]);
}

#[test]
fn the_save_text_is_the_same_for_the_same_state() {
    let mut sim = testkit::home();
    testkit::start_day1(&mut sim);
    testkit::run_to_tick(&mut sim, dawn_of(2) + 5);
    let text = save_text(&sim.save());
    assert_eq!(save_text(&sim.save()), text);
    let back = reload(&sim, &scratch("same_text"));
    assert_eq!(save_text(&back.save()), text);
}

#[test]
fn a_missing_or_truncated_save_names_its_path() {
    let dir = scratch("unreadable");
    let missing = dir.join("missing.ron");
    let e = read_save(&missing).unwrap_err();
    assert!(e.contains(&missing.display().to_string()), "{e}");

    let truncated = dir.join("truncated.ron");
    write_save(&truncated, &testkit::home().save()).unwrap();
    let text = std::fs::read(&truncated).unwrap();
    std::fs::write(&truncated, &text[..40]).unwrap();
    let e = read_save(&truncated).unwrap_err();
    assert!(e.contains(&truncated.display().to_string()), "{e}");
}
