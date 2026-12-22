//! The city's lanterns by the hour: dark glass by day, lit from dusk until the dawn has come.
//!
//! - **Which.** A mesh whose model named its material as a lamp's ([`is_lamp`]). The model gives
//!   the glow of full night. Windows keep theirs, also where a lantern shares their material.
//! - **When.** By the daylight Home shows ([`TableLight`]), in every look: [`lamp_share`].
//! - **`gt_*`.** None fits: the template sets no model's glow by the hour.

use std::collections::BTreeMap;

use bevy::{asset::AssetEventSystems, gltf::GltfMaterialName, prelude::*};

use super::{TableLight, UpdateGlow, lamp_share};

/// The materials only lanterns wear: the new stair lanterns' panes and the light behind them, the
/// canal's, the promenades' and the forecourts' lanterns.
const LAMP_MATERIALS: [&str; 5] = [
    "Lantern | Glass",
    "Lantern | Lamp",
    "Canal | Lamp",
    "Promenade | Lit glass",
    "Hydraulic | Lit glass",
];
/// The lanterns' material that windows wear too.
const SHARED_MATERIAL: &str = "Houses | Honey light";
/// The models in which that material is on lanterns only: the street lamps and the lesser stairs.
/// The great stair, the arcades and the upper court have windows of it.
const LAMP_ONLY_MODELS: [&str; 3] = ["planting", "side-stairs", "south-flights"];

#[derive(Component)]
struct LampPart;

/// Each lamp material's glow as its model gave it.
#[derive(Resource, Default)]
struct NightGlow(BTreeMap<AssetId<StandardMaterial>, LinearRgba>);

pub(super) fn add(app: &mut App) {
    app.init_resource::<NightGlow>().add_systems(
        PostUpdate,
        (note_lamp_parts, remember_the_night_glow, light_the_lamps)
            .chain()
            .in_set(UpdateGlow)
            // Changed materials are published in this frame.
            .before(AssetEventSystems)
            .run_if(resource_exists::<TableLight>),
    );
}

/// Whether the material `name` of the model file `model` (without its ending) is a lantern's.
fn is_lamp(name: &str, model: Option<&str>) -> bool {
    LAMP_MATERIALS.contains(&name)
        || name == SHARED_MATERIAL && model.is_some_and(|model| LAMP_ONLY_MODELS.contains(&model))
}

/// The name of the file a model's material was loaded from, without its ending.
fn model_of(material: &Handle<StandardMaterial>) -> Option<&str> {
    material.path()?.path().file_stem()?.to_str()
}

fn note_lamp_parts(
    mut commands: Commands,
    arrived: Query<
        (Entity, &GltfMaterialName, &MeshMaterial3d<StandardMaterial>),
        Added<GltfMaterialName>,
    >,
) {
    for (mesh, name, MeshMaterial3d(material)) in &arrived {
        if is_lamp(&name.0, model_of(material)) {
            commands.entity(mesh).insert(LampPart);
        }
    }
}

fn remember_the_night_glow(
    parts: Query<&MeshMaterial3d<StandardMaterial>, With<LampPart>>,
    materials: Res<Assets<StandardMaterial>>,
    mut night_glow: ResMut<NightGlow>,
) {
    night_glow.0.retain(|&id, _| materials.contains(id));
    for MeshMaterial3d(material) in &parts {
        if let Some(as_loaded) = materials.get(material) {
            night_glow
                .0
                .entry(material.id())
                .or_insert(as_loaded.emissive);
        }
    }
}

/// Gives every lamp the hour's share of its glow. A material is asked for mutably only when that
/// changes it, so a still hour prepares nothing again.
fn light_the_lamps(
    light: Res<TableLight>,
    night_glow: Res<NightGlow>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let share = lamp_share(light.daylight_pm);
    for (&id, &at_night) in &night_glow.0 {
        let glow = at_night * share;
        if materials
            .get(id)
            .is_some_and(|material| material.emissive != glow)
            && let Some(mut material) = materials.get_mut(id)
        {
            material.emissive = glow;
        }
    }
}

#[cfg(test)]
mod tests {
    use af_home::time::HomeTick;
    use bevy::asset::{AssetEvent, AssetPlugin};

    use super::*;
    use crate::home::light::daylight_pm;

    const NIGHT_GLOW: LinearRgba = LinearRgba::rgb(3.0, 1.2, 0.3);
    const NOON_TICK: HomeTick = 100;
    const MID_DUSK_TICK: HomeTick = 183;
    const NIGHT_TICK: HomeTick = 220;

    fn lamp_app(tick: HomeTick) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<StandardMaterial>();
        add(&mut app);
        set_the_hour(&mut app, tick);
        app
    }

    fn set_the_hour(app: &mut App, tick: HomeTick) {
        app.insert_resource(TableLight {
            daylight_pm: daylight_pm(tick),
        });
    }

    /// A mesh of a model that named its material `name`.
    fn spawn_part(app: &mut App, name: &str) -> Handle<StandardMaterial> {
        let material = app
            .world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial {
                emissive: NIGHT_GLOW,
                ..default()
            });
        app.world_mut().spawn((
            GltfMaterialName(name.to_owned()),
            MeshMaterial3d(material.clone()),
        ));
        material
    }

    fn glow_of(app: &App, material: &Handle<StandardMaterial>) -> LinearRgba {
        let materials = app.world().resource::<Assets<StandardMaterial>>();
        materials.get(material).expect("the material").emissive
    }

    #[test]
    fn a_lantern_is_dark_by_day_and_has_its_models_glow_by_night() {
        let mut app = lamp_app(NOON_TICK);
        let lamp = spawn_part(&mut app, "Lantern | Glass");
        app.update();
        assert_eq!(glow_of(&app, &lamp), NIGHT_GLOW * 0.0);

        set_the_hour(&mut app, MID_DUSK_TICK);
        app.update();
        let at_dusk = glow_of(&app, &lamp).red;
        assert!(0.0 < at_dusk && at_dusk < NIGHT_GLOW.red, "{at_dusk}");

        set_the_hour(&mut app, NIGHT_TICK);
        app.update();
        assert_eq!(glow_of(&app, &lamp), NIGHT_GLOW);
    }

    #[test]
    fn a_window_keeps_its_glow_by_day() {
        let mut app = lamp_app(NOON_TICK);
        let window = spawn_part(&mut app, "Houses | Amber glass");
        app.update();
        assert_eq!(glow_of(&app, &window), NIGHT_GLOW);
    }

    #[test]
    fn a_still_hour_changes_no_material() {
        let mut app = lamp_app(NIGHT_TICK);
        spawn_part(&mut app, "Canal | Lamp");
        app.update();
        set_the_hour(&mut app, NOON_TICK);
        app.update();
        let mut events = app
            .world()
            .resource::<Messages<AssetEvent<StandardMaterial>>>()
            .get_cursor_current();
        app.update();
        app.update();
        assert_eq!(events.read(app.world().resource()).count(), 0);
    }

    #[test]
    fn the_shared_material_is_a_lamps_only_in_models_without_such_windows() {
        for model in ["planting", "side-stairs", "south-flights"] {
            assert!(is_lamp(SHARED_MATERIAL, Some(model)), "{model}");
        }
        for model in ["great-stair", "arcades", "upper-court"] {
            assert!(!is_lamp(SHARED_MATERIAL, Some(model)), "{model}");
        }
        assert!(!is_lamp(SHARED_MATERIAL, None));
        assert!(!is_lamp("Houses | Amber glass", Some("planting")));
    }

    #[test]
    fn a_material_is_traced_to_its_model_file() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<StandardMaterial>();
        let server = app.world().resource::<AssetServer>();
        let material = server.load("modules/detail/planting.glb#Material3/std");
        assert_eq!(model_of(&material), Some("planting"));
        assert_eq!(model_of(&Handle::default()), None);
    }
}
