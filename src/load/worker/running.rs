//! A worker that lives, with the pages it opened and what it has drawn since.
//!
//! It is ended when it is dropped, and gives back its place in the pool
//! (`pool.rs`) once its process is reaped. The owner of its handle can kill its
//! process group at once, through a cell that is emptied before the process
//! is reaped, so that its id is never killed as another's.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use rustix::process::{Pid, Signal, kill_process_group};

use super::failure::How;
use super::handle::Pages;
use super::pool::Place;
use crate::base::lock::lock;
use crate::child::Living;

/// How long a worker whose output has closed is given to end by itself, so
/// that the signal that ended it can be read.
const GRACE: Duration = Duration::from_secs(1);

/// The process group of one worker, from its start until it is reaped. Each
/// worker has its own, so that the end of one does not empty that of the
/// next.
#[derive(Clone, Debug, Default)]
pub(super) struct Group(Arc<Mutex<Option<Pid>>>);

impl Group {
    /// Kills the worker and what it started, unless it has ended.
    pub(super) fn kill(&self) {
        // Under the lock, so that it is not reaped meanwhile.
        let group = lock(&self.0);
        if let Some(group) = *group {
            let _ = kill_process_group(group, Signal::KILL);
        }
    }
}

/// A worker that lives, and what it has drawn.
pub(super) struct Running {
    /// Always there until it is ended.
    living: Option<Living>,
    group: Group,
    /// What its open answered; no pages until it has.
    pub(super) pages: Pages,
    /// Whether it has drawn a page or read the text of one.
    pub(super) drew: bool,
    /// The bytes of pixels it has drawn, and what its texts count for.
    pub(super) drawn: usize,
    /// Its place, given back by the drop of this field, after the worker is
    /// ended; there until another worker is to have it.
    place: Option<Place>,
}

impl Running {
    /// `living`, started in `place`, which has opened nothing yet.
    pub(super) fn new(living: Living, place: Place) -> Running {
        let id = i32::try_from(living.id()).ok().and_then(Pid::from_raw);
        Running {
            living: Some(living),
            group: Group(Arc::new(Mutex::new(id))),
            pages: Pages {
                sizes: Vec::new(),
                file: None,
            },
            drew: false,
            drawn: 0,
            place: Some(place),
        }
    }

    /// One in `place` that has no process, for the tests of the pool.
    #[cfg(test)]
    pub(super) fn without_process(place: Place) -> Running {
        Running {
            living: None,
            group: Group::default(),
            pages: Pages {
                sizes: Vec::new(),
                file: None,
            },
            drew: false,
            drawn: 0,
            place: Some(place),
        }
    }

    /// Its process group, for the owner to kill.
    pub(super) fn group(&self) -> Group {
        self.group.clone()
    }

    pub(super) fn living(&mut self) -> &mut Living {
        self.living
            .as_mut()
            .expect("a running worker until it is ended")
    }

    /// Whether its worker has ended.
    pub(super) fn ended(&self) -> bool {
        self.living.as_ref().is_none_or(Living::ended)
    }

    /// Its living worker, which the owner can no longer kill.
    fn release(&mut self) -> Option<Living> {
        *lock(&self.group.0) = None;
        self.living.take()
    }

    /// Kills it at once.
    pub(super) fn kill(mut self) {
        drop(self.release());
    }

    /// Kills it at once, and gives its place for another worker.
    pub(super) fn into_place(mut self) -> Place {
        drop(self.release());
        (self.place.take()).expect("a worker has its place until it is ended")
    }

    /// Ends one whose output has closed: how it ended, and what it said
    /// while the request was at work.
    pub(super) fn end(mut self) -> How {
        let Some(living) = self.release() else {
            return How::Failed(std::io::Error::other("no worker"));
        };
        let (status, said) = living.end(GRACE);
        How::Ended { status, said }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        // Before the worker is reaped, so that its id is not killed after.
        drop(self.release());
    }
}
