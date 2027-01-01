//! The trial owns only the live Home view. All positions are in the city's world frame.
pub(super) mod city_doors;
mod climb;
#[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
mod climb_mode;
pub(super) mod compass_doors;
mod crawl;
mod edge;
mod eye;
mod figure;
pub(super) mod fixtures;
pub(crate) mod footsteps;
mod gate;
mod great_hall;
mod ground;
mod house_lamps;
mod indoors;
mod jump;
mod lantern_towers;
mod model_files;
mod people;
#[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
mod ragdoll;
mod roll;
mod rooms;
mod shadow_keepers;
mod sliding_doors;
mod solid;
mod stone;
#[cfg(test)]
mod tests;
mod underside;
mod walker;

use std::path::PathBuf;

use bevy::{
    anti_alias::taa::TemporalAntiAliasing,
    ecs::system::SystemParam,
    input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollPixelsPerLine},
    prelude::*,
    tasks::{Task, block_on, poll_once},
    text::LineHeight,
    ui_widgets::Activate,
    window::{CursorGrabMode, CursorOptions, PrimaryWindow},
};
use gt_camera::{Orbit, OrbitCamera, OrbitCameraSystems, OrbitControls};
use gt_collision::{BodySize, Flown, KeyState, RollDirection, StepLimits, Stepped};
use gt_hud::WorldInput;
use gt_settings::{Actions, Binding, Bindings, Dialog, ReduceMotion, SettingsSystems};

use super::{
    HomeMode, HomeScene, HomeSystems, LIVE_TO_BATTLE, LiveHint,
    art::{city, people_places::pieces::Passer},
    bench::BenchInView,
    city_ready,
    cover_map::CoverMap,
    driver::{HomeGame, HomeLook},
    hud::{ClockButtonRow, HomeHud, HomeNotice, NoticeRow, show_in_notice},
    month_window::MonthInView,
    time_buttons::{BesideTheTimeButtons, ClockHold, ClockHolds, add_buttons_beside_the_date},
    tooltips::key_cap,
    ui_toggle::StaysUnderF1,
};
use crate::{
    Action, AppState,
    time_buttons::BUTTON_PX,
    ui_theme::{UiFont, UiTheme},
    widgets,
};
use crawl::Slope;
use fixtures::{AmongMoving, Carried, MovingBox, MovingSolids};
#[cfg(test)]
pub(super) use people::step_in_the_open;
use people::{AmongPeople, People};
use solid::SolidError;
use stone::{ClimbCheck, Footing, Stone};
use walker::{CROUCH_TOO, CROUCH_TOO_NAME, FIXED_KEYS, Steering, WalkRules, Walker, steering};

#[derive(Resource, Default)]
pub(super) struct Trial {
    toggle: bool,
    mark: Option<Entity>,
    loading: Option<Task<Result<Stone, SolidError>>>,
    /// Where the player clicked to start, until the stone there is known.
    asked: Option<Ray3d>,
    rules: WalkRules,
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
    eye: eye::Eye,
    steering: Steering,
    active: bool,
    moving: bool,
    pub(crate) leave: bool,
}

impl OnFoot {
    /// Where the player's feet are, in city units.
    pub(super) fn feet(&self) -> Vec3 {
        self.walker.feet
    }

    /// Which way the player goes and how fast, level on (x, z), in real metres a second.
    pub(super) fn goes_m_s(&self) -> Vec2 {
        if self.moving {
            self.walker.velocity_m_s
        } else {
            Vec2::ZERO
        }
    }

    /// The player as what moves in the city meets them. Nobody while they lie after a fall.
    pub(super) fn passer(&self) -> Option<Passer> {
        #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
        if self.walker.balance.down() {
            return None;
        }
        let rules = &self.rules;
        let speed_m_s = match self.walker.posture {
            _ if !self.active => 0.,
            walker::Posture::Standing if self.steering.runs => rules.run_m_s,
            walker::Posture::Standing => rules.walk_m_s,
            walker::Posture::Crouched => rules.crouch_m_s,
            _ => 0.,
        };
        let way = walker::heading(self.steering, self.eye.way_yaw());
        Some(Passer {
            feet: self.walker.feet,
            size: rules.body_in(self.walker.posture),
            goes: way * rules.scale.metres(speed_m_s),
        })
    }

    /// Whether some of the body is in the box. Whoever lies reaches as far as their hands.
    pub(super) fn is_in(&self, room: &MovingBox) -> bool {
        let touches = |feet: Vec3, size: BodySize| {
            room.is_beside(feet, size, 0.) && room.gap(feet.xz()).units < size.radius_m
        };
        let (walker, rules) = (&self.walker, &self.rules);
        #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
        if walker.balance.down() {
            // Limbs lie any way round.
            let post = rules.lying_post();
            let sprawled = BodySize {
                radius_m: post.radius_m + rules.scale.metres(rules.lying_ahead_m),
                ..post
            };
            return touches(walker.feet, sprawled);
        }
        match &walker.posture {
            walker::Posture::Lying(lying) => {
                let mut posts = lying.posts().iter();
                posts.any(|&post| touches(post, rules.lying_post()))
            }
            &posture => touches(walker.feet, rules.body_in(posture)),
        }
    }

    /// Whoever is on something that moves goes along with it. A lying body is laid down anew, for
    /// each of its supports has to find its floor there. In the air only a closed room takes it.
    fn go_along(&mut self, solid: &AmongMoving<'_, impl Footing>) {
        if let walker::Posture::InTheAir(jump) = &mut self.walker.posture {
            if let Some(way) = solid.room_has_gone(self.walker.feet) {
                jump.goes_along(way);
                self.walker.feet += way;
            }
            return;
        }
        let Some(Carried { feet, turned_rad }) = solid.carried(self.walker.feet) else {
            return;
        };
        let walker = &mut self.walker;
        let facing = walker.facing + turned_rad;
        match walker.posture {
            walker::Posture::Standing | walker::Posture::Crouched => {}
            walker::Posture::Rolling(mut roll) => {
                roll.goes_round(turned_rad);
                walker.posture = walker::Posture::Rolling(roll);
            }
            walker::Posture::Lying(_) => {
                match crawl::room_to_lie(feet, facing, solid, &self.rules) {
                    Some(lying) => walker.posture = walker::Posture::Lying(lying),
                    // Rather on the floor with less than its whole length checked than left behind.
                    None => walker.posture = walker::Posture::Crouched,
                }
            }
            walker::Posture::InTheAir(_) | walker::Posture::Climbing(_) => return,
        }
        walker.feet = feet;
        walker.facing = facing;
    }

    /// Somebody at `feet` who goes `goes_m_s`, for tests of what the city does about them.
    #[cfg(test)]
    pub(super) fn at(feet: Vec3, goes_m_s: Vec2) -> Self {
        Self {
            walker: Walker {
                feet,
                velocity_m_s: goes_m_s,
                ..default()
            },
            rules: WalkRules::trial(),
            saved: SavedView {
                orbit: OrbitCamera::default().0,
                transform: Transform::IDENTITY,
                grab_cursor: false,
            },
            figure: Entity::PLACEHOLDER,
            eye: eye::Eye::default(),
            steering: Steering::default(),
            active: false,
            moving: goes_m_s != Vec2::ZERO,
            leave: false,
        }
    }
}

pub(crate) fn walking(walk: Option<Res<OnFoot>>) -> bool {
    walk.is_some()
}

pub(super) fn city_input(trial: Option<Res<Trial>>, walk: Option<Res<OnFoot>>) -> bool {
    walk.is_none() && trial.is_none_or(|trial| trial.mark.is_none())
}

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum OnFootSystems {
    Read,
    Step,
    Pose,
}

/// Where the walk finds one of its files or folders: where `variable` says, else at `with_city` in
/// the walk folder that came with the city, else at `in_data` in the player's data folder.
fn place_of(variable: &str, with_city: &str, in_data: &str) -> Option<PathBuf> {
    first_place(
        std::env::var_os(variable).map(PathBuf::from),
        city::walk_folder().map(|folder| folder.join(with_city)),
        gt_settings::data_folder(crate::GAME_ID)
            .ok()
            .map(|folder| folder.join(in_data)),
    )
}

/// A city that came without it leaves the place in the data folder, so that a message names that.
fn first_place(
    named: Option<PathBuf>,
    with_city: Option<PathBuf>,
    in_data: Option<PathBuf>,
) -> Option<PathBuf> {
    named
        .or(with_city.filter(|place| place.exists()))
        .or(in_data)
}

pub(super) fn register_source(app: &mut App) {
    figure::register_source(app);
    rooms::register_source(app);
}

pub(super) fn add(app: &mut App) {
    use OnFootSystems::*;
    let update_guide = resource_added::<OnFoot>
        .or_eager(resource_removed::<OnFoot>)
        .or_eager(resource_exists_and_changed::<Bindings<Action>>);
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    let update_guide = {
        climb_mode::add(app);
        update_guide
            .or_eager(grip_changed)
            .or_eager(resource_exists_and_changed::<gt_settings::Settings>)
    };
    app.init_resource::<Trial>()
        // The camera makes it too, but a Home without one can offer the walk as well.
        .init_resource::<CoverMap>()
        .init_resource::<MovingSolids>()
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
                // After the row's maker, or the button comes a frame later than its row.
                add_button
                    .after(add_buttons_beside_the_date)
                    .in_set(HomeSystems::Sync),
                (
                    choose_start.after(crate::pause::act_on_pause),
                    stone::take_in_the_greenhouses,
                    stone::hold,
                    point,
                    read,
                )
                    .chain()
                    .in_set(Read),
                step.in_set(Step).run_if(walking),
                forget_where_boxes_stood.in_set(Step).after(step),
                pose.in_set(Pose).run_if(walking),
                keep_the_words_of_the_mark_in_sight.in_set(Pose),
                name_the_keys.in_set(Pose).run_if(update_guide),
            ),
        )
        .add_systems(
            PreUpdate,
            keep_the_walks_keys
                .in_set(WalkTakesItsKeys)
                .after(SettingsSystems::Actions)
                .run_if(|walk: Option<Res<OnFoot>>| walk.is_some_and(|walk| walk.active)),
        )
        .add_systems(
            PostUpdate,
            (
                (eye::place, lock_pointer).run_if(walking),
                forget_the_other_view
                    .run_if(resource_added::<OnFoot>.or_eager(resource_removed::<OnFoot>)),
            )
                .before(OrbitCameraSystems),
        )
        .add_systems(OnExit(AppState::Home), exit);
    figure::add(app);
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    ragdoll::add(app);
    rooms::add(app);
    city_doors::add(app);
    compass_doors::add(app);
    great_hall::add(app);
    underside::add(app);
    lantern_towers::add(app);
}

/// Whoever reads an action before `Update` comes after this, or one press does two things.
#[derive(SystemSet, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) struct WalkTakesItsKeys;

/// Keys that the city reads by themselves, not as an action, also while somebody walks.
const CITY_KEYS: [KeyCode; 16] = [
    KeyCode::Escape,
    KeyCode::Enter,
    KeyCode::F1,
    KeyCode::F2,
    KeyCode::F3,
    KeyCode::F4,
    KeyCode::F5,
    KeyCode::F6,
    KeyCode::F7,
    KeyCode::F8,
    KeyCode::F9,
    KeyCode::KeyL,
    KeyCode::Numpad1,
    KeyCode::Numpad2,
    KeyCode::Numpad3,
    KeyCode::Numpad6,
];

/// What no action of the walk can be put on, for it would do two things at once.
pub(crate) fn taken_keys() -> impl Iterator<Item = Binding> {
    CITY_KEYS
        .into_iter()
        .chain(FIXED_KEYS)
        .map(Binding::Key)
        .chain([Binding::Mouse(LOOK_AROUND)])
}

/// What the player can put on other keys, each a row of On foot in Settings.
const WALK_ACTIONS: &[Action] = &[
    Action::FootJump,
    Action::FootCrouch,
    Action::FootCrawl,
    Action::FootRollAhead,
    Action::FootRollBack,
    Action::FootRollLeft,
    Action::FootRollRight,
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    Action::FootFall,
];

fn roll_action(direction: RollDirection) -> Action {
    match direction {
        RollDirection::Forward => Action::FootRollAhead,
        RollDirection::Back => Action::FootRollBack,
        RollDirection::Left => Action::FootRollLeft,
        RollDirection::Right => Action::FootRollRight,
    }
}

/// Held, the mouse turns the view and not the walk.
const LOOK_AROUND: MouseButton = MouseButton::Right;

/// The key that does what the Walk button does. It is kept from the actions of the key table.
pub(crate) const WALK_KEY: KeyCode = KeyCode::KeyG;
/// The word's line, which also fits the low button of a low window.
const WORD_LINE_PX: f32 = 16.;

#[derive(Component)]
#[require(BesideTheTimeButtons)]
pub(super) struct WalkButton;

fn add_button(
    mut commands: Commands,
    rows: Query<Entity, Added<ClockButtonRow>>,
    theme: Res<UiTheme>,
) {
    for row in &rows {
        let word = (
            widgets::label(
                &theme,
                "Walk",
                UiTheme::HUD_SMALL_PX,
                UiFont::BodyMedium,
                UiTheme::PRIMARY_TEXT,
            ),
            LineHeight::Px(WORD_LINE_PX),
        );
        commands
            .spawn((
                ChildOf(row),
                HomeHud,
                widgets::icon_button(WalkButton, BUTTON_PX, word),
            ))
            .observe(|_: On<Activate>, mut trial: ResMut<Trial>| trial.toggle = true);
    }
}

#[derive(SystemParam)]
struct Access<'w, 's> {
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    settings: Option<Res<'w, gt_settings::Settings>>,
    windows: Query<'w, 's, &'static Window, With<PrimaryWindow>>,
    dialogs: Query<'w, 's, (), With<Dialog>>,
    covers: Query<'w, 's, (), With<crate::scene::HomeCover>>,
    game: Res<'w, HomeGame>,
    mode: Res<'w, HomeMode>,
    holds: ClockHolds<'w, 's>,
    world: Res<'w, WorldInput>,
    city: Option<Res<'w, super::art::city::NewCity>>,
    mouse: ResMut<'w, ButtonInput<MouseButton>>,
    look: Res<'w, HomeLook>,
    stone: Option<Res<'w, Stone>>,
    files: Option<Res<'w, stone::StoneFiles>>,
    cover: Res<'w, CoverMap>,
    beside_the_walk: WindowsForThePointer<'w, 's>,
}

/// The windows that stay open in a walk and need the pointer.
#[derive(SystemParam)]
struct WindowsForThePointer<'w, 's> {
    bench: BenchInView<'w, 's>,
    month: MonthInView<'w, 's>,
}

impl WindowsForThePointer<'_, '_> {
    fn one_is_in_view(&self) -> bool {
        self.bench.is_in_view() || self.month.is_in_view()
    }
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

    /// What a player reads who presses Walk while it is not `open`.
    fn refusal(&self) -> &'static str {
        if !city_ready(self.city.as_ref().map(Res::clone)) {
            "The city is still loading."
        } else if self.holds.hold(&self.game) == Some(ClockHold::ClosedMonth) {
            "This Month is over. Start a new one to walk."
        } else {
            CLOSE_FIRST
        }
    }
}

#[derive(SystemParam)]
struct Looking<'w> {
    motion: Res<'w, AccumulatedMouseMotion>,
    scroll: Res<'w, AccumulatedMouseScroll>,
    pixels: Res<'w, MouseScrollPixelsPerLine>,
    time: Res<'w, Time<Real>>,
    reduced: Option<Res<'w, ReduceMotion>>,
}

impl Looking<'_> {
    fn zoom(&self, eye: &mut eye::Eye, farthest_m: f32) {
        eye.zoom(self.scroll.to_lines(&self.pixels).delta.y, farthest_m);
    }

    fn come_back(&self, eye: &mut eye::Eye) {
        let reduced = self.reduced.as_ref().is_some_and(|motion| motion.on());
        eye.look_ahead_again(self.time.delta_secs(), reduced);
    }
}

fn keys_while_walking(bindings: &Bindings<Action>) -> String {
    let key = |action| match bindings.binding(action) {
        Binding::Key(KeyCode::ControlLeft) => "Left Ctrl".to_owned(),
        other => key_cap(other),
    };
    let [jump, crouch, crawl] = [Action::FootJump, Action::FootCrouch, Action::FootCrawl].map(key);
    let rolls = RollDirection::ALL
        .map(|way| key(roll_action(way)))
        .join(" ");
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    let rolls = format!("{rolls} roll · {} fall", key(Action::FootFall));
    #[cfg(not(all(feature = "walk-ragdoll", not(target_arch = "wasm32"))))]
    let rolls = format!("{rolls} roll");
    format!(
        "W A S D walk · Shift run · {jump} jump · {crouch} or {CROUCH_TOO_NAME} crouch · {crawl} crawl · \
         {rolls} · mouse turn · right button look around · wheel closer · G leave · Esc Menu"
    )
}

const CLOSE_FIRST: &str = "Close the open card or window first, then walk.";
const PREPARING: &str = "Preparing the walk…";
const CLICK_AGAIN: &str = "Click the street again to start.";
const NO_START_HERE: &str = "Nobody can start there. Click a clear street.";
const NOT_WALKED_YET: &str = "This part of the city cannot be walked yet.";

type CityView<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut OrbitCamera,
        &'static mut Transform,
        &'static mut OrbitControls,
    ),
>;
type Notice<'w, 's> = Query<'w, 's, &'static mut Text, With<HomeNotice>>;

fn choose_start(
    mut commands: Commands,
    mut trial: ResMut<Trial>,
    walk: Option<Res<OnFoot>>,
    keys: Res<ButtonInput<KeyCode>>,
    mut access: Access,
    mut cameras: CityView,
    mut notices: Notice,
) {
    let pressed = std::mem::take(&mut trial.toggle)
        || ((walk.is_some() || trial.mark.is_some() || access.world.keys)
            && keys.just_pressed(WALK_KEY));
    let elsewhere = *access.mode != HomeMode::Live;
    if let Some(person) = walk {
        if pressed && access.may_leave() || person.leave || elsewhere {
            leave(&mut commands, &person, &mut cameras);
            // A press of this very moment was meant for the walk, not for the city's orbit.
            access.mouse.clear_just_pressed(MouseButton::Right);
        }
        return;
    }
    let toggle = pressed && access.open();
    if pressed && !toggle && !elsewhere {
        show_in_notice(&mut notices, access.refusal());
    }
    if trial.mark.is_some() {
        if toggle || access.mouse.just_pressed(MouseButton::Right) || elsewhere {
            trial.disarm(&mut commands);
            return;
        }
    } else if toggle {
        trial.arm(&mut commands, &access, &mut notices);
    }
    trial.take_the_loaded_stone(&mut commands, &mut notices);
}

fn leave(commands: &mut Commands, person: &OnFoot, cameras: &mut CityView) {
    if let Ok((mut camera, mut transform, mut controls)) = cameras.single_mut() {
        camera.0 = person.saved.orbit;
        controls.grab_cursor = person.saved.grab_cursor;
        *transform = person.saved.transform;
    }
    commands.entity(person.figure).try_despawn();
    commands.remove_resource::<OnFoot>();
    commands.queue(stone::let_go_of_the_city);
}

impl Trial {
    fn arm(&mut self, commands: &mut Commands, access: &Access, notices: &mut Notice) {
        self.mark = Some(commands.spawn(start_mark()).id());
        if let Some(stone) = &access.stone {
            show_in_notice(notices, stone.point_words());
        } else {
            let root = access.look.table.root_height_m();
            self.loading = Some(stone::load(access.files.as_deref(), root));
            show_in_notice(notices, PREPARING);
        }
    }

    fn disarm(&mut self, commands: &mut Commands) {
        self.loading = None;
        self.asked = None;
        if let Some(mark) = self.mark.take() {
            commands.entity(mark).try_despawn();
        }
        commands.queue(stone::let_go_of_the_city);
    }

    /// Where the walk begins that the player asked for, once `sight` knows the stone on the ray of
    /// their click. Until then, and where nobody can start, the notice tells them.
    fn answer_the_click(
        &mut self,
        sight: impl FnOnce(Ray3d) -> Option<Option<Vec3>>,
        notices: &mut Notice,
    ) -> Option<Vec3> {
        let Some(feet) = sight(self.asked?) else {
            show_in_notice(notices, PREPARING);
            return None;
        };
        self.asked = None;
        if feet.is_none() {
            show_in_notice(notices, NO_START_HERE);
        }
        feet
    }

    fn take_the_loaded_stone(&mut self, commands: &mut Commands, notices: &mut Notice) {
        let Some(result) = self
            .loading
            .as_mut()
            .and_then(|task| block_on(poll_once(task)))
        else {
            return;
        };
        self.loading = None;
        match result {
            Ok(stone) => {
                show_in_notice(notices, stone.point_words());
                if matches!(&stone, Stone::City(ground) if ground.moving_lift) {
                    commands.insert_resource(underside::LiftAccess);
                }
                commands.insert_resource(stone);
            }
            Err(error) => {
                warn!("Walk on foot: {error}");
                show_in_notice(notices, &error.to_string());
                self.disarm(commands);
            }
        }
    }
}

fn start_mark() -> impl Bundle {
    (
        HomeScene,
        StartMark,
        StaysUnderF1,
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
    )
}

#[derive(Component)]
struct StartMark;

/// Without its words the player could not tell an armed start from none, and G would cancel it.
fn keep_the_words_of_the_mark_in_sight(
    mut commands: Commands,
    marks: Query<(), With<StartMark>>,
    rows: Query<(Entity, Has<StaysUnderF1>), With<NoticeRow>>,
) {
    for (row, stays) in &rows {
        match (marks.is_empty(), stays) {
            (false, false) => commands.entity(row).insert(StaysUnderF1),
            (true, true) => commands.entity(row).remove::<StaysUnderF1>(),
            _ => continue,
        };
    }
}

fn point(
    mut commands: Commands,
    mut trial: ResMut<Trial>,
    access: Access,
    mut marks: Query<(&mut Node, &mut Visibility), With<StartMark>>,
    mut cameras: Query<(
        &Camera,
        &GlobalTransform,
        &Transform,
        &OrbitCamera,
        &mut OrbitControls,
    )>,
    mut notices: Notice,
) {
    let Some(mark) = trial.mark else {
        return;
    };
    let Ok((mut node, mut shown)) = marks.get_mut(mark) else {
        return;
    };
    *shown = Visibility::Hidden;
    if !access.open() {
        // Whoever turned to something else shall not find themselves on foot after it.
        if trial.asked.take().is_some() {
            show_in_notice(&mut notices, CLICK_AGAIN);
        }
        return;
    }
    let Ok((camera, eye, transform, orbit, mut controls)) = cameras.single_mut() else {
        return;
    };
    let pointer = access
        .windows
        .single()
        .ok()
        .and_then(Window::cursor_position)
        .filter(|_| access.world.pointer)
        .and_then(|at| Some((at, camera.viewport_to_world(eye, at).ok()?)));
    let clicked = access.mouse.just_pressed(MouseButton::Left);
    if let Some((_, ray)) = pointer.filter(|_| clicked) {
        trial.asked = Some(ray);
    }
    let Some(stone) = access.stone.as_deref() else {
        return;
    };
    let rules = trial.rules;
    let (table, map) = (&access.look.table, access.cover.standing());
    if let Some((at, ray)) = pointer
        && stone.paving(ray, rules, table, map).is_some()
    {
        node.left = px(at.x - 11.);
        node.top = px(at.y - 11.);
        *shown = Visibility::Visible;
    }
    let sight = |ray| {
        stone
            .knows_the_sight(ray, &rules, table, map)
            .then(|| stone.paving(ray, rules, table, map))
    };
    if let Some(feet) = trial.answer_the_click(sight, &mut notices) {
        commands.entity(mark).despawn();
        trial.mark = None;
        let saved = SavedView {
            orbit: orbit.0,
            transform: *transform,
            // The rig frees the cursor even when its motion systems are held.
            grab_cursor: std::mem::take(&mut controls.grab_cursor),
        };
        begin_the_walk(&mut commands, feet, rules, saved);
    }
}

fn begin_the_walk(commands: &mut Commands, feet: Vec3, rules: WalkRules, saved: SavedView) {
    let yaw = rules.start_yaw_deg.to_radians();
    let figure = commands
        .spawn((HomeScene, Transform::default(), Visibility::default()))
        .id();
    commands.insert_resource(OnFoot {
        walker: Walker {
            feet,
            facing: yaw,
            ..default()
        },
        rules,
        saved,
        figure,
        eye: eye::Eye::behind(yaw),
        steering: Steering::default(),
        active: false,
        moving: false,
        leave: false,
    });
}

/// While somebody walks, their keys do nothing else in the city, whatever the player has put on them.
fn keep_the_walks_keys(mut actions: ResMut<Actions<Action>>, bindings: Res<Bindings<Action>>) {
    let is_taken = |key| {
        key == Binding::Key(CROUCH_TOO) || WALK_ACTIONS.iter().any(|&a| bindings.binding(a) == key)
    };
    actions.retain(|action| WALK_ACTIONS.contains(&action) || !is_taken(bindings.binding(action)));
}

fn read(
    walk: Option<ResMut<OnFoot>>,
    mut access: Access,
    actions: Res<Actions<Action>>,
    bindings: Res<Bindings<Action>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    looking: Looking,
    mut was_at_a_window: Local<bool>,
) {
    let Some(mut person) = walk else {
        return;
    };
    let walk = &mut *person;
    let was_steered = walk.active && !*was_at_a_window;
    walk.active = access.open();
    *was_at_a_window = access.beside_the_walk.one_is_in_view();
    walk.steering = Steering::default();
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    if !walk.active || *was_at_a_window {
        walk.walker.balance.climbing = default();
    }
    if !walk.active {
        walk.walker.halt();
        if !access.windows.single().is_ok_and(|win| win.focused) {
            for key in FIXED_KEYS {
                keys.reset(key);
            }
            for &action in WALK_ACTIONS {
                match bindings.binding(action) {
                    Binding::Key(key) => keys.reset(key),
                    Binding::Mouse(button) => access.mouse.reset(button),
                }
            }
        }
        return;
    }
    if *was_at_a_window {
        // As with every key let go: the body stops by itself, a jump lands and a roll ends.
        #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
        walk.walker.balance.read(false, false);
        walk.steering.holds_w = keys.pressed(walker::AHEAD);
        return;
    }
    walk.steering = steering(&keys);
    walk.steering.crouches |= actions.pressed(Action::FootCrouch);
    walk.steering.crawls = actions.pressed(Action::FootCrawl);
    // A press in the picture that starts the walk or ends a menu belonged to what was there before.
    let pressed = |action| was_steered && actions.just_pressed(action);
    walk.steering.jumps = pressed(Action::FootJump);
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    {
        let automatic = climb_mode::automatic(access.settings.as_deref());
        // S must still release a grip while W and Jump are held together.
        if automatic && hanging(walk) && keys.pressed(walker::BACK) {
            walk.steering.forward = -1.;
        }
        walk.walker.balance.climbing.read(
            automatic,
            walk.steering.jumps,
            actions.pressed(Action::FootJump),
        );
    }
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    walk.walker
        .balance
        .read(pressed(Action::FootFall), actions.pressed(Action::FootFall));
    walk.steering.rolls = RollDirection::ALL
        .into_iter()
        .find(|&way| pressed(roll_action(way)));
    walk.steering.roll_keys = RollDirection::ALL.map(|way| KeyState {
        held: actions.pressed(roll_action(way)),
        released: actions.just_released(roll_action(way)),
    });
    let delta = if was_steered {
        looking.motion.delta
    } else {
        Vec2::ZERO
    };
    let farthest_m = walk.rules.scale.real(walk.saved.orbit.max_distance);
    looking.zoom(&mut walk.eye, farthest_m);
    if access.mouse.pressed(LOOK_AROUND) {
        walk.eye.look_aside(delta);
    } else {
        looking.come_back(&mut walk.eye);
        walk.eye.turn(delta);
    }
}

/// The stone, and the leaves of the great gate while they let no body through. The stone knows only
/// their frame.
struct AsTheGateStands<'a> {
    stone: &'a Stone,
    is_open: bool,
    root: Vec3,
}

impl AsTheGateStands<'_> {
    /// The share of a level way that the leaves leave.
    fn share_of(&self, feet: Vec3, along: Vec2, body: BodySize) -> f32 {
        if self.is_open {
            return 1.;
        }
        let from = feet - self.root;
        let to = from + Vec3::new(along.x, 0., along.y);
        gate::way_before_the_leaves(from, to, body.radius_m)
    }
}

impl Footing for AsTheGateStands<'_> {
    fn step(&self, feet: Vec3, along: Vec2, body: BodySize, limits: StepLimits) -> Stepped {
        // Along the leaves the walker still gets on.
        let share = self.share_of(feet, along, body);
        let possible = Vec2::new(along.x, along.y * share);
        let landed = self.stone.step(feet, possible, body, limits);
        Stepped {
            blocked: landed.blocked || share < 1.,
            ..landed
        }
    }

    fn step_in_air(
        &self,
        feet: Vec3,
        velocity: Vec3,
        gravity: f32,
        seconds: f32,
        body: BodySize,
        limits: StepLimits,
    ) -> Option<Flown> {
        let share = self.share_of(feet, velocity.xz() * seconds, body);
        let possible = Vec3::new(velocity.x, velocity.y, velocity.z * share);
        let flown = self
            .stone
            .step_in_air(feet, possible, gravity, seconds, body, limits)?;
        Some(Flown {
            met_wall: flown.met_wall || share < 1.,
            ..flown
        })
    }

    fn is_clear(&self, feet: Vec3, body: BodySize) -> bool {
        self.stone.is_clear(feet, body)
    }

    fn is_in_deep_water(&self, feet: Vec3, limits: StepLimits) -> bool {
        self.stone.is_in_deep_water(feet, limits)
    }

    fn climbing_stone(&self) -> Option<&Stone> {
        Some(self.stone)
    }

    fn free_for_climb(&self, from: Vec3, to: Vec3, body: BodySize, check: ClimbCheck) -> bool {
        self.share_of(from, (to - from).xz(), body) == 1.
            && self.stone.free_for_climb(from, to, body, check)
    }
}

fn step(
    mut person: ResMut<OnFoot>,
    (stone, people, moving): (Res<Stone>, People, Res<MovingSolids>),
    house: Res<rooms::House>,
    look: Res<HomeLook>,
    time: Res<Time<Real>>,
    mut notices: Notice,
    mut was_lost_ahead: Local<bool>,
) {
    let walk = &mut *person;
    if !walk.active {
        walk.moving = false;
        *was_lost_ahead = false;
        return;
    }
    let seconds = time.delta_secs();
    let gate_is_open = house.lets_a_body_through();
    let allowed = stone.velocities(walk.walker.feet, gate_is_open, &walk.rules);
    let solid = AsTheGateStands {
        stone: &stone,
        is_open: gate_is_open,
        root: Vec3::Y * look.table.root_height_m(),
    };
    let solid = moving.around(walk.walker.feet, &solid);
    walk.go_along(&solid);
    let mut among_people = AmongPeople::near(walk.walker.feet, &people, &solid, &walk.rules);
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    if ragdoll::takes_over(walk, &among_people, seconds.min(0.25)) {
        return;
    }
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    let before_step = walk.walker;
    let planning =
        walk.steering.jumps || matches!(walk.walker.posture, walker::Posture::Climbing(_));
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    let planning = planning
        || (walk.walker.balance.climbing.held()
            && walk.steering.forward > 0.
            && walk.walker.posture == walker::Posture::Standing);
    if walk.walker.has_climb && planning {
        among_people.include_climb_route(walk.walker.feet, &people, &walk.rules);
    }
    walk.walker.follow_keys(
        walk.steering,
        walk.eye.way_yaw(),
        &among_people,
        &walk.rules,
    );
    let way = walk.walker.pace(
        walk.steering,
        walk.eye.way_yaw(),
        allowed,
        &walk.rules,
        seconds,
    );
    let before = walk.walker.walked_m;
    if walk.eye.arm_m == 0. {
        // Out of its own eyes the body turns with them and not with its way.
        let yaw = walk.eye.way_yaw();
        walk.walker.go(&among_people, way, &walk.rules, seconds);
        walk.walker
            .follow_the_eyes(yaw, &among_people, &walk.rules, seconds);
    } else {
        walk.walker.step(&among_people, way, &walk.rules, seconds);
    }
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    ragdoll::react(walk, before_step, &among_people, seconds);
    walk.walker.settle(seconds);
    walk.moving = walk.walker.walked_m > before;
    // Asked a body's width ahead: right at the stop the feet still creep now and then.
    let is_lost_ahead = stone.is_lost_ahead(walk.walker.feet, way, walk.walker.reach(&walk.rules));
    if is_lost_ahead && !*was_lost_ahead {
        show_in_notice(&mut notices, NOT_WALKED_YET);
    }
    *was_lost_ahead = is_lost_ahead;
}

fn forget_where_boxes_stood(mut moving: ResMut<MovingSolids>) {
    moving.settle();
}

fn pose(walk: Res<OnFoot>, mut figures: Query<&mut Transform>) {
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    if walk.walker.balance.down() {
        return;
    }
    if let Ok(mut root) = figures.get_mut(walk.figure) {
        let Walker { facing, slope, .. } = walk.walker;
        let feet = walk.walker.shown_feet(&walk.rules);
        *root = figure_place(feet, facing, slope, walk.rules.scale.metres(1.));
    }
}

/// Where the figure stands or lies. The models look the other way than the walk's yaw does.
fn figure_place(feet: Vec3, facing: f32, slope: Slope, scale: f32) -> Transform {
    let turn = Quat::from_rotation_y(facing + std::f32::consts::PI);
    Transform::from_translation(feet + Vec3::Y * slope.lift)
        .with_rotation(turn * Quat::from_rotation_x(-slope.pitch))
        .with_scale(Vec3::splat(scale))
}

/// Between the city's view and the walk's lies a cut. The camera's own reset waits while the walk
/// holds the camera.
fn forget_the_other_view(mut cameras: Query<&mut TemporalAntiAliasing>) {
    for mut taa in &mut cameras {
        taa.reset = true;
    }
}

/// The mouse turns the walker, but before an open window it is the player's to press buttons with.
fn lock_pointer(
    walk: Res<OnFoot>,
    beside_the_walk: WindowsForThePointer,
    mut cursors: Query<&mut CursorOptions, With<PrimaryWindow>>,
) {
    let locked = walk.active && !beside_the_walk.one_is_in_view();
    for mut cursor in &mut cursors {
        cursor.grab_mode = if locked {
            CursorGrabMode::Locked
        } else {
            CursorGrabMode::None
        };
        cursor.visible = !locked;
    }
}

fn exit(
    mut commands: Commands,
    state: Res<State<AppState>>,
    mut trial: ResMut<Trial>,
    walk: Option<Res<OnFoot>>,
    mut cursors: Query<&mut CursorOptions, With<PrimaryWindow>>,
) {
    trial.disarm(&mut commands);
    trial.toggle = false;
    if let Some(person) = walk {
        if *state.get() == AppState::Match {
            commands.insert_resource(super::travel::HomeView(person.saved.orbit));
        }
        commands.remove_resource::<OnFoot>();
        for mut cursor in &mut cursors {
            cursor.grab_mode = CursorGrabMode::None;
            cursor.visible = true;
        }
    }
}

#[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
fn hanging(walk: &OnFoot) -> bool {
    grip_of(walk).is_some()
}

#[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
fn grip_of(walk: &OnFoot) -> Option<climb::Climb> {
    match walk.walker.posture {
        walker::Posture::Climbing(climb) => Some(climb).filter(climb::Climb::hanging),
        _ => None,
    }
}

#[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
fn keys_while_hanging(grip: &climb::Climb, automatic: bool, jump: &str) -> String {
    let (pulls, kicks) = match (automatic, grip.only_w_pulls()) {
        (true, false) => (format!("W or {jump}"), String::new()),
        (true, true) => ("W".to_owned(), String::new()),
        (false, _) => ("W".to_owned(), format!(" · {jump} kick away")),
    };
    format!("Hanging · {pulls} pull up · S let go{kicks} · G leave · Esc Menu")
}

#[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
fn grip_changed(walk: Option<Res<OnFoot>>, mut before: Local<bool>) -> bool {
    let now = walk.as_deref().is_some_and(hanging);
    std::mem::replace(&mut *before, now) != now
}

/// The line in the corner that names the city's keys names the walk's while somebody walks.
fn name_the_keys(
    walk: Option<Res<OnFoot>>,
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))] settings: Option<
        Res<gt_settings::Settings>,
    >,
    bindings: Res<Bindings<Action>>,
    hints: Query<&Children, With<LiveHint>>,
    mut texts: Query<&mut Text>,
) {
    let words = match walk {
        #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
        Some(walk) if let Some(grip) = grip_of(&walk) => {
            let jump = key_cap(bindings.binding(Action::FootJump));
            keys_while_hanging(&grip, climb_mode::automatic(settings.as_deref()), &jump)
        }
        Some(_) => keys_while_walking(&bindings),
        None => LIVE_TO_BATTLE.to_owned(),
    };
    for children in &hints {
        for &child in children {
            if let Ok(mut line) = texts.get_mut(child) {
                line.set_if_neq(Text::new(words.as_str()));
            }
        }
    }
}
