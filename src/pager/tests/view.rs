use super::*;

fn others() -> Document {
    crate::typeset::parse::parse("Other 1\n\nOther 2\n")
}

#[test]
fn shows_the_lines_laid_out_for_the_window() {
    let caps = Capabilities {
        height: Some(6),
        ..Capabilities::ansi(40)
    };
    let frames = show_laid_out(&numbers(10), &others(), caps);
    assert!(frames[0].contains("Other 1"), "{frames:?}");
    assert!(!frames[0].contains("Line 1"), "{frames:?}");
}

#[test]
fn lays_the_document_out_again_for_another_window() {
    let frames = show_laid_out(&numbers(10), &others(), Capabilities::ansi(80));
    assert!(frames[0].contains("Line 1"), "{frames:?}");
    assert!(!frames[0].contains("Other 1"), "{frames:?}");
}

#[test]
fn draws_the_document_and_quits_on_q() {
    let frames = shown(&numbers(10), 40, 6, &[b"q"]);
    assert_eq!(frames.len(), 1, "{frames:?}");
    assert!(frames[0].contains("Line 1"), "{frames:?}");
    assert!(frames[0].contains("Line 3"), "{frames:?}");
    assert!(!frames[0].contains("Line 4"), "{frames:?}");
}

#[test]
fn redraws_after_keys_that_move() {
    // Two lines down, then a key that does nothing, then the end.
    let frames = shown(&numbers(10), 40, 6, &[b"jj", b"x", b"", b"G"]);
    assert_eq!(frames.len(), 3, "{frames:?}");
    // Line 2 is at the top: the first row of the frame.
    assert!(frames[1].contains("\x1b[1;1H  Line 2"), "{frames:?}");
    assert!(frames[2].contains("Line 10"), "{frames:?}");
}

#[test]
fn a_key_split_over_two_reads_moves() {
    // Page Down as an escape character and the rest of its sequence.
    let frames = shown(&numbers(10), 40, 6, &[b"\x1b", b"[6~"]);
    assert_eq!(frames.len(), 2, "{frames:?}");
    assert!(frames[1].contains("\x1b[2;1H  Line 4"), "{frames:?}");
}

#[test]
fn the_status_line_is_on_the_bottom_row() {
    let frames = shown(&numbers(10), 40, 6, &[b"G"]);
    assert_eq!(frames.len(), 2, "{frames:?}");
    // The document takes the rows above it.
    assert!(frames[0].contains("\x1b[5;1H  Line 3"), "{frames:?}");
    assert!(!frames[0].contains("\x1b[6;1H  "), "{frames:?}");
    let status = |frame: &str| frame[frame.find("\x1b[6;1H").unwrap()..].to_owned();
    assert!(status(&frames[0]).contains(" kiri "), "{frames:?}");
    assert!(status(&frames[0]).contains(" notes.md "), "{frames:?}");
    assert!(status(&frames[0]).contains(" help"), "{frames:?}");
    assert!(status(&frames[1]).contains(" kiri "), "{frames:?}");
    assert!(status(&frames[1]).contains("100%"), "{frames:?}");
}

fn help_open(screen: &[String]) -> bool {
    screen_text(screen).contains(" Help ")
}

#[test]
fn the_help_opens_over_the_dimmed_document_and_escape_closes_it() {
    // The help, Escape, and G, which moves the document now.
    let frames = shown(&numbers(30), 60, 24, &[b"?", b"\x1b", b"", b"G"]);
    let screens = replay(&frames);
    assert_eq!(screens.len(), 4, "{screens:#?}");
    assert!(!help_open(&screens[0]), "{screens:#?}");
    assert!(help_open(&screens[1]), "{screens:#?}");
    assert!(
        screen_text(&screens[1]).contains("[0;2m  Line 1"),
        "{screens:#?}"
    );
    assert!(!help_open(&screens[2]), "{screens:#?}");
    assert!(!screen_text(&screens[2]).contains("[0;2m"), "{screens:#?}");
    assert_eq!(screens[0], screens[2]);
    assert!(screen_text(&screens[3]).contains("100%"), "{screens:#?}");
}

#[test]
fn question_mark_and_q_close_the_help_and_q_does_not_quit() {
    // ? ? closes, ? q closes without quitting, G moves, q quits.
    let frames = shown(&numbers(30), 60, 24, &[b"?", b"?", b"?", b"q", b"G", b"q"]);
    let screens = replay(&frames);
    assert_eq!(screens.len(), 6, "{screens:#?}");
    assert!(help_open(&screens[1]), "{screens:#?}");
    assert!(!help_open(&screens[2]), "{screens:#?}");
    assert!(help_open(&screens[3]), "{screens:#?}");
    assert!(!help_open(&screens[4]), "{screens:#?}");
    assert!(screen_text(&screens[5]).contains("100%"), "{screens:#?}");
}

#[test]
fn capital_q_closes_the_help_as_q_does() {
    let frames = shown(&numbers(30), 60, 24, &[b"?", b"Q", b"G"]);
    let screens = replay(&frames);
    assert_eq!(screens.len(), 4, "{screens:#?}");
    assert!(!help_open(&screens[2]), "{screens:#?}");
}

#[test]
fn the_help_s_bottom_edge_has_no_text() {
    let mut terminal = Fake::new(60, 30, &[b"?"]);
    run_document(
        &numbers(30),
        &mut Inputs::new(Capabilities::ansi(80)),
        Options::new(SearchCase::Smart),
        &mut terminal,
    );
    let screens = terminal.screens();
    let row = screens[1]
        .iter()
        .map(|row| unstyled(row))
        .find(|row| row.contains('╰'))
        .expect("the frame's bottom edge");
    let edge = &row[row.find('╰').unwrap()..row.find('╯').unwrap()];
    assert!(edge.chars().skip(1).all(|c| c == '─'), "{edge:?}");
}

#[test]
fn h_closes_the_help_as_question_mark_does() {
    let frames = shown(&numbers(30), 60, 24, &[b"?", b"h", b"G"]);
    let screens = replay(&frames);
    assert_eq!(screens.len(), 4, "{screens:#?}");
    assert!(help_open(&screens[1]), "{screens:#?}");
    assert!(!help_open(&screens[2]), "{screens:#?}");
}

#[test]
fn backspace_leaves_the_help_open() {
    // Backspace, x and F5 do nothing; the document does not move.
    let frames = shown(&numbers(30), 60, 24, &[b"?", b"\x7f", b"x", b"\x1b[15~"]);
    let screens = replay(&frames);
    assert!(
        screens.iter().skip(1).all(|screen| help_open(screen)),
        "{screens:#?}"
    );
    assert_eq!(screens.last(), screens.get(1), "{screens:#?}");
}

#[test]
fn moving_keys_scroll_the_help_and_not_the_document() {
    let mut terminal = Fake::new(60, 24, &[b"?", b"j", b"G", b"g", b"\x1b", b""]);
    show(&numbers(30), &mut terminal);
    let screens = terminal.screens();
    assert_eq!(screens.len(), 6, "{screens:#?}");
    let text = |screen: &[String]| screen_text(screen);
    assert!(!text(&screens[1]).contains("this help"), "{screens:#?}");
    // The end of the help: its last row.
    assert!(text(&screens[3]).contains("this help"), "{screens:#?}");
    assert_ne!(screens[1], screens[2]);
    assert_ne!(screens[2], screens[3]);
    // g goes back to the top of the help.
    assert_eq!(screens[4], screens[1]);
    // The document stayed at the top.
    assert_eq!(screens[5], screens[0], "{screens:#?}");
}

#[test]
fn the_wheel_and_enter_scroll_the_help() {
    let down: &[u8] = b"\x1b[<65;10;3M";
    let frames = shown(&numbers(30), 60, 24, &[b"?", down, b"\r"]);
    let screens = replay(&frames);
    assert_eq!(screens.len(), 4, "{screens:#?}");
    assert_ne!(screens[1], screens[2], "{screens:#?}");
    assert_ne!(screens[2], screens[3], "{screens:#?}");
    assert!(help_open(&screens[3]), "{screens:#?}");
}

#[test]
fn ctrl_with_the_wheel_scrolls_the_help_as_far_as_the_wheel_and_leaves_the_document() {
    let plain: &[u8] = b"\x1b[<65;10;3M";
    let ctrl: &[u8] = &ctrl_wheel_down(10, 3);
    let after = |notch: &[u8]| {
        let frames = shown(&numbers(30), 60, 24, &[b"?", notch]);
        let screens = replay(&frames);
        assert_eq!(screens.len(), 3, "{screens:#?}");
        screens
    };
    let (by_plain, by_ctrl) = (after(plain), after(ctrl));
    assert_ne!(by_plain[1], by_plain[2], "the wheel scrolls the help");
    assert_eq!(by_ctrl[2], by_plain[2], "{by_ctrl:#?}");
}

#[test]
fn opening_the_help_keeps_the_document_where_it_was() {
    let frames = shown(&numbers(30), 60, 24, &[b"G", b"?", b"\x1b", b""]);
    let screens = replay(&frames);
    assert_eq!(screens.len(), 4, "{screens:#?}");
    assert_eq!(screens[3], screens[1], "{screens:#?}");
}

#[test]
fn the_help_opens_at_moving_with_nothing_else_to_say() {
    let frames = shown(&numbers(30), 60, 24, &[b"?"]);
    let screens = replay(&frames);
    assert!(
        screen_row(&screens[1], 3).contains("Moving"),
        "{screens:#?}"
    );
}

#[test]
fn the_help_opens_at_the_search_while_its_marks_show() {
    let frames = shown(&numbers(30), 60, 24, &[b"/line 2\r", b"?"]);
    let screens = replay(&frames);
    assert!(
        screen_row(&screens[2], 2).contains("Searching"),
        "{screens:#?}"
    );
}

#[test]
fn the_help_of_a_window_that_narrows_is_laid_out_anew_and_stays_open() {
    let mut terminal = Fake::new(60, 24, &[b"?", b""]);
    terminal.sizes = [window(60, 24), window(40, 24)].into();
    show(&numbers(30), &mut terminal);
    let screens = terminal.screens();
    let last = screens.last().unwrap();
    assert!(help_open(last), "{screens:#?}");
    // The title's row is narrower: the help was laid out for 40 columns.
    assert!(
        screen_row(last, 2).len() < screen_row(&screens[1], 2).len(),
        "{screens:#?}"
    );
}

#[test]
fn the_wheel_scrolls_three_lines_a_notch() {
    // Two notches down, then one up.
    let down = b"\x1b[<65;5;3M";
    let frames = shown(&numbers(20), 40, 6, &[down, down, b"\x1b[<64;5;3M"]);
    assert_eq!(frames.len(), 4, "{frames:?}");
    // Each line of text has a blank line after it: three lines down
    // from the top is the blank one above Line 3.
    assert!(frames[1].contains("\x1b[2;1H  Line 3"), "{frames:?}");
    assert!(frames[2].contains("\x1b[1;1H  Line 4"), "{frames:?}");
    assert!(frames[3].contains("\x1b[2;1H  Line 3"), "{frames:?}");
}

#[test]
fn clicks_do_nothing() {
    // A click and its release leave the help open, and Escape closes it
    // without moving.
    let click = b"\x1b[<0;5;3M\x1b[<0;5;3m";
    let frames = shown(&numbers(30), 60, 24, &[b"?", click, b"\x1b", b""]);
    let screens = replay(&frames);
    assert_eq!(screens.len(), 3, "{screens:#?}");
    assert!(
        screen_text(&screens[1]).contains("down a line"),
        "{screens:#?}"
    );
    assert_eq!(screens[2], screens[0]);
    // A click without SGR encoding, with the button a space and the
    // column and row a q each, neither moves nor quits; j then moves.
    let frames = shown(&numbers(30), 60, 24, &[b"\x1b[M qq", b"j"]);
    let screens = replay(&frames);
    assert_eq!(screens.len(), 2, "{screens:#?}");
    assert!(
        screen_row(&screens[1], 2).starts_with("  Line 2"),
        "{screens:#?}"
    );
}

#[test]
fn ctrl_c_quits_even_from_the_help() {
    let frames = shown(&numbers(30), 60, 24, &[b"?", b"", b"G"]);
    assert_eq!(frames.len(), 2);
}

#[test]
fn a_window_of_one_row_shows_the_document_without_a_status_line() {
    // The help has no room, so q quits at once.
    let frames = shown(&numbers(10), 40, 1, &[b"?", b"q", b"G"]);
    assert_eq!(frames.len(), 1, "{frames:#?}");
    assert!(frames[0].contains("Line 1"), "{frames:#?}");
    assert!(!frames[0].contains(" kiri "), "{frames:#?}");
}

#[test]
fn a_window_of_one_row_opens_no_prompt() {
    // Without a status line `/` opens nothing, so G is a binding and
    // moves to the end.
    let frames = shown(&numbers(10), 40, 1, &[b"/", b"G"]);
    assert!(frames.last().unwrap().contains("Line 10"), "{frames:#?}");
}

#[test]
fn a_window_shrunk_to_one_row_leaves_the_help_open() {
    // Only the prompt closes when the status line goes. The window
    // shrinks before the next key, which scrolls the help: G does not
    // move the document.
    let mut terminal = Fake::new(40, 6, &[b"?", b"", b"G"]);
    terminal.sizes = [window(40, 6), window(40, 1)].into();
    show(&numbers(10), &mut terminal);
    let frames = terminal.frames();
    assert!(!frames.last().unwrap().contains("Line 10"), "{frames:#?}");
    assert!(frames.last().unwrap().contains(" Help "), "{frames:#?}");
}

#[test]
fn a_mouse_move_leaves_the_help_open() {
    // The move does not close the help; G scrolls it, Escape closes it.
    let motion: &[u8] = b"\x1b[<35;10;3M";
    let frames = shown(&numbers(30), 60, 24, &[b"?", motion, b"G", b"\x1b", b""]);
    let screens = replay(&frames);
    let help = |screen: &[String]| screen_text(screen).contains("down a line");
    let last = screens.last().unwrap();
    assert!(!help(last), "{screens:#?}");
    assert!(!screen_text(last).contains("100%"), "{screens:#?}");
}

#[test]
fn the_wheel_behind_the_help_does_not_scroll() {
    // The wheel down with Shift would scroll the document; the help
    // takes it, and Escape closes the help with the document where it was.
    let wheel: &[u8] = b"\x1b[<69;10;3M";
    let frames = shown(&numbers(30), 60, 24, &[b"?", wheel]);
    let screens = replay(&frames);
    // Nothing changed after the wheel: no frame follows it, so the help
    // did not scroll either.
    assert_eq!(screens.len(), 2, "{screens:#?}");
    assert!(
        screen_text(screens.last().unwrap()).contains("down a line"),
        "the help is still open: {screens:#?}"
    );
    let frames = shown(&numbers(30), 60, 24, &[b"?", wheel, b"\x1b", b""]);
    let screens = replay(&frames);
    assert_eq!(screens.last(), screens.first(), "{screens:#?}");
}

#[test]
fn a_window_shrunk_to_one_row_closes_the_prompt() {
    // Without a status line the prompt cannot show, so G is a
    // binding again and moves to the end.
    let mut terminal = Fake::new(40, 6, &[b"/", b"", b"G"]);
    terminal.sizes = [window(40, 6), window(40, 1)].into();
    show(&numbers(10), &mut terminal);
    let frames = terminal.frames();
    assert!(frames.last().unwrap().contains("Line 10"), "{frames:#?}");
}

#[test]
fn lays_the_document_out_again_for_a_new_window_size() {
    let mut terminal = Fake::new(40, 5, &[b"", b""]);
    terminal.sizes = [window(40, 5), window(8, 5)].into();
    let document = crate::typeset::parse::parse("A paragraph of several words\n");
    show(&document, &mut terminal);
    let frames = terminal.frames();
    assert_eq!(frames.len(), 2, "{frames:?}");
    assert!(
        frames[0].contains("A paragraph of several words"),
        "{frames:?}"
    );
    assert!(!frames[1].contains("A paragraph of"), "{frames:?}");
}

#[test]
fn a_heading_taller_than_the_window_is_drawn_at_normal_size() {
    let mut terminal = Fake::new(40, 3, &[b"G"]);
    let document = crate::typeset::parse::parse("# Title\n\nText\n");
    let mut inputs = Inputs::new(Capabilities::kitty(80));
    inputs.theme = crate::typeset::theme::Theme::large_headings();
    run_document(
        &document,
        &mut inputs,
        Options::new(SearchCase::Smart),
        &mut terminal,
    );
    let frames = terminal.frames();
    assert!(frames[0].contains("Title"), "{frames:?}");
    assert!(!frames[0].contains("\x1b]66;"), "{frames:?}");
    // The last page shows the text below it.
    assert!(frames.last().unwrap().contains("Text"), "{frames:?}");
}

#[test]
fn a_given_width_stays_when_the_window_changes() {
    let mut terminal = Fake::new(40, 5, &[b""]);
    terminal.sizes = [window(80, 5)].into();
    let document = crate::typeset::parse::parse("A paragraph of several words\n");
    let mut inputs = Inputs::new(Capabilities::ansi(80));
    run_document(
        &document,
        &mut inputs,
        Options {
            width: Some(10),
            ..Options::new(SearchCase::Smart)
        },
        &mut terminal,
    );
    // One frame before the window changed, and one after.
    assert_eq!(terminal.frames().len(), 2);
    for frame in terminal.frames() {
        assert!(!frame.contains("A paragraph of"), "{frame:?}");
    }
}

/// The terminal of [`known_colours`] with a background that shows as
/// `17;33;49`, one shade off, in an SGR code.
fn reported_background() -> Capabilities {
    let mut caps = known_colours();
    caps.background = Some(Color::Rgb(16, 32, 48));
    caps
}

#[test]
fn b_paints_the_terminal_s_background_and_takes_it_away() {
    let inputs = Inputs::new(reported_background());
    let frames = frames_of(&numbers(3), inputs, &[b"B", b"B"], 0);
    assert_eq!(frames.len(), 3, "{frames:?}");
    let painted = |frame: &str| frame.contains("48;2;17;33;49");
    assert!(!painted(&frames[0]), "{frames:?}");
    assert!(painted(&frames[1]), "{frames:?}");
    assert!(!painted(&frames[2]), "{frames:?}");
}

#[test]
fn b_takes_away_the_theme_s_background_and_brings_it_back() {
    let mut inputs = Inputs::new(reported_background());
    inputs.theme.background = Some(Color::Rgb(1, 2, 3));
    let frames = frames_of(&numbers(3), inputs, &[b"B", b"B"], 0);
    assert_eq!(frames.len(), 3, "{frames:?}");
    let painted = |frame: &str| frame.contains("48;2;1;2;3");
    assert!(painted(&frames[0]), "{frames:?}");
    assert!(!painted(&frames[1]), "{frames:?}");
    assert!(!frames[1].contains("48;2;17;33;49"), "{frames:?}");
    assert!(painted(&frames[2]), "{frames:?}");
}

#[test]
fn without_the_offset_b_paints_the_terminal_s_very_background() {
    let mut terminal = Fake::new(60, 6, &[b"B"]);
    let mut inputs = Inputs::new(reported_background());
    let options = Options {
        pager: PagerSettings {
            background_offset: false,
            ..PagerSettings::new(SearchCase::Smart)
        },
        ..Options::new(SearchCase::Smart)
    };
    run_document(&numbers(3), &mut inputs, options, &mut terminal);
    let frames = terminal.frames();
    assert_eq!(frames.len(), 2, "{frames:?}");
    assert!(frames[1].contains("48;2;16;32;48"), "{frames:?}");
    assert!(!frames[1].contains("48;2;17;33;49"), "{frames:?}");
}

#[test]
fn b_says_so_when_no_background_colour_is_known() {
    // The terminal did not tell its background, and the theme has none.
    let frames = frames_of(&numbers(3), Inputs::new(Capabilities::ansi(60)), &[b"B"], 0);
    assert_eq!(frames.len(), 2, "{frames:?}");
    let status = status_row(&frames[1], 6);
    assert!(status.contains("background colour not known"), "{status:?}");
}

#[test]
fn ctrl_l_draws_the_next_frame_whole() {
    let frames = shown(&numbers(30), 60, 24, &[b"\x0c"]);
    assert!(frames[1].contains("\x1b[2J"), "{:?}", frames[1]);
}

/// A paragraph of long words and then short ones: where in it a line starts
/// depends on the width, so the share of the lines above a place and the
/// place itself tell apart.
fn long_then_short() -> Document {
    let long: Vec<String> = (1..=10)
        .map(|n| format!("{n:02}{}", "L".repeat(28)))
        .collect();
    let short: Vec<String> = (1..=60).map(|n| format!("s{n:02}")).collect();
    crate::typeset::parse::parse(&format!("{} {}\n", long.join(" "), short.join(" ")))
}

#[test]
fn a_resize_keeps_the_first_character_of_the_top_line_on_the_top_line() {
    // Wide, the top line starts with the fourth short word. Narrow, the
    // long words take a line each and that word is on a line with its
    // neighbours, which is the top: not the line that has the same share
    // of the paragraph above it.
    let mut terminal = Fake::new(80, 4, &[b"jjjjj", b""]);
    terminal.sizes = [window(80, 4), window(36, 4)].into();
    show(&long_then_short(), &mut terminal);
    let screens = terminal.screens();
    assert_eq!(screens.len(), 3, "{screens:#?}");
    assert!(top_row_of(&screens[1]).starts_with("s04"), "{screens:#?}");
    assert!(top_row_of(&screens[2]).contains("s04"), "{screens:#?}");
}

#[test]
fn keys_after_the_question_mark_in_the_same_read_are_dropped() {
    // Opening the help ends the layout, as `M` and `W` do, so the j of
    // the same read does nothing: not a line of the help, not the document.
    let together = shown(&numbers(30), 60, 24, &[b"?j"]);
    let alone = shown(&numbers(30), 60, 24, &[b"?"]);
    assert_eq!(together, alone);
    assert_eq!(together.len(), 2, "{together:#?}");
}
