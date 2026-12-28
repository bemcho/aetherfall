//! The greenhouse that a player builds on a Plot: its stone joins the cells it reaches when they
//! are read, so that a body meets one mesh there.

use bevy::prelude::*;
use serde::Deserialize;

use super::{Cell, FileEntry, GroundError, NO_CELL, Source, read_faces};

/// What the index says of the greenhouse. Lengths count from the middle of its Plot.
#[derive(Deserialize)]
pub(super) struct GreenhouseEntry {
    #[serde(flatten)]
    file: FileEntry,
    low: [f32; 3],
    high: [f32; 3],
}

/// The one model that stands on every Plot whose shelf is built.
pub(super) struct Greenhouse {
    source: Source,
    low: Vec3,
    high: Vec3,
}

/// The greenhouses that a tile is read with.
pub(super) struct Built {
    pub(super) source: Source,
    pub(super) plots: Vec<Vec3>,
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
            low,
            high,
        })
    }

    pub(super) fn on(&self, plots: Vec<Vec3>) -> Built {
        Built {
            source: self.source.clone(),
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

    /// Whether a body at `feet` could be caught in the house if it rose on `plot` now.
    pub(super) fn would_catch(&self, plot: Vec3, feet: Vec3, border: f32) -> bool {
        let feet = feet - plot;
        feet.cmpge(self.low - border).all() && feet.cmple(self.high + border).all()
    }
}

impl Built {
    /// The stone of all of them, in the world.
    pub(super) fn faces(&self, register: &str) -> Result<Vec<[Vec3; 3]>, GroundError> {
        let house = read_faces(&self.source, register, 0.0)?;
        Ok(self
            .plots
            .iter()
            .flat_map(|&plot| house.iter().map(move |face| face.map(|at| at + plot)))
            .collect())
    }
}
