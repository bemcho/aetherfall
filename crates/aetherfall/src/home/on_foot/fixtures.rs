//! What moves in the city and must stop or carry a body: boxes whose owners say anew where they are
//! whenever they move. The stone knows nothing of them, so the walk and the camera ask here as well.
//!
//! - **A box** may turn about the upright axis and lean about one level axis. Seen from above it is
//!   then always a rectangle, which is all that a standing body is held by.
//! - **A closed room takes its air along.** Whoever jumps between a floor and a roof that go the same
//!   way goes with them, as in a lift. Over an open top a jump leaves it behind.
//! - **Nobody is caught.** Whoever is in a box can go any way that does not lead deeper into it.
//! - **`gt_*`.** `gt_collision` holds the city's triangles, which do not move. Its pillars stand
//!   upright on flat ground. Neither leans or carries.

use std::collections::BTreeMap;

use bevy::prelude::*;
use gt_collision::{BodySize, Flown, StepLimits, Stepped, Support};

use super::stone::{ClimbCheck, Footing, Stone};

/// Way that is lost by rounding far from the city's middle, in city units.
const ROUNDING: f32 = 2e-4;
/// Heights count from the bottom of the sea, so more is lost of them.
const HEIGHT_ROUNDING: f32 = 2e-3;
/// Feet as near to a top as this stood on it, in city units.
const STOOD_ON: f32 = 0.05;
/// The longest piece of a way, as a share of the body's radius.
const PIECE: f32 = 0.5;
/// How often a way is turned along the boxes it meets, as in a corner of two.
const TURNS: usize = 3;
/// A box that leans more than this has no top to stand on.
const LEANS_TOO_MUCH: f32 = 0.7;
/// A body whose middle is nearer to a box than this share of its radius does not fit there.
const TOUCHES: f32 = 0.8;
/// A rise that ends within this time has not begun, in seconds.
const AT_ONCE_S: f32 = 1e-4;
/// What is farther from a body than this is not asked, in city units.
const NEAR: f32 = 12.;

#[derive(Clone, Copy, Debug)]
pub(in crate::home) struct MovingBox {
    /// Its middle and turn, in the world. The scale is 1.
    pub(in crate::home) placed: Transform,
    /// Half its size, in city units.
    pub(in crate::home) half: Vec3,
    /// Of its middle, in city units a second.
    pub(in crate::home) velocity: Vec3,
    /// About the world's upright axis.
    pub(in crate::home) spin_rad_s: f32,
    /// Whether a body stands on its top and goes along.
    pub(in crate::home) carries: bool,
}

/// How near a box is, and which way leads off it. Less than 0 within it.
#[derive(Clone, Copy, Debug)]
pub(in crate::home) struct Gap {
    pub(in crate::home) units: f32,
    pub(in crate::home) out: Vec2,
}

impl MovingBox {
    fn is_near(&self, at: Vec3) -> bool {
        self.placed.translation.distance(at) < NEAR + self.half.max_element()
    }

    /// The level axis it leans about, or any if it stands upright.
    fn level_axis(&self) -> Vec2 {
        let (right, ahead) = (
            self.placed.rotation * Vec3::X,
            self.placed.rotation * Vec3::Z,
        );
        let level = if right.y.abs() <= ahead.y.abs() {
            right
        } else {
            ahead
        };
        level.xz().normalize_or(Vec2::X)
    }

    /// How far it reaches from its middle along `way`.
    fn reach(&self, way: Vec3) -> f32 {
        [Vec3::X, Vec3::Y, Vec3::Z]
            .map(|axis| (self.placed.rotation * axis).dot(way).abs() * self.half.dot(axis))
            .iter()
            .sum()
    }

    /// Between the place and the rectangle that the box is from above.
    pub(in crate::home) fn gap(&self, at: Vec2) -> Gap {
        let along = self.level_axis();
        let across = along.perp();
        let reach = |way: Vec2| self.reach(Vec3::new(way.x, 0., way.y));
        let half = Vec2::new(reach(along), reach(across));
        let off = at - self.placed.translation.xz();
        let off = Vec2::new(off.dot(along), off.dot(across));
        let past = off.abs() - half;
        let outside = past.max(Vec2::ZERO);
        let side = |value: f32| if value < 0. { -1. } else { 1. };
        let (units, out) = if outside == Vec2::ZERO {
            if past.x > past.y {
                (past.x, Vec2::X * side(off.x))
            } else {
                (past.y, Vec2::Y * side(off.y))
            }
        } else {
            let sides = Vec2::new(side(off.x), side(off.y));
            (outside.length(), outside.normalize() * sides)
        };
        Gap {
            units,
            out: along * out.x + across * out.y,
        }
    }

    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    pub(super) fn rests(&self) -> bool {
        self.velocity == Vec3::ZERO && self.spin_rad_s == 0.
    }

    /// The height of its top at a place over it.
    pub(in crate::home) fn top_at(&self, at: Vec2) -> Option<f32> {
        let up = self.placed.rotation * Vec3::Y;
        if up.y < LEANS_TOO_MUCH || self.gap(at).units > 0. {
            return None;
        }
        let top = self.placed.translation + up * self.half.y;
        Some(top.y - (at - top.xz()).dot(up.xz()) / up.y)
    }

    /// The height of its lowest place.
    fn bottom(&self) -> f32 {
        self.placed.translation.y - self.reach(Vec3::Y)
    }

    /// Whether a body is as high as it, and does not merely step on its top.
    pub(in crate::home) fn is_beside(&self, feet: Vec3, body: BodySize, step_up: f32) -> bool {
        let middle = self.placed.translation.y;
        let reach = self.reach(Vec3::Y);
        let top = self
            .top_at(self.nearest(feet.xz()))
            .filter(|_| self.carries)
            .map_or(middle + reach, |top| top - step_up);
        feet.y + HEIGHT_ROUNDING < top && feet.y + body.height_m > self.bottom()
    }

    /// The place on it that is nearest to `at`, seen from above.
    fn nearest(&self, at: Vec2) -> Vec2 {
        let Gap { units, out } = self.gap(at);
        // A little further in, or the rounding leaves it outside.
        at - out * (units.max(0.) + 0.001)
    }

    /// As `SolidMesh::ball_way`. A ball that starts in it goes on.
    fn ball_way(&self, from: Vec3, to: Vec3, radius: f32) -> f32 {
        let into_it = self.placed.rotation.inverse();
        let from = into_it * (from - self.placed.translation);
        let way = into_it * (to - self.placed.translation) - from;
        let half = self.half + Vec3::splat(radius);
        if from.abs().cmple(half).all() {
            return 1.;
        }
        let (mut enters, mut leaves) = (0_f32, 1_f32);
        for ((from, way), half) in from
            .to_array()
            .into_iter()
            .zip(way.to_array())
            .zip(half.to_array())
        {
            if way.abs() < f32::EPSILON {
                if from.abs() > half {
                    return 1.;
                }
                continue;
            }
            let (one, other) = ((-half - from) / way, (half - from) / way);
            enters = enters.max(one.min(other));
            leaves = leaves.min(one.max(other));
        }
        if enters <= leaves { enters } else { 1. }
    }
}

/// Where a moving top has taken a body, and how far round.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Carried {
    pub(super) feet: Vec3,
    pub(super) turned_rad: f32,
}

/// A box where this picture draws it, and where it stood when the walk last asked.
#[derive(Clone, Copy, Debug)]
struct Moved {
    now: MovingBox,
    before: Transform,
}

impl Moved {
    fn as_it_was(&self) -> MovingBox {
        MovingBox {
            placed: self.before,
            ..self.now
        }
    }

    fn top_before(&self, at: Vec2) -> Option<f32> {
        self.as_it_was().top_at(at)
    }

    /// Also where it was: after a stall the floor under a body may be far away already.
    fn is_or_was_near(&self, feet: Vec3) -> bool {
        self.now.is_near(feet) || self.as_it_was().is_near(feet)
    }

    /// How far it has gone. None if it has turned as well.
    fn gone(&self) -> Option<Vec3> {
        (self.before.rotation == self.now.placed.rotation)
            .then(|| self.now.placed.translation - self.before.translation)
    }

    /// Where whoever stood on it at `feet` is now. By its change of place and not by its speed, so
    /// neither a stall nor a floor that is faster in every picture leaves them behind.
    fn takes(&self, feet: Vec3) -> Carried {
        let turn = self.now.placed.rotation * self.before.rotation.inverse();
        let to = self.now.placed.translation + turn * (feet - self.before.translation);
        let ahead = turn * Vec3::X;
        Carried {
            feet: to.with_y(self.now.top_at(to.xz()).unwrap_or(to.y)),
            turned_rad: (-ahead.z).atan2(ahead.x),
        }
    }
}

/// All moving boxes of the city, each with its owner.
#[derive(Resource, Default)]
pub(in crate::home) struct MovingSolids(BTreeMap<&'static str, Vec<Moved>>);

impl MovingSolids {
    /// Replaces the boxes of this owner, who gives them in the same order each time. An empty list
    /// takes them away.
    pub(in crate::home) fn set(&mut self, owner: &'static str, boxes: Vec<MovingBox>) {
        if boxes.is_empty() {
            self.0.remove(owner);
            return;
        }
        let last = self.0.remove(owner).unwrap_or_default();
        let are_the_same = last.len() == boxes.len();
        let moved = boxes.into_iter().enumerate().map(|(index, now)| Moved {
            before: if are_the_same {
                last[index].before
            } else {
                now.placed
            },
            now,
        });
        self.0.insert(owner, moved.collect());
    }

    /// The walk has asked. What nobody moves from here on stands still.
    pub(super) fn settle(&mut self) {
        for moved in self.0.values_mut().flatten() {
            moved.before = moved.now.placed;
        }
    }

    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    pub(super) fn near(&self, at: Vec3) -> impl Iterator<Item = &MovingBox> {
        self.all().filter(move |one| one.is_near(at))
    }

    fn all(&self) -> impl Iterator<Item = &MovingBox> {
        self.0.values().flatten().map(|moved| &moved.now)
    }

    /// As `SolidMesh::ball_way`.
    pub(super) fn ball_way(&self, from: Vec3, to: Vec3, radius: f32) -> f32 {
        self.all()
            .map(|one| one.ball_way(from, to, radius))
            .fold(1., f32::min)
    }

    /// `solid` with the boxes that a body at `feet` could meet in this picture.
    pub(super) fn around<'a, S>(&self, feet: Vec3, solid: &'a S) -> AmongMoving<'a, S> {
        let near = self
            .0
            .values()
            .flatten()
            .filter(|one| one.is_or_was_near(feet));
        AmongMoving {
            solid,
            boxes: near.copied().collect(),
        }
    }
}

/// What a body stands on, with the moving boxes about it. Lives for one picture.
pub(super) struct AmongMoving<'a, S> {
    solid: &'a S,
    boxes: Vec<Moved>,
}

#[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
impl<'a, S> AmongMoving<'a, S> {
    /// `solid` with boxes that somebody else has gathered.
    pub(super) fn of(solid: &'a S, boxes: &[MovingBox]) -> Self {
        let still = |&now: &MovingBox| Moved {
            now,
            before: now.placed,
        };
        Self {
            solid,
            boxes: boxes.iter().map(still).collect(),
        }
    }
}

/// The start of a way up, in city units and seconds.
#[derive(Clone, Copy)]
struct Rise {
    velocity: f32,
    gravity: f32,
}

impl Rise {
    /// How long it takes to get `height` higher. None if it falls or turns before.
    fn seconds_to(self, height: f32) -> Option<f32> {
        let left = self.velocity * self.velocity - 2. * self.gravity * height;
        (self.velocity > 0. && left >= 0.).then(|| 2. * height / (self.velocity + left.sqrt()))
    }
}

impl<S: Footing> AmongMoving<'_, S> {
    fn boxes(&self) -> impl Iterator<Item = &MovingBox> {
        self.boxes.iter().map(|moved| &moved.now)
    }

    /// The highest moving top that a body whose feet are at `from_y` can stand on at a place.
    fn top(&self, at: Vec2, from_y: f32, limits: StepLimits) -> Option<f32> {
        self.boxes()
            .filter(|one| one.carries)
            .filter_map(|one| one.top_at(at))
            .filter(|top| (from_y - limits.down_m..=from_y + limits.up_m).contains(top))
            .max_by(f32::total_cmp)
    }

    /// Where a moving top has taken whoever stood on it at `feet`. None for feet on the city's own
    /// stone or on a top that has not moved.
    pub(super) fn carried(&self, feet: Vec3) -> Option<Carried> {
        let stood_on = |moved: &&Moved| {
            let top = moved.top_before(feet.xz());
            moved.now.carries && top.is_some_and(|top| (feet.y - top).abs() < STOOD_ON)
        };
        let highest = |one: &&Moved, other: &&Moved| {
            let top = |moved: &Moved| moved.top_before(feet.xz()).unwrap_or(f32::MIN);
            top(one).total_cmp(&top(other))
        };
        let under = self.boxes.iter().filter(stood_on).max_by(highest)?;
        (under.before != under.now.placed).then(|| under.takes(feet))
    }

    /// How far the room has gone in which somebody at `feet` is in the air: a floor that carries and
    /// a roof over it, both by the same way. None without such a room, or in one that stands still.
    pub(super) fn room_has_gone(&self, feet: Vec3) -> Option<Vec3> {
        let at = feet.xz();
        let (_, floor) = self
            .boxes
            .iter()
            .filter(|moved| moved.now.carries)
            .filter_map(|moved| Some((moved.top_before(at)?, moved)))
            .filter(|(top, _)| *top <= feet.y + STOOD_ON)
            .max_by(|(one, _), (other, _)| one.total_cmp(other))?;
        let gone = floor.gone()?;
        let is_its_roof = |moved: &Moved| {
            let was = moved.as_it_was();
            !was.carries
                && was.bottom() >= feet.y
                && was.gap(at).units <= 0.
                && moved
                    .gone()
                    .is_some_and(|way| way.distance(gone) < HEIGHT_ROUNDING)
        };
        (gone != Vec3::ZERO && self.boxes.iter().any(is_its_roof)).then_some(gone)
    }

    /// After how many seconds the head of a body that rises meets the underside of a box. `way` is
    /// its level way in all `seconds`.
    fn meets_a_roof(
        &self,
        feet: Vec3,
        rise: Rise,
        way: Vec2,
        seconds: f32,
        body: BodySize,
    ) -> Option<f32> {
        let head = feet.y + body.height_m;
        self.boxes()
            .filter_map(|one| {
                let room = one.bottom() - head;
                if room < -HEIGHT_ROUNDING {
                    return None;
                }
                // A little below it, or the rounding puts the head into the roof.
                let after = rise.seconds_to((room - HEIGHT_ROUNDING).max(0.))?;
                let at = feet.xz() + way * (after / seconds);
                let is_under = one.gap(at).units < TOUCHES * body.radius_m;
                (after < seconds && is_under).then_some(after)
            })
            .min_by(f32::total_cmp)
    }

    fn beside(
        &self,
        feet: Vec3,
        body: BodySize,
        limits: StepLimits,
    ) -> impl Iterator<Item = &MovingBox> {
        self.boxes()
            .filter(move |one| one.is_beside(feet, body, limits.up_m))
    }

    fn is_no_deeper(&self, from: Vec3, to: Vec2, body: BodySize, limits: StepLimits) -> bool {
        self.beside(from, body, limits).all(|one| {
            let before = one.gap(from.xz()).units - body.radius_m;
            one.gap(to).units - body.radius_m >= before.min(0.) - ROUNDING
        })
    }

    /// `along` as far as the boxes let it go, along the sides of those it meets.
    fn way_past(&self, feet: Vec3, along: Vec2, body: BodySize, limits: StepLimits) -> Vec2 {
        let mut way = along;
        for _ in 0..TURNS {
            let mut met = None;
            for one in self.beside(feet, body, limits) {
                let before = (one.gap(feet.xz()).units - body.radius_m).min(0.);
                let after = one.gap(feet.xz() + way);
                let deeper = before - (after.units - body.radius_m);
                if deeper > ROUNDING && met.is_none_or(|(most, _)| deeper > most) {
                    met = Some((deeper, after.out));
                }
            }
            let Some((deeper, out)) = met else {
                return way;
            };
            way += out * deeper;
        }
        if self.is_no_deeper(feet, feet.xz() + way, body, limits) {
            way
        } else {
            Vec2::ZERO
        }
    }

    fn piece(&self, feet: Vec3, along: Vec2, body: BodySize, limits: StepLimits) -> Stepped {
        let way = self.way_past(feet, along, body, limits);
        let is_turned = way.distance(along) > ROUNDING;
        let on_stone = self.solid.step(feet, way, body, limits);
        let to = feet.xz() + way;
        let on_top = |at: Vec2| self.top(at, feet.y, limits);
        // Over a shaft or high on a plank the stone has no floor to offer, only walls to mind.
        if on_stone.blocked
            && on_top(feet.xz()).is_some()
            && let Some(top) = on_top(to)
            && self
                .solid
                .is_clear(Vec3::new(to.x, top.max(on_stone.feet.y), to.y), body)
        {
            return Stepped {
                feet: Vec3::new(to.x, top, to.y),
                ground_normal: Vec3::Y,
                blocked: is_turned,
            };
        }
        if !self.is_no_deeper(feet, on_stone.feet.xz(), body, limits) {
            return Stepped {
                feet,
                blocked: true,
                ..on_stone
            };
        }
        let landed = match on_top(on_stone.feet.xz()) {
            Some(top) if top > on_stone.feet.y => Stepped {
                feet: on_stone.feet.with_y(top),
                ground_normal: Vec3::Y,
                ..on_stone
            },
            _ => on_stone,
        };
        Stepped {
            blocked: landed.blocked || is_turned,
            ..landed
        }
    }

    /// A step in the air under no moving roof.
    fn glide(
        &self,
        feet: Vec3,
        velocity: Vec3,
        gravity: f32,
        seconds: f32,
        body: BodySize,
        limits: StepLimits,
    ) -> Option<Flown> {
        // In the air no foot is lifted onto a top.
        let in_the_air = StepLimits { up_m: 0., ..limits };
        let along = velocity.xz() * seconds;
        let way = self.way_past(feet, along, body, in_the_air);
        let is_turned = way.distance(along) > ROUNDING;
        let level = if is_turned {
            way / seconds
        } else {
            velocity.xz()
        };
        let flown = self.solid.step_in_air(
            feet,
            Vec3::new(level.x, velocity.y, level.y),
            gravity,
            seconds,
            body,
            limits,
        )?;
        let flown = Flown {
            met_wall: flown.met_wall || is_turned,
            ..flown
        };
        // Also a floor that has come up past the feet in this picture.
        let landed_on = self
            .boxes
            .iter()
            .filter(|moved| moved.now.carries)
            .filter_map(|moved| {
                let top = moved.now.top_at(flown.feet.xz())?;
                let before = moved.top_before(feet.xz()).unwrap_or(top);
                let has_crossed =
                    feet.y + HEIGHT_ROUNDING >= before.min(top) && flown.feet.y <= top;
                has_crossed.then_some(top)
            })
            .max_by(f32::total_cmp);
        Some(match landed_on {
            Some(top) => Flown {
                feet: flown.feet.with_y(top),
                velocity: flown.velocity.with_y(0.),
                support: Support::Floor { normal: Vec3::Y },
                seconds_left: 0.,
                ..flown
            },
            None => flown,
        })
    }
}

impl<S: Footing> Footing for AmongMoving<'_, S> {
    fn meets_person(&self, from: Vec3, along: Vec2, body: BodySize) -> bool {
        self.solid.meets_person(from, along, body)
    }

    fn step(&self, feet: Vec3, along: Vec2, body: BodySize, limits: StepLimits) -> Stepped {
        if self.boxes.is_empty() {
            return self.solid.step(feet, along, body, limits);
        }
        let pieces = (along.length() / (body.radius_m * PIECE)).ceil();
        if !pieces.is_finite() {
            return self.solid.step(feet, along, body, limits);
        }
        let pieces = pieces.max(1.);
        let mut result = self.piece(feet, along / pieces, body, limits);
        for _ in 1..pieces as u32 {
            let next = self.piece(result.feet, along / pieces, body, limits);
            result = Stepped {
                blocked: result.blocked || next.blocked,
                ..next
            };
        }
        result
    }

    /// Past the boxes as on the ground, up to their undersides and down onto the tops that carry.
    fn step_in_air(
        &self,
        feet: Vec3,
        velocity: Vec3,
        gravity: f32,
        seconds: f32,
        body: BodySize,
        limits: StepLimits,
    ) -> Option<Flown> {
        if self.boxes.is_empty() || seconds <= 0. {
            return self
                .solid
                .step_in_air(feet, velocity, gravity, seconds, body, limits);
        }
        let way = self.way_past(
            feet,
            velocity.xz() * seconds,
            body,
            StepLimits { up_m: 0., ..limits },
        );
        let rise = Rise {
            velocity: velocity.y,
            gravity,
        };
        let Some(rises_s) = self.meets_a_roof(feet, rise, way, seconds, body) else {
            return self.glide(feet, velocity, gravity, seconds, body, limits);
        };
        // As under stone, the roof takes the rise and the rest of the time is a fall.
        let risen = if rises_s > AT_ONCE_S {
            self.glide(feet, velocity, gravity, rises_s, body, limits)?
        } else {
            Flown {
                feet,
                velocity,
                support: Support::Air,
                met_wall: false,
                met_roof: false,
                seconds_left: 0.,
            }
        };
        let left_s = seconds - rises_s;
        if risen.support != Support::Air {
            return Some(Flown {
                seconds_left: risen.seconds_left + left_s,
                ..risen
            });
        }
        let falls = risen.velocity.with_y(risen.velocity.y.min(0.));
        let fallen = self.glide(risen.feet, falls, gravity, left_s, body, limits)?;
        Some(Flown {
            met_wall: risen.met_wall || fallen.met_wall,
            met_roof: true,
            ..fallen
        })
    }

    /// A body that only touches a box still fits, or it could not stand up beside one.
    fn is_clear(&self, feet: Vec3, body: BodySize) -> bool {
        let overlaps = |one: &MovingBox| {
            one.is_beside(feet, body, 0.) && one.gap(feet.xz()).units < TOUCHES * body.radius_m
        };
        !self.boxes().any(overlaps) && self.solid.is_clear(feet, body)
    }

    fn is_in_deep_water(&self, feet: Vec3, limits: StepLimits) -> bool {
        self.solid.is_in_deep_water(feet, limits)
    }

    fn climbing_stone(&self) -> Option<&Stone> {
        self.solid.climbing_stone()
    }

    fn free_for_climb(&self, from: Vec3, to: Vec3, body: BodySize, check: ClimbCheck) -> bool {
        self.boxes().all(|one| {
            let middle = Vec3::Y * (0.5 * body.height_m);
            one.ball_way(from + middle, to + middle, body.radius_m) >= 1.
        }) && self.solid.free_for_climb(from, to, body, check)
    }
}

#[cfg(test)]
mod riding;

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_4;

    use super::*;

    /// Open ground at the height 0 and none east of `edge`.
    struct Ground {
        edge: f32,
    }

    impl Footing for Ground {
        fn step(&self, feet: Vec3, along: Vec2, _: BodySize, limits: StepLimits) -> Stepped {
            let to = feet + Vec3::new(along.x, 0., along.y);
            let has_floor = to.x < self.edge && feet.y <= limits.down_m;
            Stepped {
                feet: if has_floor { to.with_y(0.) } else { feet },
                ground_normal: Vec3::Y,
                blocked: !has_floor,
            }
        }

        fn step_in_air(
            &self,
            feet: Vec3,
            velocity: Vec3,
            gravity: f32,
            seconds: f32,
            _: BodySize,
            _: StepLimits,
        ) -> Option<Flown> {
            let velocity = velocity - Vec3::Y * gravity * seconds;
            Some(Flown {
                feet: feet + velocity * seconds,
                velocity,
                support: Support::Air,
                met_wall: false,
                met_roof: false,
                seconds_left: 0.,
            })
        }

        fn is_clear(&self, _: Vec3, _: BodySize) -> bool {
            true
        }

        fn is_in_deep_water(&self, _: Vec3, _: StepLimits) -> bool {
            false
        }
    }

    const OPEN: Ground = Ground { edge: f32::MAX };
    const BODY: BodySize = BodySize {
        radius_m: 0.9,
        height_m: 5.2,
    };
    const LIMITS: StepLimits = StepLimits {
        up_m: 1.05,
        down_m: 1.2,
        steepest_rad: FRAC_PI_4,
    };

    fn wall() -> MovingBox {
        MovingBox {
            placed: Transform::from_xyz(5., 2., 0.),
            half: Vec3::new(0.5, 2., 3.),
            velocity: Vec3::ZERO,
            spin_rad_s: 0.,
            carries: false,
        }
    }

    fn platform(height: f32) -> MovingBox {
        MovingBox {
            placed: Transform::from_xyz(0., height - 0.2, 0.),
            half: Vec3::new(3., 0.2, 3.),
            carries: true,
            ..wall()
        }
    }

    fn walk(boxes: &[MovingBox], ground: &Ground, mut feet: Vec3, along: Vec2) -> Stepped {
        let mut solids = MovingSolids::default();
        solids.set("test", boxes.to_vec());
        let mut last = None;
        for _ in 0..60 {
            let stepped = solids
                .around(feet, ground)
                .step(feet, along / 60., BODY, LIMITS);
            feet = stepped.feet;
            last = Some(stepped);
        }
        last.unwrap()
    }

    #[test]
    fn a_body_stops_at_a_box_and_slides_along_it() {
        let stopped = walk(&[wall()], &OPEN, Vec3::ZERO, Vec2::new(10., 0.));
        assert!(stopped.blocked);
        assert!((stopped.feet.x - 3.6).abs() < 0.01, "{}", stopped.feet);

        let slid = walk(&[wall()], &OPEN, Vec3::ZERO, Vec2::new(5., 2.));
        assert!((slid.feet.x - 3.6).abs() < 0.01, "{}", slid.feet);
        assert!((slid.feet.z - 2.).abs() < 0.05, "{}", slid.feet);
    }

    #[test]
    fn whoever_is_in_a_box_gets_out_and_not_deeper() {
        let inside = Vec3::new(4.2, 0., 0.);
        let out = walk(&[wall()], &OPEN, inside, Vec2::new(-3., 0.));
        assert!((out.feet.x - 1.2).abs() < 0.01, "{}", out.feet);
        let deeper = walk(&[wall()], &OPEN, inside, Vec2::new(3., 0.));
        assert!((deeper.feet.x - 4.2).abs() < 0.05, "{}", deeper.feet);
    }

    #[test]
    fn a_box_overhead_or_underfoot_holds_nobody() {
        let mut high = wall();
        high.placed.translation.y = 8.;
        let under = walk(&[high], &OPEN, Vec3::ZERO, Vec2::new(10., 0.));
        assert!((under.feet.x - 10.).abs() < 0.01);
    }

    #[test]
    fn a_turned_box_is_as_wide_as_its_corner_reaches() {
        let mut turned = wall();
        turned.half = Vec3::new(1., 2., 1.);
        turned.placed.rotation = Quat::from_rotation_y(FRAC_PI_4);
        let gap = turned.gap(Vec2::new(0., 0.));
        assert!((gap.units - (5. - 2_f32.sqrt())).abs() < 1e-3, "{gap:?}");
        assert!(gap.out.distance(Vec2::NEG_X) < 1e-3, "{gap:?}");
    }

    #[test]
    fn a_low_top_is_stepped_on_and_a_high_one_is_not() {
        let start = Vec3::new(-6., 0., 0.);
        let on = walk(&[platform(1.)], &OPEN, start, Vec2::new(6., 0.));
        assert!((on.feet.y - 1.).abs() < 1e-3, "{}", on.feet);
        let beside = walk(&[platform(1.5)], &OPEN, start, Vec2::new(6., 0.));
        assert_eq!(beside.feet.y, 0.);
        assert!((beside.feet.x + 3.9).abs() < 0.01, "{}", beside.feet);
    }

    #[test]
    fn over_a_shaft_the_cabins_floor_carries_and_ends() {
        let shaft = Ground { edge: -10. };
        let cabin = [platform(0.)];
        let there = walk(&cabin, &shaft, Vec3::ZERO, Vec2::new(2., 0.));
        assert!((there.feet.x - 2.).abs() < 0.01 && !there.blocked);
        let end = walk(&cabin, &shaft, Vec3::ZERO, Vec2::new(9., 0.));
        assert!(end.blocked && end.feet.x <= 3.01, "{}", end.feet);
    }

    #[test]
    fn a_leaning_top_is_as_high_as_it_is_there() {
        let mut plank = platform(1.);
        plank.placed.rotation = Quat::from_rotation_z(0.1);
        let [low, high] = [-2., 2.].map(|x| plank.top_at(Vec2::new(x, 0.)).unwrap());
        assert!((high - low - 4. * 0.1_f32.tan()).abs() < 1e-3);
        assert_eq!(plank.top_at(Vec2::new(4., 0.)), None);
    }

    #[test]
    fn a_top_that_turns_takes_a_body_round_with_it() {
        let mut deck = platform(0.7);
        let mut solids = MovingSolids::default();
        solids.set("deck", vec![deck]);
        let mut feet = Vec3::new(2., 0.7, 0.);
        for picture in 1..=600 {
            deck.placed.rotation = Quat::from_rotation_y(0.005 * picture as f32);
            solids.set("deck", vec![deck]);
            let carried = solids.around(feet, &OPEN).carried(feet).unwrap();
            assert!((carried.turned_rad - 0.005).abs() < 1e-4, "{carried:?}");
            feet = carried.feet;
            solids.settle();
        }
        let expected = Quat::from_rotation_y(3.) * Vec3::X * 2. + Vec3::Y * 0.7;
        assert!(feet.distance(expected) < 1e-2, "{feet}");
        let on_the_ground = Vec3::new(2., 0., 0.);
        let around = solids.around(on_the_ground, &OPEN);
        assert_eq!(around.carried(on_the_ground), None);
    }

    #[test]
    fn a_fast_floor_takes_a_body_with_it_at_a_low_picture_rate() {
        for speed in [13., -13.] {
            let mut solids = MovingSolids::default();
            solids.set("cabin", vec![platform(1600.)]);
            solids.settle();
            let mut feet = Vec3::Y * 1600.;
            for picture in 1..=20 {
                let height = 1600. + speed * 0.1 * picture as f32;
                solids.set("cabin", vec![platform(height)]);
                feet = solids.around(feet, &OPEN).carried(feet).unwrap().feet;
                assert!((feet.y - height).abs() < 1e-3, "{feet}");
                assert!(solids.around(feet, &OPEN).is_clear(feet, BODY));
                solids.settle();
            }
        }
    }

    #[test]
    fn what_nobody_sets_again_stands_still() {
        let mut solids = MovingSolids::default();
        solids.set("cabin", vec![platform(0.)]);
        solids.set("cabin", vec![platform(3.)]);
        let carried = |solids: &MovingSolids, feet| solids.around(feet, &OPEN).carried(feet);
        assert_eq!(carried(&solids, Vec3::ZERO).unwrap().feet, Vec3::Y * 3.);
        solids.settle();
        assert_eq!(carried(&solids, Vec3::Y * 3.), None);
    }

    #[test]
    fn a_rising_floor_does_not_pass_a_body_in_the_air() {
        let mut solids = MovingSolids::default();
        solids.set("cabin", vec![platform(0.)]);
        solids.settle();
        solids.set("cabin", vec![platform(0.6)]);
        let feet = Vec3::Y * 0.1;
        let flown = solids
            .around(feet, &Ground { edge: -10. })
            .step_in_air(feet, Vec3::ZERO, 30., 1. / 60., BODY, LIMITS)
            .unwrap();
        assert!(matches!(flown.support, Support::Floor { .. }));
        assert_eq!(flown.feet.y, 0.6);
    }

    #[test]
    fn a_falling_body_lands_on_a_top_that_carries() {
        let mut solids = MovingSolids::default();
        solids.set("test", vec![platform(1.5)]);
        let mut at = (Vec3::new(1., 4., 0.), Vec3::ZERO);
        for _ in 0..200 {
            let flown = solids
                .around(at.0, &OPEN)
                .step_in_air(at.0, at.1, 30., 1. / 60., BODY, LIMITS)
                .unwrap();
            if matches!(flown.support, Support::Floor { .. }) {
                assert!((flown.feet.y - 1.5).abs() < 1e-3);
                return;
            }
            at = (flown.feet, flown.velocity);
        }
        panic!("it fell through to {}", at.0);
    }

    fn wide_floor() -> MovingBox {
        MovingBox {
            half: Vec3::new(20., 0.2, 20.),
            ..platform(0.)
        }
    }

    /// A slab whose underside is `height` up.
    fn roof(height: f32) -> MovingBox {
        MovingBox {
            carries: false,
            ..platform(height + 0.4)
        }
    }

    /// The highest feet of a jump at 11 units a second from `from`, and whether a roof stopped it.
    fn highest(over: Option<MovingBox>, from: Vec3, rate: u16) -> (f32, bool) {
        let mut solids = MovingSolids::default();
        solids.set("test", over.into_iter().chain([wide_floor()]).collect());
        let (mut feet, mut velocity) = (from, Vec3::Y * 11.);
        let (mut high, mut met_roof) = (from.y, false);
        for _ in 0..2 * rate {
            let flown = solids
                .around(feet, &OPEN)
                .step_in_air(feet, velocity, 30., 1. / f32::from(rate), BODY, LIMITS)
                .unwrap();
            (feet, velocity) = (flown.feet, flown.velocity);
            high = high.max(feet.y);
            met_roof |= flown.met_roof;
        }
        assert!(feet.y.abs() < 1e-3, "it came down to {feet}");
        (high, met_roof)
    }

    #[test]
    fn the_underside_of_a_box_ends_a_rise() {
        for rate in [20, 60, 144] {
            let (high, met_roof) = highest(Some(roof(6.2)), Vec3::ZERO, rate);
            assert!(met_roof, "{rate}");
            assert!((0.8..=1.).contains(&high), "{high} at {rate}");
            // Without a head's room at all the feet stay where they are.
            let (high, met_roof) = highest(Some(roof(5.2)), Vec3::ZERO, rate);
            assert!(met_roof && high < 0.01, "{high} at {rate}");
        }
    }

    #[test]
    fn a_roof_beside_or_far_above_a_jump_does_not_end_it() {
        for rate in [20, 60, 144] {
            let (free, _) = highest(None, Vec3::ZERO, rate);
            assert!(free > 1.7);
            for (over, from) in [(roof(6.2), Vec3::X * 4.), (roof(7.5), Vec3::ZERO)] {
                let (high, met_roof) = highest(Some(over), from, rate);
                assert_eq!((high, met_roof), (free, false), "{from} at {rate}");
            }
        }
    }

    #[test]
    fn a_jump_under_a_roof_still_stops_at_a_wall() {
        let mut solids = MovingSolids::default();
        solids.set("test", vec![wall(), roof(6.), wide_floor()]);
        let mut at = (Vec3::X * 2., Vec3::new(9., 11., 0.));
        for _ in 0..60 {
            let flown = solids
                .around(at.0, &OPEN)
                .step_in_air(at.0, at.1, 30., 1. / 60., BODY, LIMITS)
                .unwrap();
            at = (flown.feet, flown.velocity.with_x(9.));
            assert!(flown.feet.x < 3.61 && flown.feet.y < 0.81, "{}", flown.feet);
        }
    }

    #[test]
    fn only_a_floor_and_a_roof_that_go_together_are_a_room() {
        let by = Vec3::new(0.3, -0.5, 0.);
        let feet = Vec3::Y * 0.8;
        let gone = |before: [MovingBox; 2], ways: [Vec3; 2]| {
            let mut solids = MovingSolids::default();
            solids.set("test", before.to_vec());
            solids.settle();
            let after = [0, 1].map(|one| {
                let mut moved = before[one];
                moved.placed.translation += ways[one];
                moved
            });
            solids.set("test", after.to_vec());
            solids.around(feet, &OPEN).room_has_gone(feet)
        };
        let car = [platform(0.), roof(6.)];
        assert!(gone(car, [by, by]).unwrap().distance(by) < 1e-3);
        assert_eq!(gone(car, [Vec3::ZERO; 2]), None);
        assert_eq!(gone(car, [by, Vec3::ZERO]), None, "a floor of its own");
        assert_eq!(gone(car, [Vec3::ZERO, by]), None, "a roof of its own");
        let mut beside = car;
        beside[1].placed.translation.x = 9.;
        assert_eq!(gone(beside, [by, by]), None, "an open deck");
    }

    #[test]
    fn the_eyes_ball_stops_before_a_box_and_leaves_one() {
        let mut solids = MovingSolids::default();
        solids.set("test", vec![wall()]);
        let way = |from: Vec3, to: Vec3| solids.ball_way(from, to, 0.5);
        let through = way(Vec3::Y * 2., Vec3::new(10., 2., 0.));
        assert!((through - 0.4).abs() < 1e-3, "{through}");
        assert_eq!(way(Vec3::Y * 2., Vec3::new(0., 2., 9.)), 1.);
        assert_eq!(way(Vec3::new(5., 2., 0.), Vec3::new(9., 2., 0.)), 1.);
    }

    #[test]
    fn nobody_fits_into_a_box_but_beside_it() {
        let mut solids = MovingSolids::default();
        solids.set("test", vec![wall()]);
        let fits = |x: f32| {
            let feet = Vec3::new(x, 0., 0.);
            solids.around(feet, &OPEN).is_clear(feet, BODY)
        };
        assert!(fits(3.6) && !fits(4.2) && !fits(5.));
    }

    #[test]
    fn an_owner_replaces_only_its_own_boxes() {
        let mut solids = MovingSolids::default();
        solids.set("one", vec![wall()]);
        solids.set("other", vec![wall(), wall()]);
        solids.set("other", vec![wall()]);
        assert_eq!(solids.all().count(), 2);
        solids.set("one", Vec::new());
        assert_eq!(solids.all().count(), 1);
    }
}
