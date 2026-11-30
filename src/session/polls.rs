//! What the looks at the session's watches have seen, so that a file caught
//! half written is not read.
//!
//! A change is read only once a look at least [`POLL`] later finds the file
//! looking the same. The state engine keeps one entry for each watch
//! ([`Polls`], keyed by [`Watched`]) and asks it what each look calls for
//! ([`Polled`]); an entry goes when its watch leaves the list, as the loop's
//! `Watcher` forgets a watch; a reread forgets the change seen, not what the
//! status line told.

use std::collections::HashMap;
use std::time::Instant;

use crate::session::look::{Change, Look};
use crate::session::sources::{Watch, Watched};
use crate::session::state::POLL;

/// What a look at a watch calls for.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Polled {
    Nothing,
    Reload,
    /// The status line is to tell why the file cannot be looked at.
    Gone(String),
}

/// What the looks at one watch have seen.
#[derive(Debug, Default)]
struct Seen {
    /// How a change looked on the last look, and when it was first seen
    /// looking so.
    changed: Option<(Look, Instant)>,
    /// Whether the file could not be looked at on the last look, which the
    /// status line told.
    gone: bool,
}

/// What the looks at each watch have seen.
#[derive(Debug, Default)]
pub(crate) struct Polls {
    seen: HashMap<Watched, Seen>,
}

impl Polls {
    /// What `change`, found by a look at `what` at `now`, calls for.
    pub(crate) fn poll(&mut self, what: &Watched, change: Change, now: Instant) -> Polled {
        let entry = self.seen.entry(what.clone()).or_default();
        let gone = std::mem::replace(&mut entry.gone, false);
        match change {
            Change::Unchanged => {
                entry.changed = None;
                Polled::Nothing
            }
            Change::Changed(look) => match entry.changed {
                Some((seen, at)) if seen == look => {
                    match now.saturating_duration_since(at) >= POLL {
                        true => Polled::Reload,
                        false => Polled::Nothing,
                    }
                }
                _ => {
                    entry.changed = Some((look, now));
                    Polled::Nothing
                }
            },
            Change::Gone(why) => {
                entry.changed = None;
                entry.gone = true;
                match gone {
                    true => Polled::Nothing,
                    false => Polled::Gone(why),
                }
            }
        }
    }

    /// Forgets what was seen of the watches that are not in `watches`, as
    /// the loop's `Watcher` forgets them, so that one that comes back starts
    /// afresh.
    pub(crate) fn keep(&mut self, watches: &[Watch]) {
        (self.seen).retain(|what, _| watches.iter().any(|watch| watch.what == *what));
    }

    /// The source was read again: a change seen before is not one of the
    /// new version. What the status line told of a file gone stays told.
    pub(crate) fn reread(&mut self) {
        (self.seen.values_mut()).for_each(|entry| entry.changed = None);
    }

    /// Forgets everything seen, as when the way of following changes.
    pub(crate) fn clear(&mut self) {
        self.seen.clear();
    }

    /// What was seen of a change in `what`, for the tests.
    #[cfg(test)]
    pub(crate) fn changed(&self, what: &Watched) -> Option<(Look, Instant)> {
        self.seen.get(what)?.changed
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::session::sources::Session;

    fn look(length: u64) -> Change {
        Change::Changed(Look {
            modified: None,
            length,
        })
    }

    fn two() -> (Session, [Watched; 2]) {
        let session = Session::new(["a.md", "b.md"]);
        let ids = [0, 1].map(|n| Watched::Source(session.sources()[n].id()));
        (session, ids)
    }

    #[test]
    fn each_watch_has_a_debounce_of_its_own() {
        let (now, later) = (Instant::now(), Instant::now() + Duration::from_millis(150));
        let (_, [a, b]) = two();
        let mut polls = Polls::default();
        assert_eq!(polls.poll(&a, look(1), now), Polled::Nothing);
        // `b` has not seen the change that `a` has.
        assert_eq!(polls.poll(&b, look(1), later), Polled::Nothing);
        assert_eq!(polls.poll(&a, look(1), later), Polled::Reload);
    }

    #[test]
    fn a_watch_that_left_the_list_is_forgotten_and_a_reread_forgets_the_change() {
        let now = Instant::now();
        let later = now + Duration::from_millis(150);
        let (session, [a, b]) = two();
        let mut polls = Polls::default();
        polls.poll(&a, look(1), now);
        polls.poll(&b, look(1), now);
        polls.reread();
        assert_eq!(polls.changed(&a), None);
        polls.poll(&a, look(1), now);
        polls.poll(&b, look(1), now);
        // Neither source has a file, so no watch is listed: all are
        // forgotten, and a change is seen as for the first time.
        polls.keep(&session.watches(session.base().id(), true));
        assert_eq!(polls.poll(&a, look(1), later), Polled::Nothing);
    }

    #[test]
    fn a_file_that_is_gone_is_told_once() {
        let now = Instant::now();
        let (_, [a, _]) = two();
        let mut polls = Polls::default();
        let gone = || Change::Gone("gone".to_owned());
        assert_eq!(polls.poll(&a, gone(), now), Polled::Gone("gone".to_owned()));
        assert_eq!(polls.poll(&a, gone(), now), Polled::Nothing);
    }
}
