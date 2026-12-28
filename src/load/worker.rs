//! kiri's worker: kiri started again as a child, `kiri --worker`, to do
//! work on a file that cannot be bounded before it is done.
//!
//! What the work does to the worker's process cannot harm the pager.
//!
//! The worker reads one request at a time on its standard input and writes
//! one answer to each on its standard output (`protocol.rs`, `serve.rs`),
//! within limits it sets on itself (`limits.rs`). Its arguments are the
//! protocol it is to use, which it checks first, and then the limits.
//! `spawn.rs` tells how it is started, and docs/pdf.md why there is one.

use std::io;
use std::process::ExitCode;
use std::thread::JoinHandle;
#[cfg(not(feature = "pdf"))]
use std::{ops::Range, time::Duration};

use limits::Limits;
use protocol::{Answer, PROTOCOL, write_answer};
use serve::serve;

#[cfg(not(feature = "pdf"))]
use crate::typeset::images::{bookmarks::Bookmarks, page_text::PageText};

pub mod client;
pub(crate) mod failure;
pub(crate) mod handle;
pub mod limits;
#[cfg(feature = "pdf")]
mod pdf;
pub(crate) mod pool;
pub mod protocol;
mod running;
pub mod serve;
pub(crate) mod share;
pub(crate) mod spawn;
pub(crate) mod workers;

/// The stack of the thread the worker works on: drawing a page may recurse
/// once for each level of nesting in the file.
const STACK: usize = 64 << 20;

/// Runs this process as kiri's worker with `arguments`, those of
/// `--worker`, until its standard input ends or a request breaks the
/// protocol.
pub fn main(arguments: &[String]) -> ExitCode {
    code(run(arguments))
}

/// The exit code of a worker that `ended` so, having told why.
fn code(ended: Result<(), Ended>) -> ExitCode {
    match ended {
        Ok(()) => ExitCode::SUCCESS,
        Err(Ended::Refused(why)) => {
            eprintln!("kiri: {}", crate::term::printable(&why));
            ExitCode::FAILURE
        }
        // As a panic on the main thread ends a process.
        Err(Ended::Panicked) => ExitCode::from(101),
    }
}

/// Why the worker ended before the end of its input.
#[derive(Debug)]
enum Ended {
    /// A request, its arguments or a limit could not be taken: why.
    Refused(String),
    /// The work panicked, which has said so on standard error.
    Panicked,
}

/// The worker's run, as [`main`] says.
fn run(arguments: &[String]) -> Result<(), Ended> {
    // Told on standard output too, as the answer to the first request.
    let refused = |why: String| {
        let _ = write_answer(&mut io::stdout(), &Answer::Error(why.clone()));
        Ended::Refused(why)
    };
    let mut limits = self::arguments(arguments).map_err(refused)?;
    limits::no_core().map_err(|error| refused(format!("core files stay on: {error}")))?;
    crate::heap::HEAP.set_limit(limits.heap);
    let work = move || {
        serve(
            &mut work(),
            &mut io::stdin().lock(),
            &mut io::stdout().lock(),
            &mut limits,
        )
    };
    let worker = spawn(work).map_err(|error| refused(format!("no thread to work on: {error}")))?;
    joined(worker)
}

/// `work` started on a thread of its own, with a stack of [`STACK`].
fn spawn(
    work: impl FnOnce() -> Result<(), String> + Send + 'static,
) -> io::Result<JoinHandle<Result<(), String>>> {
    std::thread::Builder::new()
        .name("worker".into())
        .stack_size(STACK)
        .spawn(work)
}

/// How the work on `worker` ended, once it has.
fn joined(worker: JoinHandle<Result<(), String>>) -> Result<(), Ended> {
    match worker.join() {
        Ok(ended) => ended.map_err(Ended::Refused),
        Err(_) => Err(Ended::Panicked),
    }
}

impl serve::Limit for Limits {
    fn arm(&mut self) -> Result<(), String> {
        limits::arm_cpu(self.cpu)
            .map_err(|error| format!("the CPU time cannot be limited: {error}"))
    }

    /// The heap limit is raised by the body, since the document keeps it.
    fn room(&mut self, bytes: usize) {
        crate::heap::HEAP.set_limit(self.heap.saturating_add(bytes));
    }
}

/// The limits that `arguments` ask for: `PROTOCOL [CPU [HEAP]]`, the CPU
/// seconds a request may take and the heap limit in bytes, each a default
/// when it is not given. A protocol other than this kiri's is refused
/// before anything else is read, since another protocol may take other
/// arguments.
fn arguments(arguments: &[String]) -> Result<Limits, String> {
    let (protocol, rest) = arguments.split_first().unzip();
    let protocol = protocol.map_or("", String::as_str);
    if protocol != PROTOCOL.to_string() {
        return Err(format!(
            "kiri's worker uses protocol {PROTOCOL}, not \"{}\"",
            crate::term::printable(protocol)
        ));
    }
    let rest = rest.unwrap_or_default();
    if rest.len() > 2 {
        return Err(format!(
            "{} arguments after the protocol, at most 2",
            rest.len()
        ));
    }
    let positive = |word: &String, what: &str| {
        let n = word
            .parse()
            .ok()
            .filter(|&n: &u64| n > 0 && !word.starts_with('+'));
        n.ok_or_else(|| format!("not a {what}: \"{}\"", crate::term::printable(word)))
    };
    let cpu = rest.first().map(|word| positive(word, "number of seconds"));
    let heap = rest.get(1).map(|word| positive(word, "number of bytes"));
    Ok(Limits {
        cpu: cpu.transpose()?.unwrap_or(limits::CPU),
        heap: match heap.transpose()? {
            Some(heap) => usize::try_from(heap).unwrap_or(usize::MAX),
            None => limits::HEAP,
        },
    })
}

/// The work of this kiri: it draws PDF pages when it is built with the
/// feature `pdf`, and refuses every open when it is not.
#[cfg(feature = "pdf")]
fn work() -> pdf::Drawing {
    pdf::Drawing::new(crate::load::fonts::system())
}

/// The work of this kiri: it draws PDF pages when it is built with the
/// feature `pdf`, and refuses every open when it is not.
#[cfg(not(feature = "pdf"))]
fn work() -> Unbuilt {
    Unbuilt
}

/// The work of a kiri built without PDF: it refuses to open a document.
#[cfg(not(feature = "pdf"))]
struct Unbuilt;

#[cfg(not(feature = "pdf"))]
impl serve::Work for Unbuilt {
    fn open(&mut self, _: protocol::Source) -> Result<serve::Opened, String> {
        Err("this kiri was built without PDF".into())
    }

    fn page(&mut self, _: usize, _: u32) -> Result<protocol::Drawn, String> {
        Err("no document is open".into())
    }

    fn outline(&mut self, _: usize, _: Duration) -> Result<Bookmarks, String> {
        Err("no document is open".into())
    }

    fn text(&mut self, _: Range<usize>) -> Result<Vec<Option<PageText>>, String> {
        Err("no document is open".into())
    }
}

#[cfg(test)]
mod tests;
