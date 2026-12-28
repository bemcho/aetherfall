use bevy::camera::CameraProjection;

use super::*;
use crate::home::look_out::LookOut;

const PICTURE: UVec2 = UVec2::new(2560, 1440);
/// The hall's middle and the radius of its wall, as `great_hall.ron` has them: from the city root.
const HALL_MIDDLE: Vec3 = Vec3::new(1.6, 57., -108.);
const WALL_RADIUS: f32 = 39.;
/// An eye's height over the floor, in city units.
const EYE_OVER_FLOOR: f32 = 10.;

fn shows(look_out: LookOut, eye: Vec3, at: Vec3) -> bool {
    let lens = PerspectiveProjection {
        aspect_ratio: PICTURE.x as f32 / PICTURE.y as f32,
        ..default()
    };
    let camera = Transform::from_translation(eye).looking_at(at, Vec3::Y);
    let clip_from_root = lens.get_clip_from_view() * camera.to_matrix().inverse();
    look_out.shows_the_outside(clip_from_root, PICTURE)
}

/// Fails if a closed eye sees everywhere, or sees nothing through its opening. Each answer is asked
/// of its own view alone.
#[test]
fn from_the_halls_middle_the_back_wall_shows_nothing_and_the_gate_does() {
    let look_out = LookOut::OnlyThrough(gate::opening());
    let eye = HALL_MIDDLE + Vec3::Y * EYE_OVER_FLOOR;
    let back_wall = eye - Vec3::Z * WALL_RADIUS;
    let the_gate = gate::GATEWAY.center() + Vec3::Y * EYE_OVER_FLOOR;
    assert!(!shows(look_out, eye, back_wall));
    assert!(shows(look_out, eye, the_gate));
}

/// Fails if the box of the opening is as flat as the gateway's floor line.
#[test]
fn in_the_opening_the_outside_shows_looking_in_and_out() {
    let look_out = LookOut::OnlyThrough(gate::opening());
    // Just on the hall's side of the glass, where the eye counts as indoors.
    let eye = gate::GATEWAY.center() + Vec3::new(0., EYE_OVER_FLOOR, -0.2);
    for way in [Vec3::NEG_Z, Vec3::Z] {
        assert!(shows(look_out, eye, eye + way), "{way}");
    }
}

fn look_out(app: &App) -> LookOut {
    *app.world().resource::<LookOut>()
}

fn eye_is_indoors(app: &App) -> bool {
    app.world().resource::<rooms::House>().eye_is_indoors()
}

/// A walk before the open gate: the walker on the square, the eye behind them already in the hall.
fn eye_in_the_hall(scratch: &Scratch) -> App {
    let (mut app, _) = trial(scratch);
    before_the_gate(&mut app);
    app.insert_resource(rooms::House::ready());
    updates(&mut app, 60);
    assert!(eye_is_indoors(&app));
    app
}

/// The same walk after the walker has followed the eye through the gate into the hall.
fn closed_in(scratch: &Scratch) -> App {
    let mut app = eye_in_the_hall(scratch);
    app.world_mut().resource_mut::<OnFoot>().walker.feet.z = -20.;
    updates(&mut app, 60);
    assert_eq!(look_out(&app), LookOut::OnlyThrough(gate::opening()));
    app
}

/// Fails if a walk closes the eye in wherever it is. That a walk closes it in at all is asserted
/// by [`closed_in`].
#[test]
fn an_eye_outside_looks_everywhere() {
    let scratch = Scratch::new("foot-look-out-outside");
    let (mut app, _) = trial(&scratch);
    before_the_gate(&mut app);
    updates(&mut app, 3);
    assert_eq!(
        look_out(&app),
        LookOut::Everywhere,
        "before the shut leaves"
    );
}

/// Fails if `say_where_to_look_out` closes the eye in without asking where the walker stands.
#[test]
fn an_eye_indoors_behind_somebody_outside_looks_everywhere() {
    let scratch = Scratch::new("foot-look-out-behind-outsider");
    let app = eye_in_the_hall(&scratch);
    assert_eq!(look_out(&app), LookOut::Everywhere);
}

/// Fails if `say_where_to_look_out` runs before `look_in`, but not for certain: without the order
/// between them the schedule may still happen to run them the right way round.
#[test]
fn the_picture_in_which_the_eye_leaves_the_hall_looks_everywhere() {
    let scratch = Scratch::new("foot-look-out-eye-leaves");
    let mut app = closed_in(&scratch);
    // Turned round, the eye is south of the walker, out through the gate.
    app.world_mut().resource_mut::<OnFoot>().eye = eye::Eye::behind(0.);
    app.update();
    assert!(!eye_is_indoors(&app));
    assert_eq!(look_out(&app), LookOut::Everywhere);
}

/// Fails if `say_where_to_look_out` runs only while somebody walks.
#[test]
fn the_picture_that_ends_a_walk_in_the_hall_looks_everywhere() {
    let scratch = Scratch::new("foot-look-out-end");
    let mut app = closed_in(&scratch);
    // `choose_start`, in `OnFootSystems::Read`, ends the walk in this picture.
    key(&mut app, KeyCode::KeyG, Pressed);
    app.update();
    assert!(!app.world().contains_resource::<OnFoot>());
    assert_eq!(look_out(&app), LookOut::Everywhere);
}

/// Fails if `say_where_to_look_out` takes the house's word without asking for the walk.
#[test]
fn without_a_walk_a_house_that_still_has_the_eye_indoors_closes_nothing_in() {
    let mut app = App::new();
    rooms::add(&mut app);
    app.update();
    let world = app.world_mut();
    world.insert_resource(LookOut::OnlyThrough(gate::opening()));
    // Unmarked as a change, so that `look_in` does not run and put the eye out first.
    *world
        .resource_mut::<rooms::House>()
        .bypass_change_detection() = rooms::House::seen_from_inside();
    app.update();
    assert!(eye_is_indoors(&app));
    assert_eq!(look_out(&app), LookOut::Everywhere);
}

/// Fails if `say_where_to_look_out` runs only in Home.
#[test]
fn leaving_home_in_the_middle_of_a_walk_looks_everywhere() {
    let scratch = Scratch::new("foot-look-out-leave-home");
    let mut app = closed_in(&scratch);
    tap(&mut app, KeyCode::F9);
    assert!(!app.world().contains_resource::<OnFoot>());
    assert_eq!(look_out(&app), LookOut::Everywhere);
}
