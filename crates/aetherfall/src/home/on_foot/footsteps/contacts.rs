//! Cues follow the animation clock and physical contacts. A stalled body
//! makes no steps, even when the movement key stays down.
use bevy::prelude::*;
use serde::Deserialize;

use super::super::{
    OnFoot,
    walker::{Posture, WalkRules, Walker, direction_of},
};
use super::{Ground, surface_at};
use crate::home::walkers::life::Foot;

#[derive(Clone, Copy, Deserialize)]
pub(in crate::home::on_foot) struct FootPlants {
    pub(super) walk: [f32; 2],
    run: [f32; 2],
    crouch: [f32; 2],
    crawl: [f32; 2],
    climb_hand: f32,
    climb_heel: f32,
    roll_shoulder: f32,
}

/// Contacts in (before, before + travel], including backwards crawls and
/// long frames. The starting foot has already sounded.
pub(super) fn plants(before: f32, travel: f32, marks: [f32; 2]) -> impl Iterator<Item = Foot> {
    let sign = travel.signum();
    let first = |at: f32| {
        let distance = ((at - before) * sign).rem_euclid(1.);
        if distance == 0. { 1. } else { distance }
    };
    let mut steps = [
        (first(marks[0]), Foot::Left),
        (first(marks[1]), Foot::Right),
    ];
    if steps[0].0 > steps[1].0 {
        steps.swap(0, 1);
    }
    (0..travel.abs().ceil() as u32).flat_map(move |cycle| {
        steps.into_iter().filter_map(move |(offset, foot)| {
            (cycle as f32 + offset <= travel.abs()).then_some(foot)
        })
    })
}

#[derive(Default)]
pub(super) struct Tread {
    last_y: Option<f32>,
}

impl Tread {
    pub(super) fn surface(&mut self, local: Vec3, unit: f32) -> Ground {
        let step = self
            .last_y
            .replace(local.y)
            .is_some_and(|last| (local.y - last).abs() > 0.03 * unit);
        let surface = surface_at(local);
        if step && surface == Ground::Paving {
            Ground::Stairs
        } else {
            surface
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Contact {
    pub at: Vec3,
    pub ground: Ground,
    pub gain: f32,
}

/// The boot lies a little to the side of the controller's centre.
pub(super) fn foot_at(feet: Vec3, ahead: Vec2, foot: Foot, unit: f32) -> Vec3 {
    let side = if foot == Foot::Left { 1. } else { -1. };
    feet + Vec3::new(ahead.y, 0., -ahead.x) * (side * unit * 0.10)
}

#[derive(Clone, Copy)]
struct Frame {
    figure: Entity,
    feet: Vec3,
    posture: Posture,
    phase: f32,
    beat: f32,
    bound: bool,
    distance: f32,
}

#[derive(Default)]
pub(super) struct Personal {
    last: Option<Frame>,
    tread: Tread,
    // At a change of gait the heel can lift briefly after taking weight.
    // Wait until it passes the previous furthest point before counting again.
    retraced: f32,
    backwards: bool,
}

/// Put the left and right touchdown at 0 and 0.5 in every gait. An
/// unwrapped cycle then runs from just before 0 to just before 1.
fn beat(phase: f32, [left, right]: [f32; 2]) -> f32 {
    let span = right - left;
    if phase < left {
        0.5 * (phase - left) / (1. - span)
    } else if phase < right {
        0.5 * (phase - left) / span
    } else {
        0.5 + 0.5 * (phase - right) / (1. - span)
    }
}

impl Personal {
    pub fn follow(
        &mut self,
        walk: &OnFoot,
        gait: Option<(f32, f32)>,
        root: Vec3,
        out: &mut Vec<Contact>,
    ) {
        let walker = &walk.walker;
        #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
        if walker.balance.down() {
            self.last = None;
            if let Some((at, gain)) = walker.balance.impact {
                out.push(Contact {
                    at,
                    ground: surface_at(at - root),
                    gain,
                });
            }
            return;
        }
        let marks = walk.rules.foot_plants;
        let (phase, run) = gait.unwrap_or_default();
        let (plants_at, gain) = match walker.posture {
            Posture::Crouched => (marks.crouch, 0.34),
            Posture::Lying(_) => (marks.crawl, 0.27),
            _ => (
                std::array::from_fn(|i| marks.walk[i].lerp(marks.run[i], run)),
                0.67 + 0.26 * run,
            ),
        };
        let now = Frame {
            figure: walk.figure,
            feet: walker.feet,
            posture: walker.posture,
            phase,
            beat: beat(phase, plants_at),
            bound: gait.is_some(),
            distance: walker.walked_m,
        };
        let Some(last) = self
            .last
            .replace(now)
            .filter(|last| last.figure == now.figure)
        else {
            self.retraced = 0.;
            self.tread.last_y = Some(now.feet.y - root.y);
            return;
        };
        if action(last, now, walker, &walk.rules, root, out) {
            self.retraced = 0.;
            self.tread.last_y = Some(now.feet.y - root.y);
            return;
        }
        if !now.bound || !last.bound || now.distance <= last.distance || !walk.moving {
            return;
        }
        let ahead = direction_of(walker.facing);
        let backwards =
            matches!(now.posture, Posture::Lying(_)) && walker.velocity_m_s.dot(ahead) < 0.;
        if self.backwards != backwards {
            self.backwards = backwards;
            self.retraced = 0.;
        }
        let sign = if backwards { -1. } else { 1. };
        let wrap = if (now.phase - last.phase) * sign < 0. {
            sign
        } else {
            0.
        };
        let from = last.beat + sign * self.retraced;
        let travel = now.beat + wrap - from;
        self.retraced = (-sign * travel).max(0.);
        if sign * travel <= 0. {
            return;
        }
        let unit = walk.rules.scale.metres(1.);
        for foot in plants(from, travel, [0., 0.5]) {
            let at = foot_at(now.feet, ahead, foot, unit);
            let support = self.tread.surface(at - root, unit);
            // Softer friction under shins and elbows, never an upright heel strike.
            let ground = if matches!(now.posture, Posture::Lying(_)) {
                Ground::Earth
            } else {
                support
            };
            out.push(Contact { at, ground, gain });
        }
    }
}

/// Report whether a one-shot owns this frame. In particular a landing
/// into a roll produces one impact before the shoulder takes weight.
fn action(
    last: Frame,
    now: Frame,
    walker: &Walker,
    rules: &WalkRules,
    root: Vec3,
    out: &mut Vec<Contact>,
) -> bool {
    let marks = rules.foot_plants;
    let at = now.feet;
    let floor = surface_at(at - root);
    let mut emit = |ground, gain| out.push(Contact { at, ground, gain });
    match (last.posture, now.posture) {
        (Posture::InTheAir(_), Posture::InTheAir(_)) => {}
        (_, Posture::InTheAir(_)) => {
            if walker.flown_up_m > 0. {
                emit(surface_at(last.feet - root), 0.62);
            }
        }
        #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
        (Posture::InTheAir(_), Posture::Climbing(grip)) if grip.held_lip().is_some() => {
            emit(Ground::Paving, 0.34)
        }
        (Posture::InTheAir(jump), _) => {
            if at.y <= last.feet.y + rules.scale.metres(0.01) {
                let drop = jump.descent_m(at, rules);
                emit(floor, (0.66 + drop * 0.09).clamp(0.66, 1.1));
            }
        }
        (before, Posture::Rolling(roll)) => {
            let from = match before {
                Posture::Rolling(previous) => previous.share(&rules.roll),
                _ => 0.,
            };
            if from < marks.roll_shoulder && roll.share(&rules.roll) >= marks.roll_shoulder {
                emit(Ground::Earth, 0.65);
            }
        }
        (before, Posture::Climbing(climb)) => {
            let (from, landed) = match before {
                Posture::Climbing(previous) => (previous.phase(), previous.landed()),
                _ => (0., false),
            };
            if !climb.is_high_step() && from < marks.climb_hand && climb.phase() >= marks.climb_hand
            {
                emit(Ground::Paving, 0.24);
            }
            if from < marks.climb_heel && climb.phase() >= marks.climb_heel {
                emit(Ground::Stairs, 0.50);
            }
            if !landed && climb.landed() {
                emit(floor, 0.73);
            }
        }
        _ => return false,
    }
    true
}
