//! The order of Home's rows on the Settings screen's Game tab. `gt_settings` shows rows in the
//! order they are registered, so each row's own module registers it at `Startup` in its place
//! here. The real waterfall's row is not one of them: it is registered after `Startup`, only where
//! the city has its maps (`art/waterfall/setting.rs`), and so stands below them all.

use bevy::prelude::*;

use crate::graphics::RegisterSkipHiddenRow;

/// A row's place on the Game tab, top to bottom.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(in crate::home) enum GameTabRow {
    GoldenLight,
    SunShadows,
    Clouds,
    Gardens,
    WorkshopSteam,
    CityStone,
    NewsSources,
    NewsSwitch,
    /// This and the rows below it were each added at the end, so that no row that a walk clicks
    /// by its place moves.
    Tooltips,
    LeafShadows,
    SkipHidden,
    FogLightning,
    DeepJoints,
    CityClouds,
    StoneGrain,
    LanternLight,
    NextStep,
}

/// Puts the places in their order. Call it once for an app.
pub(super) fn set_the_order(app: &mut App) {
    app.configure_sets(
        Startup,
        (
            GameTabRow::GoldenLight,
            GameTabRow::SunShadows,
            GameTabRow::Clouds,
            GameTabRow::Gardens,
            GameTabRow::WorkshopSteam,
            GameTabRow::CityStone,
            GameTabRow::NewsSources,
            GameTabRow::NewsSwitch,
            GameTabRow::Tooltips,
            GameTabRow::LeafShadows,
            GameTabRow::SkipHidden,
            GameTabRow::FogLightning,
            GameTabRow::DeepJoints,
            GameTabRow::CityClouds,
            GameTabRow::StoneGrain,
            GameTabRow::LanternLight,
            GameTabRow::NextStep,
        )
            .chain(),
    )
    // That row's module stands outside Home and cannot name its place itself.
    .configure_sets(
        Startup,
        RegisterSkipHiddenRow.in_set(GameTabRow::SkipHidden),
    );
}

#[cfg(test)]
pub(in crate::home) mod fixtures {
    use bevy::prelude::*;
    use gt_settings::OpenSettings;

    use crate::ui_feedback::fixtures::ui_tap;

    /// The tabs of the Settings screen: Display, Audio, Graphics, Controls, then Game.
    const SETTINGS_TAB_COUNT: usize = 5;

    fn has_text(app: &mut App, line: &str) -> bool {
        let world = app.world_mut();
        world
            .query::<&Text>()
            .iter(world)
            .any(|text| text.0 == line)
    }

    /// Opens Settings and taps the tabs until the row labelled `row_label` shows.
    pub(in crate::home) fn open_the_tab_with(app: &mut App, row_label: &str) {
        app.world_mut().write_message(OpenSettings);
        app.update();
        for _ in 0..=SETTINGS_TAB_COUNT {
            if has_text(app, row_label) {
                return;
            }
            ui_tap(app, KeyCode::Tab);
        }
        panic!("no tab showed {row_label:?}");
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        home::{
            live_home_app,
            row_conditions::fixtures::{choice_value, row_holding, subtree_has_text, text_entity},
            tests::add_headless_visibility,
        },
        tests::Scratch,
    };

    use super::{fixtures::open_the_tab_with, *};

    fn children_of(world: &World, node: Entity) -> impl Iterator<Item = Entity> {
        world.get::<Children>(node).into_iter().flatten().copied()
    }

    /// Whether the node holds a value's two arrows, at any depth: a choice row, or a node above
    /// one.
    fn holds_arrows(world: &World, node: Entity) -> bool {
        children_of(world, node)
            .any(|child| subtree_has_text(world, child, "<") && subtree_has_text(world, child, ">"))
    }

    fn first_line(world: &World, node: Entity) -> Option<String> {
        world
            .get::<Text>(node)
            .map(|text| text.0.clone())
            .filter(|line| !line.is_empty())
            .or_else(|| children_of(world, node).find_map(|child| first_line(world, child)))
    }

    /// The labels of the choice rows under `node`, top to bottom.
    fn collect_row_labels(world: &World, node: Entity, labels: &mut Vec<String>) {
        let is_above_rows = children_of(world, node).any(|child| holds_arrows(world, child));
        if holds_arrows(world, node) && !is_above_rows {
            labels.extend(first_line(world, node));
            return;
        }
        for child in children_of(world, node) {
            collect_row_labels(world, child, labels);
        }
    }

    /// Every row of the open tab, by its label, as the screen lays them out.
    fn row_labels(app: &mut App) -> Vec<String> {
        let world = app.world_mut();
        let mut root = text_entity(world, "Apply");
        while let Some(parent) = world.get::<ChildOf>(root) {
            root = parent.parent();
        }
        let mut labels = Vec::new();
        collect_row_labels(world, root, &mut labels);
        labels
    }

    fn value_of(app: &mut App, row_label: &str) -> String {
        let row = row_holding(app, row_label);
        choice_value(app.world(), row)
    }

    #[test]
    fn the_game_tab_lists_its_rows_in_the_stated_order() {
        let scratch = Scratch::new("game-tab-order");
        let mut app = live_home_app(&scratch, |_| {});

        open_the_tab_with(&mut app, "Golden light in Home");

        assert_eq!(
            row_labels(&mut app),
            [
                "Golden light in Home",
                "Sun shadows",
                "Clouds",
                "Gardens",
                "Workshop steam",
                "City stone",
                "Science news sources",
                "Science news from the web",
                "Tooltips",
                "Leaf shadows",
                "Skip hidden things",
                "Lightning in the fog",
                "Deep stone joints",
                "Clouds over the city",
                "Fine stone grain",
                "Lantern light",
                "Next step",
                #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
                "Climbing",
            ]
        );
    }

    #[test]
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    fn climbing_starts_automatic_and_remembers_manual_after_restart() {
        let scratch = Scratch::new("climbing-choice");
        let mut app = live_home_app(&scratch, |_| {});
        open_the_tab_with(&mut app, "Climbing");
        assert_eq!(value_of(&mut app, "Climbing"), "Automatic");
        app.world_mut().write_message(gt_settings::SetGameValue {
            key: "climbing".into(),
            value: "manual".into(),
        });
        app.update();
        drop(app);
        let mut again = live_home_app(&scratch, |_| {});
        open_the_tab_with(&mut again, "Climbing");
        assert_eq!(value_of(&mut again, "Climbing"), "Manual");
    }

    #[test]
    fn the_graphics_tab_names_the_active_gpu_preset_after_antialiasing() {
        let scratch = Scratch::new("graphics-tab-order");
        let mut app = live_home_app(&scratch, |_| {});

        open_the_tab_with(&mut app, "Render scale");

        assert_eq!(
            row_labels(&mut app),
            [
                "Preset",
                "Render scale",
                "Antialiasing",
                "GPU preset (16 GB)"
            ]
        );
        assert_eq!(value_of(&mut app, "GPU preset (16 GB)"), "Auto");
    }

    #[test]
    fn a_saved_gpu_preset_takes_effect_only_on_the_next_launch() {
        use crate::{graphics::StartupGraphics, ui_feedback::fixtures::ui_tap};
        let scratch = Scratch::new("graphics-memory-restart");
        let settings = scratch.0.join("settings.txt");
        std::fs::write(&settings, "game.clouds = high\n").unwrap();
        let mut app = live_home_app(&scratch, add_headless_visibility);
        open_the_tab_with(&mut app, "Render scale");
        for key in [
            KeyCode::ArrowDown,
            KeyCode::ArrowDown,
            KeyCode::ArrowDown,
            KeyCode::ArrowRight,
            KeyCode::ArrowDown,
            KeyCode::Enter,
        ] {
            ui_tap(&mut app, key);
        }
        let saved = std::fs::read_to_string(settings).unwrap();
        assert!(
            saved.lines().any(|line| line == "game.gfx_memory = 4"),
            "{saved}"
        );
        assert!(saved.lines().any(|line| line == "game.clouds = high"));
        assert!(!saved.contains("game.gardens"));
        assert_eq!(
            *app.world().resource::<StartupGraphics>(),
            StartupGraphics::Full
        );
        drop(app);

        let mut app = live_home_app(&scratch, add_headless_visibility);
        assert_eq!(
            *app.world().resource::<StartupGraphics>(),
            StartupGraphics::Minimum
        );
        open_the_tab_with(&mut app, "Render scale");
        assert_eq!(value_of(&mut app, "GPU preset (4 GB)"), "4 GB");
    }

    #[test]
    fn a_larger_saved_preset_shows_the_smaller_active_budget_without_rewriting_it() {
        use crate::graphics::StartupGraphics;
        let scratch = Scratch::new("graphics-memory-limit");
        let settings = scratch.0.join("settings.txt");
        let requested = "game.gfx_memory = 12\n";
        std::fs::write(&settings, requested).unwrap();
        let mut app = live_home_app(&scratch, |app| {
            app.insert_resource(StartupGraphics::Compact);
        });
        open_the_tab_with(&mut app, "Render scale");
        assert_eq!(value_of(&mut app, "GPU preset (6 GB)"), "12 GB");
        assert_eq!(std::fs::read_to_string(settings).unwrap(), requested);
    }

    #[test]
    fn choices_stored_while_the_rows_were_on_graphics_show_on_the_game_tab() {
        let scratch = Scratch::new("game-tab-stored-choices");
        std::fs::write(
            scratch.0.join("settings.txt"),
            "game.gfx_home_look = on\ngame.gfx_city_stone = medium\n",
        )
        .expect("a settings file");
        let mut app = live_home_app(&scratch, add_headless_visibility);

        open_the_tab_with(&mut app, "Golden light in Home");

        assert_eq!(value_of(&mut app, "Golden light in Home"), "On");
        assert_eq!(value_of(&mut app, "City stone"), "Medium");
    }
}
