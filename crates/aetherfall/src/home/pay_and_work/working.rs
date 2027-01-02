//! People at work are heard where something is being built, while Home's clock runs, in their
//! hours and near enough. Only the view: no rule knows of them.
use af_home::{data::HomeData, ledger::Ledger, time::Day};
use bevy::{audio::SpatialScale, ecs::system::SystemParam, prelude::*};
use gt_settings::{BaseVolume, SettingsOpen, VolumeChannel};
use gt_sound::gain;
use gt_synth::XorShift64;

use super::{PayAndWork, WorkSounds, another, path_of, volume_of};
use crate::{
    AppState,
    ambience::AMBIENCE,
    home::{
        HomeScene,
        city_scale::CityScale,
        driver::{HomeGame, HomeLook},
        layout::TableLayout,
        nature::{HeardView, Hearer, Listening},
        scene::plot_top,
    },
    pause::{MatchPhase, pause_closed},
};

const FADE_S: f32 = 1.;

/// Something that is being built: where in the world, and the day at whose dawn it stands.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Work {
    at: Vec3,
    stands_on: Day,
}

/// All that is being built. Another kind of work joins them here with its place and its end.
fn works(ledger: &Ledger, data: &HomeData, table: &TableLayout) -> Vec<Work> {
    let shelves = ledger.shelves.iter().map(|shelf| Work {
        at: plot_top(table, shelf.plot),
        stands_on: shelf.placed_day + data.shelf.appears_after_days,
    });
    shelves.filter(|work| ledger.day < work.stands_on).collect()
}

/// A sound of work that plays at `at` in the world. Its level moves between 0 and 1 as the work is
/// taken up or rests.
#[derive(Component)]
struct AtWork {
    at: Vec3,
    clip: String,
    level: f32,
}

/// When the next sound may begin at a place, how many played there at the last look, and which began
/// there last.
struct Place {
    at: Vec3,
    next_s: f64,
    playing: usize,
    last: Option<String>,
}

struct Crews {
    random: XorShift64,
    places: Vec<Place>,
    /// When somebody in the city may call again; `None` until the first work.
    next_voice_s: Option<f64>,
}

impl Crews {
    fn new(seed: u64) -> Self {
        Self {
            random: XorShift64::new(seed),
            places: vec![],
            next_voice_s: None,
        }
    }

    /// Where the work rests or is done it is heard at once when it is taken up again.
    fn rest_except(&mut self, at_work: &[Vec3]) {
        for place in &mut self.places {
            if !at_work.contains(&place.at) {
                place.next_s = 0.;
                place.playing = 0;
            }
        }
    }

    /// The sound that begins at `at` now, if one does, where `here` sounds play and `heard` in the
    /// whole city. A pause follows each that begins or ends.
    fn next_sound(
        &mut self,
        at: Vec3,
        here: usize,
        heard: &[String],
        now_s: f64,
        sounds: &WorkSounds,
    ) -> Option<String> {
        let next_s = self.after_a_pause(now_s, sounds.pause_s);
        let place = self.place(at);
        if here < place.playing {
            place.next_s = next_s;
        }
        place.playing = here;
        if here >= sounds.at_once || now_s < place.next_s {
            return None;
        }
        let barred: Vec<String> = heard.iter().chain(&place.last).cloned().collect();
        let clip = self.draw(&barred, now_s, sounds)?;
        let place = self.place(at);
        place.next_s = next_s;
        place.playing += 1;
        place.last = Some(clip.clone());
        Some(clip)
    }

    /// A call when one is due, or else a tool.
    fn draw(&mut self, barred: &[String], now_s: f64, sounds: &WorkSounds) -> Option<String> {
        let voices = &sounds.voices;
        let next_voice_s = self.after_a_pause(now_s, voices.pause_s);
        if now_s < *self.next_voice_s.get_or_insert(next_voice_s) {
            return another(&sounds.clips, barred, &mut self.random).cloned();
        }
        self.next_voice_s = Some(next_voice_s);
        another(&voices.clips, barred, &mut self.random).cloned()
    }

    fn after_a_pause(&mut self, now_s: f64, (least, most): (f32, f32)) -> f64 {
        now_s + f64::from(self.random.range(least, most))
    }

    fn place(&mut self, at: Vec3) -> &mut Place {
        let known = self.places.iter().position(|place| place.at == at);
        let index = known.unwrap_or_else(|| {
            self.places.push(Place {
                at,
                next_s: 0.,
                playing: 0,
                last: None,
            });
            self.places.len() - 1
        });
        &mut self.places[index]
    }
}

/// How loud work at `at` in the world is for `hearer`, from 0 to 1.
fn loudness(at: Vec3, hearer: &Hearer, reach: f32) -> f32 {
    gain(hearer.eye.distance(at), reach)
}

fn in_working_hours(hour: f32, (begin, end): (f32, f32)) -> bool {
    (begin..end).contains(&hour)
}

pub(super) fn add(app: &mut App) {
    app.add_systems(
        Update,
        mix.after(HeardView)
            .run_if(in_state(AppState::Home))
            .run_if(resource_exists::<Listening>)
            .run_if(resource_exists::<HomeGame>),
    );
}

#[derive(SystemParam)]
struct Site<'w> {
    game: Res<'w, HomeGame>,
    look: Res<'w, HomeLook>,
    scale: Res<'w, CityScale>,
    listening: Res<'w, Listening>,
    phase: Option<Res<'w, State<MatchPhase>>>,
    settings: Option<Res<'w, SettingsOpen>>,
    sounds: Res<'w, PayAndWork>,
}

impl Site<'_> {
    /// Where people work within earshot now.
    fn places(&self, hearer: &Hearer, reach: f32) -> Vec<Vec3> {
        let open = self.settings.is_none() && pause_closed(self.phase.as_ref().map(Res::clone));
        if !open || !hearer.clock_runs || !in_working_hours(hearer.hour, self.sounds.work.hours) {
            return vec![];
        }
        let sim = &self.game.sim;
        works(sim.ledger(), sim.data(), &self.look.table)
            .into_iter()
            .map(|work| work.at)
            .filter(|&at| loudness(at, hearer, reach) > 0.)
            .collect()
    }
}

type AtWorks<'w, 's> = Query<'w, 's, (Entity, &'static mut AtWork, &'static mut BaseVolume)>;

fn mix(
    mut commands: Commands,
    time: Res<Time<Real>>,
    site: Site,
    server: Res<AssetServer>,
    mut crews: Local<Option<Crews>>,
    mut voices: AtWorks,
) {
    let Some(hearer) = site.listening.hearer() else {
        for (voice, ..) in &voices {
            commands.entity(voice).despawn();
        }
        return;
    };
    let sounds = &site.sounds.work;
    let reach = site.scale.metres(sounds.reach_m);
    let places = site.places(&hearer, reach);
    // The moment of the first look differs from start to start.
    let crews = crews.get_or_insert_with(|| Crews::new(time.elapsed().as_nanos() as u64));
    crews.rest_except(&places);
    let step = time.delta_secs() / FADE_S;
    fade(&mut commands, &mut voices, &places, step);
    for (_, voice, mut volume) in &mut voices {
        let near = loudness(voice.at, &hearer, reach);
        volume.set_if_neq(BaseVolume(volume_of(sounds.volume_db) * voice.level * near));
    }
    let now_s = time.elapsed_secs_f64();
    let mut heard: Vec<String> = voices.iter().map(|(_, v, _)| v.clip.clone()).collect();
    for at in places {
        let here = voices.iter().filter(|(_, voice, _)| voice.at == at).count();
        if let Some(clip) = crews.next_sound(at, here, &heard, now_s, sounds) {
            info!("Home sound: {clip} at work");
            // Read only now, and let go when it ends: together the recordings take megabytes.
            let recording = server.load(path_of(&clip));
            heard.push(clip.clone());
            commands.spawn(voice_of(clip, recording, at, reach));
        }
    }
}

/// Brings the sounds of `places` up and lets all others go.
fn fade(commands: &mut Commands, voices: &mut AtWorks, places: &[Vec3], step: f32) {
    for (entity, mut voice, _) in voices {
        let change = if places.contains(&voice.at) {
            step
        } else {
            -step
        };
        voice.level = (voice.level + change).clamp(0., 1.);
        if voice.level <= 0. {
            commands.entity(entity).despawn();
        }
    }
}

/// A sound that begins silent: `mix` brings it up.
fn voice_of(clip: String, recording: Handle<AudioSource>, at: Vec3, reach: f32) -> impl Bundle {
    (
        AtWork {
            at,
            clip,
            level: 0.,
        },
        HomeScene,
        AudioPlayer(recording),
        // The gain is ours: while the ears, at the camera's focus, are within reach too, the scale
        // leaves only the side it comes from. Farther off it takes some more away.
        PlaybackSettings::DESPAWN
            .with_spatial(true)
            .with_spatial_scale(SpatialScale::new(1. / reach)),
        VolumeChannel(AMBIENCE.into()),
        BaseVolume(0.),
        Transform::from_translation(at),
    )
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeSet, f32::consts::FRAC_PI_2, time::Duration};

    use af_home::{command::HomeAction, ids::PlotId, rate::HomeSpeed, testkit, time::dawn_of};
    use bevy::time::TimeUpdateStrategy;
    use gt_camera::{Orbit, OrbitCamera, OrbitCameraSystems};

    use super::*;
    use crate::{
        home::{
            home_app_mounting,
            layout::builtin_table,
            nature::tests::{covered_city, uncover},
        },
        tests::Scratch,
    };

    const PLOT: PlotId = PlotId(0);
    const ENDED_S: f64 = 50.;
    const SEED: u64 = 0x51e7_a11e;
    const LOOKS: usize = 2000;
    /// More than the longest pause between two sounds at a place.
    const LOOK_S: f64 = 20.;

    fn hearer_at(eye: Vec3) -> Hearer {
        Hearer {
            eye,
            hour: 12.,
            clock_runs: true,
        }
    }

    /// A Month with a greenhouse begun on day 1, heard from right above its Plot.
    fn building_site() -> (App, Vec3) {
        greenhouses_begun(&[PLOT])
    }

    fn greenhouses_begun(plots: &[PlotId]) -> (App, Vec3) {
        let mut sim = testkit::home();
        testkit::dismiss_start_card(&mut sim);
        for &plot in plots {
            testkit::act(&mut sim, HomeAction::PlaceShelf { plot });
        }
        let mut app = home_app_mounting(sim, |app| {
            app.init_asset::<AudioSource>()
                .init_resource::<CityScale>()
                .insert_resource(PayAndWork::shipped())
                .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                    250,
                )))
                .insert_resource(Listening::of(hearer_at(Vec3::ZERO)));
            add(app);
        });
        let at = plot_top(&app.world().resource::<HomeLook>().table, PLOT);
        hear_from(&mut app, hearer_at(at + Vec3::Y * 10.));
        (app, at)
    }

    fn hear_from(app: &mut App, hearer: Hearer) {
        app.insert_resource(Listening::of(hearer));
    }

    fn run_for(app: &mut App, seconds: u32) {
        for _ in 0..seconds * 4 {
            app.update();
        }
    }

    /// The volumes of the sounds that play.
    fn heard(app: &mut App) -> Vec<f32> {
        let world = app.world_mut();
        let mut query = world.query_filtered::<&BaseVolume, With<AtWork>>();
        query.iter(world).map(|volume| volume.0).collect()
    }

    #[test]
    fn a_greenhouse_is_worked_on_from_its_order_to_the_dawn_it_stands() {
        let mut sim = testkit::home();
        testkit::dismiss_start_card(&mut sim);
        let app = home_app_mounting(testkit::home(), |_| {});
        let table = &app.world().resource::<HomeLook>().table;
        let now = |sim: &af_home::sim::HomeSim| works(sim.ledger(), sim.data(), table);
        assert_eq!(now(&sim), []);
        testkit::act(&mut sim, HomeAction::PlaceShelf { plot: PLOT });
        let work = Work {
            at: plot_top(table, PLOT),
            stands_on: 5,
        };
        assert_eq!(now(&sim), [work]);
        testkit::run_to_tick(&mut sim, dawn_of(5));
        assert_eq!(now(&sim), [work]);
        testkit::act_nothing(&mut sim);
        assert!(sim.ledger().shelves[0].built);
        assert_eq!(now(&sim), []);
    }

    #[test]
    fn two_different_sounds_play_at_the_place_and_the_second_begins_later() {
        let (mut app, at) = building_site();
        run_for(&mut app, 1);
        assert_eq!(heard(&mut app).len(), 1);
        run_for(&mut app, 10);
        let world = app.world_mut();
        let mut query = world.query::<(&AtWork, &Transform, &VolumeChannel)>();
        let voices: Vec<_> = query.iter(world).collect();
        assert_eq!(voices.len(), 2);
        assert_ne!(voices[0].0.clip, voices[1].0.clip);
        for (_, place, channel) in voices {
            assert_eq!(place.translation, at);
            assert_eq!(channel.0, AMBIENCE);
        }
    }

    #[test]
    fn two_greenhouses_side_by_side_never_sound_the_same() {
        let (mut app, _) = greenhouses_begun(&[PLOT, PlotId(1)]);
        for _ in 0..50 {
            // Longer than the pause after an end and the one before the second sound.
            run_for(&mut app, 15);
            let world = app.world_mut();
            let mut query = world.query::<(Entity, &AtWork)>();
            let sounds: Vec<_> = query
                .iter(world)
                .map(|(entity, sound)| (entity, sound.clip.clone()))
                .collect();
            let different: BTreeSet<_> = sounds.iter().map(|(_, clip)| clip).collect();
            assert_eq!((sounds.len(), different.len()), (4, 4), "{different:?}");
            for (entity, _) in sounds {
                world.despawn(entity);
            }
        }
    }

    /// The made-up city, as high as the real one, at noon with a greenhouse being built, seen from
    /// 40 units over the greenhouse's Plot.
    fn greenhouse_in_the_city(scratch: &Scratch) -> (App, Vec3) {
        const NOON: u32 = 120;
        let table = builtin_table();
        assert!(table.root_height_m() > 1_000.);
        let plot = plot_top(&table, PLOT);
        let orbit = Orbit {
            focus: plot.to_array(),
            distance: 40.,
            ..default()
        };
        let mut app = covered_city(scratch, orbit);
        app.init_resource::<CityScale>()
            .insert_resource(PayAndWork::shipped());
        add(&mut app);
        uncover(&mut app);
        let mut sim = testkit::home();
        testkit::start_day1(&mut sim);
        testkit::act(&mut sim, HomeAction::PlaceShelf { plot: PLOT });
        testkit::run_to_tick(&mut sim, NOON);
        let mut game = app.world_mut().resource_mut::<HomeGame>();
        game.sim = sim;
        game.speed = HomeSpeed::One;
        run_for(&mut app, 2);
        (app, plot)
    }

    fn loudest(app: &mut App) -> f32 {
        heard(app).into_iter().fold(0., f32::max)
    }

    fn ears(app: &mut App) -> Vec3 {
        let world = app.world_mut();
        let mut ears = world.query_filtered::<&Transform, With<SpatialListener>>();
        ears.single(world).unwrap().translation
    }

    #[test]
    fn whoever_looks_at_the_greenhouse_in_the_city_hears_the_work_from_there() {
        let scratch = Scratch::new("work-in-the-city");
        let (mut app, plot) = greenhouse_in_the_city(&scratch);
        assert!(loudest(&mut app) > 0.5);
        assert_eq!(ears(&mut app), plot);
        let world = app.world_mut();
        let mut places = world.query_filtered::<&Transform, With<AtWork>>();
        assert!(places.iter(world).all(|place| place.translation == plot));
    }

    /// As `on_foot::eye` does it: the walk holds the rig and moves the camera itself, and
    /// `OrbitView` keeps the focus from before.
    fn walk_with_the_eye_at(app: &mut App, eye: Transform) {
        let world = app.world_mut();
        let mut cameras = world.query::<(&mut OrbitCamera, &mut Transform)>();
        let (mut orbit, mut camera) = cameras.single_mut(world).unwrap();
        orbit.0.focus = eye.translation.to_array();
        *camera = eye;
    }

    #[test]
    fn whoever_walks_by_the_greenhouse_hears_it_alike_whichever_way_they_look() {
        let scratch = Scratch::new("work-on-foot");
        let (mut app, plot) = greenhouse_in_the_city(&scratch);
        let world = app.world_mut();
        let mut cameras = world.query::<&mut OrbitCamera>();
        cameras.single_mut(world).unwrap().0.focus = (plot + Vec3::Z * 500.).to_array();
        run_for(&mut app, 1);
        app.configure_sets(PostUpdate, OrbitCameraSystems.run_if(|| false));

        let eyes = plot + Vec3::new(20., 5., 0.);
        for quarters in 0..4 {
            let turn = Quat::from_rotation_y(FRAC_PI_2 * quarters as f32);
            walk_with_the_eye_at(
                &mut app,
                Transform::from_translation(eyes).with_rotation(turn),
            );
            run_for(&mut app, 2);
            assert!(loudest(&mut app) > 0.99, "after {quarters} quarter turns");
            assert_eq!(ears(&mut app), eyes);
        }
    }

    #[test]
    fn farther_away_is_quieter_and_out_of_reach_is_silent() {
        let (mut app, at) = building_site();
        run_for(&mut app, 2);
        let near = heard(&mut app)[0];
        let scale = *app.world().resource::<CityScale>();
        hear_from(&mut app, hearer_at(at + Vec3::Y * scale.metres(100.)));
        run_for(&mut app, 1);
        let far = heard(&mut app)[0];
        assert!(near > 0.9 && far > 0. && far < near * 0.5, "{near} {far}");
        hear_from(&mut app, hearer_at(at + Vec3::Y * scale.metres(260.)));
        run_for(&mut app, 10);
        assert!(heard(&mut app).is_empty());
    }

    #[test]
    fn a_stopped_clock_the_night_and_open_settings_silence_the_workers() {
        let (mut app, at) = building_site();
        let eye = at + Vec3::Y * 10.;
        let day = hearer_at(eye);
        let silences = [
            Hearer {
                clock_runs: false,
                ..day
            },
            Hearer { hour: 19., ..day },
            Hearer { hour: 6.9, ..day },
        ];
        for silence in silences {
            hear_from(&mut app, day);
            run_for(&mut app, 10);
            assert!(!heard(&mut app).is_empty(), "{silence:?}");
            hear_from(&mut app, silence);
            run_for(&mut app, 2);
            assert!(heard(&mut app).is_empty(), "{silence:?}");
            hear_from(&mut app, day);
            run_for(&mut app, 1);
            assert_eq!(heard(&mut app).len(), 1, "at once after {silence:?}");
        }
        hear_from(&mut app, day);
        run_for(&mut app, 10);
        app.insert_resource(SettingsOpen);
        run_for(&mut app, 2);
        assert!(heard(&mut app).is_empty());
    }

    #[test]
    fn a_pause_follows_each_sound_that_ends() {
        let sounds = PayAndWork::shipped().work;
        let (least, most) = (f64::from(sounds.pause_s.0), f64::from(sounds.pause_s.1));
        let mut crews = Crews::new(SEED);
        let mut next = |here, now_s| crews.next_sound(Vec3::ZERO, here, &[], now_s, &sounds);
        assert!(next(0, 0.).is_some(), "work begins at once");
        assert_eq!(next(1, 0.1), None);
        // It ends much later, and no other began meanwhile.
        assert_eq!(next(0, ENDED_S), None);
        assert_eq!(next(0, ENDED_S + least - 0.1), None);
        assert!(next(0, ENDED_S + most).is_some());
    }

    /// What begins at each of `places` in `looks` looks, each later than any pause between two
    /// sounds; one plays at the place before, and all the others of the same look.
    fn begun(places: &[Vec3], looks: usize) -> Vec<Vec<String>> {
        let sounds = PayAndWork::shipped().work;
        let mut crews = Crews::new(SEED);
        let one_look = |look: usize| {
            let now_s = look as f64 * LOOK_S;
            let mut heard = vec![];
            for &at in places {
                if look > 1 {
                    let ended_s = now_s - LOOK_S / 2.;
                    assert_eq!(crews.next_sound(at, 0, &heard, ended_s, &sounds), None);
                }
                let clip = crews.next_sound(at, 0, &heard, now_s, &sounds);
                heard.extend(clip);
            }
            assert_eq!(heard.len(), places.len(), "one begins at each place");
            heard
        };
        (1..=looks).map(one_look).collect()
    }

    fn is_a_voice(clip: &str) -> bool {
        PayAndWork::shipped()
            .work
            .voices
            .clips
            .iter()
            .any(|voice| voice == clip)
    }

    #[test]
    fn no_recording_comes_twice_in_a_row_at_a_place_and_all_of_them_come() {
        let heard = begun(&[Vec3::ZERO], LOOKS).concat();
        assert!(heard.windows(2).all(|pair| pair[0] != pair[1]));
        let work = PayAndWork::shipped().work;
        for clip in work.clips.iter().chain(&work.voices.clips) {
            assert!(heard.contains(clip), "{clip} never came");
        }
    }

    #[test]
    fn places_side_by_side_never_begin_the_same_recording_together() {
        for together in begun(&[Vec3::ZERO, Vec3::X, Vec3::Y], LOOKS) {
            for (index, clip) in together.iter().enumerate() {
                assert!(!together[..index].contains(clip), "{together:?}");
            }
        }
    }

    #[test]
    fn the_workers_call_rarely_however_many_places_there_are() {
        let least_s = f64::from(PayAndWork::shipped().work.voices.pause_s.0);
        for places in [&[Vec3::ZERO][..], &[Vec3::ZERO, Vec3::X, Vec3::Y]] {
            let heard = begun(places, LOOKS);
            let calls: Vec<usize> = (0..heard.len())
                .filter(|&look| heard[look].iter().any(|clip| is_a_voice(clip)))
                .collect();
            assert!(calls[0] > 0, "nobody calls at the start");
            for pair in calls.windows(2) {
                assert!((pair[1] - pair[0]) as f64 * LOOK_S >= least_s);
            }
            let most = heard.len() as f64 * LOOK_S / least_s;
            assert!(calls.len() > 10 && (calls.len() as f64) < most);
        }
    }

    #[test]
    fn work_taken_up_again_is_heard_at_once_and_with_another_recording() {
        let sounds = PayAndWork::shipped().work;
        let mut crews = Crews::new(SEED);
        let mut before = crews.next_sound(Vec3::ZERO, 0, &[], 0., &sounds);
        for step in 1..LOOKS {
            crews.rest_except(&[]);
            let now = crews.next_sound(Vec3::ZERO, 0, &[], step as f64 * 0.1, &sounds);
            assert!(now.is_some() && now != before, "{now:?} after {before:?}");
            before = now;
        }
    }
}
