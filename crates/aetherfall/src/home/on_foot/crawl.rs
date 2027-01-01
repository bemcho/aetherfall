//! The walker supplies the current ground, facing and body proportions. The template checks
//! every support of the prone body. Here we ease the displayed pose over steps.

use bevy::prelude::*;
use gt_collision::{BodySize, CrawlRules, CrawlSurface, Prone, StepLimits, Stepped};

use super::{
    stone::Footing,
    walker::{WalkRules, direction_of},
};

pub(super) type Lying = Prone<13>;

/// Keep the same tile, gate and bystander checks as the upright walker.
pub(super) struct Surface<'a, F>(pub(super) &'a F);

impl<F: Footing> CrawlSurface for Surface<'_, F> {
    fn step(&self, feet: Vec3, along: Vec2, body: BodySize, limits: StepLimits) -> Stepped {
        self.0.step(feet, along, body, limits)
    }

    fn is_clear(&self, feet: Vec3, body: BodySize) -> bool {
        self.0.is_clear(feet, body)
    }
}

pub(super) fn room_to_lie(
    middle: Vec3,
    facing: f32,
    solid: &impl Footing,
    rules: &WalkRules,
) -> Option<Lying> {
    let shape = CrawlRules {
        post: rules.lying_post(),
        ahead_m: rules.scale.metres(rules.lying_ahead_m),
        behind_m: rules.scale.metres(rules.lying_back_m),
        limits: rules.limits(),
    };
    Lying::fit(&Surface(solid), middle, direction_of(facing), shape)
}

const SETTLES_S: f32 = 0.12;

/// The displayed pitch and height adjustment on uneven ground.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Slope {
    /// In radians, above 0 with the head higher than the heels.
    pub(super) pitch: f32,
    /// How far the body's middle is held over the ground there, in city units.
    pub(super) lift: f32,
}

impl Slope {
    pub(super) fn of(body: &Lying) -> Self {
        let (pitch, lift) = body.pitch_and_lift();
        Self { pitch, lift }
    }

    pub(super) fn nearer_to(self, wanted: Self, seconds: f32) -> Self {
        let share = 1. - (-seconds / SETTLES_S).exp();
        Self {
            pitch: self.pitch.lerp(wanted.pitch, share),
            lift: self.lift.lerp(wanted.lift, share),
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
        holds_w: false,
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
        assert_eq!(lying.middle(), middle);
        for &post in lying.posts() {
            assert!(solid.is_clear(post, wider), "{case}: {post}");
        }
    }

    /// Check the exact distance to each wall independently of the sweep's clearance test.
    fn assert_free_of(walls: &[[Vec2; 2]], lying: &Lying, middle: Vec3) {
        let radius = f64::from(WalkRules::in_metres().lying_post().radius_m);
        assert_eq!(lying.middle(), middle);
        for &post in lying.posts() {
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
            middle = lying.crawl(&solid, way).feet;
            assert!(
                middle.xz().dot(ahead) > before,
                "facing {facing}, side {side}: stuck at {middle} in picture {picture}"
            );
            assert_eq!(lying.middle(), middle);
            for &post in lying.posts() {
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
                for &post in lying(&walker).posts() {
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
        let lying = room_to_lie(Vec3::ZERO, 0., &ground_with(&[]), &rules).unwrap();
        let [head, heels] = lying.ends();
        assert_eq!(head.z, -rules.lying_ahead_m);
        assert_eq!(heels.z, rules.lying_back_m);
        let mut posts: Vec<_> = lying.posts().iter().map(|p| p.z).collect();
        posts.sort_by(f32::total_cmp);
        for pair in posts.windows(2) {
            assert!(
                pair[1] - pair[0] <= 0.5 * rules.lying_post().radius_m + 1e-6,
                "{pair:?}"
            );
        }
    }

    #[test]
    fn a_key_held_for_seconds_against_a_plain_wall_beside_the_body_takes_it_along() {
        let solid = ground_with(&[([0.31, 0., -9.], [3., 3., 9.])]);
        let rules = WalkRules::in_metres();
        let mut middle = Vec3::ZERO;
        let mut lying = room_to_lie(middle, 0., &solid, &rules).unwrap();
        for _ in 0..300 {
            let way = Vec2::new(0.008, -0.008);
            middle = lying.crawl(&solid, way).feet;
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
                    let mut body = lying(&walker);
                    for _ in 0..rate {
                        let way = direction_of(yaw + key) * 0.7 / f32::from(rate);
                        body.crawl(&solid, way);
                    }
                    body.middle().distance(held_at) > 0.3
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
            for &post in lying(&walker).posts() {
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
        let mut walker = Walker::default();
        go(&mut walker, &solid, CRAWL, 0., 60, 5.);
        let slope = walker.wanted_slope();
        assert!((slope.pitch - 0.516).abs() < 0.12, "{slope:?}");
        go(&mut walker, &solid, CRAWL, 0., 60, 6.);
        assert!((walker.feet.y - 1.7).abs() < 0.01, "{}", walker.feet);
        assert!(walker.wanted_slope().pitch.abs() < 0.01);
        go(&mut walker, &solid, CRAWL, PI, 60, 7.);
        assert!(walker.wanted_slope().pitch < -0.3, "{}", walker.feet);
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
    fn the_displayed_slope_settles_without_snapping_to_the_ground() {
        let target = Slope {
            pitch: 0.5,
            lift: 1.,
        };
        let half_way = Slope::default().nearer_to(target, SETTLES_S);
        assert!((half_way.pitch - 0.316).abs() < 0.001, "{half_way:?}");
        assert!((half_way.lift - 0.632).abs() < 0.001, "{half_way:?}");
    }
}
