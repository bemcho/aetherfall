//! Live Home as the game launches it, laid out on a screen that the pointer moves over, and Months
//! with an order open.

use af_cards::use_row::Area;
use af_home::{
    command::HomeAction,
    ids::BenchId,
    jobs::JobChoice,
    sim::HomeSim,
    testkit::{act_accepted, close, home, run_quietly_to_tick, to_covenant, with_purse},
    time::{Day, dawn_of},
};
use af_sim::{
    fixed::{Aether60, aether},
    ids::Faction,
};
use bevy::{prelude::*, ui_widgets::ButtonPlugin, window::PrimaryWindow};

use super::{driver::HomeGame, live_home_app};
use crate::{
    tests::Scratch,
    widgets::ui_fixtures::{add_ui_layout, load_theme_fonts, open_the_screen},
};

/// The app and its screen.
pub(super) fn table(scratch: &Scratch) -> (App, Entity) {
    let mut app = live_home_app(scratch, |app| {
        add_ui_layout(app);
        app.add_plugins(ButtonPlugin);
        open_the_screen(app);
    });
    load_theme_fonts(&mut app);
    settle(&mut app);
    let world = app.world_mut();
    let screen = world
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(world)
        .expect("one window");
    (app, screen)
}

/// A new panel is filled, laid out and placed over a few frames.
pub(super) fn settle(app: &mut App) {
    for _ in 0..4 {
        app.update();
    }
}

/// Puts the player into `sim`.
pub(super) fn stand(app: &mut App, sim: HomeSim) {
    app.world_mut().resource_mut::<HomeGame>().sim = sim;
    settle(app);
}

/// Just after the dawn of `day` in a Month whose lamp goes out on day 31.
pub(super) fn after_a_close_weighing(day: Day) -> HomeSim {
    let mut sim = home();
    to_covenant(&mut sim, Area::Science, close(Faction::Tidewardens));
    run_quietly_to_tick(&mut sim, dawn_of(day) + 1);
    sim
}

/// `sim` with the nets on Bench 2, and then a purse of `purse`.
pub(super) fn with_the_nets_begun(mut sim: HomeSim, purse: Aether60) -> HomeSim {
    put_to_work(&mut sim, BenchId(1), JobChoice::MendingNets);
    with_purse(&sim, purse)
}

pub(super) fn with_both_benches_at_work(sim: &HomeSim, purse: Aether60) -> HomeSim {
    let mut sim = with_purse(sim, aether(1_000));
    let storm_salt = JobChoice::Research {
        discovery: "PLA-2d".into(),
    };
    put_to_work(&mut sim, BenchId(0), storm_salt);
    with_the_nets_begun(sim, purse)
}

fn put_to_work(sim: &mut HomeSim, bench: BenchId, job: JobChoice) {
    act_accepted(sim, HomeAction::Assign { bench, job });
}

/// Day 21 with both Benches at work and the purse for a Garden shelf.
pub(super) fn a_shelf_to_place() -> HomeSim {
    with_both_benches_at_work(&after_a_close_weighing(21), aether(90))
}
