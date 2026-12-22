//! Where the Home eye stands: outside every building and, closer than 40 m, clear of the city's
//! walls, in front of what is drawn between it and its focus and over the drawn ground.
//!
//! All of that makes one wanted place, never a blend of two. The eye goes there by a way that is
//! open from end to end, under one limit on its step and one on how fast the view turns. Only a
//! cut does not: a look that lands, F3, F9 or a load.

use std::{f32::consts::FRAC_PI_3, time::Instant};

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
/// Besides what the player turns it, the view turns at most this much a second, in radians.
const TURN_RATE: f32 = FRAC_PI_3;
/// How fast, per second, the eye closes the rest of its way: toward its focus, and back out.
const PULL_IN_RATE: f32 = 12.0;
const LET_OUT_RATE: f32 = 3.0;
/// The gap at which the eye has arrived. Heights near 1,600 m are 0.12 mm apart in 32 bits, so
/// the last few millimetres of an easing round away to nothing.
const ARRIVED_M: f32 = 0.02;
/// The halvings by which the largest share of a step that keeps a limit is found.
const HALVINGS: u8 = 10;
/// How far the eye stays from every drawn face.
const WALL_M: f32 = 0.3;
/// How near it squeezes past a face rather than pass through one.
const SQUEEZE_M: f32 = 0.05;
/// A way is tried at points this far apart, and closer together where a short step ends.
const TRIED_EVERY_M: f32 = 0.25;
const TRIED_FINELY_EVERY_M: f32 = 0.05;
const TRIED_FINELY_FOR_M: f32 = 0.4;
/// A way over the top goes this far over the highest face, found at points this far apart.
const OVER_THE_TOP_M: f32 = 1.0;
const TOPS_EVERY_M: f32 = 1.0;
/// How far to the sides of its middle a way is bent to get past what is in it.
const BESIDE_M: [f32; 4] = [0.5, 1.0, 2.0, 4.0];
/// A point this near the start of a way is not one to head for.
const SAME_PLACE_M: f32 = 0.001;
/// A wanted place too near a face is pushed off it so often, this far past `WALL_M`, and then
/// raised in steps.
const PUSHES: u8 = 4;
const PUSHED_PAST_M: f32 = 0.01;
const RISE_M: f32 = 0.25;
/// A frame is logged when it takes this much longer than the worst before it.
const WORSE_BY: f32 = 1.25;

/// Whether the table's roof boxes hold the eye: from 40 m out, and until the city's walls are read.
pub(crate) fn roof_boxes_hold(distance_m: f32, sight: &Sightline) -> bool {
    distance_m >= ROOFS_ONLY_ZOOM_M || !sight.is_read()
}

/// The furthest the eye moves in a frame of `seconds`, `asked_m` being how far the player's own
/// pan, turn or zoom moved the orbit.
fn step_limit_m(asked_m: f32, distance_m: f32, seconds: f32) -> f32 {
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

impl Pose {
    fn view(self) -> Vec3 {
        self.target - self.eye
    }

    /// The angle the view turns from `earlier` to this.
    fn turn_from(self, earlier: Self) -> f32 {
        angle(earlier.view(), self.view())
    }

    fn lerp(self, to: Self, share: f32) -> Self {
        Self {
            eye: self.eye.lerp(to.eye, share),
            target: self.target.lerp(to.target, share),
        }
    }
}

/// The angle between two directions, exact also where it is small.
fn angle(a: Vec3, b: Vec3) -> f32 {
    a.cross(b).length().atan2(a.dot(b))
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
    /// The open way the eye is on. It is kept while the wanted place stands: found anew from
    /// further along, it may look shut between the points tried, and the eye would go back.
    way: Option<Way>,
}

/// What `gt_camera` made of this frame.
#[derive(Clone, Copy)]
struct Frame {
    distance_m: f32,
    seconds: f32,
    reduced_motion: bool,
    /// The eye on its orbit, before any floor lifted it.
    orbit: Pose,
    placed: Pose,
}

impl Frame {
    /// The share of the rest of its way the eye goes this frame: all of it with Reduce Motion.
    fn share(self, coming_in: bool) -> f32 {
        if self.reduced_motion {
            return 1.0;
        }
        let rate = if coming_in {
            PULL_IN_RATE
        } else {
            LET_OUT_RATE
        };
        eased_share(rate, self.seconds)
    }
}

/// What the player's own pan, turn and zoom moved the orbit since the last frame. The focus easing
/// to the height of the ground is not theirs.
#[derive(Clone, Copy)]
struct Movement {
    pan: Vec3,
    eye_m: f32,
    turn: f32,
}

impl Movement {
    fn between(last: Pose, now: Pose) -> Self {
        let focus = now.target - last.target;
        Self {
            pan: focus.with_y(0.0),
            eye_m: (now.eye - Vec3::Y * focus.y).distance(last.eye),
            turn: now.turn_from(last),
        }
    }
}

/// A way for the eye: the stops on it in order, the last where it ends and repeated to fill.
#[derive(Clone, Copy, Debug)]
struct Way {
    stops: [Vec3; 4],
    /// Whether no face stands in it.
    open: bool,
}

impl Way {
    /// By way of `stops`, at least one and at most four.
    fn by(stops: &[Vec3], open: bool) -> Self {
        let end = stops[stops.len() - 1];
        Self {
            stops: std::array::from_fn(|stop| stops.get(stop).copied().unwrap_or(end)),
            open,
        }
    }

    fn end(self) -> Vec3 {
        self.stops[3]
    }

    /// What is left of it for an eye at `at`.
    fn past(mut self, at: Vec3) -> Self {
        let end = self.end();
        while self.stops[0] != end && at.distance(self.stops[0]) <= SAME_PLACE_M {
            self.stops.rotate_left(1);
            self.stops[3] = end;
        }
        self
    }

    fn length_m(self, from: Vec3) -> f32 {
        let starts = std::iter::once(from).chain(self.stops);
        starts.zip(self.stops).map(|(a, b)| a.distance(b)).sum()
    }

    /// Where `step_m` toward the next stop leads: onto it, never past it, so that no corner is
    /// cut.
    fn after(self, from: Vec3, step_m: f32) -> Vec3 {
        let next = self.stops[0];
        if from.distance(next) <= step_m + ARRIVED_M {
            next
        } else {
            from + (next - from).clamp_length_max(step_m)
        }
    }
}

/// A frame's step of the eye, before the view's turn is limited.
#[derive(Clone, Copy)]
struct Step {
    stepped: Pose,
    /// The step straight up instead, always out of doors.
    climbed: Pose,
    way: Way,
    /// Whether `stepped` follows `way`.
    on_the_way: bool,
    /// How far the way was to stay from every face.
    room_m: f32,
}

impl Step {
    /// The way an eye that takes `stepped` is still on.
    fn kept_way(self) -> Option<Way> {
        (self.on_the_way && self.way.open).then_some(self.way)
    }
}

/// The city as the eye meets it.
#[derive(Clone, Copy)]
struct City<'a> {
    table: &'a TableLayout,
    sight: &'a Sightline,
}

impl City<'_> {
    /// What the eye shows this frame, `last` being what it showed before, and the way it is on.
    fn shown_after(self, last: Option<Held>, frame: Frame) -> (Pose, Option<Way>) {
        let wanted = self.wanted(frame);
        // Walls just read may find the eye indoors: that is left at once, like a cut.
        let Some(last) = last.filter(|last| self.roof_over(last.shown.eye).is_none()) else {
            return (wanted, None);
        };
        let undisturbed = frame.distance_m >= ROOFS_ONLY_ZOOM_M && wanted == frame.placed;
        if undisturbed && last.own {
            return (wanted, None);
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
    /// in front of the first face from there, over the ground, out of doors and clear of walls.
    fn close_view(self, orbit: Pose) -> Pose {
        let focus = orbit.target;
        let roof_m = self.roof_over(focus + Vec3::Y * HEADROOM_M);
        let rise_m = roof_m.map_or(0.0, |roof_m| roof_m - focus.y);
        let target = focus + Vec3::Y * rise_m;
        let from = self.sight_start(target);
        let raised = orbit.eye + Vec3::Y * rise_m;
        let clear = self.sight.clear_share(from, raised);
        let in_front = if clear < 1.0 {
            from.lerp(raised, clear)
        } else {
            raised
        };
        Pose {
            eye: self.clear_of_walls(self.on_the_ground(in_front)),
            target,
        }
    }

    /// Where the line of sight to the eye starts: over the target, and over the street there.
    fn sight_start(self, target: Vec3) -> Vec3 {
        let street_m = self.table.ground_height_m([target.x, target.z]);
        target.with_y(target.y.max(street_m) + SIGHT_LIFT_M)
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

    /// `at` out of doors and `WALL_M` from every face: pushed off the nearest one, and raised out
    /// of a gap too narrow to stand in.
    fn clear_of_walls(self, at: Vec3) -> Vec3 {
        let mut at = self.out_of_doors(at);
        for _ in 0..PUSHES {
            let Some(face) = self.sight.nearest_face(at, WALL_M) else {
                break;
            };
            let away = (at - face).try_normalize().unwrap_or(Vec3::Y);
            at = face + away * (WALL_M + PUSHED_PAST_M);
        }
        while self.roof_over(at).is_some() || self.sight.nearest_face(at, WALL_M).is_some() {
            at.y += RISE_M;
        }
        at
    }

    fn clearance(self, at: Vec3) -> f32 {
        self.sight.clearance(at, WALL_M)
    }

    /// `last` a frame on toward `wanted`, within the limits on its step and on the view's turn.
    fn a_step_toward(self, wanted: Pose, last: Held, frame: Frame) -> (Pose, Option<Way>) {
        let moved = Movement::between(last.orbit, frame.orbit);
        let step = self.step_along(wanted, last, moved, frame);
        let allowed = moved.turn + TURN_RATE * frame.seconds;
        self.turned_within(step, last.shown, moved.pan, allowed)
    }

    fn step_along(self, wanted: Pose, last: Held, moved: Movement, frame: Frame) -> Step {
        let coming_in =
            wanted.eye.distance(wanted.target) < last.shown.eye.distance(last.shown.target);
        let share = frame.share(coming_in);
        let limit_m = |asked_m| step_limit_m(asked_m, frame.distance_m, frame.seconds);
        let panned_m = moved.pan.length();
        let target = toward(
            last.shown.target,
            wanted.target,
            panned_m,
            limit_m(panned_m),
            share,
        );
        let from = last.shown.eye;
        let room_m = WALL_M
            .min(self.clearance(from))
            .min(self.clearance(wanted.eye));
        let way = match last.way.filter(|way| way.end() == wanted.eye) {
            Some(kept) => kept.past(from),
            None => self.way(from, wanted.eye, self.sight_start(wanted.target), room_m),
        };
        let step_m = step_length_m(way.length_m(from), moved.eye_m, limit_m(moved.eye_m), share);
        let climbed = Pose {
            eye: from + Vec3::Y * step_m,
            target,
        };
        let along_the_way = way.after(from, step_m);
        let on_the_way = self.roof_over(along_the_way).is_none();
        let stepped = if on_the_way {
            Pose {
                eye: along_the_way,
                target,
            }
        } else {
            climbed
        };
        Step {
            stepped,
            climbed,
            way,
            on_the_way,
            room_m,
        }
    }

    /// `step` from `shown`, as far as the view may turn this frame, and the way the eye is then
    /// still on.
    fn turned_within(
        self,
        step: Step,
        shown: Pose,
        pan: Vec3,
        allowed: f32,
    ) -> (Pose, Option<Way>) {
        if step.stepped.turn_from(shown) <= allowed {
            return (step.stepped, step.kept_way());
        }
        let slowed = turned_no_further(shown, step.stepped, allowed);
        if let Some(carried) = self.carried_nearer(step, shown, slowed, pan, allowed) {
            return (carried, None);
        }
        if self.roof_over(slowed.eye).is_some() {
            (turned_no_further(shown, step.climbed, allowed), None)
        } else {
            (slowed, step.kept_way())
        }
    }

    /// While the player pans: the step carried by the whole pan, where that is open and comes no
    /// further from it than `slowed` does.
    fn carried_nearer(
        self,
        step: Step,
        shown: Pose,
        slowed: Pose,
        pan: Vec3,
        allowed: f32,
    ) -> Option<Pose> {
        if !step.way.open || pan == Vec3::ZERO {
            return None;
        }
        let to = step.stepped;
        self.carried_by_the_pan(shown, to, pan, allowed, step.room_m)
            .filter(|carried| carried.eye.distance(to.eye) <= slowed.eye.distance(to.eye))
    }

    /// `shown` moved by the whole of the player's pan, and with as much of the rest of the way to
    /// `to` as the turn allows: none where that is not open.
    fn carried_by_the_pan(
        self,
        shown: Pose,
        to: Pose,
        pan: Vec3,
        allowed: f32,
        room_m: f32,
    ) -> Option<Pose> {
        let panned = Pose {
            eye: shown.eye + pan,
            target: shown.target + pan,
        };
        let holds = |pose: Pose| {
            pose.turn_from(shown) <= allowed && self.is_open(shown.eye, pose.eye, room_m)
        };
        let carried = panned.lerp(to, largest_share(|share| holds(panned.lerp(to, share))));
        holds(carried).then_some(carried)
    }

    /// The first way from `from` to `to` that is open from end to end, `room_m` from every face.
    /// Failing that it squeezes past them, and failing that too it goes straight through.
    fn way(self, from: Vec3, to: Vec3, sight_start: Vec3, room_m: f32) -> Way {
        [room_m, room_m.min(SQUEEZE_M)]
            .into_iter()
            .find_map(|room_m| self.open_way(from, to, sight_start, room_m))
            .unwrap_or_else(|| Way::by(&[to], false))
    }

    /// Straight; over the top; over the top to where the target is seen from, and out along its
    /// line of sight; or bent past a point beside the middle.
    fn open_way(self, from: Vec3, to: Vec3, sight_start: Vec3, room_m: f32) -> Option<Way> {
        let along = |points: &[Vec3]| self.way_along(from, points, room_m);
        along(&[to])
            .or_else(|| along(&self.over_the_top(from, &[to])))
            .or_else(|| along(&self.over_the_top(from, &[sight_start, to])))
            .or_else(|| beside(from.midpoint(to)).find_map(|bend| along(&[bend, to])))
    }

    /// The way from `from` through `points`, none where a leg of it is not open.
    fn way_along(self, from: Vec3, points: &[Vec3], room_m: f32) -> Option<Way> {
        let mut at = from;
        for &point in points {
            if !self.is_open(at, point, room_m) {
                return None;
            }
            at = point;
        }
        Some(Way::by(points, true).past(from))
    }

    /// Whether the eye may go straight from `from` to `to`: through no face, into no building and
    /// nowhere nearer than `room_m` to a face.
    fn is_open(self, from: Vec3, to: Vec3, room_m: f32) -> bool {
        if self.sight.crosses(from, to) {
            return false;
        }
        let length_m = from.distance(to);
        let mut tried_m = 0.0;
        while tried_m < length_m {
            let next_m = if tried_m < TRIED_FINELY_FOR_M {
                TRIED_FINELY_EVERY_M
            } else {
                TRIED_EVERY_M
            };
            tried_m = length_m.min(tried_m + next_m);
            let at = from.lerp(to, tried_m / length_m);
            if self.roof_over(at).is_some() || self.clearance(at) < room_m {
                return false;
            }
        }
        true
    }

    /// Up from `from`, across over everything to the first of `stops`, down to it and on.
    fn over_the_top(self, from: Vec3, stops: &[Vec3]) -> Vec<Vec3> {
        let first = stops[0];
        let top_m = self.top_between(from, first);
        [from.with_y(top_m), first.with_y(top_m)]
            .into_iter()
            .chain(stops.iter().copied())
            .collect()
    }

    /// `OVER_THE_TOP_M` over the highest face between `from` and `to`, and no lower than either.
    fn top_between(self, from: Vec3, to: Vec3) -> f32 {
        let low_m = from.y.min(to.y);
        let level = (to - from).with_y(0.0);
        let paces = (level.length() / TOPS_EVERY_M).ceil().max(1.0) as u16;
        (0..=paces)
            .filter_map(|pace| {
                let share = f32::from(pace) / f32::from(paces);
                self.sight.top_above((from + level * share).with_y(low_m))
            })
            .fold(from.y.max(to.y), |top_m, face_m| {
                top_m.max(face_m + OVER_THE_TOP_M)
            })
    }
}

/// Points to the six sides of `middle`, the nearest first.
fn beside(middle: Vec3) -> impl Iterator<Item = Vec3> {
    let sides = [
        Vec3::Y,
        Vec3::NEG_Y,
        Vec3::X,
        Vec3::NEG_X,
        Vec3::Z,
        Vec3::NEG_Z,
    ];
    BESIDE_M
        .into_iter()
        .flat_map(move |by_m| sides.map(|side| middle + side * by_m))
}

/// The largest share, to a thousandth, that `holds` for, 0 where none that was tried does.
fn largest_share(holds: impl Fn(f32) -> bool) -> f32 {
    let (mut held, mut broke) = (0.0, 1.0);
    for _ in 0..HALVINGS {
        let share = f32::midpoint(held, broke);
        if holds(share) {
            held = share;
        } else {
            broke = share;
        }
    }
    held
}

/// `to`, or as far toward it from `shown` as turns the view no more than `allowed`.
fn turned_no_further(shown: Pose, to: Pose, allowed: f32) -> Pose {
    if to.turn_from(shown) <= allowed {
        return to;
    }
    shown.lerp(
        to,
        largest_share(|share| shown.lerp(to, share).turn_from(shown) <= allowed),
    )
}

/// How far the eye goes of the `gap_m` before it: all of what the player asked for and a share of
/// the rest, no further than `limit_m`.
fn step_length_m(gap_m: f32, asked_m: f32, limit_m: f32, share: f32) -> f32 {
    (asked_m + (gap_m - asked_m).max(0.0) * share).min(limit_m)
}

/// `from` a frame on toward `to`.
fn toward(from: Vec3, to: Vec3, asked_m: f32, limit_m: f32, share: f32) -> Vec3 {
    let gap_m = from.distance(to);
    let step_m = step_length_m(gap_m, asked_m, limit_m, share);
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
    let seconds = time.delta_secs();
    let reduced_motion = reduced.is_some_and(|reduced| reduced.on());
    let city = City {
        table: &look.table,
        sight: &sight,
    };
    for (camera, view, mut held, mut transform) in &mut cameras {
        let focus = Vec3::from_array(view.focus());
        let frame = Frame {
            distance_m: camera.0.distance,
            seconds,
            reduced_motion,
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
        let (shown, way) = city.shown_after(held.0, frame);
        if let Some(started) = started {
            report_the_slowest(&mut worst_ms, started, shown.eye);
        }
        held.0 = Some(Held {
            shown,
            orbit: frame.orbit,
            own: shown == frame.placed,
            way,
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

/// What the tests of the held eye and of the installed city share.
#[cfg(test)]
pub(crate) mod testing {
    use super::*;
    use crate::camera::tests::placed_eye;

    /// The room a measured step and turn are given for rounding.
    const STEP_SLACK_M: f32 = 0.001;
    const TURN_SLACK: f32 = 0.002;

    /// Where a view looks: the ground under its focus, and how it orbits it. At yaw 0 the eye is
    /// south of its focus, toward larger z.
    #[derive(Clone, Copy, Debug)]
    pub(crate) struct View {
        pub(crate) at_m: [f32; 2],
        pub(crate) distance_m: f32,
        pub(crate) yaw: f32,
        pub(crate) pitch_deg: f32,
    }

    /// Looks, and gives the eye as placed a frame later.
    pub(crate) fn look(app: &mut App, view: View) -> Vec3 {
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

    /// `look` after a cut, which lands at once where the view wants the eye.
    pub(crate) fn cut_to(app: &mut App, view: View) -> Vec3 {
        let world = app.world_mut();
        for mut held in world.query::<&mut HeldEye>().iter_mut(world) {
            *held = HeldEye::default();
        }
        look(app, view)
    }

    /// `gt_camera`'s eye on its orbit, and the focus.
    fn orbit(app: &mut App) -> (Vec3, Vec3) {
        let world = app.world_mut();
        let view = world.query::<&OrbitView>().single(world).unwrap();
        (Vec3::from_array(view.eye()), Vec3::from_array(view.focus()))
    }

    pub(crate) fn orbit_eye(app: &mut App) -> Vec3 {
        orbit(app).0
    }

    /// The way the picture looks.
    fn facing(app: &mut App) -> Vec3 {
        let world = app.world_mut();
        let mut cameras = world.query_filtered::<&Transform, With<OrbitCamera>>();
        *cameras.single(world).unwrap().forward()
    }

    /// What one frame did to the picture, and the most it may have.
    pub(crate) struct Stepped {
        pub(crate) from: Vec3,
        pub(crate) eye: Vec3,
        pub(crate) view: View,
        limit_m: f32,
        turned: f32,
        turn_limit: f32,
    }

    impl Stepped {
        /// The eye's step, where it is over its limit.
        pub(crate) fn jump(&self) -> Option<String> {
            let moved_m = self.eye.distance(self.from);
            (moved_m > self.limit_m).then(|| {
                format!(
                    "{moved_m} m over {} m: {} to {} at {:?}",
                    self.limit_m, self.from, self.eye, self.view
                )
            })
        }

        /// The turn of the picture, where it is over its limit.
        pub(crate) fn swing(&self) -> Option<String> {
            (self.turned > self.turn_limit).then(|| {
                format!(
                    "turned {:.2} over {:.2} degrees: {} to {} at {:?}",
                    self.turned.to_degrees(),
                    self.turn_limit.to_degrees(),
                    self.from,
                    self.eye,
                    self.view
                )
            })
        }
    }

    /// `look`, measuring the step and the turn against what the player's pan, turn and zoom moved.
    pub(crate) fn step(app: &mut App, view: View) -> Stepped {
        let from = placed_eye(app);
        let faced = facing(app);
        let (was_eye, was_focus) = orbit(app);
        let eye = look(app, view);
        let (now_eye, now_focus) = orbit(app);
        let lift = Vec3::Y * (now_focus.y - was_focus.y);
        let asked_m = (now_eye - lift).distance(was_eye);
        let own_turn = (was_focus - was_eye).angle_between(now_focus - now_eye);
        let seconds = app.world().resource::<Time>().delta_secs();
        Stepped {
            from,
            eye,
            view,
            limit_m: step_limit_m(asked_m, view.distance_m, seconds) + ARRIVED_M + STEP_SLACK_M,
            turned: faced.angle_between(facing(app)),
            turn_limit: own_turn + TURN_RATE * seconds + TURN_SLACK,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{f32::consts::FRAC_PI_2, time::Duration};

    use bevy::{time::TimeUpdateStrategy, transform::TransformSystems};
    use gt_settings::Dialog;

    use super::{
        testing::{View, cut_to, look, orbit_eye, step},
        *,
    };
    use crate::{
        camera::{
            PITCH_DEG,
            tests::{home_app, home_app_at_a_jump, placed_eye},
        },
        home::layout::{Place, builtin_table},
        tests::Scratch,
    };

    const FRAME_RATES: [f32; 4] = [30.0, 60.0, 144.0, 240.0];
    /// Where most tests stand: open deck, far from every box.
    const OPEN_DECK_M: [f32; 2] = [0.0, 300.0];
    /// A pillar 2 m south of `OPEN_DECK_M`.
    const PILLAR_M: Block = ([-0.5, 1_600.0, 302.0], [0.5, 1_610.0, 303.0]);
    /// Inside the Weigh House's box on the Table.
    const HOUSE_CENTRE_M: [f32; 2] = [40.0, -60.0];
    /// The ground 13 m up, east of the middle line of `home_app_at_a_jump`.
    const TERRACE_M: Block = ([0.0, 1_600.0, 190.0], [20.0, 1_613.0, 210.0]);
    /// A thin wall from the deck up to 3 m, running south from over `OPEN_DECK_M`.
    const PANEL_M: Block = ([-0.1, 1_600.0, 299.0], [0.1, 1_603.0, 307.0]);

    /// A solid box from its low to its high corner.
    type Block = ([f32; 3], [f32; 3]);

    fn holds(block: Block, at: Vec3) -> bool {
        at.cmpgt(Vec3::from(block.0)).all() && at.cmplt(Vec3::from(block.1)).all()
    }

    /// Home with the eye moving softly, at `rate` frames a second.
    fn home_app_at_rate(scratch: &Scratch, rate: f32) -> App {
        let mut app = home_app(scratch);
        set_frames(&mut app, rate);
        app
    }

    fn easing_home_app(scratch: &Scratch) -> App {
        home_app_at_rate(scratch, 60.0)
    }

    fn set_frames(app: &mut App, rate: f32) {
        let frame = Duration::from_secs_f32(1.0 / rate);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(frame));
        set_reduce_motion(app, false);
    }

    fn set_reduce_motion(app: &mut App, on: bool) {
        app.insert_resource(ReduceMotion {
            setting: on,
            forced: false,
        });
    }

    /// The city read as these solid boxes.
    fn read_walls(app: &mut App, blocks: &[Block]) {
        app.insert_resource(Sightline::of_boxes(blocks));
    }

    fn view_of_the_deck(at_m: [f32; 2], distance_m: f32, pitch_deg: f32) -> View {
        View {
            at_m,
            distance_m,
            yaw: 0.0,
            pitch_deg,
        }
    }

    /// `look` for 4 seconds of 60 frames, long enough for an easing eye to arrive.
    fn wait_at(app: &mut App, view: View) -> Vec3 {
        for _ in 0..240 {
            look(app, view);
        }
        placed_eye(app)
    }

    /// `look`, asserting the eye moved no further than one step and the picture turned no faster
    /// than it may.
    fn step_to(app: &mut App, view: View) -> Vec3 {
        let stepped = step(app, view);
        assert_eq!((stepped.jump(), stepped.swing()), (None, None));
        stepped.eye
    }

    /// Zooms from `view` to `to_m`, as evenly as a slow wheel, in soft steps.
    fn zoom_to(app: &mut App, mut view: View, to_m: f32, mut check: impl FnMut(Vec3)) {
        cut_to(app, view);
        while view.distance_m > to_m {
            view.distance_m = (view.distance_m * 0.99).max(to_m);
            check(step_to(app, view));
        }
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
        let mut app = home_app(&scratch);
        read_walls(&mut app, &[]);
        let view = view_of_the_deck(weigh_house_centre_m(), 5.0, PITCH_DEG);
        let eye = cut_to(&mut app, view);
        assert_eq!(eye, orbit_eye(&mut app));
    }

    #[test]
    fn until_the_walls_are_read_the_roof_boxes_keep_holding_the_eye() {
        let scratch = Scratch::new("held-eye-unread");
        let mut app = home_app(&scratch);
        let table = builtin_table();
        let weigh_house = table.place_box(Place::WeighHouse);
        let roof_m = (table.deck.top_alt_m + weigh_house.size_m[2]) as f32;
        let view = view_of_the_deck(weigh_house_centre_m(), 5.0, PITCH_DEG);
        let eye = cut_to(&mut app, view);
        assert!(eye.y >= roof_m + 2.0, "{eye} over {roof_m}");
    }

    #[test]
    fn walls_read_while_close_take_the_eye_over_softly() {
        let scratch = Scratch::new("held-eye-take-over");
        let mut app = easing_home_app(&scratch);
        let view = view_of_the_deck(weigh_house_centre_m(), 5.0, PITCH_DEG);
        cut_to(&mut app, view);
        read_walls(&mut app, &[]);
        for _ in 0..240 {
            step_to(&mut app, view);
        }
        assert_eq!(placed_eye(&mut app), orbit_eye(&mut app));
    }

    #[test]
    fn the_eye_comes_in_front_of_a_pillar_that_would_hide_the_focus() {
        let scratch = Scratch::new("held-eye-pillar");
        let mut app = home_app(&scratch);
        read_walls(&mut app, &[PILLAR_M]);
        let eye = cut_to(&mut app, view_of_the_deck(OPEN_DECK_M, 5.0, 12.0));
        assert!((301.0..=301.51).contains(&eye.z), "{eye}");
    }

    #[test]
    fn a_narrow_street_leaves_the_eye_along_it_and_holds_it_across() {
        let scratch = Scratch::new("held-eye-street");
        let mut app = home_app(&scratch);
        let sides = [-3.0, 2.0].map(|west| ([west, 1_600.0, 290.0], [west + 1.0, 1_610.0, 320.0]));
        read_walls(&mut app, &sides);
        let along = view_of_the_deck(OPEN_DECK_M, 5.0, 12.0);
        let eye = cut_to(&mut app, along);
        assert_eq!(eye, orbit_eye(&mut app));
        let across = View {
            yaw: FRAC_PI_2,
            ..along
        };
        let eye = cut_to(&mut app, across);
        assert!((1.0..=1.51).contains(&eye.x), "{eye}");
    }

    #[test]
    fn the_eye_looks_under_an_arch_and_stays_below_it_from_above() {
        let scratch = Scratch::new("held-eye-arch");
        let mut app = home_app(&scratch);
        read_walls(&mut app, &[([-3.0, 1_603.0, 301.0], [3.0, 1_604.0, 303.0])]);
        let low = cut_to(&mut app, view_of_the_deck(OPEN_DECK_M, 5.0, 12.0));
        assert_eq!(low, orbit_eye(&mut app));
        let high = cut_to(&mut app, view_of_the_deck(OPEN_DECK_M, 5.0, PITCH_DEG));
        assert!(high.y <= 1_602.51, "{high}");
    }

    #[test]
    fn the_eye_stays_in_front_of_stairs_that_rise_behind_the_focus() {
        let scratch = Scratch::new("held-eye-stairs");
        let mut app = home_app(&scratch);
        let steps = [1.0, 2.0, 3.0, 4.0, 5.0].map(|step: f32| {
            let near_z = 300.0 + step;
            let top = 1_600.0 + 0.8 * step;
            ([-3.0, 1_600.0, near_z], [3.0, top, near_z + 1.0])
        });
        read_walls(&mut app, &steps);
        let eye = cut_to(&mut app, view_of_the_deck(OPEN_DECK_M, 5.0, 12.0));
        assert!(eye.z <= 301.51, "{eye}");
    }

    #[test]
    fn a_slow_zoom_from_60_to_5_m_past_a_pillar_never_jumps() {
        let scratch = Scratch::new("held-eye-zoom");
        let mut app = easing_home_app(&scratch);
        read_walls(&mut app, &[PILLAR_M]);
        let view = view_of_the_deck(OPEN_DECK_M, 60.0, 12.0);
        zoom_to(&mut app, view, 5.0, |_| {});
        let eye = wait_at(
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
        let view = view_of_the_deck(HOUSE_CENTRE_M, 60.0, PITCH_DEG);
        zoom_to(&mut app, view, 5.0, |eye| {
            assert_outside_the_house(eye, 9.0)
        });
        let eye = wait_at(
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
                cut_to(&mut app, view(into[0]));
                for &x in into.iter().chain(into.iter().rev()) {
                    assert_outside_the_house(step_to(&mut app, view(x)), height_m);
                }
            }
        }
    }

    /// A building 20 m high and 16 m deep, 4 m from the focus on the eye's side.
    const BEHIND_M: Block = ([32.0, 1_600.0, -76.0], [48.0, 1_620.0, -60.0]);

    #[test]
    fn between_30_and_40_m_a_building_behind_the_focus_never_takes_the_eye_in() {
        let scratch = Scratch::new("held-eye-behind");
        let mut app = home_app(&scratch);
        read_walls(&mut app, &[BEHIND_M]);
        for distance_m in [38.0, 36.0, 33.3, 31.0] {
            for pitch_deg in [35.0, 45.0, PITCH_DEG, 75.0] {
                let view = view_of_the_deck([40.0, -80.0], distance_m, pitch_deg);
                let eye = cut_to(&mut app, view);
                assert!(!holds(BEHIND_M, eye), "{distance_m} m {pitch_deg}: {eye}");
            }
        }
    }

    #[test]
    fn zooming_toward_a_building_behind_the_focus_passes_over_it() {
        let scratch = Scratch::new("held-eye-behind-zoom");
        let mut app = easing_home_app(&scratch);
        read_walls(&mut app, &[BEHIND_M]);
        let view = view_of_the_deck([40.0, -80.0], 41.1, PITCH_DEG);
        zoom_to(&mut app, view, 31.0, |eye| {
            assert!(!holds(BEHIND_M, eye), "{eye}");
        });
    }

    #[test]
    fn an_eye_that_would_look_in_through_an_opening_stands_over_the_roof() {
        let scratch = Scratch::new("held-eye-opening");
        let mut app = home_app(&scratch);
        let [west, east, _north, south, roof] = house(9.0);
        read_walls(&mut app, &[west, east, south, roof]);
        let view = view_of_the_deck([40.0, -68.0], 10.0, 12.0);
        let eye = cut_to(&mut app, view);
        assert_outside_the_house(eye, 9.0);
        assert!((eye.y - (1_609.0 + CLEARANCE_M)).abs() < 0.01, "{eye}");
    }

    #[test]
    fn the_close_home_eye_never_goes_under_the_drawn_ground() {
        let scratch = Scratch::new("held-eye-ground");
        let mut app = home_app_at_a_jump(&scratch);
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
                        let eye = cut_to(&mut app, view);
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
            set_frames(&mut app, 60.0);
            read_walls(&mut app, &[TERRACE_M]);
            let view = |x: f32| View {
                at_m: [x, 200.0],
                distance_m: 5.0,
                yaw,
                pitch_deg: 45.0,
            };
            cut_to(&mut app, view(walk[0]));
            for &x in &walk {
                let eye = step_to(&mut app, view(x));
                assert!(!holds(TERRACE_M, eye), "{name} at {x}: {eye}");
            }
        }
    }

    #[test]
    fn the_way_onto_higher_ground_climbs_before_it_moves_level() {
        let table = builtin_table();
        let sight = Sightline::of_boxes(&[TERRACE_M]);
        let city = City {
            table: &table,
            sight: &sight,
        };
        let from = Vec3::new(-0.5, 1_610.0, 200.0);
        let to = Vec3::new(0.5, 1_613.6, 200.0);
        let way = city.way(from, to, to, WALL_M);
        assert!(way.open);
        assert_eq!(way.stops[0].xz(), from.xz(), "{way:?}");
        assert!(way.stops[0].y >= 1_613.0 + WALL_M, "{way:?}");
    }

    #[test]
    fn a_step_lands_on_a_corner_of_the_way_rather_than_cut_it() {
        let corner = Vec3::Y;
        let way = Way::by(&[corner, Vec3::new(1.0, 1.0, 0.0)], true);
        assert_eq!(way.after(Vec3::ZERO, 10.0), corner);
        assert_eq!(way.past(corner).after(corner, 10.0), way.end());
    }

    #[test]
    fn the_eye_goes_round_a_wall_it_finds_in_its_way() {
        let scratch = Scratch::new("held-eye-panel");
        let mut app = easing_home_app(&scratch);
        read_walls(&mut app, &[PANEL_M]);
        let sight = Sightline::of_boxes(&[PANEL_M]);
        let view = |x: f32| view_of_the_deck([x, 300.0], 5.0, 12.0);
        let mut last = cut_to(&mut app, view(-3.0));
        let across = (0..=72_u8).map(|step| view(-3.0 + f32::from(step) / 12.0));
        for next in across.chain([view(3.0); 240]) {
            let eye = step_to(&mut app, next);
            assert!(!sight.crosses(last, eye), "{last} to {eye}");
            last = eye;
        }
        assert_eq!(last, orbit_eye(&mut app));
    }

    #[test]
    fn the_eye_stands_clear_of_a_wall_that_runs_beside_its_line() {
        let scratch = Scratch::new("held-eye-beside");
        let mut app = home_app(&scratch);
        let wall = ([0.1, 1_600.0, 302.0], [1.1, 1_610.0, 310.0]);
        read_walls(&mut app, &[wall]);
        let eye = cut_to(&mut app, view_of_the_deck(OPEN_DECK_M, 5.0, 12.0));
        let sight = Sightline::of_boxes(&[wall]);
        assert_eq!(sight.nearest_face(eye, WALL_M - 0.001), None, "{eye}");
    }

    /// Pans 12 m at 5 m/s into a house and back out at `rate` frames a second, then waits.
    fn pan_into_a_house_and_back(app: &mut App, rate: f32) {
        let view = |x: f32| View {
            at_m: [x, HOUSE_CENTRE_M[1]],
            distance_m: 5.0,
            yaw: 0.0,
            pitch_deg: 35.0,
        };
        cut_to(app, view(28.0));
        let paces = (12.0 * rate / 5.0) as u16;
        let into = (0..=paces).map(|pace| 28.0 + 5.0 * f32::from(pace) / rate);
        let back = (0..=paces)
            .rev()
            .map(|pace| 28.0 + 5.0 * f32::from(pace) / rate);
        for x in into.chain(back) {
            assert_outside_the_house(step_to(app, view(x)), 9.0);
        }
        let waited = (4.0 * rate) as u16;
        for _ in 0..waited {
            step_to(app, view(28.0));
        }
        let shown = placed_eye(app);
        let wanted = cut_to(app, view(28.0));
        assert!(shown.distance(wanted) < ARRIVED_M, "{shown}, not {wanted}");
    }

    #[test]
    fn a_pan_past_a_house_keeps_the_step_and_turn_limits_at_any_frame_rate() {
        for rate in FRAME_RATES {
            let scratch = Scratch::new(&format!("held-eye-rate-{rate}"));
            let mut app = home_app_at_rate(&scratch, rate);
            read_walls(&mut app, &house(9.0));
            pan_into_a_house_and_back(&mut app, rate);
        }
    }

    #[test]
    fn with_reduce_motion_a_pan_keeps_the_step_and_turn_limits_too() {
        let scratch = Scratch::new("held-eye-reduced-pan");
        let mut app = easing_home_app(&scratch);
        set_reduce_motion(&mut app, true);
        read_walls(&mut app, &house(9.0));
        pan_into_a_house_and_back(&mut app, 60.0);
    }

    #[test]
    fn the_players_own_turn_is_not_slowed() {
        let scratch = Scratch::new("held-eye-own-turn");
        let mut app = easing_home_app(&scratch);
        read_walls(&mut app, &[]);
        let mut view = view_of_the_deck(OPEN_DECK_M, 5.0, 35.0);
        cut_to(&mut app, view);
        for _ in 0..60 {
            view.yaw += 3.0_f32.to_radians();
            let eye = look(&mut app, view);
            assert_eq!(eye, orbit_eye(&mut app));
        }
    }

    /// Home held in front of the pillar at 5 m.
    fn held_by_the_pillar(scratch: &Scratch) -> (App, View) {
        let mut app = easing_home_app(scratch);
        read_walls(&mut app, &[PILLAR_M]);
        let view = view_of_the_deck(OPEN_DECK_M, 5.0, 12.0);
        let eye = cut_to(&mut app, view);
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
    fn zooming_back_out_returns_softly_to_gt_cameras_eye_at_any_frame_rate() {
        for rate in [60.0, 144.0, 240.0] {
            let scratch = Scratch::new(&format!("held-eye-back-out-{rate}"));
            let (mut app, view) = held_by_the_pillar(&scratch);
            set_frames(&mut app, rate);
            let out = View {
                distance_m: 41.1,
                ..view
            };
            for _ in 0..(5.0 * rate) as u16 {
                step_to(&mut app, out);
            }
            assert_eq!(placed_eye(&mut app), orbit_eye(&mut app), "at {rate}");
        }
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
