use super::*;
use crate::typeset::caps::Capabilities;
use crate::typeset::driver;
use crate::typeset::laid::Laid;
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

/// The first page of `laid`'s reading layout as a part laid out by `cut`: its
/// lines are the lines from the checkpoint before it to the one before the
/// next page. Its range and its lines as they are.
fn first_page(laid: &mut Laid) -> (std::ops::Range<usize>, Vec<Line>) {
    let (lines, _, progress) = laid.stepping().unwrap();
    let starts = page_starts(progress);
    let first = starts.first().expect("a checkpoint before a page");
    let next = starts.iter().find(|next| next.lines > first.lines);
    let range = first.lines..next.expect("a second page").lines;
    progress.run.parts.push(Part {
        lines: range.clone(),
        from: first.clone(),
        last: false,
        laid: true,
        highlight: None,
    });
    let page = lines[range.clone()].to_vec();
    (range, page)
}

#[test]
fn a_part_that_cut_laid_is_laid_again_from_its_saved_to_the_same_lines() {
    let document = long();
    let inputs = inputs(true);
    let content = Content::Document(&document);
    let mut laid = driver::laid(content, &inputs);
    let (range, page) = first_page(&mut laid);
    assert!(page.len() > 1000, "{} rows of a page", page.len());
    let (lines, blocks, progress) = laid.stepping().unwrap();
    for line in &mut lines[range.clone()] {
        *line = Line::blank();
    }
    progress.run.parts[0].laid = false;
    let mut parts = Parts {
        progress,
        content,
        inputs: &inputs,
        blocks,
        lines,
    };
    parts.lay(0, Basis::True);
    assert!(parts.progress.run.parts[0].laid);
    assert!(parts.lines[range] == page[..], "the page's own lines");
}

#[test]
fn a_part_that_cut_laid_is_let_go_far_from_the_view_and_laid_again_near_it() {
    let document = long();
    let inputs = inputs(true);
    let content = Content::Document(&document);
    let mut laid = driver::laid(content, &inputs);
    let (range, page) = first_page(&mut laid);
    let (lines, blocks, progress) = laid.stepping().unwrap();
    let end = lines.len();
    // A view at the end of the document, farther from the page than a laid
    // part is kept.
    assert!(
        end - 10 - KEPT_NEAR > range.end,
        "{end} lines, a page to {}",
        range.end
    );
    let changed = show(progress, content, &inputs, blocks, lines, end - 10..end);
    assert_eq!(changed, vec![range.clone()], "the page is let go");
    assert!(!progress.run.parts[0].laid);
    // `Pixels` measures nothing yet: its `cut_measured` is `cut`.
    assert!(lines[range.clone()] == page[..], "the page's own lines");
    // The view comes back to it: it is laid out again.
    let changed = show(progress, content, &inputs, blocks, lines, range.clone());
    assert_eq!(changed, vec![range.clone()]);
    assert!(progress.run.parts[0].laid);
    assert!(lines[range] == page[..], "the page's own lines");
}
