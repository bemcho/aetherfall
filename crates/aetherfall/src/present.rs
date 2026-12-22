//! Render scale: above 1x the 3D picture is drawn into a larger image, which a second camera
//! shows on the window under the UI. The image keeps the window's logical size, so picking,
//! labels and the orbit work on it as they do on the window.

use bevy::{
    camera::{CameraOutputMode, CameraUpdateSystems, Hdr, ImageRenderTarget, RenderTarget},
    core_pipeline::tonemapping::{DebandDither, Tonemapping},
    image::ImageSampler,
    prelude::*,
    render::{
        error_handler::{ErrorType, RenderError, RenderErrorHandler, RenderErrorPolicy},
        render_resource::{BlendComponent, BlendFactor, BlendOperation, BlendState, TextureFormat},
        renderer::RenderDevice,
        texture::TextureCache,
        view::Msaa,
    },
    window::{PrimaryWindow, WindowRef},
};
use gt_settings::{GameChoice, GameRow, GameRows, Settings};

use crate::home::text::HomeText;

const SCALE_SETTING: &str = "gfx_scale";

/// The window's picture is 8-bit sRGB, so the scene's pipelines and colours stay as at 1x.
const PICTURE_FORMAT: TextureFormat = TextureFormat::Rgba8UnormSrgb;

/// What the player chose in the Render scale row.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
enum RenderScale {
    #[default]
    Native,
    OneAndAHalf,
    Double,
}

#[derive(Debug, PartialEq)]
struct UnknownScale(String);

impl std::fmt::Display for UnknownScale {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "unknown Render scale value {:?}", self.0)
    }
}

impl RenderScale {
    const ALL: [Self; 3] = [Self::Native, Self::OneAndAHalf, Self::Double];

    fn setting(self) -> &'static str {
        match self {
            Self::Native => "1",
            Self::OneAndAHalf => "1.5",
            Self::Double => "2",
        }
    }

    fn from_setting(value: &str) -> Result<Self, UnknownScale> {
        Self::ALL
            .into_iter()
            .find(|scale| scale.setting() == value)
            .ok_or_else(|| UnknownScale(value.to_owned()))
    }

    fn factor(self) -> f32 {
        match self {
            Self::Native => 1.0,
            Self::OneAndAHalf => 1.5,
            Self::Double => 2.0,
        }
    }
}

/// The largest side of a texture the device can make.
#[derive(Resource, Clone, Copy)]
struct LargestTexture(u32);

impl Default for LargestTexture {
    fn default() -> Self {
        Self(u32::MAX)
    }
}

/// Seconds after the scale was given up in which more errors are the echo of the same shortage: the
/// frame already on its way to the renderer still draws above 1x.
const ECHO_SECONDS: f32 = 2.0;

/// When the graphics card ran out of memory above 1x, in seconds of real time. The rest of the
/// session stays at 1x.
#[derive(Resource, Default)]
struct GivenUp(Option<f32>);

impl GivenUp {
    fn is_echoed_by(&self, ty: ErrorType, now: f32) -> bool {
        matches!(ty, ErrorType::OutOfMemory | ErrorType::Validation)
            && self.0.is_some_and(|at| now - at < ECHO_SECONDS)
    }
}

type ErrorHandler = for<'a> fn(&'a RenderError, &'a mut World, &'a mut World) -> RenderErrorPolicy;

/// The game's own handler, for every error that [`give_up_the_scale`] does not settle.
#[derive(Resource)]
struct NextErrorHandler(ErrorHandler);

/// The size of the picture for one window and one chosen scale.
#[derive(Clone, Copy, Debug, PartialEq)]
struct PictureSize {
    pixels: UVec2,
    window: UVec2,
    /// The picture's pixels per window pixel, along each side.
    factor: f32,
    /// The window's scale factor times `factor`, so the logical size is the window's.
    scale_factor: f32,
}

impl PictureSize {
    /// The wanted scale, or the largest one below it that the device can hold.
    fn of(window: &Window, scale: RenderScale, largest: u32) -> Self {
        let pixels = window.resolution.physical_size();
        let fitting = largest as f32 / pixels.max_element() as f32;
        let factor = scale.factor().min(fitting).max(1.0);
        Self {
            pixels: (pixels.as_vec2() * factor).round().as_uvec2(),
            window: pixels,
            factor,
            scale_factor: window.resolution.scale_factor() * factor,
        }
    }

    /// Whether the 3D cameras draw to the window themselves, as without this module.
    fn is_native(self) -> bool {
        self.factor <= 1.0
    }

    fn log_line(self) -> String {
        format!(
            "Render scale: {}x, picture {}x{}, window {}x{}",
            self.factor, self.pixels.x, self.pixels.y, self.window.x, self.window.y
        )
    }
}

/// The size the window and the chosen scale call for, once there is a window.
#[derive(Resource, Default)]
struct WantedSize(Option<PictureSize>);

/// The image the 3D cameras draw into above 1x.
struct ScaledImage {
    handle: Handle<Image>,
    size: PictureSize,
}

impl ScaledImage {
    fn target(&self) -> ImageRenderTarget {
        ImageRenderTarget {
            handle: self.handle.clone(),
            scale_factor: self.size.scale_factor,
        }
    }
}

#[derive(Resource, Default)]
struct Picture(Option<ScaledImage>);

/// A 3D camera that draws into the picture instead of the window.
#[derive(Component)]
struct DrawsScaled;

/// The camera that draws the picture, and all UI, to the window.
#[derive(Component)]
struct Presenter;

/// The node that shows the picture under the UI.
#[derive(Component)]
struct ShownPicture;

pub(crate) fn add_present(app: &mut App) {
    app.init_resource::<RenderScale>()
        .init_resource::<LargestTexture>()
        .init_resource::<GivenUp>()
        .init_resource::<WantedSize>()
        .init_resource::<Picture>()
        .add_systems(
            Startup,
            (
                ask_the_device.run_if(resource_exists::<RenderDevice>),
                handle_errors_first.run_if(resource_exists::<RenderErrorHandler>),
                register_scale_row
                    .run_if(resource_exists::<GameRows>)
                    .run_if(resource_exists::<HomeText>),
            ),
        )
        .add_systems(
            PostUpdate,
            (
                read_the_scale_row.run_if(resource_exists_and_changed::<Settings>),
                measure_the_window,
                make_the_picture,
                aim_the_cameras,
                keep_the_presenter,
            )
                .chain()
                .before(CameraUpdateSystems),
        );
}

fn ask_the_device(device: Res<RenderDevice>, mut largest: ResMut<LargestTexture>) {
    largest.0 = device.limits().max_texture_dimension_2d;
}

fn handle_errors_first(mut commands: Commands, mut handler: ResMut<RenderErrorHandler>) {
    commands.insert_resource(NextErrorHandler(handler.0));
    handler.0 = give_up_the_scale;
}

/// Goes back to 1x when the graphics card runs out of memory above it, and keeps that error from
/// the game's own handler: that one drops the city's parts, which ends a shown city. Every other
/// error is the game's to handle. The saved choice stays, so the next start tries it again.
fn give_up_the_scale(
    error: &RenderError,
    main_world: &mut World,
    render_world: &mut World,
) -> RenderErrorPolicy {
    let now = main_world.resource::<Time<Real>>().elapsed_secs();
    let scaled = main_world.resource::<Picture>().0.is_some();
    let mut given_up = main_world.resource_mut::<GivenUp>();
    if scaled && given_up.0.is_none() && matches!(error.ty, ErrorType::OutOfMemory) {
        warn!("Render scale: the graphics card ran out of memory, using 1x until the next start");
        given_up.0 = Some(now);
    }
    if given_up.is_echoed_by(error.ty, now) {
        // It holds the frame's textures, the failed one too, and would give them out again.
        render_world.insert_resource(TextureCache::default());
        return RenderErrorPolicy::Ignore;
    }
    let next = main_world.resource::<NextErrorHandler>().0;
    next(error, main_world, render_world)
}

fn register_scale_row(text: Res<HomeText>, mut rows: ResMut<GameRows>) {
    rows.register_graphics_row(scale_row(&text))
        .unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
}

/// The Graphics tab's "Render scale" row, under Preset: 1x, 1.5x and 2x, 1x by default.
fn scale_row(text: &HomeText) -> GameRow {
    let choice = |scale: RenderScale| GameChoice {
        value: scale.setting().to_owned(),
        label: text
            .line(&format!("render_scale.choice.{}", scale.setting()))
            .to_owned(),
    };
    GameRow {
        key: SCALE_SETTING.to_owned(),
        label: text.line("render_scale.label").to_owned(),
        choices: RenderScale::ALL.map(choice).to_vec(),
        default: RenderScale::default().setting().to_owned(),
    }
}

fn read_the_scale_row(
    settings: Res<Settings>,
    mut scale: ResMut<RenderScale>,
    mut warned: Local<bool>,
) {
    let chosen = settings
        .game_value(SCALE_SETTING)
        .map_or(Ok(RenderScale::default()), RenderScale::from_setting);
    let chosen = chosen.unwrap_or_else(|unknown| {
        if !std::mem::replace(&mut *warned, true) {
            warn!("{unknown}; Render scale falls back to 1x");
        }
        RenderScale::default()
    });
    scale.set_if_neq(chosen);
}

fn measure_the_window(
    chosen: Res<RenderScale>,
    given_up: Res<GivenUp>,
    largest: Res<LargestTexture>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut wanted: ResMut<WantedSize>,
    mut warned: Local<bool>,
) {
    let Ok(window) = windows.single() else {
        return;
    };
    // A minimized window keeps the picture it had.
    if window.resolution.physical_size().min_element() == 0 {
        return;
    }
    let scale = if given_up.0.is_some() {
        RenderScale::Native
    } else {
        *chosen
    };
    let size = PictureSize::of(window, scale, largest.0);
    if size.factor < scale.factor() && !std::mem::replace(&mut *warned, true) {
        warn!(
            "Render scale: {}x does not fit a {} pixel texture, using {}x",
            scale.factor(),
            largest.0,
            size.factor
        );
    }
    if wanted.0 != Some(size) {
        // A game that stays at 1x says nothing about its picture.
        if !size.is_native() || wanted.0.is_some_and(|last| !last.is_native()) {
            info!("{}", size.log_line());
        }
        wanted.0 = Some(size);
    }
}

/// Makes or drops the image. There is one only above 1x and while a 3D camera draws for the
/// window, and a new one only for a new size in pixels.
fn make_the_picture(
    wanted: Res<WantedSize>,
    primary: Query<Entity, With<PrimaryWindow>>,
    cameras: Query<(&RenderTarget, Has<DrawsScaled>), With<Camera3d>>,
    mut picture: ResMut<Picture>,
    mut images: ResMut<Assets<Image>>,
) {
    let primary = primary.single().ok();
    let draws_for_the_window = cameras
        .iter()
        .any(|(target, scaled)| scaled || is_window(target, primary));
    let needed = wanted
        .0
        .filter(|size| !size.is_native() && draws_for_the_window);
    let current = picture.0.as_ref().map(|image| image.size);
    if needed == current {
        return;
    }
    let previous = picture.0.take();
    picture.0 = needed.map(|size| {
        let handle = match previous {
            Some(image) if image.size.pixels == size.pixels => image.handle,
            _ => images.add(new_image(size.pixels)),
        };
        ScaledImage { handle, size }
    });
}

fn new_image(pixels: UVec2) -> Image {
    let mut image = Image::new_target_texture(pixels.x, pixels.y, PICTURE_FORMAT, None);
    // At 2x one linear sample is the average of four pixels.
    image.sampler = ImageSampler::linear();
    // The camera draws every pixel, so there is nothing to keep, upload or copy.
    image.data = None;
    image.copy_on_resize = false;
    image
}

fn is_window(target: &RenderTarget, primary: Option<Entity>) -> bool {
    match target {
        RenderTarget::Window(WindowRef::Primary) => true,
        RenderTarget::Window(WindowRef::Entity(entity)) => Some(*entity) == primary,
        _ => false,
    }
}

type AimedCameras<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut Camera,
        &'static mut RenderTarget,
        &'static mut Projection,
        Has<DrawsScaled>,
    ),
    With<Camera3d>,
>;

/// Points every 3D camera of the window at the picture, or back at the window.
fn aim_the_cameras(
    mut commands: Commands,
    picture: Res<Picture>,
    primary: Query<Entity, With<PrimaryWindow>>,
    mut cameras: AimedCameras,
) {
    let primary = primary.single().ok();
    for (entity, mut camera, mut target, mut projection, scaled) in &mut cameras {
        match &picture.0 {
            Some(image) if scaled || is_window(&target, primary) => {
                let wanted = image.target();
                if matches!(&*target, RenderTarget::Image(current) if *current == wanted) {
                    continue;
                }
                *target = RenderTarget::Image(wanted);
                camera.output_mode = opaque_output();
                commands.entity(entity).insert(DrawsScaled);
            }
            None if scaled => {
                *target = RenderTarget::default();
                camera.output_mode = CameraOutputMode::default();
                commands.entity(entity).remove::<DrawsScaled>();
            }
            _ => continue,
        }
        // Bevy's camera_system reads a new target's size only when the projection changes.
        projection.set_changed();
    }
}

/// Writes the scene's colours and leaves the picture's alpha at one. Shaders may write any
/// alpha, which the window ignores but the node that shows the picture would blend with.
fn opaque_output() -> CameraOutputMode {
    let component = |src_factor, dst_factor| BlendComponent {
        src_factor,
        dst_factor,
        operation: BlendOperation::Add,
    };
    CameraOutputMode::Write {
        blend_state: Some(BlendState {
            color: component(BlendFactor::One, BlendFactor::Zero),
            alpha: component(BlendFactor::Zero, BlendFactor::One),
        }),
        clear_color: ClearColorConfig::Custom(Color::BLACK),
    }
}

/// Keeps the second camera and the node that shows the picture exactly while there is one.
fn keep_the_presenter(
    mut commands: Commands,
    picture: Res<Picture>,
    scene_cameras: Query<Has<Hdr>, With<DrawsScaled>>,
    mut presenters: Query<(Entity, Has<Hdr>, &mut Projection), With<Presenter>>,
    mut shown: Query<(Entity, &mut ImageNode), With<ShownPicture>>,
) {
    let Some(image) = &picture.0 else {
        let cameras = presenters.iter().map(|(entity, ..)| entity);
        for entity in cameras.chain(shown.iter().map(|(entity, _)| entity)) {
            commands.entity(entity).despawn();
        }
        return;
    };
    // UI is drawn with the pipelines it has at 1x, so none of it is missing for a frame.
    let hdr = scene_cameras.iter().any(|hdr| hdr);
    match presenters.single_mut() {
        Ok((entity, had_hdr, mut projection)) => {
            if had_hdr != hdr {
                set_hdr(&mut commands.entity(entity), hdr);
            }
            // A resized window has its new size here in the same frame, too.
            if picture.is_changed() {
                projection.set_changed();
            }
        }
        Err(_) => set_hdr(&mut commands.spawn(presenter()), hdr),
    }
    match shown.single_mut() {
        Ok((_, mut node)) if node.image != image.handle => node.image = image.handle.clone(),
        Ok(_) => {}
        Err(_) => {
            commands.spawn(shown_picture(image.handle.clone()));
        }
    }
}

fn set_hdr(camera: &mut EntityCommands, hdr: bool) {
    if hdr {
        camera.insert(Hdr);
    } else {
        camera.remove::<Hdr>();
    }
}

/// Draws after the 3D camera and changes no colour of its own.
fn presenter() -> impl Bundle {
    (
        Presenter,
        Camera2d,
        Camera {
            order: 1,
            ..default()
        },
        Msaa::Off,
        Tonemapping::None,
        DebandDither::Disabled,
    )
}

/// The picture over the whole window, under all UI, taking no pointer events.
fn shown_picture(image: Handle<Image>) -> impl Bundle {
    (
        ShownPicture,
        // At an odd size the picture's sides are not exactly in the window's proportion.
        ImageNode::new(image).with_mode(NodeImageMode::Stretch),
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            ..default()
        },
        GlobalZIndex(i32::MIN),
        Pickable::IGNORE,
    )
}

#[cfg(test)]
mod tests {
    use bevy::{
        ecs::system::RunSystemOnce,
        image::ImageFilterMode,
        render::{camera::camera_system, texture::ManualTextureViews},
        ui::DefaultUiCamera,
        window::{WindowCreated, WindowResized, WindowResolution, WindowScaleFactorChanged},
    };
    use gt_settings::OpenSettings;

    use super::*;
    use crate::{
        tests::{Scratch, base_app},
        ui_feedback::fixtures::ui_tap,
        ui_theme::add_ui_theme,
    };

    /// A window of 1280x720 pixels and the real `camera_system`, without a renderer.
    fn present_app(scratch: &Scratch, settings_file: &str, window_scale: f32) -> App {
        std::fs::write(scratch.0.join("settings.txt"), settings_file).unwrap();
        let mut app = base_app(scratch, &[]);
        app.init_resource::<ManualTextureViews>()
            .add_message::<WindowCreated>()
            .add_message::<WindowResized>()
            .add_message::<WindowScaleFactorChanged>()
            .add_systems(PostUpdate, camera_system.in_set(CameraUpdateSystems));
        add_present(&mut app);
        let mut resolution = WindowResolution::new(1280, 720);
        resolution.set_scale_factor(window_scale);
        app.world_mut().spawn((
            Window {
                resolution,
                ..default()
            },
            PrimaryWindow,
        ));
        app
    }

    fn scene_camera(app: &mut App) -> Entity {
        app.world_mut().spawn(Camera3d::default()).id()
    }

    fn choose(app: &mut App, scale: RenderScale) {
        app.insert_resource(scale);
        app.update();
    }

    fn resize(app: &mut App, width: u32, height: u32) {
        let mut windows = app
            .world_mut()
            .query_filtered::<&mut Window, With<PrimaryWindow>>();
        windows
            .single_mut(app.world_mut())
            .unwrap()
            .resolution
            .set_physical_resolution(width, height);
        app.update();
    }

    fn camera(app: &App, entity: Entity) -> &Camera {
        app.world().get::<Camera>(entity).unwrap()
    }

    fn image_target(app: &App, entity: Entity) -> Option<&ImageRenderTarget> {
        match app.world().get::<RenderTarget>(entity).unwrap() {
            RenderTarget::Image(target) => Some(target),
            _ => None,
        }
    }

    fn pixels_of(app: &App, entity: Entity) -> UVec2 {
        let target = image_target(app, entity).expect("the camera draws into an image");
        let images = app.world().resource::<Assets<Image>>();
        images.get(&target.handle).unwrap().size()
    }

    fn count<C: Component>(app: &mut App) -> usize {
        let mut entities = app.world_mut().query_filtered::<(), With<C>>();
        entities.iter(app.world()).count()
    }

    fn image_count(app: &App) -> usize {
        app.world().resource::<Assets<Image>>().len()
    }

    fn presenter_of(app: &mut App) -> Entity {
        let mut presenters = app.world_mut().query_filtered::<Entity, With<Presenter>>();
        presenters.single(app.world()).unwrap()
    }

    /// The camera that UI without a camera of its own goes to.
    fn ui_camera(app: &mut App) -> Entity {
        app.world_mut()
            .run_system_once(|cameras: DefaultUiCamera| cameras.get())
            .unwrap()
            .expect("a camera on the window")
    }

    fn shows(app: &mut App, line: &str) -> bool {
        let mut texts = app.world_mut().query::<&Text>();
        texts.iter(app.world()).any(|text| text.0 == line)
    }

    fn open_graphics_tab(app: &mut App) {
        app.world_mut().write_message(OpenSettings);
        app.update();
        for _ in 0..8 {
            if shows(app, "Render scale") {
                return;
            }
            ui_tap(app, KeyCode::Tab);
        }
        panic!("no Settings tab shows the Render scale row");
    }

    /// The logical size and what one pointer position picks.
    fn view(app: &App, entity: Entity) -> (Vec2, Ray3d) {
        let camera = camera(app, entity);
        assert!(camera.computed.clip_from_view != Mat4::ZERO);
        let ray = camera
            .viewport_to_world(&GlobalTransform::IDENTITY, Vec2::new(200.0, 150.0))
            .unwrap();
        (camera.logical_viewport_size().unwrap(), ray)
    }

    #[test]
    fn every_scale_keeps_the_logical_size_and_the_picked_ray() {
        for window_scale in [1.0, 1.25] {
            let scratch = Scratch::new("present-picking");
            let mut app = present_app(&scratch, "", window_scale);
            let scene = scene_camera(&mut app);
            app.update();
            let (size, ray) = view(&app, scene);
            assert_eq!(size, Vec2::new(1280.0, 720.0) / window_scale);

            for scale in [RenderScale::OneAndAHalf, RenderScale::Double] {
                choose(&mut app, scale);
                let (scaled_size, scaled_ray) = view(&app, scene);
                assert_eq!(scaled_size, size, "{scale:?} at {window_scale}");
                assert!(scaled_ray.origin.abs_diff_eq(ray.origin, 1e-4));
                assert!(scaled_ray.direction.abs_diff_eq(*ray.direction, 1e-5));
            }
        }
    }

    #[test]
    fn native_scale_draws_to_the_window_with_no_second_camera_and_no_image() {
        let scratch = Scratch::new("present-native");
        let mut app = present_app(&scratch, "", 1.0);
        let scene = scene_camera(&mut app);
        let images = image_count(&app);
        app.update();

        assert!(image_target(&app, scene).is_none());
        assert_eq!(count::<Presenter>(&mut app), 0);
        assert_eq!(count::<ShownPicture>(&mut app), 0);
        assert_eq!(image_count(&app), images);
    }

    #[test]
    fn the_saved_scale_applies_in_the_first_frame_with_one_camera_on_the_window() {
        let scratch = Scratch::new("present-saved");
        let mut app = present_app(&scratch, "game.gfx_scale = 2\n", 1.0);
        let scene = scene_camera(&mut app);
        app.update();

        assert_eq!(pixels_of(&app, scene), UVec2::new(2560, 1440));
        assert_eq!(
            camera(&app, scene).physical_target_size(),
            Some(UVec2::new(2560, 1440))
        );
        let presenter = presenter_of(&mut app);
        assert!(matches!(
            app.world().get::<RenderTarget>(presenter),
            Some(RenderTarget::Window(WindowRef::Primary))
        ));
        assert!(camera(&app, presenter).order > camera(&app, scene).order);
        assert_eq!(ui_camera(&mut app), presenter);
    }

    #[test]
    fn the_picture_is_shown_under_all_ui_and_takes_no_pointer() {
        let scratch = Scratch::new("present-node");
        let mut app = present_app(&scratch, "game.gfx_scale = 2\n", 1.0);
        let scene = scene_camera(&mut app);
        app.update();

        let mut shown = app
            .world_mut()
            .query_filtered::<(&ImageNode, &GlobalZIndex, &Pickable), With<ShownPicture>>();
        let (node, layer, pickable) = shown.single(app.world()).unwrap();
        assert_eq!(node.image, image_target(&app, scene).unwrap().handle);
        assert!(matches!(node.image_mode, NodeImageMode::Stretch));
        assert_eq!(*layer, GlobalZIndex(i32::MIN));
        assert_eq!(*pickable, Pickable::IGNORE);
    }

    #[test]
    fn the_picture_keeps_the_window_s_colours_and_holds_no_pixels_in_memory() {
        let scratch = Scratch::new("present-colours");
        let mut app = present_app(&scratch, "game.gfx_scale = 2\n", 1.0);
        let scene = scene_camera(&mut app);
        app.update();

        let images = app.world().resource::<Assets<Image>>();
        let image = images
            .get(&image_target(&app, scene).unwrap().handle)
            .unwrap();
        assert_eq!(
            image.texture_descriptor.format,
            TextureFormat::Rgba8UnormSrgb
        );
        assert!(matches!(
            &image.sampler,
            ImageSampler::Descriptor(sampler)
                if matches!(sampler.min_filter, ImageFilterMode::Linear)
                    && matches!(sampler.mag_filter, ImageFilterMode::Linear)
        ));
        assert!(image.data.is_none());
        assert!(!image.copy_on_resize);
        let CameraOutputMode::Write {
            blend_state: Some(blend),
            ..
        } = &camera(&app, scene).output_mode
        else {
            panic!("the scene is blended into the picture");
        };
        assert_eq!(blend.color.src_factor, BlendFactor::One);
        assert_eq!(blend.color.dst_factor, BlendFactor::Zero);
        assert_eq!(blend.alpha.src_factor, BlendFactor::Zero);
        assert_eq!(blend.alpha.dst_factor, BlendFactor::One);
    }

    #[test]
    fn a_new_scene_camera_gets_the_picture_in_the_same_frame() {
        let scratch = Scratch::new("present-new-camera");
        let mut app = present_app(&scratch, "game.gfx_scale = 2\n", 1.0);
        let first = scene_camera(&mut app);
        app.update();
        let images = image_count(&app);

        app.world_mut().despawn(first);
        let second = scene_camera(&mut app);
        app.update();

        assert_eq!(
            camera(&app, second).physical_target_size(),
            Some(UVec2::new(2560, 1440))
        );
        assert_eq!(image_count(&app), images);
        assert_eq!(count::<Presenter>(&mut app), 1);
    }

    #[test]
    fn a_resize_makes_one_new_image_in_the_same_frame() {
        let scratch = Scratch::new("present-resize");
        let mut app = present_app(&scratch, "game.gfx_scale = 1.5\n", 1.0);
        let scene = scene_camera(&mut app);
        app.update();
        let first = image_target(&app, scene).unwrap().handle.id();
        app.update();
        assert_eq!(image_target(&app, scene).unwrap().handle.id(), first);

        resize(&mut app, 720, 400);

        assert_eq!(pixels_of(&app, scene), UVec2::new(1080, 600));
        assert_eq!(
            camera(&app, scene).logical_viewport_size(),
            Some(Vec2::new(720.0, 400.0))
        );
        let presenter = presenter_of(&mut app);
        assert_eq!(
            camera(&app, presenter).physical_target_size(),
            Some(UVec2::new(720, 400))
        );
        let second = image_target(&app, scene).unwrap().handle.id();
        assert_ne!(second, first);
        app.update();
        assert_eq!(image_target(&app, scene).unwrap().handle.id(), second);
    }

    #[test]
    fn a_new_window_scale_factor_keeps_the_image() {
        let scratch = Scratch::new("present-scale-factor");
        let mut app = present_app(&scratch, "game.gfx_scale = 2\n", 1.0);
        let scene = scene_camera(&mut app);
        app.update();
        let image = image_target(&app, scene).unwrap().handle.id();

        let mut windows = app.world_mut().query::<&mut Window>();
        windows
            .single_mut(app.world_mut())
            .unwrap()
            .resolution
            .set_scale_factor(1.25);
        app.update();

        assert_eq!(image_target(&app, scene).unwrap().handle.id(), image);
        assert_eq!(
            camera(&app, scene).logical_viewport_size(),
            Some(Vec2::new(1024.0, 576.0))
        );
    }

    #[test]
    fn back_to_native_scale_leaves_nothing_behind() {
        let scratch = Scratch::new("present-back");
        let mut app = present_app(&scratch, "", 1.0);
        let scene = scene_camera(&mut app);
        app.update();
        let images = image_count(&app);
        choose(&mut app, RenderScale::Double);

        choose(&mut app, RenderScale::Native);
        assert_eq!(
            camera(&app, scene).physical_target_size(),
            Some(UVec2::new(1280, 720))
        );
        assert!(image_target(&app, scene).is_none());
        assert!(matches!(
            camera(&app, scene).output_mode,
            CameraOutputMode::Write {
                blend_state: None,
                ..
            }
        ));
        assert_eq!(count::<DrawsScaled>(&mut app), 0);
        assert_eq!(count::<Presenter>(&mut app), 0);
        assert_eq!(count::<ShownPicture>(&mut app), 0);
        app.update();
        assert_eq!(image_count(&app), images);
    }

    #[test]
    fn without_a_scene_camera_there_is_no_second_camera() {
        let scratch = Scratch::new("present-no-scene");
        let mut app = present_app(&scratch, "game.gfx_scale = 2\n", 1.0);
        let scene = scene_camera(&mut app);
        app.update();

        app.world_mut().despawn(scene);
        app.update();

        assert_eq!(count::<Presenter>(&mut app), 0);
        assert_eq!(count::<ShownPicture>(&mut app), 0);
    }

    #[test]
    fn a_picture_above_the_texture_limit_uses_the_largest_scale_that_fits() {
        let scratch = Scratch::new("present-limit");
        let mut app = present_app(&scratch, "game.gfx_scale = 2\n", 1.0);
        app.insert_resource(LargestTexture(2000));
        let scene = scene_camera(&mut app);
        app.update();

        assert_eq!(pixels_of(&app, scene), UVec2::new(2000, 1125));
        assert_eq!(
            camera(&app, scene).logical_viewport_size(),
            Some(Vec2::new(1280.0, 720.0))
        );
    }

    #[test]
    fn a_window_as_wide_as_the_texture_limit_stays_native() {
        let scratch = Scratch::new("present-no-room");
        let mut app = present_app(&scratch, "game.gfx_scale = 2\n", 1.0);
        app.insert_resource(LargestTexture(1280));
        let scene = scene_camera(&mut app);
        app.update();

        assert!(image_target(&app, scene).is_none());
        assert_eq!(count::<Presenter>(&mut app), 0);
    }

    fn error(ty: ErrorType) -> RenderError {
        RenderError {
            ty,
            description: String::new(),
            source: None,
        }
    }

    /// The errors that reached the game's own handler.
    #[derive(Resource, Default)]
    struct Passed(Vec<ErrorType>);

    fn record(error: &RenderError, main_world: &mut World, _: &mut World) -> RenderErrorPolicy {
        main_world.resource_mut::<Passed>().0.push(error.ty);
        RenderErrorPolicy::StopRendering
    }

    /// An app whose game handler is [`record`], after its first frame.
    fn app_with_a_handler(scratch: &Scratch, settings_file: &str) -> (App, Entity) {
        let mut app = present_app(scratch, settings_file, 1.0);
        app.init_resource::<Passed>()
            .insert_resource(RenderErrorHandler(record));
        let scene = scene_camera(&mut app);
        app.update();
        (app, scene)
    }

    /// Reports an error as Bevy does, and says whether it reached the game's handler.
    fn reaches_the_game(app: &mut App, ty: ErrorType) -> bool {
        let handler = app.world().resource::<RenderErrorHandler>().0;
        let before = app.world().resource::<Passed>().0.len();
        let mut render_world = World::new();
        let policy = handler(&error(ty), app.world_mut(), &mut render_world);
        let reached = app.world().resource::<Passed>().0.len() > before;
        assert_eq!(
            matches!(policy, RenderErrorPolicy::Ignore),
            !reached,
            "the one that settles the error decides what follows"
        );
        assert_eq!(render_world.contains_resource::<TextureCache>(), !reached);
        reached
    }

    #[test]
    fn running_out_of_memory_above_native_goes_back_to_it_and_spares_the_city() {
        let scratch = Scratch::new("present-memory");
        let (mut app, scene) = app_with_a_handler(&scratch, "game.gfx_scale = 2\n");
        let picture = image_target(&app, scene).unwrap().handle.id();

        assert!(reaches_the_game(&mut app, ErrorType::Validation));
        app.update();
        assert!(image_target(&app, scene).is_some(), "not a lack of memory");

        assert!(!reaches_the_game(&mut app, ErrorType::OutOfMemory));
        assert!(!reaches_the_game(&mut app, ErrorType::OutOfMemory));
        assert!(!reaches_the_game(&mut app, ErrorType::Validation));
        app.update();
        app.update();
        assert!(image_target(&app, scene).is_none());
        assert!(!app.world().resource::<Assets<Image>>().contains(picture));
        assert_eq!(
            app.world().resource::<Settings>().game_value(SCALE_SETTING),
            Some("2"),
            "the choice stays saved"
        );
    }

    #[test]
    fn errors_after_the_echo_are_the_game_s() {
        let scratch = Scratch::new("present-memory-later");
        let (mut app, _) = app_with_a_handler(&scratch, "game.gfx_scale = 2\n");
        assert!(!reaches_the_game(&mut app, ErrorType::OutOfMemory));
        app.update();

        app.world_mut().resource_mut::<GivenUp>().0 = Some(-ECHO_SECONDS);

        assert!(reaches_the_game(&mut app, ErrorType::OutOfMemory));
        assert!(reaches_the_game(&mut app, ErrorType::Validation));
    }

    #[test]
    fn running_out_of_memory_at_native_is_the_game_s() {
        let scratch = Scratch::new("present-memory-native");
        let (mut app, _) = app_with_a_handler(&scratch, "");

        assert!(reaches_the_game(&mut app, ErrorType::OutOfMemory));
    }

    #[test]
    fn the_second_camera_is_hdr_while_the_scene_camera_is() {
        let scratch = Scratch::new("present-hdr");
        let mut app = present_app(&scratch, "game.gfx_scale = 2\n", 1.0);
        let scene = scene_camera(&mut app);
        app.world_mut().entity_mut(scene).insert(Hdr);
        app.update();
        let presenter = presenter_of(&mut app);
        assert!(app.world().get::<Hdr>(presenter).is_some());

        app.world_mut().entity_mut(scene).remove::<Hdr>();
        app.update();
        assert_eq!(presenter_of(&mut app), presenter);
        assert!(app.world().get::<Hdr>(presenter).is_none());
    }

    #[test]
    fn an_unknown_value_counts_as_native() {
        assert_eq!(
            RenderScale::from_setting("4"),
            Err(UnknownScale("4".to_owned()))
        );
        let scratch = Scratch::new("present-unknown");
        let mut app = present_app(&scratch, "game.gfx_scale = 4\n", 1.0);
        let scene = scene_camera(&mut app);
        app.update();

        assert_eq!(*app.world().resource::<RenderScale>(), RenderScale::Native);
        assert!(image_target(&app, scene).is_none());
    }

    #[test]
    fn each_change_is_logged_with_both_sizes() {
        let window = Window {
            resolution: WindowResolution::new(2560, 1440),
            ..default()
        };
        let size = PictureSize::of(&window, RenderScale::Double, u32::MAX);
        assert_eq!(
            size.log_line(),
            "Render scale: 2x, picture 5120x2880, window 2560x1440"
        );
    }

    #[test]
    fn the_row_is_on_the_graphics_tab_with_its_texts() {
        let scratch = Scratch::new("present-row");
        let mut app = present_app(&scratch, "", 1.0);
        add_ui_theme(&mut app);
        app.insert_resource(HomeText::builtin().expect("the home text"));
        app.update();

        open_graphics_tab(&mut app);

        assert!(shows(&mut app, "Preset"), "the row is under Preset");
        assert!(shows(&mut app, "1x"), "the default is shown");
    }

    #[test]
    fn apply_in_settings_switches_the_picture_at_once() {
        let scratch = Scratch::new("present-apply");
        let mut app = present_app(&scratch, "", 1.0);
        add_ui_theme(&mut app);
        app.insert_resource(HomeText::builtin().expect("the home text"));
        let scene = scene_camera(&mut app);
        app.update();
        open_graphics_tab(&mut app);

        // Down to the row, two steps to 2x, down to Apply.
        for key in [
            KeyCode::ArrowDown,
            KeyCode::ArrowRight,
            KeyCode::ArrowRight,
            KeyCode::ArrowDown,
            KeyCode::Enter,
        ] {
            ui_tap(&mut app, key);
        }

        assert_eq!(pixels_of(&app, scene), UVec2::new(2560, 1440));
        let saved = std::fs::read_to_string(scratch.0.join("settings.txt")).unwrap();
        assert!(saved.lines().any(|line| line == "game.gfx_scale = 2"));
    }
}
