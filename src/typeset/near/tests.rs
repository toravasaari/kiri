use super::*;
use crate::typeset::caps::Capabilities;
use crate::typeset::driver;
use crate::typeset::parse::parse;
use crate::typeset::reading::Fonts;
use crate::typeset::reading::engine::Reading;
use crate::typeset::reading::page::Wide;
use std::rc::Rc;

fn kitty(width: u16) -> Capabilities {
    Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(width)
    }
}

/// Reading mode's inputs, or the cell layout's.
fn inputs(reading: bool) -> Inputs {
    let mut inputs = Inputs::new(kitty(60));
    if reading {
        inputs.reading = Some(Reading {
            pictures: Default::default(),
            glyphs: Default::default(),
            fonts: Rc::new(Fonts::fixture()),
            wide: Wide::Wrap,
            snap: false,
            zoom: 100,
        });
    }
    inputs
}

/// More rows than a page takes: reading mode cuts the document in pages.
fn long() -> crate::typeset::model::Document {
    let text: String = (0..2600)
        .map(|n| format!("Paragraph {n} of a long document, with words to wrap.\n\n"))
        .collect();
    parse(&text)
}

/// The checkpoints at which a page of reading mode starts: the pen holds
/// blocks it has not laid out.
fn page_starts(progress: &Progress) -> Vec<Checkpoint> {
    let saved = &progress.run.saved;
    (saved.iter())
        .filter(|saved| saved.pen.held.is_some())
        .cloned()
        .collect()
}

#[test]
fn the_pen_a_part_is_laid_with_is_the_pen_of_the_layouts_engine() {
    let document = long();
    for reading in [true, false] {
        let inputs = inputs(reading);
        let content = Content::Document(&document);
        let mut laid = driver::laid(content, &inputs);
        let (lines, blocks, progress) = laid.stepping().unwrap();
        // The pen of the first checkpoint at which reading mode holds
        // pieces; the cell layout holds none, and the first checkpoint is
        // the start of the file.
        let from = page_starts(progress)
            .into_iter()
            .next()
            .unwrap_or_else(|| progress.run.saved[0].clone());
        let end = lines.len();
        progress.run.parts.push(Part {
            lines: from.lines..end,
            from: from.clone(),
            last: true,
            laid: true,
            highlight: None,
        });
        let mut parts = Parts {
            progress,
            content,
            inputs: &inputs,
            blocks,
            lines,
        };
        let holds = parts.with_pen(0, &from.pen, |pen, _| Some(pen.pending()));
        assert_eq!(
            holds,
            Some(reading),
            "reading {reading}: the pen holds pieces"
        );
    }
}
