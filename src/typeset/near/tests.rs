use super::*;
use crate::typeset::caps::Capabilities;
use crate::typeset::driver;
use crate::typeset::laid::Laid;
use crate::typeset::parse::parse;
use crate::typeset::reading::Fonts;
use crate::typeset::reading::engine::Reading;
use crate::typeset::reading::page::Wide;
use crate::typeset::style::Measured;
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
            kind: Kind::Page {
                rows: end - from.lines,
                record: None,
            },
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
    let rows = (lines[range.clone()].iter())
        .filter(|line| {
            line.image
                .as_ref()
                .is_some_and(|image| image.page.is_some())
        })
        .count();
    progress.run.parts.push(Part {
        lines: range.clone(),
        from: first.clone(),
        last: false,
        laid: true,
        kind: Kind::Page { rows, record: None },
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
    // Its rows give way to lines that stand in their place, as many.
    let stand_ins = &lines[range.clone()];
    assert!(
        stand_ins
            .iter()
            .all(|line| matches!(line.measured.as_deref(), Some(Measured::Page(_)))),
        "the lines stand in for the page"
    );
    // The view comes back to it: it is laid out again.
    let changed = show(progress, content, &inputs, blocks, lines, range.clone());
    assert_eq!(changed, vec![range.clone()]);
    assert!(progress.run.parts[0].laid);
    assert!(lines[range] == page[..], "the page's own lines");
}

/// A reading layout of `document` that measures, and so lets pages go, laid out
/// in steps of `step` lines, with its map made after the first step.
fn letting_go(document: &crate::typeset::model::Document, inputs: &Inputs, step: usize) -> Laid {
    let content = Content::Document(document);
    let mut laid = Laid::begin_measured(content, 0, inputs);
    laid.extend(content, inputs, step);
    laid.map();
    while !laid.extend(content, inputs, laid.len().saturating_add(step)) {}
    laid
}

/// Whether `line` stands in for a row of a page that is let go.
fn stands_in(line: &Line) -> bool {
    matches!(line.measured.as_deref(), Some(Measured::Page(_)))
}

/// More pages than `long` has.
fn longer() -> crate::typeset::model::Document {
    let text: String = (0..6000)
        .map(|n| format!("Paragraph {n} of a long document, with words to wrap.\n\n"))
        .collect();
    parse(&text)
}

#[test]
fn a_layout_that_lets_pages_go_keeps_the_newest_and_the_others_stand_in_as_many() {
    let document = longer();
    let inputs = inputs(true);
    let whole = driver::laid(Content::Document(&document), &inputs);
    let laid = letting_go(&document, &inputs, 1);
    let pages = engine::pages(whole.lines());
    assert!(pages.len() >= 3, "{} pages", pages.len());
    assert_eq!(laid.len(), whole.len(), "as many lines");
    let (last, before) = pages.split_last().unwrap();
    for page in before {
        let rows = &laid.lines()[page.lines.clone()];
        assert!(rows.iter().all(stands_in), "{:?} is let go", page.lines);
        let own = &whole.lines()[page.lines.clone()];
        let blocks = |lines: &[Line]| -> Vec<_> {
            lines.iter().map(|line| (line.block, line.inner)).collect()
        };
        assert_eq!(blocks(rows), blocks(own), "{:?}", page.lines);
    }
    assert!(
        laid.lines()[last.lines.clone()] == whole.lines()[last.lines.clone()],
        "the newest page is laid out"
    );
    // The lines of the pages let go are only measured, page by page, and
    // the map was made of them as they came, page by page.
    let measured = laid.measured();
    assert_eq!(measured.len(), before.len());
    for (lines, page) in measured.iter().zip(before) {
        assert_eq!(lines.end, page.lines.end);
    }
    let fresh = crate::typeset::locate::Map::new(laid.lines(), laid.blocks());
    for line in 0..laid.len() {
        assert_eq!(
            laid.map().first_on(line),
            fresh.first_on(line),
            "line {line}"
        );
    }
}

#[test]
fn a_page_let_go_is_laid_out_again_near_the_view_as_the_whole_layout_has_it() {
    let document = longer();
    let inputs = inputs(true);
    let content = Content::Document(&document);
    let whole = driver::laid(content, &inputs);
    let mut laid = letting_go(&document, &inputs, usize::MAX);
    let pages = engine::pages(whole.lines());
    let second = pages[1].lines.clone();
    let near = second.start + 10..second.start + 60;
    let changed = laid.show(content, &inputs, near.clone());
    assert_eq!(changed.len(), 1, "{changed:?}");
    assert_eq!(changed[0].end, second.end);
    assert!(
        laid.lines()[second.clone()] == whole.lines()[second.clone()],
        "the page's own rows"
    );
    let id = |lines: &[Line]| {
        lines[0]
            .image
            .as_ref()
            .and_then(|image| image.page.clone())
            .map(|parts| parts.id)
    };
    assert_eq!(
        id(&laid.lines()[second.clone()]),
        id(&whole.lines()[second.clone()])
    );
    // Far from the view again, it is let go, and the newest page is not.
    let end = laid.len();
    let changed = laid.show(content, &inputs, end - 10..end);
    assert_eq!(changed.len(), 1, "{changed:?}");
    assert!(laid.lines()[second].iter().all(stands_in));
    let last = pages.last().unwrap().lines.clone();
    assert!(
        laid.lines()[last.clone()] == whole.lines()[last],
        "the newest page"
    );
}

#[test]
fn a_reading_layout_that_measures_lets_go_of_its_pages_but_the_newest() {
    let document = longer();
    let inputs = inputs(true);
    let content = Content::Document(&document);
    let whole = driver::laid(content, &inputs);
    let laid = driver::laid_measured(content, 0, &inputs);
    let pages = engine::pages(whole.lines());
    let (last, before) = pages.split_last().unwrap();
    let let_go = |page: &engine::PageRows| laid.lines()[page.lines.clone()].iter().all(stands_in);
    assert!(
        before.iter().all(let_go),
        "every page but the newest is let go"
    );
    assert!(!let_go(last), "the newest is laid out");
}

#[test]
fn a_reading_layout_that_measures_is_as_tall_as_the_whole_one() {
    // What the paging decision and the pager's first layout read of it.
    let document = longer();
    let inputs = inputs(true);
    let content = Content::Document(&document);
    let whole = driver::laid(content, &inputs);
    let laid = driver::laid_measured(content, 0, &inputs);
    assert_eq!(laid.len(), whole.len());
    assert_eq!(laid.height(&inputs.caps), whole.height(&inputs.caps));
}
