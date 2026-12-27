//! Which characters of a paragraph or a line of code turn the text or are
//! replaced by a mark, and the notice a code block shows about them.
//!
//! `marks` gives two lists of byte ranges of one text. `turned` is where a
//! direction control turns the text: from the control to its pop character,
//! or to the end of the text when none comes; the ranges do not overlap.
//! `replaced` is each run of characters that a text shows differently, with
//! its `Kind`: `Direction` for the direction controls, `Hidden` for tag
//! characters, selectors and blanks of no width. A replaced range may lie in
//! a turned one, and characters of one kind that touch are one range.
//!
//! The caller applies the two settings to these lists, and this module
//! knows neither:
//!
//! | `hidden_characters` | `bidi` | `Hidden` ranges | `Direction` ranges |
//! |---|---|---|---|
//! | `mark` | `on` | a mark | written, so the text turns; `turned` is highlighted |
//! | `mark` | `off` | a mark | a mark |
//! | `keep` | `on` | written | written, so the text turns |
//! | `keep` | `off` | written | left out |
//!
//! A run of hidden characters is one range, so it is one mark, and
//! `Marks::hidden_characters` counts characters, not ranges. Blanks of no
//! width (U+200B, U+FEFF and the like) are hidden in code only, so the
//! `Place` says which of the two a text is, and inline code of a paragraph
//! is given as byte ranges. A selector is hidden unless it can belong to the
//! character it follows, and what draws nothing between the two does not part
//! them, so the text has to be all of the line or the paragraph: at its start a
//! selector follows nothing. Where a layout writes something else than the
//! document has, `Base` is what the document has there. A U+FEFF that starts
//! the file is never hidden: `starts_file` says that the text is the start of
//! the file.
//!
//! Cheap for text without these characters: `marks` returns an empty
//! `Marks` without allocating.

use std::borrow::Cow;
use std::ops::Range;

/// Where a text is shown: running text, or code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place<'a> {
    /// Running text, with the byte ranges of its inline code, in order and
    /// without overlaps. Blanks of no width are hidden only inside these
    /// ranges. `before` has, in order, the bytes where the text does not show
    /// what the document has before them, and what that is.
    Text {
        code: &'a [Range<usize>],
        before: &'a [(usize, Base)],
    },
    /// A code block, or one line of it.
    Code,
}

impl Place<'_> {
    /// Running text without inline code, which shows the document as it is.
    pub const TEXT: Place<'static> = Place::Text {
        code: &[],
        before: &[],
    };
}

/// What a selector at some place of a text would follow: the last character
/// before the place that draws something or is a selector, or none at the
/// start of the text and after a picture.
///
/// A layout may write something else there than the document has, such as a
/// raised letter or the padding of inline code. It then reads the document
/// with this, and gives it as `before` of [`Place::Text`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Base(Option<char>);

impl Base {
    /// What is before the start of a text, or comes after a picture.
    pub const NOTHING: Base = Base(None);

    /// What is before the text that follows `text`, which itself follows this.
    #[must_use]
    pub fn after(self, text: &str) -> Self {
        let last = text.chars().rev().find(|&c| !draws_nothing(c));
        last.map_or(self, |last| Self(Some(last)))
    }
}

/// Whether what `text` starts with is a selector, or characters that draw
/// nothing and then one, so that what is before the text decides whether the
/// selector is marked.
pub fn starts_with_selector(text: &str) -> bool {
    (text.chars().find(|&c| !draws_nothing(c))).is_some_and(is_selector)
}

/// What a replaced range is: a direction control, or a character that is
/// hidden or shown as a mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A direction control (U+202A to U+202E, U+2066 to U+2069).
    Direction,
    /// A tag character outside a flag, a variation or ideographic selector
    /// that is not allowed here, or a blank of no width in code.
    Hidden,
}

/// A run of characters that a text shows differently, as byte offsets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replaced {
    pub range: Range<usize>,
    pub kind: Kind,
}

/// The marks of one text: the turned and the replaced ranges, in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Marks {
    pub turned: Vec<Range<usize>>,
    pub replaced: Vec<Replaced>,
    /// The number of `Hidden` characters in `replaced`.
    pub hidden_characters: usize,
}

/// The marks of `text`, read as `place` says and with `starts_file` telling
/// whether the text is the start of the file.
pub fn marks(text: &str, place: Place<'_>, starts_file: bool) -> Marks {
    if !text.chars().any(is_candidate) {
        return Marks::default();
    }
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let kinds = classify(&chars, place, starts_file);
    let mut replaced: Vec<Replaced> = Vec::new();
    let mut hidden_characters = 0;
    for (index, kind) in kinds.iter().enumerate() {
        let Some(kind) = *kind else { continue };
        let (at, c) = chars[index];
        let end = at + c.len_utf8();
        if kind == Kind::Hidden {
            hidden_characters += 1;
        }
        match replaced.last_mut() {
            Some(last) if last.kind == kind && last.range.end == at => last.range.end = end,
            _ => replaced.push(Replaced {
                range: at..end,
                kind,
            }),
        }
    }
    Marks {
        turned: turned_ranges(&chars, text.len()),
        replaced,
        hidden_characters,
    }
}

/// `text` as kiri shows it outside the document, in the status line, the
/// contents bar, a panel or on standard error: every direction control and
/// every tag character that is not part of a flag is U+FFFD, whatever the
/// settings are. Only for display: a name is opened and matched as it is
/// written.
pub fn disarmed(text: &str) -> Cow<'_, str> {
    let unsafe_in_a_name = |c: char| is_direction(c) || is_tag(c);
    if !text.chars().any(unsafe_in_a_name) {
        return Cow::Borrowed(text);
    }
    // `marks` leaves the characters of a flag out.
    let marks = marks(text, Place::TEXT, false);
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    for Replaced { range, .. } in marks.replaced {
        out.push_str(&text[done..range.start]);
        out.extend(
            text[range.clone()]
                .chars()
                .map(|c| match unsafe_in_a_name(c) {
                    true => char::REPLACEMENT_CHARACTER,
                    false => c,
                }),
        );
        done = range.end;
    }
    out.push_str(&text[done..]);
    Cow::Owned(out)
}

/// The notice lines of a code block, from the marks of each of its lines
/// (numbered from 1): at most one line for the direction controls, then one
/// for the hidden characters, each naming the lines it is on, or the first of
/// them and how many more there are, and, for the hidden characters, their
/// total. Nothing when no line has a mark.
pub fn notices(lines: impl IntoIterator<Item = (usize, Marks)>) -> Vec<String> {
    let mut turning = Vec::new();
    let mut hiding = Vec::new();
    let mut hidden_characters = 0;
    for (line, marks) in lines {
        if marks.replaced.iter().any(|r| r.kind == Kind::Direction) {
            turning.push(line);
        }
        if marks.hidden_characters > 0 {
            hiding.push(line);
            hidden_characters += marks.hidden_characters;
        }
    }
    let mut notices = Vec::new();
    if !turning.is_empty() {
        let label = line_label(&turning);
        notices.push(format!("⚠ {label}: direction controls reorder the text"));
    }
    if !hiding.is_empty() {
        let label = line_label(&hiding);
        let noun = if hidden_characters == 1 {
            "character"
        } else {
            "characters"
        };
        notices.push(format!("⚠ {label}: {hidden_characters} hidden {noun}"));
    }
    notices
}

/// How many line numbers, or runs of them, a notice names at most, so that a
/// block with marks on many lines does not get a notice of many rows.
const NAMED: usize = 5;

/// "line 3", or "lines 3-7, 9" for the given line numbers: sorted, each once,
/// and a run of consecutive numbers written as its first and last. Past
/// `NAMED` of these, only how many lines are left: "lines 1, 3, 5, 7, 9 and 4
/// more".
fn line_label(numbers: &[usize]) -> String {
    let mut numbers = numbers.to_vec();
    numbers.sort_unstable();
    numbers.dedup();
    let mut parts = Vec::new();
    let mut index = 0;
    while index < numbers.len() && parts.len() < NAMED {
        let first = numbers[index];
        let mut last = first;
        index += 1;
        while index < numbers.len() && numbers[index] == last + 1 {
            last = numbers[index];
            index += 1;
        }
        parts.push(if first == last {
            first.to_string()
        } else {
            format!("{first}-{last}")
        });
    }
    let word = if numbers.len() == 1 { "line" } else { "lines" };
    let more = match numbers.len() - index {
        0 => String::new(),
        left => format!(" and {left} more"),
    };
    format!("{word} {}{more}", parts.join(", "))
}

const FLAG: char = '\u{1F3F4}';
const CANCEL_TAG: char = '\u{E007F}';

/// Whether `c` can be marked, or can decide whether a neighbour is marked.
/// Other characters need no look at their neighbours.
fn is_candidate(c: char) -> bool {
    is_direction(c) || is_tag(c) || is_selector(c) || is_blank(c)
}

fn is_direction(c: char) -> bool {
    matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

fn is_tag(c: char) -> bool {
    matches!(c, '\u{E0000}'..='\u{E007F}')
}

/// A tag character that a flag may use: a digit or a small letter.
fn is_flag_tag(c: char) -> bool {
    matches!(c, '\u{E0030}'..='\u{E0039}' | '\u{E0061}'..='\u{E007A}')
}

fn is_variation_selector(c: char) -> bool {
    matches!(c, '\u{FE00}'..='\u{FE0F}')
}

fn is_ideographic_selector(c: char) -> bool {
    matches!(c, '\u{E0100}'..='\u{E01EF}')
}

fn is_blank(c: char) -> bool {
    matches!(
        c,
        '\u{200B}' | '\u{2060}'
            ..='\u{2064}'
                | '\u{FEFF}'
                | '\u{00AD}'
                | '\u{115F}'
                | '\u{1160}'
                | '\u{3164}'
                | '\u{FFA0}'
    )
}

/// Whether `c` is a CJK ideograph, the base an ideographic selector follows.
fn is_cjk_ideograph(c: char) -> bool {
    matches!(
        c,
        '\u{3400}'..='\u{4DBF}'
            | '\u{4E00}'..='\u{9FFF}'
            | '\u{F900}'..='\u{FAFF}'
            | '\u{20000}'..='\u{2FA1F}'
            | '\u{30000}'..='\u{323AF}'
    )
}

/// Whether `c` is a variation selector or an ideographic one.
fn is_selector(c: char) -> bool {
    is_variation_selector(c) || is_ideographic_selector(c)
}

/// Whether `c` draws nothing and is no selector, so that a selector after it
/// belongs to what comes before it.
fn draws_nothing(c: char) -> bool {
    matches!(c, '\u{200B}'..='\u{200F}' | '\u{061C}') || is_blank(c) || is_direction(c) || is_tag(c)
}

/// Whether `c` starts a line, or stands for a control character, which a
/// layout shows as U+FFFD: a selector after it follows no character, as after
/// a line feed.
fn is_break_or_control(c: char) -> bool {
    matches!(c, '\u{2028}' | '\u{2029}' | char::REPLACEMENT_CHARACTER)
}

/// Whether the selector `selector` may follow what is `before` it.
/// Unicode has no variation sequence that starts with a character below
/// U+1000, but for the digits, `#`, `*`, `©` and `®`.
fn selector_fits(selector: char, before: Base) -> bool {
    let Some(base) = before.0 else { return false };
    if is_ideographic_selector(selector) {
        return is_cjk_ideograph(base);
    }
    match base {
        '0'..='9' | '#' | '*' | '©' | '®' => true,
        _ => base >= '\u{1000}' && !is_selector(base) && !is_break_or_control(base),
    }
}

/// The index of the cancel tag that ends a flag starting at `chars[start]`
/// (U+1F3F4), when three to six flag tags come between them.
fn flag_end(chars: &[(usize, char)], start: usize) -> Option<usize> {
    let mut end = start + 1;
    while chars.get(end).is_some_and(|&(_, c)| is_flag_tag(c)) {
        end += 1;
    }
    let tags = end - (start + 1);
    let closed = chars.get(end).is_some_and(|&(_, c)| c == CANCEL_TAG);
    ((3..=6).contains(&tags) && closed).then_some(end)
}

/// Whether `at` lies in one of `ranges`, which are in order: the first range that
/// ends after `at` is the only one that can hold it.
fn in_ranges(ranges: &[Range<usize>], at: usize) -> bool {
    let next = ranges.partition_point(|range| range.end <= at);
    ranges.get(next).is_some_and(|range| range.start <= at)
}

/// The kind of each character, or `None` when it is shown as it is. A
/// flag's characters are all `None`.
fn classify(chars: &[(usize, char)], place: Place<'_>, starts_file: bool) -> Vec<Option<Kind>> {
    let mut kinds = vec![None; chars.len()];
    let mut before = Base::NOTHING;
    let mut given = match place {
        Place::Code => [].iter(),
        Place::Text { before, .. } => before.iter(),
    }
    .peekable();
    let mut index = 0;
    while index < chars.len() {
        let (at, c) = chars[index];
        while let Some((_, of_document)) = given.next_if(|(from, _)| *from <= at) {
            before = *of_document;
        }
        let kind = if is_direction(c) {
            Some(Kind::Direction)
        } else if c == FLAG {
            if let Some(end) = flag_end(chars, index) {
                before = Base(Some(c));
                index = end + 1;
                continue;
            }
            None
        } else if is_tag(c) {
            Some(Kind::Hidden)
        } else if is_selector(c) {
            (!selector_fits(c, before)).then_some(Kind::Hidden)
        } else if is_blank(c) {
            let in_code = match place {
                Place::Code => true,
                Place::Text { code, .. } => in_ranges(code, at),
            };
            let file_start = starts_file && index == 0 && c == '\u{FEFF}';
            (in_code && !file_start).then_some(Kind::Hidden)
        } else {
            None
        };
        kinds[index] = kind;
        if !draws_nothing(c) {
            before = Base(Some(c));
        }
        index += 1;
    }
    kinds
}

/// An entry of the stack: an embedding or an isolate that is not ended yet,
/// with its level and the byte offset of its opening control.
#[derive(Clone, Copy)]
struct Opened {
    level: u8,
    isolate: bool,
    start: usize,
}

/// The least even level above `level`: the level of a left-to-right embedding
/// or isolate.
fn even_above(level: u8) -> u8 {
    (level + 2) & !1
}

/// The least odd level above `level`: the level of a right-to-left embedding
/// or isolate.
fn odd_above(level: u8) -> u8 {
    (level + 1) | 1
}

/// The deepest level UAX #9 allows.
const MAX_LEVEL: u8 = 125;

/// The byte ranges that the direction controls turn, by the matching rules
/// of UAX #9 (X1 to X8) without the paragraph's level: an embedding is ended
/// by U+202C, an isolate by U+2069, and a U+202C inside an isolate does not
/// end it. An opener that is not ended runs to `len`. A stray pop turns
/// nothing. A line or paragraph break ends every open range before it and
/// starts the state again. Openers beyond the deepest level are not on the
/// stack; their ranges lie inside the one that holds them, so the merge does
/// not see them. U+2068 (FSI) counts as a left-to-right isolate for the depth check;
/// UAX #9 would read its first strong character.
fn turned_ranges(chars: &[(usize, char)], len: usize) -> Vec<Range<usize>> {
    let mut stack: Vec<Opened> = Vec::new();
    let mut overflow_isolates = 0usize;
    let mut overflow_embeddings = 0usize;
    let mut valid_isolates = 0usize;
    let mut spans: Vec<Range<usize>> = Vec::new();
    for &(at, c) in chars {
        let end = at + c.len_utf8();
        let top = stack.last().map_or(0, |open| open.level);
        let may_push = overflow_isolates == 0 && overflow_embeddings == 0;
        match c {
            '\u{202A}' | '\u{202B}' | '\u{202D}' | '\u{202E}' => {
                let level = if matches!(c, '\u{202B}' | '\u{202E}') {
                    odd_above(top)
                } else {
                    even_above(top)
                };
                if level <= MAX_LEVEL && may_push {
                    stack.push(Opened {
                        level,
                        isolate: false,
                        start: at,
                    });
                } else if overflow_isolates == 0 {
                    overflow_embeddings += 1;
                }
            }
            '\u{2066}'..='\u{2068}' => {
                let level = if c == '\u{2067}' {
                    odd_above(top)
                } else {
                    even_above(top)
                };
                if level <= MAX_LEVEL && may_push {
                    valid_isolates += 1;
                    stack.push(Opened {
                        level,
                        isolate: true,
                        start: at,
                    });
                } else {
                    overflow_isolates += 1;
                }
            }
            '\u{2069}' => {
                if overflow_isolates > 0 {
                    overflow_isolates -= 1;
                } else if valid_isolates > 0 {
                    overflow_embeddings = 0;
                    while let Some(open) = stack.pop() {
                        spans.push(open.start..end);
                        if open.isolate {
                            break;
                        }
                    }
                    valid_isolates -= 1;
                }
            }
            '\u{202C}' => {
                if overflow_isolates == 0 && overflow_embeddings > 0 {
                    overflow_embeddings -= 1;
                } else if overflow_isolates == 0 && stack.last().is_some_and(|open| !open.isolate) {
                    spans.extend(stack.pop().map(|open| open.start..end));
                }
            }
            // A line or paragraph break ends the paragraph of the bidi algorithm:
            // every open range ends before it, and the state starts again.
            '\n' | '\u{2029}' => {
                spans.extend(stack.drain(..).map(|open| open.start..at));
                overflow_isolates = 0;
                overflow_embeddings = 0;
                valid_isolates = 0;
            }
            _ => {}
        }
    }
    spans.extend(stack.iter().map(|open| open.start..len));
    spans.sort_by_key(|span| span.start);
    let mut merged: Vec<Range<usize>> = Vec::new();
    for span in spans {
        match merged.last_mut() {
            Some(last) if span.start <= last.end => last.end = last.end.max(span.end),
            _ => merged.push(span),
        }
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::props_config;
    use proptest::prelude::*;

    const TEXT: Place<'static> = Place::TEXT;
    const CODE: Place<'static> = Place::Code;
    const CANCEL: char = '\u{E007F}';

    /// `s` as tag characters: `g` becomes U+E0067, `0` becomes U+E0030.
    fn tags(s: &str) -> String {
        s.chars()
            .map(|c| char::from_u32(0xE0000 + c as u32).unwrap())
            .collect()
    }

    /// A flag made of U+1F3F4, the tags `s` and the cancel tag.
    fn flag(s: &str) -> String {
        format!("\u{1F3F4}{}{CANCEL}", tags(s))
    }

    fn turned<'a>(text: &'a str, place: Place<'_>) -> Vec<&'a str> {
        marks(text, place, false)
            .turned
            .into_iter()
            .map(|r| &text[r])
            .collect()
    }

    fn replaced<'a>(text: &'a str, place: Place<'_>) -> Vec<(&'a str, Kind)> {
        marks(text, place, false)
            .replaced
            .into_iter()
            .map(|r| (&text[r.range], r.kind))
            .collect()
    }

    #[test]
    fn disarmed_replaces_every_direction_control_and_tag_character_but_not_a_flag() {
        let flag = "\u{1F3F4}\u{E0075}\u{E0073}\u{E0063}\u{E007F}";
        let flag = format!(
            "{}{flag}",
            "\u{1F3F4}\u{E0067}\u{E0062}\u{E0065}\u{E006E}\u{E0067}\u{E007F}"
        );
        for c in ('\u{202A}'..='\u{202E}').chain('\u{2066}'..='\u{2069}') {
            assert_eq!(disarmed(&format!("a{c}b")), "a\u{fffd}b", "{c:?}");
        }
        assert_eq!(disarmed("a\u{E0041}\u{E007F}"), "a\u{fffd}\u{fffd}");
        // What never turns or hides a name stays, as do flags.
        let kept = format!("ä\u{200B}\u{200D}\u{200F}\u{FE0F}\u{FE0F} {flag}");
        assert_eq!(disarmed(&kept), kept);
        assert_eq!(disarmed("notes.md"), "notes.md");
    }

    #[test]
    fn text_without_such_characters_gives_no_marks_and_no_allocation() {
        let plain = "plain text, ünïcode 漢字 😀 e\u{301} \u{200D}\u{200E}\u{200F}\u{61C}";
        for place in [TEXT, CODE] {
            let m = marks(plain, place, false);
            assert_eq!(m, Marks::default());
            assert_eq!(m.turned.capacity(), 0);
            assert_eq!(m.replaced.capacity(), 0);
        }
    }

    #[test]
    fn embeddings_and_overrides_turn_text_to_their_pop_character() {
        for opener in ['\u{202A}', '\u{202B}', '\u{202D}', '\u{202E}'] {
            let text = format!("a{opener}bc\u{202C}d");
            assert_eq!(turned(&text, TEXT), [format!("{opener}bc\u{202C}")]);
        }
    }

    #[test]
    fn isolates_turn_text_to_their_pop_character() {
        for opener in ['\u{2066}', '\u{2067}', '\u{2068}'] {
            let text = format!("a{opener}bc\u{2069}d");
            assert_eq!(turned(&text, TEXT), [format!("{opener}bc\u{2069}")]);
        }
    }

    #[test]
    fn every_direction_control_is_replaced_as_a_direction_control() {
        let controls = [
            '\u{202A}', '\u{202B}', '\u{202C}', '\u{202D}', '\u{202E}', '\u{2066}', '\u{2067}',
            '\u{2068}', '\u{2069}',
        ];
        for control in controls {
            let text = format!("a{control}b");
            assert_eq!(
                replaced(&text, TEXT),
                [(control.to_string().as_str(), Kind::Direction)]
            );
            assert_eq!(
                replaced(&text, CODE),
                [(control.to_string().as_str(), Kind::Direction)]
            );
        }
    }

    #[test]
    fn a_pop_character_does_not_end_an_isolate() {
        let text = "\u{2066}\u{202C}x\u{2069}";
        assert_eq!(turned(text, TEXT), [text]);
    }

    #[test]
    fn a_pdi_does_not_end_an_embedding_without_an_isolate() {
        let text = "\u{202B}\u{2069}x\u{202C}";
        assert_eq!(turned(text, TEXT), [text]);
    }

    #[test]
    fn a_line_or_paragraph_break_ends_the_turned_ranges_and_the_state() {
        for brk in ['\n', '\u{2029}'] {
            let text = format!("\u{2066}{brk}\u{202E}abc\u{2069}def");
            assert_eq!(
                turned(&text, TEXT),
                ["\u{2066}", "\u{202E}abc\u{2069}def"],
                "{brk:?}"
            );
        }
    }

    #[test]
    fn a_pdi_ends_the_embeddings_inside_its_isolate_too() {
        let text = "\u{2067}\u{202B}x\u{2069}y";
        assert_eq!(turned(text, TEXT), ["\u{2067}\u{202B}x\u{2069}"]);
    }

    #[test]
    fn an_unpaired_control_turns_text_to_the_end() {
        assert_eq!(turned("a\u{202D}bc", TEXT), ["\u{202D}bc"]);
        assert_eq!(turned("a\u{2066}b", CODE), ["\u{2066}b"]);
    }

    #[test]
    fn a_stray_pop_character_is_replaced_but_turns_nothing() {
        let text = "a\u{202C}b\u{2069}c";
        assert!(turned(text, TEXT).is_empty());
        assert_eq!(
            replaced(text, TEXT),
            [("\u{202C}", Kind::Direction), ("\u{2069}", Kind::Direction)]
        );
    }

    #[test]
    fn nested_turned_ranges_are_merged_into_one() {
        let text = "\u{202A}\u{202B}x\u{202C}y\u{202C}z";
        assert_eq!(turned(text, TEXT), ["\u{202A}\u{202B}x\u{202C}y\u{202C}"]);
    }

    #[test]
    fn touching_controls_of_one_kind_are_one_replaced_range() {
        let text = "a\u{202A}\u{202B}b";
        assert_eq!(
            replaced(text, TEXT),
            [("\u{202A}\u{202B}", Kind::Direction)]
        );
        assert_eq!(turned(text, TEXT), ["\u{202A}\u{202B}b"]);
    }

    #[test]
    fn a_deep_nesting_is_turned_in_order() {
        let text = format!("{}x{}", "\u{202B}".repeat(200), "\u{202C}".repeat(200));
        assert_eq!(turned(&text, TEXT), [text.as_str()]);
        assert_eq!(replaced(&text, TEXT).len(), 2);
    }

    #[test]
    fn a_tag_character_is_hidden_in_code_and_in_text() {
        for place in [TEXT, CODE] {
            assert_eq!(
                replaced("a\u{E0001}b", place),
                [("\u{E0001}", Kind::Hidden)]
            );
            assert_eq!(
                replaced("a\u{E0041}b", place),
                [("\u{E0041}", Kind::Hidden)]
            );
            assert_eq!(
                replaced("a\u{E007F}b", place),
                [("\u{E007F}", Kind::Hidden)]
            );
        }
    }

    #[test]
    fn a_run_of_tag_characters_is_one_hidden_range() {
        let text = format!("a{}b", tags("gb"));
        assert_eq!(replaced(&text, TEXT), [(tags("gb").as_str(), Kind::Hidden)]);
    }

    #[test]
    fn a_flag_with_three_to_six_tags_is_not_hidden() {
        let flags = [flag("gbeng"), flag("012"), flag("abcdef"), flag("gbsct")];
        for text in flags {
            assert!(replaced(&text, TEXT).is_empty(), "{text:?}");
            assert!(replaced(&text, CODE).is_empty(), "{text:?}");
        }
    }

    #[test]
    fn a_flag_with_two_or_seven_tags_or_capitals_is_hidden_after_its_base() {
        for s in ["gb", "abcdefg", "ABC"] {
            let text = format!("\u{1F3F4}{}{CANCEL}", tags(s));
            let hidden = format!("{}{CANCEL}", tags(s));
            assert_eq!(
                replaced(&text, TEXT),
                [(hidden.as_str(), Kind::Hidden)],
                "{s}"
            );
        }
    }

    #[test]
    fn a_variation_selector_is_hidden_from_the_second_in_a_row() {
        assert!(replaced("\u{2764}\u{FE0F}", TEXT).is_empty());
        assert_eq!(
            replaced("\u{2764}\u{FE0F}\u{FE0F}", TEXT),
            [("\u{FE0F}", Kind::Hidden)]
        );
        assert_eq!(
            replaced("\u{2764}\u{FE0F}\u{FE0F}\u{FE0F}", CODE),
            [("\u{FE0F}\u{FE0F}", Kind::Hidden)]
        );
        // A row may have selectors of both kinds.
        assert_eq!(
            replaced("\u{6F22}\u{E0100}\u{FE00}", TEXT),
            [("\u{FE00}", Kind::Hidden)]
        );
    }

    #[test]
    fn a_row_of_selectors_goes_on_over_characters_that_draw_nothing() {
        let nothing = [
            '\u{200B}',
            '\u{200C}',
            '\u{200D}',
            '\u{200E}',
            '\u{200F}',
            '\u{61C}',
            '\u{2060}',
            '\u{2064}',
            '\u{FEFF}',
            '\u{AD}',
            '\u{115F}',
            '\u{1160}',
            '\u{3164}',
            '\u{FFA0}',
            '\u{202E}',
            '\u{202C}',
            '\u{2066}',
            '\u{2069}',
            '\u{E0041}',
            '\u{E007F}',
        ];
        for between in nothing {
            for place in [TEXT, CODE] {
                // The skipped character is marked, or not, as it is alone.
                let alone = marks(&format!("x{between}y"), place, false).hidden_characters;
                let hidden = |text: &str| marks(text, place, false).hidden_characters - alone;
                let row = format!("\u{2764}\u{FE0F}{between}\u{FE0F}");
                assert_eq!(hidden(&row), 1, "{between:?} in {place:?}");
                let after_a_letter = format!("a{between}\u{FE0F}");
                assert_eq!(hidden(&after_a_letter), 1, "{between:?} in {place:?}");
                let first = format!("\u{2764}{between}\u{FE0F}");
                assert_eq!(hidden(&first), 0, "{between:?} in {place:?}");
                let ideographic = format!("\u{6F22}{between}\u{E0100}");
                assert_eq!(hidden(&ideographic), 0, "{between:?} in {place:?}");
            }
        }
    }

    #[test]
    fn a_selector_after_a_character_below_u1000_is_hidden() {
        for selector in ['\u{FE00}', '\u{FE0E}', '\u{FE0F}', '\u{E0100}', '\u{E01EF}'] {
            let mark = selector.to_string();
            for base in [
                "a", "Z", "ä", "e\u{301}", "ω", "ж", " ", "\u{A0}", ".", "-", "\t", "\n",
                "\u{FFF}", "\u{2028}", "\u{2029}", "\u{1}", "\u{FFFD}", "",
            ] {
                for place in [TEXT, CODE] {
                    assert_eq!(
                        replaced(&format!("{base}{selector}b"), place),
                        [(mark.as_str(), Kind::Hidden)],
                        "{selector:?} after {base:?}"
                    );
                }
            }
            let word: String = "word".chars().flat_map(|c| [c, selector]).collect();
            assert_eq!(replaced(&word, TEXT).len(), 4, "{selector:?}");
        }
    }

    #[test]
    fn emoji_keycaps_and_other_sequences_keep_their_selector() {
        for text in [
            "1️⃣",
            "#️⃣",
            "*️⃣",
            "©️",
            "®️",
            "❤️",
            "‼️",
            "🏳️‍🌈",
            "❤️‍🔥",
            "👩‍⚕️",
            "0︀",
            "漢󠄀",
            "a1️⃣ b",
            "👁️‍🗨️",
            "1️⃣2️⃣",
            "❤️❤️",
        ] {
            assert!(text.chars().any(is_candidate), "{text:?}");
            for place in [TEXT, CODE] {
                assert!(replaced(text, place).is_empty(), "{text:?}");
            }
        }
        // A flag takes the first selector after it, and no other.
        let flag = format!("{}\u{FE0F}", flag("gbeng"));
        assert!(replaced(&flag, TEXT).is_empty());
        assert_eq!(replaced(&format!("{flag}\u{FE0F}"), TEXT).len(), 1);
    }

    #[test]
    fn an_ideographic_selector_after_an_ideograph_is_not_hidden() {
        assert!(replaced("\u{6F22}\u{E0100}", TEXT).is_empty());
        assert!(replaced("\u{20000}\u{E0100}", CODE).is_empty());
        assert_eq!(replaced("a\u{E0100}", TEXT), [("\u{E0100}", Kind::Hidden)]);
        assert_eq!(
            replaced("\u{6F22}\u{E0100}\u{E0101}", TEXT),
            [("\u{E0101}", Kind::Hidden)]
        );
        assert_eq!(replaced("\u{E01EF}", TEXT), [("\u{E01EF}", Kind::Hidden)]);
    }

    #[test]
    fn selectors_outside_their_ranges_are_not_marked() {
        assert!(replaced("a\u{E01F0}", TEXT).is_empty());
        assert!(replaced("a\u{E0080}", TEXT).is_empty());
    }

    #[test]
    fn a_blank_of_no_width_is_hidden_in_code_and_not_in_text() {
        let blanks = [
            '\u{200B}', '\u{2060}', '\u{2061}', '\u{2062}', '\u{2063}', '\u{2064}', '\u{FEFF}',
            '\u{00AD}', '\u{115F}', '\u{1160}', '\u{3164}', '\u{FFA0}',
        ];
        for blank in blanks {
            let text = format!("a{blank}b");
            assert!(replaced(&text, TEXT).is_empty(), "{blank:?} in text");
            assert_eq!(
                replaced(&text, CODE),
                [(blank.to_string().as_str(), Kind::Hidden)],
                "{blank:?} in code"
            );
        }
    }

    #[test]
    fn many_inline_code_ranges_mark_only_the_blanks_inside_them() {
        // Segment `i` is "a" then U+200B; the blanks of the even segments are
        // inline code. Each blank is 3 bytes, after 1 byte of "a".
        let segments = 20_000;
        let text = "a\u{200B}".repeat(segments);
        let code: Vec<Range<usize>> = (0..segments)
            .filter(|i| i % 2 == 0)
            .map(|i| 4 * i + 1..4 * i + 4)
            .collect();
        let place = Place::Text {
            code: &code,
            before: &[],
        };
        let m = marks(&text, place, false);
        let expected: Vec<Replaced> = code
            .iter()
            .map(|range| Replaced {
                range: range.clone(),
                kind: Kind::Hidden,
            })
            .collect();
        assert_eq!(m.replaced, expected);
        assert_eq!(m.hidden_characters, segments / 2);
    }

    #[test]
    fn a_blank_in_inline_code_is_hidden_and_one_outside_it_is_not() {
        // The first U+200B is the inline code `\u{200B}`; the second is text.
        let text = "a \u{200B}b\u{200B}c";
        let inline = Place::Text {
            code: std::slice::from_ref(&(2..5)),
            before: &[],
        };
        assert_eq!(replaced(text, inline), [("\u{200B}", Kind::Hidden)]);
        assert_eq!(marks(text, inline, false).replaced[0].range, 2..5);
    }

    #[test]
    fn a_byte_order_mark_that_starts_the_file_is_not_hidden() {
        assert!(marks("\u{FEFF}x", CODE, true).replaced.is_empty());
        assert_eq!(
            marks("\u{FEFF}x", CODE, false).replaced,
            [Replaced {
                range: 0..3,
                kind: Kind::Hidden
            }]
        );
        assert_eq!(
            marks("x\u{FEFF}", CODE, true).replaced,
            [Replaced {
                range: 1..4,
                kind: Kind::Hidden
            }]
        );
    }

    #[test]
    fn joiners_and_marks_of_writing_are_never_marked() {
        for c in ['\u{200C}', '\u{200D}', '\u{200E}', '\u{200F}', '\u{61C}'] {
            let text = format!("e{c}f");
            assert!(replaced(&text, TEXT).is_empty(), "{c:?} in text");
            assert!(replaced(&text, CODE).is_empty(), "{c:?} in code");
        }
    }

    fn line_marks(text: &str) -> Marks {
        marks(text, CODE, false)
    }

    #[test]
    fn a_block_gives_one_line_per_kind_with_its_lines_in_runs() {
        let blanks = |n: usize| "\u{200B}".repeat(n);
        let lines = [
            (1, line_marks("plain")),
            (3, line_marks(&format!("\u{202E}{}", blanks(6)))),
            (4, line_marks("\u{202E}")),
            (5, line_marks(&format!("\u{202E}{}", blanks(10)))),
            (6, line_marks("\u{202E}")),
            (7, line_marks("\u{202E}")),
            (9, line_marks("\u{202E}")),
        ];
        assert_eq!(
            notices(lines),
            [
                "⚠ lines 3-7, 9: direction controls reorder the text",
                "⚠ lines 3, 5: 16 hidden characters"
            ]
        );
    }

    #[test]
    fn a_notice_names_a_few_lines_and_counts_the_rest() {
        let of = |count: usize| notices((0..count).map(|n| (2 * n + 1, line_marks("\u{200B}"))));
        assert_eq!(of(5), ["⚠ lines 1, 3, 5, 7, 9: 5 hidden characters"]);
        assert_eq!(
            of(500),
            ["⚠ lines 1, 3, 5, 7, 9 and 495 more: 500 hidden characters"]
        );
    }

    #[test]
    fn a_single_line_and_a_single_character_are_singular() {
        assert_eq!(
            notices([(3, line_marks("a\u{202E}b"))]),
            ["⚠ line 3: direction controls reorder the text"]
        );
        assert_eq!(
            notices([(2, line_marks("a\u{200B}"))]),
            ["⚠ line 2: 1 hidden character"]
        );
        let tagged = format!("a{}b", tags("gbg"));
        assert_eq!(
            notices([(5, line_marks(&tagged))]),
            ["⚠ line 5: 3 hidden characters"]
        );
    }

    #[test]
    fn a_block_without_marks_has_no_notice() {
        assert!(notices([]).is_empty());
        assert!(notices([(1, line_marks("plain"))]).is_empty());
        assert_eq!(
            notices([(1, line_marks("a\u{202C}"))]),
            ["⚠ line 1: direction controls reorder the text"]
        );
    }

    fn piece() -> impl Strategy<Value = String> {
        prop_oneof![
            3 => "[a-z ]{1,4}",
            2 => Just("\u{202A}".to_owned()),
            2 => Just("\u{202B}".to_owned()),
            2 => Just("\u{202C}".to_owned()),
            1 => Just("\u{202E}".to_owned()),
            2 => Just("\u{2066}".to_owned()),
            2 => Just("\u{2067}".to_owned()),
            2 => Just("\u{2069}".to_owned()),
            1 => Just("\u{1F3F4}".to_owned()),
            1 => Just(tags("gbeng")),
            1 => Just(tags("gb")),
            1 => Just(CANCEL.to_string()),
            2 => Just("\u{FE0F}".to_owned()),
            1 => Just("a\u{FE0F}b\u{FE0F}".to_owned()),
            1 => Just("\u{FE0F}\u{200D}\u{FE0F}".to_owned()),
            1 => prop::sample::select(vec!["1️⃣", "©️", "❤️", "🏳️‍🌈", "👩‍⚕️", "0︀"]).prop_map(str::to_owned),
            1 => Just("\u{6F22}".to_owned()),
            1 => Just("\u{E0100}".to_owned()),
            1 => Just("\u{200B}".to_owned()),
            1 => Just("\u{200D}".to_owned()),
            1 => Just("\n".to_owned()),
            1 => Just("\u{2029}".to_owned()),
            1 => Just("\u{FEFF}".to_owned()),
            1 => Just("é".to_owned()),
            1 => Just("漢".to_owned()),
            1 => "\\PC{1,2}",
        ]
    }

    fn in_order(ranges: &[(usize, usize)], text: &str) -> bool {
        ranges.iter().all(|&(s, e)| {
            s < e && e <= text.len() && text.is_char_boundary(s) && text.is_char_boundary(e)
        })
    }

    proptest! {
        #![proptest_config(props_config())]

        #[test]
        fn the_lists_are_in_order_on_character_boundaries_and_without_overlaps(
            pieces in prop::collection::vec(piece(), 0..40),
            code in any::<bool>(),
            starts_file in any::<bool>(),
        ) {
            let text: String = pieces.concat();
            let place = if code { CODE } else { TEXT };
            let m = marks(&text, place, starts_file);

            let turned: Vec<(usize, usize)> = m.turned.iter().map(|r| (r.start, r.end)).collect();
            prop_assert!(in_order(&turned, &text));
            for pair in turned.windows(2) {
                prop_assert!(pair[0].1 < pair[1].0, "turned overlap: {turned:?}");
            }

            let replaced: Vec<(usize, usize)> =
                m.replaced.iter().map(|r| (r.range.start, r.range.end)).collect();
            prop_assert!(in_order(&replaced, &text));
            for (pair, kinds) in replaced.windows(2).zip(m.replaced.windows(2)) {
                prop_assert!(pair[0].1 <= pair[1].0, "replaced overlap: {replaced:?}");
                prop_assert!(
                    pair[0].1 < pair[1].0 || kinds[0].kind != kinds[1].kind,
                    "touching ranges of one kind: {replaced:?}"
                );
            }

            let hidden: usize = m
                .replaced
                .iter()
                .filter(|r| r.kind == Kind::Hidden)
                .map(|r| text[r.range.clone()].chars().count())
                .sum();
            prop_assert_eq!(m.hidden_characters, hidden);
        }
    }
}
