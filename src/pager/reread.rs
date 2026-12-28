//! Reading the document again: what the pager does when a layout ends with
//! `Effect::Reload`.
//!
//! `Tools::reread` runs the session's `Reread` job through the
//! `SourceFiles`, in the loop and not in `Loads`, and brings the images up
//! to date for the new document: it plans what the new document wants,
//! gives the images that load a placeholder, and makes the `Reply` the step
//! takes in (`Msg::Reloaded`). It hands the document and the look of its
//! file back in `Closed`, for the round to put in the session.
//!
//! The files may answer `Reloaded::Pending`: the reread waits, and the pager
//! goes on with the document it has. `Waiting`, in the session's `State`
//! (`session/state.rs`), says where that stands. At each poll of the loads
//! `Origin::poll_answer` asks the files whether the answer came, and `show`
//! then has the step end the layout on hand (`Msg::Answered`, which the step
//! answers as it does any reload), whose
//! `Effect::Reload` says that it takes the answer: the second half of the
//! reread runs in the layout that is on then, after a resize may have laid the
//! old document out again. A reread asked for while one waits, its answer come
//! or not, asks the files again, and the files answer the newer only; one that
//! opens another view or quits is let go.
//!
//! The same poll takes the documents that came late for files of the stream to
//! the state (`session/arrivals.rs`), and asks the files for the rest of a
//! PDF's outline and for the texts of its pages, a slice at a time, and gives
//! the state what came (`session/outline.rs`, `session/page_texts.rs`).

use std::collections::HashMap;
use std::io;
use std::time::Instant;

use super::{Closed, Ended, Origin, Planned, Terminal, Tools, animate};
use crate::load::watch::Reloaded;
use crate::present::output::Writer;
use crate::session::loading;
use crate::session::replaced::Replaced;
use crate::session::sources::Reread;
use crate::session::state::{State, Waiting};
use crate::session::step::{Effect, Lines, Msg, Pager, Reply, step};
use crate::typeset::driver::Content;
use crate::typeset::images::{ImageKey, Placeholder};

impl Origin<'_, '_> {
    /// Asks the files whether the answer of the reread that waits came, if
    /// one waits, for the files of the stream that came late, and for the
    /// outline of a PDF and the texts of its pages: called at each poll of the loads.
    pub(super) fn poll_answer(&mut self, pager: &mut Pager) {
        let state = &mut *pager.state;
        let Some(files) = self.files.as_deref_mut() else {
            return;
        };
        if state.rereading == Waiting::Asked && files.answer_came(self.loads) {
            state.rereading = Waiting::Came;
        }
        let came = files.files_came().into_iter();
        (state.arrivals).came(came.map(|(file, document)| Replaced {
            file,
            document: document.into(),
        }));
        // The outlines are the base view's ([`State::outline_wanted`]), whose
        // files are numbered as its documents are.
        if let Some((file, read)) = files.outline_came(self.loads) {
            state.outline_came(file, read);
        }
        let layout = &*pager.layout;
        let top = layout.status.files.at(layout.view.top()).unwrap_or(0);
        if let Some((file, from)) = state.outline_wanted(layout.status.width, top) {
            files.read_outline(file, from, self.loads);
        }
        // And so are the texts of their pages, for a search.
        if let Some((file, came)) = files.texts_came(self.loads) {
            state.texts_came(file, came);
        }
        if let Some(texts) = state.read_on(layout) {
            files.read_texts(texts, self.loads);
        }
    }
}

/// Whether the answer of a reread came and is not yet taken in.
pub(super) fn answer_came(state: &State) -> bool {
    state.rereading == Waiting::Came
}

impl<T: Terminal> Tools<'_, '_, '_, T> {
    /// Runs `job`, which reads the document again and brings the images up
    /// to date for it: what came of it, and when; `None` when the files
    /// answer later. `closed` gets the document if it was read, and the
    /// look of its file; `pager` shows the document that is replaced.
    /// With `answer`, this takes in what a reread that waited was answered,
    /// instead of asking again.
    pub(super) fn reread(
        &mut self,
        pager: &mut Pager,
        (job, answer): (&Reread, bool),
        closed: &mut Closed,
    ) -> Option<(Reply, Instant)> {
        // The reread may change the pixels of the images.
        self.encoder.changed();
        let inputs = &mut *self.inputs;
        let files = (self.source.files.as_deref_mut()).expect("files to read the source from");
        let now = self.terminal.now();
        let before = inputs.images.take_placeholders();
        let shown = match pager.layout.shown.content {
            Content::Document(shown) => Some(shown),
            Content::Files(_) => None,
        };
        let (images, loads, caps) = (&mut inputs.images, &mut *self.source.loads, &inputs.caps);
        // The step kept the place as it is now, when it ended the layout
        // for the answer: the view may have moved since the reread was
        // asked for.
        let (look, reloaded_now) = match answer {
            true => files.answered(job, shown, images, loads, caps),
            false => files.reread(job, shown, images, loads, caps),
        };
        if let Reloaded::Pending = reloaded_now {
            pager.state.rereading = Waiting::Asked;
            self.put_back(before);
            return None;
        }
        pager.state.rereading = Waiting::No;
        closed.reread = Some((job.source, look));
        let replaced = inputs.images.take_replaced();
        let (document, warnings) = match reloaded_now {
            Reloaded::Document(document) => (document, Vec::new()),
            Reloaded::Warned(document, warnings) => (document, warnings),
            Reloaded::Pending => unreachable!("a reread that waits is told above"),
            Reloaded::Failed(why) => {
                self.put_back(before);
                return Some((Reply::Failed(why), now));
            }
        };
        // What the new document wants is planned before the images that
        // load get something to stand in for them.
        let planned = Planned {
            content: Content::Document(&document),
            first: job.document,
            paths: vec![Some(job.path.as_path())],
        };
        self.source
            .plan(planned, pager.state.document().view, inputs);
        let content = pager.layout.shown.content;
        let reply = super::ready::reply_for(pager.state, content, &document, warnings);
        if let (
            Content::Document(old),
            Reply::Read {
                changes: Some(changes),
                ..
            },
        ) = (content, &reply)
        {
            let left = loading::Reloaded {
                old,
                new: &document,
                changes,
                before: &before,
                replaced: &replaced,
                images: &inputs.images,
                looks: &crate::typeset::images::Looks {
                    diagram_base: crate::typeset::images::diagram_look_for(
                        &inputs.theme,
                        &inputs.caps,
                        inputs.diagram_panel,
                    ),
                    fonts: inputs.fonts.clone(),
                    ..Default::default()
                },
            };
            let (images, loads) = (&inputs.images, &*self.source.loads);
            let keys = (self.source.planned.iter().map(|job| &job.key))
                .filter(|key| images.get(key).is_none() || loads.loading(key))
                .cloned();
            for (key, placeholder) in left.placeholders(keys) {
                inputs.images.wait(key, placeholder);
            }
        }
        closed.document = Some(document);
        Some((reply, now))
    }

    /// Gives back the placeholders `before` of the images that still load, as
    /// they were before the files were asked: the document read again is the
    /// one shown still.
    fn put_back(&mut self, before: HashMap<ImageKey, Placeholder>) {
        for (key, placeholder) in before {
            if self.source.loads.loading(&key) {
                self.inputs.images.wait(key, placeholder);
            }
        }
    }
}

impl Closed {
    /// The layout as it ends when the files answer a reread later: the same
    /// lines go on being shown.
    pub(super) fn waits(mut self) -> Self {
        self.end.lines = Lines::Same;
        self
    }
}

/// When the layout of `pager` `may_end` for the answer of a reread that
/// waited, because the loads were polled and it came: the effects that end
/// the layout, which the step gives for `Msg::Answered` and whose
/// `Effect::Reload` takes the answer. A layout that ends already, with the
/// effects `stepped`, leaves the answer to the next one, which comes at once.
/// What the step asked of the animations is still done.
pub(super) fn taken(
    may_end: bool,
    stepped: &[Effect],
    pager: &mut Pager,
    (writer, source): (&mut Writer, &mut Origin),
    terminal: &mut impl Terminal,
) -> io::Result<Option<Ended>> {
    if !may_end || !answer_came(pager.state) {
        return Ok(None);
    }
    for effect in stepped {
        if let Effect::Animate(commands) = effect {
            animate::carry(commands, pager, writer, source, terminal)?;
        }
    }
    Ok(Some(Ended::Effects(step(pager, Msg::Answered))))
}
