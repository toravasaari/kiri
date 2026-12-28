//! What the looks at the session's watches have seen, so that a file caught
//! half written is not read.
//!
//! A change is read only once a look at least [`POLL`] later finds the file
//! looking the same. A followed document that does not stop changing, such as
//! a log, is read after [`LONGEST_WAIT`] all the same. The state engine keeps one entry for each watch
//! ([`Polls`], keyed by [`Watched`]) and asks it what each look calls for
//! ([`Polled`]); an entry goes when its watch leaves the list, as the loop's
//! `Watcher` forgets a watch. A reread of a document forgets the change seen
//! of its source, not of an image's file, whose change is still to be
//! read, and not what the status line told.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::session::look::{Change, Look};
use crate::session::sources::{Watch, Watched};
use crate::session::state::POLL;

/// The longest a followed document that keeps changing is left unread. A
/// second is soon enough to watch a log grow, and leaves the pager that long
/// between the reads to do what the reader asks.
pub(crate) const LONGEST_WAIT: Duration = Duration::from_secs(1);

/// A change that is not read yet.
#[derive(Debug, Clone, Copy)]
struct Changing {
    /// How the file looked on the last look.
    look: Look,
    /// When it was first seen looking so.
    since: Instant,
    /// When the first of the changes that are not read was seen.
    first: Instant,
}

/// What a look at a watch calls for.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Polled {
    Nothing,
    Reload,
    /// A file of the settings changed and the settings are to be resolved
    /// again.
    Settings,
    /// The status line is to tell why the file cannot be looked at.
    Gone(String),
}

/// What the looks at one watch have seen.
#[derive(Debug, Default)]
struct Seen {
    /// The change seen on the last look.
    changed: Option<Changing>,
    /// Whether the file could not be looked at on the last look, which the
    /// status line told.
    gone: bool,
    /// The look of a change that a reload took in, until a look finds
    /// something else. A reload that could not stamp the file again, as one
    /// that could not read the document, leaves it a change to what was
    /// stamped; this look is not called for again.
    taken: Option<Look>,
    /// When a file of the settings was first not there on the looks of a
    /// run of them, and whether a resolving took that in.
    vanished: Option<Instant>,
    vanished_taken: bool,
}

/// What the looks at each watch have seen.
#[derive(Debug, Default)]
pub(crate) struct Polls {
    seen: HashMap<Watched, Seen>,
    /// The documents that are of no use half written, as a PDF is: they are
    /// read only once they stay the same.
    whole_only: Vec<Watched>,
}

impl Polls {
    /// What `change`, found by a look at `what` at `now`, calls for.
    pub(crate) fn poll(&mut self, what: &Watched, change: Change, now: Instant) -> Polled {
        let entry = self.seen.entry(what.clone()).or_default();
        let gone = std::mem::replace(&mut entry.gone, false);
        match change {
            Change::Unchanged => {
                (entry.changed, entry.taken) = (None, None);
                Polled::Nothing
            }
            Change::Changed(look) if entry.taken == Some(look) => Polled::Nothing,
            Change::Changed(look) => {
                let (since, first) = match entry.changed {
                    Some(seen) if seen.look == look => (seen.since, seen.first),
                    Some(seen) => (now, seen.first),
                    None => (now, now),
                };
                entry.changed = Some(Changing { look, since, first });
                let settled = now.saturating_duration_since(since) >= POLL;
                // An empty file is most likely one that is being written
                // anew, so it is left until it stays so.
                let overdue = matches!(what, Watched::Source(_))
                    && !self.whole_only.contains(what)
                    && look.length > 0
                    && now.saturating_duration_since(first) >= LONGEST_WAIT;
                match settled || overdue {
                    true => Polled::Reload,
                    false => Polled::Nothing,
                }
            }
            Change::Gone(why) => {
                (entry.changed, entry.taken) = (None, None);
                entry.gone = true;
                match gone {
                    true => Polled::Nothing,
                    false => Polled::Gone(why),
                }
            }
        }
    }

    /// Takes `documents` as the ones that are read only whole.
    pub(crate) fn read_only_whole(&mut self, documents: Vec<Watched>) {
        self.whole_only = documents;
    }

    /// Forgets what was seen of the watches that are not in `watches`, as
    /// the loop's `Watcher` forgets them, so that one that comes back starts
    /// afresh.
    pub(crate) fn keep(&mut self, watches: &[Watch]) {
        (self.seen).retain(|what, _| watches.iter().any(|watch| watch.what == *what));
    }

    /// What a look at the file of an image, `what`, calls for: as
    /// [`Polls::poll`] has it, but a file that is gone calls for a reload,
    /// once, so that the image shows what a missing one shows, and the
    /// status line is not told. A file that was missing when its image was
    /// loaded is no change at all: [`Watch::change`] says so.
    pub(crate) fn poll_image(&mut self, what: &Watched, change: Change, now: Instant) -> Polled {
        match self.poll(what, change, now) {
            Polled::Gone(_) => Polled::Reload,
            polled => polled,
        }
    }

    /// What a look at the configuration file or a theme file, `what`, calls
    /// for: as [`Polls::poll`] has it, a change is called for once a look
    /// finds the file as the look before did. A file that is not there is a
    /// change too, to the settings without it, and goes through the same
    /// debounce, so that an editor that removes the file and writes it anew
    /// is not resolved between the two; the status line is not told that a
    /// file is gone. A file that is back to the look it had at the start,
    /// after a change that was resolved, is called for once more, at once.
    pub(crate) fn poll_settings(&mut self, what: &Watched, change: Change, now: Instant) -> Polled {
        if !matches!(change, Change::Gone(_)) {
            let entry = self.seen.entry(what.clone()).or_default();
            // A file that is back to the look of the start, after a change
            // that was resolved, is resolved once more: its settings are
            // those in effect again, and what was told of the change is not
            // true any more.
            let back = matches!(change, Change::Unchanged)
                && (entry.taken.is_some() || entry.vanished_taken);
            // Nothing is forgotten here: the turn may read the document
            // first and drop this call, and the next look then asks again.
            // `forget_taken` clears it when the settings are asked for.
            if back {
                return Polled::Settings;
            }
            (entry.vanished, entry.vanished_taken) = (None, false);
            return match self.poll(what, change, now) {
                Polled::Reload => Polled::Settings,
                polled => polled,
            };
        }
        let entry = self.seen.entry(what.clone()).or_default();
        (entry.changed, entry.taken) = (None, None);
        match entry.vanished {
            _ if entry.vanished_taken => Polled::Nothing,
            Some(at) if now.saturating_duration_since(at) >= POLL => Polled::Settings,
            Some(_) => Polled::Nothing,
            None => {
                entry.vanished = Some(now);
                Polled::Nothing
            }
        }
    }

    /// The sources were read again: a change seen before is not one of the
    /// new version. What the status line told of a file gone stays told, and
    /// the changes seen of images' files stay: the reload takes in what it
    /// sees of them and a look says whether more came.
    pub(crate) fn reread(&mut self) {
        (self.seen.iter_mut())
            .filter(|(what, _)| matches!(what, Watched::Source(_)))
            .for_each(|(_, entry)| entry.changed = None);
    }

    /// A reload took in the change of `what`, which looked as `look` (none
    /// for a file that is gone): it is not called for again at the next
    /// look, as it would be if the reload could not read the document and
    /// the stamp stayed.
    pub(crate) fn taken_in(&mut self, what: &Watched, look: Option<Look>) {
        if let Some(entry) = self.seen.get_mut(what) {
            (entry.changed, entry.taken) = (None, look);
            (entry.vanished, entry.vanished_taken) = (None, look.is_none());
        }
    }

    /// The settings of the file that is back to its look of the start are
    /// being resolved: what was taken in of it before is forgotten, so that
    /// the look is not called for again.
    pub(crate) fn forget_taken(&mut self, what: &Watched) {
        if let Some(entry) = self.seen.get_mut(what) {
            (entry.changed, entry.taken) = (None, None);
            (entry.vanished, entry.vanished_taken) = (None, false);
        }
    }

    /// Forgets what was seen of the documents and the images, as when the
    /// way of following changes. The settings' files stay: following has
    /// nothing to do with them, and forgetting what was taken in of them
    /// would resolve them again.
    pub(crate) fn forget_followed(&mut self) {
        (self.seen).retain(|what, _| matches!(what, Watched::Settings | Watched::Theme(_)));
    }

    /// What was seen of a change in `what`, for the tests.
    #[cfg(test)]
    pub(crate) fn changed(&self, what: &Watched) -> Option<(Look, Instant)> {
        let changing = self.seen.get(what)?.changed?;
        Some((changing.look, changing.since))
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
    fn a_change_of_the_settings_file_is_called_for_when_a_later_look_finds_it_the_same() {
        let now = Instant::now();
        let later = now + Duration::from_millis(150);
        let mut polls = Polls::default();
        let what = Watched::Settings;
        assert_eq!(polls.poll_settings(&what, look(1), now), Polled::Nothing);
        assert_eq!(polls.poll_settings(&what, look(1), later), Polled::Settings);
    }

    #[test]
    fn a_settings_file_that_is_not_there_is_a_change_once_a_later_look_finds_it_so_too() {
        let now = Instant::now();
        let at = |ms| now + Duration::from_millis(ms);
        let gone = || Change::Gone("No such file".to_owned());
        let mut polls = Polls::default();
        let what = Watched::Settings;
        assert_eq!(polls.poll_settings(&what, gone(), at(0)), Polled::Nothing);
        assert_eq!(polls.poll_settings(&what, gone(), at(50)), Polled::Nothing);
        assert_eq!(
            polls.poll_settings(&what, gone(), at(150)),
            Polled::Settings
        );
        // Resolved for it, it is not called for again while it stays so.
        polls.taken_in(&what, None);
        assert_eq!(polls.poll_settings(&what, gone(), at(300)), Polled::Nothing);
        // The file back, and gone again, starts afresh.
        assert_eq!(
            polls.poll_settings(&what, Change::Unchanged, at(400)),
            Polled::Settings
        );
        polls.forget_taken(&what);
        assert_eq!(polls.poll_settings(&what, gone(), at(500)), Polled::Nothing);
        assert_eq!(
            polls.poll_settings(&what, gone(), at(650)),
            Polled::Settings
        );
    }

    #[test]
    fn a_settings_file_that_goes_back_to_the_look_of_the_start_is_called_for_once() {
        let now = Instant::now();
        let at = |ms| now + Duration::from_millis(ms);
        let mut polls = Polls::default();
        let what = Watched::Settings;
        // Nothing was resolved: a file as it was is no change.
        assert_eq!(
            polls.poll_settings(&what, Change::Unchanged, at(0)),
            Polled::Nothing
        );
        polls.poll_settings(&what, look(2), at(100));
        assert_eq!(
            polls.poll_settings(&what, look(2), at(250)),
            Polled::Settings
        );
        polls.taken_in(
            &what,
            Some(Look {
                modified: None,
                length: 2,
            }),
        );
        assert_eq!(
            polls.poll_settings(&what, look(2), at(400)),
            Polled::Nothing
        );
        // As at the start: it is asked for until it is resolved, and then it
        // is the same as before.
        for ms in [500, 550] {
            assert_eq!(
                polls.poll_settings(&what, Change::Unchanged, at(ms)),
                Polled::Settings
            );
        }
        polls.forget_taken(&what);
        assert_eq!(
            polls.poll_settings(&what, Change::Unchanged, at(650)),
            Polled::Nothing
        );
    }

    #[test]
    fn a_settings_file_that_comes_back_to_the_look_of_the_start_after_it_was_gone_is_called_for() {
        let now = Instant::now();
        let at = |ms| now + Duration::from_millis(ms);
        let mut polls = Polls::default();
        let what = Watched::Settings;
        let gone = || Change::Gone("No such file".to_owned());
        polls.poll_settings(&what, gone(), at(0));
        assert_eq!(
            polls.poll_settings(&what, gone(), at(150)),
            Polled::Settings
        );
        polls.taken_in(&what, None);
        assert_eq!(
            polls.poll_settings(&what, Change::Unchanged, at(300)),
            Polled::Settings
        );
        polls.forget_taken(&what);
        assert_eq!(
            polls.poll_settings(&what, Change::Unchanged, at(450)),
            Polled::Nothing
        );
    }

    #[test]
    fn a_settings_file_that_is_back_before_the_second_look_is_not_a_change_to_read_as_gone() {
        let now = Instant::now();
        let at = |ms| now + Duration::from_millis(ms);
        let mut polls = Polls::default();
        let what = Watched::Settings;
        let gone = Change::Gone("No such file".to_owned());
        assert_eq!(polls.poll_settings(&what, gone, at(0)), Polled::Nothing);
        // The new file is another look: it waits for a look to agree.
        assert_eq!(
            polls.poll_settings(&what, look(2), at(150)),
            Polled::Nothing
        );
        assert_eq!(
            polls.poll_settings(&what, look(2), at(300)),
            Polled::Settings
        );
    }

    #[test]
    fn a_reread_keeps_what_was_seen_of_the_images_files_and_taken_in_forgets_it() {
        let now = Instant::now();
        let (_, [a, _]) = two();
        let image = Watched::Image("a.png".into());
        let mut polls = Polls::default();
        polls.poll(&a, look(1), now);
        polls.poll_image(&image, look(2), now);
        polls.reread();
        assert_eq!(polls.changed(&a), None);
        assert!(polls.changed(&image).is_some());
        polls.taken_in(
            &image,
            Some(Look {
                modified: None,
                length: 2,
            }),
        );
        assert_eq!(polls.changed(&image), None);
    }

    #[test]
    fn a_change_a_reload_took_in_is_not_called_for_again_until_the_file_looks_otherwise() {
        let now = Instant::now();
        let image = Watched::Image("a.png".into());
        let mut polls = Polls::default();
        polls.poll_image(&image, look(2), now);
        polls.taken_in(
            &image,
            Some(Look {
                modified: None,
                length: 2,
            }),
        );
        // The stamp did not move, so the looks go on finding the change,
        // also more than a `POLL` after the first of them, when the
        // debounce would call for the reload.
        let at = |ms| now + Duration::from_millis(ms);
        for ms in [150, 300, 450] {
            assert_eq!(polls.poll_image(&image, look(2), at(ms)), Polled::Nothing);
        }
        // Another look is a change of its own, and goes through the debounce.
        assert_eq!(polls.poll_image(&image, look(3), at(500)), Polled::Nothing);
        let after = at(650);
        assert_eq!(polls.poll_image(&image, look(3), after), Polled::Reload);
        // A file that looks as stamped again starts afresh.
        polls.taken_in(
            &image,
            Some(Look {
                modified: None,
                length: 3,
            }),
        );
        polls.poll_image(&image, Change::Unchanged, after);
        assert_eq!(polls.poll_image(&image, look(3), after), Polled::Nothing);
        let much_later = after + Duration::from_millis(150);
        assert_eq!(
            polls.poll_image(&image, look(3), much_later),
            Polled::Reload
        );
    }

    #[test]
    fn a_file_that_never_stops_changing_is_read_now_and_then() {
        let now = Instant::now();
        let (_, [a, _]) = two();
        let mut polls = Polls::default();
        // A look every 100 ms, each finding the file longer than the last.
        let mut read = Vec::new();
        for tick in 0..50_u64 {
            let at = now + Duration::from_millis(tick * 100);
            if polls.poll(&a, look(tick + 1), at) == Polled::Reload {
                read.push(tick * 100);
                polls.taken_in(&a, None);
            }
        }
        // Each read comes a second after the first change that was not read.
        assert_eq!(read, [1000, 2100, 3200, 4300]);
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
