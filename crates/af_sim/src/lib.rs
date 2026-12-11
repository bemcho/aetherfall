//! Aetherfall's deterministic match simulation.

#![forbid(unsafe_code)]
#![deny(clippy::float_arithmetic)]

pub mod command;
pub mod data;
pub mod event;
pub mod fixed;
pub mod grid;
pub mod hash;
pub mod ids;
pub mod map;
mod movement;
pub mod sim;
pub mod squad;
pub mod trace;

pub use command::{Action, Command, Refusal};
pub use event::SimEvent;
pub use fixed::*;
pub use ids::*;
pub use sim::{SetupError, Sim};
pub use squad::{Dest, Order, Place, Squad};
