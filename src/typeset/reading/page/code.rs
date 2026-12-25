//! Code blocks and diagrams in reading mode's page, and the bands that a long
//! one is cut into.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::typeset::layout::highlight;
use crate::typeset::layout::{code_rows, columns};
use crate::typeset::reading::page::{
    BAR_ROOM, Band, FITS, Flow, Label, Picture, Shape, UNBOUNDED, Wide, push_with,
};
use crate::typeset::reading::text::{self, Brush, Run};
use crate::typeset::style::{Origin, Origins};
use crate::typeset::text::without_last_break;

/// The last row of the code of a paragraph: where it starts in the
/// paragraph's text, whether what is drawn of it carries a place, and the
/// place it is given when not.
struct LastRow {
    start: usize,
    carried: bool,
    place: Origin,
}

impl LastRow {
    /// The row's place, when `paragraph` draws nothing of the row.
    fn place_in(self, paragraph: &text::Paragraph) -> Option<Origin> {
        let end = paragraph.text().len();
        let drawn =
            self.carried && self.start < end && !paragraph.boxes(self.start..end).is_empty();
        (!drawn).then_some(self.place)
    }
}

/// Which part of its code one stretch of a code block that is cut shows: its
/// bytes of the code, and whether it holds the block's first and last lines.
///
/// The walk's own type for a stretch, `Stretch` in `typeset/stretch.rs`,
/// says the same and more. The page does not know it: it must stay free of
/// the walk, which is the driver's, so `Pixels::entry` copies the four fields
/// that the page needs into a `Slice`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slice {
    pub start: usize,
    pub end: usize,
    pub first: bool,
    pub last: bool,
}

/// What a code block that is cut in stretches carries from one stretch to
/// the next: where its highlighting is, how wide the block is, and what its
/// code before the stretch is, which the colours of the stretch depend on.
#[derive(Debug, Clone)]
pub struct Open {
    /// Where the highlighting is after the lines laid out; none for code
    /// without colours.
    pub highlight: Option<highlight::Saved>,
    /// The width of its longest line in pixels, as one band of the block
    /// has it, found without shaping the block (see [`Flow::natural_width`]).
    pub natural: f32,
    /// A hash of the block's code before the next stretch.
    pub before: u64,
}

impl Open {
    /// What goes on after `stretch` of a code block, which went on from
    /// `before`, if it did, and left its highlighting as `highlight` is.
    fn after(
        before: Option<&Open>,
        stretch: &str,
        highlight: Option<highlight::Saved>,
        natural: f32,
    ) -> Self {
        let mut hasher = DefaultHasher::new();
        before.map_or(0, |open| open.before).hash(&mut hasher);
        stretch.hash(&mut hasher);
        Self {
            highlight,
            natural,
            before: hasher.finish(),
        }
    }
}

/// How the lines of a code block are set, whole or in stretches: the look of
/// its text, its padding, the room it has and the width of its lines.
struct CodeSet {
    style: text::Look,
    padding: f32,
    room: f32,
    scroll: bool,
    line_width: f32,
}

impl CodeSet {
    /// Whether a block whose longest line is `natural` pixels wide is a band
    /// that scrolls sideways, and how wide its box is, which a band has all
    /// of the line's width and another block as much as its lines ask for.
    fn frame(&self, natural: f32, width: f32) -> (bool, f32) {
        // A line that reaches the area's edge to within rounding fits.
        let box_width = natural + 2.0 * self.padding;
        let banded = self.scroll && box_width > self.room + FITS;
        match banded {
            true => (true, box_width),
            false => (false, box_width.clamp(width, self.room)),
        }
    }
}

/// The columns [`columns`] counts for `line`, or more where the font may not
/// join what the string width counts as one glyph: each run of text between
/// tabs takes the larger of its string width and the sum of the widths of
/// its characters, and the tabs are spread by `columns` as before.
fn upper_columns(line: &str) -> usize {
    if line.is_ascii() {
        return columns(line);
    }
    let runs: Vec<String> = line
        .split('\t')
        .map(|run| {
            let by_char: usize = run.chars().map(|c| c.width().unwrap_or(0)).sum();
            "x".repeat(by_char.max(run.width()))
        })
        .collect();
    columns(&runs.join("\t"))
}

impl Flow<'_> {
    /// How a code block at `x`, at least `width` pixels wide, is set.
    fn code_set(&self, x: f32, width: f32) -> CodeSet {
        let look = self.look;
        let size = look.size;
        let padding = look.spacing.code_padding * size;
        let room = (self.area - x).max(width);
        let scroll = self.wide == Wide::Scroll;
        CodeSet {
            style: text::Look {
                size: size * text::CODE_SIZE,
                line_height: look.spacing.code_line_height,
                color: look.code_text,
                mono: true,
                wrap: text::Wrap::Anywhere,
                ..text::Look::PLAIN
            },
            padding,
            room,
            scroll,
            // Scrolling, the lines stay whole; wrapping, they break at the
            // area's edge.
            line_width: if scroll {
                UNBOUNDED
            } else {
                room - 2.0 * padding
            },
        }
    }

    /// Lays a code block out, as the picture of a diagram or formula it is
    /// drawn as, centred as the diagram's language says, or as code with
    /// why it could not be drawn below it.
    pub(super) fn code_or_diagram(
        &mut self,
        language: Option<&str>,
        code: &str,
        x: f32,
        width: f32,
    ) {
        if let Some(slice) = self.slice.take() {
            return self.code_stretch(language, code, slice, x, width);
        }
        let picture = match language {
            Some(language) => self.pictures.diagram(language, code, (width, f32::MAX)),
            None => Picture::None,
        };
        let centred = language.is_some_and(crate::typeset::diagrams::names::centred) || self.centre;
        let failed = match &picture {
            Picture::Failed(message) => message.clone(),
            _ => None,
        };
        let first = self.items.len();
        if self.place(picture, None, x, width, centred) {
            // The picture stands in the place of the code.
            self.picture_is(first, 0..without_last_break(code).len());
            return;
        }
        self.code(language, code, x, width);
        self.text_is(None);
        if let Some(message) = failed {
            self.y += 0.5 * self.look.size;
            let style = text::Look {
                size: self.look.size,
                line_height: self.look.spacing.line_height,
                color: self.look.error,
                ..text::Look::PLAIN
            };
            let paragraph = text::lay_out(self.fonts, &[Run::new(&message)], &style, width);
            self.y += self.text(paragraph, x);
        }
    }

    /// Lays a code block out at `x`: at least `width` pixels wide, as wide
    /// as its longest line up to the area's edge, and with lines longer
    /// than that wrapped at the edge.
    pub(super) fn code(&mut self, language: Option<&str>, code: &str, x: f32, width: f32) {
        let look = *self.look;
        let size = look.size;
        let set = self.code_set(x, width);
        let padding = set.padding;
        let (runs, _, last) = self.code_runs(language, code, 0, None);
        let mut paragraph = text::lay_out(self.fonts, &runs, &set.style, set.line_width);
        paragraph.last_break = last.and_then(|last| last.place_in(&paragraph));
        let (_, natural) = paragraph.content_widths();
        let (banded, block_width) = set.frame(natural, width);
        let draw = move |flow: &mut Self| {
            let height = paragraph.height() + 2.0 * padding;
            let top = flow.y;
            if let Some(color) = look.code_block {
                flow.push(
                    top..top + height,
                    Shape::RoundRect {
                        x,
                        y: top,
                        width: block_width,
                        height,
                        radius: look.spacing.code_radius * size,
                        color,
                    },
                );
            }
            flow.y += padding;
            flow.text(paragraph, x + padding);
            let label = match (language.filter(|name| !name.is_empty()), look.label) {
                (Some(language), Some(color)) => {
                    flow.label(language, color, (x, top, block_width), banded)
                }
                _ => None,
            };
            flow.y = top + height;
            label
        };
        match banded {
            true => self.band(x, block_width, draw),
            false => {
                draw(self);
            }
        }
    }

    /// Lays one stretch of the code block `code` out: the bytes `slice` of
    /// it, from what the stretch before left in `self.open`. The block is
    /// one box to the eye: the first stretch has the padding and the
    /// rounded corners above, the last below, and a stretch that goes on
    /// ends on a whole row, so that the next starts where it ends. It has
    /// one width, from its longest line, and one scroll bar, below the last
    /// stretch.
    fn code_stretch(
        &mut self,
        language: Option<&str>,
        code: &str,
        slice: Slice,
        x: f32,
        width: f32,
    ) {
        let look = *self.look;
        let size = look.size;
        let set = self.code_set(x, width);
        let Slice {
            start,
            end,
            first,
            last,
        } = slice;
        let stretch = &code[start..end];
        let open = self.open.take();
        let from = open.as_ref().and_then(|open| open.highlight.as_ref());
        let (runs, after, last_row) = self.code_runs(language, stretch, start, from);
        let natural = match &open {
            Some(open) => open.natural,
            None => self.natural_width(code, &set.style),
        };
        let mut paragraph = text::lay_out(self.fonts, &runs, &set.style, set.line_width);
        paragraph.last_break = last_row.and_then(|last| last.place_in(&paragraph));
        let (banded, block_width) = set.frame(natural, width);
        let padding = set.padding;
        self.open = (!last).then(|| Open::after(open.as_ref(), stretch, after, natural));
        let (above, below) = (
            if first { padding } else { 0.0 },
            if last { padding } else { 0.0 },
        );
        let draw = move |flow: &mut Self| {
            let top = flow.y;
            let content = paragraph.height() + above + below;
            // A stretch that goes on fills the row it ends in.
            let height = match last {
                true => content,
                false => ((top + content) / flow.row).ceil() * flow.row - top,
            };
            if let Some(color) = look.code_block {
                let round = look.spacing.code_radius * size;
                let radii = [
                    if first { round } else { 0.0 },
                    if first { round } else { 0.0 },
                    if last { round } else { 0.0 },
                    if last { round } else { 0.0 },
                ];
                flow.push(
                    top..top + height,
                    Shape::Stripe {
                        x,
                        y: top,
                        width: block_width,
                        height,
                        radii,
                        color,
                    },
                );
            }
            flow.y += above;
            flow.text(paragraph, x + padding);
            let label = match (
                language.filter(|name| first && !name.is_empty()),
                look.label,
            ) {
                (Some(language), Some(color)) => {
                    flow.label(language, color, (x, top, block_width), banded)
                }
                _ => None,
            };
            flow.y = top + height;
            label
        };
        match banded {
            true => self.band_with(x, block_width, (last, !first), draw),
            false => {
                draw(self);
            }
        }
        self.text_is(None);
    }

    /// The runs of `code`, highlighted in `language`, with its lines one
    /// below another and what each shows of the text of the block, and where
    /// the highlighting is after them. `code` is the block's, or a stretch
    /// of it that starts `offset` bytes in, and the highlighting goes on from
    /// `from`.
    fn code_runs(
        &self,
        language: Option<&str>,
        code: &str,
        offset: usize,
        from: Option<&highlight::Saved>,
    ) -> (Vec<Run>, Option<highlight::Saved>, Option<LastRow>) {
        let mut runs = Vec::new();
        let rows = code_rows(code, self.cursor.get().text(), offset);
        let (coloured, after) = self.highlight.lines_from(language, code, from);
        // Where the last row starts in the text of the runs, and whether its
        // runs carry the place of anything.
        let (mut written, mut last_start, mut carried) = (0, 0, false);
        for (index, line) in coloured.into_iter().enumerate() {
            if index > 0 {
                // The line break between two lines is the document's: the
                // line ending, which is one byte as it is, or two, as a whole.
                let from = rows.get(index - 1).and_then(|row| row.line_break());
                let from = Origins::from_origins(from);
                push_with(&mut runs, "\n", &Run::default(), from);
                written += 1;
            }
            last_start = written;
            written += line.iter().map(|run| run.text.len()).sum::<usize>();
            let lengths: Vec<usize> = line.iter().map(|run| run.text.len()).collect();
            let mut from = (rows
                .get(index)
                .map(|row| row.parts(&lengths))
                .unwrap_or_default())
            .into_iter();
            carried = from.as_slice().iter().any(|origins| !origins.is_empty());
            for run in line {
                push_with(
                    &mut runs,
                    &run.text.clone(),
                    &run,
                    from.next().unwrap_or_default(),
                );
            }
        }
        // No line break follows the last line in the runs, so one that draws
        // nothing has no byte of the text on the page: its place is told
        // apart from the runs.
        let last = (rows.last().and_then(|row| row.place())).map(|place| LastRow {
            start: last_start,
            carried,
            place,
        });
        (runs, after, last)
    }

    /// The language label of a code block `block_width` pixels wide whose
    /// box starts at `top`, in the padding above the code, in one line of its
    /// own height, so that a long first line never runs under it. A band
    /// draws it at its own corner, whatever the offset, and not scrolled with
    /// the code: it is given back then.
    fn label(
        &mut self,
        language: &str,
        color: Brush,
        (x, top, block_width): (f32, f32, f32),
        banded: bool,
    ) -> Option<Label> {
        let size = self.look.size;
        let padding = self.look.spacing.code_padding * size;
        let style = text::Look {
            size: size * self.look.spacing.label_size,
            line_height: 1.0,
            color,
            ..text::Look::PLAIN
        };
        let label = text::lay_out(self.fonts, &[Run::new(language)], &style, block_width);
        let label_y = top + ((padding - label.height()) / 2.0).max(0.0);
        if banded {
            return Some(Label {
                paragraph: Box::new(label),
                y: label_y,
            });
        }
        let label_x = x + block_width - 0.6 * size - label.width();
        let label_height = label.height();
        self.push(
            label_y..label_y + label_height,
            Shape::Text {
                paragraph: Box::new(label),
                x: label_x,
                y: label_y,
                chip: None,
            },
        );
        None
    }

    /// How wide the longest line of `code` is, in pixels, as `style` sets
    /// it, found without shaping the lines: a count of the columns they
    /// take, a tab spread to a multiple of four and a wide character as two,
    /// times the advance of a character of the monospace font. That is the
    /// width the shaping gives where every character has the advance of the
    /// font's own, as the characters of code do. A run of text between tabs
    /// counts as the larger of its string width and the sum of its
    /// characters' widths, so that a sequence the font cannot join, which
    /// shapes as the characters it is made of, is not counted narrower than
    /// it is set: the estimate is an upper bound.
    fn natural_width(&self, code: &str, style: &text::Look) -> f32 {
        const PROBE: usize = 64;
        let probe = text::lay_out(
            self.fonts,
            &[Run::new(&"0".repeat(PROBE))],
            style,
            UNBOUNDED,
        );
        let advance = probe.content_widths().1 / PROBE as f32;
        let widest = (code.split('\n')).map(upper_columns).max().unwrap_or(0);
        widest as f32 * advance
    }

    /// Lays out what `lay_out` lays out from the next whole row, `width`
    /// pixels wide from `x`, as a band of its own, which scrolls sideways
    /// in the room the area leaves it, above a scroll bar.
    pub(super) fn band(
        &mut self,
        x: f32,
        width: f32,
        lay_out: impl FnOnce(&mut Self) -> Option<Label>,
    ) {
        self.band_with(x, width, (true, false), lay_out);
    }

    /// [`Flow::band`], with its scroll bar below only when `bar` says, and
    /// going on from the band before it when `continues` does.
    pub(super) fn band_with(
        &mut self,
        x: f32,
        width: f32,
        (bar, continues): (bool, bool),
        lay_out: impl FnOnce(&mut Self) -> Option<Label>,
    ) {
        let row = self.row;
        let top = (self.y / row).ceil() * row;
        self.y = top;
        let start = self.items.len();
        let label = lay_out(self);
        let content = self.y - top;
        let items = (self.items.drain(start..))
            .map(|item| item.shifted(-x, -top))
            .collect();
        let room = if bar { BAR_ROOM * self.look.size } else { 0.0 };
        let rows = ((content + room) / row).ceil().max(1.0);
        self.bands.push(Band {
            top,
            height: rows * row,
            x,
            width,
            visible: (self.area - x).max(1.0),
            content,
            bar,
            continues,
            label: label.map(|label| Label {
                y: label.y - top,
                ..label
            }),
            items,
        });
        self.y = top + rows * row;
    }
}
