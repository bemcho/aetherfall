//! People at work are heard where something is being built, while Home's clock runs, in their
//! hours and near enough. Only the view: no rule knows of them.
use af_home::{data::HomeData, ledger::Ledger, time::Day};
use bevy::{audio::SpatialScale, ecs::system::SystemParam, prelude::*};
use gt_settings::{BaseVolume, SettingsOpen, VolumeChannel};
use gt_sound::gain;
use gt_synth::XorShift64;

use super::{PayAndWork, WorkSounds, path_of, volume_of};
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

/// Something that is being built: where in the city, and the day at whose dawn it stands.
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

/// A sound of work that plays. Its level moves between 0 and 1 as the work is taken up or rests.
#[derive(Component)]
struct AtWork {
    at: Vec3,
    clip: usize,
    level: f32,
}

#[derive(Resource)]
struct WorkClips(Vec<Handle<AudioSource>>);

/// When the next sound may begin at a place, and how many played there at the last look.
struct Place {
    at: Vec3,
    next_s: f64,
    playing: usize,
}

struct Crews {
    random: XorShift64,
    places: Vec<Place>,
}

impl Default for Crews {
    fn default() -> Self {
        Self {
            random: XorShift64::new(0x51e7_a11e),
            places: vec![],
        }
    }
}

impl Crews {
    /// Forgets where the work rests or is done: taken up again, it is heard at once.
    fn keep_only(&mut self, at_work: &[Vec3]) {
        self.places.retain(|place| at_work.contains(&place.at));
    }

    /// The sound that begins at `at` now, if one does. A pause follows each that begins or ends.
    fn next_sound(
        &mut self,
        at: Vec3,
        playing: &[usize],
        now_s: f64,
        sounds: &WorkSounds,
    ) -> Option<usize> {
        let pause_s =
            sounds.pause_s.0 + self.random.next_f32() * (sounds.pause_s.1 - sounds.pause_s.0);
        let free: Vec<usize> = (0..sounds.clips.len())
            .filter(|clip| !playing.contains(clip))
            .collect();
        let drawn = (self.random.next_f32() * free.len() as f32) as usize;
        let place = self.place(at);
        if playing.len() < place.playing {
            place.next_s = now_s + f64::from(pause_s);
        }
        place.playing = playing.len();
        if playing.len() >= sounds.at_once || now_s < place.next_s {
            return None;
        }
        place.next_s = now_s + f64::from(pause_s);
        place.playing += 1;
        free.get(drawn.min(free.len().saturating_sub(1))).copied()
    }

    fn place(&mut self, at: Vec3) -> &mut Place {
        let known = self.places.iter().position(|place| place.at == at);
        let index = known.unwrap_or_else(|| {
            self.places.push(Place {
                at,
                next_s: 0.,
                playing: 0,
            });
            self.places.len() - 1
        });
        &mut self.places[index]
    }
}

/// How loud work at `at` is for `hearer`, from 0 to 1.
fn loudness(at: Vec3, hearer: &Hearer, reach: f32) -> f32 {
    gain(hearer.eye.distance(hearer.root + at), reach)
}

fn in_working_hours(hour: f32, (begin, end): (f32, f32)) -> bool {
    (begin..end).contains(&hour)
}

pub(super) fn add(app: &mut App) {
    let clips = &app.world().resource::<PayAndWork>().work.clips;
    let server = app.world().resource::<AssetServer>();
    let clips = clips
        .iter()
        .map(|clip| server.load(path_of(clip)))
        .collect();
    app.insert_resource(WorkClips(clips)).add_systems(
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

type Voices<'w, 's> = Query<'w, 's, (Entity, &'static mut AtWork, &'static mut BaseVolume)>;

fn mix(
    mut commands: Commands,
    time: Res<Time<Real>>,
    site: Site,
    clips: Res<WorkClips>,
    mut crews: Local<Crews>,
    mut voices: Voices,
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
    crews.keep_only(&places);
    let step = time.delta_secs() / FADE_S;
    fade(&mut commands, &mut voices, &places, step);
    for (_, voice, mut volume) in &mut voices {
        let near = loudness(voice.at, &hearer, reach);
        volume.set_if_neq(BaseVolume(volume_of(sounds.volume_db) * voice.level * near));
    }
    let now_s = time.elapsed_secs_f64();
    for at in places {
        let here = voices.iter().filter(|(_, voice, _)| voice.at == at);
        let playing: Vec<usize> = here.map(|(_, voice, _)| voice.clip).collect();
        if let Some(clip) = crews.next_sound(at, &playing, now_s, sounds) {
            info!("Home sound: {} at work", sounds.clips[clip]);
            commands.spawn(voice_of(clip, clips.0[clip].clone(), at, &hearer, reach));
        }
    }
}

/// Brings the sounds of `places` up and lets all others go.
fn fade(commands: &mut Commands, voices: &mut Voices, places: &[Vec3], step: f32) {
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
fn voice_of(
    clip: usize,
    recording: Handle<AudioSource>,
    at: Vec3,
    hearer: &Hearer,
    reach: f32,
) -> impl Bundle {
    (
        AtWork {
            at,
            clip,
            level: 0.,
        },
        HomeScene,
        AudioPlayer(recording),
        // The gain is ours: within reach the scale leaves only the side it comes from.
        PlaybackSettings::DESPAWN
            .with_spatial(true)
            .with_spatial_scale(SpatialScale::new(1. / reach)),
        VolumeChannel(AMBIENCE.into()),
        BaseVolume(0.),
        Transform::from_translation(hearer.root + at),
    )
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use af_home::{command::HomeAction, ids::PlotId, testkit, time::dawn_of};
    use bevy::time::TimeUpdateStrategy;

    use super::*;
    use crate::home::home_app_mounting;

    const PLOT: PlotId = PlotId(0);
    const ENDED_S: f64 = 100.;

    fn hearer_at(eye: Vec3) -> Hearer {
        Hearer {
            root: Vec3::ZERO,
            eye,
            hour: 12.,
            clock_runs: true,
        }
    }

    /// A Month with a greenhouse begun on day 1, heard from right above its Plot.
    fn building_site() -> (App, Vec3) {
        let mut sim = testkit::home();
        testkit::dismiss_start_card(&mut sim);
        testkit::act(&mut sim, HomeAction::PlaceShelf { plot: PLOT });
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
        let mut crews = Crews::default();
        let mut next =
            |playing: &[usize], now_s| crews.next_sound(Vec3::ZERO, playing, now_s, &sounds);
        let first = next(&[], 0.).expect("work begins at once");
        assert_eq!(next(&[first], 0.1), None);
        // It ends much later, and no other began meanwhile.
        assert_eq!(next(&[], ENDED_S), None);
        assert_eq!(next(&[], ENDED_S + least - 0.1), None);
        assert!(next(&[], ENDED_S + most).is_some());
    }
}
