//! A heading: its sized or plain text lines, or the rows of its image, and
//! the rule under it.

use std::ops::Range;
use std::rc::Rc;

use super::{Context, Layout, embed};
use crate::typeset::images::size::{self, Placement, Shows};
use crate::typeset::images::{ImageKey, Source, has_marks, heading_words};
use crate::typeset::inputs::Headings;
use crate::typeset::model::Inline;
use crate::typeset::size::TextSize;
use crate::typeset::style::{Line, Origin, Span, Style, push};
use crate::typeset::text;
use crate::typeset::wrap;

/// The bytes of each of `words` in `text`, found by their characters one
/// after another, leaving out white space; none when they are not there as
/// they are.
fn word_places(
    text: &str,
    words: &[crate::typeset::images::HeadingWord],
) -> Option<Vec<Range<usize>>> {
    let mut chars = text.char_indices().filter(|(_, c)| !c.is_whitespace());
    let mut places = Vec::new();
    for word in words {
        let (mut start, mut end) = (None, 0);
        for c in word.text.chars() {
            let (at, found) = chars.next()?;
            if found != c {
                return None;
            }
            start.get_or_insert(at);
            end = at + found.len_utf8();
        }
        places.push(start?..end);
    }
    Some(places)
}

impl Layout<'_> {
    pub(super) fn heading(
        &self,
        level: u8,
        content: &[Inline],
        number: Option<usize>,
        width: usize,
        context: Context,
    ) -> Vec<Line> {
        let heading = self.look.heading(level);
        let sized = self.caps.text_sizing && self.headings != Headings::Plain;
        let size = if sized && !context.nested {
            heading.size
        } else {
            TextSize::NORMAL
        };
        let style = self.style(Style {
            bold: heading.bold,
            italic: heading.italic,
            fg: heading.color,
            bg: heading.background,
            underline: heading.underline,
            size,
            ..Style::default()
        });
        // Indent and fill carry the background but not the underline.
        let background = self.style(Style {
            bg: heading.background,
            ..Style::default()
        });
        let fill_style = Style {
            size,
            ..background.clone()
        };
        // A nested heading's indent would land before the quote bar or the
        // list marker, which are prepended later. A centred heading is
        // centred in the room after it.
        let indented = !context.nested;
        let indent = usize::from(heading.indent).min(width / 4) * usize::from(indented);
        let available = width - indent;
        let mut text = Vec::new();
        // Images and formulas in sized text are drawn in its rows.
        let drawing = Layout {
            embed_width: (size.scale() > 1).then_some(available),
            ..*self
        };
        drawing.inlines(content, &style, &mut text);
        let text = self.marked_text(text);
        let empty = text.is_empty();
        let mut spans = Vec::new();
        if !self.caps.styling {
            push(
                &mut spans,
                &format!("{} ", "#".repeat(usize::from(level))),
                &style,
            );
        }
        spans.extend(text);
        let lead = if indent > 0 {
            vec![Span::new(&" ".repeat(indent), background.clone())]
        } else {
            Vec::new()
        };
        let line = |mut spans: Vec<Span>, fill_style: &Style| {
            let mut trail = Vec::new();
            if background.bg.is_some() {
                wrap::fill(&mut spans, available, fill_style);
                // Scaled text covers a multiple of the scale; cells of
                // normal size fill the rest of the width.
                let used = wrap::width(&spans);
                let rest = available.saturating_sub(used);
                push(&mut trail, &" ".repeat(rest), &background);
            }
            Line {
                lead: lead.clone(),
                trail,
                band: background.bg.is_some().then(|| background.clone().into()),
                ..Line::new(spans)
            }
        };
        let image = match context.nested || empty {
            true => None,
            false => self.heading_image(level, content, number, available),
        };
        // An empty heading takes no room, but keeps its rule.
        let mut lines: Vec<Line> = if empty {
            Vec::new()
        } else if let Some(rows) = image {
            self.heading_rows(rows, available, (&background, &lead))
        } else {
            (embed::lines(self, &spans, available).into_iter())
                .map(|row| {
                    line(
                        self.centre_row(row.spans, available, &fill_style),
                        &fill_style,
                    )
                })
                .collect()
        };
        if heading.rule && self.caps.styling {
            lines.extend(self.text_rule(width, context.nested));
        }
        lines
    }

    /// The rows of a heading's image, each `available` cells wide with the
    /// `background` of the heading, after the `lead` that indents it, and
    /// centred in the room when this layout centres.
    pub(super) fn heading_rows(
        &self,
        rows: Vec<Line>,
        available: usize,
        (background, lead): (&Style, &[Span]),
    ) -> Vec<Line> {
        (rows.into_iter())
            .map(|mut row| {
                let written = row.image.as_ref().map_or(0, |image| image.columns.len());
                if let Some(image) = &mut row.image {
                    image.background = background.bg;
                }
                let pad = self.centre_pad(available, written);
                if pad > 0 {
                    row.prepend(Span::new(&" ".repeat(pad), background.clone()));
                }
                if background.bg.is_some() {
                    let rest = available.saturating_sub(written + pad);
                    push(&mut row.trail, &" ".repeat(rest), background);
                }
                Line {
                    lead: lead.to_vec(),
                    ..row
                }
            })
            .collect()
    }

    /// The rows of the image of the top-level heading of `level` with
    /// `content`, at most `room` cells wide, when headings show as images
    /// and its image loaded. A heading too wide for the room wraps as the
    /// sized one does: each line shows the columns of the image that its
    /// words cover. Only when a word alone is wider than the room is the
    /// whole image shrunk to the room, on one line. A heading with hidden
    /// characters to mark has no image, which would draw them as they are.
    pub(super) fn heading_image(
        &self,
        level: u8,
        content: &[Inline],
        number: Option<usize>,
        room: usize,
    ) -> Option<Vec<Line>> {
        if !crate::typeset::inputs::heading_images(self.headings, self.caps) {
            return None;
        }
        let cell = size::cell_size(self.caps);
        let words = heading_words(content);
        if has_marks(&words, self.marking) {
            return None;
        }
        let key = ImageKey::heading_of(level, words.clone(), cell)
            .with_look(self.looks.heading(level))
            .in_document(self.keys);
        let Some(Ok(Source::Text {
            image,
            breaks,
            ends,
        })) = self.images.get(&key)
        else {
            return None;
        };
        if words.is_empty() || ends.len() != words.len() || breaks.len() + 1 != words.len() {
            return None;
        }
        let (width, height) = image.dimensions();
        let most = self.caps.max_image_cells();
        let columns = u16::try_from(width.div_ceil(u32::from(cell.0))).ok()?;
        let rows = u16::try_from(height.div_ceil(u32::from(cell.1))).ok()?;
        // Kitty places an image at most this many cells wide.
        if columns > most || rows > most {
            return None;
        }
        let room = u16::try_from(room).unwrap_or(u16::MAX);
        let starts: Vec<u16> = std::iter::once(0).chain(breaks.iter().copied()).collect();
        // The words that stay on one line together: each with those glued
        // to it, such as a comma after inline code.
        let mut groups: Vec<Range<usize>> = Vec::new();
        for (index, word) in words.iter().enumerate() {
            match groups.last_mut() {
                Some(group) if word.glued => group.end = index + 1,
                _ => groups.push(index..index + 1),
            }
        }
        let width_of =
            |words: &Range<usize>| ends[words.end - 1].saturating_sub(starts[words.start]);
        let wide = groups.iter().any(|group| width_of(group) > room);
        let (size, lines) = if wide {
            let shrunk = size::size_in((width, height), size::Unit::Pixel, cell, room, rows)?;
            (shrunk, vec![(0..shrunk.columns, 0..words.len())])
        } else {
            let full = size::Size {
                width,
                height,
                columns,
                rows,
            };
            // As many words on each line as its room holds, the gap after
            // the last one aside.
            let mut lines = Vec::new();
            let mut first = 0;
            for group in &groups {
                if group.start > first && width_of(&(first..group.end)) > room {
                    lines.push((starts[first]..ends[group.start - 1], first..group.start));
                    first = group.start;
                }
            }
            lines.push((starts[first]..ends[words.len() - 1], first..words.len()));
            (full, lines)
        };
        let placement = Rc::new(Placement::block(key, size, Shows::Image));
        // Where each word is in the heading's text, if the words are in it
        // as they are.
        let mut flat = String::new();
        text::flatten(content, &mut flat, &mut |_, _| {});
        let at = word_places(&flat, &words);
        let mut rows = Vec::new();
        for (columns, shown) in lines {
            let doc = match &at {
                Some(at) => at[shown.start].start..at[shown.end - 1].end,
                None => 0..flat.len(),
            };
            let origin =
                number.map(|number| Origin::whole(number as u32, doc.start as u32..doc.end as u32));
            let mut text = String::new();
            for word in &words[shown] {
                if !text.is_empty() && !word.glued {
                    text.push(' ');
                }
                text.push_str(&word.text);
            }
            for row in 0..size.rows {
                let mut line = Line::image(Rc::clone(&placement), row);
                if let Some(image) = &mut line.image {
                    image.columns = columns.clone();
                    image.text = Some(text.clone());
                    image.origin.clone_from(&origin);
                }
                rows.push(line);
            }
        }
        Some(rows)
    }
}
