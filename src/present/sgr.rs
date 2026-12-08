//! The SGR code of a colour and the 256-colour palette it is written in, for
//! text and for block pictures alike.

use crate::typeset::color::grey_level;

/// The six levels of one channel in the 256 palette's colour cube.
const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];

/// The colour of entry `index` of the 256 palette from 16 on: the colour
/// cube, then the 24 greys. The first 16 follow the terminal's theme, so
/// they have no colour here.
pub fn palette_rgb(index: u8) -> [u8; 3] {
    debug_assert!(index >= 16, "entries below 16 follow the theme");
    if index < 232 {
        let cube = index - 16;
        let level = |step: u8| LEVELS[usize::from(step)];
        [level(cube / 36), level(cube / 6 % 6), level(cube % 6)]
    } else {
        let grey = grey_level(index);
        [grey; 3]
    }
}

/// Nearest entry of the 256-colour palette, from the 6×6×6 colour cube or
/// the grey ramp. The first 16 entries are skipped: they follow the theme.
pub fn nearest_256([r, g, b]: [u8; 3]) -> u8 {
    let nearest_level = |v: u8| {
        (0..LEVELS.len())
            .min_by_key(|&i| (i32::from(LEVELS[i]) - i32::from(v)).abs())
            .expect("LEVELS is not empty")
    };
    let distance = |(r2, g2, b2): (i32, i32, i32)| {
        let (r, g, b) = (i32::from(r), i32::from(g), i32::from(b));
        (r - r2).pow(2) + (g - g2).pow(2) + (b - b2).pow(2)
    };

    let (ri, gi, bi) = (nearest_level(r), nearest_level(g), nearest_level(b));
    let cube = (
        i32::from(LEVELS[ri]),
        i32::from(LEVELS[gi]),
        i32::from(LEVELS[bi]),
    );
    let average = (i32::from(r) + i32::from(g) + i32::from(b)) / 3;
    // Rounded, not cut off: the grey nearest the average.
    let grey_index = ((average - 3) / 10).clamp(0, 23);
    let grey_value = i32::from(grey_level(232 + grey_index as u8));

    if distance((grey_value, grey_value, grey_value)) < distance(cube) {
        232 + grey_index as u8
    } else {
        16 + 36 * ri as u8 + 6 * gi as u8 + bi as u8
    }
}

/// Nearest entry of the grey palette, black (16), white (231) and the 24
/// greys (232 to 255), by the distance of the colours: the grey nearest the
/// average of the three channels.
pub fn nearest_grey(rgb: [u8; 3]) -> u8 {
    let distance = |index: u8| {
        let grey = palette_rgb(index);
        let d = |k: usize| (i32::from(rgb[k]) - i32::from(grey[k])).pow(2);
        d(0) + d(1) + d(2)
    };
    // The first of equals wins: black, then white, then the ramp.
    [16, 231]
        .into_iter()
        .chain(232..=255)
        .min_by_key(|&index| distance(index))
        .expect("the palette has greys")
}

/// The SGR code that sets entry `index` of the palette as the foreground
/// (`base` 30) or the background (`base` 40): a short code for the first 16,
/// `38;5;n` for the rest.
pub fn index_code(index: u8, base: u8) -> String {
    match index {
        0..=7 => (base + index).to_string(),
        8..=15 => (base + 60 + index - 8).to_string(),
        _ => format!("{};5;{index}", base + 8),
    }
}

/// The SGR code that sets an RGB colour, as itself in `truecolor` and as the
/// nearest entry of the 256 palette otherwise.
pub fn rgb_code(rgb: [u8; 3], base: u8, truecolor: bool) -> String {
    let [r, g, b] = rgb;
    match truecolor {
        true => format!("{};2;{r};{g};{b}", base + 8),
        false => format!("{};5;{}", base + 8, nearest_256(rgb)),
    }
}

#[cfg(test)]
mod tests;
