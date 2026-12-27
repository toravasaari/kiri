//! The text of a PDF's page, read from the glyphs hayro gives.
//!
//! A line is the glyphs of one baseline with no wide gap between them,
//! whenever each was drawn, from left to right, and it takes its place among
//! the lines by the glyph of it that was drawn first. No columns are looked
//! for, so a file that draws two columns a row at a time has their lines in
//! turns. Invisible text, as that of a scan, counts. Text that is rotated,
//! vertical or off the page is left out. The file may be hostile, so the
//! characters kept, and those that the glyphs stand for, have limits; what is
//! done with them takes time in line with those, but hayro reads the whole
//! page, whatever it draws.

use hayro::hayro_interpret::font::{Glyph as HayroGlyph, GlyphRun, PositionedGlyph};
use hayro::hayro_interpret::hayro_cmap::{BfString, WritingMode};
use hayro::hayro_interpret::{
    BlendMode, ClipPath, Device, DrawMode, DrawProps, Image, ImageDrawProps, InterpreterSettings,
    SoftMask,
};
use hayro::hayro_syntax::page::Page;
use hayro::kurbo::{Affine, BezPath};

use crate::typeset::images::page_text::PageText;

/// A gap wider than this part of the font's size is a space between words,
/// as is one that the file writes. Measured on 3,970 pages, it misses as
/// many spaces between letters as it adds: about 1 in 1000 each.
const SPACE_GAP: f32 = 0.15;

/// A gap wider than this many times the font's size ends a line.
const LINE_GAP: f32 = 1.2;

/// Glyphs whose baselines are closer than this part of the font's size are of
/// one baseline.
const SAME_BASELINE: f32 = 0.4;

/// Glyphs of the same characters that start closer than this part of the
/// font's size are one, drawn twice, as for bold.
const SAME_GLYPH: f32 = 0.12;

/// How far above its baseline and below it a line reaches, in parts of the
/// font's size.
const ASCENT: f32 = 0.8;
const DESCENT: f32 = 0.2;

/// The width of a glyph whose font gives none, in parts of the font's size.
const NO_WIDTH: f32 = 0.5;

/// The work of a page is at most this many times the characters it may keep:
/// the characters that its glyphs stand for, those left out too. A file may
/// give a glyph a long mapping of characters that are dropped, and draw it
/// over and over.
const WORK: usize = 4;

/// The character of a glyph whose own is not known.
const UNKNOWN: char = '\u{fffd}';

/// The text of `page`, from at most `most` characters of its glyphs, the
/// first drawn. Each brings at most one space or line break, so the text has
/// at most twice as many. hayro may panic.
pub(super) fn read(page: &Page<'_>, settings: &InterpreterSettings, most: usize) -> PageText {
    let (width, height) = page.render_dimensions();
    let mut glyphs = Glyphs {
        width,
        height,
        most,
        characters: 0,
        work: 0,
        read: Vec::new(),
        text: String::new(),
    };
    super::walk(page, settings, &mut glyphs);
    glyphs.laid_out()
}

/// A glyph of the page, placed in points from the top left corner of the page
/// as it is shown.
#[derive(Clone, Copy)]
struct Placed {
    left: f32,
    /// Where its advance ends.
    right: f32,
    baseline: f32,
    size: f32,
    /// Its characters, as bytes of [`Glyphs::text`].
    from: usize,
    to: usize,
}

/// A device that draws nothing and keeps the glyphs of the page, in the order
/// they are drawn.
struct Glyphs {
    width: f32,
    height: f32,
    most: usize,
    characters: usize,
    /// The characters that the glyphs stood for, those left out too.
    work: usize,
    read: Vec<Placed>,
    /// The characters of the glyphs.
    text: String,
}

impl Glyphs {
    fn keep(&mut self, glyph: &PositionedGlyph<'_>, transform: Affine) {
        let [a, b, c, d, x, y] = (transform * glyph.transform()).as_coeffs();
        // Upright, or nearly: rotated text is not read.
        if !(a > 0.0 && b.abs() <= 0.3 * a) {
            return;
        }
        let size = (c.hypot(d) * 1000.0) as f32;
        let (x, y) = (x as f32, y as f32);
        if !(size > 0.0 && size.is_finite() && x.is_finite() && y.is_finite()) {
            return;
        }
        let advance = match &**glyph {
            HayroGlyph::Outline(outline) => outline.advance_width(),
            HayroGlyph::Type3(type3) => type3.advance_width(),
        };
        let advance = advance.map_or(NO_WIDTH * size, |units| units * a.hypot(b) as f32);
        let (left, right) = (x.max(0.0), (x + advance.max(0.0)).min(self.width));
        let across = x < self.width && right >= left;
        let down = y + DESCENT * size > 0.0 && y - ASCENT * size < self.height;
        if !(across && down) {
            return;
        }
        let from = self.text.len();
        let unicode = glyph.as_unicode();
        let mut one = [0; 4];
        let characters: &str = match &unicode {
            Some(BfString::Char(c)) => c.encode_utf8(&mut one),
            Some(BfString::String(text)) => text,
            None => UNKNOWN.encode_utf8(&mut one),
        };
        self.work = self.work.saturating_add(characters.chars().count().max(1));
        let blank = characters.chars().all(char::is_whitespace);
        let room = self.most - self.characters;
        let written = characters.chars().flat_map(written_out);
        let written = written.filter(|c| blank || !c.is_whitespace());
        for c in written.filter(|c| !c.is_control()).take(room) {
            self.text.push(c);
            self.characters += 1;
        }
        if self.text.len() == from {
            return;
        }
        self.read.push(Placed {
            left,
            right,
            baseline: y,
            size,
            from,
            to: self.text.len(),
        });
    }

    /// The text of the glyphs kept, as lines.
    fn laid_out(&self) -> PageText {
        let mut by_baseline: Vec<usize> = (0..self.read.len()).collect();
        by_baseline.sort_by(|&a, &b| self.read[a].baseline.total_cmp(&self.read[b].baseline));
        let mut lines = Vec::new();
        let mut start = 0;
        for end in 1..=by_baseline.len() {
            let first = self.read[by_baseline[start]];
            let same = by_baseline.get(end).is_some_and(|&next| {
                let next = self.read[next];
                next.baseline - first.baseline < SAME_BASELINE * first.size.max(next.size)
            });
            if !same {
                self.cut(&mut by_baseline[start..end], &mut lines);
                start = end;
            }
        }
        // By the first drawn glyph of each.
        lines.sort_by_key(|line: &Line| line.first);
        let mut page = PageText::default();
        for line in lines {
            page.text.push_str(&line.text);
            page.text.push('\n');
            page.edges.extend(line.edges);
            page.lines.push((line.top, line.bottom));
        }
        let known = |c: char| c != UNKNOWN && !c.is_whitespace();
        match page.text.chars().any(known) {
            true => page,
            false => PageText::default(),
        }
    }

    /// The lines of the glyphs `row`, those of one baseline: from left to
    /// right, cut at the wide gaps.
    fn cut(&self, row: &mut [usize], lines: &mut Vec<Line>) {
        // By place, and those at one place as drawn.
        row.sort_by(|&a, &b| (self.read[a].left.total_cmp(&self.read[b].left)).then(a.cmp(&b)));
        let mut start = 0;
        let mut reached = f32::NEG_INFINITY;
        let mut size = 0.0_f32;
        for (at, &index) in row.iter().enumerate() {
            let glyph = self.read[index];
            if at > start && glyph.left - reached > LINE_GAP * size.max(glyph.size) {
                lines.extend(self.line(&row[start..at]));
                start = at;
                reached = f32::NEG_INFINITY;
            }
            reached = reached.max(glyph.right);
            size = glyph.size;
        }
        lines.extend(self.line(&row[start..]));
    }

    /// The line of the glyphs `glyphs`, from left to right; none when they are
    /// all spaces.
    fn line(&self, glyphs: &[usize]) -> Option<Line> {
        let mut line = Line {
            first: usize::MAX,
            text: String::new(),
            edges: Vec::new(),
            top: f32::INFINITY,
            bottom: 0.0,
        };
        // The glyph before, but spaces, and whether a space came since.
        let mut before: Option<Placed> = None;
        let mut written = false;
        let mut end = 0.0_f32;
        let mut edge = 0.0_f32;
        for &index in glyphs {
            let glyph = self.read[index];
            let characters = &self.text[glyph.from..glyph.to];
            if characters.starts_with(' ') {
                written = true;
                continue;
            }
            if let Some(before) = before {
                let size = before.size.max(glyph.size);
                let twice = &self.text[before.from..before.to] == characters
                    && glyph.left - before.left < SAME_GLYPH * size;
                if twice {
                    line.first = line.first.min(index);
                    continue;
                }
                if written || glyph.left - before.right > SPACE_GAP * size {
                    edge = edge.max(before.right.min(glyph.left));
                    line.text.push(' ');
                    line.edges.push(edge);
                }
            }
            let count = characters.chars().count() as f32;
            let each = (glyph.right - glyph.left) / count;
            for (number, c) in characters.chars().enumerate() {
                edge = edge.max(glyph.left + each * number as f32);
                line.text.push(c);
                line.edges.push(edge);
            }
            line.first = line.first.min(index);
            end = end.max(glyph.right);
            line.top = line.top.min(glyph.baseline - ASCENT * glyph.size);
            line.bottom = line.bottom.max(glyph.baseline + DESCENT * glyph.size);
            before = Some(glyph);
            written = false;
        }
        before?;
        // Where the line ends.
        line.edges.push(edge.max(end));
        line.top = line.top.max(0.0);
        line.bottom = line.bottom.min(self.height);
        Some(line)
    }
}

/// A line of text, as [`PageText`] has it, and the glyph of it drawn first.
struct Line {
    first: usize,
    text: String,
    edges: Vec<f32>,
    top: f32,
    bottom: f32,
}

/// The characters that `c` is written as: the letters of a ligature, and a
/// space for any white space.
fn written_out(c: char) -> impl Iterator<Item = char> {
    let letters = match c {
        '\u{fb00}' => "ff",
        '\u{fb01}' => "fi",
        '\u{fb02}' => "fl",
        '\u{fb03}' => "ffi",
        '\u{fb04}' => "ffl",
        '\u{fb05}' | '\u{fb06}' => "st",
        c if c.is_whitespace() => " ",
        _ => "",
    };
    let other = letters.is_empty().then_some(c);
    letters.chars().chain(other)
}

impl<'a> Device<'a> for Glyphs {
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, _: &DrawMode) {
        if run.writing_mode() == WritingMode::Vertical {
            return;
        }
        for glyph in run.glyphs() {
            if self.characters >= self.most || self.work >= self.most.saturating_mul(WORK) {
                return;
            }
            self.keep(glyph, props.transform);
        }
    }

    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(
        &mut self,
        _: f32,
        _: Option<SoftMask<'a>>,
        _: BlendMode,
        _: bool,
        _: bool,
    ) {
    }
    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

#[cfg(test)]
mod tests;
