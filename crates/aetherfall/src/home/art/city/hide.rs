//! The old city's things, hidden while the new city shows.
//!
//! They exist once for both views, and some switch themselves on again while Home runs (steam,
//! labels). So each frame the system below hides every marked thing anew, after its own code has
//! run and before visibility propagates, and the next frame starts by giving each back the
//! visibility it had (the pattern of `ui_toggle`'s `hide_windows`). When the new city goes away,
//! nothing hides them again and each stands as its own code left it.

use bevy::{camera::visibility::VisibilitySystems, prelude::*, ui::UiSystems};

/// Part of the old base: the slab, the places, the labels, the rings, the steam, the people.
/// Put it where the thing is spawned.
#[derive(Component)]
pub(in crate::home) struct OldCity;

/// The visibility an old-city thing had before the new city hid it.
#[derive(Component)]
struct HiddenByNewCity {
    had: Visibility,
}

pub(super) fn add<Marker>(app: &mut App, new_city_shows: impl SystemCondition<Marker>) {
    app.add_systems(PreUpdate, give_back_visibility)
        .add_systems(
            PostUpdate,
            hide_old_city
                // The Table labels' `project_anchors` sets their visibility just before layout.
                .after(UiSystems::Layout)
                .before(VisibilitySystems::VisibilityPropagate)
                .run_if(new_city_shows),
        );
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
fn hide_old_city(mut commands: Commands, mut old: Query<(Entity, &mut Visibility), NotHiddenYet>) {
    for (entity, mut visibility) in &mut old {
        if *visibility != Visibility::Hidden {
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

    #[test]
    fn a_thing_that_is_not_old_is_left_alone() {
        let mut app = app();
        let sky = app.world_mut().spawn(Visibility::Inherited).id();
        app.world_mut().resource_mut::<CityShows>().0 = true;
        app.update();
        assert_eq!(visibility(&app, sky), Visibility::Inherited);
    }
}
