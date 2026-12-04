//! The byte streams of frames with sixel pictures, pinned as they were
//! before the tiles could be kept back from the cells (the adapter's
//! `keep_tiles`): the frames written with the setting off stay what they
//! are.

use std::rc::Rc;

use super::*;
use crate::present::adapter::Sending;
use crate::present::encoder::Encoder;
use crate::present::output::Page;
use crate::present::scene::Area;
use crate::typeset::caps::{Capabilities, Graphics, SixelGraphics};
use crate::typeset::images::size::{Placement, Shows, Size};
use crate::typeset::images::{ImageKey, Images, Source};
use crate::typeset::style::{Line, Span, Style};

/// The pictures of `columns` × `rows` cells of 10 × 20 pixels, each in one
/// colour, and their placements.
fn pictures(columns: u16, rows: u16, colours: &[(&str, [u8; 3])]) -> (Images, Vec<Rc<Placement>>) {
    let mut images = Images::new();
    let mut placements = Vec::new();
    for (name, colour) in colours {
        let placement = add(&mut images, (columns, rows), name, *colour);
        placements.push(placement);
    }
    (images, placements)
}

/// Adds the picture `name` of `columns` × `rows` cells in `colour` to
/// `images`: its placement.
fn add(
    images: &mut Images,
    (columns, rows): (u16, u16),
    name: &str,
    colour: [u8; 3],
) -> Rc<Placement> {
    let (width, height) = (10 * u32::from(columns), 20 * u32::from(rows));
    let size = Size {
        width,
        height,
        columns,
        rows,
    };
    let [r, g, b] = colour;
    let pixels = image::RgbaImage::from_pixel(width, height, image::Rgba([r, g, b, 255]));
    images.insert(name, Ok(Source::Raster(pixels)));
    Rc::new(Placement::block(ImageKey::from(name), size, Shows::Image))
}

/// A sixel terminal that takes sixels `max_width` pixels wide.
fn sixel(max_width: u16) -> Capabilities {
    Capabilities {
        graphics: Graphics::Sixel(SixelGraphics {
            max_width,
            ..SixelGraphics::unknown(None)
        }),
        ..Capabilities::sixel(20)
    }
}

/// A frame: its lines, and the bars over them as row, column and text.
type Frame<'a> = (&'a [Line], &'a [(usize, usize, &'a str)]);

/// What presenting each of `frames` writes, in a window of 20 columns, with
/// `caps`.
fn frames_of(images: &Images, caps: &Capabilities, frames: &[Frame]) -> Vec<String> {
    frames_by(
        Encoder::with(Sending::default(), caps),
        images,
        caps,
        frames,
    )
}

/// [`frames_of`], with the tiles of the rows kept back from their cells.
fn frames_keeping(images: &Images, caps: &Capabilities, frames: &[Frame]) -> Vec<String> {
    let encoder = Encoder::keeping_tiles(Sending::default(), caps);
    frames_by(encoder, images, caps, frames)
}

fn frames_by(
    mut encoder: Encoder,
    images: &Images,
    caps: &Capabilities,
    frames: &[Frame],
) -> Vec<String> {
    let mut presenter = Presenter::default();
    let mut writer = Writer::new(images, caps, Page::default(), &mut encoder);
    let rows = frames
        .iter()
        .map(|(lines, _)| lines.len())
        .max()
        .unwrap_or(0) as u16;
    frames
        .iter()
        .map(|(lines, bars)| {
            let spans: Vec<Vec<Span>> = bars
                .iter()
                .map(|(_, _, text)| vec![Span::new(text, Style::default())])
                .collect();
            let mut surfaces = vec![Surface::Lines {
                area: Area::window((20, rows)),
                lines,
                dim: false,
            }];
            for ((row, column, _), spans) in bars.iter().zip(&spans) {
                surfaces.push(Surface::Bar {
                    row: *row,
                    column: *column,
                    spans,
                });
            }
            let scene = Scene {
                window: (20, rows),
                surfaces,
            };
            let mut out = Vec::new();
            presenter.present(&scene, &mut writer, &mut out).unwrap();
            String::from_utf8(out).unwrap().replace('\x1b', "ESC ")
        })
        .collect()
}

fn text(text: &str) -> Line {
    Line::new(vec![Span::new(text, Style::default())])
}

/// The lines of a text row and the two rows of a picture.
fn lines(text: &str, placement: &Rc<Placement>) -> [Line; 3] {
    [
        self::text(text),
        Line::image(Rc::clone(placement), 0),
        Line::image(Rc::clone(placement), 1),
    ]
}

/// A row of the 2 × 2 cell picture in red, in sixel: the blank cells, the
/// sixel drawn over them from the saved cursor, and a step past them.
const RED_ROW: &str = "ESC 7  ESC 8ESC P0;1;0q\"1;1;20;20#0;2;78;0;0#0!20~-#0!20~-#0!20~-#0!20B\
                       ESC \\ESC 8ESC [2C";

#[test]
fn the_rows_of_a_picture_are_blank_cells_with_their_sixel_and_a_changed_row_is_written_alone() {
    let (images, placements) = pictures(2, 2, &[("s.png", [200, 0, 0])]);
    let (before, after) = (
        lines("above", &placements[0]),
        lines("ABOVE", &placements[0]),
    );
    let frames = frames_of(&images, &sixel(1000), &[(&before, &[]), (&after, &[])]);
    let first = format!(
        "ESC [?2026hESC [HESC [2JESC [1;1HaboveESC [2;1H{RED_ROW}ESC [3;1H{RED_ROW}ESC [?2026l"
    );
    assert_eq!(frames[0], first);
    // Only the text row changed: the picture's rows are left alone.
    let second = "ESC [?2026hESC [1;1HESC [2KESC [1;1HABOVEESC [?2026l";
    assert_eq!(frames[1], second);
}

#[test]
fn a_row_wider_than_the_terminal_takes_is_tiles_side_by_side() {
    let (images, placements) = pictures(2, 2, &[("s.png", [200, 0, 0])]);
    let rows = lines("above", &placements[0]);
    let frames = frames_of(&images, &sixel(10), &[(&rows, &[])]);
    let tile = "ESC P0;1;0q\"1;1;10;20#0;2;78;0;0#0!10~-#0!10~-#0!10~-#0!10B\
                ESC \\ESC 8";
    let row = format!("ESC 7  ESC 8{tile}ESC [1C{tile}ESC [2C");
    let expected =
        format!("ESC [?2026hESC [HESC [2JESC [1;1HaboveESC [2;1H{row}ESC [3;1H{row}ESC [?2026l");
    assert_eq!(frames[0], expected);
}

#[test]
fn a_bar_over_a_picture_is_written_after_its_row() {
    let (images, placements) = pictures(2, 2, &[("s.png", [200, 0, 0])]);
    let rows = lines("above", &placements[0]);
    let frames = frames_of(&images, &sixel(1000), &[(&rows, &[(2, 1, "bar")])]);
    let expected = format!(
        "ESC [?2026hESC [HESC [2JESC [1;1HaboveESC [2;1H{RED_ROW}ESC [3;1H{RED_ROW}\
         ESC [2;1HbarESC [?2026l"
    );
    assert_eq!(frames[0], expected);
}

#[test]
fn another_picture_on_the_same_rows_is_a_changed_row() {
    let (images, placements) = pictures(2, 2, &[("s.png", [200, 0, 0]), ("t.png", [0, 0, 200])]);
    let (red, blue) = (lines("same", &placements[0]), lines("same", &placements[1]));
    let frames = frames_of(&images, &sixel(1000), &[(&red, &[]), (&blue, &[])]);
    // Both rows of the picture are written again, and the text is not.
    assert_eq!(frames[1].matches("ESC P0").count(), 2, "{:?}", frames[1]);
    assert!(!frames[1].contains("same"), "{:?}", frames[1]);
    assert!(frames[1].contains("#0;2;0;0;78"), "{:?}", frames[1]);
}

#[test]
fn with_the_tiles_kept_back_another_picture_on_the_same_cells_is_still_a_changed_row() {
    let (images, placements) = pictures(2, 2, &[("s.png", [200, 0, 0]), ("t.png", [0, 0, 200])]);
    let (red, blue) = (lines("same", &placements[0]), lines("same", &placements[1]));
    let caps = sixel(1000);
    // The cells of both are blank, and nothing but the tiles tells them apart.
    let frames = frames_keeping(&images, &caps, &[(&red, &[]), (&blue, &[]), (&blue, &[])]);
    assert!(!frames[0].contains("ESC P0"), "{:?}", frames[0]);
    let row = "ESC 7  ESC 8ESC [2C";
    assert!(
        frames[1].contains(&format!("ESC [2;1H{row}")),
        "{:?}",
        frames[1]
    );
    assert!(
        frames[1].contains(&format!("ESC [3;1H{row}")),
        "{:?}",
        frames[1]
    );
    // The same picture again: the rows are left alone.
    assert!(!frames[2].contains("ESC [2;1H"), "{:?}", frames[2]);
    assert!(!frames[2].contains("ESC [3;1H"), "{:?}", frames[2]);
}
