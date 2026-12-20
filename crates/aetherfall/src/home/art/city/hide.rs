//! The old city's things, hidden while the new city shows.
//!
//! They exist once for both views, and some switch themselves on again while Home runs (steam,
//! labels). So each frame the system below hides every marked thing anew, after its own code has
//! run and before visibility propagates, and the next frame starts by giving each back the
//! visibility it had (the pattern of `ui_toggle`'s `hide_windows`). When the new city goes away,
//! nothing hides them again and each stands as its own code left it.
//!
//! A hidden old label must also take no room in the label layout: `widgets::project_anchors` places
//! every label with a [`WorldAnchor`], the hidden ones too, and a place name that overlaps an
//! invisible old label would be dropped. So while the new city shows, each old label's anchor is
//! put aside in [`StashedAnchor`] and put back, with the value it had, when the city goes.

use bevy::{
    camera::visibility::VisibilitySystems, ecs::system::SystemParam, prelude::*, ui::UiSystems,
};
use gt_settings::{Dialog, SettingsSystems, settings_closed};

use crate::{
    AppState,
    home::{
        HomeSystems,
        library::LibraryMarker,
        scene::{
            LampPlate, PlaceLabel, PlotOutline, SilhouetteLabel, SilhouetteView, TallyName,
            TallyWallLine, VaultCard,
        },
        views::{HallLabel, ShelfLabel, ShelfProp},
    },
    pause::pause_closed,
    widgets::WorldAnchor,
};

/// Live Home and its F3 view use the actual Table labels, including changing hall and
/// lamp text. Keep the preview's L shortcut without spawning a second set of names.
#[derive(Resource)]
struct LiveNames(bool);

pub(super) fn add_live_names(app: &mut App) {
    app.insert_resource(LiveNames(true)).add_systems(
        PreUpdate,
        toggle_names
            .run_if(super::shows)
            .run_if(pause_closed)
            .run_if(settings_closed())
            .run_if(not(any_with_component::<Dialog>))
            .after(SettingsSystems::Actions)
            .run_if(in_state(AppState::Home)),
    );
}

fn toggle_names(keys: Res<ButtonInput<KeyCode>>, mut names: ResMut<LiveNames>) {
    if keys.just_pressed(KeyCode::KeyL) {
        names.0 = !names.0;
        info!("City names: {}", if names.0 { "Shown" } else { "Hidden" });
    }
}

type TableLabel = Or<(
    With<PlaceLabel>,
    With<HallLabel>,
    With<LampPlate>,
    With<LibraryMarker>,
    With<TallyName>,
    With<TallyWallLine>,
    With<VaultCard>,
    With<ShelfLabel>,
)>;

type PlotOrShelfProp = Or<(With<PlotOutline>, With<ShelfProp>)>;

#[derive(SystemParam)]
struct LiveOverlays<'w, 's> {
    names: Option<Res<'w, LiveNames>>,
    labels: Query<'w, 's, (), TableLabel>,
    plots: Query<'w, 's, (), PlotOrShelfProp>,
}

impl LiveOverlays<'_, '_> {
    fn keeps(&self, entity: Entity) -> bool {
        self.names.as_ref().is_some_and(|names| {
            self.plots.contains(entity) || (names.0 && self.labels.contains(entity))
        })
    }
}

/// Part of the old base: the slab, the places, the labels, the rings, the steam, the people.
/// Put it where the thing is spawned.
#[derive(Component)]
pub(in crate::home) struct OldCity;

/// The visibility an old-city thing had before the new city hid it.
#[derive(Component)]
struct HiddenByNewCity {
    had: Visibility,
}

/// Where an old-city label stood in the world, while the new city keeps it out of the layout.
#[derive(Component)]
struct StashedAnchor(Vec3);

// The scene still marks the Stillworks pair as scenery. All six faction
// districts belong to F2 and must retain their anchors and normal visibility.
type MarkedDistrict = (
    With<OldCity>,
    Or<(With<SilhouetteView>, With<SilhouetteLabel>)>,
);

fn keep_districts(mut commands: Commands, districts: Query<Entity, MarkedDistrict>) {
    for entity in &districts {
        commands.entity(entity).remove::<OldCity>();
    }
}

pub(super) fn add<Marker>(app: &mut App, new_city_shows: impl SystemCondition<Marker> + Clone) {
    app.add_systems(PreUpdate, give_back_visibility)
        .add_systems(
            Update,
            (
                keep_districts,
                give_back_anchors
                    .run_if(not(new_city_shows.clone()).or_else(names_restored))
                    .run_if(any_with_component::<StashedAnchor>),
                // Catch labels created this frame before PostUpdate projects them.
                take_anchors_out_of_the_layout.run_if(new_city_shows.clone()),
            )
                .chain()
                .after(super::CityUpdate)
                .after(HomeSystems::Sync),
        )
        .add_systems(
            PostUpdate,
            hide_old_city
                // The Table labels' `project_anchors` sets their visibility just before layout.
                .after(UiSystems::Layout)
                .before(VisibilitySystems::VisibilityPropagate)
                .run_if(new_city_shows),
        );
}

fn names_restored(names: Option<Res<LiveNames>>) -> bool {
    names.is_some_and(|names| names.is_changed() && names.0)
}

fn take_anchors_out_of_the_layout(
    overlays: LiveOverlays,
    mut commands: Commands,
    labels: Query<(Entity, &WorldAnchor), With<OldCity>>,
) {
    for (label, anchor) in &labels {
        if overlays.keeps(label) {
            continue;
        }
        commands
            .entity(label)
            .remove::<WorldAnchor>()
            .insert(StashedAnchor(anchor.0));
    }
}

fn give_back_anchors(mut commands: Commands, stashed: Query<(Entity, &StashedAnchor)>) {
    for (label, stashed) in &stashed {
        commands
            .entity(label)
            .remove::<StashedAnchor>()
            .insert(WorldAnchor(stashed.0));
    }
}

fn give_back_visibility(
    mut commands: Commands,
    mut hidden: Query<(Entity, &mut Visibility, &HiddenByNewCity)>,
) {
    for (entity, mut visibility, hidden) in &mut hidden {
        *visibility = hidden.had;
        commands.entity(entity).remove::<HiddenByNewCity>();
    }
}

/// An old-city thing the new city has not hidden yet this frame.
type NotHiddenYet = (With<OldCity>, Without<HiddenByNewCity>);

/// A thing already hidden for its own reasons is left alone, and comes back as it was.
fn hide_old_city(
    mut commands: Commands,
    overlays: LiveOverlays,
    mut old: Query<(Entity, &mut Visibility), NotHiddenYet>,
) {
    for (entity, mut visibility) in &mut old {
        if *visibility != Visibility::Hidden && !overlays.keeps(entity) {
            commands
                .entity(entity)
                .insert(HiddenByNewCity { had: *visibility });
            *visibility = Visibility::Hidden;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Resource)]
    struct CityShows(bool);

    /// Something that switches itself on every frame, as the steam does.
    #[derive(Component)]
    struct Restless;

    fn switch_on(mut restless: Query<&mut Visibility, With<Restless>>) {
        for mut visibility in &mut restless {
            *visibility = Visibility::Visible;
        }
    }

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(CityShows(false))
            .add_systems(Update, switch_on);
        add(&mut app, |shows: Res<CityShows>| shows.0);
        app
    }

    fn visibility(app: &App, entity: Entity) -> Visibility {
        *app.world().get::<Visibility>(entity).unwrap()
    }

    fn spawn(app: &mut App, visibility: Visibility, restless: bool) -> Entity {
        let mut thing = app.world_mut().spawn((OldCity, visibility));
        if restless {
            thing.insert(Restless);
        }
        thing.id()
    }

    #[test]
    fn every_old_thing_is_hidden_also_after_its_own_code_switched_it_on_again() {
        let mut app = app();
        let still = spawn(&mut app, Visibility::Inherited, false);
        let restless = spawn(&mut app, Visibility::Hidden, true);
        app.world_mut().resource_mut::<CityShows>().0 = true;
        for _ in 0..3 {
            app.update();
            assert_eq!(visibility(&app, still), Visibility::Hidden);
            assert_eq!(
                visibility(&app, restless),
                Visibility::Hidden,
                "without the hide after its own system it would be drawn from the second frame"
            );
        }
    }

    #[test]
    fn every_old_thing_has_its_earlier_visibility_back_when_the_new_city_goes() {
        let mut app = app();
        let inherited = spawn(&mut app, Visibility::Inherited, false);
        let visible = spawn(&mut app, Visibility::Visible, false);
        let hidden = spawn(&mut app, Visibility::Hidden, false);
        app.world_mut().resource_mut::<CityShows>().0 = true;
        app.update();
        app.update();
        assert_eq!(visibility(&app, inherited), Visibility::Hidden);

        app.world_mut().resource_mut::<CityShows>().0 = false;
        app.update();
        assert_eq!(
            [inherited, visible, hidden].map(|thing| visibility(&app, thing)),
            [
                Visibility::Inherited,
                Visibility::Visible,
                Visibility::Hidden
            ],
            "without the give-back each would stay hidden for good, or come back as Visible"
        );
    }

    /// What `widgets::project_anchors` sees: the anchors in the layout just before UI layout.
    #[derive(Resource, Default)]
    struct AnchorsSeenByLayout(Vec<Vec3>);

    fn see_anchors(anchors: Query<&WorldAnchor>, mut seen: ResMut<AnchorsSeenByLayout>) {
        seen.0 = anchors.iter().map(|anchor| anchor.0).collect();
    }

    fn app_with_a_layout_probe() -> App {
        let mut app = app();
        app.init_resource::<AnchorsSeenByLayout>().add_systems(
            PostUpdate,
            see_anchors
                .before(UiSystems::Layout)
                .before(VisibilitySystems::VisibilityPropagate),
        );
        app
    }

    fn anchors_seen(app: &App) -> Vec<Vec3> {
        app.world().resource::<AnchorsSeenByLayout>().0.clone()
    }

    fn old_label(app: &mut App, point: Vec3) -> Entity {
        app.world_mut().spawn((OldCity, WorldAnchor(point))).id()
    }

    #[test]
    fn an_old_label_has_no_anchor_in_the_layout_while_the_new_city_shows() {
        let mut app = app_with_a_layout_probe();
        let label = old_label(&mut app, Vec3::new(1.0, 2.0, 3.0));
        let _name = app.world_mut().spawn(WorldAnchor(Vec3::X)).id();
        app.world_mut().resource_mut::<CityShows>().0 = true;
        for _ in 0..3 {
            app.update();
            assert!(app.world().get::<WorldAnchor>(label).is_none());
            assert_eq!(
                anchors_seen(&app),
                [Vec3::X],
                "without the stash `project_anchors` would place the hidden old label, and it \
                 would take room from a place name"
            );
        }
    }

    #[test]
    fn an_old_label_that_appears_while_the_new_city_shows_is_kept_out_too() {
        let mut app = app_with_a_layout_probe();
        app.world_mut().resource_mut::<CityShows>().0 = true;
        app.update();
        let late = old_label(&mut app, Vec3::Y);
        app.update();
        assert!(app.world().get::<WorldAnchor>(late).is_none());
        assert!(anchors_seen(&app).is_empty());
    }

    #[test]
    fn an_old_label_has_its_own_anchor_back_when_the_new_city_goes() {
        let mut app = app_with_a_layout_probe();
        let point = Vec3::new(-180.0, 1603.0, 46.5);
        let label = old_label(&mut app, point);
        app.world_mut().resource_mut::<CityShows>().0 = true;
        app.update();
        app.update();
        app.world_mut().resource_mut::<CityShows>().0 = false;
        app.update();
        assert_eq!(app.world().get::<WorldAnchor>(label).unwrap().0, point);
        assert_eq!(anchors_seen(&app), [point]);
        assert!(app.world().get::<StashedAnchor>(label).is_none());
    }

    #[test]
    fn an_old_label_keeps_its_anchor_where_the_new_city_never_shows() {
        let mut app = app_with_a_layout_probe();
        let point = Vec3::new(4.0, 5.0, 6.0);
        let label = old_label(&mut app, point);
        for _ in 0..3 {
            app.update();
            assert_eq!(app.world().get::<WorldAnchor>(label).unwrap().0, point);
            assert_eq!(anchors_seen(&app), [point]);
        }
    }

    #[test]
    fn a_label_that_is_not_old_keeps_its_anchor_while_the_new_city_shows() {
        let mut app = app_with_a_layout_probe();
        let name = app.world_mut().spawn(WorldAnchor(Vec3::Z)).id();
        app.world_mut().resource_mut::<CityShows>().0 = true;
        app.update();
        assert_eq!(app.world().get::<WorldAnchor>(name).unwrap().0, Vec3::Z);
    }

    #[test]
    fn a_thing_that_is_not_old_is_left_alone() {
        let mut app = app();
        let sky = app.world_mut().spawn(Visibility::Inherited).id();
        app.world_mut().resource_mut::<CityShows>().0 = true;
        app.update();
        assert_eq!(visibility(&app, sky), Visibility::Inherited);
    }
}
