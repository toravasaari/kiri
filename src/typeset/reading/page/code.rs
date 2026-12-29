//! Code blocks and diagrams in reading mode's page, and the bands that a long
//! one is cut into.

use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::rc::Rc;

use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::typeset::layout::highlight;
use crate::typeset::layout::{code_rows, columns, shown_line};
use crate::typeset::marking::starts_file;
use crate::typeset::model::Block;
use crate::typeset::reading::inlines::push_run;
use crate::typeset::reading::marking::Ground;
use crate::typeset::reading::octicons::{self, Icon};
use crate::typeset::reading::page::{
    BAR_ROOM, Band, FITS, Flow, Label, Picture, Piece, Shape, UNBOUNDED, Wide, push_with,
};
use crate::typeset::reading::paint::Canvas;
use crate::typeset::reading::pixels::Pixels;
use crate::typeset::reading::places::ItemAt;
use crate::typeset::reading::text::{self, Brush, Run};
use crate::typeset::style::{Origin, Origins};
use crate::typeset::text::without_last_break;
use crate::typeset::top_row::TopRow;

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

/// Where the box of a code block that can be copied, or of a stretch of one,
/// is on the page.
#[derive(Debug, Clone, PartialEq)]
pub struct CodePlace {
    /// What of the document it is the box of.
    pub(in crate::typeset::reading) at: ItemAt,
    /// The rectangle, in the page's pixels. A band shows as much of its width
    /// as the band shows at a time.
    pub rect: Piece,
    /// Whether its top and its bottom side are open: a block cut in stretches
    /// goes on there.
    pub open: (bool, bool),
    /// The band it is in, if it is in one.
    pub band: Option<usize>,
    /// Where its copy icon is, in the page's pixels, on the stretch that has
    /// its top row. It does not scroll with a band.
    pub icon: Option<Piece>,
}

/// The copy icon's pictures drawn so far for a page, one for each side and
/// colour: the blocks of the page, those inside others too, share them.
#[derive(Clone, Default)]
pub(super) struct CopyIcons(Rc<RefCell<Vec<Drawn>>>);

/// How far the copy icon is from the top and the right edge of its box, as a
/// share of the text's size, where the padding above the code has room.
const ICON_GAP: f32 = 0.35;

/// The least gap that keeps the icon clear of the frame round the selected
/// block, in pixels.
const ICON_CLEAR: f32 = 3.0;

/// The side of the copy icon and its gap, in whole pixels, in a box with
/// `padding` above its code, at the size of the text `size`, where the icon
/// would be `side` wide: the gap is what keeps the icon out of the first line
/// of code, if that is less than [`ICON_GAP`], and no less than
/// [`ICON_CLEAR`], for which a small icon gives up of its side.
fn icon_fit(size: f32, padding: f32, side: f32) -> (f32, f32) {
    let gap = (ICON_GAP * size).min(padding - side);
    let gap = gap.floor().max(ICON_CLEAR);
    (side.min((padding - gap).floor()).max(1.0), gap)
}

/// The side and the colour of a picture, and the picture.
type Drawn = ((u32, Brush), Rc<Pixels>);

impl CopyIcons {
    fn get(&self, side: u32, color: Brush) -> Rc<Pixels> {
        let mut drawn = self.0.borrow_mut();
        if let Some((_, pixels)) = drawn.iter().find(|(of, _)| *of == (side, color)) {
            return Rc::clone(pixels);
        }
        let pixels = Rc::new(Pixels::new(octicons::icon(Icon::Copy, side, color)));
        drawn.push(((side, color), Rc::clone(&pixels)));
        pixels
    }
}

impl CodePlace {
    /// The same place among the bands of a flow that has `bands` of them
    /// before its own.
    pub(super) fn after_bands(mut self, bands: usize) -> Self {
        self.band = self.band.map(|band| band + bands);
        self
    }

    /// How wide the box is where it shows: all of it, or in one of the
    /// page's `bands` no more than the band shows at a time.
    pub(in crate::typeset::reading) fn shown_width(&self, bands: &[Band]) -> f32 {
        (self.band.and_then(|band| bands.get(band)))
            .map_or(self.rect.width, |band| self.rect.width.min(band.visible))
    }
}

impl Piece {
    /// The rectangle of a code box on whole pixels, each of its four edges
    /// rounded by itself: a position and a size rounded apart can end a pixel
    /// from where their sum rounds to.
    ///
    /// The rule: the outline of a block without colours, the frame of the
    /// selected block and the rows counted as touched take their edges from
    /// here, so that the frame covers the outline exactly, and a box laid out
    /// inside the page is drawn inside it. A click goes by the rectangle as
    /// the layout has it, which [`CodePlace::rect`] keeps.
    pub(in crate::typeset::reading) fn on_whole_pixels(self) -> Piece {
        let (x, y) = (self.x.round(), self.y.round());
        Piece {
            x,
            y,
            width: (self.x + self.width).round() - x,
            height: (self.y + self.height).round() - y,
        }
    }
}

/// What a code block shows: its code, whole, and what is known of it.
#[derive(Clone, Copy)]
pub(super) struct Source<'a> {
    pub(super) language: Option<&'a str>,
    pub(super) code: &'a str,
    /// Whether it is a whole file, whose first line may start with a byte
    /// order mark.
    pub(super) whole_file: bool,
    /// Whether it can be copied, so that the page keeps where its box is.
    pub(super) copyable: bool,
}

impl<'a> Source<'a> {
    /// What `block` shows, when it is a code block.
    fn of(block: &'a Block) -> Option<Self> {
        match block {
            Block::CodeBlock {
                language,
                code,
                whole_file,
            } => Some(Self {
                language: language.as_deref(),
                code,
                whole_file: *whole_file,
                copyable: block.copyable(),
            }),
            _ => None,
        }
    }
}

/// Where the box of a code block, or of a stretch of one, stands, and which
/// part of the block it is.
struct Boxed {
    x: f32,
    width: f32,
    /// Whether it holds the block's first and last lines, when the block is
    /// cut in stretches; none for a block that is whole.
    cut: Option<(bool, bool)>,
    /// Whether it is in a band, which scrolls sideways.
    banded: bool,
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

/// Where the pieces on the top row of a code box start, whose left edge and
/// width, as far as it shows, are `left` and `width`, at the size of the text
/// `size`: the icon, which is as wide as `icon` says first and as far from the
/// right edge as it says second, and the name, `name` wide, before it, the
/// icon's width apart. A piece that is not there, or has no room beside the
/// icon, has no place: the name goes first. Without an icon the name stays,
/// however narrow the box.
pub(super) fn top_row_places(
    (left, width): (f32, f32),
    size: f32,
    (name, icon): (Option<f32>, Option<(f32, f32)>),
) -> (Option<f32>, Option<f32>) {
    let inset = 0.6 * size;
    let Some((icon, gap)) = icon else {
        return (name.map(|name| left + width - inset - name), None);
    };
    let at = left + width - gap - icon;
    if at < left + inset {
        return (None, None);
    }
    let name = name.map(|name| at - icon - name);
    (name.filter(|&name| name >= left + inset), Some(at))
}

#[cfg(test)]
impl Band {
    /// What `of` makes of the label of the block in it, when it has one.
    pub(in crate::typeset::reading) fn label_as<T>(
        &self,
        of: impl Fn(&text::Paragraph) -> T,
    ) -> Option<T> {
        let label = self.label.as_ref()?;
        label.name.as_ref().map(|(name, _)| of(name))
    }
}

impl Label {
    /// The same label with its tops from `top`, the band's.
    fn below(self, top: f32) -> Self {
        Self {
            name: self.name.map(|(name, y)| (name, y - top)),
            icon: self.icon.map(|(icon, y, gap)| (icon, y - top, gap)),
        }
    }

    /// Draws the label of a band whose left edge and width, as far as it
    /// shows, are `shown`, on a canvas whose top is `from` pixels below the
    /// band's, at the size of the text `size`, with `check` in the place of
    /// the icon when the block was just copied.
    pub(super) fn draw(
        &self,
        canvas: &mut Canvas,
        shown: (f32, f32),
        size: f32,
        from: f32,
        check: Option<&Pixels>,
    ) {
        let widths = (
            self.name.as_ref().map(|(name, _)| name.width()),
            (self.icon.as_ref()).map(|(icon, _, gap)| (icon.width() as f32, *gap)),
        );
        let (name, icon) = top_row_places(shown, size, widths);
        if let (Some(x), Some((paragraph, y))) = (name, &self.name) {
            canvas.text(paragraph, x, y - from, None);
        }
        if let (Some(x), Some((pixels, y, _))) = (icon, &self.icon) {
            canvas.picture(check.unwrap_or(pixels), x.round(), y - from);
        }
    }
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

    /// Lays the code block `block` out, as the picture of a diagram or
    /// formula it is drawn as, centred as the diagram's language says, or as
    /// code with why it could not be drawn below it.
    pub(super) fn code_or_diagram(&mut self, block: &Block, x: f32, width: f32) {
        let Some(source) = Source::of(block) else {
            return;
        };
        if let Some(slice) = self.slice.take() {
            return self.code_stretch(source, slice, x, width);
        }
        let Source { language, code, .. } = source;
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
        self.code(source, x, width);
        self.text_is(None);
        if let Some(message) = failed {
            self.below_code(&message, self.look.error, x, width);
        }
        self.notices(source, x, width);
    }

    /// Lays `message` out in `color` below a code block at `x`, `width`
    /// pixels wide. Hidden characters are marked as in code, which the
    /// message may quote.
    fn below_code(&mut self, message: &str, color: Brush, x: f32, width: f32) {
        self.y += 0.5 * self.look.size;
        let style = text::Look {
            size: self.look.size,
            line_height: self.look.spacing.line_height,
            color,
            ..text::Look::PLAIN
        };
        let runs = self.look.marked_source(Run::new(message), color);
        let paragraph = text::lay_out(self.fonts, &runs, &style, width);
        self.y += self.text(paragraph, x);
    }

    /// Lays out which characters are marked in the code block `source`, below
    /// it, in the colour of the highlight; nothing when none are.
    pub(super) fn notices(&mut self, source: Source, x: f32, width: f32) {
        let hidden = self.look.hidden;
        let Some(marking) = hidden.marking else {
            return;
        };
        let notices = marking.notices(source.code, source.whole_file);
        if !notices.is_empty() {
            let color = hidden.warning.unwrap_or(self.look.text);
            self.below_code(&notices.join("\n"), color, x, width);
        }
    }

    /// Lays a code block out at `x`: at least `width` pixels wide, as wide
    /// as its longest line up to the area's edge, and with lines longer
    /// than that wrapped at the edge.
    pub(super) fn code(&mut self, source: Source, x: f32, width: f32) {
        let set = self.code_set(x, width);
        let (runs, _, last) = self.code_runs(source, 0..source.code.len(), None);
        let mut paragraph = text::lay_out(self.fonts, &runs, &set.style, set.line_width);
        paragraph.last_break = last.and_then(|last| last.place_in(&paragraph));
        let (_, natural) = paragraph.content_widths();
        let (banded, block_width) = set.frame(natural, width);
        let place = Boxed {
            x,
            width: block_width,
            cut: None,
            banded,
        };
        let draw = move |flow: &mut Self| flow.boxed(source, paragraph, place);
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
    fn code_stretch(&mut self, source: Source, slice: Slice, x: f32, width: f32) {
        let Source { code, .. } = source;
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
        let (runs, after, last_row) = self.code_runs(source, start..end, from);
        let natural = match &open {
            Some(open) => open.natural,
            None => self.natural_width(source, &set.style),
        };
        let mut paragraph = text::lay_out(self.fonts, &runs, &set.style, set.line_width);
        paragraph.last_break = last_row.and_then(|last| last.place_in(&paragraph));
        let (banded, block_width) = set.frame(natural, width);
        self.open = (!last).then(|| Open::after(open.as_ref(), stretch, after, natural));
        let place = Boxed {
            x,
            width: block_width,
            cut: Some((first, last)),
            banded,
        };
        let draw = move |flow: &mut Self| flow.boxed(source, paragraph, place);
        match banded {
            true => self.band_with(x, block_width, (last, !first), draw),
            false => {
                draw(self);
            }
        }
        self.text_is(None);
        if last {
            self.notices(source, x, width);
        }
    }

    /// Lays out the box of the code block `source` from the pen down, with
    /// `paragraph`, its code or a stretch of it, inside: a fill in the
    /// block's background, or an outline when it has none, and the name of
    /// its language at the top right. The label of a band is given back.
    fn boxed(&mut self, source: Source, paragraph: text::Paragraph, place: Boxed) -> Option<Label> {
        let Boxed {
            x,
            width,
            cut,
            banded,
        } = place;
        let look = *self.look;
        let size = look.size;
        let padding = look.spacing.code_padding * size;
        let (first, last) = cut.unwrap_or((true, true));
        let above = if first { padding } else { 0.0 };
        let below = if last { padding } else { 0.0 };
        let top = self.y;
        let height = match cut {
            None => paragraph.height() + 2.0 * padding,
            Some(_) if last => paragraph.height() + above + below,
            // A stretch that goes on fills the row it ends in.
            Some(_) => {
                let content = paragraph.height() + above + below;
                ((top + content) / self.row).ceil() * self.row - top
            }
        };
        let radius = look.spacing.code_radius * size;
        // A whole file without a background has no box: no outline and no
        // name.
        let frameless = look.code_frame && source.whole_file;
        let framed = look.code_frame && !frameless;
        let rect = Piece {
            x,
            y: top,
            width,
            height,
        };
        if let Some(color) = look.code_block {
            let fill = match cut {
                None => Shape::RoundRect {
                    x,
                    y: top,
                    width,
                    height,
                    radius,
                    color,
                },
                Some(_) => {
                    let above = if first { radius } else { 0.0 };
                    let below = if last { radius } else { 0.0 };
                    Shape::Stripe {
                        x,
                        y: top,
                        width,
                        height,
                        radii: [above, above, below, below],
                        color,
                    }
                }
            };
            self.push(top..top + height, fill);
        } else if framed {
            // On whole pixels, so that the lines are sharp. A band's items
            // are moved to its own corner, which is where it starts.
            let whole = rect.on_whole_pixels();
            self.push(
                whole.y..whole.y + whole.height,
                Shape::Frame {
                    x: if banded { x } else { whole.x },
                    y: whole.y,
                    width: whole.width,
                    height: whole.height,
                    radius,
                    color: look.table_border,
                    open: (!first, !last),
                },
            );
        }
        self.y += above;
        self.text(paragraph, x + padding);
        let place = self.item_at().filter(|_| source.copyable);
        // Only the first stretch of a block has its top row, and a whole
        // file without a background has no box to have one.
        let language = source.language.filter(|_| first && !frameless);
        let icon = look.icon.filter(|_| source.copyable && first && !frameless);
        let row = TopRow::of(language, look.label.is_some(), icon.is_some());
        let (label, icon) = self.top_row(row, icon, (x, top, width), banded);
        if let Some(at) = place {
            // The bands before this one are laid out, so it is the next.
            let band = banded.then_some(self.bands.len());
            self.codes.push(CodePlace {
                at,
                rect,
                open: (!first, !last),
                band,
                icon,
            });
        }
        self.y = top + height;
        label
    }

    /// The runs of the bytes `bytes` of a block's code, highlighted in its
    /// language and its hidden characters marked, with its lines one below
    /// another and what each shows of the text of the block, and where the
    /// highlighting is after them. The bytes are all of the code, or a stretch
    /// of it, and the highlighting goes on from `from`.
    fn code_runs(
        &self,
        source: Source,
        bytes: Range<usize>,
        from: Option<&highlight::Saved>,
    ) -> (Vec<Run>, Option<highlight::Saved>, Option<LastRow>) {
        let (code, offset) = (&source.code[bytes.clone()], bytes.start);
        let ground = self.ground(self.look.code_text);
        let mut runs = Vec::new();
        let rows = code_rows(code, self.cursor.get().text(), offset);
        let (coloured, after) = self.highlight.lines_from(source.language, code, from);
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
            let lengths: Vec<usize> = line.iter().map(|run| run.text.len()).collect();
            let mut from = (rows.get(index))
                .map(|row| row.parts(&lengths))
                .unwrap_or_default()
                .into_iter();
            let line = (line.into_iter())
                .map(|run| Run {
                    from: from.next().unwrap_or_default(),
                    ..run
                })
                .collect();
            let of_file = starts_file(source.whole_file, offset, index);
            let line = (self.look.hidden).code(line, ground, of_file);
            written += line.iter().map(|run| run.text.len()).sum::<usize>();
            carried = line.iter().any(|run| !run.from.is_empty());
            for run in line.into_iter().filter(|run| !run.text.is_empty()) {
                push_run(&mut runs, run);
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

    /// What the text of a code block in the colour `text` stands on.
    fn ground(&self, text: Brush) -> Ground {
        Ground {
            color: self.look.code_block.unwrap_or(self.look.behind()),
            text,
            stripe: None,
        }
    }

    /// What stands on the top row of a code block `block_width` pixels wide
    /// whose box starts at `top`, in the padding above the code: the name of
    /// its language, in one line of its own height, so that a long first line
    /// never runs under it, its hidden characters marked as in code, and the
    /// copy icon in the colour `icon`, as high as the name is large. A band
    /// draws them at its own corner, whatever the offset, and not scrolled
    /// with the code: they are given back then. With them, where the icon is
    /// drawn, in the page's pixels.
    fn top_row(
        &mut self,
        row: TopRow,
        icon: Option<Brush>,
        (x, top, block_width): (f32, f32, f32),
        banded: bool,
    ) -> (Option<Label>, Option<Piece>) {
        let size = self.look.size;
        let padding = self.look.spacing.code_padding * size;
        let label_size = size * self.look.spacing.label_size;
        // With an icon, in the corner, the name is centred on it; alone, in
        // the padding above the code.
        let fit = icon.map(|_| icon_fit(size, padding, label_size.round().max(1.0)));
        let middle = |height: f32| match fit {
            Some((side, gap)) => top + gap + (side - height) / 2.0,
            None => top + ((padding - height) / 2.0).max(0.0),
        };
        let name = row.name.zip(self.look.label).map(|(language, color)| {
            let style = text::Look {
                size: label_size,
                line_height: 1.0,
                color,
                ..text::Look::PLAIN
            };
            let runs = (self.look.hidden).code(vec![Run::new(language)], self.ground(color), false);
            let name = text::lay_out(self.fonts, &runs, &style, block_width);
            let y = middle(name.height());
            (Box::new(name), y)
        });
        let icon = icon.zip(fit).map(|(color, (side, gap))| {
            (
                self.copy_icons.get(side as u32, color),
                middle(side).round(),
                gap,
            )
        });
        let widths = (
            name.as_ref().map(|(name, _)| name.width()),
            (icon.as_ref()).map(|(icon, _, gap)| (icon.width() as f32, *gap)),
        );
        // A band shows as much of the box as fits in the room.
        let shown = match banded {
            true => self.visible_from(x),
            false => block_width,
        };
        let (name_x, icon_x) = top_row_places((x, shown), size, widths);
        let place = icon_x.zip(icon.as_ref()).map(|(x, (pixels, y, _))| Piece {
            x: x.round(),
            y: *y,
            width: pixels.width() as f32,
            height: pixels.height() as f32,
        });
        if banded {
            let label = (name.is_some() || icon.is_some()).then_some(Label { name, icon });
            return (label, place);
        }
        if let (Some(x), Some((name, y))) = (name_x, name) {
            self.push(
                y..y + name.height(),
                Shape::Text {
                    paragraph: name,
                    x,
                    y,
                    chip: None,
                },
            );
        }
        if let (Some(place), Some((pixels, ..))) = (place, icon) {
            let Piece { x, y, height, .. } = place;
            self.push(y..y + height, Shape::Picture { x, y, pixels });
        }
        (None, place)
    }

    /// How many pixels of a band that starts at `x` show at a time.
    fn visible_from(&self, x: f32) -> f32 {
        (self.area - x).max(1.0)
    }

    /// How wide the longest line of the code of `source` is, in pixels, as
    /// `style` sets it with its hidden characters marked, found without
    /// shaping the lines: a count of the columns they take, a tab spread to a
    /// multiple of four and a wide character as two, times the advance of a
    /// character of the monospace font. That is the
    /// width the shaping gives where every character has the advance of the
    /// font's own, as the characters of code do. A run of text between tabs
    /// counts as the larger of its string width and the sum of its
    /// characters' widths, so that a sequence the font cannot join, which
    /// shapes as the characters it is made of, is not counted narrower than
    /// it is set: the estimate is an upper bound.
    fn natural_width(&self, source: Source, style: &text::Look) -> f32 {
        const PROBE: usize = 64;
        let probe = text::lay_out(
            self.fonts,
            &[Run::new(&"0".repeat(PROBE))],
            style,
            UNBOUNDED,
        );
        let advance = probe.content_widths().1 / PROBE as f32;
        let marking = self.look.hidden.marking;
        let widest = (source.code.split('\n').enumerate())
            .map(|(index, line)| {
                let of_file = starts_file(source.whole_file, 0, index);
                match marking.filter(|marking| marking.changes_code(line, of_file)) {
                    Some(marking) => {
                        let line = line.strip_suffix('\r').unwrap_or(line);
                        upper_columns(&marking.code_text(&shown_line(line), of_file))
                    }
                    None => upper_columns(line),
                }
            })
            .max()
            .unwrap_or(0);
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
            visible: self.visible_from(x),
            content,
            bar,
            continues,
            label: label.map(|label| label.below(top)),
            items,
        });
        self.y = top + rows * row;
    }
}
