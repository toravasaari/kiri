//! How a layout goes on after it was made: a piece at a time near the view, in
//! idle time, to a place and for the first frame.

use std::ops::Range;
use std::time::Instant;

use super::pdf_ahead::{A4_HEIGHT, pages, pages_tall};
use super::reading::reading_on;
use crate::pager::extend::{NEAR, first_frame, near, went_on};
use crate::present::output;
use crate::session::pages::next_page;
use crate::session::view::{Anchor, Motion, Need, View};
use crate::testing::long;
use crate::typeset::caps::Capabilities;
use crate::typeset::driver::{self, Content};
use crate::typeset::inputs::{Inputs, NearPages};
use crate::typeset::laid::Laid;
use crate::typeset::model::Document;
use crate::typeset::parse::parse;
use crate::typeset::position::Pos;
use crate::typeset::reading::engine;
use crate::typeset::reading::pen::handed;

/// Reading mode on a terminal that draws it.
fn reading_inputs() -> Inputs {
    reading_on(Capabilities::kitty_with_cells(80))
}

/// The view at line `top` of a window of `rows` rows over `laid`, as the
/// pager makes it.
fn view(laid: &Laid, inputs: &Inputs, top: usize, rows: usize) -> View {
    let heights = (laid.lines().iter())
        .map(|line| usize::from(output::rows(line, &inputs.caps)))
        .collect();
    let mut view = View::at(heights, rows, top);
    view.set_whole(laid.is_whole());
    view
}

#[test]
fn going_on_says_which_lines_it_laid_and_none_when_there_is_nothing_to_do() {
    let code: String = (0..2000).map(|n| format!("let x{n} = {n};\n")).collect();
    let document = Document::new(vec![crate::typeset::model::Block::CodeBlock {
        language: Some("rust".to_owned()),
        code: code.into(),
        whole_file: true,
    }]);
    let (content, inputs) = (
        Content::Document(&document),
        Inputs::new(Capabilities::kitty_with_cells(60)),
    );
    let mut laid = driver::laid_measured(content, 0, &inputs);
    let now = std::time::Instant::now;
    let (top, rows) = (1000, 20);
    let mut shown = view(&laid, &inputs, top, rows);
    let laid_now = went_on(&mut laid, false, (content, &inputs), &mut shown, &now);
    let first = laid_now
        .first()
        .expect("the stretches near the view are laid out");
    let last = laid_now.last().unwrap();
    assert!(first.start <= top && top + rows <= last.end, "{laid_now:?}");
    assert!(last.end <= laid.len(), "{laid_now:?}");
    let again = went_on(&mut laid, false, (content, &inputs), &mut shown, &now);
    assert!(again.is_empty(), "{again:?}");
}

#[test]
fn going_on_after_a_jump_says_each_stretch_it_changed_and_not_the_lines_between() {
    let code: String = (0..20_000).map(|n| format!("let x{n} = {n};\n")).collect();
    let document = Document::new(vec![crate::typeset::model::Block::CodeBlock {
        language: Some("rust".to_owned()),
        code: code.into(),
        whole_file: true,
    }]);
    let (content, inputs) = (
        Content::Document(&document),
        Inputs::new(Capabilities::kitty_with_cells(60)),
    );
    let mut laid = driver::laid_measured(content, 0, &inputs);
    let now = std::time::Instant::now;
    let mut shown = view(&laid, &inputs, 5000, 20);
    went_on(&mut laid, false, (content, &inputs), &mut shown, &now);
    // The jump lets go of the stretch at 5000, which is a change that
    // is said, and lays out the last.
    shown.go_to(19_900);
    let jumped = went_on(&mut laid, false, (content, &inputs), &mut shown, &now);
    let said: usize = jumped.iter().map(|lines| lines.len()).sum();
    let (first, last) = (jumped.first().unwrap(), jumped.last().unwrap());
    assert!(said * 4 < last.end - first.start, "{jumped:?}");
    // Each range is one stretch; none is the lines between the two.
    assert!(jumped.iter().all(|lines| lines.len() < 1000), "{jumped:?}");
    assert!(
        jumped
            .iter()
            .all(|lines| lines.end <= 6000 || 19_000 <= lines.start),
        "{jumped:?}"
    );
}

/// `count` paragraphs, some pages of reading mode.
fn long_document(count: usize) -> Document {
    parse(&long(count))
}

/// A layout of `document` in reading mode with its first page laid out and
/// a view of 20 rows over it, as a first frame has them.
fn first_page(document: &Document, inputs: &Inputs) -> (Laid, View) {
    let content = Content::Document(document);
    let mut laid = Laid::begin_measured(content, 0, inputs);
    assert!(!laid.extend(content, inputs, 1), "more than a page");
    let shown = view(&laid, inputs, 0, 20);
    (laid, shown)
}

/// Goes on with `laid` piece after piece, as the loop does between two
/// reads of the terminal, until `shown` has what it waited for. The
/// lines that changed, and how many pieces it took.
fn went_on_until_settled(
    laid: &mut Laid,
    (content, inputs): (Content, &Inputs),
    shown: &mut View,
) -> (Vec<Range<usize>>, usize) {
    let (mut changed, mut pieces) = (Vec::new(), 0);
    while shown.need().is_some() {
        pieces += 1;
        assert!(pieces < 1000, "the wait does not end");
        changed.extend(went_on(
            laid,
            false,
            (content, inputs),
            shown,
            &Instant::now,
        ));
    }
    (changed, pieces)
}

#[test]
#[ignore = "slow"]
fn a_wait_for_the_layout_is_done_in_pieces_of_a_few_pages_that_keep_the_need() {
    let (document, inputs) = (long_document(9000), reading_inputs());
    let (mut laid, mut shown) = first_page(&document, &inputs);
    let first = laid.len();
    shown.scroll(Motion::End);
    let content = Content::Document(&document);
    went_on(
        &mut laid,
        false,
        (content, &inputs),
        &mut shown,
        &Instant::now,
    );
    assert!(laid.len() > first, "a piece laid pages out");
    assert!(!laid.is_whole(), "and not all of them");
    assert_eq!(shown.need(), Some(&Need::End), "the view still waits");
    // The next pieces take it to the end.
    let (_, pieces) = went_on_until_settled(&mut laid, (content, &inputs), &mut shown);
    assert!(pieces >= 1 && laid.is_whole(), "{pieces}");
    assert!(shown.at_end());
}

#[test]
#[ignore = "slow"]
fn a_view_that_waits_for_the_end_gets_the_rest_of_the_layout_and_the_last_page() {
    let (document, inputs) = (long_document(5000), reading_inputs());
    let (mut laid, mut shown) = first_page(&document, &inputs);
    let first = laid.len();
    shown.scroll(Motion::End);
    assert_eq!(shown.need(), Some(&Need::End));
    let content = Content::Document(&document);
    let (changed, _) = went_on_until_settled(&mut laid, (content, &inputs), &mut shown);
    assert!(
        laid.is_whole() && laid.len() > first,
        "{first} {}",
        laid.len()
    );
    assert_eq!(shown.need(), None);
    assert!(
        shown.at_end(),
        "the view is on the last page of a whole layout"
    );
    assert_eq!(shown.position().percent, 100);
    // The view moved, so it is drawn again.
    assert!(changed.contains(&shown.visible()), "{changed:?}");
    // The view has a row count for every line.
    assert_eq!(shown, view(&laid, &inputs, shown.top(), 20));
}

#[test]
fn a_page_down_at_the_frontier_lays_out_the_next_page_and_not_the_whole_layout() {
    let (document, inputs) = (long_document(9000), reading_inputs());
    let (mut laid, mut shown) = first_page(&document, &inputs);
    let first = laid.len();
    shown.scroll(Motion::End);
    shown.scroll(Motion::Up(5));
    shown.scroll(Motion::PageDown);
    shown.scroll(Motion::PageDown);
    let wanted = match shown.need() {
        Some(Need::Line(line)) => *line,
        other => panic!("a line is wanted: {other:?}"),
    };
    assert!(wanted >= first, "{wanted} is past the {first} lines laid");
    let content = Content::Document(&document);
    went_on_until_settled(&mut laid, (content, &inputs), &mut shown);
    assert!(!laid.is_whole(), "not the whole layout");
    assert!(
        laid.len() > first && laid.len() < 3 * first,
        "{first} {}",
        laid.len()
    );
    assert_eq!((shown.top(), shown.need()), (wanted, None));
    assert_eq!(shown, view(&laid, &inputs, wanted, 20));
}

#[test]
fn a_page_turn_inside_a_tall_page_waits_for_nothing() {
    // A page of 57 rows: the window after the first is still in it, so the
    // turn does not need to know where the next page is.
    let document = pages_tall(500, A4_HEIGHT);
    let inputs = Inputs::new(Capabilities {
        height: Some(24),
        ..Capabilities::kitty_with_cells(80)
    });
    let (laid, _) = first_page(&document, &inputs);
    let mut shown = view(&laid, &inputs, 0, 23);
    assert_eq!(laid.map().line_of(&Pos::block(0, &[1])), None);
    next_page(&mut shown, laid.map(), (laid.len(), 500));
    assert_eq!((shown.top(), shown.need()), (23, None));
}

#[test]
fn a_page_turn_waits_for_a_page_that_is_not_laid_out() {
    // Pages of 20 rows, which fit in the window.
    let document = pages(500);
    // Every page laid as its rows, and the pages past the second as stand-ins.
    let near = NearPages {
        pages: (0, 1)..=(0, 2),
        rows: 23,
    };
    for near_pages in [None, Some(near)] {
        let mut inputs = Inputs::new(Capabilities {
            height: Some(24),
            ..Capabilities::kitty_with_cells(80)
        });
        inputs.near_pages = near_pages;
        let (mut laid, _) = first_page(&document, &inputs);
        let mut shown = view(&laid, &inputs, 0, 23);
        let content = Content::Document(&document);
        let mut waited = false;
        for number in 1..200 {
            next_page(&mut shown, laid.map(), (laid.len(), 500));
            waited |= shown.need().is_some();
            went_on_until_settled(&mut laid, (content, &inputs), &mut shown);
            let start = laid.map().line_of(&Pos::block(0, &[number]));
            assert_eq!(Some(shown.top()), start, "page {}", number + 1);
        }
        assert!(waited, "no page was past the lines laid");
        assert!(!laid.is_whole(), "not the whole layout");
    }
}

#[test]
#[ignore = "slow"]
fn a_view_that_waits_for_a_place_gets_the_layout_as_far_as_the_place() {
    let (document, inputs) = (long_document(9000), reading_inputs());
    let (mut laid, mut shown) = first_page(&document, &inputs);
    let first = laid.len();
    let place = Pos::block(0, &[5000]);
    assert_eq!(laid.map().line_of(&place), None);
    let anchor = Anchor::At {
        pos: place.clone(),
        lines: 0,
    };
    shown.restore(&anchor, laid.map(), false);
    assert_eq!(
        shown.need(),
        Some(&Need::Place {
            pos: place.clone(),
            lines: 0
        })
    );
    let content = Content::Document(&document);
    went_on_until_settled(&mut laid, (content, &inputs), &mut shown);
    let line = laid.map().line_of(&place).expect("the place is laid out");
    assert!(
        laid.len() > first && !laid.is_whole(),
        "{first} {}",
        laid.len()
    );
    assert_eq!(shown.need(), None);
    assert!(
        shown.visible().contains(&line),
        "{line} {:?}",
        shown.visible()
    );
}

#[test]
#[ignore = "slow"]
fn an_idle_layout_that_is_not_whole_goes_on_a_piece_and_the_view_has_its_rows() {
    let (document, inputs) = (long_document(9000), reading_inputs());
    let (mut laid, mut shown) = first_page(&document, &inputs);
    let (first, top) = (laid.len(), shown.top());
    let content = Content::Document(&document);
    let changed = went_on(&mut laid, true, (content, &inputs), &mut shown, &|| {
        Instant::now()
    });
    let second = laid.len();
    assert!(second > first && !laid.is_whole(), "{first} {second}");
    assert!(
        changed.is_empty(),
        "nothing the view shows changed: {changed:?}"
    );
    assert_eq!(shown.top(), top);
    assert_eq!(shown, view(&laid, &inputs, top, 20));
    // Another piece goes on from there, and the pieces end the layout.
    let mut pieces = 0;
    while !laid.is_whole() {
        let before = laid.len();
        went_on(&mut laid, true, (content, &inputs), &mut shown, &|| {
            Instant::now()
        });
        assert!(laid.len() > before || laid.is_whole(), "{before}");
        pieces += 1;
    }
    assert!(pieces >= 2, "a piece is a page: {pieces}");
    assert_eq!(shown, view(&laid, &inputs, top, 20));
}

/// A layout of `document` in reading mode that nothing is laid out of.
fn begun(document: &Document, inputs: &Inputs) -> Laid {
    Laid::begin_measured(Content::Document(document), 0, inputs)
}

/// How many lines of `laid` stand in the place of a page that is let go.
fn stand_ins(laid: &Laid) -> usize {
    let stands_in = |line: &&crate::typeset::style::Line| {
        matches!(
            line.measured.as_deref(),
            Some(crate::typeset::style::Measured::Page(_))
        )
    };
    laid.lines().iter().filter(stands_in).count()
}

#[test]
fn the_first_frame_of_a_view_at_the_start_lays_out_the_first_page_and_no_more() {
    let (document, inputs) = (long_document(9000), reading_inputs());
    let mut laid = begun(&document, &inputs);
    let content = Content::Document(&document);
    for anchor in [None, Some(Anchor::Start)] {
        let top = first_frame(&mut laid, (content, &inputs), (0, 20), anchor.as_ref());
        assert_eq!(top, 0);
        assert!(!laid.is_whole() && !laid.is_empty());
        assert!(laid.len() < 4000, "a page: {} lines", laid.len());
        assert_eq!(stand_ins(&laid), 0, "the page is laid out");
    }
}

#[test]
fn the_first_frame_of_a_view_that_was_at_the_end_lays_out_the_whole_layout() {
    let (document, inputs) = (long_document(5000), reading_inputs());
    let mut laid = begun(&document, &inputs);
    let content = Content::Document(&document);
    let top = first_frame(&mut laid, (content, &inputs), (0, 20), Some(&Anchor::End));
    assert!(laid.is_whole());
    assert_eq!(top, laid.len() - 20);
}

#[test]
#[ignore = "slow"]
fn the_first_frame_of_a_view_that_was_at_a_place_lays_out_the_pages_down_to_it() {
    let (document, inputs) = (long_document(9000), reading_inputs());
    let content = Content::Document(&document);
    let whole = driver::laid(content, &inputs);
    let place = Pos::block(0, &[5000]);
    let line = whole.map().line_of(&place).unwrap();
    let mut laid = begun(&document, &inputs);
    let anchor = Anchor::At {
        pos: place,
        lines: 2,
    };
    let top = first_frame(&mut laid, (content, &inputs), (0, 20), Some(&anchor));
    assert_eq!(top, line + 2);
    assert!(
        !laid.is_whole() && laid.len() > top + 20,
        "{} lines",
        laid.len()
    );
    // The page that holds the view is laid out, those above it stand in.
    let pages = engine::pages(laid.lines());
    let holds = pages.iter().find(|page| page.lines.contains(&top)).unwrap();
    assert!(
        laid.lines()[holds.lines.clone()]
            .iter()
            .all(|l| l.measured.is_none())
    );
    assert!(stand_ins(&laid) > 0, "the pages above are let go");
}

#[test]
#[ignore = "slow"]
fn a_first_frame_whose_near_range_crosses_the_end_of_a_page_lays_each_page_once() {
    let (document, inputs) = (long_document(9000), reading_inputs());
    let content = Content::Document(&document);
    let whole = driver::laid(content, &inputs);
    let pages = engine::pages(whole.lines());
    // A view a few rows above the end of the third page: the second
    // window of lines it is near is the fourth page.
    let line = pages[2].lines.end - 10;
    let place = whole.map().first_on(line).unwrap().clone();
    let anchor = Anchor::At {
        pos: place,
        lines: 0,
    };
    // The pages the view is near, laid out each once, one after the other.
    let before = handed();
    let mut reference = Laid::begin(content, 0, &inputs);
    reference.extend(content, &inputs, line + 20 + NEAR);
    let once = handed() - before;
    let pages_laid = engine::pages(reference.lines()).len();
    assert_eq!(pages_laid, 4, "the view is near the fourth page");
    let before = handed();
    let mut laid = begun(&document, &inputs);
    let top = first_frame(&mut laid, (content, &inputs), (0, 20), Some(&anchor));
    laid.show(content, &inputs, near(top, 20));
    let given = handed() - before;
    assert_eq!(given, once, "a page laid twice hands blocks twice");
    // The third page and the fourth are laid out; the pages above stand in.
    assert_eq!(
        stand_ins(&laid),
        pages[0].lines.len() + pages[1].lines.len()
    );
}
