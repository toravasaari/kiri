use proptest::prelude::*;

use super::*;
use crate::typeset::text::places;

const NONE: [Range<usize>; 0] = [];

fn range((start, end): (usize, usize)) -> Range<usize> {
    start..end
}

/// A page with the text `lines`, each ended by a line break.
fn page(lines: &[&str]) -> PageText {
    PageText {
        text: lines.iter().map(|line| format!("{line}\n")).collect(),
        ..PageText::default()
    }
}

/// The parts of the text of the lines `lines` that `term` finds, with case
/// ignored.
fn found(lines: &[&str], term: &str) -> Vec<String> {
    let page = page(lines);
    let found = page.folded().find(term, true, usize::MAX);
    found
        .iter()
        .map(|at| page.text[at.clone()].to_owned())
        .collect()
}

#[test]
fn a_run_of_spaces_and_line_breaks_is_one_space() {
    assert_eq!(found(&["one two"], "one two"), ["one two"]);
    assert_eq!(found(&["one   two"], "one two"), ["one   two"]);
    assert_eq!(found(&["one", "two"], "one two"), ["one\ntwo"]);
    assert_eq!(found(&["one ", " two"], "one  two"), ["one \n two"]);
    assert_eq!(found(&["one\u{a0}two"], "one two"), ["one\u{a0}two"]);
    assert_eq!(found(&["one two"], "one\u{a0}two"), ["one two"]);
}

#[test]
fn a_hyphen_at_the_end_of_a_line_is_left_out_with_its_break() {
    let lines = ["a clas-", "sification"];
    assert_eq!(found(&lines, "classification"), ["clas-\nsification"]);
    // The hyphen is with the first part, and only when the match goes on.
    assert_eq!(found(&lines, "clas"), ["clas"]);
    assert_eq!(found(&lines, "sification"), ["sification"]);
    assert_eq!(
        found(&["clas\u{2010}", "sic"], "classic"),
        ["clas\u{2010}\nsic"]
    );
    assert_eq!(
        found(&["clas\u{ad}", "sic"], "classic"),
        ["clas\u{ad}\nsic"]
    );
    assert_eq!(
        found(&["clas\u{ad}", "sic"], "clas-sic"),
        ["clas\u{ad}\nsic"]
    );
    assert_eq!(found(&["clas\u{ad}", "sic"], "clas-"), ["clas\u{ad}"]);
}

#[test]
fn only_the_break_after_a_hyphen_is_left_out() {
    let lines = ["chain-of-", "thought"];
    assert_eq!(found(&lines, "chain-of-thought"), ["chain-of-\nthought"]);
    assert_eq!(found(&lines, "of-"), ["of-"]);
    // Without one, a line break is a space.
    assert_eq!(found(&["chain of", "thought"], "ofthought"), [""; 0]);
    // A dash after a space is no hyphen: its break is a space.
    assert_eq!(found(&["a -", "b"], "a - b"), ["a -\nb"]);
    assert_eq!(found(&["a -", "b"], "a b"), [""; 0]);
}

#[test]
fn a_space_of_the_term_may_be_missing_on_the_page() {
    assert_eq!(
        found(&["promptingwhere"], "prompting where"),
        ["promptingwhere"]
    );
    // An extra space inside a word is not mended.
    assert_eq!(found(&["prom pting"], "prompting"), [""; 0]);
    // A space at either end of the term is wanted, as it bounds a word.
    assert_eq!(found(&["then the end"], "the "), ["the "]);
    assert_eq!(found(&["other the end"], " the"), [" the"]);
    assert_eq!(found(&["the"], "the "), ["the\n"]);
}

#[test]
fn a_break_between_two_chinese_or_japanese_characters_may_be_left_out() {
    assert_eq!(found(&["中", "文"], "中文"), ["中\n文"]);
    assert_eq!(found(&["中", "文"], "中 文"), ["中\n文"]);
    assert_eq!(found(&["ひら", "カナ"], "らカ"), ["ら\nカ"]);
    // Korean has spaces between words, and Latin letters too.
    assert_eq!(found(&["한", "글"], "한글"), [""; 0]);
    assert_eq!(found(&["中", "a"], "中a"), [""; 0]);
}

#[test]
fn a_soft_hyphen_inside_a_line_is_skipped() {
    assert_eq!(found(&["clas\u{ad}sic"], "classic"), ["clas\u{ad}sic"]);
    assert_eq!(found(&["a \u{ad} b"], "a b"), ["a \u{ad} b"]);
    assert_eq!(found(&["classic"], "clas\u{ad}sic"), ["classic"]);
}

#[test]
fn letters_match_as_in_a_document() {
    let folded = page(&["Kiri kiri ÄÄ"]).folded();
    assert_eq!(folded.find("kiri", true, 9), [(0, 4), (5, 9)].map(range));
    assert_eq!(folded.find("kiri", false, 9), [(5, 9)].map(range));
    assert_eq!(folded.find("ää", true, 9), [(10, 14)].map(range));
}

#[test]
fn the_places_are_in_order_apart_and_no_more_than_asked_for() {
    let folded = page(&["aaaaa"]).folded();
    assert_eq!(folded.find("aa", true, 9), [(0, 2), (2, 4)].map(range));
    assert_eq!(folded.find("aa", true, 1), [(0, 2)].map(range));
    assert_eq!(folded.find("aa", true, 0), NONE);
    assert_eq!(folded.find("", true, 9), NONE);
    assert_eq!(folded.find("\u{ad}", true, 9), NONE);
    // A hyphen that is left out of one place is there for the next.
    assert_eq!(found(&["ab-", "ab"], "ab"), ["ab", "ab"]);
    // The place that starts first wins, though one that starts later ends
    // first.
    assert_eq!(found(&["a-", "aa"], "a-a"), ["a-\na"]);
}

#[test]
fn a_place_has_a_box_for_each_of_its_lines() {
    let mut page = page(&["ab-", "cd"]);
    page.edges = vec![0.0, 6.0, 12.0, 18.0, 0.0, 6.0, 12.0];
    page.lines = vec![(0.0, 10.0), (10.0, 20.0)];
    let found = page.folded().find("abcd", true, 9);
    let boxes = page.boxes().of(found[0].clone());
    assert_eq!(boxes.len(), 2);
    // The hyphen is marked with the first part.
    assert_eq!((boxes[0].right, boxes[1].right), (18.0, 12.0));
}

/// A search of a hostile page takes time in line with its text.
#[test]
fn a_hostile_page_is_searched_in_time_in_line_with_it() {
    let spaces = PageText {
        text: " \n".repeat(100_000),
        ..PageText::default()
    };
    let letters = page(&[&"a".repeat(50_000)]);
    let started = std::time::Instant::now();
    let folded = spaces.folded();
    assert_eq!(folded.find(" ", true, usize::MAX).len(), 1);
    assert_eq!(folded.find("   x", true, usize::MAX), NONE);
    let folded = letters.folded();
    assert_eq!(
        folded.find(&format!("{}b", "a ".repeat(50)), true, usize::MAX),
        NONE
    );
    assert_eq!(folded.find(&"a".repeat(100), true, usize::MAX).len(), 500);
    assert_eq!(folded.find(&format!("{}b", "a".repeat(100)), true, 9), NONE);
    let took = started.elapsed();
    // Trying a run of spaces from each of its starts would take minutes.
    assert!(
        crate::testing::timing_off() || took.as_secs_f32() < 3.0,
        "{took:?}"
    );
}

/// How a line of the property test ends.
#[derive(Clone, Copy, Debug)]
enum End {
    /// Between two words, or in a CJK-free text, where a break is a space.
    Break,
    /// A word goes on in the next line, after this hyphen.
    Hyphen(char),
}

/// A line: words that end with a full stop, or with a hyphen the start of a
/// word after them.
fn line() -> impl Strategy<Value = (String, End)> {
    let words = prop::collection::vec("[abA]{1,3}\\.", 1..4).prop_map(|words| words.join(" "));
    let end = prop_oneof![
        Just(End::Break),
        prop::sample::select(vec!['-', '\u{2010}', '\u{ad}']).prop_map(End::Hyphen),
    ];
    (words, "[abA]{1,3}", end).prop_map(|(words, part, end)| match end {
        End::Break => (words, end),
        End::Hyphen(_) => (format!("{words} {part}"), end),
    })
}

proptest! {
    /// However a text is cut into lines, and whatever order the lines are in,
    /// as those of columns drawn in turns, its places are those of the same
    /// text as one line.
    #[test]
    fn the_places_of_a_page_are_those_of_its_text_as_one_line(
        lines in prop::collection::vec(line(), 1..7),
        from in any::<prop::sample::Index>(),
        length in 1..14_usize,
        ignore_case: bool,
    ) {
        let (mut page, mut one) = (PageText::default(), String::new());
        // The byte of `one` that each byte of the page's text is.
        let mut to_one = Vec::new();
        for (line, end) in &lines {
            to_one.extend(one.len()..one.len() + line.len());
            page.text.push_str(line);
            one.push_str(line);
            match end {
                End::Break => {
                    to_one.push(one.len());
                    one.push(' ');
                }
                End::Hyphen(hyphen) => {
                    page.text.push(*hyphen);
                    // Neither the hyphen nor the break is in the one line.
                    to_one.extend(std::iter::repeat_n(usize::MAX, hyphen.len_utf8() + 1));
                }
            }
            page.text.push('\n');
        }
        let from = from.index(one.len());
        let term = one[from..(from + length).min(one.len())].to_owned();
        let letters: Vec<char> = term.chars().collect();
        let expected = places(&one, &letters, ignore_case);
        let found: Vec<_> = (page.folded().find(&term, ignore_case, usize::MAX))
            .into_iter()
            .map(|at| to_one[at.start]..to_one[at.end - 1] + 1)
            .collect();
        prop_assert_eq!(found, expected, "{:?} in {:?}", term, page.text);
    }
}
