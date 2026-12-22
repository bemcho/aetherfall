//! Outlying shelves of basalt, with fractured undersides and windswept pine groves.
//! All scenery is below the playable deck. One mesh keeps it out of picking and shadow passes.

use bevy::{asset::RenderAssetUsages, light::NotShadowCaster, mesh::PrimitiveTopology, prelude::*};

use super::{SkyDeckAltitude, SkyRoot};

// Centres relative to the deck and shelf radii. Leave the eastern Watch route open.
const SHELVES: [(Vec3, f32); 10] = [
    (Vec3::new(-1_060., -144., -200.), 205.),
    (Vec3::new(-1_580., -230., 380.), 310.),
    (Vec3::new(-860., -125., 890.), 163.),
    (Vec3::new(-390., -310., 1_540.), 265.),
    (Vec3::new(415., -157., 1_080.), 185.),
    (Vec3::new(1_210., -193., 815.), 252.),
    (Vec3::new(1_970., -255., 540.), 129.),
    (Vec3::new(2_210., -285., -680.), 310.),
    (Vec3::new(1_550., -171., -1_030.), 148.),
    (Vec3::new(-1_820., -204., -970.), 217.),
];

pub(super) fn spawn(
    mut commands: Commands,
    roots: Query<Entity, Added<SkyRoot>>,
    deck: Res<SkyDeckAltitude>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for root in &roots {
        commands.spawn((
            Name::new("Outlying basalt shelves"),
            ChildOf(root),
            Transform::from_xyz(0., deck.0, 0.),
            Mesh3d(meshes.add(archipelago())),
            MeshMaterial3d(materials.add(StandardMaterial {
                unlit: true,
                ..default()
            })),
            NotShadowCaster,
            Visibility::Inherited,
            Pickable::IGNORE,
        ));
    }
}

#[derive(Default)]
struct Landscape {
    positions: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
}

impl Landscape {
    fn face(&mut self, a: Vec3, b: Vec3, c: Vec3, tint: Vec3) {
        let normal = (b - a).cross(c - a).normalize();
        let sun = normal.dot(Vec3::new(-0.56, 0.6, -0.57)).max(0.);
        let light = Vec3::new(0.52, 0.61, 0.73) + sun * Vec3::new(1., 0.76, 0.46);
        self.positions.extend([a, b, c].map(|v| v.to_array()));
        self.colors
            .extend([(tint * light).extend(1.).to_array(); 3]);
    }

    fn shelf(&mut self, center: Vec3, radius: f32, phase: f32) {
        // Clockwise in the x/z plane. Offset the keel to break the cone silhouette.
        let keel = center + radius * Vec3::new(phase.sin() * 0.37, -1.32, 0.12);
        let edge = |i: usize| {
            let angle = std::f32::consts::TAU * (i % 17) as f32 / 17.;
            let (z, x) = angle.sin_cos();
            let fracture = (angle * 7. + phase).sin();
            let out = Vec3::new(x, 0., z * 0.71) * (1. + 0.17 * fracture);
            let rim = center + radius * out;
            let ledge = rim + radius * (out * 0.05 - Vec3::Y * (0.09 + 0.03 * fracture));
            let base = center + radius * (out * 0.77 - Vec3::Y * (0.46 + 0.15 * fracture));
            (rim, ledge, base)
        };
        let rock = Vec3::new(0.105, 0.119, 0.15);
        let moss = Vec3::new(0.172, 0.214, 0.136);
        for i in 0..17 {
            let (a, b, c) = edge(i);
            let (d, e, f) = edge(i + 1);
            let band = rock * (0.84 + 0.19 * (phase + i as f32 * 4.).cos());
            self.face(center, d, a, moss * (0.8 + 0.2 * (phase + i as f32).sin()));
            self.face(a, d, b, moss * 0.78);
            self.face(b, d, e, band * 1.4);
            self.face(b, e, c, band);
            self.face(c, e, f, band * 0.82);
            self.face(c, f, keel, rock * 0.65);
        }
    }

    fn pine(&mut self, foot: Vec3, height: f32) {
        let tip = foot + Vec3::new(0.1, 1., 0.) * height;
        let needle = Vec3::new(0.04, 0.096, 0.089);
        let base = |i: usize| {
            let (z, x) = (std::f32::consts::TAU * (i % 5) as f32 / 5.).sin_cos();
            foot + Vec3::new(x, 0., z) * height * 0.22
        };
        for i in 0..5 {
            self.face(base(i), tip, base(i + 1), needle);
        }
    }
}

fn archipelago() -> Mesh {
    let mut land = Landscape::default();
    for (i, (center, radius)) in SHELVES.into_iter().enumerate() {
        let phase = i as f32 * 2.4;
        land.shelf(center, radius, phase);
        for j in 0..3 {
            let angle = phase + j as f32 * 0.64;
            let (z, x) = angle.sin_cos();
            let satellite = center + Vec3::new(1.43 * x, -0.35, z) * radius;
            land.shelf(satellite, radius * (0.13 + 0.06 * j as f32), angle);
        }
        for j in 0..36 {
            let angle = phase + j as f32 * 2.4;
            let (z, x) = angle.sin_cos();
            let offset = Vec3::new(0.56 * x, 0., 0.34 * z) * (0.68 + 0.32 * (angle * 3.).sin());
            land.pine(
                center + radius * offset,
                radius * (0.18 + 0.09 * angle.cos()),
            );
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, land.positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, land.colors)
    .with_computed_flat_normals()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shelves_surround_the_city_below_the_deck_with_finite_faces() {
        let mesh = archipelago();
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
        let mut quadrants = [false; 4];
        for (&[x, y, z], &normal) in positions.iter().zip(normals) {
            assert!(Vec3::from_array(normal).is_normalized());
            assert!(y < -50.);
            assert!(x.abs() > 600. || z.abs() > 400.);
            quadrants[usize::from(x > 0.) + 2 * usize::from(z > 0.)] = true;
        }
        assert!(quadrants.into_iter().all(|filled| filled));
    }
}
