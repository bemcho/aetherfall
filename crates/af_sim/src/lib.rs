//! Aetherfall's deterministic match simulation.

#![forbid(unsafe_code)]
#![deny(clippy::float_arithmetic)]

pub mod body;
pub mod combat;
pub mod command;
pub mod data;
pub mod economy;
pub mod event;
pub mod fall;
pub mod fixed;
pub mod grid;
pub mod hash;
pub mod ids;
pub mod map;
mod movement;
pub mod outcome;
pub mod sim;
pub mod squad;
#[cfg(any(test, feature = "testkit"))]
pub mod testkit;
pub mod tide;
pub mod trace;
mod vision;

pub use combat::Cover;
pub use command::{Action, Command, Refusal};
pub use event::{AnchorPart, LossCause, SimEvent};
pub use fixed::*;
pub use ids::*;
pub use sim::{SetupError, Sim};
pub use squad::{BridgeEnd, Dest, Order, Place, Squad, Target};
