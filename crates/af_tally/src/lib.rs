#![forbid(unsafe_code)]
//! The offline Tally generator: one shape definition, evaluated as an integer height field.

pub mod crown;
pub mod data;
pub mod distance;
pub mod glyph;
pub mod height;
pub mod outline;
pub mod raster;
pub mod render;
pub mod seed;
pub mod sheet;
pub mod spec;
#[cfg(test)]
mod testkit;

/// The generator's version, folded into every Tally seed (ADD L717; owner call C20).
pub const GENERATOR_VERSION: u32 = 1;
