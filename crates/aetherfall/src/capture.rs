//! Movie capture (`--capture SHOT.ron --capture-out FOLDER`): the game films one
//! still pose, frame by frame, on its own clock, and quits.
//!
//! Virtual time stands while the scene loads. Once the loading cover is gone, the
//! gardens stand if they are wanted, at Home the camera's height map stands or has been given up,
//! and no pipeline waits, the frame count goes back to 0 and every update takes one
//! frame's time, however long it takes to draw. The warm-up frames are drawn and
//! not written, then exactly the shot's frames are.

mod clock;
mod shot;
mod writer;

use std::{
    borrow::Cow,
    fmt, fs,
    io::{self, Write},
    num::NonZeroUsize,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use bevy::{
    anti_alias::taa::TemporalAntiAliasing,
    app::OnAppExitSystems,
    diagnostic::FrameCount,
    ecs::{message::MessageUpdateSystems, system::SystemParam},
    input::{
        keyboard::KeyboardInput,
        mouse::{MouseButtonInput, MouseMotion, MouseWheel},
    },
    picking::PickingSystems,
    prelude::*,
    render::{
        render_resource::TextureFormat,
        view::screenshot::{Screenshot, ScreenshotCaptured},
    },
    time::{TimeSystems, TimeUpdateStrategy},
    window::{CursorMoved, PrimaryWindow, WindowEvent},
};
use gt_camera::{OrbitCamera, OrbitCameraAdjust, OrbitCameraPlace, OrbitView};
use gt_gpu::{DEFAULT_LADDER, PipelineBacklog, QualityPin};

use crate::{
    AppState,
    args::{CaptureRequest, Flags},
    camera::HomeEye,
    home::{CityWait, cover_map::CoverMap, driver::check_film_save},
    present::{self, LargestTexture, Offscreen},
    scene::{Cover, HomeCover},
};

pub use shot::ShotError;
pub(crate) use shot::{Pose, Shot};
pub use writer::WriteError;
pub(crate) use writer::{Frame, encode as encode_png, write_whole};
use writer::{FrameSink, PngFolder, Writer, frame_name};

const SHOT_COPY: &str = "shot.ron";
const REPORT: &str = "capture.txt";
/// The commit this program is built from, from `build.rs`: `unknown` for a copy without Git.
pub(crate) const REVISION: Option<&str> = option_env!("AETHERFALL_REVISION");
/// Updates in a row with nothing left to load before the clock starts.
const READY_UPDATES: u32 = 3;
const LOAD_TIMEOUT: Duration = Duration::from_secs(300);
/// The longest wait for a picture that was asked for.
const PICTURE_TIMEOUT: Duration = Duration::from_secs(60);
const WRITER_THREADS: NonZeroUsize = NonZeroUsize::new(4).expect("four is not zero");
/// Frames that wait for a writer thread before the game has to.
const QUEUED_FRAMES: usize = 8;
/// Loading counts its frames from here. The renderer stamps every mesh with the frame of its last
/// change and takes a mesh as moving when the stamp is the current count, so a loading frame must
/// never have the number of a film frame.
const LOADING_FRAMES_FROM: u32 = 1 << 31;
/// What the screenshot of the film's image must be.
const READ_FORMAT: TextureFormat = TextureFormat::Rgba8UnormSrgb;

/// Why a film was refused or stopped.
#[derive(Debug, PartialEq)]
pub enum CaptureError {
    Shot(ShotError),
    Save(String),
    Folder {
        folder: PathBuf,
        reason: String,
    },
    FolderNotEmpty(PathBuf),
    DiskTooSmall {
        folder: PathBuf,
        free: u64,
        needed: u64,
    },
    PictureTooLarge {
        drawn: UVec2,
        largest: u32,
    },
    Write(WriteError),
    UnreadablePicture(String),
    LoadTimeout {
        waiting_for: Cow<'static, str>,
    },
    CityFailed,
    SceneLost,
    PictureLost,
    Interrupted,
}

impl fmt::Display for CaptureError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Shot(error) => write!(formatter, "{error}"),
            Self::Save(reason) => formatter.write_str(reason),
            Self::Folder { folder, reason } => {
                write!(formatter, "capture folder {}: {reason}", folder.display())
            }
            Self::FolderNotEmpty(folder) => {
                write!(
                    formatter,
                    "capture folder {} is not empty",
                    folder.display()
                )
            }
            Self::DiskTooSmall {
                folder,
                free,
                needed,
            } => write!(
                formatter,
                "capture folder {}: {free} bytes are free and the raw film takes {needed} bytes",
                folder.display()
            ),
            Self::PictureTooLarge { drawn, largest } => write!(
                formatter,
                "shot field render_scale: a {}x{} picture does not fit a {largest} pixel texture",
                drawn.x, drawn.y
            ),
            Self::Write(error) => write!(formatter, "could not write {error}"),
            Self::UnreadablePicture(what) => write!(formatter, "unreadable picture: {what}"),
            Self::LoadTimeout { waiting_for } => write!(
                formatter,
                "the scene did not finish loading in {} s, waiting for {waiting_for}",
                LOAD_TIMEOUT.as_secs()
            ),
            Self::CityFailed => formatter.write_str("the city cannot be shown, see the game's log"),
            Self::SceneLost => formatter.write_str("the scene was lost during the film"),
            Self::PictureLost => write!(
                formatter,
                "no picture came back for {} s",
                PICTURE_TIMEOUT.as_secs()
            ),
            Self::Interrupted => formatter.write_str("interrupted"),
        }
    }
}

impl std::error::Error for CaptureError {}

impl From<ShotError> for CaptureError {
    fn from(error: ShotError) -> Self {
        Self::Shot(error)
    }
}

impl From<WriteError> for CaptureError {
    fn from(error: WriteError) -> Self {
        Self::Write(error)
    }
}

/// How full the disk of a folder is.
trait Disk {
    fn free_bytes(&self, folder: &Path) -> io::Result<u64>;
}

struct SystemDisk;

impl Disk for SystemDisk {
    #[cfg(unix)]
    fn free_bytes(&self, folder: &Path) -> io::Result<u64> {
        let disk = rustix::fs::statvfs(folder)?;
        Ok(disk.f_bavail.saturating_mul(disk.f_frsize))
    }

    #[cfg(not(unix))]
    fn free_bytes(&self, _: &Path) -> io::Result<u64> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "the free space of a disk is read on Unix only",
        ))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    /// The scene loads and virtual time stands.
    Loading {
        ready_updates: u32,
    },
    /// The clock runs; `frame` counts from 0, the warm-up included.
    Rolling {
        frame: u32,
    },
    Over,
}

/// The film a run makes and how far it is.
#[derive(Resource)]
pub struct Film {
    shot: Shot,
    folder: PathBuf,
    writer: Option<Writer>,
    phase: Phase,
    /// The height the scene gave the focus of its camera, before the pose took it.
    scene_height_m: Option<f32>,
    /// Pictures handed to the writer.
    taken: u32,
    /// When the film last got on.
    since: Instant,
}

/// Reads the shot and claims the folder of the film `flags` ask for, before a window opens.
///
/// # Errors
/// When the shot, the save, the folder or its disk will not do.
pub fn prepare(flags: &Flags) -> Result<Option<Film>, CaptureError> {
    let Some(request) = &flags.capture else {
        return Ok(None);
    };
    Film::prepare(flags, request, &SystemDisk).map(Some)
}

impl Film {
    fn prepare(
        flags: &Flags,
        request: &CaptureRequest,
        disk: &dyn Disk,
    ) -> Result<Self, CaptureError> {
        let shot = Shot::read(&request.shot)?;
        check_film_save(flags).map_err(CaptureError::Save)?;
        claim_folder(&request.out, shot.raw_bytes(), disk)?;
        copy_shot(&request.shot, &request.out)?;
        write_report(&request.out, &shot, "unfinished")?;
        let sink = PngFolder(request.out.clone());
        Self::new(shot, request.out.clone(), sink)
    }

    fn new(shot: Shot, folder: PathBuf, sink: impl FrameSink) -> Result<Self, CaptureError> {
        let writer = Writer::start(sink, WRITER_THREADS, QUEUED_FRAMES).map_err(|error| {
            CaptureError::Folder {
                folder: folder.clone(),
                reason: format!("no writer thread: {error}"),
            }
        })?;
        Ok(Self {
            shot,
            folder,
            writer: Some(writer),
            phase: Phase::Loading { ready_updates: 0 },
            scene_height_m: None,
            taken: 0,
            since: Instant::now(),
        })
    }

    /// The number in the film of the picture to ask for at this update.
    fn wanted_picture(&self) -> Option<u32> {
        let Phase::Rolling { frame } = self.phase else {
            return None;
        };
        frame
            .checked_sub(self.shot.warm_up_frames)
            .filter(|number| *number < self.shot.frames)
    }

    fn writer_failure(&self) -> Option<CaptureError> {
        let failure = self.writer.as_ref().and_then(Writer::failure);
        failure.map(CaptureError::Write)
    }

    fn submit(&mut self, number: u32, picture: &Image) -> Result<(), CaptureError> {
        let frame = Frame {
            number,
            size: self.shot.size,
            rgb: rgb_of(picture, self.shot.size)?,
        };
        if let Some(writer) = &self.writer {
            writer.submit(frame)?;
        }
        Ok(())
    }

    /// Hands a picture to the writer, and ends the run after the last one.
    fn take(&mut self, number: u32, picture: &Image) -> Option<AppExit> {
        if self.phase == Phase::Over {
            return None;
        }
        self.since = Instant::now();
        if let Err(error) = self.submit(number, picture) {
            return self.end(Some(error));
        }
        self.taken += 1;
        if self.taken < self.shot.frames {
            return None;
        }
        self.end(None)
    }

    /// Ends the run once: waits for the queued frames and records the result. It
    /// gives the exit of the app, or nothing if the run had already ended.
    fn end(&mut self, cause: Option<CaptureError>) -> Option<AppExit> {
        let written = self.writer.take()?.finish();
        self.phase = Phase::Over;
        let failure = cause.or(written.failure.map(CaptureError::Write));
        let result = result_line(written.frames, failure.as_ref());
        let recorded = write_report(&self.folder, &self.shot, &result);
        if let Err(error) = &recorded {
            error!("Capture: {error}");
        }
        if failure.is_none() && recorded.is_ok() {
            info!("Capture: {result}, in {}", self.folder.display());
            return Some(AppExit::Success);
        }
        error!("Capture: {result}, in {}", self.folder.display());
        Some(AppExit::error())
    }
}

fn result_line(whole_frames: u32, failure: Option<&CaptureError>) -> String {
    let Some(failure) = failure else {
        return format!("finished, {whole_frames} frames");
    };
    match whole_frames.checked_sub(1) {
        Some(last) => format!("stopped: {failure}; last good frame {}", frame_name(last)),
        None => format!("stopped: {failure}; no frame is whole"),
    }
}

/// Makes the folder if need be, and takes it only when it is empty and its disk
/// can hold the raw film.
fn claim_folder(folder: &Path, needed: u64, disk: &dyn Disk) -> Result<(), CaptureError> {
    let refused = |error: io::Error| CaptureError::Folder {
        folder: folder.to_owned(),
        reason: error.to_string(),
    };
    fs::create_dir_all(folder).map_err(refused)?;
    if fs::read_dir(folder).map_err(refused)?.next().is_some() {
        return Err(CaptureError::FolderNotEmpty(folder.to_owned()));
    }
    let free = disk.free_bytes(folder).map_err(refused)?;
    if free < needed {
        return Err(CaptureError::DiskTooSmall {
            folder: folder.to_owned(),
            free,
            needed,
        });
    }
    Ok(())
}

fn copy_shot(shot_file: &Path, folder: &Path) -> Result<(), CaptureError> {
    let text = fs::read(shot_file).map_err(|error| ShotError::Unreadable {
        path: shot_file.to_owned(),
        reason: error.to_string(),
    })?;
    write_whole(&folder.join(SHOT_COPY), |file| file.write_all(&text))?;
    Ok(())
}

fn write_report(folder: &Path, shot: &Shot, result: &str) -> Result<(), CaptureError> {
    let report = format!(
        "revision = {}\nsize = {}x{}\nfps = {}\nframes = {}\nresult = {result}\n",
        REVISION.unwrap_or("unknown"),
        shot.size.x,
        shot.size.y,
        shot.fps,
        shot.frames,
    );
    write_whole(&folder.join(REPORT), |file| {
        file.write_all(report.as_bytes())
    })?;
    Ok(())
}

/// The picture's pixels without their alpha.
fn rgb_of(picture: &Image, size: UVec2) -> Result<Vec<u8>, CaptureError> {
    let format = picture.texture_descriptor.format;
    let pixels = picture
        .data
        .as_deref()
        .filter(|_| picture.size() == size && format == READ_FORMAT)
        .ok_or_else(|| {
            CaptureError::UnreadablePicture(format!(
                "{}x{} {format:?} where {}x{} {READ_FORMAT:?} was asked for",
                picture.width(),
                picture.height(),
                size.x,
                size.y
            ))
        })?;
    let (pixels, _) = pixels.as_chunks::<4>();
    Ok(pixels
        .iter()
        .flat_map(|&[red, green, blue, _]| [red, green, blue])
        .collect())
}

/// Adds the capture run, when `main` prepared one. A game that then fails to
/// start still ends the run, by its loading time or by the window being closed.
pub(crate) fn add_capture(app: &mut App) {
    if !app.world().contains_resource::<Film>() {
        return;
    }
    pin_the_quality(app);
    app.add_systems(Startup, open_the_studio.after(present::ask_the_device))
        .add_systems(
            First,
            read_the_city
                .pipe(turn_the_clock)
                .after(CityWait::checked())
                .before(TimeSystems),
        )
        .add_systems(
            First,
            discard_input
                .after(MessageUpdateSystems)
                .before(PickingSystems::Input),
        )
        .add_systems(
            PostUpdate,
            hold_the_pose
                .after(OrbitCameraAdjust)
                .before(OrbitCameraPlace),
        )
        .add_systems(
            Last,
            (request_picture, end_on_exit.in_set(OnAppExitSystems)),
        );
}

/// The frame time governor would change the look in the middle of a film. The highest level stands
/// at the ceiling of the player's own Graphics rows.
fn pin_the_quality(app: &mut App) {
    if let Some(mut pin) = app.world_mut().get_resource_mut::<QualityPin>() {
        pin.0.get_or_insert(DEFAULT_LADDER.len() - 1);
    }
}

fn open_the_studio(
    mut commands: Commands,
    mut film: ResMut<Film>,
    mut time: ResMut<Time<Virtual>>,
    mut frames: ResMut<FrameCount>,
    largest: Option<Res<LargestTexture>>,
    mut images: ResMut<Assets<Image>>,
    mut exits: MessageWriter<AppExit>,
) {
    time.pause();
    frames.0 = LOADING_FRAMES_FROM;
    let drawn = film.shot.drawn_size();
    if let Some(largest) = largest
        && drawn.max_element() > largest.0
    {
        let too_large = CaptureError::PictureTooLarge {
            drawn,
            largest: largest.0,
        };
        if let Some(exit) = film.end(Some(too_large)) {
            exits.write(exit);
        }
        return;
    }
    commands.insert_resource(Offscreen {
        size: film.shot.size,
        render_scale: film.shot.render_scale,
        output: images.add(present::new_image(film.shot.size)),
    });
}

/// The loading cover of the battle or of Home.
type AnyCover = Or<(With<Cover>, With<HomeCover>)>;

/// What a film has to know of the city.
#[derive(Clone, Copy, Debug)]
struct CityState {
    ready: bool,
    failed: bool,
    /// The gardens are wanted and do not stand yet.
    lacks_gardens: bool,
}

fn read_the_city(city: CityWait) -> CityState {
    CityState {
        ready: !city.awaited(),
        failed: city.has_failed(),
        lacks_gardens: city.first_picture_held(),
    }
}

/// The scene that is filmed: whether it stands, and what its loading still waits for.
#[derive(SystemParam)]
struct Scene<'w, 's> {
    state: Res<'w, State<AppState>>,
    covers: Query<'w, 's, Option<&'static Cover>, AnyCover>,
    backlog: Option<Res<'w, PipelineBacklog>>,
    cameras: Query<'w, 's, &'static OrbitCamera>,
    height_map: Option<Res<'w, CoverMap>>,
}

impl Scene<'_, '_> {
    /// The camera of a scene that stands, or what is missing.
    fn standing(&self, city: CityState) -> Result<&OrbitCamera, &'static str> {
        if !matches!(self.state.get(), AppState::Home | AppState::Match) {
            return Err("Home or a battle to open");
        }
        if !city.ready {
            return Err("the city");
        }
        self.cameras.single().map_err(|_| "the scene's one camera")
    }

    /// The camera of a scene with nothing left to load, or what it waits for.
    fn loaded(&self, city: CityState) -> Result<&OrbitCamera, Cow<'static, str>> {
        let camera = self.standing(city)?;
        // A battle has no gardens to wait for.
        if city.lacks_gardens && *self.state.get() == AppState::Home {
            return Err("the gardens".into());
        }
        // The eye's height must not change while the film runs.
        let unsettled = self.height_map.as_ref().is_some_and(|map| !map.settled());
        if unsettled && *self.state.get() == AppState::Home {
            return Err("the camera's height map".into());
        }
        if let Some(cover) = self.covers.iter().next() {
            return Err(cover_to_go(cover.map_or(&[], Cover::missing)));
        }
        if self
            .backlog
            .as_ref()
            .is_some_and(|backlog| backlog.pending() > 0)
        {
            return Err("shaders to compile".into());
        }
        Ok(camera)
    }
}

/// Names what the loading cover itself still waits for, as far as it knows.
fn cover_to_go(missing: &[&str]) -> Cow<'static, str> {
    if missing.is_empty() {
        return "the loading cover to go".into();
    }
    format!("the loading cover to go: {}", missing.join(", ")).into()
}

/// What starts again when the film's clock does.
#[derive(SystemParam)]
struct Start<'w, 's> {
    time: ResMut<'w, Time<Virtual>>,
    frames: ResMut<'w, FrameCount>,
    histories: Query<'w, 's, &'static mut TemporalAntiAliasing>,
    eyes: Query<'w, 's, &'static mut HomeEye>,
}

impl Start<'_, '_> {
    /// The TAA jitter follows the frame count, its history is of the loading, and so is the height
    /// the Home eye has risen to.
    fn at_frame_zero(&mut self) {
        self.frames.0 = 0;
        self.time.unpause();
        for mut history in &mut self.histories {
            history.reset = true;
        }
        for mut eye in &mut self.eyes {
            *eye = HomeEye::default();
        }
    }
}

/// Sets the time this update takes, before the time systems read it.
fn turn_the_clock(
    In(city): In<CityState>,
    mut film: ResMut<Film>,
    scene: Scene,
    mut start: Start,
    mut strategy: ResMut<TimeUpdateStrategy>,
    mut exits: MessageWriter<AppExit>,
) {
    let phase = film.phase;
    let stopped = match phase {
        Phase::Loading { .. } if city.failed => Some(CaptureError::CityFailed),
        Phase::Loading { ready_updates } => {
            let started = film.wait_for(scene.loaded(city), ready_updates);
            if let Ok(true) = started {
                start.at_frame_zero();
                *strategy = TimeUpdateStrategy::ManualDuration(film.shot.clock().step_to(0));
            }
            started.err()
        }
        Phase::Rolling { frame } => {
            let frame = frame.saturating_add(1);
            *strategy = TimeUpdateStrategy::ManualDuration(film.shot.clock().step_to(frame));
            let stands = scene.standing(city).is_ok();
            film.roll_to(frame, stands).err()
        }
        Phase::Over => None,
    };
    if let Some(exit) = stopped.and_then(|error| film.end(Some(error))) {
        exits.write(exit);
    }
}

impl Film {
    /// Counts an update of loading; `loaded` is the camera of a scene that is ready, or what the
    /// scene waits for.
    /// True when the clock starts with this update.
    fn wait_for(
        &mut self,
        loaded: Result<&OrbitCamera, Cow<'static, str>>,
        ready_updates: u32,
    ) -> Result<bool, CaptureError> {
        if self.since.elapsed() > LOAD_TIMEOUT {
            let waiting_for = loaded.err().unwrap_or("a few quiet frames".into());
            return Err(CaptureError::LoadTimeout { waiting_for });
        }
        let ready_updates = loaded.as_ref().map_or(0, |_| ready_updates + 1);
        let camera = loaded.ok().filter(|_| ready_updates >= READY_UPDATES);
        let Some((camera, scene_height_m)) = camera.zip(self.scene_height_m) else {
            self.phase = Phase::Loading { ready_updates };
            return Ok(false);
        };
        // The camera has stood on the pose while loading, so its limits are the pose's.
        self.shot.pose.check_within(&camera.0, scene_height_m)?;
        self.phase = Phase::Rolling { frame: 0 };
        self.since = Instant::now();
        Ok(true)
    }

    fn roll_to(&mut self, frame: u32, scene_stands: bool) -> Result<(), CaptureError> {
        self.phase = Phase::Rolling { frame };
        if !scene_stands {
            return Err(CaptureError::SceneLost);
        }
        // No picture is due during the warm-up.
        if frame <= self.shot.warm_up_frames {
            self.since = Instant::now();
        }
        if self.since.elapsed() > PICTURE_TIMEOUT {
            return Err(CaptureError::PictureLost);
        }
        self.writer_failure().map_or(Ok(()), Err)
    }
}

fn discard<M: Message>(messages: Option<ResMut<Messages<M>>>) {
    if let Some(mut messages) = messages {
        messages.clear();
    }
}

/// What a mouse or a finger can do to a window.
#[derive(SystemParam)]
struct Pointer<'w, 's> {
    buttons: Option<ResMut<'w, Messages<MouseButtonInput>>>,
    wheel: Option<ResMut<'w, Messages<MouseWheel>>>,
    motion: Option<ResMut<'w, Messages<MouseMotion>>>,
    moved: Option<ResMut<'w, Messages<CursorMoved>>>,
    events: Option<ResMut<'w, Messages<WindowEvent>>>,
    windows: Query<'w, 's, &'static mut Window>,
}

impl Pointer<'_, '_> {
    /// Nothing is clicked and nothing is under the pointer.
    fn take_away(mut self) {
        discard(self.buttons);
        discard(self.wheel);
        discard(self.motion);
        discard(self.moved);
        discard(self.events);
        for mut window in &mut self.windows {
            if window.cursor_position().is_some() {
                window.set_physical_cursor_position(None);
            }
        }
    }
}

/// Keys, buttons and the pointer never reach a film; F12 stops it.
fn discard_input(
    mut film: ResMut<Film>,
    mut keys: ResMut<Messages<KeyboardInput>>,
    pointer: Pointer,
    mut exits: MessageWriter<AppExit>,
) {
    let quit = keys
        .drain()
        .any(|key| key.key_code == KeyCode::F12 && key.state.is_pressed());
    pointer.take_away();
    if quit && let Some(exit) = film.end(Some(CaptureError::Interrupted)) {
        exits.write(exit);
    }
}

/// The shot's one pose, whatever the game's own camera systems did this update.
fn hold_the_pose(mut film: ResMut<Film>, mut cameras: Query<(&mut OrbitCamera, &mut OrbitView)>) {
    for (mut camera, mut view) in &mut cameras {
        if camera.is_added() {
            film.scene_height_m = Some(camera.0.focus[1]);
        }
        film.shot.pose.hold(&mut camera.0);
        view.snap();
    }
}

/// The number in the film of a picture that was asked for.
#[derive(Component, Clone, Copy)]
struct PictureNumber(u32);

fn request_picture(mut commands: Commands, film: Res<Film>, offscreen: Option<Res<Offscreen>>) {
    let (Some(number), Some(offscreen)) = (film.wanted_picture(), offscreen) else {
        return;
    };
    commands
        .spawn((
            Screenshot::image(offscreen.output.clone()),
            PictureNumber(number),
        ))
        .observe(take_picture);
}

fn take_picture(
    captured: On<ScreenshotCaptured>,
    numbers: Query<&PictureNumber>,
    mut film: ResMut<Film>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    mut exits: MessageWriter<AppExit>,
) {
    let Ok(&PictureNumber(number)) = numbers.get(captured.entity) else {
        return;
    };
    if let Some(exit) = film.take(number, &captured.image) {
        exits.write(exit);
    }
    for mut window in &mut windows {
        window.title = format!("Aetherfall: capture {}/{}", film.taken, film.shot.frames);
    }
}

/// A closed window, or any other quit, stops the film as cleanly as its end does.
fn end_on_exit(mut film: ResMut<Film>, mut exits: ResMut<Messages<AppExit>>) {
    if exits.is_empty() {
        return;
    }
    if let Some(exit) = film.end(Some(CaptureError::Interrupted)) {
        exits.write(exit);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::mpsc::channel;

    use bevy::{
        asset::RenderAssetUsages,
        ecs::system::RunSystemOnce,
        input::{ButtonState, keyboard::Key},
        render::render_resource::{Extent3d, TextureDimension},
    };
    use gt_camera::Orbit;

    use super::*;
    use crate::{
        args,
        tests::{Scratch, base_app},
    };

    struct FreeBytes(u64);

    impl Disk for FreeBytes {
        fn free_bytes(&self, _: &Path) -> io::Result<u64> {
            Ok(self.0)
        }
    }

    const RAW_BYTES: u64 = 64 * 36 * 3 * 2;

    /// The flags of a Rock City film of the small shot, its folder in `scratch`.
    fn film_flags(scratch: &Scratch) -> Flags {
        let shot_file = scratch.0.join("small.ron");
        fs::write(&shot_file, shot::tests::SHOT).unwrap();
        let argv = [
            "aetherfall".to_owned(),
            "--rock-city".to_owned(),
            "--capture".to_owned(),
            shot_file.display().to_string(),
            "--capture-out".to_owned(),
            scratch.0.join("film").display().to_string(),
        ];
        args::parse(&argv).unwrap()
    }

    fn prepared(flags: &Flags, free: u64) -> Result<Film, CaptureError> {
        let request = flags.capture.as_ref().unwrap();
        Film::prepare(flags, request, &FreeBytes(free))
    }

    fn report(scratch: &Scratch) -> String {
        fs::read_to_string(scratch.0.join("film").join(REPORT)).unwrap()
    }

    #[test]
    fn a_fresh_folder_holds_the_shot_and_an_unfinished_report() {
        let scratch = Scratch::new("capture-fresh");
        let film = prepared(&film_flags(&scratch), RAW_BYTES).unwrap();
        let copy = fs::read_to_string(film.folder.join(SHOT_COPY)).unwrap();
        assert_eq!(copy, shot::tests::SHOT);
        let report = report(&scratch);
        for line in [
            "size = 64x36",
            "fps = 60",
            "frames = 2",
            "result = unfinished",
        ] {
            assert!(report.contains(line), "{report}");
        }
    }

    #[test]
    fn a_folder_that_is_not_empty_is_refused_and_left_as_it_is() {
        let scratch = Scratch::new("capture-not-empty");
        let folder = scratch.0.join("film");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("frame_000000.png"), "an older film").unwrap();
        let error = prepared(&film_flags(&scratch), u64::MAX).err().unwrap();
        assert_eq!(error, CaptureError::FolderNotEmpty(folder.clone()));
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
    }

    #[test]
    fn a_disk_smaller_than_the_raw_film_is_refused_with_both_numbers() {
        let scratch = Scratch::new("capture-disk");
        let error = prepared(&film_flags(&scratch), RAW_BYTES - 1)
            .err()
            .unwrap();
        let line = error.to_string();
        assert!(line.contains(&(RAW_BYTES - 1).to_string()), "{line}");
        assert!(line.contains(&RAW_BYTES.to_string()), "{line}");
    }

    /// The height the studio's scene gives its camera: not the shot's own.
    const SCENE_HEIGHT_M: f32 = 100.0;

    /// A headless app on Home with `film` and a Table camera, under a cover.
    fn studio(scratch: &Scratch, film: Film) -> (App, Entity) {
        let mut app = base_app(scratch, &[]);
        app.insert_resource(film);
        add_capture(&mut app);
        app.insert_state(AppState::Home);
        app.world_mut().spawn((
            OrbitCamera(Orbit {
                focus: [0.0, SCENE_HEIGHT_M, 0.0],
                min_distance: 40.0,
                max_distance: 2400.0,
                min_pitch: 12_f32.to_radians(),
                max_pitch: 86_f32.to_radians(),
                ..Orbit::default()
            }),
            Transform::default(),
        ));
        let cover = app.world_mut().spawn(HomeCover).id();
        (app, cover)
    }

    pub(crate) fn png_film(scratch: &Scratch) -> Film {
        prepared(&film_flags(scratch), u64::MAX).unwrap()
    }

    /// The pictures asked for so far, in the order of their numbers.
    fn asked(app: &mut App) -> Vec<(u32, Entity)> {
        let mut pictures = app.world_mut().query::<(&PictureNumber, Entity)>();
        let mut asked: Vec<_> = pictures
            .iter(app.world())
            .map(|(number, entity)| (number.0, entity))
            .collect();
        asked.sort();
        asked
    }

    fn numbers(app: &mut App) -> Vec<u32> {
        asked(app).into_iter().map(|(number, _)| number).collect()
    }

    fn deliver(app: &mut App, entity: Entity) {
        deliver_in(app, entity, [1, 2, 3, 255]);
    }

    fn deliver_in(app: &mut App, entity: Entity, colour: [u8; 4]) {
        let size = Extent3d {
            width: 64,
            height: 36,
            depth_or_array_layers: 1,
        };
        let image = Image::new_fill(
            size,
            TextureDimension::D2,
            &colour,
            READ_FORMAT,
            RenderAssetUsages::MAIN_WORLD,
        );
        app.world_mut()
            .trigger(ScreenshotCaptured { entity, image });
        app.world_mut().flush();
    }

    fn virtual_elapsed(app: &App) -> Duration {
        app.world().resource::<Time<Virtual>>().elapsed()
    }

    fn updates(app: &mut App, count: u32) {
        for _ in 0..count {
            app.update();
        }
    }

    /// Ends the loading and runs up to the update that asks for the first picture.
    fn roll_to_the_first_picture(app: &mut App, cover: Entity) {
        app.world_mut().despawn(cover);
        updates(app, READY_UPDATES + 3);
    }

    #[test]
    fn the_clock_starts_after_loading_and_the_first_picture_follows_the_warm_up() {
        let scratch = Scratch::new("capture-order");
        let film = png_film(&scratch);
        let clock = film.shot.clock();
        let (mut app, cover) = studio(&scratch, film);

        updates(&mut app, 6);
        assert_eq!(
            virtual_elapsed(&app),
            Duration::ZERO,
            "stands while loading"
        );
        assert_eq!(numbers(&mut app), Vec::<u32>::new());
        let loading_frame = app.world().resource::<FrameCount>().0;
        assert!(loading_frame >= LOADING_FRAMES_FROM, "{loading_frame}");

        app.world_mut().despawn(cover);
        updates(&mut app, READY_UPDATES);
        assert_eq!(
            app.world().resource::<Film>().phase,
            Phase::Rolling { frame: 0 }
        );
        assert_eq!(app.world().resource::<FrameCount>().0, 1, "counted from 0");
        assert_eq!(virtual_elapsed(&app), Duration::ZERO);

        updates(&mut app, 2);
        assert_eq!(numbers(&mut app), Vec::<u32>::new(), "warm-up");
        app.update();
        assert_eq!(numbers(&mut app), [0]);
        assert_eq!(virtual_elapsed(&app), clock.at(3));
        app.update();
        assert_eq!(numbers(&mut app), [0, 1]);
        assert_eq!(virtual_elapsed(&app), clock.at(4));
        app.update();
        assert_eq!(numbers(&mut app), [0, 1], "exactly the shot's frames");

        for (_, picture) in asked(&mut app) {
            deliver(&mut app, picture);
        }
        app.update();
        assert_eq!(app.should_exit(), Some(AppExit::Success));
        for name in ["frame_000000.png", "frame_000001.png"] {
            assert!(scratch.0.join("film").join(name).is_file(), "{name}");
        }
        assert!(report(&scratch).contains("result = finished, 2 frames"));
    }

    #[test]
    fn a_scene_that_never_finishes_loading_ends_the_run_at_the_limit() {
        let scratch = Scratch::new("capture-load-limit");
        let (mut app, _) = studio(&scratch, png_film(&scratch));
        app.update();
        assert_eq!(app.should_exit(), None);

        let past_the_limit = LOAD_TIMEOUT + Duration::from_secs(1);
        app.world_mut().resource_mut::<Film>().since =
            Instant::now().checked_sub(past_the_limit).unwrap();
        app.update();

        assert!(app.should_exit().is_some_and(|exit| exit.is_error()));
        let report = report(&scratch);
        assert!(
            report.contains("did not finish loading in 300 s, waiting for the loading cover to go"),
            "{report}"
        );
    }

    #[test]
    fn a_film_waits_for_the_gardens_after_the_cover_has_gone() {
        let scratch = Scratch::new("capture-gardens");
        let (mut app, cover) = studio(&scratch, png_film(&scratch));
        app.update();
        app.world_mut().despawn(cover);
        let waits_for = |app: &mut App, lacks_gardens| {
            let city = CityState {
                ready: true,
                failed: false,
                lacks_gardens,
            };
            let loaded = move |scene: Scene| scene.loaded(city).err();
            app.world_mut().run_system_once(loaded).unwrap()
        };

        assert_eq!(waits_for(&mut app, true), Some("the gardens".into()));
        assert_eq!(waits_for(&mut app, false), None);

        app.world_mut().insert_resource(State::new(AppState::Match));
        assert_eq!(waits_for(&mut app, true), None, "a battle has none");
    }

    fn rolls(app: &App) -> bool {
        matches!(app.world().resource::<Film>().phase, Phase::Rolling { .. })
    }

    #[test]
    fn a_film_waits_for_a_height_map_that_is_still_read() {
        let scratch = Scratch::new("capture-map-late");
        let (mut app, cover) = studio(&scratch, png_film(&scratch));
        app.insert_resource(CoverMap::still_reading());
        app.world_mut().despawn(cover);
        updates(&mut app, READY_UPDATES + 3);
        assert!(!rolls(&app), "the cover went first");

        app.insert_resource(CoverMap::of_boxes(&[([0.0; 3], [1.0; 3])]));
        updates(&mut app, READY_UPDATES);
        assert!(rolls(&app));
    }

    #[test]
    fn a_height_map_that_stands_before_the_cover_goes_holds_no_film_up() {
        let scratch = Scratch::new("capture-map-early");
        let (mut app, cover) = studio(&scratch, png_film(&scratch));
        app.insert_resource(CoverMap::of_boxes(&[([0.0; 3], [1.0; 3])]));
        updates(&mut app, 2);
        assert!(!rolls(&app), "the cover still waits");
        app.world_mut().despawn(cover);
        updates(&mut app, READY_UPDATES);
        assert!(rolls(&app));
    }

    #[test]
    fn a_city_whose_height_map_is_given_up_is_still_filmed() {
        let scratch = Scratch::new("capture-map-none");
        let (mut app, cover) = studio(&scratch, png_film(&scratch));
        app.insert_resource(CoverMap::given_up());
        app.world_mut().despawn(cover);
        updates(&mut app, READY_UPDATES);
        assert!(rolls(&app));
    }

    #[test]
    fn at_frame_zero_the_home_eye_forgets_what_it_rose_to_while_loading() {
        let scratch = Scratch::new("capture-eye");
        let (mut app, cover) = studio(&scratch, png_film(&scratch));
        let eye = app.world_mut().spawn(HomeEye::risen()).id();
        updates(&mut app, 2);
        assert!(!app.world().get::<HomeEye>(eye).unwrap().remembers_nothing());
        app.world_mut().despawn(cover);
        updates(&mut app, READY_UPDATES);
        assert!(app.world().get::<HomeEye>(eye).unwrap().remembers_nothing());
    }

    /// Turns the film's clock once with the city in this state.
    fn turn_with(app: &mut App, city: CityState) {
        app.world_mut()
            .run_system_once_with(turn_the_clock, city)
            .unwrap();
        app.update();
    }

    #[test]
    fn the_time_limit_names_what_the_cover_itself_waits_for() {
        assert_eq!(cover_to_go(&[]), "the loading cover to go");
        assert_eq!(
            cover_to_go(&["textures", "pipelines"]),
            "the loading cover to go: textures, pipelines"
        );
    }

    #[test]
    fn a_city_that_cannot_be_shown_ends_the_loading_at_once() {
        let scratch = Scratch::new("capture-city-failed");
        let (mut app, _) = studio(&scratch, png_film(&scratch));
        app.update();
        let failed = CityState {
            ready: false,
            failed: true,
            lacks_gardens: false,
        };
        turn_with(&mut app, failed);

        assert!(app.should_exit().is_some_and(|exit| exit.is_error()));
        assert!(report(&scratch).contains("the city cannot be shown"));
    }

    #[test]
    fn a_city_lost_during_the_film_ends_it_with_an_error() {
        let scratch = Scratch::new("capture-city-lost");
        let (mut app, cover) = studio(&scratch, png_film(&scratch));
        roll_to_the_first_picture(&mut app, cover);
        let lost = CityState {
            ready: false,
            failed: true,
            lacks_gardens: false,
        };
        turn_with(&mut app, lost);

        assert!(app.should_exit().is_some_and(|exit| exit.is_error()));
        assert!(report(&scratch).contains("the scene was lost"));
    }

    #[test]
    fn a_focus_far_from_the_scenes_own_height_stops_before_the_first_frame() {
        let scratch = Scratch::new("capture-focus-height");
        let (mut app, cover) = studio(&scratch, png_film(&scratch));
        let mut cameras = app.world_mut().query::<&mut OrbitCamera>();
        cameras.single_mut(app.world_mut()).unwrap().0.focus[1] = 1_600.0;
        app.world_mut().despawn(cover);
        updates(&mut app, READY_UPDATES);

        assert!(app.should_exit().is_some_and(|exit| exit.is_error()));
        assert!(report(&scratch).contains("pose.focus"));
    }

    #[test]
    fn a_film_pins_the_highest_quality_and_keeps_the_players_own_pin() {
        let pinned = |before| {
            let mut app = App::new();
            app.insert_resource(QualityPin(before));
            pin_the_quality(&mut app);
            app.world().resource::<QualityPin>().0
        };
        assert_eq!(pinned(None), Some(DEFAULT_LADDER.len() - 1));
        assert_eq!(pinned(Some(1)), Some(1));
    }

    #[test]
    fn a_scene_lost_during_the_film_ends_it_with_an_error() {
        let scratch = Scratch::new("capture-scene-lost");
        let (mut app, cover) = studio(&scratch, png_film(&scratch));
        roll_to_the_first_picture(&mut app, cover);
        let mut cameras = app
            .world_mut()
            .query_filtered::<Entity, With<OrbitCamera>>();
        let camera = cameras.single(app.world()).unwrap();
        app.world_mut().despawn(camera);
        app.update();

        assert!(app.should_exit().is_some_and(|exit| exit.is_error()));
        let report = report(&scratch);
        assert!(report.contains("the scene was lost"), "{report}");
    }

    #[test]
    fn a_picture_that_never_comes_back_ends_the_run_at_its_limit() {
        let scratch = Scratch::new("capture-picture-lost");
        let (mut app, cover) = studio(&scratch, png_film(&scratch));
        roll_to_the_first_picture(&mut app, cover);
        let past_the_limit = PICTURE_TIMEOUT + Duration::from_secs(1);
        app.world_mut().resource_mut::<Film>().since =
            Instant::now().checked_sub(past_the_limit).unwrap();
        app.update();

        assert!(app.should_exit().is_some_and(|exit| exit.is_error()));
        assert!(report(&scratch).contains("no picture came back for 60 s"));
    }

    #[test]
    fn pictures_that_come_back_out_of_order_keep_their_numbers() {
        let scratch = Scratch::new("capture-out-of-order");
        let (mut app, cover) = studio(&scratch, png_film(&scratch));
        roll_to_the_first_picture(&mut app, cover);
        app.update();
        for (number, picture) in asked(&mut app).into_iter().rev() {
            let red = u8::try_from(number).unwrap() + 10;
            deliver_in(&mut app, picture, [red, 2, 3, 255]);
        }
        app.update();

        assert_eq!(app.should_exit(), Some(AppExit::Success));
        assert!(report(&scratch).contains("result = finished, 2 frames"));
        for (name, red) in [("frame_000000.png", 10), ("frame_000001.png", 11)] {
            let file = fs::File::open(scratch.0.join("film").join(name)).unwrap();
            let mut picture = png::Decoder::new(io::BufReader::new(file))
                .read_info()
                .unwrap();
            let mut pixels = vec![0; 64 * 36 * 3];
            picture.next_frame(&mut pixels).unwrap();
            assert_eq!(pixels[..3], [red, 2, 3], "{name}");
        }
    }

    #[test]
    fn a_failing_writer_stops_the_run_and_names_the_last_good_frame() {
        let scratch = Scratch::new("capture-failing");
        let ready = png_film(&scratch);
        let (written, _seen) = channel();
        let sink = writer::tests::FakeSink {
            written,
            fails_at: Some(1),
        };
        let film = Film::new(ready.shot, ready.folder.clone(), sink).unwrap();
        let (mut app, cover) = studio(&scratch, film);
        roll_to_the_first_picture(&mut app, cover);
        app.update();
        for (_, picture) in asked(&mut app) {
            deliver(&mut app, picture);
        }
        app.update();

        assert!(app.should_exit().is_some_and(|exit| exit.is_error()));
        let report = report(&scratch);
        assert!(report.contains("the disk is full"), "{report}");
        assert!(
            report.contains("last good frame frame_000000.png"),
            "{report}"
        );
    }

    #[test]
    fn closing_the_window_stops_with_an_error_and_keeps_the_finished_frame() {
        let scratch = Scratch::new("capture-closed");
        let (mut app, cover) = studio(&scratch, png_film(&scratch));
        roll_to_the_first_picture(&mut app, cover);
        let first = asked(&mut app)[0].1;
        deliver(&mut app, first);
        app.world_mut().write_message(AppExit::Success);
        app.update();

        assert!(app.should_exit().is_some_and(|exit| exit.is_error()));
        assert!(scratch.0.join("film/frame_000000.png").is_file());
        let report = report(&scratch);
        assert!(report.contains("interrupted; last good frame frame_000000.png"));
    }

    #[test]
    fn f12_stops_a_film_and_no_other_key_reaches_the_game() {
        let scratch = Scratch::new("capture-f12");
        let (mut app, _) = studio(&scratch, png_film(&scratch));
        app.update();
        for code in [KeyCode::F6, KeyCode::F12] {
            app.world_mut().write_message(KeyboardInput {
                key_code: code,
                logical_key: Key::Dead(None),
                state: ButtonState::Pressed,
                text: None,
                repeat: false,
                window: Entity::PLACEHOLDER,
            });
        }
        app.update();

        let keys = app.world().resource::<ButtonInput<KeyCode>>();
        assert!(!keys.pressed(KeyCode::F6));
        assert!(app.should_exit().is_some_and(|exit| exit.is_error()));
        assert!(report(&scratch).contains("interrupted; no frame is whole"));
    }

    #[test]
    fn a_pose_outside_the_cameras_limits_stops_before_the_first_frame() {
        let scratch = Scratch::new("capture-limits");
        let mut film = png_film(&scratch);
        let text = shot::tests::SHOT.replace("distance_m: 970.0", "distance_m: 9000.0");
        fs::write(scratch.0.join("far.ron"), text).unwrap();
        film.shot = Shot::read(&scratch.0.join("far.ron")).unwrap();
        let (mut app, cover) = studio(&scratch, film);
        app.world_mut().despawn(cover);
        updates(&mut app, READY_UPDATES);

        assert!(app.should_exit().is_some_and(|exit| exit.is_error()));
        assert!(report(&scratch).contains("pose.distance_m"));
        assert_eq!(virtual_elapsed(&app), Duration::ZERO);
    }
}
