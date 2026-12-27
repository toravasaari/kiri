//! The marks of hidden characters in reading mode: their colours, and the
//! runs that they cut.
//!
//! What is marked, and where the runs are cut for it, is in
//! `typeset/marking.rs`, which the cell layout shares.

use std::ops::Range;

use crate::typeset::color::{Color, READABLE, Underline};
use crate::typeset::hidden::{Base, Place};
use crate::typeset::marking::{Highlighted, MARK, Marking, PICTURE, Piece, Turned, Under};
use crate::typeset::reading::inlines::push_run;
use crate::typeset::reading::page::Look;
use crate::typeset::reading::text::{Brush, Run};

/// How a page shows hidden characters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MarkedLook {
    /// What is marked; `None` when all is written as it is.
    pub marking: Option<Marking>,
    /// The colour of the marks and of the message below a code block, which
    /// the background of turned text has a little of. `None` reverses them.
    pub warning: Option<Brush>,
    /// The tint of the alert that the text is in, if it has one: what the
    /// text stands on instead of the page.
    pub behind: Option<Brush>,
}

/// What marked text stands on: the colour behind it, and the colour of its
/// text where a run has none of its own.
#[derive(Debug, Clone, Copy)]
pub(super) struct Ground {
    pub(super) color: Brush,
    pub(super) text: Brush,
    /// The stripe that it may stand on instead, in a table.
    pub(super) stripe: Option<Brush>,
}

impl Piece for Run {
    fn text(&self) -> &str {
        match self.picture {
            Some(_) => PICTURE,
            None => &self.text,
        }
    }

    fn is_inline_code(&self) -> bool {
        self.code
    }

    fn before(&self) -> Option<Base> {
        self.before
    }

    fn part(&self, bytes: Range<usize>) -> Self {
        Run {
            text: self.text[bytes.clone()].to_owned(),
            before: self.before.filter(|_| bytes.start == 0),
            from: self.from.part(bytes),
            ..self.clone()
        }
    }

    fn append(&mut self, next: Self) {
        self.join(next);
    }

    fn into_mark(self) -> Self {
        Run {
            text: MARK.to_owned(),
            from: self.from.as_whole(MARK.len()),
            ..self
        }
    }
}

impl Look {
    /// What text stands on that has no box of its own.
    pub(super) fn behind(&self) -> Brush {
        self.hidden.behind.unwrap_or(self.page)
    }

    /// `runs`, which are all of the running text of a paragraph, a heading or
    /// the like in the colour `text`, with its hidden characters marked.
    pub(super) fn marked_text(&self, runs: Vec<Run>, text: Brush) -> Vec<Run> {
        let hidden = self.hidden;
        let ground = Ground {
            color: self.behind(),
            text,
            stripe: self.stripe,
        };
        let Some(marking) = hidden.marking else {
            return runs;
        };
        let apart = runs.iter().any(|run| run.before.is_some());
        let runs = marking.apply_to_text(runs, |mut run, shown| {
            // A picture is drawn as it is.
            if run.picture.is_some() {
                return run;
            }
            // The chip of inline code is a background as `<mark>` has one.
            let chip = self.chip.filter(|_| run.code);
            run.background = run.background.or(chip);
            hidden.colored(run, shown, ground)
        });
        if !apart {
            return runs;
        }
        // What is before a run matters no more: it is one with the text it
        // follows again, as a character and its selector have to be.
        let mut out = Vec::with_capacity(runs.len());
        for run in runs {
            push_run(
                &mut out,
                Run {
                    before: None,
                    ..run
                },
            );
        }
        out
    }

    /// `run`, which is source in the colour `text` that is shown outside a
    /// code block, such as raw HTML, with its hidden characters marked as in
    /// code.
    pub(super) fn marked_source(&self, run: Run, text: Brush) -> Vec<Run> {
        let ground = Ground {
            color: self.behind(),
            text,
            stripe: None,
        };
        (self.hidden).code(vec![run], ground, false)
    }
}

impl MarkedLook {
    /// `runs`, which are code on `ground`, a line of it or several, with its hidden
    /// characters marked. `starts_file` says that they start a
    /// file.
    pub(super) fn code(self, runs: Vec<Run>, ground: Ground, starts_file: bool) -> Vec<Run> {
        let Some(marking) = self.marking else {
            return runs;
        };
        marking.apply(runs, Place::Code, starts_file, |run, shown| {
            self.colored(run, shown, ground)
        })
    }

    /// `run`, highlighted as `shown`, on its own background or else on
    /// `ground`, as [`Under`] chooses the colours: turned text on a
    /// background with a little of the warning colour, and a mark in the
    /// whole of it. Without the colour the run is reversed, in the colour of
    /// `ground` on a box in the colour of its text, whatever colours it had,
    /// and turned text has a curly underline.
    fn colored(self, run: Run, shown: Highlighted, ground: Ground) -> Run {
        let behind = color(run.background.unwrap_or(ground.color));
        let under = Under {
            seen: behind,
            own: Some(behind),
            page: Some(color(ground.color)),
            stripe: ground.stripe.map(color),
            ink: color(ground.text),
        };
        let text = color(run.color.unwrap_or(ground.text));
        let warning = self.warning.map(color);
        let mut underline = run.underline;
        let (text, background) = match (shown, warning) {
            (Highlighted::Mark, None) => (color(ground.color), under.ink),
            (Highlighted::Mark, Some(warning)) => (under.mark(warning, Some(text)), warning),
            (Highlighted::Turned, _) => match under.turned(warning, Some(text)) {
                Turned::On { background, text } => {
                    let text = text.unwrap_or(under.ink.readable_on(background, READABLE));
                    (text, background)
                }
                Turned::Reversed => {
                    underline = Underline::Curly;
                    (color(ground.color), under.ink)
                }
            },
        };
        Run {
            color: brush(text),
            background: brush(background),
            underline,
            ..run
        }
    }
}

fn color([red, green, blue]: Brush) -> Color {
    Color::Rgb(red, green, blue)
}

/// `color` as a brush; every colour of a page is RGB.
fn brush(color: Color) -> Option<Brush> {
    match color {
        Color::Rgb(red, green, blue) => Some([red, green, blue]),
        Color::Palette(_) => None,
    }
}

#[cfg(test)]
mod tests;
