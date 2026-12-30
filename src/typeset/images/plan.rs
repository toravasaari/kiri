//! The plan of which images a document wants: its lone images, the code blocks
//! a renderer draws, and, when asked for, headings and images in text.
//!
//! The plan is made by `plan`, which gives a `Wanted`. The helpers are
//! `collect_blocks`, `inline_images`, `shown_urls` and `keys`.

use std::borrow::Cow;
use std::collections::HashSet;

use crate::typeset::diagrams::renderer::{NoRenderer, Renderer};
use crate::typeset::diagrams::request::INLINE_FORMULA;
use crate::typeset::images::decode::Source;
use crate::typeset::images::error::ImageError;
use crate::typeset::images::heading::{HeadingLook, HeadingWord, has_marks, heading_words};
use crate::typeset::images::key::ImageKey;
use crate::typeset::images::options::{Looks, Part};
use crate::typeset::images::store::Images;
use crate::typeset::model::{Block, DefinitionList, Document, Inline, List, PdfPage, SourceMap};

/// The outcome of loading an image.
pub(crate) type Outcome = Result<Source, ImageError>;

/// The images `parts` want, each once with the number of its part, in
/// the order of the documents, and beside each what `kept` holds of it,
/// taken out of `kept`; `None` for one to load. A diagram that failed is
/// to be drawn again, as what made it fail, such as a time limit or a
/// missing program, may have passed. The headings are wanted as images,
/// drawn as `looks` says, only when it has a look for them; the keys carry
/// what `looks` fingerprints.
pub(crate) fn plan<'p>(
    parts: &[Part<'p>],
    renderer: &dyn Renderer,
    looks: &Looks,
    mut kept: Option<&mut Images>,
) -> (Vec<(usize, Wanted<'p>)>, Vec<Option<Outcome>>) {
    let headings = looks.headings.as_ref();
    let mut wanted = Vec::new();
    for (index, part) in parts.iter().enumerate() {
        let blocks = wanted_by(part, renderer, headings, part.inline_images);
        wanted.extend(blocks.into_iter().map(|image| (index, image)));
    }
    let key = |&(index, ref image): &(usize, Wanted)| image.key_in(looks, parts[index].number);
    let mut keys = HashSet::new();
    wanted.retain(|image| keys.insert(key(image)));
    let have = (wanted.iter())
        .map(|image| {
            let kept = kept.as_deref_mut()?.remove(&key(image))?;
            let failed = kept.is_err() && matches!(image.1, Wanted::Diagram { .. });
            (!failed).then_some(kept)
        })
        .collect();
    (wanted, have)
}

/// The images `part` wants, with its images in text counted as wanted when
/// `inline`, and its headings as `headings` says.
fn wanted_by<'p>(
    part: &Part<'p>,
    renderer: &dyn Renderer,
    headings: Option<&HeadingLook>,
    inline: bool,
) -> Vec<Wanted<'p>> {
    let mut wanted = Vec::new();
    let places = (&part.document.places, &mut Vec::new());
    collect_blocks(
        &part.document.blocks,
        places,
        renderer,
        (headings, inline),
        &mut wanted,
    );
    wanted
}

/// The keys of the images `parts` want, as `plan` finds them, each once, in
/// the order of the documents.
pub(crate) fn keys(parts: &[Part<'_>], renderer: &dyn Renderer, looks: &Looks) -> Vec<ImageKey> {
    let (wanted, _) = plan(parts, renderer, looks, None);
    (wanted.iter())
        .map(|(index, image)| image.key_in(looks, parts[*index].number))
        .collect()
}

/// The keys among those `parts` want that are shown in the middle of text
/// somewhere in their documents, even when the same key is also an image
/// block of its own (a URL can be both): such a picture is drawn into its
/// line from its pixels and its opaque rows, so a picture that is let go
/// of would fall back to its alt text, and it is never to be evicted. Only a
/// part that wants images in text has any.
pub(crate) fn inline_keys(
    parts: &[Part<'_>],
    renderer: &dyn Renderer,
    looks: &Looks,
) -> HashSet<ImageKey> {
    let mut found = HashSet::new();
    for part in parts.iter().filter(|part| part.inline_images) {
        let headings = looks.headings.as_ref();
        let walk = |inline: bool| {
            let mut counts: std::collections::HashMap<ImageKey, usize> = Default::default();
            for image in wanted_by(part, renderer, headings, inline) {
                let key = image.key_in(looks, part.number);
                *counts.entry(key).or_default() += 1;
            }
            counts
        };
        // What is wanted with the images in text, but not as often without
        // them, is wanted in text.
        let without = walk(false);
        for (key, count) in walk(true) {
            if count > without.get(&key).copied().unwrap_or(0) {
                found.insert(key);
            }
        }
    }
    found
}

/// The URLs of the images `document` shows as image blocks and those in
/// the middle of text, whichever of them the layout in use draws.
pub(crate) fn shown_urls(document: &Document) -> Vec<&str> {
    let mut wanted = Vec::new();
    collect_blocks(
        &document.blocks,
        (&document.places, &mut Vec::new()),
        &NoRenderer,
        (None, true),
        &mut wanted,
    );
    (wanted.into_iter())
        .filter_map(|image| match image {
            Wanted::Url(url) => Some(url),
            Wanted::Diagram { .. } | Wanted::Heading { .. } | Wanted::File(_) | Wanted::Page(_) => {
                None
            }
        })
        .collect()
}

/// An image a document shows as a block.
pub(crate) enum Wanted<'a> {
    Url(&'a str),
    /// An image file named on the command line, by the path it is read
    /// from, as it is written: not a URL.
    File(&'a str),
    /// A code block drawn as a diagram, and the line it starts on.
    Diagram {
        language: &'a str,
        source: Cow<'a, str>,
        /// Where it starts; 0 for a formula in the middle of text, which a
        /// line does not name.
        line: usize,
    },
    /// A heading drawn as an image: its level, its words and the size of
    /// the cells it is drawn for.
    Heading {
        level: u8,
        words: Vec<HeadingWord>,
        cell: (u16, u16),
    },
    /// A page of a PDF, drawn by the document's worker.
    Page(PdfPage),
}

impl Wanted<'_> {
    /// [`Self::key`], of the image in the document numbered `number`.
    pub(crate) fn key_in(&self, looks: &Looks, number: usize) -> ImageKey {
        self.key(looks).in_document(number)
    }

    pub(crate) fn key(&self, looks: &Looks) -> ImageKey {
        match *self {
            Wanted::Url(name) | Wanted::File(name) => ImageKey::from(name),
            Wanted::Heading {
                level,
                ref words,
                cell,
            } => ImageKey::heading_of(level, words.clone(), cell)
                .with_look(looks.heading_loading(level)),
            Wanted::Diagram {
                language,
                ref source,
                ..
            } => ImageKey::rendered(language, source).with_look(looks.diagram_look_loading()),
            Wanted::Page(ref page) => ImageKey::page(page, looks.page),
        }
    }
}

/// The most characters a heading may have and still be drawn as an image. A
/// longer one is laid out as text, as a picture of it would be too large.
const MAX_HEADING_CHARS: usize = 1000;

/// The characters of the words of a heading.
fn chars_of(words: &[HeadingWord]) -> usize {
    words.iter().map(|word| word.text.chars().count()).sum()
}

/// The images `blocks` show as image blocks, and the code blocks among
/// them that `renderer` draws. Other images are only ever shown as alt
/// text, so they are not loaded at all, unless `inline`, as reading mode
/// draws them where they stand in the text. With `headings`, the headings
/// among `blocks` and in the details blocks among them, which layout
/// takes as top level, are wanted as images too, drawn for the cells of that
/// look, but for those with hidden characters to mark, which are text.
fn collect_blocks<'a>(
    blocks: &'a [Block],
    (places, path): (&SourceMap, &mut Vec<usize>),
    renderer: &dyn Renderer,
    (headings, inline): (Option<&HeadingLook>, bool),
    wanted: &mut Vec<Wanted<'a>>,
) {
    for (index, block) in blocks.iter().enumerate() {
        path.push(index);
        match block {
            Block::Paragraph(content) => match Inline::lone_image(content) {
                Some(image) => wanted.push(Wanted::Url(&image.url)),
                None if inline => inline_images(content, renderer, wanted),
                None => {}
            },
            Block::Details { summary, blocks } => {
                if inline {
                    inline_images(summary, renderer, wanted);
                }
                collect_blocks(blocks, (places, path), renderer, (headings, inline), wanted)
            }
            // Its headings are laid out as top-level ones, centred.
            Block::Centered(blocks) => {
                collect_blocks(blocks, (places, path), renderer, (headings, inline), wanted)
            }
            Block::BlockQuote(blocks) | Block::Alert { blocks, .. } => {
                collect_blocks(blocks, (places, path), renderer, (None, inline), wanted)
            }
            // A term is never a lone image.
            Block::List(List { items, .. })
            | Block::DefinitionList(DefinitionList { items, .. }) => {
                for (number, item) in items.iter().enumerate() {
                    path.push(number);
                    let inside = (places, &mut *path);
                    collect_blocks(&item.blocks, inside, renderer, (None, inline), wanted);
                    path.pop();
                }
            }
            Block::Term(content) if inline => inline_images(content, renderer, wanted),
            Block::CodeBlock {
                language: Some(language),
                code,
                ..
            } if renderer.draws(language) => wanted.push(Wanted::Diagram {
                language,
                source: Cow::Borrowed(code),
                line: places.line(path).unwrap_or(0),
            }),
            Block::Heading { level, content, .. } if let Some(look) = headings => {
                let words = heading_words(content);
                if !has_marks(content, look.marking) && chars_of(&words) <= MAX_HEADING_CHARS {
                    wanted.push(Wanted::Heading {
                        level: *level,
                        words,
                        cell: look.cell,
                    });
                }
                if inline {
                    inline_images(content, renderer, wanted);
                }
            }
            Block::Heading { content, .. } if inline => inline_images(content, renderer, wanted),
            // A table without parsed cells has only text in them.
            Block::Table(table) if inline => {
                for cell in table.parsed_inlines().into_iter().flatten() {
                    inline_images(cell, renderer, wanted);
                }
            }
            Block::FrontMatter(_)
            | Block::Heading { .. }
            | Block::Term(_)
            | Block::Table(_)
            | Block::CodeBlock { .. }
            | Block::ThematicBreak
            | Block::Html(_)
            | Block::Note(_)
            | Block::Error(_) => {}
            Block::ImageFile(name) => wanted.push(Wanted::File(name)),
            Block::PdfPage(page) => wanted.push(Wanted::Page(*page)),
        }
        path.pop();
    }
}

/// The images among `content`, in the text, wherever they stand in it.
fn inline_images<'a>(content: &'a [Inline], renderer: &dyn Renderer, wanted: &mut Vec<Wanted<'a>>) {
    for inline in content {
        match inline {
            Inline::Image(image) => wanted.push(Wanted::Url(&image.url)),
            Inline::Formula { source, .. } if renderer.draws(INLINE_FORMULA) => {
                wanted.push(Wanted::Diagram {
                    language: INLINE_FORMULA,
                    source: Cow::Owned(format!("{source}\n")),
                    line: 0,
                });
            }
            Inline::Emphasis(inner)
            | Inline::Strong(inner)
            | Inline::Strikethrough(inner)
            | Inline::Kbd(inner)
            | Inline::Mark(inner)
            | Inline::Subscript(inner)
            | Inline::Superscript(inner)
            | Inline::Underline(inner)
            | Inline::Formula { written: inner, .. }
            | Inline::Link { content: inner, .. } => inline_images(inner, renderer, wanted),
            Inline::Text(_)
            | Inline::Code(_)
            | Inline::SoftBreak
            | Inline::LineBreak
            | Inline::Html(_)
            | Inline::Anchor(_) => {}
        }
    }
}

#[cfg(test)]
mod tests;
