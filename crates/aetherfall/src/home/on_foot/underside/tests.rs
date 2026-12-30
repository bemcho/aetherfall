//! A passenger goes down and comes back, on the boxes alone and with the walk's own body sweep. The
//! still stone is only the two floors: what the city's cells add is for a run in the game.

use gt_collision::{BodySize, SolidMesh, StepLimits};

use super::*;

const PICTURE_S: f32 = 1. / 60.;
/// 1.2 real metres a second.
const PACE: f32 = 3.6;
const ROOT: Vec3 = Vec3::new(0., 1600., 0.);
const TOP: f32 = -0.25;
const BOTTOM: f32 = -69.8;
/// From the car's middle along the way, in the city.
const MIDDLE: Vec2 = Vec2::new(-59.46, 304.68);
const ALONG: Vec2 = Vec2::new(-0.322_68, 0.946_51);

const LIMITS: StepLimits = StepLimits {
    up_m: 1.05,
    down_m: 1.2,
    steepest_rad: 0.8,
};
const CRAWLING: BodySize = BodySize {
    radius_m: 0.9,
    height_m: 2.16,
};
const CROUCHED: BodySize = BodySize {
    radius_m: 0.9,
    height_m: 4.2,
};

struct Trip {
    underside: Underside,
    boxes: Vec<MovingBox>,
    body: BodySize,
    feet: Vec3,
}

fn place(along: f32, height: f32) -> Vec3 {
    let at = MIDDLE + ALONG * along;
    ROOT + Vec3::new(at.x, height, at.y)
}

fn floor(from: f32, to: f32, height: f32) -> [[Vec3; 3]; 2] {
    let aside = Vec3::new(ALONG.y, 0., -ALONG.x) * 6.;
    let (start, end) = (place(from, height), place(to, height));
    let [a, b, c, d] = [start - aside, start + aside, end + aside, end - aside];
    [[a, c, b], [a, d, c]]
}

fn faces(solid: &MovingBox) -> [[Vec3; 3]; 12] {
    let corner = |x: f32, y: f32, z: f32| {
        solid
            .placed
            .transform_point(solid.half * Vec3::new(x, y, z))
    };
    let [a, b, c, d] = [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)].map(|(x, z)| corner(x, -1., z));
    let [e, f, g, h] = [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)].map(|(x, z)| corner(x, 1., z));
    [
        [a, b, c],
        [a, c, d],
        [e, g, f],
        [e, h, g],
        [a, f, b],
        [a, e, f],
        [b, g, c],
        [b, f, g],
        [c, h, d],
        [c, g, h],
        [d, e, a],
        [d, h, e],
    ]
}

impl Trip {
    fn from_the_street(body: BodySize) -> Self {
        let mut underside = Underside::default();
        let boxes = underside.step(None, 0., ROOT);
        Self {
            underside,
            boxes,
            body,
            feet: place(-12., TOP),
        }
    }

    fn stone(&self) -> SolidMesh {
        let still = floor(-40., -3.719, TOP)
            .into_iter()
            .chain(floor(3.719, 80., BOTTOM));
        let moving = self.boxes.iter().flat_map(faces);
        SolidMesh::new(&still.chain(moving).collect::<Vec<_>>()).expect("the boxes are a mesh")
    }

    fn along(&self) -> f32 {
        (self.feet.xz() - MIDDLE).dot(ALONG)
    }

    fn height(&self) -> f32 {
        self.feet.y - ROOT.y
    }

    fn is_in_the_car(&self) -> bool {
        self.along().abs() < 3.7
    }

    /// One picture: the parts move, the car takes its passenger along, the passenger goes on.
    fn step(&mut self, pace: f32) {
        let room = Room::of_a_body([self.feet - ROOT], self.body.radius_m);
        self.boxes = self.underside.step(room, PICTURE_S, ROOT);
        if self.is_in_the_car() {
            let car = self.boxes.iter().find(|solid| solid.carries).unwrap();
            self.feet += car.velocity * PICTURE_S;
        }
        let way = ALONG * pace * PICTURE_S;
        self.feet = self.stone().step(self.feet, way, self.body, LIMITS).feet;
    }

    /// Goes on at `pace` for so long. Returns the longest way of one picture.
    fn go(&mut self, pace: f32, seconds: f32) -> f32 {
        let mut longest: f32 = 0.;
        for _ in 0..(seconds / PICTURE_S) as usize {
            let before = self.feet;
            self.step(pace);
            longest = longest.max(self.feet.distance(before));
        }
        longest
    }

    fn go_to(&mut self, along: f32) {
        let pace = PACE * (along - self.along()).signum();
        for _ in 0..60 * 40 {
            if (self.along() - along).abs() < 0.1 {
                return;
            }
            self.step(pace);
        }
        panic!("stopped at {} on the way to {along}", self.along());
    }
}

#[test]
fn a_passenger_rides_down_walks_to_the_terrace_and_comes_back() {
    let mut trip = Trip::from_the_street(CRAWLING);
    trip.go_to(0.);
    assert!((trip.height() - TOP).abs() < 0.05, "{}", trip.height());
    let longest = trip.go(0., 14.);
    // Half as fast again as the ride's mean speed is the most of a soft start and stop.
    let fastest = 1.5 * (TOP - BOTTOM) / lift::RIDE_S * PICTURE_S;
    assert!(longest < fastest + 0.02, "{longest} in one picture");
    assert!((trip.height() - BOTTOM).abs() < 0.05, "{}", trip.height());
    trip.go_to(65.);
    trip.go(0., 5.);
    trip.go_to(0.);
    trip.go(0., 14.);
    assert!((trip.height() - TOP).abs() < 0.05, "{}", trip.height());
    trip.go_to(-20.);
}

#[test]
fn the_car_carries_its_passenger_all_the_way() {
    let mut trip = Trip::from_the_street(CRAWLING);
    trip.go_to(0.);
    for _ in 0..60 * 14 {
        trip.step(0.);
        let car = trip.boxes.iter().find(|solid| solid.carries).unwrap();
        let top = car.placed.translation.y + car.half.y;
        assert!((trip.feet.y - top).abs() < 0.05, "{} {top}", trip.feet.y);
    }
}

#[test]
fn nobody_leaves_a_moving_car() {
    let mut trip = Trip::from_the_street(CRAWLING);
    trip.go_to(0.);
    trip.go(0., 4.);
    for pace in [PACE, -PACE] {
        trip.go(pace, 2.);
        assert!(trip.is_in_the_car(), "{}", trip.along());
        assert!(trip.height() < TOP - 1. && trip.height() > BOTTOM + 1.);
    }
}

#[test]
fn shut_doors_stop_a_body_on_both_sides_of_an_empty_shaft() {
    let mut trip = Trip::from_the_street(CRAWLING);
    trip.go_to(0.);
    trip.go(0., 14.);
    trip.go_to(12.);
    // The car is here, so the street's leaves are shut.
    trip.feet = place(-6., TOP);
    trip.go(PACE, 2.);
    assert!(trip.along() < -4., "{}", trip.along());
}

/// Fails once the city has higher doors and a higher car: then this module's heights are old.
#[test]
fn only_a_crawling_body_fits_into_the_car_as_it_is_modelled() {
    let trip = Trip::from_the_street(CRAWLING);
    let in_the_car = place(0., TOP + 0.01);
    assert!(trip.stone().is_clear(in_the_car, CRAWLING));
    assert!(!trip.stone().is_clear(in_the_car, CROUCHED));
}

#[test]
fn a_box_says_how_fast_it_goes() {
    let mut underside = Underside::default();
    let in_the_car = Room::of_a_body([place(0., TOP) - ROOT], 0.9);
    for _ in 0..60 * 20 {
        let before = underside.pose();
        let boxes = underside.step(in_the_car, PICTURE_S, ROOT);
        let was = super::boxes(&before, &before, PICTURE_S, ROOT);
        for (now, was) in boxes.iter().zip(&was) {
            let gone = now.placed.translation - was.placed.translation;
            // Single precision at 1,600 up is 0.0001.
            assert!((now.velocity * PICTURE_S - gone).length() < 1e-3);
        }
    }
    assert_eq!(underside.pose().car_down, 1.);
}
