//! Storm backdrop, distant cutouts and the cloud sea for Home.
//!
//! Register with `add_sky` after the asset plugins and call `spawn_sky` from Home entry
//! with the Table's deck altitude. The sky reads the active, unparented Home perspective
//! camera. Its root and descendants despawn on Home exit.
//!
//! Soft cloud contact against the lower cliff needs the camera's depth prepass. While Home is
//! running on a backend with depth texture support, the sky supplies a `DepthPrepass` if
//! the active camera needs one. It releases its prepass on camera changes and Home exit.

use bevy::{
    asset::AssetApp,
    camera::CameraUpdateSystems,
    core_pipeline::{core_3d::DEPTH_PREPASS_TEXTURE_SUPPORTED, prepass::DepthPrepass},
    mesh::MeshVertexBufferLayoutRef,
    pbr::{
        Material, MaterialPipeline, MaterialPipelineKey, MaterialPlugin, MeshPipelineKey, PbrPlugin,
    },
    prelude::*,
    render::render_resource::{
        AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
    },
    shader::ShaderRef,
    transform::TransformSystems,
};
use gt_camera::OrbitCameraSystems;
use gt_settings::ReduceMotion;

use crate::AppState;

const SHADER_PATH: &str = "shaders/table_clouds.wgsl";
const CLIFF_DEPTH_M: f32 = 220.0;
const CLIFF_FADE_M: f32 = 100.0;
const BACKDROP_DEPTH: f32 = 0.9;
const BACKDROP_MARGIN: f32 = 1.025;
const FALL_LENGTH_M: f32 = 220.0;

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
        offset: Vec3::new(-720.0, -315.0, -765.0),
        size: Vec2::new(510.0, 330.0),
        near: true,
        waterfall_x: Some(0.33),
    },
    Island {
        offset: Vec3::new(760.0, -295.0, -820.0),
        size: Vec2::new(440.0, 290.0),
        near: true,
        waterfall_x: Some(0.67),
    },
    Island {
        offset: Vec3::new(-1_170.0, -520.0, -1_430.0),
        size: Vec2::new(630.0, 330.0),
        near: false,
        waterfall_x: None,
    },
    Island {
        offset: Vec3::new(1_170.0, -565.0, -1_480.0),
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
        size_m: 6_400.0,
        follow: 0.62,
        speed: 5.0,
        opacity: 0.76,
    },
    CloudLayer {
        below_deck_m: CLIFF_DEPTH_M - CLIFF_FADE_M,
        size_m: 4_300.0,
        follow: 0.14,
        speed: 8.0,
        opacity: 0.55,
    },
];

#[derive(Component)]
struct StormBackdrop;

#[derive(Component)]
struct SkyRoot;

/// Tracks the sky's own prepass so cameras can keep a pre-existing prepass.
#[derive(Component)]
struct SkyDepthPrepass;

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
            pose.rotation = Quat::from_rotation_y(toward.x.atan2(toward.z));
        }
        pose
    }
}

#[derive(Component)]
struct Drift(f32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
pub(super) enum LayerKind {
    Storm,
    Island,
    Waterfall,
    Cloud,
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
}

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
#[bind_group_data(LayerKind)]
pub(super) struct SkyMaterial {
    #[uniform(0)]
    layer: SkyUniform,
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
            },
            kind,
        }
    }
}

impl From<&SkyMaterial> for LayerKind {
    fn from(material: &SkyMaterial) -> Self {
        material.kind
    }
}

impl Material for SkyMaterial {
    fn fragment_shader() -> ShaderRef {
        SHADER_PATH.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        match self.kind {
            LayerKind::Storm | LayerKind::Island => AlphaMode::Opaque,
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
        if let Some(fragment) = &mut descriptor.fragment {
            let entry = if DEPTH_PREPASS_TEXTURE_SUPPORTED
                && key.bind_group_data == LayerKind::Cloud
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

pub(crate) fn add_sky(app: &mut App) {
    if app.is_plugin_added::<PbrPlugin>() {
        app.add_plugins(MaterialPlugin::<SkyMaterial>::default());
    } else {
        app.init_asset::<SkyMaterial>();
    }

    if DEPTH_PREPASS_TEXTURE_SUPPORTED {
        app.add_systems(
            PostUpdate,
            sync_depth_prepass.run_if(in_state(AppState::Home)),
        )
        .add_systems(OnExit(AppState::Home), release_depth_prepass);
    }

    app.add_systems(Update, drift_layers.run_if(in_state(AppState::Home)))
        .add_systems(
            PostUpdate,
            frame_sky
                .after(OrbitCameraSystems)
                .after(CameraUpdateSystems)
                .before(TransformSystems::Propagate)
                .run_if(in_state(AppState::Home)),
        );
}

pub(super) fn spawn_sky(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<SkyMaterial>,
    deck_m: f32,
) {
    let root = commands
        .spawn((
            Name::new("Table sky"),
            SkyRoot,
            DespawnOnExit(AppState::Home),
            Transform::IDENTITY,
            Visibility::Hidden,
        ))
        .id();
    let card = meshes.add(Rectangle::new(1.0, 1.0));
    let plane = meshes.add(Plane3d::default().mesh().size(1.0, 1.0));

    commands.spawn((
        Name::new("Storm backdrop"),
        StormBackdrop,
        ChildOf(root),
        Mesh3d(card.clone()),
        MeshMaterial3d(materials.add(SkyMaterial::new(LayerKind::Storm))),
        Pickable::IGNORE,
    ));

    for (index, island) in ISLANDS.iter().enumerate() {
        let parallax = Parallax {
            anchor: island.offset + Vec3::Y * deck_m,
            follow: island.follow(),
            face_camera: true,
        };
        let mut rock = SkyMaterial::new(LayerKind::Island);
        rock.layer.seed = index as f32 + 1.0;
        rock.layer.haze = if island.near { 0.24 } else { 0.49 };
        let island_root = commands
            .spawn((
                Name::new("Distant island"),
                parallax.pose(Vec3::ZERO, Vec3::ONE),
                parallax,
                Visibility::Inherited,
                ChildOf(root),
            ))
            .id();
        commands.spawn((
            Mesh3d(card.clone()),
            MeshMaterial3d(materials.add(rock)),
            Transform::from_scale(island.size.extend(1.0)),
            ChildOf(island_root),
            Pickable::IGNORE,
        ));
        if let Some(x) = island.waterfall_x {
            let mut water = SkyMaterial::new(LayerKind::Waterfall);
            water.layer.seed = index as f32;
            water.layer.opacity = 0.48;
            // Attach the strip just in front of the rock, starting at cutout UV y = 0.32.
            commands.spawn((
                Name::new("Distant waterfall"),
                Mesh3d(card.clone()),
                MeshMaterial3d(materials.add(water)),
                Transform::from_xyz(
                    (x - 0.5) * island.size.x,
                    0.18 * island.size.y - FALL_LENGTH_M * 0.5,
                    1.0,
                )
                .with_scale(Vec3::new(19.0, FALL_LENGTH_M, 1.0)),
                Drift(0.52),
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
            parallax.pose(Vec3::ZERO, Vec3::new(cloud.size_m, 1.0, cloud.size_m)),
            parallax,
            Drift(cloud.speed),
            ChildOf(root),
            Pickable::IGNORE,
        ));
    }
}

fn drift_layers(
    time: Res<Time<Virtual>>,
    reduced: Option<Res<ReduceMotion>>,
    layers: Query<(&Drift, &MeshMaterial3d<SkyMaterial>)>,
    mut materials: ResMut<Assets<SkyMaterial>>,
) {
    let seconds = time.delta_secs();
    if seconds <= 0.0 || reduced.is_some_and(|reduced| reduced.on()) {
        return;
    }
    for (drift, handle) in &layers {
        if let Some(mut material) = materials.get_mut(&handle.0) {
            material.layer.phase += seconds * drift.0;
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

fn sync_depth_prepass(
    mut commands: Commands,
    cameras: PrepassCameras,
    owned: Query<Entity, With<SkyDepthPrepass>>,
) {
    let mut active = cameras.iter().filter(|(_, camera, _, _)| camera.is_active);
    let target = match (active.next(), active.next()) {
        (Some((entity, _, Projection::Perspective(_), has_prepass)), None) => {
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
    use super::*;
    use bevy::{ecs::system::RunSystemOnce, state::app::StatesPlugin};

    use crate::{
        camera::{FAR_M, STRATEGY_NEAR_M},
        home::{
            PreviewTable, TO_BATTLE, TO_ROCK_CITY,
            layout::{Place, builtin_table, table_orbit},
            tests::{assert_view, count},
        },
        tests::{Scratch, launch_app_with, tap},
    };

    fn launch_sky_preview(scratch: &Scratch) -> App {
        launch_app_with(scratch, &[], |app| {
            add_sky(app);
            app.add_systems(
                OnEnter(AppState::Home),
                |mut commands: Commands,
                 mut meshes: ResMut<Assets<Mesh>>,
                 mut materials: ResMut<Assets<SkyMaterial>>,
                 table: Res<PreviewTable>| {
                    spawn_sky(
                        &mut commands,
                        &mut meshes,
                        &mut materials,
                        table.layout.deck.top_alt_m as f32,
                    );
                },
            );
        })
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
                for zoom in [orbit.min_distance, orbit.max_distance] {
                    poses.push(camera_for([x, altitude, z], zoom));
                }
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

    fn preview_camera(world: &mut World) -> Entity {
        world
            .query_filtered::<Entity, With<Camera3d>>()
            .single(world)
            .unwrap()
    }

    fn assert_home_sky(app: &mut App) -> Entity {
        assert_view(app, AppState::Home, Some(TO_BATTLE));
        let world = app.world_mut();
        assert_eq!(count::<SkyRoot>(world), 1);
        assert_eq!(count::<Parallax>(world), 6);
        assert_eq!(layer_counts(world), [1, 4, 2, 2]);
        let camera = preview_camera(world);
        assert_eq!(
            world.entity(camera).contains::<SkyDepthPrepass>(),
            DEPTH_PREPASS_TEXTURE_SUPPORTED
        );
        camera
    }

    #[test]
    fn sky_layers_and_cameras_are_recreated_once_per_f9_round_trip() {
        let scratch = Scratch::new("sky-preview-round-trips");
        let mut app = launch_sky_preview(&scratch);
        app.update();
        let mut home_camera = assert_home_sky(&mut app);
        for _ in 0..3 {
            tap(&mut app, KeyCode::F9);
            assert_view(&mut app, AppState::Match, Some(TO_ROCK_CITY));
            let world = app.world_mut();
            assert!(world.get_entity(home_camera).is_err());
            assert_eq!(count::<SkyRoot>(world), 0);
            assert_eq!(count::<Parallax>(world), 0);
            assert_eq!(layer_counts(world), [0; 4]);
            assert_eq!(count::<SkyDepthPrepass>(world), 0);
            let battle_camera = preview_camera(world);

            tap(&mut app, KeyCode::F9);
            home_camera = assert_home_sky(&mut app);
            assert!(app.world().get_entity(battle_camera).is_err());
        }
    }

    fn drift_phases(world: &mut World) -> Vec<f32> {
        let mut layers = world.query_filtered::<&MeshMaterial3d<SkyMaterial>, With<Drift>>();
        let materials = world.resource::<Assets<SkyMaterial>>();
        let phases: Vec<_> = layers
            .iter(world)
            .map(|handle| materials.get(&handle.0).unwrap().layer.phase)
            .collect();
        assert_eq!(phases.len(), 4);
        phases
    }

    #[test]
    fn reduced_motion_freezes_clouds_and_waterfalls_until_motion_resumes() {
        let scratch = Scratch::new("sky-preview-reduced-motion");
        let mut app = launch_sky_preview(&scratch);
        app.update();
        let initial = drift_phases(app.world_mut());

        app.update();
        let moving = drift_phases(app.world_mut());
        assert!(
            moving
                .iter()
                .zip(initial)
                .all(|(&phase, before)| phase > before)
        );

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
        assert!(
            resumed
                .iter()
                .zip(moving)
                .all(|(&phase, before)| phase > before)
        );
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
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin))
            .insert_state(AppState::Home);
        add_sky(&mut app);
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
        let owned = world.spawn((test_camera(true), DepthPrepass)).id();

        world.run_system_once(sync_depth_prepass).unwrap();
        world.run_system_once(release_depth_prepass).unwrap();
        assert!(world.entity(owned).contains::<DepthPrepass>());
        assert!(!world.entity(owned).contains::<SkyDepthPrepass>());
    }

    #[test]
    fn sky_skips_the_depth_prepass_when_the_active_camera_is_ambiguous() {
        let mut world = World::new();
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
