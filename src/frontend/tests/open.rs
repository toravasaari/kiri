//! What a file is shown as, in the simulated frontend: Markdown by its
//! extension, any other text as it is, and standard input by its content.
//! The `*b*` in the samples is how the tests tell: Markdown shows it
//! emphasised, without the stars.

use std::io::Cursor;
use std::path::Path;

use crate::config::{Config, Environment, MarkdownFile, Options as Choices, choose};
use crate::frontend::open::{held_stream, parse_options, read_text};
use crate::frontend::sim::{Sim, fixed_theme, plain};
use crate::typeset::caps::Capabilities;
use crate::typeset::input::Input;
use crate::typeset::parse::{HtmlLevel, HtmlTags};

const STARRED: &str = "{\"a\": \"*b*\"}\n";

/// What kiri prints for `files` on a window of 40 columns, as text.
fn printed(sim: Sim, files: &[&str]) -> String {
    let ran = sim.kiri(files).quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    plain(&ran.out)
}

#[test]
fn standard_input_that_is_json_is_shown_as_text() {
    let shown = printed(Sim::new(40, 20).stdin(STARRED), &["-"]);
    assert!(shown.contains("{\"a\": \"*b*\"}"), "{shown:?}");
}

#[test]
fn standard_input_that_is_a_diff_is_shown_as_text() {
    let diff = "--- a/x\n+++ b/x\n@@ -1 +1 @@\n-*old*\n+*new*\n";
    let shown = printed(Sim::new(40, 20).stdin(diff), &["-"]);
    assert!(
        shown.contains("-*old*") && shown.contains("+*new*"),
        "{shown:?}"
    );
}

#[test]
fn standard_input_that_is_markdown_stays_markdown() {
    for source in [
        "# Title\n\n*b*\n",
        "---\ntitle: Notes\n---\n\n*b*\n",
        "<div align=\"center\">\n\n*b*\n\n</div>\n",
        "[x] done *b*\n",
    ] {
        let shown = printed(Sim::new(40, 20).stdin(source), &["-"]);
        assert!(
            shown.contains('b') && !shown.contains("*b*"),
            "{source:?}: {shown:?}"
        );
    }
}

#[test]
fn format_decides_for_standard_input_over_its_content() {
    let sim = Sim::new(40, 20).stdin(STARRED).format(Input::Markdown);
    let shown = printed(sim, &["-"]);
    assert!(!shown.contains("*b*"), "{shown:?}");
    let sim = Sim::new(40, 20).stdin("# Title\n*b*\n").format(Input::Text);
    let shown = printed(sim, &["-"]);
    assert!(
        shown.contains("# Title") && shown.contains("*b*"),
        "{shown:?}"
    );
}

#[test]
fn only_a_markdown_extension_makes_a_file_markdown() {
    let sim = || {
        let source = "# Title\n*b*\n";
        Sim::new(40, 20)
            .file("notes.md", source)
            .file("notes.yaml", source)
            .file("notes.txt", source)
            .file("LICENSE", source)
    };
    let shown = printed(sim(), &["notes.md"]);
    assert!(
        shown.contains("Title") && !shown.contains('#') && !shown.contains("*b*"),
        "{shown:?}"
    );
    for name in ["notes.yaml", "notes.txt", "LICENSE"] {
        let shown = printed(sim(), &[name]);
        assert!(
            shown.contains("# Title") && shown.contains("*b*"),
            "{name}: {shown:?}"
        );
    }
}

#[test]
fn a_file_whose_name_tells_nothing_is_told_by_its_content() {
    // Shown as text either way, so the stars stay.
    let shown = printed(Sim::new(40, 20).file("deploy", STARRED), &["deploy"]);
    assert!(shown.contains("*b*"), "{shown:?}");
}

#[test]
fn a_directory_shows_its_readme_without_an_extension_as_markdown() {
    let sim = Sim::new(40, 20).file("docs/README", "# Title\n*b*\n");
    let shown = printed(sim, &["docs"]);
    assert!(
        shown.contains("Title") && !shown.contains("*b*"),
        "{shown:?}"
    );
    // The same file given by its name is text.
    let sim = Sim::new(40, 20).file("docs/README", "# Title\n*b*\n");
    let shown = printed(sim, &["docs/README"]);
    assert!(
        shown.contains("# Title") && shown.contains("*b*"),
        "{shown:?}"
    );
}

/// The blocks that opening `source` as Markdown gives when the
/// configuration file sets the HTML level to `html`.
fn blocks_with(html: Option<HtmlLevel>, source: &str) -> Vec<crate::typeset::model::Block> {
    blocks_in(
        MarkdownFile {
            html,
            ..MarkdownFile::default()
        },
        source,
    )
}

/// The blocks that opening `source` as Markdown gives with the `[markdown]`
/// table `markdown` in the configuration file.
fn blocks_in(markdown: MarkdownFile, source: &str) -> Vec<crate::typeset::model::Block> {
    let config = Config {
        markdown,
        ..Config::default()
    };
    let settings =
        choose(&Choices::default(), &Environment::default(), &config).with_theme(fixed_theme());
    let (options, style) = parse_options(&settings);
    Input::Markdown
        .parse(source, Path::new("a.md"), &options, style, |_| {})
        .unwrap()
        .blocks
}

#[test]
fn the_html_level_of_the_settings_decides_what_html_is_read() {
    use crate::typeset::model::{Block, Inline};
    let source = "a <u>b</u> c\n";
    let underlined = |blocks: &[Block]| match blocks {
        [Block::Paragraph(inlines)] => {
            (inlines.iter()).any(|inline| matches!(inline, Inline::Underline(_)))
        }
        other => panic!("not one paragraph: {other:?}"),
    };
    assert!(
        !underlined(&blocks_with(None, source)),
        "the default is GitHub's"
    );
    assert!(!underlined(&blocks_with(Some(HtmlLevel::Github), source)));
    assert!(underlined(&blocks_with(Some(HtmlLevel::All), source)));
}

#[test]
fn the_html_tags_of_the_settings_decide_whether_tags_with_no_effect_show() {
    use crate::typeset::model::{Block, Inline};
    let source = "a <abbr>b</abbr> c\n\n</div>\n";
    let shown = |html_tags| {
        blocks_in(
            MarkdownFile {
                html_tags,
                ..MarkdownFile::default()
            },
            source,
        )
    };
    let dim = shown(None);
    assert_eq!(dim, shown(Some(HtmlTags::Dim)), "the default is dim");
    assert!(
        matches!(dim.as_slice(), [Block::Paragraph(inlines), Block::Html(tag)]
            if inlines.contains(&Inline::Html("<abbr>".into())) && tag.starts_with("</div>")),
        "{dim:?}"
    );
    let hidden = shown(Some(HtmlTags::Hide));
    assert!(
        matches!(hidden.as_slice(), [Block::Paragraph(inlines)] if inlines == &[Inline::Text("a b c".into())]),
        "{hidden:?}"
    );
}

#[test]
fn an_opened_view_loads_its_images_from_its_own_directory() {
    use crate::images::Source;
    use std::time::Duration;
    let caps = Capabilities {
        hyperlinks: true,
        ..Capabilities::kitty(50)
    };
    let pixels =
        || Source::Raster((image::RgbaImage::from_pixel(8, 8, image::Rgba([9; 4]))).into());
    let ran = Sim::new(50, 10)
        .caps(caps)
        .file("docs/a.md", "[go](sub/b.md)\n\n![top](top.png)\n")
        .file("docs/sub/b.md", "Other\n\n![near](near.png)\n")
        .settings(|settings| settings.paging = crate::session::settings::Paging::Always)
        .loads("top.png", Duration::from_millis(5), Ok(pixels()))
        .loads("near.png", Duration::from_millis(5), Ok(pixels()))
        .keys(300, "\t")
        .keys(600, "\r")
        .keys(1500, "q")
        .kiri(&["docs/a.md"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let base = |url: &str| (url.to_owned(), Path::new("docs").to_path_buf());
    let view = |url: &str| (url.to_owned(), Path::new("docs/sub").to_path_buf());
    assert!(ran.fetched.contains(&base("top.png")), "{:?}", ran.fetched);
    assert!(ran.fetched.contains(&view("near.png")), "{:?}", ran.fetched);
}

const STDIN_PATH: &str = "<stdin>";

#[test]
fn bytes_from_a_stream_is_held_whole_with_its_head() {
    let pdf = b"%PDF-1.4\n\xe2\xe3\xcf\xd3 binary\n%%EOF\n";
    let (head, rest) = pdf.split_at(9);
    let held = held_stream(
        head.to_vec(),
        &mut Cursor::new(rest),
        1024,
        Path::new(STDIN_PATH),
        false,
    );
    assert_eq!(held.as_deref(), Ok(&pdf[..]));
}

#[test]
fn a_stream_over_the_limit_is_refused_and_one_at_it_is_held() {
    let pdf = [b"%PDF-1.4\n".as_slice(), &[b'x'; 100]].concat();
    let (head, rest) = pdf.split_at(9);
    let limit = pdf.len() as u64;
    let path = Path::new(STDIN_PATH);
    let over = held_stream(
        head.to_vec(),
        &mut Cursor::new(rest),
        limit - 1,
        path,
        false,
    );
    assert!(over.is_err(), "{over:?}");
    let at = held_stream(head.to_vec(), &mut Cursor::new(rest), limit, path, false);
    assert_eq!(at.as_deref(), Ok(&pdf[..]));
    // The head alone over the limit is refused, too.
    let head_only = held_stream(head.to_vec(), &mut Cursor::new(b""), 3, path, false);
    assert!(head_only.is_err(), "{head_only:?}");
}

#[test]
fn the_error_of_a_stream_over_the_limit_names_standard_input_or_the_pipe() {
    let pdf = b"%PDF-1.4\nmore than the limit";
    let (head, rest) = pdf.split_at(9);
    let told = |path: &str, named: bool| {
        held_stream(
            head.to_vec(),
            &mut Cursor::new(rest),
            12,
            Path::new(path),
            named,
        )
        .unwrap_err()
    };
    assert_eq!(
        told(STDIN_PATH, false),
        "standard input is larger than 1 GB"
    );
    assert_eq!(told("/dev/fd/63", true), "/dev/fd/63: larger than 1 GB");
}

#[test]
fn text_over_its_limit_is_refused_and_text_with_no_limit_is_read_whole() {
    let path = Path::new(STDIN_PATH);
    let text = "# Title\nmore than the limit";
    let (head, rest) = text.as_bytes().split_at(4);
    let told = |limit: Option<u64>, named: bool| {
        read_text(head.to_vec(), &mut Cursor::new(rest), limit, path, named)
    };
    let limit = text.len() as u64;
    assert_eq!(told(Some(limit), false), Ok(Some(text.to_owned())));
    assert_eq!(
        told(Some(limit - 1), false),
        Err("standard input is larger than 1 GB".to_owned())
    );
    assert_eq!(
        told(Some(limit - 1), true),
        Err(format!("{STDIN_PATH}: larger than 1 GB"))
    );
    assert_eq!(told(None, false), Ok(Some(text.to_owned())));
    // Text that is not UTF-8 is still `None`, within the limit.
    let bad = read_text(vec![0xff], &mut Cursor::new(b"x"), Some(10), path, false);
    assert_eq!(bad, Ok(None));
}
