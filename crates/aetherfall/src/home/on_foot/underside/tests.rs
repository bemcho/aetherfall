//! The way under the city as a player goes it: the walk's own body, carried by the shared moving boxes
//! over still stone that has only the two floors, as they end in the city. The rest of the city's
//! stone, the pictures and the eye behind real walls are for a run in the game.

use std::time::Duration;

use bevy::{state::app::StatesPlugin, time::TimeUpdateStrategy};
use gt_collision::{RollDirection, SolidMesh};

use super::{
    super::{
        crawl::room_to_lie,
        jump::Jump,
        roll::Roll,
        stone::Footing,
        walker::{ANY_VELOCITY, Posture, Steering},
    },
    *,
};
use crate::home::{layout::builtin_table, text::HomeText};

const PICTURE_S: f32 = 1. / 60.;
/// 1.2 real metres a second.
const PACE: f32 = 3.6;
const ROOT: Vec3 = Vec3::new(0., 1600., 0.);
const TOP: f32 = -0.25;
const BOTTOM: f32 = -69.8;
/// Where the city's own floors end, at both ends of the car.
const SHAFT: f32 = 3.719;
/// From the car's middle along the way, in the city.
const MIDDLE: Vec2 = Vec2::new(-59.46, 304.68);
const ALONG: Vec2 = Vec2::new(-0.322_68, 0.946_51);

fn place(root: Vec3, along: f32, height: f32) -> Vec3 {
    let at = MIDDLE + ALONG * along;
    root + Vec3::new(at.x, height, at.y)
}

fn floors(root: Vec3) -> SolidMesh {
    let floor = |from: f32, to: f32, height: f32| {
        let aside = Vec3::new(ALONG.y, 0., -ALONG.x) * 6.;
        let (start, end) = (place(root, from, height), place(root, to, height));
        let [a, b, c, d] = [start - aside, start + aside, end + aside, end - aside];
        [[a, c, b], [a, d, c]]
    };
    let faces = [floor(-40., -SHAFT, TOP), floor(SHAFT, 80., BOTTOM)];
    SolidMesh::new(&faces.concat()).expect("two floors are a mesh")
}

/// Along the way, toward the terrace.
fn ahead() -> f32 {
    (-ALONG.x).atan2(-ALONG.y)
}

fn lies_down(walk: &mut OnFoot, solid: &impl Footing) {
    walk.walker.facing = ahead();
    let lying = room_to_lie(walk.feet(), ahead(), solid, &walk.rules);
    walk.walker.posture = Posture::Lying(lying.expect("there is room to lie along the way"));
}

struct Trip {
    underside: Underside,
    solids: MovingSolids,
    stone: SolidMesh,
    walk: OnFoot,
    /// Somebody else, who stands still.
    bystander: Option<Vec3>,
}

impl Trip {
    fn from_the_street() -> Self {
        let mut trip = Self {
            underside: Underside::default(),
            solids: MovingSolids::default(),
            stone: floors(ROOT),
            walk: OnFoot::at(place(ROOT, -30., TOP), Vec2::ZERO),
            bystander: None,
        };
        trip.step(0.);
        trip
    }

    fn in_the_car() -> Self {
        let mut trip = Self::from_the_street();
        trip.go_to(0.);
        trip
    }

    fn along(&self) -> f32 {
        (self.walk.feet().xz() - MIDDLE).dot(ALONG)
    }

    fn height(&self) -> f32 {
        self.walk.feet().y - ROOT.y
    }

    fn assert_at(&self, height: f32) {
        assert!((self.height() - height).abs() < 0.05, "{}", self.height());
    }

    fn open_at(&self, landing: Landing) -> f32 {
        self.underside.lift.open_share(landing)
    }

    fn shift(&mut self, seconds: f32) {
        let size = self.walk.rules.body();
        let sight = Sight::of(
            &self.underside.pose(),
            ROOT,
            |room| self.walk.is_in(room),
            |room| self.bystander.is_some_and(|feet| touches(room, feet, size)),
        );
        if let Some(boxes) = self.underside.step(&sight, seconds, ROOT) {
            self.solids.set(OWNER, boxes);
        }
    }

    /// One picture, in the order of the walk's own step.
    fn picture(&mut self, pace: f32, seconds: f32) {
        self.shift(seconds);
        let solid = self.solids.around(self.walk.feet(), &self.stone);
        self.walk.go_along(&solid);
        let rules = self.walk.rules;
        let way = ALONG * pace * seconds;
        self.walk.walker.step(&solid, way, &rules, seconds);
        self.solids.settle();
    }

    /// One picture with the keys let go, through the walk's own keys and pace.
    fn unkeyed(&mut self, seconds: f32) {
        self.shift(seconds);
        let solid = self.solids.around(self.walk.feet(), &self.stone);
        self.walk.go_along(&solid);
        let (rules, keys) = (self.walk.rules, Steering::default());
        let walker = &mut self.walk.walker;
        walker.follow_keys(keys, 0., &solid, &rules);
        let way = walker.pace(keys, 0., ANY_VELOCITY, &rules, seconds);
        walker.step(&solid, way, &rules, seconds);
        self.solids.settle();
    }

    fn rolls(&mut self, direction: RollDirection) {
        self.walk.walker.facing = ahead();
        self.walk.walker.posture = Posture::Rolling(Roll::new(direction, ahead()));
    }

    fn step(&mut self, pace: f32) {
        self.picture(pace, PICTURE_S);
    }

    fn go(&mut self, pace: f32, seconds: f32) {
        for _ in 0..(seconds / PICTURE_S) as usize {
            self.step(pace);
        }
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
fn a_standing_player_rides_down_walks_to_the_terrace_and_comes_back() {
    let mut trip = Trip::from_the_street();
    trip.go_to(0.);
    trip.assert_at(TOP);
    trip.go(0., 14.);
    trip.assert_at(BOTTOM);
    trip.go_to(65.);
    trip.go(0., 5.);
    trip.go_to(0.);
    trip.go(0., 14.);
    trip.assert_at(TOP);
    trip.go_to(-20.);
    trip.assert_at(TOP);
    assert_eq!(trip.walk.walker.posture, Posture::Standing);
}

#[test]
fn whoever_waits_at_the_terrace_side_gets_the_car_sent_back_down() {
    let mut trip = Trip::in_the_car();
    trip.go(0., 14.);
    trip.go_to(30.);
    // Somebody took it up meanwhile.
    trip.underside.lift = Lift::default();
    trip.go_to(12.);
    trip.go(0., 12.);
    assert_eq!(trip.open_at(Landing::Laboratory), 1.);
    trip.go_to(0.);
    trip.go(0., 14.);
    trip.assert_at(TOP);
}

#[test]
fn the_car_carries_every_posture_at_every_rate() {
    for hz in [20_u16, 60, 144] {
        for lies in [false, true] {
            let mut trip = Trip::in_the_car();
            if lies {
                // Whole in the car: a body reaches farther before its middle than behind it.
                trip.walk.walker.feet = place(ROOT, -0.35, TOP);
                let solid = trip.solids.around(trip.walk.feet(), &trip.stone);
                lies_down(&mut trip.walk, &solid);
            }
            let was = std::mem::discriminant(&trip.walk.walker.posture);
            for _ in 0..14 * hz {
                trip.picture(0., 1. / f32::from(hz));
                let floor = TOP - (TOP - BOTTOM) * trip.underside.pose().car_down;
                trip.assert_at(floor);
            }
            trip.assert_at(BOTTOM);
            let is = std::mem::discriminant(&trip.walk.walker.posture);
            assert_eq!(is, was, "{hz} pictures a second, lies: {lies}");
        }
    }
}

/// The underside of the car's one ceiling over its floor, in `parts`.
const CEILING: f32 = 6.337;

impl Trip {
    fn floor(&self) -> f32 {
        TOP - (TOP - BOTTOM) * self.underside.pose().car_down
    }

    fn jumps(&mut self, way: Vec2) {
        let feet = self.walk.feet();
        self.walk.walker.posture =
            Posture::InTheAir(Jump::new(feet, way, Vec2::ZERO, &self.walk.rules));
    }

    /// The highest feet over the car's floor until they are on it again.
    fn assert_a_hop_in_the_car(&mut self, hz: u16, case: &str) {
        let scale = self.walk.rules.scale;
        let body = self.walk.rules.body();
        let (mut high, mut flown_s) = (0_f32, 0.);
        while let Posture::InTheAir(jump) = self.walk.walker.posture {
            self.picture(0., 1. / f32::from(hz));
            flown_s += 1. / f32::from(hz);
            let over = self.height() - self.floor();
            high = high.max(over);
            assert!(over > -0.01, "{case}: {over} under the floor");
            assert!(over + body.height_m < CEILING + 1e-3, "{case}: {over}");
            assert!(flown_s < 1., "{case}: it never lands");
            assert!(
                scale.real(jump.from.y - self.walk.feet().y).abs() < 1.,
                "{case}"
            );
        }
        assert!(high > 0.8, "{case}: only {high}, so jumping is held down");
        assert_eq!(self.walk.walker.posture, Posture::Standing, "{case}");
        self.assert_at(self.floor());
        assert!(self.along().abs() < SHAFT, "{case}: {}", self.along());
    }
}

#[test]
fn a_jump_in_the_car_is_a_hop_under_its_ceiling_wherever_the_car_is() {
    for hz in [20_u16, 60, 144] {
        // Other places of the way for the jumps.
        for waits in [0_u16, 3, 7] {
            let mut trip = Trip::in_the_car();
            for end in [BOTTOM, TOP] {
                let case = format!("{hz} a second after {waits}, to {end}");
                for _ in 0..waits {
                    trip.picture(0., 1. / f32::from(hz));
                }
                let mut under_way = 0;
                // A hop under the ceiling takes 0.4 s, the doors and the ride 10.3 s.
                for _ in 0..40 {
                    if (BOTTOM + 1. ..TOP - 1.).contains(&trip.floor()) {
                        under_way += 1;
                    }
                    trip.jumps(Vec2::ZERO);
                    trip.assert_a_hop_in_the_car(hz, &case);
                }
                assert!(under_way > 8, "{case}: {under_way} jumps on the way");
                trip.assert_at(end);
                // Out and in again is a new ride.
                let out = if end == BOTTOM { 12. } else { -12. };
                trip.go_to(out);
                trip.go_to(0.);
            }
        }
    }
}

#[test]
fn a_running_jump_in_the_moving_car_ends_at_its_walls() {
    for hz in [20_u16, 60, 144] {
        for eighth in 0..8_u8 {
            let mut trip = Trip::in_the_car();
            trip.go(0., 5.);
            let angle = std::f32::consts::FRAC_PI_4 * f32::from(eighth);
            let way = Vec2::from_angle(angle);
            trip.jumps(way * 3.);
            while matches!(trip.walk.walker.posture, Posture::InTheAir(_)) {
                let seconds = 1. / f32::from(hz);
                trip.shift(seconds);
                let solid = trip.solids.around(trip.walk.feet(), &trip.stone);
                trip.walk.go_along(&solid);
                let rules = trip.walk.rules;
                let along = way * rules.scale.metres(3.) * seconds;
                trip.walk.walker.step(&solid, along, &rules, seconds);
                trip.solids.settle();
                let at = trip.walk.feet().xz() - MIDDLE;
                let room = rules.body().radius_m - 0.01;
                assert!(at.dot(ALONG).abs() < 3.567 - room, "{hz}, {angle}: {at}");
                assert!(
                    at.perp_dot(ALONG).abs() < 2.571 - room,
                    "{hz}, {angle}: {at}"
                );
            }
            assert_eq!(trip.walk.walker.posture, Posture::Standing);
            trip.assert_at(trip.floor());
        }
    }
}

#[test]
fn a_real_drop_of_five_metres_beside_the_lift_still_ends_in_a_roll() {
    for hz in [20_u16, 60, 144] {
        for (drop_m, rolls) in [(4.8, false), (5.2, true)] {
            let mut trip = Trip::from_the_street();
            let rules = trip.walk.rules;
            let from = place(ROOT, 12., BOTTOM + rules.scale.metres(drop_m));
            trip.walk.walker.feet = from;
            trip.walk.walker.posture = Posture::InTheAir(Jump::fall(from, Vec2::ZERO, &rules));
            for _ in 0..3 * hz {
                trip.picture(0., 1. / f32::from(hz));
                if !matches!(trip.walk.walker.posture, Posture::InTheAir(_)) {
                    break;
                }
            }
            trip.assert_at(BOTTOM);
            let posture = trip.walk.walker.posture;
            let is_right = match posture {
                Posture::Rolling(_) => rolls,
                Posture::Standing => !rolls,
                _ => false,
            };
            assert!(is_right, "{drop_m} m at {hz}: {posture:?}");
        }
    }
}

#[test]
fn a_roll_against_the_moving_cars_walls_ends_on_its_floor() {
    for hz in [20_u16, 60, 144] {
        for goes_up in [false, true] {
            for direction in RollDirection::ALL {
                let case = format!("{direction:?} at {hz}, up: {goes_up}");
                let mut trip = Trip::in_the_car();
                if goes_up {
                    trip.go(0., 14.);
                    trip.go_to(12.);
                    trip.go_to(0.);
                }
                trip.go(0., 5.);
                assert!((BOTTOM + 1. ..TOP - 1.).contains(&trip.floor()), "{case}");
                trip.rolls(direction);
                // The car is too small for a whole roll, so a wall stops each. Then nobody presses
                // a key until the car has arrived.
                for picture in 0..14 * hz {
                    trip.unkeyed(1. / f32::from(hz));
                    let off = (trip.height() - trip.floor()).abs();
                    assert!(off < 0.01, "{case}, picture {picture}: {off} off");
                    assert!(trip.along().abs() < SHAFT, "{case}: {}", trip.along());
                }
                assert_eq!(trip.walk.walker.posture, Posture::Standing, "{case}");
                trip.assert_at(if goes_up { TOP } else { BOTTOM });
            }
        }
    }
}

#[test]
fn a_roll_asked_for_in_a_jump_ends_on_the_cars_floor() {
    for hz in [20_u16, 60, 144] {
        let mut trip = Trip::in_the_car();
        trip.go(0., 5.);
        trip.jumps(Vec2::ZERO);
        if let Posture::InTheAir(jump) = &mut trip.walk.walker.posture {
            jump.then_rolls = Some(RollDirection::Forward);
        }
        let mut has_rolled = false;
        for _ in 0..2 * hz {
            trip.unkeyed(1. / f32::from(hz));
            let posture = trip.walk.walker.posture;
            has_rolled |= matches!(posture, Posture::Rolling(_));
            if !matches!(posture, Posture::InTheAir(_)) {
                let off = (trip.height() - trip.floor()).abs();
                assert!(off < 0.01, "{posture:?} at {hz}: {off} off");
            }
        }
        assert!(has_rolled, "{hz}");
        assert_eq!(trip.walk.walker.posture, Posture::Standing, "{hz}");
    }
}

#[test]
fn a_car_under_way_takes_nobody_who_rolls_on_the_street() {
    for hz in [20_u16, 60, 144] {
        for direction in [RollDirection::Forward, RollDirection::Back] {
            let mut trip = Trip::from_the_street();
            trip.go_to(-12.);
            // It is below and comes up for the player.
            trip.underside.lift = open_below();
            trip.rolls(direction);
            for _ in 0..2 * hz {
                trip.unkeyed(1. / f32::from(hz));
                trip.assert_at(TOP);
            }
            assert!((BOTTOM + 0.5..TOP).contains(&trip.floor()), "it rides");
            assert_eq!(trip.walk.walker.posture, Posture::Standing);
        }
    }
}

#[test]
fn nobody_leaves_a_moving_car() {
    let mut trip = Trip::in_the_car();
    trip.go(0., 4.);
    for pace in [PACE, -PACE] {
        trip.go(pace, 2.);
        assert!(trip.along().abs() < SHAFT, "{}", trip.along());
        assert!(trip.height() < TOP - 1. && trip.height() > BOTTOM + 1.);
    }
}

#[test]
fn shut_doors_stop_a_body_before_an_empty_shaft() {
    let mut trip = Trip::in_the_car();
    trip.go(0., 14.);
    trip.go_to(12.);
    trip.walk.walker.feet = place(ROOT, -6., TOP);
    // The car needs longer than this to come back up.
    trip.go(PACE, 2.);
    assert!(trip.along() < -4., "{}", trip.along());
    trip.assert_at(TOP);
}

#[test]
fn a_body_that_lies_across_the_sill_keeps_the_doors_open() {
    let mut trip = Trip::in_the_car();
    // The middle is well inside. Only the hands are where the leaves shut.
    trip.walk.walker.feet = place(ROOT, 1.8, TOP);
    trip.go(0., 14.);
    trip.assert_at(BOTTOM);
    let solid = trip.solids.around(trip.walk.feet(), &trip.stone);
    lies_down(&mut trip.walk, &solid);
    let doorway = parts::doorway(Landing::Laboratory, ROOT);
    let upright = trip.walk.rules.body();
    assert!(!touches(&doorway, trip.walk.feet(), upright));
    assert!(trip.walk.is_in(&doorway));
    // Without the hands a new rider would be shut in after a moment.
    trip.underside.lift = open_below();
    trip.go(0., 20.);
    assert_eq!(trip.open_at(Landing::Laboratory), 1.);
    trip.assert_at(BOTTOM);
}

/// At the laboratory with open doors, and nobody came with it.
fn open_below() -> Lift {
    let mut lift = Lift::default();
    let waits = Seen {
        near: [false, true],
        waits_at: Some(Landing::Laboratory),
        ..default()
    };
    for _ in 0..60 * 12 {
        lift.step(&waits, PICTURE_S);
    }
    assert_eq!(lift.open_share(Landing::Laboratory), 1.);
    lift
}

#[test]
fn a_bystander_in_the_doorway_holds_the_car_and_one_before_it_does_not() {
    let mut trip = Trip::in_the_car();
    trip.bystander = Some(place(ROOT, -4., TOP));
    trip.go(0., 20.);
    trip.assert_at(TOP);
    assert_eq!(trip.open_at(Landing::Street), 1.);
    trip.bystander = Some(place(ROOT, -9., TOP));
    trip.go(0., 14.);
    trip.assert_at(BOTTOM);
}

#[test]
fn the_lock_stays_open_for_whoever_stands_in_it() {
    let mut trip = Trip::in_the_car();
    trip.go(0., 14.);
    trip.go_to(55.4);
    trip.go(0., 20.);
    assert_eq!(trip.underside.lock.share(), 1.);
    trip.go_to(75.);
    trip.go(0., 5.);
    assert_eq!(trip.underside.lock.share(), 0.);
}

#[test]
fn the_eye_stays_in_the_shut_car() {
    let mut trip = Trip::in_the_car();
    trip.go(0., 6.);
    assert_eq!(trip.open_at(Landing::Street), 0.);
    let scale = trip.walk.rules.scale;
    let eyes = trip.walk.feet() + Vec3::Y * scale.metres(1.62);
    for sixteenth in 0..16_u8 {
        let angle = std::f32::consts::TAU * f32::from(sixteenth) / 16.;
        let way = Quat::from_rotation_y(angle) * Vec3::new(12., 1., 0.);
        let share = trip.solids.ball_way(eyes, eyes + way, scale.metres(0.11));
        let at = (eyes + way * share).xz() - MIDDLE;
        assert!(at.dot(ALONG).abs() < 3.57, "{angle}: {at}");
        assert!(at.perp_dot(ALONG).abs() < 2.67, "{angle}: {at}");
    }
}

#[test]
fn an_adult_fits_into_the_new_car_and_not_under_the_old_roof() {
    let mut trip = Trip::in_the_car();
    let rules = trip.walk.rules;
    let feet = trip.walk.feet();
    let fits = |solids: &MovingSolids, stone: &SolidMesh, posture| {
        solids
            .around(feet, stone)
            .is_clear(feet, rules.body_in(posture))
    };
    assert!(fits(&trip.solids, &trip.stone, Posture::Standing));
    // R22's lamp hangs 4.11 over the floor.
    let old_roof = MovingBox {
        placed: Transform::from_translation(feet + Vec3::Y * 4.25),
        half: Vec3::new(2.854, 0.14, 2.854),
        velocity: Vec3::ZERO,
        spin_rad_s: 0.,
        carries: false,
    };
    trip.solids.set("old roof", vec![old_roof]);
    for posture in [Posture::Standing, Posture::Crouched] {
        assert!(!fits(&trip.solids, &trip.stone, posture), "{posture:?}");
    }
}

#[test]
fn a_box_says_how_fast_it_goes_and_then_that_it_stands() {
    let mut trip = Trip::in_the_car();
    let sees = |trip: &Trip| {
        let pose = trip.underside.pose();
        Sight::of(&pose, ROOT, |room| trip.walk.is_in(room), |_| false)
    };
    trip.go(0., 5.);
    let before = trip.underside.pose();
    let sight = sees(&trip);
    let moving = trip
        .underside
        .step(&sight, PICTURE_S, ROOT)
        .expect("it rides");
    let was = boxes(&before, &before, PICTURE_S, ROOT);
    assert!(moving[0].velocity.y < -5., "{:?}", moving[0]);
    for (now, was) in moving.iter().zip(&was) {
        let gone = now.placed.translation - was.placed.translation;
        // Single precision at 1,600 up is 0.0001.
        assert!((now.velocity * PICTURE_S - gone).length() < 1e-3);
    }
    // A menu opens.
    let held = trip
        .underside
        .step(&sight, 0., ROOT)
        .expect("it has stopped");
    assert!(held.iter().all(|one| one.velocity == Vec3::ZERO));
    assert!(
        trip.underside.step(&sight, 0., ROOT).is_none(),
        "nothing new"
    );
    assert_eq!(held.len(), moving.len());
}

#[test]
fn the_doors_see_a_player_from_the_hall_to_the_terrace() {
    use Landing::*;
    let below = Pose {
        car_down: 1.,
        ..Pose::AT_REST
    };
    for (height, along, pose, waits_at, in_car, is_near_the_lock) in [
        (TOP, -30., Pose::AT_REST, None, false, false),
        (TOP, -12., Pose::AT_REST, Some(Street), false, false),
        (TOP, -3.9, Pose::AT_REST, Some(Street), true, false),
        (TOP, 0., Pose::AT_REST, None, true, false),
        (BOTTOM, 0., below, None, true, false),
        (BOTTOM, 0., Pose::AT_REST, None, false, false),
        (BOTTOM, 12., below, Some(Laboratory), false, false),
        (BOTTOM, 45., below, None, false, true),
        (BOTTOM, 65., below, None, false, true),
        // The street over the lock does not open it.
        (TOP, 55., below, None, false, false),
    ] {
        let walk = OnFoot::at(place(ROOT, along, height), Vec2::ZERO);
        let sight = Sight::of(&pose, ROOT, |room| walk.is_in(room), |_| false);
        let told = (
            sight.lift.waits_at,
            sight.lift.in_car,
            sight.is_near_the_lock,
        );
        let wanted = (waits_at, in_car, is_near_the_lock);
        assert_eq!(told, wanted, "{along} along at {height}");
    }
}

/// Live Home with this module alone, a city of bare nodes and a body that only the car moves.
mod in_home {
    use super::*;

    const CABIN: Vec3 = Vec3::new(-59., 2., 305.);

    fn node(name: &str) -> (Name, Transform) {
        (
            Name::new(name.to_owned()),
            Transform::from_translation(CABIN),
        )
    }

    fn goes_along(mut walk: ResMut<OnFoot>, mut solids: ResMut<MovingSolids>, look: Res<HomeLook>) {
        let stone = floors(Vec3::Y * look.table.root_height_m());
        let solid = solids.around(walk.feet(), &stone);
        walk.go_along(&solid);
        solids.settle();
    }

    fn home(nodes: impl IntoIterator<Item = &'static str>, moving_lift: bool) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .init_state::<AppState>()
            .init_resource::<MovingSolids>()
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                50,
            )))
            .insert_resource(HomeLook {
                table: builtin_table(),
                text: HomeText::builtin().expect("Home's words"),
            });
        add(&mut app);
        if moving_lift {
            app.insert_resource(LiftAccess);
        }
        app.add_systems(
            Update,
            goes_along
                .in_set(OnFootSystems::Step)
                .after(run)
                .run_if(resource_exists::<OnFoot>),
        );
        for name in nodes {
            app.world_mut().spawn(node(name));
        }
        app.insert_state(AppState::Home);
        app.update();
        app
    }

    fn every_node() -> impl Iterator<Item = &'static str> {
        parts::NODES.into_iter().map(|(name, _)| name)
    }

    fn city_with_a_lift() -> App {
        home(every_node().chain(["lift-leaf-near-001"]), true)
    }

    fn root(app: &App) -> Vec3 {
        Vec3::Y * app.world().resource::<HomeLook>().table.root_height_m()
    }

    fn stand(app: &mut App, along: f32) {
        let mut walk = OnFoot::at(place(root(app), along, TOP), Vec2::ZERO);
        walk.active = true;
        app.insert_resource(walk);
    }

    fn hold(app: &mut App, is_held: bool) {
        app.world_mut().resource_mut::<OnFoot>().active = !is_held;
    }

    /// At 20 pictures a second.
    fn wait(app: &mut App, seconds: u32) {
        for _ in 0..20 * seconds {
            app.update();
        }
    }

    fn moved(app: &mut App, name: &str) -> Vec3 {
        let world = app.world_mut();
        let mut nodes = world.query::<(&Name, &Transform)>();
        let (_, stands) = nodes
            .iter(world)
            .find(|(one, _)| one.as_str() == name)
            .expect("the city has this node");
        stands.translation - CABIN
    }

    /// The share of the way through the street's doors that is free.
    fn way_in(app: &App) -> f32 {
        let at = |along| place(root(app), along, TOP + 3.);
        let solids = app.world().resource::<MovingSolids>();
        solids.ball_way(at(-10.), at(0.), 0.3)
    }

    fn feet_y(app: &App) -> f32 {
        app.world().resource::<OnFoot>().feet().y - root(app).y
    }

    #[test]
    fn a_city_without_the_flag_stays_as_it_is_modelled() {
        let mut app = home(every_node().chain(["lift-leaf-near-001"]), false);
        for along in [-8., 0.] {
            stand(&mut app, along);
            wait(&mut app, 14);
            for name in every_node().chain(["lift-leaf-near-001"]) {
                assert_eq!(moved(&mut app, name), Vec3::ZERO, "{name}");
            }
            assert_eq!(
                way_in(&app),
                1.,
                "no box where the walking cells have the doors"
            );
            assert!((feet_y(&app) - TOP).abs() < 0.01);
        }
    }

    #[test]
    fn loading_the_walk_cells_later_starts_a_previously_static_lift() {
        let mut app = home(every_node().chain(["lift-leaf-near-001"]), false);
        assert_eq!(way_in(&app), 1.);
        app.insert_resource(LiftAccess);
        app.update();
        assert!(way_in(&app) < 1.);
        stand(&mut app, -8.);
        wait(&mut app, 2);
        assert_eq!(way_in(&app), 1.);
    }

    #[test]
    fn the_doors_open_and_the_car_takes_player_and_model_down_together() {
        let mut app = city_with_a_lift();
        assert!(way_in(&app) < 1., "shut before anybody comes");
        stand(&mut app, -8.);
        wait(&mut app, 2);
        assert_eq!(way_in(&app), 1.);
        let slid = moved(&mut app, "upperwest");
        assert!((slid.length() - 2.064).abs() < 1e-3, "{slid}");
        for with_it in ["carupperwest", "lift-leaf-near-001"] {
            assert_eq!(moved(&mut app, with_it), slid, "{with_it}");
        }
        assert_eq!(moved(&mut app, "lowerwest"), Vec3::ZERO);

        stand(&mut app, 0.);
        wait(&mut app, 14);
        let down = moved(&mut app, "cabin");
        assert!(down.distance(Vec3::Y * (BOTTOM - TOP)) < 1e-3);
        assert!((feet_y(&app) - BOTTOM).abs() < 0.05, "{}", feet_y(&app));
        assert_eq!(moved(&mut app, "upperwest"), Vec3::ZERO);
        assert!(moved(&mut app, "lowerwest").length() > 2.);
    }

    #[test]
    fn a_menu_holds_the_car_on_its_way_and_lets_it_go_on() {
        let mut app = city_with_a_lift();
        stand(&mut app, 0.);
        wait(&mut app, 4);
        let on_the_way = moved(&mut app, "cabin").y;
        assert!(on_the_way < -1. && on_the_way > BOTTOM + 1.);
        hold(&mut app, true);
        wait(&mut app, 10);
        assert_eq!(moved(&mut app, "cabin").y, on_the_way);
        hold(&mut app, false);
        wait(&mut app, 10);
        assert!((feet_y(&app) - BOTTOM).abs() < 0.05, "{}", feet_y(&app));
    }

    #[test]
    fn the_car_waits_at_the_street_when_home_begins_again() {
        let mut app = city_with_a_lift();
        stand(&mut app, 0.);
        wait(&mut app, 4);
        assert!(moved(&mut app, "cabin").y < -1.);
        app.world_mut().remove_resource::<OnFoot>();
        for state in [AppState::Match, AppState::Home] {
            app.world_mut()
                .resource_mut::<NextState<AppState>>()
                .set(state);
            app.update();
        }
        assert_eq!(moved(&mut app, "cabin"), Vec3::ZERO);
        assert!(way_in(&app) < 1.);
        stand(&mut app, 0.);
        wait(&mut app, 14);
        assert!((feet_y(&app) - BOTTOM).abs() < 0.05, "it still runs");
    }

    #[test]
    fn a_marked_city_that_lacks_a_part_keeps_its_doors_shut() {
        let nodes = every_node().filter(|name| *name != "lowereast");
        let mut app = home(nodes, true);
        stand(&mut app, -8.);
        wait(&mut app, 14);
        assert!(way_in(&app) < 1.);
        assert_eq!(moved(&mut app, "upperwest"), Vec3::ZERO);
        assert_eq!(moved(&mut app, "cabin"), Vec3::ZERO);
    }
}
