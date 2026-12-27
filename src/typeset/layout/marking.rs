//! The marks of hidden characters in the cell layout: their colours in code
//! and in running text, and the message below a code block that has some.
//!
//! What is marked, and where the spans are cut for it, is in
//! `typeset/marking.rs`, which reading mode shares.

use std::ops::Range;

use crate::typeset::color::{Color, Underline};
use crate::typeset::hidden::{Base, Place};
use crate::typeset::inputs::TableRows;
use crate::typeset::layout::{Layout, highlight};
use crate::typeset::marking::{Highlighted, MARK, PICTURE, Piece, Turned, Under};
use crate::typeset::model::AlertKind;
use crate::typeset::style::{Line, Spaces, Span, Style, push_span};
use crate::typeset::wrap;

impl Piece for Span {
    fn text(&self) -> &str {
        match self.embed {
            Some(_) => PICTURE,
            None => &self.text,
        }
    }

    /// Of running text, only inline code and a key keep their spaces.
    fn is_inline_code(&self) -> bool {
        self.style.spaces != Spaces::Collapse
    }

    fn before(&self) -> Option<Base> {
        self.before
    }

    fn before_cuts(self) -> Vec<Self> {
        wrap::parts_together(self)
    }

    fn part(&self, bytes: Range<usize>) -> Self {
        Span::part(self, bytes)
    }

    fn append(&mut self, next: Self) {
        self.join(next);
    }

    fn into_mark(self) -> Self {
        self.changed(MARK.to_owned())
    }
}

/// Whether `span` is the mark in the place of hidden characters, not a sign
/// like it that the document has.
pub(super) fn is_mark(span: &Span) -> bool {
    span.text == MARK && span.origins.iter().all(|origin| !origin.exact)
}

impl Layout<'_> {
    /// `spans`, which are one line of code, highlighted or not, with its
    /// hidden characters marked. `starts_file` says that the line is the first
    /// of a file.
    pub(super) fn marked_code(&self, spans: Vec<Span>, starts_file: bool) -> Vec<Span> {
        let Some(marking) = self.marking else {
            return spans;
        };
        // Reversed, highlighted code is in the block's two colours, and not in
        // the colours of its tokens, which would each be a box of its own.
        let text = (self.highlights_code())
            .then(|| highlight::foreground(self.code_theme()).flatten())
            .flatten();
        marking.apply(spans, Place::Code, starts_file, |span, shown| {
            let reversed = Style {
                reverse: true,
                fg: text,
                ..span.style.clone()
            };
            Span {
                style: self.marked_style(&span.style, shown, reversed),
                ..span
            }
        })
    }

    /// `spans`, which are all of the running text of a paragraph, a heading
    /// or the like, with its hidden characters marked.
    pub(super) fn marked_text(&self, spans: Vec<Span>) -> Vec<Span> {
        let Some(marking) = self.marking else {
            return spans;
        };
        let apart = spans.iter().any(|span| span.before.is_some());
        let spans = marking.apply_to_text(spans, |span, shown| self.highlighted(span, shown));
        if !apart {
            return spans;
        }
        // What is before a span matters no more: it is one with the text it
        // follows again, as a character and its selector have to be. A mark
        // stays a span of its own.
        let mut out: Vec<Span> = Vec::with_capacity(spans.len());
        for mut span in spans {
            let apart = span.before.take().is_some();
            match apart && !is_mark(&span) && !out.last().is_some_and(is_mark) {
                true => push_span(&mut out, span),
                false => out.push(span),
            }
        }
        out
    }

    /// Whether `text`, all of the text of a cell of a table, is drawn with a
    /// mark or a highlight or without some of its characters, so that it is
    /// not counted as the plain text that it is.
    pub(super) fn marks_cell(&self, text: &str) -> bool {
        (self.marking).is_some_and(|marking| marking.changes_text(text))
    }

    /// `spans`, which are a line of source shown outside a code block, such
    /// as raw HTML, with its hidden characters marked as in code.
    pub(super) fn marked_source(&self, spans: Vec<Span>) -> Vec<Span> {
        match self.marking {
            Some(marking) => marking.apply(spans, Place::Code, false, |span, shown| {
                self.highlighted(span, shown)
            }),
            None => spans,
        }
    }

    /// `span`, outside a code block, highlighted as `shown`; a picture as it
    /// is. Where the page's colour does not mix, all turned text is reversed,
    /// that on a background of its own too. Reversed, it is in the page's
    /// colour on the text's, whatever colours it had, so that inline code and
    /// `<mark>` can be read there.
    fn highlighted(&self, span: Span, shown: Highlighted) -> Span {
        if span.embed.is_some() {
            return span;
        }
        // Dim text would fade into the background.
        let style = Style {
            dim: false,
            ..span.style.clone()
        };
        let reversed = Style {
            reverse: true,
            fg: None,
            bg: None,
            ..style.clone()
        };
        Span {
            style: self.marked_style(&style, shown, reversed),
            ..span
        }
    }

    /// The style of text in `style` that is highlighted as `shown`, as
    /// [`Under`] chooses the colours: turned text on a background with a
    /// little of the warning colour, and a mark in the whole of it. Without
    /// the colour, and where the background cannot be mixed, it is
    /// `reversed`, which is reverse video, and turned text has a curly
    /// underline too.
    fn marked_style(&self, style: &Style, shown: Highlighted, reversed: Style) -> Style {
        let palette = &self.caps.palette;
        let warning = self.warning_color();
        let under = self.under(style, &reversed);
        if let (Highlighted::Mark, Some(warning)) = (shown, warning) {
            let text = style.fg.map(|text| text.rgb_or_xterm(palette));
            return Style {
                fg: Some(under.mark(warning.rgb_or_xterm(palette), text)),
                bg: Some(warning),
                ..style.clone()
            };
        }
        if shown == Highlighted::Mark {
            return reversed;
        }
        match under.turned(warning.and_then(|color| color.rgb(palette)), style.fg) {
            Turned::On { background, text } => Style {
                fg: text,
                bg: Some(background),
                ..style.clone()
            },
            Turned::Reversed => Style {
                underline: Underline::Curly,
                ..reversed
            },
        }
    }

    /// What text in `style` stands in, in a block with the two colours of
    /// `block`, where it has its own. What the terminal did not tell of its
    /// colours is taken to be black and light grey, or white and black. Where
    /// the block's background is one of those, none is mixed, so that all of
    /// a turned stretch looks alike.
    fn under(&self, style: &Style, block: &Style) -> Under {
        let palette = &self.caps.palette;
        let (ground, text) = match self.dark() {
            true => (Color::Rgb(0, 0, 0), Color::xterm(7)),
            false => (Color::Rgb(0xff, 0xff, 0xff), Color::Rgb(0, 0, 0)),
        };
        let ink = block.fg.or(self.look.foreground).or(self.caps.foreground);
        let ink = ink.unwrap_or(text).rgb_or_xterm(palette);
        let page = match block.bg.or(self.behind) {
            Some(color) => color.rgb(palette),
            None => self.page(),
        };
        let seen = match style.bg {
            _ if style.reverse => ink,
            Some(color) => color.rgb_or_xterm(palette),
            None => page.unwrap_or(ground),
        };
        let own = match style.bg {
            Some(color) => page.and(color.rgb(palette)),
            None => page,
        };
        // Code has a background of its own, or is in no row of a table.
        let striped = block.bg.is_none() && self.table_rows == TableRows::Zebra;
        let stripe = (striped.then(|| self.stripe()).flatten()).map(|(stripe, _)| stripe);
        Under {
            seen,
            own,
            page,
            stripe,
            ink,
        }
    }

    /// The colour of a warning, where there are colours.
    fn warning_color(&self) -> Option<Color> {
        let color = self.look.alerts.color(AlertKind::Warning, self.dark());
        color.filter(|_| self.caps.color)
    }

    /// The lines that go below the code block `code` of `width` cells about
    /// the characters marked in it, in the colour of the highlight.
    pub(super) fn code_notices(&self, code: &str, whole_file: bool, width: usize) -> Vec<Line> {
        let Some(marking) = self.marking else {
            return Vec::new();
        };
        let style = Style::fg(self.warning_color());
        (marking.notices(code, whole_file).iter())
            .flat_map(|notice| self.below_code_message(notice, style.clone(), whole_file, width))
            .collect()
    }
}

#[cfg(test)]
mod tests;
