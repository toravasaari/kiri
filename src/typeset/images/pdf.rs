//! PDF pages: a document opened from its bytes, the size of each page, and
//! a page drawn at the width it is shown, by hayro.
//!
//! `Pdf` is a document opened from its bytes, which may be a file mapped into
//! memory, and `Pdf::size` and `Pdf::draw` give a page's size in points and
//! its pixels, as `svg.rs` does for an SVG. hayro cannot be stopped once it
//! has started, so kiri calls this only in its worker (`src/load/worker/`),
//! where the worker's limits bound what a page costs. A panic in hayro is
//! caught here and is an error, as an encrypted or a damaged file is.

use std::any::Any;

use hayro::hayro_interpret::{InterpreterSettings, TransformExt};
use hayro::hayro_syntax::page::{A4 as A4_BOX, Page};
use hayro::hayro_syntax::{LoadPdfError, PdfData};
use hayro::kurbo::Affine;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::vello_cpu::peniko::ImageAlphaType;
use hayro::vello_cpu::{Pixmap, RasterizerSettings, RenderContext, Resources, TargetInit};
use hayro::{RenderCache, RenderSettings};
use image::RgbaImage;

/// The widest and the tallest page drawn, in pixels: hayro draws into a
/// canvas whose sides fit in 16 bits, and one row or column more than this
/// panics in `vello_common`. A taller page is the pager's to cut.
pub(crate) const LARGEST_PIXELS: u32 = 65532;

/// The longest side of a page in points that is taken as a page: about
/// 350 metres. A box larger than this, or one that is not a number, is
/// absurd.
const LARGEST_POINTS: f64 = 1_000_000.0;

/// The shortest side of a page in points that is not empty, as hayro takes
/// it.
const SHORTEST_POINTS: f64 = 1.0 / 4096.0;

/// The size of a page in points that hayro gives a page whose box is
/// empty: A4.
pub(crate) const A4: (f32, f32) = (A4_BOX.width() as f32, A4_BOX.height() as f32);

/// A PDF document, opened.
pub(crate) struct Pdf {
    pdf: hayro::hayro_syntax::Pdf,
}

impl Pdf {
    /// The document in `data`, or why it cannot be opened: "the PDF is
    /// encrypted" when it needs a password, "the PDF is damaged" when it is
    /// not a PDF that can be read.
    pub(crate) fn open(data: impl Into<PdfData>) -> Result<Pdf, String> {
        let data = data.into();
        let opened = caught(|| hayro::hayro_syntax::Pdf::new(data))?;
        match opened {
            Ok(pdf) => Ok(Pdf { pdf }),
            Err(LoadPdfError::Decryption(_)) => Err("the PDF is encrypted".into()),
            Err(LoadPdfError::Invalid) => Err("the PDF is damaged".into()),
        }
    }

    /// How many pages it has.
    pub(crate) fn count(&self) -> usize {
        self.pdf.pages().len()
    }

    /// The width and the height of page `index`, the first being 0, in
    /// points, as it is shown: the part of its media box that its crop box
    /// keeps, turned by its rotation. A page whose box is empty or absurd is
    /// an error. There must be such a page.
    pub(crate) fn size(&self, index: usize) -> Result<(f32, f32), String> {
        page_size(&self.pdf.pages()[index], index)
    }

    /// Page `index`, the first being 0, drawn `width` pixels wide on white
    /// paper, as tall as its size gives, or why it cannot be drawn: its box
    /// ([`Pdf::size`]), a side longer than [`LARGEST_PIXELS`], or a panic in
    /// hayro. There must be such a page.
    pub(crate) fn draw(&self, index: usize, width: u32) -> Result<RgbaImage, String> {
        let page = &self.pdf.pages()[index];
        let (points_wide, points_tall) = page_size(page, index)?;
        let height = fitted_height(points_wide, points_tall, width);
        if width > LARGEST_PIXELS || height > LARGEST_PIXELS {
            return Err(format!(
                "page {} would be {width} × {height} pixels, more than {LARGEST_PIXELS} on a side",
                index + 1
            ));
        }
        drawn(page, width, height)
    }
}

/// The height in whole pixels of a page `points_wide` by `points_tall`
/// drawn `width` pixels wide, at least 1.
pub(crate) fn fitted_height(points_wide: f32, points_tall: f32, width: u32) -> u32 {
    let height = f64::from(points_tall) * f64::from(width) / f64::from(points_wide);
    // `as` saturates a height past `u32::MAX`, which is refused all the same.
    (height.round() as u32).max(1)
}

/// The size of `page`, the page `index`, as [`Pdf::size`] says.
fn page_size(page: &Page<'_>, index: usize) -> Result<(f32, f32), String> {
    let shown = page.intersected_crop_box();
    let side = |length: f64| match length {
        length if length.is_nan() || length > LARGEST_POINTS => Err("absurd"),
        length if length < SHORTEST_POINTS => Err("empty"),
        _ => Ok(()),
    };
    match side(shown.width()).and(side(shown.height())) {
        Ok(()) => Ok(page.render_dimensions()),
        Err(what) => Err(format!("page {} has an {what} box", index + 1)),
    }
}

/// `page` drawn `width` by `height` pixels, each no more than
/// [`LARGEST_PIXELS`] for it not to panic; a panic in hayro is an error.
fn drawn(page: &Page<'_>, width: u32, height: u32) -> Result<RgbaImage, String> {
    let side = |pixels: u32| u16::try_from(pixels).map_err(|_| format!("{pixels} pixels"));
    let (wide, tall) = (side(width)?, side(height)?);
    let pixels = caught(|| {
        let (points_wide, points_tall) = page.render_dimensions();
        let scale = Affine::scale_non_uniform(
            f64::from(width) / f64::from(points_wide),
            f64::from(height) / f64::from(points_tall),
        );
        let transform = scale * page.initial_transform(true).to_kurbo();
        let mut context = RenderContext::new(wide, tall);
        let cache = RenderCache::new();
        let settings = InterpreterSettings::default();
        hayro::render_into(
            page,
            &cache,
            &settings,
            &RenderSettings::default(),
            &mut context,
            transform,
        );
        context.flush();
        let mut pixmap = Pixmap::new(wide, tall);
        let paper = RasterizerSettings {
            target_init: TargetInit::Clear(WHITE),
            ..Default::default()
        };
        context.render_with(&mut pixmap, &mut Resources::default(), paper);
        pixmap.take_rgba8(ImageAlphaType::Alpha)
    })?;
    RgbaImage::from_raw(width, height, pixels)
        .ok_or_else(|| "hayro drew a page of another size".into())
}

/// What `work` gives, or the message of a panic in it as an error.
fn caught<T>(work: impl FnOnce() -> T) -> Result<T, String> {
    crate::panics::catch(work).map_err(|panic| format!("hayro failed: {}", message(&*panic)))
}

/// The message a panic was raised with.
fn message(panic: &(dyn Any + Send)) -> &str {
    match (panic.downcast_ref::<&str>(), panic.downcast_ref::<String>()) {
        (Some(text), _) => text,
        (_, Some(text)) => text,
        _ => "a panic",
    }
}

#[cfg(test)]
mod tests;
