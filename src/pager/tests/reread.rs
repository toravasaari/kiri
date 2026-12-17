//! What the pager gives the files it reads a document again from, pinned
//! before the reread moved to `src/pager/reread.rs`.

use super::*;

/// Files that say whether the pager told them the document it shows, once
/// for each reread, and fail it.
#[derive(Default)]
struct Told {
    shown: Vec<bool>,
}

impl SourceFiles for Told {
    fn reread(
        &mut self,
        _: &Reread,
        shown: Option<&Document>,
        _: &mut Images,
        _: &mut Loads,
        _: &Capabilities,
    ) -> (Option<Look>, Reloaded) {
        self.shown.push(shown.is_some());
        (Some(READ), Reloaded::Failed("gone".to_owned()))
    }

    fn look(&mut self, _: &Path) -> Result<Look, String> {
        Ok(READ)
    }
}

#[test]
fn a_reread_is_told_the_document_shown() {
    let mut told = Told::default();
    let mut terminal = Fake::new(60, 6, &[b"r", b"", b"q"]);
    let mut inputs = Inputs::new(Capabilities::ansi(80));
    let options = Options {
        files: Some(&mut told),
        ..Options::new(SearchCase::Smart)
    };
    run_document(&numbers(10), &mut inputs, options, &mut terminal);
    assert_eq!(told.shown, [true]);
}

#[test]
fn a_reread_of_several_files_is_told_no_document() {
    let mut told = Told::default();
    let mut terminal = Fake::new(60, 6, &[b"r", b"", b"q"]);
    let mut inputs = Inputs::new(Capabilities::ansi(80));
    let files = [("a.md", 3), ("b.md", 4)].map(|(name, count)| File {
        name: name.to_owned(),
        document: numbers(count),
    });
    let mut session = Session::new(["a.md", "b.md"]);
    let (path, input) = ("a.md".into(), Input::Markdown);
    let first = session.sources()[0].id();
    session.read_from(
        first,
        SourceFile {
            path,
            input,
            look: Some(READ),
        },
    );
    let options = Options {
        files: Some(&mut told),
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
    assert_eq!(told.shown, [false]);
}

// A reread that waits: the files answer `Reloaded::Pending` and give the
// document later, as a PDF's open will. The pager goes on showing the
// document it has, and takes the answer in at the layout that is on when
// it comes.

/// `then` gives each pending answer after the polls it says; the run reads
/// `reads`, and then `empty` empty reads.
fn waiting_with(then: &mut Then, document: &Document, reads: &[&[u8]], empty: usize) -> Fake {
    reloading_in(21, Capabilities::ansi(80), document, then, reads, empty)
}

#[test]
fn a_reread_that_waits_leaves_the_document_shown_and_then_shows_the_new_one() {
    let new = crate::typeset::parse::parse("Newer text\n");
    let mut then = Then::new([Reloaded::Pending]).answering_later([(3, Reloaded::Document(new))]);
    let terminal = waiting_with(&mut then, &numbers(10), &[b"r"], 8);
    let screens = replay(&terminal.frames());
    assert_eq!((then.asked, then.answers), (1, 1), "{screens:#?}");
    let came = screens
        .iter()
        .position(|screen| at_top_of(screen, "Newer text"));
    let came = came.unwrap_or_else(|| panic!("the new document is shown: {screens:#?}"));
    assert!(came > 0, "{screens:#?}");
    assert!(
        screens[..came]
            .iter()
            .all(|screen| at_top_of(screen, "Line 1"))
    );
    let last = screens.last().unwrap();
    assert!(screen_row(last, 21).contains("reloaded"), "{screens:#?}");
}

#[test]
fn the_answer_of_a_reread_that_waited_brings_its_source_to_the_next_version() {
    let new = Reloaded::Document(rows(3));
    let mut then = Then::new([Reloaded::Pending]).answering_later([(2, new)]);
    let reads: [&[u8]; 7] = [b"r", b"", b"", b"", b"", b"", b"q"];
    let session = session_after(&numbers(10), &mut then, &reads);
    assert_eq!(then.answers, 1);
    let version = session.sources()[0].version();
    assert_eq!(version, crate::session::sources::Version::FIRST.next());
    // The answer is given the job the session describes, as a reread is.
    assert_eq!(then.jobs.len(), 2);
    assert_eq!(then.jobs[0].path, then.jobs[1].path);
}

#[test]
fn the_keys_pressed_while_a_reread_waits_are_answered_and_the_place_is_the_one_at_the_answer() {
    let mut then =
        Then::new([Reloaded::Pending]).answering_later([(4, Reloaded::Document(numbers(40)))]);
    let terminal = waiting_with(&mut then, &numbers(40), &[b"r", b"jjjj"], 8);
    let screens = replay(&terminal.frames());
    assert_eq!(then.answers, 1, "{screens:#?}");
    // Scrolled while the answer waited, before it came.
    assert!(screens.iter().any(|screen| at_top_of(screen, "Line 3")));
    let last = screens.last().unwrap();
    assert!(at_top_of(last, "Line 3"), "{screens:#?}");
    assert!(screen_row(last, 21).contains("reloaded"), "{screens:#?}");
}

#[test]
fn a_reread_that_fails_when_it_answers_tells_why_and_keeps_the_version() {
    let why = Reloaded::Failed("notes.md: gone".to_owned());
    let mut then = Then::new([Reloaded::Pending]).answering_later([(2, why)]);
    let terminal = waiting_with(&mut then, &numbers(10), &[b"r"], 6);
    let screens = replay(&terminal.frames());
    assert_eq!(then.answers, 1, "{screens:#?}");
    let last = screens.last().unwrap();
    assert!(at_top_of(last, "Line 1"), "{screens:#?}");
    assert!(
        screen_row(last, 21).contains("notes.md: gone"),
        "{screens:#?}"
    );
    let reads: [&[u8]; 6] = [b"r", b"", b"", b"", b"", b"q"];
    let mut again = Then::new([Reloaded::Pending])
        .answering_later([(2, Reloaded::Failed("notes.md: gone".to_owned()))]);
    let session = session_after(&numbers(10), &mut again, &reads);
    let version = session.sources()[0].version();
    assert_eq!(version, crate::session::sources::Version::FIRST);
}

#[test]
fn a_second_reload_while_one_waits_asks_again_and_only_the_newer_answer_is_taken() {
    let (older, newer) = (
        crate::typeset::parse::parse("Older text\n"),
        crate::typeset::parse::parse("Newer text\n"),
    );
    let mut then = Then::new([Reloaded::Pending, Reloaded::Pending]).answering_later([
        (3, Reloaded::Document(older)),
        (2, Reloaded::Document(newer)),
    ]);
    let terminal = waiting_with(&mut then, &numbers(10), &[b"r", b"", b"r"], 8);
    let screens = replay(&terminal.frames());
    // Asked twice, answered once, and by the newer.
    assert_eq!((then.asked, then.answers), (2, 1), "{screens:#?}");
    assert!(
        (screens.iter()).all(|screen| !at_top_of(screen, "Older text")),
        "{screens:#?}"
    );
    assert!(
        at_top_of(screens.last().unwrap(), "Newer text"),
        "{screens:#?}"
    );
}

#[test]
fn a_reload_that_answers_at_once_while_one_waits_takes_the_place_of_it() {
    let now = crate::typeset::parse::parse("At once\n");
    let later = crate::typeset::parse::parse("Too late\n");
    let mut then = Then::new([Reloaded::Pending, Reloaded::Document(now)])
        .answering_later([(2, Reloaded::Document(later))]);
    let terminal = waiting_with(&mut then, &numbers(10), &[b"r", b"", b"r"], 8);
    let screens = replay(&terminal.frames());
    assert_eq!((then.asked, then.answers), (2, 0), "{screens:#?}");
    assert!(
        at_top_of(screens.last().unwrap(), "At once"),
        "{screens:#?}"
    );
    assert!(
        (screens.iter()).all(|screen| !at_top_of(screen, "Too late")),
        "{screens:#?}"
    );
}

#[test]
fn quitting_while_a_reread_waits_ends_the_pager_and_asks_no_answer() {
    let mut then =
        Then::new([Reloaded::Pending]).answering_later([(100, Reloaded::Document(rows(3)))]);
    let terminal = waiting_with(&mut then, &numbers(10), &[b"r", b"", b"q"], 0);
    let screens = replay(&terminal.frames());
    assert_eq!((then.asked, then.answers), (1, 0), "{screens:#?}");
    assert!(at_top_of(screens.last().unwrap(), "Line 1"), "{screens:#?}");
}

/// The rows of `screen` that show `word`.
fn rows_with(screen: &[String], word: &str) -> usize {
    (screen.iter())
        .filter(|row| unstyled(row).contains(word))
        .count()
}

#[test]
fn a_resize_before_the_answer_lays_the_new_document_out_for_the_new_size() {
    let text = "alpha ".repeat(40);
    let (new, control) = (
        crate::typeset::parse::parse(&text),
        crate::typeset::parse::parse(&text),
    );
    let mut then = Then::new([Reloaded::Pending]).answering_later([(4, Reloaded::Document(new))]);
    let mut terminal = Fake::new(60, 21, &[b"r", b"", b"", b"", b"", b"", b"", b"", b""]);
    // The window narrows at the second read, before the answer comes.
    terminal.sizes = [window(60, 21), window(30, 21)].into();
    let mut inputs = Inputs::new(Capabilities::ansi(80));
    let options = Options {
        files: Some(&mut then),
        ..Options::new(SearchCase::Smart)
    };
    run_document(&numbers(10), &mut inputs, options, &mut terminal);
    let screens = replay(&terminal.frames());
    assert_eq!(then.answers, 1, "{screens:#?}");
    let last = screens.last().unwrap();
    // What the same document takes in a window of 30 columns, and of 60.
    let rows = |columns| {
        let mut terminal = Fake::new(columns, 21, &[b"q"]);
        show(&control, &mut terminal);
        rows_with(&replay(&terminal.frames())[0], "alpha")
    };
    let (narrow, wide) = (rows(30), rows(60));
    assert!(narrow > wide, "the text wraps more in a narrow window");
    assert_eq!(rows_with(last, "alpha"), narrow, "{screens:#?}");
}

/// The session as it ended, when `document` was shown with `then` to
/// reread it and the reader pressed `reads`.
fn session_after(document: &Document, then: &mut Then, reads: &[&[u8]]) -> Session {
    let mut terminal = Fake::new(60, 6, reads);
    let mut inputs = Inputs::new(Capabilities::ansi(80));
    let options = Options {
        files: Some(then),
        ..Options::new(SearchCase::Smart)
    };
    let session = session_for(&options);
    let content = Content::Document(document);
    run(
        content,
        None,
        session,
        &mut inputs,
        options,
        &mut Loads::new(),
        &mut terminal,
    )
    .unwrap()
}

#[test]
fn a_change_a_watch_saw_while_a_reread_waited_is_forgotten_when_the_answer_is_taken() {
    use crate::session::look::Change;
    use crate::session::look::Look;
    let look = Change::Changed(Look {
        modified: None,
        length: 1,
    });
    // The file is seen changed once while the reread waits, and the answer
    // read it as it was before. It looks the same after the answer: a first
    // sight again, as after any reload, not the second that asks for
    // another reread.
    let new = Reloaded::Document(rows(10));
    let mut then = Then::changing(
        [Reloaded::Pending, Reloaded::Document(rows(3))],
        [Change::Unchanged, look.clone(), look],
    )
    .answering_later([(1, new)])
    .answering_as(READ);
    let mut terminal = Fake::new(60, 21, &[b"r", b"", b"", b"", b"", b"", b"", b""]);
    let mut inputs = Inputs::new(Capabilities::ansi(80));
    let options = Options {
        pager: PagerSettings {
            follow: settings::Follow::On,
            ..PagerSettings::new(SearchCase::Smart)
        },
        files: Some(&mut then),
        ..Options::new(SearchCase::Smart)
    };
    run_document(&numbers(10), &mut inputs, options, &mut terminal);
    let screens = replay(&terminal.frames());
    assert_eq!((then.asked, then.answers), (1, 1), "{screens:#?}");
}
