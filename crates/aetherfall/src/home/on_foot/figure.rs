use super::{OnFoot, OnFootSystems, walking};
use bevy::{
    animation::graph::AnimationNodeIndex,
    asset::io::{AssetSourceBuilder, file::FileAssetReader},
    camera::visibility::{VisibilitySystems, VisibleEntities},
    gltf::Gltf,
    mesh::skinning::SkinnedMesh,
    prelude::*,
    world_serialization::{WorldAsset, WorldAssetRoot, WorldInstance, WorldInstanceSpawner},
};

use crate::home::people_shadow::ThrowsPeopleShadow;

const FIGURE: &str = "figures://m04-natural-walk.glb";
const ADULT: &str = "models/residents/rock-city-adult.glb";
/// Makes the city's adult, 1.705 m in its file, as tall as the figure, 1.74 m.
const ADULT_SCALE: f32 = 1.74 / 1.705;
/// The ground covered by the two steps of one walk clip, by which the feet stand still.
const FIGURE_CYCLE_M: f32 = 1.35;
const ADULT_CYCLE_M: f32 = 0.75;
/// How long standing and walking take to change into each other.
const BLEND_S: f32 = 0.15;

pub(super) fn register_source(app: &mut App) {
    let dir = std::env::var_os("AETHERFALL_FIGURES_DIR")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            gt_settings::data_folder(crate::GAME_ID)
                .ok()
                .map(|dir| dir.join("figures"))
        });
    if let Some(dir) = dir {
        app.register_asset_source(
            "figures",
            AssetSourceBuilder::new(move || Box::new(FileAssetReader::new(&dir))),
        );
    }
}

pub(super) fn add(app: &mut App) {
    app.add_systems(
        PostUpdate,
        hide_in_first_person
            .after(VisibilitySystems::CheckVisibility)
            .after(super::eye::place)
            .run_if(walking),
    );
    if app.world().contains_resource::<Assets<Gltf>>() {
        app.add_systems(
            Update,
            (request, resolve, bind, animate)
                .chain()
                .in_set(OnFootSystems::Pose)
                .run_if(walking),
        );
    }
}

#[derive(Component)]
struct Loading {
    file: Handle<Gltf>,
    fallback: bool,
}

impl Loading {
    fn retry(
        commands: &mut Commands,
        server: &AssetServer,
        walk: &OnFoot,
        fallback: bool,
        error: ModelError,
    ) {
        if fallback {
            error!("Walk could not load the resident either ({error:?}).");
            commands.entity(walk.figure).remove::<Self>();
        } else {
            warn!("Walk could not use {FIGURE} ({error:?}). Using the city adult.");
            commands.entity(walk.figure).insert(Self {
                file: server.load(ADULT),
                fallback: true,
            });
        }
    }
}

fn request(mut commands: Commands, server: Res<AssetServer>, walk: Res<OnFoot>) {
    if walk.is_added() {
        commands.entity(walk.figure).insert(Loading {
            file: server.load(FIGURE),
            fallback: false,
        });
    }
}

#[derive(Component)]
struct PendingRig {
    graph: Handle<AnimationGraph>,
    clips: [AnimationNodeIndex; 2],
    lengths_s: [f32; 2],
    fallback: bool,
}

#[derive(Debug)]
enum ModelError {
    Failed,
    MissingScene,
    MissingSkin,
    MissingClip,
}

type Model = (Handle<WorldAsset>, [Handle<AnimationClip>; 2]);

fn ready<A: Asset>(server: &AssetServer, handle: &Handle<A>) -> Result<bool, ModelError> {
    let Some((load, _, deps)) = server.get_load_states(handle.id()) else {
        return Ok(false);
    };
    if load.is_failed() || deps.is_failed() {
        return Err(ModelError::Failed);
    }
    Ok(load.is_loaded() && deps.is_loaded())
}

fn model(
    server: &AssetServer,
    files: &Assets<Gltf>,
    handle: &Handle<Gltf>,
) -> Result<Option<Model>, ModelError> {
    if !ready(server, handle)? {
        return Ok(None);
    }
    let file = files.get(handle).ok_or(ModelError::Failed)?;
    let scene = file
        .default_scene
        .as_ref()
        .or_else(|| file.scenes.first())
        .ok_or(ModelError::MissingScene)?;
    if !ready(server, scene)? {
        return Ok(None);
    }
    file.skins.first().ok_or(ModelError::MissingSkin)?;
    let clip = |name: &str| {
        file.named_animations
            .get(name)
            .cloned()
            .ok_or(ModelError::MissingClip)
    };
    Ok(Some((scene.clone(), [clip("Idle")?, clip("Walk")?])))
}

fn resolve(
    mut commands: Commands,
    walk: Res<OnFoot>,
    loading: Query<&Loading>,
    server: Res<AssetServer>,
    files: Res<Assets<Gltf>>,
    clip_files: Res<Assets<AnimationClip>>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
) {
    let Ok(load) = loading.get(walk.figure) else {
        return;
    };
    let (scene, animations) = match model(&server, &files, &load.file) {
        Ok(None) => return,
        Err(error) => return Loading::retry(&mut commands, &server, &walk, load.fallback, error),
        Ok(Some(model)) => model,
    };
    let lengths_s = [&animations[0], &animations[1]]
        .map(|clip| clip_files.get(clip).map_or(1., AnimationClip::duration));
    let (graph, clips) = AnimationGraph::from_clips(animations);
    let scale = if load.fallback { ADULT_SCALE } else { 1. };
    commands.entity(walk.figure).remove::<Loading>();
    commands.spawn((
        ChildOf(walk.figure),
        WorldAssetRoot(scene),
        Transform::from_scale(Vec3::splat(scale)),
        Visibility::default(),
        PendingRig {
            graph: graphs.add(graph),
            clips: [clips[0], clips[1]],
            lengths_s,
            fallback: load.fallback,
        },
    ));
}

#[derive(Component)]
struct Gait {
    clips: [AnimationNodeIndex; 2],
    lengths_s: [f32; 2],
    cycle_m: f32,
    walked_m: f32,
    phase: f32,
    weight: f32,
    idle_s: f32,
}

fn bind(
    mut commands: Commands,
    walk: Res<OnFoot>,
    server: Res<AssetServer>,
    spawner: Res<WorldInstanceSpawner>,
    roots: Query<(Entity, &WorldInstance, &PendingRig)>,
    players: Query<(), With<AnimationPlayer>>,
    skins: Query<(), With<SkinnedMesh>>,
) {
    for (root, instance, rig) in &roots {
        if !spawner.instance_is_ready(**instance) {
            continue;
        }
        let mut player = None;
        let mut skinned = false;
        for entity in spawner.iter_instance_entities(**instance) {
            if players.contains(entity) {
                player = Some(entity);
            }
            if skins.contains(entity) {
                commands
                    .entity(entity)
                    .insert((FigureSkin, Pickable::IGNORE));
                skinned = true;
            }
        }
        let Some(player) = player.filter(|_| skinned) else {
            commands.entity(root).despawn();
            Loading::retry(
                &mut commands,
                &server,
                &walk,
                rig.fallback,
                ModelError::MissingSkin,
            );
            continue;
        };
        commands.entity(root).remove::<PendingRig>();
        commands.entity(player).insert((
            AnimationGraphHandle(rig.graph.clone()),
            Gait {
                clips: rig.clips,
                lengths_s: rig.lengths_s,
                cycle_m: if rig.fallback {
                    ADULT_CYCLE_M
                } else {
                    FIGURE_CYCLE_M
                },
                walked_m: 0.,
                phase: 0.,
                weight: 0.,
                idle_s: 0.,
            },
        ));
    }
}

fn animate(
    walk: Res<OnFoot>,
    time: Res<Time<Real>>,
    mut players: Query<(&mut AnimationPlayer, &mut Gait)>,
) {
    for (mut player, mut gait) in &mut players {
        if walk.active {
            let dt = time.delta_secs().min(0.25);
            let distance = walk.walker.walked_m - gait.walked_m;
            gait.phase = gt_anim::advance_phase(gait.phase, gait.cycle_m, [distance, 0.], [1., 0.]);
            gait.walked_m = walk.walker.walked_m;
            gait.idle_s = (gait.idle_s + dt) % gait.lengths_s[0];
            let blend = if walk.moving { dt } else { -dt };
            gait.weight = (gait.weight + blend / BLEND_S).clamp(0., 1.);
        }
        let [idle, step] = gait.clips;
        player
            .play(idle)
            .repeat()
            .pause()
            .set_seek_time(gait.idle_s)
            .set_weight(1. - gait.weight);
        player
            .play(step)
            .repeat()
            .pause()
            .set_seek_time(gait.phase * gait.lengths_s[1])
            .set_weight(gait.weight);
    }
}

#[derive(Component)]
#[require(ThrowsPeopleShadow)]
pub(super) struct FigureSkin;

// The sun keeps its own lists of casters. Leave those and ViewVisibility alone.
fn hide_in_first_person(
    walk: Res<OnFoot>,
    skins: Query<Entity, With<FigureSkin>>,
    mut cameras: Query<&mut VisibleEntities, With<gt_camera::OrbitCamera>>,
) {
    if !walk.eye.hides_figure() {
        return;
    }
    for mut camera in &mut cameras {
        let meshes = camera.get_mut(std::any::TypeId::of::<Mesh3d>());
        for skin in &skins {
            if let Ok(index) = meshes.binary_search(&skin) {
                meshes.remove(index);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::home::people_shadow::assert_throws_a_peoples_shadow;

    #[test]
    fn a_skin_of_the_figure_on_foot_throws_a_peoples_shadow() {
        let mut world = World::new();

        let skin = world.spawn(FigureSkin).id();

        assert_throws_a_peoples_shadow(&world, skin);
    }
}
