use std::f32::consts::FRAC_PI_2;

use bevy::{audio::SpatialScale, prelude::*};
use gt_settings::{BaseVolume, VolumeChannel};
use gt_sound::{ears, gain_with_floor};

use super::{
    NATURE,
    climate::{Air, SolarHour},
    perches::Point,
    timetable::{Call, Moment, Singing, Timetable},
};
use crate::{
    AppState,
    pause::{MatchPhase, pause_closed},
};

const LIMIT: usize = 5;
const FADE_S: f32 = 1.5;
const OVERLAP_S: f32 = 2.;

struct Clip {
    source: Handle<AudioSource>,
    seconds: f32,
}

fn embedded(name: &str) -> &'static [u8] {
    macro_rules! recordings {
        ($($prefix:literal => [$($n:literal),+]),+ $(,)?) => {
            match name {
                $($(concat!($prefix, "-", $n) => include_bytes!(concat!(
                    "../../../../../assets/audio/nature/", $prefix, "-", $n, ".ogg"
                )),)+)+
                _ => panic!("unknown embedded nature clip {name}"),
            }
        };
    }
    recordings! {
        "blackbird" => [1,2,3], "blackcap" => [1,2,3], "nightingale" => [1,2,3,4],
        "chaffinch" => [1,2,3,4], "collared-dove" => [1], "swallow" => [1,2,3,4],
        "swifts" => [1,2,3,4,5], "honeybee" => [1,2,3],
        "cicada-orni" => [1], "cicada-provence" => [1,2,3], "cicada-group-ithaca" => [1,2,3],
        "bush-cricket" => [1,2,3,4,5], "field-cricket" => [1,2,3,4,5],
        "tree-cricket-isolated" => [1,2,3,4,5], "tree-cricket-slow" => [1,2,3,4,5],
        "marsh-frog" => [1,2,3,4,5], "nightjar" => [1,2,3], "scops-owl" => [1,2,3,4,5,6],
        "brook" => [1,2], "waterfall-small" => [1,2],
    }
}

impl Clip {
    fn new(name: &str, sources: &mut Assets<AudioSource>) -> Self {
        let bytes = embedded(name);
        // The last Ogg page gives the exact sample count even without a playback device.
        let page = bytes
            .windows(6)
            .rposition(|w| w == b"OggS\0\x04")
            .expect("final Vorbis page");
        let frames = u64::from_le_bytes(bytes[page + 6..page + 14].try_into().unwrap());
        Self {
            source: sources.add(AudioSource {
                bytes: bytes.into(),
            }),
            seconds: frames as f32 / 48_000.,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct View {
    pub root: Vec3,
    pub focus: Vec3,
    pub rotation: Quat,
    pub distance: f32,
    pub hour: SolarHour,
    pub air: Air,
    pub running: bool,
}

impl View {
    fn moment(self, real_s: f64) -> Moment {
        Moment {
            real_s,
            air: self.air,
            hour: self.hour,
            clock_runs: self.running,
            listener: Point((self.focus - self.root).to_array()),
        }
    }
}

#[derive(Resource)]
pub(super) struct Listening {
    pub table: Timetable,
    pub view: Option<View>,
    pub visible: bool,
    pub garden: Option<Entity>,
    singing: Vec<Singing>,
    clips: Vec<Vec<Clip>>,
    ask_at: f64,
    fade: f32,
}

pub(super) fn add(app: &mut App, table: Timetable) {
    let mut sources = app.world_mut().resource_mut::<Assets<AudioSource>>();
    let clips = table
        .singers
        .iter()
        .map(|singer| {
            singer
                .clips
                .iter()
                .map(|cut| Clip::new(&cut.name, &mut sources))
                .collect()
        })
        .collect();
    app.world_mut().spawn(ears(0.2));
    app.insert_resource(Listening {
        table,
        clips,
        view: None,
        visible: false,
        garden: None,
        singing: Vec::with_capacity(2),
        ask_at: 0.,
        fade: 0.,
    })
    .add_systems(Update, mix);
}

#[derive(Clone, Copy)]
enum Envelope {
    Call { fade_s: f32, garden: Option<Entity> },
    FirstWater,
    Crossfade,
}

#[derive(Component)]
pub(super) struct Voice {
    call: Call,
    start: f64,
    duration: f32,
    reach: f32,
    envelope: Envelope,
    garden_gain: f32,
}

impl Voice {
    fn water(&self) -> bool {
        matches!(self.envelope, Envelope::FirstWater | Envelope::Crossfade)
    }

    fn age(&self, now: f64) -> f32 {
        (now - self.start) as f32
    }

    fn envelope(&self, now: f64) -> f32 {
        let age = self.age(now);
        let left = self.duration - age;
        let edge = match self.envelope {
            Envelope::Call { fade_s, .. } => {
                let gain = if fade_s > 0. {
                    (age.min(left) / fade_s).clamp(0., 1.)
                } else {
                    1.
                };
                return gain * self.garden_gain;
            }
            Envelope::FirstWater => left,
            Envelope::Crossfade => age.min(left),
        };
        (FRAC_PI_2 * (edge / OVERLAP_S).clamp(0., 1.)).sin()
    }

    fn fade_old_garden(&mut self, current: Option<Entity>, delta: f32) {
        if let Envelope::Call {
            garden: Some(root), ..
        } = self.envelope
            && (current != Some(root) || self.garden_gain < 1.)
        {
            self.garden_gain = (self.garden_gain - delta).max(0.);
        }
    }

    fn gain(&self, moment: Moment, level: f32) -> f32 {
        let distance = self.call.at.distance_squared(moment.listener).sqrt();
        gain_with_floor(distance, self.reach, 1.)
            * self.call.volume
            * level
            * self.envelope(moment.real_s)
    }
}

fn altitude_gain(distance: f32) -> f32 {
    let ease = |low: f32, high: f32| {
        let t: f32 = ((distance - low) / (high - low)).clamp(0., 1.);
        t * t * (3. - 2. * t)
    };
    1. - 0.75 * ease(60., 300.) - 0.15 * ease(300., 900.)
}

impl Listening {
    pub(super) fn leave_room_for_bell(&mut self, now: f64) {
        self.ask_at = now + 3.2;
    }

    fn start(&self, commands: &mut Commands, call: Call, moment: Moment, envelope: Envelope) {
        let Some(view) = self.view else { return };
        let singer = &self.table.singers[call.kind];
        let clip = &self.clips[call.kind][call.clip];
        let voice = Voice {
            call,
            start: moment.real_s,
            duration: clip.seconds,
            reach: singer.reach_m,
            envelope,
            garden_gain: 1.,
        };
        let volume = voice.gain(moment, self.fade * altitude_gain(view.distance));
        let [east, _, south] = call.at.0;
        info!(
            "Nature: {} clip {} at ({east:.1}, {south:.1}) {:.1} C",
            singer.name,
            call.clip + 1,
            moment.air.celsius
        );
        commands.spawn((
            voice,
            AudioPlayer(clip.source.clone()),
            PlaybackSettings::DESPAWN
                .with_spatial(true)
                .with_spatial_scale(SpatialScale::new(1. / singer.reach_m)),
            VolumeChannel(NATURE.into()),
            BaseVolume(volume),
            Transform::from_translation(view.root + Vec3::from(call.at.0)),
        ));
    }
}

pub(super) fn mix(
    mut commands: Commands,
    time: Res<Time<Real>>,
    state: Res<State<AppState>>,
    phase: Option<Res<State<MatchPhase>>>,
    mut listening: ResMut<Listening>,
    mut ears: Query<&mut Transform, With<SpatialListener>>,
    mut voices: Query<(Entity, &mut Voice, &mut BaseVolume)>,
) {
    let listening = &mut *listening;
    let Some(view) = listening.view else { return };
    let audible = *state.get() == AppState::Home && pause_closed(phase) && listening.visible;
    let delta = time.delta_secs() / FADE_S;
    listening.fade = (listening.fade + if audible { delta } else { -delta }).clamp(0., 1.);
    let now = time.elapsed_secs_f64();
    if let Ok(mut listener) = ears.single_mut() {
        listener.translation = view.focus;
        listener.rotation = view.rotation;
    }
    let moment = view.moment(now);
    let level = listening.fade * altitude_gain(view.distance);
    let mut count = 0;
    let mut water = 0;
    listening.singing.clear();
    let nearest = listening.table.nearest_water(moment.listener);
    let mut another = true;
    for (entity, mut voice, mut volume) in &mut voices {
        voice.fade_old_garden(listening.garden, delta);
        if (!audible && listening.fade <= f32::EPSILON)
            || voice.age(now) >= voice.duration + 0.1
            || voice.garden_gain <= f32::EPSILON
        {
            commands.entity(entity).despawn();
            continue;
        }
        // An orbit jump can bring a different stretch of water into earshot mid-clip.
        if audible && voice.water() && nearest != Some(voice.call.site()) {
            let end = voice.age(now) + OVERLAP_S;
            if end < voice.duration {
                voice.duration = end;
            }
        }
        volume.set_if_neq(BaseVolume(voice.gain(moment, level)));
        count += 1;
        if voice.water() {
            water += 1;
            if voice.age(now) < voice.duration - OVERLAP_S {
                another = false;
            }
        } else {
            listening.singing.push(voice.call.site());
        }
    }
    if !audible {
        return;
    }
    if another
        && water < 2
        && count < LIMIT
        && let Some(site) = nearest
    {
        let call = listening.table.call(site, moment.air);
        let envelope = if water == 0 {
            Envelope::FirstWater
        } else {
            Envelope::Crossfade
        };
        listening.start(&mut commands, call, moment, envelope);
        count += 1;
    }
    if now >= listening.ask_at && count < LIMIT {
        listening.ask_at = now + 0.25;
        if let Some(call) = listening.table.next(moment, &listening.singing) {
            let singer = &listening.table.singers[call.kind];
            let envelope = Envelope::Call {
                fade_s: singer.clips[call.clip].fade_s,
                garden: listening.garden.filter(|_| singer.needs_garden()),
            };
            listening.start(&mut commands, call, moment, envelope);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        hint::black_box,
        time::{Duration, Instant},
    };

    use bevy::time::TimeUpdateStrategy;
    use gt_settings::{SetVolume, Settings};

    use super::*;
    use crate::{
        args,
        home::nature::{
            add_nature,
            climate::{air, solar_hour},
            load_singers,
            perches::{Perches, Plant},
        },
        tests::{Scratch, base_app},
    };

    fn view(tick: u32) -> View {
        let hour = solar_hour(tick);
        View {
            root: Vec3::Y * 1600.,
            focus: Vec3::new(185., 1598.45, 165.),
            rotation: Quat::from_rotation_y(0.7),
            distance: 45.,
            hour,
            air: air(hour, 0., 0.),
            running: true,
        }
    }

    fn audio_app(scratch: &Scratch, args: &[String]) -> App {
        let mut app = base_app(scratch, &[]);
        app.init_asset::<AudioSource>()
            .insert_state(AppState::Home)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                250,
            )));
        let flags = args::parse(args).unwrap();
        add_nature(&mut app, &flags);
        if let Some(mut listening) = app.world_mut().get_resource_mut::<Listening>() {
            listening.view = Some(view(0));
            listening.visible = true;
            listening.garden = Some(Entity::PLACEHOLDER);
            let mut table = Timetable::new(17).with_singers(load_singers().unwrap());
            let plants = [
                "olive", "drygrass", "shrub", "dogrose", "cypress", "holm-oak",
            ]
            .map(|species| Plant {
                species,
                foot: Point([185., -1.55, 165.]),
                height: 1.,
            });
            table.perches = Perches::of(plants, &table.singers);
            listening.table = table;
        }
        app.update();
        app
    }

    fn players(app: &mut App) -> Vec<Entity> {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<Voice>>()
            .iter(world)
            .collect()
    }

    #[test]
    fn ten_minutes_at_triple_speed_include_water_overlaps_and_leave_no_players() {
        let scratch = Scratch::new("nature-triple");
        let mut app = audio_app(&scratch, &[]);
        let mut peak = 0;
        let mut overlap = false;
        for step in 0..2400 {
            app.world_mut().resource_mut::<Listening>().view = Some(view(step * 3 % 240));
            app.update();
            let world = app.world_mut();
            let mut voices = world.query::<&Voice>();
            let count = voices.iter(world).count();
            let wet = voices.iter(world).filter(|v| v.water()).count();
            overlap |= wet == 2;
            assert!(count <= LIMIT && count - wet <= 2);
            peak = peak.max(count);
        }
        assert!(overlap && peak >= 3);
        app.insert_resource(NextState::Pending(AppState::Match));
        app.update();
        assert!(!players(&mut app).is_empty());
        for _ in 0..6 {
            app.update();
        }
        assert!(players(&mut app).is_empty());
    }

    #[test]
    fn a_replanted_garden_fades_its_call_even_when_the_new_root_is_ready() {
        let scratch = Scratch::new("nature-replant");
        let mut app = audio_app(&scratch, &[]);
        let bird = (0..20)
            .find_map(|_| {
                app.update();
                players(&mut app)
                    .into_iter()
                    .find(|&entity| !app.world().get::<Voice>(entity).unwrap().water())
            })
            .expect("a dawn call");
        let replacement = app.world_mut().spawn_empty().id();
        app.world_mut().resource_mut::<Listening>().garden = Some(replacement);
        for frame in 1..6 {
            app.update();
            let voice = app.world().get::<Voice>(bird).unwrap();
            let expected = 1. - frame as f32 / 6.;
            assert!((voice.garden_gain - expected).abs() < 1e-5);
            assert!(app.world().get::<BaseVolume>(bird).unwrap().0 > 0.);
        }
        app.update();
        assert!(app.world().get::<Voice>(bird).is_none());
        assert!(
            players(&mut app)
                .into_iter()
                .any(|e| app.world().get::<Voice>(e).unwrap().water())
        );
    }

    #[test]
    fn continuous_cuts_fade_at_both_ends_and_quiet_cuts_keep_their_attack() {
        let singers = load_singers().unwrap();
        for singer in singers {
            for (clip, cut) in singer.clips.iter().enumerate() {
                let continuous = cut.name.starts_with("cicada-provence-")
                    || cut.name.starts_with("cicada-group-ithaca-")
                    || matches!(cut.name.as_str(), "nightjar-2" | "nightjar-3");
                let voice = Voice {
                    call: Call {
                        kind: 0,
                        clip,
                        at: Point::default(),
                        volume: 1.,
                    },
                    start: 0.,
                    duration: 5.,
                    reach: singer.reach_m,
                    envelope: Envelope::Call {
                        fade_s: cut.fade_s,
                        garden: None,
                    },
                    garden_gain: 1.,
                };
                for (time, gain) in [(0., 0.), (0.25, 0.5), (0.5, 1.)] {
                    let expected = if continuous { gain } else { 1. };
                    assert_eq!(voice.envelope(time), expected, "{}", cut.name);
                    assert_eq!(voice.envelope(5. - time), expected, "{}", cut.name);
                }
            }
        }
    }

    #[test]
    fn pause_and_menu_fade_the_same_water_away_in_a_second_and_a_half() {
        let scratch = Scratch::new("nature-pause");
        let mut app = audio_app(&scratch, &[]);
        for _ in 0..8 {
            app.update();
        }
        app.insert_resource(State::new(MatchPhase::PauseMenu));
        for _ in 0..5 {
            app.update();
        }
        assert!(!players(&mut app).is_empty());
        app.update();
        assert!(players(&mut app).is_empty());
        app.insert_resource(State::new(MatchPhase::Running));
        for _ in 0..8 {
            app.update();
        }
        assert!(!players(&mut app).is_empty());
        app.insert_resource(NextState::Pending(AppState::Menu));
        for _ in 0..6 {
            app.update();
        }
        assert!(players(&mut app).is_empty());
    }

    #[test]
    fn no_sound_does_not_load_or_spawn_anything() {
        let scratch = Scratch::new("nature-silent");
        let mut app = audio_app(&scratch, &["--no-sound".to_owned()]);
        assert!(players(&mut app).is_empty());
        let world = app.world_mut();
        assert!(!world.contains_resource::<Listening>());
        assert!(world.resource::<Assets<AudioSource>>().is_empty());
        assert_eq!(world.query::<&SpatialListener>().iter(world).count(), 0);
    }

    #[test]
    fn old_settings_keep_their_values_and_nature_defaults_to_full() {
        let scratch = Scratch::new("nature-old-settings");
        std::fs::write(
            scratch.0.join("settings.txt"),
            "volume.master = 0.8\nvolume.ui = 0.3\nvolume.ambience = 0.4\n",
        )
        .unwrap();
        let app = audio_app(&scratch, &[]);
        let settings = app.world().resource::<Settings>();
        for (channel, value) in [
            ("master", 0.8),
            ("ui", 0.3),
            ("ambience", 0.4),
            (NATURE, 1.),
        ] {
            assert_eq!(settings.volume(channel), Some(value));
        }
    }

    #[test]
    fn changing_the_nature_row_changes_the_same_stream_without_a_device() {
        let scratch = Scratch::new("nature-volume");
        let mut app = audio_app(&scratch, &[]);
        for _ in 0..8 {
            app.update();
        }
        let entity = players(&mut app)
            .into_iter()
            .find(|&e| app.world().get::<Voice>(e).unwrap().water())
            .unwrap();
        let gain = |app: &App| {
            app.world()
                .get::<PlaybackSettings>(entity)
                .unwrap()
                .volume
                .to_linear()
        };
        let full = gain(&app);
        assert!(full > 0.);
        app.world_mut().write_message(SetVolume {
            channel: NATURE.into(),
            value: 0.25,
        });
        app.update();
        assert!((gain(&app) - full * 0.25).abs() < 1e-5);
        let world = app.world_mut();
        let listener = world
            .query_filtered::<&Transform, With<SpatialListener>>()
            .single(world)
            .unwrap();
        assert_eq!(listener.translation, view(0).focus);
        assert_eq!(listener.rotation, view(0).rotation);
    }

    #[test]
    fn zoom_and_water_fades_preserve_the_specified_levels() {
        for (distance, gain) in [(0., 1.), (60., 1.), (300., 0.25), (900., 0.1), (1400., 0.1)] {
            assert!((altitude_gain(distance) - gain).abs() < 1e-6);
        }
        let water = |start| Voice {
            call: Call {
                kind: 0,
                clip: 0,
                at: Point::default(),
                volume: 1.,
            },
            start,
            duration: 11.,
            reach: 90.,
            envelope: Envelope::Crossfade,
            garden_gain: 1.,
        };
        for step in 0..=20 {
            let time = 9. + f64::from(step) / 10.;
            let power = water(0.).envelope(time).powi(2) + water(9.).envelope(time).powi(2);
            assert!((power - 1.).abs() < 1e-5);
        }
    }

    #[test]
    #[ignore = "timing in release mode"]
    fn measure_timetable_and_five_volumes() {
        let mut table = Timetable::new(19).with_singers(load_singers().unwrap());
        let plants = (0..1600).map(|i| Plant {
            species: "holm-oak",
            height: 10.,
            foot: Point([
                (i % 40) as f32 * 20. - 200.,
                0.,
                (i / 40) as f32 * 20. - 200.,
            ]),
        });
        table.perches = Perches::of(plants, &table.singers);
        let mut now = view(120).moment(0.);
        let iterations = 100_000;
        let timer = Instant::now();
        for _ in 0..iterations {
            now.real_s += 0.25;
            black_box(table.next(black_box(now), &[]));
        }
        let question = timer.elapsed().as_secs_f64() * 1000. / f64::from(iterations);
        let voices: Vec<_> = (0..5)
            .map(|kind| Voice {
                call: Call {
                    kind,
                    clip: 0,
                    at: Point([180. + kind as f32, 0., 170.]),
                    volume: 0.2,
                },
                start: now.real_s - 1.,
                duration: 12.,
                reach: 90.,
                envelope: if kind < 2 {
                    Envelope::Crossfade
                } else {
                    Envelope::Call {
                        fade_s: 0.5,
                        garden: None,
                    }
                },
                garden_gain: 1.,
            })
            .collect();
        let timer = Instant::now();
        for _ in 0..iterations {
            let gain = altitude_gain(black_box(180.));
            for voice in &voices {
                black_box(voice.gain(black_box(now), gain));
            }
        }
        let volumes = timer.elapsed().as_secs_f64() * 1000. / f64::from(iterations);
        println!("timetable {question:.6} ms, five volumes {volumes:.6} ms");
        assert!(question + volumes <= 0.05);
    }
}
