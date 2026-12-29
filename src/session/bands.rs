//! Reading mode's bands in the pager: the code blocks and tables that scroll
//! sideways. The module keeps how far each is scrolled, and which one is
//! selected: the topmost on the screen, or the one a click or a search selects.

use std::ops::Range;

use crate::session::edition::{Aligned, Edition, Held, Moves};
use crate::typeset::block::BlockInfo;
use crate::typeset::locate::{Band, Hidden, Map};
use crate::typeset::position::Pos;
use crate::typeset::reading::engine;
use crate::typeset::style::Line;

/// A band, by the innermost block it shows and its number among the bands
/// of that block (a block that a page break cuts has more than one), so that
/// it is found again in a new layout, and in a new version of the document
/// where the block is. The stretches of a code block that is cut in stretches
/// are one band: each goes on from the one before and has its number.
type BandId = (Option<BlockInfo>, usize);

impl Aligned for (Option<BlockInfo>, usize) {
    fn aligned(&self, moves: &Moves) -> Option<Self> {
        let block = match &self.0 {
            Some(block) => {
                let path = moves.block(block.file(), block.path())?;
                Some(BlockInfo::new(block.file(), path))
            }
            None => None,
        };
        Some((block, self.1))
    }
}

/// How far each band is scrolled, and which one is selected.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Scrolled {
    offsets: Vec<(BandId, u32)>,
    selected: Option<BandId>,
}

impl Aligned for Scrolled {
    /// A band whose block is gone is forgotten, and the selection with it.
    fn aligned(&self, moves: &Moves) -> Option<Self> {
        Some(Self {
            offsets: (self.offsets.iter())
                .filter_map(|(id, offset)| Some((id.aligned(moves)?, *offset)))
                .collect(),
            selected: self.selected.as_ref().and_then(|id| id.aligned(moves)),
        })
    }
}

/// How far each band is scrolled, and which one is selected, with the
/// version of the document they are of.
#[derive(Debug, Default)]
pub(crate) struct Bands {
    held: Option<Held<Scrolled>>,
    /// What was brought into view while the lines that show it were not laid
    /// out, or were of a page that was let go: the band it is in is scrolled
    /// to it, or selected, when they are. The view's `Need::Reveal` holds the
    /// same range and is not this: the view's is settled once the lines that
    /// stand in for a page are past it, and this one only when the page
    /// itself is laid out, so each is cleared at its own time.
    waiting: Option<Waiting>,
}

/// What a band waits for.
#[derive(Debug)]
struct Waiting {
    range: Range<Pos>,
    /// Whether it is the code of a block, whose band is selected and not
    /// scrolled.
    code: bool,
}

/// Which way, and how far, a key scrolls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    Left,
    Right,
    PageLeft,
    PageRight,
}

impl Bands {
    /// How the bands are in `edition`: nothing is scrolled or selected in
    /// another version than the one they were put in.
    fn at(&self, edition: &Edition) -> Scrolled {
        (self.held.as_ref())
            .and_then(|held| held.get(edition))
            .cloned()
            .unwrap_or_default()
    }

    fn put(&mut self, edition: &Edition, scrolled: Scrolled) {
        self.held = Some(Held::new(edition, scrolled));
    }

    /// For tests: the offsets that are not zero, and whether a band is
    /// selected, whatever version they are of.
    #[cfg(test)]
    pub(crate) fn scrolled_and_selected(&self) -> (Vec<u32>, bool) {
        let Some(held) = &self.held else {
            return (Vec::new(), false);
        };
        let scrolled = held.value();
        let offsets = (scrolled.offsets.iter())
            .map(|(_, offset)| *offset)
            .filter(|offset| *offset > 0)
            .collect();
        (offsets, scrolled.selected.is_some())
    }

    /// Waits for the lines that show `range` to be laid out, to scroll the
    /// band that shows it to it then.
    pub(crate) fn wait_to_show(&mut self, range: &Range<Pos>) {
        let (range, code) = (range.clone(), false);
        self.waiting = Some(Waiting { range, code });
    }

    /// Waits for the box of the block of code at `range` to be laid out, to
    /// select the band it is in then.
    pub(crate) fn wait_to_select(&mut self, range: &Range<Pos>) {
        let (range, code) = (range.clone(), true);
        self.waiting = Some(Waiting { range, code });
    }

    /// Scrolls the band that shows the range that waited for its lines, now
    /// that `map` of `lines` has them: whether that changed a band. A range
    /// that is still on lines that stand in for a page, or not laid out,
    /// goes on waiting, and one that has no band is not waited for any more.
    pub(crate) fn show_waiting(
        &mut self,
        edition: &Edition,
        (map, lines): (&Map, &[Line]),
    ) -> bool {
        let Some(waiting) = self.waiting.take() else {
            return false;
        };
        let range = &waiting.range;
        if waiting.code {
            if map.code_box(lines, &range.start).is_none() {
                self.waiting = map.not_laid_out(range).then_some(waiting);
                return false;
            }
            let line = map.line_of(&range.start);
            return line.and_then(|line| self.select_at(edition, map, line)) == Some(true);
        }
        match map.drawn_rows(lines, range) {
            Ok((parts, rows)) => {
                let band = parts.iter().find_map(|part| part.band.as_ref());
                if let Some(across) = band {
                    return self.reveal(edition, map, rows.start, across.pixels.clone())
                        == Some(true);
                }
                if lines
                    .get(rows.start)
                    .is_some_and(|line| line.measured.is_some())
                {
                    self.waiting = Some(waiting);
                }
                false
            }
            Err(Hidden::NotLaidOut) => {
                self.waiting = Some(waiting);
                false
            }
            Err(_) => false,
        }
    }

    /// Moves the bands to the version `edition` is of, by `moves`, and the
    /// range that waits for its lines with them: the view's need moves the
    /// same way.
    pub(crate) fn align(&mut self, moves: &Moves, edition: &Edition) {
        self.held = self.held.take().and_then(|held| held.align(moves, edition));
        self.waiting = self.waiting.take().and_then(|waiting| {
            let range = moves.range(&waiting.range)?;
            Some(Waiting { range, ..waiting })
        });
    }

    /// Shows each band on `lines`, of which `map` is the map, as far
    /// scrolled as it was, and the selected one as selected.
    pub fn apply(&self, edition: &Edition, lines: &mut [Line], map: &Map) {
        let scrolled = self.at(edition);
        for (id, band) in identify(map) {
            let offset = scrolled.offset(&id).min(band.most());
            let selected = scrolled.selected.as_ref() == Some(&id);
            if (offset, selected) != band.scrolled(lines) {
                engine::set_band(&mut lines[band.lines.clone()], offset, selected);
            }
        }
    }

    /// Selects the topmost band in `visible` when the selected one is not
    /// there; true when that changed the selection.
    pub fn refresh(&mut self, edition: &Edition, map: &Map, visible: Range<usize>) -> bool {
        let mut scrolled = self.at(edition);
        let shown: Vec<BandId> = (identify(map).into_iter())
            .filter(|(_, band)| band.lines.start < visible.end && band.lines.end > visible.start)
            .map(|(id, _)| id)
            .collect();
        if (scrolled.selected.as_ref()).is_some_and(|id| shown.contains(id)) {
            return false;
        }
        let topmost = shown.into_iter().next();
        let changed = topmost != scrolled.selected;
        scrolled.selected = topmost;
        self.put(edition, scrolled);
        changed
    }

    /// Selects the band that shows line `line`: whether that changed the
    /// selection, or `None` when no band shows it.
    pub fn select_at(&mut self, edition: &Edition, map: &Map, line: usize) -> Option<bool> {
        let (id, _) = (identify(map).into_iter()).find(|(_, band)| band.lines.contains(&line))?;
        let mut scrolled = self.at(edition);
        let changed = scrolled.selected.as_ref() != Some(&id);
        scrolled.selected = Some(id);
        self.put(edition, scrolled);
        Some(changed)
    }

    /// A click on line `line` of the window, if any: whether it changed
    /// the selected band.
    pub fn click(&mut self, edition: &Edition, map: &Map, line: Option<usize>) -> bool {
        line.and_then(|line| self.select_at(edition, map, line)) == Some(true)
    }

    /// A notch of the sideways wheel, `right` or left, on line `line` of
    /// the window, if any: selects the band that shows the line and
    /// scrolls it. Whether that changed anything, or `None` when no band
    /// is there.
    pub fn wheel(
        &mut self,
        edition: &Edition,
        map: &Map,
        line: Option<usize>,
        right: bool,
    ) -> Option<bool> {
        let selected = self.select_at(edition, map, line?)?;
        let step = if right { Step::Right } else { Step::Left };
        Some(self.scroll(edition, map, step) || selected)
    }

    /// Whether the pixels `x` of the content of the band that shows line
    /// `line` are in the band's window as it is scrolled; true too when no
    /// band shows the line, as then nothing hides them.
    pub fn shows(&self, edition: &Edition, map: &Map, line: usize, x: &Range<u32>) -> bool {
        let found = identify(map).into_iter();
        let Some((id, band)) = found
            .into_iter()
            .find(|(_, band)| band.lines.contains(&line))
        else {
            return true;
        };
        let offset = self.at(edition).offset(&id);
        x.start < offset + band.visible() && offset < x.end
    }

    /// Scrolls the band that shows line `line` so that the pixels `x` of
    /// its content are in view, and selects it: whether that changed the
    /// band, or `None` when no band shows the line.
    pub fn reveal(
        &mut self,
        edition: &Edition,
        map: &Map,
        line: usize,
        x: Range<u32>,
    ) -> Option<bool> {
        let (id, band) =
            (identify(map).into_iter()).find(|(_, band)| band.lines.contains(&line))?;
        let mut scrolled = self.at(edition);
        let offset = scrolled.offset(&id);
        let visible = band.visible();
        let new = match x.start >= offset && x.end <= offset + visible {
            true => offset,
            false => x.start.saturating_sub(visible / 4).min(band.most()),
        };
        let mut changed = scrolled.selected.as_ref() != Some(&id);
        scrolled.selected = Some(id.clone());
        if new != offset {
            scrolled.set(id, new);
            changed = true;
        }
        self.put(edition, scrolled);
        Some(changed)
    }

    /// Scrolls the bands a key scrolls by `step`; true when one moved.
    pub fn scroll(&mut self, edition: &Edition, map: &Map, step: Step) -> bool {
        let mut scrolled = self.at(edition);
        let mut moved = false;
        // The bands that the keys scroll: the selected one. All the bands
        // on the screen, or all of them, would take only a change here.
        let mut selected: Vec<_> = (identify(map).into_iter())
            .filter(|(id, _)| scrolled.selected.as_ref() == Some(id))
            .collect();
        // The stretches of a block are one band, which a key scrolls once.
        selected.dedup_by(|(next, _), (kept, _)| next == kept);
        for (id, band) in selected {
            let size = match step {
                Step::Left | Step::Right => band.step(),
                Step::PageLeft | Step::PageRight => band.visible() * 4 / 5,
            };
            let offset = scrolled.offset(&id);
            let new = match step {
                Step::Left | Step::PageLeft => offset.saturating_sub(size),
                Step::Right | Step::PageRight => offset.saturating_add(size).min(band.most()),
            };
            if new != offset {
                scrolled.set(id, new);
                moved = true;
            }
        }
        self.put(edition, scrolled);
        moved
    }
}

impl Scrolled {
    fn offset(&self, id: &BandId) -> u32 {
        (self.offsets.iter())
            .find(|(kept, _)| kept == id)
            .map_or(0, |(_, offset)| *offset)
    }

    fn set(&mut self, id: BandId, offset: u32) {
        self.offsets.retain(|(kept, _)| *kept != id);
        self.offsets.push((id, offset));
    }
}

/// The bands of the lines that `map` is the map of, each with its id: the
/// block it shows (see [`Band::block`]) and its number among those of the
/// same block.
fn identify(map: &Map) -> Vec<(BandId, &Band)> {
    let mut counted: Vec<(Option<BlockInfo>, usize)> = Vec::new();
    (map.bands().iter())
        .map(|band| {
            let place = band.block().cloned();
            let nth = match counted.iter_mut().find(|(kept, _)| *kept == place) {
                // A band that goes on from the one before has its number.
                Some((_, count)) if band.continues() => *count - 1,
                Some((_, count)) => {
                    *count += 1;
                    *count - 1
                }
                None => {
                    counted.push((place.clone(), 1));
                    0
                }
            };
            ((place, nth), band)
        })
        .collect()
}

#[cfg(test)]
mod tests;
