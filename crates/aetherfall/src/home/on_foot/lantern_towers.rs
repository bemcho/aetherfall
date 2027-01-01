//! The two lantern towers that the player can go up: in by the door at the foot, up the winding stair,
//! through the lamp ring and out on the terrace.
//!
//! - **One can look in.** Shut and seen from outside a tower is the city's own and nothing of its
//!   inside is drawn. Through an open door all of it is. While the player is in it, the eye stays
//!   behind them and the tower is cut open ([`pieces::Look`]).
//! - **The eye and the tower agree.** What the eye goes through is not drawn between it and the player.
//!   The floor under them stops it, and all of the tower does when it is as near as their own eyes. The
//!   tower closes only when nothing of it would stand between the two.
//! - **The far side of the outside stays**, and all of a storey that lies under the player, so the
//!   cut open tower stands in its pond. The lamp room over them is away.
//! - **The outside keeps its shadow** all the time, or the sun would shine on the stair.
//! - **The doors.** The one at the foot is a house door of the city and moves with those
//!   (`city_doors.rs`). The one to the terrace is here, with the edge that no fall goes over.
//! - **Only in a city made for it.** In every other city no node has the names, and this module gives
//!   the walk nothing.
//! - **`gt_*`.** None fits: the template opens no wall for a camera and has no sliding door.

mod lamps;
mod pieces;
mod terrace;
#[cfg(test)]
mod tests;

use bevy::{
    camera::{primitives::Aabb, visibility::VisibilitySystems},
    light::NotShadowCaster,
    prelude::*,
};
use gt_camera::OrbitCamera;

use super::{
    OnFoot, OnFootSystems,
    city_doors::CityDoors,
    eye,
    fixtures::{MovingBox, MovingSolids},
    shadow_keepers::ShadowKeepers,
};
use crate::home::driver::HomeLook;
use pieces::{FOOT_DOORS, Look, Part, Piece, Sight, is_inside};
use terrace::Terrace;

/// Each tower's middle at its sill, over the city's root, west and east.
const AXES: [Vec3; 2] = [Vec3::new(-36., 0., 250.), Vec3::new(41., 0., 249.)];
/// As the models are made.
const UNITS_PER_M: f32 = 3.;
const OWNERS: [&str; 2] = ["west lantern tower", "east lantern tower"];

/// Round all of a tower that could stop the eye, in real metres.
const AROUND_M: f32 = 3.2;
const TO_M: f32 = 15.;
/// An eye lower than this over the player's feet is stopped by the floor they stand on.
const OVER_THE_FLOOR_M: f32 = eye::BALL_M + 0.01;
/// How far the eye stands from somebody inside. As everywhere at the start, so it keeps its place.
const REACH_M: f32 = 5.;
/// Nearer than this it is the player's own eyes.
const OWN_EYES_M: f32 = 0.6;

#[derive(Default)]
struct Tower {
    /// The city has its pieces.
    is_there: bool,
    /// While it is cut open: how high the eye must be to pass through its walls, over the sill.
    cut_open_over_m: Option<f32>,
    terrace: Terrace,
}

#[derive(Resource, Default)]
pub(super) struct LanternTowers([Tower; 2]);

/// How the eye sees each tower in this picture.
#[derive(Resource, Default, PartialEq)]
struct Looks([Look; 2]);

/// A place in the world, in real metres about the axis of a tower.
fn about_the_axis(tower: usize, root_m: f32, at: Vec3) -> Vec3 {
    (at - AXES[tower] - Vec3::Y * root_m) / UNITS_PER_M
}

fn in_the_world(tower: usize, root_m: f32, at_m: Vec3) -> Vec3 {
    at_m * UNITS_PER_M + AXES[tower] + Vec3::Y * root_m
}

impl LanternTowers {
    /// The eye's farthest distance from somebody in a tower, in real metres.
    pub(super) fn reach_m(&self) -> Option<f32> {
        self.0
            .iter()
            .any(|tower| tower.cut_open_over_m.is_some())
            .then_some(REACH_M)
    }

    /// The share of the eye's way that is free if a cut open tower does not count. `way` is the share
    /// that is free among everything. An eye that ends as near as the player's own sees all of the tower
    /// and so is stopped by it.
    pub(super) fn way_through(
        &self,
        root_m: f32,
        [from, to]: [Vec3; 2],
        way: impl Fn(Vec3, Vec3) -> f32,
    ) -> f32 {
        let free = self.way_past_the_open_one(root_m, [from, to], &way);
        if free * from.distance(to) < OWN_EYES_M * UNITS_PER_M {
            return way(from, to);
        }
        free
    }

    fn way_past_the_open_one(
        &self,
        root_m: f32,
        [from, to]: [Vec3; 2],
        way: impl Fn(Vec3, Vec3) -> f32,
    ) -> f32 {
        let passes = self.0.iter().enumerate().find_map(|(tower, state)| {
            let ends = [from, to].map(|at| about_the_axis(tower, root_m, at));
            crossing(state.cut_open_over_m?, ends)
        });
        let Some([enters, leaves]) = passes else {
            return way(from, to);
        };
        if enters > 0. {
            let before = way(from, from.lerp(to, enters));
            if before < 1. {
                return before * enters;
            }
        }
        if leaves >= 1. {
            return 1.;
        }
        leaves + (1. - leaves) * way(from.lerp(to, leaves), to)
    }
}

/// The shares of a straight way at which it comes to a tower and leaves it, or sinks under `low_m`.
/// In real metres about the tower's axis.
fn crossing(low_m: f32, [from, to]: [Vec3; 2]) -> Option<[f32; 2]> {
    let along = to - from;
    let within = |from: f32, along: f32, low: f32, high: f32| {
        if along == 0. {
            return (low..=high).contains(&from).then_some([0., 1.]);
        }
        let [a, b] = [(low - from) / along, (high - from) / along];
        Some([a.min(b), a.max(b)])
    };
    let level = along.xz().length();
    let round = if level == 0. {
        (from.xz().length() <= AROUND_M).then_some([0., 1.])
    } else {
        let ahead = along.xz() / level;
        let aside = from.xz().perp_dot(ahead);
        let half = (AROUND_M * AROUND_M - aside * aside).max(0.).sqrt();
        (half > 0.)
            .then(|| within(from.xz().dot(ahead), level, -half, half))
            .flatten()
    }?;
    let upright = within(from.y, along.y, low_m, TO_M)?;
    let enters = round[0].max(upright[0]).max(0.);
    let leaves = round[1].min(upright[1]).min(1.);
    (enters < leaves).then_some([enters, leaves])
}

pub(super) fn add(app: &mut App) {
    app.init_resource::<LanternTowers>()
        .init_resource::<Looks>()
        .add_systems(
            Update,
            (
                know_the_pieces,
                open_the_terrace_doors,
                place_the_terrace_doors,
            )
                .chain()
                .in_set(OnFootSystems::Step)
                .before(super::step),
        )
        .add_systems(
            PostUpdate,
            (
                cut_open_for_the_player
                    .run_if(super::walking)
                    .before(eye::place),
                (
                    close_behind_the_player.run_if(super::walking),
                    close_after_the_walk.run_if(resource_removed::<OnFoot>),
                    look.run_if(resource_exists::<HomeLook>),
                    show.run_if(resource_changed::<Looks>.or_else(a_piece_is_new)),
                )
                    .chain()
                    .after(eye::place)
                    .before(VisibilitySystems::VisibilityPropagate),
            ),
        );
    lamps::add(app);
}

/// A drawn piece is a child of its node and can carry the same name: only the node counts.
type NewNode = (Added<Name>, Without<Mesh3d>);
type Surfaces<'w, 's> = Query<'w, 's, Option<&'static Aabb>, With<Mesh3d>>;

fn know_the_pieces(
    mut commands: Commands,
    nodes: Query<(Entity, &Name), NewNode>,
    children: Query<&Children>,
    surfaces: Surfaces,
    places: TransformHelper,
    look: Res<HomeLook>,
    mut towers: ResMut<LanternTowers>,
) {
    for (node, name) in &nodes {
        let height_m = children
            .iter_descendants(node)
            .filter_map(|surface| surfaces.get(surface).ok().flatten())
            .map(|size| 2. * size.half_extents.y / UNITS_PER_M)
            .fold(0., f32::max);
        let Some(part) = Part::named(name, height_m) else {
            continue;
        };
        if part.piece == Piece::Outside {
            let descendants = children.iter_descendants(node);
            let root_m = look.table.root_height_m();
            sort_the_outside(&mut commands, part, descendants, &surfaces, &places, root_m);
            continue;
        }
        commands.entity(node).insert(part);
        // The far model has only the outside, and a door says nothing of the stair behind it.
        towers.0[part.tower].is_there |= matches!(part.piece, Piece::Step(_));
        if part.piece.is_outside() {
            continue;
        }
        for surface in children.iter_descendants(node) {
            if surfaces.contains(surface) {
                commands.entity(surface).insert(NotShadowCaster);
            }
        }
    }
}

/// Gives each surface of the outside the panel or the lamp room that it belongs to.
fn sort_the_outside(
    commands: &mut Commands,
    outside: Part,
    descendants: impl Iterator<Item = Entity>,
    surfaces: &Surfaces,
    places: &TransformHelper,
    root_m: f32,
) {
    for surface in descendants {
        let Ok(size) = surfaces.get(surface) else {
            continue;
        };
        let (Some(size), Ok(place)) = (size, places.compute_global_transform(surface)) else {
            warn!(
                "Lantern towers: {surface} of the outer wall has no size or place, so it never opens"
            );
            continue;
        };
        let middle = place.transform_point(size.center.into());
        let piece = Piece::of_the_outside(about_the_axis(outside.tower, root_m, middle));
        commands.entity(surface).insert(Part { piece, ..outside });
    }
}

fn open_the_terrace_doors(
    walk: Option<Res<OnFoot>>,
    look: Res<HomeLook>,
    time: Res<Time<Virtual>>,
    mut towers: ResMut<LanternTowers>,
    mut solids: ResMut<MovingSolids>,
) {
    let root_m = look.table.root_height_m();
    let is_held = walk.as_ref().is_some_and(|walk| !walk.active);
    let seconds = if is_held { 0. } else { time.delta_secs() };
    for (tower, state) in towers.0.iter_mut().enumerate() {
        if !state.is_there {
            continue;
        }
        let feet = walk
            .as_ref()
            .map(|walk| about_the_axis(tower, root_m, walk.feet()));
        if let Some(boxes) = state.terrace.step(feet, seconds) {
            let in_the_city = |one: MovingBox| MovingBox {
                placed: one.placed.with_translation(in_the_world(
                    tower,
                    root_m,
                    one.placed.translation,
                )),
                half: one.half * UNITS_PER_M,
                velocity: one.velocity * UNITS_PER_M,
                ..one
            };
            solids.set(OWNERS[tower], boxes.into_iter().map(in_the_city).collect());
        }
    }
}

/// The halves are modelled in their places, so each turns about the tower's axis and not about its node.
fn place_the_terrace_doors(
    towers: Res<LanternTowers>,
    look: Res<HomeLook>,
    mut halves: Query<(&Part, &ChildOf, &mut Transform)>,
    models: Query<&GlobalTransform>,
) {
    let root_m = look.table.root_height_m();
    for (part, model, mut transform) in &mut halves {
        let Piece::TerraceDoor(side) = part.piece else {
            continue;
        };
        let Ok(model) = models.get(model.parent()) else {
            continue;
        };
        let axis =
            model
                .affine()
                .inverse()
                .transform_point3(in_the_world(part.tower, root_m, Vec3::ZERO));
        let gone = towers.0[part.tower].terrace.half_at(side);
        let place = if gone == Transform::IDENTITY {
            gone
        } else {
            gone.with_translation(axis + gone.translation * UNITS_PER_M - gone.rotation * axis)
        };
        transform.set_if_neq(place);
    }
}

fn cut_open_for_the_player(
    walk: Res<OnFoot>,
    look: Res<HomeLook>,
    mut towers: ResMut<LanternTowers>,
) {
    let root_m = look.table.root_height_m();
    for (tower, state) in towers.0.iter_mut().enumerate() {
        let feet = about_the_axis(tower, root_m, walk.feet());
        if state.cut_open_over_m.is_some() || state.is_there && is_inside(feet) {
            state.cut_open_over_m = Some(feet.y.max(0.) + OVER_THE_FLOOR_M);
        }
    }
}

fn close_behind_the_player(
    walk: Res<OnFoot>,
    look: Res<HomeLook>,
    around: eye::Surroundings,
    cameras: Query<(&OrbitCamera, &Transform)>,
    mut towers: ResMut<LanternTowers>,
) {
    let root_m = look.table.root_height_m();
    let radius = walk.rules.scale.metres(eye::BALL_M);
    let stands_between = |tower: usize, low_m: f32| {
        cameras.iter().any(|(camera, eye)| {
            let way = [Vec3::from_array(camera.0.focus), eye.translation];
            let ends = way.map(|at| about_the_axis(tower, root_m, at));
            crossing(low_m, ends).is_some_and(|shares| {
                let [enters, leaves] = shares.map(|share| way[0].lerp(way[1], share));
                around.way(enters, leaves, radius) < 1.
            })
        })
    };
    for (tower, state) in towers.0.iter_mut().enumerate() {
        let feet = about_the_axis(tower, root_m, walk.feet());
        state.cut_open_over_m = state
            .cut_open_over_m
            .filter(|&low_m| is_inside(feet) || stands_between(tower, low_m));
    }
}

fn close_after_the_walk(mut towers: ResMut<LanternTowers>) {
    for tower in &mut towers.0 {
        tower.cut_open_over_m = None;
    }
}

fn look(
    walk: Option<Res<OnFoot>>,
    home: Res<HomeLook>,
    doors: Option<Res<CityDoors>>,
    towers: Res<LanternTowers>,
    cameras: Query<(&OrbitCamera, &Transform)>,
    mut looks: ResMut<Looks>,
) {
    let root_m = home.table.root_height_m();
    let eye = cameras.iter().next();
    let before = looks.0;
    let of = |tower: usize| {
        let state = &towers.0[tower];
        if let Some((walk, (camera, eye))) = walk
            .as_ref()
            .zip(eye)
            .filter(|_| state.cut_open_over_m.is_some())
        {
            return if walk.rules.scale.real(camera.0.distance) < OWN_EYES_M {
                Look::Whole
            } else {
                let places = [
                    walk.feet(),
                    Vec3::from_array(camera.0.focus),
                    eye.translation,
                ];
                Look::CutOpen(Sight::new(
                    places.map(|at| about_the_axis(tower, root_m, at)),
                    before[tower].opened(),
                ))
            };
        }
        let is_shut = state.terrace.is_shut()
            && doors
                .as_ref()
                .is_none_or(|doors| doors.is_shut(FOOT_DOORS[tower]));
        if is_shut { Look::Shut } else { Look::Whole }
    };
    looks.set_if_neq(Looks([of(0), of(1)]));
}

fn a_piece_is_new(pieces: Query<(), Added<Part>>) -> bool {
    !pieces.is_empty()
}

fn show(
    looks: Res<Looks>,
    mut parts: Query<(Entity, &Part, &mut Visibility)>,
    mut keepers: ShadowKeepers,
) {
    for (node, part, mut seen) in &mut parts {
        let is_seen = looks.0[part.tower].shows(part);
        if part.piece.shades_the_city() {
            keepers.show(node, is_seen);
        } else {
            seen.set_if_neq(if is_seen {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
        }
    }
}
