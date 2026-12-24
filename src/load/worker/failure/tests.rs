use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::Duration;

use super::*;
use crate::child::{Asked, Living};

const LONG: Duration = Duration::from_secs(10);

/// How a fake worker, `sh -c script`, ends when it is sent a request: it
/// reads the request line and then does what `script` says.
fn ended(script: &str) -> Failure {
    let child = Command::new("sh")
        .args(["-c", &format!("read l; {script}")])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .unwrap();
    let mut worker = Living::new(child, 1 << 20).unwrap();
    worker.send(b"page 1 1\n", LONG).unwrap();
    let asked = worker.answer(LONG, |_| Ok(None));
    assert!(matches!(asked, Err(Asked::Closed)), "{asked:?}");
    let (status, said) = worker.end(LONG);
    failure(How::Ended { status, said })
}

#[test]
fn the_cpu_limit_is_told_by_sigxcpu() {
    let told = ended("kill -XCPU $$");
    assert_eq!(told, Failure::Cpu);
    assert_eq!(told.to_string(), "too slow (CPU limit)");
}

#[test]
fn the_heap_limit_is_told_by_sigabrt_after_the_allocation_failed() {
    let told = ended("echo 'memory allocation of 4096 bytes failed' >&2; kill -ABRT $$");
    assert_eq!(told, Failure::Heap);
    assert_eq!(told.to_string(), "too big (memory limit)");
    // Another abort is not the heap.
    let told = ended("echo 'something else' >&2; kill -ABRT $$");
    assert_eq!(
        told,
        Failure::Undrawn("the worker ended by signal 6".into())
    );
}

#[test]
fn a_changed_file_is_told_by_sigbus() {
    let told = ended("kill -BUS $$");
    assert_eq!(told, Failure::Changed);
    assert_eq!(told.to_string(), "the file changed, reload");
}

#[test]
fn a_page_the_worker_found_changed_is_told_to_reload() {
    let told = failure(How::Answered("the file changed".into()));
    assert_eq!(told, Failure::Changed);
    assert_eq!(told.to_string(), "the file changed, reload");
}

#[test]
fn a_kill_from_outside_is_told_by_its_signal_in_the_old_words() {
    let told = ended("kill -KILL $$");
    assert_eq!(told, Failure::Killed(9));
    assert_eq!(
        told.to_string(),
        "could not be drawn: the worker ended by signal 9"
    );
    let told = ended("kill -TERM $$");
    assert_eq!(told, Failure::Killed(15));
    assert_eq!(
        told.to_string(),
        "could not be drawn: the worker ended by signal 15"
    );
}

#[test]
fn another_signal_is_told_by_its_number() {
    let told = ended("kill -SEGV $$");
    assert_eq!(
        told,
        Failure::Undrawn("the worker ended by signal 11".into())
    );
}

#[test]
fn a_panic_is_told_by_its_message_in_one_printable_line() {
    let told = ended(
        r"printf '\nthread '\''worker'\'' panicked at src/a.rs:1:2:\nno \033[31mred\nnote: run with RUST_BACKTRACE=1\n' >&2
        exit 101",
    );
    assert_eq!(told, Failure::Undrawn("no \u{fffd}[31mred".into()));
    assert_eq!(told.to_string(), "could not be drawn: no \u{fffd}[31mred");
}

#[test]
fn an_exit_without_a_word_is_told_by_its_status() {
    assert_eq!(
        ended("exit 3"),
        Failure::Undrawn("the worker ended with status 3".into())
    );
    assert_eq!(
        ended("exit 0"),
        Failure::Undrawn("the worker ended without answering".into())
    );
    let told = ended("echo 'kiri: cannot answer: broken' >&2; exit 1");
    assert_eq!(told, Failure::Undrawn("cannot answer: broken".into()));
}

#[test]
fn an_error_answer_is_told_as_could_not_be_drawn() {
    let told = failure(How::Answered("encrypted\u{7}".into()));
    assert_eq!(told.to_string(), "could not be drawn: encrypted\u{fffd}");
}

#[test]
fn the_wall_limit_is_told_as_too_slow() {
    assert_eq!(failure(How::TimedOut).to_string(), "too slow");
}

#[test]
fn a_refusal_is_told_as_a_worker_that_broke_the_protocol() {
    let told = failure(How::Refused("a page 2 pixels wide, asked 1".into()));
    assert_eq!(
        told.to_string(),
        "worker broke the protocol: a page 2 pixels wide, asked 1"
    );
}

#[test]
fn a_request_no_worker_was_started_for_is_told_as_not_tried() {
    assert_eq!(
        Failure::NotTried.to_string(),
        "not tried: its worker ended too many times"
    );
}
