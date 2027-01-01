//! Programs kiri starts and watches: waiting for one, stopping it, what it
//! prints, and the directories it works in.
//!
//! Several parts of kiri use it, each for its own kind of program. Nothing
//! here knows what a program is for.

use std::fs::{self, File};
use std::io::{self, Read};
use std::os::fd::{AsFd, BorrowedFd};
use std::path::{Path, PathBuf};
use std::process::{self, ChildStderr, ChildStdout, ExitStatus};
use std::sync::Once;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// What a supervisor of programs keeps between them: how many directories
/// it has made, to name the next one, and whether the directories that an
/// earlier kiri left are removed yet.
#[derive(Debug, Default)]
pub struct Work {
    made: AtomicUsize,
    swept: Once,
}

impl Work {
    pub fn new() -> Self {
        Work::default()
    }

    /// The name for the next directory: `prefix`, the id of this process
    /// and a number. [`remove_stale`] reads the process back with
    /// [`owner`], when `prefix` is empty.
    pub fn name(&self, prefix: &str) -> String {
        let n = self.made.fetch_add(1, Ordering::Relaxed);
        format!("{prefix}{}-{n}", process::id())
    }

    /// The first time, removes from `work` what a kiri that has ended left
    /// there; see [`remove_stale`].
    pub fn sweep(&self, work: &Path) {
        self.swept.call_once(|| remove_stale(work, &host_name()));
    }
}

/// The file in each directory a program works in that names the machine it
/// was made on.
pub const HOST_FILE: &str = "host";

/// What the name of a directory a program works in ends in until the file
/// that names the machine is in it.
pub const MAKING: &str = ".new";

/// This machine's name, as `uname -n` gives it.
pub fn host_name() -> String {
    (rustix::system::uname().nodename().to_string_lossy()).into_owned()
}

/// A directory that is removed with everything in it when dropped.
pub struct TempDir(pub PathBuf);

impl TempDir {
    /// This directory under the path `to`, unless it cannot be renamed;
    /// then it is removed.
    pub fn renamed(mut self, to: PathBuf) -> io::Result<TempDir> {
        fs::rename(&self.0, &to)?;
        self.0 = to;
        Ok(self)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The process whose directory `name` is, as [`Work::name`] names it
/// without a prefix, also while it is being made (the name then ends in
/// [`MAKING`]); `None` for any other name.
pub fn owner(name: &str) -> Option<rustix::process::Pid> {
    let name = name.strip_suffix(MAKING).unwrap_or(name);
    let (pid, n) = name.split_once('-')?;
    let (id, number) = (pid.parse::<i32>().ok()?, n.parse::<usize>().ok()?);
    // Only the names kiri gives, without signs or leading zeros.
    if format!("{id}-{number}") != name {
        return None;
    }
    rustix::process::Pid::from_raw(id)
}

/// Removes the directories in `work` that a kiri on this machine, named
/// `host`, left there when it ended, such as one killed while a program
/// ran: those named, as [`Work::name`] names them, by the id of a process that
/// no longer runs, and whose file names this machine. A directory whose
/// process still runs, or might, is left alone, as is one that names
/// another machine, whose processes kiri cannot see, and anything else in
/// `work`. So is one that names no machine: no kiri made it, or one was
/// killed after making it and before writing the file. Then it is empty
/// and its name ends in `.new`, and kiri cannot tell whether a kiri on
/// another machine is still writing the file.
pub fn remove_stale(work: &Path, host: &str) {
    use rustix::io::Errno;
    use rustix::process::test_kill_process;

    let Ok(entries) = fs::read_dir(work) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        let Some(pid) = owner(name) else {
            continue;
        };
        let is_dir = entry.file_type().is_ok_and(|kind| kind.is_dir());
        let made_here = || {
            let named = fs::read_to_string(entry.path().join(HOST_FILE));
            !host.is_empty() && named.is_ok_and(|named| named.trim_end_matches('\n') == host)
        };
        if is_dir && made_here() && test_kill_process(pid) == Err(Errno::SRCH) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// Why waiting for a program did not give its exit status.
pub enum Waited {
    TimedOut,
    /// `stop` said so.
    Stopped,
    Failed(io::Error),
}

/// How a program ended, and what it said on standard error.
#[derive(Debug)]
pub struct Ended {
    pub status: ExitStatus,
    /// The number of the signal that ended it, if one did.
    #[cfg(test)]
    pub signal: Option<i32>,
    /// The first [`SAID`] bytes it wrote on standard error, when that was
    /// a pipe that [`wait`] read.
    #[cfg(test)]
    pub said: Vec<u8>,
}

/// How `child` exited, waiting at most `limit` and until `stop` says
/// otherwise; then `child` and the rest of its process group are ended, with
/// `grace` to clean up ([`end`]). A limit longer than the clock reaches means
/// no limit.
///
/// Its standard output and error, when they are pipes, are read while it
/// runs, so that a program that writes more than a pipe holds does not wait
/// for the limit: what it writes on standard output is thrown away, and
/// the first [`SAID`] bytes of what it says on standard error are kept.
pub fn wait(
    mut child: process::Child,
    limit: Duration,
    grace: Duration,
    stop: &dyn Fn() -> bool,
) -> Result<Ended, Waited> {
    let mut pipes = Pipes::of(&mut child, false);
    wait_with(child, &mut pipes, limit, grace, stop)
}

/// [`wait`] for a program that answers briefly on standard output: how it
/// ended, and all it wrote there.
pub fn output(
    mut child: process::Child,
    limit: Duration,
    grace: Duration,
) -> Result<(Ended, Vec<u8>), Waited> {
    let mut pipes = Pipes::of(&mut child, true);
    let ended = wait_with(child, &mut pipes, limit, grace, &|| false)?;
    Ok((ended, pipes.heard))
}

/// [`wait`], reading into `pipes`, those of `child`.
fn wait_with(
    mut child: process::Child,
    pipes: &mut Pipes,
    limit: Duration,
    grace: Duration,
    stop: &dyn Fn() -> bool,
) -> Result<Ended, Waited> {
    #[cfg(test)]
    use std::os::unix::process::ExitStatusExt;

    let deadline = Instant::now().checked_add(limit);
    let passed = || deadline.is_some_and(|deadline| Instant::now() >= deadline);
    let mut pause = Duration::from_millis(1);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                pipes.drain_ready();
                return Ok(Ended {
                    status,
                    #[cfg(test)]
                    signal: status.signal(),
                    #[cfg(test)]
                    said: std::mem::take(&mut pipes.said),
                });
            }
            Ok(None) if stop() || passed() => {
                end(&mut child, grace);
                return Err(match stop() {
                    true => Waited::Stopped,
                    false => Waited::TimedOut,
                });
            }
            Ok(None) => {
                let left =
                    deadline.map(|deadline| deadline.saturating_duration_since(Instant::now()));
                // Reads what comes, and otherwise waits.
                let _ = pipes.poll(None, left.map_or(pause, |left| pause.min(left)));
                pause = (pause * 2).min(Duration::from_millis(20));
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Waited::Failed(error));
            }
        }
    }
}

/// The pipes of a program that kiri reads while it runs.
struct Pipes {
    out: Option<ChildStdout>,
    err: Option<ChildStderr>,
    /// Whether what comes on standard output is kept in `heard`, and not
    /// thrown away.
    keep: bool,
    /// How many bytes `heard` may hold; more is too much.
    most: usize,
    heard: Vec<u8>,
    /// The first [`SAID`] bytes of standard error.
    said: Vec<u8>,
}

impl Pipes {
    /// The output pipes of `child`, taken from it.
    fn of(child: &mut process::Child, keep: bool) -> Pipes {
        Pipes {
            out: child.stdout.take(),
            err: child.stderr.take(),
            keep,
            most: usize::MAX,
            heard: Vec::new(),
            said: Vec::new(),
        }
    }

    /// Waits at most `timeout` until a pipe has something to read, or
    /// `writer` can be written to, and reads what there is. With no pipe
    /// open and no `writer` it only waits. Whether `writer` can be written
    /// to without waiting (or is broken, which a write tells).
    fn poll(&mut self, writer: Option<BorrowedFd<'_>>, timeout: Duration) -> io::Result<bool> {
        use rustix::event::{PollFd, PollFlags, Timespec, poll};

        let out = self.out.as_ref().filter(|_| !self.full()).map(AsFd::as_fd);
        let err = self.err.as_ref().map(AsFd::as_fd);
        let mut fds = Vec::new();
        let mut kinds = Vec::new();
        for (kind, fd, flags) in [
            (0, out, PollFlags::IN),
            (1, err, PollFlags::IN),
            (2, writer, PollFlags::OUT),
        ] {
            if let Some(fd) = fd {
                fds.push(PollFd::from_borrowed_fd(fd, flags));
                kinds.push(kind);
            }
        }
        let timeout = Timespec {
            tv_sec: timeout.as_secs() as i64,
            tv_nsec: i64::from(timeout.subsec_nanos()),
        };
        match poll(&mut fds, Some(&timeout)) {
            Ok(_) => {}
            Err(rustix::io::Errno::INTR) => return Ok(false),
            Err(error) => return Err(error.into()),
        }
        let ready: Vec<i32> = (fds.iter().zip(&kinds))
            .filter(|(fd, _)| !fd.revents().is_empty())
            .map(|(_, kind)| *kind)
            .collect();
        for kind in &ready {
            match kind {
                0 => self.read_out(),
                1 => self.read_err(),
                _ => {}
            }
        }
        Ok(ready.contains(&2))
    }

    /// Whether `heard` is past `most`: no more is read.
    fn full(&self) -> bool {
        self.keep && self.heard.len() > self.most
    }

    fn read_out(&mut self) {
        let Some(pipe) = &self.out else { return };
        let mut buf = [0; 64 * 1024];
        // One byte past `most` tells that it is too much.
        let room = match self.keep {
            true => (self.most.saturating_add(1) - self.heard.len().min(self.most)).min(buf.len()),
            false => buf.len(),
        };
        match rustix::io::read(pipe, &mut buf[..room]) {
            Ok(0) if room == 0 => {}
            Ok(0) => self.out = None,
            Ok(n) if self.keep => self.heard.extend_from_slice(&buf[..n]),
            Ok(_) | Err(rustix::io::Errno::INTR | rustix::io::Errno::AGAIN) => {}
            Err(_) => self.out = None,
        }
    }

    fn read_err(&mut self) {
        let Some(pipe) = &self.err else { return };
        let mut buf = [0; 64 * 1024];
        match rustix::io::read(pipe, &mut buf) {
            Ok(0) => self.err = None,
            Ok(n) => {
                let room = (SAID as usize).saturating_sub(self.said.len()).min(n);
                self.said.extend_from_slice(&buf[..room]);
            }
            Err(rustix::io::Errno::INTR | rustix::io::Errno::AGAIN) => {}
            Err(_) => self.err = None,
        }
    }

    /// Reads what is in the pipes now, a few megabytes at most: a program
    /// that has ended may have left a process that still writes.
    fn drain_ready(&mut self) {
        for _ in 0..32 {
            if !self.ready_now() {
                break;
            }
            let _ = self.poll(None, Duration::ZERO);
        }
    }

    /// Whether a pipe has something to read.
    fn ready_now(&self) -> bool {
        use rustix::event::{PollFd, PollFlags, Timespec, poll};
        let mut fds = Vec::new();
        for fd in [
            self.out.as_ref().map(AsFd::as_fd),
            self.err.as_ref().map(AsFd::as_fd),
        ]
        .into_iter()
        .flatten()
        {
            fds.push(PollFd::from_borrowed_fd(fd, PollFlags::IN));
        }
        let none = Timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        poll(&mut fds, Some(&none)).is_ok_and(|n| n > 0)
    }
}

/// Why talking to a living program did not work.
#[derive(Debug)]
pub enum Asked {
    /// The time ran out.
    TimedOut,
    /// It closed its standard output or its standard input.
    Closed,
    /// The caller's `complete` refused what it heard.
    Refused(String),
    /// It sent more than the caller allows without an answer being
    /// whole.
    TooMuch,
    Failed(io::Error),
}

/// A program that stays alive across requests: kiri writes a request to
/// its standard input and reads one answer from its standard output. What
/// it writes on standard error is read meanwhile and kept, up to [`SAID`].
/// Unlike [`wait`], nothing here sends it SIGINT: it is stopped with
/// SIGKILL, by [`Living::kill`] or when dropped.
pub struct Living {
    child: process::Child,
    stdin: Option<process::ChildStdin>,
    pipes: Pipes,
    /// Whether it has been waited for: its id may then be another
    /// process's, and nothing is sent to it.
    reaped: bool,
}

impl Living {
    /// `child`, whose standard input and output are pipes; its standard
    /// error may be one too. `most` bytes of standard output are kept at
    /// the most without a whole answer; more is [`Asked::TooMuch`], from
    /// [`send`](Living::send) too.
    pub fn new(mut child: process::Child, most: usize) -> io::Result<Living> {
        let missing = |pipe| io::Error::other(format!("the program has no pipe for {pipe}"));
        let started = (|| {
            let stdin = child
                .stdin
                .take()
                .ok_or_else(|| missing("standard input"))?;
            if child.stdout.is_none() {
                return Err(missing("standard output"));
            }
            // So that a write takes what fits and the deadline can be kept.
            rustix::fs::fcntl_setfl(&stdin, rustix::fs::OFlags::NONBLOCK)?;
            Ok(stdin)
        })();
        let stdin = match started {
            Ok(stdin) => stdin,
            Err(error) => {
                // Dropping a child neither kills nor reaps it.
                stop(&mut child);
                let _ = child.wait();
                return Err(error);
            }
        };
        let mut pipes = Pipes::of(&mut child, true);
        pipes.most = most;
        Ok(Living {
            child,
            stdin: Some(stdin),
            pipes,
            reaped: false,
        })
    }

    /// Writes `request`, waiting at most `limit` in all for the program to
    /// take it.
    pub fn send(&mut self, request: &[u8], limit: Duration) -> Result<(), Asked> {
        let deadline = Instant::now().checked_add(limit);
        let mut done = 0;
        while done < request.len() {
            let Some(stdin) = &self.stdin else {
                return Err(Asked::Closed);
            };
            match rustix::io::write(stdin, &request[done..]) {
                Ok(n) => done += n,
                Err(rustix::io::Errno::INTR) => {}
                Err(rustix::io::Errno::AGAIN) => {
                    let left = left(deadline).ok_or(Asked::TimedOut)?;
                    // What it says meanwhile is read, so that it does not
                    // wait for us to read while we wait for it.
                    self.pipes
                        .poll(self.stdin.as_ref().map(AsFd::as_fd), left)
                        .map_err(Asked::Failed)?;
                    if self.pipes.full() {
                        return Err(Asked::TooMuch);
                    }
                }
                Err(rustix::io::Errno::PIPE) => {
                    self.stdin = None;
                    return Err(Asked::Closed);
                }
                Err(error) => return Err(Asked::Failed(error.into())),
            }
        }
        Ok(())
    }

    /// One answer, waiting at most `limit` for it. `complete` is given all
    /// that the program has written and not yet been taken as an answer,
    /// and says how many bytes of it the first answer is, once it is whole
    /// (`None` while it is not), or why it refuses it. What follows the
    /// answer stays for the next call.
    pub fn answer(
        &mut self,
        limit: Duration,
        mut complete: impl FnMut(&[u8]) -> Result<Option<usize>, String>,
    ) -> Result<Vec<u8>, Asked> {
        let deadline = Instant::now().checked_add(limit);
        loop {
            match complete(&self.pipes.heard) {
                Err(why) => return Err(Asked::Refused(why)),
                Ok(Some(length)) => {
                    let length = length.min(self.pipes.heard.len());
                    return Ok(self.pipes.heard.drain(..length).collect());
                }
                Ok(None) => {}
            }
            if self.pipes.full() {
                return Err(Asked::TooMuch);
            }
            if self.pipes.out.is_none() {
                return Err(Asked::Closed);
            }
            let left = left(deadline).ok_or(Asked::TimedOut)?;
            self.pipes.poll(None, left).map_err(Asked::Failed)?;
        }
    }

    /// Its process id, which is also its process group's when it leads
    /// one.
    pub fn id(&self) -> u32 {
        self.child.id()
    }

    /// What it has said on standard error since this was last taken, up
    /// to [`SAID`]: taken when a request is sent, it keeps room for what
    /// the program says of that request.
    pub fn take_said(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.pipes.said)
    }

    /// Whether it has ended, by itself or by a signal. It is left
    /// unreaped, as `end` leaves it, so that its group can still be
    /// killed.
    pub fn ended(&self) -> bool {
        self.reaped || has_ended(&self.child)
    }

    /// Ends it: waits at most `grace` for it to end by itself, reading what
    /// it says meanwhile, and then kills it and the rest of its process
    /// group with SIGKILL. How it ended, and what it said on standard
    /// error, up to [`SAID`].
    pub fn end(mut self, grace: Duration) -> (io::Result<ExitStatus>, Vec<u8>) {
        let deadline = Instant::now().checked_add(grace);
        while !self.ended() {
            let Some(left) = left(deadline) else { break };
            let _ = self.pipes.poll(None, left.min(Duration::from_millis(10)));
        }
        stop(&mut self.child);
        let status = self.child.wait();
        self.reaped = true;
        self.pipes.drain_ready();
        (status, std::mem::take(&mut self.pipes.said))
    }

    /// Kills it with SIGKILL at once, and returns how it ended.
    #[cfg(test)]
    pub fn kill(self) -> io::Result<ExitStatus> {
        self.end(Duration::ZERO).0
    }
}

impl Drop for Living {
    fn drop(&mut self) {
        if !self.reaped {
            stop(&mut self.child);
            let _ = self.child.wait();
        }
    }
}

/// Kills `child` with SIGKILL, and the rest of its process group when it
/// leads one, and waits for it to end. It must not have been reaped, and is
/// left so: until then its id is not given to another process or group.
///
/// The group is killed by the child's id without asking for its group, which
/// macOS does not give for a program that has ended. It is killed again once
/// the child has ended: macOS lists the group before it signals it, so a
/// program that the child was just starting can be missed the first time,
/// and an ended child starts no more.
fn stop(child: &mut process::Child) {
    use rustix::io::Errno;
    use rustix::process::{Pid, Signal, WaitId, WaitIdOptions, kill_process_group, waitid};

    let pid = Pid::from_child(child);
    // Fails when it leads no group.
    let _ = kill_process_group(pid, Signal::KILL);
    let _ = child.kill();
    let options = WaitIdOptions::EXITED | WaitIdOptions::NOWAIT;
    while matches!(waitid(WaitId::Pid(pid), options), Err(Errno::INTR)) {}
    let _ = kill_process_group(pid, Signal::KILL);
}

/// Whether `child`, which has not been reaped, has ended. It is left
/// unreaped.
fn has_ended(child: &process::Child) -> bool {
    use rustix::process::{Pid, WaitId, WaitIdOptions, waitid};

    let options = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
    !matches!(
        waitid(WaitId::Pid(Pid::from_child(child)), options),
        Ok(None)
    )
}

/// How long is left until `deadline`; `None` when it has passed. No
/// deadline, one too far for the clock, is a long time.
fn left(deadline: Option<Instant>) -> Option<Duration> {
    match deadline {
        None => Some(Duration::from_secs(3600)),
        Some(deadline) => {
            let left = deadline.saturating_duration_since(Instant::now());
            (!left.is_zero()).then_some(left)
        }
    }
}

/// How long a program that is to stop may take to end by itself.
pub const GRACE: Duration = Duration::from_millis(500);

/// Ends `child` and the rest of its process group. It gets SIGINT first,
/// as from Ctrl-C, and `grace` to end by itself: mermaid-cli then closes
/// its browser, which runs in a session of its own, out of the group's
/// reach. Then the group is killed.
pub fn end(child: &mut process::Child, grace: Duration) {
    use rustix::process::{Signal, kill_process_group};

    let group = rustix::process::Pid::from_child(child);
    let _ = kill_process_group(group, Signal::INT);
    let deadline = Instant::now() + grace;
    // Left unreaped, so that the group's id cannot go to another process
    // before it is killed.
    while !has_ended(child) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    stop(child);
    let _ = child.wait();
}

/// How many bytes of what a program says on standard error kiri reads:
/// far more than the first lines it quotes take.
pub const SAID: u64 = 64 * 1024;

/// The first `limit` bytes of the file at `path`, or as many as it has;
/// none when it cannot be read.
pub fn read_start(path: &Path, limit: u64) -> Vec<u8> {
    let mut start = Vec::new();
    if let Ok(file) = File::open(path) {
        let _ = file.take(limit).read_to_end(&mut start);
    }
    start
}

/// The first lines of `text` with something on them, at most five, each
/// shortened to a length that fits in a warning. They end where a stack
/// trace starts, as after mmdc's message, its pointer to the mistake and
/// what it expected. Lines after the first keep their indent, so that a
/// pointer still points at its column.
pub fn first_lines(text: &str) -> Option<String> {
    const MOST: usize = 5;
    const LONGEST: usize = 200;
    let shortened = |line: &str| match line.char_indices().nth(LONGEST) {
        Some((end, _)) => format!("{}…", &line[..end]),
        None => line.to_owned(),
    };
    let mut lines = text
        .lines()
        .map(str::trim_end)
        .filter(|line| !line.is_empty());
    let mut told = vec![shortened(lines.next()?.trim_start())];
    told.extend(
        lines
            .take_while(|line| !is_stack_frame(line))
            .take(MOST - 1)
            .map(shortened),
    );
    Some(told.join("\n"))
}

/// Whether `line` is a frame of a JavaScript stack trace: one that ends in
/// a place in a file, `…:line:column` or `…:line:column)`, as in
/// `at f (file.js:1:2)` or `Parser.parse (https://…/a.js:1:2)`.
fn is_stack_frame(line: &str) -> bool {
    let place = line.trim_end().trim_end_matches(')');
    let mut parts = place.rsplitn(3, ':');
    let number = |part: Option<&str>| {
        part.is_some_and(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
    };
    number(parts.next()) && number(parts.next()) && parts.next().is_some()
}

#[cfg(test)]
mod tests;
