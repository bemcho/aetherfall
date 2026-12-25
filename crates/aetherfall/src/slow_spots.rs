//! `--slow-spots DIR`: the game records where the City is slow. Each run has a folder of its own
//! with every City frame (`frames.csv`, as TraceLab and HitchLab read it), each frame's rate and
//! place (`track.csv`), and for each slow place a row in `spots.csv`, a shot file that `--capture`
//! films and a picture of the window. Without the flag nothing is added to the app.
//!
//! `gt_playtest`'s frame trace is not used: an app holds one, which is `--trace-frames`', and it
//! allocates and flushes on the main thread for every row.

mod folder;
mod watch;

use std::{
    path::PathBuf,
    time::{Duration, SystemTime},
};

use af_home::time::{HomeTick, TICKS_PER_DAY, tick_of_day};
use bevy::{
    app::OnAppExitSystems,
    diagnostic::{FrameCount, update_frame_count},
    ecs::system::SystemParam,
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured},
    window::PrimaryWindow,
};
use gt_camera::{Orbit, OrbitCamera};
use gt_settings::{Dialog, Settings, SettingsOpen};

use crate::{
    AppState, DisplayTrace,
    args::{Flags, SlowSpotsRequest},
    capture::{Pose, REVISION},
    home::{CityWait, driver::HomeGame},
    present::WantedSize,
    scene::HomeCover,
};
use folder::{CameraPlace, CityFrame, Entry, Place, Refused, SettingsNote, Writer};
use watch::{MOST_SPOTS, Watch};

/// A shot file takes no side shorter than this; a minimised window has none at all.
const SMALLEST_SIDE: u32 = 16;
const HOURS_PER_DAY: f32 = 24.0;
/// The rows a settings note names by their stored value, as (name in the note, settings key).
/// Render scale and vsync are noted as they are in force.
const NOTED_ROWS: [(&str, &str); 4] = [
    ("leaf shadows", "gfx_leaf_shadows"),
    ("clouds", "clouds"),
    ("gardens", "gardens"),
    ("antialiasing", "gfx_aa"),
];

/// What one run has recorded, and its way to disk.
#[derive(Resource)]
struct Recorder {
    watch: Watch,
    /// `None` once recording has stopped.
    writer: Option<Writer>,
    places: u32,
    /// The time spent at Home: the one clock of everything that is written.
    at_home: Duration,
    /// The places whose picture has been asked for and has not arrived.
    awaited_pictures: Vec<u32>,
}

impl Recorder {
    fn start(request: &SlowSpotsRequest) -> std::io::Result<Self> {
        let writer = Writer::start(request.dir.clone(), SystemTime::now())?;
        Ok(Self::with_writer(request.below_fps, writer))
    }

    fn with_writer(below_fps: u32, writer: Writer) -> Self {
        Self {
            watch: Watch::new(below_fps),
            writer: Some(writer),
            places: 0,
            at_home: Duration::ZERO,
            awaited_pictures: Vec::with_capacity(MOST_SPOTS),
        }
    }

    fn is_recording(&self) -> bool {
        self.writer.is_some()
    }

    fn takes_pictures(&self) -> bool {
        self.writer.as_ref().is_some_and(Writer::takes_pictures)
    }

    /// Hands an entry to the writer. Recording stops for good when it is not taken.
    fn send(&mut self, entry: Entry) {
        let Some(writer) = &self.writer else {
            return;
        };
        match writer.send(entry) {
            Ok(()) => return,
            Err(Refused::Behind) => {
                warn!("Slow spots: recording stops: the disk does not keep up");
            }
            // The writer has logged why.
            Err(Refused::Ended) => {}
        }
        self.writer = None;
    }

    fn finish(&mut self) {
        self.report_missing_pictures();
        if let Some(writer) = self.writer.take() {
            writer.finish();
        }
    }

    fn report_missing_pictures(&mut self) {
        if !self.awaited_pictures.is_empty() {
            warn!(
                "Slow spots: no picture arrived for spot(s) {:?}",
                self.awaited_pictures
            );
            self.awaited_pictures.clear();
        }
    }
}

/// What the camera shows of the City.
#[derive(Clone, Copy, Debug, PartialEq)]
struct View {
    pose: Pose,
    window: UVec2,
}

#[derive(SystemParam)]
struct Sight<'w, 's> {
    state: Res<'w, State<AppState>>,
    city: CityWait<'w>,
    covers: Query<'w, 's, (), With<HomeCover>>,
    settings_open: Option<Res<'w, SettingsOpen>>,
    dialogs: Query<'w, 's, (), With<Dialog>>,
    windows: Query<'w, 's, &'static Window, With<PrimaryWindow>>,
    cameras: Query<'w, 's, (&'static OrbitCamera, &'static Transform)>,
}

impl Sight<'_, '_> {
    fn is_at_home(&self) -> bool {
        *self.state.get() == AppState::Home
    }

    fn camera(&self) -> Option<CameraPlace> {
        let (camera, place) = self.cameras.single().ok()?;
        Some(CameraPlace {
            eye: place.translation.to_array(),
            pose: pose_of(&camera.0),
        })
    }

    /// The view, while the City has loaded, nothing covers it and the window has the focus.
    fn view(&self) -> Option<View> {
        let covered =
            self.settings_open.is_some() || !self.covers.is_empty() || !self.dialogs.is_empty();
        if !self.is_at_home() || self.city.awaited() || covered {
            return None;
        }
        let window = self.windows.single().ok().filter(|window| window.focused)?;
        let size = window.resolution.physical_size();
        let pose = self.camera()?.pose;
        (size.min_element() >= SMALLEST_SIDE).then_some(View { pose, window: size })
    }
}

fn pose_of(orbit: &Orbit) -> Pose {
    Pose {
        focus: orbit.focus,
        yaw_deg: orbit.yaw.to_degrees().rem_euclid(360.0),
        pitch_deg: orbit.pitch.to_degrees(),
        distance_m: orbit.distance,
    }
}

/// Adds the recording of slow places, when `--slow-spots` asks for it.
pub(crate) fn add_slow_spots(app: &mut App, flags: &Flags) {
    let Some(request) = &flags.slow_spots else {
        return;
    };
    let recorder = match Recorder::start(request) {
        Ok(recorder) => recorder,
        Err(error) => {
            warn!("Slow spots: nothing is recorded, no writer thread: {error}");
            return;
        }
    };
    app.insert_resource(recorder).add_systems(
        Last,
        (
            (
                count_the_time_at_home,
                note_settings.run_if(resource_exists_and_changed::<Settings>),
                watch_the_frame,
            )
                .chain()
                .before(update_frame_count),
            finish_on_exit
                .in_set(OnAppExitSystems)
                .after(watch_the_frame),
        ),
    );
}

fn count_the_time_at_home(
    mut recorder: ResMut<Recorder>,
    state: Res<State<AppState>>,
    time: Res<Time<Real>>,
) {
    if *state.get() == AppState::Home {
        recorder.at_home += time.delta();
    }
}

fn note_settings(
    mut recorder: ResMut<Recorder>,
    settings: Res<Settings>,
    trace: Option<Res<DisplayTrace>>,
    wanted: Option<Res<WantedSize>>,
) {
    let display = settings.display();
    let preset = settings
        .preset_labels()
        .get(settings.preset())
        .map_or("unknown", String::as_str);
    let file = trace.map(|trace| PathBuf::from(&trace.settings_path));
    let in_force = format!(
        "revision = {}\ndisplay = {} {} vsync={}\ngraphics preset = {preset}\n\
         render scale = {}\n{}\nsettings file = {}",
        REVISION.unwrap_or("unknown"),
        display.mode,
        display.size,
        display.vsync,
        render_scale(wanted.as_deref()),
        row_lines(&settings),
        file.as_deref()
            .map_or("none".into(), |file| file.display().to_string()),
    );
    let elapsed_s = recorder.at_home.as_secs_f64();
    recorder.send(Entry::Settings(Box::new(SettingsNote {
        elapsed_s,
        in_force,
        file,
    })));
}

fn render_scale(wanted: Option<&WantedSize>) -> f32 {
    wanted.map_or(1.0, WantedSize::factor)
}

fn row_lines(settings: &Settings) -> String {
    NOTED_ROWS
        .map(|(name, key)| row_line(name, settings.game_value(key)))
        .join("\n")
}

/// A row's default is its own module's to know, so a row without a value is only said to be at it.
fn row_line(name: &str, stored: Option<&str>) -> String {
    let value = stored.unwrap_or("its default (not stored)");
    format!("{name} = {value}")
}

fn watch_the_frame(
    mut commands: Commands,
    mut recorder: ResMut<Recorder>,
    sight: Sight,
    time: Res<Time<Real>>,
    frames: Res<FrameCount>,
    game: Option<Res<HomeGame>>,
    wanted: Option<Res<WantedSize>>,
) {
    if !recorder.is_recording() {
        return;
    }
    let elapsed_s = recorder.at_home.as_secs_f64();
    let hour_after_dawn = game.map(|game| hour_after_dawn(game.sim.tick()));
    if sight.is_at_home() {
        recorder.send(Entry::Frame(CityFrame {
            index: frames.0,
            elapsed_s,
            took: time.delta(),
            camera: sight.camera(),
            hour_after_dawn,
        }));
    }
    let view = sight.view();
    let finding = recorder
        .watch
        .frame(time.delta(), view.map(|view| view.pose));
    let Some((finding, view)) = finding.zip(view) else {
        return;
    };
    recorder.places += 1;
    let place = Place {
        number: recorder.places,
        finding,
        pose: view.pose,
        elapsed_s,
        hour_after_dawn,
        window: view.window,
        render_scale: render_scale(wanted.as_deref()),
    };
    record_place(&mut commands, &mut recorder, place);
}

/// The City's day, which begins with its dawn, read as 24 hours.
fn hour_after_dawn(tick: HomeTick) -> f32 {
    tick_of_day(tick) as f32 * HOURS_PER_DAY / TICKS_PER_DAY as f32
}

/// The number of the place whose picture a screenshot takes.
#[derive(Component, Clone, Copy)]
struct PictureOf(u32);

/// Records a place now: its row, its shot file and the window's picture. Whoever calls decides
/// when.
fn record_place(commands: &mut Commands, recorder: &mut Recorder, place: Place) {
    info!(
        "Slow spot {}: {} at {:.1} fps",
        place.number, place.finding.reason, place.finding.fps
    );
    let number = place.number;
    recorder.send(Entry::Place(Box::new(place)));
    if recorder.takes_pictures() {
        recorder.awaited_pictures.push(number);
        commands
            .spawn((Screenshot::primary_window(), PictureOf(number)))
            .observe(take_picture);
    }
}

fn take_picture(
    mut captured: On<ScreenshotCaptured>,
    numbers: Query<&PictureOf>,
    mut recorder: ResMut<Recorder>,
) {
    let Ok(&PictureOf(number)) = numbers.get(captured.entity) else {
        return;
    };
    recorder
        .awaited_pictures
        .retain(|&awaited| awaited != number);
    let image = Box::new(std::mem::take(&mut captured.image));
    recorder.send(Entry::Picture { number, image });
}

/// The one time the game waits for the disk: so that nothing is lost as it quits.
fn finish_on_exit(mut recorder: ResMut<Recorder>, mut exits: MessageReader<AppExit>) {
    if exits.read().next().is_some() {
        recorder.finish();
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, path::Path, sync::mpsc::Receiver};

    use bevy::{
        asset::RenderAssetUsages,
        audio::AudioSource,
        ecs::system::RunSystemOnce,
        render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    };
    use gt_settings::{GameChoice, GameRow, GameRows, SetGameValue};

    use super::*;
    use crate::{
        capture::Shot,
        home::NewCity,
        tests::{FRAME, Scratch, close_the_window_in_last, launch_app_with, logged_by, tap},
    };

    fn city_in_view() -> World {
        let mut world = World::new();
        world.insert_resource(State::new(AppState::Home));
        world.spawn((Window::default(), PrimaryWindow));
        world.spawn((
            OrbitCamera(Orbit {
                yaw: -std::f32::consts::FRAC_PI_2,
                ..default()
            }),
            Transform::default(),
        ));
        world
    }

    fn look(sight: Sight) -> Option<View> {
        sight.view()
    }

    fn view(world: &mut World) -> Option<View> {
        world.run_system_once(look).unwrap()
    }

    fn set_focus(world: &mut World, focused: bool) {
        let mut windows = world.query::<&mut Window>();
        windows.single_mut(world).unwrap().focused = focused;
    }

    #[test]
    fn the_city_is_in_view_only_uncovered_and_with_the_window_focused() {
        let mut world = city_in_view();
        let seen = view(&mut world).expect("the City in view");
        assert_eq!(seen.window, UVec2::new(1280, 720));
        assert!((seen.pose.yaw_deg - 270.0).abs() < 1e-3);

        let cover = world.spawn(HomeCover).id();
        assert_eq!(view(&mut world), None, "loading");
        world.despawn(cover);

        world.insert_resource(SettingsOpen);
        assert_eq!(view(&mut world), None, "Settings");
        world.remove_resource::<SettingsOpen>();

        let pause = world.spawn(Dialog::default()).id();
        assert_eq!(view(&mut world), None, "Pause or another dialog");
        world.despawn(pause);

        world.insert_resource(NewCity::awaiting());
        assert_eq!(view(&mut world), None, "an awaited city");
        world.insert_resource(NewCity::showing());
        assert!(view(&mut world).is_some(), "a city that shows");

        set_focus(&mut world, false);
        assert_eq!(view(&mut world), None, "no focus");
        set_focus(&mut world, true);

        world.insert_resource(State::new(AppState::Match));
        assert_eq!(view(&mut world), None, "a battle");
    }

    #[test]
    fn the_hour_is_of_24_from_the_dawn() {
        assert_eq!(hour_after_dawn(0), 0.0);
        assert_eq!(hour_after_dawn(190), 19.0);
        assert_eq!(hour_after_dawn(TICKS_PER_DAY + 5), 0.5);
    }

    /// Live Home recording into the scratch folder's `spots`, with a save of its own and a window.
    fn recording_home(scratch: &Scratch) -> App {
        let save = scratch.0.join("save.ron");
        let spots = scratch.0.join("spots");
        let mut app = launch_app_with(
            scratch,
            &[
                "--home",
                "--new",
                "--home-save",
                save.to_str().unwrap(),
                "--slow-spots",
                spots.to_str().unwrap(),
            ],
            |app| {
                app.init_asset::<AudioSource>();
            },
        );
        app.world_mut().spawn((Window::default(), PrimaryWindow));
        app
    }

    /// Frames of 50 ms are 20 fps, under the limit.
    fn frames(app: &mut App, count: u32) {
        for _ in 0..count {
            app.update();
        }
    }

    /// The one folder of the runs under the scratch folder's `spots`.
    fn run_folder(scratch: &Scratch) -> PathBuf {
        let mut runs = fs::read_dir(scratch.0.join("spots")).unwrap();
        let run = runs.next().expect("a run").unwrap().path();
        assert!(runs.next().is_none(), "one run");
        run
    }

    /// Quits, which puts everything on disk, and gives the run's folder.
    fn quit(app: &mut App, scratch: &Scratch) -> PathBuf {
        app.world_mut().write_message(AppExit::Success);
        app.update();
        run_folder(scratch)
    }

    /// The index and the time, as written, of each row of `frames.csv`.
    fn frame_rows(run: &Path) -> Vec<(u32, String)> {
        let frames = fs::read_to_string(run.join("frames.csv")).unwrap();
        frames
            .lines()
            .map(|line| {
                let columns: Vec<&str> = line.split(',').collect();
                assert_eq!(columns.len(), 6, "{line}");
                (columns[0].parse().unwrap(), columns[1].to_owned())
            })
            .collect()
    }

    fn pictures_asked(app: &mut App) -> Vec<Entity> {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<PictureOf>>()
            .iter(world)
            .collect()
    }

    /// What the render world does with a screenshot it has taken.
    fn deliver_the_picture(app: &mut App) {
        let [entity] = pictures_asked(app)[..] else {
            panic!("one picture asked for");
        };
        let size = Extent3d {
            width: 16,
            height: 16,
            depth_or_array_layers: 1,
        };
        let image = Image::new_fill(
            size,
            TextureDimension::D2,
            &[30, 20, 10, 255],
            TextureFormat::Bgra8UnormSrgb,
            RenderAssetUsages::MAIN_WORLD,
        );
        app.world_mut()
            .trigger(ScreenshotCaptured { entity, image });
        app.world_mut().flush();
    }

    #[test]
    fn a_slow_city_leaves_its_frames_a_shot_and_a_picture_of_the_place() {
        let scratch = Scratch::new("slow-spots-run");
        let mut app = recording_home(&scratch);

        frames(&mut app, 200);
        deliver_the_picture(&mut app);
        assert!(
            app.world()
                .resource::<Recorder>()
                .awaited_pictures
                .is_empty()
        );
        let run = quit(&mut app, &scratch);

        let written = frame_rows(&run).len();
        // All but the first update or two, which are still loading.
        assert!(written >= 195, "{written}");
        let rows = fs::read_to_string(run.join("spots.csv")).unwrap();
        assert_eq!(rows.lines().count(), 2, "{rows}");
        assert!(rows.contains(",below,20.0,"), "{rows}");
        let shot = Shot::read(&run.join("spot-01.ron")).unwrap();
        assert_eq!(shot.size, UVec2::new(1280, 720));
        assert!(run.join("spot-01.png").exists());
    }

    #[test]
    fn a_picture_that_never_arrives_is_named_at_the_end() {
        let scratch = Scratch::new("slow-spots-no-picture");
        let mut app = recording_home(&scratch);
        frames(&mut app, 200);

        let log = logged_by(&scratch, || {
            app.world_mut().resource_mut::<Recorder>().finish();
        });

        assert!(log.contains("no picture arrived for spot(s) [1]"), "{log}");
    }

    #[test]
    fn a_window_closed_in_last_loses_no_frame() {
        let scratch = Scratch::new("slow-spots-closed");
        let mut app = recording_home(&scratch);
        frames(&mut app, 5);

        close_the_window_in_last(&mut app);
        app.update();

        let frames_done = app.world().resource::<FrameCount>().0;
        let rows = frame_rows(&run_folder(&scratch));
        let (last, _) = rows.last().expect("rows");
        assert_eq!(*last, frames_done - 1);
    }

    #[test]
    fn a_battle_between_two_visits_takes_no_time_in_the_record() {
        let scratch = Scratch::new("slow-spots-battle");
        let mut app = recording_home(&scratch);
        frames(&mut app, 20);

        tap(&mut app, KeyCode::F9);
        assert_eq!(
            *app.world().resource::<State<AppState>>().get(),
            AppState::Match
        );
        frames(&mut app, 100);
        tap(&mut app, KeyCode::F9);
        assert_eq!(
            *app.world().resource::<State<AppState>>().get(),
            AppState::Home
        );
        frames(&mut app, 200);
        let run = quit(&mut app, &scratch);

        let rows = frame_rows(&run);
        assert!(
            rows.windows(2).any(|pair| pair[1].0 - pair[0].0 > 100),
            "the battle has no rows"
        );
        for pair in rows.windows(2) {
            let seconds = |row: &(u32, String)| row.1.parse::<f64>().unwrap();
            let gap = seconds(&pair[1]) - seconds(&pair[0]);
            assert!((gap - FRAME.as_secs_f64()).abs() < 1e-3, "{gap}");
        }
        let spots = fs::read_to_string(run.join("spots.csv")).unwrap();
        let spot_s = spots.lines().nth(1).unwrap().split(',').nth(1).unwrap();
        assert!(rows.iter().any(|(_, time)| time == spot_s), "{spot_s}");
    }

    /// A recorder whose writer takes nothing, with `room` for that many entries.
    fn held_recorder(room: usize) -> (Recorder, Receiver<Entry>) {
        let (writer, entries) = Writer::held_by_the_test(room);
        (Recorder::with_writer(25, writer), entries)
    }

    #[test]
    fn settings_are_noted_on_the_clock_of_home() {
        let scratch = Scratch::new("slow-spots-settings-clock");
        let mut app = recording_home(&scratch);
        let (mut recorder, entries) = held_recorder(1);
        recorder.at_home = Duration::from_secs(7);
        app.world_mut().insert_resource(recorder);

        app.world_mut().run_system_once(note_settings).unwrap();

        let Ok(Entry::Settings(note)) = entries.try_recv() else {
            panic!("the settings are noted");
        };
        assert_eq!(note.elapsed_s, 7.0);
    }

    fn a_frame() -> Entry {
        Entry::Frame(CityFrame {
            index: 0,
            elapsed_s: 0.0,
            took: Duration::ZERO,
            camera: None,
            hour_after_dawn: None,
        })
    }

    /// The City in view, with a recorder whose entries the test takes.
    fn watched_city() -> (World, Receiver<Entry>) {
        let mut world = city_in_view();
        let (recorder, entries) = held_recorder(8);
        world.insert_resource(recorder);
        world.insert_resource(FrameCount(0));
        world.insert_resource(Time::<Real>::default());
        (world, entries)
    }

    fn watched_frame(world: &mut World, entries: &Receiver<Entry>) -> CityFrame {
        world.run_system_once(watch_the_frame).unwrap();
        let Ok(Entry::Frame(frame)) = entries.try_recv() else {
            panic!("the frame is handed over");
        };
        assert!(entries.try_recv().is_err(), "one entry a frame");
        frame
    }

    fn move_the_camera(world: &mut World, focus: [f32; 3], eye: [f32; 3]) {
        let mut cameras = world.query::<(&mut OrbitCamera, &mut Transform)>();
        let (mut camera, mut place) = cameras.single_mut(world).unwrap();
        camera.0.focus = focus;
        place.translation = Vec3::from_array(eye);
    }

    #[test]
    fn a_jump_of_the_camera_gives_two_frames_with_both_places() {
        let (mut world, entries) = watched_city();
        let places = [
            ([1.0, 2.0, 3.0], [4.0, 5.0, 6.0]),
            ([700.0, 8.0, -900.0], [710.0, 80.0, -890.0]),
        ];

        let seen = places.map(|(focus, eye)| {
            move_the_camera(&mut world, focus, eye);
            world
                .resource_mut::<Time<Real>>()
                .advance_by(Duration::from_millis(20));
            watched_frame(&mut world, &entries)
        });

        for (frame, (focus, eye)) in seen.into_iter().zip(places) {
            let camera = frame.camera.expect("a camera");
            assert_eq!((camera.pose.focus, camera.eye), (focus, eye));
            assert_eq!(frame.took, Duration::from_millis(20));
        }
    }

    #[test]
    fn a_frame_without_a_camera_is_still_handed_over() {
        let (mut world, entries) = watched_city();
        let mut cameras = world.query_filtered::<Entity, With<OrbitCamera>>();
        let camera = cameras.single(&world).unwrap();
        world.despawn(camera);

        assert_eq!(watched_frame(&mut world, &entries).camera, None);
    }

    #[test]
    fn a_covered_city_still_hands_over_its_frames() {
        let (mut world, entries) = watched_city();
        world.insert_resource(SettingsOpen);
        world.spawn(HomeCover);

        assert!(watched_frame(&mut world, &entries).camera.is_some());
    }

    #[test]
    fn every_frame_row_has_its_track_row_on_disk_after_quit() {
        let scratch = Scratch::new("slow-spots-track-run");
        let mut app = recording_home(&scratch);
        frames(&mut app, 20);
        let run = quit(&mut app, &scratch);

        let track = fs::read_to_string(run.join("track.csv")).unwrap();
        let times: Vec<&str> = track
            .lines()
            .skip(1)
            .map(|row| row.split(',').next().unwrap())
            .collect();
        let frame_times: Vec<String> = frame_rows(&run).into_iter().map(|(_, time)| time).collect();
        assert!(!times.is_empty(), "City frames");
        assert_eq!(times, frame_times);
        let last: Vec<&str> = track.lines().last().unwrap().split(',').collect();
        assert!(last.iter().all(|column| !column.is_empty()), "{last:?}");
    }

    fn choose(app: &mut App, key: &str, value: &str) {
        app.world_mut().write_message(SetGameValue {
            key: key.to_owned(),
            value: value.to_owned(),
        });
        frames(app, 20);
    }

    /// The time of each block of `settings.txt`, and the block.
    fn settings_blocks(run: &Path) -> Vec<(f64, String)> {
        let settings = fs::read_to_string(run.join("settings.txt")).unwrap();
        settings
            .split("# in force from ")
            .skip(1)
            .map(|block| {
                let (time, rest) = block.split_once(" s\n").unwrap();
                (time.parse().unwrap(), rest.to_owned())
            })
            .collect()
    }

    #[test]
    fn a_setting_changed_during_play_is_noted_once_with_its_time() {
        let scratch = Scratch::new("slow-spots-changed-setting");
        let mut app = recording_home(&scratch);
        frames(&mut app, 20);
        choose(&mut app, "gfx_leaf_shadows", "soft");
        choose(&mut app, "gfx_leaf_shadows", "soft");
        choose(&mut app, "gfx_scale", "2");
        let run = quit(&mut app, &scratch);

        let blocks = settings_blocks(&run);
        let [(first_s, first), (second_s, second), (third_s, third)] = &blocks[..] else {
            panic!("three blocks, got {blocks:?}");
        };
        assert!(first_s < second_s && second_s < third_s, "{blocks:?}");
        for line in [
            "vsync=true",
            "render scale = 1\n",
            "leaf shadows = its default (not stored)",
            "clouds = its default (not stored)",
            "gardens = its default (not stored)",
            "antialiasing = its default (not stored)",
        ] {
            assert!(first.contains(line), "{line}: {first}");
        }
        assert!(second.contains("\nleaf shadows = soft\n"), "{second}");
        assert!(third.contains("\nrender scale = 2\n"), "{third}");
    }

    /// A key that is no row's would be noted as never stored for good.
    #[test]
    fn every_noted_row_is_one_the_game_registers() {
        let scratch = Scratch::new("slow-spots-noted-rows");
        let mut app = recording_home(&scratch);
        app.update();
        let mut rows = app.world_mut().resource_mut::<GameRows>();

        for (_, key) in NOTED_ROWS {
            let choice = GameChoice {
                value: "again".to_owned(),
                label: "Again".to_owned(),
            };
            let again = GameRow {
                key: key.to_owned(),
                label: "Again".to_owned(),
                choices: vec![choice],
                default: "again".to_owned(),
            };
            let refusal = rows.register_game_row(again).expect_err(key);
            assert!(refusal.contains("already registered"), "{refusal}");
        }
    }

    #[test]
    fn a_disk_that_does_not_keep_up_ends_the_recording_with_one_warning() {
        let scratch = Scratch::new("slow-spots-behind");
        let (mut recorder, _entries) = held_recorder(1);

        let log = logged_by(&scratch, || {
            for _ in 0..3 {
                recorder.send(a_frame());
            }
        });

        assert!(!recorder.is_recording());
        assert_eq!(log.matches("does not keep up").count(), 1, "{log}");
    }

    #[test]
    fn a_writer_that_has_ended_stops_the_recording_and_the_game_goes_on() {
        let scratch = Scratch::new("slow-spots-ended");
        let mut app = recording_home(&scratch);
        let (recorder, entries) = held_recorder(1);
        drop(entries);
        app.world_mut().insert_resource(recorder);

        frames(&mut app, 200);

        assert!(!app.world().resource::<Recorder>().is_recording());
        assert!(pictures_asked(&mut app).is_empty());
    }

    #[test]
    fn no_picture_is_asked_for_once_pictures_have_stopped() {
        let scratch = Scratch::new("slow-spots-no-more");
        let mut app = recording_home(&scratch);
        let (recorder, _entries) = held_recorder(1024);
        recorder.writer.as_ref().unwrap().stop_pictures();
        app.world_mut().insert_resource(recorder);

        frames(&mut app, 200);

        assert_eq!(app.world().resource::<Recorder>().places, 1);
        assert!(pictures_asked(&mut app).is_empty());
    }

    #[test]
    fn without_the_flag_nothing_is_added() {
        let scratch = Scratch::new("slow-spots-off");
        let save = scratch.0.join("save.ron");
        let mut app = launch_app_with(
            &scratch,
            &["--home", "--new", "--home-save", save.to_str().unwrap()],
            |_| {},
        );

        // A system of the recorder's that ran without it would panic here.
        app.update();
        app.world_mut().write_message(AppExit::Success);
        app.update();

        assert!(!app.world().contains_resource::<Recorder>());
    }
}
