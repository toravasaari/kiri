//! What the pager is told besides the document: its options, and the types
//! of what it asks the frontend for, such as the jobs of the images.

use std::ffi::OsString;
use std::path::Path;

use super::SettingsCheck;
use crate::config::ImageMemory;
use crate::images::Job;
use crate::load::watch::SourceFiles;
use crate::present::adapter::Sending;
use crate::present::ledger::{DEFAULT_IMAGE_BUDGET_MB, DEFAULT_IMAGE_MEMORY_MB};
use crate::session::settings::{PagerSettings, SearchCase};
use crate::typeset::caps::{Capabilities, PaneView};
use crate::typeset::diagnostic::Diagnostic;
use crate::typeset::driver::Content;
use crate::typeset::images::size::PageRoom;
use crate::typeset::reading::engine::Reading;

/// What the pager is told besides the document.
pub struct Options<'a> {
    /// The columns the document is laid out in, when the window's are not
    /// to decide.
    pub width: Option<u16>,
    /// What the reader's settings ask of the pager's state.
    pub pager: PagerSettings,
    /// The files behind the session's sources, which the pager reads again
    /// and looks at; `None` when no source has one.
    pub files: Option<&'a mut dyn SourceFiles>,
    /// The warnings about the document as first read, which the pager
    /// tells as it does those of a reload.
    pub warnings: Vec<Diagnostic>,
    /// The reading mode that `M` turns on, when the document is shown
    /// without it; `M` turns reading mode off when it is on.
    pub reading: Option<Reading>,
    /// What the images of the content shown are, which the pager loads in
    /// the background: nothing is wanted without it.
    pub planner: Option<Planner<'a>>,
    /// The most bytes of images the terminal may hold, as the encoder's
    /// budget counts them, from the reader's `image_memory` setting.
    pub image_memory: usize,
    /// The most bytes of decoded pictures kiri keeps: past it the pager lets
    /// go of those far from the view and reads them again when they come
    /// near.
    pub image_budget: usize,
    /// What the pager's encoder sends by: the sending half of the profile
    /// that goes with the capabilities in the inputs.
    pub sending: Sending,
    /// Whether a copy is wrapped in tmux's passthrough although the
    /// capabilities do not say so: in ansi mode, where the frontend readied
    /// tmux for it (`term::ready_copy`).
    pub wraps_copy: bool,
    /// Resolves the settings again; `None` when the settings are not
    /// watched.
    pub settings: Option<SettingsCheck<'a>>,
    /// Asks tmux about the pane: for its place again (`Effect::AskPlace`), and
    /// whether an answer of the terminal reaches it. `None` when there is no
    /// pane to ask about. The answer is `None` when tmux does not answer: the
    /// place known stays, and nothing is asked of the terminal.
    pub place: Option<PaneAsk<'a>>,
    /// The warnings of the fonts that the pages of the PDFs shown lack,
    /// which leaves their text out; `None` when no PDF is.
    pub missing_fonts: Option<MissingFonts<'a>>,
    /// The reader's editor, `VISUAL` or else `EDITOR`, which `E` starts; `None`
    /// when neither is set.
    pub editor: Option<OsString>,
}

/// What asks tmux about kiri's pane: `term::tmux::place`, which
/// the frontend gives the environment. With `true` it waits only a moment for
/// the answer: a question that is asked again later can do without one, but a
/// pane whose place is not known would be drawn wrong.
pub type PaneAsk<'a> = Box<dyn Fn(bool) -> Option<PaneView> + 'a>;

/// What asks the PDFs' workers for the warnings of fonts their pages lack,
/// without waiting for the page at work.
pub type MissingFonts<'a> = Box<dyn Fn() -> Vec<Diagnostic> + 'a>;

/// What a planner plans for: the content of a view, the number the keys
/// of its first document's images carry, and the file each document was
/// read from.
pub struct Planned<'a> {
    pub content: Content<'a>,
    pub first: usize,
    pub paths: Vec<Option<&'a Path>>,
}

/// The jobs of the images `planned` wants, shown on a terminal with the
/// caps given, with reading mode on or not, in the order of the documents.
/// The pager asks for them again when the document is read again, when
/// reading mode turns on or off and when the cells change, and loads
/// those it does not hold, the ones nearest the view first.
pub type Planner<'a> = Box<dyn FnMut(Planned<'_>, &Capabilities, bool, PageRoom) -> Vec<Job> + 'a>;

impl Options<'_> {
    /// A window's width to decide the layout, searches that treat case as
    /// `case` says, and no files to read again.
    pub fn new(case: SearchCase) -> Self {
        Options {
            width: None,
            pager: PagerSettings::new(case),
            files: None,
            warnings: Vec::new(),
            reading: None,
            planner: None,
            image_memory: ImageMemory::<false>(DEFAULT_IMAGE_MEMORY_MB).bytes(),
            image_budget: ImageMemory::<true>(DEFAULT_IMAGE_BUDGET_MB).bytes(),
            sending: Sending::default(),
            wraps_copy: false,
            settings: None,
            place: None,
            missing_fonts: None,
            editor: None,
        }
    }
}
