//! Hide the first battle frames while the renderer prepares the islands.

use std::time::Duration;

use bevy::{
    pbr::PreparedMaterial,
    prelude::*,
    render::{
        Extract, ExtractSchedule, MainWorld, RenderApp, erased_render_asset::ErasedRenderAssets,
        mesh::RenderMesh, render_asset::RenderAssets, render_resource::PipelineCache,
        texture::GpuImage,
    },
    ui::FocusPolicy,
    ui_render::RenderUiSystems,
};

use super::{DeckPlate, deck::PendingAtlas};
use crate::{AppState, camera::SKY};

const LIMIT: Duration = Duration::from_secs(3);

#[derive(Component)]
pub(super) struct Cover {
    started: Duration,
    atlas_clear: bool,
    pub(super) uploaded: Option<AssetId<Image>>,
}

#[derive(Resource)]
struct PictureReady;

pub(super) fn add_cover(app: &mut App) {
    let Some(render) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    render.add_systems(
        ExtractSchedule,
        check_renderer
            .before(RenderUiSystems::ExtractChanges)
            .run_if(|cover: Extract<Query<(), With<Cover>>>| !cover.is_empty()),
    );
    app.add_systems(OnEnter(AppState::Match), show)
        .add_systems(Last, expire);
}

fn show(mut commands: Commands, time: Res<Time<Real>>, ready: Option<Res<PictureReady>>) {
    if ready.is_some() {
        info!("Battle shown after 0 ms");
        return;
    }
    commands.spawn((
        Cover {
            started: time.elapsed(),
            atlas_clear: false,
            uploaded: None,
        },
        DespawnOnExit(AppState::Match),
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            ..default()
        },
        BackgroundColor(SKY),
        GlobalZIndex(2),
        Pickable::IGNORE,
        FocusPolicy::Pass,
    ));
}

fn expire(mut commands: Commands, time: Res<Time<Real>>, covers: Query<(Entity, &Cover)>) {
    for (entity, cover) in &covers {
        if time.elapsed() - cover.started >= LIMIT {
            warn!("Battle loading cover expired after {LIMIT:?}");
            commands.entity(entity).despawn();
        }
    }
}

// Extraction sees the completed render frame even with pipelined rendering.
// Remove the cover before UI extraction so this frame already shows the battle.
fn check_renderer(
    mut main: ResMut<MainWorld>,
    pipelines: Res<PipelineCache>,
    images: Res<RenderAssets<GpuImage>>,
    meshes: Res<RenderAssets<RenderMesh>>,
    materials: Res<ErasedRenderAssets<PreparedMaterial>>,
) {
    check_picture(
        &mut main,
        pipelines.waiting_pipelines().next().is_none(),
        |id| images.get(id).is_some(),
        |mesh, material| meshes.get(mesh).is_some() && materials.get(material).is_some(),
    );
}

fn check_picture(
    world: &mut World,
    pipelines_ready: bool,
    uploaded: impl Fn(AssetId<Image>) -> bool,
    prepared: impl Fn(AssetId<Mesh>, AssetId<StandardMaterial>) -> bool,
) {
    let mut plates = world.query_filtered::<
        (Option<&Mesh3d>, Option<&MeshMaterial3d<StandardMaterial>>),
        With<DeckPlate>,
    >();
    let mut plates = plates.iter(world).peekable();
    let all_prepared = plates.peek().is_some()
        && plates.all(|plate| match plate {
            (Some(mesh), Some(material)) => prepared(mesh.0.id(), material.0.id()),
            _ => false,
        });
    let pending = world
        .query::<&PendingAtlas>()
        .iter(world)
        .next()
        .map(|atlas| atlas.0.id());
    let Ok((entity, mut cover)) = world.query::<(Entity, &mut Cover)>().single_mut(world) else {
        return;
    };
    // The first extraction without PendingAtlas can still see the plain material.
    if all_prepared && pipelines_ready && pending.is_none() && cover.atlas_clear {
        let started = cover.started;
        let elapsed = world.resource::<Time<Real>>().elapsed() - started;
        info!("Battle shown after {} ms", elapsed.as_millis());
        world.insert_resource(PictureReady);
        world.despawn(entity);
    } else {
        cover.atlas_clear = pending.is_none();
        cover.uploaded = pending.filter(|&id| uploaded(id));
    }
}

#[cfg(test)]
mod tests {
    use bevy::{app::SubApp, audio::AudioSource, input::ButtonState, time::TimeUpdateStrategy};

    use super::*;
    use crate::{
        scene::DeckAtlas,
        tests::{Scratch, game_app, key, launch_app_with, tap},
    };

    fn entities<T: Component>(world: &mut World) -> Vec<Entity> {
        world
            .query_filtered::<Entity, With<T>>()
            .iter(world)
            .collect()
    }

    fn preview(scratch: &Scratch) -> App {
        let mut app = launch_app_with(scratch, &["--rock-city"], |app| {
            app.init_asset::<AudioSource>();
            app.insert_sub_app(RenderApp, SubApp::new());
        });
        app.update();
        app
    }

    fn enter(app: &mut App) {
        key(app, KeyCode::F9, ButtonState::Pressed);
        app.update();
        assert_eq!(
            *app.world().resource::<State<AppState>>().get(),
            AppState::Match
        );
        key(app, KeyCode::F9, ButtonState::Released);
    }

    #[test]
    fn release_requires_every_plate_and_the_final_material_frame() {
        let scratch = Scratch::new("cover-plates");
        let mut app = preview(&scratch);
        enter(&mut app);
        let world = app.world_mut();
        let [cover] = entities::<Cover>(world)[..] else {
            panic!("expected one cover")
        };
        let node = world.entity(cover);
        assert_eq!(node.get::<BackgroundColor>(), Some(&BackgroundColor(SKY)));
        assert_eq!(node.get::<Pickable>(), Some(&Pickable::IGNORE));
        assert_eq!(node.get::<FocusPolicy>(), Some(&FocusPolicy::Pass));
        let layer = node.get::<GlobalZIndex>().unwrap().0;
        assert_eq!(layer, 2);
        let hint = world
            .query_filtered::<&GlobalZIndex, With<crate::widgets::WorldAnchorExclusion>>()
            .iter(world)
            .map(|z| z.0)
            .max()
            .unwrap();
        assert!(hint < layer && layer < 950); // Pause is the lowest template dialog.

        let plates = entities::<DeckPlate>(world);
        assert!(plates.len() > 1);
        let last = *plates.last().unwrap();
        let mesh = world.get::<Mesh3d>(last).unwrap().0.id();
        let handle = world.get::<MeshMaterial3d<StandardMaterial>>(last).unwrap();
        let material = handle.0.id();
        let ready = |_, _| true;
        check_picture(world, true, |_| true, ready);
        assert_eq!(entities::<Cover>(world), [cover]);
        check_picture(world, true, |_| true, |id, _| id != mesh);
        assert_eq!(entities::<Cover>(world), [cover]);
        check_picture(world, true, |_| true, |_, id| id != material);
        assert_eq!(entities::<Cover>(world), [cover]);
        check_picture(world, false, |_| true, ready);
        assert_eq!(entities::<Cover>(world), [cover]);
        for plate in plates {
            world.entity_mut(plate).remove::<DeckPlate>();
        }
        check_picture(world, true, |_| true, ready);
        assert_eq!(entities::<Cover>(world), [cover]);
        let failed = world
            .resource::<AssetServer>()
            .add_async(async { Err::<Image, _>(std::io::Error::other("missing atlas")) });
        world
            .entity_mut(last)
            .insert((DeckPlate, PendingAtlas(failed)));
        check_picture(world, true, |_| true, ready);
        assert_eq!(entities::<Cover>(world), [cover]);
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while app.world().get::<PendingAtlas>(last).is_some() {
            app.update();
            assert!(std::time::Instant::now() < deadline);
        }
        let world = app.world_mut();
        check_picture(world, true, |_| true, ready);
        assert_eq!(entities::<Cover>(world), [cover]);
        check_picture(world, true, |_| true, ready);
        assert!(entities::<Cover>(world).is_empty());
    }

    fn textured_plates(world: &mut World, atlas: AssetId<Image>) {
        let plates = entities::<DeckPlate>(world);
        assert!(!plates.is_empty());
        let materials = world.resource::<Assets<StandardMaterial>>();
        for plate in plates {
            let handle = world
                .get::<MeshMaterial3d<StandardMaterial>>(plate)
                .unwrap();
            let texture = &materials.get(&handle.0).unwrap().base_color_texture;
            assert_eq!(texture.as_ref().map(Handle::id), Some(atlas));
        }
    }

    // Supply the same in-memory image on each request without a KTX2 loader.
    fn resident_atlas(app: &mut App) -> Handle<Image> {
        let atlas = app.world().resource::<AssetServer>().add(Image::default());
        let image = atlas.clone();
        app.add_systems(
            OnEnter(AppState::Match),
            (move |mut atlas: ResMut<DeckAtlas>| atlas.0 = Some(image.clone()))
                .after(crate::scene::refresh_atlas)
                .before(crate::scene::spawn_scene),
        );
        atlas
    }

    #[test]
    fn failed_atlas_is_loading_again_on_reentry() {
        use bevy::image::{CompressedImageFormatSupport, CompressedImageFormats};

        let scratch = Scratch::new("cover-atlas-retry");
        let mut app = preview(&scratch);
        // No image loader is registered, so the path fails even without a fixture.
        app.insert_resource(CompressedImageFormatSupport(CompressedImageFormats::BC));
        tap(&mut app, KeyCode::F9);
        let id = app.world().resource::<DeckAtlas>().0.as_ref().unwrap().id();
        let server = app.world().resource::<AssetServer>().clone();
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while !server.load_state(id).is_failed() {
            app.update();
            assert!(std::time::Instant::now() < deadline);
        }
        app.world_mut()
            .remove_resource::<CompressedImageFormatSupport>();
        tap(&mut app, KeyCode::F9);
        app.insert_resource(CompressedImageFormatSupport(CompressedImageFormats::BC));
        enter(&mut app);
        assert!(server.load_state(id).is_loading());
    }

    #[test]
    fn warm_entry_has_textured_plates_and_no_cover_in_the_entry_frame() {
        let scratch = Scratch::new("cover-warm");
        let mut app = preview(&scratch);
        let id = resident_atlas(&mut app).id();
        tap(&mut app, KeyCode::F9);
        let extract = |app: &mut App, uploaded| {
            check_picture(app.world_mut(), true, |_| uploaded, |_, _| true)
        };
        extract(&mut app, false);
        app.update();
        assert!(!entities::<PendingAtlas>(app.world_mut()).is_empty());
        extract(&mut app, true);
        app.update();
        textured_plates(app.world_mut(), id);
        extract(&mut app, true);
        assert_eq!(entities::<Cover>(app.world_mut()).len(), 1);
        app.update();
        extract(&mut app, true);
        assert!(entities::<Cover>(app.world_mut()).is_empty());
        tap(&mut app, KeyCode::F9);
        let resident = app.world().resource::<DeckAtlas>().0.as_ref().unwrap();
        assert!(resident.is_strong() && resident.id() == id);
        enter(&mut app);
        assert!(entities::<Cover>(app.world_mut()).is_empty());
        textured_plates(app.world_mut(), id);
    }

    #[test]
    fn neither_leaving_nor_expiring_at_three_real_seconds_marks_the_picture_ready() {
        let scratch = Scratch::new("cover-retry");
        let mut app = preview(&scratch);
        tap(&mut app, KeyCode::F9);
        assert_eq!(entities::<Cover>(app.world_mut()).len(), 1);
        tap(&mut app, KeyCode::F9);
        assert!(entities::<Cover>(app.world_mut()).is_empty());
        enter(&mut app);
        app.world_mut().resource_mut::<Time<Virtual>>().pause();
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            2999,
        )));
        app.update();
        assert_eq!(entities::<Cover>(app.world_mut()).len(), 1);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(1)));
        app.update();
        assert!(entities::<Cover>(app.world_mut()).is_empty());
        tap(&mut app, KeyCode::F9);
        tap(&mut app, KeyCode::F9);
        assert_eq!(entities::<Cover>(app.world_mut()).len(), 1);
    }

    #[test]
    fn without_a_renderer_the_cpu_atlas_is_enough() {
        let scratch = Scratch::new("cover-headless");
        let mut app = game_app(&scratch, &[]);
        let atlas = resident_atlas(&mut app);
        let missing = app
            .world_mut()
            .spawn((
                MeshMaterial3d::<StandardMaterial>::default(),
                PendingAtlas(atlas.clone()),
            ))
            .id();
        app.update();
        assert!(entities::<Cover>(app.world_mut()).is_empty());
        app.update();
        textured_plates(app.world_mut(), atlas.id());
        assert!(app.world().get::<PendingAtlas>(missing).is_some());
    }
}
