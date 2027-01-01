//! Styled lines to bytes: SGR attributes, OSC 8 hyperlinks, cursor movement,
//! scaled text and images. Scaled text goes through `kitty::text`, and images
//! through `encoder`, which sends them, and the rows of the adapter contract,
//! which show them.
//!
//! `band_offset`, which places the loading band of an image, is here too: it
//! passes its page's foreground colour to `Ink::new`, which draws the band in
//! `src/typeset/loading.rs`.

use std::collections::HashMap;
use std::io::{self, Write};
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use image::RgbaImage;

use crate::present::adapter::{
    Crop, Drawing, Facts, FrameSignal, Held, Identity, Inset, Kept, Placing, Prepare, PrepareStill,
    Row, Sending, Slices, Traffic,
};
use crate::present::answers::CURSOR_POSITION;
use crate::present::cells::{Rgb, close_link, open_link};
use crate::present::encoder::{Encoder, Near, ReadyStill};
use crate::present::kitty;
use crate::present::question::Unanswered;
use crate::present::sgr;
use crate::typeset::caps::{Capabilities, Carrier, Effort};
use crate::typeset::color::{Color, Underline};
use crate::typeset::images::build::{FramesJob, Signature, StillJob};
use crate::typeset::images::marks::State;
use crate::typeset::images::size::{Placement, Shows, cell_size};
use crate::typeset::images::{ImageKey, Images, Placeholder};
use crate::typeset::loading::{BAND_HEIGHT, Ink};
use crate::typeset::size::TextSize;
use crate::typeset::style::{Embed, ImageRow, Line, Span, Style};
use crate::typeset::theme::Theme;
use crate::typeset::wrap::width;

/// How the image of a row is drawn: the identity of the image, the row of
/// it, and the inset over some of its cells.
type Drawn = (Identity, u16, Option<Inset>);

/// The colours of the page the document is drawn on. `None` leaves the
/// terminal's own showing through.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Page {
    /// Painted across the whole terminal width behind the document.
    pub background: Option<Color>,
    /// For text that has no colour of its own.
    pub foreground: Option<Color>,
}

impl Page {
    /// The page of `theme`: its background and text colours.
    pub fn of(theme: &Theme) -> Self {
        Page {
            background: theme.background,
            foreground: theme.foreground,
        }
    }
}

/// What a writer brings to the whole screen beyond the bytes of its rows:
/// the background a clear paints every row in, rows with no line too, and
/// the cell size its images are placed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Canvas {
    pub background: Option<Color>,
    pub cell: Option<(u16, u16)>,
}

/// Moves the cursor to `row` and `column`, counted from 1 at the top left.
pub fn move_to(row: usize, column: usize, out: &mut impl Write) -> io::Result<()> {
    write!(out, "\x1b[{row};{column}H")
}

/// The start of a synchronized update, which [`begin_update`] writes.
pub const BEGIN_UPDATE: &str = "\x1b[?2026h";

/// The end of a synchronized update, which [`end_update`] writes.
pub const END_UPDATE: &str = "\x1b[?2026l";

/// Starts an update that the terminal shows at once at its end, through
/// synchronized output. Terminals without it ignore it.
pub fn begin_update(out: &mut impl Write) -> io::Result<()> {
    out.write_all(BEGIN_UPDATE.as_bytes())
}

/// Scrolls the whole screen by `rows`: up when positive, so that the row
/// below the top one is then the top, and down when negative. Rows that
/// scroll in are blank. It uses no scroll region and leaves the cursor.
pub fn scroll(rows: isize, out: &mut impl Write) -> io::Result<()> {
    match rows {
        0 => Ok(()),
        up if up > 0 => write!(out, "\x1b[{up}S"),
        down => write!(out, "\x1b[{}T", down.unsigned_abs()),
    }
}

/// Ends the update [`begin_update`] started.
pub fn end_update(out: &mut impl Write) -> io::Result<()> {
    out.write_all(END_UPDATE.as_bytes())
}

/// Sets the scroll region to the rows `top` to `bottom`, from 1, which also
/// moves the cursor to the top left. The presenter sets one around a
/// picture's row where the terminal moves the cursor below the picture
/// (`Facts::rows_moved_by_picture`) and the picture is near the last row, so
/// that the cursor stops at the region's end instead of scrolling the
/// screen; [`reset_scroll_region`] ends it.
pub fn set_scroll_region(top: usize, bottom: usize, out: &mut impl Write) -> io::Result<()> {
    write!(out, "\x1b[{top};{bottom}r")
}

/// Resets the scroll region to the whole screen, which also moves the
/// cursor to the top left. kiri sets a scroll region only around a picture's
/// row ([`set_scroll_region`]); tmux 3.6 sends the cells it has collected
/// when it gets this.
pub fn reset_scroll_region(out: &mut impl Write) -> io::Result<()> {
    out.write_all(b"\x1b[r")
}

/// Writes `lines` on `page`. `images` holds the pixels of the images the
/// lines show; each is sent right before the cells of its first row. The
/// encoder sends by `sending`. Returns what the terminal holds of them, to
/// check that they came.
pub fn write(
    lines: &[Line],
    images: &Images,
    caps: &Capabilities,
    sending: &Sending,
    page: Page,
    out: &mut impl Write,
) -> io::Result<Encoder> {
    let mut next = sending.print_start;
    write_numbering(lines, images, caps, sending, &mut next, page, out)
}

/// [`write`] for one of several writes of a run, which number the pieces
/// they place from one counter, `next`: the number last used. A number is
/// used once in the run, so two files that show one image do not place it
/// under the same numbers.
pub fn write_numbering(
    lines: &[Line],
    images: &Images,
    caps: &Capabilities,
    sending: &Sending,
    next: &mut u32,
    page: Page,
    out: &mut impl Write,
) -> io::Result<Encoder> {
    write_through(
        Encoder::with(*sending, caps),
        lines,
        images,
        caps,
        next,
        page,
        out,
    )
}

/// [`write_numbering`] through `encoder`, which sends as the adapter it
/// was made with does.
pub(crate) fn write_through(
    mut encoder: Encoder,
    lines: &[Line],
    images: &Images,
    caps: &Capabilities,
    next: &mut u32,
    page: Page,
    out: &mut impl Write,
) -> io::Result<Encoder> {
    let mut writer = Writer::new(images, caps, page, &mut encoder);
    // Printed rows stay in the terminal's scrollback, which a narrower
    // window wraps anew: a run of short placeholders would then go on at
    // the start of a line, with no cell on its left to take its position
    // from.
    writer.whole_placeholders(true);
    let moved = writer.facts().rows_moved_by_picture;
    let mut placed = *next;
    for line in lines {
        // A picture that scrolls the screen when it is drawn on its last
        // row, as a sixel does, leaves the saved cursor of the row's cells
        // on the row below it, and a blank row. A newline and a step up
        // first scroll the screen if the cursor is on its last row, and
        // leave it on its row if not. The newlines come first, then the
        // step ups, one of each per row of room the picture moves.
        let room = if line.holds_picture() { moved } else { 0 };
        for row in 0..writer.rows(line) {
            for _ in 0..room {
                out.write_all(b"\n")?;
            }
            for _ in 0..room {
                out.write_all(b"\x1bM")?;
            }
            // What the terminal keeps comes right before the row's cells.
            let (mut sends, mut cells) = (Vec::new(), Vec::new());
            writer.row(line, row, &mut sends, &mut cells)?;
            out.write_all(&sends)?;
            out.write_all(&cells)?;
            print_pieces(&mut writer, &mut placed, out)?;
            out.write_all(b"\n")?;
        }
    }
    *next = placed;
    Ok(encoder)
}

/// The style of the cells of an image row, which are neither underlined nor
/// links: blank, on the row's background, as `paint` makes it.
fn plain_style(image: &ImageRow, paint: &impl Fn(&Style) -> Style) -> Style {
    paint(&Style {
        bg: image.background,
        ..Style::default()
    })
}

/// Places the pieces the row just written kept back from its cells, each
/// back at its column and under the next number after `placed`, the last
/// one used: a number is never used twice and a piece is never deleted, as
/// the printed rows go into the scrollback. Only the pieces that say what
/// they show. The cursor ends at the last piece, as `C=1` keeps it there;
/// the newline that follows takes it to the next row.
fn print_pieces(writer: &mut Writer<'_>, placed: &mut u32, out: &mut impl Write) -> io::Result<()> {
    for piece in writer.pieces().to_vec() {
        let Some(crop) = piece.shows else { continue };
        // Never 0, which kitty reads as no number.
        *placed = placed.wrapping_add(1).max(1);
        out.write_all(b"\r")?;
        if piece.column > 0 {
            write!(out, "\x1b[{}C", piece.column)?;
        }
        writer.held_part()?.place_crop(&crop, *placed, out)?;
    }
    Ok(())
}

/// The rows `line` occupies on a terminal with `caps`: as many as the
/// largest scale of its text, unless the terminal gets plain text.
pub fn rows(line: &Line, caps: &Capabilities) -> u8 {
    line.rows_on(caps)
}

/// The rows `lines` take on a terminal with `caps`.
#[cfg(test)]
pub fn total_rows(lines: &[Line], caps: &Capabilities) -> usize {
    lines.iter().map(|line| usize::from(rows(line, caps))).sum()
}

/// Writes lines row by row, wherever the cursor is, with the images sent
/// through an encoder.
pub struct Writer<'a> {
    images: &'a Images,
    caps: &'a Capabilities,
    background: Option<Color>,
    foreground: Option<Color>,
    /// Every line dimmed, as behind a panel.
    dim: bool,
    /// Placeholders written whole, each cell with its position: on a row a
    /// bar is drawn over, and in print mode.
    whole: bool,
    /// The colour of placeholders and of the bands below them.
    ink: Ink,
    /// How long the bands have moved, which tells where their light part
    /// is.
    elapsed: Duration,
    /// What the terminal holds of the images.
    encoder: &'a mut Encoder,
    /// Whether the rows written since it was last asked sent image data or
    /// the command that deletes a replaced image.
    sent: bool,
    /// The sends of the row being written, which [`Writer::row`] hands over
    /// apart from its cells.
    sends: Vec<u8>,
    /// Where the rows written now end, when they are in an area; `None`
    /// is the window's right edge.
    edge: Option<Edge>,
    /// Whether the row rendered last was a frame of an animation that kiri
    /// plays, a [`Traffic::Frame`].
    framed: bool,
    /// Whether a frame written since the last query for the cursor had
    /// such a row among the rows it wrote out.
    frame_written: bool,
    /// Whether the row rendered last drew a picture that kiri plays by
    /// redrawing its cells.
    redrawn: bool,
    /// The pieces the row rendered last kept back from its cells, each at
    /// its column of the line.
    pieces: Vec<LinePiece>,
}

/// A piece of a row's picture that the adapter kept back from the row's
/// cells, with the cell it starts at, counted in cells from the first of
/// the line: the writer knows where the picture is in the line, and the
/// adapter only where the piece is in the picture's row.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LinePiece {
    pub column: u16,
    /// What places the piece.
    pub bytes: Vec<u8>,
    /// What takes it away again; empty where text written over it does.
    pub away: Vec<u8>,
    /// What it shows, where the presenter places it itself.
    pub shows: Option<Crop>,
}

impl LinePiece {
    /// The adapter's `kept` piece as it lies in a line, the row's own
    /// `column` added to its offset.
    fn of(kept: Kept, column: usize) -> Self {
        let column = u16::try_from(column)
            .unwrap_or(u16::MAX)
            .saturating_add(kept.offset);
        Self {
            column,
            bytes: kept.bytes,
            away: kept.away,
            shows: kept.shows,
        }
    }

    /// A number that is the same for the same pieces, and for no others
    /// but by chance: what stands for them in the comparison of a row,
    /// whose cells are blank when they are kept back. 0 for none.
    pub fn digest(pieces: &[LinePiece]) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        if pieces.is_empty() {
            return 0;
        }
        let mut hasher = DefaultHasher::new();
        pieces.hash(&mut hasher);
        hasher.finish()
    }
}

/// The right edge of an area a row is written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Edge {
    /// The cells across the area; a row starts at its first.
    pub columns: usize,
    /// Whether the area reaches the window's right edge, where a row is
    /// ended with `ESC [ K`. Elsewhere that would erase what is beside the
    /// area, and the row is ended by erasing the cells it has left.
    pub window: bool,
}

impl<'a> Writer<'a> {
    /// A writer for lines on `page` with the pixels in `images`, sent
    /// through `encoder`, whose adapter writes the rows of images, places
    /// the bands and checks what the terminal holds.
    pub fn new(
        images: &'a Images,
        caps: &'a Capabilities,
        page: Page,
        encoder: &'a mut Encoder,
    ) -> Self {
        Self {
            images,
            caps,
            background: page.background.filter(|_| caps.color),
            foreground: page.foreground.filter(|_| caps.color),
            dim: false,
            whole: false,
            ink: Ink::new(page.foreground, caps),
            elapsed: Duration::ZERO,
            encoder,
            sent: false,
            sends: Vec::new(),
            framed: false,
            frame_written: false,
            redrawn: false,
            pieces: Vec::new(),
            edge: None,
        }
    }

    /// The pictures it draws from.
    pub fn images(&self) -> &'a Images {
        self.images
    }

    /// The rows written from now on are in an area that ends at `edge`; with
    /// `None` they are on the whole window, as they are at first.
    pub fn edge(&mut self, edge: Option<Edge>) {
        self.edge = edge;
    }

    /// The cells a row has, from its first to the right edge it is written
    /// to.
    fn reach(&self) -> usize {
        // Without an area the window's right edge is what a row runs to;
        // `width` stands in for it, which differs only under `--width`.
        // Where a sixel's last column is then right is open: see
        // docs/roadmap.md, 5.1.2.
        self.edge
            .map_or(usize::from(self.caps.width), |edge| edge.columns)
    }

    /// Tells the terminal what `command` says of an animation.
    pub fn control(
        &mut self,
        command: &crate::present::encoder::Command,
        out: &mut impl Write,
    ) -> io::Result<()> {
        self.encoder.control(command, self.caps, out)
    }

    /// What the frames of `picture` are made from, for each placement shown.
    pub fn frame_jobs(&self, picture: &ImageKey) -> Vec<(Placement, FramesJob)> {
        self.encoder.frame_jobs(picture, self.images, self.caps)
    }

    /// Takes the frames built for `picture` at `placement`.
    pub fn install_frames(
        &mut self,
        placement: Placement,
        picture: ImageKey,
        frames: Vec<RgbaImage>,
    ) {
        self.encoder.install_frames(placement, picture, frames);
    }

    /// Takes frames `at` and on of those built for `picture` at
    /// `placement`, the frames of a build that hands them over a piece at
    /// a time.
    pub fn append_frames(
        &mut self,
        placement: Placement,
        picture: ImageKey,
        signature: Signature,
        at: usize,
        frames: Vec<RgbaImage>,
        slices: Vec<Slices>,
    ) {
        let (key, place) = (picture.clone(), placement.clone());
        if self
            .encoder
            .append_frames(placement, picture, signature, at, frames)
        {
            self.encoder.adopt_slices(&place, &key, slices);
        }
    }

    /// What prepares the frames of the places that `jobs` build, off the
    /// loop, for the adapter that has something to make ahead.
    pub fn preparing(
        &self,
        jobs: &[(Placement, FramesJob)],
    ) -> HashMap<Placement, Arc<dyn Prepare>> {
        self.encoder.preparing(jobs, self.caps)
    }

    /// The stills to prepare off the loop for the placements of `lines`
    /// near the view, of which `visible` are in view, as the encoder lists
    /// them ([`Encoder::still_jobs`]); none where the terminal holds no
    /// images.
    pub fn still_jobs(
        &mut self,
        lines: &[Line],
        visible: Range<usize>,
    ) -> Vec<(Placement, StillJob)> {
        if !self.holds_images() {
            return Vec::new();
        }
        self.encoder
            .still_jobs(lines, visible, self.images, self.caps)
    }

    /// What prepares those stills off the loop, for an adapter that has it.
    pub fn preparing_still(&self) -> Option<Arc<dyn PrepareStill>> {
        self.encoder.preparing_still()
    }

    /// The bytes of the stills prepared off the loop that wait for a draw.
    pub fn prepared_bytes(&self) -> u64 {
        self.encoder.ready_bytes()
    }

    /// Takes a still prepared off the loop, to send when its placement is
    /// drawn, unless it is no longer what the placement shows.
    pub fn take_ready(&mut self, ready: ReadyStill) {
        self.encoder.take_ready(ready, self.images, self.caps);
    }

    /// Tells that the still of `place` failed off the loop: the placement is
    /// drawn on the loop.
    pub fn still_failed(&mut self, place: Placement) {
        self.encoder.still_failed(place);
    }

    /// Tells where each animation is in its life, which decides what is
    /// drawn in its picture.
    pub fn show_marks(&mut self, marks: HashMap<ImageKey, State>) {
        self.encoder.show_marks(marks);
    }

    /// Has the animations that kiri plays show the frames `frames` tells.
    pub fn show_frames(&mut self, frames: HashMap<ImageKey, usize>) {
        self.encoder.show_frames(frames);
    }

    /// The animations sent with their frames since this was last asked.
    pub fn take_fresh(&mut self) -> Vec<ImageKey> {
        self.encoder.take_fresh()
    }

    /// Dims the lines written from now on, or stops dimming them.
    pub fn dim(&mut self, dim: bool) {
        self.dim = dim;
    }

    /// Writes the placeholders of the rows from now on whole, or stops. A
    /// row that a bar is drawn over needs them whole, as the cells after
    /// the bar would otherwise take their position from its text; so do
    /// printed rows, which the terminal may wrap anew.
    pub fn whole_placeholders(&mut self, whole: bool) {
        self.whole = whole;
    }

    /// The rows `line` occupies.
    pub fn rows(&self, line: &Line) -> u8 {
        rows(line, self.caps)
    }

    /// The style that fills the rest of a row: the page's background.
    pub fn fill(&self) -> Style {
        Style {
            bg: self.background,
            ..Style::default()
        }
    }

    /// The canvas this writer draws on: the page's background as it is
    /// shown (none without colour) and the cell size of its capabilities.
    pub fn canvas(&self) -> Canvas {
        Canvas {
            background: self.background,
            cell: self.caps.cell_pixels,
        }
    }

    /// The state part of a clear: tells the encoder the screen is cleared,
    /// so that what is drawn in cells is sent anew. [`Writer::clear_bytes`]
    /// writes the clear itself; a frame calls this before it renders and
    /// that after it has written its sends.
    pub fn cleared(&mut self) {
        self.encoder.cleared();
    }

    /// Erases the whole screen in the page's background and leaves the
    /// cursor at the top left with the terminal's default style.
    pub fn clear_bytes(&self, out: &mut impl Write) -> io::Result<()> {
        let fill = self.fill();
        transition(&Style::default(), &fill, self.caps, out)?;
        out.write_all(b"\x1b[H\x1b[2J")?;
        transition(&fill, &Style::default(), self.caps, out)
    }

    /// Runs `send`, which gets the encoder and `out`, and notes whether it
    /// wrote any bytes to `out`, for [`Writer::sent_image`]. The bytes may be
    /// image data or the command that deletes an image that is replaced:
    /// both count, as a row that wrote either is written again. Every use of
    /// the encoder that may send an image while a row is written goes
    /// through here. [`Writer::send_again`] does not: it sends outside any
    /// row, and what it sends is no part of a row's bytes.
    fn sending<W: Write + ?Sized, T>(
        &mut self,
        out: &mut W,
        send: impl FnOnce(&mut Encoder, &mut Counted<'_, W>) -> io::Result<T>,
    ) -> io::Result<T> {
        let mut counted = Counted { out, bytes: 0 };
        let result = send(&mut *self.encoder, &mut counted)?;
        self.sent |= counted.bytes > 0;
        Ok(result)
    }

    /// As `sending`, for what the terminal keeps from frame to frame: the
    /// bytes go to the row's sends, not to its cells.
    fn sending_apart<T>(
        &mut self,
        send: impl FnOnce(&mut Encoder, &mut Counted<'_, Vec<u8>>) -> io::Result<T>,
    ) -> io::Result<T> {
        let mut sends = std::mem::take(&mut self.sends);
        let result = self.sending(&mut sends, send);
        self.sends = sends;
        result
    }

    /// Whether the pictures behind a panel are darkened by a shade placed
    /// over them: where the terminal places images as bands are.
    pub fn shades(&self) -> bool {
        self.caps.places_bands()
    }

    /// What is between kiri and the terminal.
    pub fn carrier(&self) -> &Carrier {
        &self.caps.carrier
    }

    /// How hard an image is compressed on this terminal.
    pub fn effort(&self) -> Effort {
        self.encoder.sends_by().effort
    }

    /// Writes the loading band over the row and places it there, sending
    /// its image first if it has not been sent.
    fn write_band(
        &mut self,
        band: &crate::typeset::style::Band,
        out: &mut impl Write,
    ) -> io::Result<()> {
        let cell = cell_size(self.caps);
        let (ink, elapsed, effort) = (self.ink, self.elapsed, self.effort());
        let id = self.sending(out, |encoder, out| {
            encoder.band(band.columns, cell, ink, elapsed, effort, out)
        })?;
        out.write_all(b"\x1b7")?;
        if band.indent > 0 {
            write!(out, "\x1b[{}C", band.indent)?;
        }
        let down = band_offset(cell.1, band.low);
        (self.encoder.held_part()?).place(Placing { image: id, down }, out)?;
        out.write_all(b"\x1b8")
    }

    /// Writes row `row` of `line` in two parts: to `sends` what the terminal
    /// keeps from frame to frame, which is the data of the images the row
    /// shows if it does not hold them yet and the delete of one they
    /// replace, and to `cells` what is drawn on the screen: text,
    /// placeholders, sixels and a loading band, which stays whole among the
    /// cells as it is sent anew with each clear. The sends come before
    /// anything that erases the row: the caller decides where they go. The
    /// cells leave the cursor at the row's end with the terminal's default
    /// style.
    pub fn row(
        &mut self,
        line: &Line,
        row: u8,
        sends: &mut impl Write,
        cells: &mut impl Write,
    ) -> io::Result<()> {
        self.sends.clear();
        self.pieces.clear();
        self.framed = false;
        let result = self.cells(line, row, cells);
        self.redrawn = self.encoder.take_redrew();
        let apart = std::mem::take(&mut self.sends);
        result?;
        sends.write_all(&apart)
    }

    /// The cells of `row`, with its sends collected in `self.sends`.
    fn cells(&mut self, line: &Line, row: u8, out: &mut impl Write) -> io::Result<()> {
        let caps = self.caps;
        if !caps.styling {
            let text: String = (line.lead.iter().chain(&line.spans).chain(&line.trail))
                .map(|span| span.text.as_str())
                .collect();
            return out.write_all(text.trim_end().as_bytes());
        }
        // Drawn over the row, from where it starts, and not behind a panel,
        // which it would be drawn over; the line holds a band only where
        // Capabilities::places_bands says bands are placed, and elsewhere
        // the status line tells the progress.
        let drawn = row == 0 && !self.dim;
        let band = line
            .loading
            .as_ref()
            .and_then(|loading| loading.band.as_ref());
        if let Some(band) = band.filter(|_| drawn) {
            debug_assert!(caps.places_bands(), "a band on a terminal that places none");
            self.write_band(band, out)?;
        }
        let image = match &line.image {
            Some(image) if !self.is_blank_box(&image.placement) && !self.waits(image) => {
                Some((image, self.draw_image(image)?))
            }
            _ => None,
        };
        let (background, foreground, dim) = (self.background, self.foreground, self.dim);
        let paint = |style: &Style| Style {
            fg: style.fg.or(foreground),
            bg: style.bg.or(background),
            dim: style.dim || dim,
            ..style.clone()
        };
        // A line with scaled text occupies as many rows as its largest
        // scale but is written only on the first; the rows below get the
        // lead, the trail and the fill around it.
        let block_width = width(&line.spans);
        let mut current = Style::default();
        // A sixel that reaches the last column: nothing is written after it,
        // as that would remove its last cell.
        let mut reaches_last = false;
        for (at, span) in line.lead.iter().enumerate() {
            let style = paint(&span.style);
            transition(&current, &style, caps, out)?;
            // What is for the first row only is blank below it.
            if row > 0 && line.lead_once.get(at) == Some(&true) {
                write!(out, "{}", " ".repeat(width(std::slice::from_ref(span))))?;
            } else {
                out.write_all(span.text.as_bytes())?;
            }
            current = style;
        }
        let lead_width = width(&line.lead);
        if row == 0 {
            let mut column = lead_width;
            for span in &line.spans {
                if let Some(embed) = &span.embed {
                    let at = Placed { row: 0, column };
                    reaches_last = self.embed_cells(span, embed, at, &paint, &mut current, out)?;
                    column += width(std::slice::from_ref(span));
                    if reaches_last {
                        break;
                    }
                    continue;
                }
                column += width(std::slice::from_ref(span));
                let style = paint(&span.style);
                transition(&current, &style, caps, out)?;
                if span.style.size != TextSize::NORMAL {
                    kitty::text::write_sized(out, span.style.size, &span.text)?;
                } else {
                    out.write_all(span.text.as_bytes())?;
                }
                current = style;
            }
            if let Some((image, drawn)) = image.filter(|_| !reaches_last) {
                reaches_last =
                    self.write_image_row(line, image, drawn, &paint, &mut current, out)?;
            } else if let Some(image) = line.image.as_ref().filter(|_| !reaches_last) {
                self.write_blank_box(image, &paint, &mut current, out)?;
            }
        } else if line.spans.iter().any(|span| span.embed.is_some()) {
            let reach = background.is_some() || !line.trail.is_empty();
            reaches_last = self.embed_rows(
                &line.spans,
                Placed {
                    row,
                    column: lead_width,
                },
                reach,
                &paint,
                &mut current,
                out,
            )?;
        } else if (background.is_some() || !line.trail.is_empty()) && block_width > 0 {
            // Step over the scaled text to write the trail and fill the
            // rest of the row. `CSI 0 C` would still move one cell.
            write!(out, "\x1b[{block_width}C")?;
        }
        if reaches_last {
            return transition(&current, &Style::default(), caps, out);
        }
        write_spans(&line.trail, paint, &mut current, caps, out)?;
        if background.is_some() {
            let image = line.image.as_ref().filter(|_| row == 0);
            let image = image.map_or(0, |image| {
                usize::from(image.columns.end.saturating_sub(image.columns.start))
            });
            let used = lead_width + width(&line.spans) + width(&line.trail) + image;
            return self.fill_row(&current, used, out);
        }
        transition(&current, &Style::default(), caps, out)
    }
}

impl Writer<'_> {
    /// Ends a row of which `used` cells are written, the cursor after them
    /// and in the style `current`, in the page's background, and leaves the
    /// terminal's default style. At the window's right edge that is a clear
    /// to the end of the row, or spaces where a clear keeps the pictures. In
    /// an area that stops short of it, a clear would take the cells beside
    /// the area: the cells the area has left are erased, and no more.
    fn fill_row(&self, current: &Style, used: usize, out: &mut impl Write) -> io::Result<()> {
        let caps = self.caps;
        match self.edge.filter(|edge| !edge.window) {
            // Where a clear keeps the pictures under the cells, the cells
            // the row has left are written over with spaces, as an erase is.
            None if self.facts().erase_keeps_pictures => {
                transition(current, &Style::default(), caps, out)?;
                self.erase_chars(self.reach().saturating_sub(used), out)
            }
            None => {
                let fill = self.fill();
                transition(current, &fill, caps, out)?;
                out.write_all(b"\x1b[K")?;
                transition(&fill, &Style::default(), caps, out)
            }
            Some(edge) => {
                transition(current, &Style::default(), caps, out)?;
                self.erase_chars(edge.columns.saturating_sub(used), out)
            }
        }
    }
}

impl Writer<'_> {
    /// Whether `placement` is the box of a picture that has no pixels now
    /// and that nothing dimmed stands in for, so there is nothing to draw: a
    /// picture let go of, which a terminal that holds no copy is not sent,
    /// or one that is yet to come, as a page of a PDF is. The row is blank.
    fn is_blank_box(&self, placement: &Placement) -> bool {
        let Some(key) = placement.key.image() else {
            return false;
        };
        let images = self.images;
        placement.shows == Shows::Placeholder
            && !matches!(images.placeholder(key), Some(Placeholder::Old(_)))
    }

    /// Whether the picture `image` shows waits for its still prepared off
    /// the loop at its first showing, so that its row is blank for now and
    /// nothing is built on the loop ([`Encoder::waits_for_still`]). The
    /// layout knows nothing of it: the picture has come, and no band is
    /// drawn.
    fn waits(&mut self, image: &ImageRow) -> bool {
        self.encoder.waits_for_still(&image.placement)
    }

    /// Writes the cells of `image`, a row of a blank box, blank
    /// in the row's background.
    fn write_blank_box(
        &self,
        image: &ImageRow,
        paint: &impl Fn(&Style) -> Style,
        current: &mut Style,
        out: &mut impl Write,
    ) -> io::Result<()> {
        let style = plain_style(image, paint);
        transition(current, &style, self.caps, out)?;
        write!(out, "{}", " ".repeat(image.columns.len()))?;
        *current = style;
        Ok(())
    }

    /// Gets what `image`, one row of an image shown as a block, is drawn
    /// with: its identity, with the image in the row's sends where the
    /// terminal holds images and does not hold it yet.
    fn draw_image(&mut self, image: &ImageRow) -> io::Result<Drawn> {
        let ImageRow {
            placement,
            row,
            page,
            overlay,
            boxes,
            ..
        } = image;
        if let Some(page) = page {
            (self.encoder).page(&placement.key, page, overlay.as_ref());
        }
        let (images, caps) = (self.images, self.caps);
        let (id, inset) = self.sending_apart(|encoder, out| {
            let (id, inset) = encoder.part_id(placement, images, caps, out)?;
            // A page of a PDF, which has the boxes, has no picture that plays.
            match boxes {
                Some(boxes) => {
                    let boxed = encoder.boxed_inset(placement, boxes, images, caps, out)?;
                    Ok((id, boxed.or(inset)))
                }
                None => Ok((id, inset)),
            }
        })?;
        Ok((id, *row, inset))
    }

    /// Writes the image of a row, `drawn`, after the text of `line` in the
    /// cells of `image.columns`. Returns whether the row's pixels reach the
    /// last column of the window, after which nothing may be written.
    fn write_image_row(
        &mut self,
        line: &Line,
        image: &ImageRow,
        drawn: Drawn,
        paint: &impl Fn(&Style) -> Style,
        current: &mut Style,
        out: &mut impl Write,
    ) -> io::Result<bool> {
        let caps = self.caps;
        // Placeholders are neither underlined nor links, and their
        // foreground colour is the low 24 bits of the image id. Their
        // background shows where the image is transparent. A sixel is
        // drawn over blank cells in the style of the row.
        let plain = plain_style(image, paint);
        transition(current, &plain, caps, out)?;
        // The links of a page are hyperlinks over its placeholders, or the
        // blank cells under its sixel. Without hyperlinks the cells are for
        // selecting a link only.
        let links = if caps.hyperlinks {
            &image.links[..]
        } else {
            &[]
        };
        let (id, row, inset) = drawn;
        let columns = image.columns.clone();
        let start = width(&line.lead) + width(&line.spans);
        let drawing = self.encoder.facts().drawing;
        let last = self.reaches_last(drawing, start, columns.len());
        let at = (row, inset.as_ref());
        let frame = (self.encoder).row_frame(&image.placement, at, self.images, caps);
        let row = Row {
            image: id,
            placement: &image.placement,
            images: self.images,
            row,
            columns,
            frame,
            background: self.shown(image.background),
            links,
            inset: inset.as_ref(),
            whole: self.whole,
            last,
            cell: cell_size(caps),
            pixels: None,
        };
        self.framed |= row.traffic() == Traffic::Frame;
        self.encoder.write_row(row, caps, out)?;
        self.keep_pieces_at(start);
        *current = left_by(drawing, plain);
        Ok(last)
    }

    /// Writes row `row`, below the first, of a line of `spans` with images
    /// in them: steps over each text span and writes the next row of each
    /// image in its cells, and with `reach`, steps on to the end of the
    /// spans.
    fn embed_rows(
        &mut self,
        spans: &[Span],
        at: Placed,
        reach: bool,
        paint: &impl Fn(&Style) -> Style,
        current: &mut Style,
        out: &mut impl Write,
    ) -> io::Result<bool> {
        let mut step = 0;
        let Placed { row, mut column } = at;
        for span in spans {
            let cells = width(std::slice::from_ref(span));
            match span
                .embed
                .as_ref()
                .filter(|embed| u16::from(row) < embed.rows)
            {
                Some(embed) => {
                    if step > 0 {
                        write!(out, "\x1b[{step}C")?;
                        step = 0;
                    }
                    let at = Placed { row, column };
                    if self.embed_cells(span, embed, at, paint, current, out)? {
                        return Ok(true);
                    }
                }
                // Normal-size cells with a background, such as a list's
                // marker in an alert, are drawn blank below the first row.
                None if span.style.size == TextSize::NORMAL && span.style.bg.is_some() => {
                    if step > 0 {
                        write!(out, "\x1b[{step}C")?;
                        step = 0;
                    }
                    let blank = paint(&Style {
                        bg: span.style.bg,
                        ..Style::default()
                    });
                    transition(current, &blank, self.caps, out)?;
                    write!(out, "{}", " ".repeat(cells))?;
                    *current = blank;
                }
                None => step += cells,
            }
            column += cells;
        }
        if step > 0 && reach {
            write!(out, "\x1b[{step}C")?;
        }
        Ok(false)
    }

    /// Writes row `embed.row + at.row` of the image `embed` in the cells of
    /// `span` at `at`. On kitty these are placeholders, whose foreground
    /// colour is the image id; on sixel they are blank cells with the row's
    /// sixel over them. Either way they have the span's background and
    /// link, but no underline or other attribute. Returns whether the row's
    /// pixels reach the last column, after which nothing may be written.
    fn embed_cells(
        &mut self,
        span: &Span,
        embed: &Embed,
        at: Placed,
        paint: &impl Fn(&Style) -> Style,
        current: &mut Style,
        out: &mut impl Write,
    ) -> io::Result<bool> {
        let Placed { row, column } = at;
        let (images, caps) = (self.images, self.caps);
        let plain = paint(&Style {
            bg: span.style.bg,
            link: span.style.link.clone(),
            ..Style::default()
        });
        let columns = embed.placement.size.columns;
        let id =
            self.sending_apart(|encoder, out| encoder.id(&embed.placement, images, caps, out))?;
        transition(current, &plain, self.caps, out)?;
        let drawing = self.encoder.facts().drawing;
        let last = self.reaches_last(drawing, column, usize::from(columns));
        let row = Row {
            image: id,
            placement: &embed.placement,
            images,
            row: embed.row + u16::from(row),
            columns: 0..columns,
            frame: None,
            background: self.shown(span.style.bg),
            links: &[],
            inset: None,
            whole: self.whole,
            last,
            cell: cell_size(caps),
            pixels: None,
        };
        self.encoder.write_row(row, caps, out)?;
        self.keep_pieces_at(column);
        *current = left_by(drawing, plain);
        Ok(last)
    }

    /// Takes the pieces the row just written kept back and keeps them with
    /// their columns in the line, the row's own `column` added.
    fn keep_pieces_at(&mut self, column: usize) {
        let pieces = (self.encoder.take_kept().into_iter()).map(|kept| LinePiece::of(kept, column));
        self.pieces.extend(pieces);
    }

    /// Whether the `cells` of an image from column `start` reach the last
    /// column of the row, where pixels are drawn over them: the cursor
    /// stops there, and what is written after them removes the last cell's
    /// pixels.
    fn reaches_last(&self, drawing: Drawing, start: usize, cells: usize) -> bool {
        drawing == Drawing::Pixels && start + cells >= self.reach()
    }
}

/// The style the cells of an image leave the terminal in, which were written
/// in the style `plain`: characters leave the terminal's foreground, cells
/// that set both colours leave neither, and pixels drawn over blank cells
/// leave the style of the cells.
fn left_by(drawing: Drawing, plain: Style) -> Style {
    match drawing {
        Drawing::Characters => Style { fg: None, ..plain },
        Drawing::Cells => Style {
            fg: None,
            bg: None,
            ..plain
        },
        Drawing::Pixels => plain,
    }
}

/// Where an image in text is written: on row `row` of its line, whose
/// cells start at `column` of the window.
#[derive(Clone, Copy)]
struct Placed {
    row: u8,
    column: usize,
}

/// What [`Writer::ask_after_frame`] asked about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AfterFrame {
    /// It did not ask.
    Nothing,
    /// The cells written over images replaced.
    Cells,
    /// A frame of an animation, and the cells with it.
    Frame,
}

/// A writer that counts the bytes that go through it.
struct Counted<'w, W: Write + ?Sized> {
    out: &'w mut W,
    bytes: usize,
}

impl<W: Write + ?Sized> Write for Counted<'_, W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let written = self.out.write(buf)?;
        self.bytes += written;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
}

impl Writer<'_> {
    /// Whether kitty's graphics go through tmux, which drops them while
    /// kiri's pane is not shown.
    pub fn through_tmux(&self) -> bool {
        self.caps.carrier.wraps_graphics
    }

    /// Sends every image again as its rows are next written, as the
    /// terminal may have lost them.
    pub fn lost(&mut self) {
        // A sixel is drawn with its row, so nothing is sent again.
        if self.holds_images() {
            self.encoder.lost();
        }
    }

    /// Sends the images tmux may have dropped while the pane was hidden
    /// again as their rows are next written: whether there were any.
    pub fn lost_away(&mut self) -> bool {
        self.encoder.lost_away()
    }

    /// Whether an image was sent through tmux since this was last asked:
    /// kitty is then asked about it once the reader rests.
    pub fn take_sent_lately(&mut self) -> bool {
        self.encoder.take_sent_lately()
    }

    /// Notes that the reader rests with `lines` on the screen, behind tmux:
    /// kitty is to be asked about their images as well as those sent.
    pub fn ask_about_view(&mut self, lines: &[Line]) {
        if self.holds_images() {
            (self.encoder).ask_about_view(lines, self.images, self.caps);
        }
    }

    /// The reader is at the pane ([`Encoder::ask_anew`]).
    pub fn ask_anew(&mut self) {
        self.encoder.ask_anew();
    }

    /// Whether there is an image behind tmux to ask kitty about at `now`.
    pub fn has_to_ask(&self, now: Instant) -> bool {
        self.encoder.has_to_ask(now)
    }

    /// What kitty has not answered at `now` about the images behind tmux.
    pub(crate) fn unanswered(&self, now: Instant) -> Unanswered {
        self.encoder.unanswered(now)
    }

    /// Asks kitty about the images behind tmux that wait for it, as
    /// [`Encoder::ask_waiting`] says; it answers each as the adapter's
    /// `read_answer` reads.
    pub fn ask_waiting(&mut self, now: Instant, out: &mut impl Write) -> io::Result<()> {
        self.encoder.ask_waiting(now, out)
    }

    /// Asks kitty whether it holds the images shown by the `lines` that are
    /// on the screen at `now`, as the reader has stopped; nothing on sixel.
    pub fn check_view(
        &mut self,
        lines: &[Line],
        now: Instant,
        out: &mut impl Write,
    ) -> io::Result<()> {
        if !self.holds_images() {
            return Ok(());
        }
        (self.encoder).check_view(lines, self.images, self.caps, now, out)
    }

    /// Writes the cursor move that makes kitty show an image sent again
    /// under placeholders on the screen; the caller flushes what it sent
    /// before it, and it afterwards.
    pub fn nudge(&mut self, out: &mut impl Write) -> io::Result<()> {
        if !self.holds_images() {
            return Ok(());
        }
        self.encoder.held_part()?.nudge(out)
    }

    /// Sends image `id` again, as kitty answered it does not hold it; whether
    /// the frame has to be drawn again for that ([`Encoder::send_again`]).
    pub fn send_again(&mut self, id: Identity, out: &mut impl Write) -> io::Result<bool> {
        (self.encoder).send_again(id, self.images, self.caps, out)
    }

    /// Takes kitty's answer to the check of image `id`, that it holds it
    /// if `held`: one it holds starts its tries to send it again for being
    /// lost anew, so that three failures in a row are the cap.
    pub fn answered(&mut self, id: Identity, held: bool) {
        if held {
            self.encoder.held_by_terminal(id);
        }
        self.encoder.answered(id);
    }

    /// Takes the answer to the last query for the cursor's position: the
    /// images replaced before it are deleted ([`Encoder::cells_taken`]).
    pub fn cells_taken(&mut self, out: &mut impl Write) -> io::Result<()> {
        self.encoder.cells_taken(out)
    }

    /// Tells the encoder which images the next frame shows and which are
    /// near them, in each of the shown `areas`, so that past its budget
    /// it lets go of others first. Call it beside the draw. Nothing on
    /// sixel, which holds no images.
    pub fn near(&mut self, areas: &[Near<'_>]) {
        if self.holds_images() {
            self.encoder.near(areas, self.images);
        }
    }

    /// A new frame starts: the images it shows are asked for after this, and
    /// [`Writer::delete_unused`] then deletes those let go of that it did
    /// not take back.
    pub fn start_frame(&mut self) {
        self.encoder.start_frame();
    }

    /// Deletes from the terminal the images the encoder no longer keeps,
    /// once the frame is rendered and before its sends are written.
    pub fn delete_unused(&mut self, out: &mut impl Write) -> io::Result<()> {
        if !self.holds_images() {
            self.encoder.discard_unused();
            return Ok(());
        }
        self.encoder.delete_unused(out)
    }

    /// Whether the terminal holds images by id, as kitty does: what the
    /// adapter of the terminal says, G3.5's question, which guards every
    /// operation on what the terminal holds.
    pub fn holds_images(&self) -> bool {
        self.encoder.holds_images()
    }

    /// What the adapter of the terminal writes the rows of images by.
    pub fn facts(&self) -> Facts {
        self.encoder.facts()
    }

    /// Whether the row rendered last, by [`Writer::row`], is a row of a
    /// frame of an animation that kiri plays: a [`Traffic::Frame`].
    pub fn framed(&self) -> bool {
        self.framed
    }

    /// Whether the row rendered last, by [`Writer::row`], drew a picture
    /// that kiri plays by redrawing its cells.
    pub fn redrawn(&self) -> bool {
        self.redrawn
    }

    /// The pieces the row rendered last, by [`Writer::row`], kept back from
    /// its cells: none unless the adapter keeps them back.
    pub fn pieces(&self) -> &[LinePiece] {
        &self.pieces
    }

    /// The presenter wrote out a row that [`Writer::framed`] said is a
    /// frame's.
    pub fn frame_written(&mut self) {
        self.frame_written = true;
    }

    /// Asks the terminal for the cursor's position after a frame that
    /// wrote out rows of an animation's frame, where the adapter knows a
    /// frame by that answer ([`FrameSignal::CursorQuery`]): the terminal
    /// answers once it has handled the frame. It is asked too after a frame
    /// that replaced images through tmux, which answers itself once it has
    /// taken in the cells; one query serves both. What it asked about, which
    /// makes the answer owed. Called once a frame is written.
    pub fn ask_after_frame(&mut self, out: &mut impl Write) -> io::Result<AfterFrame> {
        let written = std::mem::take(&mut self.frame_written);
        let frame = written && self.facts().signal == FrameSignal::CursorQuery;
        let cells = self.encoder.ask_about_cells();
        if !frame && !cells {
            return Ok(AfterFrame::Nothing);
        }
        out.write_all(CURSOR_POSITION.as_bytes())?;
        Ok(match frame {
            true => AfterFrame::Frame,
            false => AfterFrame::Cells,
        })
    }

    /// The held part of the adapter of the terminal, which places the
    /// shade; an error where the terminal holds no images.
    pub fn held_part(&mut self) -> io::Result<&mut dyn Held> {
        self.encoder.held_part()
    }

    /// The colour the cells of a row show under its image: `under`, the
    /// colour of the block it lies in, else the page's, else the
    /// terminal's own, where kiri knows one; a colour that kiri writes in
    /// 256 colours is the one of those that the terminal shows. `None`
    /// without colours.
    fn shown(&self, under: Option<Color>) -> Option<Rgb> {
        if !self.caps.color {
            return None;
        }
        let (color, written) = match under.or(self.background) {
            Some(color) => (color, true),
            None => (self.caps.background?, false),
        };
        let Color::Rgb(red, green, blue) = color.rgb_or_xterm(&self.caps.palette) else {
            unreachable!("a colour that is RGB or else xterm's is RGB");
        };
        let approximated = written && !self.caps.truecolor() && matches!(color, Color::Rgb(..));
        Some(match approximated {
            true => match Color::xterm(sgr::nearest_256([red, green, blue])) {
                Color::Rgb(r, g, b) => [r, g, b],
                Color::Palette(_) => unreachable!("xterm's colours are RGB"),
            },
            false => [red, green, blue],
        })
    }

    /// Draws the bands of the images that are loading from now on as they
    /// are `elapsed` after their start.
    pub fn at(&mut self, elapsed: Duration) {
        self.elapsed = elapsed;
    }

    /// Whether a band below an image that is loading is on the screen.
    pub fn has_bands(&self) -> bool {
        self.encoder.has_bands()
    }

    /// Whether a placement in view waited for its still in the frame drawn
    /// last: the loop then looks for it within a frame, as it moves bands.
    pub fn waiting(&self) -> bool {
        self.encoder.waited()
    }

    /// Whether the rows written since this was last asked wrote image data
    /// or the command that deletes an image; asking forgets it.
    pub fn sent_image(&mut self) -> bool {
        std::mem::take(&mut self.sent)
    }

    /// Erases `count` cells from the cursor on, in the page's background,
    /// leaving the cursor where it is and the terminal's default style. On
    /// the erase path a scaled character among them goes whole, both
    /// rows. Nothing for 0. Where an erase keeps the pictures under the
    /// cells, as zellij's does, the cells are written over with spaces
    /// instead; the cursor is saved and restored around them, as it need not
    /// be moved back. The spaces path is only taken where no scaled text is
    /// drawn (zellij), so the rule about scaled characters does not reach it.
    pub fn erase_chars(&self, count: usize, out: &mut impl Write) -> io::Result<()> {
        if count == 0 {
            return Ok(());
        }
        if self.facts().erase_keeps_pictures {
            return self.blank(b"", count, out);
        }
        let fill = self.fill();
        transition(&Style::default(), &fill, self.caps, out)?;
        write!(out, "\x1b[{count}X")?;
        transition(&fill, &Style::default(), self.caps, out)
    }

    /// Scrolls the whole screen by `rows`, up when positive, with the
    /// colours of the page in effect, so that the rows that come in are
    /// blank in the page's background, as the rows a clear and an erase
    /// leave are. The default style is back after it.
    pub fn scroll(&self, rows: isize, out: &mut impl Write) -> io::Result<()> {
        let fill = self.fill();
        out.write_all(b"\x1b[0m")?;
        transition(&Style::default(), &fill, self.caps, out)?;
        scroll(rows, out)?;
        transition(&fill, &Style::default(), self.caps, out)
    }

    /// Erases the row the cursor is on in the page's background, leaving
    /// the cursor where it is and the terminal's default style. Where an
    /// erase keeps the pictures under the cells, the whole row of the window
    /// is written over with spaces from its first column, and the cursor is
    /// restored after them.
    pub fn erase_line(&self, out: &mut impl Write) -> io::Result<()> {
        if self.facts().erase_keeps_pictures {
            return self.blank(b"\r", usize::from(self.caps.width), out);
        }
        let fill = self.fill();
        transition(&Style::default(), &fill, self.caps, out)?;
        out.write_all(b"\x1b[2K")?;
        transition(&fill, &Style::default(), self.caps, out)
    }

    /// Writes `count` spaces in the page's background after `start`, between
    /// a saved cursor and its restore, which leaves the terminal's default
    /// style as it was at entry. For a terminal whose erase keeps the
    /// pictures under the cells.
    fn blank(&self, start: &[u8], count: usize, out: &mut impl Write) -> io::Result<()> {
        let fill = self.fill();
        out.write_all(b"\x1b7")?;
        out.write_all(start)?;
        transition(&Style::default(), &fill, self.caps, out)?;
        write!(out, "{}", " ".repeat(count))?;
        transition(&fill, &Style::default(), self.caps, out)?;
        out.write_all(b"\x1b8")
    }

    /// Writes `spans` in their own styles, without the page's colours, and
    /// leaves the cursor at their end with the terminal's default style.
    pub fn bar(&self, spans: &[Span], out: &mut impl Write) -> io::Result<()> {
        let mut current = Style::default();
        write_spans(spans, Style::clone, &mut current, self.caps, out)?;
        transition(&current, &Style::default(), self.caps, out)
    }
}

/// Writes normal-size spans, leaving `current` at the last one's style.
fn write_spans(
    spans: &[Span],
    paint: impl Fn(&Style) -> Style,
    current: &mut Style,
    caps: &Capabilities,
    out: &mut impl Write,
) -> io::Result<()> {
    for span in spans {
        let style = paint(&span.style);
        transition(current, &style, caps, out)?;
        out.write_all(span.text.as_bytes())?;
        *current = style;
    }
    Ok(())
}

fn transition(
    from: &Style,
    to: &Style,
    caps: &Capabilities,
    out: &mut impl Write,
) -> io::Result<()> {
    if from.link != to.link {
        if from.link.is_some() {
            close_link(out)?;
        }
        if let Some(url) = &to.link {
            open_link(out, url)?;
        }
    }
    if from.attributes() != to.attributes() {
        out.write_all(b"\x1b[0")?;
        for code in sgr_codes(to, caps) {
            write!(out, ";{code}")?;
        }
        out.write_all(b"m")?;
    }
    Ok(())
}

fn sgr_codes(style: &Style, caps: &Capabilities) -> Vec<String> {
    let mut codes = Vec::new();
    for (on, code) in [
        (style.bold, "1"),
        (style.dim, "2"),
        (style.italic, "3"),
        (style.reverse, "7"),
        (style.strike, "9"),
    ] {
        if on {
            codes.push(code.to_owned());
        }
    }
    if let Some(code) = underline_code(style.underline, caps) {
        codes.push(code.to_owned());
    }
    if !caps.color {
        return codes;
    }
    let truecolor = caps.truecolor();
    if let Some(color) = style.fg {
        codes.push(color_code(color, 30, truecolor));
    }
    if let Some(color) = style.bg {
        codes.push(color_code(color, 40, truecolor));
    }
    // An underline colour (SGR 58) comes with the underline styles: kitty
    // introduced both, and the terminals that took one took the other.
    if let Some(color) = style.underline_color.filter(|_| caps.styled_underlines)
        && style.underline != Underline::None
    {
        codes.push(underline_color_code(color, truecolor));
    }
    codes
}

/// SGR 58, which has no short form for the first 16 colours.
fn underline_color_code(color: Color, truecolor: bool) -> String {
    match color {
        Color::Palette(index) => format!("58;5;{index}"),
        Color::Rgb(r, g, b) if truecolor => format!("58;2;{r};{g};{b}"),
        Color::Rgb(r, g, b) => format!("58;5;{}", sgr::nearest_256([r, g, b])),
    }
}

/// Underline styles other than single use the `4:n` form that kitty
/// introduced; other terminals get a single underline.
fn underline_code(underline: Underline, caps: &Capabilities) -> Option<&'static str> {
    match underline {
        Underline::None => None,
        Underline::Single => Some("4"),
        _ if !caps.styled_underlines => Some("4"),
        Underline::Double => Some("4:2"),
        Underline::Curly => Some("4:3"),
        Underline::Dotted => Some("4:4"),
        Underline::Dashed => Some("4:5"),
    }
}

/// `base` is 30 for foreground and 40 for background.
fn color_code(color: Color, base: u8, truecolor: bool) -> String {
    match color {
        Color::Palette(index) => sgr::index_code(index, base),
        Color::Rgb(r, g, b) => sgr::rgb_code([r, g, b], base, truecolor),
    }
}

/// How many pixels below the top of its cell the band goes: a little
/// below the top of a blank line, or over the bottom of a line with text
/// or an image on it, when `low`.
pub fn band_offset(cell_height: u16, low: bool) -> u16 {
    let band = BAND_HEIGHT as u16;
    match low {
        true => cell_height.saturating_sub(band + (cell_height / 10).max(1)),
        false => (cell_height / 6).min(cell_height.saturating_sub(band)),
    }
}

#[cfg(test)]
mod tests;
