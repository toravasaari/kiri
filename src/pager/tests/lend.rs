//! The terminal given away and taken back: what the pager does before and
//! after, and what it says of the work.

use super::files::two_files;
use super::*;
use crate::session::sources::FileKind;
use crate::session::step::Edit;
use crate::testing::props_config;
use crate::typeset::images::animation::Plays;
use proptest::prelude::*;

/// Ctrl+Z, which asks for a stop, and `E`, which asks for the editor.
const STOP: &[u8] = b"\x1a";
const EDIT: &[u8] = b"E";

/// A run of 30 lines in a window of 8 rows on a terminal that gives `keys`,
/// and lends come to `done`.
fn lent(keys: &[&[u8]], done: Done) -> Fake {
    let mut terminal = Fake::new(60, 8, keys);
    terminal.done = Some(done);
    show(&numbers(30), &mut terminal);
    terminal
}

/// The 30 lines of [`lent`], read again from `notes.md` with `editor` as the
/// reader's editor, on a terminal that gives `keys`; the editor ends with
/// `done`.
fn edits(keys: &[&[u8]], editor: Option<&str>, done: Done) -> Fake {
    let mut reload = Then::new([Reloaded::Document(numbers(30))]);
    let mut terminal = Fake::new(60, 8, keys);
    terminal.done = Some(done);
    let mut inputs = Inputs::new(Capabilities::ansi(80));
    let options = Options {
        files: Some(&mut reload),
        editor: editor.map(Into::into),
        ..Options::new(SearchCase::Smart)
    };
    run_document(&numbers(30), &mut inputs, options, &mut terminal);
    terminal
}

/// The files of [`two_files`] shown as several files, each from its origin
/// and of its kind, none read again, on a terminal that gives `keys`; the
/// editor is `vi` and ends with `done`.
fn several_as(
    origins: [Option<&str>; 2],
    kinds: [FileKind; 2],
    keys: &[&[u8]],
    done: Done,
) -> Fake {
    let files = two_files();
    let mut session = Session::new(files.iter().map(|file| file.name.as_str()));
    let ids: Vec<_> = session.sources().iter().map(|source| source.id()).collect();
    for (id, (origin, kind)) in ids.into_iter().zip(origins.into_iter().zip(kinds)) {
        session.came_from(id, origin.map(Into::into), kind);
    }
    let mut terminal = Fake::new(100, 8, keys);
    terminal.done = Some(done);
    let mut inputs = Inputs::new(Capabilities::ansi(80));
    let options = Options {
        editor: Some("vi".into()),
        ..Options::new(SearchCase::Smart)
    };
    run(
        Content::Files(&files),
        None,
        session,
        &mut inputs,
        options,
        &mut Loads::new(),
        &mut terminal,
    )
    .unwrap();
    terminal
}

/// The files of [`two_files`] shown as several files, all regular, with
/// `a.md` and `b.md` as their paths.
fn several(keys: &[&[u8]], done: Done) -> Fake {
    several_as(
        [Some("a.md"), Some("b.md")],
        [FileKind::Regular; 2],
        keys,
        done,
    )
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
fn a_lend_in_a_narrow_window_leaves_the_reader_their_place() {
    // Ctrl+Z, and `E` with its reread: the window made wide again shows the
    // row that was at the top before it was made narrow.
    let words: String = (1..=200).map(|n| format!("w{n} ")).collect();
    let document = crate::typeset::parse::parse(&words);
    for (key, done) in [(STOP, Done::Stopped(true)), (EDIT, Done::Edited(0))] {
        let mut reload = Then::new([Reloaded::Document(document.clone())]);
        let reads: &[&[u8]] = &[b"jjj", b"", b"", key, b"", b"", b""];
        let mut terminal = Fake::new(80, 8, reads);
        terminal.done = Some(done);
        let sizes = [window(80, 8); 2].into_iter();
        let sizes = sizes.chain([window(47, 8); 3]).chain([window(80, 8); 3]);
        terminal.sizes = sizes.collect();
        let mut inputs = Inputs::new(Capabilities::ansi(80));
        let options = Options {
            files: Some(&mut reload),
            editor: Some("vi".into()),
            ..Options::new(SearchCase::Smart)
        };
        run_document(&document, &mut inputs, options, &mut terminal);
        let screens = terminal.screens();
        let rows = |screen: &[String]| {
            (1..8)
                .map(|row| unstyled(screen_row(screen, row)))
                .collect()
        };
        let tops: Vec<Vec<String>> = screens.iter().map(|screen| rows(screen)).collect();
        let narrow = tops
            .iter()
            .position(|rows| rows.iter().all(|row| row.len() < 47));
        assert!(narrow.is_some(), "{screens:#?}");
        let wide = &tops[narrow.expect("a narrow screen") - 1];
        assert_eq!(tops.last(), Some(wide), "{screens:#?}");
    }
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
        editor: Some("vi".into()),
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
    let terminal = several(&[EDIT], Done::Edited(0));
    assert_eq!(terminal.lent.len(), 1, "{:?}", status(&terminal));
    let status = status(&terminal);
    assert!(
        status.contains("restart kiri to see the changes"),
        "{status}"
    );
}

#[test]
fn e_gives_the_editor_the_file_and_the_line_of_the_top_line() {
    let keys: [&[u8]; 5] = [b"j", b"j", b"j", b"j", EDIT];
    let terminal = edits(&keys, Some("vi"), Done::Edited(0));
    let want = Work::Edit(Edit {
        editor: "vi".into(),
        file: "notes.md".into(),
        line: 5,
    });
    assert_eq!(terminal.lent, [want]);
}

#[test]
fn e_in_several_files_gives_the_file_under_the_top_and_its_line() {
    // `:n` goes to the start of b.md, and seven rows down its top is the
    // blank line before `Line 3`, which is on line 5 of b.md.
    let mut keys: Vec<&[u8]> = vec![b":n"];
    keys.extend(std::iter::repeat_n(b"j".as_slice(), 7));
    keys.push(EDIT);
    let terminal = several(&keys, Done::Edited(0));
    let want = Work::Edit(Edit {
        editor: "vi".into(),
        file: "b.md".into(),
        line: 5,
    });
    assert_eq!(terminal.lent, [want]);
}

#[test]
fn e_on_a_pdf_among_several_says_it_is_not_text_whatever_its_document_holds() {
    // b.md is a PDF by its source, though its document here is text.
    let keys: [&[u8]; 2] = [b":n", EDIT];
    let terminal = several_as(
        [Some("a.md"), Some("b.md")],
        [FileKind::Regular, FileKind::Pdf],
        &keys,
        Done::Edited(0),
    );
    assert!(terminal.lent.is_empty(), "{:?}", terminal.lent);
    let status = status(&terminal);
    assert!(
        status.contains("nothing to edit: not a text file"),
        "{status}"
    );
}

#[test]
fn e_on_a_file_that_was_not_opened_says_so_and_gives_no_work() {
    // missing.md has no origin: it could not be opened, so it has no path.
    let keys: [&[u8]; 2] = [b":n", EDIT];
    let terminal = several_as(
        [Some("a.md"), None],
        [FileKind::Regular, FileKind::NotOpened],
        &keys,
        Done::Edited(0),
    );
    assert!(terminal.lent.is_empty(), "{:?}", terminal.lent);
    let status = status(&terminal);
    assert!(
        status.contains("nothing to edit: the file was not opened"),
        "{status}"
    );
}

#[test]
fn e_on_a_pipe_among_several_says_it_is_not_text_and_gives_no_work() {
    // b.md is a pipe given by its path, such as `kiri a.md <(git diff)`.
    let keys: [&[u8]; 2] = [b":n", EDIT];
    let terminal = several_as(
        [Some("a.md"), Some("b.md")],
        [FileKind::Regular, FileKind::NotRegular],
        &keys,
        Done::Edited(0),
    );
    assert!(terminal.lent.is_empty(), "{:?}", terminal.lent);
    let status = status(&terminal);
    assert!(
        status.contains("nothing to edit: not a text file"),
        "{status}"
    );
}

#[test]
fn e_without_an_editor_says_so_and_gives_no_work() {
    let terminal = edits(&[EDIT], None, Done::Edited(0));
    assert!(terminal.lent.is_empty(), "{:?}", terminal.lent);
    assert!(status(&terminal).contains("set EDITOR to open an editor"));
}

#[test]
fn e_on_standard_input_says_so_and_gives_no_work() {
    // The document has no path: it came from standard input. The window is
    // wide enough for the whole message on the status line.
    let mut terminal = Fake::new(100, 8, &[EDIT]);
    terminal.done = Some(Done::Edited(0));
    show(&numbers(30), &mut terminal);
    assert!(terminal.lent.is_empty(), "{:?}", terminal.lent);
    let status = status(&terminal);
    assert!(
        status.contains("nothing to edit: the document came from standard input"),
        "{status}"
    );
}

#[test]
fn e_over_the_help_or_the_prompt_is_taken_by_them() {
    for keys in [[b"?".as_slice(), EDIT], [b"/".as_slice(), EDIT]] {
        let terminal = edits(&keys, Some("vi"), Done::Edited(0));
        assert!(terminal.lent.is_empty(), "{keys:?}: {:?}", terminal.lent);
    }
}

#[test]
fn ctrl_z_stops_kiri_over_the_help_and_over_the_prompt() {
    for keys in [[b"?".as_slice(), STOP], [b"/".as_slice(), STOP]] {
        let terminal = lent(&keys, Done::Stopped(true));
        assert_eq!(terminal.lent, [Work::Stop], "{keys:?}");
    }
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
    let terminal = run(&super::images::rested(&[
        STOP,
        &super::images::answer(id, true),
    ]));
    let out = String::from_utf8(terminal.out.clone()).unwrap();
    let lent = out.find(LENT).expect("lent");
    // The rest, the key that lends, and then the answer.
    let reads = terminal.marks.iter().filter(|(at, _)| *at <= lent).count();
    assert_eq!(reads, 5, "{out:?}");
}

/// `texts` shown as several text files, `f0.txt` and so on, in a window of
/// `rows` rows, with the name of the file sticky or not, on a terminal that
/// gives `keys`. The editor is `vi` and changes nothing.
fn edits_texts(texts: &[String], rows: u16, sticky_header: bool, keys: &[&[u8]]) -> Fake {
    let names: Vec<String> = (0..texts.len()).map(|n| format!("f{n}.txt")).collect();
    let files: Vec<File> = (names.iter().zip(texts))
        .map(|(name, text)| File {
            name: name.clone(),
            document: crate::typeset::parse::file(text, None).into(),
        })
        .collect();
    let mut session = Session::new(names.iter().map(String::as_str));
    let ids: Vec<_> = session.sources().iter().map(|source| source.id()).collect();
    for (id, name) in ids.into_iter().zip(&names) {
        session.came_from(id, Some(name.into()), FileKind::Regular);
    }
    let mut terminal = Fake::new(100, rows, keys);
    terminal.done = Some(Done::Edited(0));
    let mut inputs = Inputs::new(Capabilities::ansi(80));
    let options = Options {
        editor: Some("vi".into()),
        pager: PagerSettings {
            sticky_header,
            ..PagerSettings::new(SearchCase::Smart)
        },
        ..Options::new(SearchCase::Smart)
    };
    run(
        Content::Files(&files),
        None,
        session,
        &mut inputs,
        options,
        &mut Loads::new(),
        &mut terminal,
    )
    .unwrap();
    terminal
}

/// The work of an `E` that opens line `line` of `f{file}.txt`.
fn vi_at(file: usize, line: usize) -> Work {
    Work::Edit(Edit {
        editor: "vi".into(),
        file: format!("f{file}.txt").into(),
        line,
    })
}

#[test]
fn e_under_a_sticky_header_gives_the_first_line_that_is_not_covered() {
    // Two text files of 30 lines: `:12` puts line 12 just under the name of
    // the file, which covers line 11. `:30` and `j` leave only the blank line
    // between the files of the first one, whose last line is 30.
    let text: String = (1..=30).map(|n| format!("row {n}\n")).collect();
    let texts = [text.clone(), text];
    for (keys, sticky, line) in [
        (&[b":12\r".as_slice(), EDIT] as &[&[u8]], true, 12),
        (&[b":30\r", b"j", EDIT], true, 30),
        (&[b":30\r", b"j", EDIT], false, 30),
    ] {
        let terminal = edits_texts(&texts, 8, sticky, keys);
        assert_eq!(terminal.lent, [vi_at(0, line)], "{keys:?} {sticky}");
    }
}

#[test]
fn e_on_a_later_file_of_a_view_that_fits_gives_its_first_text_not_line_one() {
    // `:n` names the second file while the view stays at the top.
    let texts = ["f0l1\n".to_owned(), "\n\nf1l3\n".to_owned()];
    let terminal = edits_texts(&texts, 30, false, &[b":n", EDIT]);
    assert_eq!(terminal.lent, [vi_at(1, 3)]);
}

/// The file and the line of the mark in `row`, `f1l3` for line 3 of
/// `f1.txt`.
fn mark(row: &str) -> Option<(usize, usize)> {
    row.split_whitespace().find_map(|word| {
        let (file, line) = word.strip_prefix('f')?.split_once('l')?;
        Some((file.parse().ok()?, line.parse().ok()?))
    })
}

/// The rule of `E`, for each `E` of a run over `files`, each the number of
/// blank lines before each of its lines of text and after the last one: the
/// editor gets the file that the status line names, at the line of the first
/// text of it that the screen shows; when it shows none, the nearest above,
/// which is the file's last; line 1 at the start of the document, and in a
/// file without text.
///
/// `E` is pressed at every top row on the way down, and then after each of
/// `moves`.
fn check_e_at_every_top(files: &[(Vec<usize>, usize)], rows: u16, sticky: bool, moves: &[&[u8]]) {
    let mut texts = Vec::new();
    let mut last = Vec::new();
    for (n, (before, after)) in files.iter().enumerate() {
        let mut text = String::new();
        let mut line = 0;
        for &blanks in before {
            text.push_str(&"\n".repeat(blanks));
            line += blanks + 1;
            text.push_str(&format!("f{n}l{line}\n"));
        }
        text.push_str(&"\n".repeat(*after));
        texts.push(text);
        last.push(if before.is_empty() { 1 } else { line });
    }
    // More `j` than there are rows, so that the last top row is reached.
    let steps = texts.iter().map(|text| text.lines().count() + 3).sum();
    let mut keys = vec![EDIT];
    for key in std::iter::repeat_n(b"j".as_slice(), steps).chain(moves.iter().copied()) {
        keys.extend([key, EDIT]);
    }
    let terminal = edits_texts(&texts, rows, sticky, &keys);
    let edits: Vec<usize> = (0..keys.len()).filter(|&at| keys[at] == EDIT).collect();
    assert_eq!(terminal.lent.len(), edits.len());
    let out = String::from_utf8(terminal.out.clone()).unwrap();
    let screens = terminal.screens();
    let mut start = None;
    for (lent, read) in terminal.lent.iter().zip(edits) {
        // The screen the reader saw when pressing `E`.
        let written = &out[..terminal.marks[read].0];
        let shown = crate::frontend::sim::frames_in(written).len();
        let screen: Vec<String> = screens[shown - 1].iter().map(|row| unstyled(row)).collect();
        let (status, body) = screen.split_last().expect("rows");
        // One file has no name to tell it from others.
        let named = (0..texts.len())
            .find(|n| status.contains(&format!("f{n}.txt")))
            .or((texts.len() == 1).then_some(0))
            .unwrap_or_else(|| panic!("no file named in {status:?}"));
        let body = body.to_vec();
        let at_start = *start.get_or_insert_with(|| body.clone()) == body;
        let first = (body.iter().filter_map(|row| mark(row)))
            .find_map(|(file, line)| (file == named).then_some(line));
        let want = match at_start && named == 0 {
            true => 1,
            false => first.unwrap_or(last[named]),
        };
        assert_eq!(
            *lent,
            vi_at(named, want),
            "{files:?}, {rows} rows, sticky {sticky}, {body:#?} {status:?}"
        );
    }
}

proptest! {
    #![proptest_config(props_config())]

    /// The rule of `E` ([`check_e_at_every_top`]) with one and several
    /// files, short ones and empty ones, and blank lines at their ends and
    /// within. A file's header and the blank lines around it never fill a
    /// window, so that text below the top is on the screen.
    #[test]
    #[ignore = "slow"]
    fn e_at_every_top_row_gives_a_line_of_the_file_the_status_line_names(
        files in prop::collection::vec(
            (prop::collection::vec(0..3_usize, 0..8), 0..3_usize),
            1..4,
        ),
        rows in prop::sample::select(vec![10_u16, 13]),
        sticky in any::<bool>(),
        moves in prop::collection::vec(
            prop::sample::select(vec![b"k".as_slice(), b":n", b":p", b"g"]),
            0..8,
        ),
    ) {
        check_e_at_every_top(&files, rows, sticky, &moves);
    }
}

#[test]
fn the_focus_coming_back_after_a_lend_behind_tmux_sends_the_images_again() {
    // Where the focus is is not known after a lend: tmux may have dropped
    // what was sent to a pane that was not shown.
    let (document, mut inputs) = pictured([255, 0, 0, 255]);
    inputs.caps.carrier = crate::typeset::caps::Carrier::tmux();
    // The focus is in before the lend. The empty read is the wait for the
    // answer to the check of the image.
    let mut terminal = Fake::new(60, 6, &[b"\x1b[I", STOP, b"", b"\x1b[I"]);
    run_document(
        &document,
        &mut inputs,
        Options::new(SearchCase::Smart),
        &mut terminal,
    );
    let out = String::from_utf8(terminal.out.clone()).unwrap();
    let (_, after) = out.split_once(LENT).expect("lent");
    // Once with the screen after the lend, and once for the focus.
    assert_eq!(sent_ids(after).len(), 2, "{out:?}");
}

#[test]
fn a_reread_that_fails_after_the_editor_forgets_the_editors_error() {
    let mut reload = Then::new([
        Reloaded::Failed("gone".to_owned()),
        Reloaded::Document(numbers(30)),
    ]);
    let mut terminal = Fake::new(60, 8, &[EDIT, b"r"]);
    terminal.done = Some(Done::Edited(2));
    let mut inputs = Inputs::new(Capabilities::ansi(80));
    let options = Options {
        files: Some(&mut reload),
        editor: Some("vi".into()),
        ..Options::new(SearchCase::Smart)
    };
    run_document(&numbers(30), &mut inputs, options, &mut terminal);
    let status = status(&terminal);
    assert!(status.contains("reloaded"), "{status}");
}
