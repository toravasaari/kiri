//! The settings that the route adjusts for its files, which are not what
//! the files are shown with: `paging`, `diagrams` and `reading`. A short
//! followed file is paged, a file shown as text keeps its diagrams as
//! source, and a file of tables or text keeps the text layout. The
//! functions that decide it are in `src/session/plan.rs`; this holds
//! their answers for the run, so that whatever reads one takes it from
//! here.

use crate::config::Settings;
use crate::session::plan::{self, Files};
use crate::session::settings::Paging;

/// What the run shows its files with, where the settings leave a choice
/// to the files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Adjusted {
    /// Whether and when the files are paged.
    pub(crate) paging: Paging,
    /// Whether diagrams are drawn.
    pub(crate) diagrams: bool,
    /// Whether reading mode is on.
    pub(crate) reading: bool,
}

impl Adjusted {
    /// The settings `settings` come to for `files`, with `reading_named`
    /// telling whether reading mode was named.
    pub(super) fn for_files(settings: &Settings, files: &Files, reading_named: bool) -> Self {
        Adjusted {
            paging: plan::paging(settings.paging, files, settings.follow),
            diagrams: plan::diagrams(settings.diagrams, files),
            reading: plan::reading_for(settings.reading, reading_named, files),
        }
    }

    /// What a report that kiri writes itself is shown with: `paging` as the
    /// caller gives it, and reading mode only when it was named.
    pub(super) fn for_report(settings: &Settings, paging: Paging, reading_named: bool) -> Self {
        Adjusted {
            paging,
            diagrams: settings.diagrams,
            reading: plan::reading_for_report(settings.reading, reading_named),
        }
    }

    /// `settings` as they are, for the simulated frontend's files that do
    /// not come through the route.
    #[cfg(test)]
    pub(super) fn unadjusted(settings: &Settings) -> Self {
        Adjusted {
            paging: settings.paging,
            diagrams: settings.diagrams,
            reading: settings.reading,
        }
    }
}
