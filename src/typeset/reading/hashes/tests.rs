use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use image::RgbaImage;

use super::{Named, Shared};
use crate::typeset::caps::Capabilities;
use crate::typeset::color::Color;
use crate::typeset::driver;
use crate::typeset::images::animation::{Animation, Frame, Plays};
use crate::typeset::images::{ImageKey, Images, Placeholder, ReadingKey, Source};
use crate::typeset::inputs::Inputs;
use crate::typeset::parse::parse;
use crate::typeset::reading::Fonts;
use crate::typeset::reading::engine::{Parts, Reading};
use crate::typeset::reading::page::Wide;
use crate::typeset::style::Line;
use crate::typeset::theme::SearchColor;

/// Reading mode in a window `width` cells wide, of cells of 10 × 20 pixels,
/// with `images`.
fn inputs(width: u16, images: Images) -> Inputs {
    Inputs {
        reading: Some(Reading {
            pictures: Default::default(),
            glyphs: Default::default(),
            fonts: Rc::new(Fonts::fixture()),
            wide: Wide::Wrap,
            snap: false,
            zoom: 100,
        }),
        images,
        ..Inputs::new(Capabilities {
            cell_pixels: Some((10, 20)),
            ..Capabilities::kitty(width)
        })
    }
}

/// The page id of the first page `lines` show, and the hash of each of its
/// parts, by their number.
fn parts(lines: &[Line]) -> (u64, Vec<u64>) {
    let mut page = None;
    let mut parts = Vec::new();
    for line in lines {
        let Some(&ReadingKey::Page {
            page: id,
            slice,
            part,
            ..
        }) = line
            .image
            .as_ref()
            .and_then(|row| row.placement.key.reading())
        else {
            continue;
        };
        if *page.get_or_insert(id) == id && parts.len() == slice as usize {
            parts.push(part);
        }
    }
    (page.expect("a page"), parts)
}

/// [`parts`] of `source` laid out with `inputs`.
fn parts_of(source: &str, inputs: &Inputs) -> (u64, Vec<u64>) {
    parts(&driver::layout(&parse(source), inputs))
}

/// A picture of `size` pixels in `colour`.
fn raster((width, height): (u32, u32), colour: [u8; 3]) -> Source {
    let [red, green, blue] = colour;
    Source::Raster(RgbaImage::from_pixel(
        width,
        height,
        image::Rgba([red, green, blue, 255]),
    ))
}

/// A first paragraph, then many paragraphs, so that `last` is in a part
/// far below the first.
fn far_below(first: &str, last: &str) -> String {
    let mut source = format!("{first}\n\n");
    for n in 1..=80 {
        source.push_str(&format!("Paragraph {n}.\n\n"));
    }
    source.push_str(last);
    source
}

/// Images with `key` loading, as room of `rows` rows.
fn loading(key: &str, rows: u16) -> Images {
    let mut images = Images::new();
    images.wait(ImageKey::from(key), Placeholder::Rows(rows));
    images
}

/// Images with `key` as a picture of 40 × 40 pixels in `colour`.
fn with(key: &str, colour: [u8; 3]) -> Images {
    let mut images = Images::new();
    images.insert(key, Ok(raster((40, 40), colour)));
    images
}

#[test]
fn a_part_keeps_its_hash_when_a_picture_far_below_it_comes() {
    let source = far_below("Top.", "![far](far.png)\n");
    let (before, parts_before) = parts_of(&source, &inputs(80, loading("far.png", 3)));
    let (after, parts_after) = parts_of(&source, &inputs(80, with("far.png", [0, 0, 255])));
    assert_ne!(before, after, "the page has a new id");
    assert_eq!(parts_before[0], parts_after[0]);
    assert_ne!(parts_before.last(), parts_after.last());
}

#[test]
fn a_part_whose_text_changes_has_another_hash_and_the_parts_below_keep_theirs() {
    let (_, one) = parts_of(&far_below("Top.", "End.\n"), &inputs(80, Images::new()));
    let (_, other) = parts_of(&far_below("Tip.", "End.\n"), &inputs(80, Images::new()));
    assert_ne!(one[0], other[0]);
    assert_eq!(one.last(), other.last());
}

#[test]
fn a_part_whose_blocks_moved_down_has_another_hash() {
    // The same blocks in the second part, a line lower.
    let first = "Top.";
    let lower = "Top.\n\nOne more.";
    let (_, one) = parts_of(&far_below(first, "End.\n"), &inputs(80, Images::new()));
    let (_, other) = parts_of(&far_below(lower, "End.\n"), &inputs(80, Images::new()));
    assert_ne!(one[1], other[1]);
}

#[test]
fn a_part_whose_picture_has_other_pixels_has_another_hash() {
    let source = far_below("![near](near.png)", "End.\n");
    let (_, red) = parts_of(&source, &inputs(80, with("near.png", [255, 0, 0])));
    let (_, blue) = parts_of(&source, &inputs(80, with("near.png", [0, 0, 255])));
    assert_ne!(red[0], blue[0]);
    assert_eq!(red.last(), blue.last());
}

#[test]
fn a_part_whose_picture_loads_in_other_room_has_another_hash() {
    let source = far_below("![near](near.png)", "End.\n");
    let (_, three) = parts_of(&source, &inputs(80, loading("near.png", 3)));
    let (_, five) = parts_of(&source, &inputs(80, loading("near.png", 5)));
    assert_ne!(three[0], five[0]);
}

#[test]
fn a_part_is_named_by_the_fonts_the_look_and_the_width() {
    let source = far_below("Top.", "End.\n");
    let first = |inputs: &Inputs| parts_of(&source, inputs).1[0];
    let base = first(&inputs(80, Images::new()));
    let mut fonts = inputs(80, Images::new());
    if let Some(reading) = &mut fonts.reading {
        let none = crate::typeset::fonts::Fonts::none();
        reading.fonts = Rc::new(Fonts::new(std::sync::Arc::new(none)));
    }
    assert_ne!(first(&fonts), base);
    let mut look = inputs(80, Images::new());
    look.theme.foreground = Some(Color::Rgb(0x12, 0x34, 0x56));
    assert_ne!(first(&look), base);
    assert_ne!(first(&inputs(60, Images::new())), base);
    assert_eq!(first(&inputs(80, Images::new())), base);
}

#[test]
fn a_part_is_named_by_the_colours_of_a_search_s_marks() {
    let source = far_below("Top.", "End.\n");
    let base = inputs(80, Images::new());
    let mut marked = inputs(80, Images::new());
    marked.theme.search.match_background = SearchColor::Color(Some(Color::Rgb(1, 2, 3)));
    let (page, one) = parts_of(&source, &base);
    let (same, other) = parts_of(&source, &marked);
    // The page's own pixels do not change, but what a part's marks are
    // drawn in does.
    assert_eq!(page, same);
    assert_ne!(one[0], other[0]);
}

/// The hash of the first slice of the first band of the lines of `source`,
/// wide blocks scrolling.
fn first_band(source: &str) -> u64 {
    let mut inputs = inputs(80, Images::new());
    if let Some(reading) = &mut inputs.reading {
        reading.wide = Wide::Scroll;
    }
    let lines = driver::layout(&parse(source), &inputs);
    (lines.iter())
        .find_map(|line| match line.image.as_ref()?.placement.key.reading()? {
            &ReadingKey::Band { part, .. } => Some(part),
            ReadingKey::Page { .. } => None,
        })
        .expect("a band")
}

#[test]
fn a_band_keeps_its_hash_when_a_part_far_below_it_changes_and_not_when_its_code_does() {
    let long = "a".repeat(200);
    let code = format!("```\n{long}\n```");
    let other = format!("```\n{long}b\n```");
    let band = first_band(&far_below(&code, "End.\n"));
    assert_eq!(band, first_band(&far_below(&code, "The end.\n")));
    assert_ne!(band, first_band(&far_below(&other, "End.\n")));
}

/// The first page of `source` laid out with `inputs`, alone, so that a test
/// can change one input of its hashes.
fn page_of(source: &str, inputs: &Inputs) -> Parts {
    let lines = driver::layout(&parse(source), inputs);
    let parts = (lines.iter())
        .find_map(|line| line.image.as_ref()?.page.clone())
        .expect("a page");
    drop(lines);
    Rc::into_inner(parts).expect("nothing else holds the page")
}

/// The hashes of `parts`, its animations from `images`, with the same
/// blocks and shared inputs each time.
fn named(parts: &Parts, images: &Images) -> Named {
    let fonts = Fonts::fixture();
    let shared = Shared {
        fonts: &fonts,
        look: String::new(),
        sizes: (800.0, (10, 20), 80),
        wide: Wide::Wrap,
        snap: false,
        theme: &None,
        margin: None,
        open: [None, None],
    };
    let blocks = vec![0_u8; parts.page.blocks.len()];
    Named::of(parts, &blocks, &shared, images)
}

#[test]
fn a_part_drawn_at_other_columns_has_another_hash() {
    let mut parts = page_of("Top.\n", &inputs(80, Images::new()));
    let base = named(&parts, &Images::new()).part(0);
    assert_ne!(parts.columns_of(0), 40);
    parts.part_columns = vec![40];
    assert_ne!(named(&parts, &Images::new()).part(0), base);
}

#[test]
fn a_part_with_an_animation_in_it_has_another_hash_than_with_the_picture_still() {
    let frame = Frame {
        image: RgbaImage::from_pixel(20, 20, image::Rgba([255, 0, 0, 255])),
        gap: Duration::from_millis(100),
    };
    let animation = Arc::new(Animation {
        frames: vec![frame; 2],
        plays: Plays::Forever,
        over_budget: false,
    });
    let animated = || {
        let mut images = Images::new();
        images.insert("a.gif", Ok(Source::Animated(Arc::clone(&animation))));
        images
    };
    let images = animated();
    let parts = page_of("![a](a.gif)\n", &inputs(80, animated()));
    // The same page, its picture played or not.
    assert_eq!(parts.animated(&images).len(), 1);
    assert_ne!(
        named(&parts, &images).part(0),
        named(&parts, &Images::new()).part(0)
    );
}

/// The page of a code block too wide for the area, scrolling.
fn banded() -> Parts {
    let mut inputs = inputs(80, Images::new());
    if let Some(reading) = &mut inputs.reading {
        reading.wide = Wide::Scroll;
    }
    let code = format!("```\n{}\n```\n", "a".repeat(200));
    page_of(&code, &inputs)
}

#[test]
fn a_band_that_goes_on_from_the_one_before_has_another_hash() {
    let mut parts = banded();
    let base = named(&parts, &Images::new()).band(0, 0);
    parts.page.bands[0].continues = !parts.page.bands[0].continues;
    assert_ne!(named(&parts, &Images::new()).band(0, 0), base);
}

#[test]
fn a_band_of_another_width_has_another_hash() {
    let mut parts = banded();
    let base = named(&parts, &Images::new()).band(0, 0);
    parts.page.bands[0].width += 10.0;
    assert_ne!(named(&parts, &Images::new()).band(0, 0), base);
}
