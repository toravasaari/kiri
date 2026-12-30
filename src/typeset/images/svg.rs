//! SVG images: parsing, and drawing at the size they are shown. The fonts
//! for their text are handed in, as `typeset::fonts::Fonts`.
//!
//! `Svg` is an SVG image parsed and drawn at the size it is shown, and
//! `decode_svg` and `looks_like_svg` read its bytes. Its text is drawn in the
//! fonts handed in, as `src/typeset/fonts.rs` has them.

use std::fmt;
use std::io;
use std::sync::{Arc, OnceLock};

use image::RgbaImage;
use resvg::tiny_skia;
use resvg::usvg;

use crate::typeset::fonts::Fonts;
use crate::typeset::images::ImageError;
use crate::typeset::images::decode::measure_raster;
use crate::typeset::images::url::read_at_most;

/// A parsed SVG document.
#[derive(Clone)]
pub struct Svg {
    tree: Arc<usvg::Tree>,
    /// The file it was parsed from, which tells two SVGs apart.
    bytes: Arc<[u8]>,
    /// The part of the drawing that is shown, in its CSS pixels: from its
    /// top left corner to its size, unless it was grown.
    view: tiny_skia::Rect,
    /// The colour of a panel under the whole image, if it lies on one.
    panel: Option<[u8; 3]>,
    /// The natural size in whole CSS pixels.
    pub(crate) size: (u32, u32),
}

impl Svg {
    fn new(tree: usvg::Tree, bytes: &[u8]) -> Self {
        let size = tree.size();
        let view = tiny_skia::Rect::from_xywh(0.0, 0.0, size.width(), size.height())
            .expect("an SVG's size is positive");
        Self {
            tree: Arc::new(tree),
            bytes: bytes.into(),
            view,
            panel: None,
            size: (0, 0),
        }
        .showing(view)
    }

    /// This SVG showing `view` of its drawing.
    fn showing(self, view: tiny_skia::Rect) -> Self {
        let natural = |length: f32| (length.round() as u32).max(1);
        Self {
            view,
            size: (natural(view.width()), natural(view.height())),
            ..self
        }
    }

    /// This SVG grown to show all of its text, also where the text reaches
    /// past its edges. A renderer that measures text with metrics of its
    /// own may place it there, when the fonts it is drawn with are wider.
    pub(crate) fn grown_to_text(self) -> Self {
        let mut view = self.view;
        each_text_bounds(self.tree.root(), &mut |bounds| {
            view = tiny_skia::Rect::from_ltrb(
                view.left().min(bounds.left()),
                view.top().min(bounds.top()),
                view.right().max(bounds.right()),
                view.bottom().max(bounds.bottom()),
            )
            .unwrap_or(view);
        });
        self.showing(view)
    }

    /// The left and right edges of all of its text on the canvas, in CSS
    /// pixels; `None` when it draws no text, as when no font has it.
    pub(crate) fn text_edges(&self) -> Option<(f32, f32)> {
        let mut edges: Option<(f32, f32)> = None;
        each_text_bounds(self.tree.root(), &mut |bounds| {
            let (left, right) = edges.unwrap_or((bounds.left(), bounds.right()));
            edges = Some((left.min(bounds.left()), right.max(bounds.right())));
        });
        edges
    }

    /// This SVG on a panel of `colour`, `padding` CSS pixels wider than
    /// what it shows on each side.
    pub(crate) fn on_panel(self, colour: [u8; 3], padding: f32) -> Self {
        let view = self.view;
        let view = tiny_skia::Rect::from_ltrb(
            view.left() - padding,
            view.top() - padding,
            view.right() + padding,
            view.bottom() + padding,
        )
        .unwrap_or(view);
        Self {
            panel: Some(colour),
            ..self.showing(view)
        }
    }

    /// The bytes of the file it was parsed from.
    pub(crate) fn file_bytes(&self) -> u64 {
        self.bytes.len() as u64
    }

    /// Feeds what the image is, to a hash.
    pub(crate) fn fingerprint(&self, hasher: &mut impl std::hash::Hasher) {
        use std::hash::Hash;
        self.bytes.hash(hasher);
        let view = self.view;
        for edge in [view.left(), view.top(), view.right(), view.bottom()] {
            edge.to_bits().hash(hasher);
        }
        self.panel.hash(hasher);
    }

    pub(crate) fn render(&self, width: u32, height: u32) -> RgbaImage {
        let image = RgbaImage::new(width, height);
        let Some(mut pixmap) = tiny_skia::Pixmap::new(width, height) else {
            // Too large for the renderer; left transparent.
            return image;
        };
        if let Some([red, green, blue]) = self.panel {
            pixmap.fill(tiny_skia::Color::from_rgba8(red, green, blue, 255));
        }
        let view = self.view;
        let transform = tiny_skia::Transform::from_scale(
            width as f32 / view.width(),
            height as f32 / view.height(),
        )
        .pre_translate(-view.left(), -view.top());
        resvg::render(&self.tree, transform, &mut pixmap.as_mut());
        // The renderer works in premultiplied alpha, the terminal does not.
        let mut bytes = pixmap.take();
        kiri_tr_image_utils::demultiply_in_place(&mut bytes);
        RgbaImage::from_raw(width, height, bytes).expect("as many pixels as the pixmap has")
    }
}

impl PartialEq for Svg {
    fn eq(&self, other: &Self) -> bool {
        self.bytes == other.bytes && self.view == other.view && self.panel == other.panel
    }
}

/// Calls `found` with the bounds of each text in `group` and below, on the
/// canvas.
fn each_text_bounds(group: &usvg::Group, found: &mut impl FnMut(tiny_skia::Rect)) {
    for node in group.children() {
        match node {
            usvg::Node::Group(group) => each_text_bounds(group, found),
            usvg::Node::Text(text) => found(text.abs_stroke_bounding_box()),
            usvg::Node::Path(_) | usvg::Node::Image(_) => {}
        }
    }
}

impl fmt::Debug for Svg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Svg").field("size", &self.size).finish()
    }
}

/// The magic number of gzip, which compresses `.svgz` files.
const GZIP: &[u8] = &[0x1f, 0x8b];

/// SVG has no magic number: it is XML with an `<svg` element, or that
/// compressed with gzip.
pub(crate) fn looks_like_svg(bytes: &[u8]) -> bool {
    let text = bytes.strip_prefix("\u{feff}".as_bytes()).unwrap_or(bytes);
    let text = text.trim_ascii_start();
    bytes.starts_with(GZIP)
        || (text.starts_with(b"<") && text.windows(4).any(|window| window == b"<svg"))
}

pub(crate) fn decode_svg(bytes: &[u8], max_size: u64, fonts: &Fonts) -> Result<Svg, ImageError> {
    // usvg would decompress without a limit: a few kilobytes of gzip can
    // grow to gigabytes.
    let plain;
    let text = if bytes.starts_with(GZIP) {
        plain = gunzip(bytes, max_size)?;
        &plain[..]
    } else {
        bytes
    };
    let text = std::str::from_utf8(text)
        .map_err(|_| ImageError::Corrupt(usvg::Error::NotAnUtf8Str.to_string()))?;
    let embedded = usvg::ImageHrefResolver::default_data_resolver();
    // The first embedded image that is too large.
    let too_large = OnceLock::new();
    let resolvers = usvg::Resolvers {
        image_href: usvg::ImageHrefResolver {
            // Images embedded in data: URLs show, but not compressed SVGs,
            // which nothing would limit; a browser does not show them
            // either. The limit on the pixels of an image is that of one on
            // its own. The rule: a raster picture is drawn only when kiri
            // has measured it within that limit. What kiri takes for no
            // raster format goes to the default resolver only under the types
            // it may read as SVG, as it may be an SVG with no `<svg` in it,
            // under a namespace prefix.
            resolve_data: Box::new(|mime, data, options, resolvers| {
                if data.starts_with(GZIP) {
                    return None;
                }
                if !looks_like_svg(&data) {
                    match measure_raster(&data, None) {
                        Ok(_) => {}
                        Err(ImageError::UnknownFormat)
                            if matches!(mime, "image/svg+xml" | "text/plain") => {}
                        Err(error) => {
                            if matches!(error, ImageError::TooLarge { .. }) {
                                too_large.get_or_init(|| error);
                            }
                            return None;
                        }
                    }
                }
                embedded(mime, data, options, resolvers)
            }),
            // Like an image in a browser, an SVG loads no files of its own.
            resolve_string: Box::new(|_, _, _| None),
        },
        font: fonts.svg_resolver(),
    };
    // From text, so usvg never decompresses anything itself.
    let tree = usvg::Tree::from_str(text, &usvg::Options::default(), &resolvers)
        .map_err(|error| ImageError::Corrupt(error.to_string()))?;
    drop(resolvers);
    match too_large.into_inner() {
        Some(error) => Err(error),
        None => Ok(Svg::new(tree, bytes)),
    }
}

/// `bytes` decompressed with gzip, if that gives at most `limit` bytes.
fn gunzip(bytes: &[u8], limit: u64) -> Result<Vec<u8>, ImageError> {
    match read_at_most(flate2::read::GzDecoder::new(bytes), limit) {
        Ok(Some(plain)) => Ok(plain),
        Ok(None) => Err(ImageError::DecompressedTooLarge { limit }),
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => Err(ImageError::Truncated),
        Err(error) => Err(ImageError::Corrupt(format!("gzip: {error}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::path::Path;

    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;

    use crate::images::{DEFAULT_MAX_FILE_SIZE, LoadOptions, Source, decode};
    use crate::load::load_with;
    use crate::load::tests::{fixture, fixtures, open, rgba};
    use crate::load::url::load_url;
    use crate::testing::png_header;

    /// `bytes` decoded, which must give an SVG.
    fn svg(bytes: &[u8], fonts: &Fonts) -> Source {
        match decode(bytes, DEFAULT_MAX_FILE_SIZE, fonts) {
            Ok(source @ Source::Svg(_)) => source,
            other => panic!("not an SVG: {other:?}"),
        }
    }

    fn svg_fixture(name: &str, fonts: &Fonts) -> Source {
        svg(
            &std::fs::read(fixtures().join("images").join(name)).unwrap(),
            fonts,
        )
    }

    /// How many pixels differ between two images of the same size.
    fn differing_pixels(a: &RgbaImage, b: &RgbaImage) -> usize {
        assert_eq!(a.dimensions(), b.dimensions());
        a.pixels().zip(b.pixels()).filter(|(x, y)| x != y).count()
    }

    #[test]
    fn decodes_svg_at_its_natural_size_in_css_pixels() {
        let none = Fonts::none();
        let size = |name| svg_fixture(name, &none).size();
        assert_eq!(size("pattern.svg"), (320, 240));
        assert_eq!(size("airfoil-forces.svg"), (791, 333));
        // Millimetres at 96 CSS pixels to the inch, rounded.
        assert_eq!(size("sunset-icon.svg"), (358, 210));
        assert_eq!(size("soccer-ball.svg"), (114, 110));
        assert_eq!(size("planetary-gearset.svg"), (4000, 3000));
        // Without a width and height, the viewBox gives the size.
        assert_eq!(size("speedway.svg"), (3000, 2013));
        assert_eq!(size("silhouette.svg"), (2689, 1560));
    }

    #[test]
    fn draws_an_svg_at_the_size_it_is_shown_with_sharp_edges() {
        let pattern = svg_fixture("pattern.svg", &Fonts::none());
        let large = pattern.render(640, 480);
        assert_eq!(large.dimensions(), (640, 480));
        assert_eq!(rgba(&large, 319, 239), [255, 0, 0, 255]);
        assert_eq!(rgba(&large, 320, 239), [0, 255, 0, 255]);
        assert_eq!(rgba(&large, 319, 240), [0, 0, 255, 255]);
        assert_eq!(rgba(&large, 320, 240), [255, 255, 0, 255]);
        let small = pattern.render(32, 24);
        assert_eq!(rgba(&small, 15, 11), [255, 0, 0, 255]);
        assert_eq!(rgba(&small, 16, 12), [255, 255, 0, 255]);
    }

    #[test]
    fn draws_svg_transparency_unpremultiplied() {
        let half = br##"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4">
            <rect width="4" height="4" fill="#0000ff" fill-opacity="0.5"/></svg>"##;
        let pixel = rgba(&svg(half, &Fonts::none()).render(4, 4), 1, 1);
        assert_eq!(pixel[..3], [0, 0, 255]);
        assert!((126..=129).contains(&pixel[3]), "{pixel:?}");
    }

    #[test]
    fn decodes_svg_compressed_with_a_bom_or_with_an_xml_prolog() {
        let plain = std::fs::read(fixtures().join("images/pattern.svg")).unwrap();
        let text = String::from_utf8(plain.clone()).unwrap();
        let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        io::Write::write_all(&mut gzip, &plain).unwrap();
        let variants = [
            ("gzip", gzip.finish().unwrap()),
            ("BOM", format!("\u{feff}{text}").into_bytes()),
            (
                "prolog",
                format!(
                    "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n\
                     <!-- A comment -->\n\
                     <!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \
                     \"http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd\">\n{text}"
                )
                .into_bytes(),
            ),
            (
                "BOM and prolog",
                format!("\u{feff}<?xml version=\"1.0\"?>\n{text}").into_bytes(),
            ),
        ];
        let expected = svg(&plain, &Fonts::none()).render(32, 24);
        for (name, bytes) in variants {
            let image = svg(&bytes, &Fonts::none());
            assert_eq!(image.size(), (320, 240), "{name}");
            assert_eq!(image.render(32, 24), expected, "{name}");
        }
        // A .svgz file on disk.
        let svgz = svg_fixture("pattern.svgz", &Fonts::none());
        assert_eq!(svgz.render(32, 24), expected);
    }

    /// `svg` compressed with gzip.
    fn gzip(svg: &[u8]) -> Vec<u8> {
        let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        io::Write::write_all(&mut gzip, svg).unwrap();
        gzip.finish().unwrap()
    }

    #[test]
    fn refuses_a_compressed_svg_that_decompresses_past_the_limit() {
        // Just over the default limit of spaces, which compress to a few
        // kilobytes.
        let mut large =
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="1">"#.to_vec();
        large.resize(DEFAULT_MAX_FILE_SIZE as usize, b' ');
        large.extend_from_slice(b"</svg>");
        let compressed = gzip(&large);
        assert!(compressed.len() < 64 * 1024, "{}", compressed.len());
        let fonts = Fonts::none();
        assert_eq!(
            decode(&compressed, DEFAULT_MAX_FILE_SIZE, &fonts),
            Err(ImageError::DecompressedTooLarge {
                limit: DEFAULT_MAX_FILE_SIZE
            })
        );
        // At the limit, it still loads.
        let size = large.len() as u64;
        assert_eq!(
            decode(&compressed, size, &fonts).map(|svg| svg.size()),
            Ok((2, 1))
        );
        assert_eq!(
            decode(&compressed[..compressed.len() / 2], size, &fonts),
            Err(ImageError::Truncated)
        );
        // The limit on files applies to data: URLs too.
        let url = format!("data:image/svg+xml;base64,{}", STANDARD.encode(&compressed));
        assert_eq!(
            load_url(&url, Path::new("/"), size - 1, &fonts),
            Err(ImageError::DecompressedTooLarge { limit: size - 1 })
        );
    }

    #[test]
    fn does_not_draw_a_compressed_svg_inside_an_svg() {
        // Nothing would limit how large it grows; a browser does not show
        // it either.
        let red = br##"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4">
            <rect width="4" height="4" fill="#ff0000"/></svg>"##;
        let nested = |bytes: &[u8]| {
            let outer = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4">
                <image width="4" height="4" href="data:image/svg+xml;base64,{}"/></svg>"#,
                STANDARD.encode(bytes)
            );
            svg(outer.as_bytes(), &Fonts::none()).render(4, 4)
        };
        assert_eq!(rgba(&nested(red), 2, 2), [255, 0, 0, 255]);
        assert_eq!(rgba(&nested(&gzip(red)), 2, 2)[3], 0);
    }

    #[test]
    fn refuses_an_svg_with_an_image_in_it_that_is_too_large() {
        let holding = |mime: &str, bytes: &[u8]| {
            format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4">
                <image width="4" height="4" href="data:{mime};base64,{}"/></svg>"#,
                STANDARD.encode(bytes)
            )
            .into_bytes()
        };
        let read = |bytes: &[u8]| {
            decode(bytes, DEFAULT_MAX_FILE_SIZE, &Fonts::none()).map(|source| source.size())
        };
        let refused = Err(ImageError::TooLarge {
            width: 30_000,
            height: 20_000,
        });
        let large = png_header(30_000, 20_000);
        let outer = holding("image/png", &large);
        assert_eq!(read(&outer), refused);
        assert_eq!(read(&holding("text/plain", &large)), refused);
        assert_eq!(read(&holding("image/svg+xml", &outer)), refused);
        // Also inside an SVG that has no `<svg` in it.
        let prefixed = format!(
            r#"<s:svg xmlns:s="http://www.w3.org/2000/svg" width="4" height="4">
            <s:image width="4" height="4" href="data:image/png;base64,{}"/></s:svg>"#,
            STANDARD.encode(&large)
        );
        assert_eq!(
            read(&holding("image/svg+xml", prefixed.as_bytes())),
            refused
        );
        // As an image of its own is.
        assert_eq!(read(&large), refused);
        assert_eq!(read(&holding("image/png", &png_header(30, 20))), Ok((4, 4)));
    }

    #[test]
    fn reports_a_broken_svg() {
        assert!(
            matches!(fixture("truncated.svg"), Err(ImageError::Corrupt(_))),
            "{:?}",
            fixture("truncated.svg")
        );
    }

    #[test]
    fn loads_svg_data_urls() {
        let bytes = std::fs::read(fixtures().join("images/pattern.svg")).unwrap();
        let url = format!("data:image/svg+xml;base64,{}", STANDARD.encode(&bytes));
        let loaded = open(&url, Path::new("/"));
        assert_eq!(loaded, fixture("pattern.svg"));
        assert!(loaded.is_ok());
        let inline = "data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' \
            width='2' height='1'/>";
        let loaded = open(inline, Path::new("/"));
        assert_eq!(loaded.map(|source| source.size()), Ok((2, 1)));
    }

    #[test]
    fn loads_fonts_only_for_a_document_with_an_svg() {
        let fonts = Arc::new(Fonts::none());
        let without = "![a](images/pattern.png)\n\n![b](images/missing.svg)\n\n\
            ![c](images/not-an-image.png)\n";
        load_with(
            &crate::typeset::parse::parse(without),
            &fixtures(),
            DEFAULT_MAX_FILE_SIZE,
            &fonts,
            &LoadOptions::default(),
        );
        assert!(!fonts.loaded());
        let with = "![d](images/pattern.svg)\n";
        load_with(
            &crate::typeset::parse::parse(with),
            &fixtures(),
            DEFAULT_MAX_FILE_SIZE,
            &fonts,
            &LoadOptions::default(),
        );
        assert!(fonts.loaded());
    }

    #[test]
    fn leaves_out_svg_text_without_fonts() {
        let text = br##"<svg xmlns="http://www.w3.org/2000/svg" width="80" height="30">
            <text x="5" y="25" font-size="24" font-family="sans-serif">Kiri</text></svg>"##;
        let image = svg(text, &Fonts::none()).render(80, 30);
        assert!(image.pixels().all(|pixel| pixel.0[3] == 0));
    }

    #[test]
    fn draws_svg_text_with_the_fonts_it_is_given() {
        let fonts = Fonts::fixture();
        // Greek words in sans-serif, set by a style sheet, and English ones
        // in the default font.
        for (name, width, height) in [
            ("airfoil-forces.svg", 791, 333),
            ("planetary-gearset.svg", 800, 600),
        ] {
            let without = svg_fixture(name, &Fonts::none()).render(width, height);
            let with = svg_fixture(name, &fonts).render(width, height);
            let text = differing_pixels(&without, &with);
            assert!(text > 1000, "{name}: {text} pixels of text");
        }
    }

    #[test]
    fn does_not_load_files_an_svg_refers_to() {
        // An image in a browser does not load anything further either.
        let path = fixtures().join("images/pattern.png");
        let linked = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="24">
            <image width="32" height="24" href="{}"/></svg>"#,
            path.display()
        );
        let image = svg(linked.as_bytes(), &Fonts::none()).render(32, 24);
        assert!(image.pixels().all(|pixel| pixel.0[3] == 0));
    }

    #[test]
    fn draws_no_raster_picture_that_it_could_not_measure() {
        // A JPEG whose first bytes name another format to what reads its size
        // and no format to kiri's own measuring, though the JPEG decoder
        // skips them: under no type may it be drawn.
        let mut jpeg = Vec::new();
        image::RgbImage::from_pixel(8, 8, image::Rgb([255, 0, 0]))
            .write_to(&mut io::Cursor::new(&mut jpeg), image::ImageFormat::Jpeg)
            .unwrap();
        let start = [0xff, 0xd8, 0, 0, 0xe0, 0xa5, 0, 0, 0x10, 0, 0x10, 0];
        let disguised = [&start[..], &jpeg[2..]].concat();
        let drawn = |mime: &str, bytes: &[u8]| {
            let outer = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8">
                <image width="8" height="8" href="data:{mime};base64,{}"/></svg>"#,
                STANDARD.encode(bytes)
            );
            let image = svg(outer.as_bytes(), &Fonts::none()).render(8, 8);
            image.pixels().filter(|pixel| pixel.0[3] > 0).count()
        };
        assert_eq!(drawn("image/jpeg", &jpeg), 64);
        for mime in [
            "image/jpeg",
            "image/jpg",
            "image/png",
            "image/gif",
            "image/webp",
            "image/svg+xml",
            "text/plain",
            "application/octet-stream",
        ] {
            assert_eq!(drawn(mime, &disguised), 0, "{mime}");
        }
    }

    #[test]
    fn draws_images_embedded_in_an_svg() {
        let png = std::fs::read(fixtures().join("images/pattern.png")).unwrap();
        let embedded = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="24">
            <image width="32" height="24" href="data:image/png;base64,{}"/></svg>"#,
            STANDARD.encode(&png)
        );
        let image = svg(embedded.as_bytes(), &Fonts::none()).render(32, 24);
        assert_eq!(rgba(&image, 8, 6), [255, 0, 0, 255]);
        // An SVG under a namespace prefix, as Python's ElementTree writes
        // it, has no `<svg` in it.
        let prefixed = br##"<ns0:svg xmlns:ns0="http://www.w3.org/2000/svg" width="4" height="4">
            <ns0:rect width="4" height="4" fill="#ff0000"/></ns0:svg>"##;
        for mime in ["image/svg+xml", "text/plain"] {
            let outer = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4">
                <image width="4" height="4" href="data:{mime};base64,{}"/></svg>"#,
                STANDARD.encode(prefixed)
            );
            let image = svg(outer.as_bytes(), &Fonts::none()).render(4, 4);
            assert_eq!(rgba(&image, 2, 2), [255, 0, 0, 255], "{mime}");
        }
    }
}
