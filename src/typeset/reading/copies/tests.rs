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
    Source::Raster(
        (RgbaImage::from_pixel(
            width,
            height,
            image::Rgba([colour[0], colour[1], colour[2], 255]),
        ))
        .into(),
    )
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
    // Other pixels under the same key are scaled anew. The old copy is
    // still held by the layouts above, so it stays until they go.
    inputs
        .images
        .insert("a.png", Ok(raster(40, 20, [0, 0, 255])));
    driver::layout(&document, &inputs);
    assert_eq!(cache.borrow().scaled(), 2);
    assert_eq!(cache.borrow().len(), 2);
    drop((first, second));
    // A picture the next layout does not show stays, spare.
    driver::layout(&parse("Nothing.\n"), &inputs);
    assert_eq!(cache.borrow().len(), 2);
}

#[test]
fn a_picture_on_an_early_page_stays_in_the_cache_as_a_spare_when_the_page_is_let_go() {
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
    // once the layout is a page or two beyond it, and its picture stays,
    // spare, for the budget to let go of.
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
    assert_eq!(held.last(), Some(&1), "and stays, spare: {held:?}");
    assert_eq!(cache.borrow().len(), 1);
    assert_eq!(
        cache.borrow().scaled(),
        1,
        "scaled once, as it was used once"
    );
}

#[test]
fn printing_files_one_by_one_keeps_the_pictures_of_each_as_spares() {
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
        assert_eq!(
            cache.borrow().len(),
            number + 1,
            "after file {number}: the budget lets spares go, not the layout"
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

fn scale(width: u16) -> Scale {
    Scale {
        cell: (10, 20),
        zoom: 100,
        width,
        wide: Wide::Wrap,
    }
}

fn at(name: &str, print: u64, size: (u32, u32)) -> PictureKey {
    (ImageKey::from(name), print, size)
}

/// Scales `key` in `cache` and lets the pixels go, so the copy is spare.
fn spare(cache: &mut PictureCache, key: &PictureKey) {
    drop(cache.get(key.clone(), || RgbaImage::new(key.2.0, key.2.1)));
}

/// The hole of an animation, as the cache holds one.
fn hole() -> RgbaImage {
    RgbaImage::from_pixel(3, 1, image::Rgba([7, 8, 9, 1]))
}

#[test]
fn a_spare_copy_survives_the_next_layout_of_the_same_scale() {
    let mut cache = PictureCache::default();
    cache.begin(scale(80), 0..1);
    let key = at("a.png", 1, (40, 20));
    spare(&mut cache, &key);
    cache.begin(scale(80), 0..1);
    assert_eq!(cache.len(), 1);
    assert!(cache.find(&key).is_some());
    assert_eq!(cache.scaled(), 1);
}

#[test]
fn a_copy_a_layout_holds_is_in_use_and_a_copy_let_go_of_by_all_is_spare() {
    let mut cache = PictureCache::default();
    cache.begin(scale(80), 0..1);
    let key = at("a.png", 1, (40, 20));
    let held = cache.get(key.clone(), || RgbaImage::new(40, 20));
    assert!(cache.weights()[0].in_use);
    assert!(!cache.let_go(&key), "a copy in use is not let go of");
    assert_eq!(cache.len(), 1);
    drop(held);
    assert!(!cache.weights()[0].in_use);
    assert!(cache.let_go(&key));
    assert!(cache.is_empty());
}

#[test]
fn a_new_size_or_print_lets_go_of_the_spare_copies_of_the_picture_only() {
    let mut cache = PictureCache::default();
    cache.begin(scale(80), 0..1);
    let (old, other) = (at("a.png", 1, (40, 20)), at("b.png", 1, (40, 20)));
    let used = at("a.png", 1, (80, 40));
    spare(&mut cache, &old);
    spare(&mut cache, &other);
    let held = cache.get(used.clone(), || RgbaImage::new(80, 40));
    assert_eq!(
        cache.len(),
        2,
        "the old size went, the other picture stayed"
    );
    // A new print: the copy in use stays, the spare one at its size goes.
    spare(&mut cache, &at("a.png", 1, (10, 5)));
    assert_eq!(cache.len(), 3);
    let newer = cache.get(at("a.png", 2, (80, 40)), || RgbaImage::new(80, 40));
    let keys: Vec<_> = cache.weights().into_iter().map(|w| w.key).collect();
    assert!(
        keys.contains(&used),
        "a copy a page uses is never let go of"
    );
    assert!(keys.contains(&other));
    assert!(!keys.contains(&at("a.png", 1, (10, 5))));
    assert_eq!(keys.len(), 3);
    drop((held, newer));
}

#[test]
fn a_new_scale_keeps_the_one_before_and_drops_older_spares() {
    let mut cache = PictureCache::default();
    cache.begin(scale(80), 0..1);
    let (first, second, third) = (
        at("a.png", 1, (40, 20)),
        at("b.png", 1, (40, 20)),
        at("c.png", 1, (40, 20)),
    );
    spare(&mut cache, &first);
    cache.begin(scale(60), 0..1);
    spare(&mut cache, &second);
    assert_eq!(cache.len(), 2, "the scale before stays");
    cache.begin(scale(40), 0..1);
    spare(&mut cache, &third);
    let keys: Vec<_> = cache.weights().into_iter().map(|w| w.key).collect();
    assert!(!keys.contains(&first), "two scales back goes");
    assert!(keys.contains(&second) && keys.contains(&third));
}

#[test]
fn a_hit_in_a_layout_of_another_scale_relabels_the_copy() {
    let mut cache = PictureCache::default();
    cache.begin(scale(80), 0..1);
    let key = at("a.png", 1, (40, 20));
    spare(&mut cache, &key);
    cache.begin(scale(60), 0..1);
    assert!(cache.find(&key).is_some());
    cache.begin(scale(40), 0..1);
    assert_eq!(cache.len(), 1, "of scale 60 now, the one before 40");
    cache.begin(scale(20), 0..1);
    assert!(cache.is_empty());
}

#[test]
fn a_get_in_a_layout_of_another_scale_relabels_the_copy() {
    let mut cache = PictureCache::default();
    cache.begin(scale(80), 0..1);
    let key = at("a.png", 1, (40, 20));
    spare(&mut cache, &key);
    cache.begin(scale(60), 0..1);
    drop(cache.get(key, || unreachable!("held")));
    cache.begin(scale(40), 0..1);
    assert_eq!(cache.len(), 1, "of scale 60 now, the one before 40");
    cache.begin(scale(20), 0..1);
    assert!(cache.is_empty());
}

#[test]
fn a_copy_in_use_stays_whatever_its_scale() {
    let mut cache = PictureCache::default();
    cache.begin(scale(80), 0..1);
    let held = cache.get(at("a.png", 1, (40, 20)), || RgbaImage::new(40, 20));
    cache.begin(scale(60), 0..1);
    cache.begin(scale(40), 0..1);
    assert_eq!(cache.len(), 1);
    drop(held);
}

#[test]
fn a_hole_is_never_found() {
    let mut other = PictureCache::default();
    let holed = at("b.gif", 1, (3, 1));
    drop(other.get(holed.clone(), hole));
    assert!(other.find(&holed).is_none());
    assert!(other.weights()[0].hole);
    assert!(other.weights()[0].missed);
}

#[test]
fn a_miss_is_noted_and_cleared_by_a_scaling_and_by_a_layout_of_its_document() {
    let mut cache = PictureCache::default();
    cache.begin(scale(80), 0..1);
    let key = at("a.png", 1, (40, 20));
    spare(&mut cache, &key);
    assert!(!cache.weights()[0].missed);
    assert!(cache.find(&at("a.png", 1, (80, 40))).is_none());
    assert!(cache.weights()[0].missed, "by the image, whatever the size");
    // A hit does not clear it.
    assert!(cache.find(&key).is_some());
    assert!(cache.weights()[0].missed);
    // A scaling of another picture does not.
    spare(&mut cache, &at("b.png", 1, (4, 2)));
    assert!(cache.weights().iter().any(|weight| weight.missed));
    // A scaling of the picture does.
    spare(&mut cache, &at("a.png", 1, (80, 40)));
    assert!(cache.weights().iter().all(|weight| !weight.missed));
    assert!(cache.find(&at("a.png", 2, (40, 20))).is_none());
    assert!(cache.weights().iter().any(|weight| weight.missed));
    // A layout of other documents keeps it: a kept layout may show the box.
    cache.begin(scale(80), 1..3);
    assert!(cache.weights().iter().any(|weight| weight.missed));
    cache.begin(scale(80), 0..1);
    assert!(cache.weights().iter().all(|weight| !weight.missed));
}

#[test]
fn a_scaling_at_one_size_keeps_the_miss_of_another_size_of_the_same_print() {
    let mut cache = PictureCache::default();
    cache.begin(scale(80), 0..1);
    let (small, large) = (at("a.png", 1, (40, 20)), at("a.png", 1, (80, 40)));
    assert!(cache.find(&small).is_none());
    assert!(cache.find(&large).is_none());
    let held = cache.get(small, || RgbaImage::new(40, 20));
    assert!(cache.weights()[0].missed, "the large size is still to come");
    let other = cache.get(large, || RgbaImage::new(80, 40));
    assert!(cache.weights().iter().all(|weight| !weight.missed));
    drop((held, other));
}

#[test]
fn the_weights_list_each_copy_with_its_bytes() {
    let mut cache = PictureCache::default();
    cache.begin(scale(80), 0..1);
    let (spared, held) = (at("a.png", 1, (40, 20)), at("b.png", 1, (10, 10)));
    spare(&mut cache, &spared);
    let pixels = cache.get(held.clone(), || RgbaImage::new(10, 10));
    let mut weights = cache.weights();
    weights.sort_by_key(|weight| weight.bytes);
    assert_eq!(
        weights,
        vec![
            Weight {
                key: held,
                bytes: 400,
                in_use: true,
                hole: false,
                missed: false,
                earlier: false,
            },
            Weight {
                key: spared,
                bytes: 3200,
                in_use: false,
                hole: false,
                missed: false,
                earlier: false,
            },
        ]
    );
    drop(pixels);
}

#[test]
fn a_copy_of_the_scale_before_is_told_as_earlier() {
    let mut cache = PictureCache::default();
    cache.begin(scale(80), 0..1);
    let (old, new) = (at("a.png", 1, (40, 20)), at("b.png", 1, (10, 10)));
    spare(&mut cache, &old);
    cache.begin(scale(100), 0..1);
    spare(&mut cache, &new);
    let earlier = |cache: &PictureCache, key: &PictureKey| {
        (cache.weights().into_iter())
            .find(|weight| weight.key == *key)
            .map(|weight| weight.earlier)
    };
    assert_eq!(earlier(&cache, &old), Some(true));
    assert_eq!(earlier(&cache, &new), Some(false));
}

#[test]
fn forgetting_a_document_lets_go_of_its_spare_copies() {
    let mut cache = PictureCache::default();
    cache.begin(scale(80), 0..1);
    let mine = (ImageKey::from("a.png").in_document(1), 1, (4, 2));
    let theirs = (ImageKey::from("a.png").in_document(2), 1, (4, 2));
    spare(&mut cache, &mine);
    spare(&mut cache, &theirs);
    cache.forget(1);
    let keys: Vec<_> = cache.weights().into_iter().map(|w| w.key).collect();
    assert_eq!(keys, vec![theirs]);
}
