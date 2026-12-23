//! Updates the match views from the simulation, interpolating motion between ticks.

use std::{collections::BTreeMap, f32::consts::FRAC_PI_2};

use af_sim::{
    CELL_LEN, Faction, IslandId, Layer, Len, Place, Pos2, Pos3, Seat, Sim, Speed, SquadId, Tick,
    map::{Island, Section, SectionState, section_of},
    tide,
};
use bevy::{
    asset::RenderAssetUsages,
    camera::{CameraUpdateSystems, visibility::RenderLayers},
    image::ImageSampler,
    light::NotShadowCaster,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    transform::TransformSystems,
    ui::{UiScale, UiSystems},
};
use gt_camera::{OrbitCamera, OrbitCameraSystems};

use crate::{
    AppState, MatchSystems,
    convert::{drop_line, lean_rad, lerp_world, metres, mix, to_world},
    driver::Match,
    fog::{self, Viewer},
    input::Selection,
    pick::{DeckSurface, ray_to_deck, to_pos2},
    scene::{DropLineView, IRONCROWN_PYLON, SectionView, TIDEWARDEN_PYLON, TidePlaneView},
    soldier_events::{CasualtyEvents, StepLosses, StepSample},
    soldier_figures::{self, FigureAssets, Figures, Shape},
    soldier_proxy::SquadPick,
};

const CAPSULE_RADIUS_M: f32 = 1.5;
const CAPSULE_LENGTH_M: f32 = 3.0;
const CAPSULE_LIFT_M: f32 = CAPSULE_RADIUS_M + CAPSULE_LENGTH_M / 2.0;
const RING_LIFT_M: f32 = 0.05;
pub(crate) const RING_COLOR: Color = Color::srgb(0.54, 0.96, 0.76);
pub(crate) const RING_INNER_RADIUS_M: f32 = 2.4;
pub(crate) const RING_OUTER_RADIUS_M: f32 = 3.3;
// Allow some headroom for perspective across the ring.
const RING_STROKE_PX: f32 = 2.5;
pub(crate) const RING_DIAMETER_PX: f32 = 16.0;
const CLOSE_RING_DIAMETER_PX: f32 = 32.0;
const MAX_DECK_RING_PX: f32 = 96.0;
const MAX_RING_RADIUS_FRACTION: f32 = 0.2;
pub(crate) const FOG_LIFT_M: f32 = 0.2;

#[derive(Component)]
pub struct SquadView(pub SquadId);

#[derive(Component)]
pub struct FogView(pub IslandId);

#[derive(Component)]
pub(crate) struct SelectionRing;

// The compact ring is a UI root with the same lifetime as the view it belongs to.
#[derive(Component)]
#[relationship_target(relationship = CompactRingOf, linked_spawn)]
pub(crate) struct CompactRing(Entity);

impl CompactRing {
    pub(crate) fn node(&self) -> Entity {
        self.0
    }
}

#[derive(Component)]
#[relationship(relationship_target = CompactRing)]
pub(crate) struct CompactRingOf(Entity);

#[derive(Component, Clone, Copy)]
pub struct FallTrack {
    pub prev_m: f32,
    pub last_m: f32,
    prev_lean: f32,
    last_lean: f32,
}

impl FallTrack {
    fn new(alt: Len, descent: Speed, prev_lean: f32, last_lean: f32) -> Self {
        Self {
            prev_m: metres(alt + Len::from(descent)),
            last_m: metres(alt),
            prev_lean,
            last_lean,
        }
    }
}

type FallViews<'w, 's> =
    Query<'w, 's, (Entity, &'static SectionView, Option<&'static mut FallTrack>)>;
type SectionViews<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static SectionView,
        &'static mut Transform,
        Option<&'static FallTrack>,
    ),
>;
type TidePlanes<'w, 's> =
    Query<'w, 's, &'static mut Transform, (With<TidePlaneView>, Without<DropLineView>)>;

#[derive(Resource, Default)]
pub(crate) struct TickPositions {
    pub prev: BTreeMap<SquadId, Pos3>,
    pub now: BTreeMap<SquadId, Pos3>,
}

#[derive(Resource)]
struct BeforeStep {
    sample: StepSample,
    section_leans: Vec<f32>,
}

#[derive(Resource)]
struct SquadAssets {
    mesh: Handle<Mesh>,
    ironcrown: Handle<StandardMaterial>,
    tidewardens: Handle<StandardMaterial>,
}

/// What every ring on a deck is made of: the selection's and the waiting orders'.
#[derive(Resource)]
pub(crate) struct RingAssets {
    mesh: Handle<Mesh>,
    selection: Handle<StandardMaterial>,
    deck_only: bool,
}

impl RingAssets {
    pub(crate) fn selection_ink(&self) -> Handle<StandardMaterial> {
        self.selection.clone()
    }

    /// A ring of `ink` that lies on a deck.
    pub(crate) fn ground_ring(&self, ink: Handle<StandardMaterial>) -> impl Bundle + use<> {
        (
            RenderLayers::default(),
            Mesh3d(self.mesh.clone()),
            MeshMaterial3d(ink),
            NotShadowCaster,
        )
    }

    /// The marker that stands in where the ring on the deck is too small to read. It starts hidden.
    pub(crate) fn compact_ring(&self, colour: Color) -> impl Bundle + use<> {
        (
            Node {
                display: Display::None,
                ..default()
            },
            BorderColor::all(if self.deck_only { Color::NONE } else { colour }),
            GlobalZIndex(-1),
            Pickable::IGNORE,
        )
    }
}

pub(crate) fn ring_ink(colour: Color) -> StandardMaterial {
    StandardMaterial {
        base_color: colour,
        unlit: true,
        depth_bias: 1.0,
        ..default()
    }
}

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct ViewSync;

/// Read this frame's `StepLosses` here while disappearing squad views still exist.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct CasualtyPresentation;

pub(crate) fn add_sync(app: &mut App) {
    app.add_message::<StepLosses>()
        .add_systems(OnEnter(AppState::Match), (prepare_views, spawn_fog))
        .add_systems(
            OnExit(AppState::Match),
            |mut commands: Commands, mut losses: ResMut<Messages<StepLosses>>| {
                commands.remove_resource::<TickPositions>();
                commands.remove_resource::<BeforeStep>();
                commands.remove_resource::<SquadAssets>();
                commands.remove_resource::<RingAssets>();
                commands.remove_resource::<FigureAssets>();
                commands.remove_resource::<CasualtyEvents>();
                losses.clear();
            },
        )
        .add_systems(
            FixedUpdate,
            capture_before_step
                .before(MatchSystems::Step)
                .run_if(in_state(AppState::Match)),
        )
        .add_systems(
            FixedUpdate,
            (capture_positions, capture_falls)
                .after(MatchSystems::Step)
                .run_if(in_state(AppState::Match)),
        )
        .configure_sets(
            Update,
            CasualtyPresentation
                .before(sync_squad_views)
                .run_if(in_state(AppState::Match)),
        )
        .add_systems(
            Update,
            (
                publish_casualties
                    .before(CasualtyPresentation)
                    .before(sync_squad_views),
                sync_squad_views,
                sync_visibility.after(sync_squad_views),
                sync_fog,
                sync_section_views,
                position_squads
                    .after(sync_squad_views)
                    .after(sync_section_views),
                sync_tide,
            )
                .in_set(ViewSync)
                .in_set(MatchSystems::Sync)
                .run_if(in_state(AppState::Match)),
        )
        .add_systems(
            PostUpdate,
            (update_figures, update_selection_rings)
                .chain()
                .after(OrbitCameraSystems)
                .after(CameraUpdateSystems)
                .before(TransformSystems::Propagate)
                .before(UiSystems::Layout)
                .run_if(in_state(AppState::Match)),
        );
}

fn prepare_views(
    flags: Res<crate::GameFlags>,
    game: Res<Match>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let now: BTreeMap<_, _> = game
        .sim
        .squads()
        .map(|squad| (squad.id, game.sim.world_pos(squad)))
        .collect();
    commands.insert_resource(TickPositions {
        prev: now.clone(),
        now,
    });
    commands.insert_resource(BeforeStep {
        sample: StepSample {
            tick: game.sim.tick(),
            ..default()
        },
        section_leans: Vec::new(),
    });
    commands.init_resource::<CasualtyEvents>();
    commands.insert_resource(FigureAssets::prepare(&mut meshes, &mut materials));
    commands.insert_resource(SquadAssets {
        mesh: meshes.add(Capsule3d::new(CAPSULE_RADIUS_M, CAPSULE_LENGTH_M)),
        ironcrown: materials.add(IRONCROWN_PYLON),
        tidewardens: materials.add(TIDEWARDEN_PYLON),
    });
    commands.insert_resource(RingAssets {
        mesh: meshes.add(Annulus::new(RING_INNER_RADIUS_M, RING_OUTER_RADIUS_M)),
        selection: materials.add(ring_ink(RING_COLOR)),
        // Isolate the deck to check both ground-ring size and absence.
        deck_only: flags.0.agent_playtest && std::env::var_os("AF_DECK_RING_ONLY").is_some(),
    });
}

type RingCameras<'w, 's> = Query<
    'w,
    's,
    (&'static Camera, &'static Transform),
    (With<OrbitCamera>, Without<SelectionRing>),
>;
type RingSquads<'w, 's> = Query<
    'w,
    's,
    (
        &'static SquadView,
        &'static CompactRing,
        &'static RenderLayers,
        Option<&'static SquadPick>,
        &'static Transform,
        &'static Visibility,
    ),
    Without<SelectionRing>,
>;

type GroundRings<'w, 's> = Query<
    'w,
    's,
    (
        &'static ChildOf,
        &'static Visibility,
        &'static mut Transform,
        &'static mut RenderLayers,
    ),
    With<SelectionRing>,
>;

fn update_selection_rings(
    cameras: RingCameras,
    squads: RingSquads,
    surfaces: Query<(&SectionView, &DeckSurface, &Transform), Without<SelectionRing>>,
    mut rings: GroundRings,
    mut compact_rings: Query<&mut Node, With<CompactRingOf>>,
    game: Res<Match>,
    ui_scale: Option<Res<UiScale>>,
) {
    let camera = cameras
        .single()
        .ok()
        .map(|(camera, eye)| (camera, GlobalTransform::from(*eye)));
    let ui_scale = ui_scale.as_deref().map_or(1.0, |scale| scale.0);
    for (parent, visibility, mut ring, mut layers) in &mut rings {
        let Ok((view, compact, capsule, pick, squad, squad_visibility)) =
            squads.get(parent.parent())
        else {
            continue;
        };
        let Ok(mut node) = compact_rings.get_mut(compact.0) else {
            continue;
        };
        // Input owns selection visibility. The ground mesh follows the capsule layers.
        layers.set_if_neq(capsule.clone());
        let position = (|| {
            if *visibility == Visibility::Hidden || *squad_visibility == Visibility::Hidden {
                return None;
            }
            let (camera, eye) = camera.as_ref()?;
            let Place::Ground {
                island,
                layer: Layer::Deck,
                pos,
            } = game.sim.squad(view.0)?.place
            else {
                return None;
            };
            let normal = squad.rotation * Vec3::Y;
            let footprint = pick.filter(|pick| pick.id == view.0).and_then(|pick| {
                Some(RingFootprint {
                    centre: pick.anchor + normal * RING_LIFT_M,
                    radius: pick.footprint_radius(normal)?,
                })
            });
            let deck = &game.sim.islands()[usize::from(island.0)];
            let cell = game.sim.grid(island, Layer::Deck).cell_at(pos)?;
            let section_id = section_of(deck, cell);
            let section = &game.sim.sections()[usize::from(section_id.0)];
            let (at, rim_room) = if let Some(fit) = footprint {
                // Undo the rendered section lean and translation, including interpolation.
                let (_, surface, pose) = surfaces.iter().find(|(view, ..)| view.0 == section_id)?;
                let offset = pose.rotation.inverse() * (fit.centre - pose.translation);
                let local = surface.centre + offset.xz();
                (to_pos2(local.to_array()), room_to_the_rim(deck, local))
            } else {
                (pos, f32::INFINITY)
            };
            let max_radius = ring_room(&game.sim, section, at).min(rim_room);
            let capped = place_ring(camera, eye, squad, footprint, max_radius, &mut ring);
            let figures = footprint.is_none() && !capsule.intersects(&RenderLayers::default());
            if figures {
                // An empty pick means the group itself is hidden.
                pick?.glyph.as_ref()?;
            } else if !capped {
                return None;
            }
            let centre = footprint.map_or(squad.translation, |fit| fit.centre);
            compact_ring_position(
                camera,
                eye,
                centre,
                figures,
                surfaces.iter().map(|(_, surface, pose)| (surface, pose)),
            )
        })();
        show_compact_ring(&mut node, position, RING_DIAMETER_PX, ui_scale);
    }
}

/// Centres the compact ring of `diameter_px` on `position` in the window, or hides it.
pub(crate) fn show_compact_ring(
    node: &mut Mut<Node>,
    position: Option<Vec2>,
    diameter_px: f32,
    ui_scale: f32,
) {
    if let Some(position) = position {
        let diameter = diameter_px / ui_scale;
        let min = position / ui_scale - Vec2::splat(diameter * 0.5);
        node.set_if_neq(Node {
            position_type: PositionType::Absolute,
            left: Val::Px(min.x),
            top: Val::Px(min.y),
            width: Val::Px(diameter),
            height: Val::Px(diameter),
            border: UiRect::all(Val::Px(RING_STROKE_PX / ui_scale)),
            border_radius: BorderRadius::MAX,
            ..default()
        });
    } else if node.display != Display::None {
        node.display = Display::None;
    }
}

/// The widest ring around `at` on `section` that the deck's size and the edges a fallen section
/// left allow.
pub(crate) fn ring_room(sim: &Sim, section: &Section, at: Pos2) -> f32 {
    let deck = &sim.islands()[usize::from(section.island.0)];
    let by_size = metres(deck.size.x.min(deck.size.y)) * MAX_RING_RADIUS_FRACTION;
    unsupported_edge_distance(sim, section, at)
        .map_or(by_size, |distance| by_size.min(metres(distance)))
}

/// How far the island-local point `local`, in metres, is from the edge of `deck`.
pub(crate) fn room_to_the_rim(deck: &Island, local: Vec2) -> f32 {
    let half = Vec2::new(metres(deck.size.x), metres(deck.size.y)) * 0.5;
    (half - local.abs()).min_element().max(0.0)
}

fn unsupported_edge_distance(sim: &Sim, section: &Section, pos: Pos2) -> Option<Len> {
    let island = &sim.islands()[usize::from(section.island.0)];
    let cells = section.cells;
    let x_min = Len::from(cells.min.col) * CELL_LEN - island.size.x / 2;
    let x_max = x_min + Len::from(cells.cols) * CELL_LEN;
    let y_min = Len::from(cells.min.row) * CELL_LEN - island.size.y / 2;
    let y_max = y_min + Len::from(cells.rows) * CELL_LEN;
    let mut distance = None;

    for neighbour in sim.sections().iter().filter(|other| {
        other.island == section.island && !other.attached() && other.id != section.id
    }) {
        let other = neighbour.cells;
        let other_x_min = Len::from(other.min.col) * CELL_LEN - island.size.x / 2;
        let other_x_max = other_x_min + Len::from(other.cols) * CELL_LEN;
        let other_y_min = Len::from(other.min.row) * CELL_LEN - island.size.y / 2;
        let other_y_max = other_y_min + Len::from(other.rows) * CELL_LEN;
        let overlaps_x = other_x_min < x_max && other_x_max > x_min;
        let overlaps_y = other_y_min < y_max && other_y_max > y_min;
        let edge = if other_x_max == x_min && overlaps_y {
            Some((pos.x - x_min).max(0))
        } else if other_x_min == x_max && overlaps_y {
            Some((x_max - pos.x).max(0))
        } else if other_y_max == y_min && overlaps_x {
            Some((pos.y - y_min).max(0))
        } else if other_y_min == y_max && overlaps_x {
            Some((y_max - pos.y).max(0))
        } else {
            None
        };
        if let Some(edge) = edge {
            distance = Some(distance.map_or(edge, |current: Len| current.min(edge)));
        }
    }
    distance
}

#[derive(Clone, Copy)]
struct RingFootprint {
    centre: Vec3,
    radius: f32,
}

// Returns whether the deck ring hit its cap before reaching its target size.
fn place_ring(
    camera: &Camera,
    eye: &GlobalTransform,
    squad: &Transform,
    footprint: Option<RingFootprint>,
    max_radius: f32,
    ring: &mut Mut<Transform>,
) -> bool {
    let mut marker = deck_ring();
    let (at, min_scale) = if let Some(fit) = footprint {
        // Slot poses are world-space. The annulus is a child of the rendered
        // squad, whose origin may still be lifted to the capsule centre.
        marker.translation =
            squad.rotation.inverse() * (fit.centre - squad.translation) / squad.scale;
        (fit.centre, fit.radius / RING_INNER_RADIUS_M)
    } else {
        (squad.transform_point(marker.translation), 1.0)
    };
    // A sizing sample can cross behind the eye. Still refit the current
    // footprint or capsule on the deck, even when the previous fit was offset.
    let pixel_scale = ring_scale(camera, eye, at, squad.rotation);
    let target_scale = pixel_scale.unwrap_or(min_scale).max(min_scale);
    let max_scale = max_radius / RING_OUTER_RADIUS_M;
    let constrained = target_scale > max_scale;
    let centre = squad.translation;
    if footprint.is_none()
        && pixel_scale.is_some()
        && !constrained
        && let Ok(screen) = camera.world_to_viewport(eye, centre)
        && let Ok(right) =
            camera.world_to_viewport(eye, centre + *eye.right() * RING_OUTER_RADIUS_M)
        && 2.0 * screen.distance(right) > MAX_DECK_RING_PX
        && let Some(marker) = close_ring(camera, eye, squad)
    {
        ring.set_if_neq(marker);
        return false;
    }
    let scale = target_scale.min(max_scale);
    marker.scale = Vec3::new(scale, scale, 1.0);
    if footprint.is_some() {
        // The annulus mesh's XY axes lie along the parent's X and -Z.
        marker.scale.x /= squad.scale.x;
        marker.scale.y /= squad.scale.z;
    }
    ring.set_if_neq(marker);
    constrained
}

pub(crate) fn compact_ring_position<'a>(
    camera: &Camera,
    eye: &GlobalTransform,
    centre: Vec3,
    figures: bool,
    surfaces: impl Iterator<Item = (&'a DeckSurface, &'a Transform)>,
) -> Option<Vec2> {
    let viewport = camera.logical_viewport_rect()?;
    let position = camera.world_to_viewport(eye, centre).ok()?;
    // Keep the original centre so the window clips the visible arc.
    let visible = if figures {
        position.distance(position.clamp(viewport.min, viewport.max)) < RING_DIAMETER_PX * 0.5
    } else {
        viewport.contains(position)
    };
    if !visible {
        return None;
    }
    let ray = camera.viewport_to_world(eye, position).ok()?;
    clear_of_decks(ray, centre, surfaces).then_some(position - viewport.min)
}

fn clear_of_decks<'a>(
    ray: Ray3d,
    centre: Vec3,
    surfaces: impl Iterator<Item = (&'a DeckSurface, &'a Transform)>,
) -> bool {
    ray_to_deck(ray, surfaces)
        .is_none_or(|hit| (centre - ray.origin).dot(*ray.direction) <= hit.distance)
}

fn deck_ring() -> Transform {
    Transform::from_xyz(0.0, RING_LIFT_M - CAPSULE_LIFT_M, 0.0).with_rotation(flat_on_deck())
}

/// Turns the ring mesh from upright to lying.
pub(crate) fn flat_on_deck() -> Quat {
    Quat::from_rotation_x(-FRAC_PI_2)
}

// At eye level the feet leave the frame. Put a small facing annulus just
// in front of the capsule, on the sight line to its centre.
fn close_ring(camera: &Camera, eye: &GlobalTransform, squad: &Transform) -> Option<Transform> {
    let towards_eye = eye.translation() - squad.translation;
    let front = (CAPSULE_LIFT_M + RING_LIFT_M).min(towards_eye.length() * 0.9);
    let offset = towards_eye.try_normalize()? * front;
    let at = squad.translation + offset;
    let centre = camera.world_to_viewport(eye, at).ok()?;
    let right = camera.world_to_viewport(eye, at + *eye.right()).ok()?;
    let diameter = centre.distance(right) * 2.0 * RING_OUTER_RADIUS_M;
    let scale = CLOSE_RING_DIAMETER_PX / diameter;
    let inverse = squad.rotation.inverse();
    Some(Transform {
        translation: inverse * offset,
        rotation: inverse * eye.rotation(),
        scale: Vec3::new(scale, scale, 1.0),
    })
}

/// The scale at which a ring around `at` is wide enough to read.
pub(crate) fn ring_scale(
    camera: &Camera,
    eye: &GlobalTransform,
    at: Vec3,
    rotation: Quat,
) -> Option<f32> {
    let project = |point| camera.world_to_viewport(eye, point).ok();
    let centre = project(at)?;
    let east = project(at + rotation * Vec3::X)? - centre;
    let north = project(at - rotation * Vec3::Z)? - centre;
    // The minor radius of the projected unit circle is the smaller singular
    // value of [east, north]. Its direction varies with yaw and deck lean.
    let sum = (east + north.perp()).length();
    let difference = (east - north.perp()).length();
    let pixels_per_m = (sum - difference).abs() * 0.5;
    if pixels_per_m <= f32::EPSILON {
        return None;
    }
    let stroke_scale = RING_STROKE_PX / (RING_OUTER_RADIUS_M - RING_INNER_RADIUS_M);
    let diameter_scale = RING_DIAMETER_PX / (2.0 * RING_OUTER_RADIUS_M);
    Some(stroke_scale.max(diameter_scale) / pixels_per_m)
}

fn capture_positions(
    game: Res<Match>,
    before: Res<BeforeStep>,
    mut positions: ResMut<TickPositions>,
    mut casualties: ResMut<CasualtyEvents>,
) {
    let TickPositions { prev, now } = &mut *positions;
    std::mem::swap(prev, now);
    now.clear();
    for squad in game.sim.squads() {
        let at = game.sim.world_pos(squad);
        prev.entry(squad.id).or_insert(at);
        now.insert(squad.id, at);
    }

    let sim = &game.sim;
    if before.sample.tick.checked_add(1) == Some(sim.tick()) {
        let after = StepSample::from_sim(sim, game.human, Layer::Deck);
        casualties.capture(&before.sample, &after, sim.events());
    }
}

fn publish_casualties(
    mut casualties: ResMut<CasualtyEvents>,
    mut losses: ResMut<Messages<StepLosses>>,
) {
    // Let every fixed step withdraw newly concealed falls before presenting this frame.
    // Expire the previous frame even when the fixed clock is held.
    losses.clear();
    losses.write_batch(casualties.drain());
}

fn sync_squad_views(
    mut commands: Commands,
    game: Res<Match>,
    positions: Res<TickPositions>,
    (assets, rings, figures): (Res<SquadAssets>, Res<RingAssets>, Res<FigureAssets>),
    selection: Res<Selection>,
    views: Query<(Entity, &SquadView)>,
    mut existing: Local<Vec<SquadId>>,
) {
    existing.clear();

    for (entity, view) in &views {
        if positions.now.contains_key(&view.0) {
            existing.push(view.0);
        } else {
            commands.entity(entity).despawn();
        }
    }
    existing.sort_unstable();
    for &id in positions.now.keys() {
        if existing.binary_search(&id).is_err()
            && let Some(squad) = game.sim.squad(id)
        {
            let faction = game.sim.player(squad.seat).faction;
            let material = match faction {
                Faction::Ironcrown => &assets.ironcrown,
                Faction::Tidewardens => &assets.tidewardens,
            };
            commands
                .spawn((
                    DespawnOnExit(AppState::Match),
                    SquadView(id),
                    Visibility::Hidden,
                    Mesh3d(assets.mesh.clone()),
                    MeshMaterial3d(material.clone()),
                    RenderLayers::default(),
                ))
                .with_child((
                    Figures::default(),
                    Mesh3d(figures.mesh(Shape::Standing, 5).clone()),
                    figures.material(faction),
                    NotShadowCaster,
                    Visibility::Hidden,
                ))
                .with_child((
                    SelectionRing,
                    rings.ground_ring(rings.selection_ink()),
                    deck_ring(),
                    selection.ring_visibility(id),
                ))
                .with_related::<CompactRingOf>(rings.compact_ring(RING_COLOR));
        }
    }
}

type FigureCameras<'w, 's> =
    Query<'w, 's, (&'static Camera, &'static Transform), (With<OrbitCamera>, Without<Figures>)>;
type FigureSquads<'w, 's> = Query<
    'w,
    's,
    (
        &'static SquadView,
        &'static Transform,
        &'static Visibility,
        &'static mut RenderLayers,
        Option<&'static SquadPick>,
    ),
    Without<Figures>,
>;
type FigureChildren<'w, 's> = Query<
    'w,
    's,
    (
        &'static ChildOf,
        &'static mut Figures,
        &'static mut Mesh3d,
        &'static mut Transform,
        &'static mut Visibility,
    ),
>;

fn update_figures(
    mut commands: Commands,
    (game, assets): (Res<Match>, Res<FigureAssets>),
    motion: Res<gt_settings::ReduceMotion>,
    cameras: FigureCameras,
    surfaces: Query<(&DeckSurface, &Transform), Without<Figures>>,
    mut squads: FigureSquads,
    mut children: FigureChildren,
) {
    let camera = cameras
        .single()
        .ok()
        .map(|(camera, pose)| (camera, GlobalTransform::from(*pose)));
    for (parent, figures, mut mesh, mut transform, mut visibility) in &mut children {
        let Ok((view, pose, sight, mut layers, pick)) = squads.get_mut(parent.parent()) else {
            continue;
        };
        let look = choose_look(
            (&game, &assets, &motion),
            camera.as_ref(),
            surfaces.iter(),
            view.0,
            pose,
            *sight,
            figures,
        );
        let parent = parent.parent();
        if matches!(look, SquadLook::Capsule) {
            layers.set_if_neq(RenderLayers::default());
            if pick.is_some() {
                commands.entity(parent).remove::<SquadPick>();
            }
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        }

        layers.set_if_neq(RenderLayers::none());
        let (anchor, glyph) = if let SquadLook::Group {
            at,
            handle,
            origin,
            rect,
        } = look
        {
            if mesh.0 != *handle {
                mesh.0 = handle.clone();
            }
            transform.set_if_neq(at);
            visibility.set_if_neq(Visibility::Inherited);
            (origin, Some(rect))
        } else {
            // An empty pick blocks capsule fallback when neither look is drawn.
            visibility.set_if_neq(Visibility::Hidden);
            (pose.translation, None)
        };
        sync_figure_pick(&mut commands, parent, pick, view.0, anchor, glyph);
    }
}

enum SquadLook<'a> {
    Capsule,
    Hidden,
    Group {
        at: Transform,
        handle: &'a Handle<Mesh>,
        origin: Vec3,
        rect: Rect,
    },
}

fn choose_look<'a, 'b>(
    (game, assets, motion): (&Match, &'a FigureAssets, &gt_settings::ReduceMotion),
    camera: Option<&(&Camera, GlobalTransform)>,
    surfaces: impl Iterator<Item = (&'b DeckSurface, &'b Transform)>,
    id: SquadId,
    pose: &Transform,
    sight: Visibility,
    figures: Mut<Figures>,
) -> SquadLook<'a> {
    let Some(squad) = game.sim.squad(id) else {
        return SquadLook::Hidden;
    };
    let living = squad.living(game.sim.data().unit(squad.unit));
    if living == 0 {
        return SquadLook::Hidden;
    }
    // Keep the zoom preference current even while fog hides the squad.
    let placement = camera.and_then(|(camera, eye)| figure_placement(camera, eye, pose, figures));
    if sight == Visibility::Hidden {
        return SquadLook::Hidden;
    }
    let (Some((camera, eye)), Some(at)) = (camera, placement) else {
        return SquadLook::Capsule;
    };
    if !figure_visible(camera, eye, pose.translation, surfaces) {
        return SquadLook::Hidden;
    }
    let shape = Shape::for_squad(game, squad, motion);
    let group = pose.mul_transform(at);
    let Some(rect) = assets.glyph(shape, living, camera, eye, group) else {
        return SquadLook::Hidden;
    };
    SquadLook::Group {
        at,
        handle: assets.mesh(shape, living),
        origin: group.translation,
        rect,
    }
}

fn figure_visible<'a>(
    camera: &Camera,
    eye: &GlobalTransform,
    centre: Vec3,
    surfaces: impl Iterator<Item = (&'a DeckSurface, &'a Transform)>,
) -> bool {
    camera
        .world_to_viewport(eye, centre)
        .and_then(|pixel| camera.viewport_to_world(eye, pixel))
        .is_ok_and(|ray| clear_of_decks(ray, centre, surfaces))
}

fn sync_figure_pick(
    commands: &mut Commands,
    parent: Entity,
    pick: Option<&SquadPick>,
    id: SquadId,
    anchor: Vec3,
    glyph: Option<Rect>,
) {
    if !pick.is_some_and(|p| {
        p.id == id
            && p.glyph == glyph
            && (glyph.is_none() || p.anchor == anchor)
            && p.slots.iter().all(Option::is_none)
    }) {
        commands.entity(parent).insert(SquadPick {
            id,
            anchor,
            slots: [None; 5],
            glyph,
        });
    }
}

fn figure_placement(
    camera: &Camera,
    eye: &GlobalTransform,
    squad: &Transform,
    mut figures: Mut<Figures>,
) -> Option<Transform> {
    let pixel_m = soldier_figures::metres_per_pixel(camera, eye, squad.translation)?;
    // Assume a centred capsule. Near the screen edges its height can differ by a few pixels.
    let axis = squad.up().cross(*eye.forward()).length() * CAPSULE_LENGTH_M;
    let capsule_px = (axis + 2.0 * CAPSULE_RADIUS_M) / pixel_m;
    let mut next = *figures;
    let preferred = next.prefer_figures(capsule_px);
    figures.set_if_neq(next);
    if !preferred {
        return None;
    }
    soldier_figures::placement(pixel_m, eye, squad, CAPSULE_LIFT_M)
}

fn sync_visibility(game: Res<Match>, mut squads: Query<(&SquadView, &mut Visibility)>) {
    for (view, mut visibility) in &mut squads {
        visibility.set_if_neq(if game.sim.sees(game.human, view.0) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

fn spawn_fog(
    game: Res<Match>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    for island in game.sim.islands() {
        let mut image = Image::new_fill(
            Extent3d {
                width: u32::from(island.cols),
                height: u32::from(island.rows),
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            &[0, 0, 0, 0],
            TextureFormat::Rgba8Unorm,
            RenderAssetUsages::default(),
        );
        image.sampler = ImageSampler::linear();
        let material = materials.add(StandardMaterial {
            base_color_texture: Some(images.add(image)),
            unlit: true,
            fog_enabled: false,
            alpha_mode: AlphaMode::Blend,
            ..default()
        });
        let mesh = Plane3d::default()
            .mesh()
            .size(metres(island.size.x), metres(island.size.y));
        commands.spawn((
            FogView(island.id),
            DespawnOnExit(AppState::Match),
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(material),
            Transform::from_xyz(
                metres(island.centre.x),
                metres(island.deck_alt) + FOG_LIFT_M,
                metres(island.centre.y),
            ),
            NotShadowCaster,
            Pickable::IGNORE,
        ));
    }
}

pub(crate) fn fog_viewers(sim: &Sim, seat: Seat) -> Vec<Viewer> {
    sim.squads()
        .filter(|squad| {
            squad.seat == seat
                && matches!(
                    squad.place,
                    Place::Ground {
                        layer: Layer::Deck,
                        ..
                    }
                )
        })
        .map(|squad| Viewer {
            at: to_world(sim.world_pos(squad)).to_array(),
            sight: sim.data().unit(squad.unit).sight_m as f32,
        })
        .collect()
}

fn sync_fog(
    game: Res<Match>,
    mut last_sample: Local<Option<(Seat, Tick)>>,
    views: Query<(Ref<FogView>, &MeshMaterial3d<StandardMaterial>)>,
    materials: Res<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let sim = &game.sim;
    let sample = (
        game.human,
        sim.tick() / sim.data().balance.vision.every_ticks,
    );
    let refresh = last_sample.replace(sample) != Some(sample);
    if !refresh && !views.iter().any(|(view, _)| view.is_added()) {
        return;
    }
    let viewers = fog_viewers(sim, game.human);
    for (view, material) in &views {
        let island = &sim.islands()[usize::from(view.0.0)];
        let north_west = [
            metres(island.centre.x - island.size.x / 2),
            metres(island.deck_alt),
            metres(island.centre.y - island.size.y / 2),
        ];
        let gone: Vec<_> = island
            .sections
            .map(|id| &sim.sections()[usize::from(id.0)])
            .into_iter()
            .filter(|section| !section.attached())
            .map(|section| {
                let cells = section.cells;
                [cells.min.col, cells.min.row, cells.cols, cells.rows]
            })
            .collect();
        let alpha = fog::mask(island.cols, island.rows, north_west, &viewers, &gone);
        let material = materials.get(&material.0).expect("fog material");
        let texture = material.base_color_texture.as_ref().expect("fog texture");
        let mut image = images.get_mut(texture).expect("fog image");
        let pixels = image.data.as_mut().expect("CPU-side fog pixels");
        for (pixel, alpha) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(alpha) {
            pixel[3] = alpha;
        }
    }
}

fn position_squads(
    game: Res<Match>,
    positions: Res<TickPositions>,
    time: Res<Time<Fixed>>,
    sections: Query<(&SectionView, &Transform), Without<SquadView>>,
    mut squads: Query<(&SquadView, &mut Transform)>,
) {
    let sim = &game.sim;
    let t = time.overstep_fraction();
    for (view, mut transform) in &mut squads {
        let Some(squad) = sim.squad(view.0) else {
            continue;
        };
        let Place::Ground { island, layer, pos } = squad.place else {
            continue;
        };
        let cell = sim
            .grid(island, layer)
            .cell_at(pos)
            .expect("ground squad on grid");
        let id = section_of(&sim.islands()[usize::from(island.0)], cell);
        let Some((_, section)) = sections.iter().find(|(view, _)| view.0 == id) else {
            continue;
        };
        let at = lerp_world(positions.prev[&view.0], positions.now[&view.0], t);
        let offset = at - section.translation;
        let local = Vec3::new(offset.x, CAPSULE_LIFT_M, offset.z);
        transform.set_if_neq(section.mul_transform(Transform::from_translation(local)));
    }
}

fn section_lean(sim: &Sim, section: &Section) -> f32 {
    let lost = sim
        .pillars()
        .iter()
        .filter(|pillar| pillar.section == section.id && !pillar.body.alive())
        .count();
    lean_rad(section.half, lost, sim.data().balance.fall.lean_mdeg)
}

fn capture_before_step(game: Res<Match>, mut before: ResMut<BeforeStep>) {
    let sim = &game.sim;
    // The battle presents the Deck layer until the Underside view lands.
    before.sample = StepSample::from_sim(sim, game.human, Layer::Deck);
    before.section_leans.clear();
    before.section_leans.extend(
        sim.sections()
            .iter()
            .map(|section| section_lean(sim, section)),
    );
}

fn capture_falls(
    game: Res<Match>,
    before: Res<BeforeStep>,
    mut commands: Commands,
    mut views: FallViews,
) {
    let sim = &game.sim;
    let stepped = sim.tick() != before.sample.tick;
    for (entity, view, track) in &mut views {
        let index = usize::from(view.0.0);
        let section = &sim.sections()[index];
        let SectionState::Falling { alt, speed } = section.state else {
            continue;
        };
        // A step subtracts its final speed from altitude. A skipped step holds both samples.
        let descent = if stepped { speed } else { 0 };
        if let Some(mut track) = track {
            let lean = track.last_lean;
            *track = FallTrack::new(alt, descent, lean, lean);
        } else {
            // Pending damage can still drain after detachment. Keep the lean from this tick.
            let lean = section_lean(sim, section);
            commands.entity(entity).insert(FallTrack::new(
                alt,
                descent,
                before.section_leans[index],
                lean,
            ));
        }
    }
}

fn sync_section_views(
    game: Res<Match>,
    time: Res<Time<Fixed>>,
    mut commands: Commands,
    mut views: SectionViews,
) {
    let sim = &game.sim;
    let t = time.overstep_fraction();
    for (entity, view, mut transform, track) in &mut views {
        let section = &sim.sections()[usize::from(view.0.0)];
        match section.state {
            SectionState::Stable | SectionState::Countdown { .. } => {
                let leaning =
                    transform.with_rotation(Quat::from_rotation_x(section_lean(sim, section)));
                transform.set_if_neq(leaning);
            }
            SectionState::Falling { alt, speed } => {
                let track = track.copied().unwrap_or_else(|| {
                    let lean = section_lean(sim, section);
                    FallTrack::new(alt, speed, lean, lean)
                });
                transform.translation.y = mix(track.prev_m, track.last_m, t);
                transform.rotation =
                    Quat::from_rotation_x(mix(track.prev_lean, track.last_lean, t));
            }
            SectionState::Gone => commands.entity(entity).despawn(),
        }
    }
}

fn sync_tide(
    game: Res<Match>,
    before: Res<BeforeStep>,
    time: Res<Time<Fixed>>,
    mut commands: Commands,
    mut planes: TidePlanes,
    mut lines: Query<(Entity, &DropLineView, &mut Transform, &mut Visibility)>,
) {
    let sim = &game.sim;
    let prev = tide::surface(&sim.data().balance.tide, before.sample.tick);
    let surface = mix(
        metres(prev),
        metres(sim.tide_surface()),
        time.overstep_fraction(),
    );
    for mut plane in &mut planes {
        plane
            .reborrow()
            .map_unchanged(|plane| &mut plane.translation.y)
            .set_if_neq(surface);
    }

    for (entity, view, mut transform, mut visibility) in &mut lines {
        let island = &sim.islands()[usize::from(view.0.0)];
        if island.swallowed {
            commands.entity(entity).despawn();
        } else if let Some((y, length)) = drop_line(metres(island.deck_alt), surface) {
            let mut hanging = *transform;
            hanging.translation.y = y;
            hanging.scale.y = length;
            transform.set_if_neq(hanging);
            visibility.set_if_neq(Visibility::Inherited);
        } else {
            visibility.set_if_neq(Visibility::Hidden);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::time::Duration;

    use af_home::rate::HomeSpeed;
    use af_sim::{
        Action, Cell, Dest, LossCause, PillarId, SectionId, Target,
        data::GameData,
        trace::{Scenario, ScriptedHit, SquadSpawn},
    };
    use bevy::{
        camera::{CameraProjection, RenderTargetInfo, primitives::MeshAabb},
        ecs::system::RunSystemOnce,
        time::TimeUpdateStrategy,
    };
    use gt_settings::{OpenSettings, SettingsOpen};

    use super::*;
    use crate::{
        camera::MAX_ZOOM_M,
        driver::{BattlePace, LookAt},
        pause::MatchPhase,
        scene::{PillarView, PylonView, RockView},
        soldier_events::Casualty,
        soldier_proxy::SlotEnvelope,
        tests::{FRAME, SKELETON_SCENARIO, Scratch, app, game_app, sight_scenario},
    };

    const FALL_SCENARIO: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../data/scenarios/sink_flood_and_fall.ron"
    );

    fn fall_app(scratch: &Scratch) -> App {
        let mut app = game_app(scratch, &["--scenario", FALL_SCENARIO]);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        app.update();
        app
    }

    fn advance(app: &mut App, tick: Tick) {
        let sim = &mut app.world_mut().resource_mut::<Match>().sim;
        while sim.tick() < tick {
            sim.step(&[]);
        }
        app.update();
    }

    fn root(app: &mut App, id: SectionId) -> Option<(Entity, Transform)> {
        let world = app.world_mut();
        let mut roots = world.query::<(Entity, &SectionView, &Transform)>();
        roots
            .iter(world)
            .find_map(|(entity, view, transform)| (view.0 == id).then_some((entity, *transform)))
    }

    fn line(app: &mut App, id: IslandId) -> Option<(Transform, Visibility)> {
        let world = app.world_mut();
        let mut lines = world.query::<(&DropLineView, &Transform, &Visibility)>();
        lines
            .iter(world)
            .find_map(|(view, at, visibility)| (view.0 == id).then_some((*at, *visibility)))
    }

    fn tide_plane_y(app: &mut App) -> f32 {
        let world = app.world_mut();
        let mut planes = world.query_filtered::<&Transform, With<TidePlaneView>>();
        planes.single(world).unwrap().translation.y
    }

    #[test] // Req 47
    fn vigils_south_section_leans_once_a_pillar_is_lost_and_the_sinks_north_does_not() {
        let scratch = Scratch::new("section-lean");
        let mut app = fall_app(&scratch);
        advance(&mut app, 899);
        assert_eq!(
            root(&mut app, SectionId(5)).unwrap().1.rotation,
            Quat::IDENTITY
        );
        advance(&mut app, 901);
        assert_eq!(
            root(&mut app, SectionId(5)).unwrap().1.rotation,
            Quat::from_rotation_x(3.0_f32.to_radians())
        );
        assert_eq!(
            root(&mut app, SectionId(12)).unwrap().1.rotation,
            Quat::IDENTITY
        );
    }

    fn sight_app(scratch: &Scratch, holder: Seat) -> App {
        let mut app = game_app(scratch, &["--scenario", FALL_SCENARIO]);
        {
            let mut game = app.world_mut().resource_mut::<Match>();
            let scenario = &mut game.log.setup.scenario;
            // 42 m from the Bulwark and within 40 m of the north Pylon.
            scenario.squads[1].at.cell.col = 26;
            scenario.holders = vec![(af_sim::AnchorId(14), holder)];
            game.sim = Sim::new(GameData::builtin(), &game.log.setup).unwrap();
        }
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        app.update();
        app.world_mut().write_message(crate::driver::LookAt {
            x_m: -22.0,
            y_m: 155.0,
            distance_m: crate::camera::MIN_ZOOM_M,
        });
        app.update();
        app
    }

    fn enemy_visibility(app: &mut App) -> Visibility {
        let world = app.world_mut();
        let orbit = world.query::<&OrbitCamera>().single(world).unwrap();
        assert_eq!(orbit.0.distance, crate::camera::MIN_ZOOM_M);
        squad_visibility(app, 2)
    }

    fn squad_visibility(app: &mut App, id: u32) -> Visibility {
        let world = app.world_mut();
        *world
            .query::<(&SquadView, &Visibility)>()
            .iter(world)
            .find(|(view, _)| view.0 == SquadId(id))
            .unwrap()
            .1
    }

    fn squad_materials(app: &mut App) -> BTreeMap<SquadId, AssetId<StandardMaterial>> {
        let world = app.world_mut();
        world
            .query::<(&SquadView, &MeshMaterial3d<StandardMaterial>)>()
            .iter(world)
            .map(|(view, material)| (view.0, material.0.id()))
            .collect()
    }

    #[test]
    fn squad_materials_are_shared_by_faction_and_keep_their_tint_when_sight_changes() {
        use Visibility::{Hidden, Inherited};

        let scratch = Scratch::new("squad-material-seat-switch");
        let scenario = sight_scenario(&scratch);
        let mut app = app(&scratch, &["--scenario", scenario.to_str().unwrap()]);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));

        assert_eq!(squad_visibility(&mut app, 1), Inherited);
        assert_eq!(squad_visibility(&mut app, 2), Inherited);
        let original = squad_materials(&mut app);
        let ironcrown = original[&SquadId(1)];
        let tidewardens = original[&SquadId(2)];
        assert_ne!(ironcrown, tidewardens);
        assert_eq!(original[&SquadId(5)], ironcrown);
        for id in [3, 4] {
            assert_eq!(original[&SquadId(id)], tidewardens);
        }
        let materials = app.world().resource::<Assets<StandardMaterial>>();
        assert_eq!(
            materials.get(ironcrown).unwrap().base_color,
            IRONCROWN_PYLON
        );
        assert_eq!(
            materials.get(tidewardens).unwrap().base_color,
            TIDEWARDEN_PYLON,
        );

        let tick = app.world().resource::<Match>().sim.tick();
        for (seat, fourth, fifth) in [
            (Seat::West, Hidden, Inherited),
            (Seat::East, Inherited, Hidden),
            (Seat::West, Hidden, Inherited),
        ] {
            app.world_mut().resource_mut::<Match>().human = seat;
            app.update();
            assert_eq!(app.world().resource::<Match>().sim.tick(), tick);
            assert_eq!(squad_visibility(&mut app, 4), fourth);
            assert_eq!(squad_visibility(&mut app, 5), fifth);
            assert_eq!(squad_materials(&mut app), original);
        }
    }

    #[test]
    fn squad_capsules_spawn_in_the_owners_faction_colors_with_reversed_factions() {
        let scratch = Scratch::new("squad-material-spawn-owner");
        let mut app = game_app(&scratch, &["--scenario", FALL_SCENARIO]);
        let mut data = GameData::builtin();
        // Reverse the home factions while leaving the scenario's seats and unit types in place.
        for island in &mut data.map.islands {
            island.faction = match island.home_of {
                Some(Seat::West) => Some(Faction::Tidewardens),
                Some(Seat::East) => Some(Faction::Ironcrown),
                None => None,
            };
        }
        {
            let mut game = app.world_mut().resource_mut::<Match>();
            game.sim = Sim::new(data, &game.log.setup).unwrap();
            game.human = Seat::East;
        }
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        app.update();

        assert_eq!(squad_visibility(&mut app, 1), Visibility::Hidden);
        assert_eq!(squad_visibility(&mut app, 2), Visibility::Inherited);
        let squads = squad_materials(&mut app);
        let materials = app.world().resource::<Assets<StandardMaterial>>();
        for (id, color) in [(1, TIDEWARDEN_PYLON), (2, IRONCROWN_PYLON)] {
            assert_eq!(
                materials.get(squads[&SquadId(id)]).unwrap().base_color,
                color
            );
        }
    }

    fn fog_alpha(app: &mut App, island: IslandId, col: usize, row: usize) -> u8 {
        let world = app.world_mut();
        let (_, material) = world
            .query::<(&FogView, &MeshMaterial3d<StandardMaterial>)>()
            .iter(world)
            .find(|(view, _)| view.0 == island)
            .unwrap();
        let materials = world.resource::<Assets<StandardMaterial>>();
        let material = materials.get(&material.0).unwrap();
        let images = world.resource::<Assets<Image>>();
        let image = images
            .get(material.base_color_texture.as_ref().unwrap())
            .unwrap();
        let width = image.texture_descriptor.size.width as usize;
        image.data.as_ref().unwrap()[4 * (row * width + col) + 3]
    }

    #[test]
    fn hiding_and_fog_follow_the_humans_seat_without_a_fixed_step() {
        use Visibility::{Hidden, Inherited};

        let scratch = Scratch::new("fog-seat-switch");
        let scenario = sight_scenario(&scratch);
        let mut app = app(&scratch, &["--scenario", scenario.to_str().unwrap()]);
        let tick = app.world().resource::<Match>().sim.tick();
        assert!(tick > 0);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        let island = IslandId(1);

        let west = [Inherited, Inherited, Inherited, Hidden, Inherited];
        let east = [Inherited, Inherited, Inherited, Inherited, Hidden];
        for (seat, visibility, west_alpha, east_alpha) in [
            (Seat::West, west, 0, fog::FOG_ALPHA),
            (Seat::East, east, fog::FOG_ALPHA, 0),
            (Seat::West, west, 0, fog::FOG_ALPHA),
        ] {
            app.world_mut().resource_mut::<Match>().human = seat;
            app.update();
            assert_eq!(app.world().resource::<Match>().sim.tick(), tick);
            for (id, expected) in (1..=5).zip(visibility) {
                assert_eq!(squad_visibility(&mut app, id), expected, "{seat:?} {id}");
            }
            assert_eq!(fog_alpha(&mut app, island, 5, 37), west_alpha);
            assert_eq!(fog_alpha(&mut app, island, 31, 43), east_alpha);
        }
    }

    #[test]
    fn visibility_follows_sim_sight_and_fog_refreshes_on_vision_intervals() {
        let scratch = Scratch::new("sight-interval");
        let mut app = sight_app(&scratch, Seat::East);
        assert_eq!(enemy_visibility(&mut app), Visibility::Hidden);
        let island = IslandId(6);
        assert_eq!(fog_alpha(&mut app, island, 5, 32), 0);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
        let walk_to = |col| Action::Move {
            squads: vec![SquadId(1)],
            to: Dest {
                island: IslandId(6),
                layer: Layer::Deck,
                cell: Cell { col, row: 12 },
            },
            attack: false,
        };
        app.world_mut()
            .resource_mut::<Match>()
            .outbox
            .push(walk_to(6));
        for tick in 1..=21 {
            app.update();
            assert_eq!(app.world().resource::<Match>().sim.tick(), tick);
            if tick == 4 {
                assert_eq!(fog_alpha(&mut app, island, 5, 32), 0);
            }
            if tick == 5 {
                assert_eq!(fog_alpha(&mut app, island, 5, 32), fog::FOG_ALPHA);
                assert_eq!(fog_alpha(&mut app, island, 6, 12), 0);
            }
            if tick == 15 {
                app.world_mut()
                    .resource_mut::<Match>()
                    .outbox
                    .push(walk_to(5));
            }
            // Sim samples before movement and publishes the result on the completed tick.
            let expected = if (16..21).contains(&tick) {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            assert_eq!(enemy_visibility(&mut app), expected, "tick {tick}");
        }
    }

    #[test]
    fn a_friendly_pylon_does_not_override_sampled_sight() {
        let scratch = Scratch::new("sight-pylon");
        let mut app = sight_app(&scratch, Seat::West);
        advance(&mut app, 1);
        assert_eq!(enemy_visibility(&mut app), Visibility::Hidden);
        assert_eq!(fog_alpha(&mut app, IslandId(6), 26, 12), fog::FOG_ALPHA);
    }

    #[test]
    fn zooming_to_an_unseen_enemy_does_not_reveal_it() {
        let scratch = Scratch::new("close-hidden");
        let mut app = fall_app(&scratch);
        let sim = &app.world().resource::<Match>().sim;
        let enemy = SquadId(2);
        let at = to_world(sim.world_pos(sim.squad(enemy).unwrap()));
        for distance_m in [crate::camera::MAX_ZOOM_M, crate::camera::MIN_ZOOM_M] {
            app.world_mut().write_message(crate::driver::LookAt {
                x_m: at.x,
                y_m: at.z,
                distance_m,
            });
            app.update();
            let world = app.world_mut();
            let mut views = world.query::<(&SquadView, &Visibility)>();
            let mut visibility = |id| views.iter(world).find(|(view, _)| view.0 == id).unwrap().1;
            assert_eq!(*visibility(SquadId(1)), Visibility::Inherited);
            assert_eq!(*visibility(enemy), Visibility::Hidden);
        }
    }

    #[test]
    fn the_selected_ring_stays_above_vigils_leaning_south_section() {
        let scratch = Scratch::new("ring-on-lean");
        let mut app = game_app(&scratch, &["--scenario", FALL_SCENARIO]);
        {
            let mut game = app.world_mut().resource_mut::<Match>();
            let squads = &mut game.log.setup.scenario.squads;
            squads.truncate(1);
            squads[0].at = Dest {
                island: IslandId(2),
                layer: Layer::Deck,
                cell: Cell { col: 14, row: 17 },
            };
            game.sim = Sim::new(GameData::builtin(), &game.log.setup).unwrap();
        }
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        app.update();
        app.world_mut()
            .resource_mut::<Selection>()
            .0
            .push(SquadId(1));
        advance(&mut app, 901);

        let (_, section) = root(&mut app, SectionId(5)).unwrap();
        assert_eq!(
            section.rotation,
            Quat::from_rotation_x(3.0_f32.to_radians())
        );
        let world = app.world_mut();
        let (ring, visibility, material) = world
            .query_filtered::<(
                &GlobalTransform,
                &Visibility,
                &MeshMaterial3d<StandardMaterial>,
            ), With<SelectionRing>>()
            .single(world)
            .unwrap();
        assert_eq!(*visibility, Visibility::Inherited);
        let material = world
            .resource::<Assets<StandardMaterial>>()
            .get(&material.0)
            .unwrap();
        assert!(material.unlit && material.depth_bias > 0.0);
        let normal = section.rotation * Vec3::Y;
        for edge in [-RING_OUTER_RADIUS_M, RING_OUTER_RADIUS_M] {
            let point = ring.transform_point(Vec3::Y * edge);
            let height = (point - section.translation).dot(normal);
            assert!((height - RING_LIFT_M).abs() < 1e-3, "{height}");
        }
    }

    pub(crate) fn set_viewport(world: &mut World, physical_size: UVec2, scale_factor: f32) {
        let (mut camera, projection) = world
            .query_filtered::<(&mut Camera, &Projection), With<OrbitCamera>>()
            .single_mut(world)
            .unwrap();
        let Projection::Perspective(projection) = projection else {
            panic!("expected a perspective orbit camera");
        };
        let mut projection = projection.clone();
        projection.update(physical_size.x as f32, physical_size.y as f32);
        camera.computed.clip_from_view = projection.get_clip_from_view();
        camera.computed.target_info = Some(RenderTargetInfo {
            physical_size,
            scale_factor,
        });
    }

    fn projected_squad(scratch: &Scratch, size: UVec2) -> App {
        use bevy::window::{PrimaryWindow, WindowResolution};

        let mut app = game_app(scratch, &["--scenario", SKELETON_SCENARIO]);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        let window = app
            .world_mut()
            .spawn((Window::default(), PrimaryWindow))
            .id();
        app.update();
        app.update();
        let world = app.world_mut();
        let mut window = world.get_mut::<Window>(window).unwrap();
        window.focused = true;
        window.resolution = WindowResolution::new(size.x, size.y);
        set_viewport(world, size, 1.);
        world.write_message(LookAt {
            x_m: -601.,
            y_m: -1.,
            distance_m: MAX_ZOOM_M,
        });
        app.update();
        app.update();
        app
    }

    fn figures_drawn(world: &mut World) -> bool {
        let layers = world
            .query_filtered::<&RenderLayers, With<SquadView>>()
            .single(world)
            .unwrap();
        let capsule = layers.intersects(&RenderLayers::default());
        let child = world
            .query_filtered::<&Visibility, With<Figures>>()
            .single(world)
            .unwrap();
        let figures = *child == Visibility::Inherited;
        assert_ne!(capsule, figures);
        let pick = world
            .query_filtered::<Option<&SquadPick>, With<SquadView>>()
            .single(world)
            .unwrap();
        assert_eq!(pick.is_some(), figures);
        if let Some(pick) = pick {
            assert!(pick.glyph.is_some());
        }
        figures
    }

    #[test]
    fn figures_clip_at_all_four_edges_even_when_the_centre_is_outside() {
        let scratch = Scratch::new("figures-edges");
        let mut app = projected_squad(&scratch, UVec2::new(1280, 720));
        let (_, centre) = view(&mut app);
        let world = app.world_mut();
        for pixel in [
            Vec2::new(-1., 360.),
            Vec2::new(1281., 360.),
            Vec2::new(640., -1.),
            Vec2::new(640., 721.),
        ] {
            let mut cameras =
                world.query_filtered::<(&Camera, &mut Transform), With<OrbitCamera>>();
            let (camera, mut pose) = cameras.single_mut(world).unwrap();
            let rotation = Quat::from_rotation_x(-80_f32.to_radians());
            let origin = GlobalTransform::from(Transform::from_rotation(rotation));
            let ray = camera.viewport_to_world(&origin, pixel).unwrap();
            *pose =
                Transform::from_rotation(rotation).with_translation(centre - ray.get_point(400.));
            let eye = GlobalTransform::from(*pose);
            let projected = camera.world_to_viewport(&eye, centre).unwrap();
            assert!(projected.abs_diff_eq(pixel, 0.01));
            let marker =
                |figures| compact_ring_position(camera, &eye, centre, figures, std::iter::empty());
            assert!(marker(true).unwrap().abs_diff_eq(pixel, 0.01));
            assert!(marker(false).is_none());
            world.run_system_once(update_figures).unwrap();
            assert!(figures_drawn(world), "{pixel:?}");
        }
    }

    #[test]
    fn a_foreground_deck_hides_even_the_lifted_group() {
        let scratch = Scratch::new("figures-occlusion");
        let mut app = projected_squad(&scratch, UVec2::new(1280, 720));
        assert!(figures_drawn(app.world_mut()));
        let (parent, centre) = view(&mut app);
        let world = app.world_mut();
        let group = world
            .query_filtered::<&GlobalTransform, With<Figures>>()
            .single(world)
            .unwrap();
        let halfway = centre.lerp(group.translation(), 0.5);
        assert!(halfway.y > centre.y);
        world.spawn((
            DeckSurface {
                island: IslandId(1),
                centre: Vec2::ZERO,
                half: Vec2::splat(10.),
            },
            Transform::from_translation(halfway),
        ));
        world.run_system_once(update_figures).unwrap();
        let child = world
            .query_filtered::<&Visibility, With<Figures>>()
            .single(world)
            .unwrap();
        assert_eq!(*child, Visibility::Hidden);
        let pick = world.get::<SquadPick>(parent).unwrap();
        assert!(pick.glyph.is_none() && pick.slots.iter().all(Option::is_none));
        assert_eq!(pick.footprint_radius(Vec3::Y), None);
        assert_eq!(
            *world.get::<RenderLayers>(parent).unwrap(),
            RenderLayers::none()
        );
        world.resource_mut::<Selection>().0.push(SquadId(1));
        app.update();
        assert_rings(app.world_mut(), false, false);
    }

    fn marching_squad(scratch: &Scratch) -> App {
        let mut app = projected_squad(scratch, UVec2::new(1280, 720));
        app.world_mut()
            .resource_mut::<Match>()
            .outbox
            .push(Action::Move {
                squads: vec![SquadId(1)],
                to: Dest {
                    island: IslandId(0),
                    layer: Layer::Deck,
                    cell: Cell { col: 90, row: 64 },
                },
                attack: false,
            });
        app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
        for _ in 0..3 {
            app.update();
        }
        app
    }

    #[test]
    fn a_hidden_march_keeps_the_empty_pick_until_the_first_visible_frame() {
        let scratch = Scratch::new("figures-hidden-march");
        let mut app = marching_squad(&scratch);
        app.world_mut().resource_mut::<Match>().human = Seat::East;
        app.update();
        let (parent, before) = view(&mut app);
        let empty_pick_tick = |app: &App| {
            let pick = app.world().entity(parent).get_ref::<SquadPick>().unwrap();
            assert!(pick.glyph.is_none() && pick.slots.iter().all(Option::is_none));
            pick.last_changed()
        };
        let changed = empty_pick_tick(&app);
        app.update();
        assert_ne!(view(&mut app).1, before);
        assert_eq!(empty_pick_tick(&app), changed);

        app.world_mut().resource_mut::<Match>().human = Seat::West;
        app.update();
        assert!(figures_drawn(app.world_mut()));
    }

    #[test]
    fn a_paused_march_keeps_its_step_and_reduce_motion_holds_one_pose() {
        let scratch = Scratch::new("figures-march");
        let mut app = marching_squad(&scratch);
        let check_pose = |app: &mut App, shape| {
            let world = app.world_mut();
            assert!(figures_drawn(world));
            let mesh = world
                .query_filtered::<&Mesh3d, With<Figures>>()
                .single(world)
                .unwrap();
            assert_eq!(&mesh.0, world.resource::<FigureAssets>().mesh(shape, 5));
        };
        check_pose(&mut app, Shape::Left);
        for _ in 0..5 {
            app.update();
        }
        check_pose(&mut app, Shape::Right);
        let game = app.world().resource::<Match>();
        let tick = game.sim.tick();
        let mut pinned = game.sim.squad(SquadId(1)).unwrap().clone();
        pinned.suppression = i64::MAX;
        assert_eq!(Shape::for_squad(game, &pinned, &default()), Shape::Crouched);
        app.world_mut()
            .resource_mut::<NextState<MatchPhase>>()
            .set(MatchPhase::PauseMenu);
        for _ in 0..9 {
            app.update();
            assert_eq!(app.world().resource::<Match>().sim.tick(), tick);
            check_pose(&mut app, Shape::Right);
        }
        app.world_mut()
            .resource_mut::<gt_settings::ReduceMotion>()
            .setting = true;
        app.update();
        check_pose(&mut app, Shape::Left);
    }

    #[test]
    fn slow_zoom_crosses_each_logical_threshold_once() {
        let scratch = Scratch::new("figures-zoom");
        for height in [720, 1080] {
            let size = UVec2::new(height * 16 / 9, height);
            for scale in [1_u32, 2] {
                let mut app = projected_squad(&scratch, size);
                let (_, centre) = view(&mut app);
                let world = app.world_mut();
                set_viewport(world, size * scale, scale as f32);
                // At 60 degrees the 3 m axis contributes 1.5 m beside the diameter.
                let focal_px = height as f32 * 0.5 / 22.5_f32.to_radians().tan();
                let mut zoom = |px: f32| {
                    set_figure_depth(world, centre, 4.5 * focal_px / px);
                    figures_drawn(world)
                };
                for outward in [true, false] {
                    let mut previous = zoom(if outward { 19. } else { 15. });
                    assert_ne!(previous, outward);
                    let mut changes = 0;
                    for step in 0..40 {
                        let delta = (step as f32 + 0.5) / 10.;
                        let px = if outward { 19. - delta } else { 15. + delta };
                        let current = zoom(px);
                        assert_eq!(current, px < if outward { 16. } else { 18. });
                        changes += usize::from(previous != current);
                        previous = current;
                    }
                    assert_eq!(changes, 1);
                    for px in [17., 17., 16.1, 17.9, 17.] {
                        assert_eq!(zoom(px), previous);
                    }
                }
            }
        }
    }

    fn set_figure_depth(world: &mut World, centre: Vec3, depth: f32) {
        let rotation = Quat::from_rotation_x(-60_f32.to_radians());
        let mut cameras = world.query_filtered::<&mut Transform, With<OrbitCamera>>();
        *cameras.single_mut(world).unwrap() = Transform::from_rotation(rotation)
            .with_translation(centre + rotation * Vec3::Z * depth);
        world.run_system_once(update_figures).unwrap();
    }

    #[test]
    fn deck_lean_changes_the_projected_axis_and_a_low_eye_can_force_the_capsule() {
        let scratch = Scratch::new("figures-lean");
        let mut app = projected_squad(&scratch, UVec2::new(1280, 720));
        let (parent, centre) = view(&mut app);
        let world = app.world_mut();
        for (lean, expected) in [(-3_f32, false), (3., true)] {
            world.get_mut::<Transform>(parent).unwrap().rotation =
                Quat::from_rotation_x(lean.to_radians());
            set_figure_depth(world, centre, 200.);
            assert!(!figures_drawn(world));
            set_figure_depth(world, centre, 245.);
            assert_eq!(figures_drawn(world), expected);
        }

        world.get_mut::<Transform>(parent).unwrap().rotation = Quat::IDENTITY;
        let mut cameras = world.query_filtered::<&mut Transform, With<OrbitCamera>>();
        *cameras.single_mut(world).unwrap() =
            Transform::from_translation(centre + Vec3::new(0., -2.5, 1000.))
                .looking_at(centre, Vec3::Y);
        world.run_system_once(update_figures).unwrap();
        assert!(!figures_drawn(world));
    }

    #[test]
    fn failed_projection_preserves_both_choices_in_the_gap() {
        let scratch = Scratch::new("figures-projection");
        let size = UVec2::new(1280, 720);
        let mut app = projected_squad(&scratch, size);
        let (_, centre) = view(&mut app);
        let world = app.world_mut();
        for (depth, expected) in [(250., true), (210., false)] {
            set_figure_depth(world, centre, depth);
            assert_eq!(figures_drawn(world), expected);
            set_figure_depth(world, centre, -230.);
            assert!(!figures_drawn(world));
            set_figure_depth(world, centre, 230.);
            assert_eq!(figures_drawn(world), expected);
            world
                .query_filtered::<&mut Camera, With<OrbitCamera>>()
                .single_mut(world)
                .unwrap()
                .computed
                .target_info = None;
            world.run_system_once(update_figures).unwrap();
            assert!(!figures_drawn(world));
            set_viewport(world, size, 1.);
            world.run_system_once(update_figures).unwrap();
            assert_eq!(figures_drawn(world), expected);
        }
    }

    #[test]
    fn clicks_drag_boxes_rings_and_orders_agree_across_the_border() {
        use crate::{input::OnScreenSquads, tests::mouse};
        use bevy::{input::ButtonState, window::PrimaryWindow};

        let scratch = Scratch::new("figures-pick");
        let select = |distance_m, figures: bool| {
            let mut app = projected_squad(&scratch, UVec2::new(1280, 720));
            app.world_mut().write_message(LookAt {
                x_m: -601.,
                y_m: -1.,
                distance_m,
            });
            app.update();
            app.update();
            assert_eq!(figures_drawn(app.world_mut()), figures);
            let at = app.world().resource::<OnScreenSquads>().0[0].at;
            let cursor = |app: &mut App, point| {
                let world = app.world_mut();
                world
                    .query_filtered::<&mut Window, With<PrimaryWindow>>()
                    .single_mut(world)
                    .unwrap()
                    .set_cursor_position(Some(point));
            };
            cursor(&mut app, at);
            mouse(&mut app, MouseButton::Left, ButtonState::Pressed);
            mouse(&mut app, MouseButton::Left, ButtonState::Released);
            app.update();
            assert_eq!(app.world().resource::<Selection>().0, [SquadId(1)]);
            assert_rings(app.world_mut(), !figures, figures);
            app.world_mut().resource_mut::<Selection>().0.clear();
            cursor(&mut app, at - Vec2::splat(22.));
            mouse(&mut app, MouseButton::Left, ButtonState::Pressed);
            app.update();
            cursor(&mut app, at + Vec2::splat(22.));
            app.update();
            mouse(&mut app, MouseButton::Left, ButtonState::Released);
            app.update();
            assert_eq!(app.world().resource::<Selection>().0, [SquadId(1)]);
            let world = app.world_mut();
            let (camera, eye) = world
                .query_filtered::<(&Camera, &GlobalTransform), With<OrbitCamera>>()
                .single(world)
                .unwrap();
            let target = camera
                .world_to_viewport(eye, Vec3::new(-581., 460., -1.))
                .unwrap();
            cursor(&mut app, target);
            mouse(&mut app, MouseButton::Right, ButtonState::Pressed);
            mouse(&mut app, MouseButton::Right, ButtonState::Released);
            app.update();
            assert_eq!(
                app.world().resource::<Match>().outbox,
                [Action::Move {
                    squads: vec![SquadId(1)],
                    to: Dest {
                        island: IslandId(0),
                        layer: Layer::Deck,
                        cell: Cell { col: 74, row: 64 },
                    },
                    attack: false,
                }]
            );
        };
        select(218., false);
        select(250., true);
    }

    fn flooding_squad(scratch: &Scratch, distance_m: f32) -> (App, Entity) {
        let mut app = game_app(scratch, &["--scenario", FALL_SCENARIO]);
        {
            let mut game = app.world_mut().resource_mut::<Match>();
            let setup = &mut game.log.setup;
            setup.scenario.squads.truncate(1);
            setup.scenario.start_tick = 3351;
            setup.scenario.hits.clear();
            let mut data = GameData::builtin();
            data.balance.tide.flood_hp_per_s = 2800;
            game.sim = Sim::new(data, setup).unwrap();
        }
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        app.update();
        set_viewport(app.world_mut(), UVec2::new(1280, 720), 1.);
        let (parent, centre) = view(&mut app);
        app.world_mut().write_message(LookAt {
            x_m: centre.x,
            y_m: centre.z,
            distance_m,
        });
        app.update();
        (app, parent)
    }

    fn flood_click_window(world: &mut World) -> Entity {
        use bevy::window::{PrimaryWindow, WindowResolution};

        world
            .spawn((
                Window {
                    focused: true,
                    resolution: WindowResolution::new(1280, 720),
                    ..default()
                },
                PrimaryWindow,
            ))
            .id()
    }

    #[test]
    fn zero_survivors_leave_no_clickable_capsule_at_either_zoom() {
        use crate::tests::mouse;
        use bevy::input::ButtonState;

        let scratch = Scratch::new("figures-no-survivors");
        for distance in [200., MAX_ZOOM_M] {
            let (mut app, parent) = flooding_squad(&scratch, distance);
            app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
            for _ in 0..5 {
                app.update();
            }
            app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
            let world = app.world_mut();
            let window = flood_click_window(world);
            let sim = &world.resource::<Match>().sim;
            let squad = sim.squad(SquadId(1)).unwrap();
            assert_eq!(squad.living(sim.data().unit(squad.unit)), 0);
            assert_eq!(
                *world.get::<RenderLayers>(parent).unwrap(),
                RenderLayers::none()
            );
            let pick = world.get::<SquadPick>(parent).unwrap();
            assert!(pick.glyph.is_none() && pick.slots.iter().all(Option::is_none));
            let centre = world.get::<GlobalTransform>(parent).unwrap().translation();
            let (camera, eye) = world
                .query_filtered::<(&Camera, &GlobalTransform), With<OrbitCamera>>()
                .single(world)
                .unwrap();
            let pixel = camera.world_to_viewport(eye, centre).unwrap();
            world
                .get_mut::<Window>(window)
                .unwrap()
                .set_cursor_position(Some(pixel));
            mouse(&mut app, MouseButton::Left, ButtonState::Pressed);
            mouse(&mut app, MouseButton::Left, ButtonState::Released);
            app.update();
            assert!(app.world().resource::<Selection>().0.is_empty());
            assert!(app.world().get::<SquadView>(parent).is_some());
        }
    }

    #[test]
    fn the_last_survivor_has_only_its_own_width_and_click_allowance() {
        use crate::tests::mouse;
        use bevy::input::ButtonState;

        let scratch = Scratch::new("figures-last-survivor");
        let (mut app, parent) = flooding_squad(&scratch, MAX_ZOOM_M);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
        for _ in 0..4 {
            app.update();
        }
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        let world = app.world_mut();
        let window = flood_click_window(world);
        let (camera, eye) = world
            .query_filtered::<(&Camera, &GlobalTransform), With<OrbitCamera>>()
            .single(world)
            .unwrap();
        let pick = world.get::<SquadPick>(parent).unwrap();
        let centre = world.get::<GlobalTransform>(parent).unwrap().translation();
        let anchor = pick.anchor;
        let origin = camera.world_to_viewport(eye, centre).unwrap();
        let rect = pick.glyph.unwrap();
        let group = world
            .query_filtered::<&GlobalTransform, With<Figures>>()
            .single(world)
            .unwrap();
        assert!(anchor.abs_diff_eq(group.translation(), 0.001));
        assert!(rect.size().abs_diff_eq(Vec2::new(4.8, 11.), 0.01));
        assert!(rect.center().abs_diff_eq(origin + Vec2::Y * 3.5, 0.01));
        for (x, hit) in [(12.15, true), (12.65, false)] {
            let point = origin + Vec2::new(x, 3.5);
            app.world_mut()
                .get_mut::<Window>(window)
                .unwrap()
                .set_cursor_position(Some(point));
            mouse(&mut app, MouseButton::Left, ButtonState::Pressed);
            mouse(&mut app, MouseButton::Left, ButtonState::Released);
            app.update();
            assert_eq!(app.world().resource::<Selection>().0 == [SquadId(1)], hit);
        }
    }

    #[test]
    fn flood_removes_one_slot_per_frame_then_retires_the_group_without_changing_hashes() {
        let scratch = Scratch::new("figures-flood");
        let run = |distance, figures| {
            let (mut app, parent) = flooding_squad(&scratch, distance);
            app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
            let mut hashes = Vec::new();
            for expected in (0..=5).rev() {
                let world = app.world_mut();
                let sim = &world.resource::<Match>().sim;
                let squad = sim.squad(SquadId(1)).unwrap();
                assert_eq!(squad.living(sim.data().unit(squad.unit)), expected);
                hashes.push(sim.state_hash());
                assert_eq!(
                    world.get::<SquadPick>(parent).is_some(),
                    figures || expected == 0
                );
                if expected > 0 {
                    assert_eq!(figures_drawn(world), figures);
                }
                if figures {
                    let (mesh, vis) = world
                        .query_filtered::<(&Mesh3d, &Visibility), With<Figures>>()
                        .single(world)
                        .unwrap();
                    assert_eq!(
                        *world.get::<RenderLayers>(parent).unwrap(),
                        RenderLayers::none()
                    );
                    if expected == 0 {
                        assert_eq!(*vis, Visibility::Hidden);
                    } else {
                        assert_eq!(*vis, Visibility::Inherited);
                        let meshes = world.resource::<Assets<Mesh>>();
                        let one = world.resource::<FigureAssets>().mesh(Shape::Standing, 1);
                        let vertices = meshes.get(one).unwrap().count_vertices();
                        assert_eq!(
                            meshes.get(&mesh.0).unwrap().count_vertices(),
                            vertices * usize::from(expected)
                        );
                    }
                }
                app.update();
            }
            let world = app.world_mut();
            assert!(world.get::<SquadView>(parent).is_none());
            assert_eq!(world.query::<&Figures>().iter(world).count(), 0);
            hashes.push(world.resource::<Match>().sim.state_hash());
            hashes
        };
        assert_eq!(run(200., false), run(300., true));
    }

    #[test]
    fn figure_tints_and_fog_follow_the_parent_for_both_seats() {
        let scratch = Scratch::new("figures-sight");
        let scenario = sight_scenario(&scratch);
        let mut app = game_app(&scratch, &["--scenario", scenario.to_str().unwrap()]);
        app.update();
        app.update();
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        set_viewport(app.world_mut(), UVec2::new(1280, 720), 1.);
        let at = app.world().resource::<TickPositions>().now[&SquadId(1)];
        app.world_mut().write_message(LookAt {
            x_m: metres(at.x),
            y_m: metres(at.y),
            distance_m: 300.,
        });
        for seat in [Seat::West, Seat::East, Seat::West] {
            app.world_mut().resource_mut::<Match>().human = seat;
            app.update();
            assert_eq!(check_figure_sight(app.world_mut(), seat).len(), 4);
        }
    }

    #[test]
    fn returning_to_west_shows_the_loss_that_happened_out_of_sight() {
        let scratch = Scratch::new("figures-hidden-loss");
        let (mut app, _) = flooding_squad(&scratch, 300.);
        let id = SquadId(1);
        assert_eq!(check_figure_sight(app.world_mut(), Seat::West)[&id], 5);
        app.world_mut().resource_mut::<Match>().human = Seat::East;
        app.update();
        assert!(check_figure_sight(app.world_mut(), Seat::East).is_empty());
        app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
        app.update();
        assert!(check_figure_sight(app.world_mut(), Seat::East).is_empty());
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        app.world_mut().resource_mut::<Match>().human = Seat::West;
        app.update();
        assert_eq!(check_figure_sight(app.world_mut(), Seat::West)[&id], 4);
    }

    fn check_figure_sight(world: &mut World, seat: Seat) -> BTreeMap<SquadId, u8> {
        let mut children = world.query_filtered::<(
            &ChildOf,
            &Visibility,
            &Mesh3d,
            &MeshMaterial3d<StandardMaterial>,
            Has<NotShadowCaster>,
        ), With<Figures>>();
        let materials = world.resource::<Assets<StandardMaterial>>();
        let game = world.resource::<Match>();
        let sim = &game.sim;
        let assets = world.resource::<FigureAssets>();
        let motion = world.resource::<gt_settings::ReduceMotion>();
        let mut shown = BTreeMap::new();
        let mut ids = Vec::new();
        for (child, visibility, mesh, tint, no_shadow) in children.iter(world) {
            let parent = world.entity(child.parent());
            let capsule = parent.get::<MeshMaterial3d<StandardMaterial>>().unwrap();
            assert_eq!(
                materials.get(&tint.0).unwrap().base_color,
                materials.get(&capsule.0).unwrap().base_color
            );
            assert!(no_shadow);
            let id = parent.get::<SquadView>().unwrap().0;
            assert!(!ids.contains(&id));
            ids.push(id);
            let seen = sim.sees(seat, id);
            let expected = if seen {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            assert_eq!(
                *parent.get::<Visibility>().unwrap(),
                expected,
                "{seat:?} {id:?}"
            );
            assert_eq!(*visibility, expected, "{seat:?} {id:?}");
            let pick = parent.get::<SquadPick>().unwrap();
            assert_eq!(pick.glyph.is_some(), seen);
            assert!(pick.slots.iter().all(Option::is_none));
            assert_eq!(*parent.get::<RenderLayers>().unwrap(), RenderLayers::none());
            if seen {
                let squad = sim.squad(id).unwrap();
                let living = squad.living(sim.data().unit(squad.unit));
                let shape = Shape::for_squad(game, squad, motion);
                assert_eq!(&mesh.0, assets.mesh(shape, living), "{seat:?} {id:?}");
                shown.insert(id, living);
            }
        }
        assert_eq!(ids.len(), sim.squads().count());
        shown
    }

    fn vigil_ring_app(scratch: &Scratch, physical_size: UVec2, scale_factor: f32) -> (App, Entity) {
        let mut app = game_app(scratch, &["--scenario", SKELETON_SCENARIO]);
        {
            let mut game = app.world_mut().resource_mut::<Match>();
            game.log.setup.scenario.squads[0].at = Dest {
                island: IslandId(2),
                layer: Layer::Deck,
                cell: Cell { col: 14, row: 14 },
            };
            game.sim = Sim::new(GameData::builtin(), &game.log.setup).unwrap();
        }
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        app.update();

        let world = app.world_mut();
        set_viewport(world, physical_size, scale_factor);
        let compact = world.query::<&CompactRing>().single(world).unwrap().0;
        world.resource_mut::<Selection>().0.push(SquadId(1));
        (app, compact)
    }

    fn look_at_vigil(app: &mut App, distance_m: f32) {
        app.world_mut().write_message(LookAt {
            x_m: -82.0,
            y_m: 0.0,
            distance_m,
        });
        app.update();
    }

    fn living_slots(anchor: Vec3, rotation: Quat) -> SquadPick {
        let slot = |x, z| {
            Some(SlotEnvelope {
                pose: Transform::from_translation(anchor + rotation * Vec3::new(x, 0.0, z))
                    .with_rotation(rotation),
                min: Vec3::new(-0.25, 0.0, -0.25),
                max: Vec3::new(0.25, 1.65, 0.25),
            })
        };
        SquadPick {
            id: SquadId(1),
            anchor,
            slots: [slot(0.0, 0.0), None, None, None, slot(0.6, 0.6)],
            glyph: None,
        }
    }

    fn assert_rings(world: &mut World, ground: bool, overlay: bool) {
        let (visibility, layers) = world
            .query_filtered::<(&Visibility, &RenderLayers), With<SelectionRing>>()
            .single(world)
            .unwrap();
        assert_eq!(
            *visibility != Visibility::Hidden && layers.intersects(&RenderLayers::default()),
            ground
        );
        let compact = world.query::<&CompactRing>().single(world).unwrap();
        assert_eq!(
            world.get::<Node>(compact.0).unwrap().display == Display::Flex,
            overlay
        );
    }

    fn sync_selected_ring(world: &mut World) -> Transform {
        world.run_system_once(update_selection_rings).unwrap();
        let (ring, visibility) = world
            .query_filtered::<(&Transform, &Visibility), With<SelectionRing>>()
            .single(world)
            .unwrap();
        assert_eq!(*visibility, Visibility::Inherited);
        *ring
    }

    #[test]
    fn soldiers_camera_ring_tracks_living_boots_on_tilted_support() {
        let scratch = Scratch::new("ring-living-slots");
        let (mut app, compact) = vigil_ring_app(&scratch, UVec2::new(1280, 720), 1.0);
        look_at_vigil(&mut app, 8.0);
        let (entity, centre) = view(&mut app);
        let world = app.world_mut();
        let rotation = Quat::from_rotation_x(3.0_f32.to_radians());
        let parent = Transform::from_translation(centre)
            .with_rotation(rotation)
            .with_scale(Vec3::new(2.0, 1.0, 0.5));
        let anchor = parent.transform_point(Vec3::new(0.4, -CAPSULE_LIFT_M, -0.2));
        let normal = rotation * Vec3::Y;
        let mut pick = living_slots(anchor, rotation);
        // Height above the support must not inflate the projected footprint.
        pick.slots[4].as_mut().unwrap().pose.translation += normal * 0.5;
        world.entity_mut(entity).insert((parent, pick));
        let check_ring = |world: &mut World, half: f32| {
            let ring = sync_selected_ring(world);
            let point = |p| parent.transform_point(ring.transform_point(p));
            let at = point(Vec3::ZERO);
            assert!(at.abs_diff_eq(anchor + normal * RING_LIFT_M, 1e-4));
            for axis in [Vec3::X, Vec3::Y] {
                let edge = point(axis * RING_INNER_RADIUS_M) - at;
                assert!(edge.dot(normal).abs() < 1e-4);
                assert!((edge.length() - half.hypot(half)).abs() < 1e-4);
            }
            assert_eq!(world.get::<Node>(compact).unwrap().display, Display::None);
        };
        check_ring(world, 0.85);
        world.get_mut::<SquadPick>(entity).unwrap().slots[4] = None;
        check_ring(world, 0.25);
    }

    fn check_capsule_transitions(
        world: &mut World,
        entity: Entity,
        centre: Vec3,
        expected: Transform,
    ) {
        let slots = || living_slots(centre - Vec3::Y * CAPSULE_LIFT_M, Quat::IDENTITY);
        let mut invalid = slots();
        invalid.slots[4].as_mut().unwrap().pose.scale.x = 0.0;
        let fallbacks = [
            None,
            Some(SquadPick {
                id: SquadId(2),
                ..slots()
            }),
            Some(SquadPick {
                slots: [None; 5],
                ..slots()
            }),
            Some(invalid),
            Some(SquadPick {
                glyph: Some(Rect::new(20.0, 30.0, 60.0, 45.0)),
                ..slots()
            }),
        ];
        for (index, fallback) in fallbacks.into_iter().enumerate() {
            let offset = (index + 1) as f32 * 0.1;
            let anchor = slots().anchor + Vec3::X * offset;
            world
                .entity_mut(entity)
                .insert(living_slots(anchor, Quat::IDENTITY));
            let fitted = sync_selected_ring(world);
            assert_eq!(fitted.rotation, deck_ring().rotation);
            assert!((fitted.translation.x - offset).abs() < 1e-4);
            assert_ne!(fitted, expected);

            if let Some(pick) = fallback {
                world.entity_mut(entity).insert(pick);
            } else {
                world.entity_mut(entity).remove::<SquadPick>();
            }
            let capsule = sync_selected_ring(world);
            assert_eq!(capsule, expected, "fallback {index}");
            let radius = capsule.scale.x * RING_OUTER_RADIUS_M;
            assert!(radius > 0.0 && radius <= 12.0, "fallback {index}: {radius}");
        }
    }

    #[test]
    fn soldiers_camera_ring_keeps_close_capsule_annulus_without_usable_slots() {
        let scratch = Scratch::new("ring-slot-fallback");
        let (mut app, _) = vigil_ring_app(&scratch, UVec2::new(1280, 720), 1.0);
        look_at_vigil(&mut app, 8.0);
        let (entity, centre) = view(&mut app);
        let world = app.world_mut();
        let (camera, eye) = world
            .query_filtered::<(&Camera, &Transform), With<OrbitCamera>>()
            .single(world)
            .unwrap();
        let parent = world.get::<Transform>(entity).unwrap();
        let expected = close_ring(camera, &GlobalTransform::from(*eye), parent).unwrap();
        assert_eq!(sync_selected_ring(world), expected);
        check_capsule_transitions(world, entity, centre, expected);
    }

    #[test]
    fn soldiers_camera_ring_restores_capsule_when_the_north_sample_is_behind_the_eye() {
        let scratch = Scratch::new("ring-capsule-near-eye");
        let (mut app, compact) = vigil_ring_app(&scratch, UVec2::new(1280, 720), 1.0);
        look_at_vigil(&mut app, 8.0);
        let (entity, centre) = view(&mut app);
        let world = app.world_mut();
        let feet = centre - Vec3::Y * CAPSULE_LIFT_M;
        let at = feet + Vec3::Y * RING_LIFT_M;
        let (camera, mut pose) = world
            .query_filtered::<(&Camera, &mut Transform), With<OrbitCamera>>()
            .single_mut(world)
            .unwrap();
        *pose = Transform::from_translation(feet - Vec3::Z * 0.75).looking_to(Vec3::Z, Vec3::Y);
        let eye = GlobalTransform::from(*pose);
        assert!(camera.world_to_viewport(&eye, at).is_ok());
        assert!(camera.world_to_viewport(&eye, at - Vec3::Z).is_err());

        check_capsule_transitions(world, entity, centre, deck_ring());
        assert_eq!(world.get::<Node>(compact).unwrap().display, Display::None);
    }

    #[test]
    fn soldiers_camera_ring_refits_when_the_north_sample_is_behind_the_eye() {
        let scratch = Scratch::new("ring-slot-near-eye");
        let (mut app, compact) = vigil_ring_app(&scratch, UVec2::new(1280, 720), 1.0);
        look_at_vigil(&mut app, 8.0);
        let (entity, centre) = view(&mut app);
        let world = app.world_mut();
        let parent = *world.get::<Transform>(entity).unwrap();
        let (camera, eye) = world
            .query_filtered::<(&Camera, &Transform), With<OrbitCamera>>()
            .single(world)
            .unwrap();
        let facing = close_ring(camera, &GlobalTransform::from(*eye), &parent).unwrap();
        assert_eq!(sync_selected_ring(world), facing);

        let feet = centre - Vec3::Y * CAPSULE_LIFT_M;
        let anchor = feet + Vec3::X * 0.25;
        let at = anchor + Vec3::Y * RING_LIFT_M;
        let eye = Transform::from_translation(anchor - Vec3::Z * 0.75).looking_to(Vec3::Z, Vec3::Y);
        let (camera, mut pose) = world
            .query_filtered::<(&Camera, &mut Transform), With<OrbitCamera>>()
            .single_mut(world)
            .unwrap();
        *pose = eye;
        let eye = GlobalTransform::from(eye);
        assert!(camera.world_to_viewport(&eye, at).is_ok());
        assert!(camera.world_to_viewport(&eye, at - Vec3::Z).is_err());
        world
            .entity_mut(entity)
            .insert(living_slots(anchor, Quat::IDENTITY));
        let ring = sync_selected_ring(world);
        assert!(
            parent
                .transform_point(ring.translation)
                .abs_diff_eq(at, 1e-4)
        );
        assert_eq!(ring.rotation, deck_ring().rotation);
        let scale = 0.85_f32.hypot(0.85) / RING_INNER_RADIUS_M;
        assert!(ring.scale.abs_diff_eq(Vec3::new(scale, scale, 1.0), 1e-4));
        assert_eq!(world.get::<Node>(compact).unwrap().display, Display::None);

        let mut wide = living_slots(anchor, Quat::IDENTITY);
        wide.slots[4].as_mut().unwrap().pose.translation.x += 15.0;
        world.entity_mut(entity).insert(wide);
        let capped = sync_selected_ring(world);
        assert!((capped.scale.x * RING_OUTER_RADIUS_M - 12.0).abs() < 1e-3);
        assert_eq!(capped.scale.x, capped.scale.y);
    }

    #[test]
    fn soldiers_camera_ring_grows_to_pixel_floor_then_caps_at_vigil() {
        let scratch = Scratch::new("ring-slot-floor");
        let (mut app, compact) = vigil_ring_app(&scratch, UVec2::new(720, 400), 1.0);
        let (entity, centre) = view(&mut app);
        let anchor = centre - Vec3::Y * CAPSULE_LIFT_M + Vec3::X * 0.5;
        let slot_ring = |app: &mut App, distance| {
            look_at_vigil(app, distance);
            app.world_mut()
                .entity_mut(entity)
                .insert(living_slots(anchor, Quat::IDENTITY));
            sync_selected_ring(app.world_mut())
        };
        let ring = slot_ring(&mut app, 400.);
        let world = app.world_mut();
        let (camera, eye) = world
            .query_filtered::<(&Camera, &GlobalTransform), With<OrbitCamera>>()
            .single(world)
            .unwrap();
        let at = anchor + Vec3::Y * RING_LIFT_M;
        let project = |p| camera.world_to_viewport(eye, p).unwrap();
        let stroke = project(at).distance(project(at - Vec3::Z))
            * ring.scale.x
            * (RING_OUTER_RADIUS_M - RING_INNER_RADIUS_M);
        assert!((stroke - RING_STROKE_PX).abs() < 0.05, "{stroke}");
        assert_eq!(world.get::<Node>(compact).unwrap().display, Display::None);

        let ring = slot_ring(&mut app, MAX_ZOOM_M);
        let world = app.world_mut();
        assert!((ring.scale.x * RING_OUTER_RADIUS_M - 12.0).abs() < 1e-3);
        let (camera, eye) = world
            .query_filtered::<(&Camera, &GlobalTransform), With<OrbitCamera>>()
            .single(world)
            .unwrap();
        let node = world.get::<Node>(compact).unwrap();
        assert_eq!(node.display, Display::Flex);
        let (Val::Px(left), Val::Px(top)) = (node.left, node.top) else {
            panic!("expected a projected compact ring marker");
        };
        let marker = Vec2::new(left, top) + Vec2::splat(RING_DIAMETER_PX * 0.5);
        assert!(marker.abs_diff_eq(camera.world_to_viewport(eye, at).unwrap(), 0.01));
        // Move the rendered anchor to one metre inside Vigil's east rim.
        let deck = &world.resource::<Match>().sim.islands()[2];
        let east = metres(deck.centre.x + deck.size.x / 2);
        let rim = Vec3::new(east - 1.0, anchor.y, anchor.z);
        world
            .entity_mut(entity)
            .insert(living_slots(rim, Quat::IDENTITY));
        let ring = sync_selected_ring(world);
        assert!((ring.scale.x * RING_OUTER_RADIUS_M - 1.0).abs() < 1e-3);
        assert_eq!(world.get::<Node>(compact).unwrap().display, Display::Flex);
        world.resource_mut::<Selection>().0.clear();
        app.update();
        assert_eq!(
            app.world().get::<Node>(compact).unwrap().display,
            Display::None
        );
    }

    #[test]
    fn vigils_capped_ring_gets_a_readable_compact_annulus_at_both_display_scales() {
        let scratch = Scratch::new("compact-ring-scale");
        let ui_scale = 1.25;
        for (physical_size, scale_factor) in [
            (UVec2::new(1_280, 720), 1.0),
            (UVec2::new(1_280, 720), 2.0),
            (UVec2::new(720, 400), 2.0),
        ] {
            let (mut app, compact) = vigil_ring_app(&scratch, physical_size, scale_factor);
            // Exercise the capped capsule independently of the far figure switch.
            let world = app.world_mut();
            let (layers, pick) = world
                .query_filtered::<(&RenderLayers, Option<&SquadPick>), With<SquadView>>()
                .single(world)
                .unwrap();
            assert_eq!(*layers, RenderLayers::default());
            assert!(pick.is_none());
            let child = world
                .query_filtered::<Entity, With<Figures>>()
                .single(world)
                .unwrap();
            world.entity_mut(child).despawn();
            app.insert_resource(UiScale(ui_scale));
            look_at_vigil(&mut app, MAX_ZOOM_M);

            let world = app.world_mut();
            assert_rings(world, true, true);
            let mut cameras = world.query::<(&Camera, &GlobalTransform, &OrbitCamera)>();
            let mut squads = world.query_filtered::<&GlobalTransform, With<SquadView>>();
            let mut rings =
                world.query_filtered::<(&Transform, &Visibility), With<SelectionRing>>();
            let (camera, eye, orbit) = cameras.single(world).unwrap();
            assert_eq!(orbit.0.distance, MAX_ZOOM_M);
            let logical_size = camera.logical_viewport_size().unwrap();
            assert_eq!(logical_size, physical_size.as_vec2() / scale_factor);
            let squad = squads.single(world).unwrap();
            let expected = camera.world_to_viewport(eye, squad.translation()).unwrap();

            let (ring, visibility) = rings.single(world).unwrap();
            assert_eq!(*visibility, Visibility::Inherited);
            assert!((ring.scale.x * RING_OUTER_RADIUS_M - 12.0).abs() < 1e-3);

            let node = world.get::<Node>(compact).unwrap();
            assert_eq!(node.display, Display::Flex);
            let Val::Px(diameter) = node.width else {
                panic!("expected a logical pixel diameter");
            };
            assert_eq!(node.height, node.width);
            assert_eq!(diameter * ui_scale, 16.0);
            assert_eq!(node.border, UiRect::all(Val::Px(2.5 / ui_scale)));
            assert_eq!(node.border_radius, BorderRadius::MAX);
            assert_eq!(world.get::<Pickable>(compact), Some(&Pickable::IGNORE));
            let (Val::Px(left), Val::Px(top)) = (node.left, node.top) else {
                panic!("expected a projected pixel position");
            };
            let centre = (Vec2::new(left, top) + Vec2::splat(diameter * 0.5)) * ui_scale;
            assert!(centre.abs_diff_eq(expected, 0.01), "{centre} vs {expected}");
        }
    }

    #[test]
    fn the_sink_ring_stops_at_its_detached_south_section() {
        let scratch = Scratch::new("sink-detached-ring");
        let mut app = fall_app(&scratch);
        {
            let world = app.world_mut();
            let physical_size = UVec2::new(1_280, 720);
            let (mut camera, projection) = world
                .query_filtered::<(&mut Camera, &Projection), With<OrbitCamera>>()
                .single_mut(world)
                .unwrap();
            let Projection::Perspective(projection) = projection else {
                panic!("expected a perspective orbit camera");
            };
            let mut projection = projection.clone();
            projection.update(physical_size.x as f32, physical_size.y as f32);
            camera.computed.clip_from_view = projection.get_clip_from_view();
            camera.computed.target_info = Some(RenderTargetInfo {
                physical_size,
                scale_factor: 1.0,
            });
        }
        {
            let mut game = app.world_mut().resource_mut::<Match>();
            game.log.setup.scenario.squads.truncate(1);
            game.log.setup.scenario.squads[0].at.cell.row = 37;
            game.sim = Sim::new(GameData::builtin(), &game.log.setup).unwrap();
        }
        let now: BTreeMap<_, _> = {
            let game = app.world().resource::<Match>();
            game.sim
                .squads()
                .map(|squad| (squad.id, game.sim.world_pos(squad)))
                .collect()
        };
        {
            let mut positions = app.world_mut().resource_mut::<TickPositions>();
            positions.prev.clone_from(&now);
            positions.now = now;
        }
        app.update();
        app.world_mut()
            .resource_mut::<Selection>()
            .0
            .push(SquadId(1));
        app.world_mut().write_message(LookAt {
            x_m: 0.0,
            y_m: 205.0,
            distance_m: MAX_ZOOM_M,
        });
        app.update();
        advance(&mut app, 1_300);

        let game = app.world().resource::<Match>();
        assert!(matches!(
            game.sim.sections()[13].state,
            SectionState::Falling { .. }
        ));
        let squad = game.sim.squad(SquadId(1)).expect("fixture squad 1");
        assert_eq!(
            squad.seat, game.human,
            "selected fixture squad must be friendly"
        );
        assert!(matches!(
            squad.place,
            Place::Ground {
                island: IslandId(6),
                layer: Layer::Deck,
                ..
            }
        ));
        let Place::Ground { island, pos, .. } = squad.place else {
            unreachable!("fixture squad remains on The Sink deck");
        };
        assert_eq!(
            game.sim.islands()[6].size,
            Pos2 {
                x: 1_500_000,
                y: 1_500_000
            }
        );
        assert_eq!(
            game.sim.grid(island, Layer::Deck).cell_at(pos).unwrap().row,
            37
        );
        assert_eq!(
            unsupported_edge_distance(&game.sim, &game.sim.sections()[12], pos),
            Some(10_000),
            "the detached south section starts one metre from the squad"
        );
        let expected_squad_position =
            to_world(game.sim.world_pos(squad)) + Vec3::Y * CAPSULE_LIFT_M;
        let world = app.world_mut();
        assert!(
            world.resource::<Selection>().0.contains(&SquadId(1)),
            "input pruning removed the selected fixture squad"
        );
        let squad_view = world
            .query::<(Entity, &SquadView)>()
            .iter(world)
            .find_map(|(entity, view)| (view.0 == SquadId(1)).then_some(entity))
            .unwrap();
        let compact = world.get::<CompactRing>(squad_view).unwrap().0;
        assert_eq!(
            world.get::<Node>(compact).unwrap().display,
            Display::Flex,
            "headless update_selection_rings did not show the constrained ring marker"
        );
        assert_rings(world, false, true);
        let ring = *world
            .query_filtered::<&Transform, With<SelectionRing>>()
            .single(world)
            .unwrap();
        let radius = ring.scale.x * RING_OUTER_RADIUS_M;
        assert!(
            (radius - 1.0).abs() < 1e-3,
            "ring radius should stop at the one-metre section edge: {}",
            radius
        );
        assert_eq!(ring.translation, deck_ring().translation);
        assert_eq!(ring.rotation, deck_ring().rotation);

        let (display, left, top, width, height) = {
            let node = world.get::<Node>(compact).unwrap();
            (node.display, node.left, node.top, node.width, node.height)
        };
        assert_eq!(display, Display::Flex);
        let (camera, eye) = world
            .query_filtered::<(&Camera, &GlobalTransform), With<OrbitCamera>>()
            .single(world)
            .unwrap();
        let viewport = camera.logical_viewport_rect().unwrap();
        let squad = world.get::<GlobalTransform>(squad_view).unwrap();
        assert!(
            squad
                .translation()
                .abs_diff_eq(expected_squad_position, 1e-3),
            "squad view does not match simulation position: view={:?} sim={:?}",
            squad.translation(),
            expected_squad_position
        );
        let expected = camera.world_to_viewport(eye, squad.translation()).unwrap() - viewport.min;
        let (Val::Px(left), Val::Px(top), Val::Px(width), Val::Px(height)) =
            (left, top, width, height)
        else {
            panic!("expected a projected compact ring marker");
        };
        let marker = Vec2::new(left + width * 0.5, top + height * 0.5);
        assert!(marker.abs_diff_eq(expected, 0.01), "{marker} vs {expected}");

        let anchor = expected_squad_position - Vec3::Y * CAPSULE_LIFT_M + Vec3::Z * 0.25;
        world
            .entity_mut(squad_view)
            .insert(living_slots(anchor, Quat::IDENTITY));
        let ring = sync_selected_ring(world);
        assert!((ring.scale.x * RING_OUTER_RADIUS_M - 0.75).abs() < 1e-3);
        assert!((ring.translation.z - 0.25).abs() < 1e-3);
        assert_eq!(world.get::<Node>(compact).unwrap().display, Display::Flex);
    }

    #[test]
    fn selection_rings_switch_with_the_squad_in_one_update() {
        let scratch = Scratch::new("compact-ring-visibility");
        let (mut app, _) = vigil_ring_app(&scratch, UVec2::new(1_280, 720), 1.0);
        for (distance, figures) in [
            (300., true),
            (200., false),
            (300., true),
            (MAX_ZOOM_M, true),
        ] {
            look_at_vigil(&mut app, distance);
            assert_eq!(figures_drawn(app.world_mut()), figures);
            assert_rings(app.world_mut(), !figures, figures);
        }
        app.world_mut().resource_mut::<Selection>().0.clear();
        app.update();
        assert_rings(app.world_mut(), false, false);
    }

    #[test]
    fn fog_hides_both_rings_on_a_large_island() {
        let scratch = Scratch::new("figure-ring-fog");
        let mut app = projected_squad(&scratch, UVec2::new(1280, 720));
        app.world_mut()
            .resource_mut::<Selection>()
            .0
            .push(SquadId(1));
        app.update();
        assert_rings(app.world_mut(), false, true);
        let (entity, _) = view(&mut app);
        let world = app.world_mut();
        world.entity_mut(entity).insert(Visibility::Hidden);
        world.run_system_once(update_figures).unwrap();
        world.run_system_once(update_selection_rings).unwrap();
        assert_rings(world, false, false);
    }

    #[test]
    fn a_falling_section_keeps_its_lean_from_the_detach_tick() {
        let lean = 3.0_f32.to_radians();
        // The pillar reaches zero one tick before detachment, at detachment, or two ticks later.
        for (start, previous_lean, detach_lean) in
            [(399, lean, lean), (400, 0.0, lean), (402, 0.0, 0.0)]
        {
            let scratch = Scratch::new("falling-section-lean");
            let mut app = game_app(&scratch, &["--scenario", FALL_SCENARIO]);
            {
                let mut game = app.world_mut().resource_mut::<Match>();
                game.log
                    .setup
                    .scenario
                    .hits
                    .extend((0..10).map(|i| ScriptedHit {
                        tick: start + i * 80,
                        target: Target::Pillar(PillarId(26)),
                        hp: 160,
                        by: Seat::West,
                    }));
                game.sim = Sim::new(GameData::builtin(), &game.log.setup).unwrap();
            }
            app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
            app.update();
            advance(&mut app, 1_198);
            assert_eq!(
                root(&mut app, SectionId(13)).unwrap().1.rotation,
                Quat::IDENTITY
            );

            // Both fixed steps run in one frame, so the previous angle must come from the sim.
            app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME * 2));
            app.update();
            let sim = &app.world().resource::<Match>().sim;
            assert_eq!(sim.tick(), 1_200);
            assert!(matches!(
                sim.sections()[13].state,
                SectionState::Falling { .. }
            ));
            assert_eq!(
                root(&mut app, SectionId(13)).unwrap().1.rotation,
                Quat::from_rotation_x(previous_lean),
            );

            app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME / 2));
            app.update();
            let halfway = Quat::from_rotation_x((previous_lean + detach_lean) / 2.0);
            assert!(
                root(&mut app, SectionId(13))
                    .unwrap()
                    .1
                    .rotation
                    .abs_diff_eq(halfway, 1e-6)
            );

            app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME * 3));
            app.update();
            let sim = &app.world().resource::<Match>().sim;
            assert_eq!(sim.tick(), 1_203);
            assert!(!sim.pillars()[26].body.alive());
            assert!(matches!(
                sim.sections()[13].state,
                SectionState::Falling { .. }
            ));
            assert_eq!(
                root(&mut app, SectionId(13)).unwrap().1.rotation,
                Quat::from_rotation_x(detach_lean),
            );
        }
    }

    #[test]
    fn settings_holds_the_falling_section_and_the_rising_tide_at_the_current_tick() {
        let scratch = Scratch::new("paused-fall-and-tide");
        let mut app = fall_app(&scratch);
        advance(&mut app, 1_299);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME + FRAME / 2));
        app.update();
        let sim = &app.world().resource::<Match>().sim;
        assert_eq!(sim.tick(), 1_300);
        let SectionState::Falling { alt, .. } = sim.sections()[13].state else {
            panic!("the Sink's south section should be falling");
        };
        let fall_y = metres(alt);
        let tide_y = metres(sim.tide_surface());
        assert!(root(&mut app, SectionId(13)).unwrap().1.translation.y > fall_y);
        assert!(tide_plane_y(&mut app) < tide_y);

        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        app.world_mut().write_message(OpenSettings);
        app.update();
        assert!(app.world().contains_resource::<SettingsOpen>());

        app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME / 2));
        for overstep in [Duration::ZERO, FRAME / 2, Duration::ZERO, FRAME / 2] {
            app.update();
            assert_eq!(app.world().resource::<Match>().sim.tick(), 1_300);
            assert_eq!(app.world().resource::<Time<Fixed>>().overstep(), overstep);
            assert_eq!(
                root(&mut app, SectionId(13)).unwrap().1.translation.y,
                fall_y
            );
            assert_eq!(tide_plane_y(&mut app), tide_y);
        }
    }

    #[test] // Req 48
    fn a_falling_section_drops_with_its_parts_and_its_view_is_removed_at_the_tide() {
        let scratch = Scratch::new("falling-section");
        let mut app = fall_app(&scratch);
        advance(&mut app, 1_199);
        let (entity, before) = root(&mut app, SectionId(13)).unwrap();
        assert_eq!(before.translation.y, 340.0);
        assert_eq!(fog_alpha(&mut app, IslandId(6), 37, 60), fog::FOG_ALPHA);
        let child = app
            .world()
            .get::<Children>(entity)
            .unwrap()
            .iter()
            .next()
            .unwrap();
        let child_y = app
            .world()
            .get::<GlobalTransform>(child)
            .unwrap()
            .translation()
            .y;

        app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
        for _ in 1_199..1_300 {
            app.update();
        }
        assert_eq!(app.world().resource::<Match>().sim.tick(), 1_300);
        let y = root(&mut app, SectionId(13)).unwrap().1.translation.y;
        assert!((y - 260.91).abs() < 1e-3, "{y}");
        assert_eq!(fog_alpha(&mut app, IslandId(6), 37, 60), 0);

        let half_frame = TimeUpdateStrategy::ManualDuration(FRAME / 2);
        app.insert_resource(half_frame);
        app.update();
        let y = root(&mut app, SectionId(13)).unwrap().1.translation.y;
        assert!((y - 260.41).abs() < 1e-3, "{y}");
        let moved_child_y = app
            .world()
            .get::<GlobalTransform>(child)
            .unwrap()
            .translation()
            .y;
        assert!((moved_child_y - (child_y + y - before.translation.y)).abs() < 1e-3);

        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        advance(&mut app, 1_378);
        assert!(root(&mut app, SectionId(13)).is_none());
        assert!(app.world().get::<Transform>(child).is_none());
        let world = app.world_mut();
        assert_eq!(world.query::<&PylonView>().iter(world).count(), 15);
        assert_eq!(world.query::<&PillarView>().iter(world).count(), 26);
        assert!(root(&mut app, SectionId(12)).is_some());
    }

    #[test] // Req 104
    fn the_tide_plane_and_the_sinks_drop_line_follow_the_surface() {
        let scratch = Scratch::new("tide-views");
        let mut app = fall_app(&scratch);
        advance(&mut app, 3_599);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME + FRAME / 2));
        app.update();
        let plane_y = tide_plane_y(&mut app);
        assert!((plane_y - 359.96).abs() < 1e-3, "{plane_y}");
        assert_eq!(line(&mut app, IslandId(6)).unwrap().1, Visibility::Hidden);
        let (vigil, visibility) = line(&mut app, IslandId(2)).unwrap();
        assert_eq!(visibility, Visibility::Inherited);
        assert!((vigil.translation.y + vigil.scale.y / 2.0 - 380.0).abs() < 1e-3);
        assert!((vigil.translation.y - vigil.scale.y / 2.0 - plane_y).abs() < 1e-3);

        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        advance(&mut app, 4_450);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
        app.update();
        assert_eq!(
            line(&mut app, IslandId(6)).unwrap().1,
            Visibility::Inherited
        );
    }

    #[test]
    fn a_swallowed_island_loses_both_section_views_and_its_drop_line() {
        let scratch = Scratch::new("swallowed-island-views");
        let mut app = game_app(&scratch, &[]);
        let mut data = GameData::builtin();
        data.map.islands[6].deck_m = 335;
        {
            let mut game = app.world_mut().resource_mut::<Match>();
            game.log.data_hash = data.hash();
            game.sim = Sim::new(data, &game.log.setup).unwrap();
        }
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        app.update();
        advance(&mut app, 4_487);
        assert!(root(&mut app, SectionId(12)).is_some());
        assert!(root(&mut app, SectionId(13)).is_some());
        assert!(line(&mut app, IslandId(6)).is_some());

        advance(&mut app, 4_488);
        assert!(root(&mut app, SectionId(12)).is_none());
        assert!(root(&mut app, SectionId(13)).is_none());
        assert!(line(&mut app, IslandId(6)).is_none());
    }

    fn view(app: &mut App) -> (Entity, Vec3) {
        let world = app.world_mut();
        let mut query = world.query::<(Entity, &SquadView, &Transform)>();
        let (entity, view, transform) = query.single(world).expect("one squad view");
        assert_eq!(view.0, SquadId(1));
        (entity, transform.translation)
    }

    #[test]
    fn a_squad_has_one_view_on_its_deck() {
        let scratch = Scratch::new("squad-on-deck");
        let mut app = game_app(&scratch, &["--scenario", SKELETON_SCENARIO]);
        app.update();
        assert_eq!(app.world().resource::<Match>().sim.tick(), 0);
        let (entity, at) = view(&mut app);
        let world = app.world_mut();
        assert_eq!(world.query::<&Figures>().iter(world).count(), 1);
        assert!(world.contains_resource::<FigureAssets>());
        let mesh = app.world().get::<Mesh3d>(entity).unwrap();
        let meshes = app.world().resource::<Assets<Mesh>>();
        let bounds = meshes.get(&mesh.0).unwrap().get_aabb().unwrap();
        assert_eq!([at.x, at.z], [-601.0, -1.0]);
        assert!((at.y + bounds.min().y - 460.0).abs() < 1e-3);
    }

    #[derive(Resource, Default)]
    struct PresentedLosses {
        batches: Vec<StepLosses>,
        source_view: Option<Entity>,
    }

    fn read_losses(
        mut reader: MessageReader<StepLosses>,
        views: Query<(Entity, &SquadView)>,
        mut presented: ResMut<PresentedLosses>,
    ) {
        presented.batches.clear();
        presented
            .batches
            .extend(reader.read().map(|batch| StepLosses {
                tick: batch.tick,
                changes: batch.changes.clone(),
            }));
        presented.source_view = views
            .iter()
            .find_map(|(entity, view)| (view.0 == SquadId(1)).then_some(entity));
    }

    #[test]
    fn soldiers_events_present_each_real_step_once_before_view_retirement() {
        const FIRST_FLOOD: Tick = 3_351;
        let scratch = Scratch::new("soldiers-events-fixed-steps");
        let mut app = game_app(&scratch, &[]);
        let mut log = app.world().resource::<Match>().log.clone();
        log.setup.scenario = Scenario {
            start_tick: FIRST_FLOOD,
            squads: [
                (Seat::West, Layer::Deck, 5),
                (Seat::East, Layer::Deck, 70),
                (Seat::West, Layer::Underside, 5),
            ]
            .map(|(seat, layer, col)| SquadSpawn {
                seat,
                unit: "Bulwark Squad".to_owned(),
                at: Dest {
                    island: IslandId(6),
                    layer,
                    cell: Cell { col, row: 12 },
                },
            })
            .into(),
            ..default()
        };
        let new_match = || {
            let mut data = GameData::builtin();
            // 350 HP per step takes the visible Bulwark from five living slots to three to zero.
            data.balance.tide.flood_hp_per_s = 7_000;
            Match {
                sim: Sim::new(data, &log.setup).unwrap(),
                human: Seat::West,
                log: log.clone(),
                outbox: Vec::new(),
            }
        };
        let mut reference = new_match().sim;
        app.insert_resource(new_match())
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO))
            .init_resource::<PresentedLosses>()
            .add_systems(Update, read_losses.in_set(CasualtyPresentation));
        app.update();

        app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME * 2));
        app.update();
        let sim = &app.world().resource::<Match>().sim;
        assert_eq!(sim.tick(), FIRST_FLOOD + 2);
        assert_eq!(sim.squads().count(), 3);
        assert!(sim.squads().all(|squad| squad.hp == 0));
        assert!(!sim.sees(Seat::West, SquadId(2)));
        assert!(sim.sees(Seat::West, SquadId(3)));
        reference.step(&[]);
        reference.step(&[]);
        assert_eq!(sim.state_hash(), reference.state_hash());

        let batches = &app.world().resource::<PresentedLosses>().batches;
        assert_eq!(batches.len(), 2);
        for (batch, (tick, old, new, slots)) in batches.iter().zip([
            (FIRST_FLOOD, 5, 3, &[4, 3][..]),
            (FIRST_FLOOD + 1, 3, 0, &[2, 1, 0][..]),
        ]) {
            assert_eq!(batch.tick, tick);
            assert_eq!(batch.changes.len(), slots.len());
            for (change, &slot) in batch.changes.iter().zip(slots) {
                let Casualty::ShellFall(fall) = change else {
                    panic!("expected a fall, got {change:?}");
                };
                assert_eq!((fall.squad, fall.slot), (SquadId(1), slot));
                assert_eq!((fall.before.living, fall.after.unwrap().living), (old, new));
                assert_eq!(
                    (fall.cause, fall.impact_from),
                    (Some(LossCause::Flood), None)
                );
            }
        }
        let mut expected =
            std::mem::take(&mut app.world_mut().resource_mut::<PresentedLosses>().batches);

        app.world_mut()
            .resource_mut::<NextState<MatchPhase>>()
            .set(MatchPhase::PauseMenu);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME * 3));
        app.update();
        let sim = &app.world().resource::<Match>().sim;
        assert_eq!(sim.tick(), FIRST_FLOOD + 2);
        assert_eq!(sim.state_hash(), reference.state_hash());
        assert!(app.world().resource::<PresentedLosses>().batches.is_empty());
        assert!(app.world().resource::<Messages<StepLosses>>().is_empty());

        app.world_mut()
            .resource_mut::<NextState<MatchPhase>>()
            .set(MatchPhase::Running);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
        app.update();
        let sim = &app.world().resource::<Match>().sim;
        assert_eq!(sim.tick(), FIRST_FLOOD + 3);
        assert_eq!(sim.squads().count(), 0);
        reference.step(&[]);
        assert_eq!(sim.state_hash(), reference.state_hash());
        let presented = app.world().resource::<PresentedLosses>();
        assert_eq!(
            presented.batches,
            [StepLosses {
                tick: FIRST_FLOOD + 2,
                changes: vec![Casualty::SquadLost {
                    squad: SquadId(1),
                    seat: Seat::West,
                    cause: LossCause::Flood,
                }],
            }]
        );
        let source_view = presented.source_view.expect("source view at presentation");
        assert!(app.world().get::<SquadView>(source_view).is_none());
        assert_eq!(app.world().resource::<Messages<StepLosses>>().len(), 1);
        expected.append(&mut app.world_mut().resource_mut::<PresentedLosses>().batches);

        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::Results);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        app.update();
        assert!(app.world().resource::<Messages<StepLosses>>().is_empty());
        assert!(!app.world().contains_resource::<CasualtyEvents>());

        app.insert_resource(new_match());
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::Match);
        app.update();
        assert!(app.world().resource::<PresentedLosses>().batches.is_empty());
        app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME * 3));
        app.update();
        assert_eq!(app.world().resource::<PresentedLosses>().batches, expected);
    }

    #[test]
    fn reentering_match_recreates_the_scene_and_seeds_both_positions() {
        let scratch = Scratch::new("match-scene-reentry");
        let mut app = game_app(&scratch, &["--scenario", SKELETON_SCENARIO]);
        let default_clear = Color::srgb(0.1, 0.2, 0.3);
        app.insert_resource(ClearColor(default_clear));
        app.update();
        let (old_view, old_at) = view(&mut app);

        let mut lights = app.world_mut().query::<&DirectionalLight>();
        let mut sections = app.world_mut().query::<&SectionView>();
        let mut rocks = app.world_mut().query::<&RockView>();
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::Results);
        app.update();
        assert_eq!(lights.iter(app.world()).count(), 0);
        assert_eq!(sections.iter(app.world()).count(), 0);
        assert_eq!(rocks.iter(app.world()).count(), 0);
        assert!(app.world().get::<SquadView>(old_view).is_none());
        assert!(!app.world().contains_resource::<TickPositions>());
        assert!(!app.world().contains_resource::<FigureAssets>());
        let world = app.world_mut();
        assert_eq!(world.query::<&Figures>().iter(world).count(), 0);
        assert_eq!(app.world().resource::<ClearColor>().0, default_clear);

        let old_match = app.world().resource::<Match>();
        let mut log = old_match.log.clone();
        log.setup.scenario.squads[0].at.cell.col += 1;
        let sim = Sim::new(GameData::builtin(), &log.setup).unwrap();
        let at = sim.world_pos(sim.squad(SquadId(1)).unwrap());
        let expected = to_world(at) + Vec3::Y * CAPSULE_LIFT_M;
        assert_ne!(expected, old_at);
        app.insert_resource(Match {
            sim,
            human: old_match.human,
            log,
            outbox: Vec::new(),
        });
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            25,
        )));
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::Match);
        app.update();

        let (new_view, new_at) = view(&mut app);
        assert_ne!(new_view, old_view);
        assert_eq!(lights.iter(app.world()).count(), 1);
        assert_eq!(sections.iter(app.world()).count(), 14);
        assert_eq!(rocks.iter(app.world()).count(), 14);
        let mut cameras = app.world_mut().query_filtered::<&Camera, With<Camera3d>>();
        let camera = cameras.single(app.world()).unwrap();
        assert!(matches!(camera.clear_color, ClearColorConfig::Custom(_)));
        assert_eq!(
            app.world().resource::<Time<Fixed>>().overstep(),
            Duration::from_millis(25)
        );
        let positions = app.world().resource::<TickPositions>();
        assert_eq!(positions.prev[&SquadId(1)], at);
        assert_eq!(positions.now[&SquadId(1)], at);
        assert_eq!(new_at, expected);
    }

    #[test]
    fn a_removed_view_is_recreated_on_the_next_frame() {
        let scratch = Scratch::new("squad-view-recreate");
        let mut app = app(&scratch, &["--scenario", SKELETON_SCENARIO]);
        let (old_view, expected) = view(&mut app);
        let old_compact = app.world().get::<CompactRing>(old_view).unwrap().0;
        assert!(app.world_mut().despawn(old_view));

        app.update();

        let (new_view, at) = view(&mut app);
        assert_ne!(new_view, old_view);
        assert_eq!(at, expected);
        assert!(app.world().get_entity(old_compact).is_err());
        let new_compact = app.world().get::<CompactRing>(new_view).unwrap().0;
        assert!(app.world().get::<Node>(new_compact).is_some());
    }

    #[test]
    fn a_walking_squad_is_drawn_between_the_last_two_ticks() {
        let scratch = Scratch::new("squad-interpolation");
        let mut app = app(&scratch, &["--scenario", SKELETON_SCENARIO]);
        app.world_mut()
            .resource_mut::<Match>()
            .outbox
            .push(Action::Move {
                squads: vec![SquadId(1)],
                to: Dest {
                    island: IslandId(0),
                    layer: Layer::Deck,
                    cell: Cell { col: 90, row: 64 },
                },
                attack: false,
            });
        app.update(); // Stamp the move for the next tick.
        let (entity, before) = view(&mut app);
        app.update(); // The first step east, at 0.2 m per tick.
        assert_eq!(view(&mut app), (entity, before));

        let tick = app.world().resource::<Match>().sim.tick();
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            25,
        )));
        app.update();
        assert_eq!(app.world().resource::<Match>().sim.tick(), tick);
        let (interpolated_entity, at) = view(&mut app);
        assert_eq!(interpolated_entity, entity);
        assert!(at.abs_diff_eq(before + Vec3::X * 0.1, 1e-3), "{at}");
    }

    #[test]
    fn a_held_battle_moves_nothing() {
        let scratch = Scratch::new("held-battle");
        let mut app = fall_app(&scratch);
        advance(&mut app, 901);
        let places = |app: &mut App| {
            let world = app.world_mut();
            let mut placed = world.query::<(Entity, Ref<Transform>)>();
            let placed = placed.iter(world);
            placed
                .map(|(entity, place)| (entity, place.last_changed()))
                .collect::<Vec<_>>()
        };
        app.update();
        let standing = places(&mut app);
        app.update();
        assert!(places(&mut app) == standing, "a still view was written");
    }

    #[test]
    fn a_view_moved_by_hand_is_put_back_and_the_simulation_does_not_notice() {
        let scratch = Scratch::new("squad-view-overwrite");
        let twin_scratch = Scratch::new("squad-view-twin");
        let flags = &["--scenario", SKELETON_SCENARIO];
        let mut perturbed = app(&scratch, flags);
        let mut twin = app(&twin_scratch, flags);
        let (entity, before) = view(&mut perturbed);
        perturbed
            .world_mut()
            .get_mut::<Transform>(entity)
            .unwrap()
            .translation = Vec3::ZERO;
        perturbed.update();
        twin.update();

        assert_eq!(view(&mut perturbed), (entity, before));
        assert_eq!(
            perturbed.world().resource::<Match>().sim.state_hash(),
            twin.world().resource::<Match>().sim.state_hash()
        );
    }

    /// The Sink's falling section and the rising tide, as drawn.
    fn falling_view(app: &mut App) -> (f32, f32) {
        let section = root(app, SectionId(13)).unwrap().1;
        (section.translation.y, tide_plane_y(app))
    }

    #[test]
    fn a_paused_battle_shows_its_last_step_without_a_tremor() {
        let scratch = Scratch::new("battle-pause-still");
        let mut app = fall_app(&scratch);
        advance(&mut app, 1_299);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME + FRAME / 2));
        app.update();
        let sim = &app.world().resource::<Match>().sim;
        assert_eq!(sim.tick(), 1_300);
        let SectionState::Falling { alt, .. } = sim.sections()[13].state else {
            panic!("the Sink's south section should be falling");
        };
        let last_step = (metres(alt), metres(sim.tide_surface()));
        assert_ne!(falling_view(&mut app), last_step, "between two steps");

        app.world_mut().resource_mut::<BattlePace>().toggle_pause();
        app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME / 2));
        // It moves on to the last step, as behind Escape, and rests there.
        app.update();
        for frame in 0..8 {
            app.update();
            assert_eq!(app.world().resource::<Match>().sim.tick(), 1_300);
            assert_eq!(falling_view(&mut app), last_step, "frame {frame}");
        }
    }

    #[test]
    fn at_3x_the_views_stand_between_two_steps_by_the_shorter_step() {
        let scratch = Scratch::new("battle-3x-between");
        let mut app = fall_app(&scratch);
        advance(&mut app, 1_299);
        app.world_mut()
            .resource_mut::<BattlePace>()
            .run_at(HomeSpeed::Three);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME / 3));
        app.update();
        app.update();
        assert_eq!(app.world().resource::<Match>().sim.tick(), 1_301);
        let from = falling_view(&mut app).0;
        app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME / 6));
        app.update();
        assert_eq!(app.world().resource::<Match>().sim.tick(), 1_301);
        let half_way = falling_view(&mut app).0;
        app.update();
        assert_eq!(app.world().resource::<Match>().sim.tick(), 1_302);
        let to = falling_view(&mut app).0;
        assert!((from - half_way - (half_way - to)).abs() < 1e-2);
        assert!(from > half_way && half_way > to, "{from} {half_way} {to}");
    }
}
