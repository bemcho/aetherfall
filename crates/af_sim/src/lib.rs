//! Aetherfall's deterministic match simulation.

#![forbid(unsafe_code)]
#![deny(clippy::float_arithmetic)]

pub mod data;
pub mod fixed;
pub mod grid;
pub mod hash;
pub mod ids;
pub mod map;

pub use fixed::*;
pub use ids::*;
