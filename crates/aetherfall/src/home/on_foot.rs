//! The trial owns only the live Home view. All positions are in the city's world frame.
mod eye;
mod figure;
mod solid;
#[cfg(test)]
mod tests;
mod walker;

use bevy::{
    ecs::system::SystemParam,
    input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollPixelsPerLine},
    prelude::*,
    tasks::{Task, block_on, poll_once},
    ui_widgets::Activate,
    window::{CursorGrabMode, CursorOptions, PrimaryWindow},
};
use gt_camera::{Orbit, OrbitCamera, OrbitCameraSystems, OrbitControls};
use gt_hud::WorldInput;
use gt_settings::Dialog;

use super::{
    HomeMode, HomeScene, HomeSystems, city_ready,
    driver::{HomeGame, HomeLook},
    hud::{ClockButtonRow, HomeHud, HomeNotice, show_in_notice},
    time_buttons::ClockHolds,
};
use crate::{
    AppState,
    ui_theme::{UiFont, UiTheme},
    widgets,
};
pub(super) use figure::register_source;
use solid::{SolidError, Square};
use walker::{Steering, WalkRules, Walker, level_way, steering};

#[derive(Resource, Default)]
pub(super) struct Trial {
    toggle: bool,
    mark: Option<Entity>,
    loading: Option<Task<Result<Square, SolidError>>>,
    last_size: Option<WalkRules>,
}

struct SavedView {
    orbit: Orbit,
    transform: Transform,
    grab_cursor: bool,
}

#[derive(Resource)]
pub(crate) struct OnFoot {
    walker: Walker,
    rules: WalkRules,
    saved: SavedView,
    figure: Entity,
    sign: Entity,
    eye: eye::Eye,
    steering: Steering,
    active: bool,
    moving: bool,
    pub(crate) leave: bool,
}

pub(crate) fn walking(walk: Option<Res<OnFoot>>) -> bool {
    walk.is_some()
}

pub(super) fn city_input(trial: Option<Res<Trial>>, walk: Option<Res<OnFoot>>) -> bool {
    walk.is_none() && trial.is_none_or(|trial| trial.mark.is_none())
}

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum OnFootSystems {
    Read,
    Step,
    Pose,
}

pub(super) fn add(app: &mut App) {
    use OnFootSystems::*;
    app.init_resource::<Trial>()
        .configure_sets(
            Update,
            (Read, Step, Pose)
                .chain()
                .after(HomeSystems::Input)
                .run_if(in_state(AppState::Home)),
        )
        .add_systems(
            Update,
            (
                add_button.in_set(HomeSystems::Sync),
                (choose_start.after(crate::pause::act_on_pause), point, read)
                    .chain()
                    .in_set(Read),
                step.in_set(Step).run_if(walking),
                (pose, update_sign).in_set(Pose).run_if(walking),
            ),
        )
        .add_systems(
            PostUpdate,
            (eye::place, lock_pointer)
                .before(OrbitCameraSystems)
                .run_if(walking),
        )
        .add_systems(OnExit(AppState::Home), exit);
    figure::add(app);
}

#[derive(Component)]
struct WalkButton;

fn add_button(
    mut commands: Commands,
    rows: Query<Entity, Added<ClockButtonRow>>,
    theme: Res<UiTheme>,
) {
    for row in &rows {
        commands
            .spawn((
                ChildOf(row),
                HomeHud,
                widgets::secondary_button(&theme, "Walk", WalkButton),
            ))
            .observe(|_: On<Activate>, mut trial: ResMut<Trial>| trial.toggle = true);
    }
}

#[derive(SystemParam)]
struct Access<'w, 's> {
    windows: Query<'w, 's, &'static Window, With<PrimaryWindow>>,
    dialogs: Query<'w, 's, (), With<Dialog>>,
    covers: Query<'w, 's, (), With<crate::scene::HomeCover>>,
    game: Res<'w, HomeGame>,
    mode: Res<'w, HomeMode>,
    holds: ClockHolds<'w, 's>,
    world: Res<'w, WorldInput>,
    city: Option<Res<'w, super::art::city::NewCity>>,
    mouse: Res<'w, ButtonInput<MouseButton>>,
    look: Res<'w, HomeLook>,
    square: Option<Res<'w, Square>>,
}

impl Access<'_, '_> {
    /// A held clock, as under a card or in a closed Month, keeps nobody in the walk.
    fn may_leave(&self) -> bool {
        self.windows.single().is_ok_and(|win| win.focused)
            && self.dialogs.is_empty()
            && self.covers.is_empty()
    }

    fn open(&self) -> bool {
        self.may_leave()
            && *self.mode == HomeMode::Live
            && city_ready(self.city.as_ref().map(Res::clone))
            && self.holds.hold(&self.game).is_none()
    }
}

fn choose_start(
    mut commands: Commands,
    mut trial: ResMut<Trial>,
    walk: Option<Res<OnFoot>>,
    keys: Res<ButtonInput<KeyCode>>,
    access: Access,
    mut cameras: Query<(&mut OrbitCamera, &mut Transform, &mut OrbitControls)>,
    mut notices: Query<&mut Text, With<HomeNotice>>,
) {
    let pressed = std::mem::take(&mut trial.toggle)
        || ((walk.is_some() || trial.mark.is_some() || access.world.keys)
            && keys.just_pressed(KeyCode::KeyG));
    if let Some(person) = walk {
        if pressed && access.may_leave() || person.leave || *access.mode != HomeMode::Live {
            trial.last_size = Some(person.rules);
            if let Ok((mut camera, mut transform, mut controls)) = cameras.single_mut() {
                camera.0 = person.saved.orbit;
                controls.grab_cursor = person.saved.grab_cursor;
                *transform = person.saved.transform;
            }
            commands.entity(person.figure).try_despawn();
            commands.entity(person.sign).try_despawn();
            commands.remove_resource::<OnFoot>();
        }
        return;
    }
    let toggle = pressed && access.open();
    if let Some(mark) = trial.mark {
        if toggle || access.mouse.just_pressed(MouseButton::Right) || *access.mode != HomeMode::Live
        {
            commands.entity(mark).try_despawn();
            trial.mark = None;
            trial.loading = None;
            return;
        }
    } else if toggle {
        trial.mark = Some(
            commands
                .spawn((
                    HomeScene,
                    StartMark,
                    Visibility::Hidden,
                    Pickable::IGNORE,
                    GlobalZIndex(10),
                    Node {
                        position_type: PositionType::Absolute,
                        width: px(22),
                        height: px(22),
                        border: UiRect::all(px(3)),
                        border_radius: BorderRadius::MAX,
                        ..default()
                    },
                    BorderColor::all(UiTheme::ACCENT),
                ))
                .id(),
        );
        if access.square.is_none() {
            trial.loading = Some(Square::load(access.look.table.root_height_m()));
            show_in_notice(&mut notices, "Preparing the walking square…");
        } else {
            show_in_notice(
                &mut notices,
                "Click clear paving by the Weigh House. Right click to cancel.",
            );
        }
    }
    if let Some(task) = trial.loading.as_mut()
        && let Some(result) = block_on(poll_once(task))
    {
        trial.loading = None;
        match result {
            Ok(square) => {
                commands.insert_resource(square);
                show_in_notice(
                    &mut notices,
                    "Click clear paving by the Weigh House. Right click to cancel.",
                );
            }
            Err(error) => {
                warn!("Walk on foot: {error}");
                show_in_notice(&mut notices, &error.to_string());
                if let Some(mark) = trial.mark.take() {
                    commands.entity(mark).try_despawn();
                }
            }
        }
    }
}

#[derive(Component)]
struct StartMark;

fn point(
    mut commands: Commands,
    mut trial: ResMut<Trial>,
    access: Access,
    theme: Res<UiTheme>,
    mut marks: Query<(&mut Node, &mut Visibility), With<StartMark>>,
    mut cameras: Query<(
        &Camera,
        &GlobalTransform,
        &Transform,
        &OrbitCamera,
        &mut OrbitControls,
    )>,
) {
    let (Some(mark), Some(square)) = (trial.mark, access.square.as_deref()) else {
        return;
    };
    let Ok((mut node, mut shown)) = marks.get_mut(mark) else {
        return;
    };
    *shown = Visibility::Hidden;
    if !access.open() || !access.world.pointer {
        return;
    }
    let Some(at) = access
        .windows
        .single()
        .ok()
        .and_then(Window::cursor_position)
    else {
        return;
    };
    let Ok((camera, eye, transform, orbit, mut controls)) = cameras.single_mut() else {
        return;
    };
    let Ok(ray) = camera.viewport_to_world(eye, at) else {
        return;
    };
    let rules = *trial.last_size.get_or_insert_with(WalkRules::trial);
    let Some(feet) = square.paving(ray, rules, &access.look.table) else {
        return;
    };
    node.left = px(at.x - 11.);
    node.top = px(at.y - 11.);
    *shown = Visibility::Visible;
    if !access.mouse.just_pressed(MouseButton::Left) {
        return;
    }
    commands.entity(mark).despawn();
    trial.mark = None;
    let yaw = rules.start_yaw_deg.to_radians();
    let figure = commands
        .spawn((HomeScene, Transform::default(), Visibility::default()))
        .id();
    let sign = sign(&mut commands, &theme, rules);
    commands.insert_resource(OnFoot {
        walker: Walker {
            feet,
            facing: yaw,
            walked_m: 0.,
        },
        rules,
        saved: SavedView {
            orbit: orbit.0,
            transform: *transform,
            // The rig frees the cursor even when its motion systems are held.
            grab_cursor: std::mem::take(&mut controls.grab_cursor),
        },
        figure,
        sign,
        eye: eye::Eye::behind(yaw),
        steering: Steering::default(),
        active: false,
        moving: false,
        leave: false,
    });
}

fn read(
    walk: Option<ResMut<OnFoot>>,
    access: Access,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    pixels: Res<MouseScrollPixelsPerLine>,
    mut notices: Query<&mut Text, With<HomeNotice>>,
) {
    let (Some(mut person), Some(square)) = (walk, access.square.as_deref()) else {
        return;
    };
    let walk = &mut *person;
    let was_active = walk.active;
    walk.active = access.open();
    walk.steering = Steering::default();
    if !walk.active {
        if !access.windows.single().is_ok_and(|win| win.focused) {
            for key in [KeyCode::KeyW, KeyCode::KeyA, KeyCode::KeyS, KeyCode::KeyD] {
                keys.reset(key);
            }
        }
        return;
    }
    walk.steering = steering(&keys);
    let quarters = keys.just_pressed(KeyCode::BracketRight) as i8
        - keys.just_pressed(KeyCode::BracketLeft) as i8;
    let mut wanted = walk.rules.rescaled(f32::from(quarters));
    if keys.just_pressed(KeyCode::KeyH) {
        wanted = wanted.of_the_other_height();
    }
    let feet = walk.walker.feet;
    if !walk.rules.grow_into(wanted, feet, &square.mesh) {
        show_in_notice(&mut notices, "No room here for that size.");
    }
    let delta = if was_active { motion.delta } else { Vec2::ZERO };
    let lines = scroll.to_lines(&pixels).delta.y;
    walk.eye.look(
        delta,
        lines,
        walk.rules.scale.real(walk.saved.orbit.max_distance),
    );
}

fn step(mut person: ResMut<OnFoot>, square: Res<Square>, time: Res<Time<Real>>) {
    let walk = &mut *person;
    let seconds = time.delta_secs();
    let way = level_way(
        walk.steering,
        walk.eye.yaw,
        walk.rules.scale.metres(walk.rules.walk_m_s),
        seconds,
    );
    let before = walk.walker.walked_m;
    walk.walker.step(&square.mesh, way, &walk.rules, seconds);
    walk.moving = walk.walker.walked_m > before;
    if walk.eye.arm_m == 0. {
        walk.walker.facing = walk.eye.yaw;
    }
}

fn pose(walk: Res<OnFoot>, mut figures: Query<&mut Transform>) {
    if let Ok(mut root) = figures.get_mut(walk.figure) {
        *root = Transform::from_translation(walk.walker.feet)
            .with_rotation(Quat::from_rotation_y(
                walk.walker.facing + std::f32::consts::PI,
            ))
            .with_scale(Vec3::splat(
                walk.rules.scale.metres(walk.rules.proportions()),
            ));
    }
}

fn lock_pointer(walk: Res<OnFoot>, mut cursors: Query<&mut CursorOptions, With<PrimaryWindow>>) {
    for mut cursor in &mut cursors {
        cursor.grab_mode = if walk.active {
            CursorGrabMode::Locked
        } else {
            CursorGrabMode::None
        };
        cursor.visible = !walk.active;
    }
}

fn exit(
    mut commands: Commands,
    state: Res<State<AppState>>,
    mut trial: ResMut<Trial>,
    walk: Option<Res<OnFoot>>,
    mut cursors: Query<&mut CursorOptions, With<PrimaryWindow>>,
) {
    trial.mark = None;
    trial.loading = None;
    trial.toggle = false;
    if let Some(person) = walk {
        if *state.get() == AppState::Match {
            commands.insert_resource(super::travel::HomeView(person.saved.orbit));
        }
        trial.last_size = Some(person.rules);
        commands.remove_resource::<OnFoot>();
        for mut cursor in &mut cursors {
            cursor.grab_mode = CursorGrabMode::None;
            cursor.visible = true;
        }
    }
}

#[derive(Component)]
struct SizeSign;

/// The ordinary house door of the city, measured on the west terrace.
const HOUSE_DOOR_UNITS: f32 = 8.85;

/// Only real metres: the owner never sees the city's own units.
fn size_line(rules: WalkRules) -> String {
    format!(
        "You are {:.2} m tall · a house door is {:.2} m high",
        rules.height_m(),
        rules.scale.real(HOUSE_DOOR_UNITS)
    )
}

fn sign(commands: &mut Commands, theme: &UiTheme, rules: WalkRules) -> Entity {
    let line = |words: String, ink| {
        widgets::label(theme, words, UiTheme::HUD_SMALL_PX, UiFont::BodyMedium, ink)
    };
    commands
        .spawn((
            HomeScene,
            Pickable::IGNORE,
            GlobalZIndex(widgets::MODAL_LAYER - 1),
            Node {
                position_type: PositionType::Absolute,
                top: px(64),
                width: percent(100),
                justify_content: JustifyContent::Center,
                ..default()
            },
            children![(
                widgets::panel_at(Node {
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    padding: UiRect::axes(px(12), px(5)),
                    ..default()
                }),
                children![
                    (SizeSign, line(size_line(rules), UiTheme::PRIMARY_TEXT)),
                    line(
                        "W A S D walk · mouse look · wheel closer · [ ] size · H height · G leave"
                            .into(),
                        UiTheme::ACCENT
                    )
                ]
            )],
        ))
        .id()
}

fn update_sign(walk: Res<OnFoot>, mut signs: Query<&mut Text, With<SizeSign>>) {
    for mut text in &mut signs {
        text.set_if_neq(Text::new(size_line(walk.rules)));
    }
}
