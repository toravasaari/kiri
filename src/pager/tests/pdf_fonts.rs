//! A PDF's warning of a missing font is the PDF's document's, also when the
//! page comes while another view is on top.

use std::collections::BTreeSet;

use super::pdf_ahead::{COLUMNS, ROWS, caps, pages, planner};
use super::*;
use crate::images::{Arrived, Loaded, Loads, Source};
use crate::load::testing::Expecting;
use crate::session::deck::Sheet;
use crate::session::sources::ViewId;
use crate::typeset::diagnostic::Diagnostic;
use crate::typeset::fonts::Region;
use crate::typeset::images::size::PageRoom;
use crate::typeset::model::Block;

/// The picture of `page`, a page's block, as one that has come.
fn come(page: &Block, room: PageRoom) -> Arrived {
    let Block::PdfPage(page) = page else {
        panic!("a page");
    };
    let picture = Source::Raster(image::RgbaImage::new(8, 8).into());
    Arrived {
        key: ImageKey::page(page, room),
        image: Ok(Loaded::Pixels(picture)),
        look: None,
    }
}

#[test]
fn a_region_that_is_told_is_not_told_again_by_the_pages_that_come_after() {
    let mut terminal = Fake::new(COLUMNS, ROWS, &[]);
    let mut inputs = Inputs::new(caps());
    let options = Options {
        planner: Some(planner()),
        missing_fonts: Some(Box::new(|| BTreeSet::from([Region::Japan]))),
        ..Options::new(SearchCase::Smart)
    };
    let mut loads = Loads::with(Box::new(Expecting::default()));
    let session = session_for(&options);
    let document = pages(3);
    let mut driver = Driver::new(
        Content::Document(&document),
        None,
        session,
        &mut inputs,
        options,
        &mut loads,
        &mut terminal,
    );
    let room = driver.tools.inputs.page_room();
    let first = come(&document.blocks[0], room);
    driver.tools.source.arrived.push(first);
    driver.begin();
    assert_eq!(
        driver.state.base.warnings,
        [Diagnostic::missing_font(Region::Japan)]
    );
    // A second page of the region, and then the first once more.
    for page in [1, 0] {
        // As after the flashes are over: whatever tells anew sets them.
        driver.state.base.noticed = None;
        driver.state.base.counted = None;
        let again = come(&document.blocks[page], room);
        driver.tools.source.arrived.push(again);
        driver.begin();
        assert_eq!(
            (driver.state.base.noticed, driver.state.base.counted),
            (None, None),
            "page {page}"
        );
        assert_eq!(driver.state.base.warnings.len(), 1);
    }
}

#[test]
fn a_page_that_comes_under_another_view_warns_the_pdf_and_not_the_view() {
    let mut terminal = Fake::new(COLUMNS, ROWS, &[]);
    let mut inputs = Inputs::new(caps());
    let options = Options {
        planner: Some(planner()),
        missing_fonts: Some(Box::new(|| BTreeSet::from([Region::Japan]))),
        ..Options::new(SearchCase::Smart)
    };
    let mut loads = Loads::with(Box::new(Expecting::default()));
    let session = session_for(&options);
    let document = pages(3);
    let mut driver = Driver::new(
        Content::Document(&document),
        None,
        session,
        &mut inputs,
        options,
        &mut loads,
        &mut terminal,
    );
    let view = driver.session.open(
        "other.md".to_owned(),
        SourceFile {
            path: "other.md".into(),
            input: Input::Markdown,
            look: None,
        },
    );
    driver
        .views
        .read(Sheet::View(view), crate::typeset::parse::parse("a\n"));
    let now = driver.tools.terminal.now();
    driver.state.push_view(view, Vec::new(), now);
    let picture = come(&document.blocks[0], driver.tools.inputs.page_room());
    driver.tools.source.arrived.push(picture);
    driver.begin();
    assert_eq!(
        driver.state.base.warnings,
        [Diagnostic::missing_font(Region::Japan)]
    );
    assert_eq!(driver.state.document().view, view);
    assert_eq!(driver.state.document().warnings, []);
    assert_ne!(view, ViewId::BASE);
}
