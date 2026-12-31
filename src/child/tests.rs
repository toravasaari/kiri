use super::*;
use crate::testing::Scratch;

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

use std::os::unix::process::{CommandExt, ExitStatusExt};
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

/// A living `sh -c script` with all three pipes.
fn living(script: &str) -> Living {
    living_most(script, 1000)
}

/// `living` that keeps `most` bytes of output at most.
fn living_most(script: &str, most: usize) -> Living {
    let child = Command::new("sh")
        .args(["-c", script])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .unwrap();
    Living::new(child, most).unwrap()
}

/// An answer of one line.
fn line(heard: &[u8]) -> Result<Option<usize>, String> {
    Ok(heard.iter().position(|b| *b == b'\n').map(|at| at + 1))
}

const SHORT: Duration = Duration::from_millis(300);

#[test]
fn a_program_that_answers_two_requests_and_then_hangs_times_out_on_the_third() {
    let mut child = living("read a; echo one; read b; echo two; read c; exec sleep 30");
    for (request, answer) in [("a\n", "one\n"), ("b\n", "two\n")] {
        child.send(request.as_bytes(), LONG).unwrap();
        assert_eq!(child.answer(LONG, line).unwrap(), answer.as_bytes());
    }
    child.send(b"c\n", LONG).unwrap();
    let start = Instant::now();
    assert!(matches!(child.answer(SHORT, line), Err(Asked::TimedOut)));
    assert!(start.elapsed() < Duration::from_secs(2));
    let status = child.kill().unwrap();
    assert_eq!(status.signal(), Some(9));
}

#[test]
fn two_answers_that_arrive_together_are_given_one_at_a_time() {
    let mut child = living("read a; printf 'one\\ntwo\\n'; exec sleep 30");
    child.send(b"a\n", LONG).unwrap();
    assert_eq!(child.answer(LONG, line).unwrap(), b"one\n");
    assert_eq!(child.answer(LONG, line).unwrap(), b"two\n");
    child.kill().unwrap();
}

/// A header, a number and a newline, then that many bytes.
fn framed(heard: &[u8]) -> Result<Option<usize>, String> {
    let Some(end) = heard.iter().position(|b| *b == b'\n') else {
        return Ok(None);
    };
    let length: usize = std::str::from_utf8(&heard[..end])
        .ok()
        .and_then(|text| text.parse().ok())
        .ok_or("no number")?;
    if length > 1000 {
        return Err(format!("{length} bytes is too many"));
    }
    Ok((heard.len() >= end + 1 + length).then_some(end + 1 + length))
}

#[test]
fn a_header_that_promises_more_than_comes_times_out() {
    let mut child = living("printf '10\\nabc'; exec sleep 30");
    let start = Instant::now();
    assert!(matches!(child.answer(SHORT, framed), Err(Asked::TimedOut)));
    assert!(start.elapsed() < Duration::from_secs(2));
    child.kill().unwrap();
}

#[test]
fn a_header_that_the_caller_refuses_ends_the_wait_at_once() {
    let mut child = living("printf '999999999\\n'; exec sleep 30");
    match child.answer(LONG, framed) {
        Err(Asked::Refused(why)) => assert_eq!(why, "999999999 bytes is too many"),
        other => panic!("{other:?}"),
    }
    child.kill().unwrap();
}

#[test]
fn a_program_that_never_completes_an_answer_is_cut_off_at_the_most() {
    let mut child = living("yes | head -c 100000; exec sleep 30");
    assert!(matches!(
        child.answer(LONG, |_| Ok(None)),
        Err(Asked::TooMuch)
    ));
    child.kill().unwrap();
}

#[test]
fn a_program_that_ends_without_answering_is_closed() {
    let mut child = living("echo bye >&2");
    assert!(matches!(child.answer(LONG, line), Err(Asked::Closed)));
    assert_eq!(child.take_said(), b"bye\n");
    assert_eq!(child.take_said(), b"");
}

#[test]
fn a_request_that_the_program_does_not_read_times_out() {
    let mut child = living("exec sleep 30");
    let start = Instant::now();
    // More than a pipe holds.
    let request = vec![b'x'; 10 * 1024 * 1024];
    assert!(matches!(child.send(&request, SHORT), Err(Asked::TimedOut)));
    assert!(start.elapsed() < Duration::from_secs(2));
    child.kill().unwrap();
}

#[test]
fn a_request_to_a_program_that_has_gone_is_closed() {
    let mut child = living("exit 0");
    std::thread::sleep(Duration::from_millis(200));
    let request = vec![b'x'; 1024 * 1024];
    assert!(matches!(child.send(&request, LONG), Err(Asked::Closed)));
}

#[test]
fn a_program_that_ignores_signals_is_killed_at_once() {
    let child = living("trap '' INT TERM; exec sleep 30");
    std::thread::sleep(Duration::from_millis(100));
    let start = Instant::now();
    let status = child.kill().unwrap();
    assert_eq!(status.signal(), Some(9));
    assert!(start.elapsed() < Duration::from_millis(400));
}

#[test]
fn output_while_a_request_is_sent_is_kept_only_up_to_the_most() {
    let mut child = living_most("yes | head -c 50000000; exec sleep 30", 1000);
    let request = vec![b'x'; 10 * 1024 * 1024];
    let sent = child.send(&request, Duration::from_millis(1500));
    assert!(matches!(sent, Err(Asked::TooMuch)), "{sent:?}");
    assert!(
        child.pipes.heard.len() <= 1001,
        "{}",
        child.pipes.heard.len()
    );
    child.kill().unwrap();
}

#[test]
fn a_program_without_a_pipe_is_not_left_running() {
    let child = Command::new("sh")
        .args(["-c", "exec sleep 30"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let pid = child.id().to_string();
    assert!(Living::new(child, 100).is_err());
    assert!(
        !crate::testing::runs(&pid),
        "the program {pid} is still running"
    );
}

/// Whether the process `pid` ends within two seconds: init reaps one whose
/// parent has ended.
fn gone(pid: &str) -> bool {
    (0..100).any(|_| {
        let alive = crate::testing::runs(pid.trim());
        if alive {
            std::thread::sleep(Duration::from_millis(20));
        }
        !alive
    })
}

#[test]
fn killing_a_program_kills_what_it_started() {
    let mut child = living("sleep 30 & echo $!; wait");
    let pid = child.answer(LONG, line).unwrap();
    let pid = String::from_utf8(pid).unwrap();
    assert!(crate::testing::runs(pid.trim()));
    child.kill().unwrap();
    assert!(gone(&pid), "the sleep {pid} is still running");
}

#[test]
fn dropping_a_living_program_kills_what_it_started() {
    let mut child = living("sleep 30 & echo $!; wait");
    let pid = String::from_utf8(child.answer(LONG, line).unwrap()).unwrap();
    drop(child);
    assert!(gone(&pid), "the sleep {pid} is still running");
}

#[test]
fn what_a_program_that_has_ended_left_running_is_killed() {
    let ways: [fn(Living); 2] = [drop, |child| drop(child.end(LONG))];
    for stopped in ways {
        let mut child = living("sleep 30 & echo $!; exit 0");
        let pid = String::from_utf8(child.answer(LONG, line).unwrap()).unwrap();
        let start = Instant::now();
        while !child.ended() && start.elapsed() < LONG {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(child.ended());
        assert!(crate::testing::runs(pid.trim()));
        stopped(child);
        assert!(gone(&pid), "the sleep {pid} is still running");
    }
}

#[test]
fn what_work_names_is_read_back_as_this_process() {
    let work = Work::new();
    let me = rustix::process::Pid::from_raw(process::id() as i32);
    let name = work.name("");
    assert_eq!(owner(&name), me);
    assert_eq!(owner(&format!("{name}{MAKING}")), me);
    assert_ne!(name, work.name(""));
    // With a prefix it is not a name of the work directory.
    assert_eq!(owner(&work.name("kiri-diagram-")), None);
}

#[test]
fn directories_of_other_machines_are_left_alone() {
    // A cache directory that machines or containers share: a process
    // id tells nothing about another machine's processes.
    let scratch = Scratch::new("hosts");
    let work = scratch.join("temp");
    fs::create_dir_all(&work).unwrap();
    let ended = crate::testing::ended_process();
    let dir = |name: &str, host: Option<&str>| {
        fs::create_dir_all(work.join(name)).unwrap();
        if let Some(host) = host {
            fs::write(work.join(name).join(HOST_FILE), format!("{host}\n")).unwrap();
        }
    };
    dir(&format!("{ended}-0"), Some("this"));
    dir(&format!("{ended}-1"), Some("other"));
    dir(&format!("{ended}-2"), Some(""));
    // One that names no machine: not one that kiri made.
    dir(&format!("{ended}-3"), None);
    // One that a kiri made and was killed before it got its name.
    dir(&format!("{ended}-4.new"), Some("this"));
    dir(&format!("{ended}-5.new"), Some("other"));
    // One that a kiri was killed while making, before the file was in
    // it, or that a kiri on another machine is making now: left, empty.
    dir(&format!("{ended}-6.new"), None);
    remove_stale(&work, "this");
    let mut left: Vec<String> = (fs::read_dir(&work).unwrap())
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    let expected = [1, 2, 3].map(|n| format!("{ended}-{n}"));
    let mut expected = expected.to_vec();
    expected.extend([5, 6].map(|n| format!("{ended}-{n}.new")));
    assert_eq!(left, expected);
}

#[test]
fn a_program_that_ends_is_told_by_how_it_ended_and_what_it_said_last() {
    let mut child = living(
        "read l; echo first >&2; read l
        echo 'memory allocation of 5 bytes failed' >&2; kill -ABRT $$",
    );
    child.send(b"a\n", LONG).unwrap();
    std::thread::sleep(Duration::from_millis(50));
    child.send(b"b\n", LONG).unwrap();
    assert!(matches!(child.answer(LONG, line), Err(Asked::Closed)));
    let (status, said) = child.end(LONG);
    assert_eq!(status.unwrap().signal(), Some(6));
    let said = String::from_utf8(said).unwrap();
    assert_eq!(said, "first\nmemory allocation of 5 bytes failed\n");
}

#[test]
fn ending_a_program_that_does_not_end_kills_it_and_its_group_after_the_grace() {
    let mut child = living("sleep 30 & echo $!; echo going >&2; wait");
    let pid = String::from_utf8(child.answer(LONG, line).unwrap()).unwrap();
    let start = Instant::now();
    let (status, said) = child.end(Duration::from_millis(200));
    assert_eq!(status.unwrap().signal(), Some(9));
    assert_eq!(said, b"going\n");
    assert!(start.elapsed() >= Duration::from_millis(200));
    assert!(gone(&pid), "the sleep {pid} is still running");
}
