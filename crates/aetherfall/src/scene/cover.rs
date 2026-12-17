//! Hide the first battle frames while the renderer prepares the islands.

use std::time::Duration;

use bevy::{
    prelude::*,
    render::{
        Extract, ExtractSchedule, MainWorld, RenderApp, render_asset::RenderAssets,
        render_resource::PipelineCache, texture::GpuImage,
    },
    ui::FocusPolicy,
    ui_render::RenderUiSystems,
};

use super::deck::PendingAtlas;
use crate::{AppState, ui_theme::SCRIM};

const LIMIT: Duration = Duration::from_secs(8);

#[derive(Component)]
pub(super) struct Cover {
    started: Duration,
    submitted: bool,
    pub(super) uploaded: Option<AssetId<Image>>,
}

pub(super) fn add_cover(app: &mut App) {
    app.add_systems(OnEnter(AppState::Match), show)
        .add_systems(Last, expire);
    if let Some(render) = app.get_sub_app_mut(RenderApp) {
        render.add_systems(
            ExtractSchedule,
            check_renderer
                .before(RenderUiSystems::ExtractChanges)
                .run_if(|cover: Extract<Query<(), With<Cover>>>| !cover.is_empty()),
        );
    }
}

fn show(mut commands: Commands, time: Res<Time<Real>>) {
    commands.spawn((
        Cover {
            started: time.elapsed(),
            submitted: false,
            uploaded: None,
        },
        DespawnOnExit(AppState::Match),
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            ..default()
        },
        BackgroundColor(SCRIM),
        GlobalZIndex(1),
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
) {
    let ready = pipelines.waiting_pipelines().next().is_none();
    check_picture(&mut main, ready, |id| images.get(id).is_some());
}

fn check_picture(
    world: &mut World,
    pipelines_ready: bool,
    uploaded: impl Fn(AssetId<Image>) -> bool,
) {
    // All plates share one masonry atlas.
    let pending = world
        .query::<&PendingAtlas>()
        .iter(world)
        .next()
        .map(|atlas| atlas.0.id());
    let mut covers = world.query::<(Entity, &mut Cover)>();
    let Ok((entity, mut cover)) = covers.single_mut(world) else {
        return;
    };
    // On entry the cache still describes the previous scene.
    if cover.submitted && pipelines_ready && pending.is_none() {
        world.despawn(entity);
    } else {
        cover.submitted = true;
        cover.uploaded = pending.filter(|&id| uploaded(id));
    }
}

#[cfg(test)]
mod tests {
    use bevy::{asset::LoadState, audio::AudioSource, time::TimeUpdateStrategy};

    use super::*;
    use crate::tests::{Scratch, game_app, launch_app_with, tap};

    fn cover(app: &mut App) -> Option<Entity> {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<Cover>>()
            .single(world)
            .ok()
    }

    fn frame(app: &mut App, pipelines_ready: bool, uploaded: bool) {
        app.update();
        check_picture(app.world_mut(), pipelines_ready, |_| uploaded);
    }

    fn pending_plate(app: &mut App, atlas: Handle<Image>) -> Entity {
        let world = app.world_mut();
        let material = world
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial::default());
        world
            .spawn((PendingAtlas(atlas), MeshMaterial3d(material)))
            .id()
    }

    fn texture(app: &App, plate: Entity) -> Option<&Handle<Image>> {
        let world = app.world();
        let material = world
            .get::<MeshMaterial3d<StandardMaterial>>(plate)
            .unwrap();
        world
            .resource::<Assets<StandardMaterial>>()
            .get(&material.0)
            .unwrap()
            .base_color_texture
            .as_ref()
    }

    #[test]
    fn without_an_atlas_only_the_initial_pipelines_hold_the_cover() {
        let scratch = Scratch::new("cover-pipelines");
        let mut app = game_app(&scratch, &[]);
        frame(&mut app, true, false);
        let id = cover(&mut app).unwrap();
        let node = app.world().entity(id);
        assert_eq!(node.get::<BackgroundColor>(), Some(&BackgroundColor(SCRIM)));
        assert_eq!(node.get::<Pickable>(), Some(&Pickable::IGNORE));
        assert_eq!(node.get::<FocusPolicy>(), Some(&FocusPolicy::Pass));
        frame(&mut app, false, false);
        assert_eq!(cover(&mut app), Some(id));
        frame(&mut app, true, false);
        assert!(cover(&mut app).is_none());
        frame(&mut app, false, false);
        assert!(cover(&mut app).is_none());
    }

    #[test]
    fn cpu_load_keeps_the_plain_plate_until_the_gpu_has_the_atlas() {
        let scratch = Scratch::new("cover-upload");
        let mut app = game_app(&scratch, &[]);
        let atlas = app.world().resource::<AssetServer>().add(Image::default());
        let plate = pending_plate(&mut app, atlas.clone());
        frame(&mut app, true, false);
        frame(&mut app, true, false);
        assert!(matches!(
            app.world().resource::<AssetServer>().load_state(atlas.id()),
            LoadState::Loaded
        ));
        assert!(texture(&app, plate).is_none());
        assert!(cover(&mut app).is_some());
        assert!(app.world().get::<PendingAtlas>(plate).is_some());
        frame(&mut app, true, true);
        assert!(cover(&mut app).is_some());
        frame(&mut app, true, true);
        assert!(cover(&mut app).is_none());
        assert!(app.world().get::<PendingAtlas>(plate).is_none());
        assert_eq!(texture(&app, plate), Some(&atlas));
    }

    #[test]
    fn failed_atlas_releases_the_cover_with_the_plain_material() {
        let scratch = Scratch::new("cover-failed");
        let mut app = game_app(&scratch, &[]);
        let atlas = app
            .world()
            .resource::<AssetServer>()
            .add_async(async { Err::<Image, _>(std::io::Error::other("missing atlas")) });
        let plate = pending_plate(&mut app, atlas.clone());
        let deadline = std::time::Instant::now() + LIMIT;
        loop {
            frame(&mut app, true, false);
            if app.world().get::<PendingAtlas>(plate).is_none() {
                break;
            }
            assert!(std::time::Instant::now() < deadline);
            assert!(cover(&mut app).is_some());
        }
        assert!(matches!(
            app.world().resource::<AssetServer>().load_state(atlas.id()),
            LoadState::Failed(_)
        ));
        assert!(texture(&app, plate).is_none());
        frame(&mut app, true, false);
        assert!(cover(&mut app).is_none());
    }

    #[test]
    fn stuck_renderer_expires_at_the_real_time_limit() {
        let scratch = Scratch::new("cover-limit");
        let mut app = game_app(&scratch, &[]);
        frame(&mut app, false, false);
        app.world_mut().resource_mut::<Time<Virtual>>().pause();
        app.insert_resource(TimeUpdateStrategy::ManualDuration(
            LIMIT - Duration::from_millis(1),
        ));
        frame(&mut app, false, false);
        assert!(cover(&mut app).is_some());
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(1)));
        frame(&mut app, false, false);
        assert!(cover(&mut app).is_none());
    }

    #[test]
    fn leaving_mid_load_discards_the_cover_and_warm_reentry_takes_one_frame() {
        let scratch = Scratch::new("cover-f9");
        let mut app = launch_app_with(&scratch, &[], |app| {
            app.init_asset::<AudioSource>();
        });
        app.update();
        tap(&mut app, KeyCode::F9);
        check_picture(app.world_mut(), false, |_| false);
        let first = cover(&mut app).unwrap();
        tap(&mut app, KeyCode::F9);
        assert!(cover(&mut app).is_none());
        tap(&mut app, KeyCode::F9);
        check_picture(app.world_mut(), true, |_| true);
        assert_ne!(cover(&mut app).unwrap(), first);
        frame(&mut app, true, true);
        assert!(cover(&mut app).is_none());
    }
}
