use super::*;

#[test]
fn the_palette_is_the_cube_then_the_greys() {
    assert_eq!(palette_rgb(16), [0, 0, 0]);
    assert_eq!(palette_rgb(17), [0, 0, 95]);
    assert_eq!(palette_rgb(59), [95, 95, 95]);
    assert_eq!(palette_rgb(196), [255, 0, 0]);
    assert_eq!(palette_rgb(231), [255, 255, 255]);
    assert_eq!(palette_rgb(232), [8, 8, 8]);
    assert_eq!(palette_rgb(255), [238, 238, 238]);
}

#[test]
fn every_entry_is_its_own_nearest() {
    for index in 16..=255u8 {
        let rgb = palette_rgb(index);
        let found = nearest_256(rgb);
        // A grey of the cube is also a grey of the ramp: either will do.
        assert_eq!(palette_rgb(found), rgb, "entry {index}");
    }
}

#[test]
fn the_codes_of_the_palette_and_of_rgb() {
    assert_eq!(index_code(4, 30), "34");
    assert_eq!(index_code(8, 30), "90");
    assert_eq!(index_code(15, 40), "107");
    assert_eq!(index_code(200, 40), "48;5;200");
    assert_eq!(rgb_code([1, 2, 3], 30, true), "38;2;1;2;3");
    assert_eq!(rgb_code([255, 0, 0], 40, false), "48;5;196");
}

#[test]
fn every_grey_gets_the_nearest_entry() {
    for v in 0..=255u8 {
        let found = palette_rgb(nearest_256([v, v, v]));
        let best = (16..=255u8)
            .map(|i| palette_rgb(i))
            .map(|p| (i32::from(p[0]) - i32::from(v)).pow(2) * 3)
            .min()
            .unwrap();
        let got = (i32::from(found[0]) - i32::from(v)).pow(2) * 3;
        assert_eq!(got, best, "grey {v}");
    }
}

#[test]
fn the_palette_is_the_one_of_the_text_colours() {
    use crate::typeset::color::Color;
    for index in 16..=255u8 {
        let Color::Rgb(r, g, b) = Color::xterm(index) else {
            panic!("entry {index} is not rgb");
        };
        assert_eq!(palette_rgb(index), [r, g, b], "entry {index}");
    }
}
