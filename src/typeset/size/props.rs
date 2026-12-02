//! Property tests of the packing: a text pushed to a [`Packer`] in pieces
//! is packed as the text pushed whole, wherever the pieces cut it, and as
//! the one-shot packing the `Packer` replaced.

use proptest::prelude::*;

use super::pack::Packer;
use super::*;
use crate::testing::props_config;

/// Master's packing as it was before the `Packer`: one dynamic programming
/// over all the graphemes of a text, with the costs copied, so that a
/// change to the packer, to its costs or to how it keeps its table shows
/// against it. It is the reference of the properties below.
mod reference {
    use super::super::{Fraction, Group, HorizontalAlign};
    use unicode_segmentation::UnicodeSegmentation;
    use unicode_width::UnicodeWidthStr;

    /// `text` cut into the groups it is packed in. A group of text `w`
    /// cells wide takes `w * numerator / denominator` cells, rounded up and
    /// at most seven, the most one escape sequence holds, and ends between
    /// graphemes.
    ///
    /// kitty draws text at a fraction a little narrower than its cells,
    /// and a group that rounds up has cells to spare, so each group leaves
    /// a gap on the side it is not aligned to. The groups and their
    /// alignment are chosen for the smallest and most even gaps between
    /// words, with none inside a word: where two groups meet in a word, the first sits
    /// at the right of its cells and the second at the left. Only a word
    /// too long for two groups has a gap in it.
    #[expect(clippy::too_many_lines)]
    pub(super) fn groups(fraction: Fraction, text: &str) -> Vec<Group<'_>> {
        let graphemes: Vec<Grapheme> = (text.grapheme_indices(true))
            .map(|(at, grapheme)| Grapheme {
                at,
                width: grapheme.width(),
                space: grapheme.starts_with(char::is_whitespace),
            })
            .collect();
        if graphemes.iter().all(|grapheme| grapheme.width == 0) {
            // Nothing to pack: a group of no cells, which shows nothing.
            return (!text.is_empty())
                .then_some(Group {
                    text,
                    at: 0,
                    cells: 0,
                    align: HorizontalAlign::Left,
                })
                .into_iter()
                .collect();
        }
        // The text cells one group holds.
        let most = 7 * usize::from(fraction.denominator) / usize::from(fraction.numerator);
        let inside_word = |index: usize| {
            index > 0
                && index < graphemes.len()
                && !graphemes[index - 1].space
                && !graphemes[index].space
        };
        let gaps = |width: usize, align: HorizontalAlign| {
            let drawn =
                width as f64 * f64::from(fraction.numerator) / f64::from(fraction.denominator);
            let spare = f64::from(fraction.cells(width)) - drawn * (1.0 - NARROWER);
            match align {
                HorizontalAlign::Left => (0.0, spare),
                HorizontalAlign::Right => (spare, 0.0),
                HorizontalAlign::Centre => (spare / 2.0, spare / 2.0),
            }
        };
        let cost = |index: usize, gap: f64| match index {
            _ if index == graphemes.len() && !graphemes[index - 1].space => END * gap * gap,
            _ if inside_word(index) && gap > 0.0 => INSIDE_WORD + gap * gap,
            _ => gap * gap,
        };
        // The best packings of the text up to each grapheme, one for each
        // way its last group can start and be aligned.
        let mut ends: Vec<Vec<Packing>> = (0..=graphemes.len()).map(|_| Vec::new()).collect();
        for end in 1..=graphemes.len() {
            let (done, rest) = ends.split_at_mut(end);
            let mut width = 0;
            for start in (0..end).rev() {
                width += graphemes[start].width;
                if width > most {
                    break;
                }
                // Zero-width graphemes go with the text around them.
                if width == 0 {
                    continue;
                }
                for align in [
                    HorizontalAlign::Left,
                    HorizontalAlign::Right,
                    HorizontalAlign::Centre,
                ] {
                    let (before, after) = gaps(width, align);
                    // The gaps on both sides of a group of spaces show as
                    // one, so they are weighed together.
                    let spaces = graphemes[start..end].iter().all(|grapheme| grapheme.space);
                    // Of packings with even gaps, the one of fewer groups.
                    let packing = |cost_so_far: f64, gap: f64, last| match spaces {
                        true => (cost_so_far + GROUP, gap + after, last),
                        false => (cost_so_far + GROUP + cost(start, gap), after, last),
                    };
                    let best = match start {
                        0 => Some(packing(0.0, before, None)),
                        _ => (done[start].iter().enumerate())
                            .map(|(index, last)| {
                                packing(last.cost, last.after + before, Some(index))
                            })
                            .min_by(|a, b| a.0.total_cmp(&b.0)),
                    };
                    if let Some((cost, after, last)) = best {
                        rest[0].push(Packing {
                            start,
                            width,
                            align,
                            after,
                            cost,
                            last,
                        });
                    }
                }
            }
        }
        let end = graphemes.len();
        let mut best = (ends[end].iter().enumerate())
            .min_by(|(_, a), (_, b)| {
                (a.cost + cost(end, a.after)).total_cmp(&(b.cost + cost(end, b.after)))
            })
            .map(|(index, _)| index);
        let offset = |index: usize| {
            graphemes
                .get(index)
                .map_or(text.len(), |grapheme| grapheme.at)
        };
        let mut groups = Vec::new();
        let mut stop = end;
        while let Some(index) = best {
            let packing = &ends[stop][index];
            groups.push(Group {
                text: &text[offset(packing.start)..offset(stop)],
                at: offset(packing.start),
                cells: fraction.cells(packing.width),
                align: packing.align,
            });
            (stop, best) = (packing.start, packing.last);
        }
        groups.reverse();
        groups
    }

    /// How much narrower than its cells kitty draws text at a fraction, as a
    /// share of the text's width: about 4 % with an 11 pt font. It only weighs
    /// one packing against another.
    const NARROWER: f64 = 0.04;

    /// What a gap after text that ends in a word costs: it is most often at
    /// the end of the line, where it does not show. After a space, it is a gap
    /// between words like any other.
    const END: f64 = 0.25;

    /// What a gap inside a word costs: more than any gaps between words.
    const INSIDE_WORD: f64 = 1000.0;

    /// What a group costs, so that of two packings with gaps as even, the one
    /// of fewer groups wins.
    const GROUP: f64 = 1e-6;

    struct Grapheme {
        /// Where it starts in the text, in bytes.
        at: usize,
        width: usize,
        space: bool,
    }

    /// The best packing of text up to a grapheme whose last group starts at
    /// `start` and is aligned by `align`.
    struct Packing {
        start: usize,
        /// The text cells of the last group.
        width: usize,
        align: HorizontalAlign,
        /// The gap the last group leaves at its end.
        after: f64,
        /// What the gaps before the end cost.
        cost: f64,
        /// The packing of the text before the last group, in the packings that
        /// end at `start`.
        last: Option<usize>,
    }
}

/// Text of every kind the packing tells apart: letters, spaces, wide,
/// zero-width, combining and joined graphemes, and flags, which pair up.
fn text() -> impl Strategy<Value = String> {
    let piece = prop_oneof![
        4 => "[a-z]",
        2 => Just(" ".to_owned()),
        1 => Just("日".to_owned()),
        1 => Just("\u{200b}".to_owned()),
        1 => Just("\u{301}".to_owned()),
        1 => Just("e\u{301}".to_owned()),
        1 => Just("\u{200d}".to_owned()),
        1 => Just("👨\u{200d}👩".to_owned()),
        2 => Just("🇫".to_owned()),
        1 => Just("🇮".to_owned()),
    ];
    proptest::collection::vec(piece, 0..60).prop_map(|pieces| pieces.concat())
}

fn fraction() -> impl Strategy<Value = Fraction> {
    (1u8..=7, 2u8..=15).prop_filter_map("a fraction below one", |(numerator, denominator)| {
        Fraction::new(numerator, denominator)
    })
}

/// `text` cut at the characters boundaries `cuts` pick, in order.
fn pieces<'a>(text: &'a str, cuts: &[usize]) -> Vec<&'a str> {
    let boundaries: Vec<usize> = text.char_indices().map(|(at, _)| at).collect();
    let mut at: Vec<usize> = (cuts.iter())
        .filter(|_| !boundaries.is_empty())
        .map(|cut| boundaries[cut % boundaries.len()])
        .collect();
    at.sort_unstable();
    let mut pieces = Vec::new();
    let mut start = 0;
    for end in at.into_iter().chain([text.len()]) {
        pieces.push(&text[start..end]);
        start = end;
    }
    pieces
}

proptest! {
    #![proptest_config(props_config())]

    #[test]
    fn the_groups_of_a_fraction_are_those_of_the_reference(
        fraction in fraction(),
        text in text(),
    ) {
        prop_assert_eq!(fraction.groups(&text), reference::groups(fraction, &text));
    }

    #[test]
    fn pieces_pushed_one_by_one_pack_as_the_whole_text(
        fraction in fraction(),
        text in text(),
        cuts in proptest::collection::vec(any::<usize>(), 0..8),
    ) {
        let mut packer = Packer::new(fraction);
        for piece in pieces(&text, &cuts) {
            packer.push(piece);
        }
        prop_assert_eq!(packer.groups(&text), reference::groups(fraction, &text));
    }

    #[test]
    fn a_text_pushed_a_character_at_a_time_packs_as_the_whole_text(
        fraction in fraction(),
        text in text(),
    ) {
        let mut packer = Packer::new(fraction);
        let mut buffer = [0; 4];
        for c in text.chars() {
            packer.push(c.encode_utf8(&mut buffer));
        }
        prop_assert_eq!(packer.groups(&text), reference::groups(fraction, &text));
    }

    #[test]
    fn the_cells_of_a_packer_are_those_of_its_groups(
        fraction in fraction(),
        text in text(),
        cuts in proptest::collection::vec(any::<usize>(), 0..8),
    ) {
        let mut packer = Packer::new(fraction);
        let mut so_far = String::new();
        for piece in pieces(&text, &cuts) {
            packer.push(piece);
            so_far.push_str(piece);
            let cells: usize = (reference::groups(fraction, &so_far).iter())
                .map(|group| usize::from(group.cells))
                .sum();
            prop_assert_eq!(packer.cells(), cells);
        }
    }

    #[test]
    fn a_packer_taken_back_to_a_mark_packs_as_it_did_and_goes_on(
        fraction in fraction(),
        text in text(),
        cuts in proptest::collection::vec(any::<usize>(), 2..6),
    ) {
        // Push the pieces up to a mark, the rest after it, take the rest
        // back, and push it once more: at every step the packer packs what
        // it holds as the text it holds.
        let all = pieces(&text, &cuts);
        let (head, rest) = all.split_at(all.len() / 2);
        let mut packer = Packer::new(fraction);
        head.iter().for_each(|piece| packer.push(piece));
        let kept: String = head.concat();
        let mark = packer.mark();
        rest.iter().for_each(|piece| packer.push(piece));
        packer.rewind(mark);
        prop_assert_eq!(packer.groups(&kept), reference::groups(fraction, &kept));
        rest.iter().for_each(|piece| packer.push(piece));
        prop_assert_eq!(packer.groups(&text), reference::groups(fraction, &text));
    }
}
