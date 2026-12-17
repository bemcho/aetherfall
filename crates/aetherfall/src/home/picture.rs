//! What must be ready before showing the Table, and what can run while it loads.

use crate::ui_theme::{UiFont, UiTheme};
use bevy::{
    asset::UntypedAssetId,
    ecs::message::MessageCursor,
    input::{
        keyboard::KeyboardInput,
        mouse::{MouseButtonInput, MouseWheel},
    },
    prelude::*,
    render::RenderApp,
    text::FontSource,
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
        app.add_systems(OnEnter(AppState::Home), super::log_home_ready);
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
        app.add_systems(First, (discard_keys, discard_clicks))
            .configure_sets(
                PostUpdate,
                OrbitCameraPan.run_if(not(any_with_component::<HomeCover>)),
            );
    }
}

pub(crate) fn picture_pending(world: &mut World) -> bool {
    surface::pending(world) || sky::painting_pending(world) || fonts_pending(world)
}

// Bevy registers newly loaded fonts before UI layout. The next clear
// extraction follows another projection using that layout's measurements.
fn fonts_pending(world: &World) -> bool {
    let theme = world.resource::<UiTheme>();
    [
        UiFont::Heading,
        UiFont::Body,
        UiFont::BodyMedium,
        UiFont::Mono,
    ]
    .into_iter()
    .any(|role| match theme.font(role, UiTheme::HUD_TEXT_PX).font {
        FontSource::Handle(font) => font_pending(world, font.id()),
        _ => false,
    })
}

fn font_pending(world: &World, id: AssetId<Font>) -> bool {
    !world.resource::<Assets<Font>>().contains(id)
        && !world.resource::<AssetServer>().load_state(id).is_failed()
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
    state: Res<State<AppState>>,
    covers: Query<(), With<HomeCover>>,
    mut buttons: ResMut<Messages<MouseButtonInput>>,
    mut wheel: ResMut<Messages<MouseWheel>>,
    mut events: ResMut<Messages<WindowEvent>>,
    mut cursor: Local<MessageCursor<WindowEvent>>,
    mut mouse: Local<MessageCursor<MouseButtonInput>>,
) {
    if *state.get() != AppState::Loading && covers.is_empty() {
        cursor.clear(&events);
        mouse.clear(&buttons);
        return;
    }
    wheel.clear();
    discard(&mut buttons, &mut mouse, |button| button.state.is_pressed());
    // Picking reads the combined stream, including releases for existing drags.
    discard(&mut events, &mut cursor, |event| match event {
        WindowEvent::MouseButtonInput(button) => button.state.is_pressed(),
        WindowEvent::KeyboardInput(key) => key.state.is_pressed(),
        WindowEvent::MouseWheel(_) => true,
        WindowEvent::TouchInput(touch) => touch.phase == bevy::input::touch::TouchPhase::Started,
        _ => false,
    });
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
    discard(&mut keys, &mut cursor, |key| {
        let code = key.key_code;
        let blocked =
            covered && key.state.is_pressed() && !(flags.0.agent_playtest && code == KeyCode::F12);
        if key.repeat && key.state.is_pressed() {
            return blocked || held.contains(&code);
        }
        held.retain(|held| *held != code);
        if blocked {
            held.push(code);
        }
        blocked
    });
}

// Rewriting only unread messages avoids delivering last frame's releases twice.
fn discard<M: Message + Clone>(
    messages: &mut Messages<M>,
    cursor: &mut MessageCursor<M>,
    mut drop_message: impl FnMut(&M) -> bool,
) {
    let count = cursor.len(messages);
    let keep: Vec<_> = cursor
        .read(messages)
        .filter(|m| !drop_message(m))
        .cloned()
        .collect();
    if keep.len() != count {
        messages.clear();
        messages.write_batch(keep);
        cursor.clear(messages);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_font_stops_holding_the_picture() {
        let scratch = crate::tests::Scratch::new("cover-font-fallback");
        let mut app = crate::tests::base_app(&scratch, &[]);
        let server = app.world().resource::<AssetServer>().clone();
        let missing =
            server.add_async(async { Err::<Font, _>(std::io::Error::other("missing font")) });
        assert!(font_pending(app.world(), missing.id()));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while !server.load_state(missing.id()).is_failed() {
            app.update();
            assert!(std::time::Instant::now() < deadline);
        }
        assert!(!font_pending(app.world(), missing.id()));
    }
}
