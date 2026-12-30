//! The way under Rock City: from the hall in the street by the lift to the laboratory's passage,
//! through its lock and out on the terrace, and back.
//!
//! - **Nobody is set down anywhere.** The car takes 8 s for its 23 real metres. Whoever is in it
//!   stands on its floor, which is one of the [`MovingBox`]es, and goes along with that.
//! - **One pose.** The model's nodes and the solid boxes are placed from the same [`Pose`] in the
//!   same picture, before the walker's step.
//! - **Its clock** is the city's own. It stands still while a menu or a card holds the walk.
//! - **Only in a city made for it.** The model has to carry [`parts::MARKER`]. In every other city
//!   the parts stay as they are modelled, and this module gives the walk nothing.
//! - **`gt_*`.** None fits: `gt_collision` has the body and its steps, but no lift, no sliding door
//!   and nothing that carries a body.

mod lift;
mod parts;

use std::collections::BTreeSet;

use bevy::prelude::*;
use gt_collision::BodySize;

use super::{
    OnFoot, OnFootSystems,
    fixtures::{MovingBox, MovingSolids},
    people::People,
};
use crate::{
    AppState,
    home::{art::city, driver::HomeLook},
};
use lift::{DoorsForPassers, Landing, Lift, Seen};
use parts::{Part, Pose};

const OWNER: &str = "underside";
/// The approved motion of the lock's leaves.
const LOCK_S: f32 = 1.4;
/// How far a bystander reaches, as a share of their reach to a side: a dog is so much longer than wide.
const LONGEST: f32 = 2.;

/// What the city's model allows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Service {
    /// Not a city for it, or not known yet.
    #[default]
    None,
    /// The model has the marker but not all parts. The doors stay shut, or the shaft would be open.
    Shut,
    Runs,
}

#[derive(Resource)]
struct Underside {
    service: Service,
    lift: Lift,
    lock: DoorsForPassers,
    /// The walk's boxes are not yet those of a rest in this pose.
    boxes_are_old: bool,
}

impl Default for Underside {
    fn default() -> Self {
        Self {
            service: Service::None,
            lift: Lift::default(),
            lock: DoorsForPassers::shut(LOCK_S),
            boxes_are_old: true,
        }
    }
}

/// What all doors see in one picture.
struct Sight {
    lift: Seen,
    is_near_the_lock: bool,
}

impl Sight {
    /// Asks for each room whether some of the rider, or of anybody else, is in it.
    fn of(
        pose: &Pose,
        root: Vec3,
        has_rider: impl Fn(&MovingBox) -> bool,
        has_bystander: impl Fn(&MovingBox) -> bool,
    ) -> Self {
        let has_anybody = |room: &MovingBox| has_rider(room) || has_bystander(room);
        let doorway = |landing| parts::doorway(landing, root);
        let before = |landing| parts::before_the_doors(landing, root);
        let waits =
            |landing: &Landing| has_rider(&before(*landing)) || has_rider(&doorway(*landing));
        Self {
            lift: Seen {
                near: Landing::BOTH.map(|landing| has_anybody(&before(landing))),
                in_doorway: Landing::BOTH.map(|landing| has_anybody(&doorway(landing))),
                waits_at: Landing::BOTH.into_iter().find(waits),
                in_car: has_rider(&parts::inside_the_car(pose, root)),
            },
            is_near_the_lock: has_anybody(&parts::about_the_lock(root)),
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

    /// Goes on by `seconds`. Returns the boxes if they are other ones than in the picture before.
    fn step(&mut self, sight: &Sight, seconds: f32, root: Vec3) -> Option<Vec<MovingBox>> {
        let before = self.pose();
        self.lift.step(&sight.lift, seconds);
        self.lock.step(sight.is_near_the_lock, seconds);
        let now = self.pose();
        let moves = before != now;
        // One picture more after a stop, for a box at rest must say that it has no speed.
        let are_new = moves || self.boxes_are_old;
        self.boxes_are_old = moves;
        are_new.then(|| boxes(&before, &now, seconds, root))
    }
}

fn boxes(before: &Pose, now: &Pose, seconds: f32, root: Vec3) -> Vec<MovingBox> {
    let place = |shape: parts::Shape| {
        let moved = now.moved_in_the_city(shape.part) - before.moved_in_the_city(shape.part);
        MovingBox {
            placed: shape.placed(now, root),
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
        .add_systems(OnEnter(AppState::Home), start_anew)
        .add_systems(
            Update,
            (
                tag_the_parts,
                go_into_service.run_if(home_first_shows_the_city()),
                (run, place_the_parts)
                    .chain()
                    .run_if(|underside: Res<Underside>| underside.service != Service::None),
            )
                .chain()
                .in_set(OnFootSystems::Step)
                .before(super::step),
        );
}

/// Nobody walks when Home begins, so the car waits at the street again.
fn start_anew(mut underside: ResMut<Underside>) {
    *underside = Underside {
        service: underside.service,
        ..default()
    };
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

fn go_into_service(mut underside: ResMut<Underside>, nodes: Query<&Name, With<Moves>>) {
    let found: BTreeSet<&str> = nodes.iter().map(Name::as_str).collect();
    if !found.contains(parts::MARKER) {
        return;
    }
    let missing: Vec<&str> = parts::NODES
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| !found.contains(name))
        .collect();
    underside.service = if missing.is_empty() {
        info!("The way under the city: the lift is in service");
        Service::Runs
    } else {
        warn!("The way under the city stays shut, for the city lacks {missing:?}");
        Service::Shut
    };
}

fn run(
    walk: Option<Res<OnFoot>>,
    people: People,
    look: Res<HomeLook>,
    time: Res<Time<Virtual>>,
    mut underside: ResMut<Underside>,
    mut solids: ResMut<MovingSolids>,
) {
    let walk = walk.as_deref();
    let is_held = underside.service == Service::Shut || walk.is_some_and(|walk| !walk.active);
    let seconds = if is_held { 0. } else { time.delta_secs() };
    let root = Vec3::Y * look.table.root_height_m();
    let has_rider = |room: &MovingBox| walk.is_some_and(|walk| walk.is_in(room));
    let has_bystander = |room: &MovingBox| {
        people.iter().any(|(person, _, stands, visibility)| {
            let size = BodySize {
                radius_m: LONGEST * person.reach_m,
                height_m: person.height_m,
            };
            *visibility != Visibility::Hidden && touches(room, stands.translation, size)
        })
    };
    let sight = Sight::of(&underside.pose(), root, has_rider, has_bystander);
    if let Some(boxes) = underside.step(&sight, seconds, root) {
        solids.set(OWNER, boxes);
    }
}

fn touches(room: &MovingBox, feet: Vec3, size: BodySize) -> bool {
    room.is_beside(feet, size, 0.) && room.gap(feet.xz()).units < size.radius_m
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

#[cfg(test)]
mod tests;
