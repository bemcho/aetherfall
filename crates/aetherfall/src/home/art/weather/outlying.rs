//! The islands far out in the light and air of Clouds Ultra: the ten shelves of rock
//! (`archipelago.rs`) and the four painted cards with their falls (`sky.rs`). Both are painted for
//! one fair noon. While the sea of clouds is on the screen they get the light that falls on its
//! tops, and distance fades them into the sky's own gradient (`in_weather` in
//! `home_clear_sky.wesl`). Nothing is moved or drawn anew.
//!
//! - **The shelves** are one mesh with a standard material. A second one with [`LandMaterial`]
//!   stands in its place and takes over while the sea is drawn. Until then it looks like the first,
//!   which lets its pipeline compile unseen.
//! - **The painted cards** keep their material and change to the entry `fragment_in_weather`.
//! - **By hand**, with `--agent-playtest`: [`ISLANDS_KEY`] takes all of them away and brings them
//!   back ([`OutlyingIslands`]). At the other settings they stay whatever it says.

use bevy::{
    asset::AssetEventSystems,
    camera::visibility::VisibilitySystems,
    light::NotShadowCaster,
    mesh::MeshVertexBufferLayoutRef,
    pbr::{Material, MaterialPipeline, MaterialPipelineKey, MaterialPlugin, PbrPlugin},
    prelude::*,
    render::render_resource::{
        AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError,
    },
    shader::ShaderRef,
    transform::TransformSystems,
};
use gt_settings::settings_closed;

use super::{
    super::{LayerKind, PaintedIsland, SkyMaterial, SkyRoot},
    clear_sky::{CLEAR_SKY_SHADER, ClearSkyUniform, show_the_clear_sky},
    sea::{CloudSea, is_agent_playtest},
};
use crate::{
    AppState,
    home::{art::storm::SeaDrawn, table_light_consumers},
    pause::pause_closed,
};

/// With `--agent-playtest`, takes the islands far out away and brings them back.
const ISLANDS_KEY: KeyCode = KeyCode::Numpad6;

/// Whether Clouds Ultra shows the islands far out. The owner has still to choose.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum OutlyingIslands {
    #[default]
    Shown,
    Hidden,
}

impl OutlyingIslands {
    fn other(self) -> Self {
        match self {
            Self::Shown => Self::Hidden,
            Self::Hidden => Self::Shown,
        }
    }
}

pub(super) fn add(app: &mut App) {
    if app.is_plugin_added::<PbrPlugin>() {
        app.add_plugins(MaterialPlugin::<LandMaterial>::default());
    } else {
        app.init_asset::<LandMaterial>();
    }
    app.init_resource::<OutlyingIslands>()
        .add_systems(
            Update,
            change_by_hand
                .run_if(is_agent_playtest)
                .run_if(in_state(AppState::Home))
                .run_if(pause_closed)
                .run_if(settings_closed()),
        )
        .add_systems(
            PostUpdate,
            (
                light_the_shelves,
                light_the_painted_islands,
                show_the_islands,
            )
                .chain()
                .in_set(table_light_consumers())
                .after(show_the_clear_sky)
                .before(AssetEventSystems)
                .before(TransformSystems::Propagate)
                .before(VisibilitySystems::VisibilityPropagate)
                .run_if(in_state(AppState::Home)),
        );
}

fn change_by_hand(keys: Res<ButtonInput<KeyCode>>, mut islands: ResMut<OutlyingIslands>) {
    if keys.just_pressed(ISLANDS_KEY) {
        *islands = islands.other();
        info!("Home weather: islands far out {:?}", *islands);
    }
}

/// Rock painted by its vertex colours, in the light and air of a [`ClearSkyUniform`].
#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub(in crate::home) struct LandMaterial {
    #[uniform(3)]
    pub(super) sky: ClearSkyUniform,
}

impl Material for LandMaterial {
    fn fragment_shader() -> ShaderRef {
        CLEAR_SKY_SHADER.into()
    }

    fn enable_shadows() -> bool {
        false
    }

    /// Bevy calls this for the depth prepass too, whose own shader the name does not touch.
    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        _: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        if let Some(fragment) = &mut descriptor.fragment {
            fragment.shader_defs.push("OUTLYING_LAND".into());
        }
        Ok(())
    }
}

/// The shelves that stand in the weather, in the place of the painted ones.
#[derive(Component)]
pub(super) struct ShelvesInWeather;

type PaintedShelves = (
    With<MeshMaterial3d<StandardMaterial>>,
    Without<ShelvesInWeather>,
    Without<PaintedIsland>,
);

/// Keeps shelves in the weather beside the painted ones while a camera carries the cloud sea, in
/// the light of the hour once the sea is drawn, and takes them off when none does.
fn light_the_shelves(
    mut commands: Commands,
    seas: Query<&CloudSea>,
    drawn: Res<SeaDrawn>,
    roots: Query<(Entity, &Children), With<SkyRoot>>,
    painted: Query<(&Mesh3d, &Transform), PaintedShelves>,
    in_weather: Query<(Entity, &MeshMaterial3d<LandMaterial>), With<ShelvesInWeather>>,
    mut materials: ResMut<Assets<LandMaterial>>,
) {
    let Some(sky) = seas.iter().next().map(CloudSea::clear_sky) else {
        for (shelves, _) in &in_weather {
            commands.entity(shelves).despawn();
        }
        return;
    };
    let sky = if drawn.0 {
        sky
    } else {
        sky.over_painted_land()
    };
    if let Some((_, handle)) = in_weather.iter().next() {
        if let Some(mut material) = materials.get_mut(&handle.0)
            && material.sky != sky
        {
            material.sky = sky;
        }
        return;
    }
    for (root, children) in &roots {
        for (mesh, place) in children.iter().filter_map(|child| painted.get(child).ok()) {
            commands.spawn((
                Name::new("Outlying basalt shelves in the weather"),
                ShelvesInWeather,
                mesh.clone(),
                MeshMaterial3d(materials.add(LandMaterial { sky })),
                *place,
                Visibility::Hidden,
                ChildOf(root),
                NotShadowCaster,
                Pickable::IGNORE,
            ));
        }
    }
}

fn light_the_painted_islands(
    seas: Query<&CloudSea>,
    drawn: Res<SeaDrawn>,
    cards: Query<&MeshMaterial3d<SkyMaterial>>,
    mut materials: ResMut<Assets<SkyMaterial>>,
) {
    let sky = seas
        .iter()
        .next()
        .filter(|_| drawn.0)
        .map(CloudSea::clear_sky);
    for card in &cards {
        let Some(mut material) = materials.get_mut(&card.0) else {
            continue;
        };
        if !matches!(material.kind, LayerKind::Island | LayerKind::Waterfall) {
            continue;
        }
        if material.in_weather != sky.is_some() {
            material.in_weather = sky.is_some();
        }
        if let Some(sky) = sky
            && material.clear_sky != sky
        {
            material.clear_sky = sky;
        }
    }
}

/// The painted shelves give way to those in the weather while the sea is drawn, and
/// [`OutlyingIslands`] counts only then. New shelves stay hidden in their first frame, and the painted
/// ones stand in for them.
pub(super) fn show_the_islands(
    drawn: Res<SeaDrawn>,
    islands: Res<OutlyingIslands>,
    roots: Query<&Children, With<SkyRoot>>,
    mut painted_shelves: Query<&mut Visibility, PaintedShelves>,
    mut shelves: Query<(&mut Visibility, Ref<ShelvesInWeather>), Without<PaintedIsland>>,
    mut cards: Query<&mut Visibility, With<PaintedIsland>>,
) {
    let are_new = shelves.iter().any(|(_, mark)| mark.is_added());
    let is_weather_drawn = drawn.0 && !shelves.is_empty();
    let is_switched_off = is_weather_drawn && *islands == OutlyingIslands::Hidden;
    let is_replaced = is_switched_off || (is_weather_drawn && !are_new);
    let hidden_if = |hidden| {
        if hidden {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        }
    };
    for child in roots.iter().flat_map(|children| children.iter()) {
        if let Ok(mut visibility) = painted_shelves.get_mut(child) {
            visibility.set_if_neq(hidden_if(is_replaced));
        }
    }
    for (mut visibility, _) in &mut shelves {
        visibility.set_if_neq(hidden_if(is_switched_off || are_new));
    }
    for mut visibility in &mut cards {
        visibility.set_if_neq(hidden_if(is_switched_off));
    }
}

#[cfg(test)]
mod tests {
    use super::{super::sea::tests::asset, *};

    /// `table_clouds.wgsl` is plain WGSL and cannot import the sky's module.
    #[test]
    fn the_painted_islands_fade_by_the_skys_own_text() {
        let source = |path| std::fs::read_to_string(asset(path)).expect("the shader file");
        let sky = source(CLEAR_SKY_SHADER);
        let from = sky.find("// The colours of an hour:").expect("its start");
        let to = sky.find("// ---- Noise ---").expect("its end");
        assert!(
            source("shaders/table_clouds.wgsl").contains(&sky[from..to]),
            "copy the text from `PlainSky` to `in_weather` again"
        );
    }
}
