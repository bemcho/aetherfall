//! One soft pulse and one Count bell at each dawn of live Home play. The bed under them is
//! `ambience`'s.

use af_home::{command::HomeEvent, time::Day};
use bevy::prelude::*;
use gt_settings::{BaseVolume, SettingsOpen, VolumeChannel};

use super::{HomeScene, HomeSystems, driver::HomeEventMsg, sounds::HomeSound};
use crate::{AppState, ambience::AMBIENCE, args::Flags};

/// A dawn cue that still sounds.
#[derive(Component)]
struct DawnSound;

#[derive(Resource)]
struct HomeClips {
    pulse: Handle<AudioSource>,
    bell: Handle<AudioSource>,
}

impl HomeClips {
    fn new(sources: &mut Assets<AudioSource>) -> Self {
        let mut add = |sound: HomeSound| {
            sources.add(AudioSource {
                bytes: sound.clip(),
            })
        };
        Self {
            pulse: add(HomeSound::Pulse),
            bell: add(HomeSound::Bell),
        }
    }

    fn source(&self, sound: HomeSound) -> Handle<AudioSource> {
        match sound {
            HomeSound::Pulse => self.pulse.clone(),
            HomeSound::Bell => self.bell.clone(),
        }
    }
}

/// The newest day this Home visit has seen begin, rung or missed.
#[derive(Resource, Default)]
struct LastDawn(Option<Day>);

pub(super) fn add_home_audio(app: &mut App, flags: &Flags) {
    if flags.no_sound {
        return;
    }
    let Some(mut sources) = app.world_mut().get_resource_mut::<Assets<AudioSource>>() else {
        return;
    };
    let clips = HomeClips::new(&mut sources);
    app.insert_resource(clips)
        .init_resource::<LastDawn>()
        .add_systems(OnEnter(AppState::Home), forget_the_last_visit)
        .add_systems(Update, ring_the_dawn.in_set(HomeSystems::Sync));
}

/// A new Month or a reloaded one can begin a day number the last visit already rang.
fn forget_the_last_visit(mut last: ResMut<LastDawn>) {
    *last = LastDawn::default();
}

/// Rings the newest unseen dawn in place of any cue still sounding. It reads the messages while
/// Settings is open too, so a dawn missed then does not ring late.
fn ring_the_dawn(
    mut commands: Commands,
    mut events: MessageReader<HomeEventMsg>,
    settings: Option<Res<SettingsOpen>>,
    clips: Res<HomeClips>,
    mut last: ResMut<LastDawn>,
    sounding: Query<Entity, With<DawnSound>>,
) {
    let newest = events.read().filter_map(day_begun).max();
    let Some(day) = newest.filter(|&day| Some(day) > last.0) else {
        return;
    };
    last.0 = Some(day);
    if settings.is_some() {
        return;
    }
    for cue in &sounding {
        commands.entity(cue).despawn();
    }
    for sound in HomeSound::ALL {
        commands.spawn((
            DawnSound,
            HomeScene,
            AudioPlayer(clips.source(sound)),
            PlaybackSettings::DESPAWN,
            BaseVolume(sound.volume()),
            VolumeChannel(AMBIENCE.into()),
        ));
    }
    info!("Home sound: dawn of day {day}");
}

fn day_begun(message: &HomeEventMsg) -> Option<Day> {
    match message.event {
        HomeEvent::DayBegan { day } => Some(day),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use af_home::testkit::home;
    use bevy::audio::PlaybackMode;

    use super::*;
    use crate::{
        args,
        home::{driver::HomeGame, home_app_mounting, live_home_app},
        tests::{Scratch, launch_app_with},
    };

    /// Home with its clock paused and the dawn sounds mounted, launched with `args`.
    fn quiet_home(args: &[&str]) -> App {
        let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        let flags = args::parse(&args).unwrap();
        home_app_mounting(home(), |app| {
            app.init_asset::<AudioSource>();
            add_home_audio(app, &flags);
        })
    }

    fn begin_day(app: &mut App, day: Day) {
        let tick = app.world().resource::<HomeGame>().sim.tick();
        app.world_mut().write_message(HomeEventMsg {
            tick,
            event: HomeEvent::DayBegan { day },
        });
        app.update();
    }

    fn enter(app: &mut App, state: AppState) {
        app.insert_resource(NextState::Pending(state));
        app.update();
        assert_eq!(*app.world().resource::<State<AppState>>().get(), state);
    }

    fn cues(app: &mut App) -> Vec<Entity> {
        let world = app.world_mut();
        let mut cues: Vec<Entity> = world
            .query_filtered::<Entity, With<DawnSound>>()
            .iter(world)
            .collect();
        cues.sort();
        cues
    }

    fn cue_bytes(app: &App, cue: Entity) -> Arc<[u8]> {
        let player = app.world().get::<AudioPlayer<AudioSource>>(cue).unwrap();
        let sources = app.world().resource::<Assets<AudioSource>>();
        sources.get(&player.0).unwrap().bytes.clone()
    }

    /// One pulse and one bell sound, and no other cue. Returns them.
    fn assert_one_pulse_and_one_bell(app: &mut App) -> Vec<Entity> {
        let cues = cues(app);
        assert_eq!(cues.len(), HomeSound::ALL.len());
        for sound in HomeSound::ALL {
            let clip = sound.clip();
            let playing = cues.iter().filter(|&&cue| cue_bytes(app, cue) == clip);
            assert_eq!(playing.count(), 1, "{sound:?}");
        }
        cues
    }

    fn loops(app: &mut App) -> usize {
        let world = app.world_mut();
        world
            .query::<&PlaybackSettings>()
            .iter(world)
            .filter(|playback| matches!(playback.mode, PlaybackMode::Loop))
            .count()
    }

    #[test]
    fn no_sound_adds_no_home_sound() {
        let mut app = quiet_home(&["--no-sound"]);
        begin_day(&mut app, 2);
        assert!(cues(&mut app).is_empty());
        assert!(!app.world().contains_resource::<HomeClips>());
        assert!(app.world().resource::<Assets<AudioSource>>().is_empty());
    }

    #[test]
    fn each_dawn_plays_one_pulse_and_one_bell_on_the_ambience_channel() {
        let mut app = quiet_home(&[]);
        assert!(cues(&mut app).is_empty());
        begin_day(&mut app, 2);
        for cue in assert_one_pulse_and_one_bell(&mut app) {
            let bytes = cue_bytes(&app, cue);
            let sound = HomeSound::ALL.into_iter().find(|s| s.clip() == bytes);
            let cue = app.world().entity(cue);
            assert_eq!(cue.get::<VolumeChannel>().unwrap().0, "ambience");
            assert_eq!(cue.get::<BaseVolume>().unwrap().0, sound.unwrap().volume());
            let playback = cue.get::<PlaybackSettings>().unwrap();
            assert!(matches!(playback.mode, PlaybackMode::Despawn));
            assert!(cue.contains::<HomeScene>());
        }
    }

    #[test]
    fn a_dawn_seen_twice_rings_once() {
        let mut app = quiet_home(&[]);
        begin_day(&mut app, 16);
        let rung = assert_one_pulse_and_one_bell(&mut app);
        begin_day(&mut app, 16);
        assert_eq!(cues(&mut app), rung);
    }

    #[test]
    fn a_second_dawn_during_the_cues_replaces_them() {
        let mut app = quiet_home(&[]);
        begin_day(&mut app, 2);
        let first = assert_one_pulse_and_one_bell(&mut app);
        begin_day(&mut app, 3);
        let second = assert_one_pulse_and_one_bell(&mut app);
        assert!(second.iter().all(|cue| !first.contains(cue)));
    }

    #[test]
    fn a_second_visit_rings_a_day_the_first_one_rang() {
        let mut app = quiet_home(&[]);
        begin_day(&mut app, 2);
        assert_one_pulse_and_one_bell(&mut app);
        enter(&mut app, AppState::Menu);
        assert!(cues(&mut app).is_empty(), "the cues leave with Home");
        enter(&mut app, AppState::Home);
        assert!(cues(&mut app).is_empty());
        begin_day(&mut app, 2);
        assert_one_pulse_and_one_bell(&mut app);
    }

    #[test]
    fn a_dawn_missed_under_settings_does_not_ring_late() {
        let mut app = quiet_home(&[]);
        app.insert_resource(SettingsOpen);
        begin_day(&mut app, 2);
        assert!(cues(&mut app).is_empty());
        app.world_mut().remove_resource::<SettingsOpen>();
        app.update();
        begin_day(&mut app, 2);
        assert!(cues(&mut app).is_empty());
        begin_day(&mut app, 3);
        assert_one_pulse_and_one_bell(&mut app);
    }

    #[test]
    fn the_first_dawn_of_a_live_month_rings_over_one_ambience_bed() {
        const FRAMES_TO_THE_FIRST_STEP: usize = 20;

        let scratch = Scratch::new("home-audio-live-dawn");
        let mut app = live_home_app(&scratch, |app| {
            app.init_asset::<AudioSource>();
        });
        for _ in 0..FRAMES_TO_THE_FIRST_STEP {
            app.update();
        }
        assert_one_pulse_and_one_bell(&mut app);
        assert_eq!(loops(&mut app), 1);
    }

    #[test]
    fn the_rock_city_preview_does_not_ring() {
        let scratch = Scratch::new("home-audio-rock-city");
        let mut app = launch_app_with(&scratch, &[], |app| {
            app.init_asset::<AudioSource>();
        });
        app.update();
        begin_day(&mut app, 3);
        assert!(cues(&mut app).is_empty());
        assert_eq!(loops(&mut app), 1);
    }
}
