//! Projects the last two simulation positions into the squad views.

use std::{collections::BTreeMap, f32::consts::FRAC_PI_2};

use af_sim::{Pos3, SquadId};
use bevy::{light::NotShadowCaster, prelude::*};

use crate::{AppState, MatchSystems, convert::lerp_world, driver::Match, input::Selection};

const CAPSULE_RADIUS_M: f32 = 1.5;
const CAPSULE_LENGTH_M: f32 = 3.0;
const CAPSULE_LIFT_M: f32 = CAPSULE_RADIUS_M + CAPSULE_LENGTH_M / 2.0;
const CAPSULE_COLOR: Color = Color::srgb(0.91, 0.86, 0.68);
const RING_LIFT_M: f32 = 0.05;
const RING_COLOR: Color = Color::srgb(0.54, 0.96, 0.76);

#[derive(Component)]
pub struct SquadView(pub SquadId);

#[derive(Component)]
pub(crate) struct SelectionRing;

#[derive(Resource, Default)]
pub(crate) struct TickPositions {
    pub prev: BTreeMap<SquadId, Pos3>,
    pub now: BTreeMap<SquadId, Pos3>,
}

#[derive(Resource)]
struct SquadAssets {
    mesh: Handle<Mesh>,
    material: Handle<StandardMaterial>,
    ring: Handle<Mesh>,
    ring_material: Handle<StandardMaterial>,
}

pub(crate) fn add_sync(app: &mut App) {
    app.add_systems(OnEnter(AppState::Match), prepare_squad_views)
        .add_systems(OnExit(AppState::Match), |mut commands: Commands| {
            commands.remove_resource::<TickPositions>();
            commands.remove_resource::<SquadAssets>();
        })
        .add_systems(
            FixedUpdate,
            capture_positions
                .after(MatchSystems::Step)
                .run_if(in_state(AppState::Match)),
        )
        .add_systems(
            Update,
            sync_squad_views
                .in_set(MatchSystems::Sync)
                .run_if(in_state(AppState::Match)),
        );
}

fn prepare_squad_views(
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
    commands.insert_resource(SquadAssets {
        mesh: meshes.add(Capsule3d::new(CAPSULE_RADIUS_M, CAPSULE_LENGTH_M)),
        material: materials.add(CAPSULE_COLOR),
        ring: meshes.add(Annulus::new(2.4, 3.3)),
        ring_material: materials.add(StandardMaterial {
            base_color: RING_COLOR,
            unlit: true,
            ..default()
        }),
    });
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
    time: Res<Time<Fixed>>,
    assets: Res<SquadAssets>,
    selection: Res<Selection>,
    mut views: Query<(Entity, &SquadView, &mut Transform)>,
    mut existing: Local<Vec<SquadId>>,
) {
    let t = time.overstep_fraction();
    let translation = |id, now| lerp_world(positions.prev[&id], now, t) + Vec3::Y * CAPSULE_LIFT_M;
    existing.clear();

    for (entity, view, mut transform) in &mut views {
        if let Some(&now) = positions.now.get(&view.0) {
            existing.push(view.0);
            transform.translation = translation(view.0, now);
        } else {
            commands.entity(entity).despawn();
        }
    }
    existing.sort_unstable();
    for (&id, &now) in &positions.now {
        if existing.binary_search(&id).is_err() {
            commands
                .spawn((
                    DespawnOnExit(AppState::Match),
                    SquadView(id),
                    Mesh3d(assets.mesh.clone()),
                    MeshMaterial3d(assets.material.clone()),
                    Transform::from_translation(translation(id, now)),
                ))
                .with_child((
                    SelectionRing,
                    Mesh3d(assets.ring.clone()),
                    MeshMaterial3d(assets.ring_material.clone()),
                    NotShadowCaster,
                    Transform::from_xyz(0.0, RING_LIFT_M - CAPSULE_LIFT_M, 0.0)
                        .with_rotation(Quat::from_rotation_x(-FRAC_PI_2)),
                    selection.ring_visibility(id),
                ));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use af_sim::{Action, Cell, Dest, IslandId, Layer, Sim, data::GameData};
    use bevy::{camera::primitives::MeshAabb, time::TimeUpdateStrategy};

    use super::*;
    use crate::{
        convert::to_world,
        scene::{RockView, SectionView},
        tests::{SKELETON_SCENARIO, Scratch, app, game_app},
    };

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
        assert!(app.world_mut().despawn(old_view));

        app.update();

        let (new_view, at) = view(&mut app);
        assert_ne!(new_view, old_view);
        assert_eq!(at, expected);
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
