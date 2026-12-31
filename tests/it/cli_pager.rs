//! The pager end to end: kiri in a pseudo-terminal, with keys typed into
//! it.

use std::io::{Read, Write};
use std::os::fd::BorrowedFd;
use std::os::unix::process::CommandExt;
use std::process::{ExitStatus, Stdio};
use std::time::Duration;

use crate::common::{Scratch, command, fixtures, read_terminal, text};

/// The alternate screen, which the pager draws on.
const ENTER: &str = "\x1b[?1049h";
const LEAVE: &str = "\x1b[?1049l";

/// Mouse reporting with SGR encoding, which the pager turns on when it
/// opens and off when it closes.
const MOUSE_ON: &str = "\x1b[?1000h\x1b[?1002h\x1b[?1006h";
const MOUSE_OFF: &str = "\x1b[?1006l\x1b[?1002l\x1b[?1000l";

/// Types `keys` on the terminal side `terminal`. A key typed once kiri has
/// closed its side, as it does when it ends, goes to no one: macOS fails
/// that with EIO where Linux takes the key, and the test only cares what
/// kiri did.
fn press(terminal: &mut std::fs::File, keys: &[u8]) {
    if let Err(error) = terminal.write_all(keys) {
        let gone = rustix::io::Errno::IO.raw_os_error();
        assert_eq!(error.raw_os_error(), Some(gone), "{error}");
    }
}

/// A document of `count` paragraphs, one row each.
fn paragraphs(count: usize) -> String {
    (1..=count).map(|n| format!("Line {n}\n\n")).collect()
}

/// Runs kiri with `args` in a terminal of 40 × `rows` cells, in a scratch
/// directory called `name` that holds `document.md` of 3 rows and `long.md`
/// of [`long`]. Pipes `stdin` in when given, and types each of `keys` after
/// a frame of the pager, the first after the first frame. `--mode ansi`
/// unless `args` choose a mode. Returns how kiri exited and everything it
/// wrote to the terminal.
fn in_terminal(
    name: &str,
    args: &[&str],
    rows: u16,
    stdin: Option<&str>,
    keys: &[&[u8]],
) -> (ExitStatus, String) {
    let mut typed = 0;
    in_terminal_with(name, args, rows, stdin, |frames, terminal, _| {
        if typed < frames.min(keys.len()) {
            press(terminal, keys[typed]);
            typed += 1;
        }
    })
}

/// [`in_terminal`] with `act` called after each read of the terminal,
/// with the number of frames drawn so far, the terminal side and kiri's
/// process.
fn in_terminal_with(
    name: &str,
    args: &[&str],
    rows: u16,
    stdin: Option<&str>,
    act: impl FnMut(usize, &mut std::fs::File, &std::process::Child),
) -> (ExitStatus, String) {
    in_terminal_after(name, |_| {}, args, rows, stdin, act)
}

/// [`in_terminal_with`], with `prepare` called with the scratch directory
/// before kiri starts.
fn in_terminal_after(
    name: &str,
    prepare: impl FnOnce(&std::path::Path),
    args: &[&str],
    rows: u16,
    stdin: Option<&str>,
    act: impl FnMut(usize, &mut std::fs::File, &std::process::Child),
) -> (ExitStatus, String) {
    let (status, seen, stderr) = in_terminal_told(name, prepare, args, rows, stdin, act);
    assert_eq!(stderr, "");
    (status, seen)
}

/// [`in_terminal_after`], with what kiri wrote to standard error returned
/// last instead of expected to be empty.
fn in_terminal_told(
    name: &str,
    prepare: impl FnOnce(&std::path::Path),
    args: &[&str],
    rows: u16,
    stdin: Option<&str>,
    act: impl FnMut(usize, &mut std::fs::File, &std::process::Child),
) -> (ExitStatus, String, String) {
    in_terminal_run(name, prepare, args, rows, stdin, Setup::default(), act)
}

/// How [`in_terminal_run`] sets kiri up besides its arguments.
#[derive(Default)]
struct Setup<'a> {
    /// Standard error on the terminal too; what kiri writes to it is then
    /// on the terminal instead of returned.
    both: bool,
    /// Environment variables set for kiri.
    env: &'a [(&'a str, &'a str)],
    /// Done on a thread of its own once kiri has started, with the
    /// terminal side and the scratch directory, whether or not kiri
    /// writes anything.
    meanwhile: Option<fn(&mut std::fs::File, &std::path::Path)>,
}

/// [`in_terminal_told`], set up as `setup` says.
fn in_terminal_run(
    name: &str,
    prepare: impl FnOnce(&std::path::Path),
    args: &[&str],
    rows: u16,
    stdin: Option<&str>,
    setup: Setup,
    mut act: impl FnMut(usize, &mut std::fs::File, &std::process::Child),
) -> (ExitStatus, String, String) {
    let act = |seen: &[u8], terminal: &mut std::fs::File, child: &std::process::Child| {
        let frames = text(seen).matches("\x1b[?2026l").count();
        act(frames, terminal, child);
    };
    in_terminal_seeing(name, prepare, args, rows, stdin, setup, act)
}

/// [`in_terminal_run`], with `act` given everything kiri wrote to the
/// terminal so far instead of the number of frames.
fn in_terminal_seeing(
    name: &str,
    prepare: impl FnOnce(&std::path::Path),
    args: &[&str],
    rows: u16,
    stdin: Option<&str>,
    setup: Setup,
    act: impl FnMut(&[u8], &mut std::fs::File, &std::process::Child),
) -> (ExitStatus, String, String) {
    let dir = Scratch::new(name);
    std::fs::write(dir.join("document.md"), paragraphs(3)).unwrap();
    std::fs::write(dir.join("long.md"), long()).unwrap();
    prepare(&dir);
    let (mut terminal, tty) = crate::common::pty();
    let window = rustix::termios::Winsize {
        ws_col: 40,
        ws_row: rows,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    rustix::termios::tcsetwinsize(&tty, window).unwrap();
    let mut kiri = command(&dir);
    if !args.contains(&"--mode") {
        kiri.args(["--mode", "ansi"]);
    }
    kiri.current_dir(&*dir)
        .envs(setup.env.iter().copied())
        .args(args)
        .stdin(match stdin {
            Some(_) => Stdio::piped(),
            None => Stdio::null(),
        })
        .stderr(match setup.both {
            true => Stdio::from(tty.try_clone().unwrap()),
            false => Stdio::piped(),
        })
        .stdout(Stdio::from(tty));
    // SAFETY: setsid and ioctl are async-signal-safe and touch no memory.
    unsafe {
        kiri.pre_exec(|| {
            rustix::process::setsid()?;
            // Standard output is the terminal by now.
            rustix::process::ioctl_tiocsctty(BorrowedFd::borrow_raw(1))?;
            Ok(())
        });
    }
    let mut child = kiri.spawn().unwrap();
    // The command holds the program's side of the terminal. Close it, so
    // that reading the terminal side ends once kiri exits.
    drop(kiri);
    if let Some(meanwhile) = setup.meanwhile {
        let mut terminal = terminal.try_clone().unwrap();
        let dir = dir.to_path_buf();
        std::thread::spawn(move || meanwhile(&mut terminal, &dir));
    }
    if let Some(document) = stdin {
        let mut input = child.stdin.take().unwrap();
        input.write_all(document.as_bytes()).unwrap();
    }
    // kiri gets 10 s at most.
    let limit = Duration::from_secs(10);
    let seen = read_terminal(&mut terminal, &mut child, limit, act);
    let status = child.wait().unwrap();
    let mut stderr = String::new();
    if let Some(mut told) = child.stderr.take() {
        told.read_to_string(&mut stderr).unwrap();
    }
    (status, text(&seen), stderr)
}

/// A document longer than a window of 5 rows.
fn long() -> String {
    paragraphs(10)
}

#[test]
fn a_long_document_is_paged_until_q() {
    let (status, seen) = in_terminal("pager-long", &["long.md"], 5, None, &[b"q"]);
    assert!(status.success());
    assert!(seen.starts_with(ENTER), "{seen:?}");
    assert!(seen.ends_with(LEAVE), "{seen:?}");
    // The bottom row is the status line's.
    assert!(seen.contains("Line 2"), "{seen:?}");
    assert!(!seen.contains("Line 3"), "{seen:?}");
    assert!(seen.contains("\x1b[5;1H\x1b[0;1m kiri "), "{seen:?}");
    assert!(seen.contains(" long.md "), "{seen:?}");
}

#[test]
fn the_pager_captures_the_mouse_and_scrolls_on_the_wheel() {
    let wheel = b"\x1b[<65;1;1M";
    let (status, seen) = in_terminal("pager-mouse", &["long.md"], 5, None, &[wheel, b"q"]);
    assert!(status.success());
    let opened = &seen[..seen.find("\x1b[?2026h").expect("a frame")];
    assert!(opened.contains(ENTER), "{seen:?}");
    assert!(opened.contains(MOUSE_ON), "{seen:?}");
    let closed = &seen[seen.rfind("\x1b[?2026l").expect("a frame")..];
    let off = closed.find(MOUSE_OFF).expect("mouse reporting off");
    assert!(off < closed.find(LEAVE).unwrap(), "{seen:?}");
    // Three lines down: Line 1, the blank line after it and Line 2.
    let frames: Vec<_> = seen.split("\x1b[?2026h").skip(1).collect();
    assert_eq!(frames.len(), 2, "{seen:?}");
    assert!(!frames[0].contains("Line 4"), "{seen:?}");
    assert!(frames[1].contains("Line 4"), "{seen:?}");
    assert!(!frames[1].contains("Line 2"), "{seen:?}");
}

#[test]
fn no_mouse_leaves_the_mouse_to_the_terminal() {
    let args = &["--no-mouse", "long.md"];
    let (status, seen) = in_terminal("pager-no-mouse", args, 5, None, &[b"q"]);
    assert!(status.success());
    assert!(seen.starts_with(ENTER), "{seen:?}");
    assert!(!seen.contains("\x1b[?1000"), "{seen:?}");
    assert!(!seen.contains("\x1b[?1006"), "{seen:?}");
}

#[test]
fn a_printed_document_asks_for_no_mouse_events() {
    let (status, seen) = in_terminal("pager-print-mouse", &["document.md"], 24, None, &[]);
    assert!(status.success());
    assert!(seen.contains("Line 3"), "{seen:?}");
    assert!(!seen.contains("\x1b[?1000"), "{seen:?}");
}

#[test]
fn ctrl_c_quits_and_leaves_the_screen() {
    let (status, seen) = in_terminal("pager-ctrl-c", &["long.md"], 5, None, &[b"\x03"]);
    assert!(status.success());
    assert!(seen.ends_with(LEAVE), "{seen:?}");
}

#[test]
fn the_doctor_report_is_paged_only_when_paging_is_always() {
    let (status, seen) = in_terminal("pager-doctor-auto", &["--doctor"], 5, None, &[]);
    assert!(status.success(), "--doctor: kiri succeeds: {seen:?}");
    assert!(
        !seen.contains(ENTER),
        "--doctor: not paged on auto: {seen:?}"
    );
    assert!(
        seen.contains("Settings"),
        "--doctor: the report is told: {seen:?}"
    );
    let (status, seen) = in_terminal("pager-doctor-p", &["--doctor", "-p"], 5, None, &[b"q"]);
    assert!(status.success(), "--doctor -p: kiri succeeds: {seen:?}");
    assert!(seen.starts_with(ENTER), "--doctor -p: paged: {seen:?}");
    let raw = ["--doctor", "--raw", "-p"];
    let (status, seen) = in_terminal("pager-doctor-raw", &raw, 5, None, &[]);
    assert!(
        status.success(),
        "--doctor --raw -p: kiri succeeds: {seen:?}"
    );
    assert!(
        !seen.contains(ENTER),
        "--doctor --raw -p: raw is never paged: {seen:?}"
    );
}

/// Runs kiri with `args` in a scratch directory called `name`, after
/// `prepare` is called with it, with standard output a terminal of 40 × 5
/// cells of 10 × 20 pixels but no terminal to read keys from. Returns how
/// kiri exited, everything it wrote to the terminal and what it wrote to
/// standard error.
fn without_keys(
    name: &str,
    prepare: impl FnOnce(&std::path::Path),
    args: &[&str],
) -> (ExitStatus, String, String) {
    let dir = Scratch::new(name);
    prepare(&dir);
    let (mut terminal, tty) = crate::common::pty();
    let window = rustix::termios::Winsize {
        ws_col: 40,
        ws_row: 5,
        ws_xpixel: 400,
        ws_ypixel: 100,
    };
    rustix::termios::tcsetwinsize(&tty, window).unwrap();
    let mut kiri = command(&dir);
    kiri.current_dir(&*dir)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::from(tty))
        .stderr(Stdio::piped());
    // SAFETY: setsid is async-signal-safe and touches no memory.
    unsafe {
        // A session of its own and no controlling terminal: standard
        // output is a terminal, but there is none to read keys from.
        kiri.pre_exec(|| {
            rustix::process::setsid()?;
            Ok(())
        });
    }
    let mut child = kiri.spawn().unwrap();
    drop(kiri);
    let output = read_terminal(
        &mut terminal,
        &mut child,
        Duration::from_secs(10),
        |_, _, _| {},
    );
    let status = child.wait().unwrap();
    let mut stderr = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut stderr)
        .unwrap();
    (status, text(&output), stderr)
}

#[test]
fn a_signal_to_end_kiri_leaves_the_screen_first() {
    use std::os::unix::process::ExitStatusExt;

    use rustix::process::{Pid, Signal, kill_process};

    for signal in [Signal::TERM, Signal::HUP, Signal::INT, Signal::QUIT] {
        let mut sent = false;
        let (status, seen) =
            in_terminal_with("pager-signal", &["long.md"], 5, None, |frames, _, child| {
                if frames > 0 && !sent {
                    let pid = Pid::from_raw(child.id() as i32).unwrap();
                    kill_process(pid, signal).unwrap();
                    sent = true;
                }
            });
        assert!(seen.ends_with(LEAVE), "{signal:?}: {seen:?}");
        // The mouse goes off before the screen is left.
        let closed = &seen[seen.rfind("\x1b[?2026l").expect("a frame")..];
        let off = closed.find(MOUSE_OFF).expect("mouse reporting off");
        assert!(off < closed.find(LEAVE).unwrap(), "{signal:?}: {seen:?}");
        assert_eq!(status.signal(), Some(signal.as_raw()), "{signal:?}");
    }
}

#[test]
fn a_signal_after_a_program_drew_the_diagrams_leaves_the_screen_first() {
    use std::os::unix::process::ExitStatusExt;

    use rustix::process::{Pid, Signal, kill_process};

    // kiri catches Ctrl-C while the program draws, and the pager catches
    // it once the document shows.
    let prepare = |dir: &std::path::Path| {
        let script = dir.join("render.sh");
        std::fs::write(
            &script,
            "echo '<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"20\" height=\"20\"/>' > \"$2\"\n",
        )
        .unwrap();
        let config = format!(
            "[diagrams.mermaid]\ncommand = [\"/bin/sh\", \"{}\", \"{{input}}\", \"{{output}}\"]\n",
            script.display()
        );
        crate::common::write(&dir.join("config/kiri/config.toml"), &config);
        let document = format!("```mermaid\nflowchart TD\n```\n\n{}", long());
        std::fs::write(dir.join("diagram.md"), document).unwrap();
    };
    let mut sent = false;
    let (status, seen) = in_terminal_after(
        "pager-signal-diagrams",
        prepare,
        &["--mode", "kitty", "diagram.md"],
        5,
        None,
        |frames, _, child| {
            if frames > 0 && !sent {
                let pid = Pid::from_raw(child.id() as i32).unwrap();
                kill_process(pid, Signal::INT).unwrap();
                sent = true;
            }
        },
    );
    assert!(seen.contains("\x1b_G"), "the diagram is drawn: {seen:?}");
    assert!(seen.ends_with(LEAVE), "{seen:?}");
    assert_eq!(status.signal(), Some(Signal::INT.as_raw()));
}

/// [`in_terminal`] in a window of 5 rows, with copies of an image beside
/// the documents, `a.png` and `b.png`.
fn with_images(name: &str, args: &[&str], keys: &[&[u8]]) -> (ExitStatus, String) {
    with_images_in(name, args, 5, keys)
}

/// [`with_images`] in a window of `rows` rows.
fn with_images_in(name: &str, args: &[&str], rows: u16, keys: &[&[u8]]) -> (ExitStatus, String) {
    let icon = crate::common::fixtures().join("images/icon.png");
    let prepare = |dir: &std::path::Path| {
        for name in ["a.png", "b.png"] {
            std::fs::copy(&icon, dir.join(name)).unwrap();
        }
    };
    let mut typed = 0;
    in_terminal_after(name, prepare, args, rows, None, |frames, terminal, _| {
        if typed < frames.min(keys.len()) {
            press(terminal, keys[typed]);
            typed += 1;
        }
    })
}

#[test]
fn an_image_file_on_its_own_is_scaled_to_the_window_and_paged_only_with_p() {
    let args = ["--mode", "kitty", "a.png"];
    let (status, seen) = with_images("pager-image", &args, &[]);
    assert!(status.success());
    assert!(!seen.contains(ENTER), "{seen:?}");
    assert_eq!(seen.matches("\x1b_Ga=T,").count(), 1, "{seen:?}");
    // `r` once the picture is shown, as its first showing waits for its
    // still, and `q` once the reload is told.
    let prepare = |dir: &std::path::Path| {
        let icon = crate::common::fixtures().join("images/icon.png");
        std::fs::copy(icon, dir.join("a.png")).unwrap();
    };
    let told = |frames: &[String], _: &std::path::Path| {
        (frames.iter()).any(|frame| text_of(frame).contains("nothing to reload"))
    };
    let stages = [
        Stage {
            when: &image_sent,
            then: &|_| b"r",
        },
        Stage {
            when: &told,
            then: &|_| b"q",
        },
    ];
    let args = ["--mode", "kitty", "-p", "a.png"];
    let (seen, stderr) = in_stages("pager-image-p", prepare, &args, false, &stages);
    assert_eq!(stderr, "");
    assert!(seen.starts_with(ENTER), "{seen:?}");
    assert!(seen.ends_with(LEAVE), "{seen:?}");
    assert_eq!(seen.matches("\x1b_Ga=T,").count(), 1, "{seen:?}");
    let frames: Vec<_> = seen.split("\x1b[?2026h").skip(1).collect();
    // The status line of a file on its own, without its place among files.
    assert!(text_of(frames[0]).contains(" a.png "), "{seen:?}");
    assert!(!text_of(frames[0]).contains("1/1"), "{seen:?}");
    assert!(text_of(&seen).contains("nothing to reload"), "{seen:?}");
}

/// Writes a configuration in `dir` whose program draws every Mermaid
/// diagram as a square SVG, and `diagram.mmd`.
fn drawn_diagram(dir: &std::path::Path) {
    let script = dir.join("render.sh");
    std::fs::write(
        &script,
        "echo '<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"20\" height=\"20\"/>' > \"$2\"\n",
    )
    .unwrap();
    let config = format!(
        "[diagrams.mermaid]\ncommand = [\"/bin/sh\", \"{}\", \"{{input}}\", \"{{output}}\"]\n",
        script.display()
    );
    crate::common::write(&dir.join("config/kiri/config.toml"), &config);
    std::fs::write(dir.join("diagram.mmd"), "flowchart TD\n").unwrap();
}

#[test]
fn a_diagram_file_on_its_own_is_paged_only_when_paging_is_always() {
    let args = ["--mode", "kitty", "diagram.mmd"];
    let (status, seen) = in_steps_with("pager-diagram", drawn_diagram, &args, &[]);
    assert!(status.success());
    assert!(!seen.contains(ENTER), "{seen:?}");
    assert_eq!(seen.matches("\x1b_Ga=T,").count(), 1, "{seen:?}");
    let reload = Step {
        frames: 1,
        keys: &|_| b"r",
    };
    let steps = [reload, quit_after(2)];
    let args = ["--mode", "kitty", "-p", "diagram.mmd"];
    let (status, seen) = in_steps_with("pager-diagram-p", drawn_diagram, &args, &steps);
    assert!(status.success());
    assert!(seen.starts_with(ENTER), "{seen:?}");
    assert!(seen.ends_with(LEAVE), "{seen:?}");
    assert_eq!(seen.matches("\x1b_Ga=T,").count(), 1, "{seen:?}");
    let frames: Vec<_> = seen.split("\x1b[?2026h").skip(1).collect();
    assert!(text_of(frames[0]).contains(" diagram.mmd "), "{seen:?}");
    assert!(!text_of(frames[0]).contains("1/1"), "{seen:?}");
    // Not the diagram's code: it is drawn.
    assert!(!text_of(frames[0]).contains("flowchart"), "{seen:?}");
    assert!(text_of(&seen).contains("nothing to reload"), "{seen:?}");
}

/// A configuration whose Mermaid command draws a square SVG once `go` is
/// in the scratch directory `dir`, or after 8 s, and `diagram.md`, a
/// diagram and a line of text.
fn drawn_on_cue(dir: &std::path::Path) {
    let script = dir.join("render.sh");
    let go = dir.join("go");
    let started = dir.join("started");
    let draw = format!(
        "echo started > '{}'\n\
         i=0\n\
         while [ ! -f '{}' ] && [ $i -lt 160 ]; do sleep 0.05; i=$((i + 1)); done\n\
         echo '<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"20\" height=\"20\"/>' > \"$2\"\n",
        started.display(),
        go.display()
    );
    std::fs::write(&script, draw).unwrap();
    let config = format!(
        "[diagrams.mermaid]\ncommand = [\"/bin/sh\", \"{}\", \"{{input}}\", \"{{output}}\"]\n",
        script.display()
    );
    crate::common::write(&dir.join("config/kiri/config.toml"), &config);
    let document = "```mermaid\nflowchart TD\n```\n\nBelow\n";
    std::fs::write(dir.join("diagram.md"), document).unwrap();
}

/// kiri with `args` and `env`, and `stdin` piped in when given, in a
/// terminal of 12 rows, in a scratch directory that `prepare` fills: `go`
/// is written there once the first frame is drawn, and `q` typed once
/// `done` holds for the frames drawn whole and the directory. kiri must
/// succeed. Returns the frames and what kiri wrote on standard error.
fn quit_when(
    name: &str,
    prepare: impl FnOnce(&std::path::Path),
    args: &[&str],
    stdin: Option<&str>,
    env: &[(&str, &str)],
    done: impl Fn(&[String], &std::path::Path) -> bool,
) -> (Vec<String>, String) {
    let dir = std::cell::RefCell::new(std::path::PathBuf::new());
    let prepare = |scratch: &std::path::Path| {
        *dir.borrow_mut() = scratch.to_owned();
        prepare(scratch);
    };
    let (mut go, mut quit) = (false, false);
    let act = |seen: &[u8], terminal: &mut std::fs::File, _: &std::process::Child| {
        let frames = whole_frames(&text(seen));
        if !go && !frames.is_empty() {
            std::fs::write(dir.borrow().join("go"), "").unwrap();
            go = true;
        }
        if !quit && done(&frames, &dir.borrow()) {
            press(terminal, b"q");
            quit = true;
        }
    };
    let setup = Setup {
        both: false,
        env,
        ..Setup::default()
    };
    let (status, seen, stderr) = in_terminal_seeing(name, prepare, args, 12, stdin, setup, act);
    assert!(status.success(), "{stderr}");
    (whole_frames(&seen), stderr)
}

/// The frames in `seen` that were drawn to their end.
fn whole_frames(seen: &str) -> Vec<String> {
    (seen.split("\x1b[?2026h").skip(1))
        .filter(|frame| frame.contains("\x1b[?2026l"))
        .map(str::to_owned)
        .collect()
}

/// Whether one of `frames` sent an image.
fn image_sent(frames: &[String], _: &std::path::Path) -> bool {
    frames.iter().any(|frame| frame.contains("\x1b_Ga=T,"))
}

/// [`drawn_on_cue`], with a command that fails instead of drawing, and
/// the reasons only on standard error.
fn failing_on_cue(dir: &std::path::Path) {
    drawn_on_cue(dir);
    let fail = format!(
        "i=0\n\
         while [ ! -f '{}' ] && [ $i -lt 160 ]; do sleep 0.05; i=$((i + 1)); done\n\
         echo 'Error: bad' >&2\nexit 1\n",
        dir.join("go").display()
    );
    std::fs::write(dir.join("render.sh"), fail).unwrap();
    let config = dir.join("config/kiri/config.toml");
    let config_text = std::fs::read_to_string(&config).unwrap();
    std::fs::write(
        &config,
        format!("render_errors = \"stderr\"\n{config_text}"),
    )
    .unwrap();
}

/// What a test does once `when` holds for the frames drawn whole since
/// the stage before acted, and the scratch directory: `then` may change
/// the files there, and returns the keys to type.
struct Stage<'a> {
    when: &'a dyn Fn(&[String], &std::path::Path) -> bool,
    then: &'a dyn Fn(&std::path::Path) -> &'static [u8],
}

/// kiri with `args` in a terminal of 5 rows, in a scratch directory that
/// `prepare` fills, with `stages` done in order, and with standard error
/// on the terminal too when `both`. kiri must succeed. Returns what it
/// wrote on the terminal and on standard error.
fn in_stages(
    name: &str,
    prepare: impl FnOnce(&std::path::Path),
    args: &[&str],
    both: bool,
    stages: &[Stage],
) -> (String, String) {
    let dir = std::cell::RefCell::new(std::path::PathBuf::new());
    let prepare = |scratch: &std::path::Path| {
        *dir.borrow_mut() = scratch.to_owned();
        prepare(scratch);
    };
    let (mut done, mut since) = (0, 0);
    let act = |seen: &[u8], terminal: &mut std::fs::File, _: &std::process::Child| {
        let frames = whole_frames(&text(seen));
        if let Some(stage) = stages.get(done)
            && (stage.when)(&frames[since..], &dir.borrow())
        {
            press(terminal, (stage.then)(&dir.borrow()));
            (done, since) = (done + 1, frames.len());
        }
    };
    let setup = Setup {
        both,
        ..Setup::default()
    };
    let (status, seen, stderr) = in_terminal_seeing(name, prepare, args, 5, None, setup, act);
    assert!(status.success(), "{stderr}");
    (seen, stderr)
}

/// Whether one of `frames` shows nothing loading.
fn loaded(frames: &[String], _: &std::path::Path) -> bool {
    frames
        .iter()
        .any(|frame| !text_of(frame).contains("[rendering"))
}

/// Whether one of `frames` says the document was reloaded.
fn reloaded(frames: &[String], _: &std::path::Path) -> bool {
    frames
        .iter()
        .any(|frame| text_of(frame).contains("reloaded"))
}

/// What kiri on `args` with `--initial-load wait -p --mode kitty` writes
/// on standard error, quitting at once, in a scratch directory that
/// `prepare` fills.
fn told_waiting(name: &str, prepare: impl FnOnce(&std::path::Path), files: &[&str]) -> String {
    let args = [
        &["--initial-load", "wait", "-p", "--mode", "kitty"][..],
        files,
    ]
    .concat();
    let quit = |frames: &[String], _: &std::path::Path| !frames.is_empty();
    let (frames, stderr) = quit_when(name, prepare, &args, None, &[], quit);
    assert!(!text_of(&frames[0]).contains("[rendering"), "{frames:?}");
    assert_ne!(stderr, "");
    stderr
}

const BACKGROUND: [&str; 5] = ["--initial-load", "background", "-p", "--mode", "kitty"];

#[test]
fn a_failed_diagram_whose_block_is_gone_is_not_told() {
    let gone = Stage {
        when: &loaded,
        then: &|dir| {
            std::fs::write(dir.join("diagram.md"), "Gone\n").unwrap();
            b"r"
        },
    };
    let quit = Stage {
        when: &reloaded,
        then: &|_| b"q",
    };
    let args = [&BACKGROUND[..], &["diagram.md"]].concat();
    let name = "pager-initial-load-failed-gone";
    let (seen, stderr) = in_stages(name, failing_until_ok, &args, false, &[gone, quit]);
    assert!(text_of(&seen).contains("Gone"), "{seen:?}");
    assert_eq!(stderr, "");
}

/// What the progress line says where Space or Enter opens the pager.
const HINT: &str = "(space: open now)";

/// kiri with `args` in a terminal of 12 rows, with standard error on it
/// too, in a scratch directory that `prepare` fills, with `act` called
/// with what kiri wrote so far, the terminal and the directory each time
/// it writes. Returns how kiri exited and what it wrote.
fn watching(
    name: &str,
    prepare: impl FnOnce(&std::path::Path),
    args: &[&str],
    mut act: impl FnMut(&str, &mut std::fs::File, &std::path::Path),
) -> (ExitStatus, String) {
    let dir = std::cell::RefCell::new(std::path::PathBuf::new());
    let prepare = |scratch: &std::path::Path| {
        *dir.borrow_mut() = scratch.to_owned();
        prepare(scratch);
    };
    let act = |seen: &[u8], terminal: &mut std::fs::File, _: &std::process::Child| {
        act(&text(seen), terminal, &dir.borrow());
    };
    let setup = Setup {
        both: true,
        ..Setup::default()
    };
    let (status, seen, _) = in_terminal_seeing(name, prepare, args, 12, None, setup, act);
    (status, seen)
}

/// A configuration whose Mermaid command draws a square SVG at once, but
/// for a diagram that says `LR`: for that one it notes its process in
/// `pid` and never draws. `flow.mmd` is a diagram of the first kind and
/// `diagram.md` holds one of the second.
fn stuck_on_lr(dir: &std::path::Path) {
    let pid = dir.join("pid");
    let script = format!(
        "if grep -q LR \"$1\"; then\n\
         echo $$ > '{0}.new'\nmv '{0}.new' '{0}'\nexec sleep 60\nfi\n\
         echo '<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"20\" height=\"20\"/>' > \"$2\"\n",
        pid.display()
    );
    std::fs::write(dir.join("render.sh"), script).unwrap();
    let config = format!(
        "[diagrams.mermaid]\ncommand = [\"/bin/sh\", \"{}\", \"{{input}}\", \"{{output}}\"]\n",
        dir.join("render.sh").display()
    );
    crate::common::write(&dir.join("config/kiri/config.toml"), &config);
    std::fs::write(dir.join("flow.mmd"), "flowchart TD\n").unwrap();
    let document = "```mermaid\nflowchart LR\n```\n\nBelow\n";
    std::fs::write(dir.join("diagram.md"), document).unwrap();
}

/// The process noted in `pid` of the scratch directory `dir`, waited for:
/// kiri can show that it loads before the program has noted itself, and then
/// writes nothing more until a key comes, so there is no later output to look
/// again at.
fn noted_pid(dir: &std::path::Path) -> Option<i32> {
    let mut noted = None;
    crate::common::wait_until(Duration::from_secs(10), || {
        let text = std::fs::read_to_string(dir.join("pid")).unwrap_or_default();
        noted = text.trim().parse().ok();
        noted.is_some()
    });
    noted
}

/// Whether `pid` is gone within five seconds, once whoever takes it in has
/// reaped it; if not, it is stopped here so that it does not outlive the
/// test.
fn gone_within_five_seconds(pid: rustix::process::Pid) -> bool {
    let start = std::time::Instant::now();
    let mut gone = false;
    while !gone && start.elapsed() < Duration::from_secs(5) {
        gone = rustix::process::test_kill_process(pid).is_err();
        std::thread::sleep(Duration::from_millis(20));
    }
    if !gone {
        let _ = rustix::process::kill_process(pid, rustix::process::Signal::KILL);
    }
    gone
}

/// What ends a real program that draws a diagram while kiri loads: Ctrl-C
/// while the images load, with the pager on or off and with a diagram file
/// drawn before it, and `q` in the pager while the document's diagram is
/// still drawn. In each, kiri ends and the program's process goes with it.
#[test]
#[ignore = "slow"]
fn the_program_of_a_diagram_ends_with_kiri_on_ctrl_c_and_on_quit() {
    use std::os::unix::process::ExitStatusExt;

    for args in [
        &["--mode", "kitty", "-p", "diagram.md"][..],
        &["--mode", "kitty", "-P", "diagram.md"],
        &["--mode", "kitty", "-p", "flow.mmd", "diagram.md"],
    ] {
        let (pid, mut typed) = (std::cell::Cell::new(None), false);
        let act = |seen: &str, terminal: &mut std::fs::File, dir: &std::path::Path| {
            if !typed && seen.contains("loading images") {
                pid.set(noted_pid(dir));
                press(terminal, b"\x03");
                typed = true;
            }
        };
        let (status, seen) = watching("pager-ctrl-c-loading", stuck_on_lr, args, act);
        let ended = format!("Ctrl-C while loading, {args:?}");
        assert_eq!(
            status.signal(),
            Some(libc::SIGINT),
            "{ended}: kiri ends by SIGINT: {seen:?}"
        );
        assert!(
            !seen.contains(ENTER),
            "{ended}: the pager never opens: {seen:?}"
        );
        let pid = pid.get().expect("the program to have run");
        let pid = rustix::process::Pid::from_raw(pid).expect("a process id");
        assert!(
            gone_within_five_seconds(pid),
            "{ended}: the program's process {pid:?} still runs"
        );
    }
    // `q` in the pager, while the program of the background load runs.
    let pid = std::cell::Cell::new(None);
    let running = |frames: &[String], dir: &std::path::Path| {
        if !frames.is_empty() {
            pid.set(noted_pid(dir));
        }
        pid.get().is_some()
    };
    let args = [&BACKGROUND[..], &["diagram.md"]].concat();
    let name = "pager-initial-load-quit";
    let (frames, stderr) = quit_when(name, stuck_on_lr, &args, None, &[], running);
    assert_eq!(stderr, "", "quit in the background load: nothing told");
    let last = text_of(frames.last().unwrap());
    assert!(
        last.contains("[rendering: 0/1]"),
        "quit in the background load: the band is up: {frames:?}"
    );
    assert!(
        last.contains("flowchart LR"),
        "quit in the background load: the source shows: {frames:?}"
    );
    let pid = rustix::process::Pid::from_raw(pid.get().unwrap()).unwrap();
    assert!(
        gone_within_five_seconds(pid),
        "quit in the background load: the program's process {pid:?} still runs"
    );
}

/// [`drawn_diagram`], with `a.md`, a diagram other than `diagram.mmd`'s,
/// and `missing.md`, an image whose file is missing.
fn several_files(dir: &std::path::Path) {
    drawn_diagram(dir);
    std::fs::write(dir.join("a.md"), "```mermaid\nflowchart LR\n```\n").unwrap();
    std::fs::write(dir.join("missing.md"), "![gone](missing.png)\n").unwrap();
}

/// [`drawn_on_cue`], with a command that fails until `ok` is in the
/// scratch directory `dir`, and the reasons only on standard error.
fn failing_until_ok(dir: &std::path::Path) {
    failing_on_cue(dir);
    let draw = format!(
        "[ -f '{}' ] || {{ echo 'Error: bad' >&2; exit 1; }}\n\
         echo '<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"20\" height=\"20\"/>' > \"$2\"\n",
        dir.join("ok").display()
    );
    std::fs::write(dir.join("render.sh"), draw).unwrap();
}

#[test]
fn a_diagram_that_failed_and_then_drew_in_the_background_is_not_told() {
    let again = Stage {
        when: &loaded,
        then: &|dir| {
            std::fs::write(dir.join("ok"), "").unwrap();
            b"r"
        },
    };
    let quit = Stage {
        when: &image_sent,
        then: &|_| b"q",
    };
    let args = [&BACKGROUND[..], &["diagram.md"]].concat();
    let name = "pager-initial-load-failed-then-drew";
    let (seen, stderr) = in_stages(name, failing_until_ok, &args, false, &[again, quit]);
    assert!(seen.contains("\x1b_Ga=T,"), "{seen:?}");
    assert_eq!(stderr, "");
}

#[test]
fn an_initial_load_in_the_background_waits_where_the_pager_does_not_open() {
    let prepare = |dir: &std::path::Path| {
        drawn_diagram(dir);
        let document = format!("```mermaid\nflowchart TD\n```\n\n{}", long());
        std::fs::write(dir.join("diagram.md"), document).unwrap();
    };
    // Printed.
    let args = [
        "--mode",
        "kitty",
        "--initial-load",
        "background",
        "-P",
        "diagram.md",
    ];
    let (status, seen) = in_steps_with("pager-initial-load-print", prepare, &args, &[]);
    assert!(status.success());
    assert!(!seen.contains(ENTER), "{seen:?}");
    assert_eq!(seen.matches("\x1b_Ga=T,").count(), 1, "{seen:?}");
    // Printed, as there is no terminal to read keys from.
    let args = [
        "--mode",
        "kitty",
        "--initial-load",
        "background",
        "-p",
        "diagram.md",
    ];
    let (status, seen, stderr) = without_keys("pager-initial-load-no-keys", prepare, &args);
    assert!(status.success(), "{stderr}");
    assert!(!seen.contains(ENTER), "{seen:?}");
    assert_eq!(seen.matches("\x1b_Ga=T,").count(), 1, "{seen:?}");
    assert_eq!(
        stderr,
        "kiri: no terminal to read keys from, so the document is printed\n"
    );
}

/// What a test types into the pager and when: the keys that `keys` returns
/// once `frames` frames are drawn, after it may have changed the files in
/// the scratch directory it is given.
struct Step<'a> {
    frames: usize,
    keys: &'a dyn Fn(&std::path::Path) -> &'static [u8],
}

/// [`in_steps`] on files `prepare` makes.
fn in_steps_with(
    name: &str,
    prepare: impl FnOnce(&std::path::Path),
    args: &[&str],
    steps: &[Step],
) -> (ExitStatus, String) {
    in_steps_after(name, prepare, args, None, steps)
}

fn in_steps_after(
    name: &str,
    prepare: impl FnOnce(&std::path::Path),
    args: &[&str],
    stdin: Option<&str>,
    steps: &[Step],
) -> (ExitStatus, String) {
    let dir = std::cell::RefCell::new(std::path::PathBuf::new());
    let prepare = |scratch: &std::path::Path| {
        *dir.borrow_mut() = scratch.to_owned();
        prepare(scratch);
    };
    let mut done = 0;
    in_terminal_after(name, prepare, args, 5, stdin, |frames, terminal, _| {
        if let Some(step) = steps.get(done).filter(|step| frames >= step.frames) {
            press(terminal, (step.keys)(&dir.borrow()));
            done += 1;
        }
    })
}

fn quit_after(frames: usize) -> Step<'static> {
    Step {
        frames,
        keys: &|_| b"q",
    }
}

/// The text of `long.md` written anew: ten paragraphs of `Fresh`.
fn fresh() -> String {
    (1..=10).map(|n| format!("Fresh {n}\n\n")).collect()
}

/// kiri following `long.md` with `args` in a terminal of 5 rows, with
/// `change` done to the scratch directory after the first frame and no
/// key until the second, after which it quits. Returns the frames.
fn following(name: &str, args: &[&str], change: &dyn Fn(&std::path::Path)) -> Vec<String> {
    let changed = |dir: &std::path::Path| {
        change(dir);
        b"" as &'static [u8]
    };
    let steps = [
        Step {
            frames: 1,
            keys: &changed,
        },
        quit_after(2),
    ];
    let (status, seen) = in_steps_with(name, |_| {}, args, &steps);
    assert!(status.success());
    let frames: Vec<_> = seen.split("\x1b[?2026h").skip(1).map(text_of).collect();
    assert!(frames[0].contains("Line 1"), "{seen:?}");
    let follows = [" follow ", " auto "];
    assert!(
        follows.iter().any(|word| frames[0].contains(word)),
        "{seen:?}"
    );
    frames
}

// The real file's look and the real clock are tested here; the simulated
// twin is in `src/frontend/tests/follow.rs`.
#[test]
fn follow_reads_the_file_again_when_it_changes_without_a_key() {
    let rewrite = |dir: &std::path::Path| std::fs::write(dir.join("long.md"), fresh()).unwrap();
    for args in [&["--follow", "on", "long.md"][..], &["-f", "long.md"]] {
        let frames = following("pager-follow", args, &rewrite);
        let last = frames.last().unwrap();
        assert!(last.contains("Fresh 1"), "{args:?}: {frames:?}");
        assert!(last.contains("reloaded"), "{args:?}: {frames:?}");
        // A file read at once never waits, so without a key the pager does not
        // say it is reloading.
        assert!(!frames.iter().any(|frame| frame.contains("reloading")));
    }
}

/// `frame` without its escape sequences.
fn text_of(frame: &str) -> String {
    let mut plain = String::new();
    let mut chars = frame.chars();
    while let Some(c) = chars.next() {
        if c != '\x1b' {
            plain.push(c);
            continue;
        }
        // A CSI sequence ends at a letter; the graphics ones at the
        // string terminator.
        for c in chars.by_ref() {
            if c.is_ascii_alphabetic() || c == '\\' {
                break;
            }
        }
    }
    plain
}

/// The width in pixels of each image sent to the terminal in `seen`, in
/// the order they were sent.
fn sent_widths(seen: &str) -> Vec<String> {
    seen.split("\x1b_Ga=T,")
        .skip(1)
        .filter_map(|image| image.split(',').find(|key| key.starts_with("s=")))
        .map(str::to_owned)
        .collect()
}

/// A PNG of `width` × 16 pixels of one `color` at `path`, last modified at
/// `time`.
fn png(path: &std::path::Path, width: u32, color: [u8; 4], time: std::time::SystemTime) {
    image::RgbaImage::from_pixel(width, 16, image::Rgba(color))
        .save(path)
        .unwrap();
    let file = std::fs::File::options().write(true).open(path).unwrap();
    file.set_modified(time).unwrap();
}

const RED: [u8; 4] = [255, 0, 0, 255];

/// How many images `frames` sent to the terminal.
fn sends(frames: &[String]) -> usize {
    frames
        .iter()
        .map(|frame| frame.matches("\x1b_Ga=T,").count())
        .sum()
}

// Stays on a pseudo-terminal although `src/frontend/tests/reload.rs` has a
// twin: it is the only test that reaches the real platform's `look`, so it
// is the one that fails if image files lose their modification time.
#[test]
fn a_reload_shows_images_whose_files_changed_in_time_or_in_length() {
    let long_ago = std::time::UNIX_EPOCH + Duration::from_secs(1000);
    let prepare = |dir: &std::path::Path| {
        // Two colours, as pictures of equal pixels are sent once for both.
        for (name, colour) in [("a.png", RED), ("b.png", [0, 255, 0, 255])] {
            png(&dir.join(name), 16, colour, long_ago);
        }
        let document = format!("![a](a.png)\n\n![b](b.png)\n\n{}", long());
        std::fs::write(dir.join("images.md"), document).unwrap();
    };
    // `a.png` is wider, with the time it had, so that only its length
    // tells; `b.png` is later only, with the length it had, so that only
    // its time tells.
    let change = |dir: &std::path::Path| {
        let now = std::time::SystemTime::now();
        let wide = dir.join("a.png");
        let narrow = std::fs::metadata(&wide).unwrap().len();
        png(&wide, 32, RED, long_ago);
        let wider = std::fs::metadata(&wide).unwrap().len();
        assert_ne!(narrow, wider, "a.png must change its length");
        // The pixels differ, so that the terminal does not take what it
        // is sent for what it holds; the length is the same.
        let before = std::fs::metadata(dir.join("b.png")).unwrap().len();
        png(&dir.join("b.png"), 16, [0, 0, 255, 255], now);
        let after = std::fs::metadata(dir.join("b.png")).unwrap().len();
        assert_eq!(before, after, "b.png must keep its length");
        b"r" as &'static [u8]
    };
    // The files change once both images are shown, and kiri quits once
    // the reload has sent both again. A count of frames would not do: a
    // picture the reload deleted waits empty for its still, which comes
    // off the loop at a moment of its own.
    let shown = |frames: &[String], _: &std::path::Path| sends(frames) >= 2;
    let sent_again =
        |frames: &[String], dir: &std::path::Path| reloaded(frames, dir) && sends(frames) >= 2;
    let stages = [
        Stage {
            when: &shown,
            then: &change,
        },
        Stage {
            when: &sent_again,
            then: &|_| b"q",
        },
    ];
    let args = ["--mode", "kitty", "images.md"];
    let (seen, stderr) = in_stages("pager-reload-images", prepare, &args, false, &stages);
    assert_eq!(stderr, "");
    // `a.png` and `b.png` are sent again, once they have loaded. Meanwhile
    // they show their alt text, with the band, sent apart and placed over
    // the screen, below it.
    let mut widths = sent_widths(&seen);
    widths.sort();
    assert_eq!(widths, ["s=20", "s=20", "s=20", "s=40"], "{seen:?}");
    assert!(seen.contains("[image: a]"), "{seen:?}");
    assert!(seen.contains("[image: b]"), "{seen:?}");
    assert!(seen.contains("\x1b_Ga=p,"), "{seen:?}");
}

/// Writes `document` into the named pipe at `path` once a reader opens it,
/// on a thread of its own.
fn write_pipe(path: &std::path::Path, document: String) {
    let path = path.to_owned();
    std::thread::spawn(move || {
        let mut pipe = std::fs::File::options().write(true).open(path).unwrap();
        let _ = pipe.write_all(document.as_bytes());
    });
}

#[test]
fn a_named_pipe_reloads_nothing() {
    use std::os::unix::fs::OpenOptionsExt;

    let prepare = |dir: &std::path::Path| {
        let path = dir.join("pipe.md");
        let name = std::ffi::CString::new(path.as_os_str().as_encoded_bytes()).unwrap();
        // SAFETY: `name` is a C string that lives through the call.
        assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
        write_pipe(&path, long());
    };
    // Another document waits in the pipe, should kiri open it again.
    let again = |dir: &std::path::Path| {
        write_pipe(&dir.join("pipe.md"), "Again\n".to_owned());
        b"r" as &'static [u8]
    };
    let quit = |dir: &std::path::Path| {
        // Lets the writer's open go through, should kiri not have opened
        // the pipe again.
        let _ = std::fs::File::options()
            .read(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(dir.join("pipe.md"));
        b"q" as &'static [u8]
    };
    let steps = [
        Step {
            frames: 1,
            keys: &again,
        },
        Step {
            frames: 2,
            keys: &quit,
        },
    ];
    let (status, seen) = in_steps_with("pager-reload-fifo", prepare, &["pipe.md"], &steps);
    assert!(status.success());
    assert!(text_of(&seen).contains("nothing to reload"), "{seen:?}");
    assert!(!seen.contains("Again"), "{seen:?}");
}

#[test]
fn printing_always_wraps() {
    let dir = Scratch::new("print-wide-scroll");
    let code = format!("Text.\n\n```\n{}\n```\n", "a".repeat(200));
    let path = dir.join("wide.md");
    std::fs::write(&path, code).unwrap();
    let print = |wide: &str| {
        let out = command(&dir)
            .args([
                "--mode",
                "kitty",
                "--reading",
                "--width",
                "40",
                "--wide",
                wide,
            ])
            .arg(&path)
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", text(&out.stderr));
        out.stdout
    };
    assert_eq!(print("scroll"), print("wrap"));
}

#[test]
fn the_settings_warnings_are_told_before_the_pager_opens_for_an_image_alone() {
    let prepare = |dir: &std::path::Path| {
        std::fs::copy(fixtures().join("images/icon.png"), dir.join("a.png")).unwrap();
    };
    let setup = Setup {
        env: &[("KIRI_TABLE_ROWS", "stripes")],
        ..Setup::default()
    };
    let mut typed = false;
    let act = |frames: usize, terminal: &mut std::fs::File, _: &std::process::Child| {
        if frames >= 1 && !typed {
            press(terminal, b"q");
            typed = true;
        }
    };
    let args = ["--mode", "kitty", "-p", "a.png"];
    let (status, seen, stderr) =
        in_terminal_run("pager-image-warning", prepare, &args, 5, None, setup, act);
    assert!(status.success(), "{seen:?}");
    assert!(seen.starts_with(ENTER), "{seen:?}");
    assert_eq!(
        stderr,
        "kiri: KIRI_TABLE_ROWS: `stripes` is not off, zebra, lines, indent or underline; \
         left out\n"
    );
}

#[test]
fn following_pages_neither_an_image_alone_nor_a_diagram_alone() {
    let prepare = |dir: &std::path::Path| {
        drawn_diagram(dir);
        std::fs::copy(fixtures().join("images/icon.png"), dir.join("a.png")).unwrap();
    };
    for (name, file) in [
        ("pager-follow-image", "a.png"),
        ("pager-follow-diagram", "diagram.mmd"),
    ] {
        let args = ["--mode", "kitty", "-f", file];
        let (status, seen) = in_terminal_after(name, prepare, &args, 5, None, |_, _, _| {});
        assert!(status.success(), "{seen:?}");
        assert!(!seen.contains(ENTER), "{file}: {seen:?}");
        assert_eq!(seen.matches("\x1b_Ga=T,").count(), 1, "{file}: {seen:?}");
    }
}

/// A configuration whose Mermaid command writes `called` in the scratch
/// directory before it draws, and `flow.mmd`.
fn calls_when_drawing(dir: &std::path::Path) {
    drawn_diagram(dir);
    let script = dir.join("render.sh");
    let draw = std::fs::read_to_string(&script).unwrap();
    let called = format!("touch '{}'\n{draw}", dir.join("called").display());
    std::fs::write(&script, called).unwrap();
    std::fs::rename(dir.join("diagram.mmd"), dir.join("flow.mmd")).unwrap();
}

/// Whether the program that draws diagrams was called, in the window of
/// `calls_when_drawing`, once `M` and `r` were typed and 600 ms went by.
fn called_after_m_and_a_reload(name: &str, args: &[&str]) -> bool {
    let called = std::cell::Cell::new(false);
    let quit = |dir: &std::path::Path| {
        std::thread::sleep(Duration::from_millis(600));
        called.set(dir.join("called").exists());
        b"q" as &'static [u8]
    };
    let steps = [
        Step {
            frames: 1,
            keys: &|_| b"M",
        },
        Step {
            frames: 2,
            keys: &|_| b"r",
        },
        Step {
            frames: 3,
            keys: &quit,
        },
    ];
    let (status, seen) = in_steps_with(name, calls_when_drawing, args, &steps);
    assert!(status.success(), "{seen:?}");
    called.get()
}

/// The program of a diagram that fails: a search does not find its reason
/// in the pager, which shows it at the end of the page.
fn a_failed_diagram_is_explained_at_the_end_and_not_searched() {
    let prepare = |dir: &std::path::Path| {
        let script = dir.join("render.sh");
        std::fs::write(&script, "echo 'Error: bad' >&2\nexit 1\n").unwrap();
        let config = format!(
            "render_errors = \"inline\"\n\
             [diagrams.mermaid]\ncommand = [\"/bin/sh\", \"{}\", \"{{input}}\", \"{{output}}\"]\n",
            script.display()
        );
        crate::common::write(&dir.join("config/kiri/config.toml"), &config);
        let document = format!("{}```mermaid\nflowchart TD\n```\n", long());
        std::fs::write(dir.join("diagram.md"), document).unwrap();
    };
    // The message is kiri's own, not the document's text: a search for a
    // word of it finds nothing, and G goes to the end where it is.
    let keys: [&[u8]; 9] = [b"/", b"d", b"r", b"a", b"w", b"n", b"\r", b"G", b"q"];
    let mut typed = 0;
    let (status, seen) = in_terminal_after(
        "pager-render-error",
        prepare,
        &["--mode", "kitty", "diagram.md"],
        7,
        None,
        |frames, terminal, _| {
            if typed < frames.min(keys.len()) {
                press(terminal, keys[typed]);
                typed += 1;
            }
        },
    );
    assert!(
        status.success(),
        "failed diagram, explained inline: kiri succeeds"
    );
    let frames: Vec<_> = seen.split("\x1b[?2026h").skip(1).collect();
    // Below the end of the first page, and shown once the end is reached.
    assert!(
        !frames[0].contains("could not be"),
        "failed diagram, explained inline: not on the first page: {seen:?}"
    );
    let found = frames.last().unwrap();
    assert!(
        found.contains("✗ mermaid diagram could not be"),
        "failed diagram, explained inline: shown at the end: {seen:?}"
    );
    assert!(
        !found.contains("/drawn 1/1"),
        "failed diagram, explained inline: the search found nothing: {seen:?}"
    );
    assert!(
        seen.contains("not found: drawn"),
        "failed diagram, explained inline: the search ran: {seen:?}"
    );
}

/// A diagram file waits for its drawing, alone and among several files.
fn a_diagram_file_waits_for_its_drawing_also_among_several_files() {
    let quit = |frames: &[String], _: &std::path::Path| !frames.is_empty();
    for files in [&["diagram.mmd"][..], &["diagram.mmd", "a.md"]] {
        let args = [&BACKGROUND[..], files].concat();
        let name = "pager-initial-load-diagram-file";
        let (frames, stderr) = quit_when(name, several_files, &args, None, &[], quit);
        assert_eq!(stderr, "", "diagram file {files:?}: nothing told");
        // Drawn at the top of the first frame.
        assert!(
            frames[0].contains("\x1b_Ga=T,"),
            "diagram file {files:?}: drawn in the first frame: {frames:?}"
        );
        let first = text_of(&frames[0]);
        let loading = first.contains("[rendering: 0/1]");
        assert_eq!(
            loading,
            files.len() > 1,
            "diagram file {files:?}: the band shows only among several files: {frames:?}"
        );
    }
}

/// The program is called for a diagram where it is drawn, after `M` and a
/// reload, and never where the file is shown as text.
fn the_program_is_called_only_where_diagrams_are_drawn() {
    // Where the program is called, the wait is long enough to see it.
    let drawn = ["--mode", "kitty", "-p", "flow.mmd"];
    assert!(
        called_after_m_and_a_reload("pager-diagram-called", &drawn),
        "program wiring: called for a drawn diagram after M and a reload"
    );
    let text = ["--mode", "kitty", "--format", "text", "-p", "flow.mmd"];
    assert!(
        !called_after_m_and_a_reload("pager-text-diagram", &text),
        "program wiring: not called for a file shown as text"
    );
}

/// What a failed program says: told once the pager has left its screen,
/// or before it opens when kiri waits.
fn a_failed_diagram_is_told_after_the_pager() {
    let quit = Stage {
        when: &loaded,
        then: &|_| b"q",
    };
    let go = Stage {
        when: &|frames, _| !frames.is_empty(),
        then: &|dir| {
            std::fs::write(dir.join("go"), "").unwrap();
            b""
        },
    };
    let args = [&BACKGROUND[..], &["diagram.md"]].concat();
    let name = "pager-initial-load-failed";
    let (seen, stderr) = in_stages(name, failing_on_cue, &args, false, &[go, quit]);
    let frames = whole_frames(&seen);
    let first = text_of(&frames[0]);
    assert!(
        first.contains("[rendering: 0/1]"),
        "failure, background load: the band is up first: {frames:?}"
    );
    assert!(
        text_of(frames.last().unwrap()).contains("flowchart TD"),
        "failure, background load: the source shows at the end: {frames:?}"
    );
    // The lines waiting writes before the pager opens.
    let at_once = |dir: &std::path::Path| {
        failing_on_cue(dir);
        std::fs::write(dir.join("go"), "").unwrap();
    };
    let waiting = told_waiting("pager-initial-load-failed-wait", at_once, &["diagram.md"]);
    assert!(
        waiting.contains("Error: bad"),
        "failure, waiting: told before the pager opens: {waiting}"
    );
    assert_eq!(
        stderr, waiting,
        "failure, background load: told as waiting tells it"
    );
    // Once the pager has left its screen.
    let go = Stage {
        when: &|frames, _| !frames.is_empty(),
        then: &|dir| {
            std::fs::write(dir.join("go"), "").unwrap();
            b""
        },
    };
    let quit = Stage {
        when: &loaded,
        then: &|_| b"q",
    };
    let name = "pager-initial-load-failed-after";
    let (seen, _) = in_stages(name, failing_on_cue, &args, true, &[go, quit]);
    let (_, after) = seen.rsplit_once(LEAVE).unwrap();
    assert!(
        after.contains("Error: bad"),
        "failure, background load: told after the pager left: {seen:?}"
    );
}

/// The text of the program, with the diagram and the file named only
/// among several, after a wait that was skipped with Space.
fn a_failed_diagram_is_told_with_its_name_after_a_skipped_wait() {
    for (files, told) in [
        (&["diagram.md"][..], "kiri: mermaid diagram on line 1: "),
        (
            &["diagram.md", "document.md"],
            "kiri: diagram.md: mermaid diagram on line 1: ",
        ),
    ] {
        let (mut typed, mut go, mut quit) = (false, false, false);
        let act = |seen: &str, terminal: &mut std::fs::File, dir: &std::path::Path| {
            if !typed && seen.contains(HINT) {
                press(terminal, b" ");
                typed = true;
            }
            let frames = whole_frames(seen);
            if !go && !frames.is_empty() {
                std::fs::write(dir.join("go"), "").unwrap();
                go = true;
            }
            if !quit && loaded(&frames[frames.len().min(1)..], dir) {
                press(terminal, b"q");
                quit = true;
            }
        };
        let args = [&["--mode", "kitty", "-p"][..], files].concat();
        let (status, seen) = watching("pager-skip-failed", failing_on_cue, &args, act);
        let part = format!("failure, skipped wait, {files:?}");
        assert!(status.success(), "{part}: kiri succeeds: {seen:?}");
        let (before, pager) = seen.split_once(ENTER).unwrap();
        assert!(
            before.contains(HINT),
            "{part}: the hint is told before the pager: {seen:?}"
        );
        let frames = whole_frames(pager);
        assert!(
            text_of(&frames[0]).contains("[rendering: 0/1]"),
            "{part}: the band is up first: {frames:?}"
        );
        let (_, after) = seen.rsplit_once(LEAVE).unwrap();
        let line = format!("{told}sh exited with status 1: Error: bad");
        assert!(
            after.contains(&line),
            "{part}: the program's own text is told after the pager: {after:?}"
        );
        assert!(
            !pager.rsplit_once(LEAVE).unwrap().0.contains("Error: bad"),
            "{part}: not told inside the pager: {seen:?}"
        );
    }
}

/// The diagram program wired in for real: what a failing one tells, how a
/// diagram file waits for it, and when it is called at all.
#[test]
#[ignore = "slow"]
fn the_diagram_program_is_wired_in_for_real() {
    a_failed_diagram_is_explained_at_the_end_and_not_searched();
    a_diagram_file_waits_for_its_drawing_also_among_several_files();
    the_program_is_called_only_where_diagrams_are_drawn();
    a_failed_diagram_is_told_after_the_pager();
    a_failed_diagram_is_told_with_its_name_after_a_skipped_wait();
}

/// A page of a PDF is drawn by kiri's worker, the built program, and sent to
/// the terminal when it comes. The open is the worker's too: the three pages
/// are those the worker says the file has.
#[cfg(feature = "pdf")]
#[test]
fn the_pages_of_a_pdf_are_drawn_by_the_worker_and_sent_to_the_terminal() {
    let prepare = |dir: &std::path::Path| {
        std::fs::copy(
            fixtures().join("pdf/three-pages.pdf"),
            dir.join("three-pages.pdf"),
        )
        .unwrap();
    };
    let mut typed = false;
    let act = |seen: &[u8], terminal: &mut std::fs::File, _: &std::process::Child| {
        if !typed && text(seen).contains("\x1b_Ga=T,") {
            press(terminal, b"q");
            typed = true;
        }
    };
    let args = ["--mode", "kitty", "-p", "three-pages.pdf"];
    let (status, seen, stderr) = in_terminal_seeing(
        "pager-pdf-pages",
        prepare,
        &args,
        40,
        None,
        Setup::default(),
        act,
    );
    assert!(status.success(), "{seen:?}");
    assert_eq!(stderr, "");
    assert!(seen.contains("\x1b_Ga=T,"), "{seen:?}");
}

/// The links of a printed page of a PDF are the terminal's hyperlinks: the
/// print loads its pages on its own, without the pager.
#[cfg(feature = "pdf")]
#[test]
fn the_links_of_a_printed_pdf_are_hyperlinks() {
    let prepare = |dir: &std::path::Path| {
        std::fs::copy(
            fixtures().join("pdf/bad-links.pdf"),
            dir.join("bad-links.pdf"),
        )
        .unwrap();
    };
    let args = ["--mode", "kitty", "--paging", "never", "bad-links.pdf"];
    let (status, seen, stderr) = in_terminal_seeing(
        "print-pdf-links",
        prepare,
        &args,
        40,
        None,
        Setup::default(),
        |_, _, _| {},
    );
    assert!(status.success(), "{seen:?} {stderr}");
    assert!(seen.contains("\x1b]8;;#page=1\x1b\\"), "{seen:?}");
}

/// Runs `kiri --mode kitty -p name` on a copy of the PDF `name` of the
/// fixtures in a window of `rows` rows, with `act` called after each read of
/// the terminal with all that was read so far, the terminal side and kiri's
/// process. Returns what it came to.
#[cfg(feature = "pdf")]
fn pdf_in_terminal(
    test: &str,
    name: &str,
    rows: u16,
    act: impl FnMut(&[u8], &mut std::fs::File, &std::process::Child),
) -> (ExitStatus, String, String) {
    let prepare = |dir: &std::path::Path| {
        std::fs::copy(fixtures().join("pdf").join(name), dir.join(name)).unwrap();
    };
    let args = ["--mode", "kitty", "-p", name];
    in_terminal_seeing(test, prepare, &args, rows, None, Setup::default(), act)
}

/// The pictures sent in `seen`, each by the start of its transmission, which
/// has its id and size.
#[cfg(feature = "pdf")]
fn pictures(seen: &str) -> std::collections::HashSet<&str> {
    seen.match_indices("\x1b_Ga=T,")
        .map(|(at, _)| &seen[at..][..seen[at..].find(';').unwrap_or(0)])
        .collect()
}

/// A printed PDF whose every page ends its worker gets no new worker once
/// too many have ended: of the eight inflate bombs of `bombs.pdf`, past a
/// heap limit of 64 MB, five are told as failed and three as not tried.
#[cfg(feature = "pdf")]
#[test]
fn a_printed_pdf_whose_pages_end_their_workers_is_given_up_after_five() {
    let prepare = |dir: &std::path::Path| {
        std::fs::copy(fixtures().join("pdf/bombs.pdf"), dir.join("bombs.pdf")).unwrap();
        std::fs::create_dir_all(dir.join("config/kiri")).unwrap();
        std::fs::write(
            dir.join("config/kiri/config.toml"),
            "max_worker_heap = 64\n",
        )
        .unwrap();
    };
    let args = ["--mode", "kitty", "--paging", "never", "bombs.pdf"];
    let (status, seen, stderr) = in_terminal_seeing(
        "print-pdf-bombs",
        prepare,
        &args,
        40,
        None,
        Setup::default(),
        |_, _, _| {},
    );
    assert!(status.success(), "{seen:?} {stderr}");
    let told = |words: &str| stderr.lines().filter(|line| line.contains(words)).count();
    assert_eq!(told("too big (memory limit)"), 5, "{stderr}");
    assert_eq!(
        told("not tried: its worker ended too many times"),
        3,
        "{stderr}"
    );
}

/// The pages of a PDF come through the worker's open: scrolled down, all
/// three of the fixture are drawn.
#[cfg(feature = "pdf")]
#[test]
#[ignore = "slow"]
fn a_pdf_opens_with_the_pages_its_worker_found_and_draws_them_all() {
    let mut scrolled = 0;
    let act = |seen: &[u8], terminal: &mut std::fs::File, _: &std::process::Child| {
        // A space once the two pages of the first window are drawn, and on to
        // the end and `q` once the third, which it brings, is.
        let drawn = pictures(&text(seen)).len();
        if scrolled == 0 && drawn >= 2 {
            press(terminal, b" ");
            scrolled = 1;
        } else if scrolled == 1 && drawn >= 3 {
            press(terminal, b"  q");
            scrolled = 2;
        }
    };
    let (status, seen, stderr) = pdf_in_terminal("pager-pdf-three", "three-pages.pdf", 40, act);
    assert!(status.success(), "{seen:?} {stderr}");
    assert_eq!(stderr, "");
    let pages = pictures(&seen);
    assert!(pages.len() >= 3, "{pages:?}");
}

/// An encrypted PDF and a damaged one are told as any file that cannot be
/// opened is, and kiri fails without a crash.
#[cfg(feature = "pdf")]
#[test]
fn an_encrypted_pdf_and_a_damaged_one_are_told_and_not_drawn() {
    for (name, told) in [
        ("encrypted.pdf", "the PDF is encrypted"),
        ("truncated.pdf", "the PDF is damaged"),
    ] {
        let (status, seen, stderr) =
            pdf_in_terminal(&format!("pager-{name}"), name, 40, |_, _, _| {});
        assert!(!status.success(), "{name}: {seen:?}");
        assert!(stderr.contains(told), "{name}: {stderr:?}");
        assert!(!stderr.contains("panicked"), "{name}: {stderr:?}");
        assert!(!seen.contains("\x1b_Ga=T,"), "{name}: {seen:?}");
    }
}

/// Whether `frames` show something loading and, in a later one, the status
/// line with nothing loading.
#[cfg(feature = "pdf")]
fn redrawn(frames: &[String]) -> bool {
    let loading = |frame: &String| text_of(frame).contains("[rendering");
    frames.iter().position(loading).is_some_and(|at| {
        (frames[at..].iter()).any(|frame| !loading(frame) && text_of(frame).contains("1/3"))
    })
}

/// A worker that is killed under the pager is replaced: once the pages are
/// drawn, the worker is killed and the window made narrower, which asks for
/// every page again, and the first page is drawn at the new width.
#[cfg(feature = "pdf")]
#[test]
#[ignore = "slow"]
fn a_killed_worker_is_replaced_for_the_next_page() {
    // The window holds all three pages.
    const ROWS: u16 = 140;
    // Where the last whole frame before the kill ends.
    let (mut killed_at, mut quit) = (None, false);
    let act = |seen: &[u8], terminal: &mut std::fs::File, kiri: &std::process::Child| {
        let seen = text(seen);
        let Some(at) = killed_at else {
            // The kill comes once a picture of each page is sent: every page
            // is loaded then, and the worker has none left to draw.
            let end = "\x1b[?2026l";
            let Some(whole) = seen.rfind(end).map(|at| at + end.len()) else {
                return;
            };
            if pictures(&seen[..whole]).len() < 3 {
                return;
            }
            killed_at = Some(whole);
            // `pgrep -P` lists the children of a process on Linux and on macOS,
            // where there is no `/proc`.
            let listed = std::process::Command::new("pgrep")
                .args(["-P", &kiri.id().to_string()])
                .output()
                .unwrap();
            let children = String::from_utf8(listed.stdout).unwrap();
            assert!(!children.trim().is_empty(), "kiri has no worker to kill");
            for pid in children.split_whitespace() {
                let pid: i32 = pid.parse().unwrap();
                // SAFETY: kill is async-signal-safe and touches no memory.
                unsafe { libc::kill(pid, libc::SIGKILL) };
            }
            let window = rustix::termios::Winsize {
                ws_col: 30,
                ws_row: ROWS,
                ws_xpixel: 0,
                ws_ypixel: 0,
            };
            rustix::termios::tcsetwinsize(&*terminal, window).unwrap();
            return;
        };
        // `q` once the pages that the new width asked for are no longer
        // loading, whether they were drawn or not.
        if !quit && redrawn(&whole_frames(&seen[at..])) {
            press(terminal, b"q");
            quit = true;
        }
    };
    let (status, seen, stderr) = pdf_in_terminal("pager-pdf-killed", "three-pages.pdf", ROWS, act);
    assert!(status.success(), "{seen:?} {stderr}");
    // A page that the new worker could not draw is told after the pager
    // closes; so is one that no worker was there to draw.
    assert_eq!(stderr, "", "a page was not drawn after the kill");
    // The first page was asked for again at the new width, and sent: the
    // first picture after the kill is that page's picture of the width
    // before, shown dimmed in its new box, and a page drawn at the new width
    // is a second picture of the same size with another id. One picture
    // alone, the dimmed one, is what a page lost to the kill leaves.
    let killed_at = killed_at.expect("the worker was killed");
    // Each picture sent after the kill as its id and its size in pixels.
    let sent: Vec<[&str; 3]> = seen[killed_at..]
        .split("\x1b_Ga=T,")
        .skip(1)
        .map(|header| {
            let header = header.split(';').next().unwrap_or_default();
            ["i=", "s=", "v="].map(|name| {
                (header.split(',').find(|part| part.starts_with(name))).unwrap_or_default()
            })
        })
        .collect();
    let [dimmed, width, height] = *sent.first().expect("a picture after the kill");
    assert!(
        sent.iter()
            .any(|&[id, w, h]| [w, h] == [width, height] && id != dimmed),
        "no page drawn at the new width: {sent:?}"
    );
}

/// A stand-in `vi` in `bin/` of the scratch directory, which kiri starts
/// as `EDITOR="./bin/vi"`: it writes its arguments to `args.txt`, exits
/// with status 1 unless its standard input is a terminal, and changes
/// `Line 9` of the file it is given (its last argument) to `Edited 9`.
/// The change goes to a file of its own that is then moved over the
/// original, as `sed -i` is not the same on every system.
fn editing_vi(dir: &std::path::Path) {
    let script = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\n\
         [ -t 0 ] || exit 1\n\
         sed 's/^Line 9$/Edited 9/' \"$2\" > \"$2.new\" && mv \"$2.new\" \"$2\"",
        dir.join("args.txt").display()
    );
    crate::common::executable(&dir.join("bin/vi"), &script);
}

/// The text of the top row of `frame`, which is drawn at row 1, the last
/// time that row is written in it.
fn top_row(frame: &str) -> String {
    let at = frame.rfind("\x1b[1;1H").map_or("", |at| &frame[at + 6..]);
    at.split('\x1b')
        .next()
        .unwrap_or_default()
        .trim()
        .to_owned()
}

#[test]
fn e_opens_the_editor_at_the_top_line_and_shows_its_change() {
    let dir = std::cell::RefCell::new(std::path::PathBuf::new());
    let prepare = |scratch: &std::path::Path| {
        *dir.borrow_mut() = scratch.to_owned();
        editing_vi(scratch);
        let document: String = (1..=30).map(|n| format!("Line {n}\n\n")).collect();
        std::fs::write(scratch.join("doc.md"), document).unwrap();
    };
    let setup = Setup {
        env: &[("EDITOR", "./bin/vi")],
        ..Setup::default()
    };
    // Each space moves the top two paragraphs down, so the fifth frame has
    // `Line 9` at the top, and `E` is typed there. Once the reloaded frame
    // is drawn, the test reads what the editor was given and quits. No
    // standard input is piped in, so kiri's input is /dev/null; the editor
    // must get the terminal instead, which its `[ -t 0 ]` checks.
    let (mut pressed, mut editing) = (0, false);
    let before = std::cell::RefCell::new(String::new());
    let after = std::cell::RefCell::new((String::new(), String::new()));
    let act = |seen: &[u8], terminal: &mut std::fs::File, _: &std::process::Child| {
        let frames = whole_frames(&text(seen));
        if editing {
            if let Some(last) = frames
                .last()
                .filter(|frame| text_of(frame).contains("reloaded"))
            {
                let args = std::fs::read_to_string(dir.borrow().join("args.txt")).unwrap();
                *after.borrow_mut() = (args, top_row(last));
                press(terminal, b"q");
                editing = false;
            }
        } else if pressed < 4 {
            if frames.len() > pressed {
                press(terminal, b" ");
                pressed += 1;
            }
        } else if pressed == 4 && frames.len() == 5 {
            *before.borrow_mut() = top_row(&frames[4]);
            press(terminal, b"E");
            editing = true;
            pressed += 1;
        }
    };
    let (status, seen, stderr) =
        in_terminal_seeing("pager-editor", prepare, &["doc.md"], 5, None, setup, act);
    assert!(status.success(), "{stderr}");
    assert_eq!(*before.borrow(), "Line 9");
    let (args, top) = after.borrow().clone();
    // The editor is told the line of the top, 17, as `+17` before the file.
    assert_eq!(args.lines().next(), Some("+17"), "{args:?}");
    assert!(args.lines().nth(1).unwrap().ends_with("doc.md"), "{args:?}");
    // The place stays, and the change the editor made shows at the top.
    assert_eq!(top, "Edited 9", "{seen:?}");
    assert!(text_of(whole_frames(&seen).last().unwrap()).contains("reloaded"));
}
