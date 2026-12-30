//! Premultiplied pixels, as tiny-skia holds them, turned back into straight
//! colours on plain bytes.

use tiny_skia::PremultipliedColorU8;

/// Demultiplies premultiplied RGBA `bytes` in place, the same as
/// `Pixmap::take_demultiplied`, but two pixels at a time. Most of a canvas is
/// clear or opaque, and neither needs the division: a clear pixel demultiplies
/// to zero, and an opaque one to itself. Only a pair with a translucent pixel
/// in it goes through `demultiply`.
///
/// # Panics
///
/// If `bytes` does not hold whole pixels, four bytes each.
pub fn demultiply_in_place(bytes: &mut [u8]) {
    assert_eq!(bytes.len() % 4, 0, "whole RGBA pixels");
    let (pairs, rest) = bytes.as_chunks_mut::<8>();
    for pair in pairs {
        let clear = pair.iter().all(|&byte| byte == 0);
        let opaque = pair[3] == 255 && pair[7] == 255;
        if !clear && !opaque {
            for pixel in pair.as_chunks_mut::<4>().0 {
                demultiply_pixel(pixel);
            }
        }
    }
    for pixel in rest.as_chunks_mut::<4>().0 {
        demultiply_pixel(pixel);
    }
}

/// One premultiplied RGBA pixel, demultiplied in place. The canvas holds
/// only colours no brighter than their alpha; one that was would be held to
/// its alpha, so that a canvas never panics over it.
fn demultiply_pixel(pixel: &mut [u8; 4]) {
    let alpha = pixel[3];
    if alpha == 255 {
        return;
    }
    let color = PremultipliedColorU8::from_rgba(
        pixel[0].min(alpha),
        pixel[1].min(alpha),
        pixel[2].min(alpha),
        alpha,
    )
    .expect("colours held to the alpha are at most the alpha")
    .demultiply();
    *pixel = [color.red(), color.green(), color.blue(), color.alpha()];
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_translucent_pixel_is_demultiplied_and_the_others_kept() {
        let mut bytes = [0, 0, 0, 0, 40, 60, 100, 128, 10, 20, 30, 255];
        demultiply_in_place(&mut bytes);
        assert_eq!(bytes[..4], [0, 0, 0, 0]);
        assert_eq!(bytes[8..], [10, 20, 30, 255]);
        assert_eq!(bytes[4..8], [80, 120, 199, 128]);
    }

    #[test]
    fn a_colour_brighter_than_its_alpha_is_held_to_it() {
        let mut bytes = [200, 0, 0, 100];
        demultiply_in_place(&mut bytes);
        assert_eq!(bytes, [255, 0, 0, 100]);
    }

    #[test]
    #[should_panic(expected = "whole RGBA pixels")]
    fn bytes_that_are_no_whole_pixels_panic() {
        demultiply_in_place(&mut [0, 0, 0]);
    }
}
