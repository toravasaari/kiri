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
#[expect(clippy::too_many_lines, reason = "one entry per situation, as a list")]
fn situations(width: usize, styles: &Styles, rgb: Option<&Rgb>) -> Vec<(&'static str, Vec<Span>)> {
    let fade = |millis| Fade {
        elapsed: Duration::from_millis(millis),
        rgb,
    };
    let line = |name: &str, place, tags: Tags, found: Option<Found>| {
        spans(name, place, at(42), tags, found, width, styles)
    };
    let warned_flash = Tags {
        warnings: Some(Warned {
            count: 12,
            flash: Some(styles.number(fade(0))),
        }),
        ..Tags::default()
    };
    let told = Found::Told {
        message: "reloaded",
        fading: styles.fading(fade(1500)),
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
            line(
                "paper.pdf",
                None,
                Tags::default(),
                Some(Found::Searching {
                    read: 120,
                    pages: 1000,
                }),
            ),
        ),
        (
            "message",
            line("notes.md", None, Tags::default(), Some(told)),
        ),
        ("warnings", line("notes.md", None, warned_flash, None)),
        (
            "playing",
            line(
                "notes.md",
                None,
                with_pill(pill(State::Playing, 3, 8)),
                None,
            ),
        ),
        (
            "ended",
            line("notes.md", None, with_pill(pill(State::Ended, 8, 8)), None),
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
                Tags {
                    selected: Some(link("https://example.com/notes/a-long-address")),
                    ..Tags::default()
                },
                None,
            ),
        ),
        (
            "picture",
            line(
                "notes.md",
                None,
                Tags {
                    selected: Some(chosen("other")),
                    ..Tags::default()
                },
                None,
            ),
        ),
        (
            "path of views",
            line("third.md", None, trailed(&["start.md", "other.md"]), None),
        ),
        (
            "following",
            line("notes.md", None, Tags::from(Follow::On), None),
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
