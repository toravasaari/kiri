//! Code blocks and the colours code takes from its highlighting theme.

use std::num::NonZeroU16;

use crate::typeset::controls::{Special, shown_char};
use crate::typeset::marking::starts_file;
use unicode_width::UnicodeWidthStr;

use crate::typeset::block::BlockId;
use crate::typeset::color::Color;
use crate::typeset::driver::{Basis, Stack};
use crate::typeset::images::ImageKey;
use crate::typeset::layout::highlight;
use crate::typeset::layout::table::border_line;
use crate::typeset::layout::{Cells, Layout, stamp, with_margin};
use crate::typeset::model::Block;
use crate::typeset::stretch::Stretch;
use crate::typeset::style::{
    Aside, CodeRow, Line, Measured, Origin, Origins, Span, Style, push, push_span,
};
use crate::typeset::text::{self, Part};
use crate::typeset::theme::LabelColor;
use crate::typeset::top_row::TopRow;
use crate::typeset::wrap;

/// What a code block keeps from one of its stretches to the next: how it is
/// drawn, which is fixed before the first stretch, and the state of its
/// highlighting.
pub(super) struct CodeRun {
    /// The highlighter of a block that is highlighted: with a box if it has
    /// padding, whatever happens to the highlighting later.
    highlighter: Option<highlight::Highlighter>,
    /// The box the block has, which is fixed before its first stretch.
    kind: CodeBox,
    /// The background of the box, which a whole file does not have.
    background: Option<Color>,
    /// The number of the block's text, that its rows show.
    text: Option<u32>,
    /// Whether the block is a whole file, whose first line may start with a
    /// byte order mark.
    whole_file: bool,
    /// Whether the block can be copied, so that its rows are marked as those
    /// of its box.
    copyable: bool,
}

/// The box a code block is drawn in, which sets the cells its lines give up
/// to it and what goes below it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CodeBox {
    /// No box: a whole file, or a look without code padding. The code starts
    /// at the margin.
    Bare,
    /// The highlighting theme's background: a cell of padding on each side,
    /// a label row above the code and a bottom row below it.
    Coloured,
    /// The plain indent of a block without a background, when it is too
    /// narrow for a frame.
    Indented,
    /// A block without a background that is wide enough for a frame: a line
    /// of rules round it, with its name in the top one, and a cell of
    /// padding and a side on each row.
    Frame,
}

/// The narrowest block, in cells, that has a frame: two sides, a cell of
/// padding inside each and two cells of code.
const FRAME_MIN_CELLS: usize = 6;

/// The cells a frame takes from a line, both sides together: a rule and a
/// cell of padding on each.
const FRAME_CELLS: usize = 4;

/// The code block whose stretches the pen is laying out, between its first
/// stretch and its last.
#[derive(Default)]
pub(super) struct Stretching(Option<Open>);

struct Open {
    /// The block's one entry in the table of blocks.
    id: BlockId,
    /// Its place in the document.
    path: Vec<usize>,
    run: CodeRun,
    /// The rows of the stretches laid out so far.
    rows: usize,
}

/// What a layout that stops between two stretches of a code block keeps of
/// it, to go on: the block, the rows laid out of it and where its
/// highlighting is.
#[derive(Debug, Clone)]
pub(crate) struct OpenSaved {
    path: Vec<usize>,
    id: BlockId,
    rows: usize,
    highlighting: Option<highlight::Saved>,
}

impl Stretching {
    /// What is kept of the open block, if there is one.
    pub(super) fn save(&self) -> Option<OpenSaved> {
        let open = self.0.as_ref()?;
        Some(OpenSaved {
            path: open.path.clone(),
            id: open.id,
            rows: open.rows,
            highlighting: (open.run.highlighter.as_ref()).map(highlight::Highlighter::save),
        })
    }
}

impl OpenSaved {
    /// The place in the document of the block that is open.
    pub(super) fn path(&self) -> &[usize] {
        &self.path
    }

    /// Whether the block that is open is highlighted.
    pub(super) fn highlighted(&self) -> bool {
        self.highlighting.is_some()
    }
}

/// Where a code block's stretch is among the stretches.
pub(super) struct Ends {
    pub first: bool,
    pub last: bool,
}

impl Layout<'_> {
    /// `code` in `language` as a block `width` cells wide. A whole file
    /// shown as text, `whole_file`, has no box: no background, padding or
    /// language label, and the code starts at the margin. Without a
    /// language it is not highlighted, so that it keeps the terminal's own
    /// colours. The rows of a `copyable` block are marked as those of its
    /// box.
    pub(super) fn code_block(
        &self,
        language: Option<&str>,
        code: &str,
        (whole_file, copyable): (bool, bool),
        width: usize,
    ) -> Vec<Line> {
        // What each line shows of the document's code, when it is shown.
        let text = self.cursor.get().text();
        let mut run = self.code_run(language, (whole_file, copyable), text, width);
        let ends = Ends {
            first: true,
            last: true,
        };
        self.code_stretch(&mut run, language, (code, 0), ends, width)
    }

    /// The box of a code block `width` cells wide: none for a whole file, or
    /// when the look has no code padding; the coloured box of a highlighting
    /// theme with a background; otherwise a frame, or the plain indent when
    /// the block is too narrow for one.
    pub(super) fn code_box(&self, whole_file: bool, width: usize) -> CodeBox {
        if whole_file || !self.look.code.padding {
            CodeBox::Bare
        } else if self.highlights_code()
            && highlight::background(self.code_theme()).flatten().is_some()
        {
            CodeBox::Coloured
        } else if width < FRAME_MIN_CELLS {
            CodeBox::Indented
        } else {
            CodeBox::Frame
        }
    }

    /// The cells a line of code gives up to a box of `kind`, on both sides
    /// together.
    pub(super) fn box_cells(&self, kind: CodeBox) -> usize {
        match kind {
            CodeBox::Bare => 0,
            CodeBox::Coloured => 2,
            CodeBox::Indented => self.look.cells.plain_code_indent,
            CodeBox::Frame => FRAME_CELLS,
        }
    }

    /// How a code block in `language` `width` cells wide is drawn, and where
    /// its highlighting starts. `text` is the number of its text, when the
    /// block shows the document's.
    pub(super) fn code_run(
        &self,
        language: Option<&str>,
        (whole_file, copyable): (bool, bool),
        text: Option<u32>,
        width: usize,
    ) -> CodeRun {
        let highlighter = (self.highlights_code() && !(whole_file && language.is_none()))
            .then(|| highlight::Highlighter::new(language, self.code_theme()))
            .flatten();
        CodeRun {
            background: (highlighter.as_ref()).and_then(|h| h.background().filter(|_| !whole_file)),
            highlighter,
            kind: self.code_box(whole_file, width),
            text,
            whole_file,
            copyable,
        }
    }

    /// The lines of a stretch of a code block `width` cells wide: `code`, the
    /// whole lines of the block that start `offset` bytes in. Only the first
    /// stretch has the top line of its box and only the last its bottom
    /// line. A highlighted and a plain block take the same path to their
    /// rows: only the spans of a row differ.
    pub(super) fn code_stretch(
        &self,
        run: &mut CodeRun,
        language: Option<&str>,
        (code, offset): (&str, usize),
        ends: Ends,
        width: usize,
    ) -> Vec<Line> {
        let rows = code_rows(code, run.text, offset);
        let of_file = |row: usize| starts_file(run.whole_file, offset, row);
        let kind = run.kind;
        let background = run.background;
        let source: Vec<(Vec<Span>, &Row)> = match &mut run.highlighter {
            None => (rows.iter())
                .map(|row| (vec![row.span(Style::default())], row))
                .collect(),
            Some(highlighter) => {
                let shown: String = rows
                    .iter()
                    .map(|row| row.highlighted().to_owned() + "\n")
                    .collect();
                let highlighted = highlighter.feed(&shown);
                (highlighted.into_iter().zip(&rows))
                    .map(|(line, row)| (on_background(row.give(line), background), row))
                    .collect()
            }
        };
        let inner = width.saturating_sub(self.box_cells(kind)).max(1);
        let mut lines = Vec::new();
        if ends.first {
            match kind {
                CodeBox::Frame => lines.push(self.frame_top(language, run.copyable, width)),
                CodeBox::Coloured => {
                    lines.push(self.coloured_top(language, run.copyable, background, width));
                }
                _ => {}
            }
        }
        for (index, (spans, row)) in source.into_iter().enumerate() {
            let marked = self.marked_code(spans, of_file(index));
            let chunks = wrap::split(&marked, inner);
            let drawn = chunks
                .into_iter()
                .map(|chunk| self.code_row(chunk, kind, background, width))
                .collect();
            lines.extend(with_place(drawn, row));
        }
        if ends.last {
            match kind {
                CodeBox::Frame => lines.push(self.frame_bottom(width)),
                CodeBox::Coloured => {
                    lines.push(padded_line(Vec::new(), width, background));
                }
                _ => {}
            }
        }
        if run.copyable {
            mark_code_rows(&mut lines, width);
        }
        lines
    }

    /// One line of code of a block of `kind`, `width` cells wide: `chunk` of
    /// its text, with the cells and sides that the box has round it. A plain
    /// indent is only in front of the text, and a block without a box has
    /// nothing round it.
    fn code_row(
        &self,
        chunk: Vec<Span>,
        kind: CodeBox,
        background: Option<Color>,
        width: usize,
    ) -> Line {
        match kind {
            CodeBox::Bare => Line::new(chunk),
            CodeBox::Frame => self.frame_row(chunk, width),
            CodeBox::Indented => {
                let indent = " ".repeat(self.look.cells.plain_code_indent);
                let mut spans = vec![Span::new(&indent, Style::default())];
                spans.extend(chunk);
                Line::new(spans)
            }
            CodeBox::Coloured => padded_line(chunk, width, background),
        }
    }

    /// The border colour of a frame: a table's, which is none without colours.
    fn frame_border(&self) -> Style {
        self.style(Style::fg(self.look.table_border))
    }

    /// The top line of a frame `width` cells wide: its rules, with what
    /// [`Self::top_row`] places one rule from the right corner, a space on
    /// each side; otherwise only rules.
    fn frame_top(&self, language: Option<&str>, copyable: bool, width: usize) -> Line {
        let border = self.frame_border();
        let ends = [("╭", "─", " "), (" ─╮", "", "")];
        let styles = [&border, &border];
        self.top_row((language, copyable), None, width, ends, styles)
            .unwrap_or_else(|| border_line(&[width - FRAME_CELLS], ["╭", "", "╮"], &border))
    }

    /// The bottom line of a frame `width` cells wide.
    fn frame_bottom(&self, width: usize) -> Line {
        border_line(&[width - FRAME_CELLS], ["╰", "", "╯"], &self.frame_border())
    }

    /// A row of code of a frame `width` cells wide: `content` between the
    /// two sides, with a cell of padding inside each.
    fn frame_row(&self, content: Vec<Span>, width: usize) -> Line {
        let border = self.frame_border();
        let mut spans = vec![Span::new("│ ", border.clone())];
        spans.extend(content);
        // Up to the right side, which takes half of the frame's cells.
        wrap::fill(
            &mut spans,
            width.saturating_sub(FRAME_CELLS / 2),
            &Style::default(),
        );
        push(&mut spans, " │", &border);
        Line::new(spans)
    }

    /// What goes after the last line of a code block `width` cells wide: why
    /// it was not drawn as a diagram, the band that shows that it is loading,
    /// and which characters are marked in it. `before` is the number of
    /// lines the block has above `lines`, which are those of its last stretch.
    pub(super) fn code_end(
        &self,
        (language, code, whole_file): (Option<&str>, &str, bool),
        width: usize,
        before: usize,
        lines: &mut Vec<Line>,
    ) {
        lines.extend(self.render_error((language, code, whole_file), width));
        if let Some(language) = language {
            let key = ImageKey::diagram(language, code, self.looks.diagram_look(), self.keys);
            self.loading_band(&key, width, lines);
            // The band covers the lines of the block above it too.
            if let Some(loading) = (lines.last_mut()).and_then(|line| line.loading.as_mut()) {
                loading.above += before;
            }
        }
        // Below the band, which is drawn over the last line it is given.
        lines.extend(self.code_notices(code, whole_file, width));
    }

    /// The top padding line of a coloured box `width` cells wide, with what
    /// [`Self::top_row`] places at its right end, one cell from the edge as
    /// the code is at the left.
    fn coloured_top(
        &self,
        language: Option<&str>,
        copyable: bool,
        background: Option<Color>,
        width: usize,
    ) -> Line {
        let style = Style {
            bg: background,
            ..Style::default()
        };
        let ends = [("", " ", ""), (" ", "", "")];
        self.top_row(
            (language, copyable),
            background,
            width,
            ends,
            [&style, &style],
        )
        .unwrap_or_else(|| padded_line(Vec::new(), width, background))
    }

    /// The top row of a box `width` cells wide, on `background`, with what it
    /// holds at its right end: the name of its language, its hidden
    /// characters marked as in code, and two cells after it the copy icon.
    /// Before the pieces are the first of `ends` in the first of `styles`: a
    /// start, what fills the row from there up to them, and what goes right
    /// before them. After them is the second, in the second. Without room for
    /// both pieces the name goes first. `None` when the row holds nothing, or
    /// there is not a cell of the filling left beside what it holds.
    fn top_row(
        &self,
        (language, copyable): (Option<&str>, bool),
        background: Option<Color>,
        width: usize,
        [(start, fill, gap), (end, ..)]: [(&str, &str, &str); 2],
        [before, after]: [&Style; 2],
    ) -> Option<Line> {
        let icon = self.copy_icon && copyable;
        let row = TopRow::of(language, self.look.code.show_language_label, icon);
        let name = row.name.map(|name| self.label_name(name, background));
        let icon = (row.icon).then(|| Span {
            icon: true,
            ..Span::new("⧉", self.label_style(background))
        });
        let both = name.clone().zip(icon.clone()).map(|(mut pieces, icon)| {
            pieces.extend([Span::new("  ", before.clone()), icon]);
            pieces
        });
        // What the row would hold, the most first.
        let choices = match icon {
            Some(icon) => [both, Some(vec![icon])],
            None => [name, None],
        };
        let ends: usize = [start, gap, end].iter().map(|end| end.width()).sum();
        let (pieces, filling) = choices.into_iter().flatten().find_map(|pieces| {
            let taken = wrap::width(&pieces) + ends;
            let filling = width.checked_sub(taken).filter(|&cells| cells > 0)?;
            Some((pieces, filling))
        })?;
        let mut spans = Vec::new();
        push(
            &mut spans,
            &format!("{start}{}{gap}", fill.repeat(filling)),
            before,
        );
        for piece in pieces {
            push_span(&mut spans, piece);
        }
        push(&mut spans, end, after);
        Some(Line::new(spans))
    }

    /// The name of a block's `language` in the label colour, on
    /// `box_background`, with its hidden characters marked as in code.
    fn label_name(&self, language: &str, box_background: Option<Color>) -> Vec<Span> {
        let label = self.label_style(box_background);
        self.marked_code(vec![Span::new(language, label)], false)
    }

    /// The style of what stands on the top row of a box on `box_background`.
    fn label_style(&self, box_background: Option<Color>) -> Style {
        Style {
            fg: match self.look.code.language_label {
                LabelColor::CodeBlock => {
                    let text = highlight::foreground(self.code_theme()).flatten();
                    halfway(text, box_background)
                }
                LabelColor::Color(color) => color,
            },
            bg: box_background,
            ..Style::default()
        }
    }

    pub(super) fn inline_code_background(&self) -> Option<Color> {
        self.look.inline_code.background
    }

    /// Whether code blocks are highlighted, and in a box when they have
    /// padding: highlighting is all colour, down to the box around the
    /// code, and needs a theme kiri has.
    pub(super) fn highlights_code(&self) -> bool {
        self.caps.styling && self.caps.color && highlight::background(self.code_theme()).is_some()
    }

    /// How lines below a code block `width` cells wide, such as why it was
    /// not drawn as a diagram, line up with it: the cells before them, and
    /// the most cells they take after those. Below a box they start at its
    /// edge and are at most as wide as the code in it; below code without
    /// one, such as a whole file, `whole_file`, they start where the code
    /// does.
    pub(super) fn below_code(&self, whole_file: bool, width: usize) -> (usize, usize) {
        let kind = self.code_box(whole_file, width);
        let indent = match kind {
            CodeBox::Coloured | CodeBox::Bare | CodeBox::Frame => 0,
            CodeBox::Indented => self.look.cells.plain_code_indent,
        };
        (indent, width.saturating_sub(self.box_cells(kind)).max(1))
    }

    /// How reading mode colours code blocks, as this layout does.
    pub(super) fn code_colors(&self) -> CodeColors {
        let theme = self.highlights_code().then(|| self.code_theme().to_owned());
        let background = (theme.as_deref()).and_then(highlight::background).flatten();
        // Without colours code is in the page's text colour, not the theme's.
        let text = (self.caps.color)
            .then(|| highlight::foreground(self.code_theme()).flatten())
            .flatten();
        // Reading mode has no cells for a block: the box it has is the same
        // at any width.
        let kind = self.code_box(false, usize::MAX);
        let boxed = kind != CodeBox::Bare;
        // Whether a block has a place for a name; which block has a name is
        // the page's to see.
        let named = boxed && self.look.code.show_language_label;
        // The copy icon stands on the top row too, names or not.
        let icon = boxed && self.copy_icon;
        let label = match self.look.code.language_label {
            _ if !named && !icon => None,
            LabelColor::CodeBlock => halfway(text, background),
            LabelColor::Color(color) => color,
        };
        CodeColors {
            theme,
            background,
            text,
            label,
            frame: kind == CodeBox::Frame,
            named,
            icon,
        }
    }

    pub(super) fn code_theme(&self) -> &str {
        if self.dark() {
            &self.look.code.theme_dark
        } else {
            &self.look.code.theme_light
        }
    }
}

impl Cells<'_> {
    /// Whether the pen lays `block` out in stretches when it is large: a code
    /// block is, unless it is drawn as a diagram, which is never cut, and a
    /// table is in the pager, which shows every row of a long one. A centred
    /// wrapper is laid out as its blocks, so that these are cut inside it.
    pub(super) fn cuts(&self, block: &Block) -> bool {
        let Block::CodeBlock { language, code, .. } = block else {
            return match block {
                Block::Table(_) => self.layout.tables.is_some(),
                Block::Centered(_) => true,
                _ => false,
            };
        };
        let layout = self.layout;
        layout
            .diagram(language.as_deref(), code, self.inner)
            .is_none()
    }

    /// Opens `block`, the code block that `saved` says is open, as it was:
    /// how it is drawn, the rows laid out and where its highlighting is.
    pub(super) fn reopen(&mut self, block: &Block, saved: &OpenSaved) {
        let Block::CodeBlock {
            language,
            whole_file,
            ..
        } = block
        else {
            return;
        };
        let text = text::number(block, Part::Source).map(|text| text as u32);
        let flags = (*whole_file, block.copyable());
        let mut run = self
            .layout
            .code_run(language.as_deref(), flags, text, self.inner);
        if let (Some(highlighter), Some(highlighting)) = (&mut run.highlighter, &saved.highlighting)
        {
            highlighter.restore(highlighting);
        }
        self.stretching.0 = Some(Open {
            id: saved.id,
            path: saved.path.clone(),
            run,
            rows: saved.rows,
        });
    }

    /// Lays `stretch` out and stacks it, joined to the stretch before it.
    /// The block has one entry in the table, which its first stretch adds,
    /// and the stretches fix how it is drawn before the first.
    pub(super) fn stretch(&mut self, stretch: Stretch, path: Vec<usize>, stack: &mut Stack) {
        let Stretch {
            block, first, last, ..
        } = stretch;
        let Block::CodeBlock {
            language,
            code,
            whole_file,
        } = block
        else {
            unreachable!("a stretch is of a code block");
        };
        let layout = self.layout;
        let language = language.as_deref();
        if first {
            layout.marks.borrow_mut().path = path;
            let id = layout.add_block();
            let text = text::number(block, Part::Source).map(|text| text as u32);
            let flags = (*whole_file, block.copyable());
            let run = layout.code_run(language, flags, text, self.inner);
            let open = Open {
                id,
                path: layout.marks.borrow().path.clone(),
                run,
                rows: 0,
            };
            self.stretching.0 = Some(open);
        }
        let Some(open) = &mut self.stretching.0 else {
            unreachable!("a stretch after the first goes on from an open block");
        };
        let ends = Ends { first, last };
        let shown = (stretch.code, stretch.offset);
        let mut lines = layout.code_stretch(&mut open.run, language, shown, ends, self.inner);
        if last {
            layout.code_end(
                (language, code, *whole_file),
                self.inner,
                open.rows,
                &mut lines,
            );
        }
        let mut lines = with_margin(lines, self.lead);
        stamp(&mut lines, open.id);
        open.rows += lines.len();
        match first {
            true => stack.push(lines),
            false => stack.join(lines),
        }
        if last {
            self.stretching.0 = None;
        }
    }

    /// Stacks as many lines as [`Cells::stretch`] would for `stretch`, which
    /// is neither the first nor the last of its block, each only measured:
    /// the code is wrapped and not highlighted, and its highlighting stays
    /// where it was.
    pub(super) fn measure(&mut self, stretch: Stretch, stack: &mut Stack) {
        let Some(open) = &mut self.stretching.0 else {
            unreachable!("a stretch after the first goes on from an open block");
        };
        let run = &open.run;
        let taken = self.layout.box_cells(run.kind);
        let max = self.inner.saturating_sub(taken).max(1);
        // Where each line starts in the block's text. A line with tabs is
        // wrapped as it is shown, with the tabs spread, and a row of it
        // starts at what the first byte of the row shows.
        let mut starts = Vec::new();
        let mut at = stretch.offset;
        for raw in stretch.code.split_inclusive('\n') {
            let line = raw.strip_suffix('\n').unwrap_or(raw);
            let line = line.strip_suffix('\r').unwrap_or(line);
            if (self.layout.marking).is_some_and(|marking| marking.changes_code(line, false)) {
                // Its marks take cells: it is cut and wrapped as it is drawn.
                let rows = code_rows(raw, Some(0), at);
                let spans = (rows.iter()).map(|row| row.span(Style::default()));
                let spans = self.layout.marked_code(spans.collect(), false);
                for (row, chunk) in wrap::split(&spans, max).iter().enumerate() {
                    let shown = chunk.iter().flat_map(|span| &span.origins).next();
                    starts.push(match shown {
                        Some(origin) if row > 0 => origin.doc.start,
                        _ => at as u32,
                    });
                }
            } else if line.contains('\t') {
                let spread = expand_tabs_with(line);
                let origins = &spread.origins;
                wrap::starts(spread.shown(), max, |byte| {
                    let shown = byte as u32;
                    let origin = origins.iter().find(|origin| origin.shown.contains(&shown));
                    let of_line = origin.map_or(line.len() as u32, |origin| match origin.exact {
                        true => origin.doc.start + (shown - origin.shown.start),
                        false => origin.doc.start,
                    });
                    starts.push(at as u32 + of_line);
                });
            } else {
                wrap::starts(line, max, |byte| starts.push((at + byte) as u32));
            }
            at += raw.len();
        }
        let rows = starts.len();
        let measured = std::rc::Rc::new(Measured::Code {
            text: run.text,
            bytes: stretch.offset as u32..at as u32,
            starts,
        });
        open.rows += rows;
        stack.join(vec![Line::measured(open.id, measured); rows]);
    }

    /// Has the stretches of the open block from here on highlighted as
    /// `basis` says, when it is not from where the code before them puts
    /// the highlighting: from a fresh start, as a guess, or not at all.
    pub(super) fn colour(&mut self, basis: Basis) {
        if let Some(open) = &mut self.stretching.0
            && let Some(highlighter) = &mut open.run.highlighter
        {
            match basis {
                Basis::True => {}
                Basis::Guess => highlighter.guess(),
                Basis::Plain => highlighter.uncoloured(),
            }
        }
    }

    /// Takes the highlighting of the open block over `stretch`, which is
    /// `rows` lines of the layout, without laying it out, as laying it out
    /// would leave the pen. How many lines of code it has, and how many of
    /// them a guess would colour as they are.
    pub(super) fn carry(&mut self, stretch: Stretch, rows: usize) -> (usize, usize) {
        let Some(open) = &mut self.stretching.0 else {
            return (0, 0);
        };
        open.rows += rows;
        let Some(highlighter) = &mut open.run.highlighter else {
            return (0, 0);
        };
        let shown: String = code_rows(stretch.code, None, 0)
            .iter()
            .map(|row| row.highlighted().to_owned() + "\n")
            .collect();
        highlighter.sample(&shown)
    }
}

/// How code blocks look in reading mode: the highlighting theme, when code
/// is highlighted, the block's background and text colour, the colour of its
/// language label, when colours give it one, and which box, name and copy
/// icon it has.
#[derive(Debug, Clone, Default)]
pub struct CodeColors {
    pub theme: Option<String>,
    pub background: Option<Color>,
    pub text: Option<Color>,
    pub label: Option<Color>,
    /// Whether a block without a background has an outline.
    pub frame: bool,
    /// Whether a block shows the name of its language.
    pub named: bool,
    /// Whether a block that can be copied shows the copy icon.
    pub icon: bool,
}

/// The colour halfway between two RGB colours, rounded up; `a` when
/// either is missing or a palette colour, whose value is the terminal's.
/// A code theme without a text colour so leaves the label in the
/// terminal's; every bundled theme has one.
fn halfway(a: Option<Color>, b: Option<Color>) -> Option<Color> {
    let a = a?;
    Some(b.and_then(|b| a.mix(b, 0.5)).unwrap_or(a))
}

/// Marks `lines`, the rows that a code block of `width` cells laid out, as
/// rows of its box.
fn mark_code_rows(lines: &mut [Line], width: usize) {
    let cells = |width: usize| u16::try_from(width).unwrap_or(u16::MAX);
    let Some(width) = NonZeroU16::new(cells(width)) else {
        return;
    };
    for line in lines {
        line.code_row = Some(CodeRow {
            own: cells(wrap::width(&line.spans)),
            width,
        });
    }
}

/// A line of a coloured box `width` cells wide: `content` between one cell
/// of padding on the left and the rest of the row, all in `background`.
fn padded_line(content: Vec<Span>, width: usize, background: Option<Color>) -> Line {
    let background_style = Style {
        bg: background,
        ..Style::default()
    };
    let mut spans = vec![Span::new(" ", background_style.clone())];
    spans.extend(content);
    wrap::fill(&mut spans, width, &background_style);
    Line::new(spans)
}

/// The spans of a highlighted `line` on the code's `background`, which
/// sets off the code from the page.
pub(super) fn on_background(line: Vec<Span>, background: Option<Color>) -> Vec<Span> {
    (line.into_iter())
        .map(|span| Span {
            style: Style {
                bg: background,
                ..span.style
            },
            ..span
        })
        .collect()
}

/// `lines`, which show `row`, the first with the place of the row when none
/// of them carries the place of anything, as for an empty row: it would have
/// none.
fn with_place(mut lines: Vec<Line>, row: &Row) -> Vec<Line> {
    let carries = |line: &Line| line.spans.iter().any(|span| !span.origins.is_empty());
    if !lines.iter().any(carries)
        && let Some(first) = lines.first_mut()
    {
        first.aside = row.place().map(|at| Box::new(Aside::LineBreak(at)));
    }
    lines
}

/// The first column of the next tab stop after `column`: stops are four
/// columns apart.
fn tab_stop(column: usize) -> usize {
    column + 4 - column % 4
}

/// How many columns `line` takes when its tabs are spread to stops of four
/// and each run of text between them is as wide as the width of the string
/// says, a wide character or a sequence that makes one counting as two:
/// `expand_tabs` shows it that wide.
pub(crate) fn columns(line: &str) -> usize {
    let mut column = 0;
    for (n, part) in line.split('\t').enumerate() {
        if n > 0 {
            column = tab_stop(column);
        }
        column += part.width();
    }
    column
}

pub(crate) fn expand_tabs(line: &str) -> String {
    expand_tabs_with(line).spread
}

/// `line` as a code row shows it: its tabs spread and its other control
/// characters replaced, for code that no highlighter reads.
pub(crate) fn shown_line(line: &str) -> String {
    expand_tabs_with(line).shown().to_owned()
}

/// A line with its tabs spread.
struct Spread {
    /// The line with its other control characters as they are, which is what
    /// the highlighter reads.
    spread: String,
    /// The line as a span shows it, with those characters replaced; `None`
    /// when it has none. A replacement is longer than what it stands for.
    replaced: Option<String>,
    /// What of the line each part of the shown text shows, as origins of
    /// text 0: the plain bytes as they are, and each spread tab and replaced
    /// character as a whole.
    origins: Vec<Origin>,
}

impl Spread {
    fn shown(&self) -> &str {
        self.replaced.as_deref().unwrap_or(&self.spread)
    }
}

fn expand_tabs_with(line: &str) -> Spread {
    let mut out = String::new();
    let mut replaced: Option<String> = None;
    let mut origins: Vec<Origin> = Vec::new();
    // The columns up to the text since the last tab, and where it starts:
    // as `columns` counts them.
    let (mut column, mut part) = (0, 0);
    for (at, c) in line.char_indices() {
        let start = replaced.as_ref().map_or(out.len(), String::len);
        let changed = shown_char(c, Special::Kept, Special::Kept) != c;
        if changed && replaced.is_none() {
            replaced = Some(out.clone());
        }
        let before = out.len();
        if c == '\t' {
            column += line[part..at].width();
            let spaces = tab_stop(column) - column;
            column += spaces;
            part = at + 1;
            out.push_str(&" ".repeat(spaces));
        } else {
            out.push(c);
        }
        if let Some(replaced) = &mut replaced {
            match changed {
                true => replaced.push(char::REPLACEMENT_CHARACTER),
                false => replaced.push_str(&out[before..]),
            }
        }
        let end = replaced.as_ref().map_or(out.len(), String::len);
        let (shown, doc) = (
            start as u32..end as u32,
            at as u32..(at + c.len_utf8()) as u32,
        );
        match origins.last_mut() {
            Some(last) if c != '\t' && !changed && last.exact && last.shown.end == shown.start => {
                last.shown.end = shown.end;
                last.doc.end = doc.end;
            }
            _ => origins.push(Origin {
                shown,
                doc,
                exact: c != '\t' && !changed,
                ..Origin::exact(0, 0..0)
            }),
        }
    }
    Spread {
        spread: out,
        replaced,
        origins,
    }
}

/// A line of code as it is shown, with its tabs spread, and what it shows of
/// the document's code.
pub(crate) struct Row {
    text: String,
    /// The text the highlighter reads, where it is not `text`: with the
    /// control characters that `text` has replaced.
    highlighted: Option<String>,
    /// The text and the bytes in it that the row shows, when it shows any.
    origins: Vec<Origin>,
    /// Where the row's line is in the text of the code, and the number of
    /// the text, when the code is shown as it is.
    pub(crate) doc: Option<(u32, std::ops::Range<u32>)>,
    /// Where the line ending is that follows the line (`\n` or `\r\n`) in the
    /// text of the code; empty for a last line that has none.
    pub(crate) ending: std::ops::Range<u32>,
}

impl Row {
    /// The line ending that follows the row, as what one byte of a text
    /// that stands for it shows; none when the code is not the document's.
    pub(crate) fn line_break(&self) -> Option<Origin> {
        let (text, _) = self.doc.as_ref()?;
        let ending = self.ending.clone();
        let origin = match ending.len() {
            0 => return None,
            1 => Origin::exact(*text, ending),
            _ => Origin::whole(*text, ending),
        };
        Some(Origin {
            shown: 0..1,
            ..origin
        })
    }

    /// The place of a row whose drawn lines carry none: the whole of the row
    /// and its line ending, when the code is the document's and the row is
    /// more than nothing.
    pub(crate) fn place(&self) -> Option<Origin> {
        let (text, line) = self.doc.as_ref()?;
        let row = line.start..self.ending.end;
        (!row.is_empty()).then(|| Origin {
            shown: 0..1,
            ..Origin::whole(*text, row)
        })
    }

    /// The row's text as the highlighter reads it.
    pub(super) fn highlighted(&self) -> &str {
        self.highlighted.as_deref().unwrap_or(&self.text)
    }

    /// The row as a span in `style`.
    pub(super) fn span(&self, style: Style) -> Span {
        Span::new(&self.text, style).with_origins(self.origins.clone())
    }

    /// `spans`, which are the row cut in styled parts, with what each part
    /// shows. They are left as they are when they are not the row's text.
    pub(super) fn give(&self, spans: Vec<Span>) -> Vec<Span> {
        let lengths: Vec<usize> = spans.iter().map(|span| span.text.len()).collect();
        let mut origins = self.parts(&lengths).into_iter();
        spans
            .into_iter()
            .map(|span| match origins.next() {
                Some(origins) => Span { origins, ..span },
                None => span,
            })
            .collect()
    }

    /// What each of the parts of the row, `lengths` long, shows; none when
    /// the parts are not the row's text.
    pub(crate) fn parts(&self, lengths: &[usize]) -> Vec<Origins> {
        if lengths.iter().sum::<usize>() != self.text.len() {
            return Vec::new();
        }
        let whole = Origins::from_origins(self.origins.clone());
        let mut at = 0;
        (lengths.iter())
            .map(|length| {
                at += length;
                whole.part(at - length..at)
            })
            .collect()
    }
}

/// The rows of `code` shown in a code block. `text` is the number of the
/// text of the block that `code` is, or none when what the block shows is
/// not the document's text. `code` may be a stretch of the block's code
/// that starts `offset` bytes in.
pub(crate) fn code_rows(code: &str, text: Option<u32>, offset: usize) -> Vec<Row> {
    let mut start = 0;
    code.split_inclusive('\n')
        .map(|raw| {
            let line = raw.strip_suffix('\n').unwrap_or(raw);
            let line = line.strip_suffix('\r').unwrap_or(line);
            let Spread {
                spread,
                replaced,
                mut origins,
            } = expand_tabs_with(line);
            let (text_of_row, highlighted) = match replaced {
                Some(replaced) => (replaced, Some(spread)),
                None => (spread, None),
            };
            let first = (offset + start) as u32;
            let line_end = first + line.len() as u32;
            start += raw.len();
            let ending = line_end..(offset + start) as u32;
            match text {
                Some(text) => {
                    for origin in &mut origins {
                        origin.text = text;
                        origin.doc = origin.doc.start + first..origin.doc.end + first;
                    }
                }
                None => origins.clear(),
            }
            Row {
                text: text_of_row,
                highlighted,
                origins,
                doc: text.map(|text| (text, first..line_end)),
                ending,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halfway_rounds_up_and_keeps_the_first_colour_it_cannot_mix() {
        let text = Color::Rgb(0xc0, 0xc5, 0xce);
        let page = Color::Rgb(0x2b, 0x30, 0x3b);
        let mid = Some(Color::Rgb(118, 123, 133));
        assert_eq!(halfway(Some(text), Some(page)), mid);
        assert_eq!(halfway(Some(page), Some(text)), mid);
        assert_eq!(halfway(Some(text), None), Some(text));
        assert_eq!(halfway(Some(text), Some(Color::Palette(0))), Some(text));
        let palette = Some(Color::Palette(7));
        assert_eq!(halfway(palette, Some(page)), palette);
        assert_eq!(halfway(None, Some(page)), None);
    }

    #[test]
    fn expanded_tabs_keep_line_breaks_and_replace_other_controls() {
        let plain = expand_tabs_with("a\tb\nc");
        assert_eq!(plain.shown(), "a   b\nc");
        assert!(plain.replaced.is_none());
        assert_eq!(
            expand_tabs_with("a\x1b\u{9b}b").shown(),
            "a\u{fffd}\u{fffd}b"
        );
    }

    #[test]
    fn the_columns_of_a_line_are_the_width_of_the_line_with_its_tabs_spread() {
        let lines = [
            "plain",
            "\tone\ttwo\t\tx",
            "漢字\tx",
            "e\u{301}\tx",
            // A sequence that is one wide glyph, then a tab.
            "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\tx",
            "\u{2764}\u{FE0F}\tx",
            "a\u{2764}\u{FE0F}\t\u{2764}\u{FE0F}\tx",
        ];
        for line in lines {
            assert_eq!(columns(line), expand_tabs(line).width(), "{line:?}");
        }
    }
}
