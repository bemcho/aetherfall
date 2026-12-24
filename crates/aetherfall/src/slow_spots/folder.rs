//! The run's folder, and the thread that writes it so that the game never waits for the disk.
//! The first file that cannot be written ends the recording with one warning. The first picture that
//! cannot be read ends the pictures, with one warning, and the rows go on.

use std::{
    fmt,
    fs::{self, File},
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, SyncSender, TrySendError, sync_channel},
    },
    thread::{self, JoinHandle},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use bevy::prelude::*;

use super::watch::Finding;
use crate::capture::{Frame, Pose, Shot, WriteError, encode_png, write_whole};

/// What waits for the writer thread: about a minute of frames.
const QUEUE: usize = 4096;
/// The frames of a run that is killed are on disk up to about this long before.
const FLUSH_EVERY_S: f64 = 1.0;
const FRAMES_FILE: &str = "frames.csv";
const TRACK_FILE: &str = "track.csv";
/// The columns of `track.csv`, a row for each row of `frames.csv`:
///
/// - `elapsed_s`: the time spent at Home, as in `frames.csv`.
/// - `frame_ms`, `fps`: the real time since the frame before began, and 1000 over it, not
///   smoothed. A frame of no time has no rate. What a place costs stands a row or more after the
///   camera came there.
/// - `camera_x`, `camera_y`, `camera_z`: the translation of the camera's `Transform`.
/// - `focus_x`, `focus_y`, `focus_z`: the point the camera looks at, as in `spots.csv` and the
///   shot files. Both places are the world's metres, +Y up, written as they are.
/// - `yaw_deg`, `pitch_deg`, `distance_m`, `hour_after_dawn`: as in `spots.csv`. The first three are
///   the view the camera is heading for: its place trails them in a zoom and is lifted over roofs.
const TRACK_HEADER: &str = "elapsed_s,frame_ms,fps,camera_x,camera_y,camera_z,focus_x,focus_y,\
     focus_z,yaw_deg,pitch_deg,distance_m,hour_after_dawn";
/// The columns of `track.csv` that are empty in a frame without a camera.
const CAMERA_COLUMNS: usize = 9;
const SPOTS_FILE: &str = "spots.csv";
const SETTINGS_FILE: &str = "settings.txt";
const SPOTS_HEADER: &str = "number,elapsed_s,reason,fps,worst_frame_ms,fps_before,focus_x,focus_y,\
     focus_z,yaw_deg,pitch_deg,distance_m,hour_after_dawn,window_width,window_height,render_scale,\
     picture";

/// One City frame, from which its rows of `frames.csv` and `track.csv` are both written.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct CityFrame {
    pub(super) index: u32,
    pub(super) elapsed_s: f64,
    /// The real time since the frame before began.
    pub(super) took: Duration,
    pub(super) camera: Option<CameraPlace>,
    /// As [`Place::hour_after_dawn`].
    pub(super) hour_after_dawn: Option<f32>,
}

/// Where the camera stands and what it looks at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct CameraPlace {
    /// The translation of the camera's `Transform`.
    pub(super) eye: [f32; 3],
    pub(super) pose: Pose,
}

/// A place to record, and everything that stands in its row and its shot file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Place {
    pub(super) number: u32,
    pub(super) finding: Finding,
    pub(super) pose: Pose,
    pub(super) elapsed_s: f64,
    /// Hours since the City's dawn began, of the 24 of its day, when there is a Month.
    pub(super) hour_after_dawn: Option<f32>,
    pub(super) window: UVec2,
    pub(super) render_scale: f32,
}

/// The settings in force from a moment on.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct SettingsNote {
    pub(super) elapsed_s: f64,
    pub(super) in_force: String,
    /// The player's settings file, which the writer thread copies.
    pub(super) file: Option<PathBuf>,
}

pub(super) enum Entry {
    Frame(CityFrame),
    Place(Box<Place>),
    /// The picture of the place with this number.
    Picture {
        number: u32,
        image: Box<Image>,
    },
    Settings(Box<SettingsNote>),
}

#[derive(Debug)]
pub(super) enum RecordError {
    Io { path: PathBuf, error: io::Error },
    Write(WriteError),
    Shot(ron::Error),
}

impl fmt::Display for RecordError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, error } => write!(formatter, "{}: {error}", path.display()),
            Self::Write(error) => write!(formatter, "{error}"),
            Self::Shot(error) => write!(formatter, "a shot file: {error}"),
        }
    }
}

impl std::error::Error for RecordError {}

impl From<WriteError> for RecordError {
    fn from(error: WriteError) -> Self {
        Self::Write(error)
    }
}

/// Why an entry was not taken.
#[derive(Debug, PartialEq)]
pub(super) enum Refused {
    /// The disk has fallen a whole queue behind.
    Behind,
    /// The writer thread has ended, and has logged why.
    Ended,
}

/// The game's end of the writer thread.
pub(super) struct Writer {
    queue: SyncSender<Entry>,
    thread: JoinHandle<()>,
    /// Set by the thread when it can read no picture.
    pictures_off: Arc<AtomicBool>,
}

impl Writer {
    /// Starts the thread, which makes the folder of this run under `parent`.
    pub(super) fn start(parent: PathBuf, started: SystemTime) -> io::Result<Self> {
        let (queue, entries) = sync_channel(QUEUE);
        let pictures_off = Arc::new(AtomicBool::new(false));
        let shared = Arc::clone(&pictures_off);
        let thread = thread::Builder::new()
            .name("slow-spots".into())
            .spawn(move || {
                if let Err(error) = record(&parent, &run_name(started), shared, &entries) {
                    warn!("Slow spots: recording stops: {error}");
                }
            })?;
        Ok(Self {
            queue,
            thread,
            pictures_off,
        })
    }

    /// A writer with `room` for that many entries, which nobody takes: the test holds their end of
    /// the queue, and drops it to end the writer.
    #[cfg(test)]
    pub(super) fn held_by_the_test(room: usize) -> (Self, Receiver<Entry>) {
        let (queue, entries) = sync_channel(room);
        let writer = Self {
            queue,
            thread: thread::spawn(|| {}),
            pictures_off: Arc::default(),
        };
        (writer, entries)
    }

    /// What the thread does when it can read no picture.
    #[cfg(test)]
    pub(super) fn stop_pictures(&self) {
        self.pictures_off.store(true, Ordering::Relaxed);
    }

    pub(super) fn takes_pictures(&self) -> bool {
        !self.pictures_off.load(Ordering::Relaxed)
    }

    /// Hands an entry over without ever waiting.
    pub(super) fn send(&self, entry: Entry) -> Result<(), Refused> {
        self.queue.try_send(entry).map_err(|error| match error {
            TrySendError::Full(_) => Refused::Behind,
            TrySendError::Disconnected(_) => Refused::Ended,
        })
    }

    /// Waits until everything handed over is on disk.
    pub(super) fn finish(self) {
        drop(self.queue);
        if self.thread.join().is_err() {
            warn!("Slow spots: the writer thread died, the last rows may be missing");
        }
    }
}

fn record(
    parent: &Path,
    name: &str,
    pictures_off: Arc<AtomicBool>,
    entries: &Receiver<Entry>,
) -> Result<(), RecordError> {
    let mut folder = RunFolder::create(parent, name, pictures_off)?;
    info!("Slow spots: recording into {}", folder.path.display());
    for entry in entries {
        folder.write(entry)?;
    }
    folder.flush()
}

/// The start time in UTC, such as `2026-12-23_16-24-05Z`, so that runs sort by their names.
fn run_name(started: SystemTime) -> String {
    let seconds = started
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let (year, month, day) = gt_save::civil_date(seconds / 86_400);
    let (hour, minute, second) = (seconds / 3600 % 24, seconds / 60 % 60, seconds % 60);
    format!("{year:04}-{month:02}-{day:02}_{hour:02}-{minute:02}-{second:02}Z")
}

/// Makes a new folder `name` under `parent`, with a number after the name of one that exists.
fn new_folder(parent: &Path, name: &str) -> io::Result<PathBuf> {
    fs::create_dir_all(parent)?;
    let mut path = parent.join(name);
    let mut number = 1;
    loop {
        match fs::create_dir(&path) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists && number < 100 => {
                number += 1;
                path = parent.join(format!("{name}-{number}"));
            }
            made => return made.map(|()| path),
        }
    }
}

/// A file of the folder that rows are added to.
struct Rows {
    path: PathBuf,
    file: BufWriter<File>,
}

impl Rows {
    fn create(path: PathBuf) -> Result<Self, RecordError> {
        match File::create(&path) {
            Ok(file) => Ok(Self {
                file: BufWriter::new(file),
                path,
            }),
            Err(error) => Err(RecordError::Io { path, error }),
        }
    }

    fn add(&mut self, row: fmt::Arguments) -> Result<(), RecordError> {
        let added = self.file.write_fmt(row);
        added.map_err(|error| self.failed(error))
    }

    fn flush(&mut self) -> Result<(), RecordError> {
        let flushed = self.file.flush();
        flushed.map_err(|error| self.failed(error))
    }

    fn failed(&self, error: io::Error) -> RecordError {
        RecordError::Io {
            path: self.path.clone(),
            error,
        }
    }
}

struct RunFolder {
    path: PathBuf,
    frames: Rows,
    track: Rows,
    spots: Rows,
    settings: Rows,
    frames_flushed_s: f64,
    /// The settings as last written, so that only a change is written again.
    noted_settings: String,
    pictures_off: Arc<AtomicBool>,
}

impl RunFolder {
    fn create(
        parent: &Path,
        name: &str,
        pictures_off: Arc<AtomicBool>,
    ) -> Result<Self, RecordError> {
        let path = new_folder(parent, name).map_err(|error| RecordError::Io {
            path: parent.join(name),
            error,
        })?;
        let frames = Rows::create(path.join(FRAMES_FILE))?;
        let mut track = Rows::create(path.join(TRACK_FILE))?;
        track.add(format_args!("{TRACK_HEADER}\n"))?;
        track.flush()?;
        let settings = Rows::create(path.join(SETTINGS_FILE))?;
        let mut spots = Rows::create(path.join(SPOTS_FILE))?;
        spots.add(format_args!("{SPOTS_HEADER}\n"))?;
        spots.flush()?;
        Ok(Self {
            path,
            frames,
            track,
            spots,
            settings,
            frames_flushed_s: 0.0,
            noted_settings: String::new(),
            pictures_off,
        })
    }

    fn write(&mut self, entry: Entry) -> Result<(), RecordError> {
        match entry {
            Entry::Frame(frame) => self.write_frame(&frame),
            Entry::Place(place) => self.write_place(&place),
            Entry::Picture { number, image } => self.write_picture(number, *image),
            Entry::Settings(note) => self.write_settings(&note),
        }
    }

    /// `frames.csv` has no header, and its three columns of the streamed scans are empty.
    fn write_frame(&mut self, frame: &CityFrame) -> Result<(), RecordError> {
        let CityFrame {
            index, elapsed_s, ..
        } = *frame;
        let camera_height_y = frame.camera.map_or(0.0, |camera| camera.eye[1]);
        self.frames.add(format_args!(
            "{index},{elapsed_s:.4},{camera_height_y:.2},,,\n"
        ))?;
        self.track.add(format_args!("{}\n", track_row(frame)))?;
        if elapsed_s - self.frames_flushed_s < FLUSH_EVERY_S {
            return Ok(());
        }
        self.frames_flushed_s = elapsed_s;
        self.flush_frame_files()
    }

    fn flush_frame_files(&mut self) -> Result<(), RecordError> {
        self.frames.flush()?;
        self.track.flush()
    }

    fn write_place(&mut self, place: &Place) -> Result<(), RecordError> {
        let shot = Shot::still(place.window, place.render_scale, place.pose)
            .to_ron()
            .map_err(RecordError::Shot)?;
        write_whole(&self.path.join(shot_name(place.number)), |file| {
            file.write_all(shot.as_bytes())
        })?;
        let picture = if self.takes_pictures() {
            picture_name(place.number)
        } else {
            String::new()
        };
        self.spots
            .add(format_args!("{}\n", spot_row(place, &picture)))?;
        self.spots.flush()?;
        self.flush_frame_files()
    }

    fn takes_pictures(&self) -> bool {
        !self.pictures_off.load(Ordering::Relaxed)
    }

    /// The first picture that cannot be read ends the pictures, and not the rows.
    fn write_picture(&self, number: u32, image: Image) -> Result<(), RecordError> {
        if !self.takes_pictures() {
            return Ok(());
        }
        let pixels = match image.try_into_dynamic() {
            Ok(pictured) => pictured.into_rgb8(),
            Err(error) => {
                warn!(
                    "Slow spots: no more pictures, that of spot {number} cannot be read: {error}"
                );
                self.pictures_off.store(true, Ordering::Relaxed);
                return Ok(());
            }
        };
        let frame = Frame {
            number,
            size: UVec2::new(pixels.width(), pixels.height()),
            rgb: pixels.into_raw(),
        };
        write_whole(&self.path.join(picture_name(number)), |file| {
            encode_png(&frame, file)
        })?;
        Ok(())
    }

    fn write_settings(&mut self, note: &SettingsNote) -> Result<(), RecordError> {
        let settings = format!(
            "{}\n\n# the settings file, as it stood:\n{}",
            note.in_force,
            settings_file_text(note.file.as_deref())
        );
        if settings == self.noted_settings {
            return Ok(());
        }
        self.settings.add(format_args!(
            "# in force from {:.1} s\n{settings}\n",
            note.elapsed_s
        ))?;
        self.noted_settings = settings;
        self.settings.flush()
    }

    fn flush(&mut self) -> Result<(), RecordError> {
        self.flush_frame_files()?;
        self.spots.flush()?;
        self.settings.flush()
    }
}

/// A file that is not there or cannot be read is said so in the copy, and recording goes on.
fn settings_file_text(file: Option<&Path>) -> String {
    let Some(file) = file else {
        return "# there is none\n".into();
    };
    match fs::read_to_string(file) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            "# there is none yet: every row is at its default\n".into()
        }
        Err(error) => format!("# it could not be read: {error}\n"),
    }
}

fn shot_name(number: u32) -> String {
    format!("spot-{number:02}.ron")
}

fn picture_name(number: u32) -> String {
    format!("spot-{number:02}.png")
}

/// `picture` is empty for a place that has none.
fn spot_row(place: &Place, picture: &str) -> String {
    let Place {
        number,
        finding,
        pose,
        elapsed_s,
        hour_after_dawn,
        window,
        render_scale,
    } = place;
    let [x, y, z] = pose.focus;
    let fps_before = tenths(finding.fps_before);
    let hour_after_dawn = tenths(*hour_after_dawn);
    format!(
        "{number},{elapsed_s:.4},{},{:.1},{:.1},{fps_before},{x:.2},{y:.2},{z:.2},{:.2},{:.2},\
         {:.2},{hour_after_dawn},{},{},{render_scale},{picture}",
        finding.reason,
        finding.fps,
        finding.worst_ms,
        pose.yaw_deg,
        pose.pitch_deg,
        pose.distance_m,
        window.x,
        window.y,
    )
}

fn track_row(frame: &CityFrame) -> String {
    let frame_ms = frame.took.as_secs_f64() * 1000.0;
    let fps = (!frame.took.is_zero()).then(|| 1000.0 / frame_ms);
    let camera = frame
        .camera
        .map_or_else(|| [""; CAMERA_COLUMNS].join(","), camera_columns);
    format!(
        "{:.4},{frame_ms:.3},{},{camera},{}",
        frame.elapsed_s,
        tenths(fps),
        tenths(frame.hour_after_dawn),
    )
}

fn camera_columns(camera: CameraPlace) -> String {
    let CameraPlace { eye, pose } = camera;
    let [eye_x, eye_y, eye_z] = eye;
    let [x, y, z] = pose.focus;
    format!(
        "{eye_x:.2},{eye_y:.2},{eye_z:.2},{x:.2},{y:.2},{z:.2},{:.2},{:.2},{:.2}",
        pose.yaw_deg, pose.pitch_deg, pose.distance_m,
    )
}

/// A column with one decimal, empty where there is no value.
fn tenths(value: Option<impl fmt::Display>) -> String {
    value.map_or_else(String::new, |value| format!("{value:.1}"))
}

#[cfg(test)]
mod tests {
    use bevy::{
        asset::RenderAssetUsages,
        render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    };

    use super::*;
    use crate::{
        slow_spots::watch::Reason,
        tests::{Scratch, logged_by},
    };

    const PLACE: Place = Place {
        number: 3,
        finding: Finding {
            reason: Reason::Drop,
            fps: 31.26,
            worst_ms: 48.0,
            fps_before: Some(60.0),
        },
        pose: Pose {
            focus: [12.5, 1600.0, -40.25],
            yaw_deg: 271.5,
            pitch_deg: 38.0,
            distance_m: 123.0,
        },
        elapsed_s: 42.5,
        hour_after_dawn: Some(19.0),
        window: UVec2::new(1280, 720),
        render_scale: 1.5,
    };

    fn folder(scratch: &Scratch) -> RunFolder {
        RunFolder::create(&scratch.0, "run", Arc::default()).unwrap()
    }

    fn written(folder: &RunFolder, name: &str) -> String {
        fs::read_to_string(folder.path.join(name)).unwrap()
    }

    const FRAME: CityFrame = CityFrame {
        index: 7,
        elapsed_s: 1.25,
        took: Duration::from_millis(20),
        camera: Some(CameraPlace {
            eye: [1.0, 1684.0, -3.25],
            pose: PLACE.pose,
        }),
        hour_after_dawn: Some(19.0),
    };

    /// What `frames.csv` and `track.csv`, without its header, hold once `frame` is written.
    fn rows_of(scratch: &Scratch, frame: CityFrame) -> (String, String) {
        let mut folder = folder(scratch);
        folder.write(Entry::Frame(frame)).unwrap();
        folder.flush().unwrap();
        let track = written(&folder, TRACK_FILE);
        let (header, rows) = track.split_once('\n').unwrap();
        assert_eq!(header, TRACK_HEADER);
        for row in rows.lines() {
            assert_eq!(row.split(',').count(), header.split(',').count(), "{row}");
        }
        (written(&folder, FRAMES_FILE), rows.to_owned())
    }

    #[test]
    fn a_frame_has_its_rate_and_its_place_in_the_track() {
        let scratch = Scratch::new("slow-spots-track");

        let (_, track) = rows_of(&scratch, FRAME);

        assert_eq!(
            track,
            "1.2500,20.000,50.0,1.00,1684.00,-3.25,12.50,1600.00,-40.25,271.50,38.00,123.00,19.0\n"
        );
    }

    #[test]
    fn a_frame_of_no_time_has_no_rate() {
        let scratch = Scratch::new("slow-spots-no-time");
        let still = CityFrame {
            took: Duration::ZERO,
            ..FRAME
        };

        let (_, track) = rows_of(&scratch, still);

        assert!(track.starts_with("1.2500,0.000,,1.00,"), "{track}");
    }

    #[test]
    fn a_frame_without_a_camera_or_a_month_keeps_its_rows() {
        let scratch = Scratch::new("slow-spots-no-camera");
        let blind = CityFrame {
            camera: None,
            hour_after_dawn: None,
            ..FRAME
        };

        let (frames, track) = rows_of(&scratch, blind);

        assert_eq!(frames, "7,1.2500,0.00,,,\n");
        assert_eq!(track, "1.2500,20.000,50.0,,,,,,,,,,\n");
    }

    #[test]
    fn frames_are_the_six_columns_the_labs_read() {
        let scratch = Scratch::new("slow-spots-frames");
        let mut folder = folder(&scratch);

        for index in [7, 8] {
            folder
                .write(Entry::Frame(CityFrame { index, ..FRAME }))
                .unwrap();
        }
        folder.flush().unwrap();

        assert_eq!(
            written(&folder, FRAMES_FILE),
            "7,1.2500,1684.00,,,\n8,1.2500,1684.00,,,\n"
        );
    }

    #[test]
    fn a_place_has_its_row_and_a_shot_the_film_camera_reads() {
        let scratch = Scratch::new("slow-spots-place");
        let mut folder = folder(&scratch);

        folder.write(Entry::Place(Box::new(PLACE))).unwrap();

        let spots = written(&folder, SPOTS_FILE);
        let lines: Vec<&str> = spots.lines().collect();
        assert_eq!(lines[0], SPOTS_HEADER);
        assert_eq!(
            lines[1],
            "3,42.5000,drop,31.3,48.0,60.0,12.50,1600.00,-40.25,271.50,38.00,123.00,19.0,1280,720,\
             1.5,spot-03.png"
        );
        assert_eq!(lines[0].split(',').count(), lines[1].split(',').count());
        let shot = Shot::read(&folder.path.join("spot-03.ron")).unwrap();
        assert_eq!(
            shot,
            Shot::still(PLACE.window, PLACE.render_scale, PLACE.pose)
        );
    }

    /// Two pixels of four bytes each, as `format` reads them.
    fn picture_of_two_pixels(format: TextureFormat) -> Entry {
        let image = Image::new(
            Extent3d {
                width: 2,
                height: 1,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            vec![30, 20, 10, 255, 60, 50, 40, 255],
            format,
            RenderAssetUsages::default(),
        );
        Entry::Picture {
            number: 3,
            image: Box::new(image),
        }
    }

    #[test]
    fn an_unreadable_picture_ends_the_pictures_with_one_warning_and_not_the_rows() {
        let scratch = Scratch::new("slow-spots-unreadable");
        let mut folder = folder(&scratch);

        let log = logged_by(&scratch, || {
            for format in [TextureFormat::Rgb10a2Unorm, TextureFormat::Rgb10a2Unorm] {
                folder.write(picture_of_two_pixels(format)).unwrap();
            }
        });
        folder
            .write(picture_of_two_pixels(TextureFormat::Bgra8UnormSrgb))
            .unwrap();
        folder.write(Entry::Place(Box::new(PLACE))).unwrap();

        assert_eq!(log.matches("no more pictures").count(), 1, "{log}");
        assert!(!folder.path.join("spot-03.png").exists());
        let spots = written(&folder, SPOTS_FILE);
        assert!(spots.ends_with(",1280,720,1.5,\n"), "{spots}");
    }

    #[test]
    fn a_picture_of_the_window_is_a_png_in_its_colours() {
        let scratch = Scratch::new("slow-spots-picture");
        let mut folder = folder(&scratch);

        folder
            .write(picture_of_two_pixels(TextureFormat::Bgra8UnormSrgb))
            .unwrap();

        let file = File::open(folder.path.join("spot-03.png")).unwrap();
        let mut reader = png::Decoder::new(io::BufReader::new(file))
            .read_info()
            .unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut pixels).unwrap();
        assert_eq!(pixels, [10, 20, 30, 40, 50, 60]);
    }

    #[test]
    fn settings_are_written_again_only_when_they_change() {
        let scratch = Scratch::new("slow-spots-settings");
        let mut folder = folder(&scratch);
        let file = scratch.0.join("settings.txt");
        fs::write(&file, "game.gfx_scale = 2\n").unwrap();
        let note = |elapsed_s, in_force: &str| {
            Entry::Settings(Box::new(SettingsNote {
                elapsed_s,
                in_force: in_force.into(),
                file: Some(file.clone()),
            }))
        };

        folder.write(note(0.0, "revision = abc")).unwrap();
        folder.write(note(5.0, "revision = abc")).unwrap();
        fs::write(&file, "game.gfx_scale = 1\n").unwrap();
        folder.write(note(9.0, "revision = abc")).unwrap();

        let settings = written(&folder, SETTINGS_FILE);
        assert_eq!(settings.matches("revision = abc").count(), 2, "{settings}");
        assert!(settings.contains("game.gfx_scale = 2"), "{settings}");
        assert!(settings.contains("# in force from 9.0 s"), "{settings}");
    }

    #[test]
    fn a_run_is_named_by_its_start_and_never_shares_a_folder() {
        let started = UNIX_EPOCH + Duration::from_secs(1_798_042_445);
        assert_eq!(run_name(started), "2026-12-23_16-14-05Z");

        let scratch = Scratch::new("slow-spots-names");
        let first = new_folder(&scratch.0, "run").unwrap();
        let second = new_folder(&scratch.0, "run").unwrap();
        assert_eq!(first, scratch.0.join("run"));
        assert_eq!(second, scratch.0.join("run-2"));
    }

    #[test]
    fn a_folder_that_cannot_be_made_is_an_error_that_names_it() {
        let scratch = Scratch::new("slow-spots-refused");
        let in_the_way = scratch.0.join("file");
        fs::write(&in_the_way, "").unwrap();

        let error = RunFolder::create(&in_the_way, "run", Arc::default())
            .err()
            .unwrap();

        assert!(error.to_string().contains("file"), "{error}");
    }

    #[test]
    fn everything_handed_to_the_thread_is_on_disk_when_it_finishes() {
        let scratch = Scratch::new("slow-spots-thread");
        let writer = Writer::start(scratch.0.clone(), UNIX_EPOCH).unwrap();

        writer.send(Entry::Frame(FRAME)).unwrap();
        writer.finish();

        let run = scratch.0.join("1970-01-01_00-00-00Z");
        let frames = fs::read_to_string(run.join(FRAMES_FILE)).unwrap();
        assert_eq!(frames, "7,1.2500,1684.00,,,\n");
        let track = fs::read_to_string(run.join(TRACK_FILE)).unwrap();
        assert_eq!(track.lines().count(), 2, "{track}");
    }
}
