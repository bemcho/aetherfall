//! Updates the match views from the simulation, interpolating motion between ticks.

use std::{collections::BTreeMap, f32::consts::FRAC_PI_2};

use af_sim::{
    CELL_LEN, Layer, Len, Place, Pos2, Pos3, Sim, Speed, SquadId, Tick,
    map::{Section, SectionState, section_of},
    tide,
};
use bevy::{
    camera::CameraUpdateSystems,
    light::NotShadowCaster,
    prelude::*,
    transform::TransformSystems,
    ui::{UiScale, UiSystems},
};
use gt_camera::{OrbitCamera, OrbitCameraSystems};

use crate::{
    AppState, MatchSystems,
    convert::{drop_line, lean_rad, lerp_world, metres, mix},
    driver::Match,
    input::Selection,
    pick::{DeckSurface, ray_to_deck},
    scene::{DropLineView, SectionView, TidePlaneView},
};

const CAPSULE_RADIUS_M: f32 = 1.5;
const CAPSULE_LENGTH_M: f32 = 3.0;
const CAPSULE_LIFT_M: f32 = CAPSULE_RADIUS_M + CAPSULE_LENGTH_M / 2.0;
const CAPSULE_COLOR: Color = Color::srgb(0.91, 0.86, 0.68);
const RING_LIFT_M: f32 = 0.05;
const RING_COLOR: Color = Color::srgb(0.54, 0.96, 0.76);
const RING_INNER_RADIUS_M: f32 = 2.4;
const RING_OUTER_RADIUS_M: f32 = 3.3;
// Allow some headroom for perspective across the ring.
const RING_STROKE_PX: f32 = 2.5;
const RING_DIAMETER_PX: f32 = 16.0;
const CLOSE_RING_DIAMETER_PX: f32 = 32.0;
const MAX_DECK_RING_PX: f32 = 96.0;
const MAX_RING_RADIUS_FRACTION: f32 = 0.2;

#[derive(Component)]
pub struct SquadView(pub SquadId);

#[derive(Component)]
pub(crate) struct SelectionRing;

// The compact ring is a UI root with the same lifetime as the squad view.
#[derive(Component)]
#[relationship_target(relationship = CompactRingOf, linked_spawn)]
struct CompactRing(Entity);

#[derive(Component)]
#[relationship(relationship_target = CompactRing)]
struct CompactRingOf(Entity);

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
    tick: Tick,
    section_leans: Vec<f32>,
}

#[derive(Resource)]
struct SquadAssets {
    mesh: Handle<Mesh>,
    material: Handle<StandardMaterial>,
    ring: Handle<Mesh>,
    ring_material: Handle<StandardMaterial>,
}

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct ViewSync;

pub(crate) fn add_sync(app: &mut App) {
    app.add_systems(OnEnter(AppState::Match), prepare_views)
        .add_systems(OnExit(AppState::Match), |mut commands: Commands| {
            commands.remove_resource::<TickPositions>();
            commands.remove_resource::<BeforeStep>();
            commands.remove_resource::<SquadAssets>();
        })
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
        .add_systems(
            Update,
            (
                sync_squad_views,
                sync_visibility.after(sync_squad_views),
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
            update_selection_rings
                .after(OrbitCameraSystems)
                .after(CameraUpdateSystems)
                .before(TransformSystems::Propagate)
                .before(UiSystems::Layout)
                .run_if(in_state(AppState::Match)),
        );
}

fn prepare_views(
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
        tick: game.sim.tick(),
        section_leans: Vec::new(),
    });
    commands.insert_resource(SquadAssets {
        mesh: meshes.add(Capsule3d::new(CAPSULE_RADIUS_M, CAPSULE_LENGTH_M)),
        material: materials.add(CAPSULE_COLOR),
        ring: meshes.add(Annulus::new(RING_INNER_RADIUS_M, RING_OUTER_RADIUS_M)),
        ring_material: materials.add(StandardMaterial {
            base_color: RING_COLOR,
            unlit: true,
            depth_bias: 1.0,
            ..default()
        }),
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
        &'static Transform,
        &'static Visibility,
    ),
    Without<SelectionRing>,
>;

fn update_selection_rings(
    cameras: RingCameras,
    squads: RingSquads,
    surfaces: Query<(&DeckSurface, &Transform), Without<SelectionRing>>,
    mut rings: Query<(&ChildOf, &Visibility, &mut Transform), With<SelectionRing>>,
    mut compact_rings: Query<&mut Node, With<CompactRingOf>>,
    game: Res<Match>,
    ui_scale: Option<Res<UiScale>>,
) {
    let camera = cameras
        .single()
        .ok()
        .map(|(camera, eye)| (camera, GlobalTransform::from(*eye)));
    let ui_scale = ui_scale.as_deref().map_or(1.0, |scale| scale.0);
    for (parent, visibility, mut ring) in &mut rings {
        let Ok((view, compact, squad, squad_visibility)) = squads.get(parent.parent()) else {
            continue;
        };
        let Ok(mut node) = compact_rings.get_mut(compact.0) else {
            continue;
        };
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
            let size = game.sim.islands()[usize::from(island.0)].size;
            let island_radius = metres(size.x.min(size.y)) * MAX_RING_RADIUS_FRACTION;
            let max_radius = unsupported_edge_distance(&game.sim, island, pos)
                .map_or(island_radius, |distance| {
                    island_radius.min(metres(distance))
                });
            if !place_ring(camera, eye, squad, max_radius, &mut ring) {
                return None;
            }
            compact_ring_position(camera, eye, squad.translation, surfaces.iter())
        })();
        if let Some(position) = position {
            let diameter = RING_DIAMETER_PX / ui_scale;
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
}

fn unsupported_edge_distance(sim: &Sim, island_id: af_sim::IslandId, pos: Pos2) -> Option<Len> {
    let island = &sim.islands()[usize::from(island_id.0)];
    let cell = sim.grid(island_id, Layer::Deck).cell_at(pos)?;
    let section_id = section_of(island, cell);
    let section = &sim.sections()[usize::from(section_id.0)];
    let cells = section.cells;
    let x_min = Len::from(cells.min.col) * CELL_LEN - island.size.x / 2;
    let x_max = x_min + Len::from(cells.cols) * CELL_LEN;
    let y_min = Len::from(cells.min.row) * CELL_LEN - island.size.y / 2;
    let y_max = y_min + Len::from(cells.rows) * CELL_LEN;
    let mut distance = None;

    for neighbour in sim
        .sections()
        .iter()
        .filter(|other| other.island == island_id && !other.attached() && other.id != section_id)
    {
        let other = neighbour.cells;
        let other_x_min = Len::from(other.min.col) * CELL_LEN - island.size.x / 2;
        let other_x_max = other_x_min + Len::from(other.cols) * CELL_LEN;
        let other_y_min = Len::from(other.min.row) * CELL_LEN - island.size.y / 2;
        let other_y_max = other_y_min + Len::from(other.rows) * CELL_LEN;
        let overlaps_x = other_x_min < x_max && other_x_max > x_min;
        let overlaps_y = other_y_min < y_max && other_y_max > y_min;
        let edge = if other_x_max == x_min && overlaps_y {
            Some((pos.x - x_min).abs())
        } else if other_x_min == x_max && overlaps_y {
            Some((pos.x - x_max).abs())
        } else if other_y_max == y_min && overlaps_x {
            Some((pos.y - y_min).abs())
        } else if other_y_min == y_max && overlaps_x {
            Some((pos.y - y_max).abs())
        } else {
            None
        };
        if let Some(edge) = edge {
            distance = Some(distance.map_or(edge, |current: Len| current.min(edge)));
        }
    }
    distance
}

// Returns whether the deck ring hit its cap before reaching its target size.
fn place_ring(
    camera: &Camera,
    eye: &GlobalTransform,
    squad: &Transform,
    max_radius: f32,
    ring: &mut Mut<Transform>,
) -> bool {
    let mut marker = deck_ring();
    let at = squad.transform_point(marker.translation);
    let Some(target_scale) = ring_scale(camera, eye, at, squad.rotation) else {
        return false;
    };
    let max_scale = max_radius / RING_OUTER_RADIUS_M;
    let constrained = target_scale > max_scale;
    let centre = squad.translation;
    if !constrained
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
    ring.set_if_neq(marker);
    constrained
}

fn compact_ring_position<'a>(
    camera: &Camera,
    eye: &GlobalTransform,
    centre: Vec3,
    surfaces: impl Iterator<Item = (&'a DeckSurface, &'a Transform)>,
) -> Option<Vec2> {
    let viewport = camera.logical_viewport_rect()?;
    let position = camera.world_to_viewport(eye, centre).ok()?;
    if !viewport.contains(position) {
        return None;
    }
    // Keep the UI marker from showing through a deck that hides the squad.
    let ray = camera.viewport_to_world(eye, position).ok()?;
    let visible = ray_to_deck(ray, surfaces)
        .is_none_or(|hit| (centre - ray.origin).dot(*ray.direction) <= hit.distance);
    visible.then_some(position - viewport.min)
}

fn deck_ring() -> Transform {
    Transform::from_xyz(0.0, RING_LIFT_M - CAPSULE_LIFT_M, 0.0)
        .with_rotation(Quat::from_rotation_x(-FRAC_PI_2))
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

fn ring_scale(camera: &Camera, eye: &GlobalTransform, at: Vec3, rotation: Quat) -> Option<f32> {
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
    Some((stroke_scale.max(diameter_scale) / pixels_per_m).max(1.0))
}

fn capture_positions(game: Res<Match>, mut positions: ResMut<TickPositions>) {
    let TickPositions { prev, now } = &mut *positions;
    std::mem::swap(prev, now);
    now.clear();
    for squad in game.sim.squads() {
        let at = game.sim.world_pos(squad);
        prev.entry(squad.id).or_insert(at);
        now.insert(squad.id, at);
    }
}

fn sync_squad_views(
    mut commands: Commands,
    positions: Res<TickPositions>,
    assets: Res<SquadAssets>,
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
        if existing.binary_search(&id).is_err() {
            commands
                .spawn((
                    DespawnOnExit(AppState::Match),
                    SquadView(id),
                    Visibility::Hidden,
                    Mesh3d(assets.mesh.clone()),
                    MeshMaterial3d(assets.material.clone()),
                ))
                .with_child((
                    SelectionRing,
                    Mesh3d(assets.ring.clone()),
                    MeshMaterial3d(assets.ring_material.clone()),
                    NotShadowCaster,
                    deck_ring(),
                    selection.ring_visibility(id),
                ))
                .with_related::<CompactRingOf>((
                    Node {
                        display: Display::None,
                        ..default()
                    },
                    BorderColor::all(RING_COLOR),
                    GlobalZIndex(-1),
                    Pickable::IGNORE,
                ));
        }
    }
}

// The current simulation has ground squads and pylons, but no visibility
// read yet. Use their simulation positions, independent of the camera.
fn in_sight(game: &Match, target: &af_sim::Squad) -> bool {
    if target.seat == game.human {
        return true;
    }
    let Place::Ground { island, layer, pos } = target.place else {
        return false;
    };
    let sim = &game.sim;
    let at = sim.world_pos(target);
    sim.squads().any(|observer| {
        let Place::Ground {
            island: from,
            layer: level,
            ..
        } = observer.place
        else {
            return false;
        };
        if observer.seat != game.human || level != layer || (layer != Layer::Deck && from != island)
        {
            return false;
        }
        let sight = af_sim::metres(i64::from(sim.data().unit(observer.unit).sight_m));
        sim.world_pos(observer).dist2(at) <= sight * sight
    }) || (layer == Layer::Deck
        && sim.anchors().iter().any(|anchor| {
            const PYLON_SIGHT: Len = af_sim::metres(40); // First playable, Fog of war
            anchor.holder == Some(game.human)
                && anchor.island == island
                && anchor.pylon.alive()
                && anchor.pos.dist2(pos) <= PYLON_SIGHT * PYLON_SIGHT
        }))
}

fn sync_visibility(
    game: Res<Match>,
    mut last_sample: Local<Option<Tick>>,
    mut squads: Query<(&SquadView, &mut Visibility)>,
) {
    const SIGHT_HZ: Tick = 4;
    let sample = game.sim.tick() / (af_sim::TICK_HZ / SIGHT_HZ);
    let refresh = last_sample.replace(sample) != Some(sample);
    for (view, mut visibility) in &mut squads {
        if refresh || visibility.is_added() {
            let visible = game
                .sim
                .squad(view.0)
                .is_some_and(|squad| in_sight(&game, squad));
            visibility.set_if_neq(if visible {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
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
        *transform = section.mul_transform(Transform::from_translation(local));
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
    before.tick = sim.tick();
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
    let stepped = sim.tick() != before.tick;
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
                transform.rotation = Quat::from_rotation_x(section_lean(sim, section));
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
    let prev = tide::surface(&sim.data().balance.tide, before.tick);
    let surface = mix(
        metres(prev),
        metres(sim.tide_surface()),
        time.overstep_fraction(),
    );
    for mut plane in &mut planes {
        plane.translation.y = surface;
    }

    for (entity, view, mut transform, mut visibility) in &mut lines {
        let island = &sim.islands()[usize::from(view.0.0)];
        if island.swallowed {
            commands.entity(entity).despawn();
        } else if let Some((y, length)) = drop_line(metres(island.deck_alt), surface) {
            transform.translation.y = y;
            transform.scale.y = length;
            *visibility = Visibility::Inherited;
        } else {
            *visibility = Visibility::Hidden;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use af_sim::{
        Action, Cell, Dest, IslandId, Layer, PillarId, Seat, SectionId, Target, data::GameData,
        trace::ScriptedHit,
    };
    use bevy::{
        camera::{CameraProjection, RenderTargetInfo, primitives::MeshAabb},
        time::TimeUpdateStrategy,
    };
    use gt_settings::{OpenSettings, SettingsOpen};

    use super::*;
    use crate::{
        camera::MAX_ZOOM_M,
        convert::to_world,
        driver::LookAt,
        scene::{PillarView, PylonView, RockView},
        tests::{FRAME, SKELETON_SCENARIO, Scratch, app, game_app},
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
        let mut views = world.query::<(&SquadView, &Visibility)>();
        *views
            .iter(world)
            .find(|(view, _)| view.0 == SquadId(2))
            .unwrap()
            .1
    }

    // Scenarios can only spawn on deck. Probe the same position one layer below.
    fn assert_underside_hidden(game: &Match) {
        let mut below = game.sim.squad(SquadId(2)).unwrap().clone();
        let Place::Ground { ref mut layer, .. } = below.place else {
            unreachable!()
        };
        *layer = Layer::Underside;
        assert!(!in_sight(game, &below));
    }

    #[test]
    fn sight_enters_and_leaves_on_five_tick_boundaries_at_minimum_zoom() {
        let scratch = Scratch::new("sight-interval");
        let mut app = sight_app(&scratch, Seat::East);
        assert_eq!(enemy_visibility(&mut app), Visibility::Hidden);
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
        for tick in 1..=20 {
            app.update();
            let game = app.world().resource::<Match>();
            assert_eq!(game.sim.tick(), tick);
            let enemy = game.sim.squad(SquadId(2)).unwrap();
            // The one-cell move reaches exactly 40 m at tick 11, then turns back after tick 15.
            assert_eq!(
                in_sight(game, enemy),
                (11..=16).contains(&tick),
                "tick {tick}"
            );
            if tick == 15 {
                assert_underside_hidden(game);
                app.world_mut()
                    .resource_mut::<Match>()
                    .outbox
                    .push(walk_to(5));
            }
            let expected = if (15..20).contains(&tick) {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            assert_eq!(enemy_visibility(&mut app), expected, "tick {tick}");
        }
    }

    #[test]
    fn only_a_friendly_pylon_reveals_the_enemy_and_only_on_deck() {
        let scratch = Scratch::new("sight-pylon");
        for (holder, expected) in [
            (Seat::East, Visibility::Hidden),
            (Seat::West, Visibility::Inherited),
        ] {
            let mut app = sight_app(&scratch, holder);
            assert_eq!(enemy_visibility(&mut app), expected);
            let game = app.world().resource::<Match>();
            assert_underside_hidden(game);
        }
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
            app.insert_resource(UiScale(ui_scale));
            look_at_vigil(&mut app, MAX_ZOOM_M);

            let world = app.world_mut();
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
        let world = app.world_mut();
        let squad_view = world
            .query::<(Entity, &SquadView)>()
            .iter(world)
            .find_map(|(entity, view)| (view.0 == SquadId(1)).then_some(entity))
            .unwrap();
        assert!(
            world.resource::<Selection>().0.contains(&SquadId(1)),
            "input pruning removed the selected fixture squad"
        );
        let (view_id, squad_position, squad_visibility) = {
            let mut views = world.query::<(&SquadView, &GlobalTransform, &Visibility)>();
            let (view, transform, visibility) = views.get(world, squad_view).unwrap();
            (view.0, transform.translation(), *visibility)
        };
        assert_eq!(
            view_id,
            SquadId(1),
            "entity mapping selected the wrong squad"
        );
        let game = world.resource::<Match>();
        let squad = game.sim.squad(SquadId(1)).expect("fixture squad 1");
        assert_eq!(squad.seat, game.human, "fixture squad 1 must be friendly");
        assert!(
            matches!(
                squad.place,
                Place::Ground {
                    island: IslandId(6),
                    layer: Layer::Deck,
                    ..
                }
            ),
            "fixture squad 1 must remain on the sink deck: {:?}",
            squad.place
        );
        assert!(
            squad_position.abs_diff_eq(to_world(game.sim.world_pos(squad)), 1e-3),
            "squad view does not match the selected squad's simulation position: view={:?} sim={:?}",
            squad_position,
            to_world(game.sim.world_pos(squad))
        );
        assert_eq!(
            squad_visibility,
            Visibility::Inherited,
            "selected squad is hidden"
        );
        let (camera_distance, has_viewport) = {
            let mut cameras = world.query_filtered::<(&Camera, &OrbitCamera), With<OrbitCamera>>();
            let (camera, orbit) = cameras.single(world).unwrap();
            (
                orbit.0.distance,
                camera
                    .logical_viewport_rect()
                    .is_some_and(|viewport| viewport.width() > 0.0 && viewport.height() > 0.0),
            )
        };
        assert_eq!(
            camera_distance, MAX_ZOOM_M,
            "test camera was not set to max zoom"
        );
        assert!(has_viewport, "test camera has no logical viewport");
        let compact = world.get::<CompactRing>(squad_view).unwrap().0;
        assert_eq!(
            world.get::<Node>(compact).unwrap().display,
            Display::Flex,
            "headless update_selection_rings did not show the constrained ring marker"
        );
        let (ring, ring_visibility) = world
            .query_filtered::<(&ChildOf, &Transform, &Visibility), With<SelectionRing>>()
            .iter(world)
            .find_map(|(parent, ring, visibility)| {
                (parent.parent() == squad_view).then_some((*ring, *visibility))
            })
            .unwrap();
        assert_eq!(ring_visibility, Visibility::Inherited);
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
        let expected = camera.world_to_viewport(eye, squad.translation()).unwrap() - viewport.min;
        let (Val::Px(left), Val::Px(top), Val::Px(width), Val::Px(height)) =
            (left, top, width, height)
        else {
            panic!("expected a projected compact ring marker");
        };
        let marker = Vec2::new(left + width * 0.5, top + height * 0.5);
        assert!(marker.abs_diff_eq(expected, 0.01), "{marker} vs {expected}");
    }

    #[test]
    fn the_compact_ring_hides_when_the_deck_ring_is_readable_or_deselected() {
        let scratch = Scratch::new("compact-ring-visibility");
        let (mut app, compact) = vigil_ring_app(&scratch, UVec2::new(1_280, 720), 1.0);
        for (distance, expected) in [
            (MAX_ZOOM_M, Display::Flex),
            (300.0, Display::None),
            (MAX_ZOOM_M, Display::Flex),
        ] {
            look_at_vigil(&mut app, distance);
            assert_eq!(app.world().get::<Node>(compact).unwrap().display, expected);
        }
        app.world_mut().resource_mut::<Selection>().0.clear();
        app.update();
        assert_eq!(
            app.world().get::<Node>(compact).unwrap().display,
            Display::None
        );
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
        let mesh = app.world().get::<Mesh3d>(entity).unwrap();
        let meshes = app.world().resource::<Assets<Mesh>>();
        let bounds = meshes.get(&mesh.0).unwrap().get_aabb().unwrap();
        assert_eq!([at.x, at.z], [-601.0, -1.0]);
        assert!((at.y + bounds.min().y - 460.0).abs() < 1e-3);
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
}
