//! Shared battle and home HUD primitives.

use std::time::Duration;

use af_sim::PerMille;
use bevy::{
    camera::{CameraUpdateSystems, visibility::VisibilitySystems},
    input_focus::{InputFocus, InputFocusVisible},
    picking::hover::Hovered,
    prelude::*,
    transform::TransformSystems,
    ui::{InteractionDisabled, Pressed, UiScale, UiSystems},
    ui_widgets::Button,
};

use crate::{
    ui_feedback::{Interactive, Lift, LiftVisual, ReduceMotion, Skin, Tween, UiFeedbackSystems},
    ui_theme::{
        ACTION_HEIGHT_PX, ACTION_TEXT_PX, ButtonLook, ButtonState, CONTROL_LABEL_PADDING,
        Elevation, MOTION_QUICK, PRESS_SINK_PX, UiFont, UiTheme,
    },
};

pub const PANEL_PAD_PX: f32 = 12.0;
pub const PANEL_MARGIN_PX: f32 = 16.0;
pub const TEXT_PX: f32 = UiTheme::HUD_TEXT_PX;
pub const SMALL_TEXT_PX: f32 = UiTheme::HUD_SMALL_PX;
pub(crate) const CHIP_PADDING: UiRect = UiRect::axes(Val::Px(10.0), Val::Px(4.0));

const DOCKET_TOP_PX: f32 = 92.0;
const ALERT_BOTTOM_PX: f32 = 50.0;
const GAP_PX: f32 = 8.0;
const ANCHOR_GAP_PX: f32 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corner {
    TopLeft,
    TopCentre,
    TopRight,
    Left,
    BottomRight,
    AboveStrip,
}

pub fn panel(corner: Corner) -> impl Bundle {
    let margin = Val::Px(PANEL_MARGIN_PX);
    let mut node = Node {
        position_type: PositionType::Absolute,
        flex_direction: FlexDirection::Column,
        padding: UiRect::all(Val::Px(PANEL_PAD_PX)),
        ..default()
    };
    let mut transform = UiTransform::IDENTITY;
    match corner {
        Corner::TopLeft => {
            node.left = margin;
            node.top = margin;
            node.padding = UiRect::axes(margin, Val::Px(10.0));
        }
        Corner::TopRight => (node.right, node.top) = (margin, margin),
        Corner::BottomRight => (node.right, node.bottom) = (margin, margin),
        Corner::Left => (node.left, node.top) = (margin, Val::Px(DOCKET_TOP_PX)),
        Corner::TopCentre | Corner::AboveStrip => {
            node.left = Val::Percent(50.0);
            node.flex_direction = FlexDirection::Row;
            node.column_gap = Val::Px(GAP_PX);
            node.align_items = AlignItems::Center;
            node.padding = UiRect::axes(Val::Px(10.0), Val::Px(8.0));
            transform = UiTransform::from_translation(Val2::percent(-50.0, 0.0));
            if corner == Corner::TopCentre {
                node.top = margin;
            } else {
                node.bottom = Val::Px(ALERT_BOTTOM_PX);
            }
        }
    }
    (panel_at(node), transform)
}

pub fn panel_at(node: Node) -> impl Bundle {
    raised_surface(node, Elevation::Panel, Pickable::IGNORE)
}

/// A raised dialog owns the entire face, including gaps between its controls.
pub(crate) fn dialog_at(node: Node) -> impl Bundle {
    raised_surface(node, Elevation::Dialog, Pickable::default())
}

fn raised_surface(mut node: Node, elevation: Elevation, picking: Pickable) -> impl Bundle {
    let surface = elevation.components(&mut node);
    (
        node,
        surface,
        BackgroundColor(UiTheme::PANEL_BG),
        BorderColor::all(UiTheme::PANEL_BORDER),
        picking,
    )
}

/// A padded, click-through HUD surface at chip elevation.
pub(crate) fn chip_at(mut node: Node, contents: impl Bundle) -> impl Bundle {
    node.padding = CHIP_PADDING;
    let surface = Elevation::Chip.components(&mut node);
    (node, surface, Pickable::IGNORE, children![contents])
}

pub fn label(
    theme: &UiTheme,
    text: impl Into<String>,
    px: f32,
    role: UiFont,
    colour: Color,
) -> impl Bundle {
    (
        Text::new(text),
        theme.font(role, px),
        TextColor(colour),
        TextLayout::no_wrap(),
        Pickable::IGNORE,
    )
}

pub fn bar(fraction_pm: PerMille, width_px: f32, colour: Color) -> impl Bundle {
    let filled = bar_width(fraction_pm, width_px);
    let segment = |width, colour| {
        (
            Node {
                width: Val::Px(width),
                height: Val::Px(8.0),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(colour),
            Pickable::IGNORE,
        )
    };
    (
        segment(width_px, UiTheme::PANEL_BORDER),
        children![segment(filled, colour)],
    )
}

/// A bar's filled width at `fraction_pm`, clamped between empty and full.
pub fn bar_width(fraction_pm: PerMille, width_px: f32) -> f32 {
    width_px * fraction_pm.clamp(0, 1000) as f32 / 1000.0
}

#[derive(Component, Default)]
struct ButtonMotion {
    target: f32,
    tween: Tween,
}

/// Attach the Activate observer to the stationary hit target.
pub fn button<M: Component>(theme: &UiTheme, text: impl Into<String>, marker: M) -> impl Bundle {
    button_with_look(theme, text, marker, ButtonLook::Brass)
}

pub(crate) fn secondary_button<M: Component>(
    theme: &UiTheme,
    text: impl Into<String>,
    marker: M,
) -> impl Bundle {
    button_with_look(theme, text, marker, ButtonLook::Slate)
}

fn button_with_look<M: Component>(
    theme: &UiTheme,
    text: impl Into<String>,
    marker: M,
    look: ButtonLook,
) -> impl Bundle {
    let (fill, ink) = match look {
        ButtonLook::Brass => (UiTheme::ACCENT, UiTheme::ON_ACCENT),
        ButtonLook::Slate => (UiTheme::PANEL_BG, UiTheme::PRIMARY_TEXT),
    };
    let mut face = Node {
        min_width: px(ACTION_HEIGHT_PX),
        min_height: px(ACTION_HEIGHT_PX),
        padding: CONTROL_LABEL_PADDING,
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        flex_grow: 1.0,
        ..default()
    };
    let surface = look.components(ButtonState::Rest, &mut face);
    (
        Button,
        marker,
        Interactive,
        Lift::default(),
        Skin::Button(look),
        Node {
            min_width: face.min_width,
            min_height: face.min_height,
            border_radius: face.border_radius,
            flex_shrink: 0.0,
            ..default()
        },
        children![(
            LiftVisual,
            ButtonMotion::default(),
            face,
            surface,
            BackgroundColor(fill),
            children![label(theme, text, ACTION_TEXT_PX, UiFont::BodyMedium, ink)],
        )],
    )
}

pub fn row() -> impl Bundle {
    (
        Node {
            align_items: AlignItems::Center,
            column_gap: Val::Px(GAP_PX),
            ..default()
        },
        Pickable::IGNORE,
    )
}

pub fn column() -> impl Bundle {
    (
        Node {
            flex_direction: FlexDirection::Column,
            ..default()
        },
        Pickable::IGNORE,
    )
}

/// A point in world space. Use a UI translation to align the node to the point.
#[derive(Component)]
#[require(
    Node = Node { position_type: PositionType::Absolute, ..default() },
    UiTransform = UiTransform::from_translation(Val2::percent(-50.0, 0.0)),
    Visibility = Visibility::Hidden
)]
pub struct WorldAnchor(pub Vec3);

/// Fixed UI that takes precedence over world labels.
#[derive(Component)]
pub(crate) struct WorldAnchorExclusion;

type WorldAnchorQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static WorldAnchor,
        &'static ComputedNode,
        &'static UiTransform,
        &'static mut Node,
        &'static mut Visibility,
    ),
>;

pub fn add_widgets(app: &mut App) {
    app.add_systems(Update, animate_button.after(UiFeedbackSystems::Animate))
        .add_systems(
            PostUpdate,
            project_anchors
                .after(CameraUpdateSystems)
                .after(TransformSystems::Propagate)
                .before(VisibilitySystems::VisibilityPropagate)
                .before(UiSystems::Layout),
        );
}

fn animate_button(
    focus: Option<Res<InputFocus>>,
    visible: Option<Res<InputFocusVisible>>,
    time: Option<Res<Time<Real>>>,
    reduced: Option<Res<ReduceMotion>>,
    hits: Query<(&Lift, Has<InteractionDisabled>, Has<Pressed>, &Hovered)>,
    mut faces: Query<(&ChildOf, &mut ButtonMotion, &mut UiTransform)>,
) {
    let Some(time) = time else { return };
    let focused = focus
        .and_then(|focus| focus.get())
        .filter(|_| visible.is_some_and(|visible| visible.0));
    let now = time.elapsed_secs_f64();
    for (parent, mut motion, mut transform) in &mut faces {
        let hit = parent.parent();
        let Ok((lift, disabled, pressed, hovered)) = hits.get(hit) else {
            continue;
        };
        let target = if disabled {
            0.0
        } else if pressed {
            PRESS_SINK_PX
        } else if focused == Some(hit) || hovered.get() {
            -lift.rest_px
        } else {
            0.0
        };
        let snap = disabled || reduced.as_ref().is_some_and(|preference| preference.on());
        if motion.target != target || (snap && motion.tween.sample(now) != target) {
            motion.target = target;
            motion.tween.to(
                target,
                now,
                if snap { Duration::ZERO } else { MOTION_QUICK },
            );
        }
        // One tween keeps transitions between focus, hover and press continuous.
        let y = px(motion.tween.sample(now));
        if transform.translation.y != y {
            transform.translation.y = y;
        }
    }
}

fn project_anchors(
    cameras: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    scale: Option<Res<UiScale>>,
    exclusions: Query<(&ComputedNode, &UiGlobalTransform), With<WorldAnchorExclusion>>,
    mut anchors: WorldAnchorQuery,
) {
    let Some((camera, eye, viewport)) = cameras
        .single()
        .ok()
        .and_then(|(camera, eye)| Some((camera, eye, camera.logical_viewport_rect()?)))
    else {
        for (_, _, _, _, _, mut visibility) in &mut anchors {
            visibility.set_if_neq(Visibility::Hidden);
        }
        return;
    };
    let scale = scale.as_deref().map_or(1.0, |scale| scale.0);
    let view_size = viewport.size() / scale;
    let mut occupied: Vec<_> = exclusions
        .iter()
        .filter(|(measured, _)| measured.size().cmpgt(Vec2::ZERO).all())
        .map(|(measured, transform)| {
            let inverse_scale = measured.inverse_scale_factor();
            Rect::from_center_size(
                transform.translation * inverse_scale,
                measured.size() * inverse_scale,
            )
            .inflate(ANCHOR_GAP_PX)
        })
        .collect();
    let mut projected = Vec::new();
    for (entity, anchor, measured, transform, node, mut visibility) in &mut anchors {
        let size = measured.unrounded_size() * measured.inverse_scale_factor();
        let Ok(point) = camera.world_to_viewport(eye, anchor.0) else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        // Wait for the first layout so a new label can't flash over the fixed HUD.
        if !viewport.contains(point) || size.min_element() <= 0.0 || size.cmpgt(view_size).any() {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        }
        let position = (point - viewport.min) / scale;
        let offset = transform.translation.resolve(
            1.0,
            size,
            view_size,
            measured.em_size,
            measured.rem_size,
        );
        projected.push((entity, position, size, offset, node, visibility));
    }

    // Keep the labels lower on screen when the camera brings several anchors together.
    projected.sort_unstable_by(|(a, a_pos, ..), (b, b_pos, ..)| {
        b_pos.y.total_cmp(&a_pos.y).then(a.cmp(b))
    });
    for (_, position, size, offset, mut node, mut visibility) in projected {
        let min = (position + offset).clamp(Vec2::ZERO, view_size - size);
        let bounds = Rect::from_corners(min, min + size);
        if occupied
            .iter()
            .any(|other| !bounds.intersect(*other).is_empty())
        {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        }
        occupied.push(bounds.inflate(ANCHOR_GAP_PX));
        let position = min - offset;
        let left = Val::Px(position.x);
        let top = Val::Px(position.y);
        if node.position_type != PositionType::Absolute || node.left != left || node.top != top {
            node.position_type = PositionType::Absolute;
            node.left = left;
            node.top = top;
        }
        visibility.set_if_neq(Visibility::Inherited);
    }
}

#[cfg(test)]
mod tests {
    use bevy::{
        camera::{CameraProjection, RenderTargetInfo, Viewport},
        input_focus::tab_navigation::TabIndex,
        text::FontSize,
    };

    use super::*;
    use crate::{
        tests::{Scratch, base_app},
        ui_feedback::fixtures::{focus, step, ui_app},
        ui_theme::add_ui_theme,
    };

    fn theme(test: &str) -> UiTheme {
        let scratch = Scratch::new(test);
        let mut app = base_app(&scratch, &[]);
        add_ui_theme(&mut app);
        app.update();
        app.world_mut().remove_resource::<UiTheme>().unwrap()
    }

    #[test]
    fn a_panel_at_each_corner_has_the_battle_look() {
        use Corner::*;
        let mut world = World::new();
        let margin = Val::Px(16.0);
        for corner in [TopLeft, TopCentre, TopRight, Left, BottomRight, AboveStrip] {
            let panel = world.spawn(panel(corner));
            let node = panel.get::<Node>().unwrap();
            assert_eq!(node.position_type, PositionType::Absolute);
            assert_eq!(panel.get::<BackgroundColor>().unwrap().0, UiTheme::PANEL_BG);
            assert_eq!(
                *panel.get::<BorderColor>().unwrap(),
                BorderColor::all(UiTheme::PANEL_BORDER)
            );
            assert!(panel.contains::<BoxShadow>());
            match corner {
                TopLeft => assert_eq!((node.left, node.top), (margin, margin)),
                TopRight => assert_eq!((node.right, node.top), (margin, margin)),
                BottomRight => assert_eq!((node.right, node.bottom), (margin, margin)),
                Left => assert_eq!((node.left, node.top), (margin, Val::Px(92.0))),
                TopCentre | AboveStrip => {
                    assert_eq!(node.left, Val::Percent(50.0));
                    assert_eq!(
                        panel.get::<UiTransform>().unwrap().translation.x,
                        Val::Percent(-50.0)
                    );
                    if matches!(corner, TopCentre) {
                        assert_eq!(node.top, margin);
                    } else {
                        assert_eq!(node.bottom, Val::Px(50.0));
                    }
                }
            }
        }
    }

    #[test]
    fn panel_at_preserves_the_callers_layout() {
        let mut world = World::new();
        let panel = world.spawn(panel_at(Node {
            left: Val::Px(16.0),
            bottom: Val::Px(16.0),
            width: Val::Px(320.0),
            ..default()
        }));
        let node = panel.get::<Node>().unwrap();
        assert_eq!(
            (node.left, node.bottom, node.width),
            (Val::Px(16.0), Val::Px(16.0), Val::Px(320.0))
        );
    }

    #[test]
    fn a_chip_places_its_text_inside_one_padded_slate_surface() {
        let mut world = World::new();
        let theme = theme("widget-chip");
        let node = Node {
            right: Val::Px(16.0),
            position_type: PositionType::Absolute,
            ..default()
        };
        let chip = world.spawn(chip_at(
            node,
            label(
                &theme,
                "F9 for Rock City",
                TEXT_PX,
                UiFont::BodyMedium,
                UiTheme::PRIMARY_TEXT,
            ),
        ));
        let spec = Elevation::Chip.components(&mut Node::default());
        let node = chip.get::<Node>().unwrap();
        assert_eq!(node.position_type, PositionType::Absolute);
        assert_eq!(node.right, Val::Px(16.0));
        assert_eq!(node.padding, UiRect::axes(Val::Px(10.0), Val::Px(4.0)));
        assert_eq!(chip.get::<BoxShadow>(), Some(&spec.shadow));
        assert_eq!(chip.get::<BackgroundGradient>(), Some(&spec.fill));
        assert_eq!(chip.get::<BorderGradient>(), Some(&spec.border));
        assert_eq!(chip.get::<Pickable>(), Some(&Pickable::IGNORE));
        let child = chip.get::<Children>().unwrap()[0];
        assert_eq!(world.get::<Text>(child).unwrap().0, "F9 for Rock City");
        assert_eq!(world.get::<Pickable>(child), Some(&Pickable::IGNORE));
        assert!(world.get::<BoxShadow>(child).is_none());
    }

    #[test]
    fn labels_preserve_primary_secondary_and_warning_roles() {
        let mut world = World::new();
        let theme = theme("widget-labels");
        for (role, colour) in [
            (UiFont::Heading, UiTheme::PRIMARY_TEXT),
            (UiFont::Body, UiTheme::SECONDARY_TEXT),
            (UiFont::Mono, UiTheme::WARNING),
        ] {
            let text = world.spawn(label(&theme, "fixture", TEXT_PX, role, colour));
            assert_eq!(text.get::<TextColor>().unwrap().0, colour);
            let font = text.get::<TextFont>().unwrap();
            assert_eq!(font.font, theme.font(role, TEXT_PX).font);
            assert_eq!(font.font_size, FontSize::Px(TEXT_PX));
            assert_eq!(text.get::<Pickable>(), Some(&Pickable::IGNORE));
        }
    }

    #[test]
    fn layout_nodes_never_take_the_pointer() {
        let mut world = World::new();
        for (id, direction) in [
            (world.spawn(row()).id(), FlexDirection::Row),
            (world.spawn(column()).id(), FlexDirection::Column),
        ] {
            assert_eq!(world.get::<Node>(id).unwrap().flex_direction, direction);
            assert_eq!(world.get::<Pickable>(id), Some(&Pickable::IGNORE));
        }
    }

    #[test]
    fn a_bar_is_filled_by_per_mille() {
        let mut world = World::new();
        for (pm, width) in [
            (-1, 0.0),
            (0, 0.0),
            (250, 30.0),
            (1000, 120.0),
            (1200, 120.0),
        ] {
            let track = world.spawn(bar(pm, 120.0, UiTheme::SUCCESS));
            assert_eq!(track.get::<Node>().unwrap().width, Val::Px(120.0));
            let fill = track.get::<Children>().unwrap()[0];
            assert_eq!(world.get::<Node>(fill).unwrap().width, Val::Px(width));
            assert_eq!(
                world.get::<BackgroundColor>(fill).unwrap().0,
                UiTheme::SUCCESS
            );
            assert_eq!(world.get::<Pickable>(fill), Some(&Pickable::IGNORE));
        }
    }

    #[test]
    fn brass_button_keeps_world_keys_and_lifts_only_its_visual() {
        #[derive(Component)]
        struct Fly;
        let mut world = World::new();
        let theme = theme("widget-button");
        let target = world.spawn(button(&theme, "Fly to hall", Fly));
        assert!(target.contains::<Fly>() && target.contains::<Button>());
        assert!(target.contains::<Interactive>() && target.contains::<Lift>());
        assert!(!target.contains::<TabIndex>());
        let hit_node = target.get::<Node>().unwrap();
        assert_eq!(hit_node.min_width, Val::Px(44.0));
        assert_eq!(hit_node.min_height, Val::Px(44.0));
        let face = target.get::<Children>().unwrap()[0];
        assert!(world.get::<LiftVisual>(face).is_some());
        assert_eq!(
            world.get::<Node>(face).unwrap().padding,
            UiRect::horizontal(Val::Px(20.0))
        );
        assert_eq!(
            world.get::<BackgroundColor>(face).unwrap().0,
            UiTheme::ACCENT
        );
        let text = world.get::<Children>(face).unwrap()[0];
        assert_eq!(world.get::<Text>(text).unwrap().0, "Fly to hall");
        assert_eq!(world.get::<TextColor>(text).unwrap().0, UiTheme::ON_ACCENT);
        let font = world.get::<TextFont>(text).unwrap();
        assert_eq!(font.font, theme.font(UiFont::BodyMedium, 15.0).font);
        assert_eq!(font.font_size, FontSize::Px(15.0));
    }

    #[test]
    fn slate_action_keeps_the_same_hit_target_and_uses_light_ink() {
        #[derive(Component)]
        struct Close;
        let mut world = World::new();
        let theme = theme("widget-secondary");
        let target = world.spawn(secondary_button(&theme, "Close", Close));
        assert!(matches!(
            target.get::<Skin>(),
            Some(Skin::Button(ButtonLook::Slate))
        ));
        assert_eq!(
            target.get::<Node>().unwrap().min_height,
            px(ACTION_HEIGHT_PX)
        );
        let face = target.get::<Children>().unwrap()[0];
        assert!(world.get::<LiftVisual>(face).is_some());
        let label = world.get::<Children>(face).unwrap()[0];
        assert_eq!(
            world.get::<TextColor>(label).unwrap().0,
            UiTheme::PRIMARY_TEXT
        );
    }

    #[test]
    fn focused_brass_button_lifts_its_face_and_disabled_restores_it() {
        #[derive(Component)]
        struct Action;
        let scratch = Scratch::new("widget-focus");
        let mut app = ui_app(&scratch, &[], false);
        let hit = app
            .world_mut()
            .resource_scope(|world, theme: Mut<UiTheme>| {
                world.spawn(button(&theme, "Continue", Action)).id()
            });
        let face = app.world().get::<Children>(hit).unwrap()[0];
        focus(&mut app, hit, true);
        step(&mut app, 121);
        let offset = |app: &App, entity| {
            app.world()
                .get::<UiTransform>(entity)
                .unwrap()
                .translation
                .y
        };
        assert_eq!(offset(&app, face), px(-2));
        assert_eq!(offset(&app, hit), Val::ZERO);
        assert!(app.world().get::<Outline>(hit).is_some());

        app.world_mut().entity_mut(hit).insert(InteractionDisabled);
        step(&mut app, 0);
        assert_eq!(offset(&app, face), Val::ZERO);
        assert!(app.world().get::<Outline>(hit).is_none());
    }

    #[test]
    fn a_world_anchored_node_is_hidden_without_a_viewport() {
        let mut app = App::new();
        add_widgets(&mut app);
        app.world_mut().spawn(Camera3d::default());
        let id = app.world_mut().spawn(WorldAnchor(Vec3::NEG_Z)).id();
        assert_eq!(app.world().get::<Visibility>(id), Some(&Visibility::Hidden));
        assert_eq!(
            app.world().get::<Node>(id).unwrap().position_type,
            PositionType::Absolute
        );
        app.world_mut().entity_mut(id).insert(Visibility::Inherited);
        app.update();
        assert_eq!(app.world().get::<Visibility>(id), Some(&Visibility::Hidden));
    }

    fn projecting_app() -> App {
        let mut app = App::new();
        add_widgets(&mut app);
        app.insert_resource(UiScale(2.0));
        let mut camera = Camera {
            viewport: Some(Viewport {
                physical_position: UVec2::new(40, 20),
                physical_size: UVec2::new(1280, 720),
                ..default()
            }),
            ..default()
        };
        camera.computed.target_info = Some(RenderTargetInfo {
            physical_size: UVec2::new(1600, 900),
            scale_factor: 1.0,
        });
        camera.computed.clip_from_view = PerspectiveProjection::default().get_clip_from_view();
        app.world_mut().spawn((Camera3d::default(), camera));
        app
    }

    #[test]
    fn offscreen_anchors_reappear_at_scaled_viewport_coordinates() {
        let mut app = projecting_app();
        let id = app.world_mut().spawn(WorldAnchor(Vec3::NEG_Z)).id();
        app.update();
        assert_eq!(app.world().get::<Visibility>(id), Some(&Visibility::Hidden));
        app.world_mut().entity_mut(id).insert(ComputedNode {
            unrounded_size: Vec2::new(160.0, 48.0),
            inverse_scale_factor: 0.5,
            ..default()
        });
        for position in [
            Vec3::NEG_Z,
            Vec3::Z,
            Vec3::new(10.0, 0.0, -1.0),
            Vec3::NEG_Z,
        ] {
            app.world_mut().entity_mut(id).insert(WorldAnchor(position));
            app.update();
            let visibility = app.world().get::<Visibility>(id).unwrap();
            if position == Vec3::NEG_Z {
                assert_eq!(*visibility, Visibility::Inherited);
                let node = app.world().get::<Node>(id).unwrap();
                assert_eq!(node.position_type, PositionType::Absolute);
                assert_eq!((node.left, node.top), (Val::Px(320.0), Val::Px(180.0)));
                assert_eq!(
                    app.world().get::<UiTransform>(id).unwrap().translation.x,
                    Val::Percent(-50.0)
                );
            } else {
                assert_eq!(*visibility, Visibility::Hidden);
            }
        }
    }

    #[test]
    fn projected_labels_clear_fixed_ui_each_other_and_the_viewport_edge() {
        let mut app = projecting_app();
        let world = app.world_mut();
        let measured = ComputedNode {
            size: Vec2::new(160.0, 48.0),
            unrounded_size: Vec2::new(160.0, 48.0),
            inverse_scale_factor: 0.5,
            ..default()
        };
        let alignment = UiTransform::from_translation(Val2::percent(-50.0, -100.0));
        let foreground = world
            .spawn((WorldAnchor(Vec3::NEG_Z), measured, alignment))
            .id();
        let background = world
            .spawn((WorldAnchor(Vec3::new(0.0, 0.02, -1.0)), measured, alignment))
            .id();
        let hint = world
            .spawn((
                WorldAnchorExclusion,
                measured,
                UiGlobalTransform::from_xy(640.0, 330.0),
            ))
            .id();

        app.update();
        for id in [foreground, background] {
            assert_eq!(app.world().get::<Visibility>(id), Some(&Visibility::Hidden));
        }

        app.world_mut().despawn(hint);
        app.update();
        assert_eq!(
            app.world().get::<Visibility>(foreground),
            Some(&Visibility::Inherited)
        );
        assert_eq!(
            app.world().get::<Visibility>(background),
            Some(&Visibility::Hidden)
        );

        app.world_mut()
            .entity_mut(background)
            .insert(WorldAnchor(Vec3::new(-0.4, 0.02, -1.0)));
        app.update();
        assert_eq!(
            app.world().get::<Visibility>(background),
            Some(&Visibility::Inherited)
        );
        // The 80 px chip is centred on its node position, so x=40 keeps the left edge visible.
        assert_eq!(
            app.world().get::<Node>(background).unwrap().left,
            Val::Px(40.0)
        );
    }
}
