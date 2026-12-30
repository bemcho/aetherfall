//! The body on foot stops at people, or slides past them (Gregory, *Game Engine Architecture*,
//! character movement against collision geometry). It never pushes them, and they never push it: it
//! moves only by its own keys, and the stone has the last word on every step.
//!
//! Everybody is a row of round, upright posts where the picture before drew them. Whoever stands
//! inside one can go any way that does not lead deeper into it, so nothing ever throws the body out.

use std::{cell::OnceCell, f32::consts::TAU};

use bevy::prelude::*;
use gt_collision::{BodySize, Flown, StepLimits, Stepped};

use super::{
    stone::{ClimbCheck, Footing, Stone},
    walker::WalkRules,
};
use crate::home::walkers::life::{self, Gait, LifeState, Role};

/// Who is farther from the feet than this cannot be reached in one picture. In real metres.
const NEAR_M: f32 = 4.;
/// Shorter ways than this are the rounding of places far from the city's middle, in city units.
/// Without it feet at rest against somebody would creep, and the figure would turn after them.
const ROUNDING: f32 = 2e-4;
/// The longest piece of a way, as a share of the body's radius: as `SolidMesh::step` has it.
const PIECE: f32 = 0.5;
/// How far before and behind its middle a dog's outer posts stand, as a share of its reach to a
/// side: the models are 1.8 and 1.94 times as long as they are wide at the walk.
const DOG_ENDS: f32 = 0.9;
/// How high a dog's nose is, and nearly its rump, as a share of its height. On a slope they lean out by
/// that much times the lean over the paws on the lower side.
const DOG_LEANS_FROM: f32 = 0.75;
/// How far behind their place before a bench somebody sits, as large as their model. In real metres.
const SEAT_BEHIND_M: f32 = 0.3;
/// A way that hits somebody so squarely that less than this share of it would lead round them ends
/// there: 0.065 of a grown person's 0.35 real metres to each side. Without it the body would creep
/// round everybody, and the figure turn sideways for it.
const SQUARE_ON: f32 = 0.1;
/// How many ways out are looked for all round.
const WAYS_OUT: u8 = 12;
/// A way leads out if so many pieces of it end so many radii away: 0.9 of 1.2 real metres, which a
/// walk covers within a second.
const PIECES_OUT: u8 = 8;
const RADII_OUT: f32 = 3.;

/// Everybody in the city as the last picture drew them.
pub(super) type People<'w, 's> = Query<
    'w,
    's,
    (
        &'static life::Walker,
        &'static LifeState,
        &'static Transform,
        &'static Visibility,
    ),
>;

/// A round, upright piece of somebody.
#[derive(Clone, Copy, Debug)]
pub(super) struct Post {
    at: Vec2,
    radius: f32,
    soles: f32,
    top: f32,
    /// Whether they walk on by themselves, and so hold nobody for long.
    walks_on: bool,
}

impl Post {
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    pub(super) fn cylinder(self) -> (Vec3, f32, f32) {
        (
            Vec3::new(self.at.x, (self.top + self.soles) * 0.5, self.at.y),
            self.radius,
            self.top - self.soles,
        )
    }

    /// The posts of somebody whose feet are at `stands`. A dog is longer than wide, and whoever sits
    /// is behind the place where they stood. On a slope a dog's posts stand on the line it lies along,
    /// and the lower one goes out to where its nose or rump leans. The others stay with its paws.
    pub(super) fn row_of(
        walker: &life::Walker,
        state: &LifeState,
        stands: &Transform,
    ) -> Vec<Self> {
        let ahead = stands.forward();
        let level_ahead = ahead.xz();
        let ahead_by = match (walker.role, state.gait) {
            (Role::Dog, _) => {
                let end = DOG_ENDS * walker.reach_m;
                let leans = DOG_LEANS_FROM * walker.height_m * ahead.y / level_ahead.length();
                vec![-end - leans.max(0.), 0., end - leans.min(0.)]
            }
            (_, Gait::SitsDown { .. } | Gait::Sits { .. } | Gait::GetsUp { .. }) => {
                // The city's scale is in `size` already.
                vec![-SEAT_BEHIND_M * walker.size, 0.]
            }
            _ => vec![0.],
        };
        let middle = stands.translation;
        ahead_by
            .into_iter()
            .map(|by| {
                let soles = middle.y + ahead.y * by;
                Self {
                    at: middle.xz() + level_ahead * by,
                    radius: walker.reach_m,
                    soles,
                    top: soles + walker.height_m,
                    walks_on: state.is_on_the_way(),
                }
            })
            .collect()
    }

    /// Whether some of the body is as high as this. Feet above a head are not inside anybody, nor is
    /// who walks on another storey.
    fn is_beside(&self, feet_y: f32, body: BodySize) -> bool {
        feet_y < self.top && feet_y + body.height_m > self.soles
    }

    /// How far outside this a point is, less than 0 within it.
    #[cfg(test)]
    pub(super) fn past_m(&self, at: Vec2) -> f32 {
        self.room_to(at, 0.)
    }

    /// How far over its top or under its soles a height is, less than 0 between them.
    #[cfg(test)]
    pub(super) fn past_its_ends_m(&self, y: f32) -> f32 {
        (y - self.top).max(self.soles - y)
    }

    fn room_to(&self, at: Vec2, radius: f32) -> f32 {
        self.at.distance(at) - self.radius - radius
    }

    /// Where a body of `radius` on its way `along` from `from` first touches this. Never where the way leads
    /// off: from a round post that way never comes back.
    fn touched(&self, from: Vec2, along: Vec2, radius: f32) -> Option<Touch> {
        let off = from - self.at;
        let nears = off.dot(along);
        if nears >= 0. {
            return None;
        }
        let apart = self.radius + radius;
        let outside = off.length_squared() - apart * apart;
        let share = if outside <= 0. {
            0.
        } else {
            let length = along.length_squared();
            let meets = nears * nears - length * outside;
            if meets <= 0. {
                return None;
            }
            ((-nears - meets.sqrt()) / length).max(0.)
        };
        (share <= 1.).then(|| Touch {
            share,
            away: (off + along * share).normalize_or_zero(),
        })
    }
}

#[derive(Clone, Copy, Debug)]
struct Touch {
    /// How much of the way is free before it.
    share: f32,
    /// From the post to the body.
    away: Vec2,
}

fn is_near(stands: &Transform, feet: Vec3, rules: &WalkRules) -> bool {
    stands.translation.distance(feet) < rules.scale.metres(NEAR_M)
}

/// What a body stands on, with the people who stand there too. Lives for one picture.
pub(super) struct AmongPeople<'a, S> {
    solid: &'a S,
    posts: Vec<Post>,
    /// A landing below the street can be farther than the ordinary four-metre
    /// neighbourhood. These additional posts only participate in route checks.
    climb_only: Vec<Post>,
    /// How far the body reaches to each side. A lying one feels its way over the stone with a little
    /// less: people asked by that would let it turn into them, and the next picture would lead it out.
    radius: f32,
    /// Whether people who stand leave the body no way out. Then nobody counts in this picture: the
    /// body is never held for good by others. For whoever walks on it waits. Asked once, for the
    /// first post of the body that has somebody within reach. A lying body has more of them, so
    /// people at both sides can hold it until it gets up: that they never hinder.
    is_shut_in: OnceCell<bool>,
}

impl<'a, S: Footing> AmongPeople<'a, S> {
    pub(super) fn near(feet: Vec3, people: &People, solid: &'a S, rules: &WalkRules) -> Self {
        let posts = people
            .iter()
            .filter(|&(_, _, stands, visibility)| {
                *visibility != Visibility::Hidden && is_near(stands, feet, rules)
            })
            .flat_map(|(walker, state, stands, _)| Post::row_of(walker, state, stands))
            .collect();
        Self::of(posts, rules.body().radius_m, solid)
    }

    pub(super) fn of(posts: Vec<Post>, radius: f32, solid: &'a S) -> Self {
        Self {
            solid,
            posts,
            climb_only: Vec::new(),
            radius,
            is_shut_in: OnceCell::new(),
        }
    }

    /// Gather the rest only while planning or following a climb. Their height
    /// and distance from each leg are tested by free_for_climb. A normal step
    /// or jump still asks only the original nearby posts.
    pub(super) fn include_climb_route(&mut self, feet: Vec3, people: &People, rules: &WalkRules) {
        self.climb_only.extend(
            people
                .iter()
                .filter(|&(_, _, stands, visibility)| {
                    *visibility != Visibility::Hidden && !is_near(stands, feet, rules)
                })
                .flat_map(|(walker, state, stands, _)| Post::row_of(walker, state, stands)),
        );
    }

    /// The same without those who walk on.
    fn with_those_who_stay(&self) -> Self {
        let stay = self.posts.iter().filter(|post| !post.walks_on);
        Self::of(stay.copied().collect(), self.radius, self.solid)
    }

    fn beside(&self, feet_y: f32, body: BodySize) -> impl Iterator<Item = &Post> {
        self.posts
            .iter()
            .filter(move |post| post.is_beside(feet_y, body))
    }

    /// The first of `posts` that the way touches.
    fn first_touched<'p>(
        &self,
        posts: impl Iterator<Item = &'p Post>,
        from: Vec2,
        along: Vec2,
    ) -> Option<(&'p Post, Touch)> {
        posts
            .filter_map(|post| Some((post, post.touched(from, along, self.radius)?)))
            .min_by(|(_, one), (_, other)| one.share.total_cmp(&other.share))
    }

    /// `along` as far as people let the body go, round each one it touches. It ends at whom it hits
    /// square on, and where it would lead back or into somebody it has just gone round: turning on
    /// there would shake.
    fn way_past(&self, feet: Vec3, along: Vec2, body: BodySize) -> Vec2 {
        let mut ahead: Vec<&Post> = self.beside(feet.y, body).collect();
        let mut gone_round: Vec<Vec2> = Vec::new();
        let (mut went, mut left) = (Vec2::ZERO, along);
        while let Some((touched, Touch { share, away })) =
            self.first_touched(ahead.iter().copied(), feet.xz() + went, left)
        {
            went += left * share;
            let ahead_of_them = left * (1. - share);
            left = ahead_of_them - away * ahead_of_them.dot(away);
            let is_square_on = left.length() < SQUARE_ON * ahead_of_them.length();
            if is_square_on
                || left.dot(along) <= 0.
                || gone_round.iter().any(|away| left.dot(*away) < 0.)
            {
                return went;
            }
            gone_round.push(away);
            ahead.retain(|&post| !std::ptr::eq(post, touched));
        }
        went + left
    }

    /// Whether a step along `along` that ends at `to` neither leads back nor deeper into anybody.
    fn is_fair(&self, from: Vec3, to: Vec3, along: Vec2, body: BodySize) -> bool {
        (to - from).xz().dot(along) >= 0. && self.is_no_deeper(from, to, body)
    }

    fn is_no_deeper(&self, from: Vec3, to: Vec3, body: BodySize) -> bool {
        self.beside(to.y, body).all(|post| {
            post.room_to(to.xz(), self.radius)
                >= post.room_to(from.xz(), self.radius).min(0.) - ROUNDING
        })
    }

    fn step_on_the_solid(
        &self,
        feet: Vec3,
        along: Vec2,
        body: BodySize,
        limits: StepLimits,
    ) -> Stepped {
        if along.length() > ROUNDING {
            return self.solid.step(feet, along, body, limits);
        }
        Stepped {
            feet,
            ground_normal: Vec3::Y,
            blocked: true,
        }
    }

    /// One short piece of a step. The solid can lead it aside into somebody. Then it goes that way
    /// only up to them, or stays.
    fn piece(&self, feet: Vec3, along: Vec2, body: BodySize, limits: StepLimits) -> Stepped {
        let free = self.way_past(feet, along, body);
        let stepped = self.step_on_the_solid(feet, free, body, limits);
        if self.is_fair(feet, stepped.feet, along, body) {
            return Stepped {
                blocked: stepped.blocked || free != along,
                ..stepped
            };
        }
        let led = (stepped.feet - feet).xz();
        let share = self
            .first_touched(self.beside(stepped.feet.y, body), feet.xz(), led)
            .map_or(1., |(_, touch)| touch.share);
        let nearer = self.step_on_the_solid(feet, led * share, body, limits);
        Stepped {
            feet: if self.is_fair(feet, nearer.feet, along, body) {
                nearer.feet
            } else {
                feet
            },
            blocked: true,
            ..nearer
        }
    }

    fn step_past(&self, feet: Vec3, along: Vec2, body: BodySize, limits: StepLimits) -> Stepped {
        let pieces = (along.length() / (body.radius_m * PIECE)).ceil().max(1.);
        let motion = along / pieces;
        let mut result = Stepped {
            feet,
            ground_normal: Vec3::Y,
            blocked: false,
        };
        for _ in 0..pieces as u32 {
            let piece = self.piece(result.feet, motion, body, limits);
            result = Stepped {
                blocked: result.blocked || piece.blocked,
                ..piece
            };
        }
        result
    }

    /// Whether somebody is right beside the body and no way leads out, not even slowly round them.
    fn shuts_in(&self, feet: Vec3, body: BodySize, limits: StepLimits) -> bool {
        let nearest = self
            .beside(feet.y, body)
            .map(|post| (post.room_to(feet.xz(), self.radius), post))
            .filter(|(room, _)| *room <= body.radius_m * PIECE)
            .min_by(|(one, _), (other, _)| one.total_cmp(other));
        let Some((_, nearest)) = nearest else {
            return false;
        };
        // Mostly the first way does, straight away from them.
        let away = (feet.xz() - nearest.at).try_normalize().unwrap_or(Vec2::X);
        !(0..WAYS_OUT).any(|way| {
            let turn = TAU * f32::from(way) / f32::from(WAYS_OUT);
            self.leads_out(feet, Vec2::from_angle(turn).rotate(away), body, limits)
        })
    }

    fn leads_out(&self, feet: Vec3, way: Vec2, body: BodySize, limits: StepLimits) -> bool {
        let along = way * (body.radius_m * PIECE);
        let mut end = feet;
        for _ in 0..PIECES_OUT {
            let next = self.piece(end, along, body, limits).feet;
            if next == end {
                break;
            }
            end = next;
        }
        end.xz().distance(feet.xz()) >= body.radius_m * RADII_OUT
    }
}

impl<S: Footing> Footing for AmongPeople<'_, S> {
    fn meets_person(&self, from: Vec3, along: Vec2, body: BodySize) -> bool {
        self.beside(from.y, body)
            .any(|post| post.touched(from.xz(), along, self.radius).is_some())
    }

    fn step(&self, feet: Vec3, along: Vec2, body: BodySize, limits: StepLimits) -> Stepped {
        // A step in place asks the ground for support. Nearby people can
        // obstruct a stride but cannot take the floor away.
        if along == Vec2::ZERO {
            return self.solid.step(feet, along, body, limits);
        }
        let reaches = along.length() + ROUNDING;
        let is_alone = || {
            self.posts
                .iter()
                .all(|post| post.room_to(feet.xz(), self.radius) > reaches)
        };
        let is_shut_in = || {
            *self
                .is_shut_in
                .get_or_init(|| self.with_those_who_stay().shuts_in(feet, body, limits))
        };
        if is_alone() || is_shut_in() {
            return self.solid.step(feet, along, body, limits);
        }
        self.step_past(feet, along, body, limits)
    }

    /// Round people as on the ground, and down in any case, so nobody can be shut in here. Feet over a
    /// head pass above it. Where the stone would lead the body into somebody it only falls.
    fn step_in_air(
        &self,
        feet: Vec3,
        velocity: Vec3,
        gravity: f32,
        seconds: f32,
        body: BodySize,
        limits: StepLimits,
    ) -> Option<Flown> {
        let fly = |level: Vec2| {
            let velocity = Vec3::new(level.x, velocity.y, level.y);
            self.solid
                .step_in_air(feet, velocity, gravity, seconds, body, limits)
        };
        let along = velocity.xz() * seconds;
        let free = self.way_past(feet, along, body);
        let is_turned = free != along;
        let level = if is_turned {
            free / seconds
        } else {
            velocity.xz()
        };
        let flown = fly(level)?;
        let is_led_in = !self.is_no_deeper(feet, flown.feet, body);
        let flown = if is_led_in { fly(Vec2::ZERO)? } else { flown };
        Some(Flown {
            met_wall: flown.met_wall || is_turned || is_led_in,
            ..flown
        })
    }

    /// People keep nobody down: a body that stands up grows higher, not wider, and so comes no
    /// deeper into anybody.
    fn is_clear(&self, feet: Vec3, body: BodySize) -> bool {
        self.solid.is_clear(feet, body)
    }

    fn is_in_deep_water(&self, feet: Vec3, limits: StepLimits) -> bool {
        self.solid.is_in_deep_water(feet, limits)
    }

    fn climbing_stone(&self) -> Option<&Stone> {
        self.solid.climbing_stone()
    }

    fn free_for_climb(&self, from: Vec3, to: Vec3, body: BodySize, check: ClimbCheck) -> bool {
        let way = (to - from).xz();
        let clear = |post: &Post| {
            if post.top <= from.y.min(to.y) || post.soles >= from.y.max(to.y) + body.height_m {
                return true;
            }
            let along = (post.at - from.xz()).dot(way) / way.length_squared().max(f32::EPSILON);
            let nearest = from.xz() + way * along.clamp(0., 1.);
            post.room_to(nearest, body.radius_m) > 0.
        };
        // Someone who arrives after takeoff cannot hold the body in the
        // air indefinitely. Doors and stone always have the last word.
        (check == ClimbCheck::AfterCrowdWait
            || self.posts.iter().chain(&self.climb_only).all(clear))
            && self.solid.free_for_climb(from, to, body, check)
    }
}

/// Where a step over open, level ground leads among `people`, in the city's units.
#[cfg(test)]
pub(in crate::home) fn step_in_the_open<'p>(
    people: impl Iterator<Item = (&'p life::Walker, LifeState, Transform)>,
    feet: Vec3,
    along: Vec2,
) -> Vec3 {
    struct OpenGround;

    impl Footing for OpenGround {
        fn step(&self, feet: Vec3, along: Vec2, _: BodySize, _: StepLimits) -> Stepped {
            Stepped {
                feet: feet + Vec3::new(along.x, 0., along.y),
                ground_normal: Vec3::Y,
                blocked: false,
            }
        }

        fn step_in_air(
            &self,
            _: Vec3,
            _: Vec3,
            _: f32,
            _: f32,
            _: BodySize,
            _: StepLimits,
        ) -> Option<Flown> {
            None
        }

        fn is_clear(&self, _: Vec3, _: BodySize) -> bool {
            true
        }

        fn is_in_deep_water(&self, _: Vec3, _: StepLimits) -> bool {
            false
        }
    }

    let rules = WalkRules::trial();
    let posts = people
        .filter(|(_, _, stands)| is_near(stands, feet, &rules))
        .flat_map(|(walker, state, stands)| Post::row_of(walker, &state, &stands))
        .collect();
    let among = AmongPeople::of(posts, rules.body().radius_m, &OpenGround);
    among.step(feet, along, rules.body(), rules.limits()).feet
}
