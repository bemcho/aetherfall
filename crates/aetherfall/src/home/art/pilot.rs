//! Render the Table kit pilots on an existing Home geometry root.

use std::iter;

use bevy::{prelude::*, world_serialization::WorldAsset};

use super::{
    assets::{KitTier, TableKit},
    layout::{Anchor, ArtError, Atlas, ModuleId, TableArt, resolve},
};
use crate::home::layout::{Place, TableLayout};

// Both pipe meshes have the same base-centred frame and flange bounds.
const PIPE_BOUNDS: [Vec3; 2] = [Vec3::new(-5.0, 0.0, -5.0), Vec3::new(5.0, 16.0, 5.0)];

#[derive(Clone)]
struct PilotMeshes {
    medium: Handle<Mesh>,
    low: Handle<Mesh>,
}

impl PilotMeshes {
    fn mesh(&self, tier: KitTier) -> &Handle<Mesh> {
        match tier {
            KitTier::Medium => &self.medium,
            KitTier::Low => &self.low,
        }
    }

    fn part(&self, bounds: [Vec3; 2]) -> (Mesh3d, PilotLod) {
        (
            Mesh3d(self.medium.clone()),
            PilotLod {
                meshes: self.clone(),
                tier: KitTier::Medium,
                bounds,
            },
        )
    }
}

/// Cache one prepared kit across Home visits, alongside the loaded TableKit.
#[derive(Resource)]
pub(in crate::home) struct PilotKit {
    hall_bay: PilotMeshes,
    tank: PilotMeshes,
    pipe: PilotMeshes,
    masonry: Handle<StandardMaterial>,
    metal: Handle<StandardMaterial>,
}

impl PilotKit {
    /// Prepare once after the shared loader reports Ready. Errors leave the grey scene intact.
    pub(in crate::home) fn prepare(
        kit: &TableKit,
        scenes: &Assets<WorldAsset>,
        materials: &mut Assets<StandardMaterial>,
    ) -> Result<Self, String> {
        let hall_bay = kit_meshes(kit, scenes, ModuleId::HallBay)?;
        let tank = kit_meshes(kit, scenes, ModuleId::Tank)?;
        let pipe = kit_meshes(kit, scenes, ModuleId::Pipe)?;
        let masonry = kit_material(kit, Atlas::Masonry)?;
        let metal = kit_material(kit, Atlas::Metal)?;
        Ok(Self {
            hall_bay,
            tank,
            pipe,
            masonry: materials.add(masonry),
            metal: materials.add(metal),
        })
    }

    /// Mount once for a live root on SwapToKit. The WeighHouse entity is the
    /// existing grey PlaceView and a direct child of the identity geometry root.
    pub(in crate::home) fn mount(
        &self,
        commands: &mut Commands,
        geometry_root: Entity,
        weigh_house: Entity,
        art: &TableArt,
        table: &TableLayout,
    ) -> Result<(), ArtError> {
        let placements = art
            .instances
            .iter()
            .filter_map(|instance| {
                let meshes = match instance.module.id {
                    ModuleId::HallBay => &self.hall_bay,
                    ModuleId::Tank => &self.tank,
                    _ => return None,
                };
                Some(resolve(instance, table).map(|pose| (instance, meshes, pose)))
            })
            .collect::<Result<Vec<_>, _>>()?;

        let mut weigh_house = Some(weigh_house);
        for (instance, meshes, pose) in placements {
            let material = match instance.module.atlas {
                Atlas::Masonry => &self.masonry,
                Atlas::Metal => &self.metal,
            };
            let bounds = instance
                .module
                .bounds_m
                .map(|[east, south, up]| Vec3::new(east, up, south));
            let bundle = (
                Name::new(instance.id.clone()),
                meshes.part(bounds),
                MeshMaterial3d(material.clone()),
                pose,
            );

            if instance.module.id == ModuleId::HallBay
                && matches!(&instance.anchor, Anchor::Place(Place::WeighHouse))
                && let Some(place) = weigh_house.take()
            {
                // Replace the opaque grey box on the same semantic place entity.
                commands.entity(place).insert(bundle);
            } else {
                let part = commands
                    .spawn((bundle, ChildOf(geometry_root), Pickable::IGNORE))
                    .id();
                if instance.module.id == ModuleId::Tank
                    && instance.id == "hanging_tank_pilot"
                    && matches!(&instance.anchor, Anchor::Underside)
                    && let Some(support) = tank_support_pose(pose, bounds, table)
                {
                    commands.spawn((
                        Name::new("hanging_tank_support"),
                        self.pipe.part(PIPE_BOUNDS),
                        MeshMaterial3d(self.metal.clone()),
                        support,
                        ChildOf(part),
                        Pickable::IGNORE,
                    ));
                }
            }
        }
        Ok(())
    }
}

/// Fit the pipe in tank-local space so the cap and pipe share a transform at either tier.
fn tank_support_pose(
    tank: Transform,
    [min, max]: [Vec3; 2],
    table: &TableLayout,
) -> Option<Transform> {
    let slab_bottom = table.deck.top_alt_m as f32 - table.deck.thickness_m as f32;
    let mut cap = min.lerp(max, 0.5);
    cap.y = max.y;
    let gap = slab_bottom - tank.transform_point(cap).y;
    (gap > 0.0).then(|| {
        // Fit the flange to a quarter of the tank's narrower horizontal span.
        let width = (max.x - min.x).min(max.z - min.z) * 0.25;
        let radial_scale = width / (PIPE_BOUNDS[1].x - PIPE_BOUNDS[0].x);
        let length_scale = gap / tank.scale.y / PIPE_BOUNDS[1].y;
        Transform::from_translation(cap).with_scale(Vec3::new(
            radial_scale,
            length_scale,
            radial_scale,
        ))
    })
}

fn kit_meshes(
    kit: &TableKit,
    scenes: &Assets<WorldAsset>,
    module: ModuleId,
) -> Result<PilotMeshes, String> {
    let name = module.as_str();
    let pair = kit
        .models
        .get(name)
        .ok_or_else(|| format!("Table kit is missing {name}"))?;
    let mesh = |tier| {
        scenes
            .get(pair.scene(tier))
            .and_then(pilot_primitive)
            .ok_or_else(|| format!("Table kit {name} {tier:?} needs one untransformed primitive"))
    };
    Ok(PilotMeshes {
        medium: mesh(KitTier::Medium)?,
        low: mesh(KitTier::Low)?,
    })
}

fn pilot_primitive(scene: &WorldAsset) -> Option<Handle<Mesh>> {
    let world = &scene.world;
    let mut primitives = world.try_query::<(Entity, &Mesh3d)>()?;
    let (entity, mesh) = primitives.single(world).ok()?;
    // The pilot exports have identity node poses. Check the Bevy scene root,
    // node and primitive so a loader coordinate conversion cannot slip through.
    let mut hierarchy = iter::successors(Some(entity), |&entity| {
        world.get::<ChildOf>(entity).map(ChildOf::parent)
    });
    hierarchy
        .all(|entity| world.get::<Transform>(entity) == Some(&Transform::IDENTITY))
        .then(|| mesh.0.clone())
}

fn kit_material(kit: &TableKit, atlas: Atlas) -> Result<StandardMaterial, String> {
    let names = match atlas {
        Atlas::Masonry => ["masonry_base", "masonry_normal", "masonry_orm"],
        Atlas::Metal => ["metal_base", "metal_normal", "metal_orm"],
    };
    let [base, normal, orm] = names.map(|name| {
        kit.textures
            .get(name)
            .cloned()
            .ok_or_else(|| format!("Table kit is missing {name}"))
    });
    let (base, normal, orm) = (base?, normal?, orm?);
    Ok(StandardMaterial {
        base_color_texture: Some(base),
        normal_map_texture: Some(normal),
        occlusion_texture: Some(orm.clone()),
        metallic_roughness_texture: Some(orm),
        metallic: 1.0,
        perceptual_roughness: 1.0,
        ..default()
    })
}

#[derive(Component)]
pub(in crate::home) struct PilotLod {
    meshes: PilotMeshes,
    tier: KitTier,
    bounds: [Vec3; 2],
}

impl PilotLod {
    fn set_tier(&mut self, mesh: &mut Mesh3d, tier: KitTier) {
        if tier != self.tier {
            mesh.0.clone_from(self.meshes.mesh(tier));
            self.tier = tier;
        }
    }
}

/// Run in Home after camera update and transform propagation.
pub(in crate::home) fn update_pilot_lods(
    cameras: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    mut parts: Query<(&GlobalTransform, &mut PilotLod, &mut Mesh3d)>,
) {
    let mut active = cameras.iter().filter(|(camera, _)| camera.is_active);
    let Some((camera, eye)) = active.next() else {
        return;
    };
    if active.next().is_some() {
        return;
    }

    for (pose, mut part, mut mesh) in &mut parts {
        let Some(diameter) = projected_diameter(camera, eye, pose, part.bounds) else {
            continue;
        };
        let tier = part.tier.for_diameter_px(diameter);
        part.set_tier(&mut mesh, tier);
    }
}

fn projected_diameter(
    camera: &Camera,
    eye: &GlobalTransform,
    pose: &GlobalTransform,
    [min, max]: [Vec3; 2],
) -> Option<f32> {
    let mut screen_min = Vec2::splat(f32::INFINITY);
    let mut screen_max = Vec2::splat(f32::NEG_INFINITY);
    for x in [min.x, max.x] {
        for y in [min.y, max.y] {
            for z in [min.z, max.z] {
                let world = pose.transform_point(Vec3::new(x, y, z));
                let screen = camera.world_to_viewport(eye, world).ok()?;
                screen_min = screen_min.min(screen);
                screen_max = screen_max.max(screen);
            }
        }
    }
    let diameter = (screen_max - screen_min).max_element() * camera.target_scaling_factor()?;
    diameter.is_finite().then_some(diameter)
}

#[cfg(test)]
mod tests {
    use bevy::camera::{CameraProjection, RenderTargetInfo};

    use super::*;
    use crate::home::{
        art::layout::{TABLE_ART_RON, parse_table_art},
        layout::builtin_table,
        scene::PlaceView,
    };

    #[test]
    fn pilot_extracts_the_render_primitive_and_rejects_pose_or_shape_mismatches() {
        let mut meshes = Assets::<Mesh>::default();
        let handle = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
        let mut scene = WorldAsset::new(World::new());
        let root = scene.world.spawn(Transform::IDENTITY).id();
        let node = scene.world.spawn((Transform::IDENTITY, ChildOf(root))).id();
        scene.world.spawn((Mesh3d(handle.clone()), ChildOf(node)));
        assert_eq!(pilot_primitive(&scene), Some(handle.clone()));

        scene
            .world
            .entity_mut(root)
            .insert(Transform::from_rotation(Quat::from_rotation_y(
                std::f32::consts::PI,
            )));
        assert!(pilot_primitive(&scene).is_none());
        scene.world.entity_mut(root).insert(Transform::IDENTITY);
        scene.world.spawn(Mesh3d(handle));
        assert!(pilot_primitive(&scene).is_none());
    }

    #[test]
    fn pilot_replaces_the_existing_place_and_tears_down_with_its_root() {
        let table = builtin_table();
        let art = parse_table_art(TABLE_ART_RON, &table).unwrap();
        let mut world = World::new();
        let mut meshes = Assets::<Mesh>::default();
        let mut materials = Assets::<StandardMaterial>::default();
        let cube = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
        let tank_mesh = Mesh::from(Cuboid::new(28.0, 44.0, 28.0)).translated_by(Vec3::Y * 22.0);
        let pipe_mesh = Mesh::from(Cuboid::new(10.0, 16.0, 10.0)).translated_by(Vec3::Y * 8.0);
        let kit = PilotKit {
            hall_bay: PilotMeshes {
                medium: meshes.add(Cuboid::new(36.0, 33.0, 30.0)),
                low: cube.clone(),
            },
            tank: PilotMeshes {
                medium: meshes.add(tank_mesh.clone()),
                low: meshes.add(tank_mesh),
            },
            pipe: PilotMeshes {
                medium: meshes.add(pipe_mesh.clone()),
                low: meshes.add(pipe_mesh),
            },
            masonry: materials.add(StandardMaterial::default()),
            metal: materials.add(StandardMaterial::default()),
        };
        let root = world.spawn(Transform::IDENTITY).id();
        let place = world
            .spawn((
                PlaceView(Place::WeighHouse),
                Mesh3d(cube),
                MeshMaterial3d(materials.add(Color::WHITE)),
                Transform::from_scale(Vec3::new(120.0, 40.0, 80.0)),
                ChildOf(root),
            ))
            .id();

        kit.mount(&mut world.commands(), root, place, &art, &table)
            .unwrap();
        world.flush();
        let mut parts =
            world.query::<(Entity, &Name, &Mesh3d, &MeshMaterial3d<StandardMaterial>)>();
        assert_eq!(parts.iter(&world).count(), 3);
        let mut support = None;
        for (entity, id, mesh, material) in parts.iter(&world) {
            if id.as_str() == "hanging_tank_support" {
                support = Some(entity);
                assert_eq!(world.get::<Pickable>(entity), Some(&Pickable::IGNORE));
                assert_eq!(material.0, kit.metal);
                assert_eq!(mesh.0, kit.pipe.medium);
                continue;
            }
            let instance = art
                .instances
                .iter()
                .find(|row| row.id == id.as_str())
                .unwrap();
            assert_eq!(world.get::<ChildOf>(entity).unwrap().parent(), root);
            assert_eq!(
                world.get::<Transform>(entity),
                Some(&resolve(instance, &table).unwrap())
            );
            if entity == place {
                assert_eq!(world.get::<PlaceView>(entity).unwrap().0, Place::WeighHouse);
                assert_eq!(mesh.0, kit.hall_bay.medium);
                assert_eq!(material.0, kit.masonry);
            } else {
                assert!(world.get::<PlaceView>(entity).is_none());
                assert_eq!(world.get::<Pickable>(entity), Some(&Pickable::IGNORE));
                assert_eq!(mesh.0, kit.tank.medium);
                assert_eq!(material.0, kit.metal);
            }
        }
        let support = support.expect("a support for the lowered tank");
        let tank = world.get::<ChildOf>(support).unwrap().parent();
        assert_eq!(
            world.get::<Name>(tank).unwrap().as_str(),
            "hanging_tank_pilot"
        );

        let cap_height = art.modules[&ModuleId::Tank].bounds_m[1][2];
        let slab_bottom = table.deck.top_alt_m as f32 - table.deck.thickness_m as f32;
        let mut lods = world.query::<(&mut PilotLod, &mut Mesh3d)>();
        for tier in [KitTier::Medium, KitTier::Low, KitTier::Medium] {
            for (entity, meshes) in [(tank, &kit.tank), (support, &kit.pipe)] {
                let (mut lod, mut mesh) = lods.get_mut(&mut world, entity).unwrap();
                lod.set_tier(&mut mesh, tier);
                assert_eq!(&mesh.0, meshes.mesh(tier));
            }
            let tank_pose = *world.get::<Transform>(tank).unwrap();
            let cap = tank_pose.transform_point(Vec3::Y * cap_height);
            let support_pose = GlobalTransform::from(tank_pose)
                .mul_transform(*world.get::<Transform>(support).unwrap());
            assert_eq!(support_pose.transform_point(Vec3::ZERO), cap, "{tier:?}");
            assert_eq!(
                support_pose.transform_point(Vec3::Y * PIPE_BOUNDS[1].y),
                Vec3::new(cap.x, slab_bottom, cap.z),
                "{tier:?}"
            );
        }
        world.despawn(root);
        assert_eq!(parts.iter(&world).count(), 0);
    }

    #[test]
    fn pilot_projection_drives_hysteresis_in_physical_pixels() {
        let lens = PerspectiveProjection {
            fov: std::f32::consts::FRAC_PI_2,
            aspect_ratio: 1.0,
            ..default()
        };
        let mut camera = Camera::default();
        camera.computed.clip_from_view = lens.get_clip_from_view();
        camera.computed.target_info = Some(RenderTargetInfo {
            physical_size: UVec2::splat(1_000),
            scale_factor: 2.0,
        });
        let eye = GlobalTransform::IDENTITY;
        let bounds = [Vec3::splat(-0.5), Vec3::splat(0.5)];
        let diameter = |depth: f32| {
            let pose = GlobalTransform::from(Transform::from_xyz(0.0, 0.0, -depth));
            projected_diameter(&camera, &eye, &pose, bounds).unwrap()
        };
        let mut tier = KitTier::Medium;
        for (depth, expected) in [
            (11.0, KitTier::Medium),
            (14.0, KitTier::Low),
            (11.0, KitTier::Low),
            (9.0, KitTier::Medium),
        ] {
            tier = tier.for_diameter_px(diameter(depth));
            assert_eq!(tier, expected);
        }
        assert!(projected_diameter(&Camera::default(), &eye, &eye, bounds).is_none());
    }
}
