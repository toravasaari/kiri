use super::*;
use crate::typeset::caps::Capabilities;
use crate::typeset::driver;
use crate::typeset::images::{ImageKey, Source};
use crate::typeset::model::File;
use crate::typeset::parse::parse;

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
