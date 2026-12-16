use super::*;
use crate::typeset::caps::Capabilities;
use crate::typeset::parse::parse;
use crate::typeset::stretch;
use std::cell::Cell;
use std::rc::Rc;

/// A pen that lays nothing out and counts how it is cut.
struct Counting {
    cut: Rc<Cell<usize>>,
    measured: Rc<Cell<usize>>,
}

impl<'d> Pen<'d> for Counting {
    fn piece(&mut self, _: Piece<'d>, stack: &mut Stack) {
        stack.push(vec![Line::blank()]);
    }

    fn cut(&mut self, _: &mut Stack, _: usize) -> bool {
        self.cut.set(self.cut.get() + 1);
        true
    }

    fn cut_measured(&mut self, _: &mut Stack, _: usize) -> bool {
        self.measured.set(self.measured.get() + 1);
        true
    }

    fn save(&self) -> Saved {
        Saved::default()
    }

    fn restore(&mut self, _: &Saved, _: &Walk<'d>) {}
}

/// How many times a step over two paragraphs cuts the pen, and how many times
/// it cuts it measured, when the driver measures or does not.
fn cuts(measure: bool) -> (usize, usize) {
    let document = parse("One.\n\nTwo.\n");
    let inputs = Inputs::new(Capabilities::kitty(60));
    let mut run = Progress::begin(&inputs, (0, 0), stretch::LINES, 0..1).run;
    let walk = Walk::new(None, &document.blocks, stretch::LINES);
    let (cut, measured) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let pen = Counting {
        cut: cut.clone(),
        measured: measured.clone(),
    };
    let mut lines = Vec::new();
    let finished = step(
        pen,
        &walk,
        &mut run,
        &mut lines,
        (usize::MAX, measure, false, None),
    );
    assert!(finished);
    assert_eq!(lines.len(), 3, "two paragraphs and the blank line between");
    (cut.get(), measured.get())
}

#[test]
fn a_step_cuts_the_pen_measured_when_the_driver_measures() {
    assert_eq!(cuts(true), (0, 3), "cut_measured at each cut");
}

#[test]
fn a_step_cuts_the_pen_as_it_is_when_the_driver_does_not_measure() {
    assert_eq!(cuts(false), (3, 0), "cut at each cut");
}
