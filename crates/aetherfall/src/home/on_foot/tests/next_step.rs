//! The key of the hint line on foot.

use af_home::next_step::{NextStep, OpenOrder, next_step};

use super::*;
use crate::home::table_fixture::a_shelf_to_place;

#[test]
fn a_place_that_is_seen_from_above_is_refused_in_words() {
    let scratch = Scratch::new("foot-next-step");
    let (mut app, _) = trial(&scratch);
    begin(&mut app);
    let sim = a_shelf_to_place();
    let NextStep::LetTimeRun {
        open: Some(OpenOrder::PlaceShelf { .. }),
        ..
    } = next_step(&sim)
    else {
        panic!("{:?}", next_step(&sim));
    };
    let mut game = app.world_mut().resource_mut::<HomeGame>();
    (game.sim, game.speed) = (sim, HomeSpeed::Paused);
    updates(&mut app, 4);

    tap(&mut app, KeyCode::KeyN);

    let words = "End the walk first (G), then look at it from above.";
    assert!(says(&mut app, words));
    assert!(app.world().contains_resource::<OnFoot>());
}
