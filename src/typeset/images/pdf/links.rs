//! The links of a PDF's page, read from its annotations: the parts of the
//! page as drawn that each covers, where it goes, and the frame it asks for.
//!
//! hayro draws an annotation that carries its own look, and does nothing else
//! with links. What is no link to kiri: an annotation that is not shown, one
//! outside the page, one to a page the document does not have, and one that
//! does anything but go to a page or to an address of the web or of mail.
//! The file may be hostile, so what is read of a page has limits; past one,
//! the links not yet read are left out.

use std::time::{Duration, Instant};

use hayro::hayro_interpret::TransformExt;
use hayro::hayro_syntax::Pdf as Document;
use hayro::hayro_syntax::object::{Array, Dict, Name, Object, Rect as PdfRect};
use hayro::hayro_syntax::page::Page;
use hayro::kurbo::{Affine, Rect};

use super::destinations::{Action, Destinations, NAMES_TIME, action, resolved};
use crate::typeset::images::page_links::{LinkFrame, LinkTarget, PageLink, Piece};
use crate::typeset::images::url::scheme;

/// The most annotations of a page that are looked at, links or not.
const MOST_ANNOTATIONS: usize = 20_000;

/// The most links of a page.
const MOST_LINKS: usize = 2_000;

/// The most pieces of a link.
const MOST_PIECES: usize = 100;

/// The longest address in bytes. A link to a longer one is left out: cut,
/// it would go elsewhere.
const LONGEST_ADDRESS: usize = 2048;

/// How long the links of a page are read at most: the names of the
/// document's destinations, which the first link by a name reads, and a
/// second.
const LINKS_TIME: Duration = NAMES_TIME.saturating_add(Duration::from_secs(1));

/// How far in points a piece may reach out of its link's rectangle:
/// programs round the two apart.
const SLACK: f64 = 1.0;

/// The width in points of the line of a frame that gives none.
const LINE: f32 = 1.0;

/// The widest line of a frame in points: half an inch.
const WIDEST_LINE: f32 = 36.0;

/// The flags of an annotation that is not shown on a screen, as hayro takes
/// them: Hidden and NoView.
const NOT_SHOWN: u32 = 1 << 1 | 1 << 5;

/// The links of `page`, a page of `pdf`, in the order of the file.
/// `destinations` are the document's. hayro may panic.
pub(super) fn links(pdf: &Document, page: &Page<'_>, destinations: &Destinations) -> Vec<PageLink> {
    links_until(Instant::now() + LINKS_TIME, pdf, page, destinations)
}

/// [`links`], those read before `until`.
fn links_until(
    until: Instant,
    pdf: &Document,
    page: &Page<'_>,
    destinations: &Destinations,
) -> Vec<PageLink> {
    let Some(annotations) = page.raw().get::<Array<'_>>("Annots") else {
        return Vec::new();
    };
    let sheet = Sheet::of(page);
    annotations
        .raw_iter()
        .take(MOST_ANNOTATIONS)
        .take_while(|_| Instant::now() < until)
        .filter_map(|annotation| resolved(pdf, annotation).and_then(Object::into_dict))
        .filter_map(|annotation| link(&annotation, pdf, &sheet, destinations))
        .take(MOST_LINKS)
        .collect()
}

/// The link that `annotation` is, if it is one kiri follows.
fn link(
    annotation: &Dict<'_>,
    pdf: &Document,
    sheet: &Sheet,
    destinations: &Destinations,
) -> Option<PageLink> {
    let kind = annotation.get::<Name<'_>>("Subtype")?;
    let flags = annotation.get::<u32>("F").unwrap_or(0);
    if kind.as_ref() != b"Link" || flags & NOT_SHOWN != 0 {
        return None;
    }
    let pieces = pieces(pdf, annotation, sheet)?;
    let target = match action(annotation)? {
        Action::GoTo(destination) => LinkTarget::Page(destinations.page(pdf, &destination)?),
        Action::Address(bytes) => LinkTarget::Address(address(bytes.as_bytes())?),
    };
    Some(PageLink {
        pieces,
        target,
        frame: frame(annotation),
    })
}

/// The address in `bytes`, if it is one of the web or of mail. An address
/// goes to the terminal, so one with a control character is none, as is one
/// that is not UTF-8.
fn address(bytes: &[u8]) -> Option<String> {
    if bytes.len() > LONGEST_ADDRESS {
        return None;
    }
    let address = std::str::from_utf8(bytes).ok()?;
    let known = ["https", "http", "mailto"];
    let known = |scheme: &str| known.iter().any(|known| known.eq_ignore_ascii_case(scheme));
    let taken = scheme(address).is_some_and(known) && !address.chars().any(char::is_control);
    taken.then(|| address.to_owned())
}

/// A page as it is drawn, for the places on it.
struct Sheet {
    /// From the page's own points to points from the top left corner of the
    /// page as it is drawn, cropped and turned.
    drawn: Affine,
    shown: Rect,
}

impl Sheet {
    fn of(page: &Page<'_>) -> Sheet {
        let (width, height) = page.render_dimensions();
        Sheet {
            drawn: page.initial_transform(true).to_kurbo(),
            shown: Rect::new(0.0, 0.0, f64::from(width), f64::from(height)),
        }
    }

    /// The part of `rect`, in the page's own points, that is on the page as
    /// it is drawn; `None` when there is none.
    fn piece(&self, rect: Rect) -> Option<Piece> {
        let on_page = self.drawn.transform_rect_bbox(rect).intersect(self.shown);
        let piece = Piece {
            left: on_page.x0 as f32,
            top: on_page.y0 as f32,
            right: on_page.x1 as f32,
            bottom: on_page.y1 as f32,
        };
        (piece.left < piece.right && piece.top < piece.bottom).then_some(piece)
    }
}

/// The pieces of the link `annotation` that are on the page: its
/// `QuadPoints` when they are whole and lie in its rectangle, and otherwise
/// the rectangle. `None` when it has no rectangle or nothing is on the page.
fn pieces(pdf: &Document, annotation: &Dict<'_>, sheet: &Sheet) -> Option<Vec<Piece>> {
    let rect = annotation.get::<PdfRect>("Rect")?;
    let rect = Rect::new(rect.x0, rect.y0, rect.x1, rect.y1);
    if !rect.is_finite() {
        return None;
    }
    let quads = quads(pdf, annotation, rect).unwrap_or_else(|| vec![rect]);
    let pieces: Vec<Piece> = quads.iter().filter_map(|&quad| sheet.piece(quad)).collect();
    (!pieces.is_empty()).then_some(pieces)
}

/// The rectangles round the `QuadPoints` of `annotation`, the first
/// [`MOST_PIECES`] of them; `None` when it has none, or some are not whole,
/// have a point that is no number or lie outside `rect`.
fn quads(pdf: &Document, annotation: &Dict<'_>, rect: Rect) -> Option<Vec<Rect>> {
    let points = annotation.get::<Array<'_>>("QuadPoints")?;
    // `iter::<f32>` would end at an item that is no number, as if the points
    // ended there.
    let number = |point| Some(resolved(pdf, point)?.into_number()?.as_f32());
    let points = points.raw_iter().take(8 * MOST_PIECES).map(number);
    let points: Vec<f32> = points.collect::<Option<_>>()?;
    let room = rect.inset(SLACK);
    let quads = points.chunks(8).map(|quad| {
        let finite = quad.len() == 8 && quad.iter().all(|at| at.is_finite());
        let side = |from: usize| quad.iter().skip(from).step_by(2).copied().map(f64::from);
        let least = |from| side(from).fold(f64::INFINITY, f64::min);
        let most = |from| side(from).fold(f64::NEG_INFINITY, f64::max);
        let bounds = Rect::new(least(0), least(1), most(0), most(1));
        (finite && room.contains_rect(bounds)).then_some(bounds)
    });
    let quads: Vec<Rect> = quads.collect::<Option<_>>()?;
    (!quads.is_empty()).then_some(quads)
}

/// The frame that `annotation` asks for, if any: none when it carries its
/// own look, which hayro draws. The width is of its border style, or else
/// of its older `Border`. Dashes and an underline become a plain frame.
fn frame(annotation: &Dict<'_>) -> Option<LinkFrame> {
    let look = annotation.get::<Dict<'_>>("AP");
    if look.is_some_and(|look| look.contains_key("N")) {
        return None;
    }
    let width = match annotation.get::<Dict<'_>>("BS") {
        Some(style) => style.get::<f32>("W"),
        None => (annotation.get::<Array<'_>>("Border")).and_then(|it| it.iter::<f32>().nth(2)),
    };
    let width = width.unwrap_or(LINE).min(WIDEST_LINE);
    let colour = colour(annotation)?;
    (width > 0.0).then_some(LinkFrame { width, colour })
}

/// The colour `C` of `annotation`: black without one, and `None` when it is
/// empty, which means that nothing is drawn.
fn colour(annotation: &Dict<'_>) -> Option<[u8; 3]> {
    let Some(parts) = annotation.get::<Array<'_>>("C") else {
        return Some([0; 3]);
    };
    let parts: Vec<f32> = parts.iter::<f32>().take(5).collect();
    let rgb = match parts[..] {
        [] => return None,
        [grey] => [grey; 3],
        [red, green, blue] => [red, green, blue],
        [cyan, magenta, yellow, key] => {
            [cyan, magenta, yellow].map(|ink| (1.0 - ink.clamp(0.0, 1.0)) * (1.0 - key))
        }
        _ => [0.0; 3],
    };
    // A cast of a float to `u8` keeps to its range.
    Some(rgb.map(|part| (part * 255.0).round() as u8))
}

#[cfg(test)]
mod tests;
