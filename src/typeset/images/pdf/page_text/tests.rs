use super::*;
use crate::typeset::images::page_links::Piece;
use crate::typeset::images::page_text::{MOST_CHARS, MOST_TEXT};
use crate::typeset::images::pdf::tests::{one_page, opened, pdf_of};

/// A page of 200 by 100 points that draws `content`, with `more` in its
/// dictionary. `F1` is Helvetica, 10 points when `content` selects it so, and
/// `F2` is Helvetica with other glyphs at the codes of `A` to `C`: the
/// ligature "fi", "ffl" and a glyph of no known name.
fn page_with(content: &str, more: &str) -> Vec<u8> {
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] {more} /Contents 4 0 R \
             /Resources << /Font << /F1 5 0 R /F2 6 0 R >> >> >>"
        ),
        format!(
            "<< /Length {} >>\nstream\n{content}\nendstream",
            content.len()
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding << /Type /Encoding \
         /BaseEncoding /WinAnsiEncoding /Differences [65 /fi /ffl /g123] >> >>"
            .to_owned(),
    ];
    pdf_of(&objects)
}

/// The text of the page that draws `content`.
fn text_of(content: &str) -> PageText {
    opened(&page_with(content, "")).text(0)
}

/// `words` at 10 points, each at its place in points from the bottom left
/// corner, in this order.
fn at(words: &[(f32, f32, &str)]) -> String {
    let mut content = String::new();
    for (x, y, word) in words {
        content += &format!("BT /F1 10 Tf {x} {y} Td ({word}) Tj ET\n");
    }
    content
}

#[test]
fn a_page_of_one_line_is_that_line() {
    let page = text_of(&at(&[(20.0, 40.0, "The fox")]));
    assert_eq!(page.text, "The fox\n");
    assert_eq!(page.edges.len(), page.text.chars().count());
    assert_eq!(page.lines, [(52.0, 62.0)]);
    // "T" is 6.11 points wide.
    assert_eq!(page.edges[0], 20.0);
    assert!((page.edges[1] - 26.11).abs() < 0.01, "{:?}", page.edges);
}

#[test]
fn a_word_drawn_late_stays_in_its_line() {
    // "quick" is drawn after the rest, as a bold word is by some programs.
    let page = text_of(&at(&[
        (20.0, 40.0, "The"),
        (64.0, 40.0, "fox"),
        (20.0, 20.0, "jumps"),
        (39.0, 40.0, "quick"),
    ]));
    assert_eq!(page.text, "The quick fox\njumps\n");
    assert!(page.text.contains("The quick fox"));
}

#[test]
fn lines_are_in_the_order_of_their_first_drawn_glyphs() {
    let page = text_of(&at(&[(20.0, 20.0, "below"), (20.0, 40.0, "above")]));
    assert_eq!(page.text, "below\nabove\n");
}

#[test]
fn a_gap_wider_than_a_fraction_of_the_size_is_a_space() {
    // Helvetica's "a" is 5.56 points wide at 10 points: a gap of 0.14 of
    // the size, and one of 0.16.
    let page = text_of(&at(&[(20.0, 40.0, "a"), (26.96, 40.0, "a")]));
    assert_eq!(page.text, "aa\n");
    let page = text_of(&at(&[(20.0, 40.0, "a"), (27.16, 40.0, "a")]));
    assert_eq!(page.text, "a a\n");
}

#[test]
fn a_space_that_is_written_is_one_space() {
    let page = text_of(&at(&[(20.0, 40.0, " a   b ")]));
    assert_eq!(page.text, "a b\n");
}

#[test]
fn a_gap_wider_than_the_size_and_a_fifth_ends_a_line() {
    // A row of two columns at a time, as some files draw them.
    let page = text_of(&at(&[
        (10.0, 40.0, "left one"),
        (110.0, 40.0, "right one"),
        (10.0, 28.0, "left two"),
        (110.0, 28.0, "right two"),
    ]));
    assert_eq!(page.text, "left one\nright one\nleft two\nright two\n");
}

#[test]
fn a_column_drawn_whole_stays_whole() {
    let page = text_of(&at(&[
        (10.0, 40.0, "left one"),
        (10.0, 28.0, "left two"),
        (110.0, 40.0, "right one"),
        (110.0, 28.0, "right two"),
    ]));
    assert_eq!(page.text, "left one\nleft two\nright one\nright two\n");
}

#[test]
fn invisible_text_counts() {
    let page = text_of("BT /F1 10 Tf 3 Tr 20 40 Td (scanned) Tj ET");
    assert_eq!(page.text, "scanned\n");
}

#[test]
fn a_glyph_drawn_twice_in_one_place_is_one_character() {
    // Filled and stroked, and drawn again a little to the right for bold.
    let filled = text_of("BT /F1 10 Tf 2 Tr 20 40 Td (bold) Tj ET");
    assert_eq!(filled.text, "bold\n");
    let twice = text_of(&at(&[(20.0, 40.0, "bold"), (20.4, 40.0, "bold")]));
    assert_eq!(twice.text, "bold\n");
}

#[test]
fn ligatures_are_written_out_and_their_edges_shared_out() {
    let page = text_of("BT /F2 10 Tf 20 40 Td (ABx) Tj ET");
    assert_eq!(page.text, "fifflx\n");
    assert_eq!(page.edges.len(), 7);
    assert!(page.edges.is_sorted(), "{:?}", page.edges);
    assert!(page.edges[1] > page.edges[0]);
}

#[test]
fn a_glyph_of_no_known_character_keeps_its_word_together() {
    let page = text_of("BT /F2 10 Tf 20 40 Td (oCf) Tj ET");
    assert_eq!(page.text, "o\u{fffd}f\n");
    // A page of nothing else has no text.
    assert_eq!(
        text_of("BT /F2 10 Tf 20 40 Td (CC C) Tj ET"),
        PageText::default()
    );
}

#[test]
fn rotated_text_and_text_off_the_page_are_left_out() {
    let page = text_of(
        "BT /F1 10 Tf 0 1 -1 0 20 20 Tm (up) Tj ET\n\
         BT /F1 10 Tf 20 40 Td (kept) Tj ET\n\
         BT /F1 10 Tf 500 40 Td (away) Tj ET\n\
         BT /F1 10 Tf 20 500 Td (above) Tj ET",
    );
    assert_eq!(page.text, "kept\n");
}

#[test]
fn places_are_in_points_of_the_page_as_it_is_shown() {
    // Cropped by 10 points on the left and the bottom.
    let pdf = opened(&page_with(
        &at(&[(20.0, 40.0, "a")]),
        "/CropBox [10 10 200 100]",
    ));
    let page = pdf.text(0);
    assert_eq!(page.edges[0], 10.0);
    assert_eq!(page.lines, [(52.0, 62.0)]);
}

#[test]
fn the_box_of_a_word_is_around_it() {
    let page = text_of(&at(&[(20.0, 40.0, "a fox")]));
    let from = page.text.find("fox").unwrap();
    let boxes = page.boxes().of(from..from + 3);
    let [
        Piece {
            left,
            right,
            top,
            bottom,
        },
    ] = boxes[..]
    else {
        panic!("{boxes:?}");
    };
    // "a" and the space are 8.34 points, "fox" 13.34.
    assert!((left - 28.34).abs() < 0.01, "{left}");
    assert!((right - 41.68).abs() < 0.01, "{right}");
    assert_eq!((top, bottom), (52.0, 62.0));
}

#[test]
fn a_page_of_more_characters_than_the_limit_keeps_the_first_drawn() {
    let pdf = opened(&page_with(
        &at(&[(20.0, 20.0, "abc"), (20.0, 40.0, "def")]),
        "",
    ));
    let text = |most| read(&pdf.pdf.pages()[0], &pdf.settings, most).text;
    assert_eq!(text(4), "abc\nd\n");
    assert_eq!(text(MOST_CHARS), "abc\ndef\n");
}

#[test]
fn a_text_is_at_most_twice_its_glyphs() {
    // The worst case: each glyph kept brings a line break or a space.
    let glyphs: Vec<(f32, f32, &str)> = (0..50)
        .map(|n| (20.0 + 90.0 * (n % 2) as f32, 95.0 - 2.0 * n as f32, "a"))
        .collect();
    let spaced = "BT /F1 10 Tf 20 40 Td [(a) -300 (a) -300 (a) -300 (a)] TJ ET";
    let lines = opened(&page_with(&at(&glyphs), ""));
    let words = opened(&page_with(spaced, ""));
    for pdf in [lines, words] {
        let text = read(&pdf.pdf.pages()[0], &pdf.settings, 3).text;
        assert_eq!(text.chars().count(), 2 * 3, "{text:?}");
    }
    assert_eq!(MOST_TEXT, 2 * MOST_CHARS);
}

/// What every text holds: an edge for each character, in the page and never
/// going back within a line, and a top above a bottom, in the page, for each
/// line.
fn holds(page: &PageText, (width, height): (f32, f32)) {
    assert_eq!(page.edges.len(), page.text.chars().count());
    assert_eq!(page.lines.len(), page.text.matches('\n').count());
    assert!(page.text.is_empty() || page.text.ends_with('\n'));
    let inside = |at: f32, end: f32| at >= 0.0 && at <= end;
    assert!(
        page.edges.iter().all(|&at| inside(at, width)),
        "{:?}",
        page.edges
    );
    let mut edges = page.edges.iter();
    for line in page.text.split_terminator('\n') {
        let line: Vec<f32> = edges
            .by_ref()
            .take(line.chars().count() + 1)
            .copied()
            .collect();
        assert!(line.is_sorted(), "{line:?}");
    }
    for &(top, bottom) in &page.lines {
        assert!(
            inside(top, height) && inside(bottom, height) && top < bottom,
            "{top} {bottom}"
        );
    }
}

/// Numbers too large for an `f32`, and too large to square.
fn huge() -> [String; 2] {
    ["9".repeat(30), "9".repeat(60)]
}

#[test]
fn places_that_are_no_numbers_are_left_out() {
    for huge in huge() {
        for matrix in [
            format!("{huge} 0 0 1 0 0"),
            format!("1 0 0 {huge} 0 0"),
            format!("1 0 0 1 {huge} 0"),
            format!("1 0 0 1 -{huge} -{huge}"),
            format!("{huge} 0 0 {huge} 0 0"),
        ] {
            // Once and twice over, which passes the range of an `f64` too.
            for times in [1, 12] {
                let cm = format!("{matrix} cm ").repeat(times);
                let content = format!(
                    "q {cm}{} Q {}",
                    at(&[(20.0, 40.0, "far")]),
                    at(&[(20.0, 20.0, "near")])
                );
                let page = text_of(&content);
                holds(&page, (200.0, 100.0));
                assert!(page.text.ends_with("near\n"), "{matrix}: {:?}", page.text);
            }
        }
    }
}

#[test]
fn a_huge_scale_of_the_text_stays_in_the_page() {
    let page = text_of(
        "0.000001 0 0 0.000001 0 0 cm BT /F1 1 Tf 100000000 0 0 100000000 20000000 40000000 Tm (big big) Tj ET",
    );
    holds(&page, (200.0, 100.0));
    let page = text_of("BT /F1 10000000 Tf 0 0 Td (wide) Tj ET");
    holds(&page, (200.0, 100.0));
}

#[test]
fn glyphs_of_no_width_keep_their_order_and_have_no_box() {
    // Characters spaced back by their own width: they are all at one place.
    let page = text_of("BT /F1 10 Tf 0 Tz 20 40 Td (abc) Tj ET BT /F1 10 Tf 20 20 Td (d) Tj ET");
    holds(&page, (200.0, 100.0));
    let page = text_of("BT /F1 10 Tf -5.56 Tc 20 40 Td (aaa bbb) Tj ET");
    holds(&page, (200.0, 100.0));
}

/// A page of 200 by 100 points that draws `content` in `F1`, Helvetica whose
/// code of `A` stands for `controls` control characters.
fn page_of_long_mapping(content: &str, controls: usize) -> Vec<u8> {
    let cmap = format!(
        "begincmap 1 begincodespacerange <00> <FF> endcodespacerange \
         2 beginbfchar <41> <{}> <62> <0062> endbfchar endcmap",
        "0001".repeat(controls)
    );
    let stream = |of: &str| format!("<< /Length {} >>\nstream\n{of}\nendstream", of.len());
    pdf_of(&[
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Contents 4 0 R \
         /Resources << /Font << /F1 5 0 R >> >> >>"
            .to_owned(),
        stream(content),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /ToUnicode 6 0 R >>".to_owned(),
        stream(&cmap),
    ])
}

#[test]
fn a_long_mapping_that_adds_nothing_still_spends_the_limit() {
    let glyphs = "A".repeat(10);
    let content = at(&[(20.0, 60.0, &glyphs), (20.0, 40.0, "b")]);
    let pdf = opened(&page_of_long_mapping(&content, 100));
    let text = |most| read(&pdf.pdf.pages()[0], &pdf.settings, most).text;
    // Within the budget of work, the glyphs after them are read.
    assert_eq!(text(MOST_CHARS), "b\n");
    // 10 glyphs of 100 characters each are past that of 10 characters.
    assert_eq!(text(10), "");
}

#[test]
fn a_page_whose_box_is_refused_has_no_text() {
    for media_box in ["0 0 200 100000000", "0 0 100000000 100"] {
        let pdf = opened(&one_page(media_box, ""));
        assert!(pdf.size(0).is_err(), "{media_box}");
        assert_eq!(pdf.text(0), PageText::default(), "{media_box}");
    }
}
