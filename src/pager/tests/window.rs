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
fn without_a_size_the_columns_are_those_the_window_last_had() {
    // The window's size was known, then lost: `fit` keeps the columns it
    // last found, and `--width` does not narrow them.
    let mut caps = Capabilities::ansi(80);
    let mut cell = None;
    fit(&mut caps, Some(window(120, 40)), (Some(40), 0), &mut cell);
    fit(&mut caps, None, (Some(40), 0), &mut cell);
    let inputs = Inputs::new(caps);
    assert_eq!(columns_of(None, &inputs.caps), 120);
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
        place: Some(Box::new(|soon| {
            assert!(!soon, "the place is waited for");
            calls.set(calls.get() + 1);
            asked.map(Into::into)
        })),
        ..Options::new(SearchCase::Smart)
    };
    let mut terminal = Fake::new(80, 24, keys);
    run_document(&numbers(5), &mut inputs, options, &mut terminal);
    (inputs.caps.carrier.place, calls.get())
}

#[test]
fn after_a_lend_the_place_of_the_pane_is_asked_again() {
    // The pane may have moved while the shell or the editor had it.
    let before = PanePlace { row: 1, column: 1 };
    let moved = PanePlace { row: 1, column: 42 };
    let (place, calls) = place_after(&[b"\x1a"], Some(before), Some(moved));
    assert_eq!((place, calls), (Some(moved), 1));
}

#[test]
fn a_failed_ask_keeps_the_last_place_and_without_one_nothing_is_asked() {
    let before = PanePlace { row: 2, column: 1 };
    let (place, calls) = place_after(&[b"\x0c"], Some(before), None);
    assert_eq!((place, calls), (Some(before), 1));
    // The first ask failed: no place, and one found later is not used.
    let (place, calls) = place_after(&[b"\x0c"], None, Some(before));
    assert_eq!((place, calls), (None, 0));
}

/// The frames drawn of `document` on a terminal behind tmux whose pane was
/// at `before`, when tmux's hook signals after the first read and tmux then
/// says the pane is at `now`, with `caps`; and how many times it was asked.
fn frames_after_a_signal(
    document: &Document,
    before: PanePlace,
    now: PanePlace,
    caps: Capabilities,
) -> (Vec<String>, usize) {
    let mut inputs = Inputs::new(Capabilities {
        carrier: crate::typeset::caps::Carrier {
            place: Some(before),
            ..crate::typeset::caps::Carrier::tmux()
        },
        ..caps
    });
    let mut terminal = Fake::new(40, 10, &[b"", b"j"]).signalling_after(&[0]);
    let signalled = std::rc::Rc::clone(&terminal.signalled);
    let calls = std::cell::Cell::new(0);
    let options = Options {
        place: Some(Box::new(|soon| {
            assert!(!soon, "the place is waited for");
            calls.set(calls.get() + 1);
            Some(if signalled.get() { now } else { before }.into())
        })),
        ..Options::new(SearchCase::Smart)
    };
    run_document(document, &mut inputs, options, &mut terminal);
    (terminal.frames(), calls.get())
}

#[test]
fn a_pane_swapped_without_a_resize_is_drawn_whole_at_its_new_place() {
    let (before, moved) = (
        PanePlace { row: 1, column: 1 },
        PanePlace { row: 1, column: 42 },
    );
    let (frames, calls) =
        frames_after_a_signal(&numbers(40), before, moved, Capabilities::sixel(40));
    assert_eq!(calls, 1);
    assert!(frames[1].contains("\x1b[2J"), "{frames:?}");
}

#[test]
fn a_signal_at_an_unchanged_place_draws_whole_as_leaving_copy_mode_needs() {
    // tmux erases the pictures when copy mode ends, and the pane stays where
    // it was.
    let at = PanePlace { row: 1, column: 1 };
    let (frames, calls) = frames_after_a_signal(&numbers(40), at, at, Capabilities::sixel(40));
    assert_eq!(calls, 1);
    assert!(frames[1].contains("\x1b[2J"), "{frames:?}");
}

#[test]
fn kitty_asks_nothing_after_a_signal() {
    let before = PanePlace { row: 1, column: 1 };
    let (_, calls) = frames_after_a_signal(&numbers(40), before, before, Capabilities::kitty(40));
    assert_eq!(calls, 0);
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
    // The pane swaps with one of its size: no resize, no focus event; the
    // hook's signal comes, and tmux says `moved` from then on.
    let mut terminal = Fake::new(40, 10, &[b"", b"j"]).signalling_after(&[0]);
    let signalled = std::rc::Rc::clone(&terminal.signalled);
    let options = Options {
        place: Some(Box::new(|soon| {
            assert!(!soon, "the place is waited for");
            Some(if signalled.get() { moved } else { before }.into())
        })),
        ..Options::new(SearchCase::Smart)
    };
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
fn a_signal_from_tmux_asks_the_place_once_and_keeps_it_for_the_next_layout() {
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
        place: Some(Box::new(|soon| {
            assert!(!soon, "the place is waited for");
            calls.set(calls.get() + 1);
            Some(if signalled.get() { moved } else { before }.into())
        })),
        ..Options::new(SearchCase::Smart)
    };
    run_document(&document, &mut inputs, options, &mut terminal);
    // The one ask is the signal's, and the place stays for the next layout.
    assert_eq!(calls.get(), 1);
    assert_eq!(inputs.caps.carrier.place, Some(moved));
}

#[test]
fn behind_a_zoomed_pane_nothing_is_drawn_until_the_next_signal_finds_it_shown() {
    use crate::typeset::caps::{Carrier, PaneView};
    let at = PanePlace { row: 1, column: 1 };
    let mut inputs = Inputs::new(Capabilities {
        carrier: Carrier {
            place: Some(at),
            ..Carrier::tmux()
        },
        ..Capabilities::sixel(40)
    });
    // A zoom signals while kiri's pane is hidden, and the unzoom signals.
    let mut terminal = Fake::new(40, 10, &[b"", b"", b""]).signalling_after(&[0, 1]);
    let calls = std::cell::Cell::new(0);
    let options = Options {
        place: Some(Box::new(|soon| {
            assert!(!soon, "the place is waited for");
            calls.set(calls.get() + 1);
            Some(PaneView {
                hidden: calls.get() == 1,
                ..at.into()
            })
        })),
        ..Options::new(SearchCase::Smart)
    };
    run_document(&numbers(40), &mut inputs, options, &mut terminal);
    let frames = terminal.frames();
    // The first frame, none while hidden, and the whole page once shown.
    assert_eq!(calls.get(), 2);
    assert_eq!(frames.len(), 2, "{frames:?}");
    assert!(frames[1].contains("\x1b[2J"), "{frames:?}");
}
