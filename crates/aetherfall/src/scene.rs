//! The static decks and lighting for the match.

use af_sim::{IslandId, IslandKind, Pos3, Seat, map::Island};
use bevy::{light::CascadeShadowConfigBuilder, prelude::*};

use crate::{AppState, convert, driver::Match};

const SLAB_M: f32 = 8.0;
const SKY: Color = Color::srgb(0.05, 0.05, 0.07);
const WEST_FLAGSHIP: Color = Color::srgb(0.56, 0.37, 0.19);
const EAST_FLAGSHIP: Color = Color::srgb(0.21, 0.46, 0.49);
const PLATEAU: Color = Color::srgb(0.42, 0.43, 0.39);
const SPIRE: Color = Color::srgb(0.36, 0.38, 0.47);

#[derive(Component)]
pub(crate) struct DeckSlab(
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "identifies each slab in the scene test")
    )]
    pub IslandId,
);

pub(crate) fn add_scene(app: &mut App) {
    app.add_systems(OnEnter(AppState::Match), spawn_scene);
}

fn spawn_scene(
    game: Res<Match>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.insert_resource(ClearColor(SKY));
    commands.spawn((
        DirectionalLight {
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(-3.0, 5.0, 2.0).looking_at(Vec3::ZERO, Vec3::Y),
        CascadeShadowConfigBuilder {
            first_cascade_far_bound: 300.0,
            maximum_distance: 3000.0,
            ..default()
        }
        .build(),
    ));

    for island in game.sim.islands() {
        let deck = convert::to_world(Pos3 {
            x: island.centre.x,
            y: island.centre.y,
            alt: island.deck_alt,
        });
        commands.spawn((
            DeckSlab(island.id),
            Mesh3d(meshes.add(Cuboid::new(
                convert::metres(island.size.x),
                SLAB_M,
                convert::metres(island.size.y),
            ))),
            MeshMaterial3d(materials.add(deck_color(island))),
            Transform::from_translation(deck - Vec3::Y * (SLAB_M / 2.0)),
        ));
    }
}

fn deck_color(island: &Island) -> Color {
    match (island.kind, island.home_of) {
        (IslandKind::Flagship, Some(Seat::West)) => WEST_FLAGSHIP,
        (IslandKind::Flagship, Some(Seat::East)) => EAST_FLAGSHIP,
        (IslandKind::Flagship | IslandKind::Plateau, _) => PLATEAU,
        (IslandKind::Spire, _) => SPIRE,
    }
}

#[cfg(test)]
mod tests {
    use bevy::camera::primitives::MeshAabb;

    use super::*;
    use crate::tests::{Scratch, app};

    #[test]
    fn the_seven_decks_are_slabs_at_their_altitudes() {
        let scratch = Scratch::new("deck-slabs");
        let mut app = app(&scratch, &[]);
        let world = app.world_mut();
        let mut query = world.query::<(&DeckSlab, &Transform, &Mesh3d)>();
        let mut slabs = query.iter(world).collect::<Vec<_>>();
        slabs.sort_by_key(|(slab, _, _)| slab.0);
        let meshes = world.resource::<Assets<Mesh>>();

        // Cinder Strait, spec L3969 to L3977, in island ID order.
        let expected = [
            (-600.0, 0.0, 460.0, 260.0),
            (-291.0, 0.0, 420.0, 150.0),
            (-82.0, 0.0, 380.0, 60.0),
            (82.0, 0.0, 380.0, 60.0),
            (291.0, 0.0, 420.0, 150.0),
            (600.0, 0.0, 400.0, 260.0),
            (0.0, 205.0, 340.0, 150.0),
        ];
        assert_eq!(slabs.len(), expected.len());
        for (index, ((slab, transform, mesh), (x, z, top, size))) in
            slabs.into_iter().zip(expected).enumerate()
        {
            assert_eq!(slab.0, IslandId(u8::try_from(index).unwrap()));
            let bounds = meshes.get(&mesh.0).unwrap().get_aabb().unwrap();
            let at = transform.translation;
            assert_eq!([at.x, at.y + bounds.max().y, at.z], [x, top, z]);
            assert_eq!((2.0 * bounds.half_extents).to_array(), [size, SLAB_M, size]);
        }
    }
}
