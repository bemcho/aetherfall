//! Battle HUD, including the tide strip and readouts anchored to the map.

use std::{collections::BTreeMap, time::Duration};

use af_home::rate::HomeSpeed;
use af_sim::{
    Cover, IslandId, Layer, Place, Pos3, SectionId, Sim, SimEvent, Squad, SquadId, TICK_HZ, Target,
    Tick, map::SectionState, tide,
};
use bevy::{
    camera::{
        CameraUpdateSystems,
        visibility::{RenderLayers, VisibilitySystems},
    },
    ecs::system::SystemParam,
    prelude::*,
    text::{FontSize, LineHeight},
    transform::TransformSystems,
    ui::{UiScale, UiSystems},
    ui_widgets::Activate,
};
use gt_settings::{Bindings, SettingsOpen};

use crate::{
    Action, AppState, MatchSystems,
    convert::{badge_point, label_point, to_world},
    driver::{BattlePace, Match, SimEventMsg},
    home::{SHORT_VIEW_PX, driver::HomeLook, tooltips::key_cap, travel::Weighing},
    input::{Selection, has_living_soldier},
    pause::{MatchPhase, pause_closed},
    pick::{DeckSurface, OrderMode, ray_to_deck},
    readout::{self, PingLog},
    soldier_proxy::SquadPick,
    sync::{SelectionRing, SquadView, ViewSync},
    text,
    time_buttons::{
        ButtonLight, ButtonRoom, LitButtons, TimeButton, TimeButtonNodes, TimeSigns, UnlitButtons,
        button_row, light_buttons, spawn_time_button, speed_name,
    },
    ui_feedback::{ReduceMotion, UiFeedbackSystems},
    ui_theme::{Elevation, Surface, SurfaceSpec, UiFont, UiTheme, surface},
    widgets::overlaps_columns,
};

const HUD_INSET_PX: f32 = 8.0;
const HUD_STRIP_PADDING: UiRect = UiRect::axes(Val::Px(12.0), Val::Px(5.0));
const WORLD_BADGE_PADDING: UiRect = UiRect::axes(Val::Px(5.0), Val::Px(2.0));
const READOUT_WIDTH: f32 = 40.0;
const READOUT_ROOT_WIDTH: f32 = 64.0;
const COVER_OVERHANG: f32 = 11.0;
// Reserve enough room for the chip with the Pinned line showing.
const READOUT_ROOT_HEIGHT: f32 = 31.0;
const READOUT_SEGMENT_GAP: f32 = 1.0;
const READOUT_SEGMENT_WIDTH: f32 = 7.2;
const WORLD_LABEL_GAP_PX: f32 = 3.0;
/// A squad that has taken no step for this long stands. Longer than the wait of a squad that found
/// no way before it tries again (`WAIT_RETRY_TICKS` in `af_sim`, one second), or it would count as
/// standing for a tick in the middle of its march.
const STANDS_AFTER: Tick = TICK_HZ * 3 / 2;
/// A name keeps the spot it has while that is at most this much farther from its own place than the
/// nearest free one.
const KEPT_SPOT_SLACK_PX: f32 = 40.0;
/// How far an island's name steps aside for a squad. Beyond that it lies across the squad, for a
/// name far from its island says nothing.
const NAME_REACH_PX: f32 = 160.0;
/// How fast a name moves to a new spot beside its island.
const NAME_GLIDE_PX_PER_S: f32 = 600.0;
/// What is left of a name's ink while a squad walks below it, so that the squad's health can be read.
const FAINT_NAME_ALPHA: f32 = 0.33;
/// How long a name takes to turn faint, and to come back.
const NAME_FADE_S: f32 = 0.25;
// The compact selection ring in sync uses a 16 px logical viewport diameter.
const SELECTION_MARKER_RADIUS_PX: f32 = 8.0;
// Space below the squad centre for both selection rings at tactical zooms.
const READOUT_RING_CLEARANCE_PX: f32 = 18.0;
const PING_SIZE: f32 = 24.0;
const TRACER_SHOWN_S: f32 = 0.15;
const BOTTOM_HINT_PX: f32 = 16.0;
/// Clear of the attack-move hint below it, also where that takes two lines.
const PAUSED_START_BOTTOM_PX: f32 = 72.0;
/// Clear of the paused line below it, also where that takes two lines.
const UNREACHABLE_BOTTOM_PX: f32 = 128.0;
/// How long the line says that an order had no way, in real time.
const UNREACHABLE_SHOWN: Duration = Duration::from_secs(3);

#[derive(Component)]
pub struct TideClockText;

#[derive(Component)]
pub struct NextPeakText;

/// How long the Weighing has left, in the top bar. F9's battle has no time limit and no such text.
#[derive(Component)]
pub struct TimeLeftText;

#[derive(Component)]
#[require(PassedUnder)]
pub struct IslandLabel(pub IslandId);

/// Whether a squad walks below an island's name or the flood badge that hangs from it.
#[derive(Component, Default, PartialEq)]
struct PassedUnder(bool);

#[derive(Component)]
#[require(PassedUnder)]
pub struct FloodBadge(pub IslandId);

#[derive(Component)]
pub struct CountdownBadge(pub SectionId);

#[derive(Component)]
pub struct ReadoutView(pub SquadId);

#[derive(Component)]
pub struct PingView(pub Target);

#[derive(Component)]
struct ReadoutSegment(SquadId, u8);

#[derive(Component)]
struct SuppressionFill(SquadId);

#[derive(Component)]
pub(crate) struct PinnedLabel(SquadId);

#[derive(Component)]
pub(crate) struct CoverLabel(pub(crate) SquadId);

#[derive(Component)]
pub(crate) struct LivingLabel(u8);

/// A readout's row of health segments, for a tooltip to find.
#[derive(Component)]
pub(crate) struct HealthBar;

/// A readout's suppression track, for a tooltip to find.
#[derive(Component)]
pub(crate) struct SuppressionBar;

#[derive(Component, PartialEq)]
struct OverlayAnchor(Vec3);

// Projected before UI layout, consumed by island labels after layout.
#[derive(Resource, Default)]
struct ReadoutBounds {
    standing: Vec<Rect>,
    walking: Vec<Rect>,
}

#[derive(Component)]
struct TracerView {
    from: Vec3,
    to: Vec3,
    expires_at: f32,
}

#[derive(Component)]
struct ExpiringPing(f32);

#[derive(Component)]
struct WorldText {
    point: Vec3,
    offset_y: f32,
}

struct ProjectedWorldText {
    entity: Entity,
    position: Vec2,
    size: Vec2,
}

#[derive(Component)]
struct AttackMoveHint;

/// The attack-move hint's words.
#[derive(Component)]
pub(crate) struct AttackMoveHintText;

/// The line that says how to begin, while the battle waits for its player.
#[derive(Component)]
struct PausedStart;

#[derive(Component)]
pub(crate) struct PausedStartText;

/// The line that says that an order had no way.
#[derive(Component)]
struct UnreachableLine;

#[derive(Component)]
pub(crate) struct UnreachableLineText;

/// How much longer that line is shown.
#[derive(Resource, Default)]
pub(crate) struct UnreachableNotice {
    left: Duration,
}

impl UnreachableNotice {
    pub(crate) fn show(&mut self) {
        self.left = UNREACHABLE_SHOWN;
    }

    pub(crate) fn dismiss(&mut self) {
        self.left = Duration::ZERO;
    }

    fn is_shown(&self) -> bool {
        !self.left.is_zero()
    }

    fn pass(&mut self, time: Duration) {
        self.left = self.left.saturating_sub(time);
    }
}

/// One of the battle's time buttons, for a tooltip to find. Home's carry `TimeButton` itself, and
/// with it Home's words.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BattleTimeButton(pub(crate) TimeButton);

/// Seconds for what a step leaves on the screen for a moment: they stand while the player has paused
/// the battle, so a tracer or a ping is still there when it goes on.
#[derive(Resource, Default)]
struct EffectSeconds(f32);

#[derive(Component)]
struct EdgeHudRow;

#[derive(Component)]
struct TideChip;

impl WorldText {
    fn new(point: [f32; 3], offset_y: f32) -> Self {
        Self {
            point: Vec3::from_array(point),
            offset_y,
        }
    }

    fn components(self) -> impl Bundle {
        (self, Visibility::Hidden, DespawnOnExit(AppState::Match))
    }
}

type HudTextQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut Text,
        &'static mut TextFont,
        &'static mut TextColor,
    ),
>;

type WorldTextQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static WorldText,
        Option<&'static IslandLabel>,
        Option<&'static FloodBadge>,
        &'static ComputedNode,
        &'static mut UiGlobalTransform,
        &'static mut Visibility,
    ),
    Without<gt_hud::FrameRateReadout>,
>;

type EdgeHudRows<'w, 's> =
    Query<'w, 's, (&'static Children, &'static Visibility), (With<EdgeHudRow>, Without<WorldText>)>;
type EdgeHudChips<'w, 's> = Query<
    'w,
    's,
    (
        &'static ComputedNode,
        &'static UiGlobalTransform,
        &'static BoxShadow,
    ),
    Without<WorldText>,
>;

type SquadReadoutQuery<'w, 's> = Query<'w, 's, (&'static SquadView, &'static Transform)>;
type ShownSquads<'w, 's> = Query<
    'w,
    's,
    (
        &'static SquadView,
        &'static GlobalTransform,
        &'static Visibility,
        Option<&'static SquadPick>,
    ),
    Without<WorldText>,
>;
type ReadoutRootQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static ReadoutView,
        &'static Children,
        &'static mut OverlayAnchor,
    ),
>;
type ReadoutSegmentQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static ReadoutSegment,
        &'static mut Node,
        &'static mut BackgroundColor,
    ),
    (
        Without<SuppressionFill>,
        Without<PinnedLabel>,
        Without<CoverLabel>,
    ),
>;
type SuppressionQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static SuppressionFill,
        &'static mut Node,
        &'static mut BackgroundColor,
    ),
    (
        Without<ReadoutSegment>,
        Without<PinnedLabel>,
        Without<CoverLabel>,
    ),
>;
type PinnedLabelQuery<'w, 's> = Query<
    'w,
    's,
    (&'static PinnedLabel, &'static mut Node),
    (
        Without<ReadoutSegment>,
        Without<SuppressionFill>,
        Without<CoverLabel>,
    ),
>;
type CoverLabelQuery<'w, 's> = Query<
    'w,
    's,
    (&'static CoverLabel, &'static mut Node, &'static mut Text),
    (
        Without<ReadoutSegment>,
        Without<SuppressionFill>,
        Without<PinnedLabel>,
    ),
>;
type LivingLabelQuery<'w, 's> =
    Query<'w, 's, (&'static mut LivingLabel, &'static mut Text), Without<CoverLabel>>;
type ReadoutOverlayQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static ReadoutView,
        &'static OverlayAnchor,
        &'static mut Node,
        &'static mut Visibility,
    ),
    (
        Without<PingView>,
        Without<TracerView>,
        Without<gt_hud::FrameRateReadout>,
    ),
>;
type PingOverlayQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static OverlayAnchor,
        &'static mut Node,
        &'static mut UiTransform,
        &'static mut Visibility,
    ),
    (
        With<PingView>,
        Without<ReadoutView>,
        Without<TracerView>,
        Without<gt_hud::FrameRateReadout>,
    ),
>;
type TracerOverlayQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static TracerView,
        &'static mut Node,
        &'static mut UiTransform,
        &'static mut Visibility,
    ),
    (
        Without<ReadoutView>,
        Without<PingView>,
        Without<gt_hud::FrameRateReadout>,
    ),
>;

#[derive(SystemParam)]
struct ReadoutViews<'w, 's> {
    squads: SquadReadoutQuery<'w, 's>,
    roots: ReadoutRootQuery<'w, 's>,
    segments: ReadoutSegmentQuery<'w, 's>,
    suppression: SuppressionQuery<'w, 's>,
    pinned_labels: PinnedLabelQuery<'w, 's>,
    cover_labels: CoverLabelQuery<'w, 's>,
    living_labels: LivingLabelQuery<'w, 's>,
}

#[derive(SystemParam)]
struct HudViews<'w, 's> {
    clock: Single<'w, 's, Entity, With<TideClockText>>,
    next_peak: Single<'w, 's, Entity, With<NextPeakText>>,
    labels: Query<'w, 's, (Entity, &'static IslandLabel)>,
    floods: Query<'w, 's, (Entity, &'static FloodBadge)>,
    countdowns: Query<'w, 's, (Entity, &'static CountdownBadge)>,
    texts: HudTextQuery<'w, 's>,
}

#[derive(SystemParam)]
struct EdgeHudViews<'w, 's> {
    rows: EdgeHudRows<'w, 's>,
    chips: EdgeHudChips<'w, 's>,
    frame_rate: crate::frame_rate::Readout<'w, 's>,
}

pub fn add_hud(app: &mut App) {
    app.init_resource::<PingLog>()
        .init_resource::<ReadoutBounds>()
        .init_resource::<EffectSeconds>()
        .init_resource::<UnreachableNotice>()
        .init_resource::<NameShifts>()
        .add_systems(
            OnExit(AppState::Match),
            |mut notice: ResMut<UnreachableNotice>, mut shifts: ResMut<NameShifts>| {
                notice.dismiss();
                *shifts = NameShifts::default();
            },
        )
        .add_systems(
            PreUpdate,
            count_effect_seconds.run_if(|pace: Res<BattlePace>| !pace.is_paused()),
        )
        .add_systems(OnEnter(AppState::Match), spawn_hud)
        .add_systems(OnExit(AppState::Match), |mut log: ResMut<PingLog>| {
            *log = PingLog::default();
        })
        .add_systems(
            Update,
            (
                sync_hud,
                sync_readouts,
                read_combat_events,
                sync_attack_move_hint,
                sync_paused_start,
                sync_unreachable_line,
            )
                .chain()
                .in_set(MatchSystems::Sync)
                .after(ViewSync)
                .run_if(in_state(AppState::Match)),
        )
        .add_systems(Update, expire_overlays.run_if(in_state(AppState::Match)))
        .add_systems(
            Update,
            sync_time_left
                .in_set(MatchSystems::Sync)
                .run_if(in_state(AppState::Match))
                .run_if(resource_exists::<Weighing>),
        )
        .add_systems(
            Update,
            (
                light_time_buttons.before(UiFeedbackSystems::Animate),
                draw_time_signs.after(UiFeedbackSystems::Animate),
            )
                .chain()
                .in_set(MatchSystems::Sync)
                .run_if(in_state(AppState::Match)),
        )
        .add_systems(
            PostUpdate,
            (position_top_hud, fit_time_buttons).before(UiSystems::Layout),
        )
        .add_systems(
            PostUpdate,
            project_overlays
                .after(CameraUpdateSystems)
                .after(TransformSystems::Propagate)
                .before(VisibilitySystems::VisibilityPropagate)
                .before(UiSystems::Layout)
                .run_if(in_state(AppState::Match)),
        )
        .add_systems(
            PostUpdate,
            // Both the camera and wrapped HUD chips must have this frame's bounds.
            (project_world_text, fade_passed_signs)
                .chain()
                .after(CameraUpdateSystems)
                .after(TransformSystems::Propagate)
                .after(UiSystems::Layout)
                .before(UiSystems::PostLayout)
                .before(VisibilitySystems::VisibilityPropagate)
                .run_if(in_state(AppState::Match)),
        );
}

fn sync_readouts(
    mut commands: Commands,
    game: Res<Match>,
    theme: Res<UiTheme>,
    mut views: ReadoutViews,
) {
    let mut existing = Vec::new();
    for (entity, view, children, mut anchor) in &mut views.roots {
        let Some(squad) = deck_readout_squad(&game, view.0) else {
            commands.entity(entity).despawn();
            continue;
        };
        let Some((_, transform)) = views.squads.iter().find(|(view, _)| view.0 == squad.id) else {
            commands.entity(entity).despawn();
            continue;
        };
        anchor.set_if_neq(OverlayAnchor(transform.translation));
        existing.push(squad.id);
        let paint = ReadoutPaint::new(&game, squad);
        for child in children.iter() {
            if let Ok((mut count, mut label)) = views.living_labels.get_mut(child)
                && count.0 != paint.living
            {
                count.0 = paint.living;
                label.0 = paint.living.to_string();
            }
        }
        for (segment, node, mut color) in &mut views.segments {
            if segment.0 == squad.id {
                set_width(node, paint.segment_width(segment.1));
                color.set_if_neq(BackgroundColor(paint.health_color));
            }
        }
        for (fill, node, mut color) in &mut views.suppression {
            if fill.0 == squad.id {
                set_width(node, paint.suppression_width);
                color.set_if_neq(BackgroundColor(paint.suppression_color));
            }
        }
        for (label, node) in &mut views.pinned_labels {
            if label.0 == squad.id {
                set_display(node, paint.pinned_display);
            }
        }
        for (label_id, node, mut label) in &mut views.cover_labels {
            if label_id.0 != squad.id {
                continue;
            }
            set_display(node, paint.cover_display());
            if label.0 != paint.cover_text {
                label.0 = paint.cover_text.to_owned();
            }
        }
    }
    for (view, transform) in &views.squads {
        let Some(squad) = deck_readout_squad(&game, view.0) else {
            continue;
        };
        if !existing.contains(&squad.id) {
            commands.spawn(readout_bundle(
                squad.id,
                transform.translation,
                ReadoutPaint::new(&game, squad),
                theme.font(UiFont::Mono, UiTheme::HUD_SMALL_PX),
            ));
        }
    }
}

fn deck_readout_squad(game: &Match, id: SquadId) -> Option<&Squad> {
    let squad = game.sim.squad(id)?;
    // The battle presents the Deck layer until the Underside view lands.
    (matches!(
        squad.place,
        Place::Ground {
            layer: Layer::Deck,
            ..
        }
    ) && game.sim.sees(game.human, id)
        && has_living_soldier(game, squad))
    .then_some(squad)
}

/// The UI lays out every node that was written, also with the value it had.
fn set_width(node: Mut<Node>, width: Val) {
    node.map_unchanged(|node| &mut node.width).set_if_neq(width);
}

fn set_display(node: Mut<Node>, display: Display) {
    node.map_unchanged(|node| &mut node.display)
        .set_if_neq(display);
}

struct ReadoutPaint {
    living: u8,
    health_segments: f32,
    health_color: Color,
    suppression_width: Val,
    suppression_color: Color,
    pinned_display: Display,
    cover_text: &'static str,
}

impl ReadoutPaint {
    fn new(game: &Match, squad: &Squad) -> Self {
        let sim = &game.sim;
        let unit = sim.data().unit(squad.unit);
        let state = readout::readout(
            squad,
            unit,
            sim.cover(squad.id),
            &sim.data().balance.suppression,
        );
        let (pinned_display, suppression_color) = if state.pinned {
            (Display::Flex, UiTheme::PINNED)
        } else {
            (Display::None, UiTheme::WARNING)
        };
        Self {
            living: squad.living(unit),
            health_segments: state.health * f32::from(unit.soldiers),
            health_color: if squad.seat == game.human {
                UiTheme::OWN_HEALTH
            } else {
                UiTheme::ENEMY_HEALTH
            },
            suppression_width: Val::Percent(state.suppression * 100.0),
            suppression_color,
            pinned_display,
            cover_text: match state.cover {
                Cover::None => "",
                Cover::Low => text::COVER_LOW,
                Cover::High => text::COVER_HIGH,
            },
        }
    }

    fn segment_width(&self, index: u8) -> Val {
        let part = (self.health_segments - f32::from(index)).clamp(0.0, 1.0);
        Val::Px(READOUT_SEGMENT_WIDTH * part)
    }

    fn cover_display(&self) -> Display {
        if self.cover_text.is_empty() {
            Display::None
        } else {
            Display::Flex
        }
    }
}

fn readout_bundle(id: SquadId, anchor: Vec3, paint: ReadoutPaint, mono: TextFont) -> impl Bundle {
    let segment = |index| {
        (
            ReadoutSegment(id, index),
            Node {
                width: paint.segment_width(index),
                height: Val::Px(5.0),
                ..default()
            },
            BackgroundColor(paint.health_color),
            Pickable::IGNORE,
        )
    };
    let mut pinned_font = mono.clone();
    pinned_font.font_size = FontSize::Px(9.0);
    let mut suppression_track = Node {
        width: Val::Px(READOUT_WIDTH),
        height: Val::Px(5.0),
        ..default()
    };
    let track_surface = surface(
        &SurfaceSpec {
            radius_px: 2.0,
            ..Elevation::Flush.spec()
        },
        &mut suppression_track,
    );
    (
        ReadoutView(id),
        OverlayAnchor(anchor),
        hud_chip(Node {
            position_type: PositionType::Absolute,
            width: Val::Px(READOUT_ROOT_WIDTH),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            padding: UiRect {
                right: Val::Px(16.0),
                ..UiRect::axes(Val::Px(4.0), Val::Px(2.0))
            },
            row_gap: Val::Px(2.0),
            ..default()
        }),
        UiTransform::from_translation(Val2::percent(-50.0, 0.0)),
        Visibility::Hidden,
        Pickable::IGNORE,
        DespawnOnExit(AppState::Match),
        children![
            (
                PinnedLabel(id),
                Text::new(text::PINNED),
                pinned_font,
                TextColor(UiTheme::PINNED),
                Pickable::IGNORE,
                Node {
                    display: paint.pinned_display,
                    ..default()
                }
            ),
            (
                HealthBar,
                Node {
                    width: Val::Px(READOUT_WIDTH),
                    height: Val::Px(5.0),
                    flex_direction: FlexDirection::Row,
                    column_gap: Val::Px(READOUT_SEGMENT_GAP),
                    ..default()
                },
                Pickable::IGNORE,
                children![segment(0), segment(1), segment(2), segment(3), segment(4)]
            ),
            (
                SuppressionBar,
                suppression_track,
                track_surface,
                Pickable::IGNORE,
                children![(
                    SuppressionFill(id),
                    Node {
                        width: paint.suppression_width,
                        height: Val::Percent(100.0),
                        ..default()
                    },
                    BackgroundColor(paint.suppression_color),
                    Pickable::IGNORE
                )]
            ),
            (
                LivingLabel(paint.living),
                Node {
                    position_type: PositionType::Absolute,
                    right: Val::Px(4.0),
                    bottom: Val::Px(2.0),
                    ..default()
                },
                Text::new(paint.living.to_string()),
                mono.clone(),
                LineHeight::Px(12.0),
                TextColor(UiTheme::PRIMARY_TEXT),
                Pickable::IGNORE
            ),
            (
                CoverLabel(id),
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(-COVER_OVERHANG),
                    top: Val::Px(9.0),
                    width: Val::Px(10.0),
                    height: Val::Px(10.0),
                    display: paint.cover_display(),
                    ..default()
                },
                Text::new(paint.cover_text),
                mono,
                TextColor(UiTheme::SECONDARY_TEXT),
                Pickable::IGNORE
            )
        ],
    )
}

fn read_combat_events(
    mut commands: Commands,
    game: Res<Match>,
    mut events: MessageReader<SimEventMsg>,
    mut ping_log: ResMut<PingLog>,
    seconds: Res<EffectSeconds>,
    roots: Query<&PingView>,
) {
    let now = seconds.0;
    for message in events.read() {
        if !message.known_to_human {
            continue;
        }
        match message.event {
            SimEvent::UnderAttack { seat, what } if seat == game.human => {
                if roots.iter().any(|ping| ping.0 == what) {
                    continue;
                }
                if let Some(point) = visible_target_pos(&game, what)
                    && ping_log.should_ping(what, now)
                {
                    info!("Ping: under attack {what:?}");
                    commands.spawn((
                        PingView(what),
                        ExpiringPing(now + readout::PING_SHOWN_S),
                        OverlayAnchor(to_world(point)),
                        Node {
                            position_type: PositionType::Absolute,
                            width: Val::Px(PING_SIZE),
                            height: Val::Px(PING_SIZE),
                            border: UiRect::all(Val::Px(2.0)),
                            ..default()
                        },
                        BorderColor::all(UiTheme::DANGER),
                        UiTransform::from_translation(Val2::percent(-50.0, -50.0)),
                        Pickable::IGNORE,
                        DespawnOnExit(AppState::Match),
                    ));
                }
            }
            SimEvent::VolleyFired { squad, target } => {
                let Some(shooter) = game.sim.squad(squad) else {
                    continue;
                };
                if !game.sim.sees(game.human, squad) {
                    continue;
                }
                let Some(to) = visible_target_pos(&game, target) else {
                    continue;
                };
                commands.spawn((
                    TracerView {
                        from: to_world(game.sim.world_pos(shooter)),
                        to: to_world(to),
                        expires_at: now + TRACER_SHOWN_S,
                    },
                    Node {
                        position_type: PositionType::Absolute,
                        height: Val::Px(2.0),
                        ..default()
                    },
                    BackgroundColor(if shooter.seat == game.human {
                        UiTheme::OWN_HEALTH
                    } else {
                        UiTheme::ENEMY_HEALTH
                    }),
                    UiTransform::IDENTITY,
                    Visibility::Hidden,
                    Pickable::IGNORE,
                    DespawnOnExit(AppState::Match),
                ));
            }
            _ => {}
        }
    }
}

fn visible_target_pos(game: &Match, target: Target) -> Option<Pos3> {
    let sim = &game.sim;
    match target {
        Target::Squad(id) if sim.sees(game.human, id) => {
            sim.squad(id).map(|squad| sim.world_pos(squad))
        }
        Target::Pylon(id) => {
            // Pylons are public map features, even on a fog-shaded deck.
            let anchor = sim.anchors().get(usize::from(id.0))?;
            if !sim.sections()[usize::from(anchor.section.0)].attached() {
                return None;
            }
            let island = &sim.islands()[usize::from(anchor.island.0)];
            Some(Pos3 {
                x: island.centre.x + anchor.pos.x,
                y: island.centre.y + anchor.pos.y,
                alt: island.deck_alt,
            })
        }
        _ => None,
    }
}

fn count_effect_seconds(clock: Res<Time<Virtual>>, mut seconds: ResMut<EffectSeconds>) {
    seconds.0 += clock.delta_secs();
}

fn expire_overlays(
    mut commands: Commands,
    seconds: Res<EffectSeconds>,
    tracers: Query<(Entity, &TracerView)>,
    pings: Query<(Entity, &ExpiringPing)>,
) {
    for (entity, tracer) in &tracers {
        if seconds.0 >= tracer.expires_at {
            commands.entity(entity).despawn();
        }
    }
    for (entity, ping) in &pings {
        if seconds.0 >= ping.0 {
            commands.entity(entity).despawn();
        }
    }
}

type RingQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static ChildOf,
        &'static Mesh3d,
        &'static GlobalTransform,
        &'static Visibility,
        &'static RenderLayers,
    ),
    (With<SelectionRing>, Without<Node>),
>;

#[derive(SystemParam)]
struct SelectionRings<'w, 's> {
    selection: Res<'w, Selection>,
    meshes: Res<'w, Assets<Mesh>>,
    squads: Query<'w, 's, (&'static SquadView, &'static Visibility), Without<Node>>,
    rings: RingQuery<'w, 's>,
}

impl SelectionRings<'_, '_> {
    fn projected_bounds(
        &self,
        camera: &Camera,
        eye: &GlobalTransform,
        viewport: Rect,
        scale: f32,
    ) -> Vec<Rect> {
        // Sync has already oriented and scaled each deck or close-view annulus.
        let mut occupied = Vec::new();
        let view = Rect::from_corners(Vec2::ZERO, viewport.size() / scale);
        for (parent, mesh, transform, visibility, layers) in &self.rings {
            let Ok((squad, squad_visibility)) = self.squads.get(parent.parent()) else {
                continue;
            };
            if *visibility == Visibility::Hidden
                || *squad_visibility == Visibility::Hidden
                || !layers.intersects(&RenderLayers::default())
                || !self.selection.0.contains(&squad.0)
            {
                continue;
            }
            if let Some(vertices) = self
                .meshes
                .get(&mesh.0)
                .and_then(|mesh| mesh.attribute(Mesh::ATTRIBUTE_POSITION))
                .and_then(|positions| positions.as_float3())
            {
                let mut bounds = Rect::EMPTY;
                for &vertex in vertices {
                    let world = transform.transform_point(Vec3::from_array(vertex));
                    if let Ok(point) = camera.world_to_viewport(eye, world) {
                        bounds = bounds.union_point((point - viewport.min) / scale);
                    }
                }
                // A visible arc can outlive its anchor at the viewport edge.
                let bounds = bounds.intersect(view);
                if !bounds.is_empty() {
                    occupied.push(Rect::from_corners(bounds.min.floor(), bounds.max.ceil()));
                }
            }
        }
        occupied
    }
}

fn project_overlays(
    cameras: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    scale: Option<Res<UiScale>>,
    (game, clock): (Res<Match>, Res<Time<Virtual>>),
    (rings, frame_rate): (SelectionRings, crate::frame_rate::Readout),
    (mut readouts, mut bounds): (ReadoutOverlayQuery, ResMut<ReadoutBounds>),
    mut pings: PingOverlayQuery,
    mut tracers: TracerOverlayQuery,
) {
    let frame_rate = crate::frame_rate::visible_bounds(&frame_rate);
    let camera = cameras
        .single()
        .ok()
        .and_then(|(camera, transform)| Some((camera, transform, camera.logical_viewport_rect()?)));
    let scale = scale.as_deref().map_or(1.0, |scale| scale.0);
    let mut rows = Vec::new();
    for (entity, view, anchor, _, mut visibility) in &mut readouts {
        if let Some((camera, transform, viewport)) = camera
            && scale.is_finite()
            && scale > 0.0
            && let Ok(point) = camera.world_to_viewport(transform, anchor.0)
            && viewport.contains(point)
        {
            rows.push((view.0, entity, (point - viewport.min) / scale));
            visibility.set_if_neq(Visibility::Inherited);
        } else {
            visibility.set_if_neq(Visibility::Hidden);
        }
    }
    *bounds = ReadoutBounds::default();
    if let Some((camera, eye, viewport)) = camera
        && !rows.is_empty()
    {
        let mut occupied = rings.projected_bounds(camera, eye, viewport, scale);
        occupied.extend(frame_rate);
        let painted = layout_readouts(
            &mut rows,
            &rings.selection.0,
            viewport.size() / scale,
            scale,
            occupied,
            |id| game.sim.cover(id) != Cover::None,
        );
        for ((id, _, _), painted) in rows.iter().zip(painted) {
            if is_walking(&game, *id) {
                bounds.walking.push(painted);
            } else {
                bounds.standing.push(painted);
            }
        }
        for (_, entity, position) in rows {
            let (_, _, _, mut node, _) = readouts.get_mut(entity).unwrap();
            let corner = [Val::Px(position.x), Val::Px(position.y)];
            if [node.left, node.top] != corner {
                [node.left, node.top] = corner;
            }
        }
    }
    for (anchor, mut node, mut transform_ui, mut visibility) in &mut pings {
        let position = camera.and_then(|(camera, transform, viewport)| {
            if !scale.is_finite() || scale <= 0.0 {
                return None;
            }
            // Use the same UI pixels for the bounds and the ping's size.
            let size = viewport.size() / scale;
            if !size.is_finite() || size.min_element() <= 0.0 {
                return None;
            }
            let point =
                (camera.world_to_viewport(transform, anchor.0).ok()? - viewport.min) / scale;
            if !point.is_finite() {
                return None;
            }
            let centre = Vec2::from_array(readout::clamp_to_view(
                point.to_array(),
                size.to_array(),
                PING_SIZE * 0.5,
            ));
            let ping = Rect::from_center_size(centre, Vec2::splat(PING_SIZE));
            Some(centre + crate::frame_rate::readout_shift(ping, frame_rate))
        });
        if let Some(point) = position {
            node.left = Val::Px(point.x);
            node.top = Val::Px(point.y);
            transform_ui.translation = Val2::percent(-50.0, -50.0);
            visibility.set_if_neq(
                if ((clock.elapsed_secs() * 8.0).floor() as u32).is_multiple_of(2) {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                },
            );
        } else {
            visibility.set_if_neq(Visibility::Hidden);
        }
    }
    for (tracer, mut node, mut transform_ui, mut visibility) in &mut tracers {
        let line = camera.and_then(|(camera, transform, viewport)| {
            let from = camera.world_to_viewport(transform, tracer.from).ok()? - viewport.min;
            let to = camera.world_to_viewport(transform, tracer.to).ok()? - viewport.min;
            Some((from / scale, to / scale))
        });
        if let Some((from, to)) = line {
            let delta = to - from;
            node.left = Val::Px((from.x + to.x) * 0.5);
            node.top = Val::Px((from.y + to.y) * 0.5);
            node.width = Val::Px(delta.length());
            transform_ui.translation = Val2::percent(-50.0, -50.0);
            transform_ui.rotation = Rot2::radians(delta.y.atan2(delta.x));
            visibility.set_if_neq(Visibility::Inherited);
        } else {
            visibility.set_if_neq(Visibility::Hidden);
        }
    }
}

fn layout_readouts(
    rows: &mut [(SquadId, Entity, Vec2)],
    selected: &[SquadId],
    view_size: Vec2,
    scale: f32,
    mut occupied: Vec<Rect>,
    has_cover: impl Fn(SquadId) -> bool,
) -> Vec<Rect> {
    rows.sort_unstable_by_key(|(id, _, _)| (!selected.contains(id), *id));
    let offset = Vec2::Y * readout_top_offset(scale);
    // Even a lone chip can cross a compact selection marker after clamping.
    for &(id, _, point) in rows.iter() {
        if selected.contains(&id) {
            let diameter = 2.0 * SELECTION_MARKER_RADIUS_PX / scale;
            occupied.push(Rect::from_center_size(point, Vec2::splat(diameter)));
        }
    }
    // Expand obstacles by the opposite edge of the shadow so we can still clamp
    // the face to the viewport and pack neighbouring chips face to face.
    let (before, after) = readout_shadow_extents();
    for obstacle in &mut occupied {
        obstacle.min -= after;
        obstacle.max += before;
    }
    let mut painted = Vec::with_capacity(rows.len());
    for (id, _, point) in rows {
        // The badge extends only to the left. Keep the chip centred on its squad.
        let extra = if has_cover(*id) { COVER_OVERHANG } else { 0.0 };
        let size = Vec2::new(READOUT_ROOT_WIDTH + extra, READOUT_ROOT_HEIGHT);
        let half_width = Vec2::X * (size.x * 0.5);
        let chip_shift = Vec2::X * (extra * 0.5);
        let anchor = *point + offset - chip_shift;
        let limit = (view_size - size).max(Vec2::ZERO);
        let origin = (anchor - half_width).clamp(Vec2::ZERO, limit);
        let mut bounds = Rect::from_corners(origin, origin + size);
        if occupied
            .iter()
            .any(|other| !bounds.intersect(*other).is_empty())
        {
            // Beyond three rows, keep the chip near its squad even if space runs out.
            let reach = 3.0 * size.y;
            let search = bounds.inflate(reach);
            let nearby = occupied
                .iter()
                .copied()
                .filter(|other| !search.intersect(*other).is_empty())
                .collect::<Vec<_>>();
            if let Some(free) = place_label(anchor, size, view_size, &nearby)
                && free.min.distance(origin) <= reach
            {
                bounds = free;
            }
        }
        *point = bounds.min + half_width + chip_shift;
        occupied.push(bounds);
        // The shadow starts at the chip face, not the protruding cover badge.
        let face_min = bounds.min + Vec2::X * extra;
        painted.push(Rect::from_corners(
            bounds.min.min(face_min - before),
            bounds.max + after,
        ));
    }
    painted
}

fn readout_top_offset(scale: f32) -> f32 {
    let (before, _) = readout_shadow_extents();
    READOUT_RING_CLEARANCE_PX / scale + before.y
}

fn readout_shadow_extents() -> (Vec2, Vec2) {
    let mut before = Vec2::ZERO;
    let mut after = Vec2::ZERO;
    for shadow in Elevation::Chip.spec().shadows {
        // Bevy extends each side by three blur radii and scales spread by aspect.
        let aspect = Vec2::new(1.0, READOUT_ROOT_HEIGHT / READOUT_ROOT_WIDTH);
        let margin = Vec2::splat(3.0 * shadow.blur_px) + aspect * (shadow.spread_px * 0.5);
        let offset = Vec2::Y * shadow.y_px;
        before = before.max(margin - offset);
        after = after.max(margin + offset);
    }
    (before, after)
}

fn spawn_hud(
    mut commands: Commands,
    game: Res<Match>,
    theme: Res<UiTheme>,
    assets: Res<AssetServer>,
    weighing: Option<Res<Weighing>>,
) {
    let size = UiTheme::HUD_TEXT_PX;
    let top_row = commands
        .spawn(edge_hud_row(Val::Px(HUD_INSET_PX), Val::Auto))
        .id();
    let tide_chip = commands
        .spawn((
            ChildOf(top_row),
            TideChip,
            hud_chip(Node {
                max_width: Val::Percent(100.0),
                flex_wrap: FlexWrap::Wrap,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                padding: HUD_STRIP_PADDING,
                column_gap: Val::Px(16.0),
                row_gap: Val::Px(2.0),
                ..default()
            }),
            Pickable::IGNORE,
            children![
                (
                    TideClockText,
                    hud_text(
                        String::new(),
                        theme.font(UiFont::Mono, size),
                        UiTheme::PRIMARY_TEXT,
                    ),
                ),
                (
                    NextPeakText,
                    hud_text(
                        String::new(),
                        theme.font(UiFont::Mono, size),
                        UiTheme::SECONDARY_TEXT,
                    ),
                ),
            ],
        ))
        .id();
    if weighing.is_some() {
        commands.spawn((
            ChildOf(tide_chip),
            TimeLeftText,
            hud_text(
                String::new(),
                theme.font(UiFont::Mono, size),
                UiTheme::PRIMARY_TEXT,
            ),
        ));
    }

    // The row lets clicks through between the buttons, as the rest of the strip does.
    let time_row = commands
        .spawn((ChildOf(tide_chip), button_row(), Pickable::IGNORE))
        .id();
    for button in TimeButton::ALL {
        spawn_time_button(
            &mut commands,
            time_row,
            BattleTimeButton(button),
            button,
            button.number(speed_name),
            &theme,
            &assets,
        )
        .observe(press_time_button);
    }

    commands.spawn((
        AttackMoveHint,
        edge_hud_row(Val::Auto, Val::Px(BOTTOM_HINT_PX)),
        Visibility::Hidden,
        children![(
            AttackMoveHintText,
            bottom_hint(text::ATTACK_MOVE_HINT, &theme)
        )],
    ));
    commands.spawn((
        PausedStart,
        edge_hud_row(Val::Auto, Val::Px(PAUSED_START_BOTTOM_PX)),
        Visibility::Hidden,
        children![(PausedStartText, bottom_hint("", &theme))],
    ));
    // Not a row the island names step aside for, as it comes and goes: nothing moves for it. It is
    // drawn over a name instead.
    commands.spawn((
        UnreachableLine,
        screen_row(Val::Auto, Val::Px(UNREACHABLE_BOTTOM_PX)),
        GlobalZIndex(1),
        Visibility::Hidden,
        children![(
            UnreachableLineText,
            bottom_hint(text::CANT_GET_THERE, &theme)
        )],
    ));

    for island in game.sim.islands().iter().filter(|island| !island.swallowed) {
        let label = text::altitude_label(&island.name, island.deck_alt);
        let (name, altitude) = label.split_at(island.name.len());
        commands.spawn((
            IslandLabel(island.id),
            WorldText::new(label_point(island), 0.0).components(),
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            hud_text(
                name.to_owned(),
                theme.font(UiFont::Body, size),
                UiTheme::PRIMARY_TEXT,
            ),
            children![(
                TextSpan::new(altitude),
                theme.font(UiFont::Mono, size),
                TextColor(UiTheme::PRIMARY_TEXT),
                Pickable::IGNORE,
            )],
        ));
    }
}

// The scene key hint is a root. Preview panels are exclusions inside a scroll container.
type SceneHints<'w, 's> = Query<
    'w,
    's,
    (
        &'static Node,
        &'static ComputedNode,
        &'static UiGlobalTransform,
        &'static mut UiTransform,
    ),
    (
        With<crate::widgets::WorldAnchorExclusion>,
        Without<ChildOf>,
        Without<EdgeHudRow>,
    ),
>;

fn position_top_hud(
    readout: crate::frame_rate::Readout,
    chips: Query<(&ChildOf, &ComputedNode, &UiGlobalTransform), With<TideChip>>,
    mut rows: Query<&mut Node, With<EdgeHudRow>>,
    mut hints: SceneHints,
) {
    let frame_rate = crate::frame_rate::visible_bounds(&readout);
    let mut obstacles = Vec::from_iter(frame_rate);
    for (parent, measured, centre) in &chips {
        let Ok(mut row) = rows.get_mut(parent.parent()) else {
            continue;
        };
        let face = crate::widgets::ui_rect(measured, centre);
        let top = if frame_rate.is_some_and(|line| overlaps_columns(face, line)) {
            crate::frame_rate::BELOW_READOUT_PX
        } else {
            HUD_INSET_PX
        };
        obstacles.push(Rect::from_corners(
            Vec2::new(face.min.x, top),
            Vec2::new(face.max.x, top + face.height()),
        ));
        if row.top != px(top) {
            row.top = px(top);
        }
    }

    for (node, measured, centre, mut transform) in &mut hints {
        let Val::Px(top) = node.top else { continue };
        let hint = crate::widgets::ui_rect(measured, centre);
        let offset = obstacles
            .iter()
            .filter(|&&bounds| overlaps_columns(hint, bounds))
            .map(|bounds| bounds.max.y + crate::frame_rate::GAP_PX - top)
            .fold(0.0, f32::max);
        if transform.translation.y != px(offset) {
            transform.translation.y = px(offset);
        }
    }
}

/// A row of the HUD that the island names keep off.
fn edge_hud_row(top: Val, bottom: Val) -> impl Bundle {
    (EdgeHudRow, screen_row(top, bottom))
}

/// A row across the screen that centres what it holds.
fn screen_row(top: Val, bottom: Val) -> impl Bundle {
    (
        Node {
            position_type: PositionType::Absolute,
            top,
            bottom,
            left: Val::Px(HUD_INSET_PX),
            right: Val::Px(HUD_INSET_PX),
            justify_content: JustifyContent::Center,
            ..default()
        },
        Pickable::IGNORE,
        DespawnOnExit(AppState::Match),
    )
}

fn hud_chip(mut node: Node) -> (Node, Surface) {
    let surface = Elevation::Chip.components(&mut node);
    (node, surface)
}

/// A line of words at the bottom of the screen that lets clicks through.
fn bottom_hint(words: &str, theme: &UiTheme) -> impl Bundle {
    (
        // No width limit: the row shrinks the line to fit. Bevy would resolve a percentage on a
        // padded text inside the padding, take the padding off again and size the box for words
        // that wrap although they do not.
        hud_chip(Node {
            padding: HUD_STRIP_PADDING,
            ..default()
        }),
        Text::new(words),
        theme.font(UiFont::Body, UiTheme::HUD_TEXT_PX),
        TextColor(UiTheme::PRIMARY_TEXT),
        TextLayout::justify(Justify::Center),
        Pickable::IGNORE,
    )
}

fn sync_paused_start(
    (game, pace): (Res<Match>, Res<BattlePace>),
    bindings: Res<Bindings<Action>>,
    mut line: Single<&mut Visibility, With<PausedStart>>,
    mut words: Single<&mut Text, With<PausedStartText>>,
) {
    let waits = pace.is_paused() && !game.has_begun();
    line.set_if_neq(if waits {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    let play = key_cap(bindings.binding(Action::HomePause));
    words.set_if_neq(Text::new(text::paused_start(&play)));
}

/// The time counts in a pause too, and ends with the battle.
fn sync_unreachable_line(
    time: Res<Time<Real>>,
    game: Res<Match>,
    mut notice: ResMut<UnreachableNotice>,
    mut line: Single<&mut Visibility, With<UnreachableLine>>,
) {
    if game.sim.outcome().is_some() {
        notice.dismiss();
    }
    line.set_if_neq(if notice.is_shown() {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    notice.pass(time.delta());
}

/// A press on the lit 2x or 3x goes back to normal speed, as beside Home's date.
fn press_time_button(
    activate: On<Activate>,
    buttons: Query<&BattleTimeButton>,
    mut pace: ResMut<BattlePace>,
) {
    let Ok(&BattleTimeButton(button)) = buttons.get(activate.entity) else {
        return;
    };
    match button {
        TimeButton::PausePlay => pace.toggle_pause(),
        lit if lit.speed() == pace.speed() => pace.run_at(HomeSpeed::One),
        faster => pace.run_at(faster.speed()),
    }
}

/// Every button is grey once the battle has ended, and while the Pause menu or Settings hold it.
fn light_time_buttons(
    (game, pace): (Res<Match>, Res<BattlePace>),
    phase: Option<Res<State<MatchPhase>>>,
    settings: Option<Res<SettingsOpen>>,
    mut buttons: UnlitButtons<BattleTimeButton>,
    mut commands: Commands,
) {
    let held = game.sim.outcome().is_some() || settings.is_some() || !pause_closed(phase);
    light_buttons(&mut buttons, &mut commands, |&BattleTimeButton(button)| {
        ButtonLight {
            lit: !held && button.speed() == pace.speed(),
            grey: held,
        }
    });
}

fn draw_time_signs(
    pace: Res<BattlePace>,
    buttons: LitButtons<BattleTimeButton>,
    mut signs: TimeSigns,
) {
    for (entity, &BattleTimeButton(button), &skin, grey) in &buttons {
        signs.draw(entity, button, pace.speed(), skin, grey);
    }
}

fn fit_time_buttons(
    buttons: Query<(Entity, &BattleTimeButton, &ComputedUiRenderTargetInfo)>,
    mut nodes: TimeButtonNodes,
) {
    for (entity, &BattleTimeButton(button), target) in &buttons {
        let room = if target.logical_size().y <= SHORT_VIEW_PX {
            ButtonRoom::Compact
        } else {
            ButtonRoom::Full
        };
        nodes.fit(entity, button, room);
    }
}

fn sync_attack_move_hint(
    mode: Res<OrderMode>,
    mut hint: Single<&mut Visibility, With<AttackMoveHint>>,
) {
    hint.set_if_neq(if *mode == OrderMode::AttackMove {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
}

/// A Weighing ends on time: the top bar says how long is left, to the second still running.
fn sync_time_left(
    game: Res<Match>,
    look: Res<HomeLook>,
    mut shown: Query<&mut Text, With<TimeLeftText>>,
) {
    let scenario = &game.log.setup.scenario;
    let Some(ending) = scenario.ending else {
        return;
    };
    let end = scenario.start_tick + ending.time_limit_s * TICK_HZ;
    let left = end
        .saturating_sub(game.sim.tick())
        .next_multiple_of(TICK_HZ);
    let line = look
        .text
        .line("travel.time_left")
        .replace("{time}", &text::clock(left));
    for mut shown in &mut shown {
        shown.set_if_neq(Text::new(line.clone()));
    }
}

fn hud_text(content: String, font: TextFont, ink: Color) -> impl Bundle {
    (
        Text::new(content),
        font,
        TextColor(ink),
        TextLayout::no_wrap(),
        Pickable::IGNORE,
    )
}

/// The tick on which the sea next stands at its highest, if it does before a match must end.
pub(crate) fn next_peak(sim: &Sim) -> Option<Tick> {
    let tick = sim.tick();
    let balance = &sim.data().balance;
    let hard_stop = balance.match_rules.hard_stop_s.saturating_mul(TICK_HZ);
    (tick < hard_stop)
        .then(|| tide::next_peak(&balance.tide, tick))
        .filter(|&peak| peak < hard_stop)
}

fn sync_hud(mut commands: Commands, game: Res<Match>, theme: Res<UiTheme>, mut views: HudViews) {
    let sim = &game.sim;
    let tick = sim.tick();
    let balance = &sim.data().balance;
    let tide_rules = &balance.tide;
    let next_peak = next_peak(sim);
    let size = UiTheme::HUD_TEXT_PX;
    set_text(
        &mut views.texts,
        *views.clock,
        format!(
            "{}  {}",
            text::clock(tick),
            text::tide_line(sim.tide_surface(), tide::phase(tide_rules, tick))
        ),
        size,
        UiTheme::PRIMARY_TEXT,
    );
    let notice = tide_rules.peak_notice_s.saturating_mul(TICK_HZ);
    let (size, ink) = if text::peak_is_near(tick, next_peak, notice) {
        (size * 1.5, UiTheme::WARNING)
    } else {
        (size, UiTheme::SECONDARY_TEXT)
    };
    set_text(
        &mut views.texts,
        *views.next_peak,
        text::next_peak_line(tick, next_peak),
        size,
        ink,
    );

    let islands = sim.islands();
    for (entity, &IslandLabel(id)) in &views.labels {
        if islands[usize::from(id.0)].swallowed {
            commands.entity(entity).despawn();
        }
    }

    for island in islands {
        let existing = views
            .floods
            .iter()
            .find_map(|(entity, badge)| (island.id == badge.0).then_some(entity));
        let contents = if island.swallowed {
            None
        } else {
            let ink = if island.flooded {
                UiTheme::WARNING
            } else {
                UiTheme::SECONDARY_TEXT
            };
            text::flood_badge(island.flooded, island.flooded_ticks, island.sealed)
                .map(|line| (line, ink))
        };
        sync_badge(
            &mut commands,
            &mut views.texts,
            &theme,
            existing,
            FloodBadge(island.id),
            WorldText::new(label_point(island), UiTheme::HUD_TEXT_PX + 6.0),
            contents,
        );
    }

    for section in sim.sections() {
        let existing = views
            .countdowns
            .iter()
            .find_map(|(entity, badge)| (section.id == badge.0).then_some(entity));
        let island = &islands[usize::from(section.island.0)];
        let contents = match section.state {
            SectionState::Countdown { ticks_left } if !island.swallowed => {
                let ink = if Tick::from(ticks_left) <= TICK_HZ {
                    UiTheme::DANGER
                } else {
                    UiTheme::WARNING
                };
                Some((text::countdown_badge(ticks_left), ink))
            }
            _ => None,
        };
        sync_badge(
            &mut commands,
            &mut views.texts,
            &theme,
            existing,
            CountdownBadge(section.id),
            WorldText::new(badge_point(island, section), 0.0),
            contents,
        );
    }
}

fn set_text(texts: &mut HudTextQuery, entity: Entity, content: String, size: f32, ink: Color) {
    let (mut text, mut font, mut color) = texts.get_mut(entity).expect("a HUD text entity");
    text.set_if_neq(Text::new(content));
    if font.font_size != FontSize::Px(size) {
        font.font_size = FontSize::Px(size);
    }
    // Its alpha stays: a flood badge is faint while a squad walks below it.
    color.set_if_neq(TextColor(ink.with_alpha(color.0.alpha())));
}

fn sync_badge(
    commands: &mut Commands,
    texts: &mut HudTextQuery,
    theme: &UiTheme,
    existing: Option<Entity>,
    marker: impl Component,
    anchor: WorldText,
    contents: Option<(String, Color)>,
) {
    let size = UiTheme::HUD_SMALL_PX;
    match (existing, contents) {
        (Some(entity), Some((line, ink))) => set_text(texts, entity, line, size, ink),
        (Some(entity), None) => commands.entity(entity).despawn(),
        (None, Some((line, ink))) => {
            commands.spawn((
                marker,
                anchor.components(),
                hud_chip(Node {
                    position_type: PositionType::Absolute,
                    padding: WORLD_BADGE_PADDING,
                    ..default()
                }),
                hud_text(line, theme.font(UiFont::Body, size), ink),
            ));
        }
        (None, None) => {}
    }
}

/// Whether a squad is on its march. Nobody is when a battle begins.
fn is_walking(game: &Match, id: SquadId) -> bool {
    let since_start = game.sim.tick() - game.log.setup.scenario.start_tick;
    game.sim
        .squad(id)
        .is_some_and(|squad| Tick::from(squad.still_ticks) < since_start.min(STANDS_AFTER))
}

/// How far each island's name on the screen lies from its own place.
#[derive(Resource, Default)]
struct NameShifts(BTreeMap<IslandId, NameShift>);

#[derive(Clone, Copy)]
struct NameShift {
    wanted: Vec2,
    shown: Vec2,
}

impl NameShifts {
    fn wanted(&self, island: IslandId) -> Option<Vec2> {
        self.0.get(&island).map(|shift| shift.wanted)
    }

    /// Takes a name's new shift and returns the one it shows this frame, at most `step_px` further
    /// on its way. A name that was not on the screen stands at once.
    fn follow(&mut self, island: IslandId, wanted: Vec2, step_px: f32) -> Vec2 {
        let shown = self
            .0
            .get(&island)
            .map_or(wanted, |last| last.shown.move_towards(wanted, step_px));
        self.0.insert(island, NameShift { wanted, shown });
        shown
    }

    fn keep_only(&mut self, islands: &[IslandId]) {
        self.0.retain(|island, _| islands.contains(island));
    }
}

/// The time a soft change has in this frame. With Reduce Motion it is done at once.
#[derive(SystemParam)]
struct MotionTime<'w> {
    time: Option<Res<'w, Time<Real>>>,
    reduced: Option<Res<'w, ReduceMotion>>,
}

impl MotionTime<'_> {
    fn seconds(&self) -> f32 {
        if self.reduced.as_ref().is_some_and(|reduced| reduced.on()) {
            return f32::INFINITY;
        }
        self.time
            .as_ref()
            .map_or(f32::INFINITY, |time| time.delta_secs())
    }
}

/// How the names move: where they stood, how long this frame is, and which a squad walks below.
#[derive(SystemParam)]
struct NameMotion<'w, 's> {
    shifts: ResMut<'w, NameShifts>,
    frame: MotionTime<'w>,
    passed: Query<'w, 's, &'static mut PassedUnder>,
}

/// A name's ink on its way to `wanted`.
fn faded(alpha: f32, wanted: f32, seconds: f32) -> f32 {
    let step = seconds * (1.0 - FAINT_NAME_ALPHA) / NAME_FADE_S;
    let way = wanted - alpha;
    if way.abs() <= step {
        wanted
    } else {
        alpha + step.copysign(way)
    }
}

type ChipPaint = (
    &'static mut BoxShadow,
    &'static mut BackgroundGradient,
    &'static mut BorderGradient,
);

/// Turns the words of every sign a squad walks below faint, and the chip of one that has a chip.
fn fade_passed_signs(
    frame: MotionTime,
    signs: Query<(Entity, &PassedUnder)>,
    spans: Query<&Children>,
    mut inks: Query<&mut TextColor>,
    mut chips: Query<ChipPaint, With<FloodBadge>>,
) {
    let seconds = frame.seconds();
    for (sign, passed) in &signs {
        let wanted = if passed.0 { FAINT_NAME_ALPHA } else { 1.0 };
        for part in std::iter::once(sign).chain(spans.iter_descendants(sign)) {
            let Ok(mut ink) = inks.get_mut(part) else {
                continue;
            };
            let alpha = faded(ink.0.alpha(), wanted, seconds);
            let faint = TextColor(ink.0.with_alpha(alpha));
            ink.set_if_neq(faint);
            if let Ok((mut shadow, mut fill, mut border)) = chips.get_mut(part) {
                let chip = faint_chip(alpha);
                shadow.set_if_neq(chip.shadow);
                fill.set_if_neq(chip.fill);
                border.set_if_neq(chip.border);
            }
        }
    }
}

/// A chip's surface with `alpha` of its paint left.
fn faint_chip(alpha: f32) -> Surface {
    let mut chip = Elevation::Chip.components(&mut Node::default());
    let faint = |color: Color| color.with_alpha(color.alpha() * alpha);
    for shadow in &mut chip.shadow.0 {
        shadow.color = faint(shadow.color);
    }
    for gradient in chip.fill.0.iter_mut().chain(&mut chip.border.0) {
        if let Gradient::Linear(linear) = gradient {
            for stop in &mut linear.stops {
                stop.color = faint(stop.color);
            }
        }
    }
    chip
}

fn project_world_text(
    cameras: Query<(&Camera, &GlobalTransform, &gt_camera::OrbitCamera)>,
    scale: Option<Res<UiScale>>,
    squads: ShownSquads,
    surfaces: Query<(&DeckSurface, &Transform)>,
    (game, hud, readouts): (Res<Match>, EdgeHudViews, Res<ReadoutBounds>),
    mut motion: NameMotion,
    mut texts: WorldTextQuery,
) {
    let Some((camera, eye, viewport)) = cameras
        .single()
        .ok()
        .filter(|(_, _, orbit)| orbit.0.distance > crate::camera::CLOSE_VIEW_M)
        .and_then(|(camera, eye, _)| Some((camera, eye, camera.logical_viewport_rect()?)))
    else {
        for (_, _, _, _, _, _, mut visibility) in &mut texts {
            visibility.set_if_neq(Visibility::Hidden);
        }
        motion.shifts.keep_only(&[]);
        return;
    };
    let scale = scale.as_deref().map_or(1.0, |scale| scale.0);
    let view_size = viewport.size() / scale;
    let project = |world_point| {
        let point = camera.world_to_viewport(eye, world_point).ok()?;
        viewport.contains(point).then_some(point)
    };
    let mut occupied = Vec::new();
    let frame_rate = crate::frame_rate::visible_bounds(&hud.frame_rate);
    if let Some(line) = frame_rate {
        occupied.push(line.inflate(WORLD_LABEL_GAP_PX));
    }
    for (children, visibility) in &hud.rows {
        if *visibility == Visibility::Hidden {
            continue;
        }
        for child in children.iter() {
            if let Ok((node, transform, shadows)) = hud.chips.get(child)
                && !node.is_empty()
            {
                occupied.push(
                    painted_hud_bounds(node, transform, shadows, view_size)
                        .inflate(WORLD_LABEL_GAP_PX),
                );
            }
        }
    }
    occupied.extend(
        readouts
            .standing
            .iter()
            .map(|bounds| bounds.inflate(WORLD_LABEL_GAP_PX)),
    );
    // Every standing squad in sight, not only a selected one: a name steps aside for it. One that
    // walks passes below the name, which would else be pushed along and swing back.
    let mut in_sight = Vec::new();
    let mut passing = readouts.walking.clone();
    for (squad, transform, visibility, pick) in &squads {
        if *visibility == Visibility::Hidden {
            continue;
        }
        let centre = transform.translation();
        let Some(point) = project(centre) else {
            continue;
        };
        let Ok(ray) = camera.viewport_to_world(eye, point) else {
            continue;
        };
        if ray_to_deck(ray, surfaces.iter())
            .is_some_and(|hit| (centre - ray.origin).dot(*ray.direction) > hit.distance)
        {
            continue;
        }
        let on_ui = |at: Vec2| (at - viewport.min) / scale;
        let figures = pick
            .and_then(|pick| pick.glyph)
            .map(|glyph| Rect::from_corners(on_ui(glyph.min), on_ui(glyph.max)));
        let bounds = squad_bounds(on_ui(point), figures, scale);
        if is_walking(&game, squad.0) {
            passing.push(bounds);
        } else {
            in_sight.push(bounds.inflate(WORLD_LABEL_GAP_PX));
        }
    }

    let mut labels = Vec::new();
    let mut floods = BTreeMap::new();
    for (entity, anchor, label, flood, measured, transform, mut visibility) in &mut texts {
        let Some(point) = project(anchor.point) else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        if measured.is_empty() {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        }
        let position = (point - viewport.min) / scale + Vec2::Y * anchor.offset_y;
        let projected = ProjectedWorldText {
            entity,
            position,
            size: measured.size() * measured.inverse_scale_factor(),
        };
        if let Some(label) = label {
            labels.push((label.0, projected));
        } else if let Some(flood) = flood {
            floods.insert(flood.0, projected);
        } else {
            let position = countdown_position(position, projected.size, frame_rate);
            set_world_text_position(measured, transform, visibility, Some(position));
        }
    }

    // Give islands a stable order and move each flood badge with its label.
    labels.sort_unstable_by_key(|(id, _)| *id);
    let mut placed = Vec::new();
    let step_px = motion.frame.seconds() * NAME_GLIDE_PX_PER_S;
    for (id, label) in labels {
        let flood = floods.remove(&id);
        let size = flood.as_ref().map_or(label.size, |flood| {
            label
                .size
                .max(flood.size + (flood.position - label.position))
        });
        let bounds = NamePlace::new(label.position, size, view_size).beside(
            motion.shifts.wanted(id),
            &occupied,
            &in_sight,
        );
        let position = bounds.map(|bounds| {
            placed.push(id);
            let wanted = Vec2::new(bounds.center().x, bounds.min.y) - label.position;
            label.position + motion.shifts.follow(id, wanted, step_px)
        });
        let (_, _, _, _, measured, transform, visibility) = texts.get_mut(label.entity).unwrap();
        set_world_text_position(measured, transform, visibility, position);
        let is_passed = position.is_some_and(|top| {
            let badge = flood
                .as_ref()
                .map(|flood| (top + flood.position - label.position, flood.size));
            std::iter::once((top, label.size))
                .chain(badge)
                .map(|(top, size)| NamePlace::new(top, size, view_size).at(Vec2::ZERO))
                .any(|sign| {
                    passing
                        .iter()
                        .any(|squad| !squad.intersect(sign).is_empty())
                })
        });
        let badge = flood.as_ref().map(|flood| flood.entity);
        for sign in std::iter::once(label.entity).chain(badge) {
            if let Ok(mut passed) = motion.passed.get_mut(sign) {
                passed.set_if_neq(PassedUnder(is_passed));
            }
        }
        if let Some(flood) = flood {
            let (_, _, _, _, measured, transform, visibility) =
                texts.get_mut(flood.entity).unwrap();
            let position = position.map(|position| position + (flood.position - label.position));
            set_world_text_position(measured, transform, visibility, position);
        }
        if let Some(bounds) = bounds
            && !bounds.is_empty()
        {
            occupied.push(bounds.inflate(WORLD_LABEL_GAP_PX));
        }
    }
    motion.shifts.keep_only(&placed);
}

/// An island's name of one size on one screen, and its own place above the island.
#[derive(Clone, Copy)]
struct NamePlace {
    top: Vec2,
    size: Vec2,
    view_size: Vec2,
}

impl NamePlace {
    fn new(top: Vec2, size: Vec2, view_size: Vec2) -> Self {
        Self {
            top,
            size,
            view_size,
        }
    }

    /// Where the name keeps off all signs and squads: its own place, or the spot it has (`last`,
    /// its shift from that place) unless a much nearer one is free, or the nearest one within
    /// reach. Without any it keeps off the signs alone.
    fn beside(self, last: Option<Vec2>, signs: &[Rect], squads: &[Rect]) -> Option<Rect> {
        let own = self.at(Vec2::ZERO);
        let reach = own.inflate(NAME_REACH_PX);
        let near: Vec<Rect> = signs
            .iter()
            .chain(squads)
            .filter(|other| !other.intersect(reach).is_empty())
            .copied()
            .collect();
        let is_free = |spot: Rect| near.iter().all(|other| other.intersect(spot).is_empty());
        let from_own = |spot: Rect| spot.min.distance(own.min);
        let within_reach = |spot: &Rect| from_own(*spot) <= NAME_REACH_PX;
        let held = || {
            last.map(|shift| self.at(shift))
                .filter(|&spot| self.is_on_screen(spot) && is_free(spot))
                .filter(within_reach)
        };
        let nearest = || self.clear_of(&near).filter(within_reach);
        let aside = || match held() {
            // No spot can be nearer by more than that.
            Some(held) if from_own(held) <= KEPT_SPOT_SLACK_PX => Some(held),
            Some(held) => nearest()
                .filter(|&spot| from_own(held) > from_own(spot) + KEPT_SPOT_SLACK_PX)
                .or(Some(held)),
            None => nearest(),
        };
        self.clear_of(&[])
            .filter(|&spot| is_free(spot))
            .or_else(aside)
            .or_else(|| self.clear_of(signs))
    }

    fn clear_of(self, occupied: &[Rect]) -> Option<Rect> {
        place_label(self.top, self.size, self.view_size, occupied)
    }

    fn at(self, shift: Vec2) -> Rect {
        let min = self.top + shift - Vec2::X * (self.size.x * 0.5);
        Rect::from_corners(min, min + self.size)
    }

    fn is_on_screen(self, spot: Rect) -> bool {
        spot.min.cmpge(Vec2::ZERO).all() && spot.max.cmple(self.view_size).all()
    }
}

/// What a squad itself covers: the marker at `centre` and, seen from afar, its figures.
fn squad_bounds(centre: Vec2, figures: Option<Rect>, scale: f32) -> Rect {
    let marker = Rect::from_center_size(
        centre,
        Vec2::splat(2.0 * SELECTION_MARKER_RADIUS_PX / scale),
    );
    figures.map_or(marker, |figures| marker.union(figures))
}

fn countdown_position(top: Vec2, size: Vec2, frame_rate: Option<Rect>) -> Vec2 {
    let badge = Rect::from_center_size(top + Vec2::Y * size.y * 0.5, size);
    top + crate::frame_rate::readout_shift(badge, frame_rate)
}

fn painted_hud_bounds(
    node: &ComputedNode,
    transform: &UiGlobalTransform,
    shadows: &BoxShadow,
    view_size: Vec2,
) -> Rect {
    let inverse_scale = node.inverse_scale_factor();
    let centre = transform.translation * inverse_scale;
    let size = node.size() * inverse_scale;
    let mut bounds = Rect::from_center_size(centre, size);
    for shadow in shadows
        .iter()
        .filter(|shadow| !shadow.color.is_fully_transparent())
    {
        let resolve = |value: Val, base| {
            value
                .resolve(1.0, base, view_size, node.em_size, node.rem_size)
                .unwrap_or(0.0)
        };
        // Match Bevy's shadow quad: spread follows the aspect ratio, with three blur radii per edge.
        let spread = resolve(shadow.spread_radius, size.x);
        let shadow_size = size * ((size.x + spread) / size.x);
        if shadow_size.min_element() <= 0.0 {
            continue;
        }
        let offset = Vec2::new(
            resolve(shadow.x_offset, size.x),
            resolve(shadow.y_offset, size.y),
        );
        let blur = resolve(shadow.blur_radius, size.x);
        bounds =
            bounds.union(Rect::from_center_size(centre + offset, shadow_size).inflate(3.0 * blur));
    }
    bounds
}

fn place_label(anchor: Vec2, size: Vec2, view_size: Vec2, occupied: &[Rect]) -> Option<Rect> {
    let limit = view_size - size;
    if limit.min_element() < 0.0 {
        return None;
    }
    let origin = (anchor - Vec2::X * (size.x * 0.5)).clamp(Vec2::ZERO, limit);
    let fits = |position: Vec2| {
        !occupied
            .iter()
            .any(|other| position.cmpgt(other.min - size).all() && position.cmplt(other.max).all())
    };
    let min = if fits(origin) {
        origin
    } else {
        // Try the edges on both axes so labels can move sideways in a crowded viewport.
        let mut xs = vec![origin.x];
        let mut ys = vec![origin.y];
        for other in occupied {
            xs.extend(
                [other.min.x - size.x, other.max.x]
                    .into_iter()
                    .filter(|x| (0.0..=limit.x).contains(x)),
            );
            ys.extend(
                [other.min.y - size.y, other.max.y]
                    .into_iter()
                    .filter(|y| (0.0..=limit.y).contains(y)),
            );
        }
        xs.into_iter()
            .flat_map(|x| ys.iter().map(move |&y| Vec2::new(x, y)))
            .filter(|&position| fits(position))
            .min_by(|a, b| {
                a.distance_squared(origin)
                    .total_cmp(&b.distance_squared(origin))
                    .then((a.x - origin.x).abs().total_cmp(&(b.x - origin.x).abs()))
                    .then(a.y.total_cmp(&b.y))
                    .then(a.x.total_cmp(&b.x))
            })?
    };
    Some(Rect::from_corners(min, min + size))
}

fn set_world_text_position(
    measured: &ComputedNode,
    mut transform: Mut<UiGlobalTransform>,
    mut visibility: Mut<Visibility>,
    position: Option<Vec2>,
) {
    if let Some(position) = position {
        // World text is a UI root. Apply its physical centre after layout has measured it.
        let centre = position / measured.inverse_scale_factor() + Vec2::Y * measured.size().y * 0.5;
        transform.set_if_neq(UiGlobalTransform::from_translation(centre));
        visibility.set_if_neq(Visibility::Inherited);
    } else {
        visibility.set_if_neq(Visibility::Hidden);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use af_sim::{
        Action, AnchorId, Cell, Command, Dest, Layer, Order, Refusal, Seat, Sim, data::GameData,
        trace::SquadSpawn,
    };
    use bevy::{
        camera::{CameraProjection, RenderTargetInfo, Viewport},
        ecs::system::RunSystemOnce,
        input::ButtonState,
        mesh::VertexAttributeValues,
        text::TextLayoutInfo,
        time::TimeUpdateStrategy,
        ui::InteractionDisabled,
        ui_widgets::ButtonPlugin,
        window::PrimaryWindow,
    };
    use gt_hud::FrameRateReadout;
    use gt_settings::{Binding, OpenSettings, Rebind};

    use super::*;
    use crate::convert::metres;
    use crate::driver::{Driver, LookAt};
    use crate::input::pointer_reaches_scene;
    use crate::pause::MatchPhase;
    use crate::script::{ScriptAct, ScriptEvent};
    use crate::tests::{
        FRAME, SKELETON_SCENARIO, Scratch, game_app, game_app_with, launch_app_with, mouse,
        sight_scenario, tap,
    };
    use crate::time_buttons::{BUTTON_PX, COMPACT_BUTTON_HEIGHT_PX, row_px};
    use crate::ui_feedback::Skin;
    use crate::ui_theme::ButtonLook;
    use crate::widgets::{
        WorldAnchorExclusion,
        ui_fixtures::{
            SCREEN, add_ui_layout, load_theme_fonts, open_the_screen, point_at, press_at,
            rect_on_screen, release, resize_view,
        },
    };
    use TimeButton::{Double, PausePlay, Triple};

    const FALL_SCENARIO: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../data/scenarios/sink_flood_and_fall.ron"
    );
    const FIREFIGHT_SCENARIO: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../data/scenarios/plateau_firefight.ron"
    );

    fn hud_app(scratch: &Scratch) -> App {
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

    fn text_of<C: Component>(app: &mut App) -> Vec<String> {
        let world = app.world_mut();
        let mut text = world
            .query_filtered::<(&Text, Option<&Children>), With<C>>()
            .iter(world)
            .map(|(root, children)| {
                let mut label = root.0.clone();
                if let Some(children) = children {
                    for child in children.iter() {
                        label.push_str(&world.get::<TextSpan>(child).unwrap().0);
                    }
                }
                label
            })
            .collect::<Vec<_>>();
        text.sort();
        text
    }

    fn assert_text_style<C: Component>(app: &mut App, role: UiFont, size: f32, color: Color) {
        let world = app.world_mut();
        let mut labels = world.query_filtered::<(&TextFont, &TextColor), With<C>>();
        let (font, ink) = labels.single(world).unwrap();
        assert_eq!(*font, world.resource::<UiTheme>().font(role, size));
        assert_eq!(ink.0, color);
    }

    /// Whether `see_through` takes the pointer's hit on `entity` away again: it does for a node
    /// with a tooltip of its own, and for a later part of such a node's words.
    fn is_seen_through(world: &World, entity: Entity) -> bool {
        let has_words = |node| world.get::<gt_settings::Tooltip>(node).is_some();
        if world.get::<Node>(entity).is_some() {
            return has_words(entity);
        }
        world.get::<TextSpan>(entity).is_some()
            && world
                .get::<ChildOf>(entity)
                .is_some_and(|line| has_words(line.parent()))
    }

    /// Nothing below is blocked, and a sign that is hovered has its hit taken away again.
    fn assert_ignores_pointer<C: Component>(app: &mut App) {
        let world = app.world_mut();
        let mut nodes = world.query_filtered::<Entity, With<C>>();
        let mut children = world.query::<&Children>();
        let children = children.query(world);
        for root in nodes.iter(world) {
            for entity in std::iter::once(root).chain(children.iter_descendants(root)) {
                let pickable = world.get::<Pickable>(entity);
                assert!(
                    pickable.is_some_and(|pickable| {
                        !pickable.should_block_lower
                            && (!pickable.is_hoverable || is_seen_through(world, entity))
                    }),
                    "{entity} takes the pointer: {pickable:?}"
                );
            }
        }
    }

    fn assert_surface(world: &World, entity: Entity, spec: SurfaceSpec) -> &Node {
        let mut expected_node = Node::default();
        let expected = surface(&spec, &mut expected_node);
        let node = world.get::<Node>(entity).unwrap();
        assert_eq!(node.border, expected_node.border);
        assert_eq!(node.border_radius, expected_node.border_radius);
        assert_eq!(
            world.get::<BackgroundGradient>(entity).unwrap().0,
            expected.fill.0
        );
        assert_eq!(
            world.get::<BorderGradient>(entity).unwrap().0,
            expected.border.0
        );
        assert_eq!(world.get::<BoxShadow>(entity).unwrap().0, expected.shadow.0);
        node
    }

    fn assert_world_badge<C: Component>(app: &mut App) {
        let world = app.world_mut();
        let entity = world
            .query_filtered::<Entity, With<C>>()
            .single(world)
            .unwrap();
        let node = assert_surface(world, entity, Elevation::Chip.spec());
        assert_eq!(node.position_type, PositionType::Absolute);
        assert_eq!(node.padding, UiRect::axes(Val::Px(5.0), Val::Px(2.0)));
        assert_ignores_pointer::<C>(app);
    }

    #[test]
    fn the_hud_has_a_clock_and_a_label_per_island_and_none_of_it_takes_the_pointer() {
        let scratch = Scratch::new("tide-hud");
        let mut app = hud_app(&scratch);
        advance(&mut app, 1);
        assert_eq!(
            text_of::<IslandLabel>(&mut app),
            [
                "Bellwether 420 m",
                "Gallow 420 m",
                "Lowbell 400 m",
                "Stillhold 460 m",
                "The Sink 340 m",
                "Torch 380 m",
                "Vigil 380 m",
            ]
        );
        assert_eq!(
            text_of::<TideClockText>(&mut app),
            ["00:00  Tide 120 m, low"]
        );
        assert_eq!(text_of::<NextPeakText>(&mut app), ["Next peak in 2:59"]);
        assert_ignores_pointer::<TideClockText>(&mut app);
        assert_ignores_pointer::<NextPeakText>(&mut app);
        assert_ignores_pointer::<IslandLabel>(&mut app);

        let world = app.world_mut();
        let strip = world
            .query_filtered::<&ChildOf, With<TideClockText>>()
            .single(world)
            .unwrap()
            .parent();
        assert_eq!(
            world
                .query_filtered::<&ChildOf, With<NextPeakText>>()
                .single(world)
                .unwrap()
                .parent(),
            strip,
        );
        let node = assert_surface(world, strip, Elevation::Chip.spec());
        assert_eq!(node.width, Val::Auto);
        assert_eq!(node.max_width, Val::Percent(100.0));
        assert_eq!(node.flex_wrap, FlexWrap::Wrap);
        assert_eq!(node.padding, UiRect::axes(Val::Px(12.0), Val::Px(5.0)));
        assert_eq!(world.get::<Pickable>(strip), Some(&Pickable::IGNORE));
        let row = world.get::<ChildOf>(strip).unwrap().parent();
        let node = world.get::<Node>(row).unwrap();
        assert_eq!(node.top, Val::Px(8.0));
        assert_eq!(node.left, Val::Px(8.0));
        assert_eq!(node.right, Val::Px(8.0));
        assert_eq!(node.justify_content, JustifyContent::Center);
        assert_eq!(world.get::<Pickable>(row), Some(&Pickable::IGNORE));
        assert!(world.get::<BackgroundGradient>(row).is_none());
        let mut labels =
            world.query_filtered::<(&Visibility, Option<&BackgroundGradient>), With<IslandLabel>>();
        for (visibility, fill) in labels.iter(world) {
            assert_eq!(*visibility, Visibility::Hidden);
            assert!(fill.is_none());
        }
    }

    #[test]
    fn attack_move_shows_a_padded_click_through_hint_at_the_bottom() {
        let scratch = Scratch::new("attack-move-hint");
        let mut app = game_app(&scratch, &["--scenario", SKELETON_SCENARIO]);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        app.update();
        let world = app.world_mut();
        let root = world
            .query_filtered::<Entity, With<AttackMoveHint>>()
            .single(world)
            .unwrap();
        let chip = world.get::<Children>(root).unwrap()[0];
        assert_eq!(world.get::<Visibility>(root), Some(&Visibility::Hidden));

        world.resource_mut::<Selection>().0.push(SquadId(1));
        tap(&mut app, KeyCode::KeyA);
        let world = app.world();
        assert_eq!(world.get::<Visibility>(root), Some(&Visibility::Inherited));
        assert_eq!(world.get::<Node>(root).unwrap().bottom, Val::Px(16.0));
        assert_eq!(world.get::<Text>(chip).unwrap().0, text::ATTACK_MOVE_HINT);
        let node = assert_surface(world, chip, Elevation::Chip.spec());
        assert_eq!(node.padding, UiRect::axes(Val::Px(12.0), Val::Px(5.0)));
        assert_ignores_pointer::<AttackMoveHint>(&mut app);

        app.world_mut().resource_mut::<Selection>().0.clear();
        app.update();
        assert_eq!(
            app.world().get::<Visibility>(root),
            Some(&Visibility::Hidden)
        );
    }

    #[test]
    fn an_island_label_tracks_the_camera_in_the_same_frame_and_hides_outside_the_view() {
        let scratch = Scratch::new("tide-hud-projection");
        let mut app = hud_app(&scratch);
        let world = app.world_mut();
        let (camera_entity, mut camera) = world
            .query_filtered::<(Entity, &mut Camera), With<Camera3d>>()
            .single_mut(world)
            .unwrap();
        camera.computed.target_info = Some(RenderTargetInfo {
            physical_size: UVec2::new(1_280, 720),
            scale_factor: 1.0,
        });
        camera.computed.clip_from_view = PerspectiveProjection {
            aspect_ratio: 1_280.0 / 720.0,
            ..default()
        }
        .get_clip_from_view();

        let label = world
            .query::<(Entity, &IslandLabel)>()
            .iter(world)
            .find_map(|(entity, id)| (id.0 == IslandId(0)).then_some(entity))
            .unwrap();
        world.get_mut::<ComputedNode>(label).unwrap().size = Vec2::new(100.0, 18.0);
        let look = |app: &mut App, x_m| {
            app.world_mut().write_message(LookAt {
                x_m,
                y_m: 0.0,
                distance_m: 300.0,
            });
            app.update();
        };
        let visible_x = |app: &App| {
            assert_eq!(
                app.world().get::<Visibility>(label),
                Some(&Visibility::Inherited)
            );
            app.world()
                .get::<UiGlobalTransform>(label)
                .unwrap()
                .translation
                .x
        };

        look(&mut app, -600.0);
        let start = visible_x(&app);
        let world = app.world();
        let camera = world.get::<Camera>(camera_entity).unwrap();
        let eye = world.get::<GlobalTransform>(camera_entity).unwrap();
        let anchor = world.get::<WorldText>(label).unwrap();
        let projected = camera.world_to_viewport(eye, anchor.point).unwrap();
        assert!((start - projected.x).abs() < 0.01);
        let label_transform = world.get::<UiGlobalTransform>(label).unwrap();
        assert!((label_transform.translation.y - 9.0 - projected.y).abs() < 0.01);

        look(&mut app, -570.0);
        let panned = visible_x(&app);
        assert!(panned > 0.0 && panned < start, "{start} -> {panned}");

        look(&mut app, 600.0);
        assert_eq!(
            app.world().get::<Visibility>(label),
            Some(&Visibility::Hidden)
        );

        look(&mut app, -600.0);
        visible_x(&app);
        app.world_mut().write_message(LookAt {
            x_m: -600.0,
            y_m: 0.0,
            distance_m: crate::camera::MIN_ZOOM_M,
        });
        app.world_mut().get_mut::<WorldText>(label).unwrap().point = Vec3::new(-600.0, 463.0, 0.0);
        app.update();
        assert_eq!(
            app.world().get::<Visibility>(label),
            Some(&Visibility::Hidden)
        );
        look(&mut app, -600.0);
        visible_x(&app);
        let behind = app
            .world()
            .get::<GlobalTransform>(camera_entity)
            .unwrap()
            .transform_point(Vec3::Z * 100.0);
        app.world_mut().get_mut::<WorldText>(label).unwrap().point = behind;
        app.update();
        assert_eq!(
            app.world().get::<Visibility>(label),
            Some(&Visibility::Hidden)
        );
    }

    const VIGIL_PHYSICAL_SIZE: UVec2 = UVec2::new(720, 400);
    const VIGIL_DISPLAY_SCALE: f32 = 2.0;

    fn vigil_app(scratch: &Scratch, physical_size: UVec2, scale_factor: f32) -> App {
        let mut app = game_app(scratch, &["--scenario", SKELETON_SCENARIO]);
        {
            let mut game = app.world_mut().resource_mut::<Match>();
            game.log.setup.scenario.squads[0].at = Dest {
                island: IslandId(2),
                layer: Layer::Deck,
                cell: Cell { col: 18, row: 7 },
            };
            game.sim = Sim::new(GameData::builtin(), &game.log.setup).unwrap();
        }
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        // No time passes here, so a name that glides would never arrive.
        app.world_mut().resource_mut::<ReduceMotion>().setting = true;
        app.update();
        set_test_viewport(&mut app, physical_size, scale_factor);
        app
    }

    fn set_test_viewport(app: &mut App, physical_size: UVec2, scale_factor: f32) {
        let world = app.world_mut();
        let (mut camera, projection) = world
            .query_filtered::<(&mut Camera, &Projection), With<Camera3d>>()
            .single_mut(world)
            .unwrap();
        let Projection::Perspective(projection) = projection else {
            panic!("expected a perspective orbit camera");
        };
        let mut projection = projection.clone();
        let size = physical_size.as_vec2();
        projection.update(size.x, size.y);
        camera.computed.clip_from_view = projection.get_clip_from_view();
        camera.computed.target_info = Some(RenderTargetInfo {
            physical_size,
            scale_factor,
        });
    }

    fn vigil_labels_app(scratch: &Scratch, display_scale: f32) -> App {
        let mut app = vigil_app(scratch, VIGIL_PHYSICAL_SIZE, display_scale);
        let world = app.world_mut();
        // The headless app has no UI layout pass, so provide physical node measurements.
        let measured_widths = [204.0, 224.0, 166.0, 174.0, 196.0, 202.0, 220.0];
        let mut labels = world.query::<(&IslandLabel, &mut ComputedNode)>();
        for (island, mut node) in labels.iter_mut(world) {
            let width = measured_widths[usize::from(island.0.0)];
            node.size = Vec2::new(width, 36.0) * (display_scale / VIGIL_DISPLAY_SCALE);
            node.inverse_scale_factor = display_scale.recip();
        }
        world.write_message(LookAt {
            x_m: -75.0,
            y_m: -15.0,
            distance_m: crate::camera::MAX_ZOOM_M,
        });
        app.update();
        app
    }

    #[test]
    fn vigil_readout_paint_clears_the_deck_ring_and_compact_marker() {
        let scratch = Scratch::new("vigil-readout-clearance");
        // Start on the capsule side of the 16 px switch (about 17 logical px).
        for (physical_size, scale_factor, near_m) in [
            (UVec2::new(1280, 720), 1.0, 235.0),
            (VIGIL_PHYSICAL_SIZE, 1.0, 132.0),
            (VIGIL_PHYSICAL_SIZE, VIGIL_DISPLAY_SCALE, 70.0),
        ] {
            for distance_m in [near_m, 300.0, crate::camera::MAX_ZOOM_M] {
                let mut app = vigil_app(&scratch, physical_size, scale_factor);
                app.world_mut()
                    .resource_mut::<Selection>()
                    .0
                    .push(SquadId(1));
                app.world_mut().write_message(LookAt {
                    x_m: -75.0,
                    y_m: -15.0,
                    distance_m,
                });
                app.update();

                let world = app.world_mut();
                let mut cameras =
                    world.query::<(&Camera, &GlobalTransform, &gt_camera::OrbitCamera)>();
                let mut rings = world.query_filtered::<
                    (&Mesh3d, &GlobalTransform, &Visibility, &RenderLayers),
                    With<SelectionRing>,
                >();
                let mut overlays = world.query::<(&Node, &GlobalZIndex)>();
                let mut readouts =
                    world.query_filtered::<(&Node, &BoxShadow, &Visibility), With<ReadoutView>>();
                let (camera, eye, orbit) = cameras.single(world).unwrap();
                assert_eq!(orbit.0.distance, distance_m);
                let (mesh, ring, visibility, layers) = rings.single(world).unwrap();
                let ground = layers.intersects(&RenderLayers::default());
                assert_eq!(ground, distance_m == near_m);
                assert_eq!(*visibility, Visibility::Inherited);
                let mesh = world.resource::<Assets<Mesh>>().get(&mesh.0).unwrap();
                let Some(VertexAttributeValues::Float32x3(vertices)) =
                    mesh.attribute(Mesh::ATTRIBUTE_POSITION)
                else {
                    panic!("expected positions on the selection mesh");
                };
                let deck_bottom = vertices
                    .iter()
                    .map(|&vertex| {
                        let point = ring.transform_point(Vec3::from_array(vertex));
                        camera.world_to_viewport(eye, point).unwrap().y * scale_factor
                    })
                    .fold(f32::NEG_INFINITY, f32::max);

                let compact = overlays.iter(world).find_map(|(node, z_index)| {
                    (z_index.0 == -1
                        && node.display != Display::None
                        && node.border_radius == BorderRadius::MAX)
                        .then_some(node)
                });
                assert_eq!(compact.is_some(), !ground);
                let ring_bottom = if let Some(node) = compact {
                    let (Val::Px(top), Val::Px(height)) = (node.top, node.height) else {
                        panic!("expected compact marker pixel bounds");
                    };
                    (top + height) * scale_factor
                } else {
                    deck_bottom
                };

                let (node, shadows, visibility) = readouts.single(world).unwrap();
                assert_eq!(*visibility, Visibility::Inherited);
                let Val::Px(top) = node.top else {
                    panic!("expected a projected readout");
                };
                let mut painted_top = top;
                for shadow in &shadows.0 {
                    let (Val::Px(offset), Val::Px(blur)) = (shadow.y_offset, shadow.blur_radius)
                    else {
                        panic!("expected pixel offsets and blur on the chip's shadows");
                    };
                    assert_eq!(shadow.spread_radius, Val::Px(0.0));
                    // The renderer's shadow quad extends three blur radii past the face.
                    painted_top = painted_top.min(top + offset - 3.0 * blur);
                }
                let painted_top = (painted_top * scale_factor).floor();
                assert!(
                    painted_top > ring_bottom.ceil(),
                    "{physical_size} @ {scale_factor}x, {distance_m} m: readout paint at {painted_top}px, ring ends at {ring_bottom}px"
                );
            }
        }
    }

    fn measured_label_bounds(app: &mut App) -> BTreeMap<IslandId, Rect> {
        let world = app.world_mut();
        world
            .query::<(&IslandLabel, &UiGlobalTransform, &ComputedNode, &Visibility)>()
            .iter(world)
            .map(|(island, transform, measured, visibility)| {
                assert_eq!(*visibility, Visibility::Inherited, "island {:?}", island.0);
                assert!(!measured.is_empty(), "island {:?}", island.0);
                let inverse_scale = measured.inverse_scale_factor();
                (
                    island.0,
                    Rect::from_center_size(
                        transform.translation * inverse_scale,
                        measured.size() * inverse_scale,
                    ),
                )
            })
            .collect()
    }

    fn assert_labels_fit_without_overlap(labels: &BTreeMap<IslandId, Rect>, display_scale: f32) {
        assert_eq!(labels.len(), 7);
        let view_size = VIGIL_PHYSICAL_SIZE.as_vec2() / display_scale;
        let viewport = Rect::from_corners(Vec2::ZERO, view_size);
        for (id, label) in labels {
            assert!(
                viewport.contains(label.min) && viewport.contains(label.max),
                "{id:?}: {label:?}"
            );
            for (other_id, other) in labels.range(..*id) {
                assert!(
                    label.intersect(*other).is_empty(),
                    "{id:?} overlaps {other_id:?}"
                );
            }
        }
    }

    #[test]
    fn crowded_island_labels_fit_without_overlap_at_double_display_scale() {
        let scratch = Scratch::new("crowded-island-labels");
        let mut app = vigil_labels_app(&scratch, VIGIL_DISPLAY_SCALE);
        let labels = measured_label_bounds(&mut app);
        assert_labels_fit_without_overlap(&labels, VIGIL_DISPLAY_SCALE);
        app.update();
        assert_eq!(measured_label_bounds(&mut app), labels);
    }

    fn projected_chip(node: &Node) -> Rect {
        let (Val::Px(x), Val::Px(y)) = (node.left, node.top) else {
            panic!("expected a projected chip");
        };
        let size = Vec2::new(READOUT_ROOT_WIDTH, READOUT_ROOT_HEIGHT);
        Rect::from_center_size(Vec2::new(x, y + size.y * 0.5), size)
    }

    fn projected_chip_paint(world: &World, entity: Entity) -> Rect {
        let face = projected_chip(world.get::<Node>(entity).unwrap());
        // Supply the missing headless layout measurement and use the spawned shadows.
        let measured = ComputedNode {
            size: face.size(),
            inverse_scale_factor: 1.0,
            ..default()
        };
        painted_hud_bounds(
            &measured,
            &UiGlobalTransform::from_translation(face.center()),
            world.get::<BoxShadow>(entity).unwrap(),
            VIGIL_PHYSICAL_SIZE.as_vec2(),
        )
    }

    fn single_projected_chip(world: &mut World) -> Rect {
        projected_chip(
            world
                .query_filtered::<&Node, With<ReadoutView>>()
                .single(world)
                .unwrap(),
        )
    }

    const VIEW: Vec2 = Vec2::new(1_000.0, 600.0);

    const NAME: NamePlace = NamePlace {
        top: Vec2::new(500.0, 300.0),
        size: Vec2::new(100.0, 20.0),
        view_size: VIEW,
    };

    fn squad_at(x: f32, y: f32) -> Rect {
        Rect::from_center_size(Vec2::new(x, y), Vec2::splat(40.0))
    }

    #[test]
    fn a_name_steps_aside_for_a_squad_and_comes_back() {
        let squad = squad_at(500.0, 310.0);
        let aside = NAME.beside(None, &[], &[squad]).unwrap();
        assert!(aside.intersect(squad).is_empty(), "{aside:?}");
        let shift = aside.min - NAME.at(Vec2::ZERO).min;
        assert_eq!(
            NAME.beside(Some(shift), &[], &[]),
            Some(NAME.at(Vec2::ZERO))
        );
    }

    #[test]
    fn a_name_with_no_room_near_its_island_lies_across_the_squads() {
        let crowd = Rect::from_center_size(NAME.top, Vec2::splat(500.0));
        assert_eq!(NAME.beside(None, &[], &[crowd]), Some(NAME.at(Vec2::ZERO)));
    }

    const LONE_SQUAD: SquadId = SquadId(1);
    const LONE_ISLAND: IslandId = IslandId(2);

    /// Vigil's name alone, its own place on the one squad, which stands.
    fn lone_name_over_a_squad(scratch: &Scratch) -> App {
        let mut app = vigil_labels_app(scratch, 1.0);
        let world = app.world_mut();
        // Seen from this far the names crowd, and would push one another about.
        let neighbours: Vec<Entity> = world
            .query::<(Entity, &IslandLabel)>()
            .iter(world)
            .filter(|(_, label)| label.0 != LONE_ISLAND)
            .map(|(entity, _)| entity)
            .collect();
        for neighbour in neighbours {
            world.despawn(neighbour);
        }
        let start = world
            .query_filtered::<&GlobalTransform, With<SquadView>>()
            .single(world)
            .unwrap()
            .translation();
        let mut anchors = world.query::<(&IslandLabel, &mut WorldText)>();
        let (_, mut anchor) = anchors
            .iter_mut(world)
            .find(|(label, _)| label.0 == LONE_ISLAND)
            .unwrap();
        anchor.point = start;
        anchor.offset_y = 0.0;
        app.update();
        app
    }

    fn lone_name(app: &mut App) -> Rect {
        measured_label_bounds(app)[&LONE_ISLAND]
    }

    /// The alpha of the name and of its height.
    fn lone_inks(app: &mut App) -> [f32; 2] {
        let world = app.world_mut();
        let (label, spans) = world
            .query_filtered::<(&TextColor, &Children), With<IslandLabel>>()
            .single(world)
            .unwrap();
        [label.0, world.get::<TextColor>(spans[0]).unwrap().0].map(|ink| ink.alpha())
    }

    fn lone_marker(app: &mut App) -> Rect {
        let world = app.world_mut();
        let (camera, eye) = world
            .query_filtered::<(&Camera, &GlobalTransform), With<Camera3d>>()
            .single(world)
            .unwrap();
        let (camera, eye) = (camera.clone(), *eye);
        let squad = world
            .query_filtered::<&GlobalTransform, With<SquadView>>()
            .single(world)
            .unwrap()
            .translation();
        let centre = camera.world_to_viewport(&eye, squad).unwrap();
        squad_bounds(centre, None, 1.0)
    }

    fn march_away(app: &mut App) {
        let sim = &mut app.world_mut().resource_mut::<Match>().sim;
        let away = Command {
            tick: sim.tick(),
            seat: Seat::West,
            action: Action::Move {
                squads: vec![LONE_SQUAD],
                to: Dest {
                    island: LONE_ISLAND,
                    layer: Layer::Deck,
                    cell: Cell { col: 14, row: 14 },
                },
                attack: false,
            },
        };
        sim.step(&[away]);
        sim.step(&[]);
        assert_eq!(sim.squad(LONE_SQUAD).unwrap().still_ticks, 0, "it walks");
    }

    #[test]
    fn a_name_stands_while_a_squad_walks_past_and_steps_aside_for_one_that_stops() {
        let scratch = Scratch::new("name-and-walker");
        let mut app = lone_name_over_a_squad(&scratch);
        let beside_it = lone_name(&mut app);
        assert!(beside_it.intersect(lone_marker(&mut app)).is_empty());

        march_away(&mut app);
        app.update();
        let above_it = lone_name(&mut app);
        assert!(!above_it.intersect(lone_marker(&mut app)).is_empty());
        assert_eq!(
            lone_inks(&mut app),
            [FAINT_NAME_ALPHA; 2],
            "the squad is read"
        );
        for _ in 0..10 {
            app.world_mut().resource_mut::<Match>().sim.step(&[]);
            app.update();
            assert_eq!(
                lone_name(&mut app),
                above_it,
                "the name moved with the squad"
            );
        }

        let sim = &mut app.world_mut().resource_mut::<Match>().sim;
        for _ in 0..60 * TICK_HZ {
            sim.step(&[]);
        }
        let still = sim.squad(LONE_SQUAD).unwrap().still_ticks;
        assert!(Tick::from(still) >= STANDS_AFTER, "it has arrived");
        app.update();
        assert!(
            lone_name(&mut app)
                .intersect(lone_marker(&mut app))
                .is_empty()
        );
        assert_eq!(lone_inks(&mut app), [1.0; 2]);
    }

    #[test]
    fn with_motion_a_name_glides_and_turns_faint_over_several_frames() {
        const SHORT_FRAME: Duration = Duration::from_millis(10);
        let scratch = Scratch::new("name-in-motion");
        let mut app = lone_name_over_a_squad(&scratch);
        let beside_it = lone_name(&mut app);
        app.world_mut().resource_mut::<ReduceMotion>().setting = false;
        app.insert_resource(TimeUpdateStrategy::ManualDuration(SHORT_FRAME));

        march_away(&mut app);
        app.update();
        let on_the_way = lone_name(&mut app);
        let first_step = on_the_way.min.distance(beside_it.min);
        let mut inks = vec![lone_inks(&mut app)[0]];
        for _ in 0..60 {
            app.update();
            inks.push(lone_inks(&mut app)[0]);
        }

        let longest_step = NAME_GLIDE_PX_PER_S * SHORT_FRAME.as_secs_f32();
        assert!(first_step > 0.0, "it has not set off");
        assert!(first_step <= longest_step + 0.01, "it jumped {first_step}");
        assert!(lone_name(&mut app).min.distance(beside_it.min) > first_step);
        assert!(
            inks.iter().any(|&ink| ink > FAINT_NAME_ALPHA && ink < 1.0),
            "no ink between: {inks:?}"
        );
        assert_eq!(inks.last(), Some(&FAINT_NAME_ALPHA));
    }

    #[test]
    fn a_squad_stands_only_after_a_second_and_a_half_without_a_step() {
        let scratch = Scratch::new("stands-after");
        let mut app = lone_name_over_a_squad(&scratch);
        march_away(&mut app);
        let mut game = app.world_mut().resource_mut::<Match>();
        let still = |game: &Match| Tick::from(game.sim.squad(LONE_SQUAD).unwrap().still_ticks);
        for _ in 0..60 * TICK_HZ {
            if still(&game) == STANDS_AFTER - 1 {
                break;
            }
            game.sim.step(&[]);
        }
        assert_eq!(still(&game), TICK_HZ * 3 / 2 - 1);
        assert!(is_walking(&game, LONE_SQUAD));

        game.sim.step(&[]);
        assert!(!is_walking(&game, LONE_SQUAD));
    }

    /// A squad's sign on its march, where a test puts it.
    #[derive(Resource)]
    struct Walker(Rect);

    fn walk_there(walker: Res<Walker>, mut readouts: ResMut<ReadoutBounds>) {
        readouts.walking.push(walker.0);
    }

    #[test]
    fn a_flood_badge_turns_faint_with_its_name_when_a_squad_walks_below_it() {
        let scratch = Scratch::new("faint-badge");
        let (mut app, _) = laid_out_scenario(&scratch, FALL_SCENARIO, &[], |_| {});
        app.world_mut().resource_mut::<ReduceMotion>().setting = true;
        advance(&mut app, 2_200);
        let world = app.world_mut();
        let (badge, island) = world
            .query::<(Entity, &FloodBadge)>()
            .single(world)
            .map(|(entity, badge)| (entity, badge.0))
            .expect("one sealed island");
        let name = world
            .query::<(Entity, &IslandLabel)>()
            .iter(world)
            .find_map(|(entity, label)| (label.0 == island).then_some(entity))
            .unwrap();
        let centre = world.resource::<Match>().sim.islands()[usize::from(island.0)].centre;
        world.write_message(LookAt {
            x_m: metres(centre.x),
            y_m: metres(centre.y),
            distance_m: 400.0,
        });
        settle(&mut app);
        let badge_rect = rect_on_screen(&app, badge);
        let below_it = Rect::from_center_size(
            Vec2::new(badge_rect.center().x, badge_rect.max.y),
            Vec2::splat(4.0),
        );
        assert!(below_it.intersect(rect_on_screen(&app, name)).is_empty());

        app.insert_resource(Walker(below_it)).add_systems(
            PostUpdate,
            walk_there
                .after(project_overlays)
                .before(project_world_text),
        );
        settle(&mut app);

        let world = app.world();
        for sign in [name, badge] {
            let ink = world.get::<TextColor>(sign).unwrap().0;
            assert_eq!(ink.alpha(), FAINT_NAME_ALPHA);
        }
        let faint = faint_chip(FAINT_NAME_ALPHA);
        assert_eq!(world.get::<BackgroundGradient>(badge), Some(&faint.fill));
        assert_eq!(world.get::<BorderGradient>(badge), Some(&faint.border));
        assert_eq!(world.get::<BoxShadow>(badge), Some(&faint.shadow));
    }

    #[test]
    fn a_name_keeps_its_spot_only_while_it_is_not_much_farther_than_the_nearest() {
        let squad = squad_at(500.0, 310.0);
        let own = NAME.at(Vec2::ZERO);
        let nearest = NAME.beside(None, &[], &[squad]).unwrap();
        assert_eq!(nearest.min.distance(own.min), 30.0);

        let held = Vec2::new(0.0, 70.0);
        assert_eq!(NAME.beside(Some(held), &[], &[squad]), Some(NAME.at(held)));
        let too_far = Vec2::new(0.0, 71.0);
        assert_eq!(NAME.beside(Some(too_far), &[], &[squad]), Some(nearest));
    }

    #[test]
    fn leaving_a_battle_forgets_where_its_names_stood() {
        let scratch = Scratch::new("names-forgotten");
        let mut app = hud_app(&scratch);
        app.world_mut()
            .resource_mut::<NameShifts>()
            .follow(IslandId(0), Vec2::X, 0.0);

        app.world_mut().run_schedule(OnExit(AppState::Match));

        let shifts = app.world().resource::<NameShifts>();
        assert_eq!(shifts.wanted(IslandId(0)), None);
    }

    #[test]
    fn a_name_turns_faint_softly_and_at_once_without_motion() {
        let half_way = faded(1.0, FAINT_NAME_ALPHA, NAME_FADE_S * 0.5);
        assert!((half_way - f32::midpoint(1.0, FAINT_NAME_ALPHA)).abs() < 1.0e-6);
        assert_eq!(faded(half_way, 1.0, NAME_FADE_S), 1.0);
        assert_eq!(
            faded(1.0, FAINT_NAME_ALPHA, f32::INFINITY),
            FAINT_NAME_ALPHA
        );
    }

    #[test]
    fn a_name_glides_to_a_new_spot_and_stands_at_once_when_it_appears() {
        let mut shifts = NameShifts::default();
        let island = IslandId(0);
        let far = Vec2::new(100.0, 0.0);
        assert_eq!(shifts.follow(island, Vec2::ZERO, 10.0), Vec2::ZERO);
        assert_eq!(shifts.follow(island, far, 10.0), Vec2::new(10.0, 0.0));
        assert_eq!(shifts.follow(island, far, f32::INFINITY), far);
        shifts.keep_only(&[]);
        assert_eq!(shifts.follow(island, Vec2::ZERO, 10.0), Vec2::ZERO);
    }

    #[test]
    fn labels_keep_clear_of_a_squad_whether_or_not_it_is_selected() {
        let scratch = Scratch::new("vigil-label-selection");
        let mut app = vigil_labels_app(&scratch, VIGIL_DISPLAY_SCALE);
        let before = measured_label_bounds(&mut app);
        let world = app.world_mut();
        let mut camera = world.query_filtered::<(&Camera, &GlobalTransform), With<Camera3d>>();
        let mut squad = world.query_filtered::<&GlobalTransform, With<SquadView>>();
        let (camera, eye) = camera.single(world).unwrap();
        // Project independently of the HUD's logical viewport conversion.
        let ndc = camera
            .world_to_ndc(eye, squad.single(world).unwrap().translation())
            .unwrap();
        let physical_centre =
            (Vec2::new(ndc.x, -ndc.y) + Vec2::ONE) * 0.5 * VIGIL_PHYSICAL_SIZE.as_vec2();
        let centre = physical_centre / VIGIL_DISPLAY_SCALE;
        // The 2× render uses a 32 px marker.
        let marker = Rect::from_center_size(centre, Vec2::splat(32.0) / VIGIL_DISPLAY_SCALE);
        assert!(
            before
                .values()
                .all(|label| label.intersect(marker).is_empty())
        );
        let readout = single_projected_chip(world);
        assert!(
            before
                .values()
                .all(|label| label.intersect(readout).is_empty())
        );

        app.world_mut()
            .resource_mut::<Selection>()
            .0
            .push(SquadId(1));
        app.update();
        let after = measured_label_bounds(&mut app);
        let readout = single_projected_chip(app.world_mut());
        assert_labels_fit_without_overlap(&after, VIGIL_DISPLAY_SCALE);
        for (id, label) in after {
            assert!(
                label.intersect(marker).is_empty(),
                "{id:?} covers the marker"
            );
            assert!(
                label.intersect(readout).is_empty(),
                "{id:?} covers the readout"
            );
        }

        app.world_mut().resource_mut::<Selection>().0.clear();
        app.update();
        assert_eq!(measured_label_bounds(&mut app), before);
    }

    #[test]
    fn island_label_clears_the_inward_edge_of_a_clamped_readout() {
        let scratch = Scratch::new("clamped-readout-label");
        let mut app = vigil_labels_app(&scratch, 1.0);
        let world = app.world_mut();
        let (camera, eye) = world
            .query_filtered::<(&Camera, &GlobalTransform), With<Camera3d>>()
            .single(world)
            .unwrap();
        let at = |x, y| {
            camera
                .viewport_to_world(eye, Vec2::new(x, y))
                .unwrap()
                .get_point(500.0)
        };
        let squad = at(718.0, 150.0);
        let offscreen = at(730.0, 150.0);
        // The first label ends at x=671, outside the original reservation (x>=683).
        let label_point = at(620.0, 155.0 + readout_top_offset(1.0));
        world.resource_mut::<Selection>().0.push(SquadId(1));
        *world
            .query_filtered::<&mut GlobalTransform, With<SquadView>>()
            .single_mut(world)
            .unwrap() = GlobalTransform::from_translation(squad);
        let root = world
            .query_filtered::<Entity, With<ReadoutView>>()
            .single(world)
            .unwrap();
        world.get_mut::<OverlayAnchor>(root).unwrap().0 = squad;
        let label = world
            .query::<(Entity, &IslandLabel)>()
            .iter(world)
            .find(|(_, id)| id.0 == IslandId(0))
            .unwrap()
            .0;
        let mut anchor = world.get_mut::<WorldText>(label).unwrap();
        anchor.point = label_point;
        anchor.offset_y = 0.0;
        world.run_system_once(project_overlays).unwrap();
        world.run_system_once(project_world_text).unwrap();
        let chip = single_projected_chip(world);
        let paint = projected_chip_paint(world, root);
        assert_eq!(chip.max.x, 720.0);
        let labels = measured_label_bounds(&mut app);
        assert_labels_fit_without_overlap(&labels, 1.0);
        assert!(labels[&IslandId(0)].intersect(paint).is_empty());

        // Move below the face and its label gap, into the bottom shadow alone.
        let world = app.world_mut();
        world.get_mut::<WorldText>(label).unwrap().offset_y = READOUT_ROOT_HEIGHT + 5.0;
        world.run_system_once(project_world_text).unwrap();
        let labels = measured_label_bounds(&mut app);
        assert!(labels[&IslandId(0)].intersect(paint).is_empty());

        // Moving the anchor offscreen must free the clamped row's space this frame.
        let world = app.world_mut();
        world.get_mut::<OverlayAnchor>(root).unwrap().0 = offscreen;
        world.run_system_once(project_overlays).unwrap();
        world.run_system_once(project_world_text).unwrap();
        let restored = measured_label_bounds(&mut app);
        assert!(restored[&IslandId(0)].intersect(chip).is_empty());
        assert!(!restored[&IslandId(0)].intersect(paint).is_empty());

        let world = app.world_mut();
        world.get_mut::<WorldText>(label).unwrap().offset_y = 0.0;
        world.run_system_once(project_world_text).unwrap();
        assert!(
            !measured_label_bounds(&mut app)[&IslandId(0)]
                .intersect(chip)
                .is_empty()
        );
    }

    #[test]
    fn narrow_rock_city_hint_returns_to_its_margin_when_the_readout_hides() {
        let scratch = Scratch::new("rock-city-frame-rate");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        app.update();
        let world = app.world_mut();
        let (readout, _) = crate::frame_rate::tests::measure_readout(
            world,
            VIGIL_PHYSICAL_SIZE.as_vec2() / VIGIL_DISPLAY_SCALE,
            VIGIL_DISPLAY_SCALE,
        );
        let hint = world
            .query_filtered::<Entity, With<crate::widgets::WorldAnchorExclusion>>()
            .single(world)
            .unwrap();
        let mut measured = world.get_mut::<ComputedNode>(hint).unwrap();
        measured.size = Vec2::new(324.0, 42.0) * VIGIL_DISPLAY_SCALE;
        measured.inverse_scale_factor = VIGIL_DISPLAY_SCALE.recip();
        *world.get_mut::<UiGlobalTransform>(hint).unwrap() =
            UiGlobalTransform::from_translation(Vec2::new(178.0, 37.0) * VIGIL_DISPLAY_SCALE);
        for (visibility, offset) in [(Visibility::Inherited, 9.0), (Visibility::Hidden, 0.0)] {
            world.entity_mut(readout).insert(visibility);
            world.run_system_once(position_top_hud).unwrap();
            assert_eq!(
                world.get::<UiTransform>(hint).unwrap().translation.y,
                px(offset)
            );
        }
    }

    fn point_under_frame_rate(world: &mut World) -> (Entity, Rect, Vec3) {
        let (readout, line) =
            crate::frame_rate::tests::measure_readout(world, VIGIL_PHYSICAL_SIZE.as_vec2(), 1.0);
        let (camera, eye) = world
            .query_filtered::<(&Camera, &GlobalTransform), With<Camera3d>>()
            .single(world)
            .unwrap();
        let point = camera
            .viewport_to_world(eye, line.center())
            .unwrap()
            .get_point(1_500.0);
        (readout, line, point)
    }

    #[test]
    fn countdown_moves_below_only_a_visible_frame_rate() {
        let scratch = Scratch::new("countdown-frame-rate");
        let mut app = vigil_labels_app(&scratch, 1.0);
        let world = app.world_mut();
        let (readout, line, point) = point_under_frame_rate(world);
        let badge = world
            .spawn((
                CountdownBadge(SectionId(0)),
                WorldText::new(point.to_array(), 0.0).components(),
                ComputedNode {
                    size: Vec2::new(84.0, 18.0),
                    inverse_scale_factor: 1.0,
                    ..default()
                },
                UiGlobalTransform::default(),
            ))
            .id();
        let mut place = |visibility: Visibility| {
            let world = app.world_mut();
            world.entity_mut(readout).insert(visibility);
            world.run_system_once(project_world_text).unwrap();
            assert_eq!(world.get::<Visibility>(badge), Some(&Visibility::Inherited));
            crate::widgets::ui_fixtures::rect_on_screen(&app, badge)
        };
        let original = place(Visibility::Hidden);
        let top = Vec2::new(original.center().x, original.min.y);
        assert!(top.distance(line.center()) < 1.0);
        let moved = place(Visibility::Inherited);
        assert_eq!(moved.min.x, original.min.x);
        assert_eq!(moved.min.y, crate::frame_rate::BELOW_READOUT_PX);
        assert_eq!(place(Visibility::Hidden), original);
    }

    #[test]
    fn island_label_moves_away_only_from_a_visible_frame_rate() {
        let scratch = Scratch::new("vigil-frame-rate");
        let mut app = vigil_labels_app(&scratch, 1.0);
        let world = app.world_mut();
        let (readout, line, point) = point_under_frame_rate(world);
        for (island, mut label) in world
            .query::<(&IslandLabel, &mut WorldText)>()
            .iter_mut(world)
        {
            if island.0 == IslandId(0) {
                label.point = point;
                label.offset_y = 0.0;
            }
        }
        let mut place = |visibility: Visibility| {
            let world = app.world_mut();
            world.entity_mut(readout).insert(visibility);
            world.run_system_once(project_world_text).unwrap();
            measured_label_bounds(&mut app)[&IslandId(0)]
        };
        let original = place(Visibility::Hidden);
        assert!(!original.intersect(line).is_empty());
        assert!(place(Visibility::Inherited).intersect(line).is_empty());
        assert_eq!(place(Visibility::Hidden), original);
    }

    #[test]
    fn vigil_labels_clear_the_tide_chip_and_its_shadow_at_both_display_scales() {
        let scratch = Scratch::new("vigil-tide-chip-clearance");
        // The retained walks show the words on one line at 1x, 370 px wide, and on two at 2x. The
        // low time buttons stand beside them at 1x and beside the second line at 2x, and set the
        // height of the line they share.
        let words_and_buttons = 370.0 + 16.0 + row_px(ButtonRoom::Compact);
        for (display_scale, chip_size) in [
            (1.0, Vec2::new(words_and_buttons, 32.0)),
            (VIGIL_DISPLAY_SCALE, Vec2::new(344.0, 51.0)),
        ] {
            // Both reach under the frame rate.
            let expected_top = crate::frame_rate::BELOW_READOUT_PX;
            let mut app = vigil_labels_app(&scratch, display_scale);
            let view_size = VIGIL_PHYSICAL_SIZE.as_vec2() / display_scale;
            let world = app.world_mut();
            let chip = world
                .query_filtered::<&ChildOf, With<TideClockText>>()
                .single(world)
                .unwrap()
                .parent();
            let (readout, line) =
                crate::frame_rate::tests::measure_readout(world, view_size, display_scale);
            assert_ne!(world.get::<Visibility>(readout), Some(&Visibility::Hidden));
            let row = world.get::<ChildOf>(chip).unwrap().parent();
            let chip_centre = Vec2::new(view_size.x * 0.5, expected_top + chip_size.y * 0.5);
            let mut measured = world.get_mut::<ComputedNode>(chip).unwrap();
            measured.size = chip_size * display_scale;
            measured.inverse_scale_factor = display_scale.recip();
            *world.get_mut::<UiGlobalTransform>(chip).unwrap() =
                UiGlobalTransform::from_translation(chip_centre * display_scale);
            world.run_system_once(position_top_hud).unwrap();
            assert_eq!(world.get::<Node>(row).unwrap().top, px(expected_top));
            let face = Rect::from_center_size(chip_centre, chip_size);
            assert!(face.intersect(line).is_empty());
            // Board 11's chip has an 8 px ambient blur and a 3 px downward offset.
            let paint = Rect::from_corners(
                face.min - Vec2::new(24.0, 21.0),
                face.max + Vec2::new(24.0, 27.0),
            );
            let mut cameras = world.query_filtered::<(&Camera, &GlobalTransform), With<Camera3d>>();
            let mut squads = world.query_filtered::<&GlobalTransform, With<SquadView>>();
            let (camera, eye) = cameras.single(world).unwrap();
            let marker_centre = camera
                .world_to_viewport(eye, squads.single(world).unwrap().translation())
                .unwrap();
            let marker = Rect::from_center_size(marker_centre, Vec2::splat(16.0));
            let assert_clear = |app: &mut App, obstacles: &[(&str, Rect)]| {
                let labels = measured_label_bounds(app);
                assert_labels_fit_without_overlap(&labels, display_scale);
                for (id, label) in labels {
                    for &(name, bounds) in obstacles {
                        assert!(
                            label.intersect(bounds).is_empty(),
                            "{display_scale}x: {id:?} at {label:?} overlaps {name} {bounds:?}"
                        );
                    }
                }
            };

            world.resource_mut::<Selection>().0.push(SquadId(1));
            app.update();
            assert_clear(
                &mut app,
                &[
                    ("tide chip paint", paint),
                    ("marker", marker),
                    ("frame rate", line),
                ],
            );

            let world = app.world_mut();
            world.resource_mut::<Selection>().0.clear();
            let (camera, eye) = cameras.single(world).unwrap();
            // Put the first island's anchor in the shadow alone, including at the roomier 1×.
            let shadow_point = Vec2::new(chip_centre.x, face.max.y + 4.0);
            let anchor = camera
                .viewport_to_world(eye, shadow_point)
                .unwrap()
                .get_point(1_500.0);
            let mut labels = world.query::<(&IslandLabel, &mut WorldText)>();
            for (id, mut label) in labels.iter_mut(world) {
                if id.0 == IslandId(0) {
                    label.point = anchor;
                }
            }
            app.update();
            assert_clear(
                &mut app,
                &[("tide chip paint", paint), ("frame rate", line)],
            );
        }
    }

    #[test]
    fn the_badges_follow_the_scenario() {
        let scratch = Scratch::new("tide-hud-badges");
        let mut app = hud_app(&scratch);
        advance(&mut app, 1_000);
        assert_eq!(text_of::<CountdownBadge>(&mut app), ["Falls in 10 s"]);
        assert!(text_of::<FloodBadge>(&mut app).is_empty());
        assert_world_badge::<CountdownBadge>(&mut app);
        assert_text_style::<CountdownBadge>(
            &mut app,
            UiFont::Body,
            UiTheme::HUD_SMALL_PX,
            UiTheme::WARNING,
        );
        advance(&mut app, 1_199);
        assert_eq!(text_of::<CountdownBadge>(&mut app), ["Falls in 1 s"]);
        assert_text_style::<CountdownBadge>(
            &mut app,
            UiFont::Body,
            UiTheme::HUD_SMALL_PX,
            UiTheme::DANGER,
        );
        advance(&mut app, 1_200);
        assert!(text_of::<CountdownBadge>(&mut app).is_empty());
        advance(&mut app, 1_400);
        assert!(text_of::<CountdownBadge>(&mut app).is_empty());
        advance(&mut app, 2_151);
        assert_eq!(text_of::<FloodBadge>(&mut app), ["Sealed"]);
        assert_world_badge::<FloodBadge>(&mut app);
        assert_text_style::<FloodBadge>(
            &mut app,
            UiFont::Body,
            UiTheme::HUD_SMALL_PX,
            UiTheme::SECONDARY_TEXT,
        );
        advance(&mut app, 3_952);
        assert_eq!(text_of::<FloodBadge>(&mut app), ["Flooded 30 s, sealed"]);
        assert_text_style::<FloodBadge>(
            &mut app,
            UiFont::Body,
            UiTheme::HUD_SMALL_PX,
            UiTheme::WARNING,
        );
        advance(&mut app, 5_351);
        assert!(text_of::<FloodBadge>(&mut app).is_empty());
    }

    #[test]
    fn the_next_peak_is_emphasized_until_the_hold_and_stops_at_the_match_limit() {
        let scratch = Scratch::new("tide-hud-peak");
        let mut app = hud_app(&scratch);
        let size = UiTheme::HUD_TEXT_PX;
        advance(&mut app, 2_399);
        assert_text_style::<NextPeakText>(&mut app, UiFont::Mono, size, UiTheme::SECONDARY_TEXT);
        advance(&mut app, 2_400);
        assert_eq!(text_of::<NextPeakText>(&mut app), ["Next peak in 1:00"]);
        assert_text_style::<NextPeakText>(&mut app, UiFont::Mono, size * 1.5, UiTheme::WARNING);
        advance(&mut app, 3_600);
        assert_eq!(text_of::<NextPeakText>(&mut app), ["Next peak in 0:00"]);
        assert_text_style::<NextPeakText>(&mut app, UiFont::Mono, size, UiTheme::SECONDARY_TEXT);

        let mut data = GameData::builtin();
        data.balance.match_rules.hard_stop_s = 180;
        {
            let mut game = app.world_mut().resource_mut::<Match>();
            game.log.data_hash = data.hash();
            game.sim = Sim::new(data, &game.log.setup).unwrap();
        }
        app.update();
        assert_eq!(text_of::<NextPeakText>(&mut app), ["No more peaks"]);
    }

    #[test]
    fn swallowing_an_island_despawns_its_label_and_badge() {
        let scratch = Scratch::new("tide-hud-swallow");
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
        assert_eq!(text_of::<IslandLabel>(&mut app).len(), 7);
        assert_eq!(text_of::<FloodBadge>(&mut app), ["Flooded 59 s, sealed"]);
        advance(&mut app, 4_488);
        assert_eq!(text_of::<IslandLabel>(&mut app).len(), 6);
        assert!(text_of::<FloodBadge>(&mut app).is_empty());
    }

    fn corner_overlays(scratch: &Scratch) -> (App, Entity, Rect) {
        let size = UVec2::new(1280, 720);
        let mut app = vigil_app(scratch, size, 1.0);
        app.update();
        let (readout, line) =
            crate::frame_rate::tests::measure_readout(app.world_mut(), size.as_vec2(), 1.0);
        (app, readout, line)
    }

    fn overlay_point(world: &mut World, x: f32, y: f32) -> Vec3 {
        let (camera, eye) = world
            .query_filtered::<(&Camera, &GlobalTransform), With<Camera3d>>()
            .single(world)
            .unwrap();
        camera
            .viewport_to_world(eye, Vec2::new(x, y))
            .unwrap()
            .get_point(500.0)
    }

    #[test]
    fn neighbouring_squad_chips_avoid_only_a_visible_frame_rate() {
        let scratch = Scratch::new("frame-rate-squad-chips");
        let (mut app, readout, line) = corner_overlays(&scratch);
        let world = app.world_mut();
        let first = overlay_point(world, 1220.0, 4.0);
        let second = overlay_point(world, 1220.0, 1.0);
        let (root, mut anchor) = world
            .query_filtered::<(Entity, &mut OverlayAnchor), With<ReadoutView>>()
            .single_mut(world)
            .unwrap();
        anchor.0 = first;
        let neighbour = world
            .spawn((
                ReadoutView(SquadId(2)),
                OverlayAnchor(second),
                Node::default(),
                Visibility::Inherited,
            ))
            .id();
        let mut chips = |visibility| {
            world.entity_mut(readout).insert(visibility);
            world.run_system_once(project_overlays).unwrap();
            [root, neighbour].map(|entity| {
                assert_eq!(
                    world.get::<Visibility>(entity),
                    Some(&Visibility::Inherited)
                );
                projected_chip(world.get::<Node>(entity).unwrap())
            })
        };
        let hidden = chips(Visibility::Hidden);
        assert!(hidden[0].min.abs_diff_eq(Vec2::new(1188.0, 43.0), 0.01));
        assert!(hidden[1].min.abs_diff_eq(Vec2::new(1188.0, 12.0), 0.01));
        let shown = chips(Visibility::Inherited);
        assert!(shown.iter().all(|chip| chip.intersect(line).is_empty()));
        assert!(shown[0].intersect(shown[1]).is_empty());
    }

    #[test]
    fn upper_right_ping_clears_only_a_visible_frame_rate_after_clamping() {
        let scratch = Scratch::new("frame-rate-ping");
        let (mut app, readout, line) = corner_overlays(&scratch);
        let world = app.world_mut();
        let target = overlay_point(world, 1300.0, -20.0);
        let ping = world
            .spawn((
                PingView(Target::Squad(SquadId(1))),
                OverlayAnchor(target),
                Node::default(),
                UiTransform::IDENTITY,
                Visibility::Hidden,
            ))
            .id();
        for (visibility, y) in [(Visibility::Hidden, 12.0), (Visibility::Inherited, 37.0)] {
            world.entity_mut(readout).insert(visibility);
            world.run_system_once(project_overlays).unwrap();
            let node = world.get::<Node>(ping).unwrap();
            assert_eq!((node.left, node.top), (px(1268.0), px(y)));
            let bounds = Rect::from_center_size(Vec2::new(1268.0, y), Vec2::splat(PING_SIZE));
            assert_eq!(
                bounds.intersect(line).is_empty(),
                visibility != Visibility::Hidden
            );
        }
    }

    #[test]
    fn overlapping_readouts_prioritise_selection_then_squad_id_in_any_query_order() {
        let point = Vec2::new(640.0, 360.0);
        let view = Vec2::new(1280.0, 720.0);
        let mut rows = [4, 2, 8, 1, 5, 6, 3, 7].map(|id| (SquadId(id), Entity::PLACEHOLDER, point));
        let mut reversed = rows;
        reversed.reverse();
        for batch in [&mut rows, &mut reversed] {
            layout_readouts(
                batch,
                &[SquadId(8), SquadId(4)],
                view,
                1.0,
                Vec::new(),
                |_| false,
            );
        }
        assert_eq!(rows, reversed);
        assert_eq!(rows[0].0, SquadId(4));
        assert_eq!(rows[0].2, point + Vec2::Y * readout_top_offset(1.0));
        assert_eq!(rows[1].0, SquadId(8));
        for (index, &(_, _, position)) in rows.iter().enumerate() {
            assert!(position.distance(rows[0].2) <= 3.0 * READOUT_ROOT_HEIGHT);
            for &(_, _, previous) in &rows[..index] {
                let delta = (position - previous).abs();
                assert!(delta.x >= READOUT_ROOT_WIDTH || delta.y >= READOUT_ROOT_HEIGHT);
            }
        }
    }

    #[test]
    fn dense_readouts_stay_near_their_squad_when_free_space_runs_out() {
        let point = Vec2::new(320.0, 180.0);
        let anchor = point + Vec2::Y * readout_top_offset(1.0);
        let mut rows = (1..=24)
            .map(|id| (SquadId(id), Entity::PLACEHOLDER, point))
            .collect::<Vec<_>>();
        layout_readouts(
            &mut rows,
            &[],
            Vec2::new(640.0, 360.0),
            1.0,
            Vec::new(),
            |_| false,
        );
        for (_, _, position) in rows {
            assert!(position.distance(anchor) <= 3.0 * READOUT_ROOT_HEIGHT);
        }
    }

    #[test]
    fn separate_readouts_keep_their_scaled_projection_and_fit_at_the_edge() {
        let view = Vec2::new(640.0, 360.0);
        let point = Vec2::new(120.0, 90.0);
        let mut rows = [
            (SquadId(1), Entity::PLACEHOLDER, point),
            (
                SquadId(2),
                Entity::PLACEHOLDER,
                point + Vec2::X * READOUT_ROOT_WIDTH,
            ),
            (SquadId(3), Entity::PLACEHOLDER, view - Vec2::ONE),
        ];
        layout_readouts(&mut rows, &[], view, 2.0, Vec::new(), |_| false);
        let expected = point + Vec2::Y * readout_top_offset(2.0);
        assert_eq!(rows[0].2, expected);
        assert_eq!(rows[1].2, expected + Vec2::X * READOUT_ROOT_WIDTH);
        assert_eq!(
            rows[2].2,
            view - Vec2::new(READOUT_ROOT_WIDTH * 0.5, READOUT_ROOT_HEIGHT)
        );
    }

    #[test]
    fn cover_badges_clear_the_left_edge_and_adjacent_chips() {
        let point = Vec2::new(160.0, 90.0);
        let mut rows = [
            (SquadId(1), Entity::PLACEHOLDER, Vec2::new(1.0, 90.0)),
            (SquadId(2), Entity::PLACEHOLDER, point),
            (
                SquadId(3),
                Entity::PLACEHOLDER,
                point + Vec2::X * READOUT_ROOT_WIDTH,
            ),
        ];
        layout_readouts(
            &mut rows,
            &[],
            Vec2::new(640.0, 360.0),
            2.0,
            Vec::new(),
            |id| id != SquadId(2),
        );
        assert_eq!(rows[0].2.x, READOUT_ROOT_WIDTH * 0.5 + COVER_OVERHANG);
        assert_eq!(rows[1].2, point + Vec2::Y * readout_top_offset(2.0));
        assert_eq!(
            rows[2].2,
            rows[1].2 + Vec2::X * (READOUT_ROOT_WIDTH + COVER_OVERHANG)
        );
    }

    #[test]
    fn bottom_edge_clamping_keeps_a_lone_selected_readout_clear_of_its_ring() {
        let point = Vec2::new(320.0, 340.0);
        let view = Vec2::new(640.0, 360.0);
        let mut rows = [(SquadId(1), Entity::PLACEHOLDER, point)];
        layout_readouts(&mut rows, &[SquadId(1)], view, 1.0, Vec::new(), |_| false);
        let size = Vec2::new(READOUT_ROOT_WIDTH, READOUT_ROOT_HEIGHT);
        let chip = Rect::from_center_size(rows[0].2 + Vec2::Y * (size.y * 0.5), size);
        let ring = Rect::from_center_size(point, Vec2::splat(2.0 * SELECTION_MARKER_RADIUS_PX));
        assert!(chip.intersect(ring).is_empty());
        assert!(chip.min.cmpge(Vec2::ZERO).all() && chip.max.cmple(view).all());
    }

    #[test]
    fn offscreen_readout_still_leaves_its_visible_ring_arc_clear() {
        let scratch = Scratch::new("offscreen-ring-arc");
        let mut app = vigil_labels_app(&scratch, 1.0);
        app.world_mut()
            .resource_mut::<Selection>()
            .0
            .push(SquadId(1));
        app.update();
        let world = app.world_mut();
        let (ring, mesh, visibility) = world
            .query_filtered::<(Entity, &Mesh3d, &Visibility), With<SelectionRing>>()
            .single(world)
            .unwrap();
        assert_eq!(*visibility, Visibility::Inherited);
        let mesh_id = mesh.0.id();
        let (camera, eye) = world
            .query_filtered::<(&Camera, &GlobalTransform), With<Camera3d>>()
            .single(world)
            .unwrap();
        let at = |y| {
            camera
                .viewport_to_world(eye, Vec2::new(360.0, y))
                .unwrap()
                .get_point(150.0)
        };
        let outside = at(402.0);
        let inside = at(380.0);
        // Face the real annulus towards the camera just below the bottom edge.
        let pose = GlobalTransform::from(
            Transform::from_translation(outside).with_rotation(eye.rotation()),
        );
        let mesh = world.resource::<Assets<Mesh>>().get(mesh_id).unwrap();
        let arc = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap()
            .iter()
            .map(|&vertex| {
                camera
                    .world_to_viewport(eye, pose.transform_point(Vec3::from_array(vertex)))
                    .unwrap()
            })
            .min_by(|a, b| a.y.total_cmp(&b.y))
            .unwrap();
        assert!(camera.logical_viewport_rect().unwrap().contains(arc));
        *world.get_mut::<GlobalTransform>(ring).unwrap() = pose;
        *world.get_mut::<RenderLayers>(ring).unwrap() = RenderLayers::default();
        let (root, mut anchor) = world
            .query_filtered::<(Entity, &mut OverlayAnchor), With<ReadoutView>>()
            .single_mut(world)
            .unwrap();
        anchor.0 = outside;
        let game = world.resource::<Match>();
        let paint = ReadoutPaint::new(game, game.sim.squad(SquadId(1)).unwrap());
        let neighbour = world
            .spawn(readout_bundle(
                SquadId(2),
                inside,
                paint,
                TextFont::default(),
            ))
            .id();
        world.run_system_once(project_overlays).unwrap();
        assert_eq!(world.get::<Visibility>(root), Some(&Visibility::Hidden));
        assert_eq!(
            world.get::<Visibility>(neighbour),
            Some(&Visibility::Inherited)
        );
        let paint = projected_chip_paint(world, neighbour);
        assert!(paint.max.y <= arc.y.floor());

        *world.get_mut::<RenderLayers>(ring).unwrap() = RenderLayers::none();
        world.run_system_once(project_overlays).unwrap();
        assert!(projected_chip(world.get::<Node>(neighbour).unwrap()).contains(arc));

        *world.get_mut::<RenderLayers>(ring).unwrap() = RenderLayers::default();
        *world.get_mut::<Visibility>(ring).unwrap() = Visibility::Hidden;
        world.run_system_once(project_overlays).unwrap();
        assert!(projected_chip(world.get::<Node>(neighbour).unwrap()).contains(arc));
    }

    #[test]
    fn bottom_edge_clamping_clears_the_full_close_view_ring() {
        let point = Vec2::new(320.0, 320.0);
        let view = Vec2::new(640.0, 360.0);
        let mut rows = [(SquadId(1), Entity::PLACEHOLDER, point)];
        let ring = Rect::from_center_size(point, Vec2::splat(32.0));
        layout_readouts(&mut rows, &[SquadId(1)], view, 1.0, vec![ring], |_| false);
        let size = Vec2::new(READOUT_ROOT_WIDTH, READOUT_ROOT_HEIGHT);
        let chip = Rect::from_center_size(rows[0].2 + Vec2::Y * (size.y * 0.5), size);
        assert!(chip.intersect(ring).is_empty());
        assert!(chip.min.cmpge(Vec2::ZERO).all() && chip.max.cmple(view).all());
    }

    fn readout_ids(app: &mut App) -> Vec<SquadId> {
        let world = app.world_mut();
        let mut query = world.query::<&ReadoutView>();
        let mut ids = query.iter(world).map(|view| view.0).collect::<Vec<_>>();
        ids.sort_unstable();
        ids
    }

    fn living_label(world: &World, readout: Entity) -> Entity {
        world
            .get::<Children>(readout)
            .unwrap()
            .iter()
            .find(|&child| world.get::<LivingLabel>(child).is_some())
            .unwrap()
    }

    #[test]
    fn bulwark_count_includes_a_soldier_with_a_subpixel_health_segment() {
        let scratch = Scratch::new("readout-subpixel-health");
        let app = game_app(&scratch, &["--scenario", SKELETON_SCENARIO]);
        let game = app.world().resource::<Match>();
        let mut squad = game.sim.squad(SquadId(1)).unwrap().clone();
        for (hp, last_segment, expected) in [(560_001, 4, "5"), (560_000, 4, "4"), (1, 0, "1")] {
            squad.hp = hp;
            let paint = ReadoutPaint::new(game, &squad);
            let Val::Px(width) = paint.segment_width(last_segment) else {
                panic!("expected a health segment width in pixels");
            };
            if hp == 560_000 {
                assert_eq!(width, 0.0);
            } else {
                assert!(width > 0.0 && width < 1.0);
            }
            let mut world = World::new();
            let root = world
                .spawn(readout_bundle(
                    squad.id,
                    Vec3::ZERO,
                    paint,
                    TextFont::default(),
                ))
                .id();
            assert_eq!(
                world.get::<Text>(living_label(&world, root)).unwrap().0,
                expected
            );
        }
    }

    #[test]
    fn bulwark_readout_updates_in_place_and_disappears_on_the_last_death() {
        const FIRST_FLOOD: Tick = 3_351;
        let scratch = Scratch::new("readout-flood-losses");
        let mut app = game_app(&scratch, &[]);
        let id = SquadId(1);
        let look = {
            let mut game = app.world_mut().resource_mut::<Match>();
            game.log.setup.scenario = af_sim::trace::Scenario {
                start_tick: FIRST_FLOOD,
                squads: [Layer::Deck, Layer::Underside]
                    .map(|layer| SquadSpawn {
                        seat: Seat::West,
                        unit: "Bulwark Squad".to_owned(),
                        at: Dest {
                            island: IslandId(6),
                            layer,
                            cell: Cell { col: 5, row: 12 },
                        },
                    })
                    .into(),
                ..default()
            };
            let mut data = GameData::builtin();
            // Flooding costs the Bulwark one 140 HP soldier per step.
            data.balance.tide.flood_hp_per_s = 2_800;
            game.log.data_hash = data.hash();
            game.sim = Sim::new(data, &game.log.setup).unwrap();
            let at = to_world(game.sim.world_pos(game.sim.squad(id).unwrap()));
            LookAt {
                x_m: at.x,
                y_m: at.z,
                distance_m: 200.0,
            }
        };
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        app.update();
        set_test_viewport(&mut app, UVec2::new(720, 400), 1.0);
        app.world_mut().write_message(look);
        app.update();

        // Only the Deck squad has a marker, even though both squads belong to the human.
        assert_eq!(readout_ids(&mut app), [id]);
        let root = {
            let world = app.world_mut();
            world
                .query_filtered::<Entity, With<ReadoutView>>()
                .single(world)
                .unwrap()
        };
        let label = living_label(app.world(), root);
        assert_eq!(
            app.world().get::<Visibility>(root),
            Some(&Visibility::Inherited)
        );
        assert_eq!(app.world().get::<Text>(label).unwrap().0, "5");
        assert_text_style::<LivingLabel>(&mut app, UiFont::Mono, 13.0, UiTheme::PRIMARY_TEXT);
        assert_ignores_pointer::<ReadoutView>(&mut app);

        let layout_ticks = |world: &mut World| {
            let mut nodes = world.query::<(Entity, Ref<Node>)>();
            let nodes = nodes.iter(world);
            nodes
                .map(|(entity, node)| (entity, node.last_changed()))
                .collect::<Vec<_>>()
        };
        app.update();
        let standing = layout_ticks(app.world_mut());
        app.update();
        assert!(
            layout_ticks(app.world_mut()) == standing,
            "a held battle under a still camera writes no UI node"
        );

        let text_change_tick = |world: &World| {
            world
                .entity(label)
                .get_ref::<Text>()
                .unwrap()
                .last_changed()
        };
        let initial_text_tick = text_change_tick(app.world());
        app.world_mut().write_message(LookAt {
            x_m: -700.0,
            ..look
        });
        app.update();
        assert_eq!(
            app.world().get::<Visibility>(root),
            Some(&Visibility::Hidden)
        );
        app.world_mut().write_message(look);
        app.update();
        assert_eq!(
            app.world().get::<Visibility>(root),
            Some(&Visibility::Inherited)
        );
        assert_eq!(text_change_tick(app.world()), initial_text_tick);

        for (offset, hp, expected) in [(1, 560_000, "4"), (4, 140_000, "1")] {
            advance(&mut app, FIRST_FLOOD + offset);
            let world = app.world();
            assert_eq!(world.resource::<Match>().sim.squad(id).unwrap().hp, hp);
            assert_eq!(world.get::<Visibility>(root), Some(&Visibility::Inherited));
            assert_eq!(world.get::<Text>(label).unwrap().0, expected);
        }
        // The simulation keeps the empty squad until the next tick.
        advance(&mut app, FIRST_FLOOD + 5);
        let sim = &app.world().resource::<Match>().sim;
        let squad = sim.squad(id).unwrap();
        assert_eq!(squad.living(sim.data().unit(squad.unit)), 0);
        assert!(readout_ids(&mut app).is_empty());
        assert!(app.world().get_entity(label).is_err());

        app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
        tap(&mut app, KeyCode::Escape);
        assert_eq!(
            app.world().resource::<State<MatchPhase>>().get(),
            &MatchPhase::PauseMenu
        );
        assert!(app.world().resource::<Match>().sim.squad(id).is_some());
        assert!(readout_ids(&mut app).is_empty());

        tap(&mut app, KeyCode::Escape);
        assert!(app.world().resource::<Match>().sim.squad(id).is_none());
        assert!(readout_ids(&mut app).is_empty());
    }

    #[test]
    fn a_newly_visible_squad_projects_its_current_readout_on_the_reveal_frame() {
        let scratch = Scratch::new("first-frame-readout");
        let mut app = game_app(&scratch, &["--scenario", SKELETON_SCENARIO]);
        let (own, enemy, hidden) = (SquadId(1), SquadId(2), SquadId(3));
        let dest = |col, row| Dest {
            island: IslandId(1),
            layer: Layer::Deck,
            cell: Cell { col, row },
        };
        let initial_sim_position = {
            let mut data = GameData::builtin();
            let bulwark = data.unit_named("Bulwark Squad").unwrap();
            let fire_rate = data.balance.combat.accumulator_full;
            let weapon = &mut data.units[usize::from(bulwark.0)].weapon;
            // Make the first volley take out a full health segment and pin the enemy in cover.
            weapon.fire_rate_pm = fire_rate;
            weapon.set_s = 0;
            weapon.damage = 80;
            weapon.suppression = 3_600;
            let mut game = app.world_mut().resource_mut::<Match>();
            game.log.setup.scenario.squads = [
                (Seat::West, "Bulwark Squad", 20),
                (Seat::East, "Tideline Skirmishers", 7),
                (Seat::East, "Tideline Skirmishers", 67),
            ]
            .map(|(seat, unit, col)| SquadSpawn {
                seat,
                unit: unit.to_owned(),
                at: dest(col, 30),
            })
            .to_vec();
            game.log.data_hash = data.hash();
            game.sim = Sim::new(data, &game.log.setup).unwrap();
            game.log.push(Command {
                tick: 0,
                seat: Seat::East,
                action: Action::Move {
                    squads: vec![enemy],
                    to: dest(7, 31),
                    attack: false,
                },
            });
            assert!(!game.sim.sees(Seat::West, enemy));
            to_world(game.sim.world_pos(game.sim.squad(enemy).unwrap()))
        };
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        app.update();
        assert_eq!(readout_ids(&mut app), [own]);
        assert_eq!(text_of::<LivingLabel>(&mut app), ["5"]);
        let before = {
            let world = app.world_mut();
            let mut squads = world.query::<(&SquadView, &Transform)>();
            squads
                .iter(world)
                .find(|(view, _)| view.0 == enemy)
                .unwrap()
                .1
                .translation
        };

        set_test_viewport(&mut app, UVec2::new(1_280, 720), 1.0);
        app.world_mut().write_message(LookAt {
            x_m: -291.0,
            y_m: 0.0,
            distance_m: 300.0,
        });
        // One 50 ms simulation tick and a half tick of interpolation in the same frame.
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            75,
        )));
        app.update();
        assert_eq!(readout_ids(&mut app), [own, enemy]);

        let world = app.world_mut();
        let sim = &world.resource::<Match>().sim;
        assert_eq!(sim.tick(), 1);
        assert!(sim.sees(Seat::West, enemy));
        assert!(!sim.sees(Seat::West, hidden));
        let squad = sim.squad(enemy).unwrap();
        assert_eq!(sim.cover(enemy), Cover::High);
        assert_eq!(squad.hp, 410_000);
        assert_eq!(squad.suppression, 63_000);
        let travel = to_world(sim.world_pos(squad)) - initial_sim_position;
        assert!(travel.length() > 0.1);
        let expected_anchor = before + travel * 0.5;

        let mut cameras = world.query_filtered::<(&Camera, &GlobalTransform), With<Camera3d>>();
        let (camera, eye) = cameras.single(world).unwrap();
        let projected = camera.world_to_viewport(eye, expected_anchor).unwrap();
        let mut readouts =
            world.query::<(Entity, &ReadoutView, &OverlayAnchor, &Node, &Visibility)>();
        for (root, view, anchor, node, visibility) in readouts.iter(world) {
            assert_eq!(*visibility, Visibility::Inherited);
            let expected = if view.0 == enemy { "4" } else { "5" };
            assert_eq!(
                world.get::<Text>(living_label(world, root)).unwrap().0,
                expected
            );
            if view.0 == enemy {
                assert!(anchor.0.abs_diff_eq(expected_anchor, 0.001));
                let (Val::Px(left), Val::Px(top)) = (node.left, node.top) else {
                    panic!("the enemy readout should have a projected position");
                };
                let expected_position = projected + Vec2::new(0.0, readout_top_offset(1.0));
                assert!(Vec2::new(left, top).abs_diff_eq(expected_position, 0.01));
            }
        }

        let mut segments = world.query::<(&ReadoutSegment, &Node, &BackgroundColor)>();
        let segments: BTreeMap<_, _> = segments
            .iter(world)
            .map(|(segment, node, color)| ((segment.0, segment.1), (node.width, color.0)))
            .collect();
        assert_eq!(segments.len(), 10);
        for (index, fraction) in (0..5).zip([1.0, 1.0, 1.0, 80.0 / 110.0, 0.0]) {
            assert_eq!(
                segments[&(own, index)],
                (Val::Px(READOUT_SEGMENT_WIDTH), UiTheme::OWN_HEALTH),
            );
            let (Val::Px(width), color) = segments[&(enemy, index)] else {
                panic!("expected a health segment width in pixels");
            };
            assert!((width - READOUT_SEGMENT_WIDTH * fraction).abs() < 0.001);
            assert_eq!(color, UiTheme::ENEMY_HEALTH);
        }

        let mut cover = world.query::<(&CoverLabel, &Node, &Text)>();
        let (_, node, label) = cover
            .iter(world)
            .find(|(label, ..)| label.0 == enemy)
            .unwrap();
        assert_eq!(node.display, Display::Flex);
        assert_eq!(label.0, text::COVER_HIGH);
        let mut pinned = world.query::<(&PinnedLabel, &Node, &Text)>();
        let (_, node, label) = pinned
            .iter(world)
            .find(|(label, ..)| label.0 == enemy)
            .unwrap();
        assert_eq!(node.display, Display::Flex);
        assert_eq!(label.0, text::PINNED);
        let mut fills = world.query::<(&SuppressionFill, &Node, &BackgroundColor)>();
        let (_, node, color) = fills
            .iter(world)
            .find(|(fill, ..)| fill.0 == enemy)
            .unwrap();
        let Val::Percent(width) = node.width else {
            panic!("expected a suppression fill percentage");
        };
        assert!((width - 63.0).abs() < 0.001);
        assert_eq!(color.0, UiTheme::PINNED);
        assert_ignores_pointer::<ReadoutView>(&mut app);

        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::Results);
        app.update();
        assert!(readout_ids(&mut app).is_empty());
        assert!(text_of::<LivingLabel>(&mut app).is_empty());
    }

    #[test]
    fn hidden_squads_have_no_readout() {
        let scratch = Scratch::new("firefight-readouts");
        let mut app = game_app(&scratch, &["--scenario", FIREFIGHT_SCENARIO]);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        app.update();
        app.world_mut().resource_mut::<Match>().sim.step(&[]);
        app.update();

        assert_eq!(
            readout_ids(&mut app),
            [
                SquadId(1),
                SquadId(2),
                SquadId(3),
                SquadId(4),
                SquadId(6),
                SquadId(7)
            ]
        );
        {
            let world = app.world_mut();
            let mut labels = world.query::<(&CoverLabel, &Text)>();
            assert!(labels.iter(world).any(|(label, label_text)| {
                label.0 == SquadId(1) && label_text.0 == text::COVER_HIGH
            }));
        }
        assert_ignores_pointer::<ReadoutView>(&mut app);
        let world = app.world_mut();
        let mut readouts = world.query_filtered::<Entity, With<ReadoutView>>();
        for entity in readouts.iter(world) {
            let node = assert_surface(world, entity, Elevation::Chip.spec());
            assert_eq!(node.width, Val::Px(64.0));
            assert_eq!(node.height, Val::Auto);
            assert_eq!(node.position_type, PositionType::Absolute);
        }
        let mut suppression = world.query_filtered::<&ChildOf, With<SuppressionFill>>();
        for track in suppression.iter(world) {
            let node = assert_surface(
                world,
                track.parent(),
                SurfaceSpec {
                    radius_px: 2.0,
                    ..Elevation::Flush.spec()
                },
            );
            assert_eq!(node.height, Val::Px(5.0));
        }
    }

    const VOLLEY_OWN: SquadId = SquadId(1);
    const VOLLEY_VISIBLE_ENEMY: SquadId = SquadId(2);
    const VOLLEY_HIDDEN_ENEMY: SquadId = SquadId(4);

    fn squad_volley_app(scratch: &Scratch) -> App {
        let scenario = sight_scenario(scratch);
        let mut app = game_app(scratch, &["--scenario", scenario.to_str().unwrap()]);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        app.update();
        advance(&mut app, 1);
        // Keep the sight snapshot fixed while the HUD clock advances, so only injected volleys count.
        app.world_mut()
            .resource_mut::<Time<Fixed>>()
            .set_timestep(Duration::from_secs(1));

        let game = app.world().resource::<Match>();
        assert_eq!(game.sim.squad(VOLLEY_OWN).unwrap().seat, game.human);
        for id in [VOLLEY_VISIBLE_ENEMY, VOLLEY_HIDDEN_ENEMY] {
            assert_eq!(game.sim.squad(id).unwrap().seat, game.human.other());
        }
        assert!(game.sim.sees(game.human, VOLLEY_VISIBLE_ENEMY));
        assert!(!game.sim.sees(game.human, VOLLEY_HIDDEN_ENEMY));
        app
    }

    fn write_squad_volley(app: &mut App, squad: SquadId, target: SquadId) {
        let world = app.world_mut();
        let tick = world.resource::<Match>().sim.tick();
        world.write_message(SimEventMsg {
            tick,
            event: SimEvent::VolleyFired {
                squad,
                target: Target::Squad(target),
            },
            // Let the message reach the HUD's own checks on both endpoints.
            known_to_human: true,
        });
    }

    #[test]
    fn visible_squad_volleys_trace_in_the_shooters_colours_for_150_ms() {
        let scratch = Scratch::new("squad-tracer-lifetime");
        let mut app = squad_volley_app(&scratch);
        let [own, enemy] = {
            let sim = &app.world().resource::<Match>().sim;
            [VOLLEY_OWN, VOLLEY_VISIBLE_ENEMY]
                .map(|id| to_world(sim.world_pos(sim.squad(id).unwrap())))
        };

        write_squad_volley(&mut app, VOLLEY_OWN, VOLLEY_VISIBLE_ENEMY);
        write_squad_volley(&mut app, VOLLEY_VISIBLE_ENEMY, VOLLEY_OWN);
        app.update();

        let entities = {
            let world = app.world_mut();
            let mut tracers = world.query::<(Entity, &TracerView, &BackgroundColor)>();
            assert_eq!(tracers.iter(world).count(), 2);
            [
                (own, enemy, UiTheme::OWN_HEALTH),
                (enemy, own, UiTheme::ENEMY_HEALTH),
            ]
            .map(|(from, to, ink)| {
                let (entity, tracer, colour) = tracers
                    .iter(world)
                    .find(|(_, tracer, _)| tracer.from == from)
                    .expect("a tracer starts at the shooter's world position");
                assert_eq!(tracer.to, to);
                assert_eq!(colour.0, ink);
                entity
            })
        };

        let lifetime = Duration::from_millis(150);
        let before_expiry = Duration::from_micros(1);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(lifetime - before_expiry));
        app.update();
        for entity in entities {
            assert!(app.world().get::<TracerView>(entity).is_some());
        }

        app.insert_resource(TimeUpdateStrategy::ManualDuration(before_expiry));
        app.update();
        for entity in entities {
            assert!(app.world().get_entity(entity).is_err());
        }
    }

    #[test]
    fn squad_volleys_hide_unseen_shooters_and_targets() {
        let scratch = Scratch::new("squad-tracer-fog");
        let mut app = squad_volley_app(&scratch);

        for (shooter, target) in [
            (VOLLEY_HIDDEN_ENEMY, VOLLEY_OWN),
            (VOLLEY_OWN, VOLLEY_HIDDEN_ENEMY),
        ] {
            write_squad_volley(&mut app, shooter, target);
            app.update();

            let world = app.world_mut();
            assert_eq!(
                world.query::<&TracerView>().iter(world).count(),
                0,
                "the volley from {shooter:?} to {target:?} exposed a hidden endpoint",
            );
        }
    }

    // Lowbell's southwest Pylon, with a lone West Bulwark staged 20 m from its footprint.
    const LOWBELL_PYLON: AnchorId = AnchorId(12);
    const PYLON_POINT: Vec3 = Vec3::new(535.0, 400.0, 65.0);
    const PYLON_ATTACKER: SquadId = SquadId(1);

    fn pylon_volley_app(scratch: &Scratch, seat: &str) -> App {
        let mut app = game_app(scratch, &["--seat", seat]);
        let target = Target::Pylon(LOWBELL_PYLON);
        {
            let mut game = app.world_mut().resource_mut::<Match>();
            let anchor = game.sim.anchors()[usize::from(LOWBELL_PYLON.0)];
            assert_eq!(anchor.holder, Some(Seat::East));
            let Cell { col, row } = anchor.pylon_cells.min;
            game.log.setup.scenario.squads.push(SquadSpawn {
                seat: Seat::West,
                unit: "Bulwark Squad".to_owned(),
                at: Dest {
                    island: anchor.island,
                    layer: Layer::Deck,
                    cell: Cell { col: col - 10, row },
                },
            });
            game.sim = Sim::new(GameData::builtin(), &game.log.setup).unwrap();
            game.log.push(Command {
                tick: 1,
                seat: Seat::West,
                action: Action::Attack {
                    squads: vec![PYLON_ATTACKER],
                    target,
                },
            });
        }
        let volley = SimEvent::VolleyFired {
            squad: PYLON_ATTACKER,
            target,
        };
        for _ in 0..2 * TICK_HZ {
            app.update();
            let sim = &app.world().resource::<Match>().sim;
            if sim.events().contains(&volley) {
                return app;
            }
        }
        panic!("the Bulwark did not fire on Lowbell's Pylon within two seconds");
    }

    #[test]
    fn a_held_pylon_pings_without_revealing_an_unseen_shooter() {
        let scratch = Scratch::new("pylon-ping");
        let mut app = pylon_volley_app(&scratch, "east");
        let world = app.world_mut();
        let sim = &world.resource::<Match>().sim;
        assert!(!sim.sees(Seat::East, PYLON_ATTACKER));
        let (ping, anchor) = world
            .query::<(&PingView, &OverlayAnchor)>()
            .single(world)
            .unwrap();
        assert_eq!(ping.0, Target::Pylon(LOWBELL_PYLON));
        assert_eq!(anchor.0, PYLON_POINT);
        assert_eq!(world.query::<&TracerView>().iter(world).count(), 0);
    }

    #[test]
    fn an_own_volley_traces_to_the_pylon_without_pinging_the_attacker() {
        let scratch = Scratch::new("pylon-tracer");
        let mut app = pylon_volley_app(&scratch, "west");
        let world = app.world_mut();
        let sim = &world.resource::<Match>().sim;
        let shooter = to_world(sim.world_pos(sim.squad(PYLON_ATTACKER).unwrap()));
        let tracer = world.query::<&TracerView>().single(world).unwrap();
        assert_eq!(tracer.from, shooter);
        assert_eq!(tracer.to, PYLON_POINT);
        assert_eq!(world.query::<&PingView>().iter(world).count(), 0);
    }

    #[test]
    fn a_live_ping_survives_tiny_or_unavailable_viewports() {
        let scratch = Scratch::new("ping-viewport");
        let mut app = game_app(&scratch, &["--scenario", FIREFIGHT_SCENARIO]);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO))
            .insert_resource(UiScale(2.0));
        app.update();

        let squad = SquadId(2);
        let target = Target::Squad(squad);
        app.world_mut().resource_mut::<Selection>().0 = vec![squad];
        app.world_mut().write_message(SimEventMsg {
            tick: 0,
            event: SimEvent::UnderAttack {
                seat: Seat::West,
                what: target,
            },
            known_to_human: true,
        });
        app.update();

        let world = app.world_mut();
        let ping = world
            .query_filtered::<Entity, With<PingView>>()
            .single(world)
            .unwrap();
        assert_eq!(world.get::<Visibility>(ping), Some(&Visibility::Hidden));
        let camera_entity = world
            .query_filtered::<Entity, With<Camera3d>>()
            .single(world)
            .unwrap();

        let target_size = UVec2::new(1280, 720);
        set_test_viewport(&mut app, target_size, 2.0);
        let world = app.world_mut();
        let camera = world.get::<Camera>(camera_entity).unwrap();
        let eye = world.get::<GlobalTransform>(camera_entity).unwrap();
        // Off-screen to the right, one quarter down the viewport. Keep the
        // same lens as the viewport changes to isolate the HUD projection.
        let anchor = camera
            .ndc_to_world(eye, Vec3::new(3.0, 0.5, 0.001))
            .unwrap();
        let behind = eye.transform_point(Vec3::Z * 100.0);
        world.get_mut::<OverlayAnchor>(ping).unwrap().0 = anchor;

        // The display scale and UI scale are both 2, so 96 physical pixels fit one ping.
        let normal = (Some(UVec2::new(800, 480)), Some(Vec2::new(188.0, 30.0)));
        for (physical_size, expected) in [
            normal,
            (Some(UVec2::new(32, 480)), Some(Vec2::new(4.0, 30.0))),
            (Some(UVec2::new(800, 64)), Some(Vec2::new(188.0, 8.0))),
            (Some(UVec2::splat(96)), Some(Vec2::splat(12.0))),
            (Some(UVec2::new(0, 480)), None),
            normal,
            (Some(UVec2::new(800, 0)), None),
            normal,
            (None, None),
            normal,
        ] {
            let mut camera = app.world_mut().get_mut::<Camera>(camera_entity).unwrap();
            camera.viewport = physical_size.map(|physical_size| Viewport {
                physical_position: UVec2::new(80, 40),
                physical_size,
                ..default()
            });
            camera.computed.target_info = physical_size.map(|_| RenderTargetInfo {
                physical_size: target_size,
                scale_factor: 2.0,
            });
            app.update();

            let world = app.world();
            assert_eq!(world.get::<PingView>(ping).unwrap().0, target);
            assert_eq!(world.resource::<Selection>().0, [squad]);
            if let Some(expected) = expected {
                assert_eq!(world.get::<Visibility>(ping), Some(&Visibility::Inherited));
                let node = world.get::<Node>(ping).unwrap();
                let (Val::Px(x), Val::Px(y)) = (node.left, node.top) else {
                    panic!("expected a projected ping position in pixels");
                };
                assert!(
                    Vec2::new(x, y).abs_diff_eq(expected, 0.01),
                    "viewport {physical_size:?}: expected {expected:?}, got ({x}, {y})"
                );
            } else {
                assert_eq!(world.get::<Visibility>(ping), Some(&Visibility::Hidden));
            }
        }

        for (point, visibility) in [
            (behind, Visibility::Hidden),
            (anchor, Visibility::Inherited),
            (Vec3::NAN, Visibility::Hidden),
            (anchor, Visibility::Inherited),
        ] {
            app.world_mut().get_mut::<OverlayAnchor>(ping).unwrap().0 = point;
            app.update();
            assert_eq!(app.world().get::<Visibility>(ping), Some(&visibility));
        }
    }

    #[test]
    fn ping_cooldown_resets_on_f9_round_trip_and_survives_pause() {
        let scratch = Scratch::new("ping-round-trip");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        app.update();
        assert_eq!(
            app.world().resource::<State<AppState>>().get(),
            &AppState::Home
        );
        tap(&mut app, KeyCode::F9);
        assert_eq!(
            app.world().resource::<State<AppState>>().get(),
            &AppState::Match
        );
        // The try-out waits for its player.
        tap(&mut app, KeyCode::Space);

        // The ordinary launch has no squads, so use two human-held Pylons.
        let game = app.world().resource::<Match>();
        let mut held = game
            .sim
            .anchors()
            .iter()
            .filter(|anchor| anchor.holder == Some(game.human));
        let target = Target::Pylon(held.next().unwrap().id);
        let other_target = Target::Pylon(held.next().unwrap().id);
        let attack = |app: &mut App, what, known_to_human| {
            let world = app.world_mut();
            let game = world.resource::<Match>();
            world.write_message(SimEventMsg {
                tick: game.sim.tick(),
                event: SimEvent::UnderAttack {
                    seat: game.human,
                    what,
                },
                known_to_human,
            });
            app.update();
        };
        let pings = |app: &mut App| {
            let world = app.world_mut();
            world
                .query::<(Entity, &PingView)>()
                .iter(world)
                .map(|(entity, view)| (entity, view.0))
                .collect::<Vec<_>>()
        };

        attack(&mut app, target, true);
        let [(old_ping, old_target)]: [_; 1] =
            pings(&mut app).try_into().expect("one initial ping");
        assert_eq!(old_target, target);

        tap(&mut app, KeyCode::F9);
        assert_eq!(
            app.world().resource::<State<AppState>>().get(),
            &AppState::Home
        );
        assert!(app.world().resource::<Time<Virtual>>().elapsed_secs() < readout::PING_SHOWN_S);
        assert!(app.world().get_entity(old_ping).is_err());
        assert!(pings(&mut app).is_empty());

        tap(&mut app, KeyCode::F9);
        assert_eq!(
            app.world().resource::<State<AppState>>().get(),
            &AppState::Match
        );
        attack(&mut app, target, false);
        assert!(pings(&mut app).is_empty());
        attack(&mut app, target, true);
        let [(_, new_target)]: [_; 1] = pings(&mut app).try_into().expect("one ping on reentry");
        assert_eq!(new_target, target);

        // Let the new marker expire so only the cooldown can suppress another one.
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            250,
        )));
        for _ in 0..13 {
            app.update();
        }
        app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
        assert!(pings(&mut app).is_empty());
        attack(&mut app, target, true);
        assert!(pings(&mut app).is_empty());

        tap(&mut app, KeyCode::Escape);
        assert_eq!(
            app.world().resource::<State<MatchPhase>>().get(),
            &MatchPhase::PauseMenu
        );
        tap(&mut app, KeyCode::Escape);
        assert_eq!(
            app.world().resource::<State<MatchPhase>>().get(),
            &MatchPhase::Running
        );
        attack(&mut app, target, true);
        assert!(pings(&mut app).is_empty());
        attack(&mut app, other_target, true);
        let [(_, fresh_target)]: [_; 1] = pings(&mut app)
            .try_into()
            .expect("one ping for the other target");
        assert_eq!(fresh_target, other_target);
        assert!(app.world().resource::<Time<Virtual>>().elapsed_secs() < readout::PING_REPEAT_S);
    }

    #[test]
    fn an_under_attack_message_pings_once_for_the_human_seat_and_expires() {
        let scratch = Scratch::new("firefight-ping");
        let mut app = game_app(&scratch, &["--scenario", FIREFIGHT_SCENARIO]);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        app.update();
        let event = SimEventMsg {
            tick: 0,
            event: SimEvent::UnderAttack {
                seat: af_sim::Seat::West,
                what: Target::Squad(SquadId(2)),
            },
            known_to_human: true,
        };
        for _ in 0..3 {
            app.world_mut().write_message(event.clone());
            app.update();
        }
        {
            let world = app.world_mut();
            let mut pings = world.query::<&PingView>();
            assert_eq!(pings.iter(world).count(), 1);
        }

        app.world_mut().write_message(SimEventMsg {
            tick: 0,
            event: SimEvent::UnderAttack {
                seat: af_sim::Seat::East,
                what: Target::Squad(SquadId(2)),
            },
            known_to_human: true,
        });
        app.update();
        {
            let world = app.world_mut();
            let mut pings = world.query::<&PingView>();
            assert_eq!(pings.iter(world).count(), 1);
        }

        app.world_mut().write_message(SimEventMsg {
            tick: 0,
            event: SimEvent::UnderAttack {
                seat: af_sim::Seat::West,
                what: Target::Squad(SquadId(3)),
            },
            known_to_human: false,
        });
        app.update();
        {
            let world = app.world_mut();
            let mut pings = world.query::<&PingView>();
            assert_eq!(pings.iter(world).count(), 1);
        }

        // Virtual time clamps each frame to 250 ms, so advance through the full
        // three-second lifetime instead of supplying one oversized frame.
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            250,
        )));
        for _ in 0..11 {
            app.update();
        }
        {
            let world = app.world_mut();
            let mut pings = world.query::<&PingView>();
            assert_eq!(pings.iter(world).count(), 1);
        }
        app.update();
        {
            let world = app.world_mut();
            let mut pings = world.query::<&PingView>();
            assert_eq!(pings.iter(world).count(), 0);
        }
    }

    #[test]
    fn a_tracer_stands_while_the_player_pauses() {
        let scratch = Scratch::new("tracer-in-a-pause");
        let mut app = squad_volley_app(&scratch);
        write_squad_volley(&mut app, VOLLEY_OWN, VOLLEY_VISIBLE_ENEMY);
        app.update();
        let world = app.world_mut();
        let tracer = world
            .query_filtered::<Entity, With<TracerView>>()
            .single(world)
            .unwrap();

        app.world_mut().resource_mut::<BattlePace>().toggle_pause();
        app.insert_resource(TimeUpdateStrategy::ManualDuration(4 * FRAME));
        for _ in 0..10 {
            app.update();
        }
        assert!(app.world().get::<TracerView>(tracer).is_some());
        app.world_mut().resource_mut::<BattlePace>().toggle_pause();
        app.update();
        assert!(app.world().get_entity(tracer).is_err());
    }

    /// The skeleton battle on a laid-out screen. Its time stands still, so only what a test does
    /// changes anything.
    fn laid_out_battle(
        scratch: &Scratch,
        flags: &[&str],
        prepare: impl FnOnce(&mut App),
    ) -> (App, Entity) {
        laid_out_scenario(scratch, SKELETON_SCENARIO, flags, prepare)
    }

    fn laid_out_scenario(
        scratch: &Scratch,
        scenario: &str,
        flags: &[&str],
        prepare: impl FnOnce(&mut App),
    ) -> (App, Entity) {
        let flags = [&["--scenario", scenario][..], flags].concat();
        let mut app = game_app_with(scratch, &flags, |app| {
            add_ui_layout(app);
            app.add_plugins(ButtonPlugin);
            open_the_screen(app);
            prepare(app);
        });
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        // The first frame brings the theme with its fonts.
        app.update();
        load_theme_fonts(&mut app);
        settle(&mut app);
        let world = app.world_mut();
        let screen = world
            .query_filtered::<Entity, With<PrimaryWindow>>()
            .single(world)
            .unwrap();
        (app, screen)
    }

    fn waiting_battle(scratch: &Scratch) -> (App, Entity) {
        laid_out_battle(scratch, &["--paused-start"], |_| {})
    }

    fn settle(app: &mut App) {
        for _ in 0..4 {
            app.update();
        }
    }

    fn let_time_run(app: &mut App, frames: u32) {
        app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
        for _ in 0..frames {
            app.update();
        }
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        settle(app);
    }

    fn time_button(app: &mut App, wanted: TimeButton) -> Entity {
        let world = app.world_mut();
        world
            .query::<(Entity, &BattleTimeButton)>()
            .iter(world)
            .find(|(_, button)| button.0 == wanted)
            .expect("the button")
            .0
    }

    fn click(app: &mut App, screen: Entity, button: TimeButton) {
        let entity = time_button(app, button);
        let at = rect_on_screen(app, entity).center();
        press_at(app, screen, at);
        release(app, screen);
    }

    fn speed(app: &App) -> HomeSpeed {
        app.world().resource::<BattlePace>().speed()
    }

    fn lit(app: &mut App) -> Vec<TimeButton> {
        let mut buttons = TimeButton::ALL.to_vec();
        buttons.retain(|&button| {
            let entity = time_button(app, button);
            app.world().get::<Skin>(entity) == Some(&Skin::Button(ButtonLook::Brass))
        });
        buttons
    }

    fn grey(app: &mut App) -> Vec<TimeButton> {
        let mut buttons = TimeButton::ALL.to_vec();
        buttons.retain(|&button| {
            let entity = time_button(app, button);
            app.world().get::<InteractionDisabled>(entity).is_some()
        });
        buttons
    }

    #[test]
    fn a_click_sets_the_battles_speed_and_a_press_on_the_lit_one_goes_back_to_normal() {
        let scratch = Scratch::new("battle-buttons");
        let (mut app, screen) = waiting_battle(&scratch);
        assert_eq!(lit(&mut app), [PausePlay], "it opens paused");
        let presses: [(TimeButton, HomeSpeed, &[TimeButton]); 11] = [
            (PausePlay, HomeSpeed::One, &[]),
            (Double, HomeSpeed::Two, &[Double]),
            (Double, HomeSpeed::One, &[]),
            (Triple, HomeSpeed::Three, &[Triple]),
            (Triple, HomeSpeed::One, &[]),
            (Double, HomeSpeed::Two, &[Double]),
            (Triple, HomeSpeed::Three, &[Triple]),
            (PausePlay, HomeSpeed::Paused, &[PausePlay]),
            (PausePlay, HomeSpeed::Three, &[Triple]),
            (PausePlay, HomeSpeed::Paused, &[PausePlay]),
            (Double, HomeSpeed::Two, &[Double]),
        ];
        for (button, wanted, now_lit) in presses {
            click(&mut app, screen, button);
            assert_eq!(speed(&app), wanted, "after {button:?}");
            assert_eq!(lit(&mut app), now_lit, "after {button:?}");
            assert!(grey(&mut app).is_empty(), "3x is never locked in a battle");
        }
    }

    #[test]
    fn each_faster_button_starts_a_waiting_battle_at_its_own_speed() {
        for (name, button, steps) in [
            ("battle-starts-play", PausePlay, 10),
            ("battle-starts-2x", Double, 20),
            ("battle-starts-3x", Triple, 30),
        ] {
            let scratch = Scratch::new(name);
            let (mut app, screen) = waiting_battle(&scratch);
            let_time_run(&mut app, 10);
            assert_eq!(app.world().resource::<Match>().sim.tick(), 0);
            click(&mut app, screen, button);
            let_time_run(&mut app, 10);
            assert_eq!(app.world().resource::<Match>().sim.tick(), steps, "{name}");
        }
    }

    #[test]
    fn a_click_on_the_strip_beside_the_buttons_reaches_the_world() {
        let scratch = Scratch::new("battle-buttons-strip");
        let (mut app, screen) = waiting_battle(&scratch);
        let [play, double, _] = TimeButton::ALL.map(|button| {
            let entity = time_button(&mut app, button);
            rect_on_screen(&app, entity)
        });
        let world = app.world_mut();
        let clock = world
            .query_filtered::<Entity, With<TideClockText>>()
            .single(world)
            .unwrap();
        let clock = rect_on_screen(&app, clock);
        let gap = Vec2::new((play.max.x + double.min.x) / 2.0, play.center().y);
        for (at, reaches) in [
            (play.center(), false),
            (gap, true),
            (double.center(), false),
            (clock.center(), true),
        ] {
            point_at(&mut app, screen, at);
            app.update();
            let found = app.world_mut().run_system_once(pointer_reaches_scene);
            assert_eq!(found.unwrap(), reaches, "at {at:?}");
        }
    }

    fn rects<F: bevy::ecs::query::QueryFilter>(app: &mut App) -> Vec<Rect> {
        let world = app.world_mut();
        let found: Vec<Entity> = world.query_filtered::<Entity, F>().iter(world).collect();
        found
            .into_iter()
            .map(|entity| rect_on_screen(app, entity))
            .collect()
    }

    #[test]
    fn the_buttons_and_the_paused_line_have_room_on_both_window_sizes() {
        for weighing in [false, true] {
            let scratch = Scratch::new(&format!("battle-buttons-room-{weighing}"));
            let (mut app, screen) = laid_out_battle(&scratch, &["--paused-start"], |app| {
                if weighing {
                    app.init_resource::<Weighing>();
                }
            });
            // The frame rate shows its first figure after twelve frames.
            let_time_run(&mut app, 14);
            for (size, room, height) in [
                (SCREEN, ButtonRoom::Full, BUTTON_PX),
                (
                    UVec2::new(720, 400),
                    ButtonRoom::Compact,
                    COMPACT_BUTTON_HEIGHT_PX,
                ),
            ] {
                resize_view(&mut app, screen, size, 1.0);
                settle(&mut app);
                let window = Rect::from_corners(Vec2::ZERO, size.as_vec2());
                let line = rects::<With<PausedStartText>>(&mut app)[0];
                let mut kept = vec![("the paused line", line)];
                for button in TimeButton::ALL {
                    let entity = time_button(&mut app, button);
                    let hit = rect_on_screen(&app, entity);
                    assert_eq!(hit.size(), Vec2::new(button.width(room), height));
                    kept.push(("a button", hit));
                }
                let frame_rate = rects::<With<FrameRateReadout>>(&mut app);
                assert!(!frame_rate[0].is_empty(), "the frame rate is shown");
                let times_left = rects::<With<TimeLeftText>>(&mut app);
                assert_eq!(times_left.len(), usize::from(weighing));
                let others = [
                    frame_rate,
                    times_left,
                    rects::<With<TideClockText>>(&mut app),
                    rects::<With<NextPeakText>>(&mut app),
                    rects::<With<WorldAnchorExclusion>>(&mut app),
                    attack_move_hint(&mut app),
                ]
                .concat();
                for (name, rect) in kept {
                    assert!(
                        window.contains(rect.min) && window.contains(rect.max),
                        "{name} at {rect:?} in {size:?}"
                    );
                    for other in &others {
                        assert!(
                            rect.intersect(*other).is_empty(),
                            "{name} at {rect:?} over {other:?} in {size:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn at_the_battles_start_no_island_name_lies_on_a_squad_or_its_readout() {
        const FRAMES_OF_A_GLIDE: u32 = 20;
        let scratch = Scratch::new("battle-start-names");
        let (mut app, screen) = waiting_battle(&scratch);
        for size in [SCREEN, UVec2::new(720, 400)] {
            resize_view(&mut app, screen, size, 1.0);
            settle(&mut app);
            let_time_run(&mut app, FRAMES_OF_A_GLIDE);
            let names = shown_rects::<With<IslandLabel>>(&mut app);
            let readouts = shown_rects::<With<ReadoutView>>(&mut app);
            let figures = squad_figures(&mut app);
            assert!(!names.is_empty(), "no name in {size:?}");
            assert!(!readouts.is_empty(), "no readout in {size:?}");
            assert!(!figures.is_empty(), "no squad figures in {size:?}");
            for name in &names {
                for squad in readouts.iter().chain(&figures) {
                    assert!(
                        name.intersect(*squad).is_empty(),
                        "a name at {name:?} over a squad at {squad:?} in {size:?}"
                    );
                }
            }
            app.update();
            assert_eq!(
                shown_rects::<With<IslandLabel>>(&mut app),
                names,
                "a name moved while nothing else did"
            );
        }
    }

    fn shown_rects<F: bevy::ecs::query::QueryFilter>(app: &mut App) -> Vec<Rect> {
        let world = app.world_mut();
        let found: Vec<Entity> = world
            .query_filtered::<(Entity, &Visibility), F>()
            .iter(world)
            .filter(|&(_, visibility)| *visibility != Visibility::Hidden)
            .map(|(entity, _)| entity)
            .collect();
        found
            .into_iter()
            .map(|entity| rect_on_screen(app, entity))
            .collect()
    }

    fn squad_figures(app: &mut App) -> Vec<Rect> {
        let world = app.world_mut();
        world
            .query::<&SquadPick>()
            .iter(world)
            .filter_map(|pick| pick.glyph)
            .collect()
    }

    /// The height of the paused line's words and of the room its box leaves for them.
    fn paused_line_heights(app: &mut App) -> (f32, f32) {
        let world = app.world_mut();
        let (node, words) = world
            .query_filtered::<(&ComputedNode, &TextLayoutInfo), With<PausedStartText>>()
            .single(world)
            .expect("one paused line");
        (words.size.y, node.content_box().height())
    }

    #[test]
    fn the_paused_lines_box_is_as_high_as_its_words() {
        let scratch = Scratch::new("battle-paused-box");
        let (mut app, screen) = waiting_battle(&scratch);
        let mut heights = Vec::new();
        // The narrowest one makes the words take a second line.
        for size in [SCREEN, UVec2::new(720, 400), UVec2::new(300, 400)] {
            resize_view(&mut app, screen, size, 1.0);
            settle(&mut app);
            let (words, room) = paused_line_heights(&mut app);
            assert!(words > 0.0, "no words in {size:?}");
            assert!(
                (room - words).abs() <= 1.0,
                "a box for {room} px around words of {words} px in {size:?}"
            );
            heights.push(words);
        }
        assert!(heights[2] > 1.5 * heights[0], "one line only: {heights:?}");
    }

    /// The words themselves: the row they stand in is as wide as the window.
    fn attack_move_hint(app: &mut App) -> Vec<Rect> {
        let world = app.world_mut();
        let chip = world
            .query_filtered::<&Children, With<AttackMoveHint>>()
            .single(world)
            .unwrap()[0];
        vec![rect_on_screen(app, chip)]
    }

    /// The line that says how to begin, while it is shown.
    fn paused_line(app: &mut App) -> Option<String> {
        let world = app.world_mut();
        let visibility = world
            .query_filtered::<&Visibility, With<PausedStart>>()
            .single(world)
            .unwrap();
        if *visibility == Visibility::Hidden {
            return None;
        }
        text_of::<PausedStartText>(app).pop()
    }

    #[test]
    fn a_waiting_battle_names_the_key_that_begins_it_until_time_has_run() {
        let scratch = Scratch::new("battle-paused-line");
        let (mut app, _) = waiting_battle(&scratch);
        let words = |app: &mut App| paused_line(app).expect("the line");
        assert_eq!(
            words(&mut app),
            "Paused. Press Space or give an order to begin."
        );
        app.world_mut().write_message(Rebind {
            action: crate::Action::HomePause,
            binding: Binding::Key(KeyCode::KeyN),
        });
        settle(&mut app);
        assert_eq!(
            words(&mut app),
            "Paused. Press N or give an order to begin."
        );

        tap(&mut app, KeyCode::KeyN);
        assert_eq!(paused_line(&mut app), None);
        let_time_run(&mut app, 5);
        tap(&mut app, KeyCode::KeyN);
        assert_eq!(speed(&app), HomeSpeed::Paused);
        assert_eq!(paused_line(&mut app), None, "a later pause needs no help");
    }

    #[test]
    fn the_paused_line_goes_with_the_first_order_and_a_running_start_never_shows_it() {
        let scratch = Scratch::new("battle-paused-line-order");
        let (mut app, _) = waiting_battle(&scratch);
        assert!(paused_line(&mut app).is_some());
        let order = Action::Stop {
            squads: vec![SquadId(1)],
        };
        app.world_mut().resource_mut::<Match>().outbox.push(order);
        settle(&mut app);
        assert_eq!(speed(&app), HomeSpeed::One);
        assert_eq!(paused_line(&mut app), None);

        let (mut running, _) = laid_out_battle(&scratch, &[], |_| {});
        assert_eq!(speed(&running), HomeSpeed::One);
        assert_eq!(paused_line(&mut running), None);
    }

    #[test]
    fn the_buttons_are_grey_behind_the_pause_menu_and_settings_and_lit_as_before_after_them() {
        let scratch = Scratch::new("battle-buttons-held");
        let (mut app, screen) = waiting_battle(&scratch);
        click(&mut app, screen, Triple);

        tap(&mut app, KeyCode::Escape);
        settle(&mut app);
        assert_eq!(grey(&mut app), TimeButton::ALL);
        assert!(lit(&mut app).is_empty());
        tap(&mut app, KeyCode::Escape);
        settle(&mut app);
        assert!(grey(&mut app).is_empty());
        assert_eq!(lit(&mut app), [Triple]);

        app.world_mut().write_message(OpenSettings);
        settle(&mut app);
        assert_eq!(grey(&mut app), TimeButton::ALL);
        tap(&mut app, KeyCode::Escape);
        settle(&mut app);
        assert!(grey(&mut app).is_empty());
        assert_eq!(lit(&mut app), [Triple]);
    }

    #[test]
    fn a_battle_that_has_ended_stands_with_grey_buttons() {
        let scratch = Scratch::new("battle-buttons-ended");
        let (mut app, screen) = waiting_battle(&scratch);
        let mut game = app.world_mut().resource_mut::<Match>();
        game.outbox.push(Action::Surrender);
        app.update();
        let_time_run(&mut app, 5);
        assert!(app.world().resource::<Match>().sim.outcome().is_some());
        assert_eq!(grey(&mut app), TimeButton::ALL);
        assert!(lit(&mut app).is_empty());

        let before = *app.world().resource::<BattlePace>();
        for button in TimeButton::ALL {
            click(&mut app, screen, button);
        }
        for code in [
            KeyCode::Space,
            KeyCode::Digit0,
            KeyCode::Minus,
            KeyCode::Equal,
        ] {
            tap(&mut app, code);
        }
        assert_eq!(*app.world().resource::<BattlePace>(), before);
    }

    const BELLWETHER: IslandId = IslandId(1);
    const VIGIL: IslandId = IslandId(2);
    const ON_BELLWETHER: SquadId = SquadId(1);
    const ON_VIGIL: SquadId = SquadId(2);

    /// A squad of the player on each of two decks, and an enemy on Bellwether.
    fn two_decks(scratch: &Scratch) -> std::path::PathBuf {
        let path = scratch.0.join("two-decks.ron");
        std::fs::write(
            &path,
            r#"(
                squads: [
                    (seat: West, unit: "Bulwark Squad", at: (island: 1, layer: Deck, cell: (col: 30, row: 37))),
                    (seat: West, unit: "Bulwark Squad", at: (island: 2, layer: Deck, cell: (col: 14, row: 17))),
                    (seat: East, unit: "Tideline Skirmishers", at: (island: 1, layer: Deck, cell: (col: 70, row: 37))),
                ],
            )"#,
        )
        .expect("a scenario file");
        path
    }

    fn two_deck_battle(scratch: &Scratch, flags: &[&str]) -> (App, Entity) {
        let scenario = two_decks(scratch);
        laid_out_scenario(scratch, scenario.to_str().unwrap(), flags, |_| {})
    }

    fn select(app: &mut App, squads: &[SquadId]) {
        app.world_mut().resource_mut::<Selection>().0 = squads.to_vec();
    }

    /// Turns the camera to `island` and returns the pixel of its `cell`.
    fn pixel_of(app: &mut App, island: IslandId, cell: Cell) -> Vec2 {
        let game = app.world().resource::<Match>();
        let deck = &game.sim.islands()[usize::from(island.0)];
        let at = game.sim.grid(island, Layer::Deck).centre(cell);
        let centre = Vec2::new(metres(deck.centre.x), metres(deck.centre.y));
        let point = Vec3::new(
            metres(deck.centre.x + at.x),
            metres(deck.deck_alt),
            metres(deck.centre.y + at.y),
        );
        app.world_mut().write_message(LookAt {
            x_m: centre.x,
            y_m: centre.y,
            distance_m: 400.0,
        });
        settle(app);
        let world = app.world_mut();
        let (camera, eye) = world
            .query_filtered::<(&Camera, &GlobalTransform), With<Camera3d>>()
            .single(world)
            .unwrap();
        camera.world_to_viewport(eye, point).expect("on screen")
    }

    /// A real right click on the deck of `island`.
    fn right_click(app: &mut App, screen: Entity, island: IslandId, cell: Cell) {
        let at = pixel_of(app, island, cell);
        // The order's aim reads the window, which no plugin moves in a test.
        app.world_mut()
            .get_mut::<Window>(screen)
            .expect("the window")
            .set_cursor_position(Some(at));
        point_at(app, screen, at);
        for state in [ButtonState::Pressed, ButtonState::Released] {
            mouse(app, MouseButton::Right, state);
            app.update();
        }
    }

    fn click_the_next_island(app: &mut App, screen: Entity) {
        right_click(app, screen, VIGIL, Cell { col: 18, row: 17 });
    }

    fn click_its_own_island(app: &mut App, screen: Entity) {
        right_click(app, screen, BELLWETHER, Cell { col: 40, row: 37 });
    }

    /// The line that says that an order had no way, while it is shown.
    fn no_way_line(app: &mut App) -> Option<String> {
        let world = app.world_mut();
        let visibility = world
            .query_filtered::<&Visibility, With<UnreachableLine>>()
            .single(world)
            .unwrap();
        if *visibility == Visibility::Hidden {
            return None;
        }
        text_of::<UnreachableLineText>(app).pop()
    }

    const NO_WAY: &str = "They can't get there.";

    fn orders(app: &App) -> &[Action] {
        &app.world().resource::<Match>().outbox
    }

    #[test]
    fn a_click_on_the_next_island_says_at_once_that_they_cannot_get_there() {
        let scratch = Scratch::new("no-way-running");
        let (mut app, screen) = two_deck_battle(&scratch, &[]);
        select(&mut app, &[ON_BELLWETHER]);
        assert_eq!(no_way_line(&mut app), None);

        click_the_next_island(&mut app, screen);

        assert_eq!(no_way_line(&mut app).as_deref(), Some(NO_WAY));
        assert!(
            matches!(orders(&app), [Action::Move { to, .. }] if to.island == VIGIL),
            "the refused order stays for the log: {:?}",
            orders(&app)
        );
    }

    #[test]
    fn the_line_shows_in_a_pause_and_goes_there_after_three_seconds() {
        let scratch = Scratch::new("no-way-paused");
        let (mut app, screen) = two_deck_battle(&scratch, &[]);
        select(&mut app, &[ON_BELLWETHER]);
        app.world_mut().resource_mut::<BattlePace>().toggle_pause();

        click_the_next_island(&mut app, screen);
        assert_eq!(no_way_line(&mut app).as_deref(), Some(NO_WAY));

        // 2.5 s of the 3 s.
        let_time_run(&mut app, 50);
        assert!(no_way_line(&mut app).is_some());
        let_time_run(&mut app, 12);
        assert_eq!(no_way_line(&mut app), None);
    }

    #[test]
    fn a_further_refused_click_starts_the_lines_time_again() {
        let scratch = Scratch::new("no-way-again");
        let (mut app, screen) = two_deck_battle(&scratch, &[]);
        select(&mut app, &[ON_BELLWETHER]);
        click_the_next_island(&mut app, screen);
        let_time_run(&mut app, 50);

        click_the_next_island(&mut app, screen);
        let_time_run(&mut app, 50);

        assert!(no_way_line(&mut app).is_some());
    }

    #[test]
    fn the_lines_time_is_the_players_at_double_speed_too() {
        let scratch = Scratch::new("no-way-double");
        let (mut app, screen) = two_deck_battle(&scratch, &[]);
        select(&mut app, &[ON_BELLWETHER]);
        app.world_mut()
            .resource_mut::<Time<Virtual>>()
            .set_relative_speed(2.0);

        click_the_next_island(&mut app, screen);
        let_time_run(&mut app, 50);

        assert!(no_way_line(&mut app).is_some());
    }

    #[test]
    fn the_line_goes_with_the_battles_end() {
        let scratch = Scratch::new("no-way-surrender");
        let (mut app, screen) = two_deck_battle(&scratch, &[]);
        select(&mut app, &[ON_BELLWETHER]);
        click_the_next_island(&mut app, screen);
        assert!(no_way_line(&mut app).is_some());

        let mut game = app.world_mut().resource_mut::<Match>();
        game.outbox.push(Action::Surrender);
        let_time_run(&mut app, 5);

        assert_eq!(no_way_line(&mut app), None);
    }

    #[test]
    fn the_line_does_not_wait_for_the_next_battle() {
        let scratch = Scratch::new("no-way-left");
        let (mut app, screen) = two_deck_battle(&scratch, &[]);
        select(&mut app, &[ON_BELLWETHER]);
        click_the_next_island(&mut app, screen);
        assert!(app.world().resource::<UnreachableNotice>().is_shown());

        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::Home);
        app.update();

        assert!(!app.world().resource::<UnreachableNotice>().is_shown());
    }

    #[test]
    fn an_order_that_is_taken_removes_the_line_at_once() {
        let scratch = Scratch::new("no-way-taken");
        let (mut app, screen) = two_deck_battle(&scratch, &[]);
        select(&mut app, &[ON_BELLWETHER]);

        click_the_next_island(&mut app, screen);
        click_its_own_island(&mut app, screen);
        assert_eq!(no_way_line(&mut app), None);

        click_the_next_island(&mut app, screen);
        tap(&mut app, KeyCode::KeyH);
        assert_eq!(no_way_line(&mut app), None, "Hold is an order too");
    }

    #[test]
    fn the_line_takes_no_pointer_and_lies_clear_of_the_other_lines() {
        let scratch = Scratch::new("no-way-room");
        let (mut app, screen) = two_deck_battle(&scratch, &["--paused-start"]);
        for size in [SCREEN, UVec2::new(720, 400), UVec2::new(300, 400)] {
            resize_view(&mut app, screen, size, 1.0);
            settle(&mut app);
            let line = rects::<With<UnreachableLineText>>(&mut app)[0];
            let mut others = rects::<With<PausedStartText>>(&mut app);
            others.extend(attack_move_hint(&mut app));
            for other in others {
                assert!(
                    line.intersect(other).is_empty() && line.max.y <= other.min.y,
                    "{line:?} against {other:?} in {size:?}"
                );
            }
        }
        assert_ignores_pointer::<UnreachableLine>(&mut app);
    }

    #[test]
    fn an_island_name_does_not_move_for_the_line() {
        let scratch = Scratch::new("no-way-names");
        let (mut app, screen) = two_deck_battle(&scratch, &[]);
        select(&mut app, &[ON_BELLWETHER]);
        click_the_next_island(&mut app, screen);
        let line = rects::<With<UnreachableLineText>>(&mut app)[0];
        let_time_run(&mut app, 70);
        assert_eq!(no_way_line(&mut app), None);
        // Puts Vigil's name where the line comes.
        let world = app.world_mut();
        let (camera, eye) = world
            .query_filtered::<(&Camera, &GlobalTransform), With<Camera3d>>()
            .single(world)
            .unwrap();
        let ray = camera.viewport_to_world(eye, line.center()).unwrap();
        let mut names = world.query::<(Entity, &IslandLabel, &mut WorldText)>();
        let (name, _, mut anchor) = names
            .iter_mut(world)
            .find(|(_, label, _)| label.0 == VIGIL)
            .unwrap();
        anchor.point = ray.get_point(200.0);
        anchor.offset_y = 0.0;
        let_time_run(&mut app, 20);
        let before = rect_on_screen(&app, name);
        assert!(!before.intersect(line).is_empty(), "{before:?} {line:?}");

        app.world_mut().resource_mut::<UnreachableNotice>().show();
        let_time_run(&mut app, 20);

        assert!(no_way_line(&mut app).is_some());
        assert_eq!(rect_on_screen(&app, name), before);
    }

    #[test]
    fn a_click_that_is_refused_for_another_reason_says_nothing() {
        let scratch = Scratch::new("no-way-other");
        let (mut app, screen) = two_deck_battle(&scratch, &[]);
        select(&mut app, &[ON_BELLWETHER]);
        let mut game = app.world_mut().resource_mut::<Match>();
        let surrender = Command {
            tick: game.sim.tick(),
            seat: game.human,
            action: Action::Surrender,
        };
        game.sim.step(&[surrender]);

        click_the_next_island(&mut app, screen);

        let game = app.world().resource::<Match>();
        assert_eq!(
            game.sim.check(game.human, &game.outbox[0]),
            Err(Refusal::MatchOver)
        );
        assert_eq!(no_way_line(&mut app), None);
    }

    #[test]
    fn a_refused_first_order_leaves_the_battle_waiting_and_a_taken_one_begins_it() {
        let scratch = Scratch::new("no-way-first");
        let (mut app, screen) = two_deck_battle(&scratch, &["--paused-start"]);
        select(&mut app, &[ON_BELLWETHER]);

        click_the_next_island(&mut app, screen);
        let_time_run(&mut app, 5);
        assert_eq!(speed(&app), HomeSpeed::Paused);
        assert_eq!(app.world().resource::<Match>().sim.tick(), 0);
        assert!(no_way_line(&mut app).is_some());
        assert!(paused_line(&mut app).is_some());

        click_its_own_island(&mut app, screen);
        assert_eq!(speed(&app), HomeSpeed::One);
        assert_eq!(no_way_line(&mut app), None);
    }

    #[test]
    fn squads_on_two_decks_get_the_line_for_either_deck_as_none_of_them_goes() {
        for click_a_deck in [click_the_next_island, click_its_own_island] {
            let scratch = Scratch::new("no-way-some");
            let (mut app, screen) = two_deck_battle(&scratch, &[]);
            select(&mut app, &[ON_BELLWETHER, ON_VIGIL]);

            click_a_deck(&mut app, screen);
            assert!(no_way_line(&mut app).is_some());

            let_time_run(&mut app, 5);
            let game = app.world().resource::<Match>();
            for id in [ON_BELLWETHER, ON_VIGIL] {
                assert_eq!(game.sim.squad(id).unwrap().order, Order::Idle);
            }
        }
    }

    #[test]
    fn an_order_the_opponent_is_refused_shows_no_line() {
        let scratch = Scratch::new("no-way-opponent");
        let (mut app, _) = two_deck_battle(&scratch, &[]);
        let tick = app.world().resource::<Match>().sim.tick();
        let order = Action::Move {
            squads: vec![SquadId(3)],
            to: Dest {
                island: VIGIL,
                layer: Layer::Deck,
                cell: Cell { col: 18, row: 17 },
            },
            attack: false,
        };
        let sim = &app.world().resource::<Match>().sim;
        assert_eq!(sim.check(Seat::East, &order), Err(Refusal::Unreachable));
        app.world_mut()
            .resource_mut::<Driver>()
            .script
            .push_back(ScriptEvent {
                tick,
                act: ScriptAct::Cmd {
                    seat: Seat::East,
                    action: order,
                },
            });

        let_time_run(&mut app, 3);

        assert!(app.world().resource::<Driver>().script.is_empty());
        assert_eq!(app.world().resource::<Match>().log.commands.len(), 1);
        assert_eq!(no_way_line(&mut app), None);
    }
}
