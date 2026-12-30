//! The first line of the log: which game this is. No path, user or machine name goes into it.

use std::env::consts::{ARCH, OS};

use bevy::prelude::*;

/// Logs the game's identity. It stands right behind Bevy's log plugin, so that the line is there
/// even if a later plugin ends the start.
pub struct GameIdentityPlugin;

impl Plugin for GameIdentityPlugin {
    fn build(&self, _app: &mut App) {
        info!("{}", identity());
    }
}

/// `build.rs` sets the revision and the profile, so they stay true wherever the program is moved.
fn identity() -> String {
    let ragdoll = if cfg!(feature = "walk-ragdoll") {
        "on"
    } else {
        "off"
    };
    format!(
        "Game: aetherfall {}, revision {}, profile {}, {OS} {ARCH}, walk-ragdoll {ragdoll}",
        env!("CARGO_PKG_VERSION"),
        env!("AETHERFALL_REVISION"),
        env!("AETHERFALL_PROFILE"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_identity_names_the_whole_revision_and_no_path() {
        let identity = identity();
        let revision = env!("AETHERFALL_REVISION");
        let commit = revision.strip_suffix("-dirty").unwrap_or(revision);
        assert!(
            revision == "unknown"
                || commit.len() >= 40 && commit.bytes().all(|digit| digit.is_ascii_hexdigit()),
            "{revision}"
        );
        assert!(identity.contains(revision), "{identity}");
        assert!(!identity.contains(['/', '\\']), "{identity}");
    }

    #[cfg(feature = "walk-ragdoll")]
    #[test]
    fn the_identity_says_that_the_ragdoll_is_built_in() {
        assert!(identity().ends_with("walk-ragdoll on"));
    }
}
