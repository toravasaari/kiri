//! The inline layout of reading mode: the runs of styled text that a
//! paragraph's inlines make, with the pictures that stand in them.
//!
//! This is reading mode's side of the inline contract; the cell engine's is
//! `layout/inlines.rs`.
//!
//! It says for each run what of the block's text it shows.

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use crate::typeset::color::Underline;
use crate::typeset::hidden::Base;
use crate::typeset::model::Inline;
use crate::typeset::reading::page::{Look, Picture, Pictures};
use crate::typeset::reading::text::{Brush, InlinePicture, Run, Script};
use crate::typeset::style::{Origin, Origins};
use crate::typeset::text::{Cursor, inline_len, is_stand_in};

/// The number of a text of a block and a range of bytes in it.
type Doc = Option<(u32, Range<u32>)>;

/// Where the pictures in the text come from, and how wide a line they are
/// in.
#[derive(Clone, Copy)]
pub(super) struct Ink<'a> {
    pub(super) pictures: &'a dyn Pictures,
    pub(super) room: f32,
    /// Where the inlines are in the text of their block.
    pub(super) cursor: &'a Cell<Cursor>,
}

impl Ink<'_> {
    /// Takes the next `len` bytes of the text being laid out: its number and
    /// the bytes, or none when what is laid out has no text.
    fn took(&self, len: usize) -> Doc {
        let mut cursor = self.cursor.get();
        let bytes = cursor.take(len);
        self.cursor.set(cursor);
        cursor.text().map(|text| (text, bytes))
    }

    /// Adds `text`, which the document has next, in `style`.
    fn push(&self, runs: &mut Vec<Run>, text: &str, style: &Run, look: &Look) {
        let before = self.read(text).filter(|_| look.hidden.marking.is_some());
        let style = Run {
            before,
            ..style.clone()
        };
        push_from(runs, text, &style, self.took(text.len()));
    }

    /// Moves on over `text`, which the document has next, and gives what the
    /// document has before it where its marks depend on that.
    fn read(&self, text: &str) -> Option<Base> {
        let mut cursor = self.cursor.get();
        let before = cursor.read(text);
        self.cursor.set(cursor);
        before
    }

    /// Says that a selector here follows nothing, as [`Cursor::read_nothing`]
    /// has it.
    fn read_nothing(&self) {
        let mut cursor = self.cursor.get();
        cursor.read_nothing();
        self.cursor.set(cursor);
    }
}

/// `content` as runs of styled text, as `look` colours links and code, with
/// the pictures in it as `ink` gives them.
pub(super) fn runs(content: &[Inline], look: &Look, ink: Ink) -> Vec<Run> {
    let mut runs = Vec::new();
    runs_into(&mut runs, content, look, ink);
    runs
}

/// [`runs`] of `content`, which is all of a paragraph or the like in the
/// colour `color`, with its hidden characters marked.
pub(super) fn marked_runs(content: &[Inline], look: &Look, ink: Ink, color: Brush) -> Vec<Run> {
    look.marked_text(runs(content, look, ink), color)
}

/// [`runs`] of `content`, all of a text, added to `runs`, to its last run when
/// it has the style.
pub(super) fn runs_into(runs: &mut Vec<Run>, content: &[Inline], look: &Look, ink: Ink) {
    ink.read_nothing();
    collect(content, &Run::default(), (look, ink), runs);
}

#[expect(clippy::too_many_lines)]
fn collect(content: &[Inline], style: &Run, (look, ink): (&Look, Ink), runs: &mut Vec<Run>) {
    let mut last = None;
    for inline in content {
        // An image's alt text is a text of its own, before it and after it.
        let apart = is_stand_in(last, inline);
        last = Some(inline);
        if apart {
            ink.read_nothing();
        }
        match inline {
            Inline::Text(text) => {
                ink.push(runs, text, style, look);
            }
            // A tag that has no effect is shown dim, in the colour of a
            // quote's text, as the cell layout mutes it.
            Inline::Html(tag) => ink.push(
                runs,
                tag,
                &Run {
                    color: Some(look.quote),
                    ..style.clone()
                },
                look,
            ),
            Inline::Code(code) => ink.push(
                runs,
                code,
                &Run {
                    code: true,
                    color: Some(look.code),
                    ..style.clone()
                },
                look,
            ),
            Inline::SoftBreak => ink.push(runs, " ", style, look),
            Inline::LineBreak => ink.push(runs, "\n", style, look),
            Inline::Anchor(_) => {}
            Inline::Emphasis(inner) => {
                collect(
                    inner,
                    &Run {
                        italic: true,
                        ..style.clone()
                    },
                    (look, ink),
                    runs,
                );
            }
            Inline::Strong(inner) => {
                collect(
                    inner,
                    &Run {
                        bold: true,
                        ..style.clone()
                    },
                    (look, ink),
                    runs,
                );
            }
            Inline::Underline(inner) => {
                collect(
                    inner,
                    &Run {
                        underline: Underline::Single,
                        ..style.clone()
                    },
                    (look, ink),
                    runs,
                );
            }
            Inline::Strikethrough(inner) => {
                collect(
                    inner,
                    &Run {
                        strike: true,
                        ..style.clone()
                    },
                    (look, ink),
                    runs,
                );
            }
            Inline::Kbd(inner) => {
                let key = Run {
                    code: true,
                    color: Some(look.code),
                    ..style.clone()
                };
                collect(inner, &key, (look, ink), runs);
            }
            Inline::Link { url, content, .. } => {
                let link = Run {
                    color: Some(look.link),
                    link: Some(Rc::from(url.as_str())),
                    ..style.clone()
                };
                collect(content, &link, (look, ink), runs);
            }
            Inline::Image(image) => {
                // A picture that is there stands in the line; otherwise
                // its alt text does.
                match ink.pictures.image(image, (ink.room, f32::MAX)) {
                    Picture::Ready { pixels, id, .. } => {
                        let picture = InlinePicture {
                            pixels,
                            id,
                            depth: 0.0,
                        };
                        let doc = ink.took(inline_len(inline));
                        runs.push(stands_in(Run::picture(picture, style.link.clone()), doc));
                    }
                    _ => collect(&image.alt, style, (look, ink), runs),
                }
            }
            Inline::Mark(inner) => {
                let mark = Run {
                    color: look.marked.foreground.or(style.color),
                    background: look.marked.background.or(style.background),
                    ..style.clone()
                };
                if look.marked.reversed {
                    // Reversed, the mark is a box in the text's colour, so
                    // what is inside it, a link or code too, takes the page's.
                    let mut inside = Vec::new();
                    collect(inner, &mark, (look, ink), &mut inside);
                    for run in inside {
                        push_run(
                            runs,
                            Run {
                                color: mark.color,
                                ..run
                            },
                        );
                    }
                } else {
                    collect(inner, &mark, (look, ink), runs);
                }
            }
            Inline::Subscript(inner) | Inline::Superscript(inner) => {
                let spacing = &look.spacing;
                let drop = match inline {
                    Inline::Subscript(_) => spacing.sub_drop,
                    _ => -spacing.sup_raise,
                };
                let script = Run {
                    script: Some(Script {
                        size: spacing.script_size,
                        drop,
                    }),
                    ..style.clone()
                };
                collect(inner, &script, (look, ink), runs);
            }
            Inline::Formula { source, written } => {
                // The picture of the formula stands in the line, as an
                // image does; without it the source does, as written.
                let code = format!("{source}\n");
                let doc = ink.took(source.len());
                match ink.pictures.formula(&code, (ink.room, f32::MAX)) {
                    Picture::Ready {
                        pixels, id, depth, ..
                    } => {
                        let picture = InlinePicture { pixels, id, depth };
                        runs.push(stands_in(Run::picture(picture, style.link.clone()), doc));
                    }
                    _ => {
                        // As written, it shows all of the source, whatever
                        // it is cut into.
                        let before = ink.cursor.replace(Cursor::off());
                        let mut written_runs = Vec::new();
                        collect(written, style, (look, ink), &mut written_runs);
                        ink.cursor.set(before);
                        for run in written_runs {
                            push_run(runs, whole(run, &doc));
                        }
                    }
                }
            }
        }
        if apart {
            ink.read_nothing();
        }
    }
}

/// Adds `text` in `style` to `runs`, to the last run when it has that
/// style. It shows nothing of the document.
pub(super) fn push(runs: &mut Vec<Run>, text: &str, style: &Run) {
    push_from(runs, text, style, None);
}

/// Adds `text` in `style`, which shows what `from` says of the document.
pub(super) fn push_with(runs: &mut Vec<Run>, text: &str, style: &Run, from: Origins) {
    if !text.is_empty() {
        let run = Run {
            text: text.to_owned(),
            from,
            ..style.clone()
        };
        push_run(runs, run);
    }
}

/// Adds `text`, which is the bytes `doc` of the document, in `style`.
fn push_from(runs: &mut Vec<Run>, text: &str, style: &Run, doc: Doc) {
    if text.is_empty() {
        return;
    }
    let from = match doc {
        Some((number, bytes)) => {
            let origin = Origin {
                shown: 0..text.len() as u32,
                ..Origin::exact(number, bytes)
            };
            Origins::from_origins([origin])
        }
        None => Origins::default(),
    };
    push_run(
        runs,
        Run {
            text: text.to_owned(),
            from,
            ..style.clone()
        },
    );
}

/// Adds `run` to `runs`, to the last run when it has its style and `run` does
/// not have to tell what is before it.
pub(super) fn push_run(runs: &mut Vec<Run>, run: Run) {
    match runs.last_mut() {
        Some(last)
            if last.picture.is_none()
                && run.picture.is_none()
                && run.before.is_none()
                && same_style(last, &run) =>
        {
            last.join(run);
        }
        _ => runs.push(run),
    }
}

/// `run`, a picture, as standing in the place of the bytes `doc` of the
/// document.
fn stands_in(run: Run, doc: Doc) -> Run {
    match doc {
        Some((number, bytes)) => Run {
            from: Origins::from_origins([Origin::picture(number, bytes)]),
            ..run
        },
        None => run,
    }
}

/// `run`, text of a form that is not the document's, as showing all of the
/// bytes `doc`.
fn whole(run: Run, doc: &Doc) -> Run {
    match doc {
        Some((number, bytes)) if run.picture.is_none() && !run.text.is_empty() => Run {
            from: Origins::from_origins([Origin {
                shown: 0..run.text.len() as u32,
                ..Origin::whole(*number, bytes.clone())
            }]),
            ..run
        },
        _ => run,
    }
}

fn same_style(a: &Run, b: &Run) -> bool {
    (
        a.bold,
        a.italic,
        a.code,
        a.strike,
        a.underline,
        a.color,
        &a.link,
    ) == (
        b.bold,
        b.italic,
        b.code,
        b.strike,
        b.underline,
        b.color,
        &b.link,
    ) && (a.background, a.script) == (b.background, b.script)
}

#[cfg(test)]
mod tests;
