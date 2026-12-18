use bevy::{prelude::*, text::LineHeight};
use gt_hud::{FrameRateCorner, FrameRatePlugin, FrameRateReadout};

use crate::{
    args::Flags,
    ui_theme::{UiFont, UiTheme},
};

const FONT_PX: f32 = 12.0;
const MARGIN_PX: f32 = 8.0;
const LINE_PX: f32 = 13.0;
pub(crate) const GAP_PX: f32 = 4.0;
pub(crate) const BELOW_READOUT_PX: f32 = MARGIN_PX + LINE_PX + GAP_PX;

pub(crate) fn add_frame_rate(app: &mut App, flags: &Flags) {
    app.add_plugins(FrameRatePlugin {
        corner: FrameRateCorner::TopRight,
        margin: MARGIN_PX,
        font_size: FONT_PX,
        color: UiTheme::SECONDARY_TEXT,
        visible: !flags.agent_playtest || flags.show_frame_rate,
        z: i32::MAX,
        ..default()
    })
    .add_systems(PostStartup, style_readout);
    if flags.show_frame_rate {
        app.add_systems(PostUpdate, log_readout);
    }
}

fn log_readout(
    changed: Query<&Text, (With<FrameRateReadout>, Changed<Text>)>,
    mut previous: Local<String>,
) {
    for text in &changed {
        if !text.is_empty() && text.0 != *previous {
            info!("Frame rate readout: {}", text.0);
            previous.clone_from(&text.0);
        }
    }
}

pub(crate) type Readout<'w, 's> = Query<
    'w,
    's,
    (
        &'static ComputedNode,
        &'static UiGlobalTransform,
        &'static Visibility,
    ),
    With<FrameRateReadout>,
>;

pub(crate) fn visible_bounds(readout: &Readout) -> Option<Rect> {
    let (node, centre, visibility) = readout.single().ok()?;
    (*visibility != Visibility::Hidden && !node.is_empty())
        .then(|| crate::widgets::ui_rect(node, centre))
}

pub(crate) fn readout_shift(rect: Rect, readout: Option<Rect>) -> Vec2 {
    match readout {
        Some(line) if !rect.intersect(line).is_empty() => {
            Vec2::Y * (BELOW_READOUT_PX - rect.min.y).max(0.0)
        }
        _ => Vec2::ZERO,
    }
}

// The theme loads in PreStartup and the template spawns the text in Startup.
fn style_readout(
    theme: Res<UiTheme>,
    readout: Single<(&mut TextFont, &mut LineHeight), With<FrameRateReadout>>,
) {
    let (mut font, mut height) = readout.into_inner();
    *font = theme.font(UiFont::Mono, FONT_PX);
    *height = LineHeight::Px(LINE_PX);
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{
        home::live_home_app,
        tests::{Scratch, app},
        widgets::ui_fixtures::{
            SCREEN, add_ui_layout, load_theme_fonts, open_the_screen, rect_on_screen, resize_view,
            window_named,
        },
    };
    use bevy::ui_widgets::{Activate, Button, ButtonPlugin};

    pub(crate) fn measure_readout(
        world: &mut World,
        view_size: Vec2,
        scale: f32,
    ) -> (Entity, Rect) {
        let entity = world
            .query_filtered::<Entity, With<FrameRateReadout>>()
            .single(world)
            .unwrap();
        let size = Vec2::new(108.0, LINE_PX);
        let min = Vec2::new(view_size.x - MARGIN_PX - size.x, MARGIN_PX);
        let bounds = Rect::from_corners(min, min + size);
        let mut measured = world.get_mut::<ComputedNode>(entity).unwrap();
        measured.size = size * scale;
        measured.inverse_scale_factor = scale.recip();
        *world.get_mut::<UiGlobalTransform>(entity).unwrap() =
            UiGlobalTransform::from_translation(bounds.center() * scale);
        (entity, bounds)
    }

    pub(crate) fn home_with_readout(scratch: &Scratch) -> (App, Entity) {
        let mut screen = Entity::PLACEHOLDER;
        let mut game = live_home_app(scratch, |app| {
            add_ui_layout(app);
            app.add_plugins(ButtonPlugin);
            screen = open_the_screen(app);
        });
        load_theme_fonts(&mut game);
        // Twelve 50 ms frames cross the template's first sampling window.
        for _ in 0..12 {
            game.update();
        }

        (game, screen)
    }

    #[test]
    fn one_mono_readout_fits_above_the_board_at_both_resolutions() {
        let scratch = Scratch::new("frame-rate");
        let (mut game, screen) = home_with_readout(&scratch);
        let board = window_named(&mut game, "board");
        let world = game.world_mut();
        let mut query = world.query_filtered::<Entity, With<FrameRateReadout>>();
        let readout = query.single(world).unwrap();
        let font = world.get::<TextFont>(readout).unwrap();
        assert_eq!(
            font.font,
            world.resource::<UiTheme>().font(UiFont::Mono, FONT_PX).font
        );
        assert_eq!(font.font_size, FontSize::Px(FONT_PX));
        assert_eq!(
            world.get::<Visibility>(readout),
            Some(&Visibility::Inherited)
        );
        assert!(!world.get::<Text>(readout).unwrap().is_empty());

        for size in [SCREEN, UVec2::new(1920, 1080)] {
            resize_view(&mut game, screen, size, 1.0);
            let line = rect_on_screen(&game, readout);
            let panel = rect_on_screen(&game, board);
            assert!(!line.is_empty() && !panel.is_empty());
            assert_eq!(line.min.y, 8.0);
            assert_eq!(line.max.x, size.x as f32 - 8.0);
            assert!(
                panel.min.y - line.max.y >= 4.0,
                "{size:?}: {line:?} above {panel:?}"
            );
        }
    }

    fn toggle_board_size(game: &mut App, board: Entity) {
        let world = game.world_mut();
        let mut children = world.query::<&Children>();
        let mut buttons = world.query_filtered::<&Node, With<Button>>();
        // Minimize and Restore alternate in the first visible button slot.
        let entity = children
            .query(world)
            .iter_descendants(board)
            .find(|&part| {
                buttons
                    .get(world, part)
                    .is_ok_and(|node| node.display != Display::None)
            })
            .unwrap();
        world.trigger(Activate { entity });
        game.update();
        game.update();
    }

    #[test]
    fn dragging_the_board_up_keeps_it_below_the_readout_through_restore() {
        use crate::widgets::ui_fixtures::{drag, header_of};

        let scratch = Scratch::new("frame-rate-drag");
        let (mut game, screen) = home_with_readout(&scratch);
        crate::tests::tap(&mut game, KeyCode::Enter);
        let board = window_named(&mut game, "board");
        let header = header_of(&mut game, board);
        let start = rect_on_screen(&game, header).center();
        let full = rect_on_screen(&game, board);
        drag(&mut game, screen, start, Vec2::new(0.0, -25.0));
        assert_eq!(game.world().get::<Node>(board).unwrap().right, Val::Auto);
        assert_eq!(rect_on_screen(&game, board).min.y, BELOW_READOUT_PX);
        toggle_board_size(&mut game, board);
        let minimized = rect_on_screen(&game, board);
        assert!(minimized.height() < full.height());
        assert_eq!(minimized.min.y, BELOW_READOUT_PX);
        toggle_board_size(&mut game, board);
        assert_eq!(rect_on_screen(&game, board), full);
    }

    #[test]
    fn playtests_hide_the_readout_unless_requested() {
        let scratch = Scratch::new("frame-rate-playtest");
        for (flags, expected) in [
            (&["--agent-playtest"][..], Visibility::Hidden),
            (
                &["--agent-playtest", "--show-frame-rate"][..],
                Visibility::Inherited,
            ),
        ] {
            let mut game = app(&scratch, flags);
            let world = game.world_mut();
            let mut query = world.query_filtered::<&Visibility, With<FrameRateReadout>>();
            assert_eq!(*query.single(world).unwrap(), expected);
        }
    }
}
