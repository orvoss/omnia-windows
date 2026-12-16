//! omnia's desktop core: the Matrix client and omnia's logic, with no UI.
//!
//! The Tauri shell (`app/`) calls into [`Omnia`] and forwards every [`CoreEvent`] to the UI. Nothing here knows
//! about Tauri, so it's tested on its own.

#![recursion_limit = "256"]

pub mod bug_report;
pub mod config;
pub mod diff;
pub mod events;
pub mod file_names;
pub mod gifs;
pub mod matrix;
pub mod omnia;
pub mod server;
pub mod theme_marketplace;

pub use events::{CoreEvent, Sink};
pub use matrix::Omnia;
