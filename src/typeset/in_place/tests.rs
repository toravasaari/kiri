use std::cell::Cell;
use std::time::{Duration, Instant};

use super::*;
use crate::typeset::caps::Capabilities;
use crate::typeset::driver::{self, Colouring};
use crate::typeset::images::{ImageKey, Source};
use crate::typeset::model::File;
use crate::typeset::parse::{file as text_file, parse};
use crate::typeset::reading::engine::Reading;

fn file(name: &str, source: &str) -> File {
    File {
        name: name.to_owned(),
        document: parse(source).into(),
    }
}

fn inputs() -> Inputs {
    Inputs::new(Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(60)
    })
}

/// The notes of the images of a file that is not laid out again stay through
/// two rounds, though no layout says them again, and those of the file that
/// is laid out again go when it does not say them.
#[test]
fn the_notes_of_the_other_files_stay_through_two_rounds() {
    let files = [
        file("a.md", "One\n"),
        file("b.md", "Two\n"),
        file("c.md", "Three\n"),
    ];
    let content = Content::Files(&files);
    let inputs = inputs();
    for document in 0..3 {
        let key = ImageKey::from("a.gif").in_document(document);
        (inputs.images).note_still(&key, (2, 2), "only the first frame shows".into());
    }
    let mut laid = driver::laid(content, &inputs);
    let noted = || [0, 1, 2].map(|document| inputs.images.notes_in(document..document + 1).len());
    assert_eq!(noted(), [1, 1, 1]);
    for round in 0..2 {
        assert!(laid.lay_again(content, &inputs, [1], |_| usize::MAX));
        assert_eq!(noted(), [1, 0, 1], "round {round}");
    }
}

/// The band of an image that loads at the end of a file is over its last
/// line, and not on the blank line before the next file, when the file is
/// laid out again.
#[test]
fn a_band_on_the_last_line_of_a_file_stays_on_it() {
    use crate::typeset::images::Placeholder;
    let files = [file("a.md", "One\n\n![a](a.png)\n"), file("b.md", "Two\n")];
    let content = Content::Files(&files);
    let mut inputs = inputs();
    let mut laid = driver::laid(content, &inputs);
    let bands = |laid: &Laid| -> Vec<usize> {
        let lines = laid.lines().iter().enumerate();
        lines
            .filter_map(|(at, line)| line.loading.is_some().then_some(at))
            .collect()
    };
    assert!(bands(&laid).is_empty());
    inputs.images.wait("a.png".into(), Placeholder::Unsized);
    laid.lay_again(content, &inputs, [0], |_| usize::MAX);
    assert_eq!(bands(&laid), bands(&driver::laid(content, &inputs)));
    assert_eq!(bands(&laid).len(), 1);
}

/// Only the file that changed is laid out again.
#[test]
fn the_lines_of_the_other_files_are_the_ones_that_were() {
    use crate::typeset::driver::stretches_done;
    let long = format!("```\n{}```\n", "a line\n".repeat(600));
    let files = [
        file("a.md", &long),
        file("b.md", "![b](b.png)\n"),
        file("c.md", &long),
    ];
    let content = Content::Files(&files);
    let mut inputs = inputs();
    let mut laid = driver::laid_measured(content, 0, &inputs);
    let (before, done) = (laid.len(), stretches_done());
    let square = Source::Raster(image::RgbaImage::new(40, 200).into());
    (inputs.images).insert(ImageKey::from("b.png").in_document(1), Ok(square));
    laid.lay_again(content, &inputs, [1], |_| usize::MAX);
    assert_eq!(laid.len(), before + 9, "ten rows of image for one of text");
    assert_eq!(stretches_done(), done);
}

/// A file laid out no further than it is wanted takes the files after it
/// along, which are laid out again when the layout goes on.
#[test]
fn a_file_laid_out_in_part_is_where_the_layout_goes_on_from() {
    let long = "A paragraph.\n\n".repeat(100);
    let files = [
        file("a.md", "One\n"),
        file("b.md", &long),
        file("c.md", "Three\n"),
    ];
    let content = Content::Files(&files);
    let inputs = inputs();
    let whole = driver::laid(content, &inputs).len();
    let mut laid = driver::laid(content, &inputs);
    laid.lay_again(content, &inputs, [1], |_| 20);
    assert!(!laid.is_whole());
    assert!((20..40).contains(&laid.len()), "{} lines", laid.len());
    laid.extend(content, &inputs, usize::MAX);
    assert_eq!(laid.len(), whole);
}

/// Paragraphs of `pages` pages of reading mode and some more.
fn long(pages: usize) -> String {
    "A paragraph.\n\n".repeat(pages * 1500 + 300)
}

/// The lines of the pages of reading mode that are laid out.
fn laid_pages(laid: &mut Laid) -> Vec<Range<usize>> {
    let (_, _, progress) = laid.stepping().expect("a layout in steps");
    let pages = progress.run.parts.iter().filter(|part| part.laid);
    pages.map(|part| part.lines.clone()).collect()
}

/// Of the pages of two files, those far from the view are let go though the
/// newest of the file laid out again was the newest of its own layout, and
/// those near the view stay, wherever the view is in the lines as they are
/// after it.
#[test]
#[ignore = "slow"]
fn the_far_pages_of_the_files_are_let_go_and_the_near_ones_stay() {
    let reading = Inputs {
        reading: Some(Reading::fixture()),
        ..inputs()
    };
    let short = [file("a.md", "One\n"), file("b.md", &long(3))];
    let files = [file("a.md", &long(3)), file("b.md", &long(3))];
    let count = driver::laid_measured(Content::Files(&short), 0, &reading).len();
    // The view is far down the second file when the first one grows.
    let view = count - 100..count - 50;
    let mut laid = Laid::begin_measured(Content::Files(&short), 0, &reading);
    laid.keeps_near(view.clone());
    laid.extend(Content::Files(&short), &reading, usize::MAX);
    laid.show(Content::Files(&short), &reading, view.clone());
    assert!(laid.lay_again(Content::Files(&files), &reading, [0], |_| usize::MAX));
    let grown = laid.len() - count;
    let near = view.start + grown..view.end + grown;
    let pages = laid_pages(&mut laid);
    assert!(!pages.is_empty());
    assert!(
        pages.iter().all(|page| keeps(page, &near)),
        "{near:?}: {pages:?}"
    );

    // The view is at the start of the second file, which is laid out again.
    let start = grown + 1;
    let near = start + 10..start + 50;
    laid.keeps_near(near.clone());
    laid.show(Content::Files(&files), &reading, near.clone());
    assert!(laid.lay_again(Content::Files(&files), &reading, [1], |_| usize::MAX));
    laid.show(Content::Files(&files), &reading, start..start);
    let pages = laid_pages(&mut laid);
    let first = pages.iter().any(|page| page.contains(&near.start));
    assert!(first, "{near:?}: {pages:?}");
}

/// Two files of code that is coloured by what is before it.
fn code() -> [File; 2] {
    let text = "/* a comment\nlet x = 1;\n*/ let y = 2;\n".repeat(250);
    ["a.rs", "b.rs"].map(|name| File {
        name: name.to_owned(),
        document: text_file(&text, Some("rust")).into(),
    })
}

/// Does the background work of `laid` to its end for a view at its start, with
/// one second for the colours on a clock that goes on by `tick` each time it
/// is read.
fn worked(laid: &mut Laid, content: Content, inputs: &Inputs, tick: Duration) {
    let clock = Cell::new(Instant::now());
    let now = || {
        clock.set(clock.get() + tick);
        clock.get()
    };
    let colouring = Colouring {
        budget: Duration::from_secs(1),
        now: &now,
    };
    while laid.pending(0..10, colouring.budget) {
        laid.work(content, inputs, 0..10, colouring);
    }
}

/// Whether the colours of every stretch of `laid` are known from what is
/// before it.
fn coloured(laid: &mut Laid) -> bool {
    let (_, _, progress) = laid.stepping().expect("a layout in steps");
    let parts = &progress.run.parts;
    assert!(parts.len() > 4, "{} stretches", parts.len());
    parts.iter().all(|part| part.truth().is_some())
}

/// The code of a file laid out again gets its colours, though the work had
/// come past it.
#[test]
fn the_colours_go_on_from_the_file_laid_out_again() {
    let (files, inputs) = (code(), inputs());
    let content = Content::Files(&files);
    let mut laid = driver::laid_measured(content, 0, &inputs);
    worked(&mut laid, content, &inputs, Duration::ZERO);
    assert!(coloured(&mut laid));
    laid.lay_again(content, &inputs, [0], |_| usize::MAX);
    assert!(!coloured(&mut laid));
    worked(&mut laid, content, &inputs, Duration::ZERO);
    assert!(coloured(&mut laid));
}

/// A file laid out again has the whole time for colours, as a new layout has,
/// though the layout had used its own.
#[test]
fn the_time_for_colours_starts_again() {
    let (files, inputs) = (code(), inputs());
    let content = Content::Files(&files);
    let mut laid = driver::laid_measured(content, 0, &inputs);
    worked(&mut laid, content, &inputs, Duration::from_secs(1));
    assert!(!coloured(&mut laid));
    laid.lay_again(content, &inputs, [1], |_| usize::MAX);
    worked(&mut laid, content, &inputs, Duration::ZERO);
    assert!(coloured(&mut laid));
}
