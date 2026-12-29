//! Residents share the player's small pool of footstep voices. Only visible
//! residents close to the listener contribute. Never replay a hidden journey.
use std::collections::BTreeMap;

use bevy::prelude::*;

use super::{Contact, Ground, Listener, REACH_M, Tread, foot_at, plants};
use crate::home::walkers::life::{Activity, Gait, LifeState, Role, Talk, Walker};

pub(super) type Neighbours<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Walker,
        &'static LifeState,
        &'static Transform,
        &'static Visibility,
    ),
>;

const TOGETHER_M: f32 = 3.5;

struct Previous {
    at: Vec3,
    phase: f32,
    stride: bool,
    talking_until: f64,
    tread: Tread,
}

#[derive(Default)]
pub(super) struct Locals {
    last: BTreeMap<Entity, Previous>,
}

#[derive(Clone, Copy)]
struct Person {
    at: Vec3,
    speaking: bool,
}

/// Prefer the nearest actual conversation. A small knot of people can
/// also be heard between their speaking gestures. A lone walker is quiet.
fn gathering(people: &[Person], focus: Vec3, unit: f32) -> Option<Vec3> {
    let mut best = None;
    let mut nearest = f32::INFINITY;
    for (index, person) in people.iter().enumerate() {
        let distance = person.at.distance_squared(focus);
        if distance >= nearest {
            continue;
        }
        let mut total = person.at;
        let mut count = 1;
        for (i, other) in people.iter().enumerate() {
            if i != index && other.at.distance_squared(person.at) < (TOGETHER_M * unit).powi(2) {
                total += other.at;
                count += 1;
            }
        }
        if count >= 3 || (count == 2 && person.speaking) {
            nearest = distance;
            best = Some(total / count as f32 + Vec3::Y * (1.45 * unit));
        }
    }
    best
}

impl Locals {
    pub fn hear(
        &mut self,
        neighbours: &Neighbours,
        listener: Listener,
        root: Vec3,
        now: f64,
        marks: [f32; 2],
        steps: &mut Vec<Contact>,
    ) -> Option<Vec3> {
        let Listener { focus, unit, .. } = listener;
        let mut people = Vec::new();
        self.last.retain(|id, _| neighbours.contains(*id));
        for (id, walker, state, transform, shown) in neighbours {
            let at = transform.translation;
            if *shown == Visibility::Hidden
                || state.activity == Activity::Inside
                || at.distance_squared(focus) > (REACH_M * unit).powi(2)
            {
                self.last.remove(&id);
                continue;
            }
            let cycle = match state.gait {
                Gait::Walks { cycles, .. } => Some(cycles.rem_euclid(1.)),
                _ => None,
            };
            let starting_phase = cycle.unwrap_or(walker.gait_offset);
            let previous = self.last.entry(id).or_insert_with(|| Previous {
                at,
                phase: starting_phase,
                stride: cycle.is_some(),
                talking_until: 0.,
                tread: Tread::default(),
            });
            if walker.role != Role::Dog {
                if state.talk == Talk::Speaker || state.activity == Activity::Greet {
                    // Allow a short conversational pause while the pair stays together.
                    previous.talking_until = now + 2.5;
                }
                people.push(Person {
                    at,
                    speaking: now < previous.talking_until,
                });
            }
            let from = previous.at;
            previous.at = at;
            let way = (at - from).xz();
            let length = way.length();
            let switched = previous.stride != cycle.is_some();
            previous.stride = cycle.is_some();
            if switched || length <= 0.001 * unit || length > 1.5 * unit || state.speed_mps <= 0. {
                previous.phase = cycle.unwrap_or(previous.phase);
                previous.tread.surface(at - root, unit);
                continue;
            }
            let before = previous.phase;
            let travel = cycle.map_or_else(
                || length / walker.cycle_m,
                |phase| (phase - before).rem_euclid(1.),
            );
            previous.phase = cycle.unwrap_or_else(|| (before + travel).fract());
            if !travel.is_finite() || travel > 0.75 {
                continue;
            }
            for foot in plants(before, travel, marks) {
                let at = foot_at(at, way.normalize_or_zero(), foot, unit);
                let ground = previous.tread.surface(at - root, unit);
                let (ground, gain) = match walker.role {
                    Role::Adult => (ground, 0.42),
                    Role::Child => (ground, 0.28),
                    Role::Dog => (Ground::Earth, 0.14),
                };
                steps.push(Contact { at, ground, gain });
            }
        }
        gathering(&people, focus, unit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_street_and_distant_people_do_not_sound_like_a_crowd() {
        let speaker = Person {
            at: Vec3::ZERO,
            speaking: true,
        };
        let silent = Person {
            at: Vec3::X,
            speaking: false,
        };
        let far = Person {
            at: Vec3::X * 5.,
            speaking: false,
        };
        let hear = |people: &[Person]| gathering(people, Vec3::ZERO, 1.);
        assert!(hear(&[]).is_none());
        assert!(hear(&[speaker]).is_none());
        assert!(hear(&[speaker, far]).is_none());
        assert!(hear(&[silent, far]).is_none());
        assert!(hear(&[speaker, silent]).is_some());
        assert!(hear(&[silent, silent, silent]).is_some());
        assert!(
            hear(&[
                speaker,
                Person {
                    at: Vec3::Y * 4.,
                    ..silent
                }
            ])
            .is_none()
        );
    }
}
