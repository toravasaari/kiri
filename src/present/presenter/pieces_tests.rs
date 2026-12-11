//! The pieces of the placed adapter through the presenter, on a screen
//! that keeps placements as zellij does (`frontend::sim::screen`): after
//! each frame exactly the pieces the scene shows are placed, each cell
//! once, none under a bar and none stuck.

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use super::*;
use crate::frontend::sim::screen::Screen;
use crate::present::adapter::Sending;
use crate::present::chosen::Chosen;
use crate::present::encoder::Encoder;
use crate::present::kitty::graphics::PIECE_Z;
use crate::present::kitty::placed::Placed;
use crate::present::output::Page;
use crate::present::scene::Area;
use crate::typeset::caps::{Capabilities, Playback};
use crate::typeset::images::size::{Placement, Shows, Size};
use crate::typeset::images::{ImageKey, Images, Source};
use crate::typeset::style::{Line, Span, Style};

#[cfg(test)]
mod props;

/// The pictures of the document: name, cells across and down.
const PICTURES: [(&str, u16, u16); 2] = [("a.png", 3, 3), ("b.png", 4, 2)];

/// The pixels of a cell.
const CELL: (u16, u16) = (10, 20);

/// A line of the document.
#[derive(Debug, Clone, Copy)]
pub(super) enum Item {
    Text(&'static str),
    /// Row `row` of picture `picture`, `indent` cells from the left.
    Image {
        picture: usize,
        row: u16,
        indent: u16,
    },
}

/// The rows of `picture` with `indent`.
fn rows_of(picture: usize, indent: u16) -> impl Iterator<Item = Item> {
    (0..PICTURES[picture].2).map(move |row| Item::Image {
        picture,
        row,
        indent,
    })
}

/// A document of text and pictures, one of them twice.
pub(super) fn document() -> Vec<Item> {
    let mut items = vec![Item::Text("one")];
    items.extend(rows_of(0, 0));
    items.push(Item::Text("two"));
    items.extend(rows_of(1, 2));
    items.push(Item::Text("three"));
    items.extend(rows_of(0, 4));
    items.extend([Item::Text("four"), Item::Text("five")]);
    items.extend(rows_of(1, 0));
    items.push(Item::Text("end"));
    items
}

/// What happens to the screen before a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Before {
    Nothing,
    /// The presenter forgets what the screen shows, as on a redraw.
    Forget,
    /// The terminal lost what it showed, its images too.
    Lose,
}

/// Bars over rows `rows` from column `column`, `columns` across: a panel
/// over several rows, a notice over one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Bars {
    pub rows: Range<usize>,
    pub column: usize,
    pub columns: usize,
}

/// One frame of the pager, as the tests describe it.
#[derive(Debug, Clone)]
pub(super) struct Frame {
    pub window: (u16, u16),
    /// The document's line at the top of the view.
    pub top: usize,
    /// Whether a sidebar of 6 columns is on the left.
    pub sidebar: bool,
    /// A panel, which shades the document behind it.
    pub panel: Option<Bars>,
    /// A notice.
    pub notice: Option<Bars>,
    pub before: Before,
    /// Which of two documents is shown, 0 or 1: the same lines, whose
    /// pictures have the same pixels under keys of their own.
    pub document: usize,
}

impl Frame {
    pub(super) fn at(window: (u16, u16), top: usize) -> Self {
        Self {
            window,
            top,
            sidebar: false,
            panel: None,
            notice: None,
            before: Before::Nothing,
            document: 0,
        }
    }

    /// The document's area.
    fn area(&self) -> Area {
        let side = if self.sidebar { 6 } else { 0 };
        Area {
            column: 1 + side,
            columns: usize::from(self.window.0) - side,
            ..Area::window(self.window)
        }
    }

    fn bars(&self) -> impl Iterator<Item = &Bars> {
        self.panel.iter().chain(&self.notice)
    }
}

/// The capabilities of a terminal that the placed adapter draws on: kitty's,
/// without playback, as step 6 sets them.
fn caps() -> Capabilities {
    Capabilities {
        cell_pixels: Some(CELL),
        playback: Playback::None,
        ..Capabilities::kitty(40)
    }
}

/// The images of [`PICTURES`], each in a colour of its own, and their
/// placements, in each of the two documents.
fn pictures() -> (Images, [Vec<Rc<Placement>>; 2]) {
    let mut images = Images::new();
    let mut placements = [Vec::new(), Vec::new()];
    for (n, (name, columns, rows)) in PICTURES.into_iter().enumerate() {
        let (width, height) = (columns * CELL.0, rows * CELL.1);
        let colour = image::Rgba([200, 40 * n as u8, 0, 255]);
        let pixels = image::RgbaImage::from_pixel(width.into(), height.into(), colour);
        for (document, placements) in placements.iter_mut().enumerate() {
            let key = ImageKey::from(name).in_document(document);
            images.insert(key.clone(), Ok(Source::Raster(pixels.clone())));
            placements.push(Rc::new(Placement::block(
                key,
                Size {
                    width: width.into(),
                    height: height.into(),
                    columns,
                    rows,
                },
                Shows::Image,
            )));
        }
    }
    (images, placements)
}

fn lines(items: &[Item], placements: &[Rc<Placement>]) -> Vec<Line> {
    (items.iter())
        .map(|item| match *item {
            Item::Text(text) => Line::new(vec![Span::new(text, Style::default())]),
            Item::Image {
                picture,
                row,
                indent,
            } => Line {
                lead: vec![Span::new(&" ".repeat(indent.into()), Style::default())],
                ..Line::image(placements[picture].clone(), row)
            },
        })
        .collect()
}

/// The cells of the window the scene of `frame` shows pictures on, and
/// what each shows: the picture, its row and its column.
fn expected(frame: &Frame, items: &[Item]) -> BTreeMap<(usize, usize), (usize, u16, u16)> {
    let area = frame.area();
    let mut cells = BTreeMap::new();
    for r in 0..area.rows {
        let Some(Item::Image {
            picture,
            row,
            indent,
        }) = items.get(frame.top + r)
        else {
            continue;
        };
        let start = area.column + usize::from(*indent);
        for c in 0..PICTURES[*picture].1 {
            let column = start + usize::from(c);
            if column < area.column + area.columns {
                cells.insert((area.row + r, column), (*picture, *row, c));
            }
        }
    }
    for bars in frame.bars() {
        for row in bars.rows.clone() {
            for column in bars.column..bars.column + bars.columns {
                cells.remove(&(row, column));
            }
        }
    }
    cells
}

/// Whether the pieces on `screen` are exactly those of `expected`: each
/// cell covered once, by the row and the columns of its picture, every
/// picture under one id, and nothing stuck. `ids` keeps the id each
/// picture was seen under.
fn check(
    screen: &Screen,
    expected: &BTreeMap<(usize, usize), (usize, u16, u16)>,
    ids: &mut HashMap<usize, u32>,
) -> Result<(), String> {
    if !screen.stuck().is_empty() {
        return Err(format!("stuck: {:?}", screen.stuck()));
    }
    let (width, height) = (u32::from(CELL.0), u32::from(CELL.1));
    let mut covered = BTreeMap::new();
    for piece in screen.placements().iter().filter(|p| p.z == PIECE_Z) {
        if piece.rows != 1 || piece.height != height || piece.width != piece.columns * width {
            return Err(format!("not one row of cells: {piece:?}"));
        }
        for k in 0..piece.columns {
            let cell = (piece.row, piece.column + k as usize);
            let Some(&(picture, row, column)) = expected.get(&cell) else {
                return Err(format!("a piece on {cell:?}, where none is: {piece:?}"));
            };
            if covered.insert(cell, piece.clone()).is_some() {
                return Err(format!("{cell:?} covered twice: {piece:?}"));
            }
            let shows = (piece.y / height, piece.x / width + k);
            if shows != (u32::from(row), u32::from(column)) {
                return Err(format!("{cell:?} shows {shows:?}, not {row}, {column}"));
            }
            if *ids.entry(picture).or_insert(piece.image) != piece.image {
                return Err(format!("picture {picture} under two ids: {piece:?}"));
            }
        }
    }
    if let Some(cell) = expected.keys().find(|cell| !covered.contains_key(cell)) {
        return Err(format!("{cell:?} has no piece"));
    }
    let distinct: std::collections::HashSet<_> = ids.values().collect();
    if distinct.len() != ids.len() {
        return Err(format!("two pictures under one id: {ids:?}"));
    }
    Ok(())
}

/// The facts of zellij, which the table names.
fn zellij() -> Sending {
    Sending {
        stops_storing_images: true,
        loses_images_on_resize: true,
        ..Sending::default()
    }
}

/// What the pager writes for each of `frames` on the document of `items`,
/// and then as it quits, the last of them: each checked on a screen as
/// zellij keeps it, the first failure as the error. A frame that shows the
/// other document has the encoder keep its images alone first, as the
/// pager does with a new layout.
pub(super) fn run(items: &[Item], frames: &[Frame]) -> Result<Vec<String>, String> {
    let (images, placements) = pictures();
    let documents = placements.map(|placements| lines(items, &placements));
    let caps = caps();
    let mut encoder = Encoder::with_adapter(zellij(), Chosen::Placed(Placed::new(zellij())));
    let mut presenter = Presenter::default();
    let mut screen = Screen::new();
    let mut ids = HashMap::new();
    let mut written = Vec::new();
    {
        let mut kept = 0;
        let mut writer = Writer::new(&images, &caps, Page::default(), &mut encoder);
        for (n, frame) in frames.iter().enumerate() {
            if frame.document != kept {
                kept = frame.document;
                drop(writer);
                encoder.keep(&documents[kept], &caps);
                writer = Writer::new(&images, &caps, Page::default(), &mut encoder);
            }
            let document = &documents[frame.document];
            match frame.before {
                Before::Nothing => {}
                Before::Forget => presenter.forget(),
                Before::Lose => presenter.lost(&mut writer),
            }
            let area = frame.area();
            let shown = &document[frame.top.min(document.len())..];
            let shown = &shown[..shown.len().min(area.rows)];
            let side: Vec<Line> = (0..area.rows)
                .map(|_| Line::new(vec![Span::new("side", Style::default())]))
                .collect();
            let spans: Vec<(usize, usize, Vec<Span>)> = (frame.bars())
                .flat_map(|bars| {
                    (bars.rows.clone()).map(|row| {
                        let text = "#".repeat(bars.columns);
                        (row, bars.column, vec![Span::new(&text, Style::default())])
                    })
                })
                .collect();
            let shaded = [area];
            let mut surfaces = Vec::new();
            if frame.sidebar {
                surfaces.push(Surface::Lines {
                    area: Area {
                        columns: 6,
                        ..Area::window(frame.window)
                    },
                    lines: &side,
                    dim: frame.panel.is_some(),
                });
            }
            surfaces.push(Surface::Lines {
                area,
                lines: shown,
                dim: frame.panel.is_some(),
            });
            if frame.panel.is_some() {
                surfaces.push(Surface::Shade { areas: &shaded });
            }
            for (row, column, spans) in &spans {
                surfaces.push(Surface::Bar {
                    row: *row,
                    column: *column,
                    spans,
                });
            }
            let scene = Scene {
                window: frame.window,
                surfaces,
            };
            let mut out = Vec::new();
            presenter
                .present(&scene, &mut writer, &mut out)
                .map_err(|e| e.to_string())?;
            let out = String::from_utf8(out).unwrap();
            screen.feed(&out);
            check(&screen, &expected(frame, items), &mut ids)
                .map_err(|e| format!("frame {n} ({frame:?}): {e}\n{out:?}"))?;
            written.push(out);
        }
    }
    let mut out = Vec::new();
    presenter.close(&mut encoder, &mut out).unwrap();
    encoder.close(&mut out).unwrap();
    let out = String::from_utf8(out).unwrap();
    screen.feed(&out);
    check(&screen, &BTreeMap::new(), &mut ids).map_err(|e| format!("quitting: {e}\n{out:?}"))?;
    written.push(out);
    Ok(written)
}

/// `out` with each escape sequence on a line of its own, its ESC shown as
/// `ESC`, an image's data as its length.
fn escaped(out: &str) -> String {
    (out.split('\x1b'))
        .filter(|piece| !piece.is_empty())
        .map(|piece| match piece.split_once(';') {
            Some((keys, data)) if piece.starts_with("_G") && data.len() > 8 => {
                format!("ESC{keys};<{} bytes>\\", data.len() - 1)
            }
            _ => format!("ESC{}", piece.escape_debug()),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The bytes of the frames of `frames` after the first, and of quitting,
/// for a snapshot; every frame checked.
fn after_the_first(frames: &[Frame]) -> String {
    let written = run(&document(), frames).unwrap_or_else(|e| panic!("{e}"));
    let (quitting, frames) = written[1..].split_last().unwrap();
    // The encoder deletes what it holds in the order of a hash map.
    let mut deletes: Vec<&str> = quitting.split_inclusive("\x1b\\").collect();
    deletes.sort_unstable();
    let frames: Vec<String> = (frames.iter().map(|out| escaped(out)))
        .chain([escaped(&deletes.concat())])
        .collect();
    frames.join("\n---\n")
}

const WINDOW: (u16, u16) = (20, 6);

#[test]
fn each_frame_places_exactly_the_pieces_its_scene_shows() {
    let frames: Vec<Frame> = (0..12).map(|top| Frame::at(WINDOW, top)).collect();
    run(&document(), &frames).unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn a_piece_goes_inside_the_update_right_after_its_row_at_its_cell() {
    let frames = [Frame::at(WINDOW, 0)];
    let written = run(&document(), &frames).unwrap_or_else(|e| panic!("{e}"));
    let frame = &written[0];
    let end = frame.rfind(output::END_UPDATE).unwrap();
    assert_eq!(end + output::END_UPDATE.len(), frame.len(), "{frame:?}");
    // The row of the picture's top on row 2: its blank cells, then the
    // piece at its cell, numbered by it: (2 - 1) × 20 + 1.
    let at = frame.find("\x1b[2;1H\x1b7").unwrap();
    let piece = frame.find("a=p,").unwrap();
    assert!(at < piece && piece < end, "{frame:?}");
    assert!(
        frame[at..].contains("\x1b[2;1H\x1b_Ga=p,i="),
        "{:?}",
        &frame[at..]
    );
    assert!(
        frame.contains(",p=21,x=0,y=0,w=30,h=20,c=3,r=1,C=1,z=-2,q=2\x1b\\"),
        "{frame:?}"
    );
}

#[test]
fn another_document_with_the_same_pixels_has_every_piece_placed_again() {
    // The encoder lets go of the first document's images and sends the
    // second's, the same pixels under the same ids: the delete took every
    // placement, so each row of a picture is placed again, not only the
    // row that sent it.
    let other = Frame {
        document: 1,
        ..Frame::at(WINDOW, 0)
    };
    let written =
        run(&document(), &[Frame::at(WINDOW, 0), other]).unwrap_or_else(|e| panic!("{e}"));
    let frame = &written[1];
    // Only a sign that the images were deleted. What pins the fix is the
    // screen check inside `run`: without it, every row but the one that
    // sent the image has no piece.
    assert!(frame.contains("a=d,d=I,"), "{frame:?}");
}

#[test]
fn a_row_written_again_takes_its_pieces_away_first() {
    let frames = [Frame::at(WINDOW, 0), Frame::at(WINDOW, 1)];
    let written = run(&document(), &frames).unwrap_or_else(|e| panic!("{e}"));
    let frame = &written[1];
    let delete = frame.find("a=d,d=i,").unwrap();
    let erase = frame.find("\x1b[2K").unwrap();
    assert!(delete < erase, "{frame:?}");
}

#[test]
fn a_frame_drawn_whole_deletes_no_piece_its_clear_took() {
    let mut second = Frame::at(WINDOW, 1);
    second.before = Before::Forget;
    let written =
        run(&document(), &[Frame::at(WINDOW, 0), second]).unwrap_or_else(|e| panic!("{e}"));
    assert!(written[1].contains("\x1b[2J"), "{:?}", written[1]);
    assert!(!written[1].contains("a=d,d=i,"), "{:?}", written[1]);
    assert!(!written[1].contains("d=a"), "{:?}", written[1]);
}

#[test]
fn a_notice_over_a_picture_cuts_its_pieces_around_it() {
    let mut second = Frame::at(WINDOW, 0);
    second.notice = Some(Bars {
        rows: 3..4,
        column: 2,
        columns: 1,
    });
    let written =
        run(&document(), &[Frame::at(WINDOW, 0), second]).unwrap_or_else(|e| panic!("{e}"));
    // Row 3 shows the picture's second row: the cell left of the notice
    // and the one right of it, each a piece of its own.
    assert!(
        written[1].contains("\x1b[3;1H\x1b_Ga=p,") && written[1].contains("\x1b[3;3H\x1b_Ga=p,"),
        "{:?}",
        written[1]
    );
    assert!(
        written[1].contains(",p=41,x=0,y=20,w=10,h=20,c=1,"),
        "{:?}",
        written[1]
    );
    assert!(
        written[1].contains(",p=43,x=20,y=20,w=10,h=20,c=1,"),
        "{:?}",
        written[1]
    );
}

#[test]
fn snapshot_a_scroll_by_one_row() {
    insta::assert_snapshot!(after_the_first(&[
        Frame::at(WINDOW, 0),
        Frame::at(WINDOW, 1)
    ]));
}

#[test]
fn snapshot_a_scroll_by_a_page() {
    insta::assert_snapshot!(after_the_first(&[
        Frame::at(WINDOW, 0),
        Frame::at(WINDOW, 6)
    ]));
}

#[test]
fn snapshot_an_image_that_leaves_the_view() {
    // The first picture's last row is on the top row, then gone.
    insta::assert_snapshot!(after_the_first(&[
        Frame::at(WINDOW, 3),
        Frame::at(WINDOW, 4)
    ]));
}

#[test]
fn snapshot_a_panel_opening_over_an_image() {
    let mut panel = Frame::at(WINDOW, 0);
    panel.panel = Some(Bars {
        rows: 2..5,
        column: 2,
        columns: 12,
    });
    insta::assert_snapshot!(after_the_first(&[Frame::at(WINDOW, 0), panel]));
}

#[test]
fn snapshot_a_resize() {
    // The terminal lets go of the images, as zellij does on a resize
    // (`Facts::loses_on_resize`): they are sent again.
    let mut resized = Frame::at((16, 5), 0);
    resized.before = Before::Lose;
    insta::assert_snapshot!(after_the_first(&[Frame::at(WINDOW, 0), resized]));
}

#[test]
fn snapshot_the_pager_quitting() {
    // A frame with the panel's shade, and then the pager quits.
    let mut panel = Frame::at(WINDOW, 0);
    panel.panel = Some(Bars {
        rows: 2..3,
        column: 2,
        columns: 4,
    });
    insta::assert_snapshot!(after_the_first(&[panel.clone(), panel]));
}
