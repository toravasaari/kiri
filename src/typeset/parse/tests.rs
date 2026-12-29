use crate::typeset::model::{Extent, Length, Place};
use crate::typeset::parse::*;
use crate::typeset::text::plain;

/// An image of `url` with `alt` text and no size.
fn image(url: &str, alt: Vec<Inline>) -> Inline {
    Inline::Image(Image {
        copy: 0,
        url: url.into(),
        alt,
        width: None,
        height: None,
    })
}

fn text(text: &str) -> Inline {
    Inline::Text(text.into())
}

#[test]
fn parses_headings_and_inline_styles() {
    let document = parse("# Title\n\nSome *emphasised*\n`code`.\n");
    assert_eq!(
        document.blocks,
        vec![
            Block::Heading {
                level: 1,
                content: vec![text("Title")],
                id: None,
            },
            Block::Paragraph(vec![
                text("Some "),
                Inline::Emphasis(vec![text("emphasised")]),
                Inline::SoftBreak,
                Inline::Code("code".into()),
                text("."),
            ]),
        ]
    );
}

#[test]
fn front_matter_comes_before_the_markdown_after_it() {
    let document = parse("---\ntitle: A\n---\n# Body\n");
    assert_eq!(
        document.blocks,
        vec![
            Block::FrontMatter(crate::typeset::model::FrontMatter {
                language: "yaml".into(),
                source: "title: A\n".into(),
                value: Some(Ok(crate::typeset::model::Value::Map(vec![(
                    "title".into(),
                    crate::typeset::model::Value::String("A".into())
                )]))),
            }),
            Block::Heading {
                level: 1,
                content: vec![text("Body")],
                id: None,
            },
        ]
    );
}

#[test]
fn front_matter_off_leaves_the_text_to_markdown() {
    let source = "---\ntitle: A\n---\n# Body\n";
    let document = parse_with(source, false);
    assert_eq!(
        document.blocks,
        vec![
            Block::ThematicBreak,
            Block::Heading {
                level: 2,
                content: vec![text("title: A")],
                id: None,
            },
            Block::Heading {
                level: 1,
                content: vec![text("Body")],
                id: None,
            },
        ]
    );
    assert_eq!(parse_with(source, true), parse(source));
}

#[test]
fn parses_task_list_items() {
    let document = parse("- [x] done\n- [ ] open\n");
    let Block::List(list) = &document.blocks[0] else {
        panic!("expected a list, got {:?}", document.blocks);
    };
    assert_eq!(list.start, None);
    let checked: Vec<_> = list.items.iter().map(|item| item.checked).collect();
    assert_eq!(checked, vec![Some(true), Some(false)]);
}

#[test]
fn parses_tables_with_alignment() {
    let document = parse("| a | b |\n|:--|--:|\n| 1 | 2 |\n");
    assert_eq!(
        document.blocks,
        vec![Block::Table(Table::new(
            vec![Alignment::Left, Alignment::Right],
            vec![vec![text("a")], vec![text("b")]],
            vec![vec![vec![text("1")], vec![text("2")]]],
        ))]
    );
}

#[test]
fn reads_an_html_img_as_an_image() {
    let expected = || image("a.png", vec![text("An image")]);
    assert_eq!(
        parse("<img src=\"a.png\" alt=\"An image\">\n").blocks,
        vec![Block::Paragraph(vec![expected()])]
    );
    assert_eq!(
        parse("<p align=\"center\">\n  <img src=\"a.png\" alt=\"An image\">\n</p>\n").blocks,
        vec![Block::Centered(vec![Block::Paragraph(vec![expected()])])]
    );
    assert_eq!(
        parse("Text <img src=\"a.png\" alt=\"An image\"> here.\n").blocks,
        vec![Block::Paragraph(vec![
            text("Text "),
            expected(),
            text(" here.")
        ])]
    );
}

#[test]
fn an_img_without_alt_has_no_alt_text() {
    assert_eq!(
        parse("<img src=a.png>\n").blocks,
        vec![Block::Paragraph(vec![image("a.png", Vec::new())])]
    );
}

#[test]
fn reads_an_html_link_around_an_img_as_a_link() {
    let linked = || Inline::Link {
        url: "https://x".into(),
        title: None,
        content: vec![image("a.png", vec![text("x")])],
    };
    assert_eq!(
        parse("<a href=\"https://x\"><img src=\"a.png\" alt=\"x\"></a>\n").blocks,
        vec![Block::Paragraph(vec![linked()])]
    );
    assert_eq!(
        parse("<p>\n<a href=\"https://x\"><img src=\"a.png\" alt=\"x\"></a>\n</p>\n").blocks,
        vec![Block::Paragraph(vec![linked()])]
    );
    assert_eq!(
        parse("See <a href=\"https://x\"><img src=\"a.png\" alt=\"x\"></a>.\n").blocks,
        vec![Block::Paragraph(vec![text("See "), linked(), text(".")])]
    );
}

#[test]
fn an_html_link_around_text_and_an_img_is_a_link_around_both() {
    assert_eq!(
        parse("<a href=x>text <img src=a.png></a>\n").blocks,
        vec![Block::Paragraph(vec![Inline::Link {
            url: "x".into(),
            title: None,
            content: vec![text("text "), image("a.png", Vec::new())],
        }])]
    );
}

#[test]
fn an_img_keeps_its_width_and_height() {
    assert_eq!(
        parse("<img src=a.png width=\"50%\" height=\"40\">\n").blocks,
        vec![Block::Paragraph(vec![Inline::Image(Image {
            copy: 0,
            url: "a.png".into(),
            alt: Vec::new(),
            width: Some(Length::Percent(50)),
            height: Some(Length::Pixels(40)),
        })])]
    );
}

#[test]
fn keeps_other_html_as_source() {
    // `<p>Text <img src=a.png></p>` was here: it is a paragraph since the
    // tree of HTML (P1, a row of `html/tests/rows.rs`).
    assert_eq!(
        parse("Text <abbr>bold</abbr>\n").blocks,
        vec![Block::Paragraph(vec![
            text("Text "),
            Inline::Html("<abbr>".into()),
            text("bold"),
            Inline::Html("</abbr>".into()),
        ])]
    );
}

#[test]
fn reads_an_html_br_as_a_line_break() {
    assert_eq!(
        parse("One<br>two<br/>three<BR />four\n").blocks,
        vec![Block::Paragraph(vec![
            text("One"),
            Inline::LineBreak,
            text("two"),
            Inline::LineBreak,
            text("three"),
            Inline::LineBreak,
            text("four"),
        ])]
    );
}

#[test]
fn reads_an_html_kbd_as_keyboard_input() {
    assert_eq!(
        parse("Press <kbd>Ctrl</kbd>+<KBD>C</KBD>.\n").blocks,
        vec![Block::Paragraph(vec![
            text("Press "),
            Inline::Kbd(vec![text("Ctrl")]),
            text("+"),
            Inline::Kbd(vec![text("C")]),
            text("."),
        ])]
    );
    assert_eq!(
        parse("*<kbd>Page **Down**</kbd>*\n").blocks,
        vec![Block::Paragraph(vec![Inline::Emphasis(vec![Inline::Kbd(
            vec![text("Page "), Inline::Strong(vec![text("Down")])]
        )])])]
    );
    assert_eq!(
        parse("<kbd><kbd>Ctrl</kbd>+<kbd>C</kbd></kbd>\n").blocks,
        vec![Block::Paragraph(vec![Inline::Kbd(vec![
            Inline::Kbd(vec![text("Ctrl")]),
            text("+"),
            Inline::Kbd(vec![text("C")]),
        ])])]
    );
}

#[test]
fn keeps_a_kbd_without_both_tags_as_source() {
    let html = |tag: &str| Inline::Html(tag.into());
    assert_eq!(
        parse("<kbd>open and </kbd>x</kbd>\n").blocks,
        vec![Block::Paragraph(vec![
            Inline::Kbd(vec![text("open and ")]),
            text("x"),
            html("</kbd>"),
        ])]
    );
    assert_eq!(
        parse("A <kbd>key *and* more\n").blocks,
        vec![Block::Paragraph(vec![
            text("A "),
            html("<kbd>"),
            text("key "),
            Inline::Emphasis(vec![text("and")]),
            text(" more"),
        ])]
    );
    assert_eq!(
        parse("*<kbd>a* b</kbd>\n").blocks,
        vec![Block::Paragraph(vec![
            Inline::Emphasis(vec![html("<kbd>"), text("a")]),
            text(" b"),
            html("</kbd>"),
        ])]
    );
}

/// The paragraph that `markdown` is, as its inlines.
fn inlines_of(markdown: &str) -> Vec<Inline> {
    match parse(markdown).blocks.as_slice() {
        [Block::Paragraph(inlines)] => inlines.clone(),
        blocks => panic!("not one paragraph: {blocks:?}"),
    }
}

#[test]
fn reads_html_emphasis_tags() {
    for (markup, make) in [
        ("b", Inline::Strong as fn(Vec<Inline>) -> Inline),
        ("strong", Inline::Strong),
        ("i", Inline::Emphasis),
        ("em", Inline::Emphasis),
        ("s", Inline::Strikethrough),
        ("del", Inline::Strikethrough),
    ] {
        let upper = markup.to_uppercase();
        for tag in [markup, upper.as_str()] {
            assert_eq!(
                inlines_of(&format!("a <{tag}>x y</{tag}> b\n")),
                vec![text("a "), make(vec![text("x y")]), text(" b")],
                "{tag}"
            );
        }
    }
    assert_eq!(
        inlines_of("a <code>x</code> b\n"),
        vec![text("a "), Inline::Code("x".into()), text(" b")]
    );
    assert_eq!(
        inlines_of("<CODE>x</CODE>\n"),
        vec![Inline::Code("x".into())]
    );
}

#[test]
fn reads_html_emphasis_tags_in_context() {
    assert_eq!(
        inlines_of("<b><i>x</i></b>\n"),
        vec![Inline::Strong(vec![Inline::Emphasis(vec![text("x")])])]
    );
    assert_eq!(
        inlines_of("*a <b>x</b>*\n"),
        vec![Inline::Emphasis(vec![
            text("a "),
            Inline::Strong(vec![text("x")])
        ])]
    );
    assert_eq!(
        inlines_of("<b>a *b* `c`</b>\n"),
        vec![Inline::Strong(vec![
            text("a "),
            Inline::Emphasis(vec![text("b")]),
            text(" "),
            Inline::Code("c".into()),
        ])]
    );
    assert_eq!(
        parse("# a <b>x</b>\n").blocks,
        vec![Block::Heading {
            level: 1,
            content: vec![text("a "), Inline::Strong(vec![text("x")])],
            id: None,
        }]
    );
    assert_eq!(
        parse("| <b>h</b> |\n|--|\n| <i>c</i> |\n").blocks,
        vec![Block::Table(Table::new(
            vec![Alignment::Left],
            vec![vec![Inline::Strong(vec![text("h")])]],
            vec![vec![vec![Inline::Emphasis(vec![text("c")])]]],
        ))]
    );
    assert_eq!(
        inlines_of("[a <del>b</del>](https://e.com)\n"),
        vec![Inline::Link {
            url: "https://e.com".into(),
            title: None,
            content: vec![text("a "), Inline::Strikethrough(vec![text("b")])],
        }]
    );
}

#[test]
fn keeps_html_emphasis_tags_without_both_tags_as_source() {
    let html = |tag: &str| Inline::Html(tag.into());
    assert_eq!(
        inlines_of("a <b>x\n"),
        vec![text("a "), html("<b>"), text("x")]
    );
    assert_eq!(inlines_of("x</i>\n"), vec![text("x"), html("</i>")]);
    // One tag name per element: `</strong>` does not close a `<b>`.
    assert_eq!(
        inlines_of("<b>x</strong>\n"),
        vec![html("<b>"), text("x"), html("</strong>")]
    );
    // The closing tag is matched by name, so wrong nesting still reads.
    assert_eq!(
        inlines_of("<b><i>x</b></i>\n"),
        vec![Inline::Strong(vec![html("<i>"), text("x")]), html("</i>")]
    );
}

#[test]
fn reads_an_html_code_only_around_plain_text() {
    let html = |tag: &str| Inline::Html(tag.into());
    assert_eq!(
        inlines_of("<code>a  b</code>\n"),
        vec![Inline::Code("a  b".into())]
    );
    assert_eq!(
        inlines_of("<code><b>x</b></code>\n"),
        vec![
            html("<code>"),
            Inline::Strong(vec![text("x")]),
            html("</code>")
        ]
    );
    assert_eq!(
        inlines_of("<code></code>\n"),
        vec![html("<code>"), html("</code>")]
    );
    assert_eq!(
        inlines_of("<code>a\nb</code>\n"),
        vec![
            html("<code>"),
            text("a"),
            Inline::SoftBreak,
            text("b"),
            html("</code>")
        ]
    );
    assert_eq!(
        inlines_of("<code>a*b*c</code>\n"),
        vec![
            html("<code>"),
            text("a"),
            Inline::Emphasis(vec![text("b")]),
            text("c"),
            html("</code>")
        ]
    );
    assert_eq!(
        inlines_of("<code>Vec<T></code>\n"),
        vec![html("<code>"), text("Vec"), html("<T>"), html("</code>")]
    );
}

#[test]
fn reads_html_emphasis_tags_in_a_summary() {
    let document = parse(
        "<details><summary>A <b>bold</b> and <code>code</code></summary>\n\nBody\n\n</details>\n",
    );
    assert_eq!(
        document.blocks,
        vec![Block::Details {
            summary: vec![
                text("A "),
                Inline::Strong(vec![text("bold")]),
                text(" and "),
                Inline::Code("code".into()),
            ],
            blocks: vec![Block::Paragraph(vec![text("Body")])],
        }]
    );
}

/// A heading block of `level` with `content`.
fn heading(level: u8, content: Vec<Inline>) -> Block {
    Block::Heading {
        level,
        content,
        id: None,
    }
}

#[test]
fn reads_an_html_heading_as_a_heading() {
    for level in 1..=6u8 {
        assert_eq!(
            parse(&format!("<h{level}>Title</h{level}>\n")).blocks,
            vec![heading(level, vec![text("Title")])]
        );
    }
    assert_eq!(
        parse("<H1>Title</H1>\n").blocks,
        vec![heading(1, vec![text("Title")])]
    );
    assert_eq!(
        parse("<h3 align=\"center\" id=\"x\" class=y>T</h3>\n").blocks,
        vec![Block::Centered(vec![Block::Heading {
            level: 3,
            content: vec![text("T")],
            id: Some("x".into()),
        }])]
    );
    // A comment around it counts only on the same line: comrak makes one
    // that starts a line a block of its own.
    for html in [
        "<!-- a --><h2>Title</h2><!-- b -->\n",
        "<h2>\n  Title\n</h2><!-- b -->\n",
    ] {
        assert_eq!(
            parse(html).blocks,
            vec![heading(2, vec![text("Title")])],
            "{html:?}"
        );
    }
}

#[test]
fn an_html_heading_is_the_same_as_a_markdown_one() {
    assert_eq!(
        parse("<h2>The <code>kiri</code> &mdash; <i>tool</i></h2>\n").blocks,
        parse("## The `kiri` \u{2014} *tool*\n").blocks
    );
    assert_eq!(parse("<h1>Title</h1>\n").blocks, parse("# Title\n").blocks);
}

#[test]
fn reads_inline_tags_and_entities_in_an_html_heading() {
    assert_eq!(
        parse("<h2>The <code>kiri</code> &mdash; <i>tool</i></h2>\n").blocks,
        vec![heading(
            2,
            vec![
                text("The "),
                Inline::Code("kiri".into()),
                text(" \u{2014} "),
                Inline::Emphasis(vec![text("tool")]),
            ]
        )]
    );
}

#[test]
fn a_comment_in_an_html_heading_leaves_one_space() {
    assert_eq!(
        parse("<h2>a <!-- c --> b</h2>\n").blocks,
        vec![heading(2, vec![text("a b")])]
    );
}

#[test]
fn an_html_heading_may_hold_a_linked_image_and_a_line_break() {
    assert_eq!(
        parse("<h1><a href=\"https://e.com\"><img src=a.png alt=A></a><br>Name</h1>\n").blocks,
        vec![heading(
            1,
            vec![
                Inline::Link {
                    url: "https://e.com".into(),
                    title: None,
                    content: vec![image("a.png", vec![text("A")])],
                },
                Inline::LineBreak,
                text("Name"),
            ]
        )]
    );
}

#[test]
fn keeps_other_html_around_a_heading_as_source() {
    // The other cases that were here read otherwise since the tree of HTML:
    // those of P1 and P2 are rows of `html/tests/rows.rs`, and those that
    // HTML after the heading in its block changes (K5) in
    // `the_html_after_a_heading_or_a_pre_in_its_block_is_read_after_it`.
    let html = "<h2 title=\"open>a</h2>\n";
    assert_eq!(parse(html).blocks, [Block::Html(html.into())]);
    // `<h7>` starts no HTML block for comrak: its tags are inline HTML.
    assert_eq!(
        parse("<h7>T</h7>\n").blocks,
        vec![Block::Paragraph(vec![
            Inline::Html("<h7>".into()),
            text("T"),
            Inline::Html("</h7>".into()),
        ])]
    );
}

#[test]
fn an_html_heading_after_a_paragraph_is_a_block_of_its_own() {
    assert_eq!(
        parse("text before\n<h2>a</h2>\n").blocks,
        vec![
            Block::Paragraph(vec![text("text before")]),
            heading(2, vec![text("a")]),
        ]
    );
}

#[test]
fn reads_an_html_heading_in_a_list_item_and_in_details() {
    let document = parse("- item\n\n  <h2>Title</h2>\n");
    let [Block::List(list)] = document.blocks.as_slice() else {
        panic!("{:?}", document.blocks);
    };
    assert_eq!(
        list.items[0].blocks,
        vec![
            Block::Paragraph(vec![text("item")]),
            heading(2, vec![text("Title")]),
        ]
    );
    assert_eq!(
        parse("<details>\n<summary>S</summary>\n\n<h2>T</h2>\n\n</details>\n").blocks,
        vec![Block::Details {
            summary: vec![text("S")],
            blocks: vec![heading(2, vec![text("T")])],
        }]
    );
}

#[test]
fn an_html_pre_is_the_code_block_a_fence_with_its_text_is() {
    for (html, fence) in [
        (
            "<pre><code class=\"language-rust\">fn main() {}\n</code></pre>\n",
            "```rust\nfn main() {}\n```\n",
        ),
        (
            "<pre lang=\"rust\">\nfn main() {}\n</pre>\n",
            "```rust\nfn main() {}\n```\n",
        ),
        (
            "<pre lang=rust><code class=\"language-c\">x\n</code></pre>\n",
            "```rust\nx\n```\n",
        ),
        (
            "<pre><code class=\"lang-py\">x = 1\n</code></pre>\n",
            "```py\nx = 1\n```\n",
        ),
        (
            "<pre><code class=\"highlight language-sh\">ls\n</code></pre>\n",
            "```sh\nls\n```\n",
        ),
        ("<pre>\nplain\n</pre>\n", "```\nplain\n```\n"),
        ("<pre>plain</pre>\n", "```\nplain\n```\n"),
        ("<pre><code>x</code></pre>\n", "```\nx\n```\n"),
        ("<pre>\n\nx\n</pre>\n", "```\n\nx\n```\n"),
        ("<pre>\nx\n\n</pre>\n", "```\nx\n\n```\n"),
        (
            "<pre><code>&lt;pre&gt; &amp; &quot;x&quot; &mdash;\n</code></pre>\n",
            "```\n<pre> & \"x\" \u{2014}\n```\n",
        ),
        (
            "<pre><code>a\n\n    b\n\tc\n  d  \n</code></pre>\n",
            "```\na\n\n    b\n\tc\n  d  \n```\n",
        ),
        (
            "<pre>\n<code class=\"language-c\">int x;\n</code>\n</pre>\n",
            "```c\nint x;\n```\n",
        ),
        ("<PRE LANG=\"c\">x</PRE>\n", "```c\nx\n```\n"),
        // Blanks other than the one newline stay in the code.
        ("<pre>  <code>x</code></pre>\n", "```\n  x\n```\n"),
        ("<pre>\n  <code>x</code></pre>\n", "```\n  x\n```\n"),
        ("<pre>  <code>\nx</code></pre>\n", "```\n  x\n```\n"),
        ("<pre>\n\n<code>\nx</code></pre>\n", "```\n\nx\n```\n"),
        // The language is the first word, as for a fence.
        (
            "<pre lang=\"rust extra\">x</pre>\n",
            "```rust extra\nx\n```\n",
        ),
        ("<pre lang=\" rust \">x</pre>\n", "```rust\nx\n```\n"),
        (
            "<pre lang=\"mermaid\">a-->b</pre>\n",
            "```mermaid\na-->b\n```\n",
        ),
    ] {
        assert_eq!(parse(html).blocks, parse(fence).blocks, "{html:?}");
    }
}

#[test]
fn an_html_pre_keeps_its_line() {
    assert_eq!(code_lines(&parse("Text\n\n<pre>x</pre>\n")), [3]);
    assert_eq!(
        parse("Text\n\n<pre>x</pre>\n").blocks,
        vec![
            Block::Paragraph(vec![text("Text")]),
            Block::CodeBlock {
                language: None,
                code: "x\n".into(),
                whole_file: false,
            },
        ]
    );
}

#[test]
fn keeps_other_html_around_a_pre_as_source() {
    // The cases with HTML after the `</pre>` in its block (K5) and a `<pre>`
    // never closed (P2, a row of `html/tests/rows.rs`) read otherwise since the
    // tree of HTML.
    for html in [
        "<pre><span>x</span></pre>\n",
        "<pre><code><span>x</span></code></pre>\n",
        "<pre>x<!-- c --></pre>\n",
        "<pre><code>x</pre>\n",
        "<pre></pre>\n",
        "<pre><code></code></pre>\n",
        "<pre>\n\n</pre>\n",
        "<pre> </pre>\n",
        "<pre><code>\n</code></pre>\n",
        "<pre>a < b</pre>\n",
        "<pre>Vec<T></pre>\n",
        "<pre><code>x</code>y</pre>\n",
    ] {
        match parse(html).blocks.as_slice() {
            [Block::Html(source)] => assert_eq!(source, html),
            blocks => panic!("{html:?}: {blocks:?}"),
        }
    }
}

#[test]
fn reads_an_html_pre_in_a_list_item() {
    let document = parse("- item\n\n  <pre><code class=\"language-sh\">ls\n  </code></pre>\n");
    let [Block::List(list)] = document.blocks.as_slice() else {
        panic!("{:?}", document.blocks);
    };
    assert_eq!(
        list.items[0].blocks,
        vec![
            Block::Paragraph(vec![text("item")]),
            Block::CodeBlock {
                language: Some("sh".into()),
                code: "ls\n".into(),
                whole_file: false,
            },
        ]
    );
}

#[test]
fn reads_a_heading_and_a_pre_in_the_html_of_a_details_block() {
    assert_eq!(
        parse("<details>\n<summary>S</summary>\n<pre>x</pre>\n</details>\n").blocks,
        vec![Block::Details {
            summary: vec![text("S")],
            blocks: vec![Block::CodeBlock {
                language: None,
                code: "x\n".into(),
                whole_file: false,
            }],
        }]
    );
    assert_eq!(
        parse("<details><summary>S</summary><h2>T <i>u</i></h2></details>\n").blocks,
        vec![Block::Details {
            summary: vec![text("S")],
            blocks: vec![heading(
                2,
                vec![text("T "), Inline::Emphasis(vec![text("u")])]
            )],
        }]
    );
    // `<p>a <pre>x</pre></p>` in a details was source here; it is read since
    // the tree of HTML (P1, a row of `html/tests/rows.rs`).
}

/// HTML after the end tag of a heading or a `<pre>` in its block is read
/// after it, as a browser reads it (K5, read by the tree of HTML: before it,
/// the block stayed source).
#[test]
fn the_html_after_a_heading_or_a_pre_in_its_block_is_read_after_it() {
    let code = |code: &str| Block::CodeBlock {
        language: None,
        code: code.into(),
        whole_file: false,
    };
    let cases = [
        (
            "<h2>a</h2>\n<h2>b</h2>\n",
            vec![heading(2, vec![text("a")]), heading(2, vec![text("b")])],
        ),
        (
            "<h2>a</h2>\ntext after\n",
            vec![
                heading(2, vec![text("a")]),
                Block::Paragraph(vec![text("text after")]),
            ],
        ),
        (
            "<pre>x</pre> trailing text\n",
            vec![code("x\n"), Block::Paragraph(vec![text("trailing text")])],
        ),
        (
            "<pre>x</pre><b>y</b>\n",
            vec![
                code("x\n"),
                Block::Paragraph(vec![Inline::Strong(vec![text("y")])]),
            ],
        ),
        ("<pre>x</pre><pre>y</pre>\n", vec![code("x\n"), code("y\n")]),
    ];
    for (html, blocks) in cases {
        assert_eq!(parse(html).blocks, blocks, "{html:?}");
    }
}

#[test]
fn reads_an_html_mark_as_marked_text() {
    assert_eq!(
        parse("Some <mark>marked *text*</mark>, <mark><kbd>A</kbd></mark>\n").blocks,
        vec![Block::Paragraph(vec![
            text("Some "),
            Inline::Mark(vec![text("marked "), Inline::Emphasis(vec![text("text")])]),
            text(", "),
            Inline::Mark(vec![Inline::Kbd(vec![text("A")])]),
        ])]
    );
}

#[test]
fn reads_an_html_sub_and_sup_as_scripts() {
    assert_eq!(
        parse("H<sub>2</sub>O and x<SUP>*n* + 1</SUP>\n").blocks,
        vec![Block::Paragraph(vec![
            text("H"),
            Inline::Subscript(vec![text("2")]),
            text("O and x"),
            Inline::Superscript(vec![Inline::Emphasis(vec![text("n")]), text(" + 1"),]),
        ])]
    );
    assert_eq!(
        parse("e<sup>x<sub>i</sub></sup>, a <sub>b\n").blocks,
        vec![Block::Paragraph(vec![
            text("e"),
            Inline::Superscript(vec![text("x"), Inline::Subscript(vec![text("i")])]),
            text(", a "),
            Inline::Html("<sub>".into()),
            text("b"),
        ])]
    );
}

fn paragraph(content: &str) -> Block {
    Block::Paragraph(vec![text(content)])
}

#[test]
fn turns_emoji_shortcodes_into_emoji() {
    assert_eq!(
        parse("I :rocket: it\n").blocks,
        vec![Block::Paragraph(vec![
            text("I "),
            text("\u{1F680}"),
            text(" it")
        ])]
    );
}

#[test]
fn turns_shortcodes_inside_inlines_into_emoji() {
    assert_eq!(
        parse("[:tada:](u) **:fire:** ~~:fire:~~ ![:rocket:](a.png)\n").blocks,
        vec![Block::Paragraph(vec![
            Inline::Link {
                url: "u".into(),
                title: None,
                content: vec![text("\u{1F389}")],
            },
            text(" "),
            Inline::Strong(vec![text("\u{1F525}")]),
            text(" "),
            Inline::Strikethrough(vec![text("\u{1F525}")]),
            text(" "),
            image("a.png", vec![text("\u{1F680}")]),
        ])]
    );
}

#[test]
fn keeps_unknown_shortcodes_and_code_as_written() {
    assert_eq!(
        parse("A :not_a_real_code: and :octocat: `:rocket:`\n").blocks,
        vec![Block::Paragraph(vec![
            text("A :not_a_real_code: and :octocat: "),
            Inline::Code(":rocket:".into()),
        ])]
    );
    assert_eq!(
        parse("```\n:rocket:\n```\n").blocks,
        vec![Block::CodeBlock {
            language: None,
            code: ":rocket:\n".into(),
            whole_file: false,
        }]
    );
}

#[test]
fn keeps_only_the_language_from_the_info_string() {
    let document = parse("```rust ignore\nfn main() {}\n```\n");
    assert_eq!(
        document.blocks,
        vec![Block::CodeBlock {
            language: Some("rust".into()),
            code: "fn main() {}\n".into(),
            whole_file: false,
        }]
    );
}

/// The lines the code blocks of `document` start on, by its table.
fn code_lines(document: &Document) -> Vec<usize> {
    (document.blocks().into_iter())
        .filter(|(_, block)| matches!(block, Block::CodeBlock { .. }))
        .filter_map(|(path, _)| document.places.line(&path))
        .collect()
}

#[test]
fn records_the_line_each_code_block_starts_on() {
    let source = "\
---
title: x
---
# Heading

```mermaid
graph TD
```

- item

  ```
  in a list
  ```

> ~~~
> quoted
> ~~~

    indented
";
    assert_eq!(code_lines(&parse(source)), [6, 12, 16, 20]);
    // Without front matter the lines are the same.
    assert_eq!(code_lines(&parse_with(source, false)), [6, 12, 16, 20]);
}

/// The lines of the blocks at `paths`.
fn lines_of(document: &Document, paths: &[&[usize]]) -> Vec<Option<usize>> {
    paths
        .iter()
        .map(|path| document.places.line(path))
        .collect()
}

#[test]
fn top_level_blocks_know_their_lines() {
    let document = parse("# Title\n\nOne\ntwo\n\n---\n\n```\ncode\n```\n");
    assert_eq!(
        lines_of(&document, &[&[0], &[1], &[2], &[3]]),
        [Some(1), Some(3), Some(6), Some(8)]
    );
}

#[test]
fn nested_blocks_know_their_lines() {
    let source = "\
> Quote
>
> ```
> code
> ```

- First

  Second paragraph
- Next

> [!NOTE]
> Alert text
";
    let document = parse(source);
    assert_eq!(
        lines_of(
            &document,
            &[
                &[0],
                &[0, 0],
                &[0, 1],
                &[1],
                &[1, 0, 0],
                &[1, 0, 1],
                &[1, 1, 0],
                &[2],
                &[2, 0],
            ]
        ),
        [
            Some(1),
            Some(1),
            Some(3),
            Some(7),
            Some(7),
            Some(9),
            Some(10),
            Some(12),
            Some(13)
        ]
    );
}

#[test]
fn lines_count_from_the_start_of_the_file_after_front_matter() {
    let document = parse("---\ntitle: x\n---\n# Heading\n\n- item\n\n  more\n");
    // The front matter is the first block, so the others move down one.
    assert_eq!(
        lines_of(&document, &[&[0], &[1], &[2], &[2, 0, 0], &[2, 0, 1]]),
        [Some(1), Some(4), Some(6), Some(6), Some(8)]
    );
    // Without front matter, the same text starts at the top.
    let document = parse_with("---\ntitle: x\n---\n# Heading\n", false);
    assert_eq!(document.places.line(&[0]), Some(1));
}

#[test]
fn the_lines_do_not_take_part_in_comparing_documents() {
    let document = parse("one\n\n\n\ntwo\n");
    let by_hand = Document::new(vec![
        Block::Paragraph(vec![text("one")]),
        Block::Paragraph(vec![text("two")]),
    ]);
    assert_eq!(document, by_hand);
    assert_eq!(by_hand.places.line(&[1]), None);
}

/// A formula block of `code`.
fn formula(code: &str) -> Block {
    Block::CodeBlock {
        language: Some("math".into()),
        code: code.into(),
        whole_file: false,
    }
}

#[test]
fn reads_dollar_display_math_as_a_formula_block() {
    let document = parse("$$x^2$$\n");
    assert_eq!(document.blocks, [formula("x^2\n")]);
    assert_eq!(code_lines(&document), [1]);
    let document = parse("Intro\n\n$$\n\\frac{a}{b}\n$$\n");
    assert_eq!(
        document.blocks,
        [paragraph("Intro"), formula("\\frac{a}{b}\n")]
    );
    assert_eq!(lines_of(&document, &[&[0], &[1]]), [Some(1), Some(3)]);
}

#[test]
fn a_math_code_block_is_a_formula_block() {
    assert_eq!(parse("```math\nx^2\n```\n").blocks, [formula("x^2\n")]);
}

#[test]
fn display_math_splits_the_paragraph_it_is_in() {
    let document = parse("Before\n$$ a + b $$\nafter *it*.\n");
    assert_eq!(
        document.blocks,
        [
            paragraph("Before"),
            formula("a + b\n"),
            Block::Paragraph(vec![
                text("after "),
                Inline::Emphasis(vec![text("it")]),
                text("."),
            ]),
        ]
    );
    assert_eq!(
        lines_of(&document, &[&[0], &[1], &[2]]),
        [Some(1), Some(2), Some(3)]
    );
}

#[test]
fn display_math_in_a_list_item_or_a_quote_is_a_formula_block() {
    let document = parse("- Item\n\n  $$\n  x\n  $$\n\n> $$y$$\n");
    let [Block::List(list), Block::BlockQuote(quote)] = document.blocks.as_slice() else {
        panic!("{:?}", document.blocks);
    };
    assert_eq!(list.items[0].blocks, [paragraph("Item"), formula("x\n")]);
    assert_eq!(quote, &[formula("y\n")]);
    assert_eq!(code_lines(&document), [3, 7]);
}

#[test]
fn unterminated_display_math_stays_text() {
    assert_eq!(parse("$$x^2\n").blocks, [paragraph("$$x^2")]);
}

#[test]
fn empty_display_math_stays_text() {
    assert_eq!(parse("$$ $$\n").blocks, [paragraph("$$ $$")]);
    assert_eq!(
        parse("$$\n$$\n").blocks,
        [Block::Paragraph(vec![
            text("$$"),
            Inline::SoftBreak,
            text("$$")
        ])]
    );
    assert_eq!(parse("a $$ $$ b\n").blocks, [paragraph("a $$ $$ b")]);
}

/// The blocks of `source` parsed as before kiri read math.
fn without_math(source: &str) -> Vec<Block> {
    let arena = Arena::new();
    let root = parse_document(&arena, source, &options_without_math());
    blocks(root, &mut Unknown::default())
        .into_iter()
        .map(|(block, _)| block)
        .collect()
}

#[test]
fn display_math_in_headings_cells_and_links_stays_text() {
    // Only a paragraph is split at a formula.
    for source in [
        "# A $$x$$ b\n",
        "| a |\n|---|\n| $$x$$ |\n",
        "*a $$x$$ b*\n",
        "[a $$x$$ b](u)\n",
    ] {
        assert_eq!(parse(source).blocks, without_math(source), "{source}");
    }
}

fn inline_formula(source: &str, written: Vec<Inline>) -> Inline {
    Inline::Formula {
        source: source.to_owned(),
        written,
    }
}

#[test]
fn reads_inline_dollar_math_as_a_formula() {
    assert_eq!(
        parse("Let $x^2$ be one.\n").blocks,
        [Block::Paragraph(vec![
            text("Let "),
            inline_formula("x^2", vec![text("$x^2$")]),
            text(" be one."),
        ])]
    );
    // The backtick form GitHub has for formulas with Markdown in them.
    assert_eq!(
        parse("A $`a_1`$ b.\n").blocks,
        [Block::Paragraph(vec![
            text("A "),
            inline_formula(
                "a_1",
                vec![text("$"), Inline::Code("a_1".into()), text("$")]
            ),
            text(" b."),
        ])]
    );
}

#[test]
fn a_formula_keeps_what_it_reads_as_without_math() {
    assert_eq!(
        parse("A $*b*$ c.\n").blocks,
        [Block::Paragraph(vec![
            text("A "),
            inline_formula(
                "*b*",
                vec![text("$"), Inline::Emphasis(vec![text("b")]), text("$")]
            ),
            text(" c."),
        ])]
    );
}

#[test]
fn dollars_that_are_not_math_by_githubs_rules_stay_text() {
    // GitHub opens a formula at a `$` followed by no space and closes it
    // at one preceded by no space and followed by no digit.
    for source in [
        "Cost $5 and $10 today.",
        "A $ x$ b.",
        "A $x $ b.",
        "A $x$5 b.",
        "A $5 b.",
        "Costs 5$ and 6$.",
        "A \\$x$ b.",
        "A `$x$` b.",
    ] {
        let blocks = parse(source).blocks;
        assert!(
            matches!(blocks.as_slice(), [Block::Paragraph(content)]
                if !content.iter().any(|i| matches!(i, Inline::Formula { .. }))),
            "{source}: {blocks:?}"
        );
    }
    // By the same rules two variables can be a formula, as on GitHub.
    assert_eq!(
        parse("$HOME/$USER\n").blocks,
        [Block::Paragraph(vec![
            inline_formula("HOME/", vec![text("$HOME/$")]),
            text("USER"),
        ])]
    );
    assert_eq!(
        parse("Cost $5 and $10 today.\n").blocks,
        [paragraph("Cost $5 and $10 today.")]
    );
}

#[test]
fn inline_math_in_a_quote_or_a_link_is_a_formula() {
    assert_eq!(
        parse("[a $x$](u)\n").blocks,
        [Block::Paragraph(vec![Inline::Link {
            url: "u".into(),
            title: None,
            content: vec![text("a "), inline_formula("x", vec![text("$x$")])],
        }])]
    );
}

/// The source text of the block at `path` in the document of `source`, and
/// how well it says the block.
fn written(source: &str, path: &[usize]) -> (String, Extent) {
    let document = parse(source);
    let place = document
        .places
        .get(path)
        .unwrap_or_else(|| panic!("{path:?} has no place in {source:?}"));
    let text = source
        .get(place.bytes.clone())
        .unwrap_or_else(|| panic!("{:?} is not text of {source:?}", place.bytes));
    (text.to_owned(), place.extent)
}

fn exact(text: &str) -> (String, Extent) {
    (text.to_owned(), Extent::Exact)
}

fn inside(text: &str) -> (String, Extent) {
    (text.to_owned(), Extent::Inside)
}

#[test]
fn a_block_has_the_bytes_it_was_written_in() {
    let source = "# Title\n\nOne\ntwo\n\n---\n\n```\ncode\n```\n";
    assert_eq!(written(source, &[0]), exact("# Title"));
    assert_eq!(written(source, &[1]), exact("One\ntwo"));
    assert_eq!(written(source, &[2]), exact("---"));
    assert_eq!(written(source, &[3]), exact("```\ncode\n```"));
}

#[test]
fn bytes_count_bytes_and_not_characters() {
    let source = "# ä好\n\nä好 text\n\n```\n好\n```\n";
    assert_eq!(written(source, &[0]), exact("# ä好"));
    assert_eq!(written(source, &[1]), exact("ä好 text"));
    assert_eq!(written(source, &[2]), exact("```\n好\n```"));
}

#[test]
fn front_matter_is_the_first_bytes_and_moves_the_blocks_after_it() {
    let source = "---\ntitle: ä\n---\n# Heading\n\ntext\n";
    assert_eq!(written(source, &[0]), exact("---\ntitle: ä\n---"));
    assert_eq!(written(source, &[1]), exact("# Heading"));
    assert_eq!(written(source, &[2]), exact("text"));
    let document = parse(source);
    assert_eq!(document.places.line(&[0]), Some(1));
    assert_eq!(document.places.line(&[1]), Some(4));
    // Not read as front matter, it is the blocks it looks like.
    let document = parse_with(source, false);
    assert_eq!(document.places.line(&[0]), Some(1));
}

#[test]
fn a_block_in_a_quote_holds_the_quote_marks_of_its_later_lines() {
    let source = "> - item\n>\n>   ```\n>   code\n>   ```\n";
    let document = parse(source);
    let paths: Vec<_> = document
        .blocks()
        .into_iter()
        .map(|(path, _)| path)
        .collect();
    assert_eq!(
        paths,
        [vec![0], vec![0, 0], vec![0, 0, 0, 0], vec![0, 0, 0, 1]]
    );
    assert_eq!(written(source, &[0]).1, Extent::Exact);
    assert_eq!(written(source, &[0, 0, 0, 0]), exact("item"));
    // The bytes say where the block is in the file, not what its text is.
    assert_eq!(
        written(source, &[0, 0, 0, 1]),
        exact("```\n>   code\n>   ```")
    );
    assert_eq!(document.places.line(&[0, 0, 0, 1]), Some(3));
}

#[test]
fn a_list_ends_where_its_last_line_does_when_comrak_ends_it_in_the_next_line() {
    let source = "- a\n\n- b\n\ntext\n";
    let (list, extent) = written(source, &[0]);
    assert_eq!(extent, Extent::Exact);
    assert!(list.starts_with("- a") && list.ends_with('b'), "{list:?}");
    assert_eq!(written(source, &[1]), exact("text"));
}

#[test]
fn the_pieces_of_a_paragraph_that_display_math_splits_have_all_of_it() {
    let source = "Before\n$$ a $$\nafter *it*.\n\nNext\n";
    let whole = "Before\n$$ a $$\nafter *it*.";
    for path in [[0], [1], [2]] {
        assert_eq!(written(source, &path), inside(whole), "{path:?}");
    }
    assert_eq!(written(source, &[3]), exact("Next"));
}

#[test]
fn a_formula_block_in_a_fence_is_exact() {
    assert_eq!(
        written("```math\nx^2\n```\n", &[0]),
        exact("```math\nx^2\n```")
    );
}

#[test]
fn crlf_gives_the_same_lines_and_the_bytes_without_the_line_break() {
    let source = "# A\r\n\r\nb\r\nc\r\n\r\n- d\r\n\r\n  e\r\n";
    let document = parse(source);
    assert_eq!(document.places.line(&[1]), Some(3));
    assert_eq!(written(source, &[0]), exact("# A"));
    assert_eq!(written(source, &[1]), exact("b\r\nc"));
    let (list, _) = written(source, &[2]);
    assert!(list.starts_with("- d") && list.ends_with('e'), "{list:?}");
}

#[test]
fn a_lone_cr_gives_the_same_lines_and_the_bytes_without_the_line_break() {
    let source = "# A\r\rb\rc\r\r- d\r\r  e\r";
    let document = parse(source);
    assert_eq!(document.places.line(&[1]), Some(3));
    assert_eq!(written(source, &[0]), exact("# A"));
    assert_eq!(written(source, &[1]), exact("b\rc"));
    let (list, _) = written(source, &[2]);
    assert!(list.starts_with("- d") && list.ends_with('e'), "{list:?}");
}

#[test]
fn front_matter_with_lone_crs_leaves_the_places_of_the_blocks_after_it() {
    let source = "---\rtitle: x\r---\r\r# A\r\rb\rc\r";
    let document = parse(source);
    assert_eq!(written(source, &[0]), exact("---\rtitle: x\r---"));
    assert_eq!(written(source, &[1]), exact("# A"));
    assert_eq!(written(source, &[2]), exact("b\rc"));
    assert_eq!(document.places.line(&[1]), Some(5));
    assert_eq!(document.places.line(&[2]), Some(7));
}

#[test]
fn code_indented_with_a_tab_starts_after_the_tab() {
    let source = "text\n\n\tcode\n";
    assert_eq!(written(source, &[1]), exact("code"));
}

#[test]
fn a_whole_file_is_one_block_with_all_its_bytes() {
    for source in ["a\nb\n", "", "no break"] {
        for document in [code(source, None), file(source, None)] {
            assert_eq!(document.places.get(&[0]), Some(&Place::file(source.len())));
        }
    }
}

#[test]
fn a_whole_file_has_a_place_of_its_own_extent() {
    for source in ["a\nb\n", "\tcode", ""] {
        assert_eq!(Place::file(source.len()).extent, Extent::File, "{source:?}");
    }
    // A tab-indented code block that ends the source is no whole file.
    let document = parse("\tcode");
    let place = document.places.get(&[0]).expect("a place");
    assert_eq!(place.extent, Extent::Exact);
}

/// Every block of a fixture or an example has its place on its source: its
/// bytes, and its line among the lines of its bytes.
#[test]
fn every_block_of_a_fixture_or_an_example_has_its_place_on_its_source() {
    let mut seen = 0;
    for path in crate::testing::documents() {
        let source = std::fs::read_to_string(&path).unwrap();
        let document = parse(&source);
        for (at, block) in document.blocks() {
            let name = format!("{} at {at:?}", path.display());
            let place = document.places.get(&at).unwrap_or_else(|| panic!("{name}"));
            assert!(
                source.get(place.bytes.clone()).is_some(),
                "{name}: {place:?}"
            );
            assert!(
                !place.bytes.is_empty() || matches!(block, Block::Paragraph(_)),
                "{name}"
            );
            assert!(place.line >= 1, "{name}");
            let line_of = |byte: usize| source[..byte].matches('\n').count() + 1;
            assert!(
                (line_of(place.bytes.start)..=line_of(place.bytes.end)).contains(&place.line),
                "{name}: {place:?}"
            );
            seen += 1;
        }
    }
    assert!(seen > 100, "{seen}");
}

/// Top-level blocks whose source, cut out by its bytes, does not read as the
/// same block, each as `file#index (what)`, with why. An entry has to match
/// a block, or the test fails, so the list stays true.
const CUT_DIFFERENTLY: &[(&str, &str)] = &[
    (
        "S01-text.md#87 (paragraph)",
        "the anchor line before it was given to it, and its bytes do not hold that line",
    ),
    (
        "S01-text.md#113 (paragraph)",
        "a footnote reference in it reads as plain text without its note",
    ),
    (
        "S03a-tables.md#33 (table)",
        "its caption is a paragraph before it, read from the same bytes, so they read as two blocks",
    ),
    (
        "definition-lists.md#7 (paragraph)",
        "a footnote reference in it reads as plain text without its note",
    ),
    (
        "definition-lists.md#8 (definition list)",
        "a footnote reference in it reads as plain text without its note",
    ),
    (
        "footnotes.md#1 (paragraph)",
        "a footnote reference in it reads as plain text without its note",
    ),
    (
        "footnotes.md#2 (table)",
        "a footnote reference in it reads as plain text without its note",
    ),
    (
        "footnotes.md#3 (quote)",
        "a footnote reference in it reads as plain text without its note",
    ),
    (
        "html-tables.md#15 (table)",
        "its caption is a paragraph before it, read from the same bytes, so they read as two blocks",
    ),
];

/// A block that starts a document's source by its bytes alone reads as the
/// same block: the bytes of the block say all of it. Only top-level blocks
/// of `Extent::Exact` are cut: the bytes of a block inside another hold the
/// start of each of its lines (`> `, indentation), so they are not the
/// block's source alone, and the bytes of an `Extent::Inside` block are the
/// whole piece it was read from.
#[test]
fn a_top_level_block_cut_out_by_its_bytes_reads_as_the_same_block() {
    let mut cut = 0;
    let mut differ = Vec::new();
    for path in crate::testing::documents() {
        let source = std::fs::read_to_string(&path).unwrap();
        let document = parse(&source);
        for (index, block) in document.blocks.iter().enumerate() {
            let Some(place) = document.places.get(&[index]) else {
                continue;
            };
            if place.extent != Extent::Exact {
                continue;
            }
            let name = format!(
                "{}#{index} ({})",
                path.file_name().unwrap().to_string_lossy(),
                block.kind()
            );
            let reread = parse(&source[place.bytes.clone()]);
            cut += 1;
            if !same_block(&reread.blocks, block) {
                differ.push(name);
            }
        }
    }
    let expected: Vec<&str> = CUT_DIFFERENTLY.iter().map(|(name, _)| *name).collect();
    assert_eq!(differ, expected, "blocks that read differently when cut");
    assert!(cut > 300, "{cut}");
}

/// Whether `blocks` is `block` alone. The bytes of a place leave out the
/// line break that ends them, so an HTML block read from them lacks the one
/// the whole source gives it.
fn same_block(blocks: &[Block], block: &Block) -> bool {
    match (blocks, block) {
        ([Block::Html(cut)], Block::Html(whole)) => cut == whole.trim_end_matches(['\r', '\n']),
        _ => blocks == std::slice::from_ref(block),
    }
}

#[test]
fn a_link_keeps_its_title_and_one_without_has_none() {
    let title = |markdown: &str| match inlines_of(markdown).as_slice() {
        [Inline::Link { title, .. }] => title.clone(),
        other => panic!("not one link: {other:?}"),
    };
    assert_eq!(title("[a](u \"t\")\n").as_deref(), Some("t"));
    assert_eq!(title("[a](u 't')\n").as_deref(), Some("t"));
    assert_eq!(title("[a](u (t))\n").as_deref(), Some("t"));
    assert_eq!(title("[a](u)\n"), None);
    assert_eq!(title("[a](u \"\")\n"), None);
    assert_eq!(title("[a][r]\n\n[r]: u \"t\"\n").as_deref(), Some("t"));
    // White space folds to one space, and only white space is no title.
    assert_eq!(
        title("[a](u \"The first\none\")\n").as_deref(),
        Some("The first one")
    );
    assert_eq!(title("[a](u \"  a \t b  \")\n").as_deref(), Some("a b"));
    assert_eq!(title("[a](u \" \n \")\n"), None);
}

#[test]
fn an_html_link_round_an_image_has_no_title() {
    let blocks = parse("<a href=\"u\" title=\"t\"><img src=\"a.png\"></a>\n").blocks;
    match blocks.as_slice() {
        [Block::Paragraph(inlines)] => match inlines.as_slice() {
            [Inline::Link { title, .. }] => assert_eq!(*title, None),
            other => panic!("not one link: {other:?}"),
        },
        other => panic!("not one paragraph: {other:?}"),
    }
}

#[test]
fn comrak_gives_a_line_feed_for_a_lone_cr_in_an_html_block() {
    // So the lines of an HTML block's literal are found by its `\n`.
    let source = "<div>\ra\rb\r</div>\r\rafter\r";
    let arena = Arena::new();
    let root = parse_document(&arena, source, &options());
    let html = (root.children())
        .find_map(|node| match &node.data().value {
            NodeValue::HtmlBlock(block) => Some(block.literal.clone()),
            _ => None,
        })
        .expect("an html block");
    assert_eq!(html, "<div>\na\nb\n</div>\n");
}

#[test]
fn comrak_gives_a_line_feed_for_a_crlf_in_a_code_block_and_an_html_block() {
    // comrak 1.x normalises the line ending in the text of these blocks;
    // 0.59 kept the carriage return. The layout is the same either way.
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/crlf.md"),
    )
    .unwrap();
    assert!(source.contains("\r\n"));
    let document = parse(&source);
    let blocks = document.blocks();
    let code = blocks
        .iter()
        .find_map(|(_, block)| match block {
            Block::CodeBlock { code, .. } => Some(code.to_string()),
            _ => None,
        })
        .expect("a code block");
    assert_eq!(code, "first line\nsecond\tline\n");
    // The HTML block as comrak gives it: kiri reads its `<div>` since the tree
    // of HTML, so it is no block of source.
    let arena = Arena::new();
    let root = parse_document(&arena, &source, &options());
    let html = (root.children())
        .find_map(|node| match &node.data().value {
            NodeValue::HtmlBlock(block) => Some(block.literal.clone()),
            _ => None,
        })
        .expect("an html block");
    assert!(!html.contains('\r'), "{html:?}");
}

// The tests below pin behaviour that comes from comrak 1.2.0, so that a later
// release cannot change it unnoticed.

#[test]
fn inline_math_keeps_a_line_ending_in_its_source() {
    assert_eq!(
        parse("Inline $a % c\nb$ end\n").blocks,
        [Block::Paragraph(vec![
            text("Inline "),
            inline_formula(
                "a % c\nb",
                vec![text("$a % c"), Inline::SoftBreak, text("b$")]
            ),
            text(" end"),
        ])]
    );
}

#[test]
fn an_escaped_backslash_does_not_escape_the_closing_dollar() {
    // `$a\\$ b$`: the formula is `a\\`, and ` b$` is text.
    assert_eq!(
        parse("$a\\\\$ b$\n").blocks,
        [Block::Paragraph(vec![
            inline_formula("a\\\\", vec![text("$a\\$")]),
            text(" b$"),
        ])]
    );
}

#[test]
fn an_alert_marker_right_after_the_quote_mark_is_an_alert() {
    assert_eq!(
        parse(">[!note]\n>text\n").blocks,
        [Block::Alert {
            kind: AlertKind::Note,
            title: None,
            blocks: vec![paragraph("text")],
        }]
    );
}

/// How many lists lie inside each other in `blocks`, and the text of the
/// deepest paragraph.
fn list_depth(blocks: &[Block]) -> (usize, String) {
    let mut deepest = (0, String::new());
    for block in blocks {
        match block {
            Block::List(list) => {
                for item in &list.items {
                    let (depth, text) = list_depth(&item.blocks);
                    if depth + 1 > deepest.0 {
                        deepest = (depth + 1, text);
                    }
                }
            }
            Block::Paragraph(content) if deepest.0 == 0 => {
                deepest.1 = plain(content);
            }
            _ => {}
        }
    }
    deepest
}

#[test]
fn lists_nest_50_levels_deep_and_deeper_markers_are_text() {
    let nested = |levels: usize| {
        (0..levels)
            .map(|level| format!("{}- x{level}\n", "  ".repeat(level)))
            .collect::<String>()
    };
    let (depth, last) = list_depth(&parse(&nested(50)).blocks);
    assert_eq!((depth, last.as_str()), (50, "x49"));
    // The 51st marker is no list: it is text in the 50th item.
    let (depth, last) = list_depth(&parse(&nested(51)).blocks);
    assert_eq!(depth, 50);
    assert!(last.contains("- x50"), "{last:?}");
    let (depth, _) = list_depth(&parse(&nested(100)).blocks);
    assert_eq!(depth, 50);
}

#[test]
fn an_html_link_around_text_is_a_link_and_u_is_underlined_text() {
    assert_eq!(
        inlines_of("go <a href=\"https://x.example/a\">to <b>there</b></a> now\n"),
        vec![
            text("go "),
            Inline::Link {
                url: "https://x.example/a".into(),
                title: None,
                content: vec![text("to "), Inline::Strong(vec![text("there")])],
            },
            text(" now"),
        ]
    );
    // `<u>` is a phrase at the level "all" only: at GitHub's, which is the
    // default, its tags stay.
    assert_eq!(
        inlines_of("a <u>b</u> c\n"),
        vec![
            text("a "),
            Inline::Html("<u>".into()),
            text("b"),
            Inline::Html("</u>".into()),
            text(" c"),
        ]
    );
    assert_eq!(
        match parse_all("a <u>b</u> c\n").blocks.as_slice() {
            [Block::Paragraph(inlines)] => inlines.clone(),
            blocks => panic!("not one paragraph: {blocks:?}"),
        },
        vec![text("a "), Inline::Underline(vec![text("b")]), text(" c")]
    );
}

#[test]
fn the_end_tag_of_an_anchor_among_a_link_does_not_end_the_link() {
    // The `</a>` ends the `<a name>` before it, which names its place,
    // and it makes no link of the `<a href>` before it.
    let kept = inlines_of("<a href=\"u\">see <a name=\"x\"></a> here\n");
    assert!(
        !kept.iter().any(|i| matches!(i, Inline::Link { .. })),
        "{kept:?}"
    );
    assert!(kept.contains(&Inline::Anchor("x".into())), "{kept:?}");
}

#[test]
fn an_html_anchor_is_its_places_and_a_link_without_content_stays_html() {
    assert_eq!(
        inlines_of("<a name=\"x\">y</a> <a href=\"z\"></a>\n"),
        [
            Inline::Anchor("x".into()),
            text("y"),
            text(" "),
            Inline::Html("<a href=\"z\">".into()),
            Inline::Html("</a>".into()),
        ]
    );
}

#[test]
fn an_empty_link_of_html_stays_its_tags_and_a_later_end_tag_does_not_end_it() {
    let html = |tag: &str| Inline::Html(tag.into());
    assert_eq!(
        inlines_of("<a href=\"x\"></a> hello </a>\n"),
        [
            html("<a href=\"x\">"),
            html("</a>"),
            text(" hello "),
            html("</a>"),
        ]
    );
    // A link after it is a link of its own.
    let kept = inlines_of("<a href=\"x\"></a> hello <a href=\"y\">more</a>\n");
    assert_eq!(
        &kept[..3],
        [html("<a href=\"x\">"), html("</a>"), text(" hello ")]
    );
    assert!(
        matches!(&kept[3], Inline::Link { url, .. } if url == "y"),
        "{kept:?}"
    );
}

/// Whether a paragraph of `source`, at the top or in a centred block, is a
/// lone image, as a backend that draws images asks for it.
fn lone_image_of(source: &str) -> bool {
    fn find(block: &Block) -> bool {
        match block {
            Block::Paragraph(content) => Inline::lone_image(content).is_some(),
            Block::Centered(inner) => inner.iter().any(find),
            _ => false,
        }
    }
    parse(source).blocks.iter().any(find)
}

#[test]
fn an_image_stays_a_lone_image_with_anchors_before_it_or_after_it() {
    // An anchor before it is skipped, as before.
    assert!(lone_image_of("<a name=\"x\"></a>\n\n![logo](a.png)\n"));
    // After it, an anchor line that was given to the paragraph is skipped too.
    assert!(lone_image_of(
        "![logo](a.png)\n\n<a name=\"x\"></a>\n\n- item\n"
    ));
    assert!(lone_image_of(
        "<p align=\"center\"><img src=\"a.png\"></p>\n\n<a name=\"x\"></a>\n"
    ));
    // On the same line: intended, as the anchor before the image is.
    assert!(lone_image_of("![logo](a.png)<a name=\"x\"></a>\n"));
}

fn term(content: &str) -> Block {
    Block::Term(vec![text(content)])
}

fn definition_list(tight: bool, items: Vec<Vec<Block>>) -> Block {
    Block::DefinitionList(crate::typeset::model::DefinitionList {
        tight,
        items: (items.into_iter())
            .map(|blocks| ListItem {
                checked: None,
                blocks,
            })
            .collect(),
    })
}

#[test]
fn a_term_and_its_definition_are_a_definition_list_with_the_term_as_the_first_block_of_its_item() {
    let document = parse("Apple\n: A fruit.\n");
    assert_eq!(
        document.blocks,
        [definition_list(
            true,
            vec![vec![term("Apple"), paragraph("A fruit.")]]
        )]
    );
}

#[test]
fn the_fixture_of_definition_lists_is_read_as_definition_lists_and_the_colons_in_text_stay_text() {
    let source = std::fs::read_to_string("tests/fixtures/definition-lists.md").unwrap();
    let document = parse(&source);
    let lists: Vec<&Block> = (document.blocks())
        .into_iter()
        .map(|(_, block)| block)
        .filter(|block| matches!(block, Block::DefinitionList(_)))
        .collect();
    // Apple; Bean and Sweet pea; Fruit; the marked-up term; the quoted one;
    // the one in a list item; Cherry and Plum, whose list is loose.
    assert_eq!(lists.len(), 7, "{lists:#?}");
    let Block::DefinitionList(beans) = lists[1] else {
        unreachable!()
    };
    assert!(beans.tight);
    let Block::DefinitionList(cherries) = lists[6] else {
        unreachable!()
    };
    assert_eq!(cherries.items.len(), 2, "{cherries:#?}");
    assert!(!cherries.tight);
    // The second definition of Bean is in its item, and the term of two
    // lines is one term.
    assert_eq!(beans.items.len(), 2, "{beans:#?}");
    assert_eq!(beans.items[0].blocks.len(), 3, "{beans:#?}");
    assert_eq!(
        beans.items[1].blocks[0],
        Block::Term(vec![
            text("Sweet pea"),
            Inline::SoftBreak,
            text("Lathyrus odoratus")
        ])
    );
    // The colons in text stay text.
    let texts: Vec<String> = (document.blocks.iter())
        .filter_map(|block| match block {
            Block::Paragraph(content) => Some(plain(content)),
            _ => None,
        })
        .collect();
    assert!(
        texts.iter().any(|t| t.starts_with("Colons in text")),
        "{texts:?}"
    );
    assert!(texts.iter().any(|t| t.starts_with(": a line")), "{texts:?}");
}

fn parse_hiding(source: &str) -> Document {
    let options = ParseOptions {
        html_tags: HtmlTags::Hide,
        ..ParseOptions::default()
    };
    parse_with_warnings(source, &options).0
}

#[test]
fn two_definitions_of_a_term_are_one_item_with_one_term_and_each_block_has_its_place() {
    let document = parse("T\n: one\n: two\n");
    assert_eq!(
        document.blocks,
        [definition_list(
            true,
            vec![vec![term("T"), paragraph("one"), paragraph("two")]]
        )]
    );
    // The blocks keep the lines they were written on, so the one after the
    // merge is not shifted to the line of the one before.
    let line = |path: &[usize]| document.places.line(path);
    assert_eq!(line(&[0]), Some(1));
    assert_eq!(line(&[0, 0, 0]), Some(1));
    assert_eq!(line(&[0, 0, 1]), Some(2));
    assert_eq!(line(&[0, 0, 2]), Some(3));
}

#[test]
fn a_term_over_two_lines_is_one_term() {
    let document = parse("A\nB\n: def\n");
    assert_eq!(
        document.blocks,
        [definition_list(
            true,
            vec![vec![
                Block::Term(vec![text("A"), Inline::SoftBreak, text("B")]),
                paragraph("def")
            ]]
        )]
    );
}

#[test]
fn a_definition_holds_a_paragraph_a_list_and_a_code_block() {
    let document = parse("T\n: - a\n  - b\n\n  After the list.\n\n  ```\n  code\n  ```\n");
    let Block::DefinitionList(list) = &document.blocks[0] else {
        panic!("{:?}", document.blocks);
    };
    let kinds: Vec<&str> = list.items[0].blocks.iter().map(Block::kind).collect();
    assert_eq!(kinds, ["term", "list", "paragraph", "code block"]);
    // Two blocks in a definition make the list loose.
    assert!(!list.tight);
}

#[test]
fn a_list_is_tight_when_every_definition_follows_its_term_at_once() {
    // The items and whether the list is tight, of the list that `source` is.
    let read = |source: &str| match &parse(source).blocks[0] {
        Block::DefinitionList(list) => (list.items.len(), list.tight),
        other => panic!("{source:?}: {other:?}"),
    };
    // A blank line before each term is needed; the definition at once after
    // its term: tight.
    assert_eq!(read("A\n: one\n\nB\n: two\n"), (2, true));
    // A blank line between a term and its definition: loose.
    assert_eq!(read("A\n\n: one\n\nB\n\n: two\n"), (2, false));
    // One loose item among tight ones.
    assert_eq!(read("A\n: one\n\nB\n\n: two\n\nC\n: three\n"), (3, false));
    // A term straight after a definition is more of that definition: one item.
    assert_eq!(read("A\n: one\nB\n: two\n"), (1, true));
    // Two blocks in one definition: loose.
    assert_eq!(read("A\n: one\n\n  more\n\nB\n: two\n"), (2, false));
    // A blank line between two definitions of one term.
    assert_eq!(read("A\n: one\n\n: two\n\nB\n: three\n").0, 2);
}

#[test]
fn a_term_has_inline_markup_and_a_footnote_reference() {
    let document = parse("*a* `b`[^1]\n: x\n\n[^1]: n\n");
    let Block::DefinitionList(list) = &document.blocks[0] else {
        panic!("{:?}", document.blocks);
    };
    let Block::Term(content) = &list.items[0].blocks[0] else {
        panic!("{list:?}");
    };
    assert!(matches!(content[0], Inline::Emphasis(_)), "{content:?}");
    assert!(content.contains(&Inline::Code("b".into())), "{content:?}");
    assert!(
        matches!(content.last(), Some(Inline::Superscript(_))),
        "{content:?}"
    );
    // The note is after the list.
    assert!(matches!(&document.blocks[2], Block::List(list) if list.footnotes));
}

#[test]
fn a_definition_list_is_read_inside_a_quote_and_a_list_item() {
    let quote = parse("> T\n> : d\n");
    let [Block::BlockQuote(inner)] = &quote.blocks[..] else {
        panic!("{:?}", quote.blocks);
    };
    assert_eq!(
        inner,
        &[definition_list(true, vec![vec![term("T"), paragraph("d")]])]
    );
    let item = parse("- a\n\n  T\n  : d\n");
    let [Block::List(list)] = &item.blocks[..] else {
        panic!("{:?}", item.blocks);
    };
    assert_eq!(
        list.items[0].blocks[1],
        definition_list(true, vec![vec![term("T"), paragraph("d")]])
    );
    // The places of the blocks in them follow the paths.
    assert_eq!(quote.places.line(&[0, 0, 0, 1]), Some(2));
    assert_eq!(item.places.line(&[0, 0, 1, 0, 1]), Some(4));
}

#[test]
fn a_definition_list_in_an_html_table_cell_keeps_the_table_as_source() {
    let source = "<table><tr><td><dl><dt>a</dt><dd>b</dd></dl></td></tr></table>\n";
    let document = parse(source);
    assert!(
        matches!(&document.blocks[..], [Block::Html(_)]),
        "{:?}",
        document.blocks
    );
}

#[test]
fn a_colon_in_text_is_no_definition_list() {
    for source in [
        "a: b\n",
        "Meet at 10:30\n",
        ": no term above\n",
        "# Heading\n: not a definition\n",
        "- item\n: after an item\n",
        "Term\n:no space\n",
    ] {
        let document = parse(source);
        let lists = (document.blocks().into_iter())
            .filter(|(_, block)| matches!(block, Block::DefinitionList(_)))
            .count();
        assert_eq!(lists, 0, "{source:?}: {:?}", document.blocks);
    }
}

#[test]
fn hiding_the_tags_leaves_out_an_item_whose_term_and_definitions_are_gone_and_keeps_the_rest() {
    // A term that hiding empties keeps its item while a definition is left.
    let document = parse_hiding("<u></u>\n: def\n");
    assert_eq!(
        document.blocks,
        [definition_list(
            true,
            vec![vec![Block::Term(Vec::new()), paragraph("def")]]
        )]
    );
    // Nothing left of an item: it goes, and the list when all its items do.
    assert_eq!(parse_hiding("<u></u>\n: <u></u>\n").blocks, []);
    let document = parse_hiding("<u></u>\n: <u></u>\n\nB\n: two\n");
    assert_eq!(
        document.blocks,
        [definition_list(
            true,
            vec![vec![term("B"), paragraph("two")]]
        )]
    );
    // A term that keeps its text keeps it when a tag kiri does not read is hidden.
    assert_eq!(
        parse_hiding("<foo>API</foo>\n: def\n").blocks,
        [definition_list(
            true,
            vec![vec![term("API"), paragraph("def")]]
        )]
    );
    // As written, an empty one stays: hiding takes out only what a tag held.
    let shown = parse("<u></u>\n: <u></u>\n");
    assert!(
        matches!(&shown.blocks[..], [Block::DefinitionList(_)]),
        "{:?}",
        shown.blocks
    );
}

#[test]
fn a_term_less_definition_after_a_hidden_term_goes_under_that_term() {
    let document = parse_hiding("T\n: one\n\n<foo></foo>\n:\n: b\n");
    assert_eq!(
        document.blocks,
        [definition_list(
            true,
            vec![
                vec![term("T"), paragraph("one")],
                vec![Block::Term(Vec::new()), paragraph("b")],
            ]
        )]
    );
}

#[test]
fn every_place_of_an_image_is_numbered_in_every_container() {
    // One image at each place a block or an inline can hold one.
    let source = "# ![a](a.gif)\n\n\
                  > ![a](a.gif)\n\n\
                  - ![a](a.gif)\n\n  - *![a](a.gif)* **![a](a.gif)** ~~![a](a.gif)~~\n\n\
                  | ![a](a.gif) |\n|---|\n| ![a](a.gif) |\n\n\
                  [![a](a.gif)](there)\n\n\
                  <img src=\"a.gif\">\n\n\
                  <kbd>![a](a.gif)</kbd> <mark>![a](a.gif)</mark> <sub>![a](a.gif)</sub> \
                  <sup>![a](a.gif)</sup> <ins>![a](a.gif)</ins>\n\n\
                  <details>\n<summary><img src=\"a.gif\"></summary>\n\n![a](a.gif)\n\n</details>\n\n\
                  <p align=\"center\"><img src=\"a.gif\"></p>\n\n\
                  term ![a](a.gif)\n\n: ![a](a.gif)\n\n\
                  > [!NOTE]\n> ![a](a.gif)\n\n\
                  a note[^1]\n\n[^1]: ![a](a.gif)\n";
    fn copies(inlines: &[Inline], out: &mut Vec<u16>) {
        for inline in inlines {
            match inline {
                Inline::Image(image) => out.push(image.copy),
                Inline::Emphasis(content)
                | Inline::Strong(content)
                | Inline::Strikethrough(content)
                | Inline::Kbd(content)
                | Inline::Mark(content)
                | Inline::Subscript(content)
                | Inline::Superscript(content)
                | Inline::Underline(content)
                | Inline::Link { content, .. } => copies(content, out),
                _ => {}
            }
        }
    }
    let document = parse(source);
    let mut numbers = Vec::new();
    for block in document.blocks.iter().flat_map(|block| block.inline_runs()) {
        copies(block, &mut numbers);
    }
    assert_eq!(
        numbers,
        (0..22).collect::<Vec<u16>>(),
        "{:#?}",
        document.blocks
    );
}
