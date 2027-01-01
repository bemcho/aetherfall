//! The light of the three lamps on a tower's stair. It is on while the tower is cut open for the
//! player, and it stays when the wall with its lamp is cut away. Colour and strength stand here and nowhere else.

use bevy::prelude::*;

use super::{
    super::{OnFoot, house_lamps},
    LanternTowers, OnFootSystems, UNITS_PER_M, in_the_world, pieces,
};
use crate::home::{HomeScene, driver::HomeLook};

const COLOUR: Color = house_lamps::COLOUR;
/// The Weigh House's lamps have 250,000 to 1,200,000.
const LUMENS: f32 = 600_000.;
const RANGE_M: f32 = 2.85;
const RADIUS_M: f32 = 0.05;

#[derive(Component)]
pub(super) struct StairLight {
    tower: usize,
}

pub(super) fn add(app: &mut App) {
    app.add_systems(
        Update,
        (
            hang.run_if(resource_added::<OnFoot>),
            take_down.run_if(resource_removed::<OnFoot>),
        )
            .in_set(OnFootSystems::Pose),
    )
    .add_systems(
        PostUpdate,
        light_who_is_inside
            .run_if(super::super::walking)
            .after(super::close_behind_the_player)
            .before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate),
    );
}

pub(super) fn hang(mut commands: Commands, look: Res<HomeLook>) {
    let root_m = look.table.root_height_m();
    for tower in 0..super::AXES.len() {
        for flame in pieces::flames() {
            commands.spawn((
                HomeScene,
                StairLight { tower },
                PointLight {
                    color: COLOUR,
                    intensity: LUMENS,
                    range: RANGE_M * UNITS_PER_M,
                    radius: RADIUS_M * UNITS_PER_M,
                    // With shadows, the player between two lamps stands in the dark.
                    shadow_maps_enabled: false,
                    ..default()
                },
                Transform::from_translation(in_the_world(tower, root_m, flame)),
                Visibility::Hidden,
            ));
        }
    }
}

pub(super) fn light_who_is_inside(
    towers: Res<LanternTowers>,
    mut lights: Query<(&StairLight, &mut Visibility)>,
) {
    for (light, mut seen) in &mut lights {
        seen.set_if_neq(if towers.0[light.tower].cut_open_over_m.is_some() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

pub(super) fn take_down(mut commands: Commands, lights: Query<Entity, With<StairLight>>) {
    for light in &lights {
        commands.entity(light).try_despawn();
    }
}
