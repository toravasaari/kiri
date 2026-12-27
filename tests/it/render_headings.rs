//! Headings: sizes, rules, backgrounds and indentation.

use image::{Rgba, RgbaImage};
use kiri::images::{HeadingWord, ImageError, ImageKey, Images, Looks, Source};
use kiri::typeset::caps::{Capabilities, Graphics};
use kiri::typeset::inputs::{Headings, Inputs};
use kiri::typeset::theme::Theme;

use crate::common::{
    WIDTH, drawn, example_theme, fixed_inputs, fixed_theme, fixture, graphics_commands, inputs,
    laid_out_heading, readable, render, render_fixture, strip_own_sequences, visible,
};

#[test]
fn kitty_headings_with_rules() {
    let theme = example_theme("rules.toml");
    insta::assert_snapshot!(visible(&render_fixture(
        "headings.md",
        &inputs(&Capabilities::kitty(WIDTH), &theme)
    )));
}

#[test]
fn kitty_headings_on_a_background() {
    let theme = example_theme("background.toml");
    insta::assert_snapshot!(visible(&render_fixture(
        "headings.md",
        &inputs(&Capabilities::kitty(WIDTH), &theme)
    )));
}

#[test]
fn heading_background_reaches_the_right_edge() {
    use kiri::typeset::wrap::width;
    let document = kiri::typeset::parse::parse("# One\n\n## Two\n");
    // Indented by one cell, and at the edge on an opaque document.
    let unindented = "background = \"#1c1f26\"\n\
        [h1]\nbackground = \"#2b303b\"\n[h2]\nbackground = \"#232830\"\n";
    let themes = [
        example_theme("background.toml"),
        kiri::typeset::theme::parse(unindented).unwrap(),
    ];
    // Scales 3 and 2 leave a remainder at most of these widths.
    for theme in &themes {
        for terminal_width in [46, 47, 48, 49] {
            let inputs = Inputs {
                theme: theme.clone(),
                ..fixed_inputs(Capabilities::kitty(terminal_width))
            };
            let lines = kiri::typeset::driver::layout(&document, &inputs);
            for line in lines.iter().filter(|line| line.rows() > 1) {
                let cells = width(&line.lead) + width(&line.spans) + width(&line.trail);
                assert_eq!(cells, usize::from(terminal_width), "{line:?}");
            }
        }
    }
}

#[test]
fn kitty_headings_on_an_opaque_document() {
    let theme = example_theme("opaque.toml");
    insta::assert_snapshot!(visible(&render_fixture(
        "headings.md",
        &inputs(&Capabilities::kitty(WIDTH), &theme)
    )));
}

#[test]
fn a_heading_rule_and_a_thematic_break_span_the_text_not_the_terminal_past_max_width() {
    let theme = kiri::typeset::theme::parse("max_width = 20\n[h1]\nrule = true\n").unwrap();
    let out = render(
        "# Title\n\nText\n\n---\n",
        &inputs(&Capabilities::ansi(30), &theme),
    );
    let rules: Vec<usize> = (out.lines())
        .map(|line| line.matches('─').count())
        .filter(|&count| count > 0)
        .collect();
    // Both are as wide as the text, 20 cells less the margins of 2.
    assert_eq!(rules, vec![16, 16]);
}

#[test]
fn nested_headings_are_not_indented() {
    let theme = example_theme("indent.toml");
    let out = render(
        "# Top\n\n> # Quoted\n\n- # Listed\n",
        &inputs(&Capabilities::ansi(40), &theme),
    );
    // The indent stays on the top-level heading only; nested ones start
    // right after the quote bar or the bullet.
    insta::assert_snapshot!(visible(&out));
}

#[test]
fn empty_headings_disappear() {
    let theme = fixed_theme();
    let source = "Before\n\n#\n\n##\n\nAfter\n\n> #\n";
    for caps in [
        Capabilities::plain(WIDTH),
        Capabilities::ansi(WIDTH),
        Capabilities::kitty(WIDTH),
    ] {
        let out = render(source, &inputs(&caps, &theme));
        assert_eq!(
            strip_own_sequences(&out),
            "  Before\n\n  After\n",
            "{caps:?}"
        );
        assert!(!out.contains("\x1b]66;"), "{out:?}");
    }
}

#[test]
fn a_heading_that_renders_nothing_disappears() {
    // An empty link shows nothing when links are clickable.
    let source = "Before\n\n# [](https://example.com)\n\nAfter\n";
    let out = render(source, &fixed_inputs(Capabilities::kitty(WIDTH)));
    assert_eq!(strip_own_sequences(&out), "  Before\n\n  After\n");
}

#[test]
fn an_empty_heading_keeps_its_rule() {
    let theme = kiri::typeset::theme::parse("[h1]\nrule = true\n").unwrap();
    let out = render(
        "Before\n\n#\n\nAfter\n",
        &inputs(&Capabilities::kitty(20), &theme),
    );
    let rule = "─".repeat(16);
    assert_eq!(
        strip_own_sequences(&out),
        format!("  Before\n\n  {rule}\n\n  After\n")
    );
}

/// Kitty without text sizing, as inside tmux, with cells of 10 × 20
/// pixels.
fn no_text_sizing(width: u16) -> Capabilities {
    Capabilities {
        text_sizing: false,
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(width)
    }
}

/// A heading drawn as text in `columns` × `rows` cells of 10 × 20 pixels,
/// each of its words covering the columns from the first to the second of
/// its pair in `words`.
fn text_image(columns: u32, rows: u32, words: &[(u16, u16)]) -> Source {
    let pixels = RgbaImage::from_pixel(columns * 10, rows * 20, Rgba([200, 30, 30, 255]));
    Source::Text {
        image: pixels,
        breaks: words.iter().skip(1).map(|&(start, _)| start).collect(),
        ends: words.iter().map(|&(_, end)| end).collect(),
    }
}

/// Inputs for `caps` with `image` as the level-1 heading `text`, and
/// headings shown as `headings` says.
fn heading_inputs(caps: Capabilities, text: &str, image: Source, headings: Headings) -> Inputs {
    let mut images = Images::new();
    let key = ImageKey::heading(1, text, (10, 20));
    images.insert(laid_out_heading(key, &caps, headings), Ok(image));
    Inputs {
        images,
        headings,
        ..fixed_inputs(caps)
    }
}

/// The example theme `background.toml`, with the code themes of the fixed
/// theme. The image keys of [`heading_inputs`] are laid out from the fixed
/// theme, and the inline code background that a key holds comes from the
/// code themes, so the two must agree.
fn headings_theme() -> Theme {
    let mut theme = example_theme("background.toml");
    let fixed = fixed_theme();
    theme.code_theme_dark = fixed.code_theme_dark;
    theme.code_theme_light = fixed.code_theme_light;
    theme
}

#[test]
fn a_heading_without_text_sizing_is_an_image() {
    let inputs = heading_inputs(
        no_text_sizing(80),
        "Kiri",
        text_image(20, 2, &[(0, 20)]),
        Headings::Auto,
    );
    let out = render("# Kiri\n\nText\n", &inputs);
    assert_eq!(drawn(&out), ["⟦row 0: 20 cells⟧", "⟦row 1: 20 cells⟧"]);
    assert!(!out.contains("\x1b]66;"), "{out:?}");
    insta::assert_snapshot!(readable(&out));
}

#[test]
fn a_heading_image_keeps_its_indent_background_and_rule() {
    let mut theme = headings_theme();
    theme.headings[0].rule = true;
    theme.headings[0].size = fixed_theme().headings[0].size;
    let inputs = Inputs {
        theme,
        ..heading_inputs(
            no_text_sizing(40),
            "Kiri",
            text_image(20, 2, &[(0, 20)]),
            Headings::Auto,
        )
    };
    let out = render("# Kiri\n\nText\n", &inputs);
    assert_eq!(drawn(&out), ["⟦row 0: 20 cells⟧", "⟦row 1: 20 cells⟧"]);
    insta::assert_snapshot!(readable(&out));
}

#[test]
fn a_long_heading_wraps_as_lines_of_its_image() {
    let words = [(0, 28), (30, 58), (60, 90)];
    let inputs = heading_inputs(
        no_text_sizing(30),
        "One two three",
        text_image(90, 2, &words),
        Headings::Auto,
    );
    let out = render("# One two three\n\nText\n", &inputs);
    let lines = [
        "⟦row 0: 28 cells⟧",
        "⟦row 1: 28 cells⟧",
        "⟦row 0: columns 30..58⟧",
        "⟦row 1: columns 30..58⟧",
        "⟦row 0: columns 60..90⟧",
        "⟦row 1: columns 60..90⟧",
    ];
    assert_eq!(drawn(&out), lines);
    // One image for all three lines, and no text of the heading.
    assert_eq!(graphics_commands(&out).len(), 1, "{out:?}");
    assert!(!visible(&out).contains("three"), "{out:?}");
    insta::assert_snapshot!(readable(&out));
}

#[test]
fn a_word_that_fits_without_its_gap_stays_on_the_line() {
    // The first word fills the room, and the gap after it does not fit.
    let inputs = heading_inputs(
        no_text_sizing(19),
        "Nineteen two",
        text_image(35, 2, &[(0, 19), (20, 35)]),
        Headings::Auto,
    );
    let out = render("# Nineteen two\n", &inputs);
    let lines = [
        "⟦row 0: 19 cells⟧",
        "⟦row 1: 19 cells⟧",
        "⟦row 0: columns 20..35⟧",
        "⟦row 1: columns 20..35⟧",
    ];
    assert_eq!(drawn(&out), lines);
}

#[test]
fn a_line_ends_where_the_room_does() {
    // The third word starts on the first column past the room.
    let inputs = heading_inputs(
        no_text_sizing(20),
        "One two three",
        text_image(30, 2, &[(0, 9), (10, 19), (20, 30)]),
        Headings::Auto,
    );
    let out = render("# One two three\n", &inputs);
    let lines = [
        "⟦row 0: 19 cells⟧",
        "⟦row 1: 19 cells⟧",
        "⟦row 0: columns 20..30⟧",
        "⟦row 1: columns 20..30⟧",
    ];
    assert_eq!(drawn(&out), lines);
}

#[test]
fn a_wrapped_heading_keeps_its_indent_background_and_rule() {
    let mut theme = headings_theme();
    theme.headings[0].rule = true;
    theme.headings[0].size = fixed_theme().headings[0].size;
    let inputs = Inputs {
        theme,
        ..heading_inputs(
            no_text_sizing(32),
            "One two three",
            text_image(90, 2, &[(0, 28), (30, 58), (60, 90)]),
            Headings::Auto,
        )
    };
    let out = render("# One two three\n\nText\n", &inputs);
    insta::assert_snapshot!(readable(&out));
}

#[test]
fn a_first_word_wider_than_the_room_shrinks_the_image() {
    let inputs = heading_inputs(
        no_text_sizing(80),
        "Onetwothree four",
        text_image(120, 2, &[(0, 89), (90, 120)]),
        Headings::Auto,
    );
    let out = render("# Onetwothree four\n\nText\n", &inputs);
    // 1200 × 40 pixels shrunk to 800 × 27, in two rows of 80 cells.
    assert_eq!(drawn(&out), ["⟦row 0: 80 cells⟧", "⟦row 1: 80 cells⟧"]);
    assert!(!visible(&out).contains("four"), "{out:?}");
    // So also when the word too wide is not the first.
    let inputs = heading_inputs(
        no_text_sizing(80),
        "One twothreefour",
        text_image(120, 2, &[(0, 10), (12, 120)]),
        Headings::Auto,
    );
    let out = render("# One twothreefour\n", &inputs);
    assert_eq!(drawn(&out), ["⟦row 0: 80 cells⟧", "⟦row 1: 80 cells⟧"]);
}

#[test]
fn a_heading_that_fits_writes_every_cell() {
    let inputs = heading_inputs(
        no_text_sizing(80),
        "One two",
        text_image(30, 2, &[(0, 14), (15, 30)]),
        Headings::Auto,
    );
    let lines = kiri::typeset::driver::layout(&kiri::typeset::parse::parse("# One two\n"), &inputs);
    let rows: Vec<_> = lines
        .iter()
        .filter_map(|line| line.image.as_ref())
        .collect();
    assert_eq!(rows.len(), 2, "{lines:?}");
    for row in rows {
        assert_eq!(row.columns, 0..30);
        assert_eq!(row.placement.size.columns, 30);
        assert_eq!(row.text.as_deref(), Some("One two"));
    }
}

#[test]
fn a_heading_without_its_image_is_text() {
    let source = &fixture("headings.md");
    let caps = no_text_sizing(80);
    let text = render(source, &fixed_inputs(caps.clone()));
    assert!(!text.contains('\u{10EEEE}'));
    // A heading image that failed, as one that no font draws.
    let mut images = Images::new();
    let failed = ImageError::Diagram {
        name: "heading".into(),
        reason: "no font draws it".into(),
    };
    let key = ImageKey::heading(1, "Heading level one", (10, 20));
    images.insert(
        laid_out_heading(key, &caps, Headings::default()),
        Err(failed),
    );
    let inputs = Inputs {
        images,
        ..fixed_inputs(caps)
    };
    assert_eq!(render(source, &inputs), text);
}

#[test]
fn headings_images_value_wins_over_text_sizing() {
    let caps = Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(80)
    };
    let image = || text_image(20, 2, &[(0, 20)]);
    let auto = heading_inputs(caps.clone(), "Kiri", image(), Headings::Auto);
    let out = render("# Kiri\n", &auto);
    assert!(out.contains("\x1b]66;"), "{out:?}");
    assert!(drawn(&out).is_empty(), "{out:?}");
    let images = heading_inputs(caps, "Kiri", image(), Headings::Images);
    let out = render("# Kiri\n", &images);
    assert!(!out.contains("\x1b]66;"), "{out:?}");
    assert_eq!(drawn(&out), ["⟦row 0: 20 cells⟧", "⟦row 1: 20 cells⟧"]);
}

#[test]
fn sized_and_plain_headings_are_never_images() {
    for headings in [Headings::Sized, Headings::Plain] {
        let inputs = heading_inputs(
            no_text_sizing(80),
            "Kiri",
            text_image(20, 2, &[(0, 20)]),
            headings,
        );
        let out = render("# Kiri\n", &inputs);
        assert!(drawn(&out).is_empty(), "{headings:?}: {out:?}");
    }
}

#[test]
fn a_heading_in_a_pipe_stays_text() {
    for caps in [Capabilities::plain(80), Capabilities::ansi(80)] {
        let inputs = heading_inputs(
            caps.clone(),
            "Kiri",
            text_image(20, 2, &[(0, 20)]),
            Headings::Images,
        );
        let out = render("# Kiri\n", &inputs);
        assert!(drawn(&out).is_empty(), "{out:?}");
        assert!(visible(&out).contains("Kiri"), "{out:?}");
        if !caps.styling {
            assert!(out.starts_with("# Kiri"), "{out:?}");
        }
    }
}

#[test]
fn a_heading_image_wider_than_kitty_places_is_text() {
    let caps = Capabilities {
        graphics: Graphics::kitty_cells(10),
        ..no_text_sizing(80)
    };
    let inputs = heading_inputs(caps, "Kiri", text_image(20, 2, &[(0, 20)]), Headings::Auto);
    let out = render("# Kiri\n", &inputs);
    assert!(drawn(&out).is_empty(), "{out:?}");
    assert!(visible(&out).contains("Kiri"), "{out:?}");
}

#[test]
fn a_heading_inside_details_is_an_image() {
    let inputs = heading_inputs(
        no_text_sizing(80),
        "Kiri",
        text_image(20, 2, &[(0, 20)]),
        Headings::Auto,
    );
    let source = "<details>\n<summary>S</summary>\n\n# Kiri\n\n</details>\n";
    let out = render(source, &inputs);
    assert_eq!(drawn(&out), ["⟦row 0: 20 cells⟧", "⟦row 1: 20 cells⟧"]);
}

#[test]
fn a_nested_heading_stays_text_with_its_image_loaded() {
    let inputs = heading_inputs(
        no_text_sizing(80),
        "Kiri",
        text_image(20, 2, &[(0, 20)]),
        Headings::Auto,
    );
    for source in ["> # Kiri\n", "- # Kiri\n", "> [!NOTE]\n> # Kiri\n"] {
        let out = render(source, &inputs);
        assert!(drawn(&out).is_empty(), "{source:?}: {out:?}");
        assert!(visible(&out).contains("Kiri"), "{source:?}: {out:?}");
    }
}

#[test]
fn a_heading_image_drawn_in_another_look_is_not_used() {
    let caps = no_text_sizing(80);
    let mut look =
        kiri::typeset::inputs::heading_look(Headings::Auto, false, &fixed_theme(), &caps, None)
            .expect("headings drawn as images");
    look.levels[0].color = [1, 2, 3];
    let looks = Looks {
        headings: Some(look),
        ..Looks::default()
    };
    let key = ImageKey::heading(1, "Kiri", (10, 20)).with_look(looks.heading(1));
    let mut images = Images::new();
    images.insert(key, Ok(text_image(20, 2, &[(0, 20)])));
    let inputs = Inputs {
        images,
        headings: Headings::Auto,
        ..fixed_inputs(caps)
    };
    let out = render("# Kiri\n", &inputs);
    assert_eq!(drawn(&out), Vec::<String>::new());
    assert!(visible(&out).contains("Kiri"), "{out:?}");
}

#[test]
fn a_heading_image_drawn_for_other_cells_is_not_used() {
    // Drawn for cells of 10 × 20 pixels, shown with cells of 8 × 16.
    let caps = Capabilities {
        cell_pixels: Some((8, 16)),
        ..no_text_sizing(80)
    };
    let inputs = heading_inputs(caps, "Kiri", text_image(20, 2, &[(0, 20)]), Headings::Auto);
    let out = render("# Kiri\n", &inputs);
    assert_eq!(drawn(&out), Vec::<String>::new());
    assert!(visible(&out).contains("Kiri"), "{out:?}");
}

#[test]
fn a_heading_with_code_shows_the_image_with_its_code() {
    let words = vec![
        HeadingWord {
            text: "Kiri".into(),
            code: None,
            italic: false,
            glued: false,
        },
        HeadingWord {
            text: "code".into(),
            code: Some(0),
            italic: false,
            glued: false,
        },
    ];
    let mut images = Images::new();
    let key = ImageKey::heading_of(1, words, (10, 20));
    let key = laid_out_heading(key, &no_text_sizing(80), Headings::default());
    images.insert(key, Ok(text_image(20, 2, &[(0, 8), (10, 20)])));
    let inputs = Inputs {
        images,
        ..fixed_inputs(no_text_sizing(80))
    };
    let out = render("# Kiri `code`\n", &inputs);
    assert_eq!(drawn(&out), ["⟦row 0: 20 cells⟧", "⟦row 1: 20 cells⟧"]);
    // Without the code, it is another heading, whose image is not there.
    let out = render("# Kiri code\n", &inputs);
    assert!(drawn(&out).is_empty(), "{out:?}");
}

#[test]
fn a_heading_wraps_inside_a_code_span() {
    let word = |text: &str, code| HeadingWord {
        text: text.into(),
        code,
        italic: false,
        glued: false,
    };
    let words = vec![
        word("Kiri", None),
        word("one", Some(0)),
        word("two", Some(0)),
    ];
    let mut images = Images::new();
    let key = ImageKey::heading_of(1, words, (10, 20));
    let key = laid_out_heading(key, &no_text_sizing(25), Headings::default());
    // The span's background runs from column 10 to 40, across the gap.
    images.insert(key, Ok(text_image(40, 2, &[(0, 8), (10, 25), (27, 40)])));
    let inputs = Inputs {
        images,
        ..fixed_inputs(no_text_sizing(25))
    };
    let out = render("# Kiri `one two`\n", &inputs);
    let lines = [
        "⟦row 0: 25 cells⟧",
        "⟦row 1: 25 cells⟧",
        "⟦row 0: columns 27..40⟧",
        "⟦row 1: columns 27..40⟧",
    ];
    assert_eq!(drawn(&out), lines);
}

#[test]
fn text_glued_to_code_stays_on_its_line() {
    let word = |text: &str, code, glued| HeadingWord {
        text: text.into(),
        code,
        italic: false,
        glued,
    };
    let words = vec![
        word("Kiri", None, false),
        word("code", Some(0), false),
        word(",", None, true),
    ];
    let mut images = Images::new();
    let key = ImageKey::heading_of(1, words, (10, 20));
    let key = laid_out_heading(key, &no_text_sizing(20), Headings::default());
    // The code fits on the first line, but not with the comma after it.
    images.insert(key, Ok(text_image(21, 2, &[(0, 8), (9, 20), (20, 21)])));
    let inputs = Inputs {
        images,
        ..fixed_inputs(no_text_sizing(20))
    };
    let out = render("# Kiri `code`,\n", &inputs);
    let lines = [
        "⟦row 0: 8 cells⟧",
        "⟦row 1: 8 cells⟧",
        "⟦row 0: columns 9..21⟧",
        "⟦row 1: columns 9..21⟧",
    ];
    assert_eq!(drawn(&out), lines);
}
