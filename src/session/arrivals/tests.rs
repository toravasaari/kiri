use super::*;
use crate::session::settings::SearchCase;
use crate::typeset::model::Document;

fn file(file: usize) -> Replaced {
    Replaced {
        file,
        document: Document::new(Vec::new()).into(),
    }
}

/// The numbers of the files taken in at `now`.
fn taken(state: &mut State, now: Instant) -> Vec<usize> {
    let files = state.take_arrivals(now);
    files.iter().map(|replaced| replaced.file).collect()
}

const fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

#[test]
fn what_came_is_taken_in_at_once_and_together_and_only_once() {
    let (mut state, now) = (State::new(SearchCase::Smart), Instant::now());
    assert_eq!(state.arrivals_left(now), None);
    state.arrivals.came([file(2)]);
    state.arrivals.came([file(0), file(1)]);
    assert_eq!(state.arrivals_left(now), Some(Duration::ZERO));
    assert_eq!(taken(&mut state, now), [2, 0, 1]);
    assert_eq!(state.arrivals_left(now), None);
    assert!(taken(&mut state, now).is_empty());
}

/// How long the next files wait after a round that took files in and `took`
/// so long.
fn gap_after(took: Duration) -> Duration {
    let (mut state, start) = (State::new(SearchCase::Smart), Instant::now());
    state.arrivals.came([file(0)]);
    assert_eq!(taken(&mut state, start), [0]);
    let shown = start + took;
    state.arrivals.shown(shown);
    state.arrivals.came([file(1)]);
    let left = state.arrivals_left(shown).expect("a file waits");
    assert!(taken(&mut state, shown + left - ms(1)).is_empty());
    // A later wait for keys is of a round that took nothing in.
    state.arrivals.shown(shown + left - ms(1));
    assert_eq!(state.arrivals_left(shown + left - ms(1)), Some(ms(1)));
    assert_eq!(taken(&mut state, shown + left), [1]);
    left
}

#[test]
fn the_next_files_wait_for_the_gap_or_ten_times_the_round_whichever_is_longer() {
    assert_eq!(gap_after(ms(0)), ms(200));
    assert_eq!(gap_after(ms(20)), ms(200));
    assert_eq!(gap_after(ms(21)), ms(210));
    assert_eq!(gap_after(ms(900)), ms(9000));
}
