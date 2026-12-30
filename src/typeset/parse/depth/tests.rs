use super::{MAX_DEPTH, NESTING};
use crate::typeset::diagnostic::Diagnostic;
use crate::typeset::model::{Block, Document, Inline};
use crate::typeset::parse::{HtmlLevel, HtmlTags, ParseOptions, parse_with_warnings};
use crate::typeset::text::plain;

/// So deep that a walk without a cap would not fit the stack of a test's
/// thread, 2 MB.
const DEEP: usize = 5_000;

fn read(source: &str) -> (Document, Vec<Diagnostic>) {
    let options = ParseOptions {
        html: HtmlLevel::All,
        html_tags: HtmlTags::Hide,
        ..ParseOptions::default()
    };
    parse_with_warnings(source, &options)
}

/// How many of `blocks` that hold blocks are in one another, at the deepest.
fn blocks_deep<'a>(blocks: impl Iterator<Item = &'a Block>) -> usize {
    let depths = blocks.map(|block| {
        let inner: Vec<&Block> = block.children().map(|(_, child)| child).collect();
        match inner.is_empty() {
            true => 0,
            false => 1 + blocks_deep(Box::new(inner.into_iter()) as Box<dyn Iterator<Item = _>>),
        }
    });
    depths.max().unwrap_or(0)
}

fn inlines_deep(inlines: &[Inline]) -> usize {
    let depths = inlines.iter().map(|inline| match inline {
        Inline::Emphasis(inner)
        | Inline::Strong(inner)
        | Inline::Strikethrough(inner)
        | Inline::Kbd(inner)
        | Inline::Mark(inner)
        | Inline::Subscript(inner)
        | Inline::Superscript(inner)
        | Inline::Underline(inner)
        | Inline::Link { content: inner, .. } => 1 + inlines_deep(inner),
        Inline::Image(image) => 1 + inlines_deep(&image.alt),
        Inline::Formula { written, .. } => inlines_deep(written),
        _ => 0,
    });
    depths.max().unwrap_or(0)
}

/// How deep the blocks and the inlines of `document` go, and all its text.
fn measure(document: &Document) -> (usize, usize, String) {
    let runs: Vec<&[Inline]> = (document.blocks.iter())
        .flat_map(|block| block.inline_runs())
        .collect();
    let inlines = runs.iter().map(|run| inlines_deep(run)).max();
    let text = runs.iter().map(|run| plain(run)).collect();
    (
        blocks_deep(document.blocks.iter()),
        inlines.unwrap_or(0),
        text,
    )
}

/// A block in `n` blocks, for each way to write them.
fn nested_blocks(n: usize) -> Vec<(&'static str, String)> {
    let many = |marks: &str, n: usize| marks.repeat(n);
    let html = |open: &str, close: &str| {
        let (open, close) = (format!("{open}\n\n"), format!("{close}\n\n"));
        format!("{}leaf\n\n{}", open.repeat(n), close.repeat(n))
    };
    // Quotes with elements between them, each a level of its own: neither
    // the quotes nor the elements of one quote are many.
    let mut mixed = String::new();
    for level in 0..n / 100 {
        let quotes = "> ".repeat(level);
        let elements = "<div align=\"center\">".repeat(99);
        mixed.push_str(&format!("{quotes}{elements}\n{quotes}\n"));
    }
    for level in (0..n / 100).rev() {
        let quotes = "> ".repeat(level);
        if level == n / 100 - 1 {
            mixed.push_str(&format!("{quotes}leaf\n{quotes}\n"));
        }
        mixed.push_str(&format!("{quotes}{}\n{quotes}\n", "</div>".repeat(99)));
        mixed.push_str(&format!("{}\n", "> ".repeat(level.saturating_sub(1))));
    }
    let quotes = many(">", n);
    vec![
        ("quotes", format!("{quotes}leaf\n")),
        ("quotes and lists", many("> - ", n / 2) + "leaf\n"),
        ("quotes and numbers", many("> 1. ", n / 2) + "leaf\n"),
        ("quotes and tasks", many("> - [ ] ", n / 2) + "leaf\n"),
        (
            "quotes and a definition",
            format!("{quotes}term\n{quotes}\n{quotes}: leaf\n"),
        ),
        ("a note", format!("x[^1]\n\n[^1]: {quotes}leaf\n")),
        ("centred elements", html("<div align=\"center\">", "</div>")),
        ("details", html("<details>", "</details>")),
        ("quotes and elements", mixed),
    ]
}

/// A word in `n` inlines, for each way to write them.
fn nested_inlines(n: usize) -> Vec<(&'static str, String)> {
    let pairs =
        |open: &str, close: &str, n: usize| format!("{}leaf{}", open.repeat(n), close.repeat(n));
    let strong = pairs("**", "**", n);
    // Neither the emphasis nor the tags in one emphasis are many.
    let (tags, ends) = ("<b>".repeat(49), "</b>".repeat(49));
    vec![
        ("strong", strong.clone()),
        ("strong and emphasis", pairs("*a **b ", " c** d*", n / 2)),
        ("struck", pairs("*a ~~b ", "~~ c*", n / 2)),
        ("images", pairs("![", "](u)", n)),
        ("links in images", pairs("![[", "](u)](u)", n / 2)),
        ("tags", pairs("<b>", "</b>", n)),
        (
            "tags and emphasis",
            pairs(&format!("*a {tags}"), &format!("{ends} d*"), n / 50),
        ),
        ("a heading", format!("# {strong}")),
        ("a cell", format!("|h|\n|-|\n|{strong}|")),
        ("a term", format!("{strong}\n: x")),
        ("math shown as text", format!("# a $${strong}$$ b")),
        (
            "math in emphasis",
            pairs("**", "**", 60).replace("leaf", &format!("${}$", pairs("**", "**", 60))),
        ),
    ]
}

#[test]
fn blocks_nest_to_the_cap_and_no_deeper_and_their_text_stays() {
    for (name, source) in nested_blocks(DEEP) {
        let (document, _) = read(&source);
        let (blocks, _, text) = measure(&document);
        assert!(blocks <= MAX_DEPTH, "{name}: {blocks} deep");
        assert!(text.contains("leaf"), "{name}: {text:?}");
    }
}

#[test]
fn inlines_nest_to_the_cap_and_no_deeper_and_their_text_stays() {
    for (name, source) in nested_inlines(DEEP) {
        let (document, _) = read(&source);
        let (_, inlines, text) = measure(&document);
        assert!(inlines <= NESTING, "{name}: {inlines} deep");
        assert!(text.contains("leaf"), "{name}: {text:?}");
    }
}

#[test]
fn nesting_up_to_the_cap_is_kept_whole_without_a_warning() {
    let (document, warnings) = read(&format!("{}leaf\n", ">".repeat(MAX_DEPTH)));
    assert_eq!(measure(&document).0, MAX_DEPTH);
    assert_eq!(warnings, []);
    let marks = "**".repeat(NESTING);
    let (document, warnings) = read(&format!("{marks}leaf{marks}\n"));
    assert_eq!(measure(&document).1, NESTING);
    assert_eq!(warnings, []);
}

#[test]
fn nesting_past_the_cap_is_warned_about_once_with_its_line() {
    let told =
        |source: &str| -> Vec<String> { read(source).1.iter().map(ToString::to_string).collect() };
    let quotes = ">".repeat(MAX_DEPTH + 1);
    assert_eq!(
        told(&format!("One.\n\n{quotes}leaf\n\n{quotes}leaf\n")),
        ["blocks nested more than 256 deep, shown without the nesting (line 3)"]
    );
    let marks = "**".repeat(NESTING + 1);
    assert_eq!(
        told(&format!("One.\n\n{marks}leaf{marks}\n")),
        ["emphasis or links nested more than 100 deep, shown without the nesting (line 3)"]
    );
}

#[test]
fn what_is_past_the_cap_keeps_its_own_kind() {
    let quotes = ">".repeat(MAX_DEPTH + 3);
    let source = format!("{quotes}# Head\n{quotes}\n{quotes}```\n{quotes}code\n");
    let (document, _) = read(&source);
    let mut blocks = document.blocks.as_slice();
    while let [Block::BlockQuote(inner)] = blocks {
        blocks = inner;
    }
    assert!(
        matches!(
            blocks,
            [Block::Heading { level: 1, .. }, Block::CodeBlock { code, .. }] if &**code == "code\n"
        ),
        "{blocks:?}"
    );
}
