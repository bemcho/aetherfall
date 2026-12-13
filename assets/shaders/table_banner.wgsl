// Forward cloth shader for Bevy 0.20 desktop mesh storage buffers. Both banners
// share the atlas and hem offsets. MeshTag selects offset 0 or 1.
// Use uncompressed local positions and atlas UVs, with prepass and shadows disabled.

struct View {
    clip_from_world: mat4x4<f32>,
}

// Match Bevy 0.20's entire Mesh record so instance indices use the correct stride.
struct Mesh {
    world_from_local: mat3x4<f32>,
    previous_world_from_local: mat3x4<f32>,
    local_from_world_transpose_a: mat2x4<f32>,
    local_from_world_transpose_b: f32,
    flags: u32,
    lightmap_uv_rect: vec2<u32>,
    first_vertex_index: u32,
    current_skin_index: u32,
    material_and_lightmap_bind_group_slot: u32,
    tag: u32,
    morph_descriptor_index: u32,
    metadata_index: u32,
}

struct BannerMotion {
    hem_m: vec2<f32>,
}

struct BannerVertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
    @location(2) uv: vec2<f32>,
}

struct BannerSurface {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@group(0) @binding(0) var<uniform> view: View;
@group(2) @binding(0) var<storage, read> meshes: array<Mesh>;
@group(3) @binding(0) var<uniform> motion: BannerMotion;
@group(3) @binding(1) var atlas: texture_2d<f32>;
@group(3) @binding(2) var atlas_sampler: sampler;

// The kit hem is at local y = 0. Keep the rod, straps and the cloth above this
// line fixed. The quadratic bend has zero slope at the attachment.
const PIN_HEIGHT_M: f32 = 21.5;
const MAX_HEM_M: f32 = 0.6;

@vertex
fn vertex(input: BannerVertex) -> BannerSurface {
    let mesh = meshes[input.instance_index];
    let local = vec4<f32>(input.position, 1.0);
    let world = vec3<f32>(
        dot(mesh.world_from_local[0], local),
        dot(mesh.world_from_local[1], local),
        dot(mesh.world_from_local[2], local),
    );
    let local_z_in_world = vec3<f32>(
        mesh.world_from_local[0].z,
        mesh.world_from_local[1].z,
        mesh.world_from_local[2].z,
    );
    let direction = local_z_in_world / max(length(local_z_in_world), 0.000001);
    let drop = clamp(1.0 - input.position.y / PIN_HEIGHT_M, 0.0, 1.0);
    let hem_m = clamp(motion.hem_m[min(mesh.tag, 1u)], -MAX_HEM_M, MAX_HEM_M);
    let displaced = world + direction * (hem_m * drop * drop);

    return BannerSurface(view.clip_from_world * vec4<f32>(displaced, 1.0), input.uv);
}

@fragment
fn fragment(surface: BannerSurface) -> @location(0) vec4<f32> {
    return textureSample(atlas, atlas_sampler, surface.uv);
}
