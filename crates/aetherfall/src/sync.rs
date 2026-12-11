//! Updates the match views from the simulation, interpolating motion between ticks.

use std::{collections::BTreeMap, f32::consts::FRAC_PI_2};

use af_sim::{
    Len, Pos3, Sim, Speed, SquadId,
    map::{Section, SectionState},
    tide,
};
use bevy::{light::NotShadowCaster, prelude::*};

use crate::{
    AppState, MatchSystems,
    convert::{drop_line, lean_rad, lerp_world, metres, mix},
    driver::Match,
    input::Selection,
    scene::{DropLineView, SectionView, TidePlaneView},
};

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

#[derive(Component, Clone, Copy)]
pub struct FallTrack {
    pub prev_m: f32,
    pub last_m: f32,
}

impl FallTrack {
    fn from_step(alt: Len, speed: Speed) -> Self {
        // The fall step subtracts its final speed from the previous altitude.
        // On detachment the speed is zero, so both samples are at deck level.
        Self {
            prev_m: metres(alt + Len::from(speed)),
            last_m: metres(alt),
        }
    }
}

type FallViews<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static SectionView,
        &'static mut Transform,
        Option<&'static mut FallTrack>,
    ),
>;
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
            (capture_positions, capture_falls)
                .after(MatchSystems::Step)
                .run_if(in_state(AppState::Match)),
        )
        .add_systems(
            Update,
            (sync_squad_views, sync_section_views, sync_tide)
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

fn section_lean(sim: &Sim, section: &Section) -> Quat {
    let lost = sim
        .pillars()
        .iter()
        .filter(|pillar| pillar.section == section.id && !pillar.body.alive())
        .count();
    Quat::from_rotation_x(lean_rad(
        section.half,
        lost,
        sim.data().balance.fall.lean_mdeg,
    ))
}

fn capture_falls(game: Res<Match>, mut commands: Commands, mut views: FallViews) {
    let sim = &game.sim;
    for (entity, view, mut transform, track) in &mut views {
        let section = &sim.sections()[usize::from(view.0.0)];
        let SectionState::Falling { alt, speed } = section.state else {
            continue;
        };
        let sample = FallTrack::from_step(alt, speed);
        if let Some(mut track) = track {
            *track = sample;
        } else {
            // Pending damage can still drain after detachment. Keep the lean from this tick.
            transform.rotation = section_lean(sim, section);
            commands.entity(entity).insert(sample);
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
                transform.rotation = section_lean(sim, section);
            }
            SectionState::Falling { alt, speed } => {
                let track = track
                    .copied()
                    .unwrap_or_else(|| FallTrack::from_step(alt, speed));
                transform.translation.y = mix(track.prev_m, track.last_m, t);
            }
            SectionState::Gone => commands.entity(entity).despawn(),
        }
    }
}

fn sync_tide(
    game: Res<Match>,
    time: Res<Time<Fixed>>,
    mut commands: Commands,
    mut planes: TidePlanes,
    mut lines: Query<(Entity, &DropLineView, &mut Transform, &mut Visibility)>,
) {
    let sim = &game.sim;
    // At scenario start both samples are the starting surface, as with squad positions.
    let prev_tick = sim
        .tick()
        .saturating_sub(1)
        .max(game.log.setup.scenario.start_tick);
    let prev = tide::surface(&sim.data().balance.tide, prev_tick);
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
        Action, Cell, Dest, IslandId, Layer, PillarId, Seat, SectionId, Target, Tick,
        data::GameData, trace::ScriptedHit,
    };
    use bevy::{camera::primitives::MeshAabb, time::TimeUpdateStrategy};

    use super::*;
    use crate::{
        convert::to_world,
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

    #[test]
    fn a_falling_section_keeps_its_lean_from_the_detach_tick() {
        // The pillar reaches zero on the detach tick in the first case, two ticks later in the second.
        for (start, lean) in [(400, 3.0_f32.to_radians()), (402, 0.0)] {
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
            advance(&mut app, 1_199);
            assert_eq!(
                root(&mut app, SectionId(13)).unwrap().1.rotation,
                Quat::IDENTITY
            );

            app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME * 4));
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
                Quat::from_rotation_x(lean),
            );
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
        advance(&mut app, 3_600);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME / 2));
        app.update();
        let world = app.world_mut();
        let mut planes = world.query_filtered::<&Transform, With<TidePlaneView>>();
        let plane_y = planes.single(world).unwrap().translation.y;
        assert!((plane_y - 359.96).abs() < 1e-3, "{plane_y}");
        assert_eq!(line(&mut app, IslandId(6)).unwrap().1, Visibility::Hidden);
        let (vigil, visibility) = line(&mut app, IslandId(2)).unwrap();
        assert_eq!(visibility, Visibility::Inherited);
        assert!((vigil.translation.y + vigil.scale.y / 2.0 - 380.0).abs() < 1e-3);
        assert!((vigil.translation.y - vigil.scale.y / 2.0 - plane_y).abs() < 1e-3);

        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        advance(&mut app, 4_451);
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
