//! Detailed residents live below the same roots as the distant, instanced figures. Each is the
//! model of its own figure, at its own size and in its own clothes. Only the walk clock drives the
//! poses. Switching detail never resets a stride.
//!
//! A person's skin wears their figure's cloth material and their outfit as its `MeshTag` before it
//! shows; a dog keeps the surface of its model.

use std::{f32::consts::PI, fmt};

use bevy::{
    animation::graph::AnimationNodeIndex,
    asset::LoadState,
    camera::{
        primitives::{Frustum, Sphere},
        visibility::VisibilityClass,
    },
    ecs::{query::QueryData, system::SystemParam},
    gltf::Gltf,
    mesh::{MeshTag, skinning::SkinnedMesh},
    pbr::SpecializedMaterialPipelineCache,
    prelude::*,
    render::{
        Extract, ExtractSchedule, MainWorld, RenderApp, render_resource::PipelineCache,
        sync_world::MainEntity, view::RetainedViewEntity,
    },
    shape::ViewFrustum,
    world_serialization::{WorldAsset, WorldAssetRoot, WorldInstance, WorldInstanceSpawner},
};
use gt_anim::{RigCandidate, RigRange, select_rigs};
use gt_settings::ReduceMotion;

use super::{
    AppState, HomeGame, HomeScene, HomeSystems, WalkClock, WalkerAssets,
    clothes::{ClothesRules, FigureClothes, Outfit},
    figure_scale,
    figures::{Figure, FigureRange, Kind, ResidentRules},
    life::{
        Activity, Foot, GET_UP_S, GETS_OFF_PIECE_S, GETS_ON_PIECE_S, Gait, HALT_LASTS, LifeState,
        PIECE_S, Role, SET_OFF_LASTS, SIT_DOWN_S, Side, TURN_ROUND_S, Talk, TurnClip, Walker,
        playground::OnPiece,
    },
};
use crate::home::{
    art::resident_cloth::{self, ClothMaterial, ClothUnavailable},
    people_shadow::ThrowsPeopleShadow,
};

/// The most people and dogs drawn as detailed residents, the nearest ones first. The city has more:
/// from far enough away the farthest stay simple figures. A test holds them to 40 real metres in
/// nine views: the opening one, four over the square and four on it.
const MAX_RIGS: usize = 80;
/// How far round the middle of somebody the picture is asked for them, in their own heights: far
/// enough for their shadow, so that it does not go while its thrower is just outside.
const LOOKED_ROUND_HEIGHTS: f32 = 2.0;
// A talk clip's direction is the companion's side; a step's or a turn's is the walker's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Clip {
    Idle,
    Walk,
    Play,
    TalkLeft,
    ListenLeft,
    TalkRight,
    ListenRight,
    SetOffLeft,
    SetOffRight,
    HaltLeft,
    HaltRight,
    QuarterLeft,
    QuarterRight,
    HalfLeft,
    HalfRight,
    /// Half round to the left while stepping back to the seat of a bench.
    TurnRound,
    OnBench(BenchClip, Fit),
    OnPiece(PieceClip),
    /// `Idle` held at its start, under whatever is mixed in: it breaks no seam.
    Rest,
}

/// From standing before a seat to standing there again. The feet stay where they are, and all that
/// is played on the seat begins and ends in one pose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BenchClip {
    SitDown,
    Sit,
    ListenLeft,
    ListenRight,
    TalkLeft,
    TalkRight,
    StandUp,
}

/// A child from standing before a seat to standing there again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PieceClip {
    GetOn,
    Ride,
    GetOff,
}

/// Whom a clip on a bench is made for. A seat is as high for everybody, so the tall bend their knees
/// more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fit {
    Short,
    Middle,
    Tall,
}

/// What dogs play too.
const LOOPS: [Clip; 4] = [Clip::Rest, Clip::Idle, Clip::Walk, Clip::Play];
/// What people play on their feet besides.
const PEOPLES_CLIPS: [Clip; 12] = [
    Clip::TalkLeft,
    Clip::ListenLeft,
    Clip::TalkRight,
    Clip::ListenRight,
    Clip::SetOffLeft,
    Clip::SetOffRight,
    Clip::HaltLeft,
    Clip::HaltRight,
    Clip::QuarterLeft,
    Clip::QuarterRight,
    Clip::HalfLeft,
    Clip::HalfRight,
];

impl Clip {
    /// Its name in the model files.
    pub fn name(self) -> String {
        let name = match self {
            Self::Idle | Self::Rest => "Idle",
            Self::Walk => "Walk",
            Self::Play => "Play",
            Self::TalkLeft => "WalkTalkL",
            Self::ListenLeft => "WalkListenL",
            Self::TalkRight => "WalkTalkR",
            Self::ListenRight => "WalkListenR",
            Self::SetOffLeft => "GoL",
            Self::SetOffRight => "GoR",
            Self::HaltLeft => "StopL",
            Self::HaltRight => "StopR",
            Self::QuarterLeft => "TurnL90",
            Self::QuarterRight => "TurnR90",
            Self::HalfLeft => "TurnL180",
            Self::HalfRight => "TurnR180",
            Self::TurnRound => "TurnRound",
            Self::OnBench(clip, fit) => return format!("{}.{}", clip.name(), fit.name()),
            Self::OnPiece(clip) => clip.name(),
        };
        name.to_owned()
    }

    /// Those that `figure` plays.
    fn all_of(figure: &Figure) -> Vec<Self> {
        let mut clips = LOOPS.to_vec();
        if figure.kind != Kind::Dog {
            clips.extend(PEOPLES_CLIPS);
        }
        if figure.kind == Kind::Child {
            clips.extend(PieceClip::ALL.map(Self::OnPiece));
        }
        if figure.sits_on_benches() {
            clips.push(Self::TurnRound);
            for fit in Fit::ALL {
                clips.extend(BenchClip::ALL.map(|clip| Self::OnBench(clip, fit)));
            }
        }
        clips
    }
}

impl PieceClip {
    const ALL: [Self; 3] = [Self::GetOn, Self::Ride, Self::GetOff];

    /// The children's own clips, made for a low bench.
    fn name(self) -> &'static str {
        match self {
            Self::GetOn => "BenchUp",
            Self::Ride => "BenchSit",
            Self::GetOff => "BenchDown",
        }
    }
}

impl BenchClip {
    const ALL: [Self; 7] = [
        Self::SitDown,
        Self::Sit,
        Self::ListenLeft,
        Self::ListenRight,
        Self::TalkLeft,
        Self::TalkRight,
        Self::StandUp,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::SitDown => "SitDown",
            Self::Sit => "Sit",
            Self::ListenLeft => "SitListenL",
            Self::ListenRight => "SitListenR",
            Self::TalkLeft => "SitTalkL",
            Self::TalkRight => "SitTalkR",
            Self::StandUp => "StandUp",
        }
    }
}

impl Fit {
    const ALL: [Self; 3] = [Self::Short, Self::Middle, Self::Tall];

    fn name(self) -> &'static str {
        match self {
            Self::Short => "160",
            Self::Middle => "189",
            Self::Tall => "230",
        }
    }

    /// How tall the person is whom its clips fit, in real metres.
    fn height_m(self) -> f32 {
        match self {
            Self::Short => 1.60,
            Self::Middle => 1.887,
            Self::Tall => 2.30,
        }
    }
}

/// How long the loops that every figure has last, in seconds.
const IDLE_S: f32 = 3.0;
const PLAY_S: f32 = 2.5;
/// How long the children's loop on a seat lasts.
const RIDE_S: f32 = 6.0;
/// In every clip of people's steps, a cycle of the walk lasts this long.
const CYCLE_S: f32 = 1.0;
/// The strides in one loop of talk, a second each.
const TALK_CYCLES: f32 = 4.0;
/// The time over which a loop of standing or talk comes and goes.
const EASE_S: f32 = 0.5;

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
    Loading {
        gltf: Handle<Gltf>,
        wardrobe: Option<Wardrobe>,
    },
    Ready(Model),
    Failed,
}

/// What dresses a person's figure close by. A dog has none.
struct Wardrobe {
    clothes: FigureClothes,
    mask: Handle<Image>,
    /// The figure's one cloth, made from its model's surface when its first skin is bound.
    cloth: Option<Handle<ClothMaterial>>,
}

struct Model {
    /// The figure's file, to name it when it cannot be drawn.
    file: String,
    scene: Handle<WorldAsset>,
    graph: Handle<AnimationGraph>,
    /// Its clips with their places in `graph`. `Clip::Rest` has one of its own beside that of `Idle`.
    clips: Vec<(Clip, AnimationNodeIndex)>,
    wardrobe: Option<Wardrobe>,
}

pub(in crate::home) fn pending(world: &World) -> bool {
    world.get_resource::<Models>().is_some_and(|models| {
        models.spawning
            || models
                .files
                .iter()
                .any(|file| matches!(file, File::Loading { .. }))
    })
}

fn request(
    mut commands: Commands,
    server: Res<AssetServer>,
    residents: Res<ResidentRules>,
    clothes: Res<ClothesRules>,
) {
    let files = residents
        .figures
        .iter()
        .enumerate()
        .map(|(index, figure)| File::Loading {
            gltf: server.load(format!("models/residents/{}.glb", figure.file)),
            wardrobe: clothes.of(index).map(|clothes| Wardrobe {
                clothes: clothes.clone(),
                mask: resident_cloth::load_mask(&server, &figure.file),
                cloth: None,
            }),
        });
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
        let File::Loading {
            gltf: handle,
            wardrobe,
        } = slot
        else {
            continue;
        };
        let mask = wardrobe
            .as_ref()
            .map(|wardrobe| server.load_state(wardrobe.mask.id()));
        match mask {
            Some(LoadState::Failed(_)) => {
                error!("Home resident {name} has no clothing mask, keeping the simple figure");
                *slot = File::Failed;
                continue;
            }
            Some(LoadState::Loaded) | None => {}
            Some(_) => continue,
        }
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
                Some(model) => File::Ready(Model {
                    wardrobe: wardrobe.take(),
                    ..model
                }),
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
        let clips = Clip::all_of(figure);
        let animations = clips
            .iter()
            .map(|clip| file.named_animations.get(clip.name().as_str()).cloned())
            .collect::<Option<Vec<_>>>()?;
        let (graph, nodes) = AnimationGraph::from_clips(animations);
        Some(Self {
            file: figure.file.clone(),
            scene,
            graph: graphs.add(graph),
            clips: clips.into_iter().zip(nodes).collect(),
            wardrobe: None,
        })
    }

    fn node(&self, clip: Clip) -> AnimationNodeIndex {
        let found = self.clips.iter().find(|(listed, _)| *listed == clip);
        let (_, node) = found.expect("a figure plays only the clips it was loaded with");
        *node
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
        self.cycles = (self.cycles + travel_m / walker.cycle_m) % TALK_CYCLES;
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

/// A clip held at one of its seconds, and its share of the figure.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Played {
    pub clip: Clip,
    pub seconds: f32,
    pub share: f32,
}

/// The two clips a figure shows, with shares that make one. `height_m` is how tall it is drawn, in
/// real metres, `cycles` the stride of a walker whose figure follows its way, and `seconds` the time
/// in its loop of standing.
pub(super) fn pose(
    role: Role,
    height_m: f32,
    state: &LifeState,
    cycles: f32,
    seconds: f32,
    reduced: bool,
) -> [Played; 2] {
    match state.gait {
        Gait::Stands { for_s, left_s } => {
            let (clip, at_s) = standing(state.activity, seconds, reduced);
            over_rest(clip, at_s, eased(for_s, left_s))
        }
        Gait::Turns { angle, done } => turning(angle, done),
        Gait::TurnsToSit { angle, done } if angle > 0.0 => {
            over_rest(Clip::TurnRound, done * TURN_ROUND_S, (angle / PI).min(1.0))
        }
        Gait::TurnsToSit { angle, done } => turning(angle, done),
        Gait::SitsDown { .. } | Gait::Sits { .. } if reduced => {
            on_the_bench(BenchClip::Sit, 0.0, height_m)
        }
        Gait::GetsUp { .. } if reduced => alone(Clip::Rest, 0.0),
        Gait::SitsDown { done } => on_the_bench(BenchClip::SitDown, done * SIT_DOWN_S, height_m),
        Gait::Sits { done } => on_the_bench(seated_clip(state), done * PIECE_S, height_m),
        Gait::GetsUp { done } => on_the_bench(BenchClip::StandUp, done * GET_UP_S, height_m),
        Gait::OnPiece(on_piece) => riding(on_piece, reduced),
        Gait::SetsOff { first, done } => {
            let clip = match first {
                Foot::Left => Clip::SetOffLeft,
                Foot::Right => Clip::SetOffRight,
            };
            alone(clip, done * SET_OFF_LASTS * CYCLE_S)
        }
        Gait::Halts { first, done } => {
            let clip = match first {
                Foot::Left => Clip::HaltLeft,
                Foot::Right => Clip::HaltRight,
            };
            alone(clip, done * HALT_LASTS * CYCLE_S)
        }
        Gait::Walks {
            cycles,
            for_s,
            left_s,
        } => walking(
            talk_clip(role, state, reduced),
            cycles,
            eased(for_s, left_s),
        ),
        Gait::OnPaws { strides, share } => {
            over_rest(Clip::Walk, (cycles + strides).rem_euclid(CYCLE_S), share)
        }
        Gait::Follows => {
            let (clip, at_s) = following(role, state, cycles, seconds, reduced);
            alone(clip, at_s)
        }
    }
}

fn over_rest(clip: Clip, seconds: f32, share: f32) -> [Played; 2] {
    let shown = Played {
        clip,
        seconds,
        share,
    };
    let rest = Played {
        clip: Clip::Rest,
        seconds: 0.0,
        share: 1.0 - share,
    };
    [shown, rest]
}

fn alone(clip: Clip, seconds: f32) -> [Played; 2] {
    over_rest(clip, seconds, 1.0)
}

/// The share of a loop that has played `for_s` and has `left_s` to go.
fn eased(for_s: f32, left_s: f32) -> f32 {
    (for_s.min(left_s) / EASE_S).clamp(0.0, 1.0)
}

fn turning(angle: f32, done: f32) -> [Played; 2] {
    let turn = TurnClip::for_angle(angle);
    let clip = match (turn, angle > 0.0) {
        (TurnClip::Quarter, true) => Clip::QuarterLeft,
        (TurnClip::Quarter, false) => Clip::QuarterRight,
        (TurnClip::Half, true) => Clip::HalfLeft,
        (TurnClip::Half, false) => Clip::HalfRight,
    };
    let share = (angle.abs() / turn.angle()).min(1.0);
    over_rest(clip, done * turn.lasts_s(), share)
}

fn riding(on_piece: OnPiece, reduced: bool) -> [Played; 2] {
    let (clip, seconds) = match on_piece {
        OnPiece::GetsOn { done } => (PieceClip::GetOn, done * GETS_ON_PIECE_S),
        OnPiece::Rides { .. } if reduced => (PieceClip::Ride, 0.0),
        OnPiece::Rides { for_s } => (PieceClip::Ride, for_s % RIDE_S),
        OnPiece::GetsOff { done } => (PieceClip::GetOff, done * GETS_OFF_PIECE_S),
    };
    alone(Clip::OnPiece(clip), seconds)
}

/// What somebody does for a piece of their visit to a bench. Talking turns them to their companion.
fn seated_clip(state: &LifeState) -> BenchClip {
    match (state.talk, state.side) {
        (Talk::Speaker, Side::Left) => BenchClip::TalkRight,
        (Talk::Speaker, _) => BenchClip::TalkLeft,
        (Talk::Listener, Side::Left) => BenchClip::ListenRight,
        (Talk::Listener, _) => BenchClip::ListenLeft,
        (Talk::Silent, _) => BenchClip::Sit,
    }
}

/// `clip` for somebody `height_m` tall in real metres: the two fits next to them, mixed evenly in
/// 1 / height, as the clips are made for.
fn on_the_bench(clip: BenchClip, seconds: f32, height_m: f32) -> [Played; 2] {
    let fits = if height_m < Fit::Middle.height_m() {
        [Fit::Short, Fit::Middle]
    } else {
        [Fit::Middle, Fit::Tall]
    };
    let [shorter, taller] = fits.map(|fit| fit.height_m().recip());
    let share = ((shorter - height_m.recip()) / (shorter - taller)).clamp(0.0, 1.0);
    let [one, other] = fits.map(|fit| Clip::OnBench(clip, fit));
    [(one, 1.0 - share), (other, share)].map(|(clip, share)| Played {
        clip,
        seconds,
        share,
    })
}

/// The walk, with `talk` mixed over it by its share.
fn walking(talk: Option<Clip>, cycles: f32, share: f32) -> [Played; 2] {
    let stride = cycles.fract();
    let Some(talk) = talk else {
        return alone(Clip::Walk, stride);
    };
    let talking = Played {
        clip: talk,
        seconds: cycles % TALK_CYCLES,
        share,
    };
    let walk = Played {
        clip: Clip::Walk,
        seconds: stride,
        share: 1.0 - share,
    };
    [talking, walk]
}

/// The walk with talk for somebody who has a word to say or hear.
fn talk_clip(role: Role, state: &LifeState, reduced: bool) -> Option<Clip> {
    // Talking turns the arms to a side, where a companion abreast is.
    if role == Role::Dog || reduced || state.is_beside {
        return None;
    }
    match (state.talk, state.side) {
        (Talk::Speaker, Side::Left) => Some(Clip::TalkRight),
        (Talk::Speaker, _) => Some(Clip::TalkLeft),
        (Talk::Listener, Side::Left) => Some(Clip::ListenRight),
        (Talk::Listener, _) => Some(Clip::ListenLeft),
        (Talk::Silent, _) => None,
    }
}

fn standing(activity: Activity, seconds: f32, reduced: bool) -> (Clip, f32) {
    if reduced {
        return (Clip::Idle, 0.0);
    }
    if matches!(activity, Activity::Play | Activity::Greet) {
        (Clip::Play, seconds % PLAY_S)
    } else {
        (Clip::Idle, seconds % IDLE_S)
    }
}

/// What a figure shows whose stride follows the way it covers.
fn following(
    role: Role,
    state: &LifeState,
    cycles: f32,
    seconds: f32,
    reduced: bool,
) -> (Clip, f32) {
    if state.speed_mps <= 0.0 {
        return standing(state.activity, seconds, reduced);
    }
    match talk_clip(role, state, reduced) {
        Some(clip) => (clip, cycles),
        None => (Clip::Walk, cycles.fract()),
    }
}

/// Holds `player` on the clips of `played`, each still at its second and with its share. One without
/// a share does not play.
fn hold(player: &mut AnimationPlayer, model: &Model, played: [Played; 2]) {
    let wanted = played.map(|one| (one.share > 0.0).then_some(model.node(one.clip)));
    // The previous pose plays at most two clips. Remove an outgoing clip
    // directly, without allocating a list at every transition.
    loop {
        let unwanted = player
            .playing_animations()
            .map(|(&node, _)| node)
            .find(|&node| !wanted.contains(&Some(node)));
        let Some(node) = unwanted else { break };
        player.stop(node);
    }
    for (one, node) in played.into_iter().zip(wanted) {
        if let Some(node) = node {
            player
                .play(node)
                .repeat()
                .set_weight(one.share)
                .pause()
                .set_seek_time(one.seconds);
        }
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

/// Why an instance cannot be drawn.
#[derive(Debug)]
enum Unbindable {
    NoPlayerOrSkin,
    NoSurface,
    SeveralSurfaces,
}

impl fmt::Display for Unbindable {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::NoPlayerOrSkin => "has no player or skin",
            Self::NoSurface => "has no surface to make its cloth of",
            Self::SeveralSurfaces => "has skins of different surfaces, which one cloth cannot wear",
        })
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
    outfit: &'static Outfit,
    actor: &'static mut Actor,
}

#[derive(SystemParam)]
struct Instances<'w, 's> {
    fallback: Res<'w, WalkerAssets>,
    roots: Query<'w, 's, &'static WorldInstance>,
    spawner: Res<'w, WorldInstanceSpawner>,
    skins: Query<'w, 's, Option<&'static MeshMaterial3d<StandardMaterial>>, With<SkinnedMesh>>,
    waiting: Query<'w, 's, &'static AwaitDraw>,
    players: Query<'w, 's, &'static mut AnimationPlayer>,
    surfaces: Res<'w, Assets<StandardMaterial>>,
    cloths: ResMut<'w, Assets<ClothMaterial>>,
}

impl Instances<'_, '_> {
    /// Wait for this particular instance, keeping the distant mesh until its skin can draw.
    fn bind(
        &mut self,
        commands: &mut Commands,
        rig: &mut Rig,
        model: &mut Model,
        outfit: Outfit,
    ) -> Result<(), Unbindable> {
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
            return Err(Unbindable::NoPlayerOrSkin);
        }
        if let Some(wardrobe) = &mut model.wardrobe {
            self.dress(commands, &skinned, wardrobe, outfit)?;
        }
        commands
            .entity(rig.root)
            .insert((Visibility::Inherited, AwaitDraw(skinned)));
        Ok(())
    }

    /// Puts the figure's cloth on `skins` in place of the model's surface, worn as `outfit`.
    fn dress(
        &mut self,
        commands: &mut Commands,
        skins: &[Entity],
        wardrobe: &mut Wardrobe,
        outfit: Outfit,
    ) -> Result<(), Unbindable> {
        let cloth = match &wardrobe.cloth {
            Some(cloth) => cloth.clone(),
            None => {
                let cloth = self.cloth_of(skins, wardrobe)?;
                wardrobe.cloth.insert(cloth).clone()
            }
        };
        for &skin in skins {
            commands
                .entity(skin)
                .remove::<MeshMaterial3d<StandardMaterial>>()
                .insert((MeshMaterial3d(cloth.clone()), MeshTag::new(outfit.tag())));
        }
        Ok(())
    }

    /// A new cloth of the one surface that `skins` came with.
    fn cloth_of(
        &mut self,
        skins: &[Entity],
        wardrobe: &Wardrobe,
    ) -> Result<Handle<ClothMaterial>, Unbindable> {
        let came_with = skins.iter().map(|&skin| {
            let surface = self.skins.get(skin).ok().flatten();
            surface.map(|surface| surface.0.id())
        });
        let surface = self
            .surfaces
            .get(the_one_surface(came_with)?)
            .ok_or(Unbindable::NoSurface)?;
        let cloth =
            resident_cloth::cloth_material(surface, &wardrobe.clothes, wardrobe.mask.clone());
        Ok(self.cloths.add(cloth))
    }
}

/// The surface that every skin of a figure came with, as its cloth is made of one.
fn the_one_surface<S: PartialEq>(
    mut came_with: impl Iterator<Item = Option<S>>,
) -> Result<S, Unbindable> {
    let first = came_with.next().flatten().ok_or(Unbindable::NoSurface)?;
    for other in came_with {
        if other.ok_or(Unbindable::NoSurface)? != first {
            return Err(Unbindable::SeveralSurfaces);
        }
    }
    Ok(first)
}

pub(super) type HomeCamera<'w, 's> =
    Query<'w, 's, (&'static Camera, &'static GlobalTransform), (With<HomeScene>, With<Camera3d>)>;

/// The eye, and how near it somebody is drawn as their figure.
#[derive(SystemParam)]
struct Sight<'w, 's> {
    cameras: HomeCamera<'w, 's>,
    rules: Res<'w, ResidentRules>,
    cloth_lost: Option<Res<'w, ClothUnavailable>>,
    near: Local<'s, RigSelection>,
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

/// Walker IDs are small, with a gap for each area that stays empty.
/// Keep the membership mask here so the second pass has a direct lookup.
#[derive(Default)]
struct RigSelection {
    candidates: Vec<RigCandidate<u16>>,
    chosen: Vec<bool>,
}

fn rig_range(range: FigureRange) -> RigRange {
    RigRange {
        enter: range.new_m,
        keep: range.kept_m,
        // Favor existing rigs so a small camera movement rarely replaces one.
        keep_weight: 0.85,
    }
}

impl RigSelection {
    fn choose(&mut self) {
        self.chosen.fill(false);
        for id in select_rigs(&mut self.candidates, MAX_RIGS) {
            let index = usize::from(id);
            if index >= self.chosen.len() {
                self.chosen.resize(index + 1, false);
            }
            self.chosen[index] = true;
        }
    }

    fn contains(&self, id: u16) -> bool {
        self.chosen.get(usize::from(id)).copied().unwrap_or(false)
    }
}

fn show(
    mut commands: Commands,
    clock: Res<WalkClock>,
    reduced: Res<ReduceMotion>,
    mut models: ResMut<Models>,
    mut sight: Sight,
    mut residents: Query<Resident>,
    mut instances: Instances,
) {
    let models = &mut *models;
    models.spawning = false;
    let Ok((camera, eye)) = sight.cameras.single() else {
        return;
    };
    let picture = picture_of(camera, eye);
    let metre = sight.rules.metres(1.0);
    let range = rig_range(sight.rules.figure_range);
    let near = &mut *sight.near;
    for person in &residents {
        let point = person.transform.translation;
        let candidate = range.candidate(
            person.walker.id.0,
            eye.translation().distance_squared(point),
            person.actor.rig.is_some(),
        );
        let surface_can_be_drawn = person.walker.role == Role::Dog || sight.cloth_lost.is_none();
        if let Some(candidate) = candidate
            && *person.visibility != Visibility::Hidden
            && surface_can_be_drawn
            && !person.actor.failed
            && holds_some_of(&picture, point, person.walker.height_m)
        {
            near.candidates.push(candidate);
        }
    }
    near.choose();
    for person in &mut residents {
        let walker = person.walker;
        let actor = person.actor.into_inner();
        actor.advance(clock.0, person.transform.translation, walker, person.state);
        if !near.contains(walker.id.0) {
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
        let File::Ready(model) = &mut models.files[walker.figure] else {
            continue;
        };
        let turn = if walker.household.is_none() {
            actor.hall_turn
        } else {
            PI
        };
        let local =
            || Transform::from_rotation(Quat::from_rotation_y(turn)).with_scale(rig_scale(walker));
        let rig = actor.rig.get_or_insert_with(|| Rig {
            root: commands
                .spawn((
                    ChildOf(person.entity),
                    WorldAssetRoot(model.scene.clone()),
                    local(),
                    Visibility::Hidden,
                ))
                .id(),
            player: None,
        });
        if walker.household.is_none() {
            commands.entity(rig.root).insert(local());
        }
        if rig.player.is_none() {
            if let Err(fault) = instances.bind(&mut commands, rig, model, *person.outfit) {
                error!(
                    "Home resident {} {fault}, keeping the simple figure",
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
            let played = pose(
                walker.role,
                walker.height_m / metre,
                person.state,
                actor.cycles,
                clock.0 - person.state.started_s + walker.gait_offset,
                reduced.on(),
            );
            hold(&mut player, model, played);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::BTreeSet,
        io::Write,
        time::{Duration, Instant},
    };

    use bevy::{
        asset::AssetPlugin,
        camera::CameraProjection,
        gltf::GltfPlugin,
        image::{CompressedImageFormatSupport, CompressedImageFormats, ImageLoader},
        mesh::MeshPlugin,
        world_serialization::WorldSerializationPlugin,
    };

    use super::super::life::{
        StreetLife, WalkerId, city_table, crew_state, planner_residents, playground::PlayPlan,
    };
    use super::{pose as pose_at_height, *};
    use crate::home::{
        city_scale::CityScale,
        crowd::{Route, walker_altitude_m, walking_ways},
        layout::{TableLayout, builtin_table, table_orbit},
        people_shadow::assert_throws_a_peoples_shadow,
    };

    /// The pose of somebody on their feet, where their height does not count.
    fn pose(
        role: Role,
        state: &LifeState,
        cycles: f32,
        seconds: f32,
        reduced: bool,
    ) -> [Played; 2] {
        pose_at_height(role, 1.75, state, cycles, seconds, reduced)
    }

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
            alone(Clip::TalkRight, 3.25)
        );
        state.talk = Talk::Listener;
        state.side = Side::Right;
        assert_eq!(
            pose(Role::Child, &state, 3.25, 0.0, false),
            alone(Clip::ListenLeft, 3.25)
        );
        assert_eq!(
            pose(Role::Child, &state, 3.25, 0.0, true),
            alone(Clip::Walk, 0.25)
        );
        assert_eq!(
            pose(Role::Dog, &state, 3.25, 0.0, false),
            alone(Clip::Walk, 0.25)
        );
        state.is_beside = true;
        assert_eq!(
            pose(Role::Adult, &state, 3.25, 0.0, false),
            alone(Clip::Walk, 0.25)
        );
        state.speed_mps = 0.0;
        state.activity = Activity::Play;
        assert_eq!(
            pose(Role::Dog, &state, 3.25, 2.75, false),
            alone(Clip::Play, 0.25)
        );
        assert_eq!(
            pose(Role::Dog, &state, 3.25, 2.75, true),
            alone(Clip::Idle, 0.0)
        );
        // People and dogs share the lengths of their loops.
        assert_eq!(
            pose(Role::Adult, &state, 3.25, 2.75, false),
            alone(Clip::Play, 0.25)
        );
        state.activity = Activity::Stand;
        assert_eq!(
            pose(Role::Child, &state, 3.25, 3.5, false),
            alone(Clip::Idle, 0.5)
        );
    }

    #[test]
    fn standing_and_talk_come_and_go_over_the_clip_that_breaks_no_seam() {
        let mut state = crew_state(false, 0.0, 30.0, 1.4);
        state.gait = Gait::Stands {
            for_s: 0.25,
            left_s: 9.0,
        };
        let [idle, rest] = pose(Role::Adult, &state, 0.0, 1.0, false);
        assert_eq!(
            (idle.clip, idle.seconds, idle.share),
            (Clip::Idle, 1.0, 0.5)
        );
        assert_eq!(
            (rest.clip, rest.seconds, rest.share),
            (Clip::Rest, 0.0, 0.5)
        );
        state.talk = Talk::Speaker;
        state.gait = Gait::Walks {
            cycles: 5.25,
            for_s: 9.0,
            left_s: 0.125,
        };
        let [talk, walk] = pose(Role::Adult, &state, 0.0, 0.0, false);
        assert_eq!(
            (talk.clip, talk.seconds, talk.share),
            (Clip::TalkLeft, 1.25, 0.25)
        );
        assert_eq!(
            (walk.clip, walk.seconds, walk.share),
            (Clip::Walk, 0.25, 0.75)
        );
    }

    #[test]
    fn a_dog_steps_past_or_short_of_its_way_and_eases_between_walk_and_rest() {
        let mut state = crew_state(false, 0.0, 30.0, 1.4);
        for (strides, phase) in [(0.5, 0.75), (-0.5, 0.75), (1.0, 0.25)] {
            state.gait = Gait::OnPaws {
                strides,
                share: 0.25,
            };
            assert_eq!(
                pose(Role::Dog, &state, 3.25, 0.0, false),
                over_rest(Clip::Walk, phase, 0.25)
            );
        }
    }

    #[test]
    fn a_figure_is_held_on_both_clips_by_their_shares_and_on_no_other() {
        let residents = ResidentRules::as_written();
        let mut figures = residents.figures.iter();
        let sitter = figures.find(|figure| figure.sits_on_benches()).unwrap();
        let clips = Clip::all_of(sitter).into_iter().enumerate();
        let model = Model {
            file: String::new(),
            scene: Handle::default(),
            graph: Handle::default(),
            clips: clips
                .map(|(index, clip)| (clip, AnimationNodeIndex::new(index)))
                .collect(),
            wardrobe: None,
        };
        let mut player = AnimationPlayer::default();
        for played in [
            over_rest(Clip::Idle, 1.0, 0.25),
            over_rest(Clip::HalfLeft, 0.5, 0.75),
            on_the_bench(BenchClip::SitDown, 0.5, 1.75),
            on_the_bench(BenchClip::Sit, 1.5, 1.60),
            alone(Clip::Rest, 0.0),
            alone(Clip::Walk, 0.125),
        ] {
            hold(&mut player, &model, played);
            let shown = played.into_iter().filter(|one| one.share > 0.0);
            assert_eq!(player.playing_animations().count(), shown.clone().count());
            for one in shown {
                let held = player.animation(model.node(one.clip)).expect("it plays");
                assert!(held.is_paused());
                assert_eq!((held.seek_time(), held.weight()), (one.seconds, one.share));
            }
        }
    }

    #[test]
    fn a_turn_shows_the_clip_of_its_side_by_as_much_as_it_turns() {
        let mut state = crew_state(false, 0.0, 30.0, 1.4);
        for (angle, clip, share, seconds) in [
            (PI / 4.0, Clip::QuarterLeft, 0.5, 0.45),
            (-PI / 2.0, Clip::QuarterRight, 1.0, 0.45),
            (PI * 0.75, Clip::HalfLeft, 0.75, 0.75),
            (-PI, Clip::HalfRight, 1.0, 0.75),
        ] {
            state.gait = Gait::Turns { angle, done: 0.5 };
            let [turn, rest] = pose(Role::Adult, &state, 0.0, 0.0, true);
            assert_eq!(turn.clip, clip);
            assert!((turn.share - share).abs() < 1e-5, "{turn:?}");
            assert!((turn.seconds - seconds).abs() < 1e-5, "{turn:?}");
            assert_eq!(rest.clip, Clip::Rest);
        }
    }

    #[test]
    fn a_dog_needs_its_loops_a_person_the_steps_and_only_who_sits_the_clips_for_a_bench() {
        for figure in &ResidentRules::as_written().figures {
            let clips = Clip::all_of(figure);
            let names: BTreeSet<String> = clips.iter().map(|clip| clip.name()).collect();
            // `Rest` is `Idle` once more.
            assert_eq!(names.len(), clips.len() - 1, "{}", figure.file);
            let wanted = match figure.kind {
                Kind::Dog => 3,
                Kind::Woman | Kind::Man if !figure.never_sits => 15 + 1 + 3 * 7,
                Kind::Child => 15 + 3,
                Kind::Woman | Kind::Man => 15,
            };
            assert_eq!(names.len(), wanted, "{}", figure.file);
        }
    }

    #[test]
    fn whoever_steps_back_to_a_seat_plays_the_clip_made_for_it_and_to_the_right_a_turn() {
        let mut state = crew_state(false, 0.0, 30.0, 1.4);
        for (angle, clip, share) in [
            (PI, Clip::TurnRound, 1.0),
            (PI * 1.2, Clip::TurnRound, 1.0),
            (PI * 0.75, Clip::TurnRound, 0.75),
            (-PI / 2.0, Clip::QuarterRight, 1.0),
            (-PI * 0.75, Clip::HalfRight, 0.75),
        ] {
            state.gait = Gait::TurnsToSit { angle, done: 0.5 };
            let [turn, rest] = pose(Role::Adult, &state, 0.0, 0.0, false);
            assert_eq!((turn.clip, rest.clip), (clip, Clip::Rest));
            assert!((turn.share - share).abs() < 1e-5, "{turn:?}");
            if clip == Clip::TurnRound {
                assert!((turn.seconds - 0.75).abs() < 1e-5, "{turn:?}");
            }
        }
    }

    #[test]
    fn a_child_on_a_piece_plays_its_own_clips_and_holds_still_with_reduced_motion() {
        let mut state = crew_state(false, 0.0, 30.0, 1.4);
        for (on_piece, clip, seconds, reduced_s) in [
            (OnPiece::GetsOn { done: 0.5 }, PieceClip::GetOn, 1.0, 1.0),
            (OnPiece::Rides { for_s: 7.5 }, PieceClip::Ride, 1.5, 0.0),
            (OnPiece::GetsOff { done: 0.5 }, PieceClip::GetOff, 0.9, 0.9),
        ] {
            state.gait = Gait::OnPiece(on_piece);
            for (reduced, seconds) in [(false, seconds), (true, reduced_s)] {
                let [ride, rest] = pose(Role::Child, &state, 0.0, 0.0, reduced);
                assert_eq!((ride.clip, ride.share), (Clip::OnPiece(clip), 1.0));
                assert!((ride.seconds - seconds).abs() < 1e-5, "{ride:?}");
                assert_eq!(rest.share, 0.0);
            }
        }
    }

    #[test]
    fn a_visit_to_a_bench_plays_its_clips_in_step_with_the_timetable() {
        let mut state = crew_state(false, 0.0, 30.0, 1.4);
        for (gait, clip, seconds) in [
            (Gait::SitsDown { done: 0.5 }, BenchClip::SitDown, 1.1),
            (Gait::Sits { done: 0.25 }, BenchClip::Sit, 1.5),
            (Gait::GetsUp { done: 0.5 }, BenchClip::StandUp, 0.95),
        ] {
            state.gait = gait;
            for one in pose_at_height(Role::Adult, 1.75, &state, 0.0, 9.0, false) {
                assert!(matches!(one.clip, Clip::OnBench(shown, _) if shown == clip));
                assert!((one.seconds - seconds).abs() < 1e-5, "{one:?}");
            }
        }
    }

    #[test]
    fn two_on_a_bench_turn_to_each_other_as_they_talk() {
        let mut state = crew_state(false, 0.0, 30.0, 1.4);
        state.gait = Gait::Sits { done: 0.5 };
        // They sit beside each other, which keeps the hands of walkers still.
        state.is_beside = true;
        for (talk, side, clip) in [
            (Talk::Speaker, Side::Left, BenchClip::TalkRight),
            (Talk::Speaker, Side::Right, BenchClip::TalkLeft),
            (Talk::Listener, Side::Left, BenchClip::ListenRight),
            (Talk::Listener, Side::Right, BenchClip::ListenLeft),
            (Talk::Silent, Side::Left, BenchClip::Sit),
        ] {
            (state.talk, state.side) = (talk, side);
            let [one, _] = pose(Role::Adult, &state, 0.0, 0.0, false);
            assert_eq!(one.clip, Clip::OnBench(clip, Fit::Short));
        }
    }

    #[test]
    fn a_sitter_wears_the_two_fits_next_to_their_height_with_shares_that_make_one() {
        for (height_m, fits, share) in [
            (1.55, [Fit::Short, Fit::Middle], 0.0),
            (1.60, [Fit::Short, Fit::Middle], 0.0),
            // (1 / 1.6 - 1 / 1.75) / (1 / 1.6 - 1 / 1.887), by hand.
            (1.75, [Fit::Short, Fit::Middle], 0.5636),
            (1.887, [Fit::Middle, Fit::Tall], 0.0),
            // (1 / 1.887 - 1 / 2.1) / (1 / 1.887 - 1 / 2.3), by hand.
            (2.10, [Fit::Middle, Fit::Tall], 0.5649),
            (2.30, [Fit::Middle, Fit::Tall], 1.0),
            (2.40, [Fit::Middle, Fit::Tall], 1.0),
        ] {
            let mixed = on_the_bench(BenchClip::Sit, 1.0, height_m);
            assert_eq!(
                mixed.map(|one| one.clip),
                fits.map(|fit| Clip::OnBench(BenchClip::Sit, fit))
            );
            assert!((mixed[1].share - share).abs() < 1e-3, "{mixed:?}");
            assert!((mixed[0].share + mixed[1].share - 1.0).abs() < 1e-6);
        }
    }

    #[test]
    fn with_reduced_motion_who_sits_is_still_and_nobody_is_seen_sitting_down_or_getting_up() {
        let mut state = crew_state(false, 0.0, 30.0, 1.4);
        state.talk = Talk::Speaker;
        for gait in [Gait::SitsDown { done: 0.5 }, Gait::Sits { done: 0.5 }] {
            state.gait = gait;
            assert_eq!(
                pose(Role::Adult, &state, 0.0, 9.0, true),
                on_the_bench(BenchClip::Sit, 0.0, 1.75)
            );
        }
        state.gait = Gait::GetsUp { done: 0.5 };
        assert_eq!(
            pose(Role::Adult, &state, 0.0, 9.0, true),
            alone(Clip::Rest, 0.0)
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
    fn rig_selection_matches_the_sorted_budget_and_forgets_the_last_picture() {
        let mut selection = RigSelection::default();
        let range = rig_range(ResidentRules::as_written().figure_range);
        for count in [MAX_RIGS + 37, 1, MAX_RIGS, 0] {
            let mut reference: Vec<_> = (0..count as u16)
                .rev()
                .map(|id| (f32::from(id % 5), id))
                .collect();
            for &(squared, id) in &reference {
                selection
                    .candidates
                    .push(range.candidate(id, squared, false).unwrap());
            }
            selection.choose();
            reference.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            reference.truncate(MAX_RIGS);
            for id in 0..(MAX_RIGS + 37) as u16 {
                assert_eq!(
                    selection.contains(id),
                    reference.iter().any(|&(_, other)| id == other)
                );
            }
        }
    }

    /// One place to look from, with the residents chosen for the last picture there. The rest is
    /// the worst of all its pictures: who is in them is a detailed resident or a simple figure.
    struct View {
        name: String,
        eye: Vec3,
        picture: Frustum,
        near: RigSelection,
        most_detailed: usize,
        most_simple: usize,
        /// Infinite while there is none.
        nearest_simple_m: f32,
    }

    impl View {
        fn new(name: String, eye: Vec3, looks_at: Vec3) -> Self {
            let lens = PerspectiveProjection {
                aspect_ratio: 16.0 / 9.0,
                ..default()
            };
            let mut camera = Camera::default();
            camera.computed.clip_from_view = lens.get_clip_from_view();
            let stands = Transform::from_translation(eye).looking_at(looks_at, Vec3::Y);
            Self {
                name,
                eye,
                picture: picture_of(&camera, &stands.into()),
                near: RigSelection::default(),
                most_detailed: 0,
                most_simple: 0,
                nearest_simple_m: f32::INFINITY,
            }
        }

        /// Chooses among `people` with their feet where they are, as `show` does.
        fn look(&mut self, people: &[(Walker, Vec3)], rules: &ResidentRules) {
            let in_picture: Vec<(u16, f32)> = people
                .iter()
                .filter(|(walker, feet)| holds_some_of(&self.picture, *feet, walker.height_m))
                .map(|(walker, feet)| (walker.id.0, self.eye.distance(*feet)))
                .collect();
            let range = rig_range(rules.figure_range);
            for &(id, away_m) in &in_picture {
                let has_a_rig = self.near.contains(id);
                self.near
                    .candidates
                    .extend(range.candidate(id, away_m * away_m, has_a_rig));
            }
            self.near.choose();
            let simple = in_picture.iter().filter(|(id, _)| !self.near.contains(*id));
            let simple_m: Vec<f32> = simple.map(|&(_, away_m)| away_m).collect();
            let detailed = in_picture.len() - simple_m.len();
            self.most_detailed = self.most_detailed.max(detailed);
            self.most_simple = self.most_simple.max(simple_m.len());
            self.nearest_simple_m = simple_m.into_iter().fold(self.nearest_simple_m, f32::min);
        }
    }

    #[test]
    fn the_same_rig_stays_until_the_outer_cutoff_and_returns_inside_the_inner_one() {
        let mut street = Street::loaded();
        let range = street.app.world().resource::<ResidentRules>().figure_range;
        let resident = street.residents[0];
        let rig = |street: &Street| {
            let actor = street.app.world().get::<Actor>(resident).unwrap();
            actor.rig.as_ref().map(|rig| rig.root)
        };
        let first = rig(&street).unwrap();
        street.look_from(eye_at(0., 0., range.kept_m.next_down()));
        assert_eq!(rig(&street), Some(first));
        street.look_from(eye_at(0., 0., range.kept_m));
        assert_eq!(rig(&street), None);
        street.look_from(eye_at(0., 0., range.new_m));
        assert_eq!(rig(&street), None);
        street.look_from(eye_at(0., 0., range.new_m.next_down()));
        assert_ne!(rig(&street).unwrap(), first);
    }

    #[test]
    fn a_challenger_has_to_get_close_enough_to_take_the_last_rig() {
        let rules = ResidentRules::as_written();
        let mut view = View::new("crowd".to_owned(), Vec3::ZERO, Vec3::NEG_Z);
        let adult = walker(Role::Adult, 0);
        let last = MAX_RIGS as u16;
        let mut crowd: Vec<_> = (0..=last)
            .map(|id| {
                let mut person = adult.clone();
                person.id = WalkerId(id);
                (person, Vec3::NEG_Z * 10.0)
            })
            .collect();
        // The incumbents score 10² × 0.85 = 85. The challenger first ties
        // on distance, then crosses that score, then goes behind the eye.
        for (away, wins) in [(10.0, false), (9.3, false), (9.2, true), (-10.0, false)] {
            crowd[MAX_RIGS].1.z = -away;
            view.look(&crowd, &rules);
            assert_eq!(view.near.contains(last), wins, "distance {away}");
            assert_eq!(view.near.contains(last - 1), !wins, "distance {away}");
            assert_eq!(
                view.near.chosen.iter().filter(|&&chosen| chosen).count(),
                MAX_RIGS
            );
        }
    }

    /// The opening view, the square from 50 real metres and somebody's eyes on it, the last two in
    /// the four directions.
    fn views_of_the_city(table: &TableLayout, scale: CityScale) -> Vec<View> {
        /// Between the ways of the square, and so among its people.
        const ON_THE_SQUARE: [f32; 2] = [20.0, 90.0];
        /// Of the figure on foot, in real metres: `walk_trial.ron`.
        const EYE_HEIGHT_M: f32 = 1.62;
        let opening = table_orbit(table);
        let [east, south] = ON_THE_SQUARE;
        let ground_m =
            walker_altitude_m(table, ON_THE_SQUARE, || 0.0).expect("the square's ground");
        let ground = Vec3::new(east, ground_m, south);
        let mut views = vec![View::new(
            "the opening view".to_owned(),
            opening.eye().into(),
            opening.focus.into(),
        )];
        for (turns, side) in ["north", "west", "south", "east"].into_iter().enumerate() {
            let turn = turns as f32 * PI / 2.0;
            let mut over_the_square = opening;
            over_the_square.focus = ground.into();
            over_the_square.distance = scale.metres(50.0);
            over_the_square.yaw += turn;
            views.push(View::new(
                format!("the square at 50 m, turned {turns} times"),
                over_the_square.eye().into(),
                ground,
            ));
            let eyes = ground + Vec3::Y * scale.metres(EYE_HEIGHT_M);
            let ahead = Quat::from_rotation_y(turn) * Vec3::NEG_Z;
            views.push(View::new(
                format!("on foot to the {side}"),
                eyes,
                eyes + ahead,
            ));
        }
        views
    }

    #[test]
    fn nobody_nearer_than_40_real_metres_stays_a_simple_figure_in_the_installed_city() {
        let Some(table) = city_table() else {
            return;
        };
        let (rules, scale) = (ResidentRules::shipped(), CityScale::shipped());
        let ways = walking_ways(&table, &rules.berth).unwrap_or_else(|error| panic!("{error}"));
        let streets =
            StreetLife::on(&table, ways, &rules).unwrap_or_else(|error| panic!("{error}"));
        let street_count = streets.walkers().count();
        let mut streets = streets.with_playgrounds(PlayPlan::shipped(), &rules);
        let walkers: Vec<Walker> = streets.walkers().cloned().collect();
        assert_eq!(walkers.len(), street_count + 28);
        let mut views = views_of_the_city(&table, scale);
        // Everybody shows, as at dawn and in the evening.
        for second in 0..=600_u16 {
            let clock_s = f32::from(second);
            streets.advance(clock_s);
            let people: Vec<(Walker, Vec3)> = walkers
                .iter()
                .filter_map(|walker| {
                    let [east, south] = streets.moment(walker.id, clock_s).at;
                    let up = super::super::street_altitude_m(
                        &table,
                        &streets,
                        walker.id,
                        [[east, south]; 2],
                    )?;
                    Some((walker.clone(), Vec3::new(east, up, south)))
                })
                .collect();
            for view in &mut views {
                view.look(&people, &rules);
            }
        }
        for view in &views {
            writeln!(
                std::io::stderr(),
                "{}: of {} people and dogs at most {} detailed and {} simple, the nearest of \
                 those {:.0} real metres away",
                view.name,
                walkers.len(),
                view.most_detailed,
                view.most_simple,
                scale.real(view.nearest_simple_m),
            )
            .expect("the error stream takes a line");
        }
        for view in &views {
            let nearest_m = scale.real(view.nearest_simple_m);
            assert!(nearest_m >= 40.0, "{}: {nearest_m} m", view.name);
        }
    }

    /// The shipped figures in a headless app, with one near grown-up, child and dog.
    struct Street {
        app: App,
        eye: Entity,
        /// The grown-up, the child and the dog, in that order.
        residents: [Entity; 3],
    }

    /// The surface every headless skin starts with: the one Bevy's PBR would give it from its file.
    #[derive(Resource)]
    struct FileSurface(Handle<StandardMaterial>);

    fn surface_the_skin(
        inserted: On<Insert<SkinnedMesh>>,
        surface: Res<FileSurface>,
        mut commands: Commands,
    ) {
        commands
            .entity(inserted.entity)
            .insert(MeshMaterial3d(surface.0.clone()));
    }

    fn eye_at(x: f32, y: f32, z: f32) -> GlobalTransform {
        GlobalTransform::from_xyz(x, y, z)
    }

    impl Street {
        /// Built and run until every figure's files have come.
        fn loaded() -> Self {
            Self::loaded_after(|_, _| {})
        }

        /// As `loaded`, with `change` made to what was asked for before any of it has come.
        fn loaded_after(change: fn(&AssetServer, &mut Models)) -> Self {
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
            .register_asset_loader(ImageLoader::new(CompressedImageFormats::BC))
            .init_asset::<AnimationClip>()
            .init_asset::<AnimationGraph>()
            .init_asset::<StandardMaterial>()
            .init_asset::<ClothMaterial>()
            .init_resource::<WalkClock>()
            .init_resource::<ReduceMotion>()
            .insert_resource(ResidentRules::as_written())
            .insert_resource(ClothesRules::as_written())
            .add_observer(surface_the_skin)
            .add_systems(
                Startup,
                (
                    request,
                    move |server: Res<AssetServer>, mut models: ResMut<Models>| {
                        change(&server, &mut models);
                    },
                )
                    .chain(),
            )
            .add_systems(Update, (resolve, show).chain());
            app.finish();
            app.cleanup();

            let mut camera = Camera::default();
            camera.computed.clip_from_view = PerspectiveProjection::default().get_clip_from_view();
            let world = app.world_mut();
            let surface = world
                .resource_mut::<Assets<StandardMaterial>>()
                .add(StandardMaterial::default());
            world.insert_resource(FileSurface(surface));
            let eye = world
                .spawn((
                    HomeScene,
                    Camera3d::default(),
                    camera,
                    eye_at(0.0, 0.0, 40.0),
                ))
                .id();
            let assets = WalkerAssets {
                person: Handle::default(),
                dog: Handle::default(),
                cloaks: vec![Handle::default()],
                coats: default(),
            };
            let outfits = [Outfit::ALL[1], Outfit::ALL[2], Outfit::AS_MODELLED];
            let roles = [Role::Adult, Role::Child, Role::Dog];
            let residents = std::array::from_fn(|place| {
                let mut root = world.spawn(assets.figure(
                    walker(roles[place], place as u16),
                    Handle::default(),
                    outfits[place],
                    crew_state(true, 0.0, 30.0, 1.4),
                ));
                root.insert((Visibility::Inherited, VisibilityClass::default()))
                    .id()
            });
            app.insert_resource(assets);
            let mut street = Self {
                app,
                eye,
                residents,
            };
            street.wait_for_the_figures();
            street
        }

        /// Runs until no figure is still on its way.
        fn wait_for_the_figures(&mut self) {
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                self.app.update();
                if !pending(self.app.world()) {
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "resident loading cover never lifted"
                );
                std::thread::yield_now();
            }
        }

        fn look_from(&mut self, eye: GlobalTransform) {
            self.app.world_mut().entity_mut(self.eye).insert(eye);
            self.app.update();
        }

        /// The skin of each resident who is drawn as their figure.
        fn skins(&mut self) -> [Option<Entity>; 3] {
            let world = self.app.world_mut();
            let skins: Vec<Entity> = world
                .query_filtered::<Entity, With<SkinnedMesh>>()
                .iter(world)
                .collect();
            self.residents.map(|resident| {
                skins.iter().copied().find(|&skin| {
                    std::iter::successors(Some(skin), |&entity| {
                        world.get::<ChildOf>(entity).map(ChildOf::parent)
                    })
                    .any(|entity| entity == resident)
                })
            })
        }

        /// The tag and cloth on a person's skin.
        fn worn(&self, skin: Entity) -> Option<(u32, Handle<ClothMaterial>)> {
            let world = self.app.world();
            let tag = world.get::<MeshTag>(skin)?;
            let cloth = world.get::<MeshMaterial3d<ClothMaterial>>(skin)?;
            Some((tag.value, cloth.0.clone()))
        }

        fn keeps_its_surface(&self, skin: Entity) -> bool {
            let world = self.app.world();
            world
                .get::<MeshMaterial3d<StandardMaterial>>(skin)
                .is_some()
        }
    }

    #[test]
    fn a_person_wears_their_outfit_before_their_figure_shows_and_again_on_a_second_visit() {
        let mut street = Street::loaded();
        let [adult, child, dog] = street.skins().map(|skin| skin.expect("a near figure"));
        // Nobody's figure has been confirmed as drawable yet, so none of them shows alone.
        let residents = street.residents;
        let world = street.app.world();
        for resident in residents {
            assert!(world.get::<Mesh3d>(resident).is_some());
        }

        let first = [adult, child].map(|skin| street.worn(skin).expect("tag and cloth"));
        assert_eq!(first[0].0, Outfit::ALL[1].tag());
        assert_eq!(first[1].0, Outfit::ALL[2].tag());
        assert_ne!(first[0].1, first[1].1, "each figure has its own cloth");
        assert!(!street.keeps_its_surface(adult) && !street.keeps_its_surface(child));
        assert!(street.keeps_its_surface(dog));
        assert!(street.worn(dog).is_none());

        confirm_draw(street.app.world_mut(), |_| true);
        street.app.update();
        street.look_from(eye_at(0.0, 0.0, 970.0));
        assert_eq!(street.skins(), [None; 3]);
        street.look_from(eye_at(0.0, 0.0, 40.0));
        street.wait_for_the_figures();

        let [adult, child, _] = street.skins().map(|skin| skin.expect("near again"));
        let again = [adult, child].map(|skin| street.worn(skin).expect("tag and cloth"));
        assert_eq!(again, first);
        assert_eq!(
            street.app.world().resource::<Assets<ClothMaterial>>().len(),
            2
        );
    }

    #[test]
    fn without_its_shader_a_person_stays_their_simple_figure_and_a_dog_does_not() {
        let mut street = Street::loaded();

        street.app.insert_resource(ClothUnavailable);
        street.app.update();

        let [adult, child, dog] = street.skins();
        assert_eq!([adult, child], [None; 2]);
        assert!(dog.is_some());
        let world = street.app.world();
        for person in &street.residents[..2] {
            assert!(world.get::<Mesh3d>(*person).is_some());
        }
    }

    #[test]
    fn without_its_mask_a_person_stays_their_simple_figure_and_the_cover_lifts() {
        let mut street = Street::loaded_after(|server, models| {
            let adult = walker(Role::Adult, 0).figure;
            let File::Loading {
                wardrobe: Some(wardrobe),
                ..
            } = &mut models.files[adult]
            else {
                panic!("a person on the way");
            };
            wardrobe.mask = server.load("models/residents/masks/no-such-figure.ktx2");
        });

        assert!(!pending(street.app.world()));
        let [adult, child, dog] = street.skins();
        assert_eq!(adult, None);
        assert!(child.is_some() && dog.is_some());
        let world = street.app.world();
        assert!(world.get::<Mesh3d>(street.residents[0]).is_some());
    }

    #[test]
    fn one_cloth_is_made_only_of_one_surface_that_every_skin_came_with() {
        let of = |came_with: &[Option<u8>]| the_one_surface(came_with.iter().copied());
        assert!(matches!(of(&[Some(1), Some(1)]), Ok(1)));
        assert!(matches!(
            of(&[Some(1), Some(2)]),
            Err(Unbindable::SeveralSurfaces)
        ));
        for bare in [&[None, Some(1)][..], &[Some(1), None], &[]] {
            assert!(matches!(of(bare), Err(Unbindable::NoSurface)), "{bare:?}");
        }
    }

    #[test]
    fn shipped_skins_replace_their_own_mesh_only_while_near() {
        let Street {
            mut app,
            eye,
            residents,
        } = Street::loaded();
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
