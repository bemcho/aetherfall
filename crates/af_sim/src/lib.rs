//! Aetherfall's deterministic match simulation.

#![forbid(unsafe_code)]
#![deny(clippy::float_arithmetic)]

pub mod data;
pub mod fixed;
pub mod hash;
pub mod ids;

pub use fixed::*;
pub use ids::*;
