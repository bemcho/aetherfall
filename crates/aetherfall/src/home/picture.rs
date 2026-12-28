//! What must be ready before showing the Table, and what can run while it loads.

use crate::ui_theme::{UiFont, UiTheme};
use bevy::{
    asset::UntypedAssetId,
    ecs::message::{MessageCursor, MessageUpdateSystems},
    input::{
        keyboard::KeyboardInput,
        mouse::{MouseButtonInput, MouseWheel},
    },
    picking::PickingSystems,
    prelude::*,
    render::RenderApp,
    text::FontSource,
    window::WindowEvent,
};
use gt_camera::OrbitCameraPan;

use super::{
    HomeMode, HomeSystems,
    art::{
        banners::{self, BannerMaterial},
        city,
        metal::{self, MetalMaterial},
        resident_cloth::ClothMaterial,
        sky::{self, LandMaterial, SkyMaterial},
        surface,
        water::{self, FlowMaterial, PondMaterial, StoneMaterial},
        windows::{self, PaneMaterial},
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
        app.add_systems(
            First,
            (discard_keys, discard_clicks)
                .after(MessageUpdateSystems)
                .after(gt_splash::SplashSystems::Skip)
                .before(PickingSystems::Input)
                .before(PickingSystems::PostInput),
        )
        .configure_sets(
            PostUpdate,
            OrbitCameraPan.run_if(not(any_with_component::<HomeCover>)),
        );
    }
}

pub(crate) fn picture_pending(world: &mut World) -> Vec<&'static str> {
    let mut pending = Vec::new();
    // Dawn opens the card before HUD sync and layout. As with fonts, keep
    // the cover through that extraction and check again on the next one.
    if super::first_dawn_pending(
        *world.resource::<HomeMode>(),
        world.get_resource::<super::HomeGame>(),
    ) {
        pending.push("first dawn");
    }
    if surface::pending(world) {
        pending.push("city surfaces");
    }
    if super::walkers::actors::pending(world) {
        pending.push("residents");
    }
    if sky::painting_pending(world) {
        pending.push("sky");
    }
    if sky::waterfall_pending(world) {
        pending.push("waterfall");
    }
    if water::border_pending(world) {
        pending.push("city border");
    }
    if metal::pending(world) {
        pending.push("hall metals");
    }
    if windows::pending(world) {
        pending.push("tall windows");
    }
    if water::ponds_pending(world) {
        pending.push("tower ponds");
    }
    if banners::pending(world) {
        pending.push("banners");
    }
    if fonts_pending(world) {
        pending.push("fonts");
    }
    pending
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
    mesh_ready: impl Fn(AssetId<Mesh>) -> bool,
    material_ready: impl Fn(UntypedAssetId) -> bool,
    pending: &mut Vec<(&'static str, UntypedAssetId)>,
) -> [(&'static str, bool); 4] {
    pending.clear();
    // Meshes held for the first picture are waited for by the city, not here.
    let mut meshes = world.query_filtered::<(
        &Mesh3d,
        Option<&MeshMaterial3d<StandardMaterial>>,
        Option<&MeshMaterial3d<SkyMaterial>>,
        Option<&MeshMaterial3d<FlowMaterial>>,
        Option<&MeshMaterial3d<StoneMaterial>>,
        Option<&MeshMaterial3d<MetalMaterial>>,
        Option<&MeshMaterial3d<LandMaterial>>,
        Option<&MeshMaterial3d<PondMaterial>>,
        Option<&MeshMaterial3d<PaneMaterial>>,
        Option<&MeshMaterial3d<BannerMaterial>>,
        Option<&MeshMaterial3d<ClothMaterial>>,
    ), Without<city::HeldForFirstPicture>>();
    let mut meshes = meshes.iter(world).peekable();
    let mut meshes_ready = meshes.peek().is_some();
    let mut textures_ready = true;
    for (mesh, standard, sky, flow, stone, metal, land, pond, pane, banner, cloth) in meshes {
        meshes_ready = meshes_ready && mesh_ready(mesh.0.id());
        let (kind, id, textures) = if let Some(handle) = standard {
            let material = world.resource::<Assets<StandardMaterial>>().get(&handle.0);
            (
                "StandardMaterial",
                handle.0.id().untyped(),
                material.map(|m| textures_ready && textures_uploaded(m, &uploaded)),
            )
        } else if let Some(handle) = sky {
            let material = world.resource::<Assets<SkyMaterial>>().get(&handle.0);
            (
                "SkyMaterial",
                handle.0.id().untyped(),
                material.map(|m| {
                    textures_ready && m.clouds.as_ref().is_none_or(|image| uploaded(image.id()))
                }),
            )
        } else if let Some(handle) = flow {
            let material = world.resource::<Assets<FlowMaterial>>().get(&handle.0);
            (
                "FlowMaterial",
                handle.0.id().untyped(),
                material.map(|m| textures_ready && textures_uploaded(&m.base, &uploaded)),
            )
        } else if let Some(handle) = stone {
            let material = world.resource::<Assets<StoneMaterial>>().get(&handle.0);
            (
                "StoneMaterial",
                handle.0.id().untyped(),
                material.map(|m| textures_ready && stone_textures_uploaded(m, &uploaded)),
            )
        } else if let Some(handle) = metal {
            let material = world.resource::<Assets<MetalMaterial>>().get(&handle.0);
            (
                "MetalMaterial",
                handle.0.id().untyped(),
                material.map(|m| textures_ready && textures_uploaded(&m.base, &uploaded)),
            )
        } else if let Some(handle) = land {
            // It has no textures.
            let material = world.resource::<Assets<LandMaterial>>().get(&handle.0);
            (
                "LandMaterial",
                handle.0.id().untyped(),
                material.map(|_| textures_ready),
            )
        } else if let Some(handle) = pond {
            let material = world.resource::<Assets<PondMaterial>>().get(&handle.0);
            (
                "PondMaterial",
                handle.0.id().untyped(),
                material.map(|m| {
                    textures_ready
                        && textures_uploaded(&m.base, &uploaded)
                        && uploaded(m.extension.ripples().id())
                }),
            )
        } else if let Some(handle) = pane {
            let material = world.resource::<Assets<PaneMaterial>>().get(&handle.0);
            (
                "PaneMaterial",
                handle.0.id().untyped(),
                material.map(|m| {
                    let [lit, day] = m.extension.pictures();
                    textures_ready
                        && textures_uploaded(&m.base, &uploaded)
                        && uploaded(lit.id())
                        && uploaded(day.id())
                }),
            )
        } else if let Some(handle) = banner {
            let material = world.resource::<Assets<BannerMaterial>>().get(&handle.0);
            (
                "BannerMaterial",
                handle.0.id().untyped(),
                material.map(|m| {
                    textures_ready
                        && textures_uploaded(&m.base, &uploaded)
                        && uploaded(m.extension.designs().id())
                }),
            )
        } else if let Some(handle) = cloth {
            let material = world.resource::<Assets<ClothMaterial>>().get(&handle.0);
            (
                "ClothMaterial",
                handle.0.id().untyped(),
                material.map(|m| {
                    textures_ready
                        && textures_uploaded(&m.base, &uploaded)
                        && uploaded(m.extension.mask().id())
                }),
            )
        } else {
            ("unknown material on mesh", mesh.0.id().untyped(), None)
        };
        if (textures.is_none() || !material_ready(id)) && !pending.contains(&(kind, id)) {
            pending.push((kind, id));
        }
        textures_ready = textures.unwrap_or(textures_ready);
    }
    [
        ("meshes", meshes_ready),
        ("materials", pending.is_empty()),
        ("textures", textures_ready),
        ("new city", !city::awaited(world)),
    ]
}

/// The plain material's textures and, on a marked mesh, the border's second map.
fn stone_textures_uploaded(
    material: &StoneMaterial,
    uploaded: impl Fn(AssetId<Image>) -> bool,
) -> bool {
    let second = material.extension.second_map();
    textures_uploaded(&material.base, &uploaded) && second.is_none_or(|map| uploaded(map.id()))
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
    fn flow_needs_its_asset_prepared_material_and_uploaded_base_texture() {
        use crate::home::art::water::test_flow_material;

        let mut world = World::new();
        let mut materials = Assets::<FlowMaterial>::default();
        let mut flow = test_flow_material();
        let texture = Handle::<Image>::default();
        let image = texture.id();
        flow.base.normal_map_texture = Some(texture);
        let handle = materials.add(flow);
        let id = handle.id();
        world.insert_resource(materials);
        world.spawn((Mesh3d::default(), MeshMaterial3d(handle)));

        let check = |world: &mut World, gpu_ready: bool, uploaded: bool| {
            let mut pending = Vec::new();
            let ready = picture_prepared(
                world,
                |asset| asset != image || uploaded,
                |_| true,
                |asset| asset == id.untyped() && gpu_ready,
                &mut pending,
            );
            let missing: Vec<_> = ready
                .into_iter()
                .filter_map(|(name, ready)| (!ready).then_some(name))
                .collect();
            (missing, pending)
        };
        let waiting = (vec!["materials"], vec![("FlowMaterial", id.untyped())]);
        assert_eq!(check(&mut world, false, true), waiting);
        assert_eq!(check(&mut world, true, false), (vec!["textures"], vec![]));
        assert_eq!(check(&mut world, true, true), (vec![], vec![]));
        world.resource_mut::<Assets<FlowMaterial>>().remove(id);
        assert_eq!(check(&mut world, true, true), waiting);
    }

    #[test]
    fn stone_needs_its_asset_prepared_material_and_uploaded_base_maps() {
        use crate::home::art::water::test_stone_material;

        let mut world = World::new();
        let mut materials = Assets::<StoneMaterial>::default();
        let mut stone = test_stone_material();
        let texture = Handle::<Image>::default();
        let image = texture.id();
        stone.base.base_color_texture = Some(texture);
        let handle = materials.add(stone);
        let id = handle.id();
        world.insert_resource(materials);
        world.spawn((Mesh3d::default(), MeshMaterial3d(handle)));

        let check = |world: &mut World, gpu_ready: bool, uploaded: bool| {
            let mut pending = Vec::new();
            let ready = picture_prepared(
                world,
                |asset| asset != image || uploaded,
                |_| true,
                |asset| asset == id.untyped() && gpu_ready,
                &mut pending,
            );
            let missing: Vec<_> = ready
                .into_iter()
                .filter_map(|(name, ready)| (!ready).then_some(name))
                .collect();
            (missing, pending)
        };
        let waiting = (vec!["materials"], vec![("StoneMaterial", id.untyped())]);
        assert_eq!(check(&mut world, false, true), waiting);
        assert_eq!(check(&mut world, true, false), (vec!["textures"], vec![]));
        assert_eq!(check(&mut world, true, true), (vec![], vec![]));
        world.resource_mut::<Assets<StoneMaterial>>().remove(id);
        assert_eq!(check(&mut world, true, true), waiting);
    }

    #[test]
    fn the_hall_metal_needs_its_asset_prepared_material_and_uploaded_maps() {
        use crate::home::art::metal::test_metal_material;

        let mut world = World::new();
        let mut materials = Assets::<MetalMaterial>::default();
        let mut metal = test_metal_material();
        let texture = Handle::<Image>::default();
        let image = texture.id();
        metal.base.metallic_roughness_texture = Some(texture);
        let handle = materials.add(metal);
        let id = handle.id();
        world.insert_resource(materials);
        world.spawn((Mesh3d::default(), MeshMaterial3d(handle)));

        let check = |world: &mut World, gpu_ready: bool, uploaded: bool| {
            let mut pending = Vec::new();
            let ready = picture_prepared(
                world,
                |asset| asset != image || uploaded,
                |_| true,
                |asset| asset == id.untyped() && gpu_ready,
                &mut pending,
            );
            let missing: Vec<_> = ready
                .into_iter()
                .filter_map(|(name, ready)| (!ready).then_some(name))
                .collect();
            (missing, pending)
        };
        let waiting = (vec!["materials"], vec![("MetalMaterial", id.untyped())]);
        assert_eq!(check(&mut world, false, true), waiting);
        assert_eq!(check(&mut world, true, false), (vec!["textures"], vec![]));
        assert_eq!(check(&mut world, true, true), (vec![], vec![]));
        world.resource_mut::<Assets<MetalMaterial>>().remove(id);
        assert_eq!(check(&mut world, true, true), waiting);
    }

    #[test]
    fn a_pond_needs_its_asset_prepared_material_and_uploaded_ripples() {
        use crate::home::art::water::test_pond_material;

        let mut world = World::new();
        let mut materials = Assets::<PondMaterial>::default();
        let ripples = Handle::<Image>::default();
        let image = ripples.id();
        let handle = materials.add(test_pond_material(ripples));
        let id = handle.id();
        world.insert_resource(materials);
        world.spawn((Mesh3d::default(), MeshMaterial3d(handle)));

        let missing = |world: &mut World, gpu_ready: bool, uploaded: bool| -> Vec<&'static str> {
            picture_prepared(
                world,
                |asset| asset != image || uploaded,
                |_| true,
                |asset| asset == id.untyped() && gpu_ready,
                &mut Vec::new(),
            )
            .into_iter()
            .filter_map(|(name, ready)| (!ready).then_some(name))
            .collect()
        };
        assert_eq!(missing(&mut world, false, true), ["materials"]);
        assert_eq!(missing(&mut world, true, false), ["textures"]);
        assert!(missing(&mut world, true, true).is_empty());
    }

    #[test]
    fn a_banner_needs_its_asset_prepared_material_and_uploaded_designs() {
        use crate::home::art::banners::test_banner_material;

        let mut world = World::new();
        let mut materials = Assets::<BannerMaterial>::default();
        let designs = Handle::<Image>::default();
        let image = designs.id();
        let handle = materials.add(test_banner_material(designs));
        let id = handle.id();
        world.insert_resource(materials);
        world.spawn((Mesh3d::default(), MeshMaterial3d(handle)));

        let missing = |world: &mut World, gpu_ready: bool, uploaded: bool| -> Vec<&'static str> {
            picture_prepared(
                world,
                |asset| asset != image || uploaded,
                |_| true,
                |asset| asset == id.untyped() && gpu_ready,
                &mut Vec::new(),
            )
            .into_iter()
            .filter_map(|(name, ready)| (!ready).then_some(name))
            .collect()
        };
        assert_eq!(missing(&mut world, false, true), ["materials"]);
        assert_eq!(missing(&mut world, true, false), ["textures"]);
        assert!(missing(&mut world, true, true).is_empty());
    }

    #[test]
    fn a_cloth_needs_its_asset_prepared_material_and_uploaded_mask() {
        use crate::home::{art::resident_cloth::cloth_material, walkers::clothes::ClothesRules};

        let mut world = World::new();
        let mut materials = Assets::<ClothMaterial>::default();
        let mask = bevy::asset::uuid_handle!("5d0c4b1e-7a54-4b0c-9b1c-2f7f0f5e6a03");
        let image: AssetId<Image> = mask.id();
        let clothes = ClothesRules::as_written();
        let first = clothes.of(0).expect("the first figure is a person");
        let handle = materials.add(cloth_material(&StandardMaterial::default(), first, mask));
        let id = handle.id();
        world.insert_resource(materials);
        world.spawn((Mesh3d::default(), MeshMaterial3d(handle)));

        let missing = |world: &mut World, gpu_ready: bool, uploaded: bool| -> Vec<&'static str> {
            picture_prepared(
                world,
                |asset| asset != image || uploaded,
                |_| true,
                |asset| asset == id.untyped() && gpu_ready,
                &mut Vec::new(),
            )
            .into_iter()
            .filter_map(|(name, ready)| (!ready).then_some(name))
            .collect()
        };
        assert_eq!(missing(&mut world, false, true), ["materials"]);
        assert_eq!(missing(&mut world, true, false), ["textures"]);
        assert!(missing(&mut world, true, true).is_empty());
    }

    #[test]
    fn a_pane_needs_its_asset_prepared_material_and_both_pictures_of_its_rooms() {
        use crate::home::art::windows::test_pane_material;

        let lit = bevy::asset::uuid_handle!("5d0c4b1e-7a54-4b0c-9b1c-2f7f0f5e6a01");
        let day = bevy::asset::uuid_handle!("5d0c4b1e-7a54-4b0c-9b1c-2f7f0f5e6a02");
        let pictures: [AssetId<Image>; 2] = [lit.id(), day.id()];
        let mut world = World::new();
        let mut materials = Assets::<PaneMaterial>::default();
        let handle = materials.add(test_pane_material(lit, day));
        world.insert_resource(materials);
        world.spawn((Mesh3d::default(), MeshMaterial3d(handle)));

        let missing = |world: &mut World, built: bool, absent: &[AssetId<Image>]| {
            picture_prepared(
                world,
                |image| !absent.contains(&image),
                |_| true,
                |_| built,
                &mut Vec::new(),
            )
            .into_iter()
            .filter_map(|(name, ready)| (!ready).then_some(name))
            .collect::<Vec<_>>()
        };

        assert_eq!(missing(&mut world, false, &[]), ["materials"]);
        for picture in pictures {
            assert_eq!(missing(&mut world, true, &[picture]), ["textures"]);
        }
        assert!(missing(&mut world, true, &[]).is_empty());
    }

    #[test]
    fn a_marked_mesh_is_waited_for_until_its_second_map_is_uploaded() {
        use crate::home::art::water::{test_bordered_stone_material, test_stone_material};

        let second = bevy::asset::uuid_handle!("0b7a3f52-1d1e-4f0a-9a57-2f6c1f0f8d11");
        let ready = |stone: StoneMaterial| {
            let mut world = World::new();
            let mut materials = Assets::<StoneMaterial>::default();
            let handle = materials.add(stone);
            world.insert_resource(materials);
            world.spawn((Mesh3d::default(), MeshMaterial3d(handle)));
            let second_is_missing = |image: AssetId<Image>| image != second.id();
            let ready = picture_prepared(
                &mut world,
                second_is_missing,
                |_| true,
                |_| true,
                &mut Vec::new(),
            );
            ready.into_iter().all(|(_, ready)| ready)
        };

        let marked = test_bordered_stone_material(second.clone());
        assert!(!ready(marked), "a marked mesh needs its second map");
        assert!(ready(test_stone_material()), "an unmarked one has none");
    }

    /// Every kind of material on the meshes of Clouds Ultra is known here, so the cover can lift.
    #[test]
    fn at_clouds_ultra_the_picture_waits_for_the_shelves_and_for_no_unknown_material() {
        let scratch = crate::tests::Scratch::new("cover-clouds-ultra");
        std::fs::write(scratch.0.join("settings.txt"), "game.clouds = ultra\n").unwrap();
        let mut app = crate::tests::launch_app_with(&scratch, &["--rock-city"], |_| {});
        app.update();
        app.update();
        let world = app.world_mut();
        let shelves = world
            .query::<&MeshMaterial3d<LandMaterial>>()
            .single(world)
            .expect("the shelves of Clouds Ultra")
            .0
            .id()
            .untyped();

        let mut pending_unless = |prepared: &dyn Fn(UntypedAssetId) -> bool| {
            let mut pending = Vec::new();
            picture_prepared(world, |_| true, |_| true, prepared, &mut pending);
            pending
        };
        assert_eq!(
            pending_unless(&|id| id != shelves),
            [("LandMaterial", shelves)]
        );
        assert_eq!(pending_unless(&|_| true), []);
    }

    #[test]
    fn failed_font_stops_holding_the_picture() {
        let scratch = crate::tests::Scratch::new("cover-font-fallback");
        let mut app = crate::tests::base_app(&scratch, &[]);
        let server = app.world().resource::<AssetServer>().clone();
        let missing =
            server.add_async(async { Err::<Font, _>(std::io::Error::other("missing font")) });
        assert!(font_pending(app.world(), missing.id()));
        crate::home::wait_for_failure(&mut app, missing.id());
        assert!(!font_pending(app.world(), missing.id()));
    }

    #[test]
    fn picking_ignores_covered_presses_and_delivers_each_release_once() {
        use crate::{
            tests::{Scratch, base_app, key},
            widgets::ui_fixtures::{add_ui_layout, open_the_screen, point_at, queue_button},
        };
        use bevy::{
            app::SubApp,
            input::ButtonState::{Pressed, Released},
            picking::events::{PointerClick, PointerRelease},
            ui_widgets::Button,
        };

        #[derive(Resource, Default)]
        struct Received {
            clicks: usize,
            releases: usize,
        }

        let scratch = Scratch::new("cover-picking");
        let mut app = base_app(&scratch, &[]);
        add_ui_layout(&mut app);
        let screen = open_the_screen(&mut app);
        app.insert_sub_app(RenderApp, SubApp::new());
        let flags = crate::args::parse(&[crate::GAME_ID.to_owned()]).unwrap();
        add(&mut app, &flags);
        app.insert_state(AppState::Home)
            .insert_resource(crate::GameFlags(flags))
            .init_resource::<Received>();
        app.world_mut()
            .spawn((
                Button,
                Node {
                    width: px(100),
                    height: px(100),
                    ..default()
                },
            ))
            .observe(|_: On<PointerClick>, mut events: ResMut<Received>| events.clicks += 1)
            .observe(|_: On<PointerRelease>, mut events: ResMut<Received>| events.releases += 1);
        let counts = |app: &App| {
            let events = app.world().resource::<Received>();
            (events.clicks, events.releases)
        };
        app.update();
        app.update();
        point_at(&mut app, screen, Vec2::splat(50.0));

        let cover = app.world_mut().spawn(HomeCover).id();
        queue_button(&mut app, screen, Pressed);
        app.update();
        queue_button(&mut app, screen, Released);
        app.update();
        assert_eq!(counts(&app), (0, 1));
        app.world_mut().despawn(cover);
        app.update();
        assert_eq!(counts(&app), (0, 1));

        queue_button(&mut app, screen, Pressed);
        app.update();
        let cover = app.world_mut().spawn(HomeCover).id();
        // Force a rewrite of the combined stream alongside the kept release.
        key(&mut app, KeyCode::KeyX, Pressed);
        queue_button(&mut app, screen, Released);
        app.update();
        assert_eq!(counts(&app), (1, 2));
        app.world_mut().despawn(cover);
        app.update();
        assert_eq!(counts(&app), (1, 2));

        queue_button(&mut app, screen, Pressed);
        app.update();
        queue_button(&mut app, screen, Released);
        app.update();
        assert_eq!(counts(&app), (2, 3));
    }
}
