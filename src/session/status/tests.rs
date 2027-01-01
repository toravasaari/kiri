use crate::session::status::*;
use std::time::Duration;

use crate::typeset::images::marks::State;
use crate::typeset::style::text;
use crate::typeset::theme::{BarColor, Paper, StatusLineTheme};
use crate::typeset::wrap::width;

fn at(percent: u8) -> Position {
    Position {
        percent,
        page: None,
    }
}

fn styles() -> Styles {
    Styles {
        bar: Style::fg(Some(Color::Palette(1))),
        badge: Style::fg(Some(Color::Palette(2))),
        inverse: Style::fg(Some(Color::Palette(3))),
        link: Style::fg(Some(Color::Palette(4))),
    }
}

/// `spans_named` with the parts of the line's content one by one.
fn spans_named<'a>(
    name: &'a str,
    place: Option<(usize, usize)>,
    position: Position,
    tags: Tags<'a>,
    found: Option<Found<'a>>,
    width: usize,
    styles: &Styles,
) -> (Vec<Span>, Vec<path::Named>) {
    let content = Content {
        name,
        place,
        position,
        found,
        tags,
    };
    super::spans_named(content, width, styles)
}

/// A fade `millis` in, where the page's colours are not known: a flash
/// shows its number in the styles' `inverse` for `FLASH` and then in the
/// bar's style, and a message does not fade.
fn unknown_fade(millis: u64) -> Fade<'static> {
    Fade {
        elapsed: Duration::from_millis(millis),
        rgb: None,
    }
}

#[test]
fn shows_the_badge_the_name_the_position_and_the_keys() {
    let spans = spans("notes.md", None, at(42), Follow::Off, None, 60, &styles());
    assert_eq!(
        text(&spans),
        " kiri  notes.md                       42%   ? help   q quit "
    );
    assert_eq!(width(&spans), 60);
    assert_eq!(spans[0].style, styles().badge);
    assert!(
        spans[1..]
            .iter()
            .all(|span| span.style.fg == styles().bar.fg)
    );
}

#[test]
fn the_badge_stays_at_the_end() {
    let spans = spans("notes.md", None, at(100), Follow::Off, None, 60, &styles());
    assert!(text(&spans).starts_with(" kiri  notes.md "), "{spans:?}");
}

#[test]
fn the_keys_go_first_when_the_window_is_narrow() {
    let spans = spans("notes.md", None, at(42), Follow::Off, None, 30, &styles());
    assert_eq!(text(&spans), " kiri  notes.md           42% ");
}

#[test]
fn following_is_told_after_the_position_with_its_key() {
    let spans = spans("notes.md", None, at(42), Follow::On, None, 60, &styles());
    assert_eq!(
        text(&spans),
        " kiri  notes.md            42%   F follow   ? help   q quit "
    );
    assert_eq!(width(&spans), 60);
    // The key in bold, as the keys for help and quitting are.
    let style = |text: &str| {
        let span = spans.iter().find(|span| span.text == text);
        span.map(|span| span.style.clone())
    };
    assert_eq!(style("F"), style("?"));
    assert!(style("F").is_some_and(|style| style.bold), "{spans:?}");
}

/// `Tags` that follow as `follow` says, with a mark for `count`
/// warnings.
fn warned(follow: Follow, count: usize) -> Tags<'static> {
    Tags {
        follow,
        warnings: Some(Warned { count, flash: None }),
        ..Tags::default()
    }
}

#[test]
fn the_warning_mark_is_told_before_the_position() {
    let spans = spans(
        "notes.md",
        None,
        at(42),
        warned(Follow::Auto, 1),
        None,
        60,
        &styles(),
    );
    assert_eq!(
        text(&spans),
        " kiri  notes.md        \u{26a0} 1   42%   F auto   ? help   q quit "
    );
    assert_eq!(width(&spans), 60);
    assert!(
        spans[1..]
            .iter()
            .all(|span| span.style.fg == styles().bar.fg)
    );
}

#[test]
fn the_warning_mark_comes_after_a_search() {
    let spans = spans(
        "notes.md",
        None,
        at(42),
        warned(Follow::Off, 3),
        AT,
        60,
        &styles(),
    );
    assert_eq!(
        text(&spans),
        " kiri  notes.md    /kiri 3/12   \u{26a0} 3   42%   ? help   q quit "
    );
}

#[test]
fn the_number_of_the_warning_mark_shows_in_the_flash_style() {
    let flash = Style::fg(Some(Color::Palette(5)));
    let tags = Tags {
        warnings: Some(Warned {
            count: 12,
            flash: Some(unknown_fade(0)),
        }),
        ..Tags::default()
    };
    let styles = Styles {
        inverse: flash.clone(),
        ..styles()
    };
    let spans = spans("notes.md", None, at(42), tags, None, 60, &styles);
    let flashed: Vec<_> = spans.iter().filter(|span| span.style == flash).collect();
    assert_eq!(flashed.len(), 1, "{spans:?}");
    assert_eq!(flashed[0].text, "12");
}

#[test]
fn a_narrow_window_leaves_out_the_warning_mark_after_the_following_word() {
    let shown = |width, follow| {
        let spans = spans(
            "notes.md",
            None,
            at(42),
            warned(follow, 1),
            None,
            width,
            &styles(),
        );
        assert_eq!(wrap::width(&spans), width, "{spans:?}");
        text(&spans)
    };
    assert_eq!(
        shown(30, Follow::On),
        " kiri    \u{26a0} 1   42%   F follow "
    );
    assert_eq!(shown(21, Follow::On), " kiri  \u{2026}md \u{26a0} 1   42% ");
    assert_eq!(shown(14, Follow::On), " kiri  \u{2026}d 42% ");
    for width in 0..80 {
        let spans = spans(
            "docs/notes.md",
            None,
            at(42),
            warned(Follow::On, 1),
            AT,
            width,
            &styles(),
        );
        let expected = if width < 11 { width.min(6) } else { width };
        assert_eq!(wrap::width(&spans), expected, "{width}: {spans:?}");
    }
}

#[test]
fn auto_following_is_told_as_auto() {
    let shown = |width| {
        spans(
            "notes.md",
            None,
            at(42),
            Follow::Auto,
            None,
            width,
            &styles(),
        )
    };
    assert_eq!(
        text(&shown(60)),
        " kiri  notes.md              42%   F auto   ? help   q quit "
    );
    assert_eq!(width(&shown(60)), 60);
    assert_eq!(text(&shown(20)), " kiri  42%   F auto ");
}

#[test]
fn a_narrow_window_leaves_out_following_after_the_name_but_before_the_search() {
    let shown = |width, found| {
        text(&spans(
            "notes.md",
            None,
            at(42),
            Follow::On,
            found,
            width,
            &styles(),
        ))
    };
    assert_eq!(shown(30, None), " kiri  …tes.md 42%   F follow ");
    assert_eq!(shown(22, None), " kiri  42%   F follow ");
    assert_eq!(shown(21, None), " kiri  notes.md  42% ");
    assert_eq!(shown(35, AT), " kiri  /kiri 3/12   42%   F follow ");
    assert_eq!(shown(34, AT), " kiri  notes.md  /kiri 3/12   42% ");
    for width in 0..80 {
        let spans = spans(
            "docs/notes.md",
            None,
            at(42),
            Follow::On,
            AT,
            width,
            &styles(),
        );
        let expected = if width < 11 { width.min(6) } else { width };
        assert_eq!(wrap::width(&spans), expected, "{width}: {spans:?}");
    }
}

#[test]
fn a_long_name_loses_its_start() {
    let spans = spans(
        "docs/a/long/way/to/roadmap.md",
        None,
        at(7),
        Follow::Off,
        None,
        26,
        &styles(),
    );
    assert_eq!(text(&spans), " kiri  …/to/roadmap.md 7% ");
    assert_eq!(width(&spans), 26);
}

#[test]
fn several_files_tell_the_file_s_place_after_its_name() {
    let spans = spans(
        "b.md",
        Some((2, 3)),
        at(42),
        Follow::Off,
        None,
        60,
        &styles(),
    );
    assert_eq!(
        text(&spans),
        " kiri  b.md [2/3]                     42%   ? help   q quit "
    );
    assert_eq!(width(&spans), 60);
}

#[test]
fn a_narrow_window_shortens_the_name_before_its_place() {
    let shown = |width| {
        let spans = spans(
            "docs/notes.md",
            Some((2, 3)),
            at(42),
            Follow::Off,
            None,
            width,
            &styles(),
        );
        assert_eq!(wrap::width(&spans), width, "{spans:?}");
        text(&spans)
    };
    assert_eq!(shown(30), " kiri  …cs/notes.md [2/3] 42% ");
    assert_eq!(shown(22), " kiri  ….md [2/3] 42% ");
    assert_eq!(shown(17), " kiri  …2/3] 42% ");
    assert_eq!(shown(15), " kiri  …3] 42% ");
    assert_eq!(shown(13), " kiri    42% ");
}

#[test]
fn a_narrow_window_keeps_the_page_number_of_a_pdf_among_files_and_its_place() {
    let position = Position {
        percent: 42,
        page: Some((7, 10)),
    };
    let shown = |width| {
        let spans = spans(
            "report.pdf",
            Some((2, 3)),
            position,
            Follow::Off,
            None,
            width,
            &styles(),
        );
        text(&spans)
    };
    assert_eq!(shown(30), " kiri  report.pdf [2/3]  7/10 ");
    assert_eq!(shown(22), " kiri  …df [2/3] 7/10 ");
}

#[test]
fn the_line_fills_the_window_and_no_more() {
    for width in 0..80 {
        let spans = spans(
            "docs/notes.md",
            None,
            at(42),
            Follow::Off,
            None,
            width,
            &styles(),
        );
        let expected = if width < 11 { width.min(6) } else { width };
        assert_eq!(wrap::width(&spans), expected, "{width}: {spans:?}");
    }
}

#[test]
fn the_bar_is_mixed_from_the_page_and_grey_when_both_are_known() {
    let mut caps = Capabilities::kitty(80);
    caps.background = Some(Color::Rgb(0, 0, 0));
    caps.palette[8] = Some(Color::Rgb(100, 100, 100));
    let styles = Styles::new(&Theme::default(), &caps);
    assert_eq!(styles.bar.bg, Some(Color::Rgb(50, 50, 50)));
    assert!(!styles.bar.reverse);
    assert!(styles.badge.reverse && styles.badge.bold);
}

#[test]
fn the_bar_shows_where_the_palette_s_grey_is_the_page() {
    // Ghostty's Bright Lights: bright black is the background.
    let page = Color::Rgb(0x19, 0x19, 0x19);
    let mut caps = Capabilities::kitty(80);
    caps.background = Some(page);
    caps.palette[8] = Some(page);
    let bar = Styles::new(&Theme::default(), &caps).bar.bg.expect("a bar");
    assert_ne!(bar, page);
    // A theme of the user's own keeps the palette's grey.
    let theme = Theme {
        built_in: false,
        ..Theme::default()
    };
    assert_eq!(Styles::new(&theme, &caps).bar.bg, Some(page));
}

#[test]
fn colours_from_the_theme_win() {
    let mut theme = Theme::default();
    let red = Some(Color::Palette(1));
    let blue = Some(Color::Palette(4));
    theme.status_line = StatusLineTheme {
        background: BarColor::Color(red),
        foreground: BarColor::Color(blue),
        badge_background: BarColor::Color(blue),
        badge_foreground: BarColor::Color(None),
    };
    let styles = Styles::new(&theme, &Capabilities::kitty(80));
    assert_eq!((styles.bar.fg, styles.bar.bg), (blue, red));
    assert!(!styles.bar.reverse);
    assert_eq!((styles.badge.fg, styles.badge.bg), (None, blue));
    assert!(styles.badge.bold && !styles.badge.reverse);
}

#[test]
fn the_paper_themes_have_grey_status_lines() {
    let grey = |level| Some(Color::Rgb(level, level, level));
    let caps = Capabilities::kitty(80);
    let light = Styles::new(&Theme::paper(Paper::Light), &caps);
    assert_eq!((light.bar.fg, light.bar.bg), (grey(0x1f), grey(0xe0)));
    assert_eq!((light.badge.fg, light.badge.bg), (grey(0xff), grey(0x1f)));
    let dark = Styles::new(&Theme::paper(Paper::Dark), &caps);
    assert_eq!((dark.bar.fg, dark.bar.bg), (grey(0xe0), grey(0x3a)));
    assert_eq!((dark.badge.fg, dark.badge.bg), (grey(0x1e), grey(0xd4)));
}

#[test]
fn without_known_colours_the_bar_is_in_reverse_video() {
    let mut caps = Capabilities::kitty(80);
    caps.background = Some(Color::Rgb(0, 0, 0));
    caps.palette[8] = Some(Color::Rgb(100, 100, 100));
    caps.color = false;
    for caps in [Capabilities::kitty(80), caps] {
        let styles = Styles::new(&Theme::default(), &caps);
        assert!(styles.bar.reverse, "{caps:?}");
        assert_eq!(styles.bar.bg, None);
        assert!(styles.badge.bold && !styles.badge.reverse);
    }
}

#[test]
fn control_characters_in_the_name_take_a_cell_each() {
    let spans = spans(
        "a\nb\x07.md",
        None,
        at(42),
        Follow::Off,
        None,
        40,
        &styles(),
    );
    assert_eq!(width(&spans), 40, "{spans:?}");
    assert!(
        text(&spans).contains(" a\u{fffd}b\u{fffd}.md "),
        "{spans:?}"
    );
}

#[test]
fn wide_characters_in_the_name_take_two_cells() {
    let spans = spans(
        "文書/説明.md",
        None,
        at(42),
        Follow::Off,
        None,
        18,
        &styles(),
    );
    assert_eq!(width(&spans), 18, "{spans:?}");
    assert_eq!(text(&spans), " kiri  …明.md 42% ");
}

const AT: Option<Found> = Some(Found::At {
    term: "kiri",
    current: Some(3),
    total: 12,
    more: false,
    flash: None,
});

#[test]
fn shows_the_search_between_the_name_and_the_position() {
    let spans = spans("notes.md", None, at(42), Follow::Off, AT, 60, &styles());
    assert_eq!(
        text(&spans),
        " kiri  notes.md          /kiri 3/12   42%   ? help   q quit "
    );
    assert_eq!(width(&spans), 60);
    let nowhere = Some(Found::Nowhere("xyz"));
    let spans = super::spans(
        "notes.md",
        None,
        at(42),
        Follow::Off,
        nowhere,
        60,
        &styles(),
    );
    assert_eq!(
        text(&spans),
        " kiri  notes.md      not found: xyz   42%   ? help   q quit "
    );
    assert_eq!(width(&spans), 60);
}

#[test]
fn a_message_too_long_for_the_window_loses_its_end() {
    let message = "No such file or directory (os error 2)";
    let told = Some(Found::Told {
        message,
        fading: None,
    });
    let spans = spans("notes.md", None, at(42), Follow::Off, told, 40, &styles());
    assert_eq!(text(&spans), " kiri  No such file or directory…   42% ");
    assert_eq!(width(&spans), 40);
}

#[test]
fn a_selected_link_is_told_after_the_name_and_loses_its_middle_when_it_is_long() {
    let url = "https://example.org/a/very/long/path/to/the/page/with/many/more/parts/than/a/line/has/room/for/page-with-a-long-name.html";
    let tags = Tags {
        selected: Some(link(url)),
        ..Tags::default()
    };
    let spans = spans("notes.md", None, at(42), tags, None, 100, &styles());
    let line = text(&spans);
    // Its start and its end stay: the host and the page.
    assert!(line.contains("https://example.org/"), "{line:?}");
    assert!(line.contains("name.html"), "{line:?}");
    assert!(line.contains('…'), "{line:?}");
    // The name comes before the link, and the link keeps the room.
    assert!(line.find("notes.md") < line.find("https://"), "{line:?}");
    // One that fits is whole.
    let tags = Tags {
        selected: Some(link("https://example.org/")),
        ..Tags::default()
    };
    let line = text(&spans_for(tags, 100));
    assert!(line.contains("notes.md https://example.org/"), "{line:?}");
    assert_eq!(width(&spans_for(Tags::default(), 100)), 100);
}

#[test]
fn a_selected_animation_and_link_are_told_whole_when_the_line_has_room() {
    // 30 cells of alt text: more than the old 16 cells, less than the room.
    let alt = "a long alt text of thirty cell";
    assert_eq!(alt.width(), 30);
    let tags = Tags {
        selected: Some(chosen(alt)),
        ..with_pill(pill(State::Playing, 3, 8))
    };
    let line = text(&spans_for(tags, 95));
    assert!(line.contains(alt), "{line:?}");
    assert!(!line.contains('…'), "{line:?}");
    // The same with no pill.
    let tags = Tags {
        selected: Some(chosen(alt)),
        ..Tags::default()
    };
    let line = text(&spans_for(tags, 95));
    assert!(line.contains(alt), "{line:?}");
    // A link's address of 60 cells, more than the old 40.
    let url = "https://example.org/a/path/of/some/length/to/the/page/x.html";
    assert_eq!(url.width(), 60);
    let tags = Tags {
        selected: Some(link(url)),
        ..with_pill(pill(State::Playing, 3, 8))
    };
    let line = text(&spans_for(tags, 150));
    assert!(line.contains(url), "{line:?}");
    assert!(!line.contains('…'), "{line:?}");
}

/// `alt` cut to `max` cells as the line cuts a name: its start, then `…`.
fn cut_name(alt: &str, max: usize) -> String {
    let start: String = alt.chars().take(max - 1).collect();
    format!("{start}…")
}

#[test]
fn a_selected_piece_is_cut_only_when_the_line_has_no_room_for_it_whole() {
    let alt = "a long alt text of thirty cell";
    // With no pill and no search the cut piece takes all the room after
    // the badge: the badge, a space, the piece, a space.
    for width in 30..=60 {
        let tags = Tags {
            selected: Some(chosen(alt)),
            ..Tags::default()
        };
        let line = text(&spans_for(tags, width));
        let whole = line.contains(alt);
        let cut = format!(" kiri  {} ", cut_name(alt, width - 8));
        assert!(whole || line == cut, "{width}: {line:?}, not {cut:?}");
        // It is whole where it fits with the badge.
        assert_eq!(whole, width >= 38, "{width}: {line:?}");
    }
    // With the pill, which is 23 cells with half its bar and no times at the
    // edge, the cut piece takes all the room that is left; the cut `…` of
    // the pill's own name comes after it.
    for width in [60, 50, 40] {
        let tags = Tags {
            selected: Some(chosen(alt)),
            ..with_pill(pill(State::Playing, 3, 8))
        };
        let spans = spans_for(tags, width);
        let line = text(&spans);
        assert_eq!(self::width(&spans), width, "{width}: {line:?}");
        if !line.contains(alt) {
            let cut = format!(" kiri  {} ", cut_name(alt, width - 6 - 23 - 2));
            assert!(line.starts_with(&cut), "{width}: {line:?}, not {cut:?}");
        }
    }
    // A link is cut in the middle: the host and the page stay.
    let url = "https://example.org/a/path/of/some/length/to/the/page/x.html";
    let tags = Tags {
        selected: Some(link(url)),
        ..Tags::default()
    };
    let line = text(&spans_for(tags, 50));
    assert!(
        line.contains("https://") && line.contains("x.html"),
        "{line:?}"
    );
    assert!(line.contains('…') && !line.contains(url), "{line:?}");
}

#[test]
fn a_long_selected_piece_is_cut_beside_a_search_to_the_exact_width() {
    let alt = "a much longer alt text that goes on and on for quite a while, past any window we test here, so it is cut";
    let url = "https://example.org/a/very/long/path/to/the/page/with/many/more/parts/than/a/line/has/room/for/page-with-a-long-name.html";
    for (what, piece, start) in [
        ("an animation", chosen(alt), "a m"),
        ("a link", link(url), "htt"),
    ] {
        for pilled in [false, true] {
            // Up to where the piece fits whole: the alt text is the shorter.
            for width in 60..=100 {
                let tags = Tags {
                    selected: Some(piece.clone()),
                    ..if pilled {
                        with_pill(pill(State::Playing, 3, 8))
                    } else {
                        Tags::default()
                    }
                };
                let spans = spans(
                    "notes.md",
                    None,
                    at(42),
                    tags,
                    search_for_needle(),
                    width,
                    &styles(),
                );
                let line = text(&spans);
                let at = format!("{what}, pill {pilled}, {width}: {line:?}");
                assert_eq!(self::width(&spans), width, "{at}");
                assert!(line.contains(start), "{at}");
                assert!(line.contains('…'), "{at}");
                assert!(line.contains("/needle 3/12"), "{at}");
                assert!(line.contains("42%"), "{at}");
            }
        }
    }
}

#[test]
fn a_flash_shows_the_current_match_number_apart() {
    let flash = Some(Found::At {
        term: "kiri",
        current: Some(1),
        total: 12,
        more: false,
        flash: Some(unknown_fade(0)),
    });
    let spans = spans("notes.md", None, at(42), Follow::Off, flash, 60, &styles());
    assert_eq!(
        text(&spans),
        text(&super::spans(
            "notes.md",
            None,
            at(42),
            Follow::Off,
            AT,
            60,
            &styles()
        ))
        .replace("3/12", "1/12")
    );
    let one = spans.iter().find(|span| span.text == "1").unwrap();
    assert_eq!(one.style, styles().inverse);
    let twelve = spans.iter().find(|span| span.text == "/12").unwrap();
    assert_eq!(twelve.style, styles().bar);
}

#[test]
fn the_match_number_fades_into_the_bar_s_reverse() {
    let mut caps = Capabilities::kitty(80);
    caps.background = Some(Color::Rgb(0, 0, 0));
    caps.palette[8] = Some(Color::Rgb(100, 100, 100));
    let styles = Styles::new(&Theme::default(), &caps);
    assert_eq!(
        styles.inverse,
        Style {
            bold: true,
            reverse: true,
            ..styles.bar.clone()
        }
    );
    // Without colours, bold against the bar's reverse video.
    caps.color = false;
    let styles = Styles::new(&Theme::default(), &caps);
    assert!(styles.inverse.bold && !styles.inverse.reverse);
    assert_eq!((styles.inverse.fg, styles.inverse.bg), (None, None));
}

#[test]
fn a_message_fades_out_into_the_bar_s_background() {
    let mut caps = Capabilities::kitty(80);
    caps.foreground = Some(Color::Rgb(200, 200, 200));
    caps.background = Some(Color::Rgb(0, 0, 0));
    caps.palette[8] = Some(Color::Rgb(100, 100, 100));
    let theme = Theme::default();
    let styles = Styles::new(&theme, &caps);
    let rgb = crate::typeset::color::Rgb::new(&theme, &caps);
    let at = |millis| {
        styles.fading(Fade {
            elapsed: std::time::Duration::from_millis(millis),
            rgb: rgb.as_ref(),
        })
    };
    let colors = |style: Option<Style>| style.map(|style| (style.fg, style.bg));
    let grey = |level| Some(Color::Rgb(level, level, level));
    assert_eq!(colors(at(0)), Some((grey(200), grey(50))));
    assert_eq!(colors(at(1500)), Some((grey(125), grey(50))));
    assert_eq!(colors(at(3000)), Some((grey(50), grey(50))));
    // Without colours known as RGB, it does not fade.
    assert_eq!(styles.fading(unknown_fade(1500)), None);
}

#[test]
fn a_narrow_window_leaves_out_the_keys_then_the_name_then_the_search() {
    let shown = |width| {
        text(&spans(
            "notes.md",
            None,
            at(42),
            Follow::Off,
            AT,
            width,
            &styles(),
        ))
    };
    assert_eq!(shown(40), " kiri  notes.md        /kiri 3/12   42% ");
    assert_eq!(shown(27), " kiri  …d /kiri 3/12   42% ");
    assert_eq!(shown(24), " kiri  /kiri 3/12   42% ");
    assert_eq!(shown(23), " kiri  notes.md    42% ");
    for width in 0..80 {
        let spans = spans(
            "docs/notes.md",
            None,
            at(42),
            Follow::Off,
            AT,
            width,
            &styles(),
        );
        let expected = if width < 11 { width.min(6) } else { width };
        assert_eq!(wrap::width(&spans), expected, "{width}: {spans:?}");
    }
}

#[test]
fn the_prompt_replaces_the_name_and_the_keys() {
    let spans = prompt('/', "kiri", 30, &styles());
    assert_eq!(text(&spans), " kiri  /kiri\u{258f}                 ");
    assert_eq!(width(&spans), 30);
    assert_eq!(spans[0].style, styles().badge);
}

#[test]
fn a_colon_waits_for_a_command_on_the_prompt() {
    let spans = prompt(':', "", 20, &styles());
    assert_eq!(text(&spans), " kiri  :\u{258f}           ");
    assert_eq!(width(&spans), 20);
}

#[test]
fn a_long_term_in_the_prompt_loses_its_start() {
    let spans = prompt('/', "a long search term", 20, &styles());
    assert_eq!(text(&spans), " kiri  /…earch term\u{258f}");
    assert_eq!(width(&spans), 20);
    for width in 0..30 {
        let spans = prompt('/', "kiri", width, &styles());
        let expected = if width < 9 { width.min(6) } else { width };
        assert_eq!(wrap::width(&spans), expected, "{width}: {spans:?}");
    }
}

#[test]
fn a_window_too_narrow_for_more_shows_the_badge() {
    assert_eq!(
        text(&spans(
            "notes.md",
            None,
            at(42),
            Follow::Off,
            None,
            4,
            &styles()
        )),
        " kir"
    );
    assert_eq!(
        text(&spans(
            "notes.md",
            None,
            at(42),
            Follow::Off,
            None,
            0,
            &styles()
        )),
        ""
    );
}

/// `Tags` for a document that follows as `follow` says, in reading mode
/// when `reading` says so.
fn reading(follow: Follow, reading: bool) -> Tags<'static> {
    Tags {
        follow,
        reading,
        ..Tags::default()
    }
}

#[test]
fn reading_mode_is_told_after_the_position_with_its_key() {
    let shown = |tags| text(&spans("notes.md", None, at(42), tags, None, 60, &styles()));
    assert_eq!(
        shown(reading(Follow::Off, true)),
        " kiri  notes.md           42%   M reading   ? help   q quit "
    );
    // Nothing when it is off.
    assert_eq!(
        shown(reading(Follow::Off, false)),
        " kiri  notes.md                       42%   ? help   q quit "
    );
    // After the word for following, which keeps its place; the keys for
    // help and quitting have no room left.
    assert_eq!(
        shown(reading(Follow::On, true)),
        " kiri  notes.md                  42%   F follow   M reading "
    );
    // The key in bold, as the others are.
    let spans = spans(
        "notes.md",
        None,
        at(42),
        reading(Follow::Off, true),
        None,
        60,
        &styles(),
    );
    let bold = |text: &str| {
        spans
            .iter()
            .find(|span| span.text == text)
            .map(|s| s.style.bold)
    };
    assert_eq!(bold("M"), Some(true), "{spans:?}");
}

#[test]
fn a_narrow_window_leaves_out_the_reading_word_with_the_following_word() {
    let shown = |width, tags| {
        let spans = spans("notes.md", None, at(42), tags, None, width, &styles());
        assert_eq!(wrap::width(&spans), width, "{spans:?}");
        text(&spans)
    };
    // Room for the word for following and not for both: both go, as the
    // warning mark and the search go before the keys.
    assert_eq!(
        shown(33, reading(Follow::On, true)),
        " kiri  notes.md              42% "
    );
    assert_eq!(
        shown(34, reading(Follow::On, true)),
        " kiri  42%   F follow   M reading "
    );
    assert_eq!(
        shown(36, reading(Follow::Off, true)),
        " kiri  notes.md     42%   M reading "
    );
    for width in 0..80 {
        let spans = spans(
            "docs/notes.md",
            None,
            at(42),
            reading(Follow::On, true),
            AT,
            width,
            &styles(),
        );
        let expected = if width < 11 { width.min(6) } else { width };
        assert_eq!(wrap::width(&spans), expected, "{width}: {spans:?}");
    }
}

/// A pill for the picture `horse`.
fn pill(state: State, elapsed: u64, total: u64) -> Pill {
    Pill {
        name: "horse".to_owned(),
        state,
        elapsed: Duration::from_secs(elapsed),
        total: Duration::from_secs(total),
    }
}

fn with_pill(pill: Pill) -> Tags<'static> {
    Tags {
        pill: Some(pill),
        ..Tags::default()
    }
}

#[test]
fn the_pill_sits_after_the_position_and_tells_the_picture_a_bar_and_the_times() {
    let tags = with_pill(pill(State::Playing, 3, 8));
    let spans = spans("notes.md", None, at(42), tags, None, 100, &styles());
    let line = text(&spans);
    assert!(line.starts_with(" kiri  notes.md "), "{line:?}");
    let at_pill = line.find("▶ horse").expect(&line);
    assert!(at_pill > line.find("notes.md").unwrap(), "{line:?}");
    assert!(at_pill > line.find("42%").unwrap(), "{line:?}");
    // 3 of 8 seconds: 3 of the 8 cells of the bar.
    assert!(line.contains("━━━─────"), "{line:?}");
    assert!(line.contains("3.0 / 8.0 s"), "{line:?}");
    assert_eq!(width(&spans), 100);
}

#[test]
fn the_mark_says_playing_stopped_or_ended_and_the_pill_keeps_its_width() {
    let line = |state, elapsed| {
        let spans = spans(
            "notes.md",
            None,
            at(42),
            with_pill(pill(state, elapsed, 8)),
            None,
            100,
            &styles(),
        );
        text(&spans)
    };
    let (playing, stopped, ended) = (
        line(State::Playing, 3),
        line(State::Stopped, 0),
        line(State::Ended, 8),
    );
    assert!(playing.contains("▶ horse"), "{playing:?}");
    assert!(stopped.contains("■ horse") && stopped.contains("0.0 / 8.0 s"));
    assert!(ended.contains("■ horse") && ended.contains("8.0 / 8.0 s"));
    assert!(ended.contains("━━━━━━━━"), "{ended:?}");
    // The position stays where it is.
    let at = |line: &str| line.find("42%");
    assert_eq!(at(&playing), at(&stopped));
    assert_eq!(at(&stopped), at(&ended));
}

#[test]
fn the_pill_has_the_badge_s_colours_and_a_long_name_loses_its_end() {
    let mut long = pill(State::Playing, 1, 8);
    long.name = "a picture with a long name".to_owned();
    let spans = spans(
        "notes.md",
        None,
        at(42),
        with_pill(long),
        None,
        100,
        &styles(),
    );
    let line = text(&spans);
    assert!(line.contains("▶ a picture wit… "), "{line:?}");
    let in_pill = spans
        .iter()
        .find(|span| span.text.contains("a picture wit"))
        .expect("a span of the name");
    assert_eq!(in_pill.style.fg, styles().badge.fg);
    assert_eq!(in_pill.style.bg, styles().badge.bg);
}

#[test]
fn the_selected_picture_is_told_after_the_name_with_no_symbol_before_it() {
    let tags = Tags {
        selected: Some(chosen("other")),
        ..with_pill(pill(State::Playing, 3, 8))
    };
    let spans = spans("notes.md", None, at(42), tags, None, 100, &styles());
    let line = text(&spans);
    let (name, selected) = (
        line.find("notes.md").unwrap(),
        line.find("other").expect(&line),
    );
    assert!(
        name < selected && selected < line.find("▶ horse").unwrap(),
        "{line:?}"
    );
    assert!(!line.contains('◂'), "{line:?}");
    // With no pill, it is told too.
    let tags = Tags {
        selected: Some(chosen("other")),
        ..Tags::default()
    };
    let line = text(&spans_for(tags, 100));
    assert!(line.contains("other"), "{line:?}");
}

fn spans_for(tags: Tags, width: usize) -> Vec<Span> {
    spans("notes.md", None, at(42), tags, None, width, &styles())
}

/// What of a line made with a pill shows, for the order of dropping:
/// the file's name, the times, the whole bar, the position, the selected
/// picture or link, the pill. The key hints are not on such a line.
fn shown(line: &str, selected: &str) -> [bool; 6] {
    let bar = line.chars().filter(|c| matches!(c, '━' | '─')).count();
    [
        line.contains(".md"),
        line.contains("/ 8.0 s"),
        bar == 8,
        line.contains("42%"),
        // A cut piece is there too: it keeps its start (and a position).
        line.contains(&selected[..2]),
        line.contains("horse"),
    ]
}

const ORDER: [&str; 6] = [
    "the file's name",
    "the times",
    "the whole bar",
    "the position",
    "the selected one",
    "the pill",
];

fn search_for_needle() -> Option<Found<'static>> {
    Some(Found::At {
        term: "needle",
        current: Some(3),
        total: 12,
        more: false,
        flash: None,
    })
}

#[test]
fn a_narrow_window_drops_the_name_then_the_times_then_half_the_bar_then_the_rest() {
    let animation = || Tags {
        selected: Some(chosen("other")),
        ..with_pill(pill(State::Playing, 3, 8))
    };
    let link = || Tags {
        selected: Some(link("https://example.org/page")),
        ..with_pill(pill(State::Playing, 3, 8))
    };
    let cases: [(&str, Tags, &str, bool); 4] = [
        ("an animation", animation(), "other", false),
        ("an animation and a search", animation(), "other", true),
        ("a link", link(), "https://", false),
        ("a link and a search", link(), "https://", true),
    ];
    for (what, tags, selected, searching) in cases {
        for window in (30..=140).rev() {
            let found = searching.then(search_for_needle).flatten();
            let spans = spans(
                "notes.md",
                None,
                at(42),
                tags.clone(),
                found,
                window,
                &styles(),
            );
            assert_eq!(width(&spans), window, "{what}: {:?}", text(&spans));
            let line = text(&spans);
            let mut present = shown(&line, selected);
            // The line keeps the position with the search, so the position
            // stays after it goes, and is counted as going with it.
            if searching {
                present[3] = present[4];
            }
            // The keys are left out where the pill is on the line.
            if line.contains("horse") {
                assert!(
                    !line.contains("quit") && !line.contains("help"),
                    "{what} at {window}: {line:?}"
                );
            }
            // The pill gives way to the search, last of all: without it the
            // line is as it is without one. While it is there, what goes first
            // is gone when what goes later is: a piece that is there needs all
            // those that go after it.
            let last = if present[ORDER.len() - 1] {
                ORDER.len()
            } else {
                0
            };
            for early in 0..last {
                for late in early + 1..last {
                    assert!(
                        !present[early] || present[late],
                        "{what} at {window}: {} is there without {}: {line:?}",
                        ORDER[early],
                        ORDER[late]
                    );
                }
            }
            // The search is never dropped for them.
            if searching && window >= 30 {
                assert!(
                    line.contains("/needle 3/12"),
                    "{what} at {window}: {line:?}"
                );
            }
        }
    }
}

#[test]
fn with_a_search_the_pill_stays_as_long_as_it_does_without_the_selected_piece() {
    let url = "https://example.org/a/very/long/path/to/the/page/with/many/more/parts/than/a/line/has/room/for/page-with-a-long-name.html";
    let pill_tags = || with_pill(pill(State::Playing, 3, 8));
    let tagged = |selected: Selected| Tags {
        selected: Some(selected),
        ..pill_tags()
    };
    for window in 30..=140 {
        let line_of = |tags: Tags| {
            text(&spans(
                "notes.md",
                None,
                at(42),
                tags,
                search_for_needle(),
                window,
                &styles(),
            ))
        };
        let without = line_of(pill_tags());
        for tags in [tagged(link(url)), tagged(chosen("other"))] {
            let with = line_of(tags);
            assert_eq!(
                with.contains('\u{25b6}'),
                without.contains('\u{25b6}'),
                "{window}: {with:?} against {without:?}"
            );
        }
    }
}

#[test]
fn at_95_cells_the_times_show_with_a_selected_animation_and_no_search() {
    let tags = Tags {
        selected: Some(chosen("other")),
        ..with_pill(pill(State::Playing, 3, 8))
    };
    let line = text(&spans_for(tags, 95));
    assert!(line.contains("/ 8.0 s"), "{line:?}");
    assert!(line.contains(".md"), "{line:?}");
    assert!(!line.contains("quit") && !line.contains("help"), "{line:?}");
}

#[test]
fn at_95_cells_with_a_search_too_the_name_goes_before_the_times() {
    let tags = |selected: Selected| Tags {
        selected: Some(selected),
        ..with_pill(pill(State::Playing, 3, 8))
    };
    let line = |tags| {
        let found = search_for_needle();
        text(&spans("notes.md", None, at(42), tags, found, 95, &styles()))
    };
    // An animation: the times stay, and the search.
    let animation = line(tags(chosen("other")));
    assert!(
        animation.contains("/ 8.0 s") && animation.contains("/needle 3/12"),
        "{animation:?}"
    );
    // A link, which is long: the name is gone and the times may be too, but
    // never the search, and the link stays as long as they do.
    let linked = line(tags(link("https://example.org/page")));
    assert!(linked.contains("/needle 3/12"), "{linked:?}");
    assert!(linked.contains("https://"), "{linked:?}");
    assert!(
        !linked.contains("quit") && !animation.contains("quit"),
        "{linked:?} / {animation:?}"
    );
}

#[test]
fn when_the_pill_goes_the_line_is_as_it_is_without_one() {
    let selected = |style: Selected| Tags {
        selected: Some(style),
        ..Tags::default()
    };
    let cases = [
        ("an animation", chosen("other"), true),
        ("an animation, no search", chosen("other"), false),
        ("a link", link("https://example.org/page"), true),
    ];
    for (what, chosen, searching) in cases {
        let mut dropped = 0;
        for window in 20..=120 {
            let found = || searching.then(search_for_needle).flatten();
            let with = Tags {
                pill: Some(pill(State::Playing, 3, 8)),
                ..selected(chosen.clone())
            };
            let line = text(&spans(
                "notes.md",
                None,
                at(42),
                with,
                found(),
                window,
                &styles(),
            ));
            if line.contains("horse") {
                continue;
            }
            dropped += 1;
            let alone = text(&spans(
                "notes.md",
                None,
                at(42),
                selected(chosen.clone()),
                found(),
                window,
                &styles(),
            ));
            assert_eq!(line, alone, "{what} at {window}");
        }
        assert!(dropped > 0, "{what}: the pill is never dropped");
    }
    // And a pill with no selected piece.
    for window in 20..=40 {
        let line = text(&spans_for(with_pill(pill(State::Playing, 3, 8)), window));
        if !line.contains("horse") {
            assert_eq!(line, text(&spans_for(Tags::default(), window)), "{window}");
        }
    }
}

#[test]
fn the_key_hints_are_not_shown_while_the_pill_is_on_the_line() {
    let hints = |line: &str| line.contains("help") && line.contains("quit");
    // No pill: as before, in a wide window.
    let plain = text(&spans_for(Tags::default(), 100));
    assert!(hints(&plain), "{plain:?}");
    let selected = Tags {
        selected: Some(chosen("other")),
        ..Tags::default()
    };
    assert!(hints(&text(&spans_for(selected, 120))));
    // A pill, in any window: no hints; the mode letter, the warnings and the
    // position stay.
    let tags = Tags {
        reading: true,
        warnings: Some(Warned {
            count: 2,
            flash: None,
        }),
        ..with_pill(pill(State::Playing, 3, 8))
    };
    for window in [60, 80, 95, 100, 140, 200] {
        let line = text(&spans_for(tags.clone(), window));
        assert!(
            !line.contains("help") && !line.contains("quit"),
            "{window}: {line:?}"
        );
    }
    let line = text(&spans_for(tags, 140));
    assert!(
        line.contains("\u{26a0} 2") && line.contains("42%"),
        "{line:?}"
    );
    assert!(line.contains("reading"), "{line:?}");
    // The room goes to the name: a long one is cut at its start only.
    let mut name = "a-long-name-".repeat(3);
    name.push_str(".md");
    let line = text(&spans(
        &name,
        None,
        at(42),
        with_pill(pill(State::Ended, 8, 8)),
        None,
        80,
        &styles(),
    ));
    assert!(line.contains("name-.md"), "{line:?}");
}

#[test]
fn the_search_stays_when_the_pill_and_a_selected_link_take_room() {
    let found = || {
        Some(Found::At {
            term: "needle",
            current: Some(3),
            total: 12,
            more: false,
            flash: None,
        })
    };
    let tags = Tags {
        selected: Some(link("https://example.org/a/path")),
        ..with_pill(pill(State::Playing, 3, 8))
    };
    for window in 20..=140 {
        let alone = spans(
            "notes.md",
            None,
            at(42),
            Tags::default(),
            found(),
            window,
            &styles(),
        );
        if !text(&alone).contains("/needle 3/12") {
            continue;
        }
        let with = spans(
            "notes.md",
            None,
            at(42),
            tags.clone(),
            found(),
            window,
            &styles(),
        );
        assert!(
            text(&with).contains("/needle 3/12"),
            "{window}: {:?}",
            text(&with)
        );
        assert_eq!(width(&with), window);
    }
    // And the pill is what gives way to it: smaller, or gone.
    let alone = spans(
        "notes.md",
        None,
        at(42),
        Tags::default(),
        found(),
        40,
        &styles(),
    );
    assert!(text(&alone).contains("/needle 3/12"));
    let with = text(&spans(
        "notes.md",
        None,
        at(42),
        tags,
        found(),
        40,
        &styles(),
    ));
    assert!(!with.contains("/ 8.0 s"), "{with:?}");
}

#[test]
fn the_pill_is_last_on_the_line_at_the_edge_and_before_the_tags_when_not() {
    let tags = with_pill(pill(State::Playing, 3, 8));
    let lay = |edge| {
        let spans = laid(
            "notes.md",
            None,
            at(42),
            tags.clone(),
            None,
            100,
            &styles(),
            edge,
        );
        assert_eq!(width(&spans), 100);
        text(&spans)
    };
    let (edged, apart) = (lay(true), lay(false));
    assert!(
        edged.find("42%").unwrap() < edged.find("▶ horse").unwrap(),
        "{edged:?}"
    );
    assert!(edged.trim_end().ends_with("3.0 / 8.0 s"), "{edged:?}");
    assert!(
        apart.find("▶ horse").unwrap() < apart.find("42%").unwrap(),
        "{apart:?}"
    );
    // The same pieces either way.
    let sorted = |line: &str| {
        let mut words: Vec<_> = line.split_whitespace().map(str::to_owned).collect();
        words.sort();
        words
    };
    assert_eq!(sorted(&edged), sorted(&apart));
}

#[test]
fn the_times_are_tenths_of_a_second_under_a_minute_and_minutes_from_a_minute_on() {
    let ms = |elapsed: u64, total: u64| Pill {
        name: "x".to_owned(),
        state: State::Playing,
        elapsed: Duration::from_millis(elapsed),
        total: Duration::from_millis(total),
    };
    assert_eq!(times(&ms(3200, 8000)), "3.2 / 8.0 s");
    assert_eq!(times(&ms(1500, 1500)), "1.5 / 1.5 s");
    assert_eq!(times(&ms(0, 59_900)), " 0.0 / 59.9 s");
    assert_eq!(times(&ms(5, 8000)), "0.0 / 8.0 s");
    assert_eq!(times(&ms(63_000, 130_000)), "1:03 / 2:10");
    assert_eq!(times(&ms(5000, 60_000)), "0:05 / 1:00");
    assert_eq!(times(&ms(70_000, 3_700_000)), "01:10 / 61:40");
    // The form follows the total, and the width does not change as it plays.
    for total in [8000, 12_500, 59_900, 60_000, 130_000, 700_000] {
        let widths: std::collections::HashSet<_> = (0..=total)
            .step_by(700)
            .map(|elapsed| times(&ms(elapsed, total)).width())
            .collect();
        assert_eq!(widths.len(), 1, "{total}: {widths:?}");
    }
}

/// A selected animation called `name`, in a colour of its own.
fn chosen(name: &str) -> Selected {
    Selected::Picture {
        name: name.to_owned(),
        frame: Color::Palette(5),
    }
}

/// A selected link to `url`, with no title.
fn link(url: &str) -> Selected {
    Selected::Link {
        url: url.to_owned(),
        title: None,
    }
}

#[test]
fn the_selected_picture_is_told_in_the_colour_of_its_frame_and_a_link_in_the_links() {
    let tags = Tags {
        selected: Some(chosen("other")),
        ..Tags::default()
    };
    let spans = spans("notes.md", None, at(42), tags, None, 100, &styles());
    let told = spans
        .iter()
        .find(|span| span.text.contains("other"))
        .unwrap();
    assert_eq!(told.style.fg, Some(Color::Palette(5)));
    // A link that is selected: its address in the theme's link colour.
    let tags = Tags {
        selected: Some(link("https://example.com/x")),
        ..Tags::default()
    };
    let spans = super::spans("notes.md", None, at(42), tags, None, 100, &styles());
    let told = spans
        .iter()
        .find(|span| span.text.contains("example.com"))
        .unwrap();
    assert_eq!(told.style.fg, styles().link.fg);
    assert_ne!(styles().link.fg, styles().bar.fg);
}

#[test]
fn the_link_style_is_the_themes_link_colour_or_blue() {
    let caps = Capabilities::kitty(80);
    let with = |link: Option<Color>| {
        let mut theme = Theme {
            link,
            ..Theme::default()
        };
        theme.status_line.background = BarColor::Color(Some(Color::Rgb(40, 40, 40)));
        Styles::new(&theme, &caps)
    };
    assert_eq!(with(Theme::default().link).link.fg, Theme::default().link);
    assert_eq!(
        with(Some(Color::Rgb(1, 2, 3))).link.fg,
        Some(Color::Rgb(1, 2, 3))
    );
    // Without colours, or where the bar is reverse video, the bar's own.
    for caps in [Capabilities::plain(80), Capabilities::kitty(80)] {
        let plain = Styles::new(&Theme::default(), &caps);
        assert_eq!(plain.link, plain.bar);
    }
}

/// `Tags` with the views below the one shown, `trail`.
fn trailed(trail: &[&str]) -> Tags<'static> {
    Tags {
        trail: trail.iter().map(|name| (*name).to_owned()).collect(),
        ..Tags::default()
    }
}

#[test]
fn with_views_below_the_name_is_a_path_and_the_last_name_is_bold() {
    let tags = trailed(&["start.md", "other.md"]);
    let spans = spans("third.md", None, at(42), tags, None, 70, &styles());
    assert!(
        text(&spans).starts_with(" kiri  start.md › other.md › third.md "),
        "{:?}",
        text(&spans)
    );
    assert_eq!(width(&spans), 70);
    let bold = |name: &str| {
        let span = spans.iter().find(|span| span.text == name);
        span.map(|span| span.style.bold)
    };
    assert_eq!(bold("third.md"), Some(true), "{spans:?}");
    assert_eq!(bold("start.md"), Some(false), "{spans:?}");
    assert_eq!(bold("other.md"), Some(false), "{spans:?}");
}

#[test]
fn without_views_below_the_name_is_the_name() {
    let spans = spans(
        "third.md",
        None,
        at(42),
        Tags::default(),
        None,
        70,
        &styles(),
    );
    assert!(text(&spans).starts_with(" kiri  third.md "), "{spans:?}");
    assert!(spans.iter().all(|span| !span.text.contains('›')));
}

#[test]
fn a_narrow_line_cuts_the_start_of_the_path_a_name_at_a_time() {
    let tags = trailed(&["start.md", "other.md"]);
    // The path takes at most half the line: 30 cells of 60 hold it whole.
    let wide = spans("third.md", None, at(42), tags.clone(), None, 60, &styles());
    assert!(text(&wide).contains(" start.md › other.md › third.md"));
    // 25 cells of 50 lose its start.
    let narrow = spans("third.md", None, at(42), tags.clone(), None, 50, &styles());
    assert!(
        text(&narrow).starts_with(" kiri  … › other.md › third.md"),
        "{:?}",
        text(&narrow)
    );
    assert_eq!(width(&narrow), 50);
    let narrower = spans("third.md", None, at(42), tags.clone(), None, 30, &styles());
    assert!(
        text(&narrower).starts_with(" kiri  … › third.md"),
        "{:?}",
        text(&narrower)
    );
    // With no room for `… › third.md`, the last name is cut at its start.
    let least = spans("third.md", None, at(42), tags, None, 15, &styles());
    assert!(!text(&least).contains('›'), "{:?}", text(&least));
    assert!(text(&least).contains('…'), "{:?}", text(&least));
}

/// The names of the path that `spans_named` finds on a line of `width`
/// cells, with `trail` below `last`, as the text of the cells they take and
/// the view of each.
fn named_in(trail: &[&str], last: &str, width: usize) -> (String, Vec<(String, usize)>) {
    let (spans, names) = spans_named(last, None, at(42), trailed(trail), None, width, &styles());
    let line: Vec<char> = text(&spans).chars().collect();
    let found = names.into_iter().map(|name| {
        let cells: String = line[name.cells.start - 1..name.cells.end - 1]
            .iter()
            .collect();
        (cells, name.view)
    });
    (text(&spans), found.collect())
}

#[test]
fn the_line_tells_the_cells_of_each_name_of_the_path_and_its_view() {
    let (_, names) = named_in(&["start.md", "other.md"], "third.md", 70);
    let expected = [("start.md", 0), ("other.md", 1), ("third.md", 2)];
    assert_eq!(
        names,
        expected.map(|(name, view)| (name.to_owned(), view)),
        "{names:?}"
    );
}

#[test]
fn in_a_cut_path_the_dots_are_the_topmost_view_that_is_left_out() {
    let (line, names) = named_in(&["start.md", "other.md"], "third.md", 50);
    assert!(line.contains("… › other.md › third.md"), "{line:?}");
    let expected = [("…", 0), ("other.md", 1), ("third.md", 2)];
    assert_eq!(names, expected.map(|(n, v)| (n.to_owned(), v)), "{names:?}");
    let (line, names) = named_in(&["a.md", "start.md", "other.md"], "third.md", 50);
    assert!(line.contains("… › other.md › third.md"), "{line:?}");
    let expected = [("…", 1), ("other.md", 2), ("third.md", 3)];
    assert_eq!(names, expected.map(|(n, v)| (n.to_owned(), v)), "{names:?}");
}

#[test]
fn a_line_with_no_path_has_no_names_also_with_a_selected_piece() {
    let (_, names) = named_in(&[], "third.md", 70);
    assert!(names.is_empty(), "{names:?}");
    let selected = link("https://one.example/");
    let tags = Tags {
        selected: Some(selected),
        ..Tags::default()
    };
    let (spans, names) = spans_named("notes.md", None, at(42), tags, None, 70, &styles());
    assert!(text(&spans).contains("https://one.example/"));
    assert!(names.is_empty(), "{names:?}");
}

#[test]
fn a_path_with_no_room_for_a_name_has_no_names() {
    let (line, names) = named_in(&["start.md"], "third.md", 13);
    assert!(!line.contains("third"), "{line:?}");
    assert!(names.is_empty(), "{names:?}");
}

#[test]
fn a_name_that_holds_the_separator_is_one_name() {
    let (_, names) = named_in(&["a › b.md"], "third.md", 70);
    let expected = [("a › b.md", 0), ("third.md", 1)];
    assert_eq!(names, expected.map(|(n, v)| (n.to_owned(), v)), "{names:?}");
}

/// The line up to the end of the last name of the path, when `tags` has a
/// path of `trail` below `last`, in a line of `width` cells.
fn path_in(trail: &[&str], last: &str, selected: Option<Selected>, width: usize) -> String {
    let tags = Tags {
        selected,
        ..trailed(trail)
    };
    let (spans, names) = spans_named(last, None, at(42), tags, None, width, &styles());
    let line: Vec<char> = text(&spans).chars().collect();
    let end = names.last().map_or(0, |name| name.cells.end - 1);
    line[..end].iter().collect()
}

#[test]
fn the_path_is_the_same_whatever_piece_is_selected() {
    let pieces = [
        None,
        Some(link("a.md")),
        Some(link(
            "https://example.org/a/rather/long/address/to/a/page.html",
        )),
        Some(chosen("a picture with a name")),
        Some(link(&"x".repeat(200))),
    ];
    let trails: [&[&str]; 2] = [&["start.md", "other.md"], &["a.md", "start.md", "other.md"]];
    for trail in trails {
        for width in [30, 45, 60, 80, 100, 120] {
            let none = path_in(trail, "third.md", None, width);
            for piece in &pieces {
                let with = path_in(trail, "third.md", piece.clone(), width);
                assert_eq!(with, none, "{trail:?} in {width}");
            }
        }
    }
}

#[test]
fn the_path_takes_at_most_half_the_line_and_a_long_selected_link_is_cut() {
    let trail = ["start.md", "other.md"];
    let url = "https://example.org/a/rather/long/address/to/a/page/that/goes/on.html";
    for width in [60, 80, 100] {
        let path = path_in(&trail, "third.md", Some(link(url)), width);
        let path = path.trim_start_matches(" kiri  ");
        assert!(path.width() <= width / 2, "{path:?} in {width}");
        let tags = Tags {
            selected: Some(link(url)),
            ..trailed(&trail)
        };
        let spans = spans("third.md", None, at(42), tags, None, width, &styles());
        let line = text(&spans);
        assert_eq!(crate::typeset::wrap::width(&spans), width, "{line:?}");
        assert!(line.contains("https://"), "{line:?}");
        assert!(line.contains('…') && !line.contains(url), "{line:?}");
        assert!(line.contains("42%"), "{line:?}");
    }
}

#[test]
fn a_short_selected_link_is_told_whole_beside_the_path() {
    let tags = Tags {
        selected: Some(link("a.md")),
        ..trailed(&["start.md", "other.md"])
    };
    let spans = spans("third.md", None, at(42), tags, None, 100, &styles());
    let line = text(&spans);
    assert!(
        line.contains(" start.md › other.md › third.md a.md "),
        "{line:?}"
    );
}

#[test]
fn a_narrow_line_with_a_path_and_a_selected_piece_still_fits() {
    let url = "https://example.org/a/rather/long/address.html";
    for width in 1..40 {
        let tags = Tags {
            selected: Some(link(url)),
            ..trailed(&["start.md", "other.md"])
        };
        let spans = spans("third.md", None, at(42), tags, None, width, &styles());
        assert!(
            crate::typeset::wrap::width(&spans) <= width,
            "{width}: {:?}",
            text(&spans)
        );
    }
}

#[test]
fn the_pill_stays_with_a_path_and_a_selected_piece_as_long_as_without_the_piece() {
    let url = "https://example.org/a/rather/long/address.html";
    for width in 20..=50 {
        let tags = |selected| Tags {
            pill: Some(pill(State::Playing, 3, 8)),
            selected,
            ..trailed(&["start.md", "other.md"])
        };
        let line = |selected| {
            text(&spans(
                "third.md",
                None,
                at(42),
                tags(selected),
                None,
                width,
                &styles(),
            ))
        };
        let without = line(None);
        for piece in [link(url), link("a.md"), chosen("other")] {
            let with = line(Some(piece));
            assert_eq!(
                with.contains("horse"),
                without.contains("horse"),
                "{width}: {with:?} and {without:?}"
            );
        }
    }
}

#[test]
fn with_the_focus_in_the_bar_the_line_has_a_badge_for_it_the_keys_of_the_bar_and_the_position() {
    let spans = contents(at(42), None, 100, &styles());
    let keys = " contents  Up Down move   PgUp PgDn page   Left Right close, open   Enter jump   0 Esc back";
    assert_eq!(text(&spans), format!("{keys}{}42% ", " ".repeat(5)));
    assert_eq!(width(&spans), 100);
    assert_eq!(spans[0].style, styles().badge);
    // The keys in bold, what they do in the bar's style.
    let bold = |key: &str| {
        spans
            .iter()
            .find(|span| span.text == key)
            .unwrap()
            .style
            .bold
    };
    assert!(
        ["Up Down", "PgUp PgDn", "Left Right", "Enter", "0 Esc"]
            .into_iter()
            .all(bold)
    );
    assert!(
        !spans
            .iter()
            .find(|span| span.text == " move")
            .unwrap()
            .style
            .bold
    );
}

#[test]
fn a_narrow_line_drops_the_keys_of_the_bar_one_at_a_time_and_keeps_the_way_back() {
    let line = |columns| text(&contents(at(42), None, columns, &styles()));
    let pad = |keys: &str, columns: usize| {
        format!("{keys}{}42% ", " ".repeat(columns - keys.width() - 4))
    };
    // The pages go first, then open and close, then the moves, then the
    // jump: with 86 columns the pages have given way.
    let four = " contents  Up Down move   Left Right close, open   Enter jump   0 Esc back";
    assert_eq!(line(86), pad(four, 86));
    let three = " contents  Up Down move   Enter jump   0 Esc back";
    assert_eq!(line(60), pad(three, 60));
    let two = " contents  Enter jump   0 Esc back";
    assert_eq!(line(41), pad(two, 41));
    let one = " contents  0 Esc back";
    assert_eq!(line(30), pad(one, 30));
    // The keys come before the position: without room for both, it goes.
    assert_eq!(line(35), format!("{two} "));
    assert_eq!(line(24), format!("{one}   "));
    for columns in [10, 22, 24, 30, 35, 41, 60, 86, 100] {
        assert_eq!(
            width(&contents(at(42), None, columns, &styles())),
            columns,
            "{columns}"
        );
    }
}

#[test]
fn a_line_too_narrow_for_the_badge_is_the_badge_cut() {
    assert_eq!(text(&contents(at(42), None, 6, &styles())), " kiri ");
    assert_eq!(width(&contents(at(42), None, 0, &styles())), 0);
}

#[test]
fn a_message_on_the_focused_line_takes_the_room_of_the_keys_and_is_cut_at_its_end() {
    let told = |message, columns| {
        let found = Some(Found::Told {
            message,
            fading: None,
        });
        contents(at(42), found, columns, &styles())
    };
    let line = told("background colour not known", 100);
    assert_eq!(width(&line), 100);
    let shown = text(&line);
    assert!(shown.starts_with(" contents "), "{shown}");
    assert!(
        shown.ends_with("background colour not known   42% "),
        "{shown}"
    );
    // The room left holds the keys that fit before it.
    assert!(shown.contains("0 Esc back"), "{shown}");
    // A narrow line: the message first, cut with `…`, and no keys.
    let line = told("background colour not known", 36);
    assert_eq!(width(&line), 36);
    let shown = text(&line);
    assert!(shown.contains("background colour…"), "{shown}");
    assert!(!shown.contains("Esc"), "{shown}");
    assert!(shown.ends_with("   42% "), "{shown}");
}

#[test]
fn a_search_count_is_kept_before_the_position_on_the_focused_line() {
    let found = Some(Found::At {
        term: "foo",
        current: Some(2),
        total: 5,
        more: false,
        flash: None,
    });
    let line = contents(at(42), found, 100, &styles());
    assert_eq!(width(&line), 100);
    assert!(text(&line).ends_with("/foo 2/5   42% "), "{}", text(&line));
}

#[test]
fn a_name_replaces_every_control_character_with_a_replacement() {
    assert_eq!(printable("a\nb\tc\x1b"), "a\u{fffd}b\u{fffd}c\u{fffd}");
}

#[test]
fn names_and_terms_show_no_direction_control_or_tag_character() {
    let found = Some(Found::Nowhere("a\u{202e}b"));
    let line = spans(
        "n\u{202e}o\u{e0041}.md",
        None,
        at(42),
        Follow::Off,
        found,
        60,
        &styles(),
    );
    let shown = text(&line);
    assert!(
        shown.starts_with(" kiri  n\u{fffd}o\u{fffd}.md "),
        "{shown:?}"
    );
    assert!(shown.contains("not found: a\u{fffd}b"), "{shown:?}");
    assert_eq!(width(&line), 60);
    assert!(!text(&prompt('/', "x\u{2066}", 40, &styles())).contains('\u{2066}'));
}

/// What the status line shows of `found`.
fn search_words(found: Found) -> String {
    style::text(&search(found, &styles()))
}

#[test]
fn a_search_whose_pages_are_not_all_read_shows_that_there_may_be_more() {
    let at = |current, more| {
        search_words(Found::At {
            term: "needle",
            current,
            total: 12,
            more,
            flash: None,
        })
    };
    assert_eq!(at(Some(3), true), "/needle 3/12+");
    assert_eq!(at(Some(3), false), "/needle 3/12");
    assert_eq!(at(None, true), "/needle –/12+");
    let searching = |read, pages| search_words(Found::Searching { read, pages });
    assert_eq!(searching(120, 1000), "searching… 120/1000");
    assert_eq!(searching(0, 0), "searching…");
}

mod sheet;
