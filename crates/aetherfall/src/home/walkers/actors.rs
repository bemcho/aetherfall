//! Detailed residents live below the same roots as the distant, instanced figures.
//! Only the Home clock drives the poses. Switching detail never resets a stride.

use std::f32::consts::PI;

use bevy::{
    animation::graph::AnimationNodeIndex,
    camera::visibility::VisibilityClass,
    ecs::{query::QueryData, system::SystemParam},
    gltf::Gltf,
    light::NotShadowCaster,
    mesh::skinning::SkinnedMesh,
    pbr::SpecializedMaterialPipelineCache,
    prelude::*,
    render::{
        Extract, ExtractSchedule, MainWorld, RenderApp, render_resource::PipelineCache,
        sync_world::MainEntity, view::RetainedViewEntity,
    },
    world_serialization::{WorldAsset, WorldAssetRoot, WorldInstance, WorldInstanceSpawner},
};
use gt_settings::ReduceMotion;

use super::{
    AppState, HomeGame, HomeScene, HomeSystems, Residents, WalkClock, WalkerAssets,
    life::{Activity, LifeState, Role, Side, Talk, Walker},
};

const MAX_RIGS: usize = 48;
// The dog only has the first three clips. Direction is the companion's side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Clip {
    Idle,
    Walk,
    Play,
    TalkLeft,
    ListenLeft,
    TalkRight,
    ListenRight,
}

const CLIPS: [&str; 7] = [
    "Idle",
    "Walk",
    "Play",
    "WalkTalkL",
    "WalkListenL",
    "WalkTalkR",
    "WalkListenR",
];

/// Metres from soles to crown (shoulder for the dog), and covered by one cycle.
/// The exported dog's paw travels 0.126 m during 0.58 s of ground contact.
fn dimensions(role: Role) -> (f32, f32) {
    match role {
        Role::Adult => (1.705, 0.75),
        Role::Child => (1.15948, 0.67),
        Role::Dog => (0.50, 0.126 / 0.58),
    }
}

pub(super) fn install(app: &mut App) {
    // Headless Home has no glTF loader. Its simple meshes work without any files.
    if app.get_sub_app(RenderApp).is_none() || !app.world().contains_resource::<Assets<Gltf>>() {
        return;
    }
    app.sub_app_mut(RenderApp).add_systems(
        ExtractSchedule,
        check_draw.run_if(|waiting: Extract<Query<(), With<AwaitDraw>>>| !waiting.is_empty()),
    );
    app.add_systems(
        OnEnter(AppState::Home),
        request
            .run_if(resource_exists::<HomeGame>)
            .run_if(resource_equals(Residents::Walking)),
    )
    .add_systems(OnExit(AppState::Home), |mut commands: Commands| {
        commands.remove_resource::<Models>();
    })
    .add_systems(
        Update,
        (resolve, show)
            .chain()
            .after(HomeSystems::Sync)
            .run_if(in_state(AppState::Home))
            .run_if(resource_exists::<Models>),
    );
}

#[derive(Resource)]
struct Models {
    files: [File; 3],
    spawning: bool,
}

enum File {
    Loading(Handle<Gltf>),
    Ready(Model),
    Failed,
}

struct Model {
    scene: Handle<WorldAsset>,
    graph: Handle<AnimationGraph>,
    clips: Vec<AnimationNodeIndex>,
}

pub(in crate::home) fn pending(world: &World) -> bool {
    world.get_resource::<Models>().is_some_and(|models| {
        models.spawning
            || models
                .files
                .iter()
                .any(|file| matches!(file, File::Loading(_)))
    })
}

fn request(mut commands: Commands, server: Res<AssetServer>) {
    commands.insert_resource(Models {
        files: ["adult", "child", "dog"].map(|role| {
            File::Loading(server.load(format!("models/residents/rock-city-{role}.glb")))
        }),
        spawning: false,
    });
}

fn resolve(
    server: Res<AssetServer>,
    files: Res<Assets<Gltf>>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut models: ResMut<Models>,
) {
    for (slot, role) in models
        .files
        .iter_mut()
        .zip([Role::Adult, Role::Child, Role::Dog])
    {
        let File::Loading(handle) = slot else {
            continue;
        };
        let Some((load, _, dependencies)) = server.get_load_states(handle.id()) else {
            continue;
        };
        if load.is_failed() || dependencies.is_failed() {
            error!("Home {role:?} model failed to load ({handle:?}), keeping the simple figure");
            *slot = File::Failed;
        } else if load.is_loaded()
            && dependencies.is_loaded()
            && let Some(file) = files.get(&*handle)
        {
            let Some(scene) = file.default_scene.as_ref().or_else(|| file.scenes.first()) else {
                error!("Home {role:?} model has no scene, keeping the simple figure");
                *slot = File::Failed;
                continue;
            };
            // Scene dependencies are tracked separately from the top-level glTF.
            let Some((load, _, deps)) = server.get_load_states(scene.id()) else {
                continue;
            };
            if load.is_failed() || deps.is_failed() {
                error!("Home {role:?} scene failed to load, keeping the simple figure");
                *slot = File::Failed;
                continue;
            }
            if !load.is_loaded() || !deps.is_loaded() {
                continue;
            }
            *slot = match Model::from_file(file, scene.clone(), role, &mut graphs) {
                Some(model) => File::Ready(model),
                None => {
                    error!("Home {role:?} model missing skin or clips, keeping the simple figure");
                    File::Failed
                }
            };
        }
    }
}

impl Model {
    fn from_file(
        file: &Gltf,
        scene: Handle<WorldAsset>,
        role: Role,
        graphs: &mut Assets<AnimationGraph>,
    ) -> Option<Self> {
        file.skins.first()?;
        let count = if role == Role::Dog { 3 } else { CLIPS.len() };
        let animations = CLIPS[..count]
            .iter()
            .map(|&name| file.named_animations.get(name).cloned())
            .collect::<Option<Vec<_>>>()?;
        let (graph, clips) = AnimationGraph::from_clips(animations);
        Some(Self {
            scene,
            graph: graphs.add(graph),
            clips,
        })
    }
}

/// Keep gait time in cycles, modulo the four strides of each conversation loop.
#[derive(Component, Default)]
pub(super) struct Actor {
    last: Option<(f32, Vec3)>,
    cycles: f32,
    hall_turn: f32,
    rig: Option<Rig>,
    failed: bool,
}

struct Rig {
    root: Entity,
    player: Option<Entity>,
}

impl Actor {
    fn advance(&mut self, now: f32, position: Vec3, walker: &Walker, state: &LifeState) {
        let Some((then, previous)) = self.last.replace((now, position)) else {
            self.cycles = walker.gait_offset;
            return;
        };
        if now <= then || state.speed_mps <= 0.0 {
            return;
        }
        let distance = (position - previous).xz();
        if walker.household.is_none() && distance.length_squared() > 0.000001 {
            // The hall loop places its root without turning it. +Z is the GLB's nose.
            self.hall_turn = distance.x.atan2(distance.y);
        }
        let travel = (now - then) * state.speed_mps;
        self.cycles = (self.cycles + travel / drawn_cycle_m(walker)) % 4.0;
    }
}

/// The model shrunk to one unit tall, so the figure it stands in sets its drawn size.
fn rig_scale(role: Role) -> Vec3 {
    Vec3::splat(dimensions(role).0.recip())
}

/// How far one walk cycle carries `walker` as drawn: the model's own cycle, scaled front to back as
/// its figure is, by its drawn depth. So the feet keep to the ground at any height and build.
fn drawn_cycle_m(walker: &Walker) -> f32 {
    let (model_height_m, model_cycle_m) = dimensions(walker.role);
    model_cycle_m * walker.drawn_depth_m() / model_height_m
}

fn pose(role: Role, state: &LifeState, cycles: f32, seconds: f32, reduced: bool) -> (Clip, f32) {
    if state.speed_mps > 0.0 {
        let talking = role != Role::Dog && !reduced;
        let clip = match (talking, state.talk, state.side) {
            (true, Talk::Speaker, Side::Left) => Clip::TalkRight,
            (true, Talk::Speaker, _) => Clip::TalkLeft,
            (true, Talk::Listener, Side::Left) => Clip::ListenRight,
            (true, Talk::Listener, _) => Clip::ListenLeft,
            _ => return (Clip::Walk, cycles.fract()),
        };
        return (clip, cycles);
    }
    if reduced {
        return (Clip::Idle, 0.0);
    }
    let dog = role == Role::Dog;
    if matches!(state.activity, Activity::Play | Activity::Greet) {
        (Clip::Play, seconds % if dog { 2.5 } else { 2.0 })
    } else {
        (Clip::Idle, seconds % if dog { 3.0 } else { 2.0 })
    }
}

// A spawned instance may still be waiting for its skinned pipeline on the
// first close zoom. Keep its simple mesh through the first drawable frame.
#[derive(Component)]
struct AwaitDraw(Vec<Entity>);

fn check_draw(
    mut main: ResMut<MainWorld>,
    views: Res<SpecializedMaterialPipelineCache>,
    pipelines: Res<PipelineCache>,
) {
    let Ok(camera) = main
        .query_filtered::<Entity, (With<HomeScene>, With<Camera3d>)>()
        .single(&main)
    else {
        return;
    };
    let Some(view) = views.get(&RetainedViewEntity::new(camera.into(), None, 0)) else {
        return;
    };
    confirm_draw(&mut main, |mesh| {
        view.get(&MainEntity::from(mesh))
            .is_some_and(|&id| pipelines.get_render_pipeline(id).is_some())
    });
}

fn confirm_draw(world: &mut World, ready: impl Fn(Entity) -> bool) {
    for mut waiting in world.query::<&mut AwaitDraw>().iter_mut(world) {
        if waiting.0.iter().copied().all(&ready) {
            waiting.0.clear();
        }
    }
}

#[derive(QueryData)]
#[query_data(mutable)]
struct Resident {
    entity: Entity,
    walker: &'static Walker,
    state: &'static LifeState,
    transform: &'static Transform,
    visibility: &'static Visibility,
    cloak: &'static MeshMaterial3d<StandardMaterial>,
    actor: &'static mut Actor,
}

#[derive(SystemParam)]
struct Instances<'w, 's> {
    fallback: Res<'w, WalkerAssets>,
    roots: Query<'w, 's, &'static WorldInstance>,
    spawner: Res<'w, WorldInstanceSpawner>,
    skins: Query<'w, 's, (), With<SkinnedMesh>>,
    waiting: Query<'w, 's, &'static AwaitDraw>,
    players: Query<'w, 's, &'static mut AnimationPlayer>,
}

impl Instances<'_, '_> {
    /// Wait for this particular instance, keeping the distant mesh until its skin can draw.
    fn bind(
        &self,
        commands: &mut Commands,
        rig: &mut Rig,
        model: &Model,
        cloak: Option<&MeshMaterial3d<StandardMaterial>>,
    ) -> Result<(), ()> {
        let Ok(instance) = self.roots.get(rig.root) else {
            return Ok(());
        };
        if !self.spawner.instance_is_ready(**instance) {
            return Ok(());
        }
        let mut skinned = Vec::new();
        for entity in self.spawner.iter_instance_entities(**instance) {
            if self.players.contains(entity) {
                rig.player = Some(entity);
                commands
                    .entity(entity)
                    .insert(AnimationGraphHandle(model.graph.clone()));
            }
            if self.skins.contains(entity) {
                skinned.push(entity);
                commands
                    .entity(entity)
                    .insert((Pickable::IGNORE, NotShadowCaster));
                // The cloth carries its own vertex colours. Keep the table's six shared
                // household and crew tints. The dog retains its eight authored materials.
                if let Some(material) = cloak {
                    commands.entity(entity).insert(material.clone());
                }
            }
        }
        if skinned.is_empty() || rig.player.is_none() {
            return Err(());
        }
        commands
            .entity(rig.root)
            .insert((Visibility::Inherited, AwaitDraw(skinned)));
        Ok(())
    }
}

type HomeCamera<'w, 's> =
    Query<'w, 's, (&'static Camera, &'static GlobalTransform), (With<HomeScene>, With<Camera3d>)>;

fn show(
    mut commands: Commands,
    clock: Res<WalkClock>,
    reduced: Res<ReduceMotion>,
    mut models: ResMut<Models>,
    cameras: HomeCamera,
    mut residents: Query<Resident>,
    mut instances: Instances,
) {
    models.spawning = false;
    let Ok((camera, eye)) = cameras.single() else {
        return;
    };
    let mut near = Vec::new();
    for person in &residents {
        let point = person.transform.translation;
        let active = person.actor.rig.is_some();
        let distance = eye.translation().distance_squared(point);
        let range = if active { 280.0_f32 } else { 250.0 };
        if *person.visibility != Visibility::Hidden
            && !person.actor.failed
            && distance < range * range
            && camera.world_to_ndc(eye, point).is_some_and(|ndc| {
                ndc.z > 0.0 && ndc.z <= 1.0 && ndc.xy().abs().max_element() < 1.15
            })
        {
            // A small preference for existing rigs avoids churn at the budget boundary.
            near.push((
                distance * if active { 0.85 } else { 1.0 },
                person.walker.id.0,
            ));
        }
    }
    near.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    near.truncate(MAX_RIGS);
    for person in &mut residents {
        let walker = person.walker;
        let actor = person.actor.into_inner();
        actor.advance(clock.0, person.transform.translation, walker, person.state);
        if !near.iter().any(|&(_, id)| id == walker.id.0) {
            if let Some(rig) = actor.rig.take() {
                commands.entity(rig.root).despawn();
                let mesh = if walker.role == Role::Dog {
                    &instances.fallback.dog
                } else {
                    &instances.fallback.person
                };
                // Bevy drops the render material mapping with Mesh3d. Refresh
                // the cloak too, even if the walker never left the frustum.
                commands
                    .entity(person.entity)
                    .insert((Mesh3d(mesh.clone()), person.cloak.clone()));
            }
            continue;
        }
        let index = match walker.role {
            Role::Adult => 0,
            Role::Child => 1,
            Role::Dog => 2,
        };
        let File::Ready(model) = &models.files[index] else {
            continue;
        };
        let turn = if walker.household.is_none() {
            actor.hall_turn
        } else {
            PI
        };
        let local = Transform::from_rotation(Quat::from_rotation_y(turn))
            .with_scale(rig_scale(walker.role));
        let rig = actor.rig.get_or_insert_with(|| Rig {
            root: commands
                .spawn((
                    ChildOf(person.entity),
                    WorldAssetRoot(model.scene.clone()),
                    local,
                    Visibility::Hidden,
                ))
                .id(),
            player: None,
        });
        if walker.household.is_none() {
            commands.entity(rig.root).insert(local);
        }
        if rig.player.is_none() {
            let cloak = (walker.role != Role::Dog).then_some(person.cloak);
            if instances.bind(&mut commands, rig, model, cloak).is_err() {
                error!(
                    "Home {:?} has no player or skin, keeping the simple figure",
                    walker.role
                );
                actor.failed = true;
                continue;
            }
            if rig.player.is_none() {
                models.spawning = true;
                continue;
            }
        }
        if instances
            .waiting
            .get(rig.root)
            .is_ok_and(|meshes| meshes.0.is_empty())
        {
            commands.entity(rig.root).remove::<AwaitDraw>();
            // The root has just the fallback mesh. Its on-add hook appends a
            // visibility class, so discard that class before the next zoom.
            commands
                .entity(person.entity)
                .remove::<(Mesh3d, VisibilityClass)>();
        }
        if let Some(player) = rig.player
            && let Ok(mut player) = instances.players.get_mut(player)
        {
            let (clip, time) = pose(
                walker.role,
                person.state,
                actor.cycles,
                clock.0 - person.state.started_s + walker.gait_offset,
                reduced.on(),
            );
            let node = model.clips[clip as usize];
            if !player.is_playing_animation(node) {
                player.stop_all();
            }
            player.play(node).repeat().pause().set_seek_time(time);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use bevy::{
        asset::AssetPlugin, camera::CameraProjection, gltf::GltfPlugin, mesh::MeshPlugin,
        world_serialization::WorldSerializationPlugin,
    };

    use super::super::life::{LifeRules, StreetLife, WalkerId, crew_state};
    use super::*;
    use crate::home::layout::{TableLayout, builtin_table};

    fn walker(role: Role, id: u16) -> Walker {
        Walker {
            id: WalkerId(id),
            role,
            body: None,
            height_m: dimensions(role).0,
            breadth: 1.0,
            household: None,
            group: None,
            gait_offset: 0.125,
        }
    }

    #[test]
    fn strides_follow_home_time_and_true_size_even_out_of_view() {
        for role in [Role::Adult, Role::Child, Role::Dog] {
            let mut person = walker(role, 0);
            let mut actor = Actor::default();
            let state = crew_state(true, 0.0, 30.0, dimensions(role).1);
            actor.advance(0.0, Vec3::ZERO, &person, &state);
            actor.advance(0.25, Vec3::X, &person, &state);
            assert!((actor.cycles - 0.375).abs() < 1e-5);
            assert!((actor.hall_turn - PI / 2.0).abs() < 1e-5);
            actor.advance(0.25, Vec3::X, &person, &state);
            assert!((actor.cycles - 0.375).abs() < 1e-5);
            actor.advance(1.0, Vec3::X, &person, &state);
            assert!((actor.cycles - 1.125).abs() < 1e-5);
            person.height_m *= 1.5;
            actor.advance(1.75, Vec3::X, &person, &state);
            assert!((actor.cycles - 1.625).abs() < 1e-5);
        }
    }

    /// The breadths at the edges of the builds `rules` draw: the slimmest, both ends of the usual
    /// build and the broadest.
    fn build_edges(rules: &LifeRules) -> [f32; 4] {
        let builds = &rules.build_pm;
        [
            builds.slim[0],
            builds.usual[0],
            builds.usual[1],
            builds.broad[1],
        ]
        .map(|pm| f32::from(pm) / 1_000.0)
    }

    #[test]
    fn a_drawn_step_times_the_step_rate_is_the_drawn_pace_at_every_build_so_no_foot_slides() {
        let table = builtin_table();
        let life = StreetLife::of(&table);
        let pace_m_s = table.walkers.speed_m_s();
        let state = crew_state(true, 0.0, 30.0, pace_m_s);
        let seconds = 0.1;
        for role in [Role::Adult, Role::Child, Role::Dog] {
            let first = life.walkers().find(|walker| walker.role == role).unwrap();
            for breadth in build_edges(&table.walkers.life) {
                let person = Walker {
                    breadth,
                    ..first.clone()
                };
                // The step as the figure draws it: the model's cycle through the rig's and the
                // figure's scales, front to back.
                let drawn_scale = super::super::figure_scale(&person) * rig_scale(role);
                let step_m = dimensions(role).1 * drawn_scale.z;
                let mut actor = Actor::default();
                actor.advance(0.0, Vec3::ZERO, &person, &state);
                actor.advance(seconds, Vec3::X, &person, &state);
                let steps_per_s = (actor.cycles - person.gait_offset) / seconds;
                let feet_m_s = step_m * steps_per_s;
                assert!(
                    (feet_m_s - pace_m_s).abs() < pace_m_s * 1e-4,
                    "{role:?} of breadth {breadth}: feet {feet_m_s} m/s, pace {pace_m_s} m/s"
                );
            }
        }
    }

    /// How many strides the first walker of `role` takes in a quarter second at the pace and the
    /// size `table` draws.
    fn strides_in_a_quarter_second(table: &TableLayout, role: Role) -> f32 {
        let life = StreetLife::of(table);
        let person = life.walkers().find(|walker| walker.role == role).unwrap();
        let state = crew_state(true, 0.0, 30.0, table.walkers.speed_m_s());
        let mut actor = Actor::default();
        actor.advance(0.0, Vec3::ZERO, person, &state);
        actor.advance(0.25, Vec3::X, person, &state);
        actor.cycles - person.gait_offset
    }

    #[test]
    fn people_drawn_larger_at_the_games_pace_keep_their_true_size_cadence() {
        let drawn = builtin_table();
        let mut true_size = builtin_table();
        true_size.walkers.life.people_scale = 1;
        for role in [Role::Adult, Role::Child, Role::Dog] {
            // A stride as much longer as the body covers the faster pace, so the feet do not slide.
            let drawn_strides = strides_in_a_quarter_second(&drawn, role);
            assert!(drawn_strides > 0.0, "{role:?}");
            let true_strides = strides_in_a_quarter_second(&true_size, role);
            assert!((drawn_strides - true_strides).abs() < 1e-5, "{role:?}");
        }
    }

    #[test]
    fn gestures_face_the_companion_and_reduced_motion_keeps_only_the_stride() {
        let mut state = crew_state(true, 0.0, 30.0, 1.4);
        state.talk = Talk::Speaker;
        state.side = Side::Left;
        assert_eq!(
            pose(Role::Adult, &state, 3.25, 0.0, false),
            (Clip::TalkRight, 3.25)
        );
        state.talk = Talk::Listener;
        state.side = Side::Right;
        assert_eq!(
            pose(Role::Child, &state, 3.25, 0.0, false),
            (Clip::ListenLeft, 3.25)
        );
        assert_eq!(
            pose(Role::Child, &state, 3.25, 0.0, true),
            (Clip::Walk, 0.25)
        );
        assert_eq!(
            pose(Role::Dog, &state, 3.25, 0.0, false),
            (Clip::Walk, 0.25)
        );
        state.speed_mps = 0.0;
        state.activity = Activity::Play;
        assert_eq!(
            pose(Role::Dog, &state, 3.25, 2.75, false),
            (Clip::Play, 0.25)
        );
        assert_eq!(pose(Role::Dog, &state, 3.25, 2.75, true), (Clip::Idle, 0.0));
    }

    #[test]
    fn shipped_skins_replace_their_own_mesh_only_while_near() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin {
                file_path: concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets").to_owned(),
                ..default()
            },
            WorldSerializationPlugin,
            MeshPlugin,
            GltfPlugin::default(),
        ))
        .init_asset::<Image>()
        .init_asset::<AnimationClip>()
        .init_asset::<AnimationGraph>()
        .init_resource::<WalkClock>()
        .init_resource::<ReduceMotion>()
        .add_systems(Startup, request)
        .add_systems(Update, (resolve, show).chain());
        app.finish();
        app.cleanup();

        let mut camera = Camera::default();
        camera.computed.clip_from_view = PerspectiveProjection::default().get_clip_from_view();
        let world = app.world_mut();
        let eye = world
            .spawn((
                HomeScene,
                Camera3d::default(),
                camera,
                GlobalTransform::from_xyz(0.0, 0.0, 40.0),
            ))
            .id();
        let assets = WalkerAssets {
            person: Handle::default(),
            dog: Handle::default(),
            cloaks: vec![Handle::default()],
        };
        let residents = [(Role::Adult, 0), (Role::Child, 1), (Role::Dog, 2)].map(|(role, id)| {
            let mut root =
                world.spawn(assets.figure(walker(role, id), 0, crew_state(true, 0.0, 30.0, 1.4)));
            root.insert((Visibility::Inherited, VisibilityClass::default()))
                .id()
        });
        app.insert_resource(assets);
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            app.update();
            if !pending(app.world()) {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "resident loading cover never lifted"
            );
            std::thread::yield_now();
        }
        let world = app.world_mut();
        assert_eq!(world.query::<&SkinnedMesh>().iter(world).count(), 10);
        // Scene readiness, and even a partial set of compiled pipelines,
        // are insufficient. Hold back the dog's final mesh for one frame.
        let dog = world
            .get::<Actor>(residents[2])
            .unwrap()
            .rig
            .as_ref()
            .unwrap();
        let last = *world.get::<AwaitDraw>(dog.root).unwrap().0.last().unwrap();
        assert!(
            residents
                .iter()
                .all(|&id| world.get::<Mesh3d>(id).is_some())
        );
        confirm_draw(world, |mesh| mesh != last);
        app.update();
        let world = app.world_mut();
        assert!(world.get::<Mesh3d>(residents[0]).is_none());
        assert!(world.get::<Mesh3d>(residents[1]).is_none());
        assert!(world.get::<Mesh3d>(residents[2]).is_some());
        confirm_draw(world, |_| true);
        app.update();
        let world = app.world_mut();
        for id in residents {
            assert!(world.get::<Mesh3d>(id).is_none());
            assert!(world.get::<VisibilityClass>(id).is_none());
            let rig = world.get::<Actor>(id).unwrap().rig.as_ref().unwrap();
            let player = rig.player.unwrap();
            assert!(world.get::<AnimationGraphHandle>(player).is_some());
            let player = world.get::<AnimationPlayer>(player).unwrap();
            let (_, clip) = player.playing_animations().next().unwrap();
            assert!(clip.is_paused());
            assert_eq!(clip.seek_time(), 0.125);
        }
        let material_tick = |world: &World, id: Entity| {
            world
                .entity(id)
                .get_ref::<MeshMaterial3d<StandardMaterial>>()
                .unwrap()
                .last_changed()
        };
        let before = residents.map(|id| material_tick(world, id));
        world
            .entity_mut(eye)
            .insert(GlobalTransform::from_xyz(0.0, 0.0, 970.0));
        app.update();
        let world = app.world_mut();
        assert_eq!(world.query::<&SkinnedMesh>().iter(world).count(), 0);
        for (id, tick) in residents.into_iter().zip(before) {
            assert!(world.get::<Mesh3d>(id).is_some());
            assert_ne!(material_tick(world, id), tick);
        }
    }
}
