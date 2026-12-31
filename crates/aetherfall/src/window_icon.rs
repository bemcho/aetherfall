//! The game's picture in the taskbar, on Windows and X11. Wayland shows the one that the
//! `.desktop` file of [`GAME_ID`](aetherfall::GAME_ID) names, which `install.sh` writes, and macOS
//! the one of an application bundle.

use bevy::ecs::system::NonSendMarker;
use bevy::prelude::*;
use bevy::window::{PrimaryWindow, RawHandleWrapper};
use bevy::winit::WINIT_WINDOWS;
use std::io::Cursor;
#[cfg(target_os = "windows")]
use winit::platform::windows::WindowExtWindows;
use winit::window::Icon;

const PICTURE: &[u8] = include_bytes!("../../../assets/icon/aetherfall.png");

pub struct WindowIconPlugin;

impl Plugin for WindowIconPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, give_the_window_its_icon);
    }
}

fn give_the_window_its_icon(
    new_windows: Query<Entity, (With<PrimaryWindow>, Added<RawHandleWrapper>)>,
    _on_the_main_thread: NonSendMarker,
) {
    let Ok(opened) = new_windows.single() else {
        return;
    };
    match icon(PICTURE) {
        Ok(icon) => WINIT_WINDOWS.with_borrow(|windows| {
            if let Some(window) = windows.get_window(opened) {
                // Windows keeps the icon of the title bar and that of the taskbar apart.
                #[cfg(target_os = "windows")]
                window.set_taskbar_icon(Some(icon.clone()));
                window.set_window_icon(Some(icon));
            }
        }),
        Err(error) => warn!("The taskbar shows no picture of the game: {error}"),
    }
}

/// From a PNG with 8 bits each of red, green, blue and alpha.
fn icon(picture: &[u8]) -> Result<Icon, BevyError> {
    let mut reader = png::Decoder::new(Cursor::new(picture)).read_info()?;
    let mut pixels = vec![
        0;
        reader
            .output_buffer_size()
            .ok_or("the picture is too large")?
    ];
    let size = reader.next_frame(&mut pixels)?;
    Ok(Icon::from_rgba(pixels, size.width, size.height)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_games_picture_is_an_icon() {
        icon(PICTURE).expect("the picture in the program can be shown");
    }

    #[test]
    fn a_damaged_picture_is_an_error() {
        assert!(icon(&PICTURE[..100]).is_err());
    }
}
