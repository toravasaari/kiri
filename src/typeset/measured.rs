//! Tests of a layout that only measures the stretches of a large code block:
//! it has the lines of the whole layout, lays them out when asked, and its
//! map finds the lines of a stretch that is only measured.

use crate::typeset::caps::Capabilities;
use crate::typeset::driver::{self, Colouring, Content};
use crate::typeset::inputs::Inputs;
use crate::typeset::laid::Laid;
use crate::typeset::model::{Block, Document};
use crate::typeset::parse::parse;
use crate::typeset::position::Pos;
use crate::typeset::stretch;
use crate::typeset::style::Line;
use crate::typeset::wrap;

fn inputs() -> Inputs {
    Inputs::new(Capabilities::kitty(60))
}

/// `count` lines of Rust: some long enough to wrap, some with tabs, some
/// empty, and a comment that goes on over each line where a stretch is cut.
fn rust(count: usize) -> String {
    let mut code = String::new();
    for line in 0..count {
        let text = match line % 512 {
            510 => "/* a comment that goes on".to_owned(),
            511 => "   still the comment".to_owned(),
            0 if line > 0 => "   and still".to_owned(),
            1 if line > 1 => "   the end */ fn after() {}".to_owned(),
            _ if line % 97 == 0 => {
                format!("\tlet tabbed{line} = \"a\\tb\"; // {}", "word ".repeat(20))
            }
            _ if line % 89 == 0 => String::new(),
            _ if line % 53 == 0 => format!("let wide{line} = \"{}\";", "日本語 ".repeat(18)),
            _ => format!("fn f{line}() {{ let x = {line}; }}"),
        };
        code.push_str(&text);
        code.push('\n');
    }
    code
}

/// `code` with characters that turn or hide text in many of its lines: marks
/// that take cells, also before a tab and where the line wraps, and turned
/// text.
fn with_marks(code: &str) -> String {
    (code.lines().enumerate())
        .map(|(number, line)| match number % 5 {
            1 => format!("{line}\u{202E} \"{}\"\n", "a\u{200B}".repeat(number % 80)),
            3 => format!("\u{200B}\t\u{FE0F}b\u{E0041}\u{E0042}{line}\u{2066}\u{2069}\u{200B}\r\n"),
            _ => format!("{line}\n"),
        })
        .collect()
}

fn code_block(language: Option<&str>, code: &str, whole_file: bool) -> Document {
    Document::new(vec![Block::CodeBlock {
        language: language.map(str::to_owned),
        code: code.into(),
        whole_file,
    }])
}

/// A document of a paragraph, the code block and a paragraph.
fn between(block: Document) -> Document {
    let mut blocks = parse("Before.\n").blocks;
    blocks.extend(block.blocks);
    blocks.extend(parse("After.\n").blocks);
    Document::new(blocks)
}

/// The documents the tests lay out: a fenced block between paragraphs, a
/// file shown as code and one shown as text.
fn documents() -> Vec<(&'static str, Document)> {
    let code = rust(2700);
    let marked = with_marks(&code);
    vec![
        ("marked", between(code_block(Some("rust"), &marked, false))),
        ("a marked file of text", code_block(None, &marked, true)),
        ("fenced", between(code_block(Some("rust"), &code, false))),
        ("a file of code", code_block(Some("rust"), &code, true)),
        ("a file of text", code_block(None, &code, true)),
    ]
}

fn measured(document: &Document) -> Laid {
    driver::laid_measured(Content::Document(document), 0, &inputs())
}

fn whole(document: &Document) -> Laid {
    driver::laid(Content::Document(document), &inputs())
}

/// How many of `lines` are only measured.
fn only_measured(lines: &[Line]) -> usize {
    lines.iter().filter(|line| line.measured.is_some()).count()
}

#[test]
#[ignore = "slow"]
fn a_measured_layout_has_as_many_lines_as_the_whole_one_and_most_hold_nothing() {
    for (what, document) in documents() {
        let (part, all) = (measured(&document), whole(&document));
        assert_eq!(part.len(), all.len(), "{what}");
        assert!(part.is_whole(), "{what}");
        let stretches = part.measured();
        assert!(stretches.len() >= 3, "{what}: {stretches:?}");
        let held: usize = stretches.iter().map(ExactSizeIterator::len).sum();
        assert_eq!(held, only_measured(part.lines()), "{what}");
        assert!(held > all.len() / 2, "{what}: {held} of {}", all.len());
        let caps = &inputs().caps;
        assert_eq!(part.height(caps), all.height(caps), "{what}");
        for (at, (line, eager)) in part.lines().iter().zip(all.lines()).enumerate() {
            assert_eq!(line.block, eager.block, "{what}: block of line {at}");
            assert!(
                line.measured.is_none() || line.spans.is_empty(),
                "{what}: line {at}"
            );
        }
        // The first stretch is laid out, as the whole layout has it.
        let first = stretches[0].start;
        assert!(first >= stretch::LINES, "{what}");
        assert_eq!(part.lines()[..first], all.lines()[..first], "{what}");
    }
}

/// The colouring a test gives a layout: `budget`, on the wall clock.
fn colouring(budget: std::time::Duration) -> Colouring<'static> {
    Colouring {
        budget,
        now: &std::time::Instant::now,
    }
}

/// Does all the work the layout has for a view among `near`.
fn worked(
    part: &mut Laid,
    content: Content,
    near: std::ops::Range<usize>,
    budget: std::time::Duration,
) {
    let inputs = inputs();
    let mut pieces = 0;
    while part.pending(near.clone(), budget) {
        part.work(content, &inputs, near.clone(), colouring(budget));
        pieces += 1;
        assert!(pieces < 10_000, "the work of a layout ends");
    }
}

/// The text of `lines`, a line each.
fn texts(lines: &[Line]) -> Vec<String> {
    (lines.iter())
        .map(|line| crate::typeset::style::text(&line.spans))
        .collect()
}

/// How many of `lines` have text in more than one colour.
fn coloured(lines: &[Line]) -> usize {
    let colours = |line: &Line| {
        let mut colours: Vec<_> = (line.spans.iter())
            .filter(|span| !span.text.trim().is_empty())
            .map(|span| format!("{:?}", span.style.fg))
            .collect();
        colours.dedup();
        colours.len()
    };
    lines.iter().filter(|line| colours(line) > 1).count()
}

#[test]
#[ignore = "slow"]
fn a_reader_who_reads_on_meets_the_colours_of_the_whole_layout_and_no_line_moves() {
    // No time to take the highlighting on from the top: it comes with the
    // stretches that are laid out, each from the one before it.
    for (what, document) in documents() {
        let content = Content::Document(&document);
        let (mut part, all) = (measured(&document), whole(&document));
        let inputs = inputs();
        let lines = all.len();
        let mut top = 0;
        while top < lines {
            let near = top..top + 40;
            part.show(content, &inputs, near.clone());
            worked(&mut part, content, near.clone(), std::time::Duration::ZERO);
            assert_eq!(part.len(), lines, "{what}");
            let near = near.start..near.end.min(lines);
            assert_eq!(
                part.lines()[near.clone()],
                all.lines()[near.clone()],
                "{what}: lines {near:?}"
            );
            top += 300;
        }
        // Asked again for what it has, the layout changes nothing.
        let end = lines - 40..lines;
        part.show(content, &inputs, end.clone());
        assert!(
            part.show(content, &inputs, end.clone()).is_empty(),
            "{what}"
        );
        assert!(!part.pending(end, std::time::Duration::ZERO), "{what}");
    }
}

/// From the first line of the first range to the end of the last.
fn hull(ranges: &[std::ops::Range<usize>]) -> Option<std::ops::Range<usize>> {
    let first = ranges.iter().map(|lines| lines.start).min()?;
    let last = ranges.iter().map(|lines| lines.end).max()?;
    Some(first..last)
}

#[test]
fn a_jump_says_each_stretch_it_changed_and_not_the_lines_between_them() {
    let document = code_block(Some("rust"), &rust(20_000), true);
    let content = Content::Document(&document);
    let (mut part, inputs) = (measured(&document), inputs());
    let first = part.len() / 4;
    part.show(content, &inputs, first..first + 40);
    // The jump to the end lays out the last stretch and lets go of the first.
    let end = part.len() - 40..part.len();
    let said = part.show(content, &inputs, end.clone());
    let all = hull(&said).expect("the stretch at the end is laid out");
    let said_lines: usize = said.iter().map(|lines| lines.len()).sum();
    assert!(all.end > end.start, "{said:?}");
    assert!(
        said_lines * 4 < all.len(),
        "{said_lines} lines said of the {} between its first and last: {said:?}",
        all.len()
    );
    assert!(said.iter().all(|lines| lines.len() < 1000), "{said:?}");
}

#[test]
fn show_and_work_say_the_lines_they_changed_and_no_others_change() {
    let document = code_block(Some("rust"), &rust(2700), true);
    let content = Content::Document(&document);
    let (mut part, inputs) = (measured(&document), inputs());
    let middle = part.len() / 2;
    let near = middle..middle + 40;
    let (before, shown) = (
        part.lines().to_vec(),
        part.show(content, &inputs, near.clone()),
    );
    // The lines of the stretch that was wanted are among those said.
    let shown = hull(&shown).expect("the stretch is laid out");
    assert!(
        shown.start <= near.start && near.end <= shown.end,
        "{shown:?}"
    );
    assert!(shown.end <= part.len(), "{shown:?}");
    // The others are as they were.
    assert_eq!(part.lines()[..shown.start], before[..shown.start]);
    assert_eq!(part.lines()[shown.end..], before[shown.end..]);
    // Laid out, there is nothing more to say of it.
    assert!(part.show(content, &inputs, near.clone()).is_empty());
    // The work colours lines of the stretch near the view, and says which.
    let before = part.lines().to_vec();
    let budget = std::time::Duration::ZERO;
    let worked = part.work(content, &inputs, near.clone(), colouring(budget));
    let worked = worked.expect("the stretch has colouring to do");
    assert!(!worked.is_empty() && worked.end <= part.len(), "{worked:?}");
    assert_eq!(part.lines()[..worked.start], before[..worked.start]);
    assert_eq!(part.lines()[worked.end..], before[worked.end..]);
}

#[test]
#[ignore = "slow"]
fn a_stretch_jumped_to_is_shown_without_colours_at_once_and_coloured_by_the_work() {
    let document = code_block(Some("rust"), &rust(2700), true);
    let content = Content::Document(&document);
    let (mut part, all) = (measured(&document), whole(&document));
    let middle = all.len() / 2;
    let near = middle..middle + 40;
    assert!(!part.show(content, &inputs(), near.clone()).is_empty());
    // At once: the text, in one colour.
    assert_eq!(
        texts(&part.lines()[near.clone()]),
        texts(&all.lines()[near.clone()])
    );
    assert_eq!(coloured(&part.lines()[near.clone()]), 0);
    assert!(coloured(&all.lines()[near.clone()]) > 30);
    assert!(part.pending(near.clone(), std::time::Duration::MAX));
    // With time enough the highlighting is taken on from the top, and the
    // stretch is as in the whole layout; so is the last one.
    worked(&mut part, content, near.clone(), std::time::Duration::MAX);
    assert_eq!(part.lines()[near.clone()], all.lines()[near]);
    let end = all.len() - 40..all.len();
    worked(&mut part, content, end.clone(), std::time::Duration::MAX);
    assert_eq!(part.lines()[end.clone()], all.lines()[end]);
}

#[test]
#[ignore = "slow"]
fn without_time_for_the_highlighting_a_stretch_jumped_to_stays_without_colours() {
    let document = code_block(Some("rust"), &rust(6000), true);
    let content = Content::Document(&document);
    let (mut part, all) = (measured(&document), whole(&document));
    // Far from the top, whose stretches know their highlighting.
    let far = all.len() - 900;
    let near = far..far + 40;
    part.show(content, &inputs(), near.clone());
    worked(&mut part, content, near.clone(), std::time::Duration::ZERO);
    assert_eq!(
        texts(&part.lines()[near.clone()]),
        texts(&all.lines()[near.clone()])
    );
    assert_eq!(coloured(&part.lines()[near]), 0);
    // The last stretch, which is laid out from the start, has none either.
    let end = all.len() - 40..all.len();
    assert_eq!(coloured(&part.lines()[end]), 0);
}

/// A layout of `code` that took the highlighting on from the top for a
/// while, at least `GUESS_LINES` lines, and has no time left for it.
fn sampled(document: &Document) -> Laid {
    let content = Content::Document(document);
    let mut part = measured(document);
    for _ in 0..40 {
        part.work(
            content,
            &inputs(),
            0..40,
            colouring(std::time::Duration::MAX),
        );
    }
    part
}

#[test]
#[ignore = "slow"]
fn past_the_time_a_stretch_is_coloured_by_guess_when_guesses_do_well_in_the_file() {
    let document = code_block(Some("rust"), &rust(6000), true);
    let content = Content::Document(&document);
    let (mut part, all) = (sampled(&document), whole(&document));
    let far = all.len() - 900;
    let near = far..far + 40;
    part.show(content, &inputs(), near.clone());
    assert_eq!(coloured(&part.lines()[near.clone()]), 0);
    worked(&mut part, content, near.clone(), std::time::Duration::ZERO);
    // A guess: the colours of the whole layout on nearly every line.
    let same = (part.lines()[near.clone()].iter())
        .zip(&all.lines()[near.clone()])
        .filter(|(line, eager)| line == eager)
        .count();
    assert!(same >= 38, "{same} of 40 lines");
    assert!(coloured(&part.lines()[near]) > 30);
}

#[test]
#[ignore = "slow"]
fn past_the_time_a_stretch_stays_without_colours_when_guesses_do_badly_in_the_file() {
    // A comment over the whole file: a fresh start takes its lines for code.
    let code = format!("/*\n{}*/\n", rust(6000).replace("/*", "").replace("*/", ""));
    let document = code_block(Some("rust"), &code, true);
    let content = Content::Document(&document);
    let (mut part, all) = (sampled(&document), whole(&document));
    let far = all.len() - 900;
    let near = far..far + 40;
    part.show(content, &inputs(), near.clone());
    worked(&mut part, content, near.clone(), std::time::Duration::ZERO);
    assert_eq!(
        texts(&part.lines()[near.clone()]),
        texts(&all.lines()[near.clone()])
    );
    assert_eq!(coloured(&part.lines()[near]), 0);
}

#[test]
fn the_stretches_far_from_what_is_asked_for_are_only_measured_again() {
    let document = code_block(None, &rust(6000), true);
    let content = Content::Document(&document);
    let (mut part, all) = (measured(&document), whole(&document));
    let (inputs, lines) = (inputs(), all.len());
    let at_first = only_measured(part.lines());
    for top in (0..lines).step_by(300) {
        part.show(content, &inputs, top..top + 40);
    }
    // All but the stretches near the end, and the first, hold nothing.
    let far = part.measured();
    assert!(
        far.iter().all(|stretch| stretch.end < lines - 40),
        "{far:?}"
    );
    let held = only_measured(part.lines());
    assert!(held > lines / 2 && held < at_first, "{held} of {lines}");
    assert_eq!(part.len(), lines);
    // And back at the top they are laid out as they were.
    part.show(content, &inputs, 500..700);
    assert_eq!(part.lines()[500..700], all.lines()[500..700]);
}

#[test]
#[ignore = "slow"]
fn a_stretch_that_is_jumped_to_has_the_text_of_the_whole_layout() {
    for (what, document) in documents() {
        let content = Content::Document(&document);
        let (mut part, all) = (measured(&document), whole(&document));
        let middle = all.len() / 2;
        assert!(part.lines()[middle].measured.is_some(), "{what}");
        assert!(
            !part
                .show(content, &inputs(), middle..middle + 40)
                .is_empty(),
            "{what}"
        );
        let near = middle..middle + 40;
        assert_eq!(
            texts(&part.lines()[near.clone()]),
            texts(&all.lines()[near]),
            "{what}"
        );
    }
}

#[test]
#[ignore = "slow"]
fn the_map_finds_the_line_of_a_place_in_a_stretch_that_is_only_measured() {
    for (what, document) in documents() {
        let (part, all) = (measured(&document), whole(&document));
        let mut found = 0;
        for stretch in part.measured() {
            for line in stretch {
                let Some(range) = all.span_of(line..line + 1) else {
                    continue;
                };
                let rows = part.drawn_rows(&range).map(|(_, rows)| rows);
                let eager = all.drawn_rows(&range).map(|(_, rows)| rows);
                assert_eq!(rows, eager, "{what}: line {line}, {range:?}");
                assert_eq!(
                    part.line_of(&range.start),
                    all.line_of(&range.start),
                    "{what}: line {line}"
                );
                found += 1;
            }
        }
        assert!(found > 1000, "{what}: {found}");
        // Every line says which file it is in, and the lines of the layout
        // show what the whole layout shows.
        let last = part.len();
        assert!(part.first_on(last / 2).is_some(), "{what}");
        assert_eq!(part.span_of(0..last), all.span_of(0..last), "{what}");
    }
}

#[test]
fn an_empty_line_in_a_measured_stretch_is_on_the_line_the_whole_layout_has_it_on() {
    let code = "word\n\n".repeat(600);
    let document = code_block(None, &code, true);
    let (part, all) = (measured(&document), whole(&document));
    assert!(part.measured().len() >= 3, "{:?}", part.measured());
    // Every second line is empty, its bytes the one line break.
    for line in 0..600 {
        let at = 6 * line + 5;
        let range = Pos::text(0, &[0], 0, at)..Pos::text(0, &[0], 0, at + 1);
        let rows = |laid: &Laid| laid.drawn_rows(&range).map(|(_, rows)| rows);
        assert_eq!(rows(&part), Ok(2 * line + 1..2 * line + 2), "line {line}");
        assert_eq!(rows(&all), rows(&part), "line {line}");
    }
}

#[test]
#[ignore = "slow"]
fn the_map_goes_on_with_the_lines_laid_out_in_the_place_of_measured_ones() {
    for (what, document) in documents() {
        let content = Content::Document(&document);
        let (mut part, all) = (measured(&document), whole(&document));
        // The map is made of the measured lines, and takes the new ones.
        part.map();
        let middle = all.len() / 2;
        let near = middle..middle + 40;
        assert!(
            !part.show(content, &inputs(), near.clone()).is_empty(),
            "{what}"
        );
        for line in near {
            assert_eq!(part.first_on(line), all.first_on(line), "{what}: {line}");
            let Some(range) = all.span_of(line..line + 1) else {
                continue;
            };
            assert_eq!(part.locate(&range), all.locate(&range), "{what}: {line}");
            assert_eq!(
                part.line_bytes(&range),
                all.line_bytes(&range),
                "{what}: {line}"
            );
            for column in [0, 3, 20] {
                assert_eq!(part.hit(line, column), all.hit(line, column), "{what}");
            }
        }
    }
}

#[test]
fn the_starts_of_wrapped_lines_are_where_split_cuts_the_text() {
    use crate::typeset::style::{Span, Style};
    let texts = [
        "",
        "short",
        "exactly ten",
        "a line of plain text that is longer than the width it is wrapped at, twice",
        "日本語の文字は幅が二つあるので、折り返しの位置が変わります",
        "mixed ascii and 日本語 and an emoji 👨‍👩‍👧‍👦 with a flag 🇫🇮 in it",
        "e\u{301}e\u{301}e\u{301}e\u{301}e\u{301}e\u{301}e\u{301}e\u{301}",
        "\u{1b}[31mred\u{1b}[0m control characters in a log line",
    ];
    for text in texts {
        for max in [1, 2, 7, 11, 60] {
            // Counted in characters: a span holds a control character as
            // another one, which may take more bytes.
            let mut starts = Vec::new();
            wrap::starts(text, max, |byte| starts.push(text[..byte].chars().count()));
            let lines = wrap::split(&[Span::new(text, Style::default())], max);
            let mut at = 0;
            let want: Vec<usize> = (lines.iter())
                .map(|line| {
                    let start = at;
                    at += (line.iter().map(|span| span.text.chars().count())).sum::<usize>();
                    start
                })
                .collect();
            assert_eq!(starts, want, "{text:?} at {max}");
        }
    }
}

#[test]
#[ignore = "slow"]
fn a_line_that_ends_in_two_carriage_returns_is_measured_as_it_is_laid_out() {
    // One return is the line ending's; the other is part of the line,
    // highlighted or not.
    let code: String = (0..2000)
        .map(|line| format!("{}\r\r\n", "x".repeat(40 + line % 30)))
        .collect();
    for (what, document) in [
        ("fenced", between(code_block(Some("rust"), &code, false))),
        ("a file of text", code_block(None, &code, true)),
    ] {
        let content = Content::Document(&document);
        let (mut part, all) = (measured(&document), whole(&document));
        assert_eq!(part.len(), all.len(), "{what}");
        let middle = part.measured()[3].clone();
        part.show(content, &inputs(), middle.clone());
        assert_eq!(
            texts(&part.lines()[middle.clone()]),
            texts(&all.lines()[middle]),
            "{what}"
        );
    }
}

#[test]
#[ignore = "slow"]
fn two_large_blocks_and_two_files_come_to_the_whole_layout_wherever_the_view_jumps() {
    use crate::typeset::model::File;
    let code = rust(1500);
    let mut blocks = between(code_block(Some("rust"), &code, false)).blocks;
    blocks.extend(between(code_block(Some("rust"), &code, false)).blocks);
    let two = Document::new(blocks);
    let file = |name: &str| File {
        name: name.to_owned(),
        document: code_block(Some("rust"), &code, true).into(),
    };
    let files = vec![file("a.rs"), file("b.rs")];
    let inputs = inputs();
    for (what, content) in [
        ("two blocks", Content::Document(&two)),
        ("two files", Content::Files(&files)),
    ] {
        let all = driver::laid(content, &inputs);
        let mut part = driver::laid_measured(content, 0, &inputs);
        let lines = all.len();
        assert_eq!(part.len(), lines, "{what}");
        for top in [lines - 50, lines / 2 + 7, 100, lines * 3 / 4, lines / 4] {
            let near = top..(top + 40).min(lines);
            part.show(content, &inputs, near.clone());
            worked(&mut part, content, near.clone(), std::time::Duration::MAX);
            assert_eq!(
                part.lines()[near.clone()],
                all.lines()[near.clone()],
                "{what}: {near:?}"
            );
            for line in near {
                assert_eq!(part.first_on(line), all.first_on(line), "{what}: {line}");
            }
        }
    }
}

#[test]
#[ignore = "slow"]
fn a_layout_taken_back_into_a_measured_block_keeps_the_colours_of_the_whole_one() {
    let document = code_block(Some("rust"), &rust(2700), true);
    let content = Content::Document(&document);
    let inputs = inputs();
    let all = whole(&document);
    let mut first = measured(&document);
    worked(&mut first, content, 0..40, std::time::Duration::MAX);
    // Every fourth stretch starts inside a comment, where a stale state
    // would show.
    for at in first.measured().iter().map(|stretch| stretch.start) {
        let mut part = measured(&document);
        worked(&mut part, content, 0..40, std::time::Duration::MAX);
        part.restart(content, at);
        part.extend(content, &inputs, usize::MAX);
        let near = at..at + 40;
        part.show(content, &inputs, near.clone());
        worked(&mut part, content, near.clone(), std::time::Duration::MAX);
        assert_eq!(part.lines()[near.clone()], all.lines()[near], "at {at}");
    }
}

#[test]
fn the_colouring_budget_is_counted_on_the_clock_it_is_given() {
    // The clock moves on by a second each time it is read. A carry that
    // gives a result reads it twice, so it costs a second, and 3 s allows
    // three carries. A carry that gives no result would read it once and
    // cost nothing; the six reads at the end show that none happened.
    let document = code_block(Some("rust"), &rust(6000), true);
    let content = Content::Document(&document);
    let inputs = inputs();
    let mut part = measured(&document);
    let near = 0..40;
    part.show(content, &inputs, near.clone());
    let clock = std::cell::Cell::new(std::time::Instant::now());
    let reads = std::cell::Cell::new(0_u32);
    let now = || {
        reads.set(reads.get() + 1);
        let at = clock.get();
        clock.set(at + std::time::Duration::from_secs(1));
        at
    };
    let budget = std::time::Duration::from_secs(3);
    let colouring = Colouring { budget, now: &now };
    // A work call that changes no line while there is work left is a carry.
    let mut carries = 0;
    let mut pieces = 0;
    while part.pending(near.clone(), budget) {
        if part
            .work(content, &inputs, near.clone(), colouring)
            .is_none()
        {
            carries += 1;
        }
        pieces += 1;
        assert!(pieces < 10_000, "the work of a layout ends");
    }
    assert_eq!(carries, 3);
    assert!(!part.pending(near, budget));
    assert_eq!(reads.get(), 6);
}

#[cfg(test)]
mod grown;
#[cfg(test)]
mod tables;

#[test]
#[ignore = "slow"]
fn a_measured_layout_of_plain_and_unpadded_code_has_as_many_lines_as_the_whole_one() {
    let plain = Inputs::new(Capabilities::plain(60));
    let mut unpadded = inputs();
    unpadded.theme = unpadded.theme.without_margins();
    for (what, inputs) in [("plain", plain), ("without margins", unpadded)] {
        let fenced = ["fenced", "a file of text"];
        for (name, document) in documents()
            .into_iter()
            .filter(|(name, _)| fenced.contains(name))
        {
            let part = driver::laid_measured(Content::Document(&document), 0, &inputs);
            let all = driver::laid(Content::Document(&document), &inputs);
            assert_eq!(part.len(), all.len(), "{what}: {name}");
            assert!(part.is_whole(), "{what}: {name}");
            assert_eq!(
                part.height(&inputs.caps),
                all.height(&inputs.caps),
                "{what}: {name}"
            );
            assert!(!part.measured().is_empty(), "{what}: {name}");
        }
    }
}

#[test]
fn a_measured_plain_code_block_wraps_to_as_many_rows_as_the_whole_one() {
    // Unbroken lines of every length from 40 to 70 cells, so that some of
    // them wrap at the plain indent and not without it, at each of the
    // widths.
    let code: String = (0..1500)
        .map(|line| format!("{}\n", "x".repeat(40 + line % 31)))
        .collect();
    let document = between(code_block(Some("rust"), &code, false));
    for width in [60, 58, 56] {
        let inputs = Inputs::new(Capabilities::plain(width));
        let part = driver::laid_measured(Content::Document(&document), 0, &inputs);
        let all = driver::laid(Content::Document(&document), &inputs);
        assert!(part.measured().len() >= 3, "{width}");
        assert_eq!(part.len(), all.len(), "{width}");
        assert_eq!(
            part.height(&inputs.caps),
            all.height(&inputs.caps),
            "{width}"
        );
    }
}

#[test]
fn a_long_framed_code_block_has_one_top_and_one_bottom_and_as_many_rows_measured_as_laid() {
    // Long enough to be laid out in stretches, without colours: a frame.
    let code: String = (0..1500)
        .map(|line| format!("{}\n", "x".repeat(40 + line % 31)))
        .collect();
    let document = between(code_block(Some("rust"), &code, false));
    let inputs = Inputs::new(Capabilities::plain(60));
    let part = driver::laid_measured(Content::Document(&document), 0, &inputs);
    let all = driver::laid(Content::Document(&document), &inputs);
    let shown = texts(all.lines());
    let tops = shown.iter().filter(|line| line.starts_with('╭')).count();
    let bottoms = shown.iter().filter(|line| line.starts_with('╰')).count();
    assert_eq!((tops, bottoms), (1, 1), "{:?}", &shown[..4]);
    assert!(part.measured().len() >= 3);
    assert_eq!(part.len(), all.len());
    assert_eq!(part.height(&inputs.caps), all.height(&inputs.caps));
}
