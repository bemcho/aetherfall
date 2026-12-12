//! Turns match input into selection changes and queued simulation orders.

use af_sim::{Action as SimAction, Dest, Layer, Place, SquadId};
use bevy::{prelude::*, window::PrimaryWindow};
use gt_camera::OrbitCamera;
use gt_settings::{Actions, SettingsOpen, settings_closed};

use crate::{
    Action, AppState, MatchSystems,
    camera::DeckRects,
    convert::metres,
    driver::{Driver, Match},
    pick::{DeckHit, ray_to_deck, to_pos2},
    select::{PICK_REACH_M, squad_at},
    sync::{CAPSULE_LENGTH_M, SelectionRing, SquadView},
};

const PICK_ALLOWANCE_PX: f32 = 10.0;

#[derive(Resource, Default)]
pub struct Selection(pub Vec<SquadId>);

impl Selection {
    pub(crate) fn ring_visibility(&self, id: SquadId) -> Visibility {
        if self.0.contains(&id) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        }
    }
}

#[derive(Resource, Default)]
pub(crate) struct Pointer {
    pub screen: Option<Vec2>,
    pub deck: Option<DeckHit>,
}

#[derive(Resource, Default)]
struct SettingsOpenAtFrameStart(bool);

pub(crate) fn add_input(app: &mut App) {
    app.init_resource::<Selection>()
        .init_resource::<Pointer>()
        .init_resource::<SettingsOpenAtFrameStart>()
        .add_systems(First, remember_settings_at_frame_start)
        .configure_sets(Update, MatchSystems::Input.before(MatchSystems::Sync))
        .add_systems(
            OnExit(AppState::Match),
            |mut selection: ResMut<Selection>, mut pointer: ResMut<Pointer>| {
                selection.0.clear();
                *pointer = Pointer::default();
            },
        )
        .add_systems(
            Update,
            (
                aim_pointer,
                prune_selection,
                (select_on_click, order_on_right_click, stop_on_key)
                    .chain()
                    .run_if(|driver: Res<Driver>| !driver.replaying)
                    .run_if(|settings: Res<SettingsOpenAtFrameStart>| !settings.0),
                show_selection,
            )
                .chain()
                .in_set(MatchSystems::Input)
                .run_if(in_state(AppState::Match))
                .run_if(settings_closed()),
        );
}

fn remember_settings_at_frame_start(
    settings: Option<Res<SettingsOpen>>,
    mut was_open: ResMut<SettingsOpenAtFrameStart>,
) {
    // Settings can close in Update while this frame's mouse presses are still active.
    was_open.0 = settings.is_some();
}

fn aim_pointer(
    windows: Query<&Window, With<PrimaryWindow>>,
    cameras: Query<(&Camera, &GlobalTransform), With<OrbitCamera>>,
    decks: Res<DeckRects>,
    mut pointer: ResMut<Pointer>,
) {
    let Ok(window) = windows.single() else {
        return;
    };
    pointer.screen = window.cursor_position();
    pointer.deck = pointer.screen.and_then(|screen| {
        let (camera, transform) = cameras.single().ok()?;
        let ray = camera.viewport_to_world(transform, screen).ok()?;
        ray_to_deck(ray.origin.to_array(), ray.direction.to_array(), &decks.all)
    });
}

fn prune_selection(game: Res<Match>, mut selection: ResMut<Selection>) {
    selection.0.retain(|&id| game.sim.squad(id).is_some());
}

fn select_on_click(
    buttons: Res<ButtonInput<MouseButton>>,
    pointer: Res<Pointer>,
    game: Res<Match>,
    cameras: Query<(&Camera, &GlobalTransform), With<OrbitCamera>>,
    views: Query<(&SquadView, &GlobalTransform)>,
    mut selection: ResMut<Selection>,
) {
    if !buttons.just_pressed(MouseButton::Left) {
        return;
    }
    let picked = pointer.deck.and_then(|hit| {
        let projection = pointer.screen.zip(cameras.single().ok());
        let squads = views.iter().filter_map(|(view, transform)| {
            let squad = game.sim.squad(view.0)?;
            let Place::Ground {
                island,
                layer: Layer::Deck,
                pos,
            } = squad.place
            else {
                return None;
            };
            if squad.seat != game.human || island != hit.island {
                return None;
            }
            let screen_hit = projection.is_some_and(|(cursor, (camera, eye))| {
                hits_capsule(cursor, camera, eye, transform.translation())
            });
            Some((squad.id, [metres(pos.x), metres(pos.y)], screen_hit))
        });
        squad_at(hit.local, squads, PICK_REACH_M)
    });
    selection.0.clear();
    selection.0.extend(picked);
    if !selection.0.is_empty() {
        info!("Selected {} squads", selection.0.len());
    }
}

fn hits_capsule(cursor: Vec2, camera: &Camera, eye: &GlobalTransform, centre: Vec3) -> bool {
    // The capsule's hemispheres are centred at the two ends of its cylinder.
    let half_axis = Vec3::Y * (CAPSULE_LENGTH_M / 2.0);
    let (Ok(bottom), Ok(top)) = (
        camera.world_to_viewport(eye, centre - half_axis),
        camera.world_to_viewport(eye, centre + half_axis),
    ) else {
        return false;
    };
    let axis = top - bottom;
    let length_squared = axis.length_squared();
    let t = if length_squared > 0.0 {
        ((cursor - bottom).dot(axis) / length_squared).clamp(0.0, 1.0)
    } else {
        0.0
    };
    cursor.distance_squared(bottom + axis * t) <= PICK_ALLOWANCE_PX.powi(2)
}

fn order_on_right_click(
    buttons: Res<ButtonInput<MouseButton>>,
    pointer: Res<Pointer>,
    selection: Res<Selection>,
    mut game: ResMut<Match>,
) {
    if !buttons.just_pressed(MouseButton::Right) || selection.0.is_empty() {
        return;
    }
    let Some(DeckHit { island, local, .. }) = pointer.deck else {
        return;
    };
    let Match { sim, outbox, .. } = &mut *game;
    let Some(deck) = sim.islands().get(usize::from(island.0)) else {
        return;
    };
    let layer = Layer::Deck;
    let Some(cell) = sim.grid(island, layer).cell_at(to_pos2(local)) else {
        return;
    };
    outbox.push(SimAction::Move {
        squads: selection.0.clone(),
        to: Dest {
            island,
            layer,
            cell,
        },
        attack: false,
    });
    info!(
        "Ordered {} squads to {} {},{}",
        selection.0.len(),
        deck.name,
        cell.col,
        cell.row
    );
}

fn stop_on_key(actions: Res<Actions<Action>>, selection: Res<Selection>, mut game: ResMut<Match>) {
    if actions.just_pressed(Action::Stop) && !selection.0.is_empty() {
        game.outbox.push(SimAction::Stop {
            squads: selection.0.clone(),
        });
        info!("Stopped {} squads", selection.0.len());
    }
}

fn show_selection(
    selection: Res<Selection>,
    views: Query<&SquadView>,
    mut rings: Query<(&ChildOf, &mut Visibility), With<SelectionRing>>,
) {
    for (parent, mut visibility) in &mut rings {
        if let Ok(view) = views.get(parent.parent()) {
            visibility.set_if_neq(selection.ring_visibility(view.0));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, time::Duration};

    use af_sim::{
        Cell, IslandId, Order, Seat, Tick,
        trace::{Scenario, SquadSpawn},
    };
    use bevy::{
        camera::{CameraProjection, RenderTargetInfo},
        input::{ButtonState, mouse::MouseButtonInput},
        math::DVec2,
        time::TimeUpdateStrategy,
        window::WindowResolution,
    };
    use gt_settings::OpenSettings;

    use super::*;
    use crate::{
        camera::MAX_ZOOM_M,
        driver::LookAt,
        tests::{SKELETON_SCENARIO, Scratch, app, game_app, mouse, tap},
    };

    const STILLHOLD: IslandId = IslandId(0);
    const FIRST: SquadId = SquadId(1);

    fn skeleton(scratch: &Scratch) -> App {
        app(scratch, &["--scenario", SKELETON_SCENARIO])
    }

    // Let Update process presses while keeping the fixed driver from draining the outbox.
    fn freeze_clock(app: &mut App) {
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
    }

    fn point(app: &mut App, island: IslandId, local: [f32; 2]) {
        *app.world_mut().resource_mut::<Pointer>() = Pointer {
            screen: Some(Vec2::new(100.0, 100.0)),
            deck: Some(DeckHit {
                island,
                local,
                distance: 540.0,
            }),
        };
    }

    fn click(app: &mut App, button: MouseButton) {
        mouse(app, button, ButtonState::Pressed);
        app.update();
        mouse(app, button, ButtonState::Released);
        app.update();
    }

    fn select_first(app: &mut App) {
        point(app, STILLHOLD, [0.0, 0.0]);
        click(app, MouseButton::Left);
        assert_eq!(selection(app), &[FIRST]);
    }

    fn selection(app: &App) -> &[SquadId] {
        &app.world().resource::<Selection>().0
    }

    fn game(app: &App) -> &Match {
        app.world().resource::<Match>()
    }

    fn tick(app: &App) -> Tick {
        game(app).sim.tick()
    }

    fn frames(app: &mut App, count: u32) {
        for _ in 0..count {
            app.update();
        }
    }

    fn move_to(col: u16, row: u16) -> SimAction {
        SimAction::Move {
            squads: vec![FIRST],
            to: Dest {
                island: STILLHOLD,
                layer: Layer::Deck,
                cell: Cell { col, row },
            },
            attack: false,
        }
    }

    fn projected_skeleton(scratch: &Scratch, scale: f32, agent_playtest: bool) -> (App, Entity) {
        let mut flags = vec!["--scenario", SKELETON_SCENARIO];
        if agent_playtest {
            flags.push("--agent-playtest");
        }
        let mut app = game_app(scratch, &flags);
        freeze_clock(&mut app);
        let window = app
            .world_mut()
            .spawn((
                Window {
                    focused: true,
                    resolution: WindowResolution::new(1_280, 720).with_scale_factor_override(scale),
                    ..default()
                },
                PrimaryWindow,
            ))
            .id();
        frames(&mut app, 2);

        let world = app.world_mut();
        let (mut camera, projection) = world
            .query_filtered::<(&mut Camera, &Projection), With<OrbitCamera>>()
            .single_mut(world)
            .unwrap();
        let Projection::Perspective(projection) = projection else {
            panic!("expected a perspective orbit camera");
        };
        let mut projection = projection.clone();
        projection.update(1_280.0, 720.0);
        camera.computed.clip_from_view = projection.get_clip_from_view();
        camera.computed.target_info = Some(RenderTargetInfo {
            physical_size: UVec2::new(1_280, 720),
            scale_factor: scale,
        });
        (app, window)
    }

    fn zoom_out(app: &mut App) {
        app.world_mut().write_message(LookAt {
            x_m: -600.0,
            y_m: 0.0,
            distance_m: MAX_ZOOM_M,
        });
        app.update();
    }

    fn click_pixel(app: &mut App, window: Entity, pixel: DVec2) {
        let world = app.world_mut();
        world
            .get_mut::<Window>(window)
            .unwrap()
            .set_physical_cursor_position(Some(pixel));
        for state in [ButtonState::Pressed, ButtonState::Released] {
            world.write_message(MouseButtonInput {
                button: MouseButton::Left,
                state,
                window,
            });
        }
        app.update();
    }

    #[test]
    fn a_physical_click_on_the_drawn_squad_selects_it_at_both_window_scales() {
        let scratch = Scratch::new("input-projected-squad");
        for scale in [1.0, 2.0] {
            for agent_playtest in [false, true] {
                let (mut app, window) = projected_skeleton(&scratch, scale, agent_playtest);
                let mut rings = app
                    .world_mut()
                    .query_filtered::<&Visibility, With<SelectionRing>>();
                for pixel in [DVec2::new(637.0, 349.0), DVec2::new(640.0, 360.0)] {
                    click_pixel(&mut app, window, pixel);
                    assert_eq!(selection(&app), &[FIRST], "{pixel} at scale {scale}");
                    assert_eq!(*rings.single(app.world()).unwrap(), Visibility::Inherited);

                    click_pixel(&mut app, window, DVec2::new(665.0, 380.0));
                    let deck = app.world().resource::<Pointer>().deck.unwrap();
                    assert_eq!(deck.island, STILLHOLD);
                    assert!(selection(&app).is_empty());
                    assert_eq!(*rings.single(app.world()).unwrap(), Visibility::Hidden);
                }
            }
        }
    }

    #[test]
    fn a_distant_squad_keeps_its_logical_pixel_click_allowance() {
        let scratch = Scratch::new("input-projected-squad-far");
        let (mut app, window) = projected_skeleton(&scratch, 2.0, false);
        zoom_out(&mut app);

        // About eight logical pixels east of the capsule, well outside its deck disk.
        click_pixel(&mut app, window, DVec2::new(655.0, 358.0));
        assert_eq!(selection(&app), &[FIRST]);
        click_pixel(&mut app, window, DVec2::new(665.0, 380.0));
        assert!(selection(&app).is_empty());
    }

    #[test]
    fn the_ring_keeps_its_logical_pixel_size_on_the_deck_at_both_zooms() {
        let scratch = Scratch::new("input-projected-ring");
        for scale in [1.0, 2.0] {
            let (mut app, window) = projected_skeleton(&scratch, scale, false);
            click_pixel(&mut app, window, DVec2::new(640.0, 360.0));
            for distance in [300.0, MAX_ZOOM_M] {
                if distance == MAX_ZOOM_M {
                    zoom_out(&mut app);
                }
                let world = app.world_mut();
                let mut cameras = world.query::<(&Camera, &GlobalTransform, &OrbitCamera)>();
                let mut rings = world.query_filtered::<
                    (&Mesh3d, &GlobalTransform, &Visibility),
                    With<SelectionRing>,
                >();
                let (camera, eye, orbit) = cameras.single(world).unwrap();
                assert_eq!(orbit.0.distance, distance);
                let (mesh, ring, visibility) = rings.single(world).unwrap();
                assert_eq!(*visibility, Visibility::Inherited);
                let vertices = world
                    .resource::<Assets<Mesh>>()
                    .get(&mesh.0)
                    .unwrap()
                    .attribute(Mesh::ATTRIBUTE_POSITION)
                    .unwrap()
                    .as_float3()
                    .unwrap();
                let project = |vertex| {
                    let point = ring.transform_point(Vec3::from_array(vertex));
                    assert!((point.y - 460.05).abs() < 1e-3);
                    camera.world_to_viewport(eye, point).unwrap()
                };
                let (mut min, mut max) =
                    (Vec2::splat(f32::INFINITY), Vec2::splat(f32::NEG_INFINITY));
                // Bevy's annulus stores alternating inner and outer vertices.
                for pair in vertices.as_chunks::<2>().0 {
                    let inner = project(pair[0]);
                    let outer = project(pair[1]);
                    let stroke = inner.distance(outer);
                    assert!(stroke >= 2.0, "{stroke} px at {distance} m, scale {scale}");
                    min = min.min(outer);
                    max = max.max(outer);
                }
                let diameter = (max - min).min_element();
                assert!(
                    diameter >= 14.0,
                    "{diameter} px at {distance} m, scale {scale}"
                );
            }
        }
    }

    #[test]
    fn without_a_window_the_pointer_is_left_as_it_was() {
        let scratch = Scratch::new("input-no-window");
        let mut app = skeleton(&scratch);
        point(&mut app, STILLHOLD, [0.0, 0.0]);
        frames(&mut app, 3);

        let pointer = app.world().resource::<Pointer>();
        assert_eq!(pointer.screen, Some(Vec2::new(100.0, 100.0)));
        let deck = pointer.deck.unwrap();
        assert_eq!(deck.island, STILLHOLD);
        assert_eq!(deck.local, [0.0, 0.0]);
        assert_eq!(deck.distance, 540.0);
    }

    #[test]
    fn a_window_without_a_cursor_clears_the_pointer() {
        let scratch = Scratch::new("input-no-cursor");
        let mut app = skeleton(&scratch);
        point(&mut app, STILLHOLD, [0.0, 0.0]);
        app.world_mut().spawn((Window::default(), PrimaryWindow));
        app.update();

        let pointer = app.world().resource::<Pointer>();
        assert!(pointer.screen.is_none());
        assert!(pointer.deck.is_none());
    }

    #[test]
    fn a_left_click_on_a_squad_selects_it() {
        let scratch = Scratch::new("input-select");
        let mut app = skeleton(&scratch);
        point(&mut app, STILLHOLD, [0.0, 0.0]);
        mouse(&mut app, MouseButton::Left, ButtonState::Pressed);
        app.update();
        assert_eq!(selection(&app), &[FIRST]);
    }

    #[test]
    fn a_left_click_on_bare_deck_clears_the_selection() {
        let scratch = Scratch::new("input-deselect");
        let mut app = skeleton(&scratch);
        select_first(&mut app);
        point(&mut app, STILLHOLD, [50.0, 50.0]);
        click(&mut app, MouseButton::Left);
        assert!(selection(&app).is_empty());
    }

    #[test]
    fn an_enemy_squad_cannot_be_selected() {
        let scratch = Scratch::new("input-select-seat");
        let mut scenario: Scenario =
            ron::from_str(&fs::read_to_string(SKELETON_SCENARIO).unwrap()).unwrap();
        scenario.squads.push(SquadSpawn {
            seat: Seat::East,
            unit: "Tideline Skirmishers".to_owned(),
            at: Dest {
                island: STILLHOLD,
                layer: Layer::Deck,
                cell: Cell { col: 67, row: 64 },
            },
        });
        let path = scratch.0.join("both-seats.ron");
        fs::write(&path, ron::to_string(&scenario).unwrap()).unwrap();
        let path = path.to_str().unwrap();

        for (seat, own, enemy, expected) in [
            ("west", [0.0, 0.0], [5.0, -1.0], FIRST),
            ("east", [5.0, -1.0], [0.0, 0.0], SquadId(2)),
        ] {
            let mut app = app(&scratch, &["--scenario", path, "--seat", seat]);
            point(&mut app, STILLHOLD, own);
            click(&mut app, MouseButton::Left);
            assert_eq!(selection(&app), &[expected]);
            point(&mut app, STILLHOLD, enemy);
            click(&mut app, MouseButton::Left);
            assert!(selection(&app).is_empty());
        }
    }

    #[test]
    fn a_right_click_orders_the_selection_to_the_cell_under_the_pointer() {
        let scratch = Scratch::new("input-move");
        let mut app = skeleton(&scratch);
        freeze_clock(&mut app);
        select_first(&mut app);
        point(&mut app, STILLHOLD, [69.0, -0.5]);

        mouse(&mut app, MouseButton::Right, ButtonState::Pressed);
        app.update();
        assert_eq!(game(&app).outbox, [move_to(99, 64)]);

        mouse(&mut app, MouseButton::Right, ButtonState::Released);
        app.update();
        assert_eq!(game(&app).outbox, [move_to(99, 64)]);
    }

    #[test]
    fn a_right_click_on_the_high_deck_edge_orders_the_edge_cell() {
        let scratch = Scratch::new("input-move-edge");
        let mut app = skeleton(&scratch);
        freeze_clock(&mut app);
        select_first(&mut app);

        let decks = &app.world().resource::<DeckRects>().all;
        let hit = ray_to_deck([-470.0, 1_000.0, 130.0], [0.0, -1.0, 0.0], decks).unwrap();
        assert_eq!(hit.island, STILLHOLD);
        assert_eq!(hit.local, [130.0, 130.0]);
        app.world_mut().resource_mut::<Pointer>().deck = Some(hit);
        click(&mut app, MouseButton::Right);
        assert_eq!(game(&app).outbox, [move_to(129, 129)]);
    }

    #[test]
    fn a_right_click_off_every_deck_orders_nothing() {
        let scratch = Scratch::new("input-move-nowhere");
        let mut app = skeleton(&scratch);
        freeze_clock(&mut app);
        point(&mut app, STILLHOLD, [69.0, -0.5]);
        click(&mut app, MouseButton::Right);
        assert!(game(&app).outbox.is_empty());

        select_first(&mut app);
        *app.world_mut().resource_mut::<Pointer>() = Pointer::default();
        click(&mut app, MouseButton::Right);
        assert!(game(&app).outbox.is_empty());
    }

    #[test]
    fn s_stops_the_selection() {
        let scratch = Scratch::new("input-stop");
        let mut app = skeleton(&scratch);
        freeze_clock(&mut app);
        tap(&mut app, KeyCode::KeyS);
        assert!(game(&app).outbox.is_empty());

        select_first(&mut app);
        tap(&mut app, KeyCode::KeyS);
        assert_eq!(
            game(&app).outbox,
            [SimAction::Stop {
                squads: vec![FIRST]
            }]
        );
    }

    #[test]
    fn nothing_is_ordered_in_a_replay_or_with_the_settings_open() {
        let settings_scratch = Scratch::new("input-settings");
        let mut settings = skeleton(&settings_scratch);
        let replay_scratch = Scratch::new("input-replay");
        let path = replay_scratch.0.join("replay.log");
        fs::write(&path, game(&settings).log.to_text()).unwrap();
        let replay = app(&replay_scratch, &["--replay", path.to_str().unwrap()]);
        assert!(replay.world().resource::<Driver>().replaying);

        settings.world_mut().write_message(OpenSettings);
        settings.update();
        assert!(settings.world().contains_resource::<SettingsOpen>());
        for mut app in [replay, settings] {
            freeze_clock(&mut app);
            point(&mut app, STILLHOLD, [0.0, 0.0]);
            click(&mut app, MouseButton::Left);
            assert!(selection(&app).is_empty());

            // Exercise the order guards even when there is already a selection.
            app.world_mut().resource_mut::<Selection>().0.push(FIRST);
            point(&mut app, STILLHOLD, [69.0, -0.5]);
            click(&mut app, MouseButton::Right);
            tap(&mut app, KeyCode::KeyS);
            assert!(game(&app).outbox.is_empty());
        }
    }

    #[test]
    fn mouse_presses_are_ignored_on_the_frame_settings_closes() {
        let scratch = Scratch::new("input-settings-close");
        for button in [MouseButton::Right, MouseButton::Left] {
            let mut app = skeleton(&scratch);
            freeze_clock(&mut app);
            select_first(&mut app);
            point(&mut app, STILLHOLD, [69.0, -0.5]);

            // Reproduce a Settings dismissal whose marker removal is visible to match input.
            app.insert_resource(SettingsOpen).add_systems(
                Update,
                (|world: &mut World| {
                    world.remove_resource::<SettingsOpen>();
                })
                .before(MatchSystems::Input),
            );
            mouse(&mut app, button, ButtonState::Pressed);
            app.update();

            assert!(!app.world().contains_resource::<SettingsOpen>());
            assert_eq!(selection(&app), &[FIRST]);
            assert!(game(&app).outbox.is_empty());
        }
    }

    #[test]
    fn a_lost_squad_leaves_the_selection() {
        let scratch = Scratch::new("input-prune");
        let mut app = skeleton(&scratch);
        app.world_mut().resource_mut::<Selection>().0 = vec![FIRST, SquadId(99)];
        app.update();
        assert_eq!(selection(&app), &[FIRST]);
    }

    #[test]
    fn the_ring_follows_the_selection() {
        let scratch = Scratch::new("input-ring");
        let mut app = skeleton(&scratch);
        let mut rings = app
            .world_mut()
            .query_filtered::<(&ChildOf, &Visibility), With<SelectionRing>>();
        let (parent, visibility) = rings.single(app.world()).unwrap();
        assert_eq!(
            app.world().get::<SquadView>(parent.parent()).unwrap().0,
            FIRST
        );
        assert_eq!(*visibility, Visibility::Hidden);

        select_first(&mut app);
        assert_eq!(*rings.single(app.world()).unwrap().1, Visibility::Inherited);
        point(&mut app, STILLHOLD, [50.0, 50.0]);
        click(&mut app, MouseButton::Left);
        assert_eq!(*rings.single(app.world()).unwrap().1, Visibility::Hidden);
    }

    #[test]
    fn a_right_clicked_squad_walks_there_and_stops_on_s() {
        let scratch = Scratch::new("input-move-then-stop");
        let mut app = skeleton(&scratch);
        let mut views = app
            .world_mut()
            .query_filtered::<&Transform, With<SquadView>>();
        select_first(&mut app);
        point(&mut app, STILLHOLD, [69.0, -0.5]);
        click(&mut app, MouseButton::Right);
        let remaining = 400 - tick(&app);
        frames(&mut app, remaining);
        assert_eq!(tick(&app), 400);
        let arrived = views.single(app.world()).unwrap().translation;
        assert_eq!([arrived.x, arrived.z], [-531.0, -1.0]);

        point(&mut app, STILLHOLD, [-69.0, -0.5]);
        click(&mut app, MouseButton::Right);
        frames(&mut app, 40);
        assert!(matches!(
            game(&app).sim.squad(FIRST).unwrap().order,
            Order::Move { .. }
        ));
        assert!(views.single(app.world()).unwrap().translation.x < arrived.x);
        tap(&mut app, KeyCode::KeyS);
        frames(&mut app, 40);

        assert_eq!(game(&app).sim.squad(FIRST).unwrap().order, Order::Idle);
        let stopped = views.single(app.world()).unwrap().translation;
        assert!((-669.0..arrived.x).contains(&stopped.x));
        frames(&mut app, 5);
        assert_eq!(views.single(app.world()).unwrap().translation, stopped);
    }
}
