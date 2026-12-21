use super::*;
use crate::typeset::images::size::fitted_height;

const ONE_PAGE: &[u8] = include_bytes!("../../../../tests/fixtures/pdf/one-page.pdf");
const ENCRYPTED: &[u8] = include_bytes!("../../../../tests/fixtures/pdf/encrypted.pdf");
const TRUNCATED: &[u8] = include_bytes!("../../../../tests/fixtures/pdf/truncated.pdf");
const TALL: &[u8] = include_bytes!("../../../../tests/fixtures/pdf/tall.pdf");

/// A document of one page with the media box `media_box` and `more` in
/// its page's dictionary, its text "Hi kiri" in Helvetica.
fn one_page(media_box: &str, more: &str) -> Vec<u8> {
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
    let mut out = String::from("%PDF-1.4\n");
    let mut offsets = Vec::new();
    for (number, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out += &format!("{} 0 obj\n{body}\nendobj\n", number + 1);
    }
    let xref = out.len();
    out += "xref\n0 6\n0000000000 65535 f \n";
    for offset in offsets {
        out += &format!("{offset:010} 00000 n \n");
    }
    out += &format!("trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n");
    out.into_bytes()
}

fn opened(bytes: &[u8]) -> Pdf {
    Pdf::open(bytes.to_vec()).unwrap()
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
        Pdf::open(ENCRYPTED.to_vec()).err(),
        Some("the PDF is encrypted".into())
    );
}

#[test]
fn a_damaged_file_is_an_error() {
    for bytes in [TRUNCATED, b"%PDF-1.7\nnothing", b""] {
        let opened = Pdf::open(bytes.to_vec());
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
        fit_rows: None,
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
    let drawn = crate::panics::catch(|| drawn(page, 1920, LARGEST_PIXELS + 1));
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
            fit_rows: None,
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
