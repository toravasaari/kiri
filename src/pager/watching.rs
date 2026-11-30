//! The pager's side of what the session watches: the loop looks at the
//! files the session says are watched, as often as the watcher allows, and
//! tells the step what it found.
//!
//! The session says what is watched (`Session::watches`, in
//! `src/session/sources.rs`), the `Watcher` in `Origin` decides which
//! watches are due, and the platform's files look at them. What a look
//! found is decided in the step (`src/session/step.rs`).

use super::Origin;
use crate::session::sources::Session;
use crate::session::step::{Msg, Pager};

/// Looks at the watches of the session that are due, and gives what the
/// looks found, as the message the step takes them in. A pager with no
/// files behind its sources finds nothing: it has no watches either.
pub(super) fn poll(pager: &Pager, source: &mut Origin, session: &Session) -> Msg {
    let view = pager.state.document().view;
    let watches = session.watches(view, pager.state.follow.on());
    let mut files = source.files.as_deref_mut();
    let looks = (source.watcher).due(&watches, pager.now(), |path| match files.as_mut() {
        Some(files) => files.look(path),
        None => Err("no file to look at".to_owned()),
    });
    Msg::Changed(looks)
}
