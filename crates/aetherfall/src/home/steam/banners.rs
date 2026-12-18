//! Cloth mounted to the grey-box Weigh House for the Rock City preview.

use bevy::{
    asset::RenderAssetUsages,
    color::ColorToComponents,
    light::NotShadowCaster,
    mesh::{Indices, PrimitiveTopology, VertexAttributeValues},
    prelude::*,
};

use crate::{
    AppState,
    home::{
        OldCity,
        layout::{Place, TableLayout},
    },
};

// Extra vertices on both sides of the gold trim keep its edge narrow.
const ACROSS: [f32; 7] = [-0.5, -0.40, -0.37, 0.0, 0.37, 0.40, 0.5];
// Shallow valleys inside the trim frame a broad ridge. Keep both outer edges straight.
const FOLD_M: [f32; ACROSS.len()] = [0.0, -0.10, -0.10, 0.22, -0.10, -0.10, 0.0];
const DROP: [f32; 10] = [0.0, 0.06, 0.09, 0.25, 0.45, 0.65, 0.82, 0.92, 0.95, 1.0];
const REST_HEM_M: f32 = 2.5;

#[derive(Component)]
struct Banner;

pub(super) struct Banners {
    meshes: [Handle<Mesh>; 2],
    material: Handle<StandardMaterial>,
    hem_m: [f32; 2],
}

impl Banners {
    pub(super) fn spawn(
        commands: &mut Commands,
        layout: &TableLayout,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
    ) -> Self {
        let hall = layout.place_box(Place::WeighHouse);
        let [east, south] = hall.centre_m.map(|value| value as f32);
        let [width, depth, height] = hall.size_m.map(|value| value as f32);
        let mount_y = layout.foot_alt_m(hall) + 0.90 * height;
        let mount_z = south + 0.5 * depth + 1.5;
        let material = materials.add(StandardMaterial {
            double_sided: true,
            cull_mode: None,
            perceptual_roughness: 0.9,
            ..default()
        });
        let cloth = cloth_mesh(0.15 * width, 0.74 * height);
        let meshes = [-1.0, 1.0].map(|side| {
            let mesh = meshes.add(cloth.clone());
            commands.spawn((
                Banner,
                Mesh3d(mesh.clone()),
                MeshMaterial3d(material.clone()),
                Transform::from_xyz(east + side * 0.35 * width, mount_y, mount_z),
                Visibility::Inherited,
                Pickable::IGNORE,
                NotShadowCaster,
                DespawnOnExit(AppState::Home),
                OldCity,
            ));
            mesh
        });
        Self {
            meshes,
            material,
            hem_m: [0.0; 2],
        }
    }

    pub(super) fn pose(&mut self, meshes: &mut Assets<Mesh>, hem_m: [f32; 2]) {
        for ((handle, previous), hem) in self.meshes.iter().zip(&mut self.hem_m).zip(hem_m) {
            if *previous == hem {
                continue;
            }
            let mut mesh = meshes.get_mut(handle).expect("Home owns the banner mesh");
            let Some(VertexAttributeValues::Float32x3(positions)) =
                mesh.attribute_mut(Mesh::ATTRIBUTE_POSITION)
            else {
                unreachable!("banner mesh has three-component positions");
            };
            let (rows, _) = positions.as_chunks_mut::<{ ACROSS.len() }>();
            for (drop, row) in DROP.into_iter().zip(rows) {
                for (position, fold) in row.iter_mut().zip(FOLD_M) {
                    position[2] = cloth_depth(drop, fold, hem);
                }
            }
            mesh.compute_area_weighted_normals();
            *previous = hem;
        }
    }

    pub(super) fn release(
        &self,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
    ) {
        for mesh in &self.meshes {
            meshes.remove(mesh.id());
        }
        materials.remove(self.material.id());
    }
}

fn cloth_depth(drop: f32, fold: f32, hem: f32) -> f32 {
    // Ease folds out of the pin and back to the hem, independently of sway.
    let taper = 4.0 * drop * (1.0 - drop);
    let rest = REST_HEM_M * drop + fold * taper * taper;
    rest + hem * drop * drop
}

fn cloth_mesh(width: f32, length: f32) -> Mesh {
    let positions: Vec<_> = DROP
        .into_iter()
        .flat_map(|drop| {
            ACROSS.into_iter().zip(FOLD_M).map(move |(across, fold)| {
                // The centre hangs lower than the corners of the hem.
                let point = 1.0 - 0.18 * across.abs();
                [
                    width * across,
                    -length * drop * point,
                    cloth_depth(drop, fold, 0.0),
                ]
            })
        })
        .collect();
    let dark = Color::srgb(0.13, 0.17, 0.24).to_linear().to_f32_array();
    let gold = Color::srgb(0.76, 0.54, 0.23).to_linear().to_f32_array();
    let colors: Vec<_> = DROP
        .into_iter()
        .flat_map(|drop| {
            ACROSS.map(|across| {
                if across.abs() >= 0.40 || !(0.07..0.94).contains(&drop) {
                    gold
                } else {
                    dark
                }
            })
        })
        .collect();
    let columns = ACROSS.len() as u16;
    let mut indices = Vec::new();
    for row in 0..DROP.len() as u16 - 1 {
        for column in 0..columns - 1 {
            let top_left = row * columns + column;
            let bottom_left = top_left + columns;
            indices.extend_from_slice(&[
                top_left,
                bottom_left,
                top_left + 1,
                top_left + 1,
                bottom_left,
                bottom_left + 1,
            ]);
        }
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U16(indices));
    mesh.compute_area_weighted_normals();
    mesh
}

#[cfg(test)]
mod tests {
    use bevy::input::ButtonState;
    use gt_settings::{OpenSettings, SetReduceMotion, SettingsOpen};

    use super::*;
    use crate::{
        home::{HomeLook, driver::HomeGame},
        pause::MatchPhase,
        tests::{Scratch, key, launch_app_with, tap},
    };

    fn banner_ids(world: &mut World) -> Vec<Entity> {
        let mut ids: Vec<_> = world
            .query_filtered::<Entity, With<Banner>>()
            .iter(world)
            .collect();
        ids.sort_unstable_by(|&a, &b| {
            let x = |id| world.get::<Transform>(id).unwrap().translation.x;
            x(a).total_cmp(&x(b))
        });
        ids
    }

    fn vertices(world: &World, ids: [Entity; 2]) -> [Vec<[f32; 3]>; 2] {
        ids.map(|id| {
            let handle = &world.get::<Mesh3d>(id).unwrap().0;
            let mesh = world.resource::<Assets<Mesh>>().get(handle).unwrap();
            let Some(VertexAttributeValues::Float32x3(positions)) =
                mesh.attribute(Mesh::ATTRIBUTE_POSITION)
            else {
                panic!("expected a three-dimensional cloth mesh");
            };
            positions.clone()
        })
    }

    fn hem_offsets(positions: &[Vec<[f32; 3]>; 2]) -> [f32; 2] {
        positions
            .each_ref()
            .map(|vertices| vertices.last().unwrap()[2] - REST_HEM_M)
    }

    fn rest_depths() -> Vec<f32> {
        let mesh = cloth_mesh(18.0, 29.6);
        let Some(VertexAttributeValues::Float32x3(positions)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("expected cloth positions");
        };
        positions.iter().map(|vertex| vertex[2]).collect()
    }

    #[test]
    fn resting_folds_leave_the_pin_hem_and_side_edges_straight() {
        let depths = rest_depths();
        assert_eq!(depths.len(), DROP.len() * ACROSS.len());
        let (rows, _) = depths.as_chunks::<{ ACROSS.len() }>();
        for (row, drop) in rows.iter().zip(DROP) {
            let baseline = REST_HEM_M * drop;
            assert_eq!(row[0], baseline);
            assert_eq!(row[ACROSS.len() - 1], baseline);
            if drop == 0.0 || drop == 1.0 {
                assert!(row.iter().all(|&depth| depth == baseline));
            } else {
                assert!(row[2] < baseline && row[3] > baseline && row[4] < baseline);
            }
        }
    }

    #[test]
    fn preview_banners_flank_the_loaded_weigh_house_south_face() {
        let scratch = Scratch::new("preview-banner-mounts");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        let mut preview = app.world_mut().resource_mut::<HomeLook>();
        preview.table.deck.top_alt_m = 1700;
        let hall = preview
            .table
            .places
            .iter_mut()
            .find(|hall| hall.place == Place::WeighHouse)
            .unwrap();
        hall.centre_m = [50, -70];
        hall.size_m = [100, 60, 50];
        app.update();

        let world = app.world_mut();
        assert_eq!(*world.resource::<State<AppState>>().get(), AppState::Home);
        assert!(world.contains_resource::<HomeGame>());
        let ids: [Entity; 2] = banner_ids(world).try_into().unwrap();
        for (id, x) in ids.into_iter().zip([15.0, 85.0]) {
            assert_eq!(
                *world.get::<Transform>(id).unwrap(),
                Transform::from_xyz(x, 1745.0, -38.5)
            );
            let pickable = world.get::<Pickable>(id).unwrap();
            assert!(!pickable.is_hoverable && !pickable.should_block_lower);
        }
        for cloth in vertices(world, ids) {
            assert!(Vec3::from_array(cloth[0]).abs_diff_eq(Vec3::new(-7.5, 0.0, 0.0), 1e-5));
            assert!(
                Vec3::from_array(cloth[ACROSS.len() - 1])
                    .abs_diff_eq(Vec3::new(7.5, 0.0, 0.0), 1e-5)
            );
            let bottom = &cloth[cloth.len() - ACROSS.len()..];
            assert!((bottom[ACROSS.len() / 2][1] + 37.0).abs() < 1e-5);
            assert!(bottom[0][1] > bottom[ACROSS.len() / 2][1]);
        }
    }

    #[test]
    fn a_raised_weigh_house_takes_its_banners_along() {
        let scratch = Scratch::new("preview-banner-raised");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        for place in &mut app.world_mut().resource_mut::<HomeLook>().table.places {
            place.foot_cm = 1_000;
        }
        app.update();

        let world = app.world_mut();
        let ids: [Entity; 2] = banner_ids(world).try_into().unwrap();
        for id in ids {
            // 90% up the 40 m house, whose foot is 10 m over the root.
            assert_eq!(world.get::<Transform>(id).unwrap().translation.y, 1_646.0);
        }
    }

    #[test]
    fn preview_banner_meshes_hold_their_tops_through_a_sway_cycle() {
        let scratch = Scratch::new("preview-banner-sway");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        app.update();
        let ids: [Entity; 2] = banner_ids(app.world_mut()).try_into().unwrap();
        let initial = vertices(app.world(), ids);
        let rest = rest_depths();
        let [left, right] = hem_offsets(&initial);
        assert!((left.hypot(right) - 0.6).abs() < 0.000_001);

        // The headless app advances 50 ms per update. A quarter period is
        // 0.833 s and a full period is 3.333 s, both within 17 ms of these samples.
        for frame in 1..=67 {
            app.update();
            let sample = vertices(app.world(), ids);
            for (cloth, first) in sample.iter().zip(&initial) {
                assert_eq!(cloth[..ACROSS.len()], first[..ACROSS.len()]);
                let bottom = &cloth[cloth.len() - ACROSS.len()..];
                assert!(bottom.iter().all(|vertex| vertex[2] == bottom[0][2]));
                let hem = bottom[0][2] - REST_HEM_M;
                for (i, (vertex, start)) in cloth.iter().zip(first).enumerate() {
                    assert_eq!(vertex[..2], start[..2]);
                    let drop = DROP[i / ACROSS.len()];
                    let displacement = vertex[2] - rest[i];
                    assert!((displacement - hem * drop * drop).abs() < 1e-6);
                    assert!(displacement.abs() <= 0.600_001);
                    assert!(vertex[2] >= 0.0);
                }
            }
            let [now_left, now_right] = hem_offsets(&sample);
            assert!(now_left.abs() <= 0.600_001 && now_right.abs() <= 0.600_001);
            if frame == 17 {
                assert!((now_left - right).abs() < 0.025);
                assert!((now_right + left).abs() < 0.025);
                assert_ne!(sample, initial);
            }
            if frame == 67 {
                assert!((now_left - left).abs() < 0.025);
                assert!((now_right - right).abs() < 0.025);
            }
        }
    }

    #[test]
    fn preview_banner_meshes_freeze_and_rest_with_the_shared_motion_settings() {
        let scratch = Scratch::new("preview-banner-settings");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        app.update();
        let ids: [Entity; 2] = banner_ids(app.world_mut()).try_into().unwrap();
        let pose = |app: &App| vertices(app.world(), ids);
        let before_pause = pose(&app);

        tap(&mut app, KeyCode::Escape);
        assert_eq!(
            *app.world().resource::<State<MatchPhase>>().get(),
            MatchPhase::PauseMenu
        );
        app.update();
        assert_eq!(pose(&app), before_pause);
        tap(&mut app, KeyCode::Escape);
        let before_settings = pose(&app);
        assert_ne!(before_settings, before_pause);

        app.world_mut().write_message(OpenSettings);
        app.update();
        assert!(app.world().contains_resource::<SettingsOpen>());
        app.update();
        assert_eq!(pose(&app), before_settings);

        app.world_mut().write_message(SetReduceMotion(true));
        app.update();
        let rest = rest_depths();
        for (cloth, id) in pose(&app).into_iter().zip(ids) {
            assert_eq!(
                *app.world().get::<Visibility>(id).unwrap(),
                Visibility::Inherited
            );
            assert!(
                cloth
                    .iter()
                    .map(|vertex| vertex[2])
                    .eq(rest.iter().copied())
            );
        }
        app.world_mut().write_message(SetReduceMotion(false));
        app.update();
        assert_eq!(pose(&app), before_settings);

        key(&mut app, KeyCode::Escape, ButtonState::Pressed);
        app.update();
        assert!(!app.world().contains_resource::<SettingsOpen>());
        assert_eq!(pose(&app), before_settings);
        key(&mut app, KeyCode::Escape, ButtonState::Released);
        app.update();
        assert_ne!(pose(&app), before_settings);
    }

    #[test]
    fn preview_banners_release_both_meshes_and_the_material_on_every_home_exit() {
        let scratch = Scratch::new("preview-banner-round-trips");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        app.update();

        for _ in 0..2 {
            let world = app.world_mut();
            let ids: [Entity; 2] = banner_ids(world).try_into().unwrap();
            let meshes = ids.map(|id| world.get::<Mesh3d>(id).unwrap().0.id());
            assert_ne!(meshes[0], meshes[1]);
            let materials = ids.map(|id| {
                world
                    .get::<MeshMaterial3d<StandardMaterial>>(id)
                    .unwrap()
                    .0
                    .id()
            });
            assert_eq!(materials[0], materials[1]);
            assert!(
                meshes
                    .iter()
                    .all(|id| world.resource::<Assets<Mesh>>().contains(*id))
            );
            assert!(
                world
                    .resource::<Assets<StandardMaterial>>()
                    .contains(materials[0])
            );

            tap(&mut app, KeyCode::F9);
            let world = app.world_mut();
            assert_eq!(*world.resource::<State<AppState>>().get(), AppState::Match);
            assert!(banner_ids(world).is_empty());
            assert!(
                meshes
                    .iter()
                    .all(|id| !world.resource::<Assets<Mesh>>().contains(*id))
            );
            assert!(
                !world
                    .resource::<Assets<StandardMaterial>>()
                    .contains(materials[0])
            );

            tap(&mut app, KeyCode::F9);
            let world = app.world_mut();
            assert_eq!(*world.resource::<State<AppState>>().get(), AppState::Home);
            let returned: [Entity; 2] = banner_ids(world).try_into().unwrap();
            assert!(returned.iter().all(|id| !ids.contains(id)));
        }
    }
}
