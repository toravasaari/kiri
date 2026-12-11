//! The byte streams of frames with sixel pictures: outside tmux pinned as
//! they were before the tiles could be kept back from the cells, and
//! behind tmux with the tiles placed after the frame (`placed.rs`).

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
    frames_with(Sending::default(), images, caps, frames)
}

/// [`frames_of`] for a terminal with the facts of `sending`.
fn frames_with(
    sending: Sending,
    images: &Images,
    caps: &Capabilities,
    frames: &[Frame],
) -> Vec<String> {
    frames_by(Encoder::with(sending, caps), images, caps, frames)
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
    // Behind tmux, which places the tiles after the frame, the cells of
    // both are blank, and nothing but the tiles tells them apart.
    let caps = tmux_3_8();
    let frames = frames_of(&images, &caps, &[(&red, &[]), (&blue, &[]), (&blue, &[])]);
    let row = "ESC 7  ESC 8ESC [2C";
    assert!(
        frames[0].contains(&format!("ESC [2;1H{row}")),
        "{:?}",
        frames[0]
    );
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

/// sixel drawn behind tmux, named `name` and passing synchronized output as
/// `passes`, in a pane whose first cell is at `place` on the client's
/// screen, for sixels `max_width` pixels wide.
fn behind(
    name: Option<&str>,
    passes: Option<bool>,
    place: (u16, u16),
    max_width: u16,
) -> Capabilities {
    use crate::typeset::caps::{Carrier, PanePlace};
    let (row, column) = place;
    Capabilities {
        carrier: Carrier {
            name: name.map(str::to_owned),
            passes_synchronized_output: passes,
            place: Some(PanePlace { row, column }),
            ..Carrier::tmux()
        },
        ..sixel(max_width)
    }
}

/// tmux 3.8 in a pane at the top left of the client's screen.
fn tmux_3_8() -> Capabilities {
    behind(Some("tmux 3.8"), None, (1, 1), 1000)
}

/// The tile of a row of the 2 × 2 cell picture in red, as the passthrough
/// carries it: every ESC doubled.
const RED_TILE_WRAPPED: &str = "ESC ESC P0;1;0q\"1;1;20;20#0;2;78;0;0#0!20~-#0!20~-#0!20~-#0!20B\
                                ESC ESC \\";

/// A row of a picture whose tiles were kept back: its blank cells alone.
const BLANK_ROW: &str = "ESC 7  ESC 8ESC [2C";

/// The red tile placed at `row` and `column` of the client's screen.
fn red_placed(row: usize, column: usize) -> String {
    format!("ESC Ptmux;ESC ESC [{row};{column}H{RED_TILE_WRAPPED}ESC \\")
}

#[test]
fn behind_tmux_the_tiles_go_after_the_frame_each_in_a_passthrough_with_its_cell() {
    let (images, placements) = pictures(2, 2, &[("s.png", [200, 0, 0])]);
    let (before, after) = (
        lines("above", &placements[0]),
        lines("ABOVE", &placements[0]),
    );
    let frames = |caps: &Capabilities| frames_of(&images, caps, &[(&before, &[]), (&after, &[])]);
    let tmux = frames(&tmux_3_8());
    // One order for every tmux: 3.6, which drops the update, and one that
    // names no version write what 3.8 does.
    let tmux_3_6 = behind(Some("tmux 3.6"), Some(false), (1, 1), 1000);
    assert_eq!(frames(&tmux_3_6), tmux, "tmux 3.6");
    let unnamed = behind(None, Some(false), (1, 1), 1000);
    assert_eq!(frames(&unnamed), tmux, "a tmux that names no version");
    // The update ends, the scroll region is reset, and each row's tile goes
    // to its cell: the rows of the window are those of the client here.
    let first = format!(
        "ESC [?2026hESC [HESC [2JESC [1;1HaboveESC [2;1H{BLANK_ROW}ESC [3;1H{BLANK_ROW}\
         ESC [?2026lESC [r{}{}",
        red_placed(2, 1),
        red_placed(3, 1),
    );
    assert_eq!(tmux[0], first);
    // A frame that writes no row of the picture sends no tile.
    assert_eq!(
        tmux[1],
        "ESC [?2026hESC [1;1HESC [2KESC [1;1HABOVEESC [?2026l"
    );
}

#[test]
fn behind_tmux_a_pane_right_of_a_split_below_a_status_line_places_from_its_first_cell() {
    let (images, placements) = pictures(2, 2, &[("s.png", [200, 0, 0])]);
    let rows = lines("above", &placements[0]);
    // The pane's first cell is on the client's row 2, below the status
    // line, and column 41, right of a pane 39 cells wide and its border.
    let caps = behind(Some("tmux 3.8"), None, (2, 41), 1000);
    let frames = frames_of(&images, &caps, &[(&rows, &[])]);
    let placed = format!("ESC [r{}{}", red_placed(3, 41), red_placed(4, 41));
    assert!(frames[0].ends_with(&placed), "{:?}", frames[0]);
    // The cells themselves are written where tmux puts the pane's.
    assert!(
        frames[0].contains(&format!("ESC [2;1H{BLANK_ROW}")),
        "{:?}",
        frames[0]
    );
}

#[test]
fn behind_tmux_two_tiles_of_a_row_are_placed_each_at_its_column() {
    let (images, placements) = pictures(2, 2, &[("s.png", [200, 0, 0])]);
    let rows = lines("above", &placements[0]);
    let caps = behind(Some("tmux 3.8"), None, (1, 1), 10);
    let frames = frames_of(&images, &caps, &[(&rows, &[])]);
    let tile = "ESC ESC P0;1;0q\"1;1;10;20#0;2;78;0;0#0!10~-#0!10~-#0!10~-#0!10BESC ESC \\";
    let placed =
        |row: usize, column: usize| format!("ESC Ptmux;ESC ESC [{row};{column}H{tile}ESC \\");
    let expected = format!(
        "ESC [r{}{}{}{}",
        placed(2, 1),
        placed(2, 2),
        placed(3, 1),
        placed(3, 2)
    );
    assert!(frames[0].ends_with(&expected), "{:?}", frames[0]);
}

#[test]
fn behind_tmux_a_bar_over_a_picture_is_written_again_after_its_tiles() {
    let (images, placements) = pictures(2, 2, &[("s.png", [200, 0, 0])]);
    let rows = lines("above", &placements[0]);
    let frames = frames_of(&images, &tmux_3_8(), &[(&rows, &[(2, 1, "bar")])]);
    // The bar is written as a frame writes it, and again after the tiles,
    // whose pixels would cover it otherwise; the picture's other row has
    // no bar to write again.
    let expected = format!(
        "ESC [?2026hESC [HESC [2JESC [1;1HaboveESC [2;1H{BLANK_ROW}ESC [3;1H{BLANK_ROW}\
         ESC [2;1HbarESC [?2026lESC [r{}{}ESC [2;1Hbar",
        red_placed(2, 1),
        red_placed(3, 1),
    );
    assert_eq!(frames[0], expected);
}

#[test]
fn behind_tmux_a_frame_that_writes_a_cell_beside_a_pictures_row_sends_that_rows_tiles_again() {
    let (images, placements) = pictures(2, 2, &[("s.png", [200, 0, 0])]);
    let picture = lines("above", &placements[0]);
    let (before, after) = (
        [text(""), text("x"), text("")],
        [text(""), text("y"), text("")],
    );
    let caps = tmux_3_8();
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let mut writer = Writer::new(&images, &caps, Page::default(), &mut encoder);
    let mut presenter = Presenter::default();
    let mut frame = |beside: &[Line]| {
        // The picture on the left, the text beside it in an area of its own.
        let scene = Scene {
            window: (20, 3),
            surfaces: vec![
                Surface::Lines {
                    area: Area {
                        column: 1,
                        row: 1,
                        columns: 10,
                        rows: 3,
                    },
                    lines: &picture,
                    dim: false,
                },
                Surface::Lines {
                    area: Area {
                        column: 11,
                        row: 1,
                        columns: 10,
                        rows: 3,
                    },
                    lines: beside,
                    dim: false,
                },
            ],
        };
        let mut out = Vec::new();
        presenter.present(&scene, &mut writer, &mut out).unwrap();
        String::from_utf8(out).unwrap().replace('\x1b', "ESC ")
    };
    let _ = frame(&before);
    let second = frame(&after);
    // tmux 3.7 and later redraw the whole of a row the frame touched, so
    // the tile of the picture's row 2 goes again, and row 3's does not.
    let expected = format!(
        "ESC [?2026hESC [2;11HESC [10XESC [2;11HyESC [?2026lESC [r{}",
        red_placed(2, 1)
    );
    assert_eq!(second, expected);
}

#[test]
fn behind_tmux_a_pane_that_moved_has_its_frame_drawn_whole_at_the_new_place() {
    use crate::typeset::caps::PanePlace;
    let (images, placements) = pictures(2, 2, &[("s.png", [200, 0, 0])]);
    let rows = lines("above", &placements[0]);
    let caps = tmux_3_8();
    let mut moved = caps.clone();
    moved.carrier.place = Some(PanePlace { row: 5, column: 7 });
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let mut presenter = Presenter::default();
    let scene = Scene {
        window: (20, 3),
        surfaces: vec![Surface::Lines {
            area: Area::window((20, 3)),
            lines: &rows,
            dim: false,
        }],
    };
    let mut frame = |caps: &Capabilities| {
        let mut writer = Writer::new(&images, caps, Page::default(), &mut encoder);
        let mut out = Vec::new();
        presenter.present(&scene, &mut writer, &mut out).unwrap();
        String::from_utf8(out).unwrap().replace('\x1b', "ESC ")
    };
    let _ = frame(&caps);
    // The same frame at the same place writes nothing; at another place
    // the tiles on the screen are where the pane was, so it is drawn whole.
    assert_eq!(frame(&caps), "ESC [?2026hESC [?2026l");
    let second = frame(&moved);
    assert!(second.contains("ESC [2J"), "{second:?}");
    let placed = format!("ESC [r{}{}", red_placed(6, 7), red_placed(7, 7));
    assert!(second.ends_with(&placed), "{second:?}");
}

#[test]
fn behind_tmux_a_picture_in_an_area_right_of_another_is_placed_from_the_area_s_column() {
    let (images, placements) = pictures(2, 2, &[("s.png", [200, 0, 0])]);
    let picture = lines("above", &placements[0]);
    let beside = [text("a"), text("b"), text("c")];
    // A pane at column 41 below a status line; the picture's area starts at
    // the pane's column 6, beside an area of 5 columns.
    let caps = behind(Some("tmux 3.8"), None, (2, 41), 1000);
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let mut writer = Writer::new(&images, &caps, Page::default(), &mut encoder);
    let area = |column, columns| Area {
        column,
        row: 1,
        columns,
        rows: 3,
    };
    let scene = Scene {
        window: (20, 3),
        surfaces: vec![
            Surface::Lines {
                area: area(1, 5),
                lines: &beside,
                dim: false,
            },
            Surface::Lines {
                area: area(6, 15),
                lines: &picture,
                dim: false,
            },
        ],
    };
    let mut out = Vec::new();
    Presenter::default()
        .present(&scene, &mut writer, &mut out)
        .unwrap();
    let frame = String::from_utf8(out).unwrap().replace('\x1b', "ESC ");
    // Window rows 2 and 3 are the client's 3 and 4; the area's first cell
    // is the client's column 41 + 6 - 1.
    let placed = format!("ESC [r{}{}", red_placed(3, 46), red_placed(4, 46));
    assert!(frame.ends_with(&placed), "{frame:?}");
    assert!(
        frame.contains(&format!("ESC [2;6H{BLANK_ROW}")),
        "{frame:?}"
    );
}

/// [`frames_with`] for a terminal of [`padding`].
fn frames_with_padding(
    images: &Images,
    (caps, sending): &(Capabilities, Sending),
    frames: &[Frame],
) -> Vec<String> {
    frames_with(*sending, images, caps, frames)
}

/// A sixel terminal that pads a picture to bands of six pixels, as zellij
/// does: a picture one row high moves the cursor two rows.
fn padding() -> (Capabilities, Sending) {
    let sending = Sending {
        pads_sixel_to_bands: true,
        ..Sending::default()
    };
    (sixel(1000), sending)
}

/// `height` lines of text with a picture one row high on row `at`, from 1.
fn with_picture_at(at: usize, height: usize, placement: &Rc<Placement>) -> Vec<Line> {
    (1..=height)
        .map(|row| match row == at {
            true => Line::image(Rc::clone(placement), 0),
            false => text("text"),
        })
        .collect()
}

const REGION: &str = "ESC [1;2r";
const NO_REGION: &str = "ESC [r";

#[test]
fn a_picture_row_that_would_scroll_the_pane_is_written_inside_a_scroll_region() {
    let (images, placements) = pictures(2, 1, &[("s.png", [200, 0, 0])]);
    let lines = with_picture_at(3, 4, &placements[0]);
    let frames = frames_with_padding(&images, &padding(), &[(&lines, &[])]);
    // The region is set before the move, as setting it homes the cursor,
    // and reset after the row; the rows beside it are written outside.
    let guarded = format!("{REGION}ESC [3;1H{RED_ROW}{NO_REGION}");
    assert!(frames[0].contains(&guarded), "{:?}", frames[0]);
    assert_eq!(frames[0].matches(REGION).count(), 1, "{:?}", frames[0]);
    assert_eq!(frames[0].matches(NO_REGION).count(), 1, "{:?}", frames[0]);
    assert!(frames[0].contains("ESC [2;1Htext"), "{:?}", frames[0]);
    assert!(frames[0].contains("ESC [4;1Htext"), "{:?}", frames[0]);
}

#[test]
fn a_changed_picture_row_is_guarded_when_it_is_written_alone() {
    let (images, placements) = pictures(2, 1, &[("a.png", [200, 0, 0]), ("b.png", [0, 0, 200])]);
    let (red, blue) = (
        with_picture_at(3, 4, &placements[0]),
        with_picture_at(3, 4, &placements[1]),
    );
    let frames = frames_with_padding(&images, &padding(), &[(&red, &[]), (&blue, &[])]);
    assert_eq!(frames[1].matches(REGION).count(), 1, "{:?}", frames[1]);
    assert_eq!(frames[1].matches(NO_REGION).count(), 1, "{:?}", frames[1]);
    assert!(
        frames[1].contains(&format!("{REGION}ESC [3;1H")),
        "{:?}",
        frames[1]
    );
    // The rows that did not change are not written, and not guarded.
    assert!(!frames[1].contains("text"), "{:?}", frames[1]);
}

#[test]
fn a_terminal_that_moves_the_cursor_one_row_needs_no_region_above_the_last_row() {
    let (images, placements) = pictures(2, 1, &[("s.png", [200, 0, 0])]);
    let lines = with_picture_at(3, 4, &placements[0]);
    let frames = frames_of(&images, &sixel(1000), &[(&lines, &[])]);
    assert!(!frames[0].contains("ESC [1;2r"), "{:?}", frames[0]);
    assert!(!frames[0].contains("ESC [r"), "{:?}", frames[0]);
}

#[test]
fn the_region_is_set_where_the_picture_row_and_the_rows_it_moves_pass_the_window() {
    let (images, placements) = pictures(2, 1, &[("s.png", [200, 0, 0])]);
    // The window's height, the picture's row from 1, and whether it is
    // guarded: a row plus two rows moved past the height is; a window of
    // three rows or fewer is left alone, as the region would be the whole
    // of it.
    let cases = [
        (3, 2, false),
        (3, 3, false),
        (4, 2, false),
        (4, 3, true),
        (4, 4, true),
        (5, 3, false),
        (5, 4, true),
        (5, 5, true),
    ];
    for (height, at, guarded) in cases {
        let lines = with_picture_at(at, height, &placements[0]);
        let frames = frames_with_padding(&images, &padding(), &[(&lines, &[])]);
        let count = frames[0].matches(REGION).count();
        assert_eq!(count, usize::from(guarded), "{height} rows, row {at}");
        assert_eq!(frames[0].matches(NO_REGION).count(), count, "{height} {at}");
    }
}

#[test]
fn a_terminal_that_moves_one_row_guards_a_picture_on_the_last_row_only() {
    let (images, placements) = pictures(2, 1, &[("s.png", [200, 0, 0])]);
    for (at, guarded) in [(3, false), (4, true)] {
        let lines = with_picture_at(at, 4, &placements[0]);
        let frames = frames_of(&images, &sixel(1000), &[(&lines, &[])]);
        assert_eq!(
            frames[0].matches(REGION).count(),
            usize::from(guarded),
            "row {at}"
        );
    }
}

#[test]
fn behind_tmux_a_picture_row_is_not_guarded_as_its_tiles_go_by_passthrough() {
    let (images, placements) = pictures(2, 1, &[("s.png", [200, 0, 0])]);
    let caps = tmux_3_8();
    let sending = Sending {
        pads_sixel_to_bands: true,
        ..Sending::default()
    };
    let lines = with_picture_at(3, 4, &placements[0]);
    let frames = frames_with(sending, &images, &caps, &[(&lines, &[])]);
    // The frame's own reset after the update stays; no region is set.
    assert!(!frames[0].contains(REGION), "{:?}", frames[0]);
}

#[test]
fn a_changed_picture_row_on_the_last_row_in_zellij_is_erased_by_spaces_and_then_guarded() {
    let (images, placements) = pictures(2, 1, &[("a.png", [200, 0, 0]), ("b.png", [0, 0, 200])]);
    let (caps, sending) = padding();
    let sending = Sending {
        erase_keeps_sixel: true,
        ..sending
    };
    let (red, blue) = (
        with_picture_at(4, 4, &placements[0]),
        with_picture_at(4, 4, &placements[1]),
    );
    let frames = frames_with(sending, &images, &caps, &[(&red, &[]), (&blue, &[])]);
    // The row is erased with the window's 20 spaces between a saved cursor and its
    // restoring, then the region is set, the
    // cursor moved, the row written and the region reset.
    let erase = format!("ESC [4;1HESC 7\r{}ESC 8", " ".repeat(20));
    let row = "ESC 7  ESC 8ESC P0;1;0q\"1;1;20;20#0;2;0;0;78#0!20~-#0!20~-#0!20~-#0!20BESC \\ESC 8ESC [2C";
    let expected = format!("ESC [?2026h{erase}{REGION}ESC [4;1H{row}{NO_REGION}ESC [?2026l");
    assert_eq!(frames[1], expected);
}
