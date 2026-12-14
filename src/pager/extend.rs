//! How a layout goes on after it was made: near the view, in idle time, and to
//! a place.
//!
//! A layout that measures has lines that stand in the place of others, the
//! stretches of a large code block and the pages of reading mode that were
//! let go, and the lines near the view are laid out as the view comes to
//! them. When the layout is idle, a piece of the work it has left is done,
//! and a line taller than the window is drawn at normal size, as it is when
//! the layout is made.

use std::ops::Range;
use std::time::Instant;

use super::ready;
use crate::present::output;
use crate::session::view::{Anchor, Need, View};
use crate::typeset::driver::{Colouring, Content};
use crate::typeset::inputs::Inputs;
use crate::typeset::laid::Laid;

/// How many lines above and below the view the stretches of a large block
/// are laid out, when a layout is made or its view has come to lines that
/// are only measured.
const NEAR: usize = 256;

/// The lines near a view of `rows` rows whose top line is `top`: the
/// stretches of a large block that hold one of them are laid out.
pub(super) fn near(top: usize, rows: usize) -> Range<usize> {
    top.saturating_sub(NEAR)..top.saturating_add(rows + NEAR)
}

/// The time a layout spends taking the highlighting of a large block on
/// from its top, in the background.
pub(super) const COLOUR_BUDGET: std::time::Duration = std::time::Duration::from_secs(5);

/// Goes on with `laid`, the layout of `content` with `inputs`, whose `view`
/// shows its lines, with the clock `now`: when the pager was `idle`, a
/// piece of the work the layout has left is done, and otherwise the view
/// came to lines that are only measured or waits for lines that are not
/// laid, which are laid out. The lines that came go to the view as rows,
/// which then goes where it waited to go. The lines that changed, by
/// stretch, if any did, and the lines the view shows if it moved: a line
/// among them taller than the window is drawn at normal size, as it is when
/// the layout is made.
pub(super) fn went_on(
    laid: &mut Laid,
    idle: bool,
    (content, inputs): (Content, &Inputs),
    view: &mut View,
    now: &dyn Fn() -> Instant,
) -> Vec<Range<usize>> {
    let rows = view.rows();
    let near = near(view.top(), rows);
    let colouring = Colouring {
        budget: COLOUR_BUDGET,
        now,
    };
    let mut changed: Vec<Range<usize>> = match idle {
        true => laid
            .work(content, inputs, near.clone(), colouring)
            .into_iter()
            .collect(),
        false => laid.show(content, inputs, near.clone()),
    };
    for lines in &changed {
        ready::to_window(laid, lines.clone(), &inputs.caps, rows);
    }
    let before = laid.len();
    let waited = view.need().is_some();
    laid.keeps_near(near.clone());
    match view.need().cloned() {
        Some(need) => reach(laid, (content, inputs), &need, rows),
        // A piece at a time, so that a key that comes is read between two.
        None if idle && !laid.is_whole() => {
            laid.extend(content, inputs, before + 1);
        }
        None => {}
    }
    // The lines that came are of their heights before the view takes them.
    ready::to_window(laid, before..laid.len(), &inputs.caps, rows);
    let caps = &inputs.caps;
    let heights = (laid.lines()[before..].iter()).map(|line| usize::from(output::rows(line, caps)));
    let place = match view.need() {
        Some(Need::Place(pos)) => Some(pos.clone()),
        _ => None,
    };
    view.grown(heights, laid.is_whole());
    // The place the view waited for, which the last lines may have held.
    if let Some(line) = place.and_then(|pos| laid.map().line_of(&pos)) {
        view.go_to(line);
    }
    if waited && view.need().is_none() {
        changed.push(view.visible());
    }
    changed
}

/// Lays `laid`, which was just made or kept, out as far as the first frame
/// of a view needs, in a window of `rows` rows: the view's top line `top`
/// and a window of lines past it, or, for a layout that is new and replaces
/// one whose view was at `anchor`, as far as that place or the end of the
/// document, as the relayout then restores the view there. A layout that is
/// whole is left as it is. The pages that hold the lines near the view are
/// laid out once, not let go and laid again. Gives the line the view's top
/// is at, which the lines near the view are those around.
pub(super) fn first_frame(
    laid: &mut Laid,
    (content, inputs): (Content, &Inputs),
    (top, rows): (usize, usize),
    anchor: Option<&Anchor>,
) -> usize {
    if laid.is_whole() {
        return top;
    }
    let top = match anchor {
        None => top,
        Some(Anchor::Start) => 0,
        Some(Anchor::End) => {
            reach(laid, (content, inputs), &Need::End, rows);
            laid.len().saturating_sub(rows)
        }
        Some(Anchor::At { pos, lines }) => {
            reach(laid, (content, inputs), &Need::Place(pos.clone()), rows);
            (laid.map().line_of(pos)).map_or(top, |line| line.saturating_add_signed(*lines))
        }
    };
    laid.keeps_near(near(top, rows));
    laid.extend(content, inputs, top.saturating_add(rows + NEAR));
    top
}

/// Lays `laid` out as far as `need` asks, a window of lines past it when it
/// is a line or a place: the whole of what is left for the end, which is
/// done at once; a page at a time until a line shows the place, or the
/// layout is whole.
pub(super) fn reach(
    laid: &mut Laid,
    (content, inputs): (Content, &Inputs),
    need: &Need,
    rows: usize,
) {
    match need {
        Need::End => {
            laid.extend(content, inputs, usize::MAX);
        }
        Need::Line(line) => {
            laid.extend(content, inputs, line.saturating_add(rows + NEAR));
        }
        Need::Place(pos) => {
            let line = loop {
                if let Some(line) = laid.map().line_of(pos) {
                    break Some(line);
                }
                if laid.extend(content, inputs, laid.len() + 1) {
                    break laid.map().line_of(pos);
                }
            };
            if let Some(line) = line {
                laid.keeps_near(near(line, rows));
                laid.extend(content, inputs, line.saturating_add(rows + NEAR));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::typeset::caps::Capabilities;
    use crate::typeset::driver;
    use crate::typeset::model::Document;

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

    fn kitty(width: u16) -> Inputs {
        Inputs::new(Capabilities {
            cell_pixels: Some((10, 20)),
            ..Capabilities::kitty(width)
        })
    }

    #[test]
    fn going_on_says_which_lines_it_laid_and_none_when_there_is_nothing_to_do() {
        let code: String = (0..2000).map(|n| format!("let x{n} = {n};\n")).collect();
        let document = Document::new(vec![crate::typeset::model::Block::CodeBlock {
            language: Some("rust".to_owned()),
            code: code.into(),
            whole_file: true,
        }]);
        let (content, inputs) = (Content::Document(&document), kitty(60));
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
        let (content, inputs) = (Content::Document(&document), kitty(60));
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

    use crate::session::view::{Anchor, Motion};
    use crate::typeset::parse::parse;
    use crate::typeset::position::Pos;
    use crate::typeset::reading::engine::Reading;

    /// Reading mode on a terminal that draws it.
    fn reading_inputs() -> Inputs {
        Inputs {
            reading: Some(Reading::fixture()),
            ..kitty(80)
        }
    }

    /// `count` paragraphs, some pages of reading mode.
    fn long(count: usize) -> Document {
        let text: String = (0..count)
            .map(|n| format!("Paragraph {n} of a long document, with words to wrap.\n\n"))
            .collect();
        parse(&text)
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

    #[test]
    fn a_view_that_waits_for_the_end_gets_the_rest_of_the_layout_and_the_last_page() {
        let (document, inputs) = (long(5000), reading_inputs());
        let (mut laid, mut shown) = first_page(&document, &inputs);
        let first = laid.len();
        shown.scroll(Motion::End);
        assert_eq!(shown.need(), Some(&Need::End));
        let content = Content::Document(&document);
        let changed = went_on(&mut laid, false, (content, &inputs), &mut shown, &|| {
            Instant::now()
        });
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
        let (document, inputs) = (long(9000), reading_inputs());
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
        went_on(&mut laid, false, (content, &inputs), &mut shown, &|| {
            Instant::now()
        });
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
    fn a_view_that_waits_for_a_place_gets_the_layout_as_far_as_the_place() {
        let (document, inputs) = (long(9000), reading_inputs());
        let (mut laid, mut shown) = first_page(&document, &inputs);
        let first = laid.len();
        let place = Pos::block(0, &[5000]);
        assert_eq!(laid.map().line_of(&place), None);
        let anchor = Anchor::At {
            pos: place.clone(),
            lines: 0,
        };
        shown.restore(&anchor, laid.map(), false);
        assert_eq!(shown.need(), Some(&Need::Place(place.clone())));
        let content = Content::Document(&document);
        went_on(&mut laid, false, (content, &inputs), &mut shown, &|| {
            Instant::now()
        });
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
    fn an_idle_layout_that_is_not_whole_goes_on_a_piece_and_the_view_has_its_rows() {
        let (document, inputs) = (long(9000), reading_inputs());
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

    use crate::typeset::reading::engine;
    use crate::typeset::reading::pen::handed;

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
        let (document, inputs) = (long(9000), reading_inputs());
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
        let (document, inputs) = (long(5000), reading_inputs());
        let mut laid = begun(&document, &inputs);
        let content = Content::Document(&document);
        let top = first_frame(&mut laid, (content, &inputs), (0, 20), Some(&Anchor::End));
        assert!(laid.is_whole());
        assert_eq!(top, laid.len() - 20);
    }

    #[test]
    fn the_first_frame_of_a_view_that_was_at_a_place_lays_out_the_pages_down_to_it() {
        let (document, inputs) = (long(9000), reading_inputs());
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
    fn a_first_frame_whose_near_range_crosses_the_end_of_a_page_lays_each_page_once() {
        let (document, inputs) = (long(9000), reading_inputs());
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
}
