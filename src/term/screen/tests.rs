use std::os::fd::{AsRawFd, BorrowedFd};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::Mutex;

use rustix::process::{Pid, Signal, WaitOptions, getpgrp, kill_process_group, waitpid};
use rustix::termios::{ControlModes, InputModes, LocalModes, OutputModes, tcsetpgrp};

use super::*;
use crate::term::testing::{local_settings, pty, size};

#[test]
fn raw_mode_ends_when_a_panic_unwinds() {
    let (_terminal, tty) = pty();
    let original = tcgetattr(&tty).unwrap();
    let result = std::panic::catch_unwind(|| {
        let _raw = RawMode::enter(&tty).unwrap();
        let modes = tcgetattr(&tty).unwrap().local_modes;
        assert!(!modes.contains(LocalModes::ICANON));
        panic!("the probe fails while the terminal is raw");
    });
    assert!(result.is_err());
    let restored = tcgetattr(&tty).unwrap();
    assert_eq!(local_settings(&restored), local_settings(&original));
    assert_eq!(restored.input_modes, original.input_modes);
}

#[test]
fn ending_raw_mode_discards_unread_answers() {
    use std::io::Write;

    use rustix::event::{PollFd, PollFlags, Timespec, poll};

    let (mut terminal, tty) = pty();
    {
        let _raw = RawMode::enter(&tty).unwrap();
        // A late answer that nothing reads.
        terminal.write_all(b"\x1b[?62;c\n").unwrap();
        let mut fds = [PollFd::new(&tty, PollFlags::IN)];
        let timeout = Timespec {
            tv_sec: 1,
            tv_nsec: 0,
        };
        assert_eq!(poll(&mut fds, Some(&timeout)).unwrap(), 1);
    }
    assert_eq!(rustix::io::ioctl_fionread(&tty).unwrap(), 0);
}

/// A screen on a pseudo-terminal, writing to memory, and the
/// terminal's side of the pseudo-terminal.
fn screen() -> (Screen<Vec<u8>>, File, File) {
    let (terminal, tty) = pty();
    let probe = tty.try_clone().unwrap();
    let screen = Screen::on(tty, Vec::new(), Signals::none(), false).expect("the screen opens");
    (screen, terminal, probe)
}

#[test]
fn the_screen_is_the_alternate_screen_in_raw_mode() {
    let (screen, _terminal, tty) = screen();
    // With focus reporting, which tells when a tmux pane comes back.
    assert_eq!(screen.out, b"\x1b[?1049h\x1b[?25l\x1b[?1004h");
    let modes = tcgetattr(&tty).unwrap().local_modes;
    assert!(!modes.contains(LocalModes::ICANON));
}

#[test]
fn the_screen_captures_the_mouse_only_when_asked() {
    let entered_and_left = |mouse| {
        let (_terminal, tty) = pty();
        let screen = Screen::on(tty, Vec::new(), Signals::none(), mouse).expect("the screen opens");
        let mut left = Vec::new();
        screen.leave.run(&mut left);
        (screen.out.clone(), left)
    };
    let (entered, left) = entered_and_left(true);
    // Presses and releases, and the motion while a button is held, in
    // SGR encoding; no motion with no button held.
    assert_eq!(
        entered,
        [ENTER_SCREEN, b"\x1b[?1000h\x1b[?1002h\x1b[?1006h"].concat()
    );
    assert_eq!(
        left,
        [b"\x1b[?1006l\x1b[?1002l\x1b[?1000l", LEAVE_SCREEN].concat()
    );
    let (entered, left) = entered_and_left(false);
    assert_eq!(entered, ENTER_SCREEN);
    assert_eq!(left, LEAVE_SCREEN);
}

/// The modes of `termios` that can be compared: those a program sets, without
/// the kernel's own flags.
fn all_modes(termios: &Termios) -> (LocalModes, InputModes, OutputModes, ControlModes) {
    let (input, output) = (termios.input_modes, termios.output_modes);
    (
        local_settings(termios),
        input,
        output,
        termios.control_modes,
    )
}

#[test]
fn the_screen_is_entered_again_with_the_modes_of_the_start() {
    let (mut screen, _terminal, tty) = screen();
    let raw = tcgetattr(&tty).unwrap();
    screen.leave.run(&mut screen.out);
    let original = tcgetattr(&tty).unwrap();
    assert_ne!(local_settings(&original), local_settings(&raw));
    for _ in 0..2 {
        // A program that had the terminal leaves it in modes of its own:
        // some that raw mode sets anyway, and some that it leaves alone.
        let mut changed = original.clone();
        (changed.local_modes).toggle(LocalModes::ECHO | LocalModes::TOSTOP);
        (changed.output_modes).toggle(OutputModes::OPOST | OutputModes::ONLCR);
        changed.input_modes.toggle(InputModes::IXANY);
        tcsetattr(&tty, OptionalActions::Now, &changed).unwrap();

        screen.out.clear();
        screen.leave.enter(&mut screen.out).unwrap();
        assert_eq!(screen.out, ENTER_SCREEN);
        assert_eq!(all_modes(&tcgetattr(&tty).unwrap()), all_modes(&raw));

        screen.out.clear();
        screen.leave.run(&mut screen.out);
        // Left already.
        screen.leave.run(&mut screen.out);
        assert_eq!(screen.out, LEAVE_SCREEN);
        assert_eq!(all_modes(&tcgetattr(&tty).unwrap()), all_modes(&original));
    }
}

/// Makes every later try to make the terminal of `screen` raw fail: its
/// modes are set on `/dev/null`, which is no terminal. Closing the other side
/// of the pseudo-terminal would not do, as macOS still sets the modes then.
fn refuse_raw_mode(screen: &mut Screen<Vec<u8>>) {
    let leave = Arc::get_mut(&mut screen.leave).expect("no panic hook shares it");
    leave.raw.tty = File::open("/dev/null").unwrap();
}

#[test]
fn a_screen_that_cannot_be_raw_again_writes_nothing() {
    let (mut screen, _terminal, _tty) = screen();
    screen.leave.run(&mut screen.out);
    screen.out.clear();
    refuse_raw_mode(&mut screen);
    assert!(screen.leave.enter(&mut screen.out).is_err());
    // The main screen was never left: leaving bytes would change it.
    assert_eq!(String::from_utf8_lossy(&screen.out), "");
    assert!(screen.leave.is_away());
}

#[test]
fn a_panic_leaves_the_screen_once_for_each_time_it_was_entered() {
    let once = [ENTER_SCREEN, LEAVE_SCREEN].concat();
    // While the screen is away.
    let (written, restored, original) = panic_on_the_screen(false, |screen| {
        screen.leave.run(&mut screen.out);
    });
    assert_eq!(written, once);
    assert_eq!(local_settings(&restored), local_settings(&original));
    // After it came back.
    let (written, restored, original) = panic_on_the_screen(false, |screen| {
        screen.leave.run(&mut screen.out);
        screen.leave.enter(&mut screen.out).unwrap();
    });
    assert_eq!(written, once.repeat(2));
    assert_eq!(local_settings(&restored), local_settings(&original));
}

#[test]
fn the_screen_ends_when_a_panic_unwinds() {
    let (written, restored, original) = panic_on_the_screen(false, |_| {});
    let leave = b"\x1b[?1004l\x1b[?25h\x1b[?1049l";
    assert!(written.ends_with(leave), "{written:?}");
    assert_eq!(local_settings(&restored), local_settings(&original));
}

#[test]
fn a_panic_turns_the_mouse_off_before_leaving_the_screen() {
    let (written, restored, original) = panic_on_the_screen(true, |_| {});
    assert!(
        written.ends_with(&[MOUSE_OFF, LEAVE_SCREEN].concat()),
        "{written:?}"
    );
    assert_eq!(local_settings(&restored), local_settings(&original));
}

/// Output that outlives the screen.
#[derive(Clone)]
struct Shared(Arc<Mutex<Vec<u8>>>);

impl Write for Shared {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// What a screen on a pseudo-terminal, with the mouse on if `mouse`,
/// writes when a panic unwinds through it after `before`, and the
/// terminal's modes after and before.
fn panic_on_the_screen(
    mouse: bool,
    before: impl FnOnce(&mut Screen<Shared>) + std::panic::UnwindSafe,
) -> (Vec<u8>, Termios, Termios) {
    let (_terminal, tty) = pty();
    let original = tcgetattr(&tty).unwrap();
    let out = Shared(Arc::new(Mutex::new(Vec::new())));
    let result = std::panic::catch_unwind({
        let tty = tty.try_clone().unwrap();
        let out = out.clone();
        move || {
            let mut screen =
                Screen::on(tty, out, Signals::none(), mouse).expect("the screen opens");
            before(&mut screen);
            panic!("the pager fails");
        }
    });
    assert!(result.is_err());
    let written = out.0.lock().unwrap().clone();
    (written, tcgetattr(&tty).unwrap(), original)
}

#[test]
fn the_screen_reads_the_keys_pressed() {
    use std::io::Write;

    let (mut screen, mut terminal, _tty) = screen();
    terminal.write_all(b"j\x1b[B").unwrap();
    let keys = screen.read(Duration::from_secs(5)).unwrap();
    assert_eq!(keys, b"j\x1b[B");
}

#[test]
fn the_screen_reads_nothing_when_no_key_comes() {
    let (mut screen, _terminal, _tty) = screen();
    let keys = screen.read(Duration::from_millis(10)).unwrap();
    assert!(keys.is_empty());
}

#[test]
fn the_screen_tells_the_window_size() {
    let (screen, _terminal, tty) = screen();
    rustix::termios::tcsetwinsize(&tty, size(100, 30, 1000, 600)).unwrap();
    let window = screen.size().expect("a pseudo-terminal has a size");
    assert_eq!((window.columns, window.rows), (100, 30));
}

#[test]
fn the_screen_fails_when_the_terminal_goes_away() {
    let (mut screen, terminal, _tty) = screen();
    drop(terminal);
    assert!(screen.read(Duration::from_secs(5)).is_err());
}

/// Run on its own by [`a_panic_message_comes_after_the_screen`]: opens
/// a screen on standard output, leaves part of a frame unwritten and
/// panics.
#[test]
#[ignore = "run by a_panic_message_comes_after_the_screen"]
fn panic_on_a_screen__child() {
    use std::io::Write;

    let (_terminal, tty) = pty();
    let mut screen =
        Screen::on(tty, std::io::stdout(), Signals::none(), false).expect("the screen opens");
    screen.catch_panics();
    screen.write_all(b"[part of a frame]").unwrap();
    panic!("[the pager fails]");
}

/// Output that raises `signal` when the screen is entered: once the
/// terminal is raw, before the screen has opened.
struct RaiseOnEnter(i32);

impl Write for RaiseOnEnter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf == ENTER_SCREEN {
            signal_hook::low_level::raise(self.0)?;
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Output that cannot enter the screen, after it raises `signal`, if
/// one is given, as the terminal is raw.
struct FailOnEnter(Option<i32>);

impl Write for FailOnEnter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf != ENTER_SCREEN {
            return Ok(buf.len());
        }
        if let Some(signal) = self.0 {
            signal_hook::low_level::raise(signal)?;
        }
        Err(io::Error::other("no screen"))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The terminal that [`in_child`] gives a child test.
const PTY: &str = "KIRI_TEST_PTY";

/// A file that [`in_child`] names for a child test to leave a mark
/// in.
const MARK: &str = "KIRI_TEST_MARK";

#[test]
fn a_lent_screen_is_left_for_the_work_and_entered_again() {
    let (mut screen, _terminal, tty) = screen();
    let original = tcgetattr(&tty).unwrap();
    screen.leave.run(&mut screen.out);
    let cooked = all_modes(&tcgetattr(&tty).unwrap());
    screen.leave.enter(&mut screen.out).unwrap();
    assert_ne!(local_settings(&original), cooked.0);
    screen.out.clear();
    screen.write_all(b"[deletions]").unwrap();
    let during = screen.lend(|| all_modes(&tcgetattr(&tty).unwrap()));
    assert_eq!(during.unwrap(), cooked);
    // What was written before goes out before the screen is left.
    let written = [b"[deletions]", LEAVE_SCREEN, ENTER_SCREEN].concat();
    assert_eq!(
        String::from_utf8_lossy(&screen.out),
        String::from_utf8_lossy(&written)
    );
    assert_eq!(
        local_settings(&tcgetattr(&tty).unwrap()),
        local_settings(&original)
    );
}

#[test]
fn nothing_is_flushed_while_the_screen_is_away() {
    let (mut screen, _terminal, _tty) = screen();
    screen.leave.run(&mut screen.out);
    screen.out.clear();
    screen.write_all(b"[part of a frame]").unwrap();
    screen.flush().unwrap();
    screen.leave.enter(&mut screen.out).unwrap();
    screen.flush().unwrap();
    assert_eq!(screen.out, ENTER_SCREEN);
}

#[test]
fn a_lend_that_cannot_take_the_terminal_back_leaves_the_screen_away() {
    let (mut screen, _terminal, _tty) = screen();
    screen.out.clear();
    refuse_raw_mode(&mut screen);
    let lent = screen.lend(|| {});
    assert!(lent.is_err(), "the terminal cannot be raw again");
    assert!(screen.leave.is_away());
    assert_eq!(screen.out, LEAVE_SCREEN);
}

/// Run on its own by [`in_child`]: gets SIGINT and SIGQUIT while the screen
/// is lent, as Ctrl+C and Ctrl+\ in an editor send them, and closes it.
#[test]
#[ignore = "run by in_child"]
fn ctrl_c_while_the_screen_is_lent__child() {
    let tty = tty_given();
    let mut screen = Screen::catching_on(tty, Vec::new(), false, || {}).expect("the screen opens");
    screen
        .lend(|| {
            signal_hook::low_level::raise(SIGINT).unwrap();
            signal_hook::low_level::raise(SIGQUIT).unwrap();
        })
        .unwrap();
    assert!(screen.read(Duration::ZERO).is_ok());
    screen.close();
}

/// Run on its own by [`in_child`]: gets SIGINT, as from `kill`, and only
/// then lends the screen.
#[test]
#[ignore = "run by in_child"]
fn sigint_before_the_screen_is_lent__child() {
    let tty = tty_given();
    let mut screen = Screen::catching_on(tty, Vec::new(), false, || {}).expect("the screen opens");
    signal_hook::low_level::raise(SIGINT).unwrap();
    let lent = screen.lend(|| add_to_mark("the work ran"));
    add_to_mark(&format!("lent {}", lent.is_ok()));
    screen.close();
}

/// Run on its own by [`in_child`]: gets SIGTERM while the screen is lent.
#[test]
#[ignore = "run by in_child"]
fn sigterm_while_the_screen_is_lent__child() {
    end_while_lent(SIGTERM);
}

/// As [`sigterm_while_the_screen_is_lent__child`], with SIGHUP.
#[test]
#[ignore = "run by in_child"]
fn sighup_while_the_screen_is_lent__child() {
    end_while_lent(SIGHUP);
}

/// Gets `signal` while the screen is lent, and closes it.
fn end_while_lent(signal: i32) {
    let tty = tty_given();
    let mut screen = Screen::catching_on(tty, Vec::new(), false, || {}).expect("the screen opens");
    let lent = screen.lend(|| signal_hook::low_level::raise(signal).unwrap());
    let left = screen.out.ends_with(LEAVE_SCREEN);
    add_to_mark(&format!("lent {}, left {left}", lent.is_ok()));
    screen.close();
}

#[test]
fn ctrl_c_while_the_screen_is_lent_does_not_end_kiri() {
    let (status, _) = in_child("ctrl_c_while_the_screen_is_lent__child");
    assert!(status.success(), "{status}");
}

#[test]
fn a_signal_that_ends_kiri_is_not_dropped_by_a_lend() {
    let scratch = crate::testing::Scratch::new("screen-lend-signal");
    for (name, ends, seen) in [
        // Nothing is started for a kiri that is to end.
        (
            "sigint_before_the_screen_is_lent__child",
            SIGINT,
            "lent false\n",
        ),
        (
            "sigterm_while_the_screen_is_lent__child",
            SIGTERM,
            "lent false, left true\n",
        ),
        (
            "sighup_while_the_screen_is_lent__child",
            SIGHUP,
            "lent false, left true\n",
        ),
    ] {
        let mark = scratch.join(name);
        let (status, _) = in_child_marking(name, &mark);
        assert_eq!(
            std::fs::read_to_string(&mark).unwrap_or_default(),
            seen,
            "{name}"
        );
        assert_eq!(status.signal(), Some(ends), "{name}: {status}");
    }
}

/// Run on its own by [`in_session_marking`], as the leader of its session,
/// whose process group is then an orphaned one: no shell can continue it.
#[test]
#[ignore = "run by in_session_marking"]
fn a_lend_that_ends_in_an_orphaned_background__child() {
    lend_into_the_background();
}

/// As [`a_lend_that_ends_in_an_orphaned_background__child`], with SIGTTOU ignored,
/// which lets a program in the background set the terminal's modes.
#[test]
#[ignore = "run by in_session_marking"]
fn a_lend_that_ends_in_the_background_with_sigttou_ignored__child() {
    // SAFETY: setting a signal to be ignored needs no handler.
    unsafe { libc::signal(libc::SIGTTOU, libc::SIG_IGN) };
    lend_into_the_background();
}

/// Lends a screen for work that gives the terminal's foreground to another
/// group and gets SIGINT, and closes it.
fn lend_into_the_background() {
    let tty = tty_given();
    let probe = tty.try_clone().unwrap();
    let mut screen = Screen::catching_on(tty, Vec::new(), false, || {}).expect("the screen opens");
    let lent = screen.lend(|| {
        signal_hook::low_level::raise(SIGINT).unwrap();
        let sleeper = Command::new("sleep").arg("20").process_group(0).spawn();
        let sleeper = sleeper.unwrap();
        tcsetpgrp(&probe, Pid::from_child(&sleeper)).unwrap();
        sleeper
    });
    let wrote_nothing = screen.out.ends_with(LEAVE_SCREEN);
    add_to_mark(&format!("lent {}, left {wrote_nothing}", lent.is_ok()));
    // Not by the SIGINT, which came while the screen was lent.
    screen.close();
}

#[test]
fn a_lend_that_ends_in_the_background_fails_and_drops_a_ctrl_c() {
    let scratch = crate::testing::Scratch::new("screen-lend-background");
    for name in [
        "a_lend_that_ends_in_an_orphaned_background__child",
        "a_lend_that_ends_in_the_background_with_sigttou_ignored__child",
    ] {
        let mark = scratch.join(name);
        let status = in_session_marking(name, &mark);
        let marked = std::fs::read_to_string(&mark).unwrap_or_default();
        assert_eq!(marked, "lent false, left true\n", "{name}: {status}");
        assert!(status.success(), "{name}: {status}");
    }
}

/// Run on its own by [`in_child`]: opens a screen on the terminal
/// `KIRI_TEST_PTY` names, gets SIGTERM while it opens, and closes it.
#[test]
#[ignore = "run by in_child"]
fn sigterm_while_the_screen_opens__child() {
    let tty = tty_given();
    let screen =
        Screen::catching_on(tty, RaiseOnEnter(SIGTERM), false, || {}).expect("the screen opens");
    screen.close();
}

/// Run on its own by [`in_child`]: with SIGTERM ignored, as under
/// `nohup`, opens a screen on the terminal `KIRI_TEST_PTY` names,
/// gets SIGTERM while it is open, and closes it.
#[test]
#[ignore = "run by in_child"]
fn ignored_sigterm_on_the_screen__child() {
    // SAFETY: setting a signal to be ignored needs no handler.
    unsafe { libc::signal(SIGTERM, libc::SIG_IGN) };
    let tty = tty_given();
    let screen = Screen::catching_on(tty, Vec::new(), false, || {}).expect("the screen opens");
    signal_hook::low_level::raise(SIGTERM).unwrap();
    screen.close();
}

/// Run on its own by [`in_child`]: as kiri does after external
/// programs drew diagrams, opens a screen on the terminal
/// `KIRI_TEST_PTY` names while the drawing's signal guard is
/// released, gets SIGTERM while it opens, and closes it.
#[test]
#[ignore = "run by in_child"]
fn sigterm_after_drawing_while_the_screen_opens__child() {
    let tty = tty_given();
    let interrupt = super::super::Interrupt::catch().unwrap();
    assert_eq!(interrupt.release(), None);
    let screen = Screen::catching_on(tty, RaiseOnEnter(SIGTERM), false, || drop(interrupt))
        .expect("the screen opens");
    screen.close();
}

/// Run on its own by [`in_child`]: as kiri does after external
/// programs drew diagrams, fails to open a screen on the terminal
/// `KIRI_TEST_PTY` names, and then gets SIGINT, as Ctrl-C sends while
/// the document is printed instead.
#[test]
#[ignore = "run by in_child"]
fn sigint_after_the_screen_fails_to_open__child() {
    let tty = tty_given();
    let interrupt = super::super::Interrupt::catch().unwrap();
    assert_eq!(interrupt.release(), None);
    let screen = Screen::catching_on(tty, FailOnEnter(None), false, || drop(interrupt));
    assert!(screen.is_none());
    signal_hook::low_level::raise(SIGINT).unwrap();
}

/// Run on its own by [`in_child`]: gets SIGINT while a screen on the
/// terminal `KIRI_TEST_PTY` names fails to open.
#[test]
#[ignore = "run by in_child"]
fn sigint_while_the_screen_fails_to_open__child() {
    let tty = tty_given();
    let screen = Screen::catching_on(tty, FailOnEnter(Some(SIGINT)), false, || {});
    assert!(screen.is_none());
}

/// The terminal that [`in_child`] gave this child test.
fn tty_given() -> File {
    File::options()
        .read(true)
        .write(true)
        .open(std::env::var_os(PTY).unwrap())
        .unwrap()
}

/// Runs the ignored test `name` in a process of its own with a
/// pseudo-terminal, and gives how it exited and the terminal after.
fn in_child(name: &str) -> (ExitStatus, Termios) {
    in_child_marking(name, Path::new("/nonexistent/mark"))
}

/// [`in_child`], with the file `mark` for the child to leave a mark
/// in.
fn in_child_marking(name: &str, mark: &Path) -> (ExitStatus, Termios) {
    let (_terminal, tty) = pty();
    let status = run(child_test(name).env(PTY, path_of(&tty)).env(MARK, mark));
    (status, tcgetattr(&tty).unwrap())
}

/// Runs the ignored test `name` as [`in_child_marking`] does, but as the
/// leader of a session of its own on the pseudo-terminal, as a program that a
/// terminal runs with no shell. Only the child can look at the terminal after:
/// on macOS the end of the leader may revoke it.
fn in_session_marking(name: &str, mark: &Path) -> ExitStatus {
    let (_terminal, tty) = pty();
    let mut command = child_test(name);
    command.env(PTY, path_of(&tty)).env(MARK, mark);
    let fd = tty.as_raw_fd();
    // SAFETY: setsid and ioctl are async-signal-safe and touch no memory,
    // and `tty` is open until the child has ended.
    unsafe {
        command.pre_exec(move || {
            rustix::process::setsid()?;
            rustix::process::ioctl_tiocsctty(BorrowedFd::borrow_raw(fd))?;
            Ok(())
        });
    }
    run(&mut command)
}

/// The path of the terminal `tty`.
fn path_of(tty: &File) -> String {
    let path = rustix::termios::ttyname(tty, Vec::new()).unwrap();
    path.into_string().unwrap()
}

/// Runs `command` and gives how it exited, or the status of a stop when it
/// stops, which nothing would then continue.
fn run(command: &mut Command) -> ExitStatus {
    let mut child = command.spawn().unwrap();
    let status = next_change(&mut child);
    if status.stopped_signal().is_some() {
        child.kill().unwrap();
        child.wait().unwrap();
    }
    status
}

/// Adds `line` to the file `KIRI_TEST_MARK` names.
fn add_to_mark(line: &str) {
    let mark = File::options()
        .create(true)
        .append(true)
        .open(std::env::var_os(MARK).unwrap());
    writeln!(mark.unwrap(), "{line}").unwrap();
}

/// Panics unless the test binary lists `test`, the full path of an
/// ignored test. A child that names no test runs none and exits with
/// success, so the check comes before a child starts.
fn assert_test_listed(test: &str) {
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--list", "--exact", test, "--ignored"])
        .output()
        .unwrap();
    let listed = String::from_utf8_lossy(&output.stdout);
    assert!(
        listed.lines().any(|line| line == format!("{test}: test")),
        "no test is named {test}: {listed:?}"
    );
}

/// The command that runs the ignored test `name` of this file alone.
fn child_test(name: &str) -> Command {
    let test = format!("term::screen::tests::{name}");
    assert_test_listed(&test);
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", &test])
        .args(["--ignored", "--test-threads", "1"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

/// How `child` stops or ends next.
fn next_change(child: &mut Child) -> ExitStatus {
    let pid = Pid::from_child(child);
    // 10 s at most, so a hanging child fails the test instead of
    // hanging it.
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        let options = WaitOptions::UNTRACED | WaitOptions::NOHANG;
        if let Some((_, status)) = waitpid(Some(pid), options).unwrap() {
            return ExitStatus::from_raw(status.as_raw());
        }
        if std::time::Instant::now() > deadline {
            child.kill().unwrap();
            panic!("the child neither stopped nor ended");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Run on its own by [`in_child`]: opens a screen on the terminal
/// `KIRI_TEST_PTY` names, gets SIGTERM while it is open, and closes
/// it with work after, which leaves a mark in `KIRI_TEST_MARK`.
#[test]
#[ignore = "run by in_child"]
fn sigterm_on_a_screen_closed_with_work_after__child() {
    let tty = tty_given();
    let screen = Screen::catching_on(tty, Vec::new(), false, || {}).expect("the screen opens");
    signal_hook::low_level::raise(SIGTERM).unwrap();
    screen.close_then(|| std::fs::write(std::env::var_os(MARK).unwrap(), "after").unwrap());
}

#[test]
fn work_after_closing_runs_before_a_signal_ends_kiri() {
    let scratch = crate::testing::Scratch::new("screen-close-then");
    let mark = scratch.join("mark");
    let (status, _) = in_child_marking("sigterm_on_a_screen_closed_with_work_after__child", &mark);
    assert_eq!(status.signal(), Some(SIGTERM), "{status}");
    assert_eq!(
        std::fs::read_to_string(&mark).ok().as_deref(),
        Some("after")
    );
}

/// Run on its own by [`in_child`]: opens a screen on the terminal
/// `KIRI_TEST_PTY` names, and gets SIGINT while the work after closing
/// runs, which leaves a mark in `KIRI_TEST_MARK`.
#[test]
#[ignore = "run by in_child"]
fn sigint_during_the_work_after_the_screen_closes__child() {
    let tty = tty_given();
    let screen = Screen::catching_on(tty, Vec::new(), false, || {}).expect("the screen opens");
    screen.close_then(|| {
        signal_hook::low_level::raise(SIGINT).unwrap();
        std::fs::write(std::env::var_os(MARK).unwrap(), "after").unwrap();
    });
}

/// Run on its own by [`in_child`]: opens a screen on the terminal
/// `KIRI_TEST_PTY` names, gets SIGTERM while it is open, and SIGINT while
/// the work after closing runs, which leaves a mark in `KIRI_TEST_MARK`.
#[test]
#[ignore = "run by in_child"]
fn sigterm_and_then_sigint_during_the_work_after_the_screen_closes__child() {
    let tty = tty_given();
    let screen = Screen::catching_on(tty, Vec::new(), false, || {}).expect("the screen opens");
    signal_hook::low_level::raise(SIGTERM).unwrap();
    screen.close_then(|| {
        signal_hook::low_level::raise(SIGINT).unwrap();
        std::fs::write(std::env::var_os(MARK).unwrap(), "after").unwrap();
    });
}

#[test]
fn a_signal_during_the_work_after_closing_ends_kiri() {
    let scratch = crate::testing::Scratch::new("screen-close-then-during");
    // A Ctrl+C does not hide the SIGTERM that came before it.
    for (name, ends) in [
        (
            "sigint_during_the_work_after_the_screen_closes__child",
            SIGINT,
        ),
        (
            "sigterm_and_then_sigint_during_the_work_after_the_screen_closes__child",
            SIGTERM,
        ),
    ] {
        let mark = scratch.join(name);
        let (status, _) = in_child_marking(name, &mark);
        assert_eq!(status.signal(), Some(ends), "{name}: {status}");
        assert_eq!(
            std::fs::read_to_string(&mark).ok().as_deref(),
            Some("after"),
            "{name}"
        );
    }
}

#[test]
fn a_signal_while_the_screen_opens_ends_kiri_after_the_terminal_is_restored() {
    let (status, terminal) = in_child("sigterm_while_the_screen_opens__child");
    assert!(
        terminal.local_modes.contains(LocalModes::ICANON),
        "the terminal is left raw"
    );
    assert_eq!(status.signal(), Some(SIGTERM), "{status}");
}

#[test]
fn a_signal_after_drawing_while_the_screen_opens_ends_kiri_after_the_terminal_is_restored() {
    let (status, terminal) = in_child("sigterm_after_drawing_while_the_screen_opens__child");
    assert!(
        terminal.local_modes.contains(LocalModes::ICANON),
        "the terminal is left raw"
    );
    assert_eq!(status.signal(), Some(SIGTERM), "{status}");
}

#[test]
fn ctrl_c_ends_kiri_when_the_screen_fails_to_open() {
    for name in [
        "sigint_after_the_screen_fails_to_open__child",
        "sigint_while_the_screen_fails_to_open__child",
    ] {
        let (status, terminal) = in_child(name);
        assert!(
            terminal.local_modes.contains(LocalModes::ICANON),
            "{name}: the terminal is left raw"
        );
        assert_eq!(status.signal(), Some(SIGINT), "{name}: {status}");
    }
}

#[test]
fn a_signal_ignored_at_start_stays_ignored_on_the_screen() {
    let (status, terminal) = in_child("ignored_sigterm_on_the_screen__child");
    assert!(status.success(), "{status}");
    assert!(terminal.local_modes.contains(LocalModes::ICANON));
}

/// Run on its own by [`in_session_marking`], or by a shell that
/// [`act_as_shell`] plays: lends the screen on the terminal `KIRI_TEST_PTY`
/// names for a stop, and closes it.
#[test]
#[ignore = "run by in_session_marking"]
fn a_stop_between_two_screens__child() {
    let tty = tty_given();
    let probe = tty.try_clone().unwrap();
    let original = all_modes(&tcgetattr(&probe).unwrap());
    let mut screen = Screen::catching_on(tty, Vec::new(), false, || {}).expect("the screen opens");
    let raw = all_modes(&tcgetattr(&probe).unwrap());
    match screen.lend(crate::term::stop) {
        Ok(stopped) => {
            let raw_again = all_modes(&tcgetattr(&probe).unwrap()) == raw;
            add_to_mark(&format!("kiri: stopped {stopped}, raw again {raw_again}"));
        }
        Err(_) => {
            let left = screen.out.ends_with(LEAVE_SCREEN);
            add_to_mark(&format!("kiri: ends, wrote nothing more {left}"));
        }
    }
    // By a signal that came, if one did.
    screen.close();
    assert_eq!(all_modes(&tcgetattr(&probe).unwrap()), original);
}

/// What [`act_as_shell`] does after the first stop.
enum Then {
    /// Continues them in the foreground, as `fg` does.
    Fg,
    /// Continues them in the background, as `bg` does, and after the next
    /// stop in the foreground.
    BgThenFg,
    /// Kills them, as `kill %1` does.
    Kill,
}

/// Runs [`a_stop_between_two_screens__child`] as an interactive shell runs
/// `cat | kiri`: in a process group of its own in the foreground of the
/// terminal `KIRI_TEST_PTY` names. Each time both have stopped, it takes the
/// terminal, changes its modes as a shell's line editor does, and goes on as
/// `then` says.
fn act_as_shell(mut then: Then) {
    let tty = tty_given();
    let original = tcgetattr(&tty).unwrap();
    // As a shell does, so that it can take the terminal from the background.
    // SAFETY: setting a signal to be ignored needs no handler.
    unsafe { libc::signal(libc::SIGTTOU, libc::SIG_IGN) };
    let start = |command: &mut Command, group: i32| {
        command.process_group(group);
        // SAFETY: signal is async-signal-safe, and the default needs no
        // handler.
        unsafe {
            command.pre_exec(|| {
                libc::signal(libc::SIGTTOU, libc::SIG_DFL);
                Ok(())
            });
        }
        command.spawn().unwrap()
    };
    let mut cat = start(Command::new("cat").stdin(Stdio::piped()), 0);
    let job = Pid::from_child(&cat);
    tcsetpgrp(&tty, job).unwrap();
    let mut kiri = start(
        &mut child_test("a_stop_between_two_screens__child"),
        job.as_raw_nonzero().get(),
    );
    let mut killed = None;
    let status = loop {
        let status = next_change(&mut kiri);
        let Some(signal) = status.stopped_signal() else {
            break status;
        };
        let name = signal_hook::low_level::signal_name(signal).unwrap();
        if killed.is_some() {
            // Nothing would continue it.
            add_to_mark(&format!("shell: stopped again by {name}"));
            kill_process_group(job, Signal::KILL).unwrap();
            continue;
        }
        assert_eq!(next_change(&mut cat).stopped_signal(), Some(signal));
        tcsetpgrp(&tty, getpgrp()).unwrap();
        let mut modes = tcgetattr(&tty).unwrap();
        if signal == libc::SIGTSTP {
            let restored = all_modes(&modes) == all_modes(&original);
            add_to_mark(&format!("shell: {name}, modes restored {restored}"));
            modes.local_modes.toggle(LocalModes::ECHO);
            tcsetattr(&tty, OptionalActions::Now, &modes).unwrap();
        } else {
            add_to_mark(&format!("shell: {name}"));
        }
        match std::mem::replace(&mut then, Then::Fg) {
            Then::Fg => tcsetpgrp(&tty, job).unwrap(),
            Then::BgThenFg => {}
            // As `kill %1` does: the signal, and then the job goes on where
            // it is, in the background.
            Then::Kill => {
                killed = Some(all_modes(&tcgetattr(&tty).unwrap()));
                kill_process_group(job, Signal::TERM).unwrap();
            }
        }
        kill_process_group(job, Signal::CONT).unwrap();
    };
    drop(cat.stdin.take());
    let cat = cat.wait().unwrap();
    match killed {
        Some(modes) => {
            let kept = all_modes(&tcgetattr(&tty).unwrap()) == modes;
            let ended = status.signal() == Some(SIGTERM);
            add_to_mark(&format!(
                "shell: kiri ended by SIGTERM {ended}, modes kept {kept}"
            ));
        }
        None => {
            assert!(status.success(), "kiri: {status}");
            assert!(cat.success());
        }
    }
}

/// Run on its own by [`in_session_marking`]: a shell where `fg` follows the
/// stop.
#[test]
#[ignore = "run by in_session_marking"]
fn a_shell_that_continues_kiri__child() {
    act_as_shell(Then::Fg);
}

/// Run on its own by [`in_session_marking`]: a shell where `bg` and then `fg`
/// follow the stop.
#[test]
#[ignore = "run by in_session_marking"]
fn a_shell_that_continues_kiri_in_the_background_first__child() {
    act_as_shell(Then::BgThenFg);
}

/// Run on its own by [`in_session_marking`]: a shell where `kill %1` follows
/// the stop.
#[test]
#[ignore = "run by in_session_marking"]
fn a_shell_that_kills_the_stopped_kiri__child() {
    act_as_shell(Then::Kill);
}

#[test]
fn kiri_stops_only_when_a_shell_can_continue_it() {
    let scratch = crate::testing::Scratch::new("screen-stop");
    for (name, seen) in [
        (
            "a_shell_that_continues_kiri__child",
            "shell: SIGTSTP, modes restored true\n\
             kiri: stopped true, raw again true\n",
        ),
        (
            // Raw mode stops kiri again until it is in the foreground.
            "a_shell_that_continues_kiri_in_the_background_first__child",
            "shell: SIGTSTP, modes restored true\n\
             shell: SIGTTOU\n\
             kiri: stopped true, raw again true\n",
        ),
        (
            // Nothing is written to a terminal that is the shell's.
            "a_shell_that_kills_the_stopped_kiri__child",
            "shell: SIGTSTP, modes restored true\n\
             kiri: ends, wrote nothing more true\n\
             shell: kiri ended by SIGTERM true, modes kept true\n",
        ),
        (
            "a_stop_between_two_screens__child",
            "kiri: stopped false, raw again true\n",
        ),
    ] {
        let mark = scratch.join(name);
        let status = in_session_marking(name, &mark);
        let marked = std::fs::read_to_string(&mark).unwrap_or_default();
        assert_eq!(marked, seen, "{name}: {status}");
        assert!(status.success(), "{name}: {status}");
    }
}

/// Run on its own by
/// [`a_panic_caught_on_another_thread_leaves_the_screen_open`]: opens a
/// screen on standard output, and another thread panics and catches
/// it, as a load in the background does; then the screen writes on.
#[test]
#[ignore = "run by a_panic_caught_on_another_thread_leaves_the_screen_open"]
fn caught_panic_beside_a_screen__child() {
    use std::io::Write;

    let (_terminal, tty) = pty();
    let mut screen =
        Screen::on(tty, std::io::stdout(), Signals::none(), false).expect("the screen opens");
    screen.catch_panics();
    let caught = std::thread::spawn(|| crate::panics::catch(|| panic!("[a load fails]")).is_err());
    assert!(caught.join().unwrap());
    screen.write_all(b"[still on the screen]").unwrap();
    screen.flush().unwrap();
}

/// Run on its own by
/// [`a_panic_nobody_catches_on_another_thread_leaves_the_screen`]:
/// opens a screen on standard output, and another thread panics.
#[test]
#[ignore = "run by a_panic_nobody_catches_on_another_thread_leaves_the_screen"]
fn uncaught_panic_beside_a_screen__child() {
    use std::io::Write;

    let (_terminal, tty) = pty();
    let mut screen =
        Screen::on(tty, std::io::stdout(), Signals::none(), false).expect("the screen opens");
    screen.catch_panics();
    let thread = std::thread::spawn(|| panic!("[a thread fails]"));
    assert!(thread.join().is_err());
    screen.write_all(b"[after the thread]").unwrap();
    screen.flush().unwrap();
}

#[test]
fn a_panic_nobody_catches_on_another_thread_leaves_the_screen() {
    let output = child_output("term::screen::tests::uncaught_panic_beside_a_screen__child");
    let leave = output.find("\x1b[?1049l").expect("the screen is left");
    let message = output
        .find("[a thread fails]")
        .expect("the message is written");
    assert!(leave < message, "{output:?}");
}

#[test]
fn a_panic_caught_on_another_thread_leaves_the_screen_open() {
    let output = child_output("term::screen::tests::caught_panic_beside_a_screen__child");
    let written = output
        .find("[still on the screen]")
        .expect("the screen writes on");
    let leave = output.find("\x1b[?1049l").expect("the screen is left");
    assert!(written < leave, "{output:?}");
    assert!(!output.contains("[a load fails]"), "{output:?}");
}

#[test]
fn a_panic_message_comes_after_the_screen() {
    let output = child_output("term::screen::tests::panic_on_a_screen__child");
    let leave = output.find("\x1b[?1049l").expect("the screen is left");
    let message = output
        .find("[the pager fails]")
        .expect("the message is written");
    assert!(leave < message, "{output:?}");
    assert_eq!(output.matches("\x1b[?1049l").count(), 1, "{output:?}");
    assert!(!output.contains("[part of a frame]"), "{output:?}");
}

/// All that the ignored test `test`, run on its own in a child, writes
/// on standard output and standard error.
fn child_output(test: &str) -> String {
    assert_test_listed(test);
    let (mut reader, writer) = std::io::pipe().unwrap();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test])
        .args(["--ignored", "--nocapture", "--test-threads", "1"])
        .stdin(Stdio::null())
        .stdout(writer.try_clone().unwrap())
        .stderr(writer)
        .spawn()
        .unwrap();
    let mut output = Vec::new();
    let mut buffer = [0; 4096];
    // The child gets 10 s at most, so a hanging child fails the test
    // instead of hanging it.
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        use rustix::event::{PollFd, PollFlags, Timespec, poll};

        let left = deadline.checked_duration_since(std::time::Instant::now());
        let timeout = left.map(|left| Timespec::try_from(left).unwrap());
        let mut fds = [PollFd::new(&reader, PollFlags::IN)];
        if left.is_none() || poll(&mut fds, timeout.as_ref()).unwrap() == 0 {
            child.kill().unwrap();
            panic!("the child did not finish: {output:?}");
        }
        // Reading ends once the child, which holds the writing end,
        // exits.
        match reader.read(&mut buffer).unwrap() {
            0 => break,
            read => output.extend_from_slice(&buffer[..read]),
        }
    }
    let _ = child.wait();
    String::from_utf8_lossy(&output).into_owned()
}

/// A pager frame with several images, written through a screen whose output
/// wraps graphics for tmux, comes out as one passthrough: the sends of the
/// frame are consecutive and the screen writes the frame at once.
#[test]
fn the_images_of_a_frame_go_through_tmux_in_one_passthrough() {
    use crate::present::encoder::Encoder;
    use crate::present::output::{Page, Writer};
    use crate::present::presenter::Presenter;
    use crate::present::scene::{Area, Scene, Surface};
    use crate::present::tmux::Wrapping;
    use crate::typeset::caps::{Capabilities, Carrier};
    use crate::typeset::images::size::{Placement, Shows, Size};
    use crate::typeset::images::{ImageKey, Images, Source};
    use crate::typeset::style::{Line, Span, Style};

    let mut images = Images::new();
    let mut lines = Vec::new();
    for n in 0..4u8 {
        let url = format!("{n}.png");
        let pixels = image::RgbaImage::from_pixel(40, 20, image::Rgba([n, 9, 9, 255]));
        images.insert(url.as_str(), Ok(Source::Raster((pixels).into())));
        let size = Size {
            width: 40,
            height: 20,
            columns: 4,
            rows: 1,
        };
        let key = ImageKey::from(url.as_str());
        lines.push(Line::new(vec![Span::new("text", Style::default())]));
        lines.push(Line::image(
            std::rc::Rc::new(Placement::block(key, size, Shows::Image)),
            0,
        ));
    }
    let caps = Capabilities {
        cell_pixels: Some((10, 20)),
        carrier: Carrier::tmux(),
        ..Capabilities::kitty(20)
    };
    let out = Shared(Arc::new(Mutex::new(Vec::new())));
    let (_terminal, tty) = pty();
    let mut screen = Screen::on(
        tty,
        Wrapping::new(out.clone(), true),
        Signals::none(),
        false,
    )
    .expect("the screen opens");
    out.0.lock().unwrap().clear();
    let mut encoder = Encoder::with(crate::present::adapter::Sending::default(), &caps);
    let mut writer = Writer::new(&images, &caps, Page::default(), &mut encoder);
    let scene = Scene {
        window: (20, lines.len() as u16),
        surfaces: vec![Surface::Lines {
            area: Area::window((20, lines.len() as u16)),
            lines: &lines,
            dim: false,
        }],
    };
    Presenter::default()
        .present(&scene, &mut writer, &mut screen)
        .unwrap();
    screen.flush().unwrap();
    let text = String::from_utf8(out.0.lock().unwrap().clone()).unwrap();
    assert_eq!(text.matches("a=T").count(), 4, "{text:?}");
    assert_eq!(text.matches("\x1bPtmux;").count(), 1, "{text:?}");
    // The passthrough is before the clear, and well under the budget.
    let close = text.find("\x1b\\\x1b[").unwrap_or(text.len());
    assert!(close < text.find("\x1b[2J").unwrap(), "{text:?}");
    assert!(close < 512 * 1024, "{close}");
}

#[test]
fn a_sigusr1_while_the_screen_watches_moves_is_told_once() {
    let (_terminal, tty) = pty();
    let mut screen = Screen::on(tty, Vec::new(), Signals::none(), false).expect("the screen opens");
    screen.watch_moves(|| None);
    assert!(!screen.moved());
    signal_hook::low_level::raise(signal_hook::consts::SIGUSR1).unwrap();
    assert!(screen.moved());
    assert!(!screen.moved());
}

#[test]
#[should_panic(expected = "no test is named")]
fn child_test_fails_on_a_name_no_test_has() {
    child_test("no_such_test_in_this_file");
}

#[test]
#[should_panic(expected = "no test is named")]
fn child_output_fails_on_a_name_no_test_has() {
    child_output("term::screen::tests::no_such_test_in_this_file");
}
