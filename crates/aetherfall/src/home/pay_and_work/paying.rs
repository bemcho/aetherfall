//! One sound for what the player pays, and another one each time. It follows the day book, never a button, so a refused
//! payment is silent and a new kind of payment is heard by itself.
use std::{collections::HashMap, time::Duration};

use af_home::day_book::{DayBook, Fact, Line};
use bevy::prelude::*;
use gt_settings::{BaseVolume, VolumeChannel};
use gt_synth::XorShift64;

use super::{PayAndWork, another, path_of, volume_of};
use crate::{
    AppState,
    home::{HomeScene, HomeSystems, driver::HomeGame},
    ui_feedback::UI,
};

#[derive(Component)]
struct PaySound;

/// All of them stay loaded: a payment is heard at once.
#[derive(Resource)]
struct PayClips(HashMap<String, Handle<AudioSource>>);

/// Draws the sound of each payment, never the one before. The order differs from start to start and
/// is no business of the simulation.
#[derive(Default)]
struct Turns {
    random: Option<XorShift64>,
    last: Option<String>,
}

impl Turns {
    fn next(&mut self, clips: &[String], now: Duration) -> Option<String> {
        let random = self
            .random
            .get_or_insert_with(|| XorShift64::new(now.as_nanos() as u64));
        let clip = another(clips, self.last.as_slice(), random)?.clone();
        self.last.replace(clip.clone());
        Some(clip)
    }
}

/// How many costs of this Month have been heard or were there when it opened; `None` until then.
#[derive(Resource, Default)]
pub(in crate::home) struct CostsHeard(Option<usize>);

pub(super) fn add(app: &mut App) {
    let clips = &app.world().resource::<PayAndWork>().pay.clips;
    let server = app.world().resource::<AssetServer>();
    let clips = clips
        .iter()
        .map(|clip| (clip.clone(), server.load(path_of(clip))))
        .collect();
    app.insert_resource(PayClips(clips))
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
    time: Res<Time<Real>>,
    clips: Res<PayClips>,
    sounds: Res<PayAndWork>,
    mut turns: Local<Turns>,
    mut heard: ResMut<CostsHeard>,
) {
    let costs = costs_in(game.sim.day_book());
    let before = heard.0.replace(costs);
    if before.is_none_or(|before| costs <= before) {
        return;
    }
    let Some(clip) = turns.next(&sounds.pay.clips, time.elapsed()) else {
        return;
    };
    info!("Home sound: paid, {clip}");
    commands.spawn((
        PaySound,
        HomeScene,
        AudioPlayer(clips.0[&clip].clone()),
        PlaybackSettings::DESPAWN,
        VolumeChannel(UI.into()),
        BaseVolume(volume_of(sounds.pay.volume_db)),
    ));
}

fn costs_in(book: &DayBook) -> usize {
    let lines = book.pages().iter().flat_map(|page| &page.lines);
    lines.filter(|line| is_paid(line)).count()
}

/// Events can turn a day's income into a loss, which is no payment.
fn is_paid(line: &Line) -> bool {
    line.aether < 0 && !matches!(line.fact, Fact::Income { .. })
}

#[cfg(test)]
mod tests {
    use af_home::{
        command::HomeAction,
        data::HomeData,
        events::Pending,
        ids::{BenchId, PlotId},
        jobs::JobChoice,
        sim::HomeSetup,
        testkit,
        time::dusk_of,
    };

    use super::*;
    use crate::{
        GameFlags,
        home::{HomeScratch, driver::ChosenMonth, home_app_mounting},
    };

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
    fn no_sound_of_a_payment_comes_twice_in_a_row_and_coins_and_register_both_often() {
        const PAYMENTS: usize = 600;
        let clips = PayAndWork::shipped().pay.clips;
        for start in [0, 1, 86_400_123] {
            let mut turns = Turns::default();
            let now = Duration::from_micros(start);
            let heard: Vec<String> = (0..PAYMENTS)
                .map(|_| turns.next(&clips, now).unwrap())
                .collect();
            assert!(heard.windows(2).all(|pair| pair[0] != pair[1]));
            for clip in &clips {
                let times = heard.iter().filter(|other| *other == clip).count();
                assert!(times > PAYMENTS / 10, "{clip}: {times} of {PAYMENTS}");
            }
            let coins = heard.iter().filter(|clip| clip.contains("coins")).count();
            assert!((PAYMENTS * 2 / 5..PAYMENTS * 3 / 5).contains(&coins));
        }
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
    fn a_dusk_that_takes_aether_is_no_payment() {
        let mut state = testkit::state_of(&testkit::home());
        state.ledger.pending.push(Pending::Income {
            until_day: 9,
            aether_per_day: -100,
            id: "high-storm".into(),
        });
        let data = HomeData::builtin().unwrap();
        let mut sim = testkit::from_state(data, HomeSetup::first_month(1), state);
        testkit::dismiss_start_card(&mut sim);
        testkit::run_to_tick(&mut sim, dusk_of(1) + 1);
        let pages = sim.day_book().pages();
        let mut lines = pages.iter().flat_map(|page| &page.lines);
        assert!(lines.any(|line| line.aether < 0));
        assert_eq!(costs_in(sim.day_book()), 0);
    }

    #[test]
    fn a_loaded_month_is_silent_until_its_next_payment() {
        let mut app = month();
        let mut paid = testkit::home();
        testkit::dismiss_start_card(&mut paid);
        testkit::act(&mut paid, GREENHOUSE);
        let folder = app.world().resource::<HomeScratch>().0.0.clone();
        let mut flags = crate::args::parse(&["--new".to_owned()]).unwrap();
        flags.home_save = Some(folder.join("home-save.ron"));
        app.insert_resource(GameFlags(flags))
            .insert_resource(ChosenMonth::Read {
                sim: Box::new(paid),
                path: folder.join("slot.ron"),
            });
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::Home);
        app.update();
        app.update();
        assert_eq!(costs(&app), 1);
        assert_eq!(sounds(&mut app), 0);
        order(&mut app, [HomeAction::PlaceShelf { plot: PlotId(1) }]);
        assert_eq!(costs(&app), 2);
        assert_eq!(sounds(&mut app), 1);
    }
}
