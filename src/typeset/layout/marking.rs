//! The marks of hidden characters in the cell layout: their colours in code
//! and in running text, and the message below a code block that has some.
//!
//! What is marked, and where the spans are cut for it, is in
//! `typeset/marking.rs`, which reading mode shares.

use std::ops::Range;

use crate::typeset::color::Color;
use crate::typeset::hidden::Place;
use crate::typeset::layout::{Layout, highlight};
use crate::typeset::marking::{Highlighted, MARK, PICTURE, Piece, turned_colors};
use crate::typeset::model::AlertKind;
use crate::typeset::style::{Line, Spaces, Span, Style};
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
        match self.marking {
            Some(marking) => {
                marking.apply_to_text(spans, |span, shown| self.highlighted(span, shown))
            }
            None => spans,
        }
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
        let mixes = self.behind.or(self.page()).is_some();
        let style = match shown {
            Highlighted::Turned if !mixes => reversed,
            _ => self.marked_style(&style, shown, reversed),
        };
        Span { style, ..span }
    }

    /// The style of text in `style` that is highlighted as `shown`: turned
    /// text on a background with a little of the warning colour, and a mark in
    /// the whole of it. Without the colour, and where the background cannot be
    /// mixed, it is `reversed`, which is reverse video.
    fn marked_style(&self, style: &Style, shown: Highlighted, reversed: Style) -> Style {
        let warning = self.warning_color();
        let ground = match style.bg.or(self.behind) {
            Some(color) => color.rgb(&self.caps.palette),
            None => self.page(),
        };
        match (shown, warning) {
            (_, None) => reversed,
            (Highlighted::Mark, Some(warning)) => Style {
                fg: ground,
                bg: Some(warning),
                ..style.clone()
            },
            (Highlighted::Turned, Some(warning)) => (warning.rgb(&self.caps.palette))
                .and_then(|warning| turned_colors(warning, ground?, style.fg))
                .map_or(reversed, |(bg, fg)| Style {
                    fg,
                    bg: Some(bg),
                    ..style.clone()
                }),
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
