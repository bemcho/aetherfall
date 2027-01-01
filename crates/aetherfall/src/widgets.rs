//! Shared battle and home HUD primitives.

use std::{collections::BTreeMap, iter, time::Duration};

use af_sim::PerMille;
use bevy::{
    camera::{CameraUpdateSystems, visibility::VisibilitySystems},
    ecs::{
        lifecycle::HookContext, message::MessageCursor, system::RunSystemOnce, world::DeferredWorld,
    },
    input_focus::{InputFocus, InputFocusVisible},
    math::FloatOrd,
    picking::{
        PickingSystems,
        backend::PointerHits,
        hover::Hovered,
        pointer::{
            Location, PointerAction, PointerButton, PointerId, PointerInput, PointerLocation,
            PointerMap,
        },
    },
    prelude::*,
    text::{ComputedTextBlock, Justify, LetterSpacing, LineBreak, LineHeight, TextLayout},
    transform::TransformSystems,
    ui::{
        ComputedUiRenderTargetInfo, InteractionDisabled, Pressed, UiScale, UiSystems,
        picking_backend::ui_picking,
    },
    ui_widgets::Button,
};

use crate::{
    AppState,
    label_fan::{self, FanArea, FanLabel, Placed},
    ui_feedback::{Interactive, Lift, LiftVisual, ReduceMotion, Skin, Tween, UiFeedbackSystems},
    ui_theme::{
        ACTION_GAP_PX, ACTION_HEIGHT_PX, ACTION_TEXT_PX, BADGE_SHADE_MIX, BADGE_TEXT_PX,
        ButtonLook, ButtonState, CAPTION_LINE_PX, CAPTION_PX, CARD_BODY_LINE_PX, CARD_BODY_PX,
        CARD_INSET_PX, CARD_TITLE_PX, CONTROL_LABEL_PADDING, DIALOG_TITLE_LINE_PX, DIALOG_TITLE_PX,
        Elevation, MOTION_QUICK, PRESS_SINK_PX, RADIUS_BUTTON_PX, SECTION_SPACING_PX,
        SECTION_TEXT_PX, SURFACE_BORDER_PX, UiFont, UiTheme,
    },
};

pub const PANEL_PAD_PX: f32 = 12.0;
pub const PANEL_MARGIN_PX: f32 = 16.0;
pub const TEXT_PX: f32 = UiTheme::HUD_TEXT_PX;
pub const SMALL_TEXT_PX: f32 = UiTheme::HUD_SMALL_PX;
pub(crate) const CHIP_PADDING: UiRect = UiRect::axes(Val::Px(10.0), Val::Px(4.0));

/// The `GlobalZIndex` of a Home modal: above every draggable window, so none can cover it.
pub(crate) const MODAL_LAYER: i32 = 12;
/// The cards and the windows that were brought to the front share this layer, the newest before the
/// others: over the HUD's panels and the key hint, under the tray and the modals.
pub(crate) const FRONT_LAYER: i32 = MODAL_LAYER - 2;

pub(crate) const DOCKET_TOP_PX: f32 = 92.0;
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
        Corner::TopRight => {
            (node.right, node.top) = (margin, Val::Px(crate::frame_rate::BELOW_READOUT_PX))
        }
        Corner::BottomRight => (node.right, node.bottom) = (margin, margin),
        Corner::Left => (node.left, node.top) = (margin, Val::Px(DOCKET_TOP_PX)),
        Corner::TopCentre | Corner::AboveStrip => {
            node.left = Val::Percent(50.0);
            node.flex_direction = FlexDirection::Row;
            node.column_gap = Val::Px(GAP_PX);
            node.align_items = AlignItems::Center;
            node.padding = CLOCK_PADDING;
            transform = UiTransform::from_translation(Val2::percent(-50.0, 0.0));
            if corner == Corner::TopCentre {
                node.top = margin;
            } else {
                node.bottom = margin;
                node.column_gap = px(ACTION_GAP_PX);
                node.row_gap = px(ACTION_GAP_PX);
                node.padding = UiRect::all(px(ACTION_GAP_PX));
            }
        }
    }
    (panel_at(node), transform)
}

pub fn panel_at(node: Node) -> impl Bundle {
    raised_surface(node, Elevation::Panel, Pickable::IGNORE)
}

pub(crate) fn card_at(mut node: Node) -> impl Bundle {
    node.padding = UiRect::all(px(CARD_INSET_PX));
    let paint = Elevation::Card.components(&mut node);
    (node, paint, Pickable::IGNORE)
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

pub(crate) const CLOCK_PADDING: UiRect = UiRect::axes(Val::Px(10.), Val::Px(8.));
pub(crate) const COMPACT_CLOCK_PADDING: UiRect = UiRect::axes(Val::Px(10.), Val::Px(1.));
pub(crate) const COMPACT_CLOCK_TOP_PX: f32 = 2.;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TextStyle {
    WindowTitle,
    CardTitle,
    Body,
    Note,
    Figure,
    Section,
}

/// Override the ink with `.insert(TextColor(...))` on the spawned entity.
pub(crate) fn styled_text(
    theme: &UiTheme,
    text: impl Into<String>,
    style: TextStyle,
) -> impl Bundle {
    use LineHeight::Px;

    let mut text = text.into();
    let mut spacing = LetterSpacing::default();
    let (role, size, line, ink) = match style {
        TextStyle::WindowTitle => (
            UiFont::Heading,
            DIALOG_TITLE_PX,
            Px(DIALOG_TITLE_LINE_PX),
            UiTheme::PRIMARY_TEXT,
        ),
        TextStyle::CardTitle => (
            UiFont::Heading,
            CARD_TITLE_PX,
            default(),
            UiTheme::PRIMARY_TEXT,
        ),
        TextStyle::Body => (
            UiFont::Body,
            CARD_BODY_PX,
            Px(CARD_BODY_LINE_PX),
            UiTheme::SECONDARY_TEXT,
        ),
        TextStyle::Note => (
            UiFont::Body,
            CAPTION_PX,
            Px(CAPTION_LINE_PX),
            UiTheme::SECONDARY_TEXT,
        ),
        TextStyle::Figure => (UiFont::Mono, CARD_BODY_PX, default(), UiTheme::ACCENT),
        TextStyle::Section => {
            text = text.to_uppercase();
            spacing = LetterSpacing::Px(SECTION_SPACING_PX);
            (
                UiFont::Body,
                SECTION_TEXT_PX,
                default(),
                UiTheme::SECONDARY_TEXT,
            )
        }
    };
    (wrapped_label(theme, text, size, role, ink), line, spacing)
}

pub(crate) fn wrapped_label(
    theme: &UiTheme,
    text: impl Into<String>,
    size: f32,
    role: UiFont,
    colour: Color,
) -> impl Bundle {
    (
        Text::new(text),
        theme.font(role, size),
        TextColor(colour),
        TextLayout::new(Justify::Left, LineBreak::WordOrCharacter),
        Node {
            // Bevy measures unstretched text at the minimum width if one is set.
            max_width: percent(100),
            ..default()
        },
        Pickable::IGNORE,
    )
}

#[derive(Clone, Copy)]
pub(crate) enum BadgeFill {
    Slate,
    Tint(Color),
}

const BADGE_FONT: UiFont = UiFont::BodyMedium;

fn badge_face(mut node: Node, background: Color, stops: Option<[Color; 2]>) -> impl Bundle {
    node.align_items = AlignItems::Center;
    let mut paint = Elevation::Chip.components(&mut node);
    node.border_radius = BorderRadius::all(px(RADIUS_BUTTON_PX));
    if let Some([top, bottom]) = stops {
        paint.fill = LinearGradient::to_bottom(vec![ColorStop::auto(top), ColorStop::auto(bottom)])
            .in_color_space(InterpolationColorSpace::Srgba)
            .into();
    }
    (node, paint, BackgroundColor(background), Pickable::IGNORE)
}

pub(crate) fn badge(theme: &UiTheme, text: &str, fill: BadgeFill) -> impl Bundle {
    let node = Node {
        max_width: percent(100),
        padding: CHIP_PADDING,
        ..default()
    };
    let (background, ink, stops) = match fill {
        BadgeFill::Tint(fill) => {
            let top = fill.mix(&Color::WHITE, BADGE_SHADE_MIX);
            (fill, UiTheme::ON_ACCENT, Some([top, fill]))
        }
        BadgeFill::Slate => (UiTheme::PANEL_BG, UiTheme::PRIMARY_TEXT, None),
    };
    (
        badge_face(node, background, stops),
        children![wrapped_label(theme, text, BADGE_TEXT_PX, BADGE_FONT, ink)],
    )
}

#[derive(Clone, Copy)]
pub(crate) enum BadgeForm {
    Wrapping,
    OneLine,
    TreeCard,
}

/// The caller places its own icon before the label.
pub(crate) fn research_badge(
    theme: &UiTheme,
    text: &str,
    background: Color,
    ink: Color,
    form: BadgeForm,
) -> (impl Bundle, impl Bundle) {
    let mut node = Node {
        align_self: AlignSelf::FlexStart,
        column_gap: px(6),
        padding: match form {
            BadgeForm::Wrapping | BadgeForm::OneLine => CHIP_PADDING,
            // Allow for the border and the wider icon gap inside the old footprint.
            BadgeForm::TreeCard => UiRect::axes(px(4), px(2)),
        },
        ..default()
    };
    let mut words = Node::default();
    let layout = match form {
        BadgeForm::Wrapping => {
            node.min_width = px(0);
            node.max_width = percent(100);
            // As in wrapped_label, leave the text minimum automatic for unstretched rows.
            words.max_width = percent(100);
            TextLayout::new(Justify::Left, LineBreak::WordOrCharacter)
        }
        BadgeForm::OneLine | BadgeForm::TreeCard => {
            node.flex_shrink = 0.0;
            TextLayout::no_wrap()
        }
    };
    // The lightest stop must preserve the contrast of the original flat colour.
    let bottom = background.mix(&Color::BLACK, BADGE_SHADE_MIX);
    (
        badge_face(node, background, Some([background, bottom])),
        (
            Text::new(text),
            theme.font(BADGE_FONT, BADGE_TEXT_PX),
            TextColor(ink),
            layout,
            words,
            Pickable::IGNORE,
        ),
    )
}

#[cfg(test)]
pub(crate) fn assert_research_badge(world: &World, face: Entity, background: Color) {
    let mut chip = Node::default();
    let paint = Elevation::Chip.components(&mut chip);
    let node = world.get::<Node>(face).unwrap();
    assert_eq!(node.border_radius, BorderRadius::all(px(7)));
    assert_eq!(node.border, chip.border);
    assert_eq!(node.column_gap, px(6));
    assert_eq!(world.get::<BoxShadow>(face), Some(&paint.shadow));
    assert_eq!(world.get::<BorderGradient>(face), Some(&paint.border));
    let gradient = world.get::<BackgroundGradient>(face).unwrap();
    let [Gradient::Linear(linear)] = gradient.0.as_slice() else {
        panic!("expected a linear research badge gradient")
    };
    let [top, bottom] = linear.stops.as_slice() else {
        panic!("expected two stops")
    };
    assert_eq!(top.color, background);
    assert_eq!(bottom.color, background.mix(&Color::BLACK, 0.15));
    let text = world.get::<Children>(face).unwrap()[1];
    let ink = world
        .get::<TextColor>(text)
        .unwrap()
        .0
        .to_linear()
        .luminance();
    let lightest = top
        .color
        .to_linear()
        .luminance()
        .max(bottom.color.to_linear().luminance());
    assert!((ink + 0.05) / (lightest + 0.05) >= 4.5);
}

pub fn bar(fraction_pm: PerMille, width_px: f32, colour: Color) -> impl Bundle {
    let filled = bar_width(fraction_pm, width_px);
    let segment = |width, colour| {
        (
            Node {
                width: Val::Px(width),
                max_width: percent(100),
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

pub(crate) fn button_with_look<M: Component>(
    theme: &UiTheme,
    text: impl Into<String>,
    marker: M,
    look: ButtonLook,
) -> impl Bundle {
    let face = Node {
        min_width: px(ACTION_HEIGHT_PX),
        min_height: px(ACTION_HEIGHT_PX),
        padding: CONTROL_LABEL_PADDING,
        ..default()
    };
    let words = label(
        theme,
        text,
        ACTION_TEXT_PX,
        UiFont::BodyMedium,
        ink_on(look),
    );
    raised_button(marker, look, face, words)
}

#[derive(Component)]
pub(crate) struct AlertLabel;

/// Long alerts wrap within the available space between HUD windows.
pub(crate) fn alert_button<M: Component>(theme: &UiTheme, text: &str, marker: M) -> impl Bundle {
    let face = Node {
        min_width: px(ACTION_HEIGHT_PX),
        min_height: px(ACTION_HEIGHT_PX),
        max_width: percent(100),
        padding: CONTROL_LABEL_PADDING,
        ..default()
    };
    let words = (
        AlertLabel,
        wrapped_label(
            theme,
            text,
            ACTION_TEXT_PX,
            UiFont::BodyMedium,
            ink_on(ButtonLook::Brass),
        ),
    );
    raised_button(marker, ButtonLook::Brass, face, words)
}

/// The faces and words of the alert buttons, to size one that has no layout yet.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct AlertFaces<'w, 's> {
    children: Query<'w, 's, &'static Children>,
    faces: Query<'w, 's, &'static Node, (With<LiftVisual>, Without<DragBounds>)>,
    words: Query<
        'w,
        's,
        (
            &'static ComputedTextBlock,
            &'static ComputedUiRenderTargetInfo,
        ),
        With<AlertLabel>,
    >,
}

impl AlertFaces<'_, '_> {
    /// The size that the layout will give `button` with its words on one line. It is right between
    /// `UiSystems::Content`, which measures the words, and the layout. Words that the layout wraps
    /// into three or more lines are higher than this, so such a notice is cut in its first frame.
    pub(crate) fn size_on_one_line(&self, button: Entity) -> Option<Vec2> {
        let inner = |entity| self.children.get(entity).ok()?.first().copied();
        let face = inner(button)?;
        let (words, screen) = self.words.get(inner(face)?).ok()?;
        let Val::Px(side) = self.faces.get(face).ok()?.padding.left else {
            return None;
        };
        let words = words.buffer();
        let words = Vec2::new(words.full_width(), words.height()).ceil() / screen.scale_factor();
        let frame = Vec2::new(side + SURFACE_BORDER_PX, SURFACE_BORDER_PX) * 2.;
        Some((words + frame).max(Vec2::splat(ACTION_HEIGHT_PX)))
    }
}

/// Leave room for two lines inside a 44 px hit when the HUD only fits one narrow column.
pub(crate) fn fit_alert_labels(
    bars: Query<&DragBounds>,
    mut labels: Query<(&ChildOf, &mut TextFont), With<AlertLabel>>,
    mut faces: Query<&mut Node, With<LiftVisual>>,
) {
    let Ok(bounds) = bars.single() else { return };
    if bounds.0.is_empty() {
        return;
    }
    const COMPACT_ALERT_WIDTH_PX: f32 = 300.;
    let (size, padding) = if bounds.0.width() < COMPACT_ALERT_WIDTH_PX {
        (SMALL_TEXT_PX, UiRect::horizontal(px(ACTION_GAP_PX / 2.)))
    } else {
        (ACTION_TEXT_PX, CONTROL_LABEL_PADDING)
    };
    for (parent, mut font) in &mut labels {
        if let Ok(mut face) = faces.get_mut(parent.parent())
            && face.padding != padding
        {
            face.padding = padding;
        }
        if font.font_size != bevy::text::FontSize::Px(size) {
            font.font_size = bevy::text::FontSize::Px(size);
        }
    }
}

/// A square slate button of `side_px` that shows a drawn icon.
pub(crate) fn icon_button<M: Component>(marker: M, side_px: f32, icon: impl Bundle) -> impl Bundle {
    let face = Node {
        min_width: px(side_px),
        min_height: px(side_px),
        ..default()
    };
    raised_button(marker, ButtonLook::Slate, face, icon)
}

fn ink_on(look: ButtonLook) -> Color {
    match look {
        ButtonLook::Brass => UiTheme::ON_ACCENT,
        ButtonLook::Slate => UiTheme::PRIMARY_TEXT,
    }
}

/// The stationary hit target of every button, around the raised face that moves with its state.
fn raised_button<M: Component>(
    marker: M,
    look: ButtonLook,
    face: Node,
    contents: impl Bundle,
) -> impl Bundle {
    let fill = match look {
        ButtonLook::Brass => UiTheme::ACCENT,
        ButtonLook::Slate => UiTheme::PANEL_BG,
    };
    let mut face = Node {
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        flex_grow: 1.0,
        ..face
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
            max_width: face.max_width,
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
            children![contents],
        )],
    )
}

pub(crate) fn action_row() -> Node {
    Node {
        flex_shrink: 0.0,
        align_items: AlignItems::Center,
        column_gap: px(ACTION_GAP_PX),
        ..default()
    }
}

pub(crate) fn action_column() -> Node {
    Node {
        flex_direction: FlexDirection::Column,
        row_gap: px(ACTION_GAP_PX),
        ..default()
    }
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

/// A world label that moves out of the way of other labels and of the HUD instead of hiding,
/// and keeps a leader line to its anchor (`label_fan`).
#[derive(Component, Default)]
#[require(FanState)]
pub(crate) struct Fanned;

/// Where the fan placed a label last frame, and where the chip shows on its way there.
#[derive(Component, Default, Clone, Copy, Debug)]
pub(crate) struct FanState {
    /// The fan's spot: the chip's target, and the fan's memory for the next frame.
    pub last: Option<Placed>,
    /// The chip's top-left corner on screen, which trails `last` while it glides.
    shown: Vec2,
    glide: Option<Glide>,
}

/// A chip moving to a new spot over [`FAN_EASE_S`]. It glides in its centre's offset from the
/// anchor, so a camera move during the glide carries the chip along with its building.
#[derive(Clone, Copy, Debug)]
struct Glide {
    from: Vec2,
    started_s: f64,
}

/// How long a chip takes to reach a new spot.
pub(crate) const FAN_EASE_S: f64 = 0.12;
/// A new offset this much away from the old one starts a glide; smaller steps follow at once, as
/// a chip sliding along the screen edge does while the camera moves.
const GLIDE_FROM_PX: f32 = 2.0;

impl FanState {
    /// Takes the fan's new spot and returns where the chip shows this frame. `now_s` is the time
    /// in seconds, or `None` to snap (Reduce Motion, or no clock).
    fn follow(&mut self, spot: Placed, now_s: Option<f64>) -> Vec2 {
        let jumped = self
            .last
            .is_some_and(|last| last.offset.distance(spot.offset) > GLIDE_FROM_PX);
        self.glide = match now_s {
            None => None,
            Some(now_s) if jumped => self.shown_offset().map(|from| Glide {
                from,
                // A new spot during a glide keeps at most half an ease of its clock: spots that
                // change on every frame still bring the chip home, and a late one is not reached
                // in a single frame.
                started_s: self.glide.map_or(now_s, |glide| {
                    now_s - (now_s - glide.started_s).min(FAN_EASE_S / 2.0)
                }),
            }),
            Some(_) => self.glide,
        };
        self.last = Some(spot);
        let offset = match (self.glide, now_s) {
            (Some(glide), Some(now_s)) => {
                let done = ((now_s - glide.started_s) / FAN_EASE_S).clamp(0.0, 1.0);
                if done >= 1.0 {
                    self.glide = None;
                    spot.offset
                } else {
                    glide.from.lerp(spot.offset, done as f32)
                }
            }
            _ => spot.offset,
        };
        self.shown = spot.min + offset - spot.offset;
        self.shown
    }

    /// Where the chip showed last frame, as its centre's offset from that frame's anchor.
    fn shown_offset(&self) -> Option<Vec2> {
        self.last.map(|last| self.shown - last.min + last.offset)
    }

    fn forget(&mut self) {
        self.last = None;
        self.glide = None;
    }

    /// The anchor in the chip's own coordinates, from its top-left corner as it shows.
    fn anchor_in_chip(&self, size: Vec2) -> Option<Vec2> {
        self.last
            .map(|spot| spot.min + size / 2.0 - spot.offset - self.shown)
    }
}

/// How the last frame's fan went. With `--agent-playtest` each change is one log line, which
/// `tools/check_label_fan.py` reads.
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FanCount {
    /// Fanned labels with a spot.
    shown: usize,
    /// Fanned labels whose anchor is in the picture but which found no free spot.
    hidden: usize,
    /// Shown chips that overlap another chip or a kept-off rectangle (grown by its gap): zero
    /// unless the fan is wrong. Counted at the fan's targets, not where a gliding chip shows.
    overlaps: usize,
    /// Shown chips the fallback put further than `label_fan::TRAVEL_CAP_PX` from their anchor.
    far: usize,
}

impl FanCount {
    /// The count of the fan's `spots`, each with its chip's size.
    fn of(spots: &[(Placed, Vec2)], unplaced: usize, blocked: &[Rect]) -> Self {
        let placed: Vec<_> = spots
            .iter()
            .map(|(spot, size)| Rect::from_corners(spot.min, spot.min + *size))
            .collect();
        let touching = |a: &Rect, b: &Rect| !a.intersect(*b).is_empty();
        let between_chips = placed
            .iter()
            .enumerate()
            .flat_map(|(n, a)| placed[n + 1..].iter().map(move |b| (a, b)))
            .filter(|(a, b)| touching(a, b))
            .count();
        let on_blocked = placed
            .iter()
            .filter(|chip| blocked.iter().any(|rect| touching(chip, rect)))
            .count();
        Self {
            shown: placed.len(),
            hidden: unplaced,
            overlaps: between_chips + on_blocked,
            far: spots
                .iter()
                .filter(|(spot, _)| spot.offset.length() > label_fan::TRAVEL_CAP_PX)
                .count(),
        }
    }
}

/// What the fan reads besides the labels, and where it leaves its count.
#[derive(bevy::ecs::system::SystemParam)]
struct FanSurroundings<'w, 's> {
    keep_off: KeepOff<'w, 's>,
    time: Option<Res<'w, Time<Real>>>,
    reduced: Option<Res<'w, ReduceMotion>>,
    count: ResMut<'w, FanCount>,
    layout: Local<'s, Option<FanLayout>>,
}

impl FanSurroundings<'_, '_> {
    /// The clock fanned chips glide by: `None` while Reduce Motion is on or no clock runs.
    fn now_s(&self) -> Option<f64> {
        if self.reduced.as_ref().is_some_and(|reduced| reduced.on()) {
            return None;
        }
        self.time.as_ref().map(|time| time.elapsed_secs_f64())
    }
}

/// HUD that fanned labels keep clear of: the Home windows, their buttons, the clock, the news
/// row and the tray. Plain labels keep their older rule and only avoid [`WorldAnchorExclusion`].
#[derive(Component, Default)]
pub(crate) struct KeepLabelsOff;

/// The leader line of a fanned label, a child of its chip.
#[derive(Component)]
pub(crate) struct LeaderLine;

/// The dot on a fanned label's anchor, a child of its chip.
#[derive(Component)]
pub(crate) struct LeaderDot;

pub(crate) const LEADER_WIDTH_PX: f32 = 1.5;
pub(crate) const LEADER_MIN_PX: f32 = 6.0;
pub(crate) const LEADER_ALPHA: f32 = 0.7;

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
        Option<&'static mut FanState>,
    ),
    Without<gt_hud::FrameRateReadout>,
>;

/// A window the player moves by its [`WindowHeader`]; a modal has neither. The name keeps the
/// window's place while it closes and opens again, until Home is left.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
#[require(KeepLabelsOff)]
pub(crate) struct Draggable(pub &'static str);

/// What a button on a window's header does to that window.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WindowAction {
    Minimize,
    Restore,
    Hide,
}

/// A chip in the tray, which brings its hidden window back.
#[derive(Component)]
pub(crate) struct TrayChip;

/// The part of a draggable window that a primary press takes hold of. It owns the pointer, so the
/// press never reaches what lies behind the window.
#[derive(Component)]
#[component(on_add = own_the_pointer)]
pub(crate) struct WindowHeader;

fn own_the_pointer(mut world: DeferredWorld, header: HookContext) {
    world
        .commands()
        .entity(header.entity)
        .insert(Pickable::default());
}

/// Room a window keeps free on the screen to the right of its frame, for the buttons that hang
/// there.
#[derive(Component, Clone, Copy)]
pub(crate) struct RoomBeside(pub f32);

impl RoomBeside {
    pub(crate) const STRIP_LENGTH: f32 = ACTION_HEIGHT_PX * 2. + ACTION_GAP_PX;

    pub(crate) const EXTERNAL: Self = Self(Self::STRIP_LENGTH + ACTION_GAP_PX);

    pub(crate) fn extent(self) -> Vec2 {
        if self.0 > 0. {
            Vec2::new(
                self.0,
                ACTION_HEIGHT_PX + crate::ui_theme::SURFACE_BORDER_PX,
            )
        } else {
            Vec2::ZERO
        }
    }
}

/// A centred window with several actions in the header.
#[derive(Component)]
#[require(RoomBeside = RoomBeside(0.))]
pub(crate) struct HeaderIsFull;

pub(crate) fn add_header_layout(app: &mut App) {
    app.add_systems(PostUpdate, reserve_titles.before(UiSystems::Propagate))
        .add_systems(
            PostUpdate,
            fit_full_headers
                .after(UiSystems::Propagate)
                .before(keep_moved_windows_in_place)
                .before(UiSystems::Layout),
        );
}

fn reserve_titles(
    windows: Query<(), (With<Draggable>, Without<RoomBeside>)>,
    mut headers: Query<
        (&ChildOf, Option<&LineHeight>, &mut Node, &mut TextLayout),
        Added<WindowHeader>,
    >,
) {
    for (parent, line, mut node, mut layout) in &mut headers {
        if !windows.contains(parent.parent()) {
            continue;
        }
        node.margin.right = px(RoomBeside::EXTERNAL.extent().x);
        *layout = TextLayout::linebreak(LineBreak::WordOrCharacter);
        if matches!(line, Some(LineHeight::Px(height)) if *height == DIALOG_TITLE_LINE_PX) {
            node.margin.bottom = px(ACTION_HEIGHT_PX - DIALOG_TITLE_LINE_PX);
        } else {
            node.min_height = px(ACTION_HEIGHT_PX);
        }
    }
}

type CompositeWindows<'w, 's> = Query<
    'w,
    's,
    (
        &'static ComputedUiRenderTargetInfo,
        &'static Node,
        &'static mut RoomBeside,
    ),
    (With<HeaderIsFull>, Without<WindowHeader>),
>;

/// Keep composite actions in place when the entire strip fits beside the frame.
pub(crate) fn fit_full_headers(
    mut windows: CompositeWindows,
    mut headers: Query<(&ChildOf, &mut Node), With<WindowHeader>>,
) {
    for (parent, mut header) in &mut headers {
        let Ok((target, frame, mut room)) = windows.get_mut(parent.parent()) else {
            continue;
        };
        let reserve = RoomBeside::EXTERNAL.extent().x;
        let outside = matches!(frame.width, Val::Px(width) if width + 2. * reserve <= target.logical_size().x);
        let width = if outside { reserve } else { 0. };
        if room.0 != width {
            room.0 = width;
        }
        let fitted = Node {
            margin: UiRect {
                right: if frame.flex_direction == FlexDirection::RowReverse {
                    px(0)
                } else {
                    px(reserve - width)
                },
                ..header.margin
            },
            min_height: px(ACTION_HEIGHT_PX),
            ..header.clone()
        };
        header.set_if_neq(fitted);
    }
}

/// Blocks scene input from the first motion through the release frame.
#[derive(Component)]
pub(crate) struct Dragged;

/// Where the player has put each window, by its top left corner in UI pixels.
#[derive(Resource, Default)]
pub(crate) struct WindowPlaces {
    /// Window, original corner and pointer position at the primary press.
    grab: Option<(Entity, Vec2, Vec2)>,
    corners: BTreeMap<&'static str, Vec2>,
    /// Windows held where they stand until they are let go, unless the player moves them.
    pins: BTreeMap<&'static str, Vec2>,
    /// Windows that come to the front with the next picture.
    to_front: Vec<Draggable>,
    /// How many windows came to the front so far. Each stands before those that came earlier.
    turns: i32,
}

impl WindowPlaces {
    /// A released window stays marked until PostUpdate. A later press still held
    /// off a header belongs to the Table, even in that same frame.
    pub(crate) fn drag_owns_press(
        &self,
        dragged: &Query<(), With<Dragged>>,
        mouse: &ButtonInput<MouseButton>,
    ) -> bool {
        !dragged.is_empty() && (self.grab.is_some() || !mouse.pressed(MouseButton::Left))
    }

    fn log_move(&self, &Draggable(name): &Draggable) {
        if let Some(at) = self.corners.get(name) {
            info!("Home window {name} moved to {}, {}", at.x, at.y);
        }
    }

    pub(crate) fn pin(&mut self, window: Draggable, corner: Vec2) {
        self.pins.insert(window.0, corner);
    }

    /// The window stands in front from the next picture on, if it is open by then.
    pub(crate) fn bring_to_front(&mut self, window: Draggable) {
        self.to_front.push(window);
    }

    fn next_turn(&mut self) -> ZIndex {
        self.turns += 1;
        ZIndex(self.turns)
    }

    /// The window returns to the place the player gave it, or else to its own.
    pub(crate) fn unpin(&mut self, window: Draggable) {
        self.pins.remove(window.0);
    }

    fn held_corner(&mut self, window: &Draggable) -> Option<&mut Vec2> {
        self.corners
            .get_mut(window.0)
            .or_else(|| self.pins.get_mut(window.0))
    }
}

/// Stands before every window that is open when it opens, and again when this is inserted anew.
#[derive(Component, Default)]
#[require(GlobalZIndex = GlobalZIndex(FRONT_LAYER))]
pub(crate) struct OpensInFront;

/// A window that opened keeps its own layer, which a modal has over the others.
fn bring_windows_to_the_front(
    mut places: ResMut<WindowPlaces>,
    opened: Query<Entity, Changed<OpensInFront>>,
    windows: Query<(Entity, &Draggable)>,
    mut commands: Commands,
) {
    for window in &opened {
        commands.entity(window).insert(places.next_turn());
    }
    for name in std::mem::take(&mut places.to_front) {
        for (window, _) in windows.iter().filter(|(_, window)| **window == name) {
            commands
                .entity(window)
                .insert((GlobalZIndex(FRONT_LAYER), places.next_turn()));
        }
    }
}

/// Run condition: the pointer is free for the scene.
pub(crate) fn no_window_is_dragged(dragged: Query<(), With<Dragged>>) -> bool {
    dragged.is_empty()
}

/// Ask the UI backend about the last rendered layout. Isolate its hits and restore the
/// mouse before normal picking runs, so hover still follows every real move.
fn header_at(world: &mut World, location: &Location) -> Option<(Entity, Entity)> {
    let mouse = world
        .resource::<PointerMap>()
        .get_entity(PointerId::Mouse)?;
    let set_location = |world: &mut World, place| {
        let mut pointer = world.get_mut::<PointerLocation>(mouse).unwrap();
        std::mem::replace(&mut pointer.bypass_change_detection().location, place)
    };
    let previous = set_location(world, Some(location.clone()));
    let mut hits = Messages::<PointerHits>::default();
    std::mem::swap(
        &mut hits,
        &mut *world.resource_mut::<Messages<PointerHits>>(),
    );
    world
        .run_system_once(ui_picking)
        .expect("UI picking installed");
    std::mem::swap(
        &mut hits,
        &mut *world.resource_mut::<Messages<PointerHits>>(),
    );
    let _ = set_location(world, previous);

    let (_, _, header) = hits
        .drain()
        .filter(|hit| hit.pointer == PointerId::Mouse)
        .flat_map(|hit| {
            hit.picks
                .into_iter()
                .map(move |(entity, data)| (FloatOrd(-hit.order), FloatOrd(data.depth), entity))
        })
        // A node that lets the pointer through, as a value with a tooltip does, is not what was
        // pressed.
        .filter(|&(_, _, entity)| {
            world
                .get::<Pickable>(entity)
                .is_none_or(|pickable| pickable.should_block_lower)
        })
        .min_by_key(|&(order, depth, _)| (order, depth))?;
    world.get::<WindowHeader>(header)?;
    let mut window = header;
    while world.get::<Draggable>(window).is_none() {
        window = world.get::<ChildOf>(window)?.parent();
    }
    Some((header, window))
}

/// Picking uses the last hover for every press. Replace only a misdirected press
/// with a zero-delta move (ignored by dispatch). Releases clear picking's state.
fn drag_windows(
    world: &mut World,
    mut cursor: Local<MessageCursor<PointerInput>>,
    headers: &mut QueryState<(), With<WindowHeader>>,
) {
    use PointerAction::{Move, Press, Release};
    use PointerButton::Primary;

    let mut grab = world.resource::<WindowPlaces>().grab;
    let idle = grab.is_none() && headers.iter(world).next().is_none();
    let Some(mut messages) = world.get_resource_mut::<Messages<PointerInput>>() else {
        return;
    };
    if idle || cursor.is_empty(&messages) {
        cursor.clear(&messages);
        return;
    }
    let mut inputs = std::mem::take(&mut *messages);
    let last = cursor
        .clone()
        .read(&inputs)
        .filter(|i| i.pointer_id.is_mouse())
        .last()
        .map(|i| i.location.clone());
    let unread = cursor.read_mut(&mut inputs);
    for input in unread.filter(|i| i.pointer_id.is_mouse()) {
        let at = input.location.position;
        match (input.action, grab) {
            (Press(Primary), _) => {
                grab = None;
                let Some(hit @ (_, window)) = header_at(world, &input.location) else {
                    continue;
                };
                if let Some(end) = &last
                    && *end != input.location
                    && header_at(world, end) != Some(hit)
                {
                    input.action = Move { delta: Vec2::ZERO };
                }
                // Other windows finish together after clamping. A second grab
                // of this window would overwrite its first landing.
                if world.entity_mut(window).take::<Dragged>().is_some() {
                    world
                        .resource::<WindowPlaces>()
                        .log_move(world.get(window).unwrap());
                }
                let from = ui_rect(world.get(window).unwrap(), world.get(window).unwrap()).min;
                grab = Some((window, from, at));
            }
            (Move { .. }, Some((window, from, press))) => {
                move_grabbed_window(world, window, from, at - press);
            }
            (Release(Primary), _) => grab = None,
            _ => {}
        }
    }
    world.resource_mut::<WindowPlaces>().grab = grab;
    *world.resource_mut() = inputs;
}

fn move_grabbed_window(world: &mut World, window: Entity, from: Vec2, delta: Vec2) {
    let Some(&Draggable(name)) = world.get(window) else {
        return;
    };
    let raise = world.get::<Dragged>(window).is_none();
    if raise && delta == Vec2::ZERO {
        return;
    }
    let corner = from + delta / world.resource::<UiScale>().0;
    let mut places = world.resource_mut::<WindowPlaces>();
    places.corners.insert(name, corner);
    if raise {
        let turn = places.next_turn();
        world
            .entity_mut(window)
            .insert((Dragged, GlobalZIndex(FRONT_LAYER), turn));
    }
}

/// Available rectangle for a bar that can be dragged between other windows.
#[derive(Component, Default)]
pub(crate) struct DragBounds(pub Rect);

type PlacedWindows<'w, 's> = Query<
    'w,
    's,
    (
        &'static Draggable,
        &'static ComputedNode,
        &'static UiGlobalTransform,
        &'static ComputedUiRenderTargetInfo,
        Option<&'static RoomBeside>,
        Option<&'static DragBounds>,
        &'static mut Node,
        &'static mut UiTransform,
    ),
>;

#[derive(Resource, Default)]
pub(crate) struct HudEdges {
    pub(crate) clock: Option<Rect>,
    pub(crate) bottom: f32,
    pub(crate) tray: Option<Rect>,
}

/// Holds every moved or pinned window at its place, with its whole header on the screen. It
/// runs each frame, so a window built again or a smaller screen needs no case of its own.
pub(crate) fn keep_moved_windows_in_place(
    mut places: ResMut<WindowPlaces>,
    headers: Query<(Entity, &ComputedNode, &UiGlobalTransform), With<WindowHeader>>,
    titles: Query<&Node, Without<Draggable>>,
    parents: Query<&ChildOf>,
    mut windows: PlacedWindows,
    edges: Option<Res<HudEdges>>,
    readout: crate::frame_rate::Readout,
) {
    // A dragged header must also clear the gap above and below the line.
    let readout = crate::frame_rate::visible_bounds(&readout).map(|mut line| {
        line.min.y = 0.0;
        line.max.y = crate::frame_rate::BELOW_READOUT_PX;
        line
    });
    for (header, header_node, header_centre) in &headers {
        let Some(window) = iter::once(header)
            .chain(parents.iter_ancestors(header))
            .find(|&entity| windows.contains(entity))
        else {
            continue;
        };
        let Ok((name, measured, centre, screen, room, bounds, mut node, mut transform)) =
            windows.get_mut(window)
        else {
            continue;
        };
        let Some(corner) = places.held_corner(name) else {
            continue;
        };
        let face = ui_rect(measured, centre);
        let header_bottom = ui_rect(header_node, header_centre).max.y;
        let strip = room.map_or(Vec2::ZERO, |room| room.extent());
        let margin = match titles.get(header).map(|node| node.margin.bottom) {
            Ok(Val::Px(bottom)) => bottom,
            _ => 0.,
        };
        let mut kept = Vec2::new(
            face.width() + strip.x,
            (header_bottom + margin - face.min.y).max(strip.y),
        );
        let mut area = bounds.map_or_else(
            || Rect::from_corners(Vec2::ZERO, screen.logical_size()),
            |bounds| bounds.0,
        );
        if let Some(edges) = &edges {
            area.max.y = area.max.y.min(screen.logical_size().y - edges.bottom);
            if edges.tray.is_some() || bounds.is_some() {
                kept.y = kept.y.max(face.height());
            }
        }
        let furthest = (area.max - kept).max(area.min);
        *corner = corner.clamp(area.min, furthest);
        let header = Rect::from_corners(*corner, *corner + kept);
        *corner += crate::frame_rate::readout_shift(header, readout);
        if let Some(clock) = edges.as_ref().and_then(|edges| edges.clock)
            && overlaps_columns(Rect::from_corners(*corner, *corner + kept), clock)
        {
            corner.y = corner.y.max(clock.max.y.ceil());
        }

        let moved = Node {
            left: px(corner.x),
            top: px(corner.y),
            right: Val::Auto,
            bottom: Val::Auto,
            ..node.clone()
        };
        node.set_if_neq(moved);
        transform.set_if_neq(UiTransform::IDENTITY);
    }
}

/// Keep the guard through Update even for a whole drag in one frame. Physical button
/// up also frees the camera if the pointer release went missing.
fn let_go_of_the_window(
    buttons: Option<Res<ButtonInput<MouseButton>>>,
    dragged: Query<(Entity, &Draggable), With<Dragged>>,
    mut places: ResMut<WindowPlaces>,
    mut commands: Commands,
) {
    if !buttons.is_some_and(|buttons| buttons.pressed(MouseButton::Left)) {
        places.grab = None;
    }
    for (entity, window) in &dragged {
        if places.grab.is_none_or(|(held, ..)| held != entity) {
            commands.entity(entity).remove::<Dragged>();
            places.log_move(window);
        }
    }
}

fn forget_window_places(mut places: ResMut<WindowPlaces>) {
    *places = WindowPlaces::default();
}

/// The node's place on the screen in UI pixels, as the last layout left it.
pub(crate) fn ui_rect(node: &ComputedNode, centre: &UiGlobalTransform) -> Rect {
    let inverse_scale = node.inverse_scale_factor();
    Rect::from_center_size(
        centre.translation * inverse_scale,
        node.size() * inverse_scale,
    )
}

pub(crate) fn overlaps_columns(a: Rect, b: Rect) -> bool {
    a.min.x < b.max.x && b.min.x < a.max.x
}

pub fn add_widgets(app: &mut App) {
    add_header_layout(app);
    add_widget_behaviour(app);
}

pub(crate) fn add_widget_behaviour(app: &mut App) {
    app.init_resource::<WindowPlaces>()
        .init_resource::<FanCount>()
        .add_observer(forget_the_spot_of_a_label_off_the_scene)
        .add_systems(First, drag_windows.in_set(PickingSystems::PostInput))
        .add_systems(OnExit(AppState::Home), forget_window_places)
        .add_systems(
            PostUpdate,
            bring_windows_to_the_front.before(UiSystems::Stack),
        )
        .add_systems(
            PostUpdate,
            (keep_moved_windows_in_place, let_go_of_the_window)
                .chain()
                .after(UiSystems::Propagate)
                .before(UiSystems::Layout),
        )
        .add_systems(Update, animate_button.after(UiFeedbackSystems::Animate))
        .add_systems(
            PostUpdate,
            (
                spawn_leaders,
                project_anchors,
                place_leaders,
                log_fanned_labels.run_if(agent_playtest),
                name_chip_lines.pipe(write_lines).run_if(agent_playtest),
            )
                .chain()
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

/// Where the labels' UI pixels meet the window's logical pixels: they count from the camera
/// viewport's corner, and `UiScale` of the window's pixels make one of them.
#[derive(Clone, Copy)]
struct LabelSpace {
    viewport: Rect,
    scale: f32,
}

impl LabelSpace {
    fn of(camera: &Camera, scale: Option<&UiScale>) -> Option<Self> {
        Some(Self {
            viewport: camera.logical_viewport_rect()?,
            scale: scale.map_or(1.0, |scale| scale.0),
        })
    }

    fn view_size(self) -> Vec2 {
        self.viewport.size() / self.scale
    }

    fn point_from_window(self, point: Vec2) -> Vec2 {
        (point - self.viewport.min) / self.scale
    }

    fn rect_to_window(self, rect: Rect) -> Rect {
        let to_window = |point: Vec2| self.viewport.min + point * self.scale;
        Rect::from_corners(to_window(rect.min), to_window(rect.max))
    }
}

/// The node's size in UI pixels, before the layout rounds it.
fn unrounded_ui_size(node: &ComputedNode) -> Vec2 {
    node.unrounded_size() * node.inverse_scale_factor()
}

/// A projected world label waiting for its place on screen.
struct Projected<'a> {
    entity: Entity,
    /// The anchor in the labels' UI pixels.
    position: Vec2,
    size: Vec2,
    /// The node's own `UiTransform` translation, resolved.
    offset: Vec2,
    node: Mut<'a, Node>,
    visibility: Mut<'a, Visibility>,
    fan: Option<Mut<'a, FanState>>,
}

impl Projected<'_> {
    /// Puts the chip's top-left corner at `min`, undoing the node's own translation.
    fn stand_at(&mut self, min: Vec2) {
        let position = min - self.offset;
        let (left, top) = (Val::Px(position.x), Val::Px(position.y));
        if self.node.position_type != PositionType::Absolute
            || self.node.left != left
            || self.node.top != top
        {
            self.node.position_type = PositionType::Absolute;
            self.node.left = left;
            self.node.top = top;
        }
        self.visibility.set_if_neq(Visibility::Inherited);
    }

    fn hide(&mut self) {
        self.visibility.set_if_neq(Visibility::Hidden);
        if let Some(fan) = self.fan.as_mut()
            && fan.last.is_some()
        {
            fan.forget();
        }
    }
}

type KeepOff<'w, 's> = Query<
    'w,
    's,
    (
        &'static ComputedNode,
        &'static UiGlobalTransform,
        &'static InheritedVisibility,
    ),
    With<KeepLabelsOff>,
>;

fn project_anchors(
    cameras: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    scale: Option<Res<UiScale>>,
    exclusions: Query<(&ComputedNode, &UiGlobalTransform), With<WorldAnchorExclusion>>,
    readout: crate::frame_rate::Readout,
    mut surroundings: FanSurroundings,
    mut anchors: WorldAnchorQuery,
) {
    let Some((camera, eye, space)) = cameras
        .single()
        .ok()
        .and_then(|(camera, eye)| Some((camera, eye, LabelSpace::of(camera, scale.as_deref())?)))
    else {
        for (.., mut visibility, fan) in &mut anchors {
            visibility.set_if_neq(Visibility::Hidden);
            if let Some(mut fan) = fan
                && fan.last.is_some()
            {
                fan.forget();
            }
        }
        surroundings.count.set_if_neq(FanCount::default());
        return;
    };
    let view_size = space.view_size();
    let mut occupied: Vec<_> = exclusions
        .iter()
        .filter(|(measured, _)| measured.size().cmpgt(Vec2::ZERO).all())
        .map(|(measured, transform)| ui_rect(measured, transform).inflate(ANCHOR_GAP_PX))
        .collect();
    let readout =
        crate::frame_rate::visible_bounds(&readout).map(|line| line.inflate(ANCHOR_GAP_PX));
    let mut plain = Vec::new();
    let mut fanned = Vec::new();
    for (entity, anchor, measured, transform, node, visibility, fan) in &mut anchors {
        let size = unrounded_ui_size(measured);
        let offset = transform.translation.resolve(
            1.0,
            size,
            view_size,
            measured.em_size,
            measured.rem_size,
        );
        let mut label = Projected {
            entity,
            position: Vec2::ZERO,
            size,
            offset,
            node,
            visibility,
            fan,
        };
        let Ok(point) = camera.world_to_viewport(eye, anchor.0) else {
            label.hide();
            continue;
        };
        // Wait for the first layout so a new label can't flash over the fixed HUD.
        if !space.viewport.contains(point)
            || size.min_element() <= 0.0
            || size.cmpgt(view_size).any()
        {
            label.hide();
            continue;
        }
        label.position = space.point_from_window(point);
        if label.fan.is_some() {
            fanned.push(label);
        } else {
            plain.push(label);
        }
    }
    place_plain_labels(plain, &mut occupied, readout, view_size);
    occupied.extend(readout);
    occupied.extend(keep_off_rects(&surroundings.keep_off));
    let now_s = surroundings.now_s();
    let count = place_fanned_labels(fanned, occupied, view_size, now_s, &mut surroundings.layout);
    surroundings.count.set_if_neq(count);
}

/// Keep the labels lower on screen when the camera brings several anchors together, and hide
/// a label that would touch one placed before it.
fn place_plain_labels(
    mut labels: Vec<Projected>,
    occupied: &mut Vec<Rect>,
    readout: Option<Rect>,
    view_size: Vec2,
) {
    labels.sort_unstable_by(|a, b| {
        b.position
            .y
            .total_cmp(&a.position.y)
            .then(a.entity.cmp(&b.entity))
    });
    for mut label in labels {
        let size = label.size;
        let mut min = (label.position + label.offset).clamp(Vec2::ZERO, view_size - size);
        let shift = crate::frame_rate::readout_shift(Rect::from_corners(min, min + size), readout);
        if shift.y > 0.0 && min.y + shift.y + size.y > view_size.y {
            label.hide();
            continue;
        }
        min += shift;
        let bounds = Rect::from_corners(min, min + size);
        if occupied
            .iter()
            .any(|other| !bounds.intersect(*other).is_empty())
        {
            label.hide();
            continue;
        }
        occupied.push(bounds.inflate(ANCHOR_GAP_PX));
        label.stand_at(min);
    }
}

/// Only the layout targets are shared across frames. The glide clock and the nodes
/// themselves still advance even when the projected inputs are identical.
struct FanLayout {
    labels: Vec<FanLabel>,
    area: FanArea,
    targets: Vec<Option<Placed>>,
    count: FanCount,
}

impl FanLayout {
    fn new(labels: Vec<FanLabel>, area: FanArea) -> Self {
        let targets = label_fan::fan(&labels, &area, ANCHOR_GAP_PX);
        let placed: Vec<_> = labels
            .iter()
            .zip(&targets)
            .filter_map(|(label, spot)| spot.map(|spot| (spot, label.size)))
            .collect();
        let count = FanCount::of(&placed, labels.len() - placed.len(), &area.blocked);
        Self {
            labels,
            area,
            targets,
            count,
        }
    }
}

/// Fan the marked labels around everything already on screen.
fn place_fanned_labels(
    mut labels: Vec<Projected>,
    blocked: Vec<Rect>,
    view_size: Vec2,
    now_s: Option<f64>,
    cached: &mut Option<FanLayout>,
) -> FanCount {
    let inputs = labels.iter().map(|label| FanLabel {
        anchor: label.position,
        size: label.size,
        last: label.fan.as_ref().and_then(|fan| fan.last),
    });
    let area = FanArea {
        view: Rect::from_corners(Vec2::ZERO, view_size),
        blocked,
    };
    let layout = match cached {
        Some(previous)
            if previous.area == area && previous.labels.iter().copied().eq(inputs.clone()) =>
        {
            previous
        }
        _ => cached.insert(FanLayout::new(inputs.collect(), area)),
    };
    for (label, &spot) in labels.iter_mut().zip(&layout.targets) {
        if let (Some(fan), Some(spot)) = (label.fan.as_mut(), spot) {
            let shown = if fan.last == Some(spot) && fan.glide.is_none() {
                fan.shown
            } else {
                fan.follow(spot, now_s)
            };
            label.stand_at(shown);
        } else {
            label.hide();
        }
    }
    layout.count
}

/// A label taken off the scene (L, F3) starts over: its next placement snaps into place.
fn forget_the_spot_of_a_label_off_the_scene(
    removed: On<Remove<WorldAnchor>>,
    mut fans: Query<&mut FanState>,
) {
    if let Ok(mut fan) = fans.get_mut(removed.entity) {
        fan.forget();
    }
}

/// One line for each change of the fan's count, for the playtest's picture check.
fn log_fanned_labels(count: Res<FanCount>, mut logged: Local<FanCount>) {
    if *count == *logged {
        return;
    }
    *logged = *count;
    if count.shown + count.hidden > 0 {
        info!(
            "Labels fanned: shown={} hidden={} overlaps={} far={}",
            count.shown, count.hidden, count.overlaps, count.far
        );
    }
}

fn agent_playtest(flags: Option<Res<crate::GameFlags>>) -> bool {
    flags.is_some_and(|flags| flags.0.agent_playtest)
}

/// What the name-chip lines know of one fanned label.
#[derive(Default)]
struct ChipLog {
    /// The chip's target in the window last frame.
    aim: Option<Rect>,
    /// The name and line last written for a place, until the chip loses it.
    placed: Option<(String, String)>,
}

impl ChipLog {
    /// Takes this frame's target and tells whether it is last frame's too.
    fn aim_at(&mut self, target: Rect) -> bool {
        self.aim.replace(target) == Some(target)
    }

    /// The line for a chip resting at `target`, unless it is the one already written.
    fn rest_at(&mut self, name: String, target: Rect) -> Option<String> {
        let centre = target.center().round().as_ivec2();
        let size = target.size().round().as_ivec2();
        let line = format!(
            "Name chip: {name} at {}:{} size {}x{}",
            centre.x, centre.y, size.x, size.y
        );
        if self.placed.as_ref().is_some_and(|(_, last)| *last == line) {
            return None;
        }
        self.placed = Some((name, line.clone()));
        Some(line)
    }

    fn lose_place(&mut self) -> Option<String> {
        self.aim = None;
        self.placed
            .take()
            .map(|(name, _)| format!("Name chip: {name} hidden"))
    }
}

/// Where a playtest walk can click each name: a line when a chip has settled somewhere new, and
/// one when it loses its place.
fn name_chip_lines(
    cameras: Query<&Camera, With<Camera3d>>,
    scale: Option<Res<UiScale>>,
    chips: Query<(Entity, &FanState, &ComputedNode), With<Fanned>>,
    children: Query<&Children>,
    texts: Query<&Text>,
    mut logs: Local<BTreeMap<Entity, ChipLog>>,
) -> Vec<String> {
    let space = cameras
        .single()
        .ok()
        .and_then(|camera| LabelSpace::of(camera, scale.as_deref()));
    let mut lines = Vec::new();
    logs.retain(|&entity, log| {
        let lives = chips.contains(entity);
        if !lives {
            lines.extend(log.lose_place());
        }
        lives
    });
    for (entity, fan, measured) in &chips {
        let log = logs.entry(entity).or_default();
        let Some((space, spot)) = space.zip(fan.last) else {
            lines.extend(log.lose_place());
            continue;
        };
        let chip = Rect::from_corners(spot.min, spot.min + unrounded_ui_size(measured));
        let target = space.rect_to_window(chip);
        if log.aim_at(target) && fan.glide.is_none() {
            lines.extend(log.rest_at(chip_name(entity, &children, &texts), target));
        }
    }
    lines
}

/// What the player reads on a chip, on one line. A button chip holds its text further down.
fn chip_name(chip: Entity, children: &Query<&Children>, texts: &Query<&Text>) -> String {
    children
        .iter_descendants(chip)
        .filter_map(|part| texts.get(part).ok())
        .flat_map(|text| text.0.lines())
        .collect::<Vec<_>>()
        .join(" ")
}

fn write_lines(In(lines): In<Vec<String>>) {
    for line in lines {
        info!("{line}");
    }
}

fn keep_off_rects(keep_off: &KeepOff) -> Vec<Rect> {
    keep_off
        .iter()
        .filter(|(measured, _, shown)| shown.get() && measured.size().cmpgt(Vec2::ZERO).all())
        .map(|(measured, transform, _)| ui_rect(measured, transform).inflate(ANCHOR_GAP_PX))
        .collect()
}

/// Gives each new fanned label its line and dot, in its text's colour, one layer under the labels
/// so that no line crosses another label's name.
fn spawn_leaders(
    mut commands: Commands,
    labels: Query<(Entity, Option<&GlobalZIndex>), Added<Fanned>>,
    children: Query<&Children>,
    inks: Query<&TextColor>,
) {
    for (label, layer) in &labels {
        let ink = children
            .iter_descendants(label)
            .find_map(|child| inks.get(child).ok())
            .map_or(UiTheme::PRIMARY_TEXT, |ink| ink.0)
            .with_alpha(LEADER_ALPHA);
        let under = GlobalZIndex(layer.map_or(0, |layer| layer.0) - 1);
        commands.entity(label).with_children(|chip| {
            chip.spawn((LeaderLine, leader_part(line_node(), ink, under)));
            chip.spawn((LeaderDot, leader_part(dot_node(), ink, under)));
        });
    }
}

fn leader_part(node: Node, ink: Color, layer: GlobalZIndex) -> impl Bundle {
    (
        node,
        layer,
        BackgroundColor(ink),
        UiTransform::from_translation(Val2::percent(-50.0, -50.0)),
        Pickable::IGNORE,
    )
}

fn line_node() -> Node {
    Node {
        position_type: PositionType::Absolute,
        height: Val::Px(LEADER_WIDTH_PX),
        ..default()
    }
}

fn dot_node() -> Node {
    Node {
        position_type: PositionType::Absolute,
        width: Val::Px(label_fan::DOT_PX),
        height: Val::Px(label_fan::DOT_PX),
        border_radius: BorderRadius::MAX,
        ..default()
    }
}

type Leaders<'w, 's> = Query<
    'w,
    's,
    (
        &'static ChildOf,
        &'static mut Node,
        &'static mut UiTransform,
        Has<LeaderLine>,
    ),
    Or<(With<LeaderLine>, With<LeaderDot>)>,
>;

/// Draws each fanned label's line from its anchor to the nearest edge of its chip, in the chip's
/// own coordinates. Lines shorter than [`LEADER_MIN_PX`] leave only the dot.
fn place_leaders(labels: Query<(&FanState, &ComputedNode)>, mut leaders: Leaders) {
    for (parent, mut node, mut transform, is_line) in &mut leaders {
        let Ok((fan, measured)) = labels.get(parent.parent()) else {
            continue;
        };
        let size = unrounded_ui_size(measured);
        let Some(anchor) = fan.anchor_in_chip(size) else {
            continue;
        };
        let border = measured.border.min_inset * measured.inverse_scale_factor();
        let chip = Rect::from_corners(Vec2::ZERO, size);
        let end = label_fan::leader_end(anchor, chip);
        let (centre, length) = if is_line {
            ((anchor + end) / 2.0, anchor.distance(end))
        } else {
            (anchor, label_fan::DOT_PX)
        };
        let shown = !is_line || length >= LEADER_MIN_PX;
        let display = if shown { Display::Flex } else { Display::None };
        let (left, top) = (Val::Px(centre.x - border.x), Val::Px(centre.y - border.y));
        if node.left != left || node.top != top || node.display != display {
            node.left = left;
            node.top = top;
            node.display = display;
        }
        if is_line {
            let width = Val::Px(length);
            if node.width != width {
                node.width = width;
            }
            let delta = end - anchor;
            let rotation = Rot2::radians(delta.y.atan2(delta.x));
            if transform.rotation != rotation {
                transform.rotation = rotation;
            }
        }
    }
}

/// Real pointer input over Bevy's own UI layout and picking, for tests that drag windows.
#[cfg(test)]
pub(crate) mod ui_fixtures {
    use std::{
        fs,
        path::Path,
        thread,
        time::{Duration, Instant},
    };

    use bevy::{
        asset::{AssetEventSystems, handle_internal_asset_events},
        camera::{CameraPlugin, visibility::update_frusta},
        image::{ImagePlugin, TextureAtlasPlugin},
        input::{
            ButtonState,
            mouse::{MouseButtonInput, MouseScrollUnit, MouseWheel},
            touch::TouchPhase,
        },
        mesh::MeshPlugin,
        picking::DefaultPickingPlugins,
        render::{camera::camera_system, texture::ManualTextureViews},
        text::{FontSource, TextPlugin},
        ui::{ComputedStackIndex, IsDefaultUiCamera, UiPlugin},
        window::{CursorMoved, ExitCondition, PrimaryWindow, WindowEvent, WindowResolution},
    };

    use super::*;
    use crate::tests::mouse;

    pub(crate) const SCREEN: UVec2 = UVec2::new(1280, 720);

    pub(crate) const WINDOW_VIEWS: [(UVec2, f32); 4] = [
        (UVec2::new(720, 400), 1.),
        (SCREEN, 1.),
        (UVec2::new(1920, 1080), 1.),
        (UVec2::new(1920, 1080), 1.25),
    ];

    pub(crate) fn resize_view(app: &mut App, window: Entity, size: UVec2, scale: f32) {
        app.insert_resource(bevy::ui::UiScale(scale));
        app.world_mut()
            .get_mut::<Window>(window)
            .unwrap()
            .resolution
            .set_physical_resolution(size.x, size.y);
        app.world_mut().write_message(bevy::window::WindowResized {
            window,
            width: size.x as f32,
            height: size.y as f32,
        });
        app.update();
        app.update();
    }

    pub(crate) fn check_type(world: &World, entity: Entity, size: f32, line: f32, scale: f32) {
        let font = world.get::<TextFont>(entity).unwrap();
        assert_eq!(font.font_size, bevy::text::FontSize::Px(size));
        let height = world.get::<ComputedNode>(entity).unwrap().size().y;
        let lines = (height / (line * scale)).round();
        assert!(
            lines >= 1. && (height - lines * line * scale).abs() <= EDGE_TOLERANCE_PX,
            "{entity:?} has height {height} for {lines} lines of {line} at {scale}"
        );
    }

    pub(crate) fn parts(app: &App, entity: Entity) -> &[Entity] {
        app.world().get::<Children>(entity).unwrap()
    }

    pub(crate) fn face(app: &App, hit: Entity) -> Entity {
        parts(app, hit)[0]
    }

    // Layout rounds each edge to the physical pixel grid.
    pub(crate) const EDGE_TOLERANCE_PX: f32 = 1.;

    pub(crate) fn physical(app: &App, entity: Entity) -> Rect {
        let node = app.world().get::<ComputedNode>(entity).unwrap();
        let centre = app
            .world()
            .get::<bevy::ui::UiGlobalTransform>(entity)
            .unwrap();
        assert!(node.size().y > 0., "empty node {entity}");
        Rect::from_center_size(centre.translation, node.size())
    }

    pub(crate) fn check_fading_button(app: &App, hit: Entity, viewport: Entity) {
        let face = face(app, hit);
        let label = parts(app, face)[0];
        let centre = physical(app, label).center();
        let bottom = physical(app, viewport).max.y;
        assert!(app.world().get::<Text>(label).is_some());
        assert!((bottom - crate::ui_theme::whole_rows::FADE_PX..bottom).contains(&centre.y));
        assert!(physical(app, face).contains(centre));
        let clip = |entity| app.world().get::<CalculatedClip>(entity).unwrap();
        assert!(clip(face).contains_point(centre));
        assert_eq!(clip(hit), clip(face));
        assert_eq!(clip(label), clip(face));
    }

    fn first_edge(app: &App, first: Entity) -> f32 {
        let top = physical(app, first).min.y;
        let Some(text) = app.world().get::<Text>(first) else {
            return top;
        };
        // These lines begin with a capital. Ignore later punctuation and the faint fringe of Q.
        assert!(text.starts_with(char::is_uppercase), "{text:?}");
        let layout = app
            .world()
            .get::<bevy::text::TextLayoutInfo>(first)
            .unwrap();
        let glyph = layout.glyphs.first().expect("first capital");
        let baseline =
            glyph.position.y - glyph.atlas_info.rect.height() / 2. - glyph.atlas_info.offset.y;
        top + baseline - capital_height(app, glyph)
    }

    pub(crate) fn capital_height(app: &App, glyph: &bevy::text::PositionedGlyph) -> f32 {
        let atlas = &glyph.atlas_info;
        let image = app
            .world()
            .resource::<Assets<Image>>()
            .get(atlas.texture)
            .unwrap();
        let rect = atlas.rect;
        let row = (rect.min.y as u32..rect.max.y as u32)
            .find(|&y| {
                (rect.min.x as u32..rect.max.x as u32)
                    .any(|x| image.pixel_bytes(UVec3::new(x, y, 0)).unwrap()[3] >= 128)
            })
            .expect("capital has solid ink");
        -atlas.offset.y - (row as f32 - rect.min.y)
    }

    fn check_frame(app: &App, panel: Entity, name: &str) {
        let size = app
            .world()
            .get::<ComputedUiRenderTargetInfo>(panel)
            .unwrap()
            .physical_size();
        let view = Rect::from_corners(Vec2::ZERO, size.as_vec2());
        let frame = physical(app, panel);
        assert!(
            view.contains(frame.min) && view.contains(frame.max),
            "{name} {frame:?} outside {view:?}"
        );
    }

    pub(crate) struct WindowCase {
        pub name: &'static str,
        pub panel: Entity,
        pub first: Entity,
        pub content: Entity,
        pub actions: Entity,
        pub last: Entity,
    }

    impl WindowCase {
        pub(crate) fn check(&self, app: &mut App, scroll: &[Entity], inset: f32) -> &Self {
            WindowInsets {
                inset,
                name: self.name,
                panel: self.panel,
                first: self.first,
                last: self.last,
            }
            .check(app, scroll);
            self.check_gap(app);
            self
        }

        /// Measure the resting slot even if focus lifts the button face.
        pub(crate) fn check_action_gap(&self, app: &App, expected: f32) {
            check_frame(app, self.panel, self.name);
            let panel = app.world().get::<ComputedNode>(self.panel).unwrap();
            let scale = panel.inverse_scale_factor();
            let padding = panel.padding();
            for side in [padding.min_inset.x, padding.max_inset.x] {
                assert!(
                    (side - crate::ui_theme::DIALOG_INSET_PX / scale).abs() <= EDGE_TOLERANCE_PX,
                    "{}",
                    self.name
                );
            }
            let hit = app.world().get::<ChildOf>(self.actions).unwrap().parent();
            let gap = physical(app, hit).min.y - self.content_end(app, scale);
            assert!(
                (gap - expected / scale).abs() <= EDGE_TOLERANCE_PX,
                "{} gap={gap}",
                self.name
            );
        }

        /// A window with no body ends in its header row: the title plus the margin that keeps the row
        /// as tall as the controls beside it.
        fn content_end(&self, app: &App, scale: f32) -> f32 {
            let end = physical(app, self.content).max.y;
            let world = app.world();
            if world.get::<WindowHeader>(self.content).is_none() {
                return end;
            }
            let Val::Px(margin) = world.get::<Node>(self.content).unwrap().margin.bottom else {
                return end;
            };
            let row = physical(app, self.content).height() + margin / scale;
            assert!(
                row + EDGE_TOLERANCE_PX >= crate::ui_theme::ACTION_HEIGHT_PX / scale,
                "{} header row {row} is shorter than its controls",
                self.name
            );
            end + margin / scale
        }

        fn check_gap(&self, app: &App) {
            let panel = app.world().get::<ComputedNode>(self.panel).unwrap();
            let gap = physical(app, self.actions).min.y - physical(app, self.content).max.y;
            assert!(
                (0.0..=88.0 / panel.inverse_scale_factor()).contains(&gap),
                "{} gap={gap}",
                self.name
            );
        }
    }

    pub(crate) struct WindowInsets {
        inset: f32,
        name: &'static str,
        panel: Entity,
        first: Entity,
        last: Entity,
    }

    impl WindowInsets {
        // These windows close from the header. The lower edge belongs to
        // the viewport, even when its contents are taller than the window.
        pub(crate) fn header(app: &App, name: &'static str, panel: Entity, close: Entity) -> Self {
            Self::header_row(
                app,
                name,
                panel,
                face(app, close),
                crate::ui_theme::DIALOG_INSET_PX,
            )
        }

        pub(crate) fn header_row(
            app: &App,
            name: &'static str,
            panel: Entity,
            first: Entity,
            inset: f32,
        ) -> Self {
            check_frame(app, panel, name);
            Self {
                name,
                panel,
                inset,
                first,
                last: parts(app, panel)[1],
            }
        }

        pub(crate) fn check(&self, app: &mut App, scroll: &[Entity]) {
            let frame = physical(app, self.panel);
            let panel = app.world().get::<ComputedNode>(self.panel).unwrap();
            let border = panel.border();
            let top = first_edge(app, self.first) - frame.min.y - border.min_inset.y;
            for &column in scroll {
                app.world_mut().get_mut::<ScrollPosition>(column).unwrap().y = 100_000.;
            }
            if !scroll.is_empty() {
                app.update();
                app.update();
            }
            let bottom = physical(app, self.panel).max.y
                - border.max_inset.y
                - physical(app, self.last).max.y;
            let view = app
                .world()
                .get::<ComputedUiRenderTargetInfo>(self.panel)
                .unwrap();
            let scale = view.scale_factor();
            let inset = self.inset * scale;
            let report = format!(
                "{} {:?} @{scale} top={top} bottom={bottom} expected={inset}",
                self.name,
                view.physical_size()
            );
            println!("{report}");
            assert!(top >= 0. && bottom >= 0., "{report}");
            assert!((top - inset).abs() <= EDGE_TOLERANCE_PX, "{report}");
            assert!((bottom - inset).abs() <= EDGE_TOLERANCE_PX, "{report}");
            assert!((top - bottom).abs() <= EDGE_TOLERANCE_PX, "{report}");
        }
    }

    /// Bevy's UI layout with its render-side camera update, without a window or a GPU.
    pub(crate) fn add_ui_layout(app: &mut App) {
        app.add_plugins((
            WindowPlugin {
                primary_window: None,
                exit_condition: ExitCondition::DontExit,
                ..default()
            },
            CameraPlugin,
            ImagePlugin::default(),
            TextureAtlasPlugin,
            MeshPlugin,
            TextPlugin,
            UiPlugin,
            DefaultPickingPlugins,
        ))
        .init_resource::<ManualTextureViews>()
        .add_systems(
            PostUpdate,
            camera_system
                .in_set(CameraUpdateSystems)
                .before(AssetEventSystems)
                .before(update_frusta),
        );
    }

    /// A primary window of `SCREEN` pixels that the UI is shown on and the pointer moves over.
    pub(crate) fn open_the_screen(app: &mut App) -> Entity {
        let window = Window {
            resolution: WindowResolution::new(SCREEN.x, SCREEN.y).with_scale_factor_override(1.0),
            ..default()
        };
        let world = app.world_mut();
        world.spawn((Camera2d, IsDefaultUiCamera));
        world.spawn((window, PrimaryWindow)).id()
    }

    /// How long the asset server may take over one of the theme's fonts.
    const FONT_LOAD_LIMIT: Duration = Duration::from_secs(10);

    /// Reads the theme's fonts at once, so the layout does not wait for asset I/O. It first waits
    /// for the server's own loads of them: one that ended later would replace the font under the
    /// same id, and `bevy_text` gives a replacement no family alias, so text would lose its font.
    pub(crate) fn load_theme_fonts(app: &mut App) {
        load_theme_fonts_waiting(app, nap);
    }

    /// `load_theme_fonts`, calling `wait` between two looks at a font the server is still loading.
    fn load_theme_fonts_waiting(app: &mut App, mut wait: impl FnMut()) {
        let world = app.world_mut();
        let fonts = theme_fonts(world);
        for font in &fonts {
            finish_server_load(world, font, &mut wait);
        }
        for font in &fonts {
            insert_if_missing(world, font);
        }
    }

    fn nap() {
        thread::sleep(Duration::from_millis(1));
    }

    fn theme_fonts(world: &World) -> [Handle<Font>; 4] {
        let theme = world.resource::<UiTheme>();
        [
            UiFont::Heading,
            UiFont::Body,
            UiFont::BodyMedium,
            UiFont::Mono,
        ]
        .map(|role| match theme.font(role, TEXT_PX).font {
            FontSource::Handle(font) => font,
            _ => panic!("expected a bundled font for {role:?}"),
        })
    }

    /// Applies the server's finished loads until it is no longer loading `font`. No frame of the
    /// app passes, because tests count them.
    fn finish_server_load(world: &mut World, font: &Handle<Font>, wait: &mut impl FnMut()) {
        let deadline = Instant::now() + FONT_LOAD_LIMIT;
        loop {
            handle_internal_asset_events(world);
            if !world
                .resource::<AssetServer>()
                .load_state(font)
                .is_loading()
            {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "the asset server is still loading the font {:?}",
                font.path()
            );
            wait();
        }
    }

    fn insert_if_missing(world: &mut World, font: &Handle<Font>) {
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let path = assets.join(font.path().unwrap().path());
        world
            .resource_mut::<Assets<Font>>()
            .get_or_insert_with(font.id(), || Font::from_bytes(fs::read(&path).unwrap()))
            .unwrap();
    }

    pub(crate) fn queue_motion(app: &mut App, screen: Entity, position: Vec2) {
        app.world_mut()
            .write_message(WindowEvent::CursorMoved(CursorMoved {
                window: screen,
                position,
                delta: None,
            }));
    }

    pub(crate) fn point_at(app: &mut App, screen: Entity, position: Vec2) {
        queue_motion(app, screen, position);
        app.update();
    }

    pub(crate) fn queue_button(app: &mut App, screen: Entity, state: ButtonState) {
        let event = MouseButtonInput {
            button: MouseButton::Left,
            state,
            window: screen,
        };
        app.world_mut()
            .write_message(WindowEvent::MouseButtonInput(event));
        app.world_mut().write_message(event);
    }

    fn left_button(app: &mut App, screen: Entity, state: ButtonState) {
        queue_button(app, screen, state);
        app.update();
    }

    pub(crate) fn press_at(app: &mut App, screen: Entity, position: Vec2) {
        point_at(app, screen, position);
        left_button(app, screen, ButtonState::Pressed);
    }

    /// The last update shows the layout the release left.
    pub(crate) fn release(app: &mut App, screen: Entity) {
        left_button(app, screen, ButtonState::Released);
        app.update();
    }

    /// Picking turns the `WindowEvent` into a `PointerScroll`. The Table reads the raw wheel.
    pub(crate) fn wheel_at(
        app: &mut App,
        screen: Entity,
        position: Vec2,
        unit: MouseScrollUnit,
        y: f32,
    ) {
        point_at(app, screen, position);
        let wheel = MouseWheel {
            unit,
            x: 0.,
            y,
            window: screen,
            phase: TouchPhase::Moved,
        };
        app.world_mut().write_message(wheel);
        app.world_mut()
            .write_message(WindowEvent::MouseWheel(wheel));
        app.update();
    }

    pub(crate) fn drag(app: &mut App, screen: Entity, from: Vec2, by: Vec2) {
        press_at(app, screen, from);
        point_at(app, screen, from + by);
        release(app, screen);
    }

    pub(crate) fn rect_on_screen(app: &App, entity: Entity) -> Rect {
        let world = app.world();
        ui_rect(
            world.get::<ComputedNode>(entity).expect("a UI node"),
            world.get::<UiGlobalTransform>(entity).expect("a UI node"),
        )
    }

    /// Whether a text that reads `words` is shown and lies whole on a screen of `SCREEN`.
    pub(crate) fn is_on_the_screen(app: &mut App, words: &str) -> bool {
        !texts_on_the_screen(app, words).is_empty()
    }

    /// As `is_on_the_screen`, and `panel` covers no part of that text.
    pub(crate) fn is_seen_beside_or_over(app: &mut App, words: &str, panel: Entity) -> bool {
        texts_on_the_screen(app, words)
            .into_iter()
            .any(|text| !covers(app, panel, text))
    }

    fn texts_on_the_screen(app: &mut App, words: &str) -> Vec<Entity> {
        let world = app.world_mut();
        let mut texts = world.query::<(Entity, &Text, &InheritedVisibility)>();
        let mut shown: Vec<Entity> = texts
            .iter(world)
            .filter(|(_, text, seen)| text.0 == words && seen.get())
            .map(|(entity, ..)| entity)
            .collect();
        let screen = Rect::from_corners(Vec2::ZERO, SCREEN.as_vec2());
        shown.retain(|&text| {
            let words = rect_on_screen(app, text);
            !words.is_empty() && screen.contains(words.min) && screen.contains(words.max)
        });
        shown
    }

    /// Whether `panel` is drawn after `node`, which is no part of it, and over some of it.
    fn covers(app: &App, panel: Entity, node: Entity) -> bool {
        let drawn_at = |entity| app.world().get::<ComputedStackIndex>(entity).unwrap().0;
        let shared = rect_on_screen(app, panel).intersect(rect_on_screen(app, node));
        drawn_at(panel) > drawn_at(node) && !shared.is_empty()
    }

    pub(crate) fn window_named(app: &mut App, name: &str) -> Entity {
        let world = app.world_mut();
        world
            .query::<(Entity, &Draggable)>()
            .iter(world)
            .find_map(|(entity, window)| (window.0 == name).then_some(entity))
            .unwrap_or_else(|| panic!("no window is named {name}"))
    }

    /// The one header of `window`, which takes the pointer.
    pub(crate) fn header_of(app: &mut App, window: Entity) -> Entity {
        let world = app.world_mut();
        let mut headers = world.query_filtered::<(Entity, &Pickable), With<WindowHeader>>();
        let mut parents = world.query::<&ChildOf>();
        let parents = parents.query(world);
        let found: Vec<(Entity, Pickable)> = headers
            .iter(world)
            .filter(|&(header, _)| {
                iter::once(header)
                    .chain(parents.iter_ancestors(header))
                    .any(|entity| entity == window)
            })
            .map(|(header, pickable)| (header, *pickable))
            .collect();
        let [(header, pickable)] = found[..] else {
            panic!("expected one header, found {}", found.len());
        };
        assert_eq!(pickable, Pickable::default());
        header
    }

    /// A window held by the left button, as a drag in progress leaves it.
    pub(crate) fn hold_a_window(app: &mut App) {
        mouse(app, MouseButton::Left, ButtonState::Pressed);
        let window = app.world_mut().spawn((Draggable("held"), Dragged)).id();
        app.world_mut().resource_mut::<WindowPlaces>().grab =
            Some((window, Vec2::ZERO, Vec2::ZERO));
    }

    mod tests {
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        };

        use bevy::{
            asset::io::{
                AssetReader, AssetReaderError, AssetSourceBuilder, AssetSourceId, PathStream,
                Reader, file::FileAssetReader,
            },
            tasks::futures_lite::future::yield_now,
        };

        use super::*;
        use crate::{
            tests::{Scratch, base_app_on},
            ui_theme::add_ui_theme,
        };

        const GATE_LIMIT: Duration = Duration::from_secs(10);

        /// The game's asset files, none of which is read before `open` is set.
        struct GatedFiles {
            files: FileAssetReader,
            open: Arc<AtomicBool>,
        }

        impl GatedFiles {
            async fn pass_the_gate(&self) {
                let deadline = Instant::now() + GATE_LIMIT;
                while !self.open.load(Ordering::Acquire) && Instant::now() < deadline {
                    // Waits without holding the pool thread that other loads run on.
                    yield_now().await;
                }
            }
        }

        impl AssetReader for GatedFiles {
            async fn read<'a>(
                &'a self,
                path: &'a Path,
            ) -> Result<impl Reader + 'a, AssetReaderError> {
                self.pass_the_gate().await;
                self.files.read(path).await
            }

            async fn read_meta<'a>(
                &'a self,
                path: &'a Path,
            ) -> Result<impl Reader + 'a, AssetReaderError> {
                self.pass_the_gate().await;
                self.files.read_meta(path).await
            }

            async fn read_directory<'a>(
                &'a self,
                path: &'a Path,
            ) -> Result<Box<PathStream>, AssetReaderError> {
                self.files.read_directory(path).await
            }

            async fn is_directory<'a>(&'a self, path: &'a Path) -> Result<bool, AssetReaderError> {
                self.files.is_directory(path).await
            }
        }

        /// The themed UI one frame in: its server has been asked for the fonts and reads them
        /// once `open` is set.
        fn themed_app(scratch: &Scratch, open: &Arc<AtomicBool>) -> App {
            let open = open.clone();
            let mut app = App::new();
            app.register_asset_source(
                AssetSourceId::Default,
                AssetSourceBuilder::new(move || {
                    Box::new(GatedFiles {
                        files: FileAssetReader::new(AssetPlugin::default().file_path),
                        open: open.clone(),
                    })
                }),
            );
            let mut app = base_app_on(app, scratch, &[]);
            add_ui_layout(&mut app);
            add_ui_theme(&mut app);
            open_the_screen(&mut app);
            app.update();
            app
        }

        /// The size of a line in a theme font that is written after the server's loads have ended.
        fn size_of_a_new_line(app: &mut App) -> Vec2 {
            for font in theme_fonts(app.world()) {
                finish_server_load(app.world_mut(), &font, &mut nap);
            }
            app.update();
            let font = app.world().resource::<UiTheme>().font(UiFont::Body, 24.);
            let line = app
                .world_mut()
                .spawn((Text::new("Say your piece at the Weighing"), font))
                .id();
            app.update();
            app.update();
            app.world().get::<ComputedNode>(line).unwrap().size()
        }

        #[test]
        fn fonts_the_asset_server_delivers_late_do_not_change_the_layout() {
            let scratch = Scratch::new("fonts-on-time");
            let mut on_time = themed_app(&scratch, &Arc::new(AtomicBool::new(true)));
            let expected = size_of_a_new_line(&mut on_time);
            assert!(expected.x > 0., "{expected}");

            let scratch = Scratch::new("fonts-late");
            let open = Arc::new(AtomicBool::new(false));
            let mut late = themed_app(&scratch, &open);
            load_theme_fonts_waiting(&mut late, || {
                open.store(true, Ordering::Release);
                nap();
            });
            // A helper that did not wait comes here with the gate shut: its fonts are registered
            // now, and the server's replace them later.
            late.update();
            open.store(true, Ordering::Release);

            assert_eq!(size_of_a_new_line(&mut late), expected);
        }
    }
}

#[cfg(test)]
mod tests {
    use bevy::{
        camera::{CameraProjection, RenderTargetInfo, Viewport},
        ecs::system::SystemId,
        input::ButtonState::{Pressed as Down, Released as Up},
        input_focus::tab_navigation::TabIndex,
        text::FontSize,
        ui_widgets::{Activate, ButtonPlugin},
        window::WindowResized,
    };

    use super::ui_fixtures::{
        SCREEN, add_ui_layout, drag, open_the_screen, point_at, press_at, queue_button,
        queue_motion, rect_on_screen, release,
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
                TopRight => assert_eq!((node.right, node.top), (margin, Val::Px(25.0))),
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
                        assert_eq!(node.bottom, margin);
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
    fn shared_styles_wrap_and_action_layouts_keep_their_spacing() {
        use TextStyle::*;
        use bevy::text::LineHeight::{Px, RelativeToFont};

        let scratch = Scratch::new("shared-styles");
        let mut app = base_app(&scratch, &[]);
        add_ui_layout(&mut app);
        add_ui_theme(&mut app);
        open_the_screen(&mut app);
        app.update();
        ui_fixtures::load_theme_fonts(&mut app);

        let primary = UiTheme::PRIMARY_TEXT;
        let secondary = UiTheme::SECONDARY_TEXT;
        let normal = RelativeToFont(1.2);
        for (style, role, size, line, height, ink) in [
            (WindowTitle, UiFont::Heading, 24., Px(30.), 30., primary),
            (CardTitle, UiFont::Heading, 17., normal, 21., primary),
            (Body, UiFont::Body, 13., Px(19.), 19., secondary),
            (Note, UiFont::Body, 12., Px(18.), 18., secondary),
            (Figure, UiFont::Mono, 13., normal, 16., UiTheme::ACCENT),
            (Section, UiFont::Body, 12., normal, 15., secondary),
        ] {
            let parent = app
                .world_mut()
                .spawn(Node {
                    width: px(571),
                    align_items: AlignItems::Start,
                    ..default()
                })
                .id();
            let text = app
                .world_mut()
                .resource_scope(|world, theme: Mut<UiTheme>| {
                    world
                        .spawn((
                            styled_text(&theme, "Sun Sun Sun Sun", style),
                            ChildOf(parent),
                        ))
                        .id()
                });
            settle(&mut app);
            let world = app.world();
            let expected = world.resource::<UiTheme>().font(role, size);
            let font = world.get::<TextFont>(text).unwrap();
            assert_eq!(font.font, expected.font);
            assert_eq!(font.font_size, expected.font_size);
            assert_eq!(world.get::<TextColor>(text).unwrap().0, ink);
            assert_eq!(*world.get::<LineHeight>(text).unwrap(), line);
            if style == Section {
                assert_eq!(world.get::<Text>(text).unwrap().0, "SUN SUN SUN SUN");
                assert_eq!(
                    *world.get::<LetterSpacing>(text).unwrap(),
                    LetterSpacing::Px(0.96)
                );
            }
            assert_eq!(rect_on_screen(&app, parent).width(), 571.);
            assert_eq!(rect_on_screen(&app, text).height(), height, "{style:?}");

            let mut node = app.world_mut().get_mut::<Node>(parent).unwrap();
            node.width = px(60);
            node.flex_direction = FlexDirection::Column;
            settle(&mut app);
            let narrow = rect_on_screen(&app, text);
            assert_eq!(rect_on_screen(&app, parent).width(), 60.);
            assert!(
                narrow.width() > 20. && narrow.width() <= 60.,
                "{style:?} {narrow:?}"
            );
            assert!(
                narrow.height() > height && narrow.height() <= 4. * height,
                "{style:?} {narrow:?}"
            );
        }

        let child = || Node {
            width: px(20),
            height: px(20),
            ..default()
        };
        for (layout, axis) in [(action_row(), 0), (action_column(), 1)] {
            let card = app
                .world_mut()
                .spawn((card_at(layout), children![child(), child()]))
                .id();
            settle(&mut app);
            let parts = app.world().get::<Children>(card).unwrap();
            let first = rect_on_screen(&app, parts[0]);
            let second = rect_on_screen(&app, parts[1]);
            assert_eq!(second.min[axis] - first.max[axis], 12.);
            let inset = first.min - rect_on_screen(&app, card).min;
            assert_eq!(inset, Vec2::splat(16. + crate::ui_theme::SURFACE_BORDER_PX));
        }
    }

    #[test]
    fn news_title_and_badge_wrap_only_when_space_runs_out() {
        use crate::ui_theme::{DIALOG_TITLE_LINE_PX, DIALOG_TITLE_PX};
        use bevy::text::LineHeight;

        let scratch = Scratch::new("wrapped-labels");
        let mut app = base_app(&scratch, &[]);
        add_ui_layout(&mut app);
        add_ui_theme(&mut app);
        open_the_screen(&mut app);
        app.update();
        ui_fixtures::load_theme_fonts(&mut app);
        let parent = app
            .world_mut()
            .resource_scope(|world, theme: Mut<UiTheme>| {
                world
                    .spawn((
                        Node {
                            width: px(571),
                            flex_wrap: FlexWrap::Wrap,
                            align_items: AlignItems::Center,
                            column_gap: px(12),
                            ..default()
                        },
                        children![
                            (
                                wrapped_label(
                                    &theme,
                                    "News from the fields",
                                    DIALOG_TITLE_PX,
                                    UiFont::Heading,
                                    UiTheme::PRIMARY_TEXT
                                ),
                                LineHeight::Px(DIALOG_TITLE_LINE_PX),
                            ),
                            badge(
                                &theme,
                                "In the news. Not reviewed by the Aetherfall team.",
                                BadgeFill::Slate
                            ),
                        ],
                    ))
                    .id()
            });
        let parts = app.world().get::<Children>(parent).unwrap();
        let (title, face) = (parts[0], parts[1]);
        let disclaimer = app.world().get::<Children>(face).unwrap()[0];
        for (direction, alignment) in [
            (FlexDirection::Row, AlignItems::Center),
            (FlexDirection::Column, AlignItems::Stretch),
            (FlexDirection::Column, AlignItems::Start),
        ] {
            for width in [571.0, 60.0] {
                let mut node = app.world_mut().get_mut::<Node>(parent).unwrap();
                node.flex_direction = direction;
                node.align_items = alignment;
                node.width = px(width);
                settle(&mut app);
                let bounds = rect_on_screen(&app, parent);
                let badge = rect_on_screen(&app, face);
                assert_eq!(bounds.width(), width);
                if direction == FlexDirection::Row && width == 571.0 {
                    assert_eq!(bounds.height(), 30.0);
                }
                assert!(bounds.contains(badge.min) && bounds.contains(badge.max));
                for (entity, container, line) in [(title, bounds, 30.0), (disclaimer, badge, 15.0)]
                {
                    let text = rect_on_screen(&app, entity);
                    assert!(
                        container.contains(text.min) && container.contains(text.max),
                        "{text:?} outside {container:?}"
                    );
                    if width == 571.0 {
                        assert!(text.width() > 200.0, "{text:?}");
                        assert_eq!(text.height(), line);
                    } else {
                        assert!(text.width() > 0.0 && text.height() > line, "{text:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn badges_keep_the_chip_surface_and_readable_medium_text() {
        let theme = theme("widget-badge");
        let mut world = World::new();
        let mut chip = Node::default();
        let paint = Elevation::Chip.components(&mut chip);
        for fill in [
            BadgeFill::Slate,
            BadgeFill::Tint(UiTheme::PEOPLE),
            BadgeFill::Tint(UiTheme::SCIENCE),
            BadgeFill::Tint(UiTheme::HORIZON),
            BadgeFill::Tint(UiTheme::PLANET),
        ] {
            let face = world.spawn(badge(&theme, "Badge", fill));
            let node = face.get::<Node>().unwrap();
            assert_eq!(node.border, chip.border);
            assert_eq!(node.border_radius, BorderRadius::all(px(7)));
            assert_eq!(node.padding, CHIP_PADDING);
            assert_eq!(face.get::<BoxShadow>(), Some(&paint.shadow));
            assert_eq!(face.get::<BorderGradient>(), Some(&paint.border));
            let gradient = face.get::<BackgroundGradient>().unwrap();
            let background = face.get::<BackgroundColor>().unwrap().0;
            let label = face.get::<Children>().unwrap()[0];
            let [Gradient::Linear(linear)] = gradient.0.as_slice() else {
                panic!("expected a linear badge gradient")
            };
            let ink = match fill {
                BadgeFill::Slate => {
                    assert_eq!(background, UiTheme::PANEL_BG);
                    assert_eq!(gradient, &paint.fill);
                    UiTheme::PRIMARY_TEXT
                }
                BadgeFill::Tint(colour) => {
                    assert_eq!(background, colour);
                    let [top, bottom] = linear.stops.as_slice() else {
                        panic!("expected two stops")
                    };
                    assert_eq!(bottom.color, colour);
                    assert!(top.color.to_linear().luminance() > colour.to_linear().luminance());
                    UiTheme::ON_ACCENT
                }
            };
            for stop in &linear.stops {
                let a = stop.color.to_linear().luminance();
                let b = ink.to_linear().luminance();
                assert!((a.max(b) + 0.05) / (a.min(b) + 0.05) >= 4.5);
            }
            let font = world.get::<TextFont>(label).unwrap();
            assert_eq!(font.font_size, FontSize::Px(12.0));
            assert_eq!(font.font, theme.font(UiFont::BodyMedium, 12.0).font);
            assert_eq!(world.get::<TextColor>(label).unwrap().0, ink);
        }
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

    const BOX_PX: Vec2 = Vec2::new(200.0, 120.0);
    /// The bottom of a box window's header, inside its 1 px border.
    const BOX_HEADER_BOTTOM_PX: f32 = 21.0;
    /// A point on a box window's header, from the window's corner.
    const ON_THE_HEADER: Vec2 = Vec2::new(100.0, 11.0);

    fn windows_app(test: &str) -> (App, Entity) {
        let scratch = Scratch::new(test);
        let mut app = base_app(&scratch, &[]);
        add_ui_layout(&mut app);
        app.add_plugins(ButtonPlugin);
        add_widgets(&mut app);
        let screen = open_the_screen(&mut app);
        (app, screen)
    }

    fn box_window(corner: Vec2) -> impl Bundle {
        panel_at(Node {
            position_type: PositionType::Absolute,
            left: px(corner.x),
            top: px(corner.y),
            width: px(BOX_PX.x),
            height: px(BOX_PX.y),
            flex_direction: FlexDirection::Column,
            ..default()
        })
    }

    fn box_header() -> Node {
        Node {
            height: px(BOX_HEADER_BOTTOM_PX - 1.0),
            ..default()
        }
    }

    fn spawn_window(app: &mut App, name: &'static str, corner: Vec2, layer: ZIndex) -> Entity {
        let window = (
            box_window(corner),
            Draggable(name),
            layer,
            children![(WindowHeader, box_header())],
        );
        app.world_mut().spawn(window).id()
    }

    fn settle(app: &mut App) {
        app.update();
        app.update();
    }

    fn corner_of(app: &App, window: Entity) -> Vec2 {
        rect_on_screen(app, window).min
    }

    fn queue_grab(app: &mut App, screen: Entity, start: Vec2, end: Vec2) {
        queue_motion(app, screen, start);
        queue_button(app, screen, Down);
        queue_motion(app, screen, end);
    }

    #[test]
    fn dragging_the_purse_keeps_its_side_buttons_below_the_readout() {
        let scratch = Scratch::new("frame-rate-purse");
        let (mut app, screen) = crate::frame_rate::tests::home_with_readout(&scratch);
        crate::tests::tap(&mut app, KeyCode::Enter);
        let purse = ui_fixtures::window_named(&mut app, "aether");
        let header = ui_fixtures::header_of(&mut app, purse);
        let start = rect_on_screen(&app, header).center();
        let face = rect_on_screen(&app, purse);
        let delta = Vec2::new(1160.0 - face.max.x, -face.min.y);
        drag(&mut app, screen, start, delta);

        let moved = rect_on_screen(&app, purse);
        assert_eq!(moved.max.x, 1160.0);
        assert_eq!(moved.min.y, crate::frame_rate::BELOW_READOUT_PX);
    }

    #[test]
    fn an_ordinary_header_press_takes_focus_and_keeps_the_pointer_over_bare_table() {
        use bevy::input_focus::{InputFocusPlugin, pointer_focus::PointerFocusPlugin};
        use gt_hud::{HudPlugin, WorldInput};

        let (mut app, screen) = windows_app("window-ownership");
        app.add_plugins((HudPlugin, InputFocusPlugin, PointerFocusPlugin));
        let corner = Vec2::splat(200.0);
        let window = spawn_window(&mut app, "box", corner, ZIndex(0));
        settle(&mut app);
        let header = ui_fixtures::header_of(&mut app, window);
        app.world_mut().entity_mut(header).insert(TabIndex(0));
        point_at(&mut app, screen, Vec2::new(700.0, 400.0));
        assert!(app.world().resource::<WorldInput>().pointer);
        let start = corner + ON_THE_HEADER;
        press_at(&mut app, screen, start);
        assert_eq!(app.world().resource::<InputFocus>().get(), Some(header));
        for at in [Vec2::new(700.0, 400.0), Vec2::new(350.0, 550.0)] {
            point_at(&mut app, screen, at);
            assert!(!app.world().resource::<WorldInput>().pointer);
        }
        release(&mut app, screen);
    }

    #[test]
    fn motion_within_the_same_header_keeps_the_press_in_picking() {
        use bevy::picking::events::PointerState;

        let (mut app, screen) = windows_app("window-same-header");
        let corner = Vec2::splat(200.0);
        let window = spawn_window(&mut app, "box", corner, ZIndex(0));
        settle(&mut app);
        let header = ui_fixtures::header_of(&mut app, window);
        let start = corner + ON_THE_HEADER;
        queue_grab(&mut app, screen, start, start + Vec2::X * 20.0);
        app.update();
        let state = app
            .world()
            .resource::<PointerState>()
            .get(PointerId::Mouse, PointerButton::Primary)
            .unwrap();
        assert!(state.pressing.contains_key(&header));
        assert!(state.dragging.contains_key(&header));
        release(&mut app, screen);
    }

    #[test]
    fn a_window_release_clears_a_previous_buttons_lost_release() {
        use bevy::picking::events::PointerState;

        for long_frame in [false, true] {
            let (mut app, screen) = windows_app("window-stale-button");
            let corner = Vec2::splat(200.0);
            let window = spawn_window(&mut app, "box", corner, ZIndex(0));
            let button = app
                .world_mut()
                .spawn((
                    Button,
                    Node {
                        position_type: PositionType::Absolute,
                        left: px(600),
                        top: px(300),
                        width: px(100),
                        height: px(50),
                        ..default()
                    },
                ))
                .id();
            settle(&mut app);
            let centre = rect_on_screen(&app, button).center();
            press_at(&mut app, screen, centre);
            let start = corner + ON_THE_HEADER;
            point_at(&mut app, screen, start);
            assert!(app.world().get::<Pressed>(button).is_some());
            let primary = app
                .world()
                .resource::<PointerState>()
                .get(PointerId::Mouse, PointerButton::Primary)
                .unwrap();
            assert!(primary.dragging.contains_key(&button));

            queue_button(&mut app, screen, Down);
            if !long_frame {
                app.update();
            }
            point_at(&mut app, screen, start + Vec2::Y * 90.0);
            assert!(app.world().get::<Dragged>(window).is_some());
            release(&mut app, screen);
            let state = app
                .world()
                .resource::<PointerState>()
                .get(PointerId::Mouse, PointerButton::Primary)
                .unwrap();
            assert!(state.pressing.is_empty());
            assert!(state.dragging.is_empty());
            assert!(state.dragging_over.is_empty());
            assert!(app.world().get::<Pressed>(button).is_none());
            assert!(app.world().get::<Dragged>(window).is_none());
        }
    }

    #[test]
    fn two_drags_in_one_frame_leave_both_windows_at_release() {
        let (mut app, screen) = windows_app("window-two-drags");
        let a = Vec2::splat(200.0);
        let b = Vec2::new(700.0, 200.0);
        let first = spawn_window(&mut app, "first", a, ZIndex(0));
        let second = spawn_window(&mut app, "second", b, ZIndex(0));
        settle(&mut app);
        let by = Vec2::new(50.0, 130.0);
        for start in [a + ON_THE_HEADER, b + ON_THE_HEADER] {
            queue_grab(&mut app, screen, start, start + by);
            queue_button(&mut app, screen, Up);
        }
        app.update();
        assert_eq!(corner_of(&app, first), a + by);
        assert_eq!(corner_of(&app, second), b + by);
        assert!(app.world().get::<Dragged>(first).is_none());
        assert!(app.world().get::<Dragged>(second).is_none());
    }

    #[test]
    fn the_first_frame_can_end_beyond_the_header_at_either_scale() {
        for scale in [1.0, 1.5] {
            let (mut app, screen) = windows_app("window-long-frame");
            app.world_mut().resource_mut::<UiScale>().0 = scale;
            let corner = Vec2::new(200.0, 100.0);
            let window = spawn_window(&mut app, "box", corner, ZIndex(0));
            settle(&mut app);
            let start = (corner + ON_THE_HEADER) * scale;
            let by = Vec2::new(90.0, 60.0);
            queue_grab(&mut app, screen, start, start + by);
            app.update();
            assert!(app.world().get::<Dragged>(window).is_some());
            assert_eq!(corner_of(&app, window), corner + by / scale);
            point_at(&mut app, screen, start + by * 2.0);
            release(&mut app, screen);
            assert_eq!(corner_of(&app, window), corner + by * 2.0 / scale);
        }
    }

    #[test]
    fn a_whole_drag_in_one_frame_stops_at_release_even_under_an_ignored_overlay() {
        let (mut app, screen) = windows_app("window-release");
        let corner = Vec2::splat(200.0);
        let window = spawn_window(&mut app, "box", corner, ZIndex(0));
        app.world_mut()
            .spawn((box_window(corner), GlobalZIndex(MODAL_LAYER)));
        settle(&mut app);
        let start = corner + ON_THE_HEADER;
        let by = Vec2::new(250.0, 70.0);
        queue_grab(&mut app, screen, start, start + by);
        queue_button(&mut app, screen, Up);
        queue_motion(&mut app, screen, Vec2::splat(30.0));
        app.update();
        assert_eq!(corner_of(&app, window), corner + by);
        assert!(app.world().get::<Dragged>(window).is_none());
    }

    #[test]
    fn physical_button_up_frees_the_window_without_a_pointer_release() {
        let (mut app, screen) = windows_app("window-lost-release");
        let corner = Vec2::splat(200.0);
        let window = spawn_window(&mut app, "box", corner, ZIndex(0));
        settle(&mut app);
        let start = corner + ON_THE_HEADER;
        press_at(&mut app, screen, start);
        assert_eq!(app.world().resource::<WindowPlaces>().turns, 0);
        point_at(&mut app, screen, start + Vec2::Y * 60.0);
        assert!(app.world().get::<Dragged>(window).is_some());
        app.world_mut()
            .write_message(bevy::input::mouse::MouseButtonInput {
                button: MouseButton::Left,
                state: Up,
                window: screen,
            });
        app.update();
        assert!(app.world().get::<Dragged>(window).is_none());
    }

    #[test]
    fn a_dialog_blocks_the_header_even_when_the_frame_ends_outside_it() {
        let (mut app, screen) = windows_app("window-dialog");
        let corner = Vec2::splat(200.0);
        let window = spawn_window(&mut app, "box", corner, ZIndex(0));
        app.world_mut().spawn((
            dialog_at(Node {
                position_type: PositionType::Absolute,
                left: px(corner.x),
                top: px(corner.y),
                width: px(200),
                height: px(100),
                ..default()
            }),
            GlobalZIndex(MODAL_LAYER),
        ));
        settle(&mut app);
        queue_grab(&mut app, screen, corner + ON_THE_HEADER, Vec2::splat(500.0));
        app.update();
        assert!(app.world().get::<Dragged>(window).is_none());
        assert_eq!(corner_of(&app, window), corner);
    }

    #[test]
    fn the_button_at_the_end_of_the_frame_gets_neither_press_nor_activation() {
        let (mut app, screen) = windows_app("window-button");
        let corner = Vec2::splat(200.0);
        let window = spawn_window(&mut app, "box", corner, ZIndex(0));
        let button = app
            .world_mut()
            .spawn((
                Button,
                Node {
                    position_type: PositionType::Absolute,
                    left: px(600),
                    top: px(300),
                    width: px(100),
                    height: px(50),
                    ..default()
                },
            ))
            .observe(|_: On<PointerPress>| panic!("button stole the press"))
            .observe(|_: On<Activate>| panic!("button activated"))
            .id();
        settle(&mut app);
        let end = rect_on_screen(&app, button).center();
        queue_grab(&mut app, screen, corner + ON_THE_HEADER, end);
        app.update();
        assert!(app.world().get::<Dragged>(window).is_some());
        release(&mut app, screen);
        assert_eq!(corner_of(&app, window), end - ON_THE_HEADER);
    }

    #[test]
    fn home_ignores_a_grab_over_a_hall_then_accepts_the_next_press() {
        use crate::home::{driver::HomeLook, layout::Place, live_home_app};
        use af_home::ids::BenchId;

        #[derive(Resource, Default)]
        struct CameraUpdates(u32);

        let scratch = Scratch::new("window-table");
        let mut app = live_home_app(&scratch, |app| {
            add_ui_layout(app);
            app.add_plugins(ButtonPlugin);
            open_the_screen(app);
        });
        app.init_resource::<CameraUpdates>().add_systems(
            Update,
            (|mut count: ResMut<CameraUpdates>| count.0 += 1).run_if(no_window_is_dragged),
        );
        let world = app.world_mut();
        let screen = world
            .query_filtered::<Entity, With<bevy::window::PrimaryWindow>>()
            .single(world)
            .unwrap();
        let corner = Vec2::splat(200.0);
        let hidden = spawn_window(&mut app, "hidden", corner, ZIndex(0));
        app.world_mut()
            .entity_mut(hidden)
            .insert(DespawnOnExit(AppState::Home));
        settle(&mut app);
        crate::tests::tap(&mut app, KeyCode::F1);
        assert_eq!(
            app.world().get::<Visibility>(hidden),
            Some(&Visibility::Hidden)
        );
        let start = corner + ON_THE_HEADER;
        queue_grab(&mut app, screen, start, start + Vec2::Y * 60.0);
        app.update();
        assert!(app.world().get::<Dragged>(hidden).is_none());
        release(&mut app, screen);

        // Only this unscoped test window remains visible over the Table.
        let window = spawn_window(&mut app, "box", corner, ZIndex(0));
        settle(&mut app);
        let world = app.world_mut();
        let mut cameras = world.query_filtered::<(&Camera, &GlobalTransform), With<Camera3d>>();
        let (camera, eye) = cameras.single(world).unwrap();
        let table = &world.resource::<HomeLook>().table;
        let [x, z] = table.place_box(Place::BenchHall(BenchId(0))).centre_m;
        let hall = camera
            .world_to_viewport(
                eye,
                Vec3::new(x as f32, table.deck.top_alt_m as f32, z as f32),
            )
            .unwrap()
            .round();
        let selected = |app: &mut App| {
            let world = app.world_mut();
            world
                .query::<&Draggable>()
                .iter(world)
                .any(|window| window.0 == "selection")
        };
        app.world_mut()
            .get_mut::<Window>(screen)
            .unwrap()
            .set_cursor_position(Some(hall));
        let before = app.world().resource::<CameraUpdates>().0;
        queue_grab(&mut app, screen, start, hall);
        app.update();
        assert_eq!(app.world().resource::<CameraUpdates>().0, before);
        assert!(app.world().get::<Dragged>(window).is_some());
        release(&mut app, screen);
        assert!(!selected(&mut app));
        app.world_mut().despawn(window);
        let window = spawn_window(&mut app, "second", corner, ZIndex(0));
        settle(&mut app);

        let before = app.world().resource::<CameraUpdates>().0;
        queue_grab(&mut app, screen, start, hall);
        queue_button(&mut app, screen, Up);
        app.update();
        assert_eq!(app.world().resource::<CameraUpdates>().0, before);
        assert!(!selected(&mut app));
        assert_eq!(corner_of(&app, window), hall - ON_THE_HEADER);
        app.world_mut().despawn(window);
        queue_button(&mut app, screen, Down);
        app.update();
        assert_eq!(app.world().resource::<CameraUpdates>().0, before + 1);
        release(&mut app, screen);
        assert!(selected(&mut app));
    }

    #[test]
    fn a_window_follows_the_pointer_by_its_header() {
        let (mut app, screen) = windows_app("window-drag");
        let corner = Vec2::new(300.0, 200.0);
        let window = spawn_window(&mut app, "box", corner, ZIndex(0));
        settle(&mut app);
        assert_eq!(corner_of(&app, window), corner);

        let by = Vec2::new(120.0, -70.0);
        drag(&mut app, screen, corner + ON_THE_HEADER, by);
        assert_eq!(corner_of(&app, window), corner + by);
        assert_eq!(rect_on_screen(&app, window).size(), BOX_PX);

        let body = corner + by + Vec2::new(100.0, 80.0);
        drag(&mut app, screen, body, Vec2::splat(50.0));
        assert_eq!(corner_of(&app, window), corner + by, "the body has no hold");
    }

    #[test]
    fn a_press_on_a_header_without_movement_moves_nothing() {
        let (mut app, screen) = windows_app("window-click");
        let corner = Vec2::new(300.0, 200.0);
        let window = spawn_window(&mut app, "box", corner, ZIndex(0));
        settle(&mut app);
        press_at(&mut app, screen, corner + ON_THE_HEADER);
        assert!(app.world().get::<Dragged>(window).is_none());
        assert!(
            app.world_mut()
                .run_system_once(no_window_is_dragged)
                .unwrap()
        );
        release(&mut app, screen);
        assert_eq!(app.world().get::<ZIndex>(window), Some(&ZIndex(0)));
        assert_eq!(app.world().resource::<WindowPlaces>().turns, 0);
        assert_eq!(corner_of(&app, window), corner);
        assert!(app.world().resource::<WindowPlaces>().corners.is_empty());
    }

    #[test]
    fn a_dragged_window_keeps_its_header_on_the_screen_after_a_resize_too() {
        let (mut app, screen) = windows_app("window-clamp");
        let corner = Vec2::new(300.0, 200.0);
        let window = spawn_window(&mut app, "box", corner, ZIndex(0));
        settle(&mut app);

        drag(
            &mut app,
            screen,
            corner + ON_THE_HEADER,
            Vec2::splat(5_000.0),
        );
        let header = Vec2::new(BOX_PX.x, BOX_HEADER_BOTTOM_PX);
        let lowest = SCREEN.as_vec2() - header;
        assert_eq!(corner_of(&app, window), lowest);

        let (width, height) = (800.0, 600.0);
        app.world_mut()
            .get_mut::<Window>(screen)
            .unwrap()
            .resolution
            .set(width, height);
        app.world_mut().write_message(WindowResized {
            window: screen,
            width,
            height,
        });
        settle(&mut app);
        let lowest = Vec2::new(width, height) - header;
        assert_eq!(corner_of(&app, window), lowest);

        drag(
            &mut app,
            screen,
            lowest + ON_THE_HEADER,
            Vec2::splat(-5_000.0),
        );
        assert_eq!(corner_of(&app, window), Vec2::ZERO);
    }

    #[test]
    fn the_topmost_of_two_windows_takes_the_drag() {
        let (mut app, screen) = windows_app("window-topmost");
        let (low_corner, high_corner) = (Vec2::new(100.0, 100.0), Vec2::new(150.0, 100.0));
        let low = spawn_window(&mut app, "low", low_corner, ZIndex(0));
        let high = spawn_window(&mut app, "high", high_corner, ZIndex(1));
        settle(&mut app);
        let on_both_headers = Vec2::new(250.0, 111.0);

        drag(&mut app, screen, on_both_headers, Vec2::new(0.0, 60.0));
        assert_eq!(corner_of(&app, low), low_corner);
        assert_eq!(corner_of(&app, high), high_corner + Vec2::new(0.0, 60.0));
    }

    #[test]
    fn a_dragged_window_rises_above_the_others() {
        let (mut app, screen) = windows_app("window-rises");
        let (low_corner, high_corner) = (Vec2::new(100.0, 100.0), Vec2::new(150.0, 100.0));
        let low = spawn_window(&mut app, "low", low_corner, ZIndex(0));
        let high = spawn_window(&mut app, "high", high_corner, ZIndex(0));
        app.world_mut().entity_mut(high).insert(GlobalZIndex(5));
        settle(&mut app);

        // The low window's header shows left of the high one.
        drag(
            &mut app,
            screen,
            Vec2::new(120.0, 111.0),
            Vec2::new(30.0, 0.0),
        );
        assert_eq!(corner_of(&app, low), Vec2::new(130.0, 100.0));

        let on_both_headers = Vec2::new(250.0, 111.0);
        drag(&mut app, screen, on_both_headers, Vec2::new(0.0, 60.0));
        assert_eq!(corner_of(&app, low), Vec2::new(130.0, 160.0));
        assert_eq!(corner_of(&app, high), high_corner);
    }

    #[test]
    fn a_window_without_a_header_stays_put() {
        let (mut app, screen) = windows_app("window-modal");
        let corner = Vec2::new(300.0, 200.0);
        let modal = (
            box_window(corner),
            children![(box_header(), Pickable::default())],
        );
        let modal = app.world_mut().spawn(modal).id();
        settle(&mut app);
        drag(&mut app, screen, corner + ON_THE_HEADER, Vec2::splat(50.0));
        assert_eq!(corner_of(&app, modal), corner);
    }

    #[test]
    fn a_button_in_a_header_closes_its_window_and_starts_no_drag() {
        #[derive(Component)]
        struct Close;

        let (mut app, screen) = windows_app("window-close");
        let corner = Vec2::new(300.0, 200.0);
        let close = Node {
            width: px(50),
            height: px(20),
            ..default()
        };
        let window = (
            box_window(corner),
            Draggable("box"),
            children![(
                WindowHeader,
                box_header(),
                children![(Close, Button, close)],
            )],
        );
        let window = app.world_mut().spawn(window).id();
        app.add_observer(
            move |press: On<Activate>, closes: Query<(), With<Close>>, mut commands: Commands| {
                assert!(closes.contains(press.entity));
                commands.entity(window).despawn();
            },
        );
        settle(&mut app);

        let on_close = corner + Vec2::new(25.0, 11.0);
        press_at(&mut app, screen, on_close);
        point_at(&mut app, screen, on_close + Vec2::new(10.0, 0.0));
        assert_eq!(corner_of(&app, window), corner);
        assert!(app.world().get::<Dragged>(window).is_none());
        release(&mut app, screen);
        assert!(
            app.world().get_entity(window).is_err(),
            "Close still closes"
        );
    }

    #[test]
    fn a_pinned_window_holds_its_corner_until_it_is_let_go_or_moved() {
        let (mut app, screen) = windows_app("window-pinned");
        let corner = Vec2::new(300.0, 200.0);
        let pinned_at = Vec2::new(100.0, 50.0);
        let window = spawn_window(&mut app, "box", corner, ZIndex(0));
        settle(&mut app);

        app.world_mut()
            .resource_mut::<WindowPlaces>()
            .pin(Draggable("box"), pinned_at);
        settle(&mut app);
        assert_eq!(corner_of(&app, window), pinned_at);

        let by = Vec2::new(40.0, 30.0);
        drag(&mut app, screen, pinned_at + Vec2::new(25.0, 11.0), by);
        assert_eq!(corner_of(&app, window), pinned_at + by);
        app.world_mut()
            .resource_mut::<WindowPlaces>()
            .unpin(Draggable("box"));
        settle(&mut app);
        assert_eq!(corner_of(&app, window), pinned_at + by);
    }

    #[test]
    fn a_dragged_window_keeps_the_room_beside_it_on_the_screen() {
        let (mut app, screen) = windows_app("window-room-beside");
        let corner = Vec2::new(300.0, 200.0);
        let window = spawn_window(&mut app, "box", corner, ZIndex(0));
        app.world_mut().entity_mut(window).insert(RoomBeside(45.0));
        settle(&mut app);

        let far_right = Vec2::new(900.0, 0.0);
        drag(&mut app, screen, corner + Vec2::new(25.0, 11.0), far_right);
        let face = rect_on_screen(&app, window);
        assert_eq!(face.max.x, SCREEN.x as f32 - 45.0);
    }

    #[test]
    fn a_window_opened_again_returns_to_the_place_it_was_dragged_to() {
        let (mut app, screen) = windows_app("window-reopen");
        let corner = Vec2::new(300.0, 200.0);
        let window = spawn_window(&mut app, "box", corner, ZIndex(0));
        settle(&mut app);
        let by = Vec2::new(40.0, 30.0);
        drag(&mut app, screen, corner + ON_THE_HEADER, by);
        app.world_mut().despawn(window);
        let again = spawn_window(&mut app, "box", corner, ZIndex(0));
        app.update();
        assert_eq!(corner_of(&app, again), corner + by);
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
    fn projected_label_moves_below_only_a_visible_frame_rate() {
        let mut app = projecting_app();
        let world = app.world_mut();
        world.spawn((gt_hud::FrameRateReadout, Node::default()));
        let (readout, line) =
            crate::frame_rate::tests::measure_readout(world, Vec2::new(640.0, 360.0), 2.0);
        let (camera, eye) = world
            .query::<(&Camera, &GlobalTransform)>()
            .single(world)
            .unwrap();
        let point = camera.logical_viewport_rect().unwrap().min + line.center() * 2.0;
        let anchor = camera.viewport_to_world(eye, point).unwrap().get_point(1.0);
        let label = world
            .spawn((
                WorldAnchor(anchor),
                ComputedNode {
                    unrounded_size: Vec2::new(160.0, 48.0),
                    inverse_scale_factor: 0.5,
                    ..default()
                },
            ))
            .id();
        for (visibility, expected) in [
            (Visibility::Hidden, line.center().y),
            (Visibility::Inherited, line.max.y + ANCHOR_GAP_PX),
            (Visibility::Hidden, line.center().y),
        ] {
            app.world_mut().entity_mut(readout).insert(visibility);
            app.update();
            assert_eq!(
                app.world().get::<Visibility>(label),
                Some(&Visibility::Inherited)
            );
            let Val::Px(top) = app.world().get::<Node>(label).unwrap().top else {
                panic!("missing label position")
            };
            assert!((top - expected).abs() < 0.01, "{top} vs {expected}");
        }
    }

    /// A 160x48 physical chip, 80x24 in the projecting app's UI pixels.
    fn measured_chip() -> ComputedNode {
        ComputedNode {
            size: Vec2::new(160.0, 48.0),
            unrounded_size: Vec2::new(160.0, 48.0),
            inverse_scale_factor: 0.5,
            ..default()
        }
    }

    fn spawn_fanned(app: &mut App, anchor: Vec3) -> Entity {
        app.world_mut()
            .spawn((WorldAnchor(anchor), Fanned, measured_chip()))
            .id()
    }

    /// A shown keep-out rectangle centred at `centre` (UI pixels) of `size` (UI pixels).
    fn spawn_window_over(app: &mut App, centre: Vec2, size: Vec2) -> Entity {
        app.world_mut()
            .spawn((
                KeepLabelsOff,
                ComputedNode {
                    size: size * 2.0,
                    unrounded_size: size * 2.0,
                    inverse_scale_factor: 0.5,
                    ..default()
                },
                UiGlobalTransform::from_xy(centre.x * 2.0, centre.y * 2.0),
                InheritedVisibility::VISIBLE,
            ))
            .id()
    }

    /// The chip's box on screen, in UI pixels.
    fn chip_rect(app: &App, label: Entity) -> Rect {
        let node = app.world().get::<Node>(label).unwrap();
        let (Val::Px(left), Val::Px(top)) = (node.left, node.top) else {
            panic!("the label has no position")
        };
        // `WorldAnchor`'s default translation moves the chip left by half its width.
        let min = Vec2::new(left - 40.0, top);
        Rect::from_corners(min, min + Vec2::new(80.0, 24.0))
    }

    fn leader_parts(app: &mut App, label: Entity) -> (Option<Display>, usize) {
        let world = app.world_mut();
        let mut parts = world.query_filtered::<(&ChildOf, &Node, Has<LeaderLine>), Or<(With<LeaderLine>, With<LeaderDot>)>>();
        let mine: Vec<_> = parts
            .iter(world)
            .filter(|(parent, ..)| parent.parent() == label)
            .map(|(_, node, line)| (node.display, line))
            .collect();
        let line = mine
            .iter()
            .find(|(_, line)| *line)
            .map(|(display, _)| *display);
        (line, mine.len())
    }

    #[test]
    fn a_fanned_label_moves_off_a_window_and_keeps_a_line_to_its_anchor() {
        let mut app = projecting_app();
        let label = spawn_fanned(&mut app, Vec3::NEG_Z);
        // The spot just above the anchor (320, 180) lies under this window.
        let window = Rect::from_center_size(Vec2::new(320.0, 150.0), Vec2::new(100.0, 30.0));
        spawn_window_over(&mut app, window.center(), window.size());
        app.update();
        app.update();
        assert_eq!(
            app.world().get::<Visibility>(label),
            Some(&Visibility::Inherited)
        );
        let chip = chip_rect(&app, label);
        assert!(
            chip.intersect(window.inflate(ANCHOR_GAP_PX)).is_empty(),
            "{chip:?}"
        );
        assert_eq!(leader_parts(&mut app, label), (Some(Display::Flex), 2));
    }

    #[test]
    fn two_fanned_labels_on_one_point_both_show() {
        let mut app = projecting_app();
        let first = spawn_fanned(&mut app, Vec3::NEG_Z);
        let second = spawn_fanned(&mut app, Vec3::NEG_Z);
        app.update();
        for label in [first, second] {
            assert_eq!(
                app.world().get::<Visibility>(label),
                Some(&Visibility::Inherited)
            );
        }
        let (a, b) = (chip_rect(&app, first), chip_rect(&app, second));
        assert!(a.intersect(b).is_empty(), "{a:?} {b:?}");
        assert_eq!(
            *app.world().resource::<FanCount>(),
            FanCount {
                shown: 2,
                hidden: 0,
                overlaps: 0,
                far: 0
            }
        );
    }

    #[test]
    fn the_count_sees_chips_that_touch_far_chips_and_labels_with_no_spot() {
        let chip = |x: f32, travel: f32| {
            (
                spot_at(Vec2::new(x, 0.0), Vec2::new(0.0, -travel)),
                Vec2::new(80.0, 24.0),
            )
        };
        let window = Rect::new(300.0, 0.0, 400.0, 50.0);
        assert_eq!(
            FanCount::of(
                &[
                    chip(0.0, 21.0),
                    chip(70.0, 21.0),
                    chip(310.0, 21.0),
                    chip(500.0, label_fan::TRAVEL_CAP_PX + 1.0)
                ],
                1,
                &[window]
            ),
            FanCount {
                shown: 4,
                hidden: 1,
                overlaps: 2,
                far: 1
            }
        );
    }

    #[test]
    fn a_settled_label_stays_unwritten_until_a_window_covers_it() {
        let mut app = projecting_app();
        let label = spawn_fanned(&mut app, Vec3::NEG_Z);
        let changed = |app: &App| {
            app.world()
                .entity(label)
                .get_ref::<FanState>()
                .unwrap()
                .last_changed()
        };
        for _ in 0..3 {
            app.update();
        }
        let before = chip_rect(&app, label);
        let settled = changed(&app);
        app.update();
        assert_eq!(changed(&app), settled);
        spawn_window_over(&mut app, before.center(), before.size() + 10.0);
        app.update();
        assert_ne!(changed(&app), settled);
        assert!(
            chip_rect(&app, label)
                .intersect(before.inflate(5.0))
                .is_empty()
        );
    }

    #[test]
    fn a_fanned_label_moves_off_a_window_that_opens_over_it() {
        let mut app = projecting_app();
        let label = spawn_fanned(&mut app, Vec3::NEG_Z);
        app.update();
        let before = chip_rect(&app, label);
        spawn_window_over(&mut app, before.center(), before.size() + 10.0);
        app.update();
        let after = chip_rect(&app, label);
        assert!(after.intersect(before.inflate(5.0)).is_empty(), "{after:?}");
        assert_eq!(
            app.world().get::<Visibility>(label),
            Some(&Visibility::Inherited)
        );
    }

    #[test]
    fn a_hidden_window_keeps_no_label_off() {
        let mut app = projecting_app();
        let label = spawn_fanned(&mut app, Vec3::NEG_Z);
        app.update();
        let free = chip_rect(&app, label);
        let window = spawn_window_over(&mut app, free.center(), free.size());
        app.world_mut()
            .entity_mut(window)
            .insert(InheritedVisibility::HIDDEN);
        app.update();
        assert_eq!(chip_rect(&app, label), free);
    }

    #[test]
    fn despawning_a_fanned_label_takes_its_line_and_dot() {
        let mut app = projecting_app();
        let label = spawn_fanned(&mut app, Vec3::NEG_Z);
        app.update();
        assert_eq!(leader_parts(&mut app, label).1, 2);
        app.world_mut().despawn(label);
        let world = app.world_mut();
        let mut parts = world.query_filtered::<(), Or<(With<LeaderLine>, With<LeaderDot>)>>();
        assert_eq!(parts.iter(world).count(), 0);
    }

    #[test]
    fn leader_lines_and_dots_draw_under_every_label_of_their_layer() {
        let mut app = projecting_app();
        let label = spawn_fanned(&mut app, Vec3::NEG_Z);
        app.world_mut().entity_mut(label).insert(GlobalZIndex(-1));
        let unlayered = spawn_fanned(&mut app, Vec3::new(0.1, 0.0, -1.0));
        app.update();
        let world = app.world_mut();
        let mut parts = world
            .query_filtered::<(&ChildOf, &GlobalZIndex), Or<(With<LeaderLine>, With<LeaderDot>)>>();
        let mut layers: Vec<_> = parts
            .iter(world)
            .map(|(parent, layer)| (parent.parent(), layer.0))
            .collect();
        layers.sort();
        let mut expected = vec![(label, -2), (label, -2), (unlayered, -1), (unlayered, -1)];
        expected.sort();
        assert_eq!(layers, expected);
    }

    #[test]
    fn a_label_taken_off_the_scene_forgets_its_spot() {
        let mut app = projecting_app();
        let label = spawn_fanned(&mut app, Vec3::NEG_Z);
        app.update();
        assert!(app.world().get::<FanState>(label).unwrap().last.is_some());
        app.world_mut().entity_mut(label).remove::<WorldAnchor>();
        assert!(app.world().get::<FanState>(label).unwrap().last.is_none());
    }

    fn spot_at(min: Vec2, offset: Vec2) -> Placed {
        Placed { min, offset }
    }

    #[test]
    fn a_first_placement_does_not_slide_in() {
        let mut fan = FanState::default();
        let spot = spot_at(Vec2::new(300.0, 200.0), Vec2::new(0.0, -21.0));
        assert_eq!(fan.follow(spot, Some(5.0)), spot.min);
    }

    #[test]
    fn a_chip_reaches_its_new_spot_in_120_ms() {
        let mut fan = FanState::default();
        let old = spot_at(Vec2::new(300.0, 200.0), Vec2::new(0.0, -21.0));
        let new = spot_at(Vec2::new(340.0, 160.0), Vec2::new(40.0, -61.0));
        fan.follow(old, Some(1.0));
        assert_eq!(
            fan.follow(new, Some(1.0)),
            old.min,
            "the glide starts where it showed"
        );
        let halfway = fan.follow(new, Some(1.0 + FAN_EASE_S / 2.0));
        assert!(
            halfway.distance(old.min.midpoint(new.min)) < 0.01,
            "{halfway}"
        );
        assert_eq!(fan.follow(new, Some(1.0 + FAN_EASE_S)), new.min);
        assert_eq!(fan.follow(new, Some(2.0)), new.min);
    }

    #[test]
    fn spots_that_change_on_every_frame_still_move_the_chip() {
        let mut fan = FanState::default();
        let anchor = Vec2::new(300.0, 221.0);
        let spot = |x: f32| spot_at(anchor + Vec2::new(x, -21.0), Vec2::new(x, -21.0));
        let frame_s = 0.016;
        fan.follow(spot(0.0), Some(1.0));
        fan.follow(spot(40.0), Some(1.0 + frame_s));
        let shown: Vec<f32> = [80.0, 120.0, 160.0]
            .into_iter()
            .zip(2..)
            .map(|(x, frame)| {
                fan.follow(spot(x), Some(1.0 + frame_s * f64::from(frame)))
                    .x
            })
            .collect();
        assert!(
            anchor.x < shown[0] && shown[0] < shown[1] && shown[1] < shown[2],
            "{shown:?}"
        );
        assert_eq!(
            fan.follow(spot(160.0), Some(1.0 + frame_s + FAN_EASE_S + frame_s)),
            spot(160.0).min,
            "one ease after the first jump the chip stands on its spot"
        );
    }

    #[test]
    fn a_new_spot_late_in_a_glide_moves_the_chip_at_most_half_way_at_once() {
        let mut fan = FanState::default();
        let anchor = Vec2::new(300.0, 221.0);
        let spot = |x: f32| spot_at(anchor + Vec2::new(x, -21.0), Vec2::new(x, -21.0));
        fan.follow(spot(0.0), Some(1.0));
        fan.follow(spot(40.0), Some(1.0));
        let before = fan.follow(spot(40.0), Some(1.0 + FAN_EASE_S * 0.9)).x;
        let after = fan
            .follow(spot(190.0), Some(1.0 + FAN_EASE_S * 0.9 + 0.001))
            .x;
        let target = spot(190.0).min.x;
        assert!(before < after, "{before} {after}");
        assert!(
            after - before <= (target - before) * 0.51,
            "{before} {after} {target}"
        );
    }

    #[test]
    fn reduce_motion_snaps() {
        let mut fan = FanState::default();
        let old = spot_at(Vec2::new(300.0, 200.0), Vec2::new(0.0, -21.0));
        let new = spot_at(Vec2::new(340.0, 160.0), Vec2::new(40.0, -61.0));
        fan.follow(old, None);
        assert_eq!(fan.follow(new, None), new.min);
    }

    #[test]
    fn the_line_follows_the_chip_while_it_glides() {
        let mut fan = FanState::default();
        let size = Vec2::new(80.0, 24.0);
        let anchor = Vec2::new(340.0, 233.0);
        let at = |offset: Vec2| spot_at(anchor + offset - size / 2.0, offset);
        fan.follow(at(Vec2::new(0.0, -21.0)), Some(1.0));
        let shown = fan.follow(at(Vec2::new(40.0, -61.0)), Some(1.03));
        assert_eq!(fan.anchor_in_chip(size), Some(anchor - shown));
    }

    #[test]
    fn a_camera_move_keeps_a_chip_on_its_offset_without_a_glide() {
        let mut fan = FanState::default();
        let offset = Vec2::new(0.0, -21.0);
        fan.follow(spot_at(Vec2::new(300.0, 200.0), offset), Some(1.0));
        let moved = spot_at(Vec2::new(311.0, 196.0), offset);
        assert_eq!(fan.follow(moved, Some(1.01)), moved.min);
    }

    /// The name-chip system, registered so a test reads each frame's lines.
    type ChipReader = SystemId<(), Vec<String>>;

    fn reading_chips(mut app: App) -> (App, ChipReader) {
        let reader = app.world_mut().register_system(name_chip_lines);
        (app, reader)
    }

    fn next_frame_lines(app: &mut App, reader: ChipReader) -> Vec<String> {
        app.update();
        app.world_mut().run_system(reader).unwrap()
    }

    /// The lines of the two frames a chip needs to show that it has come to rest.
    fn lines_at_rest(app: &mut App, reader: ChipReader) -> Vec<String> {
        let mut lines = next_frame_lines(app, reader);
        lines.extend(next_frame_lines(app, reader));
        lines
    }

    fn spawn_named(app: &mut App, anchor: Vec3, name: &str) -> Entity {
        let chip = spawn_fanned(app, anchor);
        app.world_mut().spawn((Text::new(name), ChildOf(chip)));
        chip
    }

    fn only_line(lines: Vec<String>) -> String {
        let [line] = <[String; 1]>::try_from(lines).expect("one name chip line");
        line
    }

    const LIBRARY_AT_REST: &str = "Name chip: Library at 680:340 size 160x48";
    const LIBRARY_HIDDEN: &str = "Name chip: Library hidden";

    #[test]
    fn a_resting_name_chip_is_reported_at_its_centre_in_window_pixels() {
        for (scale, expected) in [
            (2.0, LIBRARY_AT_REST),
            (1.0, "Name chip: Library at 680:360 size 80x24"),
        ] {
            let (mut app, reader) = reading_chips(projecting_app());
            app.insert_resource(UiScale(scale));
            spawn_named(&mut app, Vec3::NEG_Z, "Library");
            assert_eq!(next_frame_lines(&mut app, reader), Vec::<String>::new());
            assert_eq!(next_frame_lines(&mut app, reader), [expected], "{scale}");
        }
    }

    #[test]
    fn a_resting_name_chip_is_reported_once_and_not_on_every_frame() {
        let (mut app, reader) = reading_chips(projecting_app());
        spawn_named(&mut app, Vec3::NEG_Z, "Library");
        assert_eq!(lines_at_rest(&mut app, reader), [LIBRARY_AT_REST]);
        assert_eq!(lines_at_rest(&mut app, reader), Vec::<String>::new());
    }

    #[test]
    fn no_name_chip_is_reported_while_the_camera_moves() {
        let (mut app, reader) = reading_chips(projecting_app());
        spawn_named(&mut app, Vec3::NEG_Z, "Library");
        let world = app.world_mut();
        let camera = world
            .query_filtered::<Entity, With<Camera3d>>()
            .single(world)
            .unwrap();
        for step in 1..=4u8 {
            let moved = GlobalTransform::from_xyz(f32::from(step) * 0.01, 0.0, 0.0);
            app.world_mut().entity_mut(camera).insert(moved);
            assert_eq!(next_frame_lines(&mut app, reader), Vec::<String>::new());
        }
        let line = only_line(next_frame_lines(&mut app, reader));
        assert!(line.starts_with("Name chip: Library at "), "{line}");
        assert_ne!(line, LIBRARY_AT_REST);
    }

    #[test]
    fn a_name_chip_that_moves_or_is_renamed_is_reported_again() {
        let (mut app, reader) = reading_chips(projecting_app());
        let chip = spawn_named(&mut app, Vec3::NEG_Z, "Library");
        assert_eq!(lines_at_rest(&mut app, reader), [LIBRARY_AT_REST]);
        spawn_window_over(&mut app, Vec2::new(320.0, 160.0), Vec2::new(90.0, 34.0));
        let moved = only_line(lines_at_rest(&mut app, reader));
        assert!(moved.starts_with("Name chip: Library at "), "{moved}");
        assert_ne!(moved, LIBRARY_AT_REST);
        let name = app.world().get::<Children>(chip).unwrap()[0];
        app.world_mut().entity_mut(name).insert(Text::new("Stacks"));
        assert_eq!(
            lines_at_rest(&mut app, reader),
            [moved.replace("Library", "Stacks")]
        );
    }

    #[test]
    fn a_gliding_name_chip_is_reported_only_where_it_lands() {
        let (mut app, reader) = reading_chips(projecting_app());
        app.init_resource::<Time<Real>>();
        spawn_named(&mut app, Vec3::NEG_Z, "Library");
        assert_eq!(lines_at_rest(&mut app, reader), [LIBRARY_AT_REST]);
        spawn_window_over(&mut app, Vec2::new(320.0, 160.0), Vec2::new(90.0, 34.0));
        let half_an_ease = Duration::from_secs_f64(FAN_EASE_S / 2.0);
        assert_eq!(lines_at_rest(&mut app, reader), Vec::<String>::new());
        app.world_mut()
            .resource_mut::<Time<Real>>()
            .advance_by(half_an_ease);
        assert_eq!(lines_at_rest(&mut app, reader), Vec::<String>::new());
        app.world_mut()
            .resource_mut::<Time<Real>>()
            .advance_by(half_an_ease * 2);
        let landed = only_line(lines_at_rest(&mut app, reader));
        assert_ne!(landed, LIBRARY_AT_REST);
    }

    #[test]
    fn reduce_motion_reports_a_new_spot_with_no_glide_to_wait_for() {
        let (mut app, reader) = reading_chips(projecting_app());
        app.init_resource::<Time<Real>>()
            .insert_resource(ReduceMotion {
                setting: true,
                forced: false,
            });
        spawn_named(&mut app, Vec3::NEG_Z, "Library");
        assert_eq!(lines_at_rest(&mut app, reader), [LIBRARY_AT_REST]);
        spawn_window_over(&mut app, Vec2::new(320.0, 160.0), Vec2::new(90.0, 34.0));
        assert_ne!(only_line(lines_at_rest(&mut app, reader)), LIBRARY_AT_REST);
    }

    #[test]
    fn a_lost_name_chip_is_hidden_once_and_reported_again_on_its_return() {
        type Change = fn(&mut App, Entity) -> Option<Entity>;
        let losses: [(&str, Change); 3] = [
            ("anchor removed", |app, chip| {
                app.world_mut().entity_mut(chip).remove::<WorldAnchor>();
                None
            }),
            ("anchor out of the picture", |app, chip| {
                app.world_mut()
                    .entity_mut(chip)
                    .insert(WorldAnchor(Vec3::Z));
                None
            }),
            ("no free spot", |app, _| {
                let centre = Vec2::new(320.0, 180.0);
                Some(spawn_window_over(app, centre, Vec2::new(640.0, 360.0)))
            }),
        ];
        for (loss, lose) in losses {
            let (mut app, reader) = reading_chips(projecting_app());
            let chip = spawn_named(&mut app, Vec3::NEG_Z, "Library");
            assert_eq!(lines_at_rest(&mut app, reader), [LIBRARY_AT_REST]);
            let cover = lose(&mut app, chip);
            assert_eq!(lines_at_rest(&mut app, reader), [LIBRARY_HIDDEN], "{loss}");
            if let Some(cover) = cover {
                app.world_mut().despawn(cover);
            }
            app.world_mut()
                .entity_mut(chip)
                .insert(WorldAnchor(Vec3::NEG_Z));
            assert_eq!(lines_at_rest(&mut app, reader), [LIBRARY_AT_REST], "{loss}");
        }
    }

    #[test]
    fn a_despawned_name_chip_is_hidden_once() {
        let (mut app, reader) = reading_chips(projecting_app());
        let chip = spawn_named(&mut app, Vec3::NEG_Z, "Library");
        assert_eq!(lines_at_rest(&mut app, reader), [LIBRARY_AT_REST]);
        app.world_mut().despawn(chip);
        assert_eq!(lines_at_rest(&mut app, reader), [LIBRARY_HIDDEN]);
    }

    #[test]
    fn a_name_chip_with_no_camera_left_is_hidden() {
        let (mut app, reader) = reading_chips(projecting_app());
        spawn_named(&mut app, Vec3::NEG_Z, "Library");
        assert_eq!(lines_at_rest(&mut app, reader), [LIBRARY_AT_REST]);
        let world = app.world_mut();
        let camera = world
            .query_filtered::<Entity, With<Camera3d>>()
            .single(world)
            .unwrap();
        world.despawn(camera);
        assert_eq!(lines_at_rest(&mut app, reader), [LIBRARY_HIDDEN]);
    }

    #[test]
    fn a_name_chip_never_placed_is_never_reported_hidden() {
        let (mut app, reader) = reading_chips(projecting_app());
        let chip = spawn_named(&mut app, Vec3::Z, "Library");
        assert_eq!(lines_at_rest(&mut app, reader), Vec::<String>::new());
        app.world_mut().despawn(chip);
        assert_eq!(lines_at_rest(&mut app, reader), Vec::<String>::new());
    }

    #[test]
    fn the_name_on_a_nested_button_face_is_read_as_one_line() {
        let (mut app, reader) = reading_chips(projecting_app());
        let chip = spawn_fanned(&mut app, Vec3::NEG_Z);
        app.world_mut().entity_mut(chip).insert(children![(
            Node::default(),
            children![Text::new("The\nRoots")]
        )]);
        assert_eq!(
            lines_at_rest(&mut app, reader),
            ["Name chip: The Roots at 680:340 size 160x48"]
        );
    }

    #[test]
    fn every_window_keeps_fanned_labels_off() {
        let mut world = World::new();
        let window = world.spawn(Draggable("box")).id();
        assert!(world.get::<KeepLabelsOff>(window).is_some());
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
