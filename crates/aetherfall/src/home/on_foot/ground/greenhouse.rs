//! The greenhouse that a player builds on a Plot: its stone joins the cells it reaches when they
//! are read, so that a body meets one mesh there.

use std::sync::{Arc, OnceLock};

use bevy::prelude::*;
use serde::Deserialize;

use super::{Cell, FileEntry, GroundError, NO_CELL, Source, read_faces};

/// What the index says of the greenhouse. Lengths count from the middle of its Plot.
#[derive(Deserialize)]
pub(super) struct GreenhouseEntry {
    #[serde(flatten)]
    file: FileEntry,
    /// The sum of the list of the house that it was baked from.
    pub(super) list_sha256: String,
    low: [f32; 3],
    high: [f32; 3],
}

/// The one model that stands on every Plot whose shelf is built.
pub(super) struct Greenhouse {
    source: Source,
    stone: KeptStone,
    low: Vec3,
    high: Vec3,
}

/// Its triangles once they are read, for every tile that it reaches.
type KeptStone = Arc<OnceLock<Vec<[Vec3; 3]>>>;

/// The greenhouses that a tile is read with.
pub(super) struct Built {
    source: Source,
    stone: KeptStone,
    plots: Vec<Vec3>,
}

impl Greenhouse {
    pub(super) fn checked(
        entry: GreenhouseEntry,
        folder: &std::path::Path,
    ) -> Result<Self, GroundError> {
        let (low, high) = (Vec3::from(entry.low), Vec3::from(entry.high));
        if !(low.is_finite() && high.is_finite() && low.cmplt(high).all()) {
            return Err(GroundError::DamagedIndex);
        }
        Ok(Self {
            source: entry.file.source(folder, NO_CELL)?,
            stone: KeptStone::default(),
            low,
            high,
        })
    }

    pub(super) fn on(&self, plots: Vec<Vec3>) -> Built {
        Built {
            source: self.source.clone(),
            stone: self.stone.clone(),
            plots,
        }
    }

    /// Whether the house on `plot` stands in `cell` or within `border` of it.
    pub(super) fn reaches(&self, plot: Vec3, cell: Cell, cell_units: f32, border: f32) -> bool {
        let cell_low = Vec2::new(cell.east as f32, cell.south as f32) * cell_units;
        let cell_high = cell_low + cell_units;
        let (low, high) = ((plot + self.low).xz(), (plot + self.high).xz());
        low.cmple(cell_high + border).all() && high.cmpge(cell_low - border).all()
    }

    /// Whether `at` lies in the box of the house on `plot`, or within `border` of it.
    pub(super) fn is_within(&self, plot: Vec3, at: Vec3, border: f32) -> bool {
        let at = at - plot;
        at.cmpge(self.low - border).all() && at.cmple(self.high + border).all()
    }

    pub(super) fn path(&self) -> &std::path::Path {
        &self.source.path
    }
}

impl Built {
    /// The stone of all of them, in the world.
    pub(super) fn faces(&self, register: &str) -> Result<Vec<[Vec3; 3]>, GroundError> {
        let house = match self.stone.get() {
            Some(house) => house,
            None => {
                let read = read_faces(&self.source, register, 0.0)?;
                self.stone.get_or_init(|| read)
            }
        };
        Ok(self
            .plots
            .iter()
            .flat_map(|&plot| house.iter().map(move |face| face.map(|at| at + plot)))
            .collect())
    }
}
