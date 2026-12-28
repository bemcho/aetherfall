//! Where the city's deep water is, from the file that `tools/bake_walk_tiles.py` writes beside the cells. An
//! unseen rim keeps a walker out of it, so only a jump is asked for it.

use std::path::Path;

use bevy::prelude::*;
use sha2::{Digest, Sha256};

use super::{CityPins, Fields, GroundError, read_at_most};

const FILE: &str = "deep.water";
const FORMAT: &[u8; 8] = b"AFWATER1";
const MAX_BYTES: u64 = 16 << 20;
const SUM_BYTES: usize = 32;
/// Feet farther than this under the surface are in deep water: 10 real cm, as in `tools/walk_water.py`.
const DEEP: f32 = 0.3;
/// The feet of whoever stands between two points of the grid may be so much lower than the ground at
/// the nearest one. Farther down they are under the water's bed, as below a canal on arches.
const UNEVEN: f32 = 1.0;

/// Points of deep water from west to east, side by side.
struct Run {
    row: i32,
    first_column: i32,
    points: usize,
    /// The number of its first point among all points.
    first_point: usize,
}

/// Heights in the world.
struct Point {
    surface: f32,
    bed: f32,
}

pub(super) struct DeepWater {
    points_per_unit: f32,
    /// Where a point stands between two lines of the grid.
    probe: f32,
    /// From north to south, then from west to east.
    runs: Vec<Run>,
    points: Vec<Point>,
}

impl DeepWater {
    /// The water of the city of `pins`, whose root stands at the height `root`, from the folder of its
    /// cells.
    pub(super) fn read(folder: &Path, pins: &CityPins, root: f32) -> Result<Self, GroundError> {
        let bytes = read_at_most(&folder.join(FILE), MAX_BYTES)?;
        Self::decoded(&bytes, pins, root)
    }

    fn decoded(bytes: &[u8], pins: &CityPins, root: f32) -> Result<Self, GroundError> {
        let (bytes, sum) = bytes
            .split_last_chunk::<SUM_BYTES>()
            .ok_or(GroundError::WrongLength)?;
        if Sha256::digest(bytes)[..] != sum[..] {
            return Err(GroundError::WrongSum);
        }
        let mut fields = Fields(bytes);
        if fields.bytes::<8>()? != *FORMAT {
            return Err(GroundError::UnknownFormat);
        }
        if fields.sum()? != pins.register || fields.sum()? != pins.flow {
            return Err(GroundError::WrongCity);
        }
        let points_per_unit = fields.count()? as f32;
        let probe = fields.real()?;
        let steps_per_unit = fields.count()? as f32;
        let (run_count, point_count) = (fields.count()?, fields.count()?);
        let mut runs = Vec::new();
        let mut first_point = 0;
        for _ in 0..run_count {
            let run = Run {
                row: fields.whole()?,
                first_column: fields.whole()?,
                points: fields.count()?,
                first_point,
            };
            first_point += run.points;
            runs.push(run);
        }
        let mut points = Vec::new();
        for _ in 0..point_count {
            let [surface, bed] = [fields.whole()?, fields.whole()?]
                .map(|steps| steps as f32 / steps_per_unit + root);
            points.push(Point { surface, bed });
        }
        if first_point != point_count || !fields.0.is_empty() {
            return Err(GroundError::DamagedTile);
        }
        Ok(Self {
            points_per_unit,
            probe,
            runs,
            points,
        })
    }

    /// Whether whoever stands at `feet` stands in deep water.
    pub(super) fn is_over(&self, feet: Vec3) -> bool {
        self.nearest(feet)
            .is_some_and(|point| point.surface - feet.y > DEEP && feet.y >= point.bed - UNEVEN)
    }

    fn nearest(&self, at: Vec3) -> Option<&Point> {
        let line = |units: f32| (units * self.points_per_unit - self.probe).round() as i32;
        let (row, column) = (line(at.z), line(at.x));
        let after = self
            .runs
            .partition_point(|run| (run.row, run.first_column) <= (row, column));
        let run = &self.runs[after.checked_sub(1)?];
        let along = usize::try_from(column.checked_sub(run.first_column)?).ok()?;
        (run.row == row && along < run.points)
            .then(|| self.points.get(run.first_point + along))
            .flatten()
    }
}
