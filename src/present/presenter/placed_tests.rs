//! Where the pieces kept back go: the route the carrier tells, the pieces
//! written inside the update after their row, and the last frame's pieces
//! kept in `Shown`.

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

fn place(row: usize, column: usize) -> Place {
    Place {
        row,
        column,
        columns: 10,
        full_width: false,
        to_edge: false,
    }
}

fn piece(column: u16, bytes: &str, away: &str) -> LinePiece {
    LinePiece {
        column,
        bytes: bytes.as_bytes().to_vec(),
        away: away.as_bytes().to_vec(),
        shows: None,
    }
}

#[test]
fn the_carrier_tells_the_route() {
    assert_eq!(placed::Route::of(&Carrier::none()), placed::Route::Inline);
    assert_eq!(
        placed::Route::of(&Carrier::tmux()),
        placed::Route::Passthrough(None)
    );
    assert_eq!(
        placed::Route::of(&Carrier::tmux_at(2, 3)),
        placed::Route::Passthrough(Some(PanePlace { row: 2, column: 3 }))
    );
}

/// The rendered rows of `lines` with `pieces`, and no bars.
fn rendered(lines: Vec<Option<Vec<u8>>>, pieces: Vec<Vec<LinePiece>>) -> Rendered {
    let rows = lines.len();
    Rendered {
        sends: Vec::new(),
        lines,
        sent: vec![false; rows],
        framed: vec![false; rows],
        redrawn: vec![false; rows],
        pieces,
        bars: Vec::new(),
        written: Vec::new(),
    }
}

/// What `placed::inline` does on `route` to `rendered`, with a writer on
/// sixel's capabilities, and the pieces it gives.
fn inline(
    route: placed::Route,
    rendered: &mut Rendered,
    places: &[Place],
) -> Option<Vec<Vec<LinePiece>>> {
    let images = Images::new();
    let caps = sixel(Carrier::none());
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let mut writer = Writer::new(&images, &caps, Page::default(), &mut encoder);
    placed::inline(route, rendered, places, 20, &mut writer).unwrap()
}

#[test]
fn inline_a_row_s_pieces_follow_its_cells_each_at_its_cell() {
    let pieces = vec![
        vec![piece(0, "<a>", ""), piece(3, "<b>", "<x>")],
        vec![piece(0, "<c>", "")],
        Vec::new(),
    ];
    let lines = vec![Some(b"cells".to_vec()), None, Some(b"more".to_vec())];
    let mut rendered = rendered(lines, pieces.clone());
    let places = [place(4, 6), place(5, 6), place(6, 6)];
    let placed = inline(placed::Route::Inline, &mut rendered, &places);
    let text =
        |line: &Option<Vec<u8>>| line.as_ref().map(|l| String::from_utf8(l.clone()).unwrap());
    // The delete is not written with a piece, and a row that is not written
    // has no pieces written.
    assert_eq!(
        text(&rendered.lines[0]).as_deref(),
        Some("cells\x1b[4;6H<a>\x1b[4;9H<b>")
    );
    assert_eq!(text(&rendered.lines[1]), None);
    assert_eq!(text(&rendered.lines[2]).as_deref(), Some("more"));
    // A piece that comes with its bytes is placed as it is.
    assert_eq!(
        placed,
        Some(vec![pieces[0].clone(), Vec::new(), Vec::new()])
    );
}

#[test]
fn through_a_passthrough_the_bytes_of_the_rows_stay_as_they_were() {
    let pieces = vec![vec![piece(0, "<a>", "")]];
    let mut rendered = rendered(vec![Some(b"cells".to_vec())], pieces.clone());
    let places = [place(1, 1)];
    let route = placed::Route::Passthrough(Some(PanePlace { row: 1, column: 1 }));
    let placed = inline(route, &mut rendered, &places);
    assert_eq!(rendered.lines, [Some(b"cells".to_vec())]);
    assert_eq!(rendered.pieces, pieces);
    assert_eq!(placed, None);
}

/// A picture of 2 × 1 cells of 10 × 20 pixels, in red.
fn picture() -> (Images, Rc<Placement>) {
    let size = Size {
        width: 20,
        height: 20,
        columns: 2,
        rows: 1,
    };
    let mut images = Images::new();
    let pixels = image::RgbaImage::from_pixel(20, 20, image::Rgba([200, 0, 0, 255]));
    images.insert("p.png", Ok(Source::Raster((pixels).into())));
    let placement = Rc::new(Placement::block(
        ImageKey::from("p.png"),
        size,
        Shows::Image,
    ));
    (images, placement)
}

fn sixel(carrier: Carrier) -> Capabilities {
    Capabilities {
        graphics: Graphics::Sixel(SixelGraphics {
            max_width: 20,
            ..SixelGraphics::unknown(None)
        }),
        carrier,
        ..Capabilities::sixel(20)
    }
}

#[test]
fn the_presenter_keeps_the_pieces_of_the_last_frame_beside_its_rows() {
    let (images, placement) = picture();
    let lines = [
        Line::new(vec![Span::new("above", Style::default())]),
        Line::image(placement, 0),
    ];
    let caps = sixel(Carrier::tmux_at(1, 1));
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let mut writer = Writer::new(&images, &caps, Page::default(), &mut encoder);
    let mut presenter = Presenter::default();
    let scene = Scene {
        window: (20, 2),
        surfaces: vec![Surface::Lines {
            area: Area::window((20, 2)),
            lines: &lines,
            dim: false,
        }],
    };
    presenter
        .present(&scene, &mut writer, &mut Vec::new())
        .unwrap();
    let shown = presenter.shown.as_ref().unwrap();
    assert_eq!(shown.pieces.len(), shown.rows.len());
    assert!(shown.pieces[0].is_empty());
    assert_eq!(shown.pieces[1].len(), 1);
    assert!(shown.pieces[1][0].bytes.starts_with(b"\x1bP"));
    // Sixel's pieces are taken away by text over them: no delete.
    assert!(shown.pieces[1][0].away.is_empty());
    assert_eq!(shown.rows[1].tiles, LinePiece::digest(&shown.pieces[1]));
    // A presenter that forgets the screen forgets them with it.
    presenter.forget();
    assert!(presenter.shown.is_none());
}

#[test]
fn inline_a_frame_writes_each_piece_after_its_row_inside_the_update() {
    let (images, placement) = picture();
    let lines = [
        Line::new(vec![Span::new("above", Style::default())]),
        Line::image(placement, 0),
    ];
    // The adapter keeps tiles back where the encoder's carrier wraps
    // graphics; the writer's has none, so the route is inline.
    let kept = sixel(Carrier::tmux_at(1, 1));
    let caps = sixel(Carrier::none());
    let mut encoder = Encoder::with(Sending::default(), &kept);
    let mut writer = Writer::new(&images, &caps, Page::default(), &mut encoder);
    let scene = Scene {
        window: (20, 2),
        surfaces: vec![Surface::Lines {
            area: Area::window((20, 2)),
            lines: &lines,
            dim: false,
        }],
    };
    let mut out = Vec::new();
    Presenter::default()
        .present(&scene, &mut writer, &mut out)
        .unwrap();
    let text = String::from_utf8(out).unwrap();
    let end = text.rfind(output::END_UPDATE).unwrap();
    // Nothing after the update's end, and the sixel after its row's blank
    // cells, at the row's cell: row 2, column 1.
    assert_eq!(end + output::END_UPDATE.len(), text.len(), "{text:?}");
    let cells = text.find("\x1b[2;1H").unwrap();
    let sixel_at = text.find("\x1bP").unwrap();
    assert!(cells < sixel_at && sixel_at < end, "{text:?}");
    assert_eq!(
        &text[cells..sixel_at],
        "\x1b[2;1H\x1b7  \x1b8\x1b[2C\x1b[2;1H"
    );
}
