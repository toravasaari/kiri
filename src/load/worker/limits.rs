//! The limits kiri's worker sets on itself: no core file, a CPU time limit
//! armed again before each request, and the heap limit of `src/heap.rs`.
//!
//! A worker that passes its CPU time limit is ended by the kernel with
//! SIGXCPU, and one whose heap would pass its limit aborts with SIGABRT, so
//! that the pager can tell from how it ended which limit it met. The values
//! are arguments, so that a test can use one second and a small heap.

use std::io;
use std::time::Duration;

use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};

/// The CPU seconds a request may take, unless the pager says otherwise.
pub const CPU: u64 = 10;

/// The heap limit in bytes, unless the pager says otherwise: 2048 MB of
/// 1 000 000 bytes, the setting `max_worker_heap`'s default.
pub const HEAP: usize = 2048 * 1_000_000;

/// The limits of a worker.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    /// The CPU seconds a request may take.
    pub cpu: u64,
    /// The heap limit in bytes.
    pub heap: usize,
}

/// Turns core files off for this process for good, its hard limit too, so
/// that a hostile file that ends the worker leaves no copy of its memory.
pub fn no_core() -> io::Result<()> {
    let most = Some(core_limit(getrlimit(Resource::Core).maximum));
    let none = Rlimit {
        current: most,
        maximum: most,
    };
    Ok(setrlimit(Resource::Core, none)?)
}

/// The core file limit in bytes that makes no core dump, at most `hard`,
/// since a process that is not privileged cannot raise its hard limit.
///
/// On Linux it is one byte: a system may pipe core dumps to a program, such
/// as systemd-coredump, and a crashed process then ends only when the
/// program has read its memory. A limit of 0 still starts the program; with
/// one byte the kernel makes no dump, to a program or to a file.
fn core_limit(hard: Option<u64>) -> u64 {
    let most = if cfg!(target_os = "linux") { 1 } else { 0 };
    hard.map_or(most, |hard| hard.min(most))
}

/// Arms the CPU time limit of this process for a request of `budget`
/// seconds: the soft limit is set to the time used so far and the budget
/// ([`soft_cpu`]); the hard limit is left as found, since a process that is
/// not privileged can lower it but never raise it again.
pub fn arm_cpu(budget: u64) -> io::Result<()> {
    use rustix::time::{ClockId, clock_gettime};

    let used = clock_gettime(ClockId::ProcessCPUTime);
    let seconds = u64::try_from(used.tv_sec).unwrap_or(0);
    let used = Duration::new(seconds, u32::try_from(used.tv_nsec).unwrap_or(0));
    let hard = getrlimit(Resource::Cpu).maximum;
    let soft = Rlimit {
        current: Some(soft_cpu(used, budget, hard)),
        maximum: hard,
    };
    Ok(setrlimit(Resource::Cpu, soft)?)
}

/// The soft CPU time limit in seconds for a request of `budget` seconds,
/// in a process that has used `used`: what it used, rounded up to a whole
/// second, and the budget, at most `hard`.
pub fn soft_cpu(used: Duration, budget: u64, hard: Option<u64>) -> u64 {
    let used = used
        .as_secs()
        .saturating_add(u64::from(used.subsec_nanos() > 0));
    let soft = used.saturating_add(budget);
    hard.map_or(soft, |hard| soft.min(hard))
}

#[cfg(test)]
mod tests;
