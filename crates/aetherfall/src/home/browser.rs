//! The one way out to the network: opening a source link in the player's browser (V3 L6064).

use std::process::Command;

/// The desktops the game ships to; each opens a URL with one program of its own.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[expect(
    clippy::enum_variant_names,
    reason = "MacOs is the platform's name and M16 Task 10's binding variant"
)]
pub enum Os {
    Linux,
    MacOs,
    Windows,
}

/// Characters a shell, or `explorer`, would act on instead of passing the URL through.
const UNSAFE_CHARS: [char; 13] = [
    '"', '\'', '&', '|', '^', '<', '>', '%', ';', '$', '\\', '`', '(',
];

/// The program and its one argument for `url`, or why the app will not open that link.
///
/// Pure: it reads no state and starts no process, so the refusal rule is testable without one.
/// Only `https://` links without shell characters pass (HARCH 1.6, V3 L6064).
pub fn browser_command(url: &str, os: Os) -> Result<(String, Vec<String>), String> {
    check_link(url)?;
    Ok((launcher(os).to_owned(), vec![url.to_owned()]))
}

/// Opens `url` with the build's own desktop and does not wait for it.
pub fn open_url(url: &str) -> Result<(), String> {
    let (program, args) = browser_command(url, build_os())?;
    Command::new(program.as_str())
        .args(args)
        .spawn()
        .map_err(|error| format!("{program}: {error}"))?;
    Ok(())
}

fn check_link(url: &str) -> Result<(), String> {
    if !url.starts_with("https://") {
        return Err(format!("{url}: not an https link"));
    }
    let unsafe_character = url.chars().find(|&character| {
        character.is_whitespace() || character.is_control() || UNSAFE_CHARS.contains(&character)
    });
    if let Some(character) = unsafe_character {
        return Err(format!("{url}: holds {character:?}; refusing to open it"));
    }
    Ok(())
}

fn launcher(os: Os) -> &'static str {
    match os {
        Os::Linux => "xdg-open",
        Os::MacOs => "open",
        Os::Windows => "explorer",
    }
}

fn build_os() -> Os {
    if cfg!(target_os = "macos") {
        Os::MacOs
    } else if cfg!(target_os = "windows") {
        Os::Windows
    } else {
        Os::Linux
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_browser_command_opens_an_https_link_without_a_shell() {
        assert_eq!(
            browser_command("https://arxiv.org/abs/2401.01234", Os::Linux),
            Ok((
                "xdg-open".into(),
                vec!["https://arxiv.org/abs/2401.01234".into()]
            ))
        );
        assert_eq!(
            browser_command("https://doi.org/10.3847/1538-3881/aaae01", Os::Windows)
                .unwrap()
                .0,
            "explorer"
        );
    }

    #[test]
    fn the_browser_command_refuses_unsafe_links() {
        for bad in [
            "http://arxiv.org/abs/1",
            "file:///etc/passwd",
            "https://a.b/x&calc",
            "https://a.b/x y",
            "https://a.b/\"x",
            "https://a.b/x|y",
            "javascript:alert(1)",
        ] {
            assert!(browser_command(bad, Os::Windows).is_err(), "{bad}");
        }
    }
}
