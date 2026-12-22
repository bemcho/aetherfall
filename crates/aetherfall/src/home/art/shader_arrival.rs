//! Whether a shader has come, with every file it imports. Bevy keeps a pipeline whose shader or
//! import is not there in its waiting list for the whole launch, where the city's warm-up counts
//! it, so nothing may ask for such a pipeline.
//!
//! The asset server does not say that an import's file is missing: the WESL loader skips a file it
//! cannot read and reports the shader loaded. The loaded shader does say it, as an import that none
//! of the files it holds provides. Imports of a library (`bevy_pbr::`, `gt_surface::`) are built
//! into the game and are not looked at.

use bevy::{
    asset::{LoadState, RecursiveDependencyLoadState},
    platform::collections::HashSet,
    prelude::*,
    shader::{Shader, ShaderImport},
};

/// How far a shader and the files it imports have come.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ShaderArrival {
    Waiting,
    Ready,
    /// A file of it is not there and never will be.
    Lost {
        file: String,
        reason: String,
    },
}

pub(super) fn shader_arrival(
    server: &AssetServer,
    shaders: &Assets<Shader>,
    shader: &Handle<Shader>,
) -> ShaderArrival {
    match server.get_load_states(shader.id()) {
        Some(
            (LoadState::Failed(error), _, _) | (_, _, RecursiveDependencyLoadState::Failed(error)),
        ) => ShaderArrival::Lost {
            file: shader
                .path()
                .map_or_else(|| shader.id().untyped().to_string(), ToString::to_string),
            reason: error.to_string(),
        },
        Some((_, _, RecursiveDependencyLoadState::Loaded)) => {
            match missing_import(shaders, shader.id()) {
                Some(import) => ShaderArrival::Lost {
                    reason: format!("no file provides its import {import}"),
                    file: import,
                },
                None => ShaderArrival::Ready,
            }
        }
        _ => ShaderArrival::Waiting,
    }
}

/// The first import of an asset file, by `shader` or by what it imports, that no file provides.
/// The files must have loaded.
fn missing_import(shaders: &Assets<Shader>, shader: AssetId<Shader>) -> Option<String> {
    let mut unread = vec![shader];
    let mut read = HashSet::new();
    while let Some(id) = unread.pop() {
        let Some(shader) = shaders.get(id).filter(|_| read.insert(id)) else {
            continue;
        };
        let held: Vec<&str> = shader
            .file_dependencies
            .iter()
            .filter_map(|file| asset_module(&shaders.get(file)?.import_path))
            .collect();
        let missing = shader
            .imports
            .iter()
            .filter_map(asset_module)
            .find(|import| !held.iter().any(|module| provides(module, import)));
        if let Some(missing) = missing {
            return Some(missing.to_owned());
        }
        unread.extend(shader.file_dependencies.iter().map(Handle::id));
    }
    None
}

/// The module path of an import that is an asset file's.
fn asset_module(import: &ShaderImport) -> Option<&str> {
    match import {
        ShaderImport::AssetPath(path) => Some(path),
        ShaderImport::Custom(_) => None,
    }
}

/// Whether the file of `module` answers for `import`. Bevy lists an imported name both as a module
/// and as an item of one, so the file may be the import itself, hold it as an item or lie under it.
fn provides(module: &str, import: &str) -> bool {
    module == import
        || import
            .rsplit_once('/')
            .is_some_and(|(parent, _)| parent == module)
        || module
            .strip_prefix(import)
            .is_some_and(|rest| rest.starts_with('/'))
}
