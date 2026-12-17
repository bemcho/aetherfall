use std::time::Duration;

use bevy::curve::CubicSegment;
use bevy::prelude::*;
use gt_hud::{HudPlugin, NoticeMotion, NoticeStyle, NoticeSystems};
use gt_settings::{
    DialogDefaults, DialogStyle, Motion, Raised, ReduceMotion, ScreenStyle, SelectionLook,
};

mod dialogs;
mod font_audit;
pub mod icons;
mod template_surfaces;
pub(crate) mod whole_rows;

// BRIEF.md L37–38
const HEADING_FONT: &str = "fonts/SpaceGrotesk-SemiBold.ttf";
const BODY_FONT: &str = "fonts/Inter-Regular.ttf";
const BODY_MEDIUM_FONT: &str = "fonts/Inter-Medium.ttf";
const MONO_FONT: &str = "fonts/IBMPlexMono-Medium.ttf";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiFont {
    Heading,
    Body,
    BodyMedium,
    Mono,
}

#[derive(Resource)]
pub struct UiTheme {
    heading: Handle<Font>,
    body: Handle<Font>,
    body_medium: Handle<Font>,
    mono: Handle<Font>,
}

impl UiTheme {
    pub const PANEL_BG: Color = rgb(0x1e252e); // BRIEF L27, L63–64, Task 11 palette
    pub const PANEL_BORDER: Color = rgb(0x46515d); // BRIEF L27, derived slate metal
    pub const PRIMARY_TEXT: Color = rgb(0xe8e4da); // BRIEF L28
    pub const SECONDARY_TEXT: Color = rgb(0xa9b0b8); // BRIEF L28
    pub const ACCENT: Color = rgb(0xc89b3c); // BRIEF L29
    pub const ON_ACCENT: Color = rgb(0x1b2128); // BRIEF L29
    pub const LINK_HOVER: Color = rgb(0xe0b95a); // BRIEF L29, L60, Task 11 palette
    pub const WAR: Color = rgb(0xd2564b); // BRIEF L30
    pub const SCIENCE: Color = rgb(0xededed); // BRIEF L30
    pub const PLANET: Color = rgb(0x5fb36a); // BRIEF L30
    pub const PEOPLE: Color = rgb(0xe3a23b); // BRIEF L31
    pub const HORIZON: Color = rgb(0x9b7bd4); // BRIEF L31
    pub const REAL_PILL_BG: Color = rgb(0x1f6e91); // BRIEF L32
    pub const REAL_PILL_TEXT: Color = rgb(0xffffff); // BRIEF L32
    pub const FICTION_PILL_BG: Color = rgb(0x8a5a1e); // BRIEF L33–34
    pub const FICTION_PILL_TEXT: Color = rgb(0xf5e6c8); // BRIEF L34
    pub const STRIP_SECTION: Color = rgb(0xa88b67); // BRIEF L27, L30–31, V1 L1140
    pub const STRIP_LIGHTNING: Color = rgb(0xe8f4ff); // BRIEF L30–31, V1 L1147
    pub const STRIP_TIDE: Color = rgb(0x5b3f8c); // BRIEF L30–31, V1 L1146
    pub const SUCCESS: Color = Self::PLANET; // BRIEF L30, derived status roles
    pub const OWN_HEALTH: Color = Self::PLANET; // BRIEF L30, derived status roles
    pub const DANGER: Color = Self::WAR; // BRIEF L30, derived status roles
    pub const ENEMY_HEALTH: Color = Self::WAR; // BRIEF L30, derived status roles
    pub const PINNED: Color = Self::WAR; // BRIEF L30, derived status roles
    pub const WARNING: Color = Self::PEOPLE; // BRIEF L31, derived status roles
    pub const NEUTRAL: Color = Self::SECONDARY_TEXT; // BRIEF L28, derived status roles
    pub const HUD_TEXT_PX: f32 = 14.0; // BRIEF L40–41
    pub const HUD_SMALL_PX: f32 = 13.0; // BRIEF L40–41

    pub fn font(&self, role: UiFont, px: f32) -> TextFont {
        let handle = match role {
            UiFont::Heading => &self.heading,
            UiFont::Body => &self.body,
            UiFont::BodyMedium => &self.body_medium,
            UiFont::Mono => &self.mono,
        };
        TextFont::from_font_size(px).with_font(handle.clone())
    }

    pub fn dialog_style(&self) -> DialogStyle {
        let mut style = DialogStyle {
            backdrop: modal_scrim(),
            motion: motion(),
            raised: raised(Elevation::Dialog.spec()),
            button_raised: raised(ButtonLook::Slate.spec(ButtonState::Rest)),
            button_lit: raised(ButtonLook::Slate.spec(ButtonState::Hover)),
            button_pressed: raised(ButtonLook::Slate.spec(ButtonState::Pressed)),
            selection: Some(brass_selection()),
            focus_outline: Some(focus_outline()),
            panel_background: Self::PANEL_BG,
            panel_border: Self::PANEL_BORDER,
            button_border: Self::PANEL_BORDER,
            row_background: Color::NONE,
            button_background: Color::NONE,
            lit_background: Self::ACCENT,
            lit_text: Some(Self::ON_ACCENT),
            dim: DISABLED_TEXT,
            font: Some(self.body.clone()),
            heading_font: Some(self.heading.clone()),
            button_font: Some(self.body_medium.clone()),
            mono_font: Some(self.mono.clone()),
            ..default()
        };
        style.title.color = Self::PRIMARY_TEXT;
        style.row_text.color = Self::PRIMARY_TEXT;
        style.button_text.color = Self::PRIMARY_TEXT;
        style.hint.color = Self::SECONDARY_TEXT;
        dialogs::apply_layout(&mut style);
        style
    }
}

pub fn add_ui_theme(app: &mut App) {
    app.add_plugins(HudPlugin)
        .add_systems(PreStartup, install_ui_theme)
        .add_systems(Update, sync_notice_motion.before(NoticeSystems::Motion));
    template_surfaces::add(app);
    dialogs::add(app);

    if app
        .world()
        .get_resource::<crate::GameFlags>()
        .is_some_and(|flags| flags.0.agent_playtest)
        && std::env::var_os("AF_FONT_AUDIT").is_some_and(|value| value == "1")
    {
        info!("Font audit enabled");
        app.add_systems(Last, font_audit::audit_runs);
    }
}

fn sync_notice_motion(preference: Res<ReduceMotion>, mut style: ResMut<NoticeStyle>) {
    let reduce = preference.on();
    if style.motion.reduce != reduce {
        style.motion.reduce = reduce;
    }
}

fn motion() -> Motion {
    Motion {
        quick: MOTION_QUICK,
        standard: MOTION_STANDARD,
        lift_px: LIFT_PX,
        press_px: PRESS_SINK_PX,
        rise_px: DIALOG_RISE_PX,
        scale_from: DIALOG_SCALE_FROM,
        ease: EASE_OUT,
    }
}

fn install_ui_theme(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut screen: ResMut<ScreenStyle>,
) {
    let theme = UiTheme {
        heading: assets.load(HEADING_FONT),
        body: assets.load(BODY_FONT),
        body_medium: assets.load(BODY_MEDIUM_FONT),
        mono: assets.load(MONO_FONT),
    };
    screen.panel = UiTheme::PANEL_BG;
    screen.panel_border = UiTheme::PANEL_BORDER;
    screen.panel_border_width = SURFACE_BORDER_PX;
    // The template derives compact padding and control gaps from this size.
    screen.font_size = SETTINGS_FONT_PX;
    screen.motion = motion();
    screen.raised = raised(Elevation::Dialog.spec());
    screen.row_gap = ROW_GAP_PX;
    dialogs::apply_button_size(&mut screen.button_node);
    screen.tab_padding = UiRect::axes(px(10), px(5));
    screen.row_padding = SETTINGS_ROW_PADDING;
    screen.arrow_padding = UiRect::axes(px(6), px(2));
    screen.reset_padding = UiRect::axes(px(8), px(2));
    screen.button = raised(ButtonLook::Slate.spec(ButtonState::Rest));
    screen.button_hover = Some(raised(ButtonLook::Slate.spec(ButtonState::Hover)));
    screen.button_pressed = raised(ButtonLook::Slate.spec(ButtonState::Pressed));
    screen.button_primary = raised(ButtonLook::Brass.spec(ButtonState::Rest));
    screen.button_primary_hover = Some(raised(ButtonLook::Brass.spec(ButtonState::Hover)));
    screen.button_primary_pressed = Some(raised(ButtonLook::Brass.spec(ButtonState::Pressed)));
    screen.selection = Some(brass_selection());
    screen.focus_outline = Some(focus_outline());
    screen.text = UiTheme::PRIMARY_TEXT;
    screen.selected = UiTheme::ACCENT;
    screen.dim = UiTheme::SECONDARY_TEXT;
    screen.button_background = Some(UiTheme::ACCENT);
    screen.on_accent = UiTheme::ON_ACCENT;
    screen.font = Some(theme.body.clone());
    screen.heading_font = Some(theme.heading.clone());
    screen.button_font = Some(theme.body_medium.clone());
    screen.mono_font = Some(theme.mono.clone());

    commands.insert_resource(DialogDefaults(theme.dialog_style()));
    let panel = raised(Elevation::Panel.spec());
    commands.insert_resource(NoticeStyle {
        motion: NoticeMotion {
            duration: MOTION_GENTLE,
            slide_px: NOTICE_SLIDE_PX,
            ease: EASE_OUT,
            reduce: false,
        },
        shadows: panel.shadows,
        fill: panel.fill,
        border: panel.border,
        radius: panel.radius,
        border_px: SURFACE_BORDER_PX,
        font: Some(theme.body.clone()),
        text: Some(UiTheme::PRIMARY_TEXT),
        ..default()
    });
    commands.insert_resource(theme);
}

const fn rgb(hex: u32) -> Color {
    Color::srgb_u8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

// Elevation.dc.html L22, L26, L34–38, L43, L51 and L57–64
pub const RADIUS_PANEL_PX: f32 = 8.0; // L26
pub(crate) const DIALOG_INSET_PX: f32 = dialogs::PANEL_INSET_PX; // Elevation.dc.html L58
pub(crate) const DIALOG_TITLE_PX: f32 = dialogs::TITLE_PX; // Elevation.dc.html L179
pub(crate) const DIALOG_TITLE_LINE_PX: f32 = 30.0; // Elevation.dc.html L179
pub(crate) const CARD_INSET_PX: f32 = 16.0; // Elevation.dc.html L50
pub(crate) const TITLE_TEXT_GAP_PX: f32 = 6.0; // Elevation.dc.html L131, L179
pub(crate) const SECTION_GAP_PX: f32 = 12.0; // Owner 2026-12-17, between cards or text and action
pub(crate) const ACTION_GAP_PX: f32 = dialogs::ACTION_GAP_PX;
pub(crate) const ROW_ACTION_GAP_PX: f32 = 16.0; // Owner 2026-12-17, before a trailing button
pub(crate) const BADGE_HIGHLIGHT: f32 = 0.15; // Owner 2026-12-17, lighten only the top
pub(crate) const CARD_TITLE_PX: f32 = 17.0; // Elevation.dc.html L128
pub(crate) const CARD_BODY_PX: f32 = UiTheme::HUD_SMALL_PX; // Elevation.dc.html L129, L131
pub(crate) const CARD_BODY_LINE_PX: f32 = 19.0; // Elevation.dc.html L131
pub(crate) const BADGE_TEXT_PX: f32 = 12.0; // Elevation.dc.html L66
pub(crate) const CAPTION_PX: f32 = 12.0; // Elevation.dc.html L160
pub(crate) const CAPTION_LINE_PX: f32 = 18.0; // Elevation.dc.html L160
pub(crate) const SECTION_TEXT_PX: f32 = 12.0; // Elevation.dc.html L19
pub(crate) const SECTION_SPACING_PX: f32 = SECTION_TEXT_PX * 0.08;
pub const RADIUS_BUTTON_PX: f32 = 7.0; // L34
pub const PILL_RADIUS: BorderRadius = BorderRadius::MAX; // BRIEF L48 and AC49
pub const SURFACE_BORDER_PX: f32 = 1.0; // L26, L34
const ROW_GAP_PX: f32 = 8.0;
const SETTINGS_FONT_PX: f32 = 16.0;
const SETTINGS_ROW_PADDING: UiRect = UiRect::axes(Val::Px(14.0), Val::Px(6.0));
pub(crate) const CONTROL_LABEL_PADDING: UiRect = UiRect::horizontal(Val::Px(20.0));
pub(crate) const ACTION_HEIGHT_PX: f32 = 44.0;
pub(crate) const ACTION_TEXT_PX: f32 = 15.0;
pub const MOTION_QUICK: Duration = Duration::from_millis(120); // L22
pub const MOTION_STANDARD: Duration = Duration::from_millis(180); // L57
pub const MOTION_GENTLE: Duration = Duration::from_millis(240); // L63
pub const EASE_OUT: [Vec2; 2] = [Vec2::new(0.2, 0.7), Vec2::new(0.3, 1.0)]; // L22
pub const LIFT_PX: f32 = 2.0; // L37
pub const CARD_LIFT_PX: f32 = 3.0; // L51
pub const PRESS_SINK_PX: f32 = 1.0; // L38
pub const DIALOG_RISE_PX: f32 = 12.0; // L61
pub const DIALOG_SCALE_FROM: f32 = 0.96; // L61
pub const SCRIM: Color = rgb(0x080c12); // L57
pub const SCRIM_ALPHA: f32 = 0.55; // L60
pub const NOTICE_SLIDE_PX: f32 = 48.0; // L64
pub const FOCUS_RING: Color = rgb(0xead094); // L35
pub const FOCUS_RING_PX: f32 = 2.0; // L35
pub const FOCUS_RING_OFFSET_PX: f32 = 3.0; // L35
pub const DISABLED_TEXT: Color = rgb(0x7d8792); // L43

pub fn ease_out() -> CubicSegment<Vec2> {
    CubicSegment::new_bezier_easing(EASE_OUT[0], EASE_OUT[1])
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowSpec {
    pub y_px: f32,
    pub blur_px: f32,
    pub spread_px: f32,
    /// Packed sRGBA, 0xRRGGBBAA.
    pub rgba: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GradientSpec {
    pub angle_deg: f32,
    /// Packed sRGB and normalized position.
    pub stops: &'static [(u32, f32)],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceSpec {
    pub fill: GradientSpec,
    pub border: GradientSpec,
    /// CSS layer order, with the topmost shadow first.
    pub shadows: &'static [ShadowSpec],
    pub radius_px: f32,
}

#[derive(Bundle)]
pub struct Surface {
    pub shadow: BoxShadow,
    pub fill: BackgroundGradient,
    pub border: BorderGradient,
}

pub fn surface(spec: &SurfaceSpec, node: &mut Node) -> Surface {
    node.border = UiRect::all(Val::Px(SURFACE_BORDER_PX));
    node.border_radius = BorderRadius::all(Val::Px(spec.radius_px));
    Surface {
        shadow: BoxShadow(shadows(spec)),
        fill: linear(spec.fill).into(),
        border: linear(spec.border).into(),
    }
}

fn focus_outline() -> Outline {
    Outline::new(px(FOCUS_RING_PX), px(FOCUS_RING_OFFSET_PX), FOCUS_RING)
}

fn modal_scrim() -> Color {
    SCRIM.with_alpha(SCRIM_ALPHA)
}

fn brass_selection() -> SelectionLook {
    SelectionLook {
        raised: raised(ButtonLook::Brass.spec(ButtonState::Hover)),
        background: UiTheme::ACCENT,
        text: UiTheme::ON_ACCENT,
    }
}

fn raised(spec: SurfaceSpec) -> Raised {
    Raised {
        shadows: shadows(&spec),
        fill: Some(Gradient::Linear(linear(spec.fill))),
        border: Some(Gradient::Linear(linear(spec.border))),
        radius: Some(px(spec.radius_px)),
    }
}

fn shadows(spec: &SurfaceSpec) -> Vec<ShadowStyle> {
    // Bevy draws the shadow list back to front.
    let shadows = spec.shadows.iter().rev().map(|layer| {
        let [red, green, blue, alpha] = layer.rgba.to_be_bytes();
        ShadowStyle {
            color: Color::srgba_u8(red, green, blue, alpha),
            x_offset: Val::Px(0.0),
            y_offset: Val::Px(layer.y_px),
            spread_radius: Val::Px(layer.spread_px),
            blur_radius: Val::Px(layer.blur_px),
        }
    });
    shadows.collect()
}

fn linear(spec: GradientSpec) -> LinearGradient {
    LinearGradient::new(
        spec.angle_deg.to_radians(),
        spec.stops
            .iter()
            .map(|&(hex, position)| ColorStop::percent(rgb(hex), position * 100.0))
            .collect(),
    )
    .in_color_space(InterpolationColorSpace::Srgba)
}

const fn gradient(angle_deg: f32, stops: &'static [(u32, f32)]) -> GradientSpec {
    GradientSpec { angle_deg, stops }
}

const fn shadow(y_px: f32, blur_px: f32, spread_px: f32, rgba: u32) -> ShadowSpec {
    ShadowSpec {
        y_px,
        blur_px,
        spread_px,
        rgba,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Elevation {
    Flush,
    Chip,
    Panel,
    Card,
    Dialog,
}

const PANEL_SHADOWS: [ShadowSpec; 2] = [shadow(2.0, 4.0, 0.0, 0x94), shadow(12.0, 28.0, 0.0, 0xa3)];

impl Elevation {
    // Elevation.dc.html L27–30
    pub const fn spec(self) -> SurfaceSpec {
        let (fill, border, shadows): (_, _, &[ShadowSpec]) = match self {
            Self::Flush => (
                gradient(180.0, &[(0x161c23, 0.0), (0x1a2129, 1.0)]),
                gradient(180.0, &[(0x0e1318, 0.0), (0x3a4450, 1.0)]),
                &[],
            ),
            Self::Chip => (
                gradient(180.0, &[(0x26303b, 0.0), (0x1d252e, 1.0)]),
                gradient(180.0, &[(0x6b7886, 0.0), (0x2a323c, 1.0)]),
                const { &[shadow(1.0, 2.0, 0.0, 0x80), shadow(3.0, 8.0, 0.0, 0x59)] },
            ),
            Self::Panel | Self::Card => (
                gradient(165.0, &[(0x2b3642, 0.0), (0x1b232c, 0.7)]),
                gradient(180.0, &[(0x7d8b9a, 0.0), (0x2a323c, 0.6), (0x1a2028, 1.0)]),
                &PANEL_SHADOWS,
            ),
            Self::Dialog => (
                gradient(165.0, &[(0x303c49, 0.0), (0x1d252e, 0.7)]),
                gradient(180.0, &[(0xa3b0be, 0.0), (0x3a4450, 0.55), (0x1a2028, 1.0)]),
                const { &[shadow(4.0, 10.0, 0.0, 0xa6), shadow(28.0, 56.0, 0.0, 0xc2)] },
            ),
        };
        SurfaceSpec {
            fill,
            border,
            shadows,
            radius_px: RADIUS_PANEL_PX,
        }
    }

    pub fn components(self, node: &mut Node) -> Surface {
        surface(&self.spec(), node)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonLook {
    Brass,
    Slate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonState {
    Rest,
    Hover,
    Pressed,
    Disabled,
}

const BUTTON_REST_SHADOWS: [ShadowSpec; 2] =
    [shadow(1.0, 2.0, 0.0, 0x80), shadow(4.0, 10.0, 0.0, 0x6b)];
const BUTTON_HOVER_SHADOWS: [ShadowSpec; 2] =
    [shadow(2.0, 4.0, 0.0, 0x80), shadow(10.0, 22.0, 0.0, 0xa0)];

impl ButtonLook {
    // Elevation.dc.html L36–43
    pub const fn spec(self, state: ButtonState) -> SurfaceSpec {
        use ButtonState::{Disabled, Hover, Pressed, Rest};

        let (fill, border, mut shadows): (_, _, &[ShadowSpec]) = match (self, state) {
            (Self::Brass, Rest) => (
                gradient(180.0, &[(0xe6c266, 0.0), (0xc89b3c, 0.55), (0xa97f2b, 1.0)]),
                gradient(180.0, &[(0xf6dd98, 0.0), (0x7a5a1c, 1.0)]),
                &BUTTON_REST_SHADOWS,
            ),
            (Self::Brass, Hover | Pressed) => (
                gradient(180.0, &[(0xf0cf78, 0.0), (0xd6a947, 0.55), (0xb48a33, 1.0)]),
                gradient(180.0, &[(0xfbe6ae, 0.0), (0x8a6824, 1.0)]),
                const {
                    &[
                        BUTTON_HOVER_SHADOWS[0],
                        BUTTON_HOVER_SHADOWS[1],
                        shadow(0.0, 0.0, 1.0, 0xc89b3c33),
                    ]
                },
            ),
            (Self::Slate, Rest) => (
                gradient(180.0, &[(0x34404d, 0.0), (0x252e38, 1.0)]),
                gradient(180.0, &[(0x8896a5, 0.0), (0x2a323c, 1.0)]),
                &BUTTON_REST_SHADOWS,
            ),
            (Self::Slate, Hover | Pressed) => (
                gradient(180.0, &[(0x3d4a58, 0.0), (0x2b3540, 1.0)]),
                gradient(180.0, &[(0xa3b0be, 0.0), (0x323b46, 1.0)]),
                &BUTTON_HOVER_SHADOWS,
            ),
            (_, Disabled) => (
                gradient(180.0, &[(0x232a32, 0.0), (0x1f262d, 1.0)]),
                gradient(180.0, &[(0x3a4450, 0.0), (0x2a323c, 1.0)]),
                &[],
            ),
        };
        if matches!(state, Pressed) {
            shadows = const { &[shadow(1.0, 1.0, 0.0, 0x99)] };
        }
        SurfaceSpec {
            fill,
            border,
            shadows,
            radius_px: RADIUS_BUTTON_PX,
        }
    }

    pub fn components(self, state: ButtonState, node: &mut Node) -> Surface {
        surface(&self.spec(state), node)
    }
}

// Elevation.dc.html L51–52
pub const fn card_spec(hover: bool, chosen: bool) -> SurfaceSpec {
    let panel = Elevation::Card.spec();
    if chosen {
        SurfaceSpec {
            fill: gradient(165.0, &[(0x323a3a, 0.0), (0x1d2329, 0.7)]),
            border: gradient(180.0, &[(0xf0cf78, 0.0), (0x8a6824, 0.7), (0x5a4416, 1.0)]),
            shadows: const {
                &[
                    PANEL_SHADOWS[0],
                    PANEL_SHADOWS[1],
                    shadow(0.0, 24.0, 0.0, 0xc89b3c40),
                ]
            },
            ..panel
        }
    } else if hover {
        SurfaceSpec {
            shadows: const { &[shadow(4.0, 10.0, 0.0, 0xa6), shadow(22.0, 44.0, 0.0, 0xb8)] },
            ..panel
        }
    } else {
        panel
    }
}

#[cfg(test)]
mod tests {
    use bevy::asset::{AssetPlugin, io::file::FileAssetReader};
    use bevy::camera::NormalizedRenderTarget;
    use bevy::picking::{
        InteractionPlugin, PickingPlugin,
        backend::{HitData, PointerHits},
        pointer::{
            Location, PointerAction, PointerButton, PointerId, PointerInput, PointerLocation,
        },
    };
    use bevy::text::LineHeight;
    use bevy::ui::{Gradient, Pressed};
    use gt_settings::{
        Dialog, DialogAnswer, DialogChosen, DialogCursor, DialogHint, DialogPanel, DialogRow,
        DialogRowNode, DialogTitle, PauseMenu, PausePage, Question,
    };

    use super::*;
    use crate::pause::MatchPhase;
    use crate::tests::{Scratch, app, tap};
    use crate::text::{PAUSE_CANCEL, PAUSE_QUIT, PAUSE_RESUME, PAUSE_SETTINGS};
    use crate::ui_feedback::fixtures::{
        move_onto, press, release, release_elsewhere, step, ui_app, ui_app_with, ui_tap,
    };
    use crate::widgets::ui_fixtures::{
        SCREEN, add_ui_layout, load_theme_fonts, open_the_screen, rect_on_screen,
    };

    fn assert_surface(app: &App, entity: Entity, spec: SurfaceSpec) {
        assert_surface_paint(app, entity, spec);
        let face = app.world().entity(entity);
        assert_eq!(face.get::<Node>().unwrap().border, UiRect::all(px(1)));
        assert_eq!(
            face.get::<BorderGradient>().unwrap().0,
            vec![Gradient::Linear(linear(spec.border))]
        );
    }

    fn assert_surface_paint(app: &App, entity: Entity, spec: SurfaceSpec) {
        let mut node = Node::default();
        let expected = surface(&spec, &mut node);
        let face = app.world().entity(entity);
        assert_eq!(
            face.get::<Node>().unwrap().border_radius,
            node.border_radius
        );
        assert_eq!(face.get::<BoxShadow>().unwrap().0, expected.shadow.0);
        assert_eq!(face.get::<BackgroundGradient>().unwrap().0, expected.fill.0);
    }

    #[test]
    fn standalone_settings_has_dialog_elevation_and_scrim() {
        let scratch = Scratch::new("raised-settings");
        let mut app = ui_app(&scratch, &[], false);
        app.world_mut().write_message(gt_settings::OpenSettings);
        step(&mut app, 0);
        let world = app.world_mut();
        let width = world.resource::<ScreenStyle>().panel_width;
        let panel = world
            .query::<(Entity, &Node)>()
            .iter(world)
            .find_map(|(e, n)| (n.width == px(width)).then_some(e))
            .unwrap();
        assert_surface(&app, panel, Elevation::Dialog.spec());
        let root = parent(&app, panel);
        assert_eq!(
            app.world().get::<BackgroundColor>(root).unwrap().0,
            modal_scrim()
        );
    }

    #[test]
    fn settings_pointer_selection_keeps_brass_and_leaves_focus_to_keyboard() {
        let scratch = Scratch::new("settings-pointer-selection");
        let mut app = ui_app(&scratch, &[], false);
        app.world_mut().write_message(gt_settings::OpenSettings);
        step(&mut app, 0);
        let resolution = assert_settings_row(&mut app, "Resolution", false);
        let hit = parent(&app, resolution);

        move_onto(&mut app, hit);
        assert_surface(&app, resolution, ButtonLook::Brass.spec(ButtonState::Hover));
        assert!(app.world().get::<Outline>(resolution).is_none());
        assert_text(&mut app, "Resolution", UiTheme::ON_ACCENT, UiFont::Body);
        assert_settings_row(&mut app, "Mode", false);

        ui_tap(&mut app, KeyCode::ArrowUp);
        assert_settings_row(&mut app, "Mode", true);
        assert_settings_row(&mut app, "Resolution", false);
    }

    #[test]
    fn template_buttons_wear_the_pressed_look() {
        let scratch = Scratch::new("raised-press");
        let mut app = ui_app(&scratch, &[], false);
        app.world_mut().write_message(gt_settings::OpenSettings);
        step(&mut app, 0);
        let label = assert_text(&mut app, "Apply", UiTheme::ON_ACCENT, UiFont::BodyMedium);
        let face = app.world().get::<ChildOf>(label).unwrap().parent();
        let hit = app.world().get::<ChildOf>(face).unwrap().parent();
        press(&mut app, hit);
        assert_surface(&app, face, ButtonLook::Brass.spec(ButtonState::Pressed));
        release_elsewhere(&mut app, hit);
        assert_surface(&app, face, ButtonLook::Brass.spec(ButtonState::Rest));
        for _ in 0..4 {
            ui_tap(&mut app, KeyCode::ArrowDown);
        }
        let label = assert_text(&mut app, "Apply", UiTheme::ON_ACCENT, UiFont::BodyMedium);
        let face = parent(&app, label);
        let hit = parent(&app, face);
        press(&mut app, hit);
        assert_surface(&app, face, ButtonLook::Brass.spec(ButtonState::Hover));
        release_elsewhere(&mut app, hit);
        assert_surface(&app, face, ButtonLook::Brass.spec(ButtonState::Hover));
        ui_tap(&mut app, KeyCode::Escape);

        app.world_mut().spawn(Dialog {
            rows: vec![DialogRow {
                confirm: Some(Question {
                    text: "Continue?".into(),
                    hint: "Choose".into(),
                    yes: "Yes".into(),
                    no: "No".into(),
                }),
                ..DialogRow::new("Continue")
            }],
            ..default()
        });
        step(&mut app, 0);
        ui_tap(&mut app, KeyCode::Enter);
        let world = app.world_mut();
        let hit = world
            .query::<(Entity, &DialogAnswer)>()
            .iter(world)
            .find_map(|(e, answer)| (!answer.yes).then_some(e))
            .unwrap();
        let face = world.get::<Children>(hit).unwrap()[0];
        let before = world.get::<BoxShadow>(face).unwrap().0.clone();
        press(&mut app, hit);
        assert_surface(&app, face, ButtonLook::Slate.spec(ButtonState::Pressed));
        release_elsewhere(&mut app, hit);
        assert_eq!(app.world().get::<BoxShadow>(face).unwrap().0, before);
    }

    #[test]
    fn question_renders_board_11_type_and_answer_actions() {
        let scratch = Scratch::new("question-layout");
        let mut app = ui_app(&scratch, &[], false);
        let root = app
            .world_mut()
            .spawn(Dialog {
                rows: vec![DialogRow {
                    confirm: Some(Question {
                        text: "Continue?".into(),
                        hint: "Choose an answer.".into(),
                        yes: "Yes".into(),
                        no: "No".into(),
                    }),
                    ..DialogRow::new("Continue")
                }],
                ..default()
            })
            .id();
        step(&mut app, 0);
        let panel = app.world().get::<Children>(root).unwrap()[0];
        let empty_actions = app.world().get::<Children>(panel).unwrap()[2];
        assert_eq!(
            app.world().get::<Node>(empty_actions).unwrap().display,
            Display::None
        );

        ui_tap(&mut app, KeyCode::Enter);
        step(&mut app, 120);
        let world = app.world();
        let panel = world.get::<Children>(root).unwrap()[0];
        let parts = world.get::<Children>(panel).unwrap();
        assert_dialog_panel(&app, panel);
        assert!(world.get::<DialogTitle>(parts[0]).is_some());
        assert_eq!(world.get::<Text>(parts[0]).unwrap().0, "Continue?");
        assert_font(&app, parts[0], UiFont::Heading, 24.0);
        assert_eq!(
            world.get::<LineHeight>(parts[0]),
            Some(&LineHeight::Px(30.0))
        );
        assert!(world.get::<DialogHint>(parts[1]).is_some());
        assert_eq!(world.get::<Text>(parts[1]).unwrap().0, "Choose an answer.");
        assert_font(&app, parts[1], UiFont::Body, 14.0);
        assert_eq!(world.get::<Node>(parts[1]).unwrap().margin.top, px(8));
        assert_eq!(
            world.get::<LineHeight>(parts[1]),
            Some(&LineHeight::Px(21.0))
        );

        let actions = parts[3];
        assert_action_group(&app, actions, FlexDirection::Row);
        let answer_hits = world.get::<Children>(actions).unwrap();
        let [yes, no] = [answer_hits[0], answer_hits[1]];
        for (hit, yes) in [(yes, true), (no, false)] {
            assert_eq!(world.get::<DialogAnswer>(hit).unwrap().yes, yes);
            assert_action(&app, hit);
        }
        let yes_face = world.get::<Children>(yes).unwrap()[0];
        let no_face = world.get::<Children>(no).unwrap()[0];
        assert_selected(&app, yes_face);
        assert_eq!(transform(&app, yes_face).translation.y, px(-2));
        ui_tap(&mut app, KeyCode::ArrowRight);
        step(&mut app, 120);
        assert_selected(&app, no_face);
        assert_eq!(transform(&app, no_face).translation.y, px(-2));
        assert!(app.world().get::<Outline>(yes_face).is_none());
    }

    fn transform(app: &App, entity: Entity) -> UiTransform {
        *app.world().get::<UiTransform>(entity).unwrap()
    }

    fn open_dialog(app: &mut App) -> (Entity, Entity) {
        let root = app.world_mut().spawn(gt_settings::Dialog::default()).id();
        step(app, 0);
        let panel = app.world().get::<Children>(root).unwrap()[0];
        assert!(app.world().get::<gt_settings::DialogPanel>(panel).is_some());
        (root, panel)
    }

    #[test]
    fn pause_and_quit_rows_share_slate_brass_and_keyboard_focus() {
        let scratch = Scratch::new("pause-quit-elevation");
        let mut app = app(&scratch, &[]);
        tap(&mut app, KeyCode::Escape);
        assert_dialog_rows(&mut app, PausePage::Menu, PAUSE_RESUME);
        tap(&mut app, KeyCode::ArrowDown);
        assert_dialog_rows(&mut app, PausePage::Menu, PAUSE_SETTINGS);

        tap(&mut app, KeyCode::ArrowDown);
        tap(&mut app, KeyCode::Enter);
        assert_dialog_rows(&mut app, PausePage::ConfirmQuit, PAUSE_CANCEL);
        tap(&mut app, KeyCode::ArrowRight);
        assert_dialog_rows(&mut app, PausePage::ConfirmQuit, PAUSE_QUIT);
        tap(&mut app, KeyCode::Escape);
        assert_dialog_rows(&mut app, PausePage::Menu, PAUSE_QUIT);
        assert!(app.should_exit().is_none());
    }

    #[test]
    fn disabled_dialog_row_stays_dim_during_keyboard_and_pointer_navigation() {
        let scratch = Scratch::new("disabled-dialog-row");
        let mut app = ui_app(&scratch, &[], false);
        app.world_mut()
            .write_message(gt_settings::SetReduceMotion(true));
        let dialog = app
            .world_mut()
            .spawn(Dialog {
                rows: vec![
                    DialogRow::new("First"),
                    DialogRow {
                        enabled: false,
                        ..DialogRow::new("Disabled")
                    },
                    DialogRow::new("Last"),
                ],
                ..default()
            })
            .id();
        step(&mut app, 0);
        let rows = dialog_faces(&mut app);
        let disabled = rows[1];
        let brass = ButtonLook::Brass.spec(ButtonState::Hover);
        let slate = ButtonLook::Slate.spec(ButtonState::Rest);
        let mut choices = app
            .world()
            .resource::<Messages<DialogChosen>>()
            .get_cursor_current();

        // The template cursor can land on a disabled row. Its painting and
        // activation still depend on whether the row is enabled.
        ui_tap(&mut app, KeyCode::ArrowDown);
        assert_eq!(app.world().get::<DialogCursor>(dialog).unwrap().lit(), 1);
        assert_disabled_dialog_face(&app, disabled);
        assert_surface(&app, rows[0], slate);
        assert!(app.world().get::<Outline>(rows[0]).is_none());
        ui_tap(&mut app, KeyCode::Enter);
        assert_eq!(choices.read(app.world().resource()).next(), None);

        ui_tap(&mut app, KeyCode::ArrowDown);
        assert_eq!(app.world().get::<DialogCursor>(dialog).unwrap().lit(), 2);
        assert_selected(&app, rows[2]);
        assert_surface(&app, rows[2], brass);

        let disabled_hit = parent(&app, disabled);
        move_onto(&mut app, disabled_hit);
        assert_eq!(app.world().get::<DialogCursor>(dialog).unwrap().lit(), 1);
        assert_disabled_dialog_face(&app, disabled);
        assert_surface(&app, rows[2], slate);
        assert!(app.world().get::<Outline>(rows[2]).is_none());
        press(&mut app, disabled_hit);
        assert_disabled_dialog_face(&app, disabled);
        release(&mut app, disabled_hit);
        assert_eq!(choices.read(app.world().resource()).next(), None);
        assert_disabled_dialog_face(&app, disabled);

        let first = parent(&app, rows[0]);
        move_onto(&mut app, first);
        assert_selected(&app, rows[0]);
        assert_surface(&app, rows[0], brass);
        assert_eq!(
            transform(&app, rows[0]),
            UiTransform::from_translation(Val2::px(0.0, -LIFT_PX))
        );
        assert_surface(&app, rows[2], slate);
        press(&mut app, first);
        assert_eq!(transform(&app, rows[0]).translation.y, px(PRESS_SINK_PX));
        assert_surface(&app, rows[0], brass);
        release_elsewhere(&mut app, dialog);
        assert_eq!(transform(&app, rows[0]).translation.y, px(-LIFT_PX));
        assert_eq!(choices.read(app.world().resource()).next(), None);
    }

    fn single_row_dialog(app: &mut App, label: &str, z: i32) -> Entity {
        let mut style = app.world().resource::<DialogDefaults>().0.clone();
        style.z = z;
        let dialog = app
            .world_mut()
            .spawn((
                Dialog {
                    rows: vec![DialogRow::new(label)],
                    ..default()
                },
                style,
            ))
            .id();
        step(app, 0);
        dialog
    }

    fn lower_row(app: &mut App, lower: Entity) -> Entity {
        let world = app.world_mut();
        world
            .query::<(Entity, &DialogRowNode)>()
            .iter(world)
            .find(|(_, row)| row.dialog == lower && row.row == 0)
            .expect("lower dialog row")
            .0
    }

    const ROW_LOCATION: Location = Location {
        target: NormalizedRenderTarget::None {
            width: 100,
            height: 100,
        },
        position: Vec2::ZERO,
    };

    const TOUCH: PointerId = PointerId::Touch(1);

    fn picking_app(scratch: &Scratch) -> App {
        ui_app_with(scratch, &[], false, |app| {
            app.add_plugins((PickingPlugin, InteractionPlugin));
            for pointer in [PointerId::Mouse, TOUCH] {
                app.world_mut()
                    .spawn((pointer, PointerLocation::new(ROW_LOCATION)));
            }
        })
    }

    fn hit_row(app: &mut App, row: Entity, pointer: PointerId) {
        let hit = HitData::new(Entity::PLACEHOLDER, 0.0, None, None);
        app.world_mut()
            .write_message(PointerHits::new(pointer, vec![(row, hit)], 0.0));
    }

    fn row_input(app: &mut App, row: Option<Entity>, pointer: PointerId, action: PointerAction) {
        if let Some(row) = row {
            hit_row(app, row, pointer);
        }
        app.world_mut()
            .write_message(PointerInput::new(pointer, ROW_LOCATION, action));
        step(app, 6);
    }

    fn press_row(app: &mut App, row: Entity, pointer: PointerId) {
        let move_onto = PointerAction::Move { delta: Vec2::X };
        row_input(app, Some(row), pointer, move_onto);
        let press = PointerAction::Press(PointerButton::Primary);
        row_input(app, Some(row), pointer, press);
    }

    fn release_row(app: &mut App, row: Entity, pointer: PointerId) {
        // Bevy clicks on the previous frame's hits. Restore hover without starting a drag.
        hit_row(app, row, pointer);
        step(app, 6);
        let release = PointerAction::Release(PointerButton::Primary);
        row_input(app, Some(row), pointer, release);
    }

    fn assert_click_chooses_once(app: &mut App, dialog: Entity, row: Entity) {
        let mut choices = app
            .world()
            .resource::<Messages<DialogChosen>>()
            .get_cursor_current();
        press_row(app, row, PointerId::Mouse);
        assert!(app.world().entity(row).contains::<Pressed>());
        assert_eq!(choices.read(app.world().resource()).next(), None);
        release_row(app, row, PointerId::Mouse);
        assert!(!app.world().entity(row).contains::<Pressed>());
        assert_eq!(
            choices
                .read(app.world().resource())
                .copied()
                .collect::<Vec<_>>(),
            [DialogChosen {
                dialog,
                choice: gt_settings::DialogChoice::Row(0),
            }]
        );
    }

    #[test]
    fn covering_a_held_dialog_row_cancels_the_click_after_uncovering() {
        let scratch = Scratch::new("dialog-hold-uncover");
        let mut app = picking_app(&scratch);
        let lower = single_row_dialog(&mut app, "Lower", 10);
        let row = lower_row(&mut app, lower);
        let mut choices = app
            .world()
            .resource::<Messages<DialogChosen>>()
            .get_cursor_current();
        press_row(&mut app, row, PointerId::Mouse);
        assert!(app.world().entity(row).contains::<Pressed>());
        assert_eq!(choices.read(app.world().resource()).next(), None);

        let upper = single_row_dialog(&mut app, "Upper", 20);
        let row = lower_row(&mut app, lower);
        assert!(!app.world().entity(row).contains::<Pressed>());
        assert_eq!(choices.read(app.world().resource()).next(), None);

        app.world_mut().despawn(upper);
        step(&mut app, 0);
        let row = lower_row(&mut app, lower);
        assert!(!app.world().entity(row).contains::<Pressed>());
        assert_eq!(choices.read(app.world().resource()).next(), None);
        release_row(&mut app, row, PointerId::Mouse);
        assert_eq!(choices.read(app.world().resource()).next(), None);

        assert_click_chooses_once(&mut app, lower, row);
    }

    fn hold_row_with_mouse_and_touch(scratch: &Scratch) -> (App, Entity, Entity) {
        let mut app = picking_app(scratch);
        let lower = single_row_dialog(&mut app, "Lower", 10);
        let row = lower_row(&mut app, lower);
        press_row(&mut app, row, PointerId::Mouse);
        press_row(&mut app, row, TOUCH);
        (app, lower, row)
    }

    fn cover_and_uncover(app: &mut App, row: Entity) {
        let upper = single_row_dialog(app, "Upper", 20);
        assert!(!app.world().entity(row).contains::<Pressed>());
        app.world_mut().despawn(upper);
        step(app, 0);
    }

    #[test]
    fn cancelling_the_only_touch_releases_the_dialog_row_without_choosing() {
        let scratch = Scratch::new("dialog-cancel-touch");
        let mut app = picking_app(&scratch);
        let dialog = single_row_dialog(&mut app, "Lower", 10);
        let row = lower_row(&mut app, dialog);
        let mut choices = app
            .world()
            .resource::<Messages<DialogChosen>>()
            .get_cursor_current();

        press_row(&mut app, row, TOUCH);
        assert!(app.world().entity(row).contains::<Pressed>());
        row_input(&mut app, Some(row), TOUCH, PointerAction::Cancel);
        assert!(!app.world().entity(row).contains::<Pressed>());
        assert_eq!(choices.read(app.world().resource()).next(), None);
        assert_click_chooses_once(&mut app, dialog, row);
    }

    #[test]
    fn cancelling_a_touch_keeps_the_dialog_row_pressed_until_mouse_release() {
        let scratch = Scratch::new("dialog-cancel-touch-with-mouse");
        let (mut app, dialog, row) = hold_row_with_mouse_and_touch(&scratch);
        let mut choices = app
            .world()
            .resource::<Messages<DialogChosen>>()
            .get_cursor_current();

        row_input(&mut app, Some(row), TOUCH, PointerAction::Cancel);
        assert!(app.world().entity(row).contains::<Pressed>());
        assert_eq!(choices.read(app.world().resource()).next(), None);
        release_row(&mut app, row, PointerId::Mouse);
        assert!(!app.world().entity(row).contains::<Pressed>());
        assert_eq!(
            choices
                .read(app.world().resource())
                .copied()
                .collect::<Vec<_>>(),
            [DialogChosen {
                dialog,
                choice: gt_settings::DialogChoice::Row(0),
            }]
        );
        assert_click_chooses_once(&mut app, dialog, row);
    }

    #[test]
    fn covering_a_row_held_by_mouse_and_touch_cancels_both_clicks() {
        let scratch = Scratch::new("dialog-hold-both");
        let (mut app, lower, row) = hold_row_with_mouse_and_touch(&scratch);
        cover_and_uncover(&mut app, row);
        let mut choices = app
            .world()
            .resource::<Messages<DialogChosen>>()
            .get_cursor_current();
        release_row(&mut app, row, PointerId::Mouse);
        assert_eq!(choices.read(app.world().resource()).next(), None);
        release_row(&mut app, row, TOUCH);
        assert_eq!(choices.read(app.world().resource()).next(), None);
        assert_click_chooses_once(&mut app, lower, row);
    }

    #[test]
    fn covering_a_row_after_touch_drags_off_cancels_the_mouse_click() {
        let scratch = Scratch::new("dialog-hold-touch-off");
        let (mut app, lower, row) = hold_row_with_mouse_and_touch(&scratch);
        let move_off = PointerAction::Move { delta: Vec2::X };
        row_input(&mut app, None, TOUCH, move_off);
        let release = PointerAction::Release(PointerButton::Primary);
        row_input(&mut app, None, TOUCH, release);
        assert!(app.world().entity(row).contains::<Pressed>());

        cover_and_uncover(&mut app, row);
        let mut choices = app
            .world()
            .resource::<Messages<DialogChosen>>()
            .get_cursor_current();
        release_row(&mut app, row, PointerId::Mouse);
        assert_eq!(choices.read(app.world().resource()).next(), None);
        assert_click_chooses_once(&mut app, lower, row);
    }

    #[test]
    fn settings_cancels_a_held_dialog_row_after_closing() {
        let scratch = Scratch::new("dialog-hold-settings");
        let mut app = picking_app(&scratch);
        let dialog = single_row_dialog(&mut app, "Resume", 10);
        let row = lower_row(&mut app, dialog);
        let mut choices = app
            .world()
            .resource::<Messages<DialogChosen>>()
            .get_cursor_current();
        press_row(&mut app, row, PointerId::Mouse);
        assert!(app.world().entity(row).contains::<Pressed>());

        app.world_mut().write_message(gt_settings::OpenSettings);
        step(&mut app, 6);
        assert!(app.world().contains_resource::<gt_settings::SettingsOpen>());
        step(&mut app, 6);
        assert!(!app.world().entity(row).contains::<Pressed>());
        ui_tap(&mut app, KeyCode::Escape);
        assert!(!app.world().contains_resource::<gt_settings::SettingsOpen>());
        assert_eq!(choices.read(app.world().resource()).next(), None);

        release_row(&mut app, row, PointerId::Mouse);
        assert_eq!(choices.read(app.world().resource()).next(), None);
    }

    #[test]
    fn ordinary_dialog_row_click_chooses_once() {
        let scratch = Scratch::new("dialog-row-click");
        let mut app = picking_app(&scratch);
        let dialog = single_row_dialog(&mut app, "Resume", 10);
        let row = lower_row(&mut app, dialog);
        assert_click_chooses_once(&mut app, dialog, row);
    }

    #[test]
    fn covered_dialog_row_ignores_clicks_and_accepts_a_fresh_press_when_uncovered() {
        let scratch = Scratch::new("dialog-covered-click");
        let mut app = ui_app(&scratch, &[], false);
        let lower = single_row_dialog(&mut app, "Lower", 10);
        let upper = single_row_dialog(&mut app, "Upper", 20);
        let row = lower_row(&mut app, lower);
        let mut choices = app
            .world()
            .resource::<Messages<DialogChosen>>()
            .get_cursor_current();
        move_onto(&mut app, row);
        press(&mut app, row);
        assert!(!app.world().entity(row).contains::<Pressed>());
        assert_eq!(choices.read(app.world().resource()).next(), None);
        release(&mut app, row);
        assert_eq!(choices.read(app.world().resource()).next(), None);

        app.world_mut().despawn(upper);
        step(&mut app, 0);
        let row = lower_row(&mut app, lower);
        assert!(!app.world().entity(row).contains::<Pressed>());
        move_onto(&mut app, row);
        press(&mut app, row);
        assert!(app.world().entity(row).contains::<Pressed>());
        assert_eq!(choices.read(app.world().resource()).next(), None);
        release(&mut app, row);
        assert!(!app.world().entity(row).contains::<Pressed>());
        assert_eq!(
            choices
                .read(app.world().resource())
                .copied()
                .collect::<Vec<_>>(),
            [DialogChosen {
                dialog: lower,
                choice: gt_settings::DialogChoice::Row(0),
            }]
        );
    }

    fn assert_disabled_dialog_face(app: &App, disabled: Entity) {
        assert_surface(app, disabled, ButtonLook::Slate.spec(ButtonState::Disabled));
        let world = app.world();
        assert_eq!(
            world.get::<BackgroundColor>(disabled).unwrap().0,
            Color::NONE
        );
        assert!(world.get::<Outline>(disabled).is_none());
        assert_eq!(transform(app, disabled), UiTransform::IDENTITY);
        let label = world.get::<Children>(disabled).unwrap()[0];
        assert_eq!(world.get::<TextColor>(label).unwrap().0, DISABLED_TEXT);
    }

    fn dialog_faces(app: &mut App) -> Vec<Entity> {
        let world = app.world_mut();
        let mut rows: Vec<_> = world
            .query::<(&DialogRowNode, &Children)>()
            .iter(world)
            // The row marker is on the input container. Its child paints the face.
            .map(|(row, children)| (row.row, children[0]))
            .collect();
        rows.sort_unstable_by_key(|&(index, _)| index);
        rows.into_iter().map(|(_, face)| face).collect()
    }

    fn assert_dialog_rows(app: &mut App, page: PausePage, selected: &str) {
        let faces = dialog_faces(app);
        let world = app.world_mut();
        assert_eq!(
            *world.resource::<State<MatchPhase>>().get(),
            MatchPhase::PauseMenu
        );
        assert_eq!(
            world.query::<&PauseMenu>().single(world).unwrap().page(),
            page
        );
        let panel = world
            .query_filtered::<Entity, With<DialogPanel>>()
            .single(world)
            .unwrap();
        let list = parent(app, parent(app, faces[0]));
        let direction = if page == PausePage::Menu {
            FlexDirection::Column
        } else {
            FlexDirection::Row
        };
        assert_action_group(app, list, direction);
        assert_dialog_panel(app, panel);
        let mut selected_count = 0;
        for face in faces {
            assert_action(app, parent(app, face));
            let world = app.world();
            let label = world.get::<Children>(face).unwrap()[0];
            let ink = world.get::<TextColor>(label).unwrap().0;
            if world.get::<Text>(label).unwrap().0 == selected {
                selected_count += 1;
                assert_eq!(ink, UiTheme::ON_ACCENT);
                assert_selected(app, face);
                assert_surface(app, face, ButtonLook::Brass.spec(ButtonState::Hover));
            } else {
                assert_eq!(ink, UiTheme::PRIMARY_TEXT);
                assert!(world.get::<Outline>(face).is_none());
                assert_surface(app, face, ButtonLook::Slate.spec(ButtonState::Rest));
            }
        }
        assert_eq!(selected_count, 1, "selected row {selected}");
    }

    fn assert_dialog_panel(app: &App, panel: Entity) {
        let node = app.world().get::<Node>(panel).unwrap();
        assert_eq!(node.width, px(520));
        assert_eq!(node.min_width, px(0));
        assert_eq!(node.max_width, percent(96));
        assert_eq!(node.padding, UiRect::all(px(24)));
        assert_surface(app, panel, Elevation::Dialog.spec());
    }

    fn assert_action_group(app: &App, group: Entity, direction: FlexDirection) {
        let node = app.world().get::<Node>(group).unwrap();
        assert_eq!(node.flex_direction, direction);
        assert_eq!(node.margin.top, px(22));
        assert_eq!(node.align_items, AlignItems::Stretch);
        assert_eq!(node.row_gap, px(12));
        assert_eq!(node.column_gap, px(12));
        let (align, wrap) = if direction == FlexDirection::Row {
            (JustifyContent::FlexEnd, FlexWrap::Wrap)
        } else {
            (JustifyContent::FlexStart, FlexWrap::NoWrap)
        };
        assert_eq!(node.justify_content, align);
        assert_eq!(node.flex_wrap, wrap);
    }

    fn assert_action(app: &App, hit: Entity) {
        let world = app.world();
        assert_eq!(world.get::<Node>(hit).unwrap().min_height, px(44));
        let face = world.get::<Children>(hit).unwrap()[0];
        assert_padding(app, face, UiRect::horizontal(px(20)));
        let label = world.get::<Children>(face).unwrap()[0];
        assert_font(app, label, UiFont::BodyMedium, 15.0);
    }

    fn assert_font(app: &App, label: Entity, role: UiFont, size: f32) {
        let world = app.world();
        let actual = world.get::<TextFont>(label).unwrap();
        let expected = world.resource::<UiTheme>().font(role, size);
        assert_eq!(actual.font, expected.font);
        assert_eq!(actual.font_size, expected.font_size);
    }

    #[test]
    fn dialog_wears_the_dialog_elevation_and_motion() {
        let scratch = Scratch::new("dialog-motion");
        let mut app = app(&scratch, &[]);
        let (root, panel) = open_dialog(&mut app);
        assert_surface(&app, panel, Elevation::Dialog.spec());
        assert_eq!(transform(&app, root), UiTransform::IDENTITY);
        assert_eq!(transform(&app, panel).translation.y, px(12));
        assert_eq!(transform(&app, panel).scale, Vec2::splat(0.96));
        assert_eq!(
            app.world().get::<BackgroundColor>(root).unwrap().0.alpha(),
            0.0
        );
        step(&mut app, 180);
        assert_eq!(transform(&app, panel), UiTransform::IDENTITY);
        assert_eq!(
            app.world().get::<BackgroundColor>(root).unwrap().0,
            SCRIM.with_alpha(SCRIM_ALPHA)
        );
    }

    #[test]
    fn notice_slides_in_on_the_ease_out_curve() {
        let scratch = Scratch::new("notice-motion");
        let mut app = app(&scratch, &[]);
        let notice = app
            .world_mut()
            .spawn((gt_hud::Notice::default(), Text::new("Ready")))
            .id();
        step(&mut app, 0);
        assert_surface(&app, notice, Elevation::Panel.spec());
        assert_eq!(transform(&app, notice).translation.x, px(48));
        step(&mut app, 120);
        let Val::Px(x) = transform(&app, notice).translation.x else {
            panic!("expected pixels")
        };
        assert!(x > 0.0 && x < 24.0);
        step(&mut app, 120);
        assert_eq!(transform(&app, notice), UiTransform::IDENTITY);
    }

    #[test]
    fn reduce_motion_finishes_a_dialog_tween_in_progress() {
        let scratch = Scratch::new("reduce-running");
        let mut app = app(&scratch, &[]);
        let notice = app
            .world_mut()
            .spawn((gt_hud::Notice::default(), Text::new("Ready")))
            .id();
        let (_, panel) = open_dialog(&mut app);
        step(&mut app, 90);
        for entity in [panel, notice] {
            assert_ne!(transform(&app, entity), UiTransform::IDENTITY);
        }
        app.world_mut()
            .write_message(gt_settings::SetReduceMotion(true));
        step(&mut app, 1);
        for entity in [panel, notice] {
            assert_eq!(transform(&app, entity), UiTransform::IDENTITY);
        }
        let changed = app.world().resource_ref::<NoticeStyle>().last_changed();
        step(&mut app, 1);
        assert_eq!(
            app.world().resource_ref::<NoticeStyle>().last_changed(),
            changed
        );
    }

    #[test]
    fn reduce_motion_row_is_in_settings() {
        let scratch = Scratch::new("reduce-reload");
        let mut app = ui_app(&scratch, &[], false);
        app.world_mut().write_message(gt_settings::OpenSettings);
        step(&mut app, 0);
        assert_text(
            &mut app,
            "Reduce motion",
            UiTheme::PRIMARY_TEXT,
            UiFont::Body,
        );
        for _ in 0..3 {
            ui_tap(&mut app, KeyCode::ArrowDown);
        }
        ui_tap(&mut app, KeyCode::ArrowRight);
        assert!(!app.world().resource::<gt_settings::ReduceMotion>().on());
        ui_tap(&mut app, KeyCode::ArrowDown);
        ui_tap(&mut app, KeyCode::Enter);
        assert!(app.world().resource::<gt_settings::ReduceMotion>().setting);
        drop(app);
        let mut fresh = ui_app(&scratch, &[], false);
        assert!(
            fresh
                .world()
                .resource::<gt_settings::ReduceMotion>()
                .setting
        );
        assert!(fresh.world().resource::<NoticeStyle>().motion.reduce);
        let (_, panel) = open_dialog(&mut fresh);
        assert_eq!(transform(&fresh, panel), UiTransform::IDENTITY);
    }

    #[test]
    fn settings_spawned_panel_and_text_use_ui_theme() {
        let scratch = Scratch::new("settings_theme");
        let mut app = app(&scratch, &[]);
        tap(&mut app, KeyCode::Escape);
        tap(&mut app, KeyCode::ArrowDown);
        tap(&mut app, KeyCode::Enter);

        let width = app.world().resource::<ScreenStyle>().panel_width;
        let world = app.world_mut();
        let (entity, panel, fill, border) = world
            .query::<(Entity, &Node, &BackgroundColor, &BorderColor)>()
            .iter(world)
            .find(|(_, node, _, _)| node.width == Val::Px(width))
            .expect("the Settings panel");
        assert_eq!(fill.0, UiTheme::PANEL_BG);
        assert_eq!(*border, BorderColor::all(UiTheme::PANEL_BORDER));
        assert_eq!(panel.border, UiRect::all(Val::Px(1.0)));
        assert_eq!(panel.padding, UiRect::all(px(16)));
        assert_eq!(panel.row_gap, px(16));
        assert_eq!(panel.max_height, percent(98));
        let root = parent(&app, entity);
        assert_eq!(
            app.world().get::<BackgroundColor>(root).unwrap().0,
            Color::NONE
        );

        assert_text(&mut app, "Audio", UiTheme::PRIMARY_TEXT, UiFont::BodyMedium);
        assert_text(&mut app, "1280x720", UiTheme::PRIMARY_TEXT, UiFont::Mono);
        assert_selected_tab(&mut app, "Display");
        let label = assert_text(&mut app, "Mode", UiTheme::ON_ACCENT, UiFont::Body);
        assert_font(&app, label, UiFont::Body, 16.0);
        let mode = assert_settings_row(&mut app, "Mode", true);
        for label in ["Resolution", "VSync", "Reduce motion"] {
            assert_settings_row(&mut app, label, false);
        }
        let row = parent(&app, mode);
        let body = parent(&app, row);
        assert_eq!(
            app.world().get::<Node>(body).unwrap().row_gap,
            px(ROW_GAP_PX)
        );
        let group = *app.world().get::<Children>(row).unwrap().last().unwrap();
        let controls = app.world().get::<Children>(group).unwrap();
        let arrows = [(controls[0], "<"), (controls[2], ">")];
        for (arrow, text) in arrows {
            let face = app.world().get::<Children>(arrow).unwrap()[0];
            assert_padding(&app, face, UiRect::axes(px(6), px(2)));
            assert_surface(&app, face, ButtonLook::Slate.spec(ButtonState::Rest));
            let label = app.world().get::<Children>(face).unwrap()[0];
            assert_eq!(app.world().get::<Text>(label).unwrap().0, text);
            assert_eq!(
                app.world().get::<TextColor>(label).unwrap().0,
                UiTheme::PRIMARY_TEXT
            );
        }

        assert_apply(&mut app, false);
        tap(&mut app, KeyCode::ArrowDown);
        assert_settings_row(&mut app, "Resolution", true);
        assert_text(&mut app, "1280x720", UiTheme::ON_ACCENT, UiFont::Mono);
        assert_settings_row(&mut app, "Mode", false);
        for _ in 0..3 {
            tap(&mut app, KeyCode::ArrowDown);
        }
        assert_apply(&mut app, true);
        assert_settings_row(&mut app, "Resolution", false);

        tap(&mut app, KeyCode::Tab);
        assert_text(
            &mut app,
            "Display",
            UiTheme::PRIMARY_TEXT,
            UiFont::BodyMedium,
        );
        assert_selected_tab(&mut app, "Audio");
        assert_settings_row(&mut app, "Master", true);
        tap(&mut app, KeyCode::Tab);
        tap(&mut app, KeyCode::Tab);
        assert_selected_tab(&mut app, "Controls");
        assert_settings_row(&mut app, crate::text::PAUSE_CONTROL, true);
        assert_settings_row(&mut app, "Stop the selection", false);
        let reset = assert_text(&mut app, "Reset", UiTheme::PRIMARY_TEXT, UiFont::BodyMedium);
        assert_padding(&app, parent(&app, reset), UiRect::axes(px(8), px(2)));
        let apply = assert_text(&mut app, "Apply", UiTheme::ON_ACCENT, UiFont::BodyMedium);
        let back = assert_text(&mut app, "Back", UiTheme::PRIMARY_TEXT, UiFont::BodyMedium);
        let world = app.world();
        assert_eq!(world.get::<Node>(body).unwrap().min_height, px(0));
        let body_children = world.get::<Children>(body).unwrap();
        assert_eq!(body_children.len(), 3);
        let viewport = world.get::<Node>(body_children[1]).unwrap();
        assert_eq!(viewport.overflow, Overflow::scroll_y());
        assert_eq!(viewport.min_height, px(0));
        for label in [apply, back] {
            let hit = parent(&app, parent(&app, label));
            assert_eq!(parent(&app, hit), body_children[2]);
            assert_action(&app, hit);
        }
        assert_surface(
            &app,
            parent(&app, back),
            ButtonLook::Slate.spec(ButtonState::Rest),
        );
        tap(&mut app, KeyCode::Tab);
        assert_selected_tab(&mut app, "Display");
    }

    #[test]
    fn settings_display_confirmation_uses_board_11_actions_and_restores_the_screen() {
        use gt_settings::{
            DisplayMode, DisplaySettings, PendingDisplay, RevertDisplay, SetDisplay,
        };

        let scratch = Scratch::new("settings-confirm-layout");
        let mut app = ui_app(&scratch, &[], false);
        app.world_mut().write_message(gt_settings::OpenSettings);
        step(&mut app, 0);
        app.world_mut().write_message(SetDisplay(DisplaySettings {
            mode: DisplayMode::Borderless,
            ..default()
        }));
        step(&mut app, 0);
        step(&mut app, 120);
        assert!(app.world().contains_resource::<PendingDisplay>());
        let keep = assert_text(&mut app, "Keep", UiTheme::ON_ACCENT, UiFont::BodyMedium);
        let revert = assert_text(&mut app, "Revert", UiTheme::ON_ACCENT, UiFont::BodyMedium);
        let keep_hit = parent(&app, parent(&app, keep));
        let revert_hit = parent(&app, parent(&app, revert));
        let body = parent(&app, keep_hit);
        assert_eq!(parent(&app, revert_hit), body);
        assert_action(&app, keep_hit);
        assert_action(&app, revert_hit);

        let panel = parent(&app, body);
        assert_dialog_panel(&app, panel);
        let world = app.world();
        let panel_node = world.get::<Node>(panel).unwrap();
        assert_eq!(panel_node.height, Val::Auto);
        assert_eq!(panel_node.flex_direction, FlexDirection::ColumnReverse);
        assert_eq!(panel_node.row_gap, px(22));
        let actions = world.get::<Node>(body).unwrap();
        assert_eq!(actions.flex_direction, FlexDirection::Row);
        assert_eq!(actions.justify_content, JustifyContent::FlexEnd);
        assert_eq!((actions.row_gap, actions.column_gap), (px(12), px(12)));
        assert_eq!(actions.flex_wrap, FlexWrap::Wrap);
        let note = world.get::<Children>(panel).unwrap()[1];
        let number = world.get::<Children>(note).unwrap()[0];
        assert_font(&app, note, UiFont::Body, 14.0);
        assert_font(&app, number, UiFont::Mono, 14.0);
        assert_selected(&app, parent(&app, revert));
        assert_eq!(transform(&app, parent(&app, revert)).translation.y, px(-2));

        app.world_mut().write_message(RevertDisplay);
        step(&mut app, 0);
        let world = app.world();
        assert!(!world.contains_resource::<PendingDisplay>());
        let screen = world.resource::<ScreenStyle>();
        assert_eq!(
            world.get::<Node>(body).unwrap().flex_direction,
            FlexDirection::Column
        );
        let panel = world.get::<Node>(panel).unwrap();
        assert_eq!(panel.width, px(screen.panel_width));
        assert_eq!(panel.padding, UiRect::all(px(24)));
        assert_eq!(panel.row_gap, px(16));
        assert_font(&app, note, UiFont::Body, 16.0);
    }

    const SMALL_SCREEN: UVec2 = UVec2::new(720, 400);

    fn settings_layout(scratch: &Scratch, size: UVec2, extra_rows: usize) -> (App, Entity) {
        let mut app = crate::tests::base_app(scratch, &[]);
        add_ui_layout(&mut app);
        add_ui_theme(&mut app);
        crate::home::add_news_settings(&mut app, crate::home::text::HomeText::builtin().unwrap());
        let window = open_the_screen(&mut app);
        app.update();
        load_theme_fonts(&mut app);
        resize_settings(&mut app, window, size);
        // The shipped Game page has only two rows. Exercise overflow with extra choices.
        let mut game = app.world_mut().resource_mut::<gt_settings::GameRows>();
        for i in 0..extra_rows {
            let row = gt_settings::GameRow {
                key: format!("extra_{i}"),
                label: format!("Extra {i}"),
                choices: vec![gt_settings::GameChoice {
                    value: "on".into(),
                    label: "On".into(),
                }],
                default: "on".into(),
            };
            game.register_game_row(row).unwrap();
        }
        app.world_mut().write_message(gt_settings::OpenSettings);
        app.update();
        (app, window)
    }

    fn resize_settings(app: &mut App, window: Entity, size: UVec2) {
        app.update();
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
        assert_eq!(
            app.world()
                .get::<Window>(window)
                .unwrap()
                .resolution
                .physical_size(),
            size
        );
    }

    fn children_of(app: &App, entity: Entity) -> &[Entity] {
        app.world()
            .get::<Children>(entity)
            .map_or(&[], |children| &children[..])
    }

    fn assert_inside(inner: Rect, outer: Rect) {
        assert!(
            outer.contains(inner.min) && outer.contains(inner.max),
            "{inner:?} outside {outer:?}"
        );
    }

    fn assert_row_text(app: &App, entity: Entity, row: Rect) {
        use bevy::text::TextLayoutInfo;
        if let Some(text) = app.world().get::<Text>(entity) {
            let layout = app.world().get::<TextLayoutInfo>(entity).unwrap();
            let bounds = rect_on_screen(app, entity);
            assert!(!layout.glyphs.is_empty(), "{}", text.0);
            assert!(layout.size.y <= 21.0, "{} wraps", text.0);
            assert!(
                layout.size.x <= bounds.width() + 1.0,
                "{} overflows",
                text.0
            );
            assert_inside(bounds, row);
            if text.0 == "Reset" {
                assert_font(app, entity, UiFont::BodyMedium, 15.0);
            }
        }
        for &child in children_of(app, entity) {
            assert_row_text(app, child, row);
        }
    }

    fn assert_column_gaps(app: &App, rows: &[Entity], gap: f32) {
        for pair in rows.windows(2) {
            let above = rect_on_screen(app, pair[0]);
            let below = rect_on_screen(app, pair[1]);
            assert_eq!(below.min.y - above.max.y, gap);
        }
    }

    fn line_center_y(app: &App, entity: Entity) -> f32 {
        let layout = app
            .world()
            .get::<bevy::text::TextLayoutInfo>(entity)
            .unwrap();
        rect_on_screen(app, entity).min.y + layout.size.y / 2.0
    }

    fn assert_settings_rows(app: &App, rows: &[Entity], gap: f32, binding_height: f32) {
        for &row in rows {
            assert_row_text(app, row, rect_on_screen(app, row));
            if let &[_, label, group] = children_of(app, row) {
                let controls = children_of(app, group);
                let (value, height) = match *controls {
                    [value, reset] => {
                        let hit = rect_on_screen(app, reset);
                        assert_eq!(hit.height(), 26.);
                        assert_eq!(hit.center().y, rect_on_screen(app, row).center().y);
                        (value, binding_height)
                    }
                    [_, value, _] => (value, 38.0),
                    _ => panic!("unexpected controls {controls:?}"),
                };
                assert_eq!(rect_on_screen(app, row).height(), height);
                let label_y = line_center_y(app, label);
                let value_y = line_center_y(app, value);
                for pair in controls.windows(2) {
                    let left = rect_on_screen(app, pair[0]);
                    let right = rect_on_screen(app, pair[1]);
                    assert_eq!(right.min.x - left.max.x, gap);
                    let button = if pair[0] == value { pair[1] } else { pair[0] };
                    let face = children_of(app, button)[0];
                    let center = rect_on_screen(app, face).center().y;
                    assert!((label_y - center).abs() <= 1.0, "{label_y} vs {center}");
                    assert!((value_y - center).abs() <= 1.0, "{value_y} vs {center}");
                }
            }
        }
    }

    fn settings_button(app: &mut App, caption: &str) -> Entity {
        let world = app.world_mut();
        let (label, _) = world
            .query::<(Entity, &Text)>()
            .iter(world)
            .find(|(_, text)| text.0 == caption)
            .unwrap();
        parent(app, parent(app, label))
    }

    fn assert_page(app: &mut App, tab: &str, size: UVec2, inset: f32, gap: f32) -> Vec<Rect> {
        assert_selected_tab(app, tab);
        let selected = settings_button(app, tab);
        let tabs = parent(app, selected);
        let body = parent(app, tabs);
        let panel = parent(app, body);
        let screen = Rect::from_corners(Vec2::ZERO, size.as_vec2());
        let frame = rect_on_screen(app, panel);
        assert_inside(frame, screen);
        assert_eq!(frame.width(), 560.0);
        let dense = (1072..=1275).contains(&size.y);
        let tallest = if dense { 1050. } else { 1250. };
        let top = ((screen.height() - tallest) / 2.0).max(screen.height() * 0.01);
        assert_eq!(frame.min.y, top.round());
        assert!(frame.height() <= screen.height() * 0.98 + 1.0);
        let bindings = tab == "Controls";
        if bindings && dense {
            assert_eq!(frame.height(), template_surfaces::DENSE_CONTROLS_HEIGHT_PX);
        } else if bindings && size.y >= 1276 {
            assert_eq!(frame.height(), template_surfaces::CONTROLS_HEIGHT_PX);
        }
        let content = rect_on_screen(app, body);
        let note = rect_on_screen(app, children_of(app, panel)[1]);
        let border_and_inset = inset + 1.0;
        assert_eq!(content.min - frame.min, Vec2::splat(border_and_inset));
        assert_eq!(frame.max.x - content.max.x, border_and_inset);
        assert_eq!(frame.max.y - note.max.y, border_and_inset);
        let tab_line = rect_on_screen(app, tabs);
        assert_eq!(children_of(app, tabs).len(), 5);
        for &hit in children_of(app, tabs) {
            let face = children_of(app, hit)[0];
            assert_font(app, children_of(app, face)[0], UiFont::BodyMedium, 15.0);
            assert_row_text(app, hit, tab_line);
        }
        let apply = settings_button(app, "Apply");
        let back = settings_button(app, "Back");
        for action in [apply, back] {
            let hit = rect_on_screen(app, action);
            assert_inside(hit, content);
            assert_eq!(hit.height(), 44.0);
            assert_row_text(app, action, hit);
        }
        let apply = rect_on_screen(app, apply);
        let back = rect_on_screen(app, back);
        assert_eq!(back.min.y - apply.max.y, gap);
        assert_eq!(
            note.min.y - back.max.y,
            if size.y == 240 { 0.0 } else { 16.0 }
        );
        let parts = &children_of(app, body)[1..];
        let rows = if let &[viewport, footer] = parts {
            let rows = children_of(app, children_of(app, viewport)[0]);
            let visible = assert_whole_rows(app, viewport, footer, gap);
            if tab == "Controls" {
                assert_eq!(rows.len(), 21);
                assert_eq!(rect_on_screen(app, rows[20]).height(), 44.);
                assert_eq!(
                    visible,
                    match size.y {
                        400 => 4,
                        720 => 9,
                        1071 => 16,
                        1072.. => 21,
                        _ => unreachable!(),
                    }
                );
            }
            rows
        } else {
            let rows = &parts[..parts.len() - 2];
            assert_eq!(
                apply.min.y - rect_on_screen(app, *rows.last().unwrap()).max.y,
                2.0 * gap
            );
            rows
        };
        let (row_gap, binding_height) = if bindings && dense {
            (6., 32.)
        } else {
            (gap, 36.)
        };
        assert_column_gaps(app, rows, row_gap);
        assert!(LIFT_PX + FOCUS_RING_PX + FOCUS_RING_OFFSET_PX <= row_gap + 1.);
        assert_eq!(
            rect_on_screen(app, rows[0]).min.y - tab_line.max.y,
            2.0 * gap
        );
        assert_settings_rows(app, rows, gap, binding_height);
        children_of(app, tabs)
            .iter()
            .map(|&hit| rect_on_screen(app, hit))
            .collect()
    }

    fn assert_whole_rows(app: &App, viewport: Entity, footer: Entity, gap: f32) -> usize {
        let view = rect_on_screen(app, viewport);
        let rows = children_of(app, children_of(app, viewport)[0]);
        let visible: Vec<_> = rows
            .iter()
            .map(|&row| rect_on_screen(app, row))
            .filter(|row| row.min.y < view.max.y && row.max.y > view.min.y)
            .collect();
        let bottom = visible.last().unwrap().max.y;
        let hidden = rect_on_screen(app, *rows.last().unwrap()).max.y > bottom;
        let top = visible[0].min.y - view.min.y;
        assert!(
            top == 7.0 || (!hidden && top == -1.0),
            "top clearance {top}"
        );
        assert_eq!(view.max.y - bottom, 7.0);
        let actions = children_of(app, footer);
        let apply = rect_on_screen(app, actions[0]);
        assert_eq!(apply.min.y - bottom, 2.0 * gap);
        let sign = actions
            .iter()
            .find(|&&id| app.world().get::<whole_rows::MoreBelow>(id).is_some());
        assert_eq!(sign.is_some(), hidden);
        if let Some(&sign) = sign {
            let bounds = rect_on_screen(app, sign);
            assert_eq!(bounds.center(), Vec2::new(apply.center().x, bottom + gap));
            assert_eq!(bounds.size(), Vec2::new(10., 6.));
            assert_eq!(app.world().get::<Pickable>(sign), Some(&Pickable::IGNORE));
        }
        visible.len()
    }

    fn assert_scrolling(app: &mut App, window: Entity, gap: f32) {
        use crate::camera::wheel_tests::wheel_over;
        use bevy::input::mouse::MouseScrollUnit::Pixel;

        let apply = settings_button(app, "Apply");
        let footer = parent(app, apply);
        let viewport = children_of(app, parent(app, footer))[1];
        let view = rect_on_screen(app, viewport);
        let rows = children_of(app, children_of(app, viewport)[0]).to_vec();
        let last = *rows.last().unwrap();
        if rect_on_screen(app, last).max.y > view.max.y {
            wheel_over(app, window, viewport, Pixel, -40.0);
            assert_whole_rows(app, viewport, footer, gap);
            assert_eq!(rect_on_screen(app, rows[1]).min.y, view.min.y + 7.0);
            let changed = app
                .world()
                .entity(viewport)
                .get_ref::<ScrollPosition>()
                .unwrap()
                .last_changed();
            app.update();
            assert_eq!(
                app.world()
                    .entity(viewport)
                    .get_ref::<ScrollPosition>()
                    .unwrap()
                    .last_changed(),
                changed
            );
            wheel_over(app, window, viewport, Pixel, -10000.0);
            assert_whole_rows(app, viewport, footer, gap);
            assert_inside(rect_on_screen(app, last), rect_on_screen(app, viewport));
            wheel_over(app, window, viewport, Pixel, 10000.0);
            assert_whole_rows(app, viewport, footer, gap);
            assert_eq!(rect_on_screen(app, rows[0]).min.y, view.min.y + 7.0);
        }
        for (index, &row) in rows.iter().enumerate() {
            if index > 0 {
                tap(app, KeyCode::ArrowDown);
            }
            assert_whole_rows(app, viewport, footer, gap);
            let view = rect_on_screen(app, viewport);
            let hit = rect_on_screen(app, row);
            assert!(hit.min.y >= view.min.y + 7.0 && hit.max.y <= view.max.y - 7.0);
            assert_eq!(
                app.world().get::<Outline>(children_of(app, row)[0]),
                Some(&focus_outline())
            );
        }
    }

    #[derive(Clone, Copy)]
    struct Controls {
        body: Entity,
        window: Entity,
    }

    impl Controls {
        fn open(scratch: &Scratch, size: UVec2) -> (App, Self) {
            let (mut app, window) = settings_layout(scratch, size, 0);
            for _ in 0..3 {
                tap(&mut app, KeyCode::Tab);
            }
            let tab = settings_button(&mut app, "Controls");
            let body = parent(&app, parent(&app, tab));
            (app, Self { body, window })
        }

        fn view(self, app: &App) -> Entity {
            children_of(app, self.body)[1]
        }

        fn row(self, app: &App, index: usize) -> Entity {
            if index >= 21 {
                return children_of(app, children_of(app, self.body)[2])[index - 21];
            }
            children_of(app, children_of(app, self.view(app))[0])[index]
        }

        fn binding(self, app: &App, index: usize) -> &[Entity] {
            children_of(app, children_of(app, self.row(app, index))[2])
        }

        fn note(self, app: &App) -> &str {
            let note = children_of(app, parent(app, self.body))[1];
            &app.world().get::<Text>(note).unwrap().0
        }

        fn offset(self, app: &App) -> f32 {
            let view = self.view(app);
            let offset = app.world().get::<ScrollPosition>(view).unwrap().y;
            let first = rect_on_screen(app, self.row(app, 0));
            assert_eq!(rect_on_screen(app, view).min.y + 7. - first.min.y, offset);
            offset
        }

        fn wheel(self, app: &mut App, pixels: f32, expected: f32) {
            let view = self.view(app);
            crate::camera::wheel_tests::wheel_over(
                app,
                self.window,
                view,
                bevy::input::mouse::MouseScrollUnit::Pixel,
                -pixels,
            );
            stable_frames(app, |app| {
                assert_eq!(self.offset(app), expected);
                app.world()
                    .entity(view)
                    .get_ref::<ScrollPosition>()
                    .unwrap()
                    .last_changed()
            });
        }

        fn navigate(self, app: &mut App, key: KeyCode, index: usize) {
            let before = self.offset(app);
            settings_key(app, key);
            stable_frames(app, |app| {
                let row = self.row(app, index);
                assert_eq!(
                    app.world().get::<Outline>(children_of(app, row)[0]),
                    Some(&focus_outline())
                );
                let offset = self.offset(app);
                if index < 21 {
                    let view = rect_on_screen(app, self.view(app));
                    let hit = rect_on_screen(app, row);
                    assert!(hit.min.y >= view.min.y + 7. && hit.max.y <= view.max.y - 7.);
                    match (index, key) {
                        (0, KeyCode::ArrowDown) => assert_eq!(offset, 0.),
                        (20, KeyCode::ArrowUp) => assert_eq!(offset, 12. * 48.),
                        _ => assert!((offset - before).abs() <= 48.),
                    }
                } else {
                    assert_eq!(offset, before);
                }
                (offset, rect_on_screen(app, row))
            });
        }

        fn check_hold(self, app: &mut App, key: &str, message: &str) {
            stable_frames(app, |app| {
                let row = rect_on_screen(app, self.row(app, 3));
                assert_inside(row, rect_on_screen(app, self.view(app)));
                let value = self.binding(app, 3)[0];
                assert_eq!(app.world().get::<Text>(value).unwrap().0, key);
                assert_eq!(self.note(app), message);
                (row, self.offset(app))
            });
        }
    }

    fn stable_frames<T: PartialEq + std::fmt::Debug>(app: &mut App, check: impl Fn(&App) -> T) {
        let first = check(app);
        app.update();
        app.update();
        assert_eq!(check(app), first);
    }

    fn settings_key(app: &mut App, key: KeyCode) {
        use bevy::input::ButtonState;
        crate::tests::key(app, key, ButtonState::Pressed);
        app.update();
        crate::tests::key(app, key, ButtonState::Released);
    }

    fn settings_click(app: &mut App, entity: Entity) {
        use bevy::picking::events::{Pointer, PointerClick};
        app.world_mut().trigger(PointerClick {
            entity,
            pointer: Pointer::new(PointerId::Mouse, ROW_LOCATION),
            button: PointerButton::Primary,
            hit: HitData::new(Entity::PLACEHOLDER, 0., None, None),
            duration: std::time::Duration::ZERO,
            count: 1,
        });
        app.update();
    }

    #[test]
    fn controls_reveal_once_per_key_in_both_directions() {
        let scratch = Scratch::new("controls-keys");
        let (mut app, controls) = Controls::open(&scratch, SCREEN);
        for index in 1..=22 {
            controls.navigate(&mut app, KeyCode::ArrowDown, index);
            if index <= 8 {
                assert_eq!(controls.offset(&app), 0.);
            }
        }
        controls.navigate(&mut app, KeyCode::ArrowDown, 0);
        controls.navigate(&mut app, KeyCode::ArrowUp, 22);
        for index in (0..22).rev() {
            controls.navigate(&mut app, KeyCode::ArrowUp, index);
        }
        assert_eq!(controls.offset(&app), 0.);
    }

    const CAPTURE_PROMPT: &str = "Press a key (Esc cancels)";

    #[test]
    fn controls_keep_the_clicked_binding_through_capture_swap_and_reset() {
        let scratch = Scratch::new("controls-click");
        let (mut app, controls) = Controls::open(&scratch, SMALL_SCREEN);
        for (old, key, new, message) in [
            ("H", KeyCode::KeyK, "K", ""),
            ("K", KeyCode::KeyS, "S", "Swapped with Stop the selection"),
        ] {
            let row = controls.row(&app, 3);
            settings_click(&mut app, row);
            controls.check_hold(&mut app, old, CAPTURE_PROMPT);
            settings_key(&mut app, key);
            controls.check_hold(&mut app, new, message);
        }
        let reset = controls.binding(&app, 3)[1];
        settings_click(&mut app, reset);
        controls.check_hold(&mut app, "H", "");
        let stop = controls.binding(&app, 1)[0];
        assert_eq!(app.world().get::<Text>(stop).unwrap().0, "K");
        controls.wheel(&mut app, 10000., 17. * 44.);
        let all = controls.row(&app, 20);
        settings_click(&mut app, all);
        stable_frames(&mut app, |app| {
            let stop = controls.binding(app, 1)[0];
            assert_eq!(app.world().get::<Text>(stop).unwrap().0, "S");
            assert_eq!(controls.offset(app), 17. * 44.);
            assert_inside(
                rect_on_screen(app, controls.row(app, 20)),
                rect_on_screen(app, controls.view(app)),
            );
        });
    }

    #[test]
    fn controls_accumulate_pixels_and_reverse_at_either_end() {
        let scratch = Scratch::new("controls-pixels");
        let (mut app, controls) = Controls::open(&scratch, SCREEN);
        for pixels in [20., -20., 10.] {
            controls.wheel(&mut app, pixels, 0.);
        }
        let end = 12. * 48.;
        for pixels in [10000., -20., 20., -10.] {
            controls.wheel(&mut app, pixels, end);
        }
        controls.wheel(&mut app, -10000., 0.);
        for expected in [0., 0., 48., 48., 48.] {
            controls.wheel(&mut app, 10., expected);
        }
    }

    #[test]
    fn controls_keep_wheel_position_while_capture_opens_and_closes() {
        let scratch = Scratch::new("controls-away");
        let (mut app, controls) = Controls::open(&scratch, SMALL_SCREEN);
        controls.wheel(&mut app, 220., 220.);
        for (key, message) in [(KeyCode::Enter, CAPTURE_PROMPT), (KeyCode::Escape, "")] {
            settings_key(&mut app, key);
            stable_frames(&mut app, |app| {
                assert_eq!(controls.note(app), message);
                assert_eq!(controls.offset(app), 220.);
            });
        }
    }

    #[test]
    fn controls_fit_through_reset_all_at_full_hd() {
        let scratch = Scratch::new("controls-full-hd");
        let (mut app, controls) = Controls::open(&scratch, UVec2::new(1920, 1080));
        controls.wheel(&mut app, 10000., 0.);
        stable_frames(&mut app, |app| {
            let node = app.world().get::<ComputedNode>(controls.view(app)).unwrap();
            assert!(node.content_size().y <= node.size().y);
            let face = children_of(app, controls.row(app, 20))[0];
            let label = children_of(app, face)[0];
            assert_eq!(app.world().get::<Text>(label).unwrap().0, "Reset all");
        });
    }

    fn assert_dense_note(app: &mut App, window: Entity) {
        use crate::camera::wheel_tests::wheel_over;
        use bevy::input::mouse::MouseScrollUnit::Pixel;

        let tab = settings_button(app, "Controls");
        let body = parent(app, parent(app, tab));
        let controls = Controls { body, window };
        let row = controls.row(app, 19);
        settings_click(app, row);
        stable_frames(app, |app| {
            assert_eq!(controls.note(app), CAPTURE_PROMPT);
            let viewport = controls.view(app);
            let rows = children_of(app, children_of(app, viewport)[0]);
            let view = rect_on_screen(app, viewport);
            assert_eq!(rect_on_screen(app, parent(app, body)).min.y, 15.);
            assert_eq!(rect_on_screen(app, rows[0]).height(), 32.);
            assert_column_gaps(app, rows, 6.);
            assert_eq!(rect_on_screen(app, rows[20]).min.y, view.max.y);
            assert_eq!(children_of(app, children_of(app, body)[2]).len(), 3);
            view
        });
        let viewport = controls.view(app);
        wheel_over(app, window, viewport, Pixel, -10000.);
        stable_frames(app, |app| {
            let view = rect_on_screen(app, viewport);
            assert_eq!(rect_on_screen(app, controls.row(app, 1)).min.y, view.min.y);
            assert_inside(rect_on_screen(app, controls.row(app, 20)), view);
            view
        });
        settings_key(app, KeyCode::Escape);
        stable_frames(app, |app| {
            assert_eq!(controls.note(app), "");
            let footer = children_of(app, body)[2];
            assert_eq!(assert_whole_rows(app, controls.view(app), footer, 12.), 21);
        });
    }

    const TALL: UVec2 = UVec2::new(3200, 1800);

    #[test]
    fn settings_tabs_fit_at_both_spacings() {
        let boundaries = [1071, 1072, 1080, 1275, 1276].map(|height| UVec2::new(1920, height));
        for size in [SCREEN, SMALL_SCREEN, TALL].into_iter().chain(boundaries) {
            let (inset, gap) = if size == SMALL_SCREEN {
                (16., 8.)
            } else {
                (24., 12.)
            };
            let scratch = Scratch::new("settings-tabs");
            let (mut app, window) = settings_layout(&scratch, size, 0);
            let display = assert_page(&mut app, "Display", size, inset, gap);
            for tab in ["Audio", "Graphics", "Controls", "Game"] {
                tap(&mut app, KeyCode::Tab);
                assert_eq!(
                    assert_page(&mut app, tab, size, inset, gap),
                    display,
                    "{tab}"
                );
                if matches!(tab, "Controls" | "Game") {
                    assert_scrolling(&mut app, window, gap);
                }
                if tab == "Controls" && size.y == 1080 {
                    assert_dense_note(&mut app, window);
                }
            }
            let scratch = Scratch::new("settings-long-game");
            let (mut app, window) = settings_layout(&scratch, size, 5);
            for _ in 0..4 {
                tap(&mut app, KeyCode::Tab);
            }
            assert_eq!(assert_page(&mut app, "Game", size, inset, gap), display);
            assert_scrolling(&mut app, window, gap);
        }
    }

    #[test]
    fn open_settings_follows_window_height_in_ui_pixels() {
        let scratch = Scratch::new("settings-resize");
        let (mut app, window) = settings_layout(&scratch, SCREEN, 0);
        assert_page(&mut app, "Display", SCREEN, 24.0, 12.0);
        for (height, inset, gap) in [(480, 24.0, 12.0), (479, 16.0, 8.0), (400, 16.0, 8.0)] {
            let size = UVec2::new(720, height);
            resize_settings(&mut app, window, size);
            assert_page(&mut app, "Display", size, inset, gap);
        }
        resize_settings(&mut app, window, SCREEN);
        assert_page(&mut app, "Display", SCREEN, 24.0, 12.0);
        for (scale, gap) in [(1.5, 12.0), (1.51, 8.0)] {
            app.insert_resource(UiScale(scale));
            app.update();
            let display = settings_button(&mut app, "Display");
            let tabs = parent(&app, display);
            let first = children_of(&app, parent(&app, tabs))[1];
            let distance = rect_on_screen(&app, first).min.y - rect_on_screen(&app, tabs).max.y;
            assert!((distance - 2.0 * gap).abs() < 1.0);
        }
    }

    #[test]
    fn controls_follow_the_selection_across_resizes() {
        let scratch = Scratch::new("controls-resize");
        let (mut app, window) = settings_layout(&scratch, TALL, 0);
        for _ in 0..3 {
            tap(&mut app, KeyCode::Tab);
        }
        assert_page(&mut app, "Controls", TALL, 24., 12.);
        for _ in 0..20 {
            tap(&mut app, KeyCode::ArrowDown);
        }
        for size in [SCREEN, TALL] {
            resize_settings(&mut app, window, size);
            let apply = settings_button(&mut app, "Apply");
            let footer = parent(&app, apply);
            let view = children_of(&app, parent(&app, footer))[1];
            let rows = children_of(&app, children_of(&app, view)[0]);
            assert_inside(rect_on_screen(&app, rows[20]), rect_on_screen(&app, view));
            assert_whole_rows(&app, view, footer, 12.);
        }
        assert_page(&mut app, "Controls", TALL, 24., 12.);
    }

    #[test]
    fn both_display_answers_restore_compact_settings() {
        use gt_settings::{DisplayMode, DisplaySettings, KeepDisplay, RevertDisplay, SetDisplay};
        for (answer, height) in [
            ("Keep", 400),
            ("Revert", 400),
            ("Keep", 290),
            ("Revert", 290),
            ("Revert", 240),
        ] {
            let scratch = Scratch::new("settings-small-confirm");
            let (mut app, window) = settings_layout(&scratch, SMALL_SCREEN, 0);
            app.world_mut().write_message(SetDisplay(DisplaySettings {
                mode: DisplayMode::Borderless,
                ..default()
            }));
            app.update();
            let keep = settings_button(&mut app, "Keep");
            let revert = settings_button(&mut app, "Revert");
            let screen = Rect::from_corners(Vec2::ZERO, SMALL_SCREEN.as_vec2());
            let panel = parent(&app, parent(&app, keep));
            assert!(
                rect_on_screen(&app, panel)
                    .center()
                    .distance(screen.center())
                    <= 1.0
            );
            let left = rect_on_screen(&app, keep);
            let right = rect_on_screen(&app, revert);
            assert_inside(left, screen);
            assert_inside(right, screen);
            assert_eq!(right.min.x - left.max.x, 12.0);
            resize_settings(&mut app, window, UVec2::new(720, height));
            if answer == "Keep" {
                app.world_mut().write_message(KeepDisplay);
            } else {
                app.world_mut().write_message(RevertDisplay);
            }
            app.update();
            assert_page(&mut app, "Display", UVec2::new(720, height), 16., 8.);
            if height < 400 {
                assert_scrolling(&mut app, window, 8.);
            }
        }
    }

    fn assert_settings_row(app: &mut App, name: &str, selected: bool) -> Entity {
        let (ink, look, state) = if selected {
            (UiTheme::ON_ACCENT, ButtonLook::Brass, ButtonState::Hover)
        } else {
            (UiTheme::PRIMARY_TEXT, ButtonLook::Slate, ButtonState::Rest)
        };
        let label = assert_text(app, name, ink, UiFont::Body);
        let row = parent(app, label);
        assert_padding(app, row, SETTINGS_ROW_PADDING);
        let face = app.world().get::<Children>(row).unwrap()[0];
        assert_surface(app, face, look.spec(state));
        if selected {
            assert_selected(app, face);
        } else {
            assert!(app.world().get::<Outline>(face).is_none());
        }
        face
    }

    fn assert_text(app: &mut App, label: &str, ink: Color, role: UiFont) -> Entity {
        let world = app.world_mut();
        let (entity, _, color, font) = world
            .query::<(Entity, &Text, &TextColor, &TextFont)>()
            .iter(world)
            .find(|(_, text, _, _)| text.0 == label)
            .unwrap_or_else(|| panic!("missing Settings label {label}"));
        let theme = world.resource::<UiTheme>();
        let screen = world.resource::<ScreenStyle>();
        let size = if role == UiFont::BodyMedium {
            ACTION_TEXT_PX
        } else {
            screen.font_size
        };
        let expected = theme.font(role, size);
        assert_eq!(color.0, ink, "{label}");
        assert_eq!(font.font, expected.font, "{label}");
        assert_eq!(font.font_size, expected.font_size, "{label}");
        entity
    }

    fn assert_apply(app: &mut App, selected: bool) {
        let label = assert_text(app, "Apply", UiTheme::ON_ACCENT, UiFont::BodyMedium);
        let action = parent(app, label);
        assert_padding(app, action, CONTROL_LABEL_PADDING);
        if selected {
            assert_selected(app, action);
            assert_surface(app, action, ButtonLook::Brass.spec(ButtonState::Hover));
        } else {
            assert!(app.world().get::<Outline>(action).is_none());
        }
    }

    fn parent(app: &App, entity: Entity) -> Entity {
        app.world().get::<ChildOf>(entity).unwrap().parent()
    }

    fn assert_padding(app: &App, face: Entity, padding: UiRect) {
        assert_eq!(app.world().get::<Node>(face).unwrap().padding, padding);
    }

    fn assert_selected_tab(app: &mut App, name: &str) {
        let label = assert_text(app, name, UiTheme::ON_ACCENT, UiFont::BodyMedium);
        let face = parent(app, label);
        assert_padding(app, face, UiRect::axes(px(10), px(5)));
        assert_surface_paint(app, face, ButtonLook::Brass.spec(ButtonState::Hover));
    }

    fn assert_selected(app: &App, face: Entity) {
        let world = app.world();
        assert_eq!(
            world.get::<BackgroundColor>(face).unwrap().0,
            UiTheme::ACCENT
        );
        assert_eq!(world.get::<Outline>(face), Some(&focus_outline()));
    }

    #[test]
    fn selected_brass_meets_normal_text_contrast() {
        let luminance = |color: Color| {
            let linear = color.to_linear();
            0.2126 * linear.red + 0.7152 * linear.green + 0.0722 * linear.blue
        };
        let selection = brass_selection();
        let ink = luminance(selection.text);
        let fills = ButtonLook::Brass
            .spec(ButtonState::Hover)
            .fill
            .stops
            .iter()
            .map(|&(hex, _)| rgb(hex));
        for color in fills.chain(std::iter::once(selection.background)) {
            assert!((luminance(color) + 0.05) / (ink + 0.05) >= 4.5);
        }
    }

    #[test]
    fn startup_sets_all_template_style_hooks() {
        let scratch = Scratch::new("startup_theme");
        let app = app(&scratch, &[]);
        let world = app.world();
        let theme = world.resource::<UiTheme>();
        let screen = world.resource::<ScreenStyle>();
        let dialog = &world.resource::<DialogDefaults>().0;
        let notice = world.resource::<NoticeStyle>();

        assert_eq!(screen.panel, UiTheme::PANEL_BG);
        assert_eq!(screen.text, UiTheme::PRIMARY_TEXT);
        assert_eq!(screen.selected, UiTheme::ACCENT);
        assert_eq!(screen.dim, UiTheme::SECONDARY_TEXT);
        assert_eq!(screen.panel_border, UiTheme::PANEL_BORDER);
        assert_eq!(screen.panel_border_width, 1.0);
        assert_eq!(screen.button_background, Some(UiTheme::ACCENT));
        assert_eq!(screen.on_accent, UiTheme::ON_ACCENT);

        assert_eq!(dialog.panel_background, UiTheme::PANEL_BG);
        assert_eq!(dialog.panel_border, UiTheme::PANEL_BORDER);
        assert_eq!(dialog.button_border, UiTheme::PANEL_BORDER);
        assert_eq!(dialog.title.color, UiTheme::PRIMARY_TEXT);
        assert_eq!(dialog.row_text.color, UiTheme::PRIMARY_TEXT);
        assert_eq!(dialog.button_text.color, UiTheme::PRIMARY_TEXT);
        assert_eq!(dialog.hint.color, UiTheme::SECONDARY_TEXT);
        assert_eq!(dialog.dim, DISABLED_TEXT);
        assert_eq!(dialog.lit_background, UiTheme::ACCENT);
        assert_eq!(dialog.lit_text, Some(UiTheme::ON_ACCENT));
        assert_eq!(dialog.row_background, Color::NONE);
        assert_eq!(dialog.button_background, Color::NONE);
        assert_eq!(notice.text, Some(UiTheme::PRIMARY_TEXT));
        assert_eq!(notice.font, screen.font);

        let reader = FileAssetReader::new(AssetPlugin::default().file_path);
        let root = reader.root_path();
        for (role, path, screen_font, dialog_font) in [
            (
                UiFont::Heading,
                "fonts/SpaceGrotesk-SemiBold.ttf",
                &screen.heading_font,
                &dialog.heading_font,
            ),
            (
                UiFont::Body,
                "fonts/Inter-Regular.ttf",
                &screen.font,
                &dialog.font,
            ),
            (
                UiFont::BodyMedium,
                "fonts/Inter-Medium.ttf",
                &screen.button_font,
                &dialog.button_font,
            ),
            (
                UiFont::Mono,
                "fonts/IBMPlexMono-Medium.ttf",
                &screen.mono_font,
                &dialog.mono_font,
            ),
        ] {
            let FontSource::Handle(handle) = theme.font(role, 14.0).font else {
                panic!("{path} should use an asset handle");
            };
            assert_eq!(handle.path().unwrap().path(), std::path::Path::new(path));
            assert_eq!(screen_font.as_ref(), Some(&handle));
            assert_eq!(dialog_font.as_ref(), Some(&handle));
            let bytes =
                std::fs::read(root.join(path)).unwrap_or_else(|error| panic!("{path}: {error}"));
            assert!(
                bytes.starts_with(&[0, 1, 0, 0]),
                "{path} should be TrueType"
            );
        }
        for path in [
            "fonts/OFL-SpaceGrotesk.txt",
            "fonts/OFL-Inter.txt",
            "fonts/OFL-IBMPlexMono.txt",
        ] {
            let license = std::fs::read_to_string(root.join(path))
                .unwrap_or_else(|error| panic!("{path}: {error}"));
            assert!(license.contains("SIL OPEN FONT LICENSE"), "{path}");
        }
    }

    fn assert_looks(
        spec: SurfaceSpec,
        [fill_angle, border_angle]: [f32; 2],
        fill: &[(u32, f32)],
        border: &[(u32, f32)],
        shadows: &[(f32, f32, f32, u32)],
        radius: f32,
    ) {
        assert_eq!(spec.fill.angle_deg, fill_angle);
        assert_eq!(spec.border.angle_deg, border_angle);
        assert_eq!(spec.fill.stops, fill);
        assert_eq!(spec.border.stops, border);
        assert_eq!(spec.radius_px, radius);
        assert_eq!(spec.shadows.len(), shadows.len());
        for (layer, &expected) in spec.shadows.iter().zip(shadows) {
            assert_eq!(
                (layer.y_px, layer.blur_px, layer.spread_px, layer.rgba),
                expected
            );
        }
    }

    #[test]
    fn elevation_specs_match_the_approved_screen() {
        assert_looks(
            Elevation::Flush.spec(),
            [180.0, 180.0],
            &[(0x161c23, 0.0), (0x1a2129, 1.0)],
            &[(0x0e1318, 0.0), (0x3a4450, 1.0)],
            &[],
            8.0,
        );
        assert_looks(
            Elevation::Chip.spec(),
            [180.0, 180.0],
            &[(0x26303b, 0.0), (0x1d252e, 1.0)],
            &[(0x6b7886, 0.0), (0x2a323c, 1.0)],
            &[(1.0, 2.0, 0.0, 0x80), (3.0, 8.0, 0.0, 0x59)],
            8.0,
        );
        assert_looks(
            Elevation::Panel.spec(),
            [165.0, 180.0],
            &[(0x2b3642, 0.0), (0x1b232c, 0.7)],
            &[(0x7d8b9a, 0.0), (0x2a323c, 0.6), (0x1a2028, 1.0)],
            &[(2.0, 4.0, 0.0, 0x94), (12.0, 28.0, 0.0, 0xa3)],
            8.0,
        );
        assert_looks(
            Elevation::Dialog.spec(),
            [165.0, 180.0],
            &[(0x303c49, 0.0), (0x1d252e, 0.7)],
            &[(0xa3b0be, 0.0), (0x3a4450, 0.55), (0x1a2028, 1.0)],
            &[(4.0, 10.0, 0.0, 0xa6), (28.0, 56.0, 0.0, 0xc2)],
            8.0,
        );
    }

    #[test]
    fn elevation_components_carry_shadow_gradients_and_radius() {
        let mut node = Node::default();
        let surface = Elevation::Dialog.components(&mut node);
        assert_eq!(SURFACE_BORDER_PX, 1.0);
        let border = UiRect::all(Val::Px(1.0));
        let radius = BorderRadius::all(Val::Px(8.0));
        assert_eq!(node.border, border);
        assert_eq!(node.border_radius, radius);
        assert_eq!(surface.shadow.len(), 2);
        for (layer, (y, blur, alpha)) in surface
            .shadow
            .iter()
            .zip([(28.0, 56.0, 0xc2), (4.0, 10.0, 0xa6)])
        {
            assert_eq!(layer.x_offset, Val::Px(0.0));
            assert_eq!(layer.y_offset, Val::Px(y));
            assert_eq!(layer.blur_radius, Val::Px(blur));
            assert_eq!(layer.spread_radius, Val::Px(0.0));
            assert_eq!(layer.color, Color::srgba_u8(0, 0, 0, alpha));
        }
        let mut world = World::new();
        let entity = world.spawn((node, surface));
        let node = entity.get::<Node>().unwrap();
        assert_eq!(node.border, border);
        assert_eq!(node.border_radius, radius);
        assert!(entity.contains::<BoxShadow>());
        assert_gradient(
            &entity.get::<BackgroundGradient>().unwrap().0,
            165.0,
            &[
                (Color::srgb_u8(0x30, 0x3c, 0x49), 0.0),
                (Color::srgb_u8(0x1d, 0x25, 0x2e), 70.0),
            ],
        );
        assert_gradient(
            &entity.get::<BorderGradient>().unwrap().0,
            180.0,
            &[
                (Color::srgb_u8(0xa3, 0xb0, 0xbe), 0.0),
                (Color::srgb_u8(0x3a, 0x44, 0x50), 55.0),
                (Color::srgb_u8(0x1a, 0x20, 0x28), 100.0),
            ],
        );

        let mut flush_node = Node::default();
        assert!(
            Elevation::Flush
                .components(&mut flush_node)
                .shadow
                .is_empty()
        );
        assert_eq!(flush_node.border_radius, radius);
    }

    fn assert_gradient(gradients: &[Gradient], angle: f32, stops: &[(Color, f32)]) {
        let [Gradient::Linear(gradient)] = gradients else {
            panic!("expected exactly one linear gradient");
        };
        assert_eq!(gradient.color_space, InterpolationColorSpace::Srgba);
        assert_eq!(gradient.angle, angle.to_radians());
        assert_eq!(gradient.stops.len(), stops.len());
        for (stop, &(color, percent)) in gradient.stops.iter().zip(stops) {
            assert_eq!(stop.color, color);
            assert_eq!(stop.point, Val::Percent(percent));
        }
    }

    #[test]
    fn button_looks_match_the_approved_screen() {
        use ButtonLook::{Brass, Slate};
        use ButtonState::{Disabled, Hover, Pressed, Rest};

        let rest = [(1.0, 2.0, 0.0, 0x80), (4.0, 10.0, 0.0, 0x6b)];
        let hover = [(2.0, 4.0, 0.0, 0x80), (10.0, 22.0, 0.0, 0xa0)];
        let brass_hover = [hover[0], hover[1], (0.0, 0.0, 1.0, 0xc89b3c33)];
        assert_looks(
            Brass.spec(Rest),
            [180.0, 180.0],
            &[(0xe6c266, 0.0), (0xc89b3c, 0.55), (0xa97f2b, 1.0)],
            &[(0xf6dd98, 0.0), (0x7a5a1c, 1.0)],
            &rest,
            7.0,
        );
        assert_looks(
            Brass.spec(Hover),
            [180.0, 180.0],
            &[(0xf0cf78, 0.0), (0xd6a947, 0.55), (0xb48a33, 1.0)],
            &[(0xfbe6ae, 0.0), (0x8a6824, 1.0)],
            &brass_hover,
            7.0,
        );
        assert_looks(
            Slate.spec(Rest),
            [180.0, 180.0],
            &[(0x34404d, 0.0), (0x252e38, 1.0)],
            &[(0x8896a5, 0.0), (0x2a323c, 1.0)],
            &rest,
            7.0,
        );
        assert_looks(
            Slate.spec(Hover),
            [180.0, 180.0],
            &[(0x3d4a58, 0.0), (0x2b3540, 1.0)],
            &[(0xa3b0be, 0.0), (0x323b46, 1.0)],
            &hover,
            7.0,
        );
        for look in [Brass, Slate] {
            let hover = look.spec(Hover);
            assert_looks(
                look.spec(Pressed),
                [180.0, 180.0],
                hover.fill.stops,
                hover.border.stops,
                &[(1.0, 1.0, 0.0, 0x99)],
                7.0,
            );
            assert_looks(
                look.spec(Disabled),
                [180.0, 180.0],
                &[(0x232a32, 0.0), (0x1f262d, 1.0)],
                &[(0x3a4450, 0.0), (0x2a323c, 1.0)],
                &[],
                7.0,
            );
            for state in [Rest, Hover, Pressed, Disabled] {
                let mut node = Node::default();
                let surface = look.components(state, &mut node);
                assert_eq!(node.border_radius, BorderRadius::all(Val::Px(7.0)));
                if look == Brass && state == Hover {
                    let glow = surface.shadow[0];
                    assert_eq!(glow.color, Color::srgba_u8(0xc8, 0x9b, 0x3c, 0x33));
                    assert_eq!(glow.spread_radius, Val::Px(1.0));
                }
            }
        }
        assert_eq!(DISABLED_TEXT, Color::srgb_u8(0x7d, 0x87, 0x92));
    }

    #[test]
    fn card_looks_match_the_approved_screen() {
        let panel = Elevation::Panel.spec();
        assert_eq!(card_spec(false, false), panel);
        assert_looks(
            card_spec(true, false),
            [165.0, 180.0],
            panel.fill.stops,
            panel.border.stops,
            &[(4.0, 10.0, 0.0, 0xa6), (22.0, 44.0, 0.0, 0xb8)],
            8.0,
        );
        let chosen = card_spec(false, true);
        assert_looks(
            chosen,
            [165.0, 180.0],
            &[(0x323a3a, 0.0), (0x1d2329, 0.7)],
            &[(0xf0cf78, 0.0), (0x8a6824, 0.7), (0x5a4416, 1.0)],
            &[
                (2.0, 4.0, 0.0, 0x94),
                (12.0, 28.0, 0.0, 0xa3),
                (0.0, 24.0, 0.0, 0xc89b3c40),
            ],
            8.0,
        );
        assert_eq!(card_spec(true, true), chosen);
    }

    #[test]
    fn motion_tokens_match_the_approved_screen() {
        assert_eq!(MOTION_QUICK, Duration::from_millis(120));
        assert_eq!(MOTION_STANDARD, Duration::from_millis(180));
        assert_eq!(MOTION_GENTLE, Duration::from_millis(240));
        assert_eq!(EASE_OUT, [Vec2::new(0.2, 0.7), Vec2::new(0.3, 1.0)]);
        let easing = ease_out();
        assert_eq!(easing.ease(0.0), 0.0);
        assert_eq!(easing.ease(1.0), 1.0);
        assert!((easing.ease(0.25) - 0.676).abs() < 0.005);
        assert!((easing.ease(0.5) - 0.910).abs() < 0.005);
        assert_eq!(LIFT_PX, 2.0);
        assert_eq!(CARD_LIFT_PX, 3.0);
        assert_eq!(PRESS_SINK_PX, 1.0);
        assert_eq!(DIALOG_RISE_PX, 12.0);
        assert_eq!(DIALOG_SCALE_FROM, 0.96);
        assert_eq!(NOTICE_SLIDE_PX, 48.0);
        assert_eq!(SCRIM, Color::srgb_u8(8, 12, 18));
        assert_eq!(SCRIM_ALPHA, 0.55);
        assert_eq!(FOCUS_RING, Color::srgb_u8(0xea, 0xd0, 0x94));
        assert_eq!(FOCUS_RING_PX, 2.0);
        assert_eq!(FOCUS_RING_OFFSET_PX, 3.0);
        assert_eq!(PILL_RADIUS, BorderRadius::MAX);
    }
}
