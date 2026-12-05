//! What the pager takes from the window's size: the layout's width is
//! `--width` when it is given, and the window keeps its own columns.

use super::*;
use crate::typeset::caps::PanePlace;

#[test]
fn a_width_given_apart_from_the_window_leaves_the_window_its_columns() {
    let mut caps = Capabilities::ansi(80);
    let mut cell = None;
    fit(&mut caps, Some(window(120, 40)), (Some(40), 0), &mut cell);
    assert_eq!((caps.width, caps.window_width), (40, 120));
    fit(&mut caps, Some(window(100, 40)), (None, 0), &mut cell);
    assert_eq!((caps.width, caps.window_width), (100, 100));
}

#[test]
fn without_a_size_the_status_line_is_as_wide_as_the_window_was() {
    // The window's size was known, then lost: `fit` keeps the columns it
    // last found, and `--width` does not narrow the status line.
    let mut caps = Capabilities::ansi(80);
    let mut cell = None;
    fit(&mut caps, Some(window(120, 40)), (Some(40), 0), &mut cell);
    fit(&mut caps, None, (Some(40), 0), &mut cell);
    let inputs = Inputs::new(caps);
    let blocks = crate::typeset::block::Blocks::default();
    let map = crate::typeset::locate::Map::new(&[], &blocks);
    let files = Files::new(&[], &map, 0);
    let status = status_for("doc", None, (files, Vec::new()), &inputs, (None, true, 0));
    assert_eq!(status.width, 120);
}

#[test]
fn the_layout_is_as_wide_as_the_window_less_the_bar() {
    let mut caps = Capabilities::ansi(80);
    let mut cell = None;
    fit(&mut caps, Some(window(120, 40)), (None, 30), &mut cell);
    assert_eq!((caps.width, caps.window_width), (90, 120));
    // A window that grows or shrinks takes the bar's width from it again.
    fit(&mut caps, Some(window(110, 40)), (None, 30), &mut cell);
    assert_eq!((caps.width, caps.window_width), (80, 110));
    // The bar closes: the layout is the window's.
    fit(&mut caps, Some(window(110, 40)), (None, 0), &mut cell);
    assert_eq!((caps.width, caps.window_width), (110, 110));
}

#[test]
fn a_width_given_limits_the_documents_area_not_the_bar() {
    let mut caps = Capabilities::ansi(80);
    let mut cell = None;
    // `--width` narrower than what the bar leaves: the width given.
    fit(&mut caps, Some(window(140, 40)), (Some(60), 30), &mut cell);
    assert_eq!((caps.width, caps.window_width), (60, 140));
    // Wider than what the bar leaves: what it leaves.
    fit(&mut caps, Some(window(140, 40)), (Some(130), 30), &mut cell);
    assert_eq!((caps.width, caps.window_width), (110, 140));
    // Without the bar `--width` is the layout's width as it was.
    fit(&mut caps, Some(window(140, 40)), (Some(130), 0), &mut cell);
    assert_eq!(caps.width, 130);
}

#[test]
fn reading_modes_area_is_centred_in_what_the_bar_leaves() {
    use crate::typeset::reading::pen::Area as Pen;
    let mut caps = Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(80)
    };
    let mut cell = None;
    fit(&mut caps, Some(window(140, 40)), (None, 30), &mut cell);
    let theme = crate::typeset::theme::Theme::default();
    let look = crate::typeset::theme::Look::new(&theme, &caps);
    let area = Pen::of(&look, &caps, usize::from(caps.width), 100);
    // The area lies inside the 110 columns right of the bar, with the same
    // room on both sides of it, to a cell.
    let right = 110 - (area.left + area.area);
    assert!(area.left + area.area <= 110, "{area:?}");
    assert!(right.abs_diff(area.left) <= 1, "{area:?}");
}

/// The place of the pane in `inputs` after a run on sixel's adapter with
/// the carrier's place `before`, in which `keys` are pressed and tmux
/// answers `asked` when it is asked again, and how many times it was.
fn place_after(
    keys: &[&[u8]],
    before: Option<PanePlace>,
    asked: Option<PanePlace>,
) -> (Option<PanePlace>, usize) {
    let calls = std::cell::Cell::new(0);
    let mut inputs = Inputs::new(Capabilities {
        carrier: crate::typeset::caps::Carrier {
            place: before,
            ..crate::typeset::caps::Carrier::none()
        },
        ..Capabilities::sixel(80)
    });
    let options = Options {
        place: Some(Box::new(|| {
            calls.set(calls.get() + 1);
            asked
        })),
        ..Options::new(SearchCase::Smart)
    };
    let mut terminal = Fake::new(80, 24, keys);
    run_document(&numbers(5), &mut inputs, options, &mut terminal);
    (inputs.caps.carrier.place, calls.get())
}

#[test]
fn a_failed_ask_keeps_the_last_place_and_without_one_nothing_is_asked() {
    let before = PanePlace { row: 2, column: 1 };
    let (place, calls) = place_after(&[b"\x0c"], Some(before), None);
    assert_eq!((place, calls), (Some(before), 3));
    // The first ask failed: no place, and one found later is not used.
    let (place, calls) = place_after(&[b"\x0c"], None, Some(before));
    assert_eq!((place, calls), (None, 0));
}

/// The frames drawn on a terminal behind tmux whose pane was at `before`,
/// when the keys are pressed and tmux answers `told`, one answer an ask and
/// the last one after them; and how many times it was asked.
fn frames_behind_tmux(
    keys: &[&[u8]],
    before: PanePlace,
    told: &[Option<PanePlace>],
    caps: Capabilities,
) -> (Vec<String>, usize) {
    let calls = std::cell::Cell::new(0);
    let mut inputs = Inputs::new(Capabilities {
        carrier: crate::typeset::caps::Carrier {
            place: Some(before),
            ..crate::typeset::caps::Carrier::none()
        },
        ..caps
    });
    let options = Options {
        place: Some(Box::new(|| {
            calls.set(calls.get() + 1);
            told[(calls.get() - 1).min(told.len() - 1)]
        })),
        ..Options::new(SearchCase::Smart)
    };
    let mut terminal = Fake::new(40, 10, keys);
    run_document(&numbers(40), &mut inputs, options, &mut terminal);
    (terminal.frames(), calls.get())
}

#[test]
fn a_pane_swapped_without_a_resize_is_drawn_whole_at_its_new_place() {
    let (before, moved) = (
        PanePlace { row: 1, column: 1 },
        PanePlace { row: 1, column: 42 },
    );
    // No resize, no focus: only a key that scrolls. The place is asked
    // before each frame, the first one included.
    let told = [Some(before), Some(moved)];
    let (frames, calls) = frames_behind_tmux(&[b" "], before, &told, Capabilities::sixel(40));
    assert_eq!(frames.len(), 2, "{frames:?}");
    assert_eq!(calls, 2);
    assert!(frames[1].contains("\x1b[2J"), "{:?}", frames[1]);
    // A frame at the same place is not drawn whole again.
    let told = [Some(before)];
    let (frames, _) = frames_behind_tmux(&[b" "], before, &told, Capabilities::sixel(40));
    assert!(!frames[1].contains("\x1b[2J"), "{:?}", frames[1]);
}

#[test]
fn a_failed_ask_before_a_frame_keeps_the_place_and_kitty_asks_nothing() {
    let before = PanePlace { row: 1, column: 1 };
    let (frames, calls) = frames_behind_tmux(&[b" "], before, &[None], Capabilities::sixel(40));
    assert_eq!(calls, 2);
    assert!(!frames[1].contains("\x1b[2J"), "{:?}", frames[1]);
    // kitty's pictures follow their cells: nothing is asked.
    let (_, calls) = frames_behind_tmux(&[b" "], before, &[Some(before)], Capabilities::kitty(40));
    assert_eq!(calls, 0);
}

#[test]
fn a_place_found_by_ctrl_l_is_not_replaced_by_the_one_before_it() {
    let (a, b) = (
        PanePlace { row: 1, column: 1 },
        PanePlace { row: 1, column: 42 },
    );
    // The first frame's ask says `a`, Ctrl+L's own ask says `b`, and the ask
    // before the frame after it fails: the place stays `b`, in the carrier
    // the next layout runs by.
    let calls = std::cell::Cell::new(0);
    let told = [Some(a), Some(b), None];
    let mut inputs = Inputs::new(Capabilities {
        carrier: crate::typeset::caps::Carrier {
            place: Some(a),
            ..crate::typeset::caps::Carrier::none()
        },
        ..Capabilities::sixel(40)
    });
    let options = Options {
        place: Some(Box::new(|| {
            calls.set(calls.get() + 1);
            told[(calls.get() - 1).min(told.len() - 1)]
        })),
        ..Options::new(SearchCase::Smart)
    };
    let mut terminal = Fake::new(40, 10, &[b"\x0c"]);
    run_document(&numbers(40), &mut inputs, options, &mut terminal);
    assert_eq!(calls.get(), 3);
    assert_eq!(inputs.caps.carrier.place, Some(b));
}

#[test]
fn after_a_swap_the_tiles_of_a_picture_go_to_the_new_column() {
    use crate::typeset::caps::Carrier;
    let (before, moved) = (
        PanePlace { row: 1, column: 1 },
        PanePlace { row: 1, column: 42 },
    );
    let (_, mut inputs) = pictured([255, 0, 0, 255]);
    let text: String = (1..40).map(|n| format!("Line {n}\n\n")).collect();
    let document =
        crate::typeset::parse::parse(&format!("Above\n\n![a square](square.png)\n\n{text}"));
    inputs.caps = Capabilities {
        carrier: Carrier {
            place: Some(before),
            ..Carrier::tmux()
        },
        cell_pixels: Some((10, 20)),
        ..Capabilities::sixel(40)
    };
    // The pane swaps with one of its size: no resize, no focus event, and the
    // key only scrolls. tmux says `before` for the first frame and
    // `moved` after.
    let told = [Some(before), Some(moved)];
    let calls = std::cell::Cell::new(0);
    let options = Options {
        place: Some(Box::new(|| {
            calls.set(calls.get() + 1);
            told[(calls.get() - 1).min(told.len() - 1)]
        })),
        ..Options::new(SearchCase::Smart)
    };
    let mut terminal = Fake::new(40, 10, &[b"j"]);
    run_document(&document, &mut inputs, options, &mut terminal);
    let frames = terminal.frames();
    // A tile is written in a passthrough after a move to its cell.
    let column = |frame: &str| -> u16 {
        let at = frame
            .find("\x1bPtmux;\x1b\x1b[")
            .unwrap_or_else(|| panic!("a tile: {frame:?}"));
        let rest = &frame[at + "\x1bPtmux;\x1b\x1b[".len()..];
        let place = &rest[..rest.find('H').unwrap()];
        place.split(';').nth(1).unwrap().parse().unwrap()
    };
    // The picture's own column in the pane is the same: the tile moves by the
    // pane's.
    let (first, last) = (column(&frames[0]), column(frames.last().unwrap()));
    assert_eq!(last - first, 41, "{frames:?}");
}

#[test]
fn a_signal_from_tmux_asks_the_place_once_and_puts_the_tiles_there() {
    use crate::typeset::caps::Carrier;
    let (before, moved) = (
        PanePlace { row: 1, column: 1 },
        PanePlace { row: 1, column: 42 },
    );
    let document = crate::typeset::parse::parse("![a](a.png)\n");
    let mut inputs = Inputs::new(Capabilities {
        cell_pixels: Some((10, 20)),
        carrier: Carrier {
            place: Some(before),
            ..Carrier::tmux()
        },
        ..Capabilities::sixel(40)
    });
    inputs.caps.carrier.wraps_graphics = true;
    let mut terminal = Fake::new(40, 10, &[b"", b"j"]).signalling_after(&[0]);
    // tmux answers `moved` once the signal came, and not before.
    let signalled = std::rc::Rc::clone(&terminal.signalled);
    let calls = std::cell::Cell::new(0);
    let options = Options {
        place: Some(Box::new(|| {
            calls.set(calls.get() + 1);
            Some(if signalled.get() { moved } else { before })
        })),
        ..Options::new(SearchCase::Smart)
    };
    run_document(&document, &mut inputs, options, &mut terminal);
    // The place stays for the next layout.
    assert_eq!(inputs.caps.carrier.place, Some(moved));
}
