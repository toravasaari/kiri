use super::*;
use crate::typeset::driver::{Content, content, layout};
use crate::typeset::images::Placeholder;
use crate::typeset::inputs::FrontMatterStyle;
use crate::typeset::locate::Map;
use crate::typeset::model::{Block, Document};
use crate::typeset::parse::parse;
use crate::typeset::style::text;
use crate::typeset::theme::BarColor;

/// What `lay_out` returns for a layout with `inputs` of the document
/// numbered `number`, given the width of the text and its margin. The
/// keys of its images carry the same number.
pub(super) fn with_layout<T>(
    inputs: &Inputs,
    number: usize,
    lay_out: impl FnOnce(&Layout, usize, usize) -> T,
) -> T {
    with_layout_in(inputs, number, number, &mut Blocks::default(), lay_out)
}

#[test]
fn plain_headings_have_no_text_sizing() {
    let document = parse("# Kiri\n");
    let mut inputs = inputs();
    let sized = layout(&document, &inputs);
    assert!(sized.iter().any(|line| line.rows() > 1), "{sized:?}");
    inputs.headings = Headings::Plain;
    let lines = layout(&document, &inputs);
    assert!(lines.iter().all(|line| line.rows() == 1), "{lines:?}");
    let mut out = Vec::new();
    let sending = crate::present::adapter::Sending::default();
    crate::present::render::render(&document, &inputs, (&sending, &mut 0), &mut out).unwrap();
    let out = String::from_utf8(out).unwrap();
    assert!(!out.contains("\x1b]66;"), "{out:?}");
}

#[test]
fn a_raw_html_block_wraps_to_the_width_and_keeps_its_text() {
    let source = format!("<figure>\n  {}</figure>\n", "word ".repeat(30));
    let lines = layout(&parse(&source), &inputs());
    let texts: Vec<String> = lines.iter().map(|line| text(&line.spans)).collect();
    assert!(
        texts.iter().all(|line| line.chars().count() <= 60),
        "{texts:?}"
    );
    assert_eq!(texts.concat(), source.replace('\n', ""), "{texts:?}");
}

fn inputs() -> Inputs {
    Inputs::new(Capabilities::kitty(60))
}

/// The lines of a table laid out as text, 60 cells wide, without the space
/// that ends each.
fn table_lines(table: crate::typeset::model::Table) -> Vec<String> {
    let document = Document::new(vec![crate::typeset::model::Block::Table(table)]);
    let lines = layout(&document, &inputs());
    lines
        .iter()
        .map(|l| text(&l.spans).trim_end().to_owned())
        .collect()
}

fn texts_of(cells: &[&str]) -> Vec<Vec<crate::typeset::model::Inline>> {
    (cells.iter())
        .map(|cell| vec![crate::typeset::model::Inline::Text((*cell).to_owned())])
        .collect()
}

#[test]
fn a_table_with_a_header_row_has_a_rule_under_it() {
    use crate::typeset::model::{Alignment, Table};
    let table = Table::new(
        vec![Alignment::Left; 2],
        texts_of(&["a", "b"]),
        vec![texts_of(&["1", "2"])],
    );
    assert_eq!(
        table_lines(table),
        [
            "╭───┬───╮",
            "│ a │ b │",
            "├───┼───┤",
            "│ 1 │ 2 │",
            "╰───┴───╯"
        ]
    );
}

#[test]
fn a_table_without_a_header_row_has_none_and_no_rule_under_its_first_row() {
    use crate::typeset::model::{Alignment, Table};
    let table = Table::headerless(
        vec![Alignment::Left; 2],
        vec![texts_of(&["a", "b"]), texts_of(&["1", "2"])],
    );
    assert_eq!(
        table_lines(table),
        ["╭───┬───╮", "│ a │ b │", "│ 1 │ 2 │", "╰───┴───╯"]
    );
}

/// What each line of `source` laid out with `inputs` shows of an
/// image: its text when it shows none, and then the band drawn over
/// it, if any: how wide, how far in, and whether low or high in the
/// row.
fn shown(source: &str, inputs: &Inputs) -> Vec<String> {
    let lines = layout(&parse(source), inputs);
    (lines.iter())
        .map(|line| {
            let shown = match &line.image {
                Some(row) => {
                    let placement = &row.placement;
                    let size = placement.size;
                    let what = format!("{:?} {}", placement.shows, placement.key);
                    format!("{what} {}×{} row {}", size.columns, size.rows, row.row)
                }
                None => text(&line.spans).trim_end().to_owned(),
            };
            match line
                .loading
                .as_ref()
                .and_then(|loading| loading.band.as_ref())
            {
                Some(band) => {
                    let at = if band.low { "low" } else { "high" };
                    format!("{shown} [band {} at {} {at}]", band.columns, band.indent)
                }
                None => shown,
            }
        })
        .collect()
}

/// Inputs for kitty with cells of 10 × 20 pixels, a CSS pixel to a
/// pixel, and `key` loading with `placeholder` in its place.
fn loading(key: impl Into<ImageKey>, placeholder: Placeholder) -> Inputs {
    let mut inputs = Inputs::new(Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(60)
    });
    let key = inputs.drawn(key);
    inputs.images.wait(key, placeholder);
    inputs
}

/// The pixels of an image of `width` × `height`.
fn pixels(width: u32, height: u32) -> crate::typeset::images::Source {
    crate::typeset::images::Source::Raster((::image::RgbaImage::new(width, height)).into())
}

#[test]
fn an_image_that_loads_shows_its_old_image_at_its_size_and_the_band_in_the_blank_line_below() {
    let inputs = loading("a.png", Placeholder::Old(pixels(40, 30)));
    assert_eq!(
        shown("Above\n\n![a](a.png)\n\nBelow\n", &inputs),
        [
            "Above",
            "",
            "Placeholder a.png 4×2 row 0",
            "Placeholder a.png 4×2 row 1",
            " [band 4 at 2 high]",
            "Below",
        ]
    );
}

#[test]
fn a_terminal_that_places_no_band_gets_the_loading_data_and_no_band() {
    let source = "![a](a.png)\n\nBelow\n";
    let cells = Some((10, 20));
    let tmux = |caps: Capabilities| Capabilities {
        cell_pixels: cells,
        carrier: crate::typeset::caps::Carrier::tmux(),
        ..caps
    };
    let sixel = Capabilities::sixel(60);
    let terminals = [
        ("kitty", Capabilities::kitty(60), true),
        ("kitty under tmux", tmux(Capabilities::kitty(60)), false),
        ("sixel", sixel, false),
    ];
    for (name, caps, placed) in terminals {
        let caps = Capabilities {
            cell_pixels: cells,
            ..caps
        };
        let mut inputs = Inputs::new(caps);
        let key = inputs.drawn("a.png");
        inputs.images.wait(key, Placeholder::Old(pixels(40, 30)));
        let lines = layout(&parse(source), &inputs);
        let loading: Vec<_> = lines
            .iter()
            .filter_map(|line| line.loading.as_ref())
            .collect();
        // The order the images load in needs the key and the lines above
        // whether or not a band is drawn.
        assert_eq!(loading.len(), 1, "{name}");
        assert_eq!(loading[0].key, ImageKey::from("a.png"), "{name}");
        assert_eq!(loading[0].above, 2, "{name}");
        assert_eq!(loading[0].band.is_some(), placed, "{name}");
    }
}

#[test]
fn without_a_blank_line_below_the_band_goes_over_the_bottom_of_the_last_row() {
    let inputs = loading("a.png", Placeholder::Old(pixels(40, 30)));
    // At the end, and in a tight list, after the bullet.
    assert_eq!(
        shown("Above\n\n![a](a.png)\n", &inputs),
        [
            "Above",
            "",
            "Placeholder a.png 4×2 row 0",
            "Placeholder a.png 4×2 row 1 [band 4 at 2 low]",
        ]
    );
    let lines = shown("- ![a](a.png)\n- b\n", &inputs);
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(lines[1].ends_with("row 1 [band 4 at 4 low]"), "{lines:?}");
}

#[test]
fn a_placeholder_takes_the_size_the_old_image_had_and_the_new_block_asks_for() {
    let inputs = loading("a.png", Placeholder::Old(pixels(40, 30)));
    assert_eq!(
        shown("<img src=\"a.png\" width=\"80\">\n", &inputs),
        [
            "Placeholder a.png 8×3 row 0",
            "Placeholder a.png 8×3 row 1",
            "Placeholder a.png 8×3 row 2 [band 8 at 2 low]",
        ]
    );
}

#[test]
fn a_diagram_that_loads_without_a_size_stays_code_with_the_band_over_its_last_row() {
    let key = ImageKey::rendered("mermaid", "flowchart TD\n");
    let inputs = loading(key, Placeholder::Unsized);
    let lines = shown("```mermaid\nflowchart TD\n```\n", &inputs);
    assert!(
        lines.iter().any(|line| line.contains("flowchart TD")),
        "{lines:?}"
    );
    assert!(
        lines.last().unwrap().ends_with("[band 56 at 2 low]"),
        "{lines:?}"
    );
}

#[test]
fn an_image_that_loads_without_a_size_shows_its_alt_text_with_the_band_over_it() {
    let inputs = loading("a.png", Placeholder::Unsized);
    let lines = shown("![a picture](a.png)\n", &inputs);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("a picture"), "{lines:?}");
    assert!(lines[0].ends_with("[band 56 at 2 low]"), "{lines:?}");
}

/// The band in `lines`, where it is, which image it tells of and how
/// many lines above it show that.
fn band_of(lines: &[Line]) -> (usize, String, usize) {
    let (at, loading) = (lines.iter().enumerate())
        .find_map(|(at, line)| Some((at, line.loading.as_ref()?)))
        .expect("a band");
    (at, loading.key.to_string(), loading.above)
}

#[test]
fn a_band_tells_which_image_loads_and_the_lines_above_it_that_show_it() {
    let inputs = loading("a.png", Placeholder::Old(pixels(40, 30)));
    // On the blank line below the two rows of the image.
    let below = layout(&parse("Above\n\n![a](a.png)\n\nBelow\n"), &inputs);
    assert_eq!(band_of(&below), (4, "a.png".to_owned(), 2));
    // Over the last of them.
    let over = layout(&parse("Above\n\n![a](a.png)\n"), &inputs);
    assert_eq!(band_of(&over), (3, "a.png".to_owned(), 1));
    // A diagram's code, from its first line.
    let key = ImageKey::rendered("mermaid", "a\nb\n");
    let inputs = loading(key.clone(), Placeholder::Unsized);
    let code = layout(&parse("```mermaid\na\nb\n```\n"), &inputs);
    assert_eq!(
        band_of(&code),
        (code.len() - 1, key.to_string(), code.len() - 1)
    );
}

#[test]
fn a_box_of_rows_takes_those_rows_for_an_image_and_a_diagram() {
    let inputs = loading("a.png", Placeholder::Rows(3));
    assert_eq!(
        shown("<img src=\"a.png\" width=\"80\">\n", &inputs),
        [
            "Placeholder a.png 1×3 row 0",
            "Placeholder a.png 1×3 row 1",
            "Placeholder a.png 1×3 row 2 [band 1 at 2 low]",
        ]
    );
    let code = "flowchart TD\n  A --> B\n  B --> C\n  C --> D\n";
    let inputs = loading(ImageKey::rendered("mermaid", code), Placeholder::Rows(3));
    let lines = shown(&format!("```mermaid\n{code}```\n"), &inputs);
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(lines[0].starts_with("Placeholder mermaid"), "{lines:?}");
}

#[test]
fn an_image_that_failed_and_loads_again_shows_its_old_image_as_a_reload_does() {
    let source = "![a](a.png)\n";
    let mut failed = Inputs::new(Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(60)
    });
    // `insert` drops a placeholder, so the wait comes after it.
    failed.images.insert("a.png", Err(ImageError::Remote));
    failed
        .images
        .wait("a.png".into(), Placeholder::Old(pixels(40, 30)));
    let reloading = loading("a.png", Placeholder::Old(pixels(40, 30)));
    let lines = shown(source, &failed);
    assert_eq!(lines, shown(source, &reloading));
    assert!(lines[0].starts_with("Placeholder a.png 4×2"), "{lines:?}");
}

#[test]
fn nothing_tells_of_a_load_where_the_terminal_draws_no_images() {
    let mut inputs = Inputs::new(Capabilities::ansi(60));
    inputs
        .images
        .wait("a.png".into(), Placeholder::Old(pixels(40, 30)));
    let lines = shown("![a picture](a.png)\n", &inputs);
    assert_eq!(lines.len(), 1, "{lines:?}");
}

/// Inputs for kitty with cells of 10 × 20 pixels, a CSS pixel to a
/// pixel, and `key` loaded as `image`.
fn loaded(key: impl Into<ImageKey>, image: crate::typeset::images::Source) -> Inputs {
    let mut inputs = Inputs::new(Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(60)
    });
    let key = inputs.drawn(key);
    inputs.images.insert(key, Ok(image));
    inputs
}

/// Each line of `source` laid out with `inputs`, as its lead and
/// spans show, with a row of an image as how many cells it covers.
fn rows(source: &str, inputs: &Inputs) -> Vec<String> {
    rows_of(&parse(source), inputs)
}

/// `rows` for a document made by hand.
fn rows_of(document: &Document, inputs: &Inputs) -> Vec<String> {
    let lines = layout(document, inputs);
    (lines.iter())
        .map(|line| {
            let before = format!("{}{}", text(&line.lead), text(&line.spans));
            match &line.image {
                Some(row) => format!("{before}⟦{} cells⟧", row.placement.size.columns),
                None => before.trim_end().to_owned(),
            }
        })
        .collect()
}

#[test]
fn a_formula_is_centred_and_a_diagram_is_not() {
    // 4 cells in the 56 between the margins of 2.
    let formula = loaded(ImageKey::rendered("math", "x\n"), pixels(40, 20));
    assert_eq!(
        rows("$$x$$\n", &formula),
        [format!("{}⟦4 cells⟧", " ".repeat(2 + 26))]
    );
    let diagram = loaded(ImageKey::rendered("mermaid", "x\n"), pixels(40, 20));
    assert_eq!(rows("```mermaid\nx\n```\n", &diagram), ["  ⟦4 cells⟧"]);
    let image = loaded("a.png", pixels(40, 20));
    assert_eq!(rows("![a](a.png)\n", &image), ["  ⟦4 cells⟧"]);
}

#[test]
fn a_formula_is_centred_in_the_room_of_its_list_item_quote_or_alert() {
    let formula = || loaded(ImageKey::rendered("math", "x\n"), pixels(40, 20));
    // 4 cells in the 54 after the bullet.
    assert_eq!(
        rows("- $$x$$\n", &formula()),
        [format!("  • {}⟦4 cells⟧", " ".repeat(25))]
    );
    let quoted = rows("> $$x$$\n", &formula());
    assert_eq!(quoted.len(), 1, "{quoted:?}");
    assert!(
        quoted[0].ends_with(&format!("{}⟦4 cells⟧", " ".repeat(25))),
        "{quoted:?}"
    );
    let alert = rows("> [!NOTE]\n> $$x$$\n", &formula());
    assert!(
        alert
            .last()
            .unwrap()
            .ends_with(&format!("{}⟦4 cells⟧", " ".repeat(25))),
        "{alert:?}"
    );
}

#[test]
fn a_formula_wider_than_the_room_fills_it() {
    let formula = loaded(ImageKey::rendered("math", "x\n"), pixels(1000, 20));
    assert_eq!(rows("$$x$$\n", &formula), ["  ⟦56 cells⟧"]);
}

#[test]
fn a_formula_that_loads_is_centred_with_its_band() {
    let key = ImageKey::rendered("math", "x\n");
    let inputs = loading(key, Placeholder::Old(pixels(40, 20)));
    assert_eq!(
        shown("$$x$$\n\nBelow\n", &inputs),
        [
            "Placeholder math block 4×1 row 0",
            " [band 4 at 28 high]",
            "Below",
        ]
    );
}

/// The rule lines of `source` laid out with `inputs`, as the text they
/// show, indent and all.
fn rules(source: &str, inputs: &Inputs) -> Vec<String> {
    let lines = layout(&parse(source), inputs);
    (lines.iter())
        .map(|line| text(&line.lead) + &text(&line.spans))
        .filter(|line| line.contains('─'))
        .collect()
}

#[test]
fn a_heading_rule_and_a_thematic_break_are_as_wide_as_the_text_and_start_in_its_column() {
    // 60 cells with margins of 2: the text, and the rule with it, takes 56.
    let wanted = format!("  {}", "─".repeat(56));
    for source in ["# Kiri\n\ntext\n", "## Kiri\n\ntext\n"] {
        assert_eq!(
            rules(source, &inputs()),
            std::slice::from_ref(&wanted),
            "{source:?}"
        );
    }
    // So is a thematic break.
    assert_eq!(rules("---\n", &inputs()), [wanted]);
    // Without margins the text, and the rule, take the layout's width.
    let mut plain = inputs();
    plain.theme = plain.theme.without_margins();
    for source in ["# Kiri\n\ntext\n", "---\n"] {
        assert_eq!(rules(source, &plain), ["─".repeat(60)], "{source:?}");
    }
}

/// The cell widths of the rows of a header above the file `name`, laid out
/// with `inputs`: the rows before the text of the document.
fn header_widths(name: &str, inputs: &Inputs) -> Vec<usize> {
    use crate::typeset::model::File;
    let shown = [File {
        name: name.into(),
        document: parse("Text\n").into(),
    }];
    let stream = crate::typeset::driver::files(&shown, inputs);
    (stream.lines.iter())
        .take_while(|line| !text(&line.spans).contains("Text"))
        .map(|line| crate::typeset::wrap::width(&line.spans))
        // The blank line below the header is not part of it.
        .filter(|&width| width > 0)
        .collect()
}

#[test]
fn a_file_header_with_a_band_is_as_wide_as_the_window_not_the_text() {
    let mut inputs = Inputs::new(Capabilities::kitty(60));
    inputs.theme.file_header.background = BarColor::Color(Some(Color::Rgb(0x30, 0x30, 0x30)));
    inputs.theme.max_width = 30;
    let widths = header_widths("dir/a.md", &inputs);
    assert!(widths.len() >= 3, "{widths:?}");
    assert!(widths.iter().all(|&width| width == 60), "{widths:?}");
    // A long name wraps at the window's width, not the text's.
    let long = format!("dir/{}", "n".repeat(50));
    let widths = header_widths(&long, &inputs);
    assert_eq!(widths.len(), 3, "{widths:?}");
    assert!(widths.iter().all(|&width| width == 60), "{widths:?}");
}

/// Two files `names` laid out with `inputs` as a stream, and the map of
/// it.
fn headed(names: &[&str], inputs: &Inputs) -> (Vec<Line>, Map) {
    use crate::typeset::model::File;
    let shown: Vec<File> = (names.iter())
        .map(|name| File {
            name: (*name).into(),
            document: parse("Text\n").into(),
        })
        .collect();
    let stream = crate::typeset::driver::files(&shown, inputs);
    let map = Map::new(&stream.lines, &stream.blocks);
    (stream.lines, map)
}

fn banded(width: u16) -> Inputs {
    let mut inputs = Inputs::new(Capabilities::kitty(width));
    inputs.theme.file_header.background = BarColor::Color(Some(Color::Rgb(0x30, 0x30, 0x30)));
    inputs
}

#[test]
fn the_layout_records_the_lines_and_the_sticky_row_of_each_header() {
    let (lines, map) = headed(&["dir/a.md", "b.md"], &banded(60));
    let (rows, header) = map.header(0).expect("the first header");
    assert_eq!(rows, 0..3);
    assert_eq!((header.rows, header.name), (3, 1));
    // The sticky row is the name row, made by the same code.
    assert_eq!(header.sticky.spans, lines[1].spans);
    let (second, _) = map.header(1).expect("the second header");
    let start = lines
        .iter()
        .position(|line| text(&line.spans).contains("b.md"));
    assert_eq!(second.start, start.unwrap() - 1);
    assert_eq!(second.len(), 3);
    assert!(map.header(2).is_none());
}

#[test]
fn a_wrapped_name_has_more_lines_and_one_sticky_row() {
    let long = format!("dir/{}", "n".repeat(50));
    let (lines, map) = headed(&[&long], &banded(30));
    let (rows, header) = map.header(0).expect("a header");
    assert!(rows.len() > 3, "{rows:?}");
    assert_eq!((rows.len(), header.name), (header.rows, 1));
    let sticky = text(&header.sticky.spans);
    assert_eq!(crate::typeset::wrap::width(&header.sticky.spans), 30);
    // Cut from the left, the end of the name stays.
    assert!(
        sticky.contains("…") && sticky.trim_end().ends_with("nnnn"),
        "{sticky:?}"
    );
    assert!(!lines[rows].is_empty());
}

#[test]
fn a_sticky_name_keeps_the_files_own_name_and_cuts_the_directory() {
    let (_, map) = headed(&["some/long/directory/file.md"], &banded(24));
    let (_, header) = map.header(0).unwrap();
    let sticky = text(&header.sticky.spans);
    assert_eq!(crate::typeset::wrap::width(&header.sticky.spans), 24);
    assert!(sticky.starts_with("▌ "), "{sticky:?}");
    assert!(sticky.starts_with("▌ …"), "{sticky:?}");
    assert!(
        sticky.trim_end().ends_with("ng/directory/file.md"),
        "{sticky:?}"
    );
    let file = (header.sticky.spans.iter()).find(|span| span.text == "file.md");
    assert!(
        file.is_some_and(|span| span.style.bold),
        "{:?}",
        header.sticky
    );
    // Too narrow for the file's name: its end after `…`.
    let (_, map) = headed(&["some/file-with-a-long-name.md"], &banded(12));
    let sticky = text(&map.header(0).unwrap().1.sticky.spans);
    assert!(
        sticky.contains('…') && sticky.trim_end().ends_with("name.md"),
        "{sticky:?}"
    );
}

#[test]
fn an_unstyled_header_is_one_line_of_arrows_and_its_sticky_row_is_the_same() {
    let inputs = Inputs::new(Capabilities::plain(60));
    let (lines, map) = headed(&["dir/a.md", "b.md"], &inputs);
    let (rows, header) = map.header(0).expect("a header");
    assert_eq!((rows, header.name), (0..1, 0));
    assert_eq!(text(&lines[0].spans), "==> dir/a.md <==");
    assert_eq!(text(&header.sticky.spans), "==> dir/a.md <==");
}

#[test]
fn a_lone_document_has_no_header_record() {
    let stream = crate::typeset::driver::content(
        crate::typeset::driver::Content::Document(&parse("Text\n")),
        &banded(60),
    );
    let map = Map::new(&stream.lines, &stream.blocks);
    assert!(map.header(0).is_none());
}

#[test]
fn footnotes_are_drawn_after_the_text_as_a_rule_and_a_numbered_list_with_no_anchor_shown() {
    let lines = layout(&parse("A[^1] text.\n\n[^1]: The note.\n"), &inputs());
    let texts: Vec<String> = lines.iter().map(|line| text(&line.spans)).collect();
    let all = texts.join("\n");
    assert!(all.contains("[1] The note. \u{21a9}"), "{texts:?}");
    assert!(!all.contains("fn-1") && !all.contains("<a"), "{texts:?}");
    let note = texts.iter().position(|t| t.contains("The note.")).unwrap();
    let body = texts.iter().position(|t| t.contains("text.")).unwrap();
    assert!(note > body, "{texts:?}");
}

fn paragraph(text: &str) -> Block {
    Block::Paragraph(vec![Inline::Text(text.into())])
}

fn heading(level: u8, text: &str) -> Block {
    Block::Heading {
        level,
        content: vec![Inline::Text(text.into())],
        id: None,
    }
}

/// A document of the blocks in a centred wrapper.
fn centred(blocks: Vec<Block>) -> Document {
    Document::new(vec![Block::Centered(blocks)])
}

#[test]
fn the_lines_of_a_centred_paragraph_start_after_half_of_their_spare_room() {
    let words = "one two three four five six seven eight nine ten eleven twelve thirteen fourteen";
    let alone = rows_of(&Document::new(vec![paragraph(words)]), &inputs());
    let wrapped = rows_of(&centred(vec![paragraph(words)]), &inputs());
    assert!(alone.len() > 1, "{alone:?}");
    assert_eq!(wrapped.len(), alone.len());
    for (alone, wrapped) in alone.iter().zip(&wrapped) {
        // 56 cells between the margins of 2.
        let line = alone.trim_start();
        let pad = 2 + (56 - line.chars().count()) / 2;
        assert_eq!(wrapped, &format!("{}{line}", " ".repeat(pad)));
    }
}

#[test]
fn the_lines_of_a_centred_paragraph_with_breaks_are_as_wide_as_their_words() {
    let source = "<p align=\"center\">\n  Line one <br>\n  Line two  \n</p>\n";
    let rows = rows_of(&parse(source), &inputs());
    // 56 cells between the margins of 2, and 8 cells of words in each line.
    let pad = " ".repeat(2 + (56 - 8) / 2);
    assert_eq!(rows, [format!("{pad}Line one"), format!("{pad}Line two")]);
}

#[test]
fn the_padding_of_a_centred_line_is_no_place_of_the_document() {
    let document = centred(vec![paragraph("Centred words")]);
    let stream = content(Content::Document(&document), &inputs());
    let map = Map::new(&stream.lines, &stream.blocks);
    let line = stream
        .lines
        .iter()
        .position(|line| text(&line.spans).contains("Centred"))
        .unwrap();
    let pad = text(&stream.lines[line].spans).find('C').unwrap();
    assert!(pad > 10, "{pad}");
    let lead = crate::typeset::wrap::width(&stream.lines[line].lead);
    for column in lead..lead + pad {
        assert_eq!(map.hit(&stream.lines, line, column), None, "{column}");
    }
    assert!(map.hit(&stream.lines, line, lead + pad).is_some());
    // What the line shows of the document is the words, from their first byte.
    let origins: Vec<_> = (stream.lines[line].spans.iter())
        .flat_map(|span| span.origins.iter())
        .collect();
    assert_eq!(origins.len(), 1, "{origins:?}");
    assert_eq!(origins[0].doc, 0..13);
}

#[test]
fn a_centred_heading_is_in_the_middle_of_the_room_sized_or_plain() {
    let document = centred(vec![heading(1, "Name")]);
    for headings in [Headings::Sized, Headings::Plain] {
        let inputs = Inputs {
            headings,
            ..inputs()
        };
        let lines = layout(&document, &inputs);
        let line = lines
            .iter()
            .find(|line| text(&line.spans).contains("Name"))
            .unwrap();
        let scale = usize::from(line.rows());
        assert_eq!(scale > 1, headings == Headings::Sized, "{headings:?}");
        let shown = crate::typeset::wrap::width(&line.spans);
        let name = 4 * scale;
        // The 58 cells after the heading's indent, as at the top.
        let (before, after) = (shown - name, 58 - shown);
        assert!(before > 10, "{headings:?}: {before}");
        // Whole cells of the heading's size: off by less than one.
        assert!(
            before.abs_diff(after) <= scale,
            "{headings:?}: {before} {after}"
        );
    }
}

#[test]
fn a_centred_wrapper_centres_a_picture_and_leaves_a_table_a_list_a_quote_and_code_where_they_are() {
    let key = || ImageKey::from("a.png");
    let picture = loaded(key(), pixels(40, 20));
    let image = Block::Paragraph(vec![Inline::Image(crate::typeset::model::Image {
        copy: 0,
        url: "a.png".into(),
        alt: vec![Inline::Text("a".into())],
        width: None,
        height: None,
    })]);
    // 4 cells in the 56 between the margins of 2.
    assert_eq!(
        rows_of(&centred(vec![image]), &picture),
        [format!("{}⟦4 cells⟧", " ".repeat(2 + 26))]
    );
    let source =
        "| a | b |\n|---|---|\n| 1 | 2 |\n\n- item\n\n> quoted\n\n```rust\nlet a = 1;\n```\n";
    let plain = parse(source);
    let wrapped = Document::new(vec![Block::Centered(plain.blocks.clone())]);
    assert_eq!(rows_of(&wrapped, &inputs()), rows_of(&plain, &inputs()));
}

#[test]
fn a_centred_wrapper_inside_a_quote_centres_in_the_room_the_quote_leaves() {
    let inner = Block::Centered(vec![paragraph("abcd")]);
    let quoted = rows_of(
        &Document::new(vec![Block::BlockQuote(vec![inner])]),
        &inputs(),
    );
    // The bar and its space take 2 of the 56; 4 letters in the 54 left.
    assert_eq!(quoted.len(), 1, "{quoted:?}");
    assert_eq!(quoted[0], format!("  │ {}abcd", " ".repeat((54 - 4) / 2)));
}

#[test]
fn a_centred_heading_drawn_as_an_image_is_in_the_middle_of_the_room() {
    use crate::typeset::images::{Source, heading_words};
    let content = [Inline::Text("Name".into())];
    let mut inputs = Inputs {
        headings: Headings::Images,
        ..Inputs::new(Capabilities {
            cell_pixels: Some((10, 20)),
            ..Capabilities::kitty(60)
        })
    };
    let look = with_layout(&inputs, 0, |layout, _, _| layout.looks.heading(1));
    let key = ImageKey::heading_of(1, heading_words(&content), (10, 20))
        .with_look(look)
        .in_document(0);
    // 10 cells wide and 2 rows high, one word.
    let image = ::image::RgbaImage::new(100, 40);
    let source = Source::Text {
        image,
        breaks: Vec::new(),
        ends: vec![10],
    };
    inputs.images.insert(key, Ok(source));
    let alone = rows_of(&Document::new(vec![heading(1, "Name")]), &inputs);
    assert!(alone[0].ends_with("⟦10 cells⟧"), "{alone:?}");
    // 10 cells in the 58 after the heading's indent of 2, as at the top.
    assert_eq!(
        rows_of(&centred(vec![heading(1, "Name")]), &inputs)[0],
        format!("{}⟦10 cells⟧", " ".repeat(2 + 24))
    );
}

#[test]
fn a_centred_heading_of_every_level_is_in_the_middle_of_the_room() {
    let document = centred(
        (1..=6)
            .map(|level| heading(level, "A centered Markdown heading"))
            .collect(),
    );
    for headings in [Headings::Sized, Headings::Plain] {
        let inputs = Inputs {
            headings,
            ..Inputs::new(Capabilities::kitty(100))
        };
        let lines = layout(&document, &inputs);
        let shown: Vec<_> = (lines.iter())
            .filter(|line| text(&line.spans).contains("centered"))
            .collect();
        assert_eq!(shown.len(), 6);
        for (index, line) in shown.into_iter().enumerate() {
            let level = index + 1;
            let first = (line.spans.iter())
                .position(|span| !span.text.trim().is_empty())
                .unwrap();
            let before = crate::typeset::wrap::width(&line.spans[..first]);
            // 96 cells between the margins of 2, at the 100 columns most.
            let after = 96 - before - crate::typeset::wrap::width(&line.spans[first..]);
            // Off the middle by less than one cell of the heading's size.
            let scale = usize::from(line.rows());
            assert!(
                before.abs_diff(after) < 2 * scale,
                "{headings:?} level {level} (scale {scale}): \
                 {before} cells before its text, {after} after"
            );
        }
    }
}

/// The cells of `line` that have a background, from the first to the end
/// of the last, and the blank cells before and after its text past its
/// lead.
fn heading_cells(line: &Line) -> ((usize, usize), usize, usize) {
    let (mut at, mut covered) = (0, (usize::MAX, 0));
    for span in line.lead.iter().chain(&line.spans).chain(&line.trail) {
        let cells = crate::typeset::wrap::width(std::slice::from_ref(span));
        if span.style.bg.is_some() && cells > 0 {
            covered = (covered.0.min(at), at + cells);
        }
        at += cells;
    }
    let row = text(&line.spans) + &text(&line.trail);
    let before = row.len() - row.trim_start().len();
    let after = row.len() - row.trim_end().len();
    (covered, before, after)
}

#[test]
fn a_heading_that_a_wrapper_centres_has_the_background_of_a_top_level_one() {
    let mut inputs = Inputs::new(Capabilities::ansi(60));
    for heading in &mut inputs.theme.headings {
        heading.background = Some(Color::Rgb(0x33, 0x55, 0x77));
        heading.indent = 2;
        heading.rule = true;
    }
    let row = |source: &str, words: &str| {
        let lines = layout(&parse(source), &inputs);
        let line = (lines.iter())
            .find(|line| text(&line.spans).contains(words))
            .unwrap_or_else(|| panic!("{words} in {source:?}"))
            .clone();
        heading_cells(&line)
    };
    let (top, ..) = row("# A plain title\n", "plain");
    for source in [
        "<h1 align=\"center\">A centred title</h1>\n",
        "<div align=\"center\">\n\n# A centred title\n\n</div>\n",
    ] {
        let (covered, before, after) = row(source, "centred");
        assert_eq!(covered, top, "{source:?}");
        assert!(
            before.abs_diff(after) <= 1,
            "{source:?}: {before} and {after}"
        );
    }
}

#[test]
fn an_anchor_of_html_takes_no_room_in_a_centred_line() {
    let inputs = Inputs::new(Capabilities::ansi(60));
    let rows = |source: &str| rows_of(&parse(source), &inputs);
    assert_eq!(
        rows("<p align=\"center\"><a name=\"x\"></a>A title</p>\n"),
        rows("<p align=\"center\">A title</p>\n")
    );
}

#[test]
fn the_blocks_of_a_wrapper_are_laid_out_as_without_it_but_for_the_centring() {
    let mut inputs = Inputs::new(Capabilities::ansi(60));
    for heading in &mut inputs.theme.headings {
        heading.background = Some(Color::Rgb(0x33, 0x55, 0x77));
        heading.rule = true;
    }
    // Each row without the spaces before its text and after it, past the
    // quote's bar.
    let rows = |source: &str| -> Vec<String> {
        (rows_of(&parse(source), &inputs).iter())
            .map(|row| {
                row.trim_start_matches(['│', '▎', ' '])
                    .trim_end()
                    .to_owned()
            })
            .collect()
    };
    let words = "# A title\n\nSome text of a few words.\n\n```\ncode\n```\n";
    // At the top, the wrapper is cut into pieces.
    assert_eq!(
        rows(&format!("<div align=\"center\">\n\n{words}\n</div>\n")),
        rows(words)
    );
    // In a quote, it is laid out whole, in the quote's room.
    let quoted = |text: &str| {
        text.lines()
            .map(|line| format!("> {line}\n"))
            .collect::<String>()
    };
    assert_eq!(
        rows(&quoted(&format!(
            "<div align=\"center\">\n\n{words}\n</div>\n"
        ))),
        rows(&quoted(words))
    );
    // In a list item, laid out whole as well.
    let item = |text: &str| {
        let mut lines = text.lines();
        let first = format!("- {}\n", lines.next().unwrap_or_default());
        first + &lines.map(|line| format!("  {line}\n")).collect::<String>()
    };
    let in_item = |row: &String| row.trim_start_matches(['•', '-', '*', ' ']).to_owned();
    let wrapped = rows(&item(&format!(
        "<div align=\"center\">\n\n{words}\n</div>\n"
    )));
    assert_eq!(
        wrapped.iter().map(in_item).collect::<Vec<_>>(),
        rows(&item(words)).iter().map(in_item).collect::<Vec<_>>()
    );
}

#[test]
fn a_cell_of_two_paragraphs_shows_them_one_below_the_other() {
    use crate::typeset::model::{Alignment, Block, Table, TableCell};
    let paragraph = |text: &str| Block::Paragraph(texts_of(&[text]).remove(0));
    let table = Table::of_cells(
        vec![Alignment::Left; 2],
        Some(vec![
            TableCell::paragraph(texts_of(&["a"]).remove(0)),
            TableCell::paragraph(texts_of(&["b"]).remove(0)),
        ]),
        vec![vec![
            TableCell::new(vec![paragraph("one"), paragraph("two")]),
            TableCell::paragraph(texts_of(&["x"]).remove(0)),
        ]],
    );
    assert_eq!(
        table_lines(table),
        [
            "╭─────┬───╮",
            "│ a   │ b │",
            "├─────┼───┤",
            "│ one │ x │",
            "│ two │   │",
            "╰─────┴───╯"
        ]
    );
}

#[test]
fn an_html_table_is_drawn_as_the_markdown_table_of_the_same_cells_is() {
    let markdown = "| Name | Kind |\n|---|---|\n| Fern | plant |\n| Crab | animal |\n";
    let html = "<table>\n<thead><tr><th>Name</th><th>Kind</th></tr></thead>\n<tr><td>Fern<td>plant\n<tr><td>Crab<td>animal\n</table>\n";
    let lines = |source: &str| -> Vec<Vec<crate::typeset::style::Span>> {
        layout(&parse(source), &inputs())
            .into_iter()
            .map(|line| line.spans)
            .collect()
    };
    assert_eq!(lines(html), lines(markdown));
    // The same at the width where it is stacked.
    let narrow = |source: &str| -> Vec<String> {
        let mut inputs = inputs();
        inputs.caps = Capabilities::kitty(12);
        layout(&parse(source), &inputs)
            .iter()
            .map(|l| text(&l.spans))
            .collect()
    };
    assert_eq!(narrow(html), narrow(markdown));
}

#[test]
fn a_list_and_a_heading_in_a_cell_are_lines_of_the_cell_with_their_markers_and_indent() {
    let source = "<table>\n<tr><td><h3>Head</h3><ul><li>one<ul><li>deeper</li></ul></li><li>two</li></ul></td><td>x</td></tr>\n</table>\n";
    let lines: Vec<String> = (layout(&parse(source), &inputs()).iter())
        .map(|l| text(&l.spans).trim_end().to_owned())
        .collect();
    // The nested item is two no-break spaces in: a space at the start of a
    // line would be left out.
    assert_eq!(
        lines,
        [
            "╭────────────┬───╮",
            "│ Head       │ x │",
            "│ • one      │   │",
            "│ \u{a0}\u{a0}◦ deeper │   │",
            "│ • two      │   │",
            "╰────────────┴───╯",
        ]
    );
}

#[test]
fn a_header_cell_of_two_paragraphs_labels_its_column_when_the_table_is_stacked() {
    let html = "<table>\n<tr><th><p>x</p><p>z</p></th><th>h</th></tr>\n<tr><td>a<td>b\n</table>\n";
    let markdown = "| x z | h |\n|---|---|\n| a | b |\n";
    let narrow = |source: &str| -> Vec<String> {
        let mut inputs = inputs();
        inputs.caps = Capabilities::kitty(8);
        (layout(&parse(source), &inputs).iter())
            .map(|l| text(&l.spans).trim_end().to_owned())
            .collect()
    };
    let lines = narrow(html);
    assert!(lines.iter().any(|line| line.contains("x z:")), "{lines:?}");
    assert_eq!(lines, narrow(markdown));
}

#[test]
fn a_header_cell_of_a_heading_or_of_empty_and_blank_paragraphs_labels_its_column_by_its_text() {
    // A heading is its text; an empty or blank paragraph is no word, so
    // the label is the texts that are not blank, with no space for them.
    let cases: [(&str, &[&str]); 3] = [
        ("<h3>T</h3>u", &["T u:", "a", "h:", "b"]),
        ("<p></p><p>x</p><p> </p><p>z</p>", &["x z:", "a", "h:", "b"]),
        ("<p></p>", &["a", "h:", "b"]),
    ];
    for (header, expected) in cases {
        let source =
            format!("<table>\n<tr><th>{header}</th><th>h</th></tr>\n<tr><td>a<td>b\n</table>\n");
        let mut inputs = inputs();
        inputs.caps = Capabilities::kitty(8);
        let lines: Vec<String> = (layout(&parse(&source), &inputs).iter())
            .map(|l| text(&l.spans).trim_end().to_owned())
            .collect();
        assert_eq!(lines, expected, "{header}");
    }
}

fn term(text: &str) -> Block {
    Block::Term(vec![Inline::Text(text.into())])
}

fn entry(blocks: Vec<Block>) -> crate::typeset::model::ListItem {
    crate::typeset::model::ListItem {
        checked: None,
        blocks,
    }
}

fn definition_list(tight: bool, items: Vec<crate::typeset::model::ListItem>) -> Block {
    Block::DefinitionList(crate::typeset::model::DefinitionList { tight, items })
}

fn two_entries(tight: bool) -> Document {
    Document::new(vec![
        paragraph("Before"),
        definition_list(
            tight,
            vec![
                entry(vec![term("Apple"), paragraph("A fruit.")]),
                entry(vec![
                    term("Bean"),
                    paragraph("A seed."),
                    paragraph("Also a pod."),
                ]),
            ],
        ),
        paragraph("After"),
    ])
}

#[test]
fn a_tight_definition_list_has_bold_terms_and_indented_definitions_and_no_blank_row_between_entries()
 {
    let rows = rows_of(&two_entries(true), &inputs());
    insta::assert_snapshot!(rows.join("\n"), @"
      Before

      Apple
        A fruit.
      Bean
        A seed.

        Also a pod.

      After
    ");
}

#[test]
fn a_loose_definition_list_has_a_blank_row_between_entries() {
    let rows = rows_of(&two_entries(false), &inputs());
    insta::assert_snapshot!(rows.join("\n"), @"
      Before

      Apple
        A fruit.

      Bean
        A seed.

        Also a pod.

      After
    ");
}

#[test]
fn a_term_is_bold_and_a_definition_is_not() {
    let lines = layout(&two_entries(true), &inputs());
    let bold_of = |word: &str| {
        let span = (lines.iter())
            .flat_map(|line| &line.spans)
            .find(|span| span.text.contains(word))
            .unwrap_or_else(|| panic!("no {word}"));
        span.style.bold
    };
    assert!(bold_of("Apple") && bold_of("Bean"));
    assert!(!bold_of("A fruit.") && !bold_of("Before"));
}

#[test]
fn an_empty_term_draws_no_line_and_its_definition_is_still_indented() {
    let document = Document::new(vec![definition_list(
        true,
        vec![entry(vec![
            Block::Term(Vec::new()),
            paragraph("Second definition."),
        ])],
    )]);
    let rows = rows_of(&document, &inputs());
    assert_eq!(rows, ["    Second definition."]);
}

#[test]
fn a_list_in_a_definition_has_the_bullet_of_the_depth_around_the_definition() {
    let bullets = |depth_list: Block| {
        let rows = rows_of(&Document::new(vec![depth_list]), &inputs());
        rows.iter()
            .find(|row| row.contains("item"))
            .cloned()
            .unwrap()
    };
    let inner = || {
        Block::List(crate::typeset::model::List {
            start: None,
            tight: true,
            footnotes: false,
            items: vec![entry(vec![paragraph("item")])],
        })
    };
    let in_definition = bullets(definition_list(true, vec![entry(vec![term("T"), inner()])]));
    let at_top = bullets(inner());
    // The same bullet, further in by the indent of the definition.
    assert_eq!(in_definition.trim_start(), at_top.trim_start());
    assert_eq!(
        in_definition.len() - in_definition.trim_start().len(),
        2 + at_top.len() - at_top.trim_start().len()
    );
}

#[test]
fn a_term_that_is_only_an_image_is_drawn_as_its_alt_text_even_when_loaded() {
    let parsed = parse("![alt text](a.png)");
    let Block::Paragraph(content) = parsed.blocks()[0].1 else {
        panic!("not a paragraph");
    };
    let document = Document::new(vec![definition_list(
        true,
        vec![entry(vec![Block::Term(content.clone()), paragraph("def")])],
    )]);
    let rows = rows_of(&document, &loaded("a.png", pixels(40, 20)));
    assert!(rows.iter().all(|row| !row.contains('⟦')), "{rows:?}");
    assert!(rows[0].contains("alt text"), "{rows:?}");
}

#[test]
fn formulas_are_drawn_on_kitty_and_sixel_and_are_text_without_images() {
    let source = "$$x$$\n";
    for caps in [
        Capabilities {
            cell_pixels: Some((10, 20)),
            ..Capabilities::kitty(60)
        },
        Capabilities::sixel(60),
    ] {
        let mut inputs = Inputs::new(caps.clone());
        let key = inputs.drawn(ImageKey::rendered("math", "x\n"));
        inputs.images.insert(key, Ok(pixels(40, 20)));
        assert_eq!(
            rows(source, &inputs),
            [format!("{}⟦4 cells⟧", " ".repeat(28))],
            "{caps:?}"
        );
    }
    let mut ansi = Inputs::new(Capabilities::ansi(60));
    let key = ansi.drawn(ImageKey::rendered("math", "x\n"));
    ansi.images.insert(key, Ok(pixels(40, 20)));
    let lines = rows(source, &ansi);
    assert!(
        lines.iter().all(|line| !line.contains("cells")),
        "{lines:?}"
    );
}

/// What a line takes, for comparing two layouts: its text, and the columns,
/// rows and row of the image it shows a row of.
type Taken = (String, Option<(u16, u16, u16)>);

fn extent_of(source: &str, inputs: &Inputs) -> Vec<Taken> {
    let lines = layout(&parse(source), inputs);
    (lines.iter())
        .map(|line| {
            let image = line.image.as_ref().map(|row| {
                let size = row.placement.size;
                (size.columns, size.rows, row.row)
            });
            (text(&line.spans).trim_end().to_owned(), image)
        })
        .collect()
}

fn with_picture(columns: u16, width: u32, height: u32) -> (Inputs, ImageKey) {
    let mut inputs = Inputs::new(Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(columns)
    });
    let key = inputs.drawn("a.png");
    inputs.images.insert(key.clone(), Ok(pixels(width, height)));
    (inputs, key)
}

#[test]
fn an_evicted_picture_is_laid_out_in_the_rows_it_had_when_it_was_held() {
    let sources = [
        "Above\n\n![a](a.png)\n\nBelow\n",
        "<img src=\"a.png\" width=\"80\">\n",
        "<img src=\"a.png\" height=\"40\">\n",
        "<img src=\"a.png\" width=\"200\" height=\"40\">\n",
    ];
    for source in sources {
        // The picture is laid out held at `from` columns, then evicted and
        // laid out at `to` (the window was resized in between); the rows
        // are those of the picture held at `to`.
        for (from, to) in [(60, 60), (60, 30), (30, 60)] {
            let (held, _) = with_picture(to, 400, 300);
            let want = extent_of(source, &held);
            assert!(want.iter().any(|(_, image)| image.is_some()), "{source}");
            let (mut inputs, key) = with_picture(from, 400, 300);
            extent_of(source, &inputs);
            assert!(inputs.images.evict(&key).is_some());
            inputs.caps = held.caps.clone();
            assert_eq!(extent_of(source, &inputs), want, "{source}: {from} to {to}");
        }
    }
}

#[test]
fn an_evicted_picture_is_a_box_that_shows_nothing_with_a_band_on_its_last_row() {
    let (mut inputs, key) = with_picture(60, 400, 300);
    let held = layout(&parse("![a](a.png)\n"), &inputs);
    assert!(held.iter().all(|line| line.loading.is_none()));
    inputs.images.evict(&key);
    let lines = layout(&parse("![a](a.png)\n"), &inputs);
    let shows: Vec<_> = (lines.iter())
        .filter_map(|line| line.image.as_ref().map(|row| row.placement.shows))
        .collect();
    assert!(!shows.is_empty());
    assert!(shows.iter().all(|shows| *shows == Shows::Placeholder));
    let band = lines.iter().position(|line| line.loading.is_some());
    assert_eq!(band, Some(lines.len() - 1));
}

#[test]
fn an_evicted_picture_that_loads_again_keeps_its_rows() {
    let (mut inputs, key) = with_picture(60, 400, 300);
    let before = extent_of("![a](a.png)\n", &inputs);
    inputs.images.evict(&key);
    // The load starts with nothing to show in its place.
    inputs.images.wait(key, Placeholder::Rows(3));
    let lines = extent_of("![a](a.png)\n", &inputs);
    assert_eq!(lines, before);
}

#[test]
fn a_frame_with_an_evicted_picture_in_view_and_none_in_the_terminal_draws() {
    let sources = ["![a](a.png)\n", "Above\n\n![a](a.png)\n\nBelow\n"];
    let sixel = Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::sixel(60)
    };
    let blocks = Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::ansi(60)
    };
    let kitty = Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(60)
    };
    for source in sources {
        for caps in [kitty.clone(), sixel.clone(), blocks.clone()] {
            let mut inputs = Inputs::new(caps);
            let key = inputs.drawn("a.png");
            inputs.images.insert(key.clone(), Ok(pixels(400, 300)));
            let document = parse(source);
            let draw = |inputs: &Inputs| {
                let sending = crate::present::adapter::Sending::default();
                let mut out = Vec::new();
                let drawn =
                    crate::present::render::render(&document, inputs, (&sending, &mut 0), &mut out);
                (
                    drawn.map(|_| ()),
                    String::from_utf8_lossy(&out).into_owned(),
                )
            };
            let (held, held_out) = draw(&inputs);
            assert!(held.is_ok());
            inputs.images.evict(&key);
            let shown = layout(&document, &inputs)
                .iter()
                .any(|line| line.image.is_some());
            let (drawn, out) = draw(&inputs);
            assert!(drawn.is_ok(), "{source}: {:?}", drawn.err());
            // Where images are drawn at all, the box is there and sends no
            // pixels: the terminal holds no copy and gets none.
            if inputs.caps.draws_images() {
                assert!(shown, "{source}: no box for the evicted picture");
                // The picture's pixels, 400 × 300 (kitty) or its sixel; the loading band
                // of the box is sent as an image of its own.
                let sends = |out: &str| out.contains(",v=300,") || out.contains("\"1;1;400;");
                assert!(sends(&held_out), "the held picture is drawn: {held_out:?}");
                assert!(!sends(&out), "{out:?}");
            }
        }
    }
}

/// Three pages of different sizes, the last a tall one, as blocks.
fn three_pages() -> Document {
    use crate::typeset::model::PdfPage;
    let pages = [(595.0, 842.0), (842.0, 595.0), (600.0, 6000.0)];
    let blocks = (pages.iter().enumerate())
        .map(|(at, &(width, height))| Block::PdfPage(PdfPage::new(at + 1, width, height)))
        .collect();
    Document::new(blocks)
}

/// Kitty, 60 columns of cells of 10 × 20 pixels.
fn page_inputs() -> Inputs {
    Inputs::new(Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(60)
    })
}

/// The pictures the lines show, each once, in order: its key, what it
/// shows, its columns and rows, and how many of its rows the lines have.
fn pictures(lines: &[crate::typeset::style::Line]) -> Vec<(String, u16, u16, usize)> {
    let mut found: Vec<(String, u16, u16, usize)> = Vec::new();
    for row in lines.iter().filter_map(|line| line.image.as_ref()) {
        let (key, size) = (row.placement.key.to_string(), row.placement.size);
        match found.last_mut() {
            Some(last) if last.0 == key => last.3 += 1,
            _ => found.push((key, size.columns, size.rows, 1)),
        }
    }
    found
}

#[test]
fn three_pdf_pages_are_three_blocks_no_wider_than_the_window_and_no_taller_than_an_image() {
    let (document, inputs) = (three_pages(), page_inputs());
    let lines = layout(&document, &inputs);
    // 600 pixels wide: A4 is 849 tall, 43 rows; landscape 425 tall, 22 rows;
    // the tall one would be 6000 pixels, 300 rows, and is shrunk to 297.
    assert_eq!(
        pictures(&lines),
        [
            ("page 1".to_owned(), 60, 43, 43),
            ("page 2".to_owned(), 60, 22, 22),
            ("page 3".to_owned(), 60, 297, 297),
        ]
    );
}

/// The cells of spaces before the picture on each line that shows one.
fn pads(lines: &[crate::typeset::style::Line]) -> Vec<usize> {
    let pad = |line: &crate::typeset::style::Line| {
        let spaces = line
            .spans
            .iter()
            .take_while(|span| span.text.trim().is_empty());
        spaces.map(|span| span.text.len()).sum()
    };
    let shown = lines.iter().filter(|line| line.image.is_some());
    shown.map(pad).collect()
}

/// The one-page PDF of an A4 page on kitty, `columns` columns of 10 x 20
/// pixel cells.
fn a4_on(columns: u16) -> (Document, Inputs) {
    use crate::typeset::model::PdfPage;
    let page = Block::PdfPage(PdfPage::new(1, 595.28, 841.89));
    let caps = Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(columns)
    };
    (Document::new(vec![page]), Inputs::new(caps))
}

#[test]
fn a_page_narrower_than_the_window_stands_in_the_middle_of_it() {
    // A4 is 794 pixels wide, 80 cells. The text column is at most 100 wide,
    // but a page is centred in the window.
    // Past the 297 cells an image may cover, the middle is still the window's.
    for (columns, pad) in [(100, 10), (200, 60), (400, 160)] {
        let (document, inputs) = a4_on(columns);
        let lines = layout(&document, &inputs);
        let found = pads(&lines);
        assert_eq!(found, vec![pad; 57], "{columns} columns");
    }
    // In a window narrower than the page there is nothing to pad.
    let (document, inputs) = a4_on(40);
    assert!(
        pads(&layout(&document, &inputs))
            .iter()
            .all(|&pad| pad == 0)
    );
}

#[test]
fn a_page_that_loads_is_centred_with_its_band() {
    use crate::typeset::images::{ImageKey, Placeholder};
    let (document, mut inputs) = a4_on(100);
    let page = match &document.blocks[0] {
        Block::PdfPage(page) => *page,
        other => panic!("{other:?}"),
    };
    let key = ImageKey::page(&page, inputs.page_room());
    inputs.images.wait(key, Placeholder::Unsized);
    let lines = layout(&document, &inputs);
    let loading = lines.iter().find_map(|line| line.loading.as_deref());
    let band = loading.and_then(|loading| loading.band.as_ref());
    assert_eq!(band.map(|band| band.indent), Some(10));
}

#[test]
fn the_key_of_a_page_has_the_width_of_its_box() {
    let lines = layout(&three_pages(), &page_inputs());
    let key = |lines: &[crate::typeset::style::Line], at: usize| {
        let images = lines.iter().filter_map(|line| line.image.as_ref());
        images.map(|row| row.placement.key.clone()).nth(at)
    };
    let at = |width| ImageKey::Page {
        document: 0,
        number: 1,
        width,
    };
    // 60 columns of 10 pixels are 600; the tall page's picture is 5930 pixels
    // tall, 593 wide, and its strip makes the box 297 rows.
    assert_eq!(key(&lines, 0), Some(at(600).into()));
    let tall = ImageKey::Page {
        document: 0,
        number: 3,
        width: 593,
    };
    let images = lines.iter().filter_map(|line| line.image.as_ref());
    assert!(
        images
            .into_iter()
            .any(|row| row.placement.key == tall.clone().into())
    );
    // A column more is 610 pixels, a key of its own, and so is each column.
    let mut wider = page_inputs();
    wider.caps.width = 61;
    assert_eq!(
        key(&layout(&three_pages(), &wider), 0),
        Some(at(610).into())
    );
    wider.caps.width = 67;
    assert_eq!(
        key(&layout(&three_pages(), &wider), 0),
        Some(at(670).into())
    );
}

#[test]
fn a_page_shows_what_is_there_of_it_in_its_box() {
    let (document, mut inputs) = (three_pages(), page_inputs());
    let key = |width| ImageKey::Page {
        document: 0,
        number: 1,
        width,
    };
    let shows = |inputs: &Inputs| {
        let lines = layout(&three_pages(), inputs);
        let row = lines.iter().find_map(|line| line.image.as_ref())?;
        let band = lines.iter().any(|line| line.loading.is_some());
        Some((row.placement.shows, row.placement.size.rows, band))
    };
    use crate::typeset::images::size::Shows;
    // Nothing yet: the box, with no band, as nothing is loading.
    assert_eq!(shows(&inputs), Some((Shows::Placeholder, 43, false)));
    // Loading: the box and the band.
    inputs.images.wait(key(600), Placeholder::Unsized);
    assert_eq!(shows(&inputs), Some((Shows::Placeholder, 43, true)));
    // The picture of the width before, dimmed, in the box of the new width.
    let mut resized = page_inputs();
    resized
        .images
        .wait(key(600), Placeholder::Old(pixels(576, 800)));
    assert_eq!(shows(&resized), Some((Shows::Placeholder, 43, true)));
    // Drawn: the picture itself.
    let mut drawn = page_inputs();
    drawn.images.insert(key(600), Ok(pixels(600, 849)));
    assert_eq!(shows(&drawn), Some((Shows::Image, 43, false)));
    let _ = document;
}

#[test]
fn a_page_that_failed_shows_why_in_its_place() {
    let mut inputs = page_inputs();
    let key = ImageKey::Page {
        document: 0,
        number: 1,
        width: 600,
    };
    let error = crate::typeset::images::ImageError::Corrupt("too slow".into());
    inputs.images.insert(key, Err(error));
    let lines = layout(&three_pages(), &inputs);
    let texts: Vec<String> = lines.iter().map(|line| text(&line.spans)).collect();
    assert!(
        texts.iter().any(|line| line.contains("too slow")),
        "{texts:?}"
    );
    assert_eq!(pictures(&lines).len(), 2, "the other pages are drawn");
}

#[test]
fn the_planner_and_the_layout_make_the_same_key_for_a_page() {
    use crate::typeset::images::plan::keys;
    use crate::typeset::images::{Looks, Part, size::PageRoom};
    let (document, inputs) = (three_pages(), page_inputs());
    let looks = Looks {
        page: PageRoom::of(&inputs.caps),
        ..Looks::default()
    };
    let part = Part {
        document: &document,
        number: 0,
        base: std::path::Path::new(""),
        by_line: false,
        inline_images: false,
    };
    let planned = keys(
        &[part],
        &crate::typeset::diagrams::renderer::NoRenderer,
        &looks,
    );
    let laid: Vec<String> = pictures(&layout(&document, &inputs))
        .into_iter()
        .map(|picture| picture.0)
        .collect();
    let named: Vec<String> = planned.iter().map(ToString::to_string).collect();
    assert_eq!(named, laid);
    assert_eq!(
        planned[0],
        ImageKey::Page {
            document: 0,
            number: 1,
            width: 600
        }
    );
    assert_eq!(planned.len(), 3);
}

/// The rows the lines of `lines` take together, as the view adds them up.
fn rows_taken(lines: &[crate::typeset::style::Line]) -> usize {
    lines.iter().map(|line| usize::from(line.rows())).sum()
}

#[test]
fn a_far_page_is_a_few_stand_in_lines_as_tall_as_its_rows_and_never_taller_than_the_window() {
    use crate::typeset::inputs::NearPages;
    let document = three_pages();
    let base = layout(&document, &page_inputs());
    let mut inputs = page_inputs();
    // The window has 20 rows, and page 2 is the near one.
    inputs.near_pages = Some(NearPages {
        pages: (0, 2)..=(0, 2),
        rows: 20,
    });
    let lines = layout(&document, &inputs);
    // The same height, with far fewer lines: page 1 of 43 rows is 20, 20 and
    // 3, page 3 of 297 rows is fourteen of 20 and one of 17.
    assert_eq!(rows_taken(&lines), rows_taken(&base));
    let stand_ins: Vec<u8> = (lines.iter())
        .filter(|line| line.stand_in > 0)
        .map(|line| line.stand_in)
        .collect();
    let mut want = vec![20, 20, 3];
    want.extend([20; 14]);
    want.push(17);
    assert_eq!(stand_ins, want);
    // Only the near page keeps its picture's rows, and a stand-in shows
    // nothing.
    assert_eq!(
        pictures(&lines),
        [("page 2".to_owned(), 60, 22, 22)],
        "the near page is its rows"
    );
    assert!(
        (lines.iter().filter(|line| line.stand_in > 0)).all(|line| line.is_blank()),
        "a stand-in is blank"
    );
}

#[test]
fn a_page_that_failed_keeps_its_error_lines_when_it_is_far() {
    use crate::typeset::images::ImageError;
    use crate::typeset::inputs::NearPages;
    let document = three_pages();
    let mut inputs = page_inputs();
    inputs.near_pages = Some(NearPages {
        pages: (0, 2)..=(0, 2),
        rows: 20,
    });
    let key = ImageKey::Page {
        document: 0,
        number: 1,
        width: 600,
    };
    inputs
        .images
        .insert(key, Err(ImageError::PageLimit("too slow".into())));
    let lines = layout(&document, &inputs);
    // Its error lines, as when it is near, and no stand-in among them.
    let first = lines.iter().find(|line| !line.is_blank()).unwrap();
    let text: String = first.spans.iter().map(|span| span.text.as_str()).collect();
    assert!(text.contains("page 1"), "{text}");
    assert_eq!(lines.iter().filter(|line| line.stand_in > 0).count(), 15);
}

#[test]
fn without_a_near_pages_choice_every_page_is_its_rows() {
    let lines = layout(&three_pages(), &page_inputs());
    assert!(lines.iter().all(|line| line.stand_in == 0));
}

/// The kinds of the lines in runs: `P` a picture's row, `E` a line of text
/// such as a failed page's, and `_` a blank line.
fn runs_of_kinds(lines: &[crate::typeset::style::Line]) -> String {
    let mut runs = String::new();
    for line in lines {
        let kind = match (line.is_blank(), line.image.is_some()) {
            (true, _) => '_',
            (false, true) => 'P',
            (false, false) => 'E',
        };
        if !runs.ends_with(kind) {
            runs.push(kind);
        }
    }
    runs
}

#[test]
fn drawn_pages_have_no_blank_line_between_them_and_a_failed_page_stands_apart() {
    // Three pages, 600 pixels wide, 600, 600 and 593 wide as the window has
    // them; a page that fails is its error, and the blank lines are those
    // of the pages that stand apart.
    let failed = |number: usize, width: u32| {
        let mut inputs = page_inputs();
        let key = ImageKey::Page {
            document: 0,
            number,
            width,
        };
        inputs
            .images
            .insert(key, Err(ImageError::PageLimit("too slow".into())));
        inputs
    };
    let runs = |inputs: &Inputs| runs_of_kinds(&layout(&three_pages(), inputs));
    assert_eq!(runs(&page_inputs()), "P");
    assert_eq!(runs(&failed(2, 600)), "P_E_P");
    assert_eq!(runs(&failed(1, 600)), "E_P");
    assert_eq!(runs(&failed(3, 593)), "P_E");
    // Two in a row each stand apart, as does one after a drawn page.
    let mut two = failed(1, 600);
    two.images.insert(
        ImageKey::Page {
            document: 0,
            number: 2,
            width: 600,
        },
        Err(ImageError::PageLimit("too slow".into())),
    );
    assert_eq!(runs(&two), "E_E_P");
}

#[test]
fn an_undrawn_page_is_an_empty_box_whose_rows_cover_the_strip_under_its_picture() {
    use crate::typeset::images::size::{Shows, page_strip};
    // No picture is loaded: the page is a placeholder box of rows, the picture's
    // rows and the strip's under them, all of one placement. Its picture is 200
    // pixels, a whole number of rows, so that the strip takes a row of its own.
    use crate::typeset::model::PdfPage;
    let page = Document::new(vec![Block::PdfPage(PdfPage::new(1, 600.0, 200.0))]);
    let lines = layout(&page, &page_inputs());
    let rows: Vec<_> = lines
        .iter()
        .filter_map(|line| line.image.as_ref())
        .collect();
    let first = rows[0].placement.clone();
    assert_eq!(first.shows, Shows::Placeholder);
    assert_eq!(first.size.height, 200);
    let block: Vec<_> = rows
        .iter()
        .take_while(|row| Rc::ptr_eq(&row.placement, &first))
        .collect();
    let picture = first.size.height;
    let strip = page_strip(20);
    assert_eq!(
        block.len(),
        usize::from(first.size.rows),
        "one line per row"
    );
    assert_eq!(
        u32::from(first.size.rows),
        (picture + strip).div_ceil(20),
        "the rows take the picture and the strip under it"
    );
    assert_eq!(block.last().unwrap().row, first.size.rows - 1);
    assert_eq!(block[0].row, 0);
}

#[test]
fn a_diagram_that_failed_tells_its_reason_below_the_code_in_text() {
    let inputs = with_failed_diagram(inputs());
    let lines = layout(&parse("```mermaid\ngraph\n```\n"), &inputs);
    let texts: Vec<String> = lines.iter().map(|line| text(&line.spans)).collect();
    let told = texts
        .iter()
        .position(|line| line.contains("could not be drawn: no program"));
    assert!(told.is_some_and(|at| at >= 1), "{texts:?}");
}

/// `inputs` with a diagram of `mermaid` that failed, so that the reason it
/// was not drawn is shown below its code.
fn with_failed_diagram(mut inputs: Inputs) -> Inputs {
    inputs.render_errors = crate::typeset::inputs::RenderErrors::Inline;
    let key = inputs.drawn(crate::typeset::images::ImageKey::rendered(
        "mermaid", "graph\n",
    ));
    let error = crate::typeset::images::ImageError::Diagram {
        name: "diagram".into(),
        reason: "no program".into(),
    };
    inputs.images.insert(key, Err(error));
    inputs
}

/// How many cells the line that tells why a diagram was not drawn starts in.
fn indent_of_the_reason(document: &Document, inputs: &Inputs) -> usize {
    let lines = layout(document, inputs);
    let told = (lines.iter().map(|line| text(&line.spans)))
        .find(|line| line.contains("could not be drawn"))
        .expect("the reason is shown below the code");
    told.len() - told.trim_start().len()
}

#[test]
fn the_line_below_a_code_block_starts_at_its_box_or_its_plain_indent() {
    let fenced = parse("```mermaid\ngraph\n```\n");
    let whole_file = Document::new(vec![Block::CodeBlock {
        language: Some("mermaid".into()),
        code: "graph\n".into(),
        whole_file: true,
    }]);
    let unpadded = || {
        let mut inputs = inputs();
        inputs.theme = inputs.theme.without_margins();
        inputs
    };
    // A coloured box, a frame, no padding, a whole file.
    assert_eq!(
        indent_of_the_reason(&fenced, &with_failed_diagram(inputs())),
        0
    );
    let plain = Inputs::new(Capabilities::plain(60));
    assert_eq!(
        indent_of_the_reason(&fenced, &with_failed_diagram(plain)),
        0
    );
    let plain = Inputs::new(Capabilities::plain(60));
    let mut plain_unpadded = with_failed_diagram(plain);
    plain_unpadded.theme = plain_unpadded.theme.without_margins();
    assert_eq!(indent_of_the_reason(&fenced, &plain_unpadded), 0);
    assert_eq!(
        indent_of_the_reason(&fenced, &with_failed_diagram(unpadded())),
        0
    );
    assert_eq!(
        indent_of_the_reason(&whole_file, &with_failed_diagram(inputs())),
        0
    );
}

#[test]
fn reading_mode_takes_a_language_label_only_from_a_padded_block_with_colours() {
    let label = |inputs: &Inputs| with_layout(inputs, 0, |layout, _, _| layout.code_colors().label);
    assert!(label(&inputs()).is_some());
    // Without colours there is no label colour.
    assert_eq!(label(&Inputs::new(Capabilities::plain(60))), None);
    let mut unpadded = inputs();
    unpadded.theme = unpadded.theme.without_margins();
    assert_eq!(label(&unpadded), None);
}

#[test]
fn reading_mode_code_without_colours_is_in_the_colour_of_the_text() {
    use crate::typeset::reading::page_look;
    use crate::typeset::reading::testing::kitty;
    let colours = |color| {
        let mut caps = kitty(80);
        caps.color = color;
        with_layout(&Inputs::new(caps), 0, |layout, _, _| {
            let code = layout.code_colors();
            let look = page_look(layout.look, &code, None, true, layout.caps, 20.0);
            (look.code_text, look.text)
        })
    };
    let (code, text) = colours(false);
    assert_eq!(code, text);
    // With colours the code has the code theme's.
    let (code, text) = colours(true);
    assert_ne!(code, text);
}

#[test]
fn reading_mode_is_told_of_the_frame_and_the_name_of_a_code_block() {
    use crate::typeset::reading::page_look;
    use crate::typeset::reading::testing::kitty;
    let looks = |color, change: fn(&mut Inputs)| {
        let mut caps = kitty(80);
        caps.color = color;
        let mut inputs = Inputs::new(caps);
        change(&mut inputs);
        with_layout(&inputs, 0, |layout, _, _| {
            let code = layout.code_colors();
            let look = page_look(layout.look, &code, None, true, layout.caps, 20.0);
            (look.code_frame, look.label, look.quote)
        })
    };
    // Without colours: a frame, and the name in the muted colour.
    let (frame, name, muted) = looks(false, |_| {});
    assert_eq!((frame, name), (true, Some(muted)));
    let (frame, name, _) = looks(false, |inputs| {
        inputs.theme.show_language_label = false;
    });
    assert_eq!((frame, name), (true, None));
    let (frame, name, _) = looks(false, |inputs| {
        inputs.theme = inputs.theme.clone().without_margins();
    });
    assert_eq!((frame, name), (false, None));
    // With colours the coloured box, and the name in its colour.
    let (frame, name, muted) = looks(true, |_| {});
    assert!(!frame && name.is_some_and(|name| name != muted), "{name:?}");
}

/// Python code of two lines in a fence, which gets a frame without colours.
const PYTHON: &str = "```python\nimport random\nprint(random.randint(0, 10))\n```\n";

/// The lines of `source` laid out without colours, `width` cells wide.
fn plain_rows(source: &str, width: u16) -> Vec<String> {
    (rows(source, &Inputs::new(Capabilities::plain(width))).into_iter())
        .map(|row| row.trim_start().to_owned())
        .collect()
}

#[test]
fn a_code_block_without_colours_has_a_frame_with_its_name_in_the_top_line() {
    let lines = plain_rows(PYTHON, 60);
    let top = format!("╭{} python ─╮", "─".repeat(45));
    let bottom = format!("╰{}╯", "─".repeat(54));
    assert!(lines.contains(&top), "{lines:?}");
    assert!(lines.contains(&bottom), "{lines:?}");
    let side = format!("│ import random{} │", " ".repeat(39));
    assert!(lines.contains(&side), "{lines:?}");
}

#[test]
fn a_frame_has_its_sides_on_every_row_and_the_sides_carry_no_place() {
    let inputs = Inputs::new(Capabilities::plain(60));
    let lines = layout(&parse(PYTHON), &inputs);
    let framed: Vec<&Line> = lines
        .iter()
        .filter(|line| text(&line.spans).starts_with('│'))
        .collect();
    assert_eq!(framed.len(), 2, "{:?}", rows_of(&parse(PYTHON), &inputs));
    for line in &framed {
        assert!(text(&line.spans).ends_with(" │"), "{}", text(&line.spans));
        assert!(line.spans[0].origins.is_empty());
    }
    let code = framed[0]
        .spans
        .iter()
        .find(|span| span.text.starts_with("import"));
    assert!(code.is_some_and(|span| !span.origins.is_empty()));
}

#[test]
fn a_frame_is_not_drawn_with_no_margins_with_colours_or_for_a_whole_file() {
    let unpadded = || {
        let mut inputs = Inputs::new(Capabilities::plain(60));
        inputs.theme = inputs.theme.without_margins();
        inputs
    };
    let whole_file = Document::new(vec![Block::CodeBlock {
        language: Some("python".into()),
        code: "import random\n".into(),
        whole_file: true,
    }]);
    let plain = Inputs::new(Capabilities::plain(60));
    let no_frame = |lines: Vec<String>, what: &str| {
        assert!(
            lines.iter().all(|line| !line.contains('╭')),
            "{what}: {lines:?}"
        );
    };
    no_frame(rows(PYTHON, &unpadded()), "no margins");
    no_frame(rows(PYTHON, &inputs()), "colours");
    no_frame(rows_of(&whole_file, &plain), "whole file");
    // The frame is there in the same block without those.
    assert!(rows(PYTHON, &plain).iter().any(|line| line.contains('╭')));
}

/// The spans of the top row of a block in `language` that can be copied,
/// `width` cells wide.
fn top_row_of(inputs: &Inputs, language: Option<&str>, width: usize) -> Vec<Span> {
    with_layout(inputs, 0, |layout, _, _| {
        let lines = layout.code_block(language, "x\n", (false, true), width);
        lines.into_iter().next().expect("a top row").spans
    })
}

/// `inputs` with the copy icon when `icon`.
fn with_icon(mut inputs: Inputs, icon: bool) -> Inputs {
    inputs.copy_icon = icon;
    inputs
}

#[test]
fn the_top_row_ends_in_the_copy_icon() {
    let coloured = || Inputs::new(Capabilities::kitty(60));
    let frame = || Inputs::new(Capabilities::plain(60));
    // A name of six narrow letters, one of two wide ones, one that fits at no
    // width here, and none.
    let long = "a-language-name-too-long-to-fit";
    let names = [("python", 6), ("漢字", 4), (long, long.len()), ("", 0)];
    for (icon, (language, cells)) in [false, true]
        .into_iter()
        .flat_map(|icon| names.map(|name| (icon, name)))
    {
        let inputs = (with_icon(coloured(), icon), with_icon(frame(), icon));
        for width in 1..=20 {
            let spans = top_row_of(&inputs.0, Some(language), width);
            // The name, two cells, the icon; without room for both, the name
            // goes first.
            let taken = |cells: usize| cells + 1 + 1;
            let both = icon && cells > 0 && taken(cells + 3) <= width;
            let alone = icon && !both && width >= 3;
            let named = !icon && cells > 0 && taken(cells) <= width;
            let pieces = if both {
                format!("{language}  ⧉")
            } else if alone {
                "⧉".into()
            } else if named {
                language.into()
            } else {
                String::new()
            };
            let taken: usize = match () {
                () if both => cells + 3,
                () if alone => 1,
                () if named => cells,
                () => 0,
            };
            let expected = match pieces.is_empty() {
                true => " ".repeat(width),
                false => format!("{}{pieces} ", " ".repeat(width - taken - 1)),
            };
            assert_eq!(text(&spans), expected, "{icon} {language} {width}");
            for span in spans.iter().filter(|span| span.text == "⧉") {
                assert!(span.style.fg.is_some() && span.style.bg.is_some());
                assert_eq!(span.style.bg, spans[0].style.bg);
            }
        }
        // The frame, from the narrowest block that has one: a rule, a space,
        // the pieces, a space, a rule and the corner.
        for width in 6..=20 {
            let room = |cells: usize| cells + 6 <= width;
            let both = icon && cells > 0 && room(cells + 3);
            let pieces = if both {
                format!("{language}  ⧉")
            } else if icon && room(1) {
                "⧉".into()
            } else if !icon && cells > 0 && room(cells) {
                language.into()
            } else {
                String::new()
            };
            let taken: usize = match () {
                () if both => cells + 3,
                () if icon => 1,
                () => cells,
            };
            let expected = match pieces.is_empty() {
                true => format!("╭{}╮", "─".repeat(width - 2)),
                false => format!("╭{} {pieces} ─╮", "─".repeat(width - 5 - taken)),
            };
            let top = text(&top_row_of(&inputs.1, Some(language), width));
            assert_eq!(top, expected, "{icon} {language} {width}");
        }
    }
}

#[test]
fn the_icon_stands_alone_without_a_name_and_not_where_nothing_can_be_copied() {
    let coloured = || Inputs::new(Capabilities::kitty(60));
    let frame = || Inputs::new(Capabilities::plain(60));
    // A look without names, and a block without a language, has the icon
    // alone.
    let nameless = |mut inputs: Inputs| {
        inputs.theme.show_language_label = false;
        with_icon(inputs, true)
    };
    let alone = format!("{}⧉ ", " ".repeat(18));
    let top = top_row_of(&nameless(coloured()), Some("python"), 20);
    assert_eq!(text(&top), alone);
    let top = top_row_of(&with_icon(coloured(), true), None, 20);
    assert_eq!(text(&top), alone);
    let rules = format!("╭{} ⧉ ─╮", "─".repeat(14));
    let top = top_row_of(&nameless(frame()), Some("python"), 20);
    assert_eq!(text(&top), rules);
    // None on front matter, on a whole file, nor without a top row.
    let whole_file = Document::new(vec![Block::CodeBlock {
        language: Some("python".into()),
        code: "import random\n".into(),
        whole_file: true,
    }]);
    let mut front = with_icon(frame(), true);
    front.front_matter = FrontMatterStyle::Code;
    let mut unpadded = with_icon(frame(), true);
    unpadded.theme = unpadded.theme.without_margins();
    let fence = parse(PYTHON);
    let front_matter = parse("---\ntitle: x\n---\n");
    for inputs in [with_icon(coloured(), true), with_icon(frame(), true)] {
        assert!(rows_of(&whole_file, &inputs).concat().contains("import"));
        assert!(!rows_of(&whole_file, &inputs).concat().contains('⧉'));
        assert!(rows_of(&fence, &inputs).concat().contains('⧉'));
    }
    for (document, inputs) in [(&front_matter, &front), (&fence, &unpadded)] {
        let rows = rows_of(document, inputs).concat();
        assert!(!rows.is_empty() && !rows.contains('⧉'), "{rows:?}");
    }
}

#[test]
fn a_block_under_six_cells_wide_has_no_frame_and_one_of_six_cells_has_one() {
    // The block as the layout gives it, at the width it is laid out in.
    let at = |width: usize| {
        let inputs = Inputs::new(Capabilities::plain(60));
        with_layout(&inputs, 0, |layout, _, _| {
            let lines = layout.code_block(Some("python"), "import random\n", (false, false), width);
            (lines.iter())
                .map(|line| text(&line.spans))
                .collect::<Vec<_>>()
        })
    };
    let narrow = at(5);
    assert!(narrow.iter().all(|line| !line.contains('╭')), "{narrow:?}");
    assert_eq!(narrow[0], "  imp", "{narrow:?}");
    let exact = at(6);
    assert_eq!(exact[0], "╭────╮", "{exact:?}");
    assert_eq!(exact[1], "│ im │", "{exact:?}");
}

#[test]
fn the_line_below_a_block_under_six_cells_starts_at_its_plain_indent() {
    // Too narrow for a frame, so the code keeps its plain indent, and what is
    // below it lines up with that indent.
    let below = |width: usize| {
        let plain = Inputs::new(Capabilities::plain(60));
        with_layout(&with_failed_diagram(plain), 0, |layout, _, _| {
            let mut lines = layout.code_block(Some("mermaid"), "graph\n", (false, false), width);
            let code = (Some("mermaid"), "graph\n", false);
            layout.code_end(code, width, 0, &mut lines);
            let told = lines
                .iter()
                .map(|line| text(&line.spans))
                .find(|line| line.trim_start().starts_with('✗'))
                .expect("the reason is shown below the code");
            told.len() - told.trim_start().len()
        })
    };
    assert_eq!(below(5), 2);
    assert_eq!(below(40), 0);
}
