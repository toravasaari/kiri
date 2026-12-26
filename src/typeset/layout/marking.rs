//! The marks of hidden characters in the cell layout: their colours, and the
//! message below a code block that has some.
//!
//! What is marked, and where the spans are cut for it, is in
//! `typeset/marking.rs`, which reading mode shares.

use std::ops::Range;

use crate::typeset::color::Color;
use crate::typeset::hidden::Place;
use crate::typeset::layout::{Layout, highlight};
use crate::typeset::marking::{Highlighted, MARK, PICTURE, Piece, turned_colors};
use crate::typeset::model::AlertKind;
use crate::typeset::style::{Line, Span, Style};

impl Piece for Span {
    fn text(&self) -> &str {
        match self.embed {
            Some(_) => PICTURE,
            None => &self.text,
        }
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
        marking.apply(spans, Place::Code, starts_file, |span, shown| Span {
            style: self.marked_style(&span.style, shown, text),
            ..span
        })
    }

    /// The style of text in `style` that is highlighted as `shown`: turned
    /// text on a background with a little of the warning colour, and a mark in
    /// the whole of it. Without the colour, and where the background cannot be
    /// mixed, it is reverse video, whose box is in the colour `text`.
    fn marked_style(&self, style: &Style, shown: Highlighted, text: Option<Color>) -> Style {
        let warning = self.warning_color();
        let ground = match style.bg {
            Some(color) => color.rgb(&self.caps.palette),
            None => self.page(),
        };
        let reversed = Style {
            reverse: true,
            fg: text,
            ..style.clone()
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
