//! Storm backdrop, distant cutouts and the cloud sea for Home.
//!
//! Home opens with the sky visible. F6 toggles a sky framed by the
//! active Home perspective camera and lit by the Table's daylight sample. Its root
//! and descendants despawn on Home exit. Reduce Motion and `--no-sky-flashes`
//! suppress distant lightning.
//!
//! Soft cloud contact against the lower cliff needs the camera's depth prepass. While Home is
//! displaying the sky on a backend with depth texture support, the sky supplies a
//! `DepthPrepass` if the active camera needs one. It releases its prepass on camera
//! changes, when toggled off and on Home exit.
//!
//! The Home weather (`weather.rs`, Settings row "Clouds") shows and hides with the sky. The
//! workshop steam (`steam.rs`, Settings row "Workshop steam") is drawn by the same pass but follows
//! the city, not the sky.
//!
//! The distant cutouts, painted islands with their falls, are hidden for now at every setting
//! (`weather/outlying.rs`).
//!
//! At Clouds Ultra a computed sky (`weather/clear_sky.rs`) comes before the painted backdrop while
//! the cloud sea is drawn, and the two painted cloud planes hide. At every other setting nothing of
//! it is there.
//!
//! The cards do not tonemap their own colour. On a camera with `Hdr` (the look or the weather's
//! clouds) Bevy tonemaps them with the whole picture. Without it, in today's light under SMAA and
//! under TAA alike, they reach the screen as their shader gives them.

#[path = "archipelago.rs"]
mod archipelago;
#[path = "steam.rs"]
mod steam;
#[path = "weather.rs"]
mod weather;

use std::time::Duration;

use bevy::{
    asset::{AssetApp, AssetEventSystems, AssetTrackingSystems},
    camera::CameraUpdateSystems,
    core_pipeline::{core_3d::DEPTH_PREPASS_TEXTURE_SUPPORTED, prepass::DepthPrepass},
    ecs::system::SystemParam,
    input::keyboard::KeyboardInput,
    light::NotShadowCaster,
    mesh::MeshVertexBufferLayoutRef,
    pbr::{
        Material, MaterialPipeline, MaterialPipelineKey, MaterialPlugin, MeshPipelineKey,
        PbrPlugin, ScreenSpaceAmbientOcclusion,
    },
    prelude::*,
    render::render_resource::{
        AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
    },
    shader::ShaderRef,
    transform::TransformSystems,
};
use gt_camera::OrbitCameraSystems;
use gt_settings::{Actions, ReduceMotion, SettingsOpen, SettingsSystems, settings_closed};

use self::weather::{ClearSkyUniform, PassRequest};
pub(super) use self::weather::{HomeCameraRiding, WeatherClock};
pub(in crate::home) use self::weather::{LandMaterial, waterfall_pending};
use crate::{
    Action, AetherfallPlugin, AppState,
    home::{TableLight, driver::HomeLook, light::daylight_fraction, table_light_consumers},
    pause::{MatchPhase, pause_closed},
    ui_feedback::{FrameModal, settings_closed_at_frame_start},
};

/// What puts the sky's depth prepass on the Home camera. A `PostUpdate` system that needs to see
/// it in the same frame runs after this set.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct SkyPrepasses;

const SHADER_PATH: &str = "shaders/table_clouds.wgsl";
const CLOUD_ART: &str = "art/home/cistern-clouds.png";
const CLIFF_DEPTH_M: f32 = 220.0;
const CLIFF_FADE_M: f32 = 100.0;
const BACKDROP_DEPTH: f32 = 0.9;
const BACKDROP_MARGIN: f32 = 1.025;
const FALL_WIDTH_M: f32 = 19.0;
const FALL_CARD_HEIGHT_M: f32 = 280.0;
const FALL_CARD_TOP_V: f32 = 0.18;

#[derive(Clone, Copy)]
struct Island {
    offset: Vec3,
    size: Vec2,
    near: bool,
    waterfall_x: Option<f32>,
}

impl Island {
    fn follow(self) -> f32 {
        if self.near { 0.18 } else { 0.44 }
    }
}

// Two irregular banks north of the Table, below the named districts. The east approach
// between the Watch Stair and Fallow has no island cards or falls.
const ISLANDS: [Island; 4] = [
    Island {
        offset: Vec3::new(-720.0, -315.0, -1_080.0),
        size: Vec2::new(510.0, 330.0),
        near: true,
        waterfall_x: Some(0.33),
    },
    Island {
        offset: Vec3::new(760.0, -295.0, -1_120.0),
        size: Vec2::new(440.0, 290.0),
        near: true,
        waterfall_x: Some(0.67),
    },
    Island {
        offset: Vec3::new(-1_170.0, -520.0, -1_980.0),
        size: Vec2::new(630.0, 330.0),
        near: false,
        waterfall_x: None,
    },
    Island {
        offset: Vec3::new(1_170.0, -565.0, -2_090.0),
        size: Vec2::new(560.0, 390.0),
        near: false,
        waterfall_x: None,
    },
];

#[derive(Clone, Copy)]
struct CloudLayer {
    below_deck_m: f32,
    size_m: f32,
    follow: f32,
    speed: f32,
    opacity: f32,
}

const CLOUDS: [CloudLayer; 2] = [
    CloudLayer {
        below_deck_m: 650.0,
        size_m: 10_000.0,
        follow: 0.62,
        speed: 5.0,
        opacity: 0.76,
    },
    CloudLayer {
        below_deck_m: CLIFF_DEPTH_M - CLIFF_FADE_M,
        size_m: 8_000.0,
        follow: 0.14,
        speed: 8.0,
        opacity: 0.55,
    },
];

#[derive(Component)]
struct StormBackdrop {
    painting: Option<Handle<Image>>,
    flash_elapsed: Duration,
}

#[derive(Component)]
struct SkyRoot;

/// One of the two painted planes of cloud below the deck.
#[derive(Component)]
struct CloudPlane;

/// A card of [`ISLANDS`] with its fall.
#[derive(Component)]
struct PaintedIsland;

#[derive(Resource)]
struct SkyDeckAltitude(f32);

#[derive(SystemParam)]
struct SkyAssets<'w> {
    meshes: ResMut<'w, Assets<Mesh>>,
    materials: ResMut<'w, Assets<SkyMaterial>>,
    server: Res<'w, AssetServer>,
    images: Option<Res<'w, Assets<Image>>>,
}

/// Tracks the sky's own prepass so cameras can keep a pre-existing prepass. The graphics owner
/// plans a prepass on Home's camera before the sky looks, and takes this mark off such a camera.
#[derive(Component)]
pub(super) struct SkyDepthPrepass;

#[derive(Component)]
struct Parallax {
    anchor: Vec3,
    follow: f32,
    face_camera: bool,
}

impl Parallax {
    fn pose(&self, camera: Vec3, scale: Vec3) -> Transform {
        let translation = self.anchor + Vec3::new(camera.x, 0.0, camera.z) * self.follow;
        let mut pose = Transform::from_translation(translation).with_scale(scale);
        if self.face_camera {
            let toward = camera - translation;
            // Keep the distant silhouettes readable even at a near-vertical tilt.
            let elevation = toward.y.atan2(toward.xz().length());
            pose.rotation = Quat::from_rotation_y(toward.x.atan2(toward.z))
                * Quat::from_rotation_x(-0.7 * elevation);
        }
        pose
    }
}

#[derive(Component)]
struct Drift {
    rate: f32,
    elapsed: Duration,
}

impl Drift {
    fn new(rate: f32) -> Self {
        Self {
            rate,
            elapsed: Duration::ZERO,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
pub(in crate::home) enum LayerKind {
    Storm,
    Island,
    Waterfall,
    Cloud,
    /// The computed sky behind the cloud sea, by a shader of its own (`weather/clear_sky.rs`).
    Clear,
}

/// What one layer's pipeline depends on.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(in crate::home) struct SkyKey {
    kind: LayerKind,
    /// The shader that takes the place of `table_clouds.wgsl`; only for [`LayerKind::Clear`].
    shader: Option<Handle<Shader>>,
    in_weather: bool,
}

#[derive(Clone, Copy, ShaderType, Debug)]
struct SkyUniform {
    kind: u32,
    seed: f32,
    phase: f32,
    opacity: f32,
    size_m: f32,
    cliff_base_m: f32,
    cliff_fade_m: f32,
    haze: f32,
    // Origin and scale of the strip in the island's UV space.
    waterfall_uv: Vec4,
    // Palette blend from night (0) to the authored daylight (1).
    daylight: f32,
    flash_opacity: f32,
}

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
#[bind_group_data(SkyKey)]
pub(in crate::home) struct SkyMaterial {
    #[uniform(0)]
    layer: SkyUniform,
    #[texture(1)]
    #[sampler(2)]
    pub(in crate::home) clouds: Option<Handle<Image>>,
    /// Read by [`LayerKind::Clear`], and by the islands `in_weather`.
    #[uniform(3)]
    clear_sky: ClearSkyUniform,
    clear_sky_shader: Option<Handle<Shader>>,
    /// Whether an island or its fall stands in the light and air of Clouds Ultra
    /// (`weather/outlying.rs`).
    in_weather: bool,
    kind: LayerKind,
}

impl SkyMaterial {
    fn new(kind: LayerKind) -> Self {
        Self {
            layer: SkyUniform {
                kind: kind as u32,
                seed: 0.0,
                phase: 0.0,
                opacity: 1.0,
                size_m: 1.0,
                cliff_base_m: 0.0,
                cliff_fade_m: CLIFF_FADE_M,
                haze: 0.0,
                waterfall_uv: Vec4::ZERO,
                daylight: 1.0,
                flash_opacity: 0.0,
            },
            clouds: None,
            clear_sky: ClearSkyUniform::default(),
            clear_sky_shader: None,
            in_weather: false,
            kind,
        }
    }
}

impl From<&SkyMaterial> for SkyKey {
    fn from(material: &SkyMaterial) -> Self {
        Self {
            kind: material.kind,
            shader: material.clear_sky_shader.clone(),
            in_weather: material.in_weather,
        }
    }
}

impl Material for SkyMaterial {
    fn fragment_shader() -> ShaderRef {
        SHADER_PATH.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        match self.kind {
            LayerKind::Storm | LayerKind::Island | LayerKind::Clear => AlphaMode::Opaque,
            LayerKind::Waterfall | LayerKind::Cloud => AlphaMode::Blend,
        }
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    fn enable_oit() -> bool {
        false
    }

    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        let SkyKey {
            kind,
            shader,
            in_weather,
        } = key.bind_group_data;
        if let Some(fragment) = &mut descriptor.fragment {
            if let Some(shader) = shader {
                fragment.shader = shader;
                fragment.entry_point = Some("clear_sky".into());
                return Ok(());
            }
            let entry = if in_weather {
                "fragment_in_weather"
            } else if DEPTH_PREPASS_TEXTURE_SUPPORTED
                && kind == LayerKind::Cloud
                && key.mesh_key.contains(MeshPipelineKey::DEPTH_PREPASS)
            {
                if key.mesh_key.msaa_samples() > 1 {
                    "fragment_depth_msaa"
                } else {
                    "fragment_depth"
                }
            } else {
                "fragment"
            };
            fragment.entry_point = Some(entry.into());
        }
        Ok(())
    }
}

impl AetherfallPlugin {
    pub(crate) fn add_home_sky(app: &mut App, flags: &crate::args::Flags) {
        if app.is_plugin_added::<PbrPlugin>() {
            app.add_plugins(MaterialPlugin::<SkyMaterial>::default());
        } else {
            app.init_asset::<SkyMaterial>();
        }

        if DEPTH_PREPASS_TEXTURE_SUPPORTED {
            app.add_systems(
                PostUpdate,
                sync_depth_prepass
                    .in_set(SkyPrepasses)
                    .run_if(in_state(AppState::Home)),
            )
            .add_systems(OnExit(AppState::Home), release_depth_prepass);
        }

        if !flags.no_sky {
            app.add_systems(OnEnter(AppState::Home), open_sky);
        }
        let flashes_enabled = !flags.no_sky_flashes;
        let deck = &app.world().resource::<HomeLook>().table.deck;
        app.insert_resource(SkyDeckAltitude(deck.top_alt_m as f32))
            .add_systems(Update, archipelago::spawn.run_if(in_state(AppState::Home)))
            .add_systems(
                PreUpdate,
                toggle_sky
                    .after(SettingsSystems::Actions)
                    .after(crate::home::on_foot::WalkTakesItsKeys)
                    .after(AssetTrackingSystems)
                    .run_if(fresh_sky_press)
                    .run_if(in_state(AppState::Home))
                    .run_if(pause_closed)
                    .run_if(settings_closed()),
            )
            .add_systems(
                Update,
                drift_layers
                    .run_if(in_state(AppState::Home))
                    .run_if(pause_closed)
                    .run_if(settings_closed()),
            )
            .add_systems(
                PostUpdate,
                frame_sky
                    .after(OrbitCameraSystems)
                    .after(CameraUpdateSystems)
                    .before(TransformSystems::Propagate)
                    .run_if(in_state(AppState::Home)),
            )
            .add_systems(
                PostUpdate,
                (
                    sync_sky_daylight.in_set(table_light_consumers()),
                    sync_storm_flash.run_if(move || flashes_enabled),
                    bind_cloud_art,
                )
                    .before(AssetEventSystems)
                    .run_if(in_state(AppState::Home)),
            );
        // The weather shows with the sky and reads its deck altitude.
        weather::add(app);
    }
}

fn fresh_sky_press(mut keys: MessageReader<KeyboardInput>) -> bool {
    let pressed = keys
        .read()
        .any(|key| key.key_code == KeyCode::F6 && key.state.is_pressed() && !key.repeat);
    // Drain every frame, including while a modal owns input or the battle is active.
    keys.clear();
    pressed
}

#[cfg(test)]
pub(crate) fn hold_sky_painting(world: &mut World) -> AssetId<Image> {
    use bevy::ecs::system::RunSystemOnce;

    // A --no-sky test needs a hidden root to hold an unloaded painting.
    if world.query::<&SkyRoot>().iter(world).next().is_none() {
        world.run_system_once(open_sky).unwrap();
    }
    let image = world.resource::<Assets<Image>>().reserve_handle();
    let id = image.id();
    world
        .query::<&mut StormBackdrop>()
        .single_mut(world)
        .unwrap()
        .painting = Some(image);
    id
}

/// Whether the sky of the first picture is still to come: the painting, or at Clouds Ultra the clear
/// sky with its sea of clouds, before which the painted sunset would flash up.
pub(in crate::home) fn painting_pending(world: &mut World) -> bool {
    if !world
        .query_filtered::<&Visibility, With<SkyRoot>>()
        .iter(world)
        .any(|visibility| *visibility != Visibility::Hidden)
    {
        return false;
    }
    weather::clear_sky_pending(world)
        || world
            .query::<(&StormBackdrop, &MeshMaterial3d<SkyMaterial>)>()
            .iter(world)
            .any(|(backdrop, handle)| {
                backdrop.painting.as_ref().is_some_and(|image| {
                    !world
                        .resource::<AssetServer>()
                        .load_state(image.id())
                        .is_failed()
                        && world
                            .resource::<Assets<SkyMaterial>>()
                            .get(&handle.0)
                            .is_none_or(|material| material.clouds.as_ref() != Some(image))
                })
            })
}

fn open_sky(
    mut commands: Commands,
    deck: Res<SkyDeckAltitude>,
    assets: SkyAssets,
    mut painting: Local<Option<Handle<Image>>>,
) {
    // Home returns with the sky on. Keep the painting resident through battle
    // so bind_cloud_art can supply it in the first PostUpdate of the new visit.
    if assets.images.is_some() && painting.is_none() {
        *painting = Some(assets.server.load(CLOUD_ART));
    }
    spawn_sky(&mut commands, assets, deck.0, painting.clone());
}

fn toggle_sky(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    actions: Res<Actions<Action>>,
    deck: Res<SkyDeckAltitude>,
    roots: Query<Entity, With<SkyRoot>>,
    assets: SkyAssets,
) {
    if keys.just_pressed(KeyCode::F9) || actions.just_pressed(Action::Pause) {
        return;
    }
    if let Some(root) = roots.iter().next() {
        // The descendants own the mesh and material handles. Asset tracking releases
        // them before a later F6 can allocate a new sky.
        commands.entity(root).despawn();
        info!("Home sky disabled");
    } else {
        let painting = assets
            .images
            .as_ref()
            .map(|_| assets.server.load(CLOUD_ART));
        spawn_sky(&mut commands, assets, deck.0, painting);
        info!("Home sky enabled");
    }
}

fn spawn_sky(
    commands: &mut Commands,
    assets: SkyAssets,
    deck_m: f32,
    painting: Option<Handle<Image>>,
) {
    let mut meshes = assets.meshes;
    let mut materials = assets.materials;
    let root = commands
        .spawn((
            Name::new("Table sky"),
            SkyRoot,
            crate::home::HomeScene,
            Transform::IDENTITY,
            Visibility::Hidden,
        ))
        .id();
    let card = meshes.add(Rectangle::new(1.0, 1.0));
    let plane = meshes.add(Plane3d::default().mesh().size(1.0, 1.0));

    commands.spawn((
        Name::new("Storm backdrop"),
        StormBackdrop {
            painting,
            flash_elapsed: Duration::ZERO,
        },
        ChildOf(root),
        Mesh3d(card.clone()),
        MeshMaterial3d(materials.add(SkyMaterial::new(LayerKind::Storm))),
        NotShadowCaster,
        Pickable::IGNORE,
    ));

    for (index, island) in ISLANDS.iter().enumerate() {
        let seed = index as f32 + 1.0;
        let parallax = Parallax {
            anchor: island.offset + Vec3::Y * deck_m,
            follow: island.follow(),
            face_camera: true,
        };
        let mut rock = SkyMaterial::new(LayerKind::Island);
        rock.layer.seed = seed;
        rock.layer.haze = if island.near { 0.24 } else { 0.49 };
        let island_root = commands
            .spawn((
                Name::new("Distant island"),
                PaintedIsland,
                parallax.pose(Vec3::ZERO, Vec3::ONE),
                parallax,
                Visibility::Inherited,
                ChildOf(root),
            ))
            .id();
        commands.spawn((
            Mesh3d(card.clone()),
            MeshMaterial3d(materials.add(rock)),
            NotShadowCaster,
            Transform::from_scale(island.size.extend(1.0)),
            ChildOf(island_root),
            Pickable::IGNORE,
        ));
        if let Some(x) = island.waterfall_x {
            let mut water = SkyMaterial::new(LayerKind::Waterfall);
            water.layer.seed = seed;
            water.layer.opacity = 0.48;
            // Cover the ridge and let the shader start the fall at the cutout lip.
            // Both rectangles have UV (0, 0) at their top left.
            let uv_scale = Vec2::new(FALL_WIDTH_M, FALL_CARD_HEIGHT_M) / island.size;
            water.layer.waterfall_uv = Vec4::new(
                x - 0.5 * uv_scale.x,
                FALL_CARD_TOP_V,
                uv_scale.x,
                uv_scale.y,
            );
            commands.spawn((
                Name::new("Distant waterfall"),
                Mesh3d(card.clone()),
                MeshMaterial3d(materials.add(water)),
                NotShadowCaster,
                Transform::from_xyz(
                    (x - 0.5) * island.size.x,
                    (0.5 - FALL_CARD_TOP_V) * island.size.y - FALL_CARD_HEIGHT_M * 0.5,
                    1.0,
                )
                .with_scale(Vec3::new(FALL_WIDTH_M, FALL_CARD_HEIGHT_M, 1.0)),
                Drift::new(0.52),
                ChildOf(island_root),
                Pickable::IGNORE,
            ));
        }
    }

    for (index, cloud) in CLOUDS.iter().enumerate() {
        let mut material = SkyMaterial::new(LayerKind::Cloud);
        material.layer.seed = index as f32;
        material.layer.opacity = cloud.opacity;
        material.layer.size_m = cloud.size_m;
        material.layer.cliff_base_m = deck_m - CLIFF_DEPTH_M;
        let parallax = Parallax {
            anchor: Vec3::new(0.0, deck_m - cloud.below_deck_m, 0.0),
            follow: cloud.follow,
            face_camera: false,
        };
        commands.spawn((
            Name::new("Table cloud plane"),
            Mesh3d(plane.clone()),
            MeshMaterial3d(materials.add(material)),
            NotShadowCaster,
            parallax.pose(Vec3::ZERO, Vec3::new(cloud.size_m, 1.0, cloud.size_m)),
            parallax,
            CloudPlane,
            Drift::new(cloud.speed),
            Visibility::Inherited,
            ChildOf(root),
            Pickable::IGNORE,
        ));
    }
}

// Never bind an unresolved image. Bevy can prepare the procedural sky with
// its 1x1 fallback even when the PNG is missing, invalid or still loading.
fn bind_cloud_art(
    backdrops: Query<(&StormBackdrop, &MeshMaterial3d<SkyMaterial>)>,
    images: Option<Res<Assets<Image>>>,
    mut materials: ResMut<Assets<SkyMaterial>>,
) {
    for (backdrop, handle) in &backdrops {
        let ready = backdrop.painting.as_ref().filter(|image| {
            images
                .as_ref()
                .is_some_and(|images| images.contains(image.id()))
        });
        if let Some(mut material) = materials.get_mut(&handle.0)
            && material.clouds.as_ref() != ready
        {
            material.clouds = ready.cloned();
        }
    }
}

fn drift_layers(
    time: Res<Time<Virtual>>,
    reduced: Option<Res<ReduceMotion>>,
    mut layers: Query<(&mut Drift, &MeshMaterial3d<SkyMaterial>)>,
    mut materials: ResMut<Assets<SkyMaterial>>,
) {
    let delta = time.delta();
    if delta.is_zero() || reduced.is_some_and(|reduced| reduced.on()) {
        return;
    }
    for (mut drift, handle) in &mut layers {
        if let Some(mut material) = materials.get_mut(&handle.0) {
            drift.elapsed += delta;
            // The shader samples nonperiodic noise, so keep the phase unwrapped.
            material.layer.phase = (drift.elapsed.as_secs_f64() * f64::from(drift.rate)) as f32;
        }
    }
}

fn sync_storm_flash(
    time: Res<Time<Virtual>>,
    phase: Option<Res<State<MatchPhase>>>,
    settings: Option<Res<SettingsOpen>>,
    frame: Option<Res<FrameModal>>,
    reduced: Option<Res<ReduceMotion>>,
    mut backdrops: Query<(&mut StormBackdrop, &MeshMaterial3d<SkyMaterial>)>,
    mut materials: ResMut<Assets<SkyMaterial>>,
) {
    let paused = !pause_closed(phase)
        || settings.is_some()
        || frame.is_some_and(|frame| !settings_closed_at_frame_start(frame));
    let reduced = reduced.is_some_and(|motion| motion.on());

    // Sample even during a modal so Reduce Motion can clear a held flash.
    for (mut backdrop, handle) in &mut backdrops {
        let opacity = if reduced {
            0.0
        } else {
            if !paused && !backdrop.is_added() {
                backdrop.flash_elapsed = backdrop.flash_elapsed.saturating_add(time.delta());
            }
            AetherfallPlugin::flash_opacity(backdrop.flash_elapsed)
        };
        if let Some(mut material) = materials.get_mut(&handle.0)
            && material.layer.flash_opacity != opacity
        {
            material.layer.flash_opacity = opacity;
        }
    }
}

fn sync_sky_daylight(
    light: Option<Res<TableLight>>,
    layers: Query<&MeshMaterial3d<SkyMaterial>>,
    mut materials: ResMut<Assets<SkyMaterial>>,
) {
    let Some(light) = light else { return };
    let daylight = daylight_fraction(light.daylight_pm);
    // Newly spawned layers also need the current sample when F4 is idle.
    for handle in &layers {
        if let Some(mut material) = materials.get_mut(&handle.0)
            && material.layer.daylight != daylight
        {
            material.layer.daylight = daylight;
        }
    }
}

type PrepassCameras<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Camera,
        &'static Projection,
        Has<DepthPrepass>,
    ),
    With<Camera3d>,
>;

/// Cameras whose depth prepass the sky added. SSAO reads that prepass too, so the sky leaves it
/// while the camera carries SSAO, and takes it away on a later frame once SSAO is gone.
type SkyOwnedPrepasses<'w, 's> =
    Query<'w, 's, Entity, (With<SkyDepthPrepass>, Without<ScreenSpaceAmbientOcclusion>)>;

/// The sky's cards read the depth prepass, and so does the weather pass, which the workshop
/// steam asks for with or without the sky.
fn sync_depth_prepass(
    mut commands: Commands,
    request: PassRequest,
    cameras: PrepassCameras,
    owned: SkyOwnedPrepasses,
) {
    let needed = request.sky_shows() || request.needs_the_pass();
    let mut active = cameras.iter().filter(|(_, camera, _, _)| camera.is_active);
    let target = match (needed, active.next(), active.next()) {
        (true, Some((entity, _, Projection::Perspective(_), has_prepass)), None) => {
            if !has_prepass {
                commands
                    .entity(entity)
                    .insert((DepthPrepass, SkyDepthPrepass));
            }
            Some(entity)
        }
        _ => None,
    };
    for entity in owned.iter().filter(|entity| Some(*entity) != target) {
        commands
            .entity(entity)
            .try_remove::<(DepthPrepass, SkyDepthPrepass)>();
    }
}

fn release_depth_prepass(mut commands: Commands, cameras: Query<Entity, With<SkyDepthPrepass>>) {
    for entity in &cameras {
        commands
            .entity(entity)
            .try_remove::<(DepthPrepass, SkyDepthPrepass)>();
    }
}

fn backdrop_pose(camera: &Transform, lens: &PerspectiveProjection) -> Transform {
    let depth = lens.far * BACKDROP_DEPTH;
    let height = 2.0 * depth * (lens.fov * 0.5).tan() * BACKDROP_MARGIN;
    Transform {
        translation: camera.translation + camera.forward() * depth,
        rotation: camera.rotation,
        scale: Vec3::new(height * lens.aspect_ratio, height, 1.0),
    }
}

type Backdrops<'w, 's> = Query<
    'w,
    's,
    &'static mut Transform,
    (With<StormBackdrop>, Without<Parallax>, Without<Camera3d>),
>;

fn frame_sky(
    cameras: Query<(&Camera, &Projection, &Transform), With<Camera3d>>,
    mut roots: Query<&mut Visibility, With<SkyRoot>>,
    mut backdrops: Backdrops,
    mut layers: Query<(&Parallax, &mut Transform), Without<Camera3d>>,
) {
    if roots.is_empty() {
        return;
    }
    let mut active = cameras.iter().filter(|(camera, _, _)| camera.is_active);
    let (Some((_, Projection::Perspective(lens), camera)), None) = (active.next(), active.next())
    else {
        for mut visibility in &mut roots {
            visibility.set_if_neq(Visibility::Hidden);
        }
        return;
    };
    for mut visibility in &mut roots {
        visibility.set_if_neq(Visibility::Inherited);
    }
    for mut transform in &mut backdrops {
        transform.set_if_neq(backdrop_pose(camera, lens));
    }
    for (parallax, mut transform) in &mut layers {
        let pose = parallax.pose(camera.translation, transform.scale);
        transform.set_if_neq(pose);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use bevy::{
        asset::{AssetEvent, AssetId},
        camera::RenderTarget,
        ecs::system::RunSystemOnce,
        input::{ButtonState, InputPlugin, keyboard::Key},
        mesh::VertexAttributeValues,
        render::{camera::camera_system, texture::ManualTextureViews},
        state::app::StatesPlugin,
        time::TimeUpdateStrategy,
        window::{WindowCreated, WindowResized, WindowScaleFactorChanged},
    };
    use gt_camera::OrbitCamera;

    use crate::{
        camera::{FAR_M, STRATEGY_NEAR_M},
        home::{
            driver::build_look,
            layout::{Place, builtin_table, table_orbit},
            light::NIGHT_PM,
        },
        tests::{FRAME, Scratch, key, launch_app_with, tap},
        ui_theme::fixtures::light_settings,
    };

    /// A test folder whose Settings file keeps today's sky: the painted one, with no clouds.
    fn todays_sky(name: &str) -> Scratch {
        sky_of_clouds(name, "off")
    }

    /// A test folder whose Settings file has this choice of Clouds.
    fn sky_of_clouds(name: &str, choice: &str) -> Scratch {
        let scratch = Scratch::new(name);
        let settings = scratch.0.join("settings.txt");
        std::fs::write(settings, format!("game.clouds = {choice}\n")).expect("a settings file");
        scratch
    }

    /// Bevy would list a card for the sun's shadow maps though its material draws none there.
    #[test]
    fn no_card_of_the_sky_is_a_shadow_caster() {
        let scratch = sky_of_clouds("sky-cards-cast-nothing", "ultra");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        app.update();
        app.update();
        let world = app.world_mut();
        let mut cards =
            world.query_filtered::<Has<NotShadowCaster>, With<MeshMaterial3d<SkyMaterial>>>();
        let cast_nothing: Vec<bool> = cards.iter(world).collect();
        // The nine painted cards and the clear one.
        assert_eq!(cast_nothing, [true; 10]);
    }

    fn assert_sky(app: &mut App, enabled: bool) {
        let world = app.world_mut();
        let roots = world.query::<&SkyRoot>().iter(world).count();
        let layers = world
            .query::<&MeshMaterial3d<SkyMaterial>>()
            .iter(world)
            .count();
        let sky_prepasses = world.query::<&SkyDepthPrepass>().iter(world).count();
        assert_eq!(roots, usize::from(enabled));
        assert_eq!(layers, if enabled { 9 } else { 0 });
        assert_eq!(world.resource::<Assets<SkyMaterial>>().len(), layers);
        if !enabled {
            assert_eq!(sky_prepasses, 0);
            return;
        }
        let cameras: Vec<Entity> = world
            .query_filtered::<(&Camera, &Projection, Entity), With<Camera3d>>()
            .iter(world)
            .filter(|(camera, projection, _)| {
                camera.is_active && matches!(**projection, Projection::Perspective(_))
            })
            .map(|(_, _, entity)| entity)
            .collect();
        let [camera] = cameras.as_slice() else {
            panic!(
                "expected one active perspective camera, found {}",
                cameras.len()
            );
        };
        let camera = world.entity(*camera);
        let has_depth = camera.contains::<DepthPrepass>();
        let has_sky_depth = camera.contains::<SkyDepthPrepass>();
        let has_ssao = camera.contains::<ScreenSpaceAmbientOcclusion>();
        // The Rock City look's SSAO brings its own depth prepass; a bare camera relies on the sky.
        assert_eq!(
            has_depth,
            has_ssao || DEPTH_PREPASS_TEXTURE_SUPPORTED,
            "the active camera needs a depth prepass while the sky shows"
        );
        assert_eq!(
            has_sky_depth,
            DEPTH_PREPASS_TEXTURE_SUPPORTED && !has_ssao,
            "the sky owns a prepass only when the camera has none of its own"
        );
        assert_eq!(sky_prepasses, usize::from(has_sky_depth));
    }

    fn assert_sky_daylight_on_press(app: &mut App, code: KeyCode, expected: f32) {
        key(app, code, ButtonState::Pressed);
        app.update();
        assert_sky(app, true);
        let materials = app.world().resource::<Assets<SkyMaterial>>();
        for (_, material) in materials.iter() {
            assert_eq!(
                material.layer.daylight.to_bits(),
                expected.to_bits(),
                "{code:?} set {:?} daylight to {} (expected {expected})",
                material.kind,
                material.layer.daylight
            );
        }
        key(app, code, ButtonState::Released);
        app.update();
    }

    #[test]
    fn f4_updates_enabled_sky_on_the_press_frame() {
        let scratch = todays_sky("sky-cycle-light");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        app.update();

        assert_sky(&mut app, true);
        for daylight in [0.5, 0.0, 1.0] {
            assert_sky_daylight_on_press(&mut app, KeyCode::F4, daylight);
        }
    }

    #[test]
    fn f6_uses_the_current_f4_sample_and_restores_daylight() {
        let scratch = todays_sky("sky-enable-after-light");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        app.update();
        tap(&mut app, KeyCode::F6);

        for daylight in [0.5, 0.0, 1.0] {
            tap(&mut app, KeyCode::F4);
            assert_sky(&mut app, false);
            assert_sky_daylight_on_press(&mut app, KeyCode::F6, daylight);
            tap(&mut app, KeyCode::F6);
        }
    }

    #[test]
    fn f6_toggles_sky_at_the_table_altitude_and_releases_assets() {
        let scratch = todays_sky("sky-toggle");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |app| {
            app.init_asset::<Mesh>();
        });
        app.update();
        assert_sky(&mut app, true);
        tap(&mut app, KeyCode::F6);
        assert_sky(&mut app, false);

        for _ in 0..3 {
            tap(&mut app, KeyCode::F6);
            assert_sky(&mut app, true);
            let world = app.world_mut();
            let mut cloud_heights: Vec<_> = world
                .query::<(&Name, &Transform, &MeshMaterial3d<SkyMaterial>)>()
                .iter(world)
                .filter(|(name, _, _)| name.as_str() == "Table cloud plane")
                .map(|(_, transform, _)| transform.translation.y)
                .collect();
            cloud_heights.sort_by(f32::total_cmp);
            let deck_m = builtin_table().deck.top_alt_m as f32;
            assert_eq!(cloud_heights, [deck_m - 650.0, deck_m - 120.0]);
            let meshes: Vec<_> = world
                .query_filtered::<&Mesh3d, With<MeshMaterial3d<SkyMaterial>>>()
                .iter(world)
                .map(|mesh| mesh.0.id())
                .collect();

            tap(&mut app, KeyCode::F6);
            assert_sky(&mut app, false);
            let world = app.world_mut();
            let assets = world.resource::<Assets<Mesh>>();
            assert!(meshes.into_iter().all(|id| assets.get(id).is_none()));
            assert_eq!(world.query::<&SkyDepthPrepass>().iter(world).count(), 0);
            assert_eq!(
                world.query::<&DepthPrepass>().iter(world).count(),
                1,
                "the city look keeps its own depth prepass"
            );
        }
    }

    #[test]
    fn first_frame_back_projects_place_labels_and_uses_the_resident_painting() {
        use crate::home::scene::PlaceLabel;
        use bevy::camera::RenderTargetInfo;

        let scratch = todays_sky("sky-first-return");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |app| {
            app.init_asset::<bevy::audio::AudioSource>();
            app.add_systems(
                Update,
                |mut cameras: Query<(&mut Camera, &Projection), Added<Camera3d>>| {
                    for (mut camera, projection) in &mut cameras {
                        camera.computed.target_info = Some(RenderTargetInfo {
                            physical_size: UVec2::new(1920, 1080),
                            scale_factor: 1.0,
                        });
                        camera.computed.clip_from_view = projection.get_clip_from_view();
                    }
                },
            );
        });
        app.update();
        let world = app.world_mut();
        let painting = world
            .query::<&StormBackdrop>()
            .single(world)
            .unwrap()
            .painting
            .as_ref()
            .unwrap()
            .id();
        world
            .resource_mut::<Assets<Image>>()
            .insert(painting, Image::default())
            .unwrap();
        // Supply the first visit's layout in this windowless app.
        for mut node in world
            .query_filtered::<&mut ComputedNode, With<PlaceLabel>>()
            .iter_mut(world)
        {
            node.unrounded_size = Vec2::new(76.0, 24.0);
            node.inverse_scale_factor = 1.0;
        }
        app.update();
        tap(&mut app, KeyCode::F9);
        for _ in 0..3 {
            app.update();
        }
        key(&mut app, KeyCode::F9, ButtonState::Pressed);
        app.update();
        let world = app.world_mut();
        let sky = world
            .query_filtered::<&MeshMaterial3d<SkyMaterial>, With<StormBackdrop>>()
            .single(world)
            .unwrap();
        let material = world.resource::<Assets<SkyMaterial>>().get(&sky.0).unwrap();
        assert_eq!(material.clouds.as_ref().map(Handle::id), Some(painting));
        assert_eq!(material.layer.daylight.to_bits(), 1.0_f32.to_bits());
        let camera = world
            .query_filtered::<&Camera, With<Camera3d>>()
            .single(world)
            .unwrap();
        assert!(
            matches!(camera.clear_color, ClearColorConfig::Custom(color) if color == crate::camera::SKY)
        );
        let placed = world
            .query_filtered::<(&Node, &Visibility), With<PlaceLabel>>()
            .iter(world)
            .filter(|(node, visibility)| {
                **visibility == Visibility::Inherited
                    && matches!((node.left, node.top), (Val::Px(_), Val::Px(_)))
            })
            .count();
        assert!(
            placed > 1,
            "expected projected labels on the F9 press frame"
        );
    }

    #[test]
    fn f9_clears_sky_and_each_home_visit_starts_on() {
        let scratch = todays_sky("sky-round-trips");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        app.update();
        for _ in 0..3 {
            assert_sky(&mut app, true);
            tap(&mut app, KeyCode::F9);
            assert_eq!(
                app.world().resource::<State<AppState>>().get(),
                &AppState::Match
            );
            assert_sky(&mut app, false);
            tap(&mut app, KeyCode::F6);
            assert_sky(&mut app, false);

            key(&mut app, KeyCode::F6, ButtonState::Pressed);
            tap(&mut app, KeyCode::F9);
            key(&mut app, KeyCode::F6, ButtonState::Released);
            app.update();
            assert_eq!(
                app.world().resource::<State<AppState>>().get(),
                &AppState::Home
            );
            assert_sky(&mut app, true);
        }
    }

    #[test]
    fn explicit_battle_launch_does_not_register_the_sky() {
        let scratch = Scratch::new("sky-battle-launch");
        let mut app = launch_app_with(&scratch, &["--skip-menu"], |_| {});
        app.update();
        tap(&mut app, KeyCode::F6);
        let world = app.world_mut();
        assert_eq!(world.resource::<State<AppState>>().get(), &AppState::Match);
        assert!(!world.contains_resource::<Assets<SkyMaterial>>());
        assert!(world.query::<&SkyRoot>().iter(world).next().is_none());
    }

    #[test]
    fn modal_input_and_key_repeat_do_not_toggle_sky() {
        let scratch = todays_sky("sky-modal-input");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        app.update();
        key(&mut app, KeyCode::F6, ButtonState::Pressed);
        tap(&mut app, KeyCode::Escape);
        key(&mut app, KeyCode::F6, ButtonState::Released);
        app.update();
        assert_sky(&mut app, true);
        tap(&mut app, KeyCode::F6);
        assert_sky(&mut app, true);

        light_settings(&mut app);
        tap(&mut app, KeyCode::Enter);
        assert!(app.world().contains_resource::<SettingsOpen>());
        tap(&mut app, KeyCode::F6);
        assert_sky(&mut app, true);
        tap(&mut app, KeyCode::Escape);
        assert!(!app.world().contains_resource::<SettingsOpen>());
        tap(&mut app, KeyCode::Escape);

        tap(&mut app, KeyCode::F6);
        assert_sky(&mut app, false);
        app.world_mut().write_message(KeyboardInput {
            key_code: KeyCode::F6,
            logical_key: Key::Dead(None),
            state: ButtonState::Pressed,
            text: None,
            repeat: true,
            window: Entity::PLACEHOLDER,
        });
        app.update();
        assert_sky(&mut app, false);
    }

    fn sky_app() -> App {
        sky_app_with(&["--no-sky".into()])
    }

    fn sky_app_with(args: &[String]) -> App {
        let mut app = App::new();
        let flags = crate::args::parse(args).unwrap();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            StatesPlugin,
            InputPlugin,
        ))
        .insert_state(AppState::Home)
        .add_message::<bevy::window::WindowEvent>()
        .init_asset::<Mesh>()
        .init_asset::<StandardMaterial>()
        .init_resource::<Actions<Action>>()
        .insert_resource(build_look(&flags).unwrap())
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(FRAME));
        AetherfallPlugin::add_home_sky(&mut app, &flags);
        weather::keep_todays_sky(&mut app);
        app
    }

    #[test]
    fn sky_opens_by_default_and_f6_toggles_either_start() {
        for (args, open) in [
            (vec![], true),
            (vec!["--agent-playtest".into()], true),
            (vec!["--no-sky".into()], false),
        ] {
            let mut app = sky_app_with(&args);
            app.world_mut().spawn(test_camera(true));
            app.update();
            assert_sky(&mut app, open);
            tap(&mut app, KeyCode::F6);
            assert_sky(&mut app, !open);
        }
    }

    fn storm_flash_app(args: &[String]) -> App {
        let mut app = sky_app_with(args);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        app.world_mut()
            .resource_mut::<Time<Virtual>>()
            .set_max_delta(Duration::from_secs(60));
        app.update();
        app
    }

    fn storm_flash_after(app: &mut App, millis: u64) -> f32 {
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            millis,
        )));
        app.update();
        let world = app.world_mut();
        let mut layers = world.query::<&MeshMaterial3d<SkyMaterial>>();
        let materials = world.resource::<Assets<SkyMaterial>>();
        let mut storm = None;
        for handle in layers.iter(world) {
            let material = materials.get(&handle.0).unwrap();
            if material.kind == LayerKind::Storm {
                assert!(storm.replace(material.layer.flash_opacity).is_none());
            } else {
                assert_eq!(material.layer.flash_opacity, 0.0);
            }
        }
        storm.unwrap()
    }

    #[test]
    fn default_storm_flashes_on_the_shared_schedule() {
        let mut app = storm_flash_app(&[]);
        assert_eq!(storm_flash_after(&mut app, 18_000), 0.0);
        assert_eq!(storm_flash_after(&mut app, 200), 0.25);
        assert_eq!(storm_flash_after(&mut app, 200), 0.0);
        assert_eq!(storm_flash_after(&mut app, 26_800), 0.25);
    }

    #[test]
    fn no_sky_flashes_disables_lightning() {
        let mut app = storm_flash_app(&["--no-sky-flashes".into()]);
        assert_eq!(storm_flash_after(&mut app, 18_200), 0.0);
        assert_eq!(storm_flash_after(&mut app, 27_000), 0.0);
    }

    #[test]
    fn storm_flash_holds_through_pause_and_settings_without_catchup() {
        let mut app = storm_flash_app(&[]);
        let held = storm_flash_after(&mut app, 18_100);
        assert_eq!(held, 0.1875);

        app.insert_resource(State::new(MatchPhase::PauseMenu));
        assert_eq!(storm_flash_after(&mut app, 1_000), held);
        app.insert_resource(State::new(MatchPhase::Running));
        app.insert_resource(SettingsOpen);
        assert_eq!(storm_flash_after(&mut app, 1_000), held);
        app.world_mut().remove_resource::<SettingsOpen>();

        assert_eq!(storm_flash_after(&mut app, 100), 0.25);
        assert_eq!(storm_flash_after(&mut app, 200), 0.0);
    }

    #[test]
    fn reduce_motion_clears_an_active_storm_flash_even_in_settings() {
        let mut app = storm_flash_app(&[]);
        assert_eq!(storm_flash_after(&mut app, 18_100), 0.1875);
        app.insert_resource(SettingsOpen);
        app.insert_resource(ReduceMotion {
            setting: true,
            ..default()
        });
        assert_eq!(storm_flash_after(&mut app, 0), 0.0);
        app.world_mut().remove_resource::<SettingsOpen>();
        app.insert_resource(ReduceMotion {
            forced: true,
            ..default()
        });
        assert_eq!(storm_flash_after(&mut app, 1_000), 0.0);
        app.insert_resource(ReduceMotion::default());
        assert_eq!(storm_flash_after(&mut app, 100), 0.25);
    }

    #[test]
    fn storm_flash_clock_resets_when_f6_recreates_the_sky() {
        let mut app = storm_flash_app(&[]);
        assert_eq!(storm_flash_after(&mut app, 18_200), 0.25);

        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        tap(&mut app, KeyCode::F6);
        assert_sky(&mut app, false);
        tap(&mut app, KeyCode::F6);
        assert_eq!(storm_flash_after(&mut app, 0), 0.0);
        assert_eq!(storm_flash_after(&mut app, 18_200), 0.25);
    }

    #[derive(Debug, PartialEq)]
    struct ProjectedLayer {
        kind: LayerKind,
        seed: f32,
        pose: GlobalTransform,
        ndc: Vec3,
    }

    fn projected_sky(world: &mut World, camera: Entity) -> Vec<ProjectedLayer> {
        let mut visibility = world.query_filtered::<&Visibility, With<SkyRoot>>();
        assert_eq!(*visibility.single(world).unwrap(), Visibility::Inherited);

        let mut layers = world.query::<(&MeshMaterial3d<SkyMaterial>, &GlobalTransform)>();
        let materials = world.resource::<Assets<SkyMaterial>>();
        let lens = world.get::<Camera>(camera).unwrap();
        let eye = world.get::<GlobalTransform>(camera).unwrap();
        let project = |point: Vec3| {
            let ndc = lens.world_to_ndc(eye, point).unwrap();
            assert!(ndc.is_finite() && (0.0..1.0).contains(&ndc.z));
            ndc
        };
        let mut projected = Vec::new();
        for (handle, pose) in layers.iter(world) {
            let material = materials.get(&handle.0).unwrap();
            let kind = material.kind;
            let seed = material.layer.seed;
            let authored_scale = match kind {
                LayerKind::Storm => {
                    for x in [-1.0, 1.0] {
                        for y in [-1.0, 1.0] {
                            let corner = project(pose.transform_point(Vec3::new(x, y, 0.0) * 0.5));
                            assert!(x * corner.x > 1.0 && y * corner.y > 1.0);
                        }
                    }
                    None
                }
                LayerKind::Island => Some(ISLANDS[seed as usize - 1].size.extend(1.0)),
                LayerKind::Waterfall => Some(Vec3::new(FALL_WIDTH_M, FALL_CARD_HEIGHT_M, 1.0)),
                LayerKind::Cloud => {
                    let size = CLOUDS[seed as usize].size_m;
                    Some(Vec3::new(size, 1.0, size))
                }
                LayerKind::Clear => panic!("the painted sky draws the computed one"),
            };
            if let Some(scale) = authored_scale {
                assert!(pose.scale().abs_diff_eq(scale, 0.01), "{kind:?} {seed}");
            }
            projected.push(ProjectedLayer {
                kind,
                seed,
                pose: *pose,
                ndc: project(pose.translation()),
            });
        }
        projected.sort_by(|a, b| {
            (a.kind as u32)
                .cmp(&(b.kind as u32))
                .then_with(|| a.seed.total_cmp(&b.seed))
        });
        projected
    }

    fn move_table_camera(app: &mut App, camera: Entity, focus: Vec3, distance: f32) -> Vec3 {
        let mut orbit = app.world_mut().get_mut::<OrbitCamera>(camera).unwrap();
        orbit.0.focus = focus.to_array();
        orbit.0.distance = distance;
        app.update();
        app.world()
            .get::<GlobalTransform>(camera)
            .unwrap()
            .translation()
    }

    fn assert_table_sky_parallax(zoom: f32) {
        let scratch = todays_sky(&format!("sky-parallax-{zoom}"));
        let size = UVec2::new(1920, 1080);
        let mut app = launch_app_with(&scratch, &["--rock-city"], |app| {
            app.init_resource::<ManualTextureViews>()
                .add_message::<AssetEvent<Image>>()
                .add_message::<WindowCreated>()
                .add_message::<WindowResized>()
                .add_message::<WindowScaleFactorChanged>()
                .add_systems(PostUpdate, camera_system.in_set(CameraUpdateSystems));
        });
        let inactive = app
            .world_mut()
            .spawn((
                test_camera(false),
                Transform::from_xyz(-500.0, 850.0, 350.0),
                Projection::Perspective(PerspectiveProjection {
                    fov: 60.0_f32.to_radians(),
                    ..default()
                }),
                RenderTarget::None {
                    size: UVec2::new(640, 480),
                },
            ))
            .id();
        app.update();
        let world = app.world_mut();
        let camera = world
            .query_filtered::<Entity, With<OrbitCamera>>()
            .single(world)
            .unwrap();
        world.entity_mut(camera).insert(RenderTarget::None { size });
        // The Home camera has no window in this app. Refresh its real projection for the viewport.
        world.get_mut::<Projection>(camera).unwrap().set_changed();
        let orbit = world.get::<OrbitCamera>(camera).unwrap().0;
        assert!((orbit.min_distance..=orbit.max_distance).contains(&zoom));

        app.update();
        assert_sky(&mut app, true);
        assert_eq!(layer_counts(app.world_mut()), [1, 4, 2, 2]);
        let lens = app.world().get::<Camera>(camera).unwrap();
        assert!(lens.is_active);
        assert_eq!(lens.logical_viewport_size(), Some(size.as_vec2()));

        let focus = Vec3::from_array(orbit.focus);
        let pan = Vec3::X * 120.0;
        let first_eye = move_table_camera(&mut app, camera, focus, zoom);
        assert!((first_eye.distance(focus) - zoom).abs() < 0.01);
        let start = projected_sky(app.world_mut(), camera);

        let panned_eye = move_table_camera(&mut app, camera, focus + pan, zoom);
        assert!((panned_eye - first_eye).abs_diff_eq(pan, 0.01));
        let moved = projected_sky(app.world_mut(), camera);
        let (storm_before, storm_after) = (&start[0], &moved[0]);
        assert!(storm_after.ndc.abs_diff_eq(storm_before.ndc, 0.0001));
        let storm_translation = storm_after.pose.translation() - storm_before.pose.translation();
        assert!(storm_translation.abs_diff_eq(pan, 0.01));
        assert!(
            storm_after
                .pose
                .scale()
                .abs_diff_eq(storm_before.pose.scale(), 0.01)
        );

        // Screen movement shows the depth separation. World movement also shows that
        // the layers partially follow the camera instead of staying anchored in place.
        let shift = |kind, seed| {
            let (before, after) = start
                .iter()
                .zip(&moved)
                .find(|(before, _)| before.kind == kind && before.seed == seed)
                .unwrap();
            assert_eq!((after.kind, after.seed), (kind, seed));
            let left = before.ndc.x - after.ndc.x;
            let east = after.pose.translation().x - before.pose.translation().x;
            assert!(left > 0.01, "{kind:?} {seed} moved left by {left}");
            assert!(
                (1.0..pan.x).contains(&east),
                "{kind:?} {seed} moved east by {east}"
            );
            (left, east)
        };
        let near = [1.0, 2.0].map(|seed| shift(LayerKind::Island, seed));
        let far = [3.0, 4.0].map(|seed| shift(LayerKind::Island, seed));
        for (near_left, near_east) in near {
            for (far_left, far_east) in far {
                assert!(near_left > far_left && near_east < far_east);
            }
        }
        let (lower_left, lower_east) = shift(LayerKind::Cloud, 0.0);
        let (upper_left, upper_east) = shift(LayerKind::Cloud, 1.0);
        assert!(upper_left > lower_left && upper_east < lower_east);
        shift(LayerKind::Waterfall, 1.0);
        shift(LayerKind::Waterfall, 2.0);

        app.world_mut()
            .get_mut::<Transform>(inactive)
            .unwrap()
            .translation -= Vec3::X * 375.0;
        app.update();
        assert_eq!(
            projected_sky(app.world_mut(), camera),
            moved,
            "inactive camera motion"
        );

        let returned_eye = move_table_camera(&mut app, camera, focus, zoom);
        assert!(returned_eye.abs_diff_eq(first_eye, 0.01));
        assert_eq!(
            projected_sky(app.world_mut(), camera),
            start,
            "camera round trip"
        );
    }

    #[test]
    fn sky_shows_parallax_at_200_m() {
        assert_table_sky_parallax(200.0);
    }

    #[test]
    fn sky_shows_parallax_at_2400_m() {
        assert_table_sky_parallax(2400.0);
    }

    #[test]
    fn storm_quad_covers_corner_rays_inside_far_clip() {
        let lens = PerspectiveProjection {
            aspect_ratio: 16.0 / 9.0,
            near: STRATEGY_NEAR_M,
            far: FAR_M,
            ..default()
        };
        let table = builtin_table();
        let orbit = table_orbit(&table);
        let camera_for = |focus: [f32; 3], distance: f32| {
            let mut view = orbit;
            if let Some(pitch) = view.zoom_pitch {
                view.pitch = pitch.pitch_at(distance);
            }
            view.focus = focus;
            view.distance = distance;
            Transform::from_translation(view.eye().into()).looking_at(focus.into(), Vec3::Y)
        };
        let altitude = orbit.focus[1];
        let [watch_x, watch_z] = table.fallow.spot_m.map(|metres| metres as f32);
        let watch = camera_for(
            [watch_x, altitude, watch_z],
            table.fallow.view_distance_m as f32,
        );
        let opening = camera_for(orbit.focus, orbit.distance);
        let mut poses = vec![opening, watch, opening];
        let [[west, north], [east, south]] = table.camera.focus_corners();
        for x in [west, east] {
            for z in [north, south] {
                for zoom in [orbit.min_distance, 40.0, orbit.max_distance] {
                    poses.push(camera_for([x, altitude, z], zoom));
                }
            }
        }

        for pitch in [orbit.min_pitch, orbit.max_pitch] {
            for yaw in [1.4, 3.2, 5.0] {
                let mut view = orbit;
                view.pitch = pitch;
                view.yaw = yaw;
                view.distance = orbit.max_distance;
                poses.push(
                    Transform::from_translation(view.eye().into())
                        .looking_at(view.focus.into(), Vec3::Y),
                );
            }
        }

        for camera in poses {
            let quad = backdrop_pose(&camera, &lens);
            let local_from_world = quad.compute_affine().inverse();
            let depth = (quad.translation - camera.translation).dot(*camera.forward());
            let half_height = depth * (0.5 * lens.fov).tan();
            assert!(lens.near < depth && depth < lens.far);
            for x in [-1.0, 1.0] {
                for y in [-1.0, 1.0] {
                    let corner =
                        Vec3::new(x * half_height * lens.aspect_ratio, y * half_height, -depth);
                    let on_quad = local_from_world.transform_point3(camera.transform_point(corner));
                    assert!(on_quad.x.abs() < 0.5 && on_quad.y.abs() < 0.5);
                    assert!(on_quad.z.abs() < 0.01);
                }
            }
        }
    }

    fn layer_counts(world: &mut World) -> [usize; 4] {
        let mut meshes = world.query::<&MeshMaterial3d<SkyMaterial>>();
        let assets = world.resource::<Assets<SkyMaterial>>();
        let mut kinds = [0; 4];
        for handle in meshes.iter(world) {
            kinds[assets.get(&handle.0).unwrap().kind as usize] += 1;
        }
        kinds
    }

    #[test]
    fn waterfall_uvs_follow_the_two_near_island_cards_downward() {
        let mut app = sky_app();
        app.world_mut().spawn(test_camera(true));
        app.update();
        tap(&mut app, KeyCode::F6);
        let world = app.world_mut();
        assert_eq!(layer_counts(world), [1, 4, 2, 2]);

        let mut query =
            world.query::<(&ChildOf, &Transform, &Mesh3d, &MeshMaterial3d<SkyMaterial>)>();
        let cards: Vec<_> = query.iter(world).collect();
        let materials = world.resource::<Assets<SkyMaterial>>();
        let meshes = world.resource::<Assets<Mesh>>();
        for (seed, source_u) in [(1.0, 0.33), (2.0, 0.67)] {
            let find_card = |kind| {
                cards
                    .iter()
                    .copied()
                    .find(|(_, _, _, handle)| {
                        let material = materials.get(&handle.0).unwrap();
                        material.kind == kind && material.layer.seed == seed
                    })
                    .unwrap()
            };
            let (rock_parent, rock, _, _) = find_card(LayerKind::Island);
            let (water_parent, water, mesh, handle) = find_card(LayerKind::Waterfall);
            assert_eq!(water_parent.parent(), rock_parent.parent());

            let map = materials.get(&handle.0).unwrap().layer.waterfall_uv;
            assert!((map.x + 0.5 * map.z - source_u).abs() < 0.0001);
            assert!(map.w > 0.0, "waterfall V increases down the island card");
            let mesh = meshes.get(&mesh.0).unwrap();
            let Some(VertexAttributeValues::Float32x3(vertices)) =
                mesh.attribute(Mesh::ATTRIBUTE_POSITION)
            else {
                panic!("expected waterfall card positions");
            };
            let Some(VertexAttributeValues::Float32x2(uvs)) = mesh.attribute(Mesh::ATTRIBUTE_UV_0)
            else {
                panic!("expected waterfall card UVs");
            };
            assert_eq!((vertices.len(), uvs.len()), (4, 4));
            let rock_from_parent = rock.compute_affine().inverse();
            for (&vertex, &[u, v]) in vertices.iter().zip(uvs) {
                let point = water.transform_point(Vec3::from_array(vertex));
                let on_rock = rock_from_parent.transform_point3(point);
                let rock_uv = Vec2::new(on_rock.x + 0.5, 0.5 - on_rock.y);
                let mapped = Vec2::new(map.x + u * map.z, map.y + v * map.w);
                assert!(rock_uv.abs_diff_eq(mapped, 0.0001));
                assert!(on_rock.z > 0.0);

                // The shader's ridge and strata noise are both in [0, 1].
                let highest_lip = 0.16 + 0.13 * (2.0 * mapped.x - 1.0).abs();
                let lowest_lip = highest_lip + 0.12 + 0.025;
                if v == 0.0 {
                    assert!(mapped.y < highest_lip, "card covers the start of the fall");
                } else {
                    let down = (mapped.y - lowest_lip) / map.w;
                    assert!(down > 0.78, "mist fades inside the card");
                }
            }
        }
    }

    #[test]
    fn unavailable_cloud_art_keeps_the_procedural_backdrop() {
        let mut app = App::new();
        app.init_resource::<Assets<Image>>()
            .init_resource::<Assets<SkyMaterial>>()
            .add_systems(Update, bind_cloud_art);
        let image = app.world().resource::<Assets<Image>>().reserve_handle();
        let material = app
            .world_mut()
            .resource_mut::<Assets<SkyMaterial>>()
            .add(SkyMaterial::new(LayerKind::Storm));
        app.world_mut().spawn((
            StormBackdrop {
                painting: Some(image.clone()),
                flash_elapsed: Duration::ZERO,
            },
            MeshMaterial3d(material.clone()),
        ));
        let bound = |app: &App| {
            app.world()
                .resource::<Assets<SkyMaterial>>()
                .get(&material)
                .unwrap()
                .clouds
                .clone()
        };
        app.update();
        assert_eq!(bound(&app), None);
        app.world_mut()
            .resource_mut::<Assets<Image>>()
            .insert(image.id(), Image::default())
            .unwrap();
        app.update();
        assert_eq!(bound(&app), Some(image.clone()));
        app.world_mut()
            .resource_mut::<Assets<Image>>()
            .remove(image.id());
        app.update();
        assert_eq!(bound(&app), None);
    }

    #[test]
    fn cloud_sea_and_backdrop_follow_the_same_light_on_reentry() {
        let mut app = sky_app();
        app.insert_resource(TableLight {
            daylight_pm: NIGHT_PM,
        });
        app.update();
        tap(&mut app, KeyCode::F6);
        for (pm, expected) in [(NIGHT_PM, 0.0), (575, 0.5), (1_000, 1.0)] {
            app.world_mut().resource_mut::<TableLight>().daylight_pm = pm;
            app.update();
            if pm == NIGHT_PM {
                tap(&mut app, KeyCode::F6);
                tap(&mut app, KeyCode::F6);
            }
            let layers: Vec<_> = app
                .world()
                .resource::<Assets<SkyMaterial>>()
                .iter()
                .filter(|(_, mat)| matches!(mat.kind, LayerKind::Cloud | LayerKind::Storm))
                .map(|(_, mat)| mat.layer.daylight)
                .collect();
            assert_eq!(layers, [expected; 3]);
        }
    }

    fn drift_phases(world: &mut World) -> BTreeMap<AssetId<SkyMaterial>, f32> {
        let mut layers = world.query::<&MeshMaterial3d<SkyMaterial>>();
        let materials = world.resource::<Assets<SkyMaterial>>();
        let phases: BTreeMap<_, _> = layers
            .iter(world)
            .filter_map(|handle| {
                let material = materials.get(&handle.0).unwrap();
                matches!(material.kind, LayerKind::Cloud | LayerKind::Waterfall)
                    .then_some((handle.0.id(), material.layer.phase))
            })
            .collect();
        assert_eq!(phases.len(), 4);
        phases
    }

    fn drift_phase_bits_after(deltas: impl IntoIterator<Item = Duration>) -> Vec<u32> {
        let mut app = sky_app();
        app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            Duration::ZERO,
        ));
        app.update();
        tap(&mut app, KeyCode::F6);

        let world = app.world_mut();
        for delta in deltas {
            // Supply virtual deltas directly so the frame cap cannot shorten the long test.
            world.resource_mut::<Time<Virtual>>().advance_by(delta);
            world.run_system_once(drift_layers).unwrap();
        }
        let mut phases: Vec<_> = drift_phases(world)
            .into_values()
            .map(f32::to_bits)
            .collect();
        phases.sort_unstable();
        phases
    }

    #[test]
    fn sky_drift_phase_depends_on_total_time_across_frame_schedules() {
        let even_frames = [Duration::from_millis(10); 100];
        let uneven_frames =
            (0..25).flat_map(|_| [Duration::from_millis(17), Duration::from_millis(23)]);
        let expected = [0.52_f32, 0.52, 5.0, 8.0].map(f32::to_bits);

        assert_eq!(drift_phase_bits_after(even_frames), expected);
        assert_eq!(drift_phase_bits_after(uneven_frames), expected);
    }

    #[test]
    fn sky_drift_keeps_small_frame_steps_after_long_elapsed_time() {
        let long_elapsed = Duration::from_secs(1_000_000);
        let frame = Duration::from_millis(80);
        let total = long_elapsed + 10 * frame;
        let expected = [0.52_f32, 0.52, 5.0, 8.0]
            .map(|rate| ((total.as_secs_f64() * f64::from(rate)) as f32).to_bits());

        let frames = std::iter::once(long_elapsed).chain([frame; 10]);
        assert_eq!(drift_phase_bits_after(frames), expected);
    }

    #[test]
    fn reduced_motion_freezes_clouds_and_waterfalls_until_motion_resumes() {
        let mut app = sky_app();
        app.world_mut().spawn(test_camera(true));
        app.update();
        tap(&mut app, KeyCode::F6);
        assert_eq!(layer_counts(app.world_mut()), [1, 4, 2, 2]);
        let initial = drift_phases(app.world_mut());

        app.update();
        let moving = drift_phases(app.world_mut());
        assert!(moving.iter().all(|(id, &phase)| phase > initial[id]));

        for preference in [
            ReduceMotion {
                setting: true,
                ..default()
            },
            ReduceMotion {
                forced: true,
                ..default()
            },
        ] {
            app.insert_resource(preference);
            app.update();
            assert_eq!(drift_phases(app.world_mut()), moving);
        }

        app.insert_resource(ReduceMotion::default());
        app.update();
        let resumed = drift_phases(app.world_mut());
        assert!(resumed.iter().all(|(id, &phase)| phase > moving[id]));
    }

    #[test]
    fn rock_city_sky_holds_through_pause_and_settings_then_resumes() {
        let scratch = todays_sky("sky-pause-settings");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        app.update();
        assert_eq!(
            app.world().resource::<State<AppState>>().get(),
            &AppState::Home
        );
        tap(&mut app, KeyCode::F6);
        assert_sky(&mut app, false);

        tap(&mut app, KeyCode::F6);
        assert_sky(&mut app, true);
        assert_eq!(layer_counts(app.world_mut()), [1, 4, 2, 2]);
        let before = drift_phases(app.world_mut());
        app.update();
        let held = drift_phases(app.world_mut());
        assert!(held.iter().all(|(id, &phase)| phase > before[id]));

        let assert_held = |app: &mut App, settings_open| {
            assert_eq!(
                app.world().resource::<State<MatchPhase>>().get(),
                &MatchPhase::PauseMenu
            );
            assert_eq!(
                app.world().contains_resource::<SettingsOpen>(),
                settings_open
            );
            assert_sky(app, true);
            assert_eq!(drift_phases(app.world_mut()), held);
        };

        // Two steps up from a fresh Pause menu light Settings, as `light_settings` does. It opens
        // on the frame after Enter selects its row.
        for code in [
            KeyCode::Escape,
            KeyCode::F6,
            KeyCode::ArrowUp,
            KeyCode::ArrowUp,
            KeyCode::Enter,
        ] {
            key(&mut app, code, ButtonState::Pressed);
            app.update();
            assert_held(&mut app, false);
            key(&mut app, code, ButtonState::Released);
            app.update();
            assert_held(&mut app, code == KeyCode::Enter);
        }

        for state in [ButtonState::Pressed, ButtonState::Released] {
            key(&mut app, KeyCode::F6, state);
            app.update();
            assert_held(&mut app, true);
        }
        key(&mut app, KeyCode::F6, ButtonState::Pressed);
        key(&mut app, KeyCode::Escape, ButtonState::Pressed);
        app.update();
        assert_held(&mut app, false);
        key(&mut app, KeyCode::F6, ButtonState::Released);
        key(&mut app, KeyCode::Escape, ButtonState::Released);
        app.update();
        assert_held(&mut app, false);

        // F6 pressed as Pause closes must stay consumed when Home resumes.
        key(&mut app, KeyCode::F6, ButtonState::Pressed);
        key(&mut app, KeyCode::Escape, ButtonState::Pressed);
        app.update();
        assert_held(&mut app, false);
        key(&mut app, KeyCode::Escape, ButtonState::Released);
        let mut previous = held.clone();
        for _ in 0..2 {
            app.update();
            assert_eq!(
                app.world().resource::<State<AppState>>().get(),
                &AppState::Home
            );
            assert_eq!(
                app.world().resource::<State<MatchPhase>>().get(),
                &MatchPhase::Running
            );
            assert_sky(&mut app, true);
            let current = drift_phases(app.world_mut());
            // The test app supplies the same 50 ms delta on each update.
            for (id, &phase) in &current {
                let expected_step = held[id] - before[id];
                let actual_step = phase - previous[id];
                assert!(
                    (actual_step - expected_step).abs() < 1e-6,
                    "layer {id:?} advanced by {actual_step}, expected {expected_step}"
                );
            }
            previous = current;
        }
    }

    fn test_camera(active: bool) -> impl Bundle {
        (
            Camera3d::default(),
            Camera {
                is_active: active,
                ..default()
            },
        )
    }

    #[test]
    fn sky_adds_depth_prepass_to_the_one_active_camera_and_releases_it() {
        if !DEPTH_PREPASS_TEXTURE_SUPPORTED {
            return;
        }
        let mut app = sky_app();
        app.world_mut().spawn(SkyRoot);
        let active = app.world_mut().spawn(test_camera(true)).id();
        let idle = app.world_mut().spawn(test_camera(false)).id();

        app.update();
        let world = app.world_mut();
        assert!(world.entity(active).contains::<DepthPrepass>());
        assert!(world.entity(active).contains::<SkyDepthPrepass>());
        assert!(!world.entity(idle).contains::<DepthPrepass>());

        // Move the sky's prepass with the active camera before exiting Home.
        world.get_mut::<Camera>(active).unwrap().is_active = false;
        world.get_mut::<Camera>(idle).unwrap().is_active = true;
        app.update();
        let world = app.world_mut();
        assert!(!world.entity(active).contains::<DepthPrepass>());
        assert!(!world.entity(active).contains::<SkyDepthPrepass>());
        assert!(world.entity(idle).contains::<DepthPrepass>());
        assert!(world.entity(idle).contains::<SkyDepthPrepass>());

        world
            .resource_mut::<NextState<AppState>>()
            .set(AppState::Match);
        app.update();
        let camera = app.world().entity(idle);
        assert!(!camera.contains::<DepthPrepass>());
        assert!(!camera.contains::<SkyDepthPrepass>());
    }

    #[test]
    fn sky_leaves_a_depth_prepass_the_camera_already_had() {
        let mut world = World::new();
        world.spawn(SkyRoot);
        let owned = world.spawn((test_camera(true), DepthPrepass)).id();

        world.run_system_once(sync_depth_prepass).unwrap();
        world.run_system_once(release_depth_prepass).unwrap();
        assert!(world.entity(owned).contains::<DepthPrepass>());
        assert!(!world.entity(owned).contains::<SkyDepthPrepass>());
    }

    #[test]
    fn sky_keeps_its_depth_prepass_while_the_camera_carries_ssao() {
        let mut world = World::new();
        let root = world.spawn(SkyRoot).id();
        let camera = world.spawn(test_camera(true)).id();
        world.run_system_once(sync_depth_prepass).unwrap();
        assert!(world.entity(camera).contains::<SkyDepthPrepass>());

        // F6 takes the sky away; SSAO still reads the depth the sky asked for.
        world
            .entity_mut(camera)
            .insert(ScreenSpaceAmbientOcclusion::default());
        world.despawn(root);
        world.run_system_once(sync_depth_prepass).unwrap();
        assert!(world.entity(camera).contains::<DepthPrepass>());

        world
            .entity_mut(camera)
            .remove::<ScreenSpaceAmbientOcclusion>();
        world.run_system_once(sync_depth_prepass).unwrap();
        assert!(!world.entity(camera).contains::<DepthPrepass>());
        assert!(!world.entity(camera).contains::<SkyDepthPrepass>());
    }

    #[test]
    fn sky_skips_the_depth_prepass_when_the_active_camera_is_ambiguous() {
        let mut world = World::new();
        world.spawn(SkyRoot);
        let cameras = [
            world.spawn(test_camera(true)).id(),
            world.spawn(test_camera(true)).id(),
        ];

        world.run_system_once(sync_depth_prepass).unwrap();
        for entity in cameras {
            assert!(!world.entity(entity).contains::<DepthPrepass>());
        }
    }

    #[test]
    fn east_watch_corridor_stays_south_of_distant_island_cards() {
        let table = builtin_table();
        let mut orbit = table_orbit(&table);
        orbit.distance = orbit.max_distance;
        orbit.pitch = orbit.min_pitch;
        let [_, [_, south]] = table.camera.focus_corners();
        orbit.focus[2] = south;
        let eye_z = orbit.eye()[2];
        let stair = table.place_box(Place::WatchStair);
        let stair_north = stair.centre_m[1] as f32 - stair.size_m[1] as f32 * 0.5;
        let fallow_north =
            table.fallow.spot_m[1] as f32 - table.fallow.island_size_m[1] as f32 * 0.5;
        let corridor_north = stair_north.min(fallow_north);
        // Even at the south-most normal camera position, allow a full card half-width
        // for its horizontal reach after billboarding toward Watch.
        for island in ISLANDS {
            let southmost = island.offset.z + eye_z * island.follow() + island.size.x * 0.5;
            assert!(southmost < corridor_north);
        }
    }
}
