#![forbid(unsafe_code)]
#![deny(clippy::float_arithmetic)]

pub mod calendar;
pub mod carried;
pub mod command;
pub mod covenant;
pub mod data;
pub mod day_book;
pub mod docket;
pub mod events;
pub mod ids;
pub mod jobs;
pub mod ledger;
pub mod measures;
pub mod next_step;
pub mod pattern_book;
pub mod playtest;
pub mod purse;
pub mod question;
pub mod rate;
pub mod report;
pub mod save;
mod save_fit;
pub mod schedule;
pub mod shelf;
pub mod sim;
pub mod summary;
pub mod tender;
#[cfg(any(test, feature = "testkit"))]
pub mod testkit;
pub mod time;
pub mod trace;
pub mod trial;
pub mod weighing;
