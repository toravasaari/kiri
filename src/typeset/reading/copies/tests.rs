use std::cell::RefCell;

use image::RgbaImage;

use super::*;
use crate::typeset::caps::Capabilities;
use crate::typeset::driver;
use crate::typeset::images::{ImageKey, PlacedKey, ReadingKey, Source};
use crate::typeset::inputs::Inputs;
use crate::typeset::parse::parse;
use crate::typeset::reading::Fonts;
use crate::typeset::reading::engine::Reading;
use crate::typeset::reading::page::Wide;
use crate::typeset::style::Line;

fn kitty(width: u16) -> Capabilities {
    Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(width)
    }
}

fn inputs(caps: Capabilities) -> Inputs {
    Inputs {
        reading: Some(Reading {
            pictures: Default::default(),
            glyphs: Default::default(),
            fonts: Rc::new(Fonts::fixture()),
            wide: Wide::Wrap,
            snap: false,
            zoom: 100,
        }),
        ..Inputs::new(caps)
    }
}

/// A raster image of `width` × `height` pixels, all of `colour`.
fn raster(width: u32, height: u32, colour: [u8; 3]) -> Source {
    Source::Raster(RgbaImage::from_pixel(
        width,
        height,
        image::Rgba([colour[0], colour[1], colour[2], 255]),
    ))
}

fn page_id(lines: &[Line]) -> u64 {
    match lines[0].image.as_ref().expect("a row").placement.key {
        PlacedKey::Reading(ReadingKey::Page { page, .. }) => page,
        ref key => panic!("a page's key: {key:?}"),
    }
}

/// The cache of `inputs`.
fn cache(inputs: &Inputs) -> Rc<RefCell<PictureCache>> {
    Rc::clone(&inputs.reading.as_ref().expect("reading mode").pictures)
}

#[test]
fn a_picture_is_scaled_once_for_layouts_that_show_it_alike() {
    let mut inputs = inputs(kitty(80));
    inputs
        .images
        .insert("a.png", Ok(raster(40, 20, [255, 0, 0])));
    let document = parse("Text.\n\n![a](a.png)\n");
    let first = driver::layout(&document, &inputs);
    let cache = cache(&inputs);
    assert_eq!(cache.borrow().scaled(), 1);
    let second = driver::layout(&document, &inputs);
    assert_eq!(cache.borrow().scaled(), 1);
    assert_eq!(cache.borrow().len(), 1);
    // The same pictures: the same page.
    assert_eq!(page_id(&first), page_id(&second));
    // Other pixels under the same key are scaled anew, and the old ones
    // go; so does a picture the next layout does not show.
    inputs
        .images
        .insert("a.png", Ok(raster(40, 20, [0, 0, 255])));
    driver::layout(&document, &inputs);
    assert_eq!(cache.borrow().scaled(), 2);
    assert_eq!(cache.borrow().len(), 1);
    driver::layout(&parse("Nothing.\n"), &inputs);
    assert!(cache.borrow().is_empty());
}

#[test]
fn a_picture_on_an_early_page_goes_from_the_cache_when_the_page_is_let_go() {
    let mut inputs = inputs(kitty(80));
    inputs
        .images
        .insert("a.png", Ok(raster(40, 20, [255, 0, 0])));
    let text = "A paragraph of a long document, with words to wrap.\n\n".repeat(9000);
    let document = parse(&format!("![a](a.png)\n\n{text}"));
    let cache = cache(&inputs);
    let mut laid = driver::begun_measured(driver::Content::Document(&document), 0, &inputs);
    let mut pages = 0;
    // A page at a time, without keeping the first near the view: it is let go
    // once the layout is a page or two beyond it, and its picture with it.
    let mut held = Vec::new();
    while !laid.is_whole() {
        laid.extend(
            driver::Content::Document(&document),
            &inputs,
            pages * 3000 + 1,
        );
        pages += 1;
        held.push(cache.borrow().len());
    }
    assert!(pages > 2, "the document is some pages");
    assert_eq!(held[0], 1, "the picture is held while its page is laid out");
    assert_eq!(held.last(), Some(&0), "and goes with the page: {held:?}");
    assert_eq!(cache.borrow().len(), 0);
    assert_eq!(
        cache.borrow().scaled(),
        1,
        "scaled once, as it was used once"
    );
}

#[test]
fn printing_files_one_by_one_holds_the_pictures_of_the_last_only() {
    let mut inputs = inputs(kitty(80));
    let cache = cache(&inputs);
    for number in 0..4 {
        inputs.images.insert(
            ImageKey::from("a.png").in_document(number),
            Ok(raster(200, 100, [255, 0, 0])),
        );
        let file = crate::typeset::model::File {
            name: format!("{number}.md"),
            document: parse("![a](a.png)\n"),
        };
        driver::file(&file, number, &inputs);
        assert!(
            cache.borrow().len() <= 1,
            "{} after file {number}",
            cache.borrow().len()
        );
    }
}

#[test]
fn a_picture_shown_at_another_size_is_another_entry_and_the_old_size_goes() {
    let mut inputs = inputs(kitty(80));
    inputs
        .images
        .insert("a.png", Ok(raster(1000, 20, [255, 0, 0])));
    let document = parse("![a](a.png)\n");
    driver::layout(&document, &inputs);
    let cache = cache(&inputs);
    // A layout of another width shrinks it to another column.
    inputs.caps.width = 60;
    driver::layout(&document, &inputs);
    assert_eq!(cache.borrow().scaled(), 2);
    assert_eq!(cache.borrow().len(), 1);
}
