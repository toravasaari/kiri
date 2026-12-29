//! Copying with `c` and Enter.
//!
//! It copies the text of a selected code block and the address of a selected
//! link. With nothing selected on the screen, `c` takes the first code block on
//! it. The text of a block is the one the document model has, as a copy of the
//! text between its two ends gives it: exact, without the last line break. A
//! text over `clipboard::LIMIT` is not sent, and the status line says so. A
//! whole file shown as code is copied by `c` alone, as it is no Tab stop.

use std::ops::Range;
use std::time::Instant;

use crate::present::clipboard;
use crate::session::document::DocumentState;
use crate::session::edition::Held;
use crate::session::frame::Layout;
use crate::session::links::{Kind, Placed};
use crate::session::state::{State, Told};
use crate::session::step::Effect;
use crate::typeset::locate::Map;
use crate::typeset::position::Pos;
use crate::typeset::targets::Goes;

impl State {
    /// Answers `c`: copies the selected stop on the screen, or else the first
    /// code block on the screen, a whole file among them.
    pub(super) fn copy(&mut self, layout: &mut Layout, now: Instant) -> Vec<Effect> {
        let doc = doc!(self);
        if let Some(at) = doc.stop_on_screen(layout) {
            return self.copy_stop(at, now);
        }
        match first_code_on_screen(doc, layout) {
            Some((range, whole_file)) => {
                // A whole file is no stop, so it is copied without a selection.
                if let (false, Some(edition)) = (whole_file, doc.edition.as_ref()) {
                    doc.stop_selection.selected = Some(Held::new(edition, range.clone()));
                }
                self.copy_text(&range, now)
            }
            None => {
                self.told = Some(Told::fading("no code block on the screen", now));
                Vec::new()
            }
        }
    }

    /// Copies the selected stop `at`, as `c` and Enter both do: the text of
    /// a code block, the address of a link as it is written. A picture, and a
    /// link to a page of a PDF, have no text to copy.
    pub(super) fn copy_stop(&mut self, at: Placed, now: Instant) -> Vec<Effect> {
        match at.stop.kind {
            Kind::Code => self.copy_text(&at.stop.range, now),
            Kind::Link {
                goes: Goes::Page(_),
                ..
            }
            | Kind::Picture { .. } => {
                self.told = Some(Told::fading("no text to copy", now));
                Vec::new()
            }
            Kind::Link { url, .. } => self.send(url, "link copied", now),
        }
    }

    /// Copies the text between the two ends of `range`, and says how many
    /// lines it is.
    fn copy_text(&mut self, range: &Range<Pos>, now: Instant) -> Vec<Effect> {
        let doc = doc!(self);
        let text = doc
            .edition
            .as_ref()
            .map(|edition| edition.text.text(range))
            .unwrap_or_default();
        let lines = text.split('\n').count();
        let said = match lines {
            1 => "copied 1 line".to_owned(),
            lines => format!("copied {lines} lines"),
        };
        self.send(text, &said, now)
    }

    /// Puts `text` on the clipboard and says `said`, or says that it is too
    /// long, and puts nothing there.
    pub(super) fn send(&mut self, text: String, said: &str, now: Instant) -> Vec<Effect> {
        if !clipboard::fits(&text) {
            self.told = Some(Told::new(clipboard::TOO_LONG.to_owned()));
            return Vec::new();
        }
        self.told = Some(Told::fading(said, now));
        vec![Effect::Copy(text)]
    }
}

/// The range of the first code block on the screen, a whole file included,
/// and whether it is one.
///
/// The rule: it is the first, in document order, of the blocks and whole
/// files of which some row is in the window, on a line that is not covered.
/// The rows of a block are those of its box, and the rows of a whole file
/// every row that shows it, a blank one at its start or end too.
fn first_code_on_screen(doc: &DocumentState, layout: &Layout) -> Option<(Range<Pos>, bool)> {
    let edition = doc.edition.as_ref()?;
    let seen = layout.seen();
    let visible = layout.view.uncovered();
    let shows = |rows: &Range<usize>| rows.start < visible.end && rows.end > visible.start;
    // A whole file has no box. It is on the screen when the block it is may be
    // shown on the visible lines (`Map::near`), which does not walk its text.
    // The range of the block, not of the code: the blank rows of a text layout
    // are at the place of the block, before its text.
    let shown = seen.map.span_of(visible.clone());
    edition
        .targets
        .codes
        .iter()
        .find(|code| {
            let at = &code.range.start;
            match code.whole_file {
                true => shown.as_ref().is_some_and(|span| {
                    let block = Pos::block(at.file, &at.path)..Pos::end(at.file, &at.path);
                    Map::near(span, &block)
                }),
                false => (seen.map.code_box(seen.lines, at)).is_some_and(|rows| shows(&rows)),
            }
        })
        .map(|code| (code.range.clone(), code.whole_file))
}
