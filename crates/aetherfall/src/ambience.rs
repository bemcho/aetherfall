//! Piano Rain → Futurescapes stays on the same player across non-battle screens.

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
const MASTER_FRAMES: usize = 18_432_000;

#[derive(Component)]
struct HomeAmbience;

#[derive(Resource)]
struct AmbienceClip(Handle<AmbienceSource>);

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
    let handle = app
        .world_mut()
        .resource_mut::<Assets<AmbienceSource>>()
        .add(clip());
    app.insert_resource(AmbienceClip(handle))
        .add_systems(Update, mix_ambience);
}

#[derive(Asset, TypePath)]
struct AmbienceSource(AudioSource);

fn clip() -> AmbienceSource {
    AmbienceSource(AudioSource {
        bytes: include_bytes!("../../../assets/audio/home-ambience.ogg")
            .as_slice()
            .into(),
    })
}

impl Decodable for AmbienceSource {
    type Decoder = AmbienceDecoder;

    fn decoder(&self) -> Self::Decoder {
        let decoder = self.0.decoder();
        let channels = decoder.channels();
        let sample_rate = decoder.sample_rate();
        // The bundled Ogg's final packet declares 192 frames of discard padding.
        // Bevy's Vorbis decoder yields them, so stop at the master's exact frame count.
        AmbienceDecoder {
            samples: decoder.take(MASTER_FRAMES * usize::from(channels.get())),
            channels,
            sample_rate,
        }
    }
}

struct AmbienceDecoder {
    samples: Take<<AudioSource as Decodable>::Decoder>,
    channels: ChannelCount,
    sample_rate: SampleRate,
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
        Some(Duration::from_secs(384))
    }
}

type Bed<'w, 's> = Query<'w, 's, (Entity, &'static mut BaseVolume), With<HomeAmbience>>;

fn mix_ambience(
    mut commands: Commands,
    state: Res<State<AppState>>,
    phase: Option<Res<State<MatchPhase>>>,
    settings: Option<Res<SettingsOpen>>,
    time: Res<Time<Real>>,
    source: Res<AmbienceClip>,
    mut bed: Bed,
) {
    // Home and its research views share the same rule as Menu and Results.
    let in_battle = *state.get() == AppState::Match && pause_closed(phase) && settings.is_none();
    let playing = *state.get() != AppState::Loading && !in_battle;
    let step = AMBIENT_VOLUME * time.delta_secs() / FADE_SECONDS;
    if let Ok((entity, mut volume)) = bed.single_mut() {
        if playing {
            let level = (volume.0 + step).min(AMBIENT_VOLUME);
            volume.set_if_neq(BaseVolume(level));
        } else if volume.0 <= step {
            commands.entity(entity).despawn();
        } else {
            volume.0 -= step;
        }
    } else if playing {
        commands.spawn((
            HomeAmbience,
            AudioPlayer(source.0.clone()),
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
    fn ambience_decodes_to_the_exact_stereo_master_length() {
        let mut app = menu(&[]);
        let player = bed(&mut app, 0.5);
        let world = app.world();
        let handle = &world.get::<AudioPlayer<AmbienceSource>>(player).unwrap().0;
        let decoder = world
            .resource::<Assets<AmbienceSource>>()
            .get(handle)
            .unwrap()
            .decoder();
        assert_eq!(decoder.sample_rate().get(), 48_000);
        assert_eq!(decoder.channels().get(), 2);
        assert_eq!(decoder.count(), 18_432_000 * 2);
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

    fn bed(app: &mut App, level: f32) -> Entity {
        let world = app.world_mut();
        let mut players = world.query_filtered::<Entity, With<PlaybackSettings>>();
        let entity = players.single(world).unwrap();
        let player = world.entity(entity);
        assert!(player.contains::<AudioPlayer<AmbienceSource>>());
        assert_eq!(player.get::<VolumeChannel>().unwrap().0, "ambience");
        assert_eq!(player.get::<BaseVolume>().unwrap().0, level);
        let playback = player.get::<PlaybackSettings>().unwrap();
        assert!(matches!(playback.mode, PlaybackMode::Loop));
        assert_eq!(playback.start_position, None);
        assert_eq!(playback.duration, None);
        entity
    }

    fn silent(app: &mut App) {
        let world = app.world_mut();
        assert_eq!(world.query::<&PlaybackSettings>().iter(world).count(), 0);
    }

    #[test]
    fn ambience_fades_out_for_battle_and_back_in_on_results() {
        let mut app = menu(&[]);
        let first = bed(&mut app, 0.5);
        app.insert_resource(SettingsOpen);
        app.update();
        assert_eq!(bed(&mut app, 0.5), first);
        app.world_mut().remove_resource::<SettingsOpen>();
        app.insert_resource(NextState::Pending(AppState::Match));
        app.update();
        assert_eq!(bed(&mut app, 0.25), first);
        app.update();
        silent(&mut app);

        app.insert_resource(NextState::Pending(AppState::Results));
        app.update();
        let results = bed(&mut app, 0.25);
        app.update();
        assert_eq!(bed(&mut app, 0.5), results);
        app.insert_resource(NextState::Pending(AppState::Menu));
        app.update();
        assert_eq!(bed(&mut app, 0.5), results);
    }

    #[test]
    fn ambience_reverses_the_fade_for_pause_and_settings_without_restarting() {
        let mut app = menu(&[]);
        let first = bed(&mut app, 0.5);
        app.insert_resource(NextState::Pending(AppState::Match));
        app.update();
        app.insert_resource(NextState::Pending(MatchPhase::PauseMenu));
        app.update();
        assert_eq!(bed(&mut app, 0.5), first);
        app.insert_resource(SettingsOpen);
        app.insert_resource(NextState::Pending(MatchPhase::Running));
        app.update();
        assert_eq!(bed(&mut app, 0.5), first);
        app.world_mut().remove_resource::<SettingsOpen>();
        app.update();
        app.update();
        silent(&mut app);
    }

    #[test]
    fn ambience_slider_mutes_the_loop_without_restarting_it() {
        let scratch = crate::tests::Scratch::new("ambience-volume");
        let mut app = crate::tests::base_app(&scratch, &[]);
        app.init_asset::<AudioSource>().insert_state(AppState::Menu);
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
    }

    #[test]
    fn ambience_skips_the_clip_when_sound_is_disabled() {
        let mut app = menu(&["--no-sound".into()]);
        silent(&mut app);
        assert!(app.world().resource::<Assets<AudioSource>>().is_empty());
        assert!(!app.world().contains_resource::<Assets<AmbienceSource>>());
    }
}
