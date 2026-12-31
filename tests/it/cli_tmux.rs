//! Printing through tmux: kiri asks kitty whether it holds the images it
//! sent, and sends again those tmux dropped on the way.

use std::io::Write;
use std::os::fd::BorrowedFd;
use std::os::unix::process::CommandExt;
use std::process::Stdio;
use std::time::{Duration, Instant};

use crate::common::{Scratch, arranged, command, read_terminal, text};

/// The graphics query, wrapped for tmux, which kiri sends after its
/// checks: kitty's answer to it comes last.
const END: &str = "\x1bPtmux;\x1b\x1b_Gi=31,s=1,v=1,a=q,t=d,f=24;AAAA\x1b\x1b\\\x1b\\";

/// The start of a check, wrapped for tmux, up to the image id.
const CHECK: &str = "\x1bPtmux;\x1b\x1b_Ga=p,U=1,i=";

/// The start of an image's transmission, wrapped for tmux, up to its id.
const SENT: &str = "\x1bPtmux;\x1b\x1b_Ga=T,U=1,q=2,f=24,o=z,i=";

/// The ids after each `prefix` in `seen`.
fn ids_after(seen: &str, prefix: &str) -> Vec<String> {
    (seen.split(prefix).skip(1))
        .map(|rest| rest.chars().take_while(char::is_ascii_digit).collect())
        .collect()
}

/// How long kiri waits for the answer to its checks, as the probe does.
const PATIENCE: Duration = Duration::from_millis(500);

/// What [`printed`] saw.
struct Printed {
    /// Everything kiri wrote.
    seen: String,
    took: Duration,
    /// The longest an answer of the terminal can have taken to come: from
    /// when the test was done with what came before it until it had written
    /// the answer.
    slowest: Duration,
}

/// Prints `documents` documents with one image each, `-P`, on a
/// terminal of its own, with `args`, while the terminal answers each round of checks with
/// what `answer` returns for its number, counting from 0, and the ids
/// checked; nothing when it returns `None`.
fn printed(
    name: &str,
    documents: usize,
    args: &[&str],
    mut answer: impl FnMut(usize, &[String]) -> Option<String>,
) -> Printed {
    let dir = Scratch::new(name);
    image::RgbaImage::from_pixel(40, 40, image::Rgba([255, 0, 0, 255]))
        .save(dir.join("red.png"))
        .unwrap();
    let names: Vec<String> = (1..=documents)
        .map(|n| format!("document-{n}.md"))
        .collect();
    for name in &names {
        std::fs::write(dir.join(name), "Above\n\n![red](red.png)\n").unwrap();
    }
    let (mut terminal, tty) = crate::common::pty();
    let window = rustix::termios::Winsize {
        ws_col: 40,
        ws_row: 10,
        ws_xpixel: 400,
        ws_ypixel: 200,
    };
    rustix::termios::tcsetwinsize(&tty, window).unwrap();
    let mut kiri = command(&dir);
    kiri.current_dir(&*dir)
        .args(["--mode", "kitty", "-P"])
        .args(args)
        .args(&names)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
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
    let start = Instant::now();
    let mut child = kiri.spawn().unwrap();
    drop(kiri);
    let mut rounds = 0;
    let (mut done, mut slowest) = (start, Duration::ZERO);
    let act = |seen: &[u8], terminal: &mut std::fs::File, _: &std::process::Child| {
        let seen = text(seen);
        let asked = seen.matches(END).count();
        while rounds < asked {
            let round = &seen[..nth_end(&seen, rounds)];
            let start = match rounds {
                0 => 0,
                _ => nth_end(&seen, rounds - 1),
            };
            let checked = ids_after(&round[start..], CHECK);
            if let Some(answer) = answer(rounds, &checked) {
                // An answer that comes once kiri has given up and ended goes
                // to no one, which macOS fails with EIO.
                if let Err(error) = terminal.write_all(answer.as_bytes()) {
                    let gone = rustix::io::Errno::IO.raw_os_error();
                    assert_eq!(error.raw_os_error(), Some(gone), "{error}");
                }
                slowest = slowest.max(done.elapsed());
            }
            rounds += 1;
        }
        done = Instant::now();
    };
    let seen = read_terminal(&mut terminal, &mut child, Duration::from_secs(20), act);
    assert!(child.wait().unwrap().success());
    Printed {
        seen: text(&seen),
        took: start.elapsed(),
        slowest,
    }
}

/// [`printed`] through tmux with a terminal that answers every round of
/// checks, run again until each answer came well within [`PATIENCE`], so that
/// kiri cannot have given up waiting on a slow machine. Everything it wrote.
fn answered(name: &str, documents: usize, answer: impl Fn(usize, &[String]) -> String) -> String {
    arranged(|_| {
        let run = printed(name, documents, &["--passthrough", "tmux"], |round, ids| {
            Some(answer(round, ids))
        });
        match run.slowest < PATIENCE / 2 {
            true => Ok(run.seen),
            false => Err(format!(
                "an answer came {:?} after what was before it, and kiri wrote {:?}",
                run.slowest, run.seen
            )),
        }
    })
}

/// Where the `n`th round of checks ends in `seen`, counting from 0.
fn nth_end(seen: &str, n: usize) -> usize {
    let mut at = 0;
    for _ in 0..=n {
        at += seen[at..].find(END).unwrap() + END.len();
    }
    at
}

/// kitty's answer to a check for `id`: `OK` when it holds the image.
fn checked(id: &str, held: bool) -> String {
    let message = match held {
        true => "OK".to_owned(),
        false => format!("ENOENT:Put command refers to non-existent image with id: {id}"),
    };
    format!("\x1b_Gi={id},p=1263096393;{message}\x1b\\")
}

const ANSWERED: &str = "\x1b_Gi=31;OK\x1b\\";

#[test]
fn through_tmux_an_image_kitty_lost_is_sent_again() {
    let seen = answered("tmux-lost", 1, |round, ids| {
        let held = round > 0;
        let answers: String = ids.iter().map(|id| checked(id, held)).collect();
        answers + ANSWERED
    });
    let sent = ids_after(&seen, SENT);
    assert_eq!(sent.len(), 2, "{seen:?}");
    assert_eq!(sent[0], sent[1]);
    // Checked after each sending, and no more once kitty holds it.
    assert_eq!(ids_after(&seen, CHECK), [sent[0].clone(), sent[0].clone()]);
    // A transmission only: the placeholders are not written again.
    let placeholders = seen.matches('\u{10EEEE}').count();
    let resent = seen.rfind(SENT).unwrap();
    assert!(!seen[resent..].contains('\u{10EEEE}'), "{seen:?}");
    assert!(placeholders > 0);
}

#[test]
fn through_tmux_an_image_kitty_holds_is_sent_once() {
    let run = printed("tmux-held", 1, &["--passthrough", "tmux"], |_, ids| {
        let answers: String = ids.iter().map(|id| checked(id, true)).collect();
        Some(answers + ANSWERED)
    });
    let seen = run.seen;
    assert_eq!(ids_after(&seen, SENT).len(), 1, "{seen:?}");
    assert_eq!(seen.matches(END).count(), 1, "{seen:?}");
}

#[test]
fn through_tmux_an_image_kitty_never_holds_is_sent_a_few_times_at_most() {
    let seen = answered("tmux-never", 1, |_, ids| {
        let answers: String = ids.iter().map(|id| checked(id, false)).collect();
        answers + ANSWERED
    });
    // Sent once, and three times again.
    assert_eq!(ids_after(&seen, SENT).len(), 4, "{seen:?}");
}

#[test]
fn through_tmux_kiri_does_not_hang_when_kitty_does_not_answer() {
    // As when tmux shows the pane in no window.
    let Printed { seen, took, .. } =
        printed("tmux-silent", 1, &["--passthrough", "tmux"], |_, _| None);
    assert_eq!(ids_after(&seen, SENT).len(), 1, "{seen:?}");
    assert_eq!(seen.matches(END).count(), 1, "{seen:?}");
    assert!(took < Duration::from_secs(5), "{took:?}");
}

#[test]
fn once_kitty_did_not_answer_nothing_more_is_checked() {
    // Each file would wait half a second for nothing.
    let Printed { seen, took, .. } = printed(
        "tmux-silent-files",
        3,
        &["--passthrough", "tmux"],
        |_, _| None,
    );
    assert_eq!(ids_after(&seen, SENT).len(), 3, "{seen:?}");
    assert_eq!(seen.matches(END).count(), 1, "{seen:?}");
    assert!(took < Duration::from_secs(5), "{took:?}");
}

#[test]
fn kitty_is_asked_after_each_file_while_it_answers() {
    let seen = answered("tmux-files", 3, |_, ids| {
        let answers: String = ids.iter().map(|id| checked(id, true)).collect();
        answers + ANSWERED
    });
    assert_eq!(seen.matches(END).count(), 3, "{seen:?}");
}

#[test]
fn without_tmux_nothing_is_checked() {
    let seen = printed("tmux-none", 1, &["--passthrough", "none"], |_, _| None).seen;
    assert!(seen.contains("\x1b_Ga=T,"), "{seen:?}");
    assert!(!seen.contains("a=p,U=1"), "{seen:?}");
    assert!(!seen.contains("\x1b_Gi=31,"), "{seen:?}");
}
