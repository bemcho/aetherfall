//! Detailed residents live below the same roots as the distant, instanced figures. Each is the
//! model of its own figure, at its own size and in its own clothes. Only the Home clock drives the
//! poses. Switching detail never resets a stride.

use std::f32::consts::PI;

use bevy::{
    animation::graph::AnimationNodeIndex,
    camera::{
        primitives::{Frustum, Sphere},
        visibility::VisibilityClass,
    },
    ecs::{query::QueryData, system::SystemParam},
    gltf::Gltf,
    mesh::skinning::SkinnedMesh,
    pbr::SpecializedMaterialPipelineCache,
    prelude::*,
    render::{
        Extract, ExtractSchedule, MainWorld, RenderApp, render_resource::PipelineCache,
        sync_world::MainEntity, view::RetainedViewEntity,
    },
    shape::ViewFrustum,
    world_serialization::{WorldAsset, WorldAssetRoot, WorldInstance, WorldInstanceSpawner},
};
use gt_settings::ReduceMotion;

use super::{
    AppState, HomeGame, HomeScene, HomeSystems, WalkClock, WalkerAssets, figure_scale,
    figures::{Figure, Kind, ResidentRules},
    life::{Activity, LifeState, Role, Side, Talk, Walker},
};
use crate::home::people_shadow::ThrowsPeopleShadow;

/// Room for all the city's residents and their dogs, so that nobody close by stays a simple figure.
const MAX_RIGS: usize = 80;
/// How far round the middle of somebody the picture is asked for them, in their own heights: far
/// enough for their shadow, so that it does not go while its thrower is just outside.
const LOOKED_ROUND_HEIGHTS: f32 = 2.0;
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

/// How long the loops that every figure has last, in seconds.
const IDLE_S: f32 = 3.0;
const PLAY_S: f32 = 2.5;

/// A longer step of the walk clock than this is a jump, with no way walked to measure.
const LONGEST_STEP_S: f32 = 1.0;
/// The outer file of a turn covers up to twice the way of the front; a walker that moved farther
/// than this many times its speed allows has jumped.
const JUMP_TIMES_BY_SPEED: f32 = 3.0;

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
        request.run_if(resource_exists::<HomeGame>),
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
    /// In the order of `ResidentRules::figures`.
    files: Vec<File>,
    spawning: bool,
}

enum File {
    Loading(Handle<Gltf>),
    Ready(Model),
    Failed,
}

struct Model {
    /// The figure's file, to name it when it cannot be drawn.
    file: String,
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

fn request(mut commands: Commands, server: Res<AssetServer>, residents: Res<ResidentRules>) {
    let files = residents
        .figures
        .iter()
        .map(|figure| File::Loading(server.load(format!("models/residents/{}.glb", figure.file))));
    commands.insert_resource(Models {
        files: files.collect(),
        spawning: false,
    });
}

fn resolve(
    server: Res<AssetServer>,
    files: Res<Assets<Gltf>>,
    residents: Res<ResidentRules>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut models: ResMut<Models>,
) {
    for (slot, figure) in models.files.iter_mut().zip(&residents.figures) {
        let name = &figure.file;
        let File::Loading(handle) = slot else {
            continue;
        };
        let Some((load, _, dependencies)) = server.get_load_states(handle.id()) else {
            continue;
        };
        if load.is_failed() || dependencies.is_failed() {
            error!("Home resident {name} failed to load ({handle:?}), keeping the simple figure");
            *slot = File::Failed;
        } else if load.is_loaded()
            && dependencies.is_loaded()
            && let Some(file) = files.get(&*handle)
        {
            let Some(scene) = file.default_scene.as_ref().or_else(|| file.scenes.first()) else {
                error!("Home resident {name} has no scene, keeping the simple figure");
                *slot = File::Failed;
                continue;
            };
            // Scene dependencies are tracked separately from the top-level glTF.
            let Some((load, _, deps)) = server.get_load_states(scene.id()) else {
                continue;
            };
            if load.is_failed() || deps.is_failed() {
                error!("Home resident {name} scene failed to load, keeping the simple figure");
                *slot = File::Failed;
                continue;
            }
            if !load.is_loaded() || !deps.is_loaded() {
                continue;
            }
            *slot = match Model::from_file(file, scene.clone(), figure, &mut graphs) {
                Some(model) => File::Ready(model),
                None => {
                    error!("Home resident {name} lacks a skin or clips, keeping the simple figure");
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
        figure: &Figure,
        graphs: &mut Assets<AnimationGraph>,
    ) -> Option<Self> {
        file.skins.first()?;
        let count = if figure.kind == Kind::Dog {
            3
        } else {
            CLIPS.len()
        };
        let animations = CLIPS[..count]
            .iter()
            .map(|&name| file.named_animations.get(name).cloned())
            .collect::<Option<Vec<_>>>()?;
        let (graph, clips) = AnimationGraph::from_clips(animations);
        Some(Self {
            file: figure.file.clone(),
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
        let travel_m = walked_m(distance.length(), now - then, state.speed_mps);
        self.cycles = (self.cycles + travel_m / walker.cycle_m) % 4.0;
    }
}

/// How far a walker's feet went from one frame to the next: the way it covered on the ground, so
/// that they keep to it in a turn too. After a jump its speed stands in.
fn walked_m(covered_m: f32, elapsed_s: f32, speed_m_s: f32) -> f32 {
    let by_speed_m = elapsed_s * speed_m_s;
    let is_jump = elapsed_s > LONGEST_STEP_S || covered_m > by_speed_m * JUMP_TIMES_BY_SPEED;
    if is_jump { by_speed_m } else { covered_m }
}

/// The scale that undoes the walker's simple figure and draws its model `walker.size` times as
/// large, in all directions alike. The model's walk then covers the walker's own way a cycle and
/// the feet keep to the ground.
fn rig_scale(walker: &Walker) -> Vec3 {
    figure_scale(walker).recip() * walker.size
}

fn pose(role: Role, state: &LifeState, cycles: f32, seconds: f32, reduced: bool) -> (Clip, f32) {
    if state.speed_mps > 0.0 {
        // Talking turns the arms to a side, where a companion abreast is.
        let talking = role != Role::Dog && !reduced && !state.is_beside;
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
    if matches!(state.activity, Activity::Play | Activity::Greet) {
        (Clip::Play, seconds % PLAY_S)
    } else {
        (Clip::Idle, seconds % IDLE_S)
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
    fn bind(&self, commands: &mut Commands, rig: &mut Rig, model: &Model) -> Result<(), ()> {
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
                    .insert((Pickable::IGNORE, ThrowsPeopleShadow));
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

pub(super) type HomeCamera<'w, 's> =
    Query<'w, 's, (&'static Camera, &'static GlobalTransform), (With<HomeScene>, With<Camera3d>)>;

/// The eye, and how near it somebody is drawn as their figure.
#[derive(SystemParam)]
struct Sight<'w, 's> {
    cameras: HomeCamera<'w, 's>,
    rules: Res<'w, ResidentRules>,
}

/// What the picture of `camera` at `eye` holds.
pub(super) fn picture_of(camera: &Camera, eye: &GlobalTransform) -> Frustum {
    let clip_from_world = camera.clip_from_view() * eye.to_matrix().inverse();
    Frustum(ViewFrustum::from_clip_from_world(&clip_from_world))
}

/// Whether `picture` holds some of somebody `height_m` tall with their feet at `feet`, or of their
/// shadow. Their feet alone do not say: close by, they are under the picture while the rest is in it.
pub(super) fn holds_some_of(picture: &Frustum, feet: Vec3, height_m: f32) -> bool {
    let around = Sphere {
        center: (feet + Vec3::Y * height_m * 0.5).into(),
        radius: height_m * LOOKED_ROUND_HEIGHTS,
    };
    picture.intersects_sphere(&around, false)
}

fn show(
    mut commands: Commands,
    clock: Res<WalkClock>,
    reduced: Res<ReduceMotion>,
    mut models: ResMut<Models>,
    sight: Sight,
    mut residents: Query<Resident>,
    mut instances: Instances,
) {
    models.spawning = false;
    let Ok((camera, eye)) = sight.cameras.single() else {
        return;
    };
    let picture = picture_of(camera, eye);
    let mut near = Vec::new();
    for person in &residents {
        let point = person.transform.translation;
        let active = person.actor.rig.is_some();
        let distance = eye.translation().distance_squared(point);
        let range_m = if active {
            sight.rules.figure_range.kept_m
        } else {
            sight.rules.figure_range.new_m
        };
        if *person.visibility != Visibility::Hidden
            && !person.actor.failed
            && distance < range_m * range_m
            && holds_some_of(&picture, point, person.walker.height_m)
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
        let File::Ready(model) = &models.files[walker.figure] else {
            continue;
        };
        let turn = if walker.household.is_none() {
            actor.hall_turn
        } else {
            PI
        };
        let local =
            Transform::from_rotation(Quat::from_rotation_y(turn)).with_scale(rig_scale(walker));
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
            if instances.bind(&mut commands, rig, model).is_err() {
                error!(
                    "Home resident {} has no player or skin, keeping the simple figure",
                    model.file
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
        asset::AssetPlugin,
        camera::CameraProjection,
        gltf::GltfPlugin,
        image::{CompressedImageFormatSupport, CompressedImageFormats},
        mesh::MeshPlugin,
        world_serialization::WorldSerializationPlugin,
    };

    use super::super::life::{StreetLife, WalkerId, crew_state, planner_residents};
    use super::*;
    use crate::home::{
        crowd::Route,
        layout::{TableLayout, builtin_table},
        people_shadow::assert_throws_a_peoples_shadow,
    };

    /// Someone in the figure numbered `figure`.
    fn wearing(figure: usize, role: Role, id: u16) -> Walker {
        let residents = ResidentRules::as_written();
        let model = &residents.figures[figure];
        Walker {
            id: WalkerId(id),
            role,
            body: None,
            figure,
            height_m: model.height_m,
            cycle_m: model.cycle_m,
            reach_m: model.reach_m,
            size: 1.0,
            pace_m_s: residents.pace_of_m_s(model.height_m),
            household: None,
            group: None,
            gait_offset: 0.125,
        }
    }

    fn role_of(kind: Kind) -> Role {
        match kind {
            Kind::Woman | Kind::Man => Role::Adult,
            Kind::Child => Role::Child,
            Kind::Dog => Role::Dog,
        }
    }

    /// Someone in the first figure of `role`.
    fn walker(role: Role, id: u16) -> Walker {
        let figures = ResidentRules::as_written().figures;
        let figure = figures
            .iter()
            .position(|figure| role_of(figure.kind) == role)
            .expect("a figure of each role");
        wearing(figure, role, id)
    }

    #[test]
    fn strides_follow_home_time_and_the_figures_own_way_even_out_of_view() {
        for role in [Role::Adult, Role::Child, Role::Dog] {
            let mut person = walker(role, 0);
            let mut actor = Actor::default();
            let state = crew_state(true, 0.0, 30.0, person.cycle_m);
            // Where it is after `s` seconds of walking east at its speed.
            let at = |s: f32| Vec3::X * s * state.speed_mps;
            actor.advance(0.0, at(0.0), &person, &state);
            actor.advance(0.25, at(0.25), &person, &state);
            assert!((actor.cycles - 0.375).abs() < 1e-5);
            assert!((actor.hall_turn - PI / 2.0).abs() < 1e-5);
            actor.advance(0.25, at(0.25), &person, &state);
            assert!((actor.cycles - 0.375).abs() < 1e-5);
            actor.advance(1.0, at(1.0), &person, &state);
            assert!((actor.cycles - 1.125).abs() < 1e-5);
            person.cycle_m *= 1.5;
            actor.advance(1.75, at(1.75), &person, &state);
            assert!((actor.cycles - 1.625).abs() < 1e-5);
        }
    }

    #[test]
    fn a_step_times_the_step_rate_is_the_pace_in_every_figure_so_no_foot_slides() {
        let residents = ResidentRules::as_written();
        let pace_m_s = residents.pace_m_s;
        let state = crew_state(true, 0.0, 30.0, pace_m_s);
        let seconds = 0.1;
        for (figure, model) in residents.figures.iter().enumerate() {
            let mut person = wearing(figure, role_of(model.kind), 0);
            // Somebody a quarter larger than the model.
            person.size = 1.25;
            person.height_m *= 1.25;
            person.cycle_m *= 1.25;
            // The model as drawn, through the figure's scale and the rig's: the walker's size.
            let drawn_scale = figure_scale(&person) * rig_scale(&person);
            let meant = Vec3::splat(person.size);
            assert!((drawn_scale - meant).abs().max_element() < 1e-5);
            let step_m = model.cycle_m * drawn_scale.z;
            let mut actor = Actor::default();
            actor.advance(0.0, Vec3::ZERO, &person, &state);
            actor.advance(seconds, Vec3::X * pace_m_s * seconds, &person, &state);
            let steps_per_s = (actor.cycles - person.gait_offset) / seconds;
            let feet_m_s = step_m * steps_per_s;
            assert!(
                (feet_m_s - pace_m_s).abs() < pace_m_s * 1e-4,
                "{}: feet {feet_m_s} m/s, pace {pace_m_s} m/s",
                model.file
            );
        }
    }

    #[test]
    fn the_stride_keeps_to_the_way_covered_beside_the_middle_of_a_turning_leg() {
        // East, a short leg south between two turns to the same side, and back west. Beside the
        // middle line, the leg is 1.5 m shorter or longer than the way of the front.
        let route = Route::through(vec![[0.0, 0.0], [10.0, 0.0], [10.0, 4.0], [0.0, 4.0]]);
        let person = walker(Role::Adult, 0);
        let pace_m_s = ResidentRules::as_written().pace_m_s;
        let state = crew_state(true, 0.0, 30.0, pace_m_s);
        const STEPS: u16 = 60;
        for (right_m, leg_m) in [(0.75, 2.5), (-0.75, 5.5)] {
            let at = |step: u16| {
                let front_m = 10.0 + 4.0 * f32::from(step) / f32::from(STEPS);
                let [east, south] = route.at(front_m, right_m).0;
                Vec3::new(east, 0.0, south)
            };
            let clock_s = |step: u16| 4.0 * f32::from(step) / f32::from(STEPS) / pace_m_s;
            let mut actor = Actor::default();
            actor.advance(0.0, at(0), &person, &state);
            let mut strides = 0.0;
            for step in 1..=STEPS {
                let before = actor.cycles;
                actor.advance(clock_s(step), at(step), &person, &state);
                strides += (actor.cycles - before).rem_euclid(4.0);
            }
            let walked_m = strides * person.cycle_m;
            assert!(
                (walked_m - leg_m).abs() < leg_m * 0.01,
                "{right_m} m beside: {walked_m} m of strides on {leg_m} m"
            );
        }
    }

    /// How many strides the first walker of `role` takes in a quarter second on `table`.
    fn strides_in_a_quarter_second(table: &TableLayout, role: Role) -> f32 {
        let residents = planner_residents();
        let life = StreetLife::of(table, &residents);
        let person = life.walkers().find(|walker| walker.role == role).unwrap();
        let state = crew_state(true, 0.0, 30.0, residents.pace_m_s);
        let mut actor = Actor::default();
        actor.advance(0.0, Vec3::ZERO, person, &state);
        actor.advance(0.25, Vec3::X * residents.pace_m_s * 0.25, person, &state);
        actor.cycles - person.gait_offset
    }

    #[test]
    fn the_tables_people_scale_changes_no_cadence() {
        let drawn = builtin_table();
        let mut true_size = builtin_table();
        true_size.walkers.life.people_scale = 1;
        for role in [Role::Adult, Role::Child, Role::Dog] {
            let drawn_strides = strides_in_a_quarter_second(&drawn, role);
            assert!(drawn_strides > 0.0, "{role:?}");
            let true_strides = strides_in_a_quarter_second(&true_size, role);
            assert_eq!(drawn_strides, true_strides, "{role:?}");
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
        state.is_beside = true;
        assert_eq!(
            pose(Role::Adult, &state, 3.25, 0.0, false),
            (Clip::Walk, 0.25)
        );
        state.speed_mps = 0.0;
        state.activity = Activity::Play;
        assert_eq!(
            pose(Role::Dog, &state, 3.25, 2.75, false),
            (Clip::Play, 0.25)
        );
        assert_eq!(pose(Role::Dog, &state, 3.25, 2.75, true), (Clip::Idle, 0.0));
        // People and dogs share the lengths of their loops.
        assert_eq!(
            pose(Role::Adult, &state, 3.25, 2.75, false),
            (Clip::Play, 0.25)
        );
        state.activity = Activity::Stand;
        assert_eq!(
            pose(Role::Child, &state, 3.25, 3.5, false),
            (Clip::Idle, 0.5)
        );
    }

    #[test]
    fn the_picture_holds_somebody_whose_feet_are_under_it_and_nobody_behind_the_eye() {
        let mut camera = Camera::default();
        camera.computed.clip_from_view = PerspectiveProjection::default().get_clip_from_view();
        // An eye that looks north from 1.6 m over the ground.
        let picture = picture_of(&camera, &GlobalTransform::from_xyz(0.0, 1.6, 0.0));
        let holds =
            |east: f32, south: f32| holds_some_of(&picture, Vec3::new(east, 0.0, south), 1.7);
        assert!(holds(0.0, -1.0), "an arm's length ahead");
        assert!(holds(0.0, -100.0), "far ahead");
        assert!(!holds(0.0, 10.0), "behind");
        assert!(!holds(-30.0, -10.0), "far to the side");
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
        // No card is asked here what it can read; the figures' textures are BC5 and BC7.
        .insert_resource(CompressedImageFormatSupport(CompressedImageFormats::BC))
        .init_asset::<Image>()
        .init_asset::<AnimationClip>()
        .init_asset::<AnimationGraph>()
        .init_resource::<WalkClock>()
        .init_resource::<ReduceMotion>()
        .insert_resource(ResidentRules::as_written())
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
        let figures = &world.resource::<ResidentRules>().figures;
        for (figure, file) in figures.iter().zip(&world.resource::<Models>().files) {
            let is_ready = matches!(file, File::Ready(_));
            assert!(is_ready, "{} cannot be drawn", figure.file);
        }
        // One skin each of a near grown-up, child and dog.
        let skins: Vec<_> = world
            .query_filtered::<Entity, With<SkinnedMesh>>()
            .iter(world)
            .collect();
        assert_eq!(skins.len(), 3);
        for skin in skins {
            assert_throws_a_peoples_shadow(world, skin);
        }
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
        // An eye so close that all their feet are under the picture.
        world
            .entity_mut(eye)
            .insert(GlobalTransform::from_xyz(0.0, 1.6, 1.5));
        app.update();
        let world = app.world_mut();
        for id in residents {
            assert!(
                world.get::<Mesh3d>(id).is_none(),
                "a simple figure close by"
            );
        }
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
