use super::*;

fn candidate(key: char, bytes: u64, used: u64, near: bool, tie: u32) -> Candidate<char> {
    Candidate {
        key,
        bytes,
        used,
        near,
        tie,
    }
}

#[test]
fn nothing_goes_while_the_total_is_within_the_budget() {
    let candidates = vec![candidate('a', 100, 1, false, 0)];
    assert!(over(100, 100, candidates).is_empty());
}

#[test]
fn the_one_used_longest_ago_goes_first_and_the_list_stops_in_time() {
    let candidates = vec![
        candidate('a', 100, 3, false, 0),
        candidate('b', 100, 1, false, 1),
        candidate('c', 100, 2, false, 2),
    ];
    assert_eq!(over(300, 150, candidates.clone()), vec!['b', 'c']);
    assert_eq!(over(300, 0, candidates), vec!['b', 'c', 'a']);
}

#[test]
fn what_is_near_goes_after_what_is_not_however_long_ago_it_was_used() {
    let candidates = vec![
        candidate('a', 100, 1, true, 0),
        candidate('b', 100, 9, false, 1),
    ];
    assert_eq!(over(200, 150, candidates.clone()), vec!['b']);
    assert_eq!(over(200, 50, candidates), vec!['b', 'a']);
}

#[test]
fn the_tie_decides_between_entries_used_at_the_same_time() {
    let candidates = vec![
        candidate('a', 10, 5, false, 2),
        candidate('b', 10, 5, false, 1),
    ];
    assert_eq!(over(20, 0, candidates), vec!['b', 'a']);
}

#[test]
fn the_total_may_hold_more_than_the_candidates() {
    // 500 held, 400 of them not up for letting go: even all of the
    // candidates cannot bring it to 50, and the list is all of them.
    let candidates = vec![candidate('a', 100, 1, false, 0)];
    assert_eq!(over(500, 50, candidates), vec!['a']);
}
