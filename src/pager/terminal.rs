//! What the pager needs of the terminal it shows a document on, and the
//! screen's side of it.

use std::io::{self, Write};
use std::time::{Duration, Instant};

use crate::load::editor;
use crate::session::eviction::Copies;
use crate::session::step::{Done, Work};
use crate::term::{Screen, WindowSize};
use crate::typeset::style::Line;

/// The terminal the pager shows a document on.
pub trait Terminal: Write {
    /// The size of the window now.
    fn size(&self) -> Option<WindowSize>;
    /// The bytes of the keys pressed, waiting at most `timeout` for the
    /// first; empty when none came.
    fn read(&mut self, timeout: Duration) -> io::Result<Vec<u8>>;
    /// Whether tmux told, since the last time it was asked, that the pane
    /// may have moved or lost its pictures; only a screen behind tmux with
    /// hooks set tells.
    fn moved(&mut self) -> bool {
        false
    }
    /// The time now.
    fn now(&self) -> Instant {
        Instant::now()
    }
    /// Told what a frame shows before it is written; only tests use it.
    fn drew(&mut self, _: &crate::present::scene::Scene<'_>, _: &dyn Fn(&Line) -> u8) {}
    /// Told what the store of pictures holds once a frame is drawn, and
    /// what reading mode's copies are, called only when it is wanted; only
    /// tests use it.
    fn holds(&mut self, _: &crate::images::Images, _: &dyn Fn() -> Copies) {}
    /// Gives the terminal away for `work` and takes it back: what came of
    /// it. The terminal is to hold nothing of the pager's then. After an
    /// error it is not the pager's again, which ends without drawing on it.
    fn lend(&mut self, work: &Work) -> io::Result<Done>;
}

impl<W: Write> Terminal for Screen<W> {
    fn size(&self) -> Option<WindowSize> {
        Screen::size(self)
    }

    fn read(&mut self, timeout: Duration) -> io::Result<Vec<u8>> {
        Screen::read(self, timeout)
    }

    fn moved(&mut self) -> bool {
        Screen::moved(self)
    }

    fn lend(&mut self, work: &Work) -> io::Result<Done> {
        match work {
            Work::Stop => Screen::lend(self, crate::term::stop).map(Done::Stopped),
            Work::Edit(edit) => Screen::lend(self, || {
                Done::Edited(editor::start(&edit.editor, &edit.file, edit.line))
            }),
        }
    }
}
