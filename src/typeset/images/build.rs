//! Pictures laid on the canvas of their cells, and the frames of an animated
//! picture built off the loop.
//!
//! The building is a pure function over owned inputs, so that a thread of its
//! own can run it. The inputs are copied out of what the pager holds (the page
//! of reading mode holds `Rc`s that cannot leave the loop), and the result is
//! the pictures of the frames, ready to be sent to the terminal.
//!
//! The job is `FramesJob` and the function `build`. The inputs are a picture's
//! frames, the cells of the part it lies on drawn without it, and the sizes;
//! the result is the frames as the images that the terminal is sent. A still
//! raster picture prepared ahead of its showing is a `StillJob`, laid on its
//! canvas as the loop lays it; `load/stills.rs` runs it on the CPU lane.

use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};

use image::RgbaImage;

use crate::typeset::caps::Effort;
use crate::typeset::images::animation::{Animation, FRAME_BUDGET};
use crate::typeset::images::decode::pixel_bytes;
use crate::typeset::images::size::{LinkFrameBox, Size};
use crate::typeset::reading::animated::rectangle;

/// What frames or a still are made from, as [`FramesJob::signature`] and
/// [`StillJob::signature`] tell it: the inputs hashed, and the picture by
/// identity. The picture is kept as a `Weak`, which holds its allocation and
/// not its pixels: an address that another picture takes once this one is
/// freed is not mistaken for it.
#[derive(Debug, Clone)]
pub struct Signature {
    hash: u64,
    picture: Made,
}

/// The picture a [`Signature`] is of.
#[derive(Debug, Clone)]
enum Made {
    Animation(Weak<Animation>),
    Raster(Weak<RgbaImage>),
}

impl Signature {
    /// The signature of nothing: for a build whose frames are handed over
    /// whole and are never added to, so that nothing compares it.
    pub fn unsigned() -> Self {
        Signature {
            hash: 0,
            picture: Made::Animation(Weak::new()),
        }
    }
}

impl PartialEq for Signature {
    fn eq(&self, other: &Self) -> bool {
        let same = match (&self.picture, &other.picture) {
            (Made::Animation(one), Made::Animation(other)) => Weak::ptr_eq(one, other),
            (Made::Raster(one), Made::Raster(other)) => Weak::ptr_eq(one, other),
            _ => false,
        };
        self.hash == other.hash && same
    }
}

/// What a picture's frames are made from.
#[derive(Debug, Clone)]
pub enum FramesJob {
    /// A picture shown as an image of its own: each frame laid on a
    /// transparent canvas, and the frame round the cells when it is
    /// selected.
    Image {
        animation: Arc<Animation>,
        /// The first frame to build; those before it are already held
        /// (see [`FramesJob::signature`]).
        from: usize,
        /// The canvas, in pixels: the cells the picture covers.
        canvas: (u32, u32),
        /// The picture's place on it, and its size.
        at: (i64, i64),
        size: (u32, u32),
        /// The colour, the rows and the height of a cell of the frame that
        /// marks the selected picture.
        selected: Option<([u8; 3], Range<u16>, u16)>,
    },
    /// A picture in a part of a page of reading mode: each frame laid on
    /// the cells of the part it lies on, drawn without it, for its inset.
    Part {
        animation: Arc<Animation>,
        /// The first frame to build, as for `Image`.
        from: usize,
        /// The cells of the part the picture lies on, as they are with the
        /// picture left out: the page under it, and the other pictures in
        /// their states.
        base: RgbaImage,
        at: (i64, i64),
        size: (u32, u32),
        /// The colour and the thickness of the rectangle round the picture
        /// when it is selected.
        outline: Option<([u8; 3], u32)>,
    },
}

impl FramesJob {
    fn animation(&self) -> &Animation {
        self.animation_arc()
    }

    /// The first frame to build.
    pub fn from(&self) -> usize {
        match self {
            FramesJob::Image { from, .. } | FramesJob::Part { from, .. } => *from,
        }
    }

    /// This job, starting at frame `first`.
    pub fn starting_at(mut self, first: usize) -> Self {
        match &mut self {
            FramesJob::Image { from, .. } | FramesJob::Part { from, .. } => *from = first,
        }
        self
    }

    /// What the frames are made from: two jobs with equal signatures make
    /// the same frames, so frames built for one are those of the other, and
    /// a replay builds only the frames it lacks. The frame a job starts at
    /// is not part of it.
    pub fn signature(&self) -> Signature {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        match self {
            FramesJob::Image {
                canvas,
                at,
                size,
                selected,
                ..
            } => (0u8, canvas, at, size, selected).hash(&mut hasher),
            FramesJob::Part {
                base,
                at,
                size,
                outline,
                ..
            } => {
                (1u8, base.dimensions(), at, size, outline).hash(&mut hasher);
                base.as_raw().hash(&mut hasher);
            }
        }
        Signature {
            hash: hasher.finish(),
            picture: Made::Animation(Arc::downgrade(self.animation_arc())),
        }
    }

    fn animation_arc(&self) -> &Arc<Animation> {
        match self {
            FramesJob::Image { animation, .. } | FramesJob::Part { animation, .. } => animation,
        }
    }

    /// The bytes one frame takes.
    fn frame_bytes(&self) -> u64 {
        let (width, height) = match self {
            FramesJob::Image { canvas, .. } => *canvas,
            FramesJob::Part { base, .. } => base.dimensions(),
        };
        pixel_bytes((width, height))
    }

    /// The bytes all the frames take.
    fn bytes(&self) -> u64 {
        self.animation().frames.len() as u64 * self.frame_bytes()
    }
}

/// What a still is made from off the loop: a raster picture laid on the
/// transparent canvas of the cells it covers, with the frame round them when
/// it is selected, as the loop lays it (`still` of the encoder). It holds the
/// picture's pixels only while the job lives.
#[derive(Debug, Clone)]
pub struct StillJob {
    pub picture: Arc<RgbaImage>,
    /// The picture's shown size and the cells it covers, and its place on
    /// their canvas in pixels.
    pub size: Size,
    pub at: (i64, i64),
    /// The frames of the links on the picture of a page of a PDF.
    pub links: Arc<[LinkFrameBox]>,
    /// The colour and the rows of the frame that marks the selected
    /// picture.
    pub selected: Option<([u8; 3], Range<u16>)>,
    /// The size of a cell in pixels, which the frame's thickness follows;
    /// the canvas is `size` times `cell`.
    pub cell: (u16, u16),
    /// The run its id carries, as the encoder's `Sending::image_run`, and
    /// how hard it is compressed.
    pub run: Option<u64>,
    pub effort: Effort,
}

impl StillJob {
    /// What the still is made from: two jobs with equal signatures make the
    /// same still, so one made for the first is the second's.
    pub fn signature(&self) -> Signature {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        let StillJob {
            size,
            at,
            links,
            selected,
            cell,
            run,
            effort,
            ..
        } = self;
        (2u8, size, at, links, selected, cell, run, effort).hash(&mut hasher);
        Signature {
            hash: hasher.finish(),
            picture: Made::Raster(Arc::downgrade(&self.picture)),
        }
    }
}

/// The bytes of frames a piece of a build makes at most, unless one frame
/// takes more: about as much as a thread should hold on to before another
/// build may have it.
const PIECE_BYTES: u64 = 8 << 20;

/// The frames of a picture, built a piece of frames at a time, so that
/// the thread that builds them can give way between two pieces. Each piece
/// gives the frames it made.
#[derive(Debug)]
pub struct Build {
    job: FramesJob,
    /// The number of the next frame to build.
    next: usize,
    /// How many frames a piece makes.
    per_piece: usize,
}

/// What a piece of a [`Build`] came to.
#[derive(Debug)]
pub enum Piece {
    /// Frames are left to build; these are the ones this piece made, each
    /// drawn as the image the terminal is sent.
    More(Vec<RgbaImage>),
    /// The last piece is done: the frames it made, which may be none when
    /// the job started at the end.
    Done(Vec<RgbaImage>),
    /// The stop flag was set before the frames were done.
    Stopped,
}

impl Build {
    /// A build of the frames of `job`, from the frame it starts at; `None`
    /// when they would take more than the budget.
    pub fn new(job: FramesJob) -> Option<Build> {
        if job.bytes() > FRAME_BUDGET {
            return None;
        }
        let per_piece = (PIECE_BYTES / job.frame_bytes().max(1)).max(1);
        Some(Build {
            next: job.from().min(job.animation().frames.len()),
            per_piece: usize::try_from(per_piece).unwrap_or(usize::MAX),
            job,
        })
    }

    /// Builds the next piece of frames, unless `stop` is set before a
    /// frame of it.
    pub fn piece(&mut self, stop: &AtomicBool) -> Piece {
        let total = self.job.animation().frames.len();
        let mut made = Vec::new();
        for _ in 0..self.per_piece {
            if self.next == total {
                break;
            }
            if stop.load(Ordering::SeqCst) {
                return Piece::Stopped;
            }
            made.push(frame(&self.job, self.next));
            self.next += 1;
        }
        match self.next == total {
            true => Piece::Done(made),
            false => Piece::More(made),
        }
    }
}

/// The frames of `job` from the one it starts at, each drawn as the image
/// the terminal is sent, in one go: for the tests that need them at once,
/// as the lane builds them a piece at a time. `None` when they would take more than the budget, or
/// when `stop` was set before they were done.
#[cfg(test)]
pub fn build(job: &FramesJob, stop: &AtomicBool) -> Option<Vec<RgbaImage>> {
    let mut build = Build::new(job.clone())?;
    let mut frames = Vec::new();
    loop {
        match build.piece(stop) {
            Piece::More(made) => frames.extend(made),
            Piece::Done(made) => {
                frames.extend(made);
                return Some(frames);
            }
            Piece::Stopped => return None,
        }
    }
}

/// A transparent canvas of `canvas` pixels with `shown`, a picture at its
/// shown size, laid on it at `at`.
pub fn on_canvas(shown: &RgbaImage, canvas: (u32, u32), at: (i64, i64)) -> RgbaImage {
    let mut pixels = RgbaImage::new(canvas.0, canvas.1);
    kiri_tr_image_utils::replace(&mut pixels, shown, at.0, at.1);
    pixels
}

/// Frame `index` of `job`.
pub(crate) fn frame(job: &FramesJob, index: usize) -> RgbaImage {
    match job {
        FramesJob::Image {
            animation,
            canvas,
            at,
            size,
            selected,
            ..
        } => {
            let shown = animation.render(index, size.0, size.1);
            let mut pixels = on_canvas(&shown, *canvas, *at);
            if let Some((rgb, rows, cell)) = selected {
                framed(&mut pixels, *cell, (*rgb, rows.clone()));
            }
            pixels
        }
        FramesJob::Part {
            animation,
            base,
            at,
            size,
            outline,
            ..
        } => {
            let mut pixels = base.clone();
            let shown = animation.render(index, size.0, size.1);
            kiri_tr_image_utils::overlay(&mut pixels, &shown, at.0, at.1);
            if let Some((rgb, line)) = outline {
                rectangle(&mut pixels, (at.0, at.1, size.0, size.1), *rgb, *line);
            }
            pixels
        }
    }
}

/// The width in pixels of a frame's line on cells `cell_height` pixels high:
/// a twentieth of the height, and at least a pixel.
pub fn line_width(cell_height: u16) -> u32 {
    ((u32::from(cell_height) + 10) / 20).max(1)
}

/// A frame of `rgb` along the edge of the cells of the canvas `pixels` in
/// `rows`, as wide as [`line_width`]: the cells that a marked image is on,
/// outlined.
pub fn framed(pixels: &mut RgbaImage, cell_height: u16, (rgb, rows): ([u8; 3], Range<u16>)) {
    let line = line_width(cell_height);
    let (width, height) = pixels.dimensions();
    let top = u32::from(rows.start) * u32::from(cell_height);
    let bottom = (u32::from(rows.end) * u32::from(cell_height)).min(height);
    for (x, y, pixel) in pixels.enumerate_pixels_mut() {
        if y < top || y >= bottom {
            continue;
        }
        if x < line || y < top + line || x + line >= width || y + line >= bottom {
            *pixel = image::Rgba([rgb[0], rgb[1], rgb[2], 255]);
        }
    }
}

/// Draws `frames`, those of the links of a PDF's page, on the canvas
/// `pixels` of its picture.
pub fn frame_links(pixels: &mut RgbaImage, frames: &[LinkFrameBox]) {
    for frame in frames {
        let at = (i64::from(frame.at.0), i64::from(frame.at.1));
        let bounds = (at.0, at.1, frame.size.0, frame.size.1);
        rectangle(pixels, bounds, frame.colour, frame.line);
    }
}

#[cfg(test)]
mod tests;
