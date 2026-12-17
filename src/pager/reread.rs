//! Reading the document again: what the pager does when a layout ends with
//! `Effect::Reload`.
//!
//! `Tools::reread` runs the session's `Reread` job through the
//! `SourceFiles`, in the loop and not in `Loads`, and brings the images up
//! to date for the new document: it plans what the new document wants,
//! gives the images that load a placeholder, and makes the `Reply` the step
//! takes in (`Msg::Reloaded`). It hands the document and the look of its
//! file back in `Closed`, for the round to put in the session.

use std::time::Instant;

use super::{Closed, Planned, Tools};
use crate::load::watch::Reloaded;
use crate::session::loading;
use crate::session::sources::Reread;
use crate::session::step::{Pager, Reply};
use crate::typeset::driver::Content;

impl<T: super::Terminal> Tools<'_, '_, '_, T> {
    /// Runs `job`, which reads the document again and brings the images up
    /// to date for it: what came of it, and when. `closed` gets the
    /// document if it was read, and the look of its file; `pager` shows
    /// the document that is replaced.
    pub(super) fn reread(
        &mut self,
        pager: &Pager,
        job: &Reread,
        closed: &mut Closed,
    ) -> (Reply, Instant) {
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
        let (look, reloaded_now) = files.reread(
            job,
            shown,
            &mut inputs.images,
            self.source.loads,
            &inputs.caps,
        );
        closed.reread = Some((job.source, look));
        let replaced = inputs.images.take_replaced();
        let (document, warnings) = match reloaded_now {
            Reloaded::Document(document) => (document, Vec::new()),
            Reloaded::Warned(document, warnings) => (document, warnings),
            Reloaded::Failed(why) => {
                for (key, placeholder) in before {
                    if self.source.loads.loading(&key) {
                        inputs.images.wait(key, placeholder);
                    }
                }
                return (Reply::Failed(why), now);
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
        (reply, now)
    }
}
