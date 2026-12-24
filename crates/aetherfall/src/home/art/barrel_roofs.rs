//! The city's copper barrel roofs. The part `barrel-roofs` holds a node for each, in three levels,
//! with a fan of amber glass in its two ends.
//!
//! - **Its name.** A roof's node is called `HOUSE.roof-N`. From that comes the evening of its fans
//!   ([`Lamp::of_fan`]), one of those the windows have: they light up and go dark house by house,
//!   some stay dark, and none burns into the dawn. Both fans of a roof are one lamp.
//! - **The glow.** The model gives the glow of full light. Each mesh of fans wears a copy of the
//!   model's material of its own, because a material has one glow for all that wear it.
//! - **`gt_*`.** None fits: the template sets no model's glow by the hour.

use bevy::{asset::AssetEventSystems, gltf::GltfMaterialName, prelude::*};

use super::{
    glow::UpdateGlow,
    levels::{Family, Level},
    windows::{BurnLamps, BurningLamps, Lamp},
};

/// The middle level's outline lies up to 4 cm beside the near one's, less than a drawn point from
/// here on at 1440 lines and a render scale of 2.
pub(super) const FAMILY: Family = Family {
    prefix: "barrel-roof-",
    meshes: &[
        ("near", Level::Near),
        ("middle", Level::Middle),
        ("far", Level::Far),
    ],
    middle_from_m: 140.0,
    far_from_m: 320.0,
};

/// What the model's name for the glass of the fans begins with; Blender numbers a copy. The lanterns
/// wear it too.
const FAN: &str = "Lantern | Glass";
/// Between a house's name and the number of its roof.
const ROOF_MARK: &str = ".roof-";

/// The fans of one level of a roof, with the copy of the model's material that only they wear.
#[derive(Component)]
pub(super) struct Fan {
    lamp: Lamp,
    glow: LinearRgba,
}

pub(in crate::home) fn add(app: &mut App) {
    app.add_systems(
        PostUpdate,
        (note_fans, light_the_fans.after(BurnLamps))
            .chain()
            // The lanterns leave out what is noted here.
            .before(UpdateGlow)
            .before(AssetEventSystems),
    );
}

/// The lamp of the roof a node of this name holds, if it holds one.
fn lamp_of(node: &str) -> Option<Lamp> {
    let (house, number) = node.rsplit_once(ROOF_MARK)?;
    Some(Lamp::of_fan(house, number.parse().ok()?))
}

type NewMeshes<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static GltfMaterialName,
        &'static MeshMaterial3d<StandardMaterial>,
    ),
    Added<GltfMaterialName>,
>;

fn note_fans(
    mut commands: Commands,
    arrived: NewMeshes,
    parents: Query<&ChildOf>,
    names: Query<&Name>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (mesh, _, MeshMaterial3d(shared)) in arrived
        .iter()
        .filter(|(_, name, _)| name.0.starts_with(FAN))
    {
        let mut nodes = parents.iter_ancestors(mesh);
        let Some(lamp) = nodes.find_map(|node| lamp_of(names.get(node).ok()?)) else {
            continue;
        };
        let Some(own) = materials.get(shared).cloned() else {
            warn_once!("Barrel roofs: a fan came before its material and follows the lanterns");
            continue;
        };
        let glow = own.emissive;
        let own = MeshMaterial3d(materials.add(own));
        commands.entity(mesh).insert((own, Fan { lamp, glow }));
    }
}

/// Gives every fan its lamp's share of its glow. A material is asked for mutably only when that
/// changes it, so a still hour prepares nothing again.
fn light_the_fans(
    lamps: Res<BurningLamps>,
    fans: Query<(&Fan, &MeshMaterial3d<StandardMaterial>)>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (fan, MeshMaterial3d(own)) in &fans {
        let glow = fan.glow * lamps.share(fan.lamp);
        if materials.get(own).is_some_and(|own| own.emissive != glow)
            && let Some(mut own) = materials.get_mut(own)
        {
            own.emissive = glow;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GLOW: LinearRgba = LinearRgba::rgb(3.0, 1.2, 0.3);

    /// The fans without the clock: a test says itself which lamps burn.
    fn roof_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<StandardMaterial>()
            .insert_resource(BurningLamps::all_at(0.0));
        add(&mut app);
        app
    }

    fn glass(app: &mut App) -> Handle<StandardMaterial> {
        let glass = StandardMaterial {
            emissive: GLOW,
            ..default()
        };
        app.world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(glass)
    }

    /// One mesh of a roof under the node `roof`, as the model has it.
    fn spawn(app: &mut App, roof: &str, material: &str, worn: &Handle<StandardMaterial>) -> Entity {
        let roof = app.world_mut().spawn(Name::new(roof.to_owned())).id();
        let mesh = (
            GltfMaterialName(material.to_owned()),
            MeshMaterial3d(worn.clone()),
            ChildOf(roof),
        );
        app.world_mut().spawn(mesh).id()
    }

    fn glow_of(app: &App, mesh: Entity) -> LinearRgba {
        let worn = app.world().get::<MeshMaterial3d<StandardMaterial>>(mesh);
        let materials = app.world().resource::<Assets<StandardMaterial>>();
        let worn = materials.get(&worn.expect("a plain material").0);
        worn.expect("a loaded material").emissive
    }

    #[test]
    fn each_roofs_fans_glow_by_their_own_lamp() {
        let mut app = roof_app();
        let shared = glass(&mut app);
        let [lit, dark] = ["rc-16-northwest-courtyard.roof-0", "rc-28-north-row.roof-1"]
            .map(|roof| (lamp_of(roof).unwrap(), spawn(&mut app, roof, FAN, &shared)));
        assert_ne!(lit.0, dark.0, "the test needs two lamps");
        let mut lamps = BurningLamps::all_at(0.0);
        lamps.set(lit.0, 0.5);
        app.insert_resource(lamps);

        app.update();

        assert_eq!(glow_of(&app, lit.1), GLOW * 0.5);
        assert_eq!(glow_of(&app, dark.1), GLOW * 0.0);
        let materials = app.world().resource::<Assets<StandardMaterial>>();
        assert_eq!(
            materials.get(&shared).unwrap().emissive,
            GLOW,
            "the model's"
        );
    }

    #[test]
    fn a_fan_shines_again_as_brightly_as_the_model_says() {
        let mut app = roof_app();
        let shared = glass(&mut app);
        let fan = spawn(&mut app, "rc-16-northwest-courtyard.roof-0", FAN, &shared);

        for share in [1.0, 0.0, 1.0] {
            app.insert_resource(BurningLamps::all_at(share));
            app.update();
            assert_eq!(glow_of(&app, fan), GLOW * share);
        }
    }

    #[test]
    fn a_numbered_copy_of_the_glass_is_a_fan_too() {
        let mut app = roof_app();
        let shared = glass(&mut app);
        let copy = format!("{FAN}.001");
        let fan = spawn(&mut app, "rc-16-northwest-courtyard.roof-0", &copy, &shared);

        app.update();

        assert!(app.world().get::<Fan>(fan).is_some());
    }

    #[test]
    fn lamps_that_stand_still_write_no_material() {
        let mut app = roof_app();
        let shared = glass(&mut app);
        spawn(&mut app, "rc-16-northwest-courtyard.roof-0", FAN, &shared);
        let written = |app: &mut App| {
            app.update();
            let mut events = app
                .world_mut()
                .resource_mut::<Messages<AssetEvent<StandardMaterial>>>();
            let is_write = |event: &AssetEvent<_>| matches!(event, AssetEvent::Modified { .. });
            events.drain().filter(is_write).count()
        };
        written(&mut app);
        written(&mut app);

        assert_eq!(written(&mut app), 0, "the lamps stand still");
        app.insert_resource(BurningLamps::all_at(0.5));
        assert_eq!(written(&mut app), 1, "the lamps have moved");
    }

    #[test]
    fn a_lantern_and_the_rest_of_a_roof_keep_their_material() {
        let mut app = roof_app();
        let shared = glass(&mut app);
        let others = [
            ("stair-lantern-07", FAN),
            ("rc-16-northwest-courtyard.window-03", FAN),
            ("rc-16-northwest-courtyard.roof-0", "Works | Roof"),
        ]
        .map(|(node, material)| spawn(&mut app, node, material, &shared));

        app.update();

        for other in others {
            assert!(app.world().get::<Fan>(other).is_none());
            assert_eq!(glow_of(&app, other), GLOW);
        }
    }
}
