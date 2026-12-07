//! Block characters as coverage masks: each character draws the pixels of
//! an 8 x 16 cell that its mask marks, grouped by the sets a caller may allow.
//!
//! A mask has one bit per pixel: bit `y * 8 + x` is set where the character
//! draws its foreground. Masks are computed from each character's shape in
//! cell units (0..1 across and down): a pixel is in when its centre is inside
//! the shape. A character and its complement draw the same picture with the
//! colours swapped, so a set's candidates keep only one of each pair.
//!
//! The half and quarter circles (U+1FBE8 to U+1FBEF) are not in any group.

use std::sync::OnceLock;

pub const W: usize = 8;
pub const H: usize = 16;
pub const N: usize = W * H;
pub type Mask = u128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Symbol {
    pub ch: char,
    pub mask: Mask,
}

/// The groups of characters, combined in a [`Set`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Half,
    Quad,
    Eighths,
    Sextant,
    Wedge,
    Octant,
}

const GROUPS: [Group; 6] = [
    Group::Half,
    Group::Quad,
    Group::Eighths,
    Group::Sextant,
    Group::Wedge,
    Group::Octant,
];

impl Group {
    fn bit(self) -> u8 {
        1 << GROUPS.iter().position(|&g| g == self).unwrap()
    }
}

/// A set of groups: the characters a caller allows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Set(u8);

impl Set {
    /// Every group.
    pub const ALL: Set = Set(0b11_1111);

    pub fn of(groups: &[Group]) -> Set {
        Set(groups.iter().fold(0, |bits, g| bits | g.bit()))
    }

    pub fn has(self, group: Group) -> bool {
        self.0 & group.bit() != 0
    }
}

fn from_fn(f: impl Fn(f32, f32) -> bool) -> Mask {
    let mut m = 0;
    for py in 0..H {
        for px in 0..W {
            let (x, y) = ((px as f32 + 0.5) / W as f32, (py as f32 + 0.5) / H as f32);
            if f(x, y) {
                m |= 1 << (py * W + px);
            }
        }
    }
    m
}

fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> Mask {
    from_fn(|x, y| x >= x0 && x < x1 && y >= y0 && y < y1)
}

type P = (f32, f32);

fn side(a: P, b: P, p: P) -> f32 {
    (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0)
}

/// The part of the cell on the same side of the line a-b as the point r.
fn half_plane(a: P, b: P, r: P) -> Mask {
    let s = side(a, b, r).signum();
    from_fn(|x, y| side(a, b, (x, y)).signum() == s)
}

fn triangle(a: P, b: P, c: P) -> Mask {
    half_plane(a, b, c) & half_plane(b, c, a) & half_plane(c, a, b)
}

// Points of the smooth mosaics, named as Unicode names them.
const UL: P = (0.0, 0.0);
const UML: P = (0.0, 1.0 / 3.0);
const LML: P = (0.0, 2.0 / 3.0);
const LL: P = (0.0, 1.0);
const UC: P = (0.5, 0.0);
const UR: P = (1.0, 0.0);
const LC: P = (0.5, 1.0);
const LR: P = (1.0, 1.0);
const UMR: P = (1.0, 1.0 / 3.0);
const LMR: P = (1.0, 2.0 / 3.0);
const CENTRE: P = (0.5, 0.5);

/// Every character the encoder and the simulator know, by group.
/// The halves, the quadrants and the eighths.
fn halves_quads_eighths(add: &mut impl FnMut(Group, char, Mask)) {
    let (tl, tr) = (rect(0.0, 0.0, 0.5, 0.5), rect(0.5, 0.0, 1.0, 0.5));
    let (bl, br) = (rect(0.0, 0.5, 0.5, 1.0), rect(0.5, 0.5, 1.0, 1.0));

    add(Group::Half, '▀', tl | tr);
    add(Group::Half, '▄', bl | br);
    for (ch, m) in [
        ('▌', tl | bl),
        ('▐', tr | br),
        ('▘', tl),
        ('▝', tr),
        ('▖', bl),
        ('▗', br),
        ('▚', tl | br),
        ('▞', tr | bl),
        ('▙', tl | bl | br),
        ('▛', tl | tr | bl),
        ('▜', tl | tr | br),
        ('▟', tr | bl | br),
        ('▀', tl | tr),
        ('▄', bl | br),
    ] {
        add(Group::Quad, ch, m);
    }

    // Lower eighths U+2581-2587, left eighths U+2589-258F, upper and right.
    for k in 1..=7 {
        let f = k as f32 / 8.0;
        add(
            Group::Eighths,
            char::from_u32(0x2580 + k).unwrap(),
            rect(0.0, 1.0 - f, 1.0, 1.0),
        );
        add(
            Group::Eighths,
            char::from_u32(0x2590 - k).unwrap(),
            rect(0.0, 0.0, f, 1.0),
        );
    }
    add(Group::Eighths, '▔', rect(0.0, 0.0, 1.0, 0.125));
    add(Group::Eighths, '▕', rect(0.875, 0.0, 1.0, 1.0));
}

/// The sextants, with the code points of their bit patterns.
fn sextants(add: &mut impl FnMut(Group, char, Mask)) {
    // Sextants U+1FB00-1FB3B: cells 1-6 in reading order on a 2x3 grid,
    // the code points counting up the bit patterns, without the empty, the
    // full, and the left and right columns (which are ▌ and ▐).
    let mut cp = 0x1FB00;
    for v in 1u32..63 {
        if v == 0b010101 || v == 0b101010 {
            continue;
        }
        let mut m = 0;
        for k in 0..6 {
            if v >> k & 1 == 1 {
                let (c, r) = ((k % 2) as f32, (k / 2) as f32);
                m |= rect(c * 0.5, r / 3.0, c * 0.5 + 0.5, (r + 1.0) / 3.0);
            }
        }
        add(Group::Sextant, char::from_u32(cp).unwrap(), m);
        cp += 1;
    }
}

/// The smooth mosaics, triangles and diagonal halves.
fn wedges(add: &mut impl FnMut(Group, char, Mask)) {
    // Smooth mosaics U+1FB3C-1FB51 (lower blocks) and their complements
    // U+1FB52-1FB67 in the same order.
    let lower: [(P, P, P); 22] = [
        (LML, LC, LL),
        (LML, LR, LL),
        (UML, LC, LL),
        (UML, LR, LL),
        (UL, LC, LL),
        (UML, UC, LR),
        (UML, UR, LR),
        (LML, UC, LR),
        (LML, UR, LR),
        (LL, UC, LR),
        (LML, UMR, LR),
        (LC, LMR, LR),
        (LL, LMR, LR),
        (LC, UMR, LR),
        (LL, UMR, LR),
        (LC, UR, LR),
        (UC, UMR, LL),
        (UL, UMR, LL),
        (UC, LMR, LL),
        (UL, LMR, LL),
        (UC, LR, LL),
        (UML, LMR, LL),
    ];
    for (i, &(a, b, r)) in lower.iter().enumerate() {
        let m = half_plane(a, b, r);
        add(Group::Wedge, char::from_u32(0x1FB3C + i as u32).unwrap(), m);
        add(
            Group::Wedge,
            char::from_u32(0x1FB52 + i as u32).unwrap(),
            !m,
        );
    }
    // Triangles to the centre U+1FB6C-1FB6F and their complements
    // U+1FB68-1FB6B.
    let quarters = [
        triangle(UL, LL, CENTRE),
        triangle(UL, UR, CENTRE),
        triangle(UR, LR, CENTRE),
        triangle(LL, LR, CENTRE),
    ];
    for (i, &m) in quarters.iter().enumerate() {
        add(Group::Wedge, char::from_u32(0x1FB6C + i as u32).unwrap(), m);
        add(
            Group::Wedge,
            char::from_u32(0x1FB68 + i as u32).unwrap(),
            !m,
        );
    }
    add(Group::Wedge, '◢', half_plane(LL, UR, LR));
    add(Group::Wedge, '◣', half_plane(UL, LR, LL));
    add(Group::Wedge, '◤', half_plane(LL, UR, UL));
    add(Group::Wedge, '◥', half_plane(UL, LR, UR));
}

/// The octants, with the characters other groups already draw left out.
fn octants(add: &mut impl FnMut(Group, char, Mask)) {
    // Octants: a 2x4 grid, bit k-1 for segment k of the Unicode names
    // (1 2 / 3 4 / 5 6 / 7 8). U+1CD00-1CDE5 take the patterns in bit
    // order, skipping the 26 that other characters already draw; those
    // are listed here as chafa's `octant_map` has them. The space and the
    // full block are left out, as in every group.
    let octant_mask = |bits: u32| -> Mask {
        (0..8).filter(|k| bits & (1 << k) != 0).fold(0, |m, k| {
            let (cx, cy) = ((k % 2) as f32 * 0.5, (k / 2) as f32 * 0.25);
            m | rect(cx, cy, cx + 0.5, cy + 0.25)
        })
    };
    let others: [(u32, char); 24] = [
        (0x01, '\u{1CEA8}'),
        (0x02, '\u{1CEAB}'),
        (0x03, '\u{1FB82}'),
        (0x05, '▘'),
        (0x0a, '▝'),
        (0x0f, '▀'),
        (0x14, '\u{1FBE6}'),
        (0x28, '\u{1FBE7}'),
        (0x3f, '\u{1FB85}'),
        (0x40, '\u{1CEA3}'),
        (0x50, '▖'),
        (0x55, '▌'),
        (0x5a, '▞'),
        (0x5f, '▛'),
        (0x80, '\u{1CEA0}'),
        (0xa0, '▗'),
        (0xa5, '▚'),
        (0xaa, '▐'),
        (0xaf, '▜'),
        (0xc0, '▂'),
        (0xf0, '▄'),
        (0xf5, '▙'),
        (0xfa, '▟'),
        (0xfc, '▆'),
    ];
    let mut next = 0x1CD00;
    for bits in 1..255u32 {
        match others.iter().find(|(b, _)| *b == bits) {
            Some(&(_, ch)) => add(Group::Octant, ch, octant_mask(bits)),
            None => {
                add(
                    Group::Octant,
                    char::from_u32(next).unwrap(),
                    octant_mask(bits),
                );
                next += 1;
            }
        }
    }
    assert_eq!(next, 0x1CDE6, "octant table");
}

fn build() -> Vec<(Group, Symbol)> {
    let mut t = vec![];
    {
        let mut add = |g: Group, ch: char, mask: Mask| t.push((g, Symbol { ch, mask }));
        halves_quads_eighths(&mut add);
        sextants(&mut add);
        wedges(&mut add);
        octants(&mut add);
    }
    t
}

fn table() -> &'static [(Group, Symbol)] {
    static T: OnceLock<Vec<(Group, Symbol)>> = OnceLock::new();
    T.get_or_init(build)
}

/// The group a character of the table belongs to; `None` for the space
/// and for characters outside the groups.
pub fn group_of(ch: char) -> Option<Group> {
    table().iter().find(|(_, s)| s.ch == ch).map(|(g, _)| *g)
}

/// The candidates of a set, which the encoder tries for each cell: the
/// space first, then one character of each complementary pair, in table
/// order. The full block is not a candidate: a cell of one colour is a
/// space with that colour as both.
pub fn candidates(set: Set) -> Vec<Symbol> {
    let mut out = vec![Symbol { ch: ' ', mask: 0 }];
    for (g, s) in table() {
        if !set.has(*g) || s.mask == 0 || s.mask == !0 {
            continue;
        }
        if out.iter().any(|o| o.mask == s.mask || o.mask == !s.mask) {
            continue;
        }
        out.push(*s);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(set: Set) -> Vec<char> {
        candidates(set).iter().map(|s| s.ch).collect()
    }

    #[test]
    fn halves_are_the_space_and_the_upper_half() {
        assert_eq!(chars(Set::of(&[Group::Half])), vec![' ', '▀']);
    }

    #[test]
    fn a_set_holds_only_its_own_groups() {
        for group in GROUPS {
            for s in candidates(Set::of(&[group])).iter().skip(1) {
                let known = table().iter().any(|(g, t)| *g == group && t.mask == s.mask);
                assert!(known, "{} is not a {group:?}", s.ch);
            }
        }
    }

    #[test]
    fn no_candidate_is_a_complement_of_another() {
        let all = candidates(Set::ALL);
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert!(
                    a.mask != b.mask && a.mask != !b.mask,
                    "{} and {}",
                    a.ch,
                    b.ch
                );
            }
        }
    }

    #[test]
    fn the_wedges_include_the_diagonals() {
        assert_eq!(group_of('◥'), Some(Group::Wedge));
        assert_eq!(group_of('◣'), Some(Group::Wedge));
    }
}
