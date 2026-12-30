//! Property tests of the rectangle of a code box on whole pixels: the outline
//! of a block without colours, the frame of the selected block and the rows
//! counted as touched have the same edges, inside the page.

use proptest::prelude::*;

use super::*;
use crate::testing::props_config;

/// Code blocks at the top of a document, in a list, in a quote in a list and
/// in a nested list, so that their boxes have lefts, widths and tops at many
/// fractions of a pixel. The line of each is as many characters as `lengths`
/// says: a box fills its column, is as wide as a longer line, or is as wide
/// as the room, and in a band wider than it.
fn source([top, listed, quoted, nested]: [usize; 4]) -> String {
    let line = |length: usize| "x".repeat(length);
    format!(
        "Text.\n\n```rust\n{}\n```\n\n- item\n\n  ```\n  {}\n  ```\n\n  \
         > ```\n  > {}\n  > ```\n\n  - nested\n\n    ```\n    {}\n    ```\n",
        line(top),
        line(listed),
        line(quoted),
        line(nested),
    )
}

/// The lengths of the lines of [`source`]: up to more than a window holds.
fn lengths() -> impl Strategy<Value = [usize; 4]> {
    [1usize..200, 1usize..200, 1usize..200, 1usize..200]
}

/// Left, top, right and bottom, in the page's pixels.
type Edges = [f32; 4];

/// The edges of the outline of each code box of `page`, in the order of the
/// boxes. A band draws its own at the whole pixel where the band starts.
fn outlines(page: &Page) -> Vec<Edges> {
    let edges = |item: &Item, (left, top): (f32, f32)| match item.shape {
        Shape::Frame {
            x,
            y,
            width,
            height,
            ..
        } => Some([left + x, top + y, left + x + width, top + y + height]),
        _ => None,
    };
    let mut own = (page.items.iter()).filter_map(|item| edges(item, (0.0, 0.0)));
    (page.codes.iter())
        .map(|code| match code.band {
            None => own.next().expect("an outline for each box"),
            Some(number) => {
                let band = &page.bands[number];
                let at = (band.x.round(), band.top);
                (band.items.iter())
                    .find_map(|item| edges(item, at))
                    .expect("an outline in the band")
            }
        })
        .collect()
}

/// The edges of what is drawn as the frame of box `number` of `page` when it
/// is selected, on a canvas wider than `area`, so that nothing is cut off.
fn selected_edges(page: &Page, number: usize, area: f32) -> Edges {
    let code = &page.codes[number];
    let overlay = Overlay {
        colors: MarkColors {
            found: (None, None),
            current: (None, None),
        },
        marks: Vec::new(),
        selected: Some(Selected::Code(vec![number])),
        rows: Vec::new(),
        selected_rows: Vec::new(),
        check_rows: Vec::new(),
    };
    let top = (code.rect.y.floor() - 4.0).max(0.0);
    let (width, height) = (area as u32 + 8, code.rect.height as u32 + 12);
    let mut glyphs = GlyphCache::default();
    let mut canvas = Canvas::on(width, height, None, &mut glyphs);
    page.draw_code_frame(&mut canvas, code.band, top, &overlay);
    let image = canvas.into_image();
    let mut drawn = [u32::MAX, u32::MAX, 0, 0];
    for (x, y, pixel) in image.enumerate_pixels() {
        if pixel.0[3] > 0 {
            let [left, from, right, to] = drawn;
            drawn = [left.min(x), from.min(y), right.max(x + 1), to.max(y + 1)];
        }
    }
    let [left, from, right, to] = drawn.map(|at| at as f32);
    [left, from + top, right, to + top]
}

/// The rule, for every code box of `page`, whose right edge is at `area`.
fn check(page: &Page, area: f32) -> Result<(), TestCaseError> {
    prop_assert_eq!(page.codes.len(), 4);
    for (number, outline) in outlines(page).into_iter().enumerate() {
        let code = &page.codes[number];
        let [left, top, right, bottom] = outline;
        let frame = selected_edges(page, number, area);
        let rect = code.rect;
        match code.band {
            None => {
                prop_assert_eq!(frame, outline, "box {} of {:?}", number, rect);
                prop_assert!(
                    right <= area,
                    "box {number}: outline ends at {right} of {area}"
                );
            }
            // The outline scrolls with the code, and the frame is round what
            // the band shows, so their right sides are apart.
            Some(band) => {
                let [of_left, of_top, of_right, of_bottom] = frame;
                prop_assert_eq!(
                    [of_left, of_top, of_bottom],
                    [left, top, bottom],
                    "band {} of {:?}",
                    number,
                    rect
                );
                prop_assert!(
                    of_right <= area,
                    "band {number}: ends at {of_right} of {area}"
                );
                // Scrolled to its end, the outline ends where the area does.
                let shown = right - page.bands[band].most();
                prop_assert!(
                    (shown - area).abs() <= 0.501,
                    "band {number}: scrolled to its end, the outline ends at {shown} of {area}"
                );
            }
        }
        prop_assert!(left >= 0.0, "box {number}: starts at {left}");
        let rows = page.selected_rows(&Selected::Code(vec![number]));
        prop_assert_eq!(
            rows,
            vec![(code.band, top as u32..bottom as u32)],
            "pixel rows of box {} of {:?}",
            number,
            rect
        );
    }
    Ok(())
}

/// [`source`] with lines of `lengths`, laid out in text of `size` pixels on a
/// page `width` wide, in an area `area` wide, with rows `row` high.
fn outlined(
    size: f32,
    (width, area, row): (f32, f32, f32),
    wide: Wide,
    lengths: [usize; 4],
) -> Page {
    let frame = Frame {
        width,
        area,
        row,
        wide,
        ..FRAME
    };
    let look = Look { size, ..FRAMED };
    let document = parse(&source(lengths));
    let blocks: Vec<&Block> = document.blocks.iter().collect();
    lay_out(&blocks, &look, &Fonts::fixture(), (&Plain, &Plain), frame)
}

/// The smallest cases that the property found: at these sizes the pixel rows,
/// the right side of the frame and the page's edge came out a pixel apart.
#[test]
fn a_box_in_a_list_that_starts_between_pixels_has_the_same_whole_pixels() {
    for size in [8.0, 8.25, 19.5] {
        let page = outlined(size, (280.0, 280.0, 10.0), Wide::Wrap, [1; 4]);
        check(&page, 280.0).unwrap_or_else(|failed| panic!("size {size}: {failed}"));
    }
}

fn wide() -> impl Strategy<Value = Wide> {
    proptest::sample::select(vec![Wide::Wrap, Wide::Scroll])
}

proptest! {
    #![proptest_config(props_config())]

    /// Text of any size, or of a size in quarters of a pixel, which puts
    /// edges on exact halves, on an area as wide as the text or wider.
    #[test]
    #[ignore = "slow"]
    fn a_code_box_has_the_same_whole_pixels_wherever_it_is_used(
        size in prop_oneof![8.0f32..24.0, (32u16..96).prop_map(|at| f32::from(at) / 4.0)],
        (columns, cell_width, cell_height) in (40u16..=120, 7u16..=20, 10u16..=40),
        spare in 0u16..=40,
        wide in wide(),
        lengths in lengths(),
    ) {
        let width = f32::from(columns) * f32::from(cell_width);
        let area = width + f32::from(spare) * f32::from(cell_width);
        let page = outlined(size, (width, area, f32::from(cell_height)), wide, lengths);
        check(&page, area)?;
    }

    /// The same in the windows and cells of a terminal without colours, where
    /// the rows of the page that a box touches are those of its outline too.
    #[test]
    #[ignore = "slow"]
    fn a_code_box_has_the_same_whole_pixels_in_any_window(
        (columns, cell_width, cell_height) in (40u16..=120, 7u16..=20, 10u16..=40),
        zoom in 60u16..=150,
        wide in wide(),
        lengths in lengths(),
    ) {
        let caps = Capabilities {
            color: false,
            cell_pixels: Some((cell_width, cell_height)),
            ..Capabilities::kitty(columns)
        };
        let mut inputs = Inputs::new(caps);
        inputs.theme = crate::typeset::theme::Theme::default().without_colors();
        inputs.zoom = zoom;
        inputs.reading = Some(Reading {
            wide,
            ..Reading::fixture()
        });
        let document = parse(&source(lengths));
        let laid = driver::laid(Content::Document(&document), &inputs);
        let pages = engine::pages(laid.lines());
        prop_assert_eq!(pages.len(), 1);
        let parts = &pages[0].parts;
        let area = f32::from(parts.columns) * f32::from(cell_width);
        check(&parts.page, area)?;
        let height = f32::from(cell_height);
        let touched: Vec<_> = (parts.code_boxes().into_iter())
            .map(|(_, rows)| rows)
            .collect();
        let outlined: Vec<_> = (outlines(&parts.page).into_iter())
            .map(|[_, top, _, bottom]| {
                (top / height).floor() as usize..(bottom / height).ceil() as usize
            })
            .collect();
        prop_assert_eq!(touched, outlined);
    }
}
