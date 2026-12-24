use std::rc::Rc;

use super::*;
use crate::present::kitty::graphics;
use crate::present::sgr;
use crate::typeset::caps::{Carrier, Depth, Graphics, SixelGraphics};
use crate::typeset::reading::engine::RowLink;
use std::ops::Range;

fn link(columns: Range<u16>) -> RowLink {
    RowLink {
        columns,
        url: Rc::from("https://l.example/"),
        link: (0, 0),
    }
}

/// Writes row `row` of `line` to `out` as a caller that has no use for
/// the two parts apart does: the sends, then the cells.
fn row_in(writer: &mut Writer<'_>, line: &Line, row: u8, out: &mut Vec<u8>) -> io::Result<()> {
    let mut cells = Vec::new();
    writer.row(line, row, out, &mut cells)?;
    out.extend_from_slice(&cells);
    Ok(())
}

#[test]
fn a_row_gives_the_data_of_its_image_apart_from_its_cells() {
    let (line, images) = embedded(0, 1, Style::default());
    let caps = Capabilities::kitty(40);
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let mut writer = Writer::new(&images, &caps, Page::default(), &mut encoder);
    let (mut sends, mut cells) = (Vec::new(), Vec::new());
    writer.row(&line, 0, &mut sends, &mut cells).unwrap();
    let (sends, cells) = (
        String::from_utf8(sends).unwrap(),
        String::from_utf8(cells).unwrap(),
    );
    assert!(
        sends.starts_with("\x1b_G") && sends.contains("a=T"),
        "{sends:?}"
    );
    assert!(!sends.contains(graphics::PLACEHOLDER), "{sends:?}");
    assert!(
        !cells.contains("\x1b_G"),
        "no image data in the cells: {cells:?}"
    );
    assert!(cells.contains(graphics::PLACEHOLDER), "{cells:?}");
    // Held now: the second row has no sends.
    let (mut sends, mut cells) = (Vec::new(), Vec::new());
    writer.row(&line, 0, &mut sends, &mut cells).unwrap();
    assert!(sends.is_empty(), "{sends:?}");
}

#[test]
fn printed_rows_have_each_rows_sends_right_before_its_cells() {
    let (line, images) = embedded(0, 1, Style::default());
    let caps = Capabilities::kitty(40);
    let mut out = Vec::new();
    write(
        &[line],
        &images,
        &caps,
        &Sending::default(),
        Page::default(),
        &mut out,
    )
    .unwrap();
    let out = String::from_utf8(out).unwrap();
    let (data, text, cells) = (
        out.find("\x1b_G").unwrap(),
        out.find("ab").unwrap(),
        out.find(graphics::PLACEHOLDER).unwrap(),
    );
    assert!(data < text && text < cells, "{out:?}");
    assert_eq!(out.matches("a=T").count(), 1, "{out:?}");
}

#[test]
fn a_loading_band_is_sent_and_placed_among_the_cells() {
    let line = Line {
        loading: Some(Box::new(crate::typeset::style::Loading {
            key: "a.png".into(),
            above: 1,
            band: Some(crate::typeset::style::Band {
                columns: 4,
                indent: 0,
                low: false,
            }),
        })),
        ..Line::blank()
    };
    let caps = Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(40)
    };
    let images = Images::new();
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let mut writer = Writer::new(&images, &caps, Page::default(), &mut encoder);
    let (mut sends, mut cells) = (Vec::new(), Vec::new());
    writer.row(&line, 0, &mut sends, &mut cells).unwrap();
    assert!(sends.is_empty(), "{:?}", String::from_utf8_lossy(&sends));
    let cells = String::from_utf8(cells).unwrap();
    assert!(cells.starts_with("\x1b_G"), "{cells:?}");
    assert!(cells.contains("\x1b7"), "{cells:?}");
    assert!(writer.sent_image(), "a band that was sent counts as sent");
}

fn erased(page: Page, count: usize) -> String {
    let images = Images::new();
    let caps = Capabilities::kitty(40);
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let writer = Writer::new(&images, &caps, page, &mut encoder);
    let mut out = Vec::new();
    writer.erase_chars(count, &mut out).unwrap();
    String::from_utf8(out).unwrap()
}

#[test]
fn erase_chars_erases_in_the_page_background_and_leaves_the_default_style() {
    let page = Page {
        background: Some(Color::Rgb(1, 2, 3)),
        foreground: None,
    };
    assert_eq!(erased(page, 5), "\x1b[0;48;2;1;2;3m\x1b[5X\x1b[0m");
}

#[test]
fn erase_chars_without_a_page_colour_writes_only_the_erase() {
    assert_eq!(erased(Page::default(), 4), "\x1b[4X");
    assert_eq!(erased(Page::default(), 0), "");
}

fn erased_row(page: Page) -> String {
    let images = Images::new();
    let caps = Capabilities::kitty(40);
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let writer = Writer::new(&images, &caps, page, &mut encoder);
    let mut out = Vec::new();
    writer.erase_line(&mut out).unwrap();
    String::from_utf8(out).unwrap()
}

#[test]
fn erase_line_erases_the_row_in_the_page_background() {
    let page = Page {
        background: Some(Color::Rgb(1, 2, 3)),
        foreground: None,
    };
    assert_eq!(erased_row(page), "\x1b[0;48;2;1;2;3m\x1b[2K\x1b[0m");
    assert_eq!(erased_row(Page::default()), "\x1b[2K");
}

/// A sixel terminal whose erase keeps the pixels under erased cells, as
/// zellij's does.
fn sixel_keeping_pictures(width: u16) -> (Capabilities, Sending) {
    let sending = Sending {
        erase_keeps_sixel: true,
        ..Sending::default()
    };
    (Capabilities::sixel(width), sending)
}

fn erased_on(caps: &(Capabilities, Sending), page: Page, count: usize) -> String {
    let (caps, sending) = caps;
    let images = Images::new();
    let mut encoder = Encoder::with(*sending, caps);
    let writer = Writer::new(&images, caps, page, &mut encoder);
    let mut out = Vec::new();
    writer.erase_chars(count, &mut out).unwrap();
    String::from_utf8(out).unwrap()
}

fn erased_row_on(caps: &(Capabilities, Sending), page: Page) -> String {
    let (caps, sending) = caps;
    let images = Images::new();
    let mut encoder = Encoder::with(*sending, caps);
    let writer = Writer::new(&images, caps, page, &mut encoder);
    let mut out = Vec::new();
    writer.erase_line(&mut out).unwrap();
    String::from_utf8(out).unwrap()
}

#[test]
fn where_erased_cells_keep_pictures_erase_writes_spaces_and_restores_the_cursor() {
    let page = Page {
        background: Some(Color::Rgb(1, 2, 3)),
        foreground: None,
    };
    let caps = sixel_keeping_pictures(40);
    assert_eq!(
        erased_on(&caps, page, 5),
        "\x1b7\x1b[0;48;2;1;2;3m     \x1b[0m\x1b8"
    );
    assert_eq!(erased_on(&caps, Page::default(), 3), "\x1b7   \x1b8");
    assert_eq!(erased_on(&caps, Page::default(), 0), "");
}

#[test]
fn where_erased_cells_keep_pictures_erase_line_writes_the_row_in_spaces() {
    let page = Page {
        background: Some(Color::Rgb(1, 2, 3)),
        foreground: None,
    };
    let caps = sixel_keeping_pictures(40);
    // The row's last column is written last: the cursor then waits there
    // to wrap, and the restore after it puts the cursor back where it was.
    let spaces = " ".repeat(40);
    assert_eq!(
        erased_row_on(&caps, page),
        format!("\x1b7\r\x1b[0;48;2;1;2;3m{spaces}\x1b[0m\x1b8")
    );
    assert_eq!(
        erased_row_on(&caps, Page::default()),
        format!("\x1b7\r{spaces}\x1b8")
    );
}

#[test]
fn without_the_erase_fact_erase_keeps_the_erase_sequences() {
    let caps = (Capabilities::sixel(40), Sending::default());
    assert_eq!(erased_on(&caps, Page::default(), 4), "\x1b[4X");
    assert_eq!(erased_row_on(&caps, Page::default()), "\x1b[2K");
}

#[test]
fn a_row_that_reaches_the_window_edge_is_blanked_where_erases_keep_pictures() {
    let page = Page {
        background: Some(Color::Rgb(1, 2, 3)),
        foreground: None,
    };
    let line = Line::new(vec![Span::new("ab", Style::default())]);
    let images = Images::new();
    // Two cells are written; the other 38 of a 40-column window are blanked
    // rather than cleared to the end of the row, which keeps the pictures.
    let spaces = " ".repeat(38);
    let (caps, sending) = sixel_keeping_pictures(40);
    let out = String::from_utf8_lossy(&row_with(sending, &line, &images, &caps, page)).into_owned();
    assert!(!out.contains("\x1b[K"), "{out:?}");
    let blanked = format!("\x1b7\x1b[0;48;2;1;2;3m{spaces}\x1b[0m\x1b8");
    assert!(out.ends_with(&blanked), "{out:?}");
    // Without the fact the row ends with the clear, as it does now.
    let caps = Capabilities::sixel(40);
    let out = String::from_utf8_lossy(&row_of(&line, &images, &caps, page)).into_owned();
    assert!(out.ends_with("\x1b[K\x1b[0m"), "{out:?}");
}

#[test]
fn a_row_in_a_window_area_is_blanked_to_the_areas_edge_where_erases_keep_pictures() {
    let page = Page {
        background: Some(Color::Rgb(1, 2, 3)),
        foreground: None,
    };
    let line = Line::new(vec![Span::new("ab", Style::default())]);
    let images = Images::new();
    let (caps, sending) = sixel_keeping_pictures(40);
    let mut encoder = Encoder::with(sending, &caps);
    let mut writer = Writer::new(&images, &caps, page, &mut encoder);
    // The area is 20 columns wide in a window of 40, so 18 cells are left
    // after two.
    writer.edge(Some(Edge {
        columns: 20,
        window: true,
    }));
    let mut out = Vec::new();
    row_in(&mut writer, &line, 0, &mut out).unwrap();
    let out = String::from_utf8_lossy(&out).into_owned();
    let blanked = format!("\x1b7\x1b[0;48;2;1;2;3m{}\x1b[0m\x1b8", " ".repeat(18));
    assert!(out.ends_with(&blanked), "{out:?}");
}

#[test]
fn no_link_is_open_while_the_spaces_of_a_row_are_written() {
    let page = Page {
        background: Some(Color::Rgb(1, 2, 3)),
        foreground: None,
    };
    let linked = Style {
        link: Some(Rc::from("https://example.org/")),
        ..Style::default()
    };
    let line = Line::new(vec![Span::new("ab", linked)]);
    let images = Images::new();
    let (caps, sending) = sixel_keeping_pictures(40);
    let out = String::from_utf8_lossy(&row_with(sending, &line, &images, &caps, page)).into_owned();
    let close = out.find("\x1b]8;;\x1b\\").expect("link closes");
    let save = out.find("\x1b7").expect("spaces are written");
    assert!(close < save, "{out:?}");
}

#[test]
fn the_canvas_is_the_page_background_shown_and_the_cell_size() {
    let page = Page {
        background: Some(Color::Rgb(1, 2, 3)),
        foreground: None,
    };
    let shown = Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(40)
    };
    let hidden = Capabilities {
        color: false,
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(40)
    };
    let images = Images::new();
    let mut encoder = Encoder::with(Sending::default(), &shown);
    let writer = Writer::new(&images, &shown, page, &mut encoder);
    assert_eq!(
        writer.canvas(),
        Canvas {
            background: Some(Color::Rgb(1, 2, 3)),
            cell: Some((10, 20)),
        }
    );
    let mut encoder = Encoder::with(Sending::default(), &hidden);
    let writer = Writer::new(&images, &hidden, page, &mut encoder);
    assert_eq!(writer.canvas().background, None);
    assert_eq!(writer.canvas().cell, Some((10, 20)));
}

#[test]
fn a_row_that_sends_its_image_says_so_once() {
    let (line, images) = embedded(0, 1, Style::default());
    let caps = Capabilities::kitty(40);
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let mut writer = Writer::new(&images, &caps, Page::default(), &mut encoder);
    let mut out = Vec::new();
    row_in(&mut writer, &line, 0, &mut out).unwrap();
    assert!(writer.sent_image());
    assert!(!writer.sent_image());
    row_in(&mut writer, &line, 0, &mut out).unwrap();
    assert!(!writer.sent_image(), "the image is held: nothing is sent");
}

/// An image of `columns` × `rows` cells of 10 × 20 pixels, red above
/// and blue below, and its placement.
fn two_toned(columns: u16, rows: u16) -> (Images, Rc<crate::typeset::images::size::Placement>) {
    use crate::typeset::images::size::{Placement, Shows, Size};
    use crate::typeset::images::{ImageKey, Source};
    let (width, height) = (10 * u32::from(columns), 20 * u32::from(rows));
    let size = Size {
        width,
        height,
        columns,
        rows,
    };
    let pixels = image::RgbaImage::from_fn(width, height, |_, y| {
        image::Rgba(if y < height / 2 {
            [200, 0, 0, 255]
        } else {
            [0, 0, 200, 255]
        })
    });
    let mut images = Images::new();
    images.insert("s.png", Ok(Source::Raster((pixels).into())));
    let placement = Placement::block(ImageKey::from("s.png"), size, Shows::Image);
    (images, Rc::new(placement))
}

/// What a writer with `caps` writes for row `row` of `line`.
fn row_of(line: &Line, images: &Images, caps: &Capabilities, page: Page) -> Vec<u8> {
    row_with(Sending::default(), line, images, caps, page)
}

/// [`row_of`] for a terminal with the facts of `sending`.
fn row_with(
    sending: Sending,
    line: &Line,
    images: &Images,
    caps: &Capabilities,
    page: Page,
) -> Vec<u8> {
    let mut encoder = Encoder::with(sending, caps);
    let mut writer = Writer::new(images, caps, page, &mut encoder);
    let mut out = Vec::new();
    row_in(&mut writer, line, 0, &mut out).unwrap();
    out
}

#[test]
fn a_block_image_row_on_sixel_is_blank_cells_and_a_slice_between_saved_cursors() {
    use crate::present::sixel::{Options, Prepared};
    let (images, placement) = two_toned(3, 2);
    let caps = Capabilities::sixel(40);
    for image_row in 0..2 {
        let line = Line::image(Rc::clone(&placement), image_row);
        let out = row_of(&line, &images, &caps, Page::default());
        // The slice is the image's own row, one cell high.
        let pixels = image::RgbaImage::from_fn(30, 40, |_, y| {
            image::Rgba(if y < 20 {
                [200, 0, 0, 255]
            } else {
                [0, 0, 200, 255]
            })
        });
        let prepared = Prepared::new(&pixels, Options::new());
        let slice = prepared.slice(0, 20 * u32::from(image_row), 30, 20);
        let mut expected = b"\x1b7   \x1b8".to_vec();
        expected.extend_from_slice(&slice);
        expected.extend_from_slice(b"\x1b8\x1b[3C");
        assert_eq!(
            String::from_utf8_lossy(&out),
            String::from_utf8_lossy(&expected),
            "row {image_row}"
        );
    }
}

#[test]
fn printed_sixel_rows_are_written_one_row_up_from_the_bottom_of_the_screen() {
    // A sixel drawn on the last row scrolls the screen, and the saved
    // cursor then lies on the row below it: a newline and a step up
    // first leave the row clear of the bottom, whatever the cursor was.
    let (images, placement) = two_toned(3, 2);
    let caps = Capabilities::sixel(40);
    let lines = [
        Line::new(vec![Span::new("text", Style::default())]),
        Line::image(Rc::clone(&placement), 0),
        Line::image(Rc::clone(&placement), 1),
    ];
    let mut out = Vec::new();
    write(
        &lines,
        &images,
        &caps,
        &Sending::default(),
        Page::default(),
        &mut out,
    )
    .unwrap();
    let out = String::from_utf8_lossy(&out).replace('\x1b', "ESC ");
    assert!(out.starts_with("text\n"), "{out:?}");
    assert_eq!(out.matches("\nESC M").count(), 2, "{out:?}");
    assert!(out.contains("\nESC MESC 7"), "{out:?}");
    // Text rows are written as ever.
    let mut plain = Vec::new();
    write(
        &lines[..1],
        &images,
        &caps,
        &Sending::default(),
        Page::default(),
        &mut plain,
    )
    .unwrap();
    assert_eq!(plain, b"text\n");
}

/// kitty's capabilities in a window of 40 columns, for a terminal that
/// names itself `name`.
fn kitty_named(name: Option<&str>) -> Capabilities {
    let mut caps = Capabilities::kitty(40);
    if let Graphics::Kitty(kitty) = &mut caps.graphics {
        kitty.terminal = name.map(str::to_owned);
    }
    caps
}

/// The cells of row 1 of an image that name their position, in what is
/// written.
fn named_cells(out: &[u8]) -> usize {
    named_cells_of(out, 1)
}

/// The cells of row `row` of an image that name their position.
fn named_cells_of(out: &[u8], row: usize) -> usize {
    let whole = format!("{}{}", graphics::PLACEHOLDER, graphics::DIACRITICS[row]);
    String::from_utf8_lossy(out).matches(&whole).count()
}

#[test]
fn placeholders_are_short_where_the_terminal_takes_positions_from_the_left() {
    let (images, placement) = two_toned(3, 2);
    let line = Line::image(Rc::clone(&placement), 1);
    // kitty and Ghostty: the first cell names its position.
    for name in ["kitty(0.48.2)", "ghostty 1.1.3"] {
        let out = row_of(&line, &images, &kitty_named(Some(name)), Page::default());
        assert_eq!(
            named_cells(&out),
            1,
            "{name}: {:?}",
            String::from_utf8_lossy(&out)
        );
        assert_eq!(cells(&String::from_utf8_lossy(&out)), 3, "{name}");
    }
    // Another terminal, or one that names nothing: every cell does.
    for name in [None, Some("WezTerm 20240203-110809-5046fc22")] {
        let out = row_of(&line, &images, &kitty_named(name), Page::default());
        assert_eq!(named_cells(&out), 3, "{name:?}");
    }
}

#[test]
fn an_image_in_text_is_short_where_the_terminal_takes_positions_from_the_left() {
    let (line, images) = embedded(0, 1, Style::default());
    let caps = kitty_named(Some("ghostty 1.1.3"));
    let out = row_of(&line, &images, &caps, Page::default());
    let text = String::from_utf8_lossy(&out);
    // Its first cell names the position, the two after it do not.
    assert_eq!(named_cells_of(&out, 0), 1, "{text:?}");
    assert_eq!(cells(&text), 3, "{text:?}");
}

#[test]
fn printed_rows_have_their_placeholders_whole() {
    // Printed rows stay in the scrollback, which the terminal may wrap
    // anew; the cells at the start of a wrapped line then still name
    // their positions.
    let (images, placement) = two_toned(3, 2);
    let line = Line::image(Rc::clone(&placement), 1);
    let caps = kitty_named(Some("kitty(0.48.2)"));
    let mut out = Vec::new();
    write(
        &[line],
        &images,
        &caps,
        &Sending::default(),
        Page::default(),
        &mut out,
    )
    .unwrap();
    assert_eq!(named_cells(&out), 3, "{:?}", String::from_utf8_lossy(&out));
}

#[test]
fn a_row_to_be_drawn_over_has_its_placeholders_whole() {
    let (images, placement) = two_toned(3, 2);
    let line = Line::image(Rc::clone(&placement), 1);
    let caps = kitty_named(Some("kitty(0.48.2)"));
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let mut writer = Writer::new(&images, &caps, Page::default(), &mut encoder);
    writer.whole_placeholders(true);
    let mut out = Vec::new();
    row_in(&mut writer, &line, 0, &mut out).unwrap();
    assert_eq!(named_cells(&out), 3, "{:?}", String::from_utf8_lossy(&out));
}

#[test]
fn a_block_image_row_that_reaches_the_last_column_is_followed_by_nothing() {
    let (images, placement) = two_toned(3, 2);
    let line = Line::image(Rc::clone(&placement), 0);
    let page = Page {
        background: Some(Color::Rgb(1, 2, 3)),
        foreground: None,
    };
    // In a window of 3 columns the cells reach the last one: the step
    // past them stops there and a clear to the end of the row would
    // remove the last cell's pixels.
    let narrow = Capabilities::sixel(3);
    let out = String::from_utf8_lossy(&row_of(&line, &images, &narrow, page)).into_owned();
    let after = out.rsplit("\x1b\\").next().unwrap();
    assert_eq!(after, "\x1b8\x1b[0m", "{out:?}");
    // In a wider one the row is stepped over and cleared to its end.
    let wide = Capabilities::sixel(40);
    let out = String::from_utf8_lossy(&row_of(&line, &images, &wide, page)).into_owned();
    assert!(out.ends_with("\x1b8\x1b[3C\x1b[K\x1b[0m"), "{out:?}");
}

#[test]
fn a_sixel_reaches_the_last_column_of_its_area_not_only_of_the_window() {
    let (images, placement) = two_toned(3, 2);
    let line = Line::image(Rc::clone(&placement), 0);
    let page = Page {
        background: Some(Color::Rgb(1, 2, 3)),
        foreground: None,
    };
    let caps = Capabilities::sixel(40);
    let row_in_area = |edge| {
        let mut encoder = Encoder::with(Sending::default(), &caps);
        let mut writer = Writer::new(&images, &caps, page, &mut encoder);
        writer.edge(Some(edge));
        let mut out = Vec::new();
        row_in(&mut writer, &line, 0, &mut out).unwrap();
        String::from_utf8_lossy(&out).into_owned()
    };
    // An area of 3 columns in a window of 40: the cells reach its edge,
    // so nothing is written after them, not even the step past them,
    // which would stop on the last cell and remove its pixels.
    let out = row_in_area(Edge {
        columns: 3,
        window: false,
    });
    let after = out.rsplit("\x1b\\").next().unwrap();
    assert_eq!(after, "\x1b8\x1b[0m", "{out:?}");
    // An area of 10: the row is stepped over and the 7 cells left in the
    // area are erased, not cleared to the window's edge.
    let out = row_in_area(Edge {
        columns: 10,
        window: false,
    });
    assert!(
        out.ends_with("\x1b8\x1b[3C\x1b[0m\x1b[0;48;2;1;2;3m\x1b[7X\x1b[0m"),
        "{out:?}"
    );
    // The same area reaching the window's edge ends with the clear.
    let out = row_in_area(Edge {
        columns: 10,
        window: true,
    });
    assert!(out.ends_with("\x1b8\x1b[3C\x1b[K\x1b[0m"), "{out:?}");
}

#[test]
fn the_cells_under_a_sixel_row_are_blank_in_the_background_of_the_block() {
    let (images, placement) = two_toned(2, 1);
    let mut line = Line::image(placement, 0);
    line.image.as_mut().unwrap().background = Some(Color::Rgb(9, 8, 7));
    let out = row_of(&line, &images, &Capabilities::sixel(40), Page::default());
    let out = String::from_utf8_lossy(&out).into_owned();
    assert!(
        out.starts_with("\x1b[0;48;2;9;8;7m\x1b7  \x1b8\x1bP"),
        "{out:?}"
    );
}

#[test]
fn the_links_of_a_page_row_are_on_the_blank_cells_under_its_sixel() {
    let (images, placement) = two_toned(4, 1);
    let mut line = Line::image(placement, 0);
    line.image.as_mut().unwrap().links = vec![link(1..3)];
    let caps = Capabilities {
        hyperlinks: true,
        ..Capabilities::sixel(40)
    };
    let out = row_of(&line, &images, &caps, Page::default());
    let out = String::from_utf8_lossy(&out).into_owned();
    let cells = " \x1b]8;;https://l.example/\x1b\\  \x1b]8;;\x1b\\ ";
    assert!(
        out.starts_with(&format!("\x1b7{cells}\x1b8\x1bP")),
        "{out:?}"
    );
    // Without hyperlinks the cells are plain.
    let plain = row_of(&line, &images, &Capabilities::sixel(40), Page::default());
    assert!(String::from_utf8_lossy(&plain).starts_with("\x1b7    \x1b8"));
}

#[test]
fn a_row_wider_than_the_terminal_takes_is_drawn_as_tiles() {
    let (images, placement) = two_toned(5, 1);
    let line = Line::image(placement, 0);
    let mut caps = Capabilities::sixel(40);
    caps.graphics = crate::typeset::caps::Graphics::Sixel(crate::typeset::caps::SixelGraphics {
        max_width: 20,
        ..crate::typeset::caps::SixelGraphics::unknown(None)
    });
    let out = row_of(&line, &images, &caps, Page::default());
    let out = String::from_utf8_lossy(&out).into_owned();
    // Cells of 10 pixels: tiles of 2, 2 and 1 cells at their own offsets.
    assert_eq!(out.matches("\x1bP").count(), 3, "{out:?}");
    let starts: Vec<_> = out.split("\x1b8").collect();
    assert!(starts[1].starts_with("\x1bP"), "{out:?}");
    assert!(starts[2].starts_with("\x1b[2C\x1bP"), "{out:?}");
    assert!(starts[3].starts_with("\x1b[4C\x1bP"), "{out:?}");
    assert!(out.ends_with("\x1b8\x1b[5C"), "{out:?}");
}

/// The sixel of row `row` of the 30 x 20 `rows` pixels of `embedded`.
fn embedded_slice(row: u32) -> Vec<u8> {
    use crate::present::sixel::{Options, Prepared};
    let pixels = image::RgbaImage::from_pixel(30, 40, image::Rgba([9, 9, 9, 255]));
    Prepared::new(&pixels, Options::new()).slice(0, 20 * row, 30, 20)
}

#[test]
fn an_image_in_text_is_blank_cells_and_a_slice_between_saved_cursors_on_sixel() {
    let (line, images) = embedded(0, 2, Style::default());
    let caps = Capabilities::sixel(40);
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let mut writer = Writer::new(&images, &caps, Page::default(), &mut encoder);
    for row in 0..2u8 {
        let mut out = Vec::new();
        row_in(&mut writer, &line, row, &mut out).unwrap();
        // The first row has the text around the image; the next ones
        // step over it.
        let (before, after) = match row {
            0 => (b"ab".to_vec(), b"cd".to_vec()),
            _ => (b"\x1b[2C".to_vec(), Vec::new()),
        };
        let mut expected = before;
        expected.extend_from_slice(b"\x1b7   \x1b8");
        expected.extend_from_slice(&embedded_slice(u32::from(row)));
        expected.extend_from_slice(b"\x1b8\x1b[3C");
        expected.extend_from_slice(&after);
        assert_eq!(
            String::from_utf8_lossy(&out),
            String::from_utf8_lossy(&expected),
            "row {row}"
        );
        assert!(!writer.sent_image());
    }
}

#[test]
fn an_image_in_text_shows_its_rows_from_the_one_the_line_starts_at_on_sixel() {
    let (line, images) = embedded(1, 2, Style::default());
    let caps = Capabilities::sixel(40);
    let out = row_of(&line, &images, &caps, Page::default());
    let slice = embedded_slice(1);
    assert!(
        out.windows(slice.len()).any(|window| window == slice),
        "{:?}",
        String::from_utf8_lossy(&out)
    );
}

#[test]
fn the_blank_cells_under_an_image_in_text_have_the_style_of_its_span() {
    let style = Style {
        bg: Some(Color::Rgb(9, 8, 7)),
        underline: crate::typeset::color::Underline::Single,
        ..Style::default()
    };
    let (line, images) = embedded(0, 1, style);
    let out = row_of(&line, &images, &Capabilities::sixel(40), Page::default());
    let out = String::from_utf8_lossy(&out).into_owned();
    // Not underlined, and in the span's background.
    assert!(
        out.contains("ab\x1b[0;48;2;9;8;7m\x1b7   \x1b8\x1bP"),
        "{out:?}"
    );
}

#[test]
fn an_image_in_text_that_reaches_the_last_column_is_followed_by_nothing() {
    let (line, images) = embedded(0, 1, Style::default());
    // `ab` and three cells fill a window of 5 columns: nothing after
    // the slice, which would remove its last cell.
    let out = row_of(&line, &images, &Capabilities::sixel(5), Page::default());
    let out = String::from_utf8_lossy(&out).into_owned();
    let after = out.rsplit("\x1b\\").next().unwrap();
    assert_eq!(after, "\x1b8", "{out:?}");
    // In a window of 6 columns the cursor steps over the cells.
    let out = row_of(&line, &images, &Capabilities::sixel(6), Page::default());
    let out = String::from_utf8_lossy(&out).into_owned();
    assert!(out.ends_with("\x1b8\x1b[3Ccd"), "{out:?}");
}

#[test]
fn an_image_row_below_the_first_that_reaches_the_last_column_is_followed_by_nothing() {
    let (line, images) = embedded(0, 2, Style::default());
    let row_1 = |columns: u16| {
        let caps = Capabilities::sixel(columns);
        let mut encoder = Encoder::with(Sending::default(), &caps);
        let page = Page {
            background: Some(Color::Rgb(1, 2, 3)),
            foreground: None,
        };
        let mut writer = Writer::new(&images, &caps, page, &mut encoder);
        let mut out = Vec::new();
        row_in(&mut writer, &line, 1, &mut out).unwrap();
        String::from_utf8_lossy(&out).into_owned()
    };
    // Two cells of text and three of image fill 5 columns: nothing
    // after the slice, no step and no clear.
    let out = row_1(5);
    let after = out.rsplit("\x1b\\").next().unwrap();
    assert_eq!(after, "\x1b8\x1b[0m", "{out:?}");
    // In 6 columns the cursor steps over the cells and the text, and the
    // row is cleared.
    let out = row_1(6);
    assert!(out.ends_with("\x1b8\x1b[3C\x1b[2C\x1b[K\x1b[0m"), "{out:?}");
}

#[test]
fn a_printed_line_with_only_an_image_in_text_is_written_one_row_up() {
    let (line, images) = embedded(0, 1, Style::default());
    let caps = Capabilities::sixel(40);
    let mut out = Vec::new();
    write(
        &[line],
        &images,
        &caps,
        &Sending::default(),
        Page::default(),
        &mut out,
    )
    .unwrap();
    let out = String::from_utf8_lossy(&out).replace('\x1b', "ESC ");
    assert!(out.starts_with("\nESC M"), "{out:?}");
    assert_eq!(out.matches("\nESC M").count(), 1, "{out:?}");
}

#[test]
fn printed_sixel_rows_make_room_for_two_rows_where_the_terminal_pads_the_picture() {
    // zellij grows a sixel to whole bands of six pixels and moves the cursor
    // two rows below it: the room is two newlines and two steps up.
    let (images, placement) = two_toned(3, 2);
    let caps = Capabilities::sixel(40);
    let sending = Sending {
        pads_sixel_to_bands: true,
        ..Sending::default()
    };
    let lines = [
        Line::new(vec![Span::new("text", Style::default())]),
        Line::image(Rc::clone(&placement), 0),
    ];
    let mut out = Vec::new();
    write(&lines, &images, &caps, &sending, Page::default(), &mut out).unwrap();
    let out = String::from_utf8_lossy(&out).replace('\x1b', "ESC ");
    assert!(out.starts_with("text\n\n\nESC MESC MESC 7"), "{out:?}");
}

#[test]
fn sixel_writes_nothing_to_delete_or_to_send_again() {
    let (images, placement) = two_toned(3, 1);
    let line = Line::image(placement, 0);
    let caps = Capabilities::sixel(40);
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let mut writer = Writer::new(&images, &caps, Page::default(), &mut encoder);
    let mut out = Vec::new();
    row_in(&mut writer, &line, 0, &mut out).unwrap();
    assert!(!writer.sent_image());
    // The image goes when no line places it, and what is lost is not
    // sent again: the next row is drawn from its cache all the same.
    writer.encoder.keep(&[], &caps);
    writer.lost();
    let mut deleted = Vec::new();
    writer.delete_unused(&mut deleted).unwrap();
    assert!(deleted.is_empty(), "{deleted:?}");
}

#[test]
fn the_colour_under_a_sixel_is_the_one_the_cells_show() {
    let (images, _) = two_toned(1, 1);
    let shown = |caps: &Capabilities, page: Option<Color>, under: Option<Color>| {
        let page = Page {
            background: page,
            foreground: None,
        };
        let mut encoder = Encoder::with(Sending::default(), caps);
        Writer::new(&images, caps, page, &mut encoder).shown(under)
    };
    let page = Some(Color::Rgb(10, 20, 30));
    let approximated = Capabilities {
        colours: Depth::C256,
        ..Capabilities::sixel(40)
    };
    // Written in 24 bits, the colour is exact; in 256 colours it is the
    // palette entry the terminal shows for it.
    assert_eq!(
        shown(&Capabilities::sixel(40), page, None),
        Some([10, 20, 30])
    );
    let entry = match Color::xterm(sgr::nearest_256([10, 20, 30])) {
        Color::Rgb(r, g, b) => [r, g, b],
        Color::Palette(_) => unreachable!(),
    };
    assert_ne!(entry, [10, 20, 30]);
    assert_eq!(shown(&approximated, page, None), Some(entry));
    // A block's own colour is above the page's.
    let tint = Some(Color::Rgb(90, 80, 70));
    assert_eq!(
        shown(&Capabilities::sixel(40), page, tint),
        Some([90, 80, 70])
    );
    // With no page colour the terminal's own shows, as it is.
    let terminal = Capabilities {
        background: Some(Color::Rgb(5, 6, 7)),
        ..approximated.clone()
    };
    assert_eq!(shown(&terminal, None, None), Some([5, 6, 7]));
    assert_eq!(shown(&approximated, None, None), None);
    // Without colours nothing is known.
    let mono = Capabilities {
        color: false,
        ..terminal
    };
    assert_eq!(shown(&mono, page, tint), None);
}

use crate::typeset::size::{Fraction, VerticalAlign};

#[test]
fn empty_scaled_line_does_not_step_over_anything() {
    let scaled = Style {
        size: TextSize::new(2).unwrap(),
        ..Style::default()
    };
    let line = Line::new(vec![Span::new("", scaled)]);
    let mut out = Vec::new();
    write(
        &[line],
        &Images::new(),
        &Capabilities::kitty(20),
        &Sending::default(),
        Page {
            background: Some(Color::Rgb(0, 0, 0)),
            ..Page::default()
        },
        &mut out,
    )
    .unwrap();
    let out = String::from_utf8(out).unwrap();
    assert!(!out.contains("\x1b[0C"), "{out:?}");
}

#[test]
fn a_line_is_as_tall_as_its_tallest_span() {
    let scaled = Style {
        size: TextSize::new(2).unwrap(),
        ..Style::default()
    };
    let line = Line {
        trail: vec![Span::new("|", Style::default())],
        ..Line::new(vec![
            Span::new("Big", scaled),
            Span::new(" small", Style::default()),
        ])
    };
    let caps = Capabilities::kitty(40);
    assert_eq!(rows(&line, &caps), 2);
    assert_eq!(rows(&line, &Capabilities::plain(40)), 1);
    let mut out = Vec::new();
    write(
        &[line],
        &Images::new(),
        &caps,
        &Sending::default(),
        Page::default(),
        &mut out,
    )
    .unwrap();
    let out = String::from_utf8(out).unwrap();
    let rows: Vec<&str> = out.split_terminator('\n').collect();
    assert_eq!(
        rows,
        ["\x1b]66;s=2;Big\x1b\\ small|", "\x1b[12C|"],
        "{out:?}"
    );
}

#[test]
fn steps_over_text_at_a_fraction_as_it_is_packed() {
    let fraction = Fraction::new(7, 8).unwrap();
    let size = TextSize::new(2)
        .unwrap()
        .with_fraction(fraction, VerticalAlign::Top);
    let line = Line {
        trail: vec![Span::new("|", Style::default())],
        ..Line::new(vec![Span::new(
            "abcdefgh",
            Style {
                size,
                ..Style::default()
            },
        )])
    };
    let mut out = Vec::new();
    let caps = Capabilities::kitty(40);
    write(
        &[line],
        &Images::new(),
        &caps,
        &Sending::default(),
        Page::default(),
        &mut out,
    )
    .unwrap();
    let out = String::from_utf8(out).unwrap();
    let rows: Vec<&str> = out.split_terminator('\n').collect();
    // Eight characters at 7/8 of scale 2 take 14 cells.
    assert_eq!(
        rows,
        ["\x1b]66;s=2:n=7:d=8:w=7;abcdefgh\x1b\\|", "\x1b[14C|"],
        "{out:?}"
    );
}

/// A line `ab`, an image three columns wide and `rows` rows high that
/// the line shows from image row `row`, and `cd`.
fn embedded(row: u16, rows: u16, style: Style) -> (Line, Images) {
    use crate::typeset::images::size::{Placement, Shows, Size};
    use crate::typeset::images::{ImageKey, Source};
    use crate::typeset::style::Embed;
    let size = Size {
        width: 30,
        height: 20 * u32::from(rows),
        columns: 3,
        rows,
    };
    let placement = Placement::block(ImageKey::from("e.png"), size, Shows::Image);
    let mut images = Images::new();
    let pixels =
        image::RgbaImage::from_pixel(30, 20 * u32::from(rows), image::Rgba([9, 9, 9, 255]));
    images.insert("e.png", Ok(Source::Raster((pixels).into())));
    let embed = Embed::new(Rc::new(placement), row, rows);
    let spans = vec![
        Span::new("ab", Style::default()),
        Span::embed("alt", style, embed),
        Span::new("cd", Style::default()),
    ];
    (Line::new(spans), images)
}

/// The rows the line is written as, without the image's transmission.
fn written(line: Line, images: &Images, page: Page) -> Vec<String> {
    let mut out = Vec::new();
    let caps = Capabilities::kitty(40);
    write(&[line], images, &caps, &Sending::default(), page, &mut out).unwrap();
    let mut out = String::from_utf8(out).unwrap();
    // Without the graphics commands that send the image.
    while let Some(start) = out.find("\x1b_G") {
        let end = out[start..]
            .find("\x1b\\")
            .map_or(out.len(), |end| start + end + 2);
        out.replace_range(start..end, "");
    }
    out.split_terminator('\n').map(str::to_owned).collect()
}

fn cells(row: &str) -> usize {
    row.matches(graphics::PLACEHOLDER).count()
}

#[test]
fn an_embed_is_the_placeholders_of_its_image_between_the_text_around_it() {
    let (line, images) = embedded(0, 1, Style::default());
    let rows = written(line, &images, Page::default());
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert_eq!(cells(row), 3, "{row:?}");
    let first = row.find(graphics::PLACEHOLDER).expect("placeholders");
    let last = row.rfind(graphics::PLACEHOLDER).expect("placeholders");
    assert!(
        row[..first].ends_with("ab") || row[..first].contains("ab"),
        "{row:?}"
    );
    assert!(row[last..].contains("cd"), "{row:?}");
    assert!(!row.contains("alt"), "{row:?}");
}

#[test]
fn a_line_of_two_rows_writes_the_next_image_row_over_the_cells_of_each_embed() {
    let (line, images) = embedded(0, 2, Style::default());
    let rows = written(line, &images, Page::default());
    assert_eq!(rows.len(), 2);
    let diacritic = |row: usize| graphics::DIACRITICS[row];
    let first = format!("{}{}", graphics::PLACEHOLDER, diacritic(0));
    let second = format!("{}{}", graphics::PLACEHOLDER, diacritic(1));
    assert!(
        rows[0].contains(&first) && !rows[0].contains(&second),
        "{rows:?}"
    );
    assert_eq!(cells(&rows[1]), 3, "{rows:?}");
    assert!(
        rows[1].contains(&second) && !rows[1].contains(&first),
        "{rows:?}"
    );
    // The text before it is stepped over, not written.
    assert!(rows[1].starts_with("\x1b[2C"), "{rows:?}");
    assert!(!rows[1].contains("ab"), "{rows:?}");
}

#[test]
fn a_split_line_shows_the_image_row_its_embed_says() {
    let (line, images) = embedded(2, 1, Style::default());
    let rows = written(line, &images, Page::default());
    assert_eq!(rows.len(), 1);
    let third = format!("{}{}", graphics::PLACEHOLDER, graphics::DIACRITICS[2]);
    assert_eq!(rows[0].matches(&third).count(), 3, "{rows:?}");
}

#[test]
fn an_embed_in_a_link_is_inside_the_run_of_the_link() {
    let style = Style {
        link: Some(Rc::from("https://example.org/")),
        underline: Underline::Single,
        ..Style::default()
    };
    let (line, images) = embedded(0, 1, style);
    let rows = written(line, &images, Page::default());
    let row = &rows[0];
    let open = row
        .find("\x1b]8;;https://example.org/\x1b\\")
        .expect("link opens");
    let first = row.find(graphics::PLACEHOLDER).expect("placeholders");
    let last = row.rfind(graphics::PLACEHOLDER).expect("placeholders");
    let close = row[last..].find("\x1b]8;;\x1b\\").expect("link closes") + last;
    assert!(open < first && last < close, "{row:?}");
    // No underline behind the placeholders.
    let before = &row[open..first];
    assert!(!before.contains("4m") && !before.contains(";4"), "{row:?}");
}

#[test]
fn text_of_the_normal_size_with_a_background_is_blank_on_the_rows_below_the_first() {
    // A marker in an alert, beside a line of two rows.
    let (mut line, images) = embedded(0, 2, Style::default());
    let tint = Style {
        bg: Some(Color::Rgb(1, 2, 3)),
        ..Style::default()
    };
    line.spans[0] = Span::new("ab", tint);
    let rows = written(line, &images, Page::default());
    assert_eq!(rows.len(), 2);
    let blank = rows[1].find("  ").expect("two blanks");
    assert!(rows[1][..blank].contains("48;2;1;2;3"), "{rows:?}");
    assert!(
        rows[1].find(graphics::PLACEHOLDER).unwrap() > blank,
        "{rows:?}"
    );
}

#[test]
fn an_embed_has_the_background_of_its_span() {
    let style = Style {
        bg: Some(Color::Rgb(1, 2, 3)),
        ..Style::default()
    };
    let (line, images) = embedded(0, 1, style);
    let rows = written(line, &images, Page::default());
    let row = &rows[0];
    let first = row.find(graphics::PLACEHOLDER).expect("placeholders");
    assert!(row[..first].contains("48;2;1;2;3"), "{row:?}");
}

#[test]
fn a_band_is_placed_where_its_line_says_without_moving_the_cursor() {
    use crate::typeset::style::{Band, Loading};

    // High on a blank line, six cells in, and low over a line of text.
    let high = Line {
        loading: Some(Box::new(Loading {
            key: "a.png".into(),
            above: 1,
            band: Some(Band {
                columns: 4,
                indent: 6,
                low: false,
            }),
        })),
        ..Line::blank()
    };
    let low = Line {
        loading: Some(Box::new(Loading {
            key: "b.png".into(),
            above: 0,
            band: Some(Band {
                columns: 4,
                indent: 0,
                low: true,
            }),
        })),
        ..Line::new(vec![Span::new("code", Style::default())])
    };
    let caps = Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(40)
    };
    let images = Images::new();
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let mut writer = Writer::new(&images, &caps, Page::default(), &mut encoder);
    let mut out = Vec::new();
    row_in(&mut writer, &high, 0, &mut out).unwrap();
    row_in(&mut writer, &low, 0, &mut out).unwrap();
    let out = String::from_utf8(out).unwrap();
    let id = (out.split("\x1b_Ga=t,q=2,f=32,o=z,i=").nth(1))
        .and_then(|rest| rest.split(',').next())
        .unwrap();
    // A sixth of the 20-pixel cell down, and three pixels ending two
    // above its bottom.
    let place = |down: u16| format!("\x1b_Ga=p,q=2,i={id},C=1,Y={down},z=1\x1b\\");
    let high = format!("\x1b7\x1b[6C{}\x1b8", place(3));
    let low = format!("\x1b7{}\x1b8code", place(15));
    assert!(out.contains(&high), "{out:?}");
    assert!(out.contains(&low), "{out:?}");
}

#[test]
fn an_underline_colour_needs_styled_underlines_and_colours() {
    let style = Style {
        underline: Underline::Dashed,
        underline_color: Some(Color::Palette(8)),
        ..Style::default()
    };
    let mut caps = Capabilities::kitty(10);
    assert_eq!(sgr_codes(&style, &caps), ["4:5", "58;5;8"]);
    caps.styled_underlines = false;
    assert_eq!(sgr_codes(&style, &caps), ["4"]);
    caps = Capabilities::kitty(10);
    caps.color = false;
    assert_eq!(sgr_codes(&style, &caps), ["4:5"]);
}

#[test]
fn underline_styles_follow_their_own_capability() {
    let styled = Capabilities {
        styled_underlines: true,
        ..Capabilities::ansi(20)
    };
    assert_eq!(underline_code(Underline::Dotted, &styled), Some("4:4"));
    let single = Capabilities {
        styled_underlines: false,
        ..Capabilities::kitty(20)
    };
    assert_eq!(underline_code(Underline::Dotted, &single), Some("4"));
    assert_eq!(underline_code(Underline::None, &single), None);
}

#[test]
fn maps_palette_colours_to_short_codes() {
    assert_eq!(color_code(Color::Palette(4), 30, false), "34");
    assert_eq!(color_code(Color::Palette(8), 30, false), "90");
    assert_eq!(color_code(Color::Palette(200), 40, false), "48;5;200");
}

#[test]
fn the_band_goes_a_sixth_down_a_blank_line_or_over_the_bottom_of_a_full_one() {
    assert_eq!(band_offset(24, false), 4);
    // Its three pixels end two above the bottom of a 24-pixel cell.
    assert_eq!(band_offset(24, true), 19);
    assert_eq!(band_offset(2, true), 0);
    assert_eq!(band_offset(2, false), 0);
}

#[test]
fn approximates_rgb_without_truecolor() {
    assert_eq!(color_code(Color::Rgb(255, 0, 0), 30, true), "38;2;255;0;0");
    assert_eq!(color_code(Color::Rgb(255, 0, 0), 30, false), "38;5;196");
    assert_eq!(color_code(Color::Rgb(0, 0, 0), 30, false), "38;5;16");
    // Dark grey goes to the grey ramp, not to a dark teal in the cube.
    assert_eq!(color_code(Color::Rgb(43, 48, 59), 40, false), "48;5;236");
}

#[test]
fn the_bytes_of_bands_placed_over_their_rows() {
    use crate::typeset::style::{Band, Loading};

    let banded = |indent: usize, low: bool, text: &str| Line {
        loading: Some(Box::new(Loading {
            key: "a.png".into(),
            above: 1,
            band: Some(Band {
                columns: 4,
                indent,
                low,
            }),
        })),
        ..Line::new(vec![Span::new(text, Style::default())])
    };
    let caps = Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(40)
    };
    let images = Images::new();
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let mut writer = Writer::new(&images, &caps, Page::default(), &mut encoder);
    let mut out = Vec::new();
    row_in(&mut writer, &banded(6, false, ""), 0, &mut out).unwrap();
    row_in(&mut writer, &banded(0, true, "code"), 0, &mut out).unwrap();
    let out = String::from_utf8(out).unwrap();
    let escaped: Vec<String> = (out.split('\x1b'))
        .filter(|piece| !piece.is_empty())
        .map(|piece| format!("ESC{}", piece.escape_debug()))
        .collect();
    insta::assert_snapshot!(escaped.join("\n"));
}

#[test]
fn a_row_of_a_picture_kiri_redraws_tells_the_frame_so_and_a_still_does_not() {
    use crate::typeset::caps::Playback;
    use crate::typeset::images::animation::{Animation, Frame, Plays};
    use crate::typeset::images::{ImageKey, Source};
    use std::time::Duration;
    let (line, mut images) = embedded(0, 1, Style::default());
    let frames = (0..2u8)
        .map(|n| Frame {
            image: image::RgbaImage::from_pixel(30, 20, image::Rgba([n * 90, 0, 0, 255])),
            gap: Duration::from_millis(100),
        })
        .collect();
    let animation = Animation {
        frames,
        plays: Plays::Forever,
        over_budget: false,
    };
    let caps = |playback| Capabilities {
        playback,
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(40)
    };
    let drawn = |images: &Images, playback, state| {
        let caps = caps(playback);
        let mut encoder = Encoder::with(Sending::default(), &caps);
        if let Some(state) = state {
            encoder.show_marks([(ImageKey::from("e.png"), state)].into());
        }
        let mut writer = Writer::new(images, &caps, Page::default(), &mut encoder);
        row_in(&mut writer, &line, 0, &mut Vec::new()).unwrap();
        writer.redrawn()
    };
    let still = drawn(&images, Playback::Redraw, None);
    assert!(!still, "a still image");
    images.insert("e.png", Ok(Source::Animated(Arc::new(animation))));
    let playing = drawn(&images, Playback::Redraw, Some(State::Playing));
    assert!(playing, "a picture playing by redraw");
    assert!(!drawn(&images, Playback::Terminal, Some(State::Playing)));
    assert!(!drawn(&images, Playback::Redraw, Some(State::Stopped)));
}

#[test]
fn tiles_kept_back_come_with_their_columns_in_the_line() {
    // A picture of 3 cells in 10-pixel tiles at the 2nd cell of a line with
    // text before it: the tiles of the cells are at the picture's column
    // and their own offsets, the cells themselves blank.
    let (line, images) = embedded(0, 2, Style::default());
    let caps = Capabilities {
        graphics: Graphics::Sixel(SixelGraphics {
            max_width: 10,
            ..SixelGraphics::unknown(None)
        }),
        carrier: Carrier::tmux_at(1, 1),
        ..Capabilities::sixel(40)
    };
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let mut writer = Writer::new(&images, &caps, Page::default(), &mut encoder);
    let mut out = Vec::new();
    row_in(&mut writer, &line, 0, &mut out).unwrap();
    assert_eq!(String::from_utf8_lossy(&out), "ab\x1b7   \x1b8\x1b[3Ccd");
    let columns: Vec<u16> = writer.pieces().iter().map(|tile| tile.column).collect();
    assert_eq!(columns, [2, 3, 4]);
    assert!(
        writer
            .pieces()
            .iter()
            .all(|tile| tile.bytes.starts_with(b"\x1bP"))
    );
    // The next row steps over the text, and has its own tiles; none stay
    // from the row before.
    let mut out = Vec::new();
    row_in(&mut writer, &line, 1, &mut out).unwrap();
    assert_eq!(String::from_utf8_lossy(&out), "\x1b[2C\x1b7   \x1b8\x1b[3C");
    assert_eq!(writer.pieces().len(), 3);
    // Text only: none.
    row_in(
        &mut writer,
        &Line::new(vec![Span::new("x", Style::default())]),
        0,
        &mut Vec::new(),
    )
    .unwrap();
    assert!(writer.pieces().is_empty());
}

#[test]
fn a_block_image_row_keeps_its_tiles_at_the_columns_after_the_text_before_it() {
    let (images, placement) = two_toned(3, 2);
    let caps = Capabilities {
        carrier: Carrier::tmux_at(1, 1),
        ..Capabilities::sixel(40)
    };
    let mut line = Line::image(Rc::clone(&placement), 0);
    line.lead = vec![Span::new("> ", Style::default())];
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let mut writer = Writer::new(&images, &caps, Page::default(), &mut encoder);
    let mut out = Vec::new();
    row_in(&mut writer, &line, 0, &mut out).unwrap();
    assert_eq!(out, b"> \x1b7   \x1b8\x1b[3C");
    assert_eq!(writer.pieces().len(), 1);
    assert_eq!(writer.pieces()[0].column, 2);
}

#[test]
fn kitty_keeps_no_tiles_back_behind_tmux_and_sixel_none_outside_it() {
    let (images, placement) = two_toned(3, 2);
    let kitty = Capabilities {
        carrier: Carrier::tmux_at(1, 1),
        ..Capabilities::kitty(40)
    };
    let line = Line::image(Rc::clone(&placement), 0);
    for caps in [kitty, Capabilities::sixel(40)] {
        let mut encoder = Encoder::with(Sending::default(), &caps);
        let mut writer = Writer::new(&images, &caps, Page::default(), &mut encoder);
        row_in(&mut writer, &line, 0, &mut Vec::new()).unwrap();
        assert!(writer.pieces().is_empty(), "{caps:?}");
    }
}

#[test]
fn the_digest_of_tiles_is_the_same_for_the_same_tiles_and_zero_for_none() {
    let tile = |column, byte| LinePiece {
        column,
        bytes: vec![byte],
        away: Vec::new(),
        shows: None,
    };
    assert_eq!(LinePiece::digest(&[]), 0);
    let a = [tile(1, 1), tile(2, 2)];
    assert_eq!(LinePiece::digest(&a), LinePiece::digest(&a.clone()));
    assert_ne!(
        LinePiece::digest(&a),
        LinePiece::digest(&[tile(1, 1), tile(3, 2)])
    );
    assert_ne!(
        LinePiece::digest(&a),
        LinePiece::digest(&[tile(1, 1), tile(2, 9)])
    );
}

#[test]
fn a_piece_that_is_taken_away_differently_is_another_piece() {
    let piece = |away: &[u8]| LinePiece {
        column: 1,
        bytes: vec![1],
        away: away.to_vec(),
        shows: None,
    };
    assert_ne!(
        LinePiece::digest(&[piece(b"")]),
        LinePiece::digest(&[piece(b"d")])
    );
}

#[test]
fn a_kept_piece_lies_in_the_line_at_the_row_s_column_and_keeps_its_away() {
    let kept = Kept {
        offset: 2,
        bytes: b"put".to_vec(),
        away: b"del".to_vec(),
        shows: None,
    };
    assert_eq!(
        LinePiece::of(kept, 3),
        LinePiece {
            column: 5,
            bytes: b"put".to_vec(),
            away: b"del".to_vec(),
            shows: None,
        }
    );
}

/// What a piece of image `image` shows over its row, in frame `frame`.
fn crop(image: u32, frame: Option<u32>) -> Crop {
    Crop {
        image: Identity::new(image),
        x: 0,
        y: 20,
        width: 30,
        height: 20,
        columns: 3,
        frame,
    }
}

#[test]
fn a_kept_piece_that_says_what_it_shows_says_it_in_the_line_too() {
    let kept = Kept {
        offset: 1,
        bytes: Vec::new(),
        away: Vec::new(),
        shows: Some(crop(7, None)),
    };
    assert_eq!(LinePiece::of(kept, 2).shows, Some(crop(7, None)));
}

#[test]
fn pieces_without_bytes_are_told_apart_by_what_they_show_and_its_frame() {
    let piece = |shows| LinePiece {
        column: 1,
        bytes: Vec::new(),
        away: Vec::new(),
        shows: Some(shows),
    };
    let still = LinePiece::digest(&[piece(crop(7, None))]);
    assert_eq!(still, LinePiece::digest(&[piece(crop(7, None))]));
    assert_ne!(still, LinePiece::digest(&[piece(crop(8, None))]));
    // A frame that kiri draws again is a change of the row.
    let first = LinePiece::digest(&[piece(crop(7, Some(0)))]);
    assert_ne!(still, first);
    assert_ne!(first, LinePiece::digest(&[piece(crop(7, Some(1)))]));
}

/// A printed document with two copies of one image, the second indented,
/// through the placed adapter, as the escapes the terminal gets.
fn printed_placed_copies(next: &mut u32) -> Vec<String> {
    use crate::present::chosen::Chosen;
    use crate::present::kitty::placed::Placed;
    let (images, placement) = two_toned(2, 2);
    let text = Line::new(vec![Span::new("text", Style::default())]);
    let mut lines = vec![text];
    lines.extend((0..2).map(|row| Line::image(Rc::clone(&placement), row)));
    lines.extend((0..2).map(|row| Line {
        lead: vec![Span::new("   ", Style::default())],
        ..Line::image(Rc::clone(&placement), row)
    }));
    let caps = Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(40)
    };
    let encoder = Encoder::with_adapter(
        Sending::default(),
        Chosen::Placed(Placed::new(Sending::default())),
    );
    let mut out = Vec::new();
    write_through(
        encoder,
        &lines,
        &images,
        &caps,
        next,
        Page::default(),
        &mut out,
    )
    .unwrap();
    let escaped = String::from_utf8_lossy(&out)
        .replace('\x1b', "ESC")
        .replace('\r', "CR");
    escaped.split('\n').map(str::to_owned).collect()
}

/// The numbers `p=` of the placements in `rows`.
fn numbers_of(rows: &[String]) -> Vec<String> {
    rows.iter()
        .flat_map(|row| row.split("ESC_G"))
        .filter(|part| part.starts_with("a=p"))
        .map(|part| {
            part.split(',')
                .find(|k| k.starts_with("p="))
                .unwrap()
                .to_owned()
        })
        .collect()
}

#[test]
fn runs_that_print_one_image_do_not_place_it_under_the_same_numbers() {
    let a = numbers_of(&printed_placed_copies(&mut 1_000_000));
    let b = numbers_of(&printed_placed_copies(&mut 2_000_000));
    assert_eq!(a, ["p=1000001", "p=1000002", "p=1000003", "p=1000004"]);
    assert_ne!(a, b);
    // The count wraps past the largest number and never gives 0.
    let wrapped = numbers_of(&printed_placed_copies(&mut (u32::MAX - 1)));
    assert_eq!(wrapped, ["p=4294967295", "p=1", "p=2", "p=3"]);
}

#[test]
fn two_files_of_one_run_place_one_image_under_different_numbers() {
    // One counter goes through the files of a run, as `print_files` does.
    let mut next = 0;
    let first = numbers_of(&printed_placed_copies(&mut next));
    let second = numbers_of(&printed_placed_copies(&mut next));
    assert_eq!(first, ["p=1", "p=2", "p=3", "p=4"]);
    assert_eq!(second, ["p=5", "p=6", "p=7", "p=8"]);
    assert_eq!(next, 8);
}

#[test]
fn printed_pieces_come_after_their_row_back_at_their_column_under_new_numbers() {
    let rows = printed_placed_copies(&mut 0);
    let placing = |row: &str| -> Vec<String> {
        row.split("ESC_G")
            .filter(|part| part.starts_with("a=p"))
            .map(|part| {
                part.split(',')
                    .find(|k| k.starts_with("p="))
                    .unwrap()
                    .to_owned()
            })
            .collect()
    };
    let numbers: Vec<_> = rows.iter().map(|row| placing(row)).collect();
    assert_eq!(
        numbers,
        [
            vec![],
            vec!["p=1".to_owned()],
            vec!["p=2".into()],
            vec!["p=3".into()],
            vec!["p=4".into()],
            vec![]
        ],
        "{rows:#?}"
    );
    // Back at the column: the first copy at the row's start, the second
    // three cells in.
    assert!(rows[1].contains("CRESC_Ga=p"), "{rows:#?}");
    assert!(rows[3].contains("CRESC[3CESC_Ga=p"), "{rows:#?}");
    insta::assert_snapshot!(rows.join("\n"));
}

#[test]
fn a_link_in_text_is_opened_and_closed_with_exactly_these_bytes() {
    let caps = Capabilities::kitty(40);
    let url = |text: &str| Style {
        link: Some(Rc::from(text)),
        ..Style::default()
    };
    let spans = [
        Span::new("a", Style::default()),
        Span::new("b", url("https://a.example/\x1b]8;;evil")),
        Span::new("c", url("https://b.example/")),
        Span::new("d", Style::default()),
    ];
    let mut current = Style::default();
    let mut out = Vec::new();
    write_spans(&spans, Style::clone, &mut current, &caps, &mut out).unwrap();
    let expected = "a\x1b]8;;https://a.example/]8;;evil\x1b\\b\x1b]8;;\x1b\\\
         \x1b]8;;https://b.example/\x1b\\c\x1b]8;;\x1b\\d";
    assert_eq!(String::from_utf8(out).unwrap(), expected);
}

#[test]
fn cells_that_set_both_colours_leave_neither_behind() {
    let plain = Style {
        fg: Some(Color::Rgb(1, 2, 3)),
        bg: Some(Color::Rgb(4, 5, 6)),
        bold: true,
        ..Style::default()
    };
    let left = left_by(Drawing::Cells, plain.clone());
    assert_eq!((left.fg, left.bg), (None, None));
    assert!(left.bold, "only the colours are the cells' own");
    // The kinds before it are as they were.
    assert_eq!(left_by(Drawing::Characters, plain.clone()).bg, plain.bg);
    assert_eq!(left_by(Drawing::Pixels, plain.clone()), plain);
}

/// `embedded` with text in `ink` and `bg` round the image.
fn embedded_in_colour(rows: u16, style: &Style) -> (Line, Images) {
    let (mut line, images) = embedded(0, rows, Style::default());
    line.spans[0].style = style.clone();
    line.spans[2].style = style.clone();
    (line, images)
}

#[test]
fn an_image_in_text_followed_by_text_keeps_the_text_s_colours_in_blocks() {
    let style = Style {
        fg: Some(Color::Rgb(1, 2, 3)),
        bg: Some(Color::Rgb(4, 5, 6)),
        bold: true,
        ..Style::default()
    };
    let (line, images) = embedded_in_colour(2, &style);
    let caps = Capabilities::blocks(40);
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let mut writer = Writer::new(&images, &caps, Page::default(), &mut encoder);
    let mut out = Vec::new();
    row_in(&mut writer, &line, 0, &mut out).unwrap();
    let out = String::from_utf8(out).unwrap().replace('\x1b', "ESC ");
    // The text, the three cells of the picture in colours of their own, the
    // terminal's own colours again, and the text's colours before its next
    // letters: nothing of the picture's is left on them.
    let (text, rest) = out.split_once("ab").unwrap();
    assert!(
        text.contains("38;2;1;2;3") && text.contains("48;2;4;5;6"),
        "{out}"
    );
    let (cells, after) = rest.rsplit_once("ESC [39;49m").unwrap();
    assert!(cells.contains("48;2;9;9;9m   "), "{out}");
    let (colours, tail) = after.split_once("cd").unwrap();
    assert_eq!(tail, "ESC [0m", "{out}");
    assert!(colours.contains("38;2;1;2;3"), "{out}");
    assert!(colours.contains("48;2;4;5;6"), "{out}");
    assert!(colours.contains('1'), "bold is set again: {out}");
}

/// The SGR colour code of text, for every kind of colour.
#[test]
fn pin_text_colour_codes() {
    let code = color_code;
    for tc in [false, true] {
        assert_eq!(code(Color::Palette(0), 30, tc), "30");
        assert_eq!(code(Color::Palette(7), 30, tc), "37");
        assert_eq!(code(Color::Palette(7), 40, tc), "47");
        assert_eq!(code(Color::Palette(8), 30, tc), "90");
        assert_eq!(code(Color::Palette(15), 40, tc), "107");
        assert_eq!(code(Color::Palette(16), 30, tc), "38;5;16");
        assert_eq!(code(Color::Palette(255), 40, tc), "48;5;255");
    }
    assert_eq!(code(Color::Rgb(1, 2, 3), 30, true), "38;2;1;2;3");
    assert_eq!(code(Color::Rgb(1, 2, 3), 40, true), "48;2;1;2;3");
    assert_eq!(code(Color::Rgb(1, 2, 3), 30, false), "38;5;16");
    assert_eq!(code(Color::Rgb(255, 128, 0), 40, false), "48;5;208");
    // Text has no default colour to write: none set, none written.
    let caps = Capabilities::ansi(80);
    assert!(sgr_codes(&Style::default(), &caps).is_empty());
}

/// The nearest 256-colour index of a colour is the same in text and in a
/// block picture; the last three rows are where the two once differed.
#[test]
fn pin_the_nearest_256_index_of_both_rules() {
    use crate::present::blocks::{Ink, Sample, Set, encode::palette256};
    // (colour, index)
    let table: [([u8; 3], u8); 31] = [
        ([0, 0, 0], 16),
        ([0, 0, 255], 21),
        ([0, 255, 0], 46),
        ([0, 255, 255], 51),
        ([255, 0, 0], 196),
        ([255, 0, 255], 201),
        ([255, 255, 0], 226),
        ([255, 255, 255], 231),
        ([8, 8, 8], 232),
        ([20, 20, 20], 233),
        ([48, 48, 48], 236),
        ([95, 95, 95], 59),
        ([100, 100, 100], 241),
        ([128, 128, 128], 244),
        ([150, 150, 150], 246),
        ([200, 200, 200], 251),
        ([238, 238, 238], 255),
        ([246, 246, 246], 255),
        ([250, 250, 250], 231),
        ([43, 48, 59], 236),
        ([200, 0, 0], 160),
        ([120, 130, 140], 244),
        ([255, 128, 0], 208),
        ([10, 20, 30], 233),
        ([90, 90, 100], 59),
        ([180, 140, 100], 137),
        ([30, 60, 90], 237),
        ([135, 135, 175], 103),
        ([47, 47, 47], 236),
        ([0, 0, 40], 233),
        ([0, 15, 55], 234),
    ];
    for (c, index) in table {
        assert_eq!(sgr::nearest_256(c), index, "text, {c:?}");
        let px: Vec<u8> = (0..8 * 16).flat_map(|_| c).collect();
        let cell = palette256(&Sample::new(1, 1, &px), Set::ALL).cells[0];
        assert_eq!(cell.fg, Ink::Index(index), "blocks, {c:?}");
    }
}

/// The lines of a picture over 3 × 2 cells, after a line of text.
fn text_and_picture(placement: &Rc<crate::typeset::images::size::Placement>) -> Vec<Line> {
    let rows = (0..2).map(|row| Line::image(Rc::clone(placement), row));
    std::iter::once(Line::blank()).chain(rows).collect()
}

#[test]
fn a_picture_at_its_first_showing_waits_blank_for_its_still_and_builds_nothing() {
    let (images, placement) = two_toned(3, 2);
    let lines = text_and_picture(&placement);
    let caps = Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(40)
    };
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let mut writer = Writer::new(&images, &caps, Page::default(), &mut encoder);
    let jobs = writer.still_jobs(&lines, 0..3);
    assert_eq!(jobs.len(), 1, "its still is under way");
    writer.start_frame();
    let mut out = Vec::new();
    row_in(&mut writer, &lines[1], 0, &mut out).unwrap();
    let out = String::from_utf8_lossy(&out).into_owned();
    assert!(!out.contains("\x1b_G"), "nothing sent: {out:?}");
    assert!(!out.contains(graphics::PLACEHOLDER), "{out:?}");
    assert!(out.contains("   "), "three blank cells: {out:?}");
    assert!(
        writer.waiting(),
        "the loop looks for the still within a frame"
    );
    assert_eq!(writer.prepared_bytes(), 0);
}

#[test]
fn printed_output_writes_a_large_raster_at_its_first_draw() {
    let document = crate::typeset::parse::parse("Above\n\n![a photo](p.png)\n\nBelow\n");
    let caps = Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(80)
    };
    let mut inputs = crate::typeset::inputs::Inputs::new(caps);
    let pixels = image::RgbaImage::from_pixel(600, 400, image::Rgba([90, 120, 30, 255]));
    let source = crate::typeset::images::Source::Raster(pixels.into());
    inputs.images.insert("p.png", Ok(source));
    let mut out = Vec::new();
    crate::present::render::render(&document, &inputs, (&Sending::default(), &mut 0), &mut out)
        .unwrap();
    let out = String::from_utf8_lossy(&out);
    assert_eq!(out.matches("\x1b_Ga=T,").count(), 1, "sent once");
    assert!(out.contains(graphics::PLACEHOLDER));
}
