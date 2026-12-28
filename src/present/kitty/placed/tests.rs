use std::rc::Rc;

use image::RgbaImage;

use super::*;
use crate::present::adapter::{Body, Inset};
use crate::typeset::images::size::{Placement, Shows, Size};
use crate::typeset::images::{ImageKey, Images};

const IMAGE: Identity = Identity::new(0x0712_3456);
const OTHER: Identity = Identity::new(0x0965_4321);
const PICTURE: Identity = Identity::new(0x0A11_2233);

/// Cells of 10 by 20 pixels.
const CELL: (u16, u16) = (10, 20);

/// The number the presenter would place a piece under, for the snapshots.
const NUMBER: u32 = 7;

fn placement(columns: u16, rows: u16) -> Placement {
    let size = Size {
        width: u32::from(columns) * 10,
        height: u32::from(rows) * 20,
        columns,
        rows,
    };
    Placement::block(ImageKey::from("a.png"), size, Shows::Image)
}

fn link(columns: Range<u16>) -> RowLink {
    RowLink {
        columns,
        url: Rc::from("https://l.example/"),
        link: (0, 0),
    }
}

/// What `write` writes to a buffer of its own.
fn bytes(write: impl FnOnce(&mut Vec<u8>) -> io::Result<()>) -> Vec<u8> {
    let mut out = Vec::new();
    write(&mut out).unwrap();
    out
}

/// Row `at` of `image`, its `columns`, as the writer would give it.
fn row<'a>(
    image: Identity,
    (placement, images): (&'a Placement, &'a Images),
    at: u16,
    columns: Range<u16>,
) -> Row<'a> {
    Row {
        image,
        placement,
        images,
        row: at,
        columns,
        frame: None,
        background: None,
        links: &[],
        inset: None,
        whole: false,
        last: false,
        cell: CELL,
        pixels: None,
    }
}

/// The cells `row` writes and the pieces it keeps back.
fn written(placed: &mut Placed, row: &Row<'_>) -> (Vec<u8>, Vec<Kept>) {
    let cells = bytes(|out| placed.write_row(row, out));
    (cells, placed.take_kept())
}

/// The bytes as text, with ESC shown.
fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace('\x1b', "ESC ")
}

/// What each of `rows` writes, and each piece it keeps back: what it
/// shows, and the bytes that place it as [`NUMBER`] and take it away.
fn shown(rows: &[Row<'_>]) -> String {
    let mut placed = Placed::new(Sending::default());
    let mut lines = Vec::new();
    for row in rows {
        let (cells, kept) = written(&mut placed, row);
        lines.push(format!("cells: {}", text(&cells)));
        for piece in kept {
            let crop = piece.shows.expect("a piece says what it shows");
            lines.push(format!(
                "piece at +{}: image {:#010x}, x {} y {} w {} h {}, over {} cells, frame {:?}",
                piece.offset,
                crop.image.value(),
                crop.x,
                crop.y,
                crop.width,
                crop.height,
                crop.columns,
                crop.frame
            ));
            assert!(piece.bytes.is_empty() && piece.away.is_empty());
            let place = bytes(|out| placed.place_crop(&crop, NUMBER, out));
            let away = bytes(|out| placed.unplace(crop.image, NUMBER, out));
            lines.push(format!("  place: {}", text(&place)));
            lines.push(format!("  away:  {}", text(&away)));
        }
    }
    lines.join("\n")
}

#[test]
fn it_holds_images_draws_pixels_over_blank_cells_and_does_not_scroll() {
    let mut placed = Placed::new(Sending::default());
    let facts = placed.facts();
    assert_eq!(facts.model, Model::Held);
    assert!(placed.holds_images() && placed.held().is_some());
    // The layout is the same as on kitty.
    assert_eq!(facts.max_cells, Some(graphics::MAX_CELLS));
    assert_eq!(facts.drawing, Drawing::Pixels);
    assert!(facts.rows_moved_by_picture == 0 && !facts.draws_by_row && !facts.redraws_on_focus);
    assert!(!facts.erase_keeps_pictures);
    // A terminal the table does not name: no limit, and nothing lost.
    assert_eq!(facts.stores_at_most, None);
    assert!(!facts.loses_on_resize);
}

#[test]
fn where_the_table_names_the_terminal_it_stores_a_limit_and_loses_its_images_on_resize() {
    // The adapter apart from the table, on purpose: it reads what `Sending`
    // says, whatever the rows are.
    let zellij = Sending {
        stops_storing_images: true,
        loses_images_on_resize: true,
        ..Sending::default()
    };
    let facts = Placed::new(zellij).facts();
    assert_eq!(facts.stores_at_most, Some(STORES));
    assert!(facts.loses_on_resize);
}

#[test]
fn a_row_is_blank_cells_and_one_piece_with_the_crop_of_the_row() {
    let (block, images) = (placement(4, 3), Images::new());
    let (cells, kept) = written(
        &mut Placed::new(Sending::default()),
        &row(IMAGE, (&block, &images), 1, 1..4),
    );
    assert_eq!(cells, b"\x1b7   \x1b8\x1b[3C");
    let crop = Crop {
        image: IMAGE,
        x: 10,
        y: 20,
        width: 30,
        height: 20,
        columns: 3,
        frame: None,
    };
    assert_eq!(
        kept,
        [Kept {
            offset: 0,
            bytes: Vec::new(),
            away: Vec::new(),
            shows: Some(crop),
        }]
    );
}

#[test]
fn a_row_that_reaches_the_last_column_writes_no_step_after_it() {
    let (block, images) = (placement(2, 1), Images::new());
    let last = Row {
        last: true,
        ..row(IMAGE, (&block, &images), 0, 0..2)
    };
    let (cells, kept) = written(&mut Placed::new(Sending::default()), &last);
    assert_eq!(cells, b"\x1b7  \x1b8");
    assert_eq!(kept.len(), 1);
}

#[test]
fn the_pieces_of_a_row_are_taken_once() {
    let (block, images) = (placement(2, 1), Images::new());
    let mut placed = Placed::new(Sending::default());
    let (_, kept) = written(&mut placed, &row(IMAGE, (&block, &images), 0, 0..2));
    assert_eq!(kept.len(), 1);
    assert!(placed.take_kept().is_empty());
}

#[test]
fn it_checks_nothing_and_reads_no_answer() {
    let mut placed = Placed::new(Sending::default());
    let cells = Cells {
        columns: 2,
        rows: 1,
    };
    assert!(bytes(|out| placed.check(IMAGE, cells, out).map(drop)).is_empty());
    // Not even kitty's answer to its own check.
    let mut kitty = crate::present::kitty::adapter::Kitty::default();
    let asked = bytes(|out| kitty.check(IMAGE, cells, out).map(drop));
    assert!(!asked.is_empty());
    let answer = format!("\x1b_Gi={},p=1263096393;OK\x1b\\", IMAGE.value());
    assert!(kitty.read_answer(answer.as_bytes()).is_some());
    assert_eq!(placed.read_answer(answer.as_bytes()), None);
}

#[test]
fn images_are_sent_without_a_placement_and_deleted_with_their_data() {
    let red = RgbaImage::from_pixel(20, 20, image::Rgba([255, 0, 0, 255]));
    let sent = pixels(&red);
    let effort = Effort::new(1);
    let outgoing = |kind| Outgoing {
        image: IMAGE,
        body: Body::Pixels(&red),
        kind,
        effort,
    };
    let mut placed = Placed::new(Sending::default());
    let cells = Cells {
        columns: 2,
        rows: 1,
    };
    let still = bytes(|out| placed.send(&outgoing(Kind::Image(cells)), out));
    assert_eq!(
        still,
        bytes(|out| graphics::transmit_unplaced(out, IMAGE, &sent, effort))
    );
    assert!(!text(&still).contains("U=1") && text(&still).contains("a=t,"));
    assert_eq!(
        bytes(|out| placed.send(&outgoing(Kind::Bare), out)),
        bytes(|out| graphics::transmit_only(out, IMAGE, &sent, effort))
    );
    // An opaque still is kept as it is sent, three bytes a pixel.
    assert_eq!(
        placed.kept_bytes(&outgoing(Kind::Image(cells))),
        20 * 20 * 3
    );
    // `d=I`, which frees the room the terminal keeps for the image.
    assert_eq!(
        text(&bytes(|out| placed.delete(IMAGE, out))),
        format!("ESC _Ga=d,d=I,i={},q=2ESC \\", IMAGE.value())
    );
}

#[test]
fn an_image_sent_or_deleted_is_told_as_unplaced_once_and_a_frame_is_not() {
    let red = RgbaImage::from_pixel(20, 20, image::Rgba([255, 0, 0, 255]));
    let outgoing = |kind| Outgoing {
        image: IMAGE,
        body: Body::Pixels(&red),
        kind,
        effort: Effort::new(1),
    };
    let mut placed = Placed::new(Sending::default());
    assert!(placed.take_unplaced().is_empty());
    let cells = Cells {
        columns: 2,
        rows: 1,
    };
    bytes(|out| placed.send(&outgoing(Kind::Image(cells)), out));
    let gap = std::time::Duration::from_millis(40);
    bytes(|out| placed.send(&outgoing(Kind::Frame { gap, last: true }), out));
    bytes(|out| placed.delete(IMAGE, out));
    // A send and a delete take every placement of the image away; a frame
    // added to it takes none.
    assert_eq!(placed.take_unplaced(), [IMAGE, IMAGE]);
    assert!(placed.take_unplaced().is_empty());
}

#[test]
fn a_piece_is_placed_and_taken_away_by_its_number_as_graphics_writes_it() {
    let crop = crop(IMAGE, 2, &(1..3), CELL);
    let mut placed = Placed::new(Sending::default());
    assert_eq!(
        bytes(|out| placed.place_crop(&crop, NUMBER, out)),
        bytes(|out| graphics::place_row(out, &crop, NUMBER))
    );
    assert_eq!(
        bytes(|out| placed.unplace(IMAGE, NUMBER, out)),
        bytes(|out| graphics::delete_placement(out, IMAGE, NUMBER))
    );
}

#[test]
fn each_band_is_placed_under_a_number_of_its_own_over_the_text() {
    let mut placed = Placed::new(Sending::default());
    let placing = Placing {
        image: IMAGE,
        down: 3,
    };
    let at = |placed: &mut Placed| text(&bytes(|out| placed.place(placing, out)));
    let id = IMAGE.value();
    assert_eq!(
        at(&mut placed),
        format!("ESC _Ga=p,q=2,i={id},p=1,C=1,Y=3,z=1ESC \\")
    );
    assert!(at(&mut placed).contains(",p=2,"));
    // The number runs on past the largest and is never 0.
    placed.band = u32::MAX;
    assert!(at(&mut placed).contains(",p=1,"));
}

#[test]
fn a_row_with_one_image() {
    let (block, images) = (placement(3, 2), Images::new());
    let rows = [row(IMAGE, (&block, &images), 1, 0..3)];
    insta::assert_snapshot!(shown(&rows));
}

#[test]
fn two_images_side_by_side() {
    // Two images in one line, as the writer gives their rows one after the
    // other: each keeps its own piece, at its own offset from the cells it
    // wrote, and the writer adds the column it wrote them at.
    let (left, right, images) = (placement(2, 2), placement(3, 1), Images::new());
    let rows = [
        row(IMAGE, (&left, &images), 0, 0..2),
        row(OTHER, (&right, &images), 0, 0..3),
    ];
    insta::assert_snapshot!(shown(&rows));
}

#[test]
fn an_image_with_links_over_it() {
    // The links are hyperlinks over the blank cells, clipped to the columns
    // written and counted from the first of them; the piece is the image's.
    let (block, images) = (placement(5, 1), Images::new());
    let links = [link(0..2), link(3..9)];
    let rows = [Row {
        links: &links,
        ..row(IMAGE, (&block, &images), 0, 1..5)
    }];
    insta::assert_snapshot!(shown(&rows));
}

#[test]
fn a_row_of_an_inset() {
    // A picture plays over columns 2 to 4 and rows 1 to 2 of a part of a
    // page: its rows are three pieces, the still's left of it, the
    // picture's own row and columns, and the still's right of it. A row
    // outside the inset is the still's alone.
    let (part, images) = (placement(6, 3), Images::new());
    let inset = Inset {
        image: PICTURE,
        columns: 2..4,
        rows: 1..3,
    };
    let rows = [
        Row {
            inset: Some(&inset),
            ..row(IMAGE, (&part, &images), 0, 0..6)
        },
        Row {
            inset: Some(&inset),
            ..row(IMAGE, (&part, &images), 2, 0..6)
        },
    ];
    insta::assert_snapshot!(shown(&rows));
}

#[test]
fn a_row_of_a_frame() {
    // A frame of an animation that kiri draws: the piece says which, so
    // that the next frame on the same cells is another piece. In a part of
    // a page the frame is the inset's, and the still's pieces have none.
    let (block, part, images) = (placement(3, 1), placement(4, 2), Images::new());
    let inset = Inset {
        image: PICTURE,
        columns: 1..3,
        rows: 0..2,
    };
    let rows = [
        Row {
            frame: Some(4),
            ..row(IMAGE, (&block, &images), 0, 0..3)
        },
        Row {
            frame: Some(4),
            inset: Some(&inset),
            ..row(IMAGE, (&part, &images), 1, 0..4)
        },
    ];
    insta::assert_snapshot!(shown(&rows));
}

#[test]
fn the_nudge_is_a_save_and_restore_of_the_cursor_as_kittys_is() {
    let nudge = bytes(|out| Placed::new(Sending::default()).nudge(out));
    assert_eq!(nudge, b"\x1b7\x1b8");
}
