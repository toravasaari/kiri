//! The images a document refers to, and what is loaded of them.
//!
//! This is the stage between the document model and layout: each image URL
//! is resolved, and each diagram in a code block is drawn as an image, SVG
//! or raster, so layout and output work on pixels and never touch the file
//! system. A failure is a value, not an error for the whole document,
//! because the renderer still shows the alt text in place of an image it
//! could not load.
//!
//! The key of an image, the store of loaded images that layout reads, and
//! the plan of which images a document wants are the typesetting engine's
//! (`src/typeset/images/`), and this file re-exports them as
//! `kiri::images::…`. The functions that read files and run the renderers,
//! `load_with` and `load_parts`, are in `src/load/`. What is here is
//! the loading that `pipeline.rs` sets going, and the stamps that tell a
//! changed file. The threads that load are in `src/load/runner.rs`.
//!
//! What does not belong here is any new way to read, fetch or draw an
//! image, which is work for threads and programs, and nothing that decodes
//! a format or plans the images, which have files of their own in
//! `src/typeset/images/`.
//!
//! Reading and fetching go to the platform's work runner, as the loads in
//! `src/load/loads.rs` and `src/images/pipeline.rs` do, and decoding and
//! drawing from given data to the typesetting engine.
//!
//! Of the typesetting engine's items, `ImageKey`, `ReadingKey` and
//! `PlacedKey` are in `key.rs`, `ImageError` and `size` in `error.rs`,
//! `Images` and `Placeholder` in `store.rs`, `LoadOptions` and `Part` in
//! `options.rs`, and the plan of which images a document wants (`plan`,
//! `Wanted`, `collect_blocks`, `diagram_languages`) in `plan.rs`, all under
//! `src/typeset/images/`. This file declares the pipeline and the stamps,
//! and re-exports those items but `ReadingKey` and `PlacedKey`, which kiri
//! reaches through `crate::typeset::images`, with `Loads` from
//! `src/load/loads.rs`, as `kiri::images::…`.

mod pipeline;
mod stamps;

pub use crate::load::loads::{Arrived, Job, Loaded, Loads, STOPPING};
#[cfg(test)]
pub use crate::typeset::images::{CodeLook, heading_words, plain_words};
#[cfg_attr(
    kiri_dead_code,
    expect(unused_imports, reason = "tests/it/render_images.rs")
)]
pub use crate::typeset::images::{DEFAULT_MAX_FILE_SIZE, decode};
pub use crate::typeset::images::{
    Format, HeadingLook, HeadingWord, ImageError, ImageKey, Images, LevelLook, LoadOptions, Looks,
    MB, Part, Placeholder, Source, diagram_look, draw_heading,
};
pub(crate) use crate::typeset::images::{Wanted, plan};
pub use pipeline::{Loading, jobs, load_in_background, planned_keys, reload_in_background};
pub(crate) use pipeline::{asking, reload_pages, stop_pages};
pub use stamps::Stamps;

pub(crate) use crate::typeset::images::decode::{MAX_PIXELS, png_size};
pub(crate) use crate::typeset::images::url::read_at_most;

pub(crate) use crate::typeset::images::error::size;
