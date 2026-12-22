//! F2 shows and hides all six district blocks and their labels, including the Stillworks.
//! They start hidden, as no district is built yet. The choice lives in a resource so it survives
//! F3 and the F9 trip.
//!
//! Like `ui_toggle`'s windows, a part hidden here has the visibility its own code gives it until
//! the hide after layout: the Table labels' `project_anchors` sets theirs just before layout, so
//! the hide comes after it and before visibility propagates, and no label flashes for a frame.

use bevy::{camera::visibility::VisibilitySystems, prelude::*, ui::UiSystems};
use gt_settings::{Dialog, SettingsSystems, settings_closed};

use super::scene::{SilhouetteLabel, SilhouetteView};
use crate::{AppState, pause::pause_closed};

/// Whether the blocks are wanted: hidden until F2 asks for them.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum DistrictBlocks {
    Shown,
    #[default]
    Hidden,
}

impl DistrictBlocks {
    fn toggled(self) -> Self {
        match self {
            Self::Shown => Self::Hidden,
            Self::Hidden => Self::Shown,
        }
    }
}

/// The visibility a district block or label had before this module hid it.
#[derive(Component)]
struct HiddenByDistricts {
    had: Visibility,
}

pub(super) fn add_districts(app: &mut App) {
    app.init_resource::<DistrictBlocks>()
        .add_systems(
            PreUpdate,
            (
                toggle_on_f2
                    .run_if(pause_closed)
                    .run_if(settings_closed())
                    .run_if(not(any_with_component::<Dialog>)),
                give_back_visibility,
            )
                .chain()
                .after(SettingsSystems::Actions)
                .run_if(in_state(AppState::Home)),
        )
        .add_systems(
            PostUpdate,
            hide_district_parts
                // The Table labels' `project_anchors` sets their visibility just before layout.
                .after(UiSystems::Layout)
                .before(VisibilitySystems::VisibilityPropagate)
                .run_if(in_state(AppState::Home))
                .run_if(resource_equals(DistrictBlocks::Hidden)),
        );
}

fn toggle_on_f2(keys: Res<ButtonInput<KeyCode>>, mut blocks: ResMut<DistrictBlocks>) {
    if keys.just_pressed(KeyCode::F2) {
        *blocks = blocks.toggled();
        info!("District blocks: {:?}", *blocks);
    }
}

fn give_back_visibility(
    mut commands: Commands,
    mut hidden: Query<(Entity, &mut Visibility, &HiddenByDistricts)>,
) {
    for (part, mut visibility, hidden) in &mut hidden {
        *visibility = hidden.had;
        commands.entity(part).remove::<HiddenByDistricts>();
    }
}

/// A district block or label that has yet to be hidden this frame.
type DistrictPartNotHiddenYet = (
    Or<(With<SilhouetteView>, With<SilhouetteLabel>)>,
    Without<HiddenByDistricts>,
);

/// Runs on every frame, so a part that switches itself on is caught before it is drawn. A part
/// already hidden for its own reasons is left alone.
fn hide_district_parts(
    mut commands: Commands,
    mut parts: Query<(Entity, &mut Visibility), DistrictPartNotHiddenYet>,
) {
    for (part, mut visibility) in &mut parts {
        if *visibility != Visibility::Hidden {
            commands
                .entity(part)
                .insert(HiddenByDistricts { had: *visibility });
            *visibility = Visibility::Hidden;
        }
    }
}

#[cfg(test)]
mod tests {
    use bevy::{input::ButtonState, state::app::StatesPlugin};
    use gt_settings::{OpenSettings, SettingsOpen};

    use super::*;
    use crate::{
        home::{
            LIVE_TO_BATTLE, PREVIEW_TO_HOME, TO_BATTLE, live_home_app, live_home_playtest_app,
            scene::{TableDeck, TableGeometry},
            tests::{add_headless_visibility, run, settled, shut_gates},
        },
        pause::MatchPhase,
        tests::{Scratch, key, launch_app_with, tap},
        widgets::WorldAnchor,
    };

    /// Stands in for the Table labels' `project_anchors`, which sets each label's visibility
    /// every frame just before layout.
    fn switch_labels_on(mut labels: Query<&mut Visibility, With<SilhouetteLabel>>) {
        for mut visibility in &mut labels {
            *visibility = Visibility::Inherited;
        }
    }

    /// Home with the districts' registration alone and all six labels in view.
    fn districts_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .init_state::<AppState>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(
                PostUpdate,
                switch_labels_on
                    .before(UiSystems::Layout)
                    .before(VisibilitySystems::VisibilityPropagate),
            );
        add_districts(&mut app);
        for index in 0..6u8 {
            app.world_mut()
                .spawn((SilhouetteView(index), Visibility::Inherited));
            app.world_mut()
                .spawn((SilhouetteLabel(index), Visibility::Inherited));
        }
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::Home);
        app.update();
        app
    }

    fn press_f2(app: &mut App) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::F2);
        app.update();
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release(KeyCode::F2);
        keys.clear();
        app.update();
    }

    fn visibilities<P: Component>(app: &mut App) -> Vec<Visibility> {
        let world = app.world_mut();
        world
            .query_filtered::<&Visibility, With<P>>()
            .iter(world)
            .copied()
            .collect()
    }

    #[test]
    fn all_six_blocks_and_labels_start_hidden() {
        let mut app = districts_app();
        assert_eq!(
            visibilities::<SilhouetteView>(&mut app),
            [Visibility::Hidden; 6]
        );
        assert_eq!(
            visibilities::<SilhouetteLabel>(&mut app),
            [Visibility::Hidden; 6]
        );
    }

    #[test]
    fn f2_shows_them_each_as_it_was() {
        let mut app = districts_app();
        press_f2(&mut app);
        for shown in [
            visibilities::<SilhouetteView>(&mut app),
            visibilities::<SilhouetteLabel>(&mut app),
        ] {
            assert_eq!(
                shown,
                [Visibility::Inherited; 6],
                "without the give-back every part stays hidden for good"
            );
        }
        assert_eq!(
            *app.world().resource::<DistrictBlocks>(),
            DistrictBlocks::Shown
        );
    }

    #[test]
    fn f2_again_hides_all_six_blocks_and_labels() {
        let mut app = districts_app();
        press_f2(&mut app);
        press_f2(&mut app);
        assert_eq!(
            visibilities::<SilhouetteView>(&mut app),
            [Visibility::Hidden; 6]
        );
        assert_eq!(
            visibilities::<SilhouetteLabel>(&mut app),
            [Visibility::Hidden; 6]
        );
    }

    #[test]
    fn a_label_stays_hidden_after_project_anchors_ran() {
        let mut app = districts_app();
        for frame in 0..3 {
            app.update();
            assert_eq!(
                visibilities::<SilhouetteLabel>(&mut app),
                [Visibility::Hidden; 6],
                "frame {frame}: a hide before layout would leave the labels the anchors switch on \
                 drawn"
            );
        }
    }

    #[test]
    fn a_part_hidden_for_its_own_reasons_is_not_touched() {
        let mut app = districts_app();
        let off_screen = app
            .world_mut()
            .spawn((SilhouetteView(7), Visibility::Hidden))
            .id();
        app.update();
        assert!(
            app.world().get::<HiddenByDistricts>(off_screen).is_none(),
            "without the check each off-screen label would be marked and freed again every frame"
        );
    }

    /// Puts `switch_labels_on` where `project_anchors` stands in the game: before the hide.
    fn add_anchor_stand_in(app: &mut App) {
        app.add_systems(
            PostUpdate,
            switch_labels_on
                .after(UiSystems::Layout)
                .before(hide_district_parts)
                .before(VisibilitySystems::VisibilityPropagate),
        );
    }

    fn run_to_the_first_frame_with_blocks(app: &mut App) {
        for _ in 0..10 {
            if !visibilities::<SilhouetteView>(app).is_empty() {
                return;
            }
            app.update();
        }
        panic!("the Table never stood");
    }

    /// What the frame would draw: each `P`'s visibility after propagation.
    fn drawn<P: Component>(app: &mut App) -> Vec<bool> {
        let world = app.world_mut();
        world
            .query_filtered::<&InheritedVisibility, With<P>>()
            .iter(world)
            .map(|visibility| visibility.get())
            .collect()
    }

    fn assert_no_district_is_drawn(app: &mut App, when: &str) {
        // Without propagation every part would read as not drawn.
        assert_eq!(drawn::<TableGeometry>(app), [true], "{when}");
        assert_eq!(drawn::<SilhouetteView>(app), [false; 6], "{when}");
        assert_eq!(drawn::<SilhouetteLabel>(app), [false; 6], "{when}");
    }

    fn add_first_frame_probes(app: &mut App) {
        add_headless_visibility(app);
        add_anchor_stand_in(app);
    }

    #[test]
    fn no_district_is_drawn_in_the_first_frame_of_live_home() {
        let scratch = Scratch::new("districts-first-frame-live");
        let mut app = live_home_app(&scratch, add_first_frame_probes);
        run_to_the_first_frame_with_blocks(&mut app);
        assert_no_district_is_drawn(&mut app, "live Home");
    }

    #[test]
    fn no_district_is_drawn_in_the_first_frame_of_rock_city_or_after_the_battle() {
        let scratch = Scratch::new("districts-first-frame-rock-city");
        let mut app = launch_app_with(&scratch, &["--rock-city"], add_first_frame_probes);
        run_to_the_first_frame_with_blocks(&mut app);
        assert_no_district_is_drawn(&mut app, "--rock-city");

        tap(&mut app, KeyCode::F9);
        assert!(visibilities::<SilhouetteView>(&mut app).is_empty());
        key(&mut app, KeyCode::F9, ButtonState::Pressed);
        run_to_the_first_frame_with_blocks(&mut app);
        assert_no_district_is_drawn(&mut app, "back from the battle");
    }

    #[test]
    fn rock_city_keeps_six_district_pairs_while_the_old_deck_stays_hidden() {
        // Model concealment by the scene's own tags, so a district tagged like the deck fails.
        fn hide_deck(mut parts: Query<&mut Visibility, With<TableDeck>>) {
            for mut visibility in &mut parts {
                *visibility = Visibility::Hidden;
            }
        }

        let scratch = Scratch::new("districts-new-city");
        let mut app = launch_app_with(&scratch, &["--rock-city"], add_headless_visibility);
        // Use the real Table and F2 systems without a streaming source or a viewport.
        app.add_systems(
            PostUpdate,
            (switch_labels_on, hide_deck)
                .chain()
                .after(UiSystems::Layout)
                .before(hide_district_parts)
                .before(VisibilitySystems::VisibilityPropagate),
        );
        run(&mut app, 3);

        let check = |app: &mut App, shown: bool, when: &str| {
            assert_blocks(app, shown, when);
            let expected = if shown {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            assert_eq!(
                visibilities::<SilhouetteLabel>(app),
                [expected; 6],
                "{when}"
            );
            assert_eq!(
                visibilities::<TableDeck>(app),
                [Visibility::Hidden],
                "{when}"
            );
        };
        check(&mut app, false, "legacy scenery hidden");
        tap(&mut app, KeyCode::F2);
        check(&mut app, true, "F2 on");
        tap(&mut app, KeyCode::F2);
        check(&mut app, false, "F2 off");
    }

    fn assert_blocks(app: &mut App, shown: bool, when: &str) {
        let world = app.world_mut();
        let mut blocks = Vec::new();
        for (block, visibility) in world.query::<(&SilhouetteView, &Visibility)>().iter(world) {
            blocks.push(block.0);
            assert_eq!(*visibility == Visibility::Hidden, !shown, "{when}");
        }
        blocks.sort_unstable();
        assert_eq!(blocks, [0, 1, 2, 3, 4, 5], "{when}");

        // Projection can hide an off-screen label, but the city must leave its anchor in place.
        let mut labels = Vec::new();
        for (label, visibility, anchored) in world
            .query::<(&SilhouetteLabel, &Visibility, Has<WorldAnchor>)>()
            .iter(world)
        {
            labels.push(label.0);
            assert!(anchored, "{when}");
            if !shown {
                assert_eq!(*visibility, Visibility::Hidden, "{when}");
            }
        }
        labels.sort_unstable();
        assert_eq!(labels, blocks, "{when}");
    }

    #[test]
    fn the_choice_survives_the_f3_preview() {
        let scratch = Scratch::new("districts-f3");
        let mut app = settled(live_home_playtest_app(&scratch, add_headless_visibility));
        assert_blocks(&mut app, false, "live Home starts with the blocks hidden");
        tap(&mut app, KeyCode::F3);
        run(&mut app, 3);
        assert_blocks(&mut app, false, "the F3 preview starts without them");
        tap(&mut app, KeyCode::F3);
        run(&mut app, 3);

        tap(&mut app, KeyCode::F2);
        assert_blocks(&mut app, true, "after F2 in live Home");
        tap(&mut app, KeyCode::F3);
        run(&mut app, 3);
        assert_blocks(&mut app, true, "in the F3 preview");
        tap(&mut app, KeyCode::F3);
        run(&mut app, 3);
        assert_blocks(&mut app, true, "back in live Home");

        tap(&mut app, KeyCode::F2);
        tap(&mut app, KeyCode::F3);
        run(&mut app, 3);
        assert_blocks(
            &mut app,
            false,
            "F2 in live Home takes them from the preview too",
        );
    }

    #[test]
    fn the_choice_survives_the_f9_trip_and_works_in_the_rock_city_view() {
        let scratch = Scratch::new("districts-f9");
        let mut app = launch_app_with(&scratch, &["--rock-city"], add_headless_visibility);
        run(&mut app, 3);
        assert_blocks(&mut app, false, "--rock-city starts with the blocks hidden");

        tap(&mut app, KeyCode::F2);
        assert_blocks(&mut app, true, "after F2 in the Rock City view");
        tap(&mut app, KeyCode::F9);
        assert!(visibilities::<SilhouetteView>(&mut app).is_empty());
        assert!(visibilities::<SilhouetteLabel>(&mut app).is_empty());
        tap(&mut app, KeyCode::F9);
        run(&mut app, 3);
        assert_blocks(&mut app, true, "after the trip into battle and back");
        tap(&mut app, KeyCode::F2);
        assert_blocks(
            &mut app,
            false,
            "F2 hides one pair per district after reentry",
        );
    }

    /// F2 does nothing while `gates` are the shut ones: each leg names what it proves.
    fn assert_f2_does_nothing(app: &mut App, gates: &[&str]) {
        assert_eq!(shut_gates(app), gates);
        tap(app, KeyCode::F2);
        assert_eq!(
            *app.world().resource::<DistrictBlocks>(),
            DistrictBlocks::Hidden,
            "{gates:?}"
        );
        assert_blocks(app, false, &format!("{gates:?}"));
    }

    #[test]
    fn f2_does_nothing_while_a_dialog_pause_or_settings_is_open() {
        let scratch = Scratch::new("districts-modals");
        let mut app = settled(launch_app_with(
            &scratch,
            &["--rock-city"],
            add_headless_visibility,
        ));

        // Only the dialog gate is shut: no Pause menu, no Settings.
        let dialog = app.world_mut().spawn(Dialog::default()).id();
        assert_f2_does_nothing(&mut app, &["dialog"]);
        app.world_mut().despawn(dialog);

        // The Pause menu is itself a `Dialog` (`pause.rs:72`), so this leg shuts the Pause gate and
        // the dialog gate together; the gt_settings menu cannot be opened without its dialog.
        app.world_mut()
            .resource_mut::<NextState<MatchPhase>>()
            .set(MatchPhase::PauseMenu);
        app.update();
        assert_f2_does_nothing(&mut app, &["dialog", "pause"]);
        app.world_mut()
            .resource_mut::<NextState<MatchPhase>>()
            .set(MatchPhase::Running);
        app.update();

        // The Settings screen is no `Dialog`: only the Settings gate is shut.
        app.world_mut().write_message(OpenSettings);
        app.update();
        assert!(app.world().contains_resource::<SettingsOpen>());
        assert_f2_does_nothing(&mut app, &["settings"]);
    }

    #[test]
    fn every_hint_line_names_f2_and_keeps_its_keys_in_order() {
        for hint in [TO_BATTLE, LIVE_TO_BATTLE, PREVIEW_TO_HOME] {
            assert!(hint.contains("F2 Districts"), "{hint}");
            for line in hint.lines() {
                let numbers: Vec<u8> = line
                    .split(" · ")
                    .filter_map(|entry| entry.strip_prefix('F')?.split(' ').next()?.parse().ok())
                    .collect();
                assert!(numbers.is_sorted(), "{line}");
            }
        }
    }
}
