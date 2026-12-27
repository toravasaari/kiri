//! Files of a stream laid out again in place: their new lines take the place
//! of the old ones, and the lines of the other files stay.
//!
//! The rule: *the layout after it is the one that laying out everything anew
//! gives.* `in_place/props.rs` tries it with files of mixed kinds in any
//! order, in both engines, whole and not. What may differ is only what no line
//! shows: which stretches and pages far from the view are laid out, and what is
//! known of the colours.
//!
//! [`Laid::lay_again`] lays each file out into lines of its own, as if it were
//! the next one to come, and then puts them where the old ones were. Laid out
//! among the others, the band of an image loading on its last line would settle
//! on the blank line before the next file. What names a line after the file
//! moves along: the checkpoints and the parts of the files after it. The
//! blocks are numbered within their file, so no line of another file changes.
//! The map of the lines is made again when it is asked.
//!
//! Other near pages change the lines of a PDF only when they are others in
//! that PDF ([`near_differs`]).
//!
//! A layout that is not whole is laid out up to some file. One before it is
//! laid out again as above. When it is that file itself, the layout goes back
//! to its start and on from there, and of one after it only the blocks change.
//! A file that is not wanted whole is laid out as far as it is, and the layout
//! goes on from there: the files after it are laid out again too.

use std::ops::Range;
use std::time::Duration;

use crate::typeset::driver::{Content, Unit, add_unit, units};
use crate::typeset::inputs::{Inputs, NearPages};
use crate::typeset::laid::Laid;
use crate::typeset::model::{Block, Document};
use crate::typeset::near::{Kind, Part, keeps, let_page_go};
use crate::typeset::progress::{Checkpoint, Progress, Run, begin_pictures, frontier_after, lay};
use crate::typeset::style::Line;

/// Whether `new` lays out other lines than `old` for the pages of `document`,
/// file `file` of a stream: other pages of it are their rows, or a stand-in has
/// another height. With `None` every page is its rows.
pub(crate) fn near_differs(
    old: Option<&NearPages>,
    new: Option<&NearPages>,
    file: usize,
    document: &Document,
) -> bool {
    let near =
        |near: Option<&NearPages>, page| near.is_none_or(|near| near.pages.contains(&(file, page)));
    let rows = |near: Option<&NearPages>| near.map(|near| near.rows);
    document.blocks.iter().any(|block| match block {
        Block::PdfPage(page) => {
            let (was, is) = (near(old, page.number), near(new, page.number));
            was != is || (!is && rows(old) != rows(new))
        }
        _ => false,
    })
}

impl Laid {
    /// Lays the files numbered `files` of `content` out again with `inputs`,
    /// in the place of their lines, each until it has as many lines as
    /// `until` says of it, or is whole. `content` has as many files as the
    /// layout was begun with, and those that are not named are as they were;
    /// `inputs` differ from those of the layout in nothing that another file
    /// is laid out by. Whether it could: lines that were laid out whole
    /// elsewhere are left as they are.
    pub fn lay_again(
        &mut self,
        content: Content,
        inputs: &Inputs,
        files: impl IntoIterator<Item = usize>,
        until: impl Fn(usize) -> usize,
    ) -> bool {
        let Some((lines, blocks, progress)) = self.stepping() else {
            return false;
        };
        let shown = units(content, progress.first, progress.at);
        for file in files {
            let Some(unit) = shown.get(file) else {
                continue;
            };
            blocks.clear_file(unit.number);
            add_unit(blocks, unit, inputs);
            let Some(old) = lines_of(&progress.run, file, lines.len()) else {
                continue;
            };
            // The file the layout is in goes on from its start.
            let until = match progress.run.now.file == file {
                true => 0,
                false => until(file),
            };
            begin_pictures(inputs, unit.keys..unit.keys + 1);
            let run = Run::at(Checkpoint::of_file(file, 0));
            let kept = std::mem::replace(&mut progress.run, run);
            // A view past the file is near none of its new lines.
            let near = progress.near.take();
            let here = near.clone().filter(|near| near.start < old.end);
            progress.near = here.map(|near| moved(near, old.start, 0));
            let mut new = Vec::new();
            lay(progress, &shown[..=file], inputs, (blocks, &mut new), until);
            progress.near = near;
            let new = (std::mem::replace(&mut progress.run, kept), new);
            put_in_place(progress, &shown, file, lines, (old, new));
        }
        // As a new layout has, it has all its time for the colours.
        progress.run.colours.spent = Duration::ZERO;
        self.remade();
        true
    }
}

/// The lines of the file numbered `file` in the layout that `run` is of, which
/// has `count` lines, with the blank line before it; `None` when none of it is
/// laid out.
fn lines_of(run: &Run, file: usize, count: usize) -> Option<Range<usize>> {
    // Every file that has begun has its start among the checkpoints.
    let start = |file: usize| {
        let at = run.saved.partition_point(|saved| saved.file < file);
        let saved = run.saved.get(at).filter(|saved| saved.file == file);
        saved.map(|saved| saved.lines)
    };
    match run.now.file.checked_sub(file)? {
        0 => Some(start(file).unwrap_or(count)..count),
        _ => Some(start(file)?..start(file + 1).unwrap_or(count)),
    }
}

/// Where `line`, which is at `old` or after it, is when what was at `old` is
/// at `new`.
fn at(line: usize, old: usize, new: usize) -> usize {
    line - old + new
}

/// Where `lines` are when what was at `old` is at `new`; a line before `old`
/// counts as at it.
fn moved(lines: Range<usize>, old: usize, new: usize) -> Range<usize> {
    let to = |line: usize| line.saturating_sub(old) + new;
    to(lines.start)..to(lines.end)
}

/// Moves what `checkpoint` says of lines as [`at`] does.
fn move_checkpoint(checkpoint: &mut Checkpoint, old: usize, new: usize) {
    checkpoint.lines = at(checkpoint.lines, old, new);
    checkpoint.settled = at(checkpoint.settled, old, new);
}

/// Moves what `run` says of the lines of its files from the one numbered `from`
/// on as [`at`] does.
fn move_run(run: &mut Run, from: usize, old: usize, new: usize) {
    let first = run.saved.partition_point(|saved| saved.file < from);
    for saved in &mut run.saved[first..] {
        move_checkpoint(saved, old, new);
    }
    if run.now.file >= from {
        move_checkpoint(&mut run.now, old, new);
    }
    let first = run.parts.partition_point(|part| part.from.file < from);
    for part in &mut run.parts[first..] {
        part.lines = at(part.lines.start, old, new)..at(part.lines.end, old, new);
        move_checkpoint(&mut part.from, old, new);
    }
}

/// Puts the layout `run` of the file numbered `file` alone, of the lines
/// `new`, in the place of the lines `old` of `lines`, the layout of `shown`
/// that `progress` is of. The files after it stay when it is whole, and are
/// not laid out any more when it is not.
fn put_in_place(
    progress: &mut Progress,
    shown: &[Unit],
    file: usize,
    lines: &mut Vec<Line>,
    (old, (mut run, new)): (Range<usize>, (Run, Vec<Line>)),
) {
    let (start, whole) = (old.start, run.now.file > file);
    let end = start + new.len();
    move_run(&mut run, file, 0, start);
    let kept = &mut progress.run;
    let after = match whole {
        true => {
            move_run(kept, file + 1, old.end, end);
            if let Some(near) = progress.near.take() {
                let after = near.start >= old.end;
                progress.near = Some(if after {
                    moved(near, old.end, end)
                } else {
                    near
                });
            }
            lines.splice(old, new);
            file + 1
        }
        false => {
            lines.truncate(start);
            lines.extend(new);
            (kept.now, kept.truth, kept.done) = (run.now, run.truth, false);
            usize::MAX
        }
    };
    let saved = |of: usize| kept.saved.partition_point(|saved| saved.file < of);
    let (from, to) = (saved(file), saved(after));
    kept.saved.splice(from..to, run.saved);
    let parts = |of: usize| kept.parts.partition_point(|part| part.from.file < of);
    let (from, to) = (parts(file), parts(after));
    // A layout stops where its lines are settled, so no page waits to be let
    // go by its number among the parts.
    debug_assert!(kept.behind.is_empty() && run.behind.is_empty());
    kept.parts.splice(from..to, run.parts);
    // The new stretches have their highlighting to take on.
    kept.colours.next = kept.colours.next.min(from);
    kept.frontier = match kept.done {
        true => None,
        false => frontier_after(shown, &kept.now),
    };
    one_newest_page(progress, lines);
}

/// Has the newest page of reading mode among the parts be the only one that is
/// noted so, as a layout made in one go has it: a file laid out apart has a
/// newest page of its own. The others are let go, but for those near the view.
fn one_newest_page(progress: &mut Progress, lines: &mut [Line]) {
    let is_page = |part: &Part| matches!(part.kind, Kind::Page { .. });
    let parts = &mut progress.run.parts;
    let Some(newest) = parts.iter().rposition(is_page) else {
        return;
    };
    for part in &mut parts[..newest] {
        if part.last && is_page(part) {
            part.last = false;
            let near = progress.near.as_ref();
            if !near.is_some_and(|near| keeps(&part.lines, near)) {
                let_page_go(part, lines);
            }
        }
    }
}

#[cfg(test)]
mod props;
#[cfg(test)]
mod tests;
