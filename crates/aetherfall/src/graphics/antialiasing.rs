//! Which antialiasing Home's camera draws with, in Rock City and in live Home, in either of its
//! lights: the stored `game.gfx_aa` choice, made in Settings, Graphics. SMAA, the default, works on
//! one finished picture. TAA averages several frames: edges crawl much less under a moving camera,
//! but the picture is a little softer and can leave trails. It is not the default because the far
//! stair flights flicker under it and lose their thin dark risers.
//!
//! TAA also needs a picture of 16 bits a colour, which it is given in the renderer
//! ([`add_taa_picture_format`]). That changes the format alone. Whether Bevy tonemaps the picture
//! stays with the camera's `Hdr`, so a picture without it looks as it does in 8 bits.
//!
//! [`ChoiceReader`] reads this choice and `skip_hidden.rs`'s.

use std::{fmt, marker::PhantomData};

use bevy::{
    anti_alias::taa::TemporalAntiAliasing,
    prelude::*,
    render::{
        Extract, ExtractSchedule, RenderApp,
        camera::{CameraMainPassTextureFormats, extract_cameras},
        render_resource::TextureFormat,
        sync_world::RenderEntity,
        view::ExtractedView,
    },
    ui_render::RenderUiSystems,
};
use gt_settings::{GameChoice, GameRow, GameRows, Settings};

use crate::{home::text::HomeText, present::register_scale_row};

/// The choice's key: `game.gfx_aa` in the settings file.
pub(super) const ANTIALIASING_SETTING: &str = "gfx_aa";

/// The format of a view under TAA. Bevy keeps TAA's history in the view's own format, and counts
/// in the history's alpha how long a pixel has been still: in 8 bits that alpha cannot pass 1, so
/// a still picture never settles.
const TAA_PICTURE_FORMAT: TextureFormat = TextureFormat::Rgba16Float;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Antialiasing {
    #[default]
    Smaa,
    Taa,
}

/// Puts the "Antialiasing" row on the Settings Graphics tab, under Render scale. Rows show in the
/// order they are registered, so the order of the two systems is stated.
pub(crate) fn add_antialiasing_row(app: &mut App) {
    app.add_systems(
        Startup,
        register_antialiasing_row
            .after(register_scale_row)
            .run_if(resource_exists::<GameRows>)
            .run_if(resource_exists::<HomeText>),
    );
}

pub(super) fn register_antialiasing_row(text: Res<HomeText>, mut rows: ResMut<GameRows>) {
    rows.register_graphics_row(antialiasing_row(&text))
        .unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
}

fn antialiasing_row(text: &HomeText) -> GameRow {
    let choice = |antialiasing: Antialiasing| GameChoice {
        value: antialiasing.setting().to_owned(),
        label: text
            .line(&format!("antialiasing.choice.{}", antialiasing.setting()))
            .to_owned(),
    };
    GameRow {
        key: ANTIALIASING_SETTING.to_owned(),
        label: text.line("antialiasing.label").to_owned(),
        choices: Antialiasing::ALL.map(choice).to_vec(),
        default: Antialiasing::default().setting().to_owned(),
    }
}

/// Puts the rule of TAA's picture into the renderer's extraction, where there is a renderer.
pub(super) fn add_taa_picture_format(app: &mut App) {
    if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
        render_app.add_systems(
            ExtractSchedule,
            keep_sixteen_bits_for_taa
                .after(extract_cameras)
                // The UI's view of a camera takes its format from the camera's entry.
                .before(RenderUiSystems::ExtractCameraViews),
        );
    }
}

/// Gives the view of every camera with TAA a picture of [`TAA_PICTURE_FORMAT`], and leaves
/// `ExtractedCamera::hdr` as it is.
fn keep_sixteen_bits_for_taa(
    mut commands: Commands,
    mut formats: ResMut<CameraMainPassTextureFormats>,
    cameras: Extract<Query<RenderEntity, With<TemporalAntiAliasing>>>,
) {
    for camera in &cameras {
        // `extract_cameras` has made an entry for every camera it took this frame.
        let Some(format) = formats.get_mut(&camera) else {
            continue;
        };
        *format = TAA_PICTURE_FORMAT;
        // `extract_cameras` inserts the view by a command, and the commands of the extraction
        // are applied only after all of it. This one, queued later, changes the view inserted.
        commands
            .entity(camera)
            .entry::<ExtractedView>()
            .and_modify(|mut view| view.target_format = TAA_PICTURE_FORMAT);
    }
}

/// Bevy's extraction of the cameras into a render world, without a GPU: `extract_cameras` and the
/// UI's view of a camera, their commands applied as Bevy applies them, after the whole
/// extraction. So what is read here is what the renderer draws with.
#[cfg(test)]
pub(crate) mod renderer {
    use bevy::{
        camera::RenderTargetInfo,
        core_pipeline::schedule::Core3d,
        ecs::schedule::ScheduleLabel,
        prelude::*,
        render::{
            ExtractSchedule, Render, RenderApp, RenderSystems,
            batching::gpu_preprocessing::{GpuPreprocessingMode, GpuPreprocessingSupport},
            camera::{
                CameraMainPassTextureFormats, CameraRenderGraph, ExtractedCamera, extract_cameras,
            },
            extract_plugin::ExtractPlugin,
            render_asset::RenderAssets,
            render_phase::ViewSortedRenderPhases,
            render_resource::TextureFormat,
            sync_world::{RenderEntity, SyncToRenderWorld},
            texture::{GpuImage, ManualTextureViews},
            view::ExtractedView,
        },
        ui_render::{RenderUiSystems, TransparentUi, UiCameraView, extract_ui_camera_view},
    };

    /// What the renderer holds of one camera.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) struct DrawnView {
        /// The format of the camera's picture: its textures, TAA's history and every pipeline.
        pub(crate) format: TextureFormat,
        /// Whether Bevy tonemaps the picture after it is drawn.
        pub(crate) hdr: bool,
        /// The camera's entry in `CameraMainPassTextureFormats`.
        pub(crate) entry: TextureFormat,
        /// The format of the view the UI draws into the picture through.
        pub(crate) ui: TextureFormat,
    }

    /// Gives `app`, which has no renderer, a render world that extracts its cameras.
    pub(crate) fn attach(app: &mut App) {
        app.add_plugins(ExtractPlugin::<RenderApp>::new(
            |_, _| {},
            Render::base_schedule,
            Render.intern(),
            RenderSystems::ExtractCommands.intern(),
            RenderSystems::PostCleanup.intern(),
        ));
        let render_app = app.sub_app_mut(RenderApp);
        // `RenderPlugin` names the schedule the render world runs; `ExtractPlugin` does not.
        render_app.update_schedule = Some(Render.intern());
        render_app
            .init_resource::<ManualTextureViews>()
            .init_resource::<RenderAssets<GpuImage>>()
            .init_resource::<CameraMainPassTextureFormats>()
            .init_resource::<ViewSortedRenderPhases<TransparentUi>>()
            .insert_resource(GpuPreprocessingSupport {
                max_supported_mode: GpuPreprocessingMode::None,
            })
            .add_systems(
                ExtractSchedule,
                (
                    extract_cameras,
                    extract_ui_camera_view
                        .after(extract_cameras)
                        .in_set(RenderUiSystems::ExtractCameraViews),
                ),
            );
    }

    /// [`attach`] for an app whose plugins are built already: the rule of TAA's picture, which
    /// they could not add without a render world, is added with it.
    pub(crate) fn attach_to_built(app: &mut App) {
        attach(app);
        super::add_taa_picture_format(app);
    }

    /// Runs a frame and reads what the renderer then holds of `camera`, which is given the size
    /// of a window and what a headless camera lacks to be extracted.
    pub(crate) fn draw_a_frame_of(app: &mut App, camera: Entity) -> DrawnView {
        let mut entity = app.world_mut().entity_mut(camera);
        if !entity.contains::<RenderEntity>() {
            // The new render world is told of a camera only as this is put on it.
            entity
                .remove::<SyncToRenderWorld>()
                .insert((SyncToRenderWorld::default(), CameraRenderGraph::new(Core3d)));
        }
        entity
            .get_mut::<Camera>()
            .expect("a camera")
            .computed
            .target_info = Some(RenderTargetInfo {
            physical_size: UVec2::new(1280, 720),
            scale_factor: 1.0,
        });
        app.update();

        let render_entity = app
            .world()
            .get::<RenderEntity>(camera)
            .expect("a synced camera")
            .id();
        let render = app.sub_app(RenderApp).world();
        let view = render
            .get::<ExtractedView>(render_entity)
            .expect("an extracted view");
        let ui = render
            .get::<UiCameraView>(render_entity)
            .and_then(|ui| render.get::<ExtractedView>(ui.0))
            .expect("the UI's view");
        DrawnView {
            format: view.target_format,
            hdr: render
                .get::<ExtractedCamera>(render_entity)
                .expect("an extracted camera")
                .hdr,
            entry: render.resource::<CameraMainPassTextureFormats>()[&render_entity],
            ui: ui.target_format,
        }
    }
}

/// A stored `game.gfx_aa` value that names no antialiasing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct UnknownAntialiasing(String);

impl fmt::Display for UnknownAntialiasing {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(
            formatter,
            "the Antialiasing value {:?} is not smaa or taa",
            self.0
        )
    }
}

impl std::error::Error for UnknownAntialiasing {}

impl Antialiasing {
    const ALL: [Self; 2] = [Self::Smaa, Self::Taa];

    fn setting(self) -> &'static str {
        match self {
            Self::Smaa => "smaa",
            Self::Taa => "taa",
        }
    }
}

/// A choice about Home's camera that the settings file stores as one word under one key.
pub(super) trait StoredChoice: Copy + Default {
    /// The choice's key: `game.<KEY>` in the settings file.
    const KEY: &'static str;
    /// The error for a stored value that names no choice.
    type Unknown;

    /// The choice a stored value names; a missing one is the default.
    fn from_setting(value: Option<&str>) -> Result<Self, Self::Unknown>;
}

impl StoredChoice for Antialiasing {
    const KEY: &'static str = ANTIALIASING_SETTING;
    type Unknown = UnknownAntialiasing;

    fn from_setting(value: Option<&str>) -> Result<Self, UnknownAntialiasing> {
        let Some(value) = value else {
            return Ok(Self::default());
        };
        Self::ALL
            .into_iter()
            .find(|antialiasing| antialiasing.setting() == value)
            .ok_or_else(|| UnknownAntialiasing(value.to_owned()))
    }
}

/// Reads a choice for as long as the game runs, and reports a value it does not know only once.
#[derive(Default)]
pub(super) struct ChoiceReader<C> {
    has_warned: bool,
    choice: PhantomData<C>,
}

pub(super) type AntialiasingReader = ChoiceReader<Antialiasing>;

impl<C: StoredChoice> ChoiceReader<C> {
    /// The choice the settings ask for. An unknown value is an error the first time, for the
    /// caller to warn of, and counts as the default from then on.
    pub(super) fn read(&mut self, settings: Option<&Settings>) -> Result<C, C::Unknown> {
        let value = settings.and_then(|settings| settings.game_value(C::KEY));
        C::from_setting(value).or_else(|unknown| {
            if self.take_the_warning() {
                Err(unknown)
            } else {
                Ok(C::default())
            }
        })
    }

    /// Uses up the one warning: true for the call that gets it.
    fn take_the_warning(&mut self) -> bool {
        !std::mem::replace(&mut self.has_warned, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{Scratch, launch_app_with};

    #[test]
    fn the_stored_values_name_smaa_and_taa_and_a_missing_one_is_smaa() {
        let table = [
            (None, Antialiasing::Smaa),
            (Some("smaa"), Antialiasing::Smaa),
            (Some("taa"), Antialiasing::Taa),
        ];

        for (value, expected) in table {
            assert_eq!(Antialiasing::from_setting(value), Ok(expected), "{value:?}");
        }
    }

    #[test]
    fn an_unknown_value_is_refused_by_name() {
        assert_eq!(
            Antialiasing::from_setting(Some("fxaa")),
            Err(UnknownAntialiasing("fxaa".to_owned()))
        );
    }

    #[test]
    fn reading_an_unknown_value_reports_it_once_and_gives_smaa_after() {
        let scratch = Scratch::new("antialiasing-one-warning");
        let line = format!("game.{ANTIALIASING_SETTING} = fxaa\n");
        std::fs::write(scratch.0.join("settings.txt"), line).expect("a settings file");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        app.update();
        let settings = app.world().get_resource::<Settings>();
        let mut reader = AntialiasingReader::default();

        assert_eq!(
            reader.read(settings),
            Err(UnknownAntialiasing("fxaa".to_owned()))
        );
        for _ in 0..2 {
            assert_eq!(reader.read(settings), Ok(Antialiasing::Smaa));
        }
    }
}
