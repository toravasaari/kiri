//! Starting kiri's worker: kiri itself, `kiri --worker` with the protocol
//! and the limits as arguments.
//!
//! The worker runs in a process group of its own, its three pipes supervised
//! as a living program of `src/child.rs`.

use std::io;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;

use super::limits::Limits;
use super::protocol::PROTOCOL;
use crate::child::Living;

/// How a handle starts a worker: kiri's own ([`kiri`]), or a test's fake.
pub(crate) type Spawn = Arc<dyn Fn() -> io::Result<Living> + Send + Sync>;

/// The most bytes of a worker's output kept before an answer is whole:
/// more than any page the pager asks for, whose own size is checked from
/// its header as soon as that is in.
const MOST: usize = usize::MAX >> 1;

/// Starts this kiri's own program as a worker with `limits`. The program
/// is found when the worker starts, so a kiri upgraded meanwhile starts
/// the new one, which refuses a protocol it does not use.
pub(crate) fn kiri(limits: Limits) -> Spawn {
    Arc::new(move || living(command(&std::env::current_exe()?, limits)))
}

/// The command that starts `program` as a worker with `limits`.
fn command(program: &Path, limits: Limits) -> Command {
    let mut command = Command::new(program);
    command.arg("--worker").args([
        PROTOCOL.to_string(),
        limits.cpu.to_string(),
        limits.heap.to_string(),
    ]);
    command
}

/// `command` started with its three pipes, in a process group of its own,
/// so that Ctrl-C in the terminal does not reach it and killing it kills
/// what it started.
pub(crate) fn living(mut command: Command) -> io::Result<Living> {
    let child = (command.stdin(Stdio::piped()))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()?;
    Living::new(child, MOST)
}

/// Starts `sh -c script` as a fake worker.
#[cfg(test)]
pub(crate) fn script(script: &str) -> Spawn {
    let script = script.to_owned();
    Arc::new(move || {
        let mut command = Command::new("sh");
        command.args(["-c", &script]);
        living(command)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_worker_is_started_with_the_protocol_and_its_limits() {
        let limits = Limits {
            cpu: 3,
            heap: 1 << 20,
        };
        let command = command(Path::new("/k/kiri"), limits);
        assert_eq!(command.get_program(), "/k/kiri");
        let arguments: Vec<_> = command.get_args().collect();
        let protocol = PROTOCOL.to_string();
        assert_eq!(arguments, ["--worker", &protocol, "3", "1048576"]);
    }

    #[test]
    fn kiri_starts_its_own_program() {
        // In a test, that is the test's program, which does not know
        // `--worker`: it is enough that it starts and is killed.
        let spawn = kiri(Limits { cpu: 1, heap: 1 });
        let worker = spawn().unwrap();
        drop(worker);
    }
}
