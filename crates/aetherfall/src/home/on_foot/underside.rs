//! The way under Rock City: from the hall in the street by the lift to the laboratory's passage,
//! through its lock and out on the terrace, and back.
//!
//! - **Nobody is set down anywhere.** The car takes 8 s for its 23 real metres. Whoever is in it
//!   stands on its floor, which is one of the [`MovingBox`]es, and goes along with that.
//! - **One pose.** The model's nodes and the solid boxes are placed from the same [`Pose`] in the
//!   same picture, before the walker's step.
//! - **Its clock** is the city's own. It stands still while a menu or a card holds the walk.
//! - **`gt_*`.** None fits: `gt_collision` has the body and its steps, but no lift, no sliding door
//!   and nothing that carries a body.
//!
//! The lift is not in service yet, see [`STONE_LEAVES_THE_PARTS_OUT`].

mod lift;
mod parts;

use std::collections::BTreeSet;

use bevy::prelude::*;

use super::{OnFoot, OnFootSystems, walker::Posture};
use crate::{
    AppState,
    home::{art::city, driver::HomeLook},
};
use lift::{DoorsForPassers, Landing, Lift};
use parts::{Part, Pose, Room};

/// The walking cells hold the car and every leaf where the model has them. Until the cells leave
/// them out, a moved one would still stop a body where it was, and the shaft would keep its floor.
/// Whoever leaves them out turns this on, and hands [`MovingBoxes`] to the walker and the eye.
const STONE_LEAVES_THE_PARTS_OUT: bool = false;

/// The approved motion of the lock's leaves.
const LOCK_S: f32 = 1.4;

/// A solid box that moves, in the world and in city units. The same as in the shared interface for
/// moving solids, which takes its place.
#[derive(Clone, Copy, Debug)]
#[allow(dead_code, reason = "the shared moving solids will read it")]
pub(super) struct MovingBox {
    pub(super) placed: Transform,
    pub(super) half: Vec3,
    pub(super) velocity: Vec3,
    pub(super) spin_rad_s: f32,
    pub(super) carries: bool,
}

/// The boxes of the car, the doors and the lock, as they are drawn in this picture.
#[derive(Resource, Default)]
pub(super) struct MovingBoxes(
    #[allow(dead_code, reason = "the shared moving solids will read it")] pub(super) Vec<MovingBox>,
);

#[derive(Resource)]
struct Underside {
    lift: Lift,
    lock: DoorsForPassers,
}

impl Default for Underside {
    fn default() -> Self {
        Self {
            lift: Lift::default(),
            lock: DoorsForPassers::shut(LOCK_S),
        }
    }
}

impl Underside {
    fn pose(&self) -> Pose {
        Pose {
            car_down: self.lift.share_down(),
            street_open: self.lift.open_share(Landing::Street),
            laboratory_open: self.lift.open_share(Landing::Laboratory),
            lock_open: self.lock.share(),
        }
    }

    /// Goes on by `seconds` with somebody in `room`, or with nobody, and returns the boxes.
    fn step(&mut self, room: Option<Room>, seconds: f32, root: Vec3) -> Vec<MovingBox> {
        let before = self.pose();
        let whereabouts = room.map_or(lift::Whereabouts::Away, |room| room.whereabouts(&before));
        self.lift.step(whereabouts, seconds);
        self.lock
            .step(room.is_some_and(|room| room.is_near_the_lock()), seconds);
        boxes(&before, &self.pose(), seconds, root)
    }
}

fn boxes(before: &Pose, now: &Pose, seconds: f32, root: Vec3) -> Vec<MovingBox> {
    let place = |shape: parts::Shape| {
        let placed = shape.placed(now, root);
        let moved = now.moved_in_the_city(shape.part) - before.moved_in_the_city(shape.part);
        MovingBox {
            placed,
            half: shape.half,
            velocity: if seconds > 0. {
                moved / seconds
            } else {
                Vec3::ZERO
            },
            spin_rad_s: 0.,
            carries: shape.carries,
        }
    };
    parts::shapes().map(place).collect()
}

/// A node of the city that moves, and its place in the model.
#[derive(Component)]
struct Moves {
    part: Part,
    from: Vec3,
}

pub(super) fn add(app: &mut App) {
    app.init_resource::<Underside>()
        .init_resource::<MovingBoxes>()
        .add_systems(
            Update,
            (
                tag_the_parts,
                run.run_if(any_with_component::<Moves>),
                place_the_parts,
                report_missing_parts.run_if(home_first_shows_the_city()),
            )
                .chain()
                .in_set(OnFootSystems::Step)
                .before(super::step)
                .run_if(|| STONE_LEAVES_THE_PARTS_OUT),
        );
}

/// True once. Bevy asks every condition of a system each frame, whatever its set says, so Home's state
/// belongs in here before `run_once` is used up.
fn home_first_shows_the_city() -> impl SystemCondition<()> {
    in_state(AppState::Home)
        .and_then(city::ready)
        .and_then(run_once)
}

/// A drawn piece is a child of its node and can carry the same name: only the node moves.
type NewNode = (Added<Name>, Without<Mesh3d>);

fn tag_the_parts(mut commands: Commands, nodes: Query<(Entity, &Name, &Transform), NewNode>) {
    for (entity, name, transform) in &nodes {
        if let Some(part) = parts::part_of(name) {
            commands.entity(entity).insert(Moves {
                part,
                from: transform.translation,
            });
        }
    }
}

fn run(
    walk: Option<Res<OnFoot>>,
    look: Res<HomeLook>,
    time: Res<Time<Virtual>>,
    mut underside: ResMut<Underside>,
    mut boxes: ResMut<MovingBoxes>,
) {
    let is_held = walk.as_ref().is_some_and(|walk| !walk.active);
    let seconds = if is_held { 0. } else { time.delta_secs() };
    let root = Vec3::Y * look.table.root_height_m();
    let room = walk.and_then(|walk| room_of(&walk, root));
    boxes.0 = underside.step(room, seconds, root);
}

fn room_of(walk: &OnFoot, root: Vec3) -> Option<Room> {
    let radius = walk.rules.body().radius_m;
    match walk.walker.posture {
        Posture::Lying(lying) => {
            Room::of_a_body(lying.posts().iter().map(|&post| post - root), radius)
        }
        _ => Room::of_a_body([walk.walker.feet - root], radius),
    }
}

fn place_the_parts(underside: Res<Underside>, mut nodes: Query<(&Moves, &mut Transform)>) {
    let pose = underside.pose();
    for (node, mut transform) in &mut nodes {
        let place = node.from + pose.moved_in_the_city(node.part);
        if transform.translation != place {
            transform.translation = place;
        }
    }
}

fn report_missing_parts(nodes: Query<&Name, With<Moves>>) {
    let found: BTreeSet<&str> = nodes.iter().map(Name::as_str).collect();
    let missing: Vec<&str> = parts::NODES
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| !found.contains(name))
        .collect();
    if missing.is_empty() {
        info!("The way under the city: the lift is in service");
    } else {
        warn!("The way under the city: not in the city: {missing:?}");
    }
}

#[cfg(test)]
mod tests;
