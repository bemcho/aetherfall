//! Resolves the Home save location without touching the filesystem.

use std::{ffi::OsString, path::PathBuf};

pub fn save_path_from(var: impl Fn(&str) -> Option<OsString>) -> PathBuf {
    let data_home = var("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| var("HOME").map(|home| PathBuf::from(home).join(".local/share")));
    data_home.map_or_else(
        || PathBuf::from("aetherfall-home-save.ron"),
        |path| path.join("aetherfall/home/save.ron"),
    )
}

pub fn default_save_path() -> PathBuf {
    save_path_from(|name| std::env::var_os(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_save_path_follows_xdg_then_home() {
        for (xdg, home, expected) in [
            (Some("/x"), Some("/h"), "/x/aetherfall/home/save.ron"),
            (
                Some("rel"),
                Some("/h"),
                "/h/.local/share/aetherfall/home/save.ron",
            ),
            (None, None, "aetherfall-home-save.ron"),
        ] {
            let path = save_path_from(|name| match name {
                "XDG_DATA_HOME" => xdg.map(OsString::from),
                "HOME" => home.map(OsString::from),
                _ => None,
            });
            assert_eq!(path, PathBuf::from(expected));
        }
    }
}
