//! How large an image is shown, in pixels and in terminal cells.
//!
//! Images follow the browser: their natural size in CSS pixels, never
//! enlarged, and shrunk to the text width when they are wider. A terminal
//! does not say how its pixels compare to a browser's, so kiri takes one
//! text row, about 20 CSS pixels in a browser's default 16-pixel font, as
//! the measure: one CSS pixel is a twentieth of the cell height. Images then
//! keep the size they have next to the text in a browser, whatever the
//! display's scaling.
//!
//! A document can ask for another size, as HTML's `width` and `height` do.
//! A browser then shows that size, enlarged if need be, and kiri does too;
//! the text width still bounds it.

use std::ops::Range;
use std::sync::Arc;

use crate::typeset::caps::Capabilities;
use crate::typeset::color::Color;
use crate::typeset::images::page_links::MOST_PIECES;
use crate::typeset::images::{ImageKey, PlacedKey, Source};
use crate::typeset::model::Length;
use crate::typeset::reading::{DEFAULT_ZOOM, zoom_step};

/// The cell size assumed when the terminal does not report one.
pub const DEFAULT_CELL: (u16, u16) = (10, 20);

/// CSS pixels in one text row.
const CSS_PIXELS_PER_ROW: f64 = 20.0;

/// How many terminal pixels one CSS pixel is on a terminal whose cells are
/// `cell` pixels: a twentieth of the cell height.
pub fn css_pixel(cell: (u16, u16)) -> f64 {
    f64::from(cell.1) / CSS_PIXELS_PER_ROW
}

/// The size of one cell in pixels, width and height.
pub fn cell_size(caps: &Capabilities) -> (u16, u16) {
    caps.cell_pixels
        .filter(|&(width, height)| width > 0 && height > 0)
        .unwrap_or(DEFAULT_CELL)
}

/// The most pixels, wide and high, an image can be shown at: as many
/// cells as one image can cover each way.
pub fn largest(caps: &Capabilities) -> (u32, u32) {
    let (width, height) = cell_size(caps);
    let cells = u32::from(caps.max_image_cells());
    (cells * u32::from(width), cells * u32::from(height))
}

/// The size an image is shown at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Size {
    /// The image itself in terminal pixels.
    pub width: u32,
    pub height: u32,
    /// The cells it covers. The image fills them from the top left corner,
    /// and less than one cell is left over to the right and below.
    pub columns: u16,
    pub rows: u16,
}

/// The size a document asks an image to be shown at. `None` leaves a side
/// to the image's natural size and shape. A percentage width is of the
/// room the image has, as a browser takes it of the block around the
/// image: in a list or quote, the width beside the bullet or bar, and at
/// most the image cell limit.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Wanted {
    pub width: Option<Length>,
    pub height: Option<Length>,
}

/// What the pixels of an image's natural size are on the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    /// CSS pixels, as in a browser: a twentieth of the cell height each.
    Css,
    /// One image pixel per terminal pixel, as `kitten icat` shows images.
    Pixel,
}

/// The size of an image of `natural` CSS pixels, or of the size `wanted`
/// for it, in cells of `cell` pixels, at most `max_columns` wide and
/// `max_rows` high. `None` for an image without pixels or when there is no
/// room at all.
pub fn size(
    natural: (u32, u32),
    wanted: Wanted,
    cell: (u16, u16),
    max_columns: u16,
    max_rows: u16,
) -> Option<Size> {
    if max_columns == 0 || max_rows == 0 || cell.0 == 0 || cell.1 == 0 {
        return None;
    }
    let max_width = f64::from(max_columns) * f64::from(cell.0);
    let shown = wanted_size(natural, wanted, css_pixel(cell), max_width)?;
    shrink_to(shown, cell, max_columns, max_rows)
}

/// The size in whole pixels of an image of `natural` CSS pixels, or of the
/// size `wanted` for it, as `size` gives it, but in a room `max_width` and
/// `max_height` pixels large, which need not be whole cells. A CSS pixel is
/// `css` terminal pixels. A percentage width is of `max_width`.
pub fn pixel_size(
    natural: (u32, u32),
    wanted: Wanted,
    css: f64,
    (max_width, max_height): (f64, f64),
) -> Option<(u32, u32)> {
    if max_width < 1.0 || max_height < 1.0 || css.is_nan() || css <= 0.0 {
        return None;
    }
    let (mut width, mut height) = wanted_size(natural, wanted, css, max_width)?;
    if width > max_width {
        height *= max_width / width;
        width = max_width;
    }
    if height > max_height {
        width *= max_height / height;
        height = max_height;
    }
    Some((
        (width.round() as u32).max(1),
        (height.round() as u32).max(1),
    ))
}

/// The size in terminal pixels that `wanted` gives an image of `natural`
/// CSS pixels, before it is shrunk to the room; `None` for an image
/// without pixels. A CSS pixel is `css` terminal pixels. A percentage width
/// is of `max_width`.
pub(crate) fn wanted_size(
    natural: (u32, u32),
    wanted: Wanted,
    css: f64,
    max_width: f64,
) -> Option<(f64, f64)> {
    if natural.0 == 0 || natural.1 == 0 {
        return None;
    }
    let pixels = |length| match length {
        Length::Pixels(pixels) => f64::from(pixels) * css,
        Length::Percent(percent) => max_width * f64::from(percent) / 100.0,
    };
    let (natural_width, natural_height) = (f64::from(natural.0) * css, f64::from(natural.1) * css);
    let width = wanted.width.map(pixels);
    // A browser ignores a percentage height in running text: it would be
    // of a height nothing sets.
    let height = match wanted.height {
        Some(Length::Percent(_)) => None,
        height => height.map(pixels),
    };
    Some(match (width, height) {
        (Some(width), Some(height)) => (width, height),
        (Some(width), None) => (width, width * natural_height / natural_width),
        (None, Some(height)) => (height * natural_width / natural_height, height),
        (None, None) => (natural_width, natural_height),
    })
}

/// `size`, for an image whose natural size is in `unit`.
pub fn size_in(
    natural: (u32, u32),
    unit: Unit,
    cell: (u16, u16),
    max_columns: u16,
    max_rows: u16,
) -> Option<Size> {
    if natural.0 == 0 || natural.1 == 0 {
        return None;
    }
    let scale = match unit {
        Unit::Css => css_pixel(cell),
        Unit::Pixel => 1.0,
    };
    let shown = (f64::from(natural.0) * scale, f64::from(natural.1) * scale);
    shrink_to(shown, cell, max_columns, max_rows)
}

/// An image of `shown` terminal pixels, shrunk to the room there is,
/// keeping its shape.
fn shrink_to(shown: (f64, f64), cell: (u16, u16), max_columns: u16, max_rows: u16) -> Option<Size> {
    if max_columns == 0 || max_rows == 0 || cell.0 == 0 || cell.1 == 0 {
        return None;
    }
    let (cell_width, cell_height) = (f64::from(cell.0), f64::from(cell.1));
    let (mut width, mut height) = shown;
    let max_width = f64::from(max_columns) * cell_width;
    if width > max_width {
        height *= max_width / width;
        width = max_width;
    }
    let max_height = f64::from(max_rows) * cell_height;
    if height > max_height {
        width *= max_height / height;
        height = max_height;
    }
    let width = (width.round() as u32).max(1);
    let height = (height.round() as u32).max(1);
    Some(Size {
        width,
        height,
        columns: width.div_ceil(u32::from(cell.0)) as u16,
        rows: height.div_ceil(u32::from(cell.1)) as u16,
    })
}

/// The size `image` is shown at on its own, as an image file is: as
/// large as fits the window and no larger than its natural size, a raster
/// image one pixel per terminal pixel and others in CSS pixels. `reserved`
/// rows of the window are left to others, such as the shell's prompt
/// below the image. `None` when there is no room at all.
pub fn on_its_own(image: &Source, caps: &Capabilities, reserved: u16) -> Option<Size> {
    on_its_own_at(image.size(), image.unit(), caps, reserved)
}

/// [`on_its_own`] for an image of which only the `natural` size, in `unit`,
/// is known, as the header of a file tells it.
pub fn on_its_own_at(
    natural: (u32, u32),
    unit: Unit,
    caps: &Capabilities,
    reserved: u16,
) -> Option<Size> {
    let max_cells = caps.max_image_cells();
    let max_rows = caps.height.map_or(max_cells, |rows| {
        rows.saturating_sub(reserved).max(1).min(max_cells)
    });
    size_in(
        natural,
        unit,
        cell_size(caps),
        caps.width.min(max_cells),
        max_rows,
    )
}

/// The most pixels a PDF page is drawn on a side: hayro draws into a canvas
/// whose sides fit in 16 bits, and one row or column more than this panics
/// in `vello_common`.
pub(crate) const LARGEST_PAGE: u32 = 65532;

/// CSS pixels in a point of a PDF page: 96 of them in an inch, which is 72
/// points.
const CSS_PIXELS_PER_POINT: f64 = 96.0 / 72.0;

/// The width in terminal pixels of a page `wide` points wide at its natural
/// size, the zoom's 100 %, in cells of `cell` pixels.
fn natural_width(wide: f64, cell: (u16, u16)) -> f64 {
    wide * CSS_PIXELS_PER_POINT * css_pixel(cell)
}

/// The width in terminal pixels of a page `wide` points wide at the zoom of
/// `room`, before the room holds it.
fn zoomed_width(wide: f64, room: PageRoom) -> f64 {
    natural_width(wide, room.cell) * f64::from(room.zoom) / 100.0
}

/// The room a PDF page is shown in: the window's width, the rows an image
/// may cover, the size of a cell and the zoom. The keys of the pages follow
/// it, as those of headings follow the cell.
///
/// A run makes it in one place, [`Inputs::page_room`](crate::typeset::inputs::Inputs::page_room).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PageRoom {
    /// The size of one cell in pixels.
    pub cell: (u16, u16),
    /// The columns the window gives a page, at most as many as one image
    /// can cover.
    pub columns: u16,
    /// The most rows an image can cover.
    pub rows: u16,
    /// The run's zoom in whole percent.
    pub zoom: u16,
}

impl PageRoom {
    /// The room a terminal with `caps` gives a page.
    pub fn of(caps: &Capabilities) -> Self {
        let rows = caps.max_image_cells();
        PageRoom {
            cell: cell_size(caps),
            columns: caps.width.min(rows),
            rows,
            zoom: DEFAULT_ZOOM,
        }
    }
}

impl Default for PageRoom {
    /// The room of an 80-column window of the default cells.
    fn default() -> Self {
        PageRoom {
            cell: DEFAULT_CELL,
            columns: 80,
            rows: crate::typeset::caps::MAX_CELLS,
            zoom: DEFAULT_ZOOM,
        }
    }
}

/// How a PDF page is shown and drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageFit {
    /// The picture's size, which the worker draws (`drawn_height`), so that
    /// the terminal has nothing to scale. Its rows also cover the strip under
    /// the picture, which stays clear.
    pub size: Size,
}

/// The height in whole pixels of a page of `points` (width and height, as
/// [`rounded_points`](crate::typeset::model::rounded_points) gives them) drawn
/// `width` pixels wide, at least 1. The box of a page and the worker that
/// draws it both ask this, with the same points.
pub(crate) fn fitted_height((wide, tall): (f64, f64), width: u32) -> u32 {
    let height = tall * f64::from(width) / wide;
    // `as` saturates a height past `u32::MAX`, which is refused all the same.
    (height.round() as u32).max(1)
}

/// The height in pixels of the thin strip under a PDF page's picture, in
/// cells `cell_height` pixels high: the cells under the picture keep it
/// transparent, so that two pages never touch. A tenth of the cell height,
/// rounded, at least one pixel and less than a cell.
pub(crate) fn page_strip(cell_height: u32) -> u32 {
    ((cell_height + 5) / 10)
        .max(1)
        .min(cell_height.saturating_sub(1))
}

/// The height in pixels of a page of `wide` by `tall` points, hayro's sides as
/// it reports them, that the worker draws `width` pixels wide: [`fitted_height`]
/// of the sides rounded as a page's box reads them. The one call that the
/// worker's drawing and the tests of the box's agreement with it share.
#[cfg(any(feature = "pdf", test))]
pub(crate) fn drawn_height(wide: f32, tall: f32, width: u32) -> u32 {
    fitted_height(crate::typeset::model::rounded_points(wide, tall), width)
}

/// How a page of `points` (width and height, in points, whole hundredths as
/// a [`PdfPage`](crate::typeset::model::PdfPage) keeps them) is shown and
/// drawn in `room`: at its natural size at the room's zoom, so that A4 at
/// 100 % is 794 CSS pixels wide, and shrunk, keeping its shape, to the
/// window's width, to the rows an image may cover and to [`LARGEST_PAGE`]
/// pixels. `None` when there is no room at all or the page has no size.
///
/// The picture's height is [`fitted_height`] of its width, which is the width
/// the page is drawn at. The rows of the box cover the picture and the strip
/// under it ([`page_strip`]). A page that the rows or the cap hold back has the
/// widest width whose picture and strip fit, so that the box is the widest that
/// fits. Only a page so tall that not even one pixel of width fits keeps the
/// capped height, and is scaled.
pub fn page_fit(points: (f64, f64), room: PageRoom) -> Option<PageFit> {
    let (cell_width, cell_height) = (f64::from(room.cell.0), f64::from(room.cell.1));
    let (wide, tall) = points;
    // `!(x > 0.0)` is also true for a NaN.
    if room.columns == 0 || room.rows == 0 || cell_width < 1.0 || cell_height < 1.0 {
        return None;
    }
    if !(wide > 0.0 && tall > 0.0 && wide.is_finite() && tall.is_finite()) {
        return None;
    }
    let largest = f64::from(LARGEST_PAGE);
    let window = (f64::from(room.columns) * cell_width).min(largest);
    let zoomed = zoomed_width(wide, room);
    // The widest the page is drawn, in whole pixels.
    let max_width = window.min(zoomed).round().max(1.0);
    // The picture is capped to the rows less the strip under it, so that the box,
    // picture and strip together, takes no more rows than the room.
    let strip = page_strip(u32::from(room.cell.1));
    let max_height = (f64::from(room.rows) * cell_height).min(largest) - f64::from(strip);
    let mut width = max_width as u32;
    let mut height = fitted_height(points, width);
    if f64::from(height) > max_height {
        // The width that makes the page as tall as the cap, rounded down: its
        // height, rounded, is at most the cap, so it fits.
        width = ((max_height * wide / tall).floor() as u32).max(1);
        height = fitted_height(points, width);
        // The rounding of the height may also leave room for one more pixel of
        // width: the box is the widest that fits.
        while f64::from(width) < max_width
            && f64::from(fitted_height(points, width + 1)) <= max_height
        {
            width += 1;
            height = fitted_height(points, width);
        }
        if f64::from(height) > max_height {
            // Even one pixel wide is too tall: the box keeps the cap, and the
            // picture is scaled to it.
            height = max_height as u32;
        }
    }
    // The rows cover the picture and the strip under it; the picture is
    // `height` pixels high, so the cells beyond it stay clear.
    let size = Size {
        width,
        height,
        columns: width.div_ceil(u32::from(room.cell.0)) as u16,
        rows: (height + strip).div_ceil(u32::from(room.cell.1)) as u16,
    };
    Some(PageFit { size })
}

/// The zoom in whole percent at which a page of `points` is as large as a
/// window of `rows` rows shows it: as high as the rows, or as wide as the
/// window where the width stops it first. Rounded down, so that the page
/// fits, and at least 1. `None` when there is no room or the page has no size.
pub fn page_filling_zoom(points: (f64, f64), room: PageRoom, rows: usize) -> Option<u16> {
    let rows = u16::try_from(rows).unwrap_or(u16::MAX);
    let filled = PageRoom {
        zoom: u16::MAX,
        rows: room.rows.min(rows),
        ..room
    };
    let width = page_fit(points, filled)?.size.width;
    let percent = f64::from(width) / natural_width(points.0, room.cell) * 100.0;
    // `as` saturates.
    Some((percent.floor() as u16).max(1))
}

/// How large a page is shown, as the status line says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageZoom {
    /// The percent of its natural size.
    pub percent: u16,
    /// Whether the window, or another limit of its size, keeps it below the
    /// zoom.
    pub held: bool,
}

/// How large a page of `points` is shown in `room`.
pub fn page_zoom(points: (f64, f64), room: PageRoom) -> PageZoom {
    let natural = natural_width(points.0, room.cell);
    let zoomed = zoomed_width(points.0, room).round();
    match page_fit(points, room) {
        Some(fit) if f64::from(fit.size.width) < zoomed => PageZoom {
            percent: (f64::from(fit.size.width) / natural * 100.0).round() as u16,
            held: true,
        },
        _ => PageZoom {
            percent: room.zoom,
            held: false,
        },
    }
}

/// The zoom that `z` (`larger`) or `Z` moves the zoom of `room` to, seen on
/// a page of `points`: every press is one the reader sees, or changes
/// nothing. Larger, it is the next step, and stays where the page is held
/// below the zoom already. Smaller, it is the first step that makes the page
/// narrower, and stays where none does.
pub fn page_zoom_step(points: (f64, f64), room: PageRoom, larger: bool) -> u16 {
    if larger {
        return match page_zoom(points, room).held {
            true => room.zoom,
            false => zoom_step(room.zoom, true),
        };
    }
    let width = |zoom| page_fit(points, PageRoom { zoom, ..room }).map(|fit| fit.size.width);
    let shown = width(room.zoom);
    std::iter::successors(Some(room.zoom), |&zoom| {
        Some(zoom_step(zoom, false)).filter(|&next| next < zoom)
    })
    .find(|&zoom| width(zoom) < shown)
    .unwrap_or(room.zoom)
}

/// The rows a page of `points` takes in `room`, one when it has no size or
/// there is no room: the rows of [`page_fit`]'s box.
pub fn page_rows(points: (f64, f64), room: PageRoom) -> usize {
    page_fit(points, room).map_or(1, |fit| usize::from(fit.size.rows).max(1))
}

/// How an image or formula in a line is drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fit {
    /// Pixels of the whole image, transparent rows included.
    pub width: u32,
    pub height: u32,
    /// Its opaque rows at that size.
    pub opaque: Range<u32>,
    pub columns: u16,
    /// 1 in a row, 2 for a formula that makes its line two rows high, and
    /// for a tall image as many as reach from its top to the bottom of the
    /// text's cell.
    pub rows: u16,
    /// Pixels from the image's top to its baseline.
    pub baseline: u32,
}

/// Where the text's baseline is in a cell `ch` pixels high.
pub fn baseline_in(ch: u32) -> u32 {
    (f64::from(ch) * 0.8).round() as u32
}

/// The image of `natural` pixels, `opaque` fractions of whose height are
/// not transparent, scaled by `scale`.
fn scaled(natural: (u32, u32), opaque: &Range<f64>, scale: f64) -> (u32, u32, Range<u32>) {
    let width = ((f64::from(natural.0) * scale).round() as u32).max(1);
    let height = ((f64::from(natural.1) * scale).round() as u32).max(1);
    let edge = |fraction: f64| ((fraction * f64::from(height)).round() as u32).min(height);
    let (top, bottom) = (edge(opaque.start), edge(opaque.end));
    (width, height, top..bottom.max(top + 1).min(height).max(top))
}

/// The trimmed height of an image of `natural` pixels at full size.
fn trimmed(natural: (u32, u32), opaque: &Range<f64>) -> u32 {
    let rows = scaled(natural, opaque, 1.0).2;
    (rows.end - rows.start).max(1)
}

/// The image drawn at the largest scale at which its trimmed height is at
/// most `target`, so that rounding never makes it a pixel taller. Ends at the
/// latest when the scale reaches zero, which draws one pixel.
fn within_height(natural: (u32, u32), opaque: &Range<f64>, target: u32) -> (u32, u32, Range<u32>) {
    let target = target.max(1);
    let mut scale = f64::from(target) / f64::from(trimmed(natural, opaque));
    loop {
        let drawn = scaled(natural, opaque, scale);
        if drawn.2.end - drawn.2.start <= target || scale <= 0.0 {
            return drawn;
        }
        scale -= 0.25 / f64::from(natural.1.max(1));
    }
}

/// The image shrunk to the room `max_width` pixels wide, if it is wider.
fn within_width(natural: (u32, u32), max_width: u32) -> (u32, u32) {
    if natural.0 <= max_width {
        return natural;
    }
    let scale = f64::from(max_width) / f64::from(natural.0);
    let height = (f64::from(natural.1) * scale).round() as u32;
    (max_width, height.max(1))
}

fn columns_of(width: u32, cw: u16) -> u16 {
    width
        .div_ceil(u32::from(cw.max(1)))
        .min(u32::from(u16::MAX)) as u16
}

/// Fits an image of `natural` device pixels into a line. `opaque` is its
/// opaque rows as fractions of its height; `room` the cell, or
/// `(cw, ch * scale)` in a heading; `grow` whether the line may grow, which
/// it may not in a heading, where the image is shrunk into one row.
///
/// Rules, with `h` the trimmed height and `w` the width: an image higher
/// than three rows is tall and keeps its size, up to `max_cells` rows; one
/// that is a badge (`h` at most a row and `w` over twice `h`) or at most
/// 0.9 rows high is kept; any other is shrunk to between 0.9 and 0.75
/// rows, to the height that leaves the fewest pixels unused in its last
/// cell.
pub fn fit_image(
    natural: (u32, u32),
    opaque: Range<f64>,
    room: (u16, u16),
    max_columns: u16,
    max_cells: u16,
    grow: bool,
) -> Fit {
    let (cw, ch) = (u32::from(room.0.max(1)), u32::from(room.1.max(1)));
    let natural = within_width(natural, u32::from(max_columns.max(1)) * cw);
    let h = trimmed(natural, &opaque);
    let baseline_row = baseline_in(ch);
    let fit = |(width, height, rows): (u32, u32, Range<u32>), cells: u16| Fit {
        width,
        height,
        columns: columns_of(width, room.0),
        baseline: rows.end,
        opaque: rows,
        rows: cells,
    };
    if !grow {
        // One row, whatever the image is: shrunk to it when it is higher.
        if h > ch {
            return fit(within_height(natural, &opaque, ch), 1);
        }
    } else if h > 3 * ch {
        // A tall image: as many rows as it needs, at most `max_cells`.
        let most = (u32::from(max_cells.max(1)) - 1) * ch + baseline_row;
        let drawn = if h > most {
            within_height(natural, &opaque, most)
        } else {
            scaled(natural, &opaque, 1.0)
        };
        let shown = drawn.2.end - drawn.2.start;
        let rows = shown.saturating_sub(baseline_row).div_ceil(ch) + 1;
        return fit(drawn, rows as u16);
    }
    let band = ch - (f64::from(ch) * 0.1).round() as u32;
    let width = natural.0;
    if (h <= ch && width > 2 * h) || h <= band {
        return fit(scaled(natural, &opaque, 1.0), 1);
    }
    // Shrunk: the height from `band` down to three quarters of a row whose
    // width leaves the fewest pixels unused in its last cell; the larger
    // height wins a tie.
    let lowest = (f64::from(ch) * 0.75).round() as u32;
    let mut best: Option<(u32, u32)> = None;
    for t in (lowest..=band).rev() {
        let wide = (f64::from(width) * f64::from(t) / f64::from(h)).round() as u32;
        let unused = wide.div_ceil(cw) * cw - wide;
        if best.is_none_or(|(least, _)| unused < least) {
            best = Some((unused, t));
        }
    }
    let t = best.map_or(band, |(_, t)| t);
    fit(within_height(natural, &opaque, t), 1)
}

/// Fits a formula of `natural` device pixels, drawn in text style, into a
/// line; `depth` is the fraction of its untrimmed height below its
/// baseline, `opaque` as for `fit_image`.
///
/// One that is at most a row high is kept; one that would fit a row by
/// shrinking to 0.85 of its size at the least is drawn smaller; any other
/// makes its line two rows high, at its size, or shrunk to two rows when it
/// is higher. Where the line may not grow, it is shrunk to one row.
pub fn fit_formula(
    natural: (u32, u32),
    opaque: Range<f64>,
    depth: f64,
    room: (u16, u16),
    max_columns: u16,
    grow: bool,
) -> Fit {
    let (cw, ch) = (u32::from(room.0.max(1)), u32::from(room.1.max(1)));
    let natural = within_width(natural, u32::from(max_columns.max(1)) * cw);
    let h = trimmed(natural, &opaque);
    let (drawn, rows) = if h <= ch {
        (scaled(natural, &opaque, 1.0), 1)
    } else if !grow || f64::from(ch) / f64::from(h) >= 0.85 {
        (within_height(natural, &opaque, ch), 1)
    } else if h <= 2 * ch {
        (scaled(natural, &opaque, 1.0), 2)
    } else {
        (within_height(natural, &opaque, 2 * ch), 2)
    };
    let (width, height, rows_of_ink) = drawn;
    let below = (depth.clamp(0.0, 1.0) * f64::from(height)).round() as u32;
    Fit {
        width,
        height,
        columns: columns_of(width, room.0),
        baseline: height - below.min(height),
        opaque: rows_of_ink,
        rows,
    }
}

/// An image shown as a block: which one, and at what size.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Placement {
    /// Which image: an image in `Images`, or a part of a page of reading
    /// mode.
    pub key: PlacedKey,
    pub size: Size,
    /// The image itself, or what stands in for it while it loads.
    pub shows: Shows,
    /// Where the image lies on its canvas of cells, in pixels from the
    /// canvas's top left corner: `(0, 0)` for a block, which fills its
    /// cells from there. An image in a line lies elsewhere in its cells;
    /// a negative offset cuts off the rows above or the columns left of it.
    pub at: (i32, i32),
    /// The frame a marked image in a line has.
    pub frame: Option<Frame>,
    /// The frames of the links on the picture of a page of a PDF.
    pub link_frames: Arc<[LinkFrameBox]>,
    /// Which of the places that show an animation this is, counting from 0;
    /// 0 for a still picture.
    pub copy: u16,
}

/// A frame round a link on the picture of a page of a PDF, in pixels of the
/// placement's canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LinkFrameBox {
    /// Its top left corner.
    pub at: (u32, u32),
    pub size: (u32, u32),
    /// The width of its line, drawn inside it.
    pub line: u32,
    /// Red, green and blue.
    pub colour: [u8; 3],
}

/// Where a link is on the picture of a page of a PDF, for the box round it
/// when it is selected.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LinkPlace {
    /// Its pieces in pixels of the placement's canvas: the top left corner and
    /// the size of each.
    pub pieces: Vec<((u32, u32), (u32, u32))>,
}

/// The boxes over a band of a few rows of the picture of a page of a PDF: those
/// of the matches of a search and of the selected link. The cells they touch
/// are drawn as an image of their own, with the boxes on them, in the place of
/// the page's.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PageBoxes {
    /// Which band of the page it is, from 0 at the top: its boxes take the
    /// place of those it had before.
    pub band: u16,
    /// The columns and rows of the picture that the image covers.
    pub columns: Range<u16>,
    pub rows: Range<u16>,
    /// The boxes, each drawn over those before it. One that goes on over the
    /// edge of the band is among those of the next one too.
    pub boxes: Vec<PageBox>,
}

/// One of [`PageBoxes`], in pixels of the placement's canvas.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PageBox {
    /// The top left corner of what it is round.
    pub at: (u32, u32),
    pub size: (u32, u32),
    /// Red, green and blue.
    pub colour: [u8; 3],
    pub kind: BoxKind,
}

/// What a [`PageBox`] is of, by which it is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BoxKind {
    /// A match of a search.
    Match,
    /// The match the reader is at.
    Current,
    /// The selected link.
    Link,
}

impl LinkPlace {
    /// Takes in `other`, the place of a link that is one stop with this one.
    /// A piece at the place of another is left out, and so are those past
    /// [`MOST_PIECES`]: each is drawn over the page.
    pub fn join(&mut self, other: &LinkPlace) {
        for piece in &other.pieces {
            if self.pieces.len() < MOST_PIECES && !self.pieces.contains(piece) {
                self.pieces.push(*piece);
            }
        }
    }
}

/// A frame along the edge of the cells of some rows of an image's canvas.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Frame {
    pub color: Color,
    /// The rows of the canvas it goes round, of the cells that the
    /// image itself is on.
    pub rows: Range<u16>,
    /// The animated picture the frame is for, when the image is a part of
    /// a page that holds several: the frame goes round that one.
    pub picture: Option<ImageKey>,
}

impl Placement {
    /// The placement of an image shown as a block, at the corner of its
    /// cells.
    pub fn block(key: impl Into<PlacedKey>, size: Size, shows: Shows) -> Self {
        Placement {
            key: key.into(),
            size,
            shows,
            at: (0, 0),
            frame: None,
            link_frames: Arc::default(),
            copy: 0,
        }
    }

    /// The picture this shows: the key that its animation goes by, which is
    /// the image's own but at a later place of one the document shows more
    /// than once. `None` for a part of a page of reading mode.
    pub fn picture(&self) -> Option<ImageKey> {
        self.key.image().map(|key| key.copy(self.copy))
    }
}

/// What a placement shows of its image.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Shows {
    /// The image.
    #[default]
    Image,
    /// Its placeholder while it loads: the old image dimmed.
    Placeholder,
}

#[cfg(test)]
mod props;

#[cfg(test)]
mod tests;
