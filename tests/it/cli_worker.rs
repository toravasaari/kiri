//! kiri's worker mode, `kiri --worker`, run as the built binary: what it
//! does without drawing; `cli_worker_pdf.rs` has its drawing. The answers
//! are read with the protocol's own functions.

use std::io::Write;
use std::process::{Child, Output, Stdio};
use std::thread;
use std::time::Duration;

use kiri::child::Living;
use kiri::load::worker::client::ask;
use kiri::load::worker::protocol::{Answer, Expect, PROTOCOL, Request, complete, parse_answer};

use crate::common::{Scratch, command};

pub(crate) const LONG: Duration = Duration::from_secs(10);

/// The number of the protocol, as the worker's first argument.
pub(crate) fn protocol_word() -> String {
    PROTOCOL.to_string()
}

/// `kiri --worker` with `arguments`, its standard input `input`, run to its
/// end.
pub(crate) fn worker(dir: &Scratch, arguments: &[&str], input: &[u8]) -> Output {
    let mut child = started(dir, arguments);
    let mut stdin = child.stdin.take().unwrap();
    let input = input.to_vec();
    // A worker that ends early leaves the rest of the input unread.
    let writer = thread::spawn(move || {
        let _ = stdin.write_all(&input);
    });
    let output = child.wait_with_output().unwrap();
    writer.join().unwrap();
    output
}

/// `kiri --worker` with `arguments`, its standard streams pipes.
fn started(dir: &Scratch, arguments: &[&str]) -> Child {
    command(dir)
        .arg("--worker")
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

/// The answers in `bytes`, read as the pager reads the answer to a page
/// 100 pixels wide.
fn answers(mut bytes: &[u8]) -> Vec<Answer> {
    let expect = Expect::Page {
        width: 100,
        tallest: 1000,
    };
    let mut answers = Vec::new();
    while !bytes.is_empty() {
        let length = complete(bytes, expect).unwrap().expect("a whole answer");
        answers.extend(parse_answer(&bytes[..length], expect).unwrap());
        bytes = &bytes[length..];
    }
    answers
}

pub(crate) fn errors(output: &Output) -> Vec<String> {
    let errors = answers(&output.stdout)
        .into_iter()
        .map(|answer| match answer {
            Answer::Error(why) => why,
            other => panic!("not an error: {other:?}"),
        });
    errors.collect()
}

#[test]
fn the_worker_is_not_in_the_help() {
    let dir = Scratch::new("worker-help");
    for flag in ["-h", "--help"] {
        let output = command(&dir).arg(flag).output().unwrap();
        assert!(output.status.success());
        let help = String::from_utf8_lossy(&output.stdout);
        assert!(help.contains("--zoom"), "{help}");
        assert!(!help.contains("worker"), "{help}");
    }
}

#[test]
fn the_worker_is_in_no_completion_script() {
    let dir = Scratch::new("worker-completions");
    for shell in ["bash", "zsh", "fish"] {
        let output = command(&dir)
            .args(["--completions", shell])
            .output()
            .unwrap();
        let script = String::from_utf8_lossy(&output.stdout);
        assert!(script.contains("zoom"), "{script}");
        assert!(!script.contains("worker"), "{shell}");
    }
}

#[test]
fn the_worker_starts_only_with_its_option_first() {
    let dir = Scratch::new("worker-second");
    let output = command(&dir)
        .args(["a.md", "--worker", &protocol_word()])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(said.contains("unexpected argument '--worker'"), "{said}");
}

#[test]
fn a_worker_of_another_protocol_refuses_to_start() {
    let dir = Scratch::new("worker-protocol");
    let output = worker(&dir, &["999", "10"], b"page 1 100\n");
    let refused = format!("kiri's worker uses protocol {PROTOCOL}, not \"999\"");
    assert_eq!(errors(&output), [refused]);
    assert_eq!(output.status.code(), Some(1));
}

#[test]
fn a_worker_ends_at_the_end_of_its_input() {
    let dir = Scratch::new("worker-end");
    let output = worker(&dir, &[&protocol_word()], b"");
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"");
}

#[test]
fn a_request_that_is_no_request_ends_the_worker() {
    let dir = Scratch::new("worker-request");
    let input = b"open path 5\nx.pdfpage 1 100\nhello\npage 1 100\n";
    let output = worker(&dir, &[&protocol_word()], input);
    #[cfg(feature = "pdf")]
    let opened = "cannot open the file: No such file or directory (os error 2)";
    #[cfg(not(feature = "pdf"))]
    let opened = "this kiri was built without PDF";
    let expected = [opened, "no document is open", "not a request: \"hello\""];
    assert_eq!(errors(&output), expected);
    assert_eq!(output.status.code(), Some(1));
}

#[test]
fn an_open_body_too_long_for_memory_is_an_error() {
    let dir = Scratch::new("worker-heap");
    let input = format!("open bytes {}\n%PDF-", isize::MAX - 1);
    let output = worker(&dir, &[&protocol_word(), "10", "1048576"], input.as_bytes());
    // Its room cannot be reserved: an error answer, not an abort.
    assert_eq!(errors(&output), ["an open's body does not fit in memory"]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
}

/// The soft and the hard limit of the row of `/proc/<pid>/limits` that
/// starts with `name`.
#[cfg(target_os = "linux")]
fn limit(pid: &str, name: &str) -> (String, String) {
    let limits = std::fs::read_to_string(format!("/proc/{pid}/limits")).unwrap();
    let row = limits.lines().find(|row| row.starts_with(name)).unwrap();
    let mut words = row[name.len()..].split_whitespace();
    (words.next().unwrap().into(), words.next().unwrap().into())
}

/// `kiri --worker` with `arguments`, its pid and the pager's side of it.
pub(crate) fn living(dir: &Scratch, arguments: &[&str]) -> (String, Living) {
    let child = started(dir, arguments);
    let pid = child.id().to_string();
    (pid, Living::new(child, 1 << 20).unwrap())
}

const PAGE: Request = Request::Page {
    page: 1,
    width: 100,
};

#[test]
fn the_pager_reads_the_refusal_of_another_protocol() {
    let dir = Scratch::new("worker-ask-protocol");
    let (_, mut worker) = living(&dir, &["999"]);
    let answer = ask(&mut worker, &PAGE, 1000, LONG).unwrap();
    let refused = format!("kiri's worker uses protocol {PROTOCOL}, not \"999\"");
    assert_eq!(answer, Answer::Error(refused));
}

#[cfg(target_os = "linux")]
#[test]
fn the_worker_limits_its_core_files_and_its_cpu_time() {
    let dir = Scratch::new("worker-limits");
    let (pid, mut worker) = living(&dir, &[&protocol_word(), "7"]);
    // Its answer tells that it has armed the limit for the request.
    let answer = ask(&mut worker, &PAGE, 1000, LONG).unwrap();
    assert_eq!(answer, Answer::Error("no document is open".into()));
    let (_, hard) = limit("self", "Max cpu time");
    let (soft_cpu, hard_cpu) = limit(&pid, "Max cpu time");
    let core = limit(&pid, "Max core file size");
    // What it has used, rounded up to a second, and the 7 it was given.
    assert!(["8", "9"].contains(&soft_cpu.as_str()), "{soft_cpu}");
    assert_eq!(hard_cpu, hard);
    // One byte, unless the test was started with a hard limit of 0.
    let most = match limit("self", "Max core file size").1.as_str() {
        "0" => "0",
        _ => "1",
    };
    assert_eq!(core, (most.into(), most.into()));
}

/// As after `ulimit -c 0` in the shell, which no process can raise again.
#[cfg(target_os = "linux")]
#[test]
fn a_worker_whose_core_limit_cannot_be_raised_still_works() {
    let dir = Scratch::new("worker-no-core");
    let child = std::process::Command::new("/bin/sh")
        .env_clear()
        .env("HOME", dir.join("home"))
        .env("XDG_CONFIG_HOME", dir.join("config"))
        .args(["-c", "ulimit -c 0; exec \"$0\" --worker \"$1\" 7"])
        .args([env!("CARGO_BIN_EXE_kiri"), &protocol_word()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut worker = Living::new(child, 1 << 20).unwrap();
    let answer = ask(&mut worker, &PAGE, 1000, LONG).unwrap();
    assert_eq!(answer, Answer::Error("no document is open".into()));
}
