use image::Rgba;

use super::*;

const CELL: (u16, u16) = (10, 20);

fn pixel(rgb: &[u8], width: usize, x: usize, y: usize) -> [u8; 3] {
    let i = (y * width + x) * 3;
    [rgb[i], rgb[i + 1], rgb[i + 2]]
}

#[test]
fn a_picture_is_resampled_to_eight_by_sixteen_pixels_a_cell() {
    let image = RgbaImage::from_fn(20, 40, |_, y| match y < 20 {
        true => Rgba([200, 0, 0, 255]),
        false => Rgba([0, 0, 200, 255]),
    });
    let (cols, rows, rgb) = resample(&image, CELL, [9, 9, 9]);
    assert_eq!((cols, rows), (2, 2));
    assert_eq!(rgb.len(), 2 * 8 * 2 * 16 * 3);
    // 10 by 20 pixels to 8 by 16: a flat colour stays as it is.
    assert_eq!(pixel(&rgb, 16, 0, 0), [200, 0, 0]);
    assert_eq!(pixel(&rgb, 16, 15, 15), [200, 0, 0]);
    assert_eq!(pixel(&rgb, 16, 0, 16), [0, 0, 200]);
    assert_eq!(pixel(&rgb, 16, 15, 31), [0, 0, 200]);
}

#[test]
fn a_pixel_is_the_mean_of_the_pixels_under_it() {
    // 16 by 32 pixels to 8 by 16: two source pixels across and two down
    // under each. Black and white columns average to grey.
    let image = RgbaImage::from_fn(16, 32, |x, _| match x % 2 {
        0 => Rgba([0, 0, 0, 255]),
        _ => Rgba([255, 255, 255, 255]),
    });
    let (_, _, rgb) = resample(&image, (16, 32), [0, 0, 0]);
    assert_eq!(pixel(&rgb, 8, 0, 0), [128, 128, 128]);
    assert_eq!(pixel(&rgb, 8, 7, 15), [128, 128, 128]);
}

#[test]
fn a_pixel_over_an_edge_takes_the_part_that_lies_under_it() {
    // 10 pixels across to 8: dest pixel 0 covers 1.25 source pixels, the
    // first white and a quarter of the second black.
    let image = RgbaImage::from_fn(10, 20, |x, _| match x {
        0 => Rgba([255, 255, 255, 255]),
        _ => Rgba([0, 0, 0, 255]),
    });
    let (_, _, rgb) = resample(&image, CELL, [0, 0, 0]);
    assert_eq!(pixel(&rgb, 8, 0, 0), [204, 204, 204]);
    assert_eq!(pixel(&rgb, 8, 1, 0), [0, 0, 0]);
}

#[test]
fn transparent_pixels_take_the_colour_under_the_picture_by_their_alpha() {
    let image = RgbaImage::from_fn(10, 20, |x, _| match x < 5 {
        true => Rgba([255, 0, 0, 0]),
        false => Rgba([200, 0, 0, 128]),
    });
    let (_, _, rgb) = resample(&image, CELL, [0, 0, 100]);
    assert_eq!(pixel(&rgb, 8, 0, 0), [0, 0, 100]);
    // 200 at alpha 128 over 0: 100; the blue is what is left of 100.
    assert_eq!(pixel(&rgb, 8, 7, 0), [100, 0, 50]);
}

#[test]
fn a_picture_that_is_not_whole_cells_is_cut_into_cells_that_cover_it() {
    let image = RgbaImage::from_pixel(25, 30, Rgba([1, 2, 3, 255]));
    let (cols, rows, rgb) = resample(&image, CELL, [0, 0, 0]);
    assert_eq!((cols, rows), (3, 2));
    assert_eq!(pixel(&rgb, 24, 23, 31), [1, 2, 3]);
}

#[test]
fn an_empty_picture_has_no_cells() {
    let image = RgbaImage::new(0, 0);
    let (cols, rows, rgb) = resample(&image, CELL, [0, 0, 0]);
    assert_eq!((cols, rows, rgb.len()), (0, 0, 0));
}

#[test]
fn the_look_decides_the_colours_of_the_cells() {
    use crate::present::blocks::Ink;
    let image = RgbaImage::from_pixel(10, 20, Rgba([200, 30, 30, 255]));
    let look = |depth| Look {
        set: Set::ALL,
        depth,
        palette: Palette16::tango(),
    };
    let ink = |depth| {
        Prepared::new(&image, CELL, [0, 0, 0], &look(depth))
            .cell(0, 0)
            .unwrap()
            .bg
    };
    assert_eq!(ink(Depth::True), Ink::Rgb([200, 30, 30]));
    assert!(
        matches!(ink(Depth::C256), Ink::Index(16..=255)),
        "{:?}",
        ink(Depth::C256)
    );
    assert!(
        matches!(ink(Depth::C16), Ink::Index(0..=15)),
        "{:?}",
        ink(Depth::C16)
    );
}

#[test]
fn the_look_decides_the_colours_of_grey_and_mono_too() {
    use crate::present::blocks::Ink;
    let image = RgbaImage::from_pixel(10, 20, Rgba([200, 30, 30, 255]));
    let look = |depth| Look {
        set: Set::ALL,
        depth,
        palette: Palette16::tango(),
    };
    let cell = |depth| {
        Prepared::new(&image, CELL, [0, 0, 0], &look(depth))
            .cell(0, 0)
            .unwrap()
    };
    let grey = cell(Depth::Gray);
    assert!(matches!(grey.bg, Ink::Index(16 | 231..=255)), "{grey:?}");
    let mono = cell(Depth::Mono);
    assert!(
        matches!(mono.bg, Ink::Fg | Ink::Default) && matches!(mono.fg, Ink::Fg | Ink::Default),
        "{mono:?}"
    );
}

#[test]
fn cells_past_the_picture_are_none() {
    let image = RgbaImage::from_pixel(20, 20, Rgba([1, 2, 3, 255]));
    let look = Look {
        set: Set::ALL,
        depth: Depth::True,
        palette: Palette16::tango(),
    };
    let prepared = Prepared::new(&image, CELL, [0, 0, 0], &look);
    assert!(prepared.cell(0, 1).is_some());
    assert!(prepared.cell(0, 2).is_none());
    assert!(prepared.cell(1, 0).is_none());
    assert!(prepared.weight() > 0);
}
