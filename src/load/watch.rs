//! What the pager asks of the file behind a document: to read it again, to
//! look at it, and when to look.
//!
//! The pager's loop (`src/pager/mod.rs`) reaches the file only through
//! [`SourceFiles`], which the frontends implement for the platform's files
//! and the simulated frontend for its disk. The session says what is watched
//! (`Session::watches`, in `src/session/sources.rs`) and the [`Watcher`]
//! decides when each watch is looked at, so that the model keeps no clock.
//!
//! `SourceFiles` runs the session's job of reading a source again, with the
//! images brought up to date for it, and tells how the file looked when it
//! did, how a file looks now, and how to open another file as a document of
//! its own (`open`, which numbers the keys of its images apart from the
//! others'). `Reloaded` is what a reread came to: the document, the document
//! with warnings, why it failed, or that the answer comes later (`answer_came`
//! and `answered`). The `Watcher` keeps when each of the
//! session's watches was last looked at and looks at those that are due, so
//! that a watch is looked at at most once its period, as the loop's turns
//! come faster. `PlatformFiles` and the simulated frontend's `SimFiles`
//! implement `SourceFiles`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::images::{Images, Loads};
use crate::session::look::Look;
use crate::session::page_texts::{Texts, TextsCame};
use crate::session::sources::{Looked, Reread, Watch, Watched};
use crate::typeset::caps::Capabilities;
use crate::typeset::images::bookmarks::Bookmarks;
use crate::typeset::input::Input;
use crate::typeset::model::Document;

/// The files behind a session's sources, as the pager's loop reaches them.
pub trait SourceFiles {
    /// How the file at `path` looks now, as the pager asks while it follows
    /// it; why it cannot be looked at otherwise.
    fn look(&mut self, path: &Path) -> Result<Look, String>;

    /// Runs `job`, the reading of a source again: the file is looked at
    /// first, which is before it is read, so that a change made meanwhile
    /// counts, and then its text is read and parsed, with `images` brought
    /// up to date for the document as it is shown in a window with `caps`:
    /// it keeps at once what the document still shows. What `images` held
    /// that the document no longer shows, or that must load anew, is set
    /// aside in it, as [`crate::images::reload_in_background`] does, which
    /// also stops in `loads` the load of an image whose file changed again.
    /// It starts no load: the pager does, for the images its planner wants
    /// and `images` does not hold.
    /// `shown` is the document the source was read as last, when the pager
    /// shows it: a CSV that only grew at its end is parsed on from it.
    /// Gives the look, `None` when the file could not be looked at, and
    /// what the reread came to.
    fn reread(
        &mut self,
        job: &Reread,
        shown: Option<&crate::typeset::model::Document>,
        images: &mut Images,
        loads: &mut Loads,
        caps: &Capabilities,
    ) -> (Option<Look>, Reloaded);

    /// Whether the answer of the reread that `reread` left pending, by giving
    /// [`Reloaded::Pending`], has come. The pager asks at each poll of the
    /// loads while one waits, and when it has come, ends its layout and asks
    /// for the answer with [`SourceFiles::answered`]. A reread that waits
    /// takes work in `loads` (`Loads::ask`) and finds its answer there
    /// (`Loads::poll_answers`). Files whose rereads never wait say no.
    fn answer_came(&mut self, loads: &mut Loads) -> bool {
        let _ = loads;
        false
    }

    /// The answer of the reread that was left pending, once
    /// [`SourceFiles::answer_came`] said it came, as `reread` gives it: with
    /// the same arguments, for the document that is shown now, which a resize
    /// may have laid out again since the reread was asked for. A reread asked
    /// for while one waits gives way to the newer: the files answer the
    /// newest only.
    fn answered(
        &mut self,
        job: &Reread,
        shown: Option<&crate::typeset::model::Document>,
        images: &mut Images,
        loads: &mut Loads,
        caps: &Capabilities,
    ) -> (Option<Look>, Reloaded) {
        let _ = (job, shown, images, loads, caps);
        (None, Reloaded::Failed("no reread is waiting".to_owned()))
    }

    /// Asks for a slice of the outline of the PDF of the document numbered
    /// `document` from its entry `from`, the first being 0. The pager asks at
    /// each poll of the loads while it wants one: nothing is asked while a
    /// slice, of any document, is on its way. Files without an outline do nothing.
    fn read_outline(&mut self, document: usize, from: usize, loads: &mut Loads) {
        let _ = (document, from, loads);
    }

    /// The slice of an outline that came since the last call, if one did, with
    /// the number of its document: `None` inside when it could not be read.
    fn outline_came(&mut self, loads: &mut Loads) -> Option<(usize, Option<Bookmarks>)> {
        let _ = loads;
        None
    }

    /// Asks for `texts`, the file named by the number of its document. The pager
    /// asks at each poll of the loads while a search wants some: nothing is asked
    /// while other texts are on their way. Files with no pages of a PDF do
    /// nothing.
    fn read_texts(&mut self, texts: Texts, loads: &mut Loads) {
        let _ = (texts, loads);
    }

    /// What came of the texts asked for since the last call, if it did, with
    /// the number of their document.
    fn texts_came(&mut self, loads: &mut Loads) -> Option<(usize, TextsCame)> {
        let _ = loads;
        None
    }

    /// The documents that came since the last call for files of the stream
    /// that the run began without, each by the number of its file. The pager
    /// asks at each poll of the loads. Files that are all there from the
    /// start give none.
    fn files_came(&mut self) -> Vec<(usize, Document)> {
        Vec::new()
    }

    /// Opens the file at `path`, read as `input`, as a document of its
    /// own: as [`SourceFiles::reread`] reads one, but the document is new,
    /// and the keys of its images carry `document`, a number no other
    /// document of the session has, so that what `images` holds of the
    /// others stays. A platform that cannot open files says so.
    fn open(
        &mut self,
        path: &Path,
        input: Input,
        document: usize,
        images: &mut Images,
        loads: &mut Loads,
        caps: &Capabilities,
    ) -> (Option<Look>, Reloaded) {
        let _ = (path, input, document, images, loads, caps);
        (None, Reloaded::Failed("cannot be opened here".to_owned()))
    }

    /// The files behind the images of the document numbered `document`,
    /// each once, with how it looked when its image was last loaded, `None`
    /// when it could not be looked at: what a followed document's image
    /// watches are made of. Only local files are listed, not remote
    /// images, `data:` URLs or diagrams. A platform that keeps no stamps
    /// lists none.
    fn images(&self, document: usize) -> Vec<(PathBuf, Option<Look>)> {
        let _ = document;
        Vec::new()
    }

    /// The document numbered `document` is closed: whatever is kept of it
    /// to tell a changed image file, such as the looks of
    /// the files, goes.
    fn forget(&mut self, document: usize) {
        let _ = document;
    }
}

/// What reloading the document came to.
pub enum Reloaded {
    Document(Document),
    /// As `Document`, with warnings about it, the first of which the
    /// pager shows.
    Warned(Document, Vec<crate::typeset::diagnostic::Diagnostic>),
    /// The document could not be read again: why, as the status line says
    /// it.
    Failed(String),
    /// The files are still reading the document, and answer later
    /// ([`SourceFiles::answer_came`] and [`SourceFiles::answered`]); the pager
    /// goes on showing the document it has. Only a PDF's reread gives it:
    /// a text document is read at once.
    Pending,
}

/// When each watch was last looked at.
#[derive(Debug, Default)]
pub struct Watcher {
    looked: HashMap<Watched, Instant>,
}

impl Watcher {
    /// Looks, with `look`, at each of `watches` that is due at `now`: one
    /// not looked at before, or looked at `every` ago or longer, and gives
    /// what each look found. Forgets the watches that are not in `watches`,
    /// so that one that comes back is looked at as one never looked at. The
    /// loop asks on every quiet turn, also when nothing is watched, so a
    /// watch that leaves the list, as a source's does when follow is turned
    /// off, is forgotten on the next turn and looked at at once when it
    /// returns.
    pub fn due(
        &mut self,
        watches: &[Watch],
        now: Instant,
        mut look: impl FnMut(&Path) -> Result<Look, String>,
    ) -> Vec<Looked> {
        self.looked
            .retain(|what, _| watches.iter().any(|watch| watch.what == *what));
        let mut found = Vec::new();
        for watch in watches {
            let due = (self.looked.get(&watch.what))
                .is_none_or(|at| now.saturating_duration_since(*at) >= watch.every);
            if due {
                self.looked.insert(watch.what.clone(), now);
                let change = watch.change(look(&watch.path));
                found.push(Looked {
                    what: watch.what.clone(),
                    change,
                });
            }
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::Duration;

    use super::*;
    use crate::session::look::Change;
    use crate::session::sources::{Session, SourceFile};
    use crate::typeset::input::Input;

    const EVERY: Duration = Duration::from_millis(100);

    fn look(length: u64) -> Look {
        Look {
            modified: None,
            length,
        }
    }

    fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    /// Watches of two sources of a session, `a.md` since a look of length
    /// 1 and `b.md` since none.
    fn two() -> (Vec<Watch>, [Watched; 2]) {
        let mut session = Session::new(["a.md", "b.md"]);
        let ids: Vec<_> = session.sources().iter().map(|source| source.id()).collect();
        for (id, name, look) in [(ids[0], "a.md", Some(look(1))), (ids[1], "b.md", None)] {
            let (path, input) = (PathBuf::from(name), Input::Markdown);
            session.read_from(id, SourceFile { path, input, look });
        }
        let watches = session.watches(session.base().id(), true);
        let what = [Watched::Source(ids[0]), Watched::Source(ids[1])];
        (watches, what)
    }

    /// A look at any path that finds `look(1)`, which counts its calls.
    fn finds_one(calls: &mut Vec<PathBuf>) -> impl FnMut(&Path) -> Result<Look, String> + '_ {
        |path| {
            calls.push(path.to_owned());
            Ok(look(1))
        }
    }

    #[test]
    fn a_watch_not_looked_at_before_is_due_at_once() {
        let (watches, [a, b]) = two();
        let (mut watcher, mut calls) = (Watcher::default(), Vec::new());
        let looked = watcher.due(&watches, Instant::now(), finds_one(&mut calls));
        // `a.md` looks as it did, and `b.md` had no look to look as.
        let found = [
            Looked {
                what: a,
                change: Change::Unchanged,
            },
            Looked {
                what: b,
                change: Change::Changed(look(1)),
            },
        ];
        assert_eq!(looked, found);
        assert_eq!(calls, [PathBuf::from("a.md"), PathBuf::from("b.md")]);
    }

    #[test]
    fn a_watch_is_not_due_before_its_period_is_over_and_is_at_it() {
        let (watches, _) = two();
        let (mut watcher, mut calls) = (Watcher::default(), Vec::new());
        let start = Instant::now();
        assert_eq!(watcher.due(&watches, start, finds_one(&mut calls)).len(), 2);
        let almost = start + EVERY - Duration::from_nanos(1);
        assert_eq!(watcher.due(&watches, almost, finds_one(&mut calls)), []);
        assert_eq!(calls.len(), 2, "{calls:?}");
        // The period counts from the look, not from the turn that skipped it.
        let at = start + EVERY;
        assert_eq!(watcher.due(&watches, at, finds_one(&mut calls)).len(), 2);
        assert_eq!(
            watcher.due(&watches, at + ms(99), finds_one(&mut calls)),
            []
        );
        assert_eq!(calls.len(), 4, "{calls:?}");
        let later = at + EVERY;
        assert_eq!(watcher.due(&watches, later, finds_one(&mut calls)).len(), 2);
    }

    #[test]
    fn a_watch_missing_from_a_list_is_forgotten_and_is_due_when_it_comes_back() {
        // What the watcher does with the lists it is given; the loop gives
        // a list only while following.
        let (watches, [a, _]) = two();
        let (mut watcher, mut calls) = (Watcher::default(), Vec::new());
        let start = Instant::now();
        watcher.due(&watches, start, finds_one(&mut calls));
        // Not followed for a while: nothing is watched.
        assert_eq!(watcher.due(&[], start + ms(10), finds_one(&mut calls)), []);
        // Followed again, well before a period is over since the last look.
        let looked = watcher.due(&watches, start + ms(20), finds_one(&mut calls));
        assert_eq!(looked.len(), 2);
        assert_eq!(looked[0].what, a);
        assert_eq!(calls.len(), 4, "{calls:?}");
    }

    #[test]
    fn each_watch_has_its_own_time() {
        let (watches, [a, b]) = two();
        let (mut watcher, mut calls) = (Watcher::default(), Vec::new());
        let start = Instant::now();
        watcher.due(&watches[..1], start, finds_one(&mut calls));
        // `b.md` joins 60 ms later, and is due at once while `a.md` is not.
        let looked = watcher.due(&watches, start + ms(60), finds_one(&mut calls));
        assert_eq!(
            looked.iter().map(|l| l.what.clone()).collect::<Vec<_>>(),
            [b]
        );
        let looked = watcher.due(&watches, start + ms(100), finds_one(&mut calls));
        assert_eq!(
            looked.iter().map(|l| l.what.clone()).collect::<Vec<_>>(),
            [a]
        );
    }

    #[test]
    fn a_look_that_fails_is_a_file_that_is_gone() {
        let (watches, [a, _]) = two();
        let mut watcher = Watcher::default();
        let gone = |_: &Path| Err("No such file or directory".to_owned());
        let looked = watcher.due(&watches[..1], Instant::now(), gone);
        let change = Change::Gone("No such file or directory".to_owned());
        assert_eq!(looked, [Looked { what: a, change }]);
    }
}
