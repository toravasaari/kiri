//! The diagram languages that kiri draws itself: each has a file here, and
//! one entry in `language.rs`. A program that draws a language is run by
//! the platform, in `src/diagrams/` and `src/load/`.
//!
//! The types for a request and its reply are in `request.rs`, the `Renderer`
//! trait and the renderers built in are in `renderer.rs`, and the names of
//! the languages in messages are in `names.rs`.
//!
//! The modules are `error`, `language`, `math`, `mermaid`, `names`, `output`,
//! `renderer` and `request`.

pub(crate) mod error;
pub(crate) mod language;
pub(crate) mod math;
pub(crate) mod mermaid;
pub(crate) mod names;
pub(crate) mod output;
pub(crate) mod renderer;
pub(crate) mod request;
