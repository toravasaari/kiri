//! An HTML parser's reading of the HTML in a document, as the answer that kiri's reading is compared with.
//!
//! This is a parser's tree, not a browser's drawing: no style sheet and no
//! layout come into it, so a rule that is written on both sides, such as which
//! row of a table is its header, is not checked by the comparison, only the
//! structure is. comrak writes the HTML of a document, an HTML parser
//! (`scraper`, over html5ever) builds its tree, and that tree is mapped onto the shapes
//! kiri reads: centred blocks, `<details>`, lists, tables, headings and paragraphs.
//! What kiri reads, from `parse`, is mapped onto the same shapes. Only structure and
//! plain text are compared, not inline markup: comrak writes `<strong>` where
//! the outline has `**`, and a Markdown paragraph is a `<p>` of comrak's.
//!
//! The documents are made by a generator with a seed of its own, of the
//! elements of the table, whole, with blank lines anywhere. Where kiri
//! differs from the parser on purpose, they stay clear of it: a tag of a block
//! element is always at the start of a line, so that comrak reads it as an HTML
//! block and not as inline HTML in a paragraph; there is no broken HTML but
//! the `</p>` and `</li>` that may be left out; and the text has no Markdown
//! but the lists, which are written as Markdown or as `<ul>` and `<ol>`, with
//! a blank line round the Markdown ones. A list holds only items, an item only
//! text, a `<p>` and lists, and a list has at least one item. A table holds
//! rows of cells, a cell text, `<p>`, headings and lists, and has at least one
//! row; its `<caption>`, sections and rows are whole or have the end tags that
//! the parser lets them leave out. Text or another element directly in a list
//! or a table, a stray end tag in one, an `<li>` after an open `<div>` in an
//! item, more than 128 nested lists, a `colspan` or `rowspan`, and a table or
//! a `<pre>` in a cell are where kiri differs from the parser on purpose, so
//! the documents have none.

use std::collections::BTreeMap;
use std::fmt::Write;

use scraper::{ElementRef, Html};

use crate::typeset::model::{Block, Inline};
use crate::typeset::parse::parse_all;

/// What a document is, as far as the comparison goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shape {
    /// What a centring element holds.
    Centred(Vec<Shape>),
    /// The text of the summary, and the blocks.
    Details(String, Vec<Shape>),
    Heading(u8, String),
    /// The number of the first item of an `<ol>`, `None` for a `<ul>`, and
    /// the shapes in each item. Whether the list is tight is not compared.
    List(Option<u64>, Vec<Vec<Shape>>),
    /// Whether there is a header row, and the shapes in each cell of each
    /// row, the header row's first. A caption is the paragraph before it.
    Table(bool, Vec<Vec<Vec<Shape>>>),
    Paragraph(String),
    /// Kiri only: a block left as source, the name of the tag it starts with
    /// and the text outside its tags.
    Source(String, String),
}

/// `text` with runs of white space as one space and no white space at the
/// ends.
fn plain(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Pushes the paragraph that `run` is, if it holds any text, and empties it.
fn flush(run: &mut String, out: &mut Vec<Shape>) {
    let text = plain(run);
    run.clear();
    if !text.is_empty() {
        out.push(Shape::Paragraph(text));
    }
}

/// `shapes` as the blocks of a centring element: the ones it holds, in one
/// level, and none when it holds none.
fn centred(shapes: Vec<Shape>) -> Option<Shape> {
    let mut inner = Vec::new();
    for shape in shapes {
        match shape {
            Shape::Centred(more) => inner.extend(more),
            shape => inner.push(shape),
        }
    }
    (!inner.is_empty()).then_some(Shape::Centred(inner))
}

// ---------- the browser ----------

pub fn comrak_html(source: &str) -> String {
    let mut options = crate::typeset::parse::options();
    options.render.r#unsafe = true;
    comrak::markdown_to_html(source, &options)
}

fn is_centred(element: &ElementRef<'_>) -> bool {
    (element.value().attr("align")).is_some_and(|align| align.trim().eq_ignore_ascii_case("center"))
}

/// The text of `element`, with a space for each `<br>` and one at each end
/// of a heading, which a browser draws in a box of its own.
fn text_of(element: ElementRef<'_>) -> String {
    let mut text = String::new();
    for child in element.children() {
        if let Some(inner) = ElementRef::wrap(child) {
            match inner.value().name() {
                "br" => text.push(' '),
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    text.push(' ');
                    text.push_str(&text_of(inner));
                    text.push(' ');
                }
                _ => text.push_str(&text_of(inner)),
            }
        } else if let Some(part) = child.value().as_text() {
            text.push_str(part);
        }
    }
    text
}

/// What a browser reads of the HTML `html`.
pub fn browser(html: &str) -> Vec<Shape> {
    let fragment = Html::parse_fragment(html);
    let mut out = Vec::new();
    let mut run = String::new();
    walk(fragment.root_element(), None, &mut out, &mut run);
    flush(&mut run, &mut out);
    out
}

/// The shapes in `element`, but for the child `skip`.
fn walk(
    element: ElementRef<'_>,
    skip: Option<ElementRef<'_>>,
    out: &mut Vec<Shape>,
    run: &mut String,
) {
    for child in element.children() {
        let Some(inner) = ElementRef::wrap(child) else {
            if let Some(part) = child.value().as_text() {
                run.push_str(part);
            }
            continue;
        };
        if skip.is_some_and(|skip| skip == inner) {
            continue;
        }
        let name = inner.value().name();
        match name {
            "br" => run.push(' '),
            "p" | "summary" => {
                flush(run, out);
                let text = plain(&text_of(inner));
                let shape = (!text.is_empty()).then_some(Shape::Paragraph(text));
                push_aligned(out, &inner, shape);
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                flush(run, out);
                let level = name.as_bytes()[1] - b'0';
                let text = plain(&text_of(inner));
                let shape = (!text.is_empty()).then_some(Shape::Heading(level, text));
                push_aligned(out, &inner, shape);
            }
            "div" | "center" => {
                flush(run, out);
                let mut shapes = Vec::new();
                let mut own = String::new();
                walk(inner, None, &mut shapes, &mut own);
                flush(&mut own, &mut shapes);
                if name == "center" || is_centred(&inner) {
                    out.extend(centred(shapes));
                } else {
                    out.extend(shapes);
                }
            }
            "details" => {
                flush(run, out);
                let summary = inner
                    .children()
                    .filter_map(ElementRef::wrap)
                    .find(|child| child.value().name() == "summary");
                let mut shapes = Vec::new();
                let mut own = String::new();
                walk(inner, summary, &mut shapes, &mut own);
                flush(&mut own, &mut shapes);
                let summary = summary.map(|summary| plain(&text_of(summary)));
                let summary = summary.unwrap_or_else(|| "Details".to_owned());
                out.push(Shape::Details(summary, shapes));
            }
            "table" => {
                flush(run, out);
                table(inner, out);
            }
            "ul" | "ol" => {
                flush(run, out);
                // Plain digits only. A browser reads any integer (`5x` is 5,
                // `-3` is -3), kiri one to nine digits, else 1; the generator
                // writes one to nine digits, where they agree.
                let start = (name == "ol").then(|| {
                    let start = inner.value().attr("start");
                    start
                        .and_then(|start| start.trim().parse().ok())
                        .unwrap_or(1)
                });
                let items = (inner.children().filter_map(ElementRef::wrap))
                    .filter(|item| item.value().name() == "li")
                    .map(|item| {
                        let mut shapes = Vec::new();
                        let mut own = String::new();
                        walk(item, None, &mut shapes, &mut own);
                        flush(&mut own, &mut shapes);
                        shapes
                    })
                    .collect();
                out.push(Shape::List(start, items));
            }
            // Other elements, such as `<b>`, are the text in them.
            _ => walk(inner, None, out, run),
        }
    }
}

/// The shapes of the cells of a row, and whether they are all `<th>`.
fn browser_row(row: ElementRef<'_>) -> (Vec<Vec<Shape>>, bool) {
    let cells: Vec<ElementRef<'_>> = (row.children().filter_map(ElementRef::wrap))
        .filter(|cell| matches!(cell.value().name(), "td" | "th"))
        .collect();
    let all_th = cells.iter().all(|cell| cell.value().name() == "th");
    let shapes = (cells.into_iter())
        .map(|cell| {
            let mut shapes = Vec::new();
            let mut own = String::new();
            walk(cell, None, &mut shapes, &mut own);
            flush(&mut own, &mut shapes);
            shapes
        })
        .collect();
    (shapes, all_th)
}

/// The caption of `table` as a paragraph above it, then the table: what a
/// browser draws; the rules are written here as in `tables.rs`. The header
/// row is the first row when it is in a `<thead>` or holds only `<th>`, a
/// `<tfoot>` comes last, and a row of no cell is none.
fn table(table: ElementRef<'_>, out: &mut Vec<Shape>) {
    let children: Vec<ElementRef<'_>> = table.children().filter_map(ElementRef::wrap).collect();
    let caption = children
        .iter()
        .find(|child| child.value().name() == "caption");
    if let Some(caption) = caption {
        let text = plain(&text_of(*caption));
        if !text.is_empty() {
            out.push(Shape::Paragraph(text));
        }
    }
    // The rows, each with whether it is in a `<thead>`, and the footer's.
    let (mut rows, mut foot) = (Vec::new(), Vec::new());
    for child in &children {
        let name = child.value().name();
        let trs: Vec<ElementRef<'_>> = match name {
            "tr" => vec![*child],
            "thead" | "tbody" | "tfoot" => (child.children().filter_map(ElementRef::wrap))
                .filter(|row| row.value().name() == "tr")
                .collect(),
            _ => continue,
        };
        for row in trs {
            let (cells, all_th) = browser_row(row);
            if cells.is_empty() {
                continue;
            }
            match name {
                "tfoot" => foot.push((cells, all_th, false)),
                name => rows.push((cells, all_th, name == "thead")),
            }
        }
    }
    rows.extend(foot);
    let header = rows
        .first()
        .is_some_and(|(_, all_th, in_head)| *in_head || *all_th);
    out.push(Shape::Table(
        header,
        rows.into_iter().map(|(cells, ..)| cells).collect(),
    ));
}

/// Pushes `shape`, centred when the element has `align="center"`.
fn push_aligned(out: &mut Vec<Shape>, element: &ElementRef<'_>, shape: Option<Shape>) {
    let Some(shape) = shape else { return };
    match is_centred(element) {
        true => out.extend(centred(vec![shape])),
        false => out.push(shape),
    }
}

// ---------- kiri's reading ----------

/// The text of `inlines`: tags are no text, an image is its address.
fn inline_text(inlines: &[Inline]) -> String {
    let mut text = String::new();
    for inline in inlines {
        match inline {
            Inline::Text(part) | Inline::Code(part) => text.push_str(part),
            Inline::SoftBreak | Inline::LineBreak => text.push(' '),
            Inline::Image(image) => write!(text, "[img:{}]", image.url).unwrap(),
            Inline::Emphasis(inner)
            | Inline::Strong(inner)
            | Inline::Strikethrough(inner)
            | Inline::Kbd(inner)
            | Inline::Mark(inner)
            | Inline::Subscript(inner)
            | Inline::Superscript(inner)
            | Inline::Underline(inner)
            | Inline::Link { content: inner, .. } => text.push_str(&inline_text(inner)),
            Inline::Html(_) | Inline::Anchor(_) | Inline::Formula { .. } => {}
        }
    }
    text
}

/// `source` without its tags.
fn without_tags(source: &str) -> String {
    let (mut text, mut in_tag) = (String::new(), false);
    for c in source.chars() {
        match (c, in_tag) {
            ('<', _) => in_tag = true,
            ('>', true) => {
                in_tag = false;
                text.push(' ');
            }
            (c, false) => text.push(c),
            _ => {}
        }
    }
    text
}

fn kiri_blocks(blocks: &[Block]) -> Vec<Shape> {
    let mut out = Vec::new();
    for block in blocks {
        match block {
            Block::Paragraph(content) => {
                let text = plain(&inline_text(content));
                if !text.is_empty() {
                    out.push(Shape::Paragraph(text));
                }
            }
            Block::Heading { level, content, .. } => {
                out.push(Shape::Heading(*level, plain(&inline_text(content))));
            }
            Block::Centered(inner) => out.extend(centred(kiri_blocks(inner))),
            Block::List(list) => out.push(Shape::List(
                list.start,
                (list.items.iter())
                    .map(|item| kiri_blocks(&item.blocks))
                    .collect(),
            )),
            Block::Details { summary, blocks } => out.push(Shape::Details(
                plain(&inline_text(summary)),
                kiri_blocks(blocks),
            )),
            Block::Table(table) => {
                let cells = |cells: &[crate::typeset::model::TableCell]| -> Vec<Vec<Shape>> {
                    cells
                        .iter()
                        .map(|cell| kiri_blocks(cell.blocks()))
                        .collect()
                };
                let header = table.header_cells().map(cells);
                let body = table.body_cells(0..table.row_count()).unwrap_or_default();
                let rows = header
                    .iter()
                    .cloned()
                    .chain(body.iter().map(|row| cells(row)));
                out.push(Shape::Table(table.has_header(), rows.collect()));
            }
            Block::Html(source) => {
                let text = plain(&without_tags(source));
                if !text.is_empty() {
                    let tag = (source.trim_start().strip_prefix('<'))
                        .map(|rest| rest.trim_start_matches('/'))
                        .and_then(|rest| rest.split(|c: char| !c.is_ascii_alphanumeric()).next())
                        .unwrap_or_default();
                    out.push(Shape::Source(tag.to_ascii_lowercase(), text));
                }
            }
            other => panic!("the comparison has no shape for {other:?}"),
        }
    }
    out
}

/// What kiri reads of `source`.
pub fn kiri(source: &str) -> Vec<Shape> {
    kiri_blocks(&parse_all(source).blocks)
}

// ---------- the documents ----------

/// A generator of numbers, with a seed.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

struct Generator {
    rng: Rng,
    /// Whether there is no blank line to be, as in a heading or a summary:
    /// one holds text, and what a blank line makes in it, a block of
    /// Markdown, is a fault of its own that the comparison stays clear of.
    tight: bool,
    /// Whether a cell of a table is being made: a `<p>` in it is whole, as a
    /// blank line in one makes a block of Markdown and a tag shown dim, which
    /// a cell does not show.
    cell: bool,
    /// The words made so far, which are numbered.
    words: usize,
    out: String,
}

impl Generator {
    fn word(&mut self) -> String {
        self.words += 1;
        format!("w{}", self.words)
    }

    /// The text between pieces: nothing, a space, a line break, or a blank
    /// line. A tag of a block element is at the start of a line.
    fn separate(&mut self, block_tag: bool) {
        let between = ["", " ", "\n", "\n", "\n\n", "\n\n"];
        let mut between = between[self.rng.below(6) as usize];
        if self.tight && between == "\n\n" {
            between = "\n";
        }
        if block_tag && !between.contains('\n') {
            between = "\n";
        }
        self.out.push_str(between);
    }

    /// A tag of a block element.
    fn tag(&mut self, tag: &str) {
        self.separate(true);
        self.out.push_str(tag);
    }

    /// Words, with a `<b>` or a `<br>` among them sometimes.
    fn text(&mut self) {
        self.separate(false);
        for at in 0..1 + self.rng.below(3) {
            if at > 0 {
                self.out.push(' ');
            }
            let word = self.word();
            match self.rng.below(6) {
                0 => write!(self.out, "<b>{word}</b>").unwrap(),
                1 => write!(self.out, "{word}<br>").unwrap(),
                _ => self.out.push_str(&word),
            }
        }
    }

    fn align(&mut self) -> &'static str {
        ["", " align=\"center\""][self.rng.below(2) as usize]
    }

    /// A number of 1 to 9 digits, from 1.
    fn number(&mut self) -> String {
        let digits = 1 + self.rng.below(9);
        let mut number = (1 + self.rng.below(9)).to_string();
        for _ in 1..digits {
            number.push_str(&self.rng.below(10).to_string());
        }
        number
    }

    /// A `<ul>` or an `<ol>` of items, with or without `</li>`.
    fn html_list(&mut self, depth: usize) {
        let name = ["ul", "ol"][self.rng.below(2) as usize];
        let start = match name == "ol" && self.rng.below(2) == 0 {
            true => format!(" start=\"{}\"", self.number()),
            false => String::new(),
        };
        self.tag(&format!("<{name}{start}>"));
        for _ in 0..1 + self.rng.below(3) {
            self.tag("<li>");
            match self.rng.below(6) {
                0..=1 => self.text(),
                2 | 3 => {
                    self.text();
                    if depth < 3 {
                        self.html_list(depth + 1);
                        if self.rng.below(3) == 0 {
                            self.text();
                        }
                    }
                }
                4 => {
                    self.tag("<p>");
                    let tight = self.tight;
                    self.tight = tight || self.cell;
                    self.text();
                    self.tight = tight;
                    if self.rng.below(4) > 0 {
                        self.tag("</p>");
                    }
                }
                _ if depth < 3 => self.html_list(depth + 1),
                _ => self.text(),
            }
            // An `<li>` may leave out its end tag.
            if self.rng.below(3) > 0 {
                self.tag("</li>");
            }
        }
        self.tag(&format!("</{name}>"));
    }

    /// A `<table>` of rows of cells. It has a caption, a header row of `<th>`
    /// in a `<thead>` or alone, and a footer, sometimes; the end tags that a
    /// browser lets be left out are left out sometimes.
    fn html_table(&mut self, depth: usize) {
        self.tag("<table>");
        let caption = self.rng.below(4) == 0;
        if caption {
            self.tag("<caption>");
            self.tight = true;
            self.text();
            self.tag("</caption>");
            self.tight = false;
        }
        match self.rng.below(4) {
            0 => {
                self.tag("<thead>");
                self.row(depth, true);
                self.end("</thead>");
            }
            1 => self.row(depth, true),
            _ => {}
        }
        if self.rng.below(3) == 0 {
            self.tag("<tbody>");
            for _ in 0..1 + self.rng.below(2) {
                self.row(depth, false);
            }
            self.end("</tbody>");
        } else {
            for _ in 0..1 + self.rng.below(3) {
                self.row(depth, false);
            }
        }
        if self.rng.below(4) == 0 {
            self.tag("<tfoot>");
            self.row(depth, false);
            self.end("</tfoot>");
        }
        // A caption may come after the rows too.
        if !caption && self.rng.below(6) == 0 {
            self.tag("<caption>");
            self.tight = true;
            self.text();
            self.tag("</caption>");
            self.tight = false;
        }
        self.tag("</table>");
    }

    /// An end tag that a browser lets be left out, left out sometimes.
    fn end(&mut self, tag: &str) {
        if self.rng.below(3) > 0 {
            self.tag(tag);
        }
    }

    /// A `<tr>` of one to three cells, of `<th>` when `head`.
    fn row(&mut self, depth: usize, head: bool) {
        self.tag("<tr>");
        for _ in 0..1 + self.rng.below(3) {
            let name = if head || self.rng.below(8) == 0 {
                "th"
            } else {
                "td"
            };
            self.tag(&format!("<{name}>"));
            self.cell = true;
            match self.rng.below(6) {
                0..=2 => self.text(),
                3 => {
                    self.tag("<p>");
                    self.tight = true;
                    self.text();
                    self.tight = false;
                    if self.rng.below(4) > 0 {
                        self.tag("</p>");
                    }
                }
                4 if depth < 3 => self.html_list(depth + 1),
                4 => self.text(),
                _ => {
                    self.tag("<h3>");
                    self.tight = true;
                    self.text();
                    self.tag("</h3>");
                    self.tight = false;
                    if self.rng.below(2) == 0 {
                        self.text();
                    }
                }
            }
            self.cell = false;
            self.end(&format!("</{name}>"));
        }
        self.end("</tr>");
    }

    /// A list of Markdown, with a blank line before and after, and bullets
    /// in the items of it sometimes.
    fn markdown_list(&mut self) {
        let ordered = self.rng.below(2) == 0;
        let first = self.number();
        self.out.push_str("\n\n");
        for at in 0..1 + self.rng.below(3) {
            let marker = match ordered {
                true => format!("{}. ", first.parse::<u64>().unwrap() + at),
                false => "- ".to_owned(),
            };
            let word = self.word();
            writeln!(self.out, "{marker}{word}").unwrap();
            if self.rng.below(3) == 0 {
                let word = self.word();
                writeln!(self.out, "{}- {word}", " ".repeat(marker.len())).unwrap();
            }
        }
        self.out.push('\n');
    }

    fn block(&mut self, depth: usize) {
        match self.rng.below(if depth < 3 { 18 } else { 6 }) {
            0..=2 => self.text(),
            3 => {
                self.separate(true);
                let word = self.word();
                write!(self.out, "## {word}").unwrap();
            }
            4 => {
                let align = self.align();
                self.tag(&format!("<p{align}>"));
                for _ in 0..1 + self.rng.below(2) {
                    self.text();
                }
                // A `<p>` may leave out its end tag.
                if self.rng.below(4) > 0 {
                    self.tag("</p>");
                }
            }
            5 => {
                let level = 1 + self.rng.below(2);
                let align = self.align();
                self.tag(&format!("<h{level}{align}>"));
                self.tight = true;
                self.text();
                self.tag(&format!("</h{level}>"));
                self.tight = false;
            }
            6..=7 => {
                let (name, align) = match self.rng.below(4) {
                    0 => ("center", ""),
                    _ => ("div", self.align()),
                };
                self.tag(&format!("<{name}{align}>"));
                self.blocks(depth + 1);
                self.tag(&format!("</{name}>"));
            }
            10 | 11 | 16 => self.html_list(depth),
            12 | 13 | 17 => self.markdown_list(),
            14 | 15 => self.html_table(depth),
            _ => {
                self.tag("<details>");
                if self.rng.below(3) > 0 {
                    self.tag("<summary>");
                    self.tight = true;
                    self.text();
                    self.tag("</summary>");
                    self.tight = false;
                }
                self.blocks(depth + 1);
                self.tag("</details>");
            }
        }
    }

    fn blocks(&mut self, depth: usize) {
        for _ in 0..self.rng.below(4) {
            self.block(depth);
        }
    }
}

/// The document of seed `seed`.
pub fn document(seed: u64) -> String {
    let mut generator = Generator {
        rng: Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1),
        tight: false,
        cell: false,
        words: 0,
        out: String::new(),
    };
    for _ in 0..4 {
        generator.rng.next();
    }
    for _ in 0..1 + generator.rng.below(4) {
        generator.block(0);
    }
    generator.out.push('\n');
    generator.out
}

// ---------- the comparison ----------

/// The words that a shape centres, and the places that a shape shows: the
/// facts that tell why two readings of a document differ.
#[derive(Default, PartialEq, Eq)]
struct Facts {
    centred: BTreeMap<String, usize>,
    details: Vec<String>,
    headings: Vec<(u8, String)>,
    /// The first number and the count of items of each list.
    lists: Vec<(Option<u64>, usize)>,
    /// Whether each table has a header row, and how many rows it has.
    tables: Vec<(bool, usize)>,
    /// The tag that the first block left as source starts with.
    source: Option<String>,
}

fn facts(shapes: &[Shape], centred: bool, into: &mut Facts) {
    for shape in shapes {
        match shape {
            Shape::Centred(inner) => facts(inner, true, into),
            Shape::Details(summary, inner) => {
                into.details.push(summary.clone());
                facts(inner, false, into);
            }
            Shape::List(start, items) => {
                into.lists.push((*start, items.len()));
                for item in items {
                    facts(item, centred, into);
                }
            }
            Shape::Table(header, rows) => {
                into.tables.push((*header, rows.len()));
                for cell in rows.iter().flatten() {
                    facts(cell, centred, into);
                }
            }
            Shape::Heading(level, text) => {
                into.headings.push((*level, text.clone()));
                if centred {
                    for word in text.split(' ') {
                        *into.centred.entry(word.to_owned()).or_default() += 1;
                    }
                }
            }
            Shape::Paragraph(text) | Shape::Source(_, text) => {
                if let Shape::Source(tag, _) = shape {
                    into.source.get_or_insert_with(|| tag.clone());
                }
                if centred {
                    for word in text.split(' ') {
                        *into.centred.entry(word.to_owned()).or_default() += 1;
                    }
                }
            }
        }
    }
}

/// Why `kiri` differs from `browser`, as the first of these that is so.
fn why(browser: &[Shape], kiri: &[Shape]) -> String {
    let (mut b, mut k) = (Facts::default(), Facts::default());
    facts(browser, false, &mut b);
    facts(kiri, false, &mut k);
    if let Some(tag) = k.source {
        format!(
            "a block left as source, which a browser reads: {}",
            match tag.is_empty() {
                true => "starts with text".to_owned(),
                false => format!("starts with <{tag}>"),
            }
        )
    } else if b.centred != k.centred {
        "words centred or not centred".to_owned()
    } else if b.details != k.details {
        "details lost, made or cut".to_owned()
    } else if b.lists != k.lists {
        "lists lost, made, or with other items or numbers".to_owned()
    } else if b.tables != k.tables {
        "tables lost, made, or with other rows or a header row".to_owned()
    } else if b.headings != k.headings {
        "headings lost or made".to_owned()
    } else {
        "the same words and places, in other paragraphs or another order".to_owned()
    }
}

/// How many documents of the corpus there are.
pub const DOCUMENTS: u64 = 600;

/// The result of reading the corpus: how many documents differ from a
/// browser's reading under `reading`, and why, with the least seed of each
/// reason.
pub fn compare(reading: fn(&str) -> Vec<Shape>) -> String {
    let mut reasons: BTreeMap<String, (usize, u64)> = BTreeMap::new();
    let mut differ = 0;
    for seed in 0..DOCUMENTS {
        let source = document(seed);
        let (browser, read) = (browser(&comrak_html(&source)), reading(&source));
        if browser != read {
            differ += 1;
            reasons.entry(why(&browser, &read)).or_insert((0, seed)).0 += 1;
        }
    }
    let mut report = format!("{differ} of {DOCUMENTS} documents differ from a browser\n");
    for (reason, (count, first)) in reasons {
        writeln!(report, "  {count:4}  {reason} (first: seed {first})").unwrap();
    }
    report
}

/// Whether `shapes` hold a list, at any depth.
fn has_list(shapes: &[Shape]) -> bool {
    shapes.iter().any(|shape| match shape {
        Shape::List(..) => true,
        Shape::Centred(inner) | Shape::Details(_, inner) => has_list(inner),
        _ => false,
    })
}

/// How many documents of the corpus have a list in them, as a browser reads
/// them: the count that tells that no difference is not for want of lists.
pub fn with_lists() -> usize {
    (0..DOCUMENTS)
        .filter(|seed| has_list(&browser(&comrak_html(&document(*seed)))))
        .count()
}

/// Whether `shapes` hold a table, at any depth.
fn has_table(shapes: &[Shape]) -> bool {
    shapes.iter().any(|shape| match shape {
        Shape::Table(..) => true,
        Shape::Centred(inner) | Shape::Details(_, inner) => has_table(inner),
        Shape::List(_, items) => items.iter().any(|item| has_table(item)),
        _ => false,
    })
}

/// How many documents of the corpus have a table in them, as a browser reads
/// them: the count that tells that no difference is not for want of tables.
pub fn with_tables() -> usize {
    (0..DOCUMENTS)
        .filter(|seed| has_table(&browser(&comrak_html(&document(*seed)))))
        .count()
}

/// Whether `source` reads as a browser reads it.
pub fn agrees(source: &str, reading: fn(&str) -> Vec<Shape>) -> bool {
    browser(&comrak_html(source)) == reading(source)
}
