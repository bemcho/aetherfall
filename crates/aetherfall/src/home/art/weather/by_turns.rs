//! With the camera at rest, the cloud sea renews its march by turns.
//!
//! The composite mixes exactly one ray of each of the four places in a tile of 2 x 2 into every pixel. So
//! where one place of every tile is renewed in each picture, every pixel shows an even mix of the last four
//! pictures, without a pattern. The marched picture is therefore laid out as four blocks, one for each
//! place: a picture renews whole blocks, and the card works on neighbours.
//!
//! What a picture renews follows from how far things have moved on since the last one ([`Round`]): all in a
//! moving camera, in a flash and while the storm changes, a half or a quarter otherwise. So a kept ray is
//! never far behind.

use bevy::{prelude::*, render::render_resource::TextureId};

/// The places of a tile in the order of their turns. Each two that follow from an even one lie across.
const PLACES: [UVec2; 4] = [
    UVec2::new(0, 0),
    UVec2::new(1, 1),
    UVec2::new(1, 0),
    UVec2::new(0, 1),
];

/// So old may a kept ray be on the clouds' clock, in seconds: the last of four quarters at 15 pictures a
/// second, which the films were calculated for.
const OLDEST_S: f32 = 0.201;
/// So far may the wind have carried the clouds meanwhile: the fair wind's way in that time.
const FARTHEST_M: f32 = 0.76;
/// So much may the clouds' own light or the upper cloud have changed meanwhile, as a share of the whole: about
/// two of 255 levels. The haze before far clouds is not asked: at dawn it may be a picture behind.
const MOST_CHANGE: f32 = 0.02;

/// A block's size for `low_res` marched texels, the greater half where a side is odd.
pub(super) fn block_size(low_res: UVec2) -> UVec2 {
    low_res.map(|side| side.div_ceil(2))
}

/// What the clouds of one picture depend on, besides the camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct SeaMoment {
    pub(super) clock_s: f32,
    /// How far the wind has carried the clouds.
    pub(super) drift_m: Vec2,
    pub(super) is_flashing: bool,
    /// Every colour of the light on the clouds.
    pub(super) light: [Vec3; 4],
    pub(super) to_sun: Vec3,
    /// How far the storm has gone, from 0 to 1.
    pub(super) storm: f32,
    /// How closed the upper cloud is, from 0 to 1.
    pub(super) closed: f32,
}

impl SeaMoment {
    /// How far things have moved on since `then`, as a share of what a kept ray may be behind: over 1 it
    /// must be renewed.
    fn moved_on_since(&self, then: &Self) -> f32 {
        // A flash is gone or there at once, and a changing storm moves the edges of the clouds.
        if self.is_flashing || then.is_flashing || self.storm != then.storm {
            return f32::INFINITY;
        }
        ((self.clock_s - then.clock_s).abs() / OLDEST_S)
            .max(self.drift_m.distance(then.drift_m) / FARTHEST_M)
            .max(self.change_since(then) / MOST_CHANGE)
    }

    /// The greatest change of the light or the upper cloud since `then`, as a share of the whole.
    fn change_since(&self, then: &Self) -> f32 {
        let brightest = self
            .light
            .iter()
            .chain(&then.light)
            .map(|light| light.max_element())
            .fold(f32::MIN_POSITIVE, f32::max);
        let light = self
            .light
            .iter()
            .zip(&then.light)
            .map(|(now, then)| (now - then).abs().max_element() / brightest)
            .fold(0.0, f32::max);
        light
            .max((self.closed - then.closed).abs())
            .max(self.to_sun.distance(then.to_sun))
    }
}

/// One picture of the clouds: where from, into what, and when.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Picture {
    /// The game's count of pictures: the clouds may be missing from some.
    pub(super) number: u32,
    pub(super) kept_in: TextureId,
    /// The whole picture's size. Several render scales march the same number of rays through other pixels.
    pub(super) full: UVec2,
    pub(super) world_from_view: Mat4,
    pub(super) clip_from_view: Mat4,
    pub(super) moment: SeaMoment,
}

impl Picture {
    /// Whether rays kept from `last`, the picture just before, go the same ways through the same pixels.
    fn follows(&self, last: &Self) -> bool {
        self.number == last.number.wrapping_add(1)
            && self.kept_in == last.kept_in
            && self.full == last.full
            && self.world_from_view == last.world_from_view
            && self.clip_from_view == last.clip_from_view
    }
}

/// What a picture renews.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Renewed {
    All,
    Places(&'static [UVec2]),
}

/// The pictures of a view, one after the other.
#[derive(Default)]
pub(super) struct Round {
    kept: Option<Kept>,
}

/// What stands in the targets.
struct Kept {
    last: Picture,
    /// When the rays of each place were marched, in the order of [`PLACES`].
    marched: [SeaMoment; PLACES.len()],
    /// Whose turn it is.
    next: usize,
}

impl Round {
    /// What `picture` renews. Ask only for a picture that is then drawn.
    pub(super) fn turn(&mut self, picture: Picture) -> Renewed {
        let places = self
            .kept
            .as_mut()
            .and_then(|kept| kept.renew_some_for(picture));
        if let Some(places) = places {
            return Renewed::Places(places);
        }
        self.kept = Some(Kept {
            last: picture,
            marched: [picture.moment; PLACES.len()],
            next: 0,
        });
        Renewed::All
    }
}

impl Kept {
    /// The one or two places that `picture` renews, or none where it needs all of them.
    fn renew_some_for(&mut self, picture: Picture) -> Option<&'static [UVec2]> {
        if !picture.follows(&self.last) {
            return None;
        }
        // At an even pace the oldest ray is three pictures old by quarters, and one by halves.
        let step = picture.moment.moved_on_since(&self.last.moment);
        let count = if step * 3.0 <= 1.0 { 1 } else { 2 };
        // Two lie across, the oldest among them.
        let first = self.next / count * count;
        let turn = first..first + count;
        self.marched[turn.clone()].fill(picture.moment);
        self.next = turn.end % PLACES.len();
        self.last = picture;
        // The pace may just have changed: what counts is how old each kept ray is.
        let is_fresh = |marched: &SeaMoment| picture.moment.moved_on_since(marched) <= 1.0;
        self.marched.iter().all(is_fresh).then_some(&PLACES[turn])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moment(clock_s: f32) -> SeaMoment {
        SeaMoment {
            clock_s,
            drift_m: Vec2::ZERO,
            is_flashing: false,
            light: [Vec3::splat(4.0), Vec3::ONE, Vec3::ONE, Vec3::ONE],
            to_sun: Vec3::Y,
            storm: 0.0,
            closed: 0.0,
        }
    }

    /// What a test does to the next picture, or to its moment.
    type Change<T> = fn(&mut T);

    /// A camera at rest, and the pictures it has shown.
    struct Watch {
        round: Round,
        picture: Picture,
    }

    impl Watch {
        /// One that has just shown its first picture, whole.
        fn new() -> Self {
            let picture = Picture {
                number: 7,
                kept_in: TextureId::new(),
                full: UVec2::new(2560, 1440),
                world_from_view: Mat4::IDENTITY,
                clip_from_view: Mat4::IDENTITY,
                moment: moment(100.0),
            };
            let mut round = Round::default();
            assert_eq!(round.turn(picture), Renewed::All, "the first picture");
            Self { round, picture }
        }

        /// The places that the next picture renews once `change` is made to it.
        fn next(&mut self, change: impl FnOnce(&mut Picture)) -> Vec<UVec2> {
            self.picture.number += 1;
            change(&mut self.picture);
            match self.round.turn(self.picture) {
                Renewed::All => PLACES.to_vec(),
                Renewed::Places(places) => places.to_vec(),
            }
        }

        fn after(&mut self, seconds: f32) -> Vec<UVec2> {
            self.next(|picture| picture.moment.clock_s += seconds)
        }
    }

    #[test]
    fn a_resting_camera_renews_a_quarter_from_15_pictures_a_second_up() {
        for pictures_a_second in [15.0, 25.0, 60.0] {
            let mut watch = Watch::new();
            for _ in 0..12 {
                let renewed = watch.after(1.0 / pictures_a_second).len();
                assert_eq!(renewed, 1, "{pictures_a_second} a second");
            }
        }
    }

    #[test]
    fn slower_pictures_renew_a_half_or_all() {
        let mut watch = Watch::new();
        for _ in 0..6 {
            assert_eq!(watch.after(0.1).len(), 2);
        }
        assert_eq!(watch.after(0.5).len(), 4);
    }

    #[test]
    fn no_kept_ray_falls_behind_when_the_pace_changes() {
        let mut watch = Watch::new();
        for seconds in [0.066, 0.066, 0.066] {
            assert_eq!(watch.after(seconds).len(), 1);
        }
        // By halves the oldest ray would now be a third of a second old.
        assert_eq!(watch.after(0.2).len(), 4);
    }

    #[test]
    fn whatever_the_rays_no_longer_fit_renews_all() {
        let changes: [(&str, Change<Picture>); 6] = [
            ("the camera", |picture| {
                picture.world_from_view = Mat4::from_translation(Vec3::X * 0.001);
            }),
            ("its lens", |picture| picture.clip_from_view = Mat4::ZERO),
            ("the render scale", |picture| picture.full *= 2),
            ("the window by a pixel", |picture| picture.full.x += 1),
            ("other targets", |picture| {
                picture.kept_in = TextureId::new()
            }),
            ("pictures without clouds", |picture| picture.number += 1),
        ];
        for (what, change) in changes {
            let mut watch = Watch::new();
            assert_eq!(watch.next(|_| {}).len(), 1, "before");
            assert_eq!(watch.next(change).len(), 4, "{what}");
            assert_eq!(watch.next(|_| {}).len(), 1, "after {what}");
        }
    }

    #[test]
    fn a_flash_and_the_picture_after_it_renew_all() {
        let mut watch = Watch::new();
        for is_flashing in [true, true, false] {
            let renewed = watch.next(|picture| picture.moment.is_flashing = is_flashing);
            assert_eq!(renewed.len(), 4);
        }
        assert_eq!(watch.next(|_| {}).len(), 1);
    }

    #[test]
    fn a_changing_storm_renews_all_and_a_standing_one_takes_turns() {
        let mut watch = Watch::new();
        for step in [0.0001, 0.25, -0.1] {
            let renewed = watch.next(|picture| picture.moment.storm += step);
            assert_eq!(renewed.len(), 4, "a step of {step}");
        }
        assert_eq!(watch.next(|_| {}).len(), 1, "a storm that stands");
    }

    #[test]
    fn a_fast_change_renews_more() {
        let changes: [(&str, usize, Change<SeaMoment>); 6] = [
            ("a slow dusk", 1, |moment| moment.light[0] *= 0.995),
            ("a fast dusk", 2, |moment| moment.light[0] *= 0.985),
            ("another hour", 4, |moment| moment.light[0] *= 0.9),
            ("clouds over the city", 2, |moment| moment.closed += 0.01),
            ("a storm's wind", 2, |moment| moment.drift_m.x += 0.36),
            ("another sun", 4, |moment| moment.to_sun = Vec3::X),
        ];
        for (what, places, change) in changes {
            let renewed = Watch::new().next(|picture| change(&mut picture.moment));
            assert_eq!(renewed.len(), places, "{what}");
        }
    }

    #[test]
    fn four_quarters_or_two_halves_renew_every_place_once() {
        for (seconds, pictures) in [(0.04, 4), (0.1, 2)] {
            let mut watch = Watch::new();
            let mut seen: Vec<UVec2> = (0..pictures).flat_map(|_| watch.after(seconds)).collect();
            seen.sort_by_key(UVec2::to_array);
            assert_eq!(seen, [[0, 0], [0, 1], [1, 0], [1, 1]].map(UVec2::from));
        }
    }

    #[test]
    fn the_two_places_of_a_half_lie_across() {
        for pair in PLACES.chunks(2) {
            assert_eq!(pair[0] + pair[1], UVec2::ONE);
        }
    }

    /// The shaders' two addresses, as `marched_texel` and `kept_at` have them.
    #[test]
    fn every_texel_is_found_where_it_was_marched() {
        const BLOCK: &str = "let block = (vec2<u32>(weather.low_res.xy) + 1u) / 2u;";
        const MARCHED: &str = "return (at % block) * 2u + at / block;";
        const KEPT: &str = "return (tap % 2) * ((low_size() + 1) / 2) + tap / 2;";
        let march = include_str!("../../../../../../assets/shaders/home_weather.wesl");
        let upsample = include_str!("../../../../../../assets/shaders/home_weather_upsample.wesl");
        assert!(march.contains(BLOCK) && march.contains(MARCHED) && upsample.contains(KEPT));
        for low_res in [UVec2::new(8, 6), UVec2::new(7, 5), UVec2::new(1, 1)] {
            let block = block_size(low_res);
            for tap in (0..low_res.y).flat_map(|y| (0..low_res.x).map(move |x| UVec2::new(x, y))) {
                let at = (tap % 2) * block + tap / 2;
                assert_eq!((at % block) * 2 + at / block, tap, "{low_res}");
            }
        }
    }
}
