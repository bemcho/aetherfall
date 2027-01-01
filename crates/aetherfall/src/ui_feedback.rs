use std::{
    collections::{HashMap, HashSet},
    mem,
    time::Duration,
};

use bevy::{
    audio::{AudioPlayer, AudioSource, PlaybackSettings},
    curve::CubicSegment,
    ecs::system::SystemParam,
    input::{ButtonState as KeyState, keyboard::KeyboardInput},
    input_focus::{FocusedInput, InputFocus, InputFocusVisible},
    picking::{Pickable, hover::Hovered},
    prelude::*,
    ui::{InteractionDisabled, Pressed},
    ui_widgets::{Activate, Button},
};
use gt_settings::{
    BaseVolume, Dialog, DialogStyle, Hoverable, MenuMove, Settings, SettingsOpen, VolumeChannel,
    WidgetMoved, WidgetSystems,
};

use crate::{
    Flags,
    ui_theme::{
        ButtonLook, ButtonState, CARD_LIFT_PX, DISABLED_TEXT, FOCUS_RING, FOCUS_RING_OFFSET_PX,
        FOCUS_RING_PX, LIFT_PX, MOTION_QUICK, PRESS_SINK_PX, card_spec, ease_out, surface,
    },
};

pub const UI: &str = "ui";
pub const UI_CUE_GAP: Duration = Duration::from_millis(45);

/// An enabled element that accepts pointer or keyboard actions can request feedback.
#[derive(Component, Default)]
#[require(Hovered)]
pub struct Interactive;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiCue {
    Hover,
    Focus,
    Press,
}

/// An admitted cue, including when playback is muted.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct UiCueEvent {
    pub cue: UiCue,
    pub element: Entity,
}

#[derive(Message, Clone, Copy)]
pub(crate) struct UiCueRequest {
    pub cue: UiCue,
    pub element: Entity,
}

#[derive(Resource, Default)]
pub(crate) struct FrameModal {
    top: Option<Entity>,
    scope: HashSet<Entity>,
    settings_open: bool,
    template_controls: HashMap<Entity, ControlEligibility>,
}

#[derive(Resource, Default)]
struct DialogSpaceActivation(Option<Entity>);

type Dialogs<'w, 's> = Query<'w, 's, (Entity, &'static DialogStyle), With<Dialog>>;
type InteractiveControls<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        Has<InteractionDisabled>,
        Option<&'static Hoverable>,
        Has<Dialog>,
    ),
    With<Interactive>,
>;

#[derive(Clone, Copy)]
struct ControlEligibility {
    enabled: bool,
    dialog: bool,
}

impl ControlEligibility {
    fn read((_, disabled, hoverable, dialog): (Entity, bool, Option<&Hoverable>, bool)) -> Self {
        Self {
            enabled: !disabled && hoverable.is_none_or(|hoverable| hoverable.live),
            dialog,
        }
    }
}

impl FrameModal {
    fn allows_game_input(&self, element: Entity) -> bool {
        !self.settings_open && (self.top.is_none() || self.scope.contains(&element))
    }
}

pub(crate) fn settings_closed_at_frame_start(frame: Res<FrameModal>) -> bool {
    // Closing Settings in Update must keep that frame's inputs with the screen.
    !frame.settings_open
}

fn top_dialog(dialogs: &Dialogs) -> Option<Entity> {
    dialogs
        .iter()
        .max_by_key(|(_, style)| style.z)
        .map(|(entity, _)| entity)
}

fn snapshot_modal(
    mut frame: ResMut<FrameModal>,
    mut space: ResMut<DialogSpaceActivation>,
    dialogs: Dialogs,
    children: Query<&Children>,
    settings: Option<Res<SettingsOpen>>,
) {
    space.0 = None;
    frame.top = top_dialog(&dialogs);
    frame.scope.clear();
    if let Some(top) = frame.top {
        frame.scope.insert(top);
        frame.scope.extend(children.iter_descendants(top));
    }
    frame.settings_open = settings.is_some();
}

fn snapshot_template_controls(mut frame: ResMut<FrameModal>, controls: InteractiveControls) {
    // Applying a template action can disable or despawn the widget that accepted it.
    frame.template_controls.clear();
    frame.template_controls.extend(
        controls
            .iter()
            .map(|control| (control.0, ControlEligibility::read(control))),
    );
}

/// Request feedback when an input is accepted. Put input systems in `Detect`.
#[derive(SystemParam)]
pub struct Cues<'w, 's> {
    requests: MessageWriter<'w, UiCueRequest>,
    controls: InteractiveControls<'w, 's>,
    parents: Query<'w, 's, &'static ChildOf>,
    dialogs: Dialogs<'w, 's>,
    settings: Option<Res<'w, SettingsOpen>>,
    frame: Res<'w, FrameModal>,
}

impl Cues<'_, '_> {
    pub fn hover(&mut self, element: Entity) {
        self.live(UiCue::Hover, element);
    }

    pub fn focus(&mut self, element: Entity) {
        if !self.dialogs.contains(element) {
            self.live(UiCue::Focus, element);
        }
    }

    pub fn press(&mut self, element: Entity) {
        self.press_with_dialog_space(element, false);
    }

    fn press_with_dialog_space(&mut self, element: Entity, dialog_space: bool) {
        // The accepted action may change which dialog is open or detach its own button.
        if self.frame.allows_game_input(element)
            && self.controls.get(element).is_ok_and(|control| {
                let eligibility = ControlEligibility::read(control);
                eligibility.enabled && (!eligibility.dialog || dialog_space)
            })
        {
            self.requests.write(UiCueRequest {
                cue: UiCue::Press,
                element,
            });
        }
    }

    fn live(&mut self, cue: UiCue, element: Entity) {
        if self.settings.is_none()
            && self
                .controls
                .get(element)
                .is_ok_and(|control| ControlEligibility::read(control).enabled)
            && top_dialog(&self.dialogs).is_none_or(|top| {
                element == top
                    || self
                        .parents
                        .iter_ancestors(element)
                        .any(|parent| parent == top)
            })
        {
            self.requests.write(UiCueRequest { cue, element });
        }
    }
}

#[derive(Default)]
pub struct CueGate {
    last: Option<Duration>,
}

impl CueGate {
    pub fn admit(&mut self, cue: UiCue, now: Duration) -> bool {
        if cue == UiCue::Press
            || self
                .last
                .is_none_or(|last| now.saturating_sub(last) >= UI_CUE_GAP)
        {
            self.last = Some(now);
            return true;
        }
        false
    }
}

/// Tracks entries for controls whose hit test supplies the hovered entity.
#[derive(Default)]
pub struct Entered {
    now: Option<Entity>,
}

impl Entered {
    pub fn update(&mut self, hit: Option<Entity>) -> Option<Entity> {
        if mem::replace(&mut self.now, hit) == hit {
            return None;
        }
        hit
    }
}

type ChangedHover<'w, 's> =
    Query<'w, 's, (Entity, &'static Hovered), (With<Interactive>, Changed<Hovered>)>;

fn hover_source(buttons: ChangedHover, mut cues: Cues) {
    for (entity, hovered) in &buttons {
        if hovered.get() {
            cues.hover(entity);
        }
    }
}

fn focus_source(
    focus: Option<Res<InputFocus>>,
    visible: Option<Res<InputFocusVisible>>,
    mut previous: Local<Option<Entity>>,
    mut cues: Cues,
) {
    let target = focus.and_then(|focus| focus.get());
    if mem::replace(&mut *previous, target) != target
        && visible.is_some_and(|visible| visible.0)
        && let Some(element) = target
    {
        cues.focus(element);
    }
}

fn track_dialog_space(
    key: On<FocusedInput<KeyboardInput>>,
    buttons: Query<Has<InteractionDisabled>, (With<Button>, With<Dialog>)>,
    mut space: ResMut<DialogSpaceActivation>,
) {
    // The template handles Enter and NumpadEnter. Bevy queues Activate during
    // focused input dispatch, so record Space before its source is lost.
    if key.input.key_code == KeyCode::Space
        && key.input.state == KeyState::Pressed
        && !key.input.repeat
        && buttons
            .get(key.focused_entity)
            .is_ok_and(|disabled| !disabled)
    {
        space.0 = Some(key.focused_entity);
    }
}

fn press_source(activate: On<Activate>, mut cues: Cues, mut space: ResMut<DialogSpaceActivation>) {
    let dialog_space = space.0 == Some(activate.entity);
    if dialog_space {
        space.0 = None;
    }
    cues.press_with_dialog_space(activate.entity, dialog_space);
}

fn template_source(
    mut moves: MessageReader<WidgetMoved>,
    mut requests: MessageWriter<UiCueRequest>,
    frame: Res<FrameModal>,
) {
    for &WidgetMoved { widget, kind } in moves.read() {
        // Interactive owns pointer entry. A dialog root still delegates its menu
        // actions to the template, including a confirm that despawns that root.
        if let Some(control) = frame.template_controls.get(&widget) {
            let allowed = control.enabled
                && match (kind, control.dialog) {
                    (MenuMove::Hover, _) => false,
                    (_, true) => frame.allows_game_input(widget),
                    (_, false) => frame.settings_open,
                };
            if !allowed {
                continue;
            }
        }
        let cue = match kind {
            MenuMove::Hover => UiCue::Hover,
            MenuMove::Step | MenuMove::Tab | MenuMove::Back => UiCue::Focus,
            MenuMove::Confirm => UiCue::Press,
        };
        requests.write(UiCueRequest {
            cue,
            element: widget,
        });
    }
}

fn arbitrate_cues(
    mut requests: MessageReader<UiCueRequest>,
    mut admitted: MessageWriter<UiCueEvent>,
    mut gate: Local<CueGate>,
    time: Res<Time<Real>>,
) {
    let now = time.elapsed();
    for &UiCueRequest { cue, element } in requests.read() {
        if gate.admit(cue, now) {
            admitted.write(UiCueEvent { cue, element });
        }
    }
}

#[derive(Resource)]
struct UiClips {
    tick: Handle<AudioSource>,
    confirm: Handle<AudioSource>,
}

#[derive(Component)]
struct UiTick;

#[derive(Component)]
struct UiConfirm;

fn prepare_clips(mut commands: Commands, mut sources: ResMut<Assets<AudioSource>>) {
    commands.insert_resource(UiClips {
        tick: sources.add(AudioSource {
            bytes: gt_synth::menu_tick(),
        }),
        confirm: sources.add(AudioSource {
            bytes: gt_synth::menu_confirm(),
        }),
    });
}

fn play_cues(
    mut cues: MessageReader<UiCueEvent>,
    settings: Res<Settings>,
    clips: Res<UiClips>,
    ticks: Query<Entity, With<UiTick>>,
    mut commands: Commands,
) {
    let mut clip = None;
    for event in cues.read() {
        if clip != Some(UiCue::Press) {
            clip = Some(event.cue);
        }
    }
    let Some(cue) = clip else { return };
    if settings.gain(UI) <= 0.0 {
        return;
    }
    for tick in &ticks {
        commands.entity(tick).despawn();
    }
    let confirm = cue == UiCue::Press;
    let source = if confirm { &clips.confirm } else { &clips.tick };
    let mut player = commands.spawn((
        AudioPlayer(source.clone()),
        PlaybackSettings::DESPAWN,
        VolumeChannel(UI.into()),
        BaseVolume::default(),
    ));
    if confirm {
        player.insert(UiConfirm);
    } else {
        player.insert(UiTick);
    }
}

pub use gt_settings::ReduceMotion;

#[derive(Component)]
#[require(Tween)]
pub struct Lift {
    pub rest_px: f32,
}

/// Direct child that carries the skin and moves with `Lift`. Size it to the
/// hit target and give any decorative descendants `Pickable::IGNORE` too.
#[derive(Component)]
#[require(Node, Pickable = Pickable::IGNORE)]
pub struct LiftVisual;

impl Default for Lift {
    fn default() -> Self {
        Self { rest_px: LIFT_PX }
    }
}

impl Lift {
    pub fn card() -> Self {
        Self {
            rest_px: CARD_LIFT_PX,
        }
    }
}

#[derive(Component, Clone, Copy, PartialEq, Eq)]
#[require(AppliedSkin)]
pub enum Skin {
    Button(ButtonLook),
    Card { chosen: bool },
}

#[derive(Component, Default)]
struct AppliedSkin(Option<(Entity, Skin, ButtonState)>);

#[derive(Component)]
struct EnabledTextColor(Color);

#[derive(Component, Default)]
pub struct Tween {
    from: f32,
    target: f32,
    started: f64,
    duration: Duration,
    ease: Option<CubicSegment<Vec2>>,
}

impl Tween {
    pub fn to(&mut self, target: f32, now_s: f64, duration: Duration) {
        self.from = self.sample(now_s);
        self.target = target;
        self.started = now_s;
        self.duration = duration;
        self.ease = Some(ease_out());
    }

    pub fn sample(&self, now_s: f64) -> f32 {
        let Some(ease) = &self.ease else {
            return self.target;
        };
        if self.duration.is_zero() {
            return self.target;
        }
        let progress = ((now_s - self.started) / self.duration.as_secs_f64()) as f32;
        if progress <= 0.0 {
            self.from
        } else if progress >= 1.0 {
            self.target
        } else {
            self.from + (self.target - self.from) * ease.ease(progress)
        }
    }

    fn snap(&mut self, target: f32) {
        self.target = target;
        self.duration = Duration::ZERO;
        self.ease = None;
    }
}

type InteractionState = (
    Has<InteractionDisabled>,
    Has<Pressed>,
    Option<&'static Hovered>,
);
type Lifts<'w, 's> = Query<
    'w,
    's,
    (
        &'static Lift,
        &'static mut Tween,
        Option<&'static Skin>,
        InteractionState,
    ),
    With<Interactive>,
>;
type Skins<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Skin,
        &'static mut AppliedSkin,
        InteractionState,
    ),
    With<Interactive>,
>;

fn button_state((disabled, pressed, hovered): (bool, bool, Option<&Hovered>)) -> ButtonState {
    if disabled {
        ButtonState::Disabled
    } else if pressed {
        ButtonState::Pressed
    } else if hovered.is_some_and(Hovered::get) {
        ButtonState::Hover
    } else {
        ButtonState::Rest
    }
}

fn animate_lift(
    mut lifts: Lifts,
    mut visuals: Query<(&ChildOf, &mut UiTransform), With<LiftVisual>>,
    time: Res<Time<Real>>,
    reduced: Res<ReduceMotion>,
) {
    let now = time.elapsed_secs_f64();
    for (parent, mut transform) in &mut visuals {
        let Ok((lift, mut tween, skin, interaction)) = lifts.get_mut(parent.parent()) else {
            continue;
        };
        let state = button_state(interaction);
        let stays_in = matches!(skin, Some(Skin::Button(look)) if look.stays_in());
        let target = match state {
            _ if stays_in => PRESS_SINK_PX,
            ButtonState::Disabled | ButtonState::Rest => 0.0,
            ButtonState::Pressed => PRESS_SINK_PX,
            ButtonState::Hover => -lift.rest_px,
        };
        if state == ButtonState::Disabled || reduced.on() {
            tween.snap(target);
        } else if target != tween.target {
            tween.to(target, now, MOTION_QUICK);
        }
        let y = Val::Px(tween.sample(now));
        if transform.translation.y != y {
            transform.translation.y = y;
        }
    }
}

fn apply_skin(
    mut skins: Skins,
    children: Query<&Children>,
    visuals: Query<(), With<LiftVisual>>,
    mut nodes: Query<&mut Node>,
    mut labels: Query<(&mut TextColor, Option<&EnabledTextColor>)>,
    mut commands: Commands,
) {
    for (entity, &skin, mut applied, interaction) in &mut skins {
        let target = children
            .get(entity)
            .ok()
            .and_then(|children| children.iter().find(|&child| visuals.contains(child)))
            .unwrap_or(entity);
        let state = button_state(interaction);
        if applied.0 == Some((target, skin, state)) {
            continue;
        }
        let Ok(mut node) = nodes.get_mut(target) else {
            continue;
        };
        let was_disabled = applied
            .0
            .is_some_and(|(_, _, state)| state == ButtonState::Disabled);
        applied.0 = Some((target, skin, state));
        let bundle = match skin {
            Skin::Button(look) => look.components(state, &mut node),
            Skin::Card { chosen } => {
                let hover = matches!(state, ButtonState::Hover | ButtonState::Pressed);
                surface(&card_spec(hover, chosen), &mut node)
            }
        };
        let radius = node.border_radius;
        if target != entity
            && let Ok(mut parent_node) = nodes.get_mut(entity)
            && parent_node.border_radius != radius
        {
            parent_node.border_radius = radius;
        }
        commands.entity(target).insert(bundle);

        let disabled = state == ButtonState::Disabled;
        if disabled != was_disabled {
            for label in std::iter::once(entity).chain(children.iter_descendants(entity)) {
                let Ok((mut color, saved)) = labels.get_mut(label) else {
                    continue;
                };
                if disabled {
                    if saved.is_none() {
                        commands.entity(label).insert(EnabledTextColor(color.0));
                    }
                    color.0 = DISABLED_TEXT;
                } else if let Some(saved) = saved {
                    color.0 = saved.0;
                    commands.entity(label).remove::<EnabledTextColor>();
                }
            }
        }
    }
}

fn focus_ring(
    focus: Option<Res<InputFocus>>,
    visible: Option<Res<InputFocusVisible>>,
    controls: InteractiveControls,
    nodes: Query<(), With<Node>>,
    mut ring: Local<Option<Entity>>,
    mut commands: Commands,
) {
    let target = focus.and_then(|focus| focus.get()).filter(|&entity| {
        visible.is_some_and(|visible| visible.0)
            && controls
                .get(entity)
                .is_ok_and(|control| ControlEligibility::read(control).enabled)
            && nodes.contains(entity)
    });
    if *ring == target {
        return;
    }
    if let Some(previous) = mem::replace(&mut *ring, target) {
        commands.entity(previous).try_remove::<Outline>();
    }
    if let Some(entity) = target {
        commands.entity(entity).insert(Outline::new(
            Val::Px(FOCUS_RING_PX),
            Val::Px(FOCUS_RING_OFFSET_PX),
            FOCUS_RING,
        ));
    }
}

#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UiFeedbackSystems {
    Detect,
    Arbitrate,
    Play,
    Animate,
}

pub fn add_ui_feedback(app: &mut App, flags: &Flags) {
    use UiFeedbackSystems::{Animate, Arbitrate, Detect, Play};

    let forced = flags.reduce_motion;
    if forced {
        info!("ui_feedback: reduce motion forced on");
    }
    if app.world().resource::<ReduceMotion>().forced != forced {
        app.world_mut().resource_mut::<ReduceMotion>().forced = forced;
    }
    app.init_resource::<FrameModal>()
        .init_resource::<DialogSpaceActivation>()
        .add_message::<UiCueRequest>()
        .add_message::<UiCueEvent>()
        .configure_sets(Update, (Detect, Arbitrate, Play, Animate).chain())
        .add_systems(First, snapshot_modal)
        .add_systems(
            Update,
            (
                (hover_source, focus_source).chain().in_set(Detect),
                snapshot_template_controls.before(WidgetSystems::Moved),
                template_source.in_set(Detect).after(WidgetSystems::Moved),
                arbitrate_cues.in_set(Arbitrate),
                (animate_lift, apply_skin, focus_ring).in_set(Animate),
            ),
        )
        .add_observer(track_dialog_space)
        .add_observer(press_source);
    if !flags.no_sound && app.world().contains_resource::<Assets<AudioSource>>() {
        app.add_systems(Startup, prepare_clips)
            .add_systems(Update, play_cues.in_set(Play));
    }
}

#[cfg(test)]
pub(crate) mod fixtures {
    use std::{mem, time::Duration};

    use bevy::{
        audio::{AudioPlayer, AudioSource},
        camera::NormalizedRenderTarget,
        input::ButtonState,
        input_focus::{
            FocusCause, InputDispatchPlugin, InputFocus, InputFocusPlugin, InputFocusVisible,
        },
        picking::{
            backend::HitData,
            events::{Pointer, PointerClick, PointerMove, PointerPress, PointerRelease},
            hover::{HoverMap, update_is_hovered},
            pointer::{Location, PointerButton, PointerId},
        },
        prelude::*,
        time::TimeUpdateStrategy,
        ui::InteractionDisabled,
        ui_widgets::{Button, ButtonPlugin},
        window::PrimaryWindow,
    };
    use gt_settings::{Dialog, DialogStyle, VolumeChannel};

    use super::{Interactive, Lift, LiftVisual, UiCueEvent};
    use crate::tests::{Scratch, game_app_with, key};

    #[derive(Resource, Default)]
    struct CueLog(Vec<UiCueEvent>);

    #[derive(Resource, Default)]
    struct PointerEvents(Vec<PointerAction>);

    enum PointerAction {
        Move(Entity),
        Press(Entity),
        Click(Entity),
        Release(Entity),
    }

    fn log_cues(mut log: ResMut<CueLog>, mut events: MessageReader<UiCueEvent>) {
        log.0.extend(events.read().copied());
    }

    fn hit() -> HitData {
        HitData::new(Entity::PLACEHOLDER, 0.0, None, None)
    }

    fn pointer_events(mut events: ResMut<PointerEvents>, mut commands: Commands) {
        for action in events.0.drain(..) {
            let pointer = Pointer::new(
                PointerId::Mouse,
                Location {
                    target: NormalizedRenderTarget::None {
                        width: 0,
                        height: 0,
                    },
                    position: Vec2::ZERO,
                },
            );
            let button = PointerButton::Primary;
            match action {
                PointerAction::Move(entity) => commands.trigger(PointerMove {
                    entity,
                    pointer,
                    hit: hit(),
                    delta: Vec2::X,
                }),
                PointerAction::Press(entity) => commands.trigger(PointerPress {
                    entity,
                    pointer,
                    button,
                    hit: hit(),
                    count: 1,
                }),
                PointerAction::Click(entity) => commands.trigger(PointerClick {
                    entity,
                    pointer,
                    button,
                    hit: hit(),
                    duration: Duration::ZERO,
                    count: 1,
                }),
                PointerAction::Release(entity) => commands.trigger(PointerRelease {
                    entity,
                    pointer,
                    button,
                    hit: hit(),
                }),
            }
        }
    }

    pub(crate) fn ui_app(scratch: &Scratch, flags: &[&str], playback: bool) -> App {
        ui_app_with(scratch, flags, playback, |_| {})
    }

    pub(crate) fn ui_app_with(
        scratch: &Scratch,
        flags: &[&str],
        playback: bool,
        prepare: impl FnOnce(&mut App),
    ) -> App {
        let mut app = game_app_with(scratch, flags, |app| {
            if playback {
                app.init_asset::<AudioSource>();
            }
            prepare(app);
        });
        app.add_plugins((ButtonPlugin, InputFocusPlugin, InputDispatchPlugin))
            .init_resource::<HoverMap>()
            .init_resource::<PointerEvents>()
            .init_resource::<CueLog>()
            .add_systems(PreUpdate, (update_is_hovered, pointer_events).chain())
            .add_systems(Last, log_cues);
        app.world_mut().spawn((Window::default(), PrimaryWindow));
        step(&mut app, 0);
        step(&mut app, 0);
        app
    }

    pub(crate) fn step(app: &mut App, ms: u64) {
        let delta = Duration::from_millis(ms);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(delta));
        app.update();
        assert_eq!(app.world().resource::<Time<Real>>().delta(), delta);
    }

    pub(crate) fn button(app: &mut App, x: f32) -> Entity {
        let entity = app
            .world_mut()
            .spawn((
                Button,
                Interactive,
                Lift::default(),
                Node {
                    width: Val::Px(80.0),
                    height: Val::Px(24.0),
                    column_gap: Val::Px(8.0),
                    left: Val::Px(x),
                    ..default()
                },
                UiTransform::IDENTITY,
            ))
            .id();
        app.world_mut().spawn((
            LiftVisual,
            Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
            ChildOf(entity),
        ));
        entity
    }

    pub(crate) fn disabled(app: &mut App, entity: Entity) {
        app.world_mut()
            .entity_mut(entity)
            .insert(InteractionDisabled);
    }

    pub(crate) fn dialog(app: &mut App, z: i32) -> Entity {
        let entity = app
            .world_mut()
            .spawn((Dialog::default(), DialogStyle { z, ..default() }))
            .id();
        step(app, 6);
        entity
    }

    pub(crate) fn in_dialog(app: &mut App, root: Entity) -> Entity {
        let entity = button(app, 0.0);
        app.world_mut().entity_mut(entity).insert(ChildOf(root));
        entity
    }

    pub(crate) fn notice(app: &mut App) {
        app.world_mut().spawn(gt_hud::Notice::default());
    }

    fn set_hit(app: &mut App, entity: Option<Entity>) {
        let mut map = app.world_mut().resource_mut::<HoverMap>();
        map.clear();
        if let Some(entity) = entity {
            map.entry(PointerId::Mouse)
                .or_default()
                .insert(entity, hit());
        }
    }

    pub(crate) fn rest_on(app: &mut App, entity: Option<Entity>) {
        set_hit(app, entity);
        step(app, 6);
    }

    fn queue_pointer(app: &mut App, action: PointerAction) {
        app.world_mut()
            .resource_mut::<PointerEvents>()
            .0
            .push(action);
    }

    pub(crate) fn move_onto(app: &mut App, entity: Entity) {
        set_hit(app, Some(entity));
        queue_pointer(app, PointerAction::Move(entity));
        step(app, 6);
    }

    pub(crate) fn press(app: &mut App, entity: Entity) {
        queue_pointer(app, PointerAction::Press(entity));
        step(app, 6);
    }

    pub(crate) fn release(app: &mut App, entity: Entity) {
        queue_pointer(app, PointerAction::Click(entity));
        release_elsewhere(app, entity);
    }

    pub(crate) fn release_elsewhere(app: &mut App, entity: Entity) {
        queue_pointer(app, PointerAction::Release(entity));
        step(app, 6);
    }

    pub(crate) fn ui_tap(app: &mut App, code: KeyCode) {
        key(app, code, ButtonState::Pressed);
        step(app, 6);
        key(app, code, ButtonState::Released);
        step(app, 6);
    }

    pub(crate) fn focus(app: &mut App, entity: Entity, visible: bool) {
        app.world_mut()
            .resource_mut::<InputFocus>()
            .set(entity, FocusCause::Navigated);
        app.world_mut().resource_mut::<InputFocusVisible>().0 = visible;
        step(app, 6);
    }

    pub(crate) fn cues(app: &mut App) -> Vec<UiCueEvent> {
        mem::take(&mut app.world_mut().resource_mut::<CueLog>().0)
    }

    pub(crate) fn players(app: &mut App) -> Vec<(Entity, VolumeChannel)> {
        let world = app.world_mut();
        world
            .query_filtered::<(Entity, &VolumeChannel), With<AudioPlayer<AudioSource>>>()
            .iter(world)
            .map(|(entity, channel)| (entity, channel.clone()))
            .collect()
    }

    pub(crate) fn clear_players(app: &mut App) {
        for (entity, _) in players(app) {
            app.world_mut().despawn(entity);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::*;
    use super::*;
    use crate::tests::{Scratch, key};
    use bevy::{input, input_focus::InputFocus, ui_widgets::Activate};
    use gt_settings::{
        DialogAnswer, DialogRow, DialogRowNode, MenuMoved, MenuSoundPlugin, MenuSounds,
        OpenSettings, Question, SetVolume,
    };

    fn expect(app: &mut App, expected: &[(UiCue, Entity)]) {
        assert_eq!(
            cues(app),
            expected
                .iter()
                .map(|&(cue, element)| UiCueEvent { cue, element })
                .collect::<Vec<_>>()
        );
    }

    fn visual(app: &App, entity: Entity) -> Entity {
        let children = app.world().get::<Children>(entity).unwrap();
        children
            .iter()
            .find(|&child| app.world().get::<LiftVisual>(child).is_some())
            .unwrap()
    }

    fn y(app: &App, entity: Entity) -> Val {
        app.world()
            .get::<UiTransform>(visual(app, entity))
            .unwrap()
            .translation
            .y
    }

    fn near(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 0.01,
            "{actual} compared with {expected}"
        );
    }

    fn near_midpoint(app: &App, entity: Entity) {
        let Val::Px(value) = y(app, entity) else {
            panic!("lift should use pixels")
        };
        near(value, -1.82);
    }

    #[test]
    fn a_tween_runs_from_its_start_to_its_target_in_its_duration() {
        let mut tween = Tween::default();
        tween.to(-2.0, 0.0, MOTION_QUICK);
        assert_eq!(tween.sample(0.0), 0.0);
        assert_eq!(tween.sample(0.12), -2.0);
        assert_eq!(tween.sample(0.5), -2.0);
    }

    #[test]
    fn a_tween_eases_out() {
        let mut tween = Tween::default();
        tween.to(-2.0, 0.0, MOTION_QUICK);
        near(tween.sample(0.06), -1.82);
    }

    #[test]
    fn a_new_target_starts_from_the_value_it_has() {
        let mut tween = Tween::default();
        tween.to(-2.0, 0.0, MOTION_QUICK);
        tween.to(0.0, 0.06, MOTION_QUICK);
        near(tween.sample(0.06), -1.82);
    }

    #[test]
    fn the_gate_plays_the_leading_edge_and_drops_the_rest() {
        let mut gate = CueGate::default();
        let mut admit = |cue, ms| gate.admit(cue, Duration::from_millis(ms));
        assert!(admit(UiCue::Hover, 0));
        assert!(!admit(UiCue::Hover, 20));
        assert!(!admit(UiCue::Focus, 44));
        assert!(admit(UiCue::Hover, 45));
        assert!(admit(UiCue::Press, 50));
        assert!(!admit(UiCue::Hover, 60));
    }

    #[test]
    fn marker_entry_counts_once_per_entry() {
        let mut world = World::new();
        let a = world.spawn_empty().id();
        let b = world.spawn_empty().id();
        let mut entered = Entered::default();
        assert_eq!(entered.update(Some(a)), Some(a));
        assert_eq!(entered.update(Some(a)), None);
        assert_eq!(entered.update(None), None);
        assert_eq!(entered.update(Some(a)), Some(a));
        assert_eq!(entered.update(Some(b)), Some(b));
    }

    #[test]
    fn entering_a_button_plays_one_cue() {
        let scratch = Scratch::new("one-hover");
        let mut app = ui_app(&scratch, &[], false);
        let b = button(&mut app, 10.0);
        step(&mut app, 6);
        rest_on(&mut app, Some(b));
        for _ in 0..10 {
            step(&mut app, 6);
        }
        expect(&mut app, &[(UiCue::Hover, b)]);
    }

    #[test]
    fn leaving_and_entering_again_plays_a_second_cue() {
        let scratch = Scratch::new("reenter");
        let mut app = ui_app(&scratch, &[], false);
        let b = button(&mut app, 0.0);
        rest_on(&mut app, Some(b));
        rest_on(&mut app, None);
        step(&mut app, 100);
        rest_on(&mut app, Some(b));
        step(&mut app, 6);
        expect(&mut app, &[(UiCue::Hover, b), (UiCue::Hover, b)]);
    }

    #[test]
    fn a_button_spawned_under_a_resting_pointer_plays_one_hover() {
        let scratch = Scratch::new("spawn-under");
        let mut app = ui_app(&scratch, &[], false);
        step(&mut app, 6);
        let old = button(&mut app, 0.0);
        rest_on(&mut app, Some(old));
        for _ in 0..10 {
            step(&mut app, 6);
        }
        expect(&mut app, &[(UiCue::Hover, old)]);
        rest_on(&mut app, None);
        step(&mut app, 45);
        rest_on(&mut app, Some(old));
        step(&mut app, 39);
        let new = button(&mut app, 0.0);
        rest_on(&mut app, Some(new));
        expect(&mut app, &[(UiCue::Hover, old), (UiCue::Hover, new)]);
    }

    #[test]
    fn sweeping_across_five_buttons_in_30_ms_plays_one_cue() {
        let scratch = Scratch::new("sweep");
        let mut app = ui_app(&scratch, &[], false);
        let buttons = [0.0, 80.0, 160.0, 240.0, 320.0, 400.0].map(|x| button(&mut app, x));
        for &b in &buttons[..5] {
            rest_on(&mut app, Some(b));
        }
        expect(&mut app, &[(UiCue::Hover, buttons[0])]);
        rest_on(&mut app, None);
        step(&mut app, 50);
        rest_on(&mut app, Some(buttons[5]));
        expect(&mut app, &[(UiCue::Hover, buttons[5])]);
    }

    #[test]
    fn a_disabled_button_plays_no_cue_and_does_not_lift() {
        let scratch = Scratch::new("disabled");
        let mut app = ui_app(&scratch, &[], false);
        let b = button(&mut app, 0.0);
        disabled(&mut app, b);
        rest_on(&mut app, Some(b));
        press(&mut app, b);
        release(&mut app, b);
        step(&mut app, 300);
        expect(&mut app, &[]);
        assert_eq!(y(&app, b), Val::Px(0.0));
        assert_eq!(
            *app.world().get::<UiTransform>(b).unwrap(),
            UiTransform::IDENTITY
        );
    }

    #[test]
    fn a_keyboard_focus_move_plays_one_cue() {
        let scratch = Scratch::new("key-focus");
        let mut app = ui_app(&scratch, &[], false);
        let b = button(&mut app, 0.0);
        let off = button(&mut app, 100.0);
        disabled(&mut app, off);
        let plain = app.world_mut().spawn(Node::default()).id();
        focus(&mut app, b, true);
        expect(&mut app, &[(UiCue::Focus, b)]);
        step(&mut app, 50);
        focus(&mut app, off, true);
        focus(&mut app, plain, true);
        expect(&mut app, &[]);
    }

    #[test]
    fn reasserting_the_same_keyboard_focus_does_not_play_another_cue() {
        let scratch = Scratch::new("same-key-focus");
        let mut app = ui_app(&scratch, &[], false);
        let b = button(&mut app, 0.0);
        focus(&mut app, b, true);
        expect(&mut app, &[(UiCue::Focus, b)]);
        step(&mut app, 45);
        focus(&mut app, b, true);
        expect(&mut app, &[]);

        app.world_mut().resource_mut::<InputFocus>().clear();
        step(&mut app, 6);
        focus(&mut app, b, true);
        expect(&mut app, &[(UiCue::Focus, b)]);
    }

    #[test]
    fn a_click_focus_plays_no_focus_cue() {
        let scratch = Scratch::new("click-focus");
        let mut app = ui_app(&scratch, &[], false);
        let b = button(&mut app, 0.0);
        focus(&mut app, b, false);
        expect(&mut app, &[]);
    }

    fn widget_move(app: &mut App, widget: Entity, kind: MenuMove) {
        app.world_mut().write_message(WidgetMoved { widget, kind });
    }

    #[test]
    fn a_hover_then_a_focus_move_inside_the_gap_plays_one_cue() {
        for (name, template) in [("game-gap", false), ("template-gap", true)] {
            for (extra, plays) in [(14, false), (39, true)] {
                let scratch = Scratch::new(name);
                let mut app = ui_app(&scratch, &[], false);
                let b = button(&mut app, 0.0);
                let other = if template {
                    app.world_mut().spawn_empty().id()
                } else {
                    button(&mut app, 100.0)
                };
                rest_on(&mut app, Some(b));
                expect(&mut app, &[(UiCue::Hover, b)]);
                step(&mut app, extra);
                if template {
                    widget_move(&mut app, other, MenuMove::Step);
                    step(&mut app, 6);
                } else {
                    focus(&mut app, other, true);
                }
                let expected = [(UiCue::Focus, other)];
                expect(&mut app, if plays { &expected } else { &[] });
            }
        }
    }

    #[test]
    fn a_press_plays_a_press_cue_even_inside_the_gap() {
        let scratch = Scratch::new("press-gap");
        let mut app = ui_app(&scratch, &[], false);
        let b = button(&mut app, 0.0);
        let next = button(&mut app, 100.0);
        rest_on(&mut app, Some(b));
        step(&mut app, 10);
        press(&mut app, b);
        release(&mut app, b);
        step(&mut app, 14);
        rest_on(&mut app, Some(next));
        expect(&mut app, &[(UiCue::Hover, b), (UiCue::Press, b)]);
    }

    #[test]
    fn a_press_that_is_released_elsewhere_plays_no_cue() {
        let scratch = Scratch::new("cancel-press");
        let mut app = ui_app(&scratch, &[], false);
        let b = button(&mut app, 0.0);
        press(&mut app, b);
        assert!(app.world().get::<Pressed>(b).is_some());
        release_elsewhere(&mut app, b);
        assert!(app.world().get::<Pressed>(b).is_none());
        expect(&mut app, &[]);
    }

    #[test]
    fn enter_and_space_activate_an_enabled_focused_button() {
        let scratch = Scratch::new("keyboard-activate");
        let mut app = ui_app(&scratch, &[], false);
        let b = button(&mut app, 0.0);
        focus(&mut app, b, true);
        ui_tap(&mut app, KeyCode::Enter);
        ui_tap(&mut app, KeyCode::Space);
        expect(
            &mut app,
            &[(UiCue::Focus, b), (UiCue::Press, b), (UiCue::Press, b)],
        );
        disabled(&mut app, b);
        ui_tap(&mut app, KeyCode::Enter);
        expect(&mut app, &[]);
    }

    #[derive(Component)]
    struct CloseDialog(Entity);

    fn close_dialog(activate: On<Activate>, targets: Query<&CloseDialog>, mut commands: Commands) {
        if let Ok(target) = targets.get(activate.entity) {
            commands.entity(target.0).despawn();
        }
    }

    #[test]
    fn a_press_that_opens_or_closes_a_modal_still_plays_its_cue() {
        let opening_scratch = Scratch::new("open-action");
        let mut opening = ui_app(&opening_scratch, &[], false);
        let b = button(&mut opening, 0.0);
        opening
            .world_mut()
            .entity_mut(b)
            .observe(|_: On<Activate>, mut commands: Commands| {
                commands.spawn(Dialog::default());
            });
        press(&mut opening, b);
        release(&mut opening, b);
        expect(&mut opening, &[(UiCue::Press, b)]);
        let world = opening.world_mut();
        assert_eq!(world.query::<&Dialog>().iter(world).count(), 1);

        for early in [true, false] {
            let scratch = Scratch::new("close-action");
            let mut app = ui_app_with(&scratch, &[], false, |app| {
                if early {
                    app.add_observer(close_dialog);
                }
            });
            if !early {
                app.add_observer(close_dialog);
            }
            let root = dialog(&mut app, 10);
            let b = in_dialog(&mut app, root);
            app.world_mut().entity_mut(b).insert(CloseDialog(root));
            press(&mut app, b);
            widget_move(&mut app, root, MenuMove::Confirm);
            release(&mut app, b);
            assert!(app.world().get_entity(root).is_err());
            assert!(app.world().get_entity(b).is_err());
            expect(&mut app, &[(UiCue::Press, b), (UiCue::Press, root)]);
        }
    }

    #[test]
    fn a_press_uses_dialog_membership_from_the_start_of_the_frame() {
        let scratch = Scratch::new("press-snapshot");
        let mut app = ui_app(&scratch, &[], false);
        let root = dialog(&mut app, 10);
        let b = in_dialog(&mut app, root);
        app.add_systems(
            PreUpdate,
            (move |mut commands: Commands| {
                commands.entity(b).remove::<ChildOf>();
                commands.trigger(Activate { entity: b });
            })
            .run_if(bevy::ecs::schedule::common_conditions::run_once),
        );
        step(&mut app, 6);
        assert!(app.world().get::<ChildOf>(b).is_none());
        assert!(app.world().get::<Dialog>(root).is_some());
        expect(&mut app, &[(UiCue::Press, b)]);
    }

    fn try_control(app: &mut App, b: Entity) {
        step(app, 50);
        rest_on(app, Some(b));
        step(app, 50);
        focus(app, b, true);
        press(app, b);
        release(app, b);
    }

    #[test]
    fn only_the_open_dialog_makes_sound_behind_a_modal() {
        let scratch = Scratch::new("top-modal");
        let mut app = ui_app(&scratch, &[], false);
        let high = dialog(&mut app, 20);
        let low = dialog(&mut app, 10);
        let behind = button(&mut app, 0.0);
        let low_button = in_dialog(&mut app, low);
        let top_button = in_dialog(&mut app, high);
        for b in [behind, low_button] {
            try_control(&mut app, b);
            expect(&mut app, &[]);
        }
        try_control(&mut app, top_button);
        expect(
            &mut app,
            &[
                (UiCue::Hover, top_button),
                (UiCue::Focus, top_button),
                (UiCue::Press, top_button),
            ],
        );
        app.world_mut().despawn(high);
        assert!(app.world().get_entity(top_button).is_err());
        try_control(&mut app, low_button);
        expect(
            &mut app,
            &[
                (UiCue::Hover, low_button),
                (UiCue::Focus, low_button),
                (UiCue::Press, low_button),
            ],
        );
    }

    #[derive(Resource, Default)]
    struct MarkerPointer {
        deck: Option<Entity>,
        click: bool,
    }

    fn marker_source(
        mut pointer: ResMut<MarkerPointer>,
        mut entered: Local<Entered>,
        mut cues: Cues,
    ) {
        if let Some(hit) = entered.update(pointer.deck) {
            cues.hover(hit);
        }
        if std::mem::take(&mut pointer.click)
            && let Some(hit) = pointer.deck
        {
            cues.press(hit);
        }
    }

    fn marker_app(scratch: &Scratch) -> App {
        ui_app_with(scratch, &[], false, |app| {
            app.init_resource::<MarkerPointer>()
                .add_systems(Update, marker_source.in_set(UiFeedbackSystems::Detect));
        })
    }

    fn use_marker(app: &mut App, marker: Entity) {
        app.insert_resource(MarkerPointer {
            deck: Some(marker),
            click: false,
        });
        step(app, 6);
        step(app, 6);
        app.world_mut().resource_mut::<MarkerPointer>().click = true;
        step(app, 6);
    }

    #[test]
    fn the_settings_screen_silences_the_world_behind_it() {
        let scratch = Scratch::new("settings-modal");
        let mut app = marker_app(&scratch);
        let marker = app.world_mut().spawn(Interactive).id();
        app.world_mut().insert_resource(SettingsOpen);
        use_marker(&mut app, marker);
        expect(&mut app, &[]);
        app.world_mut().remove_resource::<SettingsOpen>();
        app.insert_resource(MarkerPointer::default());
        step(&mut app, 6);
        use_marker(&mut app, marker);
        expect(&mut app, &[(UiCue::Hover, marker), (UiCue::Press, marker)]);
    }

    #[test]
    fn a_marker_hit_test_feeds_the_cue_path() {
        let scratch = Scratch::new("marker");
        let mut app = marker_app(&scratch);
        let marker = app.world_mut().spawn(Interactive).id();
        use_marker(&mut app, marker);
        expect(&mut app, &[(UiCue::Hover, marker), (UiCue::Press, marker)]);
        step(&mut app, 50);
        let off = app
            .world_mut()
            .spawn((Interactive, InteractionDisabled))
            .id();
        use_marker(&mut app, off);
        expect(&mut app, &[]);
        dialog(&mut app, 10);
        use_marker(&mut app, marker);
        expect(&mut app, &[]);
    }

    fn open_settings(app: &mut App) -> Entity {
        app.world_mut().write_message(OpenSettings);
        step(app, 6);
        assert!(app.world().contains_resource::<SettingsOpen>());
        app.world().resource::<InputFocus>().get().unwrap()
    }

    fn settings_label_parent(app: &mut App, name: &str) -> Entity {
        let world = app.world_mut();
        let label = world
            .query::<(Entity, &Text)>()
            .iter(world)
            .find_map(|(e, text)| (text.0 == name).then_some(e))
            .unwrap();
        world.get::<ChildOf>(label).unwrap().parent()
    }

    fn key_cue(app: &mut App, code: KeyCode, expected: &[(UiCue, Entity)]) {
        key(app, code, input::ButtonState::Pressed);
        step(app, 6);
        expect(app, expected);
        key(app, code, input::ButtonState::Released);
        step(app, 6);
        expect(app, &[]);
    }

    fn no_template_sounds(app: &mut App) {
        assert!(!app.is_plugin_added::<MenuSoundPlugin>());
        assert!(!app.world().contains_resource::<MenuSounds>());
        app.world_mut().write_message(MenuMoved {
            kind: MenuMove::Hover,
        });
        step(app, 6);
        expect(app, &[]);
        assert!(players(app).is_empty());
    }

    fn dialog_with_rows(app: &mut App, confirm: Option<Question>) -> Entity {
        let root = app
            .world_mut()
            .spawn((
                Dialog {
                    rows: vec![
                        DialogRow {
                            confirm,
                            ..DialogRow::new("First")
                        },
                        DialogRow::new("Second"),
                    ],
                    ..default()
                },
                DialogStyle::default(),
            ))
            .id();
        step(app, 6);
        root
    }

    fn dialog_row(app: &mut App, root: Entity, index: usize) -> Entity {
        let world = app.world_mut();
        world
            .query::<(Entity, &DialogRowNode)>()
            .iter(world)
            .find_map(|(e, row)| (row.dialog == root && row.row == index).then_some(e))
            .unwrap()
    }

    #[test]
    fn settings_apply_keeps_selected_look_while_pressed_and_respects_reduce_motion() {
        for reduced in [false, true] {
            let scratch = Scratch::new("apply-elevation");
            let mut app = ui_app(&scratch, &[], false);
            app.world_mut().resource_mut::<ReduceMotion>().setting = reduced;
            open_settings(&mut app);
            let face = settings_label_parent(&mut app, "Apply");
            let hit = app.world().get::<ChildOf>(face).unwrap().parent();
            let check = |app: &App, state, offset| {
                // The template keeps the selected row's material while its hit
                // node is pressed; the press still sinks the decorative face.
                matches_surface(
                    app,
                    face,
                    ButtonLook::Brass.components(
                        if state == ButtonState::Pressed {
                            ButtonState::Hover
                        } else {
                            state
                        },
                        &mut Node::default(),
                    ),
                );
                assert_eq!(
                    app.world().get::<Pressed>(hit).is_some(),
                    state == ButtonState::Pressed
                );
                let transform = |entity| *app.world().get::<UiTransform>(entity).unwrap();
                assert_eq!(transform(hit), UiTransform::IDENTITY);
                assert_eq!(transform(face).translation.y, offset);
            };
            check(&app, ButtonState::Rest, px(0));
            move_onto(&mut app, hit);
            if !reduced {
                assert_eq!(
                    app.world().get::<UiTransform>(face).unwrap().translation.y,
                    px(0)
                );
                step(&mut app, 120);
            }
            check(&app, ButtonState::Hover, px(-2));
            press(&mut app, hit);
            if !reduced {
                step(&mut app, 120);
            }
            check(&app, ButtonState::Pressed, px(1));
            release_elsewhere(&mut app, hit);
            if !reduced {
                step(&mut app, 120);
            }
            check(&app, ButtonState::Hover, px(-2));
        }
    }

    #[test]
    fn reduce_motion_and_apply_share_the_ui_cue_limiter() {
        let scratch = Scratch::new("reduce-cues");
        let mut app = ui_app(&scratch, &[], true);
        no_template_sounds(&mut app);
        let root = open_settings(&mut app);
        key_cue(&mut app, KeyCode::ArrowDown, &[(UiCue::Focus, root)]);
        key_cue(&mut app, KeyCode::ArrowDown, &[]);
        key_cue(&mut app, KeyCode::ArrowDown, &[]);
        key_cue(&mut app, KeyCode::ArrowRight, &[]);
        step(&mut app, 45);
        key_cue(&mut app, KeyCode::ArrowDown, &[(UiCue::Focus, root)]);
        key_cue(&mut app, KeyCode::Enter, &[(UiCue::Press, root)]);
        assert!(app.world().resource::<ReduceMotion>().setting);
        let voices: Vec<_> = players(&mut app)
            .into_iter()
            .filter(|(_, channel)| channel.0 == UI)
            .collect();
        assert_eq!(voices.len(), 1);
        assert_clip(&app, voices[0].0, &gt_synth::menu_confirm());
    }

    #[test]
    fn live_settings_and_dialog_widgets_use_the_same_cue_path() {
        let scratch = Scratch::new("template-widgets");
        let mut app = ui_app(&scratch, &[], true);
        no_template_sounds(&mut app);
        let root = open_settings(&mut app);
        let row = settings_label_parent(&mut app, "Mode");
        move_onto(&mut app, row);
        expect(&mut app, &[(UiCue::Hover, row)]);
        key_cue(&mut app, KeyCode::ArrowDown, &[]);
        step(&mut app, 45);
        key_cue(&mut app, KeyCode::ArrowUp, &[(UiCue::Focus, root)]);
        step(&mut app, 45);
        key_cue(&mut app, KeyCode::ArrowDown, &[(UiCue::Focus, root)]);
        step(&mut app, 45);
        key_cue(&mut app, KeyCode::Tab, &[(UiCue::Focus, root)]);
        step(&mut app, 45);
        key_cue(&mut app, KeyCode::ArrowUp, &[(UiCue::Focus, root)]);
        key_cue(&mut app, KeyCode::Enter, &[(UiCue::Press, root)]);
        assert!(!app.world().contains_resource::<SettingsOpen>());

        let root = dialog_with_rows(&mut app, None);
        let row = dialog_row(&mut app, root, 1);
        step(&mut app, 45);
        move_onto(&mut app, row);
        expect(&mut app, &[(UiCue::Hover, row)]);
        step(&mut app, 45);
        key_cue(&mut app, KeyCode::ArrowUp, &[(UiCue::Focus, root)]);
        key_cue(&mut app, KeyCode::Enter, &[(UiCue::Press, root)]);
    }

    #[test]
    fn a_mixed_hoverable_obeys_game_control_eligibility() {
        let scratch = Scratch::new("mixed-hoverable");
        let mut app = ui_app(&scratch, &[], false);
        let root = dialog(&mut app, 10);
        let b = in_dialog(&mut app, root);
        let hoverable = gt_settings::Hoverable::new(root, 0);
        app.world_mut().entity_mut(b).insert(hoverable);
        let mut template_moves = app
            .world()
            .resource::<Messages<WidgetMoved>>()
            .get_cursor_current();
        let mut requests = app
            .world()
            .resource::<Messages<UiCueRequest>>()
            .get_cursor_current();
        move_onto(&mut app, b);
        assert!(
            template_moves
                .read(app.world().resource::<Messages<WidgetMoved>>())
                .any(|event| event.kind == MenuMove::Hover && event.widget == b)
        );
        let requests: Vec<_> = requests
            .read(app.world().resource::<Messages<UiCueRequest>>())
            .map(|request| (request.cue, request.element))
            .collect();
        assert_eq!(requests, [(UiCue::Hover, b)]);
        expect(&mut app, &[(UiCue::Hover, b)]);

        rest_on(&mut app, None);
        step(&mut app, 45);
        disabled(&mut app, b);
        move_onto(&mut app, b);
        expect(&mut app, &[]);

        rest_on(&mut app, None);
        app.world_mut()
            .entity_mut(b)
            .remove::<InteractionDisabled>()
            .insert(gt_settings::Hoverable {
                live: false,
                ..hoverable
            });
        move_onto(&mut app, b);
        try_control(&mut app, b);
        expect(&mut app, &[]);

        rest_on(&mut app, None);
        app.world_mut().entity_mut(b).insert(hoverable);
        dialog(&mut app, 20);
        move_onto(&mut app, b);
        expect(&mut app, &[]);
    }

    #[test]
    fn a_mixed_dialog_button_uses_the_dialogs_accepted_confirm() {
        let scratch = Scratch::new("mixed-dialog");
        let mut app = ui_app(&scratch, &[], false);
        let root = dialog_with_rows(&mut app, None);
        app.world_mut()
            .entity_mut(root)
            .insert((bevy::ui_widgets::Button, Interactive));
        focus(&mut app, root, false);
        key_cue(&mut app, KeyCode::Enter, &[(UiCue::Press, root)]);
        key_cue(&mut app, KeyCode::NumpadEnter, &[(UiCue::Press, root)]);
        key_cue(&mut app, KeyCode::Space, &[(UiCue::Press, root)]);
        step(&mut app, 45);
        key_cue(&mut app, KeyCode::ArrowDown, &[(UiCue::Focus, root)]);

        disabled(&mut app, root);
        key_cue(&mut app, KeyCode::Enter, &[]);
        key_cue(&mut app, KeyCode::Space, &[]);
        app.world_mut()
            .entity_mut(root)
            .remove::<InteractionDisabled>();

        // The template accepts the confirm before the game's choice handler closes it.
        app.add_systems(
            Update,
            (|mut chosen: MessageReader<gt_settings::DialogChosen>, mut commands: Commands| {
                for event in chosen.read() {
                    commands.entity(event.dialog).despawn();
                }
            })
            .after(gt_settings::DialogSystems::Input)
            .before(gt_settings::DialogSystems::Draw)
            .before(template_source),
        );
        key_cue(&mut app, KeyCode::Enter, &[(UiCue::Press, root)]);
        assert!(app.world().get_entity(root).is_err());
    }

    #[test]
    fn a_mixed_dialog_button_cues_for_enter_and_space_in_one_frame() {
        let scratch = Scratch::new("mixed-dialog-same-frame");
        let mut app = ui_app(&scratch, &[], false);
        let root = dialog_with_rows(&mut app, None);
        app.world_mut()
            .entity_mut(root)
            .insert((bevy::ui_widgets::Button, Interactive));
        focus(&mut app, root, false);

        for code in [KeyCode::Enter, KeyCode::Space] {
            key(&mut app, code, input::ButtonState::Pressed);
        }
        step(&mut app, 6);
        expect(&mut app, &[(UiCue::Press, root), (UiCue::Press, root)]);
    }

    fn answer(app: &mut App, root: Entity, yes: bool) {
        let world = app.world_mut();
        let e = world
            .query::<(Entity, &DialogAnswer)>()
            .iter(world)
            .find_map(|(e, answer)| (answer.dialog == root && answer.yes == yes).then_some(e))
            .unwrap();
        release(app, e);
    }

    #[test]
    fn escape_and_no_are_focus_cues_through_the_limiter() {
        let scratch = Scratch::new("template-back");
        let mut app = ui_app(&scratch, &[], false);
        let root = open_settings(&mut app);
        key_cue(&mut app, KeyCode::Escape, &[(UiCue::Focus, root)]);
        assert!(!app.world().contains_resource::<SettingsOpen>());
        step(&mut app, 45);
        open_settings(&mut app);
        let row = settings_label_parent(&mut app, "Mode");
        move_onto(&mut app, row);
        expect(&mut app, &[(UiCue::Hover, row)]);
        key_cue(&mut app, KeyCode::Escape, &[]);
        assert!(!app.world().contains_resource::<SettingsOpen>());

        let root = dialog_with_rows(
            &mut app,
            Some(Question {
                text: "Continue?".into(),
                hint: "Choose an answer".into(),
                yes: "Yes".into(),
                no: "No".into(),
            }),
        );
        key_cue(&mut app, KeyCode::Enter, &[(UiCue::Press, root)]);
        step(&mut app, 45);
        key_cue(&mut app, KeyCode::Escape, &[(UiCue::Focus, root)]);
        assert!(!app.world().contains_resource::<SettingsOpen>());
        key_cue(&mut app, KeyCode::Enter, &[(UiCue::Press, root)]);
        step(&mut app, 45);
        answer(&mut app, root, false);
        expect(&mut app, &[(UiCue::Focus, root)]);
        key_cue(&mut app, KeyCode::Enter, &[(UiCue::Press, root)]);
        answer(&mut app, root, true);
        expect(&mut app, &[(UiCue::Press, root)]);
    }

    #[test]
    fn a_lift_runs_over_120_ms_on_the_eased_curve() {
        let scratch = Scratch::new("eased-lift");
        let mut app = ui_app(&scratch, &[], false);
        let b = button(&mut app, 15.0);
        let node = app.world().get::<Node>(b).unwrap().clone();
        rest_on(&mut app, Some(b));
        assert_eq!(y(&app, b), Val::Px(0.0));
        step(&mut app, 60);
        near_midpoint(&app, b);
        assert_eq!(*app.world().get::<Node>(b).unwrap(), node);
        step(&mut app, 60);
        assert_eq!(y(&app, b), Val::Px(-2.0));
        step(&mut app, 180);
        assert_eq!(y(&app, b), Val::Px(-2.0));
        assert_eq!(*app.world().get::<Node>(b).unwrap(), node);
    }

    fn disable_and_expect_rest(app: &mut App, b: Entity) {
        disabled(app, b);
        for ms in [6, 60, 120] {
            step(app, ms);
            assert_eq!(y(app, b), Val::Px(0.0));
            assert_eq!(
                app.world().get::<UiTransform>(b),
                Some(&UiTransform::IDENTITY)
            );
        }
    }

    #[test]
    fn disabling_cancels_hover_and_enabling_lifts_from_rest() {
        let scratch = Scratch::new("disable-hover");
        let mut app = ui_app(&scratch, &[], false);
        let b = button(&mut app, 0.0);
        rest_on(&mut app, Some(b));
        step(&mut app, 120);
        assert_eq!(y(&app, b), Val::Px(-2.0));
        disable_and_expect_rest(&mut app, b);

        app.world_mut()
            .entity_mut(b)
            .remove::<InteractionDisabled>();
        step(&mut app, 6);
        assert_eq!(y(&app, b), Val::Px(0.0));
        step(&mut app, 60);
        near_midpoint(&app, b);
        step(&mut app, 60);
        assert_eq!(y(&app, b), Val::Px(-2.0));
    }

    #[test]
    fn disabling_cancels_the_press_sink() {
        let scratch = Scratch::new("disable-press");
        let mut app = ui_app(&scratch, &[], false);
        let b = button(&mut app, 0.0);
        rest_on(&mut app, Some(b));
        press(&mut app, b);
        step(&mut app, 120);
        assert_eq!(y(&app, b), Val::Px(1.0));
        disable_and_expect_rest(&mut app, b);
    }

    #[test]
    fn disabling_finishes_an_ongoing_return_to_rest() {
        let scratch = Scratch::new("disable-return");
        let mut app = ui_app(&scratch, &[], false);
        let b = button(&mut app, 0.0);
        rest_on(&mut app, Some(b));
        step(&mut app, 120);
        rest_on(&mut app, None);
        step(&mut app, 60);
        assert!(matches!(y(&app, b), Val::Px(px) if -2.0 < px && px < 0.0));
        disable_and_expect_rest(&mut app, b);
    }

    #[test]
    fn a_hover_lift_keeps_the_bottom_edge_in_the_hit_target() {
        let scratch = Scratch::new("lift-hit-target");
        let mut app = ui_app(&scratch, &[], false);
        let b = button(&mut app, 0.0);
        let visual = visual(&app, b);
        let rect = ComputedNode {
            size: Vec2::new(80.0, 24.0),
            ..default()
        };
        let edge = Vec2::new(0.0, 11.5);
        let contains_edge = |app: &App, entity| {
            let transform = app.world().get::<UiTransform>(entity).unwrap();
            let global = transform.compute_affine(1.0, rect.size, rect.size, default(), default());
            rect.contains_point(global.into(), edge)
        };
        assert!(contains_edge(&app, b));
        assert!(contains_edge(&app, visual));
        rest_on(&mut app, Some(b));
        for ms in [60, 60, 120] {
            step(&mut app, ms);
            assert!(contains_edge(&app, b));
            assert!(!contains_edge(&app, visual));
            assert_eq!(
                app.world().get::<UiTransform>(b),
                Some(&UiTransform::IDENTITY)
            );
        }
        let pickable = app.world().get::<Pickable>(visual).unwrap();
        assert!(!pickable.is_hoverable && !pickable.should_block_lower);
        expect(&mut app, &[(UiCue::Hover, b)]);
    }

    #[test]
    fn reduce_motion_makes_the_lift_instant() {
        for forced in [false, true] {
            let flags: &[&str] = if forced { &["--reduce-motion"] } else { &[] };
            let scratch = Scratch::new("instant-lift");
            let mut app = ui_app(&scratch, flags, false);
            app.world_mut().resource_mut::<ReduceMotion>().setting = !forced;
            let b = button(&mut app, 0.0);
            rest_on(&mut app, Some(b));
            assert_eq!(y(&app, b), Val::Px(-2.0));
        }
    }

    #[test]
    fn reduce_motion_finishes_a_tween_in_progress() {
        let scratch = Scratch::new("finish-lift");
        let mut app = ui_app(&scratch, &[], false);
        let b = button(&mut app, 0.0);
        rest_on(&mut app, Some(b));
        step(&mut app, 60);
        near_midpoint(&app, b);
        app.world_mut().resource_mut::<ReduceMotion>().setting = true;
        step(&mut app, 6);
        assert_eq!(y(&app, b), Val::Px(-2.0));
        assert_eq!(
            app.world().get::<Tween>(b).unwrap().duration,
            Duration::ZERO
        );
        app.world_mut().resource_mut::<ReduceMotion>().setting = false;
        step(&mut app, 6);
        assert_eq!(y(&app, b), Val::Px(-2.0));
    }

    #[test]
    fn a_press_sinks_the_button_below_rest() {
        let scratch = Scratch::new("sink");
        let mut app = ui_app(&scratch, &[], false);
        let b = button(&mut app, 0.0);
        rest_on(&mut app, Some(b));
        step(&mut app, 120);
        assert_eq!(y(&app, b), Val::Px(-2.0));
        press(&mut app, b);
        step(&mut app, 120);
        assert_eq!(y(&app, b), Val::Px(1.0));
        release(&mut app, b);
        step(&mut app, 120);
        assert_eq!(y(&app, b), Val::Px(-2.0));
        rest_on(&mut app, None);
        step(&mut app, 120);
        assert_eq!(y(&app, b), Val::Px(0.0));
    }

    fn matches_surface(app: &App, e: Entity, surface: crate::ui_theme::Surface) {
        assert_eq!(app.world().get::<BoxShadow>(e).unwrap(), &surface.shadow);
        assert_eq!(
            app.world().get::<BackgroundGradient>(e).unwrap(),
            &surface.fill
        );
        assert_eq!(
            app.world().get::<BorderGradient>(e).unwrap(),
            &surface.border
        );
    }

    #[test]
    fn decorative_lift_and_skin_leave_the_node_untouched() {
        let scratch = Scratch::new("decorative-feedback");
        let mut app = ui_app(&scratch, &[], false);
        let node = app
            .world_mut()
            .spawn((
                Node::default(),
                Hovered::default(),
                Lift::default(),
                Skin::Button(ButtonLook::Brass),
            ))
            .id();
        let visual = app.world_mut().spawn((LiftVisual, ChildOf(node))).id();
        rest_on(&mut app, Some(node));
        step(&mut app, 120);
        for entity in [node, visual] {
            assert_eq!(
                app.world().get::<UiTransform>(entity),
                Some(&UiTransform::IDENTITY)
            );
            assert!(app.world().get::<BackgroundGradient>(entity).is_none());
            assert!(app.world().get::<BorderGradient>(entity).is_none());
            assert!(app.world().get::<BoxShadow>(entity).is_none());
        }
        expect(&mut app, &[]);
    }

    #[test]
    fn a_button_that_stays_in_is_low_under_no_pointer_and_while_disabled() {
        let scratch = Scratch::new("skin-stays-in");
        let mut app = ui_app(&scratch, &[], false);
        let b = button(&mut app, 0.0);
        let skin = Skin::Button(ButtonLook::BrassIn);
        app.world_mut().entity_mut(b).insert(skin);
        for pointer in [None, Some(b), None] {
            rest_on(&mut app, pointer);
            step(&mut app, 120);
            assert_eq!(y(&app, b), Val::Px(PRESS_SINK_PX), "{pointer:?}");
        }
        disabled(&mut app, b);
        step(&mut app, 120);
        assert_eq!(y(&app, b), Val::Px(PRESS_SINK_PX));
        let skin = Skin::Button(ButtonLook::Slate);
        app.world_mut().entity_mut(b).insert(skin);
        step(&mut app, 120);
        assert_eq!(y(&app, b), Val::Px(0.0));
    }

    #[test]
    fn a_skin_follows_hover_press_and_disabled() {
        let scratch = Scratch::new("skin");
        let mut app = ui_app(&scratch, &[], false);
        let b = button(&mut app, 0.0);
        let visual = visual(&app, b);
        let look = ButtonLook::Brass;
        app.world_mut().entity_mut(b).insert(Skin::Button(look));
        let label = app
            .world_mut()
            .spawn((
                Text::new("Brass"),
                TextColor(Color::WHITE),
                Pickable::IGNORE,
                ChildOf(visual),
            ))
            .id();
        let expect_skin = |app: &App, state| {
            let mut styled = Node::default();
            matches_surface(app, visual, look.components(state, &mut styled));
            for entity in [b, visual] {
                assert_eq!(
                    app.world().get::<Node>(entity).unwrap().border_radius,
                    styled.border_radius
                );
            }
        };
        step(&mut app, 6);
        expect_skin(&app, ButtonState::Rest);
        rest_on(&mut app, Some(b));
        expect_skin(&app, ButtonState::Hover);
        press(&mut app, b);
        expect_skin(&app, ButtonState::Pressed);
        release(&mut app, b);
        expect_skin(&app, ButtonState::Hover);
        rest_on(&mut app, None);
        expect_skin(&app, ButtonState::Rest);
        disabled(&mut app, b);
        rest_on(&mut app, Some(b));
        step(&mut app, 120);
        expect_skin(&app, ButtonState::Disabled);
        assert_eq!(y(&app, b), Val::Px(0.0));
        assert_eq!(
            app.world().get::<TextColor>(label).unwrap().0,
            DISABLED_TEXT
        );
        app.world_mut()
            .entity_mut(b)
            .remove::<InteractionDisabled>();
        step(&mut app, 6);
        expect_skin(&app, ButtonState::Hover);
        assert_eq!(app.world().get::<TextColor>(label).unwrap().0, Color::WHITE);
    }

    #[test]
    fn a_chosen_card_keeps_its_rim_when_hovered_and_lifts_3_px() {
        let scratch = Scratch::new("card");
        let mut app = ui_app(&scratch, &[], false);
        let b = button(&mut app, 0.0);
        let visual = visual(&app, b);
        app.world_mut()
            .entity_mut(b)
            .insert((Lift::card(), Skin::Card { chosen: true }));
        app.world_mut().resource_mut::<ReduceMotion>().setting = true;
        step(&mut app, 6);
        matches_surface(
            &app,
            visual,
            surface(&card_spec(false, true), &mut Node::default()),
        );
        rest_on(&mut app, Some(b));
        matches_surface(
            &app,
            visual,
            surface(&card_spec(false, true), &mut Node::default()),
        );
        assert_eq!(y(&app, b), Val::Px(-3.0));
        app.world_mut()
            .entity_mut(b)
            .insert(Skin::Card { chosen: false });
        step(&mut app, 6);
        matches_surface(
            &app,
            visual,
            surface(&card_spec(true, false), &mut Node::default()),
        );
    }

    #[test]
    fn the_focus_ring_follows_visible_focus() {
        let scratch = Scratch::new("focus-ring");
        let mut app = ui_app(&scratch, &[], false);
        let b = button(&mut app, 0.0);
        let another = button(&mut app, 100.0);
        for reduced in [false, true] {
            app.world_mut().resource_mut::<ReduceMotion>().setting = reduced;
            focus(&mut app, b, true);
            let outline = app.world().get::<Outline>(b).unwrap();
            assert_eq!(outline.width, Val::Px(2.0));
            assert_eq!(outline.offset, Val::Px(3.0));
            assert_eq!(outline.color, Color::srgb_u8(0xea, 0xd0, 0x94));
            focus(&mut app, another, true);
            assert!(app.world().get::<Outline>(b).is_none());
            assert!(app.world().get::<Outline>(another).is_some());
            focus(&mut app, another, false);
            assert!(app.world().get::<Outline>(another).is_none());
        }
    }

    #[test]
    fn reduce_motion_forces_motion_reduction_but_keeps_cues_audible() {
        let scratch = Scratch::new("reduced-motion-cues");
        let mut app = ui_app(&scratch, &["--reduce-motion"], true);
        let reduce = app.world().resource::<ReduceMotion>();
        assert!(reduce.forced && reduce.on());
        let b = button(&mut app, 0.0);
        rest_on(&mut app, Some(b));
        assert_eq!(players(&mut app).len(), 1);
    }

    #[test]
    fn no_sound_mutes_cues_without_forcing_reduced_motion() {
        let scratch = Scratch::new("silent-cues");
        let mut app = ui_app(&scratch, &["--no-sound"], true);
        assert!(!app.world().resource::<ReduceMotion>().forced);
        assert!(app.world().contains_resource::<Assets<AudioSource>>());
        let b = button(&mut app, 0.0);
        rest_on(&mut app, Some(b));
        press(&mut app, b);
        release(&mut app, b);
        expect(&mut app, &[(UiCue::Hover, b), (UiCue::Press, b)]);
        assert!(players(&mut app).is_empty());
        no_template_sounds(&mut app);
    }

    #[test]
    fn playtest_keeps_motion_and_cues_enabled() {
        let scratch = Scratch::new("agent-cues");
        let mut app = ui_app(&scratch, &["--agent-playtest"], true);
        assert!(!app.world().resource::<ReduceMotion>().on());
        let b = button(&mut app, 0.0);
        rest_on(&mut app, Some(b));
        assert_eq!(players(&mut app).len(), 1);
    }

    fn gain(app: &mut App, channel: &str, value: f32) {
        app.world_mut().write_message(SetVolume {
            channel: channel.into(),
            value,
        });
        step(app, 6);
    }

    #[test]
    fn the_ui_volume_gates_playback() {
        let scratch = Scratch::new("cue-volume");
        let mut app = ui_app(&scratch, &[], true);
        let b = button(&mut app, 0.0);
        rest_on(&mut app, Some(b));
        let voices = players(&mut app);
        assert_eq!(voices.len(), 1);
        assert_eq!(voices[0].1.0, UI);
        clear_players(&mut app);
        gain(&mut app, UI, 0.0);
        rest_on(&mut app, None);
        step(&mut app, 50);
        rest_on(&mut app, Some(b));
        assert!(players(&mut app).is_empty());
        gain(&mut app, UI, 1.0);
        gain(&mut app, "master", 0.0);
        rest_on(&mut app, None);
        step(&mut app, 50);
        rest_on(&mut app, Some(b));
        assert!(players(&mut app).is_empty());
        expect(
            &mut app,
            &[(UiCue::Hover, b), (UiCue::Hover, b), (UiCue::Hover, b)],
        );
    }

    fn assert_clip(app: &App, player: Entity, bytes: &[u8]) {
        let handle = &app
            .world()
            .get::<AudioPlayer<AudioSource>>(player)
            .unwrap()
            .0;
        let asset = app
            .world()
            .resource::<Assets<AudioSource>>()
            .get(handle)
            .unwrap();
        assert_eq!(asset.bytes.as_ref(), bytes);
    }

    #[test]
    fn one_tick_voice_and_press_cuts_it() {
        let scratch = Scratch::new("tick-voice");
        let mut app = ui_app(&scratch, &[], true);
        assert!(
            app.world()
                .resource::<Settings>()
                .channels()
                .iter()
                .any(|(channel, _)| channel == UI)
        );
        let b = button(&mut app, 0.0);
        let c = button(&mut app, 100.0);
        rest_on(&mut app, Some(b));
        let first = players(&mut app)[0].0;
        step(&mut app, 44);
        rest_on(&mut app, Some(c));
        assert_eq!(players(&mut app).len(), 1);
        let second = players(&mut app)[0].0;
        assert!(app.world().get_entity(first).is_err());
        assert_clip(&app, second, &gt_synth::menu_tick());
        press(&mut app, c);
        release(&mut app, c);
        assert_eq!(players(&mut app).len(), 1);
        let confirm = players(&mut app)[0].0;
        assert!(app.world().get_entity(second).is_err());
        assert_clip(&app, confirm, &gt_synth::menu_confirm());
        step(&mut app, 44);
        rest_on(&mut app, Some(b));
        let voices = players(&mut app);
        assert_eq!(voices.len(), 2);
        let tick = voices.iter().find(|(e, _)| *e != confirm).unwrap().0;
        assert_clip(&app, tick, &gt_synth::menu_tick());
        assert_clip(&app, confirm, &gt_synth::menu_confirm());
    }

    #[test]
    fn a_tick_and_a_press_in_one_frame_play_only_the_confirm() {
        let scratch = Scratch::new("clip-priority");
        let mut app = ui_app(&scratch, &[], true);
        let b = app.world_mut().spawn_empty().id();
        let c = app.world_mut().spawn_empty().id();
        widget_move(&mut app, b, MenuMove::Hover);
        widget_move(&mut app, c, MenuMove::Confirm);
        step(&mut app, 6);
        expect(&mut app, &[(UiCue::Hover, b), (UiCue::Press, c)]);
        let voices = players(&mut app);
        assert_eq!(voices.len(), 1);
        assert_clip(&app, voices[0].0, &gt_synth::menu_confirm());
        step(&mut app, 6);
        assert_eq!(players(&mut app).len(), 1);
        assert!(app.world().get::<UiTick>(voices[0].0).is_none());
    }

    #[test]
    fn opening_a_dialog_or_a_notice_makes_no_cue() {
        let scratch = Scratch::new("silent-dialog");
        let mut app = ui_app(&scratch, &[], true);
        dialog(&mut app, 10);
        notice(&mut app);
        step(&mut app, 6);
        expect(&mut app, &[]);
        assert!(players(&mut app).is_empty());
    }
}
