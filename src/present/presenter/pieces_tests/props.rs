//! Property test of the placed adapter's pieces: over any run of scrolls,
//! resizes, clears, panels, notices, a sidebar and another document, every
//! frame leaves exactly the pieces its scene shows, none twice, none under
//! a bar and none stuck, and quitting leaves none.

use proptest::prelude::*;

use super::*;
use crate::testing::props_config;

const WINDOWS: [(u16, u16); 3] = [(20, 6), (24, 8), (16, 5)];

/// What the reader does between two frames.
#[derive(Debug, Clone)]
enum Step {
    Scroll(isize),
    Resize(usize),
    Before(Before),
    /// A panel at rows and columns of the window, its size in cells.
    Panel(Option<(usize, usize, usize, usize)>),
    /// A notice at a row and a column, its width.
    Notice(Option<(usize, usize, usize)>),
    Sidebar,
    /// The other document, of the same lines and pixels, as after a link.
    Document,
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        6 => prop_oneof![Just(1isize), Just(-1), Just(5), Just(-5), -20isize..20]
            .prop_map(Step::Scroll),
        1 => (0..WINDOWS.len()).prop_map(Step::Resize),
        1 => prop_oneof![Just(Before::Forget), Just(Before::Lose)].prop_map(Step::Before),
        2 => proptest::option::of((1usize..9, 1usize..4, 1usize..25, 1usize..14))
            .prop_map(Step::Panel),
        2 => proptest::option::of((1usize..9, 1usize..25, 1usize..8)).prop_map(Step::Notice),
        1 => Just(Step::Sidebar),
        1 => Just(Step::Document),
    ]
}

/// `bars` as they fit in `window`; none that starts outside it.
fn fitted(window: (u16, u16), rows: Range<usize>, column: usize, columns: usize) -> Option<Bars> {
    let (width, height) = (usize::from(window.0), usize::from(window.1));
    if rows.start > height || column > width {
        return None;
    }
    Some(Bars {
        rows: rows.start..rows.end.min(height + 1),
        column,
        columns: columns.min(width + 1 - column),
    })
}

/// The frames the steps lead to, from the top of the document in the
/// first window.
fn frames(steps: &[Step], lines: usize) -> Vec<Frame> {
    let mut frame = Frame::at(WINDOWS[0], 0);
    let (mut panel, mut notice) = (None, None);
    let mut frames = vec![frame.clone()];
    for step in steps {
        frame.before = Before::Nothing;
        match step {
            Step::Scroll(by) => {
                frame.top = frame.top.saturating_add_signed(*by).min(lines - 1);
            }
            Step::Resize(window) => frame.window = WINDOWS[*window],
            Step::Before(before) => frame.before = *before,
            Step::Panel(placed) => panel = *placed,
            Step::Notice(placed) => notice = *placed,
            Step::Sidebar => frame.sidebar = !frame.sidebar,
            Step::Document => frame.document = 1 - frame.document,
        }
        frame.panel = panel.and_then(|(row, rows, column, columns)| {
            fitted(frame.window, row..row + rows, column, columns)
        });
        frame.notice = notice
            .and_then(|(row, column, columns)| fitted(frame.window, row..row + 1, column, columns));
        frames.push(frame.clone());
    }
    frames
}

proptest! {
    #![proptest_config(props_config())]

    #[test]
    fn props_every_frame_places_exactly_what_it_shows(
        steps in proptest::collection::vec(step(), 1..24)
    ) {
        let items = document();
        let frames = frames(&steps, items.len());
        if let Err(e) = run(&items, &frames) {
            prop_assert!(false, "{}", e);
        }
    }
}
