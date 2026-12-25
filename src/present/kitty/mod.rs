//! kitty's escape sequences: the graphics protocol, the text sizing protocol,
//! and the queries that show whether a terminal supports them.
//!
//! Every kitty-specific sequence lives in this directory, and so does the
//! adapter that serves the contract of `present/adapter.rs` with them.

pub mod adapter;
pub mod graphics;
pub mod placed;
pub mod query;
pub mod still;
pub mod text;
