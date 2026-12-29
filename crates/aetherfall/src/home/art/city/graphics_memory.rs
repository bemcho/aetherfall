//! The game's graphics memory in the log, from the readings `gt_stream` takes: when Home comes
//! into view, when the gardens are fitted, and the most of them at quit. The driver's budget is the
//! one of its first reading, as `gt_stream` shows no later one.

use bevy::prelude::*;
use bevy::{
    pbr::{MeshInputUniform, MeshUniform},
    render::{
        ExtractSchedule, MainWorld, RenderApp,
        batching::gpu_preprocessing::BatchedInstanceBuffers,
        mesh::allocator::{ElementClass, MeshAllocator},
        renderer::RenderDevice,
        slab_allocator::SlabItemLayout,
    },
};
use gt_stream::{StreamedModels, VramReading};

use super::{CityUpdate, NewCity};
use crate::{AppState, scene::HomeCover};

/// `gt_stream` reads the driver once a second: a line waits for a reading taken after its
/// moment.
const READING_SETTLES_S: f32 = 1.5;
const MIB: u64 = 1 << 20;
/// Ends a line that quitting writes before a reading taken after its moment is sure to be in.
const EARLY_READING: &str = " reading=may-be-before-the-moment";

/// A moment whose graphics memory goes into the log.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::home::art) enum MemoryMoment {
    HomeShown,
    /// The gardens of the row's `quality` stand, their own meshes and textures taking
    /// `plant_bytes`.
    GardensFitted {
        quality: &'static str,
        plant_bytes: u64,
    },
}

impl MemoryMoment {
    fn named(self) -> String {
        match self {
            Self::HomeShown => "home-shown".to_owned(),
            Self::GardensFitted {
                quality,
                plant_bytes,
            } => format!(
                "gardens-fitted quality={quality} plants_mib={}",
                plant_bytes / MIB
            ),
        }
    }
}

/// The lines still to write, and the most memory the driver has reported in use.
#[derive(Resource, Default)]
pub(super) struct MemoryLog {
    sample: usize,
    followup: Option<f32>,
    /// Each with the time from which its reading is fresh.
    due: Vec<(f32, MemoryMoment)>,
    peak: Option<u64>,
    told_silent: bool,
}

impl MemoryLog {
    fn note(&mut self, moment: MemoryMoment, now_s: f32) {
        self.due.push((now_s + READING_SETTLES_S, moment));
    }

    /// The lines of the moments whose reading is fresh by `now_s`.
    fn due_lines(
        &mut self,
        usage: Option<u64>,
        first: Option<VramReading>,
        now_s: f32,
    ) -> Vec<String> {
        self.take_lines(usage, first, now_s, now_s)
    }

    /// Writes at `now_s` the lines of the moments whose reading is fresh by `until_s`. One
    /// whose reading is not yet fresh at `now_s` says so.
    fn take_lines(
        &mut self,
        usage: Option<u64>,
        first: Option<VramReading>,
        now_s: f32,
        until_s: f32,
    ) -> Vec<String> {
        self.peak = self.peak.max(usage);
        let taken = |(from_s, _): &(f32, MemoryMoment)| *from_s <= until_s;
        if !self.due.iter().any(taken) {
            return Vec::new();
        }
        let Some(usage) = usage else {
            self.due.retain(|due| !taken(due));
            return self.tell_silence();
        };
        // The budget and the card's size come with the first reading `gt_stream` takes in,
        // which waits until nothing is uploading.
        let Some(first) = first else {
            return Vec::new();
        };
        let (now, later): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.due).into_iter().partition(taken);
        self.due = later;
        now.into_iter()
            .map(|(from_s, moment)| {
                let written = line(&moment.named(), "use_mib", usage, first);
                if from_s <= now_s {
                    written
                } else {
                    written + EARLY_READING
                }
            })
            .collect()
    }

    /// What is left to write when the game quits: the lines still waiting, then the peak.
    fn closing_lines(
        &mut self,
        usage: Option<u64>,
        first: Option<VramReading>,
        now_s: f32,
    ) -> Vec<String> {
        let mut lines = self.take_lines(usage, first, now_s, f32::INFINITY);
        match (self.peak, first) {
            (Some(peak), Some(first)) => lines.push(line("quit", "peak_mib", peak, first)),
            (None, _) => lines.extend(self.tell_silence()),
            (Some(_), None) => {}
        }
        lines
    }

    fn tell_silence(&mut self) -> Vec<String> {
        if std::mem::replace(&mut self.told_silent, true) {
            return Vec::new();
        }
        vec!["Home: graphics memory is not reported by the driver".to_owned()]
    }
}

fn line(moment: &str, amount: &str, bytes: u64, first: VramReading) -> String {
    format!(
        "Home: graphics memory moment={moment} {amount}={} first_budget_mib={} card_mib={}",
        bytes / MIB,
        first.budget / MIB,
        first.card / MIB
    )
}

pub(super) fn add(app: &mut App) {
    if let Some(render) = app.get_sub_app_mut(RenderApp) {
        render.add_systems(ExtractSchedule, inspect_garden_buffers);
    }
    app.add_message::<MemoryMoment>()
        .init_resource::<MemoryLog>()
        .add_systems(Update, tell_that_home_shows.after(CityUpdate))
        // A closed window's `AppExit` comes in `Last` too, and no update follows it.
        .add_systems(Last, write_memory_lines.after(bevy::app::OnAppExitSystems));
}

/// Notes each time Home comes into view: the city shows and no loading cover is up.
fn tell_that_home_shows(
    state: Res<State<AppState>>,
    city: Res<NewCity>,
    covers: Query<(), With<HomeCover>>,
    mut told: Local<bool>,
    mut moments: MessageWriter<MemoryMoment>,
) {
    let shows = *state.get() == AppState::Home && city.shows() && covers.is_empty();
    if shows && !*told {
        moments.write(MemoryMoment::HomeShown);
    }
    *told = shows;
}

fn write_memory_lines(
    mut moments: MessageReader<MemoryMoment>,
    mut exits: MessageReader<AppExit>,
    models: Option<Res<StreamedModels>>,
    time: Res<Time<Real>>,
    mut log: ResMut<MemoryLog>,
) {
    let now_s = time.elapsed_secs();
    for &moment in moments.read() {
        log.note(moment, now_s);
    }
    let usage = models.as_ref().and_then(|models| models.driver_usage());
    let first = models.as_ref().and_then(|models| models.first_reading());
    let lines = if exits.read().next().is_some() {
        log.closing_lines(usage, first, now_s)
    } else {
        log.due_lines(usage, first, now_s)
    };
    if !lines.is_empty() || log.followup.is_some_and(|at| now_s >= at) {
        log.sample += 1;
        log.followup = (!lines.is_empty()).then_some(now_s + 8.0);
        info!("Garden audit moment={} driver={usage:?}", log.sample);
    }
    for line in lines {
        info!("{line}");
    }
}

// Temporary allocation census for the R13 switch. Remove after the measurement.
fn inspect_garden_buffers(
    main: Res<MainWorld>,
    device: Res<RenderDevice>,
    meshes: Res<MeshAllocator>,
    batches: Option<Res<BatchedInstanceBuffers<MeshUniform, MeshInputUniform>>>,
    mut last: Local<usize>,
) {
    use std::collections::BTreeMap;
    let id = main.resource::<MemoryLog>().sample;
    if *last == id {
        return;
    }
    *last = id;
    let server = main.resource::<AssetServer>();
    let mut usage = BTreeMap::new();
    for (key, &slab) in &meshes.key_to_slab {
        let Some(slice) = meshes.slab_allocation_slice(key, slab) else {
            continue;
        };
        let path = server.get_path(key.mesh_id);
        let file = path.as_ref().and_then(|p| p.path().to_str()).unwrap_or("");
        let category = if file.starts_with("species/close/") {
            "close"
        } else if file.starts_with("species/") {
            "base"
        } else if file.starts_with("far/") {
            "far"
        } else if file.starts_with("replacements/") {
            "replacement"
        } else if file.is_empty() {
            "runtime"
        } else {
            "city"
        };
        let entry = usage.entry((slab, category)).or_insert((0usize, 0u64));
        entry.0 += 1;
        entry.1 += slice.range.len() as u64 * meshes.slabs[&slab].element_layout().size();
    }
    info!(
        "Garden audit slabs id={id} bytes={} count={} meshes={} images={}",
        meshes.slabs_size(),
        meshes.slab_count(),
        main.resource::<Assets<Mesh>>().len(),
        main.resource::<Assets<Image>>().len()
    );
    for ((slab, category), (count, live)) in usage {
        let buffer = &meshes.slabs[&slab];
        let kind = match buffer.element_class() {
            ElementClass::Vertex => "vertex",
            ElementClass::Index => "index",
            _ => "other",
        };
        info!(
            "Garden audit mesh id={id} slab={slab} kind={kind} stride={} bytes={} group={category} count={count} live={live}",
            buffer.element_layout().size(),
            buffer.buffer_size()
        );
    }
    if let Some(batches) = batches {
        let current = batches
            .current_input_buffer
            .buffer()
            .buffer()
            .map_or(0, |b| b.size());
        let previous = batches
            .previous_input_buffer
            .buffer()
            .map_or(0, |b| b.size());
        let phase: u64 = batches
            .phase_instance_buffers
            .values()
            .map(|p| p.data_buffer.buffer().map_or(0, |b| b.size()))
            .sum();
        info!("Garden audit batches id={id} current={current} previous={previous} phase={phase}");
    }
    let Some(report) = device.wgpu_device().generate_allocator_report() else {
        return;
    };
    info!(
        "Garden audit heap id={id} allocated={} reserved={} blocks={} allocations={}",
        report.total_allocated_bytes,
        report.total_reserved_bytes,
        report.blocks.len(),
        report.allocations.len()
    );
    for (block, entry) in report.blocks.iter().enumerate() {
        let allocations = &report.allocations[entry.allocations.clone()];
        let mut groups = BTreeMap::new();
        let mut live = 0;
        for allocation in allocations {
            let total = groups
                .entry(allocation.name.as_str())
                .or_insert((0usize, 0u64));
            total.0 += 1;
            total.1 += allocation.size;
            live += allocation.size;
        }
        info!(
            "Garden audit block id={id} block={block} bytes={} live={live} count={}",
            entry.size,
            allocations.len()
        );
        for (name, (count, bytes)) in groups {
            if bytes >= MIB {
                info!(
                    "Garden audit allocation id={id} block={block} bytes={bytes} count={count} name={name}"
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use bevy::{ecs::schedule::SingleThreadedExecutor, state::app::StatesPlugin};

    use super::*;
    use crate::{
        home::{driver::HomeLook, layout::builtin_table, text::HomeText},
        tests::{Scratch, close_the_window_in_last, logged_by},
    };

    const GIB: u64 = 1 << 30;
    const SILENCE: &str = "Home: graphics memory is not reported by the driver";

    fn first() -> Option<VramReading> {
        Some(VramReading {
            budget: 5 * GIB,
            usage: GIB,
            card: 6 * GIB,
        })
    }

    fn noted_home() -> MemoryLog {
        let mut log = MemoryLog::default();
        log.note(MemoryMoment::HomeShown, 10.0);
        log
    }

    #[test]
    fn a_line_waits_for_a_fresh_reading_and_names_use_budget_and_card() {
        let mut log = noted_home();
        assert!(log.due_lines(Some(2 * GIB), first(), 11.0).is_empty());
        assert_eq!(
            log.due_lines(Some(2 * GIB), first(), 11.5),
            [
                "Home: graphics memory moment=home-shown use_mib=2048 first_budget_mib=5120 \
                 card_mib=6144"
            ]
        );
        assert!(log.due_lines(Some(2 * GIB), first(), 12.0).is_empty());
    }

    #[test]
    fn a_fitted_quality_is_named_with_the_bytes_of_its_plants() {
        let mut log = MemoryLog::default();
        let fitted = MemoryMoment::GardensFitted {
            quality: "ultra",
            plant_bytes: 300 * MIB,
        };
        log.note(fitted, 0.0);
        assert_eq!(
            log.due_lines(Some(3 * GIB), first(), 2.0),
            [
                "Home: graphics memory moment=gardens-fitted quality=ultra plants_mib=300 \
                 use_mib=3072 first_budget_mib=5120 card_mib=6144"
            ]
        );
    }

    #[test]
    fn a_line_waits_for_the_reading_that_has_the_budget() {
        let mut log = noted_home();
        assert!(log.due_lines(Some(GIB), None, 12.0).is_empty());
        assert_eq!(log.due_lines(Some(GIB), first(), 13.0).len(), 1);
    }

    #[test]
    fn a_driver_that_reports_nothing_is_told_once() {
        let mut log = noted_home();
        assert_eq!(log.due_lines(None, None, 12.0), [SILENCE]);
        log.note(MemoryMoment::HomeShown, 20.0);
        assert!(log.due_lines(None, None, 22.0).is_empty());
        assert!(log.closing_lines(None, None, 22.0).is_empty());
        assert_eq!(noted_home().closing_lines(None, None, 10.2), [SILENCE]);
    }

    #[test]
    fn the_quit_line_has_the_most_use_seen_after_the_lines_still_waiting() {
        let mut log = MemoryLog::default();
        assert!(log.due_lines(Some(4 * GIB), first(), 1.0).is_empty());
        log.note(MemoryMoment::HomeShown, 2.0);
        assert_eq!(
            log.closing_lines(Some(2 * GIB), first(), 3.5),
            [
                "Home: graphics memory moment=home-shown use_mib=2048 first_budget_mib=5120 \
                 card_mib=6144",
                "Home: graphics memory moment=quit peak_mib=4096 first_budget_mib=5120 \
                 card_mib=6144",
            ]
        );
    }

    #[test]
    fn a_line_written_at_quit_says_when_its_reading_may_be_older_than_its_moment() {
        for (quit_s, mark) in [(11.4, " reading=may-be-before-the-moment"), (11.5, "")] {
            let lines = noted_home().closing_lines(Some(2 * GIB), first(), quit_s);
            let home_shown = format!(
                "Home: graphics memory moment=home-shown use_mib=2048 first_budget_mib=5120 \
                 card_mib=6144{mark}"
            );
            assert_eq!(lines.first(), Some(&home_shown), "quit at {quit_s} s");
        }
    }

    /// The city's systems as the game wires them, over a made-up city that is not asked for
    /// in the menu, with the driver's first reading taken in.
    fn city_app_with_a_reading() -> App {
        let mut models = StreamedModels::new(GIB);
        models.note_usage(2 * GIB, 5 * GIB);
        let taken = models.apply_reading(first().expect("a reading"), None, 0.0);
        assert!(taken, "nothing uploads");
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .insert_state(AppState::Menu)
            .insert_resource(NewCity::awaiting())
            .insert_resource(HomeLook {
                table: builtin_table(),
                text: HomeText::builtin().expect("the built-in text"),
            })
            .insert_resource(models);
        super::super::add(&mut app);
        // The line must come on this thread, where `logged_by` listens.
        app.edit_schedule(Last, |schedule| {
            schedule.set_executor(SingleThreadedExecutor::new());
        });
        app
    }

    #[test]
    fn closing_the_window_writes_the_peak_through_the_citys_own_wiring() {
        let scratch = Scratch::new("city-memory-window-close");
        let mut app = city_app_with_a_reading();
        app.update();

        close_the_window_in_last(&mut app);
        // The app ends after this update.
        let log = logged_by(&scratch, || app.update());

        let quit = "Home: graphics memory moment=quit peak_mib=2048 first_budget_mib=5120 \
                    card_mib=6144";
        assert_eq!(log.matches(quit).count(), 1, "{log}");
    }

    fn noted(app: &mut App) -> usize {
        app.world_mut()
            .resource_mut::<Messages<MemoryMoment>>()
            .drain()
            .count()
    }

    fn enter(app: &mut App, state: AppState) {
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(state);
        app.update();
    }

    #[test]
    fn home_is_noted_each_time_it_comes_into_view() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .insert_state(AppState::Home)
            .insert_resource(NewCity::showing())
            .add_message::<MemoryMoment>()
            .add_systems(Update, tell_that_home_shows);
        let cover = app.world_mut().spawn(HomeCover).id();
        app.update();
        assert_eq!(noted(&mut app), 0, "under the loading cover");

        app.world_mut().despawn(cover);
        app.update();
        assert_eq!(noted(&mut app), 1);
        app.update();
        assert_eq!(noted(&mut app), 0, "it stays in view");

        enter(&mut app, AppState::Menu);
        enter(&mut app, AppState::Home);
        assert_eq!(noted(&mut app), 1, "a new visit");
    }
}
