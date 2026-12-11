//! The public fall helpers, reached the way M3, M5 and the view reach them: by their module path.

use af_sim::{
    IslandId, SectionId, Sim,
    data::GameData,
    fall::{fall_payment, fall_step, guard_allows, keel_open, triggered},
    metres,
    trace::{MatchSetup, Scenario},
};

fn sim() -> Sim {
    let setup = MatchSetup {
        seed: 1,
        scenario: Scenario::default(),
    };
    Sim::new(GameData::builtin(), &setup).expect("the default scenario sets up")
}

#[test]
fn the_fall_helpers_are_public_at_af_sim_fall() {
    let s = sim();
    let (sections, anchors, pillars) = (s.sections(), s.anchors(), s.pillars());
    // From the start only the three door sections are refused.
    let refused: Vec<u8> = (0..14)
        .filter(|id| !guard_allows(SectionId(*id), sections, s.sockets(), s.bridge_pairs()))
        .collect();
    assert_eq!(refused, [5, 7, 12]);
    assert!(!triggered(&sections[2], anchors, pillars));
    assert!(keel_open(&s.islands()[1], sections, anchors)); // not a flagship
    assert!(!keel_open(&s.islands()[0], sections, anchors)); // Stillhold's Keel is closed
    assert_eq!(
        fall_payment(&s.islands()[6], anchors, &s.data().balance.fall),
        37
    );
    assert_eq!(
        fall_step(metres(650), 0, &s.data().balance.fall),
        (metres(650) - 245, 245)
    );
    assert_eq!(s.islands()[6].id, IslandId(6));
}
