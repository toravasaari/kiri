//! The pager's side of what the session watches: the loop looks at the
//! watched files and tells the step what it found.
//!
//! The session says what is watched (`Session::watches`, in
//! `src/session/sources.rs`), the `Watcher` in `Origin` decides which
//! watches are due, and the platform's files look at them. The image files
//! of a followed document are listed here and not by the session, which
//! may not use `src/images/`: the files know them, as the stamps of a
//! reload (`SourceFiles::images`), and their watches follow the list
//! after the session's. What a look found is decided in the step
//! (`src/session/step.rs`). The watches that left the list are also
//! forgotten in the step's debounce, as the `Watcher` forgets them,
//! because the step does not see the list.

use std::time::Duration;

use super::Origin;
use crate::load::watch::SourceFiles;
use crate::session::sources::{Session, Watch, Watched};
use crate::session::state::POLL;
use crate::session::step::{Msg, Pager};

/// Looks at the watches of the session that are due, and gives what the
/// looks found, as the message the step takes them in. A pager with no
/// files behind its sources finds nothing: it has no watches either.
pub(super) fn poll(pager: &mut Pager, source: &mut Origin, session: &Session) -> Msg {
    let view = pager.state.document().view;
    let following = pager.state.follow.on();
    let mut watches = session.watches(view, following);
    if let (true, Some(files)) = (following, source.files.as_deref()) {
        let document = session.reread(view).map(|job| job.document);
        watches.extend(document.into_iter().flat_map(|at| images(files, at, POLL)));
    }
    pager.state.polls.keep(&watches);
    let mut files = source.files.as_deref_mut();
    let looks = (source.watcher).due(&watches, pager.now(), |path| match files.as_mut() {
        Some(files) => files.look(path),
        None => Err("no file to look at".to_owned()),
    });
    Msg::Changed(looks)
}

/// The watches of the image files of the document numbered `document`, one
/// for each file, looked at every `every` since it was loaded.
fn images(files: &dyn SourceFiles, document: usize, every: Duration) -> Vec<Watch> {
    let watch = |(path, since): (std::path::PathBuf, _)| Watch {
        what: Watched::Image(path.clone()),
        path,
        every,
        since,
    };
    files.images(document).into_iter().map(watch).collect()
}
