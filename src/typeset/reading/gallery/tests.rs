use std::cell::RefCell;
use std::sync::Arc;

use super::*;
use crate::typeset::caps::Capabilities;
use crate::typeset::driver;
use crate::typeset::images::Measured;
use crate::typeset::images::animation::{Animation, Frame, Plays};
use crate::typeset::images::size::{Placement, Unit};
use crate::typeset::inputs::Inputs;
use crate::typeset::parse::parse;
use crate::typeset::reading::Fonts;
use crate::typeset::reading::copies::PictureCache;
use crate::typeset::reading::page::Wide;
use crate::typeset::style::Line;

/// Reading mode in a window 80 cells of 10 × 20 pixels wide.
fn inputs() -> Inputs {
    Inputs {
        reading: Some(Reading {
            pictures: Default::default(),
            glyphs: Default::default(),
            fonts: Rc::new(Fonts::fixture()),
            wide: Wide::Wrap,
            snap: false,
            zoom: 100,
        }),
        ..Inputs::new(Capabilities {
            cell_pixels: Some((10, 20)),
            ..Capabilities::kitty(80)
        })
    }
}

/// A raster image of 400 × 300 pixels, all of `colour`.
fn raster(colour: [u8; 3]) -> Source {
    let [red, green, blue] = colour;
    Source::Raster(RgbaImage::from_pixel(
        400,
        300,
        image::Rgba([red, green, blue, 255]),
    ))
}

/// An animation of two frames of 20 × 20 pixels.
fn animation() -> Source {
    let frame = Frame {
        image: RgbaImage::from_pixel(20, 20, image::Rgba([255, 0, 0, 255])),
        gap: std::time::Duration::from_millis(100),
    };
    Source::Animated(Arc::new(Animation {
        frames: vec![frame; 2],
        plays: Plays::Forever,
        over_budget: false,
    }))
}

fn cache(inputs: &Inputs) -> Rc<RefCell<PictureCache>> {
    Rc::clone(&inputs.reading.as_ref().expect("reading mode").pictures)
}

/// The picture the gallery of `inputs` gives for the image `url` of the
/// document 0, in a room `width` pixels wide.
fn picture(inputs: &Inputs, url: &str, width: f32) -> Picture {
    let gallery = Gallery {
        images: &inputs.images,
        document: 0,
        diagrams: 0,
        cell: (10, 20),
        inline_errors: false,
        reading: inputs.reading.as_ref().expect("reading mode"),
    };
    let image = model::Image {
        url: url.to_owned(),
        alt: Vec::new(),
        width: None,
        height: None,
    };
    gallery.image(&image, (width, 2000.0))
}

/// What a picture that is ready is: its pixels' id and size, its name, and
/// whether it stands in while the real one loads; `None` for a box.
fn ready(picture: &Picture) -> Option<(u64, (u32, u32), u64, bool)> {
    match picture {
        Picture::Ready {
            pixels,
            id,
            name,
            loading,
            ..
        } => Some((*id, pixels.dimensions(), *name, *loading)),
        Picture::Loading { .. } => None,
        _ => panic!("a picture or its box"),
    }
}

/// The size of the box of a picture that is not there.
fn boxed(picture: &Picture) -> (u32, u32) {
    match picture {
        Picture::Loading { width, height, .. } => (*width, *height),
        _ => panic!("a box"),
    }
}

/// What the lines of a layout show: the placement of each row, with the
/// page and the hashes of its parts in its key, and its rows and columns;
/// whether a band says a picture loads; and the first part's pixels.
type Shown = (Vec<(Placement, u16, (u16, u16))>, bool, RgbaImage);

fn shown(lines: &[Line]) -> Shown {
    let rows = (lines.iter())
        .map(|line| {
            let row = line.image.as_deref().expect("a page's row");
            let columns = (row.columns.start, row.columns.end);
            ((*row.placement).clone(), row.row, columns)
        })
        .collect();
    let first = lines[0].image.as_ref().expect("a page's row");
    let pixels = first.page.as_ref().expect("a page").draw(0, None);
    (
        rows,
        lines.iter().any(|line| line.loading.is_some()),
        pixels,
    )
}

/// Lays out `source` with `inputs`, the lines let go of at once, so that
/// the copies of its pictures are spare.
fn laid(source: &str, inputs: &Inputs) -> Shown {
    shown(&driver::layout(&parse(source), inputs))
}

fn missed(inputs: &Inputs, url: &str) -> bool {
    let key = ImageKey::from(url);
    (cache(inputs).borrow().weights().iter()).any(|weight| weight.key.0 == key && weight.missed)
}

const ONE: &str = "Above\n\n![a](a.png)\n\nBelow\n";

#[test]
fn a_picture_let_go_of_with_its_copy_lays_out_as_it_did_decoded() {
    let mut inputs = inputs();
    let key = ImageKey::from("a.png");
    inputs.images.insert(key.clone(), Ok(raster([255, 0, 0])));
    let decoded = ready(&picture(&inputs, "a.png", 800.0)).expect("drawn");
    let held = laid(ONE, &inputs);
    let scaled = cache(&inputs).borrow().scaled();
    assert!(inputs.images.evict(&key).is_some());
    // The same pixels, id and name, and nothing stands in.
    assert_eq!(ready(&picture(&inputs, "a.png", 800.0)), Some(decoded));
    assert!(!decoded.3);
    // The same rows, the same page and parts, the same pixels, no band.
    let evicted = laid(ONE, &inputs);
    assert_eq!(evicted.0, held.0);
    assert!(!held.1 && !evicted.1);
    assert!(evicted.2 == held.2, "the pixels of the copy");
    assert_eq!(cache(&inputs).borrow().scaled(), scaled, "nothing scaled");
    assert!(!missed(&inputs, "a.png"));
}

#[test]
fn at_another_size_a_picture_let_go_of_is_a_box_and_its_image_is_missed() {
    let mut inputs = inputs();
    let key = ImageKey::from("a.png");
    inputs.images.insert(key.clone(), Ok(raster([255, 0, 0])));
    let decoded = ready(&picture(&inputs, "a.png", 800.0)).expect("drawn");
    assert_eq!(decoded.1, (400, 300));
    inputs.images.evict(&key);
    // Shrunk to a narrower room: no copy of that size, so a box of it.
    assert_eq!(boxed(&picture(&inputs, "a.png", 200.0)), (200, 150));
    assert!(missed(&inputs, "a.png"));
    // The copy at its own size is found, and the miss stays: the other
    // size is still to be read.
    assert_eq!(ready(&picture(&inputs, "a.png", 800.0)), Some(decoded));
    assert!(missed(&inputs, "a.png"));
    // Read again, it is scaled at the new size, which clears the miss.
    inputs.images.came(key, Ok(raster([255, 0, 0])));
    assert!(ready(&picture(&inputs, "a.png", 200.0)).is_some());
    assert!(!missed(&inputs, "a.png"));
}

#[test]
fn a_picture_shown_at_two_sizes_keeps_both_copies_and_is_laid_out_from_them() {
    let mut inputs = inputs();
    let key = ImageKey::from("a.png");
    inputs.images.insert(key.clone(), Ok(raster([255, 0, 0])));
    let source = "![a](a.png)\n\n<img src=\"a.png\" width=\"120\">\n";
    let held = laid(source, &inputs);
    assert_eq!(cache(&inputs).borrow().scaled(), 2);
    assert_eq!(cache(&inputs).borrow().len(), 2);
    inputs.images.evict(&key);
    let evicted = laid(source, &inputs);
    assert_eq!(evicted.0, held.0);
    assert!(!evicted.1, "no box");
    assert!(evicted.2 == held.2);
    assert_eq!(cache(&inputs).borrow().scaled(), 2);
    assert_eq!(cache(&inputs).borrow().len(), 2);
}

#[test]
fn an_animation_let_go_of_shows_its_box_and_is_missed() {
    let mut inputs = inputs();
    let key = ImageKey::from("a.gif");
    inputs.images.insert(key.clone(), Ok(animation()));
    assert!(ready(&picture(&inputs, "a.gif", 800.0)).is_some());
    let source = "Above\n\n![a](a.gif)\n\nBelow\n";
    assert!(!laid(source, &inputs).1);
    inputs.images.evict(&key);
    // The cache holds the hole, which is no picture to show.
    assert_eq!(boxed(&picture(&inputs, "a.gif", 800.0)), (20, 20));
    assert!(missed(&inputs, "a.gif"));
    assert!(laid(source, &inputs).1, "a band over its box");
}

#[test]
fn an_image_file_changed_while_let_go_of_shows_its_new_pixels() {
    let mut inputs = inputs();
    let key = ImageKey::from("a.png");
    inputs.images.insert(key.clone(), Ok(raster([255, 0, 0])));
    let red = laid(ONE, &inputs);
    inputs.images.evict(&key);
    // A reload takes the changed file out and measures it again: the
    // measure knows no print, so the copy of the old pixels is not found.
    inputs.images.remove(&key);
    let measured = Measured {
        size: (400, 300),
        unit: Unit::Pixel,
        bytes: 400 * 300 * 4,
        print: None,
    };
    inputs.images.sized(key.clone(), measured);
    let measured = laid(ONE, &inputs);
    assert!(measured.1, "a box while it is read");
    assert!(measured.2 != red.2);
    // Read, it shows its new pixels.
    inputs.images.came(key, Ok(raster([0, 0, 255])));
    let blue = laid(ONE, &inputs);
    assert!(!blue.1);
    assert!(blue.2.pixels().any(|pixel| pixel.0[..3] == [0, 0, 255]));
    assert!(!blue.2.pixels().any(|pixel| pixel.0[..3] == [255, 0, 0]));
}

#[test]
fn other_pixels_read_in_place_of_those_let_go_of_show_with_no_copy_of_the_old() {
    // Without a reload's measure between: the pixels let go of and the new
    // ones are of the same size, so only their print tells the copies apart.
    let mut inputs = inputs();
    let key = ImageKey::from("a.png");
    inputs.images.insert(key.clone(), Ok(raster([255, 0, 0])));
    let red = laid(ONE, &inputs);
    let old = inputs.images.print(&key).expect("a print");
    inputs.images.evict(&key);
    inputs.images.came(key.clone(), Ok(raster([0, 0, 255])));
    let blue = laid(ONE, &inputs);
    assert!(!blue.1);
    assert!(blue.2 != red.2);
    assert!(blue.2.pixels().any(|pixel| pixel.0[..3] == [0, 0, 255]));
    assert!(!blue.2.pixels().any(|pixel| pixel.0[..3] == [255, 0, 0]));
    let prints: Vec<u64> = (cache(&inputs).borrow().weights().iter())
        .map(|weight| weight.key.1)
        .collect();
    assert!(!prints.is_empty() && !prints.contains(&old), "{prints:?}");
}
