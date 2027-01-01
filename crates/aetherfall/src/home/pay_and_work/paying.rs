//! One sound for what the player pays. It follows the day book, never a button, so a refused
//! payment is silent and a new kind of payment is heard by itself.
use af_home::day_book::DayBook;
use bevy::prelude::*;
use gt_settings::{BaseVolume, VolumeChannel};

use super::{PayAndWork, path_of, volume_of};
use crate::{
    AppState,
    home::{HomeScene, HomeSystems, driver::HomeGame},
    ui_feedback::UI,
};

#[derive(Component)]
struct PaySound;

#[derive(Resource)]
struct PayClip(Handle<AudioSource>);

/// How many costs of this Month have been heard or were there when it opened; `None` until then.
#[derive(Resource, Default)]
pub(in crate::home) struct CostsHeard(Option<usize>);

pub(super) fn add(app: &mut App) {
    let path = path_of(&app.world().resource::<PayAndWork>().pay.clip);
    let clip = app.world().resource::<AssetServer>().load(path);
    app.insert_resource(PayClip(clip))
        .init_resource::<CostsHeard>()
        .add_systems(
            Update,
            hear_the_payment
                .in_set(HomeSystems::Sync)
                .run_if(in_state(AppState::Home))
                .run_if(resource_exists_and_changed::<HomeGame>),
        );
}

fn hear_the_payment(
    mut commands: Commands,
    game: Res<HomeGame>,
    clip: Res<PayClip>,
    sounds: Res<PayAndWork>,
    mut heard: ResMut<CostsHeard>,
) {
    let costs = costs_in(game.sim.day_book());
    let before = heard.0.replace(costs);
    if before.is_none_or(|before| costs <= before) {
        return;
    }
    commands.spawn((
        PaySound,
        HomeScene,
        AudioPlayer(clip.0.clone()),
        PlaybackSettings::DESPAWN,
        VolumeChannel(UI.into()),
        BaseVolume(volume_of(sounds.pay.volume_db)),
    ));
    info!("Home sound: paid");
}

fn costs_in(book: &DayBook) -> usize {
    let lines = book.pages().iter().flat_map(|page| &page.lines);
    lines.filter(|line| line.aether < 0).count()
}

#[cfg(test)]
mod tests {
    use af_home::{
        command::HomeAction,
        ids::{BenchId, PlotId},
        jobs::JobChoice,
        testkit,
    };

    use super::*;
    use crate::home::{driver::HomeSpeed, home_app_mounting};

    /// A paused Month on its first day, its start card put away.
    fn month() -> App {
        let mut sim = testkit::home();
        testkit::dismiss_start_card(&mut sim);
        let mut app = home_app_mounting(sim, |app| {
            app.init_asset::<AudioSource>()
                .insert_resource(PayAndWork::shipped());
            add(app);
        });
        // The helper puts its own Month in the place of the one that opened.
        app.insert_resource(CostsHeard::default());
        app.update();
        app
    }

    /// Gives the orders in one frame, and lets the clock that takes them run.
    fn order(app: &mut App, orders: impl IntoIterator<Item = HomeAction>) {
        app.world_mut()
            .resource_mut::<HomeGame>()
            .outbox
            .extend(orders);
        for _ in 0..4 {
            app.world_mut().run_schedule(FixedUpdate);
        }
        app.update();
    }

    fn sounds(app: &mut App) -> usize {
        let world = app.world_mut();
        let mut query = world.query_filtered::<(), With<PaySound>>();
        query.iter(world).count()
    }

    fn costs(app: &App) -> usize {
        costs_in(app.world().resource::<HomeGame>().sim.day_book())
    }

    const GREENHOUSE: HomeAction = HomeAction::PlaceShelf { plot: PlotId(0) };

    #[test]
    fn a_greenhouse_is_paid_with_one_sound_on_the_ui_row() {
        let mut app = month();
        assert_eq!(sounds(&mut app), 0);
        order(&mut app, [GREENHOUSE]);
        assert_eq!(costs(&app), 1);
        assert_eq!(sounds(&mut app), 1);
        let world = app.world_mut();
        let mut query = world.query_filtered::<&VolumeChannel, With<PaySound>>();
        assert_eq!(query.single(world).unwrap().0, UI);
    }

    #[test]
    fn payments_of_one_moment_sound_once() {
        let mut app = month();
        let other = HomeAction::PlaceShelf { plot: PlotId(1) };
        order(&mut app, [GREENHOUSE, other]);
        assert_eq!(costs(&app), 2);
        assert_eq!(sounds(&mut app), 1);
    }

    #[test]
    fn a_refused_payment_and_a_job_that_costs_nothing_are_silent() {
        let mut app = month();
        let nowhere = HomeAction::PlaceShelf { plot: PlotId(9) };
        let nets = HomeAction::Assign {
            bench: BenchId(0),
            job: JobChoice::MendingNets,
        };
        order(&mut app, [nowhere]);
        order(&mut app, [nets]);
        assert_eq!(costs(&app), 0);
        assert_eq!(sounds(&mut app), 0);
    }

    #[test]
    fn a_month_that_opens_with_old_payments_is_silent() {
        let mut app = month();
        let mut paid = testkit::home();
        testkit::dismiss_start_card(&mut paid);
        testkit::act(&mut paid, GREENHOUSE);
        let world = app.world_mut();
        world.resource_mut::<HomeGame>().sim = paid;
        // As the driver does with each Month it opens.
        *world.resource_mut::<CostsHeard>() = CostsHeard::default();
        app.update();
        assert_eq!(costs(&app), 1);
        assert_eq!(sounds(&mut app), 0);
        assert_eq!(app.world().resource::<HomeGame>().speed, HomeSpeed::Paused);
    }
}
