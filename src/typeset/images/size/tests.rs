use super::*;

/// An image of `w` × `h` pixels without transparent rows, in a row of
/// cells of 9 × 20.
fn image(w: u32, h: u32) -> Fit {
    fit_image((w, h), 0.0..1.0, (9, 20), 100, 30, true)
}

fn sized(fit: &Fit) -> (u32, u32, u16, u16) {
    (fit.width, fit.height, fit.columns, fit.rows)
}

#[test]
fn a_badge_an_icon_and_a_low_image_are_kept() {
    assert_eq!(sized(&image(89, 20)), (89, 20, 10, 1));
    assert_eq!(sized(&image(16, 16)), (16, 16, 2, 1));
    assert_eq!(image(16, 16).baseline, 16);
}

#[test]
fn an_image_that_is_too_high_for_a_row_is_shrunk_to_leave_little_of_its_last_cell_unused() {
    assert_eq!(sized(&image(41, 24)), (27, 16, 3, 1));
    assert_eq!(sized(&image(28, 27)), (18, 17, 2, 1));
    assert_eq!(sized(&image(54, 43)), (23, 18, 3, 1));
}

#[test]
fn transparent_rows_are_not_part_of_an_images_size() {
    let fit = fit_image((20, 24), 2.0 / 24.0..22.0 / 24.0, (9, 20), 100, 30, true);
    assert_eq!(fit.width, 18);
    assert_eq!(fit.opaque.end - fit.opaque.start, 18);
    assert_eq!(fit.height, 22);
    assert_eq!(fit.baseline, fit.opaque.end);
}

#[test]
fn a_tall_image_keeps_its_size_and_has_rows_to_the_text_cell_s_bottom() {
    assert_eq!(sized(&image(96, 64)), (96, 64, 11, 4));
    // Shrunk to the text's width first, then tall.
    let fit = fit_image((400, 300), 0.0..1.0, (9, 20), 20, 30, true);
    assert_eq!(sized(&fit), (180, 135, 20, 7));
    // At most as many rows as an image may cover.
    let fit = fit_image((90, 900), 0.0..1.0, (9, 20), 100, 10, true);
    assert_eq!(fit.rows, 10);
    assert!(fit.height <= 9 * 20 + 16);
}

#[test]
fn in_a_heading_an_image_is_shrunk_into_one_row() {
    let fit = fit_image((96, 64), 0.0..1.0, (9, 40), 100, 30, false);
    assert_eq!(sized(&fit), (60, 40, 7, 1));
}

fn formula(h: u32) -> Fit {
    fit_formula((30, h), 0.0..1.0, 0.25, (9, 20), 100, true)
}

#[test]
fn a_formula_stays_shrinks_into_the_row_or_makes_its_line_two_rows() {
    let stays = formula(16);
    assert_eq!((stays.height, stays.rows), (16, 1));
    assert_eq!(stays.baseline, 12);
    let shrunk = formula(22);
    assert!(shrunk.height <= 20 && shrunk.rows == 1);
    let two = formula(27);
    assert_eq!((two.height, two.rows), (27, 2));
    let shrunk_two = formula(44);
    assert!(shrunk_two.height <= 40 && shrunk_two.rows == 2);
    // In a heading everything fits one row.
    let heading = fit_formula((30, 44), 0.0..1.0, 0.0, (9, 40), 100, false);
    assert!(heading.height <= 40 && heading.rows == 1);
}

const CELL: (u16, u16) = (10, 20);

#[test]
fn an_image_is_shown_at_most_as_many_cells_as_it_can_cover() {
    let caps = Capabilities {
        graphics: crate::typeset::caps::Graphics::kitty_cells(300),
        cell_pixels: Some((9, 18)),
        ..Capabilities::kitty(80)
    };
    assert_eq!(largest(&caps), (2700, 5400));
    // The cell size assumed when the terminal tells none.
    let caps = Capabilities {
        cell_pixels: None,
        ..caps
    };
    assert_eq!(largest(&caps), (3000, 6000));
}
const NATURAL: Wanted = Wanted {
    width: None,
    height: None,
};

fn size_of(width: u32, height: u32, columns: u16, rows: u16) -> Option<Size> {
    Some(Size {
        width,
        height,
        columns,
        rows,
    })
}

#[test]
fn keeps_the_natural_size_in_css_pixels() {
    assert_eq!(
        size((320, 240), NATURAL, CELL, 100, 100),
        size_of(320, 240, 32, 12)
    );
}

#[test]
fn one_css_pixel_is_a_twentieth_of_the_cell_height() {
    assert_eq!(
        size((320, 240), NATURAL, (20, 40), 100, 100),
        size_of(640, 480, 32, 12)
    );
    assert_eq!(
        size((320, 240), NATURAL, (8, 16), 100, 100),
        size_of(256, 192, 32, 12)
    );
}

#[test]
fn keeps_one_image_pixel_per_terminal_pixel() {
    assert_eq!(
        size_in((320, 240), Unit::Pixel, (20, 40), 100, 100),
        size_of(320, 240, 16, 6)
    );
    assert_eq!(
        size_in((320, 240), Unit::Pixel, (20, 40), 10, 100),
        size_of(200, 150, 10, 4)
    );
}

#[test]
fn never_enlarges_a_small_image() {
    assert_eq!(
        size((16, 16), NATURAL, CELL, 100, 100),
        size_of(16, 16, 2, 1)
    );
}

#[test]
fn shrinks_a_wide_image_to_the_columns_keeping_its_shape() {
    assert_eq!(
        size((1600, 200), NATURAL, CELL, 44, 100),
        size_of(440, 55, 44, 3)
    );
}

#[test]
fn an_indented_image_shrinks_to_the_room_left() {
    assert_eq!(
        size((320, 240), NATURAL, CELL, 20, 100),
        size_of(200, 150, 20, 8)
    );
}

#[test]
fn shrinks_a_tall_image_to_the_rows() {
    assert_eq!(
        size((200, 800), NATURAL, CELL, 100, 10),
        size_of(50, 200, 5, 10)
    );
}

#[test]
fn rounds_to_whole_pixels_and_covers_every_partial_cell() {
    assert_eq!(
        size((25, 25), NATURAL, CELL, 100, 100),
        size_of(25, 25, 3, 2)
    );
    // 18.75 pixels round to 19, a little over two cells of 7 and one
    // of 15.
    assert_eq!(
        size((25, 25), NATURAL, (7, 15), 100, 100),
        size_of(19, 19, 3, 2)
    );
}

#[test]
fn a_sliver_keeps_at_least_one_pixel() {
    assert_eq!(
        size((10000, 1), NATURAL, CELL, 44, 100),
        size_of(440, 1, 44, 1)
    );
}

#[test]
fn pixel_sizes_are_those_of_cells_in_a_room_of_any_width() {
    // In a whole number of cells, the same as `size`.
    assert_eq!(
        pixel_size((1600, 200), NATURAL, css_pixel(CELL), (440.0, 5940.0)),
        Some((440, 55))
    );
    // In a room that is not, the image fills it exactly.
    assert_eq!(
        pixel_size((1600, 200), NATURAL, css_pixel(CELL), (672.0, 5940.0)),
        Some((672, 84))
    );
    // A small image keeps its size, and a tall one is cut to the height.
    assert_eq!(
        pixel_size((16, 16), NATURAL, css_pixel(CELL), (672.0, 5940.0)),
        Some((16, 16))
    );
    assert_eq!(
        pixel_size((200, 800), NATURAL, css_pixel(CELL), (672.0, 200.0)),
        Some((50, 200))
    );
    // A percentage is of the room.
    let half = Wanted {
        width: Some(Length::Percent(50)),
        height: None,
    };
    assert_eq!(
        pixel_size((100, 50), half, css_pixel(CELL), (672.0, 5940.0)),
        Some((336, 168))
    );
    assert_eq!(
        pixel_size((0, 50), NATURAL, css_pixel(CELL), (672.0, 5940.0)),
        None
    );
    assert_eq!(
        pixel_size((10, 10), NATURAL, css_pixel(CELL), (0.0, 5940.0)),
        None
    );
}

#[test]
fn an_image_without_pixels_or_room_has_no_size() {
    assert_eq!(size((0, 10), NATURAL, CELL, 44, 100), None);
    assert_eq!(size((10, 0), NATURAL, CELL, 44, 100), None);
    assert_eq!(size((10, 10), NATURAL, CELL, 0, 100), None);
    assert_eq!(size((10, 10), NATURAL, CELL, 44, 0), None);
}

fn wanted(width: Option<Length>, height: Option<Length>) -> Wanted {
    Wanted { width, height }
}

#[test]
fn a_wanted_width_keeps_the_shape() {
    let width = wanted(Some(Length::Pixels(160)), None);
    assert_eq!(
        size((320, 240), width, CELL, 100, 100),
        size_of(160, 120, 16, 6)
    );
}

#[test]
fn a_wanted_height_keeps_the_shape() {
    let height = wanted(None, Some(Length::Pixels(60)));
    assert_eq!(
        size((320, 240), height, CELL, 100, 100),
        size_of(80, 60, 8, 3)
    );
}

#[test]
fn a_wanted_width_and_height_change_the_shape() {
    let both = wanted(Some(Length::Pixels(100)), Some(Length::Pixels(100)));
    assert_eq!(
        size((320, 240), both, CELL, 100, 100),
        size_of(100, 100, 10, 5)
    );
}

#[test]
fn a_wanted_size_is_in_css_pixels() {
    let width = wanted(Some(Length::Pixels(160)), None);
    assert_eq!(
        size((320, 240), width, (20, 40), 100, 100),
        size_of(320, 240, 16, 6)
    );
}

#[test]
fn a_wanted_size_enlarges_a_small_image() {
    let width = wanted(Some(Length::Pixels(64)), None);
    assert_eq!(size((16, 16), width, CELL, 100, 100), size_of(64, 64, 7, 4));
}

#[test]
fn a_wanted_size_still_shrinks_to_the_room() {
    let both = wanted(Some(Length::Pixels(1000)), Some(Length::Pixels(100)));
    assert_eq!(size((10, 10), both, CELL, 40, 100), size_of(400, 40, 40, 2));
    let tall = wanted(None, Some(Length::Pixels(1000)));
    assert_eq!(
        size((10, 10), tall, CELL, 100, 10),
        size_of(200, 200, 20, 10)
    );
}

#[test]
fn a_wanted_percentage_is_of_the_width() {
    let half = wanted(Some(Length::Percent(50)), None);
    assert_eq!(
        size((320, 240), half, CELL, 40, 100),
        size_of(200, 150, 20, 8)
    );
    let double = wanted(Some(Length::Percent(200)), None);
    assert_eq!(
        size((32, 24), double, CELL, 40, 100),
        size_of(400, 300, 40, 15)
    );
}

#[test]
fn a_percentage_height_is_ignored() {
    let height = wanted(None, Some(Length::Percent(50)));
    assert_eq!(
        size((320, 240), height, CELL, 100, 100),
        size_of(320, 240, 32, 12)
    );
    let both = wanted(Some(Length::Pixels(160)), Some(Length::Percent(50)));
    assert_eq!(
        size((320, 240), both, CELL, 100, 100),
        size_of(160, 120, 16, 6)
    );
}

#[test]
fn assumes_ten_by_twenty_pixel_cells_when_unknown() {
    let mut caps = Capabilities::kitty(80);
    assert_eq!(cell_size(&caps), (10, 20));
    caps.cell_pixels = Some((9, 18));
    assert_eq!(cell_size(&caps), (9, 18));
    caps.cell_pixels = Some((0, 18));
    assert_eq!(cell_size(&caps), (10, 20));
}

#[test]
fn a_css_pixel_is_a_twentieth_of_the_cell_height_and_a_picture_takes_the_room_it_has() {
    assert!((css_pixel((9, 20)) - 1.0).abs() < f64::EPSILON);
    assert!((css_pixel((9, 30)) - 1.5).abs() < f64::EPSILON);
    let none = Wanted::default();
    assert_eq!(
        pixel_size((100, 50), none, 1.0, (500.0, 500.0)),
        Some((100, 50))
    );
    assert_eq!(
        pixel_size((100, 50), none, 1.5, (500.0, 500.0)),
        Some((150, 75))
    );
    // Shrunk to the room, keeping its shape.
    assert_eq!(
        pixel_size((100, 50), none, 1.0, (50.0, 500.0)),
        Some((50, 25))
    );
    assert_eq!(
        pixel_size((100, 50), none, 1.0, (500.0, 10.0)),
        Some((20, 10))
    );
    assert_eq!(pixel_size((100, 50), none, 0.0, (500.0, 500.0)), None);
    // At 200 % a CSS pixel is two terminal pixels, still within the room.
    let double = css_pixel((9, 20)) * 2.0;
    assert_eq!(
        pixel_size((100, 50), none, double, (500.0, 500.0)),
        Some((200, 100))
    );
    assert_eq!(
        pixel_size((100, 50), none, double, (150.0, 500.0)),
        Some((150, 75))
    );
}

fn room(columns: u16, rows: u16) -> PageRoom {
    PageRoom {
        cell: (10, 20),
        columns,
        rows,
        zoom: 100,
        fit_rows: None,
    }
}

/// A room whose cells are one pixel, so that `columns` and `rows` are the
/// pixels it gives, at a zoom past any page's size, so that only the room
/// bounds it.
fn pixels_room(columns: u16, rows: u16) -> PageRoom {
    PageRoom {
        cell: (1, 1),
        columns,
        rows,
        zoom: u16::MAX,
        fit_rows: None,
    }
}

/// The box of a page of `points`.
fn paged(points: (f64, f64), room: PageRoom) -> Option<(u32, u32, u16, u16)> {
    let size = page_fit(points, room)?.size;
    Some((size.width, size.height, size.columns, size.rows))
}

#[test]
fn a_page_is_its_natural_size_in_css_pixels_and_at_most_as_wide_as_the_window() {
    // A4 is 595.28 points, 794 CSS pixels at 96 dpi, and a CSS pixel is one
    // pixel in cells 20 high.
    let a4 = (595.28, 841.89);
    assert_eq!(paged(a4, room(100, 297)), Some((794, 1123, 80, 57)));
    // A page of a hundred points is kept small, not enlarged to the room.
    let small = (100.0, 100.0);
    assert_eq!(paged(small, room(80, 297)), Some((133, 133, 14, 7)));
    // In a window narrower than the page the page is as wide as the window.
    assert_eq!(paged(a4, room(40, 297)).map(|box_| box_.0), Some(400));
}

/// A room of `columns` columns of 12 x 18 pixel cells, at `zoom` percent.
fn zoomed_room(columns: u16, zoom: u16) -> PageRoom {
    PageRoom {
        cell: (12, 18),
        columns,
        rows: 297,
        zoom,
        fit_rows: None,
    }
}

#[test]
fn a_page_is_its_natural_size_at_the_zoom_and_no_wider_than_the_window() {
    // A CSS pixel is 0.9 pixels in cells 18 high: A4 is 714 pixels at 100 %.
    let a4 = (595.28, 841.89);
    let wide = |columns, zoom| paged(a4, zoomed_room(columns, zoom)).map(|box_| box_.0);
    assert_eq!(wide(150, 100), Some(714));
    assert_eq!(wide(150, 200), Some(1429));
    assert_eq!(wide(150, 50), Some(357));
    // 40 columns are 480 pixels, narrower than the page: a larger step
    // changes nothing.
    assert_eq!(wide(40, 100), Some(480));
    assert_eq!(wide(40, 200), Some(480));
}

#[test]
fn no_zoom_draws_a_page_wider_than_the_window_which_bounds_memory_and_time() {
    for points in [
        (595.28, 841.89),
        (842.0, 595.0),
        (100.0, 100.0),
        (37.0, 4000.0),
    ] {
        for columns in [1, 40, 80, 150] {
            for zoom in [50, 100, 200, u16::MAX] {
                let room = zoomed_room(columns, zoom);
                let width = paged(points, room).map(|box_| box_.0).unwrap();
                assert!(width <= u32::from(columns) * 12, "{points:?} {room:?}");
            }
        }
    }
}

#[test]
fn a_change_of_zoom_is_a_new_key_for_every_page_the_window_does_not_cap() {
    use crate::typeset::images::ImageKey;
    use crate::typeset::model::PdfPage;
    for (wide, tall) in [(595.28, 841.89), (842.0, 595.0), (300.0, 1200.0)] {
        let page = PdfPage::new(1, wide, tall);
        let key = |zoom| ImageKey::page(&page, zoomed_room(150, zoom));
        assert_ne!(key(100), key(110), "{wide} x {tall}");
    }
}

#[test]
fn a_page_is_as_wide_as_the_columns_one_column_at_a_time() {
    let square = (2000.0, 2000.0);
    let drawn = |columns| paged(square, room(columns, 297)).map(|box_| box_.0);
    assert_eq!(drawn(64), Some(640));
    // One column more is ten pixels more, and a new width to draw.
    assert_eq!(drawn(65), Some(650));
    for columns in [1, 7, 64, 80, 81, 83, 148] {
        let shown = paged(square, room(columns, 297)).unwrap();
        assert_ne!(Some(shown.0), drawn(columns + 1));
    }
}

#[test]
fn the_key_of_a_page_has_the_width_of_its_box() {
    use crate::typeset::images::ImageKey;
    use crate::typeset::model::PdfPage;
    for points in [(595.28, 841.89), (842.0, 595.0), (300.0, 3000.0)] {
        let page = PdfPage::new(1, points.0 as f32, points.1 as f32);
        let mut before: Option<(u32, ImageKey)> = None;
        for columns in [1, 40, 64, 65, 80, 81, 83, 84, 148, 300] {
            let room = room(columns, 297);
            let width = paged(page.points(), room).map(|shown| shown.0).unwrap();
            let key = ImageKey::page(&page, room);
            assert_eq!(
                key,
                ImageKey::Page {
                    document: 0,
                    number: 1,
                    width
                },
                "{points:?} in {columns} columns"
            );
            // A change of a column is a new key, unless the page is capped to
            // the same width.
            if let Some((was, key_before)) = &before {
                assert_eq!(*was != width, *key_before != key, "{points:?}");
            }
            before = Some((width, key));
        }
    }
}

#[test]
fn the_box_of_a_page_is_as_tall_as_the_worker_draws_it_for_tall_and_wide_shapes() {
    // 20 pixels a row, at most 297 rows: 5940 pixels.
    for points in [
        (100.0, 10_000.0),
        (300.0, 3000.0),
        (595.0, 842.0),
        (842.0, 595.0),
        (10_000.0, 100.0),
        (37.0, 4000.0),
    ] {
        for columns in (1..=150).step_by(7) {
            let room = room(columns, 297);
            let fit = page_fit(points, room).unwrap();
            let shown = fit.size;
            let at = format!("{points:?} in {columns} columns: {shown:?}");
            assert_eq!(
                shown.height,
                drawn_height(points.0 as f32, points.1 as f32, shown.width),
                "{at}"
            );
            assert!(shown.height <= 297 * 20, "{at}");
            assert!(shown.height <= LARGEST_PAGE, "{at}");
            assert!(shown.rows <= 297, "{at}");
            assert!(shown.columns <= columns, "{at}");
        }
    }
}

#[test]
fn an_a4_page_is_drawn_as_tall_as_its_box_at_every_width() {
    // hayro's size of A4, 595.276 × 841.89, is not on the grid of hundredths
    // the box is made from.
    let (wide, tall) = (595.276f32, 841.89f32);
    let page = crate::typeset::model::PdfPage::new(1, wide, tall);
    for width in 50..=4000 {
        let fit = page_fit(page.points(), pixels_room(width as u16, u16::MAX)).unwrap();
        assert_eq!(fit.size.width, width);
        assert_eq!(
            fit.size.height,
            drawn_height(wide, tall, width),
            "{width} wide"
        );
    }
}

#[test]
fn a_capped_page_is_as_wide_as_the_cap_on_its_height_allows() {
    // A4 under a cap of 100 pixels: 70 wide is 99 tall, and 71 wide is 100
    // tall, which still fits. The box is the widest that fits.
    let page = crate::typeset::model::PdfPage::new(1, 595.276, 841.89);
    let room = pixels_room(1000, 100);
    let fit = page_fit(page.points(), room).unwrap();
    assert_eq!((fit.size.width, fit.size.height), (71, 100), "{fit:?}");
}

#[test]
fn a_page_too_tall_even_one_pixel_wide_keeps_the_cap_and_the_rows_do_not_wrap() {
    // 1 × 10 000 points: the rows allow 5940 pixels, and 1 pixel wide is
    // 10 000 tall, so the box keeps the cap; the worker draws it taller and the
    // encoder scales it.
    let room = room(80, 297);
    let fit = page_fit((1.0, 10_000.0), room).unwrap();
    assert!(fit.size.rows <= 297, "{fit:?}");
    assert!(fit.size.height <= 5940, "{fit:?}");
    assert!(fit.size.width >= 1, "{fit:?}");
    // At a ratio of a million not even one pixel wide fits the rows: the box
    // is capped as it always was, and the rows do not wrap.
    let fit = page_fit((1.0, 1_000_000.0), room).unwrap();
    assert!(fit.size.rows <= 297, "{fit:?}");
    assert_eq!(fit.size.height, 5940, "{fit:?}");
    assert_eq!(fit.size.width, 1, "{fit:?}");
}

#[test]
fn a_page_that_rounds_to_no_size_has_no_box() {
    // A side of a thousandth of a point is a hundredth of none. (hayro gives
    // no page a side under a point, so this is the box's own rule.)
    let page = crate::typeset::model::PdfPage::new(1, 0.001, 100.0);
    assert_eq!(page_fit(page.points(), room(80, 297)), None);
}

#[test]
fn a_tall_page_is_shrunk_to_the_rows_an_image_may_cover() {
    // 100 × 10000 points at 800 pixels would be 80000 pixels tall.
    let tall = (100.0, 10_000.0);
    assert_eq!(paged(tall, room(80, 297)), Some((59, 5900, 6, 295)));
}

#[test]
fn a_page_is_never_drawn_more_than_65532_pixels_on_a_side() {
    let tall = (1000.0, 100_000.0);
    // With no row cap, as sixel has none, the hayro's cap is the one.
    let shown = paged(tall, room(80, u16::MAX)).unwrap();
    // 1000 × 100 000 points at 655 wide are 65500 tall: the width steps down
    // to the height that fits, as the worker will draw it.
    assert_eq!((shown.0, shown.1), (655, 65500));
    assert!(drawn_height(1000.0, 100_000.0, shown.0) <= LARGEST_PAGE);
    let wide = (10_000.0, 100.0);
    let room = PageRoom {
        cell: (10, 20),
        columns: u16::MAX,
        rows: 5,
        zoom: 100,
        fit_rows: None,
    };
    let shown = paged(wide, room).unwrap();
    // 100 pixels tall at most: 10 049 wide is 100.49 tall, which rounds to
    // 100, so that is the widest box the cap lets the worker draw.
    assert_eq!(shown.0, 10_049);
}

/// [`room`] of `columns` columns at `zoom` percent, whose pages are fitted to
/// 23 rows.
fn fitted_room(columns: u16, zoom: u16) -> PageRoom {
    PageRoom {
        zoom,
        fit_rows: Some(23),
        ..room(columns, 297)
    }
}

#[test]
fn a_fitted_page_is_as_tall_as_the_rows_whatever_the_zoom() {
    use crate::typeset::images::ImageKey;
    use crate::typeset::model::PdfPage;
    let (portrait, landscape) = ((595.28, 841.89), (841.89, 595.28));
    // 23 rows are 460 pixels, and the width follows the page's shape.
    for zoom in [50, 100, 200] {
        let room = fitted_room(120, zoom);
        assert_eq!(paged(portrait, room), Some((325, 460, 33, 23)), "{zoom}");
        assert_eq!(paged(landscape, room), Some((651, 460, 66, 23)), "{zoom}");
    }
    // A window of 40 columns keeps the landscape page to its width.
    assert_eq!(
        paged(landscape, fitted_room(40, 100)),
        Some((400, 283, 40, 15))
    );
    // The rows an image may cover still cap it.
    let capped = PageRoom {
        rows: 10,
        ..fitted_room(120, 100)
    };
    assert_eq!(paged(portrait, capped), Some((141, 199, 15, 10)));
    // Another width is another picture to draw.
    let page = PdfPage::new(1, 595.28, 841.89);
    let key = |room| ImageKey::page(&page, room);
    assert_ne!(key(fitted_room(120, 100)), key(room(120, 297)));
}

#[test]
fn a_page_is_fitted_to_the_window_rows_less_the_status_line() {
    let caps = |height| Capabilities {
        height,
        ..Capabilities::kitty(80)
    };
    assert_eq!(fit_rows(&caps(Some(24))), Some(23));
    // A window of one row has no status line.
    assert_eq!(fit_rows(&caps(Some(1))), Some(1));
    assert_eq!(fit_rows(&caps(None)), None);
}

#[test]
fn there_is_no_fit_without_room_or_without_a_size() {
    let a4 = (595.28, 841.89);
    assert_eq!(page_fit(a4, room(0, 297)), None);
    assert_eq!(page_fit(a4, room(80, 0)), None);
    assert_eq!(page_fit((0.0, 100.0), room(80, 297)), None);
    assert_eq!(page_fit((f64::NAN, 100.0), room(80, 297)), None);
}

#[test]
fn the_zoom_that_fills_a_window_makes_the_page_as_high_or_as_wide_as_it() {
    let (portrait, landscape) = ((595.28, 841.89), (841.89, 595.28));
    let percent = |points, columns| page_filling_zoom(points, room(columns, 297), 23);
    // 23 rows are 460 pixels: 325 of the 794 that A4 is wide at 100 %.
    assert_eq!(percent(portrait, 120), Some(40));
    // A window of 40 columns stops a landscape page at its width first.
    assert_eq!(percent(landscape, 40), Some(35));
    // A page of 96 by 48 pixels fills 920 by 460 of them, past 200 %.
    assert_eq!(percent((72.0, 36.0), 120), Some(958));
    // The room's own zoom does not matter.
    for zoom in [50, 200] {
        let at = PageRoom {
            zoom,
            ..room(120, 297)
        };
        assert_eq!(page_filling_zoom(portrait, at, 23), Some(40), "{zoom}");
    }
    // The page it gives is no higher than the rows, as it is rounded down.
    for (points, columns) in [(portrait, 120), (landscape, 40)] {
        let zoom = percent(points, columns).unwrap();
        let at = PageRoom {
            zoom,
            ..room(columns, 297)
        };
        assert!(paged(points, at).unwrap().3 <= 23, "{points:?}");
    }
}

#[test]
fn the_zoom_that_fills_a_window_keeps_to_the_rows_an_image_may_cover() {
    let capped = room(120, 10);
    assert_eq!(page_filling_zoom((595.28, 841.89), capped, 23), Some(17));
}

#[test]
fn the_zoom_that_fills_a_window_is_at_least_one_percent_and_needs_room() {
    assert_eq!(
        page_filling_zoom((1000.0, 10_000_000.0), room(80, 297), 23),
        Some(1)
    );
    assert_eq!(page_filling_zoom((595.28, 841.89), room(80, 297), 0), None);
    assert_eq!(page_filling_zoom((0.0, 841.89), room(80, 297), 23), None);
}
