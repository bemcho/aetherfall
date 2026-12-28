//! Hide the first frames of each view until the renderer has its picture.

use std::time::Duration;

use bevy::{
    asset::UntypedAssetId,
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
use crate::{
    AppState,
    camera::SKY,
    capture::Film,
    home::{self, HomeMode},
};

#[derive(Component)]
pub(crate) struct Cover {
    view: View,
    started: Duration,
    /// Where the view's limit counts from: `started`, or the last frame the new city was awaited.
    limit_from: Duration,
    assets_clear: bool,
    frames: u32,
    missing: Vec<&'static str>,
    pending_materials: Vec<(&'static str, UntypedAssetId)>,
    pub(super) uploaded: Option<AssetId<Image>>,
}

impl Cover {
    fn new(view: View, started: Duration) -> Self {
        Self {
            view,
            started,
            limit_from: started,
            assets_clear: false,
            frames: 0,
            missing: Vec::new(),
            pending_materials: Vec::new(),
            uploaded: None,
        }
    }

    /// The development check for the final picture starts after the city finishes loading.
    fn hold_for_the_city(&mut self, now: Duration) {
        if self.view == View::Home {
            self.limit_from = now;
        }
    }

    /// What the last look at the renderer still missed.
    pub(crate) fn missing(&self) -> &[&'static str] {
        &self.missing
    }

    pub(crate) fn checked_a_frame(&self) -> bool {
        self.frames > 0
    }

    fn has_expired(&self, now: Duration) -> bool {
        now - self.limit_from >= self.view.limit()
    }

    fn expiry_message(&self) -> String {
        let view = self.view.name();
        let limit = self.view.limit();
        let frames = self.frames;
        let unit = if frames == 1 { "frame" } else { "frames" };
        let mut message = format!("{view} loading cover expired after {limit:?}: {frames} {unit}");
        if frames > 0 {
            message.push_str(", waiting for ");
            if self.missing.is_empty() {
                message.push_str("one more frame");
            } else {
                message.push_str(&self.missing.join(", "));
            }
        }
        message
    }
}

/// A Home loading cover, and the set of systems that decide on entering Home whether to raise it.
/// The city goes back to warming before that decision.
#[derive(Component, SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct HomeCover;

impl HomeCover {
    /// Puts the Home loading cover up over a Home that is already running. Queue it as a command:
    /// the caller checks that no cover stands, as two covers would never lift.
    pub(crate) fn raise(world: &mut World) {
        let started = world.resource::<Time<Real>>().elapsed();
        world.spawn((cover_bundle(View::Home, started, AppState::Home), HomeCover));
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Home,
    Battle,
}

impl View {
    fn name(self) -> &'static str {
        match self {
            Self::Home => "Home",
            Self::Battle => "Battle",
        }
    }

    /// Above everything else of its view's screen.
    fn layer(self) -> i32 {
        match self {
            Self::Home => i32::MAX - 1,
            Self::Battle => 2,
        }
    }

    fn limit(self) -> Duration {
        match self {
            // The cover waits for the real waterfall. In 10 starts with empty shader caches it
            // stood 8.1 to 10.8 s after `New Rock City shown`, so this is about twice the worst.
            Self::Home => Duration::from_secs(20),
            Self::Battle => Duration::from_secs(3),
        }
    }

    fn shown(self, elapsed: Duration, mode: HomeMode) {
        // Live Home logs ready before its start-card event. Rock City's walks
        // take input directly from this marker, including the sky walk.
        if self == Self::Home && mode == HomeMode::RockCity {
            home::log_home_ready();
        }
        info!("{} shown after {} ms", self.name(), elapsed.as_millis());
    }
}

#[derive(Resource, Default)]
struct PictureReady(Vec<View>);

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
    app.init_resource::<PictureReady>()
        .add_systems(OnEnter(AppState::Match), show)
        .add_systems(OnEnter(AppState::Home), show.in_set(HomeCover))
        // A film starts on a whole scene or not at all, and has its own limit for loading.
        .add_systems(Last, expire.run_if(not(resource_exists::<Film>)));
}

fn show(
    mut commands: Commands,
    time: Res<Time<Real>>,
    state: Res<State<AppState>>,
    mode: Res<HomeMode>,
    game: Option<Res<home::driver::HomeGame>>,
    city: home::CityWait,
    mut ready: ResMut<PictureReady>,
) {
    let view = match state.get() {
        AppState::Home => View::Home,
        AppState::Match => View::Battle,
        _ => return,
    };
    // A new Month can start on an already warm Table after a closed Month, and a city that is
    // warmed again on return is no picture to show yet.
    let home_waits = home::first_dawn_pending(*mode, game.as_deref()) || city.awaited();
    if view == View::Home && home_waits {
        ready.0.retain(|&seen| seen != View::Home);
    }
    if ready.0.contains(&view) {
        view.shown(Duration::ZERO, *mode);
        return;
    }
    let mut node = commands.spawn(cover_bundle(view, time.elapsed(), *state.get()));
    if view == View::Home {
        node.insert(HomeCover);
    }
}

fn cover_bundle(view: View, started: Duration, state: AppState) -> impl Bundle {
    (
        Cover::new(view, started),
        DespawnOnExit(state),
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            ..default()
        },
        BackgroundColor(SKY),
        GlobalZIndex(view.layer()),
        Pickable::IGNORE,
        FocusPolicy::Pass,
    )
}

fn expire(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mode: Res<HomeMode>,
    flags: Res<crate::GameFlags>,
    city: home::CityWait,
    mut covers: Query<(Entity, &mut Cover)>,
) {
    let now = time.elapsed();
    let city_awaited = city.awaited();
    for (entity, mut cover) in &mut covers {
        if cover.view == View::Home && !flags.0.agent_playtest {
            continue;
        }
        if city_awaited {
            cover.hold_for_the_city(now);
        }
        if cover.has_expired(now) {
            warn!("{}", cover.expiry_message());
            for (kind, id) in &cover.pending_materials {
                warn!("Home cover pending {kind} {id:?}");
            }
            if cover.view == View::Home {
                cover.view.shown(now - cover.started, *mode);
            }
            commands.entity(entity).despawn();
        }
    }
}

// Extraction sees the completed render frame even with pipelined rendering.
// Remove the cover before UI extraction so this frame already shows the scene.
fn check_renderer(
    mut main: ResMut<MainWorld>,
    pipelines: Res<PipelineCache>,
    images: Res<RenderAssets<GpuImage>>,
    meshes: Res<RenderAssets<RenderMesh>>,
    materials: Res<ErasedRenderAssets<PreparedMaterial>>,
) {
    // gt_gpu::PipelineBacklog publishes the same count at no fixed point in the frame.
    // It may still read zero as pipelines queue, so read PipelineCache after the frame ends.
    let ignored = home::stranded_pipelines(&main);
    check_picture(
        &mut main,
        || pipelines.waiting_pipelines().nth(ignored).is_none(),
        |id| images.get(id).is_some(),
        |mesh| meshes.get(mesh).is_some(),
        |material| materials.get(material).is_some(),
    );
}

fn check_picture(
    world: &mut World,
    pipelines_ready: impl FnOnce() -> bool,
    uploaded: impl Fn(AssetId<Image>) -> bool,
    mesh_ready: impl Fn(AssetId<Mesh>) -> bool,
    material_ready: impl Fn(UntypedAssetId) -> bool,
) {
    let Ok((entity, cover)) = world.query::<(Entity, &Cover)>().single(world) else {
        return;
    };
    let pipelines_ready = pipelines_ready();
    let (view, started, assets_clear) = (cover.view, cover.started, cover.assets_clear);
    let mut pending_materials =
        std::mem::take(&mut world.get_mut::<Cover>(entity).unwrap().pending_materials);
    // Only these assets need a confirming frame. GPU work can finish on the release frame.
    let (mut missing, atlas) = pending_assets(world, view);
    let clear_now = missing.is_empty();
    let uploaded_atlas = atlas.filter(|&id| uploaded(id));
    match view {
        View::Home => {
            for (name, ready) in home::picture_prepared(
                world,
                uploaded,
                mesh_ready,
                material_ready,
                &mut pending_materials,
            ) {
                if !ready {
                    missing.push(name);
                }
            }
        }
        View::Battle => {
            if !plates_prepared(world, |mesh, material| {
                mesh_ready(mesh) && material_ready(material)
            }) {
                missing.push("deck plates");
            }
        }
    }
    if !pipelines_ready {
        missing.push("pipelines");
    }
    // On the extraction that replaces a plain material the renderer can
    // still report its previous version, especially for in-place changes.
    if missing.is_empty() && assets_clear {
        let elapsed = world.resource::<Time<Real>>().elapsed() - started;
        view.shown(elapsed, *world.resource::<HomeMode>());
        world.resource_mut::<PictureReady>().0.push(view);
        world.despawn(entity);
    } else {
        let mut cover = world.get_mut::<Cover>(entity).unwrap();
        cover.pending_materials = pending_materials;
        cover.frames += 1;
        cover.missing = missing;
        cover.assets_clear = clear_now;
        cover.uploaded = uploaded_atlas;
    }
}

fn pending_assets(world: &mut World, view: View) -> (Vec<&'static str>, Option<AssetId<Image>>) {
    match view {
        View::Home => (home::picture_pending(world), None),
        View::Battle => match world.query::<&PendingAtlas>().iter(world).next() {
            Some(atlas) => (vec!["deck texture"], Some(atlas.0.id())),
            None => (Vec::new(), None),
        },
    }
}

fn plates_prepared(
    world: &mut World,
    prepared: impl Fn(AssetId<Mesh>, UntypedAssetId) -> bool,
) -> bool {
    let mut plates = world.query_filtered::<
        (Option<&Mesh3d>, Option<&MeshMaterial3d<StandardMaterial>>),
        With<DeckPlate>,
    >();
    let mut plates = plates.iter(world).peekable();
    plates.peek().is_some()
        && plates.all(|plate| match plate {
            (Some(mesh), Some(material)) => prepared(mesh.0.id(), material.0.id().untyped()),
            _ => false,
        })
}

#[cfg(test)]
mod tests {
    use bevy::{input::ButtonState, time::TimeUpdateStrategy};

    use super::*;
    use crate::{
        capture::tests::png_film,
        home::{
            StartCardPlaceholder,
            driver::{HomeGame, HomeSpeed},
        },
        scene::DeckAtlas,
        splash::tests::{advance, renderer_with_picture},
        tests::{Scratch, game_app, key, launch_app_with, mock_renderer, mouse, tap},
        widgets::ui_fixtures::load_theme_fonts,
    };

    fn entities<T: Component>(world: &mut World) -> Vec<Entity> {
        world
            .query_filtered::<Entity, With<T>>()
            .iter(world)
            .collect()
    }

    fn finish_splash(app: &mut App) {
        advance(app, 0);
        assert_eq!(entities::<gt_splash::SplashReady>(app.world_mut()).len(), 1);
        advance(app, 3000);
        assert!(entities::<gt_splash::Splash>(app.world_mut()).is_empty());
        app.insert_resource(TimeUpdateStrategy::ManualDuration(crate::tests::FRAME));
    }

    fn extract_ready(world: &mut World) {
        check_picture(world, || true, |_| true, |_| true, |_| true);
    }

    /// The sea's maps would load, and fail, on a thread of their own while a cover waits for the sky.
    fn store_clouds_off(scratch: &Scratch) {
        std::fs::write(scratch.0.join("settings.txt"), "game.clouds = off\n")
            .expect("a settings file");
    }

    fn preview(scratch: &Scratch) -> App {
        store_clouds_off(scratch);
        let mut app = launch_app_with(scratch, &["--rock-city"], renderer_with_picture);
        app.update();
        load_theme_fonts(&mut app);
        // This app has no image loader. Let the painting reach its fallback.
        let server = app.world().resource::<AssetServer>().clone();
        let painting = server
            .get_handle::<Image>("art/home/cistern-clouds.png")
            .unwrap();
        home::wait_for_failure(&mut app, painting.id());
        extract_ready(app.world_mut());
        extract_ready(app.world_mut());
        assert!(entities::<Cover>(app.world_mut()).is_empty());
        finish_splash(&mut app);
        app
    }

    // Keep frame and missing-asset assertions independent of the painting's async fallback.
    fn new_month_without_sky(scratch: &Scratch, prepare: impl FnOnce(&mut App)) -> App {
        let save = scratch.0.join("home-save.ron");
        let mut app = launch_app_with(
            scratch,
            &["--new", "--no-sky", "--home-save", save.to_str().unwrap()],
            prepare,
        );
        app.update();
        app
    }

    #[test]
    fn new_month_waits_for_dawn_and_one_more_extraction_with_the_start_card() {
        let scratch = Scratch::new("cover-home-dawn");
        let mut app = new_month_without_sky(&scratch, renderer_with_picture);
        load_theme_fonts(&mut app);
        for _ in 0..4 {
            app.update();
            extract_ready(app.world_mut());
            assert_eq!(entities::<Cover>(app.world_mut()).len(), 1);
            assert!(entities::<StartCardPlaceholder>(app.world_mut()).is_empty());
        }

        app.update();
        let world = app.world_mut();
        assert_eq!(world.resource::<HomeGame>().sim.tick(), 1);
        let [card] = entities::<StartCardPlaceholder>(world)[..] else {
            panic!("expected the start card at dawn");
        };
        extract_ready(world);
        assert_eq!(entities::<Cover>(world).len(), 1);
        assert_eq!(
            world
                .query::<&Cover>()
                .single(world)
                .unwrap()
                .expiry_message(),
            "Home loading cover expired after 20s: 5 frames, waiting for one more frame"
        );

        app.update();
        extract_ready(app.world_mut());
        assert!(entities::<Cover>(app.world_mut()).is_empty());
        assert_eq!(entities::<StartCardPlaceholder>(app.world_mut()), [card]);
        assert_eq!(app.world().resource::<HomeGame>().sim.tick(), 1);

        finish_splash(&mut app);
        // The extra covered frame must not count towards the next tick.
        app.world_mut().resource_mut::<HomeGame>().outbox.push(
            af_home::command::HomeAction::Dismiss(af_home::command::Prompt::StartCard),
        );
        for _ in 0..4 {
            app.update();
        }
        assert_eq!(app.world().resource::<HomeGame>().sim.tick(), 1);
        app.update();
        assert_eq!(app.world().resource::<HomeGame>().sim.tick(), 2);
    }

    #[test]
    fn a_warm_view_releases_the_splash_without_spawning_a_cover() {
        let scratch = Scratch::new("cover-warm-splash");
        let mut app = launch_app_with(&scratch, &["--rock-city"], mock_renderer);
        app.world_mut()
            .resource_mut::<PictureReady>()
            .0
            .push(View::Home);
        app.update();
        assert!(entities::<Cover>(app.world_mut()).is_empty());
        assert_eq!(entities::<gt_splash::SplashReady>(app.world_mut()).len(), 1);
    }

    #[test]
    fn a_warm_table_still_covers_a_new_month() {
        let scratch = Scratch::new("cover-home-warm-dawn");
        let save = scratch.0.join("home-save.ron");
        let mut app = launch_app_with(
            &scratch,
            &["--home", "--new", "--home-save", save.to_str().unwrap()],
            mock_renderer,
        );
        app.world_mut()
            .resource_mut::<PictureReady>()
            .0
            .push(View::Home);
        app.update();
        assert_eq!(entities::<Cover>(app.world_mut()).len(), 1);
    }

    #[test]
    fn paused_save_at_tick_zero_shows_without_waiting_for_dawn() {
        let scratch = Scratch::new("cover-home-paused");
        let save = scratch.0.join("home-save.ron");
        let fresh = home::live_home_app(&scratch, |_| {});
        let sim = &fresh.world().resource::<HomeGame>().sim;
        af_home::save::write_save(&save, &sim.save()).unwrap();
        let mut app = launch_app_with(
            &scratch,
            &["--no-sky", "--home-save", save.to_str().unwrap()],
            mock_renderer,
        );
        app.update();
        load_theme_fonts(&mut app);
        extract_ready(app.world_mut());
        assert_eq!(entities::<Cover>(app.world_mut()).len(), 1);
        app.update();
        extract_ready(app.world_mut());
        assert!(entities::<Cover>(app.world_mut()).is_empty());
        assert!(entities::<StartCardPlaceholder>(app.world_mut()).is_empty());
        let game = app.world().resource::<HomeGame>();
        assert_eq!(game.speed, HomeSpeed::Paused);
        assert_eq!(game.sim.tick(), 0);
        assert_eq!(game.sim.state_hash(), sim.state_hash());
    }

    fn reveal_at_tick_zero(scratch: &Scratch, flags: &[&str]) -> App {
        let mut flags = flags.to_vec();
        flags.push("--no-sky");
        let mut app = launch_app_with(scratch, &flags, renderer_with_picture);
        app.update();
        load_theme_fonts(&mut app);
        // Hold the picture long enough for a running clock to reach dawn.
        for _ in 0..af_home::rate::FIXED_STEPS_PER_HOME_TICK {
            app.update();
        }
        extract_ready(app.world_mut());
        assert_eq!(entities::<Cover>(app.world_mut()).len(), 1);
        app.update();
        extract_ready(app.world_mut());
        assert!(entities::<Cover>(app.world_mut()).is_empty());
        assert_eq!(app.world().resource::<HomeGame>().sim.tick(), 0);
        finish_splash(&mut app);
        assert_eq!(app.world().resource::<HomeGame>().sim.tick(), 0);
        app
    }

    fn scripted_month(scratch: &Scratch, script: &str) -> App {
        let save = scratch.0.join("home-save.ron");
        reveal_at_tick_zero(
            scratch,
            &[
                "--home",
                "--new",
                "--home-save",
                save.to_str().unwrap(),
                "--home-script",
                script,
            ],
        )
    }

    #[test]
    fn scripted_month_runs_on_after_the_splash() {
        let scratch = Scratch::new("splash-script");
        let mut app = scripted_month(&scratch, "1 Dismiss(StartCard)");
        home::reach_tick(&mut app, 2);
    }

    #[test]
    fn scripted_month_carries_out_the_tick_zero_order_after_reveal() {
        let scratch = Scratch::new("cover-home-script");
        let mut app = scripted_month(
            &scratch,
            r#"0 Assign(bench:0,job:Research(discovery:"PLA-2c"))"#,
        );
        assert!(app.world().resource::<HomeGame>().outbox.is_empty());
        home::reach_tick(&mut app, 1);
        let game = app.world().resource::<HomeGame>();
        assert_eq!(game.log.commands.len(), 1);
        assert_eq!(game.log.commands[0].tick, 0);
        assert!(game.sim.ledger().benches[0].project.is_some());
    }

    #[test]
    fn replay_waits_for_reveal_before_its_first_step() {
        let scratch = Scratch::new("cover-home-replay");
        let log = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../af_home/tests/fixtures/long_count_day10.log"
        );
        let mut app = reveal_at_tick_zero(&scratch, &["--home-replay", log]);
        home::reach_tick(&mut app, 1);
    }

    fn continued_month(scratch: &Scratch) -> App {
        let save = scratch.0.join("home-save.ron");
        let fresh = home::live_home_app(scratch, |_| {});
        let sim = &fresh.world().resource::<HomeGame>().sim;
        af_home::save::write_save(&save, &sim.save()).unwrap();
        let mut app = reveal_at_tick_zero(
            scratch,
            &[
                "--home",
                "--continue",
                "--home-save",
                save.to_str().unwrap(),
            ],
        );
        assert_eq!(app.world().resource::<HomeGame>().speed, HomeSpeed::Paused);
        app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::One;
        app
    }

    #[test]
    fn continued_save_runs_on_after_the_splash() {
        let scratch = Scratch::new("splash-continued");
        let mut app = continued_month(&scratch);
        home::reach_tick(&mut app, 1);
    }

    #[test]
    fn resumed_tick_zero_save_returns_to_a_warm_table_without_a_cover() {
        let scratch = Scratch::new("cover-home-resumed");
        let mut app = continued_month(&scratch);
        enter(&mut app);
        app.update();
        key(&mut app, KeyCode::F9, ButtonState::Pressed);
        app.update();
        assert_eq!(
            *app.world().resource::<State<AppState>>().get(),
            AppState::Home
        );
        assert!(entities::<Cover>(app.world_mut()).is_empty());
        let game = app.world().resource::<HomeGame>();
        assert_eq!(game.speed, HomeSpeed::One);
        assert_eq!(game.sim.tick(), 0);
    }

    #[test]
    fn home_waits_for_mesh_material_texture_and_pipeline_then_shows_in_that_extraction() {
        let scratch = Scratch::new("cover-home");
        let mut app = new_month_without_sky(&scratch, mock_renderer);
        load_theme_fonts(&mut app);
        home::reach_tick(&mut app, 1);
        let world = app.world_mut();
        let [cover] = entities::<Cover>(world)[..] else {
            panic!("expected the Home cover");
        };
        assert_eq!(
            world.get::<BackgroundColor>(cover),
            Some(&BackgroundColor(SKY))
        );
        let (mesh, handle) = world
            .query::<(&Mesh3d, &MeshMaterial3d<StandardMaterial>)>()
            .iter(world)
            .next()
            .unwrap();
        let (mesh, material) = (mesh.0.id(), handle.0.id());
        extract_ready(world);
        check_picture(world, || true, |_| true, |id| id != mesh, |_| true);
        assert_eq!(world.get::<Cover>(cover).unwrap().missing, ["meshes"]);
        check_picture(
            world,
            || true,
            |_| true,
            |_| true,
            |id| id != material.untyped(),
        );
        assert_eq!(world.get::<Cover>(cover).unwrap().missing, ["materials"]);
        assert_eq!(
            world.get::<Cover>(cover).unwrap().pending_materials,
            [("StandardMaterial", material.untyped())]
        );
        let texture = world.resource_mut::<Assets<Image>>().add(Image::default());
        world
            .resource_mut::<Assets<StandardMaterial>>()
            .get_mut(material)
            .unwrap()
            .normal_map_texture = Some(texture.clone());
        check_picture(world, || true, |id| id != texture.id(), |_| true, |_| true);
        assert_eq!(world.get::<Cover>(cover).unwrap().missing, ["textures"]);
        assert!(
            world
                .get::<Cover>(cover)
                .unwrap()
                .pending_materials
                .is_empty()
        );
        check_picture(world, || false, |_| true, |_| true, |_| true);
        assert_eq!(world.get::<Cover>(cover).unwrap().missing, ["pipelines"]);
        extract_ready(world);
        assert!(entities::<Cover>(world).is_empty());
    }

    #[test]
    fn late_font_holds_home_through_layout_until_the_next_projection() {
        let scratch = Scratch::new("cover-home-font");
        let mut app = new_month_without_sky(&scratch, mock_renderer);
        load_theme_fonts(&mut app);
        home::reach_tick(&mut app, 1);
        let world = app.world_mut();
        let font = world
            .resource::<AssetServer>()
            .get_handle::<Font>("fonts/Inter-Regular.ttf")
            .unwrap();
        let body = world
            .resource_mut::<Assets<Font>>()
            .remove(font.id())
            .unwrap();
        extract_ready(world);
        extract_ready(world);
        let cover = world.query::<&Cover>().single(world).unwrap();
        assert_eq!(cover.missing, ["fonts"]);
        assert_eq!(entities::<Cover>(world).len(), 1);
        world
            .resource_mut::<Assets<Font>>()
            .insert(font.id(), body)
            .unwrap();
        app.update();
        extract_ready(app.world_mut());
        assert_eq!(entities::<Cover>(app.world_mut()).len(), 1);
        app.update();
        extract_ready(app.world_mut());
        assert!(entities::<Cover>(app.world_mut()).is_empty());
    }

    #[test]
    fn live_home_reveals_the_table_while_the_hidden_sky_painting_is_unloaded() {
        let scratch = Scratch::new("cover-home-hidden-sky");
        let save = scratch.0.join("home-save.ron");
        let mut app = launch_app_with(
            &scratch,
            &["--no-sky", "--home-save", save.to_str().unwrap()],
            mock_renderer,
        );
        app.update();
        load_theme_fonts(&mut app);
        home::reach_tick(&mut app, 1);
        let world = app.world_mut();
        home::hold_sky_painting(world);
        extract_ready(world);
        assert_eq!(entities::<Cover>(world).len(), 1);
        extract_ready(world);
        assert!(entities::<Cover>(world).is_empty());
    }

    #[test]
    fn live_home_waits_for_the_visible_sky_by_default() {
        let scratch = Scratch::new("cover-home-sky");
        let mut app = home::live_home_app(&scratch, mock_renderer);
        load_theme_fonts(&mut app);
        home::reach_tick(&mut app, 1);
        let world = app.world_mut();
        home::hold_sky_painting(world);
        extract_ready(world);
        extract_ready(world);
        assert_eq!(
            world.query::<&Cover>().single(world).unwrap().missing,
            ["sky"]
        );
    }

    #[test]
    fn rock_city_waits_for_the_painting_from_the_first_extraction() {
        let scratch = Scratch::new("cover-rock-sky");
        store_clouds_off(&scratch);
        let mut app = launch_app_with(&scratch, &["--rock-city"], mock_renderer);
        app.update();
        load_theme_fonts(&mut app);
        let world = app.world_mut();
        let painting = home::hold_sky_painting(world);
        extract_ready(world);
        extract_ready(world);
        let cover = world.query::<&Cover>().single(world).unwrap();
        assert_eq!(cover.missing, ["sky"]);
        assert_eq!(entities::<Cover>(world).len(), 1);

        world
            .resource_mut::<Assets<Image>>()
            .insert(painting, Image::default())
            .unwrap();
        app.update();
        extract_ready(app.world_mut());
        assert_eq!(entities::<Cover>(app.world_mut()).len(), 1);
        extract_ready(app.world_mut());
        assert!(entities::<Cover>(app.world_mut()).is_empty());
    }

    #[test]
    fn failed_painting_uses_the_procedural_sky_and_warm_home_skips_the_cover() {
        let scratch = Scratch::new("cover-home-fallback");
        let mut app = preview(&scratch);
        enter(&mut app);
        app.update();
        key(&mut app, KeyCode::F9, ButtonState::Pressed);
        app.update();
        assert_eq!(
            *app.world().resource::<State<AppState>>().get(),
            AppState::Home
        );
        assert!(entities::<Cover>(app.world_mut()).is_empty());
    }

    fn expire_and_read_log<T: Component>(
        app: &mut App,
        scratch: &Scratch,
        limit: Duration,
    ) -> String {
        use bevy::{
            ecs::schedule::SingleThreadedExecutor,
            log::tracing_subscriber::{self, util::SubscriberInitExt},
        };
        use std::fs;

        app.world_mut()
            .resource_mut::<crate::GameFlags>()
            .0
            .agent_playtest = true;
        app.edit_schedule(Last, |schedule| {
            schedule.set_executor(SingleThreadedExecutor::new());
        });
        let log = scratch.0.join("cover.log");
        let _second_subscriber = tracing_subscriber::registry().set_default();
        let _capture = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(fs::File::create(&log).unwrap())
            .set_default();
        let last = Duration::from_millis(1);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(limit - last));
        app.update();
        let [cover] = entities::<Cover>(app.world_mut())[..] else {
            panic!("expected one cover just before expiry");
        };
        assert!(app.world().get::<T>(cover).is_some());
        app.insert_resource(TimeUpdateStrategy::ManualDuration(last));
        app.update();
        assert!(entities::<Cover>(app.world_mut()).is_empty());
        fs::read_to_string(log).unwrap()
    }

    fn assert_warning(lines: &str, expected: &str) {
        assert!(
            lines
                .lines()
                .any(|line| line.contains("WARN") && line.ends_with(expected)),
            "{lines}"
        );
    }

    #[test]
    fn home_expires_at_the_real_time_limit_without_marking_it_warm() {
        let scratch = Scratch::new("cover-home-limit");
        let mut app = new_month_without_sky(&scratch, mock_renderer);
        load_theme_fonts(&mut app);
        extract_ready(app.world_mut());
        extract_ready(app.world_mut());
        app.world_mut().resource_mut::<Time<Virtual>>().pause();
        let lines = expire_and_read_log::<HomeCover>(&mut app, &scratch, Duration::from_secs(20));
        assert!(app.world().resource::<PictureReady>().0.is_empty());
        assert_warning(
            &lines,
            "Home loading cover expired after 20s: 2 frames, waiting for first dawn",
        );
        assert!(lines.contains("Home shown after 20000 ms"));
    }

    #[test]
    fn a_film_waits_under_the_home_cover_past_its_limit() {
        let scratch = Scratch::new("cover-film");
        let mut app = home::live_home_app(&scratch, mock_renderer);
        app.insert_resource(png_film(&scratch));
        let past_the_limit = View::Home.limit() + Duration::from_secs(1);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(past_the_limit));
        // Counted by `Cover`: the splash's root carries the `HomeCover` marker too.
        let before = entities::<Cover>(app.world_mut());
        assert_eq!(before.len(), 1);
        app.update();
        app.update();
        assert_eq!(entities::<Cover>(app.world_mut()), before);
    }

    #[test]
    fn unchecked_cover_expires_without_guessing_what_was_missing() {
        let scratch = Scratch::new("cover-unchecked");
        let mut app = home::live_home_app(&scratch, mock_renderer);
        let lines = expire_and_read_log::<HomeCover>(&mut app, &scratch, Duration::from_secs(20));
        assert_warning(&lines, "Home loading cover expired after 20s: 0 frames");
    }

    #[test]
    fn battle_expiry_reports_the_last_check() {
        let scratch = Scratch::new("cover-battle-limit");
        let mut app = preview(&scratch);
        let atlas = resident_atlas(&mut app);
        enter(&mut app);
        let world = app.world_mut();
        extract_ready(world);
        assert!(!entities::<PendingAtlas>(world).is_empty());
        check_picture(world, || false, |id| id != atlas.id(), |_| false, |_| true);
        let lines = expire_and_read_log::<Cover>(&mut app, &scratch, Duration::from_secs(3));
        assert_warning(
            &lines,
            "Battle loading cover expired after 3s: 2 frames, waiting for deck texture, deck plates, pipelines",
        );
    }

    #[test]
    fn agent_quit_still_works_while_home_is_covered() {
        let scratch = Scratch::new("cover-home-quit");
        let mut app = launch_app_with(
            &scratch,
            &["--rock-city", "--agent-playtest"],
            mock_renderer,
        );
        app.update();
        key(&mut app, KeyCode::F12, ButtonState::Pressed);
        app.update();
        assert_eq!(entities::<Cover>(app.world_mut()).len(), 1);
        assert_eq!(app.should_exit(), Some(AppExit::Success));
    }

    #[test]
    fn releases_under_home_cover_clear_controls_held_before_entry() {
        let scratch = Scratch::new("cover-home-releases");
        let mut app = home::live_home_app(&scratch, mock_renderer);
        let world = app.world_mut();
        world
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ShiftLeft);
        world
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        // Mix in covered presses so both filters have to rewrite the stream.
        key(&mut app, KeyCode::F9, ButtonState::Pressed);
        mouse(&mut app, MouseButton::Right, ButtonState::Pressed);
        key(&mut app, KeyCode::ShiftLeft, ButtonState::Released);
        mouse(&mut app, MouseButton::Left, ButtonState::Released);
        app.update();
        assert_eq!(entities::<Cover>(app.world_mut()).len(), 1);
        let keys = app.world().resource::<ButtonInput<KeyCode>>();
        let buttons = app.world().resource::<ButtonInput<MouseButton>>();
        assert!(!keys.pressed(KeyCode::F9));
        assert!(!buttons.pressed(MouseButton::Right));
        assert!(!keys.pressed(KeyCode::ShiftLeft));
        assert!(!buttons.pressed(MouseButton::Left));
        assert!(keys.just_released(KeyCode::ShiftLeft));
        assert!(buttons.just_released(MouseButton::Left));

        use bevy::window::WindowEvent;
        let events = app.world().resource::<Messages<WindowEvent>>();
        let mut cursor = events.get_cursor();
        assert!(cursor.read(events).any(|event| matches!(event,
            WindowEvent::MouseButtonInput(button) if button.button == MouseButton::Left
                && button.state == ButtonState::Released
        )));
    }

    #[test]
    fn covered_home_stops_a_running_month_and_discards_presses_even_across_release() {
        use bevy::input::keyboard::{Key, KeyboardInput};

        let scratch = Scratch::new("cover-home-input");
        let mut app = new_month_without_sky(&scratch, renderer_with_picture);
        load_theme_fonts(&mut app);
        let mut sim = af_home::testkit::home();
        af_home::testkit::start_day1(&mut sim);
        let tick = sim.tick();
        let mut game = app.world_mut().resource_mut::<HomeGame>();
        game.sim = sim;
        game.speed = HomeSpeed::One;
        key(&mut app, KeyCode::F9, ButtonState::Pressed);
        mouse(&mut app, MouseButton::Left, ButtonState::Pressed);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            200,
        )));
        for _ in 0..5 {
            app.update();
        }
        assert_eq!(app.world().resource::<HomeGame>().sim.tick(), tick);
        assert!(
            !app.world()
                .resource::<ButtonInput<MouseButton>>()
                .pressed(MouseButton::Left)
        );
        extract_ready(app.world_mut());
        extract_ready(app.world_mut());
        assert!(entities::<Cover>(app.world_mut()).is_empty());
        finish_splash(&mut app);
        app.world_mut().write_message(KeyboardInput {
            key_code: KeyCode::F9,
            logical_key: Key::Dead(None),
            state: ButtonState::Pressed,
            text: None,
            repeat: true,
            window: Entity::PLACEHOLDER,
        });
        mouse(&mut app, MouseButton::Left, ButtonState::Released);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            250,
        )));
        app.update();
        assert_eq!(app.world().resource::<HomeGame>().sim.tick(), tick + 1);
        assert_eq!(
            *app.world().resource::<State<AppState>>().get(),
            AppState::Home
        );
        assert!(
            !app.world()
                .resource::<ButtonInput<MouseButton>>()
                .just_released(MouseButton::Left)
        );
        key(&mut app, KeyCode::F9, ButtonState::Released);
        app.update();
        enter(&mut app);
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
        extract_ready(world);
        assert_eq!(entities::<Cover>(world), [cover]);
        check_picture(world, || true, |_| true, |id| id != mesh, |_| true);
        assert_eq!(entities::<Cover>(world), [cover]);
        check_picture(
            world,
            || true,
            |_| true,
            |_| true,
            |id| id != material.untyped(),
        );
        assert_eq!(entities::<Cover>(world), [cover]);
        check_picture(world, || false, |_| true, |_| true, |_| true);
        assert_eq!(entities::<Cover>(world), [cover]);
        for plate in plates {
            world.entity_mut(plate).remove::<DeckPlate>();
        }
        extract_ready(world);
        assert_eq!(entities::<Cover>(world), [cover]);
        let failed = world
            .resource::<AssetServer>()
            .add_async(async { Err::<Image, _>(std::io::Error::other("missing atlas")) });
        world
            .entity_mut(last)
            .insert((DeckPlate, PendingAtlas(failed)));
        extract_ready(world);
        assert_eq!(entities::<Cover>(world), [cover]);
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while app.world().get::<PendingAtlas>(last).is_some() {
            app.update();
            assert!(std::time::Instant::now() < deadline);
        }
        let world = app.world_mut();
        extract_ready(world);
        assert_eq!(entities::<Cover>(world), [cover]);
        extract_ready(world);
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
            check_picture(app.world_mut(), || true, |_| uploaded, |_| true, |_| true)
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

    #[test]
    fn only_a_home_cover_holds_its_limit_off_for_the_new_city() {
        let started = Duration::from_secs(5);
        let mut home = Cover::new(View::Home, started);
        let at_limit = started + View::Home.limit();
        assert!(
            home.has_expired(at_limit),
            "an ordinary Home cover expires at its limit"
        );
        assert!(
            !home.has_expired(at_limit - Duration::from_millis(1)),
            "and not before it"
        );
        let last_awaited = at_limit + Duration::from_secs(50);
        home.hold_for_the_city(last_awaited);
        assert!(
            !home.has_expired(last_awaited),
            "without this the cover would lift at 20 s over a city that is still warming up"
        );
        assert!(
            home.has_expired(last_awaited + View::Home.limit()),
            "the limit counts again from the last frame the city was awaited"
        );
        let mut battle = Cover::new(View::Battle, started);
        battle.hold_for_the_city(at_limit);
        assert!(
            battle.has_expired(started + View::Battle.limit()),
            "the battle cover never waits for the city"
        );
    }

    /// `--rock-city` under its Home cover, with a new city that is waited for.
    fn rock_city_waiting_for_the_new_city(scratch: &Scratch) -> App {
        store_clouds_off(scratch);
        let mut app = launch_app_with(scratch, &["--rock-city"], renderer_with_picture);
        app.update();
        load_theme_fonts(&mut app);
        let server = app.world().resource::<AssetServer>().clone();
        let painting = server
            .get_handle::<Image>("art/home/cistern-clouds.png")
            .unwrap();
        home::wait_for_failure(&mut app, painting.id());
        app.insert_resource(home::NewCity::awaiting());
        app
    }

    fn pass(app: &mut App, time: Duration) {
        app.insert_resource(TimeUpdateStrategy::ManualDuration(time));
        app.update();
    }

    fn cover_age(app: &mut App) -> Duration {
        let now = app.world().resource::<Time<Real>>().elapsed();
        let world = app.world_mut();
        now - world.query::<&Cover>().single(world).unwrap().started
    }

    #[test]
    fn a_city_that_shows_after_the_limit_leaves_the_cover_to_lift_the_normal_way() {
        let scratch = Scratch::new("cover-city-late");
        let mut app = rock_city_waiting_for_the_new_city(&scratch);
        pass(&mut app, Duration::from_secs(30));
        pass(&mut app, Duration::from_secs(30));
        assert!(cover_age(&mut app) >= Duration::from_secs(30));
        // The splash's root also carries the `HomeCover` marker (it is no `Cover`, and it stands
        // until Home is ready), so the covers are counted by `Cover`, of which Home spawns one.
        assert_eq!(
            entities::<Cover>(app.world_mut()).len(),
            1,
            "the cover is held while the city is awaited"
        );
        extract_ready(app.world_mut());
        extract_ready(app.world_mut());
        assert_eq!(
            entities::<Cover>(app.world_mut()).len(),
            1,
            "the new city is not ready"
        );

        app.insert_resource(home::NewCity::showing());
        pass(&mut app, crate::tests::FRAME);
        assert_eq!(
            entities::<Cover>(app.world_mut()).len(),
            1,
            "without this the 20 s limit, counted from the start, ends the cover in this very frame"
        );
        extract_ready(app.world_mut());
        extract_ready(app.world_mut());
        assert!(entities::<Cover>(app.world_mut()).is_empty());
        assert!(
            app.world()
                .resource::<PictureReady>()
                .0
                .contains(&View::Home),
            "the cover lifted by its picture being ready"
        );
    }

    #[test]
    fn a_playtest_can_expire_the_cover_after_the_city_stopped_being_awaited() {
        let scratch = Scratch::new("cover-city-stopped");
        let mut app = rock_city_waiting_for_the_new_city(&scratch);
        app.world_mut()
            .resource_mut::<crate::GameFlags>()
            .0
            .agent_playtest = true;
        pass(&mut app, Duration::from_secs(30));
        pass(&mut app, Duration::from_secs(30));
        app.insert_resource(home::NewCity::showing());
        pass(&mut app, Duration::from_secs(19));
        assert_eq!(entities::<Cover>(app.world_mut()).len(), 1);
        pass(&mut app, Duration::from_secs(1));
        assert!(
            entities::<Cover>(app.world_mut()).is_empty(),
            "readiness never came, so the cover expires"
        );
        assert!(app.world().resource::<PictureReady>().0.is_empty());
    }

    #[test]
    fn a_home_return_under_the_city_rewarm_waits_for_the_cover() {
        let scratch = Scratch::new("cover-return-rewarm");
        let mut app = preview(&scratch);
        assert!(
            app.world()
                .resource::<PictureReady>()
                .0
                .contains(&View::Home),
            "the preview has shown Home once, as at any F9 return"
        );
        tap(&mut app, KeyCode::F9);
        assert_eq!(
            *app.world().resource::<State<AppState>>().get(),
            AppState::Match
        );
        app.insert_resource(home::NewCity::awaiting());

        tap(&mut app, KeyCode::F9);

        assert_eq!(
            *app.world().resource::<State<AppState>>().get(),
            AppState::Home
        );
        assert_eq!(
            entities::<HomeCover>(app.world_mut())
                .into_iter()
                .filter(|&cover| app.world().get::<Cover>(cover).is_some())
                .count(),
            1,
            "Home is not ready while its city is re-warmed, so a cover stands"
        );
        assert!(
            !app.world()
                .resource::<PictureReady>()
                .0
                .contains(&View::Home),
            "Home's picture is no longer ready"
        );

        extract_ready(app.world_mut());
        extract_ready(app.world_mut());
        assert_eq!(
            entities::<Cover>(app.world_mut()).len(),
            1,
            "the cover waits for the city, not only for frames"
        );

        app.insert_resource(home::NewCity::showing());
        extract_ready(app.world_mut());
        extract_ready(app.world_mut());
        assert!(entities::<Cover>(app.world_mut()).is_empty());
        assert!(
            app.world()
                .resource::<PictureReady>()
                .0
                .contains(&View::Home),
            "the cover lifted by its picture being ready"
        );
    }

    /// Live Home under its cover, with everything there but the real waterfall its weather asks for.
    fn home_awaiting_the_waterfall(scratch: &Scratch) -> App {
        let mut app = new_month_without_sky(scratch, mock_renderer);
        load_theme_fonts(&mut app);
        home::reach_tick(&mut app, 1);
        HomeCover::ask_for_the_waterfall(app.world_mut());
        extract_ready(app.world_mut());
        extract_ready(app.world_mut());
        app
    }

    #[test]
    fn home_waits_for_the_real_waterfall_and_for_nothing_else() {
        let scratch = Scratch::new("cover-waterfall");
        let mut app = home_awaiting_the_waterfall(&scratch);
        let world = app.world_mut();
        let cover = world.query::<&Cover>().single(world).unwrap();
        assert_eq!(cover.missing, ["waterfall"]);
    }

    #[test]
    fn home_shows_once_the_waterfall_stands_or_can_no_longer_come() {
        type End = fn(&mut World);
        let ends: [(&str, End); 3] = [
            ("cover-fall-stands", HomeCover::let_the_waterfall_stand),
            ("cover-fall-given-up", HomeCover::give_the_waterfall_up),
            ("cover-fall-row-off", HomeCover::switch_the_waterfall_off),
        ];
        for (name, end) in ends {
            let scratch = Scratch::new(name);
            let mut app = home_awaiting_the_waterfall(&scratch);
            let world = app.world_mut();
            assert_eq!(entities::<Cover>(world).len(), 1, "{name}");
            end(world);
            extract_ready(world);
            extract_ready(world);
            assert!(entities::<Cover>(world).is_empty(), "{name}");
            let ready = &world.resource::<PictureReady>().0;
            assert!(ready.contains(&View::Home), "{name}");
        }
    }

    #[test]
    fn home_expires_at_twenty_seconds_naming_the_waterfall() {
        let scratch = Scratch::new("cover-fall-limit");
        let mut app = home_awaiting_the_waterfall(&scratch);
        // The frames up to the first tick aged the cover: count its limit from now.
        let now = app.world().resource::<Time<Real>>().elapsed();
        let world = app.world_mut();
        world
            .query::<&mut Cover>()
            .single_mut(world)
            .unwrap()
            .limit_from = now;
        world.resource_mut::<Time<Virtual>>().pause();
        let lines = expire_and_read_log::<HomeCover>(&mut app, &scratch, Duration::from_secs(20));
        assert_warning(
            &lines,
            "Home loading cover expired after 20s: 2 frames, waiting for waterfall",
        );
    }

    #[test]
    fn a_standing_waterfall_does_not_hold_the_cover_of_a_return() {
        let scratch = Scratch::new("cover-fall-return");
        let mut app = preview(&scratch);
        HomeCover::ask_for_the_waterfall(app.world_mut());
        HomeCover::let_the_waterfall_stand(app.world_mut());
        tap(&mut app, KeyCode::F9);
        app.insert_resource(home::NewCity::awaiting());
        tap(&mut app, KeyCode::F9);
        assert_eq!(entities::<Cover>(app.world_mut()).len(), 1);

        app.insert_resource(home::NewCity::showing());
        HomeCover::ask_for_the_waterfall(app.world_mut());
        extract_ready(app.world_mut());
        extract_ready(app.world_mut());
        assert!(entities::<Cover>(app.world_mut()).is_empty());
    }

    #[test]
    fn a_battle_cover_never_waits_for_the_waterfall() {
        let scratch = Scratch::new("cover-fall-battle");
        let mut app = preview(&scratch);
        resident_atlas(&mut app);
        tap(&mut app, KeyCode::F9);
        HomeCover::ask_for_the_waterfall(app.world_mut());
        for _ in 0..4 {
            app.update();
            extract_ready(app.world_mut());
        }
        assert!(
            app.world()
                .resource::<PictureReady>()
                .0
                .contains(&View::Battle),
            "the cover lifted by its picture being ready"
        );
    }

    #[test]
    fn a_raised_cover_is_a_home_cover_that_starts_now() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                100,
            )));
        app.update();
        app.update();
        let now = app.world().resource::<Time<Real>>().elapsed();
        app.world_mut().commands().queue(HomeCover::raise);
        app.world_mut().flush();
        let world = app.world_mut();
        let started: Vec<Duration> = world
            .query_filtered::<&Cover, With<HomeCover>>()
            .iter(world)
            .map(|cover| cover.started)
            .collect();
        assert_eq!(started, [now]);
    }
}
