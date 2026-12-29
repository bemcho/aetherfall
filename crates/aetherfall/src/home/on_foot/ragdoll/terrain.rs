//! A fall sees the same checked triangles as the walk, translated close to zero in
//! real metres. Shared faces on a tile border must not deliver the same impulse twice.
use std::collections::{BTreeMap, BTreeSet};

use avian3d::{
    parry::{math::Pose, query, shape::Capsule},
    prelude::*,
};
use bevy::prelude::*;
use gt_ragdoll::Envelope;

use super::super::{gate, people::Post, walker::Posture};
use super::{Footing, Stone, WalkRules};

const PATCH_M: f32 = 5.;
const REFRESH_M: f32 = 2.5;

#[derive(Clone, Copy)]
pub(super) struct Space {
    pub origin: Vec3,
    pub unit: f32,
}

impl Space {
    pub fn metres(self, point: Vec3) -> Vec3 {
        (point - self.origin) / self.unit
    }
    pub fn city(self, point: Vec3) -> Vec3 {
        self.origin + point * self.unit
    }
}

/// Live checks also run during a rise. A visitor can enter a clear spot between frames.
pub(super) struct Street<'a> {
    pub stone: &'a Stone,
    pub rules: WalkRules,
    pub posts: Vec<Post>,
    pub closed_gate: Option<Vec3>,
}

impl Street<'_> {
    pub fn clear_of_people(&self, point: Vec3, radius: f32, height: f32) -> bool {
        self.posts.iter().all(|p| {
            let (at, r, h) = p.cylinder();
            point.y + height <= at.y - h * 0.5
                || point.y >= at.y + h * 0.5
                || point.xz().distance_squared(at.xz()) >= (r + radius).powi(2)
        })
    }

    pub fn supported(&self, point: Vec3, posture: Posture) -> Option<Vec3> {
        let limits = self.rules.limits();
        let size = self.rules.body_in(posture);
        let unit = self.rules.scale.metres(1.);
        let (y, normal) = self.stone.floor(point, 0.12 * unit, 1.35 * unit)?;
        let at = point.with_y(y);
        if normal.y < limits.steepest_rad.cos()
            || !self.stone.is_clear(at, size)
            || self.stone.step(at, Vec2::ZERO, size, limits).blocked
            || self.stone.is_in_deep_water(at, limits)
            || !self.clear_of_people(at, size.radius_m, size.height_m)
            || self.in_gate(at, size.radius_m)
        {
            return None;
        }
        Some(at)
    }

    fn in_gate(&self, at: Vec3, radius: f32) -> bool {
        self.closed_gate.is_some_and(|root| {
            let (centre, size) = gate::closed_solid();
            let delta = (at - root - centre).abs();
            delta.x <= size.x * 0.5 + radius
                && delta.z <= size.z * 0.5 + radius
                && at.y < root.y + centre.y + size.y * 0.5
        })
    }
}

pub(super) struct Terrain {
    pub space: Space,
    patch: Collider,
    at: Vec3,
    rock: Entity,
    gate: Option<Entity>,
    people: Vec<Entity>,
}

fn patch(stone: &Stone, space: Space, at: Vec3) -> Option<Collider> {
    let radius = PATCH_M * space.unit;
    let low = at - Vec3::new(radius, 2. * radius, radius);
    let high = at + Vec3::splat(radius);
    let mut ids = BTreeMap::new();
    let mut seen = BTreeSet::new();
    let mut vertices = Vec::new();
    let mut triangles = Vec::new();
    let mut gather = |faces: &[[Vec3; 3]]| {
        for &face in faces {
            let [a, b, c] = face;
            if a.min(b).min(c).cmpgt(high).any() || a.max(b).max(c).cmplt(low).any() {
                continue;
            }
            if (b - a).cross(c - a).length_squared() < 1e-14 {
                continue;
            }
            let indices = face.map(|p| {
                *ids.entry(p.to_array().map(f32::to_bits))
                    .or_insert_with(|| {
                        let i = vertices.len() as u32;
                        vertices.push(space.metres(p));
                        i
                    })
            });
            let mut key = indices;
            key.sort_unstable();
            if seen.insert(key) {
                triangles.push(indices);
            }
        }
    };
    match stone {
        Stone::Square(square) => gather(&square.faces),
        Stone::City(ground) => ground.nearby_faces(at, radius, gather),
    }
    Collider::try_trimesh(vertices, triangles).ok()
}

impl Terrain {
    pub fn spawn(world: &mut World, street: &Street, origin: Vec3) -> Option<Self> {
        let space = Space {
            origin,
            unit: street.rules.scale.metres(1.),
        };
        let patch = patch(street.stone, space, origin)?;
        let rock = world
            .spawn((RigidBody::Static, patch.clone(), Transform::IDENTITY))
            .id();
        let mut terrain = Self {
            space,
            patch,
            at: origin,
            rock,
            gate: None,
            people: Vec::new(),
        };
        terrain.update(world, street, origin)?;
        Some(terrain)
    }

    pub fn update(&mut self, world: &mut World, street: &Street, at: Vec3) -> Option<()> {
        let space = self.space;
        if at.distance_squared(self.at) > (REFRESH_M * space.unit).powi(2)
            || street.stone.is_indoors(at) != street.stone.is_indoors(self.at)
        {
            self.patch = patch(street.stone, space, at)?;
            world.entity_mut(self.rock).insert(self.patch.clone());
            self.at = at;
        }
        match (self.gate, street.closed_gate) {
            (Some(e), None) => {
                world.despawn(e);
                self.gate = None;
            }
            (None, Some(root)) => {
                let (centre, size) = gate::closed_solid();
                let size = size / space.unit;
                self.gate = Some(
                    world
                        .spawn((
                            RigidBody::Static,
                            Collider::cuboid(size.x, size.y, size.z),
                            Transform::from_translation(space.metres(centre + root)),
                        ))
                        .id(),
                );
            }
            _ => {}
        }
        // Kinematic posts receive no impulse from the player and cannot count as supporting stone.
        for (i, post) in street.posts.iter().enumerate() {
            let (centre, radius, height) = post.cylinder();
            let centre = space.metres(centre);
            let shape = || Collider::cylinder(radius / space.unit, height / space.unit);
            if let Some(&e) = self.people.get(i) {
                let mut entity = world.entity_mut(e);
                entity.insert((
                    Position(centre),
                    Transform::from_translation(centre),
                    shape(),
                ));
            } else {
                self.people.push(
                    world
                        .spawn((
                            RigidBody::Kinematic,
                            shape(),
                            Transform::from_translation(centre),
                        ))
                        .id(),
                );
            }
        }
        for e in self.people.drain(street.posts.len()..) {
            world.despawn(e);
        }
        Some(())
    }

    /// The bar is in the solver's metre frame. The floor may carry it. A side or a ceiling
    /// that invades it must interrupt the rise. The upper and lower storeys stay separate.
    pub fn room_for(&self, street: &Street, bar: &Envelope) -> bool {
        let space = self.space;
        let a = space.city(bar.from);
        let b = space.city(bar.to);
        let radius = bar.radius * space.unit;
        for at in [a, a.midpoint(b), b] {
            if street.in_gate(at, radius)
                || !street.clear_of_people(at - Vec3::Y * radius, radius, 2. * radius)
            {
                return false;
            }
        }
        let section = Capsule::new(bar.from, bar.to, bar.radius);
        let frame = Pose::identity();
        match query::contact(&frame, self.patch.shape().as_ref(), &frame, &section, 0.) {
            Ok(None) => true,
            Ok(Some(contact)) => {
                contact.dist >= -0.012 || contact.normal1.y > 0.60 && contact.dist >= -0.09
            }
            Err(_) => false,
        }
    }
}
