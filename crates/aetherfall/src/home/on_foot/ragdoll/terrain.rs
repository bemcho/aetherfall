//! A fall sees the same checked triangles as the walk, translated close to zero in
//! real metres. Shared faces on a tile border must not deliver the same impulse twice.
use std::collections::{BTreeMap, BTreeSet};

use avian3d::{
    parry::{
        math::Pose,
        query,
        shape::{Capsule, Shape},
    },
    prelude::*,
};
use bevy::prelude::*;
use gt_collision::BodySize;
use gt_ragdoll::Envelope;

use super::super::{
    fixtures::{AmongMoving, MovingBox},
    gate,
    people::Post,
    walker::Posture,
};
use super::{Footing, Stone, WalkRules};

// Keep two real metres beyond the next refresh, enough for a stretched body.
// Avoid building the lower streets and whole flights of stairs on the first frame.
const PATCH_M: f32 = 3.5;
const REFRESH_M: f32 = 1.5;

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
    /// What moves in the city near the body.
    pub moving: Vec<MovingBox>,
}

impl Street<'_> {
    /// The box that carries whatever is over `point`, and the height of its top there.
    fn carrier(&self, point: Vec3, up: f32, down: f32) -> Option<(f32, &MovingBox)> {
        self.moving
            .iter()
            .filter(|one| one.carries)
            .filter_map(|one| Some((one.top_at(point.xz())?, one)))
            .filter(|(top, _)| (point.y - down..=point.y + up).contains(top))
            .max_by(|(one, _), (other, _)| one.total_cmp(other))
    }

    /// The floor under `point`, the city's own or one that moves.
    pub fn floor(&self, point: Vec3, up: f32, down: f32) -> Option<(f32, Vec3)> {
        let stone = self.stone.floor(point, up, down);
        match self.carrier(point, up, down) {
            Some((top, _)) if stone.is_none_or(|(y, _)| y < top) => Some((top, Vec3::Y)),
            _ => stone,
        }
    }

    /// Whether something that moves has the body on it, however deep it takes it.
    pub fn is_carried(&self, hips: Vec3) -> bool {
        let unit = self.rules.scale.metres(1.);
        self.carrier(hips, 0.12 * unit, 1.35 * unit).is_some()
    }

    /// Sides and roofs of what moves. A floor carries and does not count.
    fn clear_of_boxes(&self, point: Vec3, radius: f32, height: f32) -> bool {
        let size = BodySize {
            radius_m: radius,
            height_m: height,
        };
        let mut hard = self.moving.iter().filter(|one| !one.carries);
        !hard.any(|one| one.is_beside(point, size, 0.) && one.gap(point.xz()).units < radius)
    }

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
        let (y, normal) = self.floor(point, 0.12 * unit, 1.35 * unit)?;
        let at = point.with_y(y);
        let under = self.carrier(at, 0.01 * unit, 0.01 * unit);
        let ground = AmongMoving::of(self.stone, &self.moving);
        // Nobody gets up on what is moving: the rise is made for one place.
        if under.is_some_and(|(_, one)| !one.rests())
            || normal.y < limits.steepest_rad.cos()
            || !ground.is_clear(at, size)
            || ground.step(at, Vec2::ZERO, size, limits).blocked
            || self.stone.is_in_deep_water(at, limits)
            || !self.clear_of_people(at, size.radius_m, size.height_m)
            || self.in_gate(at, size.radius_m)
        {
            return None;
        }
        Some(at)
    }

    /// Hips can settle closer to a wall than the radius of a crouched walker. Gather
    /// the boots within one short step. Moving the actor here leaves every world-space
    /// bone where it was until the checked rise starts.
    pub fn rise_at(&self, hips: Vec3, intent: Vec3) -> Option<Vec3> {
        if let Some(at) = self.supported(hips, Posture::Crouched) {
            return Some(at);
        }
        let unit = self.rules.scale.metres(1.);
        let (floor, _) = self.floor(hips, 0.12 * unit, 1.35 * unit)?;
        let limits = self.rules.limits();
        let heading = intent.xz().try_normalize().unwrap_or(Vec2::X);
        for step in [0.14, 0.28, 0.42] {
            for i in 0..12 {
                let direction =
                    Vec2::from_angle(std::f32::consts::TAU * i as f32 / 12.).rotate(heading);
                let to = hips + (direction * step * unit).extend(0.).xzy();
                let Some(at) = self.supported(to, Posture::Crouched) else {
                    continue;
                };
                let on_same_step = (floor - limits.down_m..=floor + limits.up_m).contains(&at.y);
                let clear = self.stone.ball_way(hips, to, 0.04 * unit) >= 1.
                    && self.closed_gate.is_none_or(|root| {
                        gate::way_before_the_leaves(hips - root, to - root, 0.04 * unit) >= 1.
                    });
                if on_same_step
                    && clear
                    && (1..=4).all(|k| {
                        let point = hips.lerp(to, k as f32 / 4.);
                        self.stone.knows(point)
                            && self.clear_of_people(point, 0.04 * unit, 0.15 * unit)
                            && self.clear_of_boxes(point, 0.04 * unit, 0.15 * unit)
                            && self
                                .floor(point, 0.12 * unit, 1.35 * unit)
                                .is_some_and(|(y, _)| {
                                    (floor - limits.down_m..=floor + limits.up_m).contains(&y)
                                        && !self.stone.is_in_deep_water(point.with_y(y), limits)
                                })
                    })
                {
                    return Some(at);
                }
            }
        }
        None
    }

    /// Follow the ground out from the selected crouch. Feet, knees and hands
    /// can rest on different treads. A ceiling or the far side of a gap must
    /// never become support because it happened to be under one body part.
    pub fn tread(&self, stand: Vec3, point: Vec3) -> Option<f32> {
        let limits = self.rules.limits();
        let delta = point.xz() - stand.xz();
        let span = self.rules.scale.metres(0.20);
        let sample = |at| {
            self.floor(at, limits.up_m, limits.down_m)
                .filter(|(_, n)| n.y >= limits.steepest_rad.cos())
                .map(|(y, _)| y)
        };
        let probe = point.with_y(stand.y);
        if let Some(y) = sample(probe)
            && ((y - stand.y).abs() <= self.rules.scale.metres(0.035)
                || delta.length_squared() <= span * span)
        {
            return Some(y);
        }
        // A body can span two or three treads. Only take an extra step
        // through stone continuously known to the walker.
        let steps = (delta.length() / span).ceil().clamp(1., 16.) as u32;
        let mut y = stand.y;
        for i in 1..=steps {
            let at = stand.lerp(point, i as f32 / steps as f32).with_y(y);
            y = sample(at)?;
        }
        Some(y)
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
    #[cfg(test)]
    pub first_obstruction: std::cell::Cell<Option<(Envelope, Vec3, Vec3)>>,
    patch: Collider,
    at: Vec3,
    rock: Entity,
    gate: Option<Entity>,
    people: Vec<Entity>,
}

fn patch(stone: &Stone, space: Space, at: Vec3) -> Option<Collider> {
    let radius = PATCH_M * space.unit;
    let low = at - Vec3::new(radius, 4. * space.unit, radius);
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

/// Use the same local triangles as a fall for the skin's contact checks.
#[cfg(test)]
pub(super) fn contact_patch(stone: &Stone, space: Space) -> Collider {
    patch(stone, space, space.origin).expect("stone around the takeoff")
}

impl Terrain {
    pub fn spawn(world: &mut World, street: &Street, origin: Vec3) -> Option<Self> {
        let space = Space {
            origin,
            unit: street.rules.scale.metres(1.),
        };
        let patch = patch(street.stone, space, origin)?;
        let rock = world
            .spawn((
                RigidBody::Static,
                patch.clone(),
                CollisionMargin(0.006),
                Transform::IDENTITY,
            ))
            .id();
        let mut terrain = Self {
            space,
            #[cfg(test)]
            first_obstruction: default(),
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
            || matches!(street.stone,Stone::City(ground) if !ground.same_tile(at,self.at))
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

    /// The Great Stair riser is split into narrow strips and a projecting
    /// lip. Each strip must lie inside the height change between two real
    /// treads. A wall standing on level paving has no such change.
    fn part_of_step(
        &self,
        street: &Street,
        stand: Vec3,
        face: &avian3d::parry::shape::Triangle,
        near: Vec3,
    ) -> bool {
        use avian3d::parry::query::PointQuery;
        let Some(n) = face.normal() else {
            return false;
        };
        let space = self.space;
        let limits = street.rules.limits();
        let point = space.city(face.project_local_point(near, true).point);
        let tolerance = 0.012 * space.unit;
        if n.y.abs() >= limits.steepest_rad.cos() {
            // At a shared edge the ray can choose the lower face. Probe on
            // both sides of that edge too. The lip can be only 3 mm wide.
            return [Vec3::ZERO, Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z]
                .into_iter()
                .any(|offset| {
                    let at = point + offset * (0.035 * space.unit);
                    street
                        .tread(stand, at)
                        .is_some_and(|y| point.y <= y + tolerance)
                });
        }
        let high = space.city(face.a.max(face.b).max(face.c)).y;
        let low = space.city(face.a.min(face.b).min(face.c)).y;
        if high - low > limits.up_m + tolerance {
            return false;
        }
        let offset = n.xz().normalize_or_zero().extend(0.).xzy() * (0.075 * space.unit);
        // A ray between two blocks can see a much lower storey. Accept
        // the adjacent surface only when *both* sides of a boot-width
        // seam independently find the same tread. Never bridge a drop.
        let along = Vec3::Y.cross(offset) / 3.;
        let level = |at| {
            street.tread(stand, at).or_else(|| {
                let left = street.tread(stand, at - along)?;
                let right = street.tread(stand, at + along)?;
                ((left - right).abs() <= tolerance).then_some(left.midpoint(right))
            })
        };
        let Some(a) = level(point + offset) else {
            return false;
        };
        let Some(b) = level(point - offset) else {
            return false;
        };
        (a - b).abs() > tolerance
            && (a - b).abs() <= limits.up_m + tolerance
            && high <= a.max(b) + tolerance
            && low >= a.min(b) - tolerance
    }

    /// The bar is in the solver's metre frame. The floor may carry it. A side or a ceiling
    /// that invades it must interrupt the rise. The upper and lower storeys stay separate.
    pub fn room_for(&self, street: &Street, bar: &Envelope, stand: Vec3) -> bool {
        let space = self.space;
        let a = space.city(bar.from);
        let b = space.city(bar.to);
        let radius = bar.radius * space.unit;
        for at in [a, a.midpoint(b), b] {
            if street.in_gate(at, radius)
                || !street.clear_of_people(at - Vec3::Y * radius, radius, 2. * radius)
                || !street.clear_of_boxes(at - Vec3::Y * radius, radius, 2. * radius)
            {
                return false;
            }
        }
        // The envelope is deliberately wider than the fitted boot. Query only the
        // obstacle faces. Contact *depth* against a whole two-sided triangle mesh
        // can report the far side of the floor when a bar straddles the paving.
        let Some(mesh) = self.patch.shape().as_trimesh() else {
            return false;
        };
        let section = Capsule::new(bar.from, bar.to, (bar.radius - 0.007).max(0.001));
        let frame = Pose::identity();
        let bounds = section.compute_local_aabb();
        let floor = space.metres(stand).y;
        let mid = bar.from.midpoint(bar.to);
        mesh.bvh().intersect_aabb(&bounds).all(|i| {
            let face = mesh.triangle(i);
            if let Some(n) = face.normal()
                && n.y.abs() >= street.rules.limits().steepest_rad.cos()
            {
                let y = mid.y - (mid - face.a).dot(n) / n.y;
                // The selected paving can have another walkable layer just
                // below it. Neither layer is an overhead obstruction. Compare
                // the upper side only. Check actual risers separately below.
                if y <= floor + 0.035 {
                    return true;
                }
            }
            let clear = query::intersection_test(&frame, &face, &frame, &section)
                .is_ok_and(|hit| !hit.intersecting || self.part_of_step(street, stand, &face, mid));
            #[cfg(test)]
            if !clear && self.first_obstruction.get().is_none() {
                self.first_obstruction
                    .set(Some((*bar, face.a, face.normal().unwrap_or_default())));
            }
            clear
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::solid::Square;
    use super::*;

    /// The floor of a lift 5 m over the paving, and its side.
    fn lift(speed: f32) -> Vec<MovingBox> {
        let floor = MovingBox {
            placed: Transform::from_xyz(0., 4.9, 0.),
            half: Vec3::new(1.5, 0.1, 1.5),
            velocity: Vec3::Y * speed,
            spin_rad_s: 0.,
            carries: true,
        };
        let side = MovingBox {
            placed: Transform::from_xyz(1.6, 6., 0.),
            half: Vec3::new(0.1, 1., 1.5),
            carries: false,
            ..floor
        };
        vec![floor, side]
    }

    #[test]
    fn whoever_fell_in_a_lift_gets_up_on_its_floor_once_it_stands() {
        let stone = Stone::Square(Square::flat(Vec3::ZERO));
        let in_a_lift = |speed| Street {
            stone: &stone,
            rules: WalkRules::in_metres(),
            posts: vec![],
            closed_gate: None,
            moving: lift(speed),
        };
        let hips = Vec3::Y * 5.2;
        let stands = in_a_lift(0.);
        let up = stands.supported(hips, Posture::Crouched);
        assert_eq!(up, Some(Vec3::Y * 5.));
        assert_eq!(stands.tread(Vec3::Y * 5., Vec3::new(0.3, 5., 0.)), Some(5.));
        assert!(stands.is_carried(hips) && !stands.is_carried(Vec3::Y));

        let at_the_side = stands.rise_at(Vec3::new(1.4, 5.2, 0.), Vec3::X).unwrap();
        assert!(at_the_side.x < 1.27 && at_the_side.y == 5., "{at_the_side}");

        assert_eq!(in_a_lift(-2.).supported(hips, Posture::Crouched), None);
    }
}
