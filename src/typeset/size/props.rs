//! Property tests of the packing: a text pushed to a [`Packer`] in pieces
//! is packed as the text pushed whole, wherever the pieces cut it.

use proptest::prelude::*;

use super::pack::Packer;
use super::*;
use crate::testing::props_config;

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
    fn pieces_pushed_one_by_one_pack_as_the_whole_text(
        fraction in fraction(),
        text in text(),
        cuts in proptest::collection::vec(any::<usize>(), 0..8),
    ) {
        let mut packer = Packer::new(fraction);
        for piece in pieces(&text, &cuts) {
            packer.push(piece);
        }
        prop_assert_eq!(packer.groups(&text), fraction.groups(&text));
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
        prop_assert_eq!(packer.groups(&text), fraction.groups(&text));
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
            let cells: usize = (fraction.groups(&so_far).iter())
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
        prop_assert_eq!(packer.groups(&kept), fraction.groups(&kept));
        rest.iter().for_each(|piece| packer.push(piece));
        prop_assert_eq!(packer.groups(&text), fraction.groups(&text));
    }
}
