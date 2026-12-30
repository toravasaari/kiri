//! Starting kiri's worker: kiri itself, `kiri --worker` with the protocol
//! and the limits as arguments.
//!
//! The worker runs in a process group of its own, its three pipes supervised
//! as a living program of `src/child.rs`.

use std::io;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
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

/// Starts this kiri's own program as a worker with `limits`.
///
/// On Linux the program is `/proc/self/exe`, which is the pager's own
/// program even after its file was replaced by an upgrade, so the worker
/// is the same version as the pager. Elsewhere it is the file the program
/// was started from, which an upgrade replaces: the new program starts,
/// and refuses a protocol it does not use.
pub(crate) fn kiri(limits: Limits) -> Spawn {
    Arc::new(move || living(command(&own_program()?, limits)))
}

/// The path a worker of this program is started from: `/proc/self/exe`
/// on Linux, `current_exe()` elsewhere. See [`kiri`].
fn own_program() -> io::Result<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        Ok(PathBuf::from("/proc/self/exe"))
    }
    #[cfg(not(target_os = "linux"))]
    {
        std::env::current_exe()
    }
}

/// The command that starts `program` as a worker with `limits`. Its
/// `argv[0]` is `kiri`, so that `ps` shows `kiri --worker ...` whatever
/// the program's path is; a worker does not read its own `argv[0]`.
fn command(program: &Path, limits: Limits) -> Command {
    let mut command = Command::new(program);
    command.arg0("kiri").arg("--worker").args([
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

    /// Removes the hard link of the test's program on drop, so that a
    /// failed run leaves no file behind.
    #[cfg(target_os = "linux")]
    struct Linked(std::path::PathBuf);

    #[cfg(target_os = "linux")]
    impl Drop for Linked {
        fn drop(&mut self) {
            // Not there when the inner test has removed it, as it does
            // when it passes.
            let _ = std::fs::remove_file(&self.0);
        }
    }

    /// The program is replaced under a running pager, as `install.sh`
    /// does, and a worker still starts: the test's program is hard-linked
    /// under another name, and the inner test, run in a process of its
    /// own from that name, removes the name and starts a worker.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_worker_starts_after_its_program_is_replaced() {
        let program = std::env::current_exe().unwrap();
        let linked = std::path::PathBuf::from(format!(
            "{}.{}.linked",
            program.display(),
            std::process::id()
        ));
        let _guard = Linked(linked.clone());
        std::fs::hard_link(&program, &linked).unwrap_or_else(|e| {
            panic!(
                "cannot hard-link {} to {}: {e}",
                program.display(),
                linked.display()
            )
        });
        // `module_path!()` starts with the crate's name, which libtest's
        // names do not have.
        let module = module_path!().split_once("::").unwrap().1;
        let inner = "a_worker_starts_after_its_program_is_replaced_alone__child";
        crate::testing::passes_alone(&linked, &format!("{module}::{inner}"));
    }

    /// Run on its own by [`a_worker_starts_after_its_program_is_replaced`],
    /// from a hard link of the test's program: the link is removed while
    /// the program runs, and kiri must still start a worker.
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "run in a process of its own"]
    fn a_worker_starts_after_its_program_is_replaced_alone__child() {
        let own = std::env::current_exe().unwrap();
        std::fs::remove_file(&own).unwrap();
        let worker = kiri(Limits { cpu: 1, heap: 1 })().unwrap();
        drop(worker);
    }
}
