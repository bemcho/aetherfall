use bevy::{prelude::*, text::LineHeight};
use gt_hud::{FrameRateCorner, FrameRatePlugin, FrameRateReadout};

use crate::{
    args::Flags,
    ui_theme::{UiFont, UiTheme},
};

const FONT_PX: f32 = 12.0;
const MARGIN_PX: f32 = 8.0;
const LINE_PX: f32 = 13.0;
const GAP_PX: f32 = 4.0;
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
mod tests {
    use super::*;
    use crate::{
        home::live_home_app,
        tests::{Scratch, app},
        widgets::ui_fixtures::{
            SCREEN, add_ui_layout, load_theme_fonts, open_the_screen, rect_on_screen, resize_view,
            window_named,
        },
    };
    use bevy::ui_widgets::ButtonPlugin;

    #[test]
    fn one_mono_readout_fits_above_the_board_at_both_resolutions() {
        let scratch = Scratch::new("frame-rate");
        let mut screen = Entity::PLACEHOLDER;
        let mut game = live_home_app(&scratch, |app| {
            add_ui_layout(app);
            app.add_plugins(ButtonPlugin);
            screen = open_the_screen(app);
        });
        load_theme_fonts(&mut game);
        // Twelve 50 ms frames cross the template's first sampling window.
        for _ in 0..12 {
            game.update();
        }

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
