#![forbid(unsafe_code)]
//! The offline Tally generator: one shape definition, evaluated as an integer height field.

pub mod data;
pub mod outline;
pub mod raster;
pub mod seed;
pub mod spec;

/// The generator's version, folded into every Tally seed (ADD L717; owner call C20).
pub const GENERATOR_VERSION: u32 = 1;
