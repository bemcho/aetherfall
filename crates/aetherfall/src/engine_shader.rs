//! The game changes a few of Bevy's shaders where Bevy has no hook for what it needs. A change is
//! made in the frame the shader arrives, before the render world has seen it, so no pipeline is
//! built twice, and only to the text it was written for. With another text, or none at the known
//! path, Bevy's shader does the work and the log has an error.

use std::fmt;

use bevy::{
    asset::AssetLoadFailedEvent,
    pbr::PbrPlugin,
    prelude::*,
    shader::{Shader, Source},
};
use sha2::{Digest, Sha256};

/// One of Bevy's shader texts that the game changes, and what the log says of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct EngineText {
    /// Where Bevy keeps it.
    pub(crate) path: &'static str,
    /// The checksum of the text in the Bevy that the workspace pins.
    pub(crate) sha256: &'static str,
    /// The game's file that was written against that text.
    pub(crate) written_for: &'static str,
    /// What stays Bevy's when the change is not made.
    pub(crate) kept: &'static str,
}

/// A change to one of Bevy's shaders. The resource holds the shader until it is changed or given
/// up.
pub(crate) trait EngineShaderChange: Resource {
    const ENGINE: EngineText;

    fn awaiting(shader: Handle<Shader>) -> Self;

    fn shader(&self) -> &Handle<Shader>;

    /// The known text with the change in it.
    fn changed(known: &str) -> String;

    /// What an unknown text gets in the change's place; `None` leaves it as it is.
    fn stand_in(_unknown: &str) -> Option<String> {
        None
    }

    /// Tells the game and the log that the change is in.
    fn report(commands: &mut Commands);
}

/// Why one of Bevy's shaders keeps its own text.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum EngineShaderError {
    /// It is not the text the change was written for.
    UnknownText { engine: EngineText, sha256: String },
    /// It is not where Bevy used to keep it.
    NotLoaded { engine: EngineText, reason: String },
}

impl fmt::Display for EngineShaderError {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::UnknownText { engine, sha256 } => write!(
                formatter,
                "{}: {} has the checksum {sha256}, and {} was written for {}",
                engine.kept, engine.path, engine.written_for, engine.sha256
            ),
            Self::NotLoaded { engine, reason } => {
                write!(
                    formatter,
                    "{}: {} did not load: {reason}",
                    engine.kept, engine.path
                )
            }
        }
    }
}

impl std::error::Error for EngineShaderError {}

/// Loads Bevy's shader and puts the change `C` into it. Without Bevy's PBR there is no shader.
pub(crate) fn add<C: EngineShaderChange>(app: &mut App) {
    if app.is_plugin_added::<PbrPlugin>() {
        let shader = app.world().resource::<AssetServer>().load(C::ENGINE.path);
        app.insert_resource(C::awaiting(shader)).add_systems(
            Update,
            (put_the_change_in_place::<C>, give_up_a_missing_shader::<C>)
                .run_if(resource_exists::<C>),
        );
    }
}

/// `text` with the change `C`, if it is the text the change was written for.
pub(crate) fn changed_text<C: EngineShaderChange>(text: &str) -> Result<String, EngineShaderError> {
    let sha256 = format!("{:x}", Sha256::digest(text));
    if sha256 != C::ENGINE.sha256 {
        return Err(EngineShaderError::UnknownText {
            engine: C::ENGINE,
            sha256,
        });
    }
    Ok(C::changed(text))
}

/// Changes Bevy's shader in the frame it arrives. An asset arrives in `PreUpdate`, and the render
/// world reads it after `PostUpdate`.
pub(crate) fn put_the_change_in_place<C: EngineShaderChange>(
    mut commands: Commands,
    engine: Res<C>,
    mut shaders: ResMut<Assets<Shader>>,
) {
    let Some(shader) = shaders.get(engine.shader()) else {
        return;
    };
    let text = match changed_text::<C>(shader.source.as_str()) {
        Ok(text) => {
            C::report(&mut commands);
            Some(text)
        }
        Err(unknown) => {
            error!("{unknown}");
            C::stand_in(shader.source.as_str())
        }
    };
    if let Some(text) = text
        && let Some(mut shader) = shaders.get_mut(engine.shader())
    {
        shader.source = Source::Wesl(text.into());
    }
    commands.remove_resource::<C>();
}

fn give_up_a_missing_shader<C: EngineShaderChange>(
    mut commands: Commands,
    engine: Res<C>,
    mut failures: MessageReader<AssetLoadFailedEvent<Shader>>,
) {
    if let Some(failure) = failures
        .read()
        .find(|failure| failure.id == engine.shader().id())
    {
        let reason = failure.error.to_string();
        error!(
            "{}",
            EngineShaderError::NotLoaded {
                engine: C::ENGINE,
                reason
            }
        );
        commands.remove_resource::<C>();
    }
}

/// Bevy with its real embedded shaders, for the tests of the changes.
#[cfg(test)]
pub(crate) mod testing {
    use std::{
        thread,
        time::{Duration, Instant},
    };

    use bevy::{
        audio::AudioPlugin,
        gilrs::GilrsPlugin,
        log::LogPlugin,
        prelude::*,
        render::{RenderPlugin, settings::WgpuSettings},
        shader::Shader,
        window::ExitCondition,
        winit::WinitPlugin,
    };

    use crate::AppState;

    /// Bevy as the game builds it, but without a graphics card, a window or a sound, and with what
    /// `add` puts on it.
    pub(crate) fn engine_app(add: fn(&mut App)) -> App {
        let mut app = App::new();
        app.add_plugins(
            DefaultPlugins
                .build()
                .disable::<LogPlugin>()
                .disable::<WinitPlugin>()
                .disable::<AudioPlugin>()
                .disable::<GilrsPlugin>()
                .set(WindowPlugin {
                    primary_window: None,
                    exit_condition: ExitCondition::DontExit,
                    ..default()
                })
                .set(RenderPlugin {
                    render_creation: WgpuSettings {
                        backends: None,
                        ..default()
                    }
                    .into(),
                    ..default()
                }),
        )
        .init_state::<AppState>();
        add(&mut app);
        app.finish();
        app.cleanup();
        app
    }

    /// Runs frames until `found` has its answer; Bevy reads its embedded shaders on other threads.
    pub(crate) fn run_until<T>(
        app: &mut App,
        mut found: impl FnMut(&World) -> Result<T, String>,
    ) -> T {
        let start = Instant::now();
        loop {
            app.update();
            match found(app.world()) {
                Ok(answer) => return answer,
                Err(missing) => assert!(start.elapsed() < Duration::from_secs(30), "{missing}"),
            }
            thread::sleep(Duration::from_millis(1));
        }
    }

    /// The text of the shader at `path`, as it stands after this frame.
    pub(crate) fn engine_text(world: &World, path: &'static str) -> Result<String, String> {
        let shader = world.resource::<AssetServer>().load(path);
        world
            .resource::<Assets<Shader>>()
            .get(&shader)
            .map(|shader| shader.source.as_str().to_owned())
            .ok_or_else(|| format!("{path} did not load"))
    }
}
