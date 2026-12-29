//! A supported torso can start pushing up while a free hand is still settling.
//! The last clear displayed pose survives a blocked transition.
use bevy::prelude::*;
use gt_ragdoll::{ResponseRules, Rise, RiseStep, getup_facing};

use super::super::walker::Posture;
use super::{
    RULES,
    body::Body,
    terrain::{Street, Terrain},
};

#[derive(Default)]
pub(super) struct Recovery {
    quiet_s: f32,
    anchor: Option<Vec3>,
    pub rising: Option<GettingUp>,
}

pub(super) struct GettingUp {
    path: Rise,
    pub feet: Vec3,
    pub facing: f32,
    fraction: f32,
}

impl Recovery {
    pub fn supported(&mut self, hips: Vec3, steady: bool, dt: f32) -> bool {
        if !steady
            || self
                .anchor
                .is_some_and(|p| p.distance_squared(hips) > 0.045_f32.powi(2))
        {
            self.quiet_s = 0.;
            self.anchor = None;
        }
        if steady {
            self.anchor.get_or_insert(hips);
            self.quiet_s += dt;
        }
        self.quiet_s >= RULES.settle_s
    }

    pub fn begin(
        &mut self,
        body: &mut Body,
        world: &mut World,
        terrain: &Terrain,
        street: &Street,
        goal: &[Transform],
        intent: Vec3,
    ) -> bool {
        let Some(hips) = body.rig.hips(world) else {
            return false;
        };
        let Some(basis) = body.rig.body_basis(world) else {
            return false;
        };
        let space = terrain.space;
        let at = space.city(hips.translation);
        let Some(feet) = street.rise_at(at, intent) else {
            return false;
        };
        let (_, yaw) = getup_facing(basis);
        // Keep the entire world pose while the actor moves from under the old feet
        // to the support beneath the displaced hips.
        let mut root = world.get_mut::<Transform>(body.root).unwrap();
        root.translation = space.metres(feet);
        root.rotation = Quat::from_rotation_y(yaw);
        body.rig.write_pose(world, 1.);
        let Ok(path) =
            body.rig
                .begin_rise(world, basis, body.take_pose(goal), ResponseRules::default())
        else {
            return false;
        };
        body.rig.teardown(world);
        self.rising = Some(GettingUp {
            path,
            feet,
            facing: yaw - std::f32::consts::PI,
            fraction: 0.,
        });
        true
    }
}

impl GettingUp {
    pub fn advance(
        &mut self,
        body: &Body,
        world: &mut World,
        terrain: &Terrain,
        street: &Street,
        dt: f32,
    ) -> RiseStep {
        // The fastest part is gathering the feet. Keep the 3 cm bound per
        // checked pose even there, without losing a whole tick per correction.
        for _ in 0..2 {
            let result = self.half_step(body, world, terrain, street, dt * 0.5);
            if result != RiseStep::Approaching {
                return result;
            }
        }
        RiseStep::Approaching
    }

    fn half_step(
        &mut self,
        body: &Body,
        world: &mut World,
        terrain: &Terrain,
        street: &Street,
        dt: f32,
    ) -> RiseStep {
        let space = terrain.space;
        if !street
            .supported(self.feet, Posture::Crouched)
            .is_some_and(|p| p.distance(self.feet) < 0.05 * space.unit)
        {
            return RiseStep::Blocked;
        }
        let next = (self.fraction + dt / RULES.rise_s).min(1.);
        let height = |_: &World, xz: Vec2| {
            let at = space.city(xz.extend(space.metres(self.feet).y).xzy());
            street
                .stone
                .floor(at, 0.34 * space.unit, 0.45 * space.unit)
                .map_or(space.metres(self.feet).y, |(y, _)| {
                    (y - space.origin.y) / space.unit
                })
        };
        match self.path.sample(&body.rig, world, next, height, |_, bar| {
            terrain.room_for(street, bar, self.feet)
        }) {
            Ok(RiseStep::Reached) => {
                self.fraction = next;
                if next >= 1. {
                    RiseStep::Reached
                } else {
                    RiseStep::Approaching
                }
            }
            Ok(RiseStep::Approaching) => RiseStep::Approaching,
            Ok(RiseStep::Blocked) | Err(_) => RiseStep::Blocked,
        }
    }
}
