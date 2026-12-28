//! The terminal given away and taken back: what the pager does before and
//! after, and what it says of the work.

use super::*;
use crate::typeset::images::animation::Plays;

/// Ctrl+Z, which asks for a stop, and Ctrl+X, which asks for the editor.
const STOP: &[u8] = b"\x1a";
const EDIT: &[u8] = b"\x18";

/// A run of 30 lines in a window of 8 rows on a terminal that gives `keys`,
/// and lends come to `done`.
fn lent(keys: &[&[u8]], done: Done) -> Fake {
    let mut terminal = Fake::new(60, 8, keys);
    terminal.done = Some(done);
    show(&numbers(30), &mut terminal);
    terminal
}

/// The last row of the last frame `terminal` showed: the status line.
fn status(terminal: &Fake) -> String {
    let screens = terminal.screens();
    unstyled(screens.last().unwrap().last().unwrap())
}

#[test]
fn after_a_lend_the_frame_is_drawn_whole_with_the_same_top_line() {
    let terminal = lent(&[b"j", b"j", b"j", STOP], Done::Stopped(true));
    assert_eq!(terminal.lent, [Work::Stop]);
    let (screens, frames) = (terminal.screens(), terminal.frames());
    assert_eq!(screens.len(), 5, "{frames:?}");
    assert!(frames[4].contains("\x1b[2J"), "{frames:?}");
    // All but the status line, after which the frame before has the lend.
    assert_eq!(screens[4][..7], screens[3][..7]);
    assert!(!status(&terminal).contains("no shell"), "{frames:?}");
}

#[test]
fn a_stop_that_did_not_happen_is_told_on_the_status_line() {
    let terminal = lent(&[STOP], Done::Stopped(false));
    assert!(status(&terminal).contains("no shell to go back to"));
}

#[test]
fn a_key_cut_off_before_a_lend_is_dropped() {
    // A lone escape, read with the key that lends: taken with the `j` after
    // the lend, it would make it Alt+J.
    let terminal = lent(&[b"\x1a\x1b", b"j"], Done::Stopped(true));
    let screens = terminal.screens();
    assert_eq!(screens.len(), 3, "{screens:?}");
    assert_ne!(screens[2][0], screens[1][0]);
}

#[test]
fn a_terminal_that_does_not_come_back_ends_the_pager_with_nothing_drawn_on_it() {
    let mut terminal = Fake::new(60, 8, &[STOP, b"j"]);
    terminal.done = None;
    let mut loads = Loads::inline_builds();
    let mut inputs = Inputs::new(Capabilities::ansi(80));
    let options = Options::new(SearchCase::Smart);
    let document = numbers(30);
    let result = run(
        Content::Document(&document),
        None,
        session_for(&options),
        &mut inputs,
        options,
        &mut loads,
        &mut terminal,
    );
    assert!(result.is_err());
    let out = String::from_utf8(terminal.out.clone()).unwrap();
    assert!(out.ends_with(LENT), "{out:?}");
}

#[test]
fn the_cells_are_asked_again_after_a_lend_behind_tmux() {
    let (document, mut inputs) = (numbers(3), Inputs::new(Capabilities::ansi(80)));
    inputs.caps.carrier = crate::typeset::caps::Carrier::tmux();
    let mut terminal = Fake::new(60, 8, &[STOP]);
    run_document(
        &document,
        &mut inputs,
        Options::new(SearchCase::Smart),
        &mut terminal,
    );
    let out = String::from_utf8(terminal.out.clone()).unwrap();
    let (before, after) = out.split_once(LENT).expect("lent");
    assert!(!before.contains("\x1b[16t"), "{out:?}");
    assert!(after.contains("\x1b[16t"), "{out:?}");
}

/// The screen after the editor ended with `status`, with a file that then
/// reads as a line of its own.
fn edited(status: i32) -> Fake {
    let after = crate::typeset::parse::parse("After the editor\n");
    let mut reload = Then::new([Reloaded::Document(after)]);
    let mut terminal = Fake::new(60, 8, &[EDIT]);
    terminal.done = Some(Done::Edited(status));
    let mut inputs = Inputs::new(Capabilities::ansi(80));
    let options = Options {
        files: Some(&mut reload),
        ..Options::new(SearchCase::Smart)
    };
    run_document(&numbers(30), &mut inputs, options, &mut terminal);
    terminal
}

#[test]
fn the_file_is_read_again_after_the_editor() {
    let terminal = edited(0);
    let screens = terminal.screens();
    assert!(screen_text(screens.last().unwrap()).contains("After the editor"));
    assert!(status(&terminal).contains("reloaded"));
}

#[test]
fn an_error_of_the_editor_wins_over_reloaded() {
    let terminal = edited(2);
    let screens = terminal.screens();
    assert!(screen_text(screens.last().unwrap()).contains("After the editor"));
    let status = status(&terminal);
    assert!(
        status.contains("the editor ended with an error (2)"),
        "{status}"
    );
    assert!(!status.contains("reloaded"), "{status}");
}

#[test]
fn a_document_that_cannot_be_read_again_says_so_after_the_editor() {
    let terminal = lent(&[EDIT], Done::Edited(0));
    let status = status(&terminal);
    assert!(
        status.contains("restart kiri to see the changes"),
        "{status}"
    );
}

#[test]
fn what_played_is_on_its_first_frame_after_a_lend() {
    let (document, mut inputs) = super::animations::animated(0, Plays::Forever);
    let mut terminal = Fake::new(60, 6, &[b"\t", b"p", b"", STOP, b""]);
    run_document(
        &document,
        &mut inputs,
        Options::new(SearchCase::Smart),
        &mut terminal,
    );
    let out = String::from_utf8(terminal.out.clone()).unwrap();
    let (before, after) = out.split_once(LENT).expect("lent");
    // Started before, and after it sent again, stopped and never started.
    assert!(before.contains(",s=3,"), "{out:?}");
    assert!(!after.contains(",s=3,"), "{out:?}");
    // The mark of an animation that stands stopped.
    let last = terminal.frames().pop().unwrap();
    assert!(
        unstyled(&last).contains("\u{25a0} an animation"),
        "{last:?}"
    );
}

#[test]
fn a_late_answer_about_an_image_is_read_before_the_terminal_is_lent() {
    // Behind tmux kitty answers the check of the image sent, and an editor
    // would take the answer for keys.
    let run = |keys: &[&[u8]]| {
        let (document, mut inputs) = pictured([255, 0, 0, 255]);
        inputs.caps.carrier = crate::typeset::caps::Carrier::tmux();
        let mut terminal = Fake::new(60, 6, keys);
        run_document(
            &document,
            &mut inputs,
            Options::new(SearchCase::Smart),
            &mut terminal,
        );
        terminal
    };
    let first = run(&[]);
    let id = sent_ids(&String::from_utf8(first.out).unwrap())[0];
    let terminal = run(&[STOP, &super::images::answer(id, true)]);
    let out = String::from_utf8(terminal.out.clone()).unwrap();
    let lent = out.find(LENT).expect("lent");
    // The key that lends, and then the answer.
    let reads = terminal.marks.iter().filter(|(at, _)| *at <= lent).count();
    assert_eq!(reads, 2, "{out:?}");
}
