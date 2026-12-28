use super::*;

/// The lines `lines`, the `at`th from 10 points down and 10 points tall, each
/// character 6 points wide and the first 100 points in.
fn page(lines: &[&str]) -> PageText {
    let mut page = PageText::default();
    for (number, line) in lines.iter().enumerate() {
        let top = 10.0 * (number as f32 + 1.0);
        page.lines.push((top, top + 10.0));
        for (column, c) in line.chars().chain(['\n']).enumerate() {
            page.text.push(c);
            page.edges.push(100.0 + 6.0 * column as f32);
        }
    }
    page
}

fn piece(left: f32, top: f32, right: f32) -> Piece {
    Piece {
        left,
        top,
        right,
        bottom: top + 10.0,
    }
}

/// The bytes of the first `of` in the text of `page`.
fn found(page: &PageText, of: &str) -> Range<usize> {
    let from = page.text.find(of).unwrap();
    from..from + of.len()
}

#[test]
fn a_part_of_a_line_is_one_box() {
    let page = page(&["the quick fox"]);
    let boxes = page.boxes().of(found(&page, "quick"));
    assert_eq!(boxes, [piece(124.0, 10.0, 154.0)]);
}

#[test]
fn a_part_over_a_line_break_is_a_box_on_each_line() {
    let page = page(&["a clas-", "sification"]);
    let boxes = page.boxes().of(found(&page, "clas-\nsification"));
    assert_eq!(
        boxes,
        [piece(112.0, 10.0, 142.0), piece(100.0, 20.0, 160.0)]
    );
}

#[test]
fn a_part_that_ends_with_a_line_break_has_no_box_for_the_next_line() {
    let page = page(&["ab", "cd"]);
    assert_eq!(
        page.boxes().of(found(&page, "b\n")),
        [piece(106.0, 10.0, 112.0)]
    );
}

#[test]
fn boxes_are_found_by_characters_and_not_bytes() {
    let page = page(&["ääää öö", "ö"]);
    let boxes = page.boxes();
    assert_eq!(boxes.of(found(&page, "öö")), [piece(130.0, 10.0, 142.0)]);
    assert_eq!(boxes.of(found(&page, "ö\n")), [piece(136.0, 10.0, 142.0)]);
    // A part before the last one, too.
    assert_eq!(boxes.of(found(&page, "ää")), [piece(100.0, 10.0, 112.0)]);
    // And the last line's.
    let last = page.text.len() - 3..page.text.len() - 1;
    assert_eq!(boxes.of(last), [piece(100.0, 20.0, 106.0)]);
}

#[test]
fn a_part_of_no_width_has_no_box() {
    let mut page = page(&["ab"]);
    page.edges[1] = 100.0;
    assert_eq!(page.boxes().of(0..1), []);
    assert_eq!(page.boxes().of(0..0), []);
}

#[test]
fn parts_asked_for_from_last_to_first_take_no_walk_of_the_text_each() {
    let line = "a".repeat(100_000);
    let page = page(&[&line]);
    let boxes = page.boxes();
    let started = std::time::Instant::now();
    for at in (90_000..100_000).rev() {
        assert_eq!(boxes.of(at..at + 1).len(), 1);
    }
    // A walk from the start for each would be a thousand million characters.
    let took = started.elapsed();
    assert!(
        crate::testing::timing_off() || took.as_secs_f32() < 1.0,
        "{took:?}"
    );
}

#[test]
fn a_text_that_is_not_as_its_fields_say_does_not_hold() {
    let good = page(&["one", "two"]);
    assert!(good.holds());
    assert!(PageText::default().holds());
    let changed = |change: &dyn Fn(&mut PageText)| {
        let mut page = good.clone();
        change(&mut page);
        page
    };
    let cases = [
        ("an edge missing", changed(&|page| page.edges.truncate(7))),
        ("an edge too many", changed(&|page| page.edges.push(200.0))),
        ("a line missing", changed(&|page| page.lines.truncate(1))),
        (
            "a line too many",
            changed(&|page| page.lines.push((1.0, 2.0))),
        ),
        (
            "no break at the end",
            changed(&|page| {
                page.text.pop();
                page.edges.pop();
                page.lines.pop();
            }),
        ),
        (
            "an edge that goes back",
            changed(&|page| page.edges[2] = 1.0),
        ),
        (
            "an edge of no number",
            changed(&|page| page.edges[0] = f32::NAN),
        ),
        (
            "an edge without end",
            changed(&|page| page.edges[3] = f32::INFINITY),
        ),
        (
            "an edge off the page",
            changed(&|page| page.edges[0] = -1.0),
        ),
        (
            "a line upside down",
            changed(&|page| page.lines[0] = (9.0, 8.0)),
        ),
        (
            "a line of no number",
            changed(&|page| page.lines[1].0 = f32::NAN),
        ),
        (
            "a line off the page",
            changed(&|page| page.lines[0].0 = -1.0),
        ),
        (
            "an escape sequence",
            changed(&|page| page.text.replace_range(0..1, "\x1b")),
        ),
        (
            "a control character of two bytes",
            changed(&|page| page.text.replace_range(0..1, "\u{9b}")),
        ),
    ];
    for (what, page) in cases {
        assert!(!page.holds(), "{what}");
    }
    // A new line starts anywhere.
    assert!(changed(&|page| page.edges[4] = 0.0).holds());
}

#[test]
fn a_text_longer_than_a_page_may_have_does_not_hold() {
    let long = |characters: usize| PageText {
        text: "a".repeat(characters - 1) + "\n",
        edges: vec![0.0; characters],
        lines: vec![(0.0, 1.0)],
    };
    assert!(long(MOST_TEXT).holds());
    assert!(!long(MOST_TEXT + 1).holds());
}

#[test]
fn the_bytes_of_a_text_are_those_of_its_characters_and_places() {
    assert_eq!(page(&["é"]).bytes(), 3 + 2 * 4 + 8);
}

#[test]
fn a_place_in_the_text_is_as_far_down_as_its_line() {
    let page = page(&["ab", "", "é"]);
    let boxes = page.boxes();
    let tops: Vec<f32> = page.lines.iter().map(|&(top, _)| top).collect();
    // `ab` and its line break, an empty line's, and `é` with its own.
    let at = [0, 1, 2, 3, 4, 6].map(|byte| boxes.top_of(byte));
    assert_eq!(at, [tops[0], tops[0], tops[0], tops[1], tops[2], tops[2]]);
}
