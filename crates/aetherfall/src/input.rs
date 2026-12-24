//! Turns match input into selection changes and queued simulation orders.

use std::time::Duration;

use af_home::rate::HomeSpeed;
use af_sim::{Action as SimAction, Dest, IslandId, Layer, Place, Pos2, Refusal, Squad, SquadId};
use bevy::{
    camera::NormalizedRenderTarget,
    ecs::system::SystemParam,
    input::{InputSystems, common_conditions::input_just_pressed},
    picking::{hover::HoverMap, pointer::PointerId},
    prelude::*,
    render::{
        Render, RenderApp, RenderSystems,
        camera::ExtractedCamera,
        render_resource::PipelineCache,
        sync_world::MainEntity,
        view::{ViewTarget, window::ExtractedWindow},
    },
    ui::UiScale,
    window::{PrimaryWindow, WindowEvent},
};
use gt_camera::OrbitCamera;
use gt_hud::keys_on_world;
use gt_select::is_drag;
use gt_settings::{Actions, Binding, Bindings, Dialog, settings_closed};

use crate::{
    Action, AppState, GameFlags, MatchSystems,
    convert::metres,
    driver::{BattlePace, Driver, Match},
    hud::UnreachableNotice,
    pause::pause_closed,
    pick::{
        Button, Clicked, DeckHit, DeckSurface, OrderMode, order_for, pylon_on, ray_to_deck, to_pos2,
    },
    select::{
        Candidate, ClickMemory, OnScreen, box_select, outline, pick, prune, recall_group,
        same_type, set_group,
    },
    soldier_proxy::SquadPick,
    sync::{SelectionRing, SquadView},
    ui_feedback::settings_closed_at_frame_start,
    ui_theme::UiTheme,
};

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

    fn log_count(&self) {
        if !self.0.is_empty() {
            info!("Selected {} squads", self.0.len());
        }
    }
}

#[derive(Resource, Default)]
pub(crate) struct Pointer {
    pub screen: Option<Vec2>,
    pub deck: Option<DeckHit>,
}

#[derive(Resource, Default)]
pub(crate) struct OnScreenSquads(pub Vec<OnScreen>);

#[derive(Resource, Default)]
struct LeftGesture {
    press: Option<LeftPress>,
    clicks: ClickMemory,
}

const GROUP_ACTIONS: [Action; 9] = [
    Action::Group1,
    Action::Group2,
    Action::Group3,
    Action::Group4,
    Action::Group5,
    Action::Group6,
    Action::Group7,
    Action::Group8,
    Action::Group9,
];

#[derive(Resource, Default)]
struct ControlGroups([Vec<SquadId>; GROUP_ACTIONS.len()]);

#[derive(Resource, Default)]
pub(crate) struct MouseGestures {
    left_release_shifted: bool,
    right_order: bool,
    pub(crate) start_rotation: bool,
    pub(crate) focus_lost: bool,
}

struct LeftPress {
    start: Vec2,
    last: Vec2,
    picked: Option<SquadId>,
    at: Duration,
    // Clicks take effect immediately. Restore the old selection once a box starts.
    before_click: Option<Vec<SquadId>>,
}

impl LeftPress {
    fn bounds(&self) -> Option<Rect> {
        self.before_click
            .is_none()
            .then(|| Rect::from_corners(self.start, self.last))
    }
}

#[derive(Component)]
struct SelectionBox;

pub(crate) fn add_mouse_gestures(app: &mut App) {
    app.init_resource::<LeftGesture>()
        .init_resource::<MouseGestures>()
        .add_systems(PreUpdate, classify_mouse_gestures.after(InputSystems));
}

pub(crate) fn add_input(app: &mut App) {
    add_mouse_gestures(app);
    if app
        .world()
        .get_resource::<GameFlags>()
        .is_some_and(|flags| flags.0.agent_playtest && flags.0.battle_requested)
        && let Some(render_app) = app.get_sub_app_mut(RenderApp)
    {
        render_app.add_systems(
            Render,
            log_battle_presentation
                .after(RenderSystems::Render)
                .before(RenderSystems::Cleanup),
        );
    }
    app.init_resource::<Selection>()
        .init_resource::<ControlGroups>()
        .init_resource::<OrderMode>()
        .init_resource::<Pointer>()
        .init_resource::<OnScreenSquads>()
        .init_resource::<UnreachableNotice>()
        .add_systems(OnEnter(AppState::Match), spawn_selection_box)
        .add_systems(
            Update,
            cancel_world_input
                .in_set(MatchSystems::Input)
                .run_if(not(pause_closed.and_then(settings_closed())))
                .run_if(in_state(AppState::Match)),
        )
        .add_systems(
            PostUpdate,
            draw_selection_box
                .before(bevy::ui::UiSystems::Layout)
                .run_if(in_state(AppState::Match)),
        )
        .configure_sets(Update, MatchSystems::Input.before(MatchSystems::Sync))
        .add_systems(
            OnExit(AppState::Match),
            (
                cancel_world_input,
                |mut selection: ResMut<Selection>,
                 mut groups: ResMut<ControlGroups>,
                 mut pointer: ResMut<Pointer>,
                 mut projected: ResMut<OnScreenSquads>| {
                    selection.0.clear();
                    *groups = ControlGroups::default();
                    *pointer = Pointer::default();
                    projected.0.clear();
                },
            ),
        )
        .add_systems(
            Update,
            (
                project_squads,
                aim_pointer,
                (
                    arm_attack_move,
                    (
                        select_on_click
                            .run_if(input_just_pressed(MouseButton::Left))
                            .run_if(pointer_reaches_scene),
                        finish_left_gesture,
                    )
                        .chain()
                        .run_if(|mode: Res<OrderMode>| *mode == OrderMode::Normal),
                )
                    .chain()
                    .run_if(|driver: Res<Driver>| !driver.replaying)
                    .run_if(settings_closed_at_frame_start),
                prune_selection,
                (control_groups_on_key, order_on_click, orders_on_key)
                    .chain()
                    .run_if(|driver: Res<Driver>| !driver.replaying)
                    .run_if(settings_closed_at_frame_start),
                show_selection,
            )
                .chain()
                .in_set(MatchSystems::Input)
                .run_if(in_state(AppState::Match))
                .run_if(pause_closed)
                .run_if(settings_closed()),
        )
        .add_systems(
            Update,
            speed_on_key
                .in_set(MatchSystems::Input)
                .run_if(in_state(AppState::Match))
                .run_if(keys_on_world())
                .run_if(not(any_with_component::<Dialog>))
                .run_if(pause_closed)
                .run_if(settings_closed()),
        );
}

/// The keys of Home's clock, in the battle too. One that has ended stands.
fn speed_on_key(actions: Res<Actions<Action>>, game: Res<Match>, mut pace: ResMut<BattlePace>) {
    if game.sim.outcome().is_some() || actions.just_pressed(Action::Pause) {
        return;
    }
    if actions.just_pressed(Action::HomePause) {
        pace.toggle_pause();
    } else if actions.just_pressed(Action::HomeNormal) {
        pace.run_at(HomeSpeed::One);
    } else if actions.just_pressed(Action::HomeDouble) {
        pace.run_at(HomeSpeed::Two);
    } else if actions.just_pressed(Action::HomeTriple) {
        pace.run_at(HomeSpeed::Three);
    }
}

fn log_battle_presentation(
    windows: Query<(&MainEntity, &ExtractedWindow), With<PrimaryWindow>>,
    cameras: Query<(&ExtractedCamera, &ViewTarget, Has<Camera3d>)>,
    pipelines: Res<PipelineCache>,
    mut last_size: Local<Option<UVec2>>,
) {
    let Ok((entity, window)) = windows.single() else {
        return;
    };
    let size = UVec2::new(window.physical_width, window.physical_height);
    // Above Render scale 1x the 3D view draws into an image and another camera shows it.
    let scene_in_an_image = cameras.iter().any(|(camera, view, scene)| {
        scene
            && matches!(camera.target, Some(NormalizedRenderTarget::Image(_)))
            && view.needs_present()
    });
    // The renderer takes the acquired surface texture when it queues a present.
    // Check that the 3D view's picture drew to it and its pipelines have finished compiling.
    if *last_size != Some(size)
        && window.swap_chain_texture_view.is_some()
        && window.swap_chain_texture.is_none()
        && pipelines.waiting_pipelines().next().is_none()
        && cameras.iter().any(|(camera, view, scene)| {
            matches!(&camera.target, Some(NormalizedRenderTarget::Window(w)) if w.entity() == entity.id())
                && (scene || scene_in_an_image)
                && camera.physical_target_size == Some(size)
                && view.needs_present()
        })
    {
        *last_size = Some(size);
        debug!("Battle frame presented at {}x{}", size.x, size.y);
    }
}

fn project_squads(
    cameras: Query<(&Camera, &GlobalTransform), With<OrbitCamera>>,
    views: Query<(&SquadView, &GlobalTransform)>,
    surfaces: Query<(&DeckSurface, &Transform)>,
    game: Res<Match>,
    mut projected: ResMut<OnScreenSquads>,
) {
    projected.0.clear();
    let Ok((camera, eye)) = cameras.single() else {
        return;
    };
    let Some(viewport) = camera.logical_viewport_rect() else {
        return;
    };
    for (view, transform) in &views {
        let Some(squad) = game.sim.squad(view.0) else {
            continue;
        };
        // Empty squads would change Shift-box and double-click decisions before pruning.
        if selectable_deck_position(&game, squad).is_none() {
            continue;
        }
        // The capsule mesh is centred on its interpolated view transform.
        let centre = transform.translation();
        if let Ok(at) = camera.world_to_viewport(eye, centre)
            && viewport.contains(at)
            && let Ok(ray) = camera.viewport_to_world(eye, at)
            && ray_to_deck(ray, surfaces.iter())
                .is_none_or(|hit| (centre - ray.origin).dot(*ray.direction) <= hit.distance)
        {
            projected.0.push(OnScreen {
                squad: view.0,
                unit: squad.unit,
                at,
            });
        }
    }
    projected.0.sort_unstable_by_key(|s| s.squad);
}

/// UI that keeps the mouse from the scene. A name standing on the Table (a `WorldAnchor` label)
/// takes its own click but lets the camera's wheel and drags through to the scene.
pub(crate) type SceneCovers<'w, 's> =
    Query<'w, 's, (), (With<Node>, Without<crate::widgets::WorldAnchor>)>;

/// Whether the mouse is off every UI node that covers the scene.
pub(crate) fn pointer_reaches_scene(hover: Option<Res<HoverMap>>, nodes: SceneCovers) -> bool {
    hover
        .as_deref()
        .and_then(|map| map.get(&PointerId::Mouse))
        .is_none_or(|hits| !hits.keys().any(|&entity| nodes.contains(entity)))
}

fn cancel_world_input(mut gesture: ResMut<LeftGesture>, mut mode: ResMut<OrderMode>) {
    *gesture = LeftGesture::default();
    mode.set_if_neq(OrderMode::Normal);
}

// ButtonInput has already collapsed the frame to its final modifier state.
fn classify_mouse_gestures(
    mut events: MessageReader<WindowEvent>,
    windows: Query<(), With<PrimaryWindow>>,
    state: Res<State<AppState>>,
    mut shifts: Local<[bool; 2]>,
    mut buttons: ResMut<ButtonInput<MouseButton>>,
    mut gesture: ResMut<LeftGesture>,
    mut mouse: ResMut<MouseGestures>,
) {
    *mouse = MouseGestures::default();
    let in_match = *state.get() == AppState::Match;
    let mut focused = true;
    for event in events.read() {
        match event {
            WindowEvent::KeyboardInput(key) => match key.key_code {
                KeyCode::ShiftLeft => shifts[0] = key.state.is_pressed(),
                KeyCode::ShiftRight => shifts[1] = key.state.is_pressed(),
                _ => {}
            },
            WindowEvent::KeyboardFocusLost(_) => *shifts = [false; 2],
            WindowEvent::WindowFocused(focus) if windows.contains(focus.window) => {
                focused = focus.focused;
                if !focused {
                    *shifts = [false; 2];
                    if in_match {
                        *mouse = MouseGestures::default();
                        *gesture = LeftGesture::default();
                        // Either release may go to another window.
                        buttons.reset(MouseButton::Left);
                    }
                    buttons.reset(MouseButton::Right);
                    mouse.focus_lost = true;
                }
            }
            WindowEvent::MouseButtonInput(button)
                if matches!(button.button, MouseButton::Left | MouseButton::Right) =>
            {
                let pressed = button.state.is_pressed();
                if in_match && mouse.focus_lost {
                    // The reset discarded Bevy's frame summary. Replay the remaining edges.
                    if pressed {
                        if !focused {
                            continue;
                        }
                        buttons.press(button.button);
                    } else {
                        buttons.release(button.button);
                    }
                }
                let shifted = shifts.contains(&true);
                match button.button {
                    MouseButton::Left if !pressed => mouse.left_release_shifted = shifted,
                    MouseButton::Right => {
                        mouse.right_order |= pressed && !shifted;
                        mouse.start_rotation = pressed && shifted;
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

fn finish_left_gesture(
    buttons: Res<ButtonInput<MouseButton>>,
    mouse: Res<MouseGestures>,
    pointer: Res<Pointer>,
    projected: Res<OnScreenSquads>,
    mut gesture: ResMut<LeftGesture>,
    mut selection: ResMut<Selection>,
) {
    let LeftGesture { press, clicks } = &mut *gesture;
    let Some(active) = press else {
        // A press on UI or outside the window breaks a sequence of world clicks.
        if buttons.just_pressed(MouseButton::Left) {
            *clicks = ClickMemory::default();
        }
        return;
    };
    // A release outside the window has no cursor position.
    if let Some(cursor) = pointer.screen {
        active.last = cursor;
    }
    if is_drag(active.start.to_array(), active.last.to_array())
        && let Some(previous) = active.before_click.take()
    {
        selection.0 = previous;
        *clicks = ClickMemory::default();
    }
    if buttons.pressed(MouseButton::Left) {
        return;
    }
    if let Some(bounds) = active.bounds() {
        let inside = box_select(bounds, &projected.0);
        if !inside.is_empty() && mouse.left_release_shifted {
            selection.0.extend(inside);
            selection.0.sort_unstable();
            selection.0.dedup();
        } else {
            selection.0 = inside;
        }
        info!("Box selected {} squads", selection.0.len());
        selection.log_count();
    } else if let Some(picked) = active.picked {
        if clicks.click(picked, active.at) {
            let matching = same_type(picked, &projected.0);
            if matching.len() > 1 {
                selection.0 = matching;
                selection.log_count();
            }
        }
    } else {
        *clicks = ClickMemory::default();
    }
    *press = None;
}

fn spawn_selection_box(mut commands: Commands) {
    commands.spawn((
        SelectionBox,
        Node {
            position_type: PositionType::Absolute,
            display: Display::None,
            ..default()
        },
        BorderColor::all(UiTheme::ACCENT),
        BackgroundColor(UiTheme::ACCENT.with_alpha(0.12)),
        GlobalZIndex(-1),
        Pickable::IGNORE,
        DespawnOnExit(AppState::Match),
    ));
}

fn draw_selection_box(
    gesture: Res<LeftGesture>,
    scale: Option<Res<UiScale>>,
    mut node: Single<&mut Node, With<SelectionBox>>,
) {
    let Some(bounds) = gesture.press.as_ref().and_then(LeftPress::bounds) else {
        if node.display != Display::None {
            node.display = Display::None;
        }
        return;
    };
    let scale = scale.as_deref().map_or(1.0, |scale| scale.0);
    let min = bounds.min / scale;
    let size = bounds.size() / scale;
    node.display = Display::Flex;
    node.left = Val::Px(min.x);
    node.top = Val::Px(min.y);
    node.width = Val::Px(size.x);
    node.height = Val::Px(size.y);
    node.border = UiRect::all(Val::Px(1.0 / scale));
}

fn aim_pointer(
    windows: Query<&Window, With<PrimaryWindow>>,
    cameras: Query<(&Camera, &GlobalTransform), With<OrbitCamera>>,
    surfaces: Query<(&DeckSurface, &Transform)>,
    mut pointer: ResMut<Pointer>,
) {
    let Ok(window) = windows.single() else {
        return;
    };
    pointer.screen = window.cursor_position();
    pointer.deck = pointer.screen.and_then(|screen| {
        let (camera, transform) = cameras.single().ok()?;
        let ray = camera.viewport_to_world(transform, screen).ok()?;
        ray_to_deck(ray, surfaces.iter())
    });
}

fn prune_selection(game: Res<Match>, mut selection: ResMut<Selection>) {
    let before = selection.0.len();
    prune(&mut selection.0, |id| can_command(&game, id));
    if selection.0.len() != before {
        selection.log_count();
    }
}

fn can_command(game: &Match, id: SquadId) -> bool {
    game.sim
        .squad(id)
        .is_some_and(|squad| is_living_friendly(game, squad))
}

fn is_living_friendly(game: &Match, squad: &Squad) -> bool {
    squad.seat == game.human && has_living_soldier(game, squad)
}

pub(crate) fn has_living_soldier(game: &Match, squad: &Squad) -> bool {
    squad.living(game.sim.data().unit(squad.unit)) > 0
}

fn control_groups_on_key(
    actions: Res<Actions<Action>>,
    bindings: Res<Bindings<Action>>,
    keys: Res<ButtonInput<KeyCode>>,
    game: Res<Match>,
    mut groups: ResMut<ControlGroups>,
    mut selection: ResMut<Selection>,
    mut gesture: ResMut<LeftGesture>,
) {
    let default_modifier =
        bindings.binding(Action::GroupModifier) == Binding::Key(KeyCode::ControlLeft);
    let storing = actions.pressed(Action::GroupModifier)
        || (default_modifier && keys.pressed(KeyCode::ControlRight));
    for (slot, &action) in GROUP_ACTIONS.iter().enumerate() {
        if !actions.just_pressed(action) {
            continue;
        }
        let group = slot + 1;
        if storing {
            set_group(&mut groups.0, slot, &selection.0);
            debug!(
                "Control group {group} stored {} squads",
                groups.0[slot].len()
            );
        } else {
            let recalled = recall_group(&mut groups.0, slot, |id| can_command(&game, id));
            debug!("Control group {group} recalled {} squads", recalled.len());
            if !recalled.is_empty() {
                selection.0.clear();
                selection.0.extend_from_slice(recalled);
                selection.log_count();
                *gesture = LeftGesture::default();
            }
        }
    }
}

fn selectable_deck_position(game: &Match, squad: &Squad) -> Option<(IslandId, Pos2)> {
    if !is_living_friendly(game, squad) {
        return None;
    }
    deck_position(squad)
}

fn deck_position(squad: &Squad) -> Option<(IslandId, Pos2)> {
    match squad.place {
        Place::Ground {
            island,
            layer: Layer::Deck,
            pos,
        } => Some((island, pos)),
        _ => None,
    }
}

type PickableSquadView = (
    &'static SquadView,
    Option<&'static Mesh3d>,
    &'static GlobalTransform,
    &'static Visibility,
    Option<&'static SquadPick>,
);

#[derive(SystemParam)]
struct SquadPicker<'w, 's> {
    cameras: Query<
        'w,
        's,
        (
            &'static Camera,
            &'static GlobalTransform,
            &'static OrbitCamera,
        ),
    >,
    views: Query<'w, 's, PickableSquadView>,
    meshes: Res<'w, Assets<Mesh>>,
}

fn deck_blocks_glyph(anchor: Vec3, eye: &GlobalTransform, ray: Ray3d, hit: DeckHit) -> bool {
    // The cursor hits the camera-facing group where the ray crosses its plane.
    (ray.get_point(hit.distance) - anchor).dot(*eye.forward()) < 0.0
}

impl SquadPicker<'_, '_> {
    fn squad_at(
        &self,
        pointer: &Pointer,
        game: &Match,
        eligible: impl Fn(&Squad, Visibility) -> Option<(IslandId, Pos2)>,
    ) -> Option<SquadId> {
        let projection = pointer.screen.zip(self.cameras.single().ok());
        // A three-metre ground allowance spans hundreds of pixels at eye level.
        // Use one ranking for the entire click, including when a distant deck
        // lies behind the near squad.
        let close = projection
            .is_some_and(|(_, (_, _, orbit))| orbit.0.distance <= crate::camera::CLOSE_VIEW_M);
        let deck = projection.and_then(|(cursor, (camera, eye, _))| {
            let hit = pointer.deck?;
            let ray = camera.viewport_to_world(eye, cursor).ok()?;
            Some((ray, hit))
        });
        let occlusion = deck.map(|(ray, hit)| (ray.get_point(hit.distance), ray.direction));
        let squads = self
            .views
            .iter()
            .filter_map(|(view, mesh, transform, visibility, proxy)| {
                let squad = game.sim.squad(view.0)?;
                let (island, pos) = eligible(squad, *visibility)?;
                let ground = pointer.deck.filter(|hit| hit.island == island && !close);
                if pointer.deck.is_some_and(|hit| hit.island != island) {
                    if let Some(group) = proxy.filter(|p| p.glyph.is_some()) {
                        let (_, (_, eye, _)) = projection?;
                        let (ray, hit) = deck?;
                        if deck_blocks_glyph(group.anchor, eye, ray, hit) {
                            return None;
                        }
                    } else if !close {
                        return None;
                    }
                }
                let ground_squared = ground.map(|hit| {
                    Vec2::from_array(hit.local)
                        .distance_squared(Vec2::new(metres(pos.x), metres(pos.y)))
                });
                if let Some(proxy) = proxy {
                    if proxy.id != squad.id || *visibility == Visibility::Hidden {
                        return None;
                    }
                    let (cursor, (camera, eye, _)) = projection?;
                    let candidate = proxy.candidate(camera, eye, cursor, deck, ground_squared)?;
                    // Ground reach only applies when the proxy has a projected outline.
                    candidate.screen?;
                    return Some(candidate);
                }
                let mesh = mesh?;
                let screen = projection.and_then(|(cursor, (camera, eye, _))| {
                    let vertices = projected_vertices(
                        camera,
                        eye,
                        self.meshes.get(&mesh.0)?,
                        transform,
                        occlusion,
                    )?;
                    Some((
                        outline(cursor, &vertices),
                        eye.translation().distance_squared(transform.translation()),
                    ))
                });
                Some(Candidate {
                    id: squad.id,
                    screen,
                    ground_squared,
                })
            });
        pick(squads)
    }

    fn clicked_at(&self, pointer: &Pointer, game: &Match) -> Option<Clicked> {
        if let Some(enemy) = self.squad_at(pointer, game, |squad, visibility| {
            if squad.seat == game.human
                || visibility == Visibility::Hidden
                || !game.sim.sees(game.human, squad.id)
                || !has_living_soldier(game, squad)
            {
                return None;
            }
            deck_position(squad)
        }) {
            return Some(Clicked::EnemySquad(enemy));
        }
        let DeckHit { island, local, .. } = pointer.deck?;
        let sim = &game.sim;
        sim.islands().get(usize::from(island.0))?;
        let layer = Layer::Deck;
        let at = Dest {
            island,
            layer,
            cell: sim.grid(island, layer).cell_at(to_pos2(local))?,
        };
        let anchors = sim.anchors();
        Some(match pylon_on(anchors, at) {
            Some(anchor) => Clicked::Pylon {
                anchor,
                at,
                holder: anchors[usize::from(anchor.0)].holder,
            },
            None => Clicked::Ground(at),
        })
    }
}

fn select_on_click(
    mut gesture: ResMut<LeftGesture>,
    (pointer, time): (Res<Pointer>, Res<Time<Real>>),
    game: Res<Match>,
    picker: SquadPicker,
    mut selection: ResMut<Selection>,
) {
    let Some(start) = pointer.screen else {
        return;
    };
    let picked = picker.squad_at(&pointer, &game, |squad, _| {
        selectable_deck_position(&game, squad)
    });
    gesture.press = Some(LeftPress {
        start,
        last: start,
        picked,
        at: time.elapsed(),
        before_click: Some(std::mem::take(&mut selection.0)),
    });
    selection.0.extend(picked);
    selection.log_count();
}

fn projected_vertices(
    camera: &Camera,
    eye: &GlobalTransform,
    mesh: &Mesh,
    transform: &GlobalTransform,
    occlusion: Option<(Vec3, Dir3)>,
) -> Option<Vec<[f32; 2]>> {
    // Use the rendered capsule, including the radius and perspective at each cap.
    let positions = mesh.attribute(Mesh::ATTRIBUTE_POSITION)?.as_float3()?;
    Some(
        positions
            .iter()
            .filter_map(|&vertex| {
                let point = transform.transform_point(Vec3::from_array(vertex));
                if occlusion.is_some_and(|(hit, direction)| (point - hit).dot(*direction) > 0.0) {
                    return None;
                }
                camera
                    .world_to_viewport(eye, point)
                    .ok()
                    .map(|p| p.to_array())
            })
            .collect(),
    )
}

fn arm_attack_move(
    actions: Res<Actions<Action>>,
    mouse: Res<MouseGestures>,
    game: Res<Match>,
    selection: Res<Selection>,
    mut mode: ResMut<OrderMode>,
    mut gesture: ResMut<LeftGesture>,
) {
    if mouse.focus_lost {
        mode.set_if_neq(OrderMode::Normal);
    }
    if actions.just_pressed(Action::AttackMove)
        && selection.0.iter().any(|&id| can_command(&game, id))
    {
        mode.set_if_neq(OrderMode::AttackMove);
        *gesture = LeftGesture::default();
        debug!("Attack move armed for {} squads", selection.0.len());
    }
}

fn order_on_click(
    (mouse, buttons): (Res<MouseGestures>, Res<ButtonInput<MouseButton>>),
    pointer: Res<Pointer>,
    selection: Res<Selection>,
    mut mode: ResMut<OrderMode>,
    picker: SquadPicker,
    (mut game, mut notice): (ResMut<Match>, ResMut<UnreachableNotice>),
    (hover, nodes): (Option<Res<HoverMap>>, SceneCovers),
) {
    if selection.0.is_empty() || (mouse.right_order && *mode == OrderMode::AttackMove) {
        mode.set_if_neq(OrderMode::Normal);
        return;
    }
    let button = if mouse.right_order {
        Button::Right
    } else if *mode == OrderMode::AttackMove
        && buttons.just_pressed(MouseButton::Left)
        && pointer.screen.is_some()
    {
        Button::Left
    } else {
        return;
    };
    if !pointer_reaches_scene(hover, nodes) {
        return;
    }
    let order_mode = *mode;
    mode.set_if_neq(OrderMode::Normal);
    let Some(clicked) = picker.clicked_at(&pointer, &game) else {
        return;
    };
    if let Some(action) = order_for(&selection.0, clicked, order_mode, button, game.human) {
        if let SimAction::Move { to, .. } = &action {
            let deck = &game.sim.islands()[usize::from(to.island.0)];
            info!(
                "Ordered {} squads to {} {},{}",
                selection.0.len(),
                deck.name,
                to.cell.col,
                to.cell.row
            );
        }
        give_order(&mut game, &mut notice, action);
    }
}

fn orders_on_key(
    actions: Res<Actions<Action>>,
    selection: Res<Selection>,
    mut game: ResMut<Match>,
    mut notice: ResMut<UnreachableNotice>,
) {
    if selection.0.is_empty() {
        return;
    }
    if actions.just_pressed(Action::Hold) {
        let squads = selection.0.clone();
        give_order(&mut game, &mut notice, SimAction::Hold { squads });
    }
    if actions.just_pressed(Action::Stop) {
        let squads = selection.0.clone();
        give_order(&mut game, &mut notice, SimAction::Stop { squads });
        info!("Stopped {} squads", selection.0.len());
    }
}

/// Puts the player's order in the outbox and tells them what the battle's rule says about it at
/// once. A refused order goes in too: the step drops it and the log keeps it.
fn give_order(game: &mut Match, notice: &mut UnreachableNotice, order: SimAction) {
    match game.sim.check(game.human, &order) {
        Ok(()) => notice.dismiss(),
        Err(Refusal::Unreachable) => notice.show(),
        // The line's words are true of no other refusal.
        Err(_) => {}
    }
    game.outbox.push(order);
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
    use std::{fs, path::PathBuf};

    use af_sim::{
        BridgeId, Cell, Command, LipId, Order, Seat, Sim, Target, Tick,
        data::GameData,
        trace::{Scenario, SquadSpawn},
    };
    use bevy::{
        camera::{CameraProjection, RenderTargetInfo},
        input::{ButtonState, mouse::MouseButtonInput},
        math::DVec2,
        time::TimeUpdateStrategy,
        window::{CursorGrabMode, CursorOptions, WindowFocused, WindowResolution},
    };
    use gt_settings::{Binding, OpenSettings, Rebind, SettingsOpen};

    use super::*;
    use crate::{
        GameFlags,
        camera::{DeckRects, MAX_ZOOM_M, MIN_ZOOM_M},
        driver::{LookAt, build_match},
        pause::MatchPhase,
        soldier_proxy::SlotEnvelope,
        tests::{
            FRAME, SKELETON_SCENARIO, Scratch, app, game_app, key, mouse, shift_right_drag, tap,
        },
    };

    const STILLHOLD: IslandId = IslandId(0);
    const FIRST: SquadId = SquadId(1);
    const SECOND: SquadId = SquadId(2);

    fn skeleton(scratch: &Scratch) -> App {
        app(scratch, &["--scenario", SKELETON_SCENARIO])
    }

    fn two_bulwarks() -> Scenario {
        let mut scenario: Scenario =
            ron::from_str(&fs::read_to_string(SKELETON_SCENARIO).unwrap()).unwrap();
        let mut second = scenario.squads[0].clone();
        second.at.cell.col = 74;
        scenario.squads.push(second);
        scenario
    }

    fn enemy_visibility_scenario() -> Scenario {
        let mut scenario = two_bulwarks();
        for col in [80, 104] {
            scenario.squads.push(SquadSpawn {
                seat: Seat::East,
                unit: "Tideline Skirmishers".to_owned(),
                at: Dest {
                    island: STILLHOLD,
                    layer: Layer::Deck,
                    cell: Cell { col, row: 64 },
                },
            });
        }
        scenario
    }

    fn write_scenario(scratch: &Scratch, scenario: &Scenario) -> PathBuf {
        let path = scratch.0.join("selection.ron");
        fs::write(&path, ron::to_string(scenario).unwrap()).unwrap();
        path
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

    fn assert_order_logged(
        app: &mut App,
        seat: Seat,
        action: SimAction,
        issue: impl FnOnce(&mut App),
    ) {
        let current = tick(app);
        let mut commands = game(app).log.commands.clone();
        issue(app);
        assert_eq!(tick(app), current);
        assert_eq!(game(app).log.commands, commands);
        assert_eq!(game(app).outbox.as_slice(), std::slice::from_ref(&action));

        app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
        app.update();
        freeze_clock(app);
        assert_eq!(tick(app), current + 1);
        assert!(game(app).outbox.is_empty());

        // The only new entry belongs to the next tick, even if the current tick has orders.
        commands.push(Command {
            tick: current + 1,
            seat,
            action,
        });
        assert_eq!(game(app).log.commands, commands);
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
        projected_match(
            scratch,
            SKELETON_SCENARIO,
            UVec2::new(1_280, 720),
            scale,
            agent_playtest,
        )
    }

    fn projected_match(
        scratch: &Scratch,
        scenario: &str,
        size: UVec2,
        scale: f32,
        agent_playtest: bool,
    ) -> (App, Entity) {
        let mut flags = vec!["--scenario", scenario];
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
                    resolution: WindowResolution::new(size.x, size.y)
                        .with_scale_factor_override(scale),
                    ..default()
                },
                PrimaryWindow,
            ))
            .id();
        frames(&mut app, 2);

        let world = app.world_mut();
        // Startup display settings can resize the window. Match the seeded camera
        // target so Bevy accepts physical cursor positions across the whole viewport.
        world.get_mut::<Window>(window).unwrap().resolution =
            WindowResolution::new(size.x, size.y).with_scale_factor_override(scale);
        let (mut camera, projection) = world
            .query_filtered::<(&mut Camera, &Projection), With<OrbitCamera>>()
            .single_mut(world)
            .unwrap();
        let Projection::Perspective(projection) = projection else {
            panic!("expected a perspective orbit camera");
        };
        let mut projection = projection.clone();
        projection.update(size.x as f32, size.y as f32);
        camera.computed.clip_from_view = projection.get_clip_from_view();
        camera.computed.target_info = Some(RenderTargetInfo {
            physical_size: size,
            scale_factor: scale,
        });
        (app, window)
    }

    fn zoom_out(app: &mut App) {
        look_at(app, -600.0, MAX_ZOOM_M);
    }

    fn look_at(app: &mut App, x_m: f32, distance_m: f32) {
        app.world_mut().write_message(LookAt {
            x_m,
            y_m: 0.0,
            distance_m,
        });
        app.update();
    }

    fn look_at_skeleton_squad(app: &mut App, distance_m: f32) {
        let world = app.world_mut();
        let mut squads = world.query_filtered::<&Transform, With<SquadView>>();
        let centre = squads.single(world).unwrap().translation;
        world.write_message(LookAt {
            x_m: centre.x,
            y_m: centre.z,
            distance_m,
        });
        app.update();
    }

    fn click_pixel(app: &mut App, window: Entity, pixel: DVec2) {
        let world = app.world_mut();
        world
            .get_mut::<Window>(window)
            .unwrap()
            .set_physical_cursor_position(Some(pixel));
        assert!(
            world
                .get::<Window>(window)
                .unwrap()
                .cursor_position()
                .is_some()
        );
        for state in [ButtonState::Pressed, ButtonState::Released] {
            world.write_message(MouseButtonInput {
                button: MouseButton::Left,
                state,
                window,
            });
        }
        app.update();
    }

    fn cursor(app: &mut App, window: Entity, position: Option<Vec2>) {
        app.world_mut()
            .get_mut::<Window>(window)
            .unwrap()
            .set_cursor_position(position);
    }

    // These picker fixtures supply their own slots, glyphs or bare capsules.
    fn manual_pick_view(app: &mut App, id: SquadId) -> Entity {
        let world = app.world_mut();
        let hand = world
            .query::<(Entity, &SquadView)>()
            .iter(world)
            .find_map(|(entity, view)| (view.0 == id).then_some(entity))
            .unwrap();
        let child = world
            .query_filtered::<(Entity, &ChildOf), With<crate::soldier_figures::Figures>>()
            .iter(world)
            .find_map(|(entity, parent)| (parent.parent() == hand).then_some(entity))
            .unwrap();
        world.entity_mut(child).despawn();
        world.entity_mut(hand).remove::<SquadPick>();
        hand
    }

    fn squad_pixel(app: &mut App, id: SquadId) -> Vec2 {
        let world = app.world_mut();
        let mut views = world.query::<(&SquadView, &GlobalTransform)>();
        let mut cameras = world.query_filtered::<(&Camera, &GlobalTransform), With<OrbitCamera>>();
        let (_, pose) = views.iter(world).find(|(view, _)| view.0 == id).unwrap();
        let (camera, eye) = cameras.single(world).unwrap();
        camera.world_to_viewport(eye, pose.translation()).unwrap()
    }

    fn glyph_proxy(id: SquadId, anchor: Vec3, centre: Vec2) -> SquadPick {
        let half = Vec2::splat(8.0);
        SquadPick {
            id,
            anchor,
            slots: [None; 5],
            glyph: Some(Rect::from_center_half_size(centre, half)),
        }
    }

    fn start_drag(app: &mut App, window: Entity, from: Vec2, to: Vec2) {
        cursor(app, window, Some(from));
        mouse(app, MouseButton::Left, ButtonState::Pressed);
        app.update();
        cursor(app, window, Some(to));
        app.update();
    }

    fn release_left(app: &mut App) {
        mouse(app, MouseButton::Left, ButtonState::Released);
        app.update();
    }

    fn flooding_bulwark(scratch: &Scratch, human: Seat) -> (App, Entity) {
        let mut scenario = two_bulwarks();
        scenario.start_tick = 3351;
        scenario.squads[1].at = Dest {
            island: IslandId(6),
            layer: Layer::Deck,
            cell: Cell { col: 5, row: 12 },
        };
        if human == Seat::East {
            // A flood-immune observer keeps the Bulwark in sight as it dies.
            scenario.squads[0] = SquadSpawn {
                seat: human,
                unit: "Tideline Skirmishers".to_owned(),
                at: Dest {
                    cell: Cell { col: 17, row: 12 },
                    ..scenario.squads[1].at
                },
            };
        }
        let path = write_scenario(scratch, &scenario);
        let (mut app, window) = projected_match(
            scratch,
            path.to_str().unwrap(),
            UVec2::new(1280, 720),
            1.0,
            true,
        );
        {
            let mut game = app.world_mut().resource_mut::<Match>();
            let mut data = GameData::builtin();
            data.balance.tide.flood_hp_per_s = 2800; // One Bulwark soldier per tick.
            data.balance.vision.every_ticks = 1;
            game.human = human;
            game.sim = Sim::new(data, &game.log.setup).unwrap();
        }
        look_at(&mut app, -300.0, MAX_ZOOM_M);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
        frames(&mut app, 3);
        (app, window)
    }

    fn assert_survivors(app: &App, expected: u8) {
        let sim = &game(app).sim;
        let squad = sim.squad(SECOND).unwrap();
        assert_eq!(squad.living(sim.data().unit(squad.unit)), expected);
    }

    #[test]
    fn clicks_on_the_previous_outline_cannot_select_a_squad_on_its_last_death_tick() {
        let scratch = Scratch::new("input-last-death-click");
        for double_click in [false, true] {
            let (mut app, window) = flooding_bulwark(&scratch, Seat::West);
            let second = squad_pixel(&mut app, SECOND).as_dvec2();
            if double_click {
                click_pixel(&mut app, window, second);
                assert_eq!(selection(&app), &[SECOND]);
            } else {
                app.update();
            }
            assert_survivors(&app, 1);

            // The fixed step kills the last soldier before input sees the old outline.
            click_pixel(&mut app, window, second);
            assert_survivors(&app, 0);
            assert!(selection(&app).is_empty());
        }
    }

    #[test]
    fn orders_target_the_ground_on_the_last_enemy_death_tick() {
        let scratch = Scratch::new("input-last-enemy");
        for (button, attack) in [(MouseButton::Right, false), (MouseButton::Left, true)] {
            for living in [1, 0] {
                let (mut app, window) = flooding_bulwark(&scratch, Seat::East);
                if living == 0 {
                    app.update();
                }
                assert_survivors(&app, living + 1);
                freeze_clock(&mut app);
                app.world_mut().resource_mut::<Selection>().0 = vec![FIRST];
                if attack {
                    arm_selected_attack_move(&mut app);
                }
                let pixel = squad_pixel(&mut app, SECOND);
                cursor(&mut app, window, Some(pixel));
                // Input sees the previous outline after the fixed step takes one soldier.
                app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
                mouse(&mut app, button, ButtonState::Pressed);
                app.update();

                assert_survivors(&app, living);
                let game = game(&app);
                assert!(game.sim.sees(game.human, SECOND));
                let squads = vec![FIRST];
                let expected = if living == 0 {
                    let hit = app.world().resource::<Pointer>().deck.unwrap();
                    assert_eq!(hit.island, IslandId(6));
                    let grid = game.sim.grid(hit.island, Layer::Deck);
                    SimAction::Move {
                        squads,
                        to: Dest {
                            island: hit.island,
                            layer: Layer::Deck,
                            cell: grid.cell_at(to_pos2(hit.local)).unwrap(),
                        },
                        attack,
                    }
                } else {
                    SimAction::Attack {
                        squads,
                        target: Target::Squad(SECOND),
                    }
                };
                assert_eq!(game.outbox, [expected]);
                assert_eq!(*app.world().resource::<OrderMode>(), OrderMode::Normal);
            }
        }
    }

    #[test]
    fn selection_box_double_click_and_recall_keep_only_surviving_squads() {
        let scratch = Scratch::new("input-last-survivor");
        let (mut app, window) = flooding_bulwark(&scratch, Seat::West);
        app.world_mut().resource_mut::<Selection>().0 = vec![FIRST, SECOND];
        app.world_mut().resource_mut::<ControlGroups>().0[0] = vec![FIRST, SECOND];

        for (living, expected) in [(1, &[FIRST, SECOND][..]), (0, &[FIRST][..])] {
            app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
            app.update();
            assert_survivors(&app, living);
            assert_eq!(selection(&app), expected);
            freeze_clock(&mut app);

            app.world_mut().resource_mut::<Selection>().0.clear();
            tap(&mut app, KeyCode::Digit1);
            assert_eq!(selection(&app), expected);
            assert_eq!(app.world().resource::<ControlGroups>().0[0], expected);

            let first = squad_pixel(&mut app, FIRST);
            let second = squad_pixel(&mut app, SECOND);
            let pad = Vec2::splat(8.0);
            start_drag(
                &mut app,
                window,
                first.min(second) - pad,
                first.max(second) + pad,
            );
            release_left(&mut app);
            assert_eq!(selection(&app), expected);

            // A Shift-box containing only an empty squad must act like an empty box.
            key(&mut app, KeyCode::ShiftLeft, ButtonState::Pressed);
            start_drag(&mut app, window, second - pad, second + pad);
            release_left(&mut app);
            assert_eq!(
                selection(&app),
                if living == 0 { &[][..] } else { expected }
            );
            key(&mut app, KeyCode::ShiftLeft, ButtonState::Released);

            click_pixel(&mut app, window, first.as_dvec2());
            assert_eq!(selection(&app), &[FIRST]);
            click_pixel(&mut app, window, first.as_dvec2());
            assert_eq!(selection(&app), expected);
        }
    }

    #[test]
    fn a_double_click_on_a_bulwark_selects_only_the_friendly_bulwarks_on_screen() {
        let scratch = Scratch::new("input-double-click");
        let mut scenario = two_bulwarks();
        for (col, seat, unit) in [
            (68, Seat::West, "Breacher Squad"),
            (82, Seat::East, "Bulwark Squad"),
            (110, Seat::West, "Bulwark Squad"),
        ] {
            let mut squad = scenario.squads[0].clone();
            squad.at.cell.col = col;
            squad.seat = seat;
            squad.unit = unit.to_owned();
            scenario.squads.push(squad);
        }
        let path = write_scenario(&scratch, &scenario);
        let (mut app, window) = projected_match(
            &scratch,
            path.to_str().unwrap(),
            UVec2::new(1280, 720),
            1.0,
            true,
        );
        look_at(&mut app, -600.0, 60.0);
        app.world_mut().resource_mut::<Time<Virtual>>().pause();
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            50,
        )));
        app.update();
        let projected = &app.world().resource::<OnScreenSquads>().0;
        assert_eq!(
            projected
                .iter()
                .map(|squad| squad.squad)
                .collect::<Vec<_>>(),
            [FIRST, SECOND, SquadId(3)]
        );
        let first = projected[0].at;
        click_pixel(&mut app, window, first.as_dvec2());
        assert_eq!(selection(&app), &[FIRST]);
        click_pixel(&mut app, window, first.as_dvec2());
        assert_eq!(selection(&app), &[FIRST, SECOND]);
        click_pixel(&mut app, window, first.as_dvec2());
        assert_eq!(selection(&app), &[FIRST]);

        start_drag(&mut app, window, first, first - Vec2::splat(20.0));
        release_left(&mut app);
        click_pixel(&mut app, window, first.as_dvec2());
        assert_eq!(selection(&app), &[FIRST]);

        click_pixel(&mut app, window, DVec2::new(40.0, 40.0));
        assert!(selection(&app).is_empty());
        click_pixel(&mut app, window, first.as_dvec2());
        assert_eq!(selection(&app), &[FIRST]);
    }

    #[test]
    fn box_select_replaces_adds_and_excludes_enemies_and_outside_squads() {
        let scratch = Scratch::new("input-box");
        let mut scenario: Scenario =
            ron::from_str(&fs::read_to_string(SKELETON_SCENARIO).unwrap()).unwrap();
        for col in [74, 104] {
            let mut squad = scenario.squads[0].clone();
            squad.at.cell.col = col;
            scenario.squads.push(squad);
        }
        let mut enemy = scenario.squads[0].clone();
        enemy.at.cell.col = 69;
        enemy.seat = Seat::East;
        enemy.unit = "Tideline Skirmishers".to_owned();
        scenario.squads.push(enemy);
        let path = scratch.0.join("box.ron");
        fs::write(&path, ron::to_string(&scenario).unwrap()).unwrap();
        let (mut app, window) = projected_match(
            &scratch,
            path.to_str().unwrap(),
            UVec2::new(1280, 720),
            2.0,
            false,
        );
        app.update();
        let centres = &app.world().resource::<OnScreenSquads>().0;
        assert_eq!(centres.len(), 3);
        let [first, second, third] = [0, 1, 2].map(|i| centres[i].at);
        let pad = Vec2::splat(8.0);
        start_drag(&mut app, window, second + pad, first - pad);
        assert!(selection(&app).is_empty());
        cursor(&mut app, window, None);
        release_left(&mut app);
        assert_eq!(selection(&app), &[FIRST, SquadId(2)]);

        key(&mut app, KeyCode::ShiftRight, ButtonState::Pressed);
        start_drag(&mut app, window, second - pad, third + pad);
        mouse(&mut app, MouseButton::Left, ButtonState::Released);
        key(&mut app, KeyCode::ShiftRight, ButtonState::Released);
        app.update();
        assert_eq!(selection(&app), &[FIRST, SquadId(2), SquadId(3)]);

        start_drag(&mut app, window, second - pad, third + pad);
        mouse(&mut app, MouseButton::Left, ButtonState::Released);
        key(&mut app, KeyCode::ShiftLeft, ButtonState::Pressed);
        app.update();
        assert_eq!(selection(&app), &[SquadId(2), SquadId(3)]);

        start_drag(&mut app, window, Vec2::splat(30.0), Vec2::splat(60.0));
        release_left(&mut app);
        assert!(selection(&app).is_empty());
        key(&mut app, KeyCode::ShiftLeft, ButtonState::Released);
        start_drag(&mut app, window, second - pad, third + pad);
        release_left(&mut app);
        assert_eq!(selection(&app), &[SquadId(2), SquadId(3)]);
        start_drag(&mut app, window, third - pad, third + pad);
        release_left(&mut app);
        assert_eq!(selection(&app), &[SquadId(3)]);
        start_drag(&mut app, window, Vec2::splat(30.0), Vec2::splat(60.0));
        release_left(&mut app);
        assert!(selection(&app).is_empty());
    }

    #[test]
    fn click_and_box_eligibility_requires_a_friendly_ground_squad_on_the_deck() {
        let scratch = Scratch::new("input-eligible");
        let app = skeleton(&scratch);
        let game = game(&app);
        let mut squad = game.sim.squad(FIRST).unwrap().clone();
        let (island, pos) = selectable_deck_position(game, &squad).unwrap();
        assert_eq!(island, STILLHOLD);
        squad.seat = Seat::East;
        assert_eq!(selectable_deck_position(game, &squad), None);
        squad.seat = game.human;

        for place in [
            Place::Ground {
                island,
                layer: Layer::Underside,
                pos,
            },
            Place::Span {
                bridge: BridgeId(0),
                along: 0,
            },
            Place::Transfer {
                island,
                lip: LipId(0),
                to: Layer::Underside,
                ticks_left: 1,
            },
        ] {
            squad.place = place;
            assert_eq!(selectable_deck_position(game, &squad), None, "{place:?}");
        }
    }

    #[test]
    fn box_select_only_includes_centres_in_front_of_the_first_deck() {
        let scratch = Scratch::new("input-box-depth");
        let (mut app, window) = projected_skeleton(&scratch, 1.0, true);
        look_at(&mut app, -600.0, MIN_ZOOM_M);
        let centre = Vec2::new(640.0, 360.0);
        let pad = Vec2::splat(20.0);
        for hidden in [false, true] {
            start_drag(&mut app, window, centre - pad, centre + pad);
            let world = app.world_mut();
            let (camera, eye) = world
                .query_filtered::<(&Camera, &GlobalTransform), With<OrbitCamera>>()
                .single(world)
                .unwrap();
            let ray = camera.viewport_to_world(eye, centre).unwrap();
            let hit =
                ray_to_deck(ray, world.query::<(&DeckSurface, &Transform)>().iter(world)).unwrap();
            let depth = hit.distance + if hidden { 1.0 } else { -1.0 };
            *world
                .query_filtered::<&mut GlobalTransform, With<SquadView>>()
                .single_mut(world)
                .unwrap() = GlobalTransform::from_translation(ray.get_point(depth));

            release_left(&mut app);
            let expected: &[SquadId] = if hidden { &[] } else { &[FIRST] };
            assert_eq!(selection(&app), expected);
        }
    }

    #[test]
    fn box_projection_clears_when_the_viewport_or_camera_is_lost() {
        let scratch = Scratch::new("input-box-stale");
        let (mut app, _) = projected_skeleton(&scratch, 1.0, true);
        app.update();
        assert_eq!(app.world().resource::<OnScreenSquads>().0.len(), 1);

        let world = app.world_mut();
        let camera = world
            .query_filtered::<Entity, With<OrbitCamera>>()
            .single(world)
            .unwrap();
        let target = world
            .get_mut::<Camera>(camera)
            .unwrap()
            .computed
            .target_info
            .take();
        app.update();
        assert!(app.world().resource::<OnScreenSquads>().0.is_empty());

        app.world_mut()
            .get_mut::<Camera>(camera)
            .unwrap()
            .computed
            .target_info = target;
        app.update();
        assert_eq!(app.world().resource::<OnScreenSquads>().0.len(), 1);
        app.world_mut().despawn(camera);
        app.update();
        assert!(app.world().resource::<OnScreenSquads>().0.is_empty());
    }

    #[test]
    fn losing_window_focus_cancels_the_box_and_releases_edge_pan() {
        let scratch = Scratch::new("input-box-focus");
        let (mut app, window) = projected_skeleton(&scratch, 1.0, false);
        let mut boxes = app
            .world_mut()
            .query_filtered::<&Node, With<SelectionBox>>();
        start_drag(
            &mut app,
            window,
            Vec2::new(580.0, 310.0),
            Vec2::new(700.0, 410.0),
        );
        assert_eq!(boxes.single(app.world()).unwrap().display, Display::Flex);

        let world = app.world_mut();
        world.get_mut::<Window>(window).unwrap().focused = false;
        world.write_message(WindowEvent::WindowFocused(WindowFocused {
            window,
            focused: false,
        }));
        app.update();
        assert_eq!(boxes.single(app.world()).unwrap().display, Display::None);
        assert!(
            !app.world()
                .resource::<ButtonInput<MouseButton>>()
                .pressed(MouseButton::Left)
        );
        let world = app.world_mut();
        let mut controls = world.query_filtered::<&gt_camera::OrbitControls, With<OrbitCamera>>();
        assert!(controls.single(world).unwrap().edge_pan.is_some());

        app.world_mut().get_mut::<Window>(window).unwrap().focused = true;
        release_left(&mut app);
        assert!(selection(&app).is_empty());
    }

    #[test]
    fn box_select_draws_in_logical_pixels_at_both_zoom_limits() {
        let scratch = Scratch::new("input-box-zoom");
        let (mut app, window) = projected_skeleton(&scratch, 2.0, false);
        let mut boxes = app
            .world_mut()
            .query_filtered::<&Node, With<SelectionBox>>();
        for distance in [MIN_ZOOM_M, MAX_ZOOM_M] {
            look_at(&mut app, -600.0, distance);
            start_drag(
                &mut app,
                window,
                Vec2::new(600.0, 340.0),
                Vec2::new(40.0, 20.0),
            );
            let node = boxes.single(app.world()).unwrap();
            assert_eq!(node.display, Display::Flex);
            assert_eq!(node.left, Val::Px(40.0));
            assert_eq!(node.top, Val::Px(20.0));
            assert_eq!(node.width, Val::Px(560.0));
            assert_eq!(node.height, Val::Px(320.0));
            release_left(&mut app);
            assert_eq!(boxes.single(app.world()).unwrap().display, Display::None);
            assert_eq!(selection(&app), &[FIRST]);
        }
    }

    #[test]
    fn box_select_ignores_a_press_on_a_hud_widget() {
        use bevy::picking::backend::HitData;

        let scratch = Scratch::new("input-box-hud");
        let mut app = skeleton(&scratch);
        select_first(&mut app);
        let widget = app.world_mut().spawn(Node::default()).id();
        app.world_mut()
            .resource_mut::<HoverMap>()
            .entry(PointerId::Mouse)
            .or_default()
            .insert(widget, HitData::new(Entity::PLACEHOLDER, 0.0, None, None));
        point(&mut app, STILLHOLD, [50.0, 50.0]);
        mouse(&mut app, MouseButton::Left, ButtonState::Pressed);
        app.update();
        assert_eq!(selection(&app), &[FIRST]);
        assert!(app.world().resource::<LeftGesture>().press.is_none());

        app.world_mut()
            .resource_mut::<HoverMap>()
            .remove(&PointerId::Mouse);
        app.world_mut().resource_mut::<Pointer>().screen = Some(Vec2::splat(200.0));
        app.update();
        assert!(app.world().resource::<LeftGesture>().press.is_none());
        release_left(&mut app);
        assert_eq!(selection(&app), &[FIRST]);
    }

    #[test]
    fn box_select_small_motion_keeps_the_press_pick() {
        let scratch = Scratch::new("input-box-click");
        let mut app = skeleton(&scratch);
        point(&mut app, STILLHOLD, [0.0, 0.0]);
        mouse(&mut app, MouseButton::Left, ButtonState::Pressed);
        app.update();
        point(&mut app, STILLHOLD, [50.0, 50.0]);
        app.world_mut().resource_mut::<Pointer>().screen = Some(Vec2::new(103.0, 100.0));
        release_left(&mut app);
        assert_eq!(selection(&app), &[FIRST]);
    }

    #[test]
    fn box_select_starts_only_beyond_four_pixels_on_either_axis() {
        let scratch = Scratch::new("input-box-threshold");
        let mut app = skeleton(&scratch);
        let limit = gt_select::DRAG_PIXELS;
        for (delta, drag) in [
            (Vec2::splat(limit), false),
            (Vec2::X * (limit + 0.01), true),
            (-Vec2::Y * (limit + 0.01), true),
        ] {
            point(&mut app, STILLHOLD, [0.0, 0.0]);
            mouse(&mut app, MouseButton::Left, ButtonState::Pressed);
            app.update();
            app.world_mut().resource_mut::<Pointer>().screen = Some(Vec2::splat(100.0) + delta);
            app.update();
            let gesture = app.world().resource::<LeftGesture>();
            assert_eq!(gesture.press.as_ref().unwrap().bounds().is_some(), drag);
            release_left(&mut app);
        }
    }

    #[test]
    fn box_select_cannot_start_in_pause_and_finish_after_resume() {
        let scratch = Scratch::new("input-box-pause");
        let mut app = skeleton(&scratch);
        select_first(&mut app);
        tap(&mut app, KeyCode::Escape);
        mouse(&mut app, MouseButton::Left, ButtonState::Pressed);
        app.update();
        tap(&mut app, KeyCode::Escape);
        app.world_mut().resource_mut::<Pointer>().screen = Some(Vec2::splat(200.0));
        release_left(&mut app);
        assert_eq!(selection(&app), &[FIRST]);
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

                    click_pixel(&mut app, window, DVec2::new(695.0, 380.0));
                    let deck = app.world().resource::<Pointer>().deck.unwrap();
                    assert_eq!(deck.island, STILLHOLD);
                    assert!(selection(&app).is_empty());
                    assert_eq!(*rings.single(app.world()).unwrap(), Visibility::Hidden);
                }
            }
        }
    }

    #[test]
    fn after_turning_a_click_on_the_drawn_squad_selects_and_bare_deck_clears() {
        let scratch = Scratch::new("input-turned");
        let (mut app, window) = projected_skeleton(&scratch, 1.0, true);
        look_at(&mut app, -560.0, 300.0);
        shift_right_drag(&mut app, Vec2::new(390.0, -90.0));

        let world = app.world_mut();
        let mut cameras = world.query::<(&Camera, &GlobalTransform, &OrbitCamera)>();
        let mut squads = world.query_filtered::<&GlobalTransform, With<SquadView>>();
        let (camera, eye, orbit) = cameras.single(world).unwrap();
        assert_ne!(orbit.0.yaw, 0.0);
        let centre = squads.single(world).unwrap().translation();
        let pixel = camera.world_to_viewport(eye, centre).unwrap();
        click_pixel(&mut app, window, pixel.as_dvec2());
        assert_eq!(selection(&app), &[FIRST]);
        click_pixel(&mut app, window, DVec2::new(640.0, 360.0));
        assert_eq!(
            app.world().resource::<Pointer>().deck.unwrap().island,
            STILLHOLD
        );
        assert!(selection(&app).is_empty());
    }

    #[test]
    fn a_deck_click_picks_the_nearer_friendly_despite_a_silhouette_behind_it() {
        let scratch = Scratch::new("input-overlapping-decks");
        let mut scenario: Scenario =
            ron::from_str(&fs::read_to_string(SKELETON_SCENARIO).unwrap()).unwrap();
        scenario.squads[0].at.cell.col = 60; // Nine metres west.
        let mut second = scenario.squads[0].clone();
        second.at.cell.col = 67; // Five metres east.
        let mut behind = second.clone();
        behind.at.island = IslandId(1);
        behind.at.cell = Cell { col: 37, row: 37 };
        scenario.squads.extend([second, behind]);
        let path = scratch.0.join("overlap.ron");
        fs::write(&path, ron::to_string(&scenario).unwrap()).unwrap();
        let (mut app, window) = projected_match(
            &scratch,
            path.to_str().unwrap(),
            UVec2::new(1280, 720),
            2.0,
            false,
        );
        zoom_out(&mut app);

        // Stage Bellwether below Stillhold with its capsule centred on the ray.
        manual_pick_view(&mut app, SquadId(3));
        let world = app.world_mut();
        let (camera, eye) = world
            .query_filtered::<(&Camera, &GlobalTransform), With<OrbitCamera>>()
            .single(world)
            .unwrap();
        let ray = camera
            .viewport_to_world(eye, Vec2::new(320.0, 180.0))
            .unwrap();
        let deck = world.resource::<DeckRects>().all[1];
        let centre =
            ray.origin + *ray.direction * ((deck.alt + 3.0 - ray.origin.y) / ray.direction.y);

        let mut views = world.query::<(&SquadView, &mut GlobalTransform)>();
        let (_, mut transform) = views
            .iter_mut(world)
            .find(|(view, _)| view.0 == SquadId(3))
            .unwrap();
        *transform = GlobalTransform::from_translation(centre);

        click_pixel(&mut app, window, DVec2::new(640.0, 360.0));
        assert_eq!(
            app.world().resource::<Pointer>().deck.unwrap().island,
            STILLHOLD
        );
        assert_eq!(selection(&app), &[SquadId(2)]);
    }

    #[test]
    fn a_visible_cap_beats_a_neighbours_click_allowance() {
        let scratch = Scratch::new("input-direct-hit");
        let mut scenario: Scenario =
            ron::from_str(&fs::read_to_string(SKELETON_SCENARIO).unwrap()).unwrap();
        let mut neighbour = scenario.squads[0].clone();
        neighbour.at.cell.row -= 2;
        scenario.squads.push(neighbour);
        let path = scratch.0.join("neighbours.ron");
        fs::write(&path, ron::to_string(&scenario).unwrap()).unwrap();
        let (mut app, window) = projected_match(
            &scratch,
            path.to_str().unwrap(),
            UVec2::new(1280, 720),
            1.0,
            true,
        );

        // At 60 degrees this ray hits the deck almost three metres north of the feet.
        let world = app.world_mut();
        let (camera, eye) = world
            .query_filtered::<(&Camera, &GlobalTransform), With<OrbitCamera>>()
            .single(world)
            .unwrap();
        let cap = camera
            .world_to_viewport(eye, Vec3::new(-601.0, 465.0, -1.0))
            .unwrap();
        click_pixel(&mut app, window, cap.as_dvec2());
        assert_eq!(selection(&app), &[FIRST]);

        // At eye level the nearer capsule misses the ray by a few pixels.
        look_at(&mut app, -600.0, MIN_ZOOM_M);
        let world = app.world_mut();
        let (camera, eye) = world
            .query_filtered::<(&Camera, &GlobalTransform), With<OrbitCamera>>()
            .single(world)
            .unwrap();
        let centre = Vec2::new(640.0, 360.0);
        let ray = camera.viewport_to_world(eye, centre).unwrap();
        for (view, mut transform) in world
            .query::<(&SquadView, &mut GlobalTransform)>()
            .iter_mut(world)
        {
            let at = if view.0 == FIRST {
                ray.get_point(5.0) + Vec3::X * 1.53
            } else {
                ray.get_point(9.0)
            };
            *transform = GlobalTransform::from_translation(at);
        }
        click_pixel(&mut app, window, centre.as_dvec2());
        assert_eq!(selection(&app), &[SquadId(2)]);
        let world = app.world_mut();
        let mut rings = world.query_filtered::<(&ChildOf, &Visibility), With<SelectionRing>>();
        for (parent, visibility) in rings.iter(world) {
            let id = world.get::<SquadView>(parent.parent()).unwrap().0;
            assert_eq!(*visibility == Visibility::Inherited, id == SquadId(2));
        }
    }

    #[test]
    fn at_five_metres_the_first_deck_hides_only_capsules_behind_it() {
        let scratch = Scratch::new("input-close-depth");
        let (mut app, window) = projected_skeleton(&scratch, 1.0, true);
        look_at(&mut app, -600.0, MIN_ZOOM_M);
        let cursor = Vec2::new(640.0, 360.0);
        for (depth, expected) in [(5.0, &[FIRST][..]), (45.0, &[][..])] {
            let world = app.world_mut();
            let (camera, eye) = world
                .query_filtered::<(&Camera, &GlobalTransform), With<OrbitCamera>>()
                .single(world)
                .unwrap();
            let ray = camera.viewport_to_world(eye, cursor).unwrap();
            *world
                .query_filtered::<&mut GlobalTransform, With<SquadView>>()
                .single_mut(world)
                .unwrap() = GlobalTransform::from_translation(ray.get_point(depth));
            click_pixel(&mut app, window, cursor.as_dvec2());
            let hit = app.world().resource::<Pointer>().deck.unwrap();
            assert!((10.0..30.0).contains(&hit.distance));
            assert_eq!(selection(&app), expected);
        }
    }

    #[test]
    fn soldiers_camera_picker_selects_a_meshless_glyph_and_keeps_ground_reach() {
        let scratch = Scratch::new("input-soldier-glyph");
        let (mut app, window) = projected_skeleton(&scratch, 1.0, true);
        zoom_out(&mut app);
        let hand = manual_pick_view(&mut app, FIRST);
        let world = app.world_mut();
        let anchor = world.get::<GlobalTransform>(hand).unwrap().translation();
        let glyph = Vec2::new(680.0, 360.0);
        world
            .entity_mut(hand)
            .remove::<Mesh3d>()
            .insert(glyph_proxy(FIRST, anchor, glyph));

        click_pixel(&mut app, window, glyph.as_dvec2());
        assert_eq!(selection(&app), &[FIRST]);

        // The deck centre is within ground reach and well outside the glyph's slack.
        click_pixel(&mut app, window, DVec2::new(640.0, 360.0));
        assert_eq!(
            app.world().resource::<Pointer>().deck.unwrap().island,
            STILLHOLD
        );
        assert_eq!(selection(&app), &[FIRST]);

        *app.world_mut().get_mut::<Visibility>(hand).unwrap() = Visibility::Hidden;
        click_pixel(&mut app, window, glyph.as_dvec2());
        assert!(selection(&app).is_empty());
    }

    #[test]
    fn soldiers_camera_outer_boot_stops_selecting_the_hand_when_its_slot_disappears() {
        let scratch = Scratch::new("input-outer-boots");
        for scale in [1.0, 2.0] {
            let (mut app, window) = projected_skeleton(&scratch, scale, true);
            look_at(&mut app, -600.0, MIN_ZOOM_M);
            let hand = manual_pick_view(&mut app, FIRST);
            app.world_mut().entity_mut(hand).remove::<Mesh3d>();

            for turned in [false, true] {
                if turned {
                    shift_right_drag(&mut app, Vec2::new(393.0, 0.0));
                }
                let world = app.world_mut();
                let (camera_id, camera, eye, orbit) = world
                    .query::<(Entity, &Camera, &GlobalTransform, &OrbitCamera)>()
                    .single(world)
                    .unwrap();
                assert_eq!(orbit.0.distance, MIN_ZOOM_M);
                if turned {
                    assert!(orbit.0.yaw.cos().abs() < 0.01);
                }

                // At close zoom there is no ground allowance. Keep the soles well
                // apart even at 2x DPI and in front of the deck at either yaw.
                let size = camera.logical_viewport_size().unwrap();
                let slots = [0.25, 0.75].map(|x| {
                    let ray = camera
                        .viewport_to_world(eye, size * Vec2::new(x, 0.65))
                        .unwrap();
                    SlotEnvelope {
                        pose: Transform::from_translation(ray.get_point(6.0)),
                        min: Vec3::new(-0.25, 0.0, -0.25),
                        max: Vec3::new(0.25, 1.65, 0.25),
                    }
                });
                let [left, right] = slots.map(|slot| {
                    let boot = camera
                        .world_to_viewport(eye, slot.pose.translation)
                        .unwrap();
                    (boot * scale).as_dvec2()
                });
                let fixed_eye = *eye;
                let anchor = world.get::<GlobalTransform>(hand).unwrap().translation();
                world.entity_mut(hand).insert(SquadPick {
                    id: FIRST,
                    anchor,
                    slots: [Some(slots[0]), None, None, None, Some(slots[1])],
                    glyph: None,
                });

                let check_click = |app: &mut App, pixel: DVec2, expected: &[SquadId]| {
                    app.world_mut().resource_mut::<Selection>().0.clear();
                    click_pixel(app, window, pixel);
                    assert_eq!(
                        app.world().get::<GlobalTransform>(camera_id),
                        Some(&fixed_eye)
                    );
                    assert_eq!(
                        selection(app),
                        expected,
                        "{scale}x, turned={turned}, {pixel}"
                    );
                };
                check_click(&mut app, right, &[FIRST]);
                check_click(&mut app, left, &[FIRST]);
                app.world_mut().get_mut::<SquadPick>(hand).unwrap().slots[0] = None;
                check_click(&mut app, left, &[]);
                check_click(&mut app, right, &[FIRST]);
            }
        }
    }

    #[test]
    fn soldiers_camera_picker_selects_living_slots_in_front_of_the_deck() {
        let scratch = Scratch::new("input-soldier-slots");
        let (mut app, window) = projected_skeleton(&scratch, 1.0, true);
        look_at(&mut app, -600.0, MIN_ZOOM_M);
        let hand = manual_pick_view(&mut app, FIRST);
        let world = app.world_mut();
        let (camera, eye) = world
            .query_filtered::<(&Camera, &GlobalTransform), With<OrbitCamera>>()
            .single(world)
            .unwrap();
        let pixels = [480.0, 800.0, 640.0].map(|x| Vec2::new(x, 360.0));
        let [left, right, occluded] = std::array::from_fn(|i| {
            let ray = camera.viewport_to_world(eye, pixels[i]).unwrap();
            let depth = if i == 2 { 45.0 } else { 5.0 };
            Some(SlotEnvelope {
                pose: Transform::from_translation(ray.get_point(depth) - Vec3::Y * 0.825),
                min: Vec3::new(-0.25, 0.0, -0.25),
                max: Vec3::new(0.25, 1.65, 0.25),
            })
        });
        let anchor = world.get::<GlobalTransform>(hand).unwrap().translation();
        world.entity_mut(hand).remove::<Mesh3d>().insert(SquadPick {
            id: FIRST,
            anchor,
            slots: [left, right, occluded, None, None],
            glyph: None,
        });

        for (pixel, expected) in pixels.into_iter().zip([&[FIRST][..], &[FIRST], &[]]) {
            click_pixel(&mut app, window, pixel.as_dvec2());
            assert_eq!(selection(&app), expected, "{pixel}");
        }
        let hit = app.world().resource::<Pointer>().deck.unwrap();
        assert!((10.0..30.0).contains(&hit.distance));
    }

    #[test]
    fn soldiers_camera_picker_rejects_bad_proxies_and_keeps_capsule_fallback() {
        let scratch = Scratch::new("input-invalid-soldier-proxy");
        let (mut app, window) = projected_skeleton(&scratch, 1.0, true);
        zoom_out(&mut app);
        let hand = manual_pick_view(&mut app, FIRST);
        let centre = Vec2::new(640.0, 360.0);
        let anchor = app
            .world()
            .get::<GlobalTransform>(hand)
            .unwrap()
            .translation();
        click_pixel(&mut app, window, centre.as_dvec2());
        assert_eq!(selection(&app), &[FIRST]);

        let world = app.world_mut();
        let (camera, eye) = world
            .query_filtered::<(&Camera, &GlobalTransform), With<OrbitCamera>>()
            .single(world)
            .unwrap();
        let offscreen = camera
            .viewport_to_world(eye, Vec2::new(-300.0, centre.y))
            .unwrap()
            .get_point(5.0);
        for proxy in [
            glyph_proxy(SECOND, anchor, centre),
            SquadPick {
                glyph: None,
                ..glyph_proxy(FIRST, anchor, centre)
            },
            SquadPick {
                glyph: Some(Rect::from_corners(centre, centre)),
                ..glyph_proxy(FIRST, anchor, centre)
            },
            SquadPick {
                id: FIRST,
                anchor,
                slots: [
                    Some(SlotEnvelope {
                        pose: Transform::from_translation(offscreen),
                        min: Vec3::splat(-0.25),
                        max: Vec3::splat(0.25),
                    }),
                    None,
                    None,
                    None,
                    None,
                ],
                glyph: None,
            },
        ] {
            app.world_mut().entity_mut(hand).insert(proxy);
            click_pixel(&mut app, window, centre.as_dvec2());
            assert!(selection(&app).is_empty());
        }

        app.world_mut().entity_mut(hand).remove::<SquadPick>();
        click_pixel(&mut app, window, centre.as_dvec2());
        assert_eq!(selection(&app), &[FIRST]);

        app.world_mut().entity_mut(hand).remove::<Mesh3d>();
        click_pixel(&mut app, window, centre.as_dvec2());
        assert!(selection(&app).is_empty());
    }

    #[test]
    fn both_outer_legs_select_at_maximum_zoom() {
        let scratch = Scratch::new("input-figure-legs");
        for (size, scale) in [
            (UVec2::new(1280, 720), 1.),
            (UVec2::new(1280, 720), 2.),
            (UVec2::new(2560, 1440), 2.),
            (UVec2::new(1920, 1080), 1.),
        ] {
            let (mut app, window) =
                projected_match(&scratch, SKELETON_SCENARIO, size, scale, false);
            zoom_out(&mut app);
            for x in [-11.5, 11.5] {
                let leg = squad_pixel(&mut app, FIRST) + Vec2::new(x, 8.5);
                app.world_mut().resource_mut::<Selection>().0.clear();
                click_pixel(&mut app, window, (leg * scale).as_dvec2());
                assert_eq!(selection(&app), &[FIRST], "{size} at {scale}x, leg {x}");
            }
        }
    }

    #[test]
    fn overlapping_figures_rank_by_distance_then_id_and_leave_the_rear_edge_pickable() {
        let scratch = Scratch::new("input-figure-overlap");
        let path = write_scenario(&scratch, &two_bulwarks());
        let (mut app, window) = projected_match(
            &scratch,
            path.to_str().unwrap(),
            UVec2::new(1280, 720),
            1.,
            false,
        );
        // The two anchors are at -601 and -581 m on the same row.
        for (focus, expected) in [(-591., FIRST), (-581., SECOND)] {
            look_at(&mut app, focus, MAX_ZOOM_M);
            let left = squad_pixel(&mut app, FIRST);
            let right = squad_pixel(&mut app, SECOND);
            assert!((10.0..12.0).contains(&(right.x - left.x)));
            click_pixel(&mut app, window, left.lerp(right, 0.5).as_dvec2());
            assert_eq!(selection(&app), &[expected]);
        }
        let rear_leg = squad_pixel(&mut app, FIRST) + Vec2::new(-11.5, 8.5);
        click_pixel(&mut app, window, rear_leg.as_dvec2());
        assert_eq!(selection(&app), &[FIRST]);
    }

    #[test]
    fn figure_allowance_switches_with_the_first_frame_of_each_look() {
        let scratch = Scratch::new("input-figure-border");
        let (mut app, window) = projected_skeleton(&scratch, 1., false);
        for (distance, figures) in [(218., false), (250., true), (218., false)] {
            look_at_skeleton_squad(&mut app, distance);
            let world = app.world_mut();
            let (visibility, _) = world
                .query::<(&Visibility, &crate::soldier_figures::Figures)>()
                .single(world)
                .unwrap();
            assert_eq!(*visibility == Visibility::Inherited, figures);
            let point = squad_pixel(&mut app, FIRST) + Vec2::new(20., 7.);
            click_pixel(&mut app, window, point.as_dvec2());
            assert_eq!(selection(&app) == [FIRST], figures);
        }
    }

    #[test]
    fn zooming_in_fog_preserves_the_same_look_and_click_as_staying_visible() {
        let scratch = Scratch::new("input-figure-fog-zoom");
        let run = |start, turn, fog| {
            let (mut app, window) = projected_skeleton(&scratch, 1., false);
            look_at_skeleton_squad(&mut app, start);
            if fog {
                app.world_mut().resource_mut::<Match>().human = Seat::East;
            }
            look_at_skeleton_squad(&mut app, turn);
            look_at_skeleton_squad(&mut app, 230.);
            if fog {
                let world = app.world_mut();
                let (visibility, pick) = world
                    .query_filtered::<(&Visibility, &SquadPick), With<SquadView>>()
                    .single(world)
                    .unwrap();
                assert_eq!(*visibility, Visibility::Hidden);
                assert!(pick.glyph.is_none() && pick.slots.iter().all(Option::is_none));
                world.resource_mut::<Match>().human = Seat::West;
            }
            app.update();
            let world = app.world_mut();
            let figures = *world
                .query_filtered::<&Visibility, With<crate::soldier_figures::Figures>>()
                .single(world)
                .unwrap()
                == Visibility::Inherited;
            let point = squad_pixel(&mut app, FIRST) + Vec2::new(20., 7.);
            click_pixel(&mut app, window, point.as_dvec2());
            (figures, selection(&app) == [FIRST])
        };
        for (start, turn, expected) in [(210., 250., true), (250., 210., false)] {
            let seen = run(start, turn, false);
            assert_eq!(seen, (expected, expected));
            assert_eq!(run(start, turn, true), seen);
        }
    }

    #[test]
    fn right_click_on_an_outer_leg_attacks_the_seen_enemy() {
        let scratch = Scratch::new("input-figure-attack");
        let path = write_scenario(&scratch, &enemy_visibility_scenario());
        let (mut app, window) = projected_match(
            &scratch,
            path.to_str().unwrap(),
            UVec2::new(1280, 720),
            1.,
            false,
        );
        app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
        app.update();
        freeze_clock(&mut app);
        zoom_out(&mut app);
        let enemy = SquadId(3);
        assert!(game(&app).sim.sees(Seat::West, enemy));
        let leg = squad_pixel(&mut app, enemy) + Vec2::new(11.5, 8.5);
        cursor(&mut app, window, Some(leg));
        app.world_mut().resource_mut::<Selection>().0 = vec![FIRST];
        click(&mut app, MouseButton::Right);
        assert!(app.world().resource::<Pointer>().deck.is_some());
        assert_eq!(
            game(&app).outbox,
            [SimAction::Attack {
                squads: vec![FIRST],
                target: Target::Squad(enemy),
            }]
        );
    }

    fn cursor_ray(app: &mut App, pixel: Vec2) -> Ray3d {
        let world = app.world_mut();
        let (camera, eye) = world
            .query_filtered::<(&Camera, &GlobalTransform), With<OrbitCamera>>()
            .single(world)
            .unwrap();
        camera.viewport_to_world(eye, pixel).unwrap()
    }

    fn deck_patch(app: &mut App, island: IslandId, at: Vec3) {
        app.world_mut().spawn((
            DeckSurface {
                island,
                centre: Vec2::ZERO,
                half: Vec2::splat(1.),
            },
            Transform::from_translation(at),
        ));
    }

    #[test]
    fn a_click_beside_a_blocked_centre_cannot_hit_the_undrawn_capsule() {
        let scratch = Scratch::new("input-hidden-capsule");
        for enemy in [false, true] {
            let path = write_scenario(&scratch, &enemy_visibility_scenario());
            let scenario = if enemy {
                path.to_str().unwrap()
            } else {
                SKELETON_SCENARIO
            };
            let (mut app, window) =
                projected_match(&scratch, scenario, UVec2::new(1280, 720), 1., false);
            app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
            app.update();
            freeze_clock(&mut app);
            zoom_out(&mut app);
            let target = if enemy { SquadId(3) } else { FIRST };
            assert!(game(&app).sim.sees(Seat::West, target));
            let centre = squad_pixel(&mut app, target);
            let ray = cursor_ray(&mut app, centre);
            deck_patch(&mut app, IslandId(1), ray.get_point(750.));
            app.update();
            let beside = centre + Vec2::X * 8.;
            if enemy {
                app.world_mut().resource_mut::<Selection>().0 = vec![FIRST];
                cursor(&mut app, window, Some(beside));
                click(&mut app, MouseButton::Right);
                assert!(matches!(
                    game(&app).outbox.as_slice(),
                    [SimAction::Move { attack: false, .. }]
                ));
            } else {
                click_pixel(&mut app, window, beside.as_dvec2());
                assert!(selection(&app).is_empty());
            }
            assert_eq!(
                app.world().resource::<Pointer>().deck.unwrap().island,
                STILLHOLD
            );
        }
    }

    fn vigil_edge(scratch: &Scratch, enemy: bool, distance_m: f32) -> (App, Entity, SquadId) {
        let mut scenario = two_bulwarks();
        let edge = Dest {
            island: IslandId(2),
            layer: Layer::Deck,
            cell: Cell { col: 23, row: 28 },
        };
        scenario.squads[0].at = edge;
        let target = if enemy {
            scenario.squads[0].at.cell.col = 9;
            scenario.squads[1] = SquadSpawn {
                seat: Seat::East,
                unit: "Tideline Skirmishers".to_owned(),
                at: edge,
            };
            SECOND
        } else {
            scenario.squads.truncate(1);
            FIRST
        };
        let path = write_scenario(scratch, &scenario);
        let (mut app, window) = projected_match(
            scratch,
            path.to_str().unwrap(),
            UVec2::new(1280, 720),
            1.,
            false,
        );
        app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
        app.update();
        freeze_clock(&mut app);
        assert!(game(&app).sim.sees(Seat::West, target));
        app.world_mut().write_message(LookAt {
            x_m: -65.,
            y_m: if distance_m == MAX_ZOOM_M { -160. } else { 27. },
            distance_m,
        });
        app.update();
        let world = app.world_mut();
        let mut orbit = world.query::<&mut OrbitCamera>().single_mut(world).unwrap();
        orbit.0.yaw = std::f32::consts::PI;
        orbit.0.pitch = 35_f32.to_radians();
        app.update();
        (app, window, target)
    }

    #[test]
    fn the_sink_only_blocks_a_vigil_head_when_in_front() {
        let scratch = Scratch::new("input-vigil-head");
        let sink = IslandId(6);
        for enemy in [false, true] {
            let (mut app, window, target) = vigil_edge(&scratch, enemy, MAX_ZOOM_M);
            // The upper left soldier's first row lies over the north edge of The Sink.
            let head = squad_pixel(&mut app, target) + Vec2::new(-4.8, -8.75);
            let ray = cursor_ray(&mut app, head);
            for front in [false, true] {
                if front {
                    deck_patch(&mut app, sink, ray.get_point(750.));
                    app.update();
                }
                let world = app.world_mut();
                let (_, pose, pick) = world
                    .query::<(&SquadView, &GlobalTransform, &SquadPick)>()
                    .iter(world)
                    .find(|(view, _, _)| view.0 == target)
                    .unwrap();
                assert!(
                    pose.translation()
                        .abs_diff_eq(Vec3::new(-65., 383., 27.), 0.01)
                );
                assert!(pick.glyph.unwrap().contains(head));
                if enemy {
                    app.world_mut().resource_mut::<Selection>().0 = vec![FIRST];
                    cursor(&mut app, window, Some(head));
                    click(&mut app, MouseButton::Right);
                    let orders = &game(&app).outbox;
                    if front {
                        assert!(matches!(orders.last(), Some(SimAction::Move { .. })));
                    } else {
                        assert_eq!(
                            orders.as_slice(),
                            [SimAction::Attack {
                                squads: vec![FIRST],
                                target: Target::Squad(target),
                            }]
                        );
                    }
                } else {
                    click_pixel(&mut app, window, head.as_dvec2());
                    if front {
                        assert!(selection(&app).is_empty());
                    } else {
                        assert_eq!(selection(&app), &[target]);
                    }
                }
                let hit = app.world().resource::<Pointer>().deck.unwrap();
                assert_eq!(hit.island, sink);
                assert_eq!(hit.distance < 1000., front);
            }
        }
    }

    #[test]
    fn close_capsules_keep_their_depth_test_across_islands() {
        let scratch = Scratch::new("input-vigil-close");
        let (mut app, window, target) = vigil_edge(&scratch, false, 20.);
        let centre = squad_pixel(&mut app, target);
        let ray = cursor_ray(&mut app, centre);
        for (depth, selected) in [(23., true), (10., false)] {
            deck_patch(&mut app, IslandId(6), ray.get_point(depth));
            click_pixel(&mut app, window, centre.as_dvec2());
            let hit = app.world().resource::<Pointer>().deck.unwrap();
            assert_eq!(hit.island, IslandId(6));
            assert!((hit.distance - depth).abs() < 0.01);
            if selected {
                assert_eq!(selection(&app), &[target]);
            } else {
                assert!(selection(&app).is_empty());
            }
        }
    }

    #[test]
    fn click_the_squad_at_either_zoom_limit() {
        let scratch = Scratch::new("input-zoom-limits");
        for scale in [1.0, 2.0] {
            let (mut app, window) = projected_skeleton(&scratch, scale, true);
            let mut cameras = app.world_mut().query::<&OrbitCamera>();
            for distance in [MIN_ZOOM_M, MAX_ZOOM_M] {
                look_at_skeleton_squad(&mut app, distance);
                click_pixel(&mut app, window, DVec2::new(640.0, 360.0));
                assert_eq!(selection(&app), &[FIRST]);
                if distance == MIN_ZOOM_M {
                    click_pixel(&mut app, window, DVec2::new(800.0, 180.0));
                    assert_eq!(selection(&app), &[FIRST]);
                }
                click_pixel(&mut app, window, DVec2::new(1200.0, 110.0));
                assert!(selection(&app).is_empty());
                assert_eq!(cameras.single(app.world()).unwrap().0.distance, distance);
            }
        }
    }

    #[test]
    fn a_distant_squad_keeps_its_logical_pixel_click_allowance() {
        let scratch = Scratch::new("input-projected-squad-far");
        let (mut app, window) = projected_skeleton(&scratch, 2.0, false);
        zoom_out(&mut app);

        let centre = squad_pixel(&mut app, FIRST);
        let edge = centre + Vec2::X * 12.;
        click_pixel(&mut app, window, ((edge + Vec2::X * 9.75) * 2.).as_dvec2());
        assert_eq!(selection(&app), &[FIRST]);
        click_pixel(&mut app, window, ((edge + Vec2::X * 10.25) * 2.).as_dvec2());
        assert!(selection(&app).is_empty());
    }

    #[test]
    fn a_cap_over_sky_selects_and_empty_sky_clears() {
        let scratch = Scratch::new("input-cap-over-sky");
        let (mut app, window) = projected_skeleton(&scratch, 1.0, false);
        // Keep the squad's feet on a narrow deck while the cap projects beyond it.
        let world = app.world_mut();
        for (mut face, mut at) in world
            .query::<(&mut DeckSurface, &mut Transform)>()
            .iter_mut(world)
        {
            if face.island == STILLHOLD {
                face.half = Vec2::splat(2.0);
                face.centre = Vec2::ZERO;
                at.translation.z = 0.0;
            }
        }
        click_pixel(&mut app, window, DVec2::new(637.0, 349.0));
        assert!(app.world().resource::<Pointer>().deck.is_none());
        assert_eq!(selection(&app), &[FIRST]);
        click_pixel(&mut app, window, DVec2::new(665.0, 380.0));
        assert!(app.world().resource::<Pointer>().deck.is_none());
        assert!(selection(&app).is_empty());
    }

    #[test]
    fn a_4k_click_inside_the_visible_cap_selects_the_squad() {
        let scratch = Scratch::new("input-4k-cap");
        let (mut app, window) = projected_match(
            &scratch,
            SKELETON_SCENARIO,
            UVec2::new(3_840, 2_160),
            1.0,
            false,
        );
        click_pixel(&mut app, window, DVec2::new(1_923.0, 1_050.0));
        assert_eq!(selection(&app), &[FIRST]);
    }

    #[test]
    fn click_allowance_starts_at_the_drawn_edge_at_each_zoom_and_scale() {
        let scratch = Scratch::new("input-projected-outline");
        for size in [UVec2::new(1_280, 720), UVec2::new(3_840, 2_160)] {
            for scale in [1.0, 2.0] {
                let (mut app, window) =
                    projected_match(&scratch, SKELETON_SCENARIO, size, scale, false);
                for distance in [MIN_ZOOM_M, 300.0, MAX_ZOOM_M] {
                    // The upper cap can extend beyond the viewport at 5 m.
                    let outward = if distance == MIN_ZOOM_M {
                        Vec2::X
                    } else {
                        Vec2::new(1.0, -1.0).normalize()
                    };
                    look_at(&mut app, -600.0, distance);
                    let world = app.world_mut();
                    let mut cameras =
                        world.query_filtered::<(&Camera, &GlobalTransform), With<OrbitCamera>>();
                    let mut views =
                        world.query_filtered::<(&Mesh3d, &GlobalTransform), With<SquadView>>();
                    let mut groups = world.query_filtered::<
                        (&Mesh3d, &GlobalTransform, &Visibility),
                        With<crate::soldier_figures::Figures>,
                    >();
                    let (camera, eye) = cameras.single(world).unwrap();
                    let (group, pose, visibility) = groups.single(world).unwrap();
                    let figures = *visibility == Visibility::Inherited;
                    let (mesh, transform) = if figures {
                        (group, pose)
                    } else {
                        views.single(world).unwrap()
                    };
                    let vertices = world
                        .resource::<Assets<Mesh>>()
                        .get(&mesh.0)
                        .unwrap()
                        .attribute(Mesh::ATTRIBUTE_POSITION)
                        .unwrap()
                        .as_float3()
                        .unwrap()
                        .iter()
                        .map(|&vertex| {
                            let point = transform.transform_point(Vec3::from_array(vertex));
                            camera.world_to_viewport(eye, point).unwrap()
                        });
                    // Measure from the drawn rectangle or capsule independently of the picker.
                    let edge = if figures {
                        let rect =
                            vertices.fold(Rect::EMPTY, |rect, point| rect.union_point(point));
                        Vec2::new(rect.max.x, rect.min.y)
                    } else {
                        vertices
                            .max_by(|a, b| a.dot(outward).total_cmp(&b.dot(outward)))
                            .unwrap()
                    };
                    for (gap, expected) in [(0.0, &[FIRST][..]), (9.75, &[FIRST][..]), (10.25, &[])]
                    {
                        let physical = (edge + outward * gap) * scale;
                        click_pixel(&mut app, window, physical.as_dvec2());
                        if distance != MIN_ZOOM_M
                            && gap > 0.0
                            && let Some(deck) = app.world().resource::<Pointer>().deck
                            && deck.island == STILLHOLD
                        {
                            assert!(Vec2::from_array(deck.local).distance(Vec2::splat(-1.0)) > 3.0);
                        }
                        assert_eq!(
                            selection(&app),
                            expected,
                            "{size} at {distance} m, scale {scale}, {gap} px from edge",
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_small_viewport_keeps_a_visible_ring_capped_to_vigil() {
        let size = UVec2::new(720, 400);
        let scratch = Scratch::new("input-ring-on-vigil");
        let vigil = IslandId(2);
        let path = scratch.0.join("vigil.ron");
        let mut scenario: Scenario =
            ron::from_str(&fs::read_to_string(SKELETON_SCENARIO).unwrap()).unwrap();
        scenario.squads[0].at = Dest {
            island: vigil,
            layer: Layer::Deck,
            cell: Cell { col: 14, row: 14 },
        };
        fs::write(&path, ron::to_string(&scenario).unwrap()).unwrap();
        let (mut app, window) = projected_match(&scratch, path.to_str().unwrap(), size, 2.0, false);
        look_at(&mut app, -82.0, MAX_ZOOM_M);
        click_pixel(&mut app, window, size.as_dvec2() * 0.5);
        assert_eq!(selection(&app), &[FIRST]);

        let world = app.world_mut();
        let mut cameras = world.query_filtered::<(&Camera, &GlobalTransform), With<OrbitCamera>>();
        let mut rings =
            world.query_filtered::<(&Mesh3d, &GlobalTransform, &Visibility), With<SelectionRing>>();
        let (camera, eye) = cameras.single(world).unwrap();
        let (mesh, ring, visibility) = rings.single(world).unwrap();
        assert_eq!(*visibility, Visibility::Inherited);
        let mesh = world.resource::<Assets<Mesh>>().get(&mesh.0).unwrap();
        let vertices = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap();
        let projected: Vec<_> = vertices
            .iter()
            .map(|&vertex| {
                let point = ring.transform_point(Vec3::from_array(vertex));
                // Vigil is 60 m across. Even at maximum zoom the radius is at most 12 m.
                assert!(point.distance(ring.translation()) <= 12.001, "{point}");
                camera.world_to_viewport(eye, point).unwrap()
            })
            .collect();
        let indices: Vec<_> = mesh.indices().unwrap().iter().collect();
        let area: f32 = indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|triangle| {
                let [a, b, c] = triangle.map(|index| projected[index]);
                (b - a).perp_dot(c - a).abs() * 0.5
            })
            .sum();
        assert!(area > 4.0, "projected marker area {area}");
    }

    #[test]
    fn a_quarter_turn_keeps_the_ring_at_the_same_scale() {
        let scratch = Scratch::new("input-ring-yaw");
        let (mut app, window) = projected_skeleton(&scratch, 1.0, false);
        zoom_out(&mut app);
        click_pixel(&mut app, window, DVec2::new(640.0, 360.0));
        let mut rings = app
            .world_mut()
            .query_filtered::<&Transform, With<SelectionRing>>();
        let before = rings.single(app.world()).unwrap().scale;
        shift_right_drag(&mut app, Vec2::new(393.0, 0.0));
        let after = rings.single(app.world()).unwrap().scale;
        assert!(after.abs_diff_eq(before, 0.1), "{before} vs {after}");
    }

    #[test]
    fn the_ring_keeps_its_logical_pixel_size_on_the_deck_at_both_zooms() {
        let scratch = Scratch::new("input-projected-ring");
        for scale in [1.0, 2.0] {
            let (mut app, window) = projected_skeleton(&scratch, scale, false);
            click_pixel(&mut app, window, DVec2::new(640.0, 360.0));
            assert_eq!(selection(&app), &[FIRST]);
            for distance in [MIN_ZOOM_M, 300.0, MAX_ZOOM_M] {
                look_at_skeleton_squad(&mut app, distance);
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
                    if distance != MIN_ZOOM_M {
                        assert!((point.y - 460.05).abs() < 1e-3);
                    }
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
                assert!((max - min).max_element() <= 96.0);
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
    fn a_shallow_right_click_orders_the_cell_on_the_leaning_face() {
        let scratch = Scratch::new("input-lean");
        let (mut app, window) = projected_skeleton(&scratch, 1.0, true);
        let world = app.world_mut();
        world.resource_mut::<Selection>().0.push(FIRST);
        let mut sections = world.query::<(&crate::scene::SectionView, &mut Transform)>();
        let (_, mut south) = sections
            .iter_mut(world)
            .find(|(view, _)| view.0 == af_sim::SectionId(1))
            .unwrap();
        south.rotation = Quat::from_rotation_x(3_f32.to_radians());
        // Stillhold's south half is centred at z = 65. Aim at island-local (1, 95).
        let target = south.transform_point(Vec3::new(1.0, 0.0, 30.0));
        let (sin, cos) = 5_f32.to_radians().sin_cos();
        let eye = target + Vec3::new(0.0, sin, cos) * 25.0;
        *world
            .query_filtered::<&mut GlobalTransform, With<OrbitCamera>>()
            .single_mut(world)
            .unwrap() =
            GlobalTransform::from(Transform::from_translation(eye).looking_at(target, Vec3::Y));
        world
            .get_mut::<Window>(window)
            .unwrap()
            .set_physical_cursor_position(Some(DVec2::new(640.0, 360.0)));
        mouse(&mut app, MouseButton::Right, ButtonState::Pressed);
        app.update();
        assert_eq!(game(&app).outbox, [move_to(65, 112)]);
    }

    #[test]
    fn a_right_click_through_a_departed_section_has_no_phantom_destination() {
        let scratch = Scratch::new("input-departed");
        let (mut app, window) = projected_skeleton(&scratch, 1.0, true);
        let world = app.world_mut();
        world.resource_mut::<Selection>().0.push(FIRST);
        let south = world
            .query::<(Entity, &crate::scene::SectionView)>()
            .iter(world)
            .find(|(_, view)| view.0 == af_sim::SectionId(1))
            .unwrap()
            .0;
        world.despawn(south);
        world
            .get_mut::<Window>(window)
            .unwrap()
            .set_physical_cursor_position(Some(DVec2::new(640.0, 480.0)));
        mouse(&mut app, MouseButton::Right, ButtonState::Pressed);
        app.update();
        assert!(app.world().resource::<Pointer>().deck.is_none());
        assert!(game(&app).outbox.is_empty());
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
    fn a_right_click_after_same_frame_focus_regain_orders_a_move() {
        let scratch = Scratch::new("input-focus-regain");
        let (mut app, window) = projected_skeleton(&scratch, 1.0, true);
        app.world_mut().resource_mut::<Selection>().0.push(FIRST);
        cursor(&mut app, window, Some(Vec2::new(720.0, 380.0)));
        key(&mut app, KeyCode::ShiftLeft, ButtonState::Pressed);
        mouse(&mut app, MouseButton::Right, ButtonState::Pressed);
        app.update();
        assert!(game(&app).outbox.is_empty());
        let options = app.world().get::<CursorOptions>(window).unwrap();
        assert_eq!(options.grab_mode, CursorGrabMode::Locked);
        let hit = app.world().resource::<Pointer>().deck.unwrap();
        assert_eq!(hit.island, STILLHOLD);
        let cell = game(&app)
            .sim
            .grid(STILLHOLD, Layer::Deck)
            .cell_at(to_pos2(hit.local))
            .unwrap();

        app.world_mut()
            .write_message(WindowEvent::WindowFocused(WindowFocused {
                window,
                focused: false,
            }));
        mouse(&mut app, MouseButton::Right, ButtonState::Released);
        app.world_mut()
            .write_message(WindowEvent::WindowFocused(WindowFocused {
                window,
                focused: true,
            }));
        mouse(&mut app, MouseButton::Right, ButtonState::Pressed);
        mouse(&mut app, MouseButton::Right, ButtonState::Released);
        app.update();

        assert_eq!(game(&app).outbox, [move_to(cell.col, cell.row)]);
        let buttons = app.world().resource::<ButtonInput<MouseButton>>();
        assert!(!buttons.pressed(MouseButton::Right));
        assert!(buttons.just_released(MouseButton::Right));
        let options = app.world().get::<CursorOptions>(window).unwrap();
        assert_eq!(options.grab_mode, CursorGrabMode::None);
        assert!(options.visible);
    }

    #[test]
    fn shift_at_right_press_owns_the_gesture_even_within_one_update() {
        let scratch = Scratch::new("input-ordered-right");
        for quick in [false, true] {
            for shifted in [false, true] {
                let mut app = skeleton(&scratch);
                freeze_clock(&mut app);
                select_first(&mut app);
                point(&mut app, STILLHOLD, [69.0, -0.5]);
                if shifted {
                    key(&mut app, KeyCode::ShiftRight, ButtonState::Pressed);
                }
                mouse(&mut app, MouseButton::Right, ButtonState::Pressed);
                let state = if shifted {
                    ButtonState::Released
                } else {
                    ButtonState::Pressed
                };
                key(&mut app, KeyCode::ShiftRight, state);
                if quick {
                    mouse(&mut app, MouseButton::Right, ButtonState::Released);
                }
                app.update();
                if shifted {
                    assert!(game(&app).outbox.is_empty());
                } else {
                    assert_eq!(game(&app).outbox, [move_to(99, 64)]);
                }
                app.world_mut()
                    .write_message(bevy::input::mouse::MouseMotion {
                        delta: Vec2::X * 50.0,
                    });
                app.update();
                let world = app.world_mut();
                let orbit = world.query::<&OrbitCamera>().single(world).unwrap();
                assert_eq!(orbit.0.yaw != 0.0, shifted && !quick);
            }
        }
    }

    #[test]
    fn neither_shift_key_allows_a_right_click_move_order() {
        let scratch = Scratch::new("input-shift-right");
        let mut app = skeleton(&scratch);
        freeze_clock(&mut app);
        select_first(&mut app);
        point(&mut app, STILLHOLD, [69.0, -0.5]);
        for shift in [KeyCode::ShiftLeft, KeyCode::ShiftRight] {
            key(&mut app, shift, ButtonState::Pressed);
            click(&mut app, MouseButton::Right);
            key(&mut app, shift, ButtonState::Released);
            app.update();
            assert!(game(&app).outbox.is_empty());
        }
        click(&mut app, MouseButton::Right);
        assert_eq!(game(&app).outbox, [move_to(99, 64)]);
    }

    #[test]
    fn a_right_click_on_the_high_deck_edge_orders_the_edge_cell() {
        let scratch = Scratch::new("input-move-edge");
        let mut app = skeleton(&scratch);
        freeze_clock(&mut app);
        select_first(&mut app);

        let decks = &app.world().resource::<DeckRects>().all;
        let hit = crate::pick::tests::flat_hit([-470.0, 1_000.0, 130.0], [0.0, -1.0, 0.0], decks)
            .unwrap();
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
    fn a_then_left_click_orders_an_attack_move_and_keeps_the_selection() {
        let scratch = Scratch::new("input-attack-move");
        let mut scenario = two_bulwarks();
        for squad in &mut scenario.squads {
            squad.seat = Seat::East;
        }
        let path = write_scenario(&scratch, &scenario);
        let mut app = app(
            &scratch,
            &["--scenario", path.to_str().unwrap(), "--seat", "east"],
        );
        freeze_clock(&mut app);
        tap(&mut app, KeyCode::KeyA);
        assert_eq!(*app.world().resource::<OrderMode>(), OrderMode::Normal);

        app.world_mut().resource_mut::<Selection>().0 = vec![FIRST, SECOND];
        let to = Dest {
            island: IslandId(1),
            layer: Layer::Deck,
            cell: Cell { col: 37, row: 37 },
        };
        assert_order_logged(
            &mut app,
            Seat::East,
            SimAction::Move {
                squads: vec![FIRST, SECOND],
                to,
                attack: true,
            },
            |app| {
                tap(app, KeyCode::KeyA);
                assert_eq!(*app.world().resource::<OrderMode>(), OrderMode::AttackMove);
                assert!(game(app).outbox.is_empty());
                point(app, to.island, [0.0, 0.0]);
                click(app, MouseButton::Left);
                assert_eq!(selection(app), &[FIRST, SECOND]);
                assert_eq!(*app.world().resource::<OrderMode>(), OrderMode::Normal);
            },
        );
    }

    fn arm_selected_attack_move(app: &mut App) {
        assert_eq!(selection(app), &[FIRST]);
        tap(app, KeyCode::KeyA);
        assert_eq!(*app.world().resource::<OrderMode>(), OrderMode::AttackMove);
        assert!(game(app).outbox.is_empty());
    }

    fn assert_attack_move_cancelled(app: &App) {
        assert_eq!(*app.world().resource::<OrderMode>(), OrderMode::Normal);
        assert!(game(app).outbox.is_empty());
    }

    #[test]
    fn opening_pause_cancels_an_armed_attack_move() {
        let scratch = Scratch::new("input-armed-pause");
        let mut app = skeleton(&scratch);
        freeze_clock(&mut app);
        select_first(&mut app);
        arm_selected_attack_move(&mut app);

        tap(&mut app, KeyCode::Escape);
        assert_eq!(
            *app.world().resource::<State<MatchPhase>>().get(),
            MatchPhase::PauseMenu
        );
        assert_attack_move_cancelled(&app);

        tap(&mut app, KeyCode::Escape);
        assert_eq!(
            *app.world().resource::<State<MatchPhase>>().get(),
            MatchPhase::Running
        );
        assert_eq!(selection(&app), &[FIRST]);
        point(&mut app, STILLHOLD, [69.0, -0.5]);
        click(&mut app, MouseButton::Left);
        assert!(selection(&app).is_empty());
        assert_attack_move_cancelled(&app);
    }

    #[test]
    fn opening_settings_cancels_an_armed_attack_move() {
        let scratch = Scratch::new("input-armed-settings");
        let mut app = skeleton(&scratch);
        freeze_clock(&mut app);
        select_first(&mut app);
        arm_selected_attack_move(&mut app);

        // Open Settings from the running match so Pause cannot cancel the mode first.
        app.world_mut().write_message(OpenSettings);
        app.update();
        assert!(app.world().contains_resource::<SettingsOpen>());
        // Give match input a frame with Settings already open.
        app.update();
        assert_attack_move_cancelled(&app);

        tap(&mut app, KeyCode::Escape);
        assert!(!app.world().contains_resource::<SettingsOpen>());
        assert_eq!(selection(&app), &[FIRST]);
        point(&mut app, STILLHOLD, [69.0, -0.5]);
        click(&mut app, MouseButton::Left);
        assert!(selection(&app).is_empty());
        assert_attack_move_cancelled(&app);
    }

    #[test]
    fn losing_window_focus_cancels_an_armed_attack_move() {
        let scratch = Scratch::new("input-armed-focus");
        for regain_in_same_frame in [false, true] {
            let (mut app, window) = projected_skeleton(&scratch, 1.0, true);
            click_pixel(&mut app, window, DVec2::new(640.0, 360.0));
            arm_selected_attack_move(&mut app);

            let world = app.world_mut();
            world.get_mut::<Window>(window).unwrap().focused = false;
            world.write_message(WindowEvent::WindowFocused(WindowFocused {
                window,
                focused: false,
            }));
            if !regain_in_same_frame {
                app.update();
                assert_attack_move_cancelled(&app);
            }
            assert_eq!(selection(&app), &[FIRST]);

            let world = app.world_mut();
            world.get_mut::<Window>(window).unwrap().focused = true;
            world.write_message(WindowEvent::WindowFocused(WindowFocused {
                window,
                focused: true,
            }));
            cursor(&mut app, window, Some(Vec2::new(665.0, 380.0)));
            click(&mut app, MouseButton::Left);
            assert!(app.world().resource::<Pointer>().deck.is_some());
            assert!(selection(&app).is_empty());
            assert_attack_move_cancelled(&app);
        }
    }

    #[test]
    fn plain_right_click_cancels_attack_move_and_shift_right_keeps_it_armed() {
        let scratch = Scratch::new("input-cancel-attack-move");
        let mut app = skeleton(&scratch);
        freeze_clock(&mut app);
        select_first(&mut app);
        point(&mut app, STILLHOLD, [69.0, -0.5]);
        tap(&mut app, KeyCode::KeyA);

        shift_right_drag(&mut app, Vec2::new(50.0, 0.0));
        assert_eq!(*app.world().resource::<OrderMode>(), OrderMode::AttackMove);
        assert!(game(&app).outbox.is_empty());

        click(&mut app, MouseButton::Right);
        assert_eq!(*app.world().resource::<OrderMode>(), OrderMode::Normal);
        assert!(game(&app).outbox.is_empty());
        assert_eq!(selection(&app), &[FIRST]);
        click(&mut app, MouseButton::Right);
        assert_eq!(game(&app).outbox, [move_to(99, 64)]);
    }

    #[test]
    fn h_queues_hold_for_the_selection_at_tick_plus_one() {
        let scratch = Scratch::new("input-hold");
        let path = write_scenario(&scratch, &two_bulwarks());
        let mut app = app(&scratch, &["--scenario", path.to_str().unwrap()]);
        freeze_clock(&mut app);
        tap(&mut app, KeyCode::KeyH);
        assert!(game(&app).outbox.is_empty());

        app.world_mut().resource_mut::<Selection>().0 = vec![FIRST, SECOND];
        let current = tick(&app);
        let action = SimAction::Hold {
            squads: vec![FIRST, SECOND],
        };
        tap(&mut app, KeyCode::KeyH);
        assert_eq!(tick(&app), current);
        assert_eq!(game(&app).outbox.as_slice(), std::slice::from_ref(&action));

        app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
        app.update();
        let game = game(&app);
        assert_eq!(game.sim.tick(), current + 1);
        assert!(game.outbox.is_empty());
        assert!(game.log.for_tick(current).is_empty());
        assert_eq!(
            game.log.for_tick(current + 1),
            [Command {
                tick: current + 1,
                seat: game.human,
                action,
            }]
        );
    }

    #[test]
    fn clicks_attack_a_seen_enemy_and_route_to_ground_under_an_unseen_enemy() {
        let scratch = Scratch::new("input-smart-enemy");
        let path = write_scenario(&scratch, &enemy_visibility_scenario());
        let mut app = app(&scratch, &["--scenario", path.to_str().unwrap()]);
        // Let the driver take the initial sight sample before freezing the outbox.
        app.update();
        freeze_clock(&mut app);
        let seen = SquadId(3);
        let unseen = SquadId(4);
        let game_state = game(&app);
        assert!(game_state.sim.sees(game_state.human, seen));
        assert!(!game_state.sim.sees(game_state.human, unseen));
        select_first(&mut app);
        let attack = SimAction::Attack {
            squads: vec![FIRST],
            target: Target::Squad(seen),
        };
        let local = |app: &App, col| {
            let grid = game(app).sim.grid(STILLHOLD, Layer::Deck);
            let at = grid.centre(Cell { col, row: 64 });
            [metres(at.x), metres(at.y)]
        };

        let seen_point = local(&app, 80);
        point(&mut app, STILLHOLD, seen_point);
        assert_order_logged(&mut app, Seat::West, attack.clone(), |app| {
            click(app, MouseButton::Right);
            assert_eq!(selection(app), &[FIRST]);
            assert_eq!(*app.world().resource::<OrderMode>(), OrderMode::Normal);
        });
        assert_order_logged(&mut app, Seat::West, attack, |app| {
            arm_selected_attack_move(app);
            click(app, MouseButton::Left);
            assert_eq!(selection(app), &[FIRST]);
            assert_eq!(*app.world().resource::<OrderMode>(), OrderMode::Normal);
        });

        let unseen_point = local(&app, 104);
        point(&mut app, STILLHOLD, unseen_point);
        assert!(!game(&app).sim.sees(Seat::West, unseen));
        assert_order_logged(&mut app, Seat::West, move_to(104, 64), |app| {
            click(app, MouseButton::Right);
            assert_eq!(selection(app), &[FIRST]);
            assert_eq!(*app.world().resource::<OrderMode>(), OrderMode::Normal);
        });
    }

    #[test]
    fn soldiers_camera_picker_attacks_only_seen_enemy_proxies() {
        let scratch = Scratch::new("input-soldier-target");
        let path = write_scenario(&scratch, &enemy_visibility_scenario());
        let (mut app, window) = projected_match(
            &scratch,
            path.to_str().unwrap(),
            UVec2::new(1280, 720),
            1.0,
            true,
        );
        app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
        app.update();
        freeze_clock(&mut app);
        look_at(&mut app, -600.0, 300.0);

        for (id, seen) in [(SquadId(3), true), (SquadId(4), false)] {
            assert_eq!(game(&app).sim.sees(game(&app).human, id), seen);
            let hand = manual_pick_view(&mut app, id);
            let world = app.world_mut();
            let anchor = world.get::<GlobalTransform>(hand).unwrap().translation();
            let (camera, eye) = world
                .query_filtered::<(&Camera, &GlobalTransform), With<OrbitCamera>>()
                .single(world)
                .unwrap();
            let pixel = camera.world_to_viewport(eye, anchor).unwrap();
            world
                .entity_mut(hand)
                .remove::<Mesh3d>()
                .insert(glyph_proxy(id, anchor, pixel));
            click_pixel(&mut app, window, pixel.as_dvec2());
            assert!(selection(&app).is_empty());

            app.world_mut().resource_mut::<Selection>().0 = vec![FIRST];
            // Even a stale visible view cannot override the simulation's fog of war.
            *app.world_mut().get_mut::<Visibility>(hand).unwrap() = Visibility::Inherited;
            click(&mut app, MouseButton::Right);
        }

        let [attack, ground] = game(&app).outbox.as_slice() else {
            panic!("expected one attack and one ground order");
        };
        assert_eq!(
            *attack,
            SimAction::Attack {
                squads: vec![FIRST],
                target: Target::Squad(SquadId(3)),
            }
        );
        assert!(matches!(ground, SimAction::Move { attack: false, .. }));
    }

    #[test]
    fn pylon_clicks_route_by_holder_and_stamp_orders_at_tick_plus_one() {
        let scratch = Scratch::new("input-pylon-orders");
        let (mut app, window) = projected_skeleton(&scratch, 1.0, true);
        app.update();
        let squad_pixel = app.world().resource::<OnScreenSquads>().0[0].at;
        cursor(&mut app, window, Some(squad_pixel));
        click(&mut app, MouseButton::Left);
        assert_eq!(selection(&app), &[FIRST]);

        for holder in [None, Some(Seat::West), Some(Seat::East)] {
            let sim = &game(&app).sim;
            let anchor = sim.anchors().iter().find(|a| a.holder == holder).unwrap();
            let cells = anchor.pylon_cells;
            let grid = sim.grid(anchor.island, Layer::Deck);
            let far_corner = Cell {
                col: cells.min.col + cells.cols - 1,
                row: cells.min.row + cells.rows - 1,
            };
            // Click away from the listed anchor position to check the exact move destination.
            let to = Dest {
                island: anchor.island,
                layer: Layer::Deck,
                cell: if grid.cell_at(anchor.pos) == Some(far_corner) {
                    cells.min
                } else {
                    far_corner
                },
            };
            let island = &sim.islands()[usize::from(to.island.0)];
            let local = grid.centre(to.cell);
            let world_pos = Vec3::new(
                metres(island.centre.x + local.x),
                metres(island.deck_alt),
                metres(island.centre.y + local.y),
            );
            let approach = SimAction::Move {
                squads: vec![FIRST],
                to,
                attack: false,
            };
            let attack = SimAction::Attack {
                squads: vec![FIRST],
                target: Target::Pylon(anchor.id),
            };
            let (right, left) = match holder {
                None => (Some(approach), Some(attack)),
                Some(Seat::West) => (Some(approach), None),
                Some(Seat::East) => (Some(attack.clone()), Some(attack)),
            };

            look_at(&mut app, world_pos.x, 300.0);
            let world = app.world_mut();
            let (camera, eye) = world
                .query_filtered::<(&Camera, &GlobalTransform), With<OrbitCamera>>()
                .single(world)
                .unwrap();
            let pixel = camera.world_to_viewport(eye, world_pos).unwrap();
            cursor(&mut app, window, Some(pixel));

            for (button, expected) in [(MouseButton::Right, right), (MouseButton::Left, left)] {
                let current = tick(&app);
                let logged = game(&app).log.commands.len();
                if button == MouseButton::Left {
                    tap(&mut app, KeyCode::KeyA);
                    assert_eq!(*app.world().resource::<OrderMode>(), OrderMode::AttackMove);
                    assert!(game(&app).outbox.is_empty());
                }
                click(&mut app, button);
                let hit = app.world().resource::<Pointer>().deck.unwrap();
                assert_eq!(hit.island, to.island);
                let grid = game(&app).sim.grid(to.island, to.layer);
                assert_eq!(grid.cell_at(to_pos2(hit.local)), Some(to.cell));
                assert_eq!(selection(&app), &[FIRST]);
                assert_eq!(*app.world().resource::<OrderMode>(), OrderMode::Normal);
                assert_eq!(tick(&app), current);
                assert_eq!(game(&app).log.commands.len(), logged);
                assert_eq!(
                    game(&app).outbox.as_slice(),
                    expected.as_slice(),
                    "{holder:?}, {button:?}"
                );

                app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
                app.update();
                freeze_clock(&mut app);
                assert_eq!(tick(&app), current + 1);
                assert!(game(&app).outbox.is_empty());
                let stamped = expected.map(|action| Command {
                    tick: current + 1,
                    seat: Seat::West,
                    action,
                });
                assert_eq!(
                    &game(&app).log.commands[logged..],
                    stamped.as_slice(),
                    "{holder:?}, {button:?}"
                );
            }
        }
    }

    #[test]
    fn control_and_a_digit_store_a_group_and_the_digit_recalls_it() {
        let scratch = Scratch::new("input-control-groups");
        let path = write_scenario(&scratch, &two_bulwarks());
        let (mut app, window) = projected_match(
            &scratch,
            path.to_str().unwrap(),
            UVec2::new(1280, 720),
            1.0,
            true,
        );
        app.update();
        let centres = &app.world().resource::<OnScreenSquads>().0;
        let [first, second] = [centres[0].at, centres[1].at];
        let pad = Vec2::splat(8.0);
        start_drag(
            &mut app,
            window,
            first.min(second) - pad,
            first.max(second) + pad,
        );
        release_left(&mut app);
        assert_eq!(selection(&app), &[FIRST, SECOND]);

        key(&mut app, KeyCode::ControlLeft, ButtonState::Pressed);
        tap(&mut app, KeyCode::Digit1);
        key(&mut app, KeyCode::ControlLeft, ButtonState::Released);

        app.world_mut().write_message(Rebind {
            action: Action::GroupModifier,
            binding: Binding::Key(KeyCode::AltLeft),
        });
        app.world_mut().write_message(Rebind {
            action: Action::Group9,
            binding: Binding::Key(KeyCode::KeyN),
        });
        app.update();
        let bindings = app.world().resource::<Bindings<Action>>();
        assert_eq!(
            bindings.binding(Action::GroupModifier),
            Binding::Key(KeyCode::AltLeft)
        );
        assert_eq!(
            bindings.binding(Action::Group9),
            Binding::Key(KeyCode::KeyN)
        );

        // The old defaults stop working after the settings remap.
        key(&mut app, KeyCode::ControlLeft, ButtonState::Pressed);
        tap(&mut app, KeyCode::Digit9);
        key(&mut app, KeyCode::ControlLeft, ButtonState::Released);
        key(&mut app, KeyCode::ControlRight, ButtonState::Pressed);
        tap(&mut app, KeyCode::Digit9);
        key(&mut app, KeyCode::ControlRight, ButtonState::Released);
        start_drag(&mut app, window, Vec2::splat(30.0), Vec2::splat(60.0));
        release_left(&mut app);
        assert!(selection(&app).is_empty());
        tap(&mut app, KeyCode::Digit9);
        assert!(selection(&app).is_empty());

        tap(&mut app, KeyCode::Digit1);
        assert_eq!(selection(&app), &[FIRST, SECOND]);

        key(&mut app, KeyCode::AltLeft, ButtonState::Pressed);
        tap(&mut app, KeyCode::KeyN);
        key(&mut app, KeyCode::AltLeft, ButtonState::Released);
        start_drag(&mut app, window, Vec2::splat(30.0), Vec2::splat(60.0));
        release_left(&mut app);
        assert!(selection(&app).is_empty());
        tap(&mut app, KeyCode::KeyN);
        assert_eq!(selection(&app), &[FIRST, SECOND]);
        tap(&mut app, KeyCode::Digit1);
        assert_eq!(selection(&app), &[FIRST, SECOND]);
    }

    #[test]
    fn control_groups_survive_pause_and_reset_before_the_next_match_accepts_input() {
        let scratch = Scratch::new("input-control-groups-reentry");
        let mut app = skeleton(&scratch);
        freeze_clock(&mut app);
        select_first(&mut app);
        key(&mut app, KeyCode::ControlLeft, ButtonState::Pressed);
        tap(&mut app, KeyCode::Digit1);
        key(&mut app, KeyCode::ControlLeft, ButtonState::Released);
        point(&mut app, STILLHOLD, [50.0, 50.0]);
        click(&mut app, MouseButton::Left);
        assert!(selection(&app).is_empty());

        tap(&mut app, KeyCode::Escape);
        assert_eq!(
            *app.world().resource::<State<MatchPhase>>().get(),
            MatchPhase::PauseMenu
        );
        tap(&mut app, KeyCode::Digit1);
        assert!(selection(&app).is_empty());
        tap(&mut app, KeyCode::Enter);
        assert_eq!(
            *app.world().resource::<State<MatchPhase>>().get(),
            MatchPhase::Running
        );
        tap(&mut app, KeyCode::Digit1);
        assert_eq!(selection(&app), &[FIRST]);

        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::Home);
        app.update();
        assert_eq!(
            *app.world().resource::<State<AppState>>().get(),
            AppState::Home
        );

        let fresh_match = build_match(&app.world().resource::<GameFlags>().0).unwrap();
        assert_eq!(
            fresh_match.sim.squad(FIRST).unwrap().seat,
            fresh_match.human
        );
        app.insert_resource(fresh_match);
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::Match);
        key(&mut app, KeyCode::Digit1, ButtonState::Pressed);
        app.update();
        assert_eq!(
            *app.world().resource::<State<AppState>>().get(),
            AppState::Match
        );
        assert!(
            selection(&app).is_empty(),
            "recalled a group on match entry"
        );
        key(&mut app, KeyCode::Digit1, ButtonState::Released);
        app.update();
        tap(&mut app, KeyCode::Digit1);
        assert!(
            selection(&app).is_empty(),
            "recalled a group from the previous match"
        );

        select_first(&mut app);
        key(&mut app, KeyCode::ControlLeft, ButtonState::Pressed);
        tap(&mut app, KeyCode::Digit1);
        key(&mut app, KeyCode::ControlLeft, ButtonState::Released);
        point(&mut app, STILLHOLD, [50.0, 50.0]);
        click(&mut app, MouseButton::Left);
        assert!(selection(&app).is_empty());
        tap(&mut app, KeyCode::Digit1);
        assert_eq!(selection(&app), &[FIRST]);
    }

    #[test]
    fn a_lost_squad_leaves_the_selection_and_its_groups() {
        let scratch = Scratch::new("input-lost-group-member");
        let path = write_scenario(&scratch, &two_bulwarks());
        let mut app = app(&scratch, &["--scenario", path.to_str().unwrap()]);
        freeze_clock(&mut app);
        app.world_mut().resource_mut::<Selection>().0 = vec![FIRST, SECOND];
        key(&mut app, KeyCode::ControlRight, ButtonState::Pressed);
        tap(&mut app, KeyCode::Digit1);
        key(&mut app, KeyCode::ControlRight, ButtonState::Released);

        {
            let mut active_match = app.world_mut().resource_mut::<Match>();
            let mut setup = active_match.log.setup.clone();
            setup.scenario.squads.truncate(1);
            active_match.sim = Sim::new(GameData::builtin(), &setup).unwrap();
        }
        app.update();
        assert_eq!(selection(&app), &[FIRST]);
        assert_eq!(
            app.world().resource::<ControlGroups>().0[0],
            [FIRST, SECOND]
        );

        app.world_mut().resource_mut::<Selection>().0.clear();
        key(&mut app, KeyCode::Digit1, ButtonState::Pressed);
        tap(&mut app, KeyCode::KeyS);
        assert_eq!(selection(&app), &[FIRST]);
        assert_eq!(app.world().resource::<ControlGroups>().0[0], [FIRST]);
        assert_eq!(
            game(&app).outbox,
            [SimAction::Stop {
                squads: vec![FIRST]
            }]
        );

        app.world_mut().resource_mut::<Selection>().0.clear();
        tap(&mut app, KeyCode::KeyS);
        assert_eq!(game(&app).outbox.len(), 1);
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
            app.world_mut().resource_mut::<ControlGroups>().0[0] = vec![FIRST];
            tap(&mut app, KeyCode::Digit1);
            assert!(selection(&app).is_empty());

            // Exercise the order guards even when there is already a selection.
            app.world_mut().resource_mut::<Selection>().0.push(FIRST);
            point(&mut app, STILLHOLD, [69.0, -0.5]);
            click(&mut app, MouseButton::Right);
            tap(&mut app, KeyCode::KeyS);
            tap(&mut app, KeyCode::KeyH);
            tap(&mut app, KeyCode::KeyA);
            assert_eq!(*app.world().resource::<OrderMode>(), OrderMode::Normal);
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
    fn only_an_order_with_no_way_shows_the_line_about_it() {
        let scratch = Scratch::new("input-other-refusal");
        let mut app = skeleton(&scratch);
        let mut game = app.world_mut().resource_mut::<Match>();
        let mut notice = UnreachableNotice::default();
        let order = SimAction::Stop {
            squads: vec![SquadId(99)],
        };
        assert_eq!(game.sim.check(game.human, &order), Err(Refusal::UnknownId));

        give_order(&mut game, &mut notice, order);

        assert!(!notice.is_shown());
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

    /// The skeleton battle, waiting for its player.
    fn waiting_skeleton(scratch: &Scratch) -> App {
        let mut app = app(
            scratch,
            &["--scenario", SKELETON_SCENARIO, "--paused-start"],
        );
        freeze_clock(&mut app);
        app
    }

    fn speed(app: &App) -> HomeSpeed {
        app.world().resource::<BattlePace>().speed()
    }

    #[test]
    fn the_keys_of_homes_clock_set_the_speed_of_a_battle() {
        let scratch = Scratch::new("input-speed-keys");
        let mut app = waiting_skeleton(&scratch);
        assert_eq!(speed(&app), HomeSpeed::Paused);
        for (code, wanted) in [
            (KeyCode::Space, HomeSpeed::One),
            (KeyCode::Equal, HomeSpeed::Three),
            (KeyCode::Space, HomeSpeed::Paused),
            (KeyCode::Space, HomeSpeed::Three),
            (KeyCode::Digit0, HomeSpeed::One),
            (KeyCode::Space, HomeSpeed::Paused),
            (KeyCode::Digit0, HomeSpeed::One),
            (KeyCode::Minus, HomeSpeed::Two),
            (KeyCode::Space, HomeSpeed::Paused),
            (KeyCode::Space, HomeSpeed::Two),
            (KeyCode::Space, HomeSpeed::Paused),
            (KeyCode::Minus, HomeSpeed::Two),
            (KeyCode::Space, HomeSpeed::Paused),
            (KeyCode::Equal, HomeSpeed::Three),
        ] {
            tap(&mut app, code);
            assert_eq!(speed(&app), wanted, "after {code:?}");
        }
    }

    #[test]
    fn a_battle_reads_the_speed_keys_the_player_chose() {
        let scratch = Scratch::new("input-speed-rebound");
        let mut app = waiting_skeleton(&scratch);
        app.world_mut().write_message(Rebind {
            action: Action::HomeTriple,
            binding: Binding::Key(KeyCode::KeyN),
        });
        app.update();
        tap(&mut app, KeyCode::Equal);
        assert_eq!(speed(&app), HomeSpeed::Paused);
        tap(&mut app, KeyCode::KeyN);
        assert_eq!(speed(&app), HomeSpeed::Three);
    }

    #[test]
    fn a_settings_file_from_before_the_2x_key_keeps_the_players_own_keys() {
        let scratch = Scratch::new("input-speed-old-file");
        // As the game wrote it, with Hold moved to J.
        let old = "version = 1\nkeys.settings = Escape\nkeys.hold = KeyJ\nkeys.group_9 = Digit9\n\
                   keys.home_alerts = Tab\nkeys.home_pause = Space\nkeys.home_slower = Minus\n\
                   keys.home_faster = Equal\nkeys.watch_stair = KeyV\n";
        std::fs::write(scratch.0.join("settings.txt"), old).unwrap();
        let app = waiting_skeleton(&scratch);
        let bindings = app.world().resource::<Bindings<Action>>();
        for (action, code) in [
            (Action::Hold, KeyCode::KeyJ),
            (Action::HomePause, KeyCode::Space),
            (Action::HomeNormal, KeyCode::Digit0),
            (Action::HomeDouble, KeyCode::Minus),
            (Action::HomeTriple, KeyCode::Equal),
        ] {
            assert_eq!(bindings.binding(action), Binding::Key(code), "{action:?}");
        }
    }

    #[test]
    fn no_battle_action_has_a_speed_key_by_default() {
        let scratch = Scratch::new("input-speed-free-keys");
        let app = waiting_skeleton(&scratch);
        let bindings = app.world().resource::<Bindings<Action>>();
        let speed_keys = [
            (Action::HomePause, KeyCode::Space),
            (Action::HomeNormal, KeyCode::Digit0),
            (Action::HomeDouble, KeyCode::Minus),
            (Action::HomeTriple, KeyCode::Equal),
        ];
        for (action, code) in speed_keys {
            assert_eq!(bindings.binding(action), Binding::Key(code));
            for order in [
                Action::Pause,
                Action::Stop,
                Action::AttackMove,
                Action::Hold,
                Action::Follow,
                Action::GroupModifier,
                Action::Group1,
                Action::Group2,
                Action::Group3,
                Action::Group4,
                Action::Group5,
                Action::Group6,
                Action::Group7,
                Action::Group8,
                Action::Group9,
            ] {
                assert_ne!(bindings.binding(order), Binding::Key(code), "{order:?}");
            }
        }
    }

    #[test]
    fn the_speed_keys_do_nothing_behind_the_pause_menu_and_settings() {
        let scratch = Scratch::new("input-speed-behind-menus");
        let mut app = waiting_skeleton(&scratch);
        tap(&mut app, KeyCode::Space);
        tap(&mut app, KeyCode::Escape);
        assert_eq!(
            *app.world().resource::<State<MatchPhase>>().get(),
            MatchPhase::PauseMenu
        );
        for code in [KeyCode::Minus, KeyCode::Equal, KeyCode::Space] {
            tap(&mut app, code);
            assert_eq!(speed(&app), HomeSpeed::One, "after {code:?}");
        }
        tap(&mut app, KeyCode::Escape);

        app.world_mut().write_message(OpenSettings);
        app.update();
        assert!(app.world().contains_resource::<SettingsOpen>());
        for code in [KeyCode::Minus, KeyCode::Equal, KeyCode::Space] {
            tap(&mut app, code);
            assert_eq!(speed(&app), HomeSpeed::One, "after {code:?}");
        }
    }

    #[test]
    fn in_a_pause_squads_can_be_chosen_and_the_camera_moves() {
        let scratch = Scratch::new("input-in-a-pause");
        let mut app = waiting_skeleton(&scratch);
        let focus = |app: &mut App| {
            let world = app.world_mut();
            world.query::<&OrbitCamera>().single(world).unwrap().0.focus
        };
        select_first(&mut app);
        let before = focus(&mut app);

        app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
        key(&mut app, KeyCode::ArrowRight, ButtonState::Pressed);
        frames(&mut app, 5);
        key(&mut app, KeyCode::ArrowRight, ButtonState::Released);
        frames(&mut app, 5);

        assert_ne!(focus(&mut app), before);
        assert_eq!(
            speed(&app),
            HomeSpeed::Paused,
            "neither of them is an order"
        );
        assert!(!game(&app).has_begun());
    }

    #[test]
    fn the_first_order_begins_a_waiting_battle_at_normal_speed() {
        let scratch = Scratch::new("input-first-order");
        let mut app = waiting_skeleton(&scratch);
        select_first(&mut app);
        assert_eq!(speed(&app), HomeSpeed::Paused);
        let at_the_start = tick(&app);

        point(&mut app, STILLHOLD, [69.0, -0.5]);
        click(&mut app, MouseButton::Right);
        assert_eq!(speed(&app), HomeSpeed::One);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
        app.update();
        assert_eq!(tick(&app), at_the_start + 1);
        let commands = &game(&app).log.commands;
        assert_eq!(commands.len(), 1);
        assert_eq!(commands[0].tick, at_the_start + 1);
    }

    #[test]
    fn an_order_in_a_later_pause_waits_for_play() {
        let scratch = Scratch::new("input-later-pause");
        let mut app = waiting_skeleton(&scratch);
        select_first(&mut app);
        tap(&mut app, KeyCode::Equal);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
        app.update();
        tap(&mut app, KeyCode::Space);
        let paused_at = tick(&app);

        tap(&mut app, KeyCode::KeyH);
        frames(&mut app, 10);
        assert_eq!(speed(&app), HomeSpeed::Paused);
        assert_eq!(tick(&app), paused_at);
        assert_eq!(game(&app).outbox.len(), 1);

        tap(&mut app, KeyCode::Space);
        assert_eq!(speed(&app), HomeSpeed::Three);
        frames(&mut app, 2);
        assert!(game(&app).outbox.is_empty());
        assert_eq!(game(&app).log.commands[0].tick, paused_at + 1);
    }
}
