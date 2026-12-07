//! Tests of the block encoder on small synthetic pictures, from the picture
//! to the cells.

use super::colour::{Ink, Palette16};
use super::encode::{palette16, palette256, truecolour};
use super::symbols::{Group, Set, candidates};
use super::{Cell, Grid, H, Sample, W};

/// A picture of `cols` by `rows` cells, each pixel from `f(x, y)` with x
/// and y counted over the whole picture.
fn picture(cols: usize, rows: usize, f: impl Fn(usize, usize) -> [u8; 3]) -> Vec<u8> {
    let mut out = vec![];
    for y in 0..rows * H {
        for x in 0..cols * W {
            out.extend(f(x, y));
        }
    }
    out
}

fn grid_of(cols: usize, rows: usize, rgb: &[u8], set: Set) -> Grid {
    truecolour(&Sample::new(cols, rows, rgb), set)
}

fn rgb(c: [u8; 3]) -> Ink {
    Ink::Rgb(c)
}

/// Whether `ch` is one of the candidates of `set`.
fn in_set(ch: char, set: Set) -> bool {
    candidates(set).iter().any(|s| s.ch == ch)
}

#[test]
fn a_flat_colour_is_one_cell_of_equal_colours() {
    let px = picture(1, 1, |_, _| [200, 100, 50]);
    let g = grid_of(1, 1, &px, Set::ALL);
    assert_eq!(g.cells.len(), 1);
    let c = g.cells[0];
    assert_eq!(
        (c.fg, c.bg),
        (rgb([200, 100, 50]), rgb([200, 100, 50])),
        "cell {c:?}"
    );
}

#[test]
fn a_half_and_half_cell_is_the_upper_half_block() {
    let px = picture(1, 1, |_, y| {
        if y < H / 2 {
            [200, 30, 30]
        } else {
            [30, 30, 200]
        }
    });
    let g = grid_of(1, 1, &px, Set::ALL);
    assert_eq!(
        g.cells[0],
        Cell {
            ch: '▀',
            fg: rgb([200, 30, 30]),
            bg: rgb([30, 30, 200])
        },
        "cell {:?}",
        g.cells[0]
    );
}

/// Upper right of the cell light, lower left dark: a diagonal from the
/// upper left corner to the lower right one.
fn diagonal(x: usize, y: usize) -> [u8; 3] {
    let ux = ((x % W) as f32 + 0.5) / W as f32;
    let uy = ((y % H) as f32 + 0.5) / H as f32;
    if ux > uy {
        [240, 240, 240]
    } else {
        [20, 20, 20]
    }
}

#[test]
fn a_diagonal_takes_a_wedge_when_the_set_has_wedges() {
    let px = picture(1, 1, diagonal);
    let c = grid_of(1, 1, &px, Set::of(&[Group::Wedge])).cells[0];
    assert!(
        c.ch != ' ' && in_set(c.ch, Set::of(&[Group::Wedge])),
        "{c:?} is not a wedge"
    );
    assert!(matches!(c.ch, '◥' | '◣'), "{c:?}: the diagonal's own wedge");
}

#[test]
fn a_diagonal_takes_a_quadrant_when_the_set_has_no_wedges() {
    let px = picture(1, 1, diagonal);
    let c = grid_of(1, 1, &px, Set::of(&[Group::Quad])).cells[0];
    assert!(
        c.ch != ' ' && in_set(c.ch, Set::of(&[Group::Quad])),
        "{c:?} is not a quadrant"
    );
}

#[test]
fn the_set_restricts_which_characters_appear() {
    let px = picture(3, 2, |x, y| {
        [(x * 40) as u8, (y * 60) as u8, ((x + y) * 9) as u8]
    });
    let g = grid_of(3, 2, &px, Set::of(&[Group::Half]));
    for c in &g.cells {
        assert!(matches!(c.ch, ' ' | '▀' | '▄'), "{c:?} is not a half block");
    }
}

#[test]
fn a_flat_red_in_256_colours_is_the_cube_s_pure_red() {
    let px = picture(1, 1, |_, _| [255, 0, 0]);
    let c = palette256(&Sample::new(1, 1, &px), Set::ALL).cells[0];
    assert_eq!(
        (c.fg, c.bg),
        (Ink::Index(196), Ink::Index(196)),
        "cell {c:?}"
    );
}

/// A picture three cells across and two down: one pixel is `((x * 23 + y * 5) % 256, (x * 7 + y * 31) % 256,
/// (x * x + 3 * y) % 256)`.
fn p1(x: usize, y: usize) -> [u8; 3] {
    [
        ((x * 23 + y * 5) % 256) as u8,
        ((x * 7 + y * 31) % 256) as u8,
        ((x * x + 3 * y) % 256) as u8,
    ]
}

/// A picture two cells square: stripes that cut across the cell borders.
fn p2(x: usize, y: usize) -> [u8; 3] {
    if (x * 3 + y * 2) % 40 < 20 {
        [220, 40, 40]
    } else {
        [30, 60, 200]
    }
}

/// Expected cells, from the experiment these presets were ported from (a
/// throwaway crate outside the tree). Its binary rendered the pictures
/// above, written as PNG at the cell size, with `--srgb-resize --filter
/// nearest` so that the picture is not changed, and its ANSI output was read
/// back into cells:
///   blocks render p1.png --cols 3 --set half+quad+eighths+sextant+wedge+octant --colors true --srgb-resize --filter nearest --ansi p1-true.ansi
/// with `--colors 256 --quant after` for the 256 cells, and `p2.png --cols 2`
/// for the stripes.
#[test]
fn the_truecolour_cells_are_the_experiment_s() {
    let px = picture(3, 2, p1);
    let want = [
        Cell {
            ch: '𜴪',
            fg: Ink::Rgb([108, 75, 34]),
            bg: Ink::Rgb([128, 179, 46]),
        },
        Cell {
            ch: '🭅',
            fg: Ink::Rgb([73, 132, 169]),
            bg: Ink::Rgb([220, 129, 94]),
        },
        Cell {
            ch: '𜵊',
            fg: Ink::Rgb([174, 141, 89]),
            bg: Ink::Rgb([78, 104, 140]),
        },
        Cell {
            ch: '🭉',
            fg: Ink::Rgb([50, 155, 123]),
            bg: Ink::Rgb([170, 121, 81]),
        },
        Cell {
            ch: '▊',
            fg: Ink::Rgb([103, 130, 176]),
            bg: Ink::Rgb([195, 126, 57]),
        },
        Cell {
            ch: '🭃',
            fg: Ink::Rgb([85, 128, 127]),
            bg: Ink::Rgb([215, 134, 86]),
        },
    ];
    assert_eq!(grid_of(3, 2, &px, Set::ALL).cells, want);
}

#[test]
fn the_256_cells_are_the_experiment_s() {
    let px = picture(3, 2, p1);
    let want = [
        Cell {
            ch: '𜴪',
            fg: Ink::Index(58),
            bg: Ink::Index(106),
        },
        Cell {
            ch: '🭅',
            fg: Ink::Index(67),
            bg: Ink::Index(173),
        },
        Cell {
            ch: '𜵊',
            fg: Ink::Index(137),
            bg: Ink::Index(60),
        },
        Cell {
            ch: '🭉',
            fg: Ink::Index(72),
            bg: Ink::Index(137),
        },
        Cell {
            ch: '▊',
            fg: Ink::Index(67),
            bg: Ink::Index(137),
        },
        Cell {
            ch: '🭃',
            fg: Ink::Index(66),
            bg: Ink::Index(173),
        },
    ];
    assert_eq!(palette256(&Sample::new(3, 2, &px), Set::ALL).cells, want);
}

#[test]
fn the_truecolour_cells_of_stripes_are_the_experiment_s() {
    let px = picture(2, 2, p2);
    let want = [
        Cell {
            ch: '🭄',
            fg: Ink::Rgb([66, 56, 170]),
            bg: Ink::Rgb([207, 41, 51]),
        },
        Cell {
            ch: '🬜',
            fg: Ink::Rgb([185, 44, 69]),
            bg: Ink::Rgb([40, 59, 192]),
        },
        Cell {
            ch: '◢',
            fg: Ink::Rgb([66, 56, 170]),
            bg: Ink::Rgb([193, 43, 63]),
        },
        Cell {
            ch: '◢',
            fg: Ink::Rgb([193, 43, 63]),
            bg: Ink::Rgb([66, 56, 170]),
        },
    ];
    assert_eq!(grid_of(2, 2, &px, Set::ALL).cells, want);
}

#[test]
fn the_256_cells_of_stripes_are_the_experiment_s() {
    let px = picture(2, 2, p2);
    let want = [
        Cell {
            ch: '🭄',
            fg: Ink::Index(61),
            bg: Ink::Index(161),
        },
        Cell {
            ch: '🬜',
            fg: Ink::Index(125),
            bg: Ink::Index(25),
        },
        Cell {
            ch: '◢',
            fg: Ink::Index(61),
            bg: Ink::Index(125),
        },
        Cell {
            ch: '◢',
            fg: Ink::Index(125),
            bg: Ink::Index(61),
        },
    ];
    assert_eq!(palette256(&Sample::new(2, 2, &px), Set::ALL).cells, want);
}

/// Tango's 16 colours, GNOME Terminal's, with its foreground and a
/// background of #1e1e1e: the palette the 16-colour tests draw with.
pub(super) fn tango() -> Palette16 {
    let ansi = [
        [46, 52, 54],
        [204, 0, 0],
        [78, 154, 6],
        [196, 160, 0],
        [52, 101, 164],
        [117, 80, 123],
        [6, 152, 154],
        [211, 215, 207],
        [85, 87, 83],
        [239, 41, 41],
        [138, 226, 52],
        [252, 233, 79],
        [114, 159, 207],
        [173, 127, 168],
        [52, 226, 226],
        [238, 238, 236],
    ];
    Palette16 {
        ansi,
        fg: [211, 215, 207],
        bg: [0x1e, 0x1e, 0x1e],
    }
}

#[test]
fn a_flat_light_grey_in_sixteen_colours_is_white() {
    let px = picture(1, 1, |_, _| [240, 240, 240]);
    let c = palette16(&Sample::new(1, 1, &px), Set::ALL, &tango()).cells[0];
    assert_eq!((c.fg, c.bg), (Ink::Index(15), Ink::Index(15)), "cell {c:?}");
}

#[test]
fn the_sixteen_colour_set_restricts_the_characters() {
    let px = picture(3, 2, |x, y| {
        [(x * 40) as u8, (y * 60) as u8, ((x + y) * 9) as u8]
    });
    let g = palette16(&Sample::new(3, 2, &px), Set::of(&[Group::Half]), &tango());
    for c in &g.cells {
        assert!(matches!(c.ch, ' ' | '▀' | '▄'), "{c:?} is not a half block");
    }
}

#[test]
fn the_sixteen_colour_cells_are_the_experiment_s() {
    let px = picture(3, 2, p1);
    let want = [
        Cell {
            ch: '𜵂',
            fg: Ink::Index(2),
            bg: Ink::Index(3),
        },
        Cell {
            ch: '🭅',
            fg: Ink::Index(12),
            bg: Ink::Index(7),
        },
        Cell {
            ch: '𜴪',
            fg: Ink::Index(7),
            bg: Ink::Index(8),
        },
        Cell {
            ch: '𜴩',
            fg: Ink::Index(5),
            bg: Ink::Index(3),
        },
        Cell {
            ch: '🭋',
            fg: Ink::Index(7),
            bg: Ink::Index(12),
        },
        Cell {
            ch: '𜴛',
            fg: Ink::Index(7),
            bg: Ink::Index(8),
        },
    ];
    assert_eq!(
        palette16(&Sample::new(3, 2, &px), Set::ALL, &tango()).cells,
        want
    );
}

#[test]
fn the_sixteen_colour_cells_of_stripes_are_the_experiment_s() {
    let px = picture(2, 2, p2);
    let want = [
        Cell {
            ch: '🭄',
            fg: Ink::Index(4),
            bg: Ink::Index(1),
        },
        Cell {
            ch: '▚',
            fg: Ink::Index(4),
            bg: Ink::Index(1),
        },
        Cell {
            ch: '◢',
            fg: Ink::Index(4),
            bg: Ink::Index(1),
        },
        Cell {
            ch: '◢',
            fg: Ink::Index(1),
            bg: Ink::Index(4),
        },
    ];
    assert_eq!(
        palette16(&Sample::new(2, 2, &px), Set::ALL, &tango()).cells,
        want
    );
}
