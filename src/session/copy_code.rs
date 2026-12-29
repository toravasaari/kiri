//! Copying with `c`, Enter and a click.
//!
//! It copies the text of a selected code block and the address of a selected
//! link. With nothing selected on the screen, `c` takes the first code block on
//! it. The text of a block is the one the document model has, as a copy of the
//! text between its two ends gives it: exact, without the last line break. A
//! text over `clipboard::LIMIT` is not sent, and the status line shows why. A
//! whole file shown as code is copied by `c` alone, as it is no Tab stop. A
//! click in the box of a code block selects the block and copies it, whether
//! or not the code itself is in the window. While the status line shows that
//! the selected block was copied, its copy icon is a check mark.
//!
//! A click's selection lasts as long as the message of its copy: it is let go
//! when the message fades, when the next key takes it or when another message
//! takes its place. Tab and Shift+Tab move the selection, and Enter and `c`
//! use it when its block is on the screen: they act on the block first, and
//! the selection then stays until Esc, as one they make does. A click on a
//! block selected so makes it a click's.

use std::ops::Range;
use std::time::Instant;

use crate::present::clipboard;
use crate::session::document::DocumentState;
use crate::session::edition::Held;
use crate::session::frame::Layout;
use crate::session::links::{Kind, Placed, overlap};
use crate::session::sources::ViewId;
use crate::session::state::{State, Told};
use crate::session::step::Effect;
use crate::typeset::position::Pos;
use crate::typeset::targets::Goes;

impl State {
    /// Answers a click at column `column`, counted from 1, of line `line`
    /// that is in the box of a code block: the block is selected and copied.
    /// `None` when no box is there.
    pub(super) fn click_code(
        &mut self,
        line: usize,
        column: u16,
        layout: &Layout,
        now: Instant,
    ) -> Option<Vec<Effect>> {
        let doc = doc!(self);
        let edition = doc.edition.as_ref()?;
        let seen = layout.seen();
        let column = usize::from(column).checked_sub(1)?;
        let at = seen.map.code_at(seen.lines, line, column)?;
        let range = (edition.targets.codes.iter())
            .map(|code| &code.range)
            .find(|range| range.start.file == at.file && range.start.path == at.path)?
            .clone();
        doc.stop_selection
            .select_by_click(Held::new(edition, range.clone()));
        let effects = self.copy_text(&range, true, now);
        if let Some(told) = &mut self.told {
            told.of_click = true;
        }
        Some(effects)
    }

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
                    doc.stop_selection.select(Held::new(edition, range.clone()));
                }
                self.copy_text(&range, !whole_file, now)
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
            Kind::Code => self.copy_text(&at.stop.range, true, now),
            Kind::Link {
                goes: Goes::Page(_),
                ..
            }
            | Kind::Picture { .. } => {
                self.told = Some(Told::fading("no text to copy", now));
                Vec::new()
            }
            Kind::Link { url, .. } => self.send(url, "link copied", None, now),
        }
    }

    /// Copies the text between the two ends of `range`, and shows how many
    /// lines it is. With `selected`, the range is the selected block's, which
    /// then shows that it was copied.
    fn copy_text(&mut self, range: &Range<Pos>, selected: bool, now: Instant) -> Vec<Effect> {
        let doc = doc!(self);
        let copied_in = selected.then_some(doc.view);
        let text = doc
            .edition
            .as_ref()
            .map(|edition| edition.text.text(range))
            .unwrap_or_default();
        let lines = text.split('\n').count();
        let message = match lines {
            1 => "copied 1 line".to_owned(),
            lines => format!("copied {lines} lines"),
        };
        self.send(text, &message, copied_in, now)
    }

    /// Puts `text` on the clipboard and shows `message`, or shows that the
    /// text is too long, and puts nothing there. `copied_in` is the view
    /// whose selected block the text is of.
    pub(super) fn send(
        &mut self,
        text: String,
        message: &str,
        copied_in: Option<ViewId>,
        now: Instant,
    ) -> Vec<Effect> {
        if !clipboard::fits(&text) {
            self.told = Some(Told::new(clipboard::TOO_LONG.to_owned()));
            return Vec::new();
        }
        self.told = Some(Told {
            copied_in,
            ..Told::fading(message, now)
        });
        vec![Effect::Copy(text)]
    }
}

/// The range of the first code block on the screen, a whole file included,
/// and whether it is one.
///
/// The rule: it is the first, in document order, of the blocks and whole
/// files of which a row is in the window, on a line that is not covered.
/// The rows of a block are those of its box: its code, its blank lines and
/// the rows above and below them, but no notice under it. The rows of a
/// whole file, which has no box, are all that are of its block: text, blank
/// lines, the padding a reading page puts round them and the notices under
/// them. The header of a file among several, which shows its name, is no row
/// of the whole file.
fn first_code_on_screen(doc: &DocumentState, layout: &Layout) -> Option<(Range<Pos>, bool)> {
    let edition = doc.edition.as_ref()?;
    let seen = layout.seen();
    let visible = layout.view.uncovered();
    edition
        .targets
        .codes
        .iter()
        .find(|code| {
            let at = &code.range.start;
            match code.whole_file {
                true => seen.map.block_on(seen.lines, at, visible.clone()),
                false => {
                    (seen.map.code_box(seen.lines, at)).is_some_and(|rows| overlap(&rows, &visible))
                }
            }
        })
        .map(|code| (code.range.clone(), code.whole_file))
}
