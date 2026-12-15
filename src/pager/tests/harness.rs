//! The harness of `src/session/step/harness.rs` and the loop show the same
//! screens: each case runs a document and the keys on the loop, with `Fake`,
//! and on the harness, and the screens of every frame must be equal. It is
//! what keeps the harness from drifting from the loop, which it answers the
//! effects of by code of its own.
//!
//! A pager test that needs no bytes and no images but the pages and bands of
//! reading mode may use the harness; each file of tests that moves to it keeps
//! one case here.

use super::reading::{reading, shows_page};
use super::sidebar::{SOURCE, long_paragraph, many};
use super::*;
use crate::session::sidebar::Visibility;
use crate::session::step::harness::Harness;
use crate::testing::rust;
use crate::typeset::reading::page::Wide;
use crate::typeset::theme::Theme;

/// A run of a document of `source` in a window of `columns` × `rows`.
struct Case {
    source: String,
    window: (u16, u16),
    caps: Capabilities,
    settings: PagerSettings,
    theme: Theme,
    /// The reading mode the document is shown in, and the one `M` turns on.
    reading: Option<Reading>,
    other: Option<Reading>,
    keys: Vec<Vec<u8>>,
}

impl Case {
    fn new(source: &str, window: (u16, u16), keys: &[&[u8]]) -> Self {
        Case {
            source: source.to_owned(),
            window,
            caps: screen_caps(window.0),
            settings: PagerSettings::new(SearchCase::Smart),
            theme: Theme::default(),
            reading: None,
            other: None,
            keys: keys.iter().map(|keys| keys.to_vec()).collect(),
        }
    }

    /// What the loop shows, by the screen of each frame.
    fn on_the_loop(&self) -> Vec<Seen> {
        let document = crate::typeset::parse::parse(&self.source);
        let keys: Vec<&[u8]> = self.keys.iter().map(Vec::as_slice).collect();
        let mut terminal = Fake::new(self.window.0, self.window.1, &keys);
        let mut inputs = Inputs {
            reading: self.reading.clone(),
            theme: self.theme.clone(),
            ..Inputs::new(self.caps.clone())
        };
        let options = Options {
            pager: self.settings,
            reading: self.other.clone(),
            ..Options::new(SearchCase::Smart)
        };
        run_document(&document, &mut inputs, options, &mut terminal);
        terminal.seen().to_vec()
    }

    /// The harness set up for the case.
    fn harness(&self) -> Harness {
        let mut harness = Harness::new(&self.source, self.window)
            .caps(self.caps.clone())
            .theme(self.theme.clone())
            .settings(self.settings);
        if let Some(reading) = &self.reading {
            harness = harness.reading(reading.clone());
        }
        if let Some(reading) = &self.other {
            harness = harness.reading_on_m(reading.clone());
        }
        harness
    }

    /// What the harness shows.
    fn on_the_harness(&self) -> Vec<Seen> {
        let mut harness = self.harness();
        for keys in &self.keys {
            harness.keys(keys);
        }
        harness.seen().to_vec()
    }

    /// Asserts the two show the same, frame by frame.
    fn agree(&self) {
        let (on_the_loop, on_the_harness) = (self.on_the_loop(), self.on_the_harness());
        assert!(on_the_loop.len() > 1, "a case with more than a frame");
        assert_eq!(
            on_the_loop.len(),
            on_the_harness.len(),
            "frames: the loop {:?}, the harness {:?}",
            on_the_loop.iter().map(Seen::text).collect::<Vec<_>>(),
            on_the_harness.iter().map(Seen::text).collect::<Vec<_>>()
        );
        for (frame, (one, other)) in on_the_loop.iter().zip(&on_the_harness).enumerate() {
            assert_eq!(
                one,
                other,
                "frame {frame}: the loop\n{}\nthe harness\n{}",
                one.text(),
                other.text()
            );
        }
    }
}

#[test]
fn a_document_with_a_bar_scrolls_and_selects_alike() {
    on_both(|| {
        let keys: &[&[u8]] = &[b"j", b"\t", b"j", b"\r", b"k", b"q"];
        let mut case = Case::new(SOURCE, (120, 12), keys);
        case.settings.sidebar = Visibility::Auto;
        case.agree();
    });
}

#[test]
fn a_resize_that_closes_the_bar_is_found_alike() {
    on_both(|| {
        let source = format!("# Top\n\n## Sub\n\n{}\n", long_paragraph(19));
        let case = Case::new(&source, (120, 12), &[b"", b"j", b"q"]);
        let on_the_loop = {
            let document = crate::typeset::parse::parse(&case.source);
            let mut terminal = Fake::new(120, 12, &[b"", b"j", b"q"]);
            terminal.sizes.extend([window(120, 12), window(100, 12)]);
            let mut inputs = Inputs::new(case.caps.clone());
            run_document(
                &document,
                &mut inputs,
                Options::new(SearchCase::Smart),
                &mut terminal,
            );
            terminal.seen().to_vec()
        };
        let mut harness = Harness::new(&source, (120, 12)).caps(case.caps.clone());
        harness.keys(b"");
        harness.resize(100, 12);
        harness.keys(b"j");
        harness.keys(b"q");
        assert_eq!(on_the_loop.len(), harness.seen().len());
        assert_eq!(on_the_loop, harness.seen());
    });
}

#[test]
fn a_long_code_block_is_laid_out_and_coloured_alike() {
    let source = format!("Before.\n\n```rust\n{}```\n\nAfter.\n", rust(3000));
    // Empty reads let the colouring work in the background, and the keys that
    // come first are taken before it.
    let keys: &[&[u8]] = &[b"", b"", b"G", b"", b"", b"gg", b"jjjjj", b"", b"q"];
    Case::new(&source, (60, 12), keys).agree();
}

#[test]
fn a_band_selected_and_scrolled_is_shown_again_alike() {
    let long = "a".repeat(200);
    let source = format!("```\n{long}\n```\n\n```\n{long}\n```\n");
    let mut case = Case::new(
        &source,
        (80, 10),
        &[b"\x1b[<0;10;6M", b"\x1b[<67;10;6M", b"\x1b[C", b"q"],
    );
    case.caps = Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(80)
    };
    case.reading = Some(Reading {
        wide: Wide::Scroll,
        ..reading()
    });
    case.agree();
    // A band selected or scrolled ends the layout and makes it again with
    // the same lines.
    let mut harness = case.harness();
    for keys in &case.keys {
        harness.keys(keys);
    }
    assert!(harness.effects().contains(&"relayout"));
    // `Seen` does not show a band's offset or selection, so the state says
    // that the click selected a band and the wheel and the key scrolled it.
    let bands = &harness.state().document().bands;
    let (scrolled, selected) = bands.scrolled_and_selected();
    assert!(selected, "a band is selected");
    assert!(!scrolled.is_empty(), "a band is scrolled");
}

#[test]
fn m_turns_reading_mode_on_and_off_alike() {
    let mut case = Case::new(
        &numbers_source(40),
        (80, 10),
        &[b"jjjjj", b"M", b"j", b"M", b"q"],
    );
    case.caps = Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(80)
    };
    case.other = Some(reading());
    case.agree();
    let screens = case.on_the_harness();
    assert!(screens.iter().any(shows_page), "a frame in reading mode");
}

#[test]
fn a_reading_layout_that_is_not_whole_is_scrolled_and_toggled_alike() {
    // Pages: the first frame lays only the first, and `G`, a page down at
    // the frontier and `M` each go past what is laid out.
    let source: String = (1..=2500)
        .map(|n| format!("Paragraph {n} of a long document, with words to wrap.\n\n"))
        .collect();
    let mut case = Case::new(
        &source,
        (80, 24),
        &[b"j", b"\x06", b"G", b"gg", b"\x06", b"M", b"G", b"M", b"q"],
    );
    case.caps = Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(80)
    };
    case.reading = Some(reading());
    case.other = Some(reading());
    assert!(
        !case.harness().laid().is_whole(),
        "the first frame leaves pages to lay"
    );
    case.agree();
    let screens = case.on_the_harness();
    assert!(screens.iter().any(shows_page), "a frame in reading mode");
    assert!(
        screens.iter().any(|seen| seen.text().contains("100%")),
        "a frame at the end"
    );
}

#[test]
fn a_reading_layout_that_is_not_whole_is_resized_and_read_again_alike() {
    let paragraphs = |first: &str| -> String {
        (1..=2500)
            .map(|n| match n {
                1 => format!("{first} of a long document, with words to wrap.\n\n"),
                n => format!("Paragraph {n} of a long document, with words to wrap.\n\n"),
            })
            .collect()
    };
    let (before, after) = (paragraphs("Paragraph 1"), paragraphs("Edited"));
    let caps = Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(80)
    };
    // `G` goes past the lines laid out, the window gets narrower, and `r`
    // reads the document again, which is laid out from its first page.
    let on_the_loop = {
        let mut then = Then::new([Reloaded::Document(crate::typeset::parse::parse(&after))]);
        let document = crate::typeset::parse::parse(&before);
        let keys: &[&[u8]] = &[b"G", b"", b"r", b"", b"", b"q"];
        let mut terminal = Fake::new(80, 24, keys);
        terminal.sizes.extend([window(80, 24), window(60, 24)]);
        let mut inputs = Inputs {
            reading: Some(reading()),
            ..Inputs::new(caps.clone())
        };
        let options = Options {
            files: Some(&mut then),
            ..Options::new(SearchCase::Smart)
        };
        run_document(&document, &mut inputs, options, &mut terminal);
        terminal.seen().to_vec()
    };
    let mut harness = Harness::new(&before, (80, 24))
        .caps(caps)
        .reading(reading())
        .reloadable();
    harness.edit(&after);
    harness.keys(b"G");
    harness.resize(60, 24);
    for keys in [&b""[..], b"r", b"", b"", b"q"] {
        harness.keys(keys);
    }
    let on_the_harness = harness.seen().to_vec();
    assert_eq!(
        on_the_loop.len(),
        on_the_harness.len(),
        "frames: the loop {:?}, the harness {:?}",
        on_the_loop.iter().map(Seen::text).collect::<Vec<_>>(),
        on_the_harness.iter().map(Seen::text).collect::<Vec<_>>()
    );
    for (frame, (one, other)) in on_the_loop.iter().zip(&on_the_harness).enumerate() {
        assert_eq!(
            one,
            other,
            "frame {frame}: the loop\n{}\nthe harness\n{}",
            one.text(),
            other.text()
        );
    }
    assert!(on_the_harness.len() >= 5, "a frame for each step");
    assert!(
        on_the_harness.iter().all(shows_page),
        "pages of reading mode"
    );
    assert_ne!(on_the_harness[0], on_the_harness[3], "the document moved");
}

/// The source of `count` paragraphs, `Line 1` and on.
fn numbers_source(count: usize) -> String {
    (1..=count).map(|n| format!("Line {n}\n\n")).collect()
}

#[test]
fn the_background_is_set_alike() {
    on_both(|| {
        let mut case = Case::new(&numbers_source(12), (80, 8), &[b"B", b"j", b"B", b"q"]);
        case.theme.background = Some(Color::Rgb(30, 30, 46));
        case.agree();
    });
}

/// The screens of the loop for `source` shown in a window of 60 × 6 with
/// `then` to read the document again or open files, when the reader gives
/// `keys`, and the screens of the harness for the same, set up by `set_up`.
fn same_with_files(
    source: &str,
    keys: &[&[u8]],
    then: &mut Then,
    set_up: impl FnOnce(Harness) -> Harness,
) -> Vec<Seen> {
    let document = crate::typeset::parse::parse(source);
    let mut terminal = Fake::new(60, 6, keys);
    let mut inputs = Inputs::new(Capabilities {
        hyperlinks: true,
        ..Capabilities::ansi(60)
    });
    let options = Options {
        files: Some(then),
        ..Options::new(SearchCase::Smart)
    };
    run_document(&document, &mut inputs, options, &mut terminal);
    let on_the_loop = terminal.seen().to_vec();
    let caps = Capabilities {
        hyperlinks: true,
        ..Capabilities::ansi(60)
    };
    let mut harness = set_up(Harness::new(source, (60, 6)).caps(caps));
    for keys in keys {
        harness.keys(keys);
    }
    let on_the_harness = harness.seen().to_vec();
    assert!(on_the_loop.len() > 1, "a case with more than a frame");
    assert_eq!(on_the_loop.len(), on_the_harness.len(), "the frames");
    for (frame, (one, other)) in on_the_loop.iter().zip(&on_the_harness).enumerate() {
        assert_eq!(
            one,
            other,
            "frame {frame}: the loop\n{}\nthe harness\n{}",
            one.text(),
            other.text()
        );
    }
    on_the_harness
}

#[test]
fn a_reload_shows_the_new_document_and_fades_its_note_alike() {
    let (before, after) = (numbers_source(10), "Row 1\n\nRow 2\n\nRow 3\n");
    let mut then = Then::new([Reloaded::Document(crate::typeset::parse::parse(after))]);
    let keys: &[&[u8]] = &[b"j", b"r", b"", b"", b"", b"q"];
    let screens = same_with_files(&before, keys, &mut then, |harness| {
        let mut harness = harness.reloadable();
        harness.edit(after);
        harness
    });
    assert!(screens[0].text().contains("Line 1"));
    let last = screens.last().unwrap().text();
    assert!(last.contains("Row 3") && !last.contains("Line"), "{last}");
}

#[test]
fn a_link_to_a_file_opens_a_view_and_backspace_goes_back_alike() {
    let base = "[go](docs/other.md)\n\nRow 1\n\nRow 2\n\nRow 3\n";
    let other = "# Other\n\nRow a\n\nRow b\n";
    let mut then = Then::new([]).opening([Reloaded::Document(crate::typeset::parse::parse(other))]);
    let keys: &[&[u8]] = &[b"\t", b"\r", b"", b"j", b"\x7f", b"", b"q"];
    let screens = same_with_files(base, keys, &mut then, |harness| {
        harness.with_file("docs/other.md", other)
    });
    let opened = screens
        .iter()
        .position(|seen| seen.text().contains("Row a"));
    assert!(opened.is_some(), "the opened file shows");
    let last = screens.last().unwrap().text();
    assert!(last.contains("go") && !last.contains("Row a"), "{last}");
}

#[test]
fn r_in_a_view_opened_from_a_link_reads_that_file_again_alike() {
    let base = "[go](docs/other.md)\n\nRow 1\n\nRow 2\n\nRow 3\n";
    let other = "# Other\n\nRow a\n\nRow b\n";
    let document = || Reloaded::Document(crate::typeset::parse::parse(other));
    let mut then = Then::new([document()]).opening([document()]);
    // The base has no file of its own to read again; the opened view has.
    let keys: &[&[u8]] = &[b"\t", b"\r", b"r", b"", b"", b"", b"q"];
    let screens = same_with_files(base, keys, &mut then, |harness| {
        harness.with_file("docs/other.md", other)
    });
    let last = screens.last().unwrap().text();
    assert!(last.contains("Row a") && !last.contains("Row 1"), "{last}");
}

#[test]
fn the_help_panel_opens_and_closes_alike() {
    let keys: &[&[u8]] = &[b"?", b"j", b"?", b"q"];
    Case::new(&numbers_source(30), (60, 8), keys).agree();
}

/// The help panel in a window of 60 × 24: its frame is from column 5 to 56,
/// and its bar is in column 55.
fn help_case(keys: &[&[u8]]) -> Case {
    Case::new(&numbers_source(30), (60, 24), keys)
}

/// Asserts the case agrees, and that the help it ends on is not where it
/// opened: the input did something.
fn agree_and_move(case: &Case) {
    case.agree();
    let seen = case.on_the_harness();
    assert_ne!(
        seen.last().unwrap().text(),
        seen[1].text(),
        "{:?}",
        case.keys
    );
}

#[test]
fn the_wheel_scrolls_the_help_down_and_up_alike() {
    let (down, up): (&[u8], &[u8]) = (b"\x1b[<65;10;10M", b"\x1b[<64;10;10M");
    agree_and_move(&help_case(&[b"?", down, down, up]));
}

#[test]
fn a_wheel_outside_the_help_is_alike() {
    let outside: &[u8] = b"\x1b[<65;2;10M";
    agree_and_move(&help_case(&[b"?", outside]));
}

#[test]
fn a_click_on_the_help_bar_is_alike() {
    let track: &[u8] = b"\x1b[<0;55;20M\x1b[<0;55;20m";
    let press: &[u8] = b"\x1b[<0;55;2M";
    let (drag, release): (&[u8], &[u8]) = (b"\x1b[<32;55;12M", b"\x1b[<0;55;12m");
    agree_and_move(&help_case(&[b"?", track]));
    agree_and_move(&help_case(&[b"?", press, drag, release]));
}

#[test]
fn escape_closes_the_help_alike() {
    // A lone Escape waits for an empty read, as `commands.rs` has it.
    let screens = help_case(&[b"?", b"\x1b", b""]);
    screens.agree();
    let on_the_harness = screens.on_the_harness();
    assert!(
        on_the_harness
            .iter()
            .any(|seen| seen.text().contains(" Help "))
    );
    assert!(!on_the_harness.last().unwrap().text().contains(" Help "));
}

#[test]
fn a_preview_of_the_bar_moves_the_document_and_enter_and_backspace_alike() {
    let source: String = (1..=30).map(|n| format!("# H{n:02}\n\nline\n\n")).collect();
    let mut case = Case::new(&source, (120, 12), &[b"t", b"jjj", b"\r", b"\x7f", b"q"]);
    case.settings.sidebar = Visibility::Auto;
    case.settings.toc_preview = true;
    case.agree();
}

#[test]
fn a_list_longer_than_the_rows_has_its_thumb_alike_without_colours() {
    let mut case = Case::new(&many(30), (120, 12), &[b"G", b"q"]);
    case.settings.sidebar = Visibility::Auto;
    case.caps = Capabilities::plain(120);
    case.agree();
}

#[test]
fn the_bar_with_the_focus_is_drawn_in_colours_alike() {
    let source = "# Notes\n\nIntro text.\n\n## Setup\n\nSetup text.\n\n### Details\n\nMore.\n\n## Usage\n\nUsage text.\n";
    let mut case = Case::new(source, (120, 12), &[b"t", b"j", b"q"]);
    case.settings.sidebar = Visibility::Auto;
    case.agree();
}

#[test]
fn a_resize_that_changes_the_rows_of_the_bar_is_found_alike() {
    let source: String = (0..30).map(|n| format!("# H{n:02}\n\nline\n\n")).collect();
    let mut keys: Vec<&[u8]> = vec![&b"j"[..]; 12];
    keys.push(b"q");
    let settings = PagerSettings {
        sidebar: Visibility::Auto,
        ..PagerSettings::new(SearchCase::Smart)
    };
    let document = crate::typeset::parse::parse(&source);
    let mut terminal = Fake::new(120, 12, &keys);
    // The window is 8 rows when the 12th `j` is read.
    terminal.sizes = (0..11)
        .map(|_| window(120, 12))
        .chain([window(120, 8)])
        .collect();
    let mut inputs = Inputs::new(screen_caps(120));
    let options = Options {
        pager: settings,
        ..Options::new(SearchCase::Smart)
    };
    run_document(&document, &mut inputs, options, &mut terminal);
    let mut harness = Harness::new(&source, (120, 12))
        .caps(screen_caps(120))
        .settings(settings);
    for keys in &keys[..11] {
        harness.keys(keys);
    }
    harness.resize(120, 8);
    harness.keys(b"j");
    harness.keys(b"q");
    assert!(terminal.seen().len() > 1, "a case with more than a frame");
    let rows = |seen: &Seen| seen.rows.len();
    assert_eq!(
        rows(terminal.seen().last().unwrap()),
        8,
        "the loop is resized"
    );
    assert_eq!(
        rows(harness.seen().last().unwrap()),
        8,
        "the harness is resized"
    );
    assert_eq!(terminal.seen(), harness.seen());
}

#[test]
fn the_wheel_over_the_bar_and_a_drag_of_its_border_are_alike() {
    use super::sidebar::{wheel_down, wheel_up};
    use super::sidebar_mouse::{drag, press, release};
    let source: String = (0..30).map(|n| format!("# H{n:02}\n\nline\n\n")).collect();
    let mut case = Case::new(
        &source,
        (120, 12),
        &[
            &wheel_down(5, 3),
            &wheel_up(5, 3),
            &press(30, 3),
            &drag(45, 3),
            &release(45, 3),
            b"q",
        ],
    );
    case.settings.sidebar = Visibility::Auto;
    case.agree();
}
