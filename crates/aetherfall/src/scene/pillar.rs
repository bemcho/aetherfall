//! Open fluted shafts for the underside supports.

use std::f32::consts::TAU;

use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};

const RADIUS_M: f32 = 2.0;
const FLUTE_DEPTH_M: f32 = 0.20;
const FLUTE_COUNT: u16 = 8;
const SIDES: u16 = FLUTE_COUNT * 6;

pub(super) fn mesh(height: f32) -> Mesh {
    let half_height = height / 2.0;
    let mut positions = Vec::with_capacity(2 * usize::from(SIDES));
    let mut normals = Vec::with_capacity(positions.capacity());
    let mut indices = Vec::with_capacity(6 * usize::from(SIDES));
    for side in 0..SIDES {
        let angle = TAU * f32::from(side) / f32::from(SIDES);
        let (sin, cos) = angle.sin_cos();
        let radial = Vec3::new(cos, 0.0, sin);
        let (flute_sin, flute_cos) = (angle * f32::from(FLUTE_COUNT)).sin_cos();
        let radius = RADIUS_M - FLUTE_DEPTH_M * (1.0 - flute_cos) / 2.0;
        let radius_slope = -FLUTE_DEPTH_M * f32::from(FLUTE_COUNT) * flute_sin / 2.0;
        // The normal is perpendicular to the horizontal derivative of the fluted profile.
        let tangent = radial.cross(Vec3::Y);
        let normal = (radius * radial - radius_slope * tangent).normalize();
        for y in [-half_height, half_height] {
            positions.push((radius * radial + y * Vec3::Y).to_array());
            normals.push(normal.to_array());
        }

        // Close the sides around the shaft and leave both rims open.
        let bottom = 2 * side;
        let top = bottom + 1;
        let next = 2 * ((side + 1) % SIDES);
        indices.extend([bottom, top, next, next, top, next + 1]);
    }

    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_indices(Indices::U16(indices))
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
}

#[cfg(test)]
mod tests {
    use bevy::camera::primitives::MeshAabb;

    use super::*;

    #[test]
    fn flutes_stay_within_the_original_bounds_and_run_the_full_height() {
        let mesh = mesh(40.0);
        let bounds = mesh.get_aabb().unwrap();
        assert_eq!(bounds.min().to_array(), [-2.0, -20.0, -2.0]);
        assert_eq!(bounds.max().to_array(), [2.0, 20.0, 2.0]);
        let positions = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap();
        let (pairs, remainder) = positions.as_chunks::<2>();
        assert!(remainder.is_empty());
        assert_eq!(pairs.len(), usize::from(SIDES));
        let mut deepest = RADIUS_M;
        for &[[x, bottom, z], top] in pairs {
            assert_eq!(bottom, -20.0);
            assert_eq!(top, [x, 20.0, z]);
            let radius = Vec2::new(x, z).length();
            assert!(radius <= 2.0 + 0.000001);
            deepest = deepest.min(radius);
        }
        assert!((deepest - 1.8).abs() < 0.000001);
    }

    #[test]
    fn shaft_faces_wind_outward_with_horizontal_unit_normals() {
        let mesh = mesh(40.0);
        let positions = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap();
        let normals = mesh
            .attribute(Mesh::ATTRIBUTE_NORMAL)
            .unwrap()
            .as_float3()
            .unwrap();
        let indices = mesh.indices().unwrap().iter().collect::<Vec<_>>();
        let (triangles, remainder) = indices.as_chunks::<3>();
        assert!(remainder.is_empty());
        assert_eq!(triangles.len(), 2 * usize::from(SIDES));
        assert_eq!(positions.len(), normals.len());
        let mut saw_flute_slope = false;
        for &triangle in triangles {
            let [a, b, c] = triangle.map(|index| Vec3::from_array(positions[index]));
            let cross = (b - a).cross(c - a);
            let radial = a + b + c;
            assert_eq!(cross.y, 0.0);
            assert!(cross.dot(Vec3::new(radial.x, 0.0, radial.z)) > 0.0);
            let face_normal = cross.normalize();
            for index in triangle {
                let normal = Vec3::from_array(normals[index]);
                let [x, _, z] = positions[index];
                assert_eq!(normal.y, 0.0);
                assert!((normal.length_squared() - 1.0).abs() < 0.000001);
                assert!(face_normal.dot(normal) > 0.9);
                saw_flute_slope |= normal.dot(Vec3::new(x, 0.0, z).normalize()) < 0.96;
            }
        }
        assert!(
            saw_flute_slope,
            "the grooves must turn the normals away from radial"
        );
    }
}
