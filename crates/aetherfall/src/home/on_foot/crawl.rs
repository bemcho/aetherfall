//! Lying: a body as long as it is tall. An upright post cannot be long, so a row of them carries it:
//! one in the middle, where the walker is, and as many before it as behind it.

use bevy::prelude::*;
use gt_collision::{BodySize, Stepped};

use super::{
    stone::Footing,
    walker::{WalkRules, direction_of},
};

/// About two thirds of the way to a new slope are done in this time, so that the figure does not leap
/// on stairs.
const SETTLES_S: f32 = 0.12;
/// At the most a post ends up so far off the place that it was sent to, in city units.
const ARRIVED: f32 = 0.002;
/// A post is put only where one so much wider has room, in city units. `is_clear` forgives 0.002, so
/// 0.0002 stay free: a post that touches a wall gets no way from `step` any more, not even along it.
const WIDER: f32 = 0.0022;
/// How many posts carry each half of the body. They stand half a radius apart or less, so that the
/// end of a wall that comes to stand between two of them reaches about 1 cm into the body's side.
const POSTS: usize = 6;
const ALL_POSTS: usize = 1 + 2 * POSTS;
/// So much of its radius has a post that feels the way to the next one: it passes the end of a wall
/// that stands between the two of them, however deep that reaches into the body.
const FEELER: f32 = 0.96;
/// The post that a wall turns aside may send another one into a wall: so often the way is tried anew.
const TRIES: u8 = 4;
/// A way along a wall can end too near to it for a post to be put there, and `is_clear` answers only
/// to about 0.0005 beside a slanting wall. Then what is left of the way is tried turned by these, in
/// radians, or the wall would hold the body. Turning the wanted way instead makes it sway.
const ASIDE_RAD: [f32; 4] = [0.2, -0.2, 0.5, -0.5];

/// Where the posts of a lying body stand, from the one next to its middle to the one at its end. The
/// middle is the walker's place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Lying {
    ahead: [Vec3; POSTS],
    behind: [Vec3; POSTS],
}

/// How a lying body lies on uneven ground.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Slope {
    /// In radians, above 0 with the head higher than the heels.
    pub(super) pitch: f32,
    /// How far the body's middle is held over the ground there, in city units.
    pub(super) lift: f32,
}

impl Slope {
    pub(super) fn nearer_to(self, wanted: Self, seconds: f32) -> Self {
        let share = 1. - (-seconds / SETTLES_S).exp();
        Self {
            pitch: self.pitch.lerp(wanted.pitch, share),
            lift: self.lift.lerp(wanted.lift, share),
        }
    }
}

/// The body lying with its middle at `middle`, or nothing where it has no room for its length. The
/// only place that asks for that room: whoever lies down or turns has the answer from here.
pub(super) fn room_to_lie(
    middle: Vec3,
    facing: f32,
    solid: &impl Footing,
    rules: &WalkRules,
) -> Option<Lying> {
    let ahead = direction_of(facing);
    let full = rules.lying_post();
    let feeler = BodySize {
        radius_m: full.radius_m * FEELER,
        ..full
    };
    // Each post goes to its place from the one before it, so that no wall can stand between them.
    let half = |along: Vec2| {
        let (mut posts, mut at) = ([middle; POSTS], middle);
        for (post, number) in posts.iter_mut().zip(1_u8..) {
            let place = middle.xz() + along * (f32::from(number) / POSTS as f32);
            let there = solid.step(at, place - at.xz(), feeler, rules.limits()).feet;
            let landed = solid.step(there, place - there.xz(), full, rules.limits());
            at = standing_at(place, landed.feet, solid, rules)?;
            *post = at;
        }
        Some(posts)
    };
    Some(Lying {
        ahead: half(ahead * rules.scale.metres(rules.lying_ahead_m))?,
        behind: half(-ahead * rules.scale.metres(rules.lying_back_m))?,
    })
}

/// A post that `landed` beside its `place` in the body, put there if the stone leaves it room and a
/// little more.
fn standing_at(place: Vec2, landed: Vec3, solid: &impl Footing, rules: &WalkRules) -> Option<Vec3> {
    let post = Vec3::new(place.x, landed.y, place.y);
    let body = rules.lying_post();
    let wider = BodySize {
        radius_m: body.radius_m + WIDER,
        ..body
    };
    let stands = post.distance(landed) <= ARRIVED && solid.is_clear(post, wider);
    stands.then_some(post)
}

/// What is left of `way` when each post that meets a wall turns it aside for all of them, and where
/// that takes them.
fn way_for_all(
    posts: &[Vec3; ALL_POSTS],
    way: Vec2,
    step: impl Fn(Vec3, Vec2) -> Stepped,
) -> (Vec2, [Stepped; ALL_POSTS]) {
    let mut possible = way;
    for _ in 0..TRIES {
        let tried = possible;
        let landed = posts.map(|post| {
            let landed = step(post, possible);
            if landed.blocked {
                possible = (landed.feet - post).xz();
            }
            landed
        });
        if possible == tried {
            return (possible, landed);
        }
    }
    (possible, posts.map(|post| step(post, possible)))
}

/// All posts moved by `way`, or along the walls that they meet, and how the middle landed. Where one
/// of them has no room, the error is what the walls leave of the way.
fn all_moved(
    posts: &[Vec3; ALL_POSTS],
    way: Vec2,
    solid: &impl Footing,
    rules: &WalkRules,
) -> Result<(Stepped, [Vec3; ALL_POSTS]), Vec2> {
    let step = |post, way| solid.step(post, way, rules.lying_post(), rules.limits());
    let (possible, landed) = way_for_all(posts, way, step);
    let blocked = possible != way || landed.iter().any(|post| post.blocked);
    let mut moved = *posts;
    for (post, landed) in moved.iter_mut().zip(&landed) {
        *post = standing_at(post.xz() + possible, landed.feet, solid, rules).ok_or(possible)?;
    }
    let middle = Stepped {
        feet: moved[0],
        blocked,
        ..landed[0]
    };
    Ok((middle, moved))
}

impl Lying {
    fn head(self) -> Vec3 {
        self.ahead[POSTS - 1]
    }

    fn heels(self) -> Vec3 {
        self.behind[POSTS - 1]
    }

    /// Moves the whole body by `way`, or along the walls that its posts meet. It stays as straight as
    /// it is: a post that a wall turns aside takes all others with it.
    pub(super) fn crawl(
        self,
        middle: Vec3,
        way: Vec2,
        solid: &impl Footing,
        rules: &WalkRules,
    ) -> (Stepped, Self) {
        let posts = self.posts(middle);
        let beside_the_wall = |left| {
            let mut aside = ASIDE_RAD.into_iter().map(Vec2::from_angle);
            aside.find_map(|turn| {
                let (landed, posts) = all_moved(&posts, turn.rotate(left), solid, rules).ok()?;
                let blocked = true;
                Some((Stepped { blocked, ..landed }, posts))
            })
        };
        let moved = all_moved(&posts, way, solid, rules).map_or_else(beside_the_wall, Some);
        let Some((stepped, moved)) = moved else {
            let stays = Stepped {
                feet: middle,
                blocked: true,
                ..solid.step(middle, Vec2::ZERO, rules.lying_post(), rules.limits())
            };
            return (stays, self);
        };
        (stepped, Self::of_posts(&moved))
    }

    /// The middle first, then those ahead, then those behind.
    fn posts(self, middle: Vec3) -> [Vec3; ALL_POSTS] {
        let mut posts = [middle; ALL_POSTS];
        posts[1..=POSTS].copy_from_slice(&self.ahead);
        posts[1 + POSTS..].copy_from_slice(&self.behind);
        posts
    }

    fn of_posts(posts: &[Vec3; ALL_POSTS]) -> Self {
        let half = |first| std::array::from_fn(|post| posts[first + post]);
        Self {
            ahead: half(1),
            behind: half(1 + POSTS),
        }
    }

    #[cfg(test)]
    pub(super) fn ends(self) -> [Vec3; 2] {
        [self.head(), self.heels()]
    }

    pub(super) fn slope(self, middle: Vec3, rules: &WalkRules) -> Slope {
        let rise = self.head().y - self.heels().y;
        let length = self.head().xz().distance(self.heels().xz());
        let steepest = rules.limits().steepest_rad;
        let pitch = rise.atan2(length).clamp(-steepest, steepest);
        let from_the_heels = middle.xz().distance(self.heels().xz());
        // In a hollow the ends carry the body, on a ridge the middle does.
        let carried_at = self.heels().y + from_the_heels * pitch.tan();
        Slope {
            pitch,
            lift: (carried_at - middle.y).max(0.),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};

    use gt_collision::{RollDirection, SolidMesh};

    use super::*;
    use crate::home::on_foot::walker::{ANY_VELOCITY, Posture, Steering, Walker, turn_between};

    const CRAWL: Steering = Steering {
        forward: 1.,
        right: 0.,
        runs: true,
        crouches: false,
        crawls: true,
        jumps: false,
        rolls: None,
        roll_keys: [gt_collision::KeyState {
            held: false,
            released: false,
        }; 4],
    };
    const LIE: Steering = Steering {
        forward: 0.,
        ..CRAWL
    };
    const LET_GO: Steering = Steering {
        crawls: false,
        ..LIE
    };

    /// The faces of an upright box from one corner to the opposite one.
    fn block(low: [f32; 3], high: [f32; 3]) -> Vec<[Vec3; 3]> {
        let (low, high) = (Vec3::from(low), Vec3::from(high));
        let corner = |index: u8| {
            let side = |bit: u8| index & bit != 0;
            Vec3::select(BVec3::new(side(1), side(2), side(4)), high, low)
        };
        [
            [0, 1, 3, 2],
            [4, 5, 7, 6],
            [0, 1, 5, 4],
            [2, 3, 7, 6],
            [0, 2, 6, 4],
            [1, 3, 7, 5],
        ]
        .into_iter()
        .flat_map(|face| {
            let [a, b, c, d] = face.map(corner);
            [[a, b, c], [a, c, d]]
        })
        .collect()
    }

    /// Level ground 40 m wide with these blocks on it.
    fn ground_with(blocks: &[([f32; 3], [f32; 3])]) -> SolidMesh {
        let mut faces = block([-20., -1., -20.], [20., 0., 20.]);
        for &(low, high) in blocks {
            faces.extend(block(low, high));
        }
        SolidMesh::new(&faces).unwrap()
    }

    fn lying(walker: &Walker) -> Lying {
        match walker.posture {
            Posture::Lying(lying) => lying,
            other => panic!("not lying but {other:?} at {}", walker.feet),
        }
    }

    /// No post touches a wall: it has 0.0001 free all round, over what `is_clear` forgives.
    fn assert_free(lying: &Lying, middle: Vec3, solid: &SolidMesh, case: &str) {
        let body = WalkRules::in_metres().lying_post();
        let wider = BodySize {
            radius_m: body.radius_m + 0.0021,
            ..body
        };
        for post in lying.posts(middle) {
            assert!(solid.is_clear(post, wider), "{case}: {post}");
        }
    }

    /// `assert_free` for upright walls from one point to another, by the exact distance: beside a
    /// slanting wall `is_clear` calls a post that is free by 0.0005 touching in up to 22 % of cases.
    fn assert_free_of(walls: &[[Vec2; 2]], lying: &Lying, middle: Vec3) {
        let radius = f64::from(WalkRules::in_metres().lying_post().radius_m);
        for post in lying.posts(middle) {
            for wall in walls {
                let [a, b] = wall.map(Vec2::as_dvec2);
                let (to_post, along) = (post.xz().as_dvec2() - a, b - a);
                let share = (to_post.dot(along) / along.length_squared()).clamp(0., 1.);
                let free = to_post.distance(along * share) - radius;
                assert!(free >= 0.0001, "{post} is free of {wall:?} by {free}");
            }
        }
    }

    /// Pictures over `solid`, seen towards `yaw`. No post of a lying body ever touches a wall.
    fn go(
        walker: &mut Walker,
        solid: &SolidMesh,
        steering: Steering,
        yaw: f32,
        rate: u16,
        seconds: f32,
    ) {
        let is_free = |lying: &Lying, middle| assert_free(lying, middle, solid, "on the way");
        go_with(walker, solid, steering, yaw, rate, seconds, is_free);
    }

    /// `go` with its own `assert_free` after each picture of a lying body.
    fn go_with(
        walker: &mut Walker,
        solid: &SolidMesh,
        steering: Steering,
        yaw: f32,
        rate: u16,
        seconds: f32,
        assert_free: impl Fn(&Lying, Vec3),
    ) {
        let (rules, picture) = (WalkRules::in_metres(), 1. / f32::from(rate));
        for _ in 0..(seconds * f32::from(rate)).round() as u32 {
            walker.follow_keys(steering, yaw, solid, &rules);
            let way = walker.pace(steering, yaw, ANY_VELOCITY, &rules, picture);
            walker.step(solid, way, &rules, picture);
            if let Posture::Lying(lying) = walker.posture {
                assert_free(&lying, walker.feet);
            }
        }
    }

    #[test]
    fn a_crawl_goes_at_0_7_m_a_second_at_every_picture_rate_also_with_shift() {
        for rate in [20, 60, 144] {
            let mut walker = Walker::default();
            go(&mut walker, &ground_with(&[]), CRAWL, 0., rate, 2.);
            lying(&walker);
            assert!(
                (walker.feet.z + 1.4).abs() < 0.01,
                "{rate}: {}",
                walker.feet
            );
        }
    }

    #[test]
    fn head_first_the_hands_stop_at_the_wall_and_not_the_middle() {
        let solid = ground_with(&[([-5., 0., -4.], [5., 3., -3.])]);
        let mut walker = Walker::default();
        go(&mut walker, &solid, CRAWL, 0., 60, 5.);
        assert!((walker.feet.z + 1.8).abs() < 0.02, "{}", walker.feet);
        assert!(walker.velocity_m_s.length() < 0.05);
        assert!(walker.facing.abs() < 0.01, "{}", walker.facing);
    }

    #[test]
    fn a_key_held_against_a_wall_end_beside_the_body_takes_it_past() {
        for facing in [0., 0.35, FRAC_PI_4] {
            for side in [-1., 1.] {
                slides_past_a_wall_end(facing, side);
            }
        }
    }

    /// The wall ends on this `side` of the body, between its middle and its head.
    fn slides_past_a_wall_end(facing: f32, side: f32) {
        let ahead = direction_of(facing);
        let aside = ahead.perp() * side;
        let end = ahead * 0.45 + aside * 0.5;
        let solid = ground_with(&[(
            [end.x - 0.05, 0., end.y - 0.05],
            [end.x + 0.05, 3., end.y + 0.05],
        )]);
        let rules = WalkRules::in_metres();
        let mut middle = Vec3::ZERO;
        let mut lying = room_to_lie(middle, facing, &solid, &rules).unwrap();
        for picture in 0..240 {
            let before = middle.xz().dot(ahead);
            let way = (ahead + aside) * 0.008;
            let (landed, moved) = lying.crawl(middle, way, &solid, &rules);
            (middle, lying) = (landed.feet, moved);
            assert!(
                middle.xz().dot(ahead) > before,
                "facing {facing}, side {side}: stuck at {middle} in picture {picture}"
            );
            for post in lying.posts(middle) {
                assert!(solid.is_clear(post, rules.lying_post()), "{post}");
            }
        }
        assert!(middle.xz().dot(ahead) > 1.6, "{facing} {side}: {middle}");
    }

    #[test]
    fn a_key_held_against_a_wall_end_leaves_the_body_free_to_turn_away() {
        for rate in [60, 144] {
            for side in [-1., 1.] {
                turns_away_from_a_wall_end(side, rate);
            }
        }
    }

    /// The wall ends on this `side` of the body, half way between its middle and the next post.
    fn turns_away_from_a_wall_end(side: f32, rate: u16) {
        let solid = ground_with(&[(
            [side * 0.55 - 0.05, 0., -0.08],
            [side * 0.55 + 0.05, 3., -0.07],
        )]);
        let (rules, picture) = (WalkRules::in_metres(), 1. / f32::from(rate));
        let case = format!("side {side}, {rate} pictures a second");
        let mut walker = Walker::default();
        walker.follow_keys(LIE, 0., &solid, &rules);
        for _ in 0..2 * rate {
            walker.go(&solid, Vec2::X * side * 0.48 * picture, &rules, picture);
        }
        let aside = walker.feet.x * side;
        assert!((0.2..0.215).contains(&aside), "{case}: {}", walker.feet);

        // Towards the wall there is no room, and trying it takes nothing away.
        for (yaw, turned) in [(-0.3 * side, 0.), (0.3 * side, 0.3 * side)] {
            for _ in 0..rate {
                walker.follow_the_eyes(yaw, &solid, &rules, picture);
                for post in lying(&walker).posts(walker.feet) {
                    assert!(solid.is_clear(post, rules.lying_post()), "{case}: {post}");
                }
            }
            let facing = walker.facing;
            assert!((facing - turned).abs() < 0.05, "{case}, {yaw}: {facing}");
        }
    }

    #[test]
    fn the_posts_of_a_body_stand_half_a_radius_apart_or_less() {
        let rules = WalkRules::in_metres();
        let apart = rules.lying_ahead_m.max(rules.lying_back_m) / POSTS as f32;
        assert!(apart <= 0.5 * rules.lying_post().radius_m + 1e-6, "{apart}");
    }

    #[test]
    fn a_key_held_for_seconds_against_a_plain_wall_beside_the_body_takes_it_along() {
        let solid = ground_with(&[([0.31, 0., -9.], [3., 3., 9.])]);
        let rules = WalkRules::in_metres();
        let mut middle = Vec3::ZERO;
        let mut lying = room_to_lie(middle, 0., &solid, &rules).unwrap();
        for _ in 0..300 {
            let way = Vec2::new(0.008, -0.008);
            let (landed, moved) = lying.crawl(middle, way, &solid, &rules);
            (middle, lying) = (landed.feet, moved);
        }
        assert!((middle.z + 2.4).abs() < 0.05, "{middle}");
        assert!((0. ..0.013).contains(&middle.x), "{middle}");
    }

    #[test]
    fn a_lying_body_reaches_as_far_as_its_hands() {
        let solid = ground_with(&[]);
        let rules = WalkRules::in_metres();
        let mut walker = Walker::default();
        assert!((walker.reach(&rules) - 0.3).abs() < 1e-5);
        go(&mut walker, &solid, LIE, 0., 60, 0.1);
        lying(&walker);
        assert!((walker.reach(&rules) - 1.2).abs() < 1e-5);
    }

    /// A wall 24 m long, 3 m to the north.
    fn long_wall() -> SolidMesh {
        ground_with(&[([-19., 0., -4.], [5., 3., -3.])])
    }

    #[test]
    fn a_wall_met_aslant_leads_the_crawl_along_it() {
        let solid = long_wall();
        for rate in [20, 60, 144] {
            for yaw in [0.35, FRAC_PI_4, 1.1, 1.4] {
                let mut walker = Walker::default();
                go(&mut walker, &solid, CRAWL, yaw, rate, 12.);
                let case = format!("{rate} pictures a second, {yaw}: {}", walker.feet);
                // The longer the way to the wall, the less of it is left.
                let straight = 0.7 * 12. * yaw.sin();
                assert!(-walker.feet.x > straight * 0.6, "{case}");
                if walker.feet.z < -2.65 {
                    let off = (walker.facing - FRAC_PI_2).abs();
                    assert!(off < 0.1, "{case}, facing {}", walker.facing);
                }
            }
        }
    }

    #[test]
    fn whoever_lies_at_a_wall_gets_away_with_some_key_within_a_second() {
        let solid = long_wall();
        let rules = WalkRules::in_metres();
        for rate in [20_u16, 60, 144] {
            // From along the wall to nearly straight into it, flat ways above all.
            for yaw in [1.56, 1.5, 1.4, 1.1, FRAC_PI_4, 0.2, 0.02] {
                let mut walker = Walker {
                    feet: Vec3::new(0., 0., -2.65),
                    facing: FRAC_PI_2,
                    ..default()
                };
                go(&mut walker, &solid, CRAWL, yaw, rate, 3.);
                let held_at = walker.feet;
                // W, S, D and A, one after the other: each for a second from the same place.
                let gets_away = [0., PI, -FRAC_PI_2, FRAC_PI_2].into_iter().any(|key| {
                    let (mut feet, mut body) = (held_at, lying(&walker));
                    for _ in 0..rate {
                        let way = direction_of(yaw + key) * 0.7 / f32::from(rate);
                        let (landed, moved) = body.crawl(feet, way, &solid, &rules);
                        (feet, body) = (landed.feet, moved);
                    }
                    feet.distance(held_at) > 0.3
                });
                assert!(gets_away, "{rate} pictures a second, {yaw}: {held_at}");
            }
        }
    }

    /// An upright wall from `a` to `b`, 3 m high and in pieces of 1.5 m or less.
    fn upright(a: Vec2, b: Vec2) -> Vec<[Vec3; 3]> {
        let pieces = (a.distance(b) / 1.5).ceil() as u8;
        let at = |piece: u8, y| {
            a.lerp(b, f32::from(piece) / f32::from(pieces))
                .extend(y)
                .xzy()
        };
        (0..pieces)
            .flat_map(|piece| {
                let (low, far) = (at(piece, 0.), at(piece + 1, 3.));
                [[low, at(piece + 1, 0.), far], [low, far, at(piece, 3.)]]
            })
            .collect()
    }

    #[test]
    fn whoever_crawls_straight_at_a_wall_or_into_a_corner_does_not_sway() {
        // The wall and the corner stand 3 m ahead, turned by an angle that no box runs along.
        for turned in [0., 0.4, 1.9] {
            for corner in [false, true] {
                let ahead = direction_of(turned);
                let (tip, side) = (ahead * 3., ahead.perp());
                let back = if corner { ahead * -4. } else { Vec2::ZERO };
                let mut faces = block([-20., -1., -20.], [20., 0., 20.]);
                let walls = [side, -side].map(|side| [tip, tip + side * 4. + back]);
                faces.extend(walls.into_iter().flat_map(|[a, b]| upright(a, b)));
                let solid = SolidMesh::new(&faces).unwrap();
                for rate in [20_u16, 60, 144] {
                    for off in [0., 0.02, -0.05, 0.1] {
                        let mut walker = Walker {
                            facing: turned,
                            ..default()
                        };
                        let yaw = turned + off;
                        let crawl = |walker: &mut Walker, seconds| {
                            let is_free = |lying: &Lying, at| assert_free_of(&walls, lying, at);
                            go_with(walker, &solid, CRAWL, yaw, rate, seconds, is_free);
                        };
                        crawl(&mut walker, 5.);
                        let (mut left_m, mut right_m) = (0_f32, 0_f32);
                        for _ in 0..2 * rate {
                            let before = walker.feet;
                            crawl(&mut walker, 1. / f32::from(rate));
                            let aside = (walker.feet - before).xz().dot(side);
                            left_m += (-aside).max(0.);
                            right_m += aside.max(0.);
                        }
                        let case = format!(
                            "turned {turned}, corner {corner}, {rate} pictures, {off} off: \
                             {left_m} m left, {right_m} m right"
                        );
                        assert!(left_m.min(right_m) < 0.002, "{case}");
                        // No farther than the keys lead along the wall, and not at all in a corner.
                        let along = if corner { 0. } else { 1.4 * off.abs().sin() };
                        assert!(left_m.max(right_m) < along + 0.03, "{case}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_turn_beside_a_wall_leaves_no_post_in_touch_with_it() {
        let solid = long_wall();
        let rules = WalkRules::in_metres();
        for thousandths in 0..40_u8 {
            // Beside the wall, from almost in touch to 4 cm away.
            let off = 0.0005 + f32::from(thousandths) * 0.001;
            let feet = Vec3::new(0., 0., -2.7 + off);
            let Some(body) = room_to_lie(feet, FRAC_PI_2, &solid, &rules) else {
                panic!("no room along the wall, {off} m from it");
            };
            let mut walker = Walker {
                feet,
                facing: FRAC_PI_2,
                posture: Posture::Lying(body),
                ..default()
            };
            for yaw in [0., PI, FRAC_PI_4] {
                for _ in 0..30 {
                    walker.follow_the_eyes(yaw, &solid, &rules, 1. / 60.);
                    assert_free(&lying(&walker), walker.feet, &solid, "after a turn");
                }
            }
        }
    }

    #[test]
    fn a_lane_1_cm_wider_than_the_body_lets_it_through() {
        for rate in [20, 60, 144] {
            let solid = ground_with(&[
                ([-2., 0., -5.], [-0.305, 3., -2.]),
                ([0.305, 0., -5.], [2., 3., -2.]),
            ]);
            let mut walker = Walker::default();
            go(&mut walker, &solid, CRAWL, 0., rate, 9.);
            assert!(walker.feet.z < -6., "{rate}: {}", walker.feet);
        }
    }

    /// A lane 0.8 m wide from z = 0 to z = -8.
    fn lane() -> SolidMesh {
        ground_with(&[
            ([-2., 0., -8.], [-0.4, 3., 0.]),
            ([0.4, 0., -8.], [2., 3., 0.]),
        ])
    }

    #[test]
    fn in_a_narrow_lane_the_body_waits_for_room_to_follow_the_eyes() {
        let (solid, rules) = (lane(), WalkRules::in_metres());
        let mut walker = Walker {
            feet: Vec3::new(0., 0., -3.),
            ..default()
        };
        for _ in 0..120 {
            walker.follow_keys(LIE, PI, &solid, &rules);
            walker.follow_the_eyes(PI, &solid, &rules, 1. / 60.);
            for post in lying(&walker).posts(walker.feet) {
                assert!(solid.is_clear(post, rules.lying_post()), "{post}");
            }
        }
        assert!(walker.facing.abs() < 0.2, "{}", walker.facing);
        go(&mut walker, &solid, CRAWL, PI, 60, 2.);
        assert!(walker.feet.z > -1.7, "heels first: {}", walker.feet);
        assert!(walker.facing.abs() < 0.2, "{}", walker.facing);
        go(&mut walker, &solid, CRAWL, PI, 60, 8.);
        let still_to_turn = turn_between(walker.facing, PI);
        assert!(still_to_turn.abs() < 0.1, "{}", walker.facing);
    }

    #[test]
    fn a_crawl_goes_under_0_8_m_and_not_under_0_7() {
        let under = |height| {
            let solid = ground_with(&[([-5., height, -6.], [5., 3., -2.])]);
            let mut walker = Walker::default();
            go(&mut walker, &solid, CRAWL, 0., 60, 11.);
            walker.feet.z
        };
        assert!((under(0.8) + 7.7).abs() < 0.05, "{}", under(0.8));
        assert!((-1.05..-0.9).contains(&under(0.7)), "{}", under(0.7));
    }

    #[test]
    fn whoever_lets_go_gets_up_as_far_as_the_roof_allows() {
        for (height, stays_down) in [(0.8, true), (1.5, false)] {
            // After leaving the roof, six seconds of walking carries us past z = -20.
            let solid = ground_with(&[
                ([-5., height, -6.], [5., 3., -2.]),
                ([-20., -1., -50.], [20., 0., -20.]),
            ]);
            let mut walker = Walker::default();
            go(&mut walker, &solid, CRAWL, 0., 60, 5.);
            go(&mut walker, &solid, LET_GO, 0., 60, 0.1);
            if stays_down {
                lying(&walker);
            } else {
                assert_eq!(walker.posture, Posture::Crouched);
            }
            let on = Steering {
                forward: 1.,
                ..LET_GO
            };
            go(&mut walker, &solid, on, 0., 60, 6.);
            assert_eq!(walker.posture, Posture::Standing, "{}", walker.feet);
        }
    }

    #[test]
    fn where_the_length_has_no_room_the_body_only_crouches_and_lies_down_later() {
        let wall = |z: f32| ([-5., 0., z - 0.5], [5., 3., z + 0.5]);
        let niche = ground_with(&[wall(-1.5), wall(1.5)]);
        let mut walker = Walker::default();
        go(&mut walker, &niche, LIE, 0., 60, 0.1);
        assert_eq!(walker.posture, Posture::Crouched);
        go(&mut walker, &ground_with(&[]), LIE, 0., 60, 0.1);
        lying(&walker);
    }

    #[test]
    fn a_crawl_goes_up_and_down_stairs_and_lies_along_them() {
        const STEPS: u8 = 10;
        let steps: Vec<_> = (0..STEPS)
            .map(|step| {
                let step = f32::from(step);
                ([-5., 0., -19.], [5., (step + 1.) * 0.17, -2. - step * 0.3])
            })
            .collect();
        let solid = ground_with(&steps);
        let rules = WalkRules::in_metres();
        let mut walker = Walker::default();
        go(&mut walker, &solid, CRAWL, 0., 60, 5.);
        let slope = walker.wanted_slope(&rules);
        assert!((slope.pitch - 0.516).abs() < 0.12, "{slope:?}");
        go(&mut walker, &solid, CRAWL, 0., 60, 6.);
        assert!((walker.feet.y - 1.7).abs() < 0.01, "{}", walker.feet);
        assert!(walker.wanted_slope(&rules).pitch.abs() < 0.01);
        go(&mut walker, &solid, CRAWL, PI, 60, 7.);
        assert!(walker.wanted_slope(&rules).pitch < -0.3, "{}", walker.feet);
        go(&mut walker, &solid, CRAWL, PI, 60, 7.);
        assert!(walker.feet.y.abs() < 0.01, "{}", walker.feet);
    }

    #[test]
    fn the_head_does_not_go_out_over_a_deep_edge() {
        let solid = SolidMesh::new(&block([-20., -5., -2.], [20., 0., 20.])).unwrap();
        let mut walker = Walker::default();
        go(&mut walker, &solid, CRAWL, 0., 60, 5.);
        assert!((-1.2..-0.9).contains(&walker.feet.z), "{}", walker.feet);
    }

    #[test]
    fn nobody_rolls_from_lying() {
        let mut walker = Walker::default();
        let rolls = Steering {
            rolls: Some(RollDirection::Forward),
            ..LIE
        };
        go(&mut walker, &ground_with(&[]), rolls, 0., 60, 0.5);
        lying(&walker);
        assert_eq!(walker.feet, Vec3::ZERO);
    }

    #[test]
    fn a_run_goes_over_into_the_crawl_and_a_roll_ends_first() {
        let solid = ground_with(&[]);
        let mut walker = Walker::default();
        let run = Steering {
            crawls: false,
            ..CRAWL
        };
        go(&mut walker, &solid, run, 0., 60, 1.);
        go(&mut walker, &solid, CRAWL, 0., 60, 1.);
        lying(&walker);
        assert!((walker.velocity_m_s.length() - 0.7).abs() < 1e-4);

        let mut walker = Walker::default();
        let roll = Steering {
            rolls: Some(RollDirection::Forward),
            ..LET_GO
        };
        go(&mut walker, &solid, roll, 0., 60, 1. / 60.);
        go(&mut walker, &solid, LIE, 0., 60, 0.1);
        assert!(matches!(walker.posture, Posture::Rolling(_)));
        go(&mut walker, &solid, LIE, 0., 60, 1.);
        lying(&walker);
    }

    #[test]
    fn a_hollow_is_bridged_a_ridge_carries_and_a_slope_has_its_limit() {
        let rules = WalkRules::in_metres();
        let slope = |head_y, middle_y| {
            let lying = Lying {
                ahead: [Vec3::new(0., head_y, -0.9); POSTS],
                behind: [Vec3::new(0., 0., 0.66); POSTS],
            };
            lying.slope(Vec3::Y * middle_y, &rules)
        };
        let level = |lift| Slope { pitch: 0., lift };
        assert_eq!(slope(0., -0.2), level(0.2));
        assert_eq!(slope(0., 0.2), level(0.));
        assert_eq!(slope(5., 0.).pitch, FRAC_PI_4);
        let half_way = Slope::default().nearer_to(level(1.), SETTLES_S);
        assert!((half_way.lift - 0.632).abs() < 0.001, "{half_way:?}");
    }
}
