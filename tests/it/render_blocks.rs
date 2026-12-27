//! Paragraphs, lists, quotes, code and the space between blocks.

use kiri::present::render::render_apart;
use kiri::typeset::caps::Capabilities;
use kiri::typeset::theme::Theme;

use crate::common::{
    WIDTH, colour_codes, example_theme, fixed_inputs, fixed_theme, inputs, render, render_fixture,
    render_for, sending, strip_own_sequences, visible,
};

#[test]
fn plain_basic() {
    insta::assert_snapshot!(render_for("basic.md", Capabilities::plain(WIDTH)));
}

#[test]
fn plain_elements() {
    insta::assert_snapshot!(render_for("elements.md", Capabilities::plain(WIDTH)));
}

#[test]
fn ansi_elements() {
    insta::assert_snapshot!(visible(&render_for(
        "elements.md",
        Capabilities::ansi(WIDTH)
    )));
}

#[test]
fn kitty_elements() {
    insta::assert_snapshot!(visible(&render_for(
        "elements.md",
        Capabilities::kitty(WIDTH)
    )));
}

#[test]
fn plain_nested() {
    insta::assert_snapshot!(render_for("nested.md", Capabilities::plain(WIDTH)));
}

#[test]
fn kitty_nested() {
    insta::assert_snapshot!(visible(&render_for(
        "nested.md",
        Capabilities::kitty(WIDTH)
    )));
}

#[test]
fn plain_nested_narrow() {
    insta::assert_snapshot!(render_for("nested.md", Capabilities::plain(12)));
}

#[test]
fn plain_wide_characters() {
    insta::assert_snapshot!(render_for("wide.md", Capabilities::plain(WIDTH)));
}

#[test]
fn kitty_wide_characters() {
    insta::assert_snapshot!(visible(&render_for("wide.md", Capabilities::kitty(WIDTH))));
}

#[test]
fn plain_wide_characters_narrow() {
    insta::assert_snapshot!(render_for("wide.md", Capabilities::plain(12)));
}

#[test]
fn text_margin_narrows_everything_but_headings() {
    let theme = kiri::typeset::theme::parse("text_margin = 2\n[headings]\nindent = 0\n").unwrap();
    insta::assert_snapshot!(render_fixture(
        "elements.md",
        &inputs(&Capabilities::plain(WIDTH), &theme)
    ));
}

#[test]
fn empty_code_blocks_are_empty_frames_or_no_lines() {
    let plain = Capabilities::plain(WIDTH);
    let theme = fixed_theme();
    // An empty block is an empty frame: its two lines, and no more.
    let frame = format!("  ╭{}╮\n  ╰{}╯\n", "─".repeat(42), "─".repeat(42));
    let source = "```\n```\n\nBefore\n\n```\n```\n\nAfter\n";
    assert_eq!(
        render(source, &inputs(&plain, &theme)),
        format!("{frame}\n  Before\n\n{frame}\n  After\n")
    );
    let quoted = "> Before\n>\n> ```\n> ```\n>\n> After\n";
    let quoted_frame = format!("  > ╭{}╮\n  > ╰{}╯\n", "─".repeat(40), "─".repeat(40));
    assert_eq!(
        render(quoted, &inputs(&plain, &theme)),
        format!("  > Before\n  >\n{quoted_frame}  >\n  > After\n")
    );
    // Without padding, a highlighted empty code block has no lines either.
    let ansi = render(
        source,
        &inputs(&Capabilities::ansi(WIDTH), &theme.without_margins()),
    );
    assert_eq!(ansi.matches('\n').count(), 3, "{ansi:?}");
}

#[test]
fn blank_lines_in_quotes_end_at_the_bar() {
    let source = "> a\n>\n> > b\n> >\n> > c\n\n- item\n\n  > d\n  >\n  > e\n";
    for caps in [Capabilities::ansi(WIDTH), Capabilities::kitty(WIDTH)] {
        let text = strip_own_sequences(&render(source, &fixed_inputs(caps)));
        let lines: Vec<&str> = text.lines().collect();
        assert!(lines.iter().all(|line| !line.ends_with(' ')), "{lines:#?}");
        assert!(lines.contains(&"  │"), "{lines:#?}");
        assert!(lines.contains(&"  │ │"), "{lines:#?}");
        assert!(lines.contains(&"    │"), "{lines:#?}");
    }
    // On an opaque document, the background still reaches the edge.
    let out = render(
        "> a\n>\n> b\n",
        &inputs(&Capabilities::kitty(WIDTH), &example_theme("opaque.toml")),
    );
    let blank = out.lines().nth(1).unwrap();
    assert!(
        blank.ends_with("│\x1b[0;48;2;28;31;38m\x1b[K\x1b[0m"),
        "{blank:?}"
    );
}

#[test]
fn empty_list_items_end_at_the_marker() {
    let source = "- a\n-\n- b\n\n1. a\n2.\n";
    for caps in [Capabilities::ansi(WIDTH), Capabilities::kitty(WIDTH)] {
        let text = strip_own_sequences(&render(source, &fixed_inputs(caps)));
        let lines: Vec<&str> = text.lines().collect();
        assert!(lines.contains(&"  •"), "{lines:#?}");
        assert!(lines.contains(&"  2."), "{lines:#?}");
    }
}

#[test]
fn tiny_widths_do_not_underflow() {
    // A wide character in a heading scaled to one character per line.
    let theme = kiri::typeset::theme::parse("[h1]\nscale = 7\nbackground = \"blue\"\n").unwrap();
    let out = render("# 日本\n", &inputs(&Capabilities::kitty(10), &theme));
    assert!(out.contains('日'), "{out:?}");
    // Quotes nested until a code block's padding is wider than its room.
    let quotes = "> ".repeat(6);
    let source = format!("{quotes}```\n{quotes}code\n{quotes}```\n");
    let out = render(&source, &fixed_inputs(Capabilities::plain(10)));
    assert!(out.contains('c'), "{out:?}");
}

#[test]
fn inline_code_keeps_its_spaces() {
    let source = "Run `git  commit   -m` now.\n";
    let theme = fixed_theme();
    assert_eq!(
        render(source, &inputs(&Capabilities::plain(WIDTH), &theme)),
        "  Run `git  commit   -m` now.\n"
    );
    let kitty = render(source, &inputs(&Capabilities::kitty(WIDTH), &theme));
    assert!(kitty.contains("\u{a0}git  commit   -m\u{a0}"), "{kitty:?}");
    // Code still wraps at its spaces, and the next line does not start with
    // the ones it broke at.
    assert_eq!(
        render(source, &inputs(&Capabilities::plain(20), &theme)),
        "  Run `git  commit\n  -m` now.\n"
    );
}

#[test]
fn inline_code_wraps_at_its_spaces_unless_the_theme_keeps_it_together() {
    let plain = Capabilities::plain(16);
    let source = "Type `git commit` here.\n";
    assert_eq!(
        render(source, &fixed_inputs(plain.clone())),
        "  Type `git\n  commit`\n  here.\n"
    );
    let together = kiri::typeset::theme::parse("inline_code_wrap = false\n").unwrap();
    assert_eq!(
        render(source, &inputs(&plain, &together)),
        "  Type\n  `git commit`\n  here.\n"
    );
    // Code longer than a line still breaks at its spaces.
    let source = "Type `git commit --amend` here.\n";
    assert_eq!(
        render(source, &inputs(&plain, &together)),
        "  Type `git\n  commit\n  --amend`\n  here.\n"
    );
}

#[test]
fn no_margins_puts_text_and_code_at_the_edge() {
    let theme = fixed_theme().without_margins();
    insta::assert_snapshot!(visible(&render_fixture(
        "elements.md",
        &inputs(&Capabilities::kitty(WIDTH), &theme)
    )));
}

/// The lines of the code block in `source`, rendered with `theme` for
/// `caps`, without escape sequences.
fn code_lines(source: &str, caps: Capabilities, theme: &Theme) -> Vec<String> {
    let out = strip_own_sequences(&render(source, &inputs(&caps, theme)));
    out.lines().map(str::to_owned).collect()
}

#[test]
fn code_blocks_name_their_language_in_the_top_right_corner() {
    let source = "```rust\nfn main() {}\n```\n";
    for caps in [Capabilities::ansi(WIDTH), Capabilities::kitty(WIDTH)] {
        let lines = code_lines(source, caps, &fixed_theme());
        // One cell of padding after the name, as before the code.
        assert!(lines[0].ends_with(" rust "), "{lines:#?}");
        assert!(lines[0].trim_start().starts_with("rust"), "{lines:#?}");
        assert!(lines[1].starts_with("   fn main"), "{lines:#?}");
        // The label takes the padding line; it adds none of its own.
        assert_eq!(lines.len(), 3, "{lines:#?}");
    }
}

#[test]
fn the_language_label_is_left_out_without_padding_room_or_its_setting() {
    let kitty = Capabilities::kitty(WIDTH);
    let theme = fixed_theme();
    let hidden = kiri::typeset::theme::parse("show_language_label = false\n").unwrap();
    let cases = [
        (
            "```rust\ncode\n```\n",
            kitty.clone(),
            theme.clone().without_margins(),
        ),
        ("```rust\ncode\n```\n", kitty.clone(), hidden),
        // The name and a cell on each side do not fit in the 44-cell box.
        (
            "```rust-and-a-name-too-long-for-the-box-to-hold\ncode\n```\n",
            kitty.clone(),
            theme.clone(),
        ),
    ];
    for (source, caps, theme) in cases {
        let lines = code_lines(source, caps, &theme);
        assert!(
            lines.iter().all(|line| !line.contains("rust")),
            "{lines:#?}"
        );
    }
    // Without a language, the padding line stays empty.
    let lines = code_lines("```\ncode\n```\n", kitty, &theme);
    assert_eq!(lines[0].trim(), "", "{lines:#?}");
}

#[test]
fn the_language_label_fills_the_padding_line_whatever_the_name() {
    let kitty = Capabilities::kitty(WIDTH);
    let theme = fixed_theme();
    let block = |language: &str| format!("```{language}\ncode\n```\n");
    // Each of these takes two cells.
    let wide = code_lines(&block("日本語"), kitty.clone(), &theme);
    assert!(wide[0].ends_with(" 日本語 "), "{wide:#?}");
    assert_eq!(
        wide[0].chars().count() + 3,
        wide[1].chars().count(),
        "{wide:#?}"
    );
    // A control character is replaced, as in the rest of the document;
    // code_lines panics on any escape that gets through.
    let control = code_lines(&block("ru\x1bst"), kitty.clone(), &theme);
    assert!(control[0].ends_with(" ru\u{fffd}st "), "{control:#?}");
    assert_eq!(control[0].len() - 2, control[1].len(), "{control:#?}");
    // The 44-cell box holds a 42-cell name with a cell on each side, and
    // no more.
    let fits = code_lines(&block(&"a".repeat(42)), kitty.clone(), &theme);
    assert_eq!(fits[0], format!("   {} ", "a".repeat(42)), "{fits:#?}");
    let too_long = code_lines(&block(&"a".repeat(43)), kitty, &theme);
    assert_eq!(too_long[0].trim(), "", "{too_long:#?}");
}

#[test]
fn the_language_label_takes_its_colour_from_the_code_theme_or_the_theme() {
    let source = "```rust\nfn main() {}\n```\n";
    let kitty = Capabilities::kitty(WIDTH);
    let top = |theme: &Theme| {
        render(source, &inputs(&kitty, theme))
            .lines()
            .next()
            .unwrap()
            .to_owned()
    };
    // Halfway between base16-ocean.dark's text, #c0c5ce, and its
    // background, #2b303b.
    let default = top(&fixed_theme());
    assert!(default.contains("38;2;118;123;133;"), "{default:?}");
    let red = top(&kiri::typeset::theme::parse("language_label = \"red\"\n").unwrap());
    assert!(red.contains("\x1b[0;31;"), "{red:?}");
    let ansi = Capabilities::ansi(WIDTH);
    let red = kiri::typeset::theme::parse("language_label = \"red\"\n").unwrap();
    let out = render(source, &inputs(&ansi, &red));
    let top = out.lines().next().unwrap();
    assert!(top.contains("\x1b[0;31;"), "{top:?}");
}

#[test]
fn kitty_code_blocks() {
    insta::assert_snapshot!(visible(&render_for(
        "code-blocks.md",
        Capabilities::kitty(WIDTH)
    )));
}

#[test]
fn a_formula_in_a_line_is_text_as_written_in_every_terminal_layout() {
    // Only reading mode draws inline formulas; the other layouts show them
    // as they showed the source before formulas were read.
    let formulas = "Let $x^2$ be, $*b*$ and $`a_1`$ are, a cost of $5 and $6.";
    let escaped = r"Let \$x^2\$ be, \$*b*\$ and \$`a_1`\$ are, a cost of $5 and $6.";
    for caps in [
        Capabilities::plain(WIDTH),
        Capabilities::ansi(WIDTH),
        Capabilities::kitty(WIDTH),
    ] {
        let theme = fixed_theme();
        let inputs = inputs(&caps, &theme);
        assert_eq!(render(formulas, &inputs), render(escaped, &inputs));
    }
}

#[test]
fn bullets_stop_at_the_square_from_the_third_level_on() {
    let source = "- a\n  - b\n    - c\n      - d\n        - e\n          - f\n";
    let output = render(source, &inputs(&Capabilities::kitty(WIDTH), &fixed_theme()));
    let bullets: String = (output.lines())
        .filter_map(|line| line.chars().find(|c| "•◦▪".contains(*c)))
        .collect();
    assert_eq!(bullets, "•◦▪▪▪▪");
}

/// Whether `out` sets a background colour anywhere.
fn has_background(out: &str) -> bool {
    colour_codes(out).iter().any(|sequence| {
        let mut params = sequence.split(';');
        while let Some(param) = params.next() {
            match param {
                "48" | "40" | "41" | "42" | "43" | "44" | "45" | "46" | "47" => return true,
                // A foreground or underline colour: its arguments are not codes.
                "38" | "58" => {
                    let arguments = if params.next() == Some("2") { 3 } else { 1 };
                    params.nth(arguments - 1);
                }
                _ => {}
            }
        }
        false
    })
}

/// The document of a whole file shown as text, rendered with `caps`.
fn file_as_text(source: &str, language: Option<&str>, caps: Capabilities) -> String {
    let document = kiri::typeset::parse::file(source, language);
    let mut out = Vec::new();
    let inputs = fixed_inputs(caps);
    kiri::present::render::render(&document, &inputs, (&sending(), &mut 0), &mut out).unwrap();
    String::from_utf8(out).unwrap()
}

#[test]
fn a_whole_file_shown_as_text_has_no_box_but_a_code_block_has() {
    let code = "fn main() {\n    let answer = 42;\n}\n";
    for caps in [Capabilities::ansi(WIDTH), Capabilities::kitty(WIDTH)] {
        let file = file_as_text(code, Some("rs"), caps.clone());
        let block = render(&format!("```rs\n{code}```\n"), &fixed_inputs(caps.clone()));
        assert!(has_background(&block), "the block has a background");
        assert!(!has_background(&file), "{}", visible(&file));
        // Still coloured as Rust, the box apart.
        assert!(colour_codes(&file).len() > 1, "{}", visible(&file));
        // Code starts at the margin, with no label or padding lines.
        let lines: Vec<_> = strip_own_sequences(&file)
            .lines()
            .map(str::to_owned)
            .collect();
        assert_eq!(lines.len(), 3, "{lines:#?}");
        assert_eq!(lines[0].trim_end(), "  fn main() {", "{lines:#?}");
        assert_eq!(lines[1].trim_end(), "      let answer = 42;", "{lines:#?}");
    }
}

#[test]
fn a_whole_file_without_a_language_keeps_the_terminals_colours() {
    let file = file_as_text("some words\n", None, Capabilities::kitty(WIDTH));
    assert!(colour_codes(&file).is_empty(), "{}", visible(&file));
    let lines: Vec<_> = strip_own_sequences(&file)
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(lines.len(), 1, "{lines:#?}");
    assert_eq!(lines[0].trim_end(), "  some words");
}

#[test]
fn a_whole_file_shown_as_text_wraps_at_the_edge() {
    let long = "word ".repeat(30);
    let file = file_as_text(&long, None, Capabilities::ansi(WIDTH));
    let lines: Vec<_> = strip_own_sequences(&file)
        .lines()
        .map(str::to_owned)
        .collect();
    assert!(lines.len() > 1, "{lines:#?}");
    assert!(
        lines
            .iter()
            .all(|line| line.chars().count() <= usize::from(WIDTH)),
        "{lines:#?}"
    );
}

#[test]
fn a_document_printed_apart_starts_with_a_blank_row() {
    let inputs = fixed_inputs(Capabilities::plain(WIDTH));
    let document = kiri::typeset::parse::parse("First.\n");
    for (apart, first) in [(true, ""), (false, "First.")] {
        let mut out = Vec::new();
        render_apart(&document, apart, &inputs, (&sending(), &mut 0), &mut out).unwrap();
        let text = String::from_utf8(out).unwrap();
        let row = text.lines().next().unwrap_or_default();
        assert_eq!(row.trim(), first, "apart={apart}: {text:?}");
    }
}
