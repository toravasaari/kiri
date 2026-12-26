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
        document: numbers(count).into(),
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
    // Once the answer is shown, nothing says reloading any more.
    assert!(
        screens[came..]
            .iter()
            .all(|screen| !screen_row(screen, 21).contains("reloading")),
        "{screens:#?}"
    );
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
fn the_place_kept_at_the_answer_follows_the_lines_the_answer_inserts_above() {
    let text = format!("Inserted A\n\nInserted B\n\n{}", numbers_source(40));
    let new = crate::typeset::parse::parse(&text);
    let mut then = Then::new([Reloaded::Pending]).answering_later([(4, Reloaded::Document(new))]);
    let terminal = waiting_with(&mut then, &numbers(40), &[b"r", b"jjjj"], 8);
    let screens = replay(&terminal.frames());
    assert_eq!(then.answers, 1, "{screens:#?}");
    // Scrolled to "Line 3" while the answer waited: the view stays at that
    // text, which moved down two blocks, and not at the same row.
    let last = screens.last().unwrap();
    assert!(at_top_of(last, "Line 3"), "{screens:#?}");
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

// A reread that waits, with the images of the document shown loading. The
// first document has one image, `a.png`, which the test brings to come at
// the read `at`; the reread's answer comes at the first poll.

/// The screens of a pager that shows `around(2, "a.png")`, whose image comes
/// at the read `comes`, and rereads it on `r` as `then` says, with `reads`.
fn loading_while_waiting(
    then: &mut Then,
    inputs: &mut Inputs,
    reads: &[&[u8]],
    comes: usize,
) -> Vec<Vec<String>> {
    use super::loading::{Coming, around, filled, run_coming};
    let coming = Coming::default();
    let key = ImageKey::from("a.png");
    coming.planned.borrow_mut().push(key.clone());
    let image = filled(20, 20, [255, 0, 0, 255]);
    coming.outcomes.borrow_mut().insert(key, Ok(image));
    let mut terminal = Fake::new(60, 12, reads);
    let bringing = coming.clone();
    terminal.hook = Some(Box::new(move |read| {
        if read == comes {
            bringing.bring();
        }
    }));
    let options = Options {
        files: Some(then),
        ..Options::new(SearchCase::Smart)
    };
    run_coming(&around(2, "a.png"), inputs, options, &coming, &mut terminal);
    replay(&terminal.frames())
}

#[test]
fn an_answer_that_comes_as_an_image_does_is_taken_at_the_layout_after_the_image() {
    let new = crate::typeset::parse::parse("Newer text\n");
    // Asked at the read of `r`; the answer and the image come at the next.
    let mut then = Then::new([Reloaded::Pending]).answering_later([(0, Reloaded::Document(new))]);
    let reads: [&[u8]; 5] = [b"r", b"", b"", b"", b""];
    let mut inputs = Inputs::new(screen_caps(80));
    let screens = loading_while_waiting(&mut then, &mut inputs, &reads, 1);
    assert_eq!((then.asked, then.answers), (1, 1), "{screens:#?}");
    let new = |screen: &Vec<String>| at_top_of(screen, "Newer text");
    let came = screens.iter().position(new);
    let came = came.unwrap_or_else(|| panic!("the new document is shown: {screens:#?}"));
    // The image was drawn into the old document first: the layout the image
    // ended did not take the answer, the next one did.
    let rendering = |screen: &Vec<String>| screen_row(screen, 12).contains("rendering");
    let before = &screens[..came];
    assert!(before.iter().any(rendering), "{screens:#?}");
    assert!(
        !rendering(&screens[came - 1]),
        "the image came in the old document: {screens:#?}"
    );
    assert!(at_top_of(&screens[came - 1], "Line 1"), "{screens:#?}");
}

#[test]
fn the_placeholders_of_the_images_that_load_stay_while_a_reread_waits() {
    let new = crate::typeset::parse::parse("Newer text\n");
    let mut then = Then::new([Reloaded::Pending]).answering_later([(100, Reloaded::Document(new))]);
    let reads: [&[u8]; 5] = [b"", b"r", b"", b"", b""];
    let mut inputs = Inputs::new(screen_caps(80));
    // The image loads with its old drawing, dimmed, in its place: a
    // placeholder that a layout does not make again.
    let key = ImageKey::from("a.png");
    let old = super::loading::filled(10, 10, [0, 0, 255, 255]);
    inputs
        .images
        .wait(key.clone(), crate::typeset::images::Placeholder::Old(old));
    let screens = loading_while_waiting(&mut then, &mut inputs, &reads, 99);
    // The reread was asked and has not answered, and the image that loads
    // has what stood in for it still.
    assert_eq!((then.asked, then.answers), (1, 0), "{screens:#?}");
    let placeholder = inputs.images.placeholder(&key);
    assert!(
        matches!(
            placeholder,
            Some(crate::typeset::images::Placeholder::Old(_))
        ),
        "{placeholder:?}"
    );
}

#[test]
fn a_reread_that_waits_is_let_go_when_a_link_opens_another_view() {
    use super::opening::{ansi, keyed, status_of, with_rows};
    let base = with_rows("[go](docs/other.md)", 8);
    let newer = crate::typeset::parse::parse("Newer text\n");
    // The reread of the base waits; Tab and Enter open the link over it.
    let mut then = Then::new([Reloaded::Pending])
        .answering_later([(3, Reloaded::Document(newer))])
        .opening([Reloaded::Document(rows(3))]);
    let keys: [&[u8]; 8] = [b"r", b"\t", b"\r", b"", b"", b"", b"", b""];
    let terminal = keyed(&base, (&mut ansi(), 8), &mut then, &keys, |_| {});
    let screens = terminal.screens();
    let last = screens.last().unwrap();
    // The answer was not asked for, and does not show in the opened view.
    assert_eq!((then.asked, then.answers), (1, 0), "{screens:#?}");
    assert!(status_of(last, 8).contains(" other.md"), "{last:?}");
    // From the view that is opened on, no frame says reloading.
    let opened = screens
        .iter()
        .position(|screen| status_of(screen, 8).contains(" other.md"));
    let opened = opened.unwrap_or_else(|| panic!("the view opens: {screens:#?}"));
    assert!(
        screens[opened..]
            .iter()
            .all(|screen| !status_of(screen, 8).contains("reloading")),
        "{screens:#?}"
    );
    assert!(screen_text(last).contains("Row 1"), "{last:?}");
    assert!(
        screens
            .iter()
            .all(|screen| !screen_text(screen).contains("Newer text")),
        "{screens:#?}"
    );
}

// The status line while a reread waits: it says "reloading…" for as long as
// the answer is awaited, whatever the reader does and whoever asked.

#[test]
fn a_key_while_a_reread_waits_keeps_reloading_in_the_status_line() {
    let mut then =
        Then::new([Reloaded::Pending]).answering_later([(4, Reloaded::Document(numbers(40)))]);
    let terminal = waiting_with(&mut then, &numbers(40), &[b"r", b"jjjj"], 8);
    let screens = replay(&terminal.frames());
    assert_eq!(then.answers, 1, "{screens:#?}");
    let came = screens
        .iter()
        .position(|screen| screen_row(screen, 21).contains("reloaded"));
    let came = came.unwrap_or_else(|| panic!("the answer is shown: {screens:#?}"));
    // The frames the key drew, before the answer: at least one.
    let scrolled = screens[..came]
        .iter()
        .position(|screen| at_top_of(screen, "Line 3"));
    let scrolled = scrolled.unwrap_or_else(|| panic!("the key scrolls: {screens:#?}"));
    assert!(scrolled < came, "{screens:#?}");
    for screen in &screens[scrolled..came] {
        assert!(
            screen_row(screen, 21).contains("reloading…"),
            "{screens:#?}"
        );
    }
}

#[test]
fn a_change_seen_while_followed_says_reloading_without_a_key() {
    use crate::session::look::{Change, Look};
    let look = Change::Changed(Look {
        modified: None,
        length: 1,
    });
    let new = Reloaded::Document(rows(3));
    let mut then = Then::changing([Reloaded::Pending], [Change::Unchanged, look.clone(), look])
        .answering_later([(3, new)])
        .answering_as(READ);
    let reads: Vec<&[u8]> = std::iter::repeat_n(b"".as_slice(), 40).collect();
    let mut terminal = Fake::new(60, 21, &reads);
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
    let said = screens
        .iter()
        .position(|screen| screen_row(screen, 21).contains("reloading…"));
    let said = said.unwrap_or_else(|| panic!("reloading is shown: {screens:#?}"));
    let came = screens
        .iter()
        .position(|screen| screen_row(screen, 21).contains("reloaded"));
    assert!(came.is_some_and(|came| said < came), "{screens:#?}");
}

#[test]
fn a_message_told_while_a_reread_waits_fades_and_then_reloading_shows_again() {
    let mut then =
        Then::new([Reloaded::Pending]).answering_later([(1000, Reloaded::Document(rows(3)))]);
    // `:w` tells that the columns are fitted, a fading message; the reads
    // after it are empty, long enough for the message to fade out.
    let mut reads: Vec<&[u8]> = vec![b"r", b":w"];
    reads.extend(std::iter::repeat_n(b"".as_slice(), 300));
    let mut terminal = Fake::new(60, 21, &reads);
    let mut inputs = Inputs::new(Capabilities::ansi(80));
    let options = Options {
        files: Some(&mut then),
        ..Options::new(SearchCase::Smart)
    };
    run_document(&numbers(10), &mut inputs, options, &mut terminal);
    let screens = replay(&terminal.frames());
    assert_eq!((then.asked, then.answers), (1, 0), "{screens:#?}");
    let fitted = screens
        .iter()
        .position(|screen| screen_row(screen, 21).contains("fitting the columns"));
    let fitted = fitted.unwrap_or_else(|| panic!("the message is shown: {screens:#?}"));
    let faded = screens[fitted..]
        .iter()
        .position(|screen| !screen_row(screen, 21).contains("fitting the columns"));
    let faded = faded.unwrap_or_else(|| panic!("the message fades: {screens:#?}"));
    let back = screens[fitted + faded..]
        .iter()
        .position(|screen| screen_row(screen, 21).contains("reloading…"));
    assert!(back.is_some(), "{screens:#?}");
}

#[test]
fn a_failed_answer_is_told_and_reloading_does_not_come_back_when_a_key_clears_it() {
    let why = Reloaded::Failed("notes.md: gone".to_owned());
    let mut then = Then::new([Reloaded::Pending]).answering_later([(2, why)]);
    let reads: [&[u8]; 7] = [b"r", b"", b"", b"", b"", b"", b"j"];
    let terminal = waiting_with(&mut then, &numbers(10), &reads, 2);
    let screens = replay(&terminal.frames());
    assert_eq!(then.answers, 1, "{screens:#?}");
    let told = screens
        .iter()
        .position(|screen| screen_row(screen, 21).contains("notes.md: gone"));
    let told = told.unwrap_or_else(|| panic!("the reason is shown: {screens:#?}"));
    // After the key that clears the reason, nothing says reloading.
    let cleared = &screens[told + 1..];
    assert!(
        cleared
            .iter()
            .all(|screen| !screen_row(screen, 21).contains("reloading")),
        "{screens:#?}"
    );
}
