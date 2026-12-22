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
use crate::typeset::model::Block;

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
    let Some(Block::PdfPage(page)) = document.blocks.first() else {
        panic!("a page");
    };
    let key = ImageKey::page(page, driver.tools.inputs.page_room());
    let picture = Source::Raster(image::RgbaImage::new(8, 8).into());
    driver.tools.source.arrived.push(Arrived {
        key,
        image: Ok(Loaded::Pixels(picture)),
        look: None,
    });
    driver.begin();
    assert_eq!(
        driver.state.base.warnings,
        [Diagnostic::missing_font(Region::Japan)]
    );
    assert_eq!(driver.state.document().view, view);
    assert_eq!(driver.state.document().warnings, []);
    assert_ne!(view, ViewId::BASE);
}
