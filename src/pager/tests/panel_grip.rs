//! The help's bar keeps its place under the pointer when the thumb starts
//! in the lower half of the cell that is pressed. The window is 60 × 24, as
//! in `help_mouse.rs`: the bar is in column 55, and its rows are 2 to 22.

use super::*;
use crate::session::commands::Topic;
use crate::session::panels::{PanelScroll, Shape, help};
use crate::session::step::harness::Harness;
use crate::session::view::Motion;
use crate::typeset::theme::Theme;

const BAR: u16 = 55;

fn help_lines() -> usize {
    help::lines(
        help::fit(),
        &help::Look::new(&Theme::default(), &Capabilities::ansi(80)),
    )
    .len()
}

#[test]
fn a_press_on_a_thumb_that_starts_in_the_lower_half_of_its_cell_and_a_drag_on_that_row_keep_the_help_in_place()
 {
    let shape = Shape::new((60, 23), help::fit(), help_lines());
    // A top line whose thumb starts in the lower half of a cell and which
    // the thumb's place stands for exactly.
    let line = (1..shape.total)
        .find(|&line| {
            let (start, _) = shape.thumb(line).unwrap();
            start % 2 == 1 && shape.line_at(start) == line
        })
        .expect("a line whose thumb starts in a lower half");
    let (start, _) = shape.thumb(line).unwrap();
    let row = shape.first_row() + start / 2;
    let mut harness = Harness::new(&numbers_source(30), (60, 24)).caps(screen_caps(60));
    harness.keys(b"?");
    for _ in 0..line {
        harness.keys(b"j");
    }
    let before = harness.seen().len();
    harness.keys(format!("\x1b[<0;{BAR};{row}M").as_bytes());
    harness.keys(format!("\x1b[<32;{BAR};{row}M").as_bytes());
    harness.keys(format!("\x1b[<0;{BAR};{row}m").as_bytes());
    let seen = harness.seen();
    assert_eq!(
        seen.len(),
        before,
        "the help moved on a drag that did not leave the cell: {:?}",
        seen.last().map(Seen::text)
    );
    // The press did take hold of the thumb: a drag a row further moves it.
    harness.keys(format!("\x1b[<0;{BAR};{row}M").as_bytes());
    harness.keys(format!("\x1b[<32;{BAR};{}M", row + 1).as_bytes());
    assert!(
        harness.seen().len() > before,
        "the drag to the next row did not move the help"
    );
}

#[test]
fn a_thumb_held_by_its_lower_half_and_dragged_above_the_bar_reaches_line_0() {
    let shape = Shape::new((60, 23), help::fit(), help_lines());
    let line = (1..shape.total)
        .find(|&line| shape.thumb(line).is_some_and(|(start, _)| start % 2 == 1))
        .expect("a line whose thumb starts in a lower half");
    let (start, _) = shape.thumb(line).unwrap();
    let row = shape.first_row() + start / 2;
    let mut panel = PanelScroll::at(Topic::Moving);
    panel.scroll(Motion::Down(line), shape.total, 23);
    panel.press(&shape, (shape.bar_column(), row));
    panel.drag(&shape, shape.first_row() - 1);
    assert_eq!(
        panel.top(),
        0,
        "the thumb dragged above the bar stopped at line {}",
        panel.top()
    );
}

fn numbers_source(count: usize) -> String {
    (1..=count).map(|n| format!("Line {n}\n\n")).collect()
}
