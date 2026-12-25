//! The line that shows how far loading a document's images has got, such as
//! `kiri: loading images 2/5…`. It shows while loading takes long enough for
//! the reader to wonder: with mermaid-cli, a second or more per diagram.
//!
//! It is the progress line of the one wait loop of `src/frontend/loads.rs`,
//! `until_over`, with or without the hint that Space opens the pager, and
//! the line of `while_waiting`, which also tells that kiri waits for a PDF's
//! open. The line has no thread of its own.

use std::io::Write;
use std::time::{Duration, Instant};

/// How long drawing may take before the line shows.
pub const DELAY: Duration = Duration::from_millis(500);

/// The line for `done` of `total` images.
pub fn line(done: usize, total: usize) -> String {
    format!("kiri: loading images {done}/{total}…")
}

/// Waits with `wait`, which waits at most the time it is given and tells
/// whether what it waits for is over, for `limit` at most. When that
/// takes longer than `delay`, `text` shows on `out`, a terminal, until it
/// is over, and is then wiped.
pub fn while_waiting(
    mut out: impl Write,
    delay: Duration,
    limit: Duration,
    text: &str,
    mut wait: impl FnMut(Duration) -> bool,
) {
    if wait(delay.min(limit)) || limit <= delay {
        return;
    }
    let _ = write!(out, "\r\x1b[2K{text}");
    let _ = out.flush();
    wait(limit - delay);
    let _ = write!(out, "\r\x1b[2K");
    let _ = out.flush();
}

/// What the line says after the count where Space or Enter opens the
/// pager before the work is over.
pub const HINT: &str = " (space: open now)";

/// How long [`until_over`] waits for a key or a load before it asks
/// again how far the work has got.
const STEP: Duration = Duration::from_millis(50);

/// What one step of a wait came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Under way: done of total loads counted.
    Working(usize, usize),
    /// Nothing is loading any more, or a signal came.
    Over,
    /// The reader pressed Space or Enter.
    Skipped,
}

/// Waits with `step`, which waits at most the time it is given, as long as
/// it says the work is under way. Once `delay` has passed, the line
/// `kiri: loading images done/total…` shows on `out`, a terminal, while
/// total is above 0, with [`HINT`] after it when `hint`, and changes as the
/// work goes on; it is wiped before this returns. Whether the reader
/// skipped the rest of the wait.
///
/// The first call of `step` is given no time to wait, each later one
/// [`STEP`]: it looks, the line shows, and then it waits.
pub fn until_over(
    mut out: impl Write,
    delay: Duration,
    hint: bool,
    mut step: impl FnMut(Duration) -> Step,
) -> bool {
    let start = Instant::now();
    let mut shown = None;
    let mut most = Duration::ZERO;
    let skipped = loop {
        match step(most) {
            Step::Over => break false,
            Step::Skipped => break true,
            Step::Working(done, total) => {
                if start.elapsed() >= delay && total > 0 {
                    let hint = if hint { HINT } else { "" };
                    let text = format!("{}{hint}", line(done, total));
                    if shown.as_ref() != Some(&text) {
                        // At the start of the line, over what was there.
                        let _ = write!(out, "\r\x1b[2K{text}");
                        let _ = out.flush();
                        shown = Some(text);
                    }
                }
            }
        }
        most = STEP;
    };
    if shown.is_some() {
        let _ = write!(out, "\r\x1b[2K");
        let _ = out.flush();
    }
    skipped
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    /// Output that the test can read while it is written.
    #[derive(Clone, Default)]
    struct Shared(Arc<Mutex<Vec<u8>>>);

    impl Shared {
        fn text(&self) -> String {
            String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
        }
    }

    impl Write for Shared {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().write(bytes)
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    const WIPE: &str = "\r\x1b[2K";

    #[test]
    fn the_line_counts_the_images() {
        assert_eq!(line(2, 5), "kiri: loading images 2/5…");
    }

    /// A wait that is over after `takes`, on a clock it keeps itself, and
    /// the times it was given.
    fn waiting(takes: Duration) -> (impl FnMut(Duration) -> bool, Arc<Mutex<Vec<Duration>>>) {
        let given = Arc::new(Mutex::new(Vec::new()));
        let mut passed = Duration::ZERO;
        let noted = Arc::clone(&given);
        let wait = move |most: Duration| {
            noted.lock().unwrap().push(most);
            passed += most.min(takes.saturating_sub(passed));
            passed >= takes
        };
        (wait, given)
    }

    /// `steps` for [`until_over`], in turn, then `Over`, and the times it
    /// was given.
    fn stepping(steps: &[Step]) -> (impl FnMut(Duration) -> Step + '_, Arc<Mutex<Vec<Duration>>>) {
        let given = Arc::new(Mutex::new(Vec::new()));
        let noted = Arc::clone(&given);
        let mut steps = steps.iter().copied();
        let step = move |most| {
            noted.lock().unwrap().push(most);
            steps.next().unwrap_or(Step::Over)
        };
        (step, given)
    }

    #[test]
    fn a_skippable_wait_over_in_time_shows_nothing() {
        let out = Shared::default();
        let hour = Duration::from_secs(3600);
        let (step, _) = stepping(&[Step::Working(0, 2), Step::Working(1, 2)]);
        let skipped = until_over(out.clone(), hour, true, step);
        assert!(!skipped);
        assert_eq!(out.text(), "");
    }

    #[test]
    fn a_skippable_wait_shows_its_count_and_the_hint_and_wipes_it() {
        let out = Shared::default();
        let (step, _) = stepping(&[
            Step::Working(0, 2),
            Step::Working(0, 2),
            Step::Working(1, 2),
        ]);
        let skipped = until_over(out.clone(), Duration::ZERO, true, step);
        assert!(!skipped);
        assert_eq!(
            out.text(),
            format!("{WIPE}{}{HINT}{WIPE}{}{HINT}{WIPE}", line(0, 2), line(1, 2))
        );
    }

    #[test]
    fn space_or_enter_ends_a_skippable_wait_before_the_work_is_over() {
        let out = Shared::default();
        let (step, _) = stepping(&[
            Step::Working(0, 3),
            Step::Working(1, 3),
            Step::Skipped,
            Step::Working(2, 3),
        ]);
        assert!(until_over(out.clone(), Duration::ZERO, true, step));
        assert!(out.text().contains(&line(1, 3)), "{:?}", out.text());
        assert!(!out.text().contains(&line(2, 3)), "{:?}", out.text());
        assert!(out.text().ends_with(WIPE), "{:?}", out.text());
    }

    #[test]
    fn the_first_step_is_given_no_time_and_each_later_one_a_step() {
        let (step, given) = stepping(&[Step::Working(0, 1), Step::Working(0, 1)]);
        until_over(Shared::default(), Duration::ZERO, false, step);
        assert_eq!(
            *given.lock().unwrap(),
            [Duration::ZERO, STEP, STEP],
            "two steps under way, and the one that ends the wait"
        );
    }

    #[test]
    fn a_wait_without_the_hint_shows_nothing_for_work_done_in_time() {
        let out = Shared::default();
        let hour = Duration::from_secs(3600);
        let (step, _) = stepping(&[Step::Working(0, 2), Step::Working(1, 2)]);
        assert!(!until_over(out.clone(), hour, false, step));
        assert_eq!(out.text(), "");
    }

    #[test]
    fn a_wait_without_the_hint_shows_the_count_once_the_delay_has_passed_and_wipes_it() {
        let out = Shared::default();
        let (step, _) = stepping(&[Step::Working(0, 3), Step::Working(2, 3)]);
        until_over(out.clone(), Duration::ZERO, false, step);
        assert_eq!(
            out.text(),
            format!("{WIPE}{}{WIPE}{}{WIPE}", line(0, 3), line(2, 3))
        );
    }

    #[test]
    fn a_wait_shows_nothing_while_no_loads_are_counted() {
        let out = Shared::default();
        let (step, _) = stepping(&[Step::Working(0, 0), Step::Working(0, 0)]);
        until_over(out.clone(), Duration::ZERO, true, step);
        assert_eq!(out.text(), "");
    }

    #[test]
    fn a_wait_over_in_time_shows_nothing() {
        let out = Shared::default();
        let (wait, given) = waiting(Duration::from_millis(300));
        let (second, five) = (Duration::from_secs(1), Duration::from_secs(5));
        while_waiting(out.clone(), second, five, "closing", wait);
        assert_eq!(out.text(), "");
        assert_eq!(*given.lock().unwrap(), [second]);
    }

    #[test]
    fn a_longer_wait_shows_its_line_until_it_is_over_and_wipes_it() {
        let out = Shared::default();
        let (wait, given) = waiting(Duration::from_millis(1500));
        let (second, five) = (Duration::from_secs(1), Duration::from_secs(5));
        while_waiting(out.clone(), second, five, "closing", wait);
        assert_eq!(out.text(), format!("{WIPE}closing{WIPE}"));
        assert_eq!(*given.lock().unwrap(), [second, Duration::from_secs(4)]);
    }
}
