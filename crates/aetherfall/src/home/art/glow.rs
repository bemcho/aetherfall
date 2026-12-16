//! Tinted glass and daylight-driven emission for decorative Table inserts.

use bevy::{asset::AssetEventSystems, prelude::*};

use crate::home::{light::NIGHT_PM, scene::WindowBox};

const DAY_PM: u32 = 1_000;
const DAY_GLOW: f32 = 0.35;
const AMBER: [f32; 3] = [1.0, 0.52, 0.16];
const TEAL: [f32; 3] = [0.10, 0.65, 0.60];
const AMBER_GLASS: Color = Color::srgb(0.61, 0.41, 0.24);
const TEAL_GLASS: Color = Color::srgb(0.22, 0.51, 0.47);

/// Daylight input for decorative emission.
#[derive(Resource)]
pub(crate) struct TableLight {
    pub daylight_pm: u32,
}

/// Marks a dedicated decorative mesh with a shared emissive material.
#[derive(Component)]
#[require(MeshMaterial3d<StandardMaterial>)]
pub(crate) enum GlowInsert {
    Amber,
    Teal,
}

struct GlowMaterials {
    amber: Handle<StandardMaterial>,
    teal: Handle<StandardMaterial>,
}

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(in crate::home) struct UpdateGlow;

pub(crate) fn glow_strength(daylight_pm: u32) -> f32 {
    let daylight =
        (daylight_pm.clamp(NIGHT_PM, DAY_PM) - NIGHT_PM) as f32 / (DAY_PM - NIGHT_PM) as f32;
    (1.0 - daylight) + DAY_GLOW * daylight
}

pub(crate) fn add_glow(app: &mut App) {
    // Apply this frame's daylight before Bevy publishes the material changes.
    app.add_systems(
        PostUpdate,
        update_glow.in_set(UpdateGlow).before(AssetEventSystems),
    );
}

fn update_glow(
    light: Option<Res<TableLight>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut shared: Local<Option<GlowMaterials>>,
    mut inserts: Query<(&GlowInsert, &mut MeshMaterial3d<StandardMaterial>), Without<WindowBox>>,
) {
    let Some(light) = light else {
        return;
    };
    if inserts.is_empty() {
        return;
    }

    let strength = glow_strength(light.daylight_pm);
    let amber = emission(AMBER, strength);
    let teal = emission(TEAL, strength);
    // Keep two shared handles across Home visits so re-entry only rebinds them.
    let shared = shared.get_or_insert_with(|| GlowMaterials {
        amber: materials.add(insert_material(AMBER_GLASS, amber)),
        teal: materials.add(insert_material(TEAL_GLASS, teal)),
    });
    for (handle, emissive) in [(&shared.amber, amber), (&shared.teal, teal)] {
        if let Some(mut material) = materials.get_mut(handle)
            && material.emissive != emissive
        {
            material.emissive = emissive;
        }
    }

    for (insert, mut material) in &mut inserts {
        let handle = match insert {
            GlowInsert::Amber => &shared.amber,
            GlowInsert::Teal => &shared.teal,
        };
        if material.0 != *handle {
            material.0 = handle.clone();
        }
    }
}

fn emission([red, green, blue]: [f32; 3], strength: f32) -> LinearRgba {
    LinearRgba::rgb(red * strength, green * strength, blue * strength)
}

fn insert_material(base_color: Color, emissive: LinearRgba) -> StandardMaterial {
    StandardMaterial {
        base_color,
        emissive,
        alpha_mode: AlphaMode::Opaque,
        metallic: 0.0,
        // A broad, soft dielectric highlight keeps the tint legible in direct light.
        perceptual_roughness: 0.38,
        reflectance: 0.40,
        ..default()
    }
}

#[cfg(test)]
mod tests {
    use bevy::asset::{AssetEvent, AssetPlugin};

    use super::*;
    use crate::home::light::daylight_pm;

    #[test]
    fn table_art_glow_follows_r011_daylight_boundaries() {
        for (tick, expected_daylight, expected_strength) in [
            (0, 150, 1.0),
            (59, 985, 0.361_470_6),
            (60, 1_000, 0.35),
            (179, 1_000, 0.35),
            (180, 1_000, 0.35),
            (200, 150, 1.0),
            (239, 150, 1.0),
        ] {
            let daylight = daylight_pm(tick);
            assert_eq!(daylight, expected_daylight, "tick {tick}");
            assert!((glow_strength(daylight) - expected_strength).abs() < 1e-6);
        }
        assert_eq!(glow_strength(0), 1.0);
        assert_eq!(glow_strength(u32::MAX), 0.35);
        assert!((glow_strength(daylight_pm(30)) - 0.675).abs() < 1e-6);
    }

    #[test]
    fn table_art_glow_fades_monotonically_at_dawn_and_dusk() {
        let strength_at = |tick| glow_strength(daylight_pm(tick));
        assert!((0..60).all(|tick| strength_at(tick) > strength_at(tick + 1)));
        assert!((180..200).all(|tick| strength_at(tick) < strength_at(tick + 1)));
    }

    #[test]
    fn table_art_glow_leaves_all_indexed_window_materials_alone() {
        let mut app = App::new();
        let mut materials = Assets::<StandardMaterial>::default();
        let unlit_emission = LinearRgba::BLACK;
        let lit_emission = LinearRgba::rgb(4.0, 2.6, 1.2);
        let unlit = materials.add(StandardMaterial {
            emissive: unlit_emission,
            ..default()
        });
        let lit = materials.add(StandardMaterial {
            emissive: lit_emission,
            ..default()
        });
        app.insert_resource(materials).insert_resource(TableLight {
            daylight_pm: daylight_pm(0),
        });
        add_glow(&mut app);

        let sky = ClearColor(Color::srgb(0.2, 0.3, 0.4));
        app.insert_resource(sky.clone());
        let sunlight = app
            .world_mut()
            .spawn(DirectionalLight {
                illuminance: 12_000.0,
                ..default()
            })
            .id();

        let mut ticks = [100, 220, 100].into_iter();
        app.add_systems(Update, move |mut light: ResMut<TableLight>| {
            light.daylight_pm = daylight_pm(ticks.next().unwrap());
        });

        let windows: Vec<_> = (0..40)
            .map(|index| {
                let handle = if index < 17 { &lit } else { &unlit };
                let entity = app
                    .world_mut()
                    .spawn((
                        WindowBox(index),
                        GlowInsert::Amber,
                        MeshMaterial3d(handle.clone()),
                    ))
                    .id();
                (entity, handle.id())
            })
            .collect();
        let amber = app
            .world_mut()
            .spawn((GlowInsert::Amber, MeshMaterial3d(lit.clone())))
            .id();
        let second_amber = app.world_mut().spawn(GlowInsert::Amber).id();
        let teal = app.world_mut().spawn(GlowInsert::Teal).id();

        let mut original_glow_ids = None;
        for strength in [0.35, 1.0, 0.35] {
            app.update();

            let world = app.world();
            let material_id = |entity| {
                world
                    .get::<MeshMaterial3d<StandardMaterial>>(entity)
                    .unwrap()
                    .0
                    .id()
            };
            let glow_ids = [material_id(amber), material_id(teal)];
            assert_eq!(material_id(second_amber), glow_ids[0]);
            assert_eq!(*original_glow_ids.get_or_insert(glow_ids), glow_ids);
            assert_ne!(glow_ids[0], glow_ids[1]);
            for id in glow_ids {
                assert_ne!(id, unlit.id());
                assert_ne!(id, lit.id());
            }
            for &(entity, expected) in &windows {
                assert_eq!(material_id(entity), expected);
            }

            let materials = world.resource::<Assets<StandardMaterial>>();
            for (handle, expected) in [(&unlit, unlit_emission), (&lit, lit_emission)] {
                let indexed = materials.get(handle).unwrap();
                assert_eq!(indexed.emissive, expected);
                assert_eq!(indexed.base_color, Color::WHITE);
            }
            let amber_glass = materials.get(glow_ids[0]).unwrap();
            let teal_glass = materials.get(glow_ids[1]).unwrap();
            assert_eq!(amber_glass.base_color, AMBER_GLASS);
            assert_eq!(teal_glass.base_color, TEAL_GLASS);
            assert_ne!(amber_glass.base_color, teal_glass.base_color);
            for glass in [amber_glass, teal_glass] {
                assert_ne!(glass.base_color, Color::BLACK);
                assert!(!glass.unlit);
                assert_eq!(glass.alpha_mode, AlphaMode::Opaque);
                assert_eq!(glass.metallic, 0.0);
                assert_eq!(glass.specular_transmission, 0.0);
                assert_eq!(glass.diffuse_transmission, 0.0);
            }
            assert_eq!(
                amber_glass.emissive,
                LinearRgba::rgb(strength, 0.52 * strength, 0.16 * strength)
            );
            assert_eq!(
                teal_glass.emissive,
                LinearRgba::rgb(0.10 * strength, 0.65 * strength, 0.60 * strength)
            );
            assert_eq!(world.resource::<ClearColor>().0, sky.0);
            assert_eq!(
                world.get::<DirectionalLight>(sunlight).unwrap().illuminance,
                12_000.0
            );
        }
    }

    #[test]
    fn table_art_glow_reuses_materials_with_current_daylight_on_reentry() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<StandardMaterial>();
        add_glow(&mut app);

        let windows = [(0, LinearRgba::rgb(4.0, 2.6, 1.2)), (39, LinearRgba::BLACK)].map(
            |(index, emissive)| {
                let world = app.world_mut();
                let handle =
                    world
                        .resource_mut::<Assets<StandardMaterial>>()
                        .add(StandardMaterial {
                            emissive,
                            ..default()
                        });
                let id = handle.id();
                let entity = world
                    .spawn((WindowBox(index), GlowInsert::Amber, MeshMaterial3d(handle)))
                    .id();
                (entity, id, emissive)
            },
        );
        app.update();
        let mut events = app
            .world()
            .resource::<Messages<AssetEvent<StandardMaterial>>>()
            .get_cursor_current();
        let material_binding = |world: &World, entity: Entity| {
            let material = world
                .entity(entity)
                .get_ref::<MeshMaterial3d<StandardMaterial>>()
                .unwrap();
            (material.0.id(), material.last_changed())
        };

        let mut shared_ids = None;
        for (tick, strength) in [(100, 0.35), (220, 1.0), (100, 0.35)] {
            let world = app.world_mut();
            let inserts =
                [GlowInsert::Amber, GlowInsert::Teal].map(|insert| world.spawn(insert).id());
            world.insert_resource(TableLight {
                daylight_pm: daylight_pm(tick),
            });
            app.update();

            let world = app.world();
            let bindings = inserts.map(|entity| material_binding(world, entity));
            let ids = bindings.map(|(id, _)| id);
            let reentry = shared_ids.is_some();
            assert_eq!(ids, *shared_ids.get_or_insert(ids));
            assert_ne!(ids[0], ids[1]);

            let materials = world.resource::<Assets<StandardMaterial>>();
            assert_eq!(materials.len(), windows.len() + 2);
            for (id, tint) in ids.into_iter().zip([AMBER, TEAL]) {
                assert_eq!(
                    materials.get(id).unwrap().emissive,
                    emission(tint, strength)
                );
            }
            for (entity, id, emissive) in windows {
                assert_eq!(material_binding(world, entity).0, id);
                assert_eq!(materials.get(id).unwrap().emissive, emissive);
            }

            // Publish both material changes in the first frame of the visit.
            let changes: Vec<_> = events.read(world.resource()).collect();
            assert_eq!(changes.len(), ids.len(), "tick {tick}: {changes:?}");
            for id in ids {
                assert!(changes.iter().any(|event| if reentry {
                    event.is_modified(id)
                } else {
                    event.is_added(id)
                }));
            }

            for _ in 0..2 {
                app.update();
                let world = app.world();
                assert_eq!(
                    inserts.map(|entity| material_binding(world, entity)),
                    bindings
                );
                assert_eq!(events.read(world.resource()).count(), 0);
            }

            let world = app.world_mut();
            for entity in inserts {
                assert!(world.despawn(entity));
            }
            assert!(world.remove_resource::<TableLight>().is_some());
            app.update();
            let world = app.world();
            assert_eq!(
                world.resource::<Assets<StandardMaterial>>().len(),
                windows.len() + 2
            );
            assert_eq!(events.read(world.resource()).count(), 0);
        }
    }
}
