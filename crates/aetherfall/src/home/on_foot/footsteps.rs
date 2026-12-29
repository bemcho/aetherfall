//! Movement one-shots use the city's existing listener and the real animation
//! clock. The Home simulation and its time multiplier never schedule a step.
mod bank;
mod contacts;
mod residents;
#[cfg(test)]
mod tests;

use bevy::{audio::SpatialScale, ecs::system::SystemParam, prelude::*};
use gt_settings::{BaseVolume, SettingsOpen, VolumeChannel};
use gt_sound::gain_with_floor;

use super::{OnFoot, OnFootSystems, figure::Gait, walker::WalkRules};
use crate::{
    AppState,
    ambience::AMBIENCE,
    home::{
        HomeScene,
        city_scale::CityScale,
        nature::{HeardView, Listening},
        walkers::{StillPeople, life::Walker as Resident},
    },
    pause::{MatchPhase, pause_closed},
};
use bank::{Bank, Ground, surface_at};
pub(super) use contacts::FootPlants;
use contacts::{Contact, Personal, Tread, foot_at, plants};
use residents::{Locals, Neighbours};

pub(crate) const FOOTSTEPS: &str = "footsteps";
const MAX_STEPS: usize = 4;
const MAX_NEIGHBOURS: usize = 2;
const CHAT_LEVEL: f32 = 0.47;
const REACH_M: f32 = 16.;

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(in crate::home) struct StepSounds;

pub(in crate::home) fn add(app: &mut App, no_sound: bool) {
    if no_sound || !app.world().contains_resource::<Assets<AudioSource>>() {
        return;
    }
    let bank = Bank::new(&mut app.world_mut().resource_mut::<Assets<AudioSource>>());
    app.insert_resource(bank).add_systems(
        Update,
        mix.in_set(StepSounds)
            .after(HeardView)
            .after(OnFootSystems::Pose)
            .run_if(in_state(AppState::Home))
            .run_if(resource_exists::<Listening>),
    );
}

#[derive(Default)]
struct Mixer {
    player: Personal,
    locals: Locals,
    contacts: Vec<Contact>,
    nearby: Vec<Contact>,
    next_chat: f64,
    rules: WalkRules,
}

#[derive(SystemParam)]
struct Street<'w, 's> {
    time: Res<'w, Time<Real>>,
    listening: ResMut<'w, Listening>,
    scale: Res<'w, CityScale>,
    phase: Option<Res<'w, State<MatchPhase>>>,
    settings: Option<Res<'w, SettingsOpen>>,
    still: Option<Res<'w, StillPeople>>,
    walk: Option<Res<'w, OnFoot>>,
    figure: Query<'w, 's, &'static Gait>,
    neighbours: Neighbours<'w, 's>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Player,
    Neighbour,
    Conversation,
}

#[derive(Component)]
struct Voice {
    source: Source,
    started: f64,
    level: f32,
}

#[derive(Clone, Copy)]
struct Listener {
    focus: Vec3,
    unit: f32,
    zoom_m: f32,
}

impl Listener {
    fn gain(self, at: Vec3, source: Source) -> f32 {
        if source == Source::Player {
            // First person is full level. Zooming right out costs at most 3 dB.
            return 1. - 0.292 * (self.zoom_m / REACH_M).clamp(0., 1.);
        }
        let distance = at.distance(self.focus) / self.unit;
        let over_city = 1. - ((self.zoom_m - 12.) / 35.).clamp(0., 1.);
        over_city * gain_with_floor(distance, REACH_M, 4.)
    }

    fn play(
        self,
        commands: &mut Commands,
        bank: &mut Bank,
        source: Source,
        contact: Contact,
        now: f64,
    ) {
        let talking = source == Source::Conversation;
        let (clip, speed) = if talking {
            (bank.conversation(), 1.)
        } else {
            bank.step(contact.ground)
        };
        commands.spawn((
            HomeScene,
            Voice {
                source,
                started: now,
                level: contact.gain,
            },
            AudioPlayer(clip),
            PlaybackSettings::DESPAWN
                .with_speed(speed)
                .with_spatial(source != Source::Player)
                .with_spatial_scale(SpatialScale::new(1. / (self.unit * REACH_M))),
            VolumeChannel(if talking { AMBIENCE } else { FOOTSTEPS }.into()),
            BaseVolume(contact.gain * self.gain(contact.at, source)),
            Transform::from_translation(contact.at),
        ));
    }
}

type Playing<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut Voice,
        &'static mut BaseVolume,
        &'static mut Transform,
    ),
    Without<Resident>,
>;

fn mix(
    mut commands: Commands,
    mut bank: ResMut<Bank>,
    mut scene: Street,
    mut mixer: Local<Mixer>,
    mut voices: Playing,
) {
    let now = scene.time.elapsed_secs_f64();
    let open = scene.settings.is_none()
        && pause_closed(scene.phase)
        && scene
            .walk
            .as_ref()
            .is_none_or(|walk| walk.active && !walk.leave);
    let Some((focus, root, distance)) = scene.listening.perspective().filter(|_| open) else {
        for (entity, ..) in &voices {
            commands.entity(entity).despawn();
        }
        mixer.player = default();
        mixer.locals = default();
        mixer.next_chat = now + 1.;
        return;
    };
    let listener = Listener {
        focus,
        unit: scene.scale.metres(1.),
        zoom_m: scene.scale.real(distance),
    };
    let mix = &mut *mixer;
    mix.contacts.clear();
    mix.nearby.clear();
    if let Some(walk) = scene.walk.as_deref() {
        mix.player.follow(
            walk,
            scene.figure.single().ok().map(Gait::stride),
            root,
            &mut mix.contacts,
        );
    } else {
        mix.player = default();
    }
    if let Some(contact) = mix.contacts.last() {
        scene
            .listening
            .footfall(contact.at - root, now, listener.unit);
    }
    let group = if scene.still.is_none() && listener.zoom_m < 47. {
        mix.locals.hear(
            &scene.neighbours,
            listener,
            root,
            now,
            mix.rules.foot_plants.walk,
            &mut mix.nearby,
        )
    } else {
        mix.locals = default();
        None
    };
    let mut budget = Budget::default();
    for (entity, mut voice, mut level, mut position) in &mut voices {
        let age = now - voice.started;
        if voice.source == Source::Conversation {
            // Don't move a conversation across the map when the focus changes.
            let nearby = group.filter(|at| at.distance(position.translation) < listener.unit * 4.);
            if let Some(at) = nearby {
                voice.level = (voice.level + scene.time.delta_secs()).min(CHAT_LEVEL);
                position.translation = position
                    .translation
                    .lerp(at, (scene.time.delta_secs() * 5.).min(1.));
            } else {
                voice.level = (voice.level - scene.time.delta_secs()).max(0.);
            }
            if voice.level == 0. || age >= 12. {
                commands.entity(entity).despawn();
                mix.next_chat = now + 2.;
                continue;
            }
            budget.chat = true;
        } else if age > 0.52 || (voice.source == Source::Player && scene.walk.is_none()) {
            commands.entity(entity).despawn();
            continue;
        } else {
            budget.reserve(voice.source);
        }
        level.set_if_neq(BaseVolume(
            voice.level * listener.gain(position.translation, voice.source),
        ));
    }
    mix.nearby.sort_by(|a, b| {
        a.at.distance_squared(focus)
            .total_cmp(&b.at.distance_squared(focus))
    });
    for (source, queue) in [
        (Source::Player, &mix.contacts),
        (Source::Neighbour, &mix.nearby),
    ] {
        for contact in queue {
            if listener.gain(contact.at, source) > 0. && budget.reserve(source) {
                listener.play(&mut commands, &mut bank, source, *contact, now);
            }
        }
    }
    if !budget.chat
        && now >= mix.next_chat
        && let Some(at) = group
        && listener.gain(at, Source::Conversation) > 0.02
    {
        let murmur = Contact {
            at,
            gain: CHAT_LEVEL,
            ground: Ground::Paving,
        };
        listener.play(&mut commands, &mut bank, Source::Conversation, murmur, now);
        mix.next_chat = now + 11.5 + f64::from(bank.pause_s());
    }
}

#[derive(Default)]
struct Budget {
    steps: usize,
    neighbours: usize,
    chat: bool,
}

impl Budget {
    fn reserve(&mut self, source: Source) -> bool {
        if self.steps == MAX_STEPS
            || (source == Source::Neighbour && self.neighbours == MAX_NEIGHBOURS)
        {
            return false;
        }
        self.steps += 1;
        self.neighbours += usize::from(source == Source::Neighbour);
        true
    }
}
