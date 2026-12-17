use super::*;

#[test]
fn a_long_line_is_shortened() {
    let line = "x".repeat(300);
    assert_eq!(first_lines(&line), Some(format!("{}…", "x".repeat(200))));
    assert_eq!(first_lines(" \n\n"), None);
}

#[test]
fn a_stack_frame_ends_with_its_place_in_a_file() {
    for frame in [
        "Parser.parseError (https://x.invalid/a.js:1:2)",
        "    at #evaluate (file:///x/b.js:3:4)",
        "Parser.parse (/usr/lib/x.js:10:20)",
        "    at async run (node:internal/main:5:7)",
        "    at /usr/lib/x.js:1:2",
    ] {
        assert!(is_stack_frame(frame), "{frame}");
    }
    // Lines of a message that look a little like one.
    for line in [
        "at least one node is needed",
        "at position 5",
        "...B(Docs http://x.org)",
        "Expecting 'SQE', got 'PE' (line 3)",
    ] {
        assert!(!is_stack_frame(line), "{line}");
    }
}

#[test]
fn at_most_five_lines_tell_why() {
    let said = "\n one\ntwo\n\n  three\nfour\nfive\nsix\n";
    assert_eq!(
        first_lines(said),
        Some("one\ntwo\n  three\nfour\nfive".to_owned())
    );
}

use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};

const LONG: Duration = Duration::from_secs(10);

/// `sh -c script` with both output pipes, in a group of its own.
fn sh(script: &str) -> process::Child {
    Command::new("sh")
        .args(["-c", script])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .unwrap()
}

fn waited(script: &str) -> (Ended, Duration) {
    let start = Instant::now();
    let ended = match wait(sh(script), LONG, &|| false) {
        Ok(ended) => ended,
        Err(Waited::TimedOut) => panic!("{script:?} timed out"),
        Err(Waited::Stopped) => panic!("{script:?} stopped"),
        Err(Waited::Failed(error)) => panic!("{script:?}: {error}"),
    };
    (ended, start.elapsed())
}

#[test]
fn a_program_that_writes_100_mb_on_standard_output_does_not_block() {
    let (ended, took) = waited("head -c 104857600 /dev/zero");
    assert!(ended.status.success());
    assert!(took < Duration::from_secs(5), "{took:?}");
}

#[test]
fn what_is_said_on_standard_error_is_kept_up_to_the_cap_and_the_rest_read() {
    let (ended, took) = waited("yes err | head -c 300000 >&2; echo late >&2");
    assert!(ended.status.success());
    assert_eq!(ended.said.len() as u64, SAID);
    assert!(ended.said.starts_with(b"err\nerr\n"));
    assert!(took < Duration::from_secs(5), "{took:?}");
}

#[test]
fn a_short_message_on_standard_error_is_whole_after_the_program_ends() {
    let (ended, _) = waited("echo oops >&2; exit 3");
    assert_eq!(ended.status.code(), Some(3));
    assert_eq!(ended.said, b"oops\n");
    assert_eq!(ended.signal, None);
}

#[test]
fn the_signal_that_ended_a_program_is_returned() {
    let (ended, _) = waited("kill -KILL $$");
    assert_eq!(ended.signal, Some(9));
    let (ended, _) = waited("kill -TERM $$");
    assert_eq!(ended.signal, Some(15));
}
