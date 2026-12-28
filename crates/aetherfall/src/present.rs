//! Render scale: above 1x the 3D picture is drawn into a larger image, which a second camera
//! shows on the window under the UI. The image keeps the window's logical size, so picking,
//! labels and the orbit work on it as they do on the window.
//!
//! A film ([`Offscreen`]) is drawn the same way at its own size, and a third camera reduces the
//! picture into the image the frames are read from, which holds no UI.

use bevy::{
    camera::{
        CameraOutputMode, CameraUpdateSystems, Hdr, ImageRenderTarget, RenderTarget,
        ShadowLodOrigin, visibility::RenderLayers,
    },
    core_pipeline::tonemapping::{DebandDither, Tonemapping},
    image::ImageSampler,
    prelude::*,
    render::{
        render_resource::{BlendComponent, BlendFactor, BlendOperation, BlendState, TextureFormat},
        renderer::RenderDevice,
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
pub(crate) struct LargestTexture(pub(crate) u32);

impl Default for LargestTexture {
    fn default() -> Self {
        Self(u32::MAX)
    }
}

/// A film's picture: the scene is drawn at `size` times `render_scale`, whatever the window and
/// the Render scale row say, and reduced into `output`.
#[derive(Resource, Clone)]
pub(crate) struct Offscreen {
    pub(crate) size: UVec2,
    pub(crate) render_scale: f32,
    pub(crate) output: Handle<Image>,
}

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

    /// A film's picture, whose logical size is the film's.
    fn of_film(film: &Offscreen) -> Self {
        Self {
            pixels: (film.size.as_vec2() * film.render_scale).round().as_uvec2(),
            window: film.size,
            factor: film.render_scale,
            scale_factor: film.render_scale,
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
pub(crate) struct WantedSize(Option<PictureSize>);

impl WantedSize {
    /// The picture's pixels per window pixel, along each side.
    pub(crate) fn factor(&self) -> f32 {
        self.0.map_or(1.0, |size| size.factor)
    }

    /// The size of a small window's picture at `factor`.
    #[cfg(test)]
    pub(crate) fn scaled_by(factor: f32) -> Self {
        let window = UVec2::new(1280, 720);
        Self(Some(PictureSize {
            pixels: (window.as_vec2() * factor).round().as_uvec2(),
            window,
            factor,
            scale_factor: factor,
        }))
    }
}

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
        .init_resource::<WantedSize>()
        .init_resource::<Picture>()
        .add_systems(
            Startup,
            (
                ask_the_device.run_if(resource_exists::<RenderDevice>),
                register_scale_row
                    .run_if(resource_exists::<GameRows>)
                    .run_if(resource_exists::<HomeText>),
            ),
        )
        .add_systems(
            PostUpdate,
            (
                read_the_scale_row.run_if(resource_exists_and_changed::<Settings>),
                measure_the_window.run_if(not(resource_exists::<Offscreen>)),
                measure_the_film.run_if(resource_exists_and_changed::<Offscreen>),
                make_the_picture,
                aim_the_cameras,
                keep_the_presenter,
                keep_the_film_camera.run_if(resource_exists::<Offscreen>),
            )
                .chain()
                .before(CameraUpdateSystems),
        );
}

pub(crate) fn ask_the_device(device: Res<RenderDevice>, mut largest: ResMut<LargestTexture>) {
    largest.0 = device.limits().max_texture_dimension_2d;
}

/// Public to the crate only so that the antialiasing row can be ordered after this one.
pub(crate) fn register_scale_row(text: Res<HomeText>, mut rows: ResMut<GameRows>) {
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
    scale: Res<RenderScale>,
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
    let size = PictureSize::of(window, *scale, largest.0);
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

fn measure_the_film(film: Res<Offscreen>, mut wanted: ResMut<WantedSize>) {
    let size = PictureSize::of_film(&film);
    info!(
        "Capture picture: {}x{}, frames {}x{}",
        size.pixels.x, size.pixels.y, film.size.x, film.size.y
    );
    wanted.0 = Some(size);
}

/// Makes or drops the image. There is one only above 1x or for a film, and while a 3D camera
/// draws for the window, and a new one only for a new size in pixels.
fn make_the_picture(
    wanted: Res<WantedSize>,
    primary: Query<Entity, With<PrimaryWindow>>,
    cameras: Query<(&RenderTarget, Has<DrawsScaled>), With<Camera3d>>,
    film: Option<Res<Offscreen>>,
    mut picture: ResMut<Picture>,
    mut images: ResMut<Assets<Image>>,
) {
    let primary = primary.single().ok();
    let draws_for_the_window = cameras
        .iter()
        .any(|(target, scaled)| scaled || is_window(target, primary));
    // A film at 1x draws into an image too: the window's size is not the film's.
    let needed = wanted
        .0
        .filter(|size| (film.is_some() || !size.is_native()) && draws_for_the_window);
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

pub(crate) fn new_image(pixels: UVec2) -> Image {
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
                // Bevy 0.20.1 does not find the sun's own camera for its shadow maps and measures
                // visibility ranges from one entity instead: unmarked, that is the presenter, far
                // under the city.
                commands
                    .entity(entity)
                    .insert((DrawsScaled, ShadowLodOrigin));
            }
            None if scaled => {
                *target = RenderTarget::default();
                camera.output_mode = CameraOutputMode::default();
                commands
                    .entity(entity)
                    .remove::<(DrawsScaled, ShadowLodOrigin)>();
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
    // With `Hdr` and under SMAA the UI keeps the pipelines it has at 1x, so none of it is missing
    // for a frame. Not under TAA alone: at 1x the UI goes into 16 bits, here into 8.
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
        Err(_) => set_hdr(&mut commands.spawn((Presenter, picture_camera())), hdr),
    }
    match shown.single_mut() {
        Ok((_, mut node)) if node.image != image.handle => node.image = image.handle.clone(),
        Ok(_) => {}
        Err(_) => {
            commands.spawn((ShownPicture, whole_picture(image.handle.clone())));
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

/// The window and the film both show a UI image after the scene has been drawn. Empty
/// layers reject world meshes before Bevy looks up their ranges and tests their bounds.
fn picture_camera() -> impl Bundle {
    (
        Camera2d,
        RenderLayers::none(),
        Camera {
            order: 1,
            ..default()
        },
        Msaa::Off,
        Tonemapping::None,
        DebandDither::Disabled,
    )
}

/// The picture over the whole target, under all UI, taking no pointer events.
fn whole_picture(image: Handle<Image>) -> impl Bundle {
    (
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

/// The camera that reduces the scene's picture into the film's.
#[derive(Component)]
struct FilmCamera;

/// The one node the film's camera draws.
#[derive(Component)]
struct FilmPicture;

/// Keeps the film's camera and its node once there is a picture to reduce.
fn keep_the_film_camera(
    mut commands: Commands,
    film: Res<Offscreen>,
    picture: Res<Picture>,
    mut shown: Query<&mut ImageNode, With<FilmPicture>>,
) {
    let Some(image) = &picture.0 else {
        return;
    };
    match shown.single_mut() {
        Ok(mut node) if node.image != image.handle => node.image = image.handle.clone(),
        Ok(_) => {}
        Err(_) => {
            let camera = commands
                .spawn((
                    FilmCamera,
                    picture_camera(),
                    RenderTarget::from(film.output.clone()),
                ))
                .id();
            commands.spawn((
                FilmPicture,
                whole_picture(image.handle.clone()),
                UiTargetCamera(camera),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::any::TypeId;

    use bevy::{
        camera::visibility::{VisibilityClass, VisibleEntities, check_visibility_cpu_culling},
        ecs::{schedule::SingleThreadedExecutor, system::RunSystemOnce},
        image::ImageFilterMode,
        light::get_shadow_lod_origin,
        render::{camera::camera_system, texture::ManualTextureViews},
        ui::DefaultUiCamera,
        window::{WindowCreated, WindowResized, WindowResolution, WindowScaleFactorChanged},
    };
    use gt_settings::OpenSettings;

    use super::*;
    use crate::{
        graphics::add_antialiasing_row,
        tests::{Scratch, base_app, logged_by},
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

    type PointOrSpotLight = Or<(With<PointLight>, With<SpotLight>)>;

    /// The entity Bevy takes the shadows' visibility ranges from, by its own rule.
    fn shadow_origin(app: &mut App) -> Option<Entity> {
        fn origin(
            mut cameras: Query<(Entity, &RenderTarget), With<Camera>>,
            mut marked: Query<Entity, With<ShadowLodOrigin>>,
            mut lights: Query<Entity, PointOrSpotLight>,
        ) -> Option<Entity> {
            get_shadow_lod_origin(
                cameras.transmute_lens_filtered(),
                marked.transmute_lens_filtered(),
                lights.transmute_lens_filtered(),
            )
        }
        app.world_mut().run_system_once(origin).unwrap()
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
    fn a_films_picture_keeps_its_own_size_whatever_the_window_and_the_row() {
        for render_scale in [1.0, 2.0] {
            let scratch = Scratch::new("present-film");
            let mut app = present_app(&scratch, "", 1.25);
            let output = app
                .world_mut()
                .resource_mut::<Assets<Image>>()
                .add(new_image(UVec2::new(640, 360)));
            app.insert_resource(Offscreen {
                size: UVec2::new(640, 360),
                render_scale,
                output: output.clone(),
            });
            let scene = scene_camera(&mut app);
            app.update();
            choose(&mut app, RenderScale::Double);
            resize(&mut app, 800, 600);

            let drawn = (Vec2::new(640.0, 360.0) * render_scale).as_uvec2();
            assert_eq!(pixels_of(&app, scene), drawn);
            assert_eq!(view(&app, scene).0, Vec2::new(640.0, 360.0));
            let mut film = app
                .world_mut()
                .query_filtered::<(Entity, &RenderTarget), With<FilmCamera>>();
            let (film, target) = film.single(app.world()).unwrap();
            assert!(matches!(target, RenderTarget::Image(image) if image.handle == output));
            let mut shown = app
                .world_mut()
                .query_filtered::<(&ImageNode, &UiTargetCamera), With<FilmPicture>>();
            let (node, camera) = shown.single(app.world()).unwrap();
            assert_eq!(camera.0, film);
            assert_eq!(node.image, image_target(&app, scene).unwrap().handle);
        }
    }

    #[test]
    fn only_the_scene_camera_collects_world_meshes_for_a_film_and_its_window() {
        let scratch = Scratch::new("present-visibility");
        let mut app = present_app(&scratch, "", 1.0);
        let scene = scene_camera(&mut app);
        let size = UVec2::new(640, 360);
        let output = app
            .world_mut()
            .resource_mut::<Assets<Image>>()
            .add(new_image(size));
        app.insert_resource(Offscreen {
            size,
            render_scale: 2.0,
            output,
        });
        app.update();

        let window = presenter_of(&mut app);
        assert_eq!(ui_camera(&mut app), window);
        let world = app.world_mut();
        let film = world
            .query_filtered::<Entity, With<FilmCamera>>()
            .single(world)
            .unwrap();
        // Without bounds this mesh passes every frustum. The headless app has no mesh hooks.
        let mesh_class = TypeId::of::<Mesh3d>();
        let mut class = VisibilityClass::default();
        class.push(mesh_class);
        let mesh = world
            .spawn((
                Mesh3d::default(),
                class,
                InheritedVisibility::VISIBLE,
                ViewVisibility::default(),
            ))
            .id();
        world.run_system_once(check_visibility_cpu_culling).unwrap();
        let visible = |camera| {
            world
                .get::<VisibleEntities>(camera)
                .unwrap()
                .get(mesh_class)
        };
        assert_eq!(visible(scene), &[mesh]);
        assert!(visible(window).is_empty());
        assert!(visible(film).is_empty());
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
    fn idle_native_frames_do_not_mark_the_picture_or_camera_changed() {
        let scratch = Scratch::new("present-idle");
        let mut app = present_app(&scratch, "", 1.0);
        let scene = scene_camera(&mut app);
        let ticks = |world: &World| {
            let camera = world.entity(scene);
            [
                world.resource_ref::<WantedSize>().last_changed(),
                world.resource_ref::<Picture>().last_changed(),
                camera.get_ref::<Camera>().unwrap().last_changed(),
                camera.get_ref::<Projection>().unwrap().last_changed(),
                camera.get_ref::<RenderTarget>().unwrap().last_changed(),
            ]
        };
        app.update();
        let settled = ticks(app.world());
        app.update();
        assert_eq!(ticks(app.world()), settled);
        choose(&mut app, RenderScale::Double);
        assert_ne!(ticks(app.world()), settled);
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
    fn above_1x_the_shadow_origin_is_the_citys_camera() {
        for scale in [RenderScale::OneAndAHalf, RenderScale::Double] {
            let scratch = Scratch::new("present-shadow-scaled");
            let mut app = present_app(&scratch, "", 1.0);
            let scene = scene_camera(&mut app);
            // The first frame takes the saved scale, so the choice comes after it.
            app.update();
            choose(&mut app, scale);

            assert!(image_target(&app, scene).is_some(), "{scale:?}");
            assert_eq!(shadow_origin(&mut app), Some(scene), "{scale:?}");
        }
    }

    #[test]
    fn in_a_film_the_shadow_origin_is_the_citys_camera() {
        for render_scale in [1.0, 2.0] {
            let scratch = Scratch::new("present-shadow-film");
            let mut app = present_app(&scratch, "", 1.0);
            let output = app
                .world_mut()
                .resource_mut::<Assets<Image>>()
                .add(new_image(UVec2::new(640, 360)));
            app.insert_resource(Offscreen {
                size: UVec2::new(640, 360),
                render_scale,
                output,
            });
            let scene = scene_camera(&mut app);
            app.update();

            assert!(image_target(&app, scene).is_some(), "{render_scale}x");
            assert_eq!(shadow_origin(&mut app), Some(scene), "{render_scale}x");
        }
    }

    #[test]
    fn at_1x_in_the_window_the_shadow_origin_is_the_citys_camera_unmarked() {
        let scratch = Scratch::new("present-shadow-native");
        let mut app = present_app(&scratch, "", 1.0);
        let scene = scene_camera(&mut app);
        app.update();

        assert_eq!(shadow_origin(&mut app), Some(scene));
        assert_eq!(count::<ShadowLodOrigin>(&mut app), 0);
    }

    #[test]
    fn every_change_of_scale_keeps_the_shadow_origin_on_the_citys_camera() {
        let scratch = Scratch::new("present-shadow-changes");
        let mut app = present_app(&scratch, "", 1.0);
        let scene = scene_camera(&mut app);

        for (scale, markers) in [
            (RenderScale::Native, 0),
            (RenderScale::Double, 1),
            (RenderScale::OneAndAHalf, 1),
            (RenderScale::Native, 0),
        ] {
            choose(&mut app, scale);

            assert_eq!(shadow_origin(&mut app), Some(scene), "{scale:?}");
            assert_eq!(count::<ShadowLodOrigin>(&mut app), markers, "{scale:?}");
        }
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
    fn a_bad_scale_or_a_texture_limit_warns_once_despite_repeated_reads() {
        for (scale, warning) in [
            ("4", "unknown Render scale value"),
            ("2", "does not fit a 1280 pixel texture"),
        ] {
            let scratch = Scratch::new("present-warnings");
            let settings = format!("game.gfx_scale = {scale}\n");
            let mut app = present_app(&scratch, &settings, 1.0);
            app.insert_resource(LargestTexture(1280));
            // Capture the scheduled systems' warnings on this test's thread.
            app.edit_schedule(PostUpdate, |schedule| {
                schedule.set_executor(SingleThreadedExecutor::new());
            });
            let log = logged_by(&scratch, || {
                app.update();
                for _ in 0..2 {
                    app.world_mut().resource_mut::<Settings>().set_changed();
                    app.update();
                }
            });
            assert_eq!(log.matches(warning).count(), 1, "{log}");
        }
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

    /// The antialiasing row is registered by `graphics`; its place on the tab is set against this
    /// module's row, so it is proven here.
    #[test]
    fn the_antialiasing_row_is_under_render_scale_and_apply_stores_taa() {
        let scratch = Scratch::new("present-antialiasing-row");
        let mut app = present_app(&scratch, "", 1.0);
        add_antialiasing_row(&mut app);
        add_ui_theme(&mut app);
        app.insert_resource(HomeText::builtin().expect("the home text"));
        app.update();
        open_graphics_tab(&mut app);
        assert!(shows(&mut app, "Antialiasing"));
        assert!(shows(&mut app, "SMAA"), "the default is shown");

        // Past Render scale, one step round to TAA, down to Apply.
        for key in [
            KeyCode::ArrowDown,
            KeyCode::ArrowDown,
            KeyCode::ArrowRight,
            KeyCode::ArrowDown,
            KeyCode::Enter,
        ] {
            ui_tap(&mut app, key);
        }

        let saved = std::fs::read_to_string(scratch.0.join("settings.txt")).unwrap();
        assert!(saved.lines().any(|line| line == "game.gfx_aa = taa"));
        assert!(
            !saved.lines().any(|line| line.starts_with("game.gfx_scale")),
            "Render scale stays as it was"
        );
    }
}
