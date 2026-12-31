//! Panel relief runs through the timber core, so both faces carry the
//! same stiles, rails and fittings. Everything fits within the moving box.
use bevy::prelude::*;

use super::{MovingBox, Panel};
use crate::home::HomeScene;

pub(super) fn hang(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    boxes: &[MovingBox],
) {
    let cube = meshes.add(Cuboid::new(1., 1., 1.));
    let mut finish = |colour, metallic, roughness| {
        materials.add(StandardMaterial {
            base_color: colour,
            metallic,
            perceptual_roughness: roughness,
            ..default()
        })
    };
    let walnut = finish(Color::srgb(0.30, 0.15, 0.075), 0., 0.72);
    let frame = finish(Color::srgb(0.45, 0.245, 0.12), 0., 0.6);
    let bronze = finish(Color::srgb(0.48, 0.29, 0.15), 0.76, 0.42);
    let brass = finish(Color::srgb(0.86, 0.62, 0.30), 0.82, 0.32);
    for (i, leaf) in boxes.iter().enumerate() {
        let half = leaf.half;
        let width = half.x * 2. - 0.02;
        let height = half.y * 2. - 0.035;
        let catch = if i.is_multiple_of(2) { 1. } else { -1. };
        commands
            .spawn((HomeScene, Panel(i), leaf.placed, Visibility::Inherited))
            .with_children(|panel| {
                let mut part = |material: &Handle<StandardMaterial>, x, y, w, h, depth| {
                    panel.spawn((
                        Mesh3d(cube.clone()),
                        MeshMaterial3d(material.clone()),
                        Transform::from_xyz(x, y, 0.).with_scale(Vec3::new(w, h, depth)),
                        Pickable::IGNORE,
                    ));
                };
                part(&walnut, 0., 0., width, height, 0.12);
                for side in [-1., 1.] {
                    part(&frame, side * (half.x - 0.12), 0., 0.22, height, 0.15);
                    let end = side * (half.y - 0.21);
                    part(&bronze, 0., end, width, 0.31, 0.19);
                    part(&brass, 0., end, width - 0.04, 0.035, 0.20);
                }
                for y in [-1.77, -0.28, 1.87] {
                    part(&frame, 0., y, width, 0.14, 0.16);
                }
                let handle = catch * (half.x - 0.26);
                part(&bronze, handle, -0.28, 0.31, 0.86, 0.18);
                part(&brass, handle, -0.28, 0.09, 0.56, 2. * half.z);
            });
    }
}
