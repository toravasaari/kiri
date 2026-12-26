use super::*;
use crate::typeset::fonts::Region;
use crate::typeset::images::size::fitted_height;

const ONE_PAGE: &[u8] = include_bytes!("../../../../tests/fixtures/pdf/one-page.pdf");
const ENCRYPTED: &[u8] = include_bytes!("../../../../tests/fixtures/pdf/encrypted.pdf");
const TRUNCATED: &[u8] = include_bytes!("../../../../tests/fixtures/pdf/truncated.pdf");
const TALL: &[u8] = include_bytes!("../../../../tests/fixtures/pdf/tall.pdf");

/// A document of one page with the media box `media_box` and `more` in
/// its page's dictionary, its text "Hi kiri" in Helvetica.
pub(super) fn one_page(media_box: &str, more: &str) -> Vec<u8> {
    let content = "BT /F1 18 Tf 20 40 Td (Hi kiri) Tj ET";
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [{media_box}] {more} /Contents 4 0 R \
             /Resources << /Font << /F1 5 0 R >> >> >>"
        ),
        format!(
            "<< /Length {} >>\nstream\n{content}\nendstream",
            content.len()
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
    ];
    pdf_of(&objects)
}

/// The bytes of a document of `objects`, numbered from 1, the first of them
/// its catalog.
pub(super) fn pdf_of(objects: &[String]) -> Vec<u8> {
    let mut out = String::from("%PDF-1.7\n");
    let mut offsets = Vec::new();
    for (number, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out += &format!("{} 0 obj\n{body}\nendobj\n", number + 1);
    }
    let xref = out.len();
    let size = objects.len() + 1;
    out += &format!("xref\n0 {size}\n0000000000 65535 f \n");
    for offset in offsets {
        out += &format!("{offset:010} 00000 n \n");
    }
    out += &format!("trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n");
    out.into_bytes()
}

fn no_fonts() -> Arc<Fonts> {
    Arc::new(Fonts::none())
}

pub(super) fn opened(bytes: &[u8]) -> Pdf {
    Pdf::open(bytes.to_vec(), no_fonts()).unwrap()
}

/// Whether `pixel` is white paper.
fn paper(pixel: &image::Rgba<u8>) -> bool {
    pixel.0 == [255, 255, 255, 255]
}

#[test]
fn a_page_has_its_size_in_points() {
    let pdf = opened(ONE_PAGE);
    assert_eq!(pdf.count(), 1);
    assert_eq!(pdf.size(0), Ok((200.0, 100.0)));
}

#[test]
fn a_page_is_drawn_as_wide_as_asked_in_its_proportions() {
    let pdf = opened(ONE_PAGE);
    let (points_wide, points_tall) = pdf.size(0).unwrap();
    for width in [300, 1001, 1920] {
        let page = pdf.draw(0, width).unwrap();
        assert_eq!(page.width(), width);
        let pixels = page.width() as f32 / page.height() as f32;
        let points = points_wide / points_tall;
        // The height is whole pixels: off by half a pixel at most.
        let off = (page.height() as f32 - width as f32 / points).abs();
        assert!(off <= 0.5, "{width}: {pixels} against {points}");
    }
}

#[test]
fn a_page_is_its_text_on_white_paper() {
    let page = opened(ONE_PAGE).draw(0, 400).unwrap();
    assert_eq!(page.dimensions(), (400, 200));
    for (x, y) in [(0, 0), (399, 0), (0, 199), (399, 199)] {
        assert!(paper(page.get_pixel(x, y)), "({x}, {y})");
    }
    // "Hi kiri" is drawn in black from 20 points in and 40 up, at 18
    // points: twice that in pixels.
    let ink = page.pixels().filter(|pixel| pixel.0[0] < 128).count();
    assert!(ink > 500, "{ink} dark pixels");
    assert!(page.pixels().all(|pixel| pixel.0[3] == 255));
}

#[test]
fn a_turned_page_has_its_sides_swapped() {
    let pdf = opened(&one_page("0 0 200 100", "/Rotate 90"));
    assert_eq!(pdf.size(0), Ok((100.0, 200.0)));
    assert_eq!(pdf.draw(0, 50).unwrap().dimensions(), (50, 100));
}

#[test]
fn the_crop_box_is_what_is_shown() {
    let pdf = opened(&one_page("0 0 200 100", "/CropBox [10 10 110 60]"));
    assert_eq!(pdf.size(0), Ok((100.0, 50.0)));
}

#[test]
fn an_empty_or_absurd_box_is_an_error() {
    let empty = opened(&one_page("0 0 200 0", ""));
    assert_eq!(empty.size(0), Err("page 1 has an empty box".into()));
    assert_eq!(empty.draw(0, 100), Err("page 1 has an empty box".into()));
    let outside = opened(&one_page("0 0 200 100", "/CropBox [300 300 400 400]"));
    assert_eq!(outside.size(0), Err("page 1 has an empty box".into()));
    let absurd = opened(&one_page("0 0 200 100000000", ""));
    assert_eq!(absurd.size(0), Err("page 1 has an absurd box".into()));
}

#[test]
fn an_encrypted_file_is_an_error() {
    assert_eq!(
        Pdf::open(ENCRYPTED.to_vec(), no_fonts()).err(),
        Some("the PDF is encrypted".into())
    );
}

#[test]
fn a_damaged_file_is_an_error() {
    for bytes in [TRUNCATED, b"%PDF-1.7\nnothing", b""] {
        let opened = Pdf::open(bytes.to_vec(), no_fonts());
        assert_eq!(opened.err(), Some("the PDF is damaged".into()));
    }
}

#[test]
fn a_page_too_tall_to_draw_is_an_error() {
    let pdf = opened(TALL);
    assert_eq!(pdf.size(0), Ok((612.0, 21000.0)));
    let drawn = pdf.draw(0, 1920);
    let said = "page 1 would be 1920 × 65882 pixels, more than 65532 on a side";
    assert_eq!(drawn, Err(said.into()));
    assert!(pdf.draw(0, 65533).is_err());
    // Narrow enough, it is drawn.
    assert_eq!(pdf.draw(0, 50).unwrap().dimensions(), (50, 1716));
}

#[test]
fn a_page_of_a_ratio_of_ten_thousand_is_drawn_one_pixel_wide() {
    use crate::typeset::images::size::{PageRoom, page_fit};
    use crate::typeset::model::PdfPage;
    // 1 by 10 000 points: not even a pixel of width fits the rows, so the box
    // is one pixel wide and the worker draws that, 10 000 tall: under
    // `LARGEST_PIXELS`, so drawn, and the encoder scales it to the box.
    let pdf = opened(&one_page("0 0 1 10000", ""));
    let (wide, tall) = pdf.size(0).unwrap();
    // The room of 10 × 20 pixel cells, 80 columns and 297 rows.
    let room = PageRoom {
        cell: (10, 20),
        columns: 80,
        rows: 297,
        zoom: 100,
    };
    let fit = page_fit(PdfPage::new(1, wide, tall).points(), room).unwrap();
    assert_eq!(fit.size.width, 1);
    let drawn = pdf.draw(0, fit.size.width).unwrap();
    assert_eq!(drawn.dimensions(), (1, 10_000));
}

#[test]
fn hayro_panics_on_a_page_too_tall_for_it() {
    let pdf = opened(TALL);
    let page = &pdf.pdf.pages()[0];
    // One row more than hayro can draw panics in vello_common.
    let drawn = crate::panics::catch(|| {
        drawn(
            page,
            1920,
            LARGEST_PIXELS + 1,
            &InterpreterSettings::default(),
        )
    });
    assert!(drawn.is_err(), "hayro did not panic");
}

#[test]
fn the_fitted_height_is_rounded_and_at_least_one() {
    assert_eq!(fitted_height((200.0, 100.0), 301), 151);
    assert_eq!(fitted_height((612.0, 792.0), 1920), 2485);
    assert_eq!(fitted_height((1000.0, 1.0), 10), 1);
    assert_eq!(fitted_height((1.0, 1e30), 1000), u32::MAX);
}

#[test]
fn a_page_is_drawn_as_big_as_its_box_whatever_hayros_size() {
    use crate::typeset::images::size::{PageRoom, page_fit};
    use crate::typeset::model::PdfPage;
    // A4 as hayro reads it, 595.276 × 841.89, is not on the grid of hundredths
    // the box is made from: at these widths the heights differed by a pixel.
    let pdf = opened(&one_page("0 0 595.276 841.89", ""));
    let (wide, tall) = pdf.size(0).unwrap();
    let page = PdfPage::new(1, wide, tall);
    for width in [1464, 1534] {
        let room = PageRoom {
            cell: (1, 1),
            columns: width,
            rows: u16::MAX,
            // Past the page's size: only the room bounds it.
            zoom: u16::MAX,
        };
        let fit = page_fit(page.points(), room).unwrap();
        let drawn = pdf.draw(0, fit.size.width).unwrap();
        assert_eq!(
            drawn.dimensions(),
            (fit.size.width, fit.size.height),
            "{width} columns"
        );
    }
}

#[test]
fn a_page_with_a_tiny_box_is_a_point_wide_so_its_size_never_rounds_to_none() {
    // hayro gives a side of at least a point, a hundred hundredths.
    let pdf = opened(&one_page("0 0 0.001 100", ""));
    assert_eq!(pdf.size(0), Ok((1.0, 100.0)));
    assert_eq!(pdf.draw(0, 10).unwrap().dimensions(), (10, 1000));
}

/// The objects of font `number` of a page: a Type0 font of the character
/// collection `ordering`, encoded as `encoding` says, that the document does
/// not carry, and its descendant, the object after it.
fn missing_font(number: usize, encoding: &str, ordering: &str) -> [String; 2] {
    flagged_font(number, encoding, ordering, SANS)
}

/// The `/Flags` of a font's descriptor: a font of fixed pitch, one with
/// serifs, and neither.
const FIXED_PITCH: u32 = 1;
const SERIF: u32 = 6;
const SANS: u32 = 4;

/// [`missing_font`] with `flags` in its descriptor.
fn flagged_font(number: usize, encoding: &str, ordering: &str, flags: u32) -> [String; 2] {
    [
        format!(
            "<< /Type /Font /Subtype /Type0 /BaseFont /Missing-Regular /Encoding /{encoding} \
             /DescendantFonts [{} 0 R] >>",
            number + 1
        ),
        format!(
            "<< /Type /Font /Subtype /CIDFontType0 /BaseFont /Missing-Regular \
             /CIDSystemInfo << /Registry (Adobe) /Ordering ({ordering}) /Supplement 2 >> \
             /FontDescriptor << /Type /FontDescriptor /FontName /Missing-Regular /Flags {flags} \
             /FontBBox [0 -200 1000 900] /ItalicAngle 0 /Ascent 880 /Descent -120 \
             /CapHeight 700 /StemV 80 >> >>"
        ),
    ]
}

/// A document of `pages` pages, each with the content `content` and the
/// fonts `fonts`, F1 and on: each the objects of a font, the first of them
/// the font, at the number the closure is given.
fn document(content: &str, fonts: &[&dyn Fn(usize) -> Vec<String>], pages: usize) -> Vec<u8> {
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        String::new(),
        format!(
            "<< /Length {} >>\nstream\n{content}\nendstream",
            content.len()
        ),
    ];
    let mut names = String::new();
    for (index, font) in fonts.iter().enumerate() {
        let number = objects.len() + 1;
        names += &format!("/F{} {number} 0 R ", index + 1);
        objects.extend(font(number));
    }
    let first = objects.len() + 1;
    let kids: String = (0..pages).map(|n| format!("{} 0 R ", first + n)).collect();
    objects[1] = format!("<< /Type /Pages /Kids [{kids}] /Count {pages} >>");
    objects.extend((0..pages).map(|_| {
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 60] /Contents 3 0 R \
             /Resources << /Font << {names}>> >> >>"
        )
    }));
    pdf_of(&objects)
}

/// A document of `pages` pages, each showing the string `hex` in a font of
/// the character collection `ordering`, encoded as `encoding` says, that the
/// document does not carry.
fn without_its_font(encoding: &str, ordering: &str, hex: &str, pages: usize) -> Vec<u8> {
    let content = format!("BT /F1 24 Tf 10 20 Td <{hex}> Tj ET");
    let font = |number| missing_font(number, encoding, ordering).into();
    document(&content, &[&font], pages)
}

/// The UTF-16 codes of `text`, as a PDF writes a string in hexadecimal.
fn utf16(text: &str) -> String {
    text.encode_utf16()
        .map(|unit| format!("{unit:04x}"))
        .collect()
}

/// A line of Japanese in a font the document does not carry.
fn japanese(pages: usize) -> Vec<u8> {
    without_its_font("UniJIS-UTF16-H", "Japan1", &utf16("日本語"), pages)
}

/// The first page of `bytes`, drawn with `fonts`.
fn drawn_with(bytes: Vec<u8>, fonts: Fonts) -> RgbaImage {
    let pdf = Pdf::open(bytes, Arc::new(fonts)).unwrap();
    pdf.draw(0, 200).unwrap()
}

/// How many pixels of `page` are not paper.
fn ink(page: &RgbaImage) -> usize {
    page.pixels().filter(|&pixel| !paper(pixel)).count()
}

#[test]
fn a_japanese_font_the_pdf_does_not_carry_is_taken_from_the_fonts() {
    let page = drawn_with(japanese(1), Fonts::japanese_fixture());
    // Three characters of 24 points from 10 on, on a baseline 20 points from
    // the bottom of a page 60 tall that is drawn at a pixel a point.
    let text = |x, y| (8..86).contains(&x) && (14..46).contains(&y);
    let inside = (page.enumerate_pixels())
        .filter(|&(x, y, pixel)| text(x, y) && !paper(pixel))
        .count();
    assert!(inside > 100, "{inside} pixels of ink");
    assert_eq!(ink(&page), inside, "ink outside the text");
}

#[test]
fn a_font_without_korean_draws_no_wrong_characters_in_korean_text() {
    let hangul = without_its_font("UniKS-UTF16-H", "Korea1", &utf16("한글"), 1);
    assert_eq!(ink(&drawn_with(hangul, Fonts::japanese_fixture())), 0);
    // The comma and the full stop have small numbers in Korea1, which a
    // font without them takes as numbers of its own glyphs. The Latin font
    // does so too, so the page is drawn as with no font at all: this half
    // pins the stray signs kiri draws today, which are not wanted.
    let marks = without_its_font("UniKS-UTF16-H", "Korea1", &utf16("한글、。"), 1);
    let page = drawn_with(marks.clone(), Fonts::japanese_fixture());
    assert!(page == drawn_with(marks, Fonts::none()), "other characters");
}

/// Asserts that ASCII text in a font of `ordering`, encoded as `encoding`
/// says, is not drawn with the Japanese face, which lacks the region's
/// characters: it is drawn as with no font at all.
#[track_caller]
fn not_taken_from_the_japanese_face(encoding: &str, ordering: &str) {
    let ascii = without_its_font(encoding, ordering, &utf16("ABC"), 1);
    let page = drawn_with(ascii.clone(), Fonts::japanese_fixture());
    assert!(page == drawn_with(ascii, Fonts::none()), "other characters");
}

#[test]
fn a_simplified_chinese_font_is_not_taken_from_the_japanese_face() {
    not_taken_from_the_japanese_face("UniGB-UTF16-H", "GB1");
}

#[test]
fn a_traditional_chinese_font_is_not_taken_from_the_japanese_face() {
    not_taken_from_the_japanese_face("UniCNS-UTF16-H", "CNS1");
}

#[test]
fn a_korean_font_is_not_taken_from_the_japanese_face() {
    not_taken_from_the_japanese_face("UniKS-UTF16-H", "Korea1");
}

#[test]
fn a_font_without_latin_letters_is_not_taken() {
    let latin = without_its_font("UniJIS-UTF16-H", "Japan1", &utf16("ABC 123"), 1);
    let page = drawn_with(latin.clone(), Fonts::japanese_without_latin_fixture());
    assert!(page == drawn_with(latin, Fonts::none()), "other characters");
    let page = drawn_with(japanese(1), Fonts::japanese_without_latin_fixture());
    assert_eq!(ink(&page), 0);
}

#[test]
fn without_a_font_a_7_bit_japanese_line_draws_no_latin_letters() {
    // 日本語 in the 7-bit codes of JIS, every byte of which is ASCII.
    let jis = without_its_font("H", "Japan1", "467c4b5c386c", 1);
    assert_eq!(ink(&drawn_with(jis, Fonts::none())), 0);
}

#[test]
fn the_font_is_chosen_once_for_all_the_pages() {
    let fonts = Arc::new(Fonts::japanese_fixture());
    let mut pdf = Pdf::open(japanese(3), fonts).unwrap();
    let given = Arc::new(std::sync::Mutex::new(Vec::new()));
    let (record, resolver) = (Arc::clone(&given), pdf.settings.font_resolver.clone());
    pdf.settings.font_resolver = Arc::new(move |query| {
        let font = resolver(query);
        let data = font.as_ref().map(|(data, _)| Arc::clone(data));
        record.lock().unwrap().extend(data);
        font
    });
    for index in 0..3 {
        pdf.draw(index, 200).unwrap();
    }
    let given = given.lock().unwrap();
    assert_eq!(given.len(), 3, "a page asks for its font");
    // The same map of the file each time.
    assert!(given.iter().all(|data| Arc::ptr_eq(data, &given[0])));
}

#[test]
fn a_pdf_without_such_a_font_never_loads_the_fonts() {
    // Helvetica, and a font of the collection Identity.
    let identity = without_its_font("Identity-H", "Identity", "00410042", 1);
    for bytes in [ONE_PAGE.to_vec(), identity] {
        let fonts = Arc::new(Fonts::japanese_fixture());
        let pdf = Pdf::open(bytes, Arc::clone(&fonts)).unwrap();
        pdf.draw(0, 200).unwrap();
        assert!(!fonts.loaded());
    }
}

/// The regions whose text is left out of the first page of `bytes` when it
/// is drawn with `fonts`.
fn left_out(bytes: Vec<u8>, fonts: Fonts) -> Vec<Region> {
    let pdf = Pdf::open(bytes, Arc::new(fonts)).unwrap();
    pdf.draw(0, 200).unwrap();
    pdf.left_out(0).into_iter().collect()
}

#[test]
fn visible_text_with_no_font_is_noted() {
    assert_eq!(left_out(japanese(1), Fonts::none()), [Region::Japan]);
    // A character that the collection gives no Unicode for.
    let unnamed = without_its_font("Identity-H", "Japan1", "fde8", 1);
    assert_eq!(left_out(unnamed, Fonts::none()), [Region::Japan]);
}

#[test]
fn invisible_text_with_no_font_is_not_noted() {
    // As the recognised text of a scanned page is.
    let content = format!("BT 3 Tr /F1 24 Tf 10 20 Td <{}> Tj ET", utf16("日本語"));
    let font = |number| missing_font(number, "UniJIS-UTF16-H", "Japan1").into();
    let scan = document(&content, &[&font], 1);
    assert_eq!(left_out(scan, Fonts::none()), []);
}

#[test]
fn ascii_and_white_space_with_no_font_are_not_noted() {
    // The Latin font draws them, the ideographic space U+3000 too.
    let ascii = without_its_font("UniJIS-UTF16-H", "Japan1", &utf16("ABC\u{3000}123"), 1);
    assert_eq!(left_out(ascii, Fonts::none()), []);
}

#[test]
fn a_character_the_latin_font_draws_as_its_own_is_not_noted() {
    let noted = |text: &str| {
        let page = without_its_font("UniJIS-UTF16-H", "Japan1", &utf16(text), 1);
        left_out(page, Fonts::none())
    };
    assert_eq!(noted("Café © “ ” — •"), []);
    for more in ["日", "、", "。"] {
        let text = format!("Café © “{more}");
        assert_eq!(noted(&text), [Region::Japan], "{more}");
    }
}

#[test]
fn a_glyph_of_several_characters_is_noted() {
    // A code that the document's `ToUnicode` gives the characters `to`.
    let noted = |to: &str| {
        let to_unicode = format!(
            "1 begincodespacerange <0000> <ffff> endcodespacerange \
             1 beginbfchar <0022> <{}> endbfchar",
            utf16(to)
        );
        let font = |number: usize| {
            let [font, descendant] = missing_font(number, "Identity-H", "Japan1");
            let map = format!("/ToUnicode {} 0 R >>", number + 2);
            vec![
                format!("{}{map}", font.strip_suffix(">>").unwrap()),
                descendant,
                format!(
                    "<< /Length {} >>\nstream\n{to_unicode}\nendstream",
                    to_unicode.len()
                ),
            ]
        };
        let content = "BT /F1 24 Tf 10 20 Td <0022> Tj ET";
        left_out(document(content, &[&font], 1), Fonts::none())
    };
    // The stand-in has both letters, but hayro does not draw by them.
    assert_eq!(noted("fi"), [Region::Japan]);
    assert_eq!(noted("  "), []);
}

#[test]
fn text_whose_font_was_found_is_not_noted() {
    assert_eq!(left_out(japanese(1), Fonts::japanese_fixture()), []);
}

#[test]
fn each_region_on_a_page_is_noted() {
    let content = format!(
        "BT /F1 24 Tf 10 30 Td <{}> Tj /F2 24 Tf 0 -20 Td <{}> Tj ET",
        utf16("日本語"),
        utf16("한글")
    );
    let japan = |number| missing_font(number, "UniJIS-UTF16-H", "Japan1").into();
    let korea = |number| missing_font(number, "UniKS-UTF16-H", "Korea1").into();
    let both = document(&content, &[&japan, &korea], 1);
    assert_eq!(
        left_out(both, Fonts::none()),
        [Region::Japan, Region::Korea]
    );
}

#[test]
fn another_font_of_the_same_name_is_not_taken_for_the_missing_one() {
    // ASCII in the missing Japanese font, and é in a Latin font that has its
    // name.
    let content = "BT /F1 24 Tf 10 30 Td <00410042> Tj /F2 24 Tf 0 -20 Td <e9> Tj ET";
    let japan = |number| missing_font(number, "UniJIS-UTF16-H", "Japan1").into();
    let latin = |_| {
        vec![
            "<< /Type /Font /Subtype /TrueType /BaseFont /Missing-Regular \
             /Encoding /WinAnsiEncoding >>"
                .to_owned(),
        ]
    };
    let page = document(content, &[&japan, &latin], 1);
    assert_eq!(left_out(page, Fonts::none()), []);
}

/// How many times hayro asks for a font while the first page of `bytes` is
/// drawn with `fonts`.
fn asked_for_fonts(bytes: Vec<u8>, fonts: Fonts) -> usize {
    let mut pdf = Pdf::open(bytes, Arc::new(fonts)).unwrap();
    let asked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (count, resolver) = (Arc::clone(&asked), pdf.settings.font_resolver.clone());
    pdf.settings.font_resolver = Arc::new(move |query| {
        count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        resolver(query)
    });
    pdf.draw(0, 200).unwrap();
    pdf.left_out(0);
    asked.load(std::sync::atomic::Ordering::SeqCst)
}

#[test]
fn only_a_page_that_missed_a_font_is_looked_at_twice() {
    // The second look reads the page's fonts anew, so it asks again.
    assert_eq!(asked_for_fonts(japanese(1), Fonts::none()), 2);
    assert_eq!(asked_for_fonts(japanese(1), Fonts::japanese_fixture()), 1);
    assert_eq!(asked_for_fonts(ONE_PAGE.to_vec(), Fonts::none()), 1);
}

/// The byte of `c` in WinAnsiEncoding, or for `μ` that of the micro sign,
/// which has its shape. None for a character the encoding lacks.
fn win_ansi(c: char) -> Option<u8> {
    let punctuation = [
        ('–', 0x96),
        ('—', 0x97),
        ('‘', 0x91),
        ('’', 0x92),
        ('‚', 0x82),
        ('“', 0x93),
        ('”', 0x94),
        ('„', 0x84),
        ('†', 0x86),
        ('‡', 0x87),
        ('•', 0x95),
        ('…', 0x85),
        ('‰', 0x89),
        ('‹', 0x8b),
        ('›', 0x9b),
        ('μ', 0xb5),
    ];
    match c {
        ' '..='~' | '\u{a0}'..='\u{ff}' => u8::try_from(c).ok(),
        _ => (punctuation.iter())
            .find(|&&(of, _)| of == c)
            .map(|&(_, byte)| byte),
    }
}

/// The character that Japan1 has at the number `UniJIS-UTF16-H` gives `c`,
/// which is the one a text of `c` shows in any font of the collection.
fn in_japan1(c: char) -> char {
    match c {
        '\u{ad}' => '−',
        '\u{2011}' => '-',
        '\u{2012}' => '–',
        _ => c,
    }
}

/// `c` drawn in the standard font `base` as that font draws it itself, where
/// a text of a missing font is drawn: by its byte in WinAnsiEncoding, or by
/// its glyph's name. None for a character that neither gives.
fn reference(base: &str, c: char) -> Option<RgbaImage> {
    let name = match c {
        'Δ' => Some("Delta"),
        'Ω' => Some("Omega"),
        '′' => Some("minute"),
        '″' => Some("second"),
        '⁄' => Some("fraction"),
        '−' => Some("minus"),
        _ => None,
    };
    let (encoding, byte) = match name {
        Some(name) => (format!("<< /Differences [65 /{name}] >>"), 65),
        None => ("/WinAnsiEncoding".to_owned(), win_ansi(c)?),
    };
    let content = format!("BT /F1 24 Tf 10 20 Td <{byte:02x}> Tj ET");
    let font = |_| {
        vec![format!(
            "<< /Type /Font /Subtype /Type1 /BaseFont /{base} /Encoding {encoding} >>"
        )]
    };
    Some(drawn_with(document(&content, &[&font], 1), Fonts::none()))
}

/// How `c` in a missing Japanese font of `flags`, whose stand-in is the
/// standard font `base`, is told wrongly, if it is.
fn told_wrongly(&(flags, base, c): &(u32, &str, char)) -> Option<String> {
    let content = format!("BT /F1 24 Tf 10 20 Td <{}> Tj ET", utf16(&c.to_string()));
    let font = |number| flagged_font(number, "UniJIS-UTF16-H", "Japan1", flags).into();
    let pdf = Pdf::open(document(&content, &[&font], 1), no_fonts()).unwrap();
    let page = pdf.draw(0, 200).unwrap();
    let told = !pdf.left_out(0).is_empty();
    let right = reference(base, in_japan1(c)).is_some_and(|reference| page == reference);
    let expected = !c.is_whitespace() && (ink(&page) == 0 || !right);
    let way = if expected { "untold" } else { "told" };
    (told != expected).then(|| format!("{flags}:{c} U+{:04X} {way}", u32::from(c)))
}

/// A visible character of a missing font is told exactly when the stand-in
/// does not draw it: its picture is not the one the stand-in's font gives the
/// character, or is blank.
#[test]
fn a_character_is_told_unless_the_stand_in_draws_it() {
    let characters: Vec<char> = (' '..='~')
        .chain('\u{a0}'..='\u{ff}')
        .chain('\u{2010}'..='\u{2027}')
        .chain('\u{2030}'..='\u{203a}')
        .chain(['⁄'])
        .chain('Α'..='Ω')
        .chain('α'..='ω')
        .chain("、。日本あア".chars())
        .filter(|&c| c != '\u{3a2}')
        .collect();
    // hayro does not ask for a fixed-pitch stand-in for these fonts, so such
    // a font gets the sans one: a sample of the characters shows it.
    let sample: Vec<char> = (' '..='~').chain("·μ、日".chars()).collect();
    let stand_ins = [
        (SANS, "Helvetica", &characters),
        (SERIF, "Times-Roman", &characters),
        (FIXED_PITCH, "Helvetica", &sample),
    ];
    let cases: Vec<(u32, &str, char)> = (stand_ins.iter())
        .flat_map(|&(flags, base, set)| set.iter().map(move |&c| (flags, base, c)))
        .collect();
    // A case is mostly the reading of the Japanese CMaps: the cores share
    // the cases.
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    let wrong: Vec<String> = std::thread::scope(|scope| {
        let threads: Vec<_> = (cases.chunks(cases.len().div_ceil(cores)))
            .map(|share| scope.spawn(move || share.iter().filter_map(told_wrongly).collect()))
            .collect();
        (threads.into_iter())
            .flat_map(|thread| -> Vec<String> { thread.join().unwrap() })
            .collect()
    });
    assert!(wrong.is_empty(), "{}: {}", wrong.len(), wrong.join(", "));
}
