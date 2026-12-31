use std::cell::Cell as Counter;
use std::ops::Range;

use image::{Rgba, RgbaImage};

use super::*;
use crate::present::adapter::{Cells, Inset, Plan, RowPlan};
use crate::present::blocks::{Group, Set};
use crate::typeset::caps::{Depth, Graphics};
use crate::typeset::color::Color;
use crate::typeset::images::size::{Placement, Shows, Size};
use crate::typeset::images::{ImageKey, Images};
use crate::typeset::reading::engine::RowLink;

const IMAGE: Identity = Identity::new(0x0102_0304);
const RED: Rgba<u8> = Rgba([200, 0, 0, 255]);
const GREEN: Rgba<u8> = Rgba([0, 200, 0, 255]);
const BLUE: Rgba<u8> = Rgba([0, 0, 200, 255]);

/// The adapter with half blocks only, so that a cell is a space or `▀`.
fn halves(depth: Depth) -> Blocks {
    Blocks::made(
        Look {
            set: Set::of(&[Group::Half]),
            depth,
            palette: Palette16::tango(),
        },
        [0, 0, 0],
    )
}

fn link(columns: Range<u16>) -> RowLink {
    RowLink {
        columns,
        url: std::rc::Rc::from("https://l.example/"),
        link: (0, 0),
    }
}

/// A picture of `cols` by `rows` cells of 10 by 20 pixels, each pixel as
/// `colour` says by its column and its row.
fn picture(cols: u32, rows: u32, colour: impl Fn(u32, u32) -> Rgba<u8>) -> RgbaImage {
    RgbaImage::from_fn(cols * 10, rows * 20, colour)
}

fn placement(cols: u16, rows: u16) -> Placement {
    let size = Size {
        width: u32::from(cols) * 10,
        height: u32::from(rows) * 20,
        columns: cols,
        rows,
    };
    Placement::block(ImageKey::from("b.png"), size, Shows::Image)
}

/// What `blocks` writes for row `at` over `columns` of `picture`, on
/// `background`, with the links over it.
fn write(
    blocks: &mut Blocks,
    picture: &RgbaImage,
    (at, columns): (u16, Range<u16>),
    background: Option<Rgb>,
    links: &[RowLink],
) -> String {
    let (placement, images) = (placement(2, 2), Images::new());
    let pixels = |_: Identity| Ok(std::rc::Rc::new(picture.clone()));
    let row = Row {
        image: IMAGE,
        placement: &placement,
        images: &images,
        row: at,
        columns,
        frame: None,
        background,
        links,
        inset: None,
        whole: false,
        last: false,
        cell: (10, 20),
        pixels: Some(&pixels),
    };
    let mut out = Vec::new();
    blocks.write_row(&row, &mut out).unwrap();
    String::from_utf8(out).unwrap().replace('\x1b', "ESC ")
}

fn row_of(blocks: &mut Blocks, picture: &RgbaImage, cols: u16) -> String {
    write(blocks, picture, (0, 0..cols), None, &[])
}

#[test]
fn blocks_hold_nothing_and_draw_cells_that_set_both_colours() {
    let mut blocks = halves(Depth::True);
    let facts = blocks.facts();
    assert_eq!(facts.model, Model::Inline);
    assert!(!blocks.holds_images() && blocks.held().is_none());
    assert_eq!(facts.signal, FrameSignal::CursorQuery);
    assert_eq!(facts.drawing, Drawing::Cells);
    assert_eq!(facts.frame_gap, None);
    assert_eq!((facts.max_cells, facts.max_pixels_across), (None, None));
    assert_eq!(facts.stores_at_most, None);
    assert_eq!(facts.rows_moved_by_picture, 0);
    assert!(facts.draws_by_row && !facts.redraws_on_focus);
    assert!(!facts.loses_on_resize && !facts.erase_keeps_pictures);
}

#[test]
fn a_flat_row_sets_the_background_once_and_ends_in_the_terminal_s_colours() {
    let picture = picture(2, 1, |_, _| RED);
    let out = row_of(&mut halves(Depth::True), &picture, 2);
    assert_eq!(out, "ESC [48;2;200;0;0m  ESC [39;49m");
}

#[test]
fn a_cell_with_a_top_and_a_bottom_colour_is_the_upper_half_block() {
    let picture = picture(1, 1, |_, y| if y < 10 { RED } else { BLUE });
    let out = row_of(&mut halves(Depth::True), &picture, 1);
    assert_eq!(out, "ESC [38;2;200;0;0;48;2;0;0;200m▀ESC [39;49m");
}

#[test]
fn only_the_colour_that_changes_between_cells_is_written() {
    // The same top colour in both, another bottom colour in the second.
    let picture = picture(2, 1, |x, y| match (x < 10, y < 10) {
        (_, true) => RED,
        (true, false) => BLUE,
        (false, false) => GREEN,
    });
    let out = row_of(&mut halves(Depth::True), &picture, 2);
    assert_eq!(
        out,
        "ESC [38;2;200;0;0;48;2;0;0;200m▀ESC [48;2;0;200;0m▀ESC [39;49m"
    );
}

#[test]
fn a_space_leaves_the_foreground_as_it_was_for_the_cell_after_it() {
    let picture = picture(2, 1, |x, y| match (x < 10, y < 10) {
        (true, _) => RED,
        (false, true) => RED,
        (false, false) => BLUE,
    });
    let out = row_of(&mut halves(Depth::True), &picture, 2);
    // No foreground for the space, and the next cell sets both.
    assert_eq!(
        out,
        "ESC [48;2;200;0;0m ESC [38;2;200;0;0;48;2;0;0;200m▀ESC [39;49m"
    );
}

#[test]
fn a_row_writes_only_the_columns_it_is_given() {
    let picture = picture(2, 1, |x, _| if x < 10 { RED } else { GREEN });
    let out = write(&mut halves(Depth::True), &picture, (0, 1..2), None, &[]);
    assert_eq!(out, "ESC [48;2;0;200;0m ESC [39;49m");
}

#[test]
fn the_rows_of_a_picture_are_its_own_cells() {
    let picture = picture(1, 2, |_, y| if y < 20 { RED } else { GREEN });
    let mut blocks = halves(Depth::True);
    let first = write(&mut blocks, &picture, (0, 0..1), None, &[]);
    let second = write(&mut blocks, &picture, (1, 0..1), None, &[]);
    assert_eq!(first, "ESC [48;2;200;0;0m ESC [39;49m");
    assert_eq!(second, "ESC [48;2;0;200;0m ESC [39;49m");
}

#[test]
fn colours_are_the_nearest_of_256_at_that_depth() {
    let picture = picture(2, 1, |_, _| RED);
    let out = row_of(&mut halves(Depth::C256), &picture, 2);
    // 200 is nearest to 215 in the cube: 16 + 36 * 4.
    assert_eq!(out, "ESC [48;5;160m  ESC [39;49m");
}

#[test]
fn a_grey_row_is_the_nearest_grey_of_the_ramp() {
    let picture = picture(2, 1, |_, _| RED);
    let out = row_of(&mut halves(Depth::Gray), &picture, 2);
    // The mean of 200, 0 and 0 is 67, nearest to 68, entry 232 + 6.
    assert_eq!(out, "ESC [48;5;238m  ESC [39;49m");
}

#[test]
fn a_mono_row_sets_the_terminal_s_own_colours_and_swaps_them_with_reverse_video() {
    const LIGHT: Rgba<u8> = Rgba([240, 240, 240, 255]);
    const DARK: Rgba<u8> = Rgba([10, 10, 10, 255]);
    // Light over dark is the foreground over the background.
    let up = picture(1, 1, |_, y| if y < 10 { LIGHT } else { DARK });
    let out = row_of(&mut halves(Depth::Mono), &up, 1);
    assert_eq!(out, "ESC [39;49m▀ESC [39;49m");
    // Dark over light is the same block, reversed, and undone at the end.
    let down = picture(1, 1, |_, y| if y < 10 { DARK } else { LIGHT });
    let out = row_of(&mut halves(Depth::Mono), &down, 1);
    assert_eq!(out, "ESC [7;39;49m▀ESC [27;39;49m");
    // And no other colour code anywhere.
    let mixed = picture(
        4,
        1,
        |x, y| if (x / 3 + y / 5) % 2 == 0 { RED } else { BLUE },
    );
    let out = row_of(&mut halves(Depth::Mono), &mixed, 4);
    assert!(!out.contains("38;") && !out.contains("48;"), "{out}");
}

#[test]
fn the_sixteen_colours_have_codes_of_their_own() {
    let code = |ink, base| colour_code(ink, base);
    assert_eq!(code(Ink::Index(1), 40), "41");
    assert_eq!(code(Ink::Index(7), 30), "37");
    assert_eq!(code(Ink::Index(8), 30), "90");
    assert_eq!(code(Ink::Index(12), 40), "104");
    assert_eq!(code(Ink::Index(16), 30), "38;5;16");
    assert_eq!(code(Ink::Index(255), 40), "48;5;255");
    assert_eq!(code(Ink::Rgb([1, 2, 3]), 40), "48;2;1;2;3");
    assert_eq!(code(Ink::Fg, 30), "39");
    assert_eq!(code(Ink::Default, 40), "49");
}

/// What a cell is written as after a row's start, with the state it leaves.
fn painted(cell: Cell) -> (String, State) {
    let (mut out, mut state) = (Vec::new(), State::default());
    state.paint(cell, &mut out).unwrap();
    (
        String::from_utf8(out).unwrap().replace('\x1b', "ESC "),
        state,
    )
}

#[test]
fn the_terminal_s_own_colours_are_what_they_are_where_the_cell_has_them_in_their_places() {
    let cell = Cell {
        ch: '▀',
        fg: Ink::Fg,
        bg: Ink::Default,
    };
    assert_eq!(painted(cell).0, "ESC [39;49m▀");
    let cell = Cell {
        ch: '▀',
        fg: Ink::Index(1),
        bg: Ink::Default,
    };
    assert_eq!(painted(cell).0, "ESC [31;49m▀");
}

#[test]
fn the_default_background_as_the_character_s_colour_is_drawn_reversed() {
    // The character in the terminal's background colour over blue: the
    // terminal swaps its colours, so that the blue is set as the foreground.
    let cell = Cell {
        ch: '▀',
        fg: Ink::Default,
        bg: Ink::Rgb([1, 2, 3]),
    };
    let (out, state) = painted(cell);
    assert_eq!(out, "ESC [7;38;2;1;2;3;49m▀");
    assert!(state.reverse);
    // Both swapped: the default foreground behind the default background.
    let cell = Cell {
        ch: '▀',
        fg: Ink::Default,
        bg: Ink::Fg,
    };
    assert_eq!(painted(cell).0, "ESC [7;39;49m▀");
}

#[test]
fn a_cell_of_one_colour_is_a_space_and_the_default_foreground_is_shown_reversed() {
    let flat = |ink| Cell {
        ch: '▀',
        fg: ink,
        bg: ink,
    };
    assert_eq!(painted(flat(Ink::Index(2))).0, "ESC [42m ");
    assert_eq!(painted(flat(Ink::Default)).0, "ESC [49m ");
    assert_eq!(painted(flat(Ink::Fg)).0, "ESC [7;39m ");
}

#[test]
fn a_reversed_cell_is_undone_before_a_cell_that_is_not_and_at_the_row_s_end() {
    let reversed = Cell {
        ch: '▀',
        fg: Ink::Default,
        bg: Ink::Rgb([1, 2, 3]),
    };
    let plain = Cell {
        ch: '▀',
        fg: Ink::Rgb([4, 5, 6]),
        bg: Ink::Rgb([1, 2, 3]),
    };
    let (mut out, mut state) = (Vec::new(), State::default());
    state.paint(reversed, &mut out).unwrap();
    out.clear();
    state.paint(plain, &mut out).unwrap();
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "\x1b[27;38;2;4;5;6;48;2;1;2;3m▀"
    );
    let mut end = Vec::new();
    State::default().end(&mut end).unwrap();
    assert_eq!(end, b"\x1b[39;49m");
    let (mut end, mut state) = (Vec::new(), State::default());
    state.paint(reversed, &mut Vec::new()).unwrap();
    state.end(&mut end).unwrap();
    assert_eq!(end, b"\x1b[27;39;49m");
}

#[test]
fn links_are_hyperlinks_over_their_cells_and_the_colours_run_on_through_them() {
    let picture = picture(3, 1, |_, _| RED);
    let out = write(
        &mut halves(Depth::True),
        &picture,
        (0, 0..3),
        None,
        &[link(1..2)],
    );
    let expected = [
        "ESC [48;2;200;0;0m ",
        "ESC ]8;;https://l.example/ESC \\ ESC ]8;;ESC \\ ",
        "ESC [39;49m",
    ]
    .concat();
    assert_eq!(out, expected);
}

#[test]
fn a_picture_is_prepared_once_for_all_its_rows_and_again_for_another_background() {
    let mut blocks = halves(Depth::True);
    let asked = Counter::new(0);
    let picture = picture(1, 2, |_, _| RED);
    let (placement, images) = (placement(1, 2), Images::new());
    let write_at = |blocks: &mut Blocks, at: u16, background: Option<Rgb>| {
        let pixels = |_: Identity| {
            asked.set(asked.get() + 1);
            Ok(std::rc::Rc::new(picture.clone()))
        };
        let row = Row {
            image: IMAGE,
            placement: &placement,
            images: &images,
            row: at,
            columns: 0..1,
            frame: None,
            background,
            links: &[],
            inset: None,
            whole: false,
            last: false,
            cell: (10, 20),
            pixels: Some(&pixels),
        };
        blocks.write_row(&row, &mut Vec::new()).unwrap();
    };
    write_at(&mut blocks, 0, None);
    write_at(&mut blocks, 1, None);
    write_at(&mut blocks, 0, None);
    assert_eq!((asked.get(), blocks.kept()), (1, 1));
    write_at(&mut blocks, 0, Some([1, 2, 3]));
    assert_eq!((asked.get(), blocks.kept()), (2, 2));
    // Kept past a frame, gone as the pager quits.
    blocks.release_unused();
    write_at(&mut blocks, 0, None);
    assert_eq!(asked.get(), 2);
    blocks.release_all();
    assert_eq!(blocks.kept(), 0);
    write_at(&mut blocks, 0, None);
    assert_eq!(asked.get(), 3);
}

#[test]
fn a_row_whose_pixels_are_not_offered_is_refused() {
    let (placement, images) = (placement(1, 1), Images::new());
    let row = Row {
        image: IMAGE,
        placement: &placement,
        images: &images,
        row: 0,
        columns: 0..1,
        frame: None,
        background: None,
        links: &[],
        inset: None,
        whole: false,
        last: false,
        cell: (10, 20),
        pixels: None,
    };
    let error = halves(Depth::True)
        .write_row(&row, &mut Vec::new())
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
}

#[test]
fn what_shows_through_a_transparent_picture_is_the_row_s_colour_or_else_the_terminal_s() {
    let picture = picture(1, 1, |_, _| Rgba([9, 9, 9, 0]));
    let on = |background| {
        let mut blocks = halves(Depth::True);
        write(&mut blocks, &picture, (0, 0..1), background, &[])
    };
    assert_eq!(on(Some([1, 2, 3])), "ESC [48;2;1;2;3m ESC [39;49m");
    assert_eq!(on(None), "ESC [48;2;0;0;0m ESC [39;49m");
}

#[test]
fn a_picture_that_plays_in_a_part_of_a_page_is_drawn_over_its_cells() {
    let (still, frame) = (picture(3, 2, |_, _| RED), picture(2, 1, |_, _| BLUE));
    let (placement, images) = (placement(3, 2), Images::new());
    let inset = Inset {
        image: Identity::new(0x0201_0101),
        columns: 1..3,
        rows: 1..2,
    };
    let pixels = |image: Identity| {
        Ok(std::rc::Rc::new(match image == IMAGE {
            true => still.clone(),
            false => frame.clone(),
        }))
    };
    let row = |at: u16, over: bool| Row {
        image: IMAGE,
        placement: &placement,
        images: &images,
        row: at,
        columns: 0..3,
        frame: None,
        background: None,
        links: &[],
        inset: over.then_some(&inset),
        whole: false,
        last: false,
        cell: (10, 20),
        pixels: Some(&pixels),
    };
    let mut blocks = halves(Depth::True);
    let shown = |blocks: &mut Blocks, row: Row<'_>| {
        let mut out = Vec::new();
        blocks.write_row(&row, &mut out).unwrap();
        String::from_utf8(out).unwrap().replace('\x1b', "ESC ")
    };
    // The row above the inset is the still's.
    assert_eq!(
        shown(&mut blocks, row(0, true)),
        "ESC [48;2;200;0;0m   ESC [39;49m"
    );
    // The row of the inset: a red cell, then two blue.
    assert_eq!(
        shown(&mut blocks, row(1, true)),
        "ESC [48;2;200;0;0m ESC [48;2;0;0;200m  ESC [39;49m"
    );
    assert_eq!(
        shown(&mut blocks, row(1, false)),
        "ESC [48;2;200;0;0m   ESC [39;49m"
    );
}

#[test]
fn the_sixteen_colours_are_the_terminal_s_when_it_told_all_and_tango_s_when_not() {
    use crate::typeset::caps::Graphics;
    let Graphics::Blocks(graphics) = Graphics::blocks() else {
        unreachable!()
    };
    let mut caps = Capabilities::blocks(80);
    let tango = Palette16::tango();
    assert_eq!(Blocks::new(&graphics, &caps).look.palette, tango);
    // Fifteen of them is not all.
    caps.palette = [Some(Color::Rgb(1, 2, 3)); 16];
    caps.palette[5] = None;
    assert_eq!(Blocks::new(&graphics, &caps).look.palette, tango);
    caps.palette[5] = Some(Color::Rgb(1, 2, 3));
    caps.foreground = Some(Color::Rgb(250, 250, 250));
    let told = Blocks::new(&graphics, &caps).look.palette;
    assert_eq!(told.ansi, [[1, 2, 3]; 16]);
    assert_eq!((told.fg, told.bg), ([250, 250, 250], tango.bg));
    // A light terminal shows white through a transparent picture.
    caps.dark_background = Some(false);
    assert_eq!(Blocks::new(&graphics, &caps).backdrop, [255, 255, 255]);
    caps.background = Some(Color::Rgb(9, 8, 7));
    assert_eq!(Blocks::new(&graphics, &caps).backdrop, [9, 8, 7]);
    // Depth and set are the graphics'.
    assert_eq!(Blocks::new(&graphics, &caps).look.depth, Depth::True);
}

#[test]
fn pin_the_colour_code_of_every_kind_of_ink() {
    for base in [30, 40] {
        let g = base + 8;
        assert_eq!(colour_code(Ink::Index(0), base), format!("{base}"));
        assert_eq!(colour_code(Ink::Index(7), base), format!("{}", base + 7));
        assert_eq!(colour_code(Ink::Index(8), base), format!("{}", base + 60));
        assert_eq!(colour_code(Ink::Index(15), base), format!("{}", base + 67));
        assert_eq!(colour_code(Ink::Index(16), base), format!("{g};5;16"));
        assert_eq!(colour_code(Ink::Index(255), base), format!("{g};5;255"));
        assert_eq!(
            colour_code(Ink::Rgb([9, 8, 7]), base),
            format!("{g};2;9;8;7")
        );
        assert_eq!(colour_code(Ink::Fg, base), format!("{}", base + 9));
        assert_eq!(colour_code(Ink::Default, base), format!("{}", base + 9));
    }
}

#[test]
fn a_light_terminal_that_tells_no_palette_gets_black_on_white() {
    let mut caps = Capabilities::blocks(80);
    caps.dark_background = Some(false);
    let Graphics::Blocks(graphics) = caps.graphics.clone() else {
        panic!("blocks");
    };
    let blocks = Blocks::new(&graphics, &caps);
    assert_eq!(blocks.look.palette.bg, [255, 255, 255]);
    caps.foreground = Some(Color::Rgb(1, 2, 3));
    caps.background = Some(Color::Rgb(250, 250, 240));
    let blocks = Blocks::new(&graphics, &caps);
    assert_eq!(blocks.look.palette.fg, [1, 2, 3]);
    assert_eq!(blocks.look.palette.bg, [250, 250, 240]);
}

/// The plan of a picture of 2 by 3 cells: a row under no colour, a row cut
/// at its right under one colour, and a row under another colour.
fn cells_plan() -> Plan {
    let row = |row, columns: Range<u16>, background| RowPlan {
        row,
        columns,
        background,
    };
    Plan {
        cells: Cells {
            columns: 2,
            rows: 3,
        },
        run: None,
        cell: (10, 20),
        rows: vec![
            row(0, 0..2, None),
            row(1, 0..1, Some([1, 2, 3])),
            row(2, 0..2, Some([200, 40, 10])),
        ],
        share: 1,
    }
}

/// A picture of 2 by 3 cells in which part of the pixels are half
/// transparent, so that the colour under them shows.
fn see_through() -> RgbaImage {
    picture(2, 3, |x, y| {
        let alpha = if (x / 5 + y / 7) % 2 == 0 { 128 } else { 255 };
        Rgba([(x * 90) as u8, (y * 30) as u8, 200, alpha])
    })
}

/// What `blocks` writes for `row` of `image`, with `pixels` the picture to
/// make it from if it holds nothing of the row, and `links` over it.
fn written_row(
    blocks: &mut Blocks,
    image: Identity,
    pixels: Option<&dyn Fn(Identity) -> io::Result<std::rc::Rc<RgbaImage>>>,
    row: &RowPlan,
    links: &[RowLink],
) -> Vec<u8> {
    let (placement, images) = (placement(2, 3), Images::new());
    let row = Row {
        image,
        placement: &placement,
        images: &images,
        row: row.row,
        columns: row.columns.clone(),
        frame: None,
        background: row.background,
        links,
        inset: None,
        whole: false,
        last: false,
        cell: (10, 20),
        pixels,
    };
    let mut out = Vec::new();
    blocks.write_row(&row, &mut out).unwrap();
    out
}

#[test]
fn the_cells_made_ahead_are_the_cells_the_adapter_draws_itself() {
    let picture = see_through();
    let plan = cells_plan();
    let image = Identity::of(picture.as_raw(), 20, 60, plan.cells, None);
    let pixels = |_: Identity| Ok(std::rc::Rc::new(picture.clone()));
    // Not black: the rows without a background show what is under a
    // transparent pixel, and that must be the adapter's backdrop.
    let backdrop = [30, 120, 60];
    for depth in [
        Depth::True,
        Depth::C256,
        Depth::Gray,
        Depth::Mono,
        Depth::C16,
    ] {
        let adapter = || {
            Blocks::made(
                Look {
                    set: Set::ALL,
                    depth,
                    palette: Palette16::tango(),
                },
                backdrop,
            )
        };
        let prepare = adapter()
            .preparing(plan.clone())
            .expect("blocks prepares ahead");
        let ahead = prepare
            .prepare(&picture, 0)
            .expect("the picture is prepared");
        assert_eq!(ahead.image, image, "{depth:?}");
        let mut adopter = adapter();
        adopter.adopt(vec![ahead], false);
        let mut own = adapter();
        for row in &plan.rows {
            // A link over the first row, which the row writes around.
            let links = if row.row == 0 {
                vec![link(0..1)]
            } else {
                vec![]
            };
            let adopted = written_row(&mut adopter, image, None, row, &links);
            let encoded = written_row(&mut own, image, Some(&pixels), row, &links);
            assert_eq!(adopted, encoded, "{depth:?}, row {}", row.row);
        }
        assert_eq!(adopter.encoded_pictures(), 0, "{depth:?}: nothing encoded");
    }
}

#[test]
fn a_frame_is_not_prepared_once_the_frames_before_it_took_the_share_of_the_cache() {
    let picture = see_through();
    let look = Look {
        set: Set::ALL,
        depth: Depth::True,
        palette: Palette16::tango(),
    };
    let one = Blocks::made(look, [0, 0, 0])
        .preparing(cells_plan())
        .unwrap()
        .prepare(&picture, 0)
        .unwrap()
        .weight();
    // The pins may take half the cache's budget.
    let half = 4 * one;
    let adapter = Blocks::sized(look, [0, 0, 0], 2 * half);
    let prepare = adapter.preparing(cells_plan()).unwrap();
    assert!(prepare.prepare(&picture, half - one).is_some(), "just fits");
    assert!(prepare.prepare(&picture, half - one + 1).is_none());
    assert!(prepare.prepare(&picture, half).is_none());
    // Two placements of the picture share it.
    let shared = adapter
        .preparing(Plan {
            share: 2,
            ..cells_plan()
        })
        .unwrap();
    assert!(shared.prepare(&picture, half / 2 - one).is_some());
    assert!(shared.prepare(&picture, half / 2 - one + 1).is_none());
}
