//! Decides, from each frame's time and the camera's pose, when a place is slow enough to record.
//!
//! Frames are measured a second at a time. A second is slow when its mean frame rate is under the
//! limit, or when it falls under a share of the median of the seconds before it.

use std::fmt;

use crate::capture::Pose;

/// The City must have been in view this long before a frame counts.
const SETTLE_S: f64 = 3.0;
const MEASURE_S: f64 = 1.0;
const HISTORY_SECONDS: usize = 10;
/// A median of fewer seconds than this is no base for a sudden drop.
const DROP_HISTORY_SECONDS: usize = 3;
const DROP_SHARE: f32 = 0.6;
/// The picture itself costs time, so the frames right after it count for nothing.
const QUIET_AFTER_A_SPOT_S: f64 = 1.0;
const BETWEEN_SPOTS_S: f64 = 5.0;
const MOST_SPOTS: usize = 40;
/// How far a place must be from a recorded one, in any one of these, to be another place.
const APART_M: f32 = 10.0;
const APART_DEG: f32 = 20.0;
const APART_DISTANCE_FACTOR: f32 = 1.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reason {
    /// The second was under the limit.
    Below,
    /// The second was far under the seconds before it, though not under the limit.
    Drop,
}

impl fmt::Display for Reason {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Below => "below",
            Self::Drop => "drop",
        })
    }
}

/// What made a place worth recording.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Finding {
    pub(super) reason: Reason,
    /// The mean of the last second.
    pub(super) fps: f32,
    pub(super) worst_ms: f32,
    /// The median of the seconds before it, when there are any.
    pub(super) fps_before: Option<f32>,
}

/// The second that is being measured.
#[derive(Default)]
struct Second {
    elapsed_s: f64,
    frames: u32,
    worst_s: f64,
}

struct Measured {
    fps: f32,
    worst_ms: f32,
}

impl Second {
    /// Counts a frame, and gives the measure once a whole second has passed.
    fn add(&mut self, frame_s: f64) -> Option<Measured> {
        self.elapsed_s += frame_s;
        self.frames += 1;
        self.worst_s = self.worst_s.max(frame_s);
        if self.elapsed_s < MEASURE_S {
            return None;
        }
        let measured = Measured {
            fps: (f64::from(self.frames) / self.elapsed_s) as f32,
            worst_ms: (self.worst_s * 1000.0) as f32,
        };
        *self = Self::default();
        Some(measured)
    }
}

/// The frame rates of the last seconds.
#[derive(Default)]
struct History {
    fps: [f32; HISTORY_SECONDS],
    len: usize,
    next: usize,
}

impl History {
    fn push(&mut self, fps: f32) {
        self.fps[self.next] = fps;
        self.next = (self.next + 1) % HISTORY_SECONDS;
        self.len = (self.len + 1).min(HISTORY_SECONDS);
    }

    fn median(&self) -> Option<f32> {
        let mut sorted = self.fps;
        let sorted = &mut sorted[..self.len];
        sorted.sort_unstable_by(f32::total_cmp);
        let upper = *sorted.get(self.len / 2)?;
        let lower = sorted[(self.len - 1) / 2];
        Some((lower + upper) / 2.0)
    }
}

/// The frames of one run and the places already recorded in it.
pub(super) struct Watch {
    below_fps: f32,
    /// How long the City has been in view; `None` while it is not.
    in_view_s: Option<f64>,
    since_spot_s: f64,
    second: Second,
    history: History,
    recorded: Vec<(Reason, Pose)>,
}

impl Watch {
    pub(super) fn new(below_fps: u32) -> Self {
        Self {
            below_fps: below_fps as f32,
            in_view_s: None,
            since_spot_s: f64::INFINITY,
            second: Second::default(),
            history: History::default(),
            recorded: Vec::with_capacity(MOST_SPOTS),
        }
    }

    /// One frame that took `frame_s`. `seen` is the camera's pose while the City is in view, and
    /// `None` while it loads, is covered or the window has no focus.
    pub(super) fn frame(&mut self, frame_s: f64, seen: Option<Pose>) -> Option<Finding> {
        self.since_spot_s += frame_s;
        let Some(pose) = seen else {
            self.start_over();
            return None;
        };
        if !self.has_settled(frame_s) {
            return None;
        }
        if self.since_spot_s < QUIET_AFTER_A_SPOT_S {
            self.second = Second::default();
            return None;
        }
        let measured = self.second.add(frame_s)?;
        let fps_before = self.history.median();
        let reason = self.reason(measured.fps, fps_before);
        self.history.push(measured.fps);
        let reason = reason.filter(|&reason| self.is_wanted(reason, &pose))?;
        self.recorded.push((reason, pose));
        self.since_spot_s = 0.0;
        Some(Finding {
            reason,
            fps: measured.fps,
            worst_ms: measured.worst_ms,
            fps_before,
        })
    }

    /// Seconds from before an interruption say nothing about the ones after it.
    fn start_over(&mut self) {
        self.in_view_s = None;
        self.second = Second::default();
        self.history = History::default();
    }

    /// The first frame in view began before the City was, so its time counts for nothing.
    fn has_settled(&mut self, frame_s: f64) -> bool {
        match &mut self.in_view_s {
            None => {
                self.in_view_s = Some(0.0);
                false
            }
            Some(in_view_s) if *in_view_s >= SETTLE_S => true,
            Some(in_view_s) => {
                *in_view_s += frame_s;
                false
            }
        }
    }

    fn reason(&self, fps: f32, fps_before: Option<f32>) -> Option<Reason> {
        if fps < self.below_fps {
            return Some(Reason::Below);
        }
        let base = fps_before.filter(|_| self.history.len >= DROP_HISTORY_SECONDS)?;
        (fps < base * DROP_SHARE).then_some(Reason::Drop)
    }

    fn is_wanted(&self, reason: Reason, pose: &Pose) -> bool {
        self.since_spot_s >= BETWEEN_SPOTS_S
            && self.recorded.len() < MOST_SPOTS
            && self
                .recorded
                .iter()
                .all(|(known, place)| *known != reason || are_apart(place, pose))
    }
}

fn are_apart(one: &Pose, other: &Pose) -> bool {
    let metres = one
        .focus
        .iter()
        .zip(other.focus)
        .map(|(one, other)| (one - other) * (one - other))
        .sum::<f32>()
        .sqrt();
    let turned = (one.yaw_deg - other.yaw_deg).rem_euclid(360.0);
    let turned = turned.min(360.0 - turned);
    let tilted = (one.pitch_deg - other.pitch_deg).abs();
    let farther = one.distance_m.max(other.distance_m) / one.distance_m.min(other.distance_m);
    metres >= APART_M
        || turned >= APART_DEG
        || tilted >= APART_DEG
        || farther >= APART_DISTANCE_FACTOR
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMIT_FPS: u32 = 25;
    const HERE: Pose = Pose {
        focus: [0.0, 1600.0, 0.0],
        yaw_deg: 0.0,
        pitch_deg: 40.0,
        distance_m: 100.0,
    };

    /// A watch and the virtual time its frames have taken.
    struct Run {
        watch: Watch,
        elapsed_s: f64,
        spots: Vec<(f64, Finding)>,
    }

    impl Run {
        fn new() -> Self {
            Self {
                watch: Watch::new(LIMIT_FPS),
                elapsed_s: 0.0,
                spots: Vec::new(),
            }
        }

        fn frames(&mut self, frame_s: f64, count: u32, seen: Option<Pose>) {
            for _ in 0..count {
                self.elapsed_s += frame_s;
                if let Some(finding) = self.watch.frame(frame_s, seen) {
                    self.spots.push((self.elapsed_s, finding));
                }
            }
        }

        fn play(&mut self, fps: u32, seconds: f64, pose: Pose) {
            let count = (f64::from(fps) * seconds).round() as u32;
            self.frames(1.0 / f64::from(fps), count, Some(pose));
        }

        fn reasons(&self) -> Vec<Reason> {
            self.spots
                .iter()
                .map(|(_, finding)| finding.reason)
                .collect()
        }
    }

    #[test]
    fn a_second_under_the_limit_is_recorded_once_the_city_has_stood() {
        let mut run = Run::new();

        run.play(10, 3.5, HERE);
        assert_eq!(run.reasons(), []);

        run.play(10, 1.5, HERE);
        assert_eq!(run.reasons(), [Reason::Below]);
        let (_, finding) = run.spots[0];
        assert!((finding.fps - 10.0).abs() < 0.01, "{}", finding.fps);
        assert!(
            (finding.worst_ms - 100.0).abs() < 0.01,
            "{}",
            finding.worst_ms
        );
    }

    #[test]
    fn play_at_the_limit_is_not_under_it() {
        let mut run = Run::new();

        run.play(LIMIT_FPS, 20.0, HERE);

        assert_eq!(run.reasons(), []);
    }

    #[test]
    fn a_sudden_drop_above_the_limit_is_recorded_with_the_rate_before_it() {
        let mut run = Run::new();

        run.play(100, 15.0, HERE);
        run.play(40, 2.5, HERE);

        assert_eq!(run.reasons(), [Reason::Drop]);
        let (_, finding) = run.spots[0];
        let before = finding.fps_before.unwrap();
        assert!((before - 100.0).abs() < 1.0, "{before}");
        assert!(finding.fps < 60.0, "{}", finding.fps);
    }

    #[test]
    fn a_fall_to_just_over_the_share_is_no_drop() {
        let mut run = Run::new();

        run.play(100, 15.0, HERE);
        run.play(61, 20.0, HERE);

        assert_eq!(run.reasons(), []);
    }

    #[test]
    fn steady_slow_play_gives_one_spot_at_one_place() {
        let mut run = Run::new();

        run.play(10, 60.0, HERE);

        assert_eq!(run.reasons(), [Reason::Below]);
    }

    #[test]
    fn another_place_is_recorded_and_a_near_one_is_not() {
        let turned = |yaw_deg| Pose { yaw_deg, ..HERE };
        let tilted = |pitch_deg| Pose { pitch_deg, ..HERE };
        let moved = |x| Pose {
            focus: [x, 1600.0, 0.0],
            ..HERE
        };
        let zoomed = |distance_m| Pose { distance_m, ..HERE };
        for (next, spots, what) in [
            (turned(20.0), 2, "turned 20 degrees"),
            (turned(19.0), 1, "turned 19 degrees"),
            (turned(345.0), 1, "turned 15 degrees back past north"),
            (turned(340.0), 2, "turned 20 degrees back past north"),
            (tilted(60.0), 2, "tilted 20 degrees"),
            (tilted(59.0), 1, "tilted 19 degrees"),
            (moved(10.0), 2, "moved 10 m"),
            (moved(9.9), 1, "moved 9.9 m"),
            (zoomed(150.0), 2, "half as far again"),
            (zoomed(149.0), 1, "nearly half as far again"),
            (zoomed(66.0), 2, "a third nearer"),
        ] {
            let mut run = Run::new();

            run.play(10, 8.0, HERE);
            run.play(10, 8.0, next);

            assert_eq!(run.spots.len(), spots, "{what}");
        }
    }

    #[test]
    fn the_same_place_is_recorded_again_for_another_reason() {
        let mut run = Run::new();

        run.play(100, 15.0, HERE);
        run.play(40, 8.0, HERE);
        run.play(10, 8.0, HERE);

        assert_eq!(run.reasons(), [Reason::Drop, Reason::Below]);
    }

    #[test]
    fn five_seconds_pass_between_two_spots() {
        let mut run = Run::new();
        let elsewhere = Pose {
            yaw_deg: 90.0,
            ..HERE
        };

        run.play(10, 4.5, HERE);
        run.play(10, 12.0, elsewhere);

        let [(first, _), (second, _)] = run.spots[..] else {
            panic!("two spots, got {:?}", run.spots);
        };
        assert!(second - first >= 5.0, "{first} then {second}");
    }

    /// The gap between two spots hides what a slow frame after a spot would do, so this looks at
    /// what the median is taken from.
    #[test]
    fn the_frames_right_after_a_spot_count_for_nothing() {
        let mut run = Run::new();
        run.play(100, 15.0, HERE);
        while run.spots.is_empty() {
            run.play(40, 0.025, HERE);
        }

        run.frames(0.2, 4, Some(HERE));
        run.play(100, 3.0, HERE);

        let remembered = &run.watch.history.fps[..run.watch.history.len];
        assert!(remembered.iter().all(|&fps| fps > 35.0), "{remembered:?}");
    }

    #[test]
    fn a_run_records_at_most_forty_spots() {
        let mut run = Run::new();

        for place in 0..45_u8 {
            let pose = Pose {
                focus: [f32::from(place) * 20.0, 1600.0, 0.0],
                ..HERE
            };
            run.play(10, 7.0, pose);
        }

        assert_eq!(run.spots.len(), 40);
    }

    #[test]
    fn nothing_is_recorded_while_the_city_is_not_in_view() {
        let mut run = Run::new();

        run.frames(0.1, 200, None);

        assert_eq!(run.reasons(), []);
    }

    #[test]
    fn an_interruption_makes_the_city_stand_anew() {
        let mut run = Run::new();

        run.play(10, 3.5, HERE);
        run.frames(0.1, 1, None);
        run.play(10, 3.5, HERE);
        assert_eq!(run.reasons(), []);

        run.play(10, 1.5, HERE);
        assert_eq!(run.reasons(), [Reason::Below]);
    }

    #[test]
    fn the_rate_before_an_interruption_is_no_base_for_a_drop() {
        let mut run = Run::new();

        run.play(100, 15.0, HERE);
        run.frames(0.1, 1, None);
        run.play(40, 20.0, HERE);

        assert_eq!(run.reasons(), []);
    }

    #[test]
    fn the_median_is_of_the_last_ten_seconds() {
        let mut history = History::default();
        assert_eq!(history.median(), None);
        history.push(10.0);
        history.push(30.0);
        assert_eq!(history.median(), Some(20.0));
        for _ in 0..HISTORY_SECONDS {
            history.push(50.0);
        }
        assert_eq!(history.median(), Some(50.0));
    }
}
