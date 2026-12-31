//! The contract between the encoder and a terminal's way of showing images:
//! the sending facts and the two parts every adapter and every held adapter
//! implements.
//!
//! Terminals show an image in one of two models, and the contract is written
//! against both. In the **Held** model (kitty's protocol: kitty, Ghostty)
//! the terminal stores an image under an id, and cells point at it; the
//! adapter sends and deletes images and can ask what the terminal
//! holds. In the **Inline** model (sixel, blocks of characters, iTerm2's
//! protocol) nothing is stored: a row is written with its pixels or
//! characters each time it is drawn, and there are no ids to drop and no
//! answers to read.
//!
//! So the contract is two traits. [`Adapter`] is the part every adapter
//! implements: write a row of an image, or of frame k of an animation;
//! release the encoder's own cache; say how a frame is known to be drawn;
//! give the [`Facts`] it sends by; and, optionally, prepare ahead. [`Held`]
//! is the part only an adapter of the Held model implements: send, delete,
//! check, read the answer to a check, nudge, control an animation, and
//! place. An Inline adapter does not implement it, so it has no empty
//! methods for them; the writer asks once, through [`Adapter::held`],
//! whether the adapter holds images, and reaches the held part only then.
//!
//! An Inline adapter may also take part in a third thing, the **preparing
//! part**: what it makes of the rows of an animation's frames can be made off
//! the loop, on the thread that builds the frames, from plain data. The
//! adapter hands out a [`Prepare`] for the rows a picture is drawn with
//! ([`Adapter::preparing`]), the thread makes [`Slices`] of each frame with
//! it, and the adapter takes them ([`Adapter::adopt`]) and keeps the first
//! ones through the loops ([`Adapter::pin`], [`Adapter::unpin`]). Preparing
//! is not sending: it makes what the adapter writes ready, bytes for sixel and
//! cells for blocks, and the row still goes out in the frame, where it is
//! written. Sixel prepares its rows, and blocks prepare their cells; an
//! adapter that does not, does nothing for these methods.
//!
//! The ledger of what the terminal holds stays in the encoder, with the
//! scaling and the caching; what to send again after a loss, which images
//! are near the view and the tries of a check are its decisions. The
//! contract carries what it does to the terminal.
//!
//! Two things pace an animation that kiri plays by writing its rows again.
//! [`FrameSignal`] says how an adapter knows a frame has reached the
//! terminal (kitty: the answer to a check; sixel: the answer to a query for
//! the cursor's position), and [`Traffic`] tells a still image, which must
//! arrive in order, from a frame of a stream, which may be dropped for a
//! newer one. The writer asks after a frame whose rows are
//! [`Traffic::Frame`] where the signal is [`FrameSignal::CursorQuery`].
//!
//! The contract's identity, [`Identity`], is the content's identity: the id
//! kiri makes of an image's content and the size it is shown at. Kitty's
//! wire encoding of it, the placeholder's colour and diacritic, stays in
//! `kitty/`.
//!
//! kitty's adapter, in `kitty/`, and sixel's, in `sixel/`, serve the
//! encoder, the writer and the presenter: `chosen.rs` picks one by the
//! terminal, which the encoder owns. [`Sending`], the sending half of a
//! run's profile, is given to the encoder.

use std::io::{self, Write};
use std::num::NonZeroU32;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use image::RgbaImage;

use crate::present::cells::Grid;
use crate::typeset::caps::Effort;
use crate::typeset::images::Images;
use crate::typeset::images::size::{Placement, Size};
use crate::typeset::reading::engine::RowLink;

#[cfg(test)]
mod tests;

/// What the content of an image and the size it is shown at make of it: the
/// same image at the same size has the same identity on every run, unless
/// the run is given one of its own. An adapter of the Held model names the
/// image to the terminal by it, and one of the Inline model keys its cache
/// by it.
///
/// It is made from the pixels as they are sent, by [`Identity::of`], or by
/// [`Identity::of_pieces`] for an image sent with frames. Its 32 bits are
/// never zero and its high byte never 255, which kitty's protocol needs:
/// kitty's wire encoding of it is in `kitty/`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Identity(u32);

impl Identity {
    /// The identity with `value`, such as the one a terminal answers with.
    pub const fn new(value: u32) -> Self {
        Self(value)
    }

    /// The identity's 32 bits.
    pub const fn value(self) -> u32 {
        self.0
    }

    /// The identity of `content` shown at its size, `width` × `height`
    /// pixels in `cells`, and of `run` when given. The same image at the
    /// same size gets the same identity on every run without `run`, so
    /// rendering a document again does not replace the images earlier
    /// runs left in the scrollback; a `run` of its own gives each run
    /// identities of its own.
    pub fn of(content: &[u8], width: u32, height: u32, cells: Cells, run: Option<u64>) -> Self {
        Self::of_pieces([content], width, height, cells, run)
    }

    /// [`Identity::of`] for `content` that comes in pieces, which are
    /// hashed one after the other as if they were one.
    pub fn of_pieces<'a>(
        content: impl IntoIterator<Item = &'a [u8]>,
        width: u32,
        height: u32,
        cells: Cells,
        run: Option<u64>,
    ) -> Self {
        let [w0, w1, w2, w3] = width.to_le_bytes();
        let [h0, h1, h2, h3] = height.to_le_bytes();
        let [c0, c1] = cells.columns.to_le_bytes();
        let [r0, r1] = cells.rows.to_le_bytes();
        let size = [w0, w1, w2, w3, h0, h1, h2, h3, c0, c1, r0, r1];
        let mut hash = ContentHash::new();
        content.into_iter().for_each(|piece| hash.feed(piece));
        hash.feed(&size);
        if let Some(run) = run {
            hash.feed(&run.to_le_bytes());
        }
        Self(fold(hash.finish()))
    }
}

/// A 64-bit hash of a stream of bytes that comes in pieces, reading eight
/// bytes at a time, as an image is megabytes. Unlike std's hasher it gives
/// the same value on every run and in every release of Rust, as ids must.
/// The pieces count as one stream, wherever they are cut, and the length of
/// the stream is part of the value.
struct ContentHash {
    state: u64,
    /// The bytes after the last whole word, `held` of them.
    tail: [u8; 8],
    held: usize,
    len: u64,
}

impl ContentHash {
    const START: u64 = 0xCBF2_9CE4_8422_2325;
    const MULTIPLIER: u64 = 0x9E37_79B9_7F4A_7C15;

    fn new() -> Self {
        Self {
            state: Self::START,
            tail: [0; 8],
            held: 0,
            len: 0,
        }
    }

    /// Mixes in a word: the multiplication carries a change upward only, so
    /// the shift brings it back down for the words after.
    fn word(&mut self, word: u64) {
        self.state = (self.state ^ word).wrapping_mul(Self::MULTIPLIER);
        self.state ^= self.state >> 29;
    }

    fn feed(&mut self, mut bytes: &[u8]) {
        self.len += bytes.len() as u64;
        if self.held > 0 {
            let take = bytes.len().min(8 - self.held);
            self.tail[self.held..self.held + take].copy_from_slice(&bytes[..take]);
            self.held += take;
            bytes = &bytes[take..];
            if self.held < 8 {
                return;
            }
            self.word(u64::from_le_bytes(self.tail));
            self.held = 0;
        }
        let (words, rest) = bytes.as_chunks::<8>();
        for word in words {
            self.word(u64::from_le_bytes(*word));
        }
        self.tail[..rest.len()].copy_from_slice(rest);
        self.held = rest.len();
    }

    fn finish(mut self) -> u64 {
        self.tail[self.held..].fill(0);
        self.word(u64::from_le_bytes(self.tail));
        self.word(self.len);
        self.state
    }
}

/// Folds a 64-bit hash into a 32-bit id: the low 24 bits mix the whole hash,
/// the high byte, 1 to 254, comes from its upper half. The id is never zero,
/// a high byte of zero is left to ids that other programs give, and one of
/// 255 to the shade, which must be above every image (`kitty::graphics::SHADE_ID`).
fn fold(hash: u64) -> u32 {
    let low = (hash ^ (hash >> 24) ^ (hash >> 48)) as u32 & 0xFF_FFFF;
    let high = 1 + ((hash >> 32) % 254) as u32;
    high << 24 | low
}

/// The terminal cells an image covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cells {
    pub columns: u16,
    pub rows: u16,
}

impl Cells {
    /// The cells `size` covers, as the terminal is told them.
    pub const fn of(size: Size) -> Self {
        Self {
            columns: size.columns,
            rows: size.rows,
        }
    }
}

/// How a terminal shows images.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    /// The terminal stores images under ids and cells point at them.
    Held,
    /// Nothing is stored: a row carries its pixels or characters.
    Inline,
}

/// How an adapter knows that a frame of an animation is on the screen, so
/// that the next may be sent: the pacing of a stream rests on it.
///
/// Kitty's adapter says [`FrameSignal::Answer`] and sixel's says
/// [`FrameSignal::CursorQuery`]. Only the query is read: after a frame with
/// rows of an animation, the writer asks for the cursor's position, and the
/// next frame waits for the answer. Kitty's terminal plays its animations
/// itself, and Ghostty's redraws keep their timer. The writer reads it from
/// [`Facts::signal`], the one way to read it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameSignal {
    /// The protocol answers: the terminal says it drew the frame (kitty's
    /// check, read by [`Held::read_answer`]).
    Answer,
    /// A query that the terminal answers after it has handled what came
    /// before it, such as a cursor position report.
    CursorQuery,
}

/// The two kinds of traffic to a terminal, which the contract tells apart so
/// that whoever sends may treat them differently.
///
/// Only the rows of an inline animation are [`Traffic::Frame`], told by
/// [`Row::traffic`]. Everything sent to a held terminal, every [`Kind`]
/// included, is a [`Traffic::Still`]: kiri never paces a held stream, and
/// the frames of a held animation go with their root.
///
/// The writer reads them: a frame that wrote rows of [`Traffic::Frame`] is
/// followed by the query of [`FrameSignal::CursorQuery`], where the adapter
/// has it, and the frames that fall due while its answer is awaited are
/// dropped for the newest (`session::animation`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Traffic {
    /// A still image, or the root of a stream: it must arrive, and in the
    /// order it was sent, or the cells show the wrong picture or none.
    Still,
    /// A frame of a stream, after its root: it may be dropped for a newer
    /// frame that is ready, as the next frame replaces it.
    Frame,
}

/// What an adapter sends by, which the encoder, the writer, the state engine
/// and the presenter read: its model, how it knows a frame is drawn, its
/// limits, and how its rows are drawn. They replace the branches that decide
/// it by the terminal's name in the code that sends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Facts {
    pub model: Model,
    /// The shortest time between two frames that the adapter shows as sent,
    /// where it has one: a frame sooner than this is for dropping.
    pub frame_gap: Option<Duration>,
    /// How an adapter knows a frame is drawn: see [`FrameSignal`].
    pub signal: FrameSignal,
    /// The most cells across and down that an image may cover; `None` for
    /// no limit of the adapter's own.
    pub max_cells: Option<u16>,
    /// The widest picture in pixels that a row can carry; `None` for no
    /// limit. Sixel has one.
    pub max_pixels_across: Option<u32>,
    /// What the adapter writes in the cells of a row.
    pub drawing: Drawing,
    /// How many rows the terminal moves the cursor down after it draws a
    /// picture one row high. A printed row makes that many rows of room
    /// below itself first, so that the cursor saved before the picture
    /// stays on its row. Zero where a picture does not move the cursor.
    pub rows_moved_by_picture: u16,
    /// Whether the terminal shows a row anew as soon as it is written, as it
    /// does a row of sixels: a changed row is then erased and written before
    /// the next, where no text of two rows lies across it.
    pub draws_by_row: bool,
    /// Whether the terminal may lose what it drew when it redraws its
    /// window, as xterm keeps only some of the sixels it drew when it gets
    /// the focus back: kiri then draws the screen anew.
    pub redraws_on_focus: bool,
    /// The most bytes of images, as [`Held::kept_bytes`] weighs them, that
    /// the terminal stores before it stops taking new ones without a word,
    /// as zellij does: the encoder's budget stays under it. `None` where
    /// the terminal makes room itself, as kitty does by letting the oldest
    /// go, or holds nothing, or where the table does not say it stops
    /// storing (a placed terminal it does not name).
    pub stores_at_most: Option<usize>,
    /// Whether the terminal lets go of the images it stores when the
    /// window or the pane is resized, as zellij does: the encoder then
    /// forgets what it sent, and the frame drawn whole after the resize
    /// sends the images again.
    pub loses_on_resize: bool,
    /// Whether erasing cells leaves the pictures under them, as zellij
    /// keeps a sixel's pixels when ECH or an erase line clears its cells.
    /// Where it does, the writer erases with spaces instead, which take
    /// the pixels away. False where the terminal's erase clears them.
    pub erase_keeps_pictures: bool,
}

/// What an adapter writes in the cells of a row, which tells the writer
/// what it may write after them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drawing {
    /// Characters in colours of the adapter's own, as kitty's placeholders
    /// are: they leave the terminal's default foreground after them.
    Characters,
    /// Characters that set both colours of each cell, as blocks do: they
    /// leave the terminal's default foreground and background after them.
    Cells,
    /// Pixels drawn over blank cells in the row's style, as a sixel or an
    /// image placed over the row is. A character written over a cell
    /// removes a sixel's pixels, so nothing is written after a row that
    /// reaches the last column of the window; it does not remove a
    /// placement, which only its delete takes away.
    Pixels,
}

/// What only sending reads of a run's profile: the sending half, made with
/// the layout half by `present::profile::profile` and given to the encoder
/// once. Nothing in it is read by layout or by loads. It carries the
/// terminal's facts that only sending needs, which the adapters read and,
/// through their facts, the session. What both sides read, such as who
/// plays an animation, is in the layout half alone
/// ([`Capabilities::playback`](crate::typeset::caps::Capabilities::playback)),
/// and the encoder reads it there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sending {
    /// Something unique to this run, mixed into every image id, where
    /// other programs share the terminal's images and may show the same
    /// image under kiri's id: under tmux, every pane of a kitty window
    /// shares them. `None` gives an image the same id on every run.
    pub image_run: Option<u64>,
    /// Where the numbers of the pieces that print mode places start. They
    /// are never deleted and an image has the same id on every run, so two
    /// runs that print one image must not both place it under the same
    /// number: the terminal layer gives each run a start of its own. 0, as
    /// in the default, makes the first number 1.
    pub print_start: u32,
    /// How hard the pixels of an image are compressed before they are
    /// sent: the level the reader asked for with `KIRI_IMAGE_COMPRESSION`,
    /// or else the default, the same for every medium.
    pub effort: Effort,
    /// Whether erasing cells leaves the pixels of a sixel under them, as
    /// zellij does: the writer erases with spaces instead.
    pub erase_keeps_sixel: bool,
    /// Whether the terminal grows a sixel to whole bands of six pixels and
    /// moves the cursor below that height, as zellij does.
    pub pads_sixel_to_bands: bool,
    /// Whether the terminal stops storing images past a limit without a
    /// word, as zellij does past about 251 MB.
    pub stops_storing_images: bool,
    /// Whether the terminal lets go of its images on a resize, as zellij
    /// does.
    pub loses_images_on_resize: bool,
}

impl Default for Sending {
    /// A terminal that plays nothing, the same ids on every run, the
    /// default effort, and none of the facts of a terminal the table names.
    fn default() -> Self {
        Self {
            image_run: None,
            print_start: 0,
            effort: Effort::DEFAULT,
            erase_keeps_sixel: false,
            pads_sixel_to_bands: false,
            stops_storing_images: false,
            loses_images_on_resize: false,
        }
    }
}

/// An inset: an image laid over some cells of the row's own, such as that of
/// a picture that plays in a part of a page, where it lies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inset {
    pub image: Identity,
    pub columns: Range<u16>,
    pub rows: Range<u16>,
}

/// One row of an image, or of one frame of an animation, to write.
pub struct Row<'a> {
    /// The image's identity. An adapter of the Held model has been given the
    /// image by [`Held::send`] under it.
    pub image: Identity,
    /// The image, as the layout places it.
    pub placement: &'a Placement,
    /// The pixels the image is scaled from.
    pub images: &'a Images,
    /// Counted from 0 at the top of the image.
    pub row: u16,
    /// The columns of the image that the row shows.
    pub columns: Range<u16>,
    /// The frame, counted from 0, of an animation that kiri plays by writing
    /// its rows again; `None` for a still image and for a stream the terminal
    /// plays itself.
    pub frame: Option<u32>,
    /// What shows through where the picture is transparent, as red, green
    /// and blue; `None` for the terminal's own.
    pub background: Option<[u8; 3]>,
    /// The hyperlinks over the cells of the row.
    pub links: &'a [RowLink],
    /// A picture that plays over the row, for a part of a page.
    pub inset: Option<&'a Inset>,
    /// Whether each cell of the row must tell its place in the image
    /// itself: on a row that a bar is drawn over, and on a printed row,
    /// which the terminal may wrap anew. An adapter that may leave it to
    /// the cell on the left, as kitty's short placeholders do, does not
    /// then.
    pub whole: bool,
    /// Whether pixels drawn over the row's cells reach the last column of
    /// the window, where the cursor stops on the last cell after them;
    /// always false for an adapter that draws characters.
    pub last: bool,
    /// The size of a cell in pixels, which each row of the image is as high
    /// as.
    pub cell: (u16, u16),
    /// The pixels of an image as it is shown, for an adapter that draws
    /// them itself: those of the row's image, or of its inset's, whichever
    /// is asked by its identity. They are made anew each time they are
    /// asked for, so an adapter asks only for an image whose pixels it has
    /// not kept. `None` where whoever writes the row has none to give.
    pub pixels: Option<&'a dyn Fn(Identity) -> io::Result<Rc<RgbaImage>>>,
}

impl Row<'_> {
    /// The kind of traffic the row is: a row of frame k of a stream that
    /// kiri plays by writing rows again is a [`Traffic::Frame`], any other
    /// row a [`Traffic::Still`]. Only inline rows can be frames.
    pub fn traffic(&self) -> Traffic {
        match self.frame {
            Some(_) => Traffic::Frame,
            None => Traffic::Still,
        }
    }
}

impl std::fmt::Debug for Row<'_> {
    /// Every field but the pixels, which are made only when asked for.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Row")
            .field("image", &self.image)
            .field("placement", &self.placement)
            .field("row", &self.row)
            .field("columns", &self.columns)
            .field("frame", &self.frame)
            .field("background", &self.background)
            .field("links", &self.links)
            .field("inset", &self.inset)
            .field("whole", &self.whole)
            .field("last", &self.last)
            .field("cell", &self.cell)
            .finish_non_exhaustive()
    }
}

/// One row of an image as it is drawn: what the adapter's cache is keyed by
/// besides the image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowPlan {
    pub row: u16,
    /// The columns of the image that the row shows.
    pub columns: Range<u16>,
    /// What shows through where the picture is transparent.
    pub background: Option<[u8; 3]>,
}

/// What an adapter needs to prepare the rows of the frames of one placement:
/// plain data, which a thread of its own can hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// The cells the image covers, which its identity is made with.
    pub cells: Cells,
    /// The run that the identity carries ([`Sending::image_run`]).
    pub run: Option<u64>,
    /// The size of a cell in pixels.
    pub cell: (u16, u16),
    /// The rows of the image as they were last written, which are those to
    /// prepare.
    pub rows: Vec<RowPlan>,
    /// How many placements of the picture are prepared at once, which share
    /// what the adapter keeps for it.
    pub share: usize,
}

impl Plan {
    /// The identity of `frame`, a frame of the image the plan is for, as the
    /// loop makes it ([`Identity::of`] with the plan's cells and run).
    pub fn identity(&self, frame: &RgbaImage) -> Identity {
        let (width, height) = frame.dimensions();
        Identity::of(frame.as_raw(), width, height, self.cells, self.run)
    }

    /// The different colours under the plan's rows, each once, in the order
    /// the rows first show them.
    pub fn backgrounds(&self) -> Vec<Option<[u8; 3]>> {
        let mut found: Vec<Option<[u8; 3]>> = Vec::new();
        for row in &self.rows {
            if !found.contains(&row.background) {
                found.push(row.background);
            }
        }
        found
    }
}

/// A piece of a row's bytes, from the cell `offset` cells from the row's
/// first: a row wider than the terminal takes is several side by side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    pub offset: u16,
    pub bytes: Vec<u8>,
}

/// A piece of a row's picture that the adapter kept back from the row's
/// cells, for the presenter to place where it knows the cell: the contract
/// of every adapter that keeps pieces back, not sixel's alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    /// The cells from the row's first that the piece starts at.
    pub offset: u16,
    /// What places the piece, the cursor at its cell.
    pub bytes: Vec<u8>,
    /// What takes the piece away again, to be written before the row it is
    /// placed on is written anew. Empty where text written over the piece
    /// removes it, as over a sixel.
    pub away: Vec<u8>,
    /// What the piece shows, where it is a crop of a held image that the
    /// presenter places itself, through [`Held::place_crop`], under a number
    /// that only the cell gives: `bytes` and `away` are then empty. `None`
    /// for a piece that comes with its bytes, as a sixel's tile does.
    pub shows: Option<Crop>,
}

/// What a piece of a held image over the cells of one row shows: which
/// image, the part of it in its pixels, how many cells across it is drawn
/// over, and the frame of an animation that kiri plays by drawing it again.
/// Two pieces that show the same are the same piece, wherever they were
/// written; one that shows another frame is another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Crop {
    pub image: Identity,
    /// The left and top edges of the part, in the image's pixels.
    pub x: u32,
    pub y: u32,
    /// How wide and how high the part is, in the image's pixels.
    pub width: u32,
    pub height: u32,
    /// The cells across the part is drawn over, one row high.
    pub columns: u16,
    /// The frame, as [`Row::frame`] has it.
    pub frame: Option<u32>,
}

/// What was prepared for one row of a frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowSlices {
    pub row: u16,
    pub columns: Range<u16>,
    pub background: Option<[u8; 3]>,
    pub pieces: Vec<Piece>,
}

/// What was prepared for the rows of one frame, by the frame's identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slices {
    pub image: Identity,
    pub made: Made,
}

/// What was made ahead of a frame. Only the adapter whose [`Prepare`] made
/// it reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Made {
    /// Sixel: the bytes of each row, as the terminal is sent them.
    Rows(Vec<RowSlices>),
    /// Block characters: the picture's cells, once for each colour under
    /// the rows it is drawn on.
    Cells(Vec<UnderCells>),
}

/// A picture's cells as they are drawn on one colour under them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnderCells {
    /// The colour under the rows, as [`RowSlices::background`] has it.
    pub background: Option<[u8; 3]>,
    pub grid: Grid,
}

impl Slices {
    /// About how many bytes it holds, which a budget weighs.
    pub fn weight(&self) -> usize {
        match &self.made {
            Made::Rows(rows) => (rows.iter())
                .flat_map(|row| &row.pieces)
                .map(|piece| piece.bytes.len() + 16)
                .sum(),
            Made::Cells(cells) => cells.iter().map(|under| under.grid.weight()).sum(),
        }
    }
}

/// What an adapter prepares a placement's frames with, off the loop: plain
/// data made from the adapter's facts and a [`Plan`], so that it can go to
/// the thread that builds the frames.
pub trait Prepare: Send + Sync + std::fmt::Debug {
    /// The slices of `frame`'s rows, or `None` when the frame is not to be
    /// prepared and no later one either: `spent` is how many bytes the
    /// frames before it came to, and the adapter keeps only so many.
    fn prepare(&self, frame: &RgbaImage, spent: usize) -> Option<Slices>;
}

/// The part of the contract every adapter implements.
///
/// Its methods are the ones both models have. Where the model matters, the
/// adapter says so in its [`Facts`] and, if it holds images, gives its
/// [`Held`] part.
pub trait Adapter {
    /// What the adapter sends by.
    fn facts(&self) -> Facts;

    /// Writes the cells of one row of an image or of one frame to `out`, as
    /// the writer lays them in the row of the screen: block characters,
    /// sixels or placeholders, with the links over them. The writer calls
    /// [`Held::send`] first, into a buffer of its own, for an image the
    /// terminal does not hold, and then this, so that what the terminal
    /// keeps comes right before the row's cells.
    fn write_row(&mut self, row: &Row<'_>, out: &mut dyn Write) -> io::Result<()>;

    /// Takes the pieces the last [`Adapter::write_row`] kept back from the
    /// row's cells, each with its offset in cells from the row's first, and
    /// leaves none. The row wrote its blank cells and not these, so that
    /// the writer can place them itself, later, at a cell it knows; it is a
    /// take after the row, as the encoder's `take_redrew` is. Empty for an
    /// adapter that keeps none back: every one but sixel's when it is built
    /// to keep them (`Sixel::new`) and the placed adapter, which keeps every
    /// image of a row back. The default keeps none.
    fn take_kept(&mut self) -> Vec<Kept> {
        Vec::new()
    }

    /// Lets go of what the adapter caches for the images that the frame just
    /// drawn did not use. A held adapter caches nothing and does nothing.
    fn release_unused(&mut self);

    /// Lets go of everything the adapter caches, as the pager quits.
    fn release_all(&mut self);

    /// The held part, for an adapter of the Held model, and `None` for any
    /// other. Whoever draws asks once and keeps the answer. It is `Some`
    /// exactly when [`Adapter::holds_images`] is true: the two must agree,
    /// or images are never sent, or sent to nothing.
    fn held(&mut self) -> Option<&mut dyn Held> {
        None
    }

    /// Whether the terminal holds the images sent to it.
    fn holds_images(&self) -> bool {
        self.facts().model == Model::Held
    }

    /// What makes a still ready to send, as [`Adapter::preparing`] makes
    /// slices: `None` for an adapter that sends a still as it is, which is
    /// the default.
    fn preparing_still(&self) -> Option<Arc<dyn PrepareStill>> {
        None
    }

    /// The preparing part: what makes the slices of the frames of one
    /// placement, as `plan` says. `None` for an adapter that has nothing to
    /// make ahead, which is the default.
    fn preparing(&self, _plan: Plan) -> Option<Arc<dyn Prepare>> {
        None
    }

    /// Takes slices a [`Prepare`] of this adapter made, to write the rows
    /// from them, and pins each frame's as [`Adapter::pin`] does when
    /// `pinned`. Nothing for an adapter that does not prepare.
    fn adopt(&mut self, _slices: Vec<Slices>, _pinned: bool) {}

    /// Keeps the slices of the frames `images`, adopted, while they are
    /// pinned, as far as the adapter has room for: the frames of an
    /// animation that plays. Counted, so that [`Adapter::unpin`] lets go of
    /// what one call pinned.
    fn pin(&mut self, _images: &[Identity]) {}

    /// Lets go of what [`Adapter::pin`] kept of the frames `images`.
    fn unpin(&mut self, _images: &[Identity]) {}
}

/// What kind of thing an image is sent as. Every kind is a
/// [`Traffic::Still`]: the frames of a held animation go with their root, and
/// kiri never paces a held stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// An image with a virtual placement over `cells`, which the cells of
    /// the rows then show.
    Image(Cells),
    /// The root of an image whose frames follow: like `Image`, but the
    /// terminal is to widen it to four bytes a pixel as it gets frames, and
    /// the first frame stays for `first_gap` before the one after it. The
    /// frames follow as `Frame`.
    Animated { cells: Cells, first_gap: Duration },
    /// The next frame of an animation, shown for `gap` before the one after
    /// it, and `last` for the last of those that follow a root: the
    /// animation is then whole. The frame is as large as the image.
    Frame { gap: Duration, last: bool },
    /// The pixels alone, to be placed by [`Held::place`].
    Bare,
}

/// What the terminal is to be sent: an image, or a frame.
#[derive(Debug)]
pub struct Outgoing<'a> {
    pub image: Identity,
    pub body: Body<'a>,
    pub kind: Kind,
    pub effort: Effort,
}

/// What an [`Outgoing`] is made of: pixels the adapter turns into what it
/// sends, or a still that a [`PrepareStill`] already did.
#[derive(Clone, Copy, Debug)]
pub enum Body<'a> {
    Pixels(&'a RgbaImage),
    /// Only a still goes as prepared: its [`Kind`] is `Image`.
    Prepared(Prepared<'a>),
}

impl Body<'_> {
    /// The size of the image in pixels.
    pub fn dimensions(&self) -> (u32, u32) {
        match self {
            Body::Pixels(pixels) => pixels.dimensions(),
            Body::Prepared(prepared) => (prepared.width, prepared.height),
        }
    }
}

/// A still as a [`PrepareStill`] made it, to be written as it is.
#[derive(Clone, Copy, Debug)]
pub struct Prepared<'a> {
    pub width: u32,
    pub height: u32,
    /// Whether the image is opaque, so that it goes without its alpha.
    pub opaque: bool,
    /// What the adapter sends of the pixels. Only the adapter that made it
    /// reads it.
    pub payload: &'a [u8],
}

/// A still made ready to send: the work of a [`PrepareStill`], which the
/// adapter that made it writes without more work.
#[derive(Debug)]
pub struct PreparedStill {
    pub width: u32,
    pub height: u32,
    /// Whether the image is opaque, scanned once, as it was made.
    pub opaque: bool,
    /// What the adapter sends of the pixels. Nobody but that adapter reads
    /// the bytes.
    pub payload: Vec<u8>,
}

impl PreparedStill {
    /// The still as the body of what is sent.
    pub fn body(&self) -> Body<'_> {
        Body::Prepared(Prepared {
            width: self.width,
            height: self.height,
            opaque: self.opaque,
            payload: &self.payload,
        })
    }
}

/// What an adapter makes a still ready to send with: plain data, so that
/// it can go to another thread.
pub trait PrepareStill: Send + Sync + std::fmt::Debug {
    /// The still `canvas` ready to send with `effort`.
    fn prepare(&self, canvas: &RgbaImage, effort: Effort) -> io::Result<PreparedStill>;
}

/// What a check found out about an image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Answer {
    pub image: Identity,
    /// Whether the terminal holds the image.
    pub held: bool,
}

/// What the terminal is told to do with the animation of an image it plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Play {
    /// Stay on the frame it is on.
    Stop,
    /// Play from the first frame, until it has played this many times in
    /// all (at least one), or without end for `None`.
    Replay(Option<NonZeroU32>),
    /// Show this frame, counting from 1, and stay on it.
    Show(u32),
}

/// An image to put at a position, over the text there, without moving the
/// cursor, as the loading bands and the help shade are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placing {
    pub image: Identity,
    /// How many pixels below the top of the cursor's cell the image starts.
    pub down: u16,
}

/// The part of the contract that only an adapter of the Held model
/// implements.
///
/// Every method writes to a terminal that stores the images it is sent, and
/// asks it about them. Whether the terminal still holds an image, which to
/// send again after a loss, and which images are near the view are the
/// encoder's ledger, not the adapter's.
pub trait Held: Adapter {
    /// Sends an image, or a frame of one. A transmission only: its cells
    /// are written by [`Adapter::write_row`], and the sending of an image
    /// the terminal lost is the same call again.
    fn send(&mut self, image: &Outgoing<'_>, out: &mut dyn Write) -> io::Result<()>;

    /// Deletes an image from the terminal, with its placements and its data.
    fn delete(&mut self, image: Identity, out: &mut dyn Write) -> io::Result<()>;

    /// Asks whether the terminal holds an image that covers `cells`; the
    /// answer comes back among the terminal's keys, for
    /// [`Held::read_answer`]. Whether a query was written: without one no
    /// answer comes.
    fn check(&mut self, image: Identity, cells: Cells, out: &mut dyn Write) -> io::Result<bool>;

    /// Reads the answer to a [`Held::check`], or `None` for bytes that are
    /// not one.
    fn read_answer(&self, bytes: &[u8]) -> Option<Answer>;

    /// A move of the cursor that changes nothing, which makes the terminal
    /// show an image that was sent under cells that are already on the
    /// screen.
    fn nudge(&mut self, out: &mut dyn Write) -> io::Result<()>;

    /// Tells the terminal what to do with the animation of an image that
    /// was sent with its frames. The caller skips it where the adapter does
    /// not play the animation itself
    /// ([`Capabilities::playback`](crate::typeset::caps::Capabilities::playback)).
    fn control(&mut self, image: Identity, play: Play, out: &mut dyn Write) -> io::Result<()>;

    /// Places an image at the cursor, over the text there. Whether the
    /// terminal is to place at all is
    /// [`Capabilities::places_bands`](crate::typeset::caps::Capabilities::places_bands)'s;
    /// an adapter that cannot has the default, the error that tells it.
    fn place(&mut self, _placing: Placing, _out: &mut dyn Write) -> io::Result<()> {
        Err(cannot_place())
    }

    /// Sends the shade: an image of black, `alpha` of 255 opaque, that
    /// [`Held::place_shade`] puts over areas of the screen to darken what a
    /// panel leaves visible. It is placed, so the default is the error of
    /// [`Held::place`].
    fn send_shade(&mut self, _alpha: u8, _effort: Effort, _out: &mut dyn Write) -> io::Result<()> {
        Err(cannot_place())
    }

    /// Places the shade, as its placement `number`, over the `columns` and
    /// `rows` from the cursor, without moving the cursor.
    fn place_shade(
        &mut self,
        _number: u32,
        _area: (usize, usize),
        _out: &mut dyn Write,
    ) -> io::Result<()> {
        Err(cannot_place())
    }

    /// Takes the shade away: its placements and its image.
    fn delete_shade(&mut self, _out: &mut dyn Write) -> io::Result<()> {
        Err(cannot_place())
    }

    /// Places what a kept piece shows at the cursor, as placement `number`
    /// of its image, under the text and the shade, without moving the
    /// cursor. The number tells the placement apart from the image's
    /// others, so that [`Held::unplace`] takes away this one alone. An
    /// adapter that keeps no such pieces has the default, the error of
    /// [`Held::place`].
    fn place_crop(&mut self, _crop: &Crop, _number: u32, _out: &mut dyn Write) -> io::Result<()> {
        Err(cannot_place())
    }

    /// Takes placement `number` of `image` away, and leaves the image and
    /// its other placements.
    fn unplace(&mut self, _image: Identity, _number: u32, _out: &mut dyn Write) -> io::Result<()> {
        Err(cannot_place())
    }

    /// Takes the images whose placements a [`Held::send`] or a
    /// [`Held::delete`] took away since this was last asked, and leaves
    /// none: the rows whose pieces show one are placed again, also those
    /// that did not send it. Empty for an adapter whose rows name their
    /// image in their cells, as kitty's placeholders do: a cell shows the
    /// image sent again by itself. The default is empty.
    fn take_unplaced(&mut self) -> Vec<Identity> {
        Vec::new()
    }

    /// How many bytes the terminal keeps of `image` once it is sent, which
    /// the encoder's budget weighs: four a pixel, unless the adapter keeps
    /// less.
    fn kept_bytes(&self, image: &Outgoing<'_>) -> usize {
        let (width, height) = image.body.dimensions();
        width as usize * height as usize * 4
    }
}

/// The error of an adapter that cannot place an image.
fn cannot_place() -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        "the adapter cannot place an image",
    )
}
