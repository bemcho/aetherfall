//! A supported torso can start pushing up while a free hand is still settling.
//! The last clear displayed pose survives a blocked transition.
use bevy::prelude::*;
use gt_ragdoll::{ResponseRules, Rise, RiseStep, getup_facing};

use super::super::walker::Posture;
use super::{
    RULES, Skin,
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
    pub(super) fraction: f32,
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
        goal: (&Skin, &[Transform]),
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
        // The last physical pose and the first crouch must agree about
        // the tread underneath each boot, including after a turn.
        let (skin, clip) = goal;
        let mut target = clip.to_vec();
        let actor = Transform::from_translation(feet)
            .with_rotation(Quat::from_rotation_y(yaw))
            .with_scale(Vec3::splat(space.unit));
        skin.seat_boots(&mut target, street.stone, &street.rules, actor);
        // Keep the entire world pose while the actor moves from under the old feet
        // to the support beneath the displaced hips.
        let mut root = world.get_mut::<Transform>(body.root).unwrap();
        root.translation = space.metres(feet);
        root.rotation = Quat::from_rotation_y(yaw);
        body.rig.write_pose(world, 1.);
        // An extended limb may span several treads. The template ignores
        // corrections beyond its default 18 cm. Only the connected tread
        // query below may supply the larger rise. Retain the 3 cm limit
        // on actual joint travel and recheck all solids at every sample.
        let fit = ResponseRules {
            max_ground_fit: street.rules.scale.real(street.rules.body().height_m) * 0.5,
            ..default()
        };
        let Ok(path) = body
            .rig
            .begin_rise(world, basis, body.take_pose(&target), fit)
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
            let y = street.tread(self.feet, at).unwrap_or(self.feet.y);
            (y - space.origin.y) / space.unit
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
