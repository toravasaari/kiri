//! PDF pages: a document opened from its bytes, the size of each page, and
//! a page drawn at the width it is shown, by hayro.
//!
//! `Pdf` is a document opened from its bytes, which may be a file mapped into
//! memory, and `Pdf::size` and `Pdf::draw` give a page's size in points and
//! its pixels, as `svg.rs` does for an SVG. hayro cannot be stopped once it
//! has started, so kiri calls this only in its worker (`src/load/worker/`),
//! where the worker's limits bound what a page costs. hayro may panic on a
//! file or a page it cannot take; the worker catches that (`src/load/worker/
//! pdf.rs`), as this part is below the platform's `panics`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use hayro::hayro_interpret::font::FontQuery;
use hayro::hayro_interpret::hayro_cmap::CidFamily;
use hayro::hayro_interpret::{InterpreterSettings, TransformExt};
use hayro::hayro_syntax::page::{A4 as A4_BOX, Page};
use hayro::hayro_syntax::{LoadPdfError, PdfData};
use hayro::kurbo::Affine;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::vello_cpu::peniko::ImageAlphaType;
use hayro::vello_cpu::{Pixmap, RasterizerSettings, RenderContext, Resources, TargetInit};
use hayro::{RenderCache, RenderSettings};
use image::RgbaImage;

use super::size::drawn_height;
use crate::typeset::fonts::{FaceData, Fonts, Region};

pub(crate) use super::size::LARGEST_PAGE as LARGEST_PIXELS;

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
    /// What hayro reads a page with: where it gets the fonts the document
    /// does not carry.
    settings: InterpreterSettings,
}

impl Pdf {
    /// The document in `data`, or why it cannot be opened: "the PDF is
    /// encrypted" when it needs a password, "the PDF is damaged" when it is
    /// not a PDF that can be read. hayro may panic.
    /// A font that the document does not carry may be taken from `fonts`.
    pub(crate) fn open(data: impl Into<PdfData>, fonts: Arc<Fonts>) -> Result<Pdf, String> {
        let data = data.into();
        match hayro::hayro_syntax::Pdf::new(data) {
            Ok(pdf) => Ok(Pdf {
                pdf,
                settings: settings(fonts),
            }),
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
    /// ([`Pdf::size`]) or a side longer than [`LARGEST_PIXELS`]. hayro may
    /// panic. There must be such a page.
    pub(crate) fn draw(&self, index: usize, width: u32) -> Result<RgbaImage, String> {
        let page = &self.pdf.pages()[index];
        let (points_wide, points_tall) = page_size(page, index)?;
        // The size as the box that shows the page reads it, in hundredths of
        // a point, so that the picture is as tall as the box. hayro's sides
        // are at least a point, so none rounds to zero.
        let height = drawn_height(points_wide, points_tall, width);
        if width > LARGEST_PIXELS || height > LARGEST_PIXELS {
            return Err(format!(
                "page {} would be {width} × {height} pixels, more than {LARGEST_PIXELS} on a side",
                index + 1
            ));
        }
        drawn(page, width, height, &self.settings)
    }
}

/// hayro's own settings, but that a Chinese, Japanese or Korean font the
/// document does not carry is taken from `fonts`. The face is chosen when a
/// region is first asked for and kept, since hayro asks again on every page.
/// When no face fits, hayro gets the Latin font it would get without this:
/// when it is given no font, hayro draws a string of ASCII bytes in
/// Helvetica, which makes wrong letters of a 7-bit Japanese encoding.
fn settings(fonts: Arc<Fonts>) -> InterpreterSettings {
    let mut settings = InterpreterSettings::default();
    let latin = Arc::clone(&settings.font_resolver);
    let chosen: Mutex<HashMap<Region, Option<FaceData>>> = Mutex::default();
    settings.font_resolver = Arc::new(move |query| {
        region(query)
            .and_then(|region| {
                let mut chosen = chosen.lock().unwrap_or_else(|held| held.into_inner());
                let face = chosen.entry(region);
                face.or_insert_with(|| fonts.covering(region)).clone()
            })
            .or_else(|| latin(query))
    });
    settings
}

/// The region of the font `query` asks for, if it is of one.
fn region(query: &FontQuery) -> Option<Region> {
    let FontQuery::Fallback(font) = query else {
        return None;
    };
    match font.character_collection.as_ref()?.family {
        CidFamily::AdobeJapan1 => Some(Region::Japan),
        CidFamily::AdobeGB1 => Some(Region::SimplifiedChinese),
        CidFamily::AdobeCNS1 => Some(Region::TraditionalChinese),
        CidFamily::AdobeKorea1 => Some(Region::Korea),
        _ => None,
    }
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
/// [`LARGEST_PIXELS`] for it not to panic.
fn drawn(
    page: &Page<'_>,
    width: u32,
    height: u32,
    settings: &InterpreterSettings,
) -> Result<RgbaImage, String> {
    let side = |pixels: u32| u16::try_from(pixels).map_err(|_| format!("{pixels} pixels"));
    let (wide, tall) = (side(width)?, side(height)?);
    let pixels = {
        let (points_wide, points_tall) = page.render_dimensions();
        let scale = Affine::scale_non_uniform(
            f64::from(width) / f64::from(points_wide),
            f64::from(height) / f64::from(points_tall),
        );
        let transform = scale * page.initial_transform(true).to_kurbo();
        let mut context = RenderContext::new(wide, tall);
        let cache = RenderCache::new();
        hayro::render_into(
            page,
            &cache,
            settings,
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
    };
    RgbaImage::from_raw(width, height, pixels)
        .ok_or_else(|| "hayro drew a page of another size".into())
}

#[cfg(test)]
mod tests;
