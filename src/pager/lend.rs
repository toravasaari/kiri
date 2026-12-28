//! Giving the terminal away and taking it back: what the pager does when a
//! layout ends with `Effect::Lend`.
//!
//! What the terminal still owes is read first, so that no answer of it reaches
//! the editor or the shell, and what kiri drew on it is deleted as at the end.
//! Once `Terminal::lend` has done the work and taken the terminal back, the
//! presenter forgets the screen and the encoder its images, and the step says
//! what the next layout needs (`Msg::Returned`).

use std::io;

use super::{Terminal, Tools, animate};
use crate::present::output::{Page, Writer};
use crate::session::step::{Effect, Msg, Pager, Work, step};

impl<T: Terminal> Tools<'_, '_, '_, T> {
    /// Gives the terminal away for `work`, takes it back, and gives the
    /// effects that follow. An error means that the terminal is not the
    /// pager's again: nothing more is to be drawn.
    pub(super) fn lend(&mut self, pager: &mut Pager, work: &Work) -> io::Result<Vec<Effect>> {
        animate::read_owed(pager, &mut self.encoder, self.terminal);
        self.presenter.close(&mut self.encoder, self.terminal)?;
        self.encoder.close(self.terminal)?;
        self.terminal.flush()?;
        let done = self.terminal.lend(work)?;
        let inputs = &*self.inputs;
        let (page, encoder) = (Page::of(&inputs.theme), &mut self.encoder);
        let mut writer = Writer::new(&inputs.images, &inputs.caps, page, encoder);
        self.presenter.lost(&mut writer);
        // Half a key from before, and a frame whose answer `read_owed` took.
        pager.state.decoder.discard_cut();
        pager.state.document_mut().animation.answered();
        Ok(step(pager, Msg::Returned(done, self.terminal.now())))
    }
}
