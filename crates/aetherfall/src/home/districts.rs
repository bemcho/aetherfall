//! F2 shows and hides the five grey district blocks around Rock City and their name labels (owner
//! decision 2026-12-18: "they stay but toggled with f2"). They start shown, and the choice holds
//! across F3 and the F9 trip, because it lives in a resource and not on the entities Home builds
//! anew.
//!
//! The Stillworks block and its label are the old base's own: they carry [`OldCity`], belong to
//! the new city's hiding and are none of F2's business.
//!
//! Like `ui_toggle`'s windows, a part hidden here has the visibility its own code gives it until
//! the hide after layout: the Table labels' `project_anchors` sets theirs just before layout, so
//! the hide comes after it and before visibility propagates, and no label flashes for a frame.

use bevy::{camera::visibility::VisibilitySystems, prelude::*, ui::UiSystems};
use gt_settings::{Dialog, SettingsSystems, settings_closed};

use super::{
    OldCity,
    scene::{SilhouetteLabel, SilhouetteView},
};
use crate::{AppState, pause::pause_closed};

/// What the last F2 press asked for.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum DistrictBlocks {
    #[default]
    Shown,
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

/// The visibility a district block or label had before F2 hid it.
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

/// A block or a label of the five districts, which the new city does not hide with the old base.
type DistrictPartNotHiddenYet = (
    Or<(With<SilhouetteView>, With<SilhouetteLabel>)>,
    Without<OldCity>,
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
    use std::time::Duration;

    use bevy::{state::app::StatesPlugin, time::TimeUpdateStrategy};
    use gt_settings::{OpenSettings, SettingsOpen};

    use super::*;
    use crate::{
        home::{LIVE_TO_BATTLE, PREVIEW_TO_HOME, TO_BATTLE, live_home_app},
        pause::MatchPhase,
        tests::{Scratch, launch_app_with, tap},
    };

    /// Stands in for the Table labels' `project_anchors`, which sets each label's visibility
    /// every frame just before layout.
    fn switch_labels_on(mut labels: Query<&mut Visibility, With<SilhouetteLabel>>) {
        for mut visibility in &mut labels {
            *visibility = Visibility::Inherited;
        }
    }

    /// Home with the districts' registration alone: six blocks and six labels, the first pair of
    /// them the Stillworks one that carries `OldCity`.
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
            let block = app
                .world_mut()
                .spawn((SilhouetteView(index), Visibility::Inherited))
                .id();
            let label = app
                .world_mut()
                .spawn((SilhouetteLabel(index), Visibility::Inherited))
                .id();
            if index == 0 {
                for old in [block, label] {
                    app.world_mut().entity_mut(old).insert(OldCity);
                }
            }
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

    /// The visibility of every part `P` (a block or a label) that is, or is not, the old base's.
    fn visibilities<P: Component>(app: &mut App, of_the_old_base: bool) -> Vec<Visibility> {
        let world = app.world_mut();
        world
            .query_filtered::<(&Visibility, Has<OldCity>), With<P>>()
            .iter(world)
            .filter(|(_, old)| *old == of_the_old_base)
            .map(|(visibility, _)| *visibility)
            .collect()
    }

    #[test]
    fn f2_hides_all_five_blocks_and_labels_and_leaves_the_stillworks_block_alone() {
        let mut app = districts_app();
        press_f2(&mut app);
        assert_eq!(
            visibilities::<SilhouetteView>(&mut app, false),
            [Visibility::Hidden; 5],
            "without the toggle and the hide every block stays as it was"
        );
        assert_eq!(
            visibilities::<SilhouetteLabel>(&mut app, false),
            [Visibility::Hidden; 5]
        );
        for part in [
            visibilities::<SilhouetteView>(&mut app, true),
            visibilities::<SilhouetteLabel>(&mut app, true),
        ] {
            assert_eq!(
                part,
                [Visibility::Inherited],
                "without `Without<OldCity>` the old base's own block would go with the districts"
            );
        }
    }

    #[test]
    fn f2_again_shows_them_each_as_it_was() {
        let mut app = districts_app();
        press_f2(&mut app);
        press_f2(&mut app);
        for shown in [
            visibilities::<SilhouetteView>(&mut app, false),
            visibilities::<SilhouetteLabel>(&mut app, false),
        ] {
            assert_eq!(
                shown,
                [Visibility::Inherited; 5],
                "without the give-back every part stays hidden for good"
            );
        }
        assert_eq!(
            *app.world().resource::<DistrictBlocks>(),
            DistrictBlocks::Shown
        );
    }

    #[test]
    fn a_label_stays_hidden_after_project_anchors_ran() {
        let mut app = districts_app();
        press_f2(&mut app);
        for frame in 0..3 {
            app.update();
            assert_eq!(
                visibilities::<SilhouetteLabel>(&mut app, false),
                [Visibility::Hidden; 5],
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
        press_f2(&mut app);
        assert!(
            app.world().get::<HiddenByDistricts>(off_screen).is_none(),
            "without the check each off-screen label would be marked and freed again every frame"
        );
    }

    #[test]
    fn f2_does_not_bring_back_what_the_new_city_hides() {
        let mut app = districts_app();
        let old_base: Vec<Entity> = {
            let world = app.world_mut();
            world
                .query_filtered::<Entity, With<OldCity>>()
                .iter(world)
                .collect()
        };
        press_f2(&mut app);
        // What the new city does to the old base's things while it shows.
        for old in old_base {
            *app.world_mut().get_mut::<Visibility>(old).unwrap() = Visibility::Hidden;
        }
        press_f2(&mut app);
        for part in [
            visibilities::<SilhouetteView>(&mut app, true),
            visibilities::<SilhouetteLabel>(&mut app, true),
        ] {
            assert_eq!(
                part,
                [Visibility::Hidden],
                "had F2 hidden them too, its give-back would show them under the new city"
            );
        }
    }

    /// Home after its first frames, with the clock stopped so that only the keys change it.
    fn settled(mut app: App) -> App {
        for _ in 0..10 {
            app.update();
        }
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        app.update();
        app
    }

    fn run(app: &mut App, frames: usize) {
        for _ in 0..frames {
            app.update();
        }
    }

    fn assert_blocks(app: &mut App, shown: bool, when: &str) {
        let blocks = visibilities::<SilhouetteView>(app, false);
        assert_eq!(blocks.len(), 5, "{when}");
        for block in blocks {
            assert_eq!(block == Visibility::Hidden, !shown, "{when}");
        }
    }

    #[test]
    fn the_choice_survives_the_f3_preview() {
        let scratch = Scratch::new("districts-f3");
        let mut app = settled(live_home_app(&scratch, |_| {}));
        assert_blocks(&mut app, true, "live Home starts with the blocks shown");

        tap(&mut app, KeyCode::F2);
        assert_blocks(&mut app, false, "after F2 in live Home");
        tap(&mut app, KeyCode::F3);
        run(&mut app, 3);
        assert_blocks(&mut app, false, "in the F3 preview");
        tap(&mut app, KeyCode::F3);
        run(&mut app, 3);
        assert_blocks(&mut app, false, "back in live Home");

        tap(&mut app, KeyCode::F2);
        tap(&mut app, KeyCode::F3);
        run(&mut app, 3);
        assert_blocks(
            &mut app,
            true,
            "F2 in live Home brings them back in the preview too",
        );
    }

    #[test]
    fn the_choice_survives_the_f9_trip_and_works_in_the_rock_city_view() {
        let scratch = Scratch::new("districts-f9");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        run(&mut app, 3);
        assert_blocks(&mut app, true, "--rock-city starts with the blocks shown");

        tap(&mut app, KeyCode::F2);
        assert_blocks(&mut app, false, "after F2 in the Rock City view");
        tap(&mut app, KeyCode::F9);
        tap(&mut app, KeyCode::F9);
        run(&mut app, 3);
        assert_blocks(&mut app, false, "after the trip into battle and back");
    }

    fn assert_f2_does_nothing(app: &mut App, modal: &str) {
        tap(app, KeyCode::F2);
        assert_eq!(
            *app.world().resource::<DistrictBlocks>(),
            DistrictBlocks::Shown,
            "{modal}"
        );
        assert_blocks(app, true, modal);
    }

    #[test]
    fn f2_does_nothing_while_a_dialog_pause_or_settings_is_open() {
        let scratch = Scratch::new("districts-modals");
        let mut app = settled(launch_app_with(&scratch, &["--rock-city"], |_| {}));

        let dialog = app.world_mut().spawn(Dialog::default()).id();
        assert_f2_does_nothing(&mut app, "a dialog");
        app.world_mut().despawn(dialog);

        for phase in [MatchPhase::PauseMenu, MatchPhase::Running] {
            app.world_mut()
                .resource_mut::<NextState<MatchPhase>>()
                .set(phase);
            app.update();
            if phase == MatchPhase::PauseMenu {
                assert_f2_does_nothing(&mut app, "Pause");
            }
        }

        app.world_mut().write_message(OpenSettings);
        app.update();
        assert!(app.world().contains_resource::<SettingsOpen>());
        assert_f2_does_nothing(&mut app, "Settings");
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
