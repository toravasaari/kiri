//! The simulated terminal, its pause for loads and the close over a screen.
//!
//! The terminal answers each query that the pager writes, for the cursor's
//! position, for an image or for the size of its cells, as a terminal does
//! once it has handled what came before: after the delay the script gives
//! ([`Sim::answers_after`](super::Sim::answers_after)),
//! at once by default, or never ([`Sim::never_answers`](super::Sim::never_answers)).
//! One answer for the cursor's position can be lost ([`Sim::loses_answer`](super::Sim::loses_answer)) or
//! come cut in two ([`Sim::cuts_answer`](super::Sim::cuts_answer)).

use super::platform::{Raise, SimPlatform};
use super::world::{Act, Disk, Mangle, Stored, Stream, World};
use crate::frontend::pager::close;
use crate::frontend::{Pause, Screen};
use crate::images::Loads;
use crate::pager::Terminal;
use crate::present::answers::CURSOR_POSITION;
use crate::present::kitty::query::CELL_SIZE;
use crate::present::scene::Scene;
use crate::present::seen::Seen;
use crate::session::step::{Done, Work};
use crate::term::WindowSize;
use crate::typeset::caps::Capabilities;
use crate::typeset::style::Line;
use std::io::{self, Write};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// The terminal: the keys and edits of the script at their times, on the
/// virtual clock, and what the pager writes kept.
pub(super) struct SimTerminal {
    pub(super) world: Rc<World>,
    pub(super) script: std::collections::VecDeque<(Duration, Act)>,
    /// The signals the pager's screen catches for real, where a script
    /// raises one: a read fails once one came, as the real screen's does.
    pub(super) signals: Option<crate::term::Interrupt>,
    /// See [`Sim::closing`](super::Sim::closing).
    pub(super) closing: Option<Closing>,
}

/// What a test looks at as the pager's screen closes: as it starts to, and
/// once what is done on the way is over.
pub(super) type Closing = (Box<dyn FnOnce()>, Box<dyn FnOnce()>);

impl SimTerminal {
    pub(super) fn new(world: Rc<World>, script: Vec<(Duration, Act)>) -> Self {
        SimTerminal {
            world,
            script: script.into(),
            signals: None,
            closing: None,
        }
    }

    /// Does what the script says is due at `at`, and gives the keys it
    /// types.
    pub(super) fn happen(&mut self, act: Act) -> Vec<u8> {
        let elapsed = self.world.elapsed.get();
        let mut disk = self.world.disk.borrow_mut();
        match act {
            Act::Keys(keys) => return keys,
            Act::Write(path, text) => {
                let stored = Stored {
                    bytes: text.into_bytes(),
                    written: elapsed,
                };
                disk.files.insert(path, stored);
            }
            Act::WriteKeepingTime(path, text) => {
                let stored = disk
                    .files
                    .get_mut(&path)
                    .unwrap_or_else(|| panic!("the script rewrites {path}, which is not there"));
                stored.bytes = text.into_bytes();
            }
            Act::Remove(path) => {
                let removed = disk.files.remove(&path);
                assert!(
                    removed.is_some(),
                    "the script removes {path}, which is not there"
                );
            }
            Act::Rename(from, to) => {
                let mut file = (disk.files.remove(&from))
                    .unwrap_or_else(|| panic!("the script moves {from}, which is not there"));
                file.written = elapsed;
                // What is moved stays what it is: a file, or a pipe.
                match disk.devices.remove(&from) {
                    true => disk.devices.insert(to.clone()),
                    false => disk.devices.remove(&to),
                };
                disk.files.insert(to, file);
            }
            Act::Resize(columns, rows) => {
                let size = self.world.size.get();
                self.world.size.set(WindowSize {
                    columns,
                    rows,
                    ..size
                });
            }
        }
        Vec::new()
    }
}

impl SimTerminal {
    /// Lets the clock run for `timeout` or until keys come, as the script
    /// and the arrivals say, and gives the keys typed; `None` once nothing
    /// more happens, with the clock where it stopped.
    pub(super) fn pass(&mut self, timeout: Duration) -> Option<Vec<u8>> {
        let end = self.world.elapsed.get() + timeout;
        loop {
            let next_act = self.script.front().map(|(at, _)| *at);
            let next_image = (self.world.coming.borrow().iter())
                .map(|coming| coming.at)
                .min();
            let next_answer = self.world.answers.borrow().front().map(|(at, _)| *at);
            let at = [next_act, next_image, next_answer]
                .into_iter()
                .flatten()
                .min()?;
            if at > end {
                self.world.elapsed.set(end);
                return Some(Vec::new());
            }
            // What is due arrives, the images first, and then the answers,
            // which the terminal sent before the keys typed at the time.
            self.world.arrive(at);
            let mut keys = Vec::new();
            let mut answers = self.world.answers.borrow_mut();
            while answers.front().is_some_and(|(when, _)| *when <= at) {
                let (_, bytes) = answers.pop_front().expect("an answer that is due");
                keys.extend(bytes);
            }
            drop(answers);
            while self.script.front().is_some_and(|(when, _)| *when <= at) {
                let (_, act) = self.script.pop_front().expect("a step that is due");
                keys.extend(self.happen(act));
            }
            if !keys.is_empty() {
                return Some(keys);
            }
        }
    }
}

/// What the terminal answers to a query for the cursor's position: the
/// cursor on row 1, where the report is the same sequence as F3 with a
/// modifier.
const ANSWER: &[u8] = b"\x1b[1;1R";

/// A query the pager writes to the terminal.
#[derive(Debug, PartialEq, Eq)]
enum Query {
    Cursor,
    Cell,
    /// Whether the terminal holds an image: the keys that name it, which
    /// the answer repeats.
    Image(String),
}

/// The first query in `text` and where it ends, if there is a whole one.
fn query_in(text: &[u8]) -> Option<(Query, usize)> {
    let find = |of: &[u8], from: usize| {
        let at = text[from..].windows(of.len()).position(|w| w == of);
        at.map(|at| from + at)
    };
    let whole = |query: &str| find(query.as_bytes(), 0).map(|at| at + query.len());
    let image = || {
        const CHECK: &[u8] = b"\x1b_Ga=p,U=1,";
        let start = find(CHECK, 0)? + CHECK.len();
        let end = find(b"\x1b\\", start)?;
        let keys = std::str::from_utf8(&text[start..end]).ok()?;
        // The image and the placement; the cells it covers are not answered.
        let named = keys.split(',').take(2).collect::<Vec<_>>().join(",");
        Some((Query::Image(named), end))
    };
    let cursor = whole(CURSOR_POSITION).map(|end| (Query::Cursor, end));
    let cell = whole(CELL_SIZE).map(|end| (Query::Cell, end));
    ([cursor, cell, image()].into_iter().flatten()).min_by_key(|(_, end)| *end)
}

/// The most bytes of a query, those of one for an image with room to spare.
const LONGEST: usize = 128;

impl SimTerminal {
    /// Has `query` answered as the script says: after its delay, or never,
    /// and the one for the cursor's position that it mangles lost or cut in
    /// two.
    fn answer(&self, query: &Query) {
        let mangle = match query {
            Query::Cursor => {
                let index = self.world.asked.get();
                self.world.asked.set(index + 1);
                (self.world.mangled.get()).filter(|(which, _)| *which == index)
            }
            _ => None,
        };
        let bytes = match query {
            Query::Cursor => Some(ANSWER.to_vec()),
            Query::Cell => (self.world.cell.get())
                .map(|(width, height)| format!("\x1b[6;{height};{width}t").into_bytes()),
            Query::Image(named) => Some(format!("\x1b_G{named};OK\x1b\\").into_bytes()),
        };
        let unanswered = || (self.world.unanswered).set(self.world.unanswered.get() + 1);
        let (Some(delay), Some(mut bytes)) = (self.world.answering.get(), bytes) else {
            return unanswered();
        };
        let at = self.world.elapsed.get() + delay;
        let mut answers = self.world.answers.borrow_mut();
        match mangle.map(|(_, mangle)| mangle) {
            None => answers.push_back((at, bytes)),
            Some(Mangle::Lost) => unanswered(),
            // The pager never reads it as an answer: it is lost to it too.
            Some(Mangle::Cut(gap)) => {
                unanswered();
                let tail = bytes.split_off(bytes.len() - 1);
                answers.push_back((at, bytes));
                answers.push_back((at + gap, tail));
            }
        }
    }
}

impl Write for SimTerminal {
    /// Keeps `buf`, and has each query that it ends answered; one may be
    /// written in several pieces.
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let start = self.world.log.written(Stream::Out);
        (self.world.written_at.borrow_mut()).push((start, self.world.elapsed.get()));
        self.world.log.write(Stream::Out, buf);
        let mut unheard = self.world.unheard.take();
        unheard.extend_from_slice(buf);
        let mut rest = &unheard[..];
        while let Some((query, end)) = query_in(rest) {
            self.answer(&query);
            rest = &rest[end..];
        }
        let kept = rest[rest.len().saturating_sub(LONGEST)..].to_vec();
        self.world.unheard.replace(kept);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Terminal for SimTerminal {
    fn size(&self) -> Option<WindowSize> {
        Some(self.world.size.get())
    }

    /// Lets the clock run for `timeout` or until keys come, with the
    /// script's edits and the images' arrivals happening as it passes
    /// their times. Out of script, the reader quits.
    fn read(&mut self, timeout: Duration) -> io::Result<Vec<u8>> {
        if (self.signals.as_ref()).is_some_and(|signals| signals.signal().is_some()) {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "ended by a signal",
            ));
        }
        self.world.waits.borrow_mut().push(timeout);
        // Nothing more will happen: the reader quits. A wait for an answer
        // that never comes takes its time meanwhile.
        Ok(self.pass(timeout).unwrap_or_else(|| {
            if self.world.unanswered.get() > 0 {
                (self.world.elapsed).set(self.world.elapsed.get() + timeout);
            }
            b"\x03".to_vec()
        }))
    }

    fn now(&self) -> Instant {
        self.world.start + self.world.elapsed.get()
    }

    /// Starts no editor and stops nothing: the work comes back done at once.
    fn lend(&mut self, work: &Work) -> io::Result<Done> {
        Ok(match work {
            Work::Stop => Done::Stopped(true),
            Work::Edit(_) => Done::Edited(0),
        })
    }

    fn drew(&mut self, scene: &Scene<'_>, rows: &dyn Fn(&Line) -> u8) {
        self.world.seen.borrow_mut().push(Seen::of(scene, rows));
    }
}

/// When [`close_over_screen`] started and returned, on the real clock.
pub(crate) struct Closed {
    pub(crate) started: Instant,
    pub(crate) returned: Instant,
}

/// Ends a pager with [`close`] over a simulated screen that nothing is
/// shown on, with `loads` for its loads, and runs `leaving` as the screen
/// is left.
pub(crate) fn close_over_screen(loads: &mut Loads, leaving: impl FnOnce() + 'static) -> Closed {
    let world = Rc::new(World::new(Disk::default(), 40, 5));
    let platform = SimPlatform::new(&world, Capabilities::ansi(40), None);
    let mut screen = Box::new(SimTerminal::new(Rc::clone(&world), Vec::new()));
    screen.closing = Some((Box::new(leaving), Box::new(|| {})));
    let started = Instant::now();
    close(&platform, screen, loads, &Default::default());
    let returned = Instant::now();
    assert!(world.left.get().is_some(), "close left the screen");
    Closed { started, returned }
}

impl Screen for SimTerminal {
    fn close_then(mut self: Box<Self>, after: Box<dyn FnOnce() + '_>) {
        let (starts, over) = self.closing.take().unzip();
        if let Some(starts) = starts {
            starts();
        }
        self.world.left.set(Some(Instant::now()));
        (self.world.answers_left).set(self.world.answers_owed());
        let told = self.world.log.written(Stream::Err);
        self.world.told_before_leaving.set(Some(told));
        after();
        if let Some(over) = over {
            over();
        }
    }
}

/// What kiri's waits for loads wait with in the simulated frontend: the
/// virtual clock moves to the next arrival, or by the time asked, and with
/// keys the script's keys are read from the one terminal, which the pager
/// takes later.
pub(super) struct SimPause<'a> {
    pub(super) platform: &'a SimPlatform,
    pub(super) keys: bool,
}

impl Drop for SimPause<'_> {
    fn drop(&mut self) {
        if !self.keys {
            self.platform.raise(Raise::Waited);
        }
    }
}

impl Pause for SimPause<'_> {
    fn until(&mut self, loads: &mut Loads, most: Duration) -> bool {
        let world = &self.platform.world;
        let mut terminal = self.platform.terminal.borrow_mut();
        let terminal = terminal.as_mut().filter(|_| self.keys);
        let comes = !world.coming.borrow().is_empty();
        let types = terminal
            .as_ref()
            .is_some_and(|terminal| !terminal.script.is_empty());
        assert!(
            comes || types,
            "the wait for {:?} would never end: the script brings no load and types no key",
            loads.keys().collect::<Vec<_>>()
        );
        let Some(terminal) = terminal else {
            world.pass(most);
            return false;
        };
        // Arrivals and keys alike pass the time on the one clock.
        match terminal.pass(most) {
            Some(typed) => {
                let skips = crate::term::skips(&typed);
                if skips {
                    self.platform.raise(Raise::Skip);
                }
                skips
            }
            None => {
                world.pass(most);
                false
            }
        }
    }

    /// The virtual clock has no time to wait for a line to show: it shows
    /// at once, unless the script says when it is due.
    fn delay(&self) -> Duration {
        self.platform.progress_after.unwrap_or(Duration::ZERO)
    }
}
