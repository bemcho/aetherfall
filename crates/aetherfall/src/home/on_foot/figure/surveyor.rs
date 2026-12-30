//! The R22 surveyor has nearly two million triangles. Reduce the render
//! primitive once in the glTF loading task, before bounds and GPU upload.
//! Bevy still owns the original scene, joints, animation and materials.
use bevy::{
    asset::{AssetPath, LoadContext, RenderAssetUsages},
    gltf::{
        extensions::{ErasedGltfExtensionHandler, GltfExtensionHandler, GltfExtensionHandlers},
        gltf,
    },
    mesh::{Indices, MeshVertexAttribute, PrimitiveTopology, VertexAttributeValues},
    platform::collections::HashMap,
    prelude::*,
};

// About the cost of the old m04 walker. Stop earlier if the mesh reaches
// the error limit (0.08% of its longest axis, about 1.4 mm at player scale).
const TARGET_TRIANGLES: usize = 240_000;
const RELATIVE_ERROR: f32 = 0.0008;

pub(super) fn register(app: &App) {
    if let Some(handlers) = app.world().get_resource::<GltfExtensionHandlers>() {
        handlers.0.write_blocking().push(Box::new(Surveyor));
    }
}

struct Surveyor;

impl GltfExtensionHandler for Surveyor {
    fn dyn_clone(&self) -> Box<dyn ErasedGltfExtensionHandler> {
        Box::new(Self)
    }

    async fn on_gltf_primitive(
        &mut self,
        context: &mut LoadContext<'_>,
        _document: &gltf::Gltf,
        _mesh: &gltf::Mesh<'_>,
        primitive: &gltf::Primitive<'_>,
        buffers: &[Vec<u8>],
        _custom: &HashMap<Box<str>, MeshVertexAttribute>,
        skinned: bool,
        unskinned: bool,
        supplied: &mut Option<Mesh>,
    ) {
        if skinned
            && !unskinned
            && supplied.is_none()
            && context.path() == &AssetPath::parse(super::TIDEWARDEN)
        {
            *supplied = player_mesh(primitive, buffers);
        }
    }
}

/// Leave other layouts to Bevy's normal loader. In particular, never
/// discard a morph target or a vertex stream when replacing a primitive.
fn player_mesh(primitive: &gltf::Primitive<'_>, buffers: &[Vec<u8>]) -> Option<Mesh> {
    if primitive.mode() != gltf::mesh::Mode::Triangles
        || primitive.indices()?.count() <= TARGET_TRIANGLES * 3
        || primitive.morph_targets().next().is_some()
        || primitive.attributes().count() != 6
    {
        return None;
    }
    let started = std::time::Instant::now();
    let reader = primitive.reader(|buffer| buffers.get(buffer.index()).map(Vec::as_slice));
    let positions: Vec<_> = reader.read_positions()?.collect();
    let indices: Vec<_> = reader.read_indices()?.into_u32().collect();
    let original = indices.len();
    let count = positions.len();
    if primitive
        .attributes()
        .any(|(_, attribute)| attribute.count() != count)
    {
        return None;
    }
    let (indices, order) = reduce(&positions, &indices, TARGET_TRIANGLES)?;

    // Every attribute, including the joint/weight pair, comes from the
    // same original vertex. Neither the bind pose nor the skeleton changes.
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_indices(Indices::U32(indices));
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, gather(positions, &order)?);
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_NORMAL,
        gather(reader.read_normals()?, &order)?,
    );
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_TANGENT,
        gather(reader.read_tangents()?, &order)?,
    );
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_UV_0,
        gather(reader.read_tex_coords(0)?.into_f32(), &order)?,
    );
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_JOINT_INDEX,
        VertexAttributeValues::Uint16x4(gather(reader.read_joints(0)?.into_u16(), &order)?),
    );
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_JOINT_WEIGHT,
        gather(reader.read_weights(0)?.into_f32(), &order)?,
    );
    info!(
        "Walk figure: surveyor {} -> {} triangles, {} -> {} vertices in {:.2} s",
        original / 3,
        mesh.indices()?.len() / 3,
        count,
        order.len(),
        started.elapsed().as_secs_f32()
    );
    Some(mesh)
}

fn gather<T: Copy>(values: impl IntoIterator<Item = T>, order: &[u32]) -> Option<Vec<T>> {
    let source: Vec<_> = values.into_iter().collect();
    order
        .iter()
        .map(|&i| source.get(i as usize).copied())
        .collect()
}

/// Preserve seams and open borders. Validate the indices before passing
/// them to meshoptimizer, which assumes a well-formed triangle list.
fn reduce(positions: &[[f32; 3]], indices: &[u32], target: usize) -> Option<(Vec<u32>, Vec<u32>)> {
    if indices.is_empty()
        || !indices.len().is_multiple_of(3)
        || indices.iter().any(|&i| i as usize >= positions.len())
        || positions.iter().flatten().any(|v| !v.is_finite())
    {
        return None;
    }
    let mut draw = meshopt::simplify_decoder(
        indices,
        positions,
        target * 3,
        RELATIVE_ERROR,
        meshopt::SimplifyOptions::LockBorder,
        None,
    );
    if draw.is_empty() || draw.len() >= indices.len() {
        return None;
    }
    meshopt::optimize_vertex_cache_in_place(&mut draw, positions.len());
    let mut vertices: Vec<_> = (0..u32::try_from(positions.len()).ok()?).collect();
    let used = meshopt::optimize_vertex_fetch_in_place(&mut draw, &mut vertices);
    vertices.truncate(used);
    Some((draw, vertices))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_skin_retains_the_border_and_reorders_all_streams_together() {
        let mut points = Vec::new();
        let mut indices = Vec::new();
        for row in 0..10_u32 {
            for col in 0..10 {
                points.push([col as f32, row as f32, 0.]);
                if col > 0 && row > 0 {
                    let i = row * 10 + col;
                    indices.extend([i - 11, i - 10, i, i - 11, i, i - 1]);
                }
            }
        }
        let (draw, order) = reduce(&points, &indices, 50).unwrap();
        assert!(draw.len() < indices.len());
        assert!(draw.iter().all(|&i| (i as usize) < order.len()));
        let uv = gather(points, &order).unwrap();
        let joints = gather(0..100, &order).unwrap();
        for (point, joint) in uv.iter().zip(&joints) {
            assert_eq!(point[1] * 10. + point[0], *joint as f32);
        }
        for i in 0..10 {
            for border in [i, 90 + i, i * 10, i * 10 + 9] {
                assert!(joints.contains(&border));
            }
        }
    }

    #[test]
    fn incomplete_input_falls_back_to_the_regular_loader() {
        let positions = [[0.; 3]; 3];
        assert!(reduce(&positions, &[0, 1, 3], 0).is_none());
        assert!(reduce(&positions, &[0, 1], 0).is_none());
        assert!(reduce(&[[f32::NAN; 3]; 3], &[0, 1, 2], 0).is_none());
        assert!(gather([1, 2], &[2]).is_none());
    }
}
