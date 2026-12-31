use super::{
    OnFoot, OnFootSystems,
    climb::ClimbPose,
    jump::{JumpShow, Jumped},
    roll::{RollShow, Rolled},
    walker::{Posture, WalkRules, Walker, direction_of},
    walking,
};
use bevy::{
    animation::{RepeatAnimation, graph::AnimationNodeIndex},
    asset::io::{AssetSourceBuilder, file::FileAssetReader},
    camera::visibility::{VisibilitySystems, VisibleEntities},
    gltf::Gltf,
    mesh::skinning::SkinnedMesh,
    prelude::*,
    world_serialization::{WorldAsset, WorldAssetRoot, WorldInstance, WorldInstanceSpawner},
};

use crate::home::people_shadow::ThrowsPeopleShadow;

const MOVES: &str = "figures://m04-moves.glb";
#[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
mod motion_file;
#[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
mod surveyor;
#[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
const TIDEWARDEN: &str = "walk-trial://Tidewarden-Bevy.glb";
const WALK_RUN: &str = "figures://m04-walk-run.glb";
const NATURAL_WALK: &str = "figures://m04-natural-walk.glb";
const ADULT: &str = "models/residents/rock-city-adult.glb";
/// Makes the city's adult, 1.705 m in its file, as tall as the figure, 1.74 m.
const ADULT_SCALE: f32 = 1.74 / 1.705;
/// The ground covered by the two steps of one walk clip, by which the feet stand still.
pub(super) const FIGURE_CYCLE_M: f32 = 1.35;
/// The same for the run clip, which is in step with the walk: one phase drives both.
const RUN_CYCLE_M: f32 = 4.49;
const ADULT_CYCLE_M: f32 = 0.75;
/// The same for the crouched walk, also in step with the walk.
const CROUCH_CYCLE_M: f32 = 1.30;
/// The ground covered by one crawl clip, as its game and the film that was chosen show it: 0.7 m/s.
pub(super) const CRAWL_CYCLE_M: f32 = 0.933;
/// The legs go on more slowly in a running jump, by this share of the run.
const CADENCE_IN_THE_AIR: f32 = 0.6;
/// How long standing and walking take to change into each other.
const BLEND_S: f32 = 0.15;
/// How long the figure takes to crouch and to stand up.
const LOWER_S: f32 = 0.25;
/// How long it takes to lie down and to get up. No clip shows that yet.
const LIE_S: f32 = 0.35;

pub(super) fn register_source(app: &mut App) {
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    register_tidewarden(app);
    if let Some(dir) = super::place_of("AETHERFALL_FIGURES_DIR", "figures", "figures") {
        register_figures(app, dir);
    }
}

pub(super) fn register_figures(app: &mut App, dir: std::path::PathBuf) {
    // A failed primary can still need m04's complete scene in this same
    // asset server. Keep that path independent of the motion-only request.
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    app.register_asset_source(
        "walk-motion",
        super::model_files::source(dir.clone(), "m04-moves.glb", motion_file::strip_visuals),
    );
    app.register_asset_source(
        "figures",
        AssetSourceBuilder::new(move || Box::new(FileAssetReader::new(&dir))),
    );
}

#[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
pub(super) fn register_tidewarden(app: &mut App) {
    if let Some(dir) = tidewarden_folder() {
        app.register_asset_source(
            "walk-trial",
            AssetSourceBuilder::new(move || Box::new(FileAssetReader::new(&dir))),
        );
    }
}

pub(super) fn add(app: &mut App) {
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    surveyor::register(app);
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    if let Ok(code) = std::env::var("AETHERFALL_WALKER") {
        app.insert_resource(WalkerSkin(code));
    }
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

/// The files that can stand for the walker, the best first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Figure {
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    Tidewarden,
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    Resident(usize),
    Moves,
    WalkRun,
    NaturalWalk,
    Adult,
}

impl Figure {
    fn file(self) -> &'static str {
        match self {
            #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
            Self::Tidewarden => TIDEWARDEN,
            #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
            Self::Resident(i) => &RESIDENTS[i].file,
            Self::Moves => MOVES,
            Self::WalkRun => WALK_RUN,
            Self::NaturalWalk => NATURAL_WALK,
            Self::Adult => ADULT,
        }
    }

    /// The one to try where this one cannot be used.
    fn stand_in(self) -> Option<Self> {
        match self {
            #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
            Self::Tidewarden | Self::Resident(_) => Some(Self::Moves),
            Self::Moves => Some(Self::WalkRun),
            Self::WalkRun => Some(Self::NaturalWalk),
            Self::NaturalWalk => Some(Self::Adult),
            Self::Adult => None,
        }
    }

    /// Only these files' run is known to be in step with their walk.
    fn has_run(self) -> bool {
        self.has_every_move() || self == Self::WalkRun
    }

    fn has_every_move(self) -> bool {
        self == Self::Moves || self.uses_motion_source()
    }

    fn uses_motion_source(self) -> bool {
        #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
        {
            matches!(self, Self::Tidewarden | Self::Resident(_))
        }
        #[cfg(not(all(feature = "walk-ragdoll", not(target_arch = "wasm32"))))]
        {
            false
        }
    }

    fn walk_cycle_m(self) -> f32 {
        match self {
            #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
            Self::Tidewarden | Self::Resident(_) => FIGURE_CYCLE_M,
            Self::Moves | Self::WalkRun | Self::NaturalWalk => FIGURE_CYCLE_M,
            Self::Adult => ADULT_CYCLE_M,
        }
    }

    fn scale(self) -> f32 {
        match self {
            #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
            Self::Tidewarden => 1.84,
            #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
            Self::Resident(i) => RESIDENTS[i].scale,
            Self::Moves | Self::WalkRun | Self::NaturalWalk => 1.,
            Self::Adult => ADULT_SCALE,
        }
    }
}

/// Optional registered adult code. A choice only takes effect on entry,
/// leaving the currently bound player and all street walkers untouched.
#[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
#[derive(Resource)]
pub(super) struct WalkerSkin(pub String);

#[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
struct Resident {
    code: String,
    file: String,
    scale: f32,
}

/// A named adult can wear the same motion set without changing the resident
/// scene or its crowd. Keep the existing player clearance height.
#[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
static RESIDENTS: std::sync::LazyLock<Vec<Resident>> = std::sync::LazyLock::new(|| {
    use crate::home::walkers::figures::{Kind, ResidentRules};
    ResidentRules::as_written()
        .figures
        .into_iter()
        .filter(|f| matches!(f.kind, Kind::Woman | Kind::Man))
        .map(|f| Resident {
            file: format!("models/residents/{}.glb", f.file),
            code: f.file,
            scale: 1.74 / f.height_m,
        })
        .collect()
});

#[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
fn resident(code: &str) -> Option<Figure> {
    if code == "m04" {
        return Some(Figure::Moves);
    }
    RESIDENTS
        .iter()
        .position(|f| f.code == code)
        .map(Figure::Resident)
}

/// One thing for each clip that moves the figure.
#[derive(Clone, Copy)]
struct Clips<T> {
    idle: T,
    walk: T,
    run: Option<T>,
    crouched: Option<Low<T>>,
    lying: Option<Low<T>>,
    roll: Option<Rolled<T>>,
    jump: Option<Jumped<T>>,
    climb: Option<T>,
}

/// Resting and getting on, of somebody who is not upright.
#[derive(Clone, Copy)]
struct Low<T> {
    idle: T,
    walk: T,
}

impl<T> Low<T> {
    fn map<U>(self, mut change: impl FnMut(T) -> U) -> Low<U> {
        Low {
            idle: change(self.idle),
            walk: change(self.walk),
        }
    }
}

impl<T> Clips<T> {
    fn map<U>(self, mut change: impl FnMut(T) -> U) -> Clips<U> {
        Clips {
            idle: change(self.idle),
            walk: change(self.walk),
            run: self.run.map(&mut change),
            crouched: self.crouched.map(|low| low.map(&mut change)),
            lying: self.lying.map(|low| low.map(&mut change)),
            roll: self.roll.map(|roll| roll.map(&mut change)),
            jump: self.jump.map(|jump| jump.map(&mut change)),
            climb: self.climb.map(change),
        }
    }
}

#[derive(Component)]
struct Loading {
    file: Handle<Gltf>,
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    motion: Option<Handle<Gltf>>,
    figure: Figure,
}

impl Loading {
    fn of(server: &AssetServer, figure: Figure) -> Self {
        Self {
            file: server.load(figure.file()),
            #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
            motion: figure
                .uses_motion_source()
                .then(|| server.load(motion_file::PATH)),
            figure,
        }
    }

    fn retry(
        commands: &mut Commands,
        server: &AssetServer,
        walk: &OnFoot,
        failed: Figure,
        error: ModelError,
    ) {
        let file = failed.file();
        match failed.stand_in() {
            Some(next) => {
                let instead = next.file();
                warn!("Walk could not use {file} ({error:?}). Using {instead}.");
                commands.entity(walk.figure).insert(Self::of(server, next));
            }
            None => {
                error!("Walk could not load {file} either ({error:?}).");
                commands.entity(walk.figure).remove::<Self>();
            }
        }
    }
}

#[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
pub(super) fn tidewarden_folder() -> Option<std::path::PathBuf> {
    super::place_of("AETHERFALL_RAGDOLL_DIR", "figures", "figures")
        .filter(|dir| dir.join("Tidewarden-Bevy.glb").is_file())
}

fn request(
    mut commands: Commands,
    server: Res<AssetServer>,
    walk: Res<OnFoot>,
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))] selected: Option<
        Res<WalkerSkin>,
    >,
) {
    if walk.is_added() {
        let figure = Figure::Moves;
        #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
        let figure = selected
            .map(|code| resident(&code.0).unwrap_or(Figure::Moves))
            .unwrap_or_else(|| {
                if tidewarden_folder().is_some() {
                    Figure::Tidewarden
                } else {
                    figure
                }
            });
        commands
            .entity(walk.figure)
            .insert(Loading::of(&server, figure));
    }
}

#[derive(Component)]
struct PendingRig {
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    motion: Option<super::ragdoll::MotionSource>,
    graph: Handle<AnimationGraph>,
    clips: Clips<AnimationNodeIndex>,
    lengths_s: Clips<f32>,
    figure: Figure,
}

#[derive(Debug)]
enum ModelError {
    Failed,
    MissingScene,
    MissingSkin,
    MissingClip,
}

type Model = (Handle<WorldAsset>, Clips<Handle<AnimationClip>>);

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
    loading: &Loading,
) -> Result<Option<Model>, ModelError> {
    if !ready(server, &loading.file)? {
        return Ok(None);
    }
    let file = files.get(&loading.file).ok_or(ModelError::Failed)?;
    let scene = file
        .default_scene
        .as_ref()
        .or_else(|| file.scenes.first())
        .ok_or(ModelError::MissingScene)?;
    if !ready(server, scene)? {
        return Ok(None);
    }
    file.skins.first().ok_or(ModelError::MissingSkin)?;
    // A fitted mesh and its movements are independent. Shared tracks
    // use the same metre cadence and contact times on each player.
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    let file = if let Some(source) = &loading.motion {
        if !ready(server, source)? {
            return Ok(None);
        }
        files.get(source).ok_or(ModelError::Failed)?
    } else {
        file
    };
    let clip = |name: &str| {
        file.named_animations
            .get(name)
            .cloned()
            .ok_or(ModelError::MissingClip)
    };
    let has_every_move = loading.figure.has_every_move();
    let low = |idle, walk| {
        has_every_move
            .then(|| {
                Ok::<_, ModelError>(Low {
                    idle: clip(idle)?,
                    walk: clip(walk)?,
                })
            })
            .transpose()
    };
    let clips = Clips {
        idle: clip("Idle")?,
        walk: clip("Walk")?,
        run: loading.figure.has_run().then(|| clip("Run")).transpose()?,
        crouched: low("CrouchIdle", "CrouchWalk")?,
        lying: low("Lie", "Crawl")?,
        roll: has_every_move
            .then(|| {
                Ok::<_, ModelError>(Rolled {
                    tumble: clip("Roll")?,
                    rise: clip("RollUp")?,
                })
            })
            .transpose()?,
        jump: has_every_move
            .then(|| {
                Ok::<_, ModelError>(Jumped {
                    air: clip("JumpAir")?,
                    run: clip("RunAir")?,
                    land: clip("JumpLand")?,
                })
            })
            .transpose()?,
        // The sealed thirteen-clip pack still supplies all of its original moves.
        climb: file
            .named_animations
            .get("ClimbUp")
            .filter(|_| has_every_move)
            .cloned(),
    };
    Ok(Some((scene.clone(), clips)))
}

#[derive(bevy::ecs::system::SystemParam)]
struct RigFiles<'w> {
    files: Res<'w, Assets<Gltf>>,
    clips: Res<'w, Assets<AnimationClip>>,
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    nodes: Option<Res<'w, Assets<bevy::gltf::GltfNode>>>,
}

fn resolve(
    mut commands: Commands,
    walk: Res<OnFoot>,
    loading: Query<&Loading>,
    server: Res<AssetServer>,
    assets: RigFiles,
    mut graphs: ResMut<Assets<AnimationGraph>>,
) {
    let Ok(load) = loading.get(walk.figure) else {
        return;
    };
    let (scene, mut animations) = match model(&server, &assets.files, load) {
        Ok(None) => return,
        Err(error) => return Loading::retry(&mut commands, &server, &walk, load.figure, error),
        Ok(Some(model)) => model,
    };
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    let motion = if let Some(source) = &load.motion {
        let Some(reference) = assets
            .files
            .get(source)
            .zip(assets.nodes.as_deref())
            .and_then(|(file, nodes)| super::ragdoll::MotionSource::read(file, nodes))
        else {
            return Loading::retry(
                &mut commands,
                &server,
                &walk,
                load.figure,
                ModelError::MissingSkin,
            );
        };
        Some(reference)
    } else {
        None
    };
    let clip_files = &assets.clips;
    animations.climb = animations.climb.filter(|clip| {
        clip_files
            .get(clip)
            .is_some_and(|clip| (clip.duration() - 2. / 3.).abs() < 0.001)
    });
    let lengths_s = animations
        .clone()
        .map(|clip| clip_files.get(&clip).map_or(1., AnimationClip::duration));
    let mut graph = AnimationGraph::new();
    let root = graph.root;
    let clips = animations.map(|clip| graph.add_clip(clip, 1., root));
    commands.entity(walk.figure).remove::<Loading>();
    commands.spawn((
        ChildOf(walk.figure),
        WorldAssetRoot(scene),
        Transform::from_scale(Vec3::splat(load.figure.scale())),
        Visibility::default(),
        PendingRig {
            #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
            motion,
            graph: graphs.add(graph),
            clips,
            lengths_s,
            figure: load.figure,
        },
    ));
}

/// How much of the run shows at this real speed: none at the walk's pace, all at the run's.
fn run_share(speed_m_s: f32, rules: &WalkRules) -> f32 {
    let t = ((speed_m_s - rules.walk_m_s) / (rules.run_m_s - rules.walk_m_s)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

#[derive(Component)]
pub(super) struct Gait {
    clips: Clips<AnimationNodeIndex>,
    lengths_s: Clips<f32>,
    walk_cycle_m: f32,
    walked_m: f32,
    phase: f32,
    /// 0 standing, 1 on the move.
    weight: f32,
    /// 0 the walk clip, 1 the run clip.
    running: f32,
    /// 0 upright, 1 crouched.
    lowered: f32,
    /// 0 on the feet, 1 lying.
    lain: f32,
    idle_s: f32,
    roll: RollShow,
    jump: JumpShow,
    climb: ClimbPose,
}

impl Gait {
    /// The sound of a foot taking weight follows the same cycle as the picture.
    pub(super) fn stride(&self) -> (f32, f32) {
        (self.phase, self.running)
    }

    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    pub(super) fn contact_phase(&self) -> super::ragdoll::ContactPhase {
        super::ragdoll::ContactPhase {
            idle: self.weights().idle,
            jump: 1. - self.jump.leaves(),
            phase: self.phase,
            moving: self.weight,
            prone: self.lain * self.on_foot(),
            crouch: self.lowered * (1. - self.lain) * self.on_foot(),
        }
    }

    fn new(clips: Clips<AnimationNodeIndex>, lengths_s: Clips<f32>, walk_cycle_m: f32) -> Self {
        Self {
            clips,
            lengths_s,
            walk_cycle_m,
            walked_m: 0.,
            phase: 0.,
            weight: 0.,
            running: 0.,
            lowered: 0.,
            lain: 0.,
            idle_s: 0.,
            roll: RollShow::default(),
            jump: JumpShow::default(),
            climb: ClimbPose::default(),
        }
    }

    /// The ground that the two steps cover as they are blended now.
    fn cycle_m(&self) -> f32 {
        self.walk_cycle_m
            .lerp(RUN_CYCLE_M, self.running)
            .lerp(CROUCH_CYCLE_M, self.lowered)
            .lerp(CRAWL_CYCLE_M, self.lain)
    }

    /// How much a roll, which lies over a jump, and that jump leave to the other clips.
    fn on_foot(&self) -> f32 {
        self.roll.leaves() * self.jump.leaves() * self.climb.leaves()
    }

    /// How much of each clip shows. Together they are 1.
    fn weights(&self) -> Clips<f32> {
        let shown = self.on_foot();
        let (on_foot, lying) = (shown * (1. - self.lain), shown * self.lain);
        let (upright, low) = (on_foot * (1. - self.lowered), on_foot * self.lowered);
        let moving = self.weight;
        let share = |of: f32| Low {
            idle: (1. - moving) * of,
            walk: moving * of,
        };
        let free = self.climb.leaves();
        let mut jump = self.jump.weights().map(|of| of * self.roll.leaves() * free);
        jump.air += self.climb.air;
        jump.land += self.climb.land;
        Clips {
            idle: (1. - moving) * upright,
            walk: moving * upright * (1. - self.running),
            run: Some(moving * upright * self.running),
            crouched: Some(share(low)),
            lying: Some(share(lying)),
            roll: Some(self.roll.weights().map(|of| of * free)),
            jump: Some(jump),
            climb: Some(self.climb.up),
        }
    }

    fn show_on(&self, player: &mut AnimationPlayer) {
        let (clips, lengths_s, weights) = (self.clips, self.lengths_s, self.weights());
        hold_clip(
            player,
            clips.idle,
            self.idle_s % lengths_s.idle,
            weights.idle,
        );
        let low = [
            clips.crouched.zip(lengths_s.crouched).zip(weights.crouched),
            clips.lying.zip(lengths_s.lying).zip(weights.lying),
        ];
        for pair in low {
            let Some(((clip, length_s), weight)) = pair else {
                continue;
            };
            let idle_at = self.idle_s % length_s.idle;
            hold_clip(player, clip.idle, idle_at, weight.idle);
        }
        let mut go = |clip, length_s, weight| {
            hold_clip(player, clip, self.phase * length_s, weight);
        };
        go(clips.walk, lengths_s.walk, weights.walk);
        if let Some(((clip, length_s), weight)) = clips.run.zip(lengths_s.run).zip(weights.run) {
            go(clip, length_s, weight);
        }
        for ((clip, length_s), weight) in low.into_iter().flatten() {
            go(clip.walk, length_s.walk, weight.walk);
        }
        let roll = clips.roll.zip(lengths_s.roll).zip(weights.roll);
        if let Some(((clip, lengths_s), weight)) = roll {
            let at_s = self.roll.moments(lengths_s);
            hold_played_once(player, clip.tumble, at_s.tumble, weight.tumble);
            hold_played_once(player, clip.rise, at_s.rise, weight.rise);
        }
        let jump = clips.jump.zip(lengths_s.jump).zip(weights.jump);
        if let Some(((clip, lengths_s), weight)) = jump {
            let mut at_s = self.jump.moments(lengths_s);
            // The same air and landing clips may already be playing for
            // a new jump. Give each motion its share of the seek time too.
            if self.climb.air > 0. {
                at_s.tumble = at_s
                    .tumble
                    .lerp(lengths_s.air.min(0.55), self.climb.air / weight.air);
            }
            if self.climb.land > 0. {
                at_s.rise = at_s.rise.lerp(
                    self.climb.landing_s.min(lengths_s.land),
                    self.climb.land / weight.land,
                );
            }
            hold_played_once(player, clip.air, at_s.tumble, weight.air);
            hold_clip(player, clip.run, self.phase * lengths_s.run, weight.run);
            hold_played_once(player, clip.land, at_s.rise, weight.land);
        }
        if let Some(((clip, length_s), weight)) =
            clips.climb.zip(lengths_s.climb).zip(weights.climb)
        {
            hold_played_once(player, clip, self.climb.phase * length_s, weight);
        }
    }

    fn advance(&mut self, walker: &Walker, moving: bool, rules: &WalkRules, seconds: f32) {
        // The three climb weights can leave one rounding bit at contact.
        // Prepare the held direction while its pose is still hidden. The
        // landing then fades directly into that gait, without a second
        // idle-to-walk transition accelerating the blend halfway through.
        let is_hidden = self.on_foot() == 0. || self.climb.leaves() <= f32::EPSILON;
        match walker.posture {
            Posture::Climbing(climb) if self.clips.climb.is_some() => {
                self.climb = climb.pose(rules)
            }
            _ => self.climb.melt_away(seconds),
        }
        self.show_roll(walker, moving, rules, seconds);
        self.show_jump(walker, moving, rules, seconds);
        // Below a roll the other clips wait. Once it is over they are at once as the walker is now,
        // where the roll still hides them. So they are below a jump and after it.
        let blended_s = match walker.posture {
            Posture::Rolling(_) if self.clips.roll.is_some() => 0.,
            _ if is_hidden => BLEND_S.max(LOWER_S).max(LIE_S),
            _ => seconds,
        };
        self.blend(walker, moving, rules, blended_s);
        let distance = walker.walked_m - self.walked_m;
        // A crawl or the short step back to a climb's takeoff keeps its facing.
        let ahead = walker.velocity_m_s.dot(direction_of(walker.facing));
        let share = match walker.posture {
            Posture::InTheAir(_) => CADENCE_IN_THE_AIR,
            Posture::Lying(_) | Posture::Climbing(_) if ahead < 0. => -1.,
            Posture::Lying(_)
            | Posture::Standing
            | Posture::Crouched
            | Posture::Rolling(_)
            | Posture::Climbing(_) => 1.,
        };
        let along = distance * share;
        self.phase = gt_anim::advance_phase(self.phase, self.cycle_m(), [along, 0.], [1., 0.]);
        self.walked_m = walker.walked_m;
        self.idle_s += seconds;
    }

    fn show_roll(&mut self, walker: &Walker, moving: bool, rules: &WalkRules, seconds: f32) {
        let Some(lengths_s) = self.lengths_s.roll else {
            return;
        };
        match walker.posture {
            Posture::Rolling(roll) => self.roll.tumble(roll.share(&rules.roll), seconds),
            Posture::Standing if !moving => self.roll.get_up(lengths_s.rise, seconds),
            Posture::Standing
            | Posture::Crouched
            | Posture::Lying(_)
            | Posture::InTheAir(_)
            | Posture::Climbing(_) => {
                self.roll.go_on(lengths_s.rise, seconds);
            }
        }
    }

    fn show_jump(&mut self, walker: &Walker, moving: bool, rules: &WalkRules, seconds: f32) {
        let Some(lengths_s) = self.lengths_s.jump else {
            return;
        };
        // A live pair of legs will absorb the measured impact. Playing the
        // authored deep squat as well would double the travel on a small hop.
        #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
        if walker.balance.ready && walker.posture == Posture::Standing {
            self.jump.go_on(seconds);
            return;
        }
        match walker.posture {
            Posture::InTheAir(jump) => {
                let running = run_share(walker.velocity_m_s.length(), rules);
                let share = jump.flown_s() / lengths_s.air;
                self.jump.fly(share, running, BLEND_S, seconds);
            }
            Posture::Standing if !moving => self.jump.land(seconds),
            Posture::Standing
            | Posture::Crouched
            | Posture::Lying(_)
            | Posture::Rolling(_)
            | Posture::Climbing(_) => {
                self.jump.go_on(seconds);
            }
        }
    }

    fn blend(&mut self, walker: &Walker, moving: bool, rules: &WalkRules, seconds: f32) {
        let step = seconds / BLEND_S;
        if moving && self.clips.run.is_some() {
            let wanted = run_share(walker.velocity_m_s.length(), rules);
            self.running += (wanted - self.running).clamp(-step, step);
        } else if self.weight == 0. {
            self.running = 0.;
        }
        if self.clips.crouched.is_some() {
            // Down to the ground and up from it the figure goes through the crouch.
            let is_low = matches!(walker.posture, Posture::Crouched | Posture::Lying(_));
            let wanted = f32::from(is_low);
            let step = seconds / LOWER_S;
            self.lowered += (wanted - self.lowered).clamp(-step, step);
        }
        if self.clips.lying.is_some() {
            let wanted = f32::from(matches!(walker.posture, Posture::Lying(_)));
            let step = seconds / LIE_S;
            self.lain += (wanted - self.lain).clamp(-step, step);
        }
        let blend = if moving { step } else { -step };
        self.weight = (self.weight + blend).clamp(0., 1.);
    }
}

fn bind(
    mut commands: Commands,
    mut walk: ResMut<OnFoot>,
    server: Res<AssetServer>,
    spawner: Res<WorldInstanceSpawner>,
    roots: Query<(Entity, &WorldInstance, &PendingRig)>,
    members: Query<(Has<AnimationPlayer>, Has<SkinnedMesh>)>,
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))] joints: Query<(
        &Name,
        &Transform,
        &ChildOf,
    )>,
) {
    for (root, instance, rig) in &roots {
        if !spawner.instance_is_ready(**instance) {
            continue;
        }
        let mut player = None;
        let mut skinned = false;
        for entity in spawner.iter_instance_entities(**instance) {
            let Ok((animates, has_skin)) = members.get(entity) else {
                continue;
            };
            if animates {
                player = Some(entity);
            }
            if has_skin {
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
                rig.figure,
                ModelError::MissingSkin,
            );
            continue;
        };
        let run = match rig.clips.run {
            Some(_) => "with the run",
            None => "without a run, so the walk clip runs too",
        };
        let crouch = match rig.clips.crouched {
            Some(_) => "with the crouch, the rolls, the crawl and the jump",
            None => "without a crouch, rolls, a crawl and a jump, so it stays upright",
        };
        info!("Walk figure: {}, {run}, {crouch}", rig.figure.file());
        #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
        if rig.figure.has_every_move() {
            let bones = spawner.iter_instance_entities(**instance);
            if let Some(skin) = super::ragdoll::Skin::bind(
                bones,
                &joints,
                rig.figure.scale(),
                rig.figure == Figure::Tidewarden,
            ) {
                if let Some(source) = &rig.motion {
                    let motion = source.attach(&mut commands, player, &skin);
                    commands.entity(walk.figure).insert(motion);
                    info!("Walk figure: shared m04 motion");
                }
                walk.walker.balance.reach = skin.arm_reach();
                commands.entity(walk.figure).insert(skin);
                walk.walker.balance.ready = true;
                info!("Walk figure: active ragdoll ready");
            } else if rig.figure.uses_motion_source() {
                commands.entity(root).despawn();
                Loading::retry(
                    &mut commands,
                    &server,
                    &walk,
                    rig.figure,
                    ModelError::MissingSkin,
                );
                continue;
            } else {
                warn!("Walk figure: no matching physical rig. Keeping ordinary landings.");
            }
        }
        walk.walker.has_climb = rig.clips.climb.is_some();
        if walk.walker.has_climb {
            info!("Walk figure: ClimbUp ready");
        }
        commands.entity(root).remove::<PendingRig>();
        let gait = Gait::new(rig.clips, rig.lengths_s, rig.figure.walk_cycle_m());
        commands
            .entity(player)
            .insert((AnimationGraphHandle(rig.graph.clone()), gait));
    }
}

/// Shows one moment of a clip that is played once. It never goes round to its first pose.
fn hold_played_once(
    player: &mut AnimationPlayer,
    clip: AnimationNodeIndex,
    at_s: f32,
    weight: f32,
) {
    player
        .play(clip)
        .set_repeat(RepeatAnimation::Never)
        .pause()
        .set_seek_time(at_s)
        .set_weight(weight);
}

/// Shows one moment of a clip with this weight.
fn hold_clip(player: &mut AnimationPlayer, clip: AnimationNodeIndex, at_s: f32, weight: f32) {
    player
        .play(clip)
        .repeat()
        .pause()
        .set_seek_time(at_s)
        .set_weight(weight);
}

fn animate(
    walk: Res<OnFoot>,
    time: Res<Time<Real>>,
    mut players: Query<(&mut AnimationPlayer, &mut Gait)>,
) {
    for (mut player, mut gait) in &mut players {
        if walk.active {
            let seconds = time.delta_secs().min(0.25);
            gait.advance(&walk.walker, walk.moving, &walk.rules, seconds);
        }
        gait.show_on(&mut player);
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
pub(super) mod tests {
    use gt_collision::{RollDirection, SolidMesh};

    use super::{
        super::{crawl::room_to_lie, jump::Jump, roll::Roll},
        *,
    };
    use crate::home::people_shadow::assert_throws_a_peoples_shadow;

    #[test]
    fn a_skin_of_the_figure_on_foot_throws_a_peoples_shadow() {
        let mut world = World::new();

        let skin = world.spawn(FigureSkin).id();

        assert_throws_a_peoples_shadow(&world, skin);
    }

    /// A gait after a second of pictures at this real speed, with or without a run clip.
    fn gait_at(speed_m_s: f32, run: Option<AnimationNodeIndex>) -> Gait {
        let clips = Clips {
            idle: default(),
            walk: default(),
            run,
            crouched: None,
            lying: None,
            roll: None,
            jump: None,
            climb: None,
        };
        let lengths_s = clips.map(|_| 1.);
        let mut gait = Gait::new(clips, lengths_s, FIGURE_CYCLE_M);
        let walker = Walker {
            velocity_m_s: Vec2::X * speed_m_s,
            ..default()
        };
        for _ in 0..20 {
            gait.advance(&walker, true, &WalkRules::trial(), 0.05);
        }
        gait
    }

    #[test]
    fn a_crouch_takes_the_place_of_the_upright_clips_and_goes_back() {
        let crouched = Some(Low {
            idle: AnimationNodeIndex::default(),
            walk: default(),
        });
        let clips = Clips {
            idle: default(),
            walk: default(),
            run: Some(default()),
            crouched,
            lying: None,
            roll: None,
            jump: None,
            climb: None,
        };
        let mut gait = Gait::new(clips, clips.map(|_| 1.), FIGURE_CYCLE_M);
        let mut shown_after = |posture, speed_m_s| {
            let walker = Walker {
                velocity_m_s: Vec2::X * speed_m_s,
                posture,
                ..default()
            };
            for _ in 0..20 {
                gait.advance(&walker, speed_m_s > 0., &WalkRules::trial(), 0.05);
                let Clips {
                    idle,
                    walk,
                    run: Some(run),
                    crouched: Some(low),
                    ..
                } = gait.weights()
                else {
                    panic!("every clip has a weight");
                };
                let all = idle + walk + run + low.idle + low.walk;
                assert!((all - 1.).abs() < 1e-5, "{all}");
            }
            let weights = gait.weights();
            let low = weights.crouched.unwrap();
            (
                [weights.idle, weights.walk, low.idle, low.walk],
                gait.cycle_m(),
            )
        };
        let low_walk = shown_after(Posture::Crouched, 1.);
        assert_eq!(low_walk, ([0., 0., 0., 1.], CROUCH_CYCLE_M));
        assert_eq!(shown_after(Posture::Crouched, 0.).0, [0., 0., 1., 0.]);
        shown_after(Posture::Standing, 4.5);
        assert_eq!(shown_after(Posture::Crouched, 1.).0, [0., 0., 0., 1.]);
        let upright = shown_after(Posture::Standing, 1.4);
        assert_eq!(upright, ([0., 1., 0., 0.], FIGURE_CYCLE_M));
    }

    /// Every clip on a node of its own.
    fn whole_gait() -> Gait {
        let mut graph = AnimationGraph::new();
        let root = graph.root;
        let mut node = || graph.add_clip(default(), 1., root);
        let clips = Clips {
            idle: node(),
            walk: node(),
            run: Some(node()),
            crouched: Some(Low {
                idle: node(),
                walk: node(),
            }),
            lying: Some(Low {
                idle: node(),
                walk: node(),
            }),
            roll: Some(Rolled {
                tumble: node(),
                rise: node(),
            }),
            jump: Some(Jumped {
                air: node(),
                run: node(),
                land: node(),
            }),
            climb: Some(node()),
        };
        let lengths_s = Clips {
            roll: Some(Rolled {
                tumble: 0.76,
                rise: 0.44,
            }),
            jump: Some(Jumped {
                air: 2.5,
                run: 0.933,
                land: 0.7,
            }),
            ..clips.map(|_| 1.)
        };
        Gait::new(clips, lengths_s, FIGURE_CYCLE_M)
    }

    #[test]
    fn a_climb_plays_once_then_shows_flight_before_the_landing() {
        use super::super::tests::climb;
        let on = climb::rail();
        let rules = WalkRules::in_metres();
        let mut walker = climb::ready();
        let mut gait = whole_gait();
        gait.lengths_s.climb = Some(2. / 3.);
        let mut player = AnimationPlayer::default();
        let clip = gait.clips.climb.unwrap();
        let jump = gait.clips.jump.unwrap();
        let (mut hand, mut flight, mut land) = (false, false, false);
        climb::space(&mut walker, &on);
        for _ in 0..120 {
            climb::advance(&mut walker, &on, 1. / 60.);
            gait.advance(&walker, false, &rules, 1. / 60.);
            gait.show_on(&mut player);
            let sum: f32 = player
                .playing_animations()
                .map(|(_, clip)| clip.weight())
                .sum();
            assert!((sum - 1.).abs() < 1e-5, "{sum}");
            let up = player.animation(clip).unwrap();
            assert!(up.is_paused());
            assert_eq!(up.repeat_mode(), RepeatAnimation::Never);
            let landing = player.animation(jump.land).unwrap();
            if let Posture::Climbing(path) = walker.posture {
                let u = path.phase();
                if (0.25..0.70).contains(&u) {
                    hand = true;
                    assert_eq!(up.weight(), 1.);
                    assert!((up.seek_time() - u * 2. / 3.).abs() < 1e-5);
                }
                if player.animation(jump.air).unwrap().weight() > 0.9 {
                    assert!(u >= 0.95);
                    flight = true;
                }
                if landing.weight() > 0. {
                    assert!(flight && walker.feet.y.abs() < 0.01);
                    land = true;
                }
            }
        }
        assert!(hand && flight && land);
        assert_eq!(player.animation(clip).unwrap().weight(), 0.);
    }

    #[test]
    fn rails_final_holding_forward_blends_into_the_first_walking_step() {
        use super::super::{
            roll::MELT_S,
            tests::climb,
            walker::{ANY_VELOCITY, Steering},
        };
        let rules = WalkRules::in_metres();
        let forward = Steering {
            forward: 1.,
            ..default()
        };
        for depth in [0.07, 3.] {
            let on = climb::stone(&climb::obstacle(1., depth, 0.));
            for rate in [20_u16, 60, 144] {
                let dt = 1. / f32::from(rate);
                let mut walker = climb::ready();
                let mut gait = whole_gait();
                let mut player = AnimationPlayer::default();
                let jump = gait.clips.jump.unwrap();
                let clips = [
                    gait.clips.climb.unwrap(),
                    jump.air,
                    jump.land,
                    gait.clips.walk,
                    gait.clips.idle,
                ];
                climb::space(&mut walker, &on);
                let mut last = [0.; 5];
                let mut walking_s = 0.;
                for _ in 0..3 * rate {
                    let before = walker.feet;
                    let walked = walker.walked_m;
                    walker.follow_keys(forward, 0., &on, &rules);
                    let way = walker.pace(forward, 0., ANY_VELOCITY, &rules, dt);
                    walker.step(&on, way, &rules, dt);
                    gait.advance(&walker, walker.walked_m > walked, &rules, dt);
                    gait.show_on(&mut player);
                    let total: f32 = player
                        .playing_animations()
                        .map(|(_, clip)| clip.weight())
                        .sum();
                    assert!((total - 1.).abs() < 1e-5);
                    let weights = clips.map(|node| player.animation(node).unwrap().weight());
                    if walker.posture == Posture::Standing {
                        assert!(walker.feet.z < before.z, "control on the first step");
                        if walking_s == 0. {
                            assert!(last[0] + last[1] + last[2] > 0.99);
                        }
                        for (a, b) in last.into_iter().zip(weights) {
                            assert!(
                                (a - b).abs() <= dt / MELT_S + 1e-5,
                                "{depth} m at {rate} Hz: {last:?} to {weights:?}"
                            );
                        }
                        walking_s += dt;
                        if walking_s > MELT_S + dt {
                            assert_eq!(&weights[..3], &[0.; 3]);
                            break;
                        }
                    }
                    last = weights;
                }
                assert!(walking_s > MELT_S, "{walker:?}");
            }
        }
    }

    /// Walk up until stone stops the body, release the key, then press Space.
    /// Exercise the actual gait, including phase wrap, during the alignment.
    pub(in super::super) fn climb_from_a_stop(
        on: &super::super::stone::Stone,
        start: Vec3,
        direction: Vec2,
        rules: &WalkRules,
        rate: u16,
    ) -> Walker {
        use super::super::walker::{ANY_VELOCITY, Steering, yaw_of};
        let yaw = yaw_of(direction);
        let dt = 1. / f32::from(rate);
        let mut walker = Walker {
            feet: start,
            facing: yaw,
            has_climb: true,
            ..default()
        };
        let mut gait = whole_gait();
        let step = |keys, walker: &mut Walker, gait: &mut Gait| {
            let before = walker.walked_m;
            walker.follow_keys(keys, yaw, on, rules);
            let way = walker.pace(keys, yaw, ANY_VELOCITY, rules, dt);
            walker.step(on, way, rules, dt);
            gait.advance(walker, walker.walked_m > before, rules, dt);
        };
        for _ in 0..rate {
            step(
                Steering {
                    forward: 1.,
                    ..default()
                },
                &mut walker,
                &mut gait,
            );
        }
        let stopped = walker.feet;
        assert!(
            rules.scale.real(stopped.distance(start)) > 0.10,
            "{walker:?}"
        );
        assert!(
            walker.velocity_m_s.length() < 0.01,
            "did not meet the rail: {walker:?}"
        );
        step(Steering::default(), &mut walker, &mut gait);
        assert!(walker.feet.distance(stopped) < 0.005);
        let mut retreat_m = 0.;
        let mut forward_m = 0.;
        for frame in 0..rate * 3 {
            let (before, phase) = (walker.feet, gait.phase);
            step(
                Steering {
                    jumps: frame == 0,
                    ..default()
                },
                &mut walker,
                &mut gait,
            );
            if frame == 0 {
                assert!(
                    matches!(walker.posture, Posture::Climbing(_)),
                    "at contact: {walker:?}"
                );
            }
            let moved = rules.scale.real((walker.feet - before).xz().dot(direction));
            let phase_step = (gait.phase - phase + 0.5).rem_euclid(1.) - 0.5;
            if moved < -0.0001 {
                assert!(
                    phase_step < 0.,
                    "back {moved:.4} m with forward gait {phase_step:.5} at {rate} Hz"
                );
                retreat_m -= moved;
            } else if moved > 0.0001 {
                assert!(
                    phase_step > 0.,
                    "forward {moved:.4} m with gait {phase_step:.5} at {rate} Hz"
                );
                forward_m += moved;
            }
            if walker.posture == Posture::Standing {
                break;
            }
        }
        assert!(
            (0.15..0.55).contains(&retreat_m),
            "{retreat_m} m of retreat"
        );
        assert!(
            forward_m > 1.6 && walker.posture == Posture::Standing,
            "{walker:?}"
        );
        println!(
            "Contact start at {rate} Hz, backed {retreat_m:.3} m and crossed {forward_m:.3} m"
        );
        walker
    }

    #[test]
    fn rails_repair_a_contact_start_steps_back_with_the_gait() {
        let on = super::super::tests::climb::rail();
        let rules = WalkRules::in_metres();
        for rate in [20, 60, 144] {
            let end = climb_from_a_stop(&on, Vec3::ZERO, Vec2::NEG_Y, &rules, rate);
            assert!(end.feet.z < -1.60 && end.feet.y.abs() < 0.01);
        }
    }

    fn stopped_roll() -> Posture {
        let mut roll = Roll::new(RollDirection::Forward, 0.);
        roll.advance(&default(), Vec2::ZERO, &WalkRules::trial().roll, 0.3);
        Posture::Rolling(roll)
    }

    #[test]
    fn a_roll_hides_the_other_clips_and_all_together_are_one() {
        let (mut gait, mut player) = (whole_gait(), AnimationPlayer::default());
        let (rules, picture) = (WalkRules::trial(), 1. / 60.);
        let all = |player: &AnimationPlayer| -> f32 {
            player
                .playing_animations()
                .map(|(_, clip)| clip.weight())
                .sum()
        };
        let mut show = |posture, pictures| {
            let walker = Walker {
                posture,
                ..default()
            };
            for _ in 0..pictures {
                gait.advance(&walker, false, &rules, picture);
                gait.show_on(&mut player);
                assert!((all(&player) - 1.).abs() < 1e-5);
            }
            let roll = gait.clips.roll.unwrap();
            let tumble = player.animation(roll.tumble).unwrap();
            assert_eq!(tumble.repeat_mode(), RepeatAnimation::Never);
            assert!(tumble.is_paused());
            let rise = player.animation(roll.rise).unwrap();
            (tumble.weight(), tumble.seek_time(), rise.weight())
        };
        assert_eq!(show(Posture::Standing, 5), (0., 0., 0.));
        let (tumble, at_s, rise) = show(stopped_roll(), 10);
        assert_eq!((tumble, rise), (1., 0.));
        assert!((at_s - 0.6 * 0.76).abs() < 1e-3, "{at_s}");
        let (_, held_s, _) = show(Posture::Standing, 3);
        assert_eq!(held_s, at_s, "it holds the pose that it was stopped in");
        assert_eq!(show(Posture::Standing, 40), (0., at_s, 0.));
    }

    #[test]
    fn a_jump_shows_the_legs_of_its_pace_and_only_the_one_on_the_spot_lands_in_the_knees() {
        let rules = WalkRules::trial();
        for (pace_m_s, running) in [(0., 0.), (4.5, 1.)] {
            let (mut gait, mut player) = (whole_gait(), AnimationPlayer::default());
            let mut walker = Walker {
                velocity_m_s: Vec2::NEG_Y * pace_m_s,
                ..default()
            };
            let mut show = |posture, pictures| {
                walker.posture = posture;
                for _ in 0..pictures {
                    walker.walked_m += pace_m_s / 60.;
                    gait.advance(&walker, pace_m_s > 0., &rules, 1. / 60.);
                    gait.show_on(&mut player);
                    let clips = player.playing_animations();
                    let all: f32 = clips.map(|(_, clip)| clip.weight()).sum();
                    assert!((all - 1.).abs() < 1e-5, "{all}");
                }
                (gait.weights().jump.unwrap(), gait.phase)
            };
            let (_, before) = show(Posture::Standing, 20);
            let jump = Jump::new(Vec3::ZERO, Vec2::NEG_Y * pace_m_s, Vec2::ZERO, &rules);
            let (weights, after) = show(Posture::InTheAir(jump), 30);
            assert_eq!(
                (weights.air, weights.run, weights.land),
                (1. - running, running, 0.)
            );
            let steps = pace_m_s * 0.5 / RUN_CYCLE_M * CADENCE_IN_THE_AIR;
            assert!(
                ((after - before).rem_euclid(1.) - steps).abs() < 0.01,
                "{before} {after}"
            );
            let (weights, _) = show(Posture::Standing, 9);
            assert_eq!(weights.land > 0.9, pace_m_s == 0., "{}", weights.land);
            let (weights, _) = show(Posture::Standing, 60);
            assert_eq!((weights.air, weights.run, weights.land), (0., 0., 0.));
        }
    }

    #[test]
    fn a_jump_right_after_a_landing_on_the_move_does_not_show_the_knees() {
        let rules = WalkRules::trial();
        for pace_m_s in [1.4, 4.5] {
            for between in 1..=8 {
                let mut gait = whole_gait();
                let mut walker = Walker {
                    velocity_m_s: Vec2::NEG_Y * pace_m_s,
                    ..default()
                };
                let jump = Jump::new(Vec3::ZERO, walker.velocity_m_s, Vec2::ZERO, &rules);
                let mut show = |posture, pictures| {
                    walker.posture = posture;
                    for _ in 0..pictures {
                        let before = gait.weights().jump.unwrap();
                        gait.advance(&walker, true, &rules, 1. / 60.);
                        let jump = gait.weights().jump.unwrap();
                        assert_eq!(jump.land, 0., "{pace_m_s} m/s, {between} pictures");
                        for (now, last) in [(jump.air, before.air), (jump.run, before.run)] {
                            assert!((now - last).abs() < 0.15, "{last} {now}");
                        }
                    }
                };
                show(Posture::Standing, 20);
                show(Posture::InTheAir(jump), 44);
                show(Posture::Standing, between);
                show(Posture::InTheAir(jump), 44);
            }
        }
    }

    #[test]
    fn whoever_stays_low_after_a_roll_is_crouched_before_the_roll_has_melted() {
        let (mut gait, rules) = (whole_gait(), WalkRules::trial());
        let mut advance = |posture, pictures| {
            let walker = Walker {
                posture,
                ..default()
            };
            for _ in 0..pictures {
                gait.advance(&walker, false, &rules, 1. / 60.);
            }
            gait.lowered
        };
        assert_eq!(advance(stopped_roll(), 10), 0.);
        assert_eq!(advance(Posture::Crouched, 1), 1.);
    }

    fn lying() -> Posture {
        let p = |x, z| Vec3::new(x, 0., z);
        let ground = SolidMesh::new(&[[p(-9., -9.), p(9., -9.), p(0., 9.)]]).unwrap();
        let room = room_to_lie(Vec3::ZERO, 0., &ground, &WalkRules::in_metres());
        Posture::Lying(room.unwrap())
    }

    #[test]
    fn a_figure_lies_down_through_the_crouch_and_gets_up_through_it() {
        let (mut gait, rules) = (whole_gait(), WalkRules::trial());
        let mut shown_after = |posture, ahead_m_s: f32, pictures| {
            let walker = Walker {
                velocity_m_s: Vec2::NEG_Y * ahead_m_s,
                posture,
                ..default()
            };
            for _ in 0..pictures {
                gait.advance(&walker, ahead_m_s != 0., &rules, 0.05);
            }
            let weights = gait.weights();
            let (low, lying) = (weights.crouched.unwrap(), weights.lying.unwrap());
            let all = weights.idle + weights.walk + weights.run.unwrap();
            let all = all + low.idle + low.walk + lying.idle + lying.walk;
            assert!((all - 1.).abs() < 1e-5, "{all}");
            ([weights.idle, lying.idle, lying.walk], gait.cycle_m())
        };
        shown_after(Posture::Standing, 0., 20);
        let ([standing, lain, _], _) = shown_after(lying(), 0., 4);
        assert!(
            standing < 0.1 && (0.5..0.6).contains(&lain),
            "{standing} {lain}"
        );
        assert_eq!(shown_after(lying(), 0., 20).0, [0., 1., 0.]);
        assert_eq!(shown_after(lying(), 0.7, 20), ([0., 0., 1.], CRAWL_CYCLE_M));
        assert_eq!(shown_after(Posture::Standing, 0., 20).0, [1., 0., 0.]);
    }

    #[test]
    fn heels_first_the_crawl_runs_backwards() {
        let mut gait = whole_gait();
        let mut walker = Walker {
            velocity_m_s: Vec2::Y * 0.7,
            posture: lying(),
            ..default()
        };
        gait.advance(&walker, true, &WalkRules::trial(), 1.);
        walker.walked_m = CRAWL_CYCLE_M / 4.;
        gait.advance(&walker, true, &WalkRules::trial(), 0.1);
        assert!((gait.phase - 0.75).abs() < 1e-5, "{}", gait.phase);
    }

    #[test]
    fn a_figure_without_the_clips_crouches_upright() {
        let mut gait = gait_at(1., None);
        let walker = Walker {
            posture: Posture::Crouched,
            ..default()
        };
        gait.advance(&walker, true, &WalkRules::trial(), 1.);
        assert_eq!(gait.lowered, 0.);
    }

    #[test]
    fn the_run_shows_by_the_real_speed() {
        let at = |speed| {
            let gait = gait_at(speed, Some(default()));
            (gait.running, gait.cycle_m())
        };
        assert_eq!(at(1.4), (0., FIGURE_CYCLE_M));
        let (share, cycle_m) = at(3.);
        assert!((share - 0.524).abs() < 0.001, "{share}");
        assert!((cycle_m - 2.996).abs() < 0.005, "{cycle_m}");
        let (share, cycle_m) = at(4.5);
        assert_eq!(share, 1.);
        assert!((cycle_m - RUN_CYCLE_M).abs() < 1e-5, "{cycle_m}");
    }

    #[test]
    fn where_the_file_with_the_run_is_missing_the_walk_clip_runs() {
        assert_eq!(Figure::Moves.stand_in(), Some(Figure::WalkRun));
        assert_eq!(Figure::WalkRun.stand_in(), Some(Figure::NaturalWalk));
        assert_eq!(Figure::NaturalWalk.stand_in(), Some(Figure::Adult));
        assert_eq!(Figure::Adult.stand_in(), None);
        assert!(!Figure::NaturalWalk.has_run() && !Figure::Adult.has_run());
        let gait = gait_at(4.5, None);
        assert_eq!((gait.running, gait.cycle_m()), (0., FIGURE_CYCLE_M));
    }
}
