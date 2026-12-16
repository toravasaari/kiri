//! Writes a `Scene` to an `impl Write` through the `Writer` as one synchronized
//! update: the lines row by row, then the bars in the order of the scene.
//!
//! An update deletes the images no longer kept, sends the data of the images the
//! rows show, writes the clear or the erases, then the lines' cells row by row and
//! the bars in the scene's order; a bar below the top row of a scaled line erases
//! its cells first. The presenter keeps what the screen shows and writes only the
//! rows that changed, each at its area's column and erased and ended inside its
//! area, and it forgets the screen when the terminal loses it (`lost`,
//! `lost_away`). Behind a carrier that drops an application's synchronized
//! update, tmux before 3.7, a frame that writes the cells of a picture kiri
//! redraws opens and closes the update through the carrier's passthrough as
//! well. The pieces of pictures that the rows kept back from their cells are
//! placed after the cells: the tiles of sixel pictures behind tmux after the
//! update's end, otherwise inside it right after their row; the rows of held
//! images, placed over blank cells, only inside the update. A row's old
//! pieces are deleted before it is written again (`placed.rs`). Where the
//! terminal moves the cursor down after a picture, a picture's row near the
//! window's last row is written inside a scroll region (`guarded`), so that
//! the cursor does not scroll the pane.
//!
//! It does no I/O of its own. What a scene holds is `scene.rs`'s,
//! and kitty's own sequences are in `kitty/`.

use std::io::{self, Write};
use std::ops::Range;

use crate::present::encoder::Encoder;
use crate::present::output::{self, Canvas, Edge, LinePiece, Writer};
use crate::present::scene::{Area, Flat, Scene, Surface, flatten};
use crate::present::tmux;
use crate::typeset::caps::{Carrier, PanePlace};
use crate::typeset::style::Line;
use crate::typeset::wrap::width;

/// Writes scenes, and only the rows of each that differ from what the
/// screen shows.
#[derive(Debug, Default)]
pub struct Presenter {
    /// What the screen shows as the last frame left it; `None` before the
    /// first frame and after `forget`.
    shown: Option<Shown>,
    /// The areas the shade is placed over on the screen.
    shaded: Vec<Area>,
    /// Whether the terminal may hold the shade's image: it was sent and
    /// not deleted since. A clear takes the placements away, not the image.
    shade_sent: bool,
    /// Whether a frame that is the last one shifted is written as a scroll
    /// of the terminal and the rows that are new.
    scroll: bool,
    /// The shift in rows the pager expects the next frame to be, from
    /// `view_at`; the first one tried.
    hint: Option<isize>,
    /// The line at the top of the view in the last frame, for `view_at`.
    top: Option<usize>,
}

/// The screen as the last frame left it: the window, the canvas it was
/// drawn on, the areas of lines, each row of them, area after area, and
/// the pieces each row kept back, and the pane's place they were placed by.
#[derive(Debug)]
struct Shown {
    window: (u16, u16),
    canvas: Canvas,
    areas: Vec<Area>,
    rows: Vec<Written>,
    /// The pieces each row kept back from its cells, row by row as `rows`:
    /// what the frame placed on the screen, and what takes it away.
    pieces: Vec<Vec<LinePiece>>,
    /// Where the pane was on the client's screen behind tmux, which the
    /// pieces placed there were placed by.
    place: Option<PanePlace>,
}

/// Where a row of an area is on the screen, and how it is erased and ended.
#[derive(Debug, Clone, Copy)]
struct Place {
    /// The row of the window and the column of the area's first cell, from 1.
    row: usize,
    column: usize,
    /// The area's cells across, which an erase of the row covers.
    columns: usize,
    /// Whether the area covers every column of the window, so that the row
    /// may be erased whole with one `2K`.
    full_width: bool,
    /// Whether the area reaches the window's right edge.
    to_edge: bool,
}

impl Place {
    /// Moves to the first cell of the row.
    fn go(&self, out: &mut impl Write) -> io::Result<()> {
        output::move_to(self.row, self.column, out)
    }

    /// Moves to the first cell of the row and writes `bytes` there, the
    /// way a row's line is written over its area. A `guarded` row is
    /// written inside a scroll region of the window's first two rows: the
    /// region is set first, as setting it moves the cursor home, and reset
    /// after the row.
    fn write(&self, bytes: &[u8], guarded: bool, out: &mut impl Write) -> io::Result<()> {
        if guarded {
            output::set_scroll_region(1, 2, out)?;
        }
        self.go(out)?;
        out.write_all(bytes)?;
        if guarded {
            output::reset_scroll_region(out)?;
        }
        Ok(())
    }

    /// Erases the row's cells in the area, and only those: a row that is
    /// not the screen's whole row is erased with ECH, as `2K` would take
    /// what is beside the area, a scaled heading's lower row or a sixel.
    fn erase(&self, writer: &Writer<'_>, out: &mut impl Write) -> io::Result<()> {
        self.go(out)?;
        match self.full_width {
            true => writer.erase_line(out),
            false => writer.erase_chars(self.columns, out),
        }
    }
}

/// The rows of a frame that are written inside a scroll region.
///
/// Where the terminal moves the cursor down after a picture
/// (`Facts::rows_moved_by_picture`), a picture on one of the last rows
/// moves it past the window's last row and scrolls the pane, which leaves
/// the rows and bars below it displaced. With a region above the picture's
/// row and the cursor below it, the cursor stops at the last row instead.
/// A window of three rows or fewer is left alone: the region would be most
/// of it. Behind a passthrough nothing is guarded, as the pictures are not in
/// the rows. The count is all the guard knows of the terminal. A count of 1
/// guards the window's last row, which the pager never reaches, as its
/// status line keeps that row.
fn guarded(
    flat: &Flat<'_>,
    places: &[Place],
    moved: u16,
    route: placed::Route,
    window: (u16, u16),
) -> Vec<bool> {
    let height = usize::from(window.1);
    // Behind a passthrough the pictures are not in the rows' bytes, and a
    // region would wrap only cells while making tmux 3.6 flush mid-frame.
    let inline = route == placed::Route::Inline;
    flat.rows()
        .zip(places)
        .map(|((_, _, row), place)| {
            let picture = row.line.is_some_and(|(line, _)| line.holds_picture());
            inline && picture && height > 3 && place.row + usize::from(moved) > height
        })
        .collect()
}

/// The place of every row of `flat`, in the order of `Flat::rows`.
fn places(flat: &Flat<'_>, window: (u16, u16)) -> Vec<Place> {
    flat.areas
        .iter()
        .flat_map(|flat| {
            let area = flat.area;
            (0..flat.rows.len()).map(move |r| Place {
                row: area.row + r,
                column: area.column,
                columns: area.columns,
                full_width: area.is_full_width(window),
                to_edge: area.reaches_edge(window),
            })
        })
        .collect()
}

/// One row of the screen: the slot it was in, and the bytes written there,
/// the line's cells and then the bars on it in the scene's order. The data
/// of the images the row shows is no part of them, so an image row compares
/// the same whether or not it sent its image; the pieces of a picture that the
/// adapter kept back from the cells are not among them, their digest is. A
/// loading band's transmission is among the cells, but a frame with a band is drawn whole.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Written {
    slot: Range<usize>,
    bytes: Vec<u8>,
    /// The digest of the row's pieces that the adapter kept back from its
    /// cells, 0 where it kept none: a new picture on the same blank cells
    /// is a changed row. It is of the pieces' bytes for sixel's tiles.
    tiles: u64,
}

/// The rendered rows of a frame: what the rows send to the terminal, all
/// of it in row order, each row's cells, whether rendering the row sent
/// image data or deleted a replaced image, or its pieces show an image
/// whose placements went (`placed::unplaced`), whether it is a frame's, and
/// the bars in scene order.
struct Rendered {
    sends: Vec<u8>,
    lines: Vec<Option<Vec<u8>>>,
    sent: Vec<bool>,
    /// Whether each row is a row of a frame of an animation that kiri
    /// plays.
    framed: Vec<bool>,
    /// Whether each row draws a picture that kiri plays by redrawing its
    /// cells.
    redrawn: Vec<bool>,
    /// The pieces each row kept back from its cells, at their columns of the
    /// line: placed where the carrier says (`placed.rs`).
    pieces: Vec<Vec<LinePiece>>,
    bars: Vec<Bar>,
    written: Vec<Written>,
}

/// A bar rendered: it belongs to its row of the window, over whichever areas
/// it lies on.
struct Bar {
    /// The window's row, and the columns the bar covers, both from 1.
    row: usize,
    columns: Range<usize>,
    bytes: Vec<u8>,
}

impl Bar {
    /// Whether the bar lies over cells of the row of `place`.
    fn over(&self, place: &Place) -> bool {
        self.row == place.row
            && self.columns.start < place.column + place.columns
            && place.column < self.columns.end
    }
}

impl Bar {
    /// Whether the bar is among the bytes of the row of `place`: where it lies
    /// over it, or, if it lies over no row of its window row, on each.
    fn is_in(&self, place: &Place, places: &[Place]) -> bool {
        self.over(place) || (self.row == place.row && !places.iter().any(|other| self.over(other)))
    }
}

impl Presenter {
    /// A presenter that scrolls the terminal for a frame that is the last
    /// one shifted when `scroll` is set, and writes every changed row
    /// when it is not.
    pub fn scrolling(scroll: bool) -> Self {
        Self {
            scroll,
            ..Self::default()
        }
    }

    /// Tells the shift the next frame is expected to be: positive when the
    /// rows move up, negative when they move down.
    pub fn hint(&mut self, rows: isize) {
        self.hint = Some(rows);
    }

    /// Tells where the view's top is in `lines`, the layout's, so that the
    /// next frame's shift is known from the last: the rows `rows` gives
    /// the lines between the two tops.
    pub fn view_at(&mut self, top: usize, lines: &[Line], rows: impl Fn(&Line) -> u8) {
        if !self.scroll {
            return;
        }
        if let Some(last) = self.top.replace(top).filter(|last| *last != top) {
            let (from, to) = (last.min(top), last.max(top));
            let between: usize = (lines.get(from..to).unwrap_or_default().iter())
                .map(|line| usize::from(rows(line).max(1)))
                .sum();
            let between = isize::try_from(between).unwrap_or(isize::MAX);
            self.hint(if top > last { between } else { -between });
        }
    }

    /// The rows the terminal is to scroll the screen by before this frame
    /// is written, positive up, when the frame is the last one shifted and
    /// the switch is on.
    fn shift(
        &self,
        scene: &Scene<'_>,
        shown: &Shown,
        new: &[Written],
        hint: Option<isize>,
    ) -> Option<isize> {
        // The shade's placements are at absolute cells, and the terminal
        // would move them.
        let shade = scene
            .surfaces
            .iter()
            .any(|surface| matches!(surface, Surface::Shade { .. }));
        // A frame without a shade in its scene takes the placed one away
        // after it is written, so what is still placed is no reason.
        if !self.scroll || shade {
            return None;
        }
        best_shift(&shown.rows, new, hint)
    }

    /// Forgets what the screen shows: the next frame is drawn whole, as the
    /// terminal may have lost it (tmux showing the pane again, a redraw
    /// the reader asked for).
    pub fn forget(&mut self) {
        self.shown = None;
    }

    /// The terminal may have lost what it showed: the next frame is drawn
    /// whole and every image is sent again as its row is written.
    pub fn lost(&mut self, writer: &mut Writer<'_>) {
        self.forget();
        writer.lost();
    }

    /// As `lost`, for the images tmux may have dropped while the pane was
    /// hidden alone, if there were any: whether there were.
    pub fn lost_away(&mut self, writer: &mut Writer<'_>) -> bool {
        let lost = writer.lost_away();
        if lost {
            self.forget();
        }
        lost
    }

    /// Writes `scene` through `writer` to `out` as one synchronized update.
    pub fn present(
        &mut self,
        scene: &Scene<'_>,
        writer: &mut Writer<'_>,
        out: &mut impl Write,
    ) -> io::Result<()> {
        // A write that fails partway leaves the screen showing neither the
        // last frame nor this one: forget the last, so the next frame is
        // drawn whole. The encoder has by then marked the images of the
        // rows rendered as sent, though the terminal may not have got them:
        // it is told they are lost, so that the next frame sends them again.
        let previous = self.shown.take();
        let result = self.draw(scene, writer, out, previous);
        if result.is_err() {
            writer.lost();
        }
        result
    }

    /// The writing of [`Presenter::present`], after `previous` was taken.
    fn draw(
        &mut self,
        scene: &Scene<'_>,
        writer: &mut Writer<'_>,
        out: &mut impl Write,
        previous: Option<Shown>,
    ) -> io::Result<()> {
        // The order is: what the terminal keeps (the delete of images no
        // longer used, then the data of the rows' images), then whatever
        // erases, then the cells. A terminal that draws what has come so far
        // then never shows a row erased and waiting for its image. The
        // delete is known only once the rows are rendered: an image the
        // frame shows again is neither deleted nor sent.
        let hint = self.hint.take();
        output::begin_update(out)?;
        writer.start_frame();
        let flat = flatten(scene, |line| writer.rows(line));
        let canvas = writer.canvas();
        let areas: Vec<Area> = flat.areas.iter().map(|flat| flat.area).collect();
        let places = places(&flat, scene.window);
        let guarded = guarded(
            &flat,
            &places,
            writer.facts().rows_moved_by_picture,
            placed::Route::of(writer.carrier()),
            scene.window,
        );
        // Pieces placed behind tmux stay where the pane was: a pane that
        // moved is drawn whole.
        let place = writer.carrier().place;
        let full = previous.as_ref().is_none_or(|shown| {
            shown.window != scene.window
                || shown.canvas != canvas
                || shown.areas != areas
                || shown.place != place
        }) || flat.rows().any(|(_, _, row)| {
            row.line
                .is_some_and(|(line, _)| line.loading.as_ref().is_some_and(|l| l.band.is_some()))
        }) || writer.has_bands();
        if full {
            writer.cleared();
        }
        let mut rendered = render(scene, &flat, &places, writer)?;
        // Where the carrier takes pieces inside the update, each row's go
        // right after its cells; they are not among the bytes the rows
        // compare by.
        let route = placed::Route::of(writer.carrier());
        let pieces = placed::inline(route, &mut rendered, &places, scene.window.0, writer)?;
        placed::unplaced(&mut rendered, writer)?;
        writer.delete_unused(out)?;
        // What a frame drawn on what the screen shows changes: known before
        // anything is written, as the frame's signal depends on it.
        let changed = (previous.as_ref().filter(|_| !full))
            .map(|shown| self.changed(scene, shown, &flat, &areas, &rendered, hint));
        // A whole draw writes every row; one on the screen, the dirty ones.
        let written = |row: usize| changed.as_ref().is_none_or(|(_, dirty)| dirty[row]);
        let wrote: Vec<bool> = (0..places.len()).map(written).collect();
        let redrawn = (0..rendered.redrawn.len()).any(|row| wrote[row] && rendered.redrawn[row]);
        let carried = carried(writer.carrier(), redrawn);
        begin_carried(carried, out)?;
        out.write_all(&rendered.sends)?;
        if full {
            writer.clear_bytes(out)?;
        }
        match changed {
            None => {
                write_whole(&rendered, &places, &guarded, out)?;
                if rendered.framed.contains(&true) {
                    writer.frame_written();
                }
            }
            Some((shift, dirty)) => {
                if let Some(shown) = &previous {
                    placed::take_away(&shown.pieces, &dirty, out)?;
                }
                if let Some(by) = shift {
                    writer.scroll(by, out)?;
                }
                // Row by row where no scaled text overlaps the rows, on a
                // terminal that shows each row anew as soon as it is
                // written: a sixel is a row of its own.
                let by_row =
                    writer.facts().draws_by_row && !flat.rows().any(|(_, _, row)| row.scaled);
                write_changed(&rendered, &places, &guarded, &dirty, by_row, writer, out)?;
                if (dirty.iter().zip(&rendered.framed)).any(|(dirty, framed)| *dirty && *framed) {
                    writer.frame_written();
                }
            }
        }
        self.shade(scene, writer, out, full)?;
        end_update(carried, out)?;
        placed::place(route, &rendered, &places, &wrote, out)?;
        self.shown = Some(Shown {
            window: scene.window,
            canvas,
            areas,
            rows: rendered.written,
            pieces: pieces.unwrap_or(rendered.pieces),
            place,
        });
        Ok(())
    }

    /// How a frame drawn on the screen `shown` changes it: by how many rows
    /// the terminal scrolls its whole screen first, if it does, and which
    /// rows are written, as [`dirty_areas`] tells.
    fn changed(
        &self,
        scene: &Scene<'_>,
        shown: &Shown,
        flat: &Flat<'_>,
        areas: &[Area],
        rendered: &Rendered,
        hint: Option<isize>,
    ) -> (Option<isize>, Vec<bool>) {
        // The terminal scrolls its whole screen: only where one area is the
        // whole window.
        let whole = areas == [Area::window(scene.window)];
        let shift = whole
            .then(|| self.shift(scene, shown, &rendered.written, hint))
            .flatten();
        let moved = shift.map(|by| moved(&shown.rows, by));
        let old = moved.as_deref().unwrap_or(&shown.rows);
        (
            shift,
            dirty_areas(flat, old, &rendered.written, &rendered.sent),
        )
    }

    /// The pager quits: the shade's image, which the encoder's ledger
    /// knows nothing of, is deleted from the terminal through the
    /// `encoder`'s adapter if it was sent.
    pub fn close(&mut self, encoder: &mut Encoder, out: &mut impl Write) -> io::Result<()> {
        self.shaded.clear();
        if std::mem::take(&mut self.shade_sent) {
            encoder.held_part()?.delete_shade(out)?;
        }
        Ok(())
    }

    /// Takes the shade away and places it anew where the scene's differs
    /// from the screen's. A clear, `cleared`, took the placements away
    /// already. Only where the terminal places images, as the bands are,
    /// through the writer's adapter.
    fn shade(
        &mut self,
        scene: &Scene<'_>,
        writer: &mut Writer<'_>,
        out: &mut impl Write,
        cleared: bool,
    ) -> io::Result<()> {
        let wanted: Vec<Area> = (scene.surfaces.iter())
            .filter(|_| writer.shades())
            .flat_map(|surface| match surface {
                Surface::Shade { areas } => areas.to_vec(),
                Surface::Lines { .. } | Surface::Bar { .. } => Vec::new(),
            })
            .collect();
        if cleared {
            self.shaded.clear();
        }
        // Nothing wanted: the image goes if the terminal holds it, also
        // when a clear took the placements, which it leaves the image of.
        if wanted.is_empty() {
            self.shaded.clear();
            if std::mem::take(&mut self.shade_sent) {
                writer.held_part()?.delete_shade(out)?;
            }
            return Ok(());
        }
        if wanted == self.shaded {
            return Ok(());
        }
        // The image goes with its placements, and is sent anew with the
        // new ones: it is a pixel.
        let effort = writer.effort();
        let held = writer.held_part()?;
        if std::mem::take(&mut self.shade_sent) {
            held.delete_shade(out)?;
        }
        held.send_shade(SHADE_ALPHA, effort, out)?;
        self.shade_sent = true;
        for (number, area) in (1..).zip(&wanted) {
            output::move_to(area.row, area.column, out)?;
            held.place_shade(number, (area.columns, area.rows), out)?;
        }
        self.shaded = wanted;
        Ok(())
    }
}

/// How opaque the black over what a panel leaves visible is, out of 255.
/// kitty blends in linear light, so this darkens less than it reads: 185
/// leaves white at about half its brightness.
const SHADE_ALPHA: u8 = 185;

/// Renders every row of `flat`, each in its area, and every bar of `scene`
/// into bytes. `places` is the place of each row, as `places` gives it.
fn render(
    scene: &Scene<'_>,
    flat: &Flat<'_>,
    places: &[Place],
    writer: &mut Writer<'_>,
) -> io::Result<Rendered> {
    let total = places.len();
    let mut lines = Vec::with_capacity(total);
    let mut sent = Vec::with_capacity(total);
    let mut framed = Vec::with_capacity(total);
    let mut redrawn = Vec::with_capacity(total);
    let mut pieces = Vec::with_capacity(total);
    let mut sends = Vec::new();
    // The rows bars are drawn over, as the window's rows from 0: their
    // placeholders are written whole, as in the short form the cells after a
    // bar would take their position from its text.
    let barred: Vec<usize> = (scene.surfaces.iter())
        .filter_map(|surface| match surface {
            Surface::Bar { row, .. } => row.checked_sub(1),
            Surface::Lines { .. } | Surface::Shade { .. } => None,
        })
        .collect();
    for ((_, _, row), place) in flat.rows().zip(places) {
        let Some((line, at)) = row.line else {
            lines.push(None);
            sent.push(false);
            framed.push(false);
            redrawn.push(false);
            pieces.push(Vec::new());
            continue;
        };
        writer.dim(row.dim);
        writer.whole_placeholders(barred.contains(&(place.row - 1)));
        writer.edge(Some(Edge {
            columns: place.columns,
            window: place.to_edge,
        }));
        let mut bytes = Vec::new();
        writer.row(line, at, &mut sends, &mut bytes)?;
        lines.push(Some(bytes));
        sent.push(writer.sent_image());
        framed.push(writer.framed());
        redrawn.push(writer.redrawn());
        pieces.push(writer.pieces().to_vec());
    }
    writer.dim(false);
    writer.whole_placeholders(false);
    writer.edge(None);
    let mut bars = Vec::new();
    for surface in &scene.surfaces {
        let Surface::Bar { row, column, spans } = surface else {
            continue;
        };
        // A bar outside the window is not written.
        if *row == 0 || *row > usize::from(scene.window.1) {
            continue;
        }
        // The row of the area the bar's first cell is in, or else of the
        // first area that has the row, tells what is under the bar; a row
        // that no area has has nothing under it.
        let covering = |area: &Area| (area.row..area.row + area.rows).contains(row);
        let under = (flat.areas.iter())
            .position(|flat| flat.area.holds(*row, *column))
            .or_else(|| flat.areas.iter().position(|flat| covering(&flat.area)))
            .map(|a| &flat.areas[a])
            .and_then(|area| {
                let at = row - area.area.row;
                area.rows.get(at).map(|under| (under, at))
            });
        let mut bytes = Vec::new();
        output::move_to(*row, *column, &mut bytes)?;
        // Writing on the top row of a scaled line drops the characters
        // it touches whole; below it, they stay until they are erased.
        if let Some((under, at)) = under
            && under.scaled
            && at != under.slot.start
        {
            writer.erase_chars(width(spans), &mut bytes)?;
        }
        writer.bar(spans, &mut bytes)?;
        bars.push(Bar {
            row: *row,
            columns: *column..column + width(spans).max(1),
            bytes,
        });
    }
    // A bar is among the bytes of every row of an area it lies over, so that
    // a bar that changes makes each of them differ; one beside every area is
    // among those of every area's row.
    let written = flat
        .rows()
        .zip(&lines)
        .zip(places)
        .zip(&pieces)
        .map(|((((_, _, row), line), place), pieces)| {
            let mut bytes = line.clone().unwrap_or_default();
            for bar in bars.iter().filter(|bar| bar.is_in(place, places)) {
                bytes.extend_from_slice(&bar.bytes);
            }
            Written {
                slot: row.slot.clone(),
                bytes,
                tiles: LinePiece::digest(pieces),
            }
        })
        .collect();
    Ok(Rendered {
        sends,
        lines,
        sent,
        framed,
        redrawn,
        pieces,
        bars,
        written,
    })
}

/// Whether a frame's synchronized update also goes through `carrier`'s
/// passthrough: where the carrier drops an application's own update, tmux
/// before 3.7, and the frame writes the cells of a picture that kiri plays
/// by redrawing them, `redrawn`. tmux 3.6 then sends those cells as it
/// collects them, and the terminal outside would show a picture half drawn.
/// A carrier that buffers the update itself, `None`, gets no second one. A
/// tmux that answered with no version is not known to buffer it: detection
/// gives it `Some(false)`, and the bracket, which where tmux does buffer
/// it costs bytes and does no harm.
fn carried(carrier: &Carrier, redrawn: bool) -> bool {
    redrawn && carrier.passes_synchronized_output == Some(false)
}

/// Opens the update through the carrier's passthrough as well, when
/// `carried`, after the plain opening that [`output::begin_update`] wrote.
fn begin_carried(carried: bool, out: &mut impl Write) -> io::Result<()> {
    if carried {
        out.write_all(tmux::passthrough(output::BEGIN_UPDATE).as_bytes())?;
    }
    Ok(())
}

/// Ends the update, and when `carried`, the one through the passthrough:
/// after the plain end, the reset of the scroll region makes tmux 3.6 send
/// the cells it has collected, which the wrapped end would otherwise
/// overtake. The reset homes tmux's cursor, so what follows must not read
/// it: a frame's cells start with an absolute move or a scroll, which do not.
fn end_update(carried: bool, out: &mut impl Write) -> io::Result<()> {
    output::end_update(out)?;
    if carried {
        output::reset_scroll_region(out)?;
        out.write_all(tmux::passthrough(output::END_UPDATE).as_bytes())?;
    }
    Ok(())
}

/// Writes the lines in row order, each at the column of its area, then the
/// bars in the order of the scene. The rows `guarded` marks go inside a
/// scroll region, as [`guarded`] says.
fn write_whole(
    rendered: &Rendered,
    places: &[Place],
    guarded: &[bool],
    out: &mut impl Write,
) -> io::Result<()> {
    for ((line, place), guarded) in rendered.lines.iter().zip(places).zip(guarded) {
        if let Some(bytes) = line {
            place.write(bytes, *guarded, out)?;
        }
    }
    for bar in &rendered.bars {
        out.write_all(&bar.bytes)?;
    }
    Ok(())
}

/// Erases the rows of `dirty`, in scene order, and writes their lines and bars:
/// all the erasing first, or with `by_row` each row erased and written
/// before the next. A bar belongs to its row of the window: it is written
/// after every line of that row, once any area's row there is written, since
/// the erase of an area takes the bar's cells in it. A bar on a row that no
/// area has is written every time. The rows `guarded` marks are written
/// inside a scroll region, as [`guarded`] says.
fn write_changed(
    rendered: &Rendered,
    places: &[Place],
    guarded: &[bool],
    dirty: &[bool],
    by_row: bool,
    writer: &Writer<'_>,
    out: &mut impl Write,
) -> io::Result<()> {
    let rows_of = |row: usize| (0..dirty.len()).filter(move |r| places[*r].row == row);
    let wanted = |bar: &Bar| {
        let mut rows = rows_of(bar.row).peekable();
        rows.peek().is_none() || rows.any(|r| dirty[r])
    };
    if by_row {
        let mut done = Vec::new();
        for r in (0..dirty.len()).filter(|r| dirty[*r]) {
            let row = places[r].row;
            if done.contains(&row) {
                continue;
            }
            done.push(row);
            for r in rows_of(row).filter(|r| dirty[*r]) {
                places[r].erase(writer, out)?;
                if let Some(bytes) = &rendered.lines[r] {
                    places[r].write(bytes, guarded[r], out)?;
                }
            }
            for bar in rendered.bars.iter().filter(|bar| bar.row == row) {
                out.write_all(&bar.bytes)?;
            }
        }
        for bar in rendered
            .bars
            .iter()
            .filter(|bar| rows_of(bar.row).next().is_none())
        {
            out.write_all(&bar.bytes)?;
        }
        return Ok(());
    }
    for r in (0..dirty.len()).filter(|r| dirty[*r]) {
        places[r].erase(writer, out)?;
    }
    for r in (0..dirty.len()).filter(|r| dirty[*r]) {
        if let Some(bytes) = &rendered.lines[r] {
            places[r].write(bytes, guarded[r], out)?;
        }
    }
    for bar in rendered.bars.iter().filter(|bar| wanted(bar)) {
        out.write_all(&bar.bytes)?;
    }
    Ok(())
}

/// How many non-blank rows of `new` are where `old` shows them after the
/// screen scrolled by `by` rows, up when positive: the same bytes in a slot
/// of the same shape.
fn matching(old: &[Written], new: &[Written], by: isize) -> usize {
    (0..new.len())
        .filter(|&r| {
            let Some(row) = r.checked_add_signed(by).and_then(|from| old.get(from)) else {
                return false;
            };
            let slot = &new[r].slot;
            !new[r].bytes.is_empty()
                && row.bytes == new[r].bytes
                && row.tiles == new[r].tiles
                && row.slot.start.checked_add_signed(-by) == Some(slot.start)
                && row.slot.end.checked_add_signed(-by) == Some(slot.end)
        })
        .count()
}

/// The shift to scroll by: the one with the most rows of `new` matching
/// `old`, `hint` first and then the smaller shifts, when it beats not
/// scrolling and more than half of the rows that show something match.
fn best_shift(old: &[Written], new: &[Written], hint: Option<isize>) -> Option<isize> {
    let shown = new.iter().filter(|row| !row.bytes.is_empty()).count();
    let worth = |by| {
        let matches = matching(old, new, by);
        (matches * 2 > shown).then_some(matches)
    };
    let height = isize::try_from(new.len()).ok()?;
    let unmoved = matching(old, new, 0);
    // The shift the pager gave, when it matches every row of text it can
    // reach, is the steady case: one pass. Another shift could match more
    // rows only by reaching rows this one cannot, and a frame written
    // after either is the same screen.
    if let Some(by) = hint.filter(|by| by.abs() < height) {
        let reach = |r: usize| {
            r.checked_add_signed(by)
                .is_some_and(|from| from < new.len())
        };
        let reachable = (0..new.len())
            .filter(|&r| reach(r) && !new[r].bytes.is_empty())
            .count();
        let matches = matching(old, new, by);
        if matches > unmoved && matches == reachable && matches * 2 > shown {
            return Some(by);
        }
    }
    let mut best: Option<(isize, usize)> = None;
    let candidates = (hint.into_iter()).chain((1..height).flat_map(|n| [n, -n]));
    for by in candidates.filter(|by| by.abs() < height) {
        let Some(matches) = worth(by).filter(|m| *m > unmoved) else {
            continue;
        };
        if best.is_none_or(|(_, most)| matches > most) {
            best = Some((by, matches));
        }
    }
    best.map(|(by, _)| by)
}

/// `old` as the screen shows it after it scrolled by `by` rows, up when
/// positive: the rows moved, with their slots. A row that scrolled in, and
/// one whose slot the scroll cut at the top, are not known to show what a
/// row of the new frame does, blank or not: they get an empty slot, which
/// no row of a frame has, so that they are written.
fn moved(old: &[Written], by: isize) -> Vec<Written> {
    let unknown = |r: usize| Written {
        slot: r..r,
        bytes: Vec::new(),
        tiles: 0,
    };
    (0..old.len())
        .map(|r| {
            let row = r.checked_add_signed(by).and_then(|from| old.get(from));
            let Some(row) = row else {
                return unknown(r);
            };
            let Some(start) = row.slot.start.checked_add_signed(-by) else {
                return unknown(r);
            };
            Written {
                slot: start..row.slot.end.saturating_add_signed(-by),
                bytes: row.bytes.clone(),
                tiles: row.tiles,
            }
        })
        .collect()
}

/// The rows to write, as [`dirty`] tells them for each area of `flat` on
/// its own: a row is dirty by what is in its area alone, and a slot is
/// never wider than its area.
fn dirty_areas(flat: &Flat<'_>, old: &[Written], new: &[Written], sent: &[bool]) -> Vec<bool> {
    let mut start = 0;
    let mut all = Vec::with_capacity(new.len());
    for area in &flat.areas {
        let rows = start..start + area.rows.len();
        all.extend(dirty(
            &old[rows.clone()],
            &new[rows.clone()],
            &sent[rows.clone()],
        ));
        start = rows.end;
    }
    all
}

/// The rows to write: those whose `Written` differs or that `sent` image
/// data or an image's deletion, widened to every row of each slot, old or new, they are in.
fn dirty(old: &[Written], new: &[Written], sent: &[bool]) -> Vec<bool> {
    let height = new.len();
    let mut dirty: Vec<bool> = new
        .iter()
        .enumerate()
        .map(|(r, row)| old.get(r) != Some(row) || sent[r])
        .collect();
    loop {
        let mut changed = false;
        for r in 0..dirty.len() {
            if !dirty[r] {
                continue;
            }
            let slots = [old.get(r).map(|w| &w.slot), Some(&new[r].slot)];
            for slot in slots.into_iter().flatten() {
                for covered in &mut dirty[slot.start.min(height)..slot.end.min(height)] {
                    changed |= !*covered;
                    *covered = true;
                }
            }
        }
        if !changed {
            return dirty;
        }
    }
}

mod placed;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod area_tests;

#[cfg(test)]
mod sixel_tests;

#[cfg(test)]
mod placed_tests;

#[cfg(test)]
mod pieces_tests;
