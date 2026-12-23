//! The shot file: the size, rate and length of a film and the one pose it holds.
//!
//! A later field, such as camera keys, is added as an optional one, so that a
//! shot of today keeps its meaning.

use std::{
    fmt,
    num::NonZeroU32,
    ops::RangeInclusive,
    path::{Path, PathBuf},
};

use bevy::math::UVec2;
use gt_camera::Orbit;
use serde::{Deserialize, Serialize};

use super::clock::FrameClock;

const SIDE: RangeInclusive<i64> = 16..=8192;
/// Below 4 fps a frame's step would be longer than virtual time takes at once.
const FPS: RangeInclusive<i64> = 10..=240;
const RENDER_SCALE: RangeInclusive<f32> = 1.0..=2.0;
const WARM_UP_FRAMES: RangeInclusive<i64> = 1..=3600;
/// One hour at 60 fps.
const FRAMES: RangeInclusive<i64> = 1..=216_000;
const YAW_DEG: RangeInclusive<f32> = -360.0..=360.0;
/// Angles and distances are compared with the orbit's after a conversion.
const LIMIT_SLACK: f32 = 1e-4;
/// How far the focus may stand above or below the scene's own, in metres: room for a tower or a
/// valley, and none for a height of 0 on a Table that stands at 1,600 m.
const FOCUS_HEIGHT_RANGE_M: f32 = 200.0;
const RGB_BYTES: u64 = 3;
/// What a shot taken from the running game asks of its film: one picture, after the time that
/// temporal antialiasing and the streamed models need to settle.
const STILL_FPS: NonZeroU32 = NonZeroU32::new(60).expect("sixty is not zero");
const STILL_WARM_UP_FRAMES: u32 = 120;
const STILL_FRAMES: u32 = 1;

/// The file as written. Whole numbers are read wide, so that a negative or an
/// absurd one is reported with its field.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename = "Shot")]
struct ShotFile {
    size: (i64, i64),
    fps: i64,
    render_scale: f32,
    warm_up_frames: i64,
    frames: i64,
    pose: Pose,
}

/// Where the orbit camera stands: its focus in metres and its angles.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Pose {
    pub(crate) focus: [f32; 3],
    pub(crate) yaw_deg: f32,
    pub(crate) pitch_deg: f32,
    pub(crate) distance_m: f32,
}

/// A shot whose every value is in range.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Shot {
    pub(crate) size: UVec2,
    pub(crate) fps: NonZeroU32,
    pub(crate) render_scale: f32,
    pub(crate) warm_up_frames: u32,
    pub(crate) frames: u32,
    pub(crate) pose: Pose,
}

#[derive(Debug, PartialEq)]
pub enum ShotError {
    Unreadable {
        path: PathBuf,
        reason: String,
    },
    Malformed {
        path: PathBuf,
        reason: String,
    },
    OutOfRange {
        field: &'static str,
        value: String,
        allowed: String,
    },
}

impl fmt::Display for ShotError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable { path, reason } => {
                write!(formatter, "shot file {}: {reason}", path.display())
            }
            Self::Malformed { path, reason } => {
                write!(formatter, "shot file {}: {reason}", path.display())
            }
            Self::OutOfRange {
                field,
                value,
                allowed,
            } => write!(formatter, "shot field {field}: {value} is not {allowed}"),
        }
    }
}

impl std::error::Error for ShotError {}

impl Shot {
    /// The shot of one still picture of a window of `size`, as it stands at `pose`.
    pub(crate) fn still(size: UVec2, render_scale: f32, pose: Pose) -> Self {
        Self {
            size,
            fps: STILL_FPS,
            render_scale,
            warm_up_frames: STILL_WARM_UP_FRAMES,
            frames: STILL_FRAMES,
            pose,
        }
    }

    /// The text of the shot file that [`Shot::read`] reads back as this shot.
    pub(crate) fn to_ron(self) -> Result<String, ron::Error> {
        let file = ShotFile {
            size: (i64::from(self.size.x), i64::from(self.size.y)),
            fps: i64::from(self.fps.get()),
            render_scale: self.render_scale,
            warm_up_frames: i64::from(self.warm_up_frames),
            frames: i64::from(self.frames),
            pose: self.pose,
        };
        ron::ser::to_string_pretty(&file, ron::ser::PrettyConfig::default())
    }

    pub(crate) fn read(path: &Path) -> Result<Self, ShotError> {
        let text = std::fs::read_to_string(path).map_err(|error| ShotError::Unreadable {
            path: path.to_owned(),
            reason: error.to_string(),
        })?;
        Self::parse(&text, path)
    }

    fn parse(text: &str, path: &Path) -> Result<Self, ShotError> {
        let file: ShotFile = ron::from_str(text).map_err(|error| ShotError::Malformed {
            path: path.to_owned(),
            reason: error.to_string(),
        })?;
        Ok(Self {
            size: UVec2::new(
                whole("size.0", file.size.0, SIDE)?,
                whole("size.1", file.size.1, SIDE)?,
            ),
            fps: rate(file.fps)?,
            render_scale: real("render_scale", file.render_scale, RENDER_SCALE)?,
            warm_up_frames: whole("warm_up_frames", file.warm_up_frames, WARM_UP_FRAMES)?,
            frames: whole("frames", file.frames, FRAMES)?,
            pose: file.pose.checked()?,
        })
    }

    pub(super) fn clock(&self) -> FrameClock {
        FrameClock::new(self.fps)
    }

    /// The bytes of the film before compression.
    pub(super) fn raw_bytes(&self) -> u64 {
        u64::from(self.size.x) * u64::from(self.size.y) * RGB_BYTES * u64::from(self.frames)
    }

    /// The pixels the 3D picture is drawn with, before it is reduced to `size`.
    pub(super) fn drawn_size(&self) -> UVec2 {
        (self.size.as_vec2() * self.render_scale).round().as_uvec2()
    }
}

fn whole(field: &'static str, value: i64, allowed: RangeInclusive<i64>) -> Result<u32, ShotError> {
    u32::try_from(value)
        .ok()
        .filter(|_| allowed.contains(&value))
        .ok_or_else(|| ShotError::OutOfRange {
            field,
            value: value.to_string(),
            allowed: format!("from {} to {}", allowed.start(), allowed.end()),
        })
}

fn rate(fps: i64) -> Result<NonZeroU32, ShotError> {
    let fps = whole("fps", fps, FPS)?;
    Ok(NonZeroU32::new(fps).expect("the range of fps starts above zero"))
}

fn real(field: &'static str, value: f32, allowed: RangeInclusive<f32>) -> Result<f32, ShotError> {
    if allowed.contains(&value) {
        return Ok(value);
    }
    Err(ShotError::OutOfRange {
        field,
        value: value.to_string(),
        allowed: format!("from {} to {}", allowed.start(), allowed.end()),
    })
}

fn finite(field: &'static str, value: f32) -> Result<f32, ShotError> {
    real(field, value, f32::MIN..=f32::MAX)
}

impl Pose {
    /// What can be told without the camera that will hold the pose.
    fn checked(self) -> Result<Self, ShotError> {
        finite("pose.focus.0", self.focus[0])?;
        finite("pose.focus.1", self.focus[1])?;
        finite("pose.focus.2", self.focus[2])?;
        finite("pose.pitch_deg", self.pitch_deg)?;
        real("pose.yaw_deg", self.yaw_deg, YAW_DEG)?;
        real(
            "pose.distance_m",
            self.distance_m,
            f32::MIN_POSITIVE..=f32::MAX,
        )?;
        Ok(self)
    }

    /// The limits of the camera of this scene, as it stands on this pose. `scene_height_m` is the
    /// height of the focus the scene gave its camera.
    pub(super) fn check_within(&self, orbit: &Orbit, scene_height_m: f32) -> Result<(), ShotError> {
        real(
            "pose.focus.1",
            self.focus[1],
            (scene_height_m - FOCUS_HEIGHT_RANGE_M)..=(scene_height_m + FOCUS_HEIGHT_RANGE_M),
        )?;
        real(
            "pose.distance_m",
            self.distance_m,
            slack(orbit.min_distance, orbit.max_distance),
        )?;
        let pitch = self.pitch_deg.to_radians();
        if !slack(orbit.min_pitch, orbit.max_pitch).contains(&pitch) {
            return Err(ShotError::OutOfRange {
                field: "pose.pitch_deg",
                value: self.pitch_deg.to_string(),
                allowed: format!(
                    "from {:.1} to {:.1} at this distance",
                    orbit.min_pitch.to_degrees(),
                    orbit.max_pitch.to_degrees()
                ),
            });
        }
        self.check_focus(orbit)
    }

    fn check_focus(&self, orbit: &Orbit) -> Result<(), ShotError> {
        let Some([low, high]) = orbit.focus_bounds else {
            return Ok(());
        };
        real("pose.focus.0", self.focus[0], slack(low[0], high[0]))?;
        real("pose.focus.2", self.focus[2], slack(low[1], high[1]))?;
        Ok(())
    }

    pub(super) fn hold(&self, orbit: &mut Orbit) {
        orbit.focus = self.focus;
        orbit.yaw = self.yaw_deg.to_radians();
        orbit.pitch = self.pitch_deg.to_radians();
        orbit.distance = self.distance_m;
        orbit.cancel_turn();
    }
}

fn slack(low: f32, high: f32) -> RangeInclusive<f32> {
    (low - LIMIT_SLACK)..=(high + LIMIT_SLACK)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// A small shot inside the limits of the Table's camera.
    pub(in crate::capture) const SHOT: &str = "(
        size: (64, 36),
        fps: 60,
        render_scale: 1.0,
        warm_up_frames: 3,
        frames: 2,
        pose: (focus: (0.0, 0.0, 0.0), yaw_deg: 0.0, pitch_deg: 60.0, distance_m: 970.0),
    )";

    fn parse(text: &str) -> Result<Shot, ShotError> {
        Shot::parse(text, Path::new("shot.ron"))
    }

    fn refused(field: &str, value: &str) -> String {
        let line = SHOT
            .lines()
            .find(|line| line.trim_start().starts_with(&format!("{field}:")))
            .unwrap();
        let text = SHOT.replace(line, &format!("{field}: {value},"));
        parse(&text).unwrap_err().to_string()
    }

    #[test]
    fn a_shot_is_read_with_its_clock_and_sizes() {
        let shot = parse(SHOT).unwrap();
        assert_eq!(shot.size, UVec2::new(64, 36));
        assert_eq!(shot.fps.get(), 60);
        assert_eq!((shot.warm_up_frames, shot.frames), (3, 2));
        assert_eq!(shot.raw_bytes(), 64 * 36 * 3 * 2);
        assert_eq!(shot.drawn_size(), shot.size);
    }

    #[test]
    fn zero_negative_and_absurd_values_name_their_field() {
        for (field, value, named) in [
            ("size", "(0, 36)", "size.0"),
            ("size", "(64, 100000)", "size.1"),
            ("fps", "0", "fps"),
            ("fps", "-60", "fps"),
            ("fps", "100000", "fps"),
            ("render_scale", "0.0", "render_scale"),
            ("render_scale", "8.0", "render_scale"),
            ("render_scale", "NaN", "render_scale"),
            ("warm_up_frames", "0", "warm_up_frames"),
            ("frames", "0", "frames"),
            ("frames", "4000000000", "frames"),
        ] {
            let error = refused(field, value);
            assert!(error.contains(&format!("shot field {named}:")), "{error}");
        }
    }

    #[test]
    fn an_unknown_or_missing_field_is_named() {
        let unknown = SHOT.replace("fps: 60,", "fps: 60, graphics: \"Cinematic\",");
        let error = parse(&unknown).unwrap_err().to_string();
        assert!(error.contains("graphics"), "{error}");
        let missing = SHOT.replace("frames: 2,", "");
        let error = parse(&missing).unwrap_err().to_string();
        assert!(error.contains("frames"), "{error}");
        let in_the_pose = SHOT.replace("yaw_deg: 0.0,", "yaw_deg: 0.0, roll_deg: 1.0,");
        let error = parse(&in_the_pose).unwrap_err().to_string();
        assert!(error.contains("roll_deg"), "{error}");
    }

    #[test]
    fn a_file_that_cannot_be_read_is_named() {
        let error = Shot::read(Path::new("/no/such/shot.ron")).unwrap_err();
        assert!(matches!(error, ShotError::Unreadable { .. }), "{error}");
    }

    #[test]
    fn a_pose_outside_the_orbit_names_its_field() {
        let orbit = Orbit {
            min_distance: 40.0,
            max_distance: 2400.0,
            min_pitch: 12_f32.to_radians(),
            max_pitch: 86_f32.to_radians(),
            focus_bounds: Some([[-100.0, -100.0], [100.0, 100.0]]),
            ..Orbit::default()
        };
        let inside = parse(SHOT).unwrap().pose;
        assert_eq!(inside.check_within(&orbit, 0.0), Ok(()));
        for (pose, named) in [
            (
                Pose {
                    distance_m: 10.0,
                    ..inside
                },
                "pose.distance_m",
            ),
            (
                Pose {
                    distance_m: 5000.0,
                    ..inside
                },
                "pose.distance_m",
            ),
            (
                Pose {
                    pitch_deg: 5.0,
                    ..inside
                },
                "pose.pitch_deg",
            ),
            (
                Pose {
                    pitch_deg: 89.0,
                    ..inside
                },
                "pose.pitch_deg",
            ),
            (
                Pose {
                    focus: [101.0, 0.0, 0.0],
                    ..inside
                },
                "pose.focus.0",
            ),
            (
                Pose {
                    focus: [0.0, 0.0, -101.0],
                    ..inside
                },
                "pose.focus.2",
            ),
            (
                Pose {
                    focus: [0.0, -1600.0, 0.0],
                    ..inside
                },
                "pose.focus.1",
            ),
        ] {
            let error = pose.check_within(&orbit, 0.0).unwrap_err().to_string();
            assert!(error.contains(named), "{error}");
        }
    }

    #[test]
    fn a_pose_is_held_in_the_orbits_units() {
        let mut orbit = Orbit::default();
        let pose = parse(SHOT).unwrap().pose;
        pose.hold(&mut orbit);
        assert_eq!(orbit.focus, [0.0, 0.0, 0.0]);
        assert_eq!(orbit.pitch, 60_f32.to_radians());
        assert_eq!(orbit.distance, 970.0);
    }
}
