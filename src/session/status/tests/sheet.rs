//! The status line's situations on one sheet: each named state drawn at
//! several widths, as a snapshot in the notation of styles, and by hand in
//! colour.

use super::*;
use std::io::Write;
use std::time::Duration;

use crate::present::adapter::Sending;
use crate::present::encoder::Encoder;
use crate::present::output::{Page, Writer};
use crate::session::fade::Fade;
use crate::typeset::color::{Color, Rgb};
use crate::typeset::images::Images;
use crate::typeset::notation::describe;
use crate::typeset::theme::Theme;

/// The widths of the sheet's lines, the widest first.
const WIDTHS: [usize; 7] = [140, 110, 80, 60, 45, 30, 15];

/// A kitty terminal on a dark page, with palette greys as the contents
/// bar's looks use.
fn caps() -> Capabilities {
    let mut caps = Capabilities::kitty(140);
    caps.background = Some(Color::Rgb(0x1e, 0x1e, 0x2e));
    caps.foreground = Some(Color::Rgb(0xcd, 0xd6, 0xf4));
    caps.palette[3] = Some(Color::Rgb(0xf9, 0xe2, 0xaf));
    caps.palette[8] = Some(Color::Rgb(0x58, 0x5b, 0x70));
    caps
}

/// The spans of a line as text notation: each run of one style as
/// `‹fg on bg marks›text`.
fn notation(spans: &[Span]) -> String {
    let mut out = String::new();
    let mut last: Option<String> = None;
    for span in spans {
        let now = describe(&span.style);
        if last.as_ref() != Some(&now) {
            out.push_str(&format!("‹{now}›"));
            last = Some(now);
        }
        out.push_str(&span.text);
    }
    out
}

/// Every situation of the sheet, in order, with the line it draws `width`
/// cells wide in `styles`. `rgb` is the page's colours, for the fades.
///
/// This is the one place where the situations' inputs are written: a change
/// of what the status line takes changes the calls here and nothing else.
/// The selected pieces are built as the frame builds them: a link in the
/// link style, a picture in its frame's colour over the bar's.
#[expect(clippy::too_many_lines, reason = "one entry per situation, as a list")]
fn situations(width: usize, styles: &Styles, rgb: Option<&Rgb>) -> Vec<(&'static str, Vec<Span>)> {
    let fade = |millis| Fade {
        elapsed: Duration::from_millis(millis),
        rgb,
    };
    // A fade on a terminal whose page colours are not known.
    let unknown = |millis| Fade {
        elapsed: Duration::from_millis(millis),
        rgb: None,
    };
    let line = |name: &str, place, tags: Tags, found: Option<Found>| {
        spans(name, place, at(42), tags, found, width, styles)
    };
    let selected = |selected: Selected| Tags {
        selected: Some(selected),
        ..Tags::default()
    };
    let picture = |name: &str| Selected {
        name: name.to_owned(),
        style: Style {
            fg: Some(Color::Palette(5)),
            ..styles.bar.clone()
        },
        url: false,
    };
    let link_to = |name: &str, url: bool| Selected {
        name: name.to_owned(),
        style: styles.link.clone(),
        url,
    };
    let flashed = |millis| Some(styles.number(fade(millis)));
    let told = |fading: Option<Style>| {
        Some(Found::Told {
            message: "reloaded",
            fading,
        })
    };
    let warning = |flash: Option<Style>| Tags {
        warnings: Some(Warned { count: 12, flash }),
        ..Tags::default()
    };
    let found_at = |current, more, flash| {
        Some(Found::At {
            term: "needle",
            current,
            total: 12,
            more,
            flash,
        })
    };
    let playing = |state, elapsed, total| with_pill(pill(state, elapsed, total));
    let searching = || {
        Some(Found::Searching {
            read: 120,
            pages: 1000,
        })
    };
    vec![
        (
            "reading",
            line("notes.md", None, reading(Follow::Off, true), None),
        ),
        (
            "search",
            line("notes.md", None, Tags::default(), search_for_needle()),
        ),
        (
            "search, flash",
            line(
                "notes.md",
                None,
                Tags::default(),
                found_at(Some(3), false, flashed(300)),
            ),
        ),
        (
            "search, no current match",
            line(
                "notes.md",
                None,
                Tags::default(),
                found_at(None, false, None),
            ),
        ),
        (
            "search, more pages",
            line(
                "notes.md",
                None,
                Tags::default(),
                found_at(Some(3), true, None),
            ),
        ),
        (
            "no match",
            line(
                "notes.md",
                None,
                Tags::default(),
                Some(Found::Nowhere("needle")),
            ),
        ),
        (
            "searching a PDF",
            line("paper.pdf", None, Tags::default(), searching()),
        ),
        (
            "searching a PDF, page position",
            spans(
                "paper.pdf",
                None,
                Position {
                    percent: 42,
                    page: Some((3, 12)),
                },
                Tags::default(),
                searching(),
                width,
                styles,
            ),
        ),
        (
            "searching, no pages read",
            line(
                "paper.pdf",
                None,
                Tags::default(),
                Some(Found::Searching { read: 0, pages: 0 }),
            ),
        ),
        (
            "message",
            line(
                "notes.md",
                None,
                Tags::default(),
                told(styles.fading(fade(1500))),
            ),
        ),
        (
            "message, no page colours",
            line(
                "notes.md",
                None,
                Tags::default(),
                told(styles.fading(unknown(1500))),
            ),
        ),
        (
            "message, not fading",
            line("notes.md", None, Tags::default(), told(None)),
        ),
        ("warnings", line("notes.md", None, warning(None), None)),
        (
            "warnings, flash",
            line("notes.md", None, warning(flashed(300)), None),
        ),
        (
            "warnings, flash without page colours",
            line(
                "notes.md",
                None,
                warning(Some(styles.number(unknown(300)))),
                None,
            ),
        ),
        (
            "warnings, flash over without page colours",
            line(
                "notes.md",
                None,
                warning(Some(styles.number(unknown(600)))),
                None,
            ),
        ),
        (
            "playing",
            line("notes.md", None, playing(State::Playing, 3, 8), None),
        ),
        (
            "playing, times over a minute",
            line("notes.md", None, playing(State::Playing, 75, 200), None),
        ),
        (
            "stopped",
            line("notes.md", None, playing(State::Stopped, 0, 8), None),
        ),
        (
            "waiting",
            line("notes.md", None, playing(State::Waiting(2), 1, 8), None),
        ),
        (
            "ended",
            line("notes.md", None, playing(State::Ended, 8, 8), None),
        ),
        (
            "several files",
            line("notes.md", Some((2, 3)), Tags::default(), None),
        ),
        (
            "link",
            line(
                "notes.md",
                None,
                selected(link_to("https://example.com/notes/a-long-address", true)),
                None,
            ),
        ),
        (
            "link with a title",
            line(
                "notes.md",
                None,
                selected(link_to(
                    "a link with a long title that is cut at its end",
                    false,
                )),
                None,
            ),
        ),
        (
            "picture",
            line("notes.md", None, selected(picture("other")), None),
        ),
        (
            "picture with a long name",
            line(
                "notes.md",
                None,
                selected(picture("an animation with a long alt text")),
                None,
            ),
        ),
        (
            "path of views",
            line("third.md", None, trailed(&["start.md", "other.md"]), None),
        ),
        (
            "path of views, selected link",
            line(
                "third.md",
                None,
                Tags {
                    selected: Some(link_to("https://example.com/notes/a-long-address", true)),
                    ..trailed(&["start.md", "other.md"])
                },
                None,
            ),
        ),
        (
            "playing, selected picture and search",
            line(
                "notes.md",
                None,
                Tags {
                    selected: Some(picture("other")),
                    ..with_pill(pill(State::Playing, 3, 8))
                },
                search_for_needle(),
            ),
        ),
        (
            "following",
            line("notes.md", None, Tags::from(Follow::On), None),
        ),
        (
            "auto following",
            line("notes.md", None, Tags::from(Follow::Auto), None),
        ),
        (
            "a long name with wide characters",
            line(
                "ファイルの名前がとても長いノート.md",
                None,
                Tags::default(),
                None,
            ),
        ),
        ("contents bar", contents(at(42), None, width, styles)),
        (
            "contents bar, message fading",
            contents(at(42), told(styles.fading(fade(1500))), width, styles),
        ),
        (
            "contents bar, search flash",
            contents(
                at(42),
                found_at(Some(3), false, flashed(300)),
                width,
                styles,
            ),
        ),
        ("search prompt", prompt('/', "Setup", width, styles)),
        ("command prompt", prompt(':', "next", width, styles)),
    ]
}

/// The cells a line takes.
fn text_width(spans: &[Span]) -> usize {
    crate::typeset::wrap::width(spans)
}

/// The sheet as text: for each width, each situation's name and its line in
/// the notation of [`notation`].
fn sheet_text() -> String {
    let caps = caps();
    let theme = Theme::default();
    let styles = Styles::new(&theme, &caps);
    let rgb = Rgb::new(&theme, &caps);
    let mut out = String::new();
    for width in WIDTHS {
        out.push_str(&format!("width {width}\n"));
        for (name, spans) in situations(width, &styles, rgb.as_ref()) {
            assert_eq!(text_width(&spans), width, "{name}");
            out.push_str(&format!("{name}\n  {}\n", notation(&spans)));
        }
    }
    out
}

#[test]
fn the_situations_of_the_status_line_at_every_width() {
    insta::assert_snapshot!(sheet_text());
}

/// Prints the sheet with the colours the pager writes the status line with,
/// for a look by hand. Run it with `cargo nextest run status_sheet__manual
/// --run-ignored all --no-capture`.
#[test]
#[ignore = "prints the sheet in colour, run by hand with --no-capture"]
fn status_sheet__manual() {
    let caps = caps();
    let theme = Theme::default();
    let styles = Styles::new(&theme, &caps);
    let rgb = Rgb::new(&theme, &caps);
    let images = Images::default();
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let writer = Writer::new(&images, &caps, Page::of(&theme), &mut encoder);
    let mut out = Vec::new();
    for width in WIDTHS {
        out.extend_from_slice(format!("width {width}\n").as_bytes());
        for (name, spans) in situations(width, &styles, rgb.as_ref()) {
            out.extend_from_slice(format!("{name}\n").as_bytes());
            writer.bar(&spans, &mut out).unwrap();
            out.extend_from_slice(b"\n");
        }
    }
    std::io::stdout().write_all(&out).unwrap();
}
