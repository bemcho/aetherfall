//! House entrances in Rock City. One hinge animation and one pair of moving
//! solids serve all six leaf nodes (two leaves at three drawing distances).
//!
//! These are the registered model's hinges, including the high and turned
//! entrances. The stone frames and the rooms stay in the city's walk cells.
//! The old city has no such leaves, so it gets no extra solids or visits.

#[cfg(test)]
pub(super) mod tests;

use std::collections::BTreeMap;

use bevy::prelude::*;
use gt_settings::settings_closed;

use super::{
    OnFoot, OnFootSystems, People, city,
    compass_doors::{Doorway, HingedDoor},
    fixtures::{MovingBox, MovingSolids},
};
use crate::{AppState, home::walkers::life, pause::pause_closed};

const OWNER: &str = "house entrances";
// Rest coordinates in the artist's original door, before each instance's scale.
// The left panel carries the centre trim. The handles project past the panel.
const HALF_SPAN: f32 = 2.23;
const HEIGHT: f32 = 8.92;
const HALF_DEPTH: f32 = 0.255;
const FRONT: f32 = 0.075;
const FIT: f32 = 0.002;

#[derive(Clone, Copy)]
struct Panel {
    entity: Entity,
    local: Transform,
    world: Transform,
}

struct Leaf {
    levels: [Entity; 3],
    closed: Quat,
    pivot: Vec3,
    basis: Quat,
    side: f32,
    scale: f32,
}

impl Leaf {
    fn new(levels: [Option<Panel>; 3], side: f32) -> Option<Self> {
        let [Some(near), Some(middle), Some(far)] = levels else {
            return None;
        };
        let scale = near.world.scale.y;
        let uniform = Vec3::splat(scale);
        if scale <= 0.
            || !scale.is_finite()
            || !(near.world.rotation * Vec3::Y).abs_diff_eq(Vec3::Y, FIT)
            || [near, middle, far].iter().any(|node| {
                !node
                    .world
                    .translation
                    .abs_diff_eq(near.world.translation, FIT)
                    || !node.world.scale.abs_diff_eq(uniform, FIT)
                    || node.world.rotation.angle_between(near.world.rotation) > FIT
                    || node.local.rotation.angle_between(near.local.rotation) > FIT
            })
        {
            return None;
        }
        Some(Self {
            levels: [near.entity, middle.entity, far.entity],
            closed: near.local.rotation,
            pivot: near.world.translation,
            basis: near.world.rotation,
            side,
            scale,
        })
    }

    fn turn(&self, hinge: &HingedDoor) -> Quat {
        Quat::from_rotation_y(self.side * hinge.angle_rad())
    }

    fn solid(&self, hinge: &HingedDoor) -> MovingBox {
        let rotation = self.basis * self.turn(hinge);
        let half_width = if self.side > 0. { 1.20 } else { 1.05 };
        let centre = Vec3::new(self.side * (half_width - 0.02), 4.455, FRONT);
        let arm = rotation * (self.scale * centre);
        let spin = self.side * hinge.angular_speed();
        MovingBox {
            placed: Transform::from_translation(self.pivot + arm).with_rotation(rotation),
            half: self.scale * Vec3::new(half_width, HEIGHT * 0.5, HALF_DEPTH),
            velocity: Vec3::Y.cross(arm) * spin,
            spin_rad_s: spin,
            carries: false,
        }
    }
}

struct Entrance {
    doorway: Doorway,
    leaves: [Leaf; 2],
    hinge: HingedDoor,
}

type Levels = [[Option<Panel>; 3]; 2];

impl Entrance {
    fn from_nodes([left, right]: Levels) -> Option<Self> {
        let left = Leaf::new(left, 1.)?;
        let right = Leaf::new(right, -1.)?;
        let width = 2. * HALF_SPAN * left.scale;
        let across = left.basis * Vec3::X;
        if left.basis.angle_between(right.basis) > FIT
            || (left.scale - right.scale).abs() > FIT
            || !(right.pivot - left.pivot).abs_diff_eq(across * width, FIT)
        {
            return None;
        }
        let doorway = Doorway {
            sill: left.pivot.midpoint(right.pivot),
            inward: left.basis * Vec3::NEG_Z,
            width,
            height: HEIGHT * left.scale,
        };
        Some(Self {
            doorway,
            leaves: [left, right],
            hinge: HingedDoor::default(),
        })
    }
}

/// A resident asks from the approach and holds the door until clear of its sweep.
#[derive(Resource, Default)]
pub(in crate::home) struct CityDoors(BTreeMap<u16, Entrance>);

impl CityDoors {
    pub(in crate::home) fn available(&self, id: u16) -> bool {
        self.0.contains_key(&id)
    }

    pub(in crate::home) fn request_open(&mut self, id: u16) {
        if let Some(entry) = self.0.get_mut(&id) {
            entry.hinge.request_open();
        }
    }

    pub(in crate::home) fn is_open(&self, id: u16) -> bool {
        self.0.get(&id).is_some_and(|entry| entry.hinge.is_open())
    }

    /// Whether nobody can look through it. A city without this door has none that could be open.
    pub(super) fn is_shut(&self, id: u16) -> bool {
        self.0.get(&id).is_none_or(|entry| entry.hinge.is_shut())
    }

    fn boxes(&self) -> Vec<MovingBox> {
        self.0
            .values()
            .flat_map(|entry| entry.leaves.iter().map(|leaf| leaf.solid(&entry.hinge)))
            .collect()
    }
}

pub(super) fn add(app: &mut App) {
    app.add_systems(
        Update,
        (
            install
                .run_if(not(resource_exists::<CityDoors>))
                .run_if(city::shows),
            swing
                .run_if(resource_exists::<CityDoors>)
                .run_if(pause_closed)
                .run_if(settings_closed()),
        )
            .chain()
            .in_set(OnFootSystems::Read),
    )
    .add_systems(OnExit(AppState::Home), leave);
}

pub(super) fn panel_name(name: &str) -> Option<(u16, usize, usize)> {
    let (side, rest) = name.strip_prefix("door-")?.split_once('-')?;
    let (level, id) = rest.split_once('-')?;
    let side = match side {
        "left" => 0,
        "right" => 1,
        _ => return None,
    };
    let level = match level {
        "near" => 0,
        "middle" => 1,
        "far" => 2,
        _ => return None,
    };
    if id.len() != 3 || !id.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some((id.parse().ok()?, side, level))
}

// A glTF primitive can inherit the node's name. Only rotate its parent.
type Models<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Name,
        &'static Transform,
        &'static GlobalTransform,
    ),
    Without<Mesh3d>,
>;

fn install(mut commands: Commands, nodes: Models, mut solids: ResMut<MovingSolids>) {
    let mut groups = BTreeMap::<u16, Levels>::new();
    for (entity, name, local, world) in &nodes {
        if let Some((id, side, level)) = panel_name(name) {
            groups.entry(id).or_default()[side][level] = Some(Panel {
                entity,
                local: *local,
                world: world.compute_transform(),
            });
        }
    }
    let mut doors = CityDoors::default();
    for (id, nodes) in groups {
        if let Some(entry) = Entrance::from_nodes(nodes) {
            doors.0.insert(id, entry);
        } else {
            warn!("House door {id:03} has incomplete or misaligned leaves");
        }
    }
    if !doors.0.is_empty() {
        info!("City doors: {} paired entrances ready", doors.0.len());
    }
    solids.set(OWNER, doors.boxes());
    commands.insert_resource(doors);
}

fn swing(
    time: Res<Time<Virtual>>,
    walk: Option<Res<OnFoot>>,
    people: People,
    mut feet: Local<Vec<Vec3>>,
    mut doors: ResMut<CityDoors>,
    mut nodes: Query<&mut Transform, Without<life::Walker>>,
    mut solids: ResMut<MovingSolids>,
) {
    if doors.0.is_empty() {
        return;
    }
    feet.clear();
    if let Some(player) = walk {
        feet.push(player.feet());
        // A walker hanging by the hands can have both boots on the level
        // below. Keep the actual grip in the doorway's occupancy check.
        #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
        if let super::walker::Posture::Climbing(climb) = player.walker.posture
            && let Some(lip) = climb.held_lip()
        {
            feet.push(lip);
        }
    }
    for (_, _, at, shown) in &people {
        if *shown != Visibility::Hidden {
            feet.push(at.translation);
        }
    }
    let mut changed = false;
    for entrance in doors.0.values_mut() {
        if !entrance
            .hinge
            .step(entrance.doorway, &feet, time.delta_secs())
        {
            continue;
        }
        changed = true;
        for leaf in &entrance.leaves {
            let rotation = leaf.closed * leaf.turn(&entrance.hinge);
            for entity in leaf.levels {
                if let Ok(mut node) = nodes.get_mut(entity) {
                    node.rotation = rotation;
                }
            }
        }
    }
    if changed {
        solids.set(OWNER, doors.boxes());
    }
}

fn leave(
    mut commands: Commands,
    doors: Option<Res<CityDoors>>,
    mut nodes: Query<&mut Transform>,
    mut solids: ResMut<MovingSolids>,
) {
    if let Some(doors) = doors {
        for door in doors.0.values() {
            for leaf in &door.leaves {
                for entity in leaf.levels {
                    if let Ok(mut panel) = nodes.get_mut(entity) {
                        panel.rotation = leaf.closed;
                    }
                }
            }
        }
        solids.set(OWNER, Vec::new());
        commands.remove_resource::<CityDoors>();
    }
}
