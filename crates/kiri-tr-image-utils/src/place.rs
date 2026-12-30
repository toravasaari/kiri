//! Copying and laying pictures over each other.
//!
//! The generic functions of `image::imageops` are compiled in the crate
//! that calls them, so these are the ones kiri calls, for RGBA pictures.

use image::{RgbaImage, imageops};

/// The part of `image` at `x`, `y` of `width` × `height` pixels, as a
/// picture of its own. What of the part lies outside `image` is left out.
pub fn crop(image: &RgbaImage, x: u32, y: u32, width: u32, height: u32) -> RgbaImage {
    imageops::crop_imm(image, x, y, width, height).to_image()
}

/// Copies `top` onto `bottom` at `x`, `y`, replacing the pixels of
/// `bottom` where `top` lies, transparent pixels included. The part of
/// `top` that lies outside `bottom` is left out.
pub fn replace(bottom: &mut RgbaImage, top: &RgbaImage, x: i64, y: i64) {
    imageops::replace(bottom, top, x, y);
}

/// Blends `top` over `bottom` at `x`, `y`, with the alpha of `top`. The part
/// of `top` that lies outside `bottom` is left out.
pub fn overlay(bottom: &mut RgbaImage, top: &RgbaImage, x: i64, y: i64) {
    imageops::overlay(bottom, top, x, y);
}

#[cfg(test)]
mod tests {
    use image::Rgba;

    use super::*;

    #[test]
    fn crop_takes_the_part_at_the_given_place() {
        let mut image = RgbaImage::new(4, 3);
        image.put_pixel(1, 2, Rgba([9, 8, 7, 6]));
        let part = crop(&image, 1, 1, 2, 2);
        assert_eq!((part.width(), part.height()), (2, 2));
        assert_eq!(part.get_pixel(0, 1), &Rgba([9, 8, 7, 6]));
        assert_eq!(part.get_pixel(1, 1), &Rgba([0, 0, 0, 0]));
        let part = crop(&image, 3, 0, 5, 5);
        assert_eq!((part.width(), part.height()), (1, 3));
    }

    #[test]
    fn replace_puts_transparent_pixels_over_the_bottom() {
        let mut bottom = RgbaImage::from_pixel(3, 1, Rgba([1, 2, 3, 255]));
        let top = RgbaImage::from_pixel(2, 1, Rgba([0, 0, 0, 0]));
        replace(&mut bottom, &top, 1, 0);
        assert_eq!(bottom.get_pixel(0, 0), &Rgba([1, 2, 3, 255]));
        assert_eq!(bottom.get_pixel(1, 0), &Rgba([0, 0, 0, 0]));
        assert_eq!(bottom.get_pixel(2, 0), &Rgba([0, 0, 0, 0]));
    }

    #[test]
    fn overlay_blends_by_alpha_and_clips_at_the_edge() {
        let mut bottom = RgbaImage::from_pixel(2, 1, Rgba([0, 0, 0, 255]));
        let top = RgbaImage::from_pixel(2, 1, Rgba([200, 0, 0, 255]));
        overlay(&mut bottom, &top, 1, 0);
        assert_eq!(bottom.get_pixel(0, 0), &Rgba([0, 0, 0, 255]));
        assert_eq!(bottom.get_pixel(1, 0), &Rgba([200, 0, 0, 255]));
        let mut bottom = RgbaImage::from_pixel(2, 1, Rgba([0, 0, 0, 255]));
        overlay(&mut bottom, &top, -5, 0);
        assert_eq!(bottom.get_pixel(0, 0), &Rgba([0, 0, 0, 255]));
    }
}
