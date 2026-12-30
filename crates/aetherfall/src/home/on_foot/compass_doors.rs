//! The passage under the Compass landing. The frame and ramp belong to
//! the stair model. Only its four moving panels are drawn here.
mod hinge;
mod panels;
#[cfg(test)]
mod tests;

use bevy::prelude::*;
use gt_settings::settings_closed;

use super::{
    HomeLook, OnFoot, OnFootSystems, People, city,
    fixtures::{MovingBox, MovingSolids},
};
use crate::{AppState, home::walkers::life, pause::pause_closed};
pub(in crate::home) use hinge::{Doorway, HingedDoor};

const OWNER: &str = "Compass passage";
/// Both tiers carry this node only when the landing has been raised.
/// Discover it once per visit, after the city's models have arrived.
const STAIR: &str = "Processional stair | Paired outlet ramps | Compass passage";

fn entrances(root: f32) -> [Doorway; 2] {
    [(-10., Vec3::X), (14., Vec3::NEG_X)].map(|(x, inward)| Doorway {
        // Set the pivots behind the stone reveals to clear the jambs.
        sill: Vec3::new(x, root + 9.5, 184.5) + inward * 0.4,
        inward,
        width: 3.64,
        height: 6.78,
    })
}

#[derive(Resource)]
struct Checked;

#[derive(Resource)]
struct Passage([(Doorway, HingedDoor); 2]);

impl Passage {
    fn boxes(&self) -> Vec<MovingBox> {
        self.0
            .iter()
            .flat_map(|(door, gate)| gate.leaves(*door))
            .collect()
    }
}

#[derive(Component)]
struct Panel(usize);

pub(super) fn add(app: &mut App) {
    app.init_resource::<MovingSolids>()
        .add_systems(
            Update,
            (
                install
                    .run_if(not(resource_exists::<Checked>))
                    .run_if(city::shows),
                swing
                    .run_if(resource_exists::<Passage>)
                    .run_if(pause_closed)
                    .run_if(settings_closed()),
            )
                .chain()
                .in_set(OnFootSystems::Read),
        )
        .add_systems(OnExit(AppState::Home), leave);
}

fn install(
    mut commands: Commands,
    nodes: Query<&Name, Without<Mesh3d>>,
    look: Res<HomeLook>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut solids: ResMut<MovingSolids>,
) {
    commands.insert_resource(Checked);
    if !nodes.iter().any(|name| name.as_str() == STAIR) {
        return;
    }
    let passage =
        Passage(entrances(look.table.root_height_m()).map(|door| (door, HingedDoor::default())));
    let boxes = passage.boxes();
    panels::hang(&mut commands, &mut meshes, &mut materials, &boxes);
    solids.set(OWNER, boxes);
    commands.insert_resource(passage);
}

fn swing(
    time: Res<Time<Virtual>>,
    walk: Option<Res<OnFoot>>,
    people: People,
    mut feet: Local<Vec<Vec3>>,
    mut passage: ResMut<Passage>,
    mut panels: Query<(&Panel, &mut Transform), Without<life::Walker>>,
    mut solids: ResMut<MovingSolids>,
) {
    feet.clear();
    if let Some(person) = walk {
        feet.push(person.feet());
    }
    for (_, _, at, shown) in &people {
        if *shown != Visibility::Hidden {
            feet.push(at.translation);
        }
    }
    let mut changed = false;
    for (door, gate) in &mut passage.0 {
        changed |= gate.step(*door, &feet, time.delta_secs());
    }
    if changed {
        let boxes = passage.boxes();
        for (panel, mut at) in &mut panels {
            *at = boxes[panel.0].placed;
        }
        solids.set(OWNER, boxes);
    }
}

fn leave(mut commands: Commands, mut solids: ResMut<MovingSolids>) {
    // HomeScene removes the artwork. Never clear another fixture's boxes.
    solids.set(OWNER, Vec::new());
    commands.remove_resource::<Passage>();
    commands.remove_resource::<Checked>();
}
