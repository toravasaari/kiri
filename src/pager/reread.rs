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
//! goes on with the document it has. `Waiting` says where that stands. At
//! each poll of the loads `Origin::poll_answer` asks the files whether the
//! answer came, and `show` then has the step end the layout on hand
//! (`Msg::Answered`, which the step answers as it does any reload), and
//! `Tools::reread` takes `Effect::Reload` for the answer and not for a new
//! request: the second half of the reread runs in the layout that is on
//! then, after a resize may have laid the old document out again. A reread
//! asked for while one waits asks the files again, and the files answer the
//! newer only; one that opens another view or quits is let go.

use std::collections::HashMap;
use std::io;
use std::time::Instant;

use super::{Closed, Ended, Origin, Planned, Terminal, Tools, animate};
use crate::load::watch::Reloaded;
use crate::present::output::Writer;
use crate::session::loading;
use crate::session::sources::Reread;
use crate::session::step::{Effect, Msg, Pager, Reply, step};
use crate::typeset::driver::Content;
use crate::typeset::images::{ImageKey, Placeholder};

/// Where a reread that the files answer later stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Waiting {
    /// None waits.
    #[default]
    No,
    /// The files were asked, and have not answered.
    Asked,
    /// The answer came, and the next layout that ends takes it in.
    Came,
}

impl Origin<'_, '_> {
    /// Asks the files whether the answer of the reread that waits came, if
    /// one waits: called at each poll of the loads.
    pub(super) fn poll_answer(&mut self) {
        if self.rereading != Waiting::Asked {
            return;
        }
        if let Some(files) = self.files.as_deref_mut()
            && files.answer_came(self.loads)
        {
            self.rereading = Waiting::Came;
        }
    }

    /// Whether the answer of a reread came and is not yet taken in.
    pub(super) fn answer_came(&self) -> bool {
        self.rereading == Waiting::Came
    }
}

impl<T: Terminal> Tools<'_, '_, '_, T> {
    /// Runs `job`, which reads the document again and brings the images up
    /// to date for it: what came of it, and when; `None` when the files
    /// answer later. `closed` gets the document if it was read, and the
    /// look of its file; `pager` shows the document that is replaced.
    /// When the answer of a reread that waited has come, this takes it in
    /// instead of asking again.
    pub(super) fn reread(
        &mut self,
        pager: &mut Pager,
        job: &Reread,
        closed: &mut Closed,
    ) -> Option<(Reply, Instant)> {
        // The reread may change the pixels of the images.
        self.encoder.changed();
        // The step kept the place as it is now, when it ended the layout
        // for the answer: the view may have moved since the reread was
        // asked for.
        let came = self.source.rereading == Waiting::Came;
        let inputs = &mut *self.inputs;
        let files = (self.source.files.as_deref_mut()).expect("files to read the source from");
        let now = self.terminal.now();
        let before = inputs.images.take_placeholders();
        let shown = match pager.layout.shown.content {
            Content::Document(shown) => Some(shown),
            Content::Files(_) => None,
        };
        let (images, loads, caps) = (&mut inputs.images, &mut *self.source.loads, &inputs.caps);
        let (look, reloaded_now) = match came {
            true => files.answered(job, shown, images, loads, caps),
            false => files.reread(job, shown, images, loads, caps),
        };
        if let Reloaded::Pending = reloaded_now {
            self.source.rereading = Waiting::Asked;
            self.put_back(before);
            return None;
        }
        self.source.rereading = Waiting::No;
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
        self.end.reuse = true;
        self
    }
}

/// When the layout of `pager` `may_end` for the answer of a reread that
/// waited, because the loads were polled and it came: the effects that end
/// the layout, which the step gives for `Msg::Answered` and which hold
/// `Effect::Reload`, which `Tools::reread` then takes for the answer. A
/// layout that ends already, with the effects `stepped`, leaves the answer
/// to the next one, which comes at once. What the step asked of the
/// animations is still done.
pub(super) fn taken(
    may_end: bool,
    stepped: &[Effect],
    pager: &mut Pager,
    (writer, source): (&mut Writer, &mut Origin),
    terminal: &mut impl Terminal,
) -> io::Result<Option<Ended>> {
    if !may_end || !source.answer_came() {
        return Ok(None);
    }
    for effect in stepped {
        if let Effect::Animate(commands) = effect {
            animate::carry(commands, pager, writer, source, terminal)?;
        }
    }
    Ok(Some(Ended::Effects(step(pager, Msg::Answered))))
}
