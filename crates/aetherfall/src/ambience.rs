//! The home loops and Undertow share one player across state changes.

use std::{
    f32::consts::FRAC_PI_2,
    hash::{BuildHasher, RandomState},
    iter::Take,
    mem,
    time::Duration,
};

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
const LONG_ORBIT_FRAMES: usize = 10_800_000;
const PIANO_RAIN_FRAMES: usize = 4_608_000;
const BATTLE_FRAMES: usize = 14_400_000;
const CHANNELS: ChannelCount = ChannelCount::new(2).unwrap();
const SAMPLE_RATE: SampleRate = SampleRate::new(48_000).unwrap();
/// Home loops overlap for six seconds, because their edges do not line up in a random order.
const CROSSFADE_FRAMES: usize = 6 * 48_000;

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
    let mut sources = app.world_mut().resource_mut::<Assets<AmbienceSource>>();
    let home = sources.add(AmbienceSource(vec![
        track(
            include_bytes!("../../../assets/audio/long-orbit-1.ogg"),
            LONG_ORBIT_FRAMES,
        ),
        track(
            include_bytes!("../../../assets/audio/long-orbit-2.ogg"),
            LONG_ORBIT_FRAMES,
        ),
        track(
            include_bytes!("../../../assets/audio/long-orbit-3.ogg"),
            LONG_ORBIT_FRAMES,
        ),
        track(
            include_bytes!("../../../assets/audio/long-orbit-4.ogg"),
            LONG_ORBIT_FRAMES,
        ),
        track(
            include_bytes!("../../../assets/audio/piano-rain.ogg"),
            PIANO_RAIN_FRAMES,
        ),
    ]));
    let battle = sources.add(AmbienceSource(vec![track(
        include_bytes!("../../../assets/audio/undertow-bass.ogg"),
        BATTLE_FRAMES,
    )]));
    app.insert_resource(AmbienceClips { home, battle })
        .add_systems(Update, mix_ambience);
}

/// Plays without end. A single track repeats, so it must wrap cleanly. Several
/// tracks follow each other in a random order and crossfade.
#[derive(Asset, TypePath)]
struct AmbienceSource(Vec<Track>);

#[derive(Clone)]
struct Track {
    audio: AudioSource,
    frames: usize,
}

type TrackSamples = Take<<AudioSource as Decodable>::Decoder>;

fn track(bytes: &[u8], frames: usize) -> Track {
    Track {
        audio: AudioSource {
            bytes: bytes.into(),
        },
        frames,
    }
}

impl Track {
    fn samples(&self) -> TrackSamples {
        // Vorbis decoders can yield trailing packet padding. Stop at each master's
        // exact frame count.
        self.audio.decoder().take(interleaved(self.frames))
    }
}

fn interleaved(frames: usize) -> usize {
    frames * usize::from(CHANNELS.get())
}

impl Decodable for AmbienceSource {
    type Decoder = AmbienceDecoder;

    fn decoder(&self) -> Self::Decoder {
        let current = random_index(self.0.len());
        AmbienceDecoder {
            samples: self.0[current].samples(),
            tracks: self.0.clone(),
            current,
            position: 0,
            outgoing: None,
        }
    }
}

/// Picks any index below `count`. The standard library seeds every `RandomState` differently.
fn random_index(count: usize) -> usize {
    RandomState::new().hash_one(()) as usize % count
}

/// Picks the track after `current`, repeating it only when there is no other.
fn following_track(current: usize, count: usize) -> usize {
    if count == 1 {
        current
    } else {
        (current + 1 + random_index(count - 1)) % count
    }
}

struct AmbienceDecoder {
    tracks: Vec<Track>,
    current: usize,
    samples: TrackSamples,
    /// Samples already played from the current track.
    position: usize,
    /// The end of the previous track, fading out under the current one.
    outgoing: Option<TrackSamples>,
}

impl AmbienceDecoder {
    /// The position in the current track where the following one starts.
    fn switch_position(&self) -> usize {
        let overlap = if self.tracks.len() == 1 {
            0
        } else {
            CROSSFADE_FRAMES
        };
        interleaved(self.tracks[self.current].frames - overlap)
    }

    fn start_following_track(&mut self) {
        self.current = following_track(self.current, self.tracks.len());
        let following = self.tracks[self.current].samples();
        self.outgoing = Some(mem::replace(&mut self.samples, following));
        self.position = 0;
    }
}

impl Iterator for AmbienceDecoder {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        if self.position == self.switch_position() {
            self.start_following_track();
        }
        let incoming = self.samples.next()?;
        let frame = self.position / usize::from(CHANNELS.get());
        self.position += 1;
        let Some(outgoing) = self.outgoing.as_mut().and_then(Iterator::next) else {
            self.outgoing = None;
            return Some(incoming);
        };
        Some(crossfaded(outgoing, incoming, frame))
    }
}

/// Equal-power mix, which keeps the level steady between unrelated tracks.
fn crossfaded(outgoing: Sample, incoming: Sample, frame: usize) -> Sample {
    let (rise, fall) = (FRAC_PI_2 * frame as f32 / CROSSFADE_FRAMES as f32).sin_cos();
    outgoing * fall + incoming * rise
}

impl Source for AmbienceDecoder {
    fn current_span_len(&self) -> Option<usize> {
        // Every track has the same channel count and sample rate.
        None
    }

    fn channels(&self) -> ChannelCount {
        CHANNELS
    }

    fn sample_rate(&self) -> SampleRate {
        SAMPLE_RATE
    }

    fn total_duration(&self) -> Option<Duration> {
        None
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
            // The source never ends. LOOP would keep every played sample in memory.
            PlaybackSettings::ONCE,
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
    fn every_track_decodes_to_its_exact_stereo_master_length() {
        let app = menu(&[]);
        let world = app.world();
        let clips = world.resource::<AmbienceClips>();
        let assets = world.resource::<Assets<AmbienceSource>>();
        let [home, battle] =
            [&clips.home, &clips.battle].map(|handle| assets.get(handle).unwrap().0.as_slice());
        let frames = |tracks: &[Track]| tracks.iter().map(|track| track.frames).collect::<Vec<_>>();
        let orbit = LONG_ORBIT_FRAMES;
        assert_eq!(
            frames(home),
            [orbit, orbit, orbit, orbit, PIANO_RAIN_FRAMES]
        );
        assert_eq!(frames(battle), [BATTLE_FRAMES]);
        for track in home.iter().chain(battle) {
            let decoder = track.audio.decoder();
            assert_eq!(decoder.sample_rate(), SAMPLE_RATE);
            assert_eq!(decoder.channels(), CHANNELS);
            assert_eq!(track.samples().count(), track.frames * 2);
        }
    }

    #[test]
    fn the_next_home_track_is_random_and_never_the_same_again() {
        let mut heard = [[false; 5]; 5];
        for _ in 0..500 {
            for (current, followers) in heard.iter_mut().enumerate() {
                followers[following_track(current, 5)] = true;
            }
        }
        for (current, followers) in heard.iter().enumerate() {
            for (next, heard) in followers.iter().enumerate() {
                assert_eq!(*heard, next != current, "{current} to {next}");
            }
        }
        assert_eq!(following_track(0, 1), 0);
    }

    /// The openings of `count` home loops, short enough to decode in a moment.
    fn short_source(count: usize, frames: usize) -> AmbienceSource {
        let app = menu(&[]);
        let world = app.world();
        let home = &world.resource::<AmbienceClips>().home;
        let source = world.resource::<Assets<AmbienceSource>>().get(home);
        let tracks = source.unwrap().0.iter().take(count);
        AmbienceSource(
            tracks
                .map(|track| Track {
                    audio: track.audio.clone(),
                    frames,
                })
                .collect(),
        )
    }

    #[test]
    fn home_loops_crossfade_into_another_loop() {
        let source = short_source(2, 2 * CROSSFADE_FRAMES);
        let mut decoder = source.decoder();
        let overlap = CROSSFADE_FRAMES * 2;
        let first: Vec<Sample> = source.0[decoder.current].samples().collect();
        let second: Vec<Sample> = source.0[1 - decoder.current].samples().collect();

        let alone: Vec<Sample> = decoder.by_ref().take(overlap).collect();
        assert!(alone == first[..overlap]);
        let mixed: Vec<Sample> = decoder.by_ref().take(overlap).collect();
        assert_eq!(mixed[0], first[overlap]);
        for index in (0..overlap).step_by(997) {
            let expected = crossfaded(first[overlap + index], second[index], index / 2);
            assert_eq!(mixed[index], expected, "sample {index}");
        }
        assert_eq!(decoder.total_duration(), None);
    }

    #[test]
    fn a_single_track_repeats_without_a_gap_or_a_fade() {
        let source = short_source(1, 4_800);
        let once: Vec<Sample> = source.0[0].samples().collect();
        let twice: Vec<Sample> = source.decoder().take(2 * once.len()).collect();
        assert!(twice == [once.as_slice(), once.as_slice()].concat());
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
        assert!(matches!(playback.mode, PlaybackMode::Once));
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
