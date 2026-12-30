use proptest::prelude::*;

use super::*;
use crate::typeset::images::page_text::testing::page_of;
use crate::typeset::text::{places, same};

const NONE: [Range<usize>; 0] = [];

fn range((start, end): (usize, usize)) -> Range<usize> {
    start..end
}

/// A page with the text `lines`, all of them in one place.
fn page(lines: &[&str]) -> PageText {
    page_of(&lines.iter().map(|&line| (line, 0)).collect::<Vec<_>>())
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
    // A break beside a Latin letter is a space, also after or before a Chinese
    // character.
    assert_eq!(found(&["a", "中"], "a 中"), ["a\n中"]);
    assert_eq!(found(&["中", "a"], "中 a"), ["中\na"]);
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
    // Each break may be left out, so a place may start at every other
    // character and go on over breaks.
    let breaks = PageText {
        text: "中\n".repeat(100_000),
        ..PageText::default()
    };
    let letters = page(&[&"a".repeat(50_000)]);
    let took = crate::testing::cpu_of(|| {
        let folded = breaks.folded();
        let term = "中".repeat(100);
        assert_eq!(folded.find(&term, true, usize::MAX).len(), 1_000);
        assert_eq!(folded.find(&format!("{term}文"), true, 9), NONE);
        let folded = letters.folded();
        assert_eq!(
            folded.find(&format!("{}b", "a ".repeat(50)), true, usize::MAX),
            NONE
        );
        assert_eq!(folded.find(&"a".repeat(100), true, usize::MAX).len(), 500);
        assert_eq!(folded.find(&format!("{}b", "a".repeat(100)), true, 9), NONE);
    });
    // Keeping each way the term may be apart would take far longer.
    assert!(
        crate::testing::timing_off() || took.as_secs_f32() < 3.0,
        "{took:?}"
    );
    assert!(
        crate::testing::timing_off() || took >= std::time::Duration::from_millis(1),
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
/// word after them; or words of Chinese characters, which end as they are.
fn line() -> impl Strategy<Value = (String, End)> {
    let words = prop::collection::vec("[abA]{1,3}\\.", 1..4).prop_map(|words| words.join(" "));
    let end = prop_oneof![
        Just(End::Break),
        prop::sample::select(vec!['-', '\u{2010}', '\u{ad}']).prop_map(End::Hyphen),
    ];
    let latin = (words, "[abA]{1,3}", end).prop_map(|(words, part, end)| match end {
        End::Break => (words, end),
        End::Hyphen(_) => (format!("{words} {part}"), end),
    });
    let chinese =
        prop::collection::vec("[中文]{1,3}", 1..3).prop_map(|words| (words.join(" "), End::Break));
    prop_oneof![latin, chinese]
}

/// Whether `c` is one of the Chinese characters of [`line`].
fn chinese(c: Option<char>) -> bool {
    matches!(c, Some('中' | '文'))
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
        for (index, (line, end)) in lines.iter().enumerate() {
            to_one.extend(one.len()..one.len() + line.len());
            page.text.push_str(line);
            one.push_str(line);
            match end {
                End::Break => {
                    let next = lines.get(index + 1).and_then(|(line, _)| line.chars().next());
                    if chinese(line.chars().next_back()) && chinese(next) {
                        // The break is not in the one line.
                        to_one.push(usize::MAX);
                    } else {
                        to_one.push(one.len());
                        one.push(' ');
                    }
                }
                End::Hyphen(hyphen) => {
                    page.text.push(*hyphen);
                    // Neither the hyphen nor the break is in the one line.
                    to_one.extend(std::iter::repeat_n(usize::MAX, hyphen.len_utf8() + 1));
                }
            }
            page.text.push('\n');
        }
        let characters: Vec<char> = one.chars().collect();
        let from = from.index(characters.len());
        let mut term: String = characters.iter().skip(from).take(length).collect();
        // A space between Chinese characters may be a break that is not in the
        // one line, or be missing between them, neither of which one line
        // shows: the term then has none there, nor between one and an end of
        // the term, and examples have both.
        if lines.iter().any(|(line, _)| chinese(line.chars().next())) {
            let was: Vec<char> = term.chars().collect();
            term = (0..was.len())
                .filter(|&at| {
                    let before = at.checked_sub(1).map(|before| was[before]);
                    let after = was.get(at + 1).copied();
                    let open = |c: Option<char>| c.is_none() || chinese(c);
                    was[at] != ' ' || !(open(before) && open(after))
                })
                .map(|at| was[at])
                .collect();
            if term.is_empty() {
                term.push('中');
            }
        }
        let letters: Vec<char> = term.chars().collect();
        let expected = places(&one, &letters, ignore_case);
        let found: Vec<_> = (page.folded().find(&term, ignore_case, usize::MAX))
            .into_iter()
            .map(|at| to_one[at.start]..to_one[at.end - 1] + 1)
            .collect();
        prop_assert_eq!(found, expected, "{:?} in {:?}", term, page.text);
    }
}

/// A term may be long, as a pasted one, and the file chooses the text.
#[test]
#[ignore = "slow"]
fn a_long_term_on_a_repetitive_page_is_searched_for_in_time() {
    let folded = page(&[&"a".repeat(100_000)]).folded();
    let took = crate::testing::cpu_of(|| {
        let term = "a".repeat(10_000);
        assert_eq!(folded.find(&format!("{term}b"), true, usize::MAX), NONE);
        assert_eq!(folded.find(&term, true, usize::MAX).len(), 10);
    });
    // Keeping each way the term may be apart would take a minute.
    assert!(
        crate::testing::timing_off() || took.as_secs_f32() < 5.0,
        "{took:?}"
    );
    assert!(
        crate::testing::timing_off() || took >= std::time::Duration::from_millis(1),
        "{took:?}"
    );
}

/// The search as it was first written, a list of the ways the term may be
/// at a character: slow for a long term, and simple to check by eye.
fn simply(folded: &Folded, term: &str, ignore_case: bool) -> Vec<Range<usize>> {
    let mut characters: Vec<char> = Vec::new();
    for c in term.chars().filter(|&c| c != '\u{ad}') {
        let c = if c.is_whitespace() { ' ' } else { c };
        if c != ' ' || characters.last() != Some(&' ') {
            characters.push(c);
        }
    }
    let length = characters.len();
    // With `behind` characters behind, and past the spaces that may be missing.
    let add = |ways: &mut Vec<(usize, usize)>, mut behind: usize, start: usize| loop {
        match ways.iter_mut().find(|way| way.0 == behind) {
            Some(way) => way.1 = way.1.min(start),
            None => ways.push((behind, start)),
        }
        if !(behind > 0 && behind + 1 < length && characters[behind] == ' ') {
            return;
        }
        behind += 1;
    };
    let mut found = Vec::new();
    let mut from = 0;
    if length == 0 {
        return found;
    }
    loop {
        let mut ways = Vec::new();
        let mut best: Option<Range<usize>> = None;
        for (at, c) in folded.text[from..].char_indices() {
            let at = from + at;
            let left_out = folded.may_leave_out(at);
            let page = if c == '\u{ad}' { '-' } else { c };
            let mut next = Vec::new();
            // The place that starts here goes after those that started before.
            for (behind, start) in ways.iter().copied().chain([(0, at)]) {
                if same(page, characters[behind], ignore_case) {
                    if behind + 1 < length {
                        add(&mut next, behind + 1, start);
                    } else if best.as_ref().is_none_or(|best| start < best.start) {
                        best = Some(start..at + c.len_utf8());
                    }
                }
                if left_out && behind > 0 {
                    add(&mut next, behind, start);
                }
            }
            if let Some(best) = &best {
                next.retain(|&(_, start)| start < best.start);
                if next.is_empty() {
                    break;
                }
            }
            ways = next;
        }
        let Some(place) = best else {
            break;
        };
        from = place.end;
        found.push(folded.spot(place));
    }
    found
}

/// Text of the characters that the search has rules for.
fn mixed(longest: usize) -> impl Strategy<Value = String> {
    let characters = vec![
        'a', 'a', 'a', 'A', 'b', ' ', ' ', '\n', '\n', '-', '\u{2010}', '\u{ad}', '中', '文', 'İ',
    ];
    prop::collection::vec(prop::sample::select(characters), 0..longest).prop_map(String::from_iter)
}

/// A page, and a term that is often in it: a part of its folded text with
/// some characters left out, or any short one. Long ones take more than a
/// word of a set.
fn page_and_term() -> impl Strategy<Value = (String, String)> {
    let long = (mixed(40), 1..12_usize).prop_map(|(text, times)| text.repeat(times));
    let pages = prop_oneof![mixed(60), long];
    let part = (
        any::<prop::sample::Index>(),
        0..200_usize,
        prop::collection::vec(any::<prop::sample::Index>(), 0..4),
    );
    (pages, mixed(8), prop::option::weighted(0.8, part)).prop_map(|(text, short, part)| {
        let Some((from, length, gone)) = part else {
            return (text, short);
        };
        let page = PageText {
            text: text.clone(),
            ..PageText::default()
        };
        let folded: Vec<char> = page.folded().text.chars().collect();
        let from = from.index(folded.len() + 1);
        let mut term: Vec<char> = folded[from..].iter().take(length).copied().collect();
        for gone in gone {
            if !term.is_empty() {
                term.remove(gone.index(term.len()));
            }
        }
        (text, term.into_iter().collect())
    })
}

proptest! {
    /// The search with sets finds what the simple one does.
    #[test]
    fn the_places_are_those_that_a_simple_search_finds(
        (text, term) in page_and_term(),
        ignore_case: bool,
    ) {
        let page = PageText { text, ..PageText::default() };
        let folded = page.folded();
        let found = folded.find(&term, ignore_case, usize::MAX);
        prop_assert_eq!(found, simply(&folded, &term, ignore_case), "{:?} in {:?}", term, page.text);
    }
}
