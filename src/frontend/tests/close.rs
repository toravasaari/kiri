//! How the pager ends: the one place where the loads stop, `close`, as
//! the route calls it once the pager's loop has returned.

use std::time::Duration;

use crate::frontend::sim::close_over_screen;
use crate::images::{ImageKey, Loads};
use crate::load::testing::Ending;

#[test]
fn close_leaves_the_screen_and_then_waits_for_the_programs_to_end() {
    let ending = Ending::default();
    let mut loads = Loads::new();
    loads.program(ImageKey::rendered("mermaid", "slow\n"), ending.clone());
    let program = ending.clone();
    close_over_screen(&mut loads, move || {
        // Left while the program still runs, which may end only now: a wait
        // for it before this would have seen it end (see [`Ending`]).
        assert!(!program.ended(), "the screen was left after the wait");
        program.let_end();
    });
    assert!(ending.ended(), "close did not wait for the program");
    // Nothing is left running: not a load, nor a program.
    assert!(loads.is_empty());
    assert!(loads.wait(Duration::ZERO));
}

#[test]
fn close_with_nothing_loading_returns_at_once() {
    let closed = close_over_screen(&mut Loads::new(), || {});
    assert!(closed.returned - closed.started < Duration::from_secs(5));
}
