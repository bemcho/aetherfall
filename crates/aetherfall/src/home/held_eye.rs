//! Where the Home eye stands: outside every building and, closer than 40 m, in front of what the
//! city draws between it and its focus and over the drawn ground.
//!
//! All of that makes one wanted place, never a blend of two. The eye moves to it under one limit a
//! frame, so that no wall, roof or step in the ground makes the picture jump. Only a cut does: a
//! look that lands, F3, F9 or a load.

use std::time::Instant;

use bevy::prelude::*;
use gt_camera::{
    OrbitCamera, OrbitCameraPlace, OrbitCameraSystems, OrbitView, response as eased_share,
};
use gt_settings::ReduceMotion;

use super::{HomeMode, driver::HomeLook, layout::TableLayout, sightline::Sightline};
use crate::{AppState, camera::CLEARANCE_M, driver::LookAt};

/// From this zoom out the eye is `gt_camera`'s own, held up by the table's roofs.
pub(crate) const ROOFS_ONLY_ZOOM_M: f32 = 40.0;
/// How far over the focus, or over the street there, the line of sight to the eye starts.
const SIGHT_LIFT_M: f32 = 1.0;
/// A face this far over the focus is a roof over it, not a floor or a step.
const HEADROOM_M: f32 = 2.0;
/// Besides what the player moves it, the eye moves at most this many zoom distances a second.
const EYE_SPEED: f32 = 4.0;
/// How fast, per second, the eye closes the rest of its way: toward its focus, and back out.
const PULL_IN_RATE: f32 = 12.0;
const LET_OUT_RATE: f32 = 3.0;
/// The gap at which the eye has arrived.
const ARRIVED_M: f32 = 0.001;
/// This near the wanted place on the map, the eye may sink under a face to it.
const SAME_SPOT_M: f32 = 0.05;
/// A frame is logged when it takes this much longer than the worst before it.
const WORSE_BY: f32 = 1.25;

/// Whether the table's roof boxes hold the eye: from 40 m out, and until the city's walls are read.
pub(crate) fn roof_boxes_hold(distance_m: f32, sight: &Sightline) -> bool {
    distance_m >= ROOFS_ONLY_ZOOM_M || !sight.is_read()
}

/// The furthest the eye moves in a frame of `seconds`, `asked_m` being how far the player's own
/// pan, turn or zoom moved the orbit.
pub(crate) fn step_limit_m(asked_m: f32, distance_m: f32, seconds: f32) -> f32 {
    asked_m + EYE_SPEED * distance_m * seconds
}

/// Inside a building: within its box on the table and under something the city draws. An arch or a
/// bridge outside every box is open.
#[cfg(test)]
pub(crate) fn is_indoors(table: &TableLayout, sight: &Sightline, at: Vec3) -> bool {
    City { table, sight }.roof_over(at).is_some()
}

/// An eye and the point it looks at.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Pose {
    eye: Vec3,
    target: Vec3,
}

/// What the Home camera showed last frame, none after a cut.
#[derive(Component, Default)]
pub(crate) struct HeldEye(Option<Held>);

#[derive(Clone, Copy)]
struct Held {
    shown: Pose,
    /// `gt_camera`'s orbit, by which the player's own movement is measured.
    orbit: Pose,
    /// Whether `shown` was `gt_camera`'s own placement.
    own: bool,
}

/// What `gt_camera` made of this frame.
#[derive(Clone, Copy)]
struct Frame {
    distance_m: f32,
    seconds: f32,
    /// The eye on its orbit, before any floor lifted it.
    orbit: Pose,
    placed: Pose,
}

/// The city as the eye meets it.
#[derive(Clone, Copy)]
struct City<'a> {
    table: &'a TableLayout,
    sight: &'a Sightline,
}

impl City<'_> {
    /// What the eye shows this frame, `last` being what it showed before.
    fn shown_after(self, last: Option<Held>, frame: Frame) -> Pose {
        let wanted = self.wanted(frame);
        // Walls just read may find the eye indoors: that is left at once, like a cut.
        let Some(last) = last.filter(|last| self.roof_over(last.shown.eye).is_none()) else {
            return wanted;
        };
        let undisturbed = frame.distance_m >= ROOFS_ONLY_ZOOM_M && wanted == frame.placed;
        if undisturbed && last.own {
            return wanted;
        }
        self.a_step_toward(wanted, last, frame)
    }

    /// Where the eye belongs: always out of doors.
    fn wanted(self, frame: Frame) -> Pose {
        if frame.distance_m >= ROOFS_ONLY_ZOOM_M {
            Pose {
                eye: self.out_of_doors(frame.placed.eye),
                ..frame.placed
            }
        } else if self.sight.is_read() {
            self.close_view(frame.orbit)
        } else {
            self.over_the_streets(frame.placed)
        }
    }

    /// What the drawn city asks of an eye on `orbit`: on the roof of the building its focus is in,
    /// in front of the first face from there, over the ground and out of doors.
    fn close_view(self, orbit: Pose) -> Pose {
        let focus = orbit.target;
        let roof_m = self.roof_over(focus + Vec3::Y * HEADROOM_M);
        let rise_m = roof_m.map_or(0.0, |roof_m| roof_m - focus.y);
        let target = focus + Vec3::Y * rise_m;
        let street_m = self.table.ground_height_m([focus.x, focus.z]);
        let from = target.with_y(target.y.max(street_m) + SIGHT_LIFT_M);
        let raised = orbit.eye + Vec3::Y * rise_m;
        let clear = self.sight.clear_share(from, raised);
        let in_front = if clear < 1.0 {
            from.lerp(raised, clear)
        } else {
            raised
        };
        Pose {
            eye: self.out_of_doors(self.on_the_ground(in_front)),
            target,
        }
    }

    /// Until the walls are read, the streets are the only ground known.
    fn over_the_streets(self, placed: Pose) -> Pose {
        let eye = placed.eye;
        let ground_m = self.table.ground_height_m([eye.x, eye.z]);
        Pose {
            eye: eye.with_y(eye.y.max(ground_m + CLEARANCE_M)),
            ..placed
        }
    }

    /// The top of the building `at` is inside, none out of doors.
    fn roof_over(self, at: Vec3) -> Option<f32> {
        let mut roofs = self.table.roofs();
        let boxed = roofs.any(|roof| roof.outside_m([at.x, at.z]) == 0.0);
        boxed.then(|| self.sight.top_above(at)).flatten()
    }

    fn on_the_ground(self, at: Vec3) -> Vec3 {
        let ground_m = self.sight.ground_under(at);
        ground_m.map_or(at, |ground_m| at.with_y(at.y.max(ground_m + CLEARANCE_M)))
    }

    /// `at`, or over the highest face above it where that is indoors.
    fn out_of_doors(self, at: Vec3) -> Vec3 {
        let roof_m = self.roof_over(at);
        roof_m.map_or(at, |roof_m| at.with_y(roof_m + CLEARANCE_M))
    }

    fn a_step_toward(self, wanted: Pose, last: Held, frame: Frame) -> Pose {
        let coming_in =
            wanted.eye.distance(wanted.target) < last.shown.eye.distance(last.shown.target);
        let rate = if coming_in {
            PULL_IN_RATE
        } else {
            LET_OUT_RATE
        };
        let share = eased_share(rate, frame.seconds);
        let step = |from: Vec3, to: Vec3, asked_m: f32| {
            let limit_m = step_limit_m(asked_m, frame.distance_m, frame.seconds);
            (toward(from, to, asked_m, limit_m, share), limit_m)
        };
        let asked_eye_m = last.orbit.eye.distance(frame.orbit.eye);
        let (eye, limit_m) = step(last.shown.eye, wanted.eye, asked_eye_m);
        let asked_target_m = last.orbit.target.distance(frame.orbit.target);
        let (target, _) = step(last.shown.target, wanted.target, asked_target_m);
        Pose {
            eye: self.way_around(last.shown.eye, eye, wanted.eye, limit_m),
            target,
        }
    }

    /// Where a step from `from` to `to`, on the way to `wanted`, may end: never indoors, and not
    /// under a face the eye has to get over first. It goes level or climbs instead, no further
    /// than `limit_m`.
    fn way_around(self, from: Vec3, to: Vec3, wanted: Vec3, limit_m: f32) -> Vec3 {
        let ceiling_m = from.y.max(wanted.y);
        if to == wanted || self.in_the_way(to, wanted, ceiling_m).is_none() {
            return to;
        }
        let level = from + (wanted - from).with_y(0.0).clamp_length_max(limit_m);
        self.in_the_way(level, wanted, ceiling_m)
            .map_or(level, |face_m| {
                let over_it_m = face_m + CLEARANCE_M;
                from.with_y(over_it_m.min(from.y + limit_m).max(from.y))
            })
    }

    /// The height of what the eye has to get over before it stands at `at`: the roof of the
    /// building there, or a face over `at` and under `ceiling_m`. Over the wanted spot the eye
    /// sinks under a face to a place wanted there.
    fn in_the_way(self, at: Vec3, wanted: Vec3, ceiling_m: f32) -> Option<f32> {
        self.roof_over(at).or_else(|| {
            let face_m = self.sight.ground_under(at.with_y(ceiling_m))?;
            let sinks_to_it = wanted.y < face_m && at.xz().distance(wanted.xz()) <= SAME_SPOT_M;
            (face_m > at.y && !sinks_to_it).then_some(face_m)
        })
    }
}

/// `from` a frame on toward `to`: all of what the player asked for and a share of the rest, no
/// further than `limit_m`.
fn toward(from: Vec3, to: Vec3, asked_m: f32, limit_m: f32, share: f32) -> Vec3 {
    let gap_m = from.distance(to);
    let step_m = (asked_m + (gap_m - asked_m).max(0.0) * share).min(limit_m);
    if gap_m <= step_m + ARRIVED_M {
        to
    } else {
        from.lerp(to, step_m / gap_m)
    }
}

/// A look that lands and F3's other view are cuts: they are shown at once.
fn let_go_at_a_cut(
    mut looks: MessageReader<LookAt>,
    mode: Res<HomeMode>,
    mut cameras: Query<&mut HeldEye>,
) {
    let looked = looks.read().count() > 0;
    if looked || mode.is_changed() {
        for mut held in &mut cameras {
            held.0 = None;
        }
    }
}

/// Moves the camera `gt_camera` has just placed to where the city lets the eye stand.
fn hold_the_eye(
    time: Res<Time>,
    reduced: Option<Res<ReduceMotion>>,
    look: Res<HomeLook>,
    sight: Res<Sightline>,
    mut cameras: Query<(&OrbitCamera, &OrbitView, &mut HeldEye, &mut Transform)>,
    mut worst_ms: Local<f32>,
) {
    let seconds = if reduced.is_some_and(|reduced| reduced.on()) {
        f32::INFINITY
    } else {
        time.delta_secs()
    };
    let city = City {
        table: &look.table,
        sight: &sight,
    };
    for (camera, view, mut held, mut transform) in &mut cameras {
        let focus = Vec3::from_array(view.focus());
        let frame = Frame {
            distance_m: camera.0.distance,
            seconds,
            orbit: Pose {
                eye: Vec3::from_array(view.eye()),
                target: focus,
            },
            placed: Pose {
                eye: transform.translation,
                target: focus,
            },
        };
        let started = (frame.distance_m < ROOFS_ONLY_ZOOM_M).then(Instant::now);
        let shown = city.shown_after(held.0, frame);
        if let Some(started) = started {
            report_the_slowest(&mut worst_ms, started, shown.eye);
        }
        held.0 = Some(Held {
            shown,
            orbit: frame.orbit,
            own: shown == frame.placed,
        });
        if shown != frame.placed {
            *transform = Transform::from_translation(shown.eye).looking_at(shown.target, Vec3::Y);
        }
    }
}

fn report_the_slowest(worst_ms: &mut f32, started: Instant, eye: Vec3) {
    let spent_ms = started.elapsed().as_secs_f32() * 1_000.0;
    if spent_ms > *worst_ms * WORSE_BY {
        *worst_ms = spent_ms;
        info!("Home camera sight: worst frame so far {spent_ms:.3} ms, eye at {eye}");
    }
}

/// Holds the eye inside the rig, so that whatever holds the rig holds it too, and whatever runs
/// after the rig sees the eye where it is shown.
pub(super) fn add(app: &mut App) {
    app.add_message::<LookAt>().add_systems(
        PostUpdate,
        (
            let_go_at_a_cut,
            hold_the_eye
                .in_set(OrbitCameraSystems)
                .after(OrbitCameraPlace),
        )
            .chain()
            .run_if(in_state(AppState::Home)),
    );
}

#[cfg(test)]
mod tests {
    use std::{f32::consts::FRAC_PI_2, time::Duration};

    use bevy::{time::TimeUpdateStrategy, transform::TransformSystems};
    use gt_settings::Dialog;

    use super::*;
    use crate::{
        camera::{
            PITCH_DEG,
            tests::{home_app, home_app_at_a_jump, placed_eye},
        },
        home::layout::{Place, builtin_table},
        tests::Scratch,
    };

    const FRAME_S: f32 = 1.0 / 60.0;
    /// Where most tests stand: open deck, far from every box.
    const OPEN_DECK_M: [f32; 2] = [0.0, 300.0];
    /// A pillar 2 m south of `OPEN_DECK_M`.
    const PILLAR_M: Block = ([-0.5, 1_600.0, 302.0], [0.5, 1_610.0, 303.0]);
    /// Inside the Weigh House's box on the Table.
    const HOUSE_CENTRE_M: [f32; 2] = [40.0, -60.0];
    /// The ground 13 m up, east of the middle line of `home_app_at_a_jump`.
    const TERRACE_M: Block = ([0.0, 1_600.0, 190.0], [20.0, 1_613.0, 210.0]);

    /// A solid box from its low to its high corner.
    type Block = ([f32; 3], [f32; 3]);

    fn holds(block: Block, at: Vec3) -> bool {
        at.cmpgt(Vec3::from(block.0)).all() && at.cmplt(Vec3::from(block.1)).all()
    }

    /// Home with Reduce Motion, so the eye goes straight to where it belongs.
    fn still_home_app(scratch: &Scratch) -> App {
        let mut app = home_app(scratch);
        app.insert_resource(ReduceMotion {
            setting: true,
            forced: false,
        });
        app
    }

    /// Home with the eye moving softly, at 60 frames a second.
    fn easing_home_app(scratch: &Scratch) -> App {
        let mut app = home_app(scratch);
        ease_at_60_frames(&mut app);
        app
    }

    fn ease_at_60_frames(app: &mut App) {
        app.insert_resource(ReduceMotion {
            setting: false,
            forced: false,
        })
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
            FRAME_S,
        )));
    }

    /// The city read as these solid boxes.
    fn read_walls(app: &mut App, blocks: &[Block]) {
        app.insert_resource(Sightline::of_boxes(blocks));
    }

    /// Where a view looks: the deck under its focus, and how it orbits it. At yaw 0 the eye is
    /// south of its focus, toward larger z.
    #[derive(Clone, Copy)]
    struct View {
        at_m: [f32; 2],
        distance_m: f32,
        yaw: f32,
        pitch_deg: f32,
    }

    impl View {
        fn of_the_deck(at_m: [f32; 2], distance_m: f32, pitch_deg: f32) -> Self {
            Self {
                at_m,
                distance_m,
                yaw: 0.0,
                pitch_deg,
            }
        }
    }

    /// Looks, and gives the eye as placed a frame later.
    fn look(app: &mut App, view: View) -> Vec3 {
        let world = app.world_mut();
        let mut cameras = world.query::<&mut OrbitCamera>();
        let mut camera = cameras.single_mut(world).unwrap();
        camera.0.focus = [view.at_m[0], camera.0.focus[1], view.at_m[1]];
        camera.0.distance = view.distance_m;
        camera.0.yaw = view.yaw;
        camera.0.pitch = view.pitch_deg.to_radians();
        app.update();
        placed_eye(app)
    }

    /// `look` for 4 seconds, long enough for an easing eye to arrive.
    fn settle(app: &mut App, view: View) -> Vec3 {
        for _ in 0..240 {
            look(app, view);
        }
        placed_eye(app)
    }

    /// `gt_camera`'s eye, on its orbit.
    fn orbit_eye(app: &mut App) -> Vec3 {
        let world = app.world_mut();
        let view = world.query::<&OrbitView>().single(world).unwrap();
        Vec3::from_array(view.eye())
    }

    /// `look`, asserting the eye moved no further than one step from `last`.
    fn step_to(app: &mut App, last: Vec3, view: View) -> Vec3 {
        let asked = orbit_eye(app);
        let eye = look(app, view);
        let asked_m = orbit_eye(app).distance(asked);
        let limit_m = step_limit_m(asked_m, view.distance_m, FRAME_S) + 2.0 * ARRIVED_M;
        let moved_m = eye.distance(last);
        assert!(
            moved_m <= limit_m,
            "{moved_m} m over {limit_m} m at {:?}, {} m: {last} to {eye}",
            view.at_m,
            view.distance_m
        );
        eye
    }

    /// Zooms from `view` to `to_m`, as evenly as a slow wheel, in soft steps.
    fn zoom_to(app: &mut App, mut view: View, to_m: f32, mut check: impl FnMut(Vec3)) -> Vec3 {
        let mut last = settle(app, view);
        while view.distance_m > to_m {
            view.distance_m = (view.distance_m * 0.99).max(to_m);
            last = step_to(app, last, view);
            check(last);
        }
        last
    }

    /// A house 6 m wide at `HOUSE_CENTRE_M`, `height_m` over the deck: its west, east, north and
    /// south walls and its roof.
    fn house(height_m: f32) -> [Block; 5] {
        let top = 1_600.0 + height_m;
        let eaves = top - 1.0;
        [
            ([37.0, 1_600.0, -63.0], [37.5, eaves, -57.0]),
            ([42.5, 1_600.0, -63.0], [43.0, eaves, -57.0]),
            ([37.0, 1_600.0, -63.0], [43.0, eaves, -62.5]),
            ([37.0, 1_600.0, -57.5], [43.0, eaves, -57.0]),
            ([37.0, eaves, -63.0], [43.0, top, -57.0]),
        ]
    }

    fn assert_outside_the_house(eye: Vec3, height_m: f32) {
        let inside = ([37.0, 1_600.0, -63.0], [43.0, 1_600.0 + height_m, -57.0]);
        assert!(!holds(inside, eye), "{eye} is in the house");
    }

    fn weigh_house_centre_m() -> [f32; 2] {
        let table = builtin_table();
        let weigh_house = table.place_box(Place::WeighHouse);
        weigh_house.centre_m.map(|metres| metres as f32)
    }

    #[test]
    fn closer_than_40_m_the_roof_boxes_let_go_of_the_eye() {
        let scratch = Scratch::new("held-eye-boxes");
        let mut app = still_home_app(&scratch);
        read_walls(&mut app, &[]);
        let view = View::of_the_deck(weigh_house_centre_m(), 5.0, PITCH_DEG);
        let eye = look(&mut app, view);
        assert_eq!(eye, orbit_eye(&mut app));
    }

    #[test]
    fn until_the_walls_are_read_the_roof_boxes_keep_holding_the_eye() {
        let scratch = Scratch::new("held-eye-unread");
        let mut app = still_home_app(&scratch);
        let table = builtin_table();
        let weigh_house = table.place_box(Place::WeighHouse);
        let roof_m = (table.deck.top_alt_m + weigh_house.size_m[2]) as f32;
        let view = View::of_the_deck(weigh_house_centre_m(), 5.0, PITCH_DEG);
        let eye = look(&mut app, view);
        assert!(eye.y >= roof_m + 2.0, "{eye} over {roof_m}");
    }

    #[test]
    fn walls_read_while_close_take_the_eye_over_softly() {
        let scratch = Scratch::new("held-eye-take-over");
        let mut app = easing_home_app(&scratch);
        let view = View::of_the_deck(weigh_house_centre_m(), 5.0, PITCH_DEG);
        let mut last = settle(&mut app, view);
        read_walls(&mut app, &[]);
        for _ in 0..240 {
            last = step_to(&mut app, last, view);
        }
        assert_eq!(last, orbit_eye(&mut app));
    }

    #[test]
    fn the_eye_comes_in_front_of_a_pillar_that_would_hide_the_focus() {
        let scratch = Scratch::new("held-eye-pillar");
        let mut app = still_home_app(&scratch);
        read_walls(&mut app, &[PILLAR_M]);
        let eye = look(&mut app, View::of_the_deck(OPEN_DECK_M, 5.0, 12.0));
        assert!((301.0..=301.51).contains(&eye.z), "{eye}");
    }

    #[test]
    fn a_narrow_street_leaves_the_eye_along_it_and_holds_it_across() {
        let scratch = Scratch::new("held-eye-street");
        let mut app = still_home_app(&scratch);
        let sides = [-3.0, 2.0].map(|west| ([west, 1_600.0, 290.0], [west + 1.0, 1_610.0, 320.0]));
        read_walls(&mut app, &sides);
        let along = View::of_the_deck(OPEN_DECK_M, 5.0, 12.0);
        let eye = look(&mut app, along);
        assert_eq!(eye, orbit_eye(&mut app));
        let across = View {
            yaw: FRAC_PI_2,
            ..along
        };
        let eye = look(&mut app, across);
        assert!((1.0..=1.51).contains(&eye.x), "{eye}");
    }

    #[test]
    fn the_eye_looks_under_an_arch_and_stays_below_it_from_above() {
        let scratch = Scratch::new("held-eye-arch");
        let mut app = still_home_app(&scratch);
        read_walls(&mut app, &[([-3.0, 1_603.0, 301.0], [3.0, 1_604.0, 303.0])]);
        let low = look(&mut app, View::of_the_deck(OPEN_DECK_M, 5.0, 12.0));
        assert_eq!(low, orbit_eye(&mut app));
        let high = look(&mut app, View::of_the_deck(OPEN_DECK_M, 5.0, PITCH_DEG));
        assert!(high.y <= 1_602.51, "{high}");
    }

    #[test]
    fn the_eye_stays_in_front_of_stairs_that_rise_behind_the_focus() {
        let scratch = Scratch::new("held-eye-stairs");
        let mut app = still_home_app(&scratch);
        let steps = [1.0, 2.0, 3.0, 4.0, 5.0].map(|step: f32| {
            let near_z = 300.0 + step;
            let top = 1_600.0 + 0.8 * step;
            ([-3.0, 1_600.0, near_z], [3.0, top, near_z + 1.0])
        });
        read_walls(&mut app, &steps);
        let eye = look(&mut app, View::of_the_deck(OPEN_DECK_M, 5.0, 12.0));
        assert!(eye.z <= 301.51, "{eye}");
    }

    #[test]
    fn a_slow_zoom_from_60_to_5_m_past_a_pillar_never_jumps() {
        let scratch = Scratch::new("held-eye-zoom");
        let mut app = easing_home_app(&scratch);
        read_walls(&mut app, &[PILLAR_M]);
        let view = View::of_the_deck(OPEN_DECK_M, 60.0, 12.0);
        zoom_to(&mut app, view, 5.0, |_| {});
        let eye = settle(
            &mut app,
            View {
                distance_m: 5.0,
                ..view
            },
        );
        assert!(eye.z <= 301.51, "{eye}");
    }

    #[test]
    fn zooming_in_over_a_roof_ends_above_it() {
        let scratch = Scratch::new("held-eye-roof");
        let mut app = easing_home_app(&scratch);
        read_walls(&mut app, &house(9.0));
        let view = View::of_the_deck(HOUSE_CENTRE_M, 60.0, PITCH_DEG);
        zoom_to(&mut app, view, 5.0, |eye| {
            assert_outside_the_house(eye, 9.0)
        });
        let eye = settle(
            &mut app,
            View {
                distance_m: 5.0,
                ..view
            },
        );
        let on_the_roof = Vec3::new(HOUSE_CENTRE_M[0], 1_609.0, HOUSE_CENTRE_M[1]);
        assert!((eye.distance(on_the_roof) - 5.0).abs() < 0.01, "{eye}");
    }

    #[test]
    fn panning_into_a_low_or_a_tall_house_and_back_neither_enters_it_nor_jumps() {
        let into: Vec<f32> = (0..=120_u8)
            .map(|step| 28.0 + 0.1 * f32::from(step))
            .collect();
        for height_m in [9.0, 37.0] {
            // The eye behind the focus, ahead of it, and beside it, where the house is met from
            // the side.
            for (number, yaw) in [-FRAC_PI_2, FRAC_PI_2, 0.0].into_iter().enumerate() {
                let scratch = Scratch::new(&format!("held-eye-pan-{number}-{height_m}"));
                let mut app = easing_home_app(&scratch);
                read_walls(&mut app, &house(height_m));
                let view = |x: f32| View {
                    at_m: [x, HOUSE_CENTRE_M[1]],
                    distance_m: 5.0,
                    yaw,
                    pitch_deg: 12.0,
                };
                let mut last = settle(&mut app, view(into[0]));
                for &x in into.iter().chain(into.iter().rev()) {
                    last = step_to(&mut app, last, view(x));
                    assert_outside_the_house(last, height_m);
                }
            }
        }
    }

    /// A building 20 m high and 16 m deep, 4 m from the focus on the eye's side.
    const BEHIND_M: Block = ([32.0, 1_600.0, -76.0], [48.0, 1_620.0, -60.0]);

    #[test]
    fn between_30_and_40_m_a_building_behind_the_focus_never_takes_the_eye_in() {
        let scratch = Scratch::new("held-eye-behind");
        let mut app = still_home_app(&scratch);
        read_walls(&mut app, &[BEHIND_M]);
        for distance_m in [38.0, 36.0, 33.3, 31.0] {
            for pitch_deg in [35.0, 45.0, PITCH_DEG, 75.0] {
                let view = View::of_the_deck([40.0, -80.0], distance_m, pitch_deg);
                let eye = look(&mut app, view);
                assert!(!holds(BEHIND_M, eye), "{distance_m} m {pitch_deg}: {eye}");
            }
        }
    }

    #[test]
    fn zooming_toward_a_building_behind_the_focus_passes_over_it() {
        let scratch = Scratch::new("held-eye-behind-zoom");
        let mut app = easing_home_app(&scratch);
        read_walls(&mut app, &[BEHIND_M]);
        let view = View::of_the_deck([40.0, -80.0], 41.1, PITCH_DEG);
        zoom_to(&mut app, view, 31.0, |eye| {
            assert!(!holds(BEHIND_M, eye), "{eye}");
        });
    }

    #[test]
    fn an_eye_that_would_look_in_through_an_opening_stands_over_the_roof() {
        let scratch = Scratch::new("held-eye-opening");
        let mut app = still_home_app(&scratch);
        let [west, east, _north, south, roof] = house(9.0);
        read_walls(&mut app, &[west, east, south, roof]);
        let view = View::of_the_deck([40.0, -68.0], 10.0, 12.0);
        let eye = look(&mut app, view);
        assert_outside_the_house(eye, 9.0);
        assert!((eye.y - (1_609.0 + CLEARANCE_M)).abs() < 0.01, "{eye}");
    }

    #[test]
    fn the_close_home_eye_never_goes_under_the_drawn_ground() {
        let scratch = Scratch::new("held-eye-ground");
        let mut app = home_app_at_a_jump(&scratch);
        app.insert_resource(ReduceMotion {
            setting: true,
            forced: false,
        });
        read_walls(&mut app, &[TERRACE_M]);
        let over_it = (
            [0.0, f32::MIN, 190.0],
            [20.0, 1_613.0 + CLEARANCE_M - 0.001, 210.0],
        );
        for yaw in [-FRAC_PI_2, FRAC_PI_2] {
            for distance_m in [30.0, 5.0] {
                for pitch_deg in [12.0, PITCH_DEG, 86.0] {
                    for step in -20..20_i8 {
                        let view = View {
                            at_m: [f32::from(step), 200.0],
                            distance_m,
                            yaw,
                            pitch_deg,
                        };
                        let eye = look(&mut app, view);
                        assert!(!holds(over_it, eye), "{eye} under the terrace");
                    }
                }
            }
        }
    }

    #[test]
    fn walking_up_and_down_a_13_m_terrace_neither_enters_it_nor_jumps() {
        let east: Vec<f32> = (0..=240_u8)
            .map(|step| -10.0 + f32::from(step) / 12.0)
            .collect();
        let west: Vec<f32> = east.iter().rev().copied().collect();
        for (name, walk, yaw) in [("up", east, -FRAC_PI_2), ("down", west, FRAC_PI_2)] {
            let scratch = Scratch::new(&format!("held-eye-terrace-{name}"));
            let mut app = home_app_at_a_jump(&scratch);
            ease_at_60_frames(&mut app);
            read_walls(&mut app, &[TERRACE_M]);
            let view = |x: f32| View {
                at_m: [x, 200.0],
                distance_m: 5.0,
                yaw,
                pitch_deg: 45.0,
            };
            let mut last = settle(&mut app, view(walk[0]));
            for &x in &walk {
                last = step_to(&mut app, last, view(x));
                assert!(!holds(TERRACE_M, last), "{name} at {x}: {last}");
            }
        }
    }

    #[test]
    fn the_eye_climbs_before_it_moves_level_onto_higher_ground() {
        let table = builtin_table();
        let sight = Sightline::of_boxes(&[TERRACE_M]);
        let city = City {
            table: &table,
            sight: &sight,
        };
        let from = Vec3::new(-0.1, 1_610.0, 200.0);
        let wanted = Vec3::new(0.1, 1_613.6, 200.0);
        let toward_it = from.lerp(wanted, 0.75);
        let way = city.way_around(from, toward_it, wanted, 0.4);
        assert_eq!(way, from.with_y(1_610.4));
    }

    /// Home held in front of the pillar at 5 m.
    fn held_by_the_pillar(scratch: &Scratch) -> (App, View) {
        let mut app = easing_home_app(scratch);
        read_walls(&mut app, &[PILLAR_M]);
        let view = View::of_the_deck(OPEN_DECK_M, 5.0, 12.0);
        let eye = settle(&mut app, view);
        assert!(eye.z <= 301.51, "{eye}");
        (app, view)
    }

    #[test]
    fn a_look_shows_gt_cameras_view_at_once() {
        let scratch = Scratch::new("held-eye-cut");
        let (mut app, _) = held_by_the_pillar(&scratch);
        app.world_mut().write_message(LookAt {
            x_m: OPEN_DECK_M[0],
            y_m: OPEN_DECK_M[1],
            distance_m: ROOFS_ONLY_ZOOM_M,
        });
        app.update();
        assert_eq!(placed_eye(&mut app), orbit_eye(&mut app));
    }

    #[test]
    fn zooming_back_out_returns_softly_to_gt_cameras_eye() {
        let scratch = Scratch::new("held-eye-back-out");
        let (mut app, view) = held_by_the_pillar(&scratch);
        let out = View {
            distance_m: 41.1,
            ..view
        };
        let mut last = placed_eye(&mut app);
        for _ in 0..240 {
            last = step_to(&mut app, last, out);
        }
        assert_eq!(last, orbit_eye(&mut app));
    }

    #[test]
    fn a_dialog_holds_the_eye_where_it_is() {
        let scratch = Scratch::new("held-eye-dialog");
        let (mut app, view) = held_by_the_pillar(&scratch);
        let held = placed_eye(&mut app);
        app.world_mut().spawn(Dialog::default());
        let eye = look(
            &mut app,
            View {
                distance_m: 20.0,
                ..view
            },
        );
        assert_eq!(eye, held);
    }

    #[derive(Resource, Default)]
    struct Seen(Vec3);

    #[test]
    fn what_runs_after_the_rig_sees_the_held_eye() {
        let scratch = Scratch::new("held-eye-readers");
        let (mut app, view) = held_by_the_pillar(&scratch);
        app.init_resource::<Seen>().add_systems(
            PostUpdate,
            (|cameras: Query<&Transform, With<OrbitCamera>>, mut seen: ResMut<Seen>| {
                seen.0 = cameras.single().unwrap().translation;
            })
            .after(OrbitCameraSystems)
            .before(TransformSystems::Propagate),
        );
        let eye = look(&mut app, view);
        assert_eq!(app.world().resource::<Seen>().0, eye);
        assert_ne!(eye, orbit_eye(&mut app));
    }

    #[test]
    fn the_eye_goes_as_far_as_asked_and_a_capped_share_of_the_rest() {
        let far = Vec3::X * 10.0;
        let goes = |asked_m, limit_m, share| toward(Vec3::ZERO, far, asked_m, limit_m, share);
        assert!(goes(1.0, 3.0, 0.5).abs_diff_eq(Vec3::X * 3.0, 1e-5));
        assert!(goes(2.0, 8.0, 0.5).abs_diff_eq(Vec3::X * 6.0, 1e-5));
        assert_eq!(goes(10.0, 12.0, 0.0), far);
        let at_once = eased_share(LET_OUT_RATE, f32::INFINITY);
        assert_eq!(goes(0.0, f32::INFINITY, at_once), far);
    }
}
