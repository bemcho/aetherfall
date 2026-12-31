//! Live Home as the game launches it, laid out on a screen that the pointer moves over.

use af_home::sim::HomeSim;
use bevy::{prelude::*, ui_widgets::ButtonPlugin, window::PrimaryWindow};

use super::{driver::HomeGame, live_home_app};
use crate::{
    tests::Scratch,
    widgets::ui_fixtures::{add_ui_layout, load_theme_fonts, open_the_screen},
};

/// The app and its screen.
pub(super) fn table(scratch: &Scratch) -> (App, Entity) {
    table_with(scratch, |_| {})
}

/// [`table`] with something in the app before the game builds itself.
pub(super) fn table_with(scratch: &Scratch, prepare: impl FnOnce(&mut App)) -> (App, Entity) {
    let mut app = live_home_app(scratch, |app| {
        add_ui_layout(app);
        app.add_plugins(ButtonPlugin);
        open_the_screen(app);
        prepare(app);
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
