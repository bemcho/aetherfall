//! Low fractured rock laid over a rectangular cover footprint.

use bevy::{asset::RenderAssetUsages, mesh::PrimitiveTopology, prelude::*};

const HEIGHT_M: f32 = 2.5;

// Across, height in metres, along. The two breaks on the long edges and the
// offset crown make the top fracture run diagonally across the rock.
const SHOULDER: [[f32; 3]; 6] = [
    [-1.0, 1.16, -1.0],
    [1.0, 1.43, -1.0],
    [1.0, 1.58, 0.18],
    [1.0, 1.06, 1.0],
    [-1.0, 1.24, 1.0],
    [-1.0, 1.49, -0.26],
];
const TOP: [[f32; 3]; 6] = [
    [-0.70, 1.90, -0.88],
    [0.66, 2.30, -0.84],
    [0.85, 2.19, 0.15],
    [0.66, 1.87, 0.84],
    [-0.73, 2.08, 0.88],
    [-0.83, 2.26, -0.21],
];

pub(super) fn mesh(width: f32, depth: f32) -> Mesh {
    let along_x = width > depth;
    let half_across = width.min(depth) / 2.0;
    let half_along = width.max(depth) / 2.0;
    let point = |[across, y, along]: [f32; 3]| {
        let x = across * half_across;
        let z = along * half_along;
        if along_x { [z, y, -x] } else { [x, y, z] }
    };

    let base = SHOULDER.map(|[x, _, z]| point([x, 0.0, z]));
    let shoulder = SHOULDER.map(point);
    let top = TOP.map(point);
    let crown = point([0.13, HEIGHT_M, -0.07]);

    let mut positions = Vec::new();
    let mut colors = Vec::new();
    // Linear shade multipliers over the shared outcrop colour, as on the deck.
    // Broad tones on either side of the crown keep the fracture visible at RTS zoom.
    let mut triangle = |points: [[f32; 3]; 3], tone: f32| {
        positions.extend(points);
        colors.extend([[tone, tone, tone, 1.0]; 3]);
    };
    let top_tones = [1.28, 1.23, 1.02, 1.04, 1.12, 1.21];
    let chamfer_tones = [0.94, 1.00, 0.85, 0.91, 0.92, 0.98];
    for (i, (top_tone, chamfer_tone)) in top_tones.into_iter().zip(chamfer_tones).enumerate() {
        let next = (i + 1) % base.len();
        triangle([[0.0; 3], base[i], base[next]], 0.68);
        triangle([base[next], base[i], shoulder[i]], 0.76);
        triangle([base[next], shoulder[i], shoulder[next]], 0.76);
        triangle([shoulder[next], shoulder[i], top[i]], chamfer_tone);
        triangle([shoulder[next], top[i], top[next]], chamfer_tone);
        triangle([crown, top[next], top[i]], top_tone);
    }

    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_computed_flat_normals()
}

#[cfg(test)]
mod tests {
    use bevy::{camera::primitives::MeshAabb, mesh::VertexAttributeValues};

    use super::*;

    #[test]
    fn outcrop_faces_wind_outward_over_the_full_rectangle() {
        for (width, depth) in [(4.0, 10.0), (10.0, 4.0), (2.0, 2.0), (60.0, 2.0)] {
            let mesh = mesh(width, depth);
            let bounds = mesh.get_aabb().unwrap();
            assert_eq!(bounds.min().to_array(), [-width / 2.0, 0.0, -depth / 2.0]);
            assert_eq!(bounds.max().to_array(), [width / 2.0, 2.5, depth / 2.0]);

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
            let (triangles, remainder) = positions.as_chunks::<3>();
            assert!(remainder.is_empty());
            assert_eq!(positions.len(), normals.len());
            let mut bottom_area = 0.0;
            let mut top_area = 0.0;
            for (triangle, normals) in triangles.iter().zip(normals.as_chunks::<3>().0) {
                let [a, b, c] = triangle.map(Vec3::from_array);
                let cross = (b - a).cross(c - a);
                assert!(cross.length_squared() > 0.0);
                for &normal in normals {
                    let normal = Vec3::from_array(normal);
                    assert!((normal.length() - 1.0).abs() < 0.0001);
                    assert!(normal.abs_diff_eq(cross.normalize(), 0.0001));
                }

                if triangle.iter().all(|p| p[1] == 0.0) {
                    assert!(cross.y < 0.0);
                    bottom_area -= cross.y / 2.0;
                } else if cross.y.abs() < f32::EPSILON {
                    // The sides face away from the rectangle's centre.
                    assert!(cross.dot(a + b + c) > 0.0);
                } else {
                    assert!(cross.y > 0.0);
                    top_area += cross.y / 2.0;
                }
            }
            assert!((bottom_area - width * depth).abs() < 0.001);
            assert!((top_area - width * depth).abs() < 0.001);
        }
    }

    #[test]
    fn outcrop_top_has_sloped_facets_with_distinct_opaque_shades() {
        let mesh = mesh(4.0, 10.0);
        let normals = mesh
            .attribute(Mesh::ATTRIBUTE_NORMAL)
            .unwrap()
            .as_float3()
            .unwrap();
        let Some(VertexAttributeValues::Float32x4(colors)) = mesh.attribute(Mesh::ATTRIBUTE_COLOR)
        else {
            panic!("outcrop colours should have four channels");
        };
        assert_eq!(colors.len(), normals.len());
        assert!(colors.iter().all(|color| color[3] == 1.0));
        let mut shades = normals
            .iter()
            .zip(colors)
            .filter_map(|(normal, color)| (normal[1] > 0.9 && normal[1] < 1.0).then_some(color[0]));
        let first = shades.next().expect("the top should have sloped facets");
        assert!(shades.any(|shade| (shade - first).abs() > 0.1));
    }
}
