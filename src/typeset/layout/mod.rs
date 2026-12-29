//! Document model to styled lines of a fixed width.
//!
//! This is the cell layout engine: the pen that the driver (`typeset::driver`)
//! gives the pieces of a document to, and the layout of each kind of block,
//! which has a file beside this one (code, lists, quotes, front matter,
//! tables). It reads the images that are loaded and never loads one.
//!
//! What does not belong here is the walk over the document, which is the
//! driver's; word wrapping, tables and colours, which have
//! theirs; pixels; and anything about a terminal's bytes or a key.
//!
//! A new block kind gets a file of its own in the typesetting engine
//! (`src/typeset/layout/`), and its pixel layout goes to the reading
//! engine (`src/typeset/reading/`). Bytes go to the terminal layer
//! (`src/present/`).

pub mod highlight;
pub mod layers;
pub mod script;
pub mod table;

mod centred;
mod code;
mod definition;
mod embed;
mod front_matter;
mod header;
mod heading;
mod image_block;
mod image_file;
mod inlines;
mod list;
mod marking;
pub(crate) mod page_boxes;
mod pdf_page;
mod quote;
pub(crate) mod rows;
#[cfg(test)]
pub(crate) mod summary;

pub use code::CodeColors;
pub(crate) use code::{code_rows, columns, expand_tabs, shown_line};
pub(crate) use front_matter::texts_hidden;
pub(crate) use pdf_page::{page_failed, rows_on_page};

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

use crate::typeset::block::{BlockId, Blocks};
use crate::typeset::caps::Capabilities;
use crate::typeset::color::Color;
use crate::typeset::driver::{Basis, Pen, Piece, Saved, Shape, Stack};
use crate::typeset::grid::{Grid, table_part};
use crate::typeset::images::page_links::LinkMarks;
use crate::typeset::images::size::{self, Placement, Shows};
use crate::typeset::images::{ImageError, ImageKey, Images, Source};
use crate::typeset::images::{Looks, diagram_look_for};
use crate::typeset::inputs::{
    FrontMatterStyle, Headings, Inputs, NearPages, RenderErrors, TableRows,
};
use crate::typeset::marking::Marking;
use crate::typeset::model::{Block, Inline, Table};
use crate::typeset::rendition::{self, PictureState, RenditionKind};
use crate::typeset::stretch::Tables;
use crate::typeset::style::{Band, Line, Loading, Origin, Span, Style, push, push_span};
use crate::typeset::text::{self, Cursor};
use crate::typeset::theme::Look;
use crate::typeset::walk::Walk;
use crate::typeset::wrap::{split, wrap};

/// What a line says of the loading image `key`: shown by `above` lines
/// above it too, and with `band` drawn over it where the terminal places
/// bands. This is the one place that decides it, for the text layout and
/// the reading mode alike; the writer, the presenter and the model of the
/// screen draw what the line holds.
pub(crate) fn loading(caps: &Capabilities, key: ImageKey, above: usize, band: Band) -> Loading {
    Loading {
        key,
        above,
        band: caps.places_bands().then_some(band),
    }
}

/// Where an image block stands in the room it has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Align {
    /// At the left edge, as images and diagrams are.
    Left,
    /// In the middle, as a formula is.
    Centre,
}

/// What a layout takes from its inputs once, however many files and steps
/// it is made in: the look, the width of the text and its margin.
#[derive(Debug)]
pub(crate) struct Derived {
    look: Look,
    looks: Looks,
    width: usize,
    margin: usize,
}

impl Derived {
    /// What a layout with `inputs` takes from them.
    pub(crate) fn new(inputs: &Inputs) -> Self {
        let Inputs {
            caps,
            theme,
            headings,
            diagram_panel,
            ..
        } = inputs;
        // Without colours, the layout leaves out what only shows a colour, such
        // as heading fills and the padding around inline code. The built-in
        // theme's greys follow the terminal's palette, which may hide them.
        let adjusted;
        let looks = Looks {
            diagram_base: diagram_look_for(theme, caps, *diagram_panel),
            headings: crate::typeset::inputs::heading_look(
                *headings,
                false,
                theme,
                caps,
                inputs.marking(),
            ),
            page: inputs.page_room(),
            fonts: inputs.fonts.clone(),
        };
        let theme = if !caps.color {
            adjusted = theme.clone().without_colors();
            &adjusted
        } else if theme.built_in {
            adjusted = theme
                .clone()
                .with_visible_greys(&caps.palette, caps.background);
            &adjusted
        } else {
            theme
        };
        let look = Look::new(theme, caps);
        let mut width = usize::from(caps.width);
        if look.max_width > 0 {
            width = width.min(usize::from(look.max_width));
        }
        let width = width.max(10);
        // Everything but headings keeps text_margin free on both sides.
        let margin = look.text_margin(width);
        Self {
            look,
            looks,
            width,
            margin,
        }
    }

    /// What `lay_out` returns for a layout with `inputs` of the document
    /// numbered `number`, given the width of the text and its margin, with
    /// the blocks that are laid out added to `blocks`, and the keys of the
    /// images numbered `keys`.
    fn with_layout<T>(
        &self,
        inputs: &Inputs,
        number: usize,
        keys: usize,
        blocks: &mut Blocks,
        lay_out: impl FnOnce(&Layout, usize, usize) -> T,
    ) -> T {
        let Inputs {
            images,
            caps,
            front_matter,
            headings,
            table_rows,
            render_errors,
            copy_icon,
            tables,
            near_pages,
            zoom,
            link_marks,
            ..
        } = inputs;
        let marks = RefCell::new(Marks::new(std::mem::take(blocks)));
        let cursor = Cell::new(Cursor::off());
        let layout = Layout {
            marks: &marks,
            cursor: &cursor,
            images,
            caps,
            look: &self.look,
            front_matter: *front_matter,
            headings: *headings,
            table_rows: *table_rows,
            render_errors: *render_errors,
            copy_icon: *copy_icon,
            document: number,
            keys,
            looks: &self.looks,
            // The row below for the shell's prompt or the pager's status line.
            reserved: 1,
            embed_width: None,
            centre: false,
            tables: tables.as_ref(),
            near_pages: near_pages.as_ref(),
            zoom: *zoom,
            link_marks: *link_marks,
            marking: inputs.marking(),
            behind: None,
        };
        let laid_out = lay_out(&layout, self.width, self.margin);
        *blocks = marks.into_inner().table;
        laid_out
    }
}

/// What `lay_out` returns for a layout with `inputs` of the document
/// numbered `number`, given the width of the text and its margin, with the
/// blocks that are laid out added to `blocks`, and the keys of the images
/// numbered `keys`.
#[cfg(test)]
fn with_layout_in<T>(
    inputs: &Inputs,
    number: usize,
    keys: usize,
    blocks: &mut Blocks,
    lay_out: impl FnOnce(&Layout, usize, usize) -> T,
) -> T {
    Derived::new(inputs).with_layout(inputs, number, keys, blocks, lay_out)
}

/// The cell layout engine's pen: it lays each piece out in cells, `lead`
/// cells in and `inner` cells wide, and cuts nothing, since every piece is
/// its own.
pub(crate) struct Cells<'a> {
    layout: Layout<'a>,
    width: usize,
    margin: usize,
    lead: usize,
    inner: usize,
    /// The code block whose stretches are being laid out.
    stretching: code::Stretching,
    /// The long table whose stretches are being laid out.
    rowing: Option<rows::Open>,
}

/// What a page of reading mode needs of the layout it is made for.
pub(crate) struct PageInputs<'a> {
    pub look: &'a Look,
    pub code: CodeColors,
    /// How the characters that turn or hide text are marked, if they are.
    pub marking: Option<Marking>,
    pub stripes: bool,
    /// Whether front matter is shown as code, and not as a table.
    pub front_matter_as_code: bool,
    pub images: &'a Images,
    pub inline_errors: bool,
    /// The number of the document and the fingerprint of how diagrams are
    /// drawn.
    pub shown: (usize, u64),
    pub caps: &'a Capabilities,
    /// The run's zoom in whole percent.
    pub zoom: u16,
}

/// `lay_out` given the pen of the layout with `inputs`, whose look is
/// `derived`, of the document numbered `number`, whose images' keys carry
/// `keys`, with the blocks that are laid out looked up in `blocks`.
pub(crate) fn with_cells<T>(
    inputs: &Inputs,
    derived: &Derived,
    (number, keys): (usize, usize),
    blocks: &mut Blocks,
    lay_out: impl FnOnce(Cells) -> T,
) -> T {
    derived.with_layout(inputs, number, keys, blocks, |layout, width, margin| {
        lay_out(Cells {
            layout: *layout,
            width,
            margin,
            lead: margin,
            inner: width - 2 * margin,
            stretching: Default::default(),
            rowing: None,
        })
    })
}

/// What the cell pen keeps from one piece to the next, owned, so that a
/// layout that stops can go on with a pen made again.
#[derive(Debug, Clone)]
pub(crate) struct CellsSaved {
    /// The rows the layout leaves to others.
    reserved: u16,
    cursor: Cursor,
    /// The place of the piece laid out last.
    path: Vec<usize>,
    /// The code block that is open between two of its stretches.
    stretching: Option<code::OpenSaved>,
    /// The long table that is open between two of its stretches.
    rowing: Option<rows::Open>,
}

impl CellsSaved {
    /// Whether a code block is open between two of its stretches and is
    /// highlighted.
    pub(crate) fn highlighted(&self) -> bool {
        (self.stretching.as_ref()).is_some_and(code::OpenSaved::highlighted)
    }
}

impl Default for CellsSaved {
    /// What a pen is made with: the shell's prompt or the pager's status
    /// line below, and nothing laid out.
    fn default() -> Self {
        Self {
            reserved: 1,
            cursor: Cursor::off(),
            path: Vec::new(),
            stretching: None,
            rowing: None,
        }
    }
}

impl Cells<'_> {
    /// What the pen keeps from one piece to the next.
    pub(crate) fn save(&self) -> CellsSaved {
        CellsSaved {
            reserved: self.layout.reserved,
            cursor: self.layout.cursor.get(),
            path: self.layout.marks.borrow().path.clone(),
            stretching: self.stretching.save(),
            rowing: self.rowing.clone(),
        }
    }

    /// Puts the pen where `saved` was, whose open code block is a block of
    /// `walk`.
    pub(crate) fn restore(&mut self, saved: &CellsSaved, walk: &Walk) {
        self.layout.reserved = saved.reserved;
        self.layout.cursor.set(saved.cursor);
        self.layout.marks.borrow_mut().path.clone_from(&saved.path);
        self.stretching = Default::default();
        self.rowing.clone_from(&saved.rowing);
        if let Some(open) = &saved.stretching
            && let Some(block) = walk.block(open.path())
        {
            self.reopen(block, open);
        }
    }

    /// The layout's width, which reading mode sets its own width in, or the
    /// text's when that is wider.
    pub(crate) fn window(&self) -> usize {
        usize::from(self.layout.caps.width).max(self.width)
    }

    /// Lays the blocks that this pen's pieces are out `lead` cells in and
    /// `inner` cells wide.
    pub(crate) fn set_column(&mut self, lead: usize, inner: usize) {
        (self.lead, self.inner) = (lead, inner);
    }

    /// Whether `block` is front matter that the layout does not show.
    pub(crate) fn hides(&self, block: &Block) -> bool {
        matches!(block, Block::FrontMatter(_)) && self.layout.front_matter == FrontMatterStyle::Hide
    }

    /// The number in the table of the block at `path` of the document.
    pub(crate) fn number(&self, path: &[usize]) -> BlockId {
        let mut marks = self.layout.marks.borrow_mut();
        marks.path = path.to_vec();
        marks.add(self.layout.document)
    }

    /// What reading mode lays a page out with.
    pub(crate) fn page_inputs(&self) -> PageInputs<'_> {
        let layout = &self.layout;
        PageInputs {
            look: layout.look,
            code: layout.code_colors(),
            marking: layout.marking,
            stripes: layout.table_rows != TableRows::Off,
            front_matter_as_code: layout.front_matter == FrontMatterStyle::Code,
            images: layout.images,
            inline_errors: layout.render_errors.inline(),
            shown: (layout.keys, layout.looks.diagram_look()),
            caps: layout.caps,
            zoom: layout.zoom,
        }
    }
}

impl<'d> Pen<'d> for Cells<'_> {
    fn piece(&mut self, piece: Piece<'d>, stack: &mut Stack) {
        match piece.shape {
            Shape::Stretch(stretch) => return self.stretch(stretch, piece.path, stack),
            Shape::Rows(rows) => return self.rows(rows, piece.path, stack),
            _ => {}
        }
        let layout = self.layout;
        layout.marks.borrow_mut().path = piece.path;
        let (width, margin, lead, inner) = (self.width, self.margin, self.lead, self.inner);
        let centre = matches!(piece.shape, Shape::Centred(_));
        let lines = match piece.shape {
            Shape::Stretch(_) | Shape::Rows(_) => unreachable!("a stretch is laid out on its own"),
            Shape::Header(name) => {
                let mut lines = layout.file_header(name, width, self.window(), margin);
                layout.record_header(name, lines.len(), self.window(), margin);
                let id = layout.add_block();
                stamp(&mut lines, id);
                // The header and the blank line below it.
                let above = u16::try_from(lines.len() + 1).unwrap_or(u16::MAX);
                self.layout.reserved = self.layout.reserved.saturating_add(above);
                stack.push(lines);
                return;
            }
            Shape::Summary {
                summary, number, ..
            } => {
                let id = layout.add_block();
                let mut lines = with_margin(layout.summary(summary, number, inner), lead);
                stamp(&mut lines, id);
                stack.push(lines);
                return;
            }
            Shape::Wrapper => {
                // The wrapper is in the table before its blocks, and shows
                // nothing of its own.
                layout.add_block();
                return;
            }
            // A block that a centred wrapper centres is laid out as one at
            // the top is, centred.
            Shape::Block(block) | Shape::Centred(block) => {
                // The block is in the table before the blocks inside it.
                let id = layout.add_block();
                let layout = Layout { centre, ..layout };
                let mut lines = match block {
                    Block::ThematicBreak => layout.text_rule(width, false),
                    Block::Heading { .. } | Block::ImageFile(_) | Block::PdfPage(_) => {
                        layout.block(block, width, Context::default())
                    }
                    _ => with_margin(layout.block(block, inner, Context::default()), lead),
                };
                stamp(&mut lines, id);
                if let Block::PdfPage(page) = block {
                    let drawn = layout.pdf_page_drawn(page);
                    return stack.page(lines, drawn);
                }
                lines
            }
        };
        stack.push(lines);
    }

    fn cut(&mut self, _: &mut Stack, _: usize) -> bool {
        true
    }

    fn cuts(&self, block: &Block) -> bool {
        Cells::cuts(self, block)
    }

    fn measures(&self) -> bool {
        true
    }

    fn measure(&mut self, piece: Piece<'d>, stack: &mut Stack) {
        match piece.shape {
            Shape::Stretch(stretch) => Cells::measure(self, stretch, stack),
            Shape::Rows(rows) => Cells::measure_rows(self, rows, stack),
            _ => self.piece(piece, stack),
        }
    }

    fn colour(&mut self, basis: Basis) {
        Cells::colour(self, basis);
    }

    fn carry(&mut self, piece: Piece<'d>, rows: usize) -> (usize, usize) {
        match piece.shape {
            Shape::Stretch(stretch) => Cells::carry(self, stretch, rows),
            _ => (0, 0),
        }
    }

    fn save(&self) -> Saved {
        Saved {
            cells: Cells::save(self),
            ..Saved::default()
        }
    }

    fn restore(&mut self, saved: &Saved, walk: &Walk<'d>) {
        Cells::restore(self, &saved.cells, walk);
    }
}

/// `lines` with `margin` cells before each one that is not blank.
fn with_margin(mut lines: Vec<Line>, margin: usize) -> Vec<Line> {
    if margin > 0 {
        for line in &mut lines {
            if !line.is_blank() {
                line.lead_insert(Span::new(&" ".repeat(margin), Style::default()), false);
            }
        }
    }
    lines
}

/// Marks `lines` as coming from the block `id`, which is also the innermost
/// block of those that have none yet.
pub(crate) fn stamp(lines: &mut [Line], id: BlockId) {
    for line in lines {
        line.block = Some(id);
        line.inner.get_or_insert(id);
    }
}

/// Marks the `lines` that no block inside the block `id` has marked as its
/// own: a quote's bars, the blank lines of a list.
fn mark_inner(lines: &mut [Line], id: BlockId) {
    for line in lines {
        line.inner.get_or_insert(id);
    }
}

/// Appends a block's lines, after a blank line if `blank` and something
/// came before. A block without lines, such as an empty code block, gets
/// no separator either.
pub(crate) fn append_block(lines: &mut Vec<Line>, block_lines: Vec<Line>, blank: bool) {
    if block_lines.is_empty() {
        return;
    }
    if blank && !lines.is_empty() {
        lines.push(Line::blank());
    }
    lines.extend(block_lines);
}

#[derive(Debug, Clone, Copy, Default)]
struct Context {
    /// Inside a quote or list, where scaled or indented headings would break
    /// the prefix.
    nested: bool,
    list_depth: usize,
    /// Tight list item: no blank lines between its blocks.
    tight: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct Layout<'a> {
    images: &'a Images,
    caps: &'a Capabilities,
    look: &'a Look,
    front_matter: FrontMatterStyle,
    headings: Headings,
    table_rows: TableRows,
    render_errors: RenderErrors,
    /// Whether the top row of a code block that can be copied ends in the
    /// copy icon.
    copy_icon: bool,
    /// The number of the document laid out among those shown together:
    /// the file its blocks are of.
    document: usize,
    /// The number the keys of its images carry: unique in the session.
    keys: usize,
    /// The blocks laid out so far and where the one being laid out is,
    /// which every copy of the layout shares.
    marks: &'a RefCell<Marks>,
    /// Where the inlines being laid out are in the text of their block,
    /// shared as `marks` is.
    cursor: &'a Cell<Cursor>,
    /// What the keys of diagrams and headings name of how they are drawn.
    looks: &'a Looks,
    /// The rows of the window that an image file shown on its own leaves
    /// to others: the shell's prompt or the pager's status line below it,
    /// and the header above it.
    reserved: u16,
    /// The width in cells that images in running text may take, where
    /// they are drawn in the text: set by the blocks that draw them.
    embed_width: Option<usize>,
    /// Whether the block being laid out is centred in its room, as a
    /// centred wrapper has it: set for a paragraph, a heading or a
    /// diagram, which hold no blocks.
    centre: bool,
    /// How a long table is laid out: in stretches, in the pager; `None`
    /// whole, a large one capped.
    tables: Option<&'a Tables>,
    /// The pages of a PDF that are laid out as their rows, when not all.
    near_pages: Option<&'a NearPages>,
    /// The run's zoom in whole percent.
    zoom: u16,
    /// The frames drawn on the links of a PDF's pages.
    link_marks: LinkMarks,
    /// How the characters that turn or hide text are marked, if they are.
    marking: Option<Marking>,
    /// The background of the alert that the blocks laid out are in, if it has
    /// one: what their text is on instead of the page.
    behind: Option<Color>,
}

/// Where the block being laid out is, and the table that records the
/// blocks laid out.
struct Marks {
    table: Blocks,
    path: Vec<usize>,
}

impl Marks {
    fn new(table: Blocks) -> Self {
        Self {
            table,
            path: Vec::new(),
        }
    }

    /// The number of the block at the current path, of document `document`.
    /// The driver numbers the blocks before the layout, so this finds it; a
    /// layout made without the table, as the tests of one block make it,
    /// adds the block.
    fn add(&mut self, document: usize) -> BlockId {
        match self.table.find(document, &self.path) {
            Some(id) => id,
            None => self.table.add(document, self.path.clone()),
        }
    }
}

impl Layout<'_> {
    /// The number of the block at the current path in the table.
    fn add_block(&self) -> BlockId {
        self.marks.borrow_mut().add(self.document)
    }

    /// Whether the block at the current path is the first of those around it.
    fn is_first(&self) -> bool {
        self.marks.borrow().path.last() == Some(&0)
    }

    /// Runs `lay_out` one step further along the path: inside the block or
    /// item numbered `step`.
    fn step<T>(&self, step: usize, lay_out: impl FnOnce() -> T) -> T {
        self.marks.borrow_mut().path.push(step);
        let laid_out = lay_out();
        self.marks.borrow_mut().path.pop();
        laid_out
    }

    /// The blocks inside another block, one below another, each in the
    /// table at the path one step further than the block's.
    fn blocks(&self, blocks: &[Block], width: usize, context: Context) -> Vec<Line> {
        let mut lines = Vec::new();
        for (index, block) in blocks.iter().enumerate() {
            let block_lines = self.block_at(index, block, width, context);
            append_block(&mut lines, block_lines, !context.tight);
        }
        lines
    }

    /// The lines of the block `block`, the `index`th of the blocks inside
    /// another, in the table at the path one step further than that
    /// block's.
    fn block_at(&self, index: usize, block: &Block, width: usize, context: Context) -> Vec<Line> {
        self.step(index, || {
            let id = self.add_block();
            let mut lines = self.block(block, width, context);
            mark_inner(&mut lines, id);
            lines
        })
    }

    fn block(&self, block: &Block, width: usize, context: Context) -> Vec<Line> {
        // What a block lays out of its own text starts text number 0, and a
        // block with none leaves nothing to show of the document.
        let number = text::own_number(block);
        self.text_is(number);
        match block {
            Block::FrontMatter(front_matter) => self.front_matter(front_matter, width),
            Block::Heading { level, content, .. } => {
                self.heading(*level, content, number, width, context)
            }
            Block::Paragraph(content) => {
                let mut lines = self.paragraph(content, &Style::default(), width);
                // A lone image drawn as a picture stands in the place of
                // its alt text, which is the paragraph's.
                if Inline::lone_image(content).is_some() {
                    let length: usize = content.iter().map(text::inline_len).sum();
                    Self::show_as_picture(&mut lines, number, 0..length);
                }
                self.centre_text(&mut lines, width);
                lines
            }
            Block::CodeBlock {
                language,
                code,
                whole_file,
                ..
            } => {
                let language = language.as_deref();
                if let Some(mut lines) = self.diagram(language, code, width) {
                    let length = text::without_last_break(code).len();
                    Self::show_as_picture(&mut lines, number, 0..length);
                    return lines;
                }
                let flags = (*whole_file, block.copyable());
                let mut lines = self.code_block(language, code, flags, width);
                self.code_end((language, code, *whole_file), width, 0, &mut lines);
                lines
            }
            Block::BlockQuote(blocks) => self.quote(blocks, width, context),
            Block::Alert { .. } => self.alert(block, number, width, context),
            Block::List(list) => self.list(list, width, context),
            Block::DefinitionList(list) => self.definition_list(list, width, context),
            Block::Term(content) => self.term(content, width),
            Block::Details { summary, blocks } => {
                let mut lines = self.summary(summary, number, width);
                append_block(
                    &mut lines,
                    self.blocks(blocks, width, context),
                    !context.tight,
                );
                lines
            }
            Block::Centered(blocks) => self.centred(blocks, width, context),
            Block::Table(table) => self.table(table, width),
            Block::ThematicBreak => vec![self.rule(width)],
            Block::Html(html) => {
                let style = self.muted(Style::default());
                let mut start = 0;
                let mut lines = Vec::new();
                for raw in html.split_inclusive('\n') {
                    let line = raw.strip_suffix('\n').unwrap_or(raw);
                    let line = line.strip_suffix('\r').unwrap_or(line);
                    let span = Span::new(line, style.clone());
                    let span = match number {
                        Some(number) => {
                            let bytes = start as u32..(start + line.len()) as u32;
                            span.showing(Origin::exact(number as u32, bytes))
                        }
                        None => span,
                    };
                    start += raw.len();
                    let spans = self.marked_source(vec![span]);
                    lines.extend(split(&spans, width).into_iter().map(Line::new));
                }
                lines
            }
            // The note of the rows a capped table leaves out, which stands
            // below the table: the pager's cell layout shows them all. A note
            // that is first is all there is of its document.
            Block::Note(_) if self.tables.is_some() && !self.is_first() => Vec::new(),
            Block::Note(note) => {
                let content = [Inline::Text(note.clone())];
                self.paragraph(&content, &self.muted(Style::default()), width)
            }
            Block::Error(message) => self.error_lines(message, width),
            Block::ImageFile(name) => self.image_file(name, width),
            Block::PdfPage(page) => self.pdf_page(page, width),
        }
    }

    /// The line that says `message` as an error, `✗ message` in the error
    /// colour, wrapped to `width`: a file that cannot be shown, and an
    /// image file that failed to load.
    pub(super) fn error_lines(&self, message: &str, width: usize) -> Vec<Line> {
        let spans = self.marked_text(vec![Span::new(
            &format!("✗ {message}"),
            self.style(Style::fg(self.look.error)),
        )]);
        wrap(&spans, width).into_iter().map(Line::new).collect()
    }

    /// Says that the image rows of `lines` stand in the place of the bytes
    /// `doc` of the text of their block, as a picture.
    fn show_as_picture(lines: &mut [Line], number: Option<usize>, doc: Range<usize>) {
        let doc = u32::try_from(doc.start).unwrap_or(u32::MAX)
            ..u32::try_from(doc.end).unwrap_or(u32::MAX);
        for image in lines.iter_mut().filter_map(|line| line.image.as_mut()) {
            image.origin = number.map(|number| Origin::picture(number as u32, doc.clone()));
        }
    }

    /// The summary of a details block, in bold after an open triangle, as
    /// a browser shows an open `<details>`.
    fn summary(&self, summary: &[Inline], number: Option<usize>, width: usize) -> Vec<Line> {
        let style = self.style(Style {
            bold: true,
            ..Style::default()
        });
        self.text_is(number);
        let mut content = Vec::new();
        self.whole_text(summary, &style, &mut content);
        // The summary is one line, so a line break in it is a space. As in
        // the HTML it comes from, a run of spaces shows as one, also after
        // the triangle, which ends in one.
        let mut space = true;
        let mut spans = Vec::new();
        push(&mut spans, "▼ ", &style);
        for span in content {
            let mut text = String::with_capacity(span.text.len());
            for c in span.text.chars().map(|c| if c == '\n' { ' ' } else { c }) {
                if !(c == ' ' && space) {
                    text.push(c);
                }
                space = c == ' ';
            }
            // A span that changed shows what it did as a whole.
            let span = match text == span.text {
                true => span,
                false => span.changed(text),
            };
            if !span.text.is_empty() {
                push_span(&mut spans, span);
            }
        }
        // The summary as it is drawn, on one line, is what a control turns.
        let spans = self.marked_text(spans);
        wrap(&spans, width).into_iter().map(Line::new).collect()
    }

    fn paragraph(&self, content: &[Inline], style: &Style, width: usize) -> Vec<Line> {
        if let Some(lines) = self.image_block(content, width) {
            return lines;
        }
        let mut lines = self.inline_paragraph(content, style, width);
        if let Some(lone) = Inline::lone_image(content) {
            let key = ImageKey::from(lone.url.as_str()).in_document(self.keys);
            self.loading_band(&key, width, &mut lines);
        }
        lines
    }

    /// `content` as text wrapped to `width`, with no step for a lone image
    /// to be drawn as a picture.
    pub(super) fn inline_paragraph(
        &self,
        content: &[Inline],
        style: &Style,
        width: usize,
    ) -> Vec<Line> {
        let mut spans = Vec::new();
        let drawing = Layout {
            embed_width: Some(width),
            ..*self
        };
        drawing.whole_text(content, style, &mut spans);
        embed::lines(self, &self.marked_text(spans), width)
    }

    /// A code block drawn as a diagram, when it was.
    fn diagram(&self, language: Option<&str>, code: &str, width: usize) -> Option<Vec<Line>> {
        // Spares building a key for every code block of a document
        // without images.
        if self.images.is_empty() && !self.images.loading() {
            return None;
        }
        let language = language?;
        let key = ImageKey::diagram(language, code, self.looks.diagram_look(), self.keys);
        let align = match crate::typeset::diagrams::names::centred(language) || self.centre {
            true => Align::Centre,
            false => Align::Left,
        };
        self.placed((key, 0), size::Wanted::default(), width, align)
    }

    /// Why the code block `code` in `language` could not be drawn as a
    /// diagram, in the error colour, to go below it; nothing when it was
    /// drawn, is no diagram, or the setting keeps the reason out of the
    /// document.
    fn render_error(
        &self,
        (language, code, whole_file): (Option<&str>, &str, bool),
        width: usize,
    ) -> Vec<Line> {
        let language = match language {
            Some(language) if self.render_errors.inline() && !self.images.is_empty() => language,
            _ => return Vec::new(),
        };
        let key = ImageKey::diagram(language, code, self.looks.diagram_look(), self.keys);
        let Some(Err(ImageError::Diagram { reason, .. })) = self.images.get(&key) else {
            return Vec::new();
        };
        // The language as written, as the warning on standard error has it.
        let noun = crate::typeset::diagrams::names::noun(language);
        let text = format!("✗ {noun} could not be drawn: {reason}");
        let style = self.style(Style::fg(self.look.error));
        self.below_code_message(&text, style, whole_file, width)
    }

    /// `text` in `style` as lines below the code block of `width` cells, or
    /// below the code of a whole file, `whole_file`, which has no box:
    /// each line of it wrapped on its own and keeping its indent, such as a
    /// pointer to the column of a mistake in the line above. Hidden
    /// characters are marked as in code, which the text may quote.
    fn below_code_message(
        &self,
        text: &str,
        style: Style,
        whole_file: bool,
        width: usize,
    ) -> Vec<Line> {
        let (indent, max) = self.below_code(whole_file, width);
        let mut lines = Vec::new();
        for line in text.lines() {
            let text = line.trim_start();
            let own = (line.len() - text.len()).min(max.saturating_sub(1));
            let spans = self.marked_source(vec![Span::new(text, style.clone())]);
            for mut spans in wrap(&spans, max - own) {
                if indent + own > 0 {
                    spans.insert(0, Span::new(&" ".repeat(indent + own), Style::default()));
                }
                lines.push(Line::new(spans));
            }
        }
        lines
    }

    /// The image `key` at the size `wanted`, at most `width` cells wide,
    /// placed in that width as `align` says, when the terminal can draw it
    /// and it loaded; while it loads, its placeholder at the size the old
    /// image would have, when it has one, and the band below that tells
    /// it is loading.
    fn placed(
        &self,
        (key, place): (ImageKey, u16),
        wanted: size::Wanted,
        width: usize,
        align: Align,
    ) -> Option<Vec<Line>> {
        if !rendition::shows(RenditionKind::Picture, self.caps) {
            return None;
        }
        let mut copy = 0;
        let (natural, shows) = match rendition::picture_state(self.images, &key) {
            PictureState::Loaded(source) => {
                if matches!(source, Source::Animated(_)) {
                    copy = place;
                }
                (source.size(), Shows::Image)
            }
            PictureState::Old(old) => (old.size(), Shows::Placeholder),
            PictureState::Evicted(natural) => (natural, Shows::Placeholder),
            PictureState::Rows(rows) => {
                let (width, height) = size::cell_size(self.caps);
                let size = size::Size {
                    width: u32::from(width),
                    height: u32::from(height) * u32::from(rows),
                    columns: 1,
                    rows,
                };
                let shows = Shows::Placeholder;
                let mut lines = image_rows(Placement::block(key.clone(), size, shows));
                self.loading_band(&key, 1, &mut lines);
                return Some(lines);
            }
            PictureState::Missing => return None,
        };
        let max_cells = self.caps.max_image_cells();
        let max_columns = u16::try_from(width).unwrap_or(u16::MAX).min(max_cells);
        let size = size::size(
            natural,
            wanted,
            size::cell_size(self.caps),
            max_columns,
            max_cells,
        )?;
        let columns = usize::from(size.columns);
        let placement = Placement {
            copy,
            ..Placement::block(key.clone(), size, shows)
        };
        let mut lines = image_rows(placement);
        if align == Align::Centre {
            centred::pad_picture(&mut lines, columns, width);
        }
        self.loading_band(&key, columns, &mut lines);
        Some(lines)
    }

    /// Marks the last of `lines` with the band that tells that the image
    /// `key` is loading, `columns` cells wide, when it is; [`settle_bands`]
    /// moves it to the blank line after the block, when there is one.
    fn loading_band(&self, key: &ImageKey, columns: usize, lines: &mut [Line]) {
        let waits = self.images.placeholder(key).is_some() || self.images.is_evicted(key);
        if !waits || !self.caps.draws_images() {
            return;
        }
        let above = lines.len().saturating_sub(1);
        let Some(last) = lines.last_mut() else {
            return;
        };
        let columns = u16::try_from(columns)
            .unwrap_or(u16::MAX)
            .clamp(1, self.caps.max_image_cells());
        let band = Band {
            columns,
            indent: 0,
            low: true,
        };
        last.loading = Some(Box::new(loading(self.caps, key.clone(), above, band)));
    }

    /// `table` laid out whole: capped when it is large, unless the pager
    /// shows every row of a long table.
    fn table(&self, table: &Table, width: usize) -> Vec<Line> {
        let capped = self.tables.is_none().then(|| table.capped()).flatten();
        let table = capped.as_ref().unwrap_or(table);
        let grid = self.table_cells(table, 0..table.row_count(), table.first_text(0));
        table::layout(&grid, width, &self.table_styles(self.table_header()))
    }

    /// The grid of the header and the body rows `rows` of `table`, the first
    /// cell of the first of them numbered `first` among the texts of the
    /// table: the cells are the texts of the table, numbered by its grid.
    fn table_cells(&self, table: &Table, rows: Range<usize>, first: usize) -> Grid<table::Content> {
        let header_style = self.table_header();
        let body_style = Style::default();
        table_part(table, rows, first, |number, content, header, _| {
            self.text_is(Some(number));
            let style = if header { &header_style } else { &body_style };
            let mut spans = self.cell_spans(&content, style);
            // An empty cell of a CSV keeps its place, for a row of them to
            // have a line that is gone to by its number, and so does a cell
            // whose text is all left out.
            let left_out = || !text::plain(&content).is_empty();
            if spans.is_empty() && (table.source().is_some() || left_out()) {
                spans.push(table::place_of_nothing(number));
            }
            table::Content::Text(spans)
        })
    }

    /// The style of a table's header row.
    fn table_header(&self) -> Style {
        self.style(Style {
            bold: true,
            ..Style::default()
        })
    }

    /// The styles of a table whose headers are in `header`.
    fn table_styles(&self, header: Style) -> table::Styles {
        let rows = match self.table_rows {
            TableRows::Off => table::Rows::Plain,
            TableRows::Lines => table::Rows::Lines,
            TableRows::Indent => table::Rows::Indent,
            // Without underline styles there is no underline colour, and
            // each cell's underline would take its own text colour.
            TableRows::Underline if self.caps.styling && self.caps.styled_underlines => {
                table::Rows::Underline {
                    color: self.look.table_border.filter(|_| self.caps.color),
                }
            }
            TableRows::Underline => table::Rows::Plain,
            TableRows::Zebra => match self.stripe() {
                Some((stripe, page)) => table::Rows::Stripes { stripe, page },
                None => table::Rows::Plain,
            },
        };
        table::Styles {
            border: self.style(Style::fg(self.look.table_border)),
            header,
            rows,
            base: None,
        }
    }

    /// The colour of a striped row and the page's: a little of the text
    /// colour mixed into the page, so that it shows on a light page and a
    /// dark one alike. `None` when either colour is not known as RGB, or
    /// when the terminal could not show so small a difference, without
    /// colours or 24-bit colour.
    fn stripe(&self) -> Option<(Color, Color)> {
        if !(self.caps.styling && self.caps.color && self.caps.truecolor()) {
            return None;
        }
        let text = self.look.foreground.or(self.caps.foreground);
        Some((
            self.mixed_into_page(text, self.look.cells.stripe)?,
            self.page()?,
        ))
    }

    /// The page's colour as RGB: the theme's background, or else the
    /// terminal's. `None` when it is not known.
    fn page(&self) -> Option<Color> {
        let page = self.look.background.or(self.caps.background)?;
        page.rgb(&self.caps.palette)
    }

    /// `amount` of `color` mixed into the page. `None` when either is not
    /// known as RGB.
    fn mixed_into_page(&self, color: Option<Color>, amount: f32) -> Option<Color> {
        self.page()?.mix(color?.rgb(&self.caps.palette)?, amount)
    }

    /// Whether the page is dark, as it is taken to be when the terminal
    /// did not tell.
    fn dark(&self) -> bool {
        self.caps.dark_background.unwrap_or(true)
    }

    /// A rule in a layout of `width`: as wide as the text and in its column,
    /// as in reading mode, unless it is `nested` in a quote or list.
    fn text_rule(&self, width: usize, nested: bool) -> Vec<Line> {
        let margin = self.look.text_margin(width) * usize::from(!nested);
        with_margin(vec![self.rule(width - 2 * margin)], margin)
    }

    fn rule(&self, width: usize) -> Line {
        Line::new(vec![Span::new(
            &"─".repeat(width),
            self.style(Style::fg(self.look.rule)),
        )])
    }

    /// Text played down, as [`style::muted`](super::style::muted) has it.
    fn muted(&self, style: Style) -> Style {
        self.style(super::style::muted_in(self.look.muted, style))
    }

    /// Drops all styling when the terminal gets plain text.
    fn style(&self, style: Style) -> Style {
        if self.caps.styling {
            style
        } else {
            Style::default()
        }
    }
}

/// The lines of an image at `placement`, one for each row it covers.
pub(crate) fn image_rows(placement: Placement) -> Vec<Line> {
    let rows = placement.size.rows;
    let placement = Rc::new(placement);
    (0..rows)
        .map(|row| Line::image(Rc::clone(&placement), row))
        .collect()
}

#[cfg(test)]
mod tests;
