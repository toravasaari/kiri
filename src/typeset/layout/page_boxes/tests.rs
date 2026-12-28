use super::*;
use crate::typeset::color::Color;
use crate::typeset::theme::{Paper, SearchColor, Theme};

/// A page of 600 by 300 points on 800 by 400 pixels, in cells of 10 by 20.
const PAGE: ShownPage = ShownPage {
    points: (600.0, 300.0),
    size: Size {
        width: 800,
        height: 400,
        columns: 80,
        rows: 21,
    },
    cell: (10, 20),
};

const COLORS: BoxColors = BoxColors {
    found: [1, 1, 1],
    current: [2, 2, 2],
};

/// A piece 30 points wide from `left`, 40 pixels, and from `top` to `bottom`.
fn piece(left: f32, top: f32, bottom: f32) -> Piece {
    Piece {
        left,
        top,
        right: left + 30.0,
        bottom,
    }
}

/// The bands with a match at each of `pieces`, the match `current` the current
/// one, for the rows `rows`.
fn banded(pieces: &[Piece], current: usize, rows: Range<u16>) -> Vec<PageBoxes> {
    let marks =
        (pieces.iter().enumerate()).map(|(nth, one)| (std::slice::from_ref(one), nth == current));
    bands(marks, None, PAGE, rows, &COLORS)
}

/// The band, the rows, the columns and the number of boxes of each.
fn cells(bands: &[PageBoxes]) -> Vec<(u16, Range<u16>, Range<u16>, usize)> {
    (bands.iter())
        .map(|one| {
            let (rows, columns) = (one.rows.clone(), one.columns.clone());
            (one.band, rows, columns, one.boxes.len())
        })
        .collect()
}

#[test]
fn a_band_has_the_cells_of_its_matches_and_no_more() {
    // On rows 1 and 2, and on row 9; pixels 40 to 80 and 400 to 440 across.
    let pieces = [
        piece(30.0, 15.0, 27.0),
        piece(300.0, 30.0, 42.0),
        piece(30.0, 136.0, 148.0),
    ];
    let bands = banded(&pieces, 9, 0..21);
    assert_eq!(cells(&bands), [(0, 1..3, 4..44, 2), (2, 9..10, 4..8, 1)]);
    let first = &bands[0].boxes[0];
    assert_eq!((first.at, first.size), ((40, 20), (40, 16)));
    assert_eq!((first.colour, first.kind), ([1, 1, 1], BoxKind::Match));
}

#[test]
fn a_box_over_the_edge_of_a_band_is_in_both() {
    // Pixels 72 to 88 down: rows 3 and 4.
    let bands = banded(&[piece(30.0, 54.0, 66.0)], 9, 0..21);
    assert_eq!(cells(&bands), [(0, 3..4, 4..8, 1), (1, 4..5, 4..8, 1)]);
    assert_eq!(bands[0].boxes, bands[1].boxes);
}

#[test]
fn the_current_match_is_over_the_others_and_has_the_cells_of_its_frame() {
    let pieces = [piece(30.0, 15.0, 27.0), piece(300.0, 15.0, 27.0)];
    let bands = banded(&pieces, 0, 0..21);
    // Its frame reaches two pixels to the sides and one up: columns 3 to 9 and
    // row 0.
    assert_eq!(cells(&bands), [(0, 0..2, 3..44, 2)]);
    let kinds: Vec<_> = (bands[0].boxes.iter())
        .map(|one| (one.kind, one.colour))
        .collect();
    let current = (BoxKind::Current, [2, 2, 2]);
    assert_eq!(kinds, [(BoxKind::Match, [1, 1, 1]), current]);
}

#[test]
fn another_current_match_changes_the_bands_of_the_two_and_no_other() {
    let pieces: Vec<Piece> = (0..10)
        .map(|row| piece(30.0, row as f32 * 30.0 + 2.0, row as f32 * 30.0 + 12.0))
        .collect();
    let (first, second) = (banded(&pieces, 0, 0..21), banded(&pieces, 9, 0..21));
    let changed: Vec<u16> = (first.iter().zip(&second))
        .filter(|(a, b)| a != b)
        .map(|(a, _)| a.band)
        .collect();
    assert_eq!((first.len(), changed), (5, vec![0, 4]));
}

#[test]
fn a_band_is_the_same_whichever_of_its_rows_are_on_the_screen() {
    let pieces: Vec<Piece> = (0..20)
        .map(|row| piece(30.0, row as f32 * 15.0, row as f32 * 15.0 + 12.0))
        .collect();
    let all = banded(&pieces, 3, 0..21);
    // Rows 6 to 8 are of bands 1 and 2.
    assert_eq!(banded(&pieces, 3, 6..9), all[1..3]);
    assert_eq!(banded(&pieces, 3, 0..0), []);
}

#[test]
fn the_link_is_the_last_box_of_its_band_and_has_the_cells_of_its_frame() {
    let link = LinkPlace {
        pieces: vec![((100, 40), (100, 24))],
    };
    let match_at = piece(300.0, 30.0, 42.0);
    let marks = [(std::slice::from_ref(&match_at), false)];
    let both = bands(marks.into_iter(), Some(&link), PAGE, 0..21, &COLORS);
    // The box reaches two pixels past the link to the sides, and one above
    // and below.
    assert_eq!(cells(&both), [(0, 1..4, 9..44, 2)]);
    assert_eq!(both[0].boxes[1].kind, BoxKind::Link);
    let alone = bands(std::iter::empty(), Some(&link), PAGE, 0..21, &COLORS);
    assert_eq!(cells(&alone), [(0, 1..4, 9..21, 1)]);
}

#[test]
fn the_cells_of_a_box_end_at_the_edges_of_the_page() {
    let whole = LinkPlace {
        pieces: vec![((0, 0), (800, 400))],
    };
    let bands = bands(std::iter::empty(), Some(&whole), PAGE, 0..21, &COLORS);
    let rows: Vec<_> = bands.iter().map(|one| one.rows.clone()).collect();
    // The strip under the page too, on row 20.
    assert_eq!(rows, [0..4, 4..8, 8..12, 12..16, 16..20, 20..21]);
    assert!(bands.iter().all(|one| one.columns == (0..80)));
}

#[test]
fn the_colours_are_those_behind_a_match_or_else_of_its_text() {
    let caps = Capabilities::kitty(80);
    let paper = Theme::paper(Paper::Light).search;
    let greys = BoxColors {
        found: [0xcc; 3],
        current: [0x1f; 3],
    };
    assert_eq!(BoxColors::new(&paper, &caps), greys);
    let browser = BoxColors::new(&SearchTheme::default(), &caps);
    // Without colours the pictures have them still.
    let plain = Capabilities {
        color: false,
        ..Capabilities::kitty(80)
    };
    assert_eq!(BoxColors::new(&paper, &plain), browser);
    // No ground: the colour of the text, and with neither that of a browser.
    let theme = SearchTheme {
        match_foreground: SearchColor::Color(Some(Color::Rgb(9, 8, 7))),
        match_background: SearchColor::Color(None),
        current_foreground: SearchColor::Color(None),
        current_background: SearchColor::Color(None),
    };
    let colors = BoxColors::new(&theme, &caps);
    assert_eq!((colors.found, colors.current), ([9, 8, 7], browser.current));
}

/// The numbers of boxes of a band by kind: matches, the current one, links.
fn kinds(band: &PageBoxes) -> [usize; 3] {
    [BoxKind::Match, BoxKind::Current, BoxKind::Link]
        .map(|kind| band.boxes.iter().filter(|one| one.kind == kind).count())
}

#[test]
fn matches_at_one_place_have_one_box() {
    let pieces = vec![piece(30.0, 15.0, 27.0); 100];
    assert_eq!(
        banded(&pieces, 200, 0..21)
            .iter()
            .map(kinds)
            .collect::<Vec<_>>(),
        [[1, 0, 0]]
    );
    // The current one is over that of the others.
    assert_eq!(kinds(&banded(&pieces, 50, 0..21)[0]), [1, 1, 0]);
}

#[test]
fn a_band_has_no_more_boxes_than_may_be_and_keeps_the_current_match_and_the_link() {
    // Boxes of which each covers most of the page, no two the same.
    let sides = (0..150).flat_map(|left| (0..100).map(move |top| (left, top)));
    let pieces: Vec<Piece> = sides
        .map(|(left, top)| Piece {
            left: left as f32,
            top: top as f32,
            right: 600.0,
            bottom: 300.0,
        })
        .collect();
    assert!(pieces.len() > MOST_BOXES);
    let link = LinkPlace {
        pieces: vec![((0, 0), (800, 400))],
    };
    let last = pieces.len() - 1;
    let one_each =
        (pieces.iter().enumerate()).map(|(nth, one)| (std::slice::from_ref(one), nth == last));
    let crowded = bands(one_each, Some(&link), PAGE, 0..21, &COLORS);
    // The last match starts on row 6, of band 1.
    let counts: Vec<_> = crowded.iter().map(kinds).collect();
    assert!(
        counts
            .iter()
            .all(|&[found, _, links]| found <= MOST_BOXES && links == 1),
        "{counts:?}"
    );
    assert_eq!(counts[2], [MOST_BOXES, 1, 1]);
    // A match in as many pieces, as over lines of nothing but spaces.
    let broken = bands(
        [(&pieces[..], true)].into_iter(),
        None,
        PAGE,
        0..21,
        &COLORS,
    );
    assert_eq!(kinds(&broken[2]), [0, MOST_CURRENT, 0]);
}
