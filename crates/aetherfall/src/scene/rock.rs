//! Vigil's fracture follows the hinge. Each column stays on its own radial line.

use af_sim::Half;
use bevy::{asset::RenderAssetUsages, mesh::PrimitiveTopology, prelude::*};

use super::ROCK_BOTTOM_M;

const ACROSS: usize = 12;
const ALONG: usize = 6;
const RIM: usize = 2 * (ACROSS + ALONG);
const FRACTURE: [f32; ACROSS - 1] = [
    0.14, 0.42, 0.23, 0.11, 0.38, 0.47, 0.16, 0.31, 0.12, 0.44, 0.19,
];

pub(super) fn mesh(size: Vec3, half: Half, underside_drop_m: f32) -> Mesh {
    let extent = size * 0.5;
    let top = extent.y;
    let floor = ROCK_BOTTOM_M - underside_drop_m - extent.y;
    let above = top - floor;
    let below = floor + extent.y;
    let mut stone = Facets::default();
    let outline = rim(extent, half);
    let mut ring = outline;
    stone.cap(Vec3::Y * top, &ring);

    // Keep broad shoulders down to the pillar feet. Short drops between
    // longer cliff faces form shelves, then the base can taper freely.
    for (layer, (y, scale, scatter)) in [
        (top - above * 0.29, 0.97, 0.03),
        (top - above * 0.36, 0.88, 0.05),
        (top - above * 0.73, 0.87, 0.05),
        (floor, 0.78, 0.06),
        (floor - below * 0.14, 0.64, 0.08),
        (floor - below * 0.53, 0.58, 0.08),
        (floor - below * 0.84, 0.36, 0.10),
    ]
    .into_iter()
    .enumerate()
    {
        let next = std::array::from_fn(|i| {
            let grain = noise(half, layer, i);
            let mut radius = scale + scatter * grain;
            let mut shade = 0.88 + 0.09 * grain;
            if (1..ACROSS).contains(&i) {
                let cut = FRACTURE[i - 1] + 0.11 * grain;
                radius *= 1.0 - cut;
                shade = 1.22 - 0.88 * cut;
            }
            let height = match layer {
                6 => y + below * 0.14 * noise(half, 7, i),
                3 => floor,
                _ => y + grain * 0.8,
            };
            let p = outline[i].0;
            (Vec3::new(p.x * radius, height, p.z * radius), shade)
        });
        stone.join(&ring, &next);
        ring = next;
    }
    ring.reverse();
    stone.cap(Vec3::NEG_Y * extent.y, &ring);
    stone.finish()
}

type Ring = [(Vec3, f32); RIM];

fn rim(extent: Vec3, half: Half) -> Ring {
    std::array::from_fn(|i| (ring_top(extent, half, i), 1.0))
}

fn ring_top(extent: Vec3, half: Half, i: usize) -> Vec3 {
    let j = i % (ACROSS + ALONG);
    let (x, z) = if j < ACROSS {
        (1.0 - 2.0 * j as f32 / ACROSS as f32, 1.0)
    } else {
        (-1.0, 1.0 - 2.0 * (j - ACROSS) as f32 / ALONG as f32)
    };
    let hinge = match half {
        Half::North => 1.0,
        Half::South => -1.0,
    };
    let sign = if i < RIM / 2 { hinge } else { -hinge };
    extent * Vec3::new(sign * x, 1.0, sign * z)
}

fn noise(half: Half, layer: usize, column: usize) -> f32 {
    let seed = match half {
        Half::North => 0x7d35_91ab,
        Half::South => 0xbe42_064d,
    };
    let mut bits = seed ^ (layer * RIM + column) as u32;
    bits = (bits ^ (bits >> 16)).wrapping_mul(0x7feb_352d);
    bits = (bits ^ (bits >> 15)).wrapping_mul(0x846c_a68b);
    bits as f32 / u32::MAX as f32 * 2.0 - 1.0
}

#[derive(Default)]
struct Facets {
    positions: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
}

impl Facets {
    fn triangle(&mut self, points: [(Vec3, f32); 3]) {
        for (point, shade) in points {
            self.positions.push(point.to_array());
            self.colors.push([shade, shade, shade, 1.0]);
        }
    }

    fn cap(&mut self, centre: Vec3, ring: &Ring) {
        for i in 0..RIM {
            self.triangle([(centre, 0.8), ring[(i + 1) % RIM], ring[i]]);
        }
    }

    fn join(&mut self, upper: &Ring, lower: &Ring) {
        for i in 0..RIM {
            let j = (i + 1) % RIM;
            self.triangle([upper[i], upper[j], lower[i]]);
            self.triangle([upper[j], lower[j], lower[i]]);
        }
    }

    fn finish(self) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors)
        .with_computed_flat_normals()
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::collections::BTreeSet;

    use af_sim::{
        PillarId, Seat, SectionId, Sim, Target, data::GameData, map::SectionState,
        trace::ScriptedHit,
    };

    use super::super::{CORE_SIZE_M, RockLook, RockView, SectionView};
    use super::*;
    use crate::{
        convert,
        driver::Match,
        tests::{Scratch, game_app},
    };

    const SIZE: Vec3 = Vec3::new(56.0, 60.0, 26.0);

    fn drop_m() -> f32 {
        GameData::builtin().balance.fall.underside_drop_m as f32
    }

    fn positions(mesh: &Mesh) -> &[[f32; 3]] {
        mesh.attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap()
    }

    fn colors(body: &Mesh) -> &[[f32; 4]] {
        let Some(bevy::mesh::VertexAttributeValues::Float32x4(colors)) =
            body.attribute(Mesh::ATTRIBUTE_COLOR)
        else {
            panic!("expected rock vertex shades");
        };
        assert_eq!(colors.len(), positions(body).len());
        assert!(colors.iter().all(|color| color[3] == 1.0));
        colors
    }

    pub(in super::super) fn assert_torn(sim: &Sim, id: SectionId, body: &Mesh) {
        let section = &sim.sections()[usize::from(id.0)];
        let drop = sim.data().balance.fall.underside_drop_m as f32;
        assert_eq!(*body, mesh(SIZE, section.half, drop), "{id:?}");
        colors(body);
    }

    #[test]
    fn repeatable_but_distinct_halves() {
        let drop = drop_m();
        let north = mesh(SIZE, Half::North, drop);
        let south = mesh(SIZE, Half::South, drop);
        assert_eq!(north, mesh(SIZE, Half::North, drop));
        assert_eq!(south, mesh(SIZE, Half::South, drop));
        assert_ne!(positions(&north), positions(&south));
    }

    #[test]
    fn bounded_closed_outward_facets_within_budget() {
        for half in [Half::North, Half::South] {
            let body = mesh(SIZE, half, drop_m());
            let vertices = positions(&body);
            assert_eq!(body.primitive_topology(), PrimitiveTopology::TriangleList);
            assert!(body.indices().is_none());
            assert_eq!(vertices.len() % 3, 0);
            assert!(vertices.len() / 3 <= 600);
            let normals = body
                .attribute(Mesh::ATTRIBUTE_NORMAL)
                .unwrap()
                .as_float3()
                .unwrap();
            assert_eq!(vertices.len(), normals.len());
            let mut edges = BTreeSet::new();
            let mut volume = 0.0;
            let faces = vertices.as_chunks::<3>().0;
            for (face, flat) in faces.iter().zip(normals.as_chunks::<3>().0) {
                let [a, b, c] = face.map(Vec3::from_array);
                let normal = (b - a).cross(c - a).normalize();
                for &n in flat {
                    assert!(normal.abs_diff_eq(Vec3::from_array(n), 1e-5));
                }
                for (p, q) in [(a, b), (b, c), (c, a)] {
                    assert!(p.abs().cmple(SIZE * 0.5).all());
                    assert!(edges.insert((
                        p.to_array().map(f32::to_bits),
                        q.to_array().map(f32::to_bits)
                    )));
                }
                volume += a.dot(b.cross(c));
            }
            // Opposite edge pairs fix relative winding. Signed volume fixes its direction.
            assert!(volume > 0.0);
            for &(a, b) in &edges {
                assert!(edges.contains(&(b, a)));
            }
        }
    }

    fn lower_ring(body: &Mesh, layer: usize) -> Ring {
        let points = positions(body);
        let shades = colors(body);
        // After the top fan, each wall quad's third vertex is its lower left corner.
        std::array::from_fn(|column| {
            let i = 3 * RIM + 6 * (layer * RIM + column) + 2;
            (Vec3::from_array(points[i]), shades[i][0])
        })
    }

    fn spread(values: impl Iterator<Item = f32> + Clone) -> f32 {
        values.clone().reduce(f32::max).unwrap() - values.reduce(f32::min).unwrap()
    }

    #[test]
    fn hinge_depth_repeatedly_reverses_and_varies_more_than_the_back() {
        for (half, hinge) in [(Half::North, 1.0), (Half::South, -1.0)] {
            let body = mesh(SIZE, half, drop_m());
            for layer in [0, 3] {
                let ring = lower_ring(&body, layer);
                let front = &ring[1..ACROSS];
                let back = &ring[RIM / 2 + 1..RIM / 2 + ACROSS];
                assert!(front.iter().all(|(p, _)| p.z * hinge > 0.0));
                assert!(back.iter().all(|(p, _)| p.z * hinge < 0.0));
                let relief = |side: &[(Vec3, f32)]| spread(side.iter().map(|(p, _)| p.z));
                assert!(relief(front) > relief(back) + 1.0);
                let reversals = front
                    .array_windows::<3>()
                    .filter(|[a, b, c]| (b.0.z - a.0.z) * (c.0.z - b.0.z) < 0.0)
                    .count();
                assert!(reversals >= 4, "{half:?} layer {layer}: {reversals}");
            }
        }
    }

    #[test]
    fn restrained_greys_darken_in_deep_cuts() {
        for half in [Half::North, Half::South] {
            let body = mesh(SIZE, half, drop_m());
            for &[r, g, b, _] in colors(&body) {
                assert!(r == g && g == b && (0.70..=1.23).contains(&r));
            }
            let mut ring = lower_ring(&body, 3);
            let hinge = &mut ring[1..ACROSS];
            // The deepest cut sits closest to the centre of the rock.
            hinge.sort_by(|a, b| a.0.z.abs().total_cmp(&b.0.z.abs()));
            let deep = hinge.first().unwrap().1;
            let shallow = hinge.last().unwrap().1;
            assert!(shallow - deep > 0.15);
        }
    }

    #[test]
    fn underside_rim_has_metres_of_height_variation() {
        for half in [Half::North, Half::South] {
            let body = mesh(SIZE, half, drop_m());
            let bottom = lower_ring(&body, 6);
            assert!(spread(bottom.iter().map(|(p, _)| p.y)) > 3.0);
        }
    }

    #[test]
    fn only_vigils_two_rocks_change_in_the_pilot() {
        for look in [RockLook::Box, RockLook::Torn] {
            let scratch = Scratch::new(&format!("rock-look-{look:?}"));
            let mut app = game_app(&scratch, &[]);
            assert!(!app.world().contains_resource::<RockLook>());
            if look == RockLook::Torn {
                app.insert_resource(look);
            }
            app.update();
            let world = app.world_mut();
            let mut rocks = world.query::<(&RockView, &Mesh3d, &GlobalTransform)>();
            let sim = &world.resource::<Match>().sim;
            let meshes = world.resource::<Assets<Mesh>>();
            let mut changed = Vec::new();
            assert_eq!(rocks.iter(world).count(), 14);
            for (view, handle, global) in rocks.iter(world) {
                let section = &sim.sections()[usize::from(view.0.0)];
                let island = &sim.islands()[usize::from(section.island.0)];
                let slab = convert::section_slab(island, section);
                let [w, h, d] = slab.size;
                let body = meshes.get(&handle.0).unwrap();
                if *body != Mesh::from(Cuboid::new(w - 4.0, 64.0 - h, d - 4.0)) {
                    changed.push(view.0);
                    assert_eq!(island.name, "Vigil");
                    assert_torn(sim, view.0, body);
                    assert_vigil_clearance(sim, section, body, global);
                }
            }
            changed.sort();
            match look {
                RockLook::Box => assert!(changed.is_empty()),
                RockLook::Torn => assert_eq!(changed, [SectionId(4), SectionId(5)]),
            }
        }
    }

    fn assert_vigil_clearance(
        sim: &Sim,
        section: &af_sim::map::Section,
        body: &Mesh,
        global: &GlobalTransform,
    ) {
        let island = &sim.islands()[usize::from(section.island.0)];
        let slab = convert::section_slab(island, section);
        let deck = convert::metres(island.deck_alt);
        let top = deck - slab.size[1];
        let floor = deck - sim.data().balance.fall.underside_drop_m as f32;
        let vertices: Vec<_> = positions(body)
            .iter()
            .map(|&p| global.transform_point(Vec3::from_array(p)))
            .collect();
        let hinge = convert::metres(island.centre.y);
        for p in &vertices {
            match section.half {
                Half::North => assert!(p.z < hinge),
                Half::South => assert!(p.z > hinge),
            }
        }
        for x in [-28.0, 28.0] {
            for z in [-13.0, 13.0] {
                assert!(vertices.contains(&Vec3::new(slab.centre[0] + x, top, slab.centre[2] + z)));
            }
        }

        let pillars = sim.pillars().iter().filter(|p| p.section == section.id);
        let cores = sim.anchors().iter().filter(|a| a.section == section.id);
        assert_eq!(pillars.clone().count(), 2);
        assert_eq!(
            cores.clone().count(),
            usize::from(section.half == Half::North)
        );
        let supports = pillars.map(|p| (p.pos, 2.0));
        let cubes = cores.map(|a| (a.pos, CORE_SIZE_M / 2.0));
        for (pos, radius) in supports.chain(cubes) {
            let [dx, dz] = convert::part_offset(island, section, pos);
            let x = slab.centre[0] + dx;
            let z = slab.centre[2] + dz;
            // The whole support prism starts under the lid. No wall or base
            // triangle may enter it, even between the rings.
            assert!(dx.abs() + radius < 28.0 && dz.abs() + radius < 13.0);
            for face in vertices.as_chunks::<3>().0 {
                assert!(
                    face.iter().all(|p| p.y == top)
                        || face.iter().all(|p| p.y <= floor)
                        || face.iter().all(|p| p.x < x - radius)
                        || face.iter().all(|p| p.x > x + radius)
                        || face.iter().all(|p| p.z < z - radius)
                        || face.iter().all(|p| p.z > z + radius),
                    "{face:?} intersects the support at ({x}, {z})"
                );
            }
        }
    }

    fn vigil_fall(scratch: &Scratch, look: RockLook) -> App {
        let mut app = game_app(scratch, &[]);
        if look == RockLook::Torn {
            app.insert_resource(look);
        }
        app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            std::time::Duration::ZERO,
        ));
        {
            let mut game = app.world_mut().resource_mut::<Match>();
            for (pillar, start) in [(8, 100), (9, 300)] {
                game.log
                    .setup
                    .scenario
                    .hits
                    .extend((0..10).map(|i| ScriptedHit {
                        tick: start + i * 80,
                        target: Target::Pillar(PillarId(pillar)),
                        hp: 160,
                        by: Seat::West,
                    }));
            }
            game.sim = Sim::new(GameData::builtin(), &game.log.setup).unwrap();
        }
        app.update();
        app
    }

    #[test]
    fn torn_rock_leans_falls_and_despawns_without_changing_the_replay() {
        let scratch = Scratch::new("vigil-torn-fall");
        let control = Scratch::new("vigil-box-fall");
        let mut pilot = vigil_fall(&scratch, RockLook::Torn);
        let mut boxes = vigil_fall(&control, RockLook::Box);
        let world = pilot.world_mut();
        let (rock, _, parent, local) = world
            .query::<(Entity, &RockView, &ChildOf, &Transform)>()
            .iter(world)
            .find(|(_, view, _, _)| view.0 == SectionId(4))
            .unwrap();
        let root = parent.parent();
        let local = *local;
        assert_eq!(world.get::<SectionView>(root).unwrap().0, SectionId(4));
        for tick in [901, 1500, 1800] {
            for app in [&mut pilot, &mut boxes] {
                let sim = &mut app.world_mut().resource_mut::<Match>().sim;
                while sim.tick() < tick {
                    sim.step(&[]);
                }
                app.update();
            }
            let world = pilot.world();
            let sim = &world.resource::<Match>().sim;
            assert_eq!(
                sim.state_hash(),
                boxes.world().resource::<Match>().sim.state_hash()
            );
            if tick == 1800 {
                assert_eq!(sim.sections()[4].state, SectionState::Gone);
                assert!(world.get_entity(root).is_err());
                assert!(world.get_entity(rock).is_err());
                continue;
            }
            let section = world.get::<GlobalTransform>(root).unwrap();
            assert_ne!(section.rotation(), Quat::IDENTITY);
            if tick == 1500 {
                assert!(matches!(
                    sim.sections()[4].state,
                    SectionState::Falling { .. }
                ));
                assert!(section.translation().y < 380.0);
            }
            let at = world.get::<GlobalTransform>(rock).unwrap();
            assert_eq!(at.rotation(), section.rotation());
            assert!(
                at.translation()
                    .abs_diff_eq(section.transform_point(local.translation), 0.001)
            );
        }
    }
}
