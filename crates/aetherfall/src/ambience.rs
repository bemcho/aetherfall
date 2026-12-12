//! Piano Rain → Futurescapes and Undertow share one player across state changes.

use std::{iter::Take, time::Duration};

use bevy::{
    audio::{AddAudioSource, AudioPlugin, ChannelCount, Decodable, Sample, SampleRate, Source},
    prelude::*,
};
use gt_settings::{BaseVolume, SettingsOpen, VolumeChannel};

use crate::{
    AppState, Flags,
    pause::{MatchPhase, pause_closed},
};

pub(crate) const AMBIENCE: &str = "ambience";
// M18 Task 8, A18-4 and the duration of one travel leg.
const AMBIENT_VOLUME: f32 = 0.5;
const FADE_SECONDS: f32 = 1.5;
const HOME_FRAMES: usize = 18_432_000;
const BATTLE_FRAMES: usize = 14_400_000;

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
enum AmbienceKind {
    Home,
    Battle,
}

#[derive(Resource)]
struct AmbienceClips {
    home: Handle<AmbienceSource>,
    battle: Handle<AmbienceSource>,
}

pub(crate) fn add_ambience(app: &mut App, flags: &Flags) {
    if flags.no_sound || !app.world().contains_resource::<Assets<AudioSource>>() {
        return;
    }
    if app.is_plugin_added::<AudioPlugin>() {
        app.add_audio_source::<AmbienceSource>();
    } else {
        // Headless apps can exercise the mixer without opening an audio device.
        app.init_resource::<Assets<AmbienceSource>>();
    }
    let home = app
        .world_mut()
        .resource_mut::<Assets<AmbienceSource>>()
        .add(clip(
            include_bytes!("../../../assets/audio/home-ambience.ogg"),
            HOME_FRAMES,
        ));
    let battle = app
        .world_mut()
        .resource_mut::<Assets<AmbienceSource>>()
        .add(clip(
            include_bytes!("../../../assets/audio/undertow-bass.ogg"),
            BATTLE_FRAMES,
        ));
    app.insert_resource(AmbienceClips { home, battle })
        .add_systems(Update, mix_ambience);
}

#[derive(Asset, TypePath)]
struct AmbienceSource(AudioSource, usize);

fn clip(bytes: &[u8], frames: usize) -> AmbienceSource {
    AmbienceSource(
        AudioSource {
            bytes: bytes.into(),
        },
        frames,
    )
}

impl Decodable for AmbienceSource {
    type Decoder = AmbienceDecoder;

    fn decoder(&self) -> Self::Decoder {
        let decoder = self.0.decoder();
        let channels = decoder.channels();
        let sample_rate = decoder.sample_rate();
        // Vorbis decoders can yield trailing packet padding. Stop at each master's
        // exact frame count so the loop wraps without an extra tail.
        AmbienceDecoder {
            samples: decoder.take(self.1 * usize::from(channels.get())),
            channels,
            sample_rate,
            duration: Duration::from_secs((self.1 / 48_000) as u64),
        }
    }
}

struct AmbienceDecoder {
    samples: Take<<AudioSource as Decodable>::Decoder>,
    channels: ChannelCount,
    sample_rate: SampleRate,
    duration: Duration,
}

impl Iterator for AmbienceDecoder {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        self.samples.next()
    }
}

impl Source for AmbienceDecoder {
    fn current_span_len(&self) -> Option<usize> {
        // Channel count and sample rate stay constant through the end of the clip.
        None
    }

    fn channels(&self) -> ChannelCount {
        self.channels
    }

    fn sample_rate(&self) -> SampleRate {
        self.sample_rate
    }

    fn total_duration(&self) -> Option<Duration> {
        Some(self.duration)
    }
}

type Bed<'w, 's> = Query<
    'w,
    's,
    (Entity, &'static mut BaseVolume, &'static AmbienceKind),
    With<AudioPlayer<AmbienceSource>>,
>;

fn mix_ambience(
    mut commands: Commands,
    state: Res<State<AppState>>,
    phase: Option<Res<State<MatchPhase>>>,
    settings: Option<Res<SettingsOpen>>,
    time: Res<Time<Real>>,
    sources: Res<AmbienceClips>,
    mut bed: Bed,
) {
    let target = if *state.get() == AppState::Loading {
        None
    } else if *state.get() == AppState::Match && pause_closed(phase) && settings.is_none() {
        Some(AmbienceKind::Battle)
    } else {
        Some(AmbienceKind::Home)
    };
    let step = AMBIENT_VOLUME * time.delta_secs() / FADE_SECONDS;
    if let Ok((entity, mut volume, kind)) = bed.single_mut() {
        if target == Some(*kind) {
            let level = (volume.0 + step).min(AMBIENT_VOLUME);
            volume.set_if_neq(BaseVolume(level));
        } else if volume.0 <= step {
            commands.entity(entity).despawn();
        } else {
            volume.0 -= step;
        }
    } else if let Some(kind) = target {
        let source = match kind {
            AmbienceKind::Home => sources.home.clone(),
            AmbienceKind::Battle => sources.battle.clone(),
        };
        commands.spawn((
            kind,
            AudioPlayer(source),
            PlaybackSettings::LOOP,
            BaseVolume(step.min(AMBIENT_VOLUME)),
            VolumeChannel(AMBIENCE.into()),
        ));
    }
}

#[cfg(test)]
mod tests {
    use bevy::{audio::PlaybackMode, state::app::StatesPlugin, time::TimeUpdateStrategy};

    use super::*;

    #[test]
    fn both_ambiences_decode_to_their_exact_stereo_master_lengths() {
        let app = menu(&[]);
        let world = app.world();
        let clips = world.resource::<AmbienceClips>();
        let assets = world.resource::<Assets<AmbienceSource>>();
        for (handle, frames) in [(&clips.home, HOME_FRAMES), (&clips.battle, BATTLE_FRAMES)] {
            let decoder = assets.get(handle).unwrap().decoder();
            assert_eq!(decoder.sample_rate().get(), 48_000);
            assert_eq!(decoder.channels().get(), 2);
            assert_eq!(
                decoder.total_duration(),
                Some(Duration::from_secs((frames / 48_000) as u64))
            );
            assert_eq!(decoder.count(), frames * 2);
        }
    }

    fn menu(args: &[String]) -> App {
        let mut app = App::new();
        let half_fade = Duration::from_millis(750);
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .insert_resource(TimeUpdateStrategy::ManualDuration(half_fade))
            .init_resource::<Assets<AudioSource>>()
            .insert_state(AppState::Menu)
            .add_sub_state::<MatchPhase>();
        add_ambience(&mut app, &crate::args::parse(args).unwrap());
        app.update();
        app.update();
        app.update();
        app
    }

    fn player(app: &mut App, kind: AmbienceKind, level: f32) -> Entity {
        let world = app.world_mut();
        let mut players = world.query_filtered::<Entity, With<AudioPlayer<AmbienceSource>>>();
        let entity = players.single(world).unwrap();
        let player = world.entity(entity);
        assert!(player.contains::<AudioPlayer<AmbienceSource>>());
        assert_eq!(player.get::<AmbienceKind>(), Some(&kind));
        assert_eq!(player.get::<VolumeChannel>().unwrap().0, "ambience");
        assert_eq!(player.get::<BaseVolume>().unwrap().0, level);
        let playback = player.get::<PlaybackSettings>().unwrap();
        assert!(matches!(playback.mode, PlaybackMode::Loop));
        assert_eq!(playback.start_position, None);
        assert_eq!(playback.duration, None);
        entity
    }

    fn bed(app: &mut App, level: f32) -> Entity {
        player(app, AmbienceKind::Home, level)
    }

    fn battle(app: &mut App, level: f32) -> Entity {
        player(app, AmbienceKind::Battle, level)
    }

    fn silent(app: &mut App) {
        let world = app.world_mut();
        assert_eq!(world.query::<&PlaybackSettings>().iter(world).count(), 0);
    }

    #[test]
    fn battle_music_replaces_home_bed_and_returns_for_pause_settings_and_results() {
        let mut app = menu(&[]);
        let home = bed(&mut app, 0.5);
        app.insert_resource(SettingsOpen);
        app.update();
        assert_eq!(bed(&mut app, 0.5), home);
        app.world_mut().remove_resource::<SettingsOpen>();
        app.insert_resource(NextState::Pending(AppState::Match));
        app.update();
        assert_eq!(bed(&mut app, 0.25), home);
        app.update();
        silent(&mut app);
        app.update();
        let music = battle(&mut app, 0.25);
        app.update();
        assert_eq!(battle(&mut app, 0.5), music);

        app.insert_resource(NextState::Pending(MatchPhase::PauseMenu));
        app.update();
        assert_eq!(battle(&mut app, 0.25), music);
        app.update();
        silent(&mut app);
        app.update();
        let paused_home = bed(&mut app, 0.25);
        app.update();
        assert_eq!(bed(&mut app, 0.5), paused_home);

        app.insert_resource(NextState::Pending(MatchPhase::Running));
        app.update();
        assert_eq!(bed(&mut app, 0.25), paused_home);
        app.update();
        silent(&mut app);
        app.update();
        let resumed = battle(&mut app, 0.25);
        app.update();
        assert_eq!(battle(&mut app, 0.5), resumed);

        app.insert_resource(SettingsOpen);
        app.update();
        assert_eq!(battle(&mut app, 0.25), resumed);
        app.update();
        silent(&mut app);
        app.update();
        let settings_home = bed(&mut app, 0.25);
        app.update();
        assert_eq!(bed(&mut app, 0.5), settings_home);
        app.world_mut().remove_resource::<SettingsOpen>();
        app.update();
        assert_eq!(bed(&mut app, 0.25), settings_home);
        app.update();
        silent(&mut app);
        app.update();
        let resumed = battle(&mut app, 0.25);
        app.update();
        assert_eq!(battle(&mut app, 0.5), resumed);

        app.insert_resource(NextState::Pending(AppState::Results));
        app.update();
        assert_eq!(battle(&mut app, 0.25), resumed);
        app.update();
        silent(&mut app);
        app.update();
        let results = bed(&mut app, 0.25);
        app.update();
        assert_eq!(bed(&mut app, 0.5), results);
        app.insert_resource(NextState::Pending(AppState::Menu));
        app.update();
        assert_eq!(bed(&mut app, 0.5), results);
    }

    #[test]
    fn rapid_resume_reverses_the_fade_without_spawning_a_second_player() {
        let mut app = menu(&[]);
        app.insert_resource(NextState::Pending(AppState::Match));
        app.update();
        app.update();
        silent(&mut app);
        app.update();
        let battle_player = battle(&mut app, 0.25);
        app.update();
        assert_eq!(battle(&mut app, 0.5), battle_player);

        app.insert_resource(NextState::Pending(MatchPhase::PauseMenu));
        app.update();
        assert_eq!(battle(&mut app, 0.25), battle_player);
        app.insert_resource(NextState::Pending(MatchPhase::Running));
        app.update();
        assert_eq!(battle(&mut app, 0.5), battle_player);
        let world = app.world_mut();
        let mut players = world.query_filtered::<Entity, With<AudioPlayer<AmbienceSource>>>();
        assert_eq!(players.iter(world).count(), 1);
    }

    #[test]
    fn ambience_slider_mutes_each_track_without_restarting_it() {
        let scratch = crate::tests::Scratch::new("ambience-volume");
        let mut app = crate::tests::base_app(&scratch, &[]);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            750,
        )))
        .init_asset::<AudioSource>()
        .insert_state(AppState::Menu);
        add_ambience(&mut app, &crate::args::parse(&[]).unwrap());
        for _ in 0..32 {
            app.update();
        }
        let player = bed(&mut app, 0.5);
        for value in [0.0, 1.0] {
            app.world_mut().write_message(gt_settings::SetVolume {
                channel: "ambience".into(),
                value,
            });
            app.update();
            assert_eq!(bed(&mut app, 0.5), player);
            let playback = app.world().get::<PlaybackSettings>(player).unwrap();
            assert_eq!(playback.volume.to_linear(), 0.5 * value);
        }

        app.insert_resource(NextState::Pending(AppState::Match));
        for _ in 0..4 {
            app.update();
        }
        let music = battle(&mut app, 0.5);
        for value in [0.0, 1.0] {
            app.world_mut().write_message(gt_settings::SetVolume {
                channel: "ambience".into(),
                value,
            });
            app.update();
            assert_eq!(battle(&mut app, 0.5), music);
            let playback = app.world().get::<PlaybackSettings>(music).unwrap();
            assert_eq!(playback.volume.to_linear(), 0.5 * value);
        }
    }

    #[test]
    fn ambience_skips_the_clip_when_sound_is_disabled() {
        let mut app = menu(&["--no-sound".into()]);
        silent(&mut app);
        assert!(app.world().resource::<Assets<AudioSource>>().is_empty());
        assert!(!app.world().contains_resource::<Assets<AmbienceSource>>());
    }
}
