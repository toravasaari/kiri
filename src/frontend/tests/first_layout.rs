//! What kiri lays out before the pager's screen opens and for its first
//! frame: the first page of a long document, once, and not the whole
//! document.

use crate::frontend::sim::Sim;
use crate::session::settings::{InitialLoad, Paging};
use crate::typeset::caps::Capabilities;
use crate::typeset::driver::{self, Content};
use crate::typeset::inputs::Inputs;
use crate::typeset::laid::Laid;
use crate::typeset::parse::parse;
use crate::typeset::reading::engine::Reading;
use crate::typeset::reading::pen::handed;

/// `count` paragraphs, a few rows each in a window of 40 columns.
fn long(count: usize) -> String {
    (0..count)
        .map(|n| format!("Paragraph {n} of a long document, with words to wrap.\n\n"))
        .collect()
}

/// `count` sections, each a heading and a paragraph, which give the document
/// a contents bar in a wide window.
fn sections(count: usize) -> String {
    (0..count)
        .map(|n| {
            format!("## Section {n}\n\nParagraph {n} of a long document, with words to wrap.\n\n")
        })
        .collect()
}

/// A window of `columns` columns and 24 rows on kitty, in reading mode.
fn window(columns: u16) -> Sim {
    Sim::new(columns, 24)
        .caps(Capabilities::kitty(columns))
        .reading_by_default()
}

/// How many blocks a run of kiri on `sim`, which has the document in
/// `d.md`, hands to the layout of pages, up to its first frame and the key
/// that quits, with `paging`.
fn handed_by(sim: Sim, paging: Paging) -> usize {
    let before = handed();
    let ran = (sim.settings(move |settings| settings.paging = paging))
        .keys(0, "q")
        .kiri(&["d.md"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(!ran.frames().is_empty(), "paged");
    handed() - before
}

/// How many blocks `lay` hands to the layout of pages for `source`, on
/// the inputs of reading mode in a window of `columns` columns.
fn handed_for(source: &str, columns: u16, lay: impl FnOnce(&mut Laid, Content, &Inputs)) -> usize {
    let document = parse(source);
    let inputs = Inputs {
        reading: Some(Reading::fixture()),
        ..Inputs::new(Capabilities::kitty(columns))
    };
    let content = Content::Document(&document);
    let before = handed();
    let mut laid = Laid::begin_measured(content, 0, &inputs);
    lay(&mut laid, content, &inputs);
    handed() - before
}

/// What the first page of `source` hands to the layout of pages.
fn first_page(source: &str, columns: u16) -> usize {
    handed_for(source, columns, |laid, content, inputs| {
        laid.extend(content, inputs, 1);
        assert!(!laid.is_whole(), "the document is more than one page");
    })
}

/// What the whole of `source` hands to the layout of pages.
fn whole(source: &str, columns: u16) -> usize {
    let document = parse(source);
    let inputs = Inputs {
        reading: Some(Reading::fixture()),
        ..Inputs::new(Capabilities::kitty(columns))
    };
    let before = handed();
    driver::laid_measured(Content::Document(&document), 0, &inputs);
    handed() - before
}

#[test]
fn the_first_frame_of_a_long_document_lays_out_its_first_page_once() {
    let source = long(9000);
    let sim = || window(40).file("d.md", &source);
    let page = first_page(&source, 40);
    assert_eq!(handed_by(sim(), Paging::Always), page, "paging always");
    // With auto, the images of a document are planned by the whole layout
    // of the document once (`surely_paged`), and then comes the first page.
    let given = handed_by(sim(), Paging::Auto);
    assert!(
        given <= whole(&source, 40) + page,
        "paging auto: {given} blocks handed, the whole is {}, the first page {page}",
        whole(&source, 40)
    );
}

#[test]
fn a_contents_bar_makes_the_pager_lay_out_the_first_page_again_and_no_more() {
    // The bar takes columns from the layout once the pager knows the
    // document's headings, so the layout made before is not for those
    // columns: the first page is laid out twice, and the rest not at all.
    let source = sections(5000);
    let page = first_page(&source, 160);
    let given = handed_by(window(160).file("d.md", &source), Paging::Always);
    assert!(
        given <= 2 * page,
        "{given} blocks handed, a page takes {page}"
    );
}

#[test]
fn a_document_with_an_image_that_loads_lays_out_the_first_page_twice_and_no_more() {
    // The pager plans the image when it opens and drops the layout made
    // before, which stood for it with a placeholder.
    let source = format!("Above\n\n![a](a.png)\n\n{}", long(9000));
    let page = first_page(&source, 40);
    let sim = window(40).file("d.md", &source);
    let sim = super::red(sim, "a.png", 300);
    let given = handed_by(sim, Paging::Always);
    assert!(
        given <= 2 * page,
        "{given} blocks handed, a page takes {page}"
    );
}

#[test]
fn an_image_far_down_a_document_is_shown_when_the_view_comes_to_it() {
    let far = format!("{}\n\n![a](a.png)\n\nBelow\n", long(2000));
    // The text of the last frame after `G`, with the picture there or, when
    // its file is missing, not.
    let ending = |loaded: bool| {
        let sim = window(40).file("d.md", &far);
        let sim = match loaded {
            true => super::red(sim, "a.png", 300),
            false => super::missing(sim, "a.png", 300),
        };
        let ran = (sim.settings(|settings| {
            settings.paging = Paging::Always;
            settings.initial_load = InitialLoad::Background;
        }))
        .keys(500, "G")
        .keys(5000, "q")
        .kiri(&["d.md"]);
        assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
        (
            ran.frames().len(),
            ran.frames()
                .last()
                .map(|frame| (*frame).to_owned())
                .unwrap_or_default(),
            ran.err,
        )
    };
    let (frames, shown, err) = ending(true);
    let (_, without, missing) = ending(false);
    assert!(frames > 1, "frames: {frames}");
    assert_eq!(err, "");
    assert!(missing.contains("a.png"), "{missing:?}");
    assert_ne!(shown, without, "the last page shows the picture");
}

#[test]
fn a_list_of_image_files_keeps_its_whole_first_layout() {
    // With auto the image files among several are only measured until the
    // screen opens, which then reads them: what they make of the layout is
    // known only after, so the layout made before is the whole one, and
    // the pager keeps it. (The whole layout is made once more to plan the
    // images, `surely_paged`, as for any document.)
    let source = long(9000);
    let sim = window(40)
        .file("d.md", &source)
        .file_of("a.png", &super::paging::png(64, 64))
        .file_of("b.png", &super::paging::png(64, 64));
    let before = handed();
    let ran = sim.keys(0, "q").kiri(&["d.md", "a.png", "b.png"]).quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(!ran.frames().is_empty(), "paged");
    let given = handed() - before;
    let whole = whole(&source, 40);
    assert!(
        given >= whole + whole / 2,
        "{given} blocks handed, the whole document takes {whole}"
    );
}
