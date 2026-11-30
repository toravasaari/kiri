//! The simulated files that the pager's sources read, with their stat and their reloads.

use super::ran::parse;
use super::world::World;
use crate::images::{Images, Loads};
use crate::load::watch::{Reloaded, SourceFiles};
use crate::session::look::Look;
use crate::session::sources::Reread;
use crate::typeset::caps::Capabilities;
use crate::typeset::input::Input;
use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;

/// The files behind the pager's sources: the simulated disk.
pub(super) struct SimFiles {
    pub(super) world: Rc<World>,
    /// How many times the pager asked for the file again, which the
    /// planner reads too.
    pub(super) asked: Rc<Cell<usize>>,
}

impl SourceFiles for SimFiles {
    fn look(&mut self, path: &Path) -> Result<Look, String> {
        self.world.disk.borrow().look(&path.to_string_lossy())
    }

    fn reread(
        &mut self,
        job: &Reread,
        _: Option<&crate::typeset::model::Document>,
        _images: &mut Images,
        _loads: &mut Loads,
        _caps: &Capabilities,
    ) -> (Option<Look>, Reloaded) {
        self.asked.set(self.asked.get() + 1);
        self.read(&job.path)
    }

    fn open(
        &mut self,
        path: &Path,
        _input: Input,
        _document: usize,
        _images: &mut Images,
        _loads: &mut Loads,
        _caps: &Capabilities,
    ) -> (Option<Look>, Reloaded) {
        self.read(path)
    }
}

impl SimFiles {
    /// The file at `path` on the simulated disk, and how it looked
    /// before it was read, so that a change meanwhile counts.
    pub(super) fn read(&self, path: &Path) -> (Option<Look>, Reloaded) {
        let path = path.to_string_lossy();
        let read = self.world.disk.borrow().look(&path).ok();
        let text = match self.world.disk.borrow().read(&path) {
            Ok(text) => text,
            Err(why) => return (read, Reloaded::Failed(why)),
        };
        (read, Reloaded::Document(parse(&text)))
    }
}
