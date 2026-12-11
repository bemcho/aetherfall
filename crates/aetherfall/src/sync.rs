//! Projects the last two simulation positions into the squad views.

use std::collections::{BTreeMap, BTreeSet};

use af_sim::{Pos3, SquadId};
use bevy::prelude::*;

use crate::{AppState, MatchSystems, convert::lerp_world, driver::Match};

const CAPSULE_RADIUS_M: f32 = 1.5;
const CAPSULE_LENGTH_M: f32 = 3.0;
const CAPSULE_LIFT_M: f32 = CAPSULE_RADIUS_M + CAPSULE_LENGTH_M / 2.0;
const CAPSULE_COLOR: Color = Color::srgb(0.91, 0.86, 0.68);

#[derive(Component)]
pub struct SquadView(pub SquadId);

#[derive(Resource, Default)]
pub(crate) struct TickPositions {
    pub prev: BTreeMap<SquadId, Pos3>,
    pub now: BTreeMap<SquadId, Pos3>,
}

#[derive(Resource)]
struct SquadAssets {
    mesh: Handle<Mesh>,
    material: Handle<StandardMaterial>,
}

pub(crate) fn add_sync(app: &mut App) {
    app.init_resource::<TickPositions>()
        .add_systems(
            OnEnter(AppState::Match),
            (prepare_squad_assets, capture_positions),
        )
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

fn prepare_squad_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.insert_resource(SquadAssets {
        mesh: meshes.add(Capsule3d::new(CAPSULE_RADIUS_M, CAPSULE_LENGTH_M)),
        material: materials.add(CAPSULE_COLOR),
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
    mut views: Query<(Entity, &SquadView, &mut Transform)>,
) {
    let t = time.overstep_fraction();
    let translation = |id, now| lerp_world(positions.prev[&id], now, t) + Vec3::Y * CAPSULE_LIFT_M;
    let mut existing = BTreeSet::new();

    for (entity, view, mut transform) in &mut views {
        if let Some(&now) = positions.now.get(&view.0) {
            existing.insert(view.0);
            transform.translation = translation(view.0, now);
        } else {
            commands.entity(entity).despawn();
        }
    }
    for (&id, &now) in &positions.now {
        if !existing.contains(&id) {
            commands.spawn((
                SquadView(id),
                Mesh3d(assets.mesh.clone()),
                MeshMaterial3d(assets.material.clone()),
                Transform::from_translation(translation(id, now)),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use af_sim::{Action, Cell, Dest, IslandId, Layer};
    use bevy::{camera::primitives::MeshAabb, time::TimeUpdateStrategy};

    use super::*;
    use crate::tests::{SKELETON_SCENARIO, Scratch, app, game_app};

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
