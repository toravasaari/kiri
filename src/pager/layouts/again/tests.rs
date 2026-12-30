use super::*;
use crate::images::{Placeholder, Source};
use crate::pager::layouts::RoundEnd;
use crate::session::step::Lines;
use crate::session::view::Anchor;
use crate::steps::assert_prefix;
use crate::typeset::caps::Capabilities;
use crate::typeset::driver;
use crate::typeset::inputs::NearPages;
use crate::typeset::model::{Block, Document, File, PdfPage};
use crate::typeset::parse::{file as text_file, parse};
use crate::typeset::reading::engine::Reading;

const ROWS: usize = 10;

fn file(name: &str, document: Document) -> File {
    File {
        name: name.to_owned(),
        document: document.into(),
    }
}

fn inputs(reading: bool) -> Inputs {
    let mut inputs = Inputs::new(Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(60)
    });
    inputs.reading = reading.then(Reading::fixture);
    inputs
}

fn image(document: usize) -> ImageKey {
    ImageKey::from("a.png").in_document(document)
}

fn picture() -> Source {
    Source::Raster(image::RgbaImage::new(40, 200).into())
}

/// A layout of `files`, whose keys carry the numbers from 3, that ended as
/// pictures end it.
fn ended(files: &[File], inputs: &Inputs) -> Layouts {
    let mut layouts = Layouts::default();
    let laid = driver::laid_measured(Content::Files(files), 3, inputs);
    let end = RoundEnd {
        lines: Lines::Pictures,
        ..RoundEnd::default()
    };
    layouts.end_round(Sheet::Base, (inputs.caps.clone(), laid), end, inputs);
    layouts
}

fn next(layouts: &mut Layouts, files: &[File], inputs: &Inputs, anchor: Option<&Anchor>) -> Laid {
    let content = Content::Files(files);
    layouts.laid(Sheet::Base, content, 3, inputs, (ROWS, &None, anchor))
}

fn code(lines: usize) -> Document {
    text_file(&"a line\n".repeat(lines), None)
}

/// Holds the lines of `laid` against a layout made anew.
fn as_anew(mut laid: Laid, files: &[File], inputs: &Inputs) {
    let mut anew = driver::laid_measured(Content::Files(files), 3, inputs);
    for laid in [&mut laid, &mut anew] {
        laid.show(Content::Files(files), inputs, 0..usize::MAX);
    }
    assert_eq!(laid.is_whole(), laid.len() == anew.len());
    assert_prefix(&laid, &anew, "as made anew");
}

/// Only the file of an image that came is laid out again.
#[test]
fn an_image_that_came_lays_out_its_file_alone() {
    let files = [
        file("a.txt", code(600)),
        file("b.md", parse("![a](a.png)\n")),
        file("c.txt", code(600)),
    ];
    let mut inputs = inputs(false);
    inputs.images.wait(image(4), Placeholder::Unsized);
    let mut layouts = ended(&files, &inputs);
    inputs.images.insert(image(4), Ok(picture()));
    layouts.pictures_changed([&image(4)]);
    let begun = driver::layouts_begun();
    let laid = next(&mut layouts, &files, &inputs, None);
    assert_eq!(driver::layouts_begun(), begun, "no layout is begun");
    as_anew(laid, &files, &inputs);
}

/// The PDFs are laid out again when other pages are near, though no picture
/// came.
#[test]
fn other_near_pages_lay_the_pdfs_out_again() {
    let page = |number| Block::PdfPage(PdfPage::new(number, 300.0, 400.0));
    let pages = Document::new((1..=6).map(page).collect());
    let files = [file("a.md", parse("One\n")), file("b.pdf", pages)];
    let near = |pages| {
        Some(NearPages {
            pages,
            rows: ROWS as u8,
        })
    };
    let mut inputs = inputs(false);
    inputs.near_pages = near((1, 1)..=(1, 2));
    let mut layouts = ended(&files, &inputs);
    assert!(layouts.near_kept(Sheet::Base, &inputs.caps).is_none());
    inputs.near_pages = near((1, 4)..=(1, 5));
    let begun = driver::layouts_begun();
    let laid = next(&mut layouts, &files, &inputs, None);
    assert_eq!(driver::layouts_begun(), begun, "no layout is begun");
    as_anew(laid, &files, &inputs);
}

/// Of a stream's PDFs only those of which other pages are near are laid out
/// again, and one whose picture changed.
#[test]
fn only_a_pdf_whose_near_pages_differ_is_laid_out_again() {
    let pages = || {
        let page = |number| Block::PdfPage(PdfPage::new(number, 300.0, 400.0));
        Document::new((1..=6).map(page).collect())
    };
    let files = [
        file("a.pdf", pages()),
        file("b.md", parse("One\n")),
        file("c.pdf", pages()),
    ];
    let near = |from, to| {
        Some(NearPages {
            pages: from..=to,
            rows: ROWS as u8,
        })
    };
    let inputs = inputs(false);
    let mut again = Again::of(&inputs);
    let changed = |again: &Again, old, new| changed_files(&files, again, 3, (&old, &new));
    // The range goes on in the last PDF: the first one's pages are the same.
    assert_eq!(
        changed(&again, near((0, 4), (2, 2)), near((0, 4), (2, 3))),
        [2]
    );
    // The first two pages of each PDF, then its last two.
    assert_eq!(
        changed(&again, near((0, 1), (0, 2)), near((0, 5), (0, 6))),
        [0]
    );
    // The same range with other pages near in neither.
    assert_eq!(
        changed(&again, near((0, 1), (0, 2)), near((0, 1), (0, 2))),
        [0; 0]
    );
    // A window of another height has stand-ins of another height.
    let taller = Some(NearPages {
        pages: (0, 1)..=(0, 2),
        rows: ROWS as u8 + 1,
    });
    assert_eq!(changed(&again, near((0, 1), (0, 2)), taller), [0, 2]);
    again.documents.insert(3);
    assert_eq!(
        changed(&again, near((0, 4), (2, 2)), near((0, 4), (2, 3))),
        [0, 2]
    );
}

/// Another width is another layout.
#[test]
fn other_caps_lay_everything_out() {
    let files = [file("a.txt", code(600)), file("b.md", parse("Two\n"))];
    let mut inputs = inputs(false);
    let mut layouts = ended(&files, &inputs);
    inputs.caps.width = 30;
    let begun = driver::layouts_begun();
    let laid = next(&mut layouts, &files, &inputs, None);
    assert_eq!(driver::layouts_begun(), begun + 1);
    as_anew(laid, &files, &inputs);
}

/// Reading mode lays out no more at once of a long file whose image came than
/// the first frame needs, unless the view is past the file.
#[test]
#[ignore = "slow"]
fn a_long_file_of_reading_mode_goes_on_in_pieces() {
    let long = format!("![a](a.png)\n\n{}", "A paragraph.\n\n".repeat(3000));
    let files = [file("a.md", parse(&long)), file("b.md", parse("Two\n"))];
    let mut inputs = inputs(true);
    inputs.images.wait(image(3), Placeholder::Unsized);
    let came = |inputs: &mut Inputs| {
        let mut layouts = ended(&files, inputs);
        inputs.images.insert(image(3), Ok(picture()));
        layouts.pictures_changed([&image(3)]);
        layouts
    };
    let mut layouts = came(&mut inputs);
    let laid = next(&mut layouts, &files, &inputs, Some(&Anchor::Start));
    assert!(!laid.is_whole());
    assert!(laid.len() >= ROWS + NEAR);
    let mut layouts = came(&mut inputs);
    let there = Anchor::At {
        pos: crate::typeset::position::Pos::block(1, &[0]),
        lines: 0,
    };
    let laid = next(&mut layouts, &files, &inputs, Some(&there));
    assert!(laid.is_whole());
}
