//! The marks of hidden characters put into styled text: where a text is cut,
//! what becomes of each part, and the settings that decide it.
//!
//! `hidden.rs` finds the characters of a text that turn it or hide in it, and
//! knows no settings. `Marking` applies the two settings to what it finds, and
//! [`Marking::apply`] cuts the styled pieces of a text by it: the spans of the
//! cell layout and the runs of reading mode, which are both a [`Piece`]. The
//! layout gives the colours. It runs after the highlighting, which has to read
//! the text as it was written.
//!
//! The pieces are those of a whole line of code or a whole paragraph, since a
//! control may turn text that is in other pieces than its own, and characters
//! that hide in two pieces are one mark. A picture among the pieces is one
//! character of the text, U+FFFC, and is never cut.

use std::ops::Range;

use crate::typeset::color::{Color, READABLE, VISIBLE};
use crate::typeset::hidden::{self, Base, Kind, Marks, Place, Replaced};
use crate::typeset::inputs::{Bidi, HiddenCharacters};

/// What is drawn in the place of hidden characters.
pub const MARK: &str = "▯";

/// What a picture among the pieces of a text is in the text, which is what
/// parley wants where a picture's box is.
pub const PICTURE: &str = "\u{FFFC}";

/// How much of the warning colour is in the background of turned text.
const TURNED: f32 = 0.3;

/// The background of turned text on `ground`, and `text` as it is readable
/// there; `None` when the two colours cannot be mixed, as palette colours
/// cannot.
pub fn turned_colors(
    warning: Color,
    ground: Color,
    text: Option<Color>,
) -> Option<(Color, Option<Color>)> {
    let background = ground.mix(warning, TURNED)?;
    let text = text.map(|text| text.readable_on(background, READABLE));
    Some((background, text))
}

/// What highlighted text stands in, which its colours are chosen by so that a
/// mark can be read on its own background, and turned text does not look like
/// the text round it.
#[derive(Debug, Clone, Copy)]
pub struct Under {
    /// The background that the text has when it is not highlighted, as near
    /// as it is known.
    pub seen: Color,
    /// That background, where it is known well enough to mix.
    pub own: Option<Color>,
    /// What the text's block stands on, where it is known.
    pub page: Option<Color>,
    /// The stripe that every second row of a table stands on instead, where
    /// there is one: a cell is marked before its row is known, and the
    /// turned text of a table is to look alike on all of them.
    pub stripe: Option<Color>,
    /// The colour of the block's text, as near as it is known.
    pub ink: Color,
}

/// How turned text is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turned {
    /// On `background`, in the colour `text`, or in that of the block's text.
    On {
        background: Color,
        text: Option<Color>,
    },
    /// In reverse video, in the block's two colours, with a curly underline
    /// instead of any other. The line tells it apart from text that is in
    /// reverse video anyway, such as `<mark>` without colours. Where the
    /// curl shows, it also differs from the straight line of a link and of
    /// `<ins>`.
    Reversed,
}

impl Under {
    /// How text in the colour `text` is drawn when it is turned: on its own
    /// background with a little of `warning`, or on the page's where that
    /// does not stand out, as on the yellow of `<mark>`; else reversed.
    pub fn turned(self, warning: Option<Color>, text: Option<Color>) -> Turned {
        let on = |ground: Option<Color>, text| {
            let (background, text) = turned_colors(warning?, ground?, text)?;
            let others = [Some(self.seen), self.page, self.stripe];
            let stands_out = |other| background.stands_out_from(other);
            (others.into_iter().flatten())
                .all(stands_out)
                .then_some(Turned::On { background, text })
        };
        (on(self.own, text).or_else(|| on(self.page, None))).unwrap_or(Turned::Reversed)
    }

    /// The colour of a mark on `warning`, in text of the colour `text`: that
    /// of the background it stands on, or the first other colour there that
    /// can be read.
    pub fn mark(self, warning: Color, text: Option<Color>) -> Color {
        let ground = self.own.or(self.page).unwrap_or(self.seen);
        ([Some(ground), self.page, text, Some(self.ink)]
            .into_iter()
            .flatten())
        .find(|color| color.contrast(warning).is_some_and(|has| has >= VISIBLE))
        .unwrap_or_else(|| ground.readable_on(warning, READABLE))
    }
}

/// How a layout shows the characters that turn or hide text. A layout has none
/// when it writes every one as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Marking {
    hidden_characters: HiddenCharacters,
    bidi: Bidi,
}

/// How a piece of a text is highlighted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Highlighted {
    /// Text that a direction control turns.
    Turned,
    /// The mark in the place of hidden characters.
    Mark,
}

/// A piece of styled text, which knows what of the document it shows.
pub trait Piece: Sized {
    /// Its text; [`PICTURE`] when it is a picture.
    fn text(&self) -> &str;
    /// Whether it is inline code or a key, when it is running text.
    fn is_inline_code(&self) -> bool;
    /// What the document has before its first character, where the pieces
    /// before it may show something else.
    fn before(&self) -> Option<Base>;
    /// The pieces it is made of before it is cut for the marks, so that a cut
    /// moves no line break.
    fn before_cuts(self) -> Vec<Self> {
        vec![self]
    }
    /// The bytes `bytes` of its text, in its style. Never asked of a picture.
    fn part(&self, bytes: Range<usize>) -> Self;
    /// Adds the text of `next`, in the style of this one.
    fn append(&mut self, next: Self);
    /// [`MARK`] in its style, which shows the whole of what the piece shows of
    /// the document.
    fn into_mark(self) -> Self;
}

/// What becomes of a part of a text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Becomes {
    Written,
    Mark,
    /// Left out of what is drawn.
    Nothing,
}

/// A part of a text, all of which is shown one way.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Cut {
    bytes: Range<usize>,
    becomes: Becomes,
    turned: bool,
}

impl Marking {
    /// How the characters show with the two settings; `None` when they are
    /// all written as they are, without a highlight.
    pub fn new(hidden_characters: HiddenCharacters, bidi: Bidi) -> Option<Self> {
        let as_written = (hidden_characters, bidi) == (HiddenCharacters::Keep, Bidi::On);
        (!as_written).then_some(Self {
            hidden_characters,
            bidi,
        })
    }

    /// `pieces`, which are all of the text of a paragraph or of a line of
    /// code, with its hidden characters shown as the settings say, and
    /// `style` giving the turned text and the marks their colours. `place` and
    /// `starts_file` are as [`hidden::marks`] takes them, `place` for the text
    /// of the pieces put together ([`text_of`]).
    pub fn apply<P: Piece>(
        self,
        pieces: Vec<P>,
        place: Place<'_>,
        starts_file: bool,
        style: impl Fn(P, Highlighted) -> P,
    ) -> Vec<P> {
        // No such character is ASCII, and most text is.
        if pieces.iter().all(|piece| piece.text().is_ascii()) {
            return pieces;
        }
        let cuts = self.cuts(&text_of(&pieces), place, starts_file);
        if cuts.is_empty() {
            return pieces;
        }
        let mut out = Vec::with_capacity(pieces.len() + cuts.len());
        let mut left = pieces.into_iter().flat_map(Piece::before_cuts);
        // The piece that the cuts have reached, and where it starts.
        let (mut piece, mut start) = (left.next(), 0);
        for cut in cuts {
            let mut mark: Option<P> = None;
            while let Some(now) = &piece {
                let end = start + now.text().len();
                let bytes = cut.bytes.start.max(start)..cut.bytes.end.min(end);
                if !bytes.is_empty() {
                    let whole = bytes == (start..end);
                    let part = match whole {
                        true => piece.take(),
                        false => Some(now.part(bytes.start - start..bytes.end - start)),
                    };
                    match (cut.becomes, part, &mut mark) {
                        (Becomes::Written, Some(part), _) => out.push(match cut.turned {
                            true => style(part, Highlighted::Turned),
                            false => part,
                        }),
                        (Becomes::Mark, Some(part), Some(mark)) => mark.append(part),
                        (Becomes::Mark, part, None) => mark = part,
                        _ => {}
                    }
                }
                if end > cut.bytes.end {
                    break;
                }
                (piece, start) = (left.next(), end);
            }
            out.extend(mark.map(|mark| style(mark.into_mark(), Highlighted::Mark)));
        }
        out
    }

    /// `pieces`, which are all of the running text of a paragraph, a heading
    /// or the like, with its hidden characters shown as [`Marking::apply`]
    /// has it.
    pub fn apply_to_text<P: Piece>(
        self,
        pieces: Vec<P>,
        style: impl Fn(P, Highlighted) -> P,
    ) -> Vec<P> {
        let (mut code, mut before) = (Vec::new(), Vec::new());
        let mut start = 0;
        for piece in &pieces {
            let end = start + piece.text().len();
            if piece.is_inline_code() {
                code.push(start..end);
            }
            before.extend(piece.before().map(|before| (start, before)));
            start = end;
        }
        // A byte order mark that starts the file is in no inline code.
        let place = Place::Text {
            code: &code,
            before: &before,
        };
        self.apply(pieces, place, false, style)
    }

    /// Whether `text`, all of a paragraph or of a line of code, is shown in
    /// another way than it is written.
    pub fn changes(self, text: &str, place: Place<'_>, starts_file: bool) -> bool {
        !text.is_ascii() && !self.cuts(text, place, starts_file).is_empty()
    }

    /// Whether `text`, all of a paragraph or of a cell of a table and with no
    /// inline code in it, is shown in another way than it is written.
    pub fn changes_text(self, text: &str) -> bool {
        self.changes(text, Place::TEXT, false)
    }

    /// Whether `line`, a line of code, is shown in another way than it is
    /// written.
    pub fn changes_code(self, line: &str, starts_file: bool) -> bool {
        self.changes(line, Place::Code, starts_file)
    }

    /// The text that [`Marking::apply`] makes of `line`, a line of code.
    pub fn code_text(self, line: &str, starts_file: bool) -> String {
        let cuts = self.cuts(line, Place::Code, starts_file);
        if cuts.is_empty() {
            return line.to_owned();
        }
        (cuts.into_iter())
            .map(|cut| match cut.becomes {
                Becomes::Written => &line[cut.bytes],
                Becomes::Mark => MARK,
                Becomes::Nothing => "",
            })
            .collect()
    }

    /// The lines that go below `code`, a whole code block, about the
    /// characters marked in it: at most one of each kind, and none when the
    /// characters are kept. With `bidi = "off"` the direction controls are
    /// marked like hidden characters, so they count as those.
    pub fn notices(self, code: &str, whole_file: bool) -> Vec<String> {
        if self.hidden_characters == HiddenCharacters::Keep || code.is_ascii() {
            return Vec::new();
        }
        let turns = self.bidi == Bidi::On;
        let lines = (code.lines().enumerate()).map(|(index, line)| {
            let marks = hidden::marks(line, Place::Code, starts_file(whole_file, 0, index));
            (
                index + 1,
                if turns {
                    marks
                } else {
                    hidden_direction(line, marks)
                },
            )
        });
        hidden::notices(lines)
    }

    /// The parts that `text` is cut in, in order and all of it; none when
    /// it is shown as it is written.
    fn cuts(self, text: &str, place: Place<'_>, starts_file: bool) -> Vec<Cut> {
        let Marks {
            turned, replaced, ..
        } = hidden::marks(text, place, starts_file);
        let marked = self.hidden_characters == HiddenCharacters::Mark;
        let turns = self.bidi == Bidi::On;
        let turned = if marked && turns { turned } else { Vec::new() };
        let replaced: Vec<(Range<usize>, Becomes)> = (replaced.into_iter())
            .filter_map(|replaced| {
                let becomes = match replaced.kind {
                    Kind::Hidden if marked => Becomes::Mark,
                    Kind::Direction if marked && !turns => Becomes::Mark,
                    Kind::Direction if !turns => Becomes::Nothing,
                    _ => return None,
                };
                Some((replaced.range, becomes))
            })
            .collect();
        if turned.is_empty() && replaced.is_empty() {
            return Vec::new();
        }
        let mut edges = vec![0, text.len()];
        edges.extend(turned.iter().flat_map(|range| [range.start, range.end]));
        edges.extend(
            replaced
                .iter()
                .flat_map(|(range, _)| [range.start, range.end]),
        );
        edges.sort_unstable();
        edges.dedup();
        let (mut turned, mut replaced) = (turned.iter().peekable(), replaced.iter().peekable());
        (edges.windows(2))
            .map(|edge| {
                let bytes = edge[0]..edge[1];
                while turned.next_if(|range| range.end <= bytes.start).is_some() {}
                while (replaced.next_if(|(range, _)| range.end <= bytes.start)).is_some() {}
                Cut {
                    turned: (turned.peek()).is_some_and(|range| range.start <= bytes.start),
                    becomes: (replaced.peek())
                        .filter(|(range, _)| range.start <= bytes.start)
                        .map_or(Becomes::Written, |(_, becomes)| *becomes),
                    bytes,
                }
            })
            .collect()
    }
}

/// Whether line `line` of the part of a code block that starts `offset` bytes
/// into it is the first line of a file, which a byte order mark may start:
/// `whole_file` says that the block is a file's whole text.
pub fn starts_file(whole_file: bool, offset: usize, line: usize) -> bool {
    whole_file && offset == 0 && line == 0
}

/// The marks of `line` with its direction controls counted as hidden
/// characters: with `bidi = "off"` they are shown as a mark and do not reorder
/// the text, so a notice names them as hidden characters and not as a reorder.
fn hidden_direction(line: &str, marks: Marks) -> Marks {
    let mut hidden_characters = marks.hidden_characters;
    let mut replaced = Vec::with_capacity(marks.replaced.len());
    for Replaced { range, kind } in marks.replaced {
        match kind {
            Kind::Direction => hidden_characters += line[range].chars().count(),
            Kind::Hidden => replaced.push(Replaced { range, kind }),
        }
    }
    Marks {
        turned: Vec::new(),
        replaced,
        hidden_characters,
    }
}

/// The text of `pieces` put together, as [`Marking::apply`] reads it.
pub fn text_of<P: Piece>(pieces: &[P]) -> String {
    pieces.iter().map(Piece::text).collect()
}

/// Turned text, `x`, among text that is in reverse video without colours, as
/// it is itself.
#[cfg(test)]
pub(in crate::typeset) const BESIDE_REVERSED: [&str; 4] = [
    "<mark>a [\u{202E}x\u{202C}](u) d</mark>\n",
    "<mark>a <ins>\u{202E}x\u{202C}</ins> d</mark>\n",
    "<mark>a </mark>\u{202E}x\u{202C}<mark> d</mark>\n",
    "<mark><ins>a \u{202E}x\u{202C} d</ins></mark>\n",
];

#[cfg(test)]
pub(in crate::typeset) mod paths;

#[cfg(test)]
mod tests;
