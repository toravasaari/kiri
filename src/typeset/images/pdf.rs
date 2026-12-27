//! PDF pages: a document opened from its bytes, the size of each page, and
//! a page drawn at the width it is shown, by hayro.
//!
//! `Pdf` is a document opened from its bytes, which may be a file mapped into
//! memory, and `Pdf::size` and `Pdf::draw` give a page's size in points and
//! its pixels, as `svg.rs` does for an SVG. `Pdf::links` gives the links of a
//! page (`pdf/links.rs`), with the pages they go to (`pdf/destinations.rs`),
//! and `Pdf::outline` its bookmarks (`pdf/outline.rs`).
//! hayro cannot be stopped once it
//! has started, so kiri calls this only in its worker (`src/load/worker/`),
//! where the worker's limits bound what a page costs. hayro may panic on a
//! file or a page it cannot take; the worker catches that (`src/load/worker/
//! pdf.rs`), as this part is below the platform's `panics`.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use hayro::hayro_interpret::font::{FontData, FontQuery, Glyph, GlyphRun};
use hayro::hayro_interpret::hayro_cmap::{BfString, CidFamily};
use hayro::hayro_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps,
    InterpreterCache, InterpreterSettings, SoftMask, TransformExt, interpret_page,
};
use hayro::hayro_syntax::page::{A4 as A4_BOX, Page};
use hayro::hayro_syntax::{LoadPdfError, PdfData};
use hayro::kurbo::{Affine, BezPath, Rect};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::vello_cpu::peniko::ImageAlphaType;
use hayro::vello_cpu::{Pixmap, RasterizerSettings, RenderContext, Resources, TargetInit};
use hayro::{RenderCache, RenderSettings};
use image::RgbaImage;
use skrifa::Font;

use super::bookmarks::Bookmarks;
use super::page_links::PageLink;
use super::page_text::{MOST_CHARS, PageText};
use super::size::drawn_height;
use crate::base::lock::lock;
use crate::typeset::fonts::{FaceData, Fonts, Region};

mod destinations;
mod links;
mod outline;
mod page_text;
mod text;

use destinations::Destinations;
use outline::Walk;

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
    /// What `settings` had no font for since a page was last drawn.
    missed: Missed,
    /// Where its links and its outline go, read once for the document.
    destinations: Destinations,
    /// How far its outline has been read.
    walk: Walk,
}

/// A Latin font that stands in for one of `region`.
struct StandIn {
    data: FontData,
    /// `data` read for its charmap; none when it does not read.
    latin: Option<Font>,
    region: Region,
}

/// The fonts of a region that no font of the system was found for, each as
/// the bytes of the Latin font hayro got in its place, which tell its glyphs
/// from those of any other font, one of the same name too.
type Missed = Arc<Mutex<Vec<StandIn>>>;

impl Pdf {
    /// The document in `data`, or why it cannot be opened: "the PDF is
    /// encrypted" when it needs a password, "the PDF is damaged" when it is
    /// not a PDF that can be read. hayro may panic.
    /// A font that the document does not carry may be taken from `fonts`.
    pub(crate) fn open(data: impl Into<PdfData>, fonts: Arc<Fonts>) -> Result<Pdf, String> {
        let data = data.into();
        match hayro::hayro_syntax::Pdf::new(data) {
            Ok(pdf) => {
                let missed = Missed::default();
                let settings = settings(fonts, Arc::clone(&missed));
                Ok(Pdf {
                    pdf,
                    settings,
                    missed,
                    destinations: Destinations::default(),
                    walk: Walk::default(),
                })
            }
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
    /// paper, as tall as its size gives; or why it cannot be drawn: its box
    /// ([`Pdf::size`]) or a side longer than [`LARGEST_PIXELS`]. hayro may
    /// panic. There must be such a page.
    pub(crate) fn draw(&self, index: usize, width: u32) -> Result<RgbaImage, String> {
        let page = &self.pdf.pages()[index];
        let (points_wide, points_tall) = page_size(page, index)?;
        // The size as the box that shows the page reads it, in hundredths of
        // a point, so that the picture is as tall as the box less the strip under
        // it. hayro's sides
        // are at least a point, so none rounds to zero.
        let height = drawn_height(points_wide, points_tall, width);
        if width > LARGEST_PIXELS || height > LARGEST_PIXELS {
            return Err(format!(
                "page {} would be {width} × {height} pixels, more than {LARGEST_PIXELS} on a side",
                index + 1
            ));
        }
        lock(&self.missed).clear();
        drawn(page, width, height, &self.settings)
    }

    /// The regions whose text is left out of page `index`, which must be the
    /// one [`Pdf::draw`] drew last. hayro may panic.
    pub(crate) fn left_out(&self, index: usize) -> BTreeSet<Region> {
        // Few documents miss a font, so only their pages are read twice. The
        // lock is let go of first: the reading takes it again.
        let none_missed = lock(&self.missed).is_empty();
        match none_missed {
            true => BTreeSet::new(),
            false => shown_of_missed(&self.pdf.pages()[index], &self.settings, &self.missed),
        }
    }

    /// The links of page `index`, the first being 0: where each is on the
    /// page as [`Pdf::draw`] draws it, and where it goes. There may be
    /// fewer than the page has, when it has more than kiri reads. hayro may
    /// panic. There must be such a page.
    pub(crate) fn links(&self, index: usize) -> Vec<PageLink> {
        links::links(&self.pdf, &self.pdf.pages()[index], &self.destinations)
    }

    /// The text of page `index`, the first being 0, with where on the page
    /// as [`Pdf::draw`] draws it each character is. A page whose box
    /// [`Pdf::size`] refuses has none. There must be such a page. hayro may
    /// panic.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "the worker is to send it to the pager")
    )]
    pub(crate) fn text(&self, index: usize) -> PageText {
        let page = &self.pdf.pages()[index];
        match page_size(page, index) {
            Ok(_) => page_text::read(page, &self.settings, MOST_CHARS),
            Err(_) => PageText::default(),
        }
    }

    /// Reads entries of the outline into `read`, from the one numbered
    /// `from`, the first being 0, for `most` or a little longer: an entry
    /// begun is read to its end, and the first that goes to a page by a name
    /// reads the names of the document. Reading on from where the last
    /// slice ended costs nothing more. hayro may panic; `read` then has the
    /// entries before that.
    pub(crate) fn outline(&mut self, from: usize, most: Duration, read: &mut Bookmarks) {
        let until = Instant::now() + most;
        let walk = &mut self.walk;
        walk.read(&self.pdf, &self.destinations, from, until, read);
    }
}

/// hayro's own settings, but that a Chinese, Japanese or Korean font the
/// document does not carry is taken from `fonts`. The face is chosen when a
/// region is first asked for and kept, since hayro asks again on every page.
/// When no face fits, hayro gets the Latin font it would get without this:
/// when it is given no font, hayro draws a string of ASCII bytes in
/// Helvetica, which makes wrong letters of a 7-bit Japanese encoding. That
/// Latin font is noted in `missed`.
fn settings(fonts: Arc<Fonts>, missed: Missed) -> InterpreterSettings {
    let mut settings = InterpreterSettings::default();
    let latin = Arc::clone(&settings.font_resolver);
    let chosen: Mutex<HashMap<Region, Option<FaceData>>> = Mutex::default();
    settings.font_resolver = Arc::new(move |query| {
        let Some(region) = region(query) else {
            return latin(query);
        };
        let face = lock(&chosen)
            .entry(region)
            .or_insert_with(|| fonts.covering(region))
            .clone();
        face.or_else(|| {
            let substitute = latin(query)?;
            lock(&missed).push(StandIn {
                data: Arc::clone(&substitute.0),
                latin: Font::new(Arc::clone(&substitute.0), substitute.1),
                region,
            });
            Some(substitute)
        })
    });
    settings
}

/// The regions whose text `page` shows in a font noted in `missed`, read once
/// more without drawing it. A font is asked for where a page selects it, so
/// one that was missed may show nothing, or only the invisible text of a
/// scanned page.
fn shown_of_missed(
    page: &Page<'_>,
    settings: &InterpreterSettings,
    missed: &Missed,
) -> BTreeSet<Region> {
    let mut look = Look {
        missed,
        seen: BTreeSet::new(),
    };
    walk(page, settings, &mut look);
    look.seen
}

/// Gives `page` to `device` as it is drawn, in points from the top left corner
/// of the page as it is shown, without drawing it.
fn walk<'a>(page: &Page<'a>, settings: &InterpreterSettings, device: &mut impl Device<'a>) {
    let (width, height) = page.render_dimensions();
    let cache = InterpreterCache::new();
    let mut context = Context::new(
        page.initial_transform(true).to_kurbo(),
        Rect::new(0.0, 0.0, f64::from(width), f64::from(height)),
        &cache,
        page.xref(),
        settings.clone(),
    );
    interpret_page(page, &mut context, device);
}

/// A device that draws nothing and notes the regions of the glyphs that are
/// left out. It misses the text inside a tiling pattern or a soft mask, and
/// notes text outside the visible part of the page too.
struct Look<'m> {
    missed: &'m Missed,
    seen: BTreeSet<Region>,
}

impl<'a> Device<'a> for Look<'_> {
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, _: DrawProps<'a>, mode: &DrawMode) {
        if matches!(mode, DrawMode::Invisible) {
            return;
        }
        for glyph in run.glyphs() {
            let Glyph::Outline(glyph) = &**glyph else {
                continue;
            };
            let Some(font) = glyph.font_data() else {
                continue;
            };
            let missed = lock(self.missed);
            let of = missed
                .iter()
                .find(|stand_in| Arc::ptr_eq(&stand_in.data, &font.data));
            if let Some(stand_in) = of
                && needs_its_font(
                    glyph.as_unicode(),
                    glyph.glyph_id().to_u32(),
                    stand_in.latin.as_ref(),
                )
            {
                self.seen.insert(stand_in.region);
            }
        }
    }

    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(
        &mut self,
        _: f32,
        _: Option<SoftMask<'a>>,
        _: BlendMode,
        _: bool,
        _: bool,
    ) {
    }
    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

/// Whether text is left out for a glyph of the character `unicode`, which
/// hayro drew as glyph `drawn` of the stand-in `latin`. A visible glyph of a
/// missing font is told unless what hayro drew is the stand-in's own glyph for
/// that character. White space is not told, whatever was drawn for it; a glyph
/// whose character is unknown is. That the stand-in has the character is not
/// enough: hayro looks for a glyph by one name, and where the font has it under
/// another, draws what the code happens to number, `!` for `·`.
///
/// A `ToUnicode` string of several characters is told unless it is all white
/// space. hayro does not draw it by its characters, so it is not known to be
/// drawn right: a ligature such as "fi" is told whatever glyph was drawn.
/// A stand-in whose charmap does not read has no glyph of its own for any
/// character.
fn needs_its_font(unicode: Option<BfString>, drawn: u32, latin: Option<&Font>) -> bool {
    match unicode {
        None => true,
        Some(BfString::Char(c)) => {
            let own = latin.and_then(|font| font.charmap().map_unicode(c));
            !c.is_whitespace() && own.is_none_or(|own| own.to_u32() != drawn)
        }
        Some(BfString::String(text)) => !text.chars().all(char::is_whitespace),
    }
}

/// The region of the font `query` asks for, if it is of one. A font whose
/// collection is `Identity` does not tell its region, and hayro takes one with
/// "Arial", "Helvetica", "Courier" or "Times" in its name, such as Arial
/// Unicode MS, for that Latin font: the text of both is drawn wrong or left
/// out, with no note.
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
