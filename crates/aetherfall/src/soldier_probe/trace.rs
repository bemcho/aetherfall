//! CSV output for per-frame soldier probe evidence.

use std::{
    fmt::Display,
    io::{self, Write},
    time::Duration,
};

use bevy::{diagnostic::DiagnosticsStore, platform::time::Instant};

const COLUMNS: &str = concat!(
    "frame_index,elapsed_s,trial,age_s,tick,frame_ms,pose_ms,solver_ms,gpu_ms,gpu_fresh,",
    "steps,dropped_steps,activation,active_rigs,bodies,joints,settled,sleeping,",
    "max_gap_m,penetration_m,peak_spin_rad_s,ready_rigs,visible_probe_rigs,",
    "cpu_visible_triangles,gpu_clipper_primitives_out,draw_calls,width,height,present_mode"
);

pub(super) fn write_header(writer: &mut impl Write) -> io::Result<()> {
    writeln!(writer, "{COLUMNS}")
}

/// Create one sampler per trial. GPU queries can arrive on different frames.
#[derive(Default)]
pub(super) struct TrialDiagnostics {
    last_gpu: Option<Instant>,
    last_clipper: Option<Instant>,
}

impl TrialDiagnostics {
    pub(super) fn sample_into(&mut self, store: &DiagnosticsStore, row: &mut FrameRow<'_>) {
        row.gpu_ms = fresh_total(store, "elapsed_gpu", &mut self.last_gpu)
            // Smaller readings round to the protocol's absent value at five decimals.
            .filter(|ms| *ms >= 0.000_005);
        row.gpu_fresh = row.gpu_ms.is_some();
        row.gpu_clipper_primitives_out =
            fresh_total(store, "clipper_primitives_out", &mut self.last_clipper);
    }
}

fn fresh_total(store: &DiagnosticsStore, counter: &str, last: &mut Option<Instant>) -> Option<f64> {
    // Match gt_gpu's render/<pass>/<counter>. Nested spans overlap their parents.
    let passes = || {
        store.iter().filter(move |pass| {
            pass.path()
                .as_str()
                .strip_prefix("render/")
                .and_then(|path| path.split_once('/'))
                .is_some_and(|(name, metric)| !name.is_empty() && metric == counter)
        })
    };
    let newest = passes()
        .filter_map(|pass| pass.measurement().map(|m| m.time))
        .max()?;
    if last.is_some_and(|previous| newest <= previous) {
        return None;
    }
    *last = Some(newest);

    // Multiple views can share a pass and timestamp. Reject the entire reading
    // if any contribution is invalid, without falling back to an older frame.
    let mut total = 0.0;
    for sample in passes()
        .flat_map(|pass| pass.measurements())
        .filter(|m| m.time == newest)
    {
        if !sample.value.is_finite() || sample.value < 0.0 {
            return None;
        }
        total += sample.value;
    }
    (total.is_finite() && total > 0.0).then_some(total)
}

pub(super) struct FrameRow<'a> {
    pub(super) frame_index: u32,
    pub(super) elapsed_s: f64,
    /// CSV-safe, slash-delimited trial label from the probe configuration.
    pub(super) trial: &'a str,
    pub(super) age: Option<Duration>,
    pub(super) tick: u32,
    pub(super) frame_ms: f64,
    pub(super) pose_ms: f64,
    pub(super) solver_ms: f64,
    pub(super) gpu_ms: Option<f64>,
    pub(super) gpu_fresh: bool,
    pub(super) steps: u32,
    pub(super) dropped_steps: u128,
    pub(super) activation: bool,
    pub(super) active_rigs: usize,
    pub(super) bodies: usize,
    pub(super) joints: usize,
    pub(super) settled: usize,
    pub(super) sleeping: usize,
    pub(super) max_gap_m: f32,
    pub(super) penetration_m: f32,
    pub(super) peak_spin_rad_s: f32,
    pub(super) ready_rigs: usize,
    pub(super) visible_probe_rigs: usize,
    pub(super) cpu_visible_triangles: Option<usize>,
    pub(super) gpu_clipper_primitives_out: Option<f64>,
    pub(super) draw_calls: Option<usize>,
    /// Physical render-target width in pixels.
    pub(super) width: u32,
    /// Physical render-target height in pixels.
    pub(super) height: u32,
    /// CSV-safe name of the requested present mode.
    pub(super) present_mode: &'a str,
}

impl FrameRow<'_> {
    pub(super) fn write(&self, writer: &mut impl Write) -> io::Result<()> {
        // Use the stock frame trace's elapsed-time precision for the exact join.
        write!(
            writer,
            "{},{:.4},{},",
            self.frame_index, self.elapsed_s, self.trial,
        )?;
        if let Some(age) = self.age {
            write!(writer, "{:.5}", age.as_secs_f64())?;
        }
        write!(
            writer,
            ",{},{:.5},{:.5},{:.5},",
            self.tick, self.frame_ms, self.pose_ms, self.solver_ms,
        )?;
        if self.gpu_fresh
            && let Some(ms) = self.gpu_ms
        {
            write!(writer, "{ms:.5}")?;
        }
        write!(
            writer,
            ",{},{},{},{},{},{},{},{},{},{:.6},{:.6},{:.6},{},{}",
            u8::from(self.gpu_fresh),
            self.steps,
            self.dropped_steps,
            u8::from(self.activation),
            self.active_rigs,
            self.bodies,
            self.joints,
            self.settled,
            self.sleeping,
            self.max_gap_m,
            self.penetration_m,
            self.peak_spin_rad_s,
            self.ready_rigs,
            self.visible_probe_rigs,
        )?;
        write_optional_column(writer, self.cpu_visible_triangles)?;
        write_optional_column(writer, self.gpu_clipper_primitives_out)?;
        write_optional_column(writer, self.draw_calls)?;
        writeln!(
            writer,
            ",{},{},{}",
            self.width, self.height, self.present_mode,
        )
    }
}

fn write_optional_column(writer: &mut impl Write, value: Option<impl Display>) -> io::Result<()> {
    match value {
        Some(value) => write!(writer, ",{value}"),
        None => writer.write_all(b","),
    }
}

#[cfg(test)]
mod soldiers_probe_tests {
    use super::*;
    use bevy::diagnostic::{Diagnostic, DiagnosticMeasurement, DiagnosticPath};

    const GPU: &str = "render/main_pass/elapsed_gpu";
    const CLIPPER: &str = "render/main_pass/clipper_primitives_out";

    fn record(store: &mut DiagnosticsStore, path: &'static str, time: Instant, value: f64) {
        let path = DiagnosticPath::new(path);
        if store.get(&path).is_none() {
            store.add(Diagnostic::new(path.clone()));
        }
        store
            .get_mut(&path)
            .unwrap()
            .add_measurement(DiagnosticMeasurement { time, value });
    }

    fn assert_readings(
        trial: &mut TrialDiagnostics,
        store: &DiagnosticsStore,
        expected: [&str; 3],
    ) {
        let mut row = sample_row();
        trial.sample_into(store, &mut row);
        let mut output = Vec::new();
        row.write(&mut output).unwrap();
        let csv = String::from_utf8(output).unwrap();
        let cells: Vec<_> = csv.trim_end().split(',').collect();
        assert_eq!([cells[8], cells[9], cells[24]], expected);
    }

    #[test]
    fn trace_tracks_independent_readbacks_and_resets_for_a_new_trial() {
        let mut store = DiagnosticsStore::default();
        let mut trial = TrialDiagnostics::default();
        let first = Instant::now();
        let next = first + Duration::from_millis(16);
        assert_readings(&mut trial, &store, ["", "0", ""]);
        record(&mut store, GPU, first, 4.0);
        record(&mut store, CLIPPER, first, 300.0);
        assert_readings(&mut trial, &store, ["4.00000", "1", "300"]);
        assert_readings(&mut trial, &store, ["", "0", ""]);

        record(&mut store, CLIPPER, next, 320.0);
        assert_readings(&mut trial, &store, ["", "0", "320"]);
        record(&mut store, GPU, next, 4.0);
        assert_readings(&mut trial, &store, ["4.00000", "1", ""]);
        assert_readings(
            &mut TrialDiagnostics::default(),
            &store,
            ["4.00000", "1", "320"],
        );
    }

    #[test]
    fn trace_sums_only_newest_top_level_passes_including_repeated_views() {
        let mut store = DiagnosticsStore::default();
        let old = Instant::now();
        let now = old + Duration::from_millis(16);
        record(&mut store, "render/bloom/elapsed_gpu", old, 60.0);
        record(&mut store, CLIPPER, old, 800.0);
        record(&mut store, GPU, now, 2.0);
        record(&mut store, GPU, now, 1.5);
        record(&mut store, "render/shadow/elapsed_gpu", now, 1.0);
        record(&mut store, CLIPPER, now, 120.0);
        record(&mut store, CLIPPER, now, 50.0);
        record(
            &mut store,
            "render/shadow/clipper_primitives_out",
            now,
            30.0,
        );
        record(&mut store, "render/shadow/cascade/elapsed_gpu", now, 1.0);
        record(
            &mut store,
            "render/shadow/cascade/clipper_primitives_out",
            now,
            30.0,
        );
        record(&mut store, "render/main_pass/elapsed_cpu", now, 7.0);
        record(&mut store, "other/main_pass/elapsed_gpu", now, 7.0);
        assert_readings(
            &mut TrialDiagnostics::default(),
            &store,
            ["4.50000", "1", "200"],
        );
    }

    #[test]
    fn trace_omits_invalid_totals_without_reusing_previous_samples() {
        let mut store = DiagnosticsStore::default();
        let mut trial = TrialDiagnostics::default();
        let mut time = Instant::now();
        record(&mut store, GPU, time, 2.0);
        record(&mut store, CLIPPER, time, 100.0);
        for values in [
            [0.0, 0.0],
            [-1.0, 5.0],
            [f64::NAN, 1.0],
            [f64::INFINITY, 1.0],
            [f64::MAX, f64::MAX],
        ] {
            time += Duration::from_millis(16);
            for value in values {
                record(&mut store, GPU, time, value);
                record(&mut store, CLIPPER, time, value);
            }
            assert_readings(&mut trial, &store, ["", "0", ""]);
        }
        time += Duration::from_millis(16);
        record(&mut store, GPU, time, 0.000_001);
        record(&mut store, CLIPPER, time, 20.0);
        assert_readings(&mut trial, &store, ["", "0", "20"]);
        time += Duration::from_millis(16);
        record(&mut store, GPU, time, 3.0);
        record(&mut store, CLIPPER, time, f64::NAN);
        assert_readings(&mut trial, &store, ["3.00000", "1", ""]);
    }

    // Synthetic serializer input for field order and formatting assertions.
    fn sample_row() -> FrameRow<'static> {
        FrameRow {
            frame_index: 789,
            elapsed_s: 13.234_56,
            trial: "fall/medium/close/5/flat/idle",
            age: Some(Duration::from_millis(11_250)),
            tick: 264,
            frame_ms: 15.625,
            pose_ms: 0.875,
            solver_ms: 1.125,
            gpu_ms: Some(8.5),
            gpu_fresh: true,
            steps: 2,
            dropped_steps: 0,
            activation: true,
            active_rigs: 5,
            bodies: 60,
            joints: 55,
            settled: 1,
            sleeping: 2,
            max_gap_m: 0.001_234,
            penetration_m: 0.002_345,
            peak_spin_rad_s: 3.125,
            ready_rigs: 40,
            visible_probe_rigs: 30,
            cpu_visible_triangles: Some(120_000),
            gpu_clipper_primitives_out: Some(314.5),
            draw_calls: Some(0),
            width: 1920,
            height: 1080,
            present_mode: "AutoNoVsync",
        }
    }

    #[test]
    fn trace_writes_the_exact_ordered_header() {
        let mut output = Vec::new();
        write_header(&mut output).unwrap();
        assert_eq!(
            String::from_utf8(output).unwrap(),
            "frame_index,elapsed_s,trial,age_s,tick,frame_ms,pose_ms,solver_ms,gpu_ms,gpu_fresh,\
             steps,dropped_steps,activation,active_rigs,bodies,joints,settled,sleeping,\
             max_gap_m,penetration_m,peak_spin_rad_s,ready_rigs,visible_probe_rigs,\
             cpu_visible_triangles,gpu_clipper_primitives_out,draw_calls,width,height,present_mode\n"
        );
    }

    #[test]
    fn trace_writes_populated_columns_in_protocol_units() {
        let mut output = Vec::new();
        sample_row().write(&mut output).unwrap();
        assert_eq!(
            String::from_utf8(output).unwrap(),
            "789,13.2346,fall/medium/close/5/flat/idle,11.25000,264,15.62500,0.87500,1.12500,8.50000,1,\
             2,0,1,5,60,55,1,2,0.001234,0.002345,3.125000,40,30,120000,314.5,0,1920,1080,AutoNoVsync\n"
        );
    }

    #[test]
    fn trace_leaves_unavailable_counters_and_stale_gpu_time_blank() {
        for gpu_ms in [None, Some(8.5)] {
            let row = FrameRow {
                age: None,
                gpu_ms,
                gpu_fresh: false,
                activation: false,
                cpu_visible_triangles: None,
                gpu_clipper_primitives_out: None,
                draw_calls: None,
                ..sample_row()
            };
            let mut output = Vec::new();
            row.write(&mut output).unwrap();
            assert_eq!(
                String::from_utf8(output).unwrap(),
                "789,13.2346,fall/medium/close/5/flat/idle,,264,15.62500,0.87500,1.12500,,0,\
                 2,0,0,5,60,55,1,2,0.001234,0.002345,3.125000,40,30,,,,1920,1080,AutoNoVsync\n"
            );
        }
    }

    #[test]
    fn trace_propagates_header_and_row_write_errors() {
        struct BrokenWriter;

        impl Write for BrokenWriter {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::ErrorKind::BrokenPipe.into())
            }

            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }

        assert_eq!(
            write_header(&mut BrokenWriter).unwrap_err().kind(),
            io::ErrorKind::BrokenPipe,
        );
        assert_eq!(
            sample_row().write(&mut BrokenWriter).unwrap_err().kind(),
            io::ErrorKind::BrokenPipe,
        );
    }
}
