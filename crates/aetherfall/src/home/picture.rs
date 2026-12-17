//! What must be ready before showing the Table, and what can run while it loads.

use bevy::{
    asset::UntypedAssetId,
    ecs::message::MessageCursor,
    input::{
        keyboard::KeyboardInput,
        mouse::{MouseButtonInput, MouseWheel},
    },
    prelude::*,
    render::RenderApp,
    window::WindowEvent,
};
use gt_camera::OrbitCameraPan;

use super::{
    HomeMode, HomeSystems,
    art::{
        sky::{self, SkyMaterial},
        surface,
    },
    toggle_preview,
};
use crate::{AppState, args::Flags, scene::HomeCover, widgets::WorldAnchor};

pub(super) fn add(app: &mut App, flags: &Flags) {
    let rendered = app.get_sub_app(RenderApp).is_some();
    if !rendered || HomeMode::of(flags) == HomeMode::Live {
        app.add_systems(OnEnter(AppState::Home), || info!("Home ready"));
    }
    if flags.battle_requested {
        return;
    }
    app.init_resource::<LabelSizes>()
        .add_systems(
            PreUpdate,
            remember_sizes
                .after(toggle_preview)
                .run_if(in_state(AppState::Home)),
        )
        .add_systems(
            Update,
            restore_sizes
                .after(HomeSystems::Sync)
                .run_if(in_state(AppState::Home)),
        );
    if rendered {
        app.add_systems(
            First,
            (
                discard_keys,
                discard_clicks
                    .run_if(in_state(AppState::Loading).or_else(any_with_component::<HomeCover>)),
            ),
        )
        .configure_sets(
            PostUpdate,
            OrbitCameraPan.run_if(not(any_with_component::<HomeCover>)),
        );
    }
}

pub(crate) fn picture_pending(world: &mut World) -> bool {
    surface::pending(world) || sky::painting_pending(world)
}

pub(crate) fn picture_prepared(
    world: &mut World,
    uploaded: impl Fn(AssetId<Image>) -> bool,
    prepared: impl Fn(AssetId<Mesh>, UntypedAssetId) -> bool,
) -> bool {
    let mut meshes = world.query::<(
        &Mesh3d,
        Option<&MeshMaterial3d<StandardMaterial>>,
        Option<&MeshMaterial3d<SkyMaterial>>,
    )>();
    let mut meshes = meshes.iter(world).peekable();
    meshes.peek().is_some()
        && meshes.all(|(mesh, standard, sky)| {
            if let Some(handle) = standard {
                prepared(mesh.0.id(), handle.0.id().untyped())
                    && world
                        .resource::<Assets<StandardMaterial>>()
                        .get(&handle.0)
                        .is_some_and(|material| textures_uploaded(material, &uploaded))
            } else if let Some(handle) = sky {
                prepared(mesh.0.id(), handle.0.id().untyped())
                    && world
                        .resource::<Assets<SkyMaterial>>()
                        .get(&handle.0)
                        .is_some_and(|material| {
                            material
                                .clouds
                                .as_ref()
                                .is_none_or(|image| uploaded(image.id()))
                        })
            } else {
                false
            }
        })
}

fn textures_uploaded(
    material: &StandardMaterial,
    uploaded: impl Fn(AssetId<Image>) -> bool,
) -> bool {
    [
        &material.base_color_texture,
        &material.normal_map_texture,
        &material.metallic_roughness_texture,
        &material.occlusion_texture,
        &material.emissive_texture,
    ]
    .into_iter()
    .flatten()
    .all(|image| uploaded(image.id()))
}

// Projection precedes UI layout. Give returning labels their last measured
// dimensions so projection can place them before the first layout pass.
#[derive(Resource, Default)]
struct LabelSizes(Vec<(Vec3, Vec2)>);

fn remember_sizes(
    next: Res<NextState<AppState>>,
    labels: Query<(&WorldAnchor, &ComputedNode)>,
    mut sizes: ResMut<LabelSizes>,
) {
    if matches!(*next, NextState::Pending(AppState::Match)) {
        sizes.0 = labels
            .iter()
            .map(|(anchor, node)| {
                (
                    anchor.0,
                    node.unrounded_size() * node.inverse_scale_factor(),
                )
            })
            .collect();
    }
}

fn restore_sizes(
    mut sizes: ResMut<LabelSizes>,
    mut labels: Query<(&WorldAnchor, &mut ComputedNode), Added<WorldAnchor>>,
) {
    if sizes.0.is_empty() {
        return;
    }
    for (anchor, mut node) in &mut labels {
        if let Some((_, measured)) = sizes.0.iter().find(|(point, _)| *point == anchor.0) {
            node.unrounded_size = *measured;
            node.inverse_scale_factor = 1.0;
        }
    }
    sizes.0.clear();
}

// Filter before InputSystems, settings and picking consume their separate
// streams. Loading includes the PreUpdate before the first OnEnter(Home).
fn discard_clicks(
    mut buttons: ResMut<Messages<MouseButtonInput>>,
    mut wheel: ResMut<Messages<MouseWheel>>,
    mut events: ResMut<Messages<WindowEvent>>,
    mut cursor: Local<MessageCursor<WindowEvent>>,
) {
    buttons.clear();
    wheel.clear();
    // Picking reads the combined stream. Keep cursor positions and window events.
    let keep: Vec<_> = cursor
        .read(&events)
        .filter(|event| {
            !matches!(
                event,
                WindowEvent::MouseButtonInput(_)
                    | WindowEvent::MouseWheel(_)
                    | WindowEvent::KeyboardInput(_)
                    | WindowEvent::TouchInput(_)
            )
        })
        .cloned()
        .collect();
    events.clear();
    events.write_batch(keep);
    cursor.clear(&events);
}

fn discard_keys(
    state: Res<State<AppState>>,
    covers: Query<(), With<HomeCover>>,
    flags: Res<crate::GameFlags>,
    mut keys: ResMut<Messages<KeyboardInput>>,
    mut cursor: Local<MessageCursor<KeyboardInput>>,
    mut held: Local<Vec<KeyCode>>,
) {
    let covered = *state.get() == AppState::Loading || !covers.is_empty();
    if !covered && held.is_empty() {
        cursor.clear(&keys);
        return;
    }
    let mut keep = Vec::new();
    let mut discarded = false;
    for key in cursor.read(&keys) {
        let quit = flags.0.agent_playtest && key.key_code == KeyCode::F12;
        let from_cover = (key.repeat || !key.state.is_pressed()) && held.contains(&key.key_code);
        let blocked = (covered && !quit) || from_cover;
        if !key.repeat {
            held.retain(|code| *code != key.key_code);
            if blocked && key.state.is_pressed() {
                held.push(key.key_code);
            }
        }
        if blocked {
            discarded = true;
        } else {
            keep.push(key.clone());
        }
    }
    if discarded {
        keys.clear();
        keys.write_batch(keep);
        cursor.clear(&keys);
    }
}
