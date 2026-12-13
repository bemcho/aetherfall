//! Stepped octagonal shell for battle Pylons.

use std::f32::consts::FRAC_1_SQRT_2;

use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};

pub(super) const HEIGHT_M: f32 = 14.0;
const RADIUS_M: f32 = 2.0;
const HALF_HEIGHT_M: f32 = HEIGHT_M / 2.0;

const OCTAGON: [[f32; 2]; 8] = {
    let d = FRAC_1_SQRT_2;
    [
        [1.0, 0.0],
        [d, d],
        [0.0, 1.0],
        [-d, d],
        [-1.0, 0.0],
        [-d, -d],
        [0.0, -1.0],
        [d, -d],
    ]
};

pub(super) fn mesh() -> Mesh {
    // Each ring gives its height and radius in metres. Repeated heights form ledges.
    let rings = [
        (-HALF_HEIGHT_M, RADIUS_M),
        (-4.75, RADIUS_M),
        (-4.75, 1.05),
        (3.5, 1.05),
        (3.5, 1.85),
        (6.0, 1.85),
        (HALF_HEIGHT_M, 1.4),
    ]
    .map(|(y, radius)| OCTAGON.map(|[x, z]| Vec3::new(x * radius, y, z * radius)));

    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut colors = Vec::new();
    let mut indices = Vec::new();
    // Share vertices within each face and keep hard edges between faces.
    let mut face = |points: &[Vec3], tone| {
        let start = positions.len() as u16;
        let normal = (points[1] - points[0])
            .cross(points[2] - points[0])
            .normalize();
        for &point in points {
            positions.push(point.to_array());
            normals.push(normal.to_array());
            colors.push([tone, tone, tone, 1.0]);
        }
        let last = points.len() as u16 - 1;
        for i in 1..last {
            indices.extend([start, start + i, start + i + 1]);
        }
    };

    let [base, .., mut top] = rings;
    face(&base, 0.62);
    top.reverse();
    face(&top, 1.16);
    // Linear shade multipliers retain the holder's colour across the footing, stem and crown.
    let tones = [0.62, 0.80, 0.86, 0.69, 1.02, 1.12];
    let adjacent_rings = rings.iter().zip(&rings[1..]);
    for (tone, (lower, upper)) in tones.into_iter().zip(adjacent_rings) {
        for (i, &point) in lower.iter().enumerate() {
            let next = (i + 1) % OCTAGON.len();
            face(&[lower[next], point, upper[i], upper[next]], tone);
        }
    }

    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_indices(Indices::U16(indices))
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
}

#[cfg(test)]
mod tests {
    use bevy::camera::primitives::MeshAabb;

    use super::*;

    #[test]
    fn pylon_fits_the_original_bounds_and_has_a_stepped_profile() {
        let mesh = mesh();
        let bounds = mesh.get_aabb().unwrap();
        assert_eq!(bounds.min().to_array(), [-2.0, -7.0, -2.0]);
        assert_eq!(bounds.max().to_array(), [2.0, 7.0, 2.0]);
        let positions = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap();
        assert!(
            positions
                .iter()
                .all(|&[x, _, z]| Vec2::new(x, z).length_squared() <= 4.0)
        );
        for point in [
            [2.0, -7.0, 0.0],
            [1.05, -4.75, 0.0],
            [1.05, 3.5, 0.0],
            [1.85, 3.5, 0.0],
        ] {
            assert!(
                positions.contains(&point),
                "missing profile vertex {point:?}"
            );
        }
    }

    #[test]
    fn pylon_faces_wind_outward_with_flat_unit_normals() {
        let mesh = mesh();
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
        // The former 32-sided cylinder had 124 triangles.
        assert!(!triangles.is_empty() && triangles.len() <= 124);
        assert_eq!(positions.len(), normals.len());
        for &triangle in triangles {
            let [a, b, c] = triangle.map(|index| Vec3::from_array(positions[index]));
            let cross = (b - a).cross(c - a);
            assert!(cross.length_squared() > 0.0);
            if a.y == b.y && a.y == c.y {
                // The footing cap and crown overhang face down. The base step and crown cap face up.
                assert!(match a.y {
                    -7.0 | 3.5 => cross.y < 0.0,
                    -4.75 | 7.0 => cross.y > 0.0,
                    _ => false,
                });
            } else {
                let radial = a + b + c;
                assert!(cross.dot(Vec3::new(radial.x, 0.0, radial.z)) > 0.0);
            }
            for index in triangle {
                let normal = Vec3::from_array(normals[index]);
                assert!(normal.abs_diff_eq(cross.normalize(), 0.0001));
            }
        }
    }
}
