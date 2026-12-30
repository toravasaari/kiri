//! kiri renders Markdown documents for the terminal.
//!
//! The library declares the four parts below the platform, the base
//! (`base`), the typesetting engine (`typeset`), the terminal layer
//! (`present`) and the state engine (`session`), and the platform's modules
//! around them. Each part's root exports its public surface.

// Test names carry two underscores before a suffix such as `__child`.
#![cfg_attr(test, allow(non_snake_case))]

pub mod base;
pub mod child;
pub mod config;
pub mod diagrams;
pub mod doctor;
pub mod frontend;
pub mod heap;
pub mod images;
pub mod list;
pub mod load;
pub mod pager;
pub mod panics;
pub mod present;
pub mod session;
pub mod term;
pub mod typeset;

#[cfg(test)]
mod testing;

// The check of a layout made in steps is shared with the integration tests,
// which name the crate `kiri`.
#[cfg(test)]
extern crate self as kiri;
#[cfg(test)]
#[path = "../tests/it/common/steps.rs"]
#[allow(dead_code)]
pub(crate) mod steps;
