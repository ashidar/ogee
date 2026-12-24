//! ogee — a terminal UI for the Source Control workflow of modern editors.
//!
//! The crate is split into a read layer (`git`), a state machine (`app`) and
//! pure rendering (`ui`). Every git operation goes through [`git::Repo`] so
//! that command logging, environment handling and error reporting stay in one
//! place.

pub mod app;
pub mod clipboard;
pub mod command;
pub mod config;
pub mod explorer;
pub mod file_search;
pub mod fuzzy;
pub mod git;
pub mod image_preview;
pub mod input;
pub mod palette;
pub mod search;
pub mod syntax;
pub mod terminal;
pub mod ui;
