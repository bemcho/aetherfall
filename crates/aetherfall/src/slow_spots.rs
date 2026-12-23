//! `--slow-spots DIR`: the game records where the City is slow. Each run has a folder of its own
//! with every City frame (`frames.csv`, as TraceLab and HitchLab read it), and for each slow place a
//! row in `spots.csv`, a shot file that `--capture` films and a picture of the window. Without the
//! flag nothing is added to the app.
//!
//! `gt_playtest`'s frame trace is not used: an app holds one, which is `--trace-frames`', and it
//! allocates and flushes on the main thread for every row.

mod folder;
mod watch;

use std::{path::PathBuf, time::SystemTime};

use af_home::time::tick_of_day;
use bevy::{
    app::OnAppExitSystems,
    diagnostic::{FrameCount, update_frame_count},
    ecs::system::SystemParam,
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured},
    window::PrimaryWindow,
};
use gt_camera::OrbitCamera;
use gt_settings::{Dialog, Settings, SettingsOpen};

use crate::{
    AppState, DisplayTrace,
    args::{Flags, SlowSpotsRequest},
    capture::{Pose, REVISION},
    home::{CityWait, driver::HomeGame},
    present::WantedSize,
    scene::HomeCover,
};
use folder::{Entry, FrameRow, Place, Refused, SettingsNote, Writer};
use watch::Watch;

/// A shot file takes no side shorter than this; a minimised window has none at all.
const SMALLEST_SIDE: u32 = 16;

/// What one run has recorded, and its way to disk.
#[derive(Resource)]
struct Recorder {
    watch: Watch,
    /// `None` once recording has stopped.
    writer: Option<Writer>,
    places: u32,
}

impl Recorder {
    fn start(request: &SlowSpotsRequest) -> std::io::Result<Self> {
        Ok(Self {
            watch: Watch::new(request.below_fps),
            writer: Some(Writer::start(request.dir.clone(), SystemTime::now())?),
            places: 0,
        })
    }

    fn is_recording(&self) -> bool {
        self.writer.is_some()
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
        if let Some(writer) = self.writer.take() {
            writer.finish();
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

    fn camera_height_y(&self) -> f32 {
        self.cameras
            .single()
            .map_or(0.0, |(_, place)| place.translation.y)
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
        let (camera, _) = self.cameras.single().ok()?;
        (size.min_element() >= SMALLEST_SIDE).then(|| View {
            pose: Pose {
                focus: camera.0.focus,
                yaw_deg: camera.0.yaw.to_degrees().rem_euclid(360.0),
                pitch_deg: camera.0.pitch.to_degrees(),
                distance_m: camera.0.distance,
            },
            window: size,
        })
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

fn note_settings(
    mut recorder: ResMut<Recorder>,
    settings: Res<Settings>,
    time: Res<Time<Real>>,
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
         render scale = {}\nsettings file = {}",
        REVISION.unwrap_or("unknown"),
        display.mode,
        display.size,
        display.vsync,
        render_scale(wanted.as_deref()),
        file.as_deref()
            .map_or("none".into(), |file| file.display().to_string()),
    );
    recorder.send(Entry::Settings(Box::new(SettingsNote {
        elapsed_s: time.elapsed_secs_f64(),
        in_force,
        file,
    })));
}

fn render_scale(wanted: Option<&WantedSize>) -> f32 {
    wanted.map_or(1.0, WantedSize::factor)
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
    let elapsed_s = time.elapsed_secs_f64();
    if sight.is_at_home() {
        recorder.send(Entry::Frame(FrameRow {
            index: frames.0,
            elapsed_s,
            camera_height_y: sight.camera_height_y(),
        }));
    }
    let view = sight.view();
    let finding = recorder
        .watch
        .frame(time.delta_secs_f64(), view.map(|view| view.pose));
    let Some((finding, view)) = finding.zip(view) else {
        return;
    };
    recorder.places += 1;
    let place = Place {
        number: recorder.places,
        finding,
        pose: view.pose,
        elapsed_s,
        tick_of_day: game.map(|game| tick_of_day(game.sim.tick())),
        window: view.window,
        render_scale: render_scale(wanted.as_deref()),
    };
    record_place(&mut commands, &mut recorder, place);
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
    recorder.send(Entry::Place(Box::new(place)));
    commands
        .spawn((Screenshot::primary_window(), PictureOf(place.number)))
        .observe(take_picture);
}

fn take_picture(
    mut captured: On<ScreenshotCaptured>,
    numbers: Query<&PictureOf>,
    mut recorder: ResMut<Recorder>,
) {
    let Ok(&PictureOf(number)) = numbers.get(captured.entity) else {
        return;
    };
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
    use std::{fs, path::Path};

    use bevy::ecs::system::RunSystemOnce;
    use gt_camera::Orbit;

    use super::*;
    use crate::{
        capture::Shot,
        tests::{Scratch, launch_app_with},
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

        set_focus(&mut world, false);
        assert_eq!(view(&mut world), None, "no focus");
        set_focus(&mut world, true);

        world.insert_resource(State::new(AppState::Match));
        assert_eq!(view(&mut world), None, "a battle");
    }

    /// The one folder of the runs under `parent`.
    fn run_folder(parent: &Path) -> PathBuf {
        let mut runs = fs::read_dir(parent).unwrap();
        let run = runs.next().expect("a run").unwrap().path();
        assert!(runs.next().is_none(), "one run");
        run
    }

    #[test]
    fn a_slow_city_leaves_its_frames_and_a_shot_of_the_place() {
        let scratch = Scratch::new("slow-spots-run");
        let save = scratch.0.join("save.ron");
        let spots = scratch.0.join("spots");
        let mut app = launch_app_with(
            &scratch,
            &[
                "--home",
                "--new",
                "--home-save",
                save.to_str().unwrap(),
                "--slow-spots",
                spots.to_str().unwrap(),
            ],
            |_| {},
        );
        app.world_mut().spawn((Window::default(), PrimaryWindow));

        // Frames of 50 ms are 20 fps, under the limit, for ten seconds.
        for _ in 0..200 {
            app.update();
        }
        app.world_mut().write_message(AppExit::Success);
        app.update();

        let run = run_folder(&spots);
        let frames = fs::read_to_string(run.join("frames.csv")).unwrap();
        // All but the first update or two, which are still loading.
        assert!(frames.lines().count() >= 195, "{}", frames.lines().count());
        assert!(frames.lines().all(|line| line.split(',').count() == 6));
        let rows = fs::read_to_string(run.join("spots.csv")).unwrap();
        assert_eq!(rows.lines().count(), 2, "{rows}");
        assert!(rows.contains(",below,20.0,"), "{rows}");
        let shot = Shot::read(&run.join("spot-01.ron")).unwrap();
        assert_eq!(shot.size, UVec2::new(1280, 720));
    }

    #[test]
    fn without_the_flag_nothing_is_added() {
        let scratch = Scratch::new("slow-spots-off");
        let app = launch_app_with(&scratch, &[], |_| {});

        assert!(!app.world().contains_resource::<Recorder>());
    }
}
